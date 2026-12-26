//! `run`, `rerun` and the provenance exports (SPEC §13.5, M8).
use super::*;
use butler_prov::{CrateFile, Run};
use rayon::prelude::*;

#[derive(Debug, Serialize)]
pub struct RunResult {
    pub commit: String,
    pub exit_code: i32,
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct RerunResult {
    pub commit: String,
    pub exit_code: i32,
    /// (path, "identical" | "different" | "missing")
    pub outputs: Vec<(String, &'static str)>,
    pub identical: bool,
    pub warnings: Vec<String>,
}

type Snap = BTreeMap<String, (ObjectId, u64)>;
/// (commit hex, device, author name, record)
type RunRow = (String, String, String, ProvRecord);

impl Repo {
    /// Content hash and size of every file the next commit would see.
    fn snapshot(&self) -> Result<Snap> {
        let head = match self.head_commit()? {
            Some(h) => self.files_of(&h)?,
            None => BTreeMap::new(),
        };
        let ignore = butler_policy::Ignore::load(&self.root)?;
        let walked = walk::walk(&self.root, &ignore, &head)?;
        let idx = Index::load(&self.store);
        let hashed: Vec<Result<(String, (ObjectId, u64))>> = walked
            .files
            .par_iter()
            .map(|f| {
                let h = match idx.fresh(f) {
                    Some(e) => e.content_hash,
                    None => status::hash_file(f)?,
                };
                Ok((f.rel.clone(), (h, f.size)))
            })
            .collect();
        hashed.into_iter().collect()
    }

    fn pick(snap: &Snap, path: &str) -> Vec<(String, (ObjectId, u64))> {
        let pre = format!("{path}/");
        snap.iter()
            .filter(|(k, _)| path.is_empty() || *k == path || k.starts_with(&pre))
            .map(|(k, v)| (k.clone(), *v))
            .collect()
    }

    fn pv(v: Vec<(String, (ObjectId, u64))>) -> Vec<PathVersion> {
        v.into_iter()
            .map(|(path, (content_hash, size))| PathVersion {
                path,
                content_hash,
                size,
            })
            .collect()
    }

    /// Run a command and commit what it changed, with a run record (SPEC §13.5). Inputs are only the
    /// declared ones; files the command reads without being told are not traced.
    pub fn run(
        &self,
        argv: &[String],
        inputs: &[String],
        outputs: &[String],
        message: Option<&str>,
        shell: bool,
        cwd: &Path,
    ) -> Result<RunResult> {
        if self.merge_state()?.is_some() {
            return Err(Error::User(
                "a merge is in progress; finish it first, or run `butler merge --abort`".into(),
            ));
        }
        let before = self.snapshot()?;
        let mut ins = vec![];
        for i in inputs {
            let p = norm_user_path(i)?;
            let hit = Self::pick(&before, &p);
            if hit.is_empty() {
                return Err(Error::User(format!(
                    "input '{i}' is not a file in the repository folder; check the path"
                )));
            }
            ins.extend(hit);
        }
        let info = butler_prov::run(argv, shell, cwd)?;
        let after = self.snapshot()?;
        let mut outs: Snap = after
            .iter()
            .filter(|(k, v)| before.get(*k).map(|b| b.0) != Some(v.0))
            .map(|(k, v)| (k.clone(), *v))
            .collect();
        let mut warnings = vec![];
        for o in outputs {
            let p = norm_user_path(o)?;
            let hit = Self::pick(&after, &p);
            if hit.is_empty() {
                warnings.push(format!("declared output '{o}' does not exist after the run (or is ignored); not recorded"));
            }
            outs.extend(hit);
        }
        let rel_cwd = cwd
            .strip_prefix(&self.root)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| ".".into());
        let mut extra = BTreeMap::new();
        if shell {
            extra.insert("shell".to_string(), Value::Bool(true));
        }
        let rec = ProvRecord {
            v: 1,
            command: argv.to_vec(),
            cwd: rel_cwd,
            exit_code: info.exit_code,
            started: info.started,
            ended: info.ended,
            inputs: Self::pv(ins),
            outputs: Self::pv(outs.into_iter().collect()),
            env: info.env,
            tool_versions: info.tool_versions,
            extra,
        };
        let (pid, _) = self.write(TAG_PROV, &rec)?;
        let msg = message.map_or_else(|| format!("run: {}", argv.join(" ")), String::from);
        let c = self.commit_inner(
            &msg,
            true,
            &[],
            CommitOpts {
                prov: Some(pid),
                ..Default::default()
            },
        )?;
        warnings.extend(c.warnings);
        Ok(RunResult {
            commit: c.id,
            exit_code: info.exit_code,
            inputs: rec.inputs.iter().map(|p| p.path.clone()).collect(),
            outputs: rec.outputs.iter().map(|p| p.path.clone()).collect(),
            warnings,
        })
    }

    fn prov_of(&self, rev: &str) -> Result<(ObjectId, Commit, ProvRecord)> {
        let id = self.resolve(rev)?;
        let c = self.commit_obj(&id)?;
        let p = c.prov.ok_or_else(|| {
            Error::User(format!(
                "{rev} was not made by `butler run`; pick a version from `butler log` whose message starts with 'run:'"
            ))
        })?;
        let rec = self.read(TAG_PROV, &p)?;
        Ok((id, c, rec))
    }

    /// Run the recorded command again in the working folder and compare outputs byte for byte.
    pub fn rerun(&self, rev: &str) -> Result<RerunResult> {
        let (id, _, rec) = self.prov_of(rev)?;
        let mut warnings = vec![];
        let now = self.snapshot()?;
        for i in &rec.inputs {
            if now.get(&i.path).map(|v| v.0) != Some(i.content_hash) {
                warnings.push(format!(
                    "input {} differs from the recorded one; outputs may differ for that reason",
                    i.path
                ));
            }
        }
        let shell = matches!(rec.extra.get("shell"), Some(Value::Bool(true)));
        let cwd = if rec.cwd == "." {
            self.root.clone()
        } else {
            self.root.join(&rec.cwd)
        };
        let info = butler_prov::run(&rec.command, shell, &cwd)?;
        let after = self.snapshot()?;
        let outputs: Vec<(String, &'static str)> = rec
            .outputs
            .iter()
            .map(|o| {
                let st = match after.get(&o.path) {
                    None => "missing",
                    Some(v) if v.0 == o.content_hash => "identical",
                    Some(_) => "different",
                };
                (o.path.clone(), st)
            })
            .collect();
        Ok(RerunResult {
            commit: id.to_hex(),
            exit_code: info.exit_code,
            identical: outputs.iter().all(|o| o.1 == "identical"),
            outputs,
            warnings,
        })
    }

    /// Run records in the history of `rev`, oldest first.
    fn runs_upto(&self, rev: &str) -> Result<(ObjectId, Commit, Vec<RunRow>)> {
        let id = self.resolve(rev)?;
        let head = self.commit_obj(&id)?;
        let mut v = vec![];
        for a in self.ancestors(&id)? {
            let c = self.commit_obj(&a)?;
            if let Some(p) = c.prov {
                let dev = match c.meta.get("device") {
                    Some(Value::Text(d)) if !d.is_empty() => d.clone(),
                    _ => format!(
                        "{:x}",
                        blake3::hash(c.author.email.as_bytes()).as_bytes()[0]
                    ),
                };
                v.push((
                    c.time,
                    a.to_hex(),
                    dev,
                    c.author.name.clone(),
                    self.read::<ProvRecord>(TAG_PROV, &p)?,
                ));
            }
        }
        v.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
        Ok((
            id,
            head,
            v.into_iter().map(|(_, c, d, n, r)| (c, d, n, r)).collect(),
        ))
    }

    fn as_runs(v: &[RunRow]) -> Vec<Run<'_>> {
        v.iter()
            .map(|(c, d, n, r)| Run {
                commit: c.clone(),
                agent: d.clone(),
                agent_name: n.clone(),
                rec: r,
            })
            .collect()
    }

    /// PROV-O for every recorded run up to `rev`. `format` is `jsonld` or `ttl`.
    pub fn export_prov(&self, rev: &str, format: &str) -> Result<String> {
        let t = self.export_prov_inner(rev, format)?;
        self.audit(
            "export",
            json!({"what": "prov", "rev": rev, "format": format}),
        )?;
        Ok(t)
    }

    fn export_prov_inner(&self, rev: &str, format: &str) -> Result<String> {
        let (_, _, recs) = self.runs_upto(rev)?;
        if recs.is_empty() {
            return Err(Error::User(format!(
                "no run records up to {rev}; make some with `butler run -- <command>`"
            )));
        }
        let tr = butler_prov::triples(&Self::as_runs(&recs));
        match format {
            "jsonld" => serde_json::to_string_pretty(&butler_prov::jsonld(&tr))
                .map_err(|e| Error::Internal(e.to_string())),
            "ttl" => Ok(butler_prov::turtle(&tr)),
            f => Err(Error::User(format!(
                "unknown format '{f}'; use jsonld or ttl"
            ))),
        }
    }

    /// Write the files of `rev` and `ro-crate-metadata.json` into `to` (RO-Crate 1.1). Returns the file count.
    pub fn export_rocrate(&self, rev: &str, to: &Path) -> Result<usize> {
        let n = self.export_rocrate_inner(rev, to)?;
        self.audit(
            "export",
            json!({"what": "rocrate", "rev": rev, "to": to.display().to_string()}),
        )?;
        Ok(n)
    }

    fn export_rocrate_inner(&self, rev: &str, to: &Path) -> Result<usize> {
        if to.exists()
            && fs::read_dir(to)
                .map_err(|e| Error::io(to, e))?
                .next()
                .is_some()
        {
            return Err(Error::User(format!(
                "{} is not empty; pick a new or empty folder",
                to.display()
            )));
        }
        let (id, head, recs) = self.runs_upto(rev)?;
        // Restore checks all paths before it creates the destination.
        self.restore(&[".".to_string()], Some(&id.to_hex()), Some(to), true)?;
        fs::create_dir_all(to).map_err(|e| Error::io(to, e))?; // no file may have been written
        let mut files = vec![];
        for (path, l) in self.files_of(&id)? {
            if l.kind == EntryKind::File {
                files.push(CrateFile {
                    path,
                    size: self.read::<BlobManifest>(TAG_BLOB, &l.id)?.size,
                });
            }
        }
        let name = self.root.file_name().map_or_else(
            || "butler-project".into(),
            |n| n.to_string_lossy().into_owned(),
        );
        let meta = butler_prov::rocrate(&name, &files, &Self::as_runs(&recs), head.time);
        let text =
            serde_json::to_string_pretty(&meta).map_err(|e| Error::Internal(e.to_string()))?;
        let f = to.join("ro-crate-metadata.json");
        butler_store::retry_busy(|| fs::write(&f, &text)).map_err(|e| Error::io(&f, e))?;
        Ok(files.len())
    }
}
