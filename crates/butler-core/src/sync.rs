//! Remotes, push, pull, clone, gc (SPEC §10, §6.5).
use super::*;
use butler_remote::{FolderRemote, Transport};
use butler_store::pack::PackWriter;

/// Unreachable loose objects younger than this are kept (SPEC §13.2).
const GC_KEEP_SECS: u64 = 14 * 24 * 3600;

/// Age in seconds below which unreachable objects are kept. Tests of test-hooks builds set
/// `BUTLER_GC_KEEP_SECS=0` to collect at once; release builds ignore the variable.
fn gc_keep_secs() -> u64 {
    #[cfg(feature = "test-hooks")]
    {
        if let Some(s) = std::env::var("BUTLER_GC_KEEP_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
        {
            return s;
        }
    }
    GC_KEEP_SECS
}

#[derive(Debug, Serialize)]
pub struct PushResult {
    pub remote: String,
    pub branch: String,
    pub tip: String,
    pub objects_sent: usize,
    pub pack: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct PullResult {
    pub remote: String,
    pub branch: String,
    pub packs_fetched: usize,
    /// One line per tip that was brought in.
    pub steps: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct GcResult {
    pub dry_run: bool,
    pub packed: usize,
    pub already_packed_loose_removed: usize,
    pub unreachable_removed: usize,
    pub unreachable_kept_young: usize,
    pub pack: Option<String>,
    /// Autosaves that retention removed, or with `dry_run` would remove (SPEC-004 FR-10).
    pub retention: Retention,
}

fn valid_remote_name(n: &str) -> bool {
    !n.is_empty()
        && n.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

impl Repo {
    pub fn whoami(&self) -> (String, String, String) {
        let m = self.me();
        (m.name, m.email, m.device)
    }

    // ---- remotes -------------------------------------------------------------

    /// name -> folder path
    pub fn remotes(&self) -> Result<BTreeMap<String, String>> {
        Ok(self
            .config_list()?
            .into_iter()
            .filter_map(|(k, v)| {
                let n = k.strip_prefix("remote.")?.strip_suffix(".path")?;
                Some((n.to_string(), v))
            })
            .collect())
    }

    pub fn remote_add(&self, name: &str, folder: &Path) -> Result<()> {
        if !valid_remote_name(name) {
            return Err(Error::User(format!(
                "'{name}' is not a good remote name; use letters, digits, '-' and '_', for example backup"
            )));
        }
        if self.remotes()?.contains_key(name) {
            return Err(Error::User(format!(
                "remote '{name}' already exists; remove it first with `butler remote remove {name}`"
            )));
        }
        let abs = std::path::absolute(folder).map_err(|e| Error::io(folder, e))?;
        self.config_set(
            &format!("remote.{name}.path"),
            &abs.to_string_lossy(),
            false,
        )?;
        Ok(())
    }

    pub fn remote_remove(&self, name: &str) -> Result<()> {
        if !self.config_unset(&format!("remote.{name}.path"))? {
            return Err(Error::User(format!(
                "no remote '{name}'; see `butler remote list`"
            )));
        }
        Ok(())
    }

    /// `name` or the only remote, else `origin`.
    fn pick_remote(&self, name: Option<&str>) -> Result<(String, PathBuf)> {
        let all = self.remotes()?;
        let n = match name {
            Some(n) => n.to_string(),
            None if all.len() == 1 => all.keys().next().cloned().unwrap_or_default(),
            None if all.contains_key("origin") => "origin".into(),
            None => return Err(Error::User(
                "no remote chosen; add one with `butler remote add <name> <folder>`, or name it"
                    .into(),
            )),
        };
        if !valid_remote_name(&n) {
            return Err(Error::Policy(format!(
                "invalid remote name '{}'. Do not trust this project folder",
                Repo::names_text(&[n])
            )));
        }
        let p = all
            .get(&n)
            .ok_or_else(|| Error::User(format!("no remote '{n}'; see `butler remote list`")))?;
        Ok((n, PathBuf::from(p)))
    }

    // ---- object walk ---------------------------------------------------------

    /// Every object reachable from `roots` (commits, tags, trees, manifests, chunks). Objects in `skip`
    /// are not entered: the caller knows they are complete.
    fn reachable(&self, roots: &[ObjectId], skip: &HashSet<ObjectId>) -> Result<HashSet<ObjectId>> {
        let mut seen: HashSet<ObjectId> = HashSet::new();
        let mut commits = vec![];
        for r in roots {
            if skip.contains(r) {
                continue;
            }
            if self.commit_obj(r).is_ok() {
                commits.push(*r);
            } else if let Ok(t) = self.read::<Tag>(TAG_TAG, r) {
                seen.insert(*r);
                commits.push(t.target);
            } else {
                let rv: Review = self.read(TAG_REVIEW, r)?;
                seen.insert(*r);
                commits.push(rv.target);
            }
        }
        while let Some(c) = commits.pop() {
            if skip.contains(&c) || !seen.insert(c) {
                continue;
            }
            let co = self.commit_obj(&c)?;
            commits.extend(co.parents.iter().copied());
            if let Some(p) = co.prov {
                seen.insert(p);
            }
            let mut trees = vec![co.tree];
            while let Some(t) = trees.pop() {
                if skip.contains(&t) || !seen.insert(t) {
                    continue;
                }
                let tr: Tree = self.read(TAG_TREE, &t)?;
                for e in tr.entries {
                    if e.kind == EntryKind::Dir {
                        trees.push(e.id);
                    } else if !skip.contains(&e.id) && seen.insert(e.id) {
                        let m: BlobManifest = self.read(TAG_BLOB, &e.id)?;
                        for ch in m.chunks {
                            if !skip.contains(&ch.id) {
                                seen.insert(ch.id);
                            }
                        }
                    }
                }
            }
        }
        Ok(seen)
    }

    fn all_ref_values(&self, prefix: &str) -> Result<Vec<ObjectId>> {
        let mut v = vec![];
        for r in self.store.list_refs(prefix)? {
            v.extend(self.store.read_ref(&r)?);
        }
        Ok(v)
    }

    // ---- push ------------------------------------------------------------------

    /// Send what the remote lacks, then write this device's refs (SPEC §10.3).
    pub fn push(&self, remote: Option<&str>, branch: Option<&str>) -> Result<PushResult> {
        let (name, path) = self.pick_remote(remote)?;
        butler_remote::check_device_id(&self.config.core.device_id)?;
        let rem = FolderRemote::open_or_init(&path)?;
        let branch = match branch {
            Some(b) => b.to_string(),
            None => self.current_branch()?,
        };
        let tip = self
            .store
            .read_ref(&format!("refs/branches/{branch}"))?
            .ok_or_else(|| {
                Error::User(format!(
                    "no branch '{branch}' with commits; see `butler branch`"
                ))
            })?;
        let mut roots = vec![tip];
        let mut ref_files = vec![(format!("branches/{branch}"), tip)];
        for dir in ["tags", "milestones", "reviews"] {
            for r in self.store.list_refs(&format!("refs/{dir}"))? {
                if let Some(id) = self.store.read_ref(&r)? {
                    roots.push(id);
                    ref_files.push((r.trim_start_matches("refs/").to_string(), id));
                }
            }
        }
        let have = rem.have()?;
        let want = self.reachable(&roots, &have)?;
        let mut sent = 0;
        let mut pack = None;
        if !want.is_empty() {
            let mut w = PackWriter::new(&self.store.root.join("tmp"))?;
            for id in &want {
                let stored = self.store.stored(id)?.ok_or_else(|| {
                    Error::Integrity(format!("object {id} is missing locally; run `butler fsck`"))
                })?;
                w.add(*id, &stored)?;
                sent += 1;
            }
            pack = Some(rem.push_pack(w)?);
        }
        let dev = &self.config.core.device_id;
        for (n, id) in ref_files {
            rem.write_ref(dev, &n, id)?;
        }
        Ok(PushResult {
            remote: name,
            branch,
            tip: tip.to_hex(),
            objects_sent: sent,
            pack,
        })
    }

    // ---- pull ------------------------------------------------------------------

    /// FR-44: refuse a version that holds a path outside the project or in `.butler`, before anything of the project
    /// changes. Returns the paths of `.git`, `.hg` and `.svn` that are left out and never written (FR-34).
    pub(crate) fn vet_version(&self, id: &ObjectId) -> Result<Vec<String>> {
        let mut left = vec![];
        for k in self.flatten_tree(&self.commit_obj(id)?.tree, true)?.keys() {
            if butler_policy::reserved(k) {
                left.push(k.clone());
            } else {
                links::refuse_reserved(&self.root.join(k), k)?;
            }
        }
        Ok(left)
    }

    /// Write a commit's files into an empty branch (first pull, clone). Refuses to overwrite other files.
    fn checkout_commit(&self, c: &ObjectId) -> Result<()> {
        let files = self.files_of(c)?;
        // every path is looked at before anything is read or written (FR-44)
        for k in files.keys() {
            links::refuse_reserved(&self.root.join(k), k)?;
            links::refuse_link_above(&self.root.join(k), k)?;
        }
        self.check_root_case(files.keys())?;
        for (k, l) in &files {
            let dest = self.root.join(k);
            if links::here(&dest, k).is_some_and(|m| !m.is_dir()) {
                let m: BlobManifest = self.read(TAG_BLOB, &l.id)?;
                if Self::content_hash_of_file(&dest) != Some(m.content_hash) {
                    return Err(Error::User(format!(
                        "{k}: a different file is already here; move it away, then pull again"
                    )));
                }
            }
        }
        for (k, l) in &files {
            let m: BlobManifest = self.read(TAG_BLOB, &l.id)?;
            self.write_leaf(&self.root.join(k), k, l, &m)?;
        }
        Ok(())
    }

    /// Fetch packs and refs, then bring other devices' tips for the current branch into it (SPEC §10.3).
    pub fn pull(&self, remote: Option<&str>) -> Result<PullResult> {
        self.pull_inner(remote, false)
    }

    fn pull_inner(&self, remote: Option<&str>, cloning: bool) -> Result<PullResult> {
        self.refuse_stopped()?;
        let (name, path) = self.pick_remote(remote)?;
        let rem = FolderRemote::open(&path)?;
        let branch = self.current_branch()?;
        if self.merge_state()?.is_some() {
            return Err(Error::User(
                "a merge is in progress; finish it with `butler commit`, or run `butler merge --abort`".into(),
            ));
        }
        let have: HashSet<String> = butler_store::pack::pack_names(&self.store.pack_dir())
            .into_iter()
            .collect();
        let mut fetched = 0;
        for p in rem.pack_names() {
            if !have.contains(&p) {
                rem.fetch_pack(&p, &self.store.pack_dir())?;
                fetched += 1;
            }
        }
        self.store.reload_packs();
        let (refs, mut warnings) = rem.read_refs()?;
        let me = &self.config.core.device_id;
        let mut tips: Vec<(String, ObjectId)> = vec![];
        // tags and the like that this pull takes over: only after the versions of the tips are checked (FR-44)
        let mut take: Vec<(String, ObjectId)> = vec![];
        for r in refs.iter().filter(|r| &r.device != me) {
            if self.peel(r.id).is_err() {
                warnings.push(format!(
                    "ignored refs/{}/{}: its objects are not in the remote's packs yet (still syncing?)",
                    r.device, r.name
                ));
                continue;
            }
            // remember where each device was, as a remote-tracking ref
            let tr = format!("refs/remotes/{name}/{}/{}", r.device, r.name);
            let cur = self.store.read_ref(&tr)?;
            if cur != Some(r.id) {
                self.store
                    .update_ref(&tr, cur, r.id, &self.config.user.name, "pull")?;
            }
            if r.name == format!("branches/{branch}") {
                tips.push((r.device.clone(), self.peel(r.id)?));
            } else if ["tags/", "milestones/", "reviews/"]
                .iter()
                .any(|d| r.name.starts_with(d))
            {
                take.push((r.name.clone(), r.id));
            } else if !r.name.starts_with("branches/") {
                // a stranger names where a ref goes: only what push itself sends is taken over
                warnings.push(format!(
                    "ignored refs/{}/{}: not a branch, tag, milestone or review",
                    r.device,
                    Repo::names_text(std::slice::from_ref(&r.name))
                ));
            }
        }
        // the versions that this pull brings in are looked at before the first tag or branch of the project moves
        let (mut left, mut vetted) = (std::collections::BTreeSet::new(), HashSet::new());
        let first = self.head_commit()?;
        let vet = |id: &ObjectId| {
            self.vet_version(id).map_err(|e| match e {
            // A failed clone cleans up its new repository; an existing project keeps the fetch.
            Error::Policy(msg) if !cloning => Error::Policy(format!(
                "{msg}. Your working files, branches and tags have not changed. The packs and names already fetched from the shared folder stay in .butler"
            )),
            other => other,
        })
        };
        // A merge can remove files from the current version too. Check it before taking tags.
        if let Some(id) = first {
            vet(&id)?;
        }
        for (_, t) in &tips {
            if vetted.insert(*t) && !first.is_some_and(|l| self.is_ancestor(t, &l).unwrap_or(false))
            {
                left.extend(vet(t)?);
            }
        }
        if let Some(f) = left.iter().next() {
            warnings.push(format!(
                "{} path(s) of .git, .hg or .svn in the shared folder were left out and are never written (the first: {})",
                left.len(),
                Repo::names_text(std::slice::from_ref(f))
            ));
        }
        for (n, id) in take {
            let local = format!("refs/{n}");
            match self.store.read_ref(&local)? {
                None => self
                    .store
                    .update_ref(&local, None, id, &self.config.user.name, "pull")?,
                Some(x) if x != id => {
                    warnings.push(format!("{n} differs between devices; kept the local one"))
                }
                _ => {}
            }
        }
        let mut steps = vec![];
        let mut seen_tip = HashSet::new();
        for (dev, t) in tips {
            if !seen_tip.insert(t) {
                continue;
            }
            let local = self.head_commit()?;
            if local.is_some_and(|l| self.is_ancestor(&t, &l).unwrap_or(false)) {
                continue;
            }
            let who = &dev[..8];
            match local {
                None => {
                    self.checkout_commit(&t)?;
                    let hr = self.head_ref()?;
                    self.store
                        .update_ref(&hr, None, t, &self.config.user.name, "pull")?;
                    steps.push(format!("took {branch} from device {who}"));
                }
                Some(_) => {
                    let m = self.merge(
                        &t.to_hex(),
                        Some(&format!("Merge {branch} from device {who}")),
                    )?;
                    steps.push(format!("device {who}: {}", m.outcome));
                }
            }
        }
        self.enforce_readonly();
        warnings.extend(self.take_skipped());
        if steps.is_empty() {
            steps.push("already up to date".into());
        }
        Ok(PullResult {
            remote: name,
            branch,
            packs_fetched: fetched,
            steps,
            warnings,
        })
    }

    /// New repository in `dest` from a folder remote.
    pub fn clone_from(folder: &Path, dest: &Path) -> Result<(Repo, PullResult, Vec<String>)> {
        FolderRemote::open(folder)?;
        // what a clone that fails must remove again: the folders it makes, or only `.butler` in a folder that was there
        let abs = std::path::absolute(dest).map_err(|e| Error::io(dest, e))?;
        let made = abs
            .ancestors()
            .take_while(|a| !a.exists())
            .last()
            .map(Path::to_path_buf);
        let had_repo = abs.join(DIR).exists(); // never remove a repository that was there
        let res = Self::clone_into(folder, dest);
        if res.is_err() && !had_repo {
            let _ = fs::remove_dir_all(made.unwrap_or_else(|| abs.join(DIR)));
        }
        res
    }

    fn clone_into(folder: &Path, dest: &Path) -> Result<(Repo, PullResult, Vec<String>)> {
        let (repo, mut warns) = Repo::init(dest)?;
        repo.remote_add("origin", folder)?;
        // `main` if the remote has it, else the first branch any device pushed
        let (refs, _) = FolderRemote::open(folder)?.read_refs()?;
        let names: Vec<&str> = refs
            .iter()
            .filter_map(|r| r.name.strip_prefix("branches/"))
            .collect();
        if !names.contains(&"main") {
            if let Some(first) = names.first() {
                repo.set_head(first)?;
            }
        }
        let res = repo.pull_inner(Some("origin"), true)?;
        warns.extend(res.warnings.iter().cloned());
        Ok((repo, res, warns))
    }

    // ---- gc ------------------------------------------------------------------------

    /// Pack loose objects and drop unreachable ones older than 14 days (SPEC §6.5, §13.2).
    pub fn gc(&self, dry_run: bool) -> Result<GcResult> {
        if !dry_run {
            self.forbid_in_clinical("gc")?;
        }
        let lock = self.lock_clean()?;
        // retention first, so the objects it leaves behind are unreachable when collected below
        let retention = self.run_retention_full(&lock, !dry_run)?;
        let mut roots = vec![];
        for p in [
            "refs/branches",
            "refs/tags",
            "refs/milestones",
            "refs/remotes",
            "refs/autosave",
            "refs/reviews",
            "refs/stash",
        ] {
            roots.extend(self.all_ref_values(p)?);
        }
        if let Some(st) = self.merge_state()? {
            roots.extend([st.ours, st.theirs]);
        }
        let live = self.reachable(&roots, &HashSet::new())?;
        let in_pack = butler_store::pack::ids_in(&self.store.pack_dir())?;
        let (mut to_pack, mut dup, mut dead, mut young) = (vec![], vec![], vec![], 0usize);
        for id in self.store.list_loose()? {
            if in_pack.contains(&id) {
                dup.push(id);
            } else if live.contains(&id) {
                to_pack.push(id);
            } else if self
                .store
                .loose_age_secs(&id)
                .is_some_and(|a| a >= gc_keep_secs())
            {
                dead.push(id);
            } else {
                young += 1;
            }
        }
        let mut res = GcResult {
            dry_run,
            packed: to_pack.len(),
            already_packed_loose_removed: dup.len(),
            unreachable_removed: dead.len(),
            unreachable_kept_young: young,
            pack: None,
            retention,
        };
        if dry_run {
            return Ok(res);
        }
        if !to_pack.is_empty() {
            let mut w = PackWriter::new(&self.store.root.join("tmp"))?;
            for id in &to_pack {
                let b = self
                    .store
                    .stored(id)?
                    .ok_or_else(|| Error::Integrity(format!("object {id} vanished during gc")))?;
                w.add(*id, &b)?;
            }
            let name = w.finish(&self.store.pack_dir())?;
            self.store.reload_packs();
            // Delete loose copies only when the pack can serve every one of them.
            let idx = butler_store::pack::PackIdx::load(&self.store.pack_dir(), &name)?;
            idx.verify()?;
            let ids: HashSet<ObjectId> = idx.entries.iter().map(|e| e.0).collect();
            if to_pack.iter().any(|i| !ids.contains(i)) {
                return Err(Error::Integrity(
                    "the new pack lacks some objects; nothing was deleted".into(),
                ));
            }
            res.pack = Some(name);
        }
        for id in to_pack.iter().chain(&dup).chain(&dead) {
            self.store.remove_loose(id)?;
        }
        if !dead.is_empty() {
            // the index may point at manifests or chunks that were just removed
            let _ = fs::remove_file(self.store.root.join("index.bin"));
        }
        Ok(res)
    }
}

#[cfg(test)]
#[path = "shared_paths_tests.rs"]
mod shared_paths;
