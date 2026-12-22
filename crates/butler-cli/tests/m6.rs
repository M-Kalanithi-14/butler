//! M6 acceptance tests: branches, merge, conflicts, abort, graph (SPEC §14 M6 A1-A5).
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
fn fail(dir: &Path, args: &[&str], code: i32) -> String {
    let o = butler(dir, args);
    assert_eq!(
        o.status.code(),
        Some(code),
        "butler {args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8_lossy(&o.stderr).into_owned()
}
fn w(d: &Path, n: &str, s: impl AsRef<[u8]>) {
    std::fs::write(d.join(n), s).unwrap();
}
fn r(d: &Path, n: &str) -> String {
    String::from_utf8(std::fs::read(d.join(n)).unwrap()).unwrap()
}
fn docx(text: &str) -> Vec<u8> {
    use std::io::Write;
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

fn setup() -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    ok(t.path(), &["init"]);
    ok(t.path(), &["config", "set", "user.name", "T"]);
    t
}

#[test]
fn a1_text_merge_clean_and_conflict() {
    let t = setup();
    let d = t.path();
    w(d, "n.txt", "a\nb\nc\nd\ne\n");
    ok(d, &["commit", "-m", "base"]);
    ok(d, &["switch", "-c", "other"]);
    w(d, "n.txt", "a\nb\nc\nd\nE\n");
    ok(d, &["commit", "-m", "other edit"]);
    ok(d, &["switch", "main"]);
    assert_eq!(r(d, "n.txt"), "a\nb\nc\nd\ne\n");
    w(d, "n.txt", "A\nb\nc\nd\ne\n");
    ok(d, &["commit", "-m", "main edit"]);
    let out = ok(d, &["merge", "other"]);
    assert!(out.contains("Merged other"), "{out}");
    assert_eq!(r(d, "n.txt"), "A\nb\nc\nd\nE\n");

    // overlapping edits: markers and exit code 2
    ok(d, &["switch", "-c", "x"]);
    w(d, "n.txt", "A\nX\nc\nd\nE\n");
    ok(d, &["commit", "-m", "x"]);
    ok(d, &["switch", "main"]);
    w(d, "n.txt", "A\nY\nc\nd\nE\n");
    ok(d, &["commit", "-m", "y"]);
    let e = fail(d, &["merge", "x"], 2);
    assert!(e.contains("n.txt") && e.contains("butler resolve"), "{e}");
    assert!(r(d, "n.txt").contains("<<<<<<< ours"));
    // commit refuses while the conflict stands, and a marker file cannot be resolved
    fail(d, &["commit", "-m", "m"], 2);
    fail(d, &["resolve", "n.txt"], 1);
    assert!(ok(d, &["status"]).contains("U  n.txt"));
    w(d, "n.txt", "A\nXY\nc\nd\nE\n");
    ok(d, &["resolve", "n.txt"]);
    ok(d, &["commit", "-m", "merged x"]);
    assert!(!d.join(".butler/MERGE_STATE.json").exists());
    let g = ok(d, &["log", "--graph", "--all"]);
    assert!(g.contains("merged x") && g.contains("|"), "{g}");
}

#[test]
fn a2_notebook_cells_merge() {
    let t = setup();
    let d = t.path();
    let nb = |a: &str, b: &str| {
        format!(
            r#"{{"cells":[{{"cell_type":"code","execution_count":null,"id":"c1","metadata":{{}},"outputs":[],"source":"{a}"}},{{"cell_type":"code","execution_count":null,"id":"c2","metadata":{{}},"outputs":[],"source":"{b}"}}],"metadata":{{}},"nbformat":4,"nbformat_minor":5}}"#
        )
    };
    w(d, "a.ipynb", nb("x=1", "y=1"));
    ok(d, &["commit", "-m", "base"]);
    ok(d, &["switch", "-c", "o"]);
    w(d, "a.ipynb", nb("x=1", "y=2"));
    ok(d, &["commit", "-m", "o"]);
    ok(d, &["switch", "main"]);
    w(d, "a.ipynb", nb("x=9", "y=1"));
    ok(d, &["commit", "-m", "m"]);
    ok(d, &["merge", "o"]);
    let s = r(d, "a.ipynb");
    assert!(s.contains("x=9") && s.contains("y=2"), "{s}");
}

#[test]
fn a3_a4_binary_conflict_resolve_and_abort() {
    let t = setup();
    let d = t.path();
    w(d, "r.docx", docx("base"));
    w(d, "keep.txt", "k\n");
    ok(d, &["commit", "-m", "base"]);
    ok(d, &["switch", "-c", "o"]);
    w(d, "r.docx", docx("theirs"));
    ok(d, &["commit", "-m", "o"]);
    ok(d, &["switch", "main"]);
    // docx is lock-policy: read-only after the switch until locked
    ok(d, &["lock", "r.docx"]);
    w(d, "r.docx", docx("ours"));
    ok(d, &["commit", "-m", "m"]);
    let before = std::fs::read(d.join("r.docx")).unwrap();
    let e = fail(d, &["merge", "o"], 2);
    assert!(
        e.contains("r.theirs.docx") && e.contains("combine by hand"),
        "{e}"
    );
    assert_eq!(std::fs::read(d.join("r.docx")).unwrap(), before);
    assert_eq!(
        std::fs::read(d.join("r.theirs.docx")).unwrap(),
        docx("theirs")
    );
    assert_eq!(std::fs::read(d.join("r.base.docx")).unwrap(), docx("base"));
    // A4: abort restores the tree exactly
    ok(d, &["merge", "--abort"]);
    assert_eq!(std::fs::read(d.join("r.docx")).unwrap(), before);
    assert!(!d.join("r.theirs.docx").exists() && !d.join("r.base.docx").exists());
    assert!(ok(d, &["status"]).contains("Nothing changed"));
    // A3: merge again, combine by hand, resolve, commit
    fail(d, &["merge", "o"], 2);
    w(d, "r.docx", docx("combined"));
    ok(d, &["resolve", "r.docx"]);
    assert!(!d.join("r.theirs.docx").exists());
    ok(d, &["commit", "-m", "merged"]);
    let l = ok(d, &["--json", "log", "-n", "1"]);
    assert!(l.contains("merged"), "{l}");
    ok(d, &["fsck", "--full"]);
}

#[test]
fn fast_forward_branches_tags_milestones() {
    let t = setup();
    let d = t.path();
    w(d, "a.txt", "1\n");
    ok(d, &["commit", "-m", "one"]);
    ok(d, &["switch", "-c", "feat"]);
    w(d, "a.txt", "2\n");
    w(d, "new.txt", "n\n");
    ok(d, &["commit", "-m", "two"]);
    // uncommitted changes block a switch
    w(d, "a.txt", "3\n");
    fail(d, &["switch", "main"], 1);
    ok(d, &["restore", "--force", "a.txt"]);
    ok(d, &["switch", "main"]);
    assert!(!d.join("new.txt").exists());
    assert!(ok(d, &["merge", "feat"]).contains("Fast-forwarded"));
    assert_eq!(r(d, "a.txt"), "2\n");
    assert!(ok(d, &["merge", "feat"]).contains("up to date"));
    ok(d, &["milestone", "v1", "-m", "submitted"]);
    ok(d, &["tag", "plain"]);
    assert!(ok(d, &["log"]).contains("milestone: v1"));
    assert!(ok(d, &["milestone"]).contains("v1"));
    ok(d, &["restore", "--rev", "v1", "a.txt", "--force"]);
    ok(d, &["branch", "rename", "feat", "feature"]);
    assert!(ok(d, &["branch"]).contains("feature"));
    ok(d, &["branch", "delete", "feature"]);
    fail(d, &["branch", "create", "bad name"], 1);
    fail(d, &["branch", "delete", "main"], 1);
    ok(d, &["fsck", "--full"]);
}
