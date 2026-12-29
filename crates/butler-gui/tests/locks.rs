//! Project care: locks, through Alfred's own commands, with two synthetic devices.
use butler_gui::call;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

static CONFIG: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn project(base: &Path, name: &str) -> Value {
    std::env::set_var("BUTLER_USER_CONFIG", base.join("user.toml"));
    let repo = base.join(name);
    fs::create_dir(&repo).unwrap();
    fs::write(repo.join("draft.txt"), "draft").unwrap();
    call("init", &json!({"repo": repo})).unwrap();
    for (key, value) in [("user.name", name), ("locks.confirm_wait_secs", "0")] {
        call(
            "config_set",
            &json!({"repo": repo, "key": key, "value": value}),
        )
        .unwrap();
    }
    json!({"repo": repo, "path": "draft.txt", "note": "editing"})
}

fn share(a: &Value, folder: &Path) {
    fs::create_dir_all(folder).unwrap();
    call("remote_add", &json!({"repo": a["repo"], "path": folder})).unwrap();
}

fn pair(base: &Path) -> (Value, Value) {
    let a = project(base, "Asha");
    let b = project(base, "Bala");
    for p in [&a, &b] {
        share(p, &base.join("shared"));
    }
    call("lock", &a).unwrap();
    (a, b)
}

#[test]
fn local_locks_without_a_shared_folder() {
    let _g = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let t = tempfile::tempdir().unwrap();
    let a = project(t.path(), "Asha");
    let empty = call("locks", &a).unwrap();
    assert_eq!(empty["locks"], json!([]));
    assert!(empty["hint"].as_str().unwrap().contains("No shared folder"));
    call("lock", &a).unwrap();
    assert_eq!(call("locks", &a).unwrap()["locks"][0]["mine"], true);
    call("unlock", &a).unwrap();
    assert_eq!(call("locks", &a).unwrap()["locks"], json!([]));
}

#[test]
fn own_lock_has_details_and_releases_on_both_devices() {
    let _g = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let t = tempfile::tempdir().unwrap();
    let (mut a, b) = pair(t.path());
    let list = call("locks", &a).unwrap();
    let row = &list["locks"][0];
    assert_eq!(row["mine"], true);
    assert_eq!(row["path"], "draft.txt");
    assert_eq!(row["owner"]["name"], "Asha");
    assert_eq!(
        row["owner"]["device"],
        call(
            "config_get",
            &json!({"repo": a["repo"], "key": "core.device_id"})
        )
        .unwrap()["value"]
    );
    assert!(row["time"].as_i64().unwrap() > 0);
    assert_eq!(row["note"], "editing");
    a["stamp"] = row["stamp"].clone();
    call("unlock", &a).unwrap();
    for device in [a, b] {
        assert_eq!(call("locks", &device).unwrap()["locks"], json!([]));
    }
}

#[test]
fn another_devices_lock_needs_explicit_force_and_the_shown_record() {
    let _g = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let t = tempfile::tempdir().unwrap();
    let (_a, mut b) = pair(t.path());
    let list = call("locks", &b).unwrap();
    let row = &list["locks"][0];
    assert_eq!(row["mine"], false);
    assert_eq!(row["owner"]["name"], "Asha");
    assert!(call("unlock", &b).is_err());
    b["force"] = json!(true);
    assert!(call("unlock", &b).is_err());
    assert_eq!(call("locks", &b).unwrap(), list);
    b["stamp"] = row["stamp"].clone();
    call("unlock", &b).unwrap();
    assert_eq!(call("locks", &b).unwrap()["locks"], json!([]));
}

#[test]
fn force_refuses_a_lock_that_changed_during_the_question() {
    let _g = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let t = tempfile::tempdir().unwrap();
    let (mut a, mut b) = pair(t.path());
    b["stamp"] = call("locks", &b).unwrap()["locks"][0]["stamp"].clone();
    b["force"] = json!(true);
    call("unlock", &a).unwrap();
    a["note"] = json!("second edit");
    call("lock", &a).unwrap();
    let e = call("unlock", &b).unwrap_err();
    assert!(e.contains("changed"), "{e}");
    assert_eq!(
        call("locks", &b).unwrap()["locks"][0]["note"],
        "second edit"
    );
}

#[test]
fn missing_origin_or_first_folder_is_never_created_by_list_or_release() {
    let _g = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let t = tempfile::tempdir().unwrap();
    for name in ["origin", "first"] {
        let a = project(t.path(), name);
        let shared = t.path().join("drive").join(name);
        share(&a, &shared);
        share(
            &a,
            &t.path().join(if name == "origin" { "aaa" } else { "zzz" }),
        );
        call("lock", &a).unwrap();
        let away = t.path().join(format!("away-{name}"));
        fs::rename(&shared, &away).unwrap();
        let list = call("locks", &a).unwrap();
        assert!(!shared.exists(), "listing made the drive again");
        assert_eq!(list["locks"], json!([]));
        assert!(list["hint"].as_str().unwrap().contains("connect the drive"));
        let e = call("unlock", &a).unwrap_err();
        assert!(e.contains("connect the drive"), "{e}");
        assert!(!shared.exists(), "unlock made the drive again");
        fs::rename(&away, &shared).unwrap();
        assert_eq!(call("locks", &a).unwrap()["locks"][0]["mine"], true);
    }
}
