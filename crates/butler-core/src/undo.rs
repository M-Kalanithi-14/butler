//! Undo-style commands (SPEC-004 FR-3 to FR-6): revert, pick, stash and amend.
//! Revert and pick reuse the three-way merge of `merge.rs`; stashes live under `refs/stash/`, never pushed.
//! Each command takes the repository lock first and holds it to the end, so checks and writes are one step.
use super::merge::{Act, ConflictRec};
use super::*;
use butler_remote::{FolderRemote, Transport};

/// Local stashes; newest is index 0.
pub const STASH_REF: &str = "refs/stash";

#[derive(Debug, Serialize)]
pub struct StashInfo {
    pub index: usize,
    pub id: String,
    pub message: String,
    pub time: i64,
}

/// Test-only fault injection: fails at the named point when `BUTLER_FAULT_AT` names it.
#[cfg(feature = "test-hooks")]
pub(crate) fn fault(point: &str) -> Result<()> {
    if std::env::var("BUTLER_FAULT_AT").is_ok_and(|v| v.split(',').any(|p| p == point)) {
        return Err(Error::Internal(format!("injected fault at {point}")));
    }
    Ok(())
}
#[cfg(not(feature = "test-hooks"))]
pub(crate) fn fault(_: &str) -> Result<()> {
    Ok(())
}

fn short(id: &ObjectId) -> String {
    id.to_hex()[..12].to_string()
}

fn first_line(s: &str) -> &str {
    s.lines().next().unwrap_or("").trim()
}

fn merge_conflicts(merged: usize, conflicts: Vec<ConflictRec>) -> MergeResult {
    MergeResult {
        outcome: "conflicts",
        commit: None,
        files_merged: merged,
        conflicts: conflicts
            .into_iter()
            .map(|c| ConflictInfo {
                path: c.path,
                kind: c.kind,
                helpers: c.helpers,
                description: c.description,
            })
            .collect(),
        notes: vec![],
    }
}

impl Repo {
    /// A new version that undoes the changes of `rev` (on `paths` when given). FR-3.
    pub fn revert(
        &self,
        rev: &str,
        paths: &[String],
        message: Option<&str>,
        reason: Option<&str>,
    ) -> Result<MergeResult> {
        let c = self.resolve_commit(rev)?;
        let co = self.commit_obj(&c)?;
        let parent = *co.parents.first().ok_or_else(|| {
            Error::User(format!(
                "{rev} is the first version; it has nothing to undo against"
            ))
        })?;
        let msg = message.map_or_else(
            || format!("Revert \"{}\" ({})", first_line(&co.message), short(&c)),
            String::from,
        );
        // three-way: base = the version, theirs = its parent, so the difference is undone
        self.apply_change(
            parent,
            Some(c),
            &format!("revert {}", short(&c)),
            &msg,
            paths,
            reason,
        )
    }

    /// Apply the change of `rev` onto the current version as a new version. FR-5.
    pub fn cherry_pick(
        &self,
        rev: &str,
        paths: &[String],
        message: Option<&str>,
        reason: Option<&str>,
    ) -> Result<MergeResult> {
        let c = self.resolve_commit(rev)?;
        let co = self.commit_obj(&c)?;
        let msg = message.map_or_else(|| co.message.clone(), String::from);
        let parent = co.parents.first().copied();
        self.apply_change(
            c,
            parent,
            &format!("pick {}", short(&c)),
            &msg,
            paths,
            reason,
        )
    }

    /// Three-way apply of `theirs` over `base` onto HEAD; commits when clean, else leaves a merge state.
    fn apply_change(
        &self,
        theirs: ObjectId,
        base: Option<ObjectId>,
        label: &str,
        msg: &str,
        paths: &[String],
        reason: Option<&str>,
    ) -> Result<MergeResult> {
        let lock = self.lock_for_preflight()?;
        if self.merge_state()?.is_some() {
            return Err(Error::User("a merge is already in progress; finish it with `butler resolve` and `butler commit`, or run `butler merge --abort`".into()));
        }
        let ours = self
            .head_commit()?
            .ok_or_else(|| Error::User("no commits yet; there is nothing to change".into()))?;

        let mut known = self.files_of(&ours)?;
        known.extend(self.files_of(&theirs)?);
        if let Some(b) = base {
            known.extend(self.files_of(&b)?);
        }
        self.vet_work_paths(known.keys())?; // FR-44
        let sel = paths
            .iter()
            .map(|p| norm_restore_path(p, &known))
            .collect::<Result<Vec<_>>>()?;
        self.clean_locked(&lock);
        if !self.status(false)?.is_clean() {
            return Err(Error::User(
                "there are uncommitted changes; commit them or stash them first".into(),
            ));
        }
        if self.is_clinical()? {
            self.check_reason(reason)?;
        }
        for s in sel.iter().filter(|s| !s.is_empty()) {
            if !known
                .keys()
                .any(|k| k == s || k.starts_with(&format!("{s}/")))
            {
                return Err(Error::User(format!(
                    "'{s}' matches no file in these versions; check the path with `butler show`"
                )));
            }
        }
        // The commit rules are checked before any file is written, so a refusal leaves the folder as it was.
        let cands = self.change_candidates(ours, theirs, base, &sel)?;
        let mut notes = vec![];
        let bad = self.unlocked_changes(&cands)?;
        if !bad.is_empty() {
            let text = format!(
                "changed without a lock: {}. Run `butler lock <path>` before editing these files",
                bad.join(", ")
            );
            if self.config_get("commit.enforce_locks")?.as_deref() == Some("true") {
                return Err(Error::Policy(text));
            }
            notes.push(text);
        }
        // one transaction: a stop or failure at any step puts the folder, the merge state and the refs back
        let (kind, id) = label.split_once(' ').unwrap_or((label, ""));
        let id = id.chars().take(8).collect::<String>();
        let (reg, warnings) = self.registry()?;
        notes.extend(warnings);
        let (merged, conflicts, done) =
            self.transact(kind, &id, &format!("The {kind} of {id}"), |tx| {
                let (merged, conflicts) =
                    self.three_way(tx, &reg, ours, theirs, base, label, msg, true, &sel)?;
                if !conflicts.is_empty() {
                    return Ok((merged, conflicts, None));
                }
                if merged == 0 {
                    return Err(Error::User(format!(
                        "{label}: nothing to apply; the folder already has these changes"
                    )));
                }
                let r = self.commit_locked(
                    &lock,
                    msg,
                    false,
                    &[],
                    CommitOpts {
                        reason: reason.map(String::from),
                        ..Default::default()
                    },
                )?;
                self.clear_merge_state()?;
                Ok((merged, conflicts, Some(r)))
            })?;
        let Some(r) = done else {
            let mut m = merge_conflicts(merged, conflicts);
            notes.extend(self.take_skipped());
            m.notes = notes;
            return Ok(m);
        };
        notes.extend(r.warnings);
        notes.extend(self.take_skipped());
        Ok(MergeResult {
            outcome: "merged",
            commit: Some(r.id),
            files_merged: merged,
            conflicts: vec![],
            notes,
        })
    }

    /// Paths a revert or pick may write: theirs differs from base and from ours, within `sel`.
    fn change_candidates(
        &self,
        ours: ObjectId,
        theirs: ObjectId,
        base: Option<ObjectId>,
        sel: &[String],
    ) -> Result<Vec<String>> {
        let (fo, ft) = (self.files_of(&ours)?, self.files_of(&theirs)?);
        let fb = match base {
            Some(b) => self.files_of(&b)?,
            None => BTreeMap::new(),
        };
        let same = |a: Option<&Leaf>, b: Option<&Leaf>| {
            a.map(|l| (l.id, l.kind, l.exec)) == b.map(|l| (l.id, l.kind, l.exec))
        };
        let keys: std::collections::BTreeSet<&String> =
            fb.keys().chain(fo.keys()).chain(ft.keys()).collect();
        Ok(keys
            .into_iter()
            .filter(|p| {
                sel.is_empty()
                    || sel
                        .iter()
                        .any(|s| p.as_str() == s || p.starts_with(&format!("{s}/")))
            })
            .filter(|p| !same(fo.get(*p), ft.get(*p)) && !same(fb.get(*p), ft.get(*p)))
            .cloned()
            .collect())
    }

    /// Stashes, newest first, as (ref name, commit id).
    fn stash_refs(&self) -> Result<Vec<(String, ObjectId)>> {
        let mut v = vec![];
        for r in self.store.list_refs(STASH_REF)? {
            if let Some(id) = self.store.read_ref(&r)? {
                v.push((r, id));
            }
        }
        v.reverse();
        Ok(v)
    }

    /// Stash number `n`; with `id` (hex, 4 characters at least, fitting exactly one stash), it must still be that stash.
    /// A short or doubtful id changes nothing: `--id 2` is not "number 2".
    fn stash_at(&self, n: usize, id: Option<&str>) -> Result<(String, ObjectId)> {
        let all = self.stash_refs()?;
        if let Some(want) = id {
            let want = want.trim().to_ascii_lowercase();
            if want.len() < 4 || !want.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(Error::User(format!(
                    "'{want}' is not a stash id: give 4 or more characters of the id from `butler stash list`. \
                     To use a stash number, leave out --id, for example `butler stash drop 0`"
                )));
            }
            let mut hits = all
                .into_iter()
                .filter(|(_, o)| o.to_hex().starts_with(&want));
            return match (hits.next(), hits.next()) {
                (Some(h), None) => Ok(h),
                (None, _) => Err(Error::User(format!(
                    "no stash with id {want}; see `butler stash list`"
                ))),
                _ => Err(Error::User(format!(
                    "several stashes start with {want}; give more characters (see `butler stash list`) or use the number, for example `butler stash drop 0`"
                ))),
            };
        }
        all.into_iter()
            .nth(n)
            .ok_or_else(|| Error::User(format!("no stash {n}; see `butler stash list`")))
    }

    pub fn stash_list(&self) -> Result<Vec<StashInfo>> {
        self.stash_refs()?
            .into_iter()
            .enumerate()
            .map(|(index, (_, id))| {
                let c = self.commit_obj(&id)?;
                Ok(StashInfo {
                    index,
                    id: id.to_hex(),
                    message: c.message,
                    time: c.time,
                })
            })
            .collect()
    }

    /// Put the working changes aside and bring the folder back to HEAD. FR-4.
    pub fn stash_push(&self, message: Option<&str>) -> Result<StashInfo> {
        let lock = self.lock_for_preflight()?;
        if self.merge_state()?.is_some() {
            return Err(Error::User(
                "a merge is in progress; finish it or run `butler merge --abort` before stashing"
                    .into(),
            ));
        }
        let head = self
            .head_commit()?
            .ok_or_else(|| Error::User("no commits yet; commit once before stashing".into()))?;
        let at_head = self.files_of(&head)?;
        self.vet_work_paths(at_head.keys())?;
        self.clean_locked(&lock);
        if self.status(false)?.is_clean() {
            return Err(Error::User("no local changes to stash".into()));
        }
        let next = self
            .stash_refs()?
            .iter()
            .filter_map(|(r, _)| r.rsplit('/').next()?.parse::<u64>().ok())
            .max()
            .unwrap_or(0)
            + 1;
        let name = format!("{STASH_REF}/{next:08}");
        let branch = self.current_branch()?;
        let msg = message.map_or_else(|| format!("WIP on {branch}"), String::from);
        // one transaction: the stash and the reset of the folder stand or fall together
        let (id, message, time) = self.transact("stash", "", "The stash", |tx| {
            let made = self.commit_locked(
                &lock,
                &msg,
                false,
                &[],
                CommitOpts {
                    stash: Some(name),
                    ..Default::default()
                },
            )?;
            let id = ObjectId::from_hex(&made.id)
                .ok_or_else(|| Error::Internal("bad stash id".into()))?;
            // the folder goes back to HEAD: every file that differs is rewritten or removed
            let stashed = self.files_of(&id)?;
            let mut idx = Index::load(&self.store);
            let all: std::collections::BTreeSet<&String> =
                stashed.keys().chain(at_head.keys()).collect();
            let mut acts = vec![];
            for k in all {
                let (a, b) = (stashed.get(k), at_head.get(k));
                if a.map(|l| (l.id, l.kind, l.exec)) == b.map(|l| (l.id, l.kind, l.exec)) {
                    continue;
                }
                acts.push(match b {
                    Some(l) => Act::Leaf(k.clone(), *l),
                    None => Act::Remove(k.clone()),
                });
                idx.entries.remove(k);
            }
            self.check_root_case(at_head.keys())?;
            // the transaction puts the stash and the folder back, so nothing is left changed
            fault("stash_push_reset")
                .map_err(|e| Error::Internal(format!("{e}. Nothing was changed")))?;
            tx.apply(&acts)?;
            idx.save(&self.store);
            let c = self.commit_obj(&id)?;
            Ok((id, c.message, c.time))
        })?;
        self.enforce_readonly();
        self.audit_done(
            "stash push",
            json!({"stash": id.to_hex(), "message": message}),
        )?;
        drop(lock);
        Ok(StashInfo {
            index: 0,
            id: id.to_hex(),
            message,
            time,
        })
    }

    /// Bring stash `n` back onto the working folder; the stash is dropped when that is clean. FR-4.
    /// With conflicts, the merge state stays: resolve, `butler commit`, then `butler stash drop`.
    pub fn stash_pop(&self, n: usize, id: Option<&str>) -> Result<MergeResult> {
        let lock = self.lock_for_preflight()?;
        if self.merge_state()?.is_some() {
            return Err(Error::User(
                "a merge is in progress; finish it or run `butler merge --abort` first".into(),
            ));
        }
        let (name, id) = self.stash_at(n, id)?;
        let co = self.commit_obj(&id)?;
        let ours = self.head_commit()?.ok_or_else(|| {
            Error::User("no commits yet; commit once before popping a stash".into())
        })?;
        let base = co.parents.first().copied();
        self.vet_work_paths(self.files_of(&id)?.keys())?;
        self.vet_work_paths(self.files_of(&ours)?.keys())?;
        self.clean_locked(&lock);
        if !self.status(false)?.is_clean() {
            return Err(Error::User(
                "there are uncommitted changes; commit or stash them before popping a stash".into(),
            ));
        }
        let (reg, mut notes) = self.registry()?;
        let (merged, conflicts) = self.transact("stash_pop", "", "The stash pop", |tx| {
            let (merged, conflicts) =
                self.three_way(tx, &reg, ours, id, base, "stash", &co.message, true, &[])?;
            if conflicts.is_empty() {
                fault("stash_pop_after_write")?;
                self.clear_merge_state()?;
                self.store
                    .delete_ref(&name, id, &self.config.user.name, "stash pop")?;
            }
            Ok((merged, conflicts))
        })?;
        notes.extend(self.take_skipped());
        if !conflicts.is_empty() {
            let mut m = merge_conflicts(merged, conflicts);
            m.notes = notes;
            return Ok(m);
        }
        self.audit_done("stash pop", json!({"stash": id.to_hex()}))?;
        drop(lock);
        Ok(MergeResult {
            outcome: "applied",
            commit: None,
            files_merged: merged,
            conflicts: vec![],
            notes,
        })
    }

    /// Delete stash `n` without applying it. Returns its commit id. Written to the audit log in the
    /// clinical profile; stash content is never a record, so the drop stays allowed there.
    pub fn stash_drop(&self, n: usize, id: Option<&str>) -> Result<String> {
        let lock = self.lock_clean()?;
        let (name, id) = self.stash_at(n, id)?;
        // the audit entry comes first: if it cannot be written, the stash stays
        let text = format!("stash dropped {}", id.to_hex());
        self.audit("stash drop", json!({"stash": id.to_hex(), "text": text}))?;
        self.store
            .delete_ref(&name, id, &self.config.user.name, "stash drop")?;
        drop(lock);
        Ok(id.to_hex())
    }

    /// Replace the latest version with the working folder and, optionally, a new message. FR-6.
    /// Refused in the clinical profile: its audit log is a hash chain over the old commit.
    /// `expect` is the version the caller was shown (an id or its first characters); it is checked under the lock,
    /// so a version saved meanwhile is never replaced by mistake.
    pub fn amend(&self, message: Option<&str>, expect: Option<&str>) -> Result<CommitResult> {
        if let Some(m) = message {
            crate::need_message(m)?;
        }
        self.forbid_in_clinical("commit --amend")?;
        let lock = self.lock_clean()?;
        if self.merge_state()?.is_some() {
            return Err(Error::User(
                "a merge is in progress; finish it or run `butler merge --abort` first".into(),
            ));
        }
        let head = self
            .head_commit()?
            .ok_or_else(|| Error::User("no commits yet; there is nothing to amend".into()))?;
        if expect.is_some_and(|w| w.is_empty() || !head.to_hex().starts_with(w)) {
            return Err(Error::User(
                "that version is no longer the latest one; reload the list and try again".into(),
            ));
        }
        let c = self.commit_obj(&head)?;
        if c.prov.is_some() {
            return Err(Error::Policy(
                "the latest version is a run record (butler run); it cannot be amended".into(),
            ));
        }
        self.amend_refusal(&head)?;
        let msg = message.map_or_else(|| c.message.clone(), String::from);
        let taken = self.amend_takes_in()?;
        let mut res = self.commit_locked(
            &lock,
            &msg,
            true,
            &[],
            CommitOpts {
                amend: Some(head),
                theirs: c.parents.get(1).copied(),
                ..Default::default()
            },
        )?;
        res.amended_files = taken;
        Ok(res)
    }

    /// The changed files of the folder that an amend would put into the latest version (all of them, sorted).
    /// Alfred shows them before the step; `amend` returns them.
    pub fn amend_takes_in(&self) -> Result<Vec<String>> {
        let st = self.status(false)?;
        let mut v: Vec<String> = st
            .added
            .into_iter()
            .chain(st.modified)
            .chain(st.deleted)
            .chain(st.renamed.into_iter().map(|r| r.to))
            .collect();
        v.sort();
        Ok(v)
    }

    /// Why the latest version must not be replaced, if it has been shared or vouched for.
    fn amend_refusal(&self, head: &ObjectId) -> Result<()> {
        let c = self.commit_obj(head)?;
        let why = if c.sig.is_some() {
            "it is signed"
        } else if self.tagged_or_milestoned(head)? {
            "it has a tag or milestone"
        } else if !self.reviews_of(Some(head))?.is_empty() {
            "it has been reviewed"
        } else if self.pushed(head)? {
            "it has been pushed"
        } else {
            return Ok(());
        };
        Err(Error::Policy(format!(
            "the latest version cannot be amended: {why}. Make a new version with `butler commit` instead"
        )))
    }

    fn tagged_or_milestoned(&self, head: &ObjectId) -> Result<bool> {
        for dir in ["refs/tags", "refs/milestones"] {
            for r in self.store.list_refs(dir)? {
                if let Some(id) = self.store.read_ref(&r)? {
                    if self.peel(id)? == *head {
                        return Ok(true);
                    }
                }
            }
        }
        Ok(false)
    }

    /// True when `head` is in the history of a pulled ref or of a ref in a remote folder. Refuses
    /// (rather than guessing) when a configured remote cannot be read or its versions are unknown.
    fn pushed(&self, head: &ObjectId) -> Result<bool> {
        let unknown = |what: &str| {
            Error::Policy(format!(
                "cannot check that this version was not pushed: {what}. Reconnect the remote (or run `butler pull`), or undo this version with `butler revert` instead of amending it"
            ))
        };
        let mut tips = vec![];
        for r in self.store.list_refs("refs/remotes")? {
            match self.store.read_ref(&r) {
                Ok(Some(id)) => tips.push(id),
                Ok(None) => {}
                Err(e) => return Err(unknown(&format!("{r} cannot be read ({e})"))),
            }
        }
        for (name, folder) in self.remotes()? {
            let root = PathBuf::from(&folder);
            if !root.is_dir() {
                return Err(unknown(&format!("remote '{name}' is not at {folder}")));
            }
            let (refs, _) = FolderRemote { root }
                .read_refs()
                .map_err(|e| unknown(&format!("remote '{name}' cannot be read ({e})")))?;
            tips.extend(refs.iter().map(|r| r.id));
        }
        for t in tips {
            let c = match self.peel(t) {
                Ok(c) => c,
                Err(_) => {
                    return Err(unknown(
                        "a remote has versions this repository does not have",
                    ))
                }
            };
            if self.is_ancestor(head, &c)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
