//! CSV and TSV: header plus rows; row and cell level changes (SPEC §8.4).
use super::*;
use serde_json::{json, Value};
use std::collections::HashMap;

pub struct Csv;

/// Windows-1252 decoding for bytes that are not valid UTF-8 (SPEC §8.4).
fn win1252(b: &[u8]) -> String {
    const HI: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž',
        '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}',
        'ž', 'Ÿ',
    ];
    b.iter()
        .map(|&c| {
            if (0x80..0xA0).contains(&c) {
                HI[(c - 0x80) as usize]
            } else {
                c as char
            }
        })
        .collect()
}

fn delimiter(path_ext: &str, text: &str) -> u8 {
    if path_ext == "tsv" {
        return b'\t';
    }
    let first = text.lines().next().unwrap_or("");
    b",;	|"
        .iter()
        .copied()
        .max_by_key(|d| first.bytes().filter(|b| b == d).count())
        .filter(|d| first.as_bytes().contains(d))
        .unwrap_or(b',')
}

impl FormatAdapter for Csv {
    fn id(&self) -> &'static str {
        "csv"
    }
    fn version(&self) -> u32 {
        1
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["csv", "tsv"]
    }
    fn detect(&self, path: &Path, _: &[u8]) -> Detection {
        Detection {
            confidence: if self.extensions().contains(&ext_of(path).as_str()) {
                90
            } else {
                0
            },
        }
    }
    fn default_policy(&self) -> Policy {
        Policy::Merge
    }
    fn extract(&self, input: &mut dyn Read, limits: &Limits) -> Result<Canonical, AdapterError> {
        let bytes = read_all(input, limits)?;
        let b = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
        let mut warnings = vec![];
        let text = match std::str::from_utf8(b) {
            Ok(s) => s.to_string(),
            Err(_) => {
                warnings.push("File is not UTF-8; read as Windows-1252.".to_string());
                win1252(b)
            }
        };
        let delim = delimiter("", &text);
        let mut rd = csv::ReaderBuilder::new()
            .has_headers(false)
            .flexible(true)
            .delimiter(delim)
            .from_reader(text.as_bytes());
        let mut rows: Vec<Vec<String>> = vec![];
        for r in rd.records() {
            rows.push(
                r.map_err(|e| AdapterError::Parse(e.to_string()))?
                    .iter()
                    .map(String::from)
                    .collect(),
            );
        }
        let header = if rows.is_empty() {
            vec![]
        } else {
            rows.remove(0)
        };
        Ok(
            json!({"delimiter": (delim as char).to_string(), "header": header, "rows": rows, "warnings": warnings}),
        )
    }
    fn diff(
        &self,
        a: &Canonical,
        b: &Canonical,
        opts: &DiffOptions,
    ) -> Result<ChangeSet, AdapterError> {
        let mut cs = ChangeSet::new("csv", 1, opts);
        let hdr = |c: &Canonical| -> Vec<String> {
            c["header"]
                .as_array()
                .map(|v| {
                    v.iter()
                        .map(|x| x.as_str().unwrap_or("").to_string())
                        .collect()
                })
                .unwrap_or_default()
        };
        let rows = |c: &Canonical| -> Vec<Vec<String>> {
            c["rows"]
                .as_array()
                .map(|v| {
                    v.iter()
                        .map(|r| {
                            r.as_array()
                                .map(|r| {
                                    r.iter()
                                        .map(|x| x.as_str().unwrap_or("").to_string())
                                        .collect()
                                })
                                .unwrap_or_default()
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        let (ha, hb, ra, rb) = (hdr(a), hdr(b), rows(a), rows(b));
        for w in b["warnings"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            cs.notes.push(w.to_string());
        }
        for c in &ha {
            if !hb.contains(c) {
                cs.push(Change::new(Op::Remove, "column", format!("col={c}")).before(c.clone()));
            }
        }
        for c in &hb {
            if !ha.contains(c) {
                cs.push(Change::new(Op::Add, "column", format!("col={c}")).after(c.clone()));
            }
        }
        let common: Vec<&String> = hb.iter().filter(|c| ha.contains(c)).collect();
        let cell = |h: &[String], r: &[String], c: &str| {
            h.iter()
                .position(|x| x == c)
                .and_then(|i| r.get(i))
                .cloned()
                .unwrap_or_default()
        };
        // Row identity: key columns when all exist and are unique in both files; else row number.
        let keyed =
            !opts.key.is_empty() && opts.key.iter().all(|k| ha.contains(k) && hb.contains(k));
        let key_of = |h: &[String], r: &[String]| {
            opts.key
                .iter()
                .map(|k| format!("{k}:{}", cell(h, r, k)))
                .collect::<Vec<_>>()
                .join("|")
        };
        let ka: Vec<String> = ra.iter().map(|r| key_of(&ha, r)).collect();
        let kb: Vec<String> = rb.iter().map(|r| key_of(&hb, r)).collect();
        let unique =
            |k: &[String]| k.iter().collect::<std::collections::HashSet<_>>().len() == k.len();
        let by_key = keyed && unique(&ka) && unique(&kb);
        if !opts.key.is_empty() && !by_key {
            cs.notes.push(
                "Key columns are missing or not unique; rows were compared by row number.".into(),
            );
        }
        let row_json = |h: &[String], r: &[String]| {
            json!(h
                .iter()
                .enumerate()
                .map(|(i, c)| (c.clone(), r.get(i).cloned().unwrap_or_default()))
                .collect::<std::collections::BTreeMap<_, _>>())
            .to_string()
        };
        let compare = |loc: &str, x: &[String], y: &[String], cs: &mut ChangeSet| {
            for c in &common {
                let (va, vb) = (cell(&ha, x, c), cell(&hb, y, c));
                if va != vb {
                    let mut ch = Change::new(Op::Modify, "cell", format!("{loc},col={c}"))
                        .before(va.clone())
                        .after(vb.clone());
                    ch.inline = word_inline(&va, &vb);
                    cs.push(ch);
                }
            }
        };
        if by_key {
            let ib: HashMap<&String, usize> = kb.iter().enumerate().map(|(i, k)| (k, i)).collect();
            let ia: HashMap<&String, usize> = ka.iter().enumerate().map(|(i, k)| (k, i)).collect();
            for (i, k) in ka.iter().enumerate() {
                match ib.get(k) {
                    Some(&j) => compare(&format!("row={k}"), &ra[i], &rb[j], &mut cs),
                    None => cs.push(
                        Change::new(Op::Remove, "row", format!("row={k}"))
                            .before(row_json(&ha, &ra[i])),
                    ),
                }
            }
            for (j, k) in kb.iter().enumerate() {
                if !ia.contains_key(k) {
                    cs.push(
                        Change::new(Op::Add, "row", format!("row={k}"))
                            .after(row_json(&hb, &rb[j])),
                    );
                }
            }
        } else {
            for i in 0..ra.len().max(rb.len()) {
                let loc = format!("row={}", i + 1);
                match (ra.get(i), rb.get(i)) {
                    (Some(x), Some(y)) => compare(&loc, x, y, &mut cs),
                    (Some(x), None) => {
                        cs.push(Change::new(Op::Remove, "row", loc).before(row_json(&ha, x)))
                    }
                    (None, Some(y)) => {
                        cs.push(Change::new(Op::Add, "row", loc).after(row_json(&hb, y)))
                    }
                    (None, None) => {}
                }
            }
        }
        Ok(cs)
    }
    fn merge(&self, base: &[u8], ours: &[u8], theirs: &[u8]) -> Result<MergeOutcome, AdapterError> {
        // keyed row-level merge is not built yet: rows merge as lines
        merge3::text_outcome(base, ours, theirs)
    }
    fn metadata(&self, c: &Canonical) -> BTreeMap<String, serde_json::Value> {
        BTreeMap::from([
            (
                "rows".to_string(),
                json!(c["rows"].as_array().map_or(0, Vec::len)),
            ),
            (
                "columns".to_string(),
                json!(c["header"].as_array().map_or(0, Vec::len)),
            ),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ex(s: &str) -> Canonical {
        Csv.extract(&mut s.as_bytes(), &Limits::default()).unwrap()
    }
    fn keyed() -> DiffOptions {
        DiffOptions {
            key: vec!["id".into()],
            ..Default::default()
        }
    }

    #[test]
    fn reorder_is_no_change_and_one_edit_is_one_modify() {
        let base = ex("id,name,load\n1,a,10\n2,b,20\n3,c,30\n");
        assert!(Csv
            .diff(
                &base,
                &ex("id,name,load\n3,c,30\n1,a,10\n2,b,20\n"),
                &keyed()
            )
            .unwrap()
            .is_empty());
        let cs = Csv
            .diff(
                &base,
                &ex("id,name,load\n3,c,30\n1,a,10\n2,b,25\n"),
                &keyed(),
            )
            .unwrap();
        assert_eq!(cs.changes.len(), 1);
        assert_eq!(cs.changes[0].locator, "row=id:2,col=load");
        assert_eq!(
            (cs.changes[0].op, cs.changes[0].kind.as_str()),
            (Op::Modify, "cell")
        );
    }

    #[test]
    fn positional_rows_columns_and_snapshot() {
        let cs = Csv
            .diff(
                &ex("a,b\n1,2\n3,4\n"),
                &ex("a,c\n1,9\n3,4\n5,6\n"),
                &DiffOptions::default(),
            )
            .unwrap();
        insta::assert_json_snapshot!(cs);
    }

    #[test]
    fn semicolon_tsv_bom_and_cp1252() {
        assert_eq!(ex("a;b\n1;2\n")["header"], json!(["a", "b"]));
        assert_eq!(ex("\u{feff}a,b\n")["header"], json!(["a", "b"]));
        let c = Csv
            .extract(&mut &b"name\ncaf\xe9\n"[..], &Limits::default())
            .unwrap();
        assert_eq!(c["rows"][0][0], "café");
        assert!(!c["warnings"].as_array().unwrap().is_empty());
    }

    #[test]
    fn duplicate_keys_fall_back_with_note() {
        let cs = Csv
            .diff(&ex("id,v\n1,a\n1,b\n"), &ex("id,v\n1,a\n1,c\n"), &keyed())
            .unwrap();
        assert_eq!(cs.changes[0].locator, "row=2,col=v");
        assert_eq!(cs.notes.len(), 1);
    }
}
