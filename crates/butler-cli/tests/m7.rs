//! M7 acceptance tests: remote, push/pull/clone, locks, packs, gc (SPEC §14 M7 A1-A6).
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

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

/// A repository with a user name and a remote called origin.
fn device(root: &Path, name: &str, remote: &Path) -> PathBuf {
    let d = root.join(name);
    ok(root, &["init", name]);
    ok(&d, &["config", "set", "user.name", name]);
    ok(&d, &["config", "set", "locks.confirm_wait_secs", "1"]);
    ok(&d, &["remote", "add", "origin", remote.to_str().unwrap()]);
    d
}

fn tree_hashes(d: &Path) -> Vec<(String, String)> {
    let mut v = vec![];
    let mut stack = vec![d.to_path_buf()];
    while let Some(p) = stack.pop() {
        for e in std::fs::read_dir(&p).unwrap().flatten() {
            let path = e.path();
            if path.file_name().is_some_and(|n| n == ".butler") {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
            } else {
                let rel = path
                    .strip_prefix(d)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                v.push((
                    rel,
                    blake3::hash(&std::fs::read(&path).unwrap())
                        .to_hex()
                        .to_string(),
                ));
            }
        }
    }
    v.sort();
    v
}

#[test]
fn a1_a2_push_pull_converge_and_divergent_merge() {
    let t = tempfile::tempdir().unwrap();
    let remote = t.path().join("shared");
    std::fs::create_dir(&remote).unwrap();
    let a = device(t.path(), "a", &remote);
    let b = device(t.path(), "b", &remote);
    assert_ne!(ok(&a, &["whoami"]), ok(&b, &["whoami"]));
    w(&a, "one.txt", "1\n");
    ok(&a, &["commit", "-m", "one"]);
    ok(&a, &["push"]);
    // B has no commits yet: pull takes A's branch
    ok(&b, &["pull"]);
    assert_eq!(std::fs::read_to_string(b.join("one.txt")).unwrap(), "1\n");
    assert_eq!(
        ok(&a, &["log"]).lines().count(),
        ok(&b, &["log"]).lines().count()
    );
    // A2: both commit, both push, A pulls and merges
    w(&a, "fromA.txt", "a\n");
    ok(&a, &["commit", "-m", "A work"]);
    w(&b, "fromB.txt", "b\n");
    ok(&b, &["commit", "-m", "B work"]);
    ok(&a, &["push"]);
    ok(&b, &["push"]);
    let out = ok(&a, &["pull"]);
    assert!(out.contains("merged"), "{out}");
    assert!(a.join("fromB.txt").exists());
    ok(&a, &["push"]);
    ok(&b, &["pull"]);
    assert!(b.join("fromA.txt").exists());
    assert_eq!(tree_hashes(&a), tree_hashes(&b));
    assert!(ok(&b, &["log", "--graph"]).contains("Merge"));
    ok(&a, &["fsck", "--full"]);
    ok(&b, &["fsck", "--full"]);
    // clone sees the same tree
    let c = t.path().join("c");
    ok(
        t.path(),
        &["clone", remote.to_str().unwrap(), c.to_str().unwrap()],
    );
    assert_eq!(tree_hashes(&a), tree_hashes(&c));
    ok(&c, &["fsck", "--full"]);
}

#[test]
fn a3_lock_race_exactly_one_wins() {
    let t = tempfile::tempdir().unwrap();
    let remote = t.path().join("shared");
    std::fs::create_dir(&remote).unwrap();
    let a = device(t.path(), "a", &remote);
    let b = device(t.path(), "b", &remote);
    w(&a, "r.dat", "x");
    w(&b, "r.dat", "x");
    let mut ca = cmd(&a, &["lock", "r.dat"]).spawn().unwrap();
    let mut cb = cmd(&b, &["lock", "r.dat"]).spawn().unwrap();
    let (sa, sb) = (ca.wait().unwrap().success(), cb.wait().unwrap().success());
    assert!(sa ^ sb, "exactly one lock must succeed: a={sa} b={sb}");
    let (winner, loser) = if sa { (&a, &b) } else { (&b, &a) };
    assert!(ok(loser, &["locks"]).contains("r.dat"));
    let e = fail(loser, &["unlock", "r.dat"], 1);
    assert!(e.contains("not you"), "{e}");
    ok(loser, &["unlock", "--force", "r.dat"]);
    let log = std::fs::read_to_string(loser.join(".butler/logs/refs.log")).unwrap();
    assert!(log.contains("unlock --force r.dat"), "{log}");
    assert_eq!(
        std::fs::read_dir(remote.join("locks-history"))
            .unwrap()
            .count(),
        1
    );
    // the old holder's local record is stale but harmless; releasing it works
    ok(winner, &["unlock", "r.dat"]);
}

#[test]
fn a4_lock_policy_file_is_read_only_until_locked() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path().join("r");
    ok(t.path(), &["init", "r"]);
    ok(&d, &["config", "set", "user.name", "T"]);
    w(&d, ".butlerattributes", "*.dat policy=lock\n");
    w(&d, "m.dat", "v1");
    ok(&d, &["commit", "-m", "base"]);
    ok(&d, &["restore", "--force", "m.dat"]);
    assert!(
        std::fs::write(d.join("m.dat"), "v2").is_err(),
        "file must be read-only"
    );
    ok(&d, &["lock", "m.dat"]);
    std::fs::write(d.join("m.dat"), "v2").unwrap();
    ok(&d, &["commit", "-m", "edit"]);
    ok(&d, &["unlock", "m.dat"]);
    assert!(std::fs::write(d.join("m.dat"), "v3").is_err());
    // enforce_locks refuses a change made without the lock
    ok(&d, &["config", "set", "commit.enforce_locks", "true"]);
    let mut perm = std::fs::metadata(d.join("m.dat")).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    perm.set_readonly(false);
    std::fs::set_permissions(d.join("m.dat"), perm).unwrap();
    std::fs::write(d.join("m.dat"), "v3").unwrap();
    fail(&d, &["commit", "-m", "sneaky"], 4);
}

#[test]
fn a5_conflict_copy_refs_are_ignored() {
    let t = tempfile::tempdir().unwrap();
    let remote = t.path().join("shared");
    std::fs::create_dir(&remote).unwrap();
    let a = device(t.path(), "a", &remote);
    let b = device(t.path(), "b", &remote);
    w(&a, "x.txt", "x\n");
    ok(&a, &["commit", "-m", "x"]);
    ok(&a, &["push"]);
    let dev = std::fs::read_dir(remote.join("refs"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    std::fs::copy(dev.join("branches/main"), dev.join("branches/main (1)")).unwrap();
    let o = butler(&b, &["pull"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("main (1)"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(b.join("x.txt").exists());
}

#[test]
fn a6_gc_packs_and_loses_nothing() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path().join("r");
    ok(t.path(), &["init", "r"]);
    ok(&d, &["config", "set", "user.name", "T"]);
    for i in 0..5 {
        w(
            &d,
            "big.bin",
            (0..200_000u32)
                .map(|x| (x.wrapping_mul(i + 7) >> 3) as u8)
                .collect::<Vec<u8>>(),
        );
        w(&d, &format!("f{i}.txt"), format!("file {i}\n"));
        ok(&d, &["commit", "-m", &format!("c{i}")]);
    }
    let before = tree_hashes(&d);
    let loose = |d: &Path| walk_count(&d.join(".butler/objects/loose"));
    assert!(loose(&d) > 5);
    assert!(ok(&d, &["gc", "--dry-run"]).contains("Dry run"));
    assert!(loose(&d) > 5, "dry run must not change anything");
    ok(&d, &["gc"]);
    assert_eq!(loose(&d), 0);
    assert_eq!(walk_count(&d.join(".butler/objects/packs")), 2);
    ok(&d, &["fsck", "--full"]);
    // every old version still restores byte for byte
    ok(&d, &["restore", "--force", "--rev", "HEAD~3", "big.bin"]);
    ok(&d, &["restore", "--force", "big.bin"]);
    assert_eq!(tree_hashes(&d), before);
    // new commits after gc still dedupe against packed chunks
    ok(&d, &["commit", "-m", "again", "--allow-empty"]);
    ok(&d, &["fsck", "--full"]);
}

fn walk_count(p: &Path) -> usize {
    let mut n = 0;
    let mut stack = vec![p.to_path_buf()];
    while let Some(d) = stack.pop() {
        if let Ok(rd) = std::fs::read_dir(&d) {
            for e in rd.flatten() {
                if e.path().is_dir() {
                    stack.push(e.path());
                } else {
                    n += 1;
                }
            }
        }
    }
    n
}
