//! Object store (loose and packed), refs, refs.log and the repository lock (SPEC §6).
pub mod pack;
use butler_types::{Error, ObjectId, Result};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static SEQ: AtomicU64 = AtomicU64::new(0);

/// Handle on a `.butler/` directory.
#[derive(Clone, Debug)]
pub struct Store {
    pub root: PathBuf,
    packs: Arc<pack::PackSet>,
}

/// Held while a write operation runs. Released on drop.
pub struct RepoLock(File);
impl Drop for RepoLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

fn io(p: &Path) -> impl Fn(std::io::Error) -> Error + '_ {
    move |e| Error::io(p, e)
}

/// On Windows a virus scanner or the search indexer can hold a file for a moment, so a rename or delete fails with
/// "access denied" (5), "sharing violation" (32) or "lock violation" (33) although nothing is wrong. Those are retried
/// for about a second; every other error, and any error on other systems, is returned at once.
pub fn retry_busy<T>(mut f: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    let mut wait = 10u64;
    for _ in 0..8 {
        match f() {
            Err(e) if cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32 | 33)) => {
                std::thread::sleep(Duration::from_millis(wait));
                wait = (wait * 2).min(250);
            }
            r => return r,
        }
    }
    f()
}

/// Kill-test point: with `BUTLER_CRASH_AT=write_<n>` the process ends right after its n-th durable write
/// (a ref, HEAD, the index, a written file, the journal). Does nothing in a build without `test-hooks`.
#[cfg(feature = "test-hooks")]
pub fn tick() {
    static N: AtomicU64 = AtomicU64::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed) + 1;
    if std::env::var("BUTLER_CRASH_AT").is_ok_and(|v| v == format!("write_{n}")) {
        std::process::exit(86);
    }
}
#[cfg(not(feature = "test-hooks"))]
pub fn tick() {}

/// Write `data` to `dest` crash-safely: temp file, fsync, atomic rename (SPEC §3).
pub fn atomic_write(tmp_dir: &Path, dest: &Path, data: &[u8]) -> Result<()> {
    fs::create_dir_all(tmp_dir).map_err(io(tmp_dir))?;
    if let Some(p) = dest.parent() {
        fs::create_dir_all(p).map_err(io(p))?;
    }
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let tmp = tmp_dir.join(format!("w-{}-{n}-{nanos}", std::process::id()));
    {
        let mut f = File::create(&tmp).map_err(io(&tmp))?;
        f.write_all(data).map_err(io(&tmp))?;
        f.sync_all().map_err(io(&tmp))?;
    }
    // an existing folder at the destination is a real error that no waiting cures
    let moved = if dest.is_dir() {
        fs::rename(&tmp, dest)
    } else {
        retry_busy(|| fs::rename(&tmp, dest))
    };
    if let Err(e) = moved {
        let _ = fs::remove_file(&tmp);
        return Err(Error::io(dest, e));
    }
    tick();
    #[cfg(unix)]
    if let Some(p) = dest.parent() {
        if let Ok(d) = File::open(p) {
            let _ = d.sync_all();
        }
    }
    Ok(())
}

impl Store {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Store {
            root: root.into(),
            packs: Arc::default(),
        }
    }
    fn tmp(&self) -> PathBuf {
        self.root.join("tmp")
    }
    fn loose_path(&self, id: &ObjectId) -> PathBuf {
        let h = id.to_hex();
        self.root
            .join("objects")
            .join("loose")
            .join(&h[..2])
            .join(&h[2..])
    }

    pub fn pack_dir(&self) -> PathBuf {
        self.root.join("objects").join("packs")
    }

    /// Forget the cached pack indexes (after packs were added or removed).
    pub fn reload_packs(&self) {
        self.packs.reset();
    }

    pub fn has(&self, id: &ObjectId) -> bool {
        self.loose_path(id).is_file()
            || self
                .packs
                .with(&self.pack_dir(), |ps| {
                    ps.iter()
                        .any(|p| p.entries.binary_search_by(|e| e.0.cmp(id)).is_ok())
                })
                .unwrap_or(false)
    }

    /// Stored bytes (flag + payload) from the loose store or a pack. `None` when absent.
    pub fn stored(&self, id: &ObjectId) -> Result<Option<Vec<u8>>> {
        let path = self.loose_path(id);
        match fs::read(&path) {
            Ok(b) => Ok(Some(b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                self.packs.read(&self.pack_dir(), id)
            }
            Err(e) => Err(Error::io(&path, e)),
        }
    }

    /// Open pack indexes, for fsck and gc.
    pub fn pack_indexes(&self) -> Result<Vec<pack::PackIdx>> {
        pack::pack_names(&self.pack_dir())
            .iter()
            .map(|n| pack::PackIdx::load(&self.pack_dir(), n))
            .collect()
    }

    /// Store `payload` under `id`. `id` MUST be `ObjectId::of(tag, payload)`; checked in debug builds.
    /// Returns true when the object was new.
    pub fn put(&self, tag: &str, id: ObjectId, payload: &[u8]) -> Result<bool> {
        debug_assert_eq!(id, ObjectId::of(tag, payload));
        let path = self.loose_path(&id);
        if path.is_file() {
            return Ok(false);
        }
        let z = zstd::encode_all(payload, 3).map_err(io(&path))?;
        let mut out = Vec::with_capacity(z.len() + 1);
        // Keep compression only when it saves at least 5 % (SPEC §6.5).
        if (z.len() as f64) < payload.len() as f64 * 0.95 {
            out.push(1);
            out.extend_from_slice(&z);
        } else {
            out.push(0);
            out.extend_from_slice(payload);
        }
        atomic_write(&self.tmp(), &path, &out)?;
        Ok(true)
    }

    /// Read an object and verify its hash (SPEC N1).
    pub fn get(&self, tag: &str, id: &ObjectId) -> Result<Vec<u8>> {
        let raw = self
            .stored(id)?
            .ok_or_else(|| Error::Integrity(format!("object {id} ({tag}) is missing")))?;
        let (flag, body) = raw
            .split_first()
            .ok_or_else(|| Error::Integrity(format!("object {id} is empty")))?;
        let data = match flag {
            0 => body.to_vec(),
            1 => zstd::decode_all(body).map_err(|e| {
                Error::Integrity(format!("object {id} cannot be decompressed: {e}"))
            })?,
            f => {
                return Err(Error::Integrity(format!(
                    "object {id} has unknown flag {f}"
                )))
            }
        };
        if ObjectId::of(tag, &data) != *id {
            return Err(Error::Integrity(format!(
                "object {id} ({tag}) fails its hash check"
            )));
        }
        Ok(data)
    }

    /// Every object id, loose and packed.
    pub fn list(&self) -> Result<Vec<ObjectId>> {
        let mut v = self.list_loose()?;
        self.packs.with(&self.pack_dir(), |ps| {
            v.extend(ps.iter().flat_map(|p| p.entries.iter().map(|e| e.0)))
        })?;
        v.sort();
        v.dedup();
        Ok(v)
    }

    /// Loose object ids only.
    pub fn list_loose(&self) -> Result<Vec<ObjectId>> {
        let base = self.root.join("objects").join("loose");
        let mut v = vec![];
        let Ok(rd) = fs::read_dir(&base) else {
            return Ok(v);
        };
        for d in rd {
            let d = d.map_err(io(&base))?;
            let prefix = d.file_name().to_string_lossy().into_owned();
            for f in fs::read_dir(d.path()).map_err(io(&d.path()))? {
                let f = f.map_err(io(&d.path()))?;
                if let Some(id) =
                    ObjectId::from_hex(&format!("{prefix}{}", f.file_name().to_string_lossy()))
                {
                    v.push(id);
                }
            }
        }
        Ok(v)
    }

    /// Resolve a unique hex prefix of at least 8 characters (SPEC §6.2).
    pub fn resolve_prefix(&self, p: &str) -> Result<ObjectId> {
        if p.len() < 8 || !p.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Error::User(format!(
                "'{p}' is not a revision; use a branch name, HEAD, or at least 8 hex digits"
            )));
        }
        let p = p.to_ascii_lowercase();
        let m: Vec<_> = self
            .list()?
            .into_iter()
            .filter(|i| i.to_hex().starts_with(&p))
            .collect();
        match m.len() {
            1 => Ok(m[0]),
            0 => Err(Error::User(format!(
                "no object starts with '{p}'; run `butler log` to list commits"
            ))),
            _ => Err(Error::User(format!(
                "'{p}' matches several objects; type more digits"
            ))),
        }
    }

    fn ref_path(&self, name: &str) -> Result<PathBuf> {
        if name.contains("..") || name.contains('\\') || name.starts_with('/') || name.is_empty() {
            return Err(Error::User(format!("invalid ref name '{name}'")));
        }
        Ok(self.root.join(name))
    }

    pub fn read_ref(&self, name: &str) -> Result<Option<ObjectId>> {
        let p = self.ref_path(name)?;
        match fs::read_to_string(&p) {
            Ok(s) => ObjectId::from_hex(s.trim())
                .map(Some)
                .ok_or_else(|| Error::Integrity(format!("ref {name} does not hold a commit id"))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(Error::io(&p, e)),
        }
    }

    /// Check from the store outwards, before creating folders or removing a ref.
    /// A rename also checks its source before it writes the new name.
    pub fn check_ref_write(&self, name: &str) -> Result<()> {
        self.ref_path(name)?;
        let mut dir = self.root.clone();
        let mut parts = Path::new(name).components();
        parts.next_back(); // the ref itself is replaced or removed, not followed
        for part in parts {
            dir.push(part);
            let md = match fs::symlink_metadata(&dir) {
                Ok(md) => md,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                Err(e) => return Err(Error::io(&dir, e)),
            };
            let linked = md.file_type().is_symlink(); // also true for a junction, not for a OneDrive folder
            if linked {
                return Err(Error::Policy(format!(
                    "cannot change {name:?}: a folder in its path is a link. Remove or rename the link first"
                )));
            }
        }
        Ok(())
    }

    /// Compare-and-swap a ref and log the change (SPEC §6.7).
    pub fn update_ref(
        &self,
        name: &str,
        expected: Option<ObjectId>,
        new: ObjectId,
        who: &str,
        cmd: &str,
    ) -> Result<()> {
        self.update_ref_logged(name, expected, new, who, cmd)?
            .map_or(Ok(()), Err)
    }

    /// `update_ref`, but when only the log line cannot be written (the ref has moved by then) that error
    /// comes back as `Ok(Some(error))`, so the caller can warn instead of failing a change that happened.
    pub fn update_ref_logged(
        &self,
        name: &str,
        expected: Option<ObjectId>,
        new: ObjectId,
        who: &str,
        cmd: &str,
    ) -> Result<Option<Error>> {
        self.check_ref_write(name)?;
        if self.read_ref(name)? != expected {
            return Err(Error::RefConflict { name: name.into() });
        }
        atomic_write(
            &self.tmp(),
            &self.ref_path(name)?,
            format!("{new}\n").as_bytes(),
        )?;
        let log = self.root.join("logs").join("refs.log");
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let old = expected.map_or_else(|| "0".repeat(64), |o| o.to_hex());
        let line = (|| -> Result<()> {
            fs::create_dir_all(log.parent().unwrap_or(&self.root)).map_err(io(&log))?;
            let mut f = retry_busy(|| OpenOptions::new().create(true).append(true).open(&log))
                .map_err(io(&log))?;
            writeln!(f, "{secs} {name} {old} {new} {who} {cmd}").map_err(io(&log))
        })();
        Ok(line.err())
    }

    /// Delete a ref if it still holds `expected`, and log it.
    pub fn delete_ref(&self, name: &str, expected: ObjectId, who: &str, cmd: &str) -> Result<()> {
        self.check_ref_write(name)?;
        if self.read_ref(name)? != Some(expected) {
            return Err(Error::RefConflict { name: name.into() });
        }
        let p = self.ref_path(name)?;
        retry_busy(|| fs::remove_file(&p)).map_err(io(&p))?;
        tick();
        let log = self.root.join("logs").join("refs.log");
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let mut f = retry_busy(|| OpenOptions::new().create(true).append(true).open(&log))
            .map_err(io(&log))?;
        writeln!(f, "{secs} {name} {expected} {} {who} {cmd}", "0".repeat(64)).map_err(io(&log))
    }

    /// Ref names under `prefix`, for example `refs/branches`.
    pub fn list_refs(&self, prefix: &str) -> Result<Vec<String>> {
        let base = self.ref_path(prefix)?;
        let mut v = vec![];
        let mut stack = vec![base.clone()];
        while let Some(d) = stack.pop() {
            // Only "does not exist" is empty; any other error must stop gc and every list.
            let rd = match fs::read_dir(&d) {
                Ok(rd) => rd,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(Error::io(&d, e)),
            };
            for e in rd {
                let e = match e {
                    Ok(e) => e,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                    Err(e) => return Err(Error::io(&d, e)),
                };
                if e.path().is_dir() {
                    stack.push(e.path());
                } else if let Ok(r) = e.path().strip_prefix(&base) {
                    v.push(format!(
                        "{prefix}/{}",
                        r.to_string_lossy().replace('\\', "/")
                    ));
                }
            }
        }
        v.sort();
        Ok(v)
    }

    /// Add a free-form line to `logs/refs.log` (for example a forced unlock).
    pub fn append_log(&self, who: &str, text: &str) -> Result<()> {
        let log = self.root.join("logs").join("refs.log");
        fs::create_dir_all(log.parent().unwrap_or(&self.root)).map_err(io(&log))?;
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let mut f = retry_busy(|| OpenOptions::new().create(true).append(true).open(&log))
            .map_err(io(&log))?;
        writeln!(f, "{secs} - - - {who} {text}").map_err(io(&log))
    }

    /// Remove a loose object (after it is safely in a pack). Missing is fine.
    pub fn remove_loose(&self, id: &ObjectId) -> Result<()> {
        let p = self.loose_path(id);
        match fs::remove_file(&p) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(Error::io(&p, e)),
        }
    }

    /// Age of a loose object in seconds, from its file time.
    pub fn loose_age_secs(&self, id: &ObjectId) -> Option<u64> {
        let m = fs::metadata(self.loose_path(id)).ok()?.modified().ok()?;
        SystemTime::now()
            .duration_since(m)
            .ok()
            .map(|d| d.as_secs())
    }

    /// Whether a live process holds the repository lock now (the OS frees a dead process's lock).
    pub fn lock_is_held(&self) -> bool {
        let p = self.root.join("repo.lock");
        match OpenOptions::new().write(true).open(&p) {
            Ok(f) => matches!(f.try_lock(), Err(std::fs::TryLockError::WouldBlock)),
            Err(_) => false,
        }
    }

    /// Take the repository write lock; wait up to 10 s (SPEC §6.8).
    pub fn lock(&self) -> Result<RepoLock> {
        let p = self.root.join("repo.lock");
        let f = retry_busy(|| {
            OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(&p)
        })
        .map_err(io(&p))?;
        let start = Instant::now();
        loop {
            match f.try_lock() {
                Ok(()) => break,
                Err(std::fs::TryLockError::WouldBlock) => {
                    if start.elapsed() > Duration::from_secs(10) {
                        let who = fs::read_to_string(&p).unwrap_or_default();
                        return Err(Error::RepoLocked(who.trim().to_string()));
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(std::fs::TryLockError::Error(e)) => return Err(Error::io(&p, e)),
            }
        }
        // Informative only; the OS lock is the truth.
        let _ = (&f).write_all(format!("pid {}", std::process::id()).as_bytes());
        Ok(RepoLock(f))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st() -> (tempfile::TempDir, Store) {
        let d = tempfile::tempdir().unwrap();
        let s = Store::new(d.path());
        (d, s)
    }

    /// Fault injection: another process holds the destination without sharing, as a virus scanner does. The write waits
    /// and then succeeds; a hold that never ends is still an error.
    #[cfg(windows)]
    #[test]
    fn atomic_write_waits_for_a_file_held_for_a_moment() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = tempfile::tempdir().unwrap();
        let dest = d.path().join("ref");
        fs::write(&dest, "old").unwrap();
        let hold = OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&dest)
            .unwrap();
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            drop(hold);
        });
        atomic_write(&d.path().join("tmp"), &dest, b"new").unwrap();
        t.join().unwrap();
        assert_eq!(fs::read_to_string(&dest).unwrap(), "new");
        let hold = OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&dest)
            .unwrap();
        assert!(atomic_write(&d.path().join("tmp"), &dest, b"x").is_err());
        drop(hold);
        assert_eq!(fs::read_to_string(&dest).unwrap(), "new");
        assert_eq!(
            fs::read_dir(d.path().join("tmp")).unwrap().count(),
            0,
            "no temp file is left"
        );
    }

    /// Writing onto a folder fails at once, without the wait for a busy file, and leaves no temp file.
    #[test]
    fn atomic_write_onto_a_folder_fails_without_waiting() {
        let d = tempfile::tempdir().unwrap();
        let dest = d.path().join("dir");
        fs::create_dir(&dest).unwrap();
        let t = Instant::now();
        assert!(atomic_write(&d.path().join("tmp"), &dest, b"x").is_err());
        assert!(
            t.elapsed() < Duration::from_millis(150),
            "{:?}",
            t.elapsed()
        );
        assert_eq!(fs::read_dir(d.path().join("tmp")).unwrap().count(), 0);
    }

    #[test]
    fn retry_busy_returns_other_errors_at_once() {
        let mut n = 0;
        let r: std::io::Result<()> = retry_busy(|| {
            n += 1;
            Err(std::io::Error::from(std::io::ErrorKind::NotFound))
        });
        assert!(r.is_err() && n == 1);
    }

    #[test]
    fn put_get_dedup_and_tamper() {
        let (d, s) = st();
        let data = vec![7u8; 100_000];
        let id = ObjectId::of("chunk", &data);
        assert!(s.put("chunk", id, &data).unwrap());
        assert!(!s.put("chunk", id, &data).unwrap());
        assert_eq!(s.get("chunk", &id).unwrap(), data);
        let h = id.to_hex();
        let p = d.path().join("objects/loose").join(&h[..2]).join(&h[2..]);
        let mut raw = fs::read(&p).unwrap();
        *raw.last_mut().unwrap() ^= 1;
        fs::write(&p, raw).unwrap();
        assert!(matches!(s.get("chunk", &id), Err(Error::Integrity(_))));
    }

    #[test]
    fn ref_cas() {
        let (_d, s) = st();
        let a = ObjectId::of("commit", b"a");
        let b = ObjectId::of("commit", b"b");
        s.update_ref("refs/branches/main", None, a, "t", "test")
            .unwrap();
        assert!(matches!(
            s.update_ref("refs/branches/main", None, b, "t", "test"),
            Err(Error::RefConflict { .. })
        ));
        s.update_ref("refs/branches/main", Some(a), b, "t", "test")
            .unwrap();
        assert_eq!(s.read_ref("refs/branches/main").unwrap(), Some(b));
        assert_eq!(
            s.list_refs("refs/branches").unwrap(),
            vec!["refs/branches/main"]
        );
    }

    #[test]
    fn prefix_needs_8_digits() {
        let (_d, s) = st();
        assert!(s.resolve_prefix("abc").is_err());
    }
}
