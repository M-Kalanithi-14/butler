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
    "update.auto_check",
];

/// Values the desktop app accepts for its saved settings; language codes follow butler-gui i18n.
const GUI_THEMES: &[&str] = &["system", "light", "dark", "oled"];
const GUI_LANGUAGES: &[&str] = &["en", "hi", "ta"];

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

/// Approved external adapters: id -> manifest hash. Read from the user config only,
/// so a cloned repository cannot approve its own code.
pub(crate) fn user_trust() -> BTreeMap<String, String> {
    let t = user_config_path()
        .and_then(|p| read_table(&p).ok())
        .unwrap_or_default();
    get(&t, "adapters.trust")
        .and_then(|v| v.as_table())
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                .collect()
        })
        .unwrap_or_default()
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
    let mut t = match user_config_path() {
        Some(p) => read_table(&p)?,
        None => Table::new(),
    };
    merge(&mut t, read_table(&dir.join("config.toml"))?);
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
        let w = self.config_set_inner(key, value, global)?;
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
        "update.auto_check" => matches!(value, "true" | "false"),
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
