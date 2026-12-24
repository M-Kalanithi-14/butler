//! FR-38, AC-33: a version needs a message; `--amend` names the changed files it takes in. Synthetic data only.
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
    let cfg = std::env::temp_dir().join("butler-message-tests").join(tag);
    fs::create_dir_all(&cfg).unwrap();
    Command::new(env!("CARGO_BIN_EXE_butler"))
        .env("CI", "1")
        .env("BUTLER_USER_CONFIG", cfg.join("config.toml"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}
fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}
fn ok(dir: &Path, args: &[&str]) -> String {
    let o = run(dir, args);
    assert!(o.status.success(), "butler {args:?}: {}", text(&o));
    text(&o)
}
fn project() -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    ok(t.path(), &["init"]);
    ok(t.path(), &["config", "set", "user.name", "T"]);
    fs::write(t.path().join("a.txt"), "one\n").unwrap();
    ok(t.path(), &["commit", "-m", "start"]);
    t
}
fn versions(d: &Path) -> usize {
    ok(d, &["log", "--json"]).matches("\"message\"").count()
}

#[test]
fn an_empty_or_blank_message_is_refused_and_nothing_is_saved() {
    let t = project();
    let d = t.path();
    let wrong = run(d, &["commit"]).status.code(); // no message at all: the exit code of wrong input
    assert_ne!(wrong, Some(0));
    fs::write(d.join("a.txt"), "two\n").unwrap();
    let n = versions(d);
    for m in ["", "   ", "\n", " \t\n "] {
        let o = run(d, &["commit", "-m", m]);
        assert_eq!(o.status.code(), wrong, "{m:?}: {}", text(&o));
        assert!(text(&o).contains("-m \""), "{m:?}: {}", text(&o));
    }
    assert_eq!(versions(d), n);
    assert!(
        ok(d, &["status"]).contains("a.txt"),
        "the change is still there"
    );
    ok(d, &["commit", "-m", "now it has a message"]);
    assert_eq!(versions(d), n + 1);
}

#[test]
fn amend_refuses_an_empty_message_and_amend_without_one_still_works() {
    let t = project();
    let d = t.path();
    let o = run(d, &["commit", "--amend", "-m", ""]);
    assert!(
        !o.status.success() && text(&o).contains("-m \""),
        "{}",
        text(&o)
    );
    let o = run(d, &["commit", "--amend", "-m", "  "]);
    assert!(!o.status.success(), "{}", text(&o));
    assert!(ok(d, &["log"]).contains("start"));
    ok(d, &["commit", "--amend"]);
    ok(d, &["commit", "--amend", "-m", "better"]);
    assert!(ok(d, &["log"]).contains("better"));
}

#[test]
fn amend_names_the_changed_files_it_takes_in() {
    let t = project();
    let d = t.path();
    let quiet = ok(d, &["commit", "--amend", "-m", "again"]);
    assert!(!quiet.contains("went into"), "no changed file: {quiet}");
    assert!(!ok(d, &["commit", "--amend", "-m", "again2", "--json"]).contains("amended_files"));
    fs::write(d.join("a.txt"), "two\n").unwrap();
    fs::write(d.join("b.txt"), "new\n").unwrap();
    let said = ok(d, &["commit", "--amend", "-m", "with files"]);
    assert!(
        said.contains("went into this version: a.txt, b.txt."),
        "{said}"
    );
    for i in 0..12 {
        fs::write(d.join(format!("f{i:02}.txt")), "x\n").unwrap();
    }
    let said = ok(d, &["commit", "--amend", "-m", "many"]);
    assert!(said.contains("and 2 more"), "{said}");
    fs::write(d.join("f00.txt"), "y\n").unwrap();
    let json = ok(d, &["commit", "--amend", "-m", "json", "--json"]);
    assert!(json.contains("\"amended_files\":[\"f00.txt\"]"), "{json}");
}
