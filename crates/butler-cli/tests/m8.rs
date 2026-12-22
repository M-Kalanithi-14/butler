//! M8 acceptance tests: run, rerun, PROV-O and RO-Crate export (SPEC §14 M8 A1-A3).
use std::path::Path;
use std::process::{Command, Output};

fn butler(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_butler"))
        .env("CI", "1")
        .current_dir(dir)
        .env(
            "BUTLER_USER_CONFIG",
            std::env::temp_dir().join("butler-test-no-user-config.toml"),
        )
        .args(args)
        .output()
        .unwrap()
}
fn ok(dir: &Path, args: &[&str]) -> String {
    let o = butler(dir, args);
    assert!(
        o.status.success(),
        "butler {args:?} failed: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8(o.stdout).unwrap()
}

/// A Python that works here, or None (the test is skipped).
fn python() -> Option<&'static str> {
    ["python3", "python"].into_iter().find(|p| {
        Command::new(p)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    })
}

#[test]
fn run_rerun_and_exports() {
    let Some(py) = python() else {
        eprintln!("skipped: no python on PATH");
        return;
    };
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    ok(d, &["init"]);
    ok(d, &["config", "set", "user.name", "T"]);
    std::fs::write(d.join("data.csv"), "a,b\n1,2\n3,4\n").unwrap();
    std::fs::write(
        d.join("make_fig.py"),
        "import os\nrows = open('data.csv').read().split()\nos.makedirs('fig dir', exist_ok=True)\nopen('fig dir/out.txt', 'w', newline='\\n').write('rows=%d\\n' % len(rows))\n",
    )
    .unwrap();
    ok(d, &["commit", "-m", "inputs"]);
    // A1
    let out = ok(d, &["run", "--input", "data.csv", "--", py, "make_fig.py"]);
    assert!(
        out.contains("exit 0") && out.contains("1 output file"),
        "{out}"
    );
    let log = ok(d, &["log", "-n", "1"]);
    assert!(
        log.contains("run: ") && log.contains("make_fig.py"),
        "{log}"
    );
    let again = ok(d, &["rerun", "HEAD"]);
    assert!(
        again.contains("identical") && again.contains("byte-identical"),
        "{again}"
    );
    ok(d, &["fsck", "--full"]);
    // a failing command is recorded and reported
    let o = butler(d, &["run", "--", py, "-c", "import sys; sys.exit(3)"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("recorded"));
    // A2
    let prov = ok(d, &["export", "prov", "HEAD~1"]);
    let j: serde_json::Value = serde_json::from_str(&prov).unwrap();
    let text = j.to_string();
    for k in [
        "prov:Activity",
        "prov:Entity",
        "prov:wasGeneratedBy",
        "prov:used",
    ] {
        assert!(text.contains(k), "{k} missing: {text}");
    }
    assert!(ok(d, &["export", "prov", "HEAD~1", "--format", "ttl"]).contains("prov:wasGeneratedBy"));
    // A3
    let crate_dir = d.join("crate-out");
    ok(
        d,
        &[
            "export",
            "rocrate",
            "HEAD~1",
            "--to",
            crate_dir.to_str().unwrap(),
        ],
    );
    let m: serde_json::Value =
        serde_json::from_slice(&std::fs::read(crate_dir.join("ro-crate-metadata.json")).unwrap())
            .unwrap();
    let g = m["@graph"].as_array().unwrap();
    assert!(g.iter().any(|e| e["@id"] == "ro-crate-metadata.json"
        && e["conformsTo"]["@id"] == "https://w3id.org/ro/crate/1.1"));
    let root = g.iter().find(|e| e["@id"] == "./").unwrap();
    assert_eq!(root["@type"], "Dataset");
    for k in ["name", "description", "datePublished", "license"] {
        assert!(root.get(k).is_some(), "root dataset lacks {k}");
    }
    for f in ["data.csv", "fig%20dir/out.txt"] {
        assert!(
            g.iter().any(|e| e["@id"] == f && e["@type"] == "File"),
            "{f} is not a File entity"
        );
    }
    assert!(crate_dir.join("fig dir/out.txt").is_file());
    assert!(
        butler(
            d,
            &[
                "export",
                "rocrate",
                "HEAD~1",
                "--to",
                crate_dir.to_str().unwrap()
            ]
        )
        .status
        .code()
            == Some(1)
    );

    // a script that changes between runs is reported as different
    std::fs::write(
        d.join("noisy.py"),
        "import time\nopen('noisy.txt','w').write(str(time.time_ns()))\n",
    )
    .unwrap();
    ok(d, &["run", "--", py, "noisy.py"]);
    std::thread::sleep(std::time::Duration::from_millis(20));
    let o = butler(d, &["rerun", "HEAD"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("different"));
}
