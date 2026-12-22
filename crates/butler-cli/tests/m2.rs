//! M2 acceptance tests: status, index cache, ignore, partial commit, renames, config (SPEC §14 M2).
use std::fs;
use std::path::Path;
use std::process::{Command, Output};
use std::time::Instant;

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
fn status(d: &Path) -> serde_json::Value {
    serde_json::from_str(&ok(d, &["status", "--ignored", "--json"])).unwrap()
}
fn names(v: &serde_json::Value, k: &str) -> Vec<String> {
    v[k].as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_string())
        .collect()
}

#[test]
fn a1_status_of_10000_unchanged_files_is_fast() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    ok(d, &["init"]);
    for i in 0..10_000 {
        let p = d.join(format!("d{}/f{i}.txt", i % 100));
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, format!("file {i}")).unwrap();
    }
    ok(d, &["commit", "-m", "many"]);
    ok(d, &["status"]); // warm the cache
    let start = Instant::now();
    let out = ok(d, &["status"]);
    let secs = start.elapsed().as_secs_f64();
    assert!(out.contains("Nothing changed"), "{out}");
    println!("status of 10000 files: {secs:.3} s");
    if cfg!(target_os = "linux") {
        assert!(secs < 1.0, "status took {secs} s");
    }
}

#[test]
fn a2_racy_change_in_the_same_mtime_tick_is_detected() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    ok(d, &["init"]);
    let f = d.join("r.txt");
    fs::write(&f, "aaaa").unwrap();
    ok(d, &["commit", "-m", "one"]);
    let mtime = fs::metadata(&f).unwrap().modified().unwrap();
    fs::write(&f, "bbbb").unwrap(); // same size
    fs::File::options()
        .write(true)
        .open(&f)
        .unwrap()
        .set_modified(mtime)
        .unwrap();
    let s = status(d);
    assert_eq!(names(&s, "modified"), vec!["r.txt"]);
}

#[test]
fn a3_default_ignores_and_user_rules() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    ok(d, &["init"]);
    for n in [
        "~$report.docx",
        ".~lock.x.xlsx#",
        "model.0001.rvt",
        "Thumbs.db",
    ] {
        fs::write(d.join(n), "x").unwrap();
    }
    fs::write(d.join("keep.txt"), "x").unwrap();
    let s = status(d);
    assert_eq!(names(&s, "added"), vec!["keep.txt"]);
    assert_eq!(names(&s, "ignored").len(), 4);
    ok(d, &["commit", "-m", "one"]);
    fs::write(d.join(".butlerignore"), "*.log\n").unwrap();
    fs::write(d.join("a.log"), "x").unwrap();
    assert_eq!(names(&status(d), "added"), vec![".butlerignore"]);
}

#[test]
fn a4_partial_commit_leaves_other_changes() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    ok(d, &["init"]);
    fs::create_dir_all(d.join("path")).unwrap();
    fs::write(d.join("path/a"), "a1").unwrap();
    fs::write(d.join("b"), "b1").unwrap();
    ok(d, &["commit", "-m", "base"]);
    fs::write(d.join("path/a"), "a2").unwrap();
    fs::write(d.join("b"), "b2").unwrap();
    fs::write(d.join("c"), "new").unwrap();
    ok(d, &["commit", "-m", "only a", "path/a"]);
    let s = status(d);
    assert_eq!(names(&s, "modified"), vec!["b"]);
    assert_eq!(names(&s, "added"), vec!["c"]);
    let shown = ok(d, &["show", "HEAD"]);
    assert!(
        shown.contains("path/a") && !shown.contains("  b"),
        "{shown}"
    );
    assert_eq!(
        butler(d, &["commit", "-m", "x", "nope"]).status.code(),
        Some(1)
    );
    // a deleted file can be committed by path
    fs::remove_file(d.join("b")).unwrap();
    ok(d, &["commit", "-m", "del b", "b"]);
    assert!(names(&status(d), "deleted").is_empty());
}

#[test]
fn a5_exact_rename_is_reported() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    ok(d, &["init"]);
    fs::write(d.join("old.txt"), "same content").unwrap();
    fs::write(d.join("other.txt"), "other").unwrap();
    ok(d, &["commit", "-m", "one"]);
    fs::rename(d.join("old.txt"), d.join("new.txt")).unwrap();
    let s = status(d);
    assert_eq!(s["renamed"][0]["from"], "old.txt");
    assert_eq!(s["renamed"][0]["to"], "new.txt");
    assert!(names(&s, "added").is_empty() && names(&s, "deleted").is_empty());
}

#[test]
fn a6_status_json_matches_the_schema() {
    let schema: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/schemas/status.schema.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    ok(d, &["init"]);
    fs::write(d.join("a.txt"), "1").unwrap();
    assert!(validator.is_valid(&status(d)));
    ok(d, &["commit", "-m", "1"]);
    fs::rename(d.join("a.txt"), d.join("b.txt")).unwrap();
    fs::write(d.join("c.txt"), "2").unwrap();
    let s = status(d);
    assert!(validator.is_valid(&s), "{s}");
    assert!(!validator.is_valid(&serde_json::json!({"branch": 1})));
}

#[test]
fn config_set_get_list_and_unknown_key_warning() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    ok(d, &["init"]);
    ok(d, &["config", "set", "user.name", "Asha Rao"]);
    assert_eq!(ok(d, &["config", "get", "user.name"]).trim(), "Asha Rao");
    ok(d, &["config", "set", "diff.max_changes", "500"]);
    assert!(ok(d, &["config", "list"]).contains("diff.max_changes = 500"));
    let o = butler(d, &["config", "set", "weird.key", "1", "--json"]);
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert!(v["warnings"][0]
        .as_str()
        .unwrap()
        .contains("unknown config key"));
    assert_eq!(
        butler(d, &["config", "get", "nope.key"]).status.code(),
        Some(1)
    );
    // the author name is used in new commits
    fs::write(d.join("f"), "x").unwrap();
    ok(d, &["commit", "-m", "m"]);
    assert!(ok(d, &["log"]).contains("Asha Rao"));
    // the repository value wins over the user config
    let user = t.path().join("user.toml");
    let o = Command::new(env!("CARGO_BIN_EXE_butler"))
        .env("CI", "1")
        .current_dir(d)
        .env("BUTLER_USER_CONFIG", &user)
        .args(["config", "set", "user.name", "Global", "--global"])
        .output()
        .unwrap();
    assert!(o.status.success());
    let o = Command::new(env!("CARGO_BIN_EXE_butler"))
        .env("CI", "1")
        .current_dir(d)
        .env("BUTLER_USER_CONFIG", &user)
        .args(["config", "get", "user.name"])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), "Asha Rao");
}
