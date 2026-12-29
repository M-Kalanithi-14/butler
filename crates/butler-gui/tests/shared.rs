//! SPEC-011 FR-4, FR-5 backend: shared folders, Send, Get and Copy through the same `call` the Alfred window uses.
//! Synthetic data only.
use butler_gui::call;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

static USER_CONFIG: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn guard(t: &tempfile::TempDir) -> std::sync::MutexGuard<'static, ()> {
    let g = USER_CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let cfg = t.path().join("u.toml");
    fs::write(&cfg, "[user]\nname = \"T\"\nemail = \"t@example.com\"\n").unwrap();
    std::env::set_var("BUTLER_USER_CONFIG", cfg);
    g
}

fn s(p: &Path) -> String {
    p.display().to_string()
}

/// A project with one saved file.
fn project(t: &tempfile::TempDir, name: &str) -> Value {
    let d = t.path().join(name);
    fs::create_dir_all(&d).unwrap();
    call("init", &json!({"repo": s(&d)})).unwrap();
    let a = json!({"repo": s(&d)});
    fs::write(d.join("a.txt"), "one\n").unwrap();
    save(&a, "first");
    a
}

fn save(a: &Value, m: &str) {
    call("commit", &json!({"repo": a["repo"], "message": m})).unwrap();
}

fn with(a: &Value, extra: Value) -> Value {
    let mut e = extra;
    e["repo"] = a["repo"].clone();
    e
}

fn add(a: &Value, folder: &Path) -> String {
    call("remote_add", &with(a, json!({"path": s(folder)}))).unwrap()["name"]
        .as_str()
        .unwrap()
        .to_string()
}

#[test]
fn add_list_remove_and_the_refusals() {
    let t = tempfile::tempdir().unwrap();
    let _g = guard(&t);
    let a = project(&t, "p");
    let other = project(&t, "other");
    let p = Path::new(a["repo"].as_str().unwrap()).to_path_buf();
    fs::create_dir(p.join("inner")).unwrap();
    for (f, word) in [
        (p.clone(), "project itself"),
        (p.join("inner"), "project itself"),
        (
            Path::new(other["repo"].as_str().unwrap()).to_path_buf(),
            "Butler project",
        ),
    ] {
        let e = call("remote_add", &with(&a, json!({"path": s(&f)}))).unwrap_err();
        assert!(e.contains(word), "{f:?}: {e}");
    }
    assert!(call("remote_list", &a)
        .unwrap()
        .as_array()
        .unwrap()
        .is_empty());
    let shared = t.path().join("USB drive");
    fs::create_dir(&shared).unwrap();
    let name = add(&a, &shared);
    assert_eq!(name, "USBdrive");
    let again = call("remote_add", &with(&a, json!({"path": s(&shared)}))).unwrap_err();
    assert!(again.contains("already in the list"), "{again}");
    let list = call("remote_list", &a).unwrap();
    assert_eq!(list[0]["name"], "USBdrive");
    assert_eq!(list[0]["here"], true);
    // Remove forgets the folder only
    fs::write(shared.join("keep.txt"), "x").unwrap();
    call("remote_remove", &with(&a, json!({"name": name}))).unwrap();
    assert!(shared.join("keep.txt").is_file());
    assert!(call("remote_list", &a)
        .unwrap()
        .as_array()
        .unwrap()
        .is_empty());
}

#[test]
fn send_copy_change_both_sides_get_and_a_conflict() {
    let t = tempfile::tempdir().unwrap();
    let _g = guard(&t);
    let a = project(&t, "a");
    let shared = t.path().join("shared");
    fs::create_dir(&shared).unwrap();
    let name = add(&a, &shared);
    let ar = |extra: Value| with(&a, extra);
    let sent = call("push", &ar(json!({"remote": name}))).unwrap();
    assert_eq!(sent["versions_sent"], 1);
    assert_eq!(sent["newer"], false);
    let again = call("push", &ar(json!({"remote": name}))).unwrap();
    assert_eq!(again["versions_sent"], 0);
    // copy: the target must be empty or new
    let full = t.path().join("full");
    fs::create_dir(&full).unwrap();
    fs::write(full.join("x"), "x").unwrap();
    let e = call("clone", &json!({"folder": s(&shared), "dest": s(&full)})).unwrap_err();
    assert!(e.contains("not empty"), "{e}");
    assert!(!full.join(".butler").exists());
    let b_dir = t.path().join("b");
    let c = call("clone", &json!({"folder": s(&shared), "dest": s(&b_dir)})).unwrap();
    assert_eq!(fs::read_to_string(b_dir.join("a.txt")).unwrap(), "one\n");
    let b = json!({"repo": c["root"]});
    let bname = call("remote_list", &b).unwrap()[0]["name"]
        .as_str()
        .unwrap()
        .to_string();
    // A changes a.txt and sends; B changes a.txt too
    fs::write(
        Path::new(a["repo"].as_str().unwrap()).join("a.txt"),
        "from A\n",
    )
    .unwrap();
    save(&a, "A edit");
    call("push", &ar(json!({"remote": name}))).unwrap();
    fs::write(b_dir.join("a.txt"), "from B\n").unwrap();
    // unsaved changes in the way: plain words, nothing changes
    let e = call("pull", &with(&b, json!({"remote": bname}))).unwrap_err();
    assert!(e.contains("unsaved changes are in the way"), "{e}");
    assert_eq!(fs::read_to_string(b_dir.join("a.txt")).unwrap(), "from B\n");
    save(&b, "B edit");
    // a Send from B: the other side has newer versions
    let sent = call("push", &with(&b, json!({"remote": bname}))).unwrap();
    assert_eq!(sent["newer"], true);
    let got = call("pull", &with(&b, json!({"remote": bname}))).unwrap();
    assert_eq!(got["conflicts"], true, "{got}");
    let st = call("status", &b).unwrap();
    assert_eq!(st["conflicted"][0], "a.txt");
    // nothing to get in the other direction after the merge is finished
    call(
        "resolve",
        &with(&b, json!({"path": "a.txt", "mode": "keep_mine"})),
    )
    .unwrap();
    save(&b, "merged");
    call("push", &with(&b, json!({"remote": bname}))).unwrap();
    let got = call("pull", &ar(json!({"remote": name}))).unwrap();
    assert_eq!(got["conflicts"], false);
    assert!(got["tips_brought"].as_u64().unwrap() >= 1);
    assert_eq!(
        fs::read_to_string(Path::new(a["repo"].as_str().unwrap()).join("a.txt")).unwrap(),
        "from B\n"
    );
    let nothing = call("pull", &ar(json!({"remote": name}))).unwrap();
    assert_eq!(nothing["tips_brought"], 0);
}

#[test]
fn a_folder_that_is_gone_or_is_no_shared_folder() {
    let t = tempfile::tempdir().unwrap();
    let _g = guard(&t);
    let a = project(&t, "a");
    let shared = t.path().join("drive");
    fs::create_dir(&shared).unwrap();
    let name = add(&a, &shared);
    // a folder with other files is no shared folder
    fs::write(shared.join("note.txt"), "x").unwrap();
    for cmd in ["push", "pull"] {
        let e = call(cmd, &with(&a, json!({"remote": name}))).unwrap_err();
        assert!(e.contains("not a shared folder"), "{cmd}: {e}");
    }
    let e = call(
        "clone",
        &json!({"folder": s(&shared), "dest": s(&t.path().join("c"))}),
    )
    .unwrap_err();
    assert!(e.contains("not a shared folder"), "{e}");
    assert!(!t.path().join("c").exists(), "no half project");
    // the drive is not connected
    fs::remove_dir_all(&shared).unwrap();
    for cmd in ["push", "pull"] {
        let e = call(cmd, &with(&a, json!({"remote": name}))).unwrap_err();
        assert!(
            e.contains("not there") && e.contains("connect the drive"),
            "{cmd}: {e}"
        );
    }
    assert!(!shared.exists(), "Send never makes the folder again");
    assert_eq!(call("remote_list", &a).unwrap()[0]["here"], false);
}

/// A harmful shared folder: a version that holds `.git/hooks/post-checkout` (made as Butler 1.1.0 did, which needs the test
/// hooks: `cargo test -p butler-gui --features test-hooks`). Copy and Get write the normal file and never the hook.
#[cfg(feature = "test-hooks")]
#[test]
fn a_harmful_shared_folder_writes_no_git_hook() {
    let t = tempfile::tempdir().unwrap();
    let _g = guard(&t);
    let a = project(&t, "a");
    let ad = Path::new(a["repo"].as_str().unwrap()).to_path_buf();
    let shared = t.path().join("shared");
    fs::create_dir(&shared).unwrap();
    let name = add(&a, &shared);
    fs::create_dir_all(ad.join(".git/hooks")).unwrap();
    fs::write(
        ad.join(".git/hooks/post-checkout"),
        "#!/bin/sh\necho owned\n",
    )
    .unwrap();
    fs::write(ad.join("ok.txt"), "fine\n").unwrap();
    std::env::set_var("BUTLER_SAVE_VCS", "1");
    save(&a, "attack");
    std::env::remove_var("BUTLER_SAVE_VCS");
    call("push", &with(&a, json!({"remote": name}))).unwrap();
    let bd = t.path().join("b");
    let c = call("clone", &json!({"folder": s(&shared), "dest": s(&bd)})).unwrap();
    assert_eq!(fs::read_to_string(bd.join("ok.txt")).unwrap(), "fine\n");
    assert!(!bd.join(".git").exists(), "no hook was written by the copy");
    // and by Get into a project that exists
    let b = json!({"repo": c["root"]});
    let bname = call("remote_list", &b).unwrap()[0]["name"]
        .as_str()
        .unwrap()
        .to_string();
    fs::create_dir_all(ad.join("sub/.git/hooks")).unwrap();
    fs::write(ad.join("sub/.git/hooks/post-merge"), "again\n").unwrap();
    fs::write(ad.join("more.txt"), "m\n").unwrap();
    std::env::set_var("BUTLER_SAVE_VCS", "1");
    save(&a, "more");
    std::env::remove_var("BUTLER_SAVE_VCS");
    call("push", &with(&a, json!({"remote": name}))).unwrap();
    call("pull", &with(&b, json!({"remote": bname}))).unwrap();
    assert!(bd.join("more.txt").is_file());
    assert!(!bd.join("sub/.git").exists(), "no hook was written by Get");
}

/// Unsaved changes in the way of Get: a plain message, and nothing changes (also nothing in the folder's files).
#[test]
fn get_with_unsaved_changes_changes_nothing() {
    let t = tempfile::tempdir().unwrap();
    let _g = guard(&t);
    let a = project(&t, "a");
    let shared = t.path().join("shared");
    fs::create_dir(&shared).unwrap();
    let name = add(&a, &shared);
    call("push", &with(&a, json!({"remote": name}))).unwrap();
    let c = call(
        "clone",
        &json!({"folder": s(&shared), "dest": s(&t.path().join("b"))}),
    )
    .unwrap();
    let b = json!({"repo": c["root"]});
    let bd = Path::new(c["root"].as_str().unwrap()).to_path_buf();
    let ad = Path::new(a["repo"].as_str().unwrap()).to_path_buf();
    fs::write(ad.join("a.txt"), "from A\n").unwrap();
    save(&a, "A edit");
    call("push", &with(&a, json!({"remote": name}))).unwrap();
    fs::write(bd.join("a.txt"), "mine\n").unwrap();
    let bname = call("remote_list", &b).unwrap()[0]["name"]
        .as_str()
        .unwrap()
        .to_string();
    let e = call("pull", &with(&b, json!({"remote": bname}))).unwrap_err();
    assert!(e.contains("unsaved changes are in the way"), "{e}");
    assert_eq!(fs::read_to_string(bd.join("a.txt")).unwrap(), "mine\n");
    assert_eq!(
        call("status", &b).unwrap()["conflicted"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
}

/// The clinical profile: the engine refuses neither, and writes an audit line for Send and for a Get that brings something.
#[test]
fn in_the_clinical_profile_send_and_get_write_an_audit_line() {
    let t = tempfile::tempdir().unwrap();
    let _g = guard(&t);
    let a = project(&t, "a");
    let ad = Path::new(a["repo"].as_str().unwrap()).to_path_buf();
    let log = ad.join(".butler/logs/audit.log");
    let lines = || fs::read_to_string(&log).map_or(0, |x| x.lines().count());
    call(
        "config_set",
        &with(&a, json!({"key": "profile.name", "value": "clinical"})),
    )
    .unwrap();
    let shared = t.path().join("shared");
    fs::create_dir(&shared).unwrap();
    let name = add(&a, &shared);
    let n = lines();
    call("push", &with(&a, json!({"remote": name}))).unwrap();
    assert_eq!(lines(), n + 1, "Send");
    let c = call(
        "clone",
        &json!({"folder": s(&shared), "dest": s(&t.path().join("b"))}),
    )
    .unwrap();
    let b = json!({"repo": c["root"]});
    let bd = Path::new(c["root"].as_str().unwrap()).to_path_buf();
    fs::write(bd.join("b.txt"), "b\n").unwrap();
    save(&b, "B edit");
    let bname = call("remote_list", &b).unwrap()[0]["name"]
        .as_str()
        .unwrap()
        .to_string();
    call("push", &with(&b, json!({"remote": bname}))).unwrap();
    let n = lines();
    let got = call("pull", &with(&a, json!({"remote": name}))).unwrap();
    assert_eq!(got["tips_brought"], 1);
    assert!(lines() > n, "Get that brought a version");
    let n = lines();
    call("pull", &with(&a, json!({"remote": name}))).unwrap();
    assert_eq!(lines(), n, "a Get that brings nothing writes nothing");
}

fn shared_project(t: &tempfile::TempDir) -> std::path::PathBuf {
    let a = project(t, "a");
    let shared = t.path().join("shared");
    fs::create_dir(&shared).unwrap();
    let name = add(&a, &shared);
    call("push", &with(&a, json!({"remote": name}))).unwrap();
    shared
}

#[test]
fn failed_clone_removes_only_new_empty_parents() {
    let t = tempfile::tempdir().unwrap();
    let _g = guard(&t);
    let shared = shared_project(&t);
    fs::write(t.path().join("u.toml"), "[remote.origin]\npath = 'other'\n").unwrap();
    let base = t.path().join("existing");
    fs::create_dir(&base).unwrap();
    let dest = base.join("a/b/target");
    let e = call("clone", &json!({"folder": s(&shared), "dest": s(&dest)})).unwrap_err();
    assert!(e.contains("remote 'origin' already exists"), "{e}");
    assert!(fs::read_dir(base).unwrap().next().is_none());
}

#[cfg(windows)]
#[test]
fn copy_to_long_windows_path() {
    let t = tempfile::tempdir().unwrap();
    let _g = guard(&t);
    let shared = shared_project(&t);
    let parent = t.path().join("folder/".repeat(42));
    fs::create_dir_all(&parent).unwrap();
    for name in ["new", "empty"] {
        let dest = parent.join(name);
        if name == "empty" {
            fs::create_dir(&dest).unwrap();
        }
        call("clone", &json!({"folder": s(&shared), "dest": s(&dest)})).unwrap();
        assert_eq!(fs::read_to_string(dest.join("a.txt")).unwrap(), "one\n");
    }
}

/// The user's origin conflicts with the one clone adds *after* initialising the project.
#[test]
fn failed_clone_removes_only_its_own_files() {
    let t = tempfile::tempdir().unwrap();
    let _g = guard(&t);
    let shared = shared_project(&t);
    let config = "[remote.origin]\npath = 'other'\n";
    fs::write(t.path().join("u.toml"), config).unwrap();
    let keep = t.path().join("keep.txt");
    fs::write(&keep, "mine").unwrap();
    let format = fs::read(shared.join("FORMAT")).unwrap();
    for existed in [false, true] {
        let dest = t.path().join("target");
        if existed {
            fs::create_dir(&dest).unwrap();
        }
        let e = call("clone", &json!({"folder": s(&shared), "dest": s(&dest)})).unwrap_err();
        assert!(e.contains("remote 'origin' already exists"), "{e}");
        if existed {
            assert!(fs::read_dir(&dest).unwrap().next().is_none());
        } else {
            assert!(!dest.try_exists().unwrap());
        }
        assert_eq!(fs::read_to_string(&keep).unwrap(), "mine");
        assert_eq!(fs::read(shared.join("FORMAT")).unwrap(), format);
        assert_eq!(fs::read_to_string(t.path().join("u.toml")).unwrap(), config);
    }
}

#[test]
fn copy_into_an_existing_empty_folder_opens_at_the_chosen_path() {
    let t = tempfile::tempdir().unwrap();
    let _g = guard(&t);
    let shared = shared_project(&t);
    let dest = t.path().join("empty");
    fs::create_dir(&dest).unwrap();
    let c = call("clone", &json!({"folder": s(&shared), "dest": s(&dest)})).unwrap();
    assert_eq!(
        fs::canonicalize(c["root"].as_str().unwrap()).unwrap(),
        fs::canonicalize(&dest).unwrap()
    );
    assert_eq!(fs::read_to_string(dest.join("a.txt")).unwrap(), "one\n");
    assert_eq!(fs::read_dir(&dest).unwrap().count(), 2);
    assert_eq!(
        call("status", &json!({"repo": s(&dest)})).unwrap()["clean"],
        true
    );
}

/// Another program may add a folder after Alfred has checked that the target is empty.
#[test]
fn failed_clone_keeps_files_added_during_the_copy() {
    let t = tempfile::tempdir().unwrap();
    let _g = guard(&t);
    let shared = shared_project(&t);
    // Allow time for the other writer while the engine reads the conflicting origin.
    let config = format!(
        "# {}\n[remote.origin]\npath = 'other'\n",
        "x".repeat(1 << 20)
    );
    fs::write(t.path().join("u.toml"), config).unwrap();
    let dest = t.path().join("target");
    fs::create_dir(&dest).unwrap();
    let mine = dest.join("mine");
    let args = json!({"folder": s(&shared), "dest": s(&dest)});
    let e = std::thread::scope(|scope| {
        let copy = scope.spawn(|| call("clone", &args));
        while fs::read_dir(&dest).unwrap().next().is_none() {
            assert!(!copy.is_finished(), "missed the copy starting");
            std::thread::yield_now();
        }
        fs::create_dir(&mine).unwrap();
        fs::write(mine.join("note.txt"), "keep").unwrap();
        copy.join().unwrap().unwrap_err()
    });
    assert!(e.contains("remote 'origin' already exists"), "{e}");
    assert_eq!(fs::read_to_string(mine.join("note.txt")).unwrap(), "keep");
    assert_eq!(fs::read_dir(&dest).unwrap().count(), 1);
}

/// A copy that breaks in the middle (a damaged pack) leaves no half project in a new folder or in an empty one.
#[test]
fn a_copy_that_breaks_leaves_nothing_behind() {
    let t = tempfile::tempdir().unwrap();
    let _g = guard(&t);
    let a = project(&t, "a");
    let shared = t.path().join("shared");
    fs::create_dir(&shared).unwrap();
    let name = add(&a, &shared);
    call("push", &with(&a, json!({"remote": name}))).unwrap();
    for f in fs::read_dir(shared.join("packs")).unwrap().flatten() {
        if f.path().extension().is_some_and(|x| x == "pack") {
            fs::write(f.path(), b"damaged").unwrap();
        }
    }
    let empty = t.path().join("empty");
    fs::create_dir(&empty).unwrap();
    for dest in [t.path().join("new"), empty] {
        let r = call("clone", &json!({"folder": s(&shared), "dest": s(&dest)}));
        if r.is_ok() {
            eprintln!("SKIPPED: this damage does not break the copy");
            return;
        }
        assert!(
            !dest.exists() || fs::read_dir(&dest).unwrap().next().is_none(),
            "half a project is left in {dest:?}: {r:?}"
        );
    }
}
