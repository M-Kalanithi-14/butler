//! Windows environment work for the installer (SPEC-004 FR-25): `butler path add|remove` edits the PATH
//! value in the registry, and the elevated `butler update` starts itself through Windows (runas).
//! The text rules are plain functions that run on every system; only the registry and Windows calls are Windows-only.
use butler_types::Error;
use std::path::Path;

/// Longest value Windows keeps for one environment variable, in characters.
#[cfg_attr(not(windows), allow(dead_code))] // only the Windows code and the tests use the rules
pub const MAX_LEN: usize = 32_767;

/// Longest PATH, with its %NAMES% filled in, that Command Prompt (cmd.exe) can use. Found by trying: at 8,191 characters
/// a program is found by its name, at 8,192 nothing is, wherever its folder stands. It is the limit of a cmd.exe line.
pub const CMD_MAX: usize = 8_191;

/// A new terminal gets the system PATH, then the user PATH (both with their %NAMES% filled in). The warning for the
/// user when Command Prompt cannot use that, else None. Butler still works in PowerShell and Git Bash.
#[cfg_attr(not(windows), allow(dead_code))]
fn cmd_warning(system: &str, user: &str) -> Option<String> {
    let n = system.chars().count()
        + user.chars().count()
        + usize::from(!system.is_empty() && !user.is_empty());
    (n > CMD_MAX).then(|| {
        format!(
            "Warning: PATH is {n} characters long once its %NAMES% are filled in (system and user together). Command Prompt \
             (cmd.exe) cannot find any program by name when PATH is longer than {CMD_MAX}, so `butler` will not run there. \
             PowerShell and Git Bash are not affected. Butler did not shorten PATH; remove entries you no longer need."
        )
    })
}

/// Entry text for comparing: no quotes, no spaces around, no trailing slash, lower case.
fn norm(e: &str) -> String {
    let t = e.trim().trim_matches('"').trim();
    t.trim_end_matches(['\\', '/']).to_lowercase()
}

/// `value` with `dir` added at the end; None when `dir` is already an entry. Nothing else is touched.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn add_to(value: &str, dir: &str) -> Option<String> {
    let want = norm(dir);
    if value.split(';').any(|e| norm(e) == want) {
        return None;
    }
    Some(if value.is_empty() {
        dir.to_string()
    } else if value.ends_with(';') {
        format!("{value}{dir};") // keeps the trailing empty entry, so removing gives the old value back
    } else {
        format!("{value};{dir}")
    })
}

/// `value` without the entries equal to `dir`; None when there is none. Other entries (also empty ones) and their order stay.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn remove_from(value: &str, dir: &str) -> Option<String> {
    let want = norm(dir);
    let kept: Vec<&str> = value.split(';').filter(|e| norm(e) != want).collect();
    let out = kept.join(";");
    (out != value).then_some(out)
}

#[cfg_attr(not(windows), allow(dead_code))]
fn check_dir(dir: &str) -> Result<(), Error> {
    if dir.trim().is_empty() || dir.contains([';', '%', '"']) || !Path::new(dir).is_absolute() {
        return Err(Error::User(format!(
            "--dir must be a full folder path without ; % or quote characters (got {dir:?}); nothing changed"
        )));
    }
    Ok(())
}

#[cfg(windows)]
fn too_long(n: usize) -> Error {
    Error::User(format!(
        "the PATH would be {n} characters; Windows keeps at most {MAX_LEN}. Nothing was changed. \
         Remove entries you no longer need from PATH, then try again"
    ))
}

/// What a `path` call did, for the message.
pub struct PathResult {
    pub changed: bool,
    pub text: String,
}

#[cfg(not(windows))]
pub fn path_cmd(_add: bool, _system: bool, _dir: &str) -> Result<PathResult, Error> {
    Err(Error::User(
        "`butler path` works only on Windows; nothing changed".into(),
    ))
}
#[cfg(not(windows))]
pub fn restore_cmd(_system: bool) -> Result<PathResult, Error> {
    path_cmd(true, false, "")
}
#[cfg(not(windows))]
pub fn check_dir_cmd(
    _dir: Option<&str>,
    _everyone: bool,
    _file: Option<&str>,
) -> Result<String, Error> {
    path_cmd(true, false, "").map(|r| r.text)
}
#[cfg(not(windows))]
pub fn protected_program(_exe: &Path) -> bool {
    false
}
#[cfg(not(windows))]
pub fn set_uninstall_version(_exe: &Path, _version: &str) {}

/// Why an elevated run did not happen: the user said no, or Windows could not start it.
#[derive(Debug, PartialEq)]
pub enum Elevation {
    #[cfg_attr(not(windows), allow(dead_code))]
    Refused,
    Failed(String),
}

#[cfg(not(windows))]
pub fn run_elevated(_exe: &Path, _args: &str) -> Result<i32, Elevation> {
    Err(Elevation::Failed("only on Windows".into()))
}

#[cfg(windows)]
pub use win::{
    check_dir_cmd, path_cmd, protected_program, restore_cmd, run_elevated, set_uninstall_version,
};

#[cfg(windows)]
mod win {
    use super::*;
    use std::ffi::c_void;
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::MetadataExt;
    use std::path::{Component, PathBuf};
    use winreg::{
        enums::{
            RegType, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE, REG_EXPAND_SZ,
            REG_SZ,
        },
        RegKey, RegValue,
    };

    const USER_KEY: &str = "Environment";
    const SYSTEM_KEY: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment";
    const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Butler";
    const BACKUP_KEY: &str = r"SOFTWARE\Butler\PathBackup";

    /// Test builds may move all registry work under HKCU\<this key> (BUTLER_PATH_TEST_KEY); real builds cannot.
    fn test_key() -> Option<String> {
        #[cfg(feature = "test-hooks")]
        {
            std::env::var("BUTLER_PATH_TEST_KEY")
                .ok()
                .filter(|k| !k.is_empty())
        }
        #[cfg(not(feature = "test-hooks"))]
        {
            None
        }
    }

    fn reg_err(what: &str, e: io::Error) -> Error {
        let hint = if e.raw_os_error() == Some(5) {
            "; run this from a terminal opened with \"Run as administrator\""
        } else {
            ""
        };
        Error::User(format!("{what}: {e}{hint}. Nothing was changed"))
    }

    fn decode(v: &RegValue) -> Result<String, Error> {
        let b = &v.bytes;
        let bad = || Error::User("the PATH value is not readable text; nothing was changed".into());
        if !b.len().is_multiple_of(2) {
            return Err(bad());
        }
        let mut u: Vec<u16> = b
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        while u.last() == Some(&0) {
            u.pop();
        }
        if u.contains(&0) {
            return Err(Error::User(
                "the PATH value has a NUL character inside it, which Windows programs read as its end; \
                 Butler will not change it. Nothing was changed"
                    .into(),
            ));
        }
        String::from_utf16(&u).map_err(|_| bad())
    }

    fn encode(s: &str, vtype: RegType) -> RegValue<'static> {
        let bytes = s
            .encode_utf16()
            .chain([0u16])
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<u8>>();
        RegValue {
            bytes: bytes.into(),
            vtype,
        }
    }

    fn read_raw(key: &RegKey) -> Result<Option<RegValue<'static>>, Error> {
        match key.get_raw_value("Path") {
            Ok(v) => Ok(Some(v)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(reg_err("cannot read PATH", e)),
        }
    }

    /// Where the backup of the last PATH write goes: HKLM\SOFTWARE\Butler\PathBackup (system) or HKCU\... (user).
    fn backup_key(system: bool) -> io::Result<RegKey> {
        let (hive, path) = match (test_key(), system) {
            (Some(k), _) => (HKEY_CURRENT_USER, format!(r"{k}\PathBackup")),
            (None, true) => (HKEY_LOCAL_MACHINE, BACKUP_KEY.to_string()),
            (None, false) => (HKEY_CURRENT_USER, BACKUP_KEY.to_string()),
        };
        RegKey::predef(hive)
            .create_subkey_with_flags(path, KEY_READ | KEY_SET_VALUE)
            .map(|t| t.0)
    }

    /// Saves the raw old value and type, reads it back and compares. The last backup only is kept.
    fn save_backup(system: bool, old: &Option<RegValue<'static>>) -> Result<(), Error> {
        let fail = |e: io::Error| reg_err("cannot save the PATH backup", e);
        let k = backup_key(system).map_err(fail)?;
        let _ = k.delete_value("Path");
        let _ = k.delete_value("Missing");
        match old {
            Some(v) => k.set_raw_value("Path", v).map_err(fail)?,
            None => k.set_value("Missing", &1u32).map_err(fail)?,
        }
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = k.set_value("Time", &format!("{secs} (seconds since 1970)"));
        let back = k.get_raw_value("Path").ok();
        if &back != old {
            return Err(Error::User(
                "the PATH backup does not read back the same; nothing was changed".into(),
            ));
        }
        Ok(())
    }

    /// Back up the old value, write `new` (None deletes the value), read it back, and put the old value back
    /// if it is not what was meant.
    fn write_checked(
        key: &RegKey,
        system: bool,
        old: &Option<RegValue<'static>>,
        new: Option<RegValue<'static>>,
    ) -> Result<(), Error> {
        save_backup(system, old)?;
        let put = |v: &Option<RegValue<'static>>| match v {
            Some(v) => key.set_raw_value("Path", v),
            None => match key.delete_value("Path") {
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                r => r,
            },
        };
        let r = put(&new);
        let now = read_raw(key);
        if r.is_ok() && matches!(&now, Ok(n) if n == &new) {
            return Ok(());
        }
        let undone = put(old).is_ok() && matches!(read_raw(key), Ok(n) if &n == old);
        Err(Error::User(format!(
            "the PATH was not written as meant{}; {}",
            r.err().map(|e| format!(" ({e})")).unwrap_or_default(),
            if undone {
                "the old value was put back, nothing is changed"
            } else {
                "the old value could NOT be put back; run `butler path restore` (add --system for the system PATH)"
            }
        )))
    }

    /// Adds or removes `dir` in the PATH value of `key`, keeping its type. Never writes an empty value.
    /// Reads the value again just before the write; if it changed meanwhile, starts again once.
    fn edit(key: &RegKey, system: bool, add: bool, dir: &str) -> Result<bool, Error> {
        for attempt in 0..2 {
            let first = read_raw(key)?;
            let (cur, vtype) = match &first {
                None => (String::new(), REG_EXPAND_SZ),
                Some(v) if v.vtype == REG_SZ || v.vtype == REG_EXPAND_SZ => {
                    (decode(v)?, v.vtype.clone())
                }
                Some(v) => {
                    return Err(Error::User(format!(
                        "the PATH value has type {:?}, not text; Butler will not change it. Nothing was changed",
                        v.vtype
                    )))
                }
            };
            let new = if add {
                let Some(new) = add_to(&cur, dir) else {
                    return Ok(false);
                };
                if new.chars().count() > MAX_LEN {
                    return Err(too_long(new.chars().count()));
                }
                Some(encode(&new, vtype))
            } else {
                let Some(new) = remove_from(&cur, dir) else {
                    return Ok(false);
                };
                // Only our entry was in it: the value was not there before the install.
                (!new.is_empty()).then(|| encode(&new, vtype))
            };
            if read_raw(key)? != first {
                if attempt == 0 {
                    continue;
                }
                return Err(Error::User(
                    "the PATH was changed by another program while Butler worked on it; nothing was changed. \
                     Run the command again"
                        .into(),
                ));
            }
            write_checked(key, system, &first, new)?;
            return Ok(true);
        }
        unreachable!()
    }

    #[link(name = "user32")]
    extern "system" {
        fn SendMessageTimeoutW(
            hwnd: isize,
            msg: u32,
            wparam: usize,
            lparam: *const u16,
            flags: u32,
            timeout: u32,
            result: *mut usize,
        ) -> isize;
    }

    /// Tells running programs (Explorer) that the environment changed. Returns false if nobody answered.
    fn broadcast() -> bool {
        let text: Vec<u16> = "Environment\0".encode_utf16().collect();
        let mut out = 0usize;
        // HWND_BROADCAST, WM_SETTINGCHANGE, SMTO_ABORTIFHUNG, 5 s for each window
        let r = unsafe {
            SendMessageTimeoutW(
                0xffff,
                0x1A,
                0,
                text.as_ptr(),
                2,
                5000,
                &mut out as *mut usize,
            )
        };
        r != 0
    }

    fn env_key(system: bool) -> Result<RegKey, Error> {
        match (test_key(), system) {
            (Some(k), _) => RegKey::predef(HKEY_CURRENT_USER)
                .create_subkey_with_flags(k, KEY_READ | KEY_SET_VALUE)
                .map(|t| t.0),
            (None, true) => RegKey::predef(HKEY_LOCAL_MACHINE)
                .open_subkey_with_flags(SYSTEM_KEY, KEY_READ | KEY_SET_VALUE),
            (None, false) => RegKey::predef(HKEY_CURRENT_USER)
                .open_subkey_with_flags(USER_KEY, KEY_READ | KEY_SET_VALUE),
        }
        .map_err(|e| reg_err("cannot open the PATH key", e))
    }

    /// `s` with its %NAMES% filled in, as a new terminal will see it.
    fn expand(s: &str) -> String {
        let src = wide(s);
        let n = unsafe { ExpandEnvironmentStringsW(src.as_ptr(), std::ptr::null_mut(), 0) };
        let mut out = vec![0u16; n as usize];
        let n = unsafe { ExpandEnvironmentStringsW(src.as_ptr(), out.as_mut_ptr(), n) } as usize;
        String::from_utf16_lossy(&out[..n.saturating_sub(1)])
    }

    /// The warning about the PATH that stands in the registry now (None: fine, or not readable). In a real run the
    /// user PATH is that of the account of this process, which an install "for everyone" may not run as: the number
    /// is then close, not exact.
    fn cmd_note() -> Option<String> {
        let read = |system: bool| {
            let v = read_raw(&env_key(system).ok()?).ok()??;
            Some(expand(&decode(&v).ok()?))
        };
        let user = if test_key().is_some() {
            None
        } else {
            read(false)
        };
        cmd_warning(&read(true)?, &user.unwrap_or_default())
    }

    fn finish(changed: bool, mut text: String) -> PathResult {
        if changed && test_key().is_none() && !broadcast() {
            text.push_str(
                " Windows did not answer in time; programs that are already open may need a sign-out to see it.",
            );
        }
        PathResult { changed, text }
    }

    pub fn path_cmd(add: bool, system: bool, dir: &str) -> Result<PathResult, Error> {
        check_dir(dir)?;
        // The system PATH is read by programs that run with administrator rights: only the one protected folder goes in.
        if add && system && test_key().is_none() {
            let want = everyone_dir()?;
            if norm(dir) != norm(&want.to_string_lossy()) {
                return Err(Error::User(format!(
                    "only {} may be added to the system PATH; nothing was changed",
                    want.display()
                )));
            }
            check_everyone(Some("butler.exe"))?;
        }
        let key = env_key(system)?;
        let who = if system { "system" } else { "user" };
        let changed = edit(&key, system, add, dir)?;
        let text = match (add, changed) {
            (true, true) => format!("Added {dir} to the {who} PATH."),
            (true, false) => format!("{dir} is already in the {who} PATH; nothing changed."),
            (false, true) => format!("Removed {dir} from the {who} PATH."),
            (false, false) => format!("{dir} is not in the {who} PATH; nothing changed."),
        };
        let mut r = finish(changed, text);
        if let Some(w) = add.then(cmd_note).flatten() {
            r.text = format!("{}\n{w}", r.text);
        }
        Ok(r)
    }

    /// `butler path restore`: puts the backup of the last PATH write back.
    pub fn restore_cmd(system: bool) -> Result<PathResult, Error> {
        let b = backup_key(system).map_err(|e| reg_err("cannot open the PATH backup", e))?;
        let want: Option<RegValue<'static>> = match b.get_raw_value("Path") {
            Ok(v) => Some(v),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if b.get_value::<u32, _>("Missing").is_err() {
                    return Err(Error::User("there is no PATH backup to restore".into()));
                }
                None
            }
            Err(e) => return Err(reg_err("cannot read the PATH backup", e)),
        };
        if let Some(v) = &want {
            if v.vtype != REG_SZ && v.vtype != REG_EXPAND_SZ {
                return Err(Error::User(
                    "the PATH backup is not text; nothing was changed".into(),
                ));
            }
            decode(v)?;
        }
        let key = env_key(system)?;
        let cur = read_raw(&key)?;
        // save_backup replaces the backup by the current value; the one restored is kept in `want`.
        write_checked(&key, system, &cur, want)?;
        Ok(finish(
            true,
            format!(
                "Put the backup back as the {} PATH. Close all terminal windows and open a new one.",
                if system { "system" } else { "user" }
            ),
        ))
    }

    fn same_dir(a: &str, b: &Path) -> bool {
        norm(a) == norm(&b.to_string_lossy())
    }

    /// After an update the entry in Windows "Installed apps" must show the new version. Only the entry
    /// that the Butler installer made for this folder is changed (found by its InstallLocation). Best effort.
    pub fn set_uninstall_version(exe: &Path, version: &str) {
        let Some(dir) = exe.parent() else { return };
        let hives: Vec<(RegKey, String)> = match test_key() {
            Some(k) => vec![(
                RegKey::predef(HKEY_CURRENT_USER),
                format!(r"{k}\Uninstall\Butler"),
            )],
            None => vec![
                (RegKey::predef(HKEY_LOCAL_MACHINE), UNINSTALL_KEY.into()),
                (RegKey::predef(HKEY_CURRENT_USER), UNINSTALL_KEY.into()),
            ],
        };
        for (hive, path) in hives {
            let Ok(k) = hive.open_subkey_with_flags(&path, KEY_READ | KEY_SET_VALUE) else {
                continue;
            };
            if k.get_value::<String, _>("InstallLocation")
                .is_ok_and(|l| same_dir(&l, dir))
            {
                let _ = k.set_value("DisplayVersion", &version);
            }
        }
    }

    // ---- the one protected folder ------------------------------------------------------------------------

    #[repr(C)]
    struct Guid(u32, u16, u16, [u8; 8]);
    #[repr(C)]
    struct AclSize {
        ace_count: u32,
        bytes_in_use: u32,
        bytes_free: u32,
    }
    #[repr(C)]
    struct AceHeader {
        kind: u8,
        flags: u8,
        size: u16,
    }

    #[link(name = "shell32")]
    extern "system" {
        fn SHGetKnownFolderPath(
            id: *const Guid,
            flags: u32,
            token: isize,
            out: *mut *mut u16,
        ) -> i32;
        fn ShellExecuteExW(info: *mut ShellExecuteInfoW) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn ExpandEnvironmentStringsW(src: *const u16, dst: *mut u16, size: u32) -> u32;
    }
    #[link(name = "ole32")]
    extern "system" {
        fn CoTaskMemFree(p: *mut c_void);
        fn CoInitializeEx(reserved: *mut c_void, flags: u32) -> i32;
    }
    #[link(name = "advapi32")]
    extern "system" {
        fn GetNamedSecurityInfoW(
            name: *const u16,
            kind: u32,
            info: u32,
            owner: *mut *mut c_void,
            group: *mut *mut c_void,
            dacl: *mut *mut c_void,
            sacl: *mut *mut c_void,
            sd: *mut *mut c_void,
        ) -> u32;
        fn GetAclInformation(acl: *mut c_void, out: *mut AclSize, len: u32, class: u32) -> i32;
        fn GetAce(acl: *mut c_void, index: u32, ace: *mut *mut AceHeader) -> i32;
        fn ConvertSidToStringSidW(sid: *mut c_void, out: *mut *mut u16) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(p: *mut c_void) -> *mut c_void;
        fn WaitForSingleObject(h: isize, ms: u32) -> u32;
        fn GetExitCodeProcess(h: isize, code: *mut u32) -> i32;
        fn CloseHandle(h: isize) -> i32;
    }

    unsafe fn take_wide(p: *mut u16, free: impl Fn(*mut c_void)) -> String {
        let mut n = 0;
        while *p.add(n) != 0 {
            n += 1;
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
        free(p as *mut c_void);
        s
    }

    /// The real Program Files folder of 64-bit programs, asked from Windows (not from an environment variable).
    fn program_files() -> Result<PathBuf, Error> {
        // FOLDERID_ProgramFilesX64
        let id = Guid(
            0x6D80_9377,
            0x6AF0,
            0x444B,
            [0x89, 0x57, 0xA3, 0x77, 0x3F, 0x02, 0x20, 0x0E],
        );
        let mut p: *mut u16 = std::ptr::null_mut();
        let hr = unsafe { SHGetKnownFolderPath(&id, 0, 0, &mut p) };
        if hr != 0 || p.is_null() {
            return Err(Error::User(
                "Windows did not tell where Program Files is; nothing was changed".into(),
            ));
        }
        Ok(PathBuf::from(unsafe { take_wide(p, |q| CoTaskMemFree(q)) }))
    }

    /// The only folder of an install "for everyone": Program Files\Butler.
    fn everyone_dir() -> Result<PathBuf, Error> {
        Ok(program_files()?.join("Butler"))
    }

    /// Some component of `p` that exists is a link or a junction.
    pub(super) fn has_reparse_point(p: &Path) -> bool {
        let mut cur = PathBuf::new();
        for c in p.components() {
            cur.push(c);
            if let Ok(m) = std::fs::symlink_metadata(&cur) {
                if m.file_attributes() & 0x400 != 0 {
                    return true;
                }
            }
        }
        false
    }

    fn sid_text(sid: *mut c_void) -> Option<String> {
        let mut s: *mut u16 = std::ptr::null_mut();
        if unsafe { ConvertSidToStringSidW(sid, &mut s) } == 0 || s.is_null() {
            return None;
        }
        Some(unsafe {
            take_wide(s, |q| {
                LocalFree(q);
            })
        })
    }

    /// SYSTEM, Administrators, TrustedInstaller: the only owners and the only writers of the folder.
    const OWNERS: [&str; 3] = [
        "S-1-5-18",
        "S-1-5-32-544",
        "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464",
    ];

    /// Judges an owner and a DACL (the pointers stay valid as long as their security descriptor lives).
    /// Allowed: owner in OWNERS; every "allowed" entry that gives a write, delete, change-rights or take-ownership
    /// right (also by generic rights) belongs to OWNERS, or to CREATOR OWNER when it is inherit-only. Refused: no
    /// owner, a NULL DACL (everybody), any entry type but plain allow and deny, and anything that cannot be read.
    pub(super) fn judge(owner: *mut c_void, dacl: *mut c_void) -> Result<(), String> {
        // FILE_WRITE_DATA|APPEND|WRITE_EA|DELETE_CHILD|WRITE_ATTRIBUTES, DELETE, WRITE_DAC, WRITE_OWNER,
        // MAXIMUM_ALLOWED, GENERIC_ALL, GENERIC_WRITE
        const WRITE: u32 = 0x2
            | 0x4
            | 0x10
            | 0x40
            | 0x100
            | 0x1_0000
            | 0x4_0000
            | 0x8_0000
            | 0x200_0000
            | 0x1000_0000
            | 0x4000_0000;
        if owner.is_null() {
            return Err("it has no owner".into());
        }
        let o = sid_text(owner).ok_or("its owner cannot be read")?;
        if !OWNERS.contains(&o.as_str()) {
            return Err(format!(
                "it is owned by {o}, not by SYSTEM, Administrators or TrustedInstaller. If nobody changed the owner on purpose, \
                 Windows may do this because the policy \"System objects: Default owner for objects created by members of the \
                 Administrators group\" is set to \"Object creator\": change it to \"Administrators group\", or choose \"Only for me\""
            ));
        }
        if dacl.is_null() {
            return Err("it has no access list, which means everybody may do everything".into());
        }
        let mut size = AclSize {
            ace_count: 0,
            bytes_in_use: 0,
            bytes_free: 0,
        };
        if unsafe { GetAclInformation(dacl, &mut size, std::mem::size_of::<AclSize>() as u32, 2) }
            == 0
        {
            return Err("its access list cannot be read".into());
        }
        for i in 0..size.ace_count {
            let mut ace: *mut AceHeader = std::ptr::null_mut();
            if unsafe { GetAce(dacl, i, &mut ace) } == 0 || ace.is_null() {
                return Err("an entry of its access list cannot be read".into());
            }
            let (kind, flags) = unsafe { ((*ace).kind, (*ace).flags) };
            match kind {
                1 => continue, // a deny entry grants nothing
                0 => {}
                k => {
                    return Err(format!(
                        "its access list has an entry of type {k}, which Butler does not judge"
                    ))
                }
            }
            // ACCESS_ALLOWED_ACE: header, mask, then the SID
            let (mask, sid) = unsafe {
                (
                    *(ace.cast::<u8>().add(4) as *const u32),
                    ace.cast::<u8>().add(8),
                )
            };
            if mask & WRITE == 0 {
                continue;
            }
            let who =
                sid_text(sid as *mut c_void).ok_or("an entry of its access list cannot be read")?;
            let creator_owner_inherit_only = who == "S-1-3-0" && flags & 0x08 != 0;
            if !OWNERS.contains(&who.as_str()) && !creator_owner_inherit_only {
                return Err(format!("{who} may change it (rights {mask:#x})"));
            }
        }
        Ok(())
    }

    /// Reads owner and DACL of a folder or file from the disk and judges them.
    pub(super) fn judge_path(path: &Path) -> Result<(), String> {
        let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let (mut owner, mut dacl, mut sd) = (
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        let n = std::ptr::null_mut();
        // SE_FILE_OBJECT, OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION
        let rc = unsafe {
            GetNamedSecurityInfoW(
                name.as_ptr(),
                1,
                1 | 4,
                &mut owner,
                n,
                &mut dacl,
                n,
                &mut sd,
            )
        };
        if rc != 0 {
            return Err(format!(
                "its owner and access list cannot be read (error {rc})"
            ));
        }
        let r = judge(owner, dacl);
        unsafe { LocalFree(sd) };
        r
    }

    /// The rules of the folder of an install "for everyone": Program Files\Butler, no link on the way, owned and
    /// writable only by SYSTEM, Administrators and TrustedInstaller. The installer creates it first (it then
    /// inherits from Program Files); this is run after that and before anything in it is trusted. With `file`
    /// (a plain name), that file in the folder is judged the same way: a file moved in from elsewhere keeps its own rights.
    fn check_everyone(file: Option<&str>) -> Result<String, Error> {
        let dir = everyone_dir()?;
        let target = file.map_or_else(|| dir.clone(), |f| dir.join(f));
        let no = |why: String| {
            Err(Error::User(format!(
                "{} cannot be used: {why}. Nothing was changed",
                target.display()
            )))
        };
        let plain = |f: &str| {
            matches!(
                Path::new(f).components().collect::<Vec<_>>()[..],
                [Component::Normal(_)]
            ) && !f.contains(':')
        };
        if file.is_some_and(|f| !plain(f)) {
            return no("it is not a plain file name".into());
        }
        if !target.exists() {
            return no("it does not exist".into());
        }
        if has_reparse_point(&target) {
            return no("a link or junction is on the way to it".into());
        }
        match judge_path(&dir).and_then(|()| judge_path(&target)) {
            Ok(()) => Ok(format!("{} is protected.", target.display())),
            Err(why) => no(why),
        }
    }

    /// The rules of the folder of an install "only for me": a full local path, no `..`, not a drive root.
    fn check_user(dir: &str) -> Result<String, Error> {
        let no = |why: &str| {
            Err(Error::User(format!(
                "{dir} cannot be used: {why}. Nothing was changed"
            )))
        };
        let trimmed = dir.trim_end_matches(['\\', '/']);
        if trimmed.len() == 2 && trimmed.ends_with(':') {
            return no("a drive root cannot hold Butler; choose a folder");
        }
        let p = PathBuf::from(trimmed);
        if !p.is_absolute() || trimmed.starts_with(r"\\") || trimmed.starts_with("//") {
            return no("it must be a full path on a local drive (like C:\\Tools\\Butler)");
        }
        if p.components().any(|c| {
            matches!(
                c,
                std::path::Component::ParentDir | std::path::Component::CurDir
            )
        }) {
            return no("it must not contain .. or .");
        }
        Ok("The folder is allowed.".into())
    }

    /// `butler path check-dir`: `--everyone` checks the one folder of an install for everyone (and `--file` a file in it),
    /// else `--dir` is checked.
    pub fn check_dir_cmd(
        dir: Option<&str>,
        everyone: bool,
        file: Option<&str>,
    ) -> Result<String, Error> {
        match (everyone, dir) {
            (true, None) => check_everyone(file),
            (false, Some(d)) if file.is_none() => check_user(d),
            _ => Err(Error::User(
                "give either --everyone (the folder is fixed, --file is allowed) or --dir <folder>"
                    .into(),
            )),
        }
    }

    /// Is `exe` a file in Program Files\Butler, and are folder and file protected? Only then it is started with
    /// administrator rights.
    pub fn protected_program(exe: &Path) -> bool {
        let (Ok(want), Some(dir), Some(name)) = (
            everyone_dir(),
            exe.parent(),
            exe.file_name().and_then(|n| n.to_str()),
        ) else {
            return false;
        };
        norm(&dir.to_string_lossy()) == norm(&want.to_string_lossy())
            && check_everyone(Some(name)).is_ok()
    }

    #[repr(C)]
    struct ShellExecuteInfoW {
        size: u32,
        mask: u32,
        hwnd: isize,
        verb: *const u16,
        file: *const u16,
        params: *const u16,
        dir: *const u16,
        show: i32,
        inst: isize,
        id_list: *mut c_void,
        class: *const u16,
        hkey_class: isize,
        hotkey: u32,
        icon: isize,
        process: isize,
    }

    fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
        s.as_ref().encode_wide().chain([0]).collect()
    }

    /// Starts `exe` with `args` through Windows with administrator rights (the UAC question) and waits for it.
    /// Returns its exit code. Nothing but the command line goes to the new process.
    pub fn run_elevated(exe: &Path, args: &str) -> Result<i32, Elevation> {
        // ShellExecuteEx wants COM in a single-threaded apartment (COINIT_APARTMENTTHREADED | DISABLE_OLE1DDE).
        unsafe { CoInitializeEx(std::ptr::null_mut(), 0x2 | 0x4) };
        let (verb, file, params) = (wide("runas"), wide(exe), wide(args));
        let mut info = ShellExecuteInfoW {
            size: std::mem::size_of::<ShellExecuteInfoW>() as u32,
            mask: 0x40, // SEE_MASK_NOCLOSEPROCESS
            hwnd: 0,
            verb: verb.as_ptr(),
            file: file.as_ptr(),
            params: params.as_ptr(),
            dir: std::ptr::null(),
            show: 1,
            inst: 0,
            id_list: std::ptr::null_mut(),
            class: std::ptr::null(),
            hkey_class: 0,
            hotkey: 0,
            icon: 0,
            process: 0,
        };
        if unsafe { ShellExecuteExW(&mut info) } == 0 {
            let e = io::Error::last_os_error();
            return Err(if e.raw_os_error() == Some(1223) {
                Elevation::Refused // ERROR_CANCELLED: the UAC question was answered No
            } else {
                Elevation::Failed(e.to_string())
            });
        }
        if info.process == 0 {
            return Err(Elevation::Failed(
                "Windows started the program but gave no handle to wait for".into(),
            ));
        }
        let mut code = 1u32;
        let (waited, got) = unsafe {
            let w = WaitForSingleObject(info.process, 0xFFFF_FFFF);
            let g = GetExitCodeProcess(info.process, &mut code);
            CloseHandle(info.process);
            (w, g)
        };
        if waited != 0 || got == 0 {
            return Err(Elevation::Failed(
                "could not wait for the program that was started with administrator rights".into(),
            ));
        }
        Ok(code as i32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const D: &str = r"C:\Program Files\Butler";

    #[test]
    fn add_goes_last_and_keeps_everything() {
        let v = r"%SystemRoot%\system32;;C:\x;%USERPROFILE%\bin";
        assert_eq!(add_to(v, D).unwrap(), format!("{v};{D}"));
        assert_eq!(add_to("", D).unwrap(), D);
    }

    #[test]
    fn add_twice_adds_no_second_entry() {
        for same in [
            D.to_string(),
            D.to_lowercase(),
            format!(r"{D}\"),
            format!("\"{D}\""),
            format!(" {D}/ "),
        ] {
            assert_eq!(add_to(&format!("a;{same};b"), D), None, "{same}");
        }
        assert!(add_to(r"C:\Program Files\Butler2", D).is_some());
    }

    #[test]
    fn remove_takes_only_its_entry_and_round_trips() {
        for v in [
            "a;b",
            "a;b;",
            ";a;;b",
            r"%SystemRoot%\system32;;C:\x;%JAVA%\bin;",
        ] {
            let added = add_to(v, D).unwrap();
            assert_eq!(remove_from(&added, D).unwrap(), v, "round trip of {v:?}");
        }
        assert_eq!(remove_from(&add_to("", D).unwrap(), D).unwrap(), "");
        assert_eq!(remove_from("a;b", D), None);
        assert_eq!(remove_from(&format!("a;{D};b"), D).unwrap(), "a;b");
        assert_eq!(remove_from(&format!("\"{D}\\\";b"), D).unwrap(), "b");
    }

    #[test]
    fn cmd_warning_starts_above_8191_characters_of_system_and_user_together() {
        let a = "a".repeat(8_000);
        assert_eq!(cmd_warning(&a, ""), None);
        assert_eq!(cmd_warning(&"a".repeat(CMD_MAX), ""), None);
        assert!(cmd_warning(&"a".repeat(CMD_MAX + 1), "").is_some());
        // the ';' between the two counts: 4000 + 1 + 4190 = 8191 is fine, one more is not
        assert_eq!(cmd_warning(&"a".repeat(4_000), &"b".repeat(4_190)), None);
        let w = cmd_warning(&"a".repeat(4_000), &"b".repeat(4_191)).unwrap();
        assert!(w.starts_with("Warning: PATH is 8192 characters") && w.contains("cmd.exe"));
        assert_eq!(cmd_warning("", &"b".repeat(CMD_MAX)), None);
    }

    #[test]
    fn dir_must_be_a_plain_full_path() {
        for bad in ["", "rel\\dir", "C:\\a;b", "C:\\%X%", "C:\\\"q"] {
            assert!(check_dir(bad).is_err(), "{bad}");
        }
        #[cfg(windows)]
        assert!(check_dir(D).is_ok());
    }
}

#[cfg(all(test, windows, feature = "test-hooks"))]
mod registry_tests {
    use super::*;
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};

    #[test]
    fn update_changes_only_the_entry_of_its_own_folder() {
        let key = format!(r"Software\ButlerTest-unit-{}", std::process::id());
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let un = hkcu
            .create_subkey(format!(r"{key}\Uninstall\Butler"))
            .unwrap()
            .0;
        un.set_value("DisplayVersion", &"1.0.0").unwrap();
        un.set_value("InstallLocation", &r"C:\Program Files\Butler\")
            .unwrap();
        std::env::set_var("BUTLER_PATH_TEST_KEY", &key);
        let ver = || un.get_value::<String, _>("DisplayVersion").unwrap();
        set_uninstall_version(Path::new(r"C:\Elsewhere\butler.exe"), "2.0.0");
        assert_eq!(ver(), "1.0.0", "another folder's entry is not touched");
        set_uninstall_version(Path::new(r"c:\program files\butler\butler.exe"), "2.0.0");
        assert_eq!(ver(), "2.0.0");
        std::env::remove_var("BUTLER_PATH_TEST_KEY");
        let _ = hkcu.delete_subkey_all(&key);
    }
}

#[cfg(all(test, windows))]
mod acl_tests {
    use super::*;
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "advapi32")]
    extern "system" {
        fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl: *const u16,
            rev: u32,
            sd: *mut *mut c_void,
            len: *mut u32,
        ) -> i32;
        fn GetSecurityDescriptorOwner(
            sd: *mut c_void,
            owner: *mut *mut c_void,
            def: *mut i32,
        ) -> i32;
        fn GetSecurityDescriptorDacl(
            sd: *mut c_void,
            present: *mut i32,
            dacl: *mut *mut c_void,
            def: *mut i32,
        ) -> i32;
    }

    /// Judges a fake security descriptor given as SDDL text.
    fn judge_sddl(sddl: &str) -> Result<(), String> {
        let w: Vec<u16> = std::ffi::OsStr::new(sddl)
            .encode_wide()
            .chain([0])
            .collect();
        let mut sd = std::ptr::null_mut();
        assert_ne!(
            unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    w.as_ptr(),
                    1,
                    &mut sd,
                    std::ptr::null_mut(),
                )
            },
            0,
            "bad SDDL {sddl}"
        );
        let (mut owner, mut dacl, mut present, mut def) =
            (std::ptr::null_mut(), std::ptr::null_mut(), 0, 0);
        unsafe {
            GetSecurityDescriptorOwner(sd, &mut owner, &mut def);
            GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut def);
        }
        win::judge(owner, dacl)
    }

    const TI: &str = "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";

    #[test]
    fn the_usual_program_files_acl_is_accepted() {
        let ok = format!("O:{TI}D:PAI(A;;FA;;;{TI})(A;CI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICIIO;GA;;;CO)(A;;0x1200a9;;;BU)(A;;0x1200a9;;;AC)(D;;FW;;;BG)");
        assert_eq!(judge_sddl(&ok), Ok(()));
        assert_eq!(judge_sddl("O:BAD:(A;;FA;;;SY)(A;;FA;;;BA)"), Ok(()));
    }

    #[test]
    fn everybody_else_is_refused() {
        for (what, sddl) in [
            ("users write", "O:BAD:(A;;FA;;;BA)(A;;0x2;;;BU)"),
            ("users modify", "O:BAD:(A;;FA;;;BA)(A;OICI;0x1301bf;;;BU)"),
            ("authenticated users", "O:BAD:(A;;FA;;;BA)(A;;GW;;;AU)"),
            ("everyone, delete only", "O:BAD:(A;;FA;;;BA)(A;;SD;;;WD)"),
            ("take ownership", "O:BAD:(A;;FA;;;BA)(A;;WO;;;BU)"),
            ("change rights", "O:BAD:(A;;FA;;;BA)(A;;WD;;;BU)"),
            ("generic all", "O:BAD:(A;;FA;;;BA)(A;;GA;;;BU)"),
            (
                "domain users",
                "O:BAD:(A;;FA;;;BA)(A;;FA;;;S-1-5-21-1-2-3-513)",
            ),
            (
                "a named user",
                "O:BAD:(A;;FA;;;BA)(A;;FW;;;S-1-5-21-1-2-3-1001)",
            ),
            (
                "remote desktop users S-1-5-14",
                "O:BAD:(A;;FA;;;BA)(A;;FW;;;S-1-5-14)",
            ),
            ("power users S-1-5-32-547", "O:BAD:(A;;FA;;;BA)(A;;FW;;;PU)"),
            (
                "creator owner not inherit-only",
                "O:BAD:(A;;FA;;;BA)(A;;FA;;;CO)",
            ),
            ("owned by a user", "O:S-1-5-21-1-2-3-1001D:(A;;FA;;;BA)"),
            ("owned by users", "O:BUD:(A;;FA;;;BA)"),
            ("no access list at all", "O:BAD:NO_ACCESS_CONTROL"),
        ] {
            assert!(judge_sddl(sddl).is_err(), "{what} must be refused: {sddl}");
        }
    }

    #[test]
    fn entries_of_other_types_are_refused() {
        // a callback (conditional) entry is not understood, even for Administrators
        assert!(judge_sddl(r#"O:BAD:(A;;FA;;;BA)(XA;;FA;;;BA;(@User.Title=="x"))"#).is_err());
        // an object entry
        assert!(
            judge_sddl("O:BAD:(A;;FA;;;BA)(OA;;CR;ab721a53-1e2f-11d0-9819-00aa0040529b;;BU)")
                .is_err()
        );
    }

    #[test]
    fn real_folders() {
        // Read-only: Program Files and System32 are protected, a public folder is not.
        let pf = program_files_for_test();
        assert!(win::judge_path(&pf).is_ok(), "{pf:?}");
        assert!(win::judge_path(Path::new(r"C:\Windows\System32")).is_ok());
        assert!(win::judge_path(Path::new(r"C:\Users\Public")).is_err());
        // a file is judged like a folder: a program of Windows passes, one in a folder that a user can write does not
        let cmd = Path::new(&std::env::var("SystemRoot").unwrap()).join(r"System32\cmd.exe");
        assert!(win::judge_path(&cmd).is_ok());
        let d = tempfile::tempdir().unwrap();
        let exe = d.path().join("butler.exe");
        std::fs::write(&exe, b"x").unwrap();
        assert!(
            win::judge_path(&exe).is_err(),
            "a file of the user's own temp folder"
        );
    }

    fn program_files_for_test() -> std::path::PathBuf {
        std::path::PathBuf::from(std::env::var("ProgramFiles").unwrap())
    }

    #[test]
    fn a_junction_on_the_way_is_found() {
        let d = tempfile::tempdir().unwrap();
        let target = d.path().join("t");
        std::fs::create_dir(&target).unwrap();
        let link = d.path().join("link");
        let ok = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&link)
            .arg(&target)
            .output()
            .unwrap();
        assert!(ok.status.success());
        assert!(win::has_reparse_point(&link.join("sub")));
        assert!(!win::has_reparse_point(&target.join("sub")));
        let _ = std::fs::remove_dir(&link); // removes the junction only
    }
}
