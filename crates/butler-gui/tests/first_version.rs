//! SPEC-004 FR-12: normal situations that must not show an error to a beginner: the first version, a folder with no
//! versions yet, a renamed file, a file removed in a version, a merge version. Synthetic data only.
use butler_gui::call;
use serde_json::{json, Value};
use std::io::Write;

static USER_CONFIG: std::sync::Mutex<()> = std::sync::Mutex::new(());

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

fn png() -> Vec<u8> {
    let img = image::RgbImage::from_fn(20, 10, |x, y| image::Rgb([x as u8 * 12, y as u8 * 20, 7]));
    let mut v = std::io::Cursor::new(vec![]);
    img.write_to(&mut v, image::ImageFormat::Png).unwrap();
    v.into_inner()
}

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

fn dir(a: &Value) -> std::path::PathBuf {
    a["repo"].as_str().unwrap().into()
}

fn save(a: &Value, msg: &str) -> String {
    call("commit", &json!({"repo": a["repo"], "message": msg})).unwrap();
    call("timeline", &json!({"repo": a["repo"], "limit": 1})).unwrap()[0]["id"]
        .as_str()
        .unwrap()
        .to_string()
}

#[test]
fn the_first_version_shows_every_file_as_new_with_its_content() {
    let (_t, a, _g) = repo();
    std::fs::write(dir(&a).join("report.docx"), docx("Opening paragraph")).unwrap();
    std::fs::write(dir(&a).join("rows.csv"), "id,name\n1,Ann\n").unwrap();
    std::fs::write(dir(&a).join("scan.png"), png()).unwrap();
    std::fs::write(dir(&a).join("blob.dat"), [0u8, 159, 146, 150]).unwrap();
    let first = save(&a, "first");
    let s = call("show", &json!({"repo": a["repo"], "rev": first})).unwrap();
    assert_eq!(
        (s["first"].as_bool(), s["merge"].as_bool()),
        (Some(true), Some(false))
    );
    assert!(s["parent"].is_null());
    for f in ["report.docx", "rows.csv", "scan.png", "blob.dat"] {
        let d = call("diff", &json!({"repo": a["repo"], "rev": first, "path": f})).unwrap();
        assert_eq!(d["files"][0]["status"], "added", "{f}");
        let html = d["html"].as_str().unwrap();
        assert!(!html.contains("No differences"), "{f}: {html}");
        match f {
            "report.docx" => assert!(html.contains("Opening paragraph")),
            "rows.csv" => assert!(html.contains("Ann")),
            "scan.png" => {
                assert!(html.contains("data:image/png;base64,") && html.contains("20x10"))
            }
            _ => assert!(html.contains("4 bytes")),
        }
    }
    // all files at once
    let all = call("diff", &json!({"repo": a["repo"], "rev": first})).unwrap();
    assert_eq!(all["files"].as_array().unwrap().len(), 4);
    // a second version has a parent
    std::fs::write(dir(&a).join("rows.csv"), "id,name\n1,Ann\n2,Bo\n").unwrap();
    let second = save(&a, "second");
    let s = call("show", &json!({"repo": a["repo"], "rev": second})).unwrap();
    assert_eq!(s["first"], false);
    assert_eq!(s["parent"], first);
}

#[test]
fn a_folder_without_versions_can_show_its_new_files() {
    let (_t, a, _g) = repo();
    std::fs::write(dir(&a).join("notes.txt"), "hello there\n").unwrap();
    let d = call("diff", &json!({"repo": a["repo"], "path": "notes.txt"})).unwrap();
    assert!(d["html"].as_str().unwrap().contains("hello there"));
    // and a new file in a folder that has versions shows its content, not only its size
    save(&a, "first");
    std::fs::write(dir(&a).join("later.txt"), "added later\n").unwrap();
    let d = call("diff", &json!({"repo": a["repo"], "path": "later.txt"})).unwrap();
    assert!(d["html"].as_str().unwrap().contains("added later"));
}

#[test]
fn a_renamed_file_is_listed_in_status() {
    let (_t, a, _g) = repo();
    std::fs::write(dir(&a).join("a.txt"), "one\ntwo\nthree\nfour\nfive\n").unwrap();
    save(&a, "first");
    std::fs::rename(dir(&a).join("a.txt"), dir(&a).join("c.txt")).unwrap();
    let st = call("status", &a).unwrap();
    assert_eq!(st["clean"], false);
    assert_eq!(st["renamed"][0]["to"], "c.txt");
    assert_eq!(st["renamed"][0]["from"], "a.txt");
    let d = call("diff", &json!({"repo": a["repo"], "path": "c.txt"})).unwrap();
    assert_eq!(d["files"][0]["status"], "renamed");
}

#[test]
fn a_file_removed_in_a_version_can_be_restored_from_its_parent() {
    let (_t, a, _g) = repo();
    std::fs::write(dir(&a).join("keep.txt"), "k\n").unwrap();
    std::fs::write(dir(&a).join("gone.txt"), "g\n").unwrap();
    let first = save(&a, "first");
    std::fs::remove_file(dir(&a).join("gone.txt")).unwrap();
    let second = save(&a, "removed one");
    let s = call("show", &json!({"repo": a["repo"], "rev": second})).unwrap();
    assert_eq!(s["files"][0]["status"], "deleted");
    assert_eq!(s["parent"], first);
    let d = call(
        "diff",
        &json!({"repo": a["repo"], "rev": second, "path": "gone.txt"}),
    )
    .unwrap();
    assert_eq!(d["files"][0]["status"], "deleted");
    // from the version itself the file is not there; from its parent it is
    assert!(call(
        "restore",
        &json!({"repo": a["repo"], "rev": second, "path": "gone.txt", "mode": "copy"})
    )
    .is_err());
    let r = call(
        "restore",
        &json!({"repo": a["repo"], "rev": first, "path": "gone.txt", "mode": "replace"}),
    )
    .unwrap();
    assert_eq!(r["restored"][0], "gone.txt");
    assert_eq!(
        std::fs::read_to_string(dir(&a).join("gone.txt")).unwrap(),
        "g\n"
    );
}

#[test]
fn a_merge_version_is_marked_and_shows_what_it_brought_in() {
    let (_t, a, _g) = repo();
    let r = |c: &str, extra: Value| {
        let mut x = extra;
        x["repo"] = a["repo"].clone();
        call(c, &x).unwrap()
    };
    std::fs::write(dir(&a).join("base.txt"), "base\n").unwrap();
    save(&a, "base");
    r("branch_create", json!({"name": "side"}));
    r("switch", json!({"name": "side"}));
    std::fs::write(dir(&a).join("side.txt"), "from side\n").unwrap();
    save(&a, "side work");
    r("switch", json!({"name": "main"}));
    std::fs::write(dir(&a).join("main.txt"), "from main\n").unwrap();
    save(&a, "main work");
    r("merge", json!({"branch": "side"}));
    let id = call("timeline", &json!({"repo": a["repo"], "limit": 1})).unwrap()[0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let s = r("show", json!({"rev": id}));
    assert_eq!(s["merge"], true);
    let d = r("diff", json!({"rev": id, "path": "side.txt"}));
    assert!(d["html"].as_str().unwrap().contains("from side"));
}

/// FR-33 (e): the page of a comparison and the state of a file are in the language of the window (`lang` of the request).
#[test]
fn the_comparison_page_is_in_the_language_of_the_window() {
    let (_t, a, _g) = repo();
    std::fs::write(dir(&a).join("t.txt"), "one\n").unwrap();
    save(&a, "first");
    std::fs::write(dir(&a).join("t.txt"), "one\ntwo\n").unwrap();
    let v2 = save(&a, "second");
    let get = |lang: &str| {
        let d = call(
            "diff",
            &json!({"repo": a["repo"], "rev": v2, "path": "t.txt", "lang": lang}),
        )
        .unwrap();
        d["html"].as_str().unwrap().to_string()
    };
    let en = get("en");
    assert!(
        en.contains("<html lang=\"en\"") && en.contains("<th>Where</th>") && en.contains("Changed")
    );
    for (lang, word, state) in [("ta", "எங்கே", "மாற்றப்பட்டது"), ("hi", "कहाँ", "बदली हुई")]
    {
        let h = get(lang);
        assert!(h.contains(&format!("<html lang=\"{lang}\"")), "{lang}");
        assert!(h.contains(word) && h.contains(state), "{lang}");
        assert!(
            !h.contains("<th>Where</th>") && !h.contains("<th>Before</th>"),
            "{lang}"
        );
    }
    // an unknown code falls back to English
    assert!(get("xx").contains("<th>Where</th>"));
}
