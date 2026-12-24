//! SPEC-004 FR-29: relative time in `log`, `show` and the `butler graph` picture, with the clock set by the
//! `BUTLER_TEST_NOW` variable, which only a test-hooks build reads. Synthetic data only.
#![cfg(feature = "test-hooks")]
use std::fs;
use std::path::Path;
use std::process::Command;

fn run(dir: &Path, now: Option<i64>, args: &[&str]) -> String {
    let mut c = Command::new(env!("CARGO_BIN_EXE_butler"));
    c.env("CI", "1")
        .env(
            "BUTLER_USER_CONFIG",
            std::env::temp_dir().join("butler-test-no-user-config.toml"),
        )
        .current_dir(dir);
    if let Some(n) = now {
        c.env("BUTLER_TEST_NOW", n.to_string());
    }
    let o = c.args(args).output().unwrap();
    assert!(
        o.status.success(),
        "butler {args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8(o.stdout).unwrap()
}

#[test]
fn relative_time_in_log_show_and_graph_with_a_fixed_clock() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    run(d, None, &["init"]);
    run(d, None, &["config", "set", "user.name", "T"]);
    fs::write(d.join("a.txt"), "one").unwrap();
    run(d, None, &["commit", "-m", "First"]);
    let real = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let later = Some(real + 2 * 3600 + 60);
    assert!(run(d, later, &["log"]).contains("(2 hours ago)"));
    assert!(run(d, later, &["show"]).contains("(2 hours ago)"));
    let day = Some(real + 86_400 + 60);
    assert!(run(d, day, &["log"]).contains("(1 day ago)"));
    // a clock behind the version: no brackets
    assert!(!run(d, Some(real - 3600), &["log"]).contains(" ago)"));
    // the picture: the same bytes twice for the same clock, other bytes for another clock
    let draw = |name: &str, now: Option<i64>| {
        run(
            d,
            now,
            &[
                "graph",
                "--no-open",
                "--out",
                &d.join(name).to_string_lossy(),
            ],
        );
        fs::read(d.join(name)).unwrap()
    };
    let (a, b) = (draw("a.png", later), draw("b.png", later));
    assert_eq!(a, b, "the same clock must give the same picture");
    assert_ne!(
        a,
        draw("c.png", day),
        "the picture does not follow the clock"
    );
}
