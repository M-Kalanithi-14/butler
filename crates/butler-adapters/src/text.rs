//! Plain text: line diff with word-level detail (SPEC §8.4).
use super::*;
use serde_json::json;

pub struct Text;

const EXT: &[&str] = &[
    "txt", "md", "py", "m", "tex", "bib", "r", "c", "h", "cpp", "hpp", "rs", "js", "ts", "json5",
    "yaml", "yml", "toml", "ini", "sql", "cfg", "log", "sh", "bat", "ps1", "html", "css", "xml",
    "svg", "rst",
];

/// Decode UTF-8 (with or without BOM) or UTF-16 with BOM. None when the bytes are not text.
pub(crate) fn decode(bytes: &[u8]) -> Option<(String, &'static str)> {
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let u: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        return String::from_utf16(&u).ok().map(|s| (s, "utf-16le"));
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let u: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_be_bytes(*c))
            .collect();
        return String::from_utf16(&u).ok().map(|s| (s, "utf-16be"));
    }
    let b = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    if b.contains(&0) {
        return None;
    }
    std::str::from_utf8(b)
        .ok()
        .map(|s| (s.to_string(), "utf-8"))
}

impl FormatAdapter for Text {
    fn id(&self) -> &'static str {
        "text"
    }
    fn version(&self) -> u32 {
        1
    }
    fn extensions(&self) -> &'static [&'static str] {
        EXT
    }
    fn detect(&self, path: &Path, head: &[u8]) -> Detection {
        let ok = decode(head).is_some()
            || std::str::from_utf8(&head[..head.len().saturating_sub(3)])
                .is_ok_and(|_| !head.contains(&0));
        let c = match (EXT.contains(&ext_of(path).as_str()), ok) {
            (true, true) => 90,
            (true, false) => 0,
            (false, true) => 40,
            (false, false) => 0,
        };
        Detection { confidence: c }
    }
    fn default_policy(&self) -> Policy {
        Policy::Merge
    }
    fn extract(&self, input: &mut dyn Read, limits: &Limits) -> Result<Canonical, AdapterError> {
        let bytes = read_all(input, limits)?;
        let (s, enc) =
            decode(&bytes).ok_or_else(|| AdapterError::Parse("not UTF-8 or UTF-16 text".into()))?;
        let crlf = s.contains("\r\n");
        let final_newline = s.ends_with('\n');
        let mut lines: Vec<&str> = s
            .split('\n')
            .map(|l| l.strip_suffix('\r').unwrap_or(l))
            .collect();
        if final_newline {
            lines.pop();
        }
        Ok(
            json!({"lines": lines, "encoding": enc, "eol": if crlf {"crlf"} else {"lf"}, "final_newline": final_newline}),
        )
    }
    fn diff(
        &self,
        a: &Canonical,
        b: &Canonical,
        opts: &DiffOptions,
    ) -> Result<ChangeSet, AdapterError> {
        let lines = |c: &Canonical| -> Vec<String> {
            c["lines"]
                .as_array()
                .map(|v| {
                    v.iter()
                        .filter_map(|x| x.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default()
        };
        let (la, lb) = (lines(a), lines(b));
        let mut cs = ChangeSet::new("text", 1, opts);
        diff_lines(&la, &lb, "line", "lines", &mut cs);
        if cs.is_empty() && (a["eol"] != b["eol"] || a["final_newline"] != b["final_newline"]) {
            cs.notes
                .push("Only line endings or the final newline differ.".into());
        }
        Ok(cs)
    }
    fn merge(&self, base: &[u8], ours: &[u8], theirs: &[u8]) -> Result<MergeOutcome, AdapterError> {
        merge3::text_outcome(base, ours, theirs)
    }
    fn metadata(&self, c: &Canonical) -> BTreeMap<String, serde_json::Value> {
        BTreeMap::from([
            (
                "lines".to_string(),
                json!(c["lines"].as_array().map_or(0, Vec::len)),
            ),
            ("encoding".to_string(), c["encoding"].clone()),
        ])
    }
}

/// Line diff with word detail. `name` prefixes locators (`line=3` or `page=2,line=3`).
pub(crate) fn diff_lines(la: &[String], lb: &[String], name: &str, kind: &str, cs: &mut ChangeSet) {
    for op in similar::capture_diff_slices(similar::Algorithm::Patience, la, lb) {
        match op {
            similar::DiffOp::Equal { .. } => {}
            similar::DiffOp::Delete {
                old_index, old_len, ..
            } => cs.push(
                Change::new(Op::Remove, kind, range(name, old_index, old_len))
                    .before(la[old_index..old_index + old_len].join("\n")),
            ),
            similar::DiffOp::Insert {
                new_index, new_len, ..
            } => cs.push(
                Change::new(Op::Add, kind, range(name, new_index, new_len))
                    .after(lb[new_index..new_index + new_len].join("\n")),
            ),
            similar::DiffOp::Replace {
                old_index,
                old_len,
                new_index,
                new_len,
            } => {
                let (x, y) = (
                    la[old_index..old_index + old_len].join("\n"),
                    lb[new_index..new_index + new_len].join("\n"),
                );
                let mut c = Change::new(Op::Modify, kind, range(name, new_index, new_len))
                    .before(x.clone())
                    .after(y.clone());
                c.inline = word_inline(&x, &y);
                cs.push(c);
            }
        }
    }
}

/// `line=5` or `line=5-8` (1-based). Added and modified lines use the new file; removed lines the old file.
pub(crate) fn range(name: &str, start: usize, len: usize) -> String {
    if len <= 1 {
        format!("{name}={}", start + 1)
    } else {
        format!("{name}={}-{}", start + 1, start + len)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ex(s: &str) -> Canonical {
        Text.extract(&mut s.as_bytes(), &Limits::default()).unwrap()
    }

    #[test]
    fn word_level_change() {
        let cs = Text
            .diff(
                &ex("a\nthe PV array is 180 MW\nz\n"),
                &ex("a\nthe PV array is 185 MW\nz\n"),
                &DiffOptions::default(),
            )
            .unwrap();
        insta::assert_json_snapshot!(cs);
    }

    #[test]
    fn crlf_only_is_no_change() {
        let cs = Text
            .diff(&ex("a\nb\n"), &ex("a\r\nb\r\n"), &DiffOptions::default())
            .unwrap();
        assert!(cs.is_empty() && cs.notes.len() == 1);
    }

    #[test]
    fn utf16_and_bom() {
        let mut v = vec![0xFF, 0xFE];
        v.extend("hé\n".encode_utf16().flat_map(|u| u.to_le_bytes()));
        assert_eq!(decode(&v).unwrap().0, "hé\n");
        assert_eq!(decode(b"\xEF\xBB\xBFhi").unwrap().0, "hi");
        assert!(decode(&[0, 1, 2]).is_none());
    }

    #[test]
    fn corrupt_is_an_error() {
        assert!(Text
            .extract(&mut &[0xFFu8, 0xFD, 0x00][..], &Limits::default())
            .is_err());
    }
}
