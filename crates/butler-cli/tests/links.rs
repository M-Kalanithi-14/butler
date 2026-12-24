//! FR-31: where the system does not allow links (Windows without the right), a link stays out of the folder: no
//! content of another version in its place, status clean, the next version keeps the link that is stored, and one
//! warning says so. `BUTLER_NO_LINKS` (test-hooks build) makes link creation fail on any system. The test needs
//! a link to start from, so it is skipped where the test itself cannot make one. Synthetic data only.
#![cfg(feature = "test-hooks")]
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn run(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    let cfg = std::env::temp_dir().join("butler-links-tests");
    fs::create_dir_all(&cfg).unwrap();
    let mut c = Command::new(env!("CARGO_BIN_EXE_butler"));
    c.env("CI", "1")
        .env("BUTLER_USER_CONFIG", cfg.join("config.toml"))
        .current_dir(dir);
    for (k, v) in env {
        c.env(k, v);
    }
    c.args(args).output().unwrap()
}
fn ok(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> String {
    let o = run(dir, args, env);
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
fn mk(d: &Path, name: &str, target: &str) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, d.join(name)).is_ok()
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_file(target, d.join(name)).is_ok()
    }
}

#[test]
fn without_the_right_a_link_is_free_status_is_clean_and_the_version_keeps_it() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    ok(d, &["init"], &[]);
    ok(d, &["config", "set", "user.name", "T"], &[]);
    fs::write(d.join("a.txt"), "a\n").unwrap();
    if !mk(d, "l", "a.txt") {
        eprintln!("SKIPPED: this system does not let the test make a link");
        return;
    }
    ok(d, &["commit", "-m", "with a link"], &[]);
    ok(d, &["switch", "-c", "other"], &[]);
    fs::remove_file(d.join("l")).unwrap();
    fs::write(d.join("l"), "a file now\n").unwrap();
    ok(d, &["commit", "-m", "a file"], &[]);
    let no = [("BUTLER_NO_LINKS", "1")];
    // back to the version with the link, on a system that cannot make it
    let said = ok(d, &["switch", "main"], &no);
    assert!(said.contains("symbolic link"), "one clear warning: {said}");
    assert!(
        fs::symlink_metadata(d.join("l")).is_err(),
        "the file of the other version is not left in its place"
    );
    assert!(
        ok(d, &["status"], &no).contains("Nothing changed"),
        "a link that cannot be made is not a change"
    );
    fs::write(d.join("n.txt"), "n\n").unwrap();
    ok(d, &["commit", "-m", "n"], &no);
    // the version still holds the link: on a system that can make it, it is there again
    ok(d, &["restore", "l"], &[]);
    assert_eq!(
        fs::read_link(d.join("l")).unwrap().to_string_lossy(),
        "a.txt"
    );
}
