//! Restore a saved folder or version through Alfred. Only synthetic projects and files.
use butler_gui::call;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

static CONFIG: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn project(base: &Path) -> (PathBuf, Value) {
    std::env::set_var("BUTLER_USER_CONFIG", base.join("user.toml"));
    let d = base.join("work");
    fs::create_dir_all(d.join("notes/sub")).unwrap();
    fs::write(d.join("notes/a.txt"), "one").unwrap();
    fs::write(d.join("notes/sub/b.txt"), "bee").unwrap();
    fs::write(d.join("top.txt"), "top").unwrap();
    call("init", &json!({"repo": d})).unwrap();
    let save = |m| call("commit", &json!({"repo": d, "message": m})).unwrap();
    save("first");
    fs::write(d.join("top.txt"), "new top").unwrap();
    let saved = save("only top changed");
    fs::write(d.join("notes/a.txt"), "two").unwrap();
    fs::write(d.join("top.txt"), "latest").unwrap();
    save("third");
    let a = json!({"repo": d, "rev": saved["id"], "path": "notes"});
    (d, a)
}

fn read(p: PathBuf) -> String {
    fs::read_to_string(p).unwrap()
}

#[test]
fn unchanged_folders_are_listed_for_the_chosen_version() {
    let _g = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let t = tempfile::tempdir().unwrap();
    let (_d, a) = project(t.path());
    assert_eq!(
        call("show", &a).unwrap()["files"].as_array().unwrap().len(),
        1
    );
    assert_eq!(
        call("restore_folders", &a).unwrap(),
        json!(["notes", "notes/sub"])
    );
}

#[test]
fn folder_copy_includes_unchanged_nested_files() {
    let _g = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let t = tempfile::tempdir().unwrap();
    let (d, mut a) = project(t.path());
    let out = t.path().join("new/copy");
    a["to"] = json!(out);
    let copy = call("restore_copy", &a).unwrap();
    assert_eq!(copy["restored"], json!(["notes/a.txt", "notes/sub/b.txt"]));
    assert_eq!(read(out.join("notes/a.txt")), "one");
    assert_eq!(read(out.join("notes/sub/b.txt")), "bee");
    assert!(!out.join("top.txt").exists());
    assert_eq!(read(d.join("notes/a.txt")), "two");
}

#[test]
fn whole_version_copy_to_an_empty_folder() {
    let _g = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let t = tempfile::tempdir().unwrap();
    let (d, mut a) = project(t.path());
    let out = t.path().join("out");
    fs::create_dir(&out).unwrap();
    a["to"] = json!(out);
    a["path"] = json!(".");
    call("restore_copy", &a).unwrap();
    assert_eq!(read(out.join("top.txt")), "new top");
    assert_eq!(read(out.join("notes/a.txt")), "one");
    assert_eq!(read(out.join("notes/sub/b.txt")), "bee");
    assert!(!out.join(".butler").exists());
    assert_eq!(read(d.join("top.txt")), "latest");
}

#[test]
fn copy_refuses_nonempty_and_in_project_destinations() {
    let _g = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let t = tempfile::tempdir().unwrap();
    let (d, mut a) = project(t.path());
    let out = t.path().join("full");
    fs::create_dir(&out).unwrap();
    fs::write(out.join("keep"), "keep").unwrap();
    a["to"] = json!(out);
    let e = call("restore_copy", &a).unwrap_err();
    assert!(e.contains("not empty"), "{e}");
    assert_eq!(read(out.join("keep")), "keep");
    assert!(!out.join("notes").exists());
    a["to"] = json!(d.join("inside"));
    let e = call("restore_copy", &a).unwrap_err();
    assert!(e.contains("outside the project"), "{e}");
    assert!(!d.join("inside").exists());
}

#[test]
fn no_replacement_without_a_preview() {
    let _g = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let t = tempfile::tempdir().unwrap();
    let (d, a) = project(t.path());
    let e = call("restore_replace", &a).unwrap_err();
    assert!(e.contains("changed"), "{e}");
    assert_eq!(read(d.join("notes/a.txt")), "two");
}

#[test]
fn file_action_cannot_bypass_the_folder_question() {
    let _g = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let t = tempfile::tempdir().unwrap();
    let (d, mut a) = project(t.path());
    fs::write(d.join("notes/a.txt"), "draft").unwrap();
    a["mode"] = json!("replace");
    for path in ["notes", "."] {
        a["path"] = json!(path);
        let e = call("restore", &a).unwrap_err();
        assert!(e.contains("changed"), "{e}");
        assert_eq!(read(d.join("notes/a.txt")), "draft");
    }
}

#[test]
fn copy_refusals_follow_the_window_language() {
    let _g = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let t = tempfile::tempdir().unwrap();
    let (d, mut a) = project(t.path());
    a["to"] = json!(d.join("inside"));
    for lang in ["ta", "hi"] {
        a["lang"] = json!(lang);
        assert_eq!(
            call("restore_copy", &a).unwrap_err(),
            butler_gui::i18n::catalogue(lang)["care.dest_inside"]
        );
    }
    assert!(!d.join("inside").exists());
}

#[test]
fn clean_version_waits_for_confirmation_and_keeps_extra_files() {
    let _g = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let t = tempfile::tempdir().unwrap();
    let (d, mut a) = project(t.path());
    a["path"] = json!(".");
    a["rev"] = json!("HEAD~1");
    fs::write(d.join("extra.txt"), "keep").unwrap();
    let p = call("restore_preview", &a).unwrap();
    assert_eq!(p["unsaved"], json!([]));
    assert_eq!(p["rev"], call("timeline", &a).unwrap()[1]["id"]);
    assert!(call("restore_replace", &a).unwrap_err().contains("changed"));
    assert_eq!(read(d.join("notes/a.txt")), "two");
    assert_eq!(read(d.join("top.txt")), "latest");
    a["rev"] = p["rev"].clone();
    a["stamp"] = p["stamp"].clone();
    call("restore_replace", &a).unwrap();
    assert_eq!(read(d.join("notes/a.txt")), "one");
    assert_eq!(read(d.join("top.txt")), "new top");
    assert_eq!(read(d.join("extra.txt")), "keep");
}

#[test]
fn folder_preview_names_only_unsaved_files_it_will_replace() {
    let _g = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let t = tempfile::tempdir().unwrap();
    let (d, mut a) = project(t.path());
    fs::write(d.join("notes/sub/b.txt"), "unsaved").unwrap();
    fs::write(d.join("notes/local.txt"), "keep").unwrap();
    fs::write(d.join("top.txt"), "outside").unwrap();
    let p = call("restore_preview", &a).unwrap();
    assert_eq!(p["unsaved"], json!(["notes/sub/b.txt"]));
    assert_eq!(read(d.join("notes/a.txt")), "two");
    assert_eq!(read(d.join("notes/sub/b.txt")), "unsaved");
    a["stamp"] = p["stamp"].clone();
    call("restore_replace", &a).unwrap();
    assert_eq!(read(d.join("notes/a.txt")), "one");
    assert_eq!(read(d.join("notes/sub/b.txt")), "bee");
    assert_eq!(read(d.join("notes/local.txt")), "keep");
    assert_eq!(read(d.join("top.txt")), "outside");
}

#[test]
fn version_preview_counts_new_collisions_even_if_now_ignored() {
    let _g = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let t = tempfile::tempdir().unwrap();
    let (d, mut a) = project(t.path());
    a["path"] = json!(".");
    fs::remove_dir_all(d.join("notes")).unwrap();
    call("commit", &json!({"repo": d, "message": "removed notes"})).unwrap();
    fs::create_dir_all(d.join("notes/sub")).unwrap();
    fs::write(d.join("notes/a.txt"), "added").unwrap();
    fs::write(d.join("notes/sub/b.txt"), "ignored").unwrap();
    fs::write(d.join(".butlerignore"), "notes/sub/\n").unwrap();
    fs::remove_file(d.join("top.txt")).unwrap();
    let p = call("restore_preview", &a).unwrap();
    assert_eq!(p["unsaved"], json!(["notes/a.txt", "notes/sub/b.txt"]));
    assert!(!d.join("top.txt").exists());
    assert_eq!(read(d.join("notes/sub/b.txt")), "ignored");
    a["stamp"] = p["stamp"].clone();
    call("restore_replace", &a).unwrap();
    assert_eq!(read(d.join("notes/sub/b.txt")), "bee");
    assert_eq!(read(d.join("top.txt")), "new top");
}

#[test]
fn confirmation_is_bound_to_scope_version_and_current_unsaved_bytes() {
    let _g = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let t = tempfile::tempdir().unwrap();
    let (d, mut a) = project(t.path());
    fs::write(d.join("notes/sub/b.txt"), "draft").unwrap();
    let p = call("restore_preview", &a).unwrap();
    a["stamp"] = p["stamp"].clone();
    for (key, value) in [("path", "."), ("rev", "HEAD")] {
        let mut other = a.clone();
        other[key] = json!(value);
        assert!(call("restore_replace", &other)
            .unwrap_err()
            .contains("changed"));
    }
    fs::write(d.join("notes/sub/b.txt"), "newer").unwrap();
    assert!(call("restore_replace", &a).unwrap_err().contains("changed"));
    assert_eq!(read(d.join("notes/a.txt")), "two");
    assert_eq!(read(d.join("notes/sub/b.txt")), "newer");
    a["stamp"] = call("restore_preview", &a).unwrap()["stamp"].clone();
    fs::write(d.join("notes/a.txt"), "another change").unwrap();
    assert!(call("restore_replace", &a).unwrap_err().contains("changed"));
    assert_eq!(read(d.join("notes/a.txt")), "another change");
}

#[test]
fn a_case_collision_is_never_silently_forced() {
    let _g = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let t = tempfile::tempdir().unwrap();
    let (d, a) = project(t.path());
    fs::write(d.join("notes/a.txt"), "unsaved").unwrap();
    fs::remove_file(d.join("notes/sub/b.txt")).unwrap();
    fs::write(d.join("notes/sub/B.TXT"), "other case").unwrap();
    fs::write(d.join(".butlerignore"), "notes/sub/B.TXT\n").unwrap();
    let e = call("restore_preview", &a).unwrap_err();
    assert!(e.contains("notes/sub/b.txt"), "{e}");
    assert_eq!(read(d.join("notes/sub/B.TXT")), "other case");
    assert_eq!(read(d.join("notes/a.txt")), "unsaved");
}

#[test]
fn linked_ancestor_is_refused_before_any_replacement() {
    let _g = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let t = tempfile::tempdir().unwrap();
    let (d, mut a) = project(t.path());
    let sub = d.join("notes").join("sub");
    let outside = t.path().join("outside");
    fs::rename(&sub, &outside).unwrap();
    fs::write(outside.join("b.txt"), "outside").unwrap();
    #[cfg(windows)]
    {
        let output = std::process::Command::new("cmd")
            .args(["/D", "/C", "mklink", "/J", "sub"])
            .arg(&outside)
            .current_dir(d.join("notes"))
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, &sub).unwrap();
    let result = call("restore_preview", &a).and_then(|p| {
        a["stamp"] = p["stamp"].clone();
        call("restore_replace", &a)
    });
    let e = result.unwrap_err();
    assert!(e.contains("link"), "{e}");
    assert_eq!(read(outside.join("b.txt")), "outside");
    assert_eq!(read(d.join("notes/a.txt")), "two");
}
