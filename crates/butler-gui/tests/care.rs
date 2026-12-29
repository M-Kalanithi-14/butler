//! SPEC-011 FR-8, FR-9 (T-6): Project care through the same `call` the Alfred window uses: check, free disk space (trial,
//! real run, the places where it is refused), and the exports (their folders, a break in the middle). Synthetic data only.
use butler_gui::call;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

static USER_CONFIG: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn lock() -> std::sync::MutexGuard<'static, ()> {
    USER_CONFIG.lock().unwrap_or_else(|e| e.into_inner())
}

/// A folder with two saved versions; the user config is a file of its own.
fn folder() -> (tempfile::TempDir, Value) {
    let t = tempfile::tempdir().unwrap();
    std::env::set_var("BUTLER_USER_CONFIG", t.path().join("u.toml"));
    let d = t.path().join("proj");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("a.txt"), "one\n").unwrap();
    let a = json!({"repo": d.display().to_string()});
    call("init", &a).unwrap();
    call("commit", &json!({"repo": a["repo"], "message": "first"})).unwrap();
    std::fs::write(d.join("a.txt"), "two\n").unwrap();
    call("commit", &json!({"repo": a["repo"], "message": "second"})).unwrap();
    (t, a)
}

fn with(a: &Value, mut extra: Value) -> Value {
    extra["repo"] = a["repo"].clone();
    extra
}

fn root(a: &Value) -> PathBuf {
    PathBuf::from(a["repo"].as_str().unwrap())
}

#[cfg(windows)]
fn link(from: &Path, to: &Path) {
    let o = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(from)
        .arg(to)
        .output()
        .unwrap();
    assert!(o.status.success(), "{o:?}");
}

#[cfg(unix)]
fn link(from: &Path, to: &Path) {
    std::os::unix::fs::symlink(to, from).unwrap();
}

fn files(d: &Path) -> Vec<PathBuf> {
    let mut v = vec![];
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        if e.path().is_dir() {
            v.extend(files(&e.path()));
        } else {
            v.push(e.path());
        }
    }
    v.sort();
    v
}

/// Names, bytes and times of every file of a folder.
fn snap(d: &Path) -> Vec<(PathBuf, Vec<u8>, std::time::SystemTime)> {
    files(d)
        .into_iter()
        .map(|p| {
            let m = std::fs::metadata(&p).unwrap().modified().unwrap();
            (p.clone(), std::fs::read(&p).unwrap(), m)
        })
        .collect()
}

/// The numbers of a trial, as the window gives them back to the real run.
fn agreed(t: &Value) -> Value {
    json!({"agreed": {"packed": t["packed"], "dup": t["already_packed_loose_removed"],
        "dead": t["unreachable_removed"], "ar": t["retention"]["removed"].as_array().unwrap().len()}})
}

#[test]
fn check_is_good_then_finds_a_missing_object_and_changes_nothing() {
    let _l = lock();
    let (_t, a) = folder();
    for full in [false, true] {
        let r = call("care_fsck", &with(&a, json!({"full": full}))).unwrap();
        assert_eq!(r["problems"], json!([]));
        assert!(r["checked"].as_u64().unwrap() > 0);
    }
    let loose = files(&root(&a).join(".butler/objects/loose"));
    assert!(!loose.is_empty());
    std::fs::remove_file(&loose[0]).unwrap();
    let before = snap(&root(&a).join(".butler"));
    for full in [false, true] {
        let r = call("care_fsck", &with(&a, json!({"full": full}))).unwrap();
        assert!(!r["problems"].as_array().unwrap().is_empty(), "{r}");
    }
    assert!(
        before == snap(&root(&a).join(".butler")),
        "a check changes nothing: names, bytes and times"
    );
}

#[test]
fn free_disk_space_trial_and_run_agree_and_the_files_stay() {
    let _l = lock();
    let (_t, a) = folder();
    let st = call("care_state", &a).unwrap();
    assert!(
        st["gc_block"].is_null() && st["size"].as_u64().unwrap() > 0,
        "{st}"
    );
    let t = call("care_gc_trial", &a).unwrap();
    assert_eq!(t["dry_run"], true);
    assert!(t["packed"].as_u64().unwrap() > 0 && t["size"].as_u64().unwrap() > 0);
    let r = call("care_gc_run", &with(&a, agreed(&t))).unwrap();
    for k in [
        "packed",
        "already_packed_loose_removed",
        "unreachable_removed",
    ] {
        assert_eq!(t[k], r[k], "{k}");
    }
    assert!(r["before"].as_u64().is_some() && r["after"].as_u64().is_some());
    assert_eq!(
        std::fs::read_to_string(root(&a).join("a.txt")).unwrap(),
        "two\n"
    );
    assert_eq!(
        call("care_fsck", &with(&a, json!({"full": true}))).unwrap()["problems"],
        json!([])
    );
    assert_eq!(call("care_gc_trial", &a).unwrap()["packed"], 0);
}

#[test]
fn free_disk_space_is_refused_in_the_clinical_profile_a_merge_and_without_refs() {
    let _l = lock();
    // clinical
    let (_t, a) = folder();
    call(
        "config_set",
        &with(&a, json!({"key": "profile.name", "value": "clinical"})),
    )
    .unwrap();
    assert!(call("care_state", &a).unwrap()["gc_block"]
        .as_str()
        .unwrap()
        .contains("clinical"));
    assert!(call("care_gc_trial", &a).is_err() && call("care_gc_run", &with(&a, agreed(&json!({"packed":0,"already_packed_loose_removed":0,"unreachable_removed":0,"retention":{"removed":[]}})))).is_err());
    assert_eq!(call("care_fsck", &a).unwrap()["problems"], json!([]));
    // a merge that is not finished
    let (_t2, b) = folder();
    let first = call("timeline", &b).unwrap()[1]["id"]
        .as_str()
        .unwrap()
        .to_string();
    call(
        "branch_create",
        &with(&b, json!({"name": "side", "rev": first})),
    )
    .unwrap();
    call("switch", &with(&b, json!({"name": "side"}))).unwrap();
    std::fs::write(root(&b).join("a.txt"), "three\n").unwrap();
    call("commit", &with(&b, json!({"message": "side"}))).unwrap();
    call("switch", &with(&b, json!({"name": "main"}))).unwrap();
    let m = call("merge", &with(&b, json!({"branch": "side"}))).unwrap();
    assert!(!m["conflicts"].as_array().unwrap().is_empty(), "{m}");
    assert!(call("care_state", &b).unwrap()["gc_block"].is_string());
    assert!(call("care_gc_trial", &b).is_err());
    // a list of branches and names that cannot be read
    let (_t3, c) = folder();
    let refs = root(&c).join(".butler/refs");
    std::fs::remove_dir_all(&refs).unwrap();
    std::fs::write(&refs, "not a folder").unwrap();
    assert!(call("care_gc_trial", &c).is_err());
}

#[test]
fn exports_go_to_new_or_empty_folders_outside_the_project() {
    let _l = lock();
    let (t, a) = folder();
    let id = call("timeline", &a).unwrap()[0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let put = |p: &Path| with(&a, json!({"to": p.display().to_string(), "rev": id}));
    let full = t.path().join("full");
    std::fs::create_dir(&full).unwrap();
    std::fs::write(full.join("x.txt"), "x").unwrap();
    let file = t.path().join("a-file");
    std::fs::write(&file, "x").unwrap();
    for (to, why) in [
        (root(&a), "the project itself"),
        (root(&a).join("inside"), "inside the project"),
        (root(&a).join(".butler").join("x"), "inside the store"),
        (full.clone(), "a folder with files"),
        (file, "a file"),
        (t.path().join("a/../b"), "dots"),
        (t.path().to_path_buf(), "the folder that holds the project"),
    ] {
        for cmd in ["care_export_git", "care_export_crate"] {
            assert!(call(cmd, &put(&to)).is_err(), "{cmd}: {why}");
        }
    }
    // through a link (a junction on Windows) that leads into the project
    let l = t.path().join("link");
    link(&l, &root(&a));
    for cmd in ["care_export_git", "care_export_crate"] {
        assert!(
            call(cmd, &put(&l.join("out"))).is_err(),
            "{cmd}: through a link"
        );
    }
    assert!(!root(&a).join("out").exists());
    // the same folder in other letter case (Windows compares without case)
    if cfg!(windows) {
        let up = PathBuf::from(format!(
            "{}\\inside2",
            root(&a).display().to_string().to_uppercase()
        ));
        assert!(
            call("care_export_git", &put(&up)).is_err(),
            "other letter case"
        );
        assert!(!root(&a).join("inside2").exists());
    }
    assert!(call("care_export_git", &with(&a, json!({"to": "relative"}))).is_err());
    assert!(
        !root(&a).join("inside").exists(),
        "a refused export makes nothing"
    );
    // an empty folder, and one that does not exist yet
    let empty = t.path().join("empty");
    std::fs::create_dir(&empty).unwrap();
    let c = call("care_export_crate", &put(&empty)).unwrap();
    assert_eq!(c["files"], 1);
    assert_eq!(
        std::fs::read_to_string(empty.join("a.txt")).unwrap(),
        "two\n"
    );
    assert!(empty.join("ro-crate-metadata.json").is_file());
    let g = t.path().join("deep").join("git");
    let r = call("care_export_git", &put(&g)).unwrap();
    assert_eq!(r["commits"], 2);
    assert!(g.join(".git").is_dir());
    assert!(
        call("care_export_git", &put(&g)).is_err(),
        "now it has files"
    );
}

#[test]
fn an_export_that_breaks_leaves_nothing_half_made() {
    let _l = lock();
    let (t, a) = folder();
    let to = t.path().join("never");
    let old = std::env::var_os("PATH");
    std::env::set_var("PATH", "");
    let e = call(
        "care_export_git",
        &with(&a, json!({"to": to.display().to_string()})),
    );
    if let Some(p) = old {
        std::env::set_var("PATH", p);
    }
    let e = e.unwrap_err();
    assert!(e.contains("did not finish"), "{e}");
    assert!(!to.exists());
    // an empty folder that was there stays, and stays empty
    let empty = t.path().join("empty");
    std::fs::create_dir(&empty).unwrap();
    let old = std::env::var_os("PATH");
    std::env::set_var("PATH", "");
    let e = call(
        "care_export_git",
        &with(&a, json!({"to": empty.display().to_string()})),
    );
    if let Some(p) = old {
        std::env::set_var("PATH", p);
    }
    assert!(e.is_err());
    assert!(empty.is_dir() && std::fs::read_dir(&empty).unwrap().next().is_none());
}

/// Removes `BUTLER_GC_KEEP_SECS` again, also when an assertion fails.
struct KeepNow;
impl Drop for KeepNow {
    fn drop(&mut self) {
        std::env::remove_var("BUTLER_GC_KEEP_SECS");
        std::env::remove_var("BUTLER_RETENTION_NOW");
    }
}

#[test]
fn free_space_uses_one_locked_run_for_the_confirmed_counts() {
    let source = include_str!("../src/lib.rs");
    let run = source
        .split("\"care_gc_run\" =>")
        .nth(1)
        .unwrap()
        .split("\"care_export_git\" =>")
        .next()
        .unwrap();
    assert!(!run.contains(".gc(true)") && !run.contains(".gc(false)"));
    assert!(run.contains(".gc_confirmed(agreed)"));
}

/// The old autosave holds loose objects until retention runs. A second dry run
/// cannot detect the extra deletions caused by the real run itself.
#[cfg(feature = "test-hooks")]
#[test]
fn free_space_refuses_extra_deletions_before_removing_any_autosave() {
    let _l = lock();
    let _k = KeepNow;
    let (_t, a) = folder();
    let repo = butler_core::Repo::open(&root(&a)).unwrap();
    std::fs::write(root(&a).join("a.txt"), "autosaved\n").unwrap();
    repo.autosave().unwrap().unwrap();
    std::env::set_var("BUTLER_GC_KEEP_SECS", "0");
    std::env::set_var("BUTLER_RETENTION_NOW", "4000000000");
    let trial = call("care_gc_trial", &a).unwrap();
    assert_eq!(trial["retention"]["removed"].as_array().unwrap().len(), 1);
    let mut consent = agreed(&trial);
    consent["agreed"]["dead"] = json!(0);
    let before = snap(&root(&a).join(".butler/objects"));
    let r = call("care_gc_run", &with(&a, consent)).unwrap();
    assert_eq!(r["changed"], true, "{r}");
    assert!(r["trial"]["unreachable_removed"].as_u64().unwrap() > 0);
    assert_eq!(repo.autosave_count().unwrap(), 1);
    assert_eq!(snap(&root(&a).join(".butler/objects")), before);
    let done = call("care_gc_run", &with(&a, agreed(&r["trial"]))).unwrap();
    assert_eq!(agreed(&done), agreed(&r["trial"]));
    assert_eq!(repo.autosave_count().unwrap(), 0);
    assert_eq!(
        call("care_fsck", &with(&a, json!({"full": true}))).unwrap()["problems"],
        json!([])
    );
}

#[test]
fn free_disk_space_with_real_unreachable_objects_and_a_change_after_the_trial() {
    let _l = lock();
    let _k = KeepNow;
    std::env::set_var("BUTLER_GC_KEEP_SECS", "0"); // only a Butler built with the test hooks reads it
    let (_t, a) = folder();
    call("branch_create", &with(&a, json!({"name": "side"}))).unwrap();
    call("switch", &with(&a, json!({"name": "side"}))).unwrap();
    std::fs::write(root(&a).join("side.txt"), "only on side\n").unwrap();
    call("commit", &with(&a, json!({"message": "side"}))).unwrap();
    call("switch", &with(&a, json!({"name": "main"}))).unwrap();
    let l = call("branch_loss", &with(&a, json!({"name": "side"}))).unwrap();
    call(
        "branch_delete",
        &with(
            &a,
            json!({"name": "side", "tip": l["tip"], "lost": l["only_here"]}),
        ),
    )
    .unwrap();
    let trial = call("care_gc_trial", &a).unwrap();
    if trial["unreachable_removed"] == 0 {
        eprintln!("skipped: needs butler-core with test-hooks (cargo test -p butler-gui --features butler-core/test-hooks)");
        return;
    }
    // something new after the trial: more would be packed, so nothing is changed and a new trial comes back
    std::fs::write(root(&a).join("a.txt"), "three\n").unwrap();
    call("commit", &with(&a, json!({"message": "third"}))).unwrap();
    let before = snap(&root(&a).join(".butler/objects"));
    let r = call("care_gc_run", &with(&a, agreed(&trial))).unwrap();
    assert_eq!(r["changed"], true, "{r}");
    assert!(r["trial"]["packed"].as_u64() > trial["packed"].as_u64());
    assert!(
        before == snap(&root(&a).join(".butler/objects")),
        "a refused run changes nothing"
    );
    // with the new numbers the real run is done, and it equals the trial
    let r = call("care_gc_run", &with(&a, agreed(&r["trial"]))).unwrap();
    assert_eq!(r["unreachable_removed"], trial["unreachable_removed"]);
    assert!(r["unreachable_removed"].as_u64().unwrap() > 0);
    // every version that is still listed opens, and a full check finds nothing
    for v in call("timeline", &a).unwrap().as_array().unwrap() {
        call("show", &with(&a, json!({"rev": v["id"]}))).unwrap();
    }
    assert_eq!(
        call("care_fsck", &with(&a, json!({"full": true}))).unwrap()["problems"],
        json!([])
    );
    assert_eq!(
        std::fs::read_to_string(root(&a).join("a.txt")).unwrap(),
        "three\n"
    );
}
