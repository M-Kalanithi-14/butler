//! XLSX: per sheet map of cell ref -> value, formula, type; shared strings resolved (SPEC §8.4).
use super::ooxml::*;
use super::*;
use roxmltree::Node;
use serde_json::{json, Value};

pub struct Xlsx;

fn rich_text(si: Node) -> String {
    si.descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "t")
        // phonetic guides (rPh) are not the cell text
        .filter(|n| {
            !n.ancestors()
                .any(|a| a.is_element() && a.tag_name().name() == "rPh")
        })
        .map(|n| n.text().unwrap_or(""))
        .collect()
}

/// Column letters to a number: A=1, AA=27.
fn col_num(r: &str) -> u32 {
    r.bytes()
        .take_while(u8::is_ascii_alphabetic)
        .fold(0, |a, b| {
            a * 26 + (b.to_ascii_uppercase() - b'A' + 1) as u32
        })
}
fn row_num(r: &str) -> u32 {
    r.trim_start_matches(|c: char| c.is_ascii_alphabetic())
        .parse()
        .unwrap_or(0)
}

impl FormatAdapter for Xlsx {
    fn id(&self) -> &'static str {
        "xlsx"
    }
    fn version(&self) -> u32 {
        1
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["xlsx", "xlsm", "xltx"]
    }
    fn detect(&self, path: &Path, head: &[u8]) -> Detection {
        Detection {
            confidence: if self.extensions().contains(&ext_of(path).as_str())
                && head.starts_with(b"PK\x03\x04")
            {
                95
            } else {
                0
            },
        }
    }
    fn default_policy(&self) -> Policy {
        Policy::Lock
    }
    fn extract(&self, input: &mut dyn Read, limits: &Limits) -> Result<Canonical, AdapterError> {
        let mut pkg = Pkg::open(input, limits)?;
        let main = pkg
            .rels("", limits)
            .ok()
            .and_then(|r| {
                r.into_values()
                    .find(|(_, t)| t.ends_with("/officeDocument"))
                    .map(|(p, _)| p)
            })
            .unwrap_or_else(|| "xl/workbook.xml".into());
        let (dir, _) = main.rsplit_once('/').unwrap_or(("", &main));
        let rels = pkg.rels(&main, limits)?;
        let (sheets, names) = pkg
            .xml(&main, limits, |d| {
                let sheets: Vec<(String, String, String)> = d
                    .descendants()
                    .filter(|n| n.is_element() && n.tag_name().name() == "sheet")
                    .map(|n| {
                        (
                            n.attribute("sheetId").unwrap_or("").to_string(),
                            n.attribute("name").unwrap_or("").to_string(),
                            n.attribute((R_NS, "id")).unwrap_or("").to_string(),
                        )
                    })
                    .collect();
                let names: serde_json::Map<String, Value> = d
                    .descendants()
                    .filter(|n| n.is_element() && n.tag_name().name() == "definedName")
                    .map(|n| {
                        (
                            n.attribute("name").unwrap_or("").to_string(),
                            Value::String(n.text().unwrap_or("").to_string()),
                        )
                    })
                    .collect();
                (sheets, names)
            })?
            .ok_or_else(|| {
                AdapterError::Parse(format!("{main} is missing; is this an Excel workbook?"))
            })?;
        let shared: Vec<String> = pkg
            .xml(&format!("{dir}/sharedStrings.xml"), limits, |d| {
                d.root_element()
                    .children()
                    .filter(|n| n.is_element() && n.tag_name().name() == "si")
                    .map(rich_text)
                    .collect()
            })?
            .unwrap_or_default();
        let mut out_sheets = vec![];
        for (id, name, rid) in sheets {
            let Some((part, _)) = rels.get(&rid) else {
                continue;
            };
            let cells = pkg
                .xml(part, limits, |d| {
                    let mut m = serde_json::Map::new();
                    for c in d
                        .descendants()
                        .filter(|n| n.is_element() && n.tag_name().name() == "c")
                    {
                        let Some(r) = c.attribute("r") else { continue };
                        let t = c.attribute("t").unwrap_or("n");
                        let v = child(c, "v").and_then(|v| v.text());
                        let f = child(c, "f")
                            .and_then(|f| f.text())
                            .filter(|s| !s.is_empty());
                        let value = match t {
                            "s" => v
                                .and_then(|i| i.parse::<usize>().ok())
                                .and_then(|i| shared.get(i))
                                .cloned(),
                            "inlineStr" => child(c, "is").map(rich_text),
                            _ => v.map(String::from),
                        };
                        if value.is_none() && f.is_none() {
                            continue;
                        }
                        let ty = if t == "s" || t == "inlineStr" || t == "str" {
                            "string"
                        } else {
                            t
                        };
                        m.insert(r.to_string(), json!({"v": value, "f": f, "t": ty}));
                    }
                    m
                })?
                .unwrap_or_default();
            out_sheets.push(json!({"id": id, "name": name, "cells": cells}));
        }
        let mut charts = serde_json::Map::new();
        for n in pkg
            .names()
            .into_iter()
            .filter(|n| n.starts_with(&format!("{dir}/charts/chart")))
        {
            charts.insert(n.clone(), Value::String(pkg.hash(&n)?));
        }
        Ok(json!({"sheets": out_sheets, "names": names, "charts": charts}))
    }
    fn diff(
        &self,
        a: &Canonical,
        b: &Canonical,
        opts: &DiffOptions,
    ) -> Result<ChangeSet, AdapterError> {
        let mut cs = ChangeSet::new("xlsx", 1, opts);
        let list = |c: &Canonical| c["sheets"].as_array().cloned().unwrap_or_default();
        let (la, lb) = (list(a), list(b));
        let id = |s: &Value| s["id"].as_str().unwrap_or("").to_string();
        let (ia, ib): (Vec<String>, Vec<String>) =
            (la.iter().map(id).collect(), lb.iter().map(id).collect());
        let name = |s: &Value| s["name"].as_str().unwrap_or("").to_string();
        for s in la.iter().filter(|s| !ib.contains(&id(s))) {
            cs.push(Change::new(Op::Remove, "sheet", name(s)).before(name(s)));
        }
        for s in lb.iter().filter(|s| !ia.contains(&id(s))) {
            cs.push(Change::new(Op::Add, "sheet", name(s)).after(name(s)));
        }
        for (sid, from, to) in moves(&ia, &ib) {
            let s = lb
                .iter()
                .find(|s| id(s) == sid)
                .map(name)
                .unwrap_or_default();
            cs.push(
                Change::new(Op::Move, "sheet", s)
                    .before(format!("position {}", from + 1))
                    .after(format!("position {}", to + 1)),
            );
        }
        let mut hidden = 0usize;
        for sb in &lb {
            let Some(sa) = la.iter().find(|s| id(s) == id(sb)) else {
                continue;
            };
            let sn = name(sb);
            if name(sa) != sn {
                cs.push(
                    Change::new(Op::Modify, "sheet_name", sn.clone())
                        .before(name(sa))
                        .after(sn.clone()),
                );
            }
            let (ca, cb) = (
                sa["cells"].as_object().cloned().unwrap_or_default(),
                sb["cells"].as_object().cloned().unwrap_or_default(),
            );
            let mut refs: Vec<&String> = ca
                .keys()
                .chain(cb.keys().filter(|k| !ca.contains_key(*k)))
                .collect();
            refs.sort_by_key(|r| (row_num(r), col_num(r)));
            let show = |c: &Value| match c["f"].as_str() {
                Some(f) => format!("={f}"),
                None => c["v"].as_str().unwrap_or("").to_string(),
            };
            for r in refs {
                let loc = format!("{sn}!{r}");
                match (ca.get(r), cb.get(r)) {
                    (Some(x), None) => {
                        cs.push(Change::new(Op::Remove, "cell", loc).before(show(x)))
                    }
                    (None, Some(y)) => cs.push(Change::new(Op::Add, "cell", loc).after(show(y))),
                    (Some(x), Some(y)) if x != y => {
                        if x["f"] != y["f"] {
                            let mut c = Change::new(Op::Modify, "formula", loc)
                                .before(show(x))
                                .after(show(y));
                            c.label = Some("formula change".into());
                            cs.push(c);
                        } else if y["f"].is_string() {
                            // same formula, new result: Excel recalculated
                            if opts.show_recalc {
                                let mut c = Change::new(Op::Modify, "value_recalc", loc)
                                    .before(x["v"].as_str().unwrap_or(""))
                                    .after(y["v"].as_str().unwrap_or(""));
                                c.label = Some("recalculated".into());
                                cs.push(c);
                            } else {
                                hidden += 1;
                            }
                        } else {
                            let (s, t) =
                                (x["v"].as_str().unwrap_or(""), y["v"].as_str().unwrap_or(""));
                            let mut c = Change::new(Op::Modify, "cell_value", loc)
                                .before(s)
                                .after(t);
                            if x["t"] == "string" && y["t"] == "string" {
                                c.inline = word_inline(s, t);
                            }
                            cs.push(c);
                        }
                    }
                    _ => {}
                }
            }
        }
        if hidden > 0 {
            cs.notes.push(format!("{hidden} recalculated values hidden; use the show-recalculated option to see them."));
        }
        diff_map("defined_name", "names/", &a["names"], &b["names"], &mut cs);
        diff_parts("chart", "", &a["charts"], &b["charts"], &mut cs);
        Ok(cs)
    }
    fn metadata(&self, c: &Canonical) -> BTreeMap<String, Value> {
        BTreeMap::from([(
            "sheets".to_string(),
            json!(c["sheets"].as_array().map_or(0, Vec::len)),
        )])
    }
}
