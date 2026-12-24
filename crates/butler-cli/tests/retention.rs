//! SPEC-004 T-3 tests: retention of old autosaves (FR-10, NFR-2, AC-6) and the stash drop audit order.
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

/// Each test folder gets its own user config, so no test reads another's settings.
fn user_config(dir: &Path) -> std::path::PathBuf {
    let tag: String = dir
        .display()
        .to_string()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let d = std::env::temp_dir()
        .join("butler-retention-tests")
        .join(tag);
    fs::create_dir_all(&d).unwrap();
    d.join("config.toml")
}

fn butler_env(dir: &Path, args: &[&str], env: &[(&str, String)]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_butler"));
    c.env("CI", "1")
        .env("BUTLER_USER_CONFIG", user_config(dir))
        .current_dir(dir);
    for (k, v) in env {
        c.env(k, v);
    }
    c.args(args).output().unwrap()
}
fn butler(dir: &Path, args: &[&str]) -> Output {
    butler_env(dir, args, &[])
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
fn json(dir: &Path, args: &[&str]) -> serde_json::Value {
    let mut full = vec!["--json"];
    full.extend_from_slice(args);
    serde_json::from_str(&ok(dir, &full)).unwrap()
}
fn setup() -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    ok(t.path(), &["init"]);
    ok(t.path(), &["config", "set", "user.name", "T"]);
    t
}

#[test]
fn retention_settings_are_validated() {
    let t = setup();
    let d = t.path();
    for bad in ["0", "3651", "abc", "-5"] {
        let o = butler(d, &["config", "set", "retention.autosave_days", bad]);
        assert!(!o.status.success(), "{bad} should be refused");
    }
    for good in ["1", "15", "90", "3650"] {
        ok(d, &["config", "set", "retention.autosave_days", good]);
    }
    let o = butler(d, &["config", "set", "retention.enabled", "maybe"]);
    assert!(!o.status.success());
    ok(d, &["config", "set", "retention.enabled", "false"]);
}

#[test]
fn gc_dry_run_reports_the_default_retention() {
    let t = setup();
    let d = t.path();
    let g = json(d, &["gc", "--dry-run"]);
    assert_eq!(g["retention"]["days"], 30);
    assert!(g["retention"]["removed"].as_array().unwrap().is_empty());
    let text = ok(d, &["gc", "--dry-run"]);
    assert!(
        text.contains("Retention: no autosave older than 30 days"),
        "{text}"
    );
}

#[test]
fn gc_dry_run_says_why_retention_is_off_or_clinical() {
    let t = setup();
    let d = t.path();
    ok(d, &["config", "set", "retention.enabled", "false"]);
    let g = json(d, &["gc", "--dry-run"]);
    assert!(g["retention"]["note"].as_str().unwrap().contains("off"));
    ok(d, &["config", "set", "retention.enabled", "true"]);
    ok(d, &["config", "set", "profile.name", "clinical"]);
    let text = ok(d, &["gc", "--dry-run"]);
    assert!(text.contains("clinical"), "{text}");
}

/// Stash drop writes its audit entry first: when the audit log cannot be written, the stash stays.
#[test]
fn stash_drop_keeps_the_stash_when_the_audit_entry_fails() {
    let t = setup();
    let d = t.path();
    fs::write(d.join("a.txt"), "one\n").unwrap();
    ok(d, &["commit", "-m", "first"]);
    fs::write(d.join("a.txt"), "work\n").unwrap();
    ok(d, &["stash", "push", "-m", "keep"]);
    ok(d, &["config", "set", "profile.name", "clinical"]);
    let log = d.join(".butler").join("logs").join("audit.log");
    let _ = fs::remove_file(&log);
    // a directory where the log file goes makes every audit write fail
    fs::create_dir_all(&log).unwrap();
    let o = butler(d, &["stash", "drop"]);
    assert!(!o.status.success());
    assert_eq!(
        json(d, &["stash", "list"])["stashes"]
            .as_array()
            .unwrap()
            .len(),
        1,
        "the stash is still there"
    );
}

/// How many autosaves exist now.
#[cfg(feature = "test-hooks")]
fn autosave_count(d: &Path) -> usize {
    json(d, &["autosaves", "--all", "--no-limit"])["autosaves"]
        .as_array()
        .unwrap()
        .len()
}

/// Starts `watch`, edits the folder and waits until the autosave exists (not a fixed time, which is too
/// short on a loaded machine), then stops it.
#[cfg(feature = "test-hooks")]
fn autosave_by_watch(d: &Path, text: &str) {
    let before = autosave_count(d);
    let mut w = Command::new(env!("CARGO_BIN_EXE_butler"))
        .env("CI", "1")
        .env("BUTLER_USER_CONFIG", user_config(d))
        .current_dir(d)
        .args(["watch", "--interval", "1"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(800));
    fs::write(d.join("a.txt"), text).unwrap();
    let start = std::time::Instant::now();
    while autosave_count(d) == before && start.elapsed().as_secs() < 60 {
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    w.kill().unwrap();
    w.wait().unwrap();
    assert!(autosave_count(d) > before, "watch made no autosave in 60 s");
}

/// Needs test-hooks: the clock is moved 40 days on, so both autosaves are old.
#[cfg(feature = "test-hooks")]
#[test]
fn gc_dry_run_lists_the_same_autosaves_that_gc_removes() {
    let t = setup();
    let d = t.path();
    fs::write(d.join("a.txt"), "base\n").unwrap();
    ok(d, &["commit", "-m", "base"]);
    autosave_by_watch(d, "one\n");
    autosave_by_watch(d, "two\n");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let env = [("BUTLER_RETENTION_NOW", (now + 40 * 86_400).to_string())];
    let run = |args: &[&str]| -> Vec<String> {
        let mut full = vec!["--json", "gc"];
        full.extend_from_slice(args);
        let o = butler_env(d, &full, &env);
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
        v["retention"]["removed"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["id"].as_str().unwrap().to_string())
            .collect()
    };
    let listed = run(&["--dry-run"]);
    assert_eq!(listed.len(), 2, "both autosaves are old");
    assert_eq!(run(&[]), listed, "gc removes exactly the listed set");
    assert!(run(&["--dry-run"]).is_empty(), "nothing is left to remove");
    assert_eq!(read(d, "a.txt"), "two\n", "the working folder is untouched");
}

#[cfg(feature = "test-hooks")]
fn read(d: &Path, name: &str) -> String {
    fs::read_to_string(d.join(name)).unwrap()
}
