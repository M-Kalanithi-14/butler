//! DOCX: ordered blocks, tables, images, comments, footnotes, core properties (SPEC §8.4).
//! shortcut: run formatting (bold/italic) is not read; add when a user asks to see it.
#![allow(clippy::needless_range_loop)] // indices become locators
use super::ooxml::*;
use super::*;
use roxmltree::Node;
use serde_json::{json, Value};

pub struct Docx;

fn text_of(n: Node, out: &mut String) {
    for c in n.children().filter(|c| c.is_element()) {
        match c.tag_name().name() {
            "t" => out.push_str(c.text().unwrap_or("")),
            "tab" => out.push('\t'),
            "br" | "cr" => out.push('\n'),
            // deleted text, field codes and text boxes are not part of the visible paragraph
            "del" | "moveFrom" | "delText" | "instrText" | "txbxContent" | "pPr" | "rPr" => {}
            _ => text_of(c, out),
        }
    }
}

fn para_text(p: Node) -> String {
    let mut s = String::new();
    text_of(p, &mut s);
    s
}

fn heading_level(p: Node, styles: &BTreeMap<String, String>) -> Option<u32> {
    let ppr = child(p, "pPr")?;
    if let Some(id) = child(ppr, "pStyle").and_then(|s| attr(s, "val")) {
        let name = styles
            .get(id)
            .map_or(id, String::as_str)
            .to_lowercase()
            .replace(' ', "");
        if let Some(d) = name.strip_prefix("heading") {
            if let Ok(n) = d.parse() {
                return Some(n);
            }
        }
        if name == "title" {
            return Some(0);
        }
    }
    child(ppr, "outlineLvl")
        .and_then(|o| attr(o, "val"))
        .and_then(|v| v.parse::<u32>().ok())
        .map(|n| n + 1)
}

fn blocks(n: Node, styles: &BTreeMap<String, String>, out: &mut Vec<Value>) {
    for c in n.children().filter(|c| c.is_element()) {
        match c.tag_name().name() {
            "p" => {
                out.push(json!({"t": "p", "text": para_text(c), "level": heading_level(c, styles)}))
            }
            "tbl" => {
                let rows: Vec<Vec<String>> = c
                    .children()
                    .filter(|r| r.is_element() && r.tag_name().name() == "tr")
                    .map(|r| {
                        r.children()
                            .filter(|x| x.is_element() && x.tag_name().name() == "tc")
                            .map(|tc| {
                                tc.children()
                                    .filter(|p| p.is_element() && p.tag_name().name() == "p")
                                    .map(para_text)
                                    .collect::<Vec<_>>()
                                    .join("\n")
                            })
                            .collect()
                    })
                    .collect();
                out.push(json!({"t": "table", "rows": rows}));
            }
            "sdt" => {
                if let Some(content) = child(c, "sdtContent") {
                    blocks(content, styles, out);
                }
            }
            _ => {}
        }
    }
}

fn notes(pkg: &mut Pkg, part: &str, item: &str, limits: &Limits) -> Result<Value, AdapterError> {
    let m = pkg
        .xml(part, limits, |d| {
            d.descendants()
                .filter(|n| n.is_element() && n.tag_name().name() == item)
                // separator and continuation footnotes have a type attribute
                .filter(|n| attr(*n, "type").is_none())
                .filter_map(|n| {
                    let id = attr(n, "id")?.to_string();
                    let t = n
                        .descendants()
                        .filter(|p| p.is_element() && p.tag_name().name() == "p")
                        .map(para_text)
                        .collect::<Vec<_>>()
                        .join("\n");
                    let who = attr(n, "author").unwrap_or("");
                    Some((
                        id,
                        Value::String(if who.is_empty() {
                            t
                        } else {
                            format!("{who}: {t}")
                        }),
                    ))
                })
                .collect::<serde_json::Map<_, _>>()
        })?
        .unwrap_or_default();
    Ok(Value::Object(m))
}

impl FormatAdapter for Docx {
    fn id(&self) -> &'static str {
        "docx"
    }
    fn version(&self) -> u32 {
        1
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["docx", "docm", "dotx"]
    }
    fn detect(&self, path: &Path, head: &[u8]) -> Detection {
        let c = match (
            self.extensions().contains(&ext_of(path).as_str()),
            head.starts_with(b"PK\x03\x04"),
        ) {
            (true, true) => 95,
            (true, false) => 0,
            _ => 0,
        };
        Detection { confidence: c }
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
            .unwrap_or_else(|| "word/document.xml".into());
        let (dir, _) = main.rsplit_once('/').unwrap_or(("", &main));
        let styles: BTreeMap<String, String> = pkg
            .xml(&format!("{dir}/styles.xml"), limits, |d| {
                d.descendants()
                    .filter(|n| n.is_element() && n.tag_name().name() == "style")
                    .filter_map(|s| {
                        Some((
                            attr(s, "styleId")?.to_string(),
                            attr(child(s, "name")?, "val")?.to_string(),
                        ))
                    })
                    .collect()
            })?
            .unwrap_or_default();
        let (blocks, tracked) = pkg
            .xml(&main, limits, |d| {
                let mut out = vec![];
                if let Some(body) = d
                    .descendants()
                    .find(|n| n.is_element() && n.tag_name().name() == "body")
                {
                    blocks(body, &styles, &mut out);
                }
                let tracked = d.descendants().any(|n| {
                    n.is_element()
                        && matches!(n.tag_name().name(), "ins" | "del" | "moveFrom" | "moveTo")
                });
                (out, tracked)
            })?
            .ok_or_else(|| {
                AdapterError::Parse(format!("{main} is missing; is this a Word document?"))
            })?;
        let comments = notes(&mut pkg, &format!("{dir}/comments.xml"), "comment", limits)?;
        let footnotes = notes(
            &mut pkg,
            &format!("{dir}/footnotes.xml"),
            "footnote",
            limits,
        )?;
        // Volatile properties (modified, lastModifiedBy, revision) are left out: a plain re-save changes nothing.
        let props: serde_json::Map<String, Value> = pkg
            .xml("docProps/core.xml", limits, |d| {
                d.root_element()
                    .children()
                    .filter(|n| {
                        n.is_element()
                            && matches!(
                                n.tag_name().name(),
                                "title"
                                    | "creator"
                                    | "subject"
                                    | "keywords"
                                    | "description"
                                    | "category"
                            )
                    })
                    .map(|n| {
                        (
                            n.tag_name().name().to_string(),
                            Value::String(n.text().unwrap_or("").to_string()),
                        )
                    })
                    .collect()
            })?
            .unwrap_or_default();
        let mut images = serde_json::Map::new();
        for n in pkg
            .names()
            .into_iter()
            .filter(|n| n.starts_with(&format!("{dir}/media/")))
        {
            images.insert(n.clone(), Value::String(pkg.hash(&n)?));
        }
        Ok(
            json!({"blocks": blocks, "images": images, "comments": comments, "footnotes": footnotes, "props": props, "tracked": tracked}),
        )
    }
    fn diff(
        &self,
        a: &Canonical,
        b: &Canonical,
        opts: &DiffOptions,
    ) -> Result<ChangeSet, AdapterError> {
        let mut cs = ChangeSet::new("docx", 1, opts);
        let blk = |c: &Canonical| c["blocks"].as_array().cloned().unwrap_or_default();
        let (ba, bb) = (blk(a), blk(b));
        let sig = |x: &Value| {
            if x["t"] == "table" {
                format!("t:{}", x["rows"])
            } else {
                format!("p{}:{}", x["level"], x["text"].as_str().unwrap_or(""))
            }
        };
        let (sa, sb): (Vec<String>, Vec<String>) =
            (ba.iter().map(sig).collect(), bb.iter().map(sig).collect());
        let describe = |x: &Value| -> String {
            if x["t"] == "table" {
                format!("table, {} rows", x["rows"].as_array().map_or(0, Vec::len))
            } else {
                x["text"].as_str().unwrap_or("").to_string()
            }
        };
        let kind_of = |x: &Value| {
            if x["t"] == "table" {
                "table"
            } else if x["level"].is_null() {
                "paragraph"
            } else {
                "heading"
            }
        };
        let label = |x: &Value| {
            x["level"].as_u64().map(|l| {
                if l == 0 {
                    "Title".to_string()
                } else {
                    format!("Heading {l}")
                }
            })
        };
        for op in similar::capture_diff_slices(similar::Algorithm::Patience, &sa, &sb) {
            match op {
                similar::DiffOp::Equal { .. } => {}
                similar::DiffOp::Delete {
                    old_index, old_len, ..
                } => {
                    for i in old_index..old_index + old_len {
                        let mut c =
                            Change::new(Op::Remove, kind_of(&ba[i]), format!("block={}", i + 1))
                                .before(describe(&ba[i]));
                        c.label = label(&ba[i]);
                        cs.push(c);
                    }
                }
                similar::DiffOp::Insert {
                    new_index, new_len, ..
                } => {
                    for j in new_index..new_index + new_len {
                        let mut c =
                            Change::new(Op::Add, kind_of(&bb[j]), format!("block={}", j + 1))
                                .after(describe(&bb[j]));
                        c.label = label(&bb[j]);
                        cs.push(c);
                    }
                }
                similar::DiffOp::Replace {
                    old_index,
                    old_len,
                    new_index,
                    new_len,
                } => {
                    let n = old_len.min(new_len);
                    for k in 0..n {
                        let (x, y, loc) = (
                            &ba[old_index + k],
                            &bb[new_index + k],
                            format!("block={}", new_index + k + 1),
                        );
                        match (x["t"] == "table", y["t"] == "table") {
                            (true, true) => diff_tables(&loc, x, y, &mut cs),
                            (false, false) => {
                                if x["text"] != y["text"] {
                                    let (s, t) = (
                                        x["text"].as_str().unwrap_or(""),
                                        y["text"].as_str().unwrap_or(""),
                                    );
                                    let mut c = Change::new(Op::Modify, kind_of(y), loc.clone())
                                        .before(s)
                                        .after(t);
                                    c.inline = word_inline(s, t);
                                    c.label = label(y);
                                    cs.push(c);
                                }
                                if x["level"] != y["level"] {
                                    let lv = |v: &Value| {
                                        v.as_u64().map_or("body text".to_string(), |l| {
                                            format!("level {l}")
                                        })
                                    };
                                    cs.push(
                                        Change::new(Op::Modify, "heading_level", loc)
                                            .before(lv(&x["level"]))
                                            .after(lv(&y["level"])),
                                    );
                                }
                            }
                            _ => {
                                cs.push(
                                    Change::new(
                                        Op::Remove,
                                        kind_of(x),
                                        format!("block={}", old_index + k + 1),
                                    )
                                    .before(describe(x)),
                                );
                                cs.push(Change::new(Op::Add, kind_of(y), loc).after(describe(y)));
                            }
                        }
                    }
                    for i in old_index + n..old_index + old_len {
                        cs.push(
                            Change::new(Op::Remove, kind_of(&ba[i]), format!("block={}", i + 1))
                                .before(describe(&ba[i])),
                        );
                    }
                    for j in new_index + n..new_index + new_len {
                        cs.push(
                            Change::new(Op::Add, kind_of(&bb[j]), format!("block={}", j + 1))
                                .after(describe(&bb[j])),
                        );
                    }
                }
            }
        }
        diff_parts("image", "", &a["images"], &b["images"], &mut cs);
        diff_map(
            "comment",
            "comments/",
            &a["comments"],
            &b["comments"],
            &mut cs,
        );
        diff_map(
            "footnote",
            "footnotes/",
            &a["footnotes"],
            &b["footnotes"],
            &mut cs,
        );
        diff_map("property", "props/", &a["props"], &b["props"], &mut cs);
        if a["tracked"] != b["tracked"] {
            cs.push(
                Change::new(Op::Modify, "tracked_changes", "tracked")
                    .before(a["tracked"].to_string())
                    .after(b["tracked"].to_string()),
            );
        }
        Ok(cs)
    }
    fn metadata(&self, c: &Canonical) -> BTreeMap<String, Value> {
        BTreeMap::from([
            (
                "blocks".to_string(),
                json!(c["blocks"].as_array().map_or(0, Vec::len)),
            ),
            ("tracked_changes".to_string(), c["tracked"].clone()),
        ])
    }
}

fn diff_tables(loc: &str, x: &Value, y: &Value, cs: &mut ChangeSet) {
    let rows = |t: &Value| -> Vec<Vec<String>> {
        t["rows"]
            .as_array()
            .map(|r| {
                r.iter()
                    .map(|r| {
                        r.as_array()
                            .map(|c| {
                                c.iter()
                                    .map(|s| s.as_str().unwrap_or("").to_string())
                                    .collect()
                            })
                            .unwrap_or_default()
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    let (ra, rb) = (rows(x), rows(y));
    let (ka, kb): (Vec<String>, Vec<String>) = (
        ra.iter().map(|r| r.join("\u{1f}")).collect(),
        rb.iter().map(|r| r.join("\u{1f}")).collect(),
    );
    let row = |r: &Vec<String>| r.join(" | ");
    let cells = |i: usize, j: usize, cs: &mut ChangeSet| {
        for c in 0..ra[i].len().max(rb[j].len()) {
            let (s, t) = (
                ra[i].get(c).map_or("", String::as_str),
                rb[j].get(c).map_or("", String::as_str),
            );
            if s != t {
                let mut ch = Change::new(
                    Op::Modify,
                    "table_cell",
                    format!("{loc},row={},col={}", j + 1, c + 1),
                )
                .before(s)
                .after(t);
                ch.inline = word_inline(s, t);
                cs.push(ch);
            }
        }
    };
    for op in similar::capture_diff_slices(similar::Algorithm::Patience, &ka, &kb) {
        match op {
            similar::DiffOp::Equal { .. } => {}
            similar::DiffOp::Delete {
                old_index, old_len, ..
            } => (old_index..old_index + old_len).for_each(|i| {
                cs.push(
                    Change::new(Op::Remove, "table_row", format!("{loc},row={}", i + 1))
                        .before(row(&ra[i])),
                )
            }),
            similar::DiffOp::Insert {
                new_index, new_len, ..
            } => (new_index..new_index + new_len).for_each(|j| {
                cs.push(
                    Change::new(Op::Add, "table_row", format!("{loc},row={}", j + 1))
                        .after(row(&rb[j])),
                )
            }),
            similar::DiffOp::Replace {
                old_index,
                old_len,
                new_index,
                new_len,
            } => {
                let n = old_len.min(new_len);
                (0..n).for_each(|k| cells(old_index + k, new_index + k, cs));
                (old_index + n..old_index + old_len).for_each(|i| {
                    cs.push(
                        Change::new(Op::Remove, "table_row", format!("{loc},row={}", i + 1))
                            .before(row(&ra[i])),
                    )
                });
                (new_index + n..new_index + new_len).for_each(|j| {
                    cs.push(
                        Change::new(Op::Add, "table_row", format!("{loc},row={}", j + 1))
                            .after(row(&rb[j])),
                    )
                });
            }
        }
    }
}
