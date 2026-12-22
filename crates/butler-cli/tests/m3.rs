//! M3 acceptance tests: adapters and `diff` (SPEC §14 M3).
use std::fs;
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
fn repo(files: &[(&str, &str)]) -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    ok(t.path(), &["init"]);
    for (n, c) in files {
        fs::write(t.path().join(n), c).unwrap();
    }
    ok(t.path(), &["commit", "-m", "base"]);
    t
}
fn changesets(d: &Path, args: &[&str]) -> Vec<serde_json::Value> {
    ok(d, args)
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

#[test]
fn a2_csv_with_key_attribute() {
    let t = repo(&[
        (".butlerattributes", "*.csv key=id\n"),
        ("p.csv", "id,name,load\n1,a,10\n2,b,20\n3,c,30\n"),
    ]);
    let d = t.path();
    fs::write(d.join("p.csv"), "id,name,load\n3,c,30\n1,a,10\n2,b,20\n").unwrap();
    assert!(
        ok(d, &["diff", "--format", "json"]).trim().is_empty()
            || changesets(d, &["diff", "--format", "json"])[0]["changes"]
                .as_array()
                .unwrap()
                .is_empty()
    );
    fs::write(d.join("p.csv"), "id,name,load\n3,c,30\n1,a,10\n2,b,25\n").unwrap();
    let cs = changesets(d, &["diff", "--format", "json"]);
    assert_eq!(cs.len(), 1);
    let ch = cs[0]["changes"].as_array().unwrap();
    assert_eq!(ch.len(), 1);
    assert_eq!(ch[0]["op"], "modify");
    assert_eq!(ch[0]["locator"], "row=id:2,col=load");
    assert_eq!(cs[0]["adapter"], "csv");
}

#[test]
fn a3_notebook_rerun_shows_nothing() {
    let nb = |n: u32| {
        format!(
            r#"{{"nbformat":4,"nbformat_minor":5,"metadata":{{}},"cells":[{{"id":"a","cell_type":"code","source":"x=1","execution_count":{n},"metadata":{{}},"outputs":[]}}]}}"#
        )
    };
    let t = repo(&[("n.ipynb", &nb(1))]);
    let d = t.path();
    fs::write(d.join("n.ipynb"), nb(9)).unwrap();
    let o = ok(d, &["diff"]);
    assert!(o.contains("no meaningful changes"), "{o}");
    fs::write(d.join("n.ipynb"), nb(9).replace("x=1", "x=2")).unwrap();
    assert!(ok(d, &["diff"]).contains("cell_source"));
}

#[test]
fn text_diff_between_revisions_paths_and_stat() {
    let t = repo(&[("a.txt", "one\ntwo\nthree\n"), ("b.txt", "same\n")]);
    let d = t.path();
    fs::write(d.join("a.txt"), "one\n2\nthree\nfour\n").unwrap();
    fs::write(d.join("new.md"), "# hi\n").unwrap();
    fs::remove_file(d.join("b.txt")).unwrap();
    ok(d, &["commit", "-m", "two"]);
    let out = ok(d, &["diff", "HEAD~1", "HEAD"]);
    assert!(
        out.contains("modified a.txt (text)")
            && out.contains("added new.md")
            && out.contains("deleted b.txt"),
        "{out}"
    );
    let only = ok(d, &["diff", "HEAD~1", "HEAD", "--", "a.txt"]);
    assert!(!only.contains("new.md"));
    assert!(ok(d, &["diff", "HEAD~1", "HEAD", "--stat"]).contains("a.txt | modified text"));
    // one revision against the working tree
    fs::write(d.join("a.txt"), "changed\n").unwrap();
    assert!(ok(d, &["diff", "HEAD"]).contains("modified a.txt"));
    assert!(ok(d, &["diff", "--format", "html"]).starts_with("<!doctype html>"));
    assert_eq!(
        butler(d, &["diff", "--format", "bogus"]).status.code(),
        Some(1)
    );
}

#[test]
fn corrupt_file_falls_back_to_binary_with_a_warning() {
    let t = repo(&[("bad.json", "{\"a\": 1}")]);
    let d = t.path();
    fs::write(d.join("bad.json"), "{\"a\": ").unwrap();
    let o = butler(d, &["diff"]);
    assert!(o.status.success());
    let (out, err) = (
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr),
    );
    assert!(
        err.contains("adapter 'json' failed") && out.contains("binary"),
        "{out} {err}"
    );
}

#[test]
fn a5_json_output_matches_the_schema() {
    let schema: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/schemas/changeset.schema.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let v = jsonschema::validator_for(&schema).unwrap();
    let t = repo(&[
        ("a.txt", "x\ny\n"),
        ("c.csv", "a,b\n1,2\n"),
        ("j.json", "{\"k\":1}"),
        ("gone.txt", "g"),
    ]);
    let d = t.path();
    fs::write(d.join("a.txt"), "x\nz\n").unwrap();
    fs::write(d.join("c.csv"), "a,b\n1,3\n").unwrap();
    fs::write(d.join("j.json"), "{\"k\":2}").unwrap();
    fs::write(d.join("new.txt"), "n").unwrap();
    fs::remove_file(d.join("gone.txt")).unwrap();
    let all = changesets(d, &["diff", "--format", "json"]);
    assert_eq!(all.len(), 5);
    for c in &all {
        assert!(v.is_valid(c), "invalid changeset {c}");
    }
}

#[test]
fn adapters_list_and_test() {
    let t = repo(&[("a.csv", "a,b\n1,2\n")]);
    let d = t.path();
    let l = ok(d, &["adapters", "list"]);
    for id in ["text", "csv", "json", "ipynb", "binary"] {
        assert!(l.contains(id), "{l}");
    }
    let o = ok(d, &["adapters", "test", "a.csv"]);
    assert!(o.contains("selected: csv"), "{o}");
}
