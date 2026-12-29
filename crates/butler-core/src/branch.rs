//! Branches, switch, tags, milestones and the log graph (SPEC §13, M6).
use super::*;
use crate::merge::Act;
use std::collections::HashMap;

#[derive(Debug, Serialize)]
pub struct BranchInfo {
    pub name: String,
    pub current: bool,
    pub id: String,
    pub subject: String,
}

#[derive(Debug, Serialize)]
pub struct RefInfo {
    pub name: String,
    /// "tag" or "milestone"
    pub kind: &'static str,
    pub target: String,
    pub message: Option<String>,
}

/// What deleting a branch would hide from the lists (SPEC-011 FR-3).
#[derive(Debug, Serialize)]
pub struct BranchLoss {
    pub tip: String,
    /// Versions that no other branch, tag or milestone reaches.
    pub only_here: usize,
    /// The clinical profile refuses this deletion.
    pub refused: bool,
}

pub struct GraphRow {
    pub graph: String,
    pub id: ObjectId,
    pub commit: Commit,
    pub refs: Vec<String>,
}

/// Names that are safe as file names on every system and cannot be mistaken for a revision.
fn check_ref_name(name: &str) -> Result<()> {
    let bad = name.is_empty()
        || name.starts_with(['-', '/', '.'])
        || name.ends_with(['/', '.'])
        || name.contains("..")
        || name.contains("//")
        || name.contains(|c: char| c.is_control() || " ~^:?*[\\@{".contains(c))
        || name == "HEAD"
        || name
            .split('/')
            .any(|p| p.ends_with(".lock") || check_component(p).is_err());
    if bad {
        return Err(Error::User(format!(
            "'{name}' is not a valid name; use letters, digits, '-', '_', '.' and '/' (no spaces), for example thesis-draft"
        )));
    }
    Ok(())
}

impl Repo {
    fn who(&self) -> Person {
        Person {
            name: self.config.user.name.clone(),
            email: self.config.user.email.clone(),
        }
    }

    /// A ref may point at a commit or at an annotated tag; return the commit.
    pub(crate) fn peel(&self, id: ObjectId) -> Result<ObjectId> {
        if self.commit_obj(&id).is_ok() {
            return Ok(id);
        }
        if let Ok(t) = self.read::<Tag>(TAG_TAG, &id) {
            return Ok(t.target);
        }
        Ok(self.read::<Review>(TAG_REVIEW, &id)?.target)
    }

    pub(crate) fn set_head(&self, branch: &str) -> Result<()> {
        let dir = self.store.root.join("tmp");
        atomic_write(
            &dir,
            &self.store.root.join("HEAD"),
            format!("ref: refs/branches/{branch}\n").as_bytes(),
        )
    }

    pub fn current_branch(&self) -> Result<String> {
        Ok(self
            .head_ref()?
            .trim_start_matches("refs/branches/")
            .to_string())
    }

    // ---- branches ---------------------------------------------------------

    pub fn branches(&self) -> Result<Vec<BranchInfo>> {
        let cur = self.current_branch()?;
        let mut out = vec![];
        for r in self.store.list_refs("refs/branches")? {
            let Some(id) = self.store.read_ref(&r)? else {
                continue;
            };
            let name = r.trim_start_matches("refs/branches/").to_string();
            let subject = self
                .commit_obj(&id)
                .map(|c| c.message.lines().next().unwrap_or("").to_string())
                .unwrap_or_default();
            out.push(BranchInfo {
                current: name == cur,
                name,
                id: id.to_hex()[..12].to_string(),
                subject,
            });
        }
        Ok(out)
    }

    pub fn create_branch(&self, name: &str, rev: Option<&str>) -> Result<ObjectId> {
        let id = self.create_branch_inner(name, rev)?;
        self.audit_done(
            "branch_create",
            json!({"name": name, "commit": id.to_hex()}),
        )?;
        Ok(id)
    }

    fn create_branch_inner(&self, name: &str, rev: Option<&str>) -> Result<ObjectId> {
        check_ref_name(name)?;
        let _l = self.lock_clean()?;
        let at = self.resolve(rev.unwrap_or("HEAD"))?;
        let r = format!("refs/branches/{name}");
        if self.store.read_ref(&r)?.is_some() {
            return Err(Error::User(format!(
                "branch '{name}' already exists; pick another name"
            )));
        }
        self.store
            .update_ref(&r, None, at, &self.config.user.name, "branch create")?;
        Ok(at)
    }

    pub fn delete_branch(&self, name: &str, force: bool) -> Result<()> {
        if force {
            self.forbid_in_clinical("deleting a branch with --force")?;
        }
        self.delete_branch_inner(name, force)?;
        self.audit_done("branch_delete", json!({"name": name, "force": force}))
    }

    fn delete_branch_inner(&self, name: &str, force: bool) -> Result<()> {
        let _l = self.lock_clean()?;
        let r = format!("refs/branches/{name}");
        let tip = self
            .store
            .read_ref(&r)?
            .ok_or_else(|| Error::User(format!("no branch '{name}'; see `butler branch`")))?;
        if self.current_branch()? == name {
            return Err(Error::User(format!(
                "'{name}' is the branch you are on; switch to another branch first"
            )));
        }
        if !force {
            let head = self.head_commit()?;
            if !head.is_some_and(|h| self.is_ancestor(&tip, &h).unwrap_or(false)) {
                return Err(Error::User(format!(
                    "branch '{name}' has changes that are not in the current branch; merge it first, or use --force to delete it anyway"
                )));
            }
        }
        self.store
            .delete_ref(&r, tip, &self.config.user.name, "branch delete")
    }

    /// Every ancestor of `from` (itself included) into `into`; each commit is read once, also across calls.
    fn reach(
        &self,
        cache: &mut HashMap<ObjectId, Vec<ObjectId>>,
        from: ObjectId,
        into: &mut HashSet<ObjectId>,
    ) -> Result<()> {
        let mut stack = vec![from];
        while let Some(i) = stack.pop() {
            if into.insert(i) {
                if let std::collections::hash_map::Entry::Vacant(e) = cache.entry(i) {
                    e.insert(self.commit_obj(&i)?.parents);
                }
                stack.extend(cache[&i].iter().copied());
            }
        }
        Ok(())
    }

    /// Versions that only branch `name` (tip `tip`) reaches: not another branch, tag or milestone.
    fn only_here(&self, name: &str, tip: &ObjectId) -> Result<usize> {
        let (mut cache, mut keep, mut mine) = (HashMap::new(), HashSet::new(), HashSet::new());
        for dir in ["branches", "tags", "milestones"] {
            for r in self.store.list_refs(&format!("refs/{dir}"))? {
                if r == format!("refs/branches/{name}") {
                    continue;
                }
                // a ref that leads to no version (or to damaged history) keeps nothing: the number can only grow
                if let Some(c) = self.store.read_ref(&r)?.and_then(|id| self.peel(id).ok()) {
                    let _ = self.reach(&mut cache, c, &mut keep);
                }
            }
        }
        self.reach(&mut cache, *tip, &mut mine)?;
        Ok(mine.difference(&keep).count())
    }

    /// For the question before a deletion: the tip of `name` and how many versions would drop out of the lists.
    pub fn branch_loss(&self, name: &str) -> Result<BranchLoss> {
        let tip = self
            .store
            .read_ref(&format!("refs/branches/{name}"))?
            .ok_or_else(|| Error::User(format!("no branch '{name}'; see `butler branch`")))?;
        let only_here = self.only_here(name, &tip)?;
        Ok(BranchLoss {
            tip: tip.to_hex(),
            only_here,
            refused: only_here > 0 && self.is_clinical()?,
        })
    }

    /// Delete `name` after the person was asked about tip `tip` and `lost` hidden versions (see `branch_loss`).
    /// Under the lock: a branch that moved, or a count that changed, is refused so the person is asked again.
    pub fn delete_branch_asked(&self, name: &str, tip: &str, lost: usize) -> Result<()> {
        let n = {
            let _l = self.lock_clean()?;
            let r = format!("refs/branches/{name}");
            let now = self
                .store
                .read_ref(&r)?
                .ok_or_else(|| Error::User(format!("no branch '{name}'; see `butler branch`")))?;
            if self.current_branch()? == name {
                return Err(Error::User(format!(
                    "'{name}' is the branch you are on; switch to another branch first"
                )));
            }
            let n = self.only_here(name, &now)?;
            if now.to_hex() != tip || n != lost {
                return Err(Error::User(format!(
                    "branch '{name}' changed after you were asked (another window or program); look at it again before you delete it"
                )));
            }
            if n > 0 {
                self.forbid_in_clinical("deleting a branch whose versions are on no other branch")?;
            }
            self.store
                .delete_ref(&r, now, &self.config.user.name, "branch delete")?;
            n
        };
        self.audit_done("branch_delete", json!({"name": name, "force": n > 0}))
    }

    pub fn rename_branch(&self, old: &str, new: &str) -> Result<()> {
        let tip = self.rename_branch_inner(old, new)?;
        self.audit_done(
            "branch_rename",
            json!({"old": old, "new": new, "commit": tip.to_hex()}),
        )
    }

    fn rename_branch_inner(&self, old: &str, new: &str) -> Result<ObjectId> {
        check_ref_name(new)?;
        let _l = self.lock_clean()?;
        let (ro, rn) = (
            format!("refs/branches/{old}"),
            format!("refs/branches/{new}"),
        );
        let tip = self
            .store
            .read_ref(&ro)?
            .ok_or_else(|| Error::User(format!("no branch '{old}'; see `butler branch`")))?;
        if self.store.read_ref(&rn)?.is_some() {
            // a disk that does not tell capital and small letters apart finds the old name under the new one
            let case = if new.to_lowercase() == old.to_lowercase() {
                ". This disk does not tell capital and small letters apart: rename the branch to another name first, then to the one you want"
            } else {
                "; pick another name"
            };
            return Err(Error::User(format!("branch '{new}' already exists{case}")));
        }
        // autosaves of an earlier branch of that name would be mixed with those of the renamed one: nothing is changed
        if self.autosave_heads()?.iter().any(|h| h.branch == new) {
            return Err(Error::User(format!(
                "'{new}' still has autosaves of an earlier branch of that name, and they would be mixed with those of '{old}'. Pick another name, or remove them first: list them with `butler autosaves list --branch {new}` and remove each with `butler autosaves drop <id>` (Alfred: Autosaves, choose the branch, then Delete)"
            )));
        }
        let who = &self.config.user.name;
        self.store.check_ref_write(&ro)?;
        self.store
            .update_ref(&rn, None, tip, who, "branch rename")?;
        if self.current_branch()? == old {
            self.set_head(new)?;
        }
        self.store.delete_ref(&ro, tip, who, "branch rename")?;
        // the autosaves follow the branch: the live chain moves, and kept chains are renamed in their list
        let live = format!("refs/autosave/{old}");
        if let Some(id) = self.store.read_ref(&live)? {
            let to = format!("refs/autosave/{new}");
            self.store.update_ref(&to, None, id, who, "branch rename")?;
            self.store.delete_ref(&live, id, who, "branch rename")?;
        }
        for h in self.autosave_heads()? {
            if h.kept && h.branch == old {
                self.set_kept_branch(&h.tip, new);
            }
        }
        Ok(tip)
    }

    /// Change branch (SPEC §13). Refuses with uncommitted changes unless `carry`, and then only when the
    /// changes do not touch a file that differs between the two branches.
    pub fn switch(&self, name: &str, create: bool, carry: bool) -> Result<Vec<String>> {
        check_ref_name(name)?;
        let lock = self.lock_for_preflight()?;
        if self.merge_state()?.is_some() {
            return Err(Error::User("a merge is in progress; finish it with `butler commit`, or run `butler merge --abort`".into()));
        }
        let cur = self.head_commit()?;
        let r = format!("refs/branches/{name}");
        let target = self.store.read_ref(&r)?;
        if create && target.is_some() {
            return Err(Error::User(format!(
                "branch '{name}' already exists; switch without --create"
            )));
        }
        if !create && target.is_none() && cur.is_some() {
            return Err(Error::User(format!(
                "no branch '{name}'; see `butler branch`, or use --create"
            )));
        }
        let fc = match cur {
            Some(c) => self.files_of(&c)?,
            None => BTreeMap::new(),
        };
        let ft = match target {
            Some(t) => self.files_of(&t)?,
            None => BTreeMap::new(),
        };
        // FR-44: switching away can remove paths from the current version. Even status writes the index.
        self.vet_work_paths(fc.keys().chain(ft.keys()))?;
        self.clean_locked(&lock);
        let status = self.status(false)?;
        let Some(target) = target else {
            // A new branch keeps local edits. An unborn branch has no ref until its first commit.
            let from = self.current_branch()?;
            if let Some(c) = cur {
                let log_error = self.store.update_ref_logged(
                    &r,
                    None,
                    c,
                    &self.config.user.name,
                    "switch --create",
                )?;
                // The branch exists even if the ref log or HEAD cannot be written.
                let result = log_error.map_or_else(|| self.set_head(name), Err);
                clinical::audited(
                    result,
                    self.audit("branch_create", json!({"name": name, "commit": c.to_hex()})),
                )?;
            } else if from != name {
                self.set_head(name)?;
                self.audit_done("switch", json!({"from": from, "to": name, "commit": null}))?;
            }
            return Ok(vec![]);
        };
        let same = |a: Option<&Leaf>, b: Option<&Leaf>| {
            a.map(|l| (l.id, l.kind, l.exec)) == b.map(|l| (l.id, l.kind, l.exec))
        };
        let diff: Vec<String> = fc
            .keys()
            .chain(ft.keys())
            .filter(|k| !same(fc.get(*k), ft.get(*k)))
            .cloned()
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        let local: HashSet<&String> = status
            .added
            .iter()
            .chain(&status.modified)
            .chain(&status.deleted)
            .chain(status.renamed.iter().flat_map(|r| [&r.from, &r.to]))
            .collect();
        if !local.is_empty() && !carry {
            return Err(Error::User(format!(
                "{} file(s) have changes that are not committed (for example {}). Commit them first, or use --carry to take them along when they do not clash",
                local.len(),
                local.iter().next().map_or("", |s| s.as_str())
            )));
        }
        let clash: Vec<&String> = diff.iter().filter(|d| local.contains(d)).collect();
        if !clash.is_empty() {
            return Err(Error::User(format!(
                "cannot carry your changes: {} differ between the branches and also have uncommitted changes there. Commit them first.",
                clash.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
            )));
        }
        // untracked files in the way
        // (a file this switch itself removes under another case is not "in the way")
        let mut going: HashSet<String> = diff
            .iter()
            .filter(|d| !ft.contains_key(*d))
            .map(|d| d.to_lowercase())
            .collect();
        let tmp = self.store.root.join("tmp");
        let _ = fs::create_dir_all(&tmp);
        if !going.is_empty() && !crate::merge::folds_case(&tmp) {
            going.clear(); // a case-sensitive disk: a file of another case is a different file
        }
        for d in diff
            .iter()
            .filter(|d| !fc.contains_key(*d) && !going.contains(&d.to_lowercase()))
        {
            let dest = self.root.join(d);
            if let (true, Some(l)) = (
                links::here(&dest, d).is_some_and(|m| !m.is_dir()),
                ft.get(d),
            ) {
                let m: BlobManifest = self.read(TAG_BLOB, &l.id)?;
                if Self::content_hash_of_file(&dest) != Some(m.content_hash) {
                    return Err(Error::User(format!("{d}: a file that is not tracked is in the way; move or commit it, then switch")));
                }
            }
        }
        self.check_root_case(ft.keys())?;
        let mut acts = vec![];
        for d in &diff {
            acts.push(match ft.get(d) {
                Some(l) => Act::Leaf(d.clone(), *l),
                None => Act::Remove(d.clone()),
            });
        }
        let mut idx = Index::load(&self.store);
        diff.iter().for_each(|d| {
            idx.entries.remove(d);
        });
        let from = self.current_branch()?;
        self.transact("switch", name, &format!("The switch to '{name}'"), |tx| {
            tx.apply(&acts)?;
            self.set_head(name)?;
            idx.save(&self.store);
            Ok(())
        })?;
        if from != name {
            self.audit_done(
                "switch",
                json!({"from": from, "to": name, "commit": target.to_hex()}),
            )?;
        }
        self.enforce_readonly();
        Ok(self.take_skipped().into_iter().collect())
    }

    /// Delete a working file and the folders it leaves empty. Failures are ignored: the file may be open elsewhere.
    pub(crate) fn remove_work_file(&self, rel: &str) {
        let _ = self.try_remove_work_file(rel);
    }

    /// `remove_work_file` that says when the file could not be removed (a missing file is fine). The
    /// read-only attribute is put back on failure.
    pub(crate) fn try_remove_work_file(&self, rel: &str) -> Result<()> {
        let p = self.root.join(rel);
        links::refuse_reserved(&p, rel)?;
        links::refuse_link_above(&p, rel)?;
        let was_readonly = match fs::symlink_metadata(&p) {
            Ok(md) if !md.file_type().is_symlink() && md.permissions().readonly() => {
                locks::clear_readonly(&p);
                true
            }
            _ => false,
        };
        match butler_store::retry_busy(|| links::remove_path(&p)) {
            Ok(()) => butler_store::tick(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                if was_readonly {
                    if let Ok(md) = fs::metadata(&p) {
                        let mut perm = md.permissions();
                        perm.set_readonly(true);
                        let _ = fs::set_permissions(&p, perm);
                    }
                }
                return Err(Error::User(format!(
                    "{rel} could not be removed ({e}); it may be open in another program"
                )));
            }
        }
        self.forget_skipped(rel);
        let mut d = p.parent();
        while let Some(dir) = d.filter(|d| *d != self.root) {
            if fs::remove_dir(dir).is_err() {
                break;
            }
            d = dir.parent();
        }
        Ok(())
    }

    // ---- tags and milestones -----------------------------------------------

    fn make_tag(
        &self,
        dir: &str,
        name: &str,
        rev: Option<&str>,
        message: Option<&str>,
        annotated: bool,
    ) -> Result<ObjectId> {
        check_ref_name(name)?;
        let _l = self.lock_clean()?;
        let target = self.resolve(rev.unwrap_or("HEAD"))?;
        let r = format!("refs/{dir}/{name}");
        if self.store.read_ref(&r)?.is_some() {
            return Err(Error::User(format!(
                "'{name}' already exists; pick another name"
            )));
        }
        let id = if annotated {
            let t = Tag {
                v: 1,
                target,
                name: name.into(),
                tagger: self.who(),
                time: jiff::Timestamp::now().as_second(),
                message: message.unwrap_or("").into(),
                extra: BTreeMap::new(),
            };
            self.write(TAG_TAG, &t)?.0
        } else {
            target
        };
        self.store
            .update_ref(&r, None, id, &self.config.user.name, dir)?;
        Ok(target)
    }

    /// A milestone: a named, annotated mark on a version (default HEAD).
    pub fn milestone(
        &self,
        name: &str,
        rev: Option<&str>,
        message: Option<&str>,
    ) -> Result<ObjectId> {
        let id = self.make_tag("milestones", name, rev, message, true)?;
        self.audit_done("milestone", json!({"name": name, "object": id.to_hex()}))?;
        Ok(id)
    }

    /// A plain tag: a name for a version. With a message it is annotated.
    pub fn tag(&self, name: &str, rev: Option<&str>, message: Option<&str>) -> Result<ObjectId> {
        let id = self.make_tag("tags", name, rev, message, message.is_some())?;
        self.audit_done("tag", json!({"name": name, "object": id.to_hex()}))?;
        Ok(id)
    }

    pub fn list_tags(&self, milestones: bool) -> Result<Vec<RefInfo>> {
        let dir = if milestones { "milestones" } else { "tags" };
        let mut out = vec![];
        for r in self.store.list_refs(&format!("refs/{dir}"))? {
            let Some(id) = self.store.read_ref(&r)? else {
                continue;
            };
            let message = self.read::<Tag>(TAG_TAG, &id).ok().map(|t| t.message);
            out.push(RefInfo {
                name: r.trim_start_matches(&format!("refs/{dir}/")).to_string(),
                kind: if milestones { "milestone" } else { "tag" },
                target: self.peel(id)?.to_hex(),
                message,
            });
        }
        Ok(out)
    }

    pub fn delete_tag(&self, name: &str, milestone: bool) -> Result<()> {
        let _l = self.lock_clean()?;
        let r = format!(
            "refs/{}/{name}",
            if milestone { "milestones" } else { "tags" }
        );
        let id = self
            .store
            .read_ref(&r)?
            .ok_or_else(|| Error::User(format!("no such name '{name}'")))?;
        self.store
            .delete_ref(&r, id, &self.config.user.name, "tag delete")?;
        let kind = if milestone { "milestone" } else { "tag" };
        self.audit_done(
            "tag_delete",
            json!({"name": name, "kind": kind, "object": id.to_hex()}),
        )
    }

    /// Labels per commit for `log`: branches, tags, milestones.
    pub fn decorations(&self) -> Result<HashMap<ObjectId, Vec<String>>> {
        let mut m: HashMap<ObjectId, Vec<String>> = HashMap::new();
        let cur = self.current_branch().unwrap_or_default();
        for (dir, label) in [
            ("branches", ""),
            ("tags", "tag: "),
            ("milestones", "milestone: "),
        ] {
            for r in self.store.list_refs(&format!("refs/{dir}"))? {
                let Some(id) = self.store.read_ref(&r)? else {
                    continue;
                };
                let name = r.trim_start_matches(&format!("refs/{dir}/")).to_string();
                let text = if dir == "branches" && name == cur {
                    format!("HEAD -> {name}")
                } else {
                    format!("{label}{name}")
                };
                if let Ok(c) = self.peel(id) {
                    m.entry(c).or_default().push(text);
                }
            }
        }
        Ok(m)
    }

    // ---- graph ---------------------------------------------------------------

    /// Every ancestor of `id`, itself included.
    pub(crate) fn ancestors(&self, id: &ObjectId) -> Result<HashSet<ObjectId>> {
        let (mut seen, mut stack) = (HashSet::new(), vec![*id]);
        while let Some(i) = stack.pop() {
            if seen.insert(i) {
                stack.extend(self.commit_obj(&i)?.parents);
            }
        }
        Ok(seen)
    }

    pub(crate) fn is_ancestor(&self, a: &ObjectId, of: &ObjectId) -> Result<bool> {
        Ok(self.ancestors(of)?.contains(a))
    }

    /// History as a lane graph, newest first (children always before parents).
    pub fn log_graph(&self, all: bool, limit: Option<usize>) -> Result<Vec<GraphRow>> {
        let mut starts = vec![];
        if all {
            for r in self.store.list_refs("refs/branches")? {
                starts.extend(self.store.read_ref(&r)?);
            }
        } else {
            starts.extend(self.head_commit()?);
        }
        let mut commits: HashMap<ObjectId, Commit> = HashMap::new();
        let mut stack = starts.clone();
        while let Some(id) = stack.pop() {
            if let std::collections::hash_map::Entry::Vacant(e) = commits.entry(id) {
                let c = self.commit_obj(&id)?;
                stack.extend(c.parents.iter().copied());
                e.insert(c);
            }
        }
        let mut waiting: HashMap<ObjectId, usize> = HashMap::new();
        for c in commits.values() {
            for p in &c.parents {
                *waiting.entry(*p).or_default() += 1;
            }
        }
        let mut heap = BinaryHeap::new();
        let mut queued = HashSet::new();
        for s in &starts {
            if !waiting.contains_key(s) && queued.insert(*s) {
                heap.push((commits[s].time, *s));
            }
        }
        let deco = self.decorations()?;
        let (mut lanes, mut out): (Vec<Option<ObjectId>>, Vec<GraphRow>) = (vec![], vec![]);
        while let Some((_, id)) = heap.pop() {
            let c = commits[&id].clone();
            let col = match lanes.iter().position(|l| *l == Some(id)) {
                Some(i) => i,
                None => match lanes.iter().position(Option::is_none) {
                    Some(i) => {
                        lanes[i] = Some(id);
                        i
                    }
                    None => {
                        lanes.push(Some(id));
                        lanes.len() - 1
                    }
                },
            };
            let graph = lanes
                .iter()
                .enumerate()
                .map(|(j, l)| {
                    if j == col {
                        '*'
                    } else if l.is_some() {
                        '|'
                    } else {
                        ' '
                    }
                })
                .map(String::from)
                .collect::<Vec<_>>()
                .join(" ");
            for (j, l) in lanes.iter_mut().enumerate() {
                if j != col && *l == Some(id) {
                    *l = None;
                }
            }
            lanes[col] = None;
            for (n, p) in c.parents.iter().enumerate() {
                if lanes.contains(&Some(*p)) {
                    continue;
                }
                match (n, lanes[col]) {
                    (0, None) => lanes[col] = Some(*p),
                    _ => match lanes.iter().position(Option::is_none) {
                        Some(i) => lanes[i] = Some(*p),
                        None => lanes.push(Some(*p)),
                    },
                }
            }
            while lanes.last().is_some_and(Option::is_none) {
                lanes.pop();
            }
            for p in &c.parents {
                if let Some(w) = waiting.get_mut(p) {
                    *w -= 1;
                    if *w == 0 {
                        heap.push((commits[p].time, *p));
                    }
                }
            }
            out.push(GraphRow {
                graph,
                id,
                refs: deco.get(&id).cloned().unwrap_or_default(),
                commit: c,
            });
            if limit.is_some_and(|n| out.len() >= n) {
                break;
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> (tempfile::TempDir, Repo) {
        let d = tempfile::tempdir().unwrap();
        let (r, _) = Repo::init(d.path()).unwrap();
        (d, r)
    }
    fn save(d: &tempfile::TempDir, r: &Repo, n: &str) {
        fs::write(d.path().join(format!("{n}.txt")), n).unwrap();
        r.commit(n, false, &[]).unwrap();
    }

    #[test]
    fn a_branch_merged_into_another_branch_loses_nothing() {
        let (d, r) = repo();
        save(&d, &r, "a");
        let base = r.current_branch().unwrap();
        r.create_branch("feat", None).unwrap();
        r.create_branch("other", None).unwrap();
        r.switch("feat", false, false).unwrap();
        save(&d, &r, "b");
        r.switch("other", false, false).unwrap();
        r.merge("feat", None).unwrap();
        r.switch(&base, false, false).unwrap(); // `other` holds the versions of `feat`
        let l = r.branch_loss("feat").unwrap();
        assert_eq!(l.only_here, 0);
        // `delete_branch` would refuse (not in the current branch), the asked deletion does not
        r.delete_branch_asked("feat", &l.tip, 0).unwrap();
        assert!(r.branch_loss("feat").is_err());
    }

    #[test]
    fn versions_held_by_a_tag_or_nested_branches_are_not_lost() {
        let (d, r) = repo();
        save(&d, &r, "a");
        let base = r.current_branch().unwrap();
        r.create_branch("x", None).unwrap();
        r.switch("x", false, false).unwrap();
        save(&d, &r, "b");
        r.create_branch("y", None).unwrap(); // y at the tip of x
        save(&d, &r, "c"); // x is one ahead of y
        r.switch(&base, false, false).unwrap();
        assert_eq!(r.branch_loss("x").unwrap().only_here, 1); // c only; b is on y
        assert_eq!(r.branch_loss("y").unwrap().only_here, 0); // x reaches all of it
        let first = r.branch_loss("x").unwrap();
        r.tag("keep", Some("x"), None).unwrap();
        assert_eq!(r.branch_loss("x").unwrap().only_here, 0);
        r.delete_tag("keep", false).unwrap();
        // an old count is refused
        let e = r.delete_branch_asked("x", &first.tip, 0).unwrap_err();
        assert!(
            e.to_string().contains("changed after you were asked"),
            "{e}"
        );
        r.delete_branch_asked("x", &first.tip, 1).unwrap();
    }

    #[test]
    fn a_moved_tip_and_the_current_branch_are_refused() {
        let (d, r) = repo();
        save(&d, &r, "a");
        let base = r.current_branch().unwrap();
        r.create_branch("x", None).unwrap();
        r.switch("x", false, false).unwrap();
        save(&d, &r, "b");
        r.switch(&base, false, false).unwrap();
        let l = r.branch_loss("x").unwrap();
        r.switch("x", false, false).unwrap();
        save(&d, &r, "c");
        r.switch(&base, false, false).unwrap();
        let e = r.delete_branch_asked("x", &l.tip, 1).unwrap_err();
        assert!(
            e.to_string().contains("changed after you were asked"),
            "{e}"
        );
        assert!(r.branch_loss("x").is_ok());
        let e = r.delete_branch_asked(&base, &l.tip, 0).unwrap_err();
        assert!(e.to_string().contains("the branch you are on"), "{e}");
    }

    #[test]
    fn the_clinical_profile_refuses_a_loss_but_not_a_merged_branch() {
        let (d, r) = repo();
        save(&d, &r, "a");
        let base = r.current_branch().unwrap();
        r.create_branch("x", None).unwrap();
        r.switch("x", false, false).unwrap();
        save(&d, &r, "b");
        r.switch(&base, false, false).unwrap();
        r.create_branch("same", None).unwrap();
        r.config_set("profile.name", "clinical", false).unwrap();
        let l = r.branch_loss("x").unwrap();
        assert!(l.refused);
        assert!(r.delete_branch_asked("x", &l.tip, 1).is_err());
        let s = r.branch_loss("same").unwrap();
        assert!(!s.refused);
        r.delete_branch_asked("same", &s.tip, 0).unwrap();
    }

    #[test]
    fn name_and_branch_changes_are_audited_only_in_the_clinical_profile() {
        let (d, r) = repo();
        save(&d, &r, "a");
        let log = r.store.root.join("logs").join("audit.log");
        let n = || fs::read_to_string(&log).map_or(0, |t| t.lines().count());
        let ops = |r: &Repo, x: &str, y: &str, z: &str| {
            r.create_branch(x, None).unwrap();
            let before = n();
            r.rename_branch(x, y).unwrap();
            r.tag("t1", None, None).unwrap();
            r.delete_tag("t1", false).unwrap();
            r.milestone("m1", None, Some("m")).unwrap();
            r.delete_tag("m1", true).unwrap();
            r.switch(z, true, false).unwrap();
            n() - before
        };
        assert_eq!(ops(&r, "x", "y", "z"), 0);
        assert!(
            !log.exists(),
            "nothing is written outside the clinical profile"
        );
        r.switch("main", false, false).unwrap();
        r.config_set("profile.name", "clinical", false).unwrap();
        let start = n();
        assert_eq!(
            ops(&r, "x2", "y2", "z2"),
            6,
            "one line each: rename, tag, tag delete, milestone, milestone delete, switch --create"
        );
        assert!(n() > start);
        r.audit_verify().unwrap();
        let text = fs::read_to_string(&log).unwrap();
        assert!(text.contains("\"branch_rename\"") && text.contains("\"tag_delete\""));
    }

    #[test]
    fn a_rename_that_changes_only_letter_case_says_what_to_do() {
        let (d, r) = repo();
        save(&d, &r, "a");
        r.create_branch("dev", None).unwrap();
        let res = r.rename_branch("dev", "DEV");
        if cfg!(windows) {
            let e = res.unwrap_err().to_string();
            assert!(e.contains("another name first"), "{e}");
        } else {
            res.unwrap();
        }
    }

    /// SPEC §12 point 3: each command that changes a ref writes one line in the clinical profile, none elsewhere.
    #[test]
    fn every_changing_command_writes_one_audit_line_in_the_clinical_profile() {
        for clinical in [false, true] {
            let (d, r) = repo();
            save(&d, &r, "a");
            r.create_branch("f", None).unwrap();
            r.switch("f", false, false).unwrap();
            save(&d, &r, "b");
            r.switch("main", false, false).unwrap();
            let shared = tempfile::tempdir().unwrap();
            r.remote_add("origin", shared.path()).unwrap();
            if clinical {
                r.config_set("profile.name", "clinical", false).unwrap();
            }
            let log = r.store.root.join("logs").join("audit.log");
            let n = || fs::read_to_string(&log).map_or(0, |t| t.lines().count());
            let mut table: Vec<(&str, usize, usize)> = vec![];
            let mut run = |what: &'static str, lines: usize, f: &dyn Fn()| {
                let before = n();
                f();
                table.push((what, lines, n() - before));
            };
            run("branch create", 1, &|| {
                r.create_branch("b1", None).unwrap();
            });
            run("branch rename", 1, &|| {
                r.rename_branch("b1", "b2").map(|_| ()).unwrap()
            });
            run("tag", 1, &|| {
                r.tag("t", None, None).unwrap();
            });
            run("tag -d", 1, &|| r.delete_tag("t", false).unwrap());
            run("milestone", 1, &|| {
                r.milestone("m", None, Some("x")).unwrap();
            });
            run("milestone -d", 1, &|| r.delete_tag("m", true).unwrap());
            run("switch -c", 1, &|| {
                r.switch("s", true, false).unwrap();
            });
            run("switch", 1, &|| {
                r.switch("main", false, false).unwrap();
            });
            run("merge (fast-forward)", 1, &|| {
                r.merge("f", None).unwrap();
            });
            run("merge (nothing new)", 0, &|| {
                r.merge("f", None).unwrap();
            });
            run("stash push", 1, &|| {
                fs::write(d.path().join("a.txt"), "changed").unwrap();
                r.stash_push(Some("w")).unwrap();
            });
            run("stash pop", 1, &|| {
                r.stash_pop(0, None).unwrap();
            });
            run("stash push again", 1, &|| {
                r.stash_push(None).unwrap();
            });
            run("stash drop", 1, &|| {
                r.stash_drop(0, None).unwrap();
            });
            run("push", 1, &|| {
                r.push(None, None).unwrap();
            });
            for (what, want, got) in &table {
                let want = if clinical { *want } else { 0 };
                assert_eq!(*got, want, "{what} (clinical: {clinical})");
            }
            if clinical {
                r.audit_verify().unwrap();
            } else {
                assert!(!log.exists(), "no log outside the clinical profile");
            }
        }
    }

    fn clinical_start(r: &Repo) -> usize {
        r.config_set("profile.name", "clinical", false).unwrap();
        r.audit_verify().unwrap().entries as usize
    }

    fn audit_since(r: &Repo, start: usize) -> Vec<serde_json::Value> {
        r.audit_verify().unwrap();
        fs::read_to_string(r.store.root.join("logs/audit.log"))
            .unwrap()
            .lines()
            .skip(start)
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    #[test]
    fn exact_unborn_switch_create() {
        let (_d, r) = repo();
        let before = clinical_start(&r);
        r.switch("draft", true, false).unwrap();
        assert_eq!(r.current_branch().unwrap(), "draft");
        assert!(r.head_commit().unwrap().is_none());
        let lines = audit_since(&r, before);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0]["event"], "switch");
        assert_eq!(
            lines[0]["detail"],
            json!({"from":"main", "to":"draft", "commit":null})
        );
    }

    #[test]
    fn exact_switch_current() {
        let (d, r) = repo();
        save(&d, &r, "a");
        let before = clinical_start(&r);
        r.switch("main", false, false).unwrap();
        assert_eq!(audit_since(&r, before).len(), 0);
    }

    #[test]
    fn exact_unborn_switch_current() {
        let (_d, r) = repo();
        let before = clinical_start(&r);
        r.switch("main", false, false).unwrap();
        assert_eq!(audit_since(&r, before).len(), 0);
    }

    #[cfg(windows)]
    #[test]
    fn exact_switch_head_failure() {
        use std::os::windows::fs::OpenOptionsExt;
        let (d, r) = repo();
        save(&d, &r, "a");
        let before = clinical_start(&r);
        let _held = fs::OpenOptions::new()
            .read(true)
            .share_mode(1) // allow reads, not replacement
            .open(r.store.root.join("HEAD"))
            .unwrap();
        let e = r.switch("draft", true, false).unwrap_err();
        assert!(
            matches!(&e, Error::Io { path, .. } if path.ends_with("HEAD")),
            "{e}"
        );
        assert_created_not_switched(&r, before);
    }

    fn assert_created_not_switched(r: &Repo, before: usize) {
        assert_eq!(r.current_branch().unwrap(), "main");
        let tip = r.head_commit().unwrap().unwrap();
        assert_eq!(r.store.read_ref("refs/branches/draft").unwrap(), Some(tip));
        let lines = audit_since(r, before);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0]["event"], "branch_create");
        assert_eq!(
            lines[0]["detail"],
            json!({"name":"draft", "commit":tip.to_hex()})
        );
    }

    fn block_ref_log(r: &Repo) {
        let log = r.store.root.join("logs/refs.log");
        fs::remove_file(&log).unwrap();
        fs::create_dir(log).unwrap();
    }

    #[test]
    fn exact_switch_ref_log_failure() {
        let (d, r) = repo();
        save(&d, &r, "a");
        let before = clinical_start(&r);
        block_ref_log(&r);
        let e = r.switch("draft", true, false).unwrap_err();
        assert!(
            matches!(&e, Error::Io { path, .. } if path.ends_with("refs.log")),
            "{e}"
        );
        assert_created_not_switched(&r, before);
    }

    #[test]
    fn exact_push_refused_branch() {
        let (d, r) = repo();
        save(&d, &r, "a");
        r.create_branch("café", None).unwrap();
        let shared = tempfile::tempdir().unwrap();
        r.remote_add("origin", shared.path()).unwrap();
        let before = clinical_start(&r);
        let e = r.push(None, Some("café")).unwrap_err();
        assert!(e.to_string().contains("cannot write ref"), "{e}");
        assert_eq!(fs::read_dir(shared.path().join("refs")).unwrap().count(), 0);
        assert_eq!(audit_since(&r, before).len(), 0);
    }

    #[test]
    fn push_checks_the_audit_log_before_sending_refs() {
        let (d, r) = repo();
        save(&d, &r, "a");
        let shared = tempfile::tempdir().unwrap();
        r.remote_add("origin", shared.path()).unwrap();
        clinical_start(&r);
        fs::write(r.store.root.join("logs/audit.log"), "damaged").unwrap();
        let e = r.push(None, None).unwrap_err();
        assert!(matches!(e, Error::Integrity(_)), "{e}");
        assert_eq!(fs::read_dir(shared.path().join("refs")).unwrap().count(), 0);
    }

    #[test]
    fn exact_push_first_audit_line() {
        let (d, r) = repo();
        save(&d, &r, "a");
        let shared = tempfile::tempdir().unwrap();
        r.remote_add("origin", shared.path()).unwrap();
        // An existing project can have clinical settings but no audit files yet.
        fs::OpenOptions::new()
            .append(true)
            .open(r.store.root.join("config.toml"))
            .unwrap()
            .write_all(b"\n[profile]\nname = 'clinical'\n")
            .unwrap();
        r.push(None, None).unwrap();
        let lines = audit_since(&r, 0);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0]["event"], "push");
    }

    #[test]
    fn exact_push_blocked_audit_head() {
        let (d, r) = repo();
        save(&d, &r, "a");
        let shared = tempfile::tempdir().unwrap();
        r.remote_add("origin", shared.path()).unwrap();
        clinical_start(&r);
        let head = r.store.root.join("logs/audit.head");
        fs::remove_file(&head).unwrap();
        fs::create_dir(&head).unwrap();
        let log = r.store.root.join("logs/audit.log");
        let before = fs::read(&log).unwrap();
        assert!(matches!(r.push(None, None), Err(Error::Io { .. })));
        assert_eq!(fs::read_dir(shared.path().join("refs")).unwrap().count(), 0);
        assert!(
            fs::read(log).unwrap() == before,
            "recorded a push that never happened"
        );
    }

    #[test]
    fn exact_push_partial() {
        let (d, r) = repo();
        save(&d, &r, "a");
        r.tag("accepted", None, None).unwrap();
        r.tag("café", None, None).unwrap();
        r.tag("later", None, None).unwrap();
        let shared = tempfile::tempdir().unwrap();
        r.remote_add("origin", shared.path()).unwrap();
        let before = clinical_start(&r);
        let e = r.push(None, None).unwrap_err();
        assert!(e.to_string().contains("cannot write ref"), "{e}");
        let refs = shared.path().join("refs").join(&r.config.core.device_id);
        assert!(refs.join("branches/main").is_file());
        assert!(refs.join("tags/accepted").is_file());
        assert!(!refs.join("tags/café").exists());
        assert!(!refs.join("tags/later").exists());
        let lines = audit_since(&r, before);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0]["event"], "push");
        assert_eq!(
            lines[0]["detail"]["refs"],
            json!(["branches/main", "tags/accepted"])
        );
    }

    fn shared_with(tags: &[&str]) -> tempfile::TempDir {
        let (d, a) = repo();
        save(&d, &a, "a");
        for tag in tags {
            a.tag(tag, None, None).unwrap();
        }
        let shared = tempfile::tempdir().unwrap();
        a.remote_add("origin", shared.path()).unwrap();
        a.push(None, None).unwrap();
        shared
    }

    fn pull_with_blocked_log(tags: &[&str], name: &str) {
        let shared = shared_with(tags);
        let (_d, r) = repo();
        r.remote_add("origin", shared.path()).unwrap();
        // Prime the tracking refs so only the local ref needs a write on the next pull.
        r.pull(None).unwrap();
        let tip = r.store.read_ref(name).unwrap().unwrap();
        fs::remove_file(r.store.root.join(name)).unwrap();
        let before = clinical_start(&r);
        block_ref_log(&r);
        let e = r.pull(None).unwrap_err();
        assert!(
            matches!(&e, Error::Io { path, .. } if path.ends_with("refs.log")),
            "{e}"
        );
        assert_eq!(r.store.read_ref(name).unwrap(), Some(tip));
        let lines = audit_since(&r, before);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0]["event"], "pull");
        assert_eq!(
            lines[0]["detail"]["changes"],
            json!([{"ref":name, "old":null, "new":tip.to_hex()}])
        );
    }

    #[test]
    fn exact_pull_tag_log_failure() {
        pull_with_blocked_log(&["v1"], "refs/tags/v1");
    }

    #[test]
    fn exact_pull_initial_branch_log_failure() {
        pull_with_blocked_log(&[], "refs/branches/main");
    }

    #[test]
    fn exact_pull_policy_and_audit_failure() {
        let shared = shared_with(&["accepted", "group/v1"]);
        let (_d, r) = repo();
        r.remote_add("origin", shared.path()).unwrap();
        let outside = linked_folder(&r, "refs/tags/group");
        clinical_start(&r);
        fs::write(r.store.root.join("logs/audit.log"), "damaged").unwrap();
        let e = r.pull(None).unwrap_err();
        assert!(r.store.read_ref("refs/tags/accepted").unwrap().is_some());
        assert!(!outside.path().join("v1").exists());
        let text = e.to_string();
        assert!(
            text.contains("link") && text.contains("audit.log"),
            "{text}"
        );
        assert_eq!(
            (matches!(e, Error::Policy(_)), e.exit_code()),
            (true, 4),
            "{text}"
        );
        assert!(text.find("link") < text.find("audit.log"), "{text}");
    }

    fn linked_folder(r: &Repo, rel: &str) -> tempfile::TempDir {
        let outside = tempfile::tempdir().unwrap();
        let link = r.store.root.join(rel);
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.path(), link).unwrap();
        #[cfg(windows)]
        {
            let output = std::process::Command::new("cmd")
                .args(["/D", "/C", "mklink", "/J"])
                .arg(link.file_name().unwrap())
                .arg(outside.path())
                .current_dir(link.parent().unwrap())
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
        }
        outside
    }

    fn refused_link(e: Error) {
        assert!(e.to_string().contains("link"), "{e}");
    }

    #[test]
    fn linked_ref_tag() {
        let (d, r) = repo();
        save(&d, &r, "a");
        let outside = linked_folder(&r, "refs/tags/group");
        refused_link(r.tag("group/nested/v1", None, None).unwrap_err());
        assert!(!outside.path().join("nested").exists());
    }

    #[test]
    fn linked_ref_branch() {
        let (d, r) = repo();
        save(&d, &r, "a");
        let outside = linked_folder(&r, "refs/branches/team");
        refused_link(r.create_branch("team/draft", None).unwrap_err());
        assert!(!outside.path().join("draft").exists());
    }

    #[test]
    fn linked_ref_rename_destination() {
        let (d, r) = repo();
        save(&d, &r, "a");
        let outside = linked_folder(&r, "refs/branches/team");
        refused_link(r.rename_branch("main", "team/draft").unwrap_err());
        assert!(!outside.path().join("draft").exists());
        assert_eq!(r.current_branch().unwrap(), "main");
        assert!(r.head_commit().unwrap().is_some());
    }

    #[test]
    fn linked_ref_rename_source() {
        let (d, r) = repo();
        save(&d, &r, "a");
        let outside = linked_folder(&r, "refs/branches/team");
        let tip = r.head_commit().unwrap().unwrap().to_hex();
        fs::write(outside.path().join("draft"), &tip).unwrap();
        refused_link(r.rename_branch("team/draft", "renamed").unwrap_err());
        assert_eq!(
            fs::read_to_string(outside.path().join("draft")).unwrap(),
            tip
        );
        assert!(!r.store.root.join("refs/branches/renamed").exists());
    }

    #[test]
    fn linked_ref_delete() {
        let (d, r) = repo();
        save(&d, &r, "a");
        let outside = linked_folder(&r, "refs/tags/group");
        let tip = r.head_commit().unwrap().unwrap();
        fs::write(outside.path().join("v1"), tip.to_hex()).unwrap();
        assert_eq!(r.store.read_ref("refs/tags/group/v1").unwrap(), Some(tip));
        refused_link(r.delete_tag("group/v1", false).unwrap_err());
        assert_eq!(
            fs::read_to_string(outside.path().join("v1")).unwrap(),
            tip.to_hex()
        );
    }

    #[test]
    fn linked_ref_pull_initial_branch_before_checkout() {
        let shared = shared_with(&[]);
        let (d, r) = repo();
        r.remote_add("origin", shared.path()).unwrap();
        fs::remove_dir(r.store.root.join("refs/branches")).unwrap();
        let outside = linked_folder(&r, "refs/branches");
        let before = clinical_start(&r);
        refused_link(r.pull(None).unwrap_err());
        assert!(!outside.path().join("main").exists());
        assert!(!d.path().join("a.txt").exists());
        assert_eq!(audit_since(&r, before).len(), 0);
    }

    #[test]
    fn linked_ref_pull() {
        let shared = shared_with(&["accepted", "group/v1"]);
        let (_d, r) = repo();
        r.remote_add("origin", shared.path()).unwrap();
        let outside = linked_folder(&r, "refs/tags/group");
        let before = clinical_start(&r);
        refused_link(r.pull(None).unwrap_err());
        assert!(!outside.path().join("v1").exists());
        assert!(r.head_commit().unwrap().is_none());
        let accepted = r.store.read_ref("refs/tags/accepted").unwrap().unwrap();
        let lines = audit_since(&r, before);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0]["event"], "pull");
        assert_eq!(
            lines[0]["detail"]["changes"],
            json!([{"ref":"refs/tags/accepted", "old":null, "new":accepted.to_hex()}])
        );
    }

    #[test]
    fn a_pull_that_brings_a_name_or_a_branch_writes_one_audit_line() {
        let (da, a) = repo();
        save(&da, &a, "a");
        a.tag("from-a", None, None).unwrap();
        let shared = tempfile::tempdir().unwrap();
        a.remote_add("origin", shared.path()).unwrap();
        a.push(None, None).unwrap();
        let (_db, b) = repo();
        b.remote_add("origin", shared.path()).unwrap();
        b.config_set("profile.name", "clinical", false).unwrap();
        let log = b.store.root.join("logs").join("audit.log");
        let n = || fs::read_to_string(&log).map_or(0, |t| t.lines().count());
        let before = n();
        b.pull(None).unwrap();
        assert_eq!(
            n() - before,
            1,
            "the first pull: the branch and the tag in one line"
        );
        let text = fs::read_to_string(&log).unwrap();
        assert!(text.contains("refs/tags/from-a"), "{text}");
        let before = n();
        b.pull(None).unwrap();
        assert_eq!(
            n() - before,
            0,
            "a pull that changes nothing writes nothing"
        );
        b.audit_verify().unwrap();
    }

    #[test]
    fn a_pull_that_fails_in_a_merge_still_writes_what_it_created() {
        let (da, a) = repo();
        save(&da, &a, "a");
        let shared = tempfile::tempdir().unwrap();
        a.remote_add("origin", shared.path()).unwrap();
        a.push(None, None).unwrap();
        let (db, b) = repo();
        b.remote_add("origin", shared.path()).unwrap();
        b.pull(None).unwrap();
        save(&da, &a, "a2");
        a.tag("new-tag", None, None).unwrap();
        a.push(None, None).unwrap();
        b.config_set("profile.name", "clinical", false).unwrap();
        fs::write(db.path().join("a.txt"), "unsaved").unwrap();
        let log = b.store.root.join("logs").join("audit.log");
        let e = b.pull(None);
        assert!(e.is_err(), "the merge is refused: {e:?}");
        let text = fs::read_to_string(&log).unwrap();
        assert!(
            text.contains("refs/tags/new-tag") && text.contains("\"pull\""),
            "{text}"
        );
        assert_eq!(text.matches("\"pull\"").count(), 1);
    }

    #[test]
    fn a_change_that_is_done_but_not_audited_says_so() {
        let (d, r) = repo();
        save(&d, &r, "a");
        r.config_set("profile.name", "clinical", false).unwrap();
        let log = r.store.root.join("logs").join("audit.log");
        fs::remove_file(&log).unwrap();
        fs::create_dir(&log).unwrap(); // the log cannot be written
        let e = r.tag("t9", None, None).unwrap_err().to_string();
        assert!(
            e.contains("done, but the audit line could not be written"),
            "{e}"
        );
        assert!(
            r.list_tags(false).unwrap().iter().any(|t| t.name == "t9"),
            "the tag is there"
        );
    }

    #[test]
    fn a_ref_that_leads_to_no_version_does_not_stop_branch_loss() {
        let (d, r) = repo();
        save(&d, &r, "a");
        r.create_branch("x", None).unwrap();
        r.switch("x", false, false).unwrap();
        save(&d, &r, "b");
        r.switch("main", false, false).unwrap();
        let tree = r
            .commit_obj(&r.head_commit().unwrap().unwrap())
            .unwrap()
            .tree;
        r.store
            .update_ref("refs/tags/odd", None, tree, "T", "t")
            .unwrap();
        let ghost = ObjectId::from_hex(&"ab".repeat(32)).unwrap();
        r.store
            .update_ref("refs/milestones/ghost", None, ghost, "T", "t")
            .unwrap();
        assert_eq!(r.branch_loss("x").unwrap().only_here, 1);
    }

    /// Timing, run by hand: `cargo test --release -p butler-core --lib branch_loss_time -- --ignored --nocapture`.
    /// The versions are copies of one commit chained together, which is enough for the walk.
    #[test]
    #[ignore]
    fn branch_loss_time_with_10000_versions() {
        let (d, r) = repo();
        save(&d, &r, "a");
        let mut c = r.commit_obj(&r.head_commit().unwrap().unwrap()).unwrap();
        let mut chain = |from: ObjectId, n: usize, tag: &str| {
            let mut at = from;
            for i in 0..n {
                c.parents = vec![at];
                c.time += 1;
                c.message = format!("{tag}{i}");
                at = r.write(TAG_COMMIT, &c).unwrap().0;
            }
            at
        };
        let base = r.head_commit().unwrap().unwrap();
        let main_tip = chain(base, 10_000, "v");
        let side_tip = chain(main_tip, 10, "s");
        let who = "T";
        r.store
            .update_ref("refs/branches/main", Some(base), main_tip, who, "t")
            .unwrap();
        r.store
            .update_ref("refs/branches/side", None, side_tip, who, "t")
            .unwrap();
        r.tag("t", Some("main"), None).unwrap();
        let t = std::time::Instant::now();
        let l = r.branch_loss("side").unwrap();
        println!(
            "branch_loss side: {:?}, only here {}",
            t.elapsed(),
            l.only_here
        );
        let t = std::time::Instant::now();
        let l = r.branch_loss("main").unwrap();
        println!(
            "branch_loss main: {:?}, only here {}",
            t.elapsed(),
            l.only_here
        );
    }
}
