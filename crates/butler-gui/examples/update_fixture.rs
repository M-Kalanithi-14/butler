//! Window tests of the update choices: a throw-away signing key and a signed fake installer.
//! `update_fixture <out-dir> <installer-source-file>` writes `pubkey.b64` (as `plugins.updater.pubkey` wants it),
//! `installer.exe` (a copy of the source file) and `installer.sig.b64` (its signature, base64 of the .sig text).
use base64::{engine::general_purpose::STANDARD, Engine};
use minisign::{KeyAlgorithm, KeyPair};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (out, src) = (std::path::Path::new(&a[1]), &a[2]);
    let kp = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
    let bytes = std::fs::read(src).unwrap();
    let sig = minisign::sign(
        Some(&kp.pk),
        &kp.sk,
        std::io::Cursor::new(&bytes),
        None,
        None,
    )
    .unwrap();
    std::fs::write(
        out.join("pubkey.b64"),
        STANDARD.encode(kp.pk.to_box().unwrap().into_string()),
    )
    .unwrap();
    std::fs::write(out.join("installer.exe"), &bytes).unwrap();
    std::fs::write(
        out.join("installer.sig.b64"),
        STANDARD.encode(sig.into_string()),
    )
    .unwrap();
}
