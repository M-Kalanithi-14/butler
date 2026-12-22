//! End-to-end tests for M1 (SPEC §14 M1 A2, A3, A4, A5, A7). They run the real binary.
#![allow(clippy::permissions_set_readonly_false)] // tests toggle the read-only flag on purpose
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn butler(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_butler"))
        .env("CI", "1")
        .current_dir(dir)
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
fn random(len: usize, seed: u64) -> Vec<u8> {
    let mut s = seed | 1;
    (0..len)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s as u8
        })
        .collect()
}
fn objects(root: &Path) -> HashSet<(PathBuf, u64)> {
    let mut v = HashSet::new();
    let mut st = vec![root.join(".butler/objects/loose")];
    while let Some(d) = st.pop() {
        for e in fs::read_dir(d).unwrap().flatten() {
            let md = e.metadata().unwrap();
            if md.is_dir() {
                st.push(e.path());
            } else {
                v.insert((e.path(), md.len()));
            }
        }
    }
    v
}
fn hash(p: &Path) -> String {
    blake3::hash(&fs::read(p).unwrap()).to_hex().to_string()
}
fn tree_hashes(root: &Path) -> Vec<(String, String)> {
    let mut v = vec![];
    let mut st = vec![root.to_path_buf()];
    while let Some(d) = st.pop() {
        for e in fs::read_dir(d).unwrap().flatten() {
            if e.file_name() == ".butler" {
                continue;
            }
            if e.path().is_dir() {
                st.push(e.path());
            } else {
                v.push((
                    e.path()
                        .strip_prefix(root)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/"),
                    hash(&e.path()),
                ));
            }
        }
    }
    v.sort();
    v
}

#[test]
fn a2_round_trip_of_every_file() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    ok(d, &["init"]);
    for i in 0..40 {
        let p = d.join(format!("dir{}/sub{}/file {i}.txt", i % 4, i % 3));
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, format!("text number {i}\n").repeat(i + 1)).unwrap();
    }
    fs::write(d.join("big.bin"), random(10 * 1024 * 1024, 7)).unwrap();
    fs::write(d.join("empty.dat"), b"").unwrap();
    fs::write(d.join("Ünïcödé 日本.txt"), "unicode name").unwrap();
    fs::write(d.join("mid.bin"), random(300_000, 9)).unwrap();
    fs::write(d.join("small.bin"), random(100, 3)).unwrap();
    fs::create_dir_all(d.join("empty folder")).unwrap();
    fs::write(d.join("a b c.md"), "# spaces").unwrap();
    fs::write(d.join("x.csv"), "a,b\n1,2\n").unwrap();
    fs::write(d.join("y.json"), "{}").unwrap();
    fs::write(d.join("z.py"), "print(1)").unwrap();
    fs::write(d.join("w.toml"), "k = 1").unwrap();
    let first = tree_hashes(d);
    assert!(first.len() >= 50, "{}", first.len());
    ok(d, &["commit", "-m", "first"]);
    for i in 0..5 {
        fs::write(
            d.join(format!("dir{}/sub{}/file {i}.txt", i % 4, i % 3)),
            "changed",
        )
        .unwrap();
    }
    fs::remove_file(d.join("x.csv")).unwrap();
    fs::remove_file(d.join("y.json")).unwrap();
    ok(d, &["commit", "-m", "second"]);

    let out = t
        .path()
        .join("..")
        .join(format!("restore-{}", std::process::id()));
    ok(
        d,
        &["restore", "--rev", "HEAD~1", "--to", out.to_str().unwrap()],
    );
    assert_eq!(tree_hashes(&out), first);
    let _ = fs::remove_dir_all(out);
    assert!(!d.join("empty folder").join("x").exists());
    let shown = ok(d, &["show", "HEAD"]);
    assert!(
        shown.contains("deleted") && shown.contains("modified"),
        "{shown}"
    );
    ok(d, &["fsck", "--full"]);
}

#[test]
fn a3_unchanged_tree_adds_only_a_commit_object() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    ok(d, &["init"]);
    fs::write(d.join("a.txt"), "hello").unwrap();
    fs::create_dir(d.join("n")).unwrap();
    fs::write(d.join("n/b.bin"), random(200_000, 5)).unwrap();
    ok(d, &["commit", "-m", "one"]);
    let before = objects(d);
    let again = butler(d, &["commit", "-m", "same"]);
    assert_eq!(
        again.status.code(),
        Some(1),
        "an unchanged tree needs --allow-empty"
    );
    ok(d, &["commit", "-m", "same", "--allow-empty"]);
    let after = objects(d);
    assert_eq!(
        after.len(),
        before.len() + 1,
        "only the commit object is new"
    );
}

#[test]
fn a4_append_1kb_to_50mb_stores_under_1mb() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    ok(d, &["init"]);
    let mut data = random(50 * 1024 * 1024, 11);
    fs::write(d.join("big.bin"), &data).unwrap();
    ok(d, &["commit", "-m", "big"]);
    let before = objects(d);
    data.extend(random(1024, 12));
    fs::write(d.join("big.bin"), &data).unwrap();
    ok(d, &["commit", "-m", "append"]);
    let added: u64 = objects(d).difference(&before).map(|(_, n)| n).sum();
    assert!(added < 1024 * 1024, "stored {added} new bytes");
}

#[test]
fn a7_windows_style_paths_and_readonly() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path().join("my project");
    fs::create_dir_all(&d).unwrap();
    ok(&d, &["init"]);
    let mut long = d.clone();
    for _ in 0..6 {
        long.push("d".repeat(50));
    }
    assert!(long.to_string_lossy().len() > 260);
    fs::create_dir_all(&long).unwrap();
    fs::write(long.join("deep file.txt"), "deep").unwrap();
    let ro = d.join("ro.txt");
    fs::write(&ro, "v1").unwrap();
    let mut p = fs::metadata(&ro).unwrap().permissions();
    p.set_readonly(true);
    fs::set_permissions(&ro, p).unwrap();
    ok(&d, &["commit", "-m", "paths"]);
    let out = t.path().join("out dir");
    ok(&d, &["restore", "--to", out.to_str().unwrap()]);
    assert_eq!(tree_hashes(&out), tree_hashes(&d));
    // A read-only working file can be overwritten by restore.
    let mut p = fs::metadata(&ro).unwrap().permissions();
    p.set_readonly(false);
    fs::set_permissions(&ro, p).unwrap();
    fs::write(&ro, "v2").unwrap();
    let mut p = fs::metadata(&ro).unwrap().permissions();
    p.set_readonly(true);
    fs::set_permissions(&ro, p).unwrap();
    ok(&d, &["restore", "ro.txt", "--force"]);
    assert_eq!(fs::read_to_string(&ro).unwrap(), "v1");
}

#[test]
fn a7_names_differing_only_by_case_are_refused() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    ok(d, &["init"]);
    fs::write(d.join("Case.txt"), "1").unwrap();
    fs::write(d.join("case.txt"), "2").unwrap();
    let names = fs::read_dir(d).unwrap().count();
    if names == 3 {
        // case-sensitive file system: both files exist (plus .butler)
        let o = butler(d, &["commit", "-m", "x"]);
        assert_eq!(o.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&o.stderr).contains("differ only by case"));
    }
}

#[test]
fn restore_refuses_to_overwrite_uncommitted_changes() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    ok(d, &["init"]);
    fs::write(d.join("f.txt"), "v1").unwrap();
    ok(d, &["commit", "-m", "1"]);
    fs::write(d.join("f.txt"), "v2 uncommitted").unwrap();
    let o = butler(d, &["restore", "f.txt"]);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(
        fs::read_to_string(d.join("f.txt")).unwrap(),
        "v2 uncommitted"
    );
    ok(d, &["restore", "f.txt", "--force"]);
    assert_eq!(fs::read_to_string(d.join("f.txt")).unwrap(), "v1");
}

#[test]
fn json_output_is_one_document() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    ok(d, &["init"]);
    fs::write(d.join("f.txt"), "v1").unwrap();
    let v: serde_json::Value =
        serde_json::from_str(&ok(d, &["commit", "-m", "1", "--json"])).unwrap();
    assert!(v["id"].as_str().unwrap().len() == 64 && v["warnings"].is_array());
    let o = butler(d, &["restore", "nope.txt", "--json"]);
    assert_eq!(o.status.code(), Some(1));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["exit_code"], 1);
}

#[cfg(feature = "test-hooks")]
#[test]
fn a5_kill_before_ref_update_leaves_a_sound_repository() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    ok(d, &["init"]);
    fs::write(d.join("f.txt"), "v1").unwrap();
    ok(d, &["commit", "-m", "one"]);
    let head = ok(d, &["log", "-n", "1", "--json"]);
    fs::write(d.join("f.txt"), "v2").unwrap();
    fs::write(d.join("big.bin"), random(500_000, 3)).unwrap();
    for point in ["after_chunks", "before_ref_update"] {
        let o = Command::new(env!("CARGO_BIN_EXE_butler"))
            .env("CI", "1")
            .current_dir(d)
            .env("BUTLER_CRASH_AT", point)
            .args(["commit", "-m", "two"])
            .output()
            .unwrap();
        assert_eq!(o.status.code(), Some(86), "crash hook {point}");
        ok(d, &["fsck", "--full"]);
        assert_eq!(ok(d, &["log", "-n", "1", "--json"]), head);
    }
    ok(d, &["commit", "-m", "two"]); // the work can simply be redone
}
