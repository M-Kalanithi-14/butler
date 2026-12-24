//! The Alfred update kept for the next start or for the close (history-tools FR-27). The file lies in the user's own
//! config folder (`butler_core::update_dir`); beside it is a note with its version and SHA-256. The SHA-256 note finds
//! accidents only (a cut or damaged file), it protects against nobody who can write that folder. The protection is the
//! signature: the updater plug-in checks it on the download and again in `Update::install`, directly before the
//! installer starts. Here it is also checked that the version is newer than this program (no downgrade).
use sha2::{Digest, Sha256};
use std::path::Path;

fn hex(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}

fn parse(v: &str) -> Option<[u64; 3]> {
    let mut it = v.split('.').map(|p| p.parse::<u64>().ok());
    let r = [it.next()??, it.next()??, it.next()??];
    it.next().is_none().then_some(r)
}

/// True when `version` is newer than `current`.
pub fn is_newer(version: &str, current: &str) -> bool {
    matches!((parse(version), parse(current)), (Some(a), Some(b)) if a > b)
}

fn names(version: &str) -> (String, String) {
    (
        format!("alfred-{version}.bin"),
        format!("alfred-{version}.json"),
    )
}

/// Removes kept files, except those of `keep`.
pub fn clear(dir: &Path, keep: Option<&str>) {
    let keep = keep.map(names);
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        let ours = n.starts_with("alfred-")
            && (n.ends_with(".bin") || n.ends_with(".json") || n.ends_with(".part"));
        if ours && !keep.as_ref().is_some_and(|(a, b)| n == *a || n == *b) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Keeps `bytes` as the download of `version`. Older kept files go. Written under a temporary name, then renamed.
pub fn keep(dir: &Path, version: &str, bytes: &[u8]) -> Result<(), String> {
    clear(dir, Some(version));
    let (bin, note) = names(version);
    let note_text = serde_json::json!({"version": version, "sha256": hex(bytes)}).to_string();
    for (name, data) in [(bin, bytes), (note, note_text.as_bytes())] {
        let part = dir.join(format!("{name}.part"));
        let _ = std::fs::remove_file(&part); // a planted link is removed, not followed
                                             // create_new: if a link or a file appears again at that name, nothing is written through it
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&part)
            .and_then(|mut f| std::io::Write::write_all(&mut f, data).and_then(|()| f.sync_all()))
            .and_then(|()| std::fs::rename(&part, dir.join(&name)))
            .map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    Ok(())
}

/// The kept file of `version`, read and checked now: the note names this version, the file matches its SHA-256, and
/// the version is newer than `current`. A file that fails is removed.
pub fn load(dir: &Path, version: &str, current: &str) -> Option<Vec<u8>> {
    let (bin, note) = names(version);
    if !dir.join(&bin).is_file() {
        return None;
    }
    let ok = (|| {
        let n: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join(&note)).ok()?).ok()?;
        let bytes = std::fs::read(dir.join(&bin)).ok()?;
        (n["version"] == version
            && n["sha256"] == hex(&bytes).as_str()
            && is_newer(version, current))
        .then_some(bytes)
    })();
    if ok.is_none() {
        clear(dir, None);
    }
    ok
}

/// The version of the kept update that is newer than `current`, if one is kept and still checks out.
pub fn ready(dir: &Path, current: &str) -> Option<String> {
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if let Some(v) = n
            .strip_prefix("alfred-")
            .and_then(|r| r.strip_suffix(".bin"))
        {
            return load(dir, v, current).map(|_| v.to_string());
        }
    }
    None
}

const DONE: &str = "installed.txt";
const FAILED: &str = "failed.txt";

/// What the note written before an installation says at the next start.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// This program is the version that was noted: the update worked.
    Updated(String),
    /// The program is another version: the installer failed or was cancelled.
    NotInstalled(String),
}

/// The decision at the next start: `noted` is the version in the note, `current` the running version.
/// The same version: updated. A newer one (updated by hand since) or a note that cannot be read: nothing to say.
/// An older one: not installed.
pub fn decide(noted: &str, current: &str) -> Option<Outcome> {
    let v = noted.trim().to_string();
    match (parse(&v)?, parse(current)?) {
        (n, c) if n == c => Some(Outcome::Updated(v)),
        (n, c) if n > c => Some(Outcome::NotInstalled(v)),
        _ => None,
    }
}

/// True when the installation of `version` failed before: it is not started again by itself.
pub fn failed_before(dir: &Path, version: &str) -> bool {
    std::fs::read_to_string(dir.join(FAILED)).is_ok_and(|v| v.trim() == version)
}

/// The user asked again ("Try now", "Check now"): the version may be tried again by itself.
pub fn clear_failed(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(FAILED));
}

/// Written just before the installation starts: the next start says that Alfred was updated.
pub fn mark_installing(dir: &Path, version: &str) {
    let _ = std::fs::write(dir.join(DONE), version);
}

/// The installation did not start after all.
pub fn clear_installing(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(DONE));
}

/// Said once at a start: the note is removed. A failed installation is remembered (`failed_before`), so the same
/// version is not tried again by itself; a newer version, and "Check now", start afresh.
pub fn take_installed(dir: &Path, current: &str) -> Option<Outcome> {
    // an old failure of this version or an older one (the program was updated by hand since) is forgotten
    if let Ok(f) = std::fs::read_to_string(dir.join(FAILED)) {
        if !matches!((parse(f.trim()), parse(current)), (Some(f), Some(c)) if f > c) {
            clear_failed(dir);
        }
    }
    let v = std::fs::read_to_string(dir.join(DONE)).ok()?;
    let _ = std::fs::remove_file(dir.join(DONE));
    let o = decide(&v, current)?;
    if let Outcome::NotInstalled(n) = &o {
        let _ = std::fs::write(dir.join(FAILED), n);
    }
    Some(o)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kept_file_is_used_only_while_it_is_the_one_downloaded_and_newer() {
        let d = tempfile::tempdir().unwrap();
        keep(d.path(), "9.9.9", b"new alfred").unwrap();
        assert_eq!(load(d.path(), "9.9.9", "1.2.1").unwrap(), b"new alfred");
        assert_eq!(ready(d.path(), "1.2.1").as_deref(), Some("9.9.9"));
        // not newer than this program: refused (no downgrade) and removed
        assert!(load(d.path(), "9.9.9", "9.9.9").is_none());
        assert!(!d.path().join("alfred-9.9.9.bin").exists());
        // changed after the download
        keep(d.path(), "9.9.9", b"new alfred").unwrap();
        std::fs::write(d.path().join("alfred-9.9.9.bin"), b"changed").unwrap();
        assert!(load(d.path(), "9.9.9", "1.2.1").is_none());
        // cut short
        keep(d.path(), "9.9.9", b"new alfred").unwrap();
        std::fs::write(d.path().join("alfred-9.9.9.bin"), b"new alf").unwrap();
        assert!(load(d.path(), "9.9.9", "1.2.1").is_none());
        assert!(ready(d.path(), "1.2.1").is_none());
    }

    #[test]
    fn an_older_kept_file_goes_when_a_newer_one_is_kept() {
        let d = tempfile::tempdir().unwrap();
        keep(d.path(), "2.0.0", b"a").unwrap();
        keep(d.path(), "3.0.0", b"b").unwrap();
        assert!(!d.path().join("alfred-2.0.0.bin").exists());
        assert!(d.path().join("alfred-3.0.0.bin").exists());
    }

    #[test]
    fn the_installed_note_is_read_once_and_a_failure_is_not_tried_again_by_itself() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(
            decide("1.3.0\n", "1.3.0"),
            Some(Outcome::Updated("1.3.0".into()))
        );
        assert_eq!(
            decide("1.3.0", "1.2.1"),
            Some(Outcome::NotInstalled("1.3.0".into()))
        );
        assert_eq!(decide("1.3.0", "1.4.0"), None, "updated by hand since");
        assert_eq!(decide("gibberish", "1.4.0"), None);
        mark_installing(d.path(), "1.3.0");
        assert_eq!(
            take_installed(d.path(), "1.3.0"),
            Some(Outcome::Updated("1.3.0".into()))
        );
        assert!(take_installed(d.path(), "1.3.0").is_none());
        assert!(!failed_before(d.path(), "1.3.0"));
        // the installer failed or was cancelled: the running program is still the old one
        mark_installing(d.path(), "1.3.0");
        assert_eq!(
            take_installed(d.path(), "1.2.1"),
            Some(Outcome::NotInstalled("1.3.0".into()))
        );
        assert!(!d.path().join(DONE).exists(), "the note is said once");
        assert!(
            failed_before(d.path(), "1.3.0"),
            "the same version is tried again by itself"
        );
        assert!(
            !failed_before(d.path(), "1.4.0"),
            "a newer version starts afresh"
        );
        clear_failed(d.path());
        assert!(
            !failed_before(d.path(), "1.3.0"),
            "Try now / Check now start afresh"
        );
    }

    #[test]
    fn an_update_by_hand_or_an_unreadable_note_says_nothing_and_leaves_no_failure() {
        let d = tempfile::tempdir().unwrap();
        mark_installing(d.path(), "1.3.0");
        assert_eq!(take_installed(d.path(), "1.4.0"), None);
        assert!(!d.path().join(DONE).exists() && !d.path().join(FAILED).exists());
        mark_installing(d.path(), "not a version\u{0}");
        assert_eq!(take_installed(d.path(), "1.4.0"), None);
        assert!(!d.path().join(DONE).exists() && !d.path().join(FAILED).exists());
        // an old failure goes when the running version is the same or newer, stays while it is older
        std::fs::write(d.path().join(FAILED), "1.3.0").unwrap();
        assert_eq!(take_installed(d.path(), "1.2.1"), None);
        assert!(failed_before(d.path(), "1.3.0"));
        assert_eq!(take_installed(d.path(), "1.3.0"), None);
        assert!(!d.path().join(FAILED).exists());
        std::fs::write(d.path().join(FAILED), "1.3.0").unwrap();
        take_installed(d.path(), "1.4.0");
        assert!(!d.path().join(FAILED).exists());
    }
}
