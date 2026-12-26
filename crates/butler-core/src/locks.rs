//! Locks (SPEC §9.3): `locks.json` locally, plus the remote lock table when a remote is set.
use super::*;
use butler_policy::{Attrs, Policy};
use butler_remote::{FolderRemote, LockRecord, Owner, Transport};

/// Make a file writable again. Errors are ignored: the file may be gone. Never through a link: the mark of
/// what a link points to is not ours to change.
pub(crate) fn clear_readonly(p: &Path) {
    let Ok(md) = fs::symlink_metadata(p) else {
        return;
    };
    if md.file_type().is_symlink() {
        return;
    }
    let mut perm = md.permissions();
    if perm.readonly() {
        // Unix: only the owner gets write permission (0444 -> 0644); `set_readonly(false)` would open it to everybody.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            perm.set_mode(perm.mode() | 0o200);
        }
        #[cfg(not(unix))]
        {
            #[allow(clippy::permissions_set_readonly_false)]
            perm.set_readonly(false);
        }
        let _ = fs::set_permissions(p, perm);
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn clear_readonly_gives_write_to_the_owner_only() {
        let d = tempfile::tempdir().unwrap();
        for (from, to) in [(0o444, 0o644), (0o400, 0o600)] {
            let f = d.path().join(format!("f{from:o}"));
            fs::write(&f, "x").unwrap();
            fs::set_permissions(&f, fs::Permissions::from_mode(from)).unwrap();
            clear_readonly(&f);
            assert_eq!(fs::metadata(&f).unwrap().permissions().mode() & 0o777, to);
        }
    }
}

fn date(t: i64) -> String {
    jiff::Timestamp::from_second(t).map_or_else(|_| t.to_string(), |t| t.to_string())
}

impl Repo {
    pub fn me(&self) -> Owner {
        Owner {
            name: self.config.user.name.clone(),
            email: self.config.user.email.clone(),
            device: self.config.core.device_id.clone(),
        }
    }

    fn locks_file(&self) -> PathBuf {
        self.store.root.join("locks.json")
    }

    fn local_locks(&self) -> Result<Vec<LockRecord>> {
        match fs::read(self.locks_file()) {
            Ok(b) => serde_json::from_slice(&b).map_err(|e| {
                Error::Integrity(format!(
                    "locks.json is damaged ({e}); delete it and lock again"
                ))
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
            Err(e) => Err(Error::io(self.locks_file(), e)),
        }
    }

    fn save_local_locks(&self, v: &[LockRecord]) -> Result<()> {
        let b = serde_json::to_vec_pretty(v).map_err(|e| Error::Internal(e.to_string()))?;
        atomic_write(&self.store.root.join("tmp"), &self.locks_file(), &b)
    }

    /// The remote that holds the lock table: `origin`, else the first one.
    fn lock_remote(&self) -> Result<Option<FolderRemote>> {
        let all = self.remotes()?;
        match all.get("origin").or_else(|| all.values().next()) {
            Some(p) => {
                // Before creating the shared folder, recording a forced unlock or taking a lock.
                butler_remote::check_device_id(&self.config.core.device_id)?;
                Ok(Some(FolderRemote::open_or_init(Path::new(p))?))
            }
            None => Ok(None),
        }
    }

    pub fn lock(&self, path: &str, note: &str) -> Result<LockRecord> {
        self.refuse_stopped()?; // it changes the read-only mark of a file in the folder
        let r = self.lock_inner(path, note)?;
        self.audit("lock", json!({"path": path, "note": note}))?;
        Ok(r)
    }

    fn lock_inner(&self, path: &str, note: &str) -> Result<LockRecord> {
        let rel = norm_user_path(path)?;
        if rel.is_empty() {
            return Err(Error::User(
                "name a file to lock, for example `butler lock report.docx`".into(),
            ));
        }
        links::refuse_link_above(&self.root.join(&rel), &rel)?;
        let me = self.me();
        let mut mine = self.local_locks()?;
        if let Some(r) = mine.iter().find(|l| l.path == rel) {
            clear_readonly(&self.root.join(&rel));
            return Ok(r.clone());
        }
        let rec = LockRecord {
            path: rel.clone(),
            owner: me.clone(),
            time: jiff::Timestamp::now().as_second(),
            branch: self.current_branch().unwrap_or_default(),
            note: note.to_string(),
        };
        if let Some(rem) = self.lock_remote()? {
            match rem.lock_create(&rec)? {
                Err(cur) if cur.owner.device != me.device => {
                    return Err(Error::User(format!(
                        "{rel} is locked by {} <{}> since {}. Ask them to run `butler unlock {rel}`, or use `butler unlock --force {rel}` if you must",
                        cur.owner.name,
                        cur.owner.email,
                        date(cur.time)
                    )));
                }
                Err(_) => {}
                Ok(()) => {
                    // Cloud folders sync late: wait, then check we still own the file (SPEC §10.4).
                    let wait: u64 = self
                        .config_get("locks.confirm_wait_secs")?
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(5);
                    std::thread::sleep(std::time::Duration::from_secs(wait));
                    if rem
                        .lock_read(&rel)?
                        .is_none_or(|c| c.owner.device != me.device)
                    {
                        return Err(Error::User(format!(
                            "lost a race for {rel}: another device took the lock at the same time. The lock is not yours; try again later"
                        )));
                    }
                }
            }
        }
        mine.push(rec.clone());
        self.save_local_locks(&mine)?;
        clear_readonly(&self.root.join(&rel));
        Ok(rec)
    }

    pub fn unlock(&self, path: &str, force: bool) -> Result<()> {
        self.refuse_stopped()?;
        self.unlock_inner(path, force)?;
        self.audit("unlock", json!({"path": path, "force": force}))
    }

    fn unlock_inner(&self, path: &str, force: bool) -> Result<()> {
        let rel = norm_user_path(path)?;
        let me = self.me();
        let mut mine = self.local_locks()?;
        let rem = self.lock_remote()?;
        let remote_rec = match &rem {
            Some(r) => r.lock_read(&rel)?,
            None => None,
        };
        let held_here = mine.iter().any(|l| l.path == rel);
        match (&remote_rec, held_here) {
            (Some(r), _) if r.owner.device != me.device => {
                if !force {
                    return Err(Error::User(format!(
                        "{rel} is locked by {} <{}>, not you. Only they can release it, or use `butler unlock --force {rel}`",
                        r.owner.name, r.owner.email
                    )));
                }
                self.store.append_log(
                    &me.name,
                    &format!(
                        "unlock --force {rel} (held by {} <{}>)",
                        r.owner.name, r.owner.email
                    ),
                )?;
            }
            (None, false) => {
                return Err(Error::User(format!(
                    "{rel} is not locked; see `butler locks`"
                )))
            }
            _ => {}
        }
        if let (Some(rem), Some(r)) = (&rem, &remote_rec) {
            rem.lock_release(r, &me, r.owner.device != me.device)?;
        }
        mine.retain(|l| l.path != rel);
        self.save_local_locks(&mine)?;
        self.enforce_readonly();
        Ok(())
    }

    /// Local locks and the remote table, one entry per path.
    pub fn locks(&self) -> Result<Vec<LockRecord>> {
        let mut all = self.local_locks()?;
        if let Some(rem) = self.lock_remote()? {
            for r in rem.locks()? {
                if !all.iter().any(|l| l.path == r.path) {
                    all.push(r);
                }
            }
        }
        all.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(all)
    }

    /// Effective policy of one tracked path.
    pub(crate) fn policy_of(&self, attrs: &Attrs, reg: &Registry, rel: &str) -> Policy {
        let r = attrs.resolve(rel);
        if let Some(p) = r.policy {
            return p;
        }
        let mut head = vec![0u8; 8192];
        let p = self.root.join(rel);
        let n = if links::here(&p, rel).is_some_and(|m| m.is_file()) {
            File::open(&p)
                .and_then(|mut f| std::io::Read::read(&mut f, &mut head))
                .unwrap_or(0)
        } else {
            0 // a link is never read through
        };
        head.truncate(n);
        reg.select(Path::new(rel), &head, r.format.as_deref())
            .default_policy()
    }

    /// `lock`-policy files that this user has not locked become read-only; locked ones writable (SPEC §9.3).
    pub fn enforce_readonly(&self) {
        let (Ok(Some(h)), Ok((attrs, _)), Ok((reg, _)), Ok(mine)) = (
            self.head_commit(),
            Attrs::load(&self.root),
            self.registry(),
            self.local_locks(),
        ) else {
            return;
        };
        let Ok(files) = self.files_of(&h) else { return };
        for (rel, l) in files {
            let p = self.root.join(&rel);
            if l.kind != EntryKind::File
                || links::refuse_reserved(&p, &rel).is_err() // FR-44: never a file outside the project
                || !links::here(&p, &rel).is_some_and(|m| m.is_file())
            {
                continue;
            }
            if mine.iter().any(|m| m.path == rel) {
                clear_readonly(&p);
            } else if self.policy_of(&attrs, &reg, &rel) == Policy::Lock {
                if let Ok(md) = fs::metadata(&p) {
                    let mut perm = md.permissions();
                    perm.set_readonly(true);
                    let _ = fs::set_permissions(&p, perm);
                }
            }
        }
    }

    /// Changed `lock`-policy files without a lock held by this user (commit check, SPEC §9.3).
    pub(crate) fn unlocked_changes(&self, changed: &[String]) -> Result<Vec<String>> {
        if changed.is_empty() {
            return Ok(vec![]);
        }
        let (attrs, _) = Attrs::load(&self.root)?;
        let (reg, _) = self.registry()?;
        let mine = self.local_locks()?;
        Ok(changed
            .iter()
            .filter(|p| {
                !mine.iter().any(|m| &m.path == *p)
                    && self.policy_of(&attrs, &reg, p) == Policy::Lock
            })
            .cloned()
            .collect())
    }
}
