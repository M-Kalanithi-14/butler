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

enum Act {
    Leaf(String, Leaf),
    Bytes(String, Vec<u8>, bool),
    Remove(String),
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
    fn merge_base(&self, a: &ObjectId, b: &ObjectId) -> Result<(Option<ObjectId>, Option<String>)> {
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

    fn write_bytes(&self, rel: &str, bytes: &[u8], exec: bool) -> Result<()> {
        let dest = self.root.join(rel);
        if let Some(d) = dest.parent() {
            fs::create_dir_all(d).map_err(|e| Error::io(d, e))?;
        }
        locks::clear_readonly(&dest);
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

    fn apply_leaf(&self, rel: &str, l: &Leaf) -> Result<()> {
        let m: BlobManifest = self.read(TAG_BLOB, &l.id)?;
        self.write_leaf(&self.root.join(rel), rel, l, &m)
    }

    /// Merge `branch` into the current branch (SPEC §13.4).
    pub fn merge(&self, branch: &str, message: Option<&str>) -> Result<MergeResult> {
        if self.merge_state()?.is_some() {
            return Err(Error::User("a merge is already in progress; finish it with `butler resolve` and `butler commit`, or run `butler merge --abort`".into()));
        }
        let ours = self
            .head_commit()?
            .ok_or_else(|| Error::User("no commits yet; there is nothing to merge into".into()))?;
        let theirs = self.resolve(branch)?;
        let st = self.status(false)?;
        if !st.is_clean() {
            return Err(Error::User(
                "there are uncommitted changes; commit them or restore them before merging".into(),
            ));
        }
        let _lock = self.store.lock()?;
        let head_ref = self.head_ref()?;
        let who = self.config.user.name.clone();
        let res = |outcome, commit: Option<String>, n, conflicts, notes| MergeResult {
            outcome,
            commit,
            files_merged: n,
            conflicts,
            notes,
        };
        if self.is_ancestor(&theirs, &ours)? {
            return Ok(res("up-to-date", None, 0, vec![], vec![]));
        }
        let (fo, ft) = (self.files_of(&ours)?, self.files_of(&theirs)?);
        let same = |a: Option<&Leaf>, b: Option<&Leaf>| {
            a.map(|l| (l.id, l.kind, l.exec)) == b.map(|l| (l.id, l.kind, l.exec))
        };
        if self.is_ancestor(&ours, &theirs)? {
            let mut idx = Index::load(&self.store);
            for k in fo
                .keys()
                .chain(ft.keys())
                .collect::<std::collections::BTreeSet<_>>()
            {
                if same(fo.get(k), ft.get(k)) {
                    continue;
                }
                match ft.get(k) {
                    Some(l) => self.apply_leaf(k, l)?,
                    None => self.remove_work_file(k),
                }
                idx.entries.remove(k);
            }
            idx.save(&self.store);
            self.store
                .update_ref(&head_ref, Some(ours), theirs, &who, "merge (fast-forward)")?;
            self.enforce_readonly();
            return Ok(res(
                "fast-forward",
                Some(theirs.to_hex()),
                0,
                vec![],
                vec![],
            ));
        }
        let (base, note) = self.merge_base(&ours, &theirs)?;
        let fb = match base {
            Some(b) => self.files_of(&b)?,
            None => BTreeMap::new(),
        };
        let (attrs, _) = butler_policy::Attrs::load(&self.root)?;
        let (reg, _) = self.registry()?;
        let (mut acts, mut conflicts, mut notes, mut merged) = (vec![], vec![], vec![], 0usize);
        notes.extend(note);
        let paths: std::collections::BTreeSet<&String> =
            fb.keys().chain(fo.keys()).chain(ft.keys()).collect();
        for p in paths {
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
        let msg = message.map_or_else(|| format!("Merge branch '{branch}'"), String::from);
        let mut touched: Vec<String> = acts
            .iter()
            .map(|a| match a {
                Act::Leaf(p, _) | Act::Bytes(p, ..) | Act::Remove(p) => p.clone(),
            })
            .collect();
        touched.sort();
        touched.dedup();
        // State first: a crash while writing files can still be undone with `merge --abort`.
        let state = MergeState {
            ours,
            theirs,
            base,
            branch: branch.to_string(),
            message: msg.clone(),
            touched,
            conflicts: conflicts.clone(),
        };
        self.save_state(&state)?;
        let mut idx = Index::load(&self.store);
        for a in &acts {
            match a {
                Act::Leaf(p, l) => self.apply_leaf(p, l)?,
                Act::Bytes(p, b, x) => self.write_bytes(p, b, *x)?,
                Act::Remove(p) => self.remove_work_file(p),
            }
        }
        state.touched.iter().for_each(|p| {
            idx.entries.remove(p);
        });
        idx.save(&self.store);
        self.enforce_readonly();
        drop(_lock);
        if conflicts.is_empty() {
            let r = self.commit_inner(
                &msg,
                true,
                &[],
                CommitOpts {
                    theirs: Some(theirs),
                    ..Default::default()
                },
            )?;
            self.clear_merge_state()?;
            return Ok(res("merged", Some(r.id), merged, vec![], notes));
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

    /// Mark one conflict as resolved and remove the `.theirs` and `.base` helper files.
    pub fn resolve_conflict(&self, path: &str) -> Result<(Vec<String>, usize)> {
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
        if let Ok(text) = fs::read_to_string(self.root.join(&rel)) {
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

    /// Put every file the merge touched back to the current branch's version and drop the merge.
    pub fn merge_abort(&self) -> Result<usize> {
        let st = self
            .merge_state()?
            .ok_or_else(|| Error::User("no merge is in progress".into()))?;
        let _lock = self.store.lock()?;
        let fo = self.files_of(&st.ours)?;
        let mut idx = Index::load(&self.store);
        for p in &st.touched {
            match fo.get(p) {
                Some(l) => self.apply_leaf(p, l)?,
                None => self.remove_work_file(p),
            }
            idx.entries.remove(p);
        }
        for c in &st.conflicts {
            for h in &c.helpers {
                self.remove_work_file(h);
            }
            // a conflict with no write (ours kept) still may have been edited by the user
            if let Some(l) = fo.get(&c.path) {
                self.apply_leaf(&c.path, l)?;
                idx.entries.remove(&c.path);
            }
        }
        idx.save(&self.store);
        self.clear_merge_state()?;
        self.enforce_readonly();
        Ok(st.touched.len())
    }
}
