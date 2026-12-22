//! Check for a newer Butler and replace this exe with it (SPEC-003 FR-4, FR-5, FR-7).
//! The manifest format and the signed text are described in docs/RELEASING.md ("CLI manifest").
use base64::{engine::general_purpose::STANDARD, Engine};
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

/// Writes the verified bytes beside this exe under a fresh name. The file is removed again on any error.
fn stage(exe: &Path, bytes: &[u8]) -> Result<PathBuf, Error> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let path = exe.with_file_name(format!(".butler-update-{}-{nanos}.exe", std::process::id()));
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|e| Error::User(format!("cannot create {}: {e}", path.display())))?;
    if let Err(e) = f.write_all(bytes).and_then(|_| f.sync_all()) {
        drop(f);
        let _ = std::fs::remove_file(&path);
        return Err(Error::User(format!("cannot write {}: {e}", path.display())));
    }
    Ok(path)
}

fn confirm(question: &str) -> bool {
    eprint!("{question}");
    let _ = std::io::stderr().flush();
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
    matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

/// `butler update`: report (`check`), or download, verify and replace this exe.
pub fn run(json: bool, check: bool, yes: bool) -> Result<(Value, String), Error> {
    let m = fetch_manifest(MANUAL_TIMEOUT)?;
    if !is_newer(&m.version) {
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
    if !yes && !confirm(&format!("Install Butler {}? [y/N] ", m.version)) {
        return Ok((info, "Not installed.".into()));
    }
    require_https(&m.url)?;
    let bytes = get(&m.url, Duration::from_secs(600), MAX_EXE)?;
    verify(&pubkey()?, &bytes, &m)?;
    let exe = std::env::current_exe()
        .map_err(|e| Error::User(format!("cannot find this program: {e}")))?;
    let staged = stage(&exe, &bytes)?;
    let res = self_replace::self_replace(&staged);
    let _ = std::fs::remove_file(&staged);
    res.map_err(|e| Error::User(format!("cannot replace {}: {e}", exe.display())))?;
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
    if skip || std::env::var_os("CI").is_some() || !auto_check_enabled(repo) {
        return None;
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
pub fn finish_auto_check(rx: Option<Receiver<Option<String>>>) {
    if let Some(Ok(Some(v))) = rx.map(|r| r.recv_timeout(NOTICE_WAIT)) {
        eprintln!("Butler {v} is available. Run `butler update`.");
    }
}

fn auto_check_enabled(repo: Option<&Path>) -> bool {
    let key = "update.auto_check";
    let value = match butler_core::Repo::discover(repo.unwrap_or(Path::new("."))) {
        Ok(r) => r.config_get(key).ok().flatten(),
        Err(_) => butler_core::user_config_get(key).ok().flatten(),
    };
    value.as_deref() != Some("false")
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
    fn embedded_key_parses() {
        assert!(pubkey().is_ok());
    }
}
