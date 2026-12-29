//! Three-way merge, conflicts, resolve and abort (SPEC §13.4).
use super::locks;
use super::*;
use butler_adapters::{guarded, MergeOutcome};
use butler_policy::Policy;

const STATE_FILE: &str = "MERGE_STATE.json";
/// Files larger than this are not read into memory for a content merge; they are treated as lock-style conflicts.
const MAX_MERGE_BYTES: u64 = 256 << 20;

/// ObjectId is a CBOR byte string; the state file is JSON, so ids go as hex text.
mod hexid {
    use butler_types::ObjectId;
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(i: &ObjectId, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&i.to_hex())
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<ObjectId, D::Error> {
        let h = String::deserialize(d)?;
        ObjectId::from_hex(&h).ok_or_else(|| serde::de::Error::custom("bad object id"))
    }
}
mod hexid_opt {
    use butler_types::ObjectId;
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(i: &Option<ObjectId>, s: S) -> Result<S::Ok, S::Error> {
        match i {
            Some(i) => s.serialize_str(&i.to_hex()),
            None => s.serialize_none(),
        }
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<ObjectId>, D::Error> {
        Option::<String>::deserialize(d)?
            .map(|h| {
                ObjectId::from_hex(&h).ok_or_else(|| serde::de::Error::custom("bad object id"))
            })
            .transpose()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ConflictRec {
    pub path: String,
    /// "content" | "delete_modify"
    pub kind: String,
    pub helpers: Vec<String>,
    pub description: String,
    pub resolved: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct MergeState {
    #[serde(with = "hexid")]
    pub ours: ObjectId,
    #[serde(with = "hexid")]
    pub theirs: ObjectId,
    #[serde(default, with = "hexid_opt")]
    pub base: Option<ObjectId>,
    pub branch: String,
    pub message: String,
    pub touched: Vec<String>,
    pub conflicts: Vec<ConflictRec>,
    /// Revert or pick: the finished commit has one parent. Old state files are merges.
    #[serde(default)]
    pub single_parent: bool,
}

#[derive(Debug, Serialize)]
pub struct ConflictInfo {
    pub path: String,
    pub kind: String,
    pub helpers: Vec<String>,
    pub description: String,
}

#[derive(Debug, Serialize)]
pub struct MergeResult {
    /// up-to-date | fast-forward | merged | conflicts
    pub outcome: &'static str,
    pub commit: Option<String>,
    pub files_merged: usize,
    pub conflicts: Vec<ConflictInfo>,
    pub notes: Vec<String>,
}

pub(crate) enum Act {
    Leaf(String, Leaf),
    Bytes(String, Vec<u8>, bool),
    Remove(String),
}

impl Act {
    pub(crate) fn path(&self) -> &String {
        match self {
            Act::Leaf(p, _) | Act::Bytes(p, ..) | Act::Remove(p) => p,
        }
    }
}

/// The first two paths (files or their folders) that differ only by case, if any.
fn case_pair<'a>(keys: impl IntoIterator<Item = &'a String>) -> Option<(String, String)> {
    let mut seen: HashMap<String, &str> = HashMap::new();
    let mut dirs: HashSet<&str> = HashSet::new();
    let mut note = |p: &'a str| match seen.insert(p.to_lowercase(), p) {
        Some(o) if o != p => Some((o.to_string(), p.to_string())),
        _ => None,
    };
    for k in keys {
        for (i, _) in k.match_indices('/') {
            if dirs.insert(&k[..i]) {
                if let Some(x) = note(&k[..i]) {
                    return Some(x);
                }
            }
        }
        if let Some(x) = note(k) {
            return Some(x);
        }
    }
    None
}

/// Whether the disk holding `dir` treats names that differ only by case as one name.
pub(crate) fn folds_case(dir: &Path) -> bool {
    let p = dir.join(format!("Butler-Case-Probe-{}", std::process::id()));
    if fs::write(&p, b"").is_err() {
        return false;
    }
    let r = dir
        .join(format!("butler-case-probe-{}", std::process::id()))
        .exists();
    let _ = fs::remove_file(&p);
    r
}

/// Whether the folder `base` lists the names `a` and `b` exactly as spelled (a disk that folds case lists one).
pub(crate) fn dir_has_names(base: &Path, a: &str, b: &str) -> (bool, bool) {
    let (mut x, mut y) = (false, false);
    for e in fs::read_dir(base).into_iter().flatten().flatten() {
        let n = e.file_name();
        x |= n.to_string_lossy() == a;
        y |= n.to_string_lossy() == b;
    }
    (x, y)
}

/// Move what is in the folder `from` into the folder `to` (never over a name that is there, never through a
/// link), then remove `from` if it is empty. Best effort: a stop leaves every entry in one of the two.
pub(crate) fn merge_dir(from: &Path, to: &Path) {
    let real = |p: &Path| fs::symlink_metadata(p).is_ok_and(|m| m.is_dir());
    if !real(from) || !real(to) {
        return;
    }
    for e in fs::read_dir(from).into_iter().flatten().flatten() {
        let t = to.join(e.file_name());
        if fs::symlink_metadata(&t).is_err() {
            // a folder whose name differs only by case from one that is there: its content goes into that one
            // (never two spellings of a folder left beside each other), both ways
            let is_dir = e.file_type().is_ok_and(|f| f.is_dir());
            // (a folder of another version control system is only ever moved whole, never merged into another)
            let same = crate::case_variant(to, &e.file_name().to_string_lossy())
                .filter(|v| is_dir && v.file_type().is_ok_and(|f| f.is_dir()))
                .filter(|_| !butler_policy::reserved_name(&e.file_name().to_string_lossy()));
            match same {
                Some(v) => merge_dir(&e.path(), &v.path()),
                None => {
                    let _ = fs::rename(e.path(), &t);
                }
            }
            butler_store::tick();
        }
    }
    let _ = fs::remove_dir(from);
}

fn helper_name(path: &str, tag: &str) -> String {
    let (dir, file) = path.rsplit_once('/').map_or(("", path), |(d, f)| (d, f));
    let name = match file.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!("{stem}.{tag}.{ext}"),
        _ => format!("{file}.{tag}"),
    };
    if dir.is_empty() {
        name
    } else {
        format!("{dir}/{name}")
    }
}

impl Repo {
    fn state_path(&self) -> PathBuf {
        self.store.root.join(STATE_FILE)
    }

    pub(crate) fn merge_state(&self) -> Result<Option<MergeState>> {
        match fs::read(self.state_path()) {
            Ok(b) => serde_json::from_slice(&b).map(Some).map_err(|e| {
                Error::Integrity(format!(
                    "{STATE_FILE} is damaged ({e}); run `butler merge --abort`"
                ))
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(Error::io(self.state_path(), e)),
        }
    }

    fn save_state(&self, st: &MergeState) -> Result<()> {
        let b = serde_json::to_vec_pretty(st).map_err(|e| Error::Internal(e.to_string()))?;
        atomic_write(&self.store.root.join("tmp"), &self.state_path(), &b)
    }

    pub(crate) fn clear_merge_state(&self) -> Result<()> {
        match fs::remove_file(self.state_path()) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(Error::io(self.state_path(), e)),
        }
    }

    /// Paths with unresolved conflicts, for `status`.
    pub fn conflicted(&self) -> Vec<String> {
        self.merge_state()
            .ok()
            .flatten()
            .map(|s| {
                s.conflicts
                    .into_iter()
                    .filter(|c| !c.resolved)
                    .map(|c| c.path)
                    .collect()
            })
            .unwrap_or_default()
    }

    pub(crate) fn leaf_bytes(&self, l: &Leaf) -> Result<Option<Vec<u8>>> {
        let m: BlobManifest = self.read(TAG_BLOB, &l.id)?;
        if m.size > MAX_MERGE_BYTES || l.kind != EntryKind::File {
            return Ok(None);
        }
        let mut out = Vec::with_capacity(m.size as usize);
        for c in &m.chunks {
            out.extend(self.store.get(TAG_CHUNK, &c.id)?);
        }
        Ok(Some(out))
    }

    /// Lowest common ancestor; with several, the latest one (and a note).
    pub fn merge_base(
        &self,
        a: &ObjectId,
        b: &ObjectId,
    ) -> Result<(Option<ObjectId>, Option<String>)> {
        let (aa, ab) = (self.ancestors(a)?, self.ancestors(b)?);
        let common: Vec<ObjectId> = aa.intersection(&ab).copied().collect();
        let mut dominated = HashSet::new();
        for c in &common {
            for p in self.commit_obj(c)?.parents {
                if !dominated.contains(&p) {
                    dominated.extend(self.ancestors(&p)?);
                }
            }
        }
        let mut best: Vec<(i64, ObjectId)> = vec![];
        for c in common.into_iter().filter(|c| !dominated.contains(c)) {
            best.push((self.commit_obj(&c)?.time, c));
        }
        best.sort_by(|x, y| y.cmp(x));
        let note = (best.len() > 1).then(|| {
            format!(
                "{} possible common ancestors (criss-cross history); used the latest",
                best.len()
            )
        });
        Ok((best.first().map(|b| b.1), note))
    }

    pub(crate) fn write_bytes(&self, rel: &str, bytes: &[u8], exec: bool) -> Result<()> {
        let dest = self.root.join(rel);
        links::refuse_reserved(&dest, rel)?;
        links::refuse_link_above(&dest, rel)?;
        if let Some(d) = dest.parent() {
            fs::create_dir_all(d).map_err(|e| Error::io(d, e))?;
        }
        locks::clear_readonly(&dest);
        links::clear_dir_link(&dest);
        atomic_write(&self.store.root.join("tmp"), &dest, bytes)?;
        #[cfg(unix)]
        if exec {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(dest, fs::Permissions::from_mode(0o755));
        }
        #[cfg(not(unix))]
        let _ = exec;
        Ok(())
    }

    pub(crate) fn apply_leaf(&self, rel: &str, l: &Leaf) -> Result<()> {
        let m: BlobManifest = self.read(TAG_BLOB, &l.id)?;
        self.write_leaf(&self.root.join(rel), rel, l, &m)
    }

    /// Before anything is written: refuse a tree with two paths that differ only by case when the disk
    /// holding `probe` folds case, as one would silently overwrite the other. A case-sensitive disk is fine.
    /// shortcut: folding is Unicode lower-case, not the exact table of the file system; upgrade if a bug shows.
    pub(crate) fn check_case_clash<'a>(
        &self,
        keys: impl IntoIterator<Item = &'a String>,
        probe: &Path,
    ) -> Result<()> {
        match case_pair(keys) {
            Some((a, b)) if folds_case(probe) => Err(Error::User(format!(
                "this version has '{a}' and '{b}', which differ only by upper and lower case. This disk treats them as one name, so both cannot exist here. Nothing was changed; use a case-sensitive disk, or rename one of them on another system and save again"
            ))),
            _ => Ok(()),
        }
    }

    /// The clash check for the project folder (the probe file goes in `.butler/tmp`, never the project).
    pub(crate) fn check_root_case<'a>(
        &self,
        keys: impl IntoIterator<Item = &'a String>,
    ) -> Result<()> {
        let t = self.store.root.join("tmp");
        let _ = fs::create_dir_all(&t);
        self.check_case_clash(keys, &t)
    }

    /// Existing files among `paths` that cannot be replaced now because another program has them open.
    /// Read-only files are left out: they are replaced as before.
    pub(crate) fn open_elsewhere<'a>(
        &self,
        paths: impl IntoIterator<Item = &'a String>,
    ) -> Vec<String> {
        use rayon::prelude::*;
        let v: Vec<&String> = paths.into_iter().collect();
        v.par_iter()
            .filter(|k| {
                let p = self.root.join(k.as_str());
                // a link is not "open": it is replaced as it is, and never opened through
                links::here(&p, k).is_some_and(|m| {
                    m.is_file()
                        && !m.permissions().readonly()
                        && fs::OpenOptions::new().write(true).open(&p).is_err()
                })
            })
            .map(|k| k.to_string())
            .collect()
    }

    /// FR-44: check stored paths before cleanup, status (which saves the index) or a transaction.
    pub(crate) fn vet_work_paths<'a>(
        &self,
        paths: impl IntoIterator<Item = &'a String>,
    ) -> Result<()> {
        for p in paths {
            links::refuse_reserved(&self.root.join(p), p)?;
        }
        Ok(())
    }

    /// Before anything changes: every file the plan replaces or removes must be free.
    pub(crate) fn check_acts(&self, acts: &[Act]) -> Result<()> {
        self.vet_work_paths(acts.iter().map(Act::path))?;
        let bad = self.open_elsewhere(acts.iter().map(Act::path));
        if bad.is_empty() {
            return Ok(());
        }
        Err(Error::User(format!(
            "{} {} open in another program; close {}, then try again. Nothing was changed",
            bad.join(", "),
            if bad.len() == 1 { "is" } else { "are" },
            if bad.len() == 1 { "it" } else { "them" }
        )))
    }

    /// On a disk that folds case a folder keeps its old case when files are written into it (`Docs` for
    /// `docs/a.txt`). The folders of the written files that differ from the version only by case, as
    /// (folder with the case of the version, name it has now), outer folders first. Looks only.
    pub(crate) fn dir_case_plan<'a>(
        &self,
        rels: impl Iterator<Item = &'a String>,
    ) -> Vec<(String, String)> {
        let mut done: HashSet<&str> = HashSet::new();
        let mut plan = vec![];
        for rel in rels {
            let mut cur = self.root.clone();
            for (i, _) in rel.match_indices('/') {
                let dir = &rel[..i];
                let want = dir.rsplit('/').next().unwrap_or(dir);
                if done.insert(dir) {
                    let hit = fs::read_dir(&cur).ok().and_then(|rd| {
                        rd.flatten()
                            .map(|e| e.file_name().to_string_lossy().into_owned())
                            .find(|n| n != want && n.to_lowercase() == want.to_lowercase())
                    });
                    if let Some(old) = hit {
                        plan.push((dir.to_string(), old));
                    }
                }
                cur.push(want);
            }
        }
        plan.sort_by_key(|(d, _)| d.matches('/').count());
        plan
    }

    /// Give the folders of `dir_case_plan` the case of the version. Best effort: one rename each, so a stop
    /// never leaves a folder under a temporary name. A folder that is gone by now is left alone.
    /// shortcut: a case-only rename is one step on NTFS, APFS and ext4 casefold; if a disk refuses it the
    /// folder just keeps its old case.
    pub(crate) fn fix_dir_case(&self, plan: &[(String, String)]) {
        for (dir, old) in plan {
            let (parent, want) = dir
                .rsplit_once('/')
                .map_or(("", dir.as_str()), |(p, w)| (p, w));
            let base = self.root.join(parent);
            let (has_old, has_new) = dir_has_names(&base, old, want);
            if has_old && has_new {
                // a disk that tells case apart: both folders are there, what is left in the old one moves over
                merge_dir(&base.join(old), &base.join(want));
            } else if has_old {
                let _ = fs::rename(base.join(old), base.join(want));
                butler_store::tick();
            }
        }
    }

    /// Merge `branch` into the current branch (SPEC §13.4).
    pub fn merge(&self, branch: &str, message: Option<&str>) -> Result<MergeResult> {
        // a pull merges by the full id of a tip: say only its first 8 characters
        let shown = if branch.len() == 64 && branch.bytes().all(|b| b.is_ascii_hexdigit()) {
            branch[..8].to_string()
        } else {
            branch.to_string()
        };
        let lock = self.lock_for_preflight()?;
        if self.merge_state()?.is_some() {
            return Err(Error::User("a merge is already in progress; finish it with `butler resolve` and `butler commit`, or run `butler merge --abort`".into()));
        }
        let ours = self
            .head_commit()?
            .ok_or_else(|| Error::User("no commits yet; there is nothing to merge into".into()))?;
        let theirs = self.resolve(branch)?;
        let up_to_date = self.is_ancestor(&theirs, &ours)?;
        let fo = self.files_of(&ours)?;
        let ft = if up_to_date {
            BTreeMap::new()
        } else {
            self.files_of(&theirs)?
        };
        // Both merge modes take writes and removals from the tips, never a base-only path.
        self.vet_work_paths(fo.keys().chain(ft.keys()))?;
        self.clean_locked(&lock);
        let st = self.status(false)?;
        if !st.is_clean() {
            return Err(Error::User(
                "there are uncommitted changes; commit them or restore them before merging".into(),
            ));
        }
        let head_ref = self.head_ref()?;
        let who = self.config.user.name.clone();
        let res = |outcome, commit: Option<String>, n, conflicts, notes| MergeResult {
            outcome,
            commit,
            files_merged: n,
            conflicts,
            notes,
        };
        let (reg, mut warnings) = self.registry()?;
        if up_to_date {
            return Ok(res("up-to-date", None, 0, vec![], warnings));
        }
        let same = |a: Option<&Leaf>, b: Option<&Leaf>| {
            a.map(|l| (l.id, l.kind, l.exec)) == b.map(|l| (l.id, l.kind, l.exec))
        };
        if self.is_ancestor(&ours, &theirs)? {
            self.check_root_case(ft.keys())?;
            let mut idx = Index::load(&self.store);
            let mut acts = vec![];
            for k in fo
                .keys()
                .chain(ft.keys())
                .collect::<std::collections::BTreeSet<_>>()
            {
                if same(fo.get(k), ft.get(k)) {
                    continue;
                }
                acts.push(match ft.get(k) {
                    Some(l) => Act::Leaf(k.clone(), *l),
                    None => Act::Remove(k.clone()),
                });
                idx.entries.remove(k);
            }
            self.transact("merge", &shown, &format!("The merge of '{shown}'"), |tx| {
                tx.apply(&acts)?;
                idx.save(&self.store);
                self.store
                    .update_ref(&head_ref, Some(ours), theirs, &who, "merge (fast-forward)")
            })?;
            self.enforce_readonly();
            warnings.extend(self.take_skipped());
            self.audit_done(
                "merge",
                json!({"branch": shown, "outcome": "fast-forward", "from": ours.to_hex(), "to": theirs.to_hex()}),
            )?;
            return Ok(res(
                "fast-forward",
                Some(theirs.to_hex()),
                0,
                vec![],
                warnings,
            ));
        }
        let (base, note) = self.merge_base(&ours, &theirs)?;
        let msg = message.map_or_else(|| format!("Merge branch '{branch}'"), String::from);
        // one transaction: the files, the merge state, and (when nothing clashes) the commit, so a stop at any
        // point is undone as a whole by `butler recover`
        let (merged, conflicts, commit, saved) =
            self.transact("merge", &shown, &format!("The merge of '{shown}'"), |tx| {
                let (merged, conflicts) =
                    self.three_way(tx, &reg, ours, theirs, base, branch, &msg, false, &[])?;
                if !conflicts.is_empty() {
                    return Ok((merged, conflicts, None, vec![]));
                }
                let r = self.commit_locked(
                    &lock,
                    &msg,
                    true,
                    &[],
                    CommitOpts {
                        theirs: Some(theirs),
                        ..Default::default()
                    },
                )?;
                self.clear_merge_state()?;
                Ok((merged, conflicts, Some(r.id), r.warnings))
            })?;
        let notes: Vec<String> = warnings
            .into_iter()
            .chain(note)
            .chain(self.take_skipped())
            .chain(saved)
            .collect();
        if commit.is_some() {
            return Ok(res("merged", commit, merged, vec![], notes));
        }
        let info = conflicts
            .into_iter()
            .map(|c| ConflictInfo {
                path: c.path,
                kind: c.kind,
                helpers: c.helpers,
                description: c.description,
            })
            .collect();
        Ok(res("conflicts", None, merged, info, notes))
    }

    /// Three-way merge of `theirs` into `ours` against `base` (SPEC §13.4). Writes the files and the
    /// merge state; the caller holds the store lock and makes the commit. `sel` limits the paths (empty: all).
    /// `single_parent`: a revert or pick, whose commit has no second parent.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn three_way(
        &self,
        tx: &recover::Tx,
        reg: &Registry,
        ours: ObjectId,
        theirs: ObjectId,
        base: Option<ObjectId>,
        branch: &str,
        msg: &str,
        single_parent: bool,
        sel: &[String],
    ) -> Result<(usize, Vec<ConflictRec>)> {
        let (fo, ft) = (self.files_of(&ours)?, self.files_of(&theirs)?);
        let same = |a: Option<&Leaf>, b: Option<&Leaf>| {
            a.map(|l| (l.id, l.kind, l.exec)) == b.map(|l| (l.id, l.kind, l.exec))
        };
        let fb = match base {
            Some(b) => self.files_of(&b)?,
            None => BTreeMap::new(),
        };
        let (attrs, _) = butler_policy::Attrs::load(&self.root)?;
        let (mut acts, mut conflicts, mut merged) = (vec![], vec![], 0usize);
        let paths: std::collections::BTreeSet<&String> =
            fb.keys().chain(fo.keys()).chain(ft.keys()).collect();
        let keep = |p: &str| {
            sel.is_empty()
                || sel
                    .iter()
                    .any(|s| p == s || p.starts_with(&format!("{s}/")))
        };
        for p in paths {
            if !keep(p.as_str()) {
                continue;
            }
            let (b, o, t) = (fb.get(p), fo.get(p), ft.get(p));
            if same(o, t) || same(b, t) {
                continue;
            }
            if same(b, o) {
                merged += 1;
                acts.push(match t {
                    Some(l) => Act::Leaf(p.clone(), *l),
                    None => Act::Remove(p.clone()),
                });
                continue;
            }
            // both sides changed it, differently
            let (ol, tl) = match (o, t) {
                (Some(ol), Some(tl)) => (ol, tl),
                (None, Some(tl)) => {
                    acts.push(Act::Leaf(p.clone(), *tl));
                    conflicts.push(ConflictRec {
                        path: p.clone(),
                        kind: "delete_modify".into(),
                        helpers: vec![],
                        description:
                            "deleted on this branch, changed on the other; the changed file is kept"
                                .into(),
                        resolved: false,
                    });
                    continue;
                }
                (Some(_), None) => {
                    conflicts.push(ConflictRec {
                        path: p.clone(),
                        kind: "delete_modify".into(),
                        helpers: vec![],
                        description:
                            "changed on this branch, deleted on the other; the changed file is kept"
                                .into(),
                        resolved: false,
                    });
                    continue;
                }
                (None, None) => continue,
            };
            let (ob, tb) = (self.leaf_bytes(ol)?, self.leaf_bytes(tl)?);
            let bb = match b {
                Some(l) => self.leaf_bytes(l)?,
                None => Some(vec![]),
            };
            let r = attrs.resolve(p);
            let head = tb.as_deref().map_or(&[][..], |x| &x[..x.len().min(8192)]);
            let adapter = reg.select(Path::new(p), head, r.format.as_deref());
            let policy = r.policy.unwrap_or_else(|| adapter.default_policy());
            let outcome = match (policy, &ob, &tb, &bb) {
                (Policy::Merge, Some(o), Some(t), Some(b)) => {
                    guarded(|| adapter.merge(b, o, t)).ok()
                }
                _ => None,
            };
            match outcome {
                Some(MergeOutcome::Clean(bytes)) => {
                    merged += 1;
                    acts.push(Act::Bytes(p.clone(), bytes, ol.exec));
                }
                Some(MergeOutcome::Conflicted {
                    bytes_with_markers: Some(bytes),
                    conflicts: cs,
                }) => {
                    acts.push(Act::Bytes(p.clone(), bytes, ol.exec));
                    let d = cs.first().map_or(String::new(), |c| c.description.clone());
                    conflicts.push(ConflictRec {
                        path: p.clone(),
                        kind: "content".into(),
                        helpers: vec![],
                        description: format!("both sides changed it: {d}"),
                        resolved: false,
                    });
                }
                other => {
                    // keep ours in place; put theirs (and the common version) beside it
                    let (th, bh) = (helper_name(p, "theirs"), helper_name(p, "base"));
                    acts.push(Act::Leaf(th.clone(), *tl));
                    let mut helpers = vec![th];
                    if let Some(bl) = b {
                        acts.push(Act::Leaf(bh.clone(), *bl));
                        helpers.push(bh);
                    }
                    let why = match other {
                        Some(MergeOutcome::Conflicted { conflicts: cs, .. }) => cs
                            .iter()
                            .map(|c| c.description.clone())
                            .collect::<Vec<_>>()
                            .join("; "),
                        _ => "this file type cannot be merged automatically".to_string(),
                    };
                    conflicts.push(ConflictRec {
                        path: p.clone(),
                        kind: "content".into(),
                        helpers,
                        description: format!(
                            "both sides changed it ({why}); your version is in place"
                        ),
                        resolved: false,
                    });
                }
            }
        }
        let mut touched: Vec<String> = acts
            .iter()
            .map(|a| match a {
                Act::Leaf(p, _) | Act::Bytes(p, ..) | Act::Remove(p) => p.clone(),
            })
            .collect();
        touched.sort();
        touched.dedup();
        let gone: HashSet<&String> = acts
            .iter()
            .filter_map(|a| match a {
                Act::Remove(p) => Some(p),
                _ => None,
            })
            .collect();
        let written = acts.iter().filter_map(|a| match a {
            Act::Leaf(p, _) | Act::Bytes(p, ..) => Some(p),
            Act::Remove(_) => None,
        });
        self.check_root_case(fo.keys().filter(|k| !gone.contains(k)).chain(written))?;
        // the files first, then the merge state, then the index: all inside the caller's transaction
        tx.apply(&acts)?;
        let state = MergeState {
            ours,
            theirs,
            base,
            branch: branch.to_string(),
            message: msg.to_string(),
            touched,
            conflicts: conflicts.clone(),
            single_parent,
        };
        self.save_state(&state)?;
        let mut idx = Index::load(&self.store);
        state.touched.iter().for_each(|p| {
            idx.entries.remove(p);
        });
        idx.save(&self.store);
        self.enforce_readonly();
        Ok((merged, conflicts))
    }

    /// Mark one conflict as resolved and remove the `.theirs` and `.base` helper files.
    pub fn resolve_conflict(&self, path: &str) -> Result<(Vec<String>, usize)> {
        self.resolve_conflict_inner(path, None)
    }

    /// Resolve one conflict by taking one side whole: `theirs` = the other branch's version, else the
    /// current one ("keep mine"). The file is written from that version, then marked resolved. FR-8.
    pub fn resolve_keep(&self, path: &str, theirs: bool) -> Result<(Vec<String>, usize)> {
        self.resolve_conflict_inner(path, Some(theirs))
    }

    fn resolve_conflict_inner(
        &self,
        path: &str,
        keep_theirs: Option<bool>,
    ) -> Result<(Vec<String>, usize)> {
        let lock = self.lock_for_preflight()?;
        let rel = norm_user_path(path)?;
        let mut st = self
            .merge_state()?
            .ok_or_else(|| Error::User("no merge is in progress".into()))?;
        let c = st
            .conflicts
            .iter_mut()
            .find(|c| c.path == rel)
            .ok_or_else(|| {
                Error::User(format!(
                    "'{rel}' is not in the conflict list; see `butler status`"
                ))
            })?;
        if keep_theirs.is_some() && c.resolved {
            return Err(Error::User(format!(
                "'{rel}' is already resolved; edit the file or run butler merge --abort"
            )));
        }
        self.vet_work_paths(c.helpers.iter().chain(std::iter::once(&c.path)))?;
        let side = keep_theirs
            .map(|theirs| self.files_of(if theirs { &st.theirs } else { &st.ours }))
            .transpose()?;
        self.clean_locked(&lock);
        if let Some(files) = side {
            let mut idx = Index::load(&self.store);
            match files.get(&rel) {
                Some(l) => self.apply_leaf(&rel, l)?,
                None => self.remove_work_file(&rel),
            }
            idx.entries.remove(&rel);
            idx.save(&self.store);
        }
        let work = self.root.join(&rel);
        let text = links::here(&work, &rel)
            .filter(|m| m.is_file())
            .and_then(|_| fs::read_to_string(&work).ok());
        if let Some(text) = text {
            if text.lines().any(|l| l.starts_with("<<<<<<< ours")) {
                return Err(Error::User(format!("{rel} still has conflict markers (<<<<<<<); edit the file, then run resolve again")));
            }
        }
        c.resolved = true;
        let helpers = std::mem::take(&mut c.helpers);
        for h in &helpers {
            self.remove_work_file(h);
        }
        let left = st.conflicts.iter().filter(|c| !c.resolved).count();
        self.save_state(&st)?;
        Ok((helpers, left))
    }

    /// The commits of a merge in progress: (mine, theirs, common base). For the conflict view. FR-8.
    pub fn merge_commits(&self) -> Result<Option<(ObjectId, ObjectId, Option<ObjectId>)>> {
        Ok(self.merge_state()?.map(|s| (s.ours, s.theirs, s.base)))
    }

    /// Put every file the merge touched back to the current branch's version and drop the merge.
    pub fn merge_abort(&self) -> Result<usize> {
        let lock = self.lock_for_preflight()?;
        let st = self
            .merge_state()?
            .ok_or_else(|| Error::User("no merge is in progress".into()))?;
        let conflicts = st
            .conflicts
            .iter()
            .flat_map(|c| c.helpers.iter().chain(std::iter::once(&c.path)));
        self.vet_work_paths(st.touched.iter().chain(conflicts))?;
        let fo = self.files_of(&st.ours)?;
        self.clean_locked(&lock);
        let mut idx = Index::load(&self.store);
        let mut acts = vec![];
        for p in &st.touched {
            acts.push(match fo.get(p) {
                Some(l) => Act::Leaf(p.clone(), *l),
                None => Act::Remove(p.clone()),
            });
            idx.entries.remove(p);
        }
        for c in &st.conflicts {
            acts.extend(c.helpers.iter().map(|h| Act::Remove(h.clone())));
            // a conflict with no write (ours kept) still may have been edited by the user
            if let Some(l) = fo.get(&c.path) {
                acts.push(Act::Leaf(c.path.clone(), *l));
                idx.entries.remove(&c.path);
            }
        }
        self.transact("merge_abort", "", "The merge abort", |tx| {
            tx.apply(&acts)?;
            idx.save(&self.store);
            self.clear_merge_state()
        })?;
        self.enforce_readonly();
        Ok(st.touched.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn paths_that_differ_only_by_case_are_found_also_in_folders() {
        assert!(case_pair(&v(&["a/x", "b/y", "c"])).is_none());
        assert!(case_pair(&v(&["Case.txt", "case.txt"])).is_some());
        let (a, b) = case_pair(&v(&["Docs/a.txt", "docs/b.txt"])).unwrap();
        assert_eq!((a.as_str(), b.as_str()), ("Docs", "docs"));
        assert!(case_pair(&v(&["Docs/a.txt", "Docs/b.txt"])).is_none());
    }

    #[test]
    fn the_case_check_is_cheap_for_5000_files() {
        let keys: Vec<String> = (0..5000).map(|i| format!("d{}/f{i}.txt", i % 50)).collect();
        let t = std::time::Instant::now();
        assert!(case_pair(&keys).is_none());
        assert!(t.elapsed().as_millis() < 100, "{:?}", t.elapsed());
    }

    #[test]
    fn a_clash_is_refused_only_where_the_disk_folds_case() {
        let t = tempfile::tempdir().unwrap();
        let (r, _) = Repo::init(t.path()).unwrap();
        let probe = tempfile::tempdir().unwrap();
        let keys = v(&["A.txt", "a.txt"]);
        let folds = folds_case(probe.path());
        let res = r.check_case_clash(&keys, probe.path());
        assert_eq!(res.is_err(), folds);
        if folds {
            let e = res.unwrap_err().to_string();
            assert!(
                e.contains("'A.txt'") && e.contains("'a.txt'") && e.contains("Nothing was changed"),
                "{e}"
            );
        }
        assert!(r
            .check_case_clash(&v(&["A.txt", "b.txt"]), probe.path())
            .is_ok());
        assert_eq!(
            std::fs::read_dir(probe.path()).unwrap().count(),
            0,
            "the probe file is gone"
        );
    }
}
