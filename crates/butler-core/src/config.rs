//! Configuration: repository `.butler/config.toml` over the user config (SPEC §11).
use super::*;
use toml::{Table, Value as T};

/// Keys this version knows (SPEC §11). Other keys give a warning, not an error.
const KNOWN: &[&str] = &[
    "user.name",
    "user.email",
    "core.device_id",
    "core.skip_touched",
    "core.autosave",
    "commit.require_message",
    "commit.require_proxies",
    "commit.enforce_locks",
    "diff.max_changes",
    "diff.show_recalc",
    "profile.name",
    "adapters.pdftotext",
    "locks.confirm_wait_secs",
    "clinical.deid_columns",
    "export.lfs_threshold",
    "gui.theme",
    "gui.language",
    "gui.tour",
    "update.auto_check",
    "update.mode",
    "retention.enabled",
    "retention.autosave_days",
];

/// Values the desktop app accepts for its saved settings; language codes follow butler-gui i18n.
const GUI_THEMES: &[&str] = &["system", "light", "dark", "oled"];
pub const GUI_LANGUAGES: &[&str] = &["en", "ta", "hi"];

/// State of the desktop app's guided tour: `done`, `later`, or `step:<key>` with a lowercase key.
fn valid_tour(v: &str) -> bool {
    matches!(v, "done" | "later")
        || v.strip_prefix("step:")
            .is_some_and(|k| !k.is_empty() && k.bytes().all(|b| b.is_ascii_lowercase()))
}

/// What Butler and Alfred do about a newer release (`update.mode`, SPEC-005 history-tools FR-27).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateMode {
    /// Never check.
    Off,
    /// Tell the user only (the default).
    Notify,
    /// Download and keep the file; the user starts the installation.
    Download,
    /// Download and install, then tell the user.
    Install,
}

impl UpdateMode {
    pub fn parse(v: &str) -> Option<UpdateMode> {
        Some(match v {
            "off" => UpdateMode::Off,
            "notify" => UpdateMode::Notify,
            "download" => UpdateMode::Download,
            "install" => UpdateMode::Install,
            _ => return None,
        })
    }
    pub fn as_str(self) -> &'static str {
        match self {
            UpdateMode::Off => "off",
            UpdateMode::Notify => "notify",
            UpdateMode::Download => "download",
            UpdateMode::Install => "install",
        }
    }
}

/// The update mode. It is read from the user config only: a folder's own config can never switch on a download or
/// an installation. Unset means `notify`; the user's old `update.auto_check = false` means `off` when no mode is set.
pub fn update_mode(auto_check: Option<&str>) -> UpdateMode {
    user_config_get("update.mode")
        .ok()
        .flatten()
        .and_then(|v| UpdateMode::parse(&v))
        .unwrap_or(if auto_check == Some("false") {
            UpdateMode::Off
        } else {
            UpdateMode::Notify
        })
}

/// Scoop and winget keep their own record of what is installed, so a program they placed is updated by them:
/// (name, command to run), found by the folder `exe` is in. `product` is "butler" or "alfred".
pub fn update_managed_by(exe: &Path, product: &str) -> Option<(&'static str, String)> {
    let p = exe.to_string_lossy().replace('\\', "/").to_lowercase();
    let cap = if product == "alfred" {
        "Alfred"
    } else {
        "Butler"
    };
    if p.contains("/scoop/apps/") || p.contains("/scoop/shims/") {
        Some(("Scoop", format!("scoop update {product}")))
    } else if [
        "/microsoft/winget/packages/",
        "/microsoft/winget/links/",
        "/program files/winget/packages/",
        "/program files/winget/links/",
    ]
    .iter()
    .any(|d| p.contains(d))
    {
        Some(("winget", format!("winget upgrade MK.{cap}")))
    } else {
        None
    }
}

/// Where `update_dir` keeps the update of `product`; nothing is made.
pub fn update_dir_path(product: &str) -> Option<PathBuf> {
    user_config_path().and_then(|p| p.parent().map(|d| d.join("updates").join(product)))
}

/// The folder of `update_dir` when it already exists as a real folder (no link, no file at it or above it); nothing
/// is made. `None` otherwise: there is no kept update, or the place is not trusted.
pub fn update_dir_existing(product: &str) -> Option<PathBuf> {
    let dir = update_dir_path(product)?;
    let real =
        |d: &Path| fs::symlink_metadata(d).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink());
    (real(dir.parent()?) && real(&dir)).then_some(dir)
}

/// The folder where a downloaded update of `product` ("butler" or "alfred") is kept, made if needed. It lies in
/// the user's own config folder, which only the user can write (a link or a file in its place is refused), and on
/// Unix it is made private (0700). `None` when there is no such folder.
pub fn update_dir(product: &str) -> Result<PathBuf> {
    let dir = update_dir_path(product)
        .ok_or_else(|| Error::User("no place for a downloaded update: no user folder".into()))?;
    let base = dir.parent().map(Path::to_path_buf).unwrap_or_default();
    for d in [&base, &dir] {
        match fs::symlink_metadata(d) {
            Ok(m) if m.file_type().is_symlink() || !m.is_dir() => {
                return Err(Error::User(format!(
                    "{} is a link or a file, not a folder; update downloads are not kept there",
                    d.display()
                )))
            }
            Ok(_) => {}
            Err(_) => {
                fs::create_dir_all(d).map_err(|e| Error::User(format!("{}: {e}", d.display())))?
            }
        }
        #[cfg(unix)]
        fs::set_permissions(d, std::os::unix::fs::PermissionsExt::from_mode(0o700))
            .map_err(|e| Error::io(d, e))?;
    }
    Ok(dir)
}

/// User-level config file. `BUTLER_USER_CONFIG` overrides the location.
pub fn user_config_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("BUTLER_USER_CONFIG") {
        return Some(p.into());
    }
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    };
    base.map(|b| b.join("butler").join("config.toml"))
}

fn user_table() -> Result<Table> {
    match user_config_path() {
        Some(p) => read_table(&p),
        None => Ok(Table::new()),
    }
}

/// Both the PDF command and adapter approvals come exclusively from the user.
pub(crate) fn user_adapters() -> Result<(String, BTreeMap<String, String>)> {
    let t = user_table()?;
    let pdf = get(&t, "adapters.pdftotext")
        .and_then(T::as_str)
        .unwrap_or("pdftotext");
    let trust = get(&t, "adapters.trust")
        .and_then(|v| v.as_table())
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                .collect()
        })
        .unwrap_or_default();
    Ok((pdf.into(), trust))
}

fn read_table(p: &Path) -> Result<Table> {
    match fs::read_to_string(p) {
        Ok(t) => t
            .parse::<Table>()
            .map_err(|e| Error::User(format!("{}: {e}; fix or delete the bad line", p.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Table::new()),
        Err(e) => Err(Error::io(p, e)),
    }
}

fn merge(base: &mut Table, over: Table) {
    for (k, v) in over {
        match (base.get_mut(&k), v) {
            (Some(T::Table(b)), T::Table(o)) => merge(b, o),
            (_, v) => {
                base.insert(k, v);
            }
        }
    }
}

fn effective(dir: &Path) -> Result<Table> {
    let mut t = user_table()?;
    // Do not let project values hide the user's program, approvals or update notices.
    let mut project = read_table(&dir.join("config.toml"))?;
    for (section, key) in [
        ("adapters", "pdftotext"),
        ("adapters", "trust"),
        ("update", "auto_check"),
        ("update", "mode"),
    ] {
        // `config list` also flattens quoted dotted keys to these names.
        project.retain(|k, _| !k.split('.').take(2).eq([section, key]));
        if let Some(table) = project.get_mut(section).and_then(T::as_table_mut) {
            table.retain(|k, _| k.split('.').next() != Some(key));
        } else {
            // A scalar in place of the section would replace the whole user table.
            project.remove(section);
        }
    }
    merge(&mut t, project);
    Ok(t)
}

fn get<'a>(t: &'a Table, key: &str) -> Option<&'a T> {
    let mut it = key.split('.');
    let mut v = t.get(it.next()?)?;
    for k in it {
        v = v.as_table()?.get(k)?;
    }
    Some(v)
}

fn show(v: &T) -> String {
    match v {
        T::String(s) => s.clone(),
        o => o.to_string(),
    }
}

pub fn load(dir: &Path) -> Result<Config> {
    let t = effective(dir)?;
    let s = |k: &str, d: &str| get(&t, k).and_then(|v| v.as_str()).unwrap_or(d).to_string();
    let who = std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_else(|_| "unknown".into());
    Ok(Config {
        user: User {
            name: s("user.name", &who),
            email: s("user.email", "unknown@localhost"),
        },
        core: Core {
            device_id: s("core.device_id", ""),
        },
    })
}

fn flatten(prefix: &str, t: &Table, out: &mut BTreeMap<String, String>) {
    for (k, v) in t {
        let key = if prefix.is_empty() {
            k.clone()
        } else {
            format!("{prefix}.{k}")
        };
        match v {
            T::Table(sub) => flatten(&key, sub, out),
            v => {
                out.insert(key, show(v));
            }
        }
    }
}

impl Repo {
    fn config_file(&self, global: bool) -> Result<PathBuf> {
        if global {
            user_config_path().ok_or_else(|| {
                Error::User("cannot find the user config folder; set BUTLER_USER_CONFIG".into())
            })
        } else {
            Ok(self.store.root.join("config.toml"))
        }
    }

    /// Report the ignored setting once per operation, even when no PDF is compared.
    pub fn pdf_setting_warning(&self) -> Result<Option<String>> {
        let path = self.config_file(false)?;
        let table = read_table(&path)?;
        let present =
            get(&table, "adapters.pdftotext").is_some() || table.contains_key("adapters.pdftotext");
        Ok(present.then(|| {
            format!(
                "Ignored the PDF program in {}. Only your settings can choose it. Use: {}",
                path.display(),
                Self::PDF_COMMAND
            )
        }))
    }

    pub const PDF_COMMAND: &str = "butler config set --global adapters.pdftotext <path>";

    pub fn config_get(&self, key: &str) -> Result<Option<String>> {
        Ok(get(&effective(&self.store.root)?, key).map(show))
    }

    pub fn config_list(&self) -> Result<BTreeMap<String, String>> {
        let mut out = BTreeMap::new();
        flatten("", &effective(&self.store.root)?, &mut out);
        Ok(out)
    }

    /// Remove a key (and an emptied section) from the repository config. False when it was not set.
    pub(crate) fn config_unset(&self, key: &str) -> Result<bool> {
        let r = self.config_unset_inner(key)?;
        self.audit("config", json!({"unset": key}))?;
        Ok(r)
    }

    fn config_unset_inner(&self, key: &str) -> Result<bool> {
        let path = self.config_file(false)?;
        let mut t = read_table(&path)?;
        let parts: Vec<&str> = key.split('.').collect();
        fn rm(t: &mut Table, parts: &[&str]) -> bool {
            let Some((first, rest)) = parts.split_first() else {
                return false;
            };
            if rest.is_empty() {
                return t.remove(*first).is_some();
            }
            let Some(sub) = t.get_mut(*first).and_then(|v| v.as_table_mut()) else {
                return false;
            };
            let hit = rm(sub, rest);
            if sub.is_empty() {
                t.remove(*first);
            }
            hit
        }
        let hit = rm(&mut t, &parts);
        if hit {
            let text = toml::to_string_pretty(&t).map_err(|e| Error::Internal(e.to_string()))?;
            let dir = path.parent().unwrap_or(Path::new("."));
            atomic_write(&dir.join(".tmp-butler"), &path, text.as_bytes())?;
            let _ = fs::remove_dir(dir.join(".tmp-butler"));
        }
        Ok(hit)
    }

    /// Set a key in the repository config, or the user config with `global`. Returns warnings.
    pub fn config_set(&self, key: &str, value: &str, global: bool) -> Result<Vec<String>> {
        if !global && key == "adapters.pdftotext" {
            return Err(Error::User(format!(
                "Only your settings can choose the PDF program. Use: {}",
                Self::PDF_COMMAND
            )));
        }
        let mut w = self.config_set_inner(key, value, global)?;
        if key == "profile.name" && value == "clinical" && !global {
            w.extend(self.autosaves_left_note()?);
        }
        self.audit(
            "config",
            json!({"set": key, "value": value, "global": global}),
        )?;
        Ok(w)
    }

    fn config_set_inner(&self, key: &str, value: &str, global: bool) -> Result<Vec<String>> {
        set_in_file(&self.config_file(global)?, key, value)
    }
}

fn user_file() -> Result<PathBuf> {
    user_config_path().ok_or_else(|| {
        Error::User("cannot find the user config folder; set BUTLER_USER_CONFIG".into())
    })
}

/// Read one key from the user config alone (no repository needed).
pub fn user_config_get(key: &str) -> Result<Option<String>> {
    Ok(get(&read_table(&user_file()?)?, key).map(show))
}

/// All keys of the user config alone.
pub fn user_config_list() -> Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    flatten("", &read_table(&user_file()?)?, &mut out);
    Ok(out)
}

/// Set a key in the user config alone. No repository audit entry. Returns warnings.
pub fn user_config_set(key: &str, value: &str) -> Result<Vec<String>> {
    set_in_file(&user_file()?, key, value)
}

fn set_in_file(path: &Path, key: &str, value: &str) -> Result<Vec<String>> {
    let parts: Vec<&str> = key.split('.').collect();
    if parts.len() < 2 || parts.iter().any(|p| p.is_empty()) {
        return Err(Error::User(format!(
            "'{key}' is not a config key; use section.name, for example user.name"
        )));
    }
    let ok = match key {
        "gui.theme" => GUI_THEMES.contains(&value),
        "gui.language" => GUI_LANGUAGES.contains(&value),
        "gui.tour" => valid_tour(value),
        "update.auto_check" | "retention.enabled" => matches!(value, "true" | "false"),
        "update.mode" => UpdateMode::parse(value).is_some(),
        "retention.autosave_days" => value.parse::<i64>().is_ok_and(|n| (1..=3650).contains(&n)),
        _ => true,
    };
    if !ok {
        return Err(Error::User(format!("'{value}' is not allowed for {key}")));
    }
    let mut warns = vec![];
    if !KNOWN.contains(&key)
        && !(parts[0] == "remote" && parts.len() == 3)
        && !key.starts_with("adapters.trust.")
    {
        warns.push(format!("unknown config key '{key}'; saved anyway"));
    }
    let mut t = read_table(path)?;
    let v = value
        .parse::<bool>()
        .map(T::Boolean)
        .or_else(|_| value.parse::<i64>().map(T::Integer))
        .unwrap_or_else(|_| T::String(value.to_string()));
    let mut cur = &mut t;
    for p in &parts[..parts.len() - 1] {
        cur = cur
            .entry(p.to_string())
            .or_insert_with(|| T::Table(Table::new()))
            .as_table_mut()
            .ok_or_else(|| Error::User(format!("'{p}' in {} is not a section", path.display())))?;
    }
    cur.insert(parts[parts.len() - 1].to_string(), v);
    let text = toml::to_string_pretty(&t).map_err(|e| Error::Internal(e.to_string()))?;
    let dir = path.parent().unwrap_or(Path::new("."));
    atomic_write(&dir.join(".tmp-butler"), path, text.as_bytes())?;
    let _ = fs::remove_dir(dir.join(".tmp-butler"));
    Ok(warns)
}

#[cfg(test)]
mod tour_tests {
    use super::*;

    #[test]
    fn gui_tour_is_known_and_validated() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("user.toml");
        for ok in ["done", "later", "step:changes"] {
            assert!(set_in_file(&f, "gui.tour", ok).unwrap().is_empty(), "{ok}");
        }
        for bad in ["", "step:", "step:Changes", "step:a b", "maybe", "step:x1"] {
            assert!(set_in_file(&f, "gui.tour", bad).is_err(), "{bad}");
        }
    }
}
