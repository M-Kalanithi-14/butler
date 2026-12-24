//! `butler recover`: a change of the folder that was stopped part-way (killed process) is undone exactly,
//! and until then every changing command refuses. Needs the test-hooks build (kill points).
//! Synthetic data only.
#![cfg(feature = "test-hooks")]
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn run(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    let cfg = std::env::temp_dir().join("butler-recover-tests");
    fs::create_dir_all(&cfg).unwrap();
    let mut c = Command::new(env!("CARGO_BIN_EXE_butler"));
    c.env("CI", "1")
        .env("BUTLER_USER_CONFIG", cfg.join("config.toml"))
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
        "butler {args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8(o.stdout).unwrap()
}
fn all(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}
fn put(d: &Path, n: &str, t: &str) {
    if let Some(p) = d.join(n).parent() {
        fs::create_dir_all(p).unwrap();
    }
    fs::write(d.join(n), t).unwrap();
}
/// Names and bytes of everything but `.butler`.
fn snapshot(d: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        for e in fs::read_dir(dir).unwrap().flatten() {
            if e.file_name() == ".butler" {
                continue;
            }
            let rel = e.path().strip_prefix(base).unwrap().display().to_string();
            if e.path().is_dir() {
                out.push((format!("{rel}/"), vec![]));
                walk(base, &e.path(), out);
            } else {
                out.push((rel, fs::read(e.path()).unwrap()));
            }
        }
    }
    let mut v = vec![];
    walk(d, d, &mut v);
    v.sort();
    v
}

/// main has Case.txt, Docs/a.txt, x.txt, ro.txt (read-only), del.txt, z.txt; branch b renames the first
/// two to lower case, edits x.txt and ro.txt, deletes del.txt and adds new.txt. On main there is an unsaved
/// edit of z.txt and an untracked u.txt. The command under test: `switch b --carry`.
fn rich() -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    ok(d, &["init"]);
    ok(d, &["config", "set", "user.name", "T"]);
    for (n, c) in [
        ("Case.txt", "case\n"),
        ("Docs/a.txt", "a\n"),
        ("x.txt", "x1\n"),
        ("ro.txt", "ro1\n"),
        ("del.txt", "del\n"),
        ("z.txt", "z0\n"),
    ] {
        put(d, n, c);
    }
    ok(d, &["commit", "-m", "base"]);
    put(d, "z.txt", "z1\n");
    ok(d, &["commit", "-m", "second"]);
    ok(d, &["switch", "-c", "b"]);
    for (f, g) in [("Case.txt", "case.txt"), ("Docs", "docs")] {
        fs::rename(d.join(f), d.join("mid.tmp")).unwrap();
        fs::rename(d.join("mid.tmp"), d.join(g)).unwrap();
    }
    put(d, "x.txt", "x2\n");
    put(d, "ro.txt", "ro2\n");
    fs::remove_file(d.join("del.txt")).unwrap();
    put(d, "new.txt", "new\n");
    ok(d, &["commit", "-m", "b"]);
    ok(d, &["switch", "main"]);
    put(d, "z.txt", "z-unsaved\n");
    put(d, "u.txt", "untracked\n");
    let mut p = fs::metadata(d.join("ro.txt")).unwrap().permissions();
    p.set_readonly(true);
    fs::set_permissions(d.join("ro.txt"), p).unwrap();
    t
}
const SWITCH: [&str; 3] = ["switch", "b", "--carry"];

fn kill_at(d: &Path, n: usize) -> bool {
    let o = run(
        d,
        &SWITCH,
        &[("BUTLER_CRASH_AT", &format!("apply_step_{n}"))],
    );
    o.status.code() == Some(86)
}

#[test]
fn killed_at_every_step_recover_puts_everything_back() {
    let mut n = 1;
    loop {
        let t = rich();
        let d = t.path();
        let (before, st) = (snapshot(d), ok(d, &["status"]));
        if !kill_at(d, n) {
            break; // the command finished before this step: all steps were tried
        }
        let mid = snapshot(d);
        // every changing command refuses before any change
        for args in [
            &["commit", "-m", "careless"][..],
            &["commit", "--amend", "-m", "x"][..],
            &["switch", "main"][..],
            &["merge", "b"][..],
            &["stash", "push"][..],
            &["revert", "HEAD"][..],
            &["pick", "b"][..],
        ] {
            let o = run(d, args, &[]);
            assert!(!o.status.success(), "step {n}: {args:?}");
            let t = all(&o);
            assert!(
                t.contains("was stopped part-way") && t.contains("butler recover"),
                "step {n}: {args:?}: {t}"
            );
            assert_eq!(snapshot(d), mid, "step {n}: {args:?} changed something");
        }
        // read-only commands work, status says what to do
        ok(d, &["log"]);
        let s = all(&run(d, &["status"], &[]));
        assert!(
            s.contains("The switch to 'b' was stopped part-way. Run `butler recover`"),
            "{s}"
        );
        // recover: byte for byte as before
        let r = ok(d, &["recover"]);
        assert!(r.contains("was stopped part-way"), "{r}");
        assert_eq!(
            snapshot(d),
            before,
            "step {n}: folder as before the command"
        );
        assert_eq!(ok(d, &["status"]), st, "step {n}");
        assert!(!d.join(".butler/tmp/apply.journal").exists());
        // twice is fine
        let j = ok(d, &["--json", "recover"]);
        assert!(j.contains("\"nothing_to_do\":true"), "{j}");
        // and the command works afterwards
        ok(d, &SWITCH);
        assert_eq!(fs::read_to_string(d.join("x.txt")).unwrap(), "x2\n");
        assert_eq!(fs::read_to_string(d.join("z.txt")).unwrap(), "z-unsaved\n");
        n += 1;
        assert!(n < 40);
    }
    assert!(n > 6, "the scenario has at least 7 steps, got {n}");
}

#[test]
fn recover_itself_can_be_killed_and_run_again() {
    let t = rich();
    let d = t.path();
    let before = snapshot(d);
    assert!(kill_at(d, 6));
    let mut m = 1;
    loop {
        let o = run(
            d,
            &["recover"],
            &[("BUTLER_CRASH_AT", &format!("recover_step_{m}"))],
        );
        if o.status.code() != Some(86) {
            assert!(o.status.success(), "{}", all(&o));
            break;
        }
        m += 1;
        assert!(m < 40);
    }
    assert!(m > 1);
    assert_eq!(snapshot(d), before);
    assert!(run(d, &["recover"], &[]).status.success());
}

#[test]
fn a_file_edited_after_the_stop_is_kept_beside_the_original() {
    let t = rich();
    let d = t.path();
    assert!(kill_at(d, 7)); // x.txt is written by now
    put(d, "x.txt", "my own edit\n");
    let r = ok(d, &["recover"]);
    assert!(r.contains("x (your copy).txt"), "{r}");
    assert_eq!(fs::read_to_string(d.join("x.txt")).unwrap(), "x1\n");
    assert_eq!(
        fs::read_to_string(d.join("x (your copy).txt")).unwrap(),
        "my own edit\n"
    );
    // a new file the user changed is not Butler's any more: it stays
    let t = rich();
    let d = t.path();
    assert!(kill_at(d, 7));
    put(d, "new.txt", "user wrote this\n");
    ok(d, &["recover"]);
    assert_eq!(
        fs::read_to_string(d.join("new.txt")).unwrap(),
        "user wrote this\n"
    );
}

#[test]
fn a_missing_keep_folder_is_reported_and_nothing_is_forced() {
    let t = rich();
    let d = t.path();
    assert!(kill_at(d, 7));
    for e in fs::read_dir(d.join(".butler/tmp")).unwrap().flatten() {
        if e.file_name().to_string_lossy().starts_with("keep-") {
            fs::remove_dir_all(e.path()).unwrap();
        }
    }
    let o = run(d, &["recover"], &[]);
    assert!(!o.status.success());
    let t = all(&o);
    assert!(t.contains("Not changed:") && t.contains("x.txt"), "{t}");
    assert!(
        t.contains("lose unsaved changes"),
        "force is only advised with its warning: {t}"
    );
    assert!(
        d.join(".butler/tmp/apply.journal").exists(),
        "still waiting"
    );
    assert_eq!(
        fs::read_to_string(d.join("z.txt")).unwrap(),
        "z-unsaved\n",
        "the carried edit is untouched"
    );
}

#[test]
fn a_damaged_journal_and_unsafe_entries_are_refused() {
    let t = rich();
    let d = t.path();
    assert!(kill_at(d, 3));
    let jp = d.join(".butler/tmp/apply.journal");
    let good = fs::read_to_string(&jp).unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("victim.txt"), "safe").unwrap();
    let mut head: serde_json::Value = serde_json::from_str(good.lines().next().unwrap()).unwrap();
    head["ops"] = serde_json::json!(2);
    let evil = format!(
        "{head}\n{{\"op\":\"new\",\"path\":\"../{}/victim.txt\",\"i\":0,\"hash\":\"00\"}}\n{{\"op\":\"new\",\"path\":\".butler/config.toml\",\"i\":1,\"hash\":\"00\"}}\n{{\"end\":true}}\n",
        outside.path().file_name().unwrap().to_string_lossy()
    );
    fs::write(&jp, evil).unwrap();
    let o = run(d, &["recover"], &[]);
    assert!(!o.status.success());
    assert!(all(&o).contains("Not changed:"), "{}", all(&o));
    assert_eq!(
        fs::read_to_string(outside.path().join("victim.txt")).unwrap(),
        "safe"
    );
    assert!(d.join(".butler/config.toml").exists());
    // a journal that cannot be read at all
    fs::write(&jp, "not json\n").unwrap();
    let o = run(d, &["recover"], &[]);
    assert!(
        !o.status.success() && all(&o).contains("damaged"),
        "{}",
        all(&o)
    );
    let o = run(d, &["commit", "-m", "x"], &[]);
    assert!(
        !o.status.success() && all(&o).contains("butler recover"),
        "{}",
        all(&o)
    );
}

#[test]
fn a_live_command_is_not_mistaken_for_a_stopped_one() {
    let t = rich();
    let d = t.path();
    assert!(kill_at(d, 3));
    let l = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(d.join(".butler/repo.lock"))
        .unwrap();
    l.lock().unwrap();
    let s = all(&run(d, &["status"], &[]));
    assert!(
        s.contains("Another Butler command is working") && !s.contains("butler recover"),
        "{s}"
    );
    let o = run(d, &["commit", "-m", "x"], &[]);
    let t = all(&o);
    assert!(
        !o.status.success() && t.contains("wait") && !t.contains("unlock-repo"),
        "{t}"
    );
    drop(l);
    // the dead process's lock is gone: the real warning shows
    let s = all(&run(d, &["status"], &[]));
    assert!(s.contains("butler recover"), "{s}");
}

#[test]
fn nothing_to_recover_and_stray_keep_folders() {
    let t = rich();
    let d = t.path();
    let o = run(d, &["recover"], &[]);
    assert!(
        o.status.success() && all(&o).contains("Nothing to recover"),
        "{}",
        all(&o)
    );
    let stray = d.join(".butler/tmp/keep-9-9");
    fs::create_dir_all(&stray).unwrap();
    fs::write(stray.join("0"), "x").unwrap();
    ok(d, &["log"]);
    assert!(stray.exists(), "a read-only command does not clean");
    ok(d, &["switch", "b", "--carry"]);
    assert!(
        !stray.exists(),
        "the next command that takes the lock cleans it"
    );
}

fn keep_dirs(d: &Path) -> Vec<String> {
    fs::read_dir(d.join(".butler/tmp"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("keep-"))
        .collect()
}

#[test]
fn a_damaged_journal_never_costs_the_kept_originals() {
    let t = rich();
    let d = t.path();
    assert!(kill_at(d, 3));
    assert_eq!(keep_dirs(d).len(), 1);
    fs::write(d.join(".butler/tmp/apply.journal"), "garbage").unwrap();
    for args in [&["commit", "-m", "x"][..], &["switch", "main"][..]] {
        let o = run(d, args, &[]);
        assert!(!o.status.success(), "{args:?}");
    }
    assert_eq!(keep_dirs(d).len(), 1, "the originals are still there");
}

/// A scanner (or anything) holding the journal: the commands refuse and keep the originals.
#[cfg(windows)]
#[test]
fn a_journal_that_cannot_be_read_right_now_keeps_the_originals() {
    use std::os::windows::fs::OpenOptionsExt;
    let t = rich();
    let d = t.path();
    assert!(kill_at(d, 3));
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(d.join(".butler/tmp/apply.journal"))
        .unwrap();
    let o = run(d, &["commit", "-m", "x"], &[]);
    assert!(!o.status.success());
    assert!(all(&o).contains("was stopped part-way"), "{}", all(&o));
    assert_eq!(keep_dirs(d).len(), 1);
    drop(held);
    ok(d, &["recover"]);
    assert!(keep_dirs(d).is_empty());
}

// ---- round 3: damaged journals, discard, restore, deleted files, in-place writers -----------------------

/// Plain words: no raw I/O text, no "integrity error", and the way out is named.
fn assert_plain_and_discard_named(t: &str) {
    assert!(
        t.contains("damaged") && t.contains("butler recover --discard"),
        "{t}"
    );
    assert!(
        !t.contains("os error") && !t.contains("integrity error") && !t.contains("expected value"),
        "{t}"
    );
}

#[test]
fn an_empty_garbled_or_cut_journal_is_explained_and_discard_is_the_way_out() {
    let t = rich();
    let d = t.path();
    assert!(kill_at(d, 4));
    let jp = d.join(".butler/tmp/apply.journal");
    let good = fs::read_to_string(&jp).unwrap();
    let mut bad: Vec<String> = vec![String::new(), "garbage".into(), "{\"what\":\n".into()];
    // cut at every line boundary, and in the middle of every line
    let mut pos = 0;
    for l in good.split_inclusive('\n') {
        pos += l.len();
        if pos < good.len() {
            bad.push(good[..pos].to_string());
        }
        bad.push(good[..pos - l.len() + l.len() / 2].to_string());
    }
    assert!(bad.len() > 12, "{}", bad.len());
    let before_files = snapshot(d);
    for (n, b) in bad.iter().enumerate() {
        fs::write(&jp, b).unwrap();
        let o = run(d, &["recover"], &[]);
        assert!(!o.status.success(), "cut {n}");
        assert_plain_and_discard_named(&all(&o));
        let o = run(d, &["commit", "-m", "x"], &[]);
        assert!(
            !o.status.success() && all(&o).contains("butler recover"),
            "cut {n}"
        );
        assert_eq!(snapshot(d), before_files, "cut {n}: a project file changed");
        assert_eq!(keep_dirs(d).len(), 1, "cut {n}: the originals are kept");
    }
    // the way out: asks, says what it does, moves (never deletes), touches no project file
    fs::write(&jp, "garbage").unwrap();
    let o = run(d, &["recover", "--discard"], &[]);
    assert!(
        !o.status.success() && all(&o).contains("nothing was moved") && jp.exists(),
        "{}",
        all(&o)
    );
    let o = run(d, &["--json", "recover", "--discard", "--yes"], &[]);
    assert!(o.status.success(), "{}", all(&o));
    let j: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    let moved = std::path::PathBuf::from(j["moved_to"].as_str().unwrap());
    assert!(moved.is_dir() && j["kept_folders"] == 1, "{j}");
    assert!(
        // canonical: a temp folder can have a short name too (RUNNER~1)
        moved.parent().unwrap().canonicalize().unwrap()
            == d.parent().unwrap().canonicalize().unwrap()
            || moved.starts_with(d.join(".butler")),
        "{moved:?}"
    );
    assert!(
        fs::read_dir(&moved)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with("keep-")),
        "the kept originals are in the new folder"
    );
    assert!(
        moved.join("apply.journal").exists(),
        "the record is kept too"
    );
    assert!(!jp.exists() && keep_dirs(d).is_empty());
    assert_eq!(snapshot(d), before_files, "no project file was touched");
    // Butler works again, and says there is nothing more to do
    assert!(all(&run(d, &["recover"], &[])).contains("Nothing to recover"));
    assert!(all(&run(d, &["recover", "--discard", "--yes"], &[])).contains("Nothing to recover"));
    // a stopped switch to a version that differs only in case can leave two spellings (a disk that tells case
    // apart): then the discard says so, changes nothing, and `status` works once one is moved out
    let mut pairs = vec![];
    case_pairs(d, &mut pairs);
    if pairs.is_empty() {
        assert!(j["note"].is_null(), "{j}");
    } else {
        let note = j["note"].as_str().unwrap_or_default();
        assert!(note.contains("two names differ"), "{j}");
        let s = run(d, &["status"], &[]);
        assert!(!s.status.success() && all(&s).contains("two names differ"));
        assert_eq!(snapshot(d), before_files, "no project file was touched");
        for p in pairs {
            // a pair inside a folder that is already removed is gone; a link is removed, never followed
            match fs::symlink_metadata(&p) {
                Ok(m) if m.is_dir() => fs::remove_dir_all(&p).unwrap(),
                Ok(_) => fs::remove_file(&p).unwrap(),
                Err(_) => {}
            }
        }
    }
    ok(d, &["status"]);
    // the folder next to the project is the test's own leftover
    if !moved.starts_with(d) {
        fs::remove_dir_all(&moved).unwrap();
    }
}

#[test]
fn a_read_only_journal_is_recovered_and_removed() {
    let t = rich();
    let d = t.path();
    let before = snapshot(d);
    assert!(kill_at(d, 5));
    let jp = d.join(".butler/tmp/apply.journal");
    let mut p = fs::metadata(&jp).unwrap().permissions();
    p.set_readonly(true);
    fs::set_permissions(&jp, p).unwrap();
    ok(d, &["recover"]);
    assert!(!jp.exists());
    assert_eq!(snapshot(d), before);
    // and a read-only damaged one can be moved away
    assert!(kill_at(d, 5));
    fs::write(&jp, "garbage").unwrap();
    let mut p = fs::metadata(&jp).unwrap().permissions();
    p.set_readonly(true);
    fs::set_permissions(&jp, p).unwrap();
    let o = run(d, &["--json", "recover", "--discard", "--yes"], &[]);
    assert!(o.status.success(), "{}", all(&o));
    assert!(!jp.exists());
    let j: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    let moved = std::path::PathBuf::from(j["moved_to"].as_str().unwrap());
    if !moved.starts_with(d) {
        let _ = fs::remove_dir_all(&moved);
    }
}

/// A scanner holding the journal: plain words and "try again", and nothing is moved or deleted.
#[cfg(windows)]
#[test]
fn a_locked_journal_says_try_again() {
    use std::os::windows::fs::OpenOptionsExt;
    let t = rich();
    let d = t.path();
    assert!(kill_at(d, 3));
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(d.join(".butler/tmp/apply.journal"))
        .unwrap();
    for args in [&["recover"][..], &["recover", "--discard", "--yes"][..]] {
        let o = run(d, args, &[]);
        let t = all(&o);
        assert!(
            !o.status.success() && t.contains("try again") && !t.contains("os error"),
            "{args:?}: {t}"
        );
        assert_eq!(keep_dirs(d).len(), 1);
    }
    drop(held);
    ok(d, &["recover"]);
}

#[test]
fn whole_folder_restore_refuses_while_a_stopped_change_waits_but_single_files_work() {
    let t = rich();
    let d = t.path();
    assert!(kill_at(d, 7));
    let (mid, jp) = (snapshot(d), d.join(".butler/tmp/apply.journal"));
    for args in [
        &["restore", ".", "--force"][..],
        &["restore", "--force"][..],
        &["restore", "--rev", "HEAD~1", "--force"][..],
    ] {
        let o = run(d, args, &[]);
        let t = all(&o);
        assert!(
            !o.status.success()
                && t.contains("was stopped part-way")
                && t.contains("butler recover"),
            "{args:?}: {t}"
        );
    }
    assert_eq!(snapshot(d), mid, "the carried unsaved edit is untouched");
    assert!(jp.exists() && keep_dirs(d).len() == 1);
    // one file is still possible, and the journal and the kept originals stay
    ok(d, &["restore", "del.txt", "--force"]);
    assert_eq!(fs::read_to_string(d.join("del.txt")).unwrap(), "del\n");
    assert!(jp.exists() && keep_dirs(d).len() == 1);
    ok(d, &["recover"]);
}

#[test]
fn a_file_you_deleted_after_the_stop_is_not_an_error() {
    // the removal of del.txt had not run: nothing was kept for it, and you delete it
    let kept_del = |t: &Path| {
        let k = keep_dirs(t);
        k.len() == 1
            && fs::read_dir(t.join(".butler/tmp").join(&k[0]))
                .unwrap()
                .flatten()
                .any(|e| e.file_name() != "meta" && fs::read(e.path()).is_ok_and(|b| b == b"del\n"))
    };
    let n = (1..40)
        .find(|n| {
            let t = rich();
            kill_at(t.path(), *n)
                && t.path().join("del.txt").exists()
                && !kept_del(t.path())
                && n > &3
        })
        .expect("a step before the removal of del.txt");
    let t = rich();
    let d = t.path();
    assert!(kill_at(d, n));
    fs::remove_file(d.join("del.txt")).unwrap();
    let o = run(d, &["recover"], &[]);
    assert!(o.status.success(), "{}", all(&o));
    let t = all(&o);
    assert!(
        t.contains("You deleted del.txt") && !t.contains("integrity"),
        "{t}"
    );
    assert!(!d.join("del.txt").exists(), "it stays deleted");
    assert!(!d.join(".butler/tmp/apply.journal").exists());
    // a file the switch had replaced and you deleted: the original comes back
    let t = rich();
    let d = t.path();
    assert!(kill_at(d, 8));
    fs::remove_file(d.join("x.txt")).unwrap();
    let o = run(d, &["recover"], &[]);
    assert!(o.status.success(), "{}", all(&o));
    assert_eq!(fs::read_to_string(d.join("x.txt")).unwrap(), "x1\n");
}

#[test]
fn lock_and_unlock_refuse_while_a_stopped_change_waits() {
    let t = rich();
    let d = t.path();
    assert!(kill_at(d, 3));
    for args in [&["lock", "x.txt"][..], &["unlock", "x.txt"][..]] {
        let o = run(d, args, &[]);
        assert!(
            !o.status.success() && all(&o).contains("butler recover"),
            "{args:?}: {}",
            all(&o)
        );
    }
    ok(d, &["recover"]);
    ok(d, &["lock", "x.txt"]);
}

/// A merge killed half-way and recovered leaves no trace: no merge state, an ordinary next commit, and the
/// same merge can be made again (it used to say "Already up to date" and make a commit without the changes).
#[test]
fn a_merge_killed_and_recovered_leaves_no_merge_state_behind() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    ok(d, &["init"]);
    ok(d, &["config", "set", "user.name", "T"]);
    for i in 0..30 {
        put(d, &format!("f{i}.txt"), &format!("{i}\n"));
    }
    ok(d, &["commit", "-m", "base"]);
    ok(d, &["switch", "-c", "b2"]);
    for i in 0..30 {
        put(d, &format!("f{i}.txt"), &format!("b2 {i}\n"));
    }
    ok(d, &["commit", "-m", "b2"]);
    ok(d, &["switch", "main"]);
    put(d, "own.txt", "own\n");
    ok(d, &["commit", "-m", "own"]);
    let (before, st) = (snapshot(d), ok(d, &["status"]));
    let o = run(d, &["merge", "b2"], &[("BUTLER_CRASH_AT", "apply_step_12")]);
    assert_eq!(o.status.code(), Some(86));
    assert!(
        d.join(".butler/MERGE_STATE.json").exists() || d.join(".butler/tmp/apply.journal").exists()
    );
    let r = ok(d, &["recover"]);
    assert!(r.contains("stopped part-way"), "{r}");
    assert!(!d.join(".butler/MERGE_STATE.json").exists());
    assert_eq!(snapshot(d), before);
    assert_eq!(ok(d, &["status"]), st);
    put(d, "plain.txt", "plain\n");
    ok(d, &["commit", "-m", "plain"]);
    let l = ok(d, &["--json", "log"]);
    let l: serde_json::Value = serde_json::from_str(&l).unwrap();
    assert_eq!(l["commits"][0]["parents"].as_array().unwrap().len(), 1);
    let m = ok(d, &["merge", "b2"]);
    assert!(
        !m.contains("Already up to date") && !m.contains("up-to-date"),
        "{m}"
    );
    assert_eq!(fs::read_to_string(d.join("f7.txt")).unwrap(), "b2 7\n");
}

/// A command that finished but was killed before its record was removed: recover only cleans up.
#[test]
fn a_finished_change_with_a_leftover_record_is_only_cleaned_up() {
    let t = rich();
    let d = t.path();
    let o = run(d, &SWITCH, &[("BUTLER_CRASH_AT", "tx_marked")]);
    assert_eq!(o.status.code(), Some(86));
    let s = all(&run(d, &["status"], &[]));
    assert!(
        s.contains("had finished") && s.contains("butler recover"),
        "{s}"
    );
    let done = snapshot(d);
    let r = ok(d, &["recover"]);
    assert!(
        r.contains("had already finished") && r.contains("nothing had to be put back"),
        "{r}"
    );
    assert_eq!(snapshot(d), done, "the switch stays done");
    assert!(ok(d, &["branch"]).contains("* b"));
}

/// A program that writes in place into a file after the stop writes into the hard-linked original too. That
/// is the same as editing the file: recover sees the file equal to the kept one, and leaves your edit.
#[test]
fn an_in_place_write_after_the_stop_is_kept_not_lost() {
    use std::io::Write;
    // find a stop between "original kept" and "file replaced"
    let mut found = None;
    for n in 1..60 {
        let t = rich();
        let o = run(
            t.path(),
            &SWITCH,
            &[("BUTLER_CRASH_AT", &format!("write_{n}"))],
        );
        if o.status.code() != Some(86) {
            break;
        }
        let k = keep_dirs(t.path());
        let linked = k.len() == 1
            && fs::read_dir(t.path().join(".butler/tmp").join(&k[0]))
                .unwrap()
                .flatten()
                .any(|e| fs::read(e.path()).is_ok_and(|b| b == b"x1\n"))
            && fs::read_to_string(t.path().join("x.txt")).is_ok_and(|s| s == "x1\n");
        if linked {
            found = Some(n);
            break;
        }
    }
    let n = found.expect("a stop where x.txt is kept but not yet replaced");
    let t = rich();
    let d = t.path();
    let o = run(d, &SWITCH, &[("BUTLER_CRASH_AT", &format!("write_{n}"))]);
    assert_eq!(o.status.code(), Some(86));
    let mut f = fs::OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(d.join("x.txt"))
        .unwrap();
    f.write_all(b"edited in place\n").unwrap();
    drop(f);
    let k = &keep_dirs(d)[0];
    let kept_now: Vec<Vec<u8>> = fs::read_dir(d.join(".butler/tmp").join(k))
        .unwrap()
        .flatten()
        .filter_map(|e| fs::read(e.path()).ok())
        .collect();
    assert!(
        kept_now.contains(&b"edited in place\n".to_vec()),
        "the kept original is the same file, so it changed too"
    );
    let r = ok(d, &["recover"]);
    assert!(!r.contains("your copy"), "{r}");
    assert_eq!(
        fs::read_to_string(d.join("x.txt")).unwrap(),
        "edited in place\n"
    );
    assert_eq!(fs::read_to_string(d.join("z.txt")).unwrap(), "z-unsaved\n");
}

/// A merge started by a full 64-digit id (as a pull does) is named by its first 8 characters.
#[test]
fn a_stopped_merge_by_full_id_shows_eight_characters() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    ok(d, &["init"]);
    ok(d, &["config", "set", "user.name", "T"]);
    put(d, "a.txt", "a\n");
    ok(d, &["commit", "-m", "base"]);
    ok(d, &["switch", "-c", "b"]);
    put(d, "b.txt", "b\n");
    ok(d, &["commit", "-m", "b"]);
    let log = ok(d, &["--json", "log", "-n", "1"]);
    let b = log.as_bytes();
    let id = (0..b.len().saturating_sub(63))
        .map(|i| &log[i..i + 64])
        .find(|w| w.bytes().all(|c| c.is_ascii_hexdigit()))
        .expect("a 64-digit id in the log")
        .to_string();
    ok(d, &["switch", "main"]);
    let o = run(d, &["merge", &id], &[("BUTLER_CRASH_AT", "apply_step_1")]);
    assert_eq!(o.status.code(), Some(86), "{}", all(&o));
    let s = all(&run(d, &["status"], &[]));
    assert!(
        s.contains(&format!("The merge of '{}' was stopped", &id[..8])) && !s.contains(&id),
        "{s}"
    );
    ok(d, &["recover"]);
}

/// Names in the folder (outside `.butler`) that differ only in case; only a disk that tells case apart can hold them.
fn case_pairs(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let mut seen: std::collections::HashMap<String, std::path::PathBuf> = Default::default();
    for e in fs::read_dir(dir).unwrap().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name == ".butler" {
            continue;
        }
        if e.path().is_dir() {
            case_pairs(&e.path(), out);
        }
        if let Some(first) = seen.insert(name.to_lowercase(), e.path()) {
            out.push(first.min(e.path()));
        }
    }
}
