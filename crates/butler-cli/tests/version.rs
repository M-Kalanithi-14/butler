use std::process::Command;

#[test]
fn version_prints_package_version() {
    let out = Command::new(env!("CARGO_BIN_EXE_butler"))
        .env("CI", "1")
        .arg("--version")
        .output()
        .unwrap();
    let s = String::from_utf8(out.stdout).unwrap();
    assert_eq!(s.trim(), format!("butler {}", env!("CARGO_PKG_VERSION")));
}
