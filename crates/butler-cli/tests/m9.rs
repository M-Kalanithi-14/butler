//! M9 acceptance tests: watch, autosave, squash, export proxies (SPEC §14 M9 A1-A4).
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::Duration;

fn cmd(dir: &Path, args: &[&str]) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_butler"));
    c.env("CI", "1");
    c.current_dir(dir)
        .env(
            "BUTLER_USER_CONFIG",
            std::env::temp_dir().join("butler-test-no-user-config.toml"),
        )
        .args(args);
    c
}
fn butler(dir: &Path, args: &[&str]) -> Output {
    cmd(dir, args).output().unwrap()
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
fn setup() -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    ok(t.path(), &["init"]);
    ok(t.path(), &["config", "set", "user.name", "T"]);
    t
}
fn autosave_events(d: &Path) -> usize {
    std::fs::read_to_string(d.join(".butler/logs/refs.log"))
        .unwrap_or_default()
        .lines()
        .filter(|l| l.contains("refs/autosave/main"))
        .count()
}
fn sleep(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

#[test]
fn a1_a2_a3_watch_autosave_squash() {
    let t = setup();
    let d = t.path();
    std::fs::write(d.join("f.txt"), "v1\n").unwrap();
    ok(d, &["commit", "-m", "base"]);
    let main_before = ok(d, &["log", "-n", "1"]);
    let mut w = cmd(d, &["watch", "--interval", "1"])
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    sleep(800);
    // A2: an open Office document blocks the save
    std::fs::write(d.join("~$f.docx"), "x").unwrap();
    std::fs::write(d.join("f.txt"), "v2\n").unwrap();
    sleep(3500);
    assert_eq!(autosave_events(d), 0, "no autosave while ~$ file exists");
    std::fs::remove_file(d.join("~$f.docx")).unwrap();
    // A1: after the quiet period exactly one autosave, and main does not move
    sleep(3500);
    assert_eq!(autosave_events(d), 1);
    sleep(2500);
    assert_eq!(
        autosave_events(d),
        1,
        "an unchanged tree must not autosave again"
    );
    std::fs::write(d.join("f.txt"), "v3\n").unwrap();
    sleep(3500);
    w.kill().unwrap();
    let _ = w.wait();
    assert_eq!(autosave_events(d), 2);
    assert_eq!(ok(d, &["log", "-n", "1"]), main_before);
    ok(d, &["fsck", "--full"]);
    // A3: one normal commit with the final state
    ok(d, &["squash-autosave", "--to", "draft-1", "-m", "my draft"]);
    let log = ok(d, &["log"]);
    assert_eq!(log.lines().count(), 2, "{log}");
    assert!(
        log.lines().next().unwrap().contains("my draft") && log.contains("milestone: draft-1"),
        "{log}"
    );
    ok(d, &["restore", "--force", "--rev", "HEAD", "f.txt"]);
    assert_eq!(std::fs::read_to_string(d.join("f.txt")).unwrap(), "v3\n");
    assert!(!d.join(".butler/refs/autosave/main").exists());
    let o = butler(d, &["squash-autosave"]);
    assert_eq!(o.status.code(), Some(1));
}

#[test]
fn a4_proxy_warning_and_require_proxies() {
    let t = setup();
    let d = t.path();
    let w = |n: &str, s: &str| {
        std::fs::create_dir_all(d.join(n).parent().unwrap()).unwrap();
        std::fs::write(d.join(n), s).unwrap();
    };
    w(
        ".butlerattributes",
        "*.homer policy=lock proxy=exports/{stem}*.csv\n",
    );
    w("plant.homer", "v1");
    w("exports/plant_summary.csv", "a\n1\n");
    ok(d, &["commit", "-m", "base"]);
    // source changed, proxy did not: warning, commit still works
    ok(d, &["lock", "plant.homer"]);
    w("plant.homer", "v2");
    let o = butler(d, &["commit", "-m", "edit source"]);
    assert!(o.status.success());
    let err = String::from_utf8_lossy(&o.stderr).into_owned();
    assert!(
        err.contains("plant.homer changed but exports/plant*.csv was not updated"),
        "{err}"
    );
    // require_proxies refuses, --allow-stale-proxy overrides
    ok(d, &["config", "set", "commit.require_proxies", "true"]);
    w("plant.homer", "v3");
    assert_eq!(butler(d, &["commit", "-m", "again"]).status.code(), Some(4));
    ok(d, &["commit", "-m", "again", "--allow-stale-proxy"]);
    // source and proxy change together: fine
    sleep(30);
    w("plant.homer", "v4");
    sleep(30);
    w("exports/plant_summary.csv", "a\n2\n");
    let o = butler(d, &["commit", "-m", "both"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(!String::from_utf8_lossy(&o.stderr).contains("was not updated"));
    // a proxy older than the source counts as stale even when it changed in the same commit
    w("exports/plant_summary.csv", "a\n3\n");
    sleep(30);
    w("plant.homer", "v5");
    assert_eq!(
        butler(d, &["commit", "-m", "old proxy"]).status.code(),
        Some(4)
    );
}

#[test]
fn diff_via_proxy() {
    let t = setup();
    let d = t.path();
    let w = |n: &str, s: &str| {
        std::fs::create_dir_all(d.join(n).parent().unwrap()).unwrap();
        std::fs::write(d.join(n), s).unwrap();
    };
    w(".butlerattributes", "*.homer proxy=exports/{stem}*.csv\n");
    w("plant.homer", "v1");
    w("exports/plant_summary.csv", "a,b\n1,2\n");
    ok(d, &["commit", "-m", "base"]);
    w("plant.homer", "v2");
    w("exports/plant_summary.csv", "a,b\n1,3\n");
    ok(d, &["commit", "-m", "both"]);
    let txt = ok(d, &["diff", "HEAD~1", "HEAD", "--", "plant.homer"]);
    assert!(
        txt.contains("via proxy: exports/plant_summary.csv"),
        "{txt}"
    );
    assert!(!txt.contains("\nmodified exports/"), "{txt}");
    let js = ok(
        d,
        &[
            "diff",
            "HEAD~1",
            "HEAD",
            "--format",
            "json",
            "--",
            "plant.homer",
        ],
    );
    let v: serde_json::Value = serde_json::from_str(js.lines().next().unwrap()).unwrap();
    assert_eq!(v["via_proxy"].as_array().unwrap().len(), 1, "{js}");
    let schema: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/schemas/changeset.schema.json"
        ))
        .unwrap(),
    )
    .unwrap();
    assert!(jsonschema::is_valid(&schema, &v), "{v}");
    let html = ok(
        d,
        &[
            "diff",
            "HEAD~1",
            "HEAD",
            "--format",
            "html",
            "--",
            "plant.homer",
        ],
    );
    assert!(html.contains("Via proxy: exports/plant_summary.csv"));
}

#[test]
fn diff_via_proxy_worktree() {
    let t = setup();
    let d = t.path();
    let w = |n: &str, s: &str| {
        std::fs::create_dir_all(d.join(n).parent().unwrap()).unwrap();
        std::fs::write(d.join(n), s).unwrap();
    };
    w(".butlerattributes", "*.homer proxy=exports/{stem}*.csv\n");
    w("plant.homer", "v1");
    w("exports/plant_summary.csv", "a,b\n1,2\n");
    w("other.csv", "x\n1\n");
    ok(d, &["commit", "-m", "base"]);
    w("plant.homer", "v2");
    w("exports/plant_summary.csv", "a,b\n1,3\n");
    w("other.csv", "x\n2\n");
    let txt = ok(d, &["diff", "--", "plant.homer"]);
    assert!(
        txt.contains("via proxy: exports/plant_summary.csv"),
        "{txt}"
    );
    assert!(!txt.contains("other.csv"), "{txt}");
}
