//! Clinical profile: reason for change, de-identification gate, audit log (SPEC §12, M10).
//! It gives controls that help with audit-trail rules. It does not make a system compliant on its own.
use super::*;
use butler_adapters::{Dicom, FormatAdapter, Limits};
use std::io::{Read, Write};

/// Default DICOM tags that must be empty (SPEC §12.4). Not configurable downwards.
const DICOM_TAGS: &[(&str, &str)] = &[
    ("(0010,0010)", "PatientName"),
    ("(0010,0020)", "PatientID"),
    ("(0010,0030)", "PatientBirthDate"),
    ("(0010,1040)", "PatientAddress"),
    ("(0010,2154)", "PatientTelephoneNumbers"),
    ("(0008,0080)", "InstitutionName"),
    ("(0008,0090)", "ReferringPhysicianName"),
    ("(0008,1050)", "PerformingPhysicianName"),
    ("(0010,1000)", "OtherPatientIDs"),
];
const CSV_COLUMNS: &[&str] = &[
    "name",
    "patient_name",
    "mrn",
    "uhid",
    "aadhaar",
    "phone",
    "mobile",
    "address",
    "email",
    "dob",
    "date_of_birth",
];

fn norm_col(s: &str) -> String {
    s.trim()
        .trim_matches(|c| c == '"' || c == '\'' || c == '\u{feff}')
        .trim()
        .to_lowercase()
        .replace([' ', '-'], "_")
}

#[derive(Debug, Serialize)]
pub struct AuditReport {
    pub entries: u64,
}

impl Repo {
    pub fn is_clinical(&self) -> Result<bool> {
        Ok(self.config_get("profile.name")?.as_deref() == Some("clinical"))
    }

    pub(crate) fn forbid_in_clinical(&self, what: &str) -> Result<()> {
        if self.is_clinical()? {
            return Err(Error::Policy(format!(
                "{what} is refused in the clinical profile; it could remove or hide history"
            )));
        }
        Ok(())
    }

    /// Text for `butler profile show`.
    pub fn profile_show(&self) -> Result<(String, String)> {
        let name = self
            .config_get("profile.name")?
            .unwrap_or_else(|| "default".into());
        let text = if name == "clinical" {
            "Profile: clinical\n\
             Active controls: reason for change on every commit (10 characters at least); \
             de-identification check of DICOM files and of CSV files marked `phi`; \
             commits signed when a key exists; hash-chained audit log (`butler audit verify`); \
             no forced branch delete, no gc, no autosave.\n\
             These controls help with audit-trail rules. They do not make the system compliant on their own."
        } else {
            "Profile: default\nThe clinical profile adds audit and de-identification controls: `butler config set profile.name clinical`.\n\
             Those controls help with audit-trail rules. They do not make the system compliant on their own."
        };
        Ok((name, text.to_string()))
    }

    // ---- reason ---------------------------------------------------------------

    pub(crate) fn check_reason(&self, reason: Option<&str>) -> Result<()> {
        if reason.is_none_or(|r| r.trim().chars().count() < 10) {
            return Err(Error::Policy(
                "the clinical profile needs a reason for change: add --reason \"<why, 10 characters at least>\"".into(),
            ));
        }
        Ok(())
    }

    // ---- de-identification ----------------------------------------------------

    /// Identifiers found in one changed file. Only DICOM files and CSV files with the `phi` attribute are read.
    pub(crate) fn deid_findings(&self, rel: &str, phi: bool) -> Result<Vec<String>> {
        let path = self.root.join(rel);
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let Ok(mut f) = fs::File::open(&path) else {
            return Ok(vec![]);
        };
        let mut head = vec![0u8; 132];
        let n = f.read(&mut head).unwrap_or(0);
        let dicom = ext == "dcm" || ext == "dicom" || (n == 132 && &head[128..132] == b"DICM");
        if dicom {
            drop(f);
            let f = fs::File::open(&path).map_err(|e| Error::io(&path, e))?;
            let canon = match Dicom.extract(&mut std::io::BufReader::new(f), &Limits::default()) {
                Ok(c) => c,
                Err(e) => {
                    return Ok(vec![format!(
                        "{rel}: cannot read the DICOM header ({e}), so it cannot be shown to be de-identified"
                    )])
                }
            };
            return Ok(DICOM_TAGS
                .iter()
                .filter(|(k, _)| {
                    canon["tags"][*k]["value"]
                        .as_str()
                        .is_some_and(|v| !v.trim().is_empty())
                })
                .map(|(k, n)| format!("{rel}: DICOM {n} {k} is not empty"))
                .collect());
        }
        if phi && ext == "csv" {
            let mut buf = head[..n].to_vec();
            f.take(64 * 1024).read_to_end(&mut buf).ok();
            let first = String::from_utf8_lossy(&buf);
            let first = first.lines().next().unwrap_or("");
            let mut deny: Vec<String> = CSV_COLUMNS.iter().map(|s| s.to_string()).collect();
            if let Some(extra) = self.config_get("clinical.deid_columns")? {
                deny.extend(extra.split(',').map(norm_col).filter(|s| !s.is_empty()));
            }
            return Ok(first
                .split([',', ';', '\t'])
                .filter(|h| deny.contains(&norm_col(h)))
                .map(|h| format!("{rel}: CSV column '{}' looks like an identifier", h.trim()))
                .collect());
        }
        Ok(vec![])
    }

    // ---- audit log --------------------------------------------------------------

    fn audit_dir(&self) -> PathBuf {
        self.store.root.join("logs")
    }

    /// Append one event to `logs/audit.log` (clinical profile only). Each line holds the BLAKE3 hash of the line before.
    /// shortcut: the whole file is read on each append, fine for thousands of lines; keep a tail offset when it is not.
    pub fn audit(&self, event: &str, detail: Value2) -> Result<()> {
        if !self.is_clinical()? {
            return Ok(());
        }
        let dir = self.audit_dir();
        fs::create_dir_all(&dir).map_err(|e| Error::io(&dir, e))?;
        let path = dir.join("audit.log");
        let mut f = fs::OpenOptions::new()
            .read(true)
            .append(true)
            .create(true)
            .open(&path)
            .map_err(|e| Error::io(&path, e))?;
        f.lock().map_err(|e| Error::io(&path, e))?;
        let mut text = String::new();
        f.read_to_string(&mut text)
            .map_err(|e| Error::io(&path, e))?;
        let last = text.lines().rev().find(|l| !l.trim().is_empty());
        let (seq, prev) = match last {
            Some(l) => {
                let v: serde_json::Value = serde_json::from_str(l).map_err(|_| {
                    Error::Integrity(
                        "audit.log: the last line is damaged; run `butler audit verify`".into(),
                    )
                })?;
                (
                    v["seq"].as_u64().unwrap_or(0) + 1,
                    blake3::hash(l.as_bytes()).to_hex().to_string(),
                )
            }
            None => (1, "0".repeat(64)),
        };
        let line = json!({
            "seq": seq,
            "time": jiff::Timestamp::now().to_string(),
            "user": self.config.user.name,
            "device": self.config.core.device_id,
            "event": event,
            "detail": detail,
            "prev_hash": prev,
        })
        .to_string();
        let lead = if text.is_empty() || text.ends_with('\n') {
            ""
        } else {
            "\n"
        };
        f.write_all(format!("{lead}{line}\n").as_bytes())
            .map_err(|e| Error::io(&path, e))?;
        // second copy of the newest hash: it catches a change to the last line
        let head = dir.join("audit.head");
        fs::write(
            &head,
            json!({"count": seq, "hash": blake3::hash(line.as_bytes()).to_hex().to_string()})
                .to_string(),
        )
        .map_err(|e| Error::io(&head, e))?;
        Ok(())
    }

    /// Check the hash chain and the newest-hash copy. Exit code 3 on any difference.
    pub fn audit_verify(&self) -> Result<AuditReport> {
        let dir = self.audit_dir();
        let text = fs::read_to_string(dir.join("audit.log")).unwrap_or_default();
        let bad = |n: usize, why: &str| Error::Integrity(format!("audit.log line {n}: {why}"));
        let mut prev = "0".repeat(64);
        let mut count = 0u64;
        for (i, l) in text
            .lines()
            .enumerate()
            .filter(|(_, l)| !l.trim().is_empty())
        {
            let v: serde_json::Value =
                serde_json::from_str(l).map_err(|_| bad(i + 1, "not valid JSON"))?;
            if v["prev_hash"].as_str() != Some(&prev) {
                return Err(bad(
                    i + 1,
                    "does not follow the line before it (a line was changed, removed or added)",
                ));
            }
            count += 1;
            if v["seq"].as_u64() != Some(count) {
                return Err(bad(i + 1, "the sequence number is wrong"));
            }
            prev = blake3::hash(l.as_bytes()).to_hex().to_string();
        }
        let head: Option<serde_json::Value> = fs::read_to_string(dir.join("audit.head"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok());
        match head {
            Some(h) if h["count"].as_u64() == Some(count) && h["hash"].as_str() == Some(&prev) => {}
            Some(_) => {
                return Err(Error::Integrity(
                    "audit.log: the newest entry does not match audit.head (the end of the log was changed or cut)".into(),
                ))
            }
            None if count > 0 => {
                return Err(Error::Integrity("audit.log: audit.head is missing".into()))
            }
            None => {}
        }
        Ok(AuditReport { entries: count })
    }
}

type Value2 = serde_json::Value;
