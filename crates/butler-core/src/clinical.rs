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

/// The log stays locked from checking its last line until the new entry is complete.
pub(crate) struct AuditLine {
    file: File,
    seq: u64,
    prev: String,
    lead: &'static str,
}

/// A secondary audit failure must not change the command's error kind or exit code.
pub(crate) fn audited<T>(result: Result<T>, audit: Result<()>) -> Result<T> {
    let Err(a) = audit else { return result };
    let Err(mut e) = result else {
        return Err(Error::User(format!(
            "done, but the audit line could not be written: {a}"
        )));
    };
    let note = format!(". The audit line also could not be written: {a}");
    match &mut e {
        Error::User(s)
        | Error::Policy(s)
        | Error::Conflict(s)
        | Error::Integrity(s)
        | Error::Internal(s)
        | Error::RepoLocked(s)
        | Error::RefConflict { name: s }
        | Error::Stopped { text: s, .. } => s.push_str(&note),
        Error::Io { source, .. } => {
            *source = std::io::Error::new(source.kind(), format!("{source}{note}"));
        }
    }
    Err(e)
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
             de-identification check: for DICOM files certain header fields (patient name, ID, birth date, address, telephone numbers, institution and physician names), for CSV files marked `phi` only the column names in the first row, never the values; Word, Excel, PDF and other types are not read at all, and a commit that changes such a file marked `phi` warns; \
             commits signed when a key exists; hash-chained audit log (`butler audit verify`); \
             no forced branch delete, no gc, no autosave.\n\
             These controls help with audit-trail rules. They do not make the system compliant on their own."
        } else {
            "Profile: default\nThe clinical profile adds audit and de-identification controls: `butler config set profile.name clinical`.\n\
             Those controls help with audit-trail rules. They do not make the system compliant on their own."
        };
        let mut text = text.to_string();
        if name == "clinical" {
            if let Some(n) = self.autosaves_left_note()? {
                text.push_str(&format!("\n{n}"));
            }
        }
        Ok((name, text))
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

    /// Whether the de-identification gate can read this file: DICOM (by name or by the DICM mark), and a CSV file
    /// that really is text (no NUL byte in its first 1024 bytes, and no ZIP or PDF head under the name `.csv`).
    fn gate_reads(&self, rel: &str) -> bool {
        let path = self.root.join(rel);
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if matches!(ext.as_str(), "dcm" | "dicom") {
            return true;
        }
        let mut head = vec![0u8; 1024];
        let n = if links::here(&path, rel).is_some_and(|m| m.is_file()) {
            fs::File::open(&path)
                .and_then(|mut f| f.read(&mut head))
                .unwrap_or(0)
        } else {
            0
        };
        let head = &head[..n];
        if n >= 132 && &head[128..132] == b"DICM" {
            return true;
        }
        ext == "csv"
            && n > 0
            && !head.contains(&0)
            && !head.starts_with(b"PK\x03\x04")
            && !head.starts_with(b"%PDF")
    }

    /// Of these changed (added or modified) files, the ones marked `phi` that the gate cannot check (FR-20).
    pub(crate) fn unchecked_phi_of<'a>(
        &self,
        files: impl Iterator<Item = &'a str>,
        attrs: &butler_policy::Attrs,
    ) -> Vec<String> {
        files
            .filter(|k| attrs.resolve(k).phi && !self.gate_reads(k))
            .map(String::from)
            .collect()
    }

    /// Up to 10 names, control characters shown as escapes, then " and N more"; the whole list is in `--json`.
    pub fn names_text(files: &[String]) -> String {
        let plain = |s: &str| -> String {
            s.chars()
                .map(|c| {
                    if c.is_control() {
                        format!("\\u{{{:x}}}", c as u32)
                    } else {
                        c.to_string()
                    }
                })
                .collect()
        };
        let shown = files
            .iter()
            .take(10)
            .map(|f| plain(f))
            .collect::<Vec<_>>()
            .join(", ");
        let more = files.len().saturating_sub(10);
        if more > 0 {
            format!("{shown} and {more} more")
        } else {
            shown
        }
    }

    /// The warning text for those files: the first 10 are named, then their number; complete in `--json`.
    pub fn unchecked_phi_text(files: &[String]) -> String {
        let shown = Self::names_text(files);
        format!(
            "{} file(s) marked `phi` were not checked for personal data, because the check cannot read their type: {shown}. The check reads certain DICOM header fields and, in a CSV file, only the column names in the first row, never the values; Word, Excel and PDF files are not read at all. Look at these files yourself before you share this version.",
            files.len()
        )
    }

    /// For Alfred, before the save: the changed files that the save would warn about. Empty outside the clinical profile.
    pub fn unchecked_phi_pending(&self) -> Result<Vec<String>> {
        if !self.is_clinical()? {
            return Ok(vec![]);
        }
        let st = self.status(false)?;
        let (attrs, _) = butler_policy::Attrs::load(&self.root)?;
        Ok(self.unchecked_phi_of(
            st.added.iter().chain(&st.modified).map(String::as_str),
            &attrs,
        ))
    }

    /// Identifiers found in one changed file. Only DICOM files and CSV files with the `phi` attribute are read.
    pub(crate) fn deid_findings(&self, rel: &str, phi: bool) -> Result<Vec<String>> {
        let path = self.root.join(rel);
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        // a link is never read through
        if !links::here(&path, rel).is_some_and(|m| m.is_file()) {
            return Ok(vec![]);
        }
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

    /// `audit` for a change that is already done: when the line cannot be written, the message says that the
    /// change happened (the command still ends in an error).
    pub(crate) fn audit_done(&self, event: &str, detail: Value2) -> Result<()> {
        audited(Ok(()), self.audit(event, detail))
    }

    /// Append one event to `logs/audit.log` (clinical profile only). Each line holds the BLAKE3 hash of the line before.
    pub fn audit(&self, event: &str, detail: Value2) -> Result<()> {
        self.finish_audit(self.prepare_audit()?, event, detail)
    }

    /// shortcut: the whole file is read on each append, fine for thousands of lines; keep a tail offset when it is not.
    fn prepare_audit(&self) -> Result<Option<AuditLine>> {
        if !self.is_clinical()? {
            return Ok(None);
        }
        let dir = self.audit_dir();
        fs::create_dir_all(&dir).map_err(|e| Error::io(&dir, e))?;
        let path = dir.join("audit.log");
        let mut f = butler_store::retry_busy(|| {
            fs::OpenOptions::new()
                .read(true)
                .append(true)
                .create(true)
                .open(&path)
        })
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
        let lead = if text.is_empty() || text.ends_with('\n') {
            ""
        } else {
            "\n"
        };
        Ok(Some(AuditLine {
            file: f,
            seq,
            prev,
            lead,
        }))
    }

    pub(crate) fn prepare_push_audit(&self) -> Result<Option<AuditLine>> {
        let line = self.prepare_audit()?;
        if let Some(entry) = &line {
            // Check the second file without changing the hash. A first entry creates it.
            let head = self.audit_dir().join("audit.head");
            if let Err(e) = fs::OpenOptions::new().write(true).open(&head) {
                if entry.seq != 1 || e.kind() != std::io::ErrorKind::NotFound {
                    return Err(Error::io(&head, e));
                }
            }
        }
        Ok(line)
    }

    pub(crate) fn finish_audit(
        &self,
        line: Option<AuditLine>,
        event: &str,
        detail: Value2,
    ) -> Result<()> {
        let Some(AuditLine {
            file: mut f,
            seq,
            prev,
            lead,
        }) = line
        else {
            return Ok(());
        };
        let dir = self.audit_dir();
        let path = dir.join("audit.log");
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

#[cfg(test)]
mod phi_text_tests {
    use crate::Repo;

    #[test]
    fn control_characters_in_names_are_shown_as_escapes() {
        let t = Repo::unchecked_phi_text(&["a\u{1b}[31mred\n.docx".to_string()]);
        assert!(t.contains("a\\u{1b}[31mred\\u{a}.docx"), "{t}");
        assert!(!t.contains('\u{1b}') && !t.contains("red\n"), "{t}");
    }

    /// Alfred lists what the commit lists: a rename alone is nothing new, a rename with a change is.
    #[test]
    fn alfred_and_the_commit_list_the_same_for_renames() {
        let t = tempfile::tempdir().unwrap();
        let (r, _) = Repo::init(t.path()).unwrap();
        r.config_set("user.name", "T", false).unwrap();
        r.config_set("profile.name", "clinical", false).unwrap();
        let d = t.path();
        std::fs::write(d.join(".butlerattributes"), "*.docx phi\n").unwrap();
        std::fs::write(d.join("a.docx"), "synthetic one").unwrap();
        let save = |m: &str| {
            r.commit_with(m, false, &[], false, Some("synthetic test change"), None)
                .unwrap()
        };
        save("start");
        std::fs::rename(d.join("a.docx"), d.join("b.docx")).unwrap();
        assert!(r.unchecked_phi_pending().unwrap().is_empty());
        assert!(save("renamed only").unchecked_phi.is_empty());
        std::fs::rename(d.join("b.docx"), d.join("c.docx")).unwrap();
        std::fs::write(d.join("c.docx"), "synthetic two").unwrap();
        assert_eq!(r.unchecked_phi_pending().unwrap(), ["c.docx"]);
        assert_eq!(save("renamed and changed").unchecked_phi, ["c.docx"]);
    }
}
