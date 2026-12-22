//! M4 acceptance tests through the CLI: zip-aware storage, restore, `touched` (SPEC §14 M4 A1, A4).
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output};

fn butler(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_butler"))
        .env("CI", "1")
        .current_dir(dir)
        .env(
            "BUTLER_USER_CONFIG",
            std::env::temp_dir().join("butler-test-no-user-config.toml"),
        )
        .args(args)
        .output()
        .unwrap()
}
fn ok(dir: &Path, args: &[&str]) -> String {
    let o = butler(dir, args);
    assert!(
        o.status.success(),
        "butler {args:?} failed: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8(o.stdout).unwrap()
}

fn docx(modified: &str) -> Vec<u8> {
    let w = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    let o = zip::write::SimpleFileOptions::default();
    for (n, d) in [
        ("_rels/.rels", r#"<Relationships xmlns="r"><Relationship Id="1" Type="x/officeDocument" Target="word/document.xml"/></Relationships>"#.to_string()),
        ("word/document.xml", format!("<w:document {w}><w:body><w:p><w:r><w:t>Hello</w:t></w:r></w:p></w:body></w:document>")),
        ("docProps/core.xml", format!("<c xmlns:dcterms=\"t\"><dcterms:modified>{modified}</dcterms:modified></c>")),
    ] {
        z.start_file(n, o).unwrap();
        z.write_all(d.as_bytes()).unwrap();
    }
    z.finish().unwrap().into_inner()
}

#[test]
fn docx_round_trip_fsck_and_touched() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    ok(d, &["init"]);
    let first = docx("2026-01-01");
    std::fs::write(d.join("r.docx"), &first).unwrap();
    ok(d, &["commit", "-m", "one"]);
    ok(d, &["fsck", "--full"]);
    // a re-save: only the volatile modified time differs
    std::fs::write(d.join("r.docx"), docx("2026-06-06")).unwrap();
    let out = ok(d, &["diff"]);
    assert!(
        out.contains("touched r.docx (docx)") && out.contains("no meaningful changes"),
        "{out}"
    );
    // restore gives the exact original bytes
    ok(d, &["restore", "--force", "r.docx"]);
    assert_eq!(std::fs::read(d.join("r.docx")).unwrap(), first);
    // docx has policy `lock`: read-only after restore until locked (SPEC §9.3)
    ok(d, &["lock", "r.docx"]);
    // a real edit is a change
    let edited = String::from_utf8_lossy(&docx("2026-01-01"))
        .replace("Hello", "Howdy")
        .into_bytes();
    std::fs::write(d.join("r.docx"), edited).unwrap();
    assert!(ok(d, &["diff"]).contains("modified r.docx") || ok(d, &["diff"]).contains("binary"));
}
