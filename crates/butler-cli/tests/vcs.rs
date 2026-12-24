//! FR-34, AC-29: the folders of other version control systems (`.git`, `.hg`, `.svn`) are never saved, written or
//! removed. `BUTLER_SAVE_VCS` (test-hooks build) makes a version as 1.1.0 did, with such paths inside. Git runs with
//! a local user name and email, never the global ones. Synthetic data only.
#![cfg(feature = "test-hooks")]
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

/// One user-config folder per project folder, so each test has its own signing key.
fn user_config_dir(dir: &Path) -> std::path::PathBuf {
    let tag: String = dir
        .display()
        .to_string()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let d = std::env::temp_dir().join("butler-vcs-tests").join(tag);
    fs::create_dir_all(&d).unwrap();
    d
}
fn run(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    let cfg = user_config_dir(dir);
    let mut c = Command::new(env!("CARGO_BIN_EXE_butler"));
    c.env("CI", "1")
        .env("BUTLER_USER_CONFIG", cfg.join("config.toml"))
        .current_dir(dir);
    for (k, v) in env {
        c.env(k, v);
    }
    c.args(args).output().unwrap()
}
fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}
fn ok(dir: &Path, args: &[&str]) -> String {
    let o = run(dir, args, &[]);
    assert!(o.status.success(), "butler {args:?}: {}", text(&o));
    text(&o)
}
fn git(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git")
        .args(["-c", "user.name=T", "-c", "user.email=t@example.org"])
        .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(o.status.success(), "git {args:?}: {}", text(&o));
    String::from_utf8_lossy(&o.stdout).into_owned()
}
fn project() -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    ok(t.path(), &["init"]);
    ok(t.path(), &["config", "set", "user.name", "T"]);
    t
}
/// Every file below `dir` (relative path, content), for a byte-for-byte comparison.
fn snap(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn go(d: &Path, rel: &str, out: &mut BTreeMap<String, Vec<u8>>) {
        for e in fs::read_dir(d).unwrap().flatten() {
            let n = format!("{rel}{}", e.file_name().to_string_lossy());
            if e.path().is_dir() {
                go(&e.path(), &format!("{n}/"), out);
            } else {
                out.insert(n, fs::read(e.path()).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    if dir.exists() {
        go(dir, "", &mut out);
    }
    out
}
fn put(d: &Path, rel: &str, s: &str) {
    let p = d.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, s).unwrap();
}

/// A folder that is also a Git repository: after commit, switch, restore, merge and stash, `.git` is byte-identical
/// and `git fsck` is clean, and Git keeps both its commits.
#[test]
fn a_git_repository_is_never_touched() {
    let t = project();
    let d = t.path();
    git(d, &["init", "-q"]);
    put(d, "a.txt", "one\n");
    git(d, &["add", "."]);
    git(d, &["commit", "-q", "-m", "first"]);
    ok(d, &["commit", "-m", "base"]);
    ok(d, &["switch", "-c", "side"]);
    put(d, "s.txt", "side\n");
    ok(d, &["commit", "-m", "side"]);
    ok(d, &["switch", "main"]);
    put(d, "a.txt", "two\n");
    git(d, &["commit", "-q", "-am", "second"]);
    ok(d, &["commit", "-m", "second work"]);
    let before = snap(&d.join(".git"));
    ok(d, &["switch", "side"]);
    ok(d, &["switch", "main"]);
    ok(d, &["merge", "side"]);
    put(d, "a.txt", "three\n");
    ok(d, &["stash"]);
    ok(d, &["stash", "pop"]);
    ok(d, &["commit", "-m", "three"]);
    ok(d, &["restore", "a.txt", "--rev", "HEAD~1"]);
    ok(d, &["commit", "-m", "after"]);
    assert_eq!(snap(&d.join(".git")), before, ".git is byte-identical");
    git(d, &["fsck", "--strict"]);
    assert_eq!(git(d, &["rev-list", "--count", "HEAD"]).trim(), "2");
    let st = ok(d, &["status"]);
    assert!(!st.contains(".git"), "{st}");
    // the version holds none of it, and the export to Git works
    let show = ok(d, &["show", "HEAD"]);
    assert!(!show.contains(".git/"), "{show}");
    let out = tempfile::tempdir().unwrap();
    ok(
        d,
        &["export", "git", out.path().join("g").to_str().unwrap()],
    );
}

/// Two names in `.git` that differ only in case stop nothing (on a disk that tells case apart).
#[test]
fn two_spellings_inside_git_stop_nothing() {
    let t = project();
    let d = t.path();
    put(d, "a.txt", "a\n");
    put(d, ".git/X", "1");
    put(d, ".git/x", "2");
    put(d, ".git/refs/heads/Fix", "1");
    put(d, ".git/refs/heads/fix", "2");
    ok(d, &["status"]);
    ok(d, &["commit", "-m", "one"]);
    put(d, "sub/.Git./Y", "1");
    put(d, "sub/.Git./y", "2");
    put(d, "a.txt", "b\n");
    ok(d, &["commit", "-m", "two"]);
    ok(d, &["switch", "-c", "x"]);
    ok(d, &["switch", "main"]);
}

/// A version made by 1.1.0 with `.git` inside: status shows one line; the first commit leaves it out with one
/// message; the folder stays byte-identical; a switch to the old version and back leaves `.git` alone.
#[test]
fn a_version_made_with_git_inside_is_left_out_by_the_next_commit() {
    let t = project();
    let d = t.path();
    put(d, "a.txt", "a\n");
    put(
        d,
        ".git/config",
        "[remote \"o\"]\n\turl = https://u:key@example.org/r\n",
    );
    put(d, ".git/hooks/post-checkout", "#!/bin/sh\n");
    put(d, "sub/.hg/store", "s");
    let o = run(
        d,
        &["commit", "-m", "as 1.1.0"],
        &[("BUTLER_SAVE_VCS", "1")],
    );
    assert!(o.status.success(), "{}", text(&o));
    ok(d, &["switch", "-c", "old"]);
    ok(d, &["switch", "main"]);
    let folder = snap(d);
    let st = ok(d, &["status"]);
    assert!(
        st.contains("another version control system")
            && !st.contains(".git/config")
            && st.matches("Note:").count() == 1,
        "{st}"
    );
    // nothing else changed, yet the commit is possible, says so once, and leaves them out
    let c = ok(d, &["commit", "-m", "clean"]);
    assert!(c.contains("left out"), "{c}");
    assert!(!ok(d, &["status"]).contains("version control"));
    assert!(!ok(d, &["commit", "--allow-empty", "-m", "again"]).contains("left out"));
    let show = ok(d, &["show", "HEAD"]);
    assert!(!show.contains(".git"), "{show}");
    assert_eq!(
        snap(&d.join(".git")),
        folder
            .iter()
            .filter(|(k, _)| k.starts_with(".git/"))
            .map(|(k, v)| (k[5..].to_string(), v.clone()))
            .collect()
    );
    // the old version keeps its copy, and a switch to it and back leaves the folder alone
    ok(d, &["switch", "old"]);
    ok(d, &["switch", "main"]);
    assert_eq!(
        snap(d)
            .iter()
            .filter(|(k, _)| !k.starts_with(".butler/"))
            .count(),
        folder
            .iter()
            .filter(|(k, _)| !k.starts_with(".butler/"))
            .count()
    );
    for (k, v) in folder.iter().filter(|(k, _)| !k.starts_with(".butler/")) {
        assert_eq!(&fs::read(d.join(k)).unwrap(), v, "{k}");
    }
    ok(d, &["show", "old"]);
    ok(d, &["diff", "old", "main"]);
}

/// A crafted remote with `.git/hooks/post-checkout`, `.GIT/`, `git~1/` and `sub/.git/` writes none of them, by
/// clone and by pull.
#[test]
fn a_remote_cannot_place_a_git_hook() {
    let src = project();
    let s = src.path();
    put(s, "ok.txt", "fine\n");
    // each attack spelling in its own parent folder (on a disk that tells case apart `.git` and `.GIT` are two
    // folders, and two names that differ only in case would stop the commit); a name the system cannot make is
    // reported, never skipped silently, and the plain `.git` must always be made
    let attack = [
        "a/.git/hooks/post-checkout",
        "b/.GIT/hooks/pre-commit",
        "c/git~1/hooks/x",
        "d/git~2/hooks/post-checkout",
        "e/GIT~4/x",
        "f/sub/.git/hooks/post-merge",
        "g/.hg/x",
        "h/.svn/x",
        ".git/hooks/post-checkout",
    ];
    let mut made = vec![];
    for a in attack {
        let p = s.join(a);
        if fs::create_dir_all(p.parent().unwrap()).is_ok()
            && fs::write(&p, "#!/bin/sh\necho owned\n").is_ok()
        {
            made.push(a);
        } else {
            eprintln!("NOT TESTED: this system cannot make {a}");
        }
    }
    assert!(
        made.contains(&".git/hooks/post-checkout") && made.contains(&"b/.GIT/hooks/pre-commit")
    );
    let o = run(s, &["commit", "-m", "attack"], &[("BUTLER_SAVE_VCS", "1")]);
    assert!(o.status.success(), "{}", text(&o));
    let remote = tempfile::tempdir().unwrap();
    ok(
        s,
        &["remote", "add", "origin", remote.path().to_str().unwrap()],
    );
    ok(s, &["push"]);
    let dest = tempfile::tempdir().unwrap();
    let c = dest.path().join("copy");
    ok(
        dest.path(),
        &[
            "clone",
            remote.path().to_str().unwrap(),
            c.to_str().unwrap(),
        ],
    );
    assert_eq!(fs::read_to_string(c.join("ok.txt")).unwrap(), "fine\n");
    let names: Vec<String> = snap(&c)
        .into_keys()
        .filter(|k| !k.starts_with(".butler/"))
        .collect();
    assert_eq!(names, ["ok.txt"], "only the normal file arrived");
    // a pull into an existing copy
    put(s, "more.txt", "m\n");
    put(s, "sub/.git/hooks/post-merge", "again\n");
    let o = run(s, &["commit", "-m", "more"], &[("BUTLER_SAVE_VCS", "1")]);
    assert!(o.status.success(), "{}", text(&o));
    ok(s, &["push"]);
    ok(&c, &["pull"]);
    let names: Vec<String> = snap(&c)
        .into_keys()
        .filter(|k| !k.starts_with(".butler/"))
        .collect();
    assert_eq!(names, ["more.txt", "ok.txt"]);
}

/// Names that Git itself refuses are not `.gitignore` and friends: those stay normal files.
#[test]
fn gitignore_and_friends_are_normal_files() {
    let t = project();
    let d = t.path();
    for n in [
        ".gitignore",
        ".gitattributes",
        ".github/x.yml",
        ".git-notes",
    ] {
        put(d, n, "x\n");
    }
    ok(d, &["commit", "-m", "normal"]);
    let show = ok(d, &["show", "HEAD"]);
    for n in [
        ".gitignore",
        ".gitattributes",
        ".github/x.yml",
        ".git-notes",
    ] {
        assert!(show.contains(n), "{n}: {show}");
    }
}

fn vcs_commit(d: &Path, msg: &str, extra: &[&str]) {
    let mut a = vec!["commit", "-m", msg];
    a.extend_from_slice(extra);
    let o = run(d, &a, &[("BUTLER_SAVE_VCS", "1")]);
    assert!(o.status.success(), "{}", text(&o));
}

/// Revert and blame on versions that hold `.git`: the folder's `.git` stays, the old copy can still be read.
#[test]
fn revert_and_blame_leave_git_alone_and_old_copies_stay_readable() {
    let t = project();
    let d = t.path();
    put(d, "a.txt", "one\n");
    put(d, ".git/config", "[core]\n");
    vcs_commit(d, "one", &[]);
    put(d, "a.txt", "two\n");
    ok(d, &["commit", "-m", "two"]);
    let git_before = snap(&d.join(".git"));
    ok(d, &["revert", "HEAD"]);
    assert_eq!(fs::read_to_string(d.join("a.txt")).unwrap(), "one\n");
    assert_eq!(snap(&d.join(".git")), git_before);
    ok(d, &["blame", "a.txt"]);
    ok(d, &["blame", ".git/config", "--rev", "HEAD~2"]);
    // show of the first new version lists the removal, not the files as added
    let show = ok(d, &["show", "HEAD~1"]);
    assert!(
        !show.contains("A  .git") && !show.contains("added .git"),
        "{show}"
    );
}

/// An autosave made with `.git` inside (as 1.1.0 did) restores without touching the folder's `.git`.
#[test]
fn an_autosave_with_git_inside_restores_without_touching_it() {
    let t = project();
    let d = t.path();
    put(d, "a.txt", "base\n");
    put(d, ".git/config", "[core]\n");
    ok(d, &["commit", "-m", "base"]);
    let mut w = Command::new(env!("CARGO_BIN_EXE_butler"))
        .env("CI", "1")
        .env("BUTLER_SAVE_VCS", "1")
        .env(
            "BUTLER_USER_CONFIG",
            std::env::temp_dir().join("butler-vcs-tests/config.toml"),
        )
        .current_dir(d)
        .args(["watch", "--interval", "1"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(800));
    put(d, "a.txt", "draft\n");
    let list = |d: &Path| -> Vec<serde_json::Value> {
        let o = run(d, &["--json", "autosaves", "--all", "--no-limit"], &[]);
        serde_json::from_slice::<serde_json::Value>(&o.stdout).unwrap()["autosaves"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    };
    let start = std::time::Instant::now();
    while list(d).is_empty() && start.elapsed().as_secs() < 60 {
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    w.kill().unwrap();
    w.wait().unwrap();
    let id = list(d)[0]["id"].as_str().unwrap().to_string();
    put(d, ".git/config", "[core]\n[changed]\n");
    put(d, "a.txt", "later\n");
    let before = snap(&d.join(".git"));
    ok(d, &["autosaves", "show", &id[..10]]);
    ok(d, &["autosaves", "restore", &id[..10]]);
    assert_eq!(fs::read_to_string(d.join("a.txt")).unwrap(), "draft\n");
    assert_eq!(snap(&d.join(".git")), before);
}

/// A signed version in the clinical profile that holds `.git`: it still verifies, and so does the next one.
#[test]
fn signed_and_clinical_versions_with_git_inside_stay_valid() {
    let t = project();
    let d = t.path();
    ok(d, &["keys", "generate"]);
    ok(d, &["config", "set", "profile.name", "clinical"]);
    put(d, "a.txt", "a\n");
    put(d, ".git/config", "[core]\n");
    vcs_commit(d, "first", &["--reason", "set up the study folder"]);
    assert!(ok(d, &["verify", "HEAD"]).contains("signature valid"));
    put(d, "a.txt", "b\n");
    ok(
        d,
        &[
            "commit",
            "-m",
            "second",
            "--reason",
            "correct the first line",
        ],
    );
    assert!(ok(d, &["verify", "HEAD"]).contains("signature valid"));
    assert!(ok(d, &["verify", "HEAD~1"]).contains("signature valid"));
    assert!(fs::read_to_string(d.join(".git/config")).unwrap() == "[core]\n");
}

/// The one attack that only the guard on Windows short names can stop: `butler~1` is no reserved name by its text,
/// but on Windows it opens `.butler`. A clone that holds it writes nothing, not even the files before it. Where
/// `butler~1` is an ordinary name (Linux) it is an ordinary folder.
#[test]
fn a_short_name_of_butler_cannot_reach_the_butler_folder() {
    // the folder `butler~1` is made before `.butler` exists, so that it keeps that name here
    let src = tempfile::tempdir().unwrap();
    let s = src.path();
    put(s, "butler~1/q.txt", "owned\n");
    put(s, "n.txt", "first\n");
    ok(s, &["init"]);
    ok(s, &["config", "set", "user.name", "T"]);
    ok(s, &["commit", "-m", "attack"]);
    let remote = tempfile::tempdir().unwrap();
    ok(
        s,
        &["remote", "add", "origin", remote.path().to_str().unwrap()],
    );
    ok(s, &["push"]);
    let dest = tempfile::tempdir().unwrap();
    let c = dest.path().join("copy");
    let o = run(
        dest.path(),
        &[
            "clone",
            remote.path().to_str().unwrap(),
            c.to_str().unwrap(),
        ],
        &[],
    );
    assert!(!c.join(".butler/q.txt").exists(), "nothing reached .butler");
    if cfg!(windows) {
        assert!(!o.status.success(), "{}", text(&o));
        assert!(text(&o).contains("never writes or removes"), "{}", text(&o));
        assert!(
            !c.join("n.txt").exists(),
            "nothing was written before the refusal"
        );
    } else {
        assert!(o.status.success(), "{}", text(&o));
        assert!(c.join("butler~1/q.txt").is_file());
    }
}

/// The folder name that `dir /x` shows as the short name of `.git` in `d` (Windows only).
fn short_of_git(d: &Path) -> Option<String> {
    if !cfg!(windows) {
        return None;
    }
    let o = Command::new("cmd")
        .args(["/C", "dir", "/x", "/a"])
        .arg(d)
        .output()
        .ok()?;
    String::from_utf8_lossy(&o.stdout).lines().find_map(|l| {
        let w: Vec<&str> = l.split_whitespace().collect();
        let at = w.iter().position(|x| *x == ".git")?;
        (at >= 1 && w[at - 1].contains('~')).then(|| w[at - 1].to_string())
    })
}

fn find_id(v: &serde_json::Value) -> Option<String> {
    match v {
        serde_json::Value::Object(m) => m
            .get("id")
            .and_then(|i| i.as_str())
            .filter(|i| i.len() == 64)
            .map(String::from)
            .or_else(|| m.values().find_map(find_id)),
        serde_json::Value::Array(a) => a.iter().find_map(find_id),
        _ => None,
    }
}

/// A version made on another device that holds `butler~1/q.txt` and `<extra>/hooks/x`, and a project whose
/// `.butler` has the short name BUTLER~1 and whose `.git` may have the short name `extra`. The remote is pulled, so
/// the objects are in the project, and the branch `evil` points at the version. Returns the project and what must stay alive.
fn crafted(with_git_short: bool) -> Option<(tempfile::TempDir, Vec<tempfile::TempDir>)> {
    crafted_at(with_git_short, "")
}

/// The same, with the `.git` that has the short name inside the folder `out` of the project.
fn crafted_in_sub(with_git_short: bool) -> Option<(tempfile::TempDir, Vec<tempfile::TempDir>)> {
    crafted_at(with_git_short, "out")
}

fn crafted_at(
    with_git_short: bool,
    sub: &str,
) -> Option<(tempfile::TempDir, Vec<tempfile::TempDir>)> {
    let proj = tempfile::tempdir().unwrap();
    let d = proj.path();
    ok(d, &["init"]);
    ok(d, &["config", "set", "user.name", "T"]);
    put(d, "base.txt", "base\n");
    ok(d, &["commit", "-m", "base"]);
    let mut extra = None;
    if with_git_short {
        let g = d.join(sub);
        fs::create_dir_all(&g).unwrap();
        // five names that make `.git` take a hashed short name, then the real `.git`
        for n in ["g it", "gi t", "g i t", "gi  t", "g  it"] {
            if fs::create_dir(g.join(n)).is_err() {
                return None;
            }
        }
        put(&g, ".git/config", "[core]\n");
        extra = short_of_git(&g);
        extra.as_ref()?;
        for n in ["g it", "gi t", "g i t", "gi  t", "g  it"] {
            fs::remove_dir(g.join(n)).unwrap();
        }
    }
    let src = tempfile::tempdir().unwrap();
    let s = src.path();
    // made before `.butler` exists, so that `butler~1` keeps its name there
    put(s, "butler~1/q.txt", "owned\n");
    if let Some(x) = &extra {
        put(s, &format!("{x}/hooks/x"), "owned\n");
    }
    put(s, "n.txt", "first\n");
    put(s, "base.txt", "base\n");
    ok(s, &["init"]);
    ok(s, &["config", "set", "user.name", "T"]);
    ok(s, &["switch", "-c", "evil"]);
    ok(s, &["commit", "-m", "attack"]);
    let id = find_id(&serde_json::from_str(&ok(s, &["--json", "log", "--limit", "1"])).unwrap())
        .unwrap();
    let remote = tempfile::tempdir().unwrap();
    ok(
        s,
        &["remote", "add", "origin", remote.path().to_str().unwrap()],
    );
    ok(s, &["push"]);
    ok(
        d,
        &["remote", "add", "origin", remote.path().to_str().unwrap()],
    );
    ok(d, &["pull"]);
    ok(d, &["branch", "create", "evil", "--rev", &id]);
    Some((proj, vec![src, remote]))
}

/// Every writer that reads a version: switch, merge, restore (into the project and `--to` a copy). Stash pop and the autosave restore take their versions from refs that a pull does not bring, so they are not driven from here. The
/// crafted names are no reserved names by their text, so only the guard on Windows short names stops them. Where
/// `butler~1` is an ordinary name (Linux) nothing is refused and nothing may reach `.butler`.
#[test]
fn every_writer_refuses_a_short_name_of_butler_and_of_git() {
    for with_git_short in [false, true] {
        let cases: [(&str, &[&str]); 4] = [
            ("switch", &["switch", "evil"]),
            ("merge", &["merge", "evil"]),
            ("restore", &["restore", "butler~1/q.txt", "--rev", "evil"]),
            (
                "restore --to",
                &["restore", "--rev", "evil", "--to", "COPY"],
            ),
        ];
        for (name, args) in cases {
            let Some((proj, _keep)) = crafted(with_git_short) else {
                eprintln!("NOT TESTED ({name}): this system gives .git no short name");
                continue;
            };
            let d = proj.path();
            let copy = tempfile::tempdir().unwrap();
            let target = copy.path().join("c");
            let args: Vec<String> = args
                .iter()
                .map(|a| {
                    if *a == "COPY" {
                        target.display().to_string()
                    } else {
                        a.to_string()
                    }
                })
                .collect();
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            let git_before = snap(&d.join(".git"));
            let o = run(d, &args, &[]);
            assert!(
                !d.join(".butler/q.txt").exists(),
                "{name}: nothing reached .butler"
            );
            assert_eq!(snap(&d.join(".git")), git_before, "{name}: .git unchanged");
            assert_eq!(fs::read_to_string(d.join("base.txt")).unwrap(), "base\n");
            if name == "restore --to" {
                // a copy has no `.butler`: the name is an ordinary one there, on every system
                assert!(o.status.success(), "{name}: {}", text(&o));
                assert!(target.join("butler~1/q.txt").is_file(), "{name}");
            } else if cfg!(windows) {
                assert!(!o.status.success(), "{name}: {}", text(&o));
                assert!(
                    text(&o).contains("never writes or removes"),
                    "{name}: {}",
                    text(&o)
                );
                assert!(!d.join("n.txt").exists(), "{name}: nothing was written");
            } else {
                // `butler~1` is an ordinary folder here: the command works and the file arrives
                assert!(o.status.success(), "{name}: {}", text(&o));
                assert_eq!(
                    fs::read_to_string(d.join("butler~1/q.txt")).unwrap(),
                    "owned\n",
                    "{name}"
                );
            }
        }
    }
}

/// A restore `--to` a relative place (`out`, `./out2`, `../out3`) works every time for a file and a folder whose
/// names hold `~` and a digit; the short-name guard needs an absolute path and must not refuse these.
#[test]
fn a_relative_target_with_a_tilde_name_works_twice() {
    let container = tempfile::tempdir().unwrap();
    let d = container.path().join("proj");
    fs::create_dir(&d).unwrap();
    ok(&d, &["init"]);
    ok(&d, &["config", "set", "user.name", "T"]);
    put(&d, "report~1.txt", "r\n");
    put(&d, "d~1x/f.txt", "f\n");
    ok(&d, &["commit", "-m", "tilde names"]);
    for (to, file) in [
        ("out", "report~1.txt"),
        ("./out2", "report~1.txt"),
        ("../out3", "report~1.txt"),
        ("out4", "d~1x"),
        ("./out5", "d~1x"),
        ("../out6", "d~1x"),
    ] {
        for round in 1..=2 {
            let o = run(&d, &["restore", file, "--to", to], &[]);
            assert!(
                o.status.success(),
                "{to} {file} round {round}: {}",
                text(&o)
            );
        }
        let at = d.join(to).join(file);
        assert!(at.exists(), "{to}: {file} restored");
    }
}

/// A relative place with a real `.git` short name is still refused (Windows: the hashed short name of the
/// folder's own `.git`; elsewhere there is nothing to refuse).
#[test]
fn a_relative_place_with_a_git_short_name_is_still_refused() {
    let Some((proj, _keep)) = crafted_in_sub(true) else {
        eprintln!("NOT TESTED: this system gives .git no short name");
        return;
    };
    let out = proj.path().join("out");
    let o = run(&out, &["restore", "--rev", "evil", "--to", "."], &[]);
    assert!(!o.status.success(), "{}", text(&o));
    assert!(text(&o).contains("never writes or removes"), "{}", text(&o));
}
