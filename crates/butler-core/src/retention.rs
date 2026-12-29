//! Retention of old autosaves (SPEC-004 FR-10, NFR-2, AC-6). Runs after each commit and in `gc`.
//! An autosave older than `retention.autosave_days` goes away unless something keeps it; objects it
//! leaves behind are collected by `gc` later, like any other unreachable object.
use super::autosave::chain_ref;
use super::*;
use butler_remote::{FolderRemote, Transport};

/// What a retention run removed, or with `--dry-run` would remove. The same set either way.
#[derive(Debug, Default, Serialize)]
pub struct Retention {
    pub days: i64,
    /// Why nothing was removed, when the user should know.
    pub note: Option<String>,
    /// Things the user should see once: a commit shows them as warnings.
    pub warnings: Vec<String>,
    pub removed: Vec<RemovedAutosave>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RemovedAutosave {
    pub branch: String,
    pub id: String,
    pub time: i64,
    pub message: String,
}

/// Current time in Unix seconds. Test-hooks builds read `BUTLER_RETENTION_NOW` to test ages.
fn now_secs() -> i64 {
    #[cfg(feature = "test-hooks")]
    {
        if let Some(s) = std::env::var("BUTLER_RETENTION_NOW")
            .ok()
            .and_then(|v| v.parse().ok())
        {
            return s;
        }
    }
    jiff::Timestamp::now().as_second()
}

/// The tip of one autosave chain (see `Chain`), found without reading commits.
pub(crate) struct Head {
    pub aref: String,
    pub branch: String,
    pub kept: bool,
    pub tip: ObjectId,
    /// Time of the newest autosave when the ref name says so.
    pub time: Option<i64>,
    pub dups: Vec<String>,
}

/// One autosave chain, oldest autosave first. Either the live chain of a branch
/// (`refs/autosave/<branch>`) or one kept after a save (`refs/autosave/@/<tip>.<branch>`; see autosave.rs).
pub(crate) struct Chain {
    pub aref: String,
    pub branch: String,
    /// Kept after a normal save (the branch has a later version).
    pub kept: bool,
    pub tip: ObjectId,
    pub commits: Vec<(ObjectId, Commit)>,
    /// Other refs that hold the same tip (a crash between the two steps of keeping a chain).
    pub dups: Vec<String>,
}

/// A frozen retention decision. GC walks the proposed tips and rewritten commits
/// in memory before it has permission to change even the first ref.
#[derive(Default)]
pub(crate) struct RetentionPlan {
    pub tips: HashMap<String, Option<ObjectId>>,
    pub commits: HashMap<ObjectId, Commit>,
    changes: Vec<(Chain, Vec<bool>)>,
    cache: Option<(Option<i64>, i64)>,
}

impl Repo {
    /// Days to keep autosaves; `None` when retention is off.
    fn retention_days(&self) -> Result<Option<i64>> {
        if self.config_get("retention.enabled")?.as_deref() == Some("false") {
            return Ok(None);
        }
        match self.config_get("retention.autosave_days")? {
            None => Ok(Some(30)),
            Some(v) => v
                .trim()
                .parse::<i64>()
                .ok()
                .filter(|n| (1..=3650).contains(n))
                .map(Some)
                .ok_or_else(|| {
                    Error::User(format!(
                        "retention.autosave_days is '{v}'; use a whole number from 1 to 3650"
                    ))
                }),
        }
    }

    /// The tips of all autosave chains, without reading any commit. A tip held by two refs (a stop between
    /// the two steps of keeping a chain) is one head; the kept ref comes first and the other is in `dups`.
    pub(crate) fn autosave_heads(&self) -> Result<Vec<Head>> {
        self.read_autosave_heads(true)
    }

    fn read_autosave_heads(&self, rebuild_kept: bool) -> Result<Vec<Head>> {
        let mut out: Vec<Head> = vec![];
        let mut at: HashMap<ObjectId, usize> = HashMap::new();
        let mut refs = self.autosave_ref_names()?;
        refs.sort_by_key(|r| !chain_ref(r).1);
        let side = self.kept_branches(); // kept chains first, so a leftover live ref is the duplicate
        for aref in refs {
            let (named, kept, time, name_tip) = chain_ref(&aref);
            // a kept ref says its tip in its name, so listing opens no ref file; a live ref is read
            let tip = match name_tip {
                Some(t) => t,
                None => {
                    super::autosave::count_open();
                    match self.store.read_ref(&aref)? {
                        Some(t) => t,
                        None => continue,
                    }
                }
            };
            if let Some(&i) = at.get(&tip) {
                out[i].dups.push(aref);
                continue;
            }
            at.insert(tip, out.len());
            let branch = match named {
                Some(b) => b,
                None => match side.get(&tip) {
                    Some(b) => b.clone(),
                    // the list file was lost: the autosave commit itself names its branch. A branch that no
                    // longer exists (or was renamed) is shown as "was: <name>"; no name at all stays unknown.
                    None => match self
                        .commit_obj(&tip)
                        .ok()
                        .and_then(|c| c.meta.get("branch").cloned())
                    {
                        Some(Value::Text(b)) => {
                            let label = if self
                                .store
                                .read_ref(&format!("refs/branches/{b}"))?
                                .is_some()
                            {
                                b
                            } else {
                                format!("was: {b}")
                            };
                            if rebuild_kept {
                                self.set_kept_branch(&tip, &label);
                            }
                            label
                        }
                        _ => String::new(),
                    },
                },
            };
            out.push(Head {
                aref,
                branch,
                kept,
                tip,
                time,
                dups: vec![],
            });
        }
        Ok(out)
    }

    pub(crate) fn autosave_chains(&self) -> Result<Vec<Chain>> {
        self.read_autosave_chains(true)
    }

    /// Restore preflight must not rebuild `autosave.kept`, even when a branch label is missing.
    pub(crate) fn autosave_chains_for_restore(&self) -> Result<Vec<Chain>> {
        self.read_autosave_chains(false)
    }

    fn read_autosave_chains(&self, rebuild_kept: bool) -> Result<Vec<Chain>> {
        let mut out = vec![];
        for h in self.read_autosave_heads(rebuild_kept)? {
            let mut commits = vec![];
            let mut cur = Some(h.tip);
            while let Some(id) = cur {
                let c = self.commit_obj(&id)?;
                if c.kind != CommitKind::Autosave {
                    break;
                }
                cur = c.parents.first().copied();
                commits.push((id, c));
            }
            commits.reverse();
            out.push(Chain {
                aref: h.aref,
                branch: h.branch,
                kept: h.kept,
                tip: h.tip,
                commits,
                dups: h.dups,
            });
        }
        Ok(out)
    }

    // ---- the due-time cache --------------------------------------------------------
    // `.butler/retention.cache` holds "<oldest removable autosave time or -> <number of autosave refs>", so a
    // save can tell without reading any autosave that none is due yet. A missing or stale file only means a
    // full look; `gc` always takes the full look.

    fn cache_file(&self) -> PathBuf {
        self.store.root.join("retention.cache")
    }

    /// Names of the refs under `refs/autosave`. Same result as `Store::list_refs`, but the file type comes
    /// from the directory listing, with no call per file (1,000 chains list in a few milliseconds).
    fn autosave_ref_names(&self) -> Result<Vec<String>> {
        let (mut out, mut stack) = (
            vec![],
            vec![(
                "refs/autosave".to_string(),
                self.store.root.join("refs/autosave"),
            )],
        );
        while let Some((name, dir)) = stack.pop() {
            let rd = match fs::read_dir(&dir) {
                Ok(rd) => rd,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(Error::io(&dir, e)),
            };
            for e in rd {
                let e = match e {
                    Ok(e) => e,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                    Err(e) => return Err(Error::io(&dir, e)),
                };
                let n = format!("{name}/{}", e.file_name().to_string_lossy());
                match e.file_type() {
                    Ok(t) if t.is_dir() => stack.push((n, e.path())),
                    Ok(_) => out.push(n),
                    Err(_) => {}
                }
            }
        }
        out.sort();
        Ok(out)
    }

    pub(crate) fn ref_count(&self) -> usize {
        // an unreadable folder never matches a cached count, so the full run reports the error
        self.autosave_ref_names().map_or(usize::MAX, |v| v.len())
    }

    /// The cached oldest time when it can be trusted: same number of refs, checked less than a day ago, and
    /// not from the future (a due time further away than the retention period is never believed).
    pub(crate) fn read_cache(&self, now: i64) -> Option<Option<i64>> {
        let (oldest, n, checked) = self.read_cache_raw()?;
        let fresh = checked <= now && now - checked < 86_400;
        (n == self.ref_count() && fresh && oldest.is_none_or(|o| o <= now)).then_some(oldest)
    }

    fn read_cache_raw(&self) -> Option<(Option<i64>, usize, i64)> {
        let t = fs::read_to_string(self.cache_file()).ok()?;
        let mut it = t.split_whitespace();
        let oldest = match it.next()? {
            "-" => None,
            v => Some(v.parse().ok()?),
        };
        Some((oldest, it.next()?.parse().ok()?, it.next()?.parse().ok()?))
    }

    fn write_cache(&self, oldest: Option<i64>, checked: i64) {
        let o = oldest.map_or("-".to_string(), |v| v.to_string());
        let _ = fs::write(
            self.cache_file(),
            format!("{o} {} {checked}\n", self.ref_count()),
        );
    }

    pub(crate) fn drop_cache(&self) {
        let _ = fs::remove_file(self.cache_file());
    }

    /// A new autosave at time `t` exists: the oldest known time can only get smaller.
    pub(crate) fn note_autosave_time(&self, t: i64) {
        if let Some((old, _, checked)) = self.read_cache_raw() {
            self.write_cache(Some(old.map_or(t, |o| o.min(t))), checked);
        }
    }

    /// The commit a root points at: a commit, the target of a tag (milestones are tags) or of a review.
    /// `None` for any other kind of object. Err when the object is missing, so nothing is removed.
    fn root_commit(&self, r: &ObjectId) -> Result<Option<ObjectId>> {
        if !self.store.has(r) {
            return Err(Error::Integrity(format!("object {r} is missing")));
        }
        if self.commit_obj(r).is_ok() {
            return Ok(Some(*r));
        }
        if let Ok(t) = self.read::<Tag>(TAG_TAG, r) {
            return Ok(Some(t.target));
        }
        if let Ok(v) = self.read::<Review>(TAG_REVIEW, r) {
            return Ok(Some(v.target));
        }
        // not a commit, tag or review: fine when it is a sound object of another kind, else it is damaged
        if [TAG_TREE, TAG_BLOB, TAG_CHUNK, TAG_PROV]
            .iter()
            .any(|t| self.store.get(t, r).is_ok())
        {
            return Ok(None);
        }
        Err(Error::Integrity(format!(
            "object {r} cannot be read as a commit, tag or review"
        )))
    }

    /// Every commit that keeps an autosave: ancestors of branches, tags, milestones, reviews, stashes,
    /// remote tips (pushed) and a merge in progress. An unreadable root is an error, so nothing goes.
    /// A root of an unknown kind is skipped; the returned warnings name it.
    pub(crate) fn protected_commits(&self) -> Result<(HashSet<ObjectId>, Vec<String>)> {
        let mut roots: Vec<(String, ObjectId)> = vec![];
        for p in [
            "refs/branches",
            "refs/tags",
            "refs/milestones",
            "refs/reviews",
            "refs/stash",
            "refs/remotes",
        ] {
            for r in self.store.list_refs(p)? {
                if let Some(id) = self.store.read_ref(&r)? {
                    roots.push((r, id));
                }
            }
        }
        for folder in self.remotes()?.values() {
            let (refs, _) = FolderRemote::open(Path::new(folder))?.read_refs()?;
            roots.extend(refs.iter().map(|r| (format!("remote {folder}"), r.id)));
        }
        if let Some(st) = self.merge_state()? {
            roots.push(("merge in progress".into(), st.ours));
            roots.push(("merge in progress".into(), st.theirs));
        }
        let (mut seen, mut warns) = (HashSet::new(), vec![]);
        for (name, id) in &roots {
            match self.root_commit(id)? {
                Some(c) => seen.extend(self.ancestors(&c)?),
                None => warns.push(format!(
                    "retention ignored {name}: it points to an object that is not a commit, tag or review"
                )),
            }
        }
        Ok((seen, warns))
    }

    /// Remove the autosaves that retention allows to go, or with `apply` false only list them. The
    /// caller holds the repository lock, so the list and the removal see the same refs.
    /// Kept autosaves are rewritten when their parent goes; a protected autosave and everything under it
    /// stays, because a protected commit's parent link cannot change.
    pub(crate) fn run_retention(&self, lock: &RepoLock, apply: bool) -> Result<Retention> {
        self.retention_run(lock, apply, now_secs(), true)
    }

    /// GC never trusts the due-time cache. It needs the post-retention roots
    /// even for a trial, and must apply exactly this plan under the same lock.
    pub(crate) fn gc_retention(&self, lock: &RepoLock) -> Result<(Retention, RetentionPlan)> {
        let mut plan = RetentionPlan::default();
        let result = self.plan_retention(lock, now_secs(), false, &mut plan)?;
        Ok((result, plan))
    }

    #[cfg(test)]
    pub(crate) fn retention_at(&self, lock: &RepoLock, apply: bool, now: i64) -> Result<Retention> {
        self.retention_run(lock, apply, now, false)
    }

    pub(crate) fn retention_run(
        &self,
        lock: &RepoLock,
        apply: bool,
        now: i64,
        use_cache: bool,
    ) -> Result<Retention> {
        let mut plan = RetentionPlan::default();
        let mut out = self.plan_retention(lock, now, use_cache, &mut plan)?;
        if apply {
            self.apply_retention(lock, plan, &mut out);
        }
        Ok(out)
    }

    fn plan_retention(
        &self,
        _lock: &RepoLock,
        now: i64,
        use_cache: bool,
        plan: &mut RetentionPlan,
    ) -> Result<Retention> {
        let mut out = Retention::default();
        if self.is_clinical()? {
            out.note = Some(
                "retention is disabled under the clinical profile: autosaves are not in the audit log, so their removal would leave no record".into(),
            );
            return Ok(out);
        }
        let Some(days) = self.retention_days()? else {
            out.note = Some("retention is off (retention.enabled is false)".into());
            return Ok(out);
        };
        out.days = days;
        let cutoff = now - days * 86_400;
        if use_cache
            && self
                .read_cache(now)
                .is_some_and(|o| o.is_none_or(|t| t >= cutoff))
        {
            return Ok(out);
        }
        let chains = self.read_autosave_chains(false)?;
        // cheap check: nothing is due unless some autosave is older than the cutoff
        let oldest = chains
            .iter()
            .flat_map(|c| &c.commits)
            .map(|(_, x)| x.time)
            .min();
        if oldest.is_none_or(|t| t >= cutoff) {
            plan.cache = Some((oldest, now));
            return Ok(out);
        }
        let protected = match self.protected_commits() {
            Ok((p, skipped)) => {
                out.warnings.extend(skipped);
                p
            }
            Err(e) => {
                let m = format!("no autosave was removed: a ref or remote could not be read ({e})");
                out.warnings.push(m.clone());
                out.note = Some(m);
                return Ok(out);
            }
        };
        let mut oldest_left: Option<i64> = None;
        for ch in chains {
            let keep_upto = ch
                .commits
                .iter()
                .rposition(|(id, c)| protected.contains(id) || c.sig.is_some() || c.prov.is_some());
            // shortcut: protection that ends later is noticed at the next `gc`, which ignores the cache
            for (_, c) in ch.commits.iter().skip(keep_upto.map_or(0, |k| k + 1)) {
                if c.time >= cutoff {
                    oldest_left = Some(oldest_left.map_or(c.time, |o| o.min(c.time)));
                }
            }
            let gone: Vec<bool> = ch
                .commits
                .iter()
                .enumerate()
                .map(|(i, (_, c))| keep_upto.is_none_or(|k| i > k) && c.time < cutoff)
                .collect();
            if !gone.iter().any(|g| *g) {
                continue;
            }
            let tip = Self::rewrite_tip(&ch, &gone, &mut out.removed, |c| {
                let id = ObjectId::of(TAG_COMMIT, &encode(&c)?);
                plan.commits.insert(id, c);
                Ok(id)
            })?;
            plan.tips.insert(ch.aref.clone(), tip);
            for name in &ch.dups {
                plan.tips.insert(name.clone(), None);
            }
            plan.changes.push((ch, gone));
        }
        plan.cache = Some((oldest_left, now));
        Ok(out)
    }

    /// False if even one ref failed: the proposed graph must then not be used for GC.
    pub(crate) fn apply_retention(
        &self,
        _lock: &RepoLock,
        plan: RetentionPlan,
        out: &mut Retention,
    ) -> bool {
        let mut complete = true;
        out.removed.clear();
        for (ch, gone) in plan.changes {
            let before = out.removed.len();
            if let Err(e) = self.rewrite_chain(
                &ch,
                &gone,
                true,
                &self.config.user.name,
                "retention",
                &mut out.removed,
            ) {
                complete = false;
                out.removed.truncate(before);
                out.warnings.push(format!(
                    "retention could not finish the autosaves of branch '{}' ({e}); it will try again at the next gc",
                    ch.branch
                ));
            }
        }
        if let Some((oldest, now)) = plan.cache {
            self.write_cache(oldest, now);
        }
        complete
    }

    /// The same parent substitutions for in-memory planning and actual writes.
    fn rewrite_tip(
        ch: &Chain,
        gone: &[bool],
        removed: &mut Vec<RemovedAutosave>,
        mut write: impl FnMut(Commit) -> Result<ObjectId>,
    ) -> Result<Option<ObjectId>> {
        // old id -> the id that takes its place as a parent (None: no parent left)
        let mut surv: HashMap<ObjectId, Option<ObjectId>> = HashMap::new();
        for (i, (id, c)) in ch.commits.iter().enumerate() {
            let parent = c.parents.first().copied();
            let np = match parent {
                Some(p) => *surv.get(&p).unwrap_or(&Some(p)),
                None => None,
            };
            if gone[i] {
                surv.insert(*id, np);
                removed.push(RemovedAutosave {
                    branch: ch.branch.clone(),
                    id: id.to_hex(),
                    time: c.time,
                    message: c.message.lines().next().unwrap_or("").to_string(),
                });
            } else if np == parent {
                surv.insert(*id, Some(*id));
            } else {
                let mut c2 = c.clone();
                c2.parents = np.into_iter().collect();
                surv.insert(*id, Some(write(c2)?));
            }
        }
        let last = ch.commits.last().map(|(id, _)| *id).unwrap_or(ch.tip);
        // the newest kept autosave, if any, becomes the new tip; none left means the ref goes
        Ok(surv
            .get(&last)
            .copied()
            .flatten()
            .filter(|_| gone.iter().any(|g| !g)))
    }

    /// Remove the flagged autosaves. The caller holds the repository lock.
    pub(crate) fn rewrite_chain(
        &self,
        ch: &Chain,
        gone: &[bool],
        apply: bool,
        who: &str,
        cmd: &str,
        removed: &mut Vec<RemovedAutosave>,
    ) -> Result<()> {
        let tip = Self::rewrite_tip(ch, gone, removed, |c| {
            if apply {
                Ok(self.write(TAG_COMMIT, &c)?.0)
            } else {
                Ok(ObjectId::of(TAG_COMMIT, &encode(&c)?))
            }
        })?;
        if !apply {
            return Ok(());
        }
        match tip {
            Some(new_tip) if ch.kept && new_tip != ch.tip => {
                // the name carries the time of the newest autosave and the tip, so the chain gets a new name
                let t = ch
                    .commits
                    .iter()
                    .enumerate()
                    .rev()
                    .find(|(i, _)| !gone[*i])
                    .map_or(0, |(_, (_, c))| c.time);
                self.set_kept_branch(&new_tip, &ch.branch);
                // a stop between the two steps leaves both refs; the next run finds the new one in place and
                // only removes the old one. A name held by another tip is never taken over.
                let mut at = t;
                let to = loop {
                    let to = super::autosave::kept_ref(at, &new_tip);
                    match self.store.read_ref(&to)? {
                        None => {
                            self.store.update_ref(&to, None, new_tip, who, cmd)?;
                            break to;
                        }
                        Some(x) if x == new_tip => break to,
                        Some(_) if at < t + 100 => at += 1,
                        Some(_) => {
                            return Err(Error::Integrity(
                                "no free name for a kept autosave chain".into(),
                            ))
                        }
                    }
                };
                if to != ch.aref && self.store.read_ref(&ch.aref)? == Some(ch.tip) {
                    self.store.delete_ref(&ch.aref, ch.tip, who, cmd)?;
                }
            }
            Some(new_tip) => self
                .store
                .update_ref(&ch.aref, Some(ch.tip), new_tip, who, cmd)?,
            None => self.store.delete_ref(&ch.aref, ch.tip, who, cmd)?,
        }
        for d in &ch.dups {
            self.store.delete_ref(d, ch.tip, who, cmd)?;
        }
        Ok(())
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
        r.config_set("retention.enabled", "true", false).unwrap();
        r.config_set("retention.autosave_days", "30", false)
            .unwrap();
        (t, r)
    }

    fn write(t: &tempfile::TempDir, text: &str) {
        std::fs::write(t.path().join("a.txt"), text).unwrap();
    }

    /// Saves the working folder as an autosave and returns its id.
    fn autosave(r: &Repo, t: &tempfile::TempDir, text: &str) -> ObjectId {
        write(t, text);
        r.autosave().unwrap().unwrap();
        r.store.read_ref("refs/autosave/main").unwrap().unwrap()
    }

    fn time_of(r: &Repo, id: &ObjectId) -> i64 {
        r.commit_obj(id).unwrap().time
    }

    /// Removes (or lists, `apply` false) with the clock set to `now`.
    fn run(r: &Repo, apply: bool, now: i64) -> Retention {
        let lock = r.store.lock().unwrap();
        r.retention_at(&lock, apply, now).unwrap()
    }

    #[test]
    fn old_autosave_goes_and_a_young_one_above_it_is_rewritten() {
        let (t, r) = repo();
        write(&t, "base\n");
        r.commit("base", false, &[]).unwrap();
        let base = r.head_commit().unwrap().unwrap();
        let a1 = autosave(&r, &t, "one\n");
        std::thread::sleep(std::time::Duration::from_millis(1100));
        let a2 = autosave(&r, &t, "two\n");
        let now = time_of(&r, &a1) + 30 * DAY + 1;
        assert!(time_of(&r, &a2) > time_of(&r, &a1));

        let listed = run(&r, false, now);
        assert_eq!(listed.removed.len(), 1);
        assert_eq!(listed.removed[0].id, a1.to_hex());
        assert_eq!(
            r.store.read_ref("refs/autosave/main").unwrap(),
            Some(a2),
            "a dry run changes nothing"
        );

        let applied = run(&r, true, now);
        assert_eq!(applied.removed.len(), listed.removed.len());
        let tip = r.store.read_ref("refs/autosave/main").unwrap().unwrap();
        assert_ne!(tip, a2, "the young autosave was rewritten");
        let c = r.commit_obj(&tip).unwrap();
        assert_eq!(c.parents, vec![base], "it now sits on the normal commit");
        assert_eq!(c.kind, CommitKind::Autosave);
        assert_eq!(c.tree, r.commit_obj(&a2).unwrap().tree);
    }

    #[test]
    fn tagged_autosave_and_everything_under_it_stays() {
        let (t, r) = repo();
        write(&t, "base\n");
        r.commit("base", false, &[]).unwrap();
        let a1 = autosave(&r, &t, "one\n");
        let a2 = autosave(&r, &t, "two\n");
        let a3 = autosave(&r, &t, "three\n");
        r.tag("keep", Some(&a2.to_hex()), None).unwrap();
        let now = time_of(&r, &a3) + 60 * DAY;

        let got = run(&r, true, now);
        assert_eq!(got.removed.len(), 1, "only the autosave above the tag goes");
        assert_eq!(got.removed[0].id, a3.to_hex());
        assert_eq!(
            r.store.read_ref("refs/autosave/main").unwrap(),
            Some(a2),
            "the chain now ends at the tagged autosave"
        );
        assert!(r.commit_obj(&a1).is_ok());
    }

    #[test]
    fn unreadable_remote_keeps_every_autosave() {
        let (t, r) = repo();
        write(&t, "base\n");
        r.commit("base", false, &[]).unwrap();
        let a1 = autosave(&r, &t, "one\n");
        let gone = t.path().join("no-such-remote");
        r.config_set("remote.origin.path", &gone.to_string_lossy(), false)
            .unwrap();
        let now = time_of(&r, &a1) + 60 * DAY;

        let got = run(&r, true, now);
        assert!(got.removed.is_empty());
        assert!(got.note.unwrap().contains("could not be read"));
        assert_eq!(r.store.read_ref("refs/autosave/main").unwrap(), Some(a1));
    }

    #[test]
    fn off_and_clinical_remove_nothing() {
        let (t, r) = repo();
        write(&t, "base\n");
        r.commit("base", false, &[]).unwrap();
        let a1 = autosave(&r, &t, "one\n");
        let now = time_of(&r, &a1) + 60 * DAY;

        r.config_set("retention.enabled", "false", false).unwrap();
        let got = run(&r, true, now);
        assert!(got.removed.is_empty());
        assert!(got.note.unwrap().contains("off"));

        r.config_set("retention.enabled", "true", false).unwrap();
        r.config_set("profile.name", "clinical", false).unwrap();
        let got = run(&r, true, now);
        assert!(got.removed.is_empty());
        assert!(got.note.unwrap().contains("clinical"));
        assert_eq!(r.store.read_ref("refs/autosave/main").unwrap(), Some(a1));
    }

    /// Replaces the autosave `id` at `aref` with a copy changed by `f`; returns the new id.
    fn rewrite(r: &Repo, aref: &str, id: ObjectId, f: impl FnOnce(&mut Commit)) -> ObjectId {
        let mut c = r.commit_obj(&id).unwrap();
        f(&mut c);
        let (new, _) = r.write(TAG_COMMIT, &c).unwrap();
        r.store
            .update_ref(aref, Some(id), new, "T", "test")
            .unwrap();
        new
    }

    #[test]
    fn gc_trial_counts_the_rewritten_chain_without_changing_it() {
        let (t, r) = repo();
        write(&t, "base\n");
        r.commit("base", false, &[]).unwrap();
        let old = autosave(&r, &t, "old\n");
        rewrite(&r, "refs/autosave/main", old, |c| c.time -= 40 * DAY);
        let young = autosave(&r, &t, "young\n");
        let before = r.store.list_loose().unwrap();
        let trial = r.gc(true).unwrap();
        assert_eq!(trial.retention.removed.len(), 1);
        assert_eq!(r.store.list_loose().unwrap(), before);
        assert_eq!(r.store.read_ref("refs/autosave/main").unwrap(), Some(young));
        let done = r.gc(false).unwrap();
        assert_eq!(trial.packed, done.packed);
        assert_eq!(trial.unreachable_kept_young, done.unreachable_kept_young);
        assert_eq!(r.autosave_count().unwrap(), 1);
        assert!(r.fsck(true).unwrap().1.is_empty());
    }

    #[test]
    fn signed_autosave_is_kept() {
        let (t, r) = repo();
        write(&t, "base\n");
        r.commit("base", false, &[]).unwrap();
        let a1 = autosave(&r, &t, "one\n");
        let a1 = rewrite(&r, "refs/autosave/main", a1, |c| {
            c.sig = Some(Signature {
                alg: "ed25519".into(),
                key: "00".into(),
                sig: "00".into(),
            })
        });
        let now = time_of(&r, &a1) + 60 * DAY;
        let got = run(&r, true, now);
        assert!(got.removed.is_empty());
        assert_eq!(r.store.read_ref("refs/autosave/main").unwrap(), Some(a1));
    }

    #[test]
    fn run_record_autosave_is_kept() {
        let (t, r) = repo();
        write(&t, "base\n");
        r.commit("base", false, &[]).unwrap();
        let base = r.head_commit().unwrap().unwrap();
        let a1 = autosave(&r, &t, "one\n");
        let a1 = rewrite(&r, "refs/autosave/main", a1, |c| c.prov = Some(base));
        let now = time_of(&r, &a1) + 60 * DAY;
        let got = run(&r, true, now);
        assert!(got.removed.is_empty());
        assert_eq!(r.store.read_ref("refs/autosave/main").unwrap(), Some(a1));
    }

    #[test]
    fn autosave_pushed_to_a_remote_is_kept() {
        let (t, r) = repo();
        write(&t, "base\n");
        r.commit("base", false, &[]).unwrap();
        let a1 = autosave(&r, &t, "one\n");
        let a2 = autosave(&r, &t, "two\n");
        // a remote-tracking ref that names a1 means a1 reached a remote
        r.store
            .update_ref("refs/remotes/origin/dev/main", None, a1, "T", "test")
            .unwrap();
        let now = time_of(&r, &a2) + 60 * DAY;
        let got = run(&r, true, now);
        assert_eq!(got.removed.len(), 1, "only the autosave above a1 goes");
        assert_eq!(got.removed[0].id, a2.to_hex());
        assert_eq!(r.store.read_ref("refs/autosave/main").unwrap(), Some(a1));
    }

    #[test]
    fn milestone_and_review_keep_autosaves_and_an_odd_ref_is_skipped() {
        let (t, r) = repo();
        write(&t, "base\n");
        r.commit("base", false, &[]).unwrap();
        let base = r.head_commit().unwrap().unwrap();
        let a1 = autosave(&r, &t, "one\n");
        let a2 = autosave(&r, &t, "two\n");
        let a3 = autosave(&r, &t, "three\n");
        r.milestone("m1", Some(&a1.to_hex()), None).unwrap();
        let review = Review {
            v: 1,
            target: a2,
            reviewer: Person {
                name: "T".into(),
                email: "t@localhost".into(),
            },
            time: 0,
            verdict: Verdict::Approved,
            message: "ok".into(),
            subject: "m1".into(),
            comments: vec![],
            sig: None,
            extra: BTreeMap::new(),
        };
        let (rid, _) = r.write(TAG_REVIEW, &review).unwrap();
        r.store
            .update_ref(
                &format!("refs/reviews/{}", rid.to_hex()),
                None,
                rid,
                "T",
                "test",
            )
            .unwrap();
        // a tag name pointing at a tree is not a commit, tag or review: skipped with a warning
        let tree = r.commit_obj(&base).unwrap().tree;
        r.store
            .update_ref("refs/tags/odd", None, tree, "T", "test")
            .unwrap();
        let now = time_of(&r, &a3) + 60 * DAY;
        let got = run(&r, true, now);
        assert_eq!(
            got.removed.len(),
            1,
            "the milestone and review keep a1 and a2"
        );
        assert_eq!(got.removed[0].id, a3.to_hex());
        assert!(got.warnings.iter().any(|w| w.contains("refs/tags/odd")));
        assert_eq!(r.store.read_ref("refs/autosave/main").unwrap(), Some(a2));
    }

    #[test]
    fn damaged_review_stops_retention_and_gc() {
        let (t, r) = repo();
        write(&t, "base\n");
        r.commit("base", false, &[]).unwrap();
        let a1 = autosave(&r, &t, "one\n");
        let review = Review {
            v: 1,
            target: a1,
            reviewer: Person {
                name: "T".into(),
                email: "t@localhost".into(),
            },
            time: 0,
            verdict: Verdict::Approved,
            message: "ok".into(),
            subject: "x".into(),
            comments: vec![],
            sig: None,
            extra: BTreeMap::new(),
        };
        let (rid, _) = r.write(TAG_REVIEW, &review).unwrap();
        r.store
            .update_ref(
                &format!("refs/reviews/{}", rid.to_hex()),
                None,
                rid,
                "T",
                "test",
            )
            .unwrap();
        let h = rid.to_hex();
        let p = t
            .path()
            .join(".butler/objects/loose")
            .join(&h[..2])
            .join(&h[2..]);
        std::fs::write(&p, b"\0damaged").unwrap();
        let before = r.store.list_loose().unwrap().len();
        let lock = r.store.lock().unwrap();
        let now = time_of(&r, &a1) + 60 * DAY;
        let got = r.retention_at(&lock, true, now).unwrap();
        assert!(got.removed.is_empty() && got.note.is_some(), "{got:?}");
        drop(lock);
        assert!(r.gc(false).is_err());
        assert_eq!(r.store.read_ref("refs/autosave/main").unwrap(), Some(a1));
        assert_eq!(r.store.list_loose().unwrap().len(), before);
    }

    #[test]
    fn two_branches_are_handled_in_one_run() {
        let (t, r) = repo();
        write(&t, "base\n");
        r.commit("base", false, &[]).unwrap();
        let a1 = autosave(&r, &t, "one\n");
        r.store
            .update_ref("refs/autosave/dev", None, a1, "T", "test")
            .unwrap();
        // a chain of its own (two refs with one tip count as one chain)
        let d1 = rewrite(&r, "refs/autosave/dev", a1, |c| c.message = "dev".into());
        assert_ne!(d1, a1);
        let now = time_of(&r, &a1) + 60 * DAY;
        let got = run(&r, true, now);
        let mut branches: Vec<String> = got.removed.iter().map(|x| x.branch.clone()).collect();
        branches.sort();
        assert_eq!(branches, vec!["dev".to_string(), "main".to_string()]);
        assert_eq!(r.store.read_ref("refs/autosave/main").unwrap(), None);
        assert_eq!(r.store.read_ref("refs/autosave/dev").unwrap(), None);
    }
}
