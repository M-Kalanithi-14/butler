//! Shared OOXML helpers: safe zip reading, XML parsing, relationships, order diff (SPEC §8.4, §8.2).
use super::*;
use std::io::Cursor;

pub(crate) const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

pub(crate) struct Pkg {
    z: zip::ZipArchive<Cursor<Vec<u8>>>,
    budget: u64,
}

impl Pkg {
    /// Open a package. Rejects zip bombs by declared sizes first, then caps real reads (SPEC §8.2).
    pub fn open(input: &mut dyn Read, limits: &Limits) -> Result<Pkg, AdapterError> {
        let bytes = read_all(input, limits)?;
        let mut z = zip::ZipArchive::new(Cursor::new(bytes))
            .map_err(|e| AdapterError::Parse(format!("not a valid zip package: {e}")))?;
        if z.len() as u64 > limits.max_zip_entries as u64 {
            return Err(AdapterError::TooLarge(format!(
                "zip has {} entries; the limit is {}",
                z.len(),
                limits.max_zip_entries
            )));
        }
        let mut declared = 0u64;
        for i in 0..z.len() {
            declared = declared.saturating_add(
                z.by_index_raw(i)
                    .map_err(|e| AdapterError::Parse(e.to_string()))?
                    .size(),
            );
            if declared > limits.max_uncompressed_bytes {
                return Err(AdapterError::TooLarge(format!(
                    "zip expands to more than {} bytes; refused",
                    limits.max_uncompressed_bytes
                )));
            }
        }
        Ok(Pkg {
            z,
            budget: limits.max_uncompressed_bytes,
        })
    }

    pub fn names(&self) -> Vec<String> {
        self.z
            .file_names()
            .filter_map(|n| n.ok().map(|c| c.into_owned()))
            .collect()
    }

    pub fn read(&mut self, name: &str) -> Result<Option<Vec<u8>>, AdapterError> {
        let Ok(f) = self.z.by_name(name) else {
            return Ok(None);
        };
        let mut buf = vec![];
        f.take(self.budget + 1)
            .read_to_end(&mut buf)
            .map_err(|e| AdapterError::Parse(format!("{name}: {e}")))?;
        if buf.len() as u64 > self.budget {
            return Err(AdapterError::TooLarge(format!(
                "{name} expands past the size limit"
            )));
        }
        self.budget -= buf.len() as u64;
        Ok(Some(buf))
    }

    pub fn hash(&mut self, name: &str) -> Result<String, AdapterError> {
        let b = self.read(name)?.unwrap_or_default();
        Ok(blake3::hash(&b).to_hex()[..16].to_string())
    }

    /// Parse an XML part with `f`. A missing part gives `None`.
    pub fn xml<T>(
        &mut self,
        name: &str,
        limits: &Limits,
        f: impl FnOnce(&roxmltree::Document) -> T,
    ) -> Result<Option<T>, AdapterError> {
        let Some(b) = self.read(name)? else {
            return Ok(None);
        };
        let s = std::str::from_utf8(b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&b))
            .map_err(|_| AdapterError::Parse(format!("{name} is not UTF-8")))?;
        let opts = roxmltree::ParsingOptions {
            allow_dtd: false,
            nodes_limit: 5_000_000,
            ..Default::default()
        };
        let doc = roxmltree::Document::parse_with_options(s, opts)
            .map_err(|e| AdapterError::Parse(format!("{name}: {e}")))?;
        if depth(doc.root_element()) > limits.max_xml_depth {
            return Err(AdapterError::TooLarge(format!(
                "{name} is nested deeper than {}",
                limits.max_xml_depth
            )));
        }
        Ok(Some(f(&doc)))
    }

    /// Relationship id -> resolved target part, for the part `source`.
    pub fn rels(
        &mut self,
        source: &str,
        limits: &Limits,
    ) -> Result<BTreeMap<String, (String, String)>, AdapterError> {
        let (dir, file) = source.rsplit_once('/').unwrap_or(("", source));
        let rels = if dir.is_empty() {
            format!("_rels/{file}.rels")
        } else {
            format!("{dir}/_rels/{file}.rels")
        };
        Ok(self
            .xml(&rels, limits, |d| {
                d.descendants()
                    .filter(|n| n.has_tag_name("Relationship"))
                    .filter(|n| n.attribute("TargetMode") != Some("External"))
                    .filter_map(|n| {
                        Some((
                            n.attribute("Id")?.to_string(),
                            (
                                resolve(dir, n.attribute("Target")?),
                                n.attribute("Type").unwrap_or("").to_string(),
                            ),
                        ))
                    })
                    .collect()
            })?
            .unwrap_or_default())
    }
}

fn depth(n: roxmltree::Node) -> u32 {
    // iterative: a deep file must not overflow the stack
    let (mut max, mut stack) = (0, vec![(n, 1u32)]);
    while let Some((n, d)) = stack.pop() {
        max = max.max(d);
        stack.extend(n.children().filter(|c| c.is_element()).map(|c| (c, d + 1)));
    }
    max
}

/// Resolve a relationship target against the directory of its source part.
pub(crate) fn resolve(dir: &str, target: &str) -> String {
    let mut parts: Vec<&str> = if target.starts_with('/') {
        vec![]
    } else {
        dir.split('/').filter(|s| !s.is_empty()).collect()
    };
    for p in target.trim_start_matches('/').split('/') {
        match p {
            "." | "" => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    parts.join("/")
}

/// Attribute by local name, ignoring its namespace.
pub(crate) fn attr<'a>(n: roxmltree::Node<'a, '_>, name: &str) -> Option<&'a str> {
    n.attributes().find(|a| a.name() == name).map(|a| a.value())
}

pub(crate) fn child<'a, 'i>(
    n: roxmltree::Node<'a, 'i>,
    name: &str,
) -> Option<roxmltree::Node<'a, 'i>> {
    n.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
}

/// Moves between two id sequences: one `(id, from, to)` per id that changed relative position.
/// Added or removed ids are ignored (the caller reports them).
pub(crate) fn moves<T: Clone + Eq + std::hash::Hash + Ord>(
    a: &[T],
    b: &[T],
) -> Vec<(T, usize, usize)> {
    let (ca, cb): (Vec<&T>, Vec<&T>) = (
        a.iter().filter(|x| b.contains(x)).collect(),
        b.iter().filter(|x| a.contains(x)).collect(),
    );
    let mut out = vec![];
    for op in similar::capture_diff_slices(similar::Algorithm::Patience, &ca, &cb) {
        if let similar::DiffOp::Insert {
            new_index, new_len, ..
        } = op
        {
            for x in &cb[new_index..new_index + new_len] {
                let from = a.iter().position(|y| y == *x).unwrap_or(0);
                let to = b.iter().position(|y| y == *x).unwrap_or(0);
                out.push(((*x).clone(), from, to));
            }
        }
    }
    out
}

/// Diff two name -> hash maps of binary parts (images, charts).
pub(crate) fn diff_parts(
    kind: &str,
    prefix: &str,
    a: &serde_json::Value,
    b: &serde_json::Value,
    cs: &mut ChangeSet,
) {
    let (ma, mb) = (
        a.as_object().cloned().unwrap_or_default(),
        b.as_object().cloned().unwrap_or_default(),
    );
    for (k, va) in &ma {
        match mb.get(k) {
            None => cs.push(
                Change::new(Op::Remove, kind, format!("{prefix}{k}"))
                    .before(va.as_str().unwrap_or("")),
            ),
            Some(vb) if vb != va => cs.push(
                Change::new(Op::Modify, kind, format!("{prefix}{k}"))
                    .before(va.as_str().unwrap_or(""))
                    .after(vb.as_str().unwrap_or("")),
            ),
            _ => {}
        }
    }
    for (k, vb) in &mb {
        if !ma.contains_key(k) {
            cs.push(
                Change::new(Op::Add, kind, format!("{prefix}{k}")).after(vb.as_str().unwrap_or("")),
            );
        }
    }
}

/// Diff two `{key: string}` objects.
pub(crate) fn diff_map(
    kind: &str,
    prefix: &str,
    a: &serde_json::Value,
    b: &serde_json::Value,
    cs: &mut ChangeSet,
) {
    diff_parts(kind, prefix, a, b, cs);
    // diff_parts reports changes of equal-key values as hash modifications; add word detail
    for c in cs
        .changes
        .iter_mut()
        .filter(|c| c.kind == kind && c.op == Op::Modify && c.inline.is_empty())
    {
        if let (Some(x), Some(y)) = (c.before.as_deref(), c.after.as_deref()) {
            c.inline = word_inline(x, y);
        }
    }
}
