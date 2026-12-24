//! Check for a newer Butler and replace this exe with it (SPEC-003 FR-4, FR-5, FR-7).
//! The manifest format and the signed text are described in docs/RELEASING.md ("CLI manifest").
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
    /// The exact text that `manifest_signature` signs: "butler\n<version>\n<sha256>\n".
    fn signed_text(&self) -> String {
        format!("butler\n{}\n{}\n", self.version, self.sha256)
    }

    /// The manifest as it was read, to keep beside a downloaded file; `load_manifest` checks it again when it is used.
    fn to_json(&self) -> String {
        json!({"version": self.version, "url": self.url, "sha256": self.sha256,
               "signature": self.signature, "manifest_signature": self.manifest_signature})
        .to_string()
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
    // https_only also covers redirects, so an https -> http redirect is refused.
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .https_only(!cfg!(feature = "test-hooks"))
        .build()
        .into();
    let mut resp = agent
        .get(url)
        .call()
        .map_err(|e| Error::User(format!("cannot reach {url}: {e}; check the connection")))?;
    resp.body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|e| Error::User(format!("download failed: {e}")))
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
    let field = |k: &str| {
        v[k].as_str()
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
    format!("{prefix}{}-{nanos}.exe", std::process::id())
}

const STAGED: &str = ".butler-update-";
const BACKUP: &str = ".butler-backup-";

/// A new file beside `exe` holding `bytes`, flushed. On Windows other programs may read it while the
/// returned handle is open but cannot change, rename or delete it, so what was checked is what is moved.
fn stage(exe: &Path, prefix: &str, bytes: &[u8]) -> Result<(PathBuf, std::fs::File), Error> {
    let path = exe.with_file_name(unique_name(prefix));
    let mut o = std::fs::OpenOptions::new();
    o.read(true).write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o755); // the backup must be startable
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut o, 1); // FILE_SHARE_READ
    let mut f = o
        .open(&path)
        .map_err(|e| Error::User(format!("cannot create {}: {e}", path.display())))?;
    if let Err(e) = f.write_all(bytes).and_then(|_| f.sync_all()) {
        drop(f);
        let _ = std::fs::remove_file(&path);
        return Err(Error::User(format!("cannot write {}: {e}", path.display())));
    }
    Ok((path, f))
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
            && n.ends_with(".exe")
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

/// Scoop and winget keep their own record of what is installed, so a program they placed is updated by
/// them: (name, command), found by the folder the exe is in.
fn managed_by(exe: &Path) -> Option<(&'static str, String)> {
    butler_core::update_managed_by(exe, "butler")
}

fn restore_hint(backup: &Path, exe: &Path) -> String {
    if cfg!(windows) {
        format!("copy /Y \"{}\" \"{}\"", backup.display(), exe.display())
    } else {
        format!("cp \"{}\" \"{}\"", backup.display(), exe.display())
    }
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
    #[cfg(unix)]
    let old_perms = std::fs::metadata(exe).map(|m| m.permissions()).ok();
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
                std::fs::write(exe, &b)
            })?;
            // A file made anew has the default mode: give back the executable bit of the original.
            #[cfg(unix)]
            if let Some(p) = &old_perms {
                std::fs::set_permissions(exe, p.clone())?;
            }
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
    let probe = exe.with_file_name(unique_name(".butler-write-test-"));
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(f) => {
            drop(f);
            let _ = std::fs::remove_file(&probe);
            false
        }
        Err(e) => cfg!(windows) && e.kind() == std::io::ErrorKind::PermissionDenied,
    }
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
    let r = run_inner(json, check, yes, force, elevated);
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
) -> Result<(Value, String), Error> {
    let m = fetch_manifest(MANUAL_TIMEOUT)?;
    if !is_newer(&m.version) {
        if let Some(d) = butler_core::update_dir_existing("butler") {
            clear_kept(&d, None); // a kept file of an older version goes
        }
        let info = json!({"current": CURRENT, "latest": m.version, "update_available": false, "installed": false});
        return Ok((info, format!("Butler {CURRENT} is up to date.")));
    }
    let mut info = json!({"current": CURRENT, "latest": m.version, "update_available": true, "installed": false});
    if check || (json && !yes) {
        let text = format!(
            "Butler {} is available (you have {CURRENT}). Run `butler update` to install it.",
            m.version
        );
        return Ok((info, text));
    }
    let exe = std::env::current_exe()
        .map_err(|e| Error::User(format!("cannot find this program: {e}")))?;
    if let (Some((who, cmd)), false) = (managed_by(&exe), force) {
        return Err(Error::User(format!(
            "this Butler was installed by {who} ({}); update it with `{cmd}` so {who} keeps track of it. \
             To replace the file here anyway, run `butler update --force`",
            exe.display()
        )));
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
pub fn start_auto_check(skip: bool, repo: Option<&Path>) -> Option<Receiver<Option<String>>> {
    if skip || std::env::var_os("CI").is_some() {
        return None;
    }
    match butler_core::update_mode(auto_check_value(repo).as_deref()) {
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
            .map(|m| m.version);
        let _ = tx.send(found);
    });
    Some(rx)
}

/// Prints the notice if the check found a newer version within the wait limit.
pub fn finish_auto_check(rx: Option<Receiver<Option<String>>>, skip: bool) {
    if let Some(Ok(Some(v))) = rx.map(|r| r.recv_timeout(NOTICE_WAIT)) {
        eprintln!("Butler {v} is available. Run `butler update`.");
    }
    if !skip && std::env::var_os("CI").is_none() {
        say_pending();
    }
}

fn auto_check_value(repo: Option<&Path>) -> Option<String> {
    let key = "update.auto_check";
    match butler_core::Repo::discover(repo.unwrap_or(Path::new("."))) {
        Ok(r) => r.config_get(key).ok().flatten(),
        Err(_) => butler_core::user_config_get(key).ok().flatten(),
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
fn say_pending() {
    let Some(path) = state_file(false) else {
        return;
    };
    let mut st = read_state(&path);
    let Some(line) = st["message"]
        .as_str()
        .filter(|_| st["shown"] == json!(false))
    else {
        return;
    };
    eprintln!("{line}");
    st["shown"] = json!(true);
    let _ = std::fs::write(&path, st.to_string());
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
        format!("butler-{version}.exe"),
        format!("butler-{version}.json"),
    )
}

/// Removes kept downloads, except those of version `keep`. (Older versions, and everything when up to date.)
fn clear_kept(dir: &Path, keep: Option<&str>) {
    let keep = keep.map(kept_names);
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        let ours = n.starts_with("butler-")
            && (n.ends_with(".exe") || n.ends_with(".json") || n.ends_with(".part"));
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
    if let Err(e) = background_inner(mode, &m) {
        leave_line(&format!(
            "Butler {} could not be prepared in the background: {e}. Run `butler update`.",
            m.version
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
    if mode == UpdateMode::Download || needs_admin(&exe) {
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
        let msig = sign(kp, format!("butler\n{version}\n{sha}\n").as_bytes());
        json!({"version": version, "url": "https://example.invalid/butler.exe",
               "sha256": sha, "signature": exe_sig, "manifest_signature": msig})
        .to_string()
        .into_bytes()
    }

    fn exe_manifest(kp: &KeyPair, exe: &[u8]) -> Manifest {
        let sha = sha256_hex(exe);
        Manifest {
            version: "9.9.9".into(),
            url: String::new(),
            signature: sign(kp, exe),
            manifest_signature: sign(kp, format!("butler\n9.9.9\n{sha}\n").as_bytes()),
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
        let bytes = br#"{"version":"9.9.9","url":"https://x/butler.exe","sha256":"00","signature":"","manifest_signature":""}"#;
        assert!(load_manifest(bytes, &pk).is_err());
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
