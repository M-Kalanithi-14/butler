//! Every command that changes the folder is killed at every durable step (`BUTLER_CRASH_AT=write_<n>` and the
//! named points), then `butler recover` runs: folder, HEAD, refs, merge state and index are exactly as before
//! the command, or the command had finished; never a mix. Then the same command runs again and a following
//! commit has the right parents and content. Also: recover itself killed at every step. Needs the test-hooks
//! build. Synthetic data only.
#![cfg(feature = "test-hooks")]
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn run(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    let cfg = std::env::temp_dir().join("butler-txkill-tests");
    fs::create_dir_all(&cfg).unwrap();
    let mut c = Command::new(env!("CARGO_BIN_EXE_butler"));
    c.env("CI", "1")
        .env("BUTLER_USER_CONFIG", cfg.join("config.toml"))
        .current_dir(dir);
    for (k, v) in env {
        c.env(k, v);
    }
    c.args(args).output().unwrap()
}
fn all(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}
fn ok(dir: &Path, args: &[&str]) -> String {
    let o = run(dir, args, &[]);
    assert!(o.status.success(), "butler {args:?}: {}", all(&o));
    String::from_utf8(o.stdout).unwrap()
}
fn put(d: &Path, n: &str, t: &str) {
    if let Some(p) = d.join(n).parent() {
        fs::create_dir_all(p).unwrap();
    }
    fs::write(d.join(n), t).unwrap();
}
fn read(d: &Path, n: &str) -> String {
    fs::read_to_string(d.join(n)).unwrap()
}
fn log(d: &Path) -> Vec<Value> {
    let o = ok(d, &["--json", "log"]);
    serde_json::from_str::<Value>(&o).unwrap()["commits"]
        .as_array()
        .unwrap()
        .clone()
}
fn parents(c: &Value) -> usize {
    c["parents"].as_array().unwrap().len()
}

/// A link, made like the one at `from` (the same target text).
fn copy_link(from: &Path, to: &Path) {
    let t = fs::read_link(from).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&t, to).unwrap();
    #[cfg(windows)]
    if to.parent().unwrap().join(&t).is_dir() {
        std::os::windows::fs::symlink_dir(&t, to).unwrap();
    } else {
        std::os::windows::fs::symlink_file(&t, to).unwrap();
    }
}
fn unlink(p: &Path) {
    fs::remove_file(p).or_else(|_| fs::remove_dir(p)).unwrap();
}
/// Whether this system lets the test make links (Windows needs Developer Mode).
fn can_link(d: &Path) -> bool {
    let p = d.join("link-probe");
    let ok = copy_link_probe(&p);
    let _ = fs::remove_file(&p);
    ok
}
fn copy_link_probe(p: &Path) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("x", p).is_ok()
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_file("x", p).is_ok()
    }
}
fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap().flatten() {
        let t = to.join(e.file_name());
        if e.file_type().unwrap().is_symlink() {
            copy_link(&e.path(), &t);
        } else if e.path().is_dir() {
            copy_dir(&e.path(), &t);
        } else {
            fs::copy(e.path(), &t).unwrap();
        }
    }
}
/// A copy of a whole test root (work folder, remote, ...).
fn copy_of(root: &Path) -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    copy_dir(root, t.path());
    t
}

/// Everything a command can change: the folder, HEAD, every ref and the merge state.
#[derive(PartialEq, Debug, Clone)]
struct State {
    files: Vec<(String, Vec<u8>)>,
    head: Vec<u8>,
    refs: BTreeMap<String, Vec<u8>>,
    merge: Option<Vec<u8>>,
}
fn walk(base: &Path, dir: &Path, skip_butler: bool, out: &mut Vec<(String, Vec<u8>)>) {
    for e in fs::read_dir(dir).unwrap().flatten() {
        if skip_butler && e.file_name() == ".butler" {
            continue;
        }
        let rel = e
            .path()
            .strip_prefix(base)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if e.file_type().unwrap().is_symlink() {
            // a link is its target text, never what it points to
            let t = fs::read_link(e.path())
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, format!("-> {t}").into_bytes()));
        } else if e.path().is_dir() {
            out.push((format!("{rel}/"), vec![]));
            walk(base, &e.path(), skip_butler, out);
        } else {
            out.push((rel, fs::read(e.path()).unwrap()));
        }
    }
}
fn state(d: &Path) -> State {
    let mut files = vec![];
    walk(d, d, true, &mut files);
    files.sort();
    let b = d.join(".butler");
    let mut refs = vec![];
    if b.join("refs").exists() {
        walk(&b, &b.join("refs"), false, &mut refs);
    }
    State {
        files,
        head: fs::read(b.join("HEAD")).unwrap_or_default(),
        refs: refs
            .into_iter()
            // tracking refs are updated by `pull` before its merge begins; they are not part of the change
            .filter(|(n, _)| !n.ends_with('/') && !n.starts_with("refs/remotes/"))
            .collect(),
        merge: fs::read(b.join("MERGE_STATE.json")).ok(),
    }
}
/// The state of a finished command. Ids of new versions hold the time, so `exact` is off for those.
fn same_done(a: &State, b: &State, exact: bool) -> bool {
    a.files == b.files
        && a.head == b.head
        && a.refs.keys().eq(b.refs.keys())
        && a.merge.is_some() == b.merge.is_some()
        && (!exact || (a.refs == b.refs && a.merge == b.merge))
}
fn keep_dirs(d: &Path) -> usize {
    fs::read_dir(d.join(".butler/tmp"))
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("keep-"))
        .count()
}
fn status_on_copy(root: &Path, sub: &str) -> String {
    let c = copy_of(root);
    all(&run(&c.path().join(sub), &["status"], &[]))
}

struct Case {
    name: &'static str,
    setup: fn(&Path),
    /// The work folder inside the root (the root holds a remote and a clone for `pull`).
    sub: &'static str,
    cmd: &'static [&'static str],
    exact: bool,
    /// Checks on a state where the command is done, and a following commit.
    post: fn(&Path),
}

fn base(d: &Path) {
    ok(d, &["init"]);
    ok(d, &["config", "set", "user.name", "T"]);
    put(d, "a.txt", "a1\na2\na3\n");
    put(d, "b.txt", "b1\n");
    put(d, "Docs/c.txt", "c1\n");
    put(d, "keep.txt", "k\n");
    ok(d, &["commit", "-m", "base"]);
}
fn on_b(d: &Path, f: impl Fn(&Path)) {
    ok(d, &["switch", "-c", "b"]);
    f(d);
    ok(d, &["commit", "-m", "on b"]);
    ok(d, &["switch", "main"]);
}
fn lenient(d: &Path, args: &[&str]) {
    let o = run(d, args, &[]);
    assert!(
        o.status.code().is_some_and(|c| c != 86),
        "{args:?}: {}",
        all(&o)
    );
}
fn after_commit(d: &Path, expect: &[usize]) {
    put(d, "post.txt", "post\n");
    ok(d, &["commit", "-m", "post"]);
    let l = log(d);
    for (i, want) in expect.iter().enumerate() {
        assert_eq!(parents(&l[i]), *want, "version {i} of the log: {l:?}");
    }
}

fn setup_switch(d: &Path) {
    base(d);
    on_b(d, |d| {
        put(d, "a.txt", "a1\nA2\na3\n");
        fs::remove_file(d.join("b.txt")).unwrap();
        put(d, "new.txt", "new\n");
        put(d, "Docs/c.txt", "c2\n");
    });
}
/// Names change case (Docs to docs, a.txt to A.TXT): on a disk that folds case this runs `fix_dir_case`.
fn setup_case(d: &Path) {
    base(d);
    on_b(d, |d| {
        fs::rename(d.join("Docs"), d.join("mid.tmp")).unwrap();
        fs::rename(d.join("mid.tmp"), d.join("docs")).unwrap();
        fs::rename(d.join("a.txt"), d.join("mid.tmp")).unwrap();
        fs::rename(d.join("mid.tmp"), d.join("A.TXT")).unwrap();
        put(d, "docs/new.txt", "new\n");
    });
}
/// The old folder stays (an untracked file is in it), so `fix_dir_case` really renames it.
fn setup_case_folder(d: &Path) {
    setup_case(d);
    put(d, "Docs/mine.txt", "mine\n");
}
/// Links of every kind change places: changed, a file that becomes a link, one that goes, a link to a folder
/// that becomes a folder, a folder that becomes a link, a new one. Without the right to make links (Windows)
/// the plain changes below still run.
fn mk(d: &Path, name: &str, target: &str) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, d.join(name)).unwrap();
    #[cfg(windows)]
    if d.join(target).is_dir() {
        std::os::windows::fs::symlink_dir(target, d.join(name)).unwrap();
    } else {
        std::os::windows::fs::symlink_file(target, d.join(name)).unwrap();
    }
}
fn setup_links(d: &Path) {
    base(d);
    let lk = can_link(d);
    if lk {
        mk(d, "ln", "a.txt");
        mk(d, "gone", "b.txt");
        mk(d, "dl", "Docs");
        put(d, "fl", "was a file\n");
        put(d, "fd/x", "x\n");
        ok(d, &["commit", "-m", "links"]);
    }
    on_b(d, |d| {
        put(d, "a.txt", "a1\nA2\na3\n");
        if lk {
            unlink(&d.join("ln"));
            mk(d, "ln", "b.txt");
            unlink(&d.join("fl"));
            mk(d, "fl", "a.txt");
            unlink(&d.join("gone"));
            unlink(&d.join("dl"));
            put(d, "dl/z.txt", "z\n");
            fs::remove_dir_all(d.join("fd")).unwrap();
            mk(d, "fd", "Docs");
            mk(d, "up", "../up/there.txt");
        }
    });
}
fn post_links(d: &Path) {
    assert_eq!(read(d, "a.txt"), "a1\nA2\na3\n");
    let target = |n: &str| fs::read_link(d.join(n)).map(|t| t.to_string_lossy().replace('\\', "/"));
    if fs::symlink_metadata(d.join("ln")).is_ok_and(|m| m.file_type().is_symlink()) {
        assert_eq!(target("ln").unwrap(), "b.txt");
        assert_eq!(target("fl").unwrap(), "a.txt");
        assert_eq!(target("fd").unwrap(), "Docs");
        assert_eq!(target("up").unwrap(), "../up/there.txt");
        assert!(fs::symlink_metadata(d.join("gone")).is_err());
        assert_eq!(read(d, "dl/z.txt"), "z\n");
        assert!(target("dl").is_err(), "a folder now");
    }
    after_commit(d, &[1, 1]);
}
fn setup_carry(d: &Path) {
    setup_switch(d);
    put(d, "keep.txt", "k-unsaved\n");
    put(d, "u.txt", "untracked\n");
}
fn setup_ff(d: &Path) {
    base(d);
    on_b(d, |d| {
        put(d, "a.txt", "a1\nA2\na3\n");
        put(d, "new.txt", "new\n");
    });
}
fn setup_real(d: &Path) {
    base(d);
    on_b(d, |d| {
        put(d, "a.txt", "A1\na2\na3\n");
        put(d, "new.txt", "new\n");
        fs::remove_file(d.join("keep.txt")).unwrap();
    });
    put(d, "a.txt", "a1\na2\nA3\n");
    put(d, "b.txt", "b2\n");
    ok(d, &["commit", "-m", "on main"]);
}
fn setup_conflict(d: &Path) {
    base(d);
    on_b(d, |d| {
        put(d, "a.txt", "a1\nTHEIRS\na3\n");
        put(d, "new.txt", "new\n");
    });
    put(d, "a.txt", "a1\nMINE\na3\n");
    ok(d, &["commit", "-m", "on main"]);
}
fn setup_pick(d: &Path) {
    base(d);
    on_b(d, |d| {
        put(d, "Docs/c.txt", "c-b\n");
        ok(d, &["commit", "-m", "first on b"]);
        put(d, "a.txt", "A1\na2\na3\n");
        put(d, "new.txt", "new\n");
    });
    put(d, "b.txt", "b2\n");
    ok(d, &["commit", "-m", "on main"]);
}
fn setup_revert(d: &Path) {
    base(d);
    put(d, "a.txt", "A1\na2\na3\n");
    put(d, "x.txt", "x\n");
    ok(d, &["commit", "-m", "second"]);
    put(d, "b.txt", "b2\n");
    ok(d, &["commit", "-m", "third"]);
}
fn setup_stash(d: &Path) {
    base(d);
    put(d, "a.txt", "a1\nwork\na3\n");
    fs::remove_file(d.join("b.txt")).unwrap();
    put(d, "u.txt", "untracked\n");
    put(d, "Docs/c.txt", "c-work\n");
}
fn setup_pop(d: &Path) {
    setup_stash(d);
    ok(d, &["stash", "push", "-m", "s"]);
}
fn setup_abort(d: &Path) {
    setup_conflict(d);
    lenient(d, &["merge", "b"]);
}
fn setup_commit_merge(d: &Path) {
    setup_abort(d);
    put(d, "a.txt", "a1\nBOTH\na3\n");
    ok(d, &["resolve", "a.txt"]);
}
/// A work folder `w` that has diverged from its remote, and one that is behind it.
fn pull_root(d: &Path, diverged: bool) {
    let (r, w, c) = (d.join("remote"), d.join("w"), d.join("c"));
    fs::create_dir(&r).unwrap();
    fs::create_dir(&w).unwrap();
    base(&w);
    ok(&w, &["remote", "add", "origin", r.to_str().unwrap()]);
    ok(&w, &["push"]);
    ok(d, &["clone", r.to_str().unwrap(), c.to_str().unwrap()]);
    ok(&c, &["config", "set", "user.name", "T"]);
    put(&c, "a.txt", "a1\na2\nA3\n");
    put(&c, "new.txt", "new\n");
    ok(&c, &["commit", "-m", "from c"]);
    ok(&c, &["push"]);
    if diverged {
        put(&w, "b.txt", "b2\n");
        ok(&w, &["commit", "-m", "in w"]);
    }
}
fn setup_pull_merge(d: &Path) {
    pull_root(d, true);
}
fn setup_pull_ff(d: &Path) {
    pull_root(d, false);
}

fn post_switch(d: &Path) {
    assert_eq!(
        fs::read(d.join(".butler/HEAD")).unwrap(),
        b"ref: refs/branches/b\n"
    );
    assert_eq!(read(d, "a.txt"), "a1\nA2\na3\n");
    assert!(d.join("new.txt").exists() && !d.join("b.txt").exists());
    after_commit(d, &[1, 1]);
}
fn post_case(d: &Path) {
    let names: Vec<String> = fs::read_dir(d)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        names.contains(&"docs".to_string()) && names.contains(&"A.TXT".to_string()),
        "{names:?}"
    );
    assert_eq!(read(d, "docs/c.txt"), "c1\n");
    after_commit(d, &[1, 1]);
}
fn post_case_folder(d: &Path) {
    assert_eq!(read(d, "docs/mine.txt"), "mine\n");
    post_case(d);
}
fn post_carry(d: &Path) {
    assert_eq!(read(d, "keep.txt"), "k-unsaved\n");
    assert_eq!(read(d, "u.txt"), "untracked\n");
    post_switch(d);
}
fn post_ff(d: &Path) {
    assert_eq!(read(d, "a.txt"), "a1\nA2\na3\n");
    assert_eq!(log(d)[0]["message"], "on b");
    after_commit(d, &[1, 1]);
}
fn post_real(d: &Path) {
    assert_eq!(read(d, "a.txt"), "A1\na2\nA3\n");
    assert_eq!(read(d, "b.txt"), "b2\n");
    assert!(d.join("new.txt").exists() && !d.join("keep.txt").exists());
    assert!(!d.join(".butler/MERGE_STATE.json").exists());
    after_commit(d, &[1, 2]);
}
fn post_conflict(d: &Path) {
    assert!(d.join(".butler/MERGE_STATE.json").exists());
    assert!(read(d, "a.txt").contains("<<<<<<<"));
    assert_eq!(read(d, "new.txt"), "new\n");
    // the merge can be finished: the commit has both parents
    ok(d, &["resolve", "a.txt", "--keep", "mine"]);
    ok(d, &["commit", "-m", "done"]);
    assert_eq!(read(d, "a.txt"), "a1\nMINE\na3\n");
    assert_eq!(parents(&log(d)[0]), 2);
    after_commit(d, &[1, 2]);
}
fn post_pick(d: &Path) {
    assert_eq!(read(d, "a.txt"), "A1\na2\na3\n");
    assert_eq!(read(d, "b.txt"), "b2\n");
    assert_eq!(read(d, "Docs/c.txt"), "c1\n", "only the picked version");
    assert_eq!(parents(&log(d)[0]), 1);
    after_commit(d, &[1, 1]);
}
fn post_revert(d: &Path) {
    assert_eq!(read(d, "a.txt"), "a1\na2\na3\n");
    assert!(!d.join("x.txt").exists());
    assert_eq!(read(d, "b.txt"), "b2\n");
    after_commit(d, &[1, 1]);
}
fn post_stash(d: &Path) {
    assert_eq!(read(d, "a.txt"), "a1\na2\na3\n");
    assert!(d.join("b.txt").exists() && !d.join("u.txt").exists());
    let s: Value = serde_json::from_str(&ok(d, &["--json", "stash", "list"])).unwrap();
    assert_eq!(s["stashes"].as_array().unwrap().len(), 1);
    ok(d, &["stash", "pop"]);
    assert_eq!(read(d, "a.txt"), "a1\nwork\na3\n");
    assert_eq!(read(d, "u.txt"), "untracked\n");
    assert!(!d.join("b.txt").exists());
}
fn post_pop(d: &Path) {
    assert_eq!(read(d, "a.txt"), "a1\nwork\na3\n");
    assert_eq!(read(d, "u.txt"), "untracked\n");
    let s: Value = serde_json::from_str(&ok(d, &["--json", "stash", "list"])).unwrap();
    assert!(s["stashes"].as_array().unwrap().is_empty());
    ok(d, &["commit", "-m", "work"]);
    assert_eq!(parents(&log(d)[0]), 1);
    assert_eq!(read(d, "Docs/c.txt"), "c-work\n");
}
fn post_abort(d: &Path) {
    assert!(!d.join(".butler/MERGE_STATE.json").exists());
    assert_eq!(read(d, "a.txt"), "a1\nMINE\na3\n");
    assert!(!d.join("new.txt").exists());
    // the same merge can be started again
    lenient(d, &["merge", "b"]);
    assert!(d.join(".butler/MERGE_STATE.json").exists());
}
fn post_commit_merge(d: &Path) {
    assert!(!d.join(".butler/MERGE_STATE.json").exists());
    assert_eq!(read(d, "a.txt"), "a1\nBOTH\na3\n");
    assert_eq!(parents(&log(d)[0]), 2);
    after_commit(d, &[1, 2]);
}
fn post_pull_merge(d: &Path) {
    assert_eq!(read(d, "a.txt"), "a1\na2\nA3\n");
    assert_eq!(read(d, "b.txt"), "b2\n");
    assert_eq!(parents(&log(d)[0]), 2);
    after_commit(d, &[1, 2]);
}
fn post_pull_ff(d: &Path) {
    assert_eq!(read(d, "a.txt"), "a1\na2\nA3\n");
    assert_eq!(log(d)[0]["message"], "from c");
    after_commit(d, &[1, 1]);
}

const CASES: &[Case] = &[
    Case {
        name: "switch",
        setup: setup_switch,
        sub: "",
        cmd: &["switch", "b"],
        exact: true,
        post: post_switch,
    },
    Case {
        name: "switch with names that change case",
        setup: setup_case,
        sub: "",
        cmd: &["switch", "b"],
        exact: true,
        post: post_case,
    },
    Case {
        name: "switch --carry into a folder that changes case",
        setup: setup_case_folder,
        sub: "",
        cmd: &["switch", "b", "--carry"],
        exact: true,
        post: post_case_folder,
    },
    Case {
        name: "switch with links",
        setup: setup_links,
        sub: "",
        cmd: &["switch", "b"],
        exact: true,
        post: post_links,
    },
    Case {
        name: "switch --carry",
        setup: setup_carry,
        sub: "",
        cmd: &["switch", "b", "--carry"],
        exact: true,
        post: post_carry,
    },
    Case {
        name: "merge fast-forward",
        setup: setup_ff,
        sub: "",
        cmd: &["merge", "b"],
        exact: true,
        post: post_ff,
    },
    Case {
        name: "merge",
        setup: setup_real,
        sub: "",
        cmd: &["merge", "b"],
        exact: false,
        post: post_real,
    },
    Case {
        name: "merge with conflicts",
        setup: setup_conflict,
        sub: "",
        cmd: &["merge", "b"],
        exact: true,
        post: post_conflict,
    },
    Case {
        name: "pick",
        setup: setup_pick,
        sub: "",
        cmd: &["pick", "b"],
        exact: false,
        post: post_pick,
    },
    Case {
        name: "revert",
        setup: setup_revert,
        sub: "",
        cmd: &["revert", "HEAD~1"],
        exact: false,
        post: post_revert,
    },
    Case {
        name: "stash push",
        setup: setup_stash,
        sub: "",
        cmd: &["stash", "push", "-m", "s"],
        exact: false,
        post: post_stash,
    },
    Case {
        name: "stash pop",
        setup: setup_pop,
        sub: "",
        cmd: &["stash", "pop"],
        exact: false,
        post: post_pop,
    },
    Case {
        name: "merge --abort",
        setup: setup_abort,
        sub: "",
        cmd: &["merge", "--abort"],
        exact: true,
        post: post_abort,
    },
    Case {
        name: "commit of a merge",
        setup: setup_commit_merge,
        sub: "",
        cmd: &["commit", "-m", "done"],
        exact: false,
        post: post_commit_merge,
    },
    Case {
        name: "pull with a merge",
        setup: setup_pull_merge,
        sub: "w",
        cmd: &["pull"],
        exact: false,
        post: post_pull_merge,
    },
    Case {
        name: "pull fast-forward",
        setup: setup_pull_ff,
        sub: "w",
        cmd: &["pull"],
        exact: false,
        post: post_pull_ff,
    },
];

struct Ctx {
    case: &'static Case,
    tpl: PathBuf,
    before: State,
    before_status: String,
    done: State,
    code: Option<i32>,
}
impl Ctx {
    fn new_work(&self) -> (tempfile::TempDir, PathBuf) {
        let t = copy_of(&self.tpl);
        let w = t.path().join(self.case.sub);
        (t, w)
    }
    fn is_done(&self, s: &State) -> bool {
        same_done(s, &self.done, self.case.exact)
    }
    /// After a stop (and, when needed, recover) the folder is as before, or the command finished.
    /// Then the command is run again if it had been undone, and the checks of the case run.
    fn finish(&self, w: &Path, tag: &str, finished: bool) {
        let s = state(w);
        if finished {
            assert!(
                self.is_done(&s),
                "{}: {tag}: not the finished state",
                self.case.name
            );
        } else {
            assert_eq!(s, self.before, "{}: {tag}: not as before", self.case.name);
            let o = run(w, self.case.cmd, &[]);
            assert_eq!(
                o.status.code(),
                self.code,
                "{}: {tag}: again: {}",
                self.case.name,
                all(&o)
            );
            assert!(
                self.is_done(&state(w)),
                "{}: {tag}: the command again did not reach the finished state",
                self.case.name
            );
        }
        (self.case.post)(w);
    }

    /// The command is killed at `point`. Returns whether it was, and whether a journal was left.
    fn kill_at(&self, point: &str) -> Option<bool> {
        let (t, w) = self.new_work();
        let o = run(&w, self.case.cmd, &[("BUTLER_CRASH_AT", point)]);
        if o.status.code() != Some(86) {
            assert_eq!(
                o.status.code(),
                self.code,
                "{}: {point}: {}",
                self.case.name,
                all(&o)
            );
            assert!(self.is_done(&state(&w)), "{}: {point}", self.case.name);
            return None;
        }
        let has_journal = w.join(".butler/tmp/apply.journal").exists();
        let tag = format!("killed at {point}");
        if !has_journal {
            // before the transaction began, or after it had ended
            let s = state(&w);
            let finished = s != self.before;
            assert!(finished || s == self.before);
            self.finish(&w, &tag, finished);
            drop(t);
            return Some(false);
        }
        // the commands that change things refuse, the others work; nothing changes (checked on a copy, as
        // `status` may refresh the file cache)
        {
            let probe = copy_of(t.path());
            let pw = probe.path().join(self.case.sub);
            let mid = state(&pw);
            for args in [
                &["commit", "-m", "careless"][..],
                &["switch", "main"][..],
                &["merge", "b"][..],
                &["stash", "push"][..],
            ] {
                let o = run(&pw, args, &[]);
                assert!(
                    !o.status.success() && all(&o).contains("butler recover"),
                    "{tag}: {args:?}: {}",
                    all(&o)
                );
            }
            let o = run(&pw, &["lock", "a.txt"], &[]);
            assert!(
                !o.status.success() && all(&o).contains("butler recover"),
                "{tag}: lock: {}",
                all(&o)
            );
            assert!(
                all(&run(&pw, &["status"], &[])).contains("butler recover"),
                "{tag}"
            );
            assert_eq!(
                state(&pw),
                mid,
                "{tag}: a refused command changed something"
            );
        }
        let finished = w.join(".butler/tmp/apply.complete").exists();
        let kept_index = fs::read_dir(w.join(".butler/tmp"))
            .unwrap()
            .flatten()
            .find(|e| e.file_name().to_string_lossy().starts_with("keep-"))
            .map(|e| fs::read(e.path().join("meta/index.bin")).ok());
        let r = run(&w, &["--json", "recover"], &[]);
        assert!(r.status.success(), "{tag}: recover: {}", all(&r));
        let j: Value = serde_json::from_slice(&r.stdout).unwrap();
        assert_eq!(
            j["finished"].as_bool().unwrap_or(false),
            finished,
            "{tag}: {j}"
        );
        if !finished {
            if let Some(idx) = kept_index {
                assert_eq!(
                    fs::read(w.join(".butler/index.bin")).ok(),
                    idx,
                    "{tag}: index"
                );
            }
        }
        assert!(
            !w.join(".butler/tmp/apply.journal").exists() && keep_dirs(&w) == 0,
            "{tag}"
        );
        let again: Value =
            serde_json::from_slice(&run(&w, &["--json", "recover"], &[]).stdout).unwrap();
        assert_eq!(again["nothing_to_do"], true, "{tag}");
        if !finished {
            assert_eq!(
                all(&run(&w, &["status"], &[])),
                self.before_status,
                "{tag}: status"
            );
        }
        self.finish(&w, &tag, finished);
        Some(true)
    }
}

fn setup_ctx(case: &'static Case, tpl: &Path) -> Ctx {
    let before = state(&tpl.join(case.sub));
    let before_status = status_on_copy(tpl, case.sub);
    let r = copy_of(tpl);
    let rw = r.path().join(case.sub);
    let o = run(&rw, case.cmd, &[]);
    let code = o.status.code();
    assert!(code.is_some_and(|c| c != 86), "{}: {}", case.name, all(&o));
    let done = state(&rw);
    (case.post)(&rw); // the checks must hold on the reference run itself
    Ctx {
        case,
        tpl: tpl.to_path_buf(),
        before,
        before_status,
        done,
        code,
    }
}

fn matrix(name: &str) {
    let case: &'static Case = CASES.iter().find(|c| c.name == name).unwrap();
    let tpl = tempfile::tempdir().unwrap();
    (case.setup)(tpl.path());
    let ctx = setup_ctx(case, tpl.path());
    let (mut killed, mut with_journal) = (0, 0);
    for kind in ["write_", "apply_step_"] {
        for n in 1..400 {
            match ctx.kill_at(&format!("{kind}{n}")) {
                None => break,
                Some(j) => {
                    killed += 1;
                    with_journal += usize::from(j);
                }
            }
        }
    }
    for p in ["tx_begun", "tx_marked", "apply_mid"] {
        if let Some(j) = ctx.kill_at(p) {
            killed += 1;
            with_journal += usize::from(j);
        }
    }
    println!("{name}: {killed} kills, {with_journal} left a journal");
    assert!(killed > 3, "{name}: only {killed} kill points");
}

/// Recover killed at each of its steps, then run again.
fn recover_kill(name: &str) {
    let case: &'static Case = CASES.iter().find(|c| c.name == name).unwrap();
    let tpl = tempfile::tempdir().unwrap();
    (case.setup)(tpl.path());
    let ctx = setup_ctx(case, tpl.path());
    // the kill points of the command that leave a journal: take the middle one and the last one
    let mut points = vec![];
    for n in 1..400 {
        let p = format!("write_{n}");
        let (t, w) = ctx.new_work();
        let o = run(&w, case.cmd, &[("BUTLER_CRASH_AT", &p)]);
        if o.status.code() != Some(86) {
            break;
        }
        if w.join(".butler/tmp/apply.journal").exists()
            && !w.join(".butler/tmp/apply.complete").exists()
        {
            points.push(p);
        }
        drop(t);
    }
    assert!(!points.is_empty(), "{name}");
    let chosen = [
        points[points.len() / 2].clone(),
        points[points.len() - 1].clone(),
    ];
    for p in chosen {
        let (t, w) = ctx.new_work();
        assert_eq!(
            run(&w, case.cmd, &[("BUTLER_CRASH_AT", &p)]).status.code(),
            Some(86)
        );
        let mut hit = 0;
        let named = [
            "recover_files_done",
            "recover_meta_head",
            "recover_meta_refs",
            "recover_meta_merge",
            "recover_state_done",
        ];
        let numbered = ["recover_step_", "write_"]
            .iter()
            .flat_map(|k| (1..100).map(move |n| (*k, n)));
        let mut skip_kind = "";
        let points = numbered
            .map(|(k, n)| (format!("{k}{n}"), k))
            .chain(named.iter().map(|n| (n.to_string(), "")));
        for (c, kind) in points {
            if !kind.is_empty() && kind == skip_kind {
                continue; // an earlier number of this kind already ran to the end
            }
            let t2 = copy_of(t.path());
            let w2 = t2.path().join(case.sub);
            let o = run(&w2, &["recover"], &[("BUTLER_CRASH_AT", &c)]);
            if o.status.code() != Some(86) {
                assert!(o.status.success(), "{name}: {p}: {c}: {}", all(&o));
                ctx.finish(&w2, &format!("{p}, recover done at {c}"), false);
                skip_kind = kind;
                continue;
            }
            hit += 1;
            // recover again completes the job
            let o = run(&w2, &["recover"], &[]);
            assert!(
                o.status.success(),
                "{name}: {p}: {c}: second recover: {}",
                all(&o)
            );
            ctx.finish(&w2, &format!("{p}, recover killed at {c}"), false);
        }
        assert!(hit > 3, "{name}: recover has only {hit} kill points");
    }
}

macro_rules! cases {
    ($($fn:ident: $name:literal),* $(,)?) => {
        $(
            mod $fn {
                #[test]
                fn every_step() {
                    super::matrix($name);
                }
                #[test]
                fn recover_killed() {
                    super::recover_kill($name);
                }
            }
        )*
    };
}
cases! {
    switch: "switch",
    switch_case: "switch with names that change case",
    switch_case_folder: "switch --carry into a folder that changes case",
    switch_links: "switch with links",
    switch_carry: "switch --carry",
    merge_ff: "merge fast-forward",
    merge_real: "merge",
    merge_conflicts: "merge with conflicts",
    pick: "pick",
    revert: "revert",
    stash_push: "stash push",
    stash_pop: "stash pop",
    merge_abort: "merge --abort",
    commit_merge: "commit of a merge",
    pull_merge: "pull with a merge",
    pull_ff: "pull fast-forward",
}

// ---- restore and autosaves restore: not journaled; killed at every step they can be run again -----------

fn file_is_old_or_new(d: &Path, name: &str, old: Option<&str>, new: Option<&str>) {
    let now = fs::read_to_string(d.join(name)).ok();
    assert!(
        now.as_deref() == old || now.as_deref() == new,
        "{name} is neither the old nor the new version: {now:?}"
    );
}

#[test]
fn restore_killed_at_every_step_leaves_whole_files_and_runs_again() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    base(d);
    put(d, "a.txt", "a-new\n");
    put(d, "Docs/c.txt", "c-new\n");
    fs::remove_file(d.join("b.txt")).unwrap();
    ok(d, &["commit", "-m", "second"]);
    put(d, "a.txt", "mine\n");
    let cmd = ["restore", ".", "--rev", "HEAD~1", "--force"];
    let r = copy_of(d);
    ok(r.path(), &cmd);
    let done = state(r.path());
    let before = state(d);
    let mut n = 1;
    loop {
        let w = copy_of(d);
        let o = run(
            w.path(),
            &cmd,
            &[("BUTLER_CRASH_AT", &format!("write_{n}"))],
        );
        if o.status.code() != Some(86) {
            assert!(o.status.success(), "{}", all(&o));
            break;
        }
        let p = w.path();
        let s = state(p);
        assert!(!p.join(".butler/tmp/apply.journal").exists());
        assert_eq!(
            (&s.head, &s.refs, &s.merge),
            (&before.head, &before.refs, &before.merge),
            "n={n}"
        );
        file_is_old_or_new(p, "a.txt", Some("mine\n"), Some("a1\na2\na3\n"));
        file_is_old_or_new(p, "b.txt", None, Some("b1\n"));
        file_is_old_or_new(p, "Docs/c.txt", Some("c-new\n"), Some("c1\n"));
        ok(p, &cmd);
        assert_eq!(state(p).files, done.files, "n={n}: run again");
        n += 1;
        assert!(n < 100);
    }
    assert!(n > 3, "restore has {n} steps");
}

fn watch_autosave(d: &Path, text: &str) {
    let mut w = Command::new(env!("CARGO_BIN_EXE_butler"))
        .env("CI", "1")
        .env(
            "BUTLER_USER_CONFIG",
            std::env::temp_dir()
                .join("butler-txkill-tests")
                .join("config.toml"),
        )
        .current_dir(d)
        .args(["watch", "--interval", "1"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(800));
    fs::write(d.join("a.txt"), text).unwrap();
    let start = std::time::Instant::now();
    let count = |d: &Path| {
        let o = run(d, &["--json", "autosaves", "--all", "--no-limit"], &[]);
        serde_json::from_slice::<Value>(&o.stdout)
            .map_or(0, |v| v["autosaves"].as_array().map_or(0, Vec::len))
    };
    while count(d) == 0 && start.elapsed().as_secs() < 60 {
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    w.kill().unwrap();
    w.wait().unwrap();
    assert!(count(d) > 0, "watch made no autosave");
}

#[test]
fn autosave_restore_killed_at_every_step_loses_nothing_and_runs_again() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    base(d);
    watch_autosave(d, "draft\n");
    let l: Value = serde_json::from_str(&ok(d, &["--json", "autosaves"])).unwrap();
    let id = l["autosaves"][0]["id"].as_str().unwrap()[..12].to_string();
    put(d, "a.txt", "mine\n");
    put(d, "u.txt", "untracked\n");
    let cmd = ["autosaves", "restore", id.as_str()];
    let r = copy_of(d);
    ok(r.path(), &cmd);
    let done = state(r.path());
    let before = state(d);
    let mut n = 1;
    loop {
        let w = copy_of(d);
        let p = w.path();
        let o = run(p, &cmd, &[("BUTLER_CRASH_AT", &format!("write_{n}"))]);
        if o.status.code() != Some(86) {
            assert!(o.status.success(), "{}", all(&o));
            break;
        }
        let s = state(p);
        assert!(!p.join(".butler/tmp/apply.journal").exists());
        assert_eq!((&s.head, &s.merge), (&before.head, &before.merge), "n={n}");
        assert_eq!(
            s.refs
                .keys()
                .filter(|k| !k.starts_with("refs/autosave"))
                .count(),
            before
                .refs
                .keys()
                .filter(|k| !k.starts_with("refs/autosave"))
                .count(),
            "n={n}: branches"
        );
        file_is_old_or_new(p, "a.txt", Some("mine\n"), Some("draft\n"));
        file_is_old_or_new(p, "u.txt", Some("untracked\n"), None);
        // nothing is lost: the present state is in an autosave, or the files are all still there
        let copies: Vec<String> =
            serde_json::from_str::<Value>(&ok(p, &["--json", "autosaves", "--all", "--no-limit"]))
                .unwrap()["autosaves"]
                .as_array()
                .unwrap()
                .iter()
                .map(|a| a["id"].as_str().unwrap()[..12].to_string())
                .collect();
        let outside = tempfile::tempdir().unwrap();
        let mine_kept = read(p, "a.txt") == "mine\n"
            || copies.iter().any(|c| {
                let out = outside.path().join(format!("copy-{c}"));
                let o = run(
                    p,
                    &["autosaves", "restore", c, "--copy", out.to_str().unwrap()],
                    &[],
                );
                o.status.success()
                    && fs::read_to_string(out.join("a.txt")).is_ok_and(|t| t == "mine\n")
            });
        assert!(mine_kept, "n={n}: the unsaved work is gone");
        ok(p, &cmd);
        assert_eq!(state(p).files, done.files, "n={n}: run again");
        n += 1;
        assert!(n < 100);
    }
    assert!(n > 3, "autosave restore has {n} steps");
}

// ---- real kills ------------------------------------------------------------------------------------------

fn setup_big(d: &Path) {
    ok(d, &["init"]);
    ok(d, &["config", "set", "user.name", "T"]);
    for i in 0..600 {
        put(
            d,
            &format!("d{}/f{i}.txt", i % 20),
            &format!("file {i}\n").repeat(40),
        );
    }
    ok(d, &["commit", "-m", "base"]);
    ok(d, &["switch", "-c", "b"]);
    for i in 0..600 {
        match i % 4 {
            0 => put(
                d,
                &format!("d{}/f{i}.txt", i % 20),
                &format!("changed {i}\n").repeat(40),
            ),
            1 => fs::remove_file(d.join(format!("d{}/f{i}.txt", i % 20))).unwrap(),
            _ => {}
        }
    }
    for i in 0..100 {
        put(d, &format!("d{}/new{i}.txt", i % 20), &format!("new {i}\n"));
    }
    ok(d, &["commit", "-m", "on b"]);
    ok(d, &["switch", "main"]);
    put(d, "keep.txt", "unsaved\n");
}

/// TerminateProcess at a random moment, 40 times: always the folder as before, or the switch complete.
/// Run it with `cargo test -p butler-cli --features test-hooks --test txkill -- --ignored --nocapture`.
#[test]
#[ignore]
fn real_kills_at_random_moments() {
    let t = tempfile::tempdir().unwrap();
    setup_big(t.path());
    let cmd = ["switch", "b", "--carry"];
    let before = state(t.path());
    let r = copy_of(t.path());
    let t0 = std::time::Instant::now();
    ok(r.path(), &cmd);
    let full = t0.elapsed();
    let done = state(r.path());
    println!("one switch takes {full:?}");
    let (mut untouched, mut undone, mut finished, mut completed) = (0, 0, 0, 0);
    let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
    for run_no in 0..40 {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let delay = full.mul_f64(0.15 + 1.1 * ((seed >> 33) as f64 / (1u64 << 31) as f64));
        let w = copy_of(t.path());
        let p = w.path();
        let mut c = Command::new(env!("CARGO_BIN_EXE_butler"))
            .env("CI", "1")
            .env(
                "BUTLER_USER_CONFIG",
                std::env::temp_dir()
                    .join("butler-txkill-tests")
                    .join("config.toml"),
            )
            .current_dir(p)
            .args(cmd)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(delay);
        let killed = c.kill().is_ok();
        let status = c.wait().unwrap();
        let journal = p.join(".butler/tmp/apply.journal").exists();
        let tag = format!("run {run_no}, delay {delay:?}, killed {killed}, exit {status:?}");
        if !journal {
            let s = state(p);
            if s == before {
                untouched += 1;
                ok(p, &cmd);
            } else {
                assert!(same_done(&s, &done, true), "{tag}: neither before nor done");
                if status.success() {
                    completed += 1;
                } else {
                    finished += 1;
                }
            }
            assert_eq!(state(p).files, done.files, "{tag}");
            continue;
        }
        let o = run(p, &["--json", "recover"], &[]);
        assert!(o.status.success(), "{tag}: {}", all(&o));
        let j: Value = serde_json::from_slice(&o.stdout).unwrap();
        let s = state(p);
        if j["finished"] == true {
            finished += 1;
            assert!(same_done(&s, &done, true), "{tag}: finished but not done");
        } else {
            undone += 1;
            assert_eq!(s, before, "{tag}: not as before");
            ok(p, &cmd);
            assert!(same_done(&state(p), &done, true), "{tag}: again");
        }
        assert!(
            !p.join(".butler/tmp/apply.journal").exists() && keep_dirs(p) == 0,
            "{tag}"
        );
        ok(p, &["fsck"]);
    }
    println!("40 real kills: {untouched} before the change began, {undone} undone by recover, {finished} finished (record cleaned), {completed} ran to the end");
    assert!(
        undone + finished >= 5,
        "the kills rarely hit the change itself"
    );
}
