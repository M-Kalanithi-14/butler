//! SPEC-004 FR-12: `butler diff --root <rev>` shows what the first version holds; `butler show` points to it.
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn butler(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_butler"))
        .env("CI", "1")
        .current_dir(dir)
        .env(
            "BUTLER_USER_CONFIG",
            dir.join("..").join(format!(
                "{}-user.toml",
                dir.file_name().unwrap().to_string_lossy()
            )),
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

fn history() -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    ok(d, &["init"]);
    ok(d, &["config", "set", "user.name", "T"]);
    fs::write(d.join("rows.csv"), "id,name\n1,Ann\n2,Bo\n").unwrap();
    fs::write(d.join("notes.txt"), "first line\n").unwrap();
    ok(d, &["commit", "-m", "first"]);
    fs::write(d.join("later.txt"), "later\n").unwrap();
    ok(d, &["commit", "-m", "second"]);
    t
}

#[test]
fn root_shows_every_file_as_new_with_its_content() {
    let t = history();
    let d = t.path();
    let first = ok(d, &["--json", "log"]);
    let first: serde_json::Value = serde_json::from_str(&first).unwrap();
    let id = first["commits"].as_array().unwrap().last().unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let text = ok(d, &["diff", "--root", &id]);
    assert!(
        text.contains("added rows.csv") && text.contains("Ann"),
        "{text}"
    );
    assert!(
        text.contains("first line") && !text.contains("later.txt"),
        "{text}"
    );
    // JSON: one change set per file, every change an addition
    let j = ok(d, &["diff", "--root", &id, "--format", "json"]);
    assert_eq!(j.lines().count(), 2);
    assert!(j.lines().all(|l| !l.contains("\"op\":\"modify\"")));
    // HTML
    let h = ok(d, &["diff", "--root", &id, "--format", "html"]);
    assert!(h.contains("Ann") && h.contains("first line"));
    // one path only, and the default is HEAD
    let one = ok(d, &["diff", "--root", &id, "--", "rows.csv"]);
    assert!(!one.contains("notes.txt"));
    assert!(ok(d, &["diff", "--root"]).contains("later.txt"));
    // two versions with --root is a mistake
    let o = butler(d, &["diff", "--root", &id, &id]);
    assert!(!o.status.success());
}

#[test]
fn show_of_the_first_version_points_to_diff_root() {
    let t = history();
    let d = t.path();
    let j: serde_json::Value = serde_json::from_str(&ok(d, &["--json", "log"])).unwrap();
    let id = j["commits"].as_array().unwrap().last().unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let s = ok(d, &["show", &id]);
    assert!(
        s.contains("added") && s.contains("First version: everything in it is new"),
        "{s}"
    );
    assert!(s.contains(&format!("butler diff --root {}", &id[..12])));
    assert!(!ok(d, &["show"]).contains("First version"));
}
