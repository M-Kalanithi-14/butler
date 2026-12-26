//! Changes of the project folder that can be undone exactly, by one mechanism for every command: `transact`.
//!
//! A transaction starts by keeping the small things a command may change (HEAD, every ref, the merge
//! state, the index) in `.butler/tmp/keep-<pid>-<n>/meta`, then writes the journal `apply.journal`. `Tx::apply`
//! adds the list of file operations (path, kind and hash) and keeps each original as a hard link
//! (or a rename) in the same keep folder. The journal stays until the command is complete. After a stop,
//! `butler recover` puts files, HEAD, refs, merge state and index back as they were (or, when the command had
//! finished, only cleans up). The journal ends with an `end` line and holds the number of operations, so a
//! cut journal is known as damaged.
//!
//! The durable steps of each command, in order. The command counts as complete after its last step: then
//! `apply.complete` is written and the journal removed (a stop between the two only needs a clean-up).
//!
//! | command                         | steps inside the transaction                                          |
//! |---------------------------------|-----------------------------------------------------------------------|
//! | switch                          | files, HEAD, index                                                    |
//! | merge, fast-forward             | files, index, branch ref                                              |
//! | merge, real                     | files, MERGE_STATE, index; if no conflicts: commit (objects, branch   |
//! |                                 | ref, index), remove MERGE_STATE                                       |
//! | pull                            | one merge per tip of another device (each its own transaction)        |
//! | revert, pick                    | as merge, real                                                        |
//! | stash pop                       | as merge, real; then the stash ref is deleted                         |
//! | stash push                      | stash commit (objects, stash ref), files, index                       |
//! | commit, with a merge in progress| commit (objects, branch ref, index), remove MERGE_STATE               |
//! | merge --abort                   | files, index, remove MERGE_STATE                                      |
//!
//! Not journaled, by design: `restore` and `autosaves restore` write each file by temp file and rename (every
//! file is the old or the new version, never half), keep no state, and can simply be run again; an autosave
//! restore first saves the present state as an autosave. `commit --amend` changes no file of the folder.
use super::merge::Act;
use super::*;

/// The last line of a journal.
const END: &str = "{\"end\":true}";

#[derive(Serialize, Deserialize)]
struct Head {
    what: String,
    /// The kind of change (`switch`, `merge`, ...) and its subject, for programs; empty in old journals.
    #[serde(default)]
    kind: String,
    #[serde(default)]
    name: String,
    keep: String,
    /// Tells this journal from an older one (see `apply.progress`).
    id: String,
    /// How many operation lines follow.
    ops: usize,
}

/// One operation. `op`: replaced | removed | new | moved (an old name aside because of a case clash) | dircase
/// (a folder that gets the case of the version) | mkdir (a folder that did not exist).
#[derive(Serialize, Deserialize)]
struct Op {
    op: String,
    path: String,
    /// Name of the kept original in the keep folder.
    i: usize,
    #[serde(default)]
    hash: Option<String>,
    /// A new file that took the place of a moved one (same name but for case): only Butler's if that
    /// original is in the keep folder, as on a case-folding disk the name may still be the original.
    #[serde(default)]
    after: Option<usize>,
    /// `dircase`: the name the folder had before (its new name is `path`).
    #[serde(default)]
    old: Option<String>,
    /// What the original was: empty for a file, `link`, or `dirlink` (a link to a folder; its own kind on
    /// Windows). A kept link is a file holding its target text.
    #[serde(default)]
    orig: String,
}

/// What `recover_unfinished` did.
#[derive(Debug, Default, Serialize)]
pub struct RecoverResult {
    pub what: String,
    /// The command had finished; only its record was left over and has been cleaned up.
    pub finished: bool,
    pub put_back: Vec<String>,
    pub removed: Vec<String>,
    /// Branch, history, merge and file-cache state that was put back.
    pub state_back: Vec<String>,
    /// Files whose stopped step had not run and which you deleted since; they stay deleted.
    pub already_gone: Vec<String>,
    /// Files the user edited after the stop: their version is kept under these names.
    pub your_copies: Vec<String>,
    /// Files whose original could not be found in the keep folder; nothing was changed for them.
    pub incomplete: Vec<String>,
    /// Journal entries with an unsafe path; skipped.
    pub refused: Vec<String>,
    /// Entries for `.git`, `.hg` or `.svn` that were left alone (an old record); they are never touched.
    #[serde(skip_serializing_if = "is_zero")]
    pub left_alone: usize,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// A change of the folder that is waiting (see `Repo::unfinished`). `kind`: switch | merge | merge_abort |
/// merge_commit | pick | revert | stash | stash_pop, or `other` when the record does not say.
#[derive(Debug, Clone, Serialize)]
pub struct Unfinished {
    pub kind: String,
    /// The branch or short version id the change was about; empty when unknown.
    pub name: String,
    pub state: StopState,
}

/// What `discard_unfinished` did.
#[derive(Debug, Serialize)]
pub struct Discarded {
    pub moved_to: String,
    pub kept_folders: usize,
    /// What `status` would say about the folder after the discard when it cannot work yet (two spellings of
    /// a name, or a check that failed); None when it can. Butler never changes those names.
    pub note: Option<String>,
}

/// The one form `apply_acts` writes: `keep-<digits>-<digits>`; no separators, no dots.
fn valid_keep(k: &str) -> bool {
    k.strip_prefix("keep-").is_some_and(|r| {
        r.split_once('-').is_some_and(|(a, b)| {
            [a, b]
                .iter()
                .all(|x| !x.is_empty() && x.bytes().all(|c| c.is_ascii_digit()))
        })
    })
}

/// "name.ext" to "name (your copy).ext".
fn copy_name(name: &str, n: usize) -> String {
    let tag = if n == 0 {
        " (your copy)".to_string()
    } else {
        format!(" (your copy {n})")
    };
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!("{stem}{tag}.{ext}"),
        _ => format!("{name}{tag}"),
    }
}

/// Words that mean another program holds a file (Windows sharing errors and their kin).
fn looks_like_sharing(e: &str) -> bool {
    [
        "os error 5)",
        "os error 32)",
        "os error 33)",
        "Access is denied",
        "used by another process",
    ]
    .iter()
    .any(|w| e.contains(w))
}

fn busy(e: &std::io::Error) -> bool {
    matches!(e.raw_os_error(), Some(5 | 32 | 33))
        || e.kind() == std::io::ErrorKind::PermissionDenied
}

fn damaged(why: &str) -> Error {
    Error::Stopped {
        state: StopState::Damaged,
        text: format!(
            "The record of the stopped change is damaged ({why}), so Butler cannot put the folder back by itself. Your saved versions are safe and no project file was touched. To go on without undoing it, run `butler recover --discard`: it moves the kept originals and the record into a new folder next to your project (nothing is deleted) and lets Butler work again."
        ),
    }
}

fn locked(text: String) -> Error {
    Error::Stopped {
        state: StopState::Locked,
        text,
    }
}

fn read_text(p: &Path) -> Option<String> {
    fs::read_to_string(p).ok()
}

/// Put `from` at `to` as a hard link, or a copy. False when there is no `from`.
fn link_or_copy(from: &Path, to: &Path) -> Result<bool> {
    if !fs::symlink_metadata(from).is_ok_and(|m| m.is_file()) {
        return Ok(false);
    }
    if fs::hard_link(from, to).is_err() {
        fs::copy(from, to).map_err(|e| Error::io(from, e))?;
    }
    Ok(true)
}

/// What is at `p` for the journal: the content hash of a file, or `l:` and the hash of the target text of
/// a link. None for anything else. Never reads through a link.
fn state_of(p: &Path) -> Option<String> {
    let md = fs::symlink_metadata(p).ok()?;
    let h = Repo::content_hash_of_file(p).map(|h| h.to_hex());
    if md.file_type().is_symlink() {
        h.map(|h| format!("l:{h}"))
    } else if md.is_file() {
        h
    } else {
        None
    }
}

fn orig_of(p: &Path) -> String {
    if links::is_dir_link(p) {
        "dirlink".into()
    } else if links::is_link(p) {
        "link".into()
    } else {
        String::new()
    }
}

/// Write a file and flush it to the disk.
fn write_synced(p: &Path, bytes: &[u8]) -> Result<()> {
    let mut f = File::create(p).map_err(|e| Error::io(p, e))?;
    f.write_all(bytes).map_err(|e| Error::io(p, e))?;
    f.sync_all().map_err(|e| Error::io(p, e))
}

fn ref_label(name: &str) -> String {
    name.strip_prefix("refs/branches/")
        .map_or_else(|| format!("ref {name}"), |b| format!("branch '{b}'"))
}

/// An open transaction: the journal exists, and the repository lock is held by the caller.
pub(crate) struct Tx<'a> {
    repo: &'a Repo,
    id: String,
    what: String,
    kind: String,
    name: String,
    kname: String,
    keep: PathBuf,
}

impl Repo {
    fn journal_path(&self) -> PathBuf {
        self.store.root.join("tmp").join("apply.journal")
    }

    fn complete_path(&self) -> PathBuf {
        self.store.root.join("tmp").join("apply.complete")
    }

    fn progress_path(&self) -> PathBuf {
        self.store.root.join("tmp").join("apply.progress")
    }

    /// False only when the journal certainly is not there. Any other error (a scanner holding it, no
    /// access) counts as present: the kept originals must never be deleted on a doubt.
    fn journal_present(&self) -> bool {
        !matches!(
            fs::symlink_metadata(self.journal_path()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound
        )
    }

    fn read_journal(&self) -> Result<(Head, Vec<Op>)> {
        let p = self.journal_path();
        let bytes = fs::read(&p).map_err(|e| {
            if busy(&e) {
                locked("The record of the stopped change is in use by another program right now (a virus scanner or a backup tool, for example). Wait a moment, then try again.".into())
            } else {
                locked(format!(
                    "The record of the stopped change cannot be read ({e}). Wait a moment and try again; if it stays so, run `butler recover --discard`."
                ))
            }
        })?;
        let text = String::from_utf8(bytes).map_err(|_| damaged("it is not text"))?;
        if text.trim().is_empty() {
            return Err(damaged("it is empty"));
        }
        let mut lines = text.lines().filter(|l| !l.trim().is_empty());
        let head: Head = lines
            .next()
            .and_then(|l| serde_json::from_str(l).ok())
            .filter(|h: &Head| valid_keep(&h.keep))
            .ok_or_else(|| damaged("its first line cannot be read"))?;
        let rest: Vec<&str> = lines.collect();
        let (last, body) = rest
            .split_last()
            .ok_or_else(|| damaged("it was cut short"))?;
        if last.trim() != END || body.len() != head.ops {
            return Err(damaged("it was cut short"));
        }
        let ops = body
            .iter()
            .map(|l| serde_json::from_str::<Op>(l))
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|_| damaged("a line of it cannot be read"))?;
        Ok((head, ops))
    }

    /// What waits, from the journal, and its text ("The switch to 'b' was stopped part-way. ..."); None when
    /// there is no journal. A record that cannot be read is `Damaged` or `Locked`.
    fn waiting(&self) -> Option<(Unfinished, String)> {
        if !self.journal_present() {
            return None;
        }
        let (kind, name, what, state) = match self.read_journal() {
            Ok((h, _)) => {
                let st = if self.complete_path().exists() {
                    StopState::Finished
                } else {
                    StopState::Stopped
                };
                (h.kind, h.name, h.what, st)
            }
            Err(Error::Stopped { state, .. }) => (
                String::new(),
                String::new(),
                "A change of the folder".to_string(),
                state,
            ),
            Err(_) => (
                String::new(),
                String::new(),
                "A change of the folder".to_string(),
                StopState::Locked,
            ),
        };
        let text = if state == StopState::Finished {
            format!("{what} had finished, but its record is still there. Run `butler recover` to clean it up.")
        } else {
            format!("{what} was stopped part-way. Run `butler recover` to put the folder back.")
        };
        let kind = if kind.is_empty() {
            "other".into()
        } else {
            kind
        };
        Some((Unfinished { kind, name, state }, text))
    }

    /// The refusal for a command while a change waits.
    fn stopped_error(&self) -> Option<Error> {
        self.waiting().map(|(u, text)| Error::Stopped {
            state: u.state,
            text,
        })
    }

    /// For programs: the change that waits for `recover`, or None when nothing waits or a live command is
    /// still working (a live process holds the lock).
    pub fn unfinished(&self) -> Option<Unfinished> {
        let (u, _) = self.waiting()?;
        (!self.store.lock_is_held()).then_some(u)
    }

    /// The note of `unfinished_note` as an error, for a command that cannot go on because the folder is not as
    /// a finished command leaves it (two spellings of a name, for one): the way out comes first.
    pub(crate) fn stopped_note_error(&self) -> Option<Error> {
        let (u, t) = self.waiting()?;
        Some(Error::Stopped {
            state: u.state,
            text: if self.store.lock_is_held() {
                "Another Butler command is working on this folder.".to_string()
            } else {
                t
            },
        })
    }

    /// For `status`: the recovery text, or that another command is working (never the recovery text while a
    /// live process holds the lock; a dead process's lock is gone, so it cannot hide the real warning).
    pub fn unfinished_note(&self) -> Option<String> {
        let (_, t) = self.waiting()?;
        Some(if self.store.lock_is_held() {
            "Another Butler command is working on this folder.".to_string()
        } else {
            t
        })
    }

    /// Lock and refuse a stopped change without cleaning up until stored paths have been checked.
    pub(crate) fn lock_for_preflight(&self) -> Result<RepoLock> {
        let lock = self.store.lock()?;
        if let Some(e) = self.stopped_error() {
            return Err(e);
        }
        Ok(lock)
    }

    /// Drop leftovers only after preflight, still holding the same repository lock.
    pub(crate) fn clean_locked(&self, _lock: &RepoLock) {
        self.clear_skipped();
        for f in ["apply.complete", "apply.progress", "apply.journal.new"] {
            let _ = fs::remove_file(self.store.root.join("tmp").join(f));
        }
        for e in fs::read_dir(self.store.root.join("tmp"))
            .into_iter()
            .flatten()
            .flatten()
        {
            if valid_keep(&e.file_name().to_string_lossy())
                && fs::symlink_metadata(e.path()).is_ok_and(|m| m.is_dir())
            {
                let _ = fs::remove_dir_all(e.path());
            }
        }
    }

    /// Commands with no separate preflight can clean up as soon as they hold the lock.
    pub(crate) fn lock_clean(&self) -> Result<RepoLock> {
        let lock = self.lock_for_preflight()?;
        self.clean_locked(&lock);
        Ok(lock)
    }

    /// For commands that look at the folder before they lock: refuse when a stopped change waits and no live
    /// command is working.
    pub(crate) fn refuse_stopped(&self) -> Result<()> {
        match self.stopped_error() {
            Some(e) if !self.store.lock_is_held() => Err(e),
            _ => Ok(()),
        }
    }

    /// Forget a stopped change (done or undone) and drop its kept copies. Only called by a finished
    /// transaction and a finished recover.
    fn clear_journal(&self) {
        let keep = self.read_journal().ok().map(|(h, _)| h.keep);
        let jp = self.journal_path();
        locks::clear_readonly(&jp);
        // the journal goes first: a stop in between leaves a keep folder nobody needs, which the next
        // command that takes the lock removes; the other order would leave a journal without originals
        if fs::remove_file(&jp).is_err() && self.journal_present() {
            return; // cannot be removed now: keep everything
        }
        butler_store::tick();
        let _ = fs::remove_file(self.progress_path());
        let _ = fs::remove_file(self.complete_path());
        if let Some(k) = keep {
            let p = self.store.root.join("tmp").join(k);
            if fs::symlink_metadata(&p).is_ok_and(|m| m.is_dir()) {
                let _ = fs::remove_dir_all(p);
            }
        }
    }

    fn write_journal(&self, head: &Head, ops: &[Op]) -> Result<()> {
        let mut text = serde_json::to_string(head).map_err(|e| Error::Internal(e.to_string()))?;
        for o in ops {
            text.push('\n');
            text.push_str(&serde_json::to_string(o).map_err(|e| Error::Internal(e.to_string()))?);
        }
        text.push('\n');
        text.push_str(END);
        text.push('\n');
        let jt = self.store.root.join("tmp").join("apply.journal.new");
        write_synced(&jt, text.as_bytes())?;
        fs::rename(&jt, self.journal_path()).map_err(|e| Error::io(&jt, e))?;
        butler_store::tick();
        Ok(())
    }

    /// Keep what a command may change besides the files: HEAD, all refs, merge state, index.
    fn snapshot_meta(&self, dir: &Path) -> Result<()> {
        fs::create_dir_all(dir).map_err(|e| Error::io(dir, e))?;
        let root = &self.store.root;
        if let Ok(b) = fs::read(root.join("HEAD")) {
            write_synced(&dir.join("HEAD"), &b)?;
        }
        let mut refs: BTreeMap<String, String> = BTreeMap::new();
        for name in self.store.list_refs("refs")? {
            if let Ok(Some(id)) = self.store.read_ref(&name) {
                refs.insert(name, id.to_hex());
            }
        }
        write_synced(
            &dir.join("refs.json"),
            &serde_json::to_vec(&refs).map_err(|e| Error::Internal(e.to_string()))?,
        )?;
        // both are only ever replaced by rename, so a hard link keeps the old content
        for f in ["MERGE_STATE.json", "index.bin", "skipped-links"] {
            link_or_copy(&root.join(f), &dir.join(f))?;
        }
        Ok(())
    }

    /// Put back what `snapshot_meta` kept. Every step is safe to repeat.
    fn restore_meta(&self, dir: &Path, out: &mut RecoverResult) {
        let (root, tmp) = (&self.store.root, self.store.root.join("tmp"));
        let who = self.config.user.name.clone();
        let put = |label: &str, rel: &str, out: &mut RecoverResult| match fs::read(dir.join(rel)) {
            Ok(want) => {
                if fs::read(root.join(rel)).ok().as_deref() != Some(&want[..]) {
                    match atomic_write(&tmp, &root.join(rel), &want) {
                        // the file cache is a detail the user need not hear about
                        Ok(()) => {
                            if label != "the file cache" {
                                out.state_back.push(label.into());
                            }
                        }
                        Err(_) => out.incomplete.push(format!("({label})")),
                    }
                }
            }
            Err(_) => {
                // it was not there before: whatever is there now goes
                if root.join(rel).is_file()
                    && fs::remove_file(root.join(rel)).is_ok()
                    && label != "the file cache"
                {
                    out.state_back.push(format!("{label} removed"));
                }
            }
        };
        if dir.join("HEAD").is_file() {
            put("the current branch", "HEAD", out);
        }
        hook("recover_meta_head");
        butler_store::tick();
        let want: Option<BTreeMap<String, String>> = fs::read(dir.join("refs.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok());
        match want {
            None => out
                .incomplete
                .push("(the saved branches and versions)".into()),
            Some(want) => {
                let now = self.store.list_refs("refs").unwrap_or_else(|_| {
                    out.incomplete
                        .push("(the saved branches and versions)".into());
                    vec![]
                });
                for name in now {
                    if want.contains_key(&name) {
                        continue;
                    }
                    if let Ok(Some(cur)) = self.store.read_ref(&name) {
                        match self.store.delete_ref(&name, cur, &who, "recover") {
                            Ok(()) => out.state_back.push(format!("{} removed", ref_label(&name))),
                            Err(_) => out.incomplete.push(format!("({})", ref_label(&name))),
                        }
                    }
                }
                for (name, hex) in &want {
                    let Some(id) = ObjectId::from_hex(hex) else {
                        continue;
                    };
                    match self.store.read_ref(name) {
                        Ok(Some(c)) if c == id => {}
                        Ok(cur) => match self.store.update_ref(name, cur, id, &who, "recover") {
                            Ok(()) => out.state_back.push(ref_label(name)),
                            Err(_) => out.incomplete.push(format!("({})", ref_label(name))),
                        },
                        Err(_) => out.incomplete.push(format!("({})", ref_label(name))),
                    }
                }
            }
        }
        hook("recover_meta_refs");
        butler_store::tick();
        put("the unfinished merge", "MERGE_STATE.json", out);
        hook("recover_meta_merge");
        butler_store::tick();
        put("the file cache", "index.bin", out);
        put("the file cache", "skipped-links", out); // a detail, like the cache
    }

    /// Start a change that is undone as a whole when it fails or is stopped. The caller holds the lock
    /// (`lock_clean`). `f` does every durable step (`Tx::apply` for the files); see the table at the top.
    pub(crate) fn transact<T>(
        &self,
        kind: &str,
        name: &str,
        what: &str,
        f: impl FnOnce(&Tx) -> Result<T>,
    ) -> Result<T> {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        if let Some(e) = self.stopped_error() {
            return Err(e); // a second change never overwrites the journal
        }
        let tdir = self.store.root.join("tmp");
        fs::create_dir_all(&tdir).map_err(|e| Error::io(&tdir, e))?;
        let _ = fs::remove_file(self.complete_path());
        let kname = format!(
            "keep-{}-{}",
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        );
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let tx = Tx {
            repo: self,
            id: format!("{nanos:x}-{}", std::process::id()),
            what: what.to_string(),
            kind: kind.to_string(),
            name: name.to_string(),
            keep: tdir.join(&kname),
            kname,
        };
        let begun = self
            .snapshot_meta(&tx.keep.join("meta"))
            .and_then(|()| self.write_journal(&tx.head(0), &[]));
        if let Err(e) = begun {
            let _ = fs::remove_dir_all(&tx.keep);
            return Err(e);
        }
        hook("tx_begun");
        let done = f(&tx).and_then(|v| {
            write_synced(&self.complete_path(), b"complete\n")?;
            hook("tx_marked");
            butler_store::tick();
            Ok(v)
        });
        match done {
            Ok(v) => {
                self.clear_journal();
                Ok(v)
            }
            Err(e) => Err(self.abandon(e)),
        }
    }

    /// A step of a transaction failed: put everything back and return `e` (or, when that fails too, say so).
    fn abandon(&self, e: Error) -> Error {
        let _ = fs::remove_file(self.complete_path());
        let msg = e.to_string();
        let msg = msg.trim_end_matches(". Nothing was changed");
        match self.undo_locked(true) {
            Ok(out) if out.incomplete.is_empty() && out.refused.is_empty() => e,
            Ok(out) => Error::Integrity(format!(
                "{msg}. These files could not be put back: {}. Your saved versions are safe: run `butler recover` to put the folder back exactly as it was",
                out.incomplete.join(", ")
            )),
            Err(x) => Error::Integrity(format!(
                "{msg}. Putting everything back also failed ({x}). Your saved versions are safe: run `butler recover`"
            )),
        }
    }

    /// Put the folder back after a stopped change: exactly the listed files and the kept state, nothing
    /// else. Safe to run twice, or again after a stop in the middle. None when nothing is waiting.
    pub fn recover_unfinished(&self) -> Result<Option<RecoverResult>> {
        let _lock = self.store.lock()?;
        if !self.journal_present() {
            return Ok(None);
        }
        self.undo_locked(false).map(Some)
    }

    /// Move the kept originals and the journal to a visible folder next to the project, and forget the stopped
    /// change. No project file is touched and nothing is deleted. None when nothing is waiting.
    pub fn discard_unfinished(&self) -> Result<Option<Discarded>> {
        let _lock = self.store.lock()?;
        if !self.journal_present() {
            return Ok(None);
        }
        let stamp: String = jiff::Timestamp::now()
            .to_string()
            .chars()
            .take(19)
            .map(|c| {
                if c == ':' {
                    '-'
                } else if c == 'T' {
                    ' '
                } else {
                    c
                }
            })
            .collect();
        let name = self.root.file_name().map_or_else(
            || "project".to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        let mut spots: Vec<PathBuf> = vec![];
        if let Some(p) = crate::autosave::resolved(&self.root).parent() {
            let p = PathBuf::from(crate::autosave::plain(p));
            spots.push(p.join(format!("{name} - kept originals {stamp}")));
        }
        spots.push(self.store.root.join(format!("kept-originals {stamp}")));
        let dest = spots
            .into_iter()
            .find(|d| fs::create_dir(d).is_ok())
            .ok_or_else(|| {
                Error::User("Butler could not make a folder for the kept originals, so nothing was changed. Check that the folder next to your project can be written to.".into())
            })?;
        let tmp = self.store.root.join("tmp");
        // the record must be movable before anything is moved: a program holding it is "try again"
        if let Err(x) = File::open(self.journal_path()) {
            let _ = fs::remove_dir(&dest);
            return Err(if busy(&x) {
                locked("The record of the stopped change is in use by another program right now (a virus scanner or a backup tool, for example). Wait a moment, then try again.".into())
            } else {
                Error::io(self.journal_path(), x)
            });
        }
        let mut n = 0;
        for e in fs::read_dir(&tmp).into_iter().flatten().flatten() {
            let f = e.file_name().to_string_lossy().into_owned();
            if valid_keep(&f) && fs::symlink_metadata(e.path()).is_ok_and(|m| m.is_dir()) {
                fs::rename(e.path(), dest.join(&f)).map_err(|x| Error::io(e.path(), x))?;
                n += 1;
                butler_store::tick();
            }
        }
        let _ = fs::remove_file(self.progress_path());
        let _ = fs::remove_file(self.complete_path());
        let jp = self.journal_path();
        locks::clear_readonly(&jp);
        fs::rename(&jp, dest.join("apply.journal")).map_err(|x| {
            if busy(&x) {
                locked("The record of the stopped change is in use by another program right now. Wait a moment, then try again.".into())
            } else {
                Error::io(&jp, x)
            }
        })?;
        butler_store::tick();
        // the same check `status` makes (same ignore rules, same walk), so the note is true
        let checked = (|| {
            let head_files = match self.head_commit()? {
                Some(h) => self.files_of(&h)?,
                None => Default::default(),
            };
            let ignore = butler_policy::Ignore::load(&self.root)?;
            crate::walk::walk(&self.root, &ignore, &head_files).map(|_| ())
        })();
        let note = match checked {
            Ok(()) => None,
            Err(e) if e.to_string().contains("two names differ only by case") => Some(format!(
                "Butler does not work in this folder yet. {e}. There may be more such names. Butler cannot know which one is right, so it changed nothing. Compare the two, keep the right one, rename or move the other out of the folder, then run `butler status`."
            )),
            Err(_) => Some(
                "Run `butler status` to see whether Butler works in this folder; it could not check that now."
                    .to_string(),
            ),
        };
        Ok(Some(Discarded {
            moved_to: dest.display().to_string(),
            kept_folders: n,
            note,
        }))
    }

    /// The journal is read and everything in it undone (or, when the command had finished, cleaned up).
    /// `in_process`: called by the failing command itself, not by `butler recover`.
    fn undo_locked(&self, in_process: bool) -> Result<RecoverResult> {
        let (head, ops) = self.read_journal()?;
        let keepdir = self.store.root.join("tmp").join(&head.keep);
        let mut out = RecoverResult {
            what: head.what.clone(),
            ..Default::default()
        };
        if self.complete_path().exists() {
            out.finished = true;
            self.clear_journal();
            return Ok(out);
        }
        if in_process && undo::fault("tree_rollback").is_err() {
            out.incomplete = ops.iter().map(|o| o.path.clone()).collect();
            out.incomplete.push("(the saved state)".into());
            return Ok(out);
        }
        // entries already done by an earlier, stopped run are never done again (a file restored by it
        // could look like something Butler wrote); the first line says which journal the list belongs to
        let progress = read_text(&self.progress_path()).unwrap_or_default();
        let mut pl = progress.lines();
        let fresh = pl.next() != Some(head.id.as_str());
        let done: HashSet<usize> = if fresh {
            HashSet::new()
        } else {
            pl.filter_map(|l| l.trim().parse().ok()).collect()
        };
        if fresh {
            fs::write(self.progress_path(), format!("{}\n", head.id))
                .map_err(|e| Error::io(self.progress_path(), e))?;
        }
        let mut log = fs::OpenOptions::new()
            .append(true)
            .open(self.progress_path())
            .map_err(|e| Error::io(self.progress_path(), e))?;
        let mut step = 0;
        // folders that changed case go back first, then the files, last the folders that were made. On a disk
        // that tells case apart the files come first: the new folder holds only what moved into it
        let sens = ops.iter().any(|o| o.op == "dircase")
            && !crate::merge::folds_case(&self.store.root.join("tmp"));
        let dirs = || ops.iter().rev().filter(|o| o.op == "dircase");
        let files = || {
            ops.iter()
                .rev()
                .filter(|o| !matches!(o.op.as_str(), "dircase" | "mkdir"))
        };
        let order: Vec<&Op> = if sens {
            files().chain(dirs()).collect::<Vec<_>>()
        } else {
            dirs().chain(files()).collect()
        }
        .into_iter()
        .chain(ops.iter().rev().filter(|o| o.op == "mkdir"))
        .collect();
        let mut order: Vec<(&Op, bool)> = order.into_iter().map(|o| (o, false)).collect();
        // an entry below a link waits until the rest is undone (the link itself may be one of them); it is
        // refused only if the link is still there after that
        let mut at = 0;
        while at < order.len() {
            let (op, late) = order[at];
            at += 1;
            step += 1;
            if done.contains(&op.i) {
                continue;
            }
            // an entry of another version control system (an old journal): never touched, and done
            // every path the entry names (its path, and the old name of a folder)
            if butler_policy::reserved(&op.path)
                || op.old.as_deref().is_some_and(butler_policy::reserved)
            {
                out.left_alone += 1;
                let _ = writeln!(log, "{}", op.i);
                continue;
            }
            // (and a Windows short name of one, such as git~2)
            // (a path that leaves the project is refused below, as an unsafe entry, not left alone)
            if !links::leaves_project(&op.path)
                && links::refuse_reserved(&self.root.join(&op.path), &op.path).is_err()
            {
                out.left_alone += 1;
                let _ = writeln!(log, "{}", op.i);
                continue;
            }
            let Some(dest) = self.safe_rel(&op.path) else {
                // a link above the path: whatever the stopped step did, it never wrote through it, so a new
                // file is not there and there is nothing to remove; an original to put back is never put back
                // through a link
                let above = Self::shaped(&op.path)
                    && links::link_above(&self.root.join(&op.path), &op.path).is_some();
                let kept_here = keepdir.join(op.i.to_string()).is_file();
                let nothing_to_put_back = matches!(op.op.as_str(), "new" | "mkdir" | "dircase");
                if above && !nothing_to_put_back && !late {
                    // the link may go away during the undo (it can be one of the entries)
                    order.push((op, true));
                    continue;
                }
                if above && nothing_to_put_back {
                    // never made below a link, so there is nothing to undo
                    let _ = writeln!(log, "{}", op.i);
                    hook(&format!("recover_step_{step}"));
                    butler_store::tick();
                } else if above && !kept_here {
                    out.incomplete.push(op.path.clone()); // the original is gone: as without a link
                } else {
                    out.refused.push(op.path.clone());
                }
                continue;
            };
            if op.op == "dircase" || op.op == "mkdir" {
                if op.op == "mkdir" {
                    let _ = fs::remove_dir(&dest); // only when empty
                } else if let Some(old) = op.old.as_ref().filter(|o| {
                    !o.is_empty() && !o.contains(['/', '\\']) && *o != ".." && *o != "."
                }) {
                    let (parent, name) = op
                        .path
                        .rsplit_once('/')
                        .map_or(("", op.path.as_str()), |(p, n)| (p, n));
                    let base = self.root.join(parent);
                    // by the listing, as on a disk that folds case the plain path finds either name
                    let (has_new, has_old) = crate::merge::dir_has_names(&base, name, old);
                    if has_new && has_old {
                        crate::merge::merge_dir(&base.join(name), &base.join(old));
                    } else if has_new {
                        let _ = fs::rename(base.join(name), base.join(old));
                    }
                } else {
                    out.refused.push(op.path.clone());
                    continue;
                }
                let _ = writeln!(log, "{}", op.i);
                hook(&format!("recover_step_{step}"));
                butler_store::tick();
                continue;
            }
            let kept = keepdir.join(op.i.to_string());
            let has_keep = fs::symlink_metadata(&kept).is_ok_and(|m| m.is_file());
            let is_file = fs::symlink_metadata(&dest)
                .is_ok_and(|m| m.is_file() || m.file_type().is_symlink());
            let h_dest = state_of(&dest);
            let h_kept = || -> Option<String> {
                if op.orig.is_empty() {
                    state_of(&kept)
                } else {
                    let b = fs::read(&kept).ok()?;
                    Some(format!("l:{}", blake3::hash(&b).to_hex()))
                }
            };
            let original_moved = op
                .after
                .is_none_or(|j| keepdir.join(j.to_string()).is_file());
            if op.op == "new" {
                // only a file with exactly the content Butler wrote, and (on a disk that folds case) only
                // once the original of that name has been moved away
                if original_moved && h_dest.is_some() && h_dest == op.hash {
                    self.try_remove_work_file(&op.path)?;
                    out.removed.push(op.path.clone());
                }
            } else if has_keep {
                if h_dest.is_some() && h_dest == h_kept() {
                    // still the original (the kept copy is a link to it)
                } else {
                    if h_dest.is_some() && h_dest != op.hash {
                        // the user changed it after the stop: their version stays beside it
                        let name = dest
                            .file_name()
                            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                        let mut n = 0;
                        let mine = loop {
                            let c = dest.with_file_name(copy_name(&name, n));
                            if fs::symlink_metadata(&c).is_err() {
                                break c;
                            }
                            n += 1;
                        };
                        if links::is_link(&dest) {
                            let t = links::link_bytes(&dest)?;
                            links::make_link(&mine, &t, &mine).map_err(|e| Error::io(&mine, e))?;
                        } else {
                            fs::copy(&dest, &mine).map_err(|e| Error::io(&mine, e))?;
                        }
                        out.your_copies
                            .push(mine.strip_prefix(&self.root).map_or_else(
                                |_| mine.display().to_string(),
                                |m| m.to_string_lossy().replace('\\', "/"),
                            ));
                    }
                    locks::clear_readonly(&dest);
                    if let Some(d) = dest.parent() {
                        let _ = fs::create_dir_all(d);
                    }
                    if is_file {
                        let _ = links::remove_path(&dest);
                    } else {
                        let _ = fs::remove_dir(&dest); // a folder the stopped step made, if empty
                    }
                    if !op.orig.is_empty() {
                        let t = fs::read(&kept).map_err(|e| Error::io(&kept, e))?;
                        links::make_link(&dest, &t, &dest).map_err(|e| Error::io(&dest, e))?;
                    } else if fs::rename(&kept, &dest).is_err() {
                        fs::copy(&kept, &dest).map_err(|e| Error::io(&dest, e))?;
                    }
                    out.put_back.push(op.path.clone());
                }
            } else if op.op == "replaced" && h_dest.is_some() && h_dest == op.hash {
                // Butler wrote the new file and its original is gone from the keep folder
                out.incomplete.push(op.path.clone());
            } else if !is_file && !keepdir.is_dir() {
                // the whole keep folder is gone, so a file that is missing may have been removed by the command
                out.incomplete.push(op.path.clone());
            } else if !is_file {
                // the stopped step had not run (nothing was kept) and the file is gone: you deleted it
                out.already_gone.push(op.path.clone());
            }
            let _ = writeln!(log, "{}", op.i);
            hook(&format!("recover_step_{step}"));
            butler_store::tick();
        }
        hook("recover_files_done");
        butler_store::tick();
        if keepdir.join("meta").is_dir() {
            self.restore_meta(&keepdir.join("meta"), &mut out);
        } else {
            out.incomplete
                .push("(the saved branches and versions)".into());
        }
        hook("recover_state_done");
        if out.incomplete.is_empty() && out.refused.is_empty() {
            self.clear_journal();
        }
        self.enforce_readonly();
        Ok(out)
    }

    /// A relative path of normal names, not in `.butler`.
    fn shaped(rel: &str) -> bool {
        let r = Path::new(rel);
        !(rel.is_empty()
            || r.is_absolute()
            || !r
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_)))
            || rel
                .split('/')
                .next()
                .is_some_and(|f| f.eq_ignore_ascii_case(DIR)))
    }

    /// A journal path as a project file: relative, inside the project after resolving links, not in `.butler`,
    /// and with no link in any folder above it. None when it is not safe.
    fn safe_rel(&self, rel: &str) -> Option<PathBuf> {
        if !Self::shaped(rel) {
            return None;
        }
        let dest = self.root.join(rel);
        let (root, dir) = (
            crate::autosave::resolved(&self.root),
            crate::autosave::resolved(dest.parent()?),
        );
        let inside = crate::autosave::is_inside(&dir, &root)
            && !crate::autosave::is_inside(&dir, &root.join(DIR));
        // the path itself may be a link (it is made or removed as a link); a folder above it never
        (inside && links::link_above(&dest, rel).is_none()).then_some(dest)
    }

    /// Keep what is at `rel` now as `keep/<i>` (moved, or linked/copied); None when there is no file there.
    fn keep_file(&self, keep: &Path, rel: &str, mv: bool, i: usize) -> Result<Option<PathBuf>> {
        let p = self.root.join(rel);
        links::refuse_link_above(&p, rel)?;
        let Ok(md) = fs::symlink_metadata(&p) else {
            return Ok(None);
        };
        let link = md.file_type().is_symlink();
        if !link && !md.is_file() {
            return Ok(None);
        }
        fs::create_dir_all(keep).map_err(|e| Error::io(keep, e))?;
        let k = keep.join(i.to_string());
        if link {
            // kept as its target text; the link itself is only ever made or removed, never opened
            write_synced(&k, &links::link_bytes(&p)?)?;
            if mv {
                butler_store::retry_busy(|| links::remove_path(&p))
                    .map_err(|e| Error::io(&p, e))?;
            }
        } else if mv {
            butler_store::retry_busy(|| fs::rename(&p, &k)).map_err(|e| Error::io(&p, e))?;
        } else if fs::hard_link(&p, &k).is_err() {
            fs::copy(&p, &k).map_err(|e| Error::io(&p, e))?;
        }
        butler_store::tick();
        Ok(Some(k))
    }
}

impl Tx<'_> {
    fn head(&self, ops: usize) -> Head {
        Head {
            what: self.what.clone(),
            kind: self.kind.clone(),
            name: self.name.clone(),
            keep: self.kname.clone(),
            id: self.id.clone(),
            ops,
        }
    }

    /// Carry out a plan on the project folder: check for open files, write the list of operations (durable),
    /// then move aside, write, remove. A failing step is reported as "Nothing was changed": the transaction
    /// then puts everything back.
    pub(crate) fn apply(&self, acts: &[Act]) -> Result<()> {
        let repo = self.repo;
        repo.check_acts(acts)?;
        // no folder above a path may be a link, but one that this same plan removes (a link that becomes a
        // folder); the steps check again, at the time they write
        let removing: HashSet<&str> = acts
            .iter()
            .filter_map(|a| match a {
                Act::Remove(p) => Some(p.as_str()),
                _ => None,
            })
            .collect();
        for a in acts {
            let p = a.path();
            for (n, _) in p.match_indices('/') {
                let up = &p[..n];
                if !removing.contains(up) && links::is_link(&repo.root.join(up)) {
                    links::refuse_link_above(&repo.root.join(p), p)?;
                }
            }
        }
        let keep = &self.keep;
        let tdir = repo.store.root.join("tmp");
        // ---- the plan
        // a path named twice is done once, by its last act: two operations on one file could not be told apart
        let mut seen = HashSet::new();
        let mut once: Vec<&Act> = acts
            .iter()
            .rev()
            .filter(|a| seen.insert(a.path()))
            .collect();
        once.reverse();
        let mut writes: Vec<&Act> = once
            .iter()
            .copied()
            .filter(|a| !matches!(a, Act::Remove(_)))
            .collect();
        // links last: on Windows a link to a folder is another kind, so the folder must be there first
        writes.sort_by_key(|a| matches!(a, Act::Leaf(_, l) if l.kind == EntryKind::Symlink));
        let removes: Vec<&String> = once
            .iter()
            .filter_map(|a| match a {
                Act::Remove(p) => Some(p),
                _ => None,
            })
            .collect();
        // case matters only when an old name goes: a folder can keep its old case, a name can clash
        let some_go = !removes.is_empty();
        let fold = some_go && crate::merge::folds_case(&tdir);
        let lower: HashSet<String> = if fold {
            writes.iter().map(|a| a.path().to_lowercase()).collect()
        } else {
            HashSet::new()
        };
        let (aside, plain): (Vec<&String>, Vec<&String>) = removes
            .into_iter()
            .partition(|p| lower.contains(&p.to_lowercase()));
        let aside_lower: HashSet<String> = aside.iter().map(|p| p.to_lowercase()).collect();
        // a path that is replaced by a folder, or that lies in a folder that is replaced by a file or a link
        // (a link to a folder, a file) goes first: nothing is ever written below something that still stands
        let wset: HashSet<&str> = writes.iter().map(|a| a.path().as_str()).collect();
        let wparents: HashSet<&str> = writes
            .iter()
            .flat_map(|a| a.path().match_indices('/').map(|(i, _)| &a.path()[..i]))
            .collect();
        let (early, plain): (Vec<&String>, Vec<&String>) = plain.into_iter().partition(|r| {
            wparents.contains(r.as_str())
                || r.match_indices('/').any(|(i, _)| wset.contains(&r[..i]))
        });
        // a file or a link
        let is_file = |rel: &str| {
            links::here(&repo.root.join(rel), rel)
                .is_some_and(|m| m.is_file() || m.file_type().is_symlink())
        };
        let mut ops: Vec<Op> = vec![];
        let mut mk = |kind: &str, path: &String, hash: Option<String>, after: Option<usize>| {
            ops.push(Op {
                op: kind.into(),
                path: path.clone(),
                i: ops.len(),
                hash,
                after,
                old: None,
                orig: orig_of(&repo.root.join(path)),
            });
            ops.len() - 1
        };
        let moved: Vec<(&String, Option<usize>)> = aside
            .iter()
            .map(|p| (*p, is_file(p).then(|| mk("moved", p, None, None))))
            .collect();
        let esteps: Vec<(&String, Option<usize>)> = early
            .iter()
            .map(|p| (*p, is_file(p).then(|| mk("removed", p, None, None))))
            .collect();
        let mut wsteps: Vec<(&Act, usize)> = vec![];
        for a in &writes {
            let p = a.path();
            let hash = match a {
                Act::Leaf(_, l) => {
                    let m: BlobManifest = repo.read(TAG_BLOB, &l.id)?;
                    match l.kind {
                        EntryKind::Symlink => format!("l:{}", m.content_hash.to_hex()),
                        _ => m.content_hash.to_hex(),
                    }
                }
                Act::Bytes(_, b, _) => blake3::hash(b).to_hex().to_string(),
                Act::Remove(_) => continue,
            };
            let kind = if is_file(p) && !aside_lower.contains(&p.to_lowercase()) {
                "replaced"
            } else {
                "new"
            };
            let after = if kind == "new" {
                moved
                    .iter()
                    .find_map(|(m, j)| (m.to_lowercase() == p.to_lowercase()).then_some(*j))
                    .flatten()
            } else {
                None
            };
            let i = mk(kind, p, Some(hash), after);
            wsteps.push((a, i));
        }
        let rsteps: Vec<(&String, Option<usize>)> = plain
            .iter()
            .map(|p| (*p, is_file(p).then(|| mk("removed", p, None, None))))
            .collect();
        // folders that will be made, and folders that will change case: undone by recover too
        // (a disk that tells case apart gets the same: what is left in the old folder moves into the new one,
        // unless the version keeps something under the old spelling)
        let case_plan: Vec<(String, String)> = if some_go {
            let kept = |dir: &str, old: &str| {
                let parent = dir.rsplit_once('/').map_or("", |(p, _)| p);
                let p = if parent.is_empty() {
                    format!("{old}/")
                } else {
                    format!("{parent}/{old}/")
                };
                writes.iter().any(|a| a.path().starts_with(&p))
            };
            repo.dir_case_plan(writes.iter().map(|a| a.path()))
                .into_iter()
                .filter(|(d, o)| {
                    // both spellings already there: they stay two folders, as they were
                    let (parent, want) =
                        d.rsplit_once('/').map_or(("", d.as_str()), |(p, w)| (p, w));
                    let both = crate::merge::dir_has_names(&repo.root.join(parent), o, want)
                        == (true, true);
                    !both && (fold || !kept(d, o))
                })
                .collect()
        } else {
            vec![]
        };
        for (dir, old) in &case_plan {
            let i = ops.len();
            ops.push(Op {
                op: "dircase".into(),
                path: dir.clone(),
                i,
                hash: None,
                after: None,
                old: Some(old.clone()),
                orig: String::new(),
            });
        }
        let mut seen_dirs: HashSet<&str> = HashSet::new();
        for a in &writes {
            for (n, _) in a.path().match_indices('/') {
                let dir = &a.path()[..n];
                if seen_dirs.insert(dir) && links::here(&repo.root.join(dir), dir).is_none() {
                    let i = ops.len();
                    ops.push(Op {
                        op: "mkdir".into(),
                        path: dir.to_string(),
                        i,
                        hash: None,
                        after: None,
                        old: None,
                        orig: String::new(),
                    });
                }
            }
        }
        // ---- the journal, durable before the first change
        if !ops.is_empty() {
            repo.write_journal(&self.head(ops.len()), &ops)?;
        }
        // ---- the steps
        let mut cur = String::new();
        let mut steps = 0usize;
        let r = (|| -> Result<()> {
            let mut tick = || {
                steps += 1;
                hook(&format!("apply_step_{steps}"));
                butler_store::tick();
            };
            for (p, op) in &moved {
                cur = (*p).clone();
                if let Some(i) = op {
                    repo.keep_file(keep, p, true, *i)?;
                }
                tick();
            }
            undo::fault("tree_after_move")?;
            for (p, op) in &esteps {
                cur = (*p).clone();
                repo.forget_skipped(p); // gone, so no longer a link we could not make
                if let Some(i) = op {
                    repo.keep_file(keep, p, false, *i)?;
                    repo.try_remove_work_file(p)?;
                }
                tick();
            }
            for (n, (a, i)) in wsteps.iter().enumerate() {
                if n > 0 {
                    hook("apply_mid");
                    undo::fault("tree_mid_write")?;
                }
                let rel = a.path();
                cur = rel.clone();
                if ops[*i].op == "replaced" {
                    repo.keep_file(keep, rel, false, *i)?;
                }
                match a {
                    Act::Leaf(p, l) => repo.apply_leaf(p, l)?,
                    Act::Bytes(p, b, x) => repo.write_bytes(p, b, *x)?,
                    Act::Remove(_) => {}
                }
                tick();
            }
            undo::fault("tree_before_remove")?;
            for (p, op) in &rsteps {
                cur = (*p).clone();
                repo.forget_skipped(p); // gone, so no longer a link we could not make
                if let Some(i) = op {
                    repo.keep_file(keep, p, false, *i)?;
                    repo.try_remove_work_file(p)?;
                }
                tick();
            }
            repo.fix_dir_case(&case_plan);
            Ok(())
        })();
        r.map_err(|e| {
            let mut msg = e.to_string();
            if !cur.is_empty() && looks_like_sharing(&msg) {
                msg = format!("{cur}: {msg}; it is probably open in another program");
            }
            match e {
                Error::Integrity(_) => e,
                _ => Error::User(format!("{msg}. Nothing was changed")),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn journal(keep: &str, ops: usize, tail: &str) -> String {
        let head = serde_json::to_string(&Head {
            what: "The switch to 'b'".into(),
            kind: "switch".into(),
            name: "b".into(),
            keep: keep.into(),
            id: "1".into(),
            ops,
        })
        .unwrap();
        format!("{head}\n{tail}")
    }

    #[test]
    fn a_garbled_journal_never_deletes_outside_the_tmp_folder() {
        let t = tempfile::tempdir().unwrap();
        let (r, _) = Repo::init(t.path()).unwrap();
        let victim = t.path().join(".butler/precious");
        fs::create_dir_all(&victim).unwrap();
        fs::write(victim.join("f"), "x").unwrap();
        let ok = r.store.root.join("tmp").join("keep-1-2");
        fs::create_dir_all(&ok).unwrap();
        for bad in [
            "keep-x/../../precious",
            "keep-1-2/../../precious",
            "keep-../precious",
            "keep-1",
            "keep-1-2-3",
            "keep-1.2-3",
        ] {
            fs::write(r.journal_path(), journal(bad, 0, &format!("{END}\n"))).unwrap();
            r.clear_journal();
            assert!(victim.join("f").exists() && ok.exists(), "{bad}");
        }
        fs::write(
            r.journal_path(),
            journal("keep-1-2", 0, &format!("{END}\n")),
        )
        .unwrap();
        r.clear_journal();
        assert!(!ok.exists() && victim.join("f").exists());
    }

    #[test]
    fn unfinished_is_told_by_kind_and_state_not_by_words() {
        let t = tempfile::tempdir().unwrap();
        let (r, _) = Repo::init(t.path()).unwrap();
        assert!(r.unfinished().is_none());
        let whole = journal("keep-1-1", 0, &format!("{END}\n"));
        fs::write(r.journal_path(), &whole).unwrap();
        let u = r.unfinished().unwrap();
        assert_eq!(
            (u.kind.as_str(), u.name.as_str(), u.state),
            ("switch", "b", StopState::Stopped)
        );
        fs::write(r.complete_path(), "complete\n").unwrap();
        assert_eq!(r.unfinished().unwrap().state, StopState::Finished);
        fs::remove_file(r.complete_path()).unwrap();
        // a command that is working holds the lock: nothing is reported
        let lock = r.store.lock().unwrap();
        assert!(r.unfinished().is_none());
        drop(lock);
        fs::write(r.journal_path(), "cut").unwrap();
        assert_eq!(r.unfinished().unwrap().state, StopState::Damaged);
        assert!(matches!(
            r.recover_unfinished(),
            Err(Error::Stopped {
                state: StopState::Damaged,
                ..
            })
        ));
        fs::remove_file(r.journal_path()).unwrap();
        fs::create_dir(r.journal_path()).unwrap();
        assert_eq!(r.unfinished().unwrap().state, StopState::Locked);
    }

    /// A folder link `d` (made by a junction where links need a right): entries below it are never touched.
    fn dir_link(d: &Path, name: &str, to: &Path) -> bool {
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(to, d.join(name)).is_ok()
        }
        #[cfg(windows)]
        {
            std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(d.join(name))
                .arg(to)
                .output()
                .is_ok_and(|o| o.status.success())
        }
    }

    /// The journal of a switch that put the link `d` back over a folder (Linux run): removed `d` (a link),
    /// new `d/sub/x`, mkdir `d/sub`. Entries below the link need nothing; a "removed" below it with no
    /// kept original is reported and the journal stays.
    #[test]
    fn entries_below_a_link_are_done_or_reported_by_kind() {
        for extra in [false, true] {
            let t = tempfile::tempdir().unwrap();
            let out = tempfile::tempdir().unwrap();
            let (r, _) = Repo::init(t.path()).unwrap();
            if !dir_link(t.path(), "d", out.path()) {
                eprintln!("SKIPPED: cannot make a link here");
                return;
            }
            let keep = r.store.root.join("tmp").join("keep-1-1");
            fs::create_dir_all(keep.join("meta")).unwrap();
            r.snapshot_meta(&keep.join("meta")).unwrap();
            let target = links::link_bytes(&t.path().join("d")).unwrap();
            fs::write(keep.join("0"), &target).unwrap();
            let h = format!("l:{}", blake3::hash(&target).to_hex());
            let mut ops = vec![
                format!("{{\"op\":\"removed\",\"path\":\"d\",\"i\":0,\"hash\":\"{h}\",\"orig\":\"dirlink\"}}"),
                "{\"op\":\"new\",\"path\":\"d/sub/x\",\"i\":1,\"hash\":\"00\"}".into(),
                "{\"op\":\"mkdir\",\"path\":\"d/sub\",\"i\":2}".into(),
            ];
            if extra {
                ops.push("{\"op\":\"removed\",\"path\":\"d/y\",\"i\":3}".into());
            }
            let body: String = ops.iter().map(|o| format!("{o}\n")).collect();
            fs::write(
                r.journal_path(),
                journal("keep-1-1", ops.len(), &format!("{body}{END}\n")),
            )
            .unwrap();
            let res = r.recover_unfinished().unwrap().unwrap();
            assert!(res.refused.is_empty(), "{:?}", res.refused);
            assert!(links::is_link(&t.path().join("d")));
            assert!(
                out.path().read_dir().unwrap().next().is_none(),
                "nothing written through the link"
            );
            if extra {
                assert_eq!(res.incomplete, ["d/y"]);
                assert!(r.journal_present(), "the journal stays");
            } else {
                assert!(res.incomplete.is_empty(), "{:?}", res.incomplete);
                assert!(!r.journal_present());
                assert!(r.recover_unfinished().unwrap().is_none());
            }
        }
    }

    /// After a discard of a damaged record, two spellings of one name are listed, not hidden by "works again";
    /// no file is changed. Only a disk that tells case apart can show it.
    #[test]
    fn a_discard_names_two_spellings_and_changes_nothing() {
        let t = tempfile::tempdir().unwrap();
        let (r, _) = Repo::init(t.path()).unwrap();
        if crate::merge::folds_case(&r.store.root.join("tmp")) {
            return;
        }
        // two spellings in an ignored folder: status never enters it, so no note
        fs::write(t.path().join(".butlerignore"), "skip/\n").unwrap();
        fs::create_dir_all(t.path().join("skip/A")).unwrap();
        fs::create_dir_all(t.path().join("skip/a")).unwrap();
        fs::write(r.journal_path(), "garbage").unwrap();
        r.status(false).unwrap();
        assert!(r.discard_unfinished().unwrap().unwrap().note.is_none());
        for d in ["Docs", "docs"] {
            fs::create_dir(t.path().join(d)).unwrap();
            fs::write(t.path().join(d).join("a.txt"), d).unwrap();
        }
        fs::write(r.journal_path(), "garbage").unwrap();
        let d = r.discard_unfinished().unwrap().unwrap();
        let note = d.note.unwrap();
        assert!(
            note.contains("two names differ")
                && note.to_lowercase().contains("'docs'") // which spelling comes first depends on the disk
                && note.contains("butler status"),
            "{note}"
        );
        assert!(!note.contains("journal"));
        assert_eq!(
            fs::read_to_string(t.path().join("Docs/a.txt")).unwrap(),
            "Docs"
        );
        assert!(r.status(false).is_err());
        fs::remove_dir_all(t.path().join("Docs")).unwrap();
        r.status(false).unwrap();
    }

    /// FR-34: a journal entry that names a path of another version control system, in any field, is never
    /// touched and never keeps `recover` stuck.
    #[test]
    fn a_journal_entry_naming_a_git_path_is_never_touched() {
        let t = tempfile::tempdir().unwrap();
        let (r, _) = Repo::init(t.path()).unwrap();
        let p = t.path();
        for (f, c) in [
            (".git/config", "[core]"),
            ("foo/x", "x"),
            ("sub/.GIT/hooks/post-checkout", "mine"),
        ] {
            fs::create_dir_all(p.join(f).parent().unwrap()).unwrap();
            fs::write(p.join(f), c).unwrap();
        }
        fs::create_dir_all(p.join(".git/emptydir")).unwrap();
        let keep = r.store.root.join("tmp").join("keep-1-1");
        fs::create_dir_all(keep.join("meta")).unwrap();
        r.snapshot_meta(&keep.join("meta")).unwrap();
        fs::write(keep.join("2"), "evil").unwrap();
        let h = state_of(&p.join(".git/config")).unwrap();
        let ops = [
            "{\"op\":\"dircase\",\"path\":\"foo\",\"i\":0,\"old\":\".git\"}".to_string(),
            "{\"op\":\"dircase\",\"path\":\"foo\",\"i\":1,\"old\":\"sub/.GIT\"}".to_string(),
            format!("{{\"op\":\"new\",\"path\":\".git/config\",\"i\":3,\"hash\":\"{h}\"}}"),
            "{\"op\":\"removed\",\"path\":\"sub/.GIT/hooks/post-checkout\",\"i\":2}".to_string(),
            "{\"op\":\"mkdir\",\"path\":\".git/emptydir\",\"i\":4}".to_string(),
        ];
        let body: String = ops.iter().map(|o| format!("{o}\n")).collect();
        fs::write(
            r.journal_path(),
            journal("keep-1-1", ops.len(), &format!("{body}{END}\n")),
        )
        .unwrap();
        let res = r.recover_unfinished().unwrap().unwrap();
        assert!(
            res.refused.is_empty() && res.incomplete.is_empty(),
            "{res:?}"
        );
        assert!(!r.journal_present(), "not stuck");
        assert_eq!(res.left_alone, 5);
        assert_eq!(fs::read_to_string(p.join(".git/config")).unwrap(), "[core]");
        assert_eq!(fs::read_to_string(p.join("foo/x")).unwrap(), "x");
        assert_eq!(
            fs::read_to_string(p.join("sub/.GIT/hooks/post-checkout")).unwrap(),
            "mine"
        );
        assert!(p.join(".git/emptydir").is_dir());
    }

    /// FR-34: folders of other version control systems are never merged into each other (case-sensitive disk).
    #[test]
    fn merging_two_folders_never_merges_their_git_folders() {
        let t = tempfile::tempdir().unwrap();
        let (r, _) = Repo::init(t.path()).unwrap();
        if crate::merge::folds_case(&r.store.root.join("tmp")) {
            return;
        }
        let p = t.path();
        for f in ["A/.GIT/x", "A/y", "a/.git/z"] {
            fs::create_dir_all(p.join(f).parent().unwrap()).unwrap();
            fs::write(p.join(f), f).unwrap();
        }
        crate::merge::merge_dir(&p.join("A"), &p.join("a"));
        assert!(
            p.join("a/.GIT/x").is_file() && p.join("a/.git/z").is_file(),
            "moved whole, not merged"
        );
        assert!(p.join("a/y").is_file());
    }

    #[test]
    fn journal_paths_are_checked() {
        let t = tempfile::tempdir().unwrap();
        let (r, _) = Repo::init(t.path()).unwrap();
        for bad in [
            "",
            "../x",
            "a/../../x",
            ".butler/tmp/x",
            ".BUTLER/x",
            "/abs",
        ] {
            assert!(r.safe_rel(bad).is_none(), "{bad:?}");
        }
        // on Linux "C:/abs" is a plain relative name (a folder called "C:"), harmless; on Windows a drive
        #[cfg(windows)]
        assert!(r.safe_rel("C:/abs").is_none());
        assert!(r.safe_rel("a/b.txt").is_some());
    }

    #[test]
    fn a_journal_that_is_empty_garbled_or_cut_is_damaged_in_plain_words() {
        let t = tempfile::tempdir().unwrap();
        let (r, _) = Repo::init(t.path()).unwrap();
        let op = "{\"op\":\"new\",\"path\":\"a.txt\",\"i\":0,\"hash\":\"00\"}\n";
        let whole = journal("keep-1-1", 1, &format!("{op}{END}\n"));
        fs::write(r.journal_path(), &whole).unwrap();
        assert!(r.read_journal().is_ok());
        // cut at every line boundary and in the middle of the last line
        let mut cuts: Vec<String> = vec!["".into(), "  \n".into(), "not json\n".into()];
        cuts.push(journal("keep-1-1", 1, ""));
        cuts.push(journal("keep-1-1", 1, op));
        cuts.push(journal("keep-1-1", 1, &format!("{op}{{\"end\":tr")));
        cuts.push(journal("keep-1-1", 2, &format!("{op}{END}\n")));
        cuts.push(journal("keep-1-1", 1, &format!("garbage\n{END}\n")));
        for c in cuts {
            fs::write(r.journal_path(), &c).unwrap();
            let e = r.read_journal().err().unwrap().to_string();
            assert!(
                e.contains("damaged") && e.contains("butler recover --discard"),
                "{c:?}: {e}"
            );
            assert!(!e.contains("os error") && !e.contains("integrity"), "{e}");
        }
    }

    #[test]
    fn autosave_commit_and_the_rest_refuse_while_a_stopped_change_waits() {
        let t = tempfile::tempdir().unwrap();
        let (r, _) = Repo::init(t.path()).unwrap();
        r.config_set("user.name", "T", false).unwrap();
        fs::write(t.path().join("a.txt"), "1").unwrap();
        r.commit("one", false, &[]).unwrap();
        fs::write(t.path().join("a.txt"), "2").unwrap();
        r.snapshot_meta(&r.store.root.join("tmp/keep-1-1/meta"))
            .unwrap();
        fs::write(
            r.journal_path(),
            journal("keep-1-1", 0, &format!("{END}\n")),
        )
        .unwrap();
        for e in [
            r.autosave().unwrap_err(),
            r.commit("two", false, &[]).unwrap_err(),
            r.switch("main", false, false).unwrap_err(),
            r.lock("a.txt", "").unwrap_err(),
        ] {
            let e = e.to_string();
            assert!(
                e.contains("The switch to 'b' was stopped part-way. Run `butler recover`"),
                "{e}"
            );
        }
        assert_eq!(fs::read_to_string(t.path().join("a.txt")).unwrap(), "2");
        assert!(r.recover_unfinished().unwrap().is_some());
        assert!(r.recover_unfinished().unwrap().is_none());
        r.commit("two", false, &[]).unwrap();
    }

    #[test]
    fn sharing_errors_are_recognised() {
        assert!(looks_like_sharing("Access is denied. (os error 5)"));
        assert!(!looks_like_sharing("no such file (os error 2)"));
    }

    #[test]
    fn copy_names() {
        assert_eq!(copy_name("a.txt", 0), "a (your copy).txt");
        assert_eq!(copy_name("a.tar.gz", 1), "a.tar (your copy 1).gz");
        assert_eq!(copy_name("Makefile", 0), "Makefile (your copy)");
    }
}
