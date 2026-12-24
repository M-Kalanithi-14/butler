//! M11 A1 (backend part): open a fixture repository, see status, open a docx diff, restore a file copy.
//! The window itself is not driven here; see docs/STATUS.md.
use butler_gui::call;
use serde_json::json;
use std::io::Write;

fn docx(text: &str) -> Vec<u8> {
    let w = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    let o = zip::write::SimpleFileOptions::default();
    for (n, d) in [
        ("_rels/.rels", r#"<Relationships xmlns="r"><Relationship Id="1" Type="x/officeDocument" Target="word/document.xml"/></Relationships>"#.to_string()),
        ("word/document.xml", format!("<w:document {w}><w:body><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:body></w:document>")),
    ] {
        z.start_file(n, o).unwrap();
        z.write_all(d.as_bytes()).unwrap();
    }
    z.finish().unwrap().into_inner()
}

#[test]
fn open_status_diff_restore_copy() {
    let _g = USER_CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let t = tempfile::tempdir().unwrap();
    let d = t.path().join("thesis");
    let a = json!({"repo": d.to_str().unwrap()});
    std::fs::create_dir(&d).unwrap();
    call("init", &a).unwrap();
    std::fs::write(d.join("r.docx"), docx("Hello")).unwrap();
    std::fs::write(d.join("notes.txt"), "a\n").unwrap();
    // status
    let st = call("status", &a).unwrap();
    assert_eq!(st["clean"], false);
    assert_eq!(st["added"].as_array().unwrap().len(), 2);
    // commit, then edit the docx
    call("commit", &json!({"repo": a["repo"], "message": "first"})).unwrap();
    let st = call("status", &a).unwrap();
    assert_eq!(st["clean"], true);
    call("lock", &json!({"repo": a["repo"], "path": "r.docx"})).unwrap();
    std::fs::write(d.join("r.docx"), docx("Howdy")).unwrap();
    let st = call("status", &a).unwrap();
    assert_eq!(st["modified"], json!(["r.docx"]));
    // diff of the working folder: html and structured, with the changed paragraph
    let df = call("diff", &json!({"repo": a["repo"], "path": "r.docx"})).unwrap();
    let html = df["html"].as_str().unwrap();
    assert!(html.contains("Howdy") && html.contains("Hello"), "{html}");
    call("commit", &json!({"repo": a["repo"], "message": "second"})).unwrap();
    // a version against its parent
    let tl = call("timeline", &a).unwrap();
    assert_eq!(tl.as_array().unwrap().len(), 2);
    let newest = tl[0]["id"].as_str().unwrap().to_string();
    let oldest = tl[1]["id"].as_str().unwrap().to_string();
    let df = call(
        "diff",
        &json!({"repo": a["repo"], "rev": newest, "path": "r.docx"}),
    )
    .unwrap();
    assert!(df["html"].as_str().unwrap().contains("Howdy"));
    // the first version has no parent: everything in it is shown as added, with its content
    let first = call("diff", &json!({"repo": a["repo"], "rev": oldest})).unwrap();
    assert!(first["html"].as_str().unwrap().contains("Hello"));
    assert_eq!(first["files"][0]["status"], "added");
    // history of one file
    assert_eq!(
        call("history", &json!({"repo": a["repo"], "path": "r.docx"}))
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        2
    );
    // restore a copy of the old docx beside the repository; the working file stays
    let r = call(
        "restore",
        &json!({"repo": a["repo"], "rev": oldest, "path": "r.docx", "mode": "copy"}),
    )
    .unwrap();
    let to = std::path::PathBuf::from(r["to"].as_str().unwrap());
    assert_eq!(std::fs::read(to.join("r.docx")).unwrap(), docx("Hello"));
    assert_eq!(std::fs::read(d.join("r.docx")).unwrap(), docx("Howdy"));
    // replace puts the old bytes back in the working folder
    call(
        "restore",
        &json!({"repo": a["repo"], "rev": oldest, "path": "r.docx", "mode": "replace"}),
    )
    .unwrap();
    assert_eq!(std::fs::read(d.join("r.docx")).unwrap(), docx("Hello"));
    // errors are plain text with a next step
    assert!(call("open", &json!({"repo": t.path().to_str().unwrap()})).is_err());
    assert!(call("nope", &a).unwrap_err().contains("unknown request"));
}

#[test]
fn branches_switch_merge_config_version() {
    let _g = USER_CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let t = tempfile::tempdir().unwrap();
    let d = t.path().join("proj");
    std::fs::create_dir(&d).unwrap();
    let a = json!({"repo": d.to_str().unwrap()});
    call("init", &a).unwrap();
    let r = &a["repo"];
    assert_eq!(
        call("version", &json!({})).unwrap()["version"],
        env!("CARGO_PKG_VERSION")
    );
    std::fs::write(d.join("n.txt"), "a\n").unwrap();
    call("commit", &json!({"repo": r, "message": "one"})).unwrap();
    call("branch_create", &json!({"repo": r, "name": "draft"})).unwrap();
    let b = call("branches", &a).unwrap();
    assert_eq!(b.as_array().unwrap().len(), 2);
    assert_eq!(
        b.as_array()
            .unwrap()
            .iter()
            .filter(|x| x["current"] == true)
            .count(),
        1
    );
    call("switch", &json!({"repo": r, "name": "draft"})).unwrap();
    assert_eq!(call("open", &a).unwrap()["branch"], "draft");
    std::fs::write(d.join("m.txt"), "b\n").unwrap();
    call("commit", &json!({"repo": r, "message": "two"})).unwrap();
    let main = call("branches", &a).unwrap()[0]["name"] == "draft";
    let other = if main { "main" } else { "draft" };
    call("switch", &json!({"repo": r, "name": other})).unwrap();
    let m = call("merge", &json!({"repo": r, "branch": "draft"})).unwrap();
    assert_eq!(m["outcome"], "fast-forward");
    assert!(d.join("m.txt").exists());
    assert!(call("switch", &json!({"repo": r, "name": "nope"})).is_err());
    let w = call(
        "config_set",
        &json!({"repo": r, "key": "user.name", "value": "Ann"}),
    )
    .unwrap();
    assert!(w["warnings"].as_array().unwrap().is_empty());
    assert_eq!(
        call("config_get", &json!({"repo": r, "key": "user.name"})).unwrap()["value"],
        "Ann"
    );
    assert_eq!(
        call("config_get", &json!({"repo": r})).unwrap()["user.name"],
        "Ann"
    );
}

#[test]
fn gui_theme_and_language_saved_in_user_config() {
    let _g = USER_CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let t = tempfile::tempdir().unwrap();
    std::env::set_var("BUTLER_USER_CONFIG", t.path().join("u.toml"));
    let w = call(
        "config_set",
        &json!({"global": true, "key": "gui.theme", "value": "oled"}),
    )
    .unwrap();
    assert!(w["warnings"].as_array().unwrap().is_empty());
    assert_eq!(
        call("config_get", &json!({"key": "gui.theme"})).unwrap()["value"],
        "oled"
    );
    call(
        "config_set",
        &json!({"global": true, "key": "gui.language", "value": "ta"}),
    )
    .unwrap();
    assert_eq!(
        call("config_get", &json!({"key": "gui.language"})).unwrap()["value"],
        "ta"
    );
    // invalid values are refused and the saved value stays
    assert!(call(
        "config_set",
        &json!({"global": true, "key": "gui.theme", "value": "neon"})
    )
    .is_err());
    assert!(call(
        "config_set",
        &json!({"global": true, "key": "gui.language", "value": "fr"})
    )
    .is_err());
    assert_eq!(
        call("config_get", &json!({"key": "gui.theme"})).unwrap()["value"],
        "oled"
    );
}

// The process-wide variable is set under this lock; every test that reads the user config takes it too.
static USER_CONFIG: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn user_config_without_repo() {
    let _g = USER_CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    let t = tempfile::tempdir().unwrap();
    std::env::set_var("BUTLER_USER_CONFIG", t.path().join("u.toml"));
    call("config_set", &json!({"key": "user.name", "value": "Bea"})).unwrap();
    assert_eq!(
        call("config_get", &json!({"key": "user.name"})).unwrap()["value"],
        "Bea"
    );
    assert_eq!(call("config_get", &json!({})).unwrap()["user.name"], "Bea");
}

/// Fault in 1.2.1: the dialog plug-in makes confirm() async, so every use must be awaited (here through ask()).
#[test]
fn ui_never_uses_confirm_without_await() {
    let ui = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
    for e in std::fs::read_dir(ui).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "js") {
            let s = std::fs::read_to_string(&p).unwrap();
            for l in s.lines().filter(|l| !l.trim_start().starts_with("//")) {
                for w in ["confirm(", "alert(", "prompt("] {
                    if let Some(i) = l.find(w) {
                        assert!(
                            l[..i].ends_with("await ") || l[..i].ends_with("await ("),
                            "{p:?}: {l}"
                        );
                    }
                }
            }
        }
    }
}

/// Every request of the window is told as a read or as a write (the window waits for a running write before it closes).
#[test]
fn every_request_is_a_read_or_a_write() {
    use butler_gui::{is_write, READS, WRITES};
    let src = include_str!("../src/lib.rs");
    let body = src.split("fn dispatch(cmd: &str").nth(1).unwrap();
    let mut names = vec![];
    for l in body.lines().filter(|l| l.starts_with("        \"")) {
        if let Some(head) = l.split("=>").next().filter(|_| l.contains("=>")) {
            names.extend(
                head.split('|')
                    .map(|n| n.trim().trim_matches('"').to_string()),
            );
        }
    }
    assert!(names.len() > 50, "{names:?}");
    for n in &names {
        assert!(
            READS.contains(&n.as_str()) || WRITES.contains(&n.as_str()),
            "{n} is neither a read nor a write"
        );
        assert_eq!(is_write(n), WRITES.contains(&n.as_str()), "{n}");
    }
    assert!(!READS.iter().any(|r| WRITES.contains(r)));
}
