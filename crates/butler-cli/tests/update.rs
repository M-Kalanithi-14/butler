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
    // Only the user's settings may turn notices off, including the legacy setting.
    let project = repo.join(".butler/config.toml");
    let original = std::fs::read_to_string(&project).unwrap();
    std::fs::write(
        project,
        format!("{original}\n[update]\nauto_check = false\n"),
    )
    .unwrap();
    let url = check_server(&k, Duration::ZERO, NEWER);
    let out = run(
        butler(exe, &url, &cfg, &k),
        &["--repo", repo.to_str().unwrap(), "status"],
    );
    assert!(String::from_utf8_lossy(&out.stderr).contains("Butler 9.9.9 is available"));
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
    let url = check_server(&k, Duration::from_secs(60), NEWER);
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
    // The wait itself is pinned to 3 s by the unit test `notice_wait_is_three_seconds`. Here only the effect
    // is checked, against a baseline run and with 15 s of slack (under load a start-up alone can take
    // seconds); a check that did not stop would wait for the server's 60 s.
    assert!(added < Duration::from_secs(18), "check added {added:?}");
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
    // Our staging and backup files are gone at once. The old exe is removed by a helper process a moment
    // after this one exits, so that part is waited for, not assumed.
    assert_eq!(temp_files(dir.path()), 0);
    wait_for_one_file(dir.path());
}

/// Files of ours left beside the exe.
fn temp_files(dir: &Path) -> usize {
    std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            n.starts_with(".butler-update-") || n.starts_with(".butler-backup-")
        })
        .count()
}

/// The folder ends up with butler.exe and nothing else (the relocated old exe goes away by itself).
fn wait_for_one_file(dir: &Path) {
    let end = Instant::now() + Duration::from_secs(15);
    loop {
        let names: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        if names.len() == 1 || Instant::now() > end {
            assert_eq!(names.len(), 1, "left behind: {names:?}");
            return;
        }
        thread::sleep(Duration::from_millis(100));
    }
}

fn runs(exe: &Path) -> bool {
    Command::new(exe)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Runs `update --yes` with the faults switched on; returns the output.
fn update_with_fault(fault: &str) -> (tempfile::TempDir, PathBuf, Vec<u8>, Output) {
    let dir = tempfile::tempdir().unwrap();
    let (exe, newb) = copy_exe(dir.path());
    let before = std::fs::read(&exe).unwrap();
    let k = keys();
    let url = serve_release(&k, &newb, &hex_sha256(&newb), &sign(&k, &newb));
    let cfg = dir.path().join("user.toml");
    let mut c = butler(&exe, &url, &cfg, &k);
    c.env("BUTLER_UPDATE_FAULT", fault);
    let out = run(c, &["update", "--yes"]);
    (dir, exe, before, out)
}

#[test]
fn a_busy_file_is_retried_and_the_update_goes_through() {
    let (dir, exe, before, out) = update_with_fault("busy:2");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_ne!(std::fs::read(&exe).unwrap(), before);
    assert!(runs(&exe));
    assert_eq!(temp_files(dir.path()), 0);
}

#[test]
fn every_failure_leaves_a_working_butler_behind() {
    // busy:99 never lets go; gone moves the exe away first; postverify reads the new exe back wrong;
    // backup makes the safety copy fail before anything is touched.
    for fault in ["busy:99", "gone", "postverify", "backup", "gone,busy:1"] {
        let (dir, exe, before, out) = update_with_fault(fault);
        assert!(!out.status.success(), "{fault}");
        assert!(exe.exists(), "{fault}: butler.exe is missing");
        assert_eq!(std::fs::read(&exe).unwrap(), before, "{fault}");
        assert!(runs(&exe), "{fault}");
        assert_eq!(temp_files(dir.path()), 0, "{fault}: leftovers");
    }
}

#[test]
fn when_it_cannot_put_the_old_one_back_the_error_names_the_backup() {
    let (dir, exe, before, out) = update_with_fault("gone,restore");
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        err.contains(".butler-backup-") && err.contains("Restore it with"),
        "{err}"
    );
    assert!(!exe.exists(), "the test made the restore fail");
    // The backup it names is a complete copy and the command it prints works.
    let backup = std::fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with(".butler-backup-")
        })
        .expect("backup file");
    assert_eq!(std::fs::read(&backup).unwrap(), before);
    std::fs::copy(&backup, &exe).unwrap();
    assert!(runs(&exe));
}

/// Makes `p` look like it was last written `minutes` ago.
fn age(p: &Path, minutes: u64) {
    let t = std::time::SystemTime::now() - Duration::from_secs(minutes * 60);
    std::fs::File::options()
        .write(true)
        .open(p)
        .unwrap()
        .set_modified(t)
        .unwrap();
}

#[test]
fn old_leftovers_are_swept_but_fresh_files_of_another_run_are_not() {
    let dir = tempfile::tempdir().unwrap();
    let (exe, newb) = copy_exe(dir.path());
    let old = [".butler-update-1-2.exe", ".butler-backup-1-2.exe"];
    let fresh = [".butler-update-3-4.exe", ".butler-backup-3-4.exe"];
    for n in old.iter().chain(&fresh) {
        std::fs::write(dir.path().join(n), b"x").unwrap();
    }
    for n in old {
        age(&dir.path().join(n), 11);
    }
    let k = keys();
    let url = serve_release(&k, &newb, &hex_sha256(&newb), &sign(&k, &newb));
    let cfg = dir.path().join("user.toml");
    let out = run(butler(&exe, &url, &cfg, &k), &["update", "--yes"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    for n in old {
        assert!(!dir.path().join(n).exists(), "{n} should be swept");
    }
    for n in fresh {
        assert!(
            dir.path().join(n).exists(),
            "{n} may belong to a running update"
        );
    }
}

/// Two `butler update --yes` at once: the second stops with a clear message and leaves the first
/// run's backup and staged file alone; the first one finishes. The hold is long because the second run must
/// start before the first replaces butler.exe (while it is replaced the file briefly does not exist, os error 2),
/// and on a loaded machine starting a process can take seconds.
#[test]
fn a_second_update_stops_cleanly_while_the_first_runs() {
    let dir = tempfile::tempdir().unwrap();
    let (exe, newb) = copy_exe(dir.path());
    let before = std::fs::read(&exe).unwrap();
    let k = keys();
    let url = serve_release(&k, &newb, &hex_sha256(&newb), &sign(&k, &newb));
    let cfg = dir.path().join("user.toml");
    let mut first = butler(&exe, &url, &cfg, &k);
    first
        .env("BUTLER_UPDATE_FAULT", "hold:15000")
        .args(["update", "--yes"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let first = first.spawn().unwrap();
    // The first run is now past download and checks: its backup and staged file exist.
    let end = Instant::now() + Duration::from_secs(30);
    while temp_files(dir.path()) < 2 {
        assert!(
            Instant::now() < end,
            "the first update never reached the hold"
        );
        thread::sleep(Duration::from_millis(50));
    }
    let out = run(butler(&exe, &url, &cfg, &k), &["update", "--yes"]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("another `butler update` is running"), "{err}");
    assert_eq!(
        temp_files(dir.path()),
        2,
        "the second run touched the first run's files"
    );
    assert_eq!(std::fs::read(&exe).unwrap(), before, "nothing changed yet");
    let done = first.wait_with_output().unwrap();
    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
    assert_eq!(std::fs::read(&exe).unwrap(), newb);
    assert_eq!(temp_files(dir.path()), 0);
    assert!(!dir.path().join(".butler-update.lock").exists());
    wait_for_one_file(dir.path());
}

/// A lock left by a process that died does not block the next update.
#[test]
fn a_stale_lock_file_does_not_block_an_update() {
    let dir = tempfile::tempdir().unwrap();
    let (exe, newb) = copy_exe(dir.path());
    std::fs::write(dir.path().join(".butler-update.lock"), "999999\n").unwrap();
    let k = keys();
    let url = serve_release(&k, &newb, &hex_sha256(&newb), &sign(&k, &newb));
    let cfg = dir.path().join("user.toml");
    let out = run(butler(&exe, &url, &cfg, &k), &["update", "--yes"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(std::fs::read(&exe).unwrap(), newb);
}

/// Scoop and winget folders: `update` points at the package manager and changes nothing; `--check` still
/// reports; `--force` goes on.
#[test]
fn a_scoop_or_winget_install_is_left_to_its_package_manager() {
    for (sub, cmd) in [
        ("scoop/apps/butler/current", "scoop update butler"),
        (
            "Microsoft/WinGet/Packages/MK.Butler_x",
            "winget upgrade MK.Butler",
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join(sub);
        std::fs::create_dir_all(&home).unwrap();
        let (exe, newb) = copy_exe(&home);
        let before = std::fs::read(&exe).unwrap();
        let k = keys();
        let url = serve_release(&k, &newb, &hex_sha256(&newb), &sign(&k, &newb));
        let cfg = dir.path().join("user.toml");

        let out = run(butler(&exe, &url, &cfg, &k), &["update", "--yes"]);
        assert!(!out.status.success(), "{sub}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains(cmd) && err.contains("--force"), "{err}");
        assert_eq!(std::fs::read(&exe).unwrap(), before, "{sub}");

        let out = run(butler(&exe, &url, &cfg, &k), &["update", "--check"]);
        assert!(out.status.success(), "{sub}");
        assert!(String::from_utf8_lossy(&out.stdout).contains("Butler 9.9.9 is available"));

        let out = run(
            butler(&exe, &url, &cfg, &k),
            &["update", "--yes", "--force"],
        );
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(std::fs::read(&exe).unwrap(), newb, "{sub}");
    }
}

/// Unix only (not run on Windows): a restore that makes the file anew gives it the executable bit back.
#[cfg(unix)]
#[test]
fn a_restored_exe_is_still_executable() {
    use std::os::unix::fs::PermissionsExt;
    let (_dir, exe, _, out) = update_with_fault("gone");
    assert!(!out.status.success());
    let mode = std::fs::metadata(&exe).unwrap().permissions().mode();
    assert!(mode & 0o111 != 0, "{mode:o}");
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

#[test]
fn a_protected_folder_starts_the_second_process_which_checks_everything_again() {
    // BUTLER_UPDATE_FAKE_ELEVATE=run: the "elevation" is a plain child `update --yes --elevated` of the same exe.
    let dir = tempfile::tempdir().unwrap();
    let (exe, newb) = copy_exe(dir.path());
    let k = keys();
    let url = serve_release(&k, &newb, &hex_sha256(&newb), &sign(&k, &newb));
    let cfg = dir.path().join("user.toml");
    let mut c = butler(&exe, &url, &cfg, &k);
    c.env("BUTLER_UPDATE_FAKE_ELEVATE", "run");
    let out = run(c, &["update", "--yes"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("Updated Butler"));
    assert_eq!(std::fs::read(&exe).unwrap(), newb);
}

#[test]
fn the_second_process_refuses_a_bad_signature_and_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (exe, newb) = copy_exe(dir.path());
    let before = std::fs::read(&exe).unwrap();
    let k = keys();
    let url = serve_release(&k, &newb, &hex_sha256(&newb), &sign(&k, b"other"));
    let cfg = dir.path().join("user.toml");
    let mut c = butler(&exe, &url, &cfg, &k);
    c.env("BUTLER_UPDATE_FAKE_ELEVATE", "run");
    let out = run(c, &["update", "--yes"]);
    assert!(!out.status.success());
    assert_eq!(std::fs::read(&exe).unwrap(), before);
}

#[test]
fn refusing_the_administrator_question_says_so_and_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (exe, newb) = copy_exe(dir.path());
    let before = std::fs::read(&exe).unwrap();
    let k = keys();
    let url = serve_release(&k, &newb, &hex_sha256(&newb), &sign(&k, &newb));
    let cfg = dir.path().join("user.toml");
    let mut c = butler(&exe, &url, &cfg, &k);
    c.env("BUTLER_UPDATE_FAKE_ELEVATE", "refused");
    let out = run(c, &["update", "--yes"]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("answer was No") && err.contains("Nothing was changed"),
        "{err}"
    );
    assert_eq!(std::fs::read(&exe).unwrap(), before);
    assert_eq!(temp_files(dir.path()), 0);
}

#[test]
fn check_and_json_never_ask_for_administrator_rights() {
    let dir = tempfile::tempdir().unwrap();
    let (exe, newb) = copy_exe(dir.path());
    let k = keys();
    let url = serve_release(&k, &newb, &hex_sha256(&newb), &sign(&k, &newb));
    let cfg = dir.path().join("user.toml");
    for args in [&["update", "--check"][..], &["--json", "update"][..]] {
        let mut c = butler(&exe, &url, &cfg, &k);
        c.env("BUTLER_UPDATE_FAKE_ELEVATE", "refused");
        let out = run(c, args);
        assert!(out.status.success(), "{args:?}");
    }
}

// ---- update choices: off, notify, download, install (history-tools FR-27, AC-23) ----------------------------

fn kept_dir(cfg: &Path) -> PathBuf {
    cfg.parent().unwrap().join("updates").join("butler")
}

fn set_mode(cfg: &Path, mode: &str) {
    std::fs::write(cfg, format!("[update]\nmode = \"{mode}\"\n")).unwrap();
}

fn state_line(cfg: &Path) -> Option<String> {
    let t = std::fs::read_to_string(kept_dir(cfg).join("state.json")).ok()?;
    let v: serde_json::Value = serde_json::from_str(&t).ok()?;
    v["message"].as_str().map(String::from)
}

fn wait_for(what: &str, f: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(40);
    while !f() {
        assert!(Instant::now() < end, "timed out waiting for: {what}");
        thread::sleep(Duration::from_millis(100));
    }
}

/// `butler status` of the test exe: the command that starts the background work.
fn a_command(exe: &Path, url: &str, cfg: &Path, k: &Keys, repo: &Path) -> Output {
    run(
        butler(exe, url, cfg, k),
        &["--repo", repo.to_str().unwrap(), "status"],
    )
}

/// The exe copy and a release for it, a user config in `mode`, and a folder to run commands in.
struct Setup {
    _dir: tempfile::TempDir,
    exe: PathBuf,
    newb: Vec<u8>,
    k: Keys,
    url: String,
    cfg: PathBuf,
    repo: PathBuf,
}

fn setup(mode: &str, sub: &str) -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join(sub);
    std::fs::create_dir_all(&home).unwrap();
    let (exe, newb) = copy_exe(&home);
    let k = keys();
    let url = serve_release(&k, &newb, &hex_sha256(&newb), &sign(&k, &newb));
    let cfg = dir.path().join("cfg").join("user.toml");
    std::fs::create_dir_all(cfg.parent().unwrap()).unwrap();
    set_mode(&cfg, mode);
    let repo = init_repo(dir.path());
    Setup {
        _dir: dir,
        exe,
        newb,
        k,
        url,
        cfg,
        repo,
    }
}

impl Setup {
    fn command(&self) -> Output {
        a_command(&self.exe, &self.url, &self.cfg, &self.k, &self.repo)
    }
    fn kept(&self) -> PathBuf {
        kept_dir(&self.cfg).join(format!("butler-{NEWER}.exe"))
    }
}

#[test]
fn notify_and_off_download_nothing_and_start_nothing() {
    for (mode, sub) in [("notify", "n"), ("off", "o")] {
        let s = setup(mode, sub);
        let before = std::fs::read(&s.exe).unwrap();
        let out = s.command();
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(
            err.contains("Butler 9.9.9 is available"),
            mode == "notify",
            "{mode}: {err}"
        );
        thread::sleep(Duration::from_millis(1500));
        assert!(!kept_dir(&s.cfg).exists(), "{mode}: something was kept");
        assert_eq!(std::fs::read(&s.exe).unwrap(), before, "{mode}");
    }
}

#[test]
fn old_auto_check_false_means_off_and_ci_checks_nothing() {
    let s = setup("notify", "a");
    std::fs::write(&s.cfg, "[update]\nauto_check = false\n").unwrap();
    assert!(!String::from_utf8_lossy(&s.command().stderr).contains("available"));
    set_mode(&s.cfg, "install");
    let mut c = butler(&s.exe, &s.url, &s.cfg, &s.k);
    c.env("CI", "1");
    run(c, &["--repo", s.repo.to_str().unwrap(), "status"]);
    thread::sleep(Duration::from_millis(1500));
    assert!(!kept_dir(&s.cfg).exists(), "CI set: nothing may be checked");
    // a folder's own config cannot switch the mode on
    std::fs::write(&s.cfg, "").unwrap();
    std::fs::write(
        s.repo.join(".butler").join("config.toml"),
        "[update]\nmode = \"install\"\n",
    )
    .unwrap();
    s.command();
    thread::sleep(Duration::from_millis(1500));
    assert!(
        !kept_dir(&s.cfg).exists(),
        "a folder config switched the mode on"
    );
}

#[test]
fn download_keeps_the_file_installs_nothing_and_says_so_once() {
    let s = setup("download", "d");
    let before = std::fs::read(&s.exe).unwrap();
    let first = s.command();
    assert!(first.status.success());
    wait_for("the line about the download", || {
        state_line(&s.cfg).is_some()
    });
    assert!(s.kept().is_file());
    assert_eq!(
        std::fs::read(&s.exe).unwrap(),
        before,
        "download must not install"
    );
    let second = s.command();
    let err = String::from_utf8_lossy(&second.stderr);
    assert!(
        err.contains("Butler 9.9.9 is downloaded. Run `butler update`"),
        "{err}"
    );
    assert!(!String::from_utf8_lossy(&s.command().stderr).contains("downloaded"));
    // `butler update` uses the kept file: this server offers the manifest only, so a download would fail
    let manifest_only = server(Duration::ZERO, |base| {
        vec![(
            "/butler.json".into(),
            manifest(
                &s.k,
                NEWER,
                &format!("{base}/butler.exe"),
                &hex_sha256(&s.newb),
                &sign(&s.k, &s.newb),
            ),
        )]
    });
    let out = run(
        butler(&s.exe, &manifest_only, &s.cfg, &s.k),
        &["update", "--yes"],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(std::fs::read(&s.exe).unwrap(), s.newb);
    assert!(
        !s.kept().exists(),
        "the kept file stays after the installation"
    );
}

#[test]
fn install_replaces_the_exe_then_says_so() {
    let s = setup("install", "i");
    s.command();
    wait_for("the new exe", || {
        state_line(&s.cfg).is_some_and(|l| l.contains("was updated"))
    });
    assert_eq!(std::fs::read(&s.exe).unwrap(), s.newb);
    assert!(!s.kept().exists());
    let err = String::from_utf8_lossy(&s.command().stderr).into_owned();
    assert!(err.contains("Butler was updated from"), "{err}");
}

#[test]
fn a_changed_or_cut_file_is_refused_and_an_older_one_removed() {
    // The server offers a release whose file is cut short: nothing is kept, nothing is installed.
    let s = setup("install", "c");
    let before = std::fs::read(&s.exe).unwrap();
    let cut = s.newb[..s.newb.len() / 2].to_vec();
    let url = serve_release(&s.k, &cut, &hex_sha256(&s.newb), &sign(&s.k, &s.newb));
    // a kept file of the same version that was cut short (planted), and one of an older version
    let dir = kept_dir(&s.cfg);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(s.kept(), &cut).unwrap();
    std::fs::write(dir.join("butler-0.0.1.exe"), b"old").unwrap();
    a_command(&s.exe, &url, &s.cfg, &s.k, &s.repo);
    wait_for("the failure line", || {
        state_line(&s.cfg).is_some_and(|l| l.contains("could not be prepared"))
    });
    assert_eq!(
        std::fs::read(&s.exe).unwrap(),
        before,
        "a cut file was installed"
    );
    assert!(!s.kept().exists(), "a cut file was kept");
    assert!(
        !dir.join("butler-0.0.1.exe").exists(),
        "a kept file of an older version stays"
    );
}

#[test]
fn a_kept_file_that_was_changed_after_the_download_is_not_installed() {
    let s = setup("download", "k");
    s.command();
    wait_for("the download", || state_line(&s.cfg).is_some());
    // changed on disk, the manifest beside it unchanged; then the mode is install and a check is due
    let mut bad = std::fs::read(s.kept()).unwrap();
    bad.push(b'x');
    std::fs::write(s.kept(), &bad).unwrap();
    // the server now serves the same file with a wrong signature: no way to get a good copy
    let url = serve_release(&s.k, &s.newb, &hex_sha256(&s.newb), &sign(&s.k, b"other"));
    set_mode(&s.cfg, "install");
    std::fs::write(kept_dir(&s.cfg).join("state.json"), "{}").unwrap();
    let before = std::fs::read(&s.exe).unwrap();
    a_command(&s.exe, &url, &s.cfg, &s.k, &s.repo);
    wait_for("the failure line", || {
        state_line(&s.cfg).is_some_and(|l| l.contains("could not be prepared"))
    });
    assert_eq!(std::fs::read(&s.exe).unwrap(), before);
}

#[test]
fn an_older_release_is_never_installed() {
    let s = setup("install", "g");
    let before = std::fs::read(&s.exe).unwrap();
    let url = server(Duration::ZERO, |base| {
        vec![
            (
                "/butler.json".into(),
                manifest(
                    &s.k,
                    "0.0.1",
                    &format!("{base}/butler.exe"),
                    &hex_sha256(&s.newb),
                    &sign(&s.k, &s.newb),
                ),
            ),
            ("/butler.exe".into(), s.newb.clone()),
        ]
    });
    let dir = kept_dir(&s.cfg);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("butler-0.0.1.exe"), &s.newb).unwrap();
    a_command(&s.exe, &url, &s.cfg, &s.k, &s.repo);
    wait_for("the old file to go", || {
        !dir.join("butler-0.0.1.exe").exists()
    });
    thread::sleep(Duration::from_millis(500));
    assert_eq!(std::fs::read(&s.exe).unwrap(), before);
}

#[test]
fn a_copy_that_needs_the_administrator_question_is_only_downloaded() {
    let s = setup("install", "p");
    let before = std::fs::read(&s.exe).unwrap();
    let mut c = butler(&s.exe, &s.url, &s.cfg, &s.k);
    c.env("BUTLER_UPDATE_FAKE_ELEVATE", "refused");
    run(c, &["--repo", s.repo.to_str().unwrap(), "status"]);
    wait_for("the line", || {
        state_line(&s.cfg).is_some_and(|l| l.contains("is downloaded"))
    });
    assert!(state_line(&s.cfg).unwrap().contains("administrator"));
    assert!(s.kept().is_file());
    assert_eq!(std::fs::read(&s.exe).unwrap(), before);
}

#[test]
fn a_scoop_or_winget_copy_is_only_notified_in_every_mode() {
    for (sub, cmd) in [
        ("scoop/apps/butler/current", "scoop update butler"),
        (
            "Microsoft/WinGet/Packages/MK.Butler_x",
            "winget upgrade MK.Butler",
        ),
    ] {
        for mode in ["download", "install"] {
            let s = setup(mode, sub);
            let before = std::fs::read(&s.exe).unwrap();
            s.command();
            wait_for("the line", || {
                state_line(&s.cfg).is_some_and(|l| l.contains(cmd))
            });
            assert!(!s.kept().exists(), "{sub} {mode}: a file was downloaded");
            assert_eq!(std::fs::read(&s.exe).unwrap(), before, "{sub} {mode}");
        }
    }
}

/// The pipe tests run one at a time: a child started by another test thread meanwhile would inherit their pipes.
static PIPE_TESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A setup whose server answers every request only after `delay`: a background download that hangs.
fn hanging(mode: &str, sub: &str, delay: Duration) -> Setup {
    let mut s = setup(mode, sub);
    s.url = server(delay, |_| vec![]);
    s
}

#[test]
fn a_hanging_download_does_not_hold_the_pipe_of_the_caller() {
    let _one = PIPE_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    // Captured output (a script, a subprocess): the command ends when the command ends, not when the download does.
    let s = hanging("download", "pipe", Duration::from_secs(10));
    assert!(runs(&s.exe)); // the first start of a new file can be slow (virus scanner)
    let t0 = Instant::now();
    let out = s.command(); // output() reads both pipes until they are closed
    assert!(out.status.success());
    assert!(
        t0.elapsed() < Duration::from_secs(7), // a held pipe takes the 10 s of the download; a busy PC needs more than 4
        "the pipe stayed open for {:?}: the background process inherited it (or another test's child did)",
        t0.elapsed()
    );
    thread::sleep(Duration::from_secs(11)); // the hanging answer is over, the background process has ended
}

#[test]
fn a_pipe_handed_on_by_a_parent_shell_is_not_held_either() {
    let _one = PIPE_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    let s = hanging("download", "shell", Duration::from_secs(10));
    assert!(runs(&s.exe));
    let t0 = Instant::now();
    #[cfg(windows)]
    let out = {
        use std::os::windows::process::CommandExt;
        let mut c = butler(&s.exe, &s.url, &s.cfg, &s.k);
        let line = format!(
            "\"\"{}\" --repo \"{}\" status | more\"",
            s.exe.display(),
            s.repo.display()
        );
        let mut sh = Command::new("cmd");
        sh.raw_arg("/c").raw_arg(line).stdin(Stdio::null());
        for (k, v) in c.get_envs() {
            match v {
                Some(v) => sh.env(k, v),
                None => sh.env_remove(k),
            };
        }
        let _ = &mut c;
        sh.output().unwrap()
    };
    #[cfg(unix)]
    let out = {
        let c = butler(&s.exe, &s.url, &s.cfg, &s.k);
        let mut sh = Command::new("sh");
        sh.arg("-c")
            .arg(format!(
                "\"{}\" --repo \"{}\" status | cat",
                s.exe.display(),
                s.repo.display()
            ))
            .stdin(Stdio::null());
        for (k, v) in c.get_envs() {
            match v {
                Some(v) => sh.env(k, v),
                None => sh.env_remove(k),
            };
        }
        sh.output().unwrap()
    };
    assert!(out.status.success());
    assert!(
        t0.elapsed() < Duration::from_secs(7), // a held pipe takes the 10 s of the download; a busy PC needs more than 4
        "the shell's pipe stayed open for {:?}",
        t0.elapsed()
    );
    thread::sleep(Duration::from_secs(11));
}

// Only Windows hands every inheritable handle on to a child; on Unix the plain start holds no pipe.
#[cfg(windows)]
#[test]
fn the_pipe_test_can_see_a_child_that_holds_the_pipe() {
    let _one = PIPE_TESTS.lock().unwrap_or_else(|e| e.into_inner());
    // The same as the first pipe test, but the child is started the plain way: the pipe stays open until it ends.
    let s = hanging("download", "inherit", Duration::from_secs(10));
    assert!(runs(&s.exe));
    let mut c = butler(&s.exe, &s.url, &s.cfg, &s.k);
    c.env("BUTLER_UPDATE_FAULT", "inherit");
    let t0 = Instant::now();
    let out = run(c, &["--repo", s.repo.to_str().unwrap(), "status"]);
    assert!(out.status.success());
    assert!(
        t0.elapsed() >= Duration::from_secs(7),
        "the plain start did not hold the pipe ({:?}): the pipe tests cannot see the fault",
        t0.elapsed()
    );
    thread::sleep(Duration::from_secs(4));
}
