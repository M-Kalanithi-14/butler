//! Desktop app backend (SPEC M11). The Tauri shell forwards every UI request to [`call`], which uses
//! `butler-core` directly (no CLI, no child process). Requests and answers are JSON.
use butler_core::{DiffOpts, Repo};
use butler_types::Verdict;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub mod i18n;

type Out = Result<Value, String>;

fn s<'a>(a: &'a Value, k: &str) -> Option<&'a str> {
    a.get(k).and_then(Value::as_str).filter(|v| !v.is_empty())
}

fn need<'a>(a: &'a Value, k: &str) -> Result<&'a str, String> {
    s(a, k).ok_or_else(|| format!("missing '{k}' in the request"))
}

fn open(a: &Value) -> Result<Repo, String> {
    Repo::open(Path::new(need(a, "repo")?)).map_err(|e| e.to_string())
}

fn val<T: serde::Serialize>(t: &T) -> Out {
    serde_json::to_value(t).map_err(|e| e.to_string())
}

/// Folder that holds a copy of a restored file: next to the repository folder, never inside it.
fn copy_dir(repo: &Path, rev: &str) -> PathBuf {
    let name = repo
        .file_name()
        .map_or_else(|| "repository".into(), |n| n.to_string_lossy().into_owned());
    repo.with_file_name(format!("{name} restored {}", &rev[..rev.len().min(12)]))
}

fn diff_files(
    r: &Repo,
    a: Option<&str>,
    b: Option<&str>,
    path: Option<&str>,
) -> Result<Vec<butler_core::FileDiff>, String> {
    let (reg, _) = r.registry().map_err(|e| e.to_string())?;
    let o = DiffOpts {
        max_changes: 2000,
        show_recalc: false,
        previews: true,
    };
    let paths: Vec<String> = path.map(String::from).into_iter().collect();
    r.diff(&reg, a, b, &paths, &o).map_err(|e| e.to_string())
}

/// Run one UI request. `cmd` names the action; `args` holds its inputs (`repo` is the folder path).
pub fn call(cmd: &str, args: &Value) -> Out {
    match cmd {
        "languages" => Ok(json!(i18n::LANGUAGES
            .iter()
            .map(|(c, n)| json!({"code": c, "name": n}))
            .collect::<Vec<_>>())),
        "i18n" => Ok(json!(i18n::catalogue(s(args, "lang").unwrap_or("en")))),
        "init" => {
            let (r, w) = Repo::init(Path::new(need(args, "repo")?)).map_err(|e| e.to_string())?;
            Ok(json!({"root": r.root.display().to_string(), "warnings": w}))
        }
        "open" => {
            let r = open(args)?;
            Ok(
                json!({"root": r.root.display().to_string(), "branch": r.current_branch().map_err(|e| e.to_string())?}),
            )
        }
        "status" => {
            let r = open(args)?;
            let st = r.status(false).map_err(|e| e.to_string())?;
            let mut v = val(&st)?;
            v["clean"] = json!(st.is_clean());
            Ok(v)
        }
        "commit" => {
            let r = open(args)?;
            let paths: Vec<String> = args["paths"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|p| p.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            let res = r
                .commit_with(
                    need(args, "message")?,
                    false,
                    &paths,
                    false,
                    s(args, "reason"),
                    s(args, "deid_override"),
                )
                .map_err(|e| e.to_string())?;
            val(&res)
        }
        "timeline" => {
            let r = open(args)?;
            let limit = args["limit"].as_u64().map(|n| n as usize);
            let (log, deco, marks) = (
                r.log(None, limit).map_err(|e| e.to_string())?,
                r.decorations().map_err(|e| e.to_string())?,
                r.review_marks().map_err(|e| e.to_string())?,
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
        "history" => {
            let r = open(args)?;
            let log = r
                .log(Some(need(args, "path")?), Some(50))
                .map_err(|e| e.to_string())?;
            Ok(json!(log
                .iter()
                .map(|(id, c)| json!({"id": id.to_hex(), "message": c.message, "author": c.author.name, "time": c.time, "tz_offset_min": c.tz_offset_min}))
                .collect::<Vec<_>>()))
        }
        "show" => {
            let r = open(args)?;
            let (id, c, files) = r.show(need(args, "rev")?).map_err(|e| e.to_string())?;
            Ok(json!({"id": id.to_hex(), "message": c.message, "files": val(&files)?}))
        }
        // The working folder against HEAD (no `rev`), or one version against its parent.
        "diff" => {
            let r = open(args)?;
            let (a, b) = match s(args, "rev") {
                None => (None, None),
                Some(rev) => {
                    let id = r.resolve(rev).map_err(|e| e.to_string())?;
                    let c = r.commit_obj(&id).map_err(|e| e.to_string())?;
                    let parent = c.parents.first().ok_or(
                        "this is the first version: there is nothing before it to compare",
                    )?;
                    (Some(parent.to_hex()), Some(id.to_hex()))
                }
            };
            let files = diff_files(&r, a.as_deref(), b.as_deref(), s(args, "path"))?;
            Ok(json!({"html": butler_core::render_html(&files), "files": val(&files)?}))
        }
        // mode "copy": into a new folder beside the repository; "replace": over the working file.
        "restore" => {
            let r = open(args)?;
            let (rev, path) = (need(args, "rev")?, need(args, "path")?);
            let id = r.resolve(rev).map_err(|e| e.to_string())?.to_hex();
            let (done, warn, to) = if s(args, "mode") == Some("replace") {
                let (d, w) = r
                    .restore(&[path.to_string()], Some(&id), None, true)
                    .map_err(|e| e.to_string())?;
                (d, w, None)
            } else {
                let to = copy_dir(&r.root, &id);
                let (d, w) = r
                    .restore(&[path.to_string()], Some(&id), Some(&to), false)
                    .map_err(|e| e.to_string())?;
                (d, w, Some(to.display().to_string()))
            };
            Ok(json!({"restored": done, "warnings": warn, "to": to}))
        }
        "locks" => val(&open(args)?.locks().map_err(|e| e.to_string())?),
        "lock" => val(&open(args)?
            .lock(need(args, "path")?, s(args, "note").unwrap_or(""))
            .map_err(|e| e.to_string())?),
        "unlock" => {
            open(args)?
                .unlock(need(args, "path")?, false)
                .map_err(|e| e.to_string())?;
            Ok(json!({}))
        }
        "push" => val(&open(args)?
            .push(s(args, "remote"), None)
            .map_err(|e| e.to_string())?),
        "pull" => val(&open(args)?
            .pull(s(args, "remote"))
            .map_err(|e| e.to_string())?),
        "reviews" => {
            let r = open(args)?;
            let target = match s(args, "rev") {
                Some(x) => Some(r.resolve_commit(x).map_err(|e| e.to_string())?),
                None => None,
            };
            let list: Vec<_> = r
                .reviews_of(target.as_ref())
                .map_err(|e| e.to_string())?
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
                .map_err(|e| e.to_string())?)
        }
        "version" => Ok(json!({"version": env!("CARGO_PKG_VERSION")})),
        "branches" => val(&open(args)?.branches().map_err(|e| e.to_string())?),
        "branch_create" => {
            let r = open(args)?;
            let id = r
                .create_branch(need(args, "name")?, s(args, "rev"))
                .map_err(|e| e.to_string())?;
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
                .map_err(|e| e.to_string())?;
            Ok(json!({"warnings": w}))
        }
        "merge" => val(&open(args)?
            .merge(need(args, "branch")?, s(args, "message"))
            .map_err(|e| e.to_string())?),
        // One key gives its value (null if unset); no key lists all. Without `repo` only the user config is read.
        "config_get" => {
            let (key, repo) = (s(args, "key"), s(args, "repo"));
            if repo.is_none() {
                return match key {
                    Some(k) => Ok(
                        json!({"value": butler_core::user_config_get(k).map_err(|e| e.to_string())?}),
                    ),
                    None => val(&butler_core::user_config_list().map_err(|e| e.to_string())?),
                };
            }
            let r = open(args)?;
            match key {
                Some(k) => Ok(json!({"value": r.config_get(k).map_err(|e| e.to_string())?})),
                None => val(&r.config_list().map_err(|e| e.to_string())?),
            }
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
            .map_err(|e| e.to_string())?;
            Ok(json!({"warnings": w}))
        }
        x => Err(format!("unknown request '{x}'")),
    }
}
