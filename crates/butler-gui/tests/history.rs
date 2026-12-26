//! SPEC-004 T-5 backend: search, blame, revert, pick, stash, amend, merge screen calls and retention,
//! through the same `call` the Alfred window uses. Synthetic data only.
use butler_gui::call;
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};

// The process-wide variable is set under this lock; every test takes it.
static USER_CONFIG: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn lock() -> std::sync::MutexGuard<'static, ()> {
    USER_CONFIG.lock().unwrap_or_else(|e| e.into_inner())
}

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

/// Points the user config at an empty file, so the signing and author settings of this machine do not count.
fn isolate(t: &tempfile::TempDir) {
    std::env::set_var("BUTLER_USER_CONFIG", t.path().join("u.toml"));
}

/// The request arguments with the repository folder added.
fn with(a: &Value, mut extra: Value) -> Value {
    extra["repo"] = a["repo"].clone();
    extra
}

/// Commit everything and return the new version's id.
fn commit(a: &Value, msg: &str) -> String {
    call("commit", &with(a, json!({"message": msg}))).unwrap();
    head(a)
}

fn head(a: &Value) -> String {
    call("timeline", &with(a, json!({"limit": 1}))).unwrap()[0]["id"]
        .as_str()
        .unwrap()
        .to_string()
}

fn current(a: &Value) -> String {
    call("open", a).unwrap()["branch"]
        .as_str()
        .unwrap()
        .to_string()
}

fn read(d: &Path, name: &str) -> String {
    std::fs::read_to_string(d.join(name)).unwrap()
}

/// A folder with a.txt, b.txt and budget.csv in one version.
fn fixture(t: &tempfile::TempDir) -> (PathBuf, Value) {
    isolate(t);
    let d = t.path().join("proj");
    std::fs::create_dir(&d).unwrap();
    let a = json!({"repo": d.to_str().unwrap()});
    call("init", &a).unwrap();
    std::fs::write(d.join("a.txt"), "alpha\nbeta\ngamma\n").unwrap();
    std::fs::write(d.join("b.txt"), "one\ntwo\nthree\n").unwrap();
    std::fs::write(d.join("budget.csv"), "item,cost\npaper,10\n").unwrap();
    commit(&a, "base");
    (d, a)
}

/// Two branches that both change a.txt and b.txt; the merge into main is left in conflict.
fn conflict_fixture(t: &tempfile::TempDir) -> (PathBuf, Value) {
    let (d, a) = fixture(t);
    let main = current(&a);
    call("branch_create", &with(&a, json!({"name": "draft"}))).unwrap();
    call("switch", &with(&a, json!({"name": "draft"}))).unwrap();
    std::fs::write(d.join("a.txt"), "alpha\nDRAFT\ngamma\n").unwrap();
    std::fs::write(d.join("b.txt"), "one\nDRAFT2\nthree\n").unwrap();
    commit(&a, "draft work");
    call("switch", &with(&a, json!({"name": main}))).unwrap();
    std::fs::write(d.join("a.txt"), "alpha\nMAIN\ngamma\n").unwrap();
    std::fs::write(d.join("b.txt"), "one\nMAIN2\nthree\n").unwrap();
    commit(&a, "main work");
    let m = call("merge", &with(&a, json!({"branch": "draft"}))).unwrap();
    assert_eq!(m["outcome"], "conflicts");
    (d, a)
}

fn docx_fixture(t: &tempfile::TempDir) -> (PathBuf, Value) {
    isolate(t);
    let d = t.path().join("thesis");
    std::fs::create_dir(&d).unwrap();
    let a = json!({"repo": d.to_str().unwrap()});
    call("init", &a).unwrap();
    std::fs::write(d.join("r.docx"), docx("Hello")).unwrap();
    commit(&a, "v1");
    std::fs::write(d.join("r.docx"), docx("Howdy")).unwrap();
    commit(&a, "v2");
    (d, a)
}

#[test]
fn diff_warns_once_and_runs_the_pdf_program_only_from_user_settings() {
    let _g = lock();
    let t = tempfile::tempdir().unwrap();
    let (d, a) = fixture(&t);
    let pdf = d.join("report.pdf");
    std::fs::write(&pdf, "%PDF-1.4\none").unwrap();
    commit(&a, "first PDF");
    std::fs::write(&pdf, "%PDF-1.4\ntwo").unwrap();

    // Leave a marker beside the temporary program, outside the project.
    let program = if cfg!(windows) {
        let p = t.path().join("reader.cmd");
        std::fs::write(&p, "@echo off\r\necho x>\"%~dp0started\"\r\necho hello\r\n").unwrap();
        p
    } else {
        let p = t.path().join("reader.sh");
        std::fs::write(&p, "#!/bin/sh\necho x > \"${0%/*}/started\"\necho hello\n").unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(&p, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        p
    };
    let marker = t.path().join("started");
    let setting = format!("\n[adapters]\npdftotext = {}\n", json!(program));
    let config = d.join(".butler/config.toml");
    let original = std::fs::read_to_string(&config).unwrap();
    std::fs::write(&config, format!("{original}{setting}")).unwrap();

    let args = with(&a, json!({"path": "report.pdf"}));
    let diff = call("diff", &args).unwrap();
    assert!(!marker.exists(), "diff ran the project's PDF program");
    let warnings = diff["warnings"].as_array().expect("diff warnings");
    let mut ignored = warnings
        .iter()
        .filter_map(Value::as_str)
        .filter(|w| w.contains("adapters.pdftotext"));
    let warning = ignored.next().expect("ignored project PDF setting");
    assert!(warning.contains("config.toml"), "{warning}");
    assert!(
        warning.contains("butler config set --global adapters.pdftotext"),
        "{warning}"
    );
    assert!(ignored.next().is_none(), "duplicate warning: {warnings:?}");

    let status = call("status", &a).unwrap();
    assert_eq!(status["warnings"], json!([warning]));
    let saved = call("commit", &with(&a, json!({"message": "second PDF"}))).unwrap();
    assert_eq!(
        saved["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|w| w.as_str() == Some(warning))
            .count(),
        1
    );
    assert!(
        !marker.exists(),
        "status or commit ran the project's PDF program"
    );

    // The same value in the user file counts; new content makes the comparison read the file again.
    std::fs::write(&config, original).unwrap();
    assert_eq!(call("status", &a).unwrap()["warnings"], json!([]));
    std::fs::write(t.path().join("u.toml"), setting).unwrap();
    std::fs::write(&pdf, "%PDF-1.4\nthree").unwrap();
    call("diff", &args).unwrap();
    assert!(marker.exists(), "diff did not run the user's PDF program");
}

#[test]
fn search_reports_text_added_and_removed_in_a_docx() {
    let _g = lock();
    let t = tempfile::tempdir().unwrap();
    let (_d, a) = docx_fixture(&t);
    let s = call("search", &with(&a, json!({"text": "Hello"}))).unwrap();
    let ops: Vec<&str> = s["hits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h["op"].as_str().unwrap())
        .collect();
    assert!(ops.contains(&"added") && ops.contains(&"removed"), "{s}");
    assert_eq!(s["hits"][0]["path"], "r.docx");
    // regex, path filter and a bad pattern
    let re = call(
        "search",
        &with(
            &a,
            json!({"text": "How.y", "regex": true, "path": "*.docx"}),
        ),
    )
    .unwrap();
    assert_eq!(re["hits"].as_array().unwrap().len(), 1, "{re}");
    let none = call(
        "search",
        &with(&a, json!({"text": "Howdy", "path": "*.csv"})),
    )
    .unwrap();
    assert!(none["hits"].as_array().unwrap().is_empty());
    assert!(call("search", &with(&a, json!({"text": "[", "regex": true}))).is_err());
}

#[test]
fn blame_names_the_version_that_last_changed_each_row() {
    let _g = lock();
    let t = tempfile::tempdir().unwrap();
    let (d, a) = fixture(&t);
    let c1 = head(&a);
    std::fs::write(d.join("budget.csv"), "item,cost\npaper,10\nink,25\n").unwrap();
    let c2 = commit(&a, "add ink");
    let b = call("blame", &with(&a, json!({"path": "budget.csv"}))).unwrap();
    let lines = b["blame"]["lines"].as_array().unwrap();
    let text = |l: &&Value| l["text"].as_str().unwrap_or("").to_string();
    let ink = lines.iter().find(|l| text(l).contains("ink")).unwrap();
    let paper = lines.iter().find(|l| text(l).contains("paper")).unwrap();
    assert_eq!(ink["commit"], c2.as_str());
    assert_eq!(paper["commit"], c1.as_str());
    assert!(call("blame", &with(&a, json!({"path": "nope.txt"}))).is_err());
}

#[test]
fn revert_pick_amend_and_stash() {
    let _g = lock();
    let t = tempfile::tempdir().unwrap();
    let (d, a) = fixture(&t);
    let main = current(&a);
    // revert the newest version: a.txt is back to the base text
    std::fs::write(d.join("a.txt"), "changed\n").unwrap();
    let c2 = commit(&a, "second");
    let r = call("revert", &with(&a, json!({"rev": c2}))).unwrap();
    assert!(r["conflicts"].as_array().unwrap().is_empty(), "{r}");
    assert_eq!(read(&d, "a.txt"), "alpha\nbeta\ngamma\n");
    // pick a version from another branch onto the current one
    call("branch_create", &with(&a, json!({"name": "other"}))).unwrap();
    call("switch", &with(&a, json!({"name": "other"}))).unwrap();
    std::fs::write(d.join("x.txt"), "x\n").unwrap();
    let cx = commit(&a, "add x");
    call("switch", &with(&a, json!({"name": main}))).unwrap();
    assert!(!d.join("x.txt").exists());
    call("pick", &with(&a, json!({"rev": cx}))).unwrap();
    assert_eq!(read(&d, "x.txt"), "x\n");
    // amend the latest message; a tagged version is refused
    call("amend", &with(&a, json!({"message": "better message"}))).unwrap();
    assert_eq!(
        call("timeline", &with(&a, json!({"limit": 1}))).unwrap()[0]["message"],
        "better message"
    );
    // a tagged version is kept as it is (a review would need a signing key)
    butler_core::Repo::open(&d)
        .unwrap()
        .tag("keep", Some(&head(&a)), None)
        .unwrap();
    assert!(call("amend", &with(&a, json!({"message": "again"}))).is_err());
    // stash: push puts the changes aside, pop brings them back, drop deletes one
    std::fs::write(d.join("a.txt"), "wip\n").unwrap();
    call("stash_push", &with(&a, json!({"message": "wip"}))).unwrap();
    assert_eq!(read(&d, "a.txt"), "alpha\nbeta\ngamma\n");
    let list = call("stash_list", &a).unwrap();
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["message"], "wip");
    call("stash_pop", &with(&a, json!({"n": 0}))).unwrap();
    assert_eq!(read(&d, "a.txt"), "wip\n");
    assert!(call("stash_list", &a)
        .unwrap()
        .as_array()
        .unwrap()
        .is_empty());
    call("stash_push", &with(&a, json!({"message": "again"}))).unwrap();
    let dropped = call("stash_drop", &with(&a, json!({"n": 0}))).unwrap();
    assert_eq!(dropped["dropped"].as_str().unwrap().len(), 64);
    assert!(call("stash_list", &a)
        .unwrap()
        .as_array()
        .unwrap()
        .is_empty());
    assert!(call("stash_drop", &with(&a, json!({"n": 0}))).is_err());
}

#[test]
fn merge_conflict_resolved_per_file_and_finished() {
    let _g = lock();
    let t = tempfile::tempdir().unwrap();
    let (d, a) = conflict_fixture(&t);
    let st = call("status", &a).unwrap();
    assert_eq!(st["conflicted"].as_array().unwrap().len(), 2);
    // the conflict view: each side against the common base
    let sides = call("merge_sides", &with(&a, json!({"path": "a.txt"}))).unwrap();
    assert!(sides["mine"].as_str().unwrap().contains("MAIN"));
    assert!(sides["theirs"].as_str().unwrap().contains("DRAFT"));
    // a file with markers cannot be marked resolved as it is
    let refused = call(
        "resolve",
        &with(&a, json!({"path": "a.txt", "mode": "mark_resolved"})),
    );
    assert!(refused.unwrap_err().contains("conflict markers"));
    // one file keeps mine, the other keeps theirs
    let r = call(
        "resolve",
        &with(&a, json!({"path": "a.txt", "mode": "keep_mine"})),
    )
    .unwrap();
    assert_eq!(r["remaining"], 1);
    call(
        "resolve",
        &with(&a, json!({"path": "b.txt", "mode": "keep_theirs"})),
    )
    .unwrap();
    assert_eq!(read(&d, "a.txt"), "alpha\nMAIN\ngamma\n");
    assert_eq!(read(&d, "b.txt"), "one\nDRAFT2\nthree\n");
    assert!(call("status", &a).unwrap()["conflicted"]
        .as_array()
        .unwrap()
        .is_empty());
    // Finishing a merge uses commit; its result must carry the warning too.
    let config = d.join(".butler/config.toml");
    let original = std::fs::read_to_string(&config).unwrap();
    std::fs::write(
        &config,
        format!("{original}\n[adapters]\npdftotext = 'ignored'\n"),
    )
    .unwrap();
    let result = call("commit", &with(&a, json!({"message": "merge draft"}))).unwrap();
    assert_eq!(
        result["warnings"]
            .to_string()
            .matches("--global adapters.pdftotext")
            .count(),
        1
    );
    assert_eq!(
        call("timeline", &with(&a, json!({"limit": 1}))).unwrap()[0]["message"],
        "merge draft"
    );
    assert!(call(
        "resolve",
        &with(&a, json!({"path": "a.txt", "mode": "keep_mine"}))
    )
    .is_err());
    assert!(call(
        "resolve",
        &with(&a, json!({"path": "a.txt", "mode": "nope"}))
    )
    .unwrap_err()
    .contains("unknown mode"));
}

#[test]
fn merge_preview_lists_changed_files_and_abort_restores() {
    let _g = lock();
    let t = tempfile::tempdir().unwrap();
    let (d, a) = fixture(&t);
    let main = current(&a);
    call("branch_create", &with(&a, json!({"name": "draft"}))).unwrap();
    call("switch", &with(&a, json!({"name": "draft"}))).unwrap();
    std::fs::write(d.join("b.txt"), "one\nDRAFT\nthree\n").unwrap();
    commit(&a, "draft work");
    call("switch", &with(&a, json!({"name": main}))).unwrap();
    let config = d.join(".butler/config.toml");
    let original = std::fs::read_to_string(&config).unwrap();
    std::fs::write(
        &config,
        format!("{original}\n[adapters]\npdftotext = 'ignored'\n"),
    )
    .unwrap();
    let warned_once = |notes: &Value| {
        assert_eq!(
            notes
                .to_string()
                .matches("--global adapters.pdftotext")
                .count(),
            1,
            "{notes}"
        );
    };
    let prev = call("merge_preview", &with(&a, json!({"branch": "draft"}))).unwrap();
    warned_once(&prev["warnings"]);
    let paths: Vec<&str> = prev["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths, ["b.txt"]);
    // a conflict that is abandoned: files go back to the current version
    std::fs::write(d.join("a.txt"), "alpha\nMAIN\ngamma\n").unwrap();
    commit(&a, "main work");
    std::fs::write(d.join("b.txt"), "one\nMAIN\nthree\n").unwrap();
    commit(&a, "main b");
    let m = call("merge", &with(&a, json!({"branch": "draft"}))).unwrap();
    assert_eq!(m["outcome"], "conflicts");
    warned_once(&m["notes"]);
    let sides = call("merge_sides", &with(&a, json!({"path": "b.txt"}))).unwrap();
    warned_once(&sides["warnings"]);
    call("merge_abort", &a).unwrap();
    assert!(call("status", &a).unwrap()["conflicted"]
        .as_array()
        .unwrap()
        .is_empty());
    assert_eq!(read(&d, "b.txt"), "one\nMAIN\nthree\n");
    assert!(call("merge_abort", &a).is_err());
}

#[test]
fn retention_settings_are_validated_and_saved() {
    let _g = lock();
    let t = tempfile::tempdir().unwrap();
    let (_d, a) = fixture(&t);
    let g = call("retention_get", &a).unwrap();
    assert_eq!(g["enabled"], true);
    assert_eq!(g["days"], 30);
    assert_eq!(g["clinical"], false);
    // bad values are refused and nothing is saved
    assert!(call("retention_set", &with(&a, json!({"days": 0}))).is_err());
    assert!(call("retention_set", &with(&a, json!({"days": 4000}))).is_err());
    assert_eq!(call("retention_get", &a).unwrap()["days"], 30);
    // 45 is accepted and persists
    call("retention_set", &with(&a, json!({"days": 45}))).unwrap();
    assert_eq!(call("retention_get", &a).unwrap()["days"], 45);
    call("retention_set", &with(&a, json!({"enabled": false}))).unwrap();
    assert_eq!(call("retention_get", &a).unwrap()["enabled"], false);
    // the preview lists the same set as a run would remove: none here
    let dry = call("gc_dry_run", &a).unwrap();
    assert!(dry["retention"]["removed"].as_array().unwrap().is_empty());
}

#[test]
fn graph_request_checks_its_arguments_and_matches_the_history() {
    let _g = lock();
    let t = tempfile::tempdir().unwrap();
    let (d, a) = fixture(&t);
    std::fs::write(d.join("a.txt"), "alpha\n").unwrap();
    let second = commit(&a, "second");
    let g = call("graph", &with(&a, json!({"limit": 10}))).unwrap();
    let rows = g["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["id"], second.as_str());
    assert_eq!(rows[0]["head"], true);
    assert_eq!(g["more"], false);
    // no limit means a default page
    assert_eq!(
        call("graph", &a).unwrap()["rows"].as_array().unwrap().len(),
        2
    );
    // a limit below the history length says there is more
    assert_eq!(
        call("graph", &with(&a, json!({"limit": 1}))).unwrap()["more"],
        true
    );
    for bad in [
        json!(0),
        json!(10_001),
        json!(-1),
        json!(1.5),
        json!("5"),
        json!(true),
    ] {
        let e = call("graph", &with(&a, json!({"limit": bad.clone()}))).unwrap_err();
        assert!(
            e.contains("`limit` must be a whole number from 1 to 10000"),
            "{bad}: {e}"
        );
    }
    assert!(call("graph", &with(&a, json!({"limit": 10_000}))).is_ok());
    for bad in [json!("yes"), json!(1), json!([])] {
        let e = call("graph", &with(&a, json!({"all": bad.clone()}))).unwrap_err();
        assert!(e.contains("`all` must be true or false"), "{bad}: {e}");
    }
    assert!(call("graph", &with(&a, json!({"all": true}))).is_ok());
}

#[test]
fn amend_refuses_a_version_that_is_no_longer_the_latest() {
    let _g = lock();
    let t = tempfile::tempdir().unwrap();
    let (d, a) = fixture(&t);
    let first = head(&a);
    std::fs::write(d.join("a.txt"), "changed\n").unwrap();
    let second = commit(&a, "second");
    // the window showed `first` as the latest, then another version arrived
    let e = call("amend", &with(&a, json!({"message": "x", "expect": first}))).unwrap_err();
    assert!(e.contains("no longer the latest"), "{e}");
    let tl = call("timeline", &a).unwrap();
    assert_eq!(tl[0]["id"], second.as_str());
    assert_eq!(tl[0]["message"], "second", "nothing was changed");
    call(
        "amend",
        &with(&a, json!({"message": "renamed", "expect": second})),
    )
    .unwrap();
    assert_eq!(call("timeline", &a).unwrap()[0]["message"], "renamed");
}
