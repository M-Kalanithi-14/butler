//! Explorer menu start arguments and quiet actions (SPEC-004 FR-9). No window, no registry: the
//! registry part is tested in butler-shell and the butler-cli shell tests.
use butler_gui::{call, quiet_action, start_request};
use serde_json::json;
use std::path::Path;

// The process-wide user config variable is set under this lock; every test that reads it takes it too.
static USER_CONFIG: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn user_config(dir: &Path) {
    std::env::set_var("BUTLER_USER_CONFIG", dir.join("u.toml"));
    call(
        "config_set",
        &json!({"global": true, "key": "user.name", "value": "Bea"}),
    )
    .unwrap();
    call(
        "config_set",
        &json!({"global": true, "key": "user.email", "value": "bea@example.org"}),
    )
    .unwrap();
}

fn args(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

#[test]
fn start_request_without_flags_is_none() {
    assert!(start_request(&args(&["alfred.exe"])).unwrap().is_none());
}

#[test]
fn start_request_open_names_the_repository() {
    let _g = USER_CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let t = tempfile::tempdir().unwrap();
    user_config(t.path());
    let repo = t.path().join("thesis");
    std::fs::create_dir(&repo).unwrap();
    call("init", &json!({"repo": repo.to_str().unwrap()})).unwrap();
    // Explorer's background path may carry a trailing `.` (see butler-shell); it must still resolve.
    let p = repo.join(".");
    let v = start_request(&args(&["alfred.exe", "--open", p.to_str().unwrap()]))
        .unwrap()
        .unwrap();
    assert_eq!(v["file"], json!(null));
    assert_eq!(
        Path::new(v["repo"].as_str().unwrap())
            .canonicalize()
            .unwrap(),
        repo.canonicalize().unwrap()
    );
}

#[test]
fn start_request_history_names_the_file_inside_the_repository() {
    let _g = USER_CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let t = tempfile::tempdir().unwrap();
    user_config(t.path());
    let repo = t.path().join("proj");
    std::fs::create_dir_all(repo.join("sub")).unwrap();
    call("init", &json!({"repo": repo.to_str().unwrap()})).unwrap();
    std::fs::write(repo.join("sub").join("a.txt"), "x\n").unwrap();
    let file = repo.join("sub").join("a.txt");
    let v = start_request(&args(&["alfred.exe", "--history", file.to_str().unwrap()]))
        .unwrap()
        .unwrap();
    assert_eq!(v["file"], json!("sub/a.txt"));
}

#[test]
fn start_request_refuses_a_folder_that_is_not_a_butler_folder() {
    let t = tempfile::tempdir().unwrap();
    let e =
        start_request(&args(&["alfred.exe", "--open", t.path().to_str().unwrap()])).unwrap_err();
    assert!(e.contains("not a Butler folder"), "{e}");
}

#[test]
fn quiet_save_makes_a_version_and_says_nothing_changed_after() {
    let _g = USER_CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let t = tempfile::tempdir().unwrap();
    user_config(t.path());
    let repo = t.path().join("proj");
    std::fs::create_dir(&repo).unwrap();
    call("init", &json!({"repo": repo.to_str().unwrap()})).unwrap();
    let file = repo.join("notes.txt");
    std::fs::write(&file, "one\n").unwrap();
    let msg = quiet_action("save", file.to_str().unwrap()).unwrap();
    assert!(msg.contains("1 file"), "{msg}");
    let hist = call(
        "history",
        &json!({"repo": repo.to_str().unwrap(), "path": "notes.txt"}),
    )
    .unwrap();
    assert_eq!(hist.as_array().unwrap().len(), 1);
    assert_eq!(hist[0]["message"], json!("Saved from Explorer"));
    // Nothing changed since: refused, no new version.
    assert!(quiet_action("save", file.to_str().unwrap()).is_err());
}

#[test]
fn quiet_save_of_a_folder_saves_the_whole_repository_at_its_root() {
    let _g = USER_CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let t = tempfile::tempdir().unwrap();
    user_config(t.path());
    let repo = t.path().join("proj2");
    std::fs::create_dir(&repo).unwrap();
    call("init", &json!({"repo": repo.to_str().unwrap()})).unwrap();
    std::fs::write(repo.join("a.txt"), "a\n").unwrap();
    let msg = quiet_action("save", repo.join(".").to_str().unwrap()).unwrap();
    assert!(msg.contains("1 file"), "{msg}");
}

#[test]
fn quiet_lock_and_unlock_a_file() {
    let _g = USER_CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let t = tempfile::tempdir().unwrap();
    user_config(t.path());
    let repo = t.path().join("proj3");
    std::fs::create_dir(&repo).unwrap();
    call("init", &json!({"repo": repo.to_str().unwrap()})).unwrap();
    let file = repo.join("report.txt");
    std::fs::write(&file, "r\n").unwrap();
    quiet_action("save", file.to_str().unwrap()).unwrap();
    assert!(quiet_action("lock", file.to_str().unwrap())
        .unwrap()
        .contains("Locked"));
    quiet_action("unlock", file.to_str().unwrap()).unwrap();
}

#[test]
fn quiet_action_refuses_a_folder_outside_any_repository() {
    let t = tempfile::tempdir().unwrap();
    let f = t.path().join("loose.txt");
    std::fs::write(&f, "x").unwrap();
    let e = quiet_action("save", f.to_str().unwrap()).unwrap_err();
    assert!(e.contains("not a Butler folder"), "{e}");
}

fn fresh_repo(t: &Path, name: &str) -> std::path::PathBuf {
    user_config(t);
    let repo = t.join(name);
    std::fs::create_dir(&repo).unwrap();
    call("init", &json!({"repo": repo.to_str().unwrap()})).unwrap();
    repo
}

#[test]
fn the_butler_store_is_refused_by_every_quiet_action_and_by_history() {
    let _g = USER_CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let t = tempfile::tempdir().unwrap();
    let repo = fresh_repo(t.path(), "store");
    let store = repo.join(".butler");
    let format = store.join("FORMAT");
    for (action, path) in [
        ("save", store.clone()),
        ("lock", store.clone()),
        ("unlock", format.clone()),
        ("save", format.clone()),
    ] {
        let e = quiet_action(action, path.to_str().unwrap()).unwrap_err();
        assert!(e.contains(".butler"), "{action} {}: {e}", path.display());
    }
    let e = start_request(&args(&[
        "alfred.exe",
        "--history",
        format.to_str().unwrap(),
    ]))
    .unwrap_err();
    assert!(e.contains(".butler"), "{e}");
}

#[test]
fn a_drive_letter_in_the_other_case_and_a_junction_both_reach_the_file() {
    let _g = USER_CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let t = tempfile::tempdir().unwrap();
    let repo = fresh_repo(t.path(), "linked");
    std::fs::write(repo.join("a.txt"), "a\n").unwrap();
    quiet_action("save", repo.join("a.txt").to_str().unwrap()).unwrap();

    // Same file, drive letter in the other case (Explorer may show either).
    std::fs::write(repo.join("b.txt"), "b\n").unwrap();
    let plain_path = repo.join("b.txt").to_str().unwrap().to_string();
    let mut chars: Vec<char> = plain_path.chars().collect();
    chars[0] = if chars[0].is_ascii_uppercase() {
        chars[0].to_ascii_lowercase()
    } else {
        chars[0].to_ascii_uppercase()
    };
    let swapped: String = chars.into_iter().collect();
    let msg = quiet_action("save", &swapped).unwrap();
    assert!(msg.contains("1 file"), "{msg}");

    // Same folder through a directory junction (the path Explorer shows may go through one).
    if cfg!(windows) {
        let link = t.path().join("link");
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&repo)
            .output()
            .unwrap();
        assert!(status.status.success(), "mklink failed");
        std::fs::write(repo.join("c.txt"), "c\n").unwrap();
        let via_link = link.join("c.txt");
        let msg = quiet_action("save", via_link.to_str().unwrap()).unwrap();
        assert!(msg.contains("1 file"), "{msg}");
        let hist = call(
            "history",
            &json!({"repo": repo.to_str().unwrap(), "path": "c.txt"}),
        )
        .unwrap();
        assert_eq!(hist.as_array().unwrap().len(), 1);
    }
}

/// The backend says whether the system has the Explorer menu; the page does not guess it from the browser.
#[test]
fn shell_status_says_whether_the_menu_exists() {
    let r = call("shell_status", &json!({})).unwrap();
    assert_eq!(r["supported"], cfg!(windows), "{r}");
    if !cfg!(windows) {
        assert_eq!(r["installed"], false);
        assert!(call("shell_install", &json!({})).is_err());
    }
}
