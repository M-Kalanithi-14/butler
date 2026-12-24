//! File Explorer menu (SPEC-004 FR-9, AC-5). Needs Windows and the test-hooks feature.
//! Writes only under a test-only registry root (BUTLER_SHELL_TEST_ROOT), never the real HKCU\Software\Classes.
#![cfg(all(windows, feature = "test-hooks"))]

use std::process::{Command, Output};
use winreg::{enums::HKEY_CURRENT_USER, RegKey};

/// Deletes the test registry tree when the test ends, even on failure.
struct Cleanup(String);

impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(&self.0);
    }
}

fn butler(root: &str, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_butler"))
        .env("BUTLER_SHELL_TEST_ROOT", root)
        .env("CI", "1")
        .args(args)
        .output()
        .unwrap()
}

fn value(root: &str, key: &str, name: &str) -> String {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(format!(r"{root}\{key}"))
        .unwrap()
        .get_value::<String, _>(name)
        .unwrap()
}

fn key_exists(root: &str, key: &str) -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(format!(r"{root}\{key}"))
        .is_ok()
}

#[test]
fn install_writes_every_key_and_exact_command_then_uninstall_removes_them() {
    let base = format!(r"Software\ButlerTest\cli-{}", std::process::id());
    let root = format!(r"{base}\Classes");
    let _cleanup = Cleanup(base);
    // The test binary stands in for Alfred: it only has to exist. Its path has spaces, so quoting is checked.
    let alfred = env!("CARGO_BIN_EXE_butler");
    let q = format!(r#""{alfred}""#);

    let o = butler(&root, &["shell", "install", "--alfred", alfred]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));

    // Submenus (one per target).
    for group in [
        r"*\shell\Butler",
        r"Directory\shell\Butler",
        r"Directory\Background\shell\Butler",
    ] {
        assert_eq!(value(&root, group, "MUIVerb"), "Butler", "{group}");
        assert_eq!(value(&root, group, "SubCommands"), "", "{group}");
    }
    // Files.
    let f = r"*\shell\Butler\shell";
    assert_eq!(value(&root, &format!(r"{f}\10-save"), ""), "Save a version");
    assert_eq!(
        value(&root, &format!(r"{f}\10-save\command"), ""),
        format!(r#"{q} --action save "%1""#)
    );
    assert_eq!(
        value(&root, &format!(r"{f}\20-history\command"), ""),
        format!(r#"{q} --history "%1""#)
    );
    assert_eq!(
        value(&root, &format!(r"{f}\30-lock\command"), ""),
        format!(r#"{q} --action lock "%1""#)
    );
    assert_eq!(
        value(&root, &format!(r"{f}\40-unlock\command"), ""),
        format!(r#"{q} --action unlock "%1""#)
    );
    // Folders.
    let d = r"Directory\shell\Butler\shell";
    assert_eq!(
        value(&root, &format!(r"{d}\10-open\command"), ""),
        format!(r#"{q} --open "%1\.""#)
    );
    assert_eq!(
        value(&root, &format!(r"{d}\20-save\command"), ""),
        format!(r#"{q} --action save "%1\.""#)
    );
    // Folder background.
    let b = r"Directory\Background\shell\Butler\shell";
    assert_eq!(
        value(&root, &format!(r"{b}\10-open\command"), ""),
        format!(r#"{q} --open "%V\.""#)
    );
    assert_eq!(
        value(&root, &format!(r"{b}\20-save\command"), ""),
        format!(r#"{q} --action save "%V\.""#)
    );

    let s = butler(&root, &["--json", "shell", "status"]);
    let v: serde_json::Value = serde_json::from_slice(&s.stdout).unwrap();
    assert_eq!(v["installed"], true, "{v}");

    let o = butler(&root, &["shell", "uninstall"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    for group in [
        r"*\shell\Butler",
        r"Directory\shell\Butler",
        r"Directory\Background\shell\Butler",
    ] {
        assert!(!key_exists(&root, group), "{group} is still there");
    }
    let s = butler(&root, &["--json", "shell", "status"]);
    let v: serde_json::Value = serde_json::from_slice(&s.stdout).unwrap();
    assert_eq!(v["installed"], false, "{v}");
}

#[test]
fn install_refuses_a_missing_alfred_and_writes_nothing() {
    let base = format!(r"Software\ButlerTest\cli-missing-{}", std::process::id());
    let root = format!(r"{base}\Classes");
    let _cleanup = Cleanup(base);
    let o = butler(
        &root,
        &[
            "shell",
            "install",
            "--alfred",
            r"C:\no such folder\alfred.exe",
        ],
    );
    assert!(!o.status.success());
    assert!(String::from_utf8_lossy(&o.stderr).contains("was not found"));
    assert!(!key_exists(&root, r"*\shell\Butler"));
}
