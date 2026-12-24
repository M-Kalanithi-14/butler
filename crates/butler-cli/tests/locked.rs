//! A file held open by another program must stop a command before it changes anything: the folder and
//! `butler status` stay exactly as they were, whatever the position of that file in the list (first,
//! middle, last). Windows only (a share mode keeps the file open). Synthetic data only.
#![cfg(windows)]
use std::fs;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::process::{Command, Output};

fn run(dir: &Path, args: &[&str]) -> Output {
    let cfg = std::env::temp_dir().join("butler-locked-tests");
    fs::create_dir_all(&cfg).unwrap();
    Command::new(env!("CARGO_BIN_EXE_butler"))
        .env("CI", "1")
        .env("BUTLER_USER_CONFIG", cfg.join("config.toml"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}
fn ok(dir: &Path, args: &[&str]) -> String {
    let o = run(dir, args);
    assert!(
        o.status.success(),
        "butler {args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8(o.stdout).unwrap()
}
fn put(d: &Path, n: &str, t: &str) {
    fs::write(d.join(n), t).unwrap();
}
fn snapshot(d: &Path) -> Vec<(String, Vec<u8>)> {
    let mut v: Vec<_> = fs::read_dir(d)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name() != ".butler")
        .map(|e| {
            (
                e.file_name().to_string_lossy().into_owned(),
                fs::read(e.path()).unwrap(),
            )
        })
        .collect();
    v.sort();
    v
}
/// 60 files plus the lock-to-be; the change: f00..f19 deleted, f20..f39 and the lock file edited.
fn base(d: &Path, lock: &str) {
    ok(d, &["init"]);
    ok(d, &["config", "set", "user.name", "T"]);
    for i in 0..60 {
        put(d, &format!("f{i:02}.txt"), &format!("file {i}\n"));
    }
    put(d, lock, "lock one\n");
    ok(d, &["commit", "-m", "base"]);
}
fn change(d: &Path, lock: &str) {
    for i in 0..20 {
        fs::remove_file(d.join(format!("f{i:02}.txt"))).unwrap();
    }
    for i in 20..40 {
        put(d, &format!("f{i:02}.txt"), "edited\n");
    }
    put(d, lock, "lock edited\n");
}
fn branch_b2(d: &Path, lock: &str) {
    ok(d, &["switch", "-c", "b2"]);
    change(d, lock);
    ok(d, &["commit", "-m", "chg"]);
    ok(d, &["switch", "main"]);
}

/// Holds `file` open so that nobody else may write it.
fn hold(p: &Path) -> fs::File {
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(1)
        .open(p)
        .unwrap()
}

/// `prepare` makes the repository and returns the command; the command must fail while the file is held,
/// leave folder and status as they were, and work once the file is free.
fn matrix(prepare: impl Fn(&Path, &str) -> Vec<&'static str>) {
    for lock in ["a_lock.txt", "f30_lock.txt", "z_lock.txt"] {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        let args = prepare(d, lock);
        let (before, st) = (snapshot(d), ok(d, &["status"]));
        let held = hold(&d.join(lock));
        let o = run(d, &args);
        assert!(!o.status.success(), "{lock}: {args:?} should fail");
        let err = String::from_utf8_lossy(&o.stderr).into_owned();
        assert!(
            err.contains("open in another program") && err.contains(lock),
            "{lock}: {err}"
        );
        assert_eq!(snapshot(d), before, "{lock}: folder as before");
        assert_eq!(ok(d, &["status"]), st, "{lock}: status as before");
        assert!(
            !d.join(".butler/MERGE_STATE.json").exists(),
            "{lock}: no merge left over"
        );
        drop(held);
        let o = run(d, &args);
        assert!(
            o.status.success(),
            "{lock}: after closing: {}",
            String::from_utf8_lossy(&o.stderr)
        );
    }
}

#[test]
fn switch() {
    matrix(|d, l| {
        base(d, l);
        branch_b2(d, l);
        vec!["switch", "b2"]
    });
}
#[test]
fn fast_forward_merge() {
    matrix(|d, l| {
        base(d, l);
        branch_b2(d, l);
        vec!["merge", "b2"]
    });
}
#[test]
fn real_merge() {
    matrix(|d, l| {
        base(d, l);
        branch_b2(d, l);
        put(d, "extra.txt", "x\n");
        ok(d, &["commit", "-m", "extra"]);
        vec!["merge", "b2"]
    });
}
#[test]
fn pick() {
    matrix(|d, l| {
        base(d, l);
        branch_b2(d, l);
        put(d, "extra.txt", "x\n");
        ok(d, &["commit", "-m", "extra"]);
        vec!["pick", "b2"]
    });
}
#[test]
fn revert() {
    matrix(|d, l| {
        base(d, l);
        change(d, l);
        ok(d, &["commit", "-m", "chg"]);
        vec!["revert", "HEAD"]
    });
}
#[test]
fn stash_pop() {
    matrix(|d, l| {
        base(d, l);
        change(d, l);
        ok(d, &["stash", "push", "-m", "s"]);
        vec!["stash", "pop"]
    });
}
#[test]
fn restore() {
    matrix(|d, l| {
        base(d, l);
        change(d, l);
        ok(d, &["commit", "-m", "chg"]);
        vec!["restore", ".", "--rev", "HEAD~1", "--force"]
    });
}

#[test]
fn pull() {
    for lock in ["a_lock.txt", "f30_lock.txt", "z_lock.txt"] {
        let (t, r, c) = (
            tempfile::tempdir().unwrap(),
            tempfile::tempdir().unwrap(),
            tempfile::tempdir().unwrap(),
        );
        let d = t.path();
        base(d, lock);
        ok(d, &["remote", "add", "origin", r.path().to_str().unwrap()]);
        ok(d, &["push"]);
        let copy = c.path().join("copy");
        ok(
            c.path(),
            &["clone", r.path().to_str().unwrap(), copy.to_str().unwrap()],
        );
        change(d, lock);
        ok(d, &["commit", "-m", "chg"]);
        ok(d, &["push"]);
        let (before, st) = (snapshot(&copy), ok(&copy, &["status"]));
        let held = hold(&copy.join(lock));
        let o = run(&copy, &["pull"]);
        assert!(!o.status.success(), "{lock}");
        let err = String::from_utf8_lossy(&o.stderr).into_owned();
        assert!(
            err.contains("open in another program") && err.contains(lock),
            "{lock}: {err}"
        );
        assert_eq!(snapshot(&copy), before, "{lock}");
        assert_eq!(ok(&copy, &["status"]), st, "{lock}");
        drop(held);
        ok(&copy, &["pull"]);
        assert_eq!(
            fs::read_to_string(copy.join(lock)).unwrap(),
            "lock edited\n"
        );
    }
}
