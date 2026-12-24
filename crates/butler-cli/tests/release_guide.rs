//! SPEC-004 FR-30, AC-25: `scripts/check-guide.ps1` stops for each reason, on a temporary copy of the guide in a throw-away git
//! repository. No build, no signing, no key; `release.ps1` itself is never run. The command check and the Alfred label check are
//! cargo tests (`guide_commands.rs`, `butler-gui/tests/ui.rs`) that `release.ps1` runs. Skipped where pwsh or the script is missing.
use std::{fs, path::Path, process::Command};

const SCRIPT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/check-guide.ps1");

fn git(dir: &Path, date: &str, args: &[&str]) {
    let ok = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .env("GIT_AUTHOR_DATE", date)
        .env("GIT_COMMITTER_DATE", date)
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

/// A repository with a one-page guide, one picture and one UI file; picture committed at 2020, UI at `ui_date`.
fn repo(ui_date: &str) -> Option<tempfile::TempDir> {
    if !Path::new(SCRIPT).exists() {
        return None; // the release scripts are not in the public repository
    }
    Command::new("pwsh").arg("-v").output().ok()?;
    let d = tempfile::tempdir().unwrap();
    for f in ["docs/guide", "docs/img", "crates/butler-gui/ui"] {
        fs::create_dir_all(d.path().join(f)).unwrap();
    }
    fs::write(
        d.path().join("docs/guide/whats-new.md"),
        "Butler 1.2.0 and Alfred 1.3.0\n",
    )
    .unwrap();
    fs::write(
        d.path().join("docs/guide/alfred.md"),
        "![x](../img/a.png)\n",
    )
    .unwrap();
    fs::write(d.path().join("docs/img/a.png"), "x").unwrap();
    git(d.path(), "2020-01-01T00:00:00", &["init", "-q"]);
    git(d.path(), "2020-01-01T00:00:00", &["add", "."]);
    git(
        d.path(),
        "2020-01-01T00:00:00",
        &["commit", "-qm", "pictures"],
    );
    fs::write(d.path().join("crates/butler-gui/ui/app.js"), "x").unwrap();
    git(d.path(), ui_date, &["add", "."]);
    git(d.path(), ui_date, &["commit", "-qm", "ui"]);
    Some(d)
}

/// Runs the script; `None` when it passes, else its error text.
fn run(d: &Path, extra: &[&str]) -> Option<String> {
    let o = Command::new("pwsh")
        .args(["-NoProfile", "-File", SCRIPT, "-Root"])
        .arg(d)
        .args(["-ButlerVer", "1.2.0", "-AlfredVer", "1.3.0"])
        .args(extra)
        .output()
        .unwrap();
    (!o.status.success()).then(|| String::from_utf8_lossy(&o.stderr).into_owned())
}

#[test]
fn whats_new_must_name_the_version_of_each_released_product() {
    let Some(d) = repo("2020-01-01T00:00:00") else {
        return;
    };
    assert_eq!(run(d.path(), &["-DoButler", "-DoAlfred"]), None);
    fs::write(
        d.path().join("docs/guide/whats-new.md"),
        "Butler 1.1.0 Alfred 1.3.0\n",
    )
    .unwrap();
    let e = run(d.path(), &["-DoButler", "-DoAlfred"]).unwrap();
    assert!(e.contains("does not name Butler 1.2.0") && e.contains("Nothing was built or written"));
    assert!(!e.contains("Alfred 1.3.0:"));
    // A release of Alfred alone does not need the Butler entry.
    assert_eq!(run(d.path(), &["-DoAlfred", "-PicturesChecked"]), None);
    fs::write(d.path().join("docs/guide/whats-new.md"), "Butler 1.2.0\n").unwrap();
    let e = run(d.path(), &["-DoAlfred", "-PicturesChecked"]).unwrap();
    assert!(e.contains("does not name Alfred 1.3.0"));
}

#[test]
fn picture_older_than_the_alfred_screens_stops_the_release() {
    let Some(d) = repo("2021-01-01T00:00:00") else {
        return;
    };
    let e = run(d.path(), &["-DoAlfred"]).unwrap();
    assert!(e.contains("docs/img/a.png is older"), "{e}");
    assert_eq!(run(d.path(), &["-DoAlfred", "-PicturesChecked"]), None);
    // A release of Butler alone does not look at the pictures.
    assert_eq!(run(d.path(), &["-DoButler"]), None);
    // A picture committed after the screens passes.
    fs::write(d.path().join("docs/img/a.png"), "y").unwrap();
    git(
        d.path(),
        "2022-01-01T00:00:00",
        &["commit", "-qam", "again"],
    );
    assert_eq!(run(d.path(), &["-DoAlfred"]), None);
}

#[test]
fn uncommitted_change_stops_the_release() {
    let Some(d) = repo("2020-01-01T00:00:00") else {
        return;
    };
    assert_eq!(run(d.path(), &["-DoAlfred"]), None);
    fs::write(d.path().join("crates/butler-gui/ui/app.js"), "changed").unwrap();
    let e = run(d.path(), &["-DoAlfred"]).unwrap();
    assert!(e.contains("not committed"), "{e}");
}
