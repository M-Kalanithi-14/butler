//! SPEC-007 FR-13. Alfred uses Tauri's platform manifest, not Butler's CLI manifest.
use super::{
    confirm, connect, decode_signature, parse_version, pubkey, read_download, sha256_hex, stage,
    MANUAL_TIMEOUT, MAX_EXE, MAX_MANIFEST,
};
use butler_types::Error;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const FEED: &str = "https://m-kalanithi-14.github.io/butler/updates/alfred.json";

fn refuse(why: impl std::fmt::Display) -> Error {
    Error::User(format!("{why}; nothing was changed"))
}

#[derive(Debug, PartialEq)]
struct Package {
    note: String,
    path: PathBuf,
}

fn managed(owner: &str, command: &str, path: PathBuf) -> Package {
    Package {
        note: format!("Alfred belongs to {owner}. Update it with `{command}`"),
        path,
    }
}

fn package() -> Option<Package> {
    #[cfg(feature = "test-hooks")]
    if let Some(root) = std::env::var_os("BUTLER_ALFRED_TEST_ROOT") {
        if let Ok(owner) = std::env::var("BUTLER_ALFRED_TEST_OWNER") {
            let cmd = match owner.as_str() {
                "scoop" => "scoop update alfred",
                "winget" => "winget upgrade MK.Alfred",
                "apt" => "sudo apt install ./alfred-butler.deb",
                _ => "sudo dnf install ./alfred-butler.rpm",
            };
            return Some(managed(
                &owner,
                cmd,
                PathBuf::from(root).join("package/butler-desktop"),
            ));
        }
        return None;
    }
    let mut candidates = vec![
        PathBuf::from("/usr/bin/butler-desktop"),
        PathBuf::from("/usr/bin/alfred-butler"),
    ];
    if let Some(path) = std::env::var_os("PATH") {
        candidates.extend(std::env::split_paths(&path).map(|d| {
            d.join(if cfg!(windows) {
                "butler-desktop.exe"
            } else {
                "butler-desktop"
            })
        }));
    }
    #[cfg(windows)]
    {
        use winreg::{enums::*, RegKey};
        for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
            if let Ok(key) = RegKey::predef(hive)
                .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Alfred")
            {
                if ["WinGetPackageIdentifier", "WinGetSourceIdentifier"]
                    .iter()
                    .any(|k| key.get_value::<String, _>(k).is_ok())
                {
                    let folder: String = key.get_value("InstallLocation").unwrap_or_default();
                    return Some(managed(
                        "winget",
                        "winget upgrade MK.Alfred",
                        Path::new(folder.trim_matches('"')).join("butler-desktop.exe"),
                    ));
                }
            }
        }
        for var in ["SCOOP", "SCOOP_GLOBAL", "USERPROFILE", "ProgramData"] {
            if let Some(d) = std::env::var_os(var) {
                let mut p = PathBuf::from(d);
                if !var.starts_with("SCOOP") {
                    p.push("scoop");
                }
                if p.join("apps/alfred/current").exists() {
                    return Some(managed(
                        "Scoop",
                        "scoop update alfred",
                        p.join("shims/butler-desktop.exe"),
                    ));
                }
            }
        }
        candidates.push(
            PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
                .join("Microsoft/WinGet/Links/alfred.exe"),
        );
    }
    for p in candidates.iter().filter(|p| p.is_file()) {
        if let Some((who, cmd)) = butler_core::update_managed_by(p, "alfred") {
            if !cmd.is_empty() {
                return Some(managed(who, &cmd, p.clone()));
            }
        }
        if butler_core::package_owner(p).is_some() {
            return Some(Package {
                path: p.clone(),
                note: format!(
                    "The system package manager owns Alfred at {}. Download its package from {}",
                    p.display(),
                    super::RELEASES
                ),
            });
        }
    }
    None
}

fn location() -> Result<(PathBuf, Option<String>), Error> {
    #[cfg(feature = "test-hooks")]
    if let Some(root) = std::env::var_os("BUTLER_ALFRED_TEST_ROOT") {
        return recorded(PathBuf::from(root).join(if cfg!(windows) {
            "Alfred/butler-desktop.exe"
        } else {
            ".local/bin/alfred.AppImage"
        }));
    }
    let var = if cfg!(windows) {
        "LOCALAPPDATA"
    } else {
        "HOME"
    };
    let home = std::env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or_else(|| refuse(format!("cannot find {var}")))?;
    #[cfg(windows)]
    return windows_location(home);
    #[cfg(not(windows))]
    recorded(home.join(".local/bin/alfred.AppImage"))
}

#[cfg(windows)]
fn windows_location(home: PathBuf) -> Result<(PathBuf, Option<String>), Error> {
    use winreg::{enums::*, RegKey};
    let uninstall = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Alfred";
    let exe = home.join("Alfred/butler-desktop.exe");
    for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        let key = match RegKey::predef(hive).open_subkey(uninstall) {
            Ok(key) => key,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(refuse(e)),
        };
        let v: String = key.get_value("DisplayVersion").map_err(refuse)?;
        if key
            .get_value::<String, _>("WinGetPackageIdentifier")
            .is_ok()
            || key.get_value::<String, _>("WinGetSourceIdentifier").is_ok()
        {
            if hive == HKEY_LOCAL_MACHINE {
                continue;
            }
            return Err(refuse(
                "Alfred belongs to winget. Use `winget upgrade MK.Alfred`; \
                 a second setup would overwrite its user registration",
            ));
        }
        if hive == HKEY_LOCAL_MACHINE {
            return Err(refuse(format!("Alfred {v} is installed for everyone")));
        }
        if let Ok(loc) = key.get_value::<String, _>("InstallLocation") {
            let p = Path::new(loc.trim_matches('"')).join("butler-desktop.exe");
            if let Some((who, cmd)) = butler_core::update_managed_by(&p, "alfred") {
                return Err(refuse(format!(
                    "Alfred belongs to {who}. Use `{cmd}`; cannot replace its registration"
                )));
            }
            if !p.as_os_str().eq_ignore_ascii_case(exe.as_os_str()) {
                return Err(refuse(format!("Alfred {v} is installed at {loc}")));
            }
        }
        return Ok((exe, Some(v)));
    }
    if exe.exists() {
        return Err(refuse("cannot identify the installed Alfred"));
    }
    Ok((exe, None))
}

#[cfg(any(not(windows), feature = "test-hooks"))]
fn recorded(exe: PathBuf) -> Result<(PathBuf, Option<String>), Error> {
    let old = match fs::symlink_metadata(&exe) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Ok(md) if md.is_file() => {
            let record = fs::read_to_string(exe.with_file_name(".alfred-version"))
                .map_err(|_| refuse("cannot identify the installed Alfred"))?;
            let (version, hash) = record
                .split_once('\n')
                .ok_or_else(|| refuse("invalid Alfred version record"))?;
            if sha256_hex(&fs::read(&exe).map_err(refuse)?) != hash {
                return Err(refuse(
                    "Alfred has changed since installation; check its version in Alfred",
                ));
            }
            Some(version.to_owned())
        }
        _ => return Err(refuse(format!("cannot safely replace {}", exe.display()))),
    };
    Ok((exe, old))
}

fn skipped(from_install_sh: bool, note: String) -> Result<(Value, String), Error> {
    if from_install_sh {
        Ok((
            json!({"installed":false,"note":note}),
            format!("Note: {note}"),
        ))
    } else {
        Err(refuse(note))
    }
}

fn download_error(error: ureq::Error) -> Error {
    // Rustls can also return a handshake failure through the stream's io::Error.
    let tls = match &error {
        ureq::Error::Tls(_) | ureq::Error::Rustls(_) => true,
        ureq::Error::Io(e) => e.get_ref().is_some_and(|cause| cause.is::<rustls::Error>()),
        _ => false,
    };
    if tls {
        refuse("Alfred download failed: secure connection could not be verified")
    } else {
        refuse(format!("Alfred download failed, try again: {error}"))
    }
}

fn fetch(url: &str, timeout: Duration, limit: u64) -> Result<Option<Vec<u8>>, Error> {
    super::require_https(url)?;
    match connect(url, timeout) {
        Ok(response) => read_download(response, limit)
            .map(Some)
            .map_err(download_error),
        Err(
            ureq::Error::HostNotFound
            | ureq::Error::ConnectionFailed
            | ureq::Error::Timeout(ureq::Timeout::Resolve | ureq::Timeout::Connect),
        ) => Ok(None),
        Err(ureq::Error::Io(e))
            if matches!(
                e.kind(),
                std::io::ErrorKind::ConnectionRefused
                    | std::io::ErrorKind::NetworkUnreachable
                    | std::io::ErrorKind::HostUnreachable
            ) =>
        {
            Ok(None)
        }
        Err(e) => Err(download_error(e)),
    }
}

fn precedence(exe: &Path, package: &Package) -> String {
    let mut first = None;
    for dir in std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()) {
        for (path, label) in [
            (exe, "the user copy comes first on PATH"),
            (&package.path, "the package copy comes first on PATH"),
        ] {
            if path.is_file()
                && path.parent().is_some_and(|p| {
                    p == dir
                        || (cfg!(windows) && p.as_os_str().eq_ignore_ascii_case(dir.as_os_str()))
                })
            {
                first = Some(label);
                break;
            }
        }
        if first.is_some() {
            break;
        }
    }
    let first = first.unwrap_or("neither copy is on PATH");
    let menu = if cfg!(target_os = "linux") {
        " Open Alfred (user copy) from the applications menu (alfred-butler-user.desktop)."
    } else {
        ""
    };
    format!(
        "You now have both a user copy ({}) and a package copy ({}); {first}.{menu}",
        exe.display(),
        package.path.display()
    )
}

pub fn run(
    json: bool,
    yes: bool,
    force: bool,
    from_install_sh: bool,
) -> Result<(Value, String), Error> {
    if !cfg!(all(
        target_arch = "x86_64",
        any(windows, target_os = "linux")
    )) {
        return Err(refuse("Alfred needs x86_64 Windows or Linux"));
    }
    let owner = package();
    if let Some(pkg) = &owner {
        if !force {
            return skipped(
                from_install_sh,
                format!("{}. Use --force for a separate user copy.", pkg.note),
            );
        }
    }
    let (exe, old) = location()?;
    if owner.as_ref().is_some_and(|pkg| {
        pkg.path == exe
            || (exe.exists()
                && pkg.path.exists()
                && exe.canonicalize().ok() == pkg.path.canonicalize().ok())
    }) {
        return Err(refuse("the user location belongs to the package manager"));
    }
    let offline = || {
        let current = old
            .as_ref()
            .map(|v| format!(" Alfred {v} remains installed."))
            .unwrap_or_default();
        skipped(
            from_install_sh,
            format!(
                "Cannot connect to download Alfred. Check the connection and retry with \
                 `butler install alfred`.{current}"
            ),
        )
    };
    #[cfg(feature = "test-hooks")]
    let override_url = std::env::var("BUTLER_ALFRED_UPDATE_URL").ok();
    #[cfg(feature = "test-hooks")]
    let feed = override_url.as_deref().unwrap_or(FEED);
    #[cfg(not(feature = "test-hooks"))]
    let feed = FEED;
    let Some(data) = fetch(feed, MANUAL_TIMEOUT, MAX_MANIFEST)? else {
        return offline();
    };
    let m: Value = serde_json::from_slice(&data)
        .map_err(|e| refuse(format!("invalid Alfred manifest: {e}")))?;
    let version = m["version"].as_str().unwrap_or_default();
    let latest = parse_version(version).ok_or_else(|| refuse("invalid Alfred version"))?;
    let mut info = json!({"latest":version,"current":old,"installed":false,"path":exe});
    if let Some(v) = &old {
        let current =
            parse_version(v).ok_or_else(|| refuse("cannot read installed Alfred version"))?;
        if current >= latest {
            let mut note = if current > latest {
                format!("Alfred {v} is newer than the release {version}.")
            } else {
                format!("Alfred {v} is already up to date.")
            };
            if let Some(pkg) = &owner {
                note.push(' ');
                note.push_str(&precedence(&exe, pkg));
            }
            return Ok((info, note));
        }
    }
    let (platform, file) = if cfg!(windows) {
        ("windows-x86_64", format!("Alfred_{version}_x64-setup.exe"))
    } else {
        ("linux-x86_64", format!("Alfred_{version}_amd64.AppImage"))
    };
    let entry = &m["platforms"][platform];
    let url = entry["url"]
        .as_str()
        .ok_or_else(|| refuse(format!("no Alfred download for {platform}")))?;
    let sig = decode_signature(
        entry["signature"]
            .as_str()
            .ok_or_else(|| refuse("missing Alfred signature"))?,
    )?;
    // The Tauri feed has no size. Keep a single bounded download in memory until consent.
    let Some(bytes) = fetch(url, Duration::from_secs(600), MAX_EXE)? else {
        return offline();
    };
    pubkey()?
        .verify(&bytes, &sig, false)
        .map_err(|_| refuse("Alfred signature check failed"))?;
    let comment = sig.trusted_comment();
    if !comment
        .split('\t')
        .any(|s| s.strip_prefix("version:") == Some(version))
    {
        return Err(refuse("signature has the wrong Alfred version"));
    }
    if !comment
        .split('\t')
        .any(|s| s.strip_prefix("file:") == Some(&file))
    {
        return Err(refuse("signature is for a different file"));
    }
    if let Some(hash) = entry["sha256"].as_str() {
        if !sha256_hex(&bytes).eq_ignore_ascii_case(hash) {
            return Err(refuse("Alfred SHA-256 mismatch"));
        }
    }
    info["size"] = json!(bytes.len());
    let current = old
        .as_ref()
        .map(|v| format!(" (you have {v})"))
        .unwrap_or_default();
    let offer = format!(
        "Alfred {version}{current}, {} bytes, {}",
        bytes.len(),
        exe.display()
    );
    if json && !yes {
        info["note"] = json!("Not installed. Use --yes to confirm.");
        return Ok((info, offer));
    }
    if !json {
        eprintln!("{offer}");
    }
    if !yes && !confirm("Install Alfred? [y/N] ") {
        return Ok((info, "Not installed. Nothing was changed.".into()));
    }
    let checked = location()?;
    #[cfg(feature = "test-hooks")]
    let checked = if std::env::var_os("BUTLER_ALFRED_TEST_CHANGED").is_some() {
        (exe.with_file_name("changed"), checked.1)
    } else {
        checked
    };
    if checked != (exe.clone(), old) || package() != owner {
        return Err(refuse("Alfred changed while waiting; try again"));
    }
    #[cfg(windows)]
    install(&exe, &bytes, version)?;
    #[cfg(not(windows))]
    install(&exe, &bytes, version, owner.is_some())?;
    info["installed"] = json!(true);
    if let Some(pkg) = owner {
        let note = precedence(&exe, &pkg);
        info["note"] = json!(note);
        return Ok((info, format!("Installed Alfred {version}. {note}")));
    }
    Ok((
        info,
        format!(
            "Installed Alfred {version}. Open it from the {}.",
            if cfg!(windows) {
                "Start menu"
            } else {
                "applications menu"
            }
        ),
    ))
}

#[cfg(windows)]
fn install(exe: &Path, bytes: &[u8], version: &str) -> Result<(), Error> {
    #[cfg(feature = "test-hooks")]
    if let Some(root) = std::env::var_os("BUTLER_ALFRED_TEST_ROOT") {
        save(exe, bytes)?;
        save(
            &exe.with_file_name(".alfred-version"),
            format!("{version}\n{}", sha256_hex(bytes)).as_bytes(),
        )?;
        return save(
            &PathBuf::from(root).join("Alfred.lnk"),
            exe.to_string_lossy().as_bytes(),
        );
    }
    // Check the downloaded, signature-verified setup before starting it.
    if !bytes
        .windows(b"level=\"asInvoker\"".len())
        .any(|s| s == b"level=\"asInvoker\"" || s == b"level='asInvoker'")
        || [b"requireAdministrator".as_slice(), b"highestAvailable"]
            .iter()
            .any(|level| bytes.windows(level.len()).any(|s| s == *level))
    {
        return Err(refuse(
            "Alfred setup may require administrator rights; it was not started",
        ));
    }
    use std::os::windows::fs::OpenOptionsExt;
    let (setup, f) = stage(
        &std::env::temp_dir().join("setup.exe"),
        "alfred-setup-",
        bytes,
    )?;
    drop(f);
    let result = (|| {
        let mut guard = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&setup)
            .map_err(|e| Error::io(&setup, e))?;
        if super::read_all(&mut guard).map_err(|e| Error::io(&setup, e))? != bytes {
            return Err(refuse("the setup file changed"));
        }
        let status = std::process::Command::new(&setup)
            .arg("/S")
            .status()
            .map_err(|e| Error::io(&setup, e))?;
        if !status.success() || !exe.is_file() || location()?.1.as_deref() != Some(version) {
            return Err(Error::User(format!(
                "Alfred {version} setup did not finish successfully ({status})"
            )));
        }
        Ok(())
    })();
    let _ = fs::remove_file(setup);
    result
}

#[cfg(any(not(windows), feature = "test-hooks"))]
fn save(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    let parent = path
        .parent()
        .ok_or_else(|| refuse("invalid installation folder"))?;
    fs::create_dir_all(parent).map_err(|e| Error::io(parent, e))?;
    let (tmp, f) = stage(path, ".alfred-install-", bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if path.extension().is_some_and(|ext| ext == "AppImage") {
            0o755
        } else {
            0o644
        };
        if let Err(e) = f.set_permissions(fs::Permissions::from_mode(mode)) {
            let _ = fs::remove_file(&tmp);
            return Err(Error::io(path, e));
        }
    }
    drop(f);
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(tmp);
        Error::io(path, e)
    })
}

#[cfg(not(windows))]
fn install(exe: &Path, bytes: &[u8], version: &str, beside_package: bool) -> Result<(), Error> {
    let path = exe
        .to_str()
        .filter(|s| !s.contains(['\r', '\n', '"', '`', '$', '\\']))
        .ok_or_else(|| refuse("cannot quote this home folder in an application menu"))?;
    let bin = exe
        .parent()
        .ok_or_else(|| refuse("cannot find Alfred's bin directory"))?;
    let share = bin
        .parent()
        .ok_or_else(|| refuse("cannot find the parent of Alfred's bin directory"))?
        .join("share");
    save(exe, bytes)?;
    save(
        &exe.with_file_name(".alfred-version"),
        format!("{version}\n{}", sha256_hex(bytes)).as_bytes(),
    )?;
    let (id, name) = if beside_package {
        ("alfred-butler-user.desktop", "Alfred (user copy)")
    } else {
        ("alfred-butler.desktop", "Alfred")
    };
    let desktop = format!(
        "[Desktop Entry]\nType=Application\nName={name}\nExec=\"{}\"\n\
         Icon=alfred-butler\nTerminal=false\nCategories=Utility;\n",
        path.replace('%', "%%")
    );
    save(
        &share.join("icons/hicolor/128x128/apps/alfred-butler.png"),
        include_bytes!("../../butler-gui/src-tauri/icons/128x128.png"),
    )?;
    save(&share.join("applications").join(id), desktop.as_bytes())
}
