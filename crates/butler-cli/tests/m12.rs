//! M12 acceptance test: export to Git (SPEC §14 M12 A1).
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
fn git(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8(o.stdout).unwrap()
}

#[test]
fn a1_git_log_matches_and_files_are_identical() {
    if Command::new("git").arg("--version").output().is_err() {
        eprintln!("skipped: no git on PATH");
        return;
    }
    let t = tempfile::tempdir().unwrap();
    let d = t.path().join("proj");
    std::fs::create_dir(&d).unwrap();
    ok(&d, &["init"]);
    ok(&d, &["config", "set", "user.name", "Test User"]);
    ok(&d, &["config", "set", "user.email", "t@example.org"]);
    std::fs::write(d.join("a.txt"), "one\n").unwrap();
    std::fs::create_dir(d.join("sub dir")).unwrap();
    std::fs::write(d.join("sub dir/b.csv"), "x,y\n1,2\n").unwrap();
    let big: Vec<u8> = (0..1_300_000u32)
        .map(|i| (i.wrapping_mul(2654435761) >> 13) as u8)
        .collect();
    std::fs::write(d.join("big.bin"), &big).unwrap();
    ok(&d, &["commit", "-m", "first version"]);
    ok(&d, &["milestone", "v1"]);
    std::fs::write(d.join("a.txt"), "two\n").unwrap();
    ok(&d, &["commit", "-m", "second version"]);
    ok(&d, &["branch", "create", "side"]);

    let out = t.path().join("exported");
    ok(&d, &["export", "git", out.to_str().unwrap()]);

    // same commits: messages, authors, times, in order
    let j: serde_json::Value = serde_json::from_str(&ok(&d, &["--json", "log"])).unwrap();
    let commits = j["data"]["commits"]
        .as_array()
        .or_else(|| j["commits"].as_array())
        .expect("commits");
    let want: Vec<String> = commits
        .iter()
        .map(|c| format!("{}|Test User|{}", c["message"].as_str().unwrap(), c["time"]))
        .collect();
    let got: Vec<String> = git(&out, &["log", "--format=%s|%an|%at"])
        .lines()
        .map(String::from)
        .collect();
    assert_eq!(got, want);
    assert!(git(&out, &["tag"]).contains("v1"));
    assert!(git(&out, &["branch"]).contains("side"));

    // small files are byte-identical in Git's object store (a checkout may change line ends, per core.autocrlf)
    let blob = |p: &str| {
        Command::new("git")
            .current_dir(&out)
            .args(["cat-file", "blob", p])
            .output()
            .unwrap()
            .stdout
    };
    assert_eq!(blob("HEAD:a.txt"), b"two\n");
    assert_eq!(blob("HEAD~1:a.txt"), b"one\n");
    assert_eq!(blob("HEAD:sub dir/b.csv"), b"x,y\n1,2\n");
    // the large file is an LFS pointer, or real bytes where git-lfs is installed
    let got = std::fs::read(out.join("big.bin")).unwrap();
    if got != big {
        let text = String::from_utf8(got).unwrap();
        assert!(
            text.starts_with("version https://git-lfs.github.com/spec/v1\noid sha256:"),
            "{text}"
        );
        assert!(text.contains(&format!("size {}", big.len())));
        let oid = text
            .lines()
            .nth(1)
            .unwrap()
            .trim_start_matches("oid sha256:");
        let obj = out
            .join(".git/lfs/objects")
            .join(&oid[..2])
            .join(&oid[2..4])
            .join(oid);
        assert_eq!(std::fs::read(obj).unwrap(), big, "LFS object bytes");
    }
    assert!(std::fs::read_to_string(out.join(".gitattributes"))
        .unwrap()
        .contains("big.bin filter=lfs"));
    git(&out, &["fsck", "--no-progress"]);
    // a non-empty target is refused
    assert!(!butler(&d, &["export", "git", out.to_str().unwrap()])
        .status
        .success());
}
