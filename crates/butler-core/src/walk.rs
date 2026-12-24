//! Working-tree walk: ignore rules, name checks, file metadata (SPEC §13.3 step 2).
use super::*;
use butler_policy::Ignore;
use std::collections::BTreeMap;

pub struct WFile {
    pub rel: String,
    pub abs: PathBuf,
    pub symlink: bool,
    pub size: u64,
    pub mtime_ns: i64,
    pub exec: bool,
}

pub struct Walked {
    pub files: Vec<WFile>,
    pub ignored: Vec<String>,
}

fn tracked_under(tracked: &BTreeMap<String, Leaf>, dir: &str) -> bool {
    let pre = format!("{dir}/");
    tracked
        .range(pre.clone()..)
        .next()
        .is_some_and(|(k, _)| k.starts_with(&pre))
}

pub fn mtime_ns(md: &fs::Metadata) -> i64 {
    md.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos() as i64)
}

/// List files to consider. Ignored paths are skipped unless they are already tracked (as in Git).
pub fn walk(root: &Path, ignore: &Ignore, tracked: &BTreeMap<String, Leaf>) -> Result<Walked> {
    let mut out = Walked {
        files: vec![],
        ignored: vec![],
    };
    let mut stack = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, rel)) = stack.pop() {
        let mut seen: HashSet<String> = HashSet::new();
        for e in fs::read_dir(&dir).map_err(|e| Error::io(&dir, e))? {
            let e = e.map_err(|e| Error::io(&dir, e))?;
            let os = e.file_name();
            let Some(raw) = os.to_str() else {
                return Err(Error::User(format!(
                    "{}: file name is not valid Unicode; rename it",
                    dir.join(&os).display()
                )));
            };
            let name = nfc(raw);
            let relp = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            if rel.is_empty() && name == DIR {
                continue;
            }
            // the folders of other version control systems are never read, and count for no name clash
            // (test-hooks build: BUTLER_SAVE_VCS makes a version as 1.1.0 did, with these paths inside)
            #[cfg(feature = "test-hooks")]
            let save = std::env::var_os("BUTLER_SAVE_VCS").is_some();
            #[cfg(not(feature = "test-hooks"))]
            let save = false;
            if !save && butler_policy::reserved_name(&name) {
                continue;
            }
            if !seen.insert(name.to_lowercase()) {
                return Err(Error::User(format!(
                    "{}: two names differ only by case or Unicode form ('{name}'); rename one so the project works on Windows and macOS",
                    dir.display()
                )));
            }
            let abs = dir.join(&os);
            let md = fs::symlink_metadata(&abs).map_err(|e| Error::io(&abs, e))?;
            let ft = md.file_type();
            let is_dir = ft.is_dir();
            if ignore.is_ignored(&relp, is_dir) {
                let keep = if is_dir {
                    tracked_under(tracked, &relp)
                } else {
                    tracked.contains_key(&relp)
                };
                if !keep {
                    out.ignored
                        .push(if is_dir { format!("{relp}/") } else { relp });
                    continue;
                }
            }
            if is_dir {
                stack.push((abs, relp));
            } else if ft.is_file() || ft.is_symlink() {
                #[cfg(unix)]
                let exec = {
                    use std::os::unix::fs::PermissionsExt;
                    ft.is_file() && md.permissions().mode() & 0o111 != 0
                };
                #[cfg(not(unix))]
                let exec = false;
                out.files.push(WFile {
                    rel: relp,
                    abs,
                    symlink: ft.is_symlink(),
                    size: md.len(),
                    mtime_ns: mtime_ns(&md),
                    exec,
                });
            }
        }
    }
    out.files
        .sort_by(|a, b| a.rel.as_bytes().cmp(b.rel.as_bytes()));
    out.ignored.sort();
    Ok(out)
}

pub fn mtime_ns_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as i64)
}
