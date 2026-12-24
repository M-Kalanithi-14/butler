//! Explorer right-click menu entries (SPEC-004 FR-9). Per user: keys under HKCU\Software\Classes,
//! so no administrator rights are needed (NFR-3). Every entry starts Alfred, never a console program,
//! so no console window flashes up. Windows only; other systems get a "not supported" error.
use butler_types::Error;
use std::path::Path;

/// Where the menu goes, relative to HKCU. Test builds may move it (see [`root`]).
const DEFAULT_ROOT: &str = r"Software\Classes";

/// The three places that get a "Butler" submenu: files, folders, and the background of a folder.
const TARGETS: [&str; 3] = [
    r"*\shell\Butler",
    r"Directory\shell\Butler",
    r"Directory\Background\shell\Butler",
];

/// (submenu key, verb key, label, arguments after the Alfred exe). `%1` is the item Explorer passes,
/// `%V` the background folder. Folder paths get `\.` added: a drive root such as `C:\` would
/// otherwise end in a backslash, which Windows reads as an escaped quote.
const VERBS: [(&str, &str, &str, &str); 8] = [
    (
        TARGETS[0],
        "10-save",
        "Save a version",
        r#"--action save "%1""#,
    ),
    (
        TARGETS[0],
        "20-history",
        "Show history in Alfred",
        r#"--history "%1""#,
    ),
    (TARGETS[0], "30-lock", "Lock", r#"--action lock "%1""#),
    (TARGETS[0], "40-unlock", "Unlock", r#"--action unlock "%1""#),
    (TARGETS[1], "10-open", "Open in Alfred", r#"--open "%1\.""#),
    (
        TARGETS[1],
        "20-save",
        "Save a version of this folder",
        r#"--action save "%1\.""#,
    ),
    (TARGETS[2], "10-open", "Open in Alfred", r#"--open "%V\.""#),
    (
        TARGETS[2],
        "20-save",
        "Save a version of this folder",
        r#"--action save "%V\.""#,
    ),
];

/// Registry values to write: (key relative to the root, value name ("" = the default value), data).
pub fn plan(alfred: &Path) -> Vec<(String, &'static str, String)> {
    let mut out = vec![];
    for t in TARGETS {
        out.push((t.to_string(), "MUIVerb", "Butler".to_string()));
        out.push((t.to_string(), "SubCommands", String::new()));
    }
    for (group, verb, label, args) in VERBS {
        let key = format!(r"{group}\shell\{verb}");
        out.push((key.clone(), "", label.to_string()));
        out.push((
            format!(r"{key}\command"),
            "",
            format!("\"{}\" {args}", alfred.display()),
        ));
    }
    out
}

/// Result of [`status`]: `installed` is true when every Butler key exists; `missing` lists the others.
#[derive(Debug)]
pub struct Status {
    pub installed: bool,
    pub missing: Vec<String>,
}

fn root() -> String {
    #[cfg(feature = "test-hooks")]
    if let Some(r) = std::env::var_os("BUTLER_SHELL_TEST_ROOT") {
        return r.to_string_lossy().into_owned();
    }
    DEFAULT_ROOT.to_string()
}

/// Writes the menu, replacing an older Butler menu. Returns the number of entries.
pub fn install(alfred: &Path) -> Result<usize, Error> {
    imp::install_at(&root(), alfred)
}

/// Removes every Butler entry. Missing entries are not an error.
pub fn uninstall() -> Result<(), Error> {
    imp::uninstall_at(&root())
}

/// Checks that every Butler key is present (not the command text; `install` writes that).
pub fn status() -> Result<Status, Error> {
    imp::status_at(&root())
}

/// True where the menu exists (Windows).
pub fn supported() -> bool {
    cfg!(windows)
}

/// The error for systems without the menu.
pub fn unsupported() -> Error {
    Error::User("the Explorer menu is available on Windows only".into())
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::io::{self, ErrorKind};
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};

    fn io_err(path: &str, e: io::Error) -> Error {
        Error::Io {
            path: path.into(),
            source: e,
        }
    }

    pub fn install_at(root: &str, alfred: &Path) -> Result<usize, Error> {
        if !alfred.is_file() {
            return Err(Error::User(format!(
                "Alfred was not found at {}; install Alfred or pass --alfred <path>",
                alfred.display()
            )));
        }
        uninstall_at(root)?;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        for (key, name, data) in plan(alfred) {
            let path = format!(r"{root}\{key}");
            let (k, _) = hkcu.create_subkey(&path).map_err(|e| io_err(&path, e))?;
            k.set_value(name, &data).map_err(|e| io_err(&path, e))?;
        }
        Ok(VERBS.len())
    }

    pub fn uninstall_at(root: &str) -> Result<(), Error> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        for t in TARGETS {
            let path = format!(r"{root}\{t}");
            match hkcu.delete_subkey_all(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) => return Err(io_err(&path, e)),
            }
        }
        Ok(())
    }

    pub fn status_at(root: &str) -> Result<Status, Error> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let mut missing: Vec<String> = vec![];
        for (key, _, _) in plan(Path::new("")) {
            if !missing.contains(&key) && hkcu.open_subkey(format!(r"{root}\{key}")).is_err() {
                missing.push(key);
            }
        }
        Ok(Status {
            installed: missing.is_empty(),
            missing,
        })
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;

    pub fn install_at(_root: &str, _alfred: &Path) -> Result<usize, Error> {
        Err(super::unsupported())
    }

    pub fn uninstall_at(_root: &str) -> Result<(), Error> {
        Err(super::unsupported())
    }

    pub fn status_at(_root: &str) -> Result<Status, Error> {
        Err(super::unsupported())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_has_every_key_and_exact_command() {
        let alfred = Path::new(r"C:\Program Files\Alfred\butler-desktop.exe");
        let p = plan(alfred);
        let get = |key: &str, name: &str| {
            p.iter()
                .find(|(k, n, _)| k == key && *n == name)
                .map(|(_, _, d)| d.clone())
        };
        let exe = r"C:\Program Files\Alfred\butler-desktop.exe";
        assert_eq!(get(r"*\shell\Butler", "MUIVerb").as_deref(), Some("Butler"));
        assert_eq!(get(r"*\shell\Butler", "SubCommands").as_deref(), Some(""));
        assert_eq!(
            get(r"*\shell\Butler\shell\10-save", "").as_deref(),
            Some("Save a version")
        );
        assert_eq!(
            get(r"*\shell\Butler\shell\10-save\command", "").unwrap(),
            format!(r#""{exe}" --action save "%1""#)
        );
        assert_eq!(
            get(r"*\shell\Butler\shell\20-history\command", "").unwrap(),
            format!(r#""{exe}" --history "%1""#)
        );
        assert_eq!(
            get(r"*\shell\Butler\shell\30-lock\command", "").unwrap(),
            format!(r#""{exe}" --action lock "%1""#)
        );
        assert_eq!(
            get(r"*\shell\Butler\shell\40-unlock\command", "").unwrap(),
            format!(r#""{exe}" --action unlock "%1""#)
        );
        assert_eq!(
            get(r"Directory\shell\Butler\shell\10-open\command", "").unwrap(),
            format!(r#""{exe}" --open "%1\.""#)
        );
        assert_eq!(
            get(r"Directory\shell\Butler\shell\20-save\command", "").unwrap(),
            format!(r#""{exe}" --action save "%1\.""#)
        );
        assert_eq!(
            get(
                r"Directory\Background\shell\Butler\shell\10-open\command",
                ""
            )
            .unwrap(),
            format!(r#""{exe}" --open "%V\.""#)
        );
        assert_eq!(
            get(
                r"Directory\Background\shell\Butler\shell\20-save\command",
                ""
            )
            .unwrap(),
            format!(r#""{exe}" --action save "%V\.""#)
        );
        // 3 submenus x 2 values, and 8 verbs x (label + command).
        assert_eq!(p.len(), 3 * 2 + 8 * 2);
    }

    #[test]
    fn plan_quotes_paths_with_spaces_and_unicode() {
        let p = plan(Path::new(r"D:\Mína's dir\Alfred Pro\alfred.exe"));
        let cmd = p
            .iter()
            .find(|(k, _, _)| k == r"*\shell\Butler\shell\10-save\command")
            .map(|(_, _, d)| d.clone())
            .unwrap();
        assert_eq!(
            cmd,
            r#""D:\Mína's dir\Alfred Pro\alfred.exe" --action save "%1""#
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn other_systems_refuse_with_a_clear_message() {
        let e = install(Path::new("/bin/true")).unwrap_err();
        assert!(e.to_string().contains("Windows only"), "{e}");
        assert!(uninstall().is_err());
        assert!(status().is_err());
    }

    #[cfg(windows)]
    #[test]
    fn install_status_uninstall_use_the_test_root() {
        let root = format!(r"Software\ButlerTest\unit-{}\Classes", std::process::id());
        let alfred = std::env::current_exe().unwrap();
        let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
        let n = imp::install_at(&root, &alfred).unwrap();
        assert_eq!(n, 8);
        for (key, name, data) in plan(&alfred) {
            let k = hkcu.open_subkey(format!(r"{root}\{key}")).unwrap();
            let v: String = k.get_value(name).unwrap();
            assert_eq!(v, data, "{key} {name}");
        }
        assert!(imp::status_at(&root).unwrap().installed);
        imp::uninstall_at(&root).unwrap();
        assert!(!imp::status_at(&root).unwrap().installed);
        assert!(hkcu.open_subkey(format!(r"{root}\*\shell\Butler")).is_err());
        let _ = hkcu.delete_subkey_all(format!(r"Software\ButlerTest\unit-{}", std::process::id()));
    }
}
