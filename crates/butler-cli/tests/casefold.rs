//! A case-only rename (Case.txt to case.txt, Docs to docs) must survive every command that writes a
//! version into the folder. On a disk that folds case (Windows, macOS) the old name was removed after the
//! new one was written, which deleted the file. The scenarios run on any disk; the expected names are the
//! same, so a case-sensitive disk passes too. Synthetic data only.
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn user_config() -> std::path::PathBuf {
    let d = std::env::temp_dir().join("butler-casefold-tests");
    fs::create_dir_all(&d).unwrap();
    d.join("config.toml")
}
fn run(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_butler"));
    c.env("CI", "1")
        .env("BUTLER_USER_CONFIG", user_config())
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
fn json(dir: &Path, args: &[&str]) -> serde_json::Value {
    let mut full = vec!["--json"];
    full.extend_from_slice(args);
    serde_json::from_str(&ok(dir, &full)).unwrap()
}
fn put(d: &Path, name: &str, text: &str) {
    if let Some(p) = d.join(name).parent() {
        fs::create_dir_all(p).unwrap();
    }
    fs::write(d.join(name), text).unwrap();
}
fn read(d: &Path, name: &str) -> String {
    fs::read_to_string(d.join(name)).unwrap()
}
/// Exact names in one folder as the disk reports them.
fn names(d: &Path) -> Vec<String> {
    let mut v: Vec<_> = fs::read_dir(d)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with(".butler"))
        .collect();
    v.sort_by_key(|n| n.to_lowercase());
    v
}
/// Case-only rename through a middle name: works whether or not the disk folds case.
fn rename_case(d: &Path, from: &str, to: &str) {
    let mid = d.join("mid.tmp");
    fs::rename(d.join(from), &mid).unwrap();
    fs::rename(mid, d.join(to)).unwrap();
}
/// Whether the temp folder treats names that differ by case as one (tests report it, then act the same).
fn folds_case(d: &Path) -> bool {
    fs::write(d.join("CaseProbe"), "").unwrap();
    let r = d.join("caseprobe").exists();
    fs::remove_file(d.join("CaseProbe")).unwrap();
    r
}

/// main: Case.txt, Docs/a.txt, x.txt. Branch `b`: both renamed to lower case, saved.
fn setup() -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    ok(d, &["init"]);
    ok(d, &["config", "set", "user.name", "T"]);
    put(d, "Case.txt", "case one\n");
    put(d, "Docs/a.txt", "doc a\n");
    put(d, "x.txt", "1\n2\n3\n4\n5\n");
    ok(d, &["commit", "-m", "base"]);
    ok(d, &["switch", "-c", "b"]);
    rename_case(d, "Case.txt", "case.txt");
    rename_case(d, "Docs", "docs");
    ok(d, &["commit", "-m", "lower"]);
    ok(d, &["switch", "main"]);
    t
}
fn upper(d: &Path) {
    assert_eq!(names(d), ["Case.txt", "Docs", "x.txt"], "exact names");
    assert_eq!(read(d, "Case.txt"), "case one\n");
    assert_eq!(read(d, "Docs/a.txt"), "doc a\n");
    assert_eq!(names(&d.join("Docs")), ["a.txt"]);
}
fn lower(d: &Path) {
    assert_eq!(names(d), ["case.txt", "docs", "x.txt"], "exact names");
    assert_eq!(read(d, "case.txt"), "case one\n");
    assert_eq!(read(d, "docs/a.txt"), "doc a\n");
    assert_eq!(names(&d.join("docs")), ["a.txt"]);
}
fn clean(d: &Path) {
    let s = ok(d, &["status"]);
    assert!(s.contains("Nothing changed"), "{s}");
}

#[test]
fn switch_both_ways() {
    let t = setup();
    let d = t.path();
    eprintln!("disk folds case: {}", folds_case(d));
    upper(d);
    ok(d, &["switch", "b"]);
    lower(d);
    clean(d);
    ok(d, &["switch", "main"]);
    upper(d);
    clean(d);
}

#[test]
fn fast_forward_merge() {
    let t = setup();
    let d = t.path();
    ok(d, &["merge", "b"]);
    lower(d);
    clean(d);
}

#[test]
fn real_merge_and_abort() {
    let t = setup();
    let d = t.path();
    // main moves on, so the merge is a real one
    put(d, "y.txt", "y\n");
    ok(d, &["commit", "-m", "y"]);
    ok(d, &["merge", "b"]);
    assert_eq!(names(d), ["case.txt", "docs", "x.txt", "y.txt"]);
    assert_eq!(read(d, "docs/a.txt"), "doc a\n");
    clean(d);
    // a conflicting merge, then abort: back to the upper-case names, nothing lost
    let t = setup();
    let d = t.path();
    ok(d, &["switch", "b"]);
    put(d, "x.txt", "B\n2\n3\n4\n5\n");
    ok(d, &["commit", "-m", "bx"]);
    ok(d, &["switch", "main"]);
    put(d, "x.txt", "M\n2\n3\n4\n5\n");
    ok(d, &["commit", "-m", "mx"]);
    let o = run(d, &["merge", "b"], &[]);
    let _ = o; // conflict or clean: both are fine for the names below
    if d.join(".butler/MERGE_STATE.json").exists() {
        ok(d, &["merge", "--abort"]);
        assert_eq!(names(d), ["Case.txt", "Docs", "x.txt"]);
        assert_eq!(read(d, "Case.txt"), "case one\n");
        assert_eq!(read(d, "Docs/a.txt"), "doc a\n");
    } else {
        assert_eq!(names(d), ["case.txt", "docs", "x.txt"]);
    }
}

#[test]
fn restore_revert_and_pick() {
    let t = setup();
    let d = t.path();
    ok(d, &["merge", "b"]); // lower case, HEAD = the rename
    lower(d);
    ok(d, &["revert", "HEAD"]);
    upper(d);
    clean(d);
    ok(d, &["revert", "HEAD"]); // undo the undo
    lower(d);
    ok(d, &["revert", "HEAD"]);
    upper(d);
    // pick the rename of branch b onto the upper-case line
    ok(d, &["pick", "b"]);
    lower(d);
    clean(d);
}

/// `restore` of a lower-case name into a folder that holds the upper-case one: one file, new name.
#[test]
fn restore_a_path_of_another_case() {
    let t = setup();
    let d = t.path();
    ok(d, &["restore", "case.txt", "--rev", "b", "--force"]);
    // the new spelling, whether the disk folds case or not (never two spellings left)
    assert_eq!(read(d, "case.txt"), "case one\n");
    let n = names(d);
    assert_eq!(n.len(), 3, "{n:?}");
    assert!(
        !n.contains(&"Case.txt".to_string()),
        "the old spelling is gone: {n:?}"
    );
    assert!(
        n.contains(&"case.txt".to_string()),
        "the new case is on disk: {n:?}"
    );
}

#[test]
fn stash_push_and_pop() {
    let t = setup();
    let d = t.path();
    rename_case(d, "Case.txt", "case.txt"); // done in the file manager, not saved
    let s = json(d, &["status"]);
    let text = s.to_string();
    assert!(text.contains("case.txt"), "{text}");
    ok(d, &["stash", "push", "-m", "rn"]);
    upper(d);
    ok(d, &["stash", "pop"]);
    assert_eq!(names(d), ["case.txt", "Docs", "x.txt"]);
    assert_eq!(read(d, "case.txt"), "case one\n");
}

#[test]
fn a_rename_in_the_file_manager_is_saved_as_one() {
    let t = setup();
    let d = t.path();
    rename_case(d, "Case.txt", "case.txt");
    let s = json(d, &["status"]);
    let renamed = &s["renamed"];
    assert!(
        renamed.as_array().is_some_and(|a| a.len() == 1),
        "a case-only rename shows as one rename: {s}"
    );
    ok(d, &["commit", "-m", "rename"]);
    assert_eq!(names(d), ["case.txt", "Docs", "x.txt"]);
    ok(d, &["switch", "b"]);
    ok(d, &["switch", "main"]);
    assert_eq!(
        names(d),
        ["case.txt", "Docs", "x.txt"],
        "the saved name came back"
    );
    assert_eq!(read(d, "case.txt"), "case one\n");
}

#[test]
fn clone_and_pull_write_exact_names() {
    let t = setup();
    let d = t.path();
    let remote = tempfile::tempdir().unwrap();
    ok(
        d,
        &["remote", "add", "origin", remote.path().to_str().unwrap()],
    );
    ok(d, &["push"]);
    let dest = tempfile::tempdir().unwrap();
    let c = dest.path().join("copy");
    ok(
        dest.path(),
        &[
            "clone",
            remote.path().to_str().unwrap(),
            c.to_str().unwrap(),
        ],
    );
    upper(&c);
    // the other device pulls a case-only rename into its folder
    ok(d, &["switch", "b"]);
    ok(d, &["switch", "main"]);
    ok(d, &["merge", "b"]);
    ok(d, &["push"]);
    ok(&c, &["pull"]);
    lower(&c);
}

/// Everything in the folder (not .butler) as name and bytes, for "exactly as before".
#[cfg(feature = "test-hooks")]
fn snapshot(d: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        for e in fs::read_dir(dir).unwrap().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if n == ".butler" {
                continue;
            }
            if e.path().is_dir() {
                out.push((
                    format!("{}/", e.path().strip_prefix(base).unwrap().display()),
                    vec![],
                ));
                walk(base, &e.path(), out);
            } else {
                out.push((
                    e.path().strip_prefix(base).unwrap().display().to_string(),
                    fs::read(e.path()).unwrap(),
                ));
            }
        }
    }
    let mut v = vec![];
    walk(d, d, &mut v);
    v.sort();
    v
}

/// A failure at each step: the switch reports it, and the folder, status and branch are exactly as before.
#[cfg(feature = "test-hooks")]
#[test]
fn a_failure_at_any_step_changes_nothing() {
    for point in ["tree_after_move", "tree_mid_write", "tree_before_remove"] {
        let t = setup();
        let d = t.path();
        let (before, st) = (snapshot(d), ok(d, &["status"]));
        let o = run(d, &["switch", "b"], &[("BUTLER_FAULT_AT", point)]);
        assert!(!o.status.success(), "{point}");
        let err = String::from_utf8_lossy(&o.stderr).into_owned();
        assert!(
            err.contains("injected fault") && err.contains("Nothing was changed"),
            "{point}: {err}"
        );
        assert_eq!(snapshot(d), before, "{point}: folder exactly as before");
        assert_eq!(ok(d, &["status"]), st, "{point}");
        assert!(ok(d, &["branch"]).contains("* main"), "{point}");
        assert!(!d.join(".butler/tmp/apply.journal").exists(), "{point}");
        ok(d, &["switch", "b"]);
        lower(d);
    }
}

/// When the roll-back itself fails, the files are named, `butler recover` is advised, and it puts all back.
#[cfg(feature = "test-hooks")]
#[test]
fn a_failed_rollback_names_the_repair_and_recover_fixes_it() {
    let t = setup();
    let d = t.path();
    let (before, st) = (snapshot(d), ok(d, &["status"]));
    let o = run(
        d,
        &["switch", "b"],
        &[("BUTLER_FAULT_AT", "tree_before_remove,tree_rollback")],
    );
    assert!(!o.status.success());
    let err = String::from_utf8_lossy(&o.stderr).into_owned();
    assert!(
        err.contains("could not be put back") && err.contains("butler recover"),
        "{err}"
    );
    let o = run(d, &["status"], &[]);
    let all = format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(
        all.contains("was stopped part-way") && all.contains("butler recover"),
        "{all}"
    );
    ok(d, &["recover"]);
    assert_eq!(snapshot(d), before);
    assert_eq!(ok(d, &["status"]), st);
}

/// `switch --carry` with an untracked file in the folder: the folder takes the new case, no false renames.
#[test]
fn carry_with_an_untracked_file_in_a_renamed_folder() {
    let t = setup();
    let d = t.path();
    put(d, "Docs/mine.txt", "mine\n");
    ok(d, &["switch", "b", "--carry"]);
    assert_eq!(names(d), ["case.txt", "docs", "x.txt"]);
    let s = json(d, &["status"]);
    assert!(s["renamed"].as_array().unwrap().is_empty(), "{s}");
    assert_eq!(read(d, "docs/mine.txt"), "mine\n");
}

/// A commit whose log line cannot be written: the version exists, exit code 0, a warning.
#[test]
fn a_log_failure_is_a_warning_with_exit_code_zero() {
    let t = setup();
    let d = t.path();
    let log = d.join(".butler/logs/refs.log");
    let _ = fs::remove_file(&log);
    fs::create_dir_all(&log).unwrap();
    put(d, "n.txt", "new\n");
    let o = run(d, &["commit", "-m", "n"], &[]);
    let err = String::from_utf8_lossy(&o.stderr).into_owned();
    assert!(o.status.success(), "{err}");
    let all = format!("{}{err}", String::from_utf8_lossy(&o.stdout));
    assert!(
        all.contains("saved, but the log could not be written"),
        "{all}"
    );
    clean(d);
}
