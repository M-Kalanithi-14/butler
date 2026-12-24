//! FR-31 / AC-26: symbolic links are restored as links with their exact target by every command that writes the
//! folder; the folder equals the version, the next commit records nothing false, and nothing outside the project
//! is ever written, read or removed through a link. A system that cannot make links (Windows without the right,
//! Developer Mode off) skips these tests and says so; the tests that hold a stored link by hand are in
//! `links.rs` of the source. Synthetic data only.
use butler_core::Repo;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Clone, Copy)]
enum It {
    /// A file with this text.
    F(&'static str, &'static str),
    /// A link with this exact target text.
    L(&'static str, &'static str),
    /// A folder (an empty one is not kept by a version; used to make a target).
    D(&'static str),
}
use It::{D, F, L};

fn mk_link(d: &Path, name: &str, target: &str) -> std::io::Result<()> {
    let at = d.join(name);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, at)
    }
    #[cfg(windows)]
    {
        let t = target.replace('/', "\\");
        if at.parent().unwrap().join(&t).is_dir() {
            std::os::windows::fs::symlink_dir(&t, at)
        } else {
            std::os::windows::fs::symlink_file(&t, at)
        }
    }
}

/// A link to a folder, by any means the system has: on Windows without the right a junction (which needs none).
fn mk_dir_link_any(d: &Path, name: &str, target: &str) -> bool {
    let linked = mk_link(d, name, target).is_ok();
    #[cfg(windows)]
    let linked = linked
        || std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(d.join(name))
            .arg(target.replace('/', "\\"))
            .output()
            .is_ok_and(|o| o.status.success());
    linked
}

fn can_link() -> bool {
    let t = tempfile::tempdir().unwrap();
    let ok = mk_link(t.path(), "probe", "x").is_ok();
    if !ok {
        eprintln!(
            "SKIPPED: this system does not let the test make links (Windows needs Developer Mode)"
        );
    }
    ok
}

fn unlink(p: &Path) {
    let md = fs::symlink_metadata(p).unwrap();
    if md.is_dir() {
        fs::remove_dir_all(p).unwrap();
    } else {
        fs::remove_file(p).or_else(|_| fs::remove_dir(p)).unwrap();
    }
}

/// The folder holds exactly the base files and `items`; links last (a link to a folder needs it to be there).
fn lay(d: &Path, items: &[It]) {
    for e in fs::read_dir(d).unwrap().flatten() {
        if e.file_name() != ".butler" {
            unlink(&e.path());
        }
    }
    fs::write(d.join("real.txt"), "real\n").unwrap();
    fs::write(d.join("a.txt"), "a\n").unwrap();
    for it in items {
        match it {
            F(n, t) => {
                if let Some(p) = d.join(n).parent() {
                    fs::create_dir_all(p).unwrap();
                }
                fs::write(d.join(n), t).unwrap();
            }
            D(n) => fs::create_dir_all(d.join(n)).unwrap(),
            L(..) => {}
        }
    }
    for it in items {
        if let L(n, t) = it {
            mk_link(d, n, t).unwrap();
        }
    }
}

/// Every entry of the folder: `f:<text>`, `l:<target>` or `d`; `.butler` left out.
fn snap(d: &Path) -> BTreeMap<String, String> {
    fn go(base: &Path, dir: &Path, out: &mut BTreeMap<String, String>) {
        for e in fs::read_dir(dir).unwrap().flatten() {
            if dir == base && e.file_name() == ".butler" {
                continue;
            }
            let rel = e
                .path()
                .strip_prefix(base)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            let ft = e.file_type().unwrap();
            if ft.is_symlink() {
                let t = fs::read_link(e.path())
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(rel, format!("l:{t}"));
            } else if ft.is_dir() {
                out.insert(rel, "d".into());
                go(base, &e.path(), out);
            } else {
                out.insert(rel, format!("f:{}", fs::read_to_string(e.path()).unwrap()));
            }
        }
    }
    let mut out = BTreeMap::new();
    go(d, d, &mut out);
    out
}

/// What `snap` shows for a folder made by `lay`.
fn want(items: &[It]) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    m.insert("real.txt".to_string(), "f:real\n".to_string());
    m.insert("a.txt".to_string(), "f:a\n".to_string());
    for it in items {
        let (n, v) = match it {
            F(n, t) => (*n, format!("f:{t}")),
            L(n, t) => (*n, format!("l:{t}")),
            D(n) => (*n, "d".to_string()),
        };
        for (i, _) in n.match_indices('/') {
            m.insert(n[..i].to_string(), "d".into());
        }
        m.insert(n.to_string(), v);
    }
    m
}

fn repo(d: &Path) -> Repo {
    let (r, _) = Repo::init(d).unwrap();
    r.config_set("user.name", "T", false).unwrap();
    r
}

/// (name, folder before, folder after, `restore l` is expected to work)
type Case = (&'static str, Vec<It>, Vec<It>, bool);
fn cases() -> Vec<Case> {
    vec![
        ("added", vec![], vec![L("l", "real.txt")], true),
        (
            "changed",
            vec![L("l", "real.txt")],
            vec![L("l", "a.txt")],
            true,
        ),
        ("removed", vec![L("l", "real.txt")], vec![], false),
        (
            "link to file",
            vec![L("l", "real.txt")],
            vec![F("l", "now a file\n")],
            true,
        ),
        (
            "file to link",
            vec![F("l", "was a file\n")],
            vec![L("l", "real.txt")],
            true,
        ),
        (
            "link to folder",
            vec![L("l", "real.txt")],
            vec![F("l/f.txt", "in a folder\n")],
            false,
        ),
        (
            "folder to link",
            vec![F("l/f.txt", "in a folder\n")],
            vec![L("l", "real.txt")],
            false,
        ),
        (
            "link to a folder",
            vec![],
            vec![D("sub"), F("sub/g.txt", "g\n"), L("l", "sub")],
            true,
        ),
        ("broken link", vec![], vec![L("l", "nowhere/at/all")], true),
        (
            "up and away",
            vec![],
            vec![L("l", "../outside.txt"), L("m", "/no/such/absolute/place")],
            true,
        ),
    ]
}

/// Main holds `before`, branch `other` holds `after` (one version on top of it); the folder is `before`.
fn world(d: &Path, before: &[It], after: &[It]) -> Repo {
    let r = repo(d);
    lay(d, before);
    r.commit("before", false, &[]).unwrap();
    r.switch("other", true, false).unwrap();
    lay(d, after);
    r.commit("after", false, &[]).unwrap();
    r.switch("main", false, false).unwrap();
    lay(d, before);
    assert!(r.status(false).unwrap().is_clean(), "main as it was saved");
    r
}

/// The folder equals the version, and the next commit has nothing to record.
fn same(d: &Path, r: &Repo, items: &[It], what: &str) {
    assert_eq!(
        snap(d),
        want(items),
        "{what}: the folder equals the version"
    );
    let st = r.status(false).unwrap();
    assert!(st.is_clean(), "{what}: status {st:?}");
    let e = r.commit("again", false, &[]).unwrap_err().to_string();
    assert!(e.contains("nothing to commit"), "{what}: {e}");
}

#[test]
fn switch_merge_pick_revert() {
    if !can_link() {
        return;
    }
    for (name, before, after, _) in cases() {
        // switch
        let t = tempfile::tempdir().unwrap();
        let r = world(t.path(), &before, &after);
        r.switch("other", false, false).unwrap();
        same(t.path(), &r, &after, &format!("{name}: switch"));
        r.switch("main", false, false).unwrap();
        same(t.path(), &r, &before, &format!("{name}: switch back"));
        // merge, fast-forward
        let t = tempfile::tempdir().unwrap();
        let r = world(t.path(), &before, &after);
        r.merge("other", None).unwrap();
        same(t.path(), &r, &after, &format!("{name}: merge fast-forward"));
        // merge, real: main moved on
        let t = tempfile::tempdir().unwrap();
        let r = world(t.path(), &before, &after);
        fs::write(t.path().join("m.txt"), "main moved\n").unwrap();
        r.commit("main moves", false, &[]).unwrap();
        r.merge("other", None).unwrap();
        let mut w = want(&after);
        w.insert("m.txt".into(), "f:main moved\n".into());
        assert_eq!(snap(t.path()), w, "{name}: real merge");
        assert!(
            r.status(false).unwrap().is_clean(),
            "{name}: real merge, status"
        );
        // pick
        let t = tempfile::tempdir().unwrap();
        let r = world(t.path(), &before, &after);
        r.cherry_pick("other", &[], None, None).unwrap();
        same(t.path(), &r, &after, &format!("{name}: pick"));
        // revert: the version `after` is undone
        let t = tempfile::tempdir().unwrap();
        let r = repo(t.path());
        lay(t.path(), &before);
        r.commit("before", false, &[]).unwrap();
        lay(t.path(), &after);
        r.commit("after", false, &[]).unwrap();
        r.revert("HEAD", &[], None, None).unwrap();
        same(t.path(), &r, &before, &format!("{name}: revert"));
    }
}

#[test]
fn restore_and_stash() {
    if !can_link() {
        return;
    }
    for (name, before, after, restore_ok) in cases() {
        // restore of one path: where a link and a folder would have to change places, it is refused whole
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        let r = world(d, &before, &after);
        let res = r.restore(&["l".into()], Some("other"), None, true);
        if restore_ok {
            let (done, _) = res.unwrap_or_else(|e| panic!("{name}: restore: {e}"));
            assert!(!done.is_empty(), "{name}: restore says what it did");
            // `restore l` writes l and nothing else
            let mut w = want(&before);
            w.retain(|k, _| k != "l" && !k.starts_with("l/"));
            if let Some(v) = want(&after).get("l") {
                w.insert("l".into(), v.clone());
            }
            assert_eq!(snap(d), w, "{name}: restore");
        } else {
            assert!(res.is_err(), "{name}: refused, not half done");
            assert_eq!(snap(d), want(&before), "{name}: nothing changed");
        }
        // stash: the work goes aside and comes back, links as links
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        let r = repo(d);
        lay(d, &before);
        r.commit("before", false, &[]).unwrap();
        lay(d, &after);
        r.stash_push(None).unwrap();
        same(d, &r, &before, &format!("{name}: stash push"));
        r.stash_pop(0, None).unwrap();
        assert_eq!(snap(d), want(&after), "{name}: stash pop");
        let st = r.status(false).unwrap();
        r.commit("popped", false, &[])
            .unwrap_or_else(|e| panic!("{name}: {e} {st:?}"));
        assert!(
            r.status(false).unwrap().is_clean(),
            "{name}: stash pop, then a commit"
        );
    }
}

#[test]
fn autosave_restore_and_clone() {
    if !can_link() {
        return;
    }
    for (name, before, after, _) in cases() {
        // an autosave of the folder with `after` brings it back as it was
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        let r = repo(d);
        lay(d, &before);
        r.commit("before", false, &[]).unwrap();
        lay(d, &after);
        let a = r
            .autosave()
            .unwrap()
            .unwrap_or_else(|| panic!("{name}: nothing to autosave"));
        lay(d, &before);
        r.autosave_restore(&a.id, &[], None)
            .unwrap_or_else(|e| panic!("{name}: autosave restore: {e}"));
        assert_eq!(snap(d), want(&after), "{name}: autosave restore");
        // ... and `--copy` writes them as links, too
        let out = tempfile::tempdir().unwrap();
        let copy = out.path().join("copy");
        r.autosave_restore(&a.id, &[], Some(&copy)).unwrap();
        assert_eq!(snap(&copy), want(&after), "{name}: --copy");
        // a project with that version, cloned from a folder remote
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("p");
        fs::create_dir(&d).unwrap();
        let r = repo(&d);
        lay(&d, &before);
        r.commit("before", false, &[]).unwrap();
        lay(&d, &after);
        r.commit("after", false, &[]).unwrap();
        let remote = t.path().join("remote");
        r.remote_add("origin", &remote).unwrap();
        r.push(None, None).unwrap();
        let (c, _, _) = Repo::clone_from(&remote, &t.path().join("c")).unwrap();
        assert_eq!(snap(&c.root), want(&after), "{name}: clone");
        assert!(c.status(false).unwrap().is_clean(), "{name}: clone, status");
    }
}

/// Everything under `d`, with the read-only mark.
fn outside(d: &Path) -> BTreeMap<String, (String, bool)> {
    let mut m = BTreeMap::new();
    for (k, v) in snap(d) {
        let ro = fs::symlink_metadata(d.join(&k))
            .map(|m| m.permissions().readonly())
            .unwrap_or(false);
        m.insert(k, (v, ro));
    }
    m
}

/// A project from somebody else holds `d -> <a folder outside>`; the other version has `d/file`. No command
/// writes, reads, changes the mode of or removes anything through the link.
fn precious(out: &Path) -> (std::path::PathBuf, BTreeMap<String, (String, bool)>) {
    let o = out.join("precious");
    fs::create_dir_all(o.join("inner")).unwrap();
    fs::write(o.join("file"), "outside\n").unwrap();
    fs::write(o.join("inner/x"), "x\n").unwrap();
    let g = outside(&o);
    (o, g)
}

/// The link is NOT tracked (it came with the folder): a write below it is refused and nothing changes.
#[test]
fn an_untracked_link_to_a_folder_is_never_written_through() {
    let out = tempfile::tempdir().unwrap();
    let (o, guard) = precious(out.path());
    let target = o.to_string_lossy().into_owned();
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    let r = repo(d);
    fs::write(d.join("a.txt"), "a\n").unwrap();
    r.commit("base", false, &[]).unwrap();
    r.switch("other", true, false).unwrap();
    fs::create_dir(d.join("d")).unwrap();
    fs::write(d.join("d/file"), "inside\n").unwrap();
    fs::write(d.join("d/inner"), "inside too\n").unwrap();
    r.commit("a folder d", false, &[]).unwrap();
    r.switch("main", false, false).unwrap();
    if !mk_dir_link_any(d, "d", &target) {
        eprintln!("SKIPPED: no way to make a link to a folder here");
        return;
    }
    let was = snap(d);
    let st = r.status(false).unwrap();
    assert_eq!(
        st.added,
        ["d"],
        "an untracked link is one added entry, not a folder"
    );
    // two paths, the second below the link: all paths are looked at first, so the first is not written either
    fs::write(d.join("a.txt"), "mine\n").unwrap();
    let two = r.restore(
        &["a.txt".into(), "d/file".into()],
        Some("other"),
        None,
        true,
    );
    assert!(two.is_err());
    assert_eq!(
        fs::read_to_string(d.join("a.txt")).unwrap(),
        "mine\n",
        "a.txt was not written"
    );
    fs::write(d.join("a.txt"), "a\n").unwrap();
    for (what, res) in [
        ("switch --carry", r.switch("other", false, true).map(|_| ())),
        (
            "restore",
            r.restore(&["d/file".into()], Some("other"), None, true)
                .map(|_| ()),
        ),
        (
            "restore all",
            r.restore(&[".".into()], Some("other"), None, true)
                .map(|_| ()),
        ),
        ("merge", r.merge("other", None).map(|_| ())),
        ("pick", r.cherry_pick("other", &[], None, None).map(|_| ())),
        ("lock", r.lock("d/file", "").map(|_| ())),
    ] {
        assert!(res.is_err(), "{what}: refused");
        assert_eq!(
            outside(&o),
            guard,
            "{what}: nothing outside was written, read or changed"
        );
        assert_eq!(snap(d), was, "{what}: the folder is as it was");
    }
    // saving and showing never look through it either; the link is one entry
    r.commit("with the link", false, &[]).unwrap();
    assert!(r.status(false).unwrap().is_clean());
    assert_eq!(outside(&o), guard, "commit and status");
    // an autosave and its restore, with the link in the way of `d/file`
    fs::write(d.join("b.txt"), "b\n").unwrap();
    let a = r.autosave().unwrap().unwrap();
    r.autosave_restore(&a.id, &[], None).unwrap();
    assert_eq!(outside(&o), guard, "autosave");
}

/// The link is tracked on main and the other version replaces it by a folder: only the link goes, and comes back
/// as the same bytes. A target that is absolute or goes up is restored as it is.
#[test]
fn a_tracked_link_to_a_folder_and_a_folder_in_its_place() {
    if !can_link() {
        return;
    }
    let out = tempfile::tempdir().unwrap();
    let (o, guard) = precious(out.path());
    let target = o.to_string_lossy().into_owned();
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    let r = repo(d);
    mk_link(d, "d", &target).unwrap();
    r.commit("with a link to somewhere", false, &[]).unwrap();
    r.switch("other", true, false).unwrap();
    unlink(&d.join("d"));
    fs::create_dir(d.join("d")).unwrap();
    fs::write(d.join("d/file"), "inside\n").unwrap();
    fs::write(d.join("d/inner"), "inside too\n").unwrap();
    r.commit("a folder instead", false, &[]).unwrap();
    r.switch("main", false, false).unwrap();
    assert_eq!(
        fs::read_link(d.join("d"))
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/"),
        target.replace('\\', "/")
    );
    assert_eq!(outside(&o), guard, "switched back");
    r.switch("other", false, false).unwrap();
    assert_eq!(fs::read_to_string(d.join("d/file")).unwrap(), "inside\n");
    assert_eq!(outside(&o), guard, "link to folder, then a folder");
    r.switch("main", false, false).unwrap();
    r.merge("other", None).unwrap();
    assert_eq!(fs::read_to_string(d.join("d/file")).unwrap(), "inside\n");
    assert_eq!(outside(&o), guard, "merge");
}
