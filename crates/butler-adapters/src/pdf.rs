//! PDF: per-page text through an external `pdftotext -layout` (SPEC §8.4).
//! shortcut: no pure-Rust fallback extractor; without pdftotext the file is shown as binary. Add one if users lack poppler.
use super::*;
use serde_json::{json, Value};
use std::process::{Command, Stdio};

pub struct Pdf {
    pub cmd: String,
}

fn temp_name(bytes: &[u8]) -> std::path::PathBuf {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "butler-{}-{n}-{}.pdf",
        std::process::id(),
        &blake3::hash(bytes).to_hex()[..12]
    ))
}

impl FormatAdapter for Pdf {
    fn id(&self) -> &'static str {
        "pdf"
    }
    fn version(&self) -> u32 {
        1
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["pdf"]
    }
    fn detect(&self, path: &Path, head: &[u8]) -> Detection {
        let c = match (ext_of(path) == "pdf", head.starts_with(b"%PDF-")) {
            (true, true) => 95,
            (false, true) => 60,
            _ => 0,
        };
        Detection { confidence: c }
    }
    fn default_policy(&self) -> Policy {
        Policy::Store
    }
    fn extract(&self, input: &mut dyn Read, limits: &Limits) -> Result<Canonical, AdapterError> {
        let bytes = read_all(input, limits)?;
        let file = temp_name(&bytes);
        std::fs::write(&file, &bytes).map_err(|e| AdapterError::Io(e.to_string()))?;
        let out = run_with_timeout(&self.cmd, &file, limits.timeout);
        let _ = std::fs::remove_file(&file);
        let text = out?;
        let mut pages: Vec<&str> = text.split('\x0c').collect();
        if pages.last().is_some_and(|p| p.trim().is_empty()) {
            pages.pop();
        }
        let pages: Vec<Vec<&str>> = pages
            .iter()
            .map(|p| p.lines().map(str::trim_end).collect())
            .collect();
        Ok(json!({"page_count": pages.len(), "pages": pages}))
    }
    fn diff(
        &self,
        a: &Canonical,
        b: &Canonical,
        opts: &DiffOptions,
    ) -> Result<ChangeSet, AdapterError> {
        let mut cs = ChangeSet::new("pdf", 1, opts);
        let pages = |c: &Canonical| -> Vec<Vec<String>> {
            c["pages"]
                .as_array()
                .map(|p| {
                    p.iter()
                        .map(|l| {
                            l.as_array()
                                .map(|l| {
                                    l.iter()
                                        .filter_map(Value::as_str)
                                        .map(String::from)
                                        .collect()
                                })
                                .unwrap_or_default()
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        let (pa, pb) = (pages(a), pages(b));
        if pa.len() != pb.len() {
            cs.push(
                Change::new(Op::Modify, "page_count", "document")
                    .before(pa.len().to_string())
                    .after(pb.len().to_string()),
            );
        }
        let empty = Vec::new();
        for i in 0..pa.len().max(pb.len()) {
            let (x, y) = (pa.get(i).unwrap_or(&empty), pb.get(i).unwrap_or(&empty));
            if x != y {
                text::diff_lines(x, y, &format!("page={},line", i + 1), "page_text", &mut cs);
            }
        }
        if pa
            .iter()
            .chain(pb.iter())
            .all(|p| p.iter().all(|l| l.trim().is_empty()))
        {
            cs.notes
                .push("No text could be extracted; scanned pages are not compared.".into());
        }
        Ok(cs)
    }
    fn metadata(&self, c: &Canonical) -> BTreeMap<String, Value> {
        BTreeMap::from([("pages".to_string(), c["page_count"].clone())])
    }
}

/// Run `cmd -layout file -` and wait at most `timeout` (this limit is enforced: it is a separate process).
fn run_with_timeout(cmd: &str, file: &Path, timeout: Duration) -> Result<String, AdapterError> {
    let mut child = Command::new(cmd)
        .arg("-layout")
        .arg(file)
        .arg("-")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| {
            AdapterError::Parse(format!(
                "cannot run '{cmd}': {e}; install poppler-utils or set adapters.pdftotext"
            ))
        })?;
    let mut stdout = child.stdout.take().expect("piped");
    let reader = std::thread::spawn(move || {
        let mut s = vec![];
        let _ = stdout.read_to_end(&mut s);
        s
    });
    let start = std::time::Instant::now();
    loop {
        match child
            .try_wait()
            .map_err(|e| AdapterError::Io(e.to_string()))?
        {
            Some(st) if st.success() => break,
            Some(st) => {
                return Err(AdapterError::Parse(format!(
                    "pdftotext failed ({st}); the file may be damaged or encrypted"
                )))
            }
            None if start.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(AdapterError::TooLarge(format!(
                    "pdftotext ran longer than {} s",
                    timeout.as_secs()
                )));
            }
            None => std::thread::sleep(Duration::from_millis(10)),
        }
    }
    let bytes = reader
        .join()
        .map_err(|_| AdapterError::Io("reader thread failed".into()))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small valid PDF with one text line per page.
    pub fn pdf(pages: &[&str]) -> Vec<u8> {
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offs = vec![];
        let n = pages.len();
        let mut obj = |out: &mut Vec<u8>, body: String| {
            offs.push(out.len());
            out.extend(format!("{} 0 obj\n{body}\nendobj\n", offs.len()).bytes());
        };
        obj(&mut out, "<< /Type /Catalog /Pages 2 0 R >>".into());
        let kids: String = (0..n).map(|i| format!("{} 0 R ", 4 + i * 2)).collect();
        obj(
            &mut out,
            format!("<< /Type /Pages /Kids [{kids}] /Count {n} >>"),
        );
        obj(
            &mut out,
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
        );
        for (i, t) in pages.iter().enumerate() {
            obj(&mut out, format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 200] /Contents {} 0 R /Resources << /Font << /F1 3 0 R >> >> >>", 5 + i * 2));
            let stream = format!("BT /F1 12 Tf 20 100 Td ({t}) Tj ET");
            obj(
                &mut out,
                format!(
                    "<< /Length {} >>\nstream\n{stream}\nendstream",
                    stream.len()
                ),
            );
        }
        let x = out.len();
        out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", offs.len() + 1).bytes());
        for o in &offs {
            out.extend(format!("{o:010} 00000 n \n").bytes());
        }
        out.extend(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{x}\n%%EOF\n",
                offs.len() + 1
            )
            .bytes(),
        );
        out
    }

    #[test]
    fn changed_sentence_on_page_4() {
        let a = Pdf {
            cmd: "pdftotext".into(),
        };
        let base = pdf(&["one", "two", "three", "the load is 180 kW", "five"]);
        let edit = pdf(&["one", "two", "three", "the load is 185 kW", "five"]);
        let x = match a.extract(&mut &base[..], &Limits::default()) {
            Ok(x) => x,
            Err(AdapterError::Parse(m)) if m.contains("cannot run") => {
                eprintln!("SKIPPED: pdftotext not installed ({m})");
                return;
            }
            Err(e) => panic!("{e}"),
        };
        let y = a.extract(&mut &edit[..], &Limits::default()).unwrap();
        let cs = a.diff(&x, &y, &DiffOptions::default()).unwrap();
        assert_eq!(cs.changes.len(), 1, "{cs:?}");
        assert!(
            cs.changes[0].locator.starts_with("page=4,"),
            "{}",
            cs.changes[0].locator
        );
    }
}
