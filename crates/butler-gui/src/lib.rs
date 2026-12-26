//! Desktop app backend (SPEC M11). The Tauri shell forwards every UI request to [`call`], which uses
//! `butler-core` directly (no CLI, no child process). Requests and answers are JSON.
use butler_core::{DiffOpts, Left, Repo, SearchOpts};
use butler_types::{Error, StopState, Verdict};
use serde_json::{json, Value};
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

/// "Scoop" or "winget" with the command, when a package manager placed this program (it is only told the news).
pub fn managed_by_package_manager(exe: &Path) -> Option<String> {
    butler_core::update_managed_by(exe, "alfred").map(|(_, cmd)| cmd)
}

/// The mode of the update choices now.
pub fn update_mode() -> butler_core::UpdateMode {
    let auto = butler_core::user_config_get("update.auto_check")
        .ok()
        .flatten();
    butler_core::update_mode(auto.as_deref())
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
    "version",
    "branches",
    "config_get",
    "update_mode",
    "shell_status",
    "unchecked_phi",
    "amend_files",
    "i18n",
];
/// The requests that write or change state.
pub const WRITES: &[&str] = &[
    "init",
    "open",
    "commit",
    "restore",
    "lock",
    "unlock",
    "push",
    "pull",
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
    "switch",
    "merge",
    "config_set",
    "shell_install",
    "shell_uninstall",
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
        "locks" => val(&open(args)?.locks().map_err(err)?),
        "lock" => val(&open(args)?
            .lock(need(args, "path")?, s(args, "note").unwrap_or(""))
            .map_err(err)?),
        "unlock" => {
            open(args)?
                .unlock(need(args, "path")?, false)
                .map_err(err)?;
            Ok(json!({}))
        }
        "push" => val(&open(args)?.push(s(args, "remote"), None).map_err(err)?),
        "pull" => val(&open(args)?.pull(s(args, "remote")).map_err(err)?),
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
        "version" => Ok(json!({"version": env!("CARGO_PKG_VERSION")})),
        "branches" => val(&open(args)?.branches().map_err(err)?),
        "branch_create" => {
            let r = open(args)?;
            let id = r
                .create_branch(need(args, "name")?, s(args, "rev"))
                .map_err(err)?;
            Ok(json!({"id": id.to_hex()}))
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
        "update_mode" => Ok(json!({"mode": update_mode().as_str()})),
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
