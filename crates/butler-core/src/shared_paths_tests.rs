//! FR-44 / AC-39: a shared folder (or a version, an autosave, a stash) made by hand holds paths that leave the project
//! or enter `.butler`. Every command that writes or removes files must refuse them, and nothing may change.
use super::*;
use butler_types::{EntryKind, Tree, TreeEntry};
use std::collections::BTreeMap;

fn repo(d: &Path) -> Repo {
    let (r, _) = Repo::init(d).unwrap();
    r.config_set("user.name", "T", false).unwrap();
    Repo::open(d).unwrap()
}

/// A new version on `refname` whose tree is the old one plus one file at `path` (a name per part), as a harmful
/// sender can make it. Needs a `seed.txt` in the version. Returns the new version.
fn plant(r: &Repo, refname: &str, path: &[String]) -> ObjectId {
    let head = r.store.read_ref(refname).unwrap().unwrap();
    let mut c = r.commit_obj(&head).unwrap();
    let mut top: Tree = r.read(butler_types::TAG_TREE, &c.tree).unwrap();
    let seed = top
        .entries
        .iter()
        .find(|e| e.name == "seed.txt")
        .unwrap()
        .clone();
    let mut e = TreeEntry {
        name: path[path.len() - 1].clone(),
        ..seed.clone()
    };
    for dir in path[..path.len() - 1].iter().rev() {
        let t = Tree {
            v: top.v,
            entries: vec![e],
            extra: Default::default(),
        };
        let (id, _) = r.write(butler_types::TAG_TREE, &t).unwrap();
        e = TreeEntry {
            name: dir.clone(),
            kind: EntryKind::Dir,
            id,
            ..seed.clone()
        };
    }
    top.entries.push(e);
    top.entries.sort_by(|a, b| a.name.cmp(&b.name));
    c.tree = r.write(butler_types::TAG_TREE, &top).unwrap().0;
    c.parents = vec![head];
    let id = r.write(butler_types::TAG_COMMIT, &c).unwrap().0;
    r.store
        .update_ref(refname, Some(head), id, "T", "x")
        .unwrap();
    id
}

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

/// The harmful paths. `t/in` holds the project `p` or `b`, `t/in/victim.txt` and `t/in/abs-victim.txt` are
/// files above it that must stay as they are.
fn cases(t: &Path) -> Vec<(&'static str, Vec<String>)> {
    #[allow(unused_mut)]
    let mut v = vec![
        ("up", s(&["..", "victim.txt"])),
        ("one name", s(&["../victim.txt"])),
        ("deep", s(&["sub", "..", "..", "victim.txt"])),
        (
            "absolute",
            vec![t
                .join("in")
                .join("abs-victim.txt")
                .to_string_lossy()
                .into_owned()],
        ),
        ("butler", s(&[".butler", "config.toml"])),
        ("butler head", s(&[".butler", "HEAD"])),
        ("BUTLER", s(&[".BUTLER", "config.toml"])),
        ("butler dot", s(&[".butler.", "config.toml"])),
        ("butler space", s(&[".butler ", "config.toml"])),
        ("butler zero width", s(&[".but\u{200c}ler", "HEAD"])),
    ];
    #[cfg(windows)]
    v.extend([
        ("short", s(&["BUTLER~1", "config.toml"])),
        ("colon", s(&["a:victim.txt"])),
        ("butler stream", s(&[".butler:x"])),
        ("backslash", s(&["sub\\..\\..\\victim.txt"])),
        ("drive", s(&["C:victim.txt"])),
    ]);
    v
}

/// No entry means absent, None means directory, Some holds even an empty file's bytes.
type Snapshot = BTreeMap<PathBuf, Option<Vec<u8>>>;

fn snapshot(root: &Path) -> Snapshot {
    let mut entries = Snapshot::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let kind = entry.file_type().unwrap();
            if kind.is_dir() {
                entries.insert(path.clone(), None);
                dirs.push(path);
            } else {
                assert!(kind.is_file(), "unexpected entry: {path:?}");
                entries.insert(path.clone(), Some(fs::read(path).unwrap()));
            }
        }
    }
    entries
}

/// Exercise both lock cleanup and the restore sweeps before checking the whole fixture.
fn leftovers(project: &Path) {
    let tmp = project.join(".butler/tmp");
    for dir in ["keep-424242-1", "restore-424242"] {
        fs::create_dir_all(tmp.join(dir)).unwrap();
        fs::write(tmp.join(dir).join("0"), "left over").unwrap();
    }
    for name in [
        "apply.progress",
        "apply.complete",
        "apply.journal.new",
        "restore.journal",
    ] {
        fs::write(tmp.join(name), "left over").unwrap();
    }
}

struct Guard<'a> {
    root: &'a Path,
    before: Snapshot,
}

impl<'a> Guard<'a> {
    fn new(root: &'a Path) -> Self {
        Self {
            root,
            before: snapshot(root),
        }
    }

    fn same(&self, what: &str) {
        assert_eq!(self.before, snapshot(self.root), "{what}: fixture changed");
    }

    /// The fixture's only allowed changes are the fetch from `shared` and its exact ref log entries.
    fn same_after_pull(mut self, what: &str, repo: &Repo) {
        let shared = self.root.join("shared");
        let remote = FolderRemote::open(&shared).unwrap();
        let store = repo.store.root.as_path();
        let packs = store.join("objects/packs");
        self.before.entry(packs.clone()).or_insert(None);
        for name in remote.pack_names() {
            for ext in ["pack", "idx"] {
                let file = format!("{name}.{ext}");
                let source = shared.join("packs").join(&file);
                let bytes = self.before[&source].clone();
                self.before.entry(packs.join(file)).or_insert(bytes);
            }
        }

        let mut changes = HashSet::new();
        for r in remote.read_refs().unwrap().0 {
            let name = format!("refs/remotes/origin/{}/{}", r.device, r.name);
            let path = store.join(&name);
            for dir in path.ancestors().skip(1).take_while(|d| *d != store) {
                self.before.entry(dir.to_path_buf()).or_insert(None);
            }
            let new = format!("{}\n", r.id).into_bytes();
            let old = self.before.insert(path, Some(new.clone()));
            if old.as_ref() == Some(&Some(new)) {
                continue;
            }
            let old = old.map_or_else(
                || "0".repeat(64),
                |v| String::from_utf8(v.unwrap()).unwrap().trim_end().to_owned(),
            );
            changes.insert(format!(
                "{name} {old} {} {} pull",
                r.id, repo.config.user.name
            ));
        }

        let log = store.join("logs/refs.log");
        let after = fs::read(&log).unwrap();
        let prefix = self
            .before
            .get(&log)
            .map_or(&[][..], |v| v.as_deref().unwrap());
        let appended = std::str::from_utf8(after.strip_prefix(prefix).unwrap()).unwrap();
        for line in appended.split_inclusive('\n') {
            let (secs, change) = line.strip_suffix('\n').unwrap().split_once(' ').unwrap();
            assert!(
                secs.parse::<u64>().is_ok() && changes.remove(change),
                "{what}: {line}"
            );
        }
        assert!(
            changes.is_empty(),
            "{what}: missing log entries {changes:?}"
        );
        self.before.insert(log, Some(after));
        self.same(what);
    }
}

fn world(t: &Path) {
    std::fs::create_dir_all(t.join("in")).unwrap();
    std::fs::write(t.join("in/victim.txt"), "ORIGINAL").unwrap();
    std::fs::write(t.join("in/abs-victim.txt"), "ORIGINAL").unwrap();
}

fn refused<T: std::fmt::Debug>(what: &str, r: Result<T>, trust: bool) {
    let e = r
        .expect_err(&format!("{what}: must be refused"))
        .to_string();
    // `a:name` and `C:name` can both be ordinary Linux names. Still refuse both on Windows.
    if matches!(what, "colon" | "drive") {
        assert!(
            e.contains("Windows") && !e.contains("Do not trust"),
            "{what}: {e}"
        );
    } else {
        assert!(!trust || e.contains("Do not trust"), "{what}: {e}");
    }
}

/// Skip a case that cannot be tested on this disk (short names such as BUTLER~1 are off).
fn skip(name: &str, t: &Path) -> bool {
    let probe = t.join("probe");
    std::fs::create_dir_all(probe.join(".butler")).unwrap();
    let off = !probe.join("BUTLER~1").exists();
    std::fs::remove_dir_all(&probe).unwrap();
    name == "short" && off
}

/// A source repository with `seed.txt`, a version with the harmful path and a tag on it, pushed to `t/shared`.
fn harmful_remote(t: &Path, case: &[String]) -> (Repo, PathBuf) {
    let (pa, sh) = (t.join("a"), t.join("shared"));
    let a = repo(&pa);
    a.remote_add("s", &sh).unwrap();
    std::fs::write(pa.join("seed.txt"), "seed").unwrap();
    a.commit("seed", false, &[]).unwrap();
    a.push(None, None).unwrap();
    plant(&a, &a.head_ref().unwrap(), case);
    a.tag("harm", None, None).unwrap();
    a.push(None, None).unwrap();
    (a, sh)
}

/// The harmful path of the `absolute` case names the folder of the test: `cases` needs the real folder.
fn each(f: impl Fn(&str, &Path, &[String])) {
    for name in cases(Path::new("/x")).iter().map(|c| c.0) {
        let t = tempfile::tempdir().unwrap();
        let case = cases(t.path()).into_iter().find(|c| c.0 == name).unwrap().1;
        world(t.path());
        f(name, t.path(), &case);
    }
}

#[test]
fn clone_refuses_and_leaves_nothing() {
    each(|name, t, case| {
        let (_a, sh) = harmful_remote(t, case);
        let pb = t.join("in/b");
        if skip(name, t) {
            return;
        }
        let g = Guard::new(t);
        refused(name, Repo::clone_from(&sh, &pb), true);
        assert!(!pb.exists(), "{name}: a half project is left");
        g.same(name);
    });
}

#[test]
fn pull_into_an_empty_project_refuses() {
    each(|name, t, case| {
        let (_a, sh) = harmful_remote(t, case);
        let pb = t.join("in/b");
        let b = repo(&pb);
        b.remote_add("origin", &sh).unwrap();
        if skip(name, t) {
            return;
        }
        leftovers(&pb);
        let g = Guard::new(t);
        refused(name, b.pull(None), true);
        g.same_after_pull(name, &b);
        assert!(
            b.store.read_ref("refs/tags/harm").unwrap().is_none(),
            "{name}: a tag moved"
        );
    });
}

fn filled(t: &Path, case: &[String], own_change: bool) -> (Repo, PathBuf) {
    let (pa, sh, pb) = (t.join("a"), t.join("shared"), t.join("in/b"));
    let a = repo(&pa);
    a.remote_add("s", &sh).unwrap();
    std::fs::write(pa.join("seed.txt"), "seed").unwrap();
    a.commit("seed", false, &[]).unwrap();
    a.push(None, None).unwrap();
    let (b, _, _) = Repo::clone_from(&sh, &pb).unwrap();
    plant(&a, &a.head_ref().unwrap(), case);
    a.tag("harm", None, None).unwrap();
    a.push(None, None).unwrap();
    if own_change {
        std::fs::write(pb.join("own.txt"), "mine").unwrap();
        b.commit("mine", false, &[]).unwrap();
    }
    (b, pb)
}

#[test]
fn pull_into_a_filled_project_refuses() {
    for own in [false, true] {
        each(|name, t, case| {
            let (b, pb) = filled(t, case, own);
            if skip(name, t) {
                return;
            }
            leftovers(&pb);
            let g = Guard::new(t);
            refused(name, b.pull(None), true);
            g.same_after_pull(name, &b);
            assert!(
                b.store.read_ref("refs/tags/harm").unwrap().is_none(),
                "{name}: a tag moved"
            );
        });
    }
}

/// A project on `main` with `seed.txt`, and a branch `bad` that holds the harmful path. The folder is the one of `main`.
fn with_bad_branch(t: &Path, case: &[String]) -> (Repo, PathBuf, ObjectId) {
    let p = t.join("in/p");
    let r = repo(&p);
    std::fs::write(p.join("seed.txt"), "seed").unwrap();
    r.commit("seed", false, &[]).unwrap();
    r.switch("bad", true, false).unwrap();
    let h = plant(&r, "refs/branches/bad", case);
    r.set_head("main").unwrap();
    (r, p, h)
}

#[test]
fn switch_restore_merge_revert_pick_refuse() {
    each(|name, t, case| {
        let (r, p, h) = with_bad_branch(t, case);
        if skip(name, t) {
            return;
        }
        leftovers(&p);
        let g = Guard::new(t);
        refused(name, r.switch("bad", false, false), true);
        g.same(&format!("{name} switch"));
        let hex = h.to_hex();
        let all = [".".to_string()];
        refused(name, r.restore(&all, Some(&hex), None, true), true);
        g.same(&format!("{name} restore"));
        let to = t.join("out");
        // a copy in another folder (`--to`) has no `.butler` of its own: a short name there is only a name
        if name != "short" {
            refused(name, r.restore(&all, Some(&hex), Some(&to), true), true);
            assert!(!to.exists(), "{name}: --to wrote");
        }
        g.same(&format!("{name} restore --to"));
        refused(name, r.merge("bad", None), true);
        g.same(&format!("{name} merge fast-forward"));
        refused(name, r.cherry_pick(&hex, &[], None, None), true);
        g.same(&format!("{name} pick"));
        // a version that undoes the removal of the harmful path: reverting it brings the path back
        let mut c = r.commit_obj(&h).unwrap();
        c.tree = r
            .commit_obj(&r.head_commit().unwrap().unwrap())
            .unwrap()
            .tree;
        c.parents = vec![h];
        let d = r.write(butler_types::TAG_COMMIT, &c).unwrap().0;
        let g = Guard::new(t);
        refused(name, r.revert(&d.to_hex(), &[], None, None), true);
        g.same(&format!("{name} revert"));
        // a stash that holds the path
        r.store
            .update_ref("refs/stash/0001", None, h, "T", "x")
            .unwrap();
        let gs = Guard::new(t);
        refused(name, r.stash_pop(0, None), true);
        gs.same(&format!("{name} stash pop"));
        r.store.delete_ref("refs/stash/0001", h, "T", "x").unwrap();
        // a branch of its own that moved on: a three-way merge
        std::fs::write(p.join("own.txt"), "mine").unwrap();
        r.commit("mine", false, &[]).unwrap();
        leftovers(&p);
        let g = Guard::new(t);
        refused(name, r.merge("bad", None), true);
        g.same(&format!("{name} merge three-way"));
    });
}

#[test]
fn autosave_restore_refuses() {
    each(|name, t, case| {
        let p = t.join("in/p");
        let r = repo(&p);
        std::fs::write(p.join("seed.txt"), "seed").unwrap();
        r.commit("seed", false, &[]).unwrap();
        std::fs::write(p.join("seed.txt"), "seed two").unwrap();
        r.autosave().unwrap().unwrap();
        let live = format!("refs/autosave/{}", r.current_branch().unwrap());
        let id = plant(&r, &live, case).to_hex();
        if skip(name, t) {
            return;
        }
        fs::write(p.join("seed.txt"), "unsaved work").unwrap();
        leftovers(&p);
        let g = Guard::new(t);
        refused(name, r.autosave_restore(&id, &[], None), true);
        g.same(&format!("{name} autosave restore"));
        refused(name, r.autosave_save_as_version(&id, None), true);
        g.same(&format!("{name} autosave save as version"));
        if name != "short" {
            let to = t.join("copy");
            refused(name, r.autosave_restore(&id, &[], Some(&to)), true);
            assert!(!to.exists(), "{name}: a copy was started");
            g.same(&format!("{name} autosave restore --to"));
        }
    });
}

#[test]
fn bad_project_device_cannot_start_writing_to_a_remote() {
    let t = tempfile::tempdir().unwrap();
    let (p, sh) = (t.path().join("project"), t.path().join("shared"));
    let r = repo(&p);
    r.remote_add("origin", &sh).unwrap();
    r.config_set("locks.confirm_wait_secs", "0", false).unwrap();
    std::fs::write(p.join("report.txt"), "seed").unwrap();
    r.commit("seed", false, &[]).unwrap();
    r.config_set("core.device_id", "sub/file", false).unwrap();
    let r = Repo::open(&p).unwrap();
    assert!(r.push(None, None).is_err());
    assert!(!sh.exists());
    assert!(r.lock("report.txt", "").is_err());
    assert!(!sh.exists());
}

#[test]
fn bad_project_device_cannot_release_a_lock() {
    for clinical in [false, true] {
        let t = tempfile::tempdir().unwrap();
        let (p, sh) = (t.path().join("project"), t.path().join("shared"));
        let r = repo(&p);
        r.remote_add("origin", &sh).unwrap();
        r.config_set("locks.confirm_wait_secs", "0", false).unwrap();
        r.lock("report.txt", "").unwrap();
        if clinical {
            r.config_set("profile.name", "clinical", false).unwrap();
        }
        r.config_set("core.device_id", "not-a-device", false)
            .unwrap();
        let r = Repo::open(&p).unwrap();
        let before = snapshot(t.path());
        let err = r.unlock("report.txt", true).unwrap_err().to_string();
        assert!(err.contains("core.device_id"), "{err}");
        assert_eq!(before, snapshot(t.path()));
    }
}

/// The security release adds no new refusal: these names stay with the checks that already stood for them.
#[test]
fn names_that_stay_in_the_project_pass_the_path_check() {
    let t = tempfile::tempdir().unwrap();
    for name in ["aux.txt", "sub/con.h", "notes.", "notes ", "..a", "a..b"] {
        assert!(
            links::refuse_reserved(&t.path().join(name), name).is_ok(),
            "{name}"
        );
    }
}

fn version_with_device_names(t: &Path) -> (Repo, String) {
    let (r, _, _) = with_bad_branch(t, &s(&["nul.txt"]));
    let id = plant(&r, "refs/branches/bad", &s(&["aux", "x"]));
    (r, id.to_hex())
}

#[cfg(windows)]
#[test]
fn restore_refuses_picked_device_names_without_changes() {
    let t = tempfile::tempdir().unwrap();
    let (r, id) = version_with_device_names(t.path());
    let out = t.path().join("out");
    leftovers(&r.root);
    let guard = Guard::new(t.path());
    for (path, component) in [("nul.txt", "nul.txt"), ("aux/x", "aux")] {
        for to in [None, Some(out.as_path())] {
            let result = r.restore(&s(&[path]), Some(&id), to, true);
            assert!(
                matches!(result, Err(Error::Policy(ref msg)) if msg.contains(component)),
                "{path}: expected a device name refusal (--to: {})",
                to.is_some()
            );
            guard.same(path);
        }
    }
}

#[test]
fn restore_allows_a_file_beside_unpicked_device_names() {
    let t = tempfile::tempdir().unwrap();
    let (r, id) = version_with_device_names(t.path());
    let out = t.path().join("out");
    fs::remove_file(r.root.join("seed.txt")).unwrap();
    for to in [None, Some(out.as_path())] {
        let (done, _) = r.restore(&s(&["seed.txt"]), Some(&id), to, false).unwrap();
        assert_eq!(done, ["seed.txt"]);
        assert_eq!(
            fs::read(to.unwrap_or(&r.root).join("seed.txt")).unwrap(),
            b"seed"
        );
    }
}

#[cfg(windows)]
#[test]
fn windows_explains_unsupported_names_without_accusing_the_sender() {
    for name in ["a:b", r"a\b", "report:2"] {
        let t = tempfile::tempdir().unwrap();
        world(t.path());
        let (r, _, h) = with_bad_branch(t.path(), &s(&[name]));
        let to = t.path().join("out");
        for err in [
            r.switch("bad", false, false).unwrap_err(),
            r.restore(&s(&["."]), Some(&h.to_hex()), Some(&to), true)
                .unwrap_err(),
        ] {
            let msg = err.to_string();
            assert!(msg.contains(name) && msg.contains("Windows"), "{msg}");
            assert!(!msg.contains("Do not trust"), "{msg}");
        }
        assert!(!to.exists());
    }
}

#[test]
fn refused_git_export_creates_no_folder() {
    let t = tempfile::tempdir().unwrap();
    world(t.path());
    let (r, _, _) = with_bad_branch(t.path(), &s(&["..", "victim.txt"]));
    let out = t.path().join("new");
    refused("git", r.export_git(&out.join("repo"), 0), true);
    assert!(!out.exists());
}

#[test]
fn refused_rocrate_export_creates_no_folder() {
    let t = tempfile::tempdir().unwrap();
    world(t.path());
    let (r, _, h) = with_bad_branch(t.path(), &s(&[".butler", "HEAD"]));
    let out = t.path().join("new");
    refused(
        "rocrate",
        r.export_rocrate(&h.to_hex(), &out.join("crate")),
        true,
    );
    assert!(!out.exists());
}

#[test]
fn refused_autosave_copy_creates_no_folder() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("project");
    let r = repo(&p);
    std::fs::write(p.join("seed.txt"), "seed").unwrap();
    r.autosave().unwrap().unwrap();
    let id = plant(&r, "refs/autosave/main", &s(&["..", "victim.txt"]));
    let out = t.path().join("new");
    refused(
        "autosave copy",
        r.autosave_restore(&id.to_hex(), &[], Some(&out.join("copy"))),
        true,
    );
    assert!(!out.exists());
}

#[test]
fn refused_pull_but_not_clone_explains_what_stays() {
    let t = tempfile::tempdir().unwrap();
    world(t.path());
    let (_, sh) = harmful_remote(t.path(), &s(&["..", "victim.txt"]));
    let p = t.path().join("in/b");
    let err = Repo::clone_from(&sh, &p).unwrap_err().to_string();
    assert!(!err.contains("packs") && !p.exists(), "{err}");
    let b = repo(&p);
    b.remote_add("origin", &sh).unwrap();
    let err = b.pull(None).unwrap_err().to_string();
    assert!(!butler_store::pack::pack_names(&b.store.pack_dir()).is_empty());
    assert!(!b.store.list_refs("refs/remotes").unwrap().is_empty());
    for word in ["packs", "names", ".butler", "Do not trust"] {
        assert!(err.contains(word), "{err}");
    }
    assert!(!err.contains("Nothing was written"), "{err}");
}

#[test]
fn a_ref_from_a_shared_folder_stays_in_its_place() {
    let t = tempfile::tempdir().unwrap();
    world(t.path());
    let (_a, sh) = harmful_remote(t.path(), &s(&["fine.txt"]));
    let id = FolderRemote::open(&sh).unwrap().read_refs().unwrap().0[0].id;
    let rem = FolderRemote::open(&sh).unwrap();
    // names that push never writes: taken for nothing, and nothing else is created
    for n in [
        "stash/s1",
        "autosave/main",
        "remotes/x/y/branches/main",
        "HEAD",
    ] {
        let _ = rem.write_ref(&"c".repeat(32), n, id);
    }
    let b = repo(&t.path().join("in/b"));
    b.remote_add("origin", &sh).unwrap();
    let res = b.pull(None).unwrap();
    for gone in ["refs/stash/s1", "refs/autosave/main"] {
        assert!(b.store.read_ref(gone).unwrap().is_none(), "{gone}");
    }
    assert!(
        res.warnings.iter().any(|w| w.contains("stash/s1")),
        "{:?}",
        res.warnings
    );
    assert!(
        b.store.read_ref("refs/tags/harm").unwrap().is_some(),
        "an honest tag is still taken"
    );
}

#[test]
fn honest_names_work_as_before() {
    #[allow(unused_mut)]
    let mut names = vec![
        s(&["..a"]),
        s(&["a..b"]),
        s(&[".butlerignore"]),
        s(&["sub", "..a", "x.txt"]),
        s(&[".butler-notes"]),
    ];
    #[cfg(not(windows))]
    names.extend([
        s(&["a:b"]),
        s(&["a\\b"]),
        s(&["con"]),
        s(&["a. "]),
        s(&["...", "x"]),
    ]);
    for case in names {
        let t = tempfile::tempdir().unwrap();
        world(t.path());
        let (_a, sh) = harmful_remote(t.path(), &case);
        let pb = t.path().join("in/b");
        let (_b, _, _) = Repo::clone_from(&sh, &pb).unwrap_or_else(|e| panic!("{case:?}: {e}"));
        let mut p = pb.clone();
        for part in &case {
            p.push(part);
        }
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "seed", "{case:?}");
        assert_eq!(
            std::fs::read(t.path().join("in/victim.txt")).unwrap(),
            b"ORIGINAL"
        );
    }
}

#[test]
fn left_out_paths_of_other_systems_are_said_once() {
    let t = tempfile::tempdir().unwrap();
    world(t.path());
    let (_a, sh) = harmful_remote(t.path(), &s(&[".git", "hooks\u{1b}[31m", "x"]));
    let pb = t.path().join("in/b");
    let (_b, res, warns) = Repo::clone_from(&sh, &pb).unwrap();
    let w: Vec<&String> = warns.iter().filter(|w| w.contains(".git")).collect();
    assert_eq!(w.len(), 1, "{warns:?}");
    assert!(
        w[0].starts_with("1 path(s)") && w[0].contains("left out"),
        "{}",
        w[0]
    );
    assert!(
        w[0].contains("\\u{1b}") && !w[0].contains('\u{1b}'),
        "control characters are shown as escapes: {}",
        w[0]
    );
    assert!(res.warnings.contains(w[0]));
    assert!(!pb.join(".git").exists());
}

#[test]
fn a_refused_message_shows_control_characters_as_escapes() {
    let t = tempfile::tempdir().unwrap();
    let e = links::refuse_reserved(&t.path().join("x"), "../a\u{1b}[31m")
        .unwrap_err()
        .to_string();
    assert!(
        e.contains("\\u{1b}") && !e.contains('\u{1b}') && e.contains("Do not trust"),
        "{e}"
    );
}

#[test]
fn clone_into_a_folder_that_is_there_removes_only_what_it_made() {
    let t = tempfile::tempdir().unwrap();
    world(t.path());
    let (_a, sh) = harmful_remote(t.path(), &s(&["..", "victim.txt"]));
    let pb = t.path().join("in/b");
    std::fs::create_dir_all(&pb).unwrap();
    std::fs::write(pb.join("mine.txt"), "mine").unwrap();
    assert!(Repo::clone_from(&sh, &pb).is_err());
    assert_eq!(std::fs::read(pb.join("mine.txt")).unwrap(), b"mine");
    assert!(!pb.join(".butler").exists());
    // a repository that is there is never removed by a clone that fails
    let r = repo(&t.path().join("in/c"));
    assert!(Repo::clone_from(&sh, &t.path().join("in/c")).is_err());
    assert!(t.path().join("in/c/.butler").exists());
    drop(r);
}

/// Removal: the project is on a branch whose version holds the path (made by an older Butler), and the version
/// that is switched to does not: the file above the project must not be removed.
#[test]
fn a_stored_path_that_the_target_lacks_removes_nothing() {
    each(|name, t, case| {
        let (r, p, _) = with_bad_branch(t, case);
        if skip(name, t) {
            return;
        }
        r.set_head("bad").unwrap();
        leftovers(&p);
        let g = Guard::new(t);
        refused(name, r.switch("main", false, false), true);
        g.same(&format!("{name} switch away"));
    });
}

/// A refusal must leave both lock cleanup and the restore sweeps for a later command.
#[test]
fn refused_autosave_preserves_cleanup_files() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("project");
    let r = repo(&p);
    fs::write(p.join("seed.txt"), "seed").unwrap();
    r.autosave().unwrap().unwrap();
    let tip = plant(&r, "refs/autosave/main", &s(&[".butler", "HEAD"]));
    let id = tip.to_hex();
    fs::write(p.join("seed.txt"), "unsaved work").unwrap();

    leftovers(&p);
    let before = snapshot(t.path());
    refused("restore", r.autosave_restore(&id, &[], None), true);
    assert_eq!(before, snapshot(t.path()));
    let out = t.path().join("new");
    refused(
        "copy",
        r.autosave_restore(&id, &[], Some(&out.join("copy"))),
        true,
    );
    assert!(!out.exists());
    assert_eq!(before, snapshot(t.path()));

    // Looking up a kept autosave must not rebuild missing metadata before validation.
    r.keep_autosaves("main", tip).unwrap();
    r.store
        .delete_ref("refs/autosave/main", tip, "T", "test")
        .unwrap();
    fs::remove_file(r.store.root.join("autosave.kept")).unwrap();
    let before = snapshot(t.path());
    refused(
        "save as version",
        r.autosave_save_as_version(&id, None),
        true,
    );
    assert_eq!(before, snapshot(t.path()));
}
