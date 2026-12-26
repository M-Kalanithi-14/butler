//! SPEC-004 T-9 backend (FR-19): the autosave switch, the engine thread and the Autosaves requests, through the same
//! `call` the Alfred window uses. Synthetic data only.
use butler_core::Repo;
use butler_gui::call;
use butler_gui::engine::Autosaver;
use serde_json::{json, Value};
use std::path::Path;
use std::time::{Duration, Instant};

static USER_CONFIG: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn lock() -> std::sync::MutexGuard<'static, ()> {
    USER_CONFIG.lock().unwrap_or_else(|e| e.into_inner())
}

/// A folder with one saved version and a note file; the user config is an empty file of its own.
fn folder() -> (tempfile::TempDir, Value) {
    let t = tempfile::tempdir().unwrap();
    std::env::set_var("BUTLER_USER_CONFIG", t.path().join("u.toml"));
    let d = t.path().join("proj");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("a.txt"), "one\n").unwrap();
    let a = json!({"repo": d.display().to_string()});
    call("init", &a).unwrap();
    call("commit", &json!({"repo": a["repo"], "message": "first"})).unwrap();
    (t, a)
}

fn with(a: &Value, mut extra: Value) -> Value {
    extra["repo"] = a["repo"].clone();
    extra
}

fn path(a: &Value) -> &Path {
    Path::new(a["repo"].as_str().unwrap())
}

/// One more autosave of the folder, as the engine makes it.
fn autosave_with(a: &Value, text: &str) {
    std::fs::write(path(a).join("a.txt"), text).unwrap();
    Repo::open(path(a)).unwrap().autosave().unwrap().unwrap();
}

fn wait(what: &str, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(30);
    while Instant::now() < end {
        if f() {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    panic!("timed out waiting for {what}");
}

#[test]
fn the_switch_is_off_by_default_and_is_kept_in_the_folders_config() {
    let _l = lock();
    let (_t, a) = folder();
    let g = call("autosave_get", &a).unwrap();
    assert_eq!(
        (g["enabled"].clone(), g["clinical"].clone()),
        (json!(false), json!(false))
    );
    assert_eq!(g["count"], 0);
    call("autosave_set", &with(&a, json!({"enabled": true}))).unwrap();
    assert_eq!(
        call("config_get", &with(&a, json!({"key": "core.autosave"}))).unwrap()["value"],
        "true"
    );
    assert_eq!(call("autosave_get", &a).unwrap()["enabled"], true);
    call("autosave_set", &with(&a, json!({"enabled": false}))).unwrap();
    assert_eq!(call("autosave_get", &a).unwrap()["enabled"], false);
    assert!(
        call("autosave_set", &with(&a, json!({}))).is_err(),
        "enabled is required"
    );
    call("autosave_sync", &a).unwrap(); // stops anything this test left running
}

#[test]
fn the_list_comes_in_pages_of_50_and_every_action_works() {
    let _l = lock();
    let (_t, a) = folder();
    for i in 0..120 {
        autosave_with(&a, &format!("draft {i}\n"));
    }
    let p1 = call("autosaves", &with(&a, json!({}))).unwrap();
    assert_eq!(p1["items"].as_array().unwrap().len(), 50);
    assert_eq!(p1["more"], true);
    let p3 = call("autosaves", &with(&a, json!({"skip": 100}))).unwrap();
    assert_eq!(
        (p3["items"].as_array().unwrap().len(), p3["more"].clone()),
        (20, json!(false))
    );
    let st = call("autosave_get", &a).unwrap();
    assert_eq!(st["count"], 120);
    assert!(st["oldest"].as_i64().unwrap() <= p1["items"][0]["time"].as_i64().unwrap());
    let newest = p1["items"][0]["id"].as_str().unwrap().to_string();
    let second = p1["items"][1]["id"].as_str().unwrap().to_string();

    // see the changes: the same themed page as a version's changes
    let d = call("autosave_diff", &with(&a, json!({"id": second}))).unwrap();
    assert!(d["html"].as_str().unwrap().contains("a.txt"));
    let s = call("autosave_show", &with(&a, json!({"id": second}))).unwrap();
    assert_eq!(s["info"]["modified"], 1);

    // a copy goes into a new folder inside the chosen one, never into the project
    let out = path(&a).parent().unwrap().join("copies");
    let r = call(
        "autosave_restore",
        &with(
            &a,
            json!({"id": second, "mode": "copy", "to": out.display().to_string()}),
        ),
    )
    .unwrap();
    let copy = r["copy_to"].as_str().unwrap();
    assert!(copy.contains("proj autosave "), "{copy}");
    assert_eq!(
        std::fs::read_to_string(Path::new(copy).join("a.txt")).unwrap(),
        "draft 118\n"
    );
    assert!(call(
        "autosave_restore",
        &with(
            &a,
            json!({"id": second, "mode": "copy", "to": path(&a).display().to_string()})
        )
    )
    .is_err());

    // bring back: the present state is kept first as an autosave
    std::fs::write(path(&a).join("a.txt"), "unsaved work\n").unwrap();
    let r = call(
        "autosave_restore",
        &with(&a, json!({"id": second, "mode": "replace"})),
    )
    .unwrap();
    assert!(r["kept_as"].is_string());
    assert_eq!(
        std::fs::read_to_string(path(&a).join("a.txt")).unwrap(),
        "draft 118\n"
    );
    assert_eq!(call("autosave_get", &a).unwrap()["count"], 121);

    // save as a version
    call(
        "autosave_save_version",
        &with(&a, json!({"id": newest, "message": "From autosave"})),
    )
    .unwrap();
    let tl = call("timeline", &with(&a, json!({"limit": 1}))).unwrap();
    assert_eq!(tl[0]["message"], "From autosave");
    assert_eq!(
        std::fs::read_to_string(path(&a).join("a.txt")).unwrap(),
        "draft 119\n"
    );

    // delete: one less, the folder is unchanged
    let before = call("autosave_get", &a).unwrap()["count"].as_u64().unwrap();
    let last = call("autosaves", &with(&a, json!({"limit": 1}))).unwrap()["items"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    call("autosave_drop", &with(&a, json!({"id": last}))).unwrap();
    assert_eq!(
        call("autosave_get", &a).unwrap()["count"].as_u64().unwrap(),
        before - 1
    );
    assert!(call("autosave_drop", &with(&a, json!({"id": "zz"}))).is_err());
}

#[test]
fn the_clinical_profile_refuses_the_switch_but_lists_and_deletes() {
    let _l = lock();
    let (_t, a) = folder();
    autosave_with(&a, "two\n");
    call(
        "config_set",
        &with(&a, json!({"key": "profile.name", "value": "clinical"})),
    )
    .unwrap();
    let e = call("autosave_set", &with(&a, json!({"enabled": true}))).unwrap_err();
    assert!(e.contains("clinical"), "{e}");
    let g = call("autosave_get", &a).unwrap();
    assert_eq!(
        (
            g["clinical"].clone(),
            g["enabled"].clone(),
            g["count"].clone()
        ),
        (json!(true), json!(false), json!(1))
    );
    let id = call("autosaves", &a).unwrap()["items"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(call("autosave_show", &with(&a, json!({"id": id}))).is_err());
    assert!(call(
        "autosave_restore",
        &with(&a, json!({"id": id, "mode": "replace"}))
    )
    .is_err());
    let d = call("autosave_drop", &with(&a, json!({"id": id}))).unwrap();
    assert!(d["note"].as_str().unwrap().contains("stays on disk"), "{d}");
    assert_eq!(call("autosave_get", &a).unwrap()["count"], 0);
}

#[test]
fn the_engine_saves_after_a_pause_and_a_second_one_waits_then_takes_over() {
    let _l = lock();
    let (_t, a) = folder();
    let (first, second) = (Autosaver::new(), Autosaver::new());
    let (quiet, poll) = (Duration::from_secs(1), Duration::from_millis(100));
    first.start(path(&a), quiet, poll);
    wait("the first engine to run", || {
        first.status(path(&a)).state != "starting"
    });
    std::fs::write(path(&a).join("a.txt"), "edited\n").unwrap();
    wait("an autosave", || first.status(path(&a)).saved_at > 0);
    assert_eq!(call("autosave_get", &a).unwrap()["count"], 1);
    assert_eq!(
        first.status(Path::new("elsewhere")).state,
        "off",
        "the status is of one folder"
    );

    // another engine for the same folder is told so, in plain words, and does not save twice
    second.start(path(&a), quiet, poll);
    wait("the second engine to report", || {
        second.status(path(&a)).state == "busy"
    });
    assert!(second.status(path(&a)).detail.contains("Alfred"));
    std::fs::write(path(&a).join("a.txt"), "edited again\n").unwrap();
    wait("a second autosave", || {
        call("autosave_get", &a).unwrap()["count"] == 2
    });
    std::thread::sleep(Duration::from_millis(2500));
    assert_eq!(
        call("autosave_get", &a).unwrap()["count"],
        2,
        "two engines made a double autosave"
    );

    // when the first lets go, the second takes over
    first.stop();
    wait("the second to take over", || {
        second.status(path(&a)).state == "idle"
    });
    std::fs::write(path(&a).join("a.txt"), "third\n").unwrap();
    wait("the third autosave", || {
        call("autosave_get", &a).unwrap()["count"] == 3
    });
    second.stop();
    wait("the engine to stop", || {
        second.status(path(&a)).state == "off"
    });
}

#[test]
fn a_change_of_folder_stops_the_old_engine_and_writes_only_into_the_new_one() {
    let _l = lock();
    let (_t, a) = folder();
    let (_t2, b) = folder();
    let eng = Autosaver::new();
    let (quiet, poll) = (Duration::from_secs(1), Duration::from_millis(100));
    eng.start(path(&a), quiet, poll);
    wait("engine A", || eng.status(path(&a)).state == "idle");
    eng.start(path(&b), quiet, poll);
    assert_eq!(eng.status(path(&a)).state, "off", "A is no longer served");
    wait("engine B", || eng.status(path(&b)).state == "idle");
    std::fs::write(path(&a).join("a.txt"), "edit in A\n").unwrap();
    std::fs::write(path(&b).join("a.txt"), "edit in B\n").unwrap();
    wait("an autosave in B", || {
        call("autosave_get", &b).unwrap()["count"] == 1
    });
    std::thread::sleep(Duration::from_millis(2500));
    assert_eq!(
        call("autosave_get", &a).unwrap()["count"],
        0,
        "the old folder was written to"
    );
    eng.stop();
}

#[test]
fn a_file_open_in_office_is_named_and_saved_later() {
    let _l = lock();
    let (_t, a) = folder();
    let eng = Autosaver::new();
    std::fs::write(path(&a).join("~$a.docx"), "x").unwrap();
    eng.start(path(&a), Duration::from_secs(1), Duration::from_millis(100));
    wait("the engine", || eng.status(path(&a)).state == "idle");
    std::fs::write(path(&a).join("a.txt"), "two\n").unwrap();
    wait("the Office message", || {
        eng.status(path(&a)).state == "office"
    });
    assert!(eng.status(path(&a)).detail.contains("~$a.docx"));
    assert_eq!(call("autosave_get", &a).unwrap()["count"], 0);
    std::fs::remove_file(path(&a).join("~$a.docx")).unwrap();
    wait("the autosave", || {
        call("autosave_get", &a).unwrap()["count"] == 1
    });
    eng.stop();
}

#[test]
fn the_new_texts_use_no_git_words() {
    for (code, ..) in butler_gui::i18n::LANGUAGES {
        for (k, v) in butler_gui::i18n::catalogue(code) {
            if k.starts_with("autosave")
                || k.starts_with("feedback")
                || k.starts_with("tour.autosave")
            {
                let w = v.to_lowercase();
                for bad in ["commit", "head", "ref "] {
                    assert!(
                        !w.split(|c: char| !c.is_alphanumeric())
                            .any(|x| x == bad.trim()),
                        "{code} {k}: {v}"
                    );
                }
            }
        }
    }
}

#[test]
fn the_clinical_profile_set_while_the_engine_runs_ends_it() {
    let _l = lock();
    let (_t, a) = folder();
    let eng = Autosaver::new();
    eng.start(path(&a), Duration::from_secs(1), Duration::from_millis(100));
    wait("the engine", || eng.status(path(&a)).state == "idle");
    call(
        "config_set",
        &with(&a, json!({"key": "profile.name", "value": "clinical"})),
    )
    .unwrap();
    std::fs::write(path(&a).join("a.txt"), "edited\n").unwrap();
    wait("the engine to end", || eng.status(path(&a)).state == "off");
    assert_eq!(call("autosave_get", &a).unwrap()["count"], 0);
}

#[test]
fn folders_from_the_window_must_be_full_paths_and_ids_may_be_any_text() {
    let _l = lock();
    let (_t, a) = folder();
    autosave_with(&a, "two\n");
    for bad in ["C:", "..\\x", "x", "\\x"] {
        let e = call("open", &json!({"repo": bad})).unwrap_err();
        assert!(e.contains("full path"), "{bad}: {e}");
        assert!(call("init", &json!({"repo": bad})).is_err(), "{bad}");
        let e = call(
            "autosave_restore",
            &with(&a, json!({"id": "abcd", "mode": "copy", "to": bad})),
        )
        .unwrap_err();
        assert!(e.contains("full path"), "{bad}: {e}");
    }
    // an id of multibyte characters is an error, not a panic
    let id = "ééééééééééééééé";
    assert!(call("autosave_restore", &with(&a, json!({"id": id, "mode": "copy", "to": path(&a).parent().unwrap().display().to_string()}))).is_err());
    assert!(call("autosave_show", &with(&a, json!({"id": id}))).is_err());
}

#[test]
fn bring_back_counts_are_against_the_folder_as_it_is_now_and_the_preview_uses_words() {
    let _l = lock();
    let (_t, a) = folder();
    std::fs::write(path(&a).join("b.txt"), "b\n").unwrap();
    autosave_with(&a, "two\n"); // the autosave holds a.txt = two, b.txt
    let id = call("autosaves", &a).unwrap()["items"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    std::fs::write(path(&a).join("a.txt"), "changed after\n").unwrap(); // replaced
    std::fs::remove_file(path(&a).join("b.txt")).unwrap(); // put back
    std::fs::write(path(&a).join("c.txt"), "c\n").unwrap(); // removed
    let config = path(&a).join(".butler/config.toml");
    let original = std::fs::read_to_string(&config).unwrap();
    std::fs::write(
        &config,
        format!("{original}\n[adapters]\npdftotext = 'ignored'\n"),
    )
    .unwrap();
    let c = call("autosave_preview", &with(&a, json!({"id": id}))).unwrap();
    assert_eq!(
        c["warnings"]
            .to_string()
            .matches("--global adapters.pdftotext")
            .count(),
        1
    );
    assert_eq!(
        (
            c["replaced"].clone(),
            c["put_back"].clone(),
            c["removed"].clone()
        ),
        (json!(1), json!(1), json!(1)),
        "{c}"
    );
    let d = call("autosave_diff", &with(&a, json!({"id": id}))).unwrap();
    let h = d["html"].as_str().unwrap();
    assert!(
        !h.contains("Butler diff</h1>") && !h.contains("+0 -0") && !h.contains("&gt;0"),
        "{h}"
    );
    assert!(h.contains("added") || h.contains("changed"), "{h}");
}

/// A journal as the core writes it: head, one line per operation, the end line.
fn journal(a: &Value, kind: &str, name: &str, ops: &[&str]) {
    let tmp = path(a).join(".butler").join("tmp");
    // the kept state as it is now (HEAD and the one branch), so that putting it back changes nothing
    let meta = tmp.join("keep-1-1").join("meta");
    std::fs::create_dir_all(&meta).unwrap();
    let root = path(a).join(".butler");
    std::fs::copy(root.join("HEAD"), meta.join("HEAD")).unwrap();
    let tip = std::fs::read_to_string(root.join("refs/branches/main")).unwrap();
    std::fs::write(
        meta.join("refs.json"),
        format!("{{\"refs/branches/main\":\"{}\"}}", tip.trim()),
    )
    .unwrap();
    let mut t = format!(
        "{{\"what\":\"The {kind} of '{name}'\",\"kind\":\"{kind}\",\"name\":\"{name}\",\"keep\":\"keep-1-1\",\"id\":\"x\",\"ops\":{}}}\n",
        ops.len()
    );
    for o in ops {
        t.push_str(o);
        t.push('\n');
    }
    t.push_str("{\"end\":true}\n");
    std::fs::write(tmp.join("apply.journal"), t).unwrap();
}

fn commit_error(a: &Value) -> String {
    std::fs::write(path(a).join("a.txt"), "two\n").unwrap();
    call("commit", &with(a, json!({"message": "x"}))).unwrap_err()
}

#[test]
fn a_stopped_change_is_told_by_kind_refusals_point_at_the_button_and_recover_clears_it() {
    let _l = lock();
    let (_t, a) = folder();
    journal(&a, "switch", "b", &[]);
    let u = call("unfinished", &a).unwrap();
    assert_eq!(
        (u["kind"].as_str(), u["name"].as_str(), u["state"].as_str()),
        (Some("switch"), Some("b"), Some("stopped"))
    );
    let e = commit_error(&a);
    assert!(
        e.contains("Put the folder back") && !e.contains("butler recover"),
        "{e}"
    );
    assert_eq!(
        std::fs::read_to_string(path(&a).join("a.txt")).unwrap(),
        "two\n",
        "other work stays"
    );
    let r = call("recover", &a).unwrap();
    assert_eq!(r["done"], true);
    assert_eq!(call("unfinished", &a).unwrap()["state"], Value::Null);
    assert_eq!(call("recover", &a).unwrap()["done"], false);
    call("commit", &with(&a, json!({"message": "x"}))).unwrap();
}

#[test]
fn a_finished_change_with_a_left_over_note_is_told_and_tidied() {
    let _l = lock();
    let (_t, a) = folder();
    journal(&a, "merge", "b", &[]);
    std::fs::write(path(&a).join(".butler/tmp/apply.complete"), "complete\n").unwrap();
    assert_eq!(call("unfinished", &a).unwrap()["state"], "finished");
    assert_eq!(call("recover", &a).unwrap()["done"], true);
    assert_eq!(call("unfinished", &a).unwrap()["state"], Value::Null);
}

#[test]
fn a_damaged_record_names_the_discard_way_and_discard_moves_it_aside() {
    let _l = lock();
    let (_t, a) = folder();
    let tmp = path(&a).join(".butler").join("tmp");
    std::fs::create_dir_all(tmp.join("keep-1-1")).unwrap();
    std::fs::write(tmp.join("apply.journal"), "{\"what\":\"cut").unwrap();
    assert_eq!(call("unfinished", &a).unwrap()["state"], "damaged");
    for e in [commit_error(&a), call("recover", &a).unwrap_err()] {
        assert!(
            e.contains("Set the kept copies aside") && !e.contains("butler recover"),
            "{e}"
        );
    }
    let d = call("discard", &a).unwrap();
    assert_eq!(d["done"], true);
    let to = std::path::PathBuf::from(d["moved_to"].as_str().unwrap());
    assert!(
        to.join("apply.journal").is_file() && to.join("keep-1-1").is_dir(),
        "nothing is deleted"
    );
    assert!(
        !to.starts_with(path(&a)),
        "the folder is beside the project, not in it"
    );
    assert_eq!(
        std::fs::read_to_string(path(&a).join("a.txt")).unwrap(),
        "two\n",
        "no project file changes"
    );
    assert_eq!(call("unfinished", &a).unwrap()["state"], Value::Null);
    assert_eq!(call("discard", &a).unwrap()["done"], false);
    call("commit", &with(&a, json!({"message": "x"}))).unwrap();
    std::fs::remove_dir_all(to).unwrap();
}

#[test]
fn a_record_held_by_another_program_says_try_again() {
    let _l = lock();
    let (_t, a) = folder();
    // a journal that cannot be read as a file (here a folder) is a record that is in use or unreadable now
    let jp = path(&a).join(".butler/tmp/apply.journal");
    std::fs::create_dir_all(&jp).unwrap();
    assert_eq!(call("unfinished", &a).unwrap()["state"], "locked");
    let e = commit_error(&a);
    assert!(
        e.contains("Try again in a moment") && !e.contains("butler recover"),
        "{e}"
    );
    std::fs::remove_dir(&jp).unwrap();
    assert_eq!(call("unfinished", &a).unwrap()["state"], Value::Null);
}

#[test]
fn unsafe_entries_are_listed_and_the_way_out_stays_open() {
    let _l = lock();
    let (_t, a) = folder();
    journal(
        &a,
        "switch",
        "b",
        &["{\"op\":\"replaced\",\"path\":\"../evil.txt\",\"i\":0}"],
    );
    let r = call("recover", &a).unwrap();
    assert_eq!(r["refused"], json!(["../evil.txt"]));
    // the note stays, so the banner stays and offers the other way
    assert_eq!(call("unfinished", &a).unwrap()["state"], "stopped");
    let d = call("discard", &a).unwrap();
    assert_eq!(d["done"], true);
    assert_eq!(call("unfinished", &a).unwrap()["state"], Value::Null);
    std::fs::remove_dir_all(d["moved_to"].as_str().unwrap()).unwrap();
}

#[test]
fn the_diff_of_a_version_uses_plain_words() {
    let _l = lock();
    let (_t, a) = folder();
    std::fs::write(path(&a).join("a.txt"), "one\ntwo\n").unwrap();
    call("commit", &with(&a, json!({"message": "second"}))).unwrap();
    let h = call("diff", &with(&a, json!({"rev": "HEAD"}))).unwrap()["html"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        !h.contains("Butler diff</h1>") && !h.contains("+1 -0") && !h.contains("&gt;0"),
        "{h}"
    );
}
