//! Repository API: init, commit, log, show, restore, fsck (SPEC §13). M1 scope.
use butler_adapters::Registry;
use butler_chunker::{chunk_file, Mode};
use butler_store::{atomic_write, Store};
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
pub use config::{user_config_get, user_config_list, user_config_set};
mod diff;
mod git;
mod html;
mod index;
mod locks;
mod merge;
mod prov;
mod registry;
mod review;
mod sign;
mod status;
mod sync;
mod walk;
pub use branch::{BranchInfo, GraphRow, RefInfo};
pub use clinical::AuditReport;
pub use diff::{DiffOpts, FileDiff, Preview};
pub use git::{GitExport, LFS_THRESHOLD};
pub use html::render as render_html;
use index::{IEntry, Index};
pub use merge::{ConflictInfo, MergeResult};
pub use prov::{RerunResult, RunResult};
pub use registry::ExternalInfo;
pub use review::ReviewInfo;
pub use sign::{fingerprint, VerifyResult};
pub use status::Status;
pub use sync::{GcResult, PullResult, PushResult};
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
    allow_stale_proxy: bool,
    /// Reason for change (`meta.reason`); needed in the clinical profile.
    reason: Option<String>,
    /// Justification that lets a commit pass the de-identification check; it is logged.
    deid_override: Option<String>,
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
        || name.contains(['/', '\\', ':', '\0'])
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

fn norm_user_path(p: &str) -> Result<String> {
    let p = p.replace('\\', "/");
    if p.starts_with('/') || p.as_bytes().get(1) == Some(&b':') {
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
            let t = fs::read_link(&f.abs).map_err(|e| Error::io(&f.abs, e))?;
            let mut n = 0;
            let id = self.store_bytes_manifest(t.to_string_lossy().as_bytes(), &mut n)?;
            return Ok(Some(Stored {
                id,
                content_hash: ObjectId(*blake3::hash(t.to_string_lossy().as_bytes()).as_bytes()),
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
        let plain = CommitOpts {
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
        let r = self.commit_inner(
            message,
            true,
            &[],
            CommitOpts {
                theirs: Some(st.theirs),
                ..plain
            },
        )?;
        self.clear_merge_state()?;
        Ok(r)
    }

    fn commit_inner(
        &self,
        message: &str,
        allow_empty: bool,
        paths: &[String],
        o: CommitOpts,
    ) -> Result<CommitResult> {
        let CommitOpts {
            theirs,
            prov,
            autosave,
            allow_stale_proxy,
            reason,
            deid_override,
        } = o;
        let clinical = self.is_clinical()?;
        if clinical && !autosave && theirs.is_none() && prov.is_none() {
            self.check_reason(reason.as_deref())?;
        }
        let _lock = self.store.lock()?;
        let branch_ref = self.head_ref()?;
        let branch_tip = self.store.read_ref(&branch_ref)?;
        // An autosave goes on a hidden ref and never moves the branch (SPEC §13.2, M9).
        let (head_ref, expected, parent) = if autosave {
            let name = format!(
                "refs/autosave/{}",
                branch_ref.trim_start_matches("refs/branches/")
            );
            let cur = self.store.read_ref(&name)?;
            let base = match cur {
                Some(a) if branch_tip.is_none_or(|b| self.is_ancestor(&b, &a).unwrap_or(false)) => {
                    Some(a)
                }
                _ => branch_tip,
            };
            (name, cur, base)
        } else {
            (branch_ref.clone(), branch_tip, branch_tip)
        };
        let head_files = match parent {
            Some(p) => self.files_of(&p)?,
            None => BTreeMap::new(),
        };
        let ignore = butler_policy::Ignore::load(&self.root)?;
        let walked = walk::walk(&self.root, &ignore, &head_files)?;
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
        let (mut new, mut warnings, mut files) = (0usize, vec![], 0usize);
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
        idx.entries.retain(|k, _| present.contains(k.as_str()));
        if theirs.is_none() && !autosave {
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
        if clinical && !autosave && theirs.is_none() {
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
        if !autosave {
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
        let now = jiff::ZonedDateTime::now();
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
            author: who.clone(),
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
        if !autosave {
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
        self.store.update_ref(
            &head_ref,
            expected,
            id,
            &who.name,
            if autosave { "autosave" } else { "commit" },
        )?;
        if !autosave {
            // autosaves of this branch are superseded by a real commit
            let a = format!(
                "refs/autosave/{}",
                branch_ref.trim_start_matches("refs/branches/")
            );
            if let Some(cur) = self.store.read_ref(&a)? {
                self.store.delete_ref(&a, cur, &who.name, "commit")?;
            }
        }
        idx.save(&self.store);
        if clinical && !autosave {
            self.audit(
                "commit",
                json!({"commit": id.to_hex(), "ref": branch_ref, "message": message, "reason": reason}),
            )?;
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

    fn files_of(&self, commit: &ObjectId) -> Result<BTreeMap<String, Leaf>> {
        self.flatten(&self.commit_obj(commit)?.tree)
    }

    // ---- log / show --------------------------------------------------------

    fn under(&self, commit: &ObjectId, p: &str) -> Result<BTreeMap<String, ObjectId>> {
        let pre = format!("{p}/");
        Ok(self
            .files_of(commit)?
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
            Some(p) => self.files_of(p)?,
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

    fn content_hash_of_file(p: &Path) -> Option<ObjectId> {
        let mut f = File::open(p).ok()?;
        let mut h = blake3::Hasher::new();
        std::io::copy(&mut f, &mut h).ok()?;
        Some(ObjectId(*h.finalize().as_bytes()))
    }

    /// Write one stored file to `dest` through a temporary file, checking its hash (SPEC §13.2).
    fn write_leaf(&self, dest: &Path, k: &str, l: &Leaf, m: &BlobManifest) -> Result<()> {
        if let Some(d) = dest.parent() {
            fs::create_dir_all(d).map_err(|e| Error::io(d, e))?;
        }
        let tmp = dest.with_file_name(format!(".butler-restore-{}", std::process::id()));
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
        if let Ok(md) = fs::metadata(dest) {
            let mut perm = md.permissions();
            if perm.readonly() {
                #[allow(clippy::permissions_set_readonly_false)]
                perm.set_readonly(false);
                let _ = fs::set_permissions(dest, perm);
            }
        }
        fs::rename(&tmp, dest).map_err(|e| {
            let _ = fs::remove_file(&tmp);
            Error::io(dest, e)
        })?;
        #[cfg(unix)]
        if l.exec {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(dest, fs::Permissions::from_mode(0o755));
        }
        #[cfg(not(unix))]
        let _ = l;
        Ok(())
    }

    /// Write files from `rev` (default HEAD), byte-identical (SPEC §13.2). Returns (restored paths, warnings).
    pub fn restore(
        &self,
        paths: &[String],
        rev: Option<&str>,
        to: Option<&Path>,
        force: bool,
    ) -> Result<(Vec<String>, Vec<String>)> {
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
            let p = norm_user_path(p)?;
            let before = picked.len();
            for (k, l) in &files {
                if p.is_empty() || *k == p || k.starts_with(&format!("{p}/")) {
                    picked.push((k, l));
                }
            }
            if picked.len() == before {
                return Err(Error::User(format!(
                    "'{p}' is not in that revision; check the path with `butler show`"
                )));
            }
        }
        let base = to
            .map(Path::to_path_buf)
            .unwrap_or_else(|| self.root.clone());
        let (mut done, mut warns) = (vec![], vec![]);
        // Check everything first so a refusal leaves the tree untouched.
        let mut plan = vec![];
        for (k, l) in picked {
            k.split('/').try_for_each(check_component)?;
            let dest = base.join(k);
            let m: BlobManifest = self.read(TAG_BLOB, &l.id)?;
            if dest.is_file() && !force {
                let cur = Self::content_hash_of_file(&dest);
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
            plan.push((k.clone(), dest, *l, m));
        }
        for (k, dest, l, m) in plan {
            if l.kind == EntryKind::Symlink {
                warns.push(format!(
                    "{k}: symbolic link not restored (target stored in the repository)"
                ));
                continue;
            }
            self.write_leaf(&dest, &k, &l, &m)?;
            done.push(k);
        }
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
