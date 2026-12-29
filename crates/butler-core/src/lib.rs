//! Repository API: init, commit, log, show, restore, fsck (SPEC §13). M1 scope.
use butler_adapters::Registry;
use butler_chunker::{chunk_file, Mode};
use butler_store::{atomic_write, RepoLock, Store};
use butler_types::*;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeMap, BinaryHeap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use unicode_normalization::UnicodeNormalization;

mod autosave;
mod branch;
mod clinical;
mod config;
pub use config::{
    package_owner, update_dir, update_dir_existing, update_dir_path, update_managed_by,
    update_mode, user_config_get, user_config_list, user_config_set, PackageOwner, UpdateMode,
    GUI_LANGUAGES,
};
mod diff;
mod git;
mod graph;
mod history;
mod html;
mod ignore_rules;
mod index;
mod links;
mod locks;
mod merge;
mod prov;
mod recover;
mod registry;
mod retention;
mod review;
mod sign;
mod status;
mod sync;
mod undo;
mod walk;
pub use autosave::{AutosaveDrop, AutosaveInfo, AutosavePage, AutosaveRestore, Engine};
pub use branch::{BranchInfo, GraphRow, RefInfo};
pub use clinical::AuditReport;
#[doc(hidden)]
pub use diff::ADDED_BYTES_READ;
pub use diff::{DiffOpts, FileDiff, Left, Preview};
pub use git::{GitExport, LFS_THRESHOLD};
pub use graph::{EdgeKind, GraphEdge, GraphLane, GraphLayout, GraphNode, GRAPH_COLOURS};
pub use history::{Blame, BlameLine, SearchHit, SearchOpts};
pub use html::render as render_html;
pub use ignore_rules::{IgnoreAdded, IgnoreText};
use index::{IEntry, Index};
pub use merge::{ConflictInfo, MergeResult};
pub use prov::{RerunResult, RunResult};
pub use recover::{Discarded, RecoverResult, Unfinished};
pub use registry::ExternalInfo;
pub use retention::{RemovedAutosave, Retention};
pub use review::ReviewInfo;
pub use sign::{fingerprint, VerifyResult};
pub use status::Status;
pub use sync::{GcResult, PullResult, PushResult};
pub use undo::StashInfo;
use walk::WFile;

pub const DIR: &str = ".butler";
const FORMAT: &str = "butler-repo 1\n";

#[cfg(feature = "test-hooks")]
fn hook(point: &str) {
    if std::env::var("BUTLER_CRASH_AT").as_deref() == Ok(point) {
        std::process::exit(86);
    }
}
#[cfg(not(feature = "test-hooks"))]
fn hook(_: &str) {}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Config {
    pub user: User,
    pub core: Core,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct User {
    pub name: String,
    pub email: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Core {
    pub device_id: String,
}

#[derive(Debug)]
pub struct Repo {
    pub root: PathBuf,
    pub store: Store,
    pub config: Config,
}

#[derive(Debug, Serialize)]
pub struct CommitResult {
    pub id: String,
    pub files: usize,
    pub new_objects: usize,
    pub warnings: Vec<String>,
    /// With `--amend`: the changed files of the folder that went into the version; all of them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub amended_files: Vec<String>,
    /// Changed `phi` files that the de-identification check cannot read (clinical profile, FR-20); all of them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unchecked_phi: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct FileChange {
    pub path: String,
    pub status: &'static str,
    pub old_size: Option<u64>,
    pub new_size: Option<u64>,
    /// Share of new chunks already present in the old version (binary view, SPEC §8.4).
    pub chunks_reused_pct: Option<u32>,
}

/// A version needs a message that says something: empty or only white space is refused (FR-38). Autosaves, merges,
/// stashes and the other messages Butler makes itself do not come through here.
pub(crate) fn need_message(m: &str) -> Result<()> {
    if m.trim().is_empty() {
        return Err(Error::User(
            "a version needs a message that says what changed: butler commit -m \"Fix the dosing table\" (in Alfred, type it in the message box)".into(),
        ));
    }
    Ok(())
}

/// Result of storing one file.
struct Stored {
    id: ObjectId,
    content_hash: ObjectId,
    fresh: usize,
}

#[derive(Clone, Copy, Debug)]
struct Leaf {
    kind: EntryKind,
    id: ObjectId,
    #[cfg_attr(not(unix), allow(dead_code))]
    exec: bool,
}

/// Internal options of one commit.
#[derive(Clone, Default)]
struct CommitOpts {
    /// Second parent of a merge commit.
    theirs: Option<ObjectId>,
    /// Run record of `butler run`.
    prov: Option<ObjectId>,
    /// Write to `refs/autosave/<branch>` instead of moving the branch.
    autosave: bool,
    /// Only explicit commits report this here; merge, undo and watch warn separately.
    pdf_warning: Option<String>,
    allow_stale_proxy: bool,
    /// Reason for change (`meta.reason`); needed in the clinical profile.
    reason: Option<String>,
    /// Justification that lets a commit pass the de-identification check; it is logged.
    deid_override: Option<String>,
    /// Replace this version (the branch tip) with the working tree; its parents and author are kept.
    amend: Option<ObjectId>,
    /// Store the working tree under this `refs/stash/` name instead of moving the branch.
    stash: Option<String>,
}

/// Proxy rule of SPEC §8.7: a changed source needs a proxy that changed in the same commit and is not
/// older than the source. Returns one message per missing or stale proxy pattern.
fn stale_proxies(
    attrs: &butler_policy::Attrs,
    flat: &BTreeMap<String, Leaf>,
    changed: &HashSet<&str>,
    mtime: &BTreeMap<&str, i64>,
) -> Vec<String> {
    let mut out = vec![];
    for src in changed {
        let proxies = attrs.resolve(src).proxy;
        if proxies.is_empty() {
            continue;
        }
        let name = src.rsplit('/').next().unwrap_or(src);
        let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
        for pat in proxies {
            let want = pat.replace("{stem}", stem);
            let Ok(g) = globset::GlobBuilder::new(&want)
                .literal_separator(true)
                .build()
            else {
                continue;
            };
            let m = g.compile_matcher();
            let fresh = flat.keys().any(|k| {
                m.is_match(k.as_str())
                    && changed.contains(k.as_str())
                    && mtime.get(k.as_str()).unwrap_or(&i64::MAX) >= mtime.get(src).unwrap_or(&0)
            });
            if !fresh {
                out.push(format!("{src} changed but {want} was not updated"));
            }
        }
    }
    out.sort();
    out
}

fn rand_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = blake3::Hasher::new();
    for _ in 0..2 {
        h.update(
            &std::collections::hash_map::RandomState::new()
                .build_hasher()
                .finish()
                .to_le_bytes(),
        );
    }
    h.update(&std::process::id().to_le_bytes());
    if let Ok(d) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        h.update(&d.as_nanos().to_le_bytes());
    }
    h.finalize().to_hex()[..32].to_string()
}

/// The time of a new version. A test-hooks build (never the released program) can fix it with `BUTLER_TEST_COMMIT_TIME`
/// (Unix seconds, shown in UTC), so that the pictures of the guide repeat byte for byte.
fn commit_clock() -> jiff::ZonedDateTime {
    #[cfg(feature = "test-hooks")]
    if let Some(t) = std::env::var("BUTLER_TEST_COMMIT_TIME")
        .ok()
        .and_then(|v| v.parse::<i64>().ok())
        .and_then(|s| jiff::Timestamp::from_second(s).ok())
    {
        return t.to_zoned_datetime(jiff::tz::TimeZone::UTC);
    }
    jiff::ZonedDateTime::now()
}

/// Warn when `path` looks like a cloud-synced folder (SPEC §10.5).
pub fn cloud_warning(path: &Path) -> Option<String> {
    let p = path.to_string_lossy().to_lowercase();
    let parts = [
        "onedrive",
        "dropbox",
        "google drive",
        "my drive",
        "icloud drive",
    ];
    let env_hit = ["OneDrive", "OneDriveCommercial", "OneDriveConsumer"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .any(|v| !v.is_empty() && p.starts_with(&v.to_lowercase()));
    (env_hit || parts.iter().any(|x| p.contains(x))).then(|| {
        format!(
            "{} is inside a cloud-synced folder; partial sync can corrupt .butler/. Keep the repository on a local disk and use a folder remote in the cloud folder",
            path.display()
        )
    })
}

fn nfc(s: &str) -> String {
    s.nfc().collect()
}

/// Reject path parts that are unsafe to write (SPEC N8).
pub fn check_component(name: &str) -> Result<()> {
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && matches!(stem.as_bytes()[3], b'1'..=b'9'));
    let bad = name.is_empty()
        || name == "."
        || name == ".."
        || name.contains(['/', '\0'])
        || (cfg!(windows) && name.contains(['\\', ':']))
        || name.ends_with('.')
        || name.ends_with(' ')
        || reserved;
    if bad {
        return Err(Error::Policy(format!(
            "unsafe file name '{name}' in a stored tree; refusing to write it"
        )));
    }
    Ok(())
}

/// The entry in `dir` whose name differs from `name` only by case (as the disk spells it), if any.
fn case_variant(dir: &Path, name: &str) -> Option<fs::DirEntry> {
    fs::read_dir(dir).ok()?.flatten().find(|e| {
        let n = e.file_name().to_string_lossy().into_owned();
        n != name && n.to_lowercase() == name.to_lowercase()
    })
}

/// `base/k` with each folder spelled as the disk has it when only its case differs (a folder keeps its case).
fn fold_dirs(base: &Path, k: &str) -> PathBuf {
    let mut cur = base.to_path_buf();
    let n = k.matches('/').count();
    for (i, part) in k.split('/').enumerate() {
        let exact = i == n || fs::symlink_metadata(cur.join(part)).is_ok();
        match case_variant(&cur, part).filter(|e| !exact && e.file_type().is_ok_and(|t| t.is_dir()))
        {
            Some(e) => cur.push(e.file_name()),
            None => cur.push(part),
        }
    }
    cur
}

/// A file or link beside `dest` with the same name in another case.
fn case_sibling(dest: &Path) -> Option<PathBuf> {
    let name = dest.file_name()?.to_string_lossy().into_owned();
    let e = case_variant(dest.parent()?, &name)?;
    (!e.file_type().ok()?.is_dir()).then(|| e.path())
}

fn norm_user_path(p: &str) -> Result<String> {
    let p = p.replace('\\', "/");
    norm_relative_path(&p)
}

// Prefer a literal backslash in a stored Unix name over the portable separator spelling.
fn norm_restore_path(p: &str, files: &BTreeMap<String, Leaf>) -> Result<String> {
    if cfg!(unix) && p.contains('\\') {
        let literal = norm_relative_path(p)?;
        if files.contains_key(&literal)
            || files.keys().any(|k| k.starts_with(&format!("{literal}/")))
        {
            return Ok(literal);
        }
    }
    norm_user_path(p)
}

fn norm_relative_path(p: &str) -> Result<String> {
    if p.starts_with('/')
        || (p.as_bytes().get(1) == Some(&b':')
            && (cfg!(windows) || p.as_bytes().get(2) == Some(&b'/')))
    {
        return Err(Error::User(format!(
            "path '{p}' is absolute; use a path relative to the repository root"
        )));
    }
    let mut parts = vec![];
    for c in p.split('/') {
        match c {
            "" | "." => {}
            ".." => {
                return Err(Error::User(format!(
                    "path '{p}' goes outside the repository; use a path inside it"
                )))
            }
            c => parts.push(nfc(c)),
        }
    }
    Ok(parts.join("/"))
}

impl Repo {
    pub fn init(path: &Path) -> Result<(Repo, Vec<String>)> {
        fs::create_dir_all(path).map_err(|e| Error::io(path, e))?;
        let root = std::path::absolute(path).map_err(|e| Error::io(path, e))?;
        let dir = root.join(DIR);
        if dir.exists() {
            return Err(Error::User(format!(
                "{} is already a repository; nothing to do",
                root.display()
            )));
        }
        for d in [
            "refs/branches",
            "refs/tags",
            "refs/milestones",
            "objects/loose",
            "tmp",
            "logs",
        ] {
            fs::create_dir_all(dir.join(d)).map_err(|e| Error::io(dir.join(d), e))?;
        }
        let device_id = rand_id();
        let tmp = dir.join("tmp");
        let w = |name: &str, data: &[u8]| atomic_write(&tmp, &dir.join(name), data);
        w("HEAD", b"ref: refs/branches/main\n")?;
        w(
            "config.toml",
            format!("[core]\ndevice_id = \"{device_id}\"\n").as_bytes(),
        )?;
        w("FORMAT", FORMAT.as_bytes())?; // last: its presence marks a complete repository
        let warn: Vec<String> = cloud_warning(&root).into_iter().collect();
        let config = config::load(&dir)?;
        Ok((
            Repo {
                store: Store::new(&dir),
                root,
                config,
            },
            warn,
        ))
    }

    /// Open the repository at or above `start` (SPEC §13.1).
    pub fn discover(start: &Path) -> Result<Repo> {
        let start = std::path::absolute(start).map_err(|e| Error::io(start, e))?;
        let mut cur = Some(start.as_path());
        while let Some(d) = cur {
            if d.join(DIR).join("FORMAT").is_file() {
                return Repo::open(d);
            }
            cur = d.parent();
        }
        Err(Error::User(format!(
            "{} is not inside a Butler repository; run `butler init` first or pass --repo",
            start.display()
        )))
    }

    pub fn open(root: &Path) -> Result<Repo> {
        let dir = root.join(DIR);
        let f =
            fs::read_to_string(dir.join("FORMAT")).map_err(|e| Error::io(dir.join("FORMAT"), e))?;
        let major: u32 = f
            .split_whitespace()
            .nth(1)
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        if f.split_whitespace().next() != Some("butler-repo") || major != 1 {
            return Err(Error::User(format!(
                "repository format '{}' is not supported by this version; upgrade Butler",
                f.trim()
            )));
        }
        let config = config::load(&dir)?;
        Ok(Repo {
            root: root.to_path_buf(),
            store: Store::new(dir),
            config,
        })
    }

    pub fn head_ref(&self) -> Result<String> {
        let p = self.store.root.join("HEAD");
        let s = fs::read_to_string(&p).map_err(|e| Error::io(&p, e))?;
        s.trim()
            .strip_prefix("ref: ")
            .map(str::to_string)
            .ok_or_else(|| Error::User("HEAD is detached; switch to a branch first".into()))
    }

    pub fn head_commit(&self) -> Result<Option<ObjectId>> {
        self.store.read_ref(&self.head_ref()?)
    }

    fn read<T: for<'de> Deserialize<'de>>(&self, tag: &str, id: &ObjectId) -> Result<T> {
        autosave::count_open();
        decode(&self.store.get(tag, id)?)
    }
    fn write<T: Serialize>(&self, tag: &str, o: &T) -> Result<(ObjectId, bool)> {
        let b = encode(o)?;
        let id = ObjectId::of(tag, &b);
        Ok((id, self.store.put(tag, id, &b)?))
    }
    pub fn commit_obj(&self, id: &ObjectId) -> Result<Commit> {
        self.read(TAG_COMMIT, id)
    }

    // ---- commit -------------------------------------------------------

    fn store_bytes_manifest(&self, bytes: &[u8], new: &mut usize) -> Result<ObjectId> {
        let cid = chunk_id(bytes);
        *new += self.store.put(TAG_CHUNK, cid, bytes)? as usize;
        let n = bytes.len() as u32;
        let m = BlobManifest {
            v: 1,
            size: bytes.len() as u64,
            content_hash: ObjectId(*blake3::hash(bytes).as_bytes()),
            chunks: vec![ChunkRef { id: cid, len: n }],
            chunking: ChunkingInfo {
                algo: "whole".into(),
                min: n,
                avg: n,
                max: n,
            },
            extra: BTreeMap::new(),
        };
        let (id, fresh) = self.write(TAG_BLOB, &m)?;
        *new += fresh as usize;
        Ok(id)
    }

    /// Chunk and store one file. `None` when the file kept changing while read (SPEC §13.3).
    fn store_file(&self, path: &Path, mode: Mode) -> Result<Option<Stored>> {
        for _ in 0..2 {
            let f = File::open(path).map_err(|e| Error::io(path, e))?;
            let md = f.metadata().map_err(|e| Error::io(path, e))?;
            let (size, mtime) = (md.len(), md.modified().ok());
            let mut hasher = blake3::Hasher::new();
            let mut chunks = vec![];
            let mut total = 0u64;
            let mut fail: Option<Error> = None;
            let mut fresh = 0usize;
            let params = chunk_file(f, size, mode, |c| {
                hasher.update(c);
                total += c.len() as u64;
                let id = chunk_id(c);
                match self.store.put(TAG_CHUNK, id, c) {
                    Ok(n) => fresh += n as usize,
                    Err(e) => {
                        fail = Some(e);
                        return Err(std::io::Error::other("store"));
                    }
                }
                chunks.push(ChunkRef {
                    id,
                    len: c.len() as u32,
                });
                Ok(())
            });
            if let Some(e) = fail {
                return Err(e);
            }
            let params = params.map_err(|e| Error::io(path, e))?;
            let md2 = fs::metadata(path).map_err(|e| Error::io(path, e))?;
            if total != size || md2.len() != size || md2.modified().ok() != mtime {
                continue;
            }
            let content_hash = ObjectId(*hasher.finalize().as_bytes());
            let m = BlobManifest {
                v: 1,
                size,
                content_hash,
                chunks,
                chunking: ChunkingInfo {
                    algo: params.algo.into(),
                    min: params.min,
                    avg: params.avg,
                    max: params.max,
                },
                extra: BTreeMap::new(),
            };
            let (id, n) = self.write(TAG_BLOB, &m)?;
            return Ok(Some(Stored {
                id,
                content_hash,
                fresh: fresh + n as usize,
            }));
        }
        Ok(None)
    }

    fn store_walked(
        &self,
        f: &WFile,
        idx: &Index,
        attrs: &butler_policy::Attrs,
    ) -> Result<Option<Stored>> {
        if let Some(e) = idx.fresh(f) {
            if let Some(b) = e.blob.filter(|b| self.store.has(b)) {
                return Ok(Some(Stored {
                    id: b,
                    content_hash: e.content_hash,
                    fresh: 0,
                }));
            }
        }
        if f.symlink {
            let t = links::link_bytes(&f.abs)?;
            let mut n = 0;
            let id = self.store_bytes_manifest(&t, &mut n)?;
            return Ok(Some(Stored {
                id,
                content_hash: ObjectId(*blake3::hash(&t).as_bytes()),
                fresh: n,
            }));
        }
        let mode = Mode::parse(attrs.resolve(&f.rel).chunker.as_deref());
        self.store_file(&f.abs, mode)
    }

    fn build_tree(&self, items: Vec<(String, Leaf)>, new: &mut usize) -> Result<ObjectId> {
        let mut entries = vec![];
        let mut groups: BTreeMap<String, Vec<(String, Leaf)>> = BTreeMap::new();
        for (p, l) in items {
            match p.split_once('/') {
                None => entries.push(TreeEntry {
                    name: p,
                    kind: l.kind,
                    id: l.id,
                    exec: l.exec,
                    format: None,
                    extra: BTreeMap::new(),
                }),
                Some((d, rest)) => groups
                    .entry(d.to_string())
                    .or_default()
                    .push((rest.to_string(), l)),
            }
        }
        for (d, sub) in groups {
            let id = self.build_tree(sub, new)?;
            entries.push(TreeEntry {
                name: d,
                kind: EntryKind::Dir,
                id,
                exec: false,
                format: None,
                extra: BTreeMap::new(),
            });
        }
        entries.sort_by(|a, b| a.name.as_bytes().cmp(b.name.as_bytes()));
        let (id, n) = self.write(
            TAG_TREE,
            &Tree {
                v: 1,
                entries,
                extra: BTreeMap::new(),
            },
        )?;
        *new += n as usize;
        Ok(id)
    }

    /// Commit changes (SPEC §13.3). No staging area. With `paths`, only those paths are committed;
    /// other changes stay in the working tree.
    pub fn commit(
        &self,
        message: &str,
        allow_empty: bool,
        paths: &[String],
    ) -> Result<CommitResult> {
        self.commit_with(message, allow_empty, paths, false, None, None)
    }

    /// `commit`, with `allow_stale_proxy` to override `commit.require_proxies` (SPEC §8.7).
    pub fn commit_with(
        &self,
        message: &str,
        allow_empty: bool,
        paths: &[String],
        allow_stale_proxy: bool,
        reason: Option<&str>,
        deid_override: Option<&str>,
    ) -> Result<CommitResult> {
        need_message(message)?;
        self.refuse_stopped()?;
        let plain = CommitOpts {
            pdf_warning: self.pdf_setting_warning()?,
            allow_stale_proxy,
            reason: reason.map(String::from),
            deid_override: deid_override.map(String::from),
            ..Default::default()
        };
        let Some(st) = self.merge_state()? else {
            return self.commit_inner(message, allow_empty, paths, plain);
        };
        if !paths.is_empty() {
            return Err(Error::User(
                "a merge is in progress: commit everything with `butler commit -m \"...\"` (no paths), or run `butler merge --abort`".into(),
            ));
        }
        let open: Vec<&str> = st
            .conflicts
            .iter()
            .filter(|c| !c.resolved)
            .map(|c| c.path.as_str())
            .collect();
        if !open.is_empty() {
            return Err(Error::Conflict(format!(
                "{} unresolved conflict(s): {}. Fix each file, then run `butler resolve <path>`; or run `butler merge --abort`.",
                open.len(),
                open.join(", ")
            )));
        }
        let opts = CommitOpts {
            // a revert or pick has one parent; a merge records the other branch too
            theirs: (!st.single_parent).then_some(st.theirs),
            ..plain
        };
        // the version and the end of the merge stand or fall together if the command is stopped
        let lock = self.lock_clean()?;
        self.transact("merge_commit", "", "The commit of the merge", |_| {
            let r = self.commit_locked(&lock, message, true, &[], opts)?;
            self.clear_merge_state()?;
            Ok(r)
        })
    }

    fn commit_inner(
        &self,
        message: &str,
        allow_empty: bool,
        paths: &[String],
        o: CommitOpts,
    ) -> Result<CommitResult> {
        let lock = self.lock_clean()?;
        self.commit_locked(&lock, message, allow_empty, paths, o)
    }

    /// `commit_inner` for a caller that already holds the repository lock.
    fn commit_locked(
        &self,
        _lock: &RepoLock,
        message: &str,
        allow_empty: bool,
        paths: &[String],
        o: CommitOpts,
    ) -> Result<CommitResult> {
        let CommitOpts {
            theirs,
            prov,
            autosave,
            pdf_warning,
            allow_stale_proxy,
            reason,
            deid_override,
            amend,
            stash,
        } = o;
        // Autosaves and stashes skip the policy checks; a stash never touches the autosave ref.
        let quiet = autosave || stash.is_some();
        let clinical = self.is_clinical()?;
        if clinical && !quiet && theirs.is_none() && prov.is_none() {
            self.check_reason(reason.as_deref())?;
        }
        let branch_ref = self.head_ref()?;
        let branch_tip = self.store.read_ref(&branch_ref)?;
        let old = amend.map(|o| self.commit_obj(&o)).transpose()?;
        // An autosave goes on a hidden ref and never moves the branch (SPEC §13.2, M9).
        let mut keep_warning = None;
        let (head_ref, expected, parent) = if autosave {
            let name = format!(
                "refs/autosave/{}",
                branch_ref.trim_start_matches("refs/branches/")
            );
            let cur = self.store.read_ref(&name)?;
            let mut base = match cur {
                Some(a) if branch_tip.is_none_or(|b| self.is_ancestor(&b, &a).unwrap_or(false)) => {
                    Some(a)
                }
                _ => branch_tip,
            };
            // A chain the new autosave does not continue is kept first, so it is never overwritten. If it
            // cannot be kept, the new autosave goes on top of it: nothing is lost and saving never stops.
            if let Some(a) = cur.filter(|a| base != Some(*a)) {
                if let Err(e) =
                    self.keep_autosaves(branch_ref.trim_start_matches("refs/branches/"), a)
                {
                    base = Some(a);
                    keep_warning = autosave::warn_once(format!(
                        "earlier autosaves could not be moved aside ({e}); new ones are added on top of them"
                    ));
                }
            }
            (name, cur, base)
        } else if let Some(s) = &stash {
            (s.clone(), self.store.read_ref(s)?, branch_tip)
        } else if let (Some(o), Some(old)) = (amend, &old) {
            if branch_tip != Some(o) {
                return Err(Error::User(
                    "the latest version changed; run the command again".into(),
                ));
            }
            (branch_ref.clone(), branch_tip, old.parents.first().copied())
        } else {
            (branch_ref.clone(), branch_tip, branch_tip)
        };
        let head_files = match parent {
            Some(p) => self.files_of(&p)?,
            None => BTreeMap::new(),
        };
        let ignore = butler_policy::Ignore::load(&self.root)?;
        let walked = walk::walk(&self.root, &ignore, &head_files)?;
        self.sweep_tmp();
        let mut idx = Index::load(&self.store);
        let sel: Vec<String> = paths
            .iter()
            .map(|p| norm_user_path(p))
            .collect::<Result<_>>()?;
        let under = |s: &str, k: &str| s.is_empty() || k == s || k.starts_with(&format!("{s}/"));
        let hit = |rel: &str| sel.iter().any(|s| under(s, rel));
        let mut flat: BTreeMap<String, Leaf> = BTreeMap::new();
        if !sel.is_empty() {
            for s in &sel {
                if !walked.files.iter().any(|f| under(s, &f.rel))
                    && !head_files.keys().any(|k| under(s, k))
                {
                    return Err(Error::User(format!(
                        "'{s}' matches no file; check the path with `butler status`"
                    )));
                }
            }
            flat = head_files
                .iter()
                .filter(|(k, _)| !hit(k))
                .map(|(k, v)| (k.clone(), *v))
                .collect();
        }
        use rayon::prelude::*;
        let (attrs, _) = butler_policy::Attrs::load(&self.root)?;
        let chosen: Vec<&WFile> = walked
            .files
            .iter()
            .filter(|f| sel.is_empty() || hit(&f.rel))
            .collect();
        let results: Vec<Result<(&WFile, Option<Stored>)>> = chosen
            .par_iter()
            .map(|f| self.store_walked(f, &idx, &attrs).map(|s| (*f, s)))
            .collect();
        let (mut new, mut warnings, mut files) = (
            0usize,
            keep_warning.into_iter().collect::<Vec<String>>(),
            0usize,
        );
        warnings.extend(pdf_warning);
        if !quiet {
            if let Some(p) = parent {
                let n = self
                    .files_of_all(&p)?
                    .keys()
                    .filter(|k| butler_policy::reserved(k))
                    .count();
                if n > 0 {
                    warnings.push(format!("{n} file(s) of another version control system (.git and the like) are left out of this version; your folder is unchanged and older versions keep them. If a password or key was in them, replace it"));
                }
            }
        }
        for r in results {
            let (f, s) = r?;
            match s {
                None => warnings.push(format!("{}: file is being written; skipped", f.rel)),
                Some(s) => {
                    new += s.fresh;
                    files += 1;
                    let kind = if f.symlink {
                        EntryKind::Symlink
                    } else {
                        EntryKind::File
                    };
                    flat.insert(
                        f.rel.clone(),
                        Leaf {
                            kind,
                            id: s.id,
                            exec: f.exec,
                        },
                    );
                    idx.entries.insert(
                        f.rel.clone(),
                        IEntry {
                            size: f.size,
                            mtime_ns: f.mtime_ns,
                            content_hash: s.content_hash,
                            blob: Some(s.id),
                        },
                    );
                }
            }
        }
        let present: HashSet<&str> = walked.files.iter().map(|f| f.rel.as_str()).collect();
        // a stored link that Butler could not make here is not in the folder, and is kept as it is (unless a
        // folder or file of the same name is there now: a version never holds `l` and `l/x`)
        let skipped = self.skipped_links()?;
        for k in skipped.iter().filter(|k| present.contains(k.as_str())) {
            self.forget_skipped(k); // it is here now (made or replaced by hand): no longer a link we could not make
        }
        for k in &skipped {
            if let Some(l) = head_files.get(k).filter(|l| l.kind == EntryKind::Symlink) {
                let below = format!("{k}/");
                if !present.contains(k.as_str()) && !flat.keys().any(|p| p.starts_with(&below)) {
                    flat.entry(k.clone()).or_insert(*l);
                }
            }
        }
        idx.entries.retain(|k, _| present.contains(k.as_str()));
        if theirs.is_none() && !quiet && amend.is_none() {
            let changed: Vec<String> = flat
                .iter()
                .filter(|(k, l)| head_files.get(*k).is_none_or(|h| h.id != l.id))
                .map(|(k, _)| k.clone())
                .collect();
            let bad = self.unlocked_changes(&changed)?;
            if !bad.is_empty() {
                let msg = format!(
                    "changed without a lock: {}. Run `butler lock <path>` before editing these files",
                    bad.join(", ")
                );
                if self.config_get("commit.enforce_locks")?.as_deref() == Some("true") {
                    return Err(Error::Policy(msg));
                }
                warnings.push(msg);
            }
        }
        let mut deid_used: Option<(String, Vec<String>)> = None;
        if clinical && !quiet && theirs.is_none() {
            let mut found = vec![];
            for (k, _) in flat
                .iter()
                .filter(|(k, l)| head_files.get(*k).is_none_or(|h| h.id != l.id))
            {
                found.extend(self.deid_findings(k, attrs.resolve(k).phi)?);
            }
            if !found.is_empty() {
                match deid_override.as_deref().map(str::trim) {
                    Some(j) if j.chars().count() >= 10 => {
                        warnings.push(format!("de-identification check overridden: {}", found.join("; ")));
                        deid_used = Some((j.to_string(), found));
                    }
                    Some(_) => {
                        return Err(Error::Policy(
                            "--deid-override needs a justification of 10 characters at least".into(),
                        ))
                    }
                    None => {
                        return Err(Error::Policy(format!(
                            "de-identification check failed: {}. Remove the identifiers, or commit with --deid-override \"<justification>\"",
                            found.join("; ")
                        )))
                    }
                }
            }
        }
        let mut unchecked_phi: Vec<String> = vec![];
        if clinical && !quiet {
            // changed against the first parent (also in a merge). A renamed file with the same content saves
            // nothing new: a new path whose content is that of a path of the parent that is gone from this version
            let gone: HashSet<ObjectId> = head_files
                .iter()
                .filter(|(hk, _)| !flat.contains_key(*hk))
                .map(|(_, h)| h.id)
                .collect();
            let moved = |k: &str, l: &Leaf| !head_files.contains_key(k) && gone.contains(&l.id);
            unchecked_phi = self.unchecked_phi_of(
                flat.iter()
                    .filter(|(k, l)| {
                        head_files.get(*k).is_none_or(|h| h.id != l.id) && !moved(k, l)
                    })
                    .map(|(k, _)| k.as_str()),
                &attrs,
            );
            if !unchecked_phi.is_empty() {
                warnings.push(Self::unchecked_phi_text(&unchecked_phi));
            }
        }
        if !quiet {
            let changed: HashSet<&str> = flat
                .iter()
                .filter(|(k, l)| head_files.get(*k).is_none_or(|h| h.id != l.id))
                .map(|(k, _)| k.as_str())
                .collect();
            let mtime: BTreeMap<&str, i64> = walked
                .files
                .iter()
                .map(|f| (f.rel.as_str(), f.mtime_ns))
                .collect();
            let stale = stale_proxies(&attrs, &flat, &changed, &mtime);
            if !stale.is_empty() {
                let msg = stale.join("; ");
                if !allow_stale_proxy
                    && self.config_get("commit.require_proxies")?.as_deref() == Some("true")
                {
                    return Err(Error::Policy(format!(
                        "{msg}. Update the exports, or commit with --allow-stale-proxy"
                    )));
                }
                warnings.extend(stale);
            }
        }
        let tree = self.build_tree(flat.into_iter().collect(), &mut new)?;
        hook("after_chunks");
        match parent {
            Some(p) => {
                if !allow_empty && self.commit_obj(&p)?.tree == tree {
                    return Err(Error::User(
                        "nothing to commit: the working tree matches HEAD".into(),
                    ));
                }
            }
            None if autosave && files == 0 => {
                return Err(Error::User("nothing to commit: no files yet".into()));
            }
            None => {}
        }
        let now = commit_clock();
        let who = Person {
            name: self.config.user.name.clone(),
            email: self.config.user.email.clone(),
        };
        let mut meta = BTreeMap::new();
        if let Some(r) = &reason {
            meta.insert("reason".to_string(), Value::Text(r.trim().to_string()));
        }
        if prov.is_some() {
            meta.insert("kind".to_string(), Value::Text("run".into()));
        }
        if let (true, Some(b)) = (autosave, branch_tip) {
            // the version this autosave is really based on (a chain can continue after a save)
            meta.insert("base".to_string(), Value::Text(b.to_hex()));
        }
        if autosave {
            // the branch an autosave belongs to, so a kept chain still knows it if the list file is lost
            meta.insert(
                "branch".to_string(),
                Value::Text(branch_ref.trim_start_matches("refs/branches/").to_string()),
            );
        }
        meta.insert(
            "butler_version".to_string(),
            Value::Text(env!("CARGO_PKG_VERSION").into()),
        );
        meta.insert(
            "device".to_string(),
            Value::Text(self.config.core.device_id.clone()),
        );
        let mut c = Commit {
            v: 1,
            tree,
            parents: parent.into_iter().chain(theirs).collect(),
            author: old
                .as_ref()
                .map_or_else(|| who.clone(), |o| o.author.clone()),
            committer: who.clone(),
            time: now.timestamp().as_second(),
            tz_offset_min: (now.offset().seconds() / 60) as i16,
            message: message.to_string(),
            kind: if autosave {
                CommitKind::Autosave
            } else if theirs.is_some() {
                CommitKind::Merge
            } else {
                CommitKind::Normal
            },
            meta,
            prov,
            sig: None,
            extra: BTreeMap::new(),
        };
        if !quiet {
            match Self::sign_id(&sign::unsigned_commit_id(&c)?)? {
                Some(s) => c.sig = Some(s),
                None if clinical => warnings.push(
                    "this commit is not signed; make a key with `butler keys generate`".into(),
                ),
                None => {}
            }
        }
        let (id, n) = self.write(TAG_COMMIT, &c)?;
        new += n as usize;
        hook("before_ref_update");
        let log_err = self.store.update_ref_logged(
            &head_ref,
            expected,
            id,
            &who.name,
            if autosave {
                "autosave"
            } else if stash.is_some() {
                "stash"
            } else if old.is_some() {
                "amend"
            } else {
                "commit"
            },
        )?;
        // the version exists once the ref has moved: a log that cannot be written is a warning, not a failure
        if let Some(e) = log_err {
            warnings.push(format!("saved, but the log could not be written ({e})"));
        }
        if !quiet {
            // The autosaves of this branch outlive the save: the chain moves to a kept ref (never pushed),
            // and retention removes it later. Copy first, delete second: a stop in between loses nothing.
            let branch = branch_ref.trim_start_matches("refs/branches/");
            let a = format!("refs/autosave/{branch}");
            if clinical {
                // never moved or deleted silently: they stay, and the user is told how to remove them
                if self.store.read_ref(&a)?.is_some() {
                    if let Some(n) = self.autosaves_left_note()? {
                        warnings.push(n);
                    }
                }
            } else if let Some(cur) = self.store.read_ref(&a)? {
                hook("before_keep_autosave");
                match self.keep_autosaves(branch, cur) {
                    Ok(()) => {
                        hook("after_keep_autosave");
                        match self.store.delete_ref(&a, cur, &who.name, "commit") {
                            Ok(()) => {}
                            Err(e @ Error::Integrity(_)) => return Err(e),
                            Err(e) => warnings.push(format!(
                                "saved, but the old autosave chain could not be cleaned up ({e})"
                            )),
                        }
                    }
                    Err(e) => warnings.push(format!(
                        "the autosaves of this branch could not be kept ({e}); they stay where they are"
                    )),
                }
            }
        }
        idx.save(&self.store);
        if autosave {
            self.note_autosave_time(c.time);
        }
        // retention after each commit; a failure here must not undo the commit
        match self.run_retention(_lock, true) {
            Ok(r) => warnings.extend(r.warnings),
            Err(e) => warnings.push(format!("retention skipped: {e}")),
        }
        if clinical && !quiet {
            self.audit(
                "commit",
                json!({"commit": id.to_hex(), "ref": branch_ref, "message": message, "reason": reason}),
            )?;
            if !unchecked_phi.is_empty() {
                self.audit(
                    "unchecked_phi",
                    json!({"commit": id.to_hex(), "files": unchecked_phi}),
                )?;
            }
            if let Some((j, f)) = deid_used {
                self.audit(
                    "deid_override",
                    json!({"commit": id.to_hex(), "justification": j, "findings": f}),
                )?;
            }
        }
        Ok(CommitResult {
            id: id.to_hex(),
            files,
            new_objects: new,
            warnings,
            unchecked_phi,
            amended_files: vec![],
        })
    }

    // ---- revisions and trees ----------------------------------------------

    pub fn resolve(&self, rev: &str) -> Result<ObjectId> {
        let (base, back) = match rev.split_once('~') {
            Some((b, n)) => (
                b,
                n.parse::<usize>()
                    .map_err(|_| Error::User(format!("bad revision '{rev}'; use HEAD~2 style")))?,
            ),
            None => (rev, 0),
        };
        let mut id = if base == "HEAD" {
            self.head_commit()?
                .ok_or_else(|| Error::User("no commits yet; run `butler commit` first".into()))?
        } else if let Some(i) = ["branches", "milestones", "tags"].iter().find_map(|k| {
            self.store
                .read_ref(&format!("refs/{k}/{base}"))
                .ok()
                .flatten()
        }) {
            self.peel(i)?
        } else if let Some(i) = ObjectId::from_hex(base).filter(|i| self.store.has(i)) {
            i
        } else {
            self.store.resolve_prefix(base)?
        };
        for _ in 0..back {
            id = *self
                .commit_obj(&id)?
                .parents
                .first()
                .ok_or_else(|| Error::User(format!("'{rev}' goes before the first commit")))?;
        }
        self.commit_obj(&id)
            .map_err(|_| Error::User(format!("'{rev}' is not a commit")))?;
        Ok(id)
    }

    fn flatten(&self, tree: &ObjectId) -> Result<BTreeMap<String, Leaf>> {
        self.flatten_tree(tree, false)
    }

    fn flatten_tree(&self, tree: &ObjectId, for_work: bool) -> Result<BTreeMap<String, Leaf>> {
        let mut out = BTreeMap::new();
        let mut stack = vec![(String::new(), *tree)];
        while let Some((pre, t)) = stack.pop() {
            let tr: Tree = self.read(TAG_TREE, &t)?;
            for e in tr.entries {
                let p = if pre.is_empty() {
                    e.name.clone()
                } else {
                    format!("{pre}/{}", e.name)
                };
                // Once joined, a separator inside a name looks like a real directory,
                // and an empty top-level directory disappears entirely.
                if for_work && (e.name.is_empty() || e.name.contains('/')) {
                    return Err(Error::Policy(format!(
                        "'{}' has an empty name or a separator inside a name. Do not trust the folder, the remote or the version that holds this path",
                        Self::names_text(&[p])
                    )));
                }
                if e.kind == EntryKind::Dir {
                    stack.push((p, e.id));
                } else {
                    out.insert(
                        p,
                        Leaf {
                            kind: e.kind,
                            id: e.id,
                            exec: e.exec,
                        },
                    );
                }
            }
        }
        Ok(out)
    }

    /// The files of a version that Butler works with: the paths of other version control systems (FR-34) that
    /// a version made before that rule can hold are left out. Nothing writes or compares them.
    fn files_of(&self, commit: &ObjectId) -> Result<BTreeMap<String, Leaf>> {
        let mut f = self.flatten_tree(&self.commit_obj(commit)?.tree, true)?;
        f.retain(|k, _| !butler_policy::reserved(k));
        Ok(f)
    }

    /// Every file a version holds, for `show`, `log`, `diff` and blame: old versions keep their copy.
    fn files_of_all(&self, commit: &ObjectId) -> Result<BTreeMap<String, Leaf>> {
        self.flatten(&self.commit_obj(commit)?.tree)
    }

    // ---- log / show --------------------------------------------------------

    fn under(&self, commit: &ObjectId, p: &str) -> Result<BTreeMap<String, ObjectId>> {
        let pre = format!("{p}/");
        Ok(self
            .files_of_all(commit)?
            .into_iter()
            .filter(|(k, _)| k == p || k.starts_with(&pre))
            .map(|(k, l)| (k, l.id))
            .collect())
    }

    /// History newest first. With `path`, only commits that change it (exact renames are not followed yet; M2).
    pub fn log(&self, path: Option<&str>, limit: Option<usize>) -> Result<Vec<(ObjectId, Commit)>> {
        let path = path.map(norm_user_path).transpose()?;
        let mut heap = BinaryHeap::new();
        let mut seen = HashSet::new();
        if let Some(h) = self.head_commit()? {
            heap.push((self.commit_obj(&h)?.time, h));
            seen.insert(h);
        }
        let mut out = vec![];
        while let Some((_, id)) = heap.pop() {
            let c = self.commit_obj(&id)?;
            for p in &c.parents {
                if seen.insert(*p) {
                    heap.push((self.commit_obj(p)?.time, *p));
                }
            }
            if let Some(p) = &path {
                let here = self.under(&id, p)?;
                let mut changed = c.parents.is_empty() && !here.is_empty();
                for par in &c.parents {
                    changed |= self.under(par, p)? != here;
                }
                if !changed {
                    continue;
                }
            }
            out.push((id, c));
            if limit.is_some_and(|n| out.len() >= n) {
                break;
            }
        }
        Ok(out)
    }

    pub fn show(&self, rev: &str) -> Result<(ObjectId, Commit, Vec<FileChange>)> {
        let id = self.resolve(rev)?;
        let c = self.commit_obj(&id)?;
        let new = self.flatten(&c.tree)?;
        let old = match c.parents.first() {
            Some(p) => self.files_of_all(p)?,
            None => BTreeMap::new(),
        };
        let manifest = |l: &Leaf| self.read::<BlobManifest>(TAG_BLOB, &l.id);
        let mut out = vec![];
        for (p, l) in &new {
            match old.get(p) {
                None => out.push(FileChange {
                    path: p.clone(),
                    status: "added",
                    old_size: None,
                    new_size: Some(manifest(l)?.size),
                    chunks_reused_pct: None,
                }),
                Some(o) if o.id != l.id => {
                    let (om, nm) = (manifest(o)?, manifest(l)?);
                    let have: HashSet<_> = om.chunks.iter().map(|c| c.id).collect();
                    let pct = if nm.chunks.is_empty() {
                        100
                    } else {
                        (nm.chunks.iter().filter(|c| have.contains(&c.id)).count() * 100
                            / nm.chunks.len()) as u32
                    };
                    out.push(FileChange {
                        path: p.clone(),
                        status: "modified",
                        old_size: Some(om.size),
                        new_size: Some(nm.size),
                        chunks_reused_pct: Some(pct),
                    });
                }
                _ => {}
            }
        }
        for (p, l) in &old {
            if !new.contains_key(p) {
                out.push(FileChange {
                    path: p.clone(),
                    status: "deleted",
                    old_size: Some(manifest(l)?.size),
                    new_size: None,
                    chunks_reused_pct: None,
                });
            }
        }
        out.sort_by(|a, b| a.path.cmp(&b.path));
        Ok((id, c, out))
    }

    // ---- restore ---------------------------------------------------------------

    /// The content hash of a file, or of the target text of a link (never of what a link points to).
    fn content_hash_of_file(p: &Path) -> Option<ObjectId> {
        if links::is_link(p) {
            let b = links::link_bytes(p).ok()?;
            return Some(ObjectId(*blake3::hash(&b).as_bytes()));
        }
        let mut f = File::open(p).ok()?;
        let mut h = blake3::Hasher::new();
        std::io::copy(&mut f, &mut h).ok()?;
        Some(ObjectId(*h.finalize().as_bytes()))
    }

    /// Write one stored file to `dest` through a temporary file, checking its hash (SPEC §13.2). The temporary
    /// file is in `.butler/tmp` and is renamed into place, so the project folder never holds one. When `dest`
    /// is on another volume (a junction or mount) the rename cannot work: the bytes are then written beside
    /// `dest` under a random name, listed in `.butler/tmp/restore.journal` first, and `sweep_tmp` removes such a
    /// file after a stop only when its size and hash are the ones that were written.
    fn write_leaf(&self, dest: &Path, k: &str, l: &Leaf, m: &BlobManifest) -> Result<()> {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        links::refuse_reserved(dest, k)?;
        links::refuse_link_above(dest, k)?;
        if l.kind == EntryKind::Symlink {
            return self.write_link(dest, k, m);
        }
        if let Some(d) = dest.parent() {
            fs::create_dir_all(d).map_err(|e| Error::io(d, e))?;
        }
        let tdir = self.store.root.join("tmp");
        fs::create_dir_all(&tdir).map_err(|e| Error::io(&tdir, e))?;
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp = tdir.join(format!("wtmp-{}-{n}", std::process::id()));
        {
            let mut f = File::create(&tmp).map_err(|e| Error::io(&tmp, e))?;
            let mut h = blake3::Hasher::new();
            for c in &m.chunks {
                let data = self.store.get(TAG_CHUNK, &c.id)?;
                h.update(&data);
                f.write_all(&data).map_err(|e| Error::io(&tmp, e))?;
            }
            f.sync_all().map_err(|e| Error::io(&tmp, e))?;
            if ObjectId(*h.finalize().as_bytes()) != m.content_hash {
                let _ = fs::remove_file(&tmp);
                return Err(Error::Integrity(format!(
                    "{k}: restored bytes do not match the stored hash"
                )));
            }
        }
        locks::clear_readonly(dest);
        links::clear_dir_link(dest);
        if let Err(first) = butler_store::retry_busy(|| fs::rename(&tmp, dest)) {
            let placed = self.place_beside(&tmp, dest, m);
            let _ = fs::remove_file(&tmp);
            placed.map_err(|_| Error::io(dest, first))?;
        }
        butler_store::tick();
        if dest == self.root.join(k) {
            self.forget_skipped(k); // a file now, no longer a link we could not make
        }
        #[cfg(unix)]
        if l.exec {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(dest, fs::Permissions::from_mode(0o755));
        }
        #[cfg(not(unix))]
        let _ = l;
        Ok(())
    }

    /// A stored link: made beside nothing else, in `.butler/tmp`, then renamed into place (a link is the old
    /// one or the new one, never missing). Without the right to make links the path is freed instead: a file of
    /// another version must never stay there.
    fn write_link(&self, dest: &Path, k: &str, m: &BlobManifest) -> Result<()> {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let mut target = vec![];
        for c in &m.chunks {
            target.extend(self.store.get(TAG_CHUNK, &c.id)?);
        }
        if ObjectId(*blake3::hash(&target).as_bytes()) != m.content_hash {
            return Err(Error::Integrity(format!(
                "{k}: restored bytes do not match the stored hash"
            )));
        }
        let bad = |e| Error::io(dest, e);
        // not allowed here (checked at the real attempt, per link): the path stays free. It is remembered
        // first: if that fails, nothing is freed.
        let skip = || -> Result<()> {
            self.note_skipped(k, dest == self.root.join(k))?;
            if links::here(dest, k).is_some_and(|m| !m.is_dir()) {
                locks::clear_readonly(dest);
                butler_store::retry_busy(|| links::remove_path(dest)).map_err(bad)?;
            }
            Ok(())
        };
        if links::forbidden() {
            return skip();
        }
        if let Some(d) = dest.parent() {
            fs::create_dir_all(d).map_err(|e| Error::io(d, e))?;
        }
        let tdir = self.store.root.join("tmp");
        fs::create_dir_all(&tdir).map_err(|e| Error::io(&tdir, e))?;
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp = tdir.join(format!("wtmp-{}-l{n}", std::process::id()));
        let _ = links::remove_path(&tmp);
        match links::make_link(&tmp, &target, dest) {
            Ok(()) => {}
            Err(e) if links::not_allowed(&e) => return skip(),
            Err(e) => return Err(bad(e)),
        }
        locks::clear_readonly(dest);
        links::clear_dir_link(dest);
        if let Err(first) = butler_store::retry_busy(|| fs::rename(&tmp, dest)) {
            // another volume, or a folder in the way (which is never removed)
            let r = (|| {
                if links::here(dest, k).is_some_and(|m| !m.is_dir()) {
                    links::remove_path(dest)?;
                }
                links::make_link(dest, &target, dest)
            })();
            let _ = links::remove_path(&tmp);
            match r {
                Ok(()) => {}
                Err(e) if links::not_allowed(&e) => return skip(),
                Err(_) => return Err(Error::io(dest, first)),
            }
        }
        if dest == self.root.join(k) {
            self.forget_skipped(k);
        }
        butler_store::tick();
        Ok(())
    }

    /// Fallback of `write_leaf` for a target on another volume: copy beside it (random name, `create_new`,
    /// journalled first), then rename within that folder.
    fn place_beside(&self, tmp: &Path, dest: &Path, m: &BlobManifest) -> std::io::Result<()> {
        use std::io::Write as _;
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let id =
            blake3::hash(format!("{nanos}-{}-{}", std::process::id(), dest.display()).as_bytes());
        let side = dest.with_file_name(format!(".butler-tmp-{}", &id.to_hex()[..16]));
        let mut j = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.store.root.join("tmp").join("restore.journal"))?;
        writeln!(
            j,
            "{}\t{}\t{}",
            side.display(),
            m.size,
            m.content_hash.to_hex()
        )?;
        j.sync_all()?;
        let r = (|| {
            let mut out = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&side)?;
            std::io::copy(&mut File::open(tmp)?, &mut out)?;
            out.sync_all()?;
            drop(out);
            butler_store::retry_busy(|| fs::rename(&side, dest))
        })();
        if r.is_err() {
            let _ = fs::remove_file(&side); // a file this call created, under a name nobody else can have
        }
        r
    }

    /// Remove what a stopped write left behind. Only things Butler made: files in `.butler/tmp` that are old,
    /// and the files named in the journal when their size and hash are what was written. The caller holds the
    /// repository lock. Nothing is ever chosen in the project folder by name.
    pub(crate) fn sweep_tmp(&self) {
        let tdir = self.store.root.join("tmp");
        for e in fs::read_dir(&tdir).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            let old = e
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|a| a.as_secs() >= 3600);
            if n.starts_with("wtmp-") && old {
                let _ = fs::remove_file(e.path());
            }
        }
        let jp = tdir.join("restore.journal");
        let Ok(text) = fs::read_to_string(&jp) else {
            return;
        };
        let mut keep = String::new();
        for l in text.lines() {
            let mut it = l.split('\t');
            let (Some(p), Some(size), Some(hash)) = (it.next(), it.next(), it.next()) else {
                continue;
            };
            let p = PathBuf::from(p);
            // The journal is a plain file: only a path of the form .butler-tmp-<16 hex>, a real file (not a
            // link) whose folder is inside the project after resolving links, may ever be deleted.
            let named = p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                n.strip_prefix(".butler-tmp-")
                    .is_some_and(|h| h.len() == 16 && h.bytes().all(|b| b.is_ascii_hexdigit()))
            });
            let inside = p.parent().is_some_and(|d| {
                autosave::is_inside(&autosave::resolved(d), &autosave::resolved(&self.root))
            });
            let plain = fs::symlink_metadata(&p).is_ok_and(|m| m.is_file());
            if !(named && inside && plain) {
                continue; // dropped from the journal, never deleted
            }
            match fs::metadata(&p) {
                Err(_) => {} // already gone: the entry is done
                Ok(md) => {
                    let ours = md.is_file()
                        && size.parse::<u64>().ok() == Some(md.len())
                        && Self::content_hash_of_file(&p).is_some_and(|h| h.to_hex() == hash);
                    if !ours || fs::remove_file(&p).is_err() {
                        // not what was written (or cannot go now): never deleted; the entry is dropped when
                        // the file is not ours, kept when it may be removed later
                        if ours {
                            keep.push_str(l);
                            keep.push('\n');
                        }
                    }
                }
            }
        }
        if keep.is_empty() {
            let _ = fs::remove_file(&jp);
        } else {
            let _ = fs::write(&jp, keep);
        }
    }

    /// Write files from `rev` (default HEAD), byte-identical (SPEC §13.2). Returns (restored paths, warnings).
    pub fn restore(
        &self,
        paths: &[String],
        rev: Option<&str>,
        to: Option<&Path>,
        force: bool,
    ) -> Result<(Vec<String>, Vec<String>)> {
        // the whole folder is not rewritten while a stopped change waits for `butler recover`; single files may
        if to.is_none()
            && paths
                .iter()
                .any(|p| norm_user_path(p).is_ok_and(|p| p.is_empty()))
        {
            self.refuse_stopped()?;
        }
        self.clear_skipped();
        let r = self.restore_inner(paths, rev, to, force)?;
        self.audit(
            "restore",
            json!({"rev": rev, "paths": paths, "to": to.map(|p| p.display().to_string()), "force": force}),
        )?;
        Ok(r)
    }

    fn restore_inner(
        &self,
        paths: &[String],
        rev: Option<&str>,
        to: Option<&Path>,
        force: bool,
    ) -> Result<(Vec<String>, Vec<String>)> {
        let target = self.resolve(rev.unwrap_or("HEAD"))?;
        let files = self.files_of(&target)?;
        let head_files = match self.head_commit()? {
            Some(h) => self.files_of(&h)?,
            None => BTreeMap::new(),
        };
        let mut picked: Vec<(&String, &Leaf)> = vec![];
        for p in paths {
            let p = norm_restore_path(p, &files)?;
            let before = picked.len();
            for (k, l) in &files {
                if p.is_empty() || *k == p || k.starts_with(&format!("{p}/")) {
                    picked.push((k, l));
                }
            }
            if picked.len() == before {
                return Err(Error::User(format!(
                    "'{p}' is not in that revision; list its files with `butler diff --root <version> --stat`"
                )));
            }
        }
        let base = to
            .map(Path::to_path_buf)
            .unwrap_or_else(|| self.root.clone());
        // Check stored names before the case probe or any access to the destination.
        for k in files.keys() {
            links::refuse_reserved(&base.join(k), k)?;
        }
        // Reserved names (CON, NUL, ...) are refused for every picked file in both cases.
        for (k, _) in &picked {
            k.split('/').try_for_each(check_component)?;
        }
        let (mut done, mut warns) = (vec![], vec![]);
        // Check everything first so a refusal leaves the tree untouched.
        let mut plan = vec![];
        // a disk that tells case apart behaves as one that folds it: a folder keeps the spelling it has, and a
        // file of the same name in another case is replaced by the new one (never two spellings left)
        let sens = to.is_none() && !picked.is_empty() && {
            let t = self.store.root.join("tmp");
            let _ = fs::create_dir_all(&t);
            !merge::folds_case(&t)
        };
        for (k, l) in picked {
            let (dest, sib) = if sens {
                let d = fold_dirs(&base, k);
                let s = case_sibling(&d);
                (d, s)
            } else {
                (base.join(k), None)
            };
            let m: BlobManifest = self.read(TAG_BLOB, &l.id)?;
            let seen = sib.as_deref().unwrap_or(&dest);
            if links::here(seen, k).is_some_and(|m| !m.is_dir()) && !force {
                let cur = Self::content_hash_of_file(seen);
                let ok = cur == Some(m.content_hash)
                    || (to.is_none()
                        && head_files.get(k.as_str()).is_some_and(|h| {
                            self.read::<BlobManifest>(TAG_BLOB, &h.id)
                                .map(|hm| Some(hm.content_hash) == cur)
                                .unwrap_or(false)
                        }));
                if !ok {
                    return Err(Error::User(format!(
                        "{}: file has changes that are not committed; commit them, or use --force to overwrite",
                        dest.display()
                    )));
                }
            }
            plan.push((k.clone(), dest, *l, m, sib));
        }
        self.check_root_case(plan.iter().map(|p| &p.0))?;
        if to.is_none() {
            let keys: Vec<String> = plan.iter().map(|p| p.0.clone()).collect();
            if let Some(k) = self.open_elsewhere(&keys).first() {
                return Err(Error::User(format!(
                    "{k} is open in another program; close it, then restore again. Nothing was changed"
                )));
            }
        }
        plan.sort_by_key(|p| p.2.kind == EntryKind::Symlink); // links last (a link to a folder, on Windows)
                                                              // every path is looked at before the first is written: a refusal leaves the folder as it was
        for p in &plan {
            links::refuse_reserved(&p.1, &p.0)?;
            links::refuse_link_above(&p.1, &p.0)?;
        }
        for (k, dest, l, m, sib) in plan {
            self.write_leaf(&dest, &k, &l, &m)?;
            if let Some(s) = sib {
                let rel = s.strip_prefix(&self.root).unwrap_or(&s).to_string_lossy();
                #[cfg(windows)]
                let rel = rel.replace('\\', "/");
                self.try_remove_work_file(&rel)?;
            }
            done.push(k);
        }
        warns.extend(self.take_skipped());
        if to.is_none() {
            self.enforce_readonly();
        }
        Ok((done, warns))
    }

    // ---- fsck ---------------------------------------------------------------------

    /// Check refs and every reachable object. `full` re-hashes all reachable data.
    /// Returns (objects checked, problems).
    pub fn fsck(&self, full: bool) -> Result<(usize, Vec<String>)> {
        let mut problems = vec![];
        let mut checked = 0usize;
        let mut seen: HashSet<ObjectId> = HashSet::new();
        let mut stack: Vec<(ObjectId, String)> = vec![];
        match self.store.pack_indexes() {
            Ok(ps) => {
                for p in ps {
                    checked += 1;
                    if full {
                        if let Err(e) = p.verify() {
                            problems.push(e.to_string());
                        }
                    }
                }
            }
            Err(e) => problems.push(e.to_string()),
        }
        for name in self.store.list_refs("refs")? {
            match self.store.read_ref(&name) {
                Ok(Some(id)) => match self.peel(id) {
                    Ok(c) => stack.push((c, format!("ref {name}"))),
                    Err(e) => problems.push(format!("ref {name}: {e}")),
                },
                Ok(None) => {}
                Err(e) => problems.push(e.to_string()),
            }
        }
        while let Some((id, from)) = stack.pop() {
            if !seen.insert(id) {
                continue;
            }
            checked += 1;
            let c = match self.commit_obj(&id) {
                Ok(c) => c,
                Err(e) => {
                    problems.push(format!("{from} points to a bad commit {id}: {e}"));
                    continue;
                }
            };
            stack.extend(c.parents.iter().map(|p| (*p, format!("commit {id}"))));
            if let Some(p) = c.prov {
                if seen.insert(p) {
                    checked += 1;
                    if let Err(e) = self.read::<ProvRecord>(TAG_PROV, &p) {
                        problems.push(format!("run record of commit {id}: {e}"));
                    }
                }
            }
            let mut trees = vec![c.tree];
            while let Some(t) = trees.pop() {
                if !seen.insert(t) {
                    continue;
                }
                checked += 1;
                let tr = match self.read::<Tree>(TAG_TREE, &t) {
                    Ok(tr) => tr,
                    Err(e) => {
                        problems.push(format!("tree {t}: {e}"));
                        continue;
                    }
                };
                for e in tr.entries {
                    if e.kind == EntryKind::Dir {
                        trees.push(e.id);
                        continue;
                    }
                    if !seen.insert(e.id) {
                        continue;
                    }
                    checked += 1;
                    let m = match self.read::<BlobManifest>(TAG_BLOB, &e.id) {
                        Ok(m) => m,
                        Err(er) => {
                            problems.push(format!("manifest of {}: {er}", e.name));
                            continue;
                        }
                    };
                    let (mut h, mut ok) = (blake3::Hasher::new(), true);
                    for ch in m.chunks {
                        checked += 1;
                        if full {
                            match self.store.get(TAG_CHUNK, &ch.id) {
                                Ok(d) => {
                                    h.update(&d);
                                }
                                Err(er) => {
                                    ok = false;
                                    problems.push(format!("{}: {er}", e.name));
                                }
                            }
                        } else if !self.store.has(&ch.id) {
                            problems.push(format!("{}: chunk {} is missing", e.name, ch.id));
                        }
                    }
                    if full && ok && ObjectId(*h.finalize().as_bytes()) != m.content_hash {
                        problems.push(format!("{}: content hash differs from its chunks", e.name));
                    }
                }
            }
        }
        Ok((checked, problems))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserved_names_rejected() {
        for n in ["CON", "nul.txt", "COM1", "a.", "a ", "..", "a/b"] {
            assert!(check_component(n).is_err(), "{n}");
        }
        for n in ["COM0", "console", "file.txt", "ünï"] {
            assert!(check_component(n).is_ok(), "{n}");
        }
    }

    #[test]
    fn user_paths() {
        assert_eq!(norm_user_path("./a\\b//c").unwrap(), "a/b/c");
        assert!(norm_user_path("../x").is_err());
        assert!(norm_user_path("/x").is_err());
        assert!(norm_user_path("C:/x").is_err());
    }
}
