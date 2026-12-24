//! `config set --global` works outside a project (the installer tells users to run it first). Synthetic data only.
use std::path::Path;
use std::process::{Command, Output};

fn run(dir: &Path, cfg: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_butler"))
        .env("CI", "1")
        .env("BUTLER_USER_CONFIG", cfg)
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

#[test]
fn global_set_works_outside_a_project_and_a_project_made_later_reads_it() {
    let t = tempfile::tempdir().unwrap();
    let outside = t.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    // the folder of the user config does not exist yet, as after a fresh installation
    let cfg = t.path().join("cfg").join("config.toml");
    let o = run(
        &outside,
        &cfg,
        &["config", "set", "--global", "update.mode", "notify"],
    );
    assert!(o.status.success(), "{}", text(&o));
    // a wrong value is refused
    let o = run(
        &outside,
        &cfg,
        &["config", "set", "--global", "update.mode", "sometimes"],
    );
    assert!(!o.status.success(), "{}", text(&o));
    // without --global: the error as before
    let o = run(&outside, &cfg, &["config", "set", "update.mode", "off"]);
    assert!(
        !o.status.success() && text(&o).contains("not inside a Butler repository"),
        "{}",
        text(&o)
    );
    // an explicit --repo that is no project
    let o = run(
        &outside,
        &cfg,
        &[
            "--repo",
            outside.to_str().unwrap(),
            "config",
            "set",
            "--global",
            "update.mode",
            "off",
        ],
    );
    assert!(
        !o.status.success() && text(&o).contains("not inside a Butler repository"),
        "{}",
        text(&o)
    );
    // a project made later reads the value
    let proj = t.path().join("proj");
    std::fs::create_dir(&proj).unwrap();
    assert!(run(&proj, &cfg, &["init"]).status.success());
    let o = run(&proj, &cfg, &["config", "get", "update.mode"]);
    assert!(text(&o).contains("notify"), "{}", text(&o));
}
