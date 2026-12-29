//! Desktop app backend (SPEC M11). The Tauri shell forwards every UI request to [`call`], which uses
//! `butler-core` directly (no CLI, no child process). Requests and answers are JSON.
use butler_core::{DiffOpts, Left, Repo, SearchOpts};
use butler_types::{Error, StopState, Verdict};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub mod engine;
pub mod i18n;
pub mod update_keep;

type Out = Result<Value, String>;

fn s<'a>(a: &'a Value, k: &str) -> Option<&'a str> {
    a.get(k).and_then(Value::as_str).filter(|v| !v.is_empty())
}

fn need<'a>(a: &'a Value, k: &str) -> Result<&'a str, String> {
    s(a, k).ok_or_else(|| format!("missing '{k}' in the request"))
}

/// Most ignored paths the rules page lists (the rest is counted).
const IGNORED_SHOWN: usize = 500;

/// Most versions one `graph` request may ask for.
pub const GRAPH_MAX_LIMIT: u64 = 10_000;

/// The folder the window opened last, for the shell: an update is not installed while a change waits in it.
static OPEN_FOLDER: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

fn open(a: &Value) -> Result<Repo, String> {
    let root = absolute(need(a, "repo")?)?;
    // a folder that exists but holds no project: say what to press, not a file name of the store
    if root.is_dir() && !root.join(butler_core::DIR).join("FORMAT").is_file() {
        return Err(message("open.no_project"));
    }
    let r = Repo::open(root).map_err(err)?;
    *OPEN_FOLDER.lock().unwrap_or_else(|e| e.into_inner()) = Some(r.root.clone());
    Ok(r)
}

/// True when the open folder has a change that waits (an unfinished step: its journal is open) or another Butler
/// command is working in it. Alfred never installs an update then.
pub fn journal_open() -> bool {
    let p = OPEN_FOLDER
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    p.and_then(|p| Repo::open(&p).ok())
        .is_some_and(|r| r.unfinished_note().is_some())
}

/// The folder for the downloaded update of Alfred (made if needed; only the user can write it).
pub fn update_dir() -> Result<PathBuf, String> {
    butler_core::update_dir("alfred").map_err(err)
}

/// Upgrade command for a package-owned Alfred (Linux, Scoop or winget).
/// Some("") means the package manager is unknown: show only the download page.
pub fn managed_by_package_manager(exe: &Path) -> Option<String> {
    butler_core::update_managed_by(exe, "alfred")
        .map(|(_, cmd)| cmd)
        .or_else(|| linux_package_command(exe))
}

fn linux_package_command(exe: &Path) -> Option<String> {
    use butler_core::PackageOwner::*;
    Some(match butler_core::package_owner(exe)? {
        Dpkg => "sudo apt install ./<the downloaded .deb file>".into(),
        Rpm => {
            let suse = std::fs::read_to_string("/etc/os-release")
                .is_ok_and(|t| t.to_lowercase().contains("suse"));
            let tool = if suse { "zypper" } else { "dnf" };
            format!("sudo {tool} install ./<the downloaded .rpm file>")
        }
        Unknown => "install the downloaded package file with your system's package manager".into(),
    })
}

/// The mode of the update choices now.
pub fn update_mode() -> butler_core::UpdateMode {
    let auto = butler_core::user_config_get("update.auto_check")
        .ok()
        .flatten();
    butler_core::update_mode(auto.as_deref())
}

fn update_settings(mode: &str, owner: Option<(&str, String)>) -> Value {
    let page = match &owner {
        Some(("apt" | "dnf" | "zypper" | "rpm", _)) => {
            Some("https://github.com/M-Kalanithi-14/butler/releases")
        }
        _ => None,
    };
    json!({"mode": mode, "managed": owner.map(|(_, cmd)| cmd), "download_page": page})
}

#[test]
fn update_settings_distinguish_linux_windows_and_standalone() {
    for (who, cmd, linux) in [
        ("apt", "sudo apt update", true),
        ("dnf", "sudo dnf upgrade alfred-butler", true),
        ("zypper", "sudo zypper refresh", true),
        ("rpm", "", true),
        ("Scoop", "scoop update alfred", false),
        ("winget", "winget upgrade MK.Alfred", false),
    ] {
        let settings = update_settings("notify", Some((who, cmd.into())));
        assert_eq!(settings["managed"], cmd);
        assert_eq!(settings["download_page"].is_string(), linux);
    }
    assert_eq!(
        update_settings("off", None),
        json!({"mode":"off", "managed":null, "download_page":null})
    );
}

fn val<T: serde::Serialize>(t: &T) -> Out {
    serde_json::to_value(t).map_err(err)
}

/// The first 12 characters of an id (never cuts inside a character).
fn short(id: &str) -> String {
    id.chars().take(12).collect()
}

/// A folder path from the window must be a full path: a short one (`C:`, `\\x`, `..\\y`) would mean the folder
/// Alfred happens to be in.
fn absolute(p: &str) -> Result<&Path, String> {
    let path = Path::new(p);
    if path.is_absolute() {
        Ok(path)
    } else {
        Err(message("path.not_absolute"))
    }
}

/// Folder that holds a copy of a restored file: next to the repository folder, never inside it.
fn copy_dir(repo: &Path, rev: &str) -> PathBuf {
    let name = repo
        .file_name()
        .map_or_else(|| "repository".into(), |n| n.to_string_lossy().into_owned());
    repo.with_file_name(format!("{name} restored {}", short(rev)))
}

fn preview_opts() -> DiffOpts {
    DiffOpts {
        max_changes: 2000,
        show_recalc: false,
        previews: true,
    }
}

fn diff_from(
    r: &Repo,
    from: Left,
    b: Option<&str>,
    path: Option<&str>,
) -> Result<(Vec<butler_core::FileDiff>, Vec<String>), String> {
    let (reg, warnings) = r.registry().map_err(err)?;
    let paths: Vec<String> = path.map(String::from).into_iter().collect();
    let files = r
        .diff_from(&reg, from, b, &paths, &preview_opts())
        .map_err(err)?;
    Ok((files, warnings))
}

/// The `paths` of a request: the files one version command acts on (none means all of them).
fn paths_of(a: &Value) -> Vec<String> {
    a["paths"]
        .as_array()
        .map(|p| {
            p.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

/// The stash number `n` of a request (0 is the newest).
fn index(a: &Value) -> usize {
    a["n"].as_u64().unwrap_or(0) as usize
}

/// Text for a message box or a row, in the language set in the user config (English when unset).
fn message(key: &str) -> String {
    message_in(&gui_language(), key)
}

fn gui_language() -> String {
    butler_core::user_config_get("gui.language")
        .ok()
        .flatten()
        .unwrap_or_default()
}

/// The language a page asks for (`lang` of the request: what the window shows now), else the saved one.
fn lang_of(a: &Value) -> String {
    s(a, "lang")
        .filter(|l| i18n::LANGUAGES.iter().any(|x| x.0 == *l))
        .map_or_else(gui_language, String::from)
}

/// Text in the language a request asks for (`lang` in `args`), else the saved one. For the window shell, which has no `Repo`.
pub fn message_for(args: &Value, key: &str) -> String {
    message_in(&lang_of(args), key)
}

/// Start the autosave engine again for `repo` (after an update that did not install).
pub fn autosave_resume(repo: &Path) {
    engine::ALFRED.start(repo, autosave_quiet(), autosave_poll());
}

fn message_in(lang: &str, key: &str) -> String {
    let texts = i18n::catalogue(lang);
    texts.get(key).copied().unwrap_or(key).to_string()
}

/// The path as Windows users see it: links resolved, the `\\?\` prefix removed. Falls back to the
/// given path (without `.` parts) when it does not exist.
fn plain(p: &Path) -> PathBuf {
    let Ok(c) = std::fs::canonicalize(p) else {
        return p.components().collect(); // drops the `.` that Explorer menu paths may carry
    };
    let s = c.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    match s.strip_prefix(r"\\?\") {
        Some(rest) => PathBuf::from(rest),
        None => c,
    }
}

/// `p` below `root`. Windows compares without case, and the drive letter may come in either case.
fn strip_root(root: &Path, p: &Path) -> Option<PathBuf> {
    if let Ok(rel) = p.strip_prefix(root) {
        return Some(rel.to_path_buf());
    }
    if !cfg!(windows) {
        return None;
    }
    let (ps, rs) = (p.to_string_lossy(), root.to_string_lossy());
    if !ps.get(..rs.len())?.eq_ignore_ascii_case(&rs) {
        return None;
    }
    let tail = &ps[rs.len()..];
    if rs.ends_with('\\') {
        Some(PathBuf::from(tail))
    } else {
        tail.strip_prefix('\\').map(PathBuf::from)
    }
}

/// `path` inside the repository, with `/` separators; empty for the repository folder itself.
/// The `.butler` store is refused: Butler's own data, not a file of the project.
fn repo_rel(r: &Repo, path: &Path) -> Result<String, String> {
    let rel =
        strip_root(&plain(&r.root), &plain(path)).ok_or_else(|| message("shell.not_butler"))?;
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    if parts.first().is_some_and(|c| c == ".butler") {
        return Err(message("shell.in_store"));
    }
    Ok(parts.join("/"))
}

/// Seconds without edits before Alfred autosaves (`ALFRED_AUTOSAVE_QUIET_SECS` changes it, for tests).
fn autosave_quiet() -> std::time::Duration {
    let secs = std::env::var("ALFRED_AUTOSAVE_QUIET_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|n| *n >= 1)
        .unwrap_or(30);
    std::time::Duration::from_secs(secs)
}

/// How often Alfred looks at the folder for edits: 10 s costs little with thousands of files (`ALFRED_AUTOSAVE_POLL_MS`
/// changes it, for tests).
fn autosave_poll() -> std::time::Duration {
    let ms = std::env::var("ALFRED_AUTOSAVE_POLL_MS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|n| *n >= 100)
        .unwrap_or(10_000);
    std::time::Duration::from_millis(ms)
}

/// Autosaves of every branch are listed in pages of this many.
const AUTOSAVE_PAGE: usize = 50;

/// Whether the switch is on for this folder (`core.autosave`), and whether the clinical profile forbids it.
fn autosave_flags(r: &Repo) -> Result<(bool, bool), String> {
    let on = r.config_get("core.autosave").map_err(err)?;
    Ok((on.as_deref() == Some("true"), r.is_clinical().map_err(err)?))
}

/// Make the engine match the switch of this folder: run it for this folder when on, stop it otherwise (also when it
/// ran for another folder).
fn autosave_sync(r: &Repo) -> Result<(), String> {
    let (on, clinical) = autosave_flags(r)?;
    if on && !clinical {
        engine::ALFRED.start(&r.root, autosave_quiet(), autosave_poll());
    } else {
        engine::ALFRED.stop();
    }
    Ok(())
}

/// The state of autosave for one folder: switch, clinical profile, how many there are, the oldest one, the status.
fn autosave_state(r: &Repo) -> Out {
    let (on, clinical) = autosave_flags(r)?;
    let count = r.autosave_count().map_err(err)?;
    let oldest = if count == 0 {
        None
    } else {
        r.autosaves_page(None, true, count - 1, Some(1))
            .map_err(err)?
            .items
            .first()
            .map(|i| i.time)
    };
    Ok(json!({
        "enabled": on, "clinical": clinical, "count": count, "oldest": oldest,
        "status": engine::ALFRED.status(&r.root),
    }))
}

// ---- SPEC-011 FR-8, FR-9: Project care (check, free disk space, exports) -----------------------------------------

/// Bytes of a folder and everything in it (links are not followed); what cannot be read counts as 0.
fn dir_bytes(p: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(p) else {
        return 0;
    };
    rd.flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => dir_bytes(&e.path()),
            Ok(t) if t.is_file() => e.metadata().map_or(0, |m| m.len()),
            _ => 0,
        })
        .sum()
}

/// The text key that says why free disk space is not possible now; `None` when it is.
fn care_gc_block(r: &Repo) -> Result<Option<&'static str>, String> {
    if r.is_clinical().map_err(err)? {
        return Ok(Some("care.gc.clinical"));
    }
    if r.merge_commits().map_err(err)?.is_some() {
        return Ok(Some("care.gc.merge"));
    }
    if r.store.list_refs("refs").is_err() {
        return Ok(Some("care.gc.refs"));
    }
    Ok(None)
}

/// Stops Alfred's autosave for the folder while a long step runs, and starts it again when the step ends.
struct AutosavePause(Option<PathBuf>);

impl AutosavePause {
    fn new(root: &Path) -> Self {
        if engine::ALFRED.status(root).state == "off" {
            return Self(None);
        }
        Self(engine::ALFRED.stop_and_wait(std::time::Duration::from_secs(5)))
    }
}

impl Drop for AutosavePause {
    fn drop(&mut self) {
        let Some(p) = self.0.take() else { return };
        // the person opened another project meanwhile (its engine runs now), or switched autosave off: start nothing
        if engine::ALFRED.folder().is_some() {
            return;
        }
        let on = Repo::open(&p)
            .ok()
            .and_then(|r| autosave_flags(&r).ok())
            .is_some_and(|(on, clinical)| on && !clinical);
        if on {
            autosave_resume(&p);
        }
    }
}

/// The folder an export goes to: new or empty, outside the project. Returns the path and whether it exists.
fn export_dest(r: &Repo, a: &Value) -> Result<(PathBuf, bool), String> {
    let to = absolute(need(a, "to")?)?;
    if to
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(message_for(a, "care.dest_dots"));
    }
    // a folder that does not exist yet is judged by its nearest folder that does (links resolved)
    let (mut base, mut tail) = (to.to_path_buf(), vec![]);
    while !base.exists() {
        let Some(n) = base.file_name().map(|n| n.to_os_string()) else {
            break;
        };
        tail.push(n);
        if !base.pop() {
            break;
        }
    }
    let mut p = plain(&base);
    p.extend(tail.iter().rev());
    if strip_root(&plain(&r.root), &p).is_some() {
        return Err(message_for(a, "care.dest_inside"));
    }
    let existed = p.exists();
    if existed && !p.is_dir() {
        return Err(message_for(a, "care.dest_file"));
    }
    if existed
        && std::fs::read_dir(&p)
            .map_err(|e| e.to_string())?
            .next()
            .is_some()
    {
        return Err(message_for(a, "care.dest_full"));
    }
    Ok((p, existed))
}

/// Only the exclusive stage may be removed recursively. Once a name is published,
/// another program may already have replaced it or added files underneath it.
fn staged_copy(
    dest: &Path,
    existed: bool,
    a: &Value,
    export: bool,
    write: impl FnOnce(&Path) -> Out,
) -> Out {
    use std::fs;
    use std::hash::{BuildHasher, RandomState};

    let (full, left) = if export {
        ("care.dest_full", "care.export.left")
    } else {
        ("sync.copy.notempty", "sync.copy.left")
    };
    let leftover = |p: &Path| message_for(a, left).replace("{folder}", &p.display().to_string());
    let base = if existed {
        dest
    } else {
        dest.parent().ok_or_else(|| message_for(a, full))?
    };
    let mut parents = Vec::new();
    let result = (|| {
        if !existed {
            let mut missing = Vec::new();
            for p in base.ancestors() {
                if p.try_exists().map_err(err)? {
                    break;
                }
                missing.push(p);
            }
            for p in missing.into_iter().rev() {
                match fs::create_dir(p) {
                    Ok(()) => parents.push(p),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && p.is_dir() => (),
                    Err(e) => return Err(err(e)),
                }
            }
        }
        if existed && fs::read_dir(dest).map_err(err)?.next().is_some() {
            return Err(message_for(a, full));
        }
        let id = RandomState::new().hash_one(dest);
        let stage = base.join(format!(".alfred-copy-{id:016x}"));
        let builder = &mut fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(builder, 0o700);
        builder.create(&stage).map_err(err)?;
        let mut published = false;
        let result = (|| {
            let mut value = write(&stage)?;
            if !existed {
                move_new(&stage, dest).map_err(err)?;
                return Ok(value);
            }
            for child in fs::read_dir(dest).map_err(err)? {
                if child.map_err(err)?.path() != stage {
                    return Err(message_for(a, full));
                }
            }
            let mut names = fs::read_dir(&stage)
                .map_err(err)?
                .map(|entry| entry.map(|e| e.file_name()))
                .collect::<std::io::Result<Vec<_>>>()
                .map_err(err)?;
            // Publish a project store last, so it cannot be opened half way through.
            names.sort_by_key(|n| n == butler_core::DIR || n == ".git");
            for name in names {
                move_new(&stage.join(&name), &dest.join(&name)).map_err(err)?;
                published = true;
            }
            if fs::remove_dir(&stage).is_err() {
                if let Some(Value::Array(warnings)) = value.get_mut("warnings") {
                    warnings.push(Value::String(leftover(&stage)));
                }
            }
            Ok(value)
        })();
        result.map_err(|mut text| {
            let left_stage = match fs::remove_dir_all(&stage) {
                Ok(()) => false,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
                Err(_) => true,
            };
            if left_stage || published {
                text = format!("{text} {}", leftover(if existed { dest } else { &stage }));
            } else if export {
                text = format!("{text} {}", message_for(a, "care.export.undone"));
            }
            text
        })
    })();
    if result.is_err() {
        for p in parents.into_iter().rev() {
            let _ = fs::remove_dir(p); // never remove a nonempty folder
        }
    }
    result
}

/// What Project care needs to know to grey its entries: the clinical profile, a merge, the store.
fn care_state(r: &Repo) -> Out {
    Ok(json!({
        "clinical": r.is_clinical().map_err(err)?,
        "gc_block": care_gc_block(r)?.map(message),
        "size": dir_bytes(&r.root.join(butler_core::DIR)),
        "root": r.root.display().to_string(),
    }))
}

// Bind a question to the project and the exact data shown, including changes beyond the first ten names.
fn question_stamp(r: &Repo, details: impl serde::Serialize) -> Result<String, String> {
    let bytes = serde_json::to_vec(&(&r.root, details)).map_err(err)?;
    Ok(Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

// The engine opens or creates the lock folder. Never recreate a disconnected drive just to list or release locks.
fn lock_folder(r: &Repo, a: &Value) -> Result<Option<String>, String> {
    let all = r.remotes().map_err(err)?;
    let Some((name, path)) = all
        .get_key_value("origin")
        .or_else(|| all.first_key_value())
    else {
        return Ok(None);
    };
    shared_here(r, name, a)?;
    Ok(Some(path.clone()))
}

fn lock_list(r: &Repo, a: &Value) -> Out {
    let folder = match lock_folder(r, a) {
        Ok(folder) => folder,
        Err(hint) => return Ok(json!({"locks": [], "hint": hint, "missing": true})),
    };
    let device = r.me().device;
    let mut rows = vec![];
    for lock in r.locks().map_err(|e| sync_err(a, e))? {
        let mut row = val(&lock)?;
        row["mine"] = json!(lock.owner.device == device);
        row["stamp"] = json!(question_stamp(r, (&folder, &device, &lock))?);
        rows.push(row);
    }
    let hint = folder.is_none().then(|| message_for(a, "locks.local"));
    Ok(json!({"locks": rows, "hint": hint, "missing": false}))
}

fn release_lock(r: &Repo, a: &Value) -> Out {
    let path = need(a, "path")?;
    let force = a["force"] == true;
    let folder = lock_folder(r, a)?;
    // The ordinary file menu never forces. A list entry must still be the same lock on the same drive.
    if force || a.get("stamp").is_some() {
        let device = r.me().device;
        let changed = || message_for(a, "locks.changed");
        let lock = r
            .locks()
            .map_err(|e| sync_err(a, e))?
            .into_iter()
            .find(|l| l.path == path)
            .ok_or_else(changed)?;
        let mine = lock.owner.device == device;
        if force == mine
            || a["stamp"] != question_stamp(r, (&folder, &device, &lock))?
            || folder != lock_folder(r, a)?
        {
            return Err(changed());
        }
    }
    r.unlock(path, force).map_err(err)?;
    Ok(json!({}))
}

// No document previews needed here. Comparing from nothing includes files unchanged since the parent.
const RESTORE_DIFF: DiffOpts = DiffOpts {
    max_changes: 0,
    show_recalc: false,
    previews: false,
};

fn saved_paths(r: &Repo, rev: &str) -> Result<BTreeSet<String>, String> {
    let (reg, _) = r.registry().map_err(err)?;
    Ok(
        r.diff_from(&reg, Left::Nothing, Some(rev), &[], &RESTORE_DIFF)
            .map_err(err)?
            .into_iter()
            .map(|f| f.path)
            .collect(),
    )
}

fn restore_folders(r: &Repo, a: &Value) -> Out {
    let mut dirs = BTreeSet::new();
    for path in saved_paths(r, need(a, "rev")?)? {
        for (i, _) in path.match_indices('/') {
            dirs.insert(path[..i].to_string());
        }
    }
    val(&dirs)
}

fn copy_saved(r: &Repo, a: &Value) -> Out {
    let id = r.resolve(need(a, "rev")?).map_err(err)?.to_hex();
    let path = need(a, "path")?.to_string();
    let (to, existed) = export_dest(r, a)?;
    let _pause = AutosavePause::new(&r.root);
    staged_copy(&to, existed, a, true, |stage| {
        let (done, warnings) = r
            .restore(&[path], Some(&id), Some(stage), false)
            .map_err(err)?;
        Ok(json!({"restored": done, "warnings": warnings, "to": to}))
    })
}

// A name missing in an exact diff may still be overwritten: restore also matches other letter cases.
// Ask the engine about ignored names too, including folders that the walk did not enter. Refuse ambiguity.
fn check_missing(
    r: &Repo,
    a: &Value,
    missing: &[String],
    mut present: BTreeSet<String>,
) -> Result<(), String> {
    let st = r.status(true).map_err(err)?;
    for p in st.deleted {
        present.remove(&p);
    }
    for rename in st.renamed {
        present.remove(&rename.from);
        present.insert(rename.to);
    }
    present.extend(st.added);
    present.extend(st.modified);
    present.extend(st.ignored);
    let folded: BTreeSet<_> = present
        .iter()
        .map(|p| p.trim_end_matches('/').to_lowercase())
        .collect();
    for path in missing {
        let p = path.to_lowercase();
        let sub = format!("{p}/");
        if folded.contains(&p)
            || p.match_indices('/').any(|(i, _)| folded.contains(&p[..i]))
            || folded
                .range(sub.clone()..)
                .next()
                .is_some_and(|x| x.starts_with(&sub))
        {
            return Err(message_for(a, "restore.uncertain").replace("{path}", path));
        }
    }
    Ok(())
}

struct RestorePreview {
    rev: String,
    paths: [String; 1],
    unsaved: Vec<String>,
    stamp: String,
}

fn restore_preview(r: &Repo, a: &Value) -> Result<RestorePreview, String> {
    let rev = r.resolve(need(a, "rev")?).map_err(err)?.to_hex();
    let paths = [need(a, "path")?.to_string()];
    // On Unix restore can prefer a literal backslash, while diff always treats it as a separator.
    if cfg!(unix) && paths[0].contains('\\') {
        return Err(message_for(a, "restore.uncertain").replace("{path}", &paths[0]));
    }
    let head = r.head_commit().map_err(err)?.map(|h| h.to_hex());
    let (reg, _) = r.registry().map_err(err)?;
    // Explicit revisions compare bytes, including ignored files tracked in the chosen version.
    let compare = |id: &str| {
        r.diff(&reg, Some(id), None, &paths, &RESTORE_DIFF)
            .map_err(err)
    };
    let changes = compare(&rev)?;
    let missing: Vec<_> = changes
        .iter()
        .filter(|f| f.status == "deleted")
        .map(|f| f.path.clone())
        .collect();
    let mut clean = BTreeSet::new();
    if let Some(id) = head.as_deref().filter(|id| *id != rev) {
        clean = saved_paths(r, id)?;
        for f in compare(id)? {
            clean.remove(&f.path);
        }
    }
    if !missing.is_empty() {
        check_missing(r, a, &missing, clean.clone())?;
    }
    // "added" exists only in the working folder and stays there. "deleted" is absent, so nothing is lost.
    let mut unsaved = vec![];
    let mut hashes = vec![];
    for f in changes {
        if matches!(f.status, "added" | "deleted") || clean.contains(&f.path) {
            continue;
        }
        let hash = f
            .changeset
            .new
            .filter(|h| h.bytes().any(|b| b != b'0'))
            .ok_or_else(|| message_for(a, "restore.uncertain").replace("{path}", &f.path))?;
        unsaved.push(f.path);
        hashes.push(hash);
    }
    let branch = r.head_ref().map_err(err)?;
    let stamp = question_stamp(r, (&rev, &paths, branch, head, &unsaved, hashes))?;
    Ok(RestorePreview {
        rev,
        paths,
        unsaved,
        stamp,
    })
}

fn replace_saved(r: &Repo, a: &Value) -> Out {
    let _pause = AutosavePause::new(&r.root);
    // Recheck after the question. As with the CLI, another program can still edit during the restore.
    let p = restore_preview(r, a)?;
    if a["stamp"] != p.stamp {
        return Err(message_for(a, "restore.changed"));
    }
    let (done, warnings) = r
        .restore(&p.paths, Some(&p.rev), None, !p.unsaved.is_empty())
        .map_err(err)?;
    Ok(json!({"restored": done, "warnings": warnings}))
}

/// The page of changes for Alfred's views (autosaves and versions): no "Butler diff" heading, the "+0 -0 ~1 >0" marks
/// as words, and every fixed text of the page in the language of the window.
fn plain_diff(html: &str, files: &[butler_core::FileDiff], lang: &str) -> String {
    let t = |k: &str| message_in(lang, k);
    let mut h = html.replace("<h1>Butler diff</h1>", "");
    for f in files {
        let s = &f.changeset.summary;
        let old = format!(
            "{} &middot; {} &middot; +{} -{} ~{} &gt;{}",
            f.status, f.changeset.adapter, s.added, s.removed, s.modified, s.moved
        );
        let words: Vec<String> = [
            ("diffsum.added", s.added),
            ("diffsum.removed", s.removed),
            ("diffsum.modified", s.modified),
            ("diffsum.moved", s.moved),
        ]
        .iter()
        .filter(|(_, n)| *n > 0)
        .map(|(k, n)| t(k).replace("{n}", &n.to_string()))
        .collect();
        let sum = if words.is_empty() {
            t("diffsum.none")
        } else {
            words.join(", ")
        };
        let state = t(&format!("status.{}", f.status));
        h = h.replacen(
            &old,
            &format!("{state} &middot; {} &middot; {sum}", f.changeset.adapter),
            1,
        );
    }
    let lang = if i18n::LANGUAGES.iter().any(|x| x.0 == lang) {
        lang
    } else {
        "en"
    };
    let head = ["Where", "Kind", "Before", "After", "Words"].map(|w| {
        let k = format!("difft.{}", w.to_lowercase());
        format!("<th>{}</th>", t(&k))
    });
    for (from, to) in [
        (
            "<html lang=\"en\">".to_string(),
            format!("<html lang=\"{lang}\">"),
        ),
        (
            "<th>Where</th><th>Kind</th><th>Before</th><th>After</th><th>Words</th>".to_string(),
            head.concat(),
        ),
        (
            "<p>No differences.</p>".into(),
            format!("<p>{}</p>", t("difft.nodiff")),
        ),
        (
            "<p class=\"note\">No meaningful changes.</p>".into(),
            format!("<p class=\"note\">{}</p>", t("difft.nomeaning")),
        ),
        (
            "<p class=\"note\">More changes exist than are shown.</p>".into(),
            format!("<p class=\"note\">{}</p>", t("difft.more")),
        ),
        (
            "<h3>Via proxy: ".into(),
            format!("<h3>{}: ", t("difft.proxy")),
        ),
        (
            "<figcaption>Before</figcaption><img alt=\"Before\"".into(),
            format!(
                "<figcaption>{0}</figcaption><img alt=\"{0}\"",
                t("difft.before")
            ),
        ),
        (
            "<figcaption>After</figcaption><img alt=\"After\"".into(),
            format!(
                "<figcaption>{0}</figcaption><img alt=\"{0}\"",
                t("difft.after")
            ),
        ),
    ] {
        h = h.replace(&from, &to);
    }
    h
}

/// The start arguments `--open <folder>` or `--history <file>` (given by the Explorer menu or the
/// command line), resolved to the repository to open. `None` when neither is given.
/// For `--history` the answer also names the file, relative to that repository.
pub fn start_request(args: &[String]) -> Result<Option<Value>, String> {
    let Some(i) = args.iter().position(|a| a == "--open" || a == "--history") else {
        return Ok(None);
    };
    let flag = args[i].as_str();
    let path = args
        .get(i + 1)
        .ok_or_else(|| format!("{flag} needs a path"))?;
    let p = plain(Path::new(path));
    let dir = if flag == "--history" {
        p.parent().unwrap_or(&p).to_path_buf()
    } else {
        p.clone()
    };
    let r = Repo::discover(&dir).map_err(|_| message("shell.not_butler"))?;
    let file = if flag == "--history" {
        Some(repo_rel(&r, &p)?)
    } else {
        None
    };
    Ok(Some(
        json!({"repo": r.root.display().to_string(), "file": file}),
    ))
}

/// The Explorer menu action that runs without a window: `save`, `lock` or `unlock` on `path`.
/// Returns the text to show on success.
pub fn quiet_action(action: &str, path: &str) -> Result<String, String> {
    let p = plain(Path::new(path));
    let dir = if p.is_dir() {
        p.clone()
    } else {
        p.parent().unwrap_or(&p).to_path_buf()
    };
    let r = Repo::discover(&dir).map_err(|_| message("shell.not_butler"))?;
    let rel = repo_rel(&r, &p)?;
    match action {
        "save" => {
            let paths: Vec<String> = if rel.is_empty() { vec![] } else { vec![rel] };
            let res = r
                .commit_with("Saved from Explorer", false, &paths, false, None, None)
                .map_err(err)?;
            Ok(message("shell.saved").replace("{n}", &res.files.to_string()))
        }
        "lock" => {
            r.lock(&rel, "").map_err(err)?;
            Ok(message("shell.locked"))
        }
        "unlock" => {
            r.unlock(&rel, false).map_err(err)?;
            Ok(message("shell.unlocked"))
        }
        x => Err(format!("unknown action '{x}'")),
    }
}

/// Run one UI request. `cmd` names the action; `args` holds its inputs (`repo` is the folder path).
pub fn call(cmd: &str, args: &Value) -> Out {
    dispatch(cmd, args)
}

/// An error as the text for the window. A refusal because a stopped change waits points at the buttons of the
/// banner, not at a terminal command; it is told by the core's `Error::Stopped`, never by its words.
fn err<E: std::error::Error + 'static>(e: E) -> String {
    match (&e as &dyn std::any::Any).downcast_ref::<Error>() {
        Some(Error::Stopped { state, .. }) => message(match state {
            StopState::Damaged => "recover.err.damaged",
            StopState::Locked => "recover.err.locked",
            StopState::Stopped | StopState::Finished => "recover.refused",
        }),
        _ => e.to_string(),
    }
}

/// The answer of Get. Only the error of a merge with conflicts, in a folder that is really in the merge, leads to the
/// merge screen; a damaged pack or a refusal shows its own words.
fn pull_outcome(a: &Value, conflicts: bool, res: Result<butler_core::PullResult, Error>) -> Out {
    match res {
        Ok(p) => {
            let mut v = val(&p)?;
            v["conflicts"] = json!(conflicts);
            Ok(v)
        }
        Err(Error::Conflict(_)) if conflicts => {
            Ok(json!({"conflicts": true, "tips_brought": 1, "warnings": []}))
        }
        Err(e) => Err(sync_err(a, e)),
    }
}

/// The path with links, `\\?\` and letter case resolved as far as it exists; the rest of a folder that is not there yet is added.
fn real_path(p: &Path) -> PathBuf {
    let mut rest = vec![];
    let mut cur = p;
    while let Some(parent) = cur.parent() {
        if let Ok(c) = std::fs::canonicalize(cur) {
            return rest.iter().rev().fold(c, |a, n| a.join(n));
        }
        rest.extend(cur.file_name());
        cur = parent;
    }
    p.to_path_buf()
}

/// The shared folder `name` of the project is there (a drive that is not connected is said so; Send never makes it again).
fn shared_here(r: &Repo, name: &str, a: &Value) -> Result<(), String> {
    let list = r.remotes().map_err(err)?;
    let path = list
        .get(name)
        .ok_or_else(|| message_for(a, "sync.err.unknown"))?;
    if Path::new(path).is_dir() {
        return Ok(());
    }
    Err(message_for(a, "sync.err.gone").replace("{detail}", path))
}

/// The words of a refusal of Send, Get or Copy, in the language of the window. What the engine says about a path it
/// refuses goes after them: the window never says "nothing was changed" without the engine saying it too.
fn sync_err(a: &Value, e: Error) -> String {
    let say = |k: &str, d: &str| message_for(a, k).replace("{detail}", d);
    let text = e.to_string();
    match &e {
        Error::Io { source, path, .. } => {
            let full = matches!(source.raw_os_error(), Some(112 | 39))
                || (!cfg!(windows) && source.raw_os_error() == Some(28));
            match source.kind() {
                _ if full => say("sync.err.full", path),
                std::io::ErrorKind::NotFound => say("sync.err.gone", path),
                std::io::ErrorKind::PermissionDenied => say("sync.err.denied", path),
                _ => text,
            }
        }
        Error::RepoLocked(_) => say("sync.err.busy", ""),
        Error::Integrity(_) => say("sync.err.damaged", &text),
        Error::Policy(_) => say("sync.err.refused", &text),
        Error::User(m)
            if m.contains("has files but is not a Butler remote")
                || m.contains("is not a Butler remote") =>
        {
            say("sync.err.notshared", "")
        }
        Error::User(m) if m.contains("merge is in progress") => say("sync.err.merging", ""),
        Error::User(m) if m.contains("uncommitted changes") => say("sync.err.unsaved", ""),
        Error::User(m)
            if m.contains("Butler never writes")
                || m.contains("a different file is already here") =>
        {
            say("sync.err.refused", &text)
        }
        _ => err(e),
    }
}

/// A check followed by `fs::rename` could replace a file that arrived between the two.
#[cfg(windows)]
fn move_new(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileW(from: *const u16, to: *const u16) -> i32;
    }
    let wide = |p: &Path| -> std::io::Result<Vec<u16>> {
        let path = std::path::absolute(p)?;
        let bytes: Vec<_> = path.as_os_str().encode_wide().collect();
        let mut out = Vec::new();
        if bytes.len() >= 260 {
            match path.components().next().and_then(|c| match c {
                std::path::Component::Prefix(p) => Some(p.kind()),
                _ => None,
            }) {
                Some(std::path::Prefix::Disk(_)) => out.extend(r"\\?\".encode_utf16()),
                Some(std::path::Prefix::UNC(..)) => {
                    out.extend(r"\\?\UNC\".encode_utf16());
                    out.extend_from_slice(&bytes[2..]);
                    out.push(0);
                    return Ok(out);
                }
                _ => {} // already verbatim
            }
        }
        out.extend(bytes);
        out.push(0);
        Ok(out)
    };
    let (from, to) = (wide(from)?, wide(to)?);
    // SAFETY: both NUL-terminated buffers remain live for this call. MoveFileW never replaces.
    if unsafe { MoveFileW(from.as_ptr(), to.as_ptr()) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn move_new(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let from = CString::new(from.as_os_str().as_bytes())?;
    let to = CString::new(to.as_os_str().as_bytes())?;
    // SAFETY: both C strings live through the syscall; RENAME_NOREPLACE prevents replacement.
    #[cfg(target_os = "linux")]
    let result = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            libc::AT_FDCWD,
            from.as_ptr(),
            libc::AT_FDCWD,
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    #[cfg(target_os = "macos")]
    let result = {
        unsafe extern "C" {
            fn renameatx_np(
                fd: i32,
                from: *const std::ffi::c_char,
                fd2: i32,
                to: *const std::ffi::c_char,
                flags: u32,
            ) -> i32;
        }
        // SAFETY: both C strings live through the call; -2 is AT_FDCWD, 4 is RENAME_EXCL.
        unsafe { renameatx_np(-2, from.as_ptr(), -2, to.as_ptr(), 4) }
    };
    if result != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn move_new(_from: &Path, _to: &Path) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// Copy a shared folder into a new project folder (`butler clone`). The target is new or empty; if the copy breaks in the
/// middle, what it made is removed, so no half project stays (or the answer says what is left).
fn clone_shared(a: &Value) -> Out {
    use std::fs;

    let folder = plain(absolute(need(a, "folder")?)?);
    let dest = plain(absolute(need(a, "dest")?)?);
    let existed = dest.try_exists().map_err(err)?;
    if existed && (!dest.is_dir() || fs::read_dir(&dest).map_err(err)?.next().is_some()) {
        return Err(message_for(a, "sync.copy.notempty"));
    }
    let (rf, rd) = (real_path(&folder), real_path(&dest));
    if rd.starts_with(&rf) || rf.starts_with(&rd) {
        return Err(message_for(a, "sync.copy.inside"));
    }
    staged_copy(&dest, existed, a, false, |stage| {
        let (_, p, mut warnings) = Repo::clone_from(&folder, stage).map_err(|e| sync_err(a, e))?;
        if let Some(warning) = butler_core::cloud_warning(stage) {
            warnings.retain(|w| w != &warning);
        }
        if let Some(warning) = butler_core::cloud_warning(&dest) {
            warnings.insert(0, warning);
        }
        Ok(json!({"root": dest, "tips_brought": p.tips_brought, "warnings": warnings}))
    })
}

/// The clinical refusals of the core name command-line options; the window says it in its own words.
fn commit_err(e: Error) -> String {
    if let Error::Policy(t) = &e {
        if t.contains("--reason") {
            return message("commit.reason_needed");
        }
        if let Some(rest) = t.strip_prefix("de-identification check failed: ") {
            let found = rest
                .split(". Remove the identifiers")
                .next()
                .unwrap_or(rest);
            return message("commit.deid_failed").replace("{found}", found);
        }
    }
    err(e)
}

/// The answer of `recover`, in one place so that new fields of the core's result are added here only.
fn recover_json(x: &butler_core::RecoverResult) -> Value {
    json!({
        "done": true, "what": x.what, "put_back": x.put_back.len(), "removed": x.removed.len(),
        "your_copies": x.your_copies, "incomplete": x.incomplete, "refused": x.refused, "left_alone": x.left_alone,
        "finished": x.finished, "state_back": x.state_back, "already_gone": x.already_gone,
    })
}

/// The requests that only read. Every other request may write (the window waits for it before it closes), so a new
/// request counts as a write until it is listed here; a test makes sure that each request is told one way or the other.
pub const READS: &[&str] = &[
    "languages",
    "status",
    "timeline",
    "graph",
    "history",
    "show",
    "diff",
    "restore_folders",
    "restore_preview",
    "locks",
    "reviews",
    "search",
    "blame",
    "stash_list",
    "merge_preview",
    "merge_sides",
    "retention_get",
    "autosave_get",
    "autosave_status",
    "autosaves",
    "autosave_show",
    "autosave_diff",
    "autosave_preview",
    "unfinished",
    "gc_dry_run",
    "care_state",
    "care_fsck",
    "version",
    "branches",
    "branch_loss",
    "config_get",
    "ignore_get",
    "update_mode",
    "shell_status",
    "unchecked_phi",
    "amend_files",
    "i18n",
    "remote_list",
];
/// The requests that write or change state.
pub const WRITES: &[&str] = &[
    "init",
    "open",
    "commit",
    "restore",
    "restore_copy",
    "restore_replace",
    "lock",
    "unlock",
    "push",
    "pull",
    "remote_add",
    "remote_remove",
    "clone",
    "review",
    "revert",
    "pick",
    "stash_push",
    "stash_pop",
    "stash_drop",
    "amend",
    "merge_abort",
    "resolve",
    "retention_set",
    "autosave_sync",
    "autosave_set",
    "discard",
    "recover",
    "autosave_renamed",
    "autosave_restore",
    "autosave_save_version",
    "autosave_drop",
    "branch_create",
    "branch_rename",
    "branch_delete",
    "name_version",
    "name_delete",
    "switch",
    "merge",
    "config_set",
    "ignore_add",
    "ignore_set",
    "shell_install",
    "shell_uninstall",
    "care_gc_trial",
    "care_gc_run",
    "care_export_git",
    "care_export_crate",
];

/// True unless the request is known to only read.
pub fn is_write(cmd: &str) -> bool {
    !READS.contains(&cmd)
}

fn dispatch(cmd: &str, args: &Value) -> Out {
    match cmd {
        "languages" => Ok(json!(i18n::LANGUAGES
            .iter()
            .map(|(c, n, checked)| json!({"code": c, "name": n, "checked": checked}))
            .collect::<Vec<_>>())),
        "i18n" => Ok(json!(i18n::catalogue(s(args, "lang").unwrap_or("en")))),
        "init" => {
            let (r, w) = Repo::init(absolute(need(args, "repo")?)?).map_err(err)?;
            Ok(json!({"root": r.root.display().to_string(), "warnings": w}))
        }
        "open" => {
            let r = open(args)?;
            Ok(
                json!({"root": r.root.display().to_string(), "branch": r.current_branch().map_err(err)?}),
            )
        }
        "status" => {
            let r = open(args)?;
            let st = r.status(false).map_err(err)?;
            let mut v = val(&st)?;
            v["clean"] = json!(st.is_clean());
            v["warnings"] = json!(r.pdf_setting_warning().map_err(err)?.as_slice());
            Ok(v)
        }
        // SPEC-011 FR-1: the rules of `.butlerignore`; the engine checks every text before it writes it.
        "ignore_get" => {
            let r = open(args)?;
            let mut v = val(&r.ignore_text().map_err(err)?)?;
            // a rules file that cannot be read makes `status` fail: the page still shows the text to repair it
            match r.status(true) {
                Ok(st) => {
                    v["ignored_more"] = json!(st.ignored.len().saturating_sub(IGNORED_SHOWN));
                    v["ignored"] = json!(st
                        .ignored
                        .into_iter()
                        .take(IGNORED_SHOWN)
                        .collect::<Vec<_>>());
                }
                Err(e) => {
                    v["ignored"] = json!([]);
                    v["ignored_error"] = json!(err(e));
                }
            }
            Ok(v)
        }
        "ignore_add" => val(&open(args)?
            .ignore_add(need(args, "kind")?, need(args, "path")?)
            .map_err(err)?),
        "ignore_set" => {
            open(args)?
                .ignore_set_text(
                    args.get("text").and_then(Value::as_str).unwrap_or(""),
                    args.get("stamp").and_then(Value::as_str).unwrap_or(""),
                )
                .map_err(err)?;
            Ok(json!({"done": true}))
        }
        "unchecked_phi" => {
            let r = open(args)?;
            Ok(json!({
                "files": r.unchecked_phi_pending().map_err(err)?,
                "clinical": r.is_clinical().map_err(err)?,
            }))
        }
        "commit" => {
            let r = open(args)?;
            // `branch` is the branch the window shows. If it is another one now, nothing is saved.
            // shortcut: checked right before the save, not under its lock; a change in between saves to the new
            // branch. Upgrade: pass the branch into the core's commit under the repository lock.
            if let Some(shown) = s(args, "branch").filter(|b| !b.is_empty()) {
                let now = r.current_branch().map_err(err)?;
                if now != shown {
                    return Err(message("commit.branch_changed").replace("{branch}", &now));
                }
            }
            let res = r
                .commit_with(
                    // an empty message reaches the core, which says how to give one
                    args.get("message").and_then(Value::as_str).unwrap_or(""),
                    false,
                    &paths_of(args),
                    false,
                    s(args, "reason"),
                    s(args, "deid_override"),
                )
                .map_err(commit_err)?;
            val(&res)
        }
        "timeline" => {
            let r = open(args)?;
            let limit = args["limit"].as_u64().map(|n| n as usize);
            let (log, deco, marks) = (
                r.log(None, limit).map_err(err)?,
                r.decorations().map_err(err)?,
                r.review_marks().map_err(err)?,
            );
            Ok(json!(log
                .iter()
                .map(|(id, c)| json!({
                    "id": id.to_hex(), "message": c.message, "author": c.author.name,
                    "time": c.time, "tz_offset_min": c.tz_offset_min,
                    "refs": deco.get(id).cloned().unwrap_or_default(),
                    "reviews": marks.get(id),
                    "kind": format!("{:?}", c.kind),
                }))
                .collect::<Vec<_>>()))
        }
        // SPEC-004 FR-15: the lane layout the timeline and the graph are both drawn from. Rows that fold several
        // autosaves carry their `members` (newest first) so the list can expand them; `reviews` is the mark text.
        "graph" => {
            let r = open(args)?;
            let all = match args.get("all") {
                None | Some(Value::Null) => false,
                Some(Value::Bool(b)) => *b,
                Some(_) => return Err("`all` must be true or false".into()),
            };
            // At most GRAPH_MAX_LIMIT versions in one answer; a missing limit means 100.
            let limit = match args.get("limit") {
                None | Some(Value::Null) => 100,
                Some(v) => match v.as_u64() {
                    Some(n) if (1..=GRAPH_MAX_LIMIT).contains(&n) => n as usize,
                    _ => {
                        return Err(format!(
                            "`limit` must be a whole number from 1 to {GRAPH_MAX_LIMIT}"
                        ))
                    }
                },
            };
            let limit = Some(limit);
            let g = r.graph_layout(all, limit).map_err(err)?;
            let marks = r.review_marks().map_err(err)?;
            let mut v = val(&g)?;
            for (i, row) in g.rows.iter().enumerate() {
                let Some(top) = butler_types::ObjectId::from_hex(&row.id) else {
                    continue;
                };
                v["rows"][i]["reviews"] = json!(marks.get(&top));
                if row.autosave_group > 1 {
                    let (mut members, mut at) = (vec![], top);
                    for _ in 0..row.autosave_group {
                        let c = r.commit_obj(&at).map_err(err)?;
                        members.push(json!({"id": at.to_hex(), "message": c.message.lines().next().unwrap_or(""),
                            "author": c.author.name, "time": c.time, "tz_offset_min": c.tz_offset_min}));
                        match c.parents.first() {
                            Some(p) => at = *p,
                            None => break,
                        }
                    }
                    v["rows"][i]["members"] = json!(members);
                }
            }
            Ok(v)
        }
        "history" => {
            let r = open(args)?;
            let log = r.log(Some(need(args, "path")?), Some(50)).map_err(err)?;
            Ok(json!(log
                .iter()
                .map(|(id, c)| json!({"id": id.to_hex(), "message": c.message, "author": c.author.name, "time": c.time, "tz_offset_min": c.tz_offset_min}))
                .collect::<Vec<_>>()))
        }
        // `first`: the version has no parent, so everything in it is new (the diff view then compares with nothing);
        // `parent` is where a file removed in this version can be restored from.
        "show" => {
            let r = open(args)?;
            let (id, c, files) = r.show(need(args, "rev")?).map_err(err)?;
            Ok(
                json!({"id": id.to_hex(), "message": c.message, "time": c.time, "tz_offset_min": c.tz_offset_min, "files": val(&files)?,
                "first": c.parents.is_empty(), "merge": c.parents.len() > 1,
                "parent": c.parents.first().map(|p| p.to_hex())}),
            )
        }
        // The working folder against HEAD (no `rev`), or one version against its parent (the first version: against nothing).
        "diff" => {
            let r = open(args)?;
            let (files, warnings) = match s(args, "rev") {
                None => diff_from(&r, Left::Rev(None), None, s(args, "path"))?,
                Some(rev) => {
                    let id = r.resolve(rev).map_err(err)?;
                    let c = r.commit_obj(&id).map_err(err)?;
                    let to = Some(id.to_hex());
                    match c.parents.first() {
                        Some(p) => diff_from(
                            &r,
                            Left::Rev(Some(&p.to_hex())),
                            to.as_deref(),
                            s(args, "path"),
                        )?,
                        None => diff_from(&r, Left::Nothing, to.as_deref(), s(args, "path"))?,
                    }
                }
            };
            Ok(
                json!({"html": plain_diff(&butler_core::render_html(&files), &files, &lang_of(args)), "files": val(&files)?, "warnings": warnings}),
            )
        }
        // mode "copy": into a new folder beside the repository; "replace": over the working file.
        "restore" => {
            let r = open(args)?;
            let (rev, path) = (need(args, "rev")?, need(args, "path")?);
            let id = r.resolve(rev).map_err(err)?.to_hex();
            let (done, warn, to) = if s(args, "mode") == Some("replace") {
                // The file menu's question only covers one saved file. The engine also accepts
                // folders here, but they need the preview and renewed consent of restore_replace.
                if !saved_paths(&r, &id)?.contains(path) {
                    return Err(message_for(args, "restore.changed"));
                }
                let (d, w) = r
                    .restore(&[path.to_string()], Some(&id), None, true)
                    .map_err(err)?;
                (d, w, None)
            } else {
                let to = copy_dir(&r.root, &id);
                let (d, w) = r
                    .restore(&[path.to_string()], Some(&id), Some(&to), false)
                    .map_err(err)?;
                (d, w, Some(to.display().to_string()))
            };
            Ok(json!({"restored": done, "warnings": warn, "to": to}))
        }
        "restore_folders" => restore_folders(&open(args)?, args),
        "restore_copy" => copy_saved(&open(args)?, args),
        "restore_preview" => {
            let p = restore_preview(&open(args)?, args)?;
            Ok(json!({"rev": p.rev, "unsaved": p.unsaved, "stamp": p.stamp}))
        }
        "restore_replace" => replace_saved(&open(args)?, args),
        "locks" => lock_list(&open(args)?, args),
        "lock" => {
            let r = open(args)?;
            lock_folder(&r, args)?;
            val(&r
                .lock(need(args, "path")?, s(args, "note").unwrap_or(""))
                .map_err(err)?)
        }
        "unlock" => release_lock(&open(args)?, args),
        // SPEC-011 FR-4, FR-5: shared folders (the engine's remotes), Send (push), Get (pull), Copy (clone)
        "remote_list" => {
            let list = open(args)?.remotes().map_err(err)?;
            Ok(json!(list
                .into_iter()
                .map(|(name, path)| json!({"name": name, "here": Path::new(&path).is_dir(), "path": path}))
                .collect::<Vec<_>>()))
        }
        "remote_add" => {
            let r = open(args)?;
            let folder = absolute(need(args, "path")?)?;
            let have = r.remotes().map_err(err)?;
            let same = |p: &str| {
                plain(Path::new(p)).to_string_lossy().to_lowercase()
                    == plain(folder).to_string_lossy().to_lowercase()
            };
            if have.values().any(|p| same(p)) {
                return Err(message_for(args, "sync.err.twice"));
            }
            let base: String = folder
                .file_name()
                .map(|n| {
                    n.to_string_lossy()
                        .chars()
                        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                        .collect()
                })
                .filter(|n: &String| !n.is_empty())
                .unwrap_or_else(|| "shared".into());
            let name = (1..)
                .map(|i| {
                    if i == 1 {
                        base.clone()
                    } else {
                        format!("{base}-{i}")
                    }
                })
                .find(|n| !have.contains_key(n))
                .unwrap_or(base);
            r.remote_add(&name, folder).map_err(|e| match &e {
                Error::User(m) if m.contains("this project or a folder inside it") => {
                    message_for(args, "sync.err.insideself")
                }
                Error::User(m) if m.contains("folder of a Butler project") => {
                    message_for(args, "sync.err.isproject")
                }
                _ => sync_err(args, e),
            })?;
            // the clinical profile: a cloud folder may not be the place for patient data (the same warning as `butler remote add`)
            let warning = if r.is_clinical().map_err(err)? {
                butler_core::cloud_warning(folder)
            } else {
                None
            };
            Ok(json!({"name": name, "warning": warning}))
        }
        "remote_remove" => {
            open(args)?
                .remote_remove(need(args, "name")?)
                .map_err(err)?;
            Ok(json!({"done": true}))
        }
        "push" => {
            let r = open(args)?;
            let name = need(args, "remote")?;
            shared_here(&r, name, args)?;
            let p = r.push(Some(name), None).map_err(|e| sync_err(args, e))?;
            let mut v = val(&p)?;
            v["newer"] = json!(r.remote_newer(Some(name)).unwrap_or(false));
            Ok(v)
        }
        "pull" => {
            let r = open(args)?;
            let name = need(args, "remote")?;
            shared_here(&r, name, args)?;
            let res = r.pull(Some(name));
            // a merge that stops on conflicts leaves the folder in the merge: the window goes on to the merge screen
            let conflicts = r.status(false).is_ok_and(|st| !st.conflicted.is_empty());
            pull_outcome(args, conflicts, res)
        }
        "clone" => clone_shared(args),
        "reviews" => {
            let r = open(args)?;
            let target = match s(args, "rev") {
                Some(x) => Some(r.resolve_commit(x).map_err(err)?),
                None => None,
            };
            let list: Vec<_> = r
                .reviews_of(target.as_ref())
                .map_err(err)?
                .iter()
                .map(|(id, rv)| r.review_info(id, rv))
                .collect();
            val(&list)
        }
        "review" => {
            let r = open(args)?;
            let v = match need(args, "verdict")? {
                "request" => Verdict::Requested,
                "approve" => Verdict::Approved,
                "changes" => Verdict::ChangesRequested,
                "comment" => Verdict::Comment,
                x => {
                    return Err(format!(
                        "unknown verdict '{x}'; use request, approve, comment or changes"
                    ))
                }
            };
            val(&r
                .review_add(
                    need(args, "rev")?,
                    v,
                    s(args, "message").unwrap_or(""),
                    s(args, "path"),
                    None,
                )
                .map_err(err)?)
        }
        // SPEC-004 FR-1 to FR-6: search, blame, undo-style commands, amend.
        "search" => {
            let r = open(args)?;
            let (reg, warnings) = r.registry().map_err(err)?;
            let o = SearchOpts {
                text: need(args, "text")?,
                regex: args["regex"].as_bool().unwrap_or(false),
                path: s(args, "path"),
                all_branches: args["all_branches"].as_bool().unwrap_or(false),
            };
            let (hits, mut notes) = r.search(&reg, &o).map_err(err)?;
            notes.extend(warnings);
            Ok(json!({"hits": val(&hits)?, "warnings": notes}))
        }
        "blame" => {
            let r = open(args)?;
            let (reg, warnings) = r.registry().map_err(err)?;
            let (b, mut notes) = r
                .blame(&reg, need(args, "path")?, s(args, "rev"))
                .map_err(err)?;
            notes.extend(warnings);
            Ok(json!({"blame": val(&b)?, "warnings": notes}))
        }
        "revert" => val(&open(args)?
            .revert(need(args, "rev")?, &paths_of(args), None, None)
            .map_err(err)?),
        "pick" => val(&open(args)?
            .cherry_pick(need(args, "rev")?, &paths_of(args), None, None)
            .map_err(err)?),
        "stash_list" => val(&open(args)?.stash_list().map_err(err)?),
        "stash_push" => val(&open(args)?.stash_push(s(args, "message")).map_err(err)?),
        "stash_pop" => val(&open(args)?
            .stash_pop(index(args), s(args, "id"))
            .map_err(err)?),
        "stash_drop" => Ok(json!({"dropped": open(args)?
            .stash_drop(index(args), s(args, "id"))
            .map_err(err)?})),
        // `expect` is the version the user was shown; core checks it under the repository lock, and if the latest
        // version is another one by now nothing is changed.
        "amend" => val(&open(args)?
            .amend(
                // "" is a message too: the core refuses it
                args.get("message").and_then(Value::as_str),
                s(args, "expect"),
            )
            .map_err(err)?),
        "amend_files" => {
            let files = open(args)?.amend_takes_in().map_err(err)?;
            Ok(json!({"files": files, "text": Repo::names_text(&files)}))
        }
        // SPEC-004 FR-8: the files a merge would change (common base to the other branch), then the
        // conflict view: the file as each side changed it since the common base.
        "merge_preview" => {
            let r = open(args)?;
            let ours = r
                .head_commit()
                .map_err(err)?
                .ok_or("no versions yet; there is nothing to merge into")?;
            let theirs = r.resolve_commit(need(args, "branch")?).map_err(err)?;
            let base = r.merge_base(&ours, &theirs).map_err(err)?.0;
            let (files, warnings) = diff_from(
                &r,
                Left::Rev(base.map(|b| b.to_hex()).as_deref()),
                Some(&theirs.to_hex()),
                None,
            )?;
            let files = files
                .iter()
                .map(|f| json!({"path": f.path, "status": f.status}))
                .collect::<Vec<_>>();
            Ok(json!({"files": files, "warnings": warnings}))
        }
        "merge_sides" => {
            let r = open(args)?;
            let path = need(args, "path")?;
            let (ours, theirs, base) = r
                .merge_commits()
                .map_err(err)?
                .ok_or("no merge is in progress")?;
            let b = base.map(|b| b.to_hex());
            let lang = lang_of(args);
            // Both sides are one comparison: discover adapters and report warnings once.
            let (reg, warnings) = r.registry().map_err(err)?;
            let paths = [path.to_owned()];
            let html = |rev: &str| -> Result<String, String> {
                let files = r
                    .diff(&reg, b.as_deref(), Some(rev), &paths, &preview_opts())
                    .map_err(err)?;
                Ok(plain_diff(&butler_core::render_html(&files), &files, &lang))
            };
            let mine = html(&ours.to_hex())?;
            let theirs = html(&theirs.to_hex())?;
            Ok(json!({"mine": mine, "theirs": theirs, "warnings": warnings}))
        }
        "merge_abort" => Ok(json!({"restored": open(args)?
            .merge_abort()
            .map_err(err)?})),
        "resolve" => {
            let r = open(args)?;
            let path = need(args, "path")?;
            let (removed, remaining) = match need(args, "mode")? {
                "keep_mine" => r.resolve_keep(path, false),
                "keep_theirs" => r.resolve_keep(path, true),
                "mark_resolved" => r.resolve_conflict(path),
                x => {
                    return Err(format!(
                        "unknown mode '{x}'; use keep_mine, keep_theirs or mark_resolved"
                    ))
                }
            }
            .map_err(err)?;
            Ok(json!({"removed": removed, "remaining": remaining}))
        }
        // SPEC-004 FR-10: the repository's retention settings; the defaults are on and 30 days.
        "retention_get" => {
            let r = open(args)?;
            let enabled = r.config_get("retention.enabled").map_err(err)?;
            let days = r
                .config_get("retention.autosave_days")
                .map_err(err)?
                .and_then(|v| v.parse::<i64>().ok())
                .unwrap_or(30);
            Ok(json!({
                "enabled": enabled.as_deref() != Some("false"),
                "days": days,
                "clinical": r.is_clinical().map_err(err)?,
            }))
        }
        // Refused values (outside 1 to 3650) come back as the error text; nothing is saved then.
        "retention_set" => {
            let r = open(args)?;
            if let Some(on) = args["enabled"].as_bool() {
                let v = if on { "true" } else { "false" };
                r.config_set("retention.enabled", v, false).map_err(err)?;
            }
            if let Some(d) = args["days"].as_i64() {
                r.config_set("retention.autosave_days", &d.to_string(), false)
                    .map_err(err)?;
            }
            Ok(json!({}))
        }
        // SPEC-004 FR-19: the autosave switch, the engine's status, and the Autosaves list with its actions.
        "autosave_get" => autosave_state(&open(args)?),
        "autosave_sync" => {
            let r = open(args)?;
            autosave_sync(&r)?;
            Ok(json!({}))
        }
        "autosave_set" => {
            let r = open(args)?;
            let on = args["enabled"]
                .as_bool()
                .ok_or("`enabled` must be true or false")?;
            if on && r.is_clinical().map_err(err)? {
                return Err(message("autosave.clinical_off"));
            }
            r.config_set("core.autosave", if on { "true" } else { "false" }, false)
                .map_err(err)?;
            autosave_sync(&r)?;
            autosave_state(&r)
        }
        "autosave_status" => Ok(json!(engine::ALFRED.status(&open(args)?.root))),
        "autosaves" => {
            let r = open(args)?;
            let skip = args["skip"].as_u64().unwrap_or(0) as usize;
            let limit = args["limit"]
                .as_u64()
                .map_or(AUTOSAVE_PAGE, |n| n.clamp(1, 5000) as usize);
            val(&r
                .autosaves_page(None, true, skip, Some(limit))
                .map_err(err)?)
        }
        "autosave_show" => {
            let (info, files) = open(args)?.autosave_show(need(args, "id")?).map_err(err)?;
            Ok(json!({"info": val(&info)?, "files": val(&files)?}))
        }
        "autosave_diff" => {
            let r = open(args)?;
            let (reg, warnings) = r.registry().map_err(err)?;
            let files = r
                .autosave_diff(&reg, need(args, "id")?, &[], &preview_opts())
                .map_err(err)?;
            Ok(
                json!({"html": plain_diff(&butler_core::render_html(&files), &files, &lang_of(args)), "files": val(&files)?, "warnings": warnings}),
            )
        }
        // What bringing an autosave back would do to the folder as it is now: files replaced, put back, removed.
        "autosave_preview" => {
            let r = open(args)?;
            let (reg, warnings) = r.registry().map_err(err)?;
            let o = DiffOpts {
                max_changes: 1,
                show_recalc: false,
                previews: false,
            };
            let id = r.resolve(need(args, "id")?).map_err(err)?.to_hex();
            let files = r
                .diff_from(&reg, Left::Rev(Some(&id)), None, &[], &o)
                .map_err(err)?;
            let n = |st: &str| files.iter().filter(|f| f.status == st).count();
            // left is the autosave, right the folder: "added" is in the folder only (will be removed)
            Ok(
                json!({"replaced": n("modified"), "put_back": n("deleted"), "removed": n("added"), "warnings": warnings}),
            )
        }
        // the change that waits, for the banner: `state` is null when nothing waits or a command is working now
        "unfinished" => Ok(match open(args)?.unfinished() {
            Some(u) => json!({"kind": u.kind, "name": u.name, "state": u.state}),
            None => json!({"state": null}),
        }),
        "discard" => match open(args)?.discard_unfinished().map_err(err)? {
            Some(d) => Ok(
                json!({"done": true, "moved_to": d.moved_to, "kept_folders": d.kept_folders, "note": d.note}),
            ),
            None => Ok(json!({"done": false})),
        },
        "recover" => match open(args)?.recover_unfinished().map_err(err)? {
            Some(x) => Ok(recover_json(&x)),
            None => Ok(json!({"done": false})),
        },
        "autosave_renamed" => Ok(json!({"ok": open(args)?
            .autosave_renamed_ok(need(args, "id")?)
            .map_err(err)?})),
        // mode "copy": into a new folder inside `to` (outside the project); otherwise over the working folder.
        "autosave_restore" => {
            let r = open(args)?;
            let id = need(args, "id")?;
            let copy = if s(args, "mode") == Some("copy") {
                let name = r
                    .root
                    .file_name()
                    .map_or_else(|| "repository".into(), |n| n.to_string_lossy().into_owned());
                Some(absolute(need(args, "to")?)?.join(format!("{name} autosave {}", short(id))))
            } else {
                None
            };
            val(&r
                .autosave_restore_as(
                    id,
                    &[],
                    copy.as_deref(),
                    args["renamed_ok"].as_bool().unwrap_or(false),
                )
                .map_err(err)?)
        }
        "autosave_save_version" => val(&open(args)?
            .autosave_save_as_version(need(args, "id")?, s(args, "message"))
            .map_err(err)?),
        "autosave_drop" => val(&open(args)?.autosave_drop(need(args, "id")?).map_err(err)?),
        "gc_dry_run" => val(&open(args)?.gc(true).map_err(err)?),
        // SPEC-011 FR-8: the check changes nothing; free disk space is always a trial first, and never in the clinical
        // profile, in a merge, or when the list of branches and names cannot be read.
        "care_state" => care_state(&open(args)?),
        "care_fsck" => {
            let full = args["full"].as_bool().unwrap_or(false);
            let (n, problems) = open(args)?.fsck(full).map_err(err)?;
            Ok(json!({"checked": n, "problems": problems, "full": full}))
        }
        "care_gc_trial" => {
            let r = open(args)?;
            if let Some(k) = care_gc_block(&r)? {
                return Err(message(k));
            }
            let size = dir_bytes(&r.root.join(butler_core::DIR));
            let mut v = val(&r.gc(true).map_err(err)?)?;
            v["size"] = json!(size);
            Ok(v)
        }
        // `agreed`: the numbers of the trial the person said yes to. Under the pause the trial is made again; if a number
        // is larger now, nothing is changed and the new trial comes back for a new question.
        "care_gc_run" => {
            let r = open(args)?;
            if let Some(k) = care_gc_block(&r)? {
                return Err(message(k));
            }
            let want = |k: &str| {
                args["agreed"][k]
                    .as_u64()
                    .ok_or_else(|| format!("missing 'agreed.{k}' in the request"))
            };
            let agreed = [want("packed")?, want("dup")?, want("dead")?, want("ar")?];
            let _pause = AutosavePause::new(&r.root);
            let before = dir_bytes(&r.root.join(butler_core::DIR));
            let result = r.gc_confirmed(agreed).map_err(err)?;
            let mut v = val(&result)?;
            if result.dry_run {
                v["size"] = json!(before);
                return Ok(json!({"changed": true, "trial": v}));
            }
            v["before"] = json!(before);
            v["after"] = json!(dir_bytes(&r.root.join(butler_core::DIR)));
            Ok(v)
        }
        // SPEC-011 FR-9: into a new or empty folder outside the project; a break leaves nothing half-made.
        "care_export_git" => {
            let r = open(args)?;
            let (to, existed) = export_dest(&r, args)?;
            let _pause = AutosavePause::new(&r.root);
            let th = match r.config_get("export.lfs_threshold").map_err(err)? {
                Some(v) => v.parse().unwrap_or(butler_core::LFS_THRESHOLD),
                None => butler_core::LFS_THRESHOLD,
            };
            staged_copy(&to, existed, args, true, |stage| {
                let mut v = val(&r.export_git(stage, th).map_err(err)?)?;
                v["to"] = json!(to.display().to_string());
                Ok(v)
            })
        }
        "care_export_crate" => {
            let r = open(args)?;
            let rev = need(args, "rev")?;
            let (to, existed) = export_dest(&r, args)?;
            let _pause = AutosavePause::new(&r.root);
            staged_copy(&to, existed, args, true, |stage| {
                let n = r.export_rocrate(rev, stage).map_err(err)?;
                Ok(json!({"files": n, "to": to.display().to_string()}))
            })
        }
        "version" => Ok(json!({"version": env!("CARGO_PKG_VERSION")})),
        "branches" => val(&open(args)?.branches().map_err(err)?),
        "branch_create" => {
            let r = open(args)?;
            let id = r
                .create_branch(need(args, "name")?, s(args, "rev"))
                .map_err(err)?;
            Ok(json!({"id": id.to_hex()}))
        }
        // SPEC-011 FR-3: the engine counts what a deletion would hide, and deletes only the tip that was asked about.
        "branch_loss" => val(&open(args)?.branch_loss(need(args, "name")?).map_err(err)?),
        "branch_delete" => {
            let lost = args["lost"]
                .as_u64()
                .ok_or("missing 'lost' in the request")?;
            open(args)?
                .delete_branch_asked(need(args, "name")?, need(args, "tip")?, lost as usize)
                .map_err(err)?;
            Ok(json!({"done": true}))
        }
        "branch_rename" => {
            open(args)?
                .rename_branch(need(args, "old")?, need(args, "name")?)
                .map_err(err)?;
            Ok(json!({"done": true}))
        }
        // SPEC-011 FR-2: a name for a version. `kind` is "milestone" or "tag"; a tag with a message is annotated.
        "name_version" => {
            let r = open(args)?;
            let (name, rev) = (need(args, "name")?, s(args, "rev"));
            let msg = s(args, "message").filter(|m| !m.trim().is_empty());
            let id = match need(args, "kind")? {
                "milestone" => r.milestone(name, rev, Some(msg.unwrap_or(""))),
                "tag" => r.tag(name, rev, msg),
                k => return Err(format!("unknown kind '{k}'")),
            }
            .map_err(err)?;
            Ok(json!({"id": id.to_hex()}))
        }
        "name_delete" => {
            open(args)?
                .delete_tag(need(args, "name")?, need(args, "kind")? == "milestone")
                .map_err(err)?;
            Ok(json!({"done": true}))
        }
        // Changes in the working folder come along only when `carry` is true.
        "switch" => {
            let w = open(args)?
                .switch(
                    need(args, "name")?,
                    false,
                    args["carry"].as_bool().unwrap_or(false),
                )
                .map_err(err)?;
            Ok(json!({"warnings": w}))
        }
        "merge" => val(&open(args)?
            .merge(need(args, "branch")?, s(args, "message"))
            .map_err(err)?),
        // One key gives its value (null if unset); no key lists all. Without `repo` only the user config is read.
        "config_get" => {
            let (key, repo) = (s(args, "key"), s(args, "repo"));
            if repo.is_none() {
                return match key {
                    Some(k) => Ok(json!({"value": butler_core::user_config_get(k).map_err(err)?})),
                    None => val(&butler_core::user_config_list().map_err(err)?),
                };
            }
            let r = open(args)?;
            match key {
                Some(k) => Ok(json!({"value": r.config_get(k).map_err(err)?})),
                None => val(&r.config_list().map_err(err)?),
            }
        }
        // What Alfred does about a new release; one rule for the settings page and the shell (`update.mode`, else the
        // old `update.auto_check`).
        "update_mode" => {
            let owner = std::env::current_exe()
                .ok()
                .and_then(|exe| butler_core::update_managed_by(&exe, "alfred"));
            Ok(update_settings(update_mode().as_str(), owner))
        }
        // `global` or no `repo`: the user config file, no repository entry in the audit log.
        "config_set" => {
            let (key, value) = (need(args, "key")?, need(args, "value")?);
            let global = args["global"].as_bool().unwrap_or(false);
            let w = if global || s(args, "repo").is_none() {
                butler_core::user_config_set(key, value)
            } else {
                open(args)?.config_set(key, value, false)
            }
            .map_err(err)?;
            Ok(json!({"warnings": w}))
        }
        // Explorer menu (SPEC-004 FR-9): per-user registry entries that start this program.
        "shell_status" => {
            // the system says whether it has the menu (Windows only); the page never guesses it
            if !butler_shell::supported() {
                return Ok(json!({"supported": false, "installed": false, "missing": []}));
            }
            let st = butler_shell::status().map_err(err)?;
            Ok(json!({"supported": true, "installed": st.installed, "missing": st.missing}))
        }
        "shell_install" => {
            let exe = std::env::current_exe().map_err(err)?;
            let n = butler_shell::install(&exe).map_err(err)?;
            Ok(json!({"entries": n}))
        }
        "shell_uninstall" => {
            butler_shell::uninstall().map_err(err)?;
            Ok(json!({}))
        }
        x => Err(format!("unknown request '{x}'")),
    }
}

#[cfg(test)]
mod sync_words {
    use super::*;

    /// A path that Butler refuses is told in plain words, with what the engine says and that nothing of the project changed.
    #[test]
    fn a_refused_path_is_told_in_plain_words() {
        let a = json!({"lang": "en"});
        for e in [
            Error::Policy("'.git/x' is a name that Butler never writes".into()),
            Error::User("d/file: d is a link, and Butler never writes, reads or removes anything through a link".into()),
        ] {
            let t = sync_err(&a, e);
            assert!(t.contains("No file of your project was changed") && t.contains("trust"), "{t}");
        }
        // a damaged pack is not "merge needed", even in a folder that is in a merge
        let damaged = pull_outcome(&a, true, Err(Error::Integrity("pack x".into()))).unwrap_err();
        assert!(damaged.contains("damaged"), "{damaged}");
        let joined = pull_outcome(&a, true, Err(Error::Conflict("a.txt".into()))).unwrap();
        assert_eq!(joined["conflicts"], true);
        let t = sync_err(&a, Error::Integrity("pack x".into()));
        assert!(t.contains("damaged") && t.contains("pack x"), "{t}");
        let t = sync_err(&a, Error::RepoLocked("watch".into()));
        assert!(t.contains("Another step"), "{t}");
        let io = |k| Error::io("E:\\drive", std::io::Error::from(k));
        assert!(sync_err(&a, io(std::io::ErrorKind::NotFound)).contains("connect the drive"));
        assert!(sync_err(&a, io(std::io::ErrorKind::PermissionDenied)).contains("not allowed"));
    }
}

#[cfg(test)]
mod care_tests {
    use super::*;

    static ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn export_collision_does_not_overwrite_a_new_arrival() {
        let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
        let t = tempfile::tempdir().unwrap();
        std::env::set_var("BUTLER_USER_CONFIG", t.path().join("u.toml"));
        for existed in [true, false] {
            let dest = t.path().join(existed.to_string());
            if existed {
                std::fs::create_dir(&dest).unwrap();
            }
            let write = |stage: &Path| -> Out {
                std::fs::create_dir_all(&dest).unwrap();
                std::fs::write(dest.join("same"), "keep").unwrap();
                std::fs::write(stage.join("same"), "ours").unwrap();
                Ok(json!({}))
            };
            let result = staged_copy(&dest, existed, &json!({}), true, write);
            assert_eq!(std::fs::read_to_string(dest.join("same")).unwrap(), "keep");
            assert!(result.is_err());
            assert_eq!(std::fs::read_dir(&dest).unwrap().count(), 1);
            assert_eq!(
                std::fs::read_dir(t.path()).unwrap().count(),
                if existed { 1 } else { 2 }
            );
        }
    }

    #[test]
    fn failed_export_keeps_concurrent_additions() {
        let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
        let t = tempfile::tempdir().unwrap();
        std::env::set_var("BUTLER_USER_CONFIG", t.path().join("u.toml"));
        for existed in [true, false] {
            let dest = t.path().join(existed.to_string());
            if existed {
                std::fs::create_dir(&dest).unwrap();
            }
            let theirs = dest.join("other/note.txt");
            let fail = |stage: &Path| -> Out {
                std::fs::create_dir_all(stage).unwrap();
                std::fs::write(stage.join("partial"), "ours").unwrap();
                std::fs::create_dir_all(theirs.parent().unwrap()).unwrap();
                std::fs::write(&theirs, "keep").unwrap();
                Err("disk full".into())
            };
            let result = staged_copy(&dest, existed, &json!({}), true, fail);
            assert!(result.unwrap_err().contains("disk full"));
            assert_eq!(
                std::fs::read_to_string(&theirs).as_deref().ok(),
                Some("keep")
            );
            assert_eq!(std::fs::read_dir(&dest).unwrap().count(), 1);
        }
    }

    #[test]
    fn an_undone_export_removes_only_what_the_export_made() {
        let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
        let t = tempfile::tempdir().unwrap();
        std::env::set_var("BUTLER_USER_CONFIG", t.path().join("u.toml"));
        // A break after writing into the stage removes the stage and the parents the export made.
        let half = t.path().join("made/half");
        let m = staged_copy(&half, false, &json!({}), true, |stage| {
            std::fs::write(stage.join("part"), "ours").unwrap();
            Err("git failed".into())
        })
        .unwrap_err();
        assert!(!half.exists() && !t.path().join("made").exists());
        assert!(
            m.contains("did not finish") && m.contains("removed the unfinished copy"),
            "{m}"
        );
        // An empty folder that was there stays, is empty again, and no stage is left in it.
        let e = t.path().join("e");
        std::fs::create_dir(&e).unwrap();
        let m2 = staged_copy(&e, true, &json!({}), true, |stage| {
            std::fs::write(stage.join("part"), "ours").unwrap();
            Err("boom".into())
        })
        .unwrap_err();
        assert!(e.is_dir() && std::fs::read_dir(&e).unwrap().next().is_none());
        assert!(m2.contains("did not finish"), "{m2}");
        // A folder that is not empty belongs to another program: it is refused before any write.
        let o = t.path().join("o");
        std::fs::create_dir(&o).unwrap();
        std::fs::write(o.join("theirs.txt"), "mine").unwrap();
        let mut ran = false;
        let m3 = staged_copy(&o, true, &json!({}), true, |_stage| {
            ran = true;
            Ok(json!({}))
        })
        .unwrap_err();
        assert!(!ran);
        assert!(o.join("theirs.txt").is_file());
        assert!(
            m3.contains("not empty") && !m3.contains("did not finish"),
            "{m3}"
        );
        // A successful export into an empty folder publishes its files and leaves no stage behind.
        let ok = t.path().join("ok");
        std::fs::create_dir(&ok).unwrap();
        staged_copy(&ok, true, &json!({}), true, |stage| {
            std::fs::write(stage.join("a.txt"), "ours").unwrap();
            Ok(json!({}))
        })
        .unwrap();
        assert_eq!(std::fs::read_to_string(ok.join("a.txt")).unwrap(), "ours");
        assert_eq!(std::fs::read_dir(&ok).unwrap().count(), 1);
    }

    #[test]
    fn autosave_comes_back_only_when_it_should() {
        let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
        let t = tempfile::tempdir().unwrap();
        std::env::set_var("BUTLER_USER_CONFIG", t.path().join("u.toml"));
        let mk = |n: &str| {
            let d = t.path().join(n);
            std::fs::create_dir(&d).unwrap();
            Repo::init(&d).unwrap();
            d
        };
        let (a, b) = (mk("a"), mk("b"));
        let ra = Repo::open(&a).unwrap();
        let (quiet, poll) = (
            std::time::Duration::from_secs(1),
            std::time::Duration::from_millis(100),
        );
        let wait = std::time::Duration::from_secs(5);
        // switched off while the step ran: it stays off
        ra.config_set("core.autosave", "true", false).unwrap();
        engine::ALFRED.start(&a, quiet, poll);
        {
            let _p = AutosavePause::new(&a);
            assert!(engine::ALFRED.folder().is_none());
            ra.config_set("core.autosave", "false", false).unwrap();
        }
        assert!(engine::ALFRED.folder().is_none());
        // another project was opened meanwhile: its engine is not replaced
        ra.config_set("core.autosave", "true", false).unwrap();
        engine::ALFRED.start(&a, quiet, poll);
        {
            let _p = AutosavePause::new(&a);
            engine::ALFRED.start(&b, quiet, poll);
        }
        assert_eq!(engine::ALFRED.folder().map(|p| plain(&p)), Some(plain(&b)));
        engine::ALFRED.stop_and_wait(wait);
        // nothing changed meanwhile: it runs again
        engine::ALFRED.start(&a, quiet, poll);
        drop(AutosavePause::new(&a));
        assert_eq!(engine::ALFRED.folder().map(|p| plain(&p)), Some(plain(&a)));
        engine::ALFRED.stop_and_wait(wait);
    }
}
