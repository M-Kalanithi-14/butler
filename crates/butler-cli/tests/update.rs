//! `butler update` and the automatic check (SPEC-003 AC-1, AC-2, AC-3). Needs the test-hooks build:
//! `cargo test -p butler-cli --features test-hooks`. No internet: a local HTTP server serves the
//! manifest and files, and the signing key is a throw-away key made in the test.
#![cfg(feature = "test-hooks")]
use base64::{engine::general_purpose::STANDARD, Engine};
use minisign::{KeyAlgorithm, KeyPair};
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const NEWER: &str = "9.9.9";
const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// Serves `routes` (path -> body) on 127.0.0.1; every answer waits `delay`. Returns the base URL.
/// `make` gets the base URL first, so a manifest can point at its own files.
fn server(delay: Duration, make: impl FnOnce(&str) -> Vec<(String, Vec<u8>)>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let routes = make(&base);
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let path = String::from_utf8_lossy(&buf[..n])
                .split_whitespace()
                .nth(1)
                .unwrap_or("/")
                .to_string();
            thread::sleep(delay);
            let (status, body) = match routes.iter().find(|(p, _)| *p == path) {
                Some((_, b)) => ("200 OK", b.clone()),
                None => ("404 Not Found", Vec::new()),
            };
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&body);
        }
    });
    base
}

/// The test release key: its public key as Tauri prints it (base64 of the .pub text).
struct Keys {
    kp: KeyPair,
    pubkey_b64: String,
}

fn keys() -> Keys {
    let kp = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
    let pubkey_b64 = STANDARD.encode(kp.pk.to_box().unwrap().into_string());
    Keys { kp, pubkey_b64 }
}

/// Base64 of the .sig text for `data`.
fn sign(k: &Keys, data: &[u8]) -> String {
    let sig = minisign::sign(Some(&k.kp.pk), &k.kp.sk, Cursor::new(data), None, None).unwrap();
    STANDARD.encode(sig.into_string())
}

fn hex_sha256(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}

/// A manifest for `version` whose manifest_signature covers "butler\n<version>\n<sha256>\n".
fn manifest(k: &Keys, version: &str, url: &str, sha: &str, exe_sig: &str) -> Vec<u8> {
    let msig = sign(k, format!("butler\n{version}\n{sha}\n").as_bytes());
    format!(
        r#"{{"version":"{version}","url":"{url}","sha256":"{sha}","signature":"{exe_sig}","manifest_signature":"{msig}"}}"#
    )
    .into_bytes()
}

/// A butler command that reads the given manifest, trusts the test key and uses the given user config.
fn butler(exe: &Path, url: &str, cfg: &Path, k: &Keys) -> Command {
    let mut c = Command::new(exe);
    c.env_remove("CI")
        .env("BUTLER_UPDATE_URL", format!("{url}/butler.json"))
        .env("BUTLER_UPDATE_PUBKEY", &k.pubkey_b64)
        .env("BUTLER_USER_CONFIG", cfg);
    c
}

fn run(mut c: Command, args: &[&str]) -> Output {
    c.args(args).stdin(Stdio::null()).output().unwrap()
}

fn init_repo(dir: &Path) -> PathBuf {
    let repo = dir.join("repo");
    let mut c = Command::new(env!("CARGO_BIN_EXE_butler"));
    c.env("CI", "1");
    assert!(run(c, &["init", repo.to_str().unwrap()]).status.success());
    repo
}

/// Only the manifest is needed for these: the files are not fetched by check or notice.
fn check_server(k: &Keys, delay: Duration, version: &str) -> String {
    server(delay, |_| {
        vec![(
            "/butler.json".into(),
            manifest(
                k,
                version,
                "https://x.invalid/butler.exe",
                &"00".repeat(32),
                "",
            ),
        )]
    })
}

#[test]
fn update_check_reports_newer_version() {
    let dir = tempfile::tempdir().unwrap();
    let k = keys();
    let url = check_server(&k, Duration::ZERO, NEWER);
    let cfg = dir.path().join("user.toml");
    let exe = Path::new(env!("CARGO_BIN_EXE_butler"));

    let out = run(butler(exe, &url, &cfg, &k), &["update", "--check"]);
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("Butler 9.9.9 is available"), "{text}");

    let out = run(
        butler(exe, &url, &cfg, &k),
        &["--json", "update", "--check"],
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["update_available"], true);
    assert_eq!(v["installed"], false);
}

#[test]
fn update_check_says_up_to_date_for_same_version() {
    let dir = tempfile::tempdir().unwrap();
    let k = keys();
    let url = check_server(&k, Duration::ZERO, CURRENT);
    let cfg = dir.path().join("user.toml");
    let exe = Path::new(env!("CARGO_BIN_EXE_butler"));
    let out = run(butler(exe, &url, &cfg, &k), &["update", "--check"]);
    assert!(String::from_utf8_lossy(&out.stdout).contains("up to date"));
}

#[test]
fn forged_manifest_version_is_refused() {
    // Signed as 1.1.0, then the version is edited to 9.9.9: the manifest signature must fail.
    let dir = tempfile::tempdir().unwrap();
    let k = keys();
    let genuine =
        String::from_utf8(manifest(&k, CURRENT, "https://x.invalid/b.exe", "00", "")).unwrap();
    let forged = genuine.replace(CURRENT, NEWER).into_bytes();
    let url = server(Duration::ZERO, |_| vec![("/butler.json".into(), forged)]);
    let cfg = dir.path().join("user.toml");
    let exe = Path::new(env!("CARGO_BIN_EXE_butler"));
    let out = run(butler(exe, &url, &cfg, &k), &["update", "--check"]);
    assert!(!out.status.success());
    assert!(!String::from_utf8_lossy(&out.stdout).contains("available"));
}

#[test]
fn auto_check_prints_notice_for_newer_version() {
    let dir = tempfile::tempdir().unwrap();
    let k = keys();
    let url = check_server(&k, Duration::ZERO, NEWER);
    let cfg = dir.path().join("user.toml");
    let repo = init_repo(dir.path());
    let exe = Path::new(env!("CARGO_BIN_EXE_butler"));
    let out = run(
        butler(exe, &url, &cfg, &k),
        &["--repo", repo.to_str().unwrap(), "status"],
    );
    assert!(out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("Butler 9.9.9 is available. Run `butler update`."),
        "{err}"
    );
}

#[test]
fn auto_check_is_silent_with_json_ci_setting_off_or_same_version() {
    let dir = tempfile::tempdir().unwrap();
    let k = keys();
    let url = check_server(&k, Duration::ZERO, NEWER);
    let repo = init_repo(dir.path());
    let repo_arg = repo.to_str().unwrap();
    let exe = Path::new(env!("CARGO_BIN_EXE_butler"));
    let cfg = dir.path().join("user.toml");

    let out = run(
        butler(exe, &url, &cfg, &k),
        &["--json", "--repo", repo_arg, "status"],
    );
    assert!(!String::from_utf8_lossy(&out.stderr).contains("available"));

    let mut c = butler(exe, &url, &cfg, &k);
    c.env("CI", "1");
    let out = run(c, &["--repo", repo_arg, "status"]);
    assert!(!String::from_utf8_lossy(&out.stderr).contains("available"));

    std::fs::write(&cfg, "[update]\nauto_check = false\n").unwrap();
    let out = run(butler(exe, &url, &cfg, &k), &["--repo", repo_arg, "status"]);
    assert!(!String::from_utf8_lossy(&out.stderr).contains("available"));

    std::fs::write(&cfg, "").unwrap();
    let same = check_server(&k, Duration::ZERO, CURRENT);
    let out = run(
        butler(exe, &same, &cfg, &k),
        &["--repo", repo_arg, "status"],
    );
    assert!(!String::from_utf8_lossy(&out.stderr).contains("available"));
}

#[test]
fn slow_server_delays_command_by_at_most_three_seconds() {
    let dir = tempfile::tempdir().unwrap();
    let k = keys();
    let url = check_server(&k, Duration::from_secs(10), NEWER);
    let cfg = dir.path().join("user.toml");
    let repo = init_repo(dir.path());
    let repo_arg = repo.to_str().unwrap();
    let exe = Path::new(env!("CARGO_BIN_EXE_butler"));
    // Same command with the check switched off by CI, as the baseline.
    let mut quiet = butler(exe, &url, &cfg, &k);
    quiet.env("CI", "1");
    let t = Instant::now();
    assert!(run(quiet, &["--repo", repo_arg, "status"]).status.success());
    let baseline = t.elapsed();
    let t = Instant::now();
    let out = run(butler(exe, &url, &cfg, &k), &["--repo", repo_arg, "status"]);
    let added = t.elapsed().saturating_sub(baseline);
    assert!(out.status.success());
    assert!(added < Duration::from_secs(4), "check added {added:?}");
    assert!(!String::from_utf8_lossy(&out.stderr).contains("available"));
}

/// A copy of this butler in its own folder. The "new" build is that exe with a marker appended:
/// no second build is made, so `--version` still says the old version after an update.
fn copy_exe(dir: &Path) -> (PathBuf, Vec<u8>) {
    let exe = dir.join("butler.exe");
    std::fs::copy(env!("CARGO_BIN_EXE_butler"), &exe).unwrap();
    let mut new = std::fs::read(&exe).unwrap();
    new.extend_from_slice(b"\n;butler update test build\n");
    (exe, new)
}

/// Serves the manifest for `newb` (correctly or with `sha` and `exe_sig` as given) and the file.
fn serve_release(k: &Keys, newb: &[u8], sha: &str, exe_sig: &str) -> String {
    server(Duration::ZERO, |base| {
        vec![
            (
                "/butler.json".into(),
                manifest(k, NEWER, &format!("{base}/butler.exe"), sha, exe_sig),
            ),
            ("/butler.exe".into(), newb.to_vec()),
        ]
    })
}

#[test]
fn update_yes_replaces_exe_with_verified_build() {
    let dir = tempfile::tempdir().unwrap();
    let (exe, newb) = copy_exe(dir.path());
    let before = std::fs::read(&exe).unwrap();
    let k = keys();
    let url = serve_release(&k, &newb, &hex_sha256(&newb), &sign(&k, &newb));
    let cfg = dir.path().join("user.toml");
    let out = run(butler(&exe, &url, &cfg, &k), &["update", "--yes"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("Updated Butler"));
    assert_eq!(std::fs::read(&exe).unwrap(), newb);
    assert_ne!(before, newb);
    assert!(Command::new(&exe)
        .arg("--version")
        .output()
        .unwrap()
        .status
        .success());
    // No staging file is left behind.
    let leftovers = std::fs::read_dir(dir.path()).unwrap().flatten().count();
    assert_eq!(leftovers, 1);
}

#[test]
fn bad_signature_and_bad_sha256_are_refused_and_exe_is_intact() {
    let dir = tempfile::tempdir().unwrap();
    let (exe, newb) = copy_exe(dir.path());
    let before = std::fs::read(&exe).unwrap();
    let k = keys();
    let cfg = dir.path().join("user.toml");

    // Signature made over other bytes: the file signature check must fail.
    let url = serve_release(&k, &newb, &hex_sha256(&newb), &sign(&k, b"other bytes"));
    let out = run(butler(&exe, &url, &cfg, &k), &["update", "--yes"]);
    assert!(!out.status.success());
    assert_eq!(std::fs::read(&exe).unwrap(), before);

    // Right signature, wrong SHA-256 in the manifest.
    let url = serve_release(&k, &newb, &"00".repeat(32), &sign(&k, &newb));
    let out = run(butler(&exe, &url, &cfg, &k), &["update", "--yes"]);
    assert!(!out.status.success());
    assert_eq!(std::fs::read(&exe).unwrap(), before);
    assert!(Command::new(&exe)
        .arg("--version")
        .output()
        .unwrap()
        .status
        .success());
}

#[test]
fn without_yes_a_no_answer_installs_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (exe, newb) = copy_exe(dir.path());
    let before = std::fs::read(&exe).unwrap();
    let k = keys();
    let url = serve_release(&k, &newb, &hex_sha256(&newb), &sign(&k, &newb));
    let cfg = dir.path().join("user.toml");
    let mut c = butler(&exe, &url, &cfg, &k);
    c.arg("update")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = c.spawn().unwrap();
    child.stdin.take().unwrap().write_all(b"n\n").unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).contains("Not installed."));
    assert_eq!(std::fs::read(&exe).unwrap(), before);
}
