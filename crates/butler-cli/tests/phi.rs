//! FR-20, AC-15: in the clinical profile a commit that changes a file marked `phi` of a type the de-identification
//! check cannot read (anything but DICOM and CSV) warns once, names the files, does not refuse, and is in the audit
//! log. Synthetic data only.
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn run(dir: &Path, args: &[&str]) -> Output {
    let tag: String = dir
        .display()
        .to_string()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let cfg = std::env::temp_dir().join("butler-phi-tests").join(tag);
    fs::create_dir_all(&cfg).unwrap();
    Command::new(env!("CARGO_BIN_EXE_butler"))
        .env("CI", "1")
        .env("BUTLER_USER_CONFIG", cfg.join("config.toml"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}
fn ok(dir: &Path, args: &[&str]) -> String {
    let o = run(dir, args);
    assert!(
        o.status.success(),
        "butler {args:?}: {}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}
fn project(profile: &str) -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    ok(d, &["init"]);
    ok(d, &["config", "set", "user.name", "T"]);
    if profile == "clinical" {
        ok(d, &["config", "set", "profile.name", "clinical"]);
    }
    fs::write(d.join(".butlerattributes"), "*.docx phi\n*.csv phi\n").unwrap();
    t
}
fn save(d: &Path, msg: &str) -> String {
    ok(
        d,
        &["commit", "-m", msg, "--reason", "synthetic test change"],
    )
}

#[test]
fn a_changed_phi_word_file_warns_once_and_is_audited() {
    let t = project("clinical");
    let d = t.path();
    fs::write(d.join("notes.txt"), "plain\n").unwrap();
    save(d, "start");
    fs::write(d.join("visit.docx"), "synthetic word bytes").unwrap();
    fs::write(d.join("other.docx.bak"), "x").unwrap();
    fs::write(d.join("scores.csv"), "visit,score\n1,5\n").unwrap();
    let text = save(d, "add files");
    assert_eq!(
        text.matches("were not checked for personal data").count(),
        1,
        "{text}"
    );
    assert!(
        text.contains("visit.docx") && !text.contains("scores.csv"),
        "{text}"
    );
    assert!(
        text.contains("Word, Excel and PDF files are not read at all")
            && text.contains("column names"),
        "{text}"
    );
    // the audit log has it, and the chain is intact
    let log = fs::read_to_string(d.join(".butler/logs/audit.log")).unwrap();
    assert!(
        log.contains("unchecked_phi") && log.contains("visit.docx"),
        "{log}"
    );
    ok(d, &["audit", "verify"]);
    // a clean phi CSV alone gives no warning; a deleted phi file and a non-phi file give none
    fs::write(d.join("scores.csv"), "visit,score\n1,6\n").unwrap();
    fs::remove_file(d.join("visit.docx")).unwrap();
    fs::write(d.join("memo.doc"), "not marked").unwrap();
    let text = save(d, "csv only");
    assert!(!text.contains("were not checked"), "{text}");
}

#[test]
fn json_has_every_file_and_the_text_is_shortened() {
    let t = project("clinical");
    let d = t.path();
    for i in 0..12 {
        fs::write(d.join(format!("f{i:02}.docx")), format!("synthetic {i}")).unwrap();
    }
    let o = run(
        d,
        &[
            "--json",
            "commit",
            "-m",
            "twelve",
            "--reason",
            "synthetic test change",
        ],
    );
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let j: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(j["unchecked_phi"].as_array().unwrap().len(), 12, "{j}");
    let w = j["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|w| w.as_str())
        .find(|w| w.contains("were not checked"))
        .unwrap()
        .to_string();
    assert!(
        w.contains("and 2 more") && w.contains("f09.docx") && !w.contains("f10.docx"),
        "{w}"
    );
    let log = fs::read_to_string(d.join(".butler/logs/audit.log")).unwrap();
    assert!(log.contains("f11.docx"), "the audit log lists every file");
}

#[test]
fn other_profiles_and_unmarked_files_give_no_warning() {
    let t = project("default");
    let d = t.path();
    fs::write(d.join("visit.docx"), "synthetic").unwrap();
    let text = ok(d, &["commit", "-m", "default profile"]);
    assert!(!text.contains("were not checked"), "{text}");
    let c = project("clinical");
    let d = c.path();
    fs::write(d.join("plain.docx.txt"), "synthetic").unwrap();
    fs::write(d.join("memo.pdf"), "synthetic").unwrap();
    let text = save(d, "unmarked");
    assert!(!text.contains("were not checked"), "{text}");
}

#[test]
fn profile_show_and_commit_help_say_what_is_checked() {
    let t = project("clinical");
    let p = ok(t.path(), &["profile", "show"]);
    assert!(p.contains("Word, Excel, PDF") && p.contains("DICOM"), "{p}");
    let h = ok(t.path(), &["commit", "--help"]);
    assert!(h.contains("Word, Excel and PDF"), "{h}");
}

#[test]
fn a_csv_that_is_not_text_is_not_counted_as_read() {
    let t = project("clinical");
    let d = t.path();
    fs::write(d.join("real.csv"), "visit,score\n1,5\n").unwrap();
    fs::write(d.join("fake.csv"), b"PK\x03\x04 a zip under a csv name").unwrap();
    let text = save(d, "csvs");
    assert!(
        text.contains("fake.csv") && !text.contains("real.csv"),
        "{text}"
    );
}

#[test]
fn a_rename_warns_only_when_the_content_changed() {
    let t = project("clinical");
    let d = t.path();
    fs::write(d.join("a.docx"), "synthetic one").unwrap();
    save(d, "start");
    fs::rename(d.join("a.docx"), d.join("b.docx")).unwrap();
    let text = save(d, "renamed only");
    assert!(!text.contains("were not checked"), "{text}");
    fs::rename(d.join("b.docx"), d.join("c.docx")).unwrap();
    fs::write(d.join("c.docx"), "synthetic two").unwrap();
    let text = save(d, "renamed and changed");
    assert!(text.contains("c.docx"), "{text}");
}

#[test]
fn a_merge_that_brings_in_a_phi_file_warns_and_is_audited() {
    let t = project("clinical");
    let d = t.path();
    fs::write(d.join("notes.txt"), "plain\n").unwrap();
    save(d, "start");
    ok(d, &["switch", "-c", "side"]);
    fs::write(d.join("side.docx"), "synthetic side").unwrap();
    save(d, "side file");
    ok(d, &["switch", "main"]);
    fs::write(d.join("main.txt"), "main work\n").unwrap();
    save(d, "main work");
    let before = fs::read_to_string(d.join(".butler/logs/audit.log")).unwrap();
    let o = run(d, &["merge", "side", "-m", "bring in side"]);
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(o.status.success(), "{said}");
    let after = fs::read_to_string(d.join(".butler/logs/audit.log")).unwrap();
    assert!(
        after.matches("unchecked_phi").count() == before.matches("unchecked_phi").count() + 1,
        "{after}"
    );
    assert!(said.contains("side.docx"), "{said}");
}

#[test]
fn help_has_the_feedback_line_with_the_same_address_as_alfred() {
    let t = tempfile::tempdir().unwrap();
    let h = ok(t.path(), &["--help"]);
    let app =
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../butler-gui/ui/app.js"))
            .unwrap();
    let url = app
        .lines()
        .find_map(|l| l.strip_prefix("const FEEDBACK_URL = '"))
        .and_then(|l| l.split('\'').next())
        .unwrap();
    assert!(
        h.contains("Ask a question or share feedback") && h.contains(url),
        "{h}"
    );
}
