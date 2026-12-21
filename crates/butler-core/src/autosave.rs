//! Autosave commits, `watch` and `squash-autosave` (SPEC §13.2, M9).
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Office writes `~$name.docx` next to a document that is open.
fn office_lock_files(root: &Path) -> Vec<String> {
    let mut found = vec![];
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if e.path().is_dir() {
                if n != DIR {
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
    pub fn watch(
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
                Ok(None) => {}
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
        let _lock = self.store.lock()?;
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
