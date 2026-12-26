//! Symbolic links in the project folder (FR-31). A link is saved as its target text and written back as a link
//! with exactly those bytes. A target is only text: no command follows it, and no command writes, reads or
//! removes anything through a link inside the project (every folder above a path is checked, not only the last).
use super::*;

pub(crate) fn is_link(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink())
}

/// The target of a link, as stored. Windows: with `/`, so a version reads the same on every system.
pub(crate) fn link_bytes(p: &Path) -> Result<Vec<u8>> {
    let t = fs::read_link(p).map_err(|e| Error::io(p, e))?;
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        Ok(t.as_os_str().as_bytes().to_vec())
    }
    // shortcut: a Windows target is stored with `/`; links stored by older versions with `\\` read back as
    // changed on Windows; upgrade if that is reported
    #[cfg(not(unix))]
    Ok(t.to_string_lossy().replace('\\', "/").into_bytes())
}

/// The first folder above `dest` that is a link; only the `k.matches('/')` folders below the base are looked at.
pub(crate) fn link_above(dest: &Path, k: &str) -> Option<PathBuf> {
    dest.ancestors()
        .skip(1)
        .take(k.matches('/').count())
        .find(|a| is_link(a))
        .map(Path::to_path_buf)
}

pub(crate) fn refuse_link_above(dest: &Path, k: &str) -> Result<()> {
    match link_above(dest, k) {
        None => Ok(()),
        Some(l) => Err(Error::User(format!(
            "{k}: {} is a link, and Butler never writes, reads or removes anything through a link. Remove or rename the link, then try again. Nothing was changed",
            l.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())
        ))),
    }
}

/// What is at `dest` itself (a link is a link), or None when nothing, or when a folder above is a link.
pub(crate) fn here(dest: &Path, k: &str) -> Option<fs::Metadata> {
    if link_above(dest, k).is_some() {
        return None;
    }
    fs::symlink_metadata(dest).ok()
}

pub(crate) fn is_dir_link(p: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileTypeExt;
        fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink_dir())
    }
    #[cfg(not(windows))]
    {
        let _ = p;
        false
    }
}

/// Remove a file or a link (never a folder, never what a link points to).
pub(crate) fn remove_path(p: &Path) -> std::io::Result<()> {
    if is_dir_link(p) {
        return fs::remove_dir(p);
    }
    fs::remove_file(p)
}

/// Make the link `at` with exactly these target bytes. `dest` is where it will finally be (Windows needs to
/// know whether the target is a folder: a link to a folder has its own kind there).
pub(crate) fn make_link(at: &Path, target: &[u8], dest: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let _ = dest;
        std::os::unix::fs::symlink(std::ffi::OsStr::from_bytes(target), at)
    }
    #[cfg(windows)]
    {
        let t = PathBuf::from(String::from_utf8_lossy(target).replace('/', "\\"));
        let abs = if t.is_absolute() {
            t.clone()
        } else {
            dest.parent().map_or(t.clone(), |d| d.join(&t))
        };
        if abs.is_dir() {
            std::os::windows::fs::symlink_dir(&t, at)
        } else {
            std::os::windows::fs::symlink_file(&t, at)
        }
    }
}

/// Before a rename onto `dest`: a link to a folder cannot be replaced in one step on Windows.
pub(crate) fn clear_dir_link(dest: &Path) {
    if is_dir_link(dest) {
        let _ = fs::remove_dir(dest);
    }
}

/// Whether making a link failed because the system or the disk does not allow links (Windows without the
/// right, a FAT disk, a share) and not for another reason, such as a folder without write access.
pub(crate) fn not_allowed(e: &std::io::Error) -> bool {
    let codes: &[i32] = if cfg!(windows) {
        &[1314, 50, 1] // privilege not held, not supported, invalid function
    } else {
        &[1, 38, 45, 95] // EPERM, ENOSYS, ENOTSUP (macOS), EOPNOTSUPP
    };
    e.kind() == std::io::ErrorKind::Unsupported
        || e.raw_os_error().is_some_and(|c| codes.contains(&c))
}

/// A test says links cannot be made: unit tests per thread, `BUTLER_NO_LINKS` in a `test-hooks` build.
pub(crate) fn forbidden() -> bool {
    #[allow(unused_mut)]
    let mut no = false;
    #[cfg(test)]
    {
        no |= NO_LINKS.get();
    }
    #[cfg(feature = "test-hooks")]
    {
        no |= std::env::var_os("BUTLER_NO_LINKS").is_some();
    }
    no
}

/// Links that could not be made in this run, by project, for the one warning a command gives.
static SKIPPED: std::sync::Mutex<Vec<(PathBuf, String)>> = std::sync::Mutex::new(Vec::new());

/// The real long name of the last part of `p`, as the disk spells it, without following a link there (asks
/// Windows for the long form of the path text, in the `\\?\` form so that a path over 259 characters works).
/// None when it cannot be read.
#[cfg(windows)]
fn long_name(p: &Path) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    // `\\?\` takes no relative path, no `.` or `..` and no `/`: make the path absolute and normal first (this also
    // settles a drive-relative `C:x`), and keep the wide text as it is (a name need not be valid text)
    let abs = std::path::absolute(p).ok()?;
    let w: Vec<u16> = abs.as_os_str().encode_wide().collect();
    let pre = |t: &str| t.encode_utf16().collect::<Vec<u16>>();
    let mut wide = if w.starts_with(&pre("\\\\?\\")) {
        w
    } else if w.starts_with(&pre("\\\\")) {
        [pre("\\\\?\\UNC\\"), w[2..].to_vec()].concat()
    } else {
        [pre("\\\\?\\"), w].concat()
    };
    wide.push(0);
    let mut buf = vec![0u16; 1024];
    for _ in 0..2 {
        // SAFETY: `wide` is a NUL-terminated path, `buf` is as long as the call is told
        let n = unsafe {
            windows_sys::Win32::Storage::FileSystem::GetLongPathNameW(
                wide.as_ptr(),
                buf.as_mut_ptr(),
                buf.len() as u32,
            )
        } as usize;
        if n == 0 {
            return None;
        }
        if n > buf.len() {
            buf = vec![0u16; n + 1]; // the size that is needed, then ask again
            continue;
        }
        let long = String::from_utf16_lossy(&buf[..n]);
        return long.rsplit('\\').next().map(String::from);
    }
    None
}

/// FR-44: a stored path that is not a path inside the project: a part that is empty, `.` or `..`, a NUL, an absolute
/// path, or a first part that is `.butler` in any spelling a disk may read as the same name. Windows also reads
/// `\`, `:` (drive, stream) and a part of only dots or spaces as something else. A name that only one system
/// reads in that way (`.Butler` on Linux) is refused on every system too; an honest user loses almost nothing.
pub(crate) fn leaves_project(rel: &str) -> bool {
    let win = cfg!(windows);
    rel.is_empty()
        || rel.contains('\0')
        || (win && rel.contains(['\\', ':']))
        || rel.split('/').any(|p| {
            matches!(p, "" | "." | "..") || (win && p.trim_end_matches(['.', ' ']).is_empty())
        })
        || rel.split('/').next().is_some_and(butler_policy::butler_dir)
}

/// A plain name such as `a:b` or `a\b` may have come from Linux. Still refuse it, but distinguish
/// it from a rooted path, traversal or a spelling of `.butler`, even with mixed separators.
#[cfg(windows)]
fn windows_name_only(rel: &str) -> bool {
    let mut parts = rel.split(['/', '\\']);
    if rel.contains('\0') || parts.next().is_some_and(butler_policy::butler_dir) {
        return false;
    }
    for part in rel.split(['/', '\\']) {
        if matches!(part, "" | "." | "..") || part.ends_with(':') {
            return false;
        }
    }
    rel.contains(['\\', ':'])
}

/// The second guard of FR-34: no write or removal of a path of another version control system, whatever the plan.
/// `dest` is the place `rel` will have on disk. On Windows a part like `git~2` can be the short name of `.git`
/// (or `butler~1` of `.butler`): where such a name exists on the disk, its real long name is asked for.
pub(crate) fn refuse_reserved(dest: &Path, rel: &str) -> Result<()> {
    let shown = Repo::names_text(&[rel.to_string()]); // a stranger's name: control characters as escapes
    if leaves_project(rel) {
        #[cfg(windows)]
        if windows_name_only(rel) {
            return Err(Error::Policy(format!(
                "Windows cannot use the file name '{shown}'. Rename it on the original system and save a new version"
            )));
        }
        return Err(Error::Policy(format!(
            "'{shown}' would leave the project folder or enter .butler, the folder of Butler. Do not trust the folder, the remote or the version that holds this path"
        )));
    }
    let no = || {
        Error::Policy(format!(
            "'{shown}' is a name that Butler never writes or removes (it belongs to another version control system, such as .git, or to Butler itself). Nothing was written to it. Do not trust the remote or the version that holds this path"
        ))
    };
    if butler_policy::reserved(rel) {
        return Err(no());
    }
    #[cfg(windows)]
    {
        let mut at = dest.to_path_buf();
        for part in rel.split('/').rev() {
            let short = part
                .split('~')
                .skip(1)
                .any(|r| r.starts_with(|c: char| c.is_ascii_digit()));
            // a name with `~` and a digit that exists must tell its real name; if it cannot, it is refused
            if short && fs::symlink_metadata(&at).is_ok() {
                match long_name(&at) {
                    Some(long)
                        if !(butler_policy::reserved_name(&long)
                            || long.eq_ignore_ascii_case(DIR)) => {}
                    _ => return Err(no()),
                }
            }
            at.pop();
        }
    }
    #[cfg(not(windows))]
    let _ = dest;
    Ok(())
}

#[cfg(test)]
thread_local! {
    /// Unit tests: this thread behaves like Windows without the right to make links.
    pub(crate) static NO_LINKS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A file or a link, as a reader and its size; a link reads as its target text (never the file it points to).
pub(crate) fn work_reader(p: &Path) -> std::io::Result<(Box<dyn std::io::Read>, u64)> {
    if is_link(p) {
        let b = link_bytes(p).map_err(|e| std::io::Error::other(e.to_string()))?;
        let n = b.len() as u64;
        return Ok((Box::new(std::io::Cursor::new(b)), n));
    }
    let f = File::open(p)?;
    let n = f.metadata()?.len();
    Ok((Box::new(f), n))
}

impl Repo {
    fn skipped_file(&self) -> PathBuf {
        self.store.root.join("skipped-links")
    }

    /// Links of the project that Butler could not make on this system (paths that stay empty). Only these are
    /// left out of `status` as deleted and kept by a commit: a link the user removed is a real deletion. A list
    /// that cannot be read is an error, never "no entries" (the next commit would drop the links).
    pub(crate) fn skipped_links(&self) -> Result<HashSet<String>> {
        match fs::read_to_string(self.skipped_file()) {
            Ok(t) => Ok(t.lines().map(String::from).collect()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(HashSet::new()),
            Err(e) => Err(Error::User(format!(
                "the list of links this system could not make ({}) cannot be read ({e}). Your saved versions are safe; fix or remove that file, then try again. Nothing was changed",
                self.skipped_file().display()
            ))),
        }
    }

    pub(crate) fn save_skipped(&self, set: &HashSet<String>) -> Result<()> {
        let mut v: Vec<&String> = set.iter().collect();
        v.sort();
        let text: String = v.iter().map(|s| format!("{s}\n")).collect();
        if text.is_empty() {
            match fs::remove_file(self.skipped_file()) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    Err(Error::io(self.skipped_file(), e))
                }
                _ => Ok(()),
            }
        } else {
            atomic_write(
                &self.store.root.join("tmp"),
                &self.skipped_file(),
                text.as_bytes(),
            )
        }
    }

    /// The path `k` is something else now (a file, a folder, gone): it is no longer a link we could not make.
    /// Best effort; a list that cannot be read is reported by the commands that use it.
    pub(crate) fn forget_skipped(&self, k: &str) {
        if let Ok(mut s) = self.skipped_links() {
            if s.remove(k) {
                let _ = self.save_skipped(&s);
            }
        }
    }

    /// A link at `k` could not be made: remembered first (an error here stops before the path is freed), then
    /// kept for this command's warning.
    pub(crate) fn note_skipped(&self, k: &str, in_project: bool) -> Result<()> {
        if in_project {
            let mut s = self.skipped_links()?;
            if s.insert(k.to_string()) {
                self.save_skipped(&s)?;
            }
        }
        if let Ok(mut v) = SKIPPED.lock() {
            v.push((self.root.clone(), k.to_string()));
        }
        Ok(())
    }

    /// A command starts: no warning of an earlier command (one that failed, or whose caller never asked).
    pub(crate) fn clear_skipped(&self) {
        if let Ok(mut v) = SKIPPED.lock() {
            v.retain(|(r, _)| *r != self.root);
        }
    }

    /// The one warning for the links this command could not make (their paths stay free), or None.
    pub(crate) fn take_skipped(&self) -> Option<String> {
        let mut v = SKIPPED.lock().ok()?;
        let (mine, rest): (Vec<_>, Vec<_>) = v.drain(..).partition(|(r, _)| *r == self.root);
        *v = rest;
        let mut names: Vec<String> = mine.into_iter().map(|(_, k)| k).collect();
        names.sort();
        names.dedup();
        (!names.is_empty()).then(|| {
            format!(
                "{} symbolic link(s) could not be made, because this system or disk does not allow it (on Windows turn on Developer Mode, or run as administrator): {}. Their paths stay empty, and the links stay in your saved versions",
                names.len(),
                names.join(", ")
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> (tempfile::TempDir, Repo) {
        let t = tempfile::tempdir().unwrap();
        let (r, _) = Repo::init(t.path()).unwrap();
        r.config_set("user.name", "T", false).unwrap();
        (t, r)
    }

    /// A version made by hand (a link cannot be made on every system, but a version can always hold one).
    fn version(r: &Repo, branch: &str, files: &[(&str, &str, EntryKind)]) -> ObjectId {
        let mut n = 0;
        let flat: Vec<(String, Leaf)> = files
            .iter()
            .map(|(p, text, kind)| {
                let id = r.store_bytes_manifest(text.as_bytes(), &mut n).unwrap();
                (
                    p.to_string(),
                    Leaf {
                        kind: *kind,
                        id,
                        exec: false,
                    },
                )
            })
            .collect();
        let tree = r.build_tree(flat, &mut n).unwrap();
        let name = format!("refs/branches/{branch}");
        let tip = r.store.read_ref(&name).unwrap();
        let who = Person {
            name: "T".into(),
            email: String::new(),
        };
        let c = Commit {
            v: 1,
            tree,
            parents: tip.into_iter().collect(),
            author: who.clone(),
            committer: who,
            time: 1_700_000_000 + tip.map_or(0, |_| 60),
            tz_offset_min: 0,
            message: "v".into(),
            kind: CommitKind::Normal,
            meta: BTreeMap::new(),
            prov: None,
            sig: None,
            extra: BTreeMap::new(),
        };
        let (id, _) = r.write(TAG_COMMIT, &c).unwrap();
        r.store.update_ref(&name, tip, id, "T", "test").unwrap();
        id
    }

    /// (name, main, other): each file is (path, text or target, kind)
    type Case = (
        &'static str,
        Vec<(&'static str, &'static str, EntryKind)>,
        Vec<(&'static str, &'static str, EntryKind)>,
    );

    const F: EntryKind = EntryKind::File;
    const L: EntryKind = EntryKind::Symlink;

    fn put(d: &Path, rel: &str, text: &str) {
        let p = d.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    fn kinds(r: &Repo) -> Vec<(String, EntryKind)> {
        let h = r.head_commit().unwrap().unwrap();
        r.files_of(&h)
            .unwrap()
            .into_iter()
            .map(|(k, l)| (k, l.kind))
            .collect()
    }

    /// The system does not allow links (Windows without the right): the path stays free, status is clean, a
    /// commit keeps the stored link, and one warning says so. Both ways, for every kind of change.
    #[test]
    fn without_the_right_a_link_is_free_never_false_and_never_lost() {
        NO_LINKS.set(true);
        // (name, on main, on other)
        let cases: [Case; 4] = [
            (
                "added",
                vec![("a.txt", "a", F)],
                vec![("a.txt", "a", F), ("l", "a.txt", L)],
            ),
            (
                "file to link",
                vec![("l", "mine", F)],
                vec![("l", "a.txt", L)],
            ),
            (
                "link to file",
                vec![("l", "a.txt", L)],
                vec![("l", "theirs", F)],
            ),
            ("changed", vec![("l", "a.txt", L)], vec![("l", "b.txt", L)]),
        ];
        for (name, main, other) in cases {
            let (t, r) = repo();
            let d = t.path();
            version(&r, "main", &main);
            version(&r, "other", &other);
            // the folder of main, without a link where this system cannot hold one
            for (p, text, k) in &main {
                if *k == F {
                    put(d, p, text);
                }
            }
            // an earlier switch on this system could not make the links of main: it remembered them
            r.save_skipped(
                &main
                    .iter()
                    .filter(|(_, _, k)| *k == L)
                    .map(|(p, _, _)| p.to_string())
                    .collect(),
            )
            .unwrap();
            assert!(r.status(false).unwrap().is_clean(), "{name}: main as it is");
            let warns = r.switch("other", false, false).unwrap();
            let want_link = other.iter().any(|(_, _, k)| *k == L);
            assert_eq!(
                warns.iter().filter(|w| w.contains("symbolic link")).count(),
                usize::from(want_link),
                "{name}: one warning when a link is skipped: {warns:?}"
            );
            for (p, text, k) in &other {
                match k {
                    EntryKind::File => {
                        assert_eq!(fs::read_to_string(d.join(p)).unwrap(), *text, "{name}")
                    }
                    _ => assert!(
                        fs::symlink_metadata(d.join(p)).is_err(),
                        "{name}: {p} stays free"
                    ),
                }
            }
            assert!(r.status(false).unwrap().is_clean(), "{name}: status after");
            // a commit keeps the link that is stored
            put(d, "n.txt", "new");
            r.commit("n", false, &[]).unwrap();
            let k = kinds(&r);
            for (p, _, kind) in &other {
                assert!(
                    k.contains(&(p.to_string(), *kind)),
                    "{name}: {p} kept: {k:?}"
                );
            }
        }
        NO_LINKS.set(false);
    }

    /// A link the user deleted is a deletion; one Butler could not make is not. A folder where such a link is
    /// stored never makes a version with both `l` and `l/x`.
    #[test]
    fn only_a_link_butler_could_not_make_is_hidden() {
        NO_LINKS.set(true);
        let (t, r) = repo();
        let d = t.path();
        version(&r, "main", &[("a.txt", "a", F), ("l", "a.txt", L)]);
        put(d, "a.txt", "a");
        // never remembered: the link is absent, so it was deleted
        assert_eq!(r.status(false).unwrap().deleted, ["l"]);
        r.save_skipped(&["l".to_string()].into_iter().collect())
            .unwrap();
        assert!(r.status(false).unwrap().is_clean());
        put(d, "l/x", "in a folder");
        r.commit("folder", false, &[]).unwrap();
        let k = kinds(&r);
        assert!(
            k.contains(&("l/x".to_string(), F)) && !k.iter().any(|(p, _)| p == "l"),
            "{k:?}"
        );
        NO_LINKS.set(false);
    }

    /// FR-34 on Windows: `.git` also opens as `git~2` once `git~1` is taken, and as a hash name after four. The
    /// guard asks the disk for the real name. `.butler` is open to the same trick (`butler~1`).
    #[cfg(windows)]
    #[test]
    fn a_short_name_of_a_git_or_butler_folder_is_refused() {
        fn short_of(dir: &Path, name: &str) -> Option<String> {
            let o = std::process::Command::new("cmd")
                .args(["/C", "dir", "/x", "/a"])
                .arg(dir)
                .output()
                .ok()?;
            String::from_utf8_lossy(&o.stdout).lines().find_map(|l| {
                let w: Vec<&str> = l.split_whitespace().collect();
                // a junction line ends with `[target]`, so the name is found, not taken from the end
                let at = w.iter().position(|x| *x == name)?;
                (at >= 1 && w[at - 1].contains('~')).then(|| w[at - 1].to_string())
            })
        }
        // (names taken before `.git`, and whether `.git` is itself a junction, which a canonical path would follow)
        for (taken, junction) in [
            (vec!["g it"], false),
            (vec!["g it", "gi t", "g i t", "gi  t", "g  it"], false),
            (vec!["g it"], true),
        ] {
            let (t, r) = repo();
            for n in &taken {
                fs::create_dir(t.path().join(n)).unwrap();
            }
            if junction {
                let target = t.path().join("elsewhere");
                fs::create_dir_all(&target).unwrap();
                let made = std::process::Command::new("cmd")
                    .args(["/C", "mklink", "/J"])
                    .arg(t.path().join(".git"))
                    .arg(&target)
                    .output()
                    .is_ok_and(|o| o.status.success());
                assert!(made, "the test could not make a junction");
            } else {
                fs::create_dir_all(t.path().join(".git")).unwrap();
            }
            fs::write(t.path().join(".git/config"), "x").unwrap();
            let Some(short) = short_of(t.path(), ".git") else {
                eprintln!("NO SHORT NAMES on this drive: the 8.3 guard cannot be tested here");
                return;
            };
            eprintln!("{} names taken, .git is {short}", taken.len());
            let rel = format!("{short}/config");
            assert!(
                refuse_reserved(&t.path().join(&rel), &rel).is_err(),
                "{rel}"
            );
            let b = short_of(t.path(), ".butler").unwrap_or_else(|| "BUTLER~1".into());
            let rel = format!("{b}/config");
            assert!(
                refuse_reserved(&t.path().join(&rel), &rel).is_err(),
                "{rel}"
            );
            // a normal name with a tilde still works
            fs::create_dir(t.path().join("a~1b")).unwrap();
            assert!(refuse_reserved(&t.path().join("a~1b/x"), "a~1b/x").is_ok());
            drop(r);
        }
    }

    /// FR-34 on Windows: a stash that holds `butler~1/q.txt` (a short name of `.butler`) is refused on pop.
    #[cfg(windows)]
    #[test]
    fn a_stash_naming_a_short_name_of_butler_is_refused() {
        let (t, r) = repo();
        version(&r, "main", &[("base.txt", "base", F)]);
        put(t.path(), "base.txt", "base");
        r.switch("main", false, false).ok();
        let s = version(
            &r,
            "side",
            &[("base.txt", "base", F), ("butler~1/q.txt", "owned", F)],
        );
        r.store
            .update_ref("refs/stash/1", None, s, "T", "stash")
            .unwrap();
        let e = r.stash_pop(0, None).unwrap_err().to_string();
        assert!(e.contains("never writes or removes"), "{e}");
        assert!(!t.path().join(".butler/q.txt").exists());
    }

    /// FR-34 on Windows: in a project folder deeper than 260 characters the guard still sees through a short name.
    #[cfg(windows)]
    #[test]
    fn the_short_name_guard_works_in_a_path_over_260_characters() {
        let t = tempfile::tempdir().unwrap();
        let mut deep = t.path().to_path_buf();
        for i in 0..12 {
            deep.push(format!("segment-number-{i:02}-of-a-long-path"));
        }
        assert!(deep.to_string_lossy().len() > 300);
        fs::create_dir_all(deep.join(".butler")).unwrap();
        fs::create_dir_all(deep.join("a~1b")).unwrap();
        let rel = "BUTLER~1/x";
        let hit = refuse_reserved(&deep.join(rel), rel);
        if fs::symlink_metadata(deep.join("BUTLER~1")).is_err() {
            eprintln!("NO SHORT NAMES in this deep folder: the guard cannot be tested here");
            return;
        }
        assert!(hit.is_err(), "refused");
        assert!(refuse_reserved(&deep.join("a~1b/x"), "a~1b/x").is_ok());
    }

    /// An entry goes when the path is something else (made by hand, written as a file, removed), so it can
    /// never hide a later real deletion; an autosave keeps a link that could not be made; an unreadable list
    /// is an error and stops before a path is freed.
    #[test]
    fn the_list_of_skipped_links_never_hides_a_real_change() {
        NO_LINKS.set(true);
        let (t, r) = repo();
        let d = t.path();
        version(&r, "main", &[("a.txt", "a", F)]);
        version(&r, "other", &[("a.txt", "a", F), ("l", "a.txt", L)]);
        put(d, "a.txt", "a");
        r.switch("other", false, false).unwrap();
        assert!(r.skipped_links().unwrap().contains("l"));
        // an autosave keeps the link in its tree
        put(d, "a.txt", "changed");
        let a = r.autosave().unwrap().unwrap();
        let tree = r.files_of(&ObjectId::from_hex(&a.id).unwrap()).unwrap();
        assert_eq!(
            tree.get("l").map(|l| l.kind),
            Some(L),
            "the autosave keeps the link"
        );
        put(d, "a.txt", "a");
        // somebody makes `l` by hand (a file here): a commit drops the entry, and deleting it later shows
        put(d, "l", "by hand");
        assert!(r.status(false).unwrap().modified.contains(&"l".to_string()));
        assert!(
            r.skipped_links().unwrap().contains("l"),
            "status only reads"
        );
        r.commit("by hand", false, &[]).unwrap();
        assert!(
            !r.skipped_links().unwrap().contains("l"),
            "the commit drops it"
        );
        fs::remove_file(d.join("l")).unwrap();
        assert_eq!(
            r.status(false).unwrap().deleted,
            ["l"],
            "a real deletion is shown"
        );
        // a list that cannot be read: an error, not "no entries"
        fs::create_dir(r.skipped_file()).unwrap();
        let e = r.status(false).unwrap_err().to_string();
        assert!(
            e.contains("cannot be read") && e.contains("Nothing was changed"),
            "{e}"
        );
        fs::remove_dir(r.skipped_file()).unwrap();
        NO_LINKS.set(false);
    }

    #[test]
    fn without_the_right_restore_frees_the_path_and_warns_once() {
        NO_LINKS.set(true);
        let (t, r) = repo();
        let d = t.path();
        version(&r, "main", &[("l", "x", F), ("a.txt", "a", F)]);
        version(
            &r,
            "other",
            &[("l", "a.txt", L), ("a.txt", "a", F), ("m", "b.txt", L)],
        );
        put(d, "l", "x");
        put(d, "a.txt", "a");
        let (done, warns) = r
            .restore(&["l".into(), "m".into()], Some("other"), None, true)
            .unwrap();
        assert_eq!(done.len(), 2);
        assert_eq!(warns.len(), 1, "{warns:?}");
        assert!(
            fs::symlink_metadata(d.join("l")).is_err(),
            "no file of another version is left"
        );
        NO_LINKS.set(false);
    }

    #[test]
    fn a_folder_above_a_path_is_never_a_link() {
        let (t, _r) = repo();
        let d = t.path();
        fs::create_dir(d.join("real")).unwrap();
        fs::write(d.join("real/f"), "x").unwrap();
        assert!(link_above(&d.join("real/f"), "real/f").is_none());
        // a link is made with the exact bytes, never followed
        if make_link(&d.join("lnk"), b"real", &d.join("lnk")).is_ok() {
            assert_eq!(link_bytes(&d.join("lnk")).unwrap(), b"real");
            assert!(link_above(&d.join("lnk/f"), "lnk/f").is_some());
            assert!(refuse_link_above(&d.join("lnk/f"), "lnk/f").is_err());
            assert!(
                here(&d.join("lnk/f"), "lnk/f").is_none(),
                "not looked at through the link"
            );
            assert!(here(&d.join("lnk"), "lnk").is_some_and(|m| m.file_type().is_symlink()));
            remove_path(&d.join("lnk")).unwrap();
            assert!(
                fs::symlink_metadata(d.join("real/f")).is_ok(),
                "the target is untouched"
            );
        }
    }
}
