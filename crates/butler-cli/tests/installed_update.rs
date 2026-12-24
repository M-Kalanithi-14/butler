//! `butler update` of a REAL installed Butler (SPEC-004 AC-21). Started by tests/installer.ps1 in GitHub Actions only:
//! it needs a test-hooks butler installed by the real setup (BUTLER_INSTALLED_EXE) and the hive that holds its
//! "Installed apps" entry (BUTLER_INSTALLED_HIVE = HKLM or HKCU). Everywhere else the test is ignored.
//! Local manifest and file, throw-away signing key; no internet. The UAC question itself cannot be answered in CI.
#![cfg(all(windows, feature = "test-hooks"))]
use base64::{engine::general_purpose::STANDARD, Engine};
use minisign::{KeyAlgorithm, KeyPair};
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read, Write};
use std::net::TcpListener;
use std::process::Command;
use winreg::{
    enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
    RegKey,
};

fn sign(kp: &KeyPair, data: &[u8]) -> String {
    let sig = minisign::sign(Some(&kp.pk), &kp.sk, Cursor::new(data), None, None).unwrap();
    STANDARD.encode(sig.into_string())
}

fn serve(routes: Vec<(String, Vec<u8>)>, listener: TcpListener) {
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).into_owned();
            let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
            let body = routes
                .iter()
                .find(|(p, _)| *p == path)
                .map(|(_, b)| b.clone());
            let head = format!(
                "HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                if body.is_some() {
                    "200 OK"
                } else {
                    "404 Not Found"
                },
                body.as_ref().map_or(0, Vec::len)
            );
            let _ = s.write_all(head.as_bytes());
            let _ = s.write_all(&body.unwrap_or_default());
        }
    });
}

#[test]
#[ignore = "runs only from tests/installer.ps1 in GitHub Actions"]
fn an_installed_butler_updates_itself_and_installed_apps_shows_the_new_version() {
    let exe = std::env::var("BUTLER_INSTALLED_EXE").expect("BUTLER_INSTALLED_EXE");
    let hive = std::env::var("BUTLER_INSTALLED_HIVE").expect("BUTLER_INSTALLED_HIVE");
    let mut new = std::fs::read(&exe).unwrap();
    new.extend_from_slice(b"\n;installed update test build\n");
    let sha: String = Sha256::digest(&new)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let kp = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
    let pubkey = STANDARD.encode(kp.pk.to_box().unwrap().into_string());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let msig = sign(&kp, format!("butler\n9.9.9\n{sha}\n").as_bytes());
    let manifest = format!(
        r#"{{"version":"9.9.9","url":"{base}/butler.exe","sha256":"{sha}","signature":"{}","manifest_signature":"{msig}"}}"#,
        sign(&kp, &new)
    );
    serve(
        vec![
            ("/butler.json".into(), manifest.into_bytes()),
            ("/butler.exe".into(), new.clone()),
        ],
        listener,
    );
    let cfg = std::env::temp_dir().join("butler-installed-update.toml");
    let out = Command::new(&exe)
        .env_remove("CI")
        .env("BUTLER_UPDATE_URL", format!("{base}/butler.json"))
        .env("BUTLER_UPDATE_PUBKEY", pubkey)
        .env("BUTLER_USER_CONFIG", &cfg)
        .args(["update", "--yes"])
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        std::fs::read(&exe).unwrap(),
        new,
        "the installed file was replaced"
    );
    let key = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Butler";
    let root = if hive == "HKLM" {
        HKEY_LOCAL_MACHINE
    } else {
        HKEY_CURRENT_USER
    };
    let v: String = RegKey::predef(root)
        .open_subkey(key)
        .unwrap()
        .get_value("DisplayVersion")
        .unwrap();
    assert_eq!(v, "9.9.9", "Installed apps shows the new version");
}
