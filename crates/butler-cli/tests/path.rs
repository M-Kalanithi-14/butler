//! `butler path` (SPEC-004 FR-25, AC-21). Needs Windows and the test-hooks feature. Writes only under a
//! throw-away key HKCU\Software\ButlerTest-<random>, removed at the end; never the real Environment keys.
#![cfg(all(windows, feature = "test-hooks"))]

use std::process::{Command, Output};
use winreg::{
    enums::{RegType, HKEY_CURRENT_USER, REG_BINARY, REG_EXPAND_SZ, REG_SZ},
    RegKey, RegValue,
};

struct Test {
    key: String,
}

impl Test {
    fn new() -> Test {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let key = format!(r"Software\ButlerTest-{}-{n}", std::process::id());
        RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(&key)
            .unwrap();
        Test { key }
    }
    fn key(&self) -> RegKey {
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(&self.key, winreg::enums::KEY_ALL_ACCESS)
            .unwrap()
    }
    fn set(&self, s: &str, t: RegType) {
        let bytes: Vec<u8> = s
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        self.key()
            .set_raw_value(
                "Path",
                &RegValue {
                    bytes: bytes.into(),
                    vtype: t,
                },
            )
            .unwrap();
    }
    fn set_bytes(&self, s: &str) -> Vec<u8> {
        s.encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect()
    }
    fn get(&self) -> Option<(String, RegType)> {
        let v = self.key().get_raw_value("Path").ok()?;
        let u: Vec<u16> = v
            .bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        Some((
            String::from_utf16(&u)
                .unwrap()
                .trim_end_matches('\0')
                .to_string(),
            v.vtype,
        ))
    }
    fn butler(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_butler"))
            .env("BUTLER_PATH_TEST_KEY", &self.key)
            .env("CI", "1")
            .args(["path"])
            .args(args)
            .output()
            .unwrap()
    }
}

impl Drop for Test {
    fn drop(&mut self) {
        let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(&self.key);
    }
}

const D: &str = r"C:\Program Files\Butler";

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

#[test]
fn add_keeps_type_and_variables_and_remove_gives_the_old_value_back() {
    for t in [REG_EXPAND_SZ, REG_SZ] {
        let x = Test::new();
        let old = r"%SystemRoot%\system32;;C:\x;%USERPROFILE%\bin;";
        x.set(old, t.clone());
        assert!(x.butler(&["add", "--dir", D]).status.success());
        let (v, ty) = x.get().unwrap();
        assert_eq!(ty, t.clone());
        assert_eq!(v, format!("{old}{D};"));
        // second add: no second entry
        let o = x.butler(&["add", "--dir", &format!("{D}\\")]);
        assert!(
            o.status.success() && text(&o).contains("already"),
            "{}",
            text(&o)
        );
        assert_eq!(x.get().unwrap().0, v);
        assert!(x.butler(&["remove", "--dir", D]).status.success());
        assert_eq!(x.get().unwrap(), (old.to_string(), t.clone()));
    }
}

#[test]
fn a_missing_value_is_made_and_removed_again() {
    let x = Test::new();
    assert!(x.get().is_none());
    assert!(x.butler(&["add", "--dir", D]).status.success());
    assert_eq!(x.get().unwrap(), (D.to_string(), REG_EXPAND_SZ));
    assert!(x.butler(&["remove", "--dir", D]).status.success());
    assert!(x.get().is_none(), "no empty PATH is written");
    let o = x.butler(&["remove", "--dir", D]);
    assert!(o.status.success() && text(&o).contains("not in"));
}

#[test]
fn another_type_is_refused_and_left_alone() {
    let x = Test::new();
    x.key()
        .set_raw_value(
            "Path",
            &RegValue {
                bytes: vec![1, 2, 3, 4].into(),
                vtype: REG_BINARY,
            },
        )
        .unwrap();
    let o = x.butler(&["add", "--dir", D]);
    assert!(!o.status.success());
    assert!(text(&o).contains("not text"), "{}", text(&o));
    assert_eq!(
        x.key().get_raw_value("Path").unwrap().bytes.to_vec(),
        vec![1, 2, 3, 4]
    );
}

#[test]
fn an_unreadable_text_is_refused() {
    let x = Test::new();
    // a lone high surrogate is not valid UTF-16
    x.key()
        .set_raw_value(
            "Path",
            &RegValue {
                bytes: vec![0x00, 0xD8, 0, 0].into(),
                vtype: REG_EXPAND_SZ,
            },
        )
        .unwrap();
    let o = x.butler(&["add", "--dir", D]);
    assert!(
        !o.status.success() && text(&o).contains("not readable"),
        "{}",
        text(&o)
    );
    assert_eq!(
        x.key().get_raw_value("Path").unwrap().bytes.to_vec(),
        vec![0x00, 0xD8, 0, 0]
    );
}

#[test]
fn a_result_longer_than_windows_allows_is_refused() {
    let x = Test::new();
    let old = format!("{};", "a".repeat(32_000));
    x.set(&old, REG_EXPAND_SZ);
    let long = format!(r"C:\{}", "b".repeat(1000));
    let o = x.butler(&["add", "--dir", &long]);
    assert!(
        !o.status.success() && text(&o).contains("32767"),
        "{}",
        text(&o)
    );
    assert_eq!(x.get().unwrap().0, old);
}

#[test]
fn a_long_path_with_variables_comes_back_equal() {
    let x = Test::new();
    let old = (0..300)
        .map(|i| format!(r"%SystemRoot%\p{i};C:\dir{i}"))
        .collect::<Vec<_>>()
        .join(";");
    assert!(old.len() > 4000);
    x.set(&old, REG_EXPAND_SZ);
    assert!(x.butler(&["add", "--dir", D]).status.success());
    assert!(x.butler(&["remove", "--dir", D]).status.success());
    assert_eq!(x.get().unwrap(), (old, REG_EXPAND_SZ));
}

#[test]
fn a_path_longer_than_cmd_can_use_is_changed_and_the_user_is_told() {
    let root = std::env::var("SystemRoot").unwrap();
    let x = Test::new();
    // The names are filled in before the length is judged, as a new terminal sees PATH.
    let list = |n: usize| {
        (0..n)
            .map(|i| format!(r"%SystemRoot%\p{i}"))
            .collect::<Vec<_>>()
            .join(";")
    };
    for (n, warned) in [(300, false), (700, true)] {
        let old = list(n);
        x.set(&old, REG_EXPAND_SZ);
        let o = x.butler(&["add", "--dir", D]);
        let t = text(&o);
        assert!(o.status.success(), "{t}");
        assert_eq!(t.contains("Warning: PATH is"), warned, "{n} entries: {t}");
        assert_eq!(
            x.get().unwrap().0,
            format!("{old};{D}"),
            "it still installs"
        );
        assert!(x.butler(&["remove", "--dir", D]).status.success());
        assert_eq!(x.get().unwrap().0, old);
        let expanded = old.replace("%SystemRoot%", &root).chars().count() + 1 + D.len();
        assert_eq!(warned, expanded > 8_191, "{n}: {expanded} characters");
    }
    // the warning also comes when the entry is there already: the value is what matters
    assert!(x.butler(&["add", "--dir", D]).status.success());
    let o = x.butler(&["add", "--dir", D]);
    assert!(
        text(&o).contains("already") && text(&o).contains("Warning: PATH is"),
        "{}",
        text(&o)
    );
}

#[test]
fn bad_folder_arguments_change_nothing() {
    let x = Test::new();
    x.set("a", REG_SZ);
    for bad in ["relative", r"C:\a;b", r"C:\%X%"] {
        assert!(!x.butler(&["add", "--dir", bad]).status.success(), "{bad}");
    }
    assert_eq!(x.get().unwrap().0, "a");
}

fn backup(x: &Test) -> RegKey {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(format!(r"{}\PathBackup", x.key))
        .unwrap()
}

#[test]
fn the_old_value_is_saved_before_a_write_and_can_be_restored() {
    let x = Test::new();
    let old = r"%SystemRoot%\system32;C:\x";
    x.set(old, REG_SZ);
    assert!(x.butler(&["add", "--dir", D]).status.success());
    let b = backup(&x).get_raw_value("Path").unwrap();
    assert_eq!(b.vtype, REG_SZ);
    assert_eq!(
        b.bytes.to_vec(),
        x.set_bytes(old),
        "the backup is the old raw value"
    );
    let o = x.butler(&["restore"]);
    assert!(o.status.success(), "{}", text(&o));
    assert_eq!(x.get().unwrap(), (old.to_string(), REG_SZ));
}

#[test]
fn a_missing_value_is_backed_up_as_missing() {
    let x = Test::new();
    assert!(x.butler(&["add", "--dir", D]).status.success());
    assert_eq!(backup(&x).get_value::<u32, _>("Missing").unwrap(), 1);
    assert!(x.butler(&["restore"]).status.success());
    assert!(x.get().is_none());
}

#[test]
fn restore_without_a_backup_says_so() {
    let x = Test::new();
    let o = x.butler(&["restore"]);
    assert!(
        !o.status.success() && text(&o).contains("no PATH backup"),
        "{}",
        text(&o)
    );
}

#[test]
fn a_nul_inside_the_path_is_refused() {
    let x = Test::new();
    let bytes: Vec<u8> = "a\0b"
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    x.key()
        .set_raw_value(
            "Path",
            &RegValue {
                bytes: bytes.clone().into(),
                vtype: REG_EXPAND_SZ,
            },
        )
        .unwrap();
    let o = x.butler(&["add", "--dir", D]);
    assert!(
        !o.status.success() && text(&o).contains("NUL"),
        "{}",
        text(&o)
    );
    assert_eq!(x.key().get_raw_value("Path").unwrap().bytes.to_vec(), bytes);
}

#[test]
fn install_folder_rules() {
    let x = Test::new();
    let ok = |args: &[&str]| x.butler(args).status.success();
    // "only for me": a full local path, no .., no drive root
    for bad in [
        "C:\\",
        "C:",
        "D:\\",
        r"C:\a\..\b",
        r"\\server\share\x",
        "rel",
    ] {
        assert!(!ok(&["check-dir", "--dir", bad]), "{bad}");
    }
    assert!(ok(&["check-dir", "--dir", r"C:\Tools\Butler"]));
    // "for everyone": the folder is fixed, so a folder cannot be given, and one that is not there is refused
    assert!(!ok(&[
        "check-dir",
        "--everyone",
        "--dir",
        r"C:\Tools\Butler"
    ]));
    assert!(!ok(&["check-dir"]));
    // a file can be checked only with --everyone, and only a plain name in that folder
    assert!(!ok(&["check-dir", "--file", "butler.exe"]));
    for bad in [r"..\x.exe", "a/b.exe", "..", "butler.exe:stream"] {
        let o = x.butler(&["check-dir", "--everyone", "--file", bad]);
        assert!(!o.status.success(), "{bad}: {}", text(&o));
    }
    let pf = std::env::var("ProgramFiles").unwrap();
    if !std::path::Path::new(&format!(r"{pf}\Butler")).exists() {
        let o = x.butler(&["check-dir", "--everyone"]);
        assert!(
            !o.status.success() && text(&o).contains("does not exist"),
            "{}",
            text(&o)
        );
    }
}
