//! Check for a newer Butler and replace this exe with it (SPEC-003 FR-4, FR-5, FR-7).
use base64::{engine::general_purpose::STANDARD, Engine};
use butler_core::UpdateMode;
use butler_types::Error;
use minisign_verify::{PublicKey, Signature};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[path = "install_alfred.rs"]
pub mod install_alfred;

/// Project update key (minisign, as Tauri prints it). Same key as Alfred's `plugins.updater.pubkey`.
const PUBKEY_B64: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEVCMzlFMThFNEI2OTY4QTUKUldTbGFHbExqdUU1NjlwL1dPNVluU0szdlJNV2xZNWVPdWhFSzU0dit4aFIxNUFWMTVWbDZrWWEK";
const MANIFEST_URL: &str = "https://m-kalanithi-14.github.io/butler/updates/butler.json";
const CURRENT: &str = env!("CARGO_PKG_VERSION");
const MANUAL_TIMEOUT: Duration = Duration::from_secs(60);
/// The automatic check may not hold up a command for longer than this (SPEC-003 FR-5, NFR-2).
const NOTICE_WAIT: Duration = Duration::from_secs(3);
const MAX_MANIFEST: u64 = 1 << 20;
const MAX_EXE: u64 = 512 << 20;

/// The manifest JSON fields: version, url (the exe), sha256 (lowercase hex of the exe), signature
/// (minisign signature of the exe, base64 of the .sig text) and manifest_signature (minisign
/// signature of `signed_text`, base64 of the .sig text). Version and sha256 are trusted only after
/// manifest_signature checks out.
struct Manifest {
    version: String,
    url: String,
    sha256: String,
    signature: String,
    manifest_signature: String,
}

impl Manifest {
    /// The exact text that `manifest_signature` signs: "<product>\n<version>\n<sha256>\n". The product is
    /// "butler" on Windows and "butler-linux-x64" on Linux, so a signature of one system never fits another.
    fn signed_text(&self) -> String {
        format!("{}\n{}\n{}\n", product(), self.version, self.sha256)
    }

    /// The manifest as it was read, to keep beside a downloaded file; `load_manifest` checks it again when it is used.
    fn to_json(&self) -> String {
        wrap_entry(
            json!({"version": self.version, "url": self.url, "sha256": self.sha256,
               "signature": self.signature, "manifest_signature": self.manifest_signature}),
        )
        .to_string()
    }
}

/// Where this system's entry sits in the manifest: `None` = at the top (Windows, as Butler 1.0.0 to 1.2.0 read
/// it; they ignore every other field), else (key under "platforms", signed product name). An unknown system is an error.
fn entry_key() -> Result<Option<(&'static str, &'static str)>, Error> {
    if cfg!(windows) {
        Ok(None)
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Ok(Some(("linux-x64", "butler-linux-x64")))
    } else {
        Err(Error::User(format!(
            "there is no Butler update for this system ({}-{}); nothing was changed",
            std::env::consts::OS,
            std::env::consts::ARCH
        )))
    }
}

fn product() -> &'static str {
    entry_key().ok().flatten().map_or("butler", |k| k.1)
}

/// An entry in the place where `load_manifest` looks for it on this system.
fn wrap_entry(entry: Value) -> Value {
    match entry_key() {
        Ok(Some((k, _))) => json!({"platforms": {k: entry}}),
        _ => entry,
    }
}

#[cfg(feature = "test-hooks")]
fn manifest_url() -> String {
    std::env::var("BUTLER_UPDATE_URL").unwrap_or_else(|_| MANIFEST_URL.into())
}

#[cfg(not(feature = "test-hooks"))]
fn manifest_url() -> String {
    MANIFEST_URL.into()
}

// Tests sign with a throw-away key; the override exists only in the test-hooks build.
#[cfg(feature = "test-hooks")]
fn key_b64() -> String {
    std::env::var("BUTLER_UPDATE_PUBKEY").unwrap_or_else(|_| PUBKEY_B64.into())
}

#[cfg(not(feature = "test-hooks"))]
fn key_b64() -> String {
    PUBKEY_B64.into()
}

fn pubkey() -> Result<PublicKey, Error> {
    let text = STANDARD
        .decode(key_b64())
        .map_err(|e| Error::Internal(format!("bad update key: {e}")))?;
    PublicKey::decode(&String::from_utf8_lossy(&text))
        .map_err(|e| Error::Internal(format!("bad update key: {e}")))
}

/// HTTPS only; the test-hooks build may use a local plain-HTTP test server.
fn require_https(url: &str) -> Result<(), Error> {
    if cfg!(feature = "test-hooks") || url.starts_with("https://") {
        return Ok(());
    }
    Err(Error::User(format!("update address must use https: {url}")))
}

fn get(url: &str, timeout: Duration, limit: u64) -> Result<Vec<u8>, Error> {
    require_https(url)?;
    let response = connect(url, timeout)
        .map_err(|e| Error::User(format!("cannot reach {url}: {e}; check the connection")))?;
    read_download(response, limit)
        .map_err(|e| Error::User(format!("download failed, try again: {e}")))
}

fn connect(url: &str, timeout: Duration) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
    // https_only also covers redirects, so an https -> http redirect is refused.
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .timeout_resolve(Some(Duration::from_secs(10)))
        .timeout_connect(Some(Duration::from_secs(30)))
        .https_only(!cfg!(feature = "test-hooks"))
        .build()
        .into();
    agent.get(url).call()
}

fn read_download(
    mut response: ureq::http::Response<ureq::Body>,
    limit: u64,
) -> Result<Vec<u8>, ureq::Error> {
    response.body_mut().with_config().limit(limit).read_to_vec()
}

fn decode_signature(b64: &str) -> Result<Signature, Error> {
    let text = STANDARD
        .decode(b64)
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .ok_or_else(|| Error::User("update signature is not valid base64".into()))?;
    Signature::decode(&text).map_err(|e| Error::User(format!("bad update signature: {e}")))
}

/// Parses the manifest and refuses it unless `manifest_signature` is from the release key.
fn load_manifest(bytes: &[u8], pk: &PublicKey) -> Result<Manifest, Error> {
    let v: Value = serde_json::from_slice(bytes)
        .map_err(|e| Error::User(format!("bad update manifest: {e}")))?;
    let key = entry_key()?;
    let entry = match key {
        None => &v,
        Some((k, _)) => &v["platforms"][k],
    };
    if key.is_some() && !entry.is_object() {
        return Err(Error::User(format!(
            "the update manifest has no Butler for this system ({}) yet, so there is nothing to update to; nothing was changed",
            key.map_or("", |k| k.0)
        )));
    }
    let field = |k: &str| {
        entry[k]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| Error::User(format!("update manifest has no '{k}'")))
    };
    let m = Manifest {
        version: field("version")?,
        url: field("url")?,
        sha256: field("sha256")?,
        signature: field("signature")?,
        manifest_signature: field("manifest_signature")?,
    };
    let sig = decode_signature(&m.manifest_signature)?;
    pk.verify(m.signed_text().as_bytes(), &sig, false)
        .map_err(|_| {
            Error::User("update manifest is not signed by the Butler release key; ignored".into())
        })?;
    Ok(m)
}

fn fetch_manifest(timeout: Duration) -> Result<Manifest, Error> {
    let bytes = get(&manifest_url(), timeout, MAX_MANIFEST)?;
    load_manifest(&bytes, &pubkey()?)
}

fn parse_version(v: &str) -> Option<[u64; 3]> {
    let mut it = v.split('.').map(|p| p.parse::<u64>().ok());
    let r = [it.next()??, it.next()??, it.next()??];
    it.next().is_none().then_some(r)
}

fn is_newer(latest: &str) -> bool {
    matches!((parse_version(latest), parse_version(CURRENT)), (Some(a), Some(b)) if a > b)
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Refuses the file unless its SHA-256 matches the manifest and its signature is from the release key.
fn verify(pk: &PublicKey, exe: &[u8], m: &Manifest) -> Result<(), Error> {
    if !sha256_hex(exe).eq_ignore_ascii_case(&m.sha256) {
        return Err(Error::User(
            "SHA-256 does not match the update manifest; update refused, nothing changed".into(),
        ));
    }
    let sig = decode_signature(&m.signature)?;
    pk.verify(exe, &sig, false).map_err(|_| {
        Error::User(
            "signature is not from the Butler release key; update refused, nothing changed".into(),
        )
    })
}

fn unique_name(prefix: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{prefix}{}-{nanos}{EXT}", std::process::id())
}

/// Ending of the names of staged, backup and kept files: `.exe` only on Windows.
const EXT: &str = if cfg!(windows) { ".exe" } else { ".bin" };
const STAGED: &str = ".butler-update-";
const BACKUP: &str = ".butler-backup-";

/// A new file beside `exe` holding `bytes`, flushed. On Windows other programs may read it while the
/// returned handle is open but cannot change, rename or delete it, so what was checked is what is moved.
fn stage(exe: &Path, prefix: &str, bytes: &[u8]) -> Result<(PathBuf, std::fs::File), Error> {
    let path = exe.with_file_name(unique_name(prefix));
    let mut o = std::fs::OpenOptions::new();
    o.read(true).write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o700); // create private first; mode is fixed up by `like()`
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut o, 1); // FILE_SHARE_READ
    let mut f = o.open(&path).map_err(|e| {
        Error::User(format!(
            "cannot create {}: {e}{}",
            path.display(),
            space_hint(&e)
        ))
    })?;
    if let Err(e) = f.write_all(bytes).and_then(|_| f.sync_all()) {
        drop(f);
        let _ = std::fs::remove_file(&path);
        return Err(Error::User(format!(
            "cannot write {}: {e}{}",
            path.display(),
            space_hint(&e)
        )));
    }
    Ok((path, f))
}

/// Disk full (ENOSPC on Linux): say what to do. Nothing else is changed then, because the staged file is removed.
fn space_hint(e: &std::io::Error) -> &'static str {
    match (cfg!(unix), e.raw_os_error()) {
        (true, Some(28)) => {
            ". The disk is full: free some space in that folder, then run `butler update` again"
        }
        (true, Some(30)) => ". The disk is read-only: Butler cannot update itself there; use a copy on a disk that can be written (the install script puts it in ~/.local/bin)",
        _ => "",
    }
}

fn read_all(f: &mut std::fs::File) -> std::io::Result<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    f.seek(SeekFrom::Start(0))?;
    let mut v = vec![];
    f.read_to_end(&mut v)?;
    Ok(v)
}

/// Access denied or file in use: an antivirus scan or an indexer holding the file for a moment.
fn busy(e: &std::io::Error) -> bool {
    matches!(e.raw_os_error(), Some(5) | Some(32))
}

/// Tries up to 5 times, waiting 0.1, 0.3, 0.6 and 1 s (2 s in all) while the error is `busy`.
fn retry<T>(mut f: impl FnMut(usize) -> std::io::Result<T>) -> std::io::Result<T> {
    let waits = [100u64, 300, 600, 1000];
    let mut n = 0;
    loop {
        match f(n) {
            Err(e) if busy(&e) && n < waits.len() => {
                std::thread::sleep(Duration::from_millis(waits[n]));
                n += 1;
            }
            r => return r,
        }
    }
}

/// Faults that the update tests switch on with `BUTLER_UPDATE_FAULT`, a comma-separated list (test-hooks builds only):
/// `backup` the backup copy fails; `busy:N` the first N replace attempts fail with "in use";
/// `gone` the replace moves the exe away, then fails; `postverify` the new exe reads back wrong;
/// `restore` copying the backup back fails; `inherit` the background update is started the plain way; `hold:N` the update waits N ms with the backup and staged file in place.
#[cfg(feature = "test-hooks")]
fn fault(name: &str) -> Option<usize> {
    let v = std::env::var("BUTLER_UPDATE_FAULT").ok()?;
    v.split(',').find_map(|item| {
        let (k, n) = item.split_once(':').unwrap_or((item, "0"));
        (k == name).then(|| n.parse().unwrap_or(0))
    })
}
#[cfg(not(feature = "test-hooks"))]
fn fault(_: &str) -> Option<usize> {
    None
}

fn in_use() -> std::io::Error {
    std::io::Error::from_raw_os_error(32)
}

fn replace_once(staged: &Path, exe: &Path, attempt: usize) -> std::io::Result<()> {
    if fault("busy").is_some_and(|n| attempt < n) {
        return Err(in_use());
    }
    if fault("gone").is_some() {
        // What a failed replace can leave: the exe moved aside and nothing in its place.
        std::fs::rename(exe, exe.with_file_name(unique_name(".butler-moved-")))?;
        return Err(std::io::Error::from_raw_os_error(5));
    }
    swap_in(staged, exe)
}

/// Linux and other Unix: the new file gets the mode (and, where allowed, the owner) of the old one, then one
/// rename in the same folder puts it in place. A running butler keeps its old file open, so this works while
/// butler runs; `exe` is the real file (not a link in PATH), so a link that points to it stays a link.
#[cfg(unix)]
fn swap_in(staged: &Path, exe: &Path) -> std::io::Result<()> {
    like(staged, &std::fs::metadata(exe)?)?;
    std::fs::rename(staged, exe)
}

/// `staged` gets the owner and then the mode of the file described by `md`, never with setuid or setgid.
#[cfg(unix)]
fn like(staged: &Path, md: &std::fs::Metadata) -> std::io::Result<()> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    // Owner first (a chown can clear mode bits); it fails for a user who is not the owner: then the file stays theirs.
    let _ = std::os::unix::fs::chown(staged, Some(md.uid()), Some(md.gid()));
    std::fs::set_permissions(staged, std::fs::Permissions::from_mode(md.mode() & 0o1777))
}

#[cfg(not(unix))]
fn swap_in(staged: &Path, _exe: &Path) -> std::io::Result<()> {
    self_replace::self_replace(staged)
}

/// Staging and backup files younger than this may belong to an update that is still running.
const SWEEP_AGE: Duration = Duration::from_secs(600);

/// Removes staging and backup files an earlier run left behind: not this process's, and not younger than
/// `SWEEP_AGE`. (The update lock already keeps a second update from starting; the age is a second guard.)
fn sweep(exe: &Path) {
    let Some(dir) = exe.parent() else { return };
    let mine = format!("-{}-", std::process::id());
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age >= SWEEP_AGE);
        if (n.starts_with(STAGED) || n.starts_with(BACKUP))
            && n.ends_with(EXT)
            && !n.contains(&mine)
            && old
        {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

const LOCK: &str = ".butler-update.lock";

/// One `butler update` at a time per install. The file is made with `create_new` and the holder keeps an
/// operating-system lock on it, which the system drops when the process dies, so a file left by a crash is
/// recognised as stale without guessing from a process id (ids are reused) and is taken over in place.
/// Removed when this value is dropped.
struct UpdateLock {
    file: Option<std::fs::File>,
    path: PathBuf,
}

impl UpdateLock {
    fn take(exe: &Path) -> Result<UpdateLock, Error> {
        UpdateLock::take_at(exe.with_file_name(LOCK))
    }

    fn take_at(path: PathBuf) -> Result<UpdateLock, Error> {
        let open = |create: bool| {
            let mut o = std::fs::OpenOptions::new();
            o.read(true).write(true);
            if create {
                o.create_new(true);
            }
            // No FILE_SHARE_DELETE: nobody can delete the lock while it is held.
            #[cfg(windows)]
            std::os::windows::fs::OpenOptionsExt::share_mode(&mut o, 3);
            o.open(&path)
        };
        let io = |e: std::io::Error| {
            Error::User(format!(
                "cannot create the update lock {}: {e}",
                path.display()
            ))
        };
        // A directory or a link at the lock path is never followed or removed.
        if let Ok(md) = std::fs::symlink_metadata(&path) {
            if md.file_type().is_symlink() || md.is_dir() {
                return Err(Error::User(format!(
                    "{} is a {}, not the update lock file; remove it yourself, then run `butler update` again. Nothing was changed",
                    path.display(),
                    if md.is_dir() { "folder" } else { "link" }
                )));
            }
        }
        for _ in 0..3 {
            let mut f = match open(true) {
                Ok(f) => {
                    let _ = f.try_lock(); // fails only where locking is not supported
                    f
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    // Held by a live update, or left behind by one that died.
                    let Ok(f) = open(false) else { continue };
                    match f.try_lock() {
                        Ok(()) => f,
                        Err(std::fs::TryLockError::WouldBlock) => return Err(busy_lock(&path)),
                        Err(std::fs::TryLockError::Error(_)) => {
                            // No locking here (some network drives): only an old file counts as stale.
                            let age = f
                                .metadata()
                                .and_then(|m| m.modified())
                                .ok()
                                .and_then(|t| t.elapsed().ok());
                            if !age.is_some_and(|a| a >= Duration::from_secs(3600)) {
                                return Err(busy_lock(&path));
                            }
                            f
                        }
                    }
                }
                Err(e) => return Err(io(e)),
            };
            let note = format!("{}\n", std::process::id());
            f.set_len(0)
                .and_then(|()| std::io::Seek::rewind(&mut f))
                .and_then(|()| f.write_all(note.as_bytes()))
                .map_err(io)?;
            return Ok(UpdateLock {
                file: Some(f),
                path,
            });
        }
        Err(busy_lock(&path))
    }
}

fn busy_lock(path: &Path) -> Error {
    let by = std::fs::read_to_string(path) // unreadable while locked on Windows: then no process id
        .ok()
        .and_then(|t| t.trim().parse::<u32>().ok())
        .map(|p| format!(" (process {p})"))
        .unwrap_or_default();
    Error::User(format!(
        "another `butler update` is running{by}; wait for it to finish, then run `butler update` again. \
         Nothing was changed"
    ))
}

impl Drop for UpdateLock {
    fn drop(&mut self) {
        drop(self.file.take()); // closed first: Windows will not delete an open file
        let _ = std::fs::remove_file(&self.path);
    }
}

// Unlike Scoop and winget, system packages never allow a --force override.
type Owner = (&'static str, String);

fn system_package(owner: Option<Owner>) -> Option<Owner> {
    owner.filter(|(who, _)| matches!(*who, "apt" | "dnf" | "zypper" | "rpm"))
}

fn current_package() -> Option<Owner> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| system_package(managed_by(&exe)))
}

fn package_notice(who: &str, cmd: &str, latest: Option<&str>) -> String {
    let status = match latest {
        Some(v) if is_newer(v) => format!("Butler {v} is available (you have {CURRENT})."),
        Some(_) => format!("Butler {CURRENT} is up to date."),
        None => format!("Could not check for a newer version of Butler {CURRENT}."),
    };
    if cmd.is_empty() {
        return format!("{status} Your system's package manager owns this copy. Download the package from {RELEASES}.");
    }
    format!("{status} Your system's package manager ({who}) owns this copy. Butler leaves it unchanged. If you use the Butler repository, run `{cmd}`. Otherwise, download the package from {RELEASES}.")
}

fn managed_by(exe: &Path) -> Option<(&'static str, String)> {
    butler_core::update_managed_by(exe, "butler")
}

fn restore_hint(backup: &Path, exe: &Path) -> String {
    if cfg!(windows) {
        format!("copy /Y \"{}\" \"{}\"", backup.display(), exe.display())
    } else {
        sh_restore_hint(backup, exe)
    }
}

fn sh_restore_hint(backup: &Path, exe: &Path) -> String {
    let quote = |path: &Path| path.to_string_lossy().replace('\'', r"'\''");
    format!("cp '{}' '{}'", quote(backup), quote(exe))
}

/// Unix: a copy is made beside `exe` and renamed into place, so a running butler or a reader never sees a half
/// file. Windows: the file is written.
#[cfg(unix)]
fn put_back_file(exe: &Path, bytes: &[u8], old: Option<&std::fs::Metadata>) -> std::io::Result<()> {
    let (tmp, f) = stage(exe, STAGED, bytes).map_err(|e| std::io::Error::other(e.to_string()))?;
    drop(f);
    let r = match old {
        Some(md) => like(&tmp, md),
        None => Ok(()),
    }
    .and_then(|()| std::fs::rename(&tmp, exe));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

#[cfg(not(unix))]
fn put_back_file(exe: &Path, bytes: &[u8], _: Option<&std::fs::Metadata>) -> std::io::Result<()> {
    std::fs::write(exe, bytes)
}

/// Puts `new` (already verified against `m`) in place of `exe`, keeping a verified backup until the new
/// exe has been read back. On any failure a working butler is left at `exe`: the old one, restored
/// from the backup (checked by SHA-256). If even that fails the error names the backup and the command.
fn replace_exe(pk: &PublicKey, m: &Manifest, exe: &Path, new: &[u8]) -> Result<(), Error> {
    sweep(exe);
    let old = std::fs::read(exe).map_err(|e| {
        Error::User(format!(
            "cannot read {}: {e}; nothing changed",
            exe.display()
        ))
    })?;
    let old_sha = sha256_hex(&old);
    let old_meta = std::fs::metadata(exe).ok();
    let (backup, bk) = if fault("backup").is_some() {
        Err(Error::User("backup failed (test)".into()))
    } else {
        stage(exe, BACKUP, &old)
    }
    .map_err(|e| {
        Error::User(format!(
            "cannot make a backup of this program: {e}; nothing changed"
        ))
    })?;
    let (staged, mut sf) = match stage(exe, STAGED, new) {
        Ok(v) => v,
        Err(e) => {
            drop(bk);
            let _ = std::fs::remove_file(&backup);
            return Err(e);
        }
    };
    let mut bk = bk;
    let cleanup = |files: &[&Path]| {
        for f in files {
            let _ = std::fs::remove_file(f);
        }
    };
    // The backup must read back identical, and the staged file must still verify, from the open handles.
    let checked = (|| -> Result<(), Error> {
        let b =
            read_all(&mut bk).map_err(|e| Error::User(format!("cannot read the backup: {e}")))?;
        if sha256_hex(&b) != old_sha {
            return Err(Error::User(
                "the backup copy does not match this program".into(),
            ));
        }
        let n = read_all(&mut sf)
            .map_err(|e| Error::User(format!("cannot read {}: {e}", staged.display())))?;
        verify(pk, &n, m)
    })();
    if let Err(e) = checked {
        drop((bk, sf));
        cleanup(&[&backup, &staged]);
        return Err(e);
    }
    if let Some(ms) = fault("hold") {
        std::thread::sleep(Duration::from_millis(ms as u64));
    }
    // The new exe goes in with the staged handle still open, so it cannot change; the backup handle stays
    // open until the update is over, so nothing can delete or change the backup meanwhile (Windows).
    let res = retry(|n| replace_once(&staged, exe, n));
    drop(sf);
    let landed = match &res {
        Ok(()) => match std::fs::read(exe) {
            Ok(b)
                if sha256_hex(&b).eq_ignore_ascii_case(&m.sha256)
                    && fault("postverify").is_none() =>
            {
                Ok(())
            }
            Ok(_) => Err("the new program did not read back correctly".to_string()),
            Err(e) => Err(format!("cannot read the new program back: {e}")),
        },
        Err(e) => Err(format!("cannot replace {}: {e}", exe.display())),
    };
    let _ = std::fs::remove_file(&staged);
    let Err(why) = landed else {
        drop(bk);
        let _ = std::fs::remove_file(&backup);
        return Ok(());
    };
    // Roll back: the old program is either still there or comes back from the backup.
    let still_old = std::fs::read(exe).is_ok_and(|b| sha256_hex(&b) == old_sha);
    if !still_old {
        let put_back = || -> std::io::Result<()> {
            let b = std::fs::read(&backup)?;
            if sha256_hex(&b) != old_sha {
                return Err(std::io::Error::other("the backup changed"));
            }
            retry(|_| {
                if fault("restore").is_some() {
                    return Err(std::io::Error::from_raw_os_error(5));
                }
                put_back_file(exe, &b, old_meta.as_ref())
            })?;
            let now = std::fs::read(exe)?;
            if sha256_hex(&now) == old_sha {
                Ok(())
            } else {
                Err(std::io::Error::other("the restored file does not match"))
            }
        };
        if let Err(e) = put_back() {
            return Err(Error::User(format!(
                "update failed ({why}) and Butler could not be put back automatically ({e}). \
                 A verified copy of your Butler is at {}. Restore it with: {}",
                backup.display(),
                restore_hint(&backup, exe)
            )));
        }
    }
    drop(bk);
    let _ = std::fs::remove_file(&backup);
    Err(Error::User(format!(
        "update failed: {why}. Your previous Butler is in place and works; try again later"
    )))
}

pub(crate) fn confirm(question: &str) -> bool {
    if !std::io::IsTerminal::is_terminal(&std::io::stdin()) {
        eprintln!("No terminal. Use --yes to confirm without a terminal.");
        return false;
    }
    eprint!("{question}");
    let _ = std::io::stderr().flush();
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
    matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

/// The folder cannot be written by this user (a Program Files install). Other errors are left to the update itself.
fn needs_admin(exe: &Path) -> bool {
    #[cfg(feature = "test-hooks")]
    if std::env::var_os("BUTLER_UPDATE_FAKE_ELEVATE").is_some() {
        return true;
    }
    match probe(exe) {
        Ok(()) => false,
        Err(e) => cfg!(windows) && e.kind() == std::io::ErrorKind::PermissionDenied,
    }
}

/// Can a file be made beside `exe`?
fn probe(exe: &Path) -> std::io::Result<()> {
    let probe = exe.with_file_name(unique_name(".butler-write-test-"));
    let f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)?;
    drop(f);
    let _ = std::fs::remove_file(&probe);
    Ok(())
}

/// Unix: the folder of `exe` cannot be written by this user. Butler never asks for administrator rights there
/// (no sudo): it says what to do.
fn write_problem(exe: &Path) -> Option<String> {
    if !cfg!(unix) {
        return None;
    }
    probe(exe).err().map(|e| {
        if e.raw_os_error() == Some(30) {
            return format!(
                "{} is on a read-only disk, so Butler cannot update itself there. Nothing was changed. Use a copy on a disk that can be written (the install script puts it in ~/.local/bin). Butler never uses sudo",
                exe.parent().unwrap_or(exe).display()
            );
        }
        format!(
            "Butler cannot write to {} ({e}), so it cannot update itself there. Nothing was changed. Run `butler update` \
             as the user who owns that folder, or install Butler in a folder you can write (the install script uses \
             ~/.local/bin). Butler never uses sudo",
            exe.parent().unwrap_or(exe).display()
        )
    })
}

const RELEASES: &str = "https://github.com/M-Kalanithi-14/butler/releases";

/// Linux: this copy belongs to the package manager (`butler_core::package_owner`). Returns the way to update it
/// (text), else None. Nothing is replaced, also not with --force.
fn package_how(exe: &Path, version: &str) -> Option<String> {
    use butler_core::PackageOwner;
    let owner = butler_core::package_owner(exe)?;
    let get = format!("download Butler {version} from {RELEASES}/tag/v{version}");
    Some(match owner {
        PackageOwner::Dpkg => format!("{get}, then run `sudo apt install ./<the .deb file>`"),
        PackageOwner::Rpm => {
            let suse = std::fs::read_to_string("/etc/os-release")
                .is_ok_and(|t| t.to_lowercase().contains("suse"));
            let tool = if suse { "zypper" } else { "dnf" };
            format!("{get}, then run `sudo {tool} install ./<the .rpm file>`")
        }
        PackageOwner::Unknown => format!(
            "{get}, then install the package file with your system's package manager (dpkg and rpm could not say who owns this file, so Butler treats it as managed by the system)"
        ),
    })
}

/// Only Program Files\Butler\butler.exe is started with administrator rights, and only if the folder and the file
/// have no link on their way and ordinary users cannot write to them: nobody else can then have swapped the file.
/// Any other folder gets the manual way instead.
fn in_program_files(exe: &Path) -> bool {
    #[cfg(feature = "test-hooks")]
    if std::env::var_os("BUTLER_UPDATE_FAKE_ELEVATE").is_some() {
        return true;
    }
    crate::winenv::protected_program(exe)
}

/// Starts `butler update --yes --elevated` through Windows with administrator rights. That process fetches and
/// verifies the manifest and the file again by itself; it gets nothing from this one but the wish to update.
fn update_elevated(exe: &Path, force: bool, mut info: Value) -> Result<(Value, String), Error> {
    if !in_program_files(exe) {
        return Err(Error::User(format!(
            "Butler cannot write to {}. Only the copy in C:\\Program Files\\Butler is updated with administrator rights from \
             here, and only when its folder and file are protected. To update this copy, open a terminal with \
             \"Run as administrator\" and run `butler update` in it. Nothing was changed",
            exe.parent().unwrap_or(exe).display()
        )));
    }
    let args = format!(
        "update --yes --elevated{}",
        if force { " --force" } else { "" }
    );
    #[cfg(feature = "test-hooks")]
    let fake = std::env::var("BUTLER_UPDATE_FAKE_ELEVATE").ok();
    #[cfg(not(feature = "test-hooks"))]
    let fake: Option<String> = None;
    let res = match fake.as_deref() {
        Some("refused") => Err(crate::winenv::Elevation::Refused),
        Some(_) => std::process::Command::new(exe)
            .args(args.split(' '))
            .status()
            .map(|s| s.code().unwrap_or(1))
            .map_err(|e| crate::winenv::Elevation::Failed(e.to_string())),
        None => crate::winenv::run_elevated(exe, &args),
    };
    match res {
        Err(crate::winenv::Elevation::Refused) => Err(Error::User(
            "Windows asked for administrator rights and the answer was No, so Butler was not updated. \
             Nothing was changed. Run `butler update` again and choose Yes, or use a terminal opened as administrator"
                .into(),
        )),
        Err(crate::winenv::Elevation::Failed(e)) => Err(Error::User(format!(
            "could not ask Windows for administrator rights: {e}. Nothing was changed"
        ))),
        Ok(0) => {
            info["installed"] = json!(true);
            let v = info["latest"].as_str().unwrap_or_default().to_string();
            Ok((
                info,
                format!("Updated Butler {CURRENT} to {v}. Open a new terminal and run `butler --version` to check."),
            ))
        }
        Ok(code) => Err(Error::User(format!(
            "the update with administrator rights failed (exit code {code}); its window showed why. \
             You can run `butler update` from a terminal opened as administrator"
        ))),
    }
}

/// `butler update`: report (`check`), or download, verify and replace this exe. With `elevated` this is the
/// second process that Windows started with administrator rights; a failure then waits so the window can be read.
pub fn run(
    json: bool,
    check: bool,
    yes: bool,
    force: bool,
    elevated: bool,
) -> Result<(Value, String), Error> {
    let r = run_inner(
        json,
        check,
        yes,
        force,
        elevated,
        fetch_manifest(MANUAL_TIMEOUT),
        || {
            let exe = std::env::current_exe();
            let owner = exe.as_deref().ok().and_then(managed_by);
            (exe, owner)
        },
    );
    if let (true, Err(e)) = (elevated, &r) {
        eprintln!("error: {e}");
        // Wait for a key only when a person can press one, and not for ever: this may be started by hand or without a console.
        if std::io::IsTerminal::is_terminal(&std::io::stdin()) {
            eprintln!("Press Enter to close this window (it closes by itself after 60 seconds).");
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = std::io::stdin().lock().read_line(&mut String::new());
                let _ = tx.send(());
            });
            let _ = rx.recv_timeout(Duration::from_secs(60));
        }
    }
    r
}

fn run_inner(
    json: bool,
    check: bool,
    yes: bool,
    force: bool,
    elevated: bool,
    manifest: Result<Manifest, Error>,
    locate: impl FnOnce() -> (std::io::Result<PathBuf>, Option<Owner>),
) -> Result<(Value, String), Error> {
    let current = manifest.as_ref().is_ok_and(|m| !is_newer(&m.version));
    // A failed path lookup matters only for replacement, never for an up-to-date copy.
    let (exe, owner) = locate();
    if let Some((who, cmd)) = system_package(owner.clone()) {
        let latest = manifest.as_ref().ok().map(|m| m.version.as_str());
        let text = package_notice(who, &cmd, latest);
        let info = json!({"current": CURRENT, "latest": latest, "installed": false,
            "update_available": latest.map(is_newer), "managed_by": who,
            "command": (!cmd.is_empty()).then_some(cmd), "download_page": RELEASES});
        return Ok((info, text));
    }
    let m = manifest?;
    if current {
        if let Some(d) = butler_core::update_dir_existing("butler") {
            clear_kept(&d, None);
        }
        let info = json!({"current": CURRENT, "latest": m.version, "update_available": false, "installed": false});
        return Ok((info, format!("Butler {CURRENT} is up to date.")));
    }
    let mut info = json!({"current": CURRENT, "latest": m.version, "update_available": true, "installed": false});
    // A copy of a .deb or .rpm package is never replaced (also not with --force); it is only told how to update.
    if let Ok(exe) = &exe {
        if let Some(how) = package_how(exe, &m.version) {
            info["managed_by"] = json!("package manager");
            let text = format!(
                "Butler {} is available (you have {CURRENT}). This copy ({}) belongs to the package manager, so Butler does not replace it. To update: {how}.",
                m.version,
                exe.display()
            );
            // `--check` only reports. Anything else asked for an installation, and nothing was installed.
            return if check || (json && !yes) {
                Ok((info, text))
            } else {
                Err(Error::User(text))
            };
        }
    }
    if check || (json && !yes) {
        let text = format!(
            "Butler {} is available (you have {CURRENT}). Run `butler update` to install it.",
            m.version
        );
        return Ok((info, text));
    }
    let exe = exe.map_err(|e| Error::User(format!("cannot find this program: {e}")))?;
    if let (Some((who, cmd)), false) = (owner, force) {
        return Err(Error::User(format!(
            "this Butler was installed by {who} ({}); update it with `{cmd}` so {who} keeps track of it. \
             To replace the file here anyway, run `butler update --force`",
            exe.display()
        )));
    }
    if !elevated {
        if let Some(why) = write_problem(&exe) {
            return Err(Error::User(why));
        }
    }
    if !yes && !confirm(&format!("Install Butler {}? [y/N] ", m.version)) {
        return Ok((info, "Not installed.".into()));
    }
    require_https(&m.url)?;
    if !elevated && needs_admin(&exe) {
        return update_elevated(&exe, force, info);
    }
    let _lock = UpdateLock::take(&exe)?;
    let pk = pubkey()?;
    // A file kept by the background download is used when it checks out (again, now); else it is downloaded.
    // the checked folder: a link or a file in its place is refused, also in the elevated run
    let kept = butler_core::update_dir_existing("butler");
    let bytes = match kept.as_deref().and_then(|d| kept_bytes(d, &m, &pk)) {
        Some(b) => b,
        None => {
            let b = get(&m.url, Duration::from_secs(600), MAX_EXE)?;
            verify(&pk, &b, &m)?;
            b
        }
    };
    replace_exe(&pk, &m, &exe, &bytes)?;
    if let Some(d) = &kept {
        clear_kept(d, None);
    }
    crate::winenv::set_uninstall_version(&exe, &m.version);
    info["installed"] = json!(true);
    Ok((
        info,
        format!(
            "Updated Butler {CURRENT} to {}. Run `butler --version` to check.",
            m.version
        ),
    ))
}

/// Starts the background check for a command (FR-5). None when it must not run.
pub fn start_auto_check(skip: bool) -> Option<Receiver<Option<String>>> {
    if skip || std::env::var_os("CI").is_some() {
        return None;
    }
    let auto = butler_core::user_config_get("update.auto_check")
        .ok()
        .flatten();
    match butler_core::update_mode(auto.as_deref()) {
        UpdateMode::Off => return None,
        UpdateMode::Download => {
            start_background("download");
            return None;
        }
        UpdateMode::Install => {
            start_background("install");
            return None;
        }
        UpdateMode::Notify => {}
    }
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let found = fetch_manifest(NOTICE_WAIT)
            .ok()
            .filter(|m| is_newer(&m.version))
            .map(|m| notice_line(&m.version));
        let _ = tx.send(found);
    });
    Some(rx)
}

fn auto_notice(v: &str, package: Option<Owner>) -> String {
    match package {
        Some((who, cmd)) => package_notice(who, &cmd, Some(v)),
        None => format!("Butler {v} is available. Run `butler update`."),
    }
}

fn notice_line(v: &str) -> String {
    if let Some(owner) = current_package() {
        return auto_notice(v, Some(owner));
    }
    match std::env::current_exe()
        .ok()
        .and_then(|e| package_how(&e, v))
    {
        Some(how) => {
            format!("Butler {v} is available. This copy belongs to the package manager: {how}.")
        }
        None => auto_notice(v, None),
    }
}

/// Prints the notice if the check found a newer version within the wait limit.
pub fn finish_auto_check(rx: Option<Receiver<Option<String>>>, skip: bool) {
    if let Some(Ok(Some(v))) = rx.map(|r| r.recv_timeout(NOTICE_WAIT)) {
        eprintln!("{v}");
    }
    if !skip && std::env::var_os("CI").is_none() {
        if let Some(path) = state_file(false) {
            say_pending(&path, current_package);
        }
    }
}

// ---- update choices `download` and `install` (history-tools FR-27) ----------------------------------------------
// A separate background process (`butler update --background <mode>`) does the work, so no command waits for it. It
// leaves one line in `state.json`; the next command prints it once, after its own output.

/// The background check runs at most this often.
const CHECK_EVERY: Duration = Duration::from_secs(6 * 3600);

fn state_file(create: bool) -> Option<PathBuf> {
    let d = if create {
        butler_core::update_dir("butler").ok()?
    } else {
        butler_core::update_dir_path("butler")?
    };
    Some(d.join("state.json"))
}

fn read_state(p: &Path) -> Value {
    std::fs::read_to_string(p)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_else(|| json!({}))
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Starts the background process when the last check is old enough. Cheap: one small file read, one process start.
fn start_background(mode: &str) {
    let Some(path) = state_file(false) else {
        return;
    };
    let last = read_state(&path)["checked_at"].as_u64().unwrap_or(0);
    if now_secs().saturating_sub(last) < CHECK_EVERY.as_secs() {
        return;
    }
    let Some(path) = state_file(true) else { return };
    let mut st = read_state(&path);
    st["checked_at"] = json!(now_secs()); // before the start, so commands that follow do not start more
    if std::fs::write(&path, st.to_string()).is_err() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    // no handle of this process reaches the child: a pipe of the caller is not held open by the download
    // `inherit` (test-hooks builds): the plain way, to show that the pipe tests can see a child that holds the pipe
    if fault("inherit").is_some() {
        let _ = std::process::Command::new(&exe)
            .args(["update", "--background", mode])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
        return;
    }
    let _ = crate::detach::spawn(&exe, &["update", "--background", mode]);
}

/// One line for the user, once.
fn say_pending(path: &Path, package: impl FnOnce() -> Option<Owner>) {
    let mut st = read_state(path);
    let Some(line) = st["message"]
        .as_str()
        .filter(|_| st["shown"] == json!(false))
    else {
        return;
    };
    // The state file may still contain an install offer from a standalone copy.
    if line.contains("`butler update`") && package().is_some() {
        return;
    }
    eprintln!("{line}");
    st["shown"] = json!(true);
    let _ = std::fs::write(path, st.to_string());
}

fn leave_line(text: &str) {
    if let Some(path) = state_file(true) {
        let mut st = read_state(&path);
        st["message"] = json!(text);
        st["shown"] = json!(false);
        let _ = std::fs::write(&path, st.to_string());
    }
}

fn kept_names(version: &str) -> (String, String) {
    (
        format!("butler-{version}{EXT}"),
        format!("butler-{version}.json"),
    )
}

/// Removes kept downloads, except those of version `keep`. (Older versions, and everything when up to date.)
fn clear_kept(dir: &Path, keep: Option<&str>) {
    let keep = keep.map(kept_names);
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        let ours = n.starts_with("butler-")
            && (n.ends_with(EXT) || n.ends_with(".json") || n.ends_with(".part"));
        if ours && !keep.as_ref().is_some_and(|(a, b)| n == *a || n == *b) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Keeps the verified download beside its signed manifest. Written under a temporary name, then renamed.
fn keep_download(dir: &Path, m: &Manifest, bytes: &[u8]) -> Result<(), Error> {
    let (exe, man) = kept_names(&m.version);
    let io = |e: std::io::Error| {
        Error::User(format!(
            "cannot keep the download in {}: {e}",
            dir.display()
        ))
    };
    for (name, data) in [(exe, bytes), (man, m.to_json().as_bytes())] {
        let part = dir.join(format!("{name}.part"));
        let _ = std::fs::remove_file(&part);
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&part)
            .map_err(io)?;
        f.write_all(data).and_then(|_| f.sync_all()).map_err(io)?;
        drop(f);
        std::fs::rename(&part, dir.join(name)).map_err(io)?;
    }
    Ok(())
}

/// The kept file for `m.version`, read and checked now: the manifest beside it is checked against the release key,
/// its version must be the one wanted and newer than this program (a downgrade is refused), and the file must
/// match its SHA-256 and signature. A file that fails is removed.
fn kept_bytes(dir: &Path, m: &Manifest, pk: &PublicKey) -> Option<Vec<u8>> {
    let (exe, man) = kept_names(&m.version);
    let (exe, man) = (dir.join(exe), dir.join(man));
    if !exe.is_file() {
        return None;
    }
    let ok = (|| -> Result<Vec<u8>, Error> {
        let km = load_manifest(
            &std::fs::read(&man).map_err(|e| Error::User(e.to_string()))?,
            pk,
        )?;
        if km.version != m.version || km.sha256 != m.sha256 || !is_newer(&km.version) {
            return Err(Error::User(
                "the kept update is not the one offered now".into(),
            ));
        }
        if std::fs::metadata(&exe).map(|x| x.len()).unwrap_or(u64::MAX) > MAX_EXE {
            return Err(Error::User("the kept update is too large".into()));
        }
        let bytes = std::fs::read(&exe).map_err(|e| Error::User(e.to_string()))?;
        verify(pk, &bytes, &km)?;
        Ok(bytes)
    })();
    match ok {
        Ok(b) => Some(b),
        Err(_) => {
            let _ = std::fs::remove_file(&exe);
            let _ = std::fs::remove_file(&man);
            None
        }
    }
}

/// `butler update --background download|install`: no output, a failure leaves one line for the next command.
pub fn background(mode: &str) {
    let mode = match UpdateMode::parse(mode) {
        Some(m @ (UpdateMode::Download | UpdateMode::Install)) => m,
        _ => return,
    };
    if std::env::var_os("CI").is_some() {
        return;
    }
    let Ok(m) = fetch_manifest(MANUAL_TIMEOUT) else {
        return;
    }; // no network or no valid manifest: try again later
    background_update(&m.version, current_package(), leave_line, || {
        background_inner(mode, &m)
    });
}

fn background_update(
    version: &str,
    package: Option<Owner>,
    notify: impl FnOnce(&str),
    prepare: impl FnOnce() -> Result<(), Error>,
) {
    if let Some((who, cmd)) = package {
        if is_newer(version) {
            notify(&package_notice(who, &cmd, Some(version)));
        }
        return;
    }
    if let Err(e) = prepare() {
        notify(&format!(
            "Butler {version} could not be prepared in the background: {e}. Run `butler update`."
        ));
    }
}

fn background_inner(mode: UpdateMode, m: &Manifest) -> Result<(), Error> {
    let dir = butler_core::update_dir("butler")?;
    // One background process at a time: a second one stops here, without a line, so it cannot delete the files of the
    // first (its `.part` files, a kept download).
    let Ok(_one) = UpdateLock::take_at(dir.join("background.lock")) else {
        return Ok(());
    };
    if !is_newer(&m.version) {
        clear_kept(&dir, None);
        return Ok(());
    }
    clear_kept(&dir, Some(&m.version));
    let exe = std::env::current_exe().map_err(|e| Error::User(e.to_string()))?;
    let v = &m.version;
    // Scoop and winget keep their own record: they are only told about it.
    if let Some((_, cmd)) = managed_by(&exe) {
        leave_line(&format!("Butler {v} is available. Update it with `{cmd}`."));
        return Ok(());
    }
    if let Some(how) = package_how(&exe, v) {
        leave_line(&format!(
            "Butler {v} is available. This copy belongs to the package manager: {how}."
        ));
        return Ok(());
    }
    require_https(&m.url)?;
    let pk = pubkey()?;
    let have = kept_bytes(&dir, m, &pk);
    let bytes = match have {
        Some(b) => b,
        None => {
            let b = get(&m.url, Duration::from_secs(600), MAX_EXE)?;
            verify(&pk, &b, m)?; // after the download
            keep_download(&dir, m, &b)?;
            b
        }
    };
    // A copy that this user cannot write (Program Files) is never changed without the administrator question.
    if mode == UpdateMode::Download || needs_admin(&exe) || write_problem(&exe).is_some() {
        leave_line(&format!(
            "Butler {v} is downloaded. Run `butler update` to install it{}.",
            if mode == UpdateMode::Install {
                " (Windows asks for administrator rights)"
            } else {
                ""
            }
        ));
        return Ok(());
    }
    let Ok(_lock) = UpdateLock::take(&exe) else {
        return Ok(());
    }; // another update is running
    drop(bytes);
    // Checked once more, directly before the installation; `replace_exe` then checks the staged copy from its open handle.
    let bytes = kept_bytes(&dir, m, &pk)
        .ok_or_else(|| Error::User("the kept update no longer checks out".into()))?;
    replace_exe(&pk, m, &exe, &bytes)?;
    crate::winenv::set_uninstall_version(&exe, v);
    clear_kept(&dir, None);
    leave_line(&format!("Butler was updated from {CURRENT} to {v}."));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_restore_quotes_both_paths() {
        assert_eq!(
            sh_restore_hint(Path::new("/a b/c'd"), Path::new("/e'f/g h")),
            r"cp '/a b/c'\''d' '/e'\''f/g h'"
        );
    }
    use minisign::{KeyAlgorithm, KeyPair};

    /// Base64 of the .sig text for `data`, as the manifest and the release files carry it.
    fn sign(kp: &KeyPair, data: &[u8]) -> String {
        let sig =
            minisign::sign(Some(&kp.pk), &kp.sk, std::io::Cursor::new(data), None, None).unwrap();
        STANDARD.encode(sig.into_string())
    }

    fn key() -> (KeyPair, PublicKey) {
        let kp = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
        let pk = PublicKey::decode(&kp.pk.to_box().unwrap().into_string()).unwrap();
        (kp, pk)
    }

    /// A manifest JSON with a valid manifest signature for `version` and `sha`.
    fn manifest_json(kp: &KeyPair, version: &str, sha: &str, exe_sig: &str) -> Vec<u8> {
        let msig = sign(kp, format!("{}\n{version}\n{sha}\n", product()).as_bytes());
        wrap_entry(
            json!({"version": version, "url": "https://example.invalid/butler.exe",
               "sha256": sha, "signature": exe_sig, "manifest_signature": msig}),
        )
        .to_string()
        .into_bytes()
    }

    fn exe_manifest(kp: &KeyPair, exe: &[u8]) -> Manifest {
        let sha = sha256_hex(exe);
        Manifest {
            version: "9.9.9".into(),
            url: String::new(),
            signature: sign(kp, exe),
            manifest_signature: sign(kp, format!("{}\n9.9.9\n{sha}\n", product()).as_bytes()),
            sha256: sha,
        }
    }

    #[test]
    fn newer_versions_only() {
        assert!(is_newer("9.0.0"));
        assert!(is_newer("1.10.0"));
        assert!(!is_newer(CURRENT));
        assert!(!is_newer("1.0.9"));
        assert!(!is_newer("not-a-version"));
    }

    #[test]
    fn verify_accepts_matching_signed_file() {
        let (kp, pk) = key();
        let m = exe_manifest(&kp, b"new exe");
        assert!(verify(&pk, b"new exe", &m).is_ok());
    }

    #[test]
    fn verify_refuses_tampered_file() {
        let (kp, pk) = key();
        let m = exe_manifest(&kp, b"new exe");
        assert!(verify(&pk, b"tampered", &m).is_err());
    }

    #[test]
    fn verify_refuses_wrong_sha256() {
        let (kp, pk) = key();
        let mut m = exe_manifest(&kp, b"new exe");
        m.sha256 = "00".repeat(32);
        assert!(verify(&pk, b"new exe", &m).is_err());
    }

    #[test]
    fn verify_refuses_other_key() {
        let (kp, _) = key();
        let (_, other) = key();
        let m = exe_manifest(&kp, b"new exe");
        assert!(verify(&other, b"new exe", &m).is_err());
    }

    #[test]
    fn load_manifest_accepts_signed_manifest() {
        let (kp, pk) = key();
        let bytes = manifest_json(&kp, "9.9.9", &"ab".repeat(32), "");
        let m = load_manifest(&bytes, &pk).unwrap();
        assert_eq!(m.version, "9.9.9");
    }

    #[test]
    fn load_manifest_refuses_forged_version() {
        // A genuine exe signature does not help: the version it is listed under is signed too.
        let (kp, pk) = key();
        let exe = b"new exe";
        let sha = sha256_hex(exe);
        let exe_sig = sign(&kp, exe);
        let genuine = manifest_json(&kp, "1.1.0", &sha, &exe_sig);
        let forged = String::from_utf8(genuine)
            .unwrap()
            .replace("\"1.1.0\"", "\"9.9.9\"")
            .into_bytes();
        assert!(load_manifest(&forged, &pk).is_err());
    }

    #[test]
    fn load_manifest_refuses_unsigned_manifest() {
        let (_, pk) = key();
        let entry = json!({"version":"9.9.9","url":"https://x/butler.exe","sha256":"00","signature":"","manifest_signature":""});
        assert!(load_manifest(wrap_entry(entry).to_string().as_bytes(), &pk).is_err());
    }

    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    #[test]
    fn linux_reads_only_its_own_entry() {
        let (kp, pk) = key();
        // Only the Windows entry at the top: no entry for this system, said clearly.
        let sha = "ab".repeat(32);
        let msig = sign(&kp, format!("butler\n9.9.9\n{sha}\n").as_bytes());
        let win_only = json!({"version":"9.9.9","url":"https://x/b.exe","sha256":sha,"signature":"","manifest_signature":msig});
        let err = load_manifest(win_only.to_string().as_bytes(), &pk)
            .err()
            .expect("no entry")
            .to_string();
        assert!(
            err.contains("no Butler for this system (linux-x64)"),
            "{err}"
        );
        // A Windows signature copied into the Linux entry does not verify (the product name is signed).
        let forged = json!({"platforms": {"linux-x64": win_only}});
        assert!(load_manifest(forged.to_string().as_bytes(), &pk).is_err());
        // The right entry, beside the Windows one, is read.
        let good = manifest_json(&kp, "9.9.9", &sha, "");
        let mut both: Value = serde_json::from_slice(&good).unwrap();
        both["version"] = json!("1.0.0"); // top-level (Windows) fields are ignored here
        assert_eq!(
            load_manifest(both.to_string().as_bytes(), &pk)
                .unwrap()
                .version,
            "9.9.9"
        );
    }

    #[cfg(unix)]
    #[test]
    fn swap_keeps_mode_and_a_link_to_the_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("butler");
        std::fs::write(&exe, "old").unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o4755)).unwrap();
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&exe, &link).unwrap();
        let (staged, f) = stage(&exe, STAGED, b"new").unwrap();
        assert_eq!(f.metadata().unwrap().permissions().mode() & 0o7777, 0o700);
        drop(f);
        swap_in(&staged, &exe).unwrap();
        assert_eq!(std::fs::read(&link).unwrap(), b"new");
        assert!(std::fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        let mode = std::fs::metadata(&exe).unwrap().permissions().mode() & 0o7777;
        assert_eq!(mode, 0o755, "the setuid bit must be gone");
        assert!(!staged.exists());
    }

    #[cfg(unix)]
    #[test]
    fn disk_full_error_says_what_to_do() {
        let full = std::io::Error::from_raw_os_error(28);
        assert!(space_hint(&full).contains("free some space"));
        assert_eq!(space_hint(&std::io::Error::from_raw_os_error(13)), "");
    }

    #[cfg(not(feature = "test-hooks"))]
    #[test]
    fn plain_http_is_refused_outside_test_hooks() {
        assert!(require_https("http://127.0.0.1:1/butler.json").is_err());
        assert!(require_https("https://example.invalid/butler.json").is_ok());
    }

    #[test]
    fn notice_wait_is_three_seconds() {
        // SPEC-003 NFR-2: the integration test measures against this constant.
        assert_eq!(NOTICE_WAIT, Duration::from_secs(3));
    }

    const APT_UPGRADE: &str = "sudo apt update && sudo apt install --only-upgrade butler";

    fn apt() -> Option<Owner> {
        Some(("apt", APT_UPGRADE.into()))
    }

    #[test]
    fn system_package_filter_preserves_windows_overrides() {
        for who in ["apt", "dnf", "zypper", "rpm", "winget", "Scoop"] {
            assert_eq!(
                system_package(Some((who, String::new()))).is_some(),
                !matches!(who, "winget" | "Scoop")
            );
        }
        assert!(system_package(None).is_none());
    }

    #[test]
    fn run_inner_package_stops_even_with_force() {
        let (kp, _) = key();
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("butler");
        std::fs::write(&exe, b"packaged").unwrap();
        for (who, command) in [
            ("apt", APT_UPGRADE),
            ("dnf", "sudo dnf upgrade butler"),
            ("zypper", "sudo zypper refresh && sudo zypper update butler"),
        ] {
            for (check, yes, force) in [
                (false, false, false),
                (true, false, false),
                (false, true, true),
                (true, true, true),
            ] {
                let (info, text) = run_inner(
                    false,
                    check,
                    yes,
                    force,
                    false,
                    Ok(exe_manifest(&kp, b"new")),
                    || (Ok(exe.clone()), Some((who, command.into()))),
                )
                .unwrap();
                assert_eq!(info["installed"], false);
                assert_eq!(info["managed_by"], who);
                assert_eq!(info["command"], command);
                assert_eq!(info["update_available"], true);
                assert!(text.contains("Butler 9.9.9 is available"), "{text}");
                assert!(text.contains(&format!("package manager ({who})")), "{text}");
                assert!(text.contains(&format!("`{command}`")), "{text}");
                assert!(text.contains(RELEASES) && !text.contains("butler update"));
                assert_eq!(std::fs::read(&exe).unwrap(), b"packaged");
            }
        }
    }

    #[test]
    fn current_standalone_does_not_need_a_resolved_path() {
        let (kp, _) = key();
        let mut m = exe_manifest(&kp, b"");
        m.version = CURRENT.into();
        let (info, _) = run_inner(false, false, false, false, false, Ok(m), || {
            (Err(std::io::Error::other("missing path")), None)
        })
        .unwrap();
        assert_eq!(info["update_available"], false);
    }

    #[test]
    fn package_reports_failed_fetch_without_installing() {
        let (info, text) = run_inner(
            false,
            false,
            true,
            true,
            false,
            Err(Error::User("offline".into())),
            || (Ok(PathBuf::from("/usr/bin/butler")), apt()),
        )
        .unwrap();
        assert_eq!(info.get("latest"), Some(&Value::Null));
        assert_eq!(info["installed"], false);
        assert_eq!(info["command"], APT_UPGRADE);
        assert!(text.contains(APT_UPGRADE));
        assert!(text.contains("Could not check") && text.contains(RELEASES));
    }

    #[test]
    fn standalone_upgrade_requires_a_resolved_path() {
        let (kp, _) = key();
        let err = run_inner(
            false,
            false,
            true,
            false,
            false,
            Ok(exe_manifest(&kp, b"")),
            || (Err(std::io::Error::other("missing path")), None),
        )
        .unwrap_err();
        assert!(err.to_string().contains("cannot find this program"));
    }

    #[test]
    fn standalone_check_reports_newer_version_without_a_resolved_path() {
        let (kp, _) = key();
        for (json, check) in [(false, true), (true, false)] {
            let (info, _) = run_inner(
                json,
                check,
                false,
                false,
                false,
                Ok(exe_manifest(&kp, b"")),
                || (Err(std::io::Error::other("missing path")), None),
            )
            .unwrap();
            assert_eq!(info["latest"], "9.9.9");
            assert_eq!(info["update_available"], true);
            assert_eq!(info["installed"], false);
        }
    }

    #[test]
    fn auto_notice_uses_package_guidance() {
        let text = auto_notice("9.9.9", apt());
        assert!(text.contains("sudo apt update") && !text.contains("butler update"));
        assert!(auto_notice("9.9.9", None).contains("`butler update`"));
        let unknown = auto_notice("9.9.9", Some(("rpm", String::new())));
        assert!(unknown.contains(RELEASES) && !unknown.contains('`'));
    }

    #[test]
    fn say_pending_skips_stale_self_update_offer() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        std::fs::write(
            &path,
            json!({"message":"Run `butler update`.","shown":false}).to_string(),
        )
        .unwrap();
        say_pending(&path, apt);
        assert_eq!(read_state(&path)["shown"], false);
        say_pending(&path, || None);
        assert_eq!(read_state(&path)["shown"], true);
    }

    #[test]
    fn background_skips_preparation_for_packages() {
        let mut line = String::new();
        background_update(
            "9.9.9",
            apt(),
            |s| line.push_str(s),
            || panic!("unexpected download"),
        );
        assert!(line.contains("sudo apt update"));
        background_update(
            CURRENT,
            apt(),
            |_| panic!("no update"),
            || panic!("unexpected download"),
        );
    }

    #[test]
    fn package_notices_never_offer_self_update() {
        for latest in [Some("999.0.0"), Some(CURRENT), None] {
            let text = package_notice("dnf", "sudo dnf upgrade butler", latest);
            assert!(text.contains("package manager (dnf)"));
            assert!(text.contains("sudo dnf upgrade butler"));
            assert!(text.contains(RELEASES));
            assert!(!text.contains("butler update"));
            assert_eq!(
                text.contains("999.0.0 is available"),
                latest == Some("999.0.0")
            );
        }
    }

    #[test]
    fn scoop_and_winget_folders_are_recognised_by_path() {
        let name = |p: &str| managed_by(Path::new(p)).map(|m| m.1);
        assert_eq!(
            name(r"C:\Users\a\scoop\apps\butler\current\butler.exe"),
            Some("scoop update butler".to_string())
        );
        assert_eq!(
            name(r"C:\Users\a\AppData\Local\Microsoft\WinGet\Packages\MK.Butler_x\butler.exe"),
            Some("winget upgrade MK.Butler".to_string())
        );
        assert_eq!(
            name(r"C:\Program Files\WinGet\Packages\MK.Butler_x\butler.exe"),
            Some("winget upgrade MK.Butler".to_string())
        );
        assert_eq!(
            name(r"C:\Program Files\WinGet\Links\butler.exe"),
            Some("winget upgrade MK.Butler".to_string())
        );
        for other in [
            r"C:\tools\winget\butler.exe",
            r"D:\WinGet\Packages\butler.exe",
            r"C:\Users\a\AppData\Local\Microsoft\WinGet\State\butler.exe",
            r"C:\Users\a\winget\links\butler.exe",
        ] {
            assert_eq!(name(other), None, "{other}");
        }
        assert_eq!(name("/home/a/.local/bin/butler"), None);
        assert_eq!(name(r"C:\tools\butler.exe"), None);
    }

    #[test]
    fn a_second_lock_is_refused_until_the_first_is_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("butler.exe");
        let a = UpdateLock::take(&exe).unwrap();
        let err = UpdateLock::take(&exe)
            .err()
            .expect("second lock")
            .to_string();
        assert!(err.contains("another `butler update` is running"), "{err}");
        drop(a);
        assert!(!dir.path().join(LOCK).exists());
        drop(UpdateLock::take(&exe).unwrap());
    }

    #[test]
    fn a_folder_at_the_lock_path_is_refused_and_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("butler.exe");
        std::fs::create_dir(dir.path().join(LOCK)).unwrap();
        let err = UpdateLock::take(&exe).err().expect("refused").to_string();
        assert!(err.contains("is a folder"), "{err}");
        assert!(dir.path().join(LOCK).is_dir());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_at_the_lock_path_is_refused_and_not_followed() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("butler.exe");
        let target = dir.path().join("elsewhere");
        std::fs::write(&target, "keep").unwrap();
        std::os::unix::fs::symlink(&target, dir.path().join(LOCK)).unwrap();
        let err = UpdateLock::take(&exe).err().expect("refused").to_string();
        assert!(err.contains("is a link"), "{err}");
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "keep");
    }

    #[test]
    fn a_lock_file_left_by_a_dead_process_is_taken_over() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("butler.exe");
        std::fs::write(dir.path().join(LOCK), "999999\n").unwrap();
        drop(UpdateLock::take(&exe).expect("stale lock"));
        assert!(!dir.path().join(LOCK).exists());
    }

    #[test]
    fn embedded_key_parses() {
        assert!(pubkey().is_ok());
    }
}
