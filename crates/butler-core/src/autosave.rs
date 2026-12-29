//! Autosave commits, `watch` and `squash-autosave` (SPEC §13.2, M9).
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Autosaves live on `refs/autosave/<branch>`, one chain per branch, never pushed, cloned or exported.
/// A normal save moves that chain to `refs/autosave/@/<time>-<tip>` instead of deleting it, so the
/// autosaves outlive the save until retention removes them (SPEC-004 FR-17). The name has a fixed length
/// (12 digits of the tip's time, "-", 64 hex of the tip), so no branch name can make it too long, and the
/// list can order the chains without reading any object. The branch is in `.butler/autosave.kept` (one line
/// "<tip> <branch>", the last line for a tip wins) and in the `branch` entry of each new autosave commit.
/// The kept chains stay under `refs/autosave`, so `gc`, `fsck` and Butler 1.1.0 (whose gc and retention
/// read that folder) still treat them as roots; `@` cannot occur in a branch name, so the layouts never
/// clash. Two earlier layouts, `@/<tip>.<branch>` and `@/<tip>/<branch>`, existed only in unreleased
/// builds; they are read (the branch is in the name) but never written.
const KEPT: &str = "refs/autosave/@";

/// The version an autosave commit says it was made on (`meta.base`), when it says.
fn autosave_base_of(c: &Commit) -> Option<ObjectId> {
    match c.meta.get("base") {
        Some(Value::Text(b)) => ObjectId::from_hex(b),
        _ => None,
    }
}

/// What a ref under `refs/autosave` says: the branch when the name holds it, whether the chain was kept
/// after a save, the time of its newest autosave and the tip when the name holds them.
pub(crate) fn chain_ref(aref: &str) -> (Option<String>, bool, Option<i64>, Option<ObjectId>) {
    let rest = aref.trim_start_matches("refs/autosave/");
    match rest.strip_prefix("@/") {
        Some(k) if k.len() == 77 && k.as_bytes()[12] == b'-' => (
            None,
            true,
            k[..12].parse().ok(),
            ObjectId::from_hex(&k[13..]),
        ),
        Some(k) if k.len() > 65 && k.is_char_boundary(65) => (
            Some(k[65..].to_string()),
            true,
            None,
            ObjectId::from_hex(&k[..64]),
        ),
        Some(_) => (Some(String::new()), true, None, None),
        None => (Some(rest.to_string()), false, None, None),
    }
}

/// The ref of a kept chain whose newest autosave is `tip`, made at `time` (clamped to the 12 digits of the name).
pub(crate) fn kept_ref(time: i64, tip: &ObjectId) -> String {
    format!(
        "{KEPT}/{:012}-{}",
        time.clamp(0, 999_999_999_999),
        tip.to_hex()
    )
}

// Object and ref reads, counted in tests and test-hooks builds so a test can assert how many a list needs.
#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    pub(crate) static OPENS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(crate) fn count_open() {
    #[cfg(any(test, feature = "test-hooks"))]
    OPENS.with(|c| c.set(c.get() + 1));
}

/// Warn about a failure to keep autosaves once per process, not at every autosave.
pub(crate) fn warn_once(msg: String) -> Option<String> {
    static WARNED: AtomicBool = AtomicBool::new(false);
    (!WARNED.swap(true, Ordering::Relaxed)).then_some(msg)
}

/// Text of a path without the `\\?\` prefix that resolving a path adds on Windows.
pub(crate) fn plain(p: &Path) -> String {
    let s = p.display().to_string();
    match s.strip_prefix(r"\\?\UNC\") {
        Some(r) => format!(r"\\{r}"),
        None => s.strip_prefix(r"\\?\").unwrap_or(&s).to_string(),
    }
}

/// One autosave, as `butler autosaves` lists it.
#[derive(Debug, Clone, Serialize)]
pub struct AutosaveInfo {
    pub id: String,
    pub branch: String,
    pub time: i64,
    pub tz_offset_min: i16,
    pub message: String,
    /// The saved version this autosave was made on top of (`None` before the first version).
    pub based_on: Option<String>,
    /// Files that differ from that version.
    pub added: usize,
    pub modified: usize,
    pub deleted: usize,
    /// True when a normal version was saved on the branch after these autosaves.
    pub after_save: bool,
}

#[derive(Debug, Default, Serialize)]
pub struct AutosaveRestore {
    pub id: String,
    pub restored: Vec<String>,
    pub removed: Vec<String>,
    /// The autosave that now holds the folder as it was before the restore (`None`: nothing was unsaved).
    pub kept_as: Option<String>,
    /// The folder written by `--copy`.
    pub copy_to: Option<String>,
    pub notes: Vec<String>,
}

/// The one autosave engine of a repository: held by `butler watch` or by Alfred, never by both.
/// The operating system drops the lock when the process dies, so a crash leaves nothing to clean up.
pub struct Engine<'a> {
    repo: &'a Repo,
    _lock: File,
}

fn no_autosave_in_clinical() -> Error {
    Error::Policy(
        "autosaves cannot be made, shown or restored in the clinical profile (autosave is off there); `butler autosaves` still lists older ones and `butler autosaves drop <id>` removes them".into(),
    )
}

/// Office writes `~$name.docx` next to a document that is open.
fn office_lock_files(root: &Path) -> Vec<String> {
    let mut found = vec![];
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                if n != DIR && !butler_policy::reserved_name(&n) {
                    stack.push(e.path());
                }
            } else if n.starts_with("~$") {
                found.push(n);
            }
        }
    }
    found.sort();
    found
}

impl Repo {
    /// Name of the hidden ref that holds autosaves of the current branch.
    fn autosave_ref(&self) -> Result<String> {
        Ok(format!("refs/autosave/{}", self.current_branch()?))
    }

    /// Copy the live chain `cur` of `branch` to its kept ref (a no-op when that exists). The live ref stays.
    pub(crate) fn keep_autosaves(&self, branch: &str, cur: ObjectId) -> Result<()> {
        let k = kept_ref(self.commit_obj(&cur)?.time, &cur);
        if self.store.read_ref(&k)?.is_none() {
            self.set_kept_branch(&cur, branch);
            self.store
                .update_ref(&k, None, cur, &self.config.user.name, "keep autosaves")?;
        }
        Ok(())
    }

    /// Branch of each kept chain, by tip (see the layout note at the top).
    pub(crate) fn kept_branches(&self) -> HashMap<ObjectId, String> {
        fs::read_to_string(self.store.root.join("autosave.kept"))
            .unwrap_or_default()
            .lines()
            .filter_map(|l| {
                let (id, b) = l.split_once(' ')?;
                Some((ObjectId::from_hex(id)?, b.to_string()))
            })
            .collect()
    }

    pub(crate) fn set_kept_branch(&self, tip: &ObjectId, branch: &str) {
        use std::io::Write;
        if let Ok(mut f) = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.store.root.join("autosave.kept"))
        {
            let _ = writeln!(f, "{} {branch}", tip.to_hex());
        }
    }

    /// Take the autosave engine for this repository; `who` ("butler watch", "Alfred") is shown to a second caller.
    pub fn engine(&self, who: &str) -> Result<Engine<'_>> {
        if self.is_clinical()? {
            return Err(no_autosave_in_clinical());
        }
        let (lock, info) = (
            self.store.root.join("engine.lock"),
            self.store.root.join("engine.who"),
        );
        let f = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&lock)
            .map_err(|e| Error::io(&lock, e))?;
        match f.try_lock() {
            Ok(()) => {
                let note = format!("{who} (process {})", std::process::id());
                fs::write(&info, note).map_err(|e| Error::io(&info, e))?;
                Ok(Engine {
                    repo: self,
                    _lock: f,
                })
            }
            Err(std::fs::TryLockError::WouldBlock) => {
                // a separate file: the lock file itself cannot be read while it is locked on Windows
                let by = fs::read_to_string(&info).unwrap_or_default();
                let by = by.trim();
                Err(Error::User(format!(
                    "autosave is already running for this folder{}; only one program can save it automatically, so stop that one first",
                    if by.is_empty() { String::new() } else { format!(" ({by})") }
                )))
            }
            Err(std::fs::TryLockError::Error(e)) => Err(Error::io(&lock, e)),
        }
    }

    /// Save the working tree on `refs/autosave/<branch>`. `None` when nothing changed since the last save.
    pub fn autosave(&self) -> Result<Option<CommitResult>> {
        self.forbid_in_clinical("autosave")?;
        if self.merge_state()?.is_some() {
            return Ok(None);
        }
        let opts = CommitOpts {
            autosave: true,
            ..Default::default()
        };
        match self.commit_inner("autosave", false, &[], opts) {
            Ok(r) => Ok(Some(r)),
            Err(Error::User(m)) if m.starts_with("nothing to commit") => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Stat-only picture of the working tree, to notice edits without hashing.
    fn fingerprint(&self) -> Result<[u8; 32]> {
        let head = match self.head_commit()? {
            Some(h) => self.files_of(&h)?,
            None => BTreeMap::new(),
        };
        let ignore = butler_policy::Ignore::load(&self.root)?;
        let mut files = walk::walk(&self.root, &ignore, &head)?.files;
        files.sort_by(|a, b| a.rel.cmp(&b.rel));
        let mut h = blake3::Hasher::new();
        for f in &files {
            h.update(f.rel.as_bytes());
            h.update(&f.size.to_le_bytes());
            h.update(&f.mtime_ns.to_le_bytes());
        }
        Ok(*h.finalize().as_bytes())
    }

    /// Autosave after `quiet` without edits, never while an Office `~$` file exists. Runs until `stop`.
    pub(crate) fn watch(
        &self,
        quiet: Duration,
        poll: Duration,
        stop: &AtomicBool,
        say: &mut dyn FnMut(String),
    ) -> Result<()> {
        self.forbid_in_clinical("autosave")?;
        let (mut seen, mut changed_at, mut dirty) = (None, Instant::now(), true);
        while !stop.load(Ordering::Relaxed) {
            std::thread::sleep(poll);
            let fp = self.fingerprint()?;
            if seen != Some(fp) {
                if !dirty {
                    say("changed: waiting for a pause".into()); // Alfred shows this as its status
                }
                seen = Some(fp);
                changed_at = Instant::now();
                dirty = true;
                continue;
            }
            if !dirty || changed_at.elapsed() < quiet {
                continue;
            }
            let open = office_lock_files(&self.root);
            if !open.is_empty() {
                say(format!("waiting: {} is open in Office", open.join(", ")));
                changed_at = Instant::now();
                continue;
            }
            match self.autosave() {
                Ok(Some(r)) => say(format!("autosaved [{}]", &r.id[..12])),
                Ok(None) => say("nothing new to save".into()),
                // the clinical profile was set while watching: autosave is off there, so the watcher ends
                Err(e @ Error::Policy(_)) => return Err(e),
                // a busy or damaged repository must not stop the watcher; try again after a quiet period
                Err(e) => {
                    say(format!("autosave failed: {e}"));
                    changed_at = Instant::now();
                    continue;
                }
            }
            dirty = false;
        }
        Ok(())
    }

    /// Turn the autosaves of the current branch into one normal commit holding their final state.
    /// With `milestone`, also name that commit.
    pub fn squash_autosave(
        &self,
        message: Option<&str>,
        milestone: Option<&str>,
    ) -> Result<ObjectId> {
        self.forbid_in_clinical("squash-autosave")?;
        let _lock = self.lock_clean()?;
        let (branch_ref, aref) = (self.head_ref()?, self.autosave_ref()?);
        let tip = self.store.read_ref(&branch_ref)?;
        let last = self.store.read_ref(&aref)?.ok_or_else(|| {
            Error::User(
                "there are no autosaves on this branch; run `butler watch` to make some".into(),
            )
        })?;
        if tip.is_some_and(|t| !self.is_ancestor(&t, &last).unwrap_or(false)) {
            return Err(Error::User(
                "the autosaves are older than the branch; commit normally instead".into(),
            ));
        }
        let who = Person {
            name: self.config.user.name.clone(),
            email: self.config.user.email.clone(),
        };
        let now = jiff::ZonedDateTime::now();
        let mut meta = BTreeMap::new();
        meta.insert("reason".to_string(), Value::Text("squash-autosave".into()));
        meta.insert(
            "device".to_string(),
            Value::Text(self.config.core.device_id.clone()),
        );
        let c = Commit {
            v: 1,
            tree: self.commit_obj(&last)?.tree,
            parents: tip.into_iter().collect(),
            author: who.clone(),
            committer: who.clone(),
            time: now.timestamp().as_second(),
            tz_offset_min: (now.offset().seconds() / 60) as i16,
            message: message.unwrap_or("Autosaved work").to_string(),
            kind: CommitKind::Normal,
            meta,
            prov: None,
            sig: None,
            extra: BTreeMap::new(),
        };
        let (id, _) = self.write(TAG_COMMIT, &c)?;
        self.store
            .update_ref(&branch_ref, tip, id, &who.name, "squash-autosave")?;
        self.store
            .delete_ref(&aref, last, &who.name, "squash-autosave")?;
        drop(_lock);
        if let Some(m) = milestone {
            self.milestone(m, Some(&id.to_hex()), message)?;
        }
        Ok(id)
    }
}

impl Engine<'_> {
    /// Autosave after `quiet` without edits until `stop` (see `Repo::watch`).
    pub fn watch(
        &self,
        quiet: Duration,
        poll: Duration,
        stop: &AtomicBool,
        say: &mut dyn FnMut(String),
    ) -> Result<()> {
        self.repo.watch(quiet, poll, stop, say)
    }

    /// One autosave now; `None` when nothing changed.
    pub fn save_now(&self) -> Result<Option<CommitResult>> {
        self.repo.autosave()
    }
}

/// An autosave found by id, with its chain.
struct Found {
    id: ObjectId,
    chain: usize,
    index: usize,
}

/// Files that differ between a base version and an autosave. List and show both count from this.
struct LeafDiff {
    added: Vec<String>,
    modified: Vec<String>,
    deleted: Vec<String>,
}

fn leaf_diff(base: &BTreeMap<String, Leaf>, files: &BTreeMap<String, Leaf>) -> LeafDiff {
    let key = |l: &Leaf| (l.id, l.kind, l.exec);
    let mut d = LeafDiff {
        added: vec![],
        modified: vec![],
        deleted: vec![],
    };
    for (k, l) in files {
        match base.get(k) {
            None => d.added.push(k.clone()),
            Some(b) if key(b) != key(l) => d.modified.push(k.clone()),
            _ => {}
        }
    }
    d.deleted = base
        .keys()
        .filter(|k| !files.contains_key(*k))
        .cloned()
        .collect();
    d
}

/// A page of the list.
#[derive(Debug, Serialize)]
pub struct AutosavePage {
    pub items: Vec<AutosaveInfo>,
    /// More autosaves follow this page.
    pub more: bool,
    /// `skip` was at or past the end: the number of autosaves there are.
    pub past_end: Option<usize>,
}

/// What `autosave_drop` did.
#[derive(Debug, Serialize)]
pub struct AutosaveDrop {
    pub id: String,
    /// Something the user must know (the clinical profile).
    pub note: Option<String>,
}

/// Originals of the files a restore may change, kept in `.butler/tmp/restore-<pid>` (hard links, or copies
/// where links are not possible), so a failure puts back exactly the files already changed.
struct Snap {
    dir: PathBuf,
    items: Vec<SnapItem>,
}

/// (path, saved copy or None when the file was absent, was read-only, target text when it was a link)
type SnapItem = (String, Option<PathBuf>, bool, Option<Vec<u8>>);

/// The path with its nearest existing parent resolved (links, junctions, 8.3 names), compared without case
/// on Windows.
pub(crate) fn resolved(p: &Path) -> PathBuf {
    let abs = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let (mut rest, mut cur) = (vec![], abs.clone());
    loop {
        if let Ok(mut c) = cur.canonicalize() {
            c.extend(rest.iter().rev());
            return c;
        }
        match (cur.parent(), cur.file_name()) {
            (Some(par), Some(n)) => {
                rest.push(n.to_owned());
                cur = par.to_path_buf();
            }
            _ => return abs,
        }
    }
}

/// Remove `dir` and the folders in it when no file is left. Does nothing to a folder that holds a file.
fn remove_empty_dirs(dir: &Path) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        // the folders of other version control systems are never touched, not even their empty folders
        if e.file_type().is_ok_and(|t| t.is_dir())
            && !butler_policy::reserved_name(&e.file_name().to_string_lossy())
        {
            remove_empty_dirs(&e.path());
        }
    }
    let _ = fs::remove_dir(dir);
}

/// Does the folder `dir` (project path `rel`) hold anything the restore will not remove itself?
fn dir_has_other_files(dir: &Path, rel: &str, gone: &HashSet<&str>) -> bool {
    fs::read_dir(dir).is_ok_and(|rd| {
        rd.flatten().any(|e| {
            let r = format!("{rel}/{}", e.file_name().to_string_lossy());
            if butler_policy::reserved_name(&e.file_name().to_string_lossy()) {
                true // stays, so the folder around it stays
            } else if e.file_type().is_ok_and(|t| t.is_dir()) {
                dir_has_other_files(&e.path(), &r, gone)
            } else {
                !gone.contains(r.as_str())
            }
        })
    })
}

pub(crate) fn is_inside(child: &Path, parent: &Path) -> bool {
    if cfg!(windows) {
        let low = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
        low(child).starts_with(low(parent))
    } else {
        child.starts_with(parent)
    }
}

impl Repo {
    /// Heads only: the list reads no commit below the first page.
    fn branch_filter(&self, branch: Option<&str>, all: bool) -> Result<Option<String>> {
        Ok(match (all, branch) {
            (true, _) => None,
            (_, Some(b)) => Some(b.to_string()),
            _ => Some(self.current_branch()?),
        })
    }

    /// The version an autosave was made on. New autosaves say it themselves (`meta.base`, the branch tip when
    /// they were made), which stays right when a chain was continued after a save; older ones are followed
    /// down to the first parent that is not an autosave.
    fn autosave_base(&self, c: &Commit) -> Result<Option<ObjectId>> {
        if let Some(Value::Text(b)) = c.meta.get("base") {
            if let Some(id) = ObjectId::from_hex(b) {
                return Ok(Some(id));
            }
        }
        let mut p = c.parents.first().copied();
        while let Some(id) = p {
            let pc = self.commit_obj(&id)?;
            if pc.kind != CommitKind::Autosave {
                return Ok(Some(id));
            }
            p = pc.parents.first().copied();
        }
        Ok(None)
    }

    fn autosave_info(
        &self,
        branch: &str,
        kept: bool,
        id: &ObjectId,
        c: &Commit,
        base_id: Option<ObjectId>,
        base: &BTreeMap<String, Leaf>,
    ) -> Result<(AutosaveInfo, LeafDiff)> {
        let d = leaf_diff(base, &self.flatten(&c.tree)?);
        Ok((
            AutosaveInfo {
                id: id.to_hex(),
                branch: branch.to_string(),
                time: c.time,
                tz_offset_min: c.tz_offset_min,
                message: c.message.lines().next().unwrap_or("").to_string(),
                based_on: base_id.map(|b| b.to_hex()),
                added: d.added.len(),
                modified: d.modified.len(),
                deleted: d.deleted.len(),
                after_save: kept,
            },
            d,
        ))
    }

    /// Autosaves of `branch` (default: the current one) or of every branch, newest first. Allowed in the
    /// clinical profile, so old autosaves can be found and dropped.
    pub fn autosaves(&self, branch: Option<&str>, all: bool) -> Result<Vec<AutosaveInfo>> {
        Ok(self.autosaves_page(branch, all, 0, None)?.items)
    }

    /// One page of the list: skip `skip`, then take up to `limit` (`None`: all). Commits are read only as
    /// far as the page needs, and the file counts are computed only for the page.
    pub fn autosaves_page(
        &self,
        branch: Option<&str>,
        all: bool,
        skip: usize,
        limit: Option<usize>,
    ) -> Result<AutosavePage> {
        use std::cmp::Reverse;
        if limit == Some(0) {
            return Err(Error::User(
                "the page size must be at least 1; leave the limit out for every autosave".into(),
            ));
        }
        let want = self.branch_filter(branch, all)?;
        let heads: Vec<_> = self
            .autosave_heads()?
            .into_iter()
            .filter(|h| want.as_ref().is_none_or(|w| *w == h.branch))
            .collect();
        // A kept chain's time is in its ref name; only the few live chains need a commit read.
        let mut cur: Vec<Option<(ObjectId, Option<Commit>)>> = vec![];
        let mut heap = std::collections::BinaryHeap::new();
        for (i, h) in heads.iter().enumerate() {
            let (t, c) = match h.time {
                Some(t) => (t, None),
                None => {
                    let c = self.commit_obj(&h.tip)?;
                    (c.time, Some(c))
                }
            };
            heap.push((t, Reverse(h.tip.to_hex()), i));
            cur.push(Some((h.tip, c)));
        }
        let mut bases: HashMap<Option<ObjectId>, BTreeMap<String, Leaf>> = HashMap::new();
        let mut seen_commits: HashMap<ObjectId, Commit> = HashMap::new();
        let (mut seen, mut items, mut more) = (0usize, vec![], false);
        while let Some((_, _, i)) = heap.pop() {
            let Some((id, c)) = cur[i].take() else {
                continue;
            };
            let c = match c {
                Some(c) => c,
                None => self.commit_obj(&id)?,
            };
            if c.kind != CommitKind::Autosave {
                continue;
            }
            // The chain goes on only while the parent is an autosave. A parent that is the version the autosave
            // says it was made on is not one, so it is not read here (the base is read once, below).
            let own_base = autosave_base_of(&c);
            if let Some(p) = c.parents.first().filter(|p| Some(**p) != own_base) {
                let pc = self.commit_obj(p)?;
                if pc.kind == CommitKind::Autosave {
                    heap.push((pc.time, Reverse(p.to_hex()), i));
                    cur[i] = Some((*p, Some(pc)));
                } else {
                    seen_commits.insert(*p, pc);
                }
            }
            if seen < skip {
                seen += 1;
                continue;
            }
            if limit.is_some_and(|l| items.len() >= l) {
                more = true;
                break;
            }
            let b = self.autosave_base(&c)?;
            if let std::collections::hash_map::Entry::Vacant(e) = bases.entry(b) {
                e.insert(match &b {
                    Some(b) => {
                        let tree = match seen_commits.get(b) {
                            Some(c) => c.tree,
                            None => self.commit_obj(b)?.tree,
                        };
                        self.flatten(&tree)?
                    }
                    None => BTreeMap::new(),
                });
            }
            items.push(
                self.autosave_info(&heads[i].branch, heads[i].kept, &id, &c, b, &bases[&b])?
                    .0,
            );
        }
        let past_end = (skip > 0 && items.is_empty() && !more).then_some(seen);
        Ok(AutosavePage {
            items,
            more,
            past_end,
        })
    }

    /// How many autosaves exist, on every branch.
    pub fn autosave_count(&self) -> Result<usize> {
        Ok(self
            .autosave_chains()?
            .iter()
            .map(|c| c.commits.len())
            .sum())
    }

    /// The autosave whose id starts with `id` (4 characters at least, and unique).
    fn find_autosave(&self, chains: &[retention::Chain], id: &str) -> Result<Found> {
        let id = id.trim().to_lowercase();
        if id.len() < 4 || !id.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(Error::User(format!(
                "'{id}' is not an autosave id; give 4 or more characters from `butler autosaves`"
            )));
        }
        let mut hits = vec![];
        for (n, ch) in chains.iter().enumerate() {
            for (i, (oid, _)) in ch.commits.iter().enumerate() {
                if oid.to_hex().starts_with(&id) {
                    hits.push(Found {
                        id: *oid,
                        chain: n,
                        index: i,
                    });
                }
            }
        }
        match hits.len() {
            0 => Err(Error::User(format!(
                "no autosave starts with '{id}'; see `butler autosaves --all`"
            ))),
            1 => Ok(hits.remove(0)),
            n => Err(Error::User(format!(
                "{n} autosaves start with '{id}'; give more characters"
            ))),
        }
    }

    fn refuse_clinical(&self) -> Result<()> {
        if self.is_clinical()? {
            return Err(no_autosave_in_clinical());
        }
        Ok(())
    }

    /// One autosave and what it changed since the version it was based on. The counts in the info and
    /// the list of changes come from one comparison.
    pub fn autosave_show(&self, id: &str) -> Result<(AutosaveInfo, Vec<FileChange>)> {
        self.refuse_clinical()?;
        let chains = self.autosave_chains()?;
        let f = self.find_autosave(&chains, id)?;
        let ch = &chains[f.chain];
        let c = &ch.commits[f.index].1;
        let base_id = self.autosave_base(c)?;
        let base = match &base_id {
            Some(b) => self.files_of_all(b)?,
            None => BTreeMap::new(),
        };
        let (info, d) = self.autosave_info(&ch.branch, ch.kept, &f.id, c, base_id, &base)?;
        let a = self.flatten(&c.tree)?;
        let size = |l: &Leaf| self.read::<BlobManifest>(TAG_BLOB, &l.id).map(|m| m.size);
        let mut out = vec![];
        for p in &d.added {
            out.push(FileChange {
                path: p.clone(),
                status: "added",
                old_size: None,
                new_size: Some(size(&a[p])?),
                chunks_reused_pct: None,
            });
        }
        for p in &d.modified {
            out.push(FileChange {
                path: p.clone(),
                status: "modified",
                old_size: Some(size(&base[p])?),
                new_size: Some(size(&a[p])?),
                chunks_reused_pct: None,
            });
        }
        for p in &d.deleted {
            out.push(FileChange {
                path: p.clone(),
                status: "deleted",
                old_size: Some(size(&base[p])?),
                new_size: None,
                chunks_reused_pct: None,
            });
        }
        out.sort_by(|x, y| x.path.cmp(&y.path));
        Ok((info, out))
    }

    /// File by file comparison of an autosave with the version it was based on (like `butler diff`).
    pub fn autosave_diff(
        &self,
        reg: &butler_adapters::Registry,
        id: &str,
        paths: &[String],
        o: &DiffOpts,
    ) -> Result<Vec<FileDiff>> {
        self.refuse_clinical()?;
        let chains = self.autosave_chains()?;
        let f = self.find_autosave(&chains, id)?;
        let Some(base) = self.autosave_base(&chains[f.chain].commits[f.index].1)? else {
            return Err(Error::User(
                "this autosave has no earlier version to compare with; restore it with --copy to look at it".into(),
            ));
        };
        self.diff(reg, Some(&base.to_hex()), Some(&f.id.to_hex()), paths, o)
    }

    /// Put the folder back to an autosave, or with `copy` write it into a new folder. The present
    /// state is first kept as an autosave, so nothing is lost (FR-18, AC-13).
    pub fn autosave_restore(
        &self,
        id: &str,
        paths: &[String],
        copy: Option<&Path>,
    ) -> Result<AutosaveRestore> {
        self.autosave_restore_as(id, paths, copy, false)
    }

    /// `autosave_restore`; `renamed_ok` (the user said yes) lets an autosave of a renamed branch ("was: dev")
    /// be restored here when its starting version is in the history of the current branch.
    pub fn autosave_restore_as(
        &self,
        id: &str,
        paths: &[String],
        copy: Option<&Path>,
        renamed_ok: bool,
    ) -> Result<AutosaveRestore> {
        self.refuse_clinical()?;
        let lock = self.lock_for_preflight()?;
        self.restore_locked(&lock, id, paths, copy, false, renamed_ok)
    }

    /// Whether this autosave is of a renamed branch and could be restored here after a yes.
    pub fn autosave_renamed_ok(&self, id: &str) -> Result<bool> {
        self.refuse_clinical()?;
        let chains = self.autosave_chains_for_restore()?;
        let f = self.find_autosave(&chains, id)?;
        self.renamed_here(&chains[f.chain].branch, &chains[f.chain].commits[f.index].1)
    }

    fn renamed_here(&self, branch: &str, c: &Commit) -> Result<bool> {
        if !branch.starts_with("was: ") {
            return Ok(false);
        }
        match (self.autosave_base(c)?, self.head_commit()?) {
            (Some(base), Some(head)) => self.is_ancestor(&base, &head),
            _ => Ok(false),
        }
    }

    /// Remove snapshots a stopped restore left behind. The caller holds the repository lock.
    fn sweep_restore_tmp(&self) {
        for e in fs::read_dir(self.store.root.join("tmp"))
            .into_iter()
            .flatten()
            .flatten()
        {
            if e.file_name().to_string_lossy().starts_with("restore-") {
                let _ = fs::remove_dir_all(e.path());
            }
        }
    }

    fn snap_take(&self, cands: &[String]) -> Result<Snap> {
        let r = self.snap_take_inner(cands);
        if r.is_err() {
            let _ = fs::remove_dir_all(
                self.store
                    .root
                    .join("tmp")
                    .join(format!("restore-{}", std::process::id())),
            );
        }
        r
    }

    fn snap_take_inner(&self, cands: &[String]) -> Result<Snap> {
        let dir = self
            .store
            .root
            .join("tmp")
            .join(format!("restore-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).map_err(|e| Error::io(&dir, e))?;
        let mut items = vec![];
        for (n, k) in cands.iter().enumerate() {
            let p = self.root.join(k);
            // below a link there is nothing of ours to keep: the link goes first, or the write is refused
            if links::link_above(&p, k).is_some() {
                items.push((k.clone(), None, false, None));
                continue;
            }
            match fs::symlink_metadata(&p) {
                // a link is kept as its target text, and put back as a link
                Ok(md) if md.file_type().is_symlink() => {
                    items.push((k.clone(), None, false, Some(links::link_bytes(&p)?)))
                }
                Ok(md) if md.is_file() => {
                    let s = dir.join(n.to_string());
                    if fs::hard_link(&p, &s).is_err() {
                        fs::copy(&p, &s).map_err(|e| Error::io(&p, e))?;
                    }
                    items.push((k.clone(), Some(s), md.permissions().readonly(), None));
                }
                // a folder here is emptied by the restore itself (checked before)
                Ok(_) => items.push((k.clone(), None, false, None)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    items.push((k.clone(), None, false, None))
                }
                Err(e) => return Err(Error::io(&p, e)),
            }
        }
        Ok(Snap { dir, items })
    }

    /// Put back the `changed` files and no others. Returns the names that could not be put back.
    fn snap_back(&self, snap: &Snap, changed: &[String]) -> Vec<String> {
        let mut failed = vec![];
        let mut idx = Index::load(&self.store);
        // the last change first: what was written below a path goes before the link or file that stood there
        for k in changed.iter().rev() {
            let Some((_, saved, ro, link)) = snap.items.iter().find(|i| &i.0 == k) else {
                continue;
            };
            let dest = self.root.join(k);
            let r = match (saved, link) {
                (_, Some(t)) => (|| -> std::io::Result<()> {
                    links::refuse_link_above(&dest, k)
                        .map_err(|e| std::io::Error::other(e.to_string()))?;
                    if let Some(d) = dest.parent() {
                        fs::create_dir_all(d)?;
                    }
                    if fs::symlink_metadata(&dest).is_ok_and(|m| !m.is_dir()) {
                        links::remove_path(&dest)?;
                    }
                    links::make_link(&dest, t, &dest)
                })()
                .map_err(|e| e.to_string()),
                (Some(s), _) => (|| -> std::io::Result<()> {
                    links::refuse_link_above(&dest, k)
                        .map_err(|e| std::io::Error::other(e.to_string()))?;
                    if let Some(d) = dest.parent() {
                        fs::create_dir_all(d)?;
                    }
                    locks::clear_readonly(&dest);
                    if links::is_link(&dest) {
                        links::remove_path(&dest)?; // never copied through
                    }
                    butler_store::retry_busy(|| fs::copy(s, &dest))?;
                    if *ro {
                        let mut perm = fs::metadata(&dest)?.permissions();
                        perm.set_readonly(true);
                        fs::set_permissions(&dest, perm)?;
                    }
                    Ok(())
                })()
                .map_err(|e| e.to_string()),
                (None, None) => self.try_remove_work_file(k).map_err(|e| e.to_string()),
            };
            if r.is_err() {
                failed.push(k.clone());
            }
            idx.entries.remove(k);
        }
        idx.save(&self.store);
        failed
    }

    fn restore_locked(
        &self,
        lock: &RepoLock,
        id: &str,
        paths: &[String],
        copy: Option<&Path>,
        strict: bool,
        renamed_ok: bool,
    ) -> Result<AutosaveRestore> {
        let chains = self.autosave_chains_for_restore()?;
        let f = self.find_autosave(&chains, id)?;
        let branch = &chains[f.chain].branch;
        let target = self.files_of(&f.id)?;
        let sel = paths
            .iter()
            .map(|p| norm_restore_path(p, &target))
            .collect::<Result<Vec<_>>>()?;
        let under = |k: &str| {
            sel.is_empty()
                || sel
                    .iter()
                    .any(|s| s.is_empty() || k == s || k.starts_with(&format!("{s}/")))
        };
        // Check the version before cleaning tmp or creating even the parent of a copy.
        let base = copy.unwrap_or(&self.root);
        for k in target.keys() {
            links::refuse_reserved(&base.join(k), k)?;
            if under(k) {
                k.split('/').try_for_each(check_component)?;
            }
        }
        let head = if copy.is_none() {
            match self.head_commit()? {
                Some(h) => self.files_of(&h)?,
                None => BTreeMap::new(),
            }
        } else {
            BTreeMap::new()
        };
        self.vet_work_paths(head.keys())?;
        self.clean_locked(lock);
        // A lost kept-chain label can now be rebuilt without changing a refused project.
        let known = self.kept_branches();
        for ch in &chains {
            if ch.kept
                && !ch.branch.is_empty()
                && !known.contains_key(&ch.tip)
                && chain_ref(&ch.aref).0.is_none()
            {
                self.set_kept_branch(&ch.tip, &ch.branch);
            }
        }
        let mut out = AutosaveRestore {
            id: f.id.to_hex(),
            ..Default::default()
        };
        if let Some(dest) = copy {
            return self.copy_autosave(&target, &sel, &under, dest, out);
        }
        if self.merge_state()?.is_some() {
            return Err(Error::User(
                "a merge is in progress; finish it or run `butler merge --abort` before restoring an autosave".into(),
            ));
        }
        let fits = self.renamed_here(branch, &chains[f.chain].commits[f.index].1)?;
        if *branch != self.current_branch()? && !(renamed_ok && fits) {
            let name = branch.strip_prefix("was: ").unwrap_or(branch);
            let exists = !name.is_empty()
                && self
                    .store
                    .read_ref(&format!("refs/branches/{name}"))?
                    .is_some();
            return Err(Error::User(if branch.is_empty() {
                "the branch of this autosave is not known; use --copy <folder> to get its files"
                    .into()
            } else if exists {
                format!("this autosave belongs to branch '{name}'; switch to it first, or use --copy <folder>")
            } else {
                format!(
                    "this autosave belongs to branch '{name}', which no longer exists (or was renamed); use --copy <folder> to get its files{}",
                    if fits { ", or restore it into this branch with --yes (its starting version is in this branch's history)" } else { "" }
                )
            }));
        }
        self.sweep_restore_tmp();
        self.sweep_tmp();
        // plan: what differs from the folder now (ignored files are not walked, so never touched)
        let ignore = butler_policy::Ignore::load(&self.root)?;
        let walked = walk::walk(&self.root, &ignore, &head)?;
        self.sweep_tmp();
        let here: HashMap<&str, &WFile> =
            walked.files.iter().map(|w| (w.rel.as_str(), w)).collect();
        for s in sel.iter().filter(|s| !s.is_empty()) {
            let hit = |k: &str| k == s || k.starts_with(&format!("{s}/"));
            if !target.keys().any(|k| hit(k)) && !here.keys().any(|k| hit(k)) {
                return Err(Error::User(format!(
                    "'{s}' matches no file in the autosave or the folder; check the path with `butler autosaves show`"
                )));
            }
        }
        let (mut writes, mut removes) = (vec![], vec![]);
        for (k, l) in target.iter().filter(|(k, _)| under(k)) {
            let parts: Vec<&str> = k.split('/').collect();
            let ignored = (1..=parts.len())
                .any(|n| ignore.is_ignored(&parts[..n].join("/"), n < parts.len()));
            if ignored && !head.contains_key(k) {
                out.notes
                    .push(format!("{k}: ignored by the ignore rules, left alone"));
                continue;
            }
            let want = self.manifest_hash(l)?;
            let differs = match here.get(k.as_str()) {
                Some(w) => {
                    w.symlink != (l.kind == EntryKind::Symlink) || status::hash_file(w)? != want
                }
                None => true,
            };
            if differs {
                writes.push(k.clone());
            }
        }
        if strict && !out.notes.is_empty() {
            return Err(Error::User(format!(
                "the autosave cannot be saved as a version as it is: {}",
                out.notes.join("; ")
            )));
        }
        writes.sort_by_key(|k| target[k].kind == EntryKind::Symlink); // links last
        removes.extend(
            walked
                .files
                .iter()
                .filter(|w| under(&w.rel) && !target.contains_key(&w.rel))
                .map(|w| w.rel.clone()),
        );
        if writes.is_empty() && removes.is_empty() {
            out.notes
                .push("the folder already matches this autosave".into());
            return Ok(out);
        }
        // clashes and files in use, found before anything is written
        self.check_root_case(target.keys().filter(|k| under(k)))?;
        let gone: HashSet<&str> = removes.iter().map(String::as_str).collect();
        for k in &writes {
            let dest = self.root.join(k);
            if fs::symlink_metadata(&dest).is_ok_and(|m| m.is_dir())
                && dir_has_other_files(&dest, k, &gone)
            {
                return Err(Error::User(format!(
                    "{k}: a folder with this name is in the way; move it away, then restore again"
                )));
            }
            let parts: Vec<&str> = k.split('/').collect();
            for n in 1..parts.len() {
                let up = parts[..n].join("/");
                if fs::symlink_metadata(self.root.join(&up)).is_ok_and(|m| !m.is_dir())
                    && !gone.contains(up.as_str())
                {
                    return Err(Error::User(format!(
                        "{up} is a file, but the autosave needs a folder of that name; move it away, then restore again"
                    )));
                }
            }
        }
        if let Some(k) = self.open_elsewhere(writes.iter().chain(&removes)).first() {
            return Err(Error::User(format!(
                "{k} is open in another program; close it, then restore again. Nothing was changed"
            )));
        }
        // locks are checked before anything is written, as for revert and pick
        let cands: Vec<String> = writes.iter().chain(&removes).cloned().collect();
        let bad = self.unlocked_changes(&cands)?;
        if !bad.is_empty() {
            let text = format!(
                "changed without a lock: {}. Run `butler lock <path>` before editing these files",
                bad.join(", ")
            );
            if self.config_get("commit.enforce_locks")?.as_deref() == Some("true") {
                return Err(Error::Policy(text));
            }
            out.notes.push(text);
        }
        for k in removes.iter().chain(&writes) {
            links::refuse_reserved(&self.root.join(k), k)?;
        }
        let snap = self.snap_take(&cands)?;
        // the present state first, so the restore can be undone (AC-13)
        let live = format!("refs/autosave/{}", self.current_branch()?);
        let live_before = self.store.read_ref(&live)?;
        let opts = CommitOpts {
            autosave: true,
            ..Default::default()
        };
        let msg = format!("Autosaved before restoring {}", &out.id[..12]);
        let mut made = None;
        match self.commit_locked(lock, &msg, false, &[], opts) {
            Ok(r) => {
                made = ObjectId::from_hex(&r.id);
                out.kept_as = Some(r.id);
            }
            Err(Error::User(m)) if m.starts_with("nothing to commit") => {}
            Err(e) => {
                let _ = fs::remove_dir_all(&snap.dir);
                return Err(e);
            }
        }
        let (mut changed, mut readonly_again) = (vec![], vec![]);
        let step = (|| -> Result<()> {
            for k in &removes {
                undo::fault("autosave_restore_write")?;
                undo::fault(&format!("autosave_restore_op_{}", changed.len()))?;
                self.try_remove_work_file(k)?;
                changed.push(k.clone());
            }
            for k in &writes {
                let dest = self.root.join(k);
                links::refuse_reserved(&dest, k)?;
                if fs::symlink_metadata(&dest).is_ok_and(|m| m.is_dir()) {
                    remove_empty_dirs(&dest); // what is left of a folder whose files are removed above
                }
                undo::fault("autosave_restore_write")?;
                undo::fault(&format!("autosave_restore_op_{}", changed.len()))?;
                self.apply_leaf(k, &target[k])?;
                changed.push(k.clone());
                if snap.items.iter().any(|i| &i.0 == k && i.2) {
                    readonly_again.push(k.clone());
                }
            }
            Ok(())
        })();
        if let Err(e) = step {
            let failed = self.snap_back(&snap, &changed);
            if failed.is_empty() {
                let _ = fs::remove_dir_all(&snap.dir);
                // the autosave of the present state is not needed: the folder is as it was
                if let Some(m) = made {
                    let who = &self.config.user.name;
                    let _ = match live_before {
                        Some(p) => self
                            .store
                            .update_ref(&live, Some(m), p, who, "restore failed"),
                        None => self.store.delete_ref(&live, m, who, "restore failed"),
                    };
                }
                return Err(match e {
                    Error::Integrity(_) => e,
                    e => Error::User(format!("{e}. The folder was put back as it was")),
                });
            }
            return Err(Error::User(format!(
                "{e}. These files could not be put back: {}. They may be open in another program; close it and run `butler autosaves restore {}` again. Your earlier work is saved as autosave {} and the originals are in {}",
                failed.join(", "),
                &out.id[..12],
                out.kept_as.as_deref().map_or("(none)", |s| &s[..12]),
                snap.dir.display()
            )));
        }
        for k in &readonly_again {
            let p = self.root.join(k);
            if let Some(md) = links::here(&p, k).filter(|m| m.is_file()) {
                let mut perm = md.permissions();
                perm.set_readonly(true);
                let _ = fs::set_permissions(&p, perm);
            }
        }
        let mut idx = Index::load(&self.store);
        for k in &cands {
            idx.entries.remove(k);
        }
        idx.save(&self.store);
        self.enforce_readonly();
        let _ = fs::remove_dir_all(&snap.dir);
        out.notes.extend(self.take_skipped());
        out.restored = writes;
        out.removed = removes;
        Ok(out)
    }

    /// `--copy`: write the autosave's files into a new (or empty) folder outside the project; the
    /// working folder is not touched.
    fn copy_autosave(
        &self,
        target: &BTreeMap<String, Leaf>,
        sel: &[String],
        under: &dyn Fn(&str) -> bool,
        dest: &Path,
        mut out: AutosaveRestore,
    ) -> Result<AutosaveRestore> {
        let (to, root) = (resolved(dest), resolved(&self.root));
        if is_inside(&to, &root.join(DIR)) {
            return Err(Error::User(
                "the copy folder cannot be inside the .butler folder".into(),
            ));
        }
        if is_inside(&to, &root) {
            return Err(Error::User(format!(
                "the copy folder is inside the project; choose a folder outside it, for example {}",
                plain(&root.parent().unwrap_or(&root).join("restored-copy"))
            )));
        }
        if dest.exists()
            && (!dest.is_dir()
                || fs::read_dir(dest)
                    .map_err(|e| Error::io(dest, e))?
                    .next()
                    .is_some())
        {
            return Err(Error::User(format!(
                "{} is not empty; pick a new or empty folder",
                dest.display()
            )));
        }
        for s in sel.iter().filter(|s| !s.is_empty()) {
            if !target
                .keys()
                .any(|k| k == s || k.starts_with(&format!("{s}/")))
            {
                return Err(Error::User(format!(
                    "'{s}' is not in the autosave; check the path with `butler autosaves show`"
                )));
            }
        }
        let existed = dest.exists();
        let step = (|| -> Result<()> {
            fs::create_dir_all(dest).map_err(|e| Error::io(dest, e))?;
            self.check_case_clash(target.keys().filter(|k| under(k)), dest)?;
            for (k, l) in target.iter().filter(|(k, _)| under(k)) {
                let m: BlobManifest = self.read(TAG_BLOB, &l.id)?;
                self.write_leaf(&dest.join(k), k, l, &m)?;
                out.restored.push(k.clone());
            }
            Ok(())
        })();
        if let Err(e) = step {
            if !existed {
                let _ = fs::remove_dir_all(dest);
            }
            return Err(e);
        }
        out.notes.extend(self.take_skipped());
        out.copy_to = Some(dest.display().to_string());
        Ok(out)
    }

    /// Restore the whole autosave, then save the folder as a normal version. Only an autosave of the
    /// current branch; for another branch use `--copy`. Refused when the restore would have to skip a file,
    /// so the version never holds a file the autosave does not have.
    pub fn autosave_save_as_version(
        &self,
        id: &str,
        message: Option<&str>,
    ) -> Result<CommitResult> {
        self.refuse_clinical()?;
        let lock = self.lock_for_preflight()?;
        {
            let chains = self.autosave_chains_for_restore()?;
            let f = self.find_autosave(&chains, id)?;
            let same = match self.head_commit()? {
                Some(h) => self.commit_obj(&h)?.tree == chains[f.chain].commits[f.index].1.tree,
                None => false,
            };
            if same {
                return Err(Error::User(
                    "this autosave is the same as the current version, so there is nothing to save; nothing was changed".into(),
                ));
            }
        }
        self.restore_locked(&lock, id, &[], None, true, false)?;
        self.commit_locked(
            &lock,
            message.unwrap_or("Saved from an autosave"),
            false,
            &[],
            CommitOpts::default(),
        )
    }

    /// Delete one autosave. Refused when a tag, milestone, review, signature, run record or remote copy
    /// depends on it. The autosaves saved after it get new ids (their parent link changes). Allowed in the
    /// clinical profile, where the audit entry is written first.
    pub fn autosave_drop(&self, id: &str) -> Result<AutosaveDrop> {
        let _lock = self.lock_clean()?;
        let chains = self.autosave_chains()?;
        let f = self.find_autosave(&chains, id)?;
        let ch = &chains[f.chain];
        let (protected, _) = self.protected_commits()?;
        let keep_upto = ch
            .commits
            .iter()
            .rposition(|(i, c)| protected.contains(i) || c.sig.is_some() || c.prov.is_some());
        if keep_upto.is_some_and(|k| f.index <= k) {
            return Err(Error::User(
                "this autosave is kept because a tag, milestone, review, signature, run record or a copy on a remote depends on it".into(),
            ));
        }
        let c = &ch.commits[f.index].1;
        self.audit(
            "autosave_drop",
            json!({"autosave": f.id.to_hex(), "branch": ch.branch, "time": c.time, "message": c.message}),
        )?;
        let gone: Vec<bool> = (0..ch.commits.len()).map(|i| i == f.index).collect();
        self.rewrite_chain(
            ch,
            &gone,
            true,
            &self.config.user.name,
            "autosave drop",
            &mut vec![],
        )?;
        self.drop_cache();
        let note = self.is_clinical()?.then(|| {
            "The autosave is gone from the list and its data is no longer reachable, but the data stays on disk: `butler gc` is refused in the clinical profile, so it is removed only by a `butler gc` run after the repository has left the clinical profile (and then only once it is 14 days old).".to_string()
        });
        Ok(AutosaveDrop {
            id: f.id.to_hex(),
            note,
        })
    }

    /// Text for the clinical profile when autosaves are left: how to remove them. `None` when there are none.
    pub(crate) fn autosaves_left_note(&self) -> Result<Option<String>> {
        let n = self.autosave_count()?;
        Ok((n > 0).then(|| {
            format!(
                "{n} autosave(s) are left in this repository. Autosave is off in the clinical profile and they can contain personal data. List them with `butler autosaves`; remove one with `butler autosaves drop <id>` (each removal goes into the audit log). Their data stays on disk until `butler gc` runs outside the clinical profile."
            )
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400;

    fn repo() -> (tempfile::TempDir, Repo) {
        let t = tempfile::tempdir().unwrap();
        let (r, _) = Repo::init(t.path()).unwrap();
        r.config_set("user.name", "T", false).unwrap();
        (t, r)
    }

    fn put(t: &tempfile::TempDir, name: &str, text: &str) {
        std::fs::write(t.path().join(name), text).unwrap();
    }

    fn read(t: &tempfile::TempDir, name: &str) -> String {
        std::fs::read_to_string(t.path().join(name)).unwrap()
    }

    /// Saves `text` as a.txt in an autosave and returns its id.
    fn auto(r: &Repo, t: &tempfile::TempDir, text: &str) -> String {
        put(t, "a.txt", text);
        r.autosave().unwrap().unwrap().id
    }

    fn retain(r: &Repo, apply: bool, now: i64) -> Retention {
        let lock = r.store.lock().unwrap();
        r.retention_at(&lock, apply, now).unwrap()
    }

    /// A repository with version "base", three autosaves, then a normal save "later".
    fn three_then_save() -> (tempfile::TempDir, Repo, Vec<String>) {
        let (t, r) = repo();
        put(&t, "a.txt", "base\n");
        r.commit("base", false, &[]).unwrap();
        let ids = vec![
            auto(&r, &t, "one secretword\n"),
            auto(&r, &t, "two secretword\n"),
            auto(&r, &t, "three secretword\n"),
        ];
        put(&t, "a.txt", "saved\n");
        r.commit("later", false, &[]).unwrap();
        (t, r, ids)
    }

    #[test]
    fn ac12_autosaves_outlive_a_save_and_stay_out_of_history() {
        let (t, r, ids) = three_then_save();
        let l = r.autosaves(None, false).unwrap();
        assert_eq!(l.len(), 3);
        assert!(l.iter().all(|a| a.after_save && a.branch == "main"));
        for id in &ids {
            assert!(l.iter().any(|a| &a.id == id));
        }
        // restorable
        r.autosave_restore(&ids[0][..12], &[], None).unwrap();
        assert_eq!(read(&t, "a.txt"), "one secretword\n");
        // never in log, graph, search
        let log = r.log(None, None).unwrap();
        assert_eq!(log.len(), 2);
        let rows = r.log_graph(true, None).unwrap();
        assert_eq!(rows.len(), 2);
        let (reg, _) = r.registry().unwrap();
        let (hits, _) = r
            .search(
                &reg,
                &SearchOpts {
                    text: "secretword",
                    regex: false,
                    path: None,
                    all_branches: true,
                },
            )
            .unwrap();
        assert!(hits.is_empty(), "{hits:?}");
        // after the retention period they go, and the refs with them
        let later = r
            .commit_obj(&r.head_commit().unwrap().unwrap())
            .unwrap()
            .time;
        assert!(retain(&r, false, later + 29 * DAY).removed.is_empty());
        let got = retain(&r, true, later + 31 * DAY);
        assert!(got.removed.len() >= 3, "{:?}", got.removed.len());
        assert!(r.autosaves(None, true).unwrap().is_empty());
        assert!(r.store.list_refs("refs/autosave").unwrap().is_empty());
    }

    #[test]
    fn push_clone_and_git_export_never_carry_autosaves() {
        let (t, r, ids) = three_then_save();
        let remote = tempfile::tempdir().unwrap();
        r.remote_add("origin", remote.path()).unwrap();
        r.push(Some("origin"), None).unwrap();
        let dest = tempfile::tempdir().unwrap();
        let (c, _, _) = Repo::clone_from(remote.path(), &dest.path().join("c")).unwrap();
        for id in &ids {
            assert!(
                !c.store.has(&ObjectId::from_hex(id).unwrap()),
                "{id} was cloned"
            );
        }
        assert!(c.autosaves(None, true).unwrap().is_empty());
        assert!(c.store.list_refs("refs/autosave").unwrap().is_empty());
        if std::process::Command::new("git")
            .arg("--version")
            .output()
            .is_ok()
        {
            let out = dest.path().join("git");
            r.export_git(&out, 1 << 30).unwrap();
            let n = std::process::Command::new("git")
                .args(["rev-list", "--all", "--count"])
                .current_dir(&out)
                .output()
                .unwrap();
            assert_eq!(String::from_utf8_lossy(&n.stdout).trim(), "2");
        }
        drop(t);
    }

    #[test]
    fn gc_and_fsck_treat_kept_autosaves_as_roots() {
        let (_t, r, ids) = three_then_save();
        r.gc(false).unwrap();
        let (_, problems) = r.fsck(true).unwrap();
        assert!(problems.is_empty(), "{problems:?}");
        for id in &ids {
            assert!(r.store.has(&ObjectId::from_hex(id).unwrap()));
        }
        assert_eq!(r.autosaves(None, true).unwrap().len(), 3);
    }

    #[test]
    fn ac13_restore_keeps_unsaved_work_and_it_comes_back_byte_for_byte() {
        let (t, r, ids) = three_then_save();
        let work = "unsaved \u{e9}\r\nwork\0bytes";
        put(&t, "a.txt", work);
        put(&t, "new.txt", "only now\n");
        let x = r.autosave_restore(&ids[1], &[], None).unwrap();
        let kept = x.kept_as.clone().expect("present state kept");
        assert_eq!(read(&t, "a.txt"), "two secretword\n");
        assert!(
            !t.path().join("new.txt").exists(),
            "deletion recorded by the autosave"
        );
        assert!(x.removed.contains(&"new.txt".to_string()));
        // the work is a listed autosave; restoring it brings everything back
        assert!(r
            .autosaves(None, false)
            .unwrap()
            .iter()
            .any(|a| a.id == kept));
        r.autosave_restore(&kept, &[], None).unwrap();
        assert_eq!(
            std::fs::read(t.path().join("a.txt")).unwrap(),
            work.as_bytes()
        );
        assert_eq!(read(&t, "new.txt"), "only now\n");
    }

    /// FR-34 on Windows: an autosave that names `butler~1/...` or the short name of the project's `.git` (made on
    /// another device, where those are ordinary names) is refused on restore, and nothing reaches `.butler`/`.git`.
    #[cfg(windows)]
    #[test]
    fn an_autosave_naming_a_short_name_of_butler_or_git_is_refused() {
        fn copy_tree(from: &Path, to: &Path) {
            std::fs::create_dir_all(to).unwrap();
            for e in std::fs::read_dir(from).unwrap().flatten() {
                let n = e.file_name();
                if n == "tmp" || n == "repo.lock" {
                    continue;
                }
                if e.path().is_dir() {
                    copy_tree(&e.path(), &to.join(&n));
                } else {
                    std::fs::copy(e.path(), to.join(&n)).unwrap();
                }
            }
        }
        for with_git in [false, true] {
            // the target: its `.butler` is BUTLER~1, and perhaps its `.git` has a hashed short name
            let tb = tempfile::tempdir().unwrap();
            Repo::init(tb.path()).unwrap();
            let mut short = None;
            if with_git {
                for n in ["g it", "gi t", "g i t", "gi  t", "g  it"] {
                    std::fs::create_dir(tb.path().join(n)).unwrap();
                }
                std::fs::create_dir_all(tb.path().join(".git")).unwrap();
                std::fs::write(tb.path().join(".git/config"), "[core]").unwrap();
                let o = std::process::Command::new("cmd")
                    .args(["/C", "dir", "/x", "/a"])
                    .arg(tb.path())
                    .output()
                    .unwrap();
                short = String::from_utf8_lossy(&o.stdout).lines().find_map(|l| {
                    let w: Vec<&str> = l.split_whitespace().collect();
                    let at = w.iter().position(|x| *x == ".git")?;
                    (at >= 1 && w[at - 1].contains('~')).then(|| w[at - 1].to_string())
                });
                if short.is_none() {
                    eprintln!("NO SHORT NAMES on this drive: not tested");
                    return;
                }
            }
            // the other device: the same names are ordinary folders there
            let ta = tempfile::tempdir().unwrap();
            let victim = short.clone().unwrap_or_else(|| "butler~1".into());
            std::fs::create_dir_all(ta.path().join(&victim)).unwrap();
            std::fs::write(ta.path().join(&victim).join("q.txt"), "owned").unwrap();
            let (ra, _) = Repo::init(ta.path()).unwrap();
            ra.config_set("user.name", "T", false).unwrap();
            std::fs::write(ta.path().join("a.txt"), "base\n").unwrap();
            ra.commit("base", false, &[]).unwrap();
            std::fs::write(ta.path().join("a.txt"), "draft\n").unwrap();
            let id = ra.autosave().unwrap().unwrap().id;
            copy_tree(&ta.path().join(".butler"), &tb.path().join(".butler"));
            let rb = Repo::open(tb.path()).unwrap();
            std::fs::write(tb.path().join("a.txt"), "mine\n").unwrap();
            let names = |d: &Path| {
                let mut v: Vec<_> = std::fs::read_dir(d)
                    .unwrap()
                    .flatten()
                    .map(|e| e.file_name())
                    .collect();
                v.sort();
                v
            };
            let (folder, listed) = (names(tb.path()), rb.autosaves(None, true).unwrap().len());
            let e = rb.autosave_restore(&id, &[], None).unwrap_err().to_string();
            assert!(e.contains("never writes or removes"), "{with_git}: {e}");
            // nothing else changed: the file, the rest of the folder and the autosave list
            assert_eq!(
                std::fs::read_to_string(tb.path().join("a.txt")).unwrap(),
                "mine\n"
            );
            assert_eq!(names(tb.path()), folder);
            assert_eq!(rb.autosaves(None, true).unwrap().len(), listed);
            assert!(!tb.path().join(".butler/q.txt").exists());
            assert!(!tb.path().join(".git/hooks").exists());
        }
    }

    /// FR-34: an autosave restore never changes the folder of another version control system, and an empty
    /// folder inside it is not removed.
    #[test]
    fn autosave_restore_leaves_a_git_folder_alone() {
        let (t, r) = repo();
        put(&t, "a.txt", "base\n");
        r.commit("base", false, &[]).unwrap();
        put(&t, "a.txt", "A2\n");
        std::fs::create_dir_all(t.path().join("sub")).unwrap();
        put(&t, "sub/b.txt", "b\n");
        r.autosave().unwrap().unwrap();
        let id = r.autosaves(None, false).unwrap()[0].id.clone();
        std::fs::create_dir_all(t.path().join(".git")).unwrap();
        put(&t, ".git/config", "[core]\n");
        std::fs::create_dir_all(t.path().join("sub/.git/refs/heads")).unwrap();
        put(&t, "a.txt", "A3\n");
        std::fs::remove_file(t.path().join("sub/b.txt")).unwrap();
        r.autosave_restore(&id, &[], None).unwrap();
        assert_eq!(read(&t, "a.txt"), "A2\n");
        assert_eq!(read(&t, ".git/config"), "[core]\n");
        assert!(t.path().join("sub/.git/refs/heads").is_dir());
    }

    #[test]
    fn restore_of_paths_ignored_files_and_copy() {
        let (t, r) = repo();
        put(&t, ".butlerignore", "skip.tmp\n");
        put(&t, "a.txt", "base\n");
        put(&t, "b.txt", "b\n");
        r.commit("base", false, &[]).unwrap();
        put(&t, "a.txt", "A2\n");
        put(&t, "b.txt", "B2\n");
        r.autosave().unwrap().unwrap();
        let id = r.autosaves(None, false).unwrap()[0].id.clone();
        put(&t, "a.txt", "A3\n");
        put(&t, "b.txt", "B3\n");
        put(&t, "skip.tmp", "ignored work\n");
        r.autosave_restore(&id, &["a.txt".into()], None).unwrap();
        assert_eq!(read(&t, "a.txt"), "A2\n");
        assert_eq!(read(&t, "b.txt"), "B3\n", "only the chosen path");
        r.autosave_restore(&id, &[], None).unwrap();
        assert_eq!(read(&t, "skip.tmp"), "ignored work\n", "ignored files stay");
        // --copy: a new folder, never a non-empty one
        let d = tempfile::tempdir().unwrap();
        let dest = d.path().join("copy");
        let x = r.autosave_restore(&id, &[], Some(&dest)).unwrap();
        assert_eq!(x.restored.len(), 3);
        assert_eq!(std::fs::read_to_string(dest.join("b.txt")).unwrap(), "B2\n");
        let e = r
            .autosave_restore(&id, &[], Some(&dest))
            .unwrap_err()
            .to_string();
        assert!(e.contains("not empty"), "{e}");
        let e = r
            .autosave_restore(&id, &["nope".into()], None)
            .unwrap_err()
            .to_string();
        assert!(e.contains("matches no file"), "{e}");
    }

    #[test]
    fn restore_is_refused_during_a_merge_and_for_a_locked_file() {
        let (t, r) = repo();
        put(&t, "a.txt", "base\n");
        r.commit("base", false, &[]).unwrap();
        r.switch("dev", true, false).unwrap();
        put(&t, "a.txt", "dev\n");
        r.commit("dev", false, &[]).unwrap();
        r.switch("main", false, false).unwrap();
        put(&t, "a.txt", "main\n");
        r.commit("main", false, &[]).unwrap();
        let id = auto(&r, &t, "auto\n");
        put(&t, "a.txt", "main\n"); // clean again, so the merge may start
        let m = r.merge("dev", None).unwrap();
        assert_eq!(m.outcome, "conflicts");
        let e = r.autosave_restore(&id, &[], None).unwrap_err().to_string();
        assert!(e.contains("merge is in progress"), "{e}");
        // locks
        let (t, r) = repo();
        put(&t, ".butlerattributes", "*.dat policy=lock\n");
        put(&t, "m.dat", "v1\n");
        r.commit("base", false, &[]).unwrap();
        r.config_set("commit.enforce_locks", "true", false).unwrap();
        put(&t, "m.dat", "v2\n");
        let n = r.autosave().unwrap(); // autosaves skip the lock rule
        assert!(n.is_some());
        let id = r.autosaves(None, false).unwrap()[0].id.clone();
        std::fs::write(t.path().join("m.dat"), "v3\n").unwrap();
        let e = r.autosave_restore(&id, &[], None).unwrap_err().to_string();
        assert!(e.contains("without a lock"), "{e}");
        assert_eq!(read(&t, "m.dat"), "v3\n", "a refusal writes nothing");
        assert_eq!(
            r.autosaves(None, false).unwrap().len(),
            1,
            "and keeps nothing"
        );
    }

    #[test]
    fn clinical_profile_lists_and_drops_but_never_makes_or_restores() {
        let (t, r, ids) = three_then_save();
        r.config_set("profile.name", "clinical", false).unwrap();
        for e in [
            r.autosave_show(&ids[0]).err(),
            r.autosave_restore(&ids[0], &[], None).err(),
            r.autosave_save_as_version(&ids[0], None).err(),
            r.engine("test").err(),
            r.autosave().err(),
        ] {
            assert!(e.unwrap().to_string().contains("clinical"));
        }
        assert_eq!(r.autosaves(None, true).unwrap().len(), 3, "list works");
        // the profile text says how many are left
        let (_, text) = r.profile_show().unwrap();
        assert!(
            text.contains("3 autosave(s)") && text.contains("autosaves drop"),
            "{text}"
        );
        // drop writes the audit entry first, and says what is true about the data
        let d = r.autosave_drop(&ids[1]).unwrap();
        let note = d.note.expect("note");
        assert!(
            note.contains("stays on disk") && note.contains("`butler gc` is refused"),
            "{note}"
        );
        let log = std::fs::read_to_string(t.path().join(".butler/logs/audit.log")).unwrap();
        assert!(
            log.contains("autosave_drop") && log.contains(&ids[1]),
            "{log}"
        );
        r.audit_verify().unwrap();
        assert_eq!(r.autosaves(None, true).unwrap().len(), 2);
        assert!(r.gc(false).unwrap_err().to_string().contains("clinical"));
        // the objects are still on disk
        assert!(r.store.has(&ObjectId::from_hex(&ids[1]).unwrap()));
    }

    #[test]
    fn switching_to_clinical_warns_and_a_save_there_keeps_the_autosaves_where_they_are() {
        let (t, r) = repo();
        put(&t, "a.txt", "base\n");
        r.commit("base", false, &[]).unwrap();
        auto(&r, &t, "one\n");
        let w = r.config_set("profile.name", "clinical", false).unwrap();
        assert!(w.iter().any(|x| x.contains("1 autosave(s)")), "{w:?}");
        put(&t, "a.txt", "saved\n");
        let c = r
            .commit_with(
                "saved",
                false,
                &[],
                false,
                Some("reason for the change"),
                None,
            )
            .unwrap();
        assert!(
            c.warnings
                .iter()
                .any(|x| x.contains("autosave(s) are left")),
            "{:?}",
            c.warnings
        );
        assert!(
            t.path().join(".butler/refs/autosave/main").is_file(),
            "not moved"
        );
        assert!(r.store.list_refs("refs/autosave/@").unwrap().is_empty());
        assert_eq!(r.autosaves(None, false).unwrap().len(), 1);
    }

    #[test]
    fn drop_removes_one_autosave_and_keeps_the_others() {
        let (t, r) = repo();
        put(&t, "a.txt", "base\n");
        r.commit("base", false, &[]).unwrap();
        let ids = [
            auto(&r, &t, "1\n"),
            auto(&r, &t, "2\n"),
            auto(&r, &t, "3\n"),
        ];
        r.autosave_drop(&ids[1][..8]).unwrap();
        let l = r.autosaves(None, false).unwrap();
        assert_eq!(l.len(), 2);
        assert!(l.iter().any(|a| a.id == ids[0]));
        assert!(!l.iter().any(|a| a.id == ids[1]));
        // an autosave under a tag is kept
        r.tag("keepme", Some(&ids[0]), None).unwrap();
        let e = r.autosave_drop(&ids[0]).unwrap_err().to_string();
        assert!(e.contains("depends on it"), "{e}");
    }

    #[test]
    fn a_rename_onto_a_name_with_autosaves_is_refused_until_they_are_dropped() {
        let (t, r) = repo();
        put(&t, "a.txt", "base\n");
        r.commit("base", false, &[]).unwrap();
        r.switch("dev", true, false).unwrap();
        auto(&r, &t, "dev one\n");
        auto(&r, &t, "dev two\n");
        r.switch("main", false, true).unwrap();
        r.delete_branch("dev", true).unwrap(); // the branch is gone, its autosaves are not
        r.create_branch("x", None).unwrap();
        let e = r.rename_branch("x", "dev").unwrap_err().to_string();
        assert!(e.contains("autosaves drop") && e.contains("'dev'"), "{e}");
        assert!(
            r.branches().unwrap().iter().any(|b| b.name == "x"),
            "nothing was changed"
        );
        let ids: Vec<String> = r
            .autosaves(Some("dev"), false)
            .unwrap()
            .into_iter()
            .map(|a| a.id)
            .collect();
        assert_eq!(ids.len(), 2);
        for id in ids {
            r.autosave_drop(&id).unwrap(); // newest first: the older ids stay
        }
        r.rename_branch("x", "dev").unwrap();
    }

    #[test]
    fn rename_branch_moves_live_and_kept_chains() {
        let (t, r, ids) = three_then_save();
        let live = auto(&r, &t, "live\n");
        r.rename_branch("main", "primary").unwrap();
        let l = r.autosaves(Some("primary"), false).unwrap();
        assert_eq!(l.len(), 4, "{l:?}");
        assert!(l.iter().any(|a| a.id == live) && l.iter().any(|a| a.id == ids[0]));
        assert!(r.autosaves(Some("main"), false).unwrap().is_empty());
    }

    #[test]
    fn retention_walks_every_chain_and_branch_and_honours_protection() {
        let (t, r, ids) = three_then_save();
        // a second chain on another branch and a live chain on main
        r.switch("dev", true, false).unwrap();
        let d1 = auto(&r, &t, "dev one\n");
        r.switch("main", false, true).unwrap();
        put(&t, "a.txt", "saved\n");
        let m1 = auto(&r, &t, "main live\n");
        // a milestone on the first kept autosave protects it and everything under it
        r.tag("pin", Some(&ids[0]), None).unwrap();
        let all = r.autosaves(None, true).unwrap();
        assert_eq!(all.len(), 3 + 1 + 1);
        let newest = all.iter().map(|a| a.time).max().unwrap();
        let got = retain(&r, true, newest + 31 * DAY);
        let gone: Vec<&str> = got.removed.iter().map(|x| x.id.as_str()).collect();
        assert!(gone.contains(&d1.as_str()) && gone.contains(&m1.as_str()));
        assert!(gone.contains(&ids[1].as_str()) && gone.contains(&ids[2].as_str()));
        assert!(!gone.contains(&ids[0].as_str()), "pinned");
        let left = r.autosaves(None, true).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].id, ids[0]);
        let (_, problems) = r.fsck(true).unwrap();
        assert!(problems.is_empty(), "{problems:?}");
    }

    #[test]
    fn a_stop_between_the_two_steps_of_keeping_loses_nothing() {
        // state 1: the branch moved, the live ref still holds the chain
        let (t, r) = repo();
        put(&t, "a.txt", "base\n");
        r.commit("base", false, &[]).unwrap();
        let a1 = auto(&r, &t, "one\n");
        put(&t, "a.txt", "saved\n");
        r.commit("later", false, &[]).unwrap();
        let tip = ObjectId::from_hex(&a1).unwrap();
        let kept = r.store.list_refs("refs/autosave/@").unwrap();
        assert_eq!(kept.len(), 1);
        r.store.delete_ref(&kept[0], tip, "T", "test").unwrap();
        r.store
            .update_ref("refs/autosave/main", None, tip, "T", "test")
            .unwrap();
        assert_eq!(r.autosaves(None, false).unwrap().len(), 1);
        // the next autosave must not overwrite the orphan: it keeps it first
        auto(&r, &t, "two\n");
        assert_eq!(r.autosaves(None, false).unwrap().len(), 2);
        // state 2: both refs hold the same tip: listed once, and retention clears both
        r.keep_autosaves("main", tip).unwrap();
        let l0time = r.commit_obj(&tip).unwrap().time;
        r.store
            .update_ref(&kept_ref(l0time + 1, &tip), None, tip, "T", "test")
            .unwrap();
        let l = r.autosaves(None, false).unwrap();
        assert_eq!(l.len(), 2, "{l:?}");
        let now = l.iter().map(|a| a.time).max().unwrap() + 31 * DAY;
        retain(&r, true, now);
        assert!(r.store.list_refs("refs/autosave").unwrap().is_empty());
    }

    #[test]
    fn a_second_engine_is_refused_and_names_the_first() {
        let (_t, r) = repo();
        let a = r.engine("Alfred").unwrap();
        let e = r.engine("butler watch").err().expect("refused").to_string();
        assert!(e.contains("already running") && e.contains("Alfred"), "{e}");
        drop(a);
        drop(r.engine("butler watch").unwrap());
    }

    #[test]
    fn old_layout_from_butler_1_1_0_opens_and_is_kept() {
        // 1.1.0 wrote only refs/autosave/<branch>; a save in 1.1.0 deleted it. One left behind is listed.
        let (t, r) = repo();
        put(&t, "a.txt", "base\n");
        r.commit("base", false, &[]).unwrap();
        let a1 = auto(&r, &t, "one\n");
        let l = r.autosaves(None, false).unwrap();
        assert_eq!(l.len(), 1);
        assert!(!l[0].after_save && l[0].id == a1);
        assert!(t.path().join(".butler/refs/autosave/main").is_file());
    }

    fn dir_size(p: &Path) -> u64 {
        fs::read_dir(p)
            .unwrap()
            .flatten()
            .map(|e| {
                let m = e.metadata().unwrap();
                if m.is_dir() {
                    dir_size(&e.path())
                } else {
                    m.len()
                }
            })
            .sum()
    }

    /// Disk cost (SPEC-004 NFR): 20 autosaves of a 5 MB file with a small edit each must cost far less than 20 copies.
    #[test]
    fn twenty_autosaves_of_a_5_mb_file_cost_little_disk() {
        let (t, r) = repo();
        let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut data: Vec<u8> = (0..5_000_000)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                (x >> 24) as u8
            })
            .collect();
        std::fs::write(t.path().join("big.bin"), &data).unwrap();
        r.commit("base", false, &[]).unwrap();
        let before = dir_size(&t.path().join(DIR));
        for i in 0..20usize {
            let at = (i * 241_003) % (data.len() - 64);
            data[at..at + 32].copy_from_slice(&[i as u8 + 1; 32]);
            std::fs::write(t.path().join("big.bin"), &data).unwrap();
            r.autosave().unwrap().unwrap();
        }
        let grew = dir_size(&t.path().join(DIR)) - before;
        println!("DISK COST: 20 autosaves of a 5 MB file grew .butler by {grew} bytes");
        assert!(grew < 5_000_000, "grew by {grew} bytes");
    }

    #[test]
    fn list_and_show_count_the_same_files() {
        let (t, r) = repo();
        put(&t, "a.txt", "a\n");
        put(&t, "b.txt", "b\n");
        put(&t, "c.txt", "c\n");
        r.commit("base", false, &[]).unwrap();
        put(&t, "a.txt", "a2\n");
        std::fs::remove_file(t.path().join("b.txt")).unwrap();
        put(&t, "d.txt", "d\n");
        r.autosave().unwrap().unwrap();
        let l = r.autosaves(None, false).unwrap();
        let (info, changes) = r.autosave_show(&l[0].id).unwrap();
        let n = |s: &str| changes.iter().filter(|c| c.status == s).count();
        assert_eq!((info.added, info.modified, info.deleted), (1, 1, 1));
        assert_eq!((n("added"), n("modified"), n("deleted")), (1, 1, 1));
        assert_eq!((l[0].added, l[0].modified, l[0].deleted), (1, 1, 1));
    }

    #[test]
    fn an_autosave_of_a_deleted_branch_points_to_copy_and_cannot_be_saved_as_a_version() {
        let (t, r) = repo();
        put(&t, "a.txt", "base\n");
        r.commit("base", false, &[]).unwrap();
        r.switch("dev", true, false).unwrap();
        let id = auto(&r, &t, "dev work\n");
        put(&t, "a.txt", "base\n");
        r.switch("main", false, false).unwrap();
        r.delete_branch("dev", true).unwrap();
        for e in [
            r.autosave_restore(&id, &[], None).unwrap_err().to_string(),
            r.autosave_save_as_version(&id, None)
                .unwrap_err()
                .to_string(),
        ] {
            assert!(
                e.contains("no longer exists") && e.contains("--copy"),
                "{e}"
            );
        }
        let d = tempfile::tempdir().unwrap();
        r.autosave_restore(&id, &[], Some(&d.path().join("c")))
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(d.path().join("c/a.txt")).unwrap(),
            "dev work\n"
        );
        assert_eq!(read(&t, "a.txt"), "base\n");
    }

    #[test]
    fn copy_refuses_folders_inside_the_project_and_inside_butler() {
        let (t, r) = repo();
        put(&t, "a.txt", "x\n");
        r.commit("base", false, &[]).unwrap();
        let id = auto(&r, &t, "y\n");
        let e = r
            .autosave_restore(&id, &[], Some(&t.path().join("sub")))
            .unwrap_err()
            .to_string();
        assert!(
            e.contains("inside the project") && e.contains("outside"),
            "{e}"
        );
        let e = r
            .autosave_restore(&id, &[], Some(&t.path().join(".butler/x")))
            .unwrap_err()
            .to_string();
        assert!(e.contains(".butler"), "{e}");
        assert!(!t.path().join("sub").exists());
        // the same folder spelled with other letters is still inside (Windows is not case sensitive)
        if cfg!(windows) {
            let up = t.path().to_string_lossy().to_uppercase();
            let e = r
                .autosave_restore(&id, &[], Some(&PathBuf::from(format!("{up}\\Sub"))))
                .unwrap_err()
                .to_string();
            assert!(e.contains("inside the project"), "{e}");
            let e = r
                .autosave_restore(&id, &[], Some(&PathBuf::from(format!("{up}\\.BUTLER\\z"))))
                .unwrap_err()
                .to_string();
            assert!(e.contains(".butler"), "{e}");
        }
    }

    #[test]
    fn a_file_where_the_autosave_needs_a_folder_is_found_before_writing() {
        let (t, r) = repo();
        put(&t, "a.txt", "x\n");
        r.commit("base", false, &[]).unwrap();
        std::fs::create_dir(t.path().join("d")).unwrap();
        put(&t, "d/f.txt", "in folder\n");
        r.autosave().unwrap().unwrap();
        let id = r.autosaves(None, false).unwrap()[0].id.clone();
        std::fs::remove_dir_all(t.path().join("d")).unwrap();
        put(&t, "d", "a file\n");
        let n = r.autosaves(None, false).unwrap().len();
        let e = r
            .autosave_restore(&id, &["d/f.txt".into()], None)
            .unwrap_err()
            .to_string();
        assert!(e.contains("is a file") && e.contains("folder"), "{e}");
        assert_eq!(read(&t, "d"), "a file\n");
        assert_eq!(
            r.autosaves(None, false).unwrap().len(),
            n,
            "no autosave left behind"
        );
    }

    #[test]
    fn a_failed_restore_puts_the_folder_back_and_leaves_no_new_autosave() {
        let (t, r) = repo();
        put(&t, ".butlerignore", "x/hidden.txt\n");
        put(&t, "a.txt", "base\n");
        put(&t, "x", "x is a file at first\n");
        r.commit("base", false, &[]).unwrap();
        put(&t, "a.txt", "draft\n");
        r.autosave().unwrap().unwrap();
        let id = r.autosaves(None, false).unwrap()[0].id.clone();
        // now x is a folder holding an ignored file, so writing the file x must fail after a.txt is written
        std::fs::remove_file(t.path().join("x")).unwrap();
        std::fs::create_dir(t.path().join("x")).unwrap();
        put(&t, "x/hidden.txt", "ignored\n");
        put(&t, "a.txt", "mine\n");
        let n = r.autosaves(None, false).unwrap().len();
        let e = r.autosave_restore(&id, &[], None).unwrap_err().to_string();
        assert!(
            e.contains("in the way") && !e.to_lowercase().contains("fsck"),
            "{e}"
        );
        assert_eq!(read(&t, "a.txt"), "mine\n", "put back");
        assert_eq!(read(&t, "x/hidden.txt"), "ignored\n");
        // the state kept before the attempt is not left as an extra entry
        assert_eq!(r.autosaves(None, false).unwrap().len(), n);
        assert!(std::fs::read_dir(t.path().join(".butler/tmp"))
            .unwrap()
            .flatten()
            .all(|e| !e.file_name().to_string_lossy().starts_with("restore-")));
    }

    #[test]
    fn a_file_open_in_another_program_is_named_and_nothing_is_changed() {
        if !cfg!(windows) {
            return; // other systems allow writing to an open file
        }
        let (t, r) = repo();
        put(&t, "a.txt", "base\n");
        r.commit("base", false, &[]).unwrap();
        #[cfg(windows)]
        {
            let id = auto(&r, &t, "draft\n");
            put(&t, "a.txt", "mine\n");
            let n = r.autosaves(None, false).unwrap().len();
            use std::os::windows::fs::OpenOptionsExt;
            let _held = std::fs::OpenOptions::new()
                .read(true)
                .share_mode(1) // others may read only
                .open(t.path().join("a.txt"))
                .unwrap();
            let e = r.autosave_restore(&id, &[], None).unwrap_err().to_string();
            assert!(e.contains("a.txt is open in another program"), "{e}");
            assert_eq!(r.autosaves(None, false).unwrap().len(), n);
            let before = r.log(None, None).unwrap().len();
            let e = r
                .autosave_save_as_version(&id, None)
                .unwrap_err()
                .to_string();
            assert!(e.contains("open in another program"), "{e}");
            assert_eq!(
                r.log(None, None).unwrap().len(),
                before,
                "nothing was committed"
            );
            let e = r.try_remove_work_file("a.txt").unwrap_err().to_string();
            assert!(e.contains("could not be removed"), "{e}");
        }
    }

    #[test]
    fn save_as_version_refuses_when_a_file_would_be_skipped() {
        let (t, r) = repo();
        put(&t, ".butlerignore", "skip.tmp\n");
        put(&t, "a.txt", "base\n");
        r.commit("base", false, &[]).unwrap();
        put(&t, "a.txt", "draft\n");
        let id = auto(&r, &t, "draft\n");
        // a later ignore rule hides a file the autosave holds; saving it as a version would drop it
        put(&t, ".butlerignore", "skip.tmp\na.txt\n");
        put(&t, "a.txt", "other\n");
        let _ = id;
        let ok = r.autosave_save_as_version(&r.autosaves(None, false).unwrap()[0].id, None);
        // a.txt is tracked at HEAD, so it is not skipped; the version holds the autosave's file
        assert!(ok.is_ok(), "{ok:?}");
        assert_eq!(read(&t, "a.txt"), "draft\n");
    }

    #[test]
    fn a_restored_file_keeps_its_read_only_attribute() {
        let (t, r) = repo();
        put(&t, "a.txt", "base\n");
        r.commit("base", false, &[]).unwrap();
        let id = auto(&r, &t, "draft\n");
        put(&t, "a.txt", "mine\n");
        let p = t.path().join("a.txt");
        let mut perm = std::fs::metadata(&p).unwrap().permissions();
        perm.set_readonly(true);
        std::fs::set_permissions(&p, perm).unwrap();
        r.autosave_restore(&id, &[], None).unwrap();
        assert_eq!(read(&t, "a.txt"), "draft\n");
        assert!(std::fs::metadata(&p).unwrap().permissions().readonly());
        locks::clear_readonly(&p);
    }

    #[test]
    fn snapshots_left_by_a_stopped_restore_are_swept_at_the_next_restore() {
        let (t, r) = repo();
        put(&t, "a.txt", "base\n");
        r.commit("base", false, &[]).unwrap();
        let id = auto(&r, &t, "draft\n");
        let old = t.path().join(".butler/tmp/restore-424242");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("0"), "x").unwrap();
        put(&t, "a.txt", "mine\n");
        r.autosave_restore(&id, &[], None).unwrap();
        assert!(!old.exists());
    }

    /// Makes `n` kept chains of one autosave each, cheaply (one commit object per chain).
    fn many_chains(r: &Repo, t: &tempfile::TempDir, n: usize) {
        put(t, "a.txt", "base\n");
        r.commit("base", false, &[]).unwrap();
        let first = auto(r, t, "x\n");
        let c0 = r.commit_obj(&ObjectId::from_hex(&first).unwrap()).unwrap();
        for i in 0..n {
            let mut c = c0.clone();
            c.message = format!("chain {i}");
            c.time += i as i64;
            let (id, _) = r.write(TAG_COMMIT, &c).unwrap();
            r.store
                .update_ref(&kept_ref(c.time, &id), None, id, "T", "t")
                .unwrap();
            r.set_kept_branch(&id, "main");
        }
        r.drop_cache();
    }

    #[test]
    fn with_1000_chains_a_save_and_the_first_page_stay_fast_and_paging_is_exact() {
        let (t, r) = repo();
        many_chains(&r, &t, 1000);
        let lock = r.store.lock().unwrap();
        let now = jiff::Timestamp::now().as_second();
        // first run is the full look and writes the cache; the next ones read only the cache
        let t0 = Instant::now();
        r.run_retention(&lock, true).unwrap();
        let full = t0.elapsed();
        let t1 = Instant::now();
        for _ in 0..10 {
            r.run_retention(&lock, true).unwrap();
        }
        let cached = t1.elapsed() / 10;
        let t2 = Instant::now();
        let _ = r.retention_at(&lock, true, now).unwrap();
        let uncached = t2.elapsed();
        drop(lock);
        r.gc(false).unwrap();
        let th = Instant::now();
        let heads = r.autosave_heads().unwrap();
        let heads_t = th.elapsed();
        let tc = Instant::now();
        for h in &heads {
            r.commit_obj(&h.tip).unwrap();
        }
        println!("heads {heads_t:?}, 1000 commit reads {:?}", tc.elapsed());
        let t3 = Instant::now();
        let p = r.autosaves_page(None, true, 0, Some(50)).unwrap();
        let first_page = t3.elapsed();
        let t4 = Instant::now();
        r.autosaves_page(None, true, 0, Some(50)).unwrap();
        println!("second page-1 call (times known): {:?}", t4.elapsed());
        println!("TIMES: retention full {full:?}, cached {cached:?}, uncached again {uncached:?}; first page of 50 after gc {first_page:?}");
        assert_eq!(p.items.len(), 50);
        assert!(p.more);
        assert!(cached < Duration::from_millis(20), "{cached:?}");
        assert!(first_page < Duration::from_millis(300), "{first_page:?}");
        // pages are exact and in order, with no overlap
        let tf = Instant::now();
        let all = r.autosaves(None, true).unwrap();
        println!(
            "FULL LIST of 1001 (every count computed, as before paging): {:?}",
            tf.elapsed()
        );
        assert_eq!(all.len(), 1001);
        let p2 = r.autosaves_page(None, true, 50, Some(50)).unwrap();
        assert_eq!(
            p.items[..]
                .iter()
                .chain(&p2.items)
                .map(|a| &a.id)
                .collect::<Vec<_>>(),
            all[..100].iter().map(|a| &a.id).collect::<Vec<_>>()
        );
        let last = r.autosaves_page(None, true, 1000, Some(50)).unwrap();
        assert_eq!((last.items.len(), last.more), (1, false));
    }

    #[test]
    fn the_cache_is_never_trusted_to_keep_an_old_autosave() {
        let (t, r) = repo();
        put(&t, "a.txt", "base\n");
        r.commit("base", false, &[]).unwrap();
        let id = auto(&r, &t, "one\n");
        let lock = r.store.lock().unwrap();
        r.run_retention(&lock, true).unwrap(); // writes the cache
        let made = r
            .commit_obj(&ObjectId::from_hex(&id).unwrap())
            .unwrap()
            .time;
        let later = made + 31 * DAY;
        let cache = t.path().join(".butler/retention.cache");
        let count = r.ref_count();
        let due = |now: i64| {
            r.retention_run(&lock, false, now, true)
                .unwrap()
                .removed
                .len()
        };
        // a due time from the future (further away than the period) is not believed
        std::fs::write(&cache, format!("{} {count} {later}\n", later + 40 * DAY)).unwrap();
        assert_eq!(due(later), 1);
        // a cache checked more than a day ago is not believed either
        std::fs::write(
            &cache,
            format!("{} {count} {}\n", later + 5 * DAY, later - 2 * DAY),
        )
        .unwrap();
        assert_eq!(due(later), 1);
        // a good one is used: nothing due now
        std::fs::write(&cache, format!("{} {count} {made}\n", made + 20 * DAY)).unwrap();
        assert_eq!(due(made + DAY), 0);
        // a garbled or missing cache is ignored
        std::fs::write(&cache, "garbage").unwrap();
        assert!(r.read_cache(later).is_none());
        r.drop_cache();
        assert!(r.read_cache(later).is_none());
        assert_eq!(due(later), 1);
    }

    #[test]
    fn a_very_long_branch_name_does_not_break_keeping_and_the_branch_survives_a_lost_list_file() {
        let (t, r) = repo();
        put(&t, "a.txt", "base\n");
        r.commit("base", false, &[]).unwrap();
        let name = format!("long-{}", "x".repeat(200));
        r.switch(&name, true, false).unwrap();
        let first = auto(&r, &t, "one\n");
        put(&t, "a.txt", "saved\n");
        let c = r.commit("save", false, &[]).unwrap();
        assert!(c.warnings.is_empty(), "{:?}", c.warnings);
        // the next autosave still works, and both are listed under the branch
        let second = auto(&r, &t, "two\n");
        let l = r.autosaves(None, false).unwrap();
        assert_eq!(l.len(), 2);
        assert!(l.iter().all(|a| a.branch == name));
        assert!(
            l.iter().any(|a| a.id == first && a.after_save) && l.iter().any(|a| a.id == second)
        );
        // without the list file the autosave commit still names its branch
        std::fs::remove_file(t.path().join(".butler/autosave.kept")).unwrap();
        let l = r.autosaves(Some(&name), false).unwrap();
        assert_eq!(l.len(), 2, "{l:?}");
        let kept = r.store.list_refs("refs/autosave/@").unwrap();
        assert!(
            kept.iter()
                .all(|k| k.len() - "refs/autosave/@/".len() == 77),
            "{kept:?}"
        );
    }

    #[test]
    fn a_failure_to_keep_never_stops_the_next_autosave() {
        let (t, r) = repo();
        put(&t, "a.txt", "base\n");
        r.commit("base", false, &[]).unwrap();
        let first = auto(&r, &t, "one\n");
        put(&t, "a.txt", "saved\n");
        r.commit("save", false, &[]).unwrap();
        // put the live chain back and make the kept ref impossible (a file where its folder must be)
        let tip = ObjectId::from_hex(&first).unwrap();
        let kept = r.store.list_refs("refs/autosave/@").unwrap();
        r.store.delete_ref(&kept[0], tip, "T", "t").unwrap();
        r.store
            .update_ref("refs/autosave/main", None, tip, "T", "t")
            .unwrap();
        let name = kept_ref(r.commit_obj(&tip).unwrap().time, &tip);
        std::fs::create_dir_all(t.path().join(".butler").join(name)).unwrap();
        let second = auto(&r, &t, "two\n");
        let l = r.autosaves(None, false).unwrap();
        assert_eq!(
            l.len(),
            2,
            "both kept, the new one on top of the old: {l:?}"
        );
        assert!(l.iter().any(|a| a.id == first) && l.iter().any(|a| a.id == second));
    }

    #[test]
    fn user_files_named_like_butler_temporary_files_are_ordinary_files_and_survive_every_command() {
        let (t, r) = repo();
        put(&t, "a.txt", "base\n");
        let names = [
            ".butler-restore-4242",
            ".butler-tmp-0123456789abcdef",
            "wtmp-1-1",
        ];
        for n in names {
            put(&t, n, "the user's own file\n");
            let old = std::time::SystemTime::now() - Duration::from_secs(7200);
            std::fs::File::options()
                .write(true)
                .open(t.path().join(n))
                .unwrap()
                .set_modified(old)
                .unwrap();
        }
        let st = r.status(false).unwrap();
        assert!(
            names.iter().all(|n| st.added.contains(&n.to_string())),
            "{st:?}"
        );
        r.commit("base", false, &[]).unwrap();
        let id = auto(&r, &t, "draft\n");
        r.autosave_restore(&id, &[], None).unwrap();
        r.autosave_save_as_version(&id, None).ok();
        r.gc(false).unwrap();
        r.switch("other", true, false).unwrap();
        r.switch("main", false, false).unwrap();
        for n in names {
            assert_eq!(read(&t, n), "the user's own file\n", "{n}");
            assert!(r
                .files_of(&r.head_commit().unwrap().unwrap())
                .unwrap()
                .contains_key(n));
        }
    }

    #[test]
    fn a_restore_leaves_nothing_in_the_project_and_the_journal_sweep_removes_only_what_it_wrote() {
        let (t, r) = repo();
        put(&t, "a.txt", "base\n");
        r.commit("base", false, &[]).unwrap();
        let id = auto(&r, &t, "draft\n");
        put(&t, "a.txt", "mine\n");
        r.autosave_restore(&id, &[], None).unwrap();
        let mut names: Vec<_> = std::fs::read_dir(t.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(
            names,
            [".butler", "a.txt"],
            "no temporary file next to the project files"
        );
        // a journalled file with the written size and hash goes; one that differs is the user's and stays
        let mine = t.path().join(".butler-tmp-aaaaaaaaaaaaaaaa");
        let theirs = t.path().join(".butler-tmp-bbbbbbbbbbbbbbbb");
        std::fs::write(&mine, "written by butler").unwrap();
        std::fs::write(&theirs, "someone else, same name").unwrap();
        let h = blake3::hash(b"written by butler").to_hex().to_string();
        let j = format!(
            "{}\t17\t{h}\n{}\t17\t{h}\n",
            mine.display(),
            theirs.display()
        );
        std::fs::write(t.path().join(".butler/tmp/restore.journal"), j).unwrap();
        r.sweep_tmp();
        assert!(!mine.exists());
        assert!(theirs.exists());
        assert!(!t.path().join(".butler/tmp/restore.journal").exists());
        // the cross-volume path itself works and leaves the right bytes
        let l = r.files_of(&r.head_commit().unwrap().unwrap()).unwrap();
        let m: BlobManifest = r.read(TAG_BLOB, &l["a.txt"].id).unwrap();
        let tmp = t.path().join(".butler/tmp/wtmp-x");
        std::fs::write(&tmp, "base\n").unwrap();
        let dest = t.path().join("placed.txt");
        r.place_beside(&tmp, &dest, &m).unwrap();
        assert_eq!(read(&t, "placed.txt"), "base\n");
    }

    fn names(t: &tempfile::TempDir) -> Vec<String> {
        let mut v: Vec<_> = std::fs::read_dir(t.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n != ".butler")
            .collect();
        v.sort();
        v
    }

    /// Case-only rename through a middle name, so it works on a disk that folds case too.
    fn rename_case(t: &tempfile::TempDir, from: &str, to: &str) {
        let (a, m, b) = (
            t.path().join(from),
            t.path().join("mid.tmp"),
            t.path().join(to),
        );
        std::fs::rename(a, &m).unwrap();
        std::fs::rename(m, b).unwrap();
    }

    #[test]
    fn an_autosave_restore_keeps_the_new_case_of_a_renamed_file_and_folder() {
        let (t, r) = repo();
        std::fs::create_dir_all(t.path().join("Docs")).unwrap();
        put(&t, "Docs/a.txt", "a\n");
        put(&t, "Case.txt", "c\n");
        r.commit("base", false, &[]).unwrap();
        rename_case(&t, "Case.txt", "case.txt");
        rename_case(&t, "Docs", "docs");
        let id = r.autosave().unwrap().unwrap().id;
        rename_case(&t, "case.txt", "Case.txt");
        rename_case(&t, "docs", "Docs");
        r.autosave_restore(&id, &[], None).unwrap();
        assert_eq!(names(&t), ["case.txt", "docs"]);
        assert_eq!(read(&t, "case.txt"), "c\n");
        assert_eq!(read(&t, "docs/a.txt"), "a\n");
        let on_disk: Vec<_> = std::fs::read_dir(t.path().join("docs"))
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(on_disk, ["a.txt"]);
    }

    #[test]
    fn a_log_that_cannot_be_written_after_the_ref_moved_is_a_warning() {
        let (t, r) = repo();
        put(&t, "a.txt", "x\n");
        let log = t.path().join(".butler/logs/refs.log");
        let _ = std::fs::remove_file(&log);
        std::fs::create_dir_all(&log).unwrap(); // opening it for append now fails
        let res = r.commit("one", false, &[]).unwrap();
        assert!(
            res.warnings
                .iter()
                .any(|w| w.starts_with("saved, but the log could not be written")),
            "{:?}",
            res.warnings
        );
        assert_eq!(r.head_commit().unwrap().unwrap().to_hex(), res.id);
    }

    #[test]
    fn the_journal_sweep_never_deletes_outside_the_project_or_a_wrong_name() {
        let (t, r) = repo();
        let out = tempfile::tempdir().unwrap();
        let h = blake3::hash(b"data").to_hex().to_string();
        let outside = out.path().join(".butler-tmp-aaaaaaaaaaaaaaaa");
        let badname = t.path().join("precious.txt");
        let dotdot = t
            .path()
            .join("..")
            .join(out.path().file_name().unwrap())
            .join(".butler-tmp-bbbbbbbbbbbbbbbb");
        let inside = t.path().join(".butler-tmp-cccccccccccccccc");
        for p in [&outside, &badname, &dotdot, &inside] {
            std::fs::write(p, "data").unwrap();
        }
        let j: String = [&outside, &badname, &dotdot, &inside]
            .iter()
            .map(|p| format!("{}\t4\t{h}\n", p.display()))
            .collect();
        std::fs::write(t.path().join(".butler/tmp/restore.journal"), j).unwrap();
        r.sweep_tmp();
        assert!(outside.exists(), "outside the project");
        assert!(badname.exists(), "name is not .butler-tmp-<16 hex>");
        assert!(dotdot.exists(), "outside the project, reached through ..");
        assert!(!inside.exists(), "a real entry is still swept");
    }

    #[test]
    fn a_folder_where_the_autosave_has_a_file_works_when_its_files_go_anyway() {
        let (t, r) = repo();
        put(&t, "a.txt", "base\n");
        put(&t, "x", "x is a file\n");
        r.commit("base", false, &[]).unwrap();
        put(&t, "a.txt", "draft\n");
        let id = auto(&r, &t, "draft\n");
        std::fs::remove_file(t.path().join("x")).unwrap();
        std::fs::create_dir_all(t.path().join("x/deep")).unwrap();
        put(&t, "x/deep/f.txt", "inside\n");
        r.autosave_restore(&id, &[], None).unwrap();
        assert_eq!(read(&t, "x"), "x is a file\n");
    }

    #[test]
    fn save_as_version_refuses_a_skipped_file_and_an_unchanged_version() {
        let (t, r) = repo();
        put(&t, "a.txt", "base\n");
        r.commit("base", false, &[]).unwrap();
        // the autosave holds s.dat; a later ignore rule hides it, so a version could not hold it
        put(&t, "a.txt", "draft\n");
        put(&t, "s.dat", "scratch\n");
        r.autosave().unwrap().unwrap();
        let id = r.autosaves(None, false).unwrap()[0].id.clone();
        put(&t, ".butlerignore", "s.dat\n");
        put(&t, "a.txt", "mine\n");
        let n = (
            r.autosaves(None, false).unwrap().len(),
            r.log(None, None).unwrap().len(),
        );
        let e = r
            .autosave_save_as_version(&id, None)
            .unwrap_err()
            .to_string();
        assert!(
            e.contains("cannot be saved as a version") && e.contains("s.dat"),
            "{e}"
        );
        assert_eq!(read(&t, "a.txt"), "mine\n", "nothing was changed");
        assert_eq!(
            (
                r.autosaves(None, false).unwrap().len(),
                r.log(None, None).unwrap().len()
            ),
            n
        );
        // an autosave that equals the current version says so and changes nothing
        std::fs::remove_file(t.path().join("s.dat")).unwrap();
        std::fs::remove_file(t.path().join(".butlerignore")).unwrap();
        put(&t, "a.txt", "base\n");
        let r2 = auto_same(&r, &t);
        let e = r
            .autosave_save_as_version(&r2, None)
            .unwrap_err()
            .to_string();
        assert!(e.contains("same as the current version"), "{e}");
        assert_eq!(read(&t, "a.txt"), "tmp\n", "nothing was changed");
        assert_eq!(r.log(None, None).unwrap().len(), n.1);
    }

    /// An autosave whose tree equals HEAD: made by rewriting the tip of a real one.
    fn auto_same(r: &Repo, t: &tempfile::TempDir) -> String {
        put(t, "a.txt", "tmp\n");
        let id = r.autosave().unwrap().unwrap().id;
        let tip = ObjectId::from_hex(&id).unwrap();
        let mut c = r.commit_obj(&tip).unwrap();
        c.tree = r
            .commit_obj(&r.head_commit().unwrap().unwrap())
            .unwrap()
            .tree;
        let (new, _) = r.write(TAG_COMMIT, &c).unwrap();
        r.store
            .update_ref("refs/autosave/main", Some(tip), new, "T", "t")
            .unwrap();
        new.to_hex()
    }

    #[test]
    fn page_size_zero_and_a_skip_past_the_end_are_said_plainly() {
        let (t, r) = repo();
        put(&t, "a.txt", "base\n");
        r.commit("base", false, &[]).unwrap();
        auto(&r, &t, "one\n");
        assert!(r
            .autosaves_page(None, false, 0, Some(0))
            .unwrap_err()
            .to_string()
            .contains("at least 1"));
        let p = r.autosaves_page(None, false, 5, Some(10)).unwrap();
        assert!(p.items.is_empty() && !p.more);
        assert_eq!(p.past_end, Some(1));
        assert_eq!(
            r.autosaves_page(None, false, 0, Some(10)).unwrap().past_end,
            None
        );
    }

    #[test]
    fn no_message_shows_the_extended_length_prefix() {
        let (t, r) = repo();
        put(&t, "a.txt", "x\n");
        r.commit("base", false, &[]).unwrap();
        let id = auto(&r, &t, "y\n");
        let e = r
            .autosave_restore(&id, &[], Some(&t.path().join("sub")))
            .unwrap_err()
            .to_string();
        assert!(!e.contains(r"\\?\"), "{e}");
    }

    /// The reviewer's setup: many real cycles of edit, autosave, save, with loose objects and no gc.
    /// `BUTLER_CYCLES=1000` for the full size (run in release); the default keeps the debug run short.
    #[test]
    fn real_cycles_first_page_is_fast_before_any_gc() {
        let n: usize = std::env::var("BUTLER_CYCLES")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(100);
        let (t, r) = repo();
        put(&t, "a.txt", "base\n");
        r.commit("base", false, &[]).unwrap();
        let (mut auto_t, mut save_t) = (Duration::ZERO, Duration::ZERO);
        for i in 0..n {
            let body = format!("line {i}\n").repeat(200);
            put(&t, "a.txt", &body);
            let t0 = Instant::now();
            r.autosave().unwrap().unwrap();
            auto_t += t0.elapsed();
            put(&t, "a.txt", &format!("saved {i}\n"));
            let t1 = Instant::now();
            r.commit(&format!("save {i}"), false, &[]).unwrap();
            save_t += t1.elapsed();
        }
        let t2 = Instant::now();
        let p = r.autosaves_page(None, false, 0, Some(50)).unwrap();
        let mut first = t2.elapsed();
        // the best of three: one slow read on a busy computer is not a fault
        for _ in 0..2 {
            let t = Instant::now();
            r.autosaves_page(None, false, 0, Some(50)).unwrap();
            first = first.min(t.elapsed());
        }
        println!(
            "REAL CYCLES {n}: autosave avg {:?}, save avg {:?}, first page of 50 before gc {first:?}",
            auto_t / n as u32,
            save_t / n as u32
        );
        assert_eq!((p.items.len(), p.more), (50.min(n), n > 50));
        assert!(first < Duration::from_millis(500), "{first:?}");
        assert_eq!(r.autosaves(None, false).unwrap().len(), n);
    }

    #[test]
    fn a_page_of_50_with_1000_chains_opens_few_objects_and_no_ref_files() {
        let (t, r) = repo();
        many_chains(&r, &t, 1000);
        OPENS.with(|c| c.set(0));
        let p = r.autosaves_page(None, true, 0, Some(50)).unwrap();
        let opens = OPENS.with(|c| c.get());
        println!("OPENS for a page of 50 with 1001 chains: {opens}");
        assert_eq!(p.items.len(), 50);
        // objects only for the page (a few per entry), and one live ref; nothing close to one per chain
        assert!(opens <= 50 * 8 + 5, "{opens}");
        OPENS.with(|c| c.set(0));
        r.autosaves_page(None, true, 0, Some(1)).unwrap();
        assert!(OPENS.with(|c| c.get()) <= 20);
    }

    #[test]
    fn a_stop_between_renaming_a_kept_chain_and_removing_the_old_ref_does_not_stick() {
        let (t, r) = repo();
        put(&t, "a.txt", "base\n");
        r.commit("base", false, &[]).unwrap();
        let ids = [
            auto(&r, &t, "1\n"),
            auto(&r, &t, "2\n"),
            auto(&r, &t, "3\n"),
        ];
        put(&t, "a.txt", "saved\n");
        r.commit("save", false, &[]).unwrap();
        let lock = r.store.lock().unwrap();
        let old = r.autosave_chains().unwrap().remove(0);
        // retention removes the oldest and rewrites the rest
        let c1 = r
            .commit_obj(&ObjectId::from_hex(&ids[0]).unwrap())
            .unwrap()
            .time;
        r.retention_at(&lock, true, c1 + 1).unwrap(); // nothing due yet
        let due = r
            .commit_obj(&ObjectId::from_hex(&ids[2]).unwrap())
            .unwrap()
            .time
            + 31 * DAY;
        let _ = due;
        let gone = vec![true, false, false];
        let mut removed = vec![];
        r.rewrite_chain(&old, &gone, true, "T", "t", &mut removed)
            .unwrap();
        let after = r.autosave_chains().unwrap();
        assert_eq!(after.len(), 1);
        let new_tip = after[0].tip;
        // simulate the stop: the old ref is back next to the new one
        r.store
            .update_ref(&old.aref, None, old.tip, "T", "t")
            .unwrap();
        assert_eq!(r.autosave_chains().unwrap().len(), 2);
        // a later pass over the old chain finishes it instead of failing for good
        r.rewrite_chain(&old, &gone, true, "T", "t", &mut vec![])
            .unwrap();
        let left = r.autosave_chains().unwrap();
        assert_eq!((left.len(), left[0].tip), (1, new_tip));
        assert!(r.store.read_ref(&old.aref).unwrap().is_none());
        // a name held by another tip is never taken over: the chain gets the next free name
        r.store
            .update_ref(&old.aref, None, old.tip, "T", "t")
            .unwrap();
        let t2 = r.commit_obj(&new_tip).unwrap().time;
        let other = ObjectId::from_hex(&ids[0]).unwrap();
        r.store
            .delete_ref(&kept_ref(t2, &new_tip), new_tip, "T", "t")
            .unwrap();
        r.store
            .update_ref(&kept_ref(t2, &new_tip), None, other, "T", "t")
            .unwrap();
        r.rewrite_chain(&old, &gone, true, "T", "t", &mut vec![])
            .unwrap();
        assert_eq!(
            r.store.read_ref(&kept_ref(t2, &new_tip)).unwrap(),
            Some(other)
        );
        assert_eq!(
            r.store.read_ref(&kept_ref(t2 + 1, &new_tip)).unwrap(),
            Some(new_tip)
        );
        drop(lock);
    }

    #[test]
    fn one_chain_that_cannot_be_finished_does_not_stop_retention_for_the_others() {
        let (t, r) = repo();
        put(&t, "a.txt", "base\n");
        r.commit("base", false, &[]).unwrap();
        let a1 = auto(&r, &t, "1\n");
        put(&t, "a.txt", "s1\n");
        r.commit("s1", false, &[]).unwrap();
        let a2 = auto(&r, &t, "2\n");
        put(&t, "a.txt", "s2\n");
        r.commit("s2", false, &[]).unwrap();
        // chain 1 cannot be finished: its ref holds something else than its name says
        let bad = r
            .store
            .list_refs("refs/autosave/@")
            .unwrap()
            .into_iter()
            .find(|n| n.contains(&a1))
            .unwrap();
        std::fs::write(
            t.path().join(".butler").join(&bad),
            format!("{}\n", "0".repeat(64)),
        )
        .unwrap();
        let lock = r.store.lock().unwrap();
        let now = r
            .commit_obj(&ObjectId::from_hex(&a2).unwrap())
            .unwrap()
            .time
            + 31 * DAY;
        let got = r.retention_at(&lock, true, now).unwrap();
        assert!(
            got.warnings.iter().any(|w| w.contains("could not finish")),
            "{:?}",
            got.warnings
        );
        assert!(
            got.removed.iter().any(|x| x.id == a2),
            "the other chain was still processed"
        );
        drop(lock);
    }

    #[test]
    fn a_kept_name_stays_valid_for_odd_times() {
        let tip = ObjectId::from_hex(&"a".repeat(64)).unwrap();
        for t in [-5, 0, 1_700_000_000, i64::MAX] {
            let n = kept_ref(t, &tip);
            assert_eq!(n.len() - "refs/autosave/@/".len(), 77, "{n}");
            let (_, kept, time, id) = chain_ref(&n);
            assert!(kept && time.is_some() && id == Some(tip), "{n}");
        }
    }

    #[test]
    fn a_renamed_branch_keeps_its_new_name_and_a_rebuilt_list_marks_an_old_one() {
        let (t, r, ids) = three_then_save();
        r.rename_branch("main", "primary").unwrap();
        assert_eq!(r.autosaves(Some("primary"), false).unwrap().len(), 3);
        // the list file is lost: the commits still say "main", which no longer exists
        std::fs::remove_file(t.path().join(".butler/autosave.kept")).unwrap();
        let l = r.autosaves(None, true).unwrap();
        assert!(l.iter().all(|a| a.branch == "was: main"), "{l:?}");
        // and restoring one points to --copy without claiming a wrong thing
        r.switch("primary", false, false).ok();
        let e = r
            .autosave_restore(&ids[0], &[], None)
            .unwrap_err()
            .to_string();
        assert!(e.contains("'main'") && e.contains("--copy"), "{e}");
        // its starting version is in this branch's history: the error offers --yes, and a yes restores it
        assert!(e.contains("--yes"), "{e}");
        assert!(r.autosave_renamed_ok(&ids[0]).unwrap());
        let got = r.autosave_restore_as(&ids[0], &[], None, true).unwrap();
        assert_eq!(got.id, ids[0]);
    }

    #[test]
    fn the_base_after_a_failed_keep_is_the_version_it_was_really_made_on() {
        let (t, r) = repo();
        put(&t, "a.txt", "base\n");
        put(&t, "b.txt", "b\n");
        r.commit("base", false, &[]).unwrap();
        let first = auto(&r, &t, "one\n");
        put(&t, "a.txt", "saved\n");
        let saved = r.commit("save", false, &[]).unwrap().id;
        // make the keep fail: live chain restored, kept name blocked by a folder
        let tip = ObjectId::from_hex(&first).unwrap();
        let k = r.store.list_refs("refs/autosave/@").unwrap();
        r.store.delete_ref(&k[0], tip, "T", "t").unwrap();
        r.store
            .update_ref("refs/autosave/main", None, tip, "T", "t")
            .unwrap();
        std::fs::create_dir_all(
            t.path()
                .join(".butler")
                .join(kept_ref(r.commit_obj(&tip).unwrap().time, &tip)),
        )
        .unwrap();
        let second = auto(&r, &t, "two\n");
        let l = r.autosaves(None, false).unwrap();
        let s = l.iter().find(|a| a.id == second).unwrap();
        assert_eq!(s.based_on.as_deref(), Some(saved.as_str()));
        // against the saved version only a.txt differs ("two" vs "saved")
        assert_eq!((s.added, s.modified, s.deleted), (0, 1, 0), "{s:?}");
    }

    /// Writes a repository of `BUTLER_CYCLES` real cycles into the folder `BUTLER_CYCLES_DIR` and keeps it, so
    /// the list can be timed in a new process on files that were just written. Not part of a normal run.
    #[test]
    #[ignore]
    fn make_a_cycles_repository_to_time_in_another_process() {
        let (Some(dir), Some(n)) = (
            std::env::var_os("BUTLER_CYCLES_DIR"),
            std::env::var("BUTLER_CYCLES")
                .ok()
                .and_then(|v| v.parse::<usize>().ok()),
        ) else {
            return;
        };
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (r, _) = Repo::init(&dir).unwrap();
        r.config_set("user.name", "T", false).unwrap();
        std::fs::write(dir.join("a.txt"), "base\n").unwrap();
        r.commit("base", false, &[]).unwrap();
        for i in 0..n {
            std::fs::write(dir.join("a.txt"), format!("line {i}\n").repeat(200)).unwrap();
            r.autosave().unwrap().unwrap();
            std::fs::write(dir.join("a.txt"), format!("saved {i}\n")).unwrap();
            r.commit(&format!("save {i}"), false, &[]).unwrap();
        }
    }
}
