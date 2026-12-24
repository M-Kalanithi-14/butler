//! FormatAdapter trait, registry and built-in adapters (SPEC §8).
//! An adapter turns stored bytes into views. It never changes stored bytes.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Read;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::time::Duration;

mod binary;
mod csv_adapter;
mod dicom;
pub use dicom::Dicom;
mod docx;
pub mod external;
mod image_adapter;
mod ipynb;
mod json_adapter;
pub mod merge3;
mod ooxml;
#[cfg(test)]
mod ooxml_tests;
mod pdf;
mod pptx;
mod text;
pub mod units;
mod xlsx;

pub use butler_policy::Policy;

/// Adapter-defined canonical form. A JSON value keeps the cache simple and diffable.
/// shortcut: JSON `Value` instead of a per-adapter serde type; switch if extraction cost shows in benchmarks.
pub type Canonical = serde_json::Value;

pub struct Detection {
    /// 0..=100
    pub confidence: u8,
}

/// Safety limits for extraction (SPEC §8.2). `timeout` is advisory in M3: see docs/STATUS.md.
#[derive(Clone, Debug)]
pub struct Limits {
    pub max_input_bytes: u64,
    pub max_uncompressed_bytes: u64,
    pub max_zip_entries: u32,
    pub max_xml_depth: u32,
    pub timeout: Duration,
}
impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_input_bytes: 2 << 30,
            max_uncompressed_bytes: 1 << 30,
            max_zip_entries: 10_000,
            max_xml_depth: 256,
            timeout: Duration::from_secs(60),
        }
    }
}

#[derive(Clone, Debug)]
pub struct DiffOptions {
    pub max_changes: usize,
    pub show_recalc: bool,
    /// Key columns for `csv`.
    pub key: Vec<String>,
}
impl Default for DiffOptions {
    fn default() -> Self {
        DiffOptions {
            max_changes: 2000,
            show_recalc: false,
            key: vec![],
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum AdapterError {
    #[error("operation not supported by this adapter")]
    Unsupported,
    #[error("cannot read the file as this format: {0}")]
    Parse(String),
    #[error("{0}")]
    TooLarge(String),
    #[error("adapter crashed: {0}")]
    Panic(String),
    #[error("cannot read the file: {0}")]
    Io(String),
}

pub struct Conflict {
    pub locator: String,
    pub description: String,
}
pub enum MergeOutcome {
    Clean(Vec<u8>),
    Conflicted {
        bytes_with_markers: Option<Vec<u8>>,
        conflicts: Vec<Conflict>,
    },
}
pub enum PreviewKind {
    Text,
    Html,
    Png,
}
pub struct Preview {
    pub kind: PreviewKind,
    pub bytes: Vec<u8>,
}

pub trait FormatAdapter: Send + Sync {
    fn id(&self) -> &'static str;
    /// Bump when the canonical form changes (it is part of the cache key).
    fn version(&self) -> u32;
    fn extensions(&self) -> &'static [&'static str];
    fn detect(&self, path: &Path, head: &[u8]) -> Detection;
    fn default_policy(&self) -> Policy;
    fn extract(&self, input: &mut dyn Read, limits: &Limits) -> Result<Canonical, AdapterError>;
    fn diff(
        &self,
        a: &Canonical,
        b: &Canonical,
        opts: &DiffOptions,
    ) -> Result<ChangeSet, AdapterError>;
    fn merge(
        &self,
        _base: &[u8],
        _ours: &[u8],
        _theirs: &[u8],
    ) -> Result<MergeOutcome, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn preview(&self, _c: &Canonical, _kind: PreviewKind) -> Result<Option<Preview>, AdapterError> {
        Ok(None)
    }
    fn metadata(&self, c: &Canonical) -> BTreeMap<String, serde_json::Value>;
}

// ---- ChangeSet (SPEC §8.3) -------------------------------------------------

pub const CHANGESET_SCHEMA: &str = "butler.changeset/1";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Op {
    Add,
    Remove,
    Modify,
    Move,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inline {
    /// "insert" or "delete"
    pub op: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub op: Op,
    pub kind: String,
    pub locator: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inline: Vec<Inline>,
}

impl Change {
    pub fn new(op: Op, kind: &str, locator: impl Into<String>) -> Change {
        Change {
            op,
            kind: kind.into(),
            locator: locator.into(),
            label: None,
            before: None,
            after: None,
            inline: vec![],
        }
    }
    pub fn before(mut self, s: impl Into<String>) -> Change {
        self.before = Some(s.into());
        self
    }
    pub fn after(mut self, s: impl Into<String>) -> Change {
        self.after = Some(s.into());
        self
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Summary {
    pub added: usize,
    pub removed: usize,
    pub modified: usize,
    pub moved: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChangeSet {
    pub schema: String,
    pub path: String,
    pub adapter: String,
    pub adapter_version: u32,
    pub old: Option<String>,
    pub new: Option<String>,
    pub summary: Summary,
    pub changes: Vec<Change>,
    pub notes: Vec<String>,
    pub truncated: bool,
    #[serde(skip)]
    max: usize,
}

impl ChangeSet {
    pub fn new(adapter: &str, version: u32, opts: &DiffOptions) -> ChangeSet {
        ChangeSet {
            schema: CHANGESET_SCHEMA.into(),
            path: String::new(),
            adapter: adapter.into(),
            adapter_version: version,
            old: None,
            new: None,
            summary: Summary::default(),
            changes: vec![],
            notes: vec![],
            truncated: false,
            max: opts.max_changes,
        }
    }
    /// Count the change; keep it only below the cap (SPEC §8.3).
    pub fn push(&mut self, c: Change) {
        match c.op {
            Op::Add => self.summary.added += 1,
            Op::Remove => self.summary.removed += 1,
            Op::Modify => self.summary.modified += 1,
            Op::Move => self.summary.moved += 1,
        }
        if self.changes.len() < self.max {
            self.changes.push(c);
        } else {
            self.truncated = true;
        }
    }
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty() && !self.truncated
    }
}

/// Word-level changes between two strings. Skipped for very long values.
pub fn word_inline(before: &str, after: &str) -> Vec<Inline> {
    if before.len() + after.len() > 20_000 {
        return vec![];
    }
    let d = similar::TextDiff::from_words(before, after);
    let mut out: Vec<Inline> = vec![];
    for c in d.iter_all_changes() {
        let op = match c.tag() {
            similar::ChangeTag::Delete => "delete",
            similar::ChangeTag::Insert => "insert",
            similar::ChangeTag::Equal => continue,
        };
        match out.last_mut() {
            Some(l) if l.op == op => l.text.push_str(c.value()),
            _ => out.push(Inline {
                op: op.into(),
                text: c.value().to_string(),
            }),
        }
    }
    out
}

/// Run adapter code so that a panic becomes an error (SPEC §8.2).
pub fn guarded<T>(f: impl FnOnce() -> Result<T, AdapterError>) -> Result<T, AdapterError> {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(r) => r,
        Err(p) => {
            let m = p
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| p.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "panic".into());
            Err(AdapterError::Panic(m))
        }
    }
}

/// Read at most `limit` bytes; error when the input is longer.
pub(crate) fn read_all(input: &mut dyn Read, limits: &Limits) -> Result<Vec<u8>, AdapterError> {
    let mut buf = vec![];
    input
        .take(limits.max_input_bytes + 1)
        .read_to_end(&mut buf)
        .map_err(|e| AdapterError::Io(e.to_string()))?;
    if buf.len() as u64 > limits.max_input_bytes {
        return Err(AdapterError::TooLarge(format!(
            "file is larger than {} bytes",
            limits.max_input_bytes
        )));
    }
    Ok(buf)
}

pub(crate) fn ext_of(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

// ---- Registry --------------------------------------------------------------

pub struct Registry {
    adapters: Vec<Box<dyn FormatAdapter>>,
}

impl Registry {
    pub fn builtin() -> Registry {
        Registry::builtin_with("pdftotext")
    }
    /// `pdftotext` is the command used for PDF text (config key `adapters.pdftotext`).
    pub fn builtin_with(pdftotext: &str) -> Registry {
        Registry {
            adapters: vec![
                Box::new(pdf::Pdf {
                    cmd: pdftotext.to_string(),
                }),
                Box::new(image_adapter::Img),
                Box::new(dicom::Dicom),
                Box::new(docx::Docx),
                Box::new(xlsx::Xlsx),
                Box::new(pptx::Pptx),
                Box::new(csv_adapter::Csv),
                Box::new(json_adapter::Json),
                Box::new(ipynb::Ipynb),
                Box::new(text::Text),
                Box::new(binary::Binary),
            ],
        }
    }
    /// Register an adapter. It is tried before the built-in ones.
    pub fn register(&mut self, a: Box<dyn FormatAdapter>) {
        self.adapters.insert(0, a);
    }
    pub fn get(&self, id: &str) -> Option<&dyn FormatAdapter> {
        self.adapters
            .iter()
            .find(|a| a.id() == id)
            .map(|a| a.as_ref())
    }
    pub fn list(&self) -> impl Iterator<Item = &dyn FormatAdapter> {
        self.adapters.iter().map(|a| a.as_ref())
    }
    fn binary(&self) -> &dyn FormatAdapter {
        self.get("binary")
            .expect("the binary adapter is always registered")
    }

    /// Choose the adapter: attribute `format=` first, then detect among adapters whose extension
    /// matches, then content sniffing, then `binary` (SPEC §8.2).
    pub fn select(&self, path: &Path, head: &[u8], forced: Option<&str>) -> &dyn FormatAdapter {
        if let Some(a) = forced.and_then(|id| self.get(id)) {
            return a;
        }
        let ext = ext_of(path);
        let best = |only_ext: bool| {
            self.adapters
                .iter()
                .filter(|a| {
                    a.id() != "binary" && (!only_ext || a.extensions().contains(&ext.as_str()))
                })
                .map(|a| {
                    (
                        guarded(|| Ok(a.detect(path, head).confidence)).unwrap_or(0),
                        a,
                    )
                })
                .filter(|(c, _)| *c > 0)
                .fold(
                    None,
                    |acc: Option<(u8, &Box<dyn FormatAdapter>)>, x| match acc {
                        Some(b) if b.0 >= x.0 => Some(b),
                        _ => Some(x),
                    },
                )
        };
        best(true)
            .or_else(|| best(false))
            .map_or_else(|| self.binary(), |(_, a)| a.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Boom;
    impl FormatAdapter for Boom {
        fn id(&self) -> &'static str {
            "boom"
        }
        fn version(&self) -> u32 {
            1
        }
        fn extensions(&self) -> &'static [&'static str] {
            &["boom"]
        }
        fn detect(&self, _: &Path, _: &[u8]) -> Detection {
            Detection { confidence: 100 }
        }
        fn default_policy(&self) -> Policy {
            Policy::Store
        }
        fn extract(&self, _: &mut dyn Read, _: &Limits) -> Result<Canonical, AdapterError> {
            panic!("boom");
        }
        fn diff(
            &self,
            _: &Canonical,
            _: &Canonical,
            _: &DiffOptions,
        ) -> Result<ChangeSet, AdapterError> {
            Err(AdapterError::Unsupported)
        }
        fn metadata(&self, _: &Canonical) -> BTreeMap<String, serde_json::Value> {
            BTreeMap::new()
        }
    }

    #[test]
    fn panic_becomes_error() {
        let a = Boom;
        let r = guarded(|| a.extract(&mut &b""[..], &Limits::default()));
        assert!(matches!(r, Err(AdapterError::Panic(m)) if m == "boom"));
    }

    #[test]
    fn selection_order() {
        let mut r = Registry::builtin();
        let p = |s: &str| std::path::PathBuf::from(s);
        assert_eq!(r.select(&p("a.csv"), b"a,b\n", None).id(), "csv");
        assert_eq!(r.select(&p("a.json"), b"{}", None).id(), "json");
        assert_eq!(r.select(&p("a.ipynb"), b"{}", None).id(), "ipynb");
        assert_eq!(r.select(&p("a.md"), b"# hi", None).id(), "text");
        assert_eq!(r.select(&p("a.bin"), &[0, 1, 2, 0], None).id(), "binary");
        assert_eq!(r.select(&p("a.txt"), b"x", Some("json")).id(), "json");
        r.register(Box::new(Boom));
        assert_eq!(r.select(&p("x.boom"), b"", None).id(), "boom");
    }

    #[test]
    fn changeset_caps_and_counts() {
        let o = DiffOptions {
            max_changes: 2,
            ..Default::default()
        };
        let mut cs = ChangeSet::new("x", 1, &o);
        for _ in 0..5 {
            cs.push(Change::new(Op::Add, "k", "l"));
        }
        assert_eq!(
            (cs.changes.len(), cs.summary.added, cs.truncated),
            (2, 5, true)
        );
    }
}
