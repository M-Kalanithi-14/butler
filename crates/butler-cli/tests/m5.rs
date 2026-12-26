//! M5 acceptance tests through the CLI: external adapters and trust, HTML diff (SPEC §14 M5 A4, A6).
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output};

fn butler(dir: &Path, user: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_butler"))
        .env("CI", "1")
        .current_dir(dir)
        .env("BUTLER_USER_CONFIG", user)
        .args(args)
        .output()
        .unwrap()
}
fn ok(dir: &Path, user: &Path, args: &[&str]) -> String {
    let o = butler(dir, user, args);
    assert!(
        o.status.success(),
        "butler {args:?} failed: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8(o.stdout).unwrap()
}
fn python() -> Option<&'static str> {
    ["python3", "python"].into_iter().find(|p| {
        Command::new(p)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    })
}

const GOOD: &str = r#"
import sys, json, os
open("../pyt-ran.marker", "w").write("x")
req = json.load(sys.stdin)
if req["op"] == "extract":
    words = open(req["input_path"], encoding="utf-8").read().split()
    print(json.dumps({"protocol": 1, "ok": True, "canonical": {"words": words}}))
else:
    a, b = req["a"]["words"], req["b"]["words"]
    ch = [{"op": "modify", "kind": "word", "locator": "word=%d" % (i + 1), "before": x, "after": y} for i, (x, y) in enumerate(zip(a, b)) if x != y]
    cs = {"schema": "butler.changeset/1", "path": "", "adapter": "pyt", "adapter_version": 1, "old": None, "new": None,
          "summary": {"added": 0, "removed": 0, "modified": len(ch), "moved": 0}, "changes": ch, "notes": [], "truncated": False}
    print(json.dumps({"protocol": 1, "ok": True, "changeset": cs}))
"#;
const BAD: &str = "import sys\nsys.stdin.read()\nprint('this is not json')\n";

fn manifest(id: &str, ext: &str, py: &str, script: &str) -> String {
    format!("id = \"{id}\"\nversion = 1\nprotocol = 1\nextensions = [\"{ext}\"]\ncommand = [\"{py}\", \"{script}\"]\ndefault_policy = \"store\"\ncapabilities = [\"extract\", \"diff\"]\ntimeout_secs = 30\n")
}

#[test]
fn a4_external_adapter_trust_valid_and_malformed() {
    let Some(py) = python() else {
        eprintln!("SKIPPED: no python on PATH");
        return;
    };
    let (t, u) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (d, user) = (t.path(), u.path().join("user.toml"));
    ok(d, &user, &["init"]);
    for (id, ext, script) in [("pyt", "pyt", GOOD), ("bad", "bad", BAD)] {
        let dir = d.join(".butler/adapters").join(id);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("adapter.py"), script).unwrap();
        fs::write(
            dir.join("butler-adapter.toml"),
            manifest(id, ext, py, "adapter.py"),
        )
        .unwrap();
        fs::write(d.join(format!("f.{ext}")), "one two three").unwrap();
    }
    ok(d, &user, &["commit", "-m", "base"]);
    for ext in ["pyt", "bad"] {
        fs::write(d.join(format!("f.{ext}")), "one 2 three").unwrap();
    }
    // not trusted: the adapter must not run
    let o = butler(d, &user, &["diff"]);
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success() && err.contains("not trusted"), "{err}");
    assert!(
        !d.join(".butler/adapters/pyt-ran.marker").exists(),
        "untrusted adapter ran"
    );
    assert!(ok(d, &user, &["adapters", "list"]).contains("NOT trusted"));
    // trusted: it runs and its changeset is shown
    ok(d, &user, &["adapters", "trust", "pyt"]);
    let out = ok(d, &user, &["diff", "--", "f.pyt"]);
    assert!(d.join(".butler/adapters/pyt-ran.marker").exists());
    assert!(
        out.contains("modified f.pyt (pyt)") && out.contains("word=2"),
        "{out}"
    );
    // a changed manifest needs approval again
    let mf = d.join(".butler/adapters/pyt/butler-adapter.toml");
    fs::write(&mf, fs::read_to_string(&mf).unwrap() + "# edited\n").unwrap();
    assert!(
        String::from_utf8_lossy(&butler(d, &user, &["diff", "--", "f.pyt"]).stderr)
            .contains("not trusted")
    );
    // a malformed response falls back to binary with a warning
    ok(d, &user, &["adapters", "trust", "bad"]);
    let o = butler(d, &user, &["diff", "--", "f.bad"]);
    let (out, err) = (
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr),
    );
    assert!(
        o.status.success() && err.contains("adapter 'bad' failed") && out.contains("binary"),
        "{out} {err}"
    );
}

#[test]
fn a6_html_is_one_self_contained_page_with_images_side_by_side() {
    let (t, u) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (d, user) = (t.path(), u.path().join("user.toml"));
    ok(d, &user, &["init"]);
    let png = |shade: u8| {
        let img = image::RgbImage::from_fn(64, 64, |x, y| {
            image::Rgb([(x * 4) as u8, shade, ((x / 8 + y / 8) % 2 * 255) as u8])
        });
        let mut v = std::io::Cursor::new(vec![]);
        img.write_to(&mut v, image::ImageFormat::Png).unwrap();
        v.into_inner()
    };
    fs::write(d.join("pic.png"), png(10)).unwrap();
    fs::write(d.join("notes.txt"), "load is 180 kW\n").unwrap();
    ok(d, &user, &["commit", "-m", "base"]);
    fs::write(d.join("pic.png"), png(200)).unwrap();
    fs::write(d.join("notes.txt"), "load is 185 kW\n").unwrap();
    let h = ok(d, &user, &["diff", "--format", "html"]);
    assert!(
        h.starts_with("<!doctype html>") && h.matches("data:image/png;base64,").count() == 2,
        "{h}"
    );
    assert!(h.contains("<del>180</del>") && h.contains("<ins>185</ins>"));
    assert!(!h.contains("src=\"http") && !h.contains("<script"));
    let mut f = fs::File::create(d.join("out.html")).unwrap();
    f.write_all(h.as_bytes()).unwrap();
}

/// Copy a folder (the reference adapter) into the repository's adapter folder.
fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap().flatten() {
        let p = e.path();
        if p.file_name().is_some_and(|n| n == "__pycache__") {
            continue;
        }
        if p.is_dir() {
            copy_dir(&p, &to.join(e.file_name()));
        } else {
            fs::copy(&p, to.join(e.file_name())).unwrap();
        }
    }
}

#[test]
fn a5_reference_ifc_adapter_adds_a_wall() {
    let Some(py) = python() else {
        eprintln!("SKIPPED: no python on PATH");
        return;
    };
    let gen = "import sys, ifcopenshell, ifcopenshell.api.root as r\nm = ifcopenshell.file(schema='IFC4')\nr.create_entity(m, ifc_class='IfcWall', name='W1')\nm.write(sys.argv[1])\nif len(sys.argv) > 2:\n    r.create_entity(m, ifc_class='IfcWall', name='W2')\n    m.write(sys.argv[2])\n";
    let (t, u) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (d, user) = (t.path(), u.path().join("user.toml"));
    let (a, b) = (u.path().join("a.ifc"), u.path().join("b.ifc"));
    let made = Command::new(py)
        .args(["-c", gen])
        .arg(&a)
        .arg(&b)
        .output()
        .unwrap();
    if !made.status.success() {
        eprintln!(
            "SKIPPED: IfcOpenShell is not installed ({})",
            String::from_utf8_lossy(&made.stderr)
                .lines()
                .last()
                .unwrap_or("")
        );
        return;
    }
    ok(d, &user, &["init"]);
    let dest = d.join(".butler/adapters/ifc");
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../adapters-external/ifc"),
        &dest,
    );
    let mf = dest.join("butler-adapter.toml");
    fs::write(
        &mf,
        fs::read_to_string(&mf)
            .unwrap()
            .replace("\"python\"", &format!("\"{py}\"")),
    )
    .unwrap();
    fs::copy(&a, d.join("m.ifc")).unwrap();
    ok(d, &user, &["commit", "-m", "base"]);
    fs::copy(&b, d.join("m.ifc")).unwrap();
    ok(d, &user, &["adapters", "trust", "ifc"]);
    let out = ok(d, &user, &["diff", "--format", "json"]);
    let cs: serde_json::Value = serde_json::from_str(out.lines().next().unwrap()).unwrap();
    assert_eq!(cs["adapter"], "ifc", "{out}");
    let ch = cs["changes"].as_array().unwrap();
    assert_eq!(ch.len(), 1, "{out}");
    assert_eq!(
        (
            ch[0]["op"].as_str(),
            ch[0]["kind"].as_str(),
            ch[0]["label"].as_str()
        ),
        (Some("add"), Some("ifcwall"), Some("W2"))
    );
    assert_eq!(
        ch[0]["locator"].as_str().unwrap().len(),
        22,
        "a GlobalId has 22 characters"
    );
}
