//! SPEC-004 T-8 tests: `butler autosaves` and autosaves that outlive a save (FR-17, FR-18, AC-12, AC-13).
//! Synthetic data only.
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn user_config(dir: &Path) -> std::path::PathBuf {
    let tag: String = dir
        .display()
        .to_string()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let d = std::env::temp_dir()
        .join("butler-autosaves-tests")
        .join(tag);
    fs::create_dir_all(&d).unwrap();
    d.join("config.toml")
}
fn run(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_butler"));
    c.env("CI", "1")
        .env("BUTLER_USER_CONFIG", user_config(dir))
        .current_dir(dir);
    for (k, v) in env {
        c.env(k, v);
    }
    c.args(args).output().unwrap()
}
fn ok(dir: &Path, args: &[&str]) -> String {
    let o = run(dir, args, &[]);
    assert!(
        o.status.success(),
        "butler {args:?} failed: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8(o.stdout).unwrap()
}
fn fail(dir: &Path, args: &[&str]) -> String {
    let o = run(dir, args, &[]);
    assert!(!o.status.success(), "butler {args:?} should have failed");
    String::from_utf8_lossy(&o.stderr).into_owned()
}
fn json(dir: &Path, args: &[&str]) -> serde_json::Value {
    let mut full = vec!["--json"];
    full.extend_from_slice(args);
    serde_json::from_str(&ok(dir, &full)).unwrap()
}
fn setup() -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    ok(t.path(), &["init"]);
    ok(t.path(), &["config", "set", "user.name", "T"]);
    fs::write(t.path().join("a.txt"), "base\n").unwrap();
    ok(t.path(), &["commit", "-m", "base"]);
    t
}
/// Starts `watch`, edits `a.txt` and waits until the autosave exists, then kills it (the lock must not
/// outlive it). Waiting for the result, not a fixed time, keeps the tests steady on a loaded machine.
fn autosave_by_watch(d: &Path, text: &str) {
    let before = list_all(d);
    let mut w = Command::new(env!("CARGO_BIN_EXE_butler"))
        .env("CI", "1")
        .env("BUTLER_USER_CONFIG", user_config(d))
        .current_dir(d)
        .args(["watch", "--interval", "1"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(800));
    fs::write(d.join("a.txt"), text).unwrap();
    let start = std::time::Instant::now();
    while list_all(d) == before && start.elapsed().as_secs() < 60 {
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    w.kill().unwrap();
    w.wait().unwrap();
    assert!(list_all(d) > before, "watch made no autosave in 60 s");
}
fn list_all(d: &Path) -> usize {
    json(d, &["autosaves", "--all", "--no-limit"])["autosaves"]
        .as_array()
        .unwrap()
        .len()
}
fn list(d: &Path) -> Vec<serde_json::Value> {
    json(d, &["autosaves"])["autosaves"]
        .as_array()
        .unwrap()
        .clone()
}

#[test]
fn list_show_restore_copy_and_drop() {
    let t = setup();
    let d = t.path();
    autosave_by_watch(d, "first draft\n"); // also proves a killed watch leaves no lock behind
    autosave_by_watch(d, "second draft\n");
    ok(d, &["commit", "-m", "saved"]);
    let l = list(d);
    assert_eq!(l.len(), 2, "both autosaves outlive the save");
    assert!(l
        .iter()
        .all(|a| a["after_save"] == true && a["modified"] == 1));
    let page = json(d, &["autosaves", "--limit", "1"]);
    assert_eq!(
        (
            page["autosaves"].as_array().unwrap().len(),
            page["more"].clone()
        ),
        (1, true.into())
    );
    let page = json(d, &["autosaves", "--limit", "1", "--skip", "1"]);
    assert_eq!(
        (
            page["autosaves"].as_array().unwrap().len(),
            page["more"].clone()
        ),
        (1, false.into())
    );
    let text = ok(d, &["autosaves"]);
    assert!(
        text.contains("before a later save") && text.contains("~1"),
        "{text}"
    );
    assert_eq!(ok(d, &["log"]).lines().count(), 2, "not in the history");
    let first = l
        .iter()
        .find(|a| {
            let id = a["id"].as_str().unwrap();
            let s = ok(d, &["autosaves", "show", &id[..10]]);
            s.contains("first draft")
        })
        .expect("show prints the changes")["id"]
        .as_str()
        .unwrap()
        .to_string();
    // --copy leaves the folder alone and refuses a non-empty folder
    let copy = t.path().join("..").join(format!(
        "copy-{}",
        t.path().file_name().unwrap().to_string_lossy()
    ));
    ok(
        d,
        &[
            "autosaves",
            "restore",
            &first[..10],
            "--copy",
            copy.to_str().unwrap(),
        ],
    );
    assert_eq!(
        fs::read_to_string(copy.join("a.txt")).unwrap(),
        "first draft\n"
    );
    assert_eq!(
        fs::read_to_string(d.join("a.txt")).unwrap(),
        "second draft\n"
    );
    let e = fail(
        d,
        &[
            "autosaves",
            "restore",
            &first[..10],
            "--copy",
            copy.to_str().unwrap(),
        ],
    );
    assert!(e.contains("not empty"), "{e}");
    let _ = fs::remove_dir_all(&copy);
    // restore keeps the present work (AC-13)
    fs::write(d.join("a.txt"), "typed since\n").unwrap();
    let r = json(d, &["autosaves", "restore", &first[..10]]);
    assert_eq!(
        fs::read_to_string(d.join("a.txt")).unwrap(),
        "first draft\n"
    );
    let kept = r["kept_as"].as_str().expect("kept").to_string();
    ok(d, &["autosaves", "restore", &kept[..10]]);
    assert_eq!(
        fs::read_to_string(d.join("a.txt")).unwrap(),
        "typed since\n"
    );
    // drop asks; without --yes and without a terminal nothing happens
    let n = list(d).len();
    let e = fail(d, &["autosaves", "drop", &first[..10]]);
    assert!(e.contains("--yes"), "{e}");
    assert_eq!(list(d).len(), n);
    ok(d, &["autosaves", "drop", &first[..10], "--yes"]);
    assert_eq!(list(d).len(), n - 1);
    // ids: unique prefix of at least 4 characters
    assert!(fail(d, &["autosaves", "show", "zz"]).contains("not an autosave id"));
    assert!(fail(d, &["autosaves", "show", "0000"]).contains("no autosave starts with"));
}

#[test]
fn the_clinical_profile_refuses_with_a_clear_message() {
    let t = setup();
    let d = t.path();
    ok(d, &["config", "set", "profile.name", "clinical"]);
    for args in [
        vec!["autosaves", "show", "abcd"],
        vec!["autosaves", "restore", "abcd"],
        vec!["watch"],
    ] {
        let e = fail(d, &args);
        assert!(e.contains("clinical"), "{args:?}: {e}");
    }
}

#[test]
fn a_second_watch_is_refused_and_names_the_first() {
    let t = setup();
    let d = t.path();
    let mut w = Command::new(env!("CARGO_BIN_EXE_butler"))
        .env("CI", "1")
        .env("BUTLER_USER_CONFIG", user_config(d))
        .current_dir(d)
        .args(["watch", "--interval", "30"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1500));
    let e = fail(d, &["watch"]);
    assert!(
        e.contains("already running") && e.contains("butler watch"),
        "{e}"
    );
    w.kill().unwrap();
    w.wait().unwrap();
}

/// Kill points between keeping the autosaves and finishing the save: nothing is lost and the next
/// save works. Needs the test hooks.
#[cfg(feature = "test-hooks")]
#[test]
fn a_stop_while_keeping_the_autosaves_loses_nothing() {
    for point in ["before_keep_autosave", "after_keep_autosave"] {
        let t = setup();
        let d = t.path();
        autosave_by_watch(d, "draft\n");
        fs::write(d.join("a.txt"), "saved\n").unwrap();
        let o = run(d, &["commit", "-m", "two"], &[("BUTLER_CRASH_AT", point)]);
        assert_eq!(o.status.code(), Some(86), "{point}");
        ok(d, &["fsck", "--full"]);
        assert_eq!(list(d).len(), 1, "{point}: listed exactly once");
        // the next autosave and the next save both work, and the old one is still there
        fs::write(d.join("a.txt"), "later\n").unwrap();
        ok(d, &["commit", "-m", "three"]);
        assert_eq!(list(d).len(), 1, "{point}");
        ok(d, &["gc"]);
        ok(d, &["fsck", "--full"]);
        assert_eq!(list(d).len(), 1, "{point}");
    }
}

/// A failure after one file was written puts back that file and touches no other.
#[cfg(feature = "test-hooks")]
#[test]
fn a_failed_restore_rolls_back_only_what_it_changed() {
    let t = setup();
    let d = t.path();
    fs::write(d.join("b.txt"), "b\n").unwrap();
    ok(d, &["commit", "-m", "b"]);
    fs::write(d.join("a.txt"), "draft a\n").unwrap();
    fs::write(d.join("b.txt"), "draft b\n").unwrap();
    let mut w = Command::new(env!("CARGO_BIN_EXE_butler"))
        .env("CI", "1")
        .env("BUTLER_USER_CONFIG", user_config(d))
        .current_dir(d)
        .args(["watch", "--interval", "1"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let start = std::time::Instant::now();
    while list_all(d) == 0 && start.elapsed().as_secs() < 60 {
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    w.kill().unwrap();
    w.wait().unwrap();
    let id = list(d)[0]["id"].as_str().unwrap().to_string();
    fs::write(d.join("a.txt"), "mine a\n").unwrap();
    fs::write(d.join("b.txt"), "mine b\n").unwrap();
    let before = list(d).len();
    // the second file fails: the first was written and is put back
    let o = run(
        d,
        &["autosaves", "restore", &id[..10]],
        &[("BUTLER_FAULT_AT", "autosave_restore_op_1")],
    );
    assert!(!o.status.success());
    let e = String::from_utf8_lossy(&o.stderr).to_lowercase();
    assert!(!e.contains("fsck") && e.contains("put back"), "{e}");
    assert_eq!(fs::read_to_string(d.join("a.txt")).unwrap(), "mine a\n");
    assert_eq!(fs::read_to_string(d.join("b.txt")).unwrap(), "mine b\n");
    assert_eq!(list(d).len(), before, "no extra autosave");
}

#[test]
fn page_size_zero_and_skip_past_the_end_are_said_plainly() {
    let t = setup();
    let d = t.path();
    autosave_by_watch(d, "draft\n");
    let e = fail(d, &["autosaves", "--limit", "0"]);
    assert!(
        e.contains("--limit must be at least 1") && e.contains("--no-limit"),
        "{e}"
    );
    let out = ok(d, &["autosaves", "--skip", "5"]);
    assert!(
        out.contains("past the end") && out.contains("only 1"),
        "{out}"
    );
}
