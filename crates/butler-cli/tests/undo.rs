//! SPEC-004 T-2 tests: revert, pick, stash and amend (FR-3 to FR-6, AC-3, NFR-2).
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

/// Each test folder gets its own user config. The signing key sits next to it, so a key made in
/// one test does not make the commits of another test signed.
fn user_config(dir: &Path) -> std::path::PathBuf {
    let tag: String = dir
        .display()
        .to_string()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let d = std::env::temp_dir().join("butler-undo-tests").join(tag);
    fs::create_dir_all(&d).unwrap();
    d.join("config.toml")
}

fn butler(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_butler"))
        .env("CI", "1")
        .current_dir(dir)
        .env("BUTLER_USER_CONFIG", user_config(dir))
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
/// Runs butler, expects failure, and returns its error text.
fn fail(dir: &Path, args: &[&str]) -> String {
    let o = butler(dir, args);
    assert!(!o.status.success(), "butler {args:?} should have failed");
    String::from_utf8_lossy(&o.stderr).into_owned()
}
fn json(dir: &Path, args: &[&str]) -> serde_json::Value {
    let mut full = vec!["--json"];
    full.extend_from_slice(args);
    serde_json::from_str(&ok(dir, &full)).unwrap()
}
/// Commits of the current branch, newest first.
fn log(dir: &Path) -> Vec<serde_json::Value> {
    json(dir, &["log"])["commits"].as_array().unwrap().clone()
}
fn setup() -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    ok(t.path(), &["init"]);
    ok(t.path(), &["config", "set", "user.name", "T"]);
    t
}
fn put(d: &Path, name: &str, text: &str) {
    fs::write(d.join(name), text).unwrap();
}
fn read(d: &Path, name: &str) -> String {
    fs::read_to_string(d.join(name)).unwrap()
}
fn commit(d: &Path, msg: &str) {
    ok(d, &["commit", "-m", msg]);
}

#[test]
fn revert_undoes_a_version_as_a_new_version_and_refuses_the_first() {
    let t = setup();
    let d = t.path();
    put(d, "a.txt", "alpha\n");
    commit(d, "first");
    put(d, "a.txt", "alpha\nbeta\n");
    commit(d, "add beta");
    ok(d, &["revert", "HEAD"]);
    assert_eq!(read(d, "a.txt"), "alpha\n");
    let l = log(d);
    assert_eq!(l.len(), 3, "revert adds a version");
    assert_eq!(l[0]["parents"].as_array().unwrap().len(), 1);
    assert!(l[0]["message"]
        .as_str()
        .unwrap()
        .starts_with("Revert \"add beta\""));
    let e = fail(d, &["revert", "HEAD~2"]);
    assert!(e.contains("first version"), "{e}");
    let e = fail(d, &["revert", "HEAD~1"]);
    assert!(e.contains("nothing to apply"), "{e}");
    assert_eq!(log(d).len(), 3, "a refused revert adds no version");
    assert!(!ok(d, &["status"]).contains("conflict"));
}

#[test]
fn revert_conflict_uses_the_resolve_flow_and_one_parent() {
    let t = setup();
    let d = t.path();
    put(d, "a.txt", "x\n");
    commit(d, "v1");
    put(d, "a.txt", "y\n");
    commit(d, "v2");
    put(d, "a.txt", "z\n");
    commit(d, "v3");
    let e = fail(d, &["revert", "HEAD~1"]);
    assert!(e.contains("conflict"), "{e}");
    put(d, "a.txt", "x and z\n");
    ok(d, &["resolve", "a.txt"]);
    commit(d, "undo v2 by hand");
    assert_eq!(read(d, "a.txt"), "x and z\n");
    let l = log(d);
    assert_eq!(l.len(), 4);
    assert_eq!(
        l[0]["parents"].as_array().unwrap().len(),
        1,
        "no second parent"
    );
    assert!(!ok(d, &["status"]).contains("conflict"));
}

#[test]
fn pick_applies_one_version_from_another_branch_and_paths_limit_it() {
    let t = setup();
    let d = t.path();
    put(d, "a.txt", "one\n");
    put(d, "c.txt", "c\n");
    commit(d, "base");
    ok(d, &["switch", "-c", "draft"]);
    put(d, "a.txt", "one\ntwo\n");
    put(d, "c.txt", "c changed\n");
    commit(d, "draft work");
    let draft = log(d)[0]["id"].as_str().unwrap().to_string();
    ok(d, &["switch", "main"]);
    put(d, "b.txt", "b\n");
    commit(d, "main work");
    ok(d, &["pick", &draft, "--", "a.txt"]);
    assert_eq!(read(d, "a.txt"), "one\ntwo\n");
    assert_eq!(read(d, "b.txt"), "b\n");
    assert_eq!(read(d, "c.txt"), "c\n", "paths limit the pick");
    // main: base, main work, the pick
    assert_eq!(log(d).len(), 3);
    let e = fail(d, &["pick", &draft, "--", "nothing.txt"]);
    assert!(e.contains("matches no file"), "{e}");
}

#[test]
fn stash_push_pop_list_and_drop() {
    let t = setup();
    let d = t.path();
    put(d, "a.txt", "one\n");
    commit(d, "first");
    put(d, "a.txt", "work A\n");
    ok(d, &["stash", "push", "-m", "one"]);
    assert_eq!(read(d, "a.txt"), "one\n", "folder back at the version");
    put(d, "a.txt", "work B\n");
    ok(d, &["stash", "-m", "two"]);
    let s = json(d, &["stash", "list"])["stashes"].clone();
    assert_eq!(s[0]["message"], "two");
    assert_eq!(s[1]["message"], "one");
    ok(d, &["stash", "drop", "0"]);
    assert_eq!(
        json(d, &["stash", "list"])["stashes"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    // the dropped stash was the newest; the one left holds "work A"
    ok(d, &["stash", "pop"]);
    assert_eq!(read(d, "a.txt"), "work A\n");
    assert!(json(d, &["stash", "list"])["stashes"]
        .as_array()
        .unwrap()
        .is_empty());
    let e = fail(d, &["stash", "pop"]);
    assert!(e.contains("no stash 0"), "{e}");
}

#[test]
fn stash_refuses_a_clean_folder_and_pop_refuses_a_dirty_one() {
    let t = setup();
    let d = t.path();
    put(d, "a.txt", "one\n");
    commit(d, "first");
    assert!(fail(d, &["stash"]).contains("no local changes"));
    put(d, "a.txt", "work\n");
    ok(d, &["stash", "push", "-m", "kept"]);
    put(d, "a.txt", "other\n");
    assert!(fail(d, &["stash", "pop"]).contains("uncommitted"));
}

#[test]
fn stash_is_never_pushed_cloned_or_exported() {
    if Command::new("git").arg("--version").output().is_err() {
        eprintln!("skipped export part: no git on PATH");
    }
    let t = setup();
    let d = t.path();
    // the shared folder is outside the project: a remote inside it is refused
    let rt = tempfile::tempdir().unwrap();
    let remote = rt.path().join("shared");
    fs::create_dir(&remote).unwrap();
    put(d, "a.txt", "one\n");
    commit(d, "first");
    put(d, "a.txt", "secret draft\n");
    let id = json(d, &["stash", "push", "-m", "secret"])["id"]
        .as_str()
        .unwrap()
        .to_string();
    ok(d, &["remote", "add", "origin", remote.to_str().unwrap()]);
    ok(d, &["push"]);
    // no file on the remote names or holds the stash
    let mut stack = vec![remote.clone()];
    while let Some(p) = stack.pop() {
        for e in fs::read_dir(&p).unwrap().flatten() {
            let path = e.path();
            if path.is_dir() {
                stack.push(path);
            } else if let Ok(text) = fs::read_to_string(&path) {
                assert!(!text.contains(&id), "stash id found in {}", path.display());
            }
        }
    }
    let c = t.path().join("clone");
    ok(
        t.path(),
        &["clone", remote.to_str().unwrap(), c.to_str().unwrap()],
    );
    assert!(json(&c, &["stash", "list"])["stashes"]
        .as_array()
        .unwrap()
        .is_empty());
    if Command::new("git").arg("--version").output().is_ok() {
        let out = t.path().join("git-out");
        ok(d, &["export", "git", out.to_str().unwrap()]);
        let refs = Command::new("git")
            .current_dir(&out)
            .args(["for-each-ref", "--format=%(refname)"])
            .output()
            .unwrap();
        assert!(!String::from_utf8_lossy(&refs.stdout).contains("stash"));
    }
}

#[test]
fn amend_changes_message_and_folds_in_the_folder() {
    let t = setup();
    let d = t.path();
    put(d, "a.txt", "one\n");
    commit(d, "old message");
    put(d, "a.txt", "one\ntwo\n");
    ok(d, &["commit", "--amend", "-m", "new message"]);
    let l = log(d);
    assert_eq!(l.len(), 1);
    assert_eq!(l[0]["message"], "new message");
    let out = t.path().join("restored");
    fs::create_dir(&out).unwrap();
    ok(
        d,
        &[
            "restore",
            "a.txt",
            "--rev",
            "HEAD",
            "--to",
            out.to_str().unwrap(),
        ],
    );
    assert_eq!(read(&out, "a.txt"), "one\ntwo\n");
}

#[test]
fn amend_is_refused_for_a_tagged_version() {
    let t = setup();
    let d = t.path();
    put(d, "a.txt", "one\n");
    commit(d, "first");
    ok(d, &["tag", "v1"]);
    let e = fail(d, &["commit", "--amend", "-m", "changed"]);
    assert!(e.contains("tag or milestone"), "{e}");
    assert_eq!(log(d)[0]["message"], "first");
}

#[test]
fn amend_is_refused_for_a_pushed_version() {
    let t = setup();
    let d = t.path();
    // the shared folder is outside the project: a remote inside it is refused
    let rt = tempfile::tempdir().unwrap();
    let remote = rt.path().join("shared");
    fs::create_dir(&remote).unwrap();
    put(d, "a.txt", "one\n");
    commit(d, "first");
    ok(d, &["remote", "add", "origin", remote.to_str().unwrap()]);
    ok(d, &["push"]);
    let e = fail(d, &["commit", "--amend", "-m", "changed"]);
    assert!(e.contains("pushed"), "{e}");
}

#[test]
fn amend_is_refused_for_a_signed_and_for_a_reviewed_version() {
    let t = setup();
    let d = t.path();
    put(d, "a.txt", "one\n");
    commit(d, "unsigned");
    ok(d, &["keys", "generate"]);
    ok(d, &["review", "request", "HEAD", "-m", "please check it"]);
    let e = fail(d, &["commit", "--amend", "-m", "changed"]);
    assert!(e.contains("reviewed"), "{e}");
    put(d, "a.txt", "one\ntwo\n");
    commit(d, "signed");
    let e = fail(d, &["commit", "--amend", "-m", "changed"]);
    assert!(e.contains("signed"), "{e}");
}

#[test]
fn amend_is_refused_in_the_clinical_profile() {
    let t = setup();
    let d = t.path();
    put(d, "a.txt", "one\n");
    commit(d, "first");
    ok(d, &["config", "set", "profile.name", "clinical"]);
    let e = fail(d, &["commit", "--amend", "-m", "changed"]);
    assert!(e.contains("clinical profile"), "{e}");
    assert_eq!(log(d)[0]["message"], "first");
}

#[test]
fn revert_and_pick_refuse_before_writing_when_the_lock_rule_fails() {
    let t = tempfile::tempdir().unwrap();
    let remote = t.path().join("shared");
    fs::create_dir(&remote).unwrap();
    let (a, b) = (t.path().join("a"), t.path().join("b"));
    ok(t.path(), &["init", "a"]);
    ok(&a, &["config", "set", "user.name", "A"]);
    put(&a, ".butlerattributes", "*.dat policy=lock\n");
    put(&a, "m.dat", "v1\n");
    commit(&a, "base");
    ok(&a, &["remote", "add", "origin", remote.to_str().unwrap()]);
    ok(&a, &["push"]);
    ok(
        t.path(),
        &["clone", remote.to_str().unwrap(), b.to_str().unwrap()],
    );
    ok(&b, &["config", "set", "user.name", "B"]);
    ok(&b, &["config", "set", "commit.enforce_locks", "true"]);
    // A edits the locked file on a feature branch; B's main stays at the base after pull
    ok(&a, &["switch", "-c", "feature"]);
    ok(&a, &["lock", "m.dat"]);
    put(&a, "m.dat", "v2\n");
    commit(&a, "edit by A");
    let v2 = log(&a)[0]["id"].as_str().unwrap().to_string();
    ok(&a, &["push", "origin", "feature"]);
    ok(&a, &["switch", "main"]);
    ok(&b, &["pull"]);
    let e = fail(&b, &["pick", &v2]);
    assert!(e.contains("without a lock"), "{e}");
    assert_eq!(read(&b, "m.dat"), "v1\n", "refused pick writes nothing");
    assert_eq!(log(&b).len(), 1);
    // A releases the lock; reverting A's own edit is refused the same way
    ok(&a, &["switch", "feature"]);
    ok(&a, &["unlock", "m.dat"]);
    ok(&a, &["config", "set", "commit.enforce_locks", "true"]);
    let e = fail(&a, &["revert", "HEAD"]);
    assert!(e.contains("without a lock"), "{e}");
    assert_eq!(read(&a, "m.dat"), "v2\n", "refused revert writes nothing");
    assert_eq!(log(&a).len(), 2);
}

#[test]
fn stash_pop_conflict_keeps_the_stash_until_the_merge_is_finished() {
    let t = setup();
    let d = t.path();
    put(d, "a.txt", "x\n");
    commit(d, "v1");
    put(d, "a.txt", "mine\n");
    ok(d, &["stash", "push", "-m", "mine"]);
    put(d, "a.txt", "other\n");
    commit(d, "v2");
    let e = fail(d, &["stash", "pop"]);
    assert!(e.contains("conflict"), "{e}");
    assert_eq!(
        json(d, &["stash", "list"])["stashes"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(d.join(".butler").join("MERGE_STATE.json").exists());
    put(d, "a.txt", "fixed\n");
    ok(d, &["resolve", "a.txt"]);
    commit(d, "pop fixed");
    ok(d, &["stash", "drop", "0"]);
    assert!(json(d, &["stash", "list"])["stashes"]
        .as_array()
        .unwrap()
        .is_empty());
    assert_eq!(read(d, "a.txt"), "fixed\n");
    assert_eq!(log(d).len(), 3);
}

/// Needs test-hooks: gc with an age of 0 collects every unreachable object at once.
#[cfg(feature = "test-hooks")]
#[test]
fn stash_survives_gc_that_collects_unreachable_objects_at_once() {
    let t = setup();
    let d = t.path();
    put(d, "a.txt", "one\n");
    commit(d, "first");
    put(d, "a.txt", "work\n");
    ok(d, &["stash", "push", "-m", "keep"]);
    let o = Command::new(env!("CARGO_BIN_EXE_butler"))
        .env("CI", "1")
        .env("BUTLER_GC_KEEP_SECS", "0")
        .env("BUTLER_USER_CONFIG", user_config(d))
        .current_dir(d)
        .arg("gc")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    ok(d, &["stash", "pop"]);
    assert_eq!(read(d, "a.txt"), "work\n");
}

/// Runs butler with extra environment variables (fault injection in test-hooks builds).
#[cfg(feature = "test-hooks")]
fn run_env(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_butler"));
    c.env("CI", "1")
        .env("BUTLER_USER_CONFIG", user_config(dir))
        .current_dir(dir);
    for (k, v) in env {
        c.env(k, v);
    }
    c.args(args).output().unwrap()
}

/// A failure after the files were written puts the candidate files back and keeps the stash.
#[cfg(feature = "test-hooks")]
#[test]
fn stash_pop_failure_after_writing_restores_the_folder_and_keeps_the_stash() {
    let t = setup();
    let d = t.path();
    put(d, "a.txt", "one\n");
    commit(d, "first");
    put(d, "a.txt", "work\n");
    ok(d, &["stash", "push", "-m", "keep"]);
    let o = run_env(
        d,
        &["stash", "pop"],
        &[("BUTLER_FAULT_AT", "stash_pop_after_write")],
    );
    assert!(!o.status.success());
    assert!(String::from_utf8_lossy(&o.stderr).contains("injected fault"));
    assert_eq!(read(d, "a.txt"), "one\n", "folder put back");
    assert_eq!(
        json(d, &["stash", "list"])["stashes"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(!d.join(".butler").join("MERGE_STATE.json").exists());
    ok(d, &["stash", "pop"]);
    assert_eq!(read(d, "a.txt"), "work\n");
}

/// A reset that fails undoes the whole stash: the work stays in the folder and no stash is left behind.
#[cfg(feature = "test-hooks")]
#[test]
fn stash_push_reset_failure_leaves_no_stash_and_the_work_in_place() {
    let t = setup();
    let d = t.path();
    put(d, "a.txt", "one\n");
    commit(d, "first");
    put(d, "a.txt", "work\n");
    let o = run_env(
        d,
        &["stash", "push", "-m", "keep"],
        &[("BUTLER_FAULT_AT", "stash_push_reset")],
    );
    assert!(!o.status.success());
    let err = String::from_utf8_lossy(&o.stderr).into_owned();
    assert!(
        err.contains("injected fault") && !err.contains("integrity"),
        "{err}"
    );
    assert_eq!(
        read(d, "a.txt"),
        "work\n",
        "the work is still in the folder"
    );
    assert!(json(d, &["stash", "list"])["stashes"]
        .as_array()
        .unwrap()
        .is_empty());
    ok(d, &["stash", "push", "-m", "again"]);
    assert_eq!(read(d, "a.txt"), "one\n");
}

#[test]
fn amend_is_refused_when_a_remote_cannot_be_read() {
    let t = setup();
    let d = t.path();
    // the shared folder is outside the project: a remote inside it is refused
    let rt = tempfile::tempdir().unwrap();
    let remote = rt.path().join("shared");
    let moved = rt.path().join("shared-moved");
    fs::create_dir(&remote).unwrap();
    put(d, "a.txt", "one\n");
    commit(d, "first");
    ok(d, &["remote", "add", "origin", remote.to_str().unwrap()]);
    ok(d, &["push"]);
    // the remote is unplugged: its refs cannot be checked, so the amend is refused
    fs::rename(&remote, &moved).unwrap();
    let e = fail(d, &["commit", "--amend", "-m", "changed"]);
    assert!(e.contains("cannot check") && e.contains("revert"), "{e}");
    assert_eq!(log(d)[0]["message"], "first");
}

#[test]
fn clinical_stash_drop_is_allowed_and_written_to_the_audit_log() {
    fn find(dir: &Path, name: &str) -> Option<std::path::PathBuf> {
        for e in fs::read_dir(dir).ok()?.flatten() {
            let p = e.path();
            if p.is_dir() {
                if let Some(f) = find(&p, name) {
                    return Some(f);
                }
            } else if p.file_name().is_some_and(|n| n == name) {
                return Some(p);
            }
        }
        None
    }
    let t = setup();
    let d = t.path();
    put(d, "a.txt", "one\n");
    ok(d, &["config", "set", "profile.name", "clinical"]);
    ok(
        d,
        &["commit", "-m", "first", "--reason", "initial sample record"],
    );
    put(d, "a.txt", "work\n");
    let id = json(d, &["stash", "push", "-m", "keep"])["id"]
        .as_str()
        .unwrap()
        .to_string();
    ok(d, &["stash", "drop", "0"]);
    let log_file = find(d, "audit.log").expect("audit log");
    let text = fs::read_to_string(log_file).unwrap();
    assert!(text.contains(&format!("stash dropped {id}")), "{text}");
}

#[test]
fn resolve_keep_mine_and_theirs_finish_a_two_file_merge() {
    let t = setup();
    let d = t.path();
    put(d, "a.txt", "alpha\nbeta\n");
    put(d, "b.txt", "one\ntwo\n");
    commit(d, "base");
    ok(d, &["switch", "-c", "draft"]);
    put(d, "a.txt", "alpha\nDRAFT\n");
    put(d, "b.txt", "one\nDRAFT2\n");
    commit(d, "draft work");
    ok(d, &["switch", "main"]);
    put(d, "a.txt", "alpha\nMAIN\n");
    put(d, "b.txt", "one\nMAIN2\n");
    commit(d, "main work");
    let e = fail(d, &["merge", "draft"]);
    assert!(e.contains("a.txt") && e.contains("b.txt"), "{e}");
    // --json: "resolved" stays one path (the first when several are given); "resolved_paths" has all
    let j = json(d, &["resolve", "--keep", "mine", "a.txt"]);
    assert_eq!(j["resolved"], "a.txt");
    assert_eq!(j["resolved_paths"], serde_json::json!(["a.txt"]));
    let j = json(d, &["resolve", "--keep", "theirs", "b.txt"]);
    assert_eq!(j["resolved"], "b.txt");
    assert_eq!(read(d, "a.txt"), "alpha\nMAIN\n");
    assert_eq!(read(d, "b.txt"), "one\nDRAFT2\n");
    commit(d, "merged draft");
    assert_eq!(log(d)[0]["message"], "merged draft");
    // a side name other than mine or theirs is refused by the parser
    fail(d, &["resolve", "--keep", "both", "a.txt"]);
}

#[test]
fn stash_drop_by_id_removes_that_stash_even_after_another_was_pushed() {
    let t = setup();
    let d = t.path();
    put(d, "a.txt", "one\n");
    commit(d, "first");
    put(d, "a.txt", "work A\n");
    ok(d, &["stash", "push", "-m", "A"]);
    let a = json(d, &["stash", "list"])["stashes"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    put(d, "a.txt", "work B\n");
    ok(d, &["stash", "push", "-m", "B"]);
    // A is now at index 1; the id still finds it
    ok(d, &["stash", "drop", "--id", &a]);
    let s = json(d, &["stash", "list"])["stashes"].clone();
    assert_eq!(s.as_array().unwrap().len(), 1);
    assert_eq!(s[0]["message"], "B");
    let e = fail(d, &["stash", "drop", "--id", &a]);
    assert!(e.contains("no stash with id"), "{e}");
}

#[test]
fn stash_id_must_be_four_hex_characters_and_one_match() {
    let t = setup();
    let d = t.path();
    put(d, "a.txt", "one\n");
    commit(d, "first");
    put(d, "a.txt", "work A\n");
    ok(d, &["stash", "push", "-m", "A"]);
    let id = json(d, &["stash", "list"])["stashes"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    for short in ["0", "2", &id[..1], &id[..3]] {
        let e = fail(d, &["stash", "drop", "--id", short]);
        assert!(
            e.contains("butler stash drop 0") && e.contains("butler stash list"),
            "{e}"
        );
        let e = fail(d, &["stash", "pop", "--id", short]);
        assert!(e.contains("butler stash drop 0"), "{e}");
    }
    // nothing was dropped, and the list shows the short id at the end of the line
    let l = ok(d, &["stash", "list"]);
    assert!(l.contains(&format!("stash 0: A [{}]", &id[..12])), "{l}");
    // a short id of 4 characters works
    ok(d, &["stash", "drop", "--id", &id[..4]]);
    assert!(json(d, &["stash", "list"])["stashes"]
        .as_array()
        .unwrap()
        .is_empty());
}

#[test]
fn resolve_keep_refuses_a_conflict_that_is_already_resolved() {
    let t = setup();
    let d = t.path();
    put(d, "a.txt", "x\n");
    commit(d, "v1");
    put(d, "a.txt", "y\n");
    commit(d, "v2");
    put(d, "a.txt", "z\n");
    commit(d, "v3");
    fail(d, &["revert", "HEAD~1"]);
    put(d, "a.txt", "my edit\n");
    ok(d, &["resolve", "a.txt"]);
    let e = fail(d, &["resolve", "--keep", "theirs", "a.txt"]);
    assert!(e.contains("already resolved"), "{e}");
    assert_eq!(read(d, "a.txt"), "my edit\n");
}

/// Every file under `dir`, recursively.
fn files(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut v = vec![];
    for e in fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            v.extend(files(&p));
        } else {
            v.push(p);
        }
    }
    v
}

/// SPEC-004 FR-43 (a): a folder of refs that cannot be read is not "no refs". `gc` stops and removes
/// nothing, even when every object is old. (A plain file in place of the folder fails to list on
/// Windows and Unix alike.)
#[test]
fn gc_with_unreadable_branch_refs_stops_and_removes_no_object() {
    let t = setup();
    let d = t.path();
    put(d, "a.txt", "one\n");
    commit(d, "first");
    let loose = d.join(".butler/objects/loose");
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(30 * 24 * 3600);
    for p in files(&loose) {
        fs::File::options()
            .write(true)
            .open(p)
            .unwrap()
            .set_modified(old)
            .unwrap();
    }
    let before = files(&loose).len();
    assert!(before > 0);
    let br = d.join(".butler/refs/branches");
    let saved = d.join(".butler/refs/branches.saved");
    fs::rename(&br, &saved).unwrap();
    fs::write(&br, "not a folder").unwrap();
    for args in [&["gc"][..], &["branch"], &["log"]] {
        let e = fail(d, args);
        assert!(e.contains("branches"), "{args:?}: {e}");
    }
    assert_eq!(files(&loose).len(), before, "no object was removed");
    fs::remove_file(&br).unwrap();
    fs::rename(&saved, &br).unwrap();
    ok(d, &["gc"]);
    assert_eq!(log(d).len(), 1);
}
