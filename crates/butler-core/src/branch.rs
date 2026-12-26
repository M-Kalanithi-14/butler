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
        self.audit(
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
        self.audit("branch_delete", json!({"name": name, "force": force}))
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

    pub fn rename_branch(&self, old: &str, new: &str) -> Result<()> {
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
            return Err(Error::User(format!(
                "branch '{new}' already exists; pick another name"
            )));
        }
        let who = &self.config.user.name;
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
            if self
                .store
                .update_ref(&to, None, id, who, "branch rename")
                .is_ok()
            {
                self.store.delete_ref(&live, id, who, "branch rename")?;
            }
        }
        for h in self.autosave_heads()? {
            if h.kept && h.branch == old {
                self.set_kept_branch(&h.tip, new);
            }
        }
        Ok(())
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
        if target.is_none() {
            // A new branch keeps local edits. An unborn branch has no ref until its first commit.
            if let Some(c) = cur {
                self.store
                    .update_ref(&r, None, c, &self.config.user.name, "switch --create")?;
            }
            self.set_head(name)?;
            return Ok(vec![]);
        }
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
        self.transact("switch", name, &format!("The switch to '{name}'"), |tx| {
            tx.apply(&acts)?;
            self.set_head(name)?;
            idx.save(&self.store);
            Ok(())
        })?;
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
        self.audit("milestone", json!({"name": name, "object": id.to_hex()}))?;
        Ok(id)
    }

    /// A plain tag: a name for a version. With a message it is annotated.
    pub fn tag(&self, name: &str, rev: Option<&str>, message: Option<&str>) -> Result<ObjectId> {
        let id = self.make_tag("tags", name, rev, message, message.is_some())?;
        self.audit("tag", json!({"name": name, "object": id.to_hex()}))?;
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
            .delete_ref(&r, id, &self.config.user.name, "tag delete")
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
