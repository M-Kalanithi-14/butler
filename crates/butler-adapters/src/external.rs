//! External adapters: one process per request, JSON on stdin and stdout (SPEC §8.6).
use super::*;
use serde_json::{json, Value};
use std::process::{Command, Stdio};

pub const MANIFEST: &str = "butler-adapter.toml";
const PROTOCOL: u32 = 1;
const MAX_RESPONSE: u64 = 256 << 20;

#[derive(Clone, Debug, Deserialize)]
pub struct Manifest {
    pub id: String,
    #[serde(default = "one")]
    pub version: u32,
    pub protocol: u32,
    #[serde(default)]
    pub extensions: Vec<String>,
    pub command: Vec<String>,
    #[serde(default)]
    pub default_policy: Option<String>,
    #[serde(default)]
    pub capabilities: Vec<String>,
    #[serde(default = "two_minutes")]
    pub timeout_secs: u64,
}
fn one() -> u32 {
    1
}
fn two_minutes() -> u64 {
    120
}

/// A manifest found on disk, with the hash that trust is bound to.
#[derive(Clone, Debug)]
pub struct Found {
    pub manifest: Manifest,
    pub dir: std::path::PathBuf,
    pub hash: String,
    /// Repository adapters need approval; user-installed ones do not.
    pub from_repo: bool,
}

/// Read every `<root>/<id>/butler-adapter.toml`. A bad manifest becomes a warning, never a crash.
pub fn discover(root: &Path, from_repo: bool, warnings: &mut Vec<String>) -> Vec<Found> {
    let Ok(rd) = std::fs::read_dir(root) else {
        return vec![];
    };
    let mut out = vec![];
    for e in rd.flatten().filter(|e| e.path().is_dir()) {
        let file = e.path().join(MANIFEST);
        let Ok(bytes) = std::fs::read(&file) else {
            continue;
        };
        let parsed = std::str::from_utf8(&bytes)
            .map_err(|e| e.to_string())
            .and_then(|t| toml::from_str::<Manifest>(t).map_err(|e| e.to_string()));
        match parsed {
            Ok(m) if m.protocol == PROTOCOL && !m.command.is_empty() => {
                out.push(Found {
                    hash: blake3::hash(&bytes).to_hex().to_string(),
                    manifest: m,
                    dir: e.path(),
                    from_repo,
                });
            }
            Ok(m) => warnings.push(format!(
                "adapter '{}' ignored: needs protocol {PROTOCOL} and a command",
                m.id
            )),
            Err(err) => warnings.push(format!("{}: {err}; adapter ignored", file.display())),
        }
    }
    out
}

pub struct External {
    m: Manifest,
    dir: std::path::PathBuf,
    tmp: std::path::PathBuf,
    id: &'static str,
    exts: &'static [&'static str],
}

impl External {
    /// shortcut: the id and extensions are leaked once per adapter because the trait wants `&'static str`.
    pub fn new(f: &Found, tmp: &Path) -> External {
        let id: &'static str = Box::leak(f.manifest.id.clone().into_boxed_str());
        let exts: Vec<&'static str> = f
            .manifest
            .extensions
            .iter()
            .map(|e| &*Box::leak(e.to_lowercase().into_boxed_str()))
            .collect();
        External {
            m: f.manifest.clone(),
            dir: f.dir.clone(),
            tmp: tmp.to_path_buf(),
            id,
            exts: Box::leak(exts.into_boxed_slice()),
        }
    }

    fn call(&self, req: &Value, timeout: Duration) -> Result<Value, AdapterError> {
        let (prog, args) = self.m.command.split_first().expect("checked at discovery");
        let mut child = Command::new(prog)
            .args(args)
            .current_dir(&self.dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| AdapterError::Parse(format!("cannot start adapter '{}': {e}", self.id)))?;
        let mut stdin = child.stdin.take().expect("piped");
        let body = serde_json::to_vec(req).map_err(|e| AdapterError::Io(e.to_string()))?;
        let writer = std::thread::spawn(move || {
            let _ = stdin.write_all(&body);
        });
        let (mut out, mut err) = (
            child.stdout.take().expect("piped"),
            child.stderr.take().expect("piped"),
        );
        let rd = std::thread::spawn(move || {
            let mut b = vec![];
            let _ = (&mut out).take(MAX_RESPONSE + 1).read_to_end(&mut b);
            b
        });
        let rd_err = std::thread::spawn(move || {
            let mut b = vec![];
            let _ = (&mut err).take(64 << 10).read_to_end(&mut b);
            b
        });
        let start = std::time::Instant::now();
        let status = loop {
            if let Some(s) = child
                .try_wait()
                .map_err(|e| AdapterError::Io(e.to_string()))?
            {
                break s;
            }
            if start.elapsed() > timeout {
                let _ = child.kill();
                let _ = child.wait();
                return Err(AdapterError::TooLarge(format!(
                    "adapter '{}' ran longer than {} s and was stopped",
                    self.id,
                    timeout.as_secs()
                )));
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        let _ = writer.join();
        let (out, err) = (
            rd.join().unwrap_or_default(),
            rd_err.join().unwrap_or_default(),
        );
        if !status.success() {
            return Err(AdapterError::Parse(format!(
                "adapter '{}' exited with {status}: {}",
                self.id,
                String::from_utf8_lossy(&err).trim()
            )));
        }
        if out.len() as u64 > MAX_RESPONSE {
            return Err(AdapterError::TooLarge(
                "adapter response is too large".into(),
            ));
        }
        let v: Value = serde_json::from_slice(&out).map_err(|e| {
            AdapterError::Parse(format!("adapter '{}' sent invalid JSON: {e}", self.id))
        })?;
        if v["protocol"] != PROTOCOL || !v["ok"].is_boolean() {
            return Err(AdapterError::Parse(format!(
                "adapter '{}' sent a response without protocol {PROTOCOL} and ok",
                self.id
            )));
        }
        if v["ok"] == false {
            return Err(AdapterError::Parse(format!(
                "adapter '{}' reports {}: {}",
                self.id,
                v["error"]["code"].as_str().unwrap_or("error"),
                v["error"]["message"].as_str().unwrap_or("")
            )));
        }
        Ok(v)
    }
}

use std::io::Write;

impl FormatAdapter for External {
    fn id(&self) -> &'static str {
        self.id
    }
    fn version(&self) -> u32 {
        self.m.version
    }
    fn extensions(&self) -> &'static [&'static str] {
        self.exts
    }
    fn detect(&self, path: &Path, _: &[u8]) -> Detection {
        Detection {
            confidence: if self.exts.contains(&ext_of(path).as_str()) {
                90
            } else {
                0
            },
        }
    }
    fn default_policy(&self) -> Policy {
        match self.m.default_policy.as_deref() {
            Some("merge") => Policy::Merge,
            Some("lock") => Policy::Lock,
            _ => Policy::Store,
        }
    }
    fn extract(&self, input: &mut dyn Read, limits: &Limits) -> Result<Canonical, AdapterError> {
        let bytes = read_all(input, limits)?;
        std::fs::create_dir_all(&self.tmp).map_err(|e| AdapterError::Io(e.to_string()))?;
        let ext = self.exts.first().copied().unwrap_or("bin");
        let file = self.tmp.join(format!(
            "{}-{}.{ext}",
            std::process::id(),
            &blake3::hash(&bytes).to_hex()[..16]
        ));
        std::fs::write(&file, &bytes).map_err(|e| AdapterError::Io(e.to_string()))?;
        let timeout = Duration::from_secs(self.m.timeout_secs)
            .min(limits.timeout.max(Duration::from_secs(self.m.timeout_secs)));
        let req = json!({"protocol": PROTOCOL, "op": "extract", "adapter": self.id, "input_path": file, "limits": {"timeout_secs": self.m.timeout_secs}});
        let r = self.call(&req, timeout);
        let _ = std::fs::remove_file(&file);
        let v = r?;
        match v.get("canonical") {
            Some(c) if !c.is_null() => Ok(c.clone()),
            _ => Err(AdapterError::Parse(format!(
                "adapter '{}' sent no canonical form",
                self.id
            ))),
        }
    }
    fn diff(
        &self,
        a: &Canonical,
        b: &Canonical,
        opts: &DiffOptions,
    ) -> Result<ChangeSet, AdapterError> {
        let req = json!({"protocol": PROTOCOL, "op": "diff", "a": a, "b": b, "options": {"max_changes": opts.max_changes}});
        let v = self.call(&req, Duration::from_secs(self.m.timeout_secs))?;
        let mut cs: ChangeSet = serde_json::from_value(v["changeset"].clone()).map_err(|e| {
            AdapterError::Parse(format!(
                "adapter '{}' sent an invalid changeset: {e}",
                self.id
            ))
        })?;
        if cs.schema != CHANGESET_SCHEMA {
            return Err(AdapterError::Parse(format!(
                "adapter '{}' sent schema '{}', not '{CHANGESET_SCHEMA}'",
                self.id, cs.schema
            )));
        }
        cs.adapter = self.id.to_string();
        cs.adapter_version = self.m.version;
        if cs.changes.len() > opts.max_changes {
            cs.changes.truncate(opts.max_changes);
            cs.truncated = true;
        }
        Ok(cs)
    }
    fn metadata(&self, _: &Canonical) -> BTreeMap<String, Value> {
        BTreeMap::new()
    }
}
