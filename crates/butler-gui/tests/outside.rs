//! SPEC-004 FR-43 (b), (d), (e): a save goes only to the branch the window shows; the clinical refusals and the
//! "no project" refusal use the window's own words, never a command-line option. Synthetic data only.
use butler_gui::call;
use serde_json::{json, Value};

static USER_CONFIG: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn repo() -> (tempfile::TempDir, Value, std::sync::MutexGuard<'static, ()>) {
    let g = USER_CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let t = tempfile::tempdir().unwrap();
    std::env::set_var("BUTLER_USER_CONFIG", t.path().join("u.toml"));
    let dir = t.path().join("proj");
    std::fs::create_dir(&dir).unwrap();
    let a = json!({"repo": dir.display().to_string()});
    call("init", &a).unwrap();
    call(
        "config_set",
        &json!({"repo": a["repo"], "key": "user.name", "value": "T"}),
    )
    .unwrap();
    (t, a, g)
}

fn put(a: &Value, name: &str, text: &str) {
    std::fs::write(
        std::path::Path::new(a["repo"].as_str().unwrap()).join(name),
        text,
    )
    .unwrap();
}

fn versions(a: &Value) -> usize {
    call("timeline", a).unwrap().as_array().unwrap().len()
}

#[test]
fn a_save_for_another_branch_than_the_one_in_the_window_writes_nothing() {
    let (_t, a, _g) = repo();
    put(&a, "a.txt", "one\n");
    call("commit", &json!({"repo": a["repo"], "message": "first"})).unwrap();
    let shown = call("open", &a).unwrap()["branch"]
        .as_str()
        .unwrap()
        .to_string();
    // the command line (or another window) moves to a new branch
    call(
        "branch_create",
        &json!({"repo": a["repo"], "name": "other"}),
    )
    .unwrap();
    call("switch", &json!({"repo": a["repo"], "name": "other"})).unwrap();
    put(&a, "a.txt", "two\n");
    let n = versions(&a);
    let e = call(
        "commit",
        &json!({"repo": a["repo"], "message": "mine", "branch": shown}),
    )
    .unwrap_err();
    assert!(
        e.contains("\"other\"") && e.contains("Nothing was saved"),
        "{e}"
    );
    assert_eq!(versions(&a), n, "nothing was written");
    // the window shows the new branch now: the second save goes there
    call(
        "commit",
        &json!({"repo": a["repo"], "message": "mine", "branch": "other"}),
    )
    .unwrap();
    assert_eq!(versions(&a), n + 1);
}

#[test]
fn clinical_refusals_name_no_command_line_option() {
    let (_t, a, _g) = repo();
    call(
        "config_set",
        &json!({"repo": a["repo"], "key": "profile.name", "value": "clinical"}),
    )
    .unwrap();
    put(&a, ".butlerattributes", "*.csv phi\n");
    put(&a, "p.csv", "patient_name,date_of_birth\nx,1\n");
    let e = call("commit", &json!({"repo": a["repo"], "message": "m"})).unwrap_err();
    assert!(e.contains("reason") && !e.contains("--"), "{e}");
    assert_eq!(call("unchecked_phi", &a).unwrap()["clinical"], json!(true));
    let e = call(
        "commit",
        &json!({"repo": a["repo"], "message": "m", "reason": "needed for the study"}),
    )
    .unwrap_err();
    assert!(
        e.contains("identifiers") && e.contains("patient_name") && !e.contains("--"),
        "{e}"
    );
}

#[test]
fn a_folder_without_a_project_says_what_to_press() {
    let (t, _a, _g) = repo();
    let plain = t.path().join("plain");
    std::fs::create_dir(&plain).unwrap();
    let e = call("open", &json!({"repo": plain.display().to_string()})).unwrap_err();
    assert!(
        e.contains("Create repository here") && !e.contains("FORMAT"),
        "{e}"
    );
}
