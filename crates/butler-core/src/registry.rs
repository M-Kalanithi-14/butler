//! Adapter registry for a repository: built-in plus external adapters, with trust (SPEC §8.6).
use super::*;
use butler_adapters::external::{self, External, Found};

/// One external adapter and whether it may run.
#[derive(Debug, Serialize)]
pub struct ExternalInfo {
    pub id: String,
    pub source: &'static str,
    pub trusted: bool,
    pub dir: String,
}

impl Repo {
    fn found_adapters(&self, warnings: &mut Vec<String>) -> Vec<Found> {
        let mut v = external::discover(&self.store.root.join("adapters"), true, warnings);
        if let Some(dir) =
            config::user_config_path().and_then(|p| p.parent().map(|d| d.join("adapters")))
        {
            v.extend(external::discover(&dir, false, warnings));
        }
        v
    }

    fn trusted(f: &Found, trust: &BTreeMap<String, String>) -> bool {
        // Only the user can approve a project's manifest and the files beside it.
        !f.from_repo || trust.get(&f.manifest.id) == Some(&f.hash)
    }

    /// Built-in adapters, plus the external adapters that are allowed to run. Warnings name the others.
    pub fn registry(&self) -> Result<(Registry, Vec<String>)> {
        let (pdftotext, trust) = config::user_adapters()?;
        let mut reg = Registry::builtin_with(&pdftotext);
        let mut warnings = vec![];
        warnings.extend(self.pdf_setting_warning()?);
        for f in self.found_adapters(&mut warnings) {
            if Self::trusted(&f, &trust) {
                reg.register(Box::new(External::new(&f, &self.store.root.join("tmp"))));
            } else {
                warnings.push(format!("adapter '{0}' in this repository has not run: it is not trusted. Check every file in {1}, then run: butler adapters trust {0}", f.manifest.id, f.dir.display()));
            }
        }
        Ok((reg, warnings))
    }

    pub fn external_info(&self) -> Vec<ExternalInfo> {
        let (_, trust) = config::user_adapters().unwrap_or_default();
        let mut w = vec![];
        self.found_adapters(&mut w)
            .iter()
            .map(|f| ExternalInfo {
                id: f.manifest.id.clone(),
                source: if f.from_repo { "repository" } else { "user" },
                trusted: Self::trusted(f, &trust),
                dir: f.dir.display().to_string(),
            })
            .collect()
    }

    /// Store the manifest and folder hashes in the user config.
    pub fn trust_adapter(&self, id: &str) -> Result<String> {
        let mut w = vec![];
        let f = self
            .found_adapters(&mut w)
            .into_iter()
            .find(|f| f.manifest.id == id && f.from_repo)
            .ok_or_else(|| {
                Error::User(format!(
                    "no repository adapter '{id}' in {}{}",
                    self.store.root.join("adapters").display(),
                    w.iter().map(|s| format!("\n{s}")).collect::<String>()
                ))
            })?;
        self.config_set(&format!("adapters.trust.{id}"), &f.hash, true)?;
        Ok(format!(
            "Command: {:?}\n{} file(s) in {}\ntrusted '{id}'; changes to any file need approval again",
            f.manifest.command, f.file_count, f.dir.display()
        ))
    }
}
