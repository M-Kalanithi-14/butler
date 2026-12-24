//! Units of one file version (paragraph, row, cell, slide, line, key, page) for `search` and `blame`
//! (SPEC-004 FR-1, FR-2). Only formats whose canonical form has a unit list have one; others are read
//! as whole files.
use crate::Canonical;
use serde_json::Value;

/// One unit: its kind, its locator (`line=3`, `row=2`, `block=7`, `Sheet1!B4`), its text, and the key
/// that `blame` matches across versions. For most units the key is the text; for keyed units (cell
/// address, cell id, JSON key path) it also carries the position, so a moved value is a new unit.
#[derive(Clone, Debug, PartialEq)]
pub struct Unit {
    pub kind: &'static str,
    pub locator: String,
    pub text: String,
    pub key: String,
}

impl Unit {
    fn by_text(kind: &'static str, locator: String, text: String) -> Unit {
        Unit {
            kind,
            key: text.clone(),
            locator,
            text,
        }
    }
}

/// Units of a canonical form, or `None` when the adapter has no unit view.
pub fn units(adapter: &str, c: &Canonical) -> Option<Vec<Unit>> {
    let arr = |k: &str| c[k].as_array().cloned().unwrap_or_default();
    match adapter {
        "text" => Some(
            arr("lines")
                .iter()
                .enumerate()
                .map(|(i, l)| {
                    let t = l.as_str().unwrap_or("").to_string();
                    Unit::by_text("line", format!("line={}", i + 1), t)
                })
                .collect(),
        ),
        "csv" => Some(
            arr("rows")
                .iter()
                .enumerate()
                .map(|(i, r)| {
                    let t = r
                        .as_array()
                        .map(|cells| {
                            cells
                                .iter()
                                .map(|x| x.as_str().unwrap_or(""))
                                .collect::<Vec<_>>()
                                .join(", ")
                        })
                        .unwrap_or_default();
                    Unit::by_text("row", format!("row={}", i + 1), t)
                })
                .collect(),
        ),
        "docx" => Some(
            arr("blocks")
                .iter()
                .enumerate()
                .map(|(i, b)| {
                    let (kind, text) = if b["t"] == "table" {
                        ("table", b["rows"].to_string())
                    } else if b["level"].is_null() {
                        ("paragraph", b["text"].as_str().unwrap_or("").to_string())
                    } else {
                        ("heading", b["text"].as_str().unwrap_or("").to_string())
                    };
                    Unit::by_text(kind, format!("block={}", i + 1), text)
                })
                .collect(),
        ),
        // Cells are keyed by address: a value that moves is a change at its new address.
        "xlsx" => {
            let mut out = vec![];
            for s in arr("sheets") {
                let name = s["name"].as_str().unwrap_or("").to_string();
                let Some(cells) = s["cells"].as_object() else {
                    continue;
                };
                let mut addrs: Vec<&String> = cells.keys().collect();
                addrs.sort_by_key(|a| addr_order(a));
                for a in addrs {
                    let cell = &cells[a];
                    let text = match (cell["v"].as_str(), cell["f"].as_str()) {
                        (Some(v), _) => v.to_string(),
                        (None, Some(f)) => format!("={f}"),
                        (None, None) => String::new(),
                    };
                    let locator = format!("{name}!{a}");
                    out.push(Unit {
                        kind: "cell",
                        key: format!("{locator}\u{1}{text}"),
                        locator,
                        text,
                    });
                }
            }
            Some(out)
        }
        // A slide is matched by its content, as in the slide diff.
        "pptx" => Some(
            arr("slides")
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    let mut parts = vec![s["title"].as_str().unwrap_or("").to_string()];
                    parts.extend(
                        s["shapes"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .map(|x| x["text"].as_str().unwrap_or("").to_string()),
                    );
                    parts.push(s["notes"].as_str().unwrap_or("").to_string());
                    let text = parts.join("\n");
                    Unit::by_text("slide", format!("slide={}", i + 1), text)
                })
                .collect(),
        ),
        "pdf" => Some(
            arr("pages")
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let text = p
                        .as_array()
                        .map(|ls| {
                            ls.iter()
                                .map(|l| l.as_str().unwrap_or(""))
                                .collect::<Vec<_>>()
                                .join("\n")
                        })
                        .unwrap_or_default();
                    Unit::by_text("page", format!("page={}", i + 1), text)
                })
                .collect(),
        ),
        // Values by JSON Pointer path; a value that moves is a change at its new path.
        "json" => {
            let mut out = vec![];
            json_leaves(c, String::new(), &mut out);
            Some(out)
        }
        // Cells keyed by cell id when the notebook has ids (nbformat 4.5 and later).
        "ipynb" => Some(
            arr("cells")
                .iter()
                .enumerate()
                .map(|(i, cell)| {
                    let text = cell["source"].as_str().unwrap_or("").to_string();
                    match cell["id"].as_str() {
                        Some(id) => Unit {
                            kind: "cell",
                            locator: format!("cell id={id}"),
                            key: format!("{id}\u{1}{text}"),
                            text,
                        },
                        None => Unit::by_text("cell", format!("cell={}", i + 1), text),
                    }
                })
                .collect(),
        ),
        _ => None,
    }
}

/// Sort key of a cell address: row number, then column length and letters (A9 before A10, B1 before AA1).
fn addr_order(a: &str) -> (u64, usize, String) {
    let col: String = a.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
    let row = a[col.len()..].parse::<u64>().unwrap_or(0);
    (row, col.len(), col)
}

fn json_leaves(v: &Value, path: String, out: &mut Vec<Unit>) {
    match v {
        Value::Object(m) => {
            for (k, x) in m {
                let esc = k.replace('~', "~0").replace('/', "~1");
                json_leaves(x, format!("{path}/{esc}"), out);
            }
        }
        Value::Array(a) => {
            for (i, x) in a.iter().enumerate() {
                json_leaves(x, format!("{path}/{i}"), out);
            }
        }
        scalar => {
            let text = match scalar {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            let locator = if path.is_empty() {
                "/".to_string()
            } else {
                path.clone()
            };
            out.push(Unit {
                kind: "value",
                key: format!("{locator}\u{1}{text}"),
                locator,
                text,
            });
        }
    }
}

/// Pairs `(old, new)` of units whose keys are equal, in order, found by a patience diff of the keys.
pub fn match_units(old: &[String], new: &[String]) -> Vec<(usize, usize)> {
    let mut out = vec![];
    for op in similar::capture_diff_slices(similar::Algorithm::Patience, old, new) {
        if let similar::DiffOp::Equal {
            old_index,
            new_index,
            len,
        } = op
        {
            out.extend((0..len).map(|k| (old_index + k, new_index + k)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn text_and_csv_units_have_locators() {
        let t = units("text", &json!({"lines": ["a", "b"]})).unwrap();
        assert_eq!(t[1].locator, "line=2");
        assert_eq!(t[1].text, "b");
        let c = units("csv", &json!({"rows": [["1", "x"], ["2", "y"]]})).unwrap();
        assert_eq!(c[0].locator, "row=1");
        assert_eq!(c[0].text, "1, x");
        assert!(units("binary", &json!({})).is_none());
    }

    #[test]
    fn docx_units_keep_block_numbers_and_kinds() {
        let u = units(
            "docx",
            &json!({"blocks": [{"t": "p", "level": null, "text": "Hi"}, {"t": "p", "level": 1, "text": "H"}]}),
        )
        .unwrap();
        assert_eq!((u[0].kind, u[0].locator.as_str()), ("paragraph", "block=1"));
        assert_eq!(u[1].kind, "heading");
    }

    #[test]
    fn xlsx_cells_are_keyed_by_address_in_row_order() {
        let c = json!({"sheets": [{"name": "Sheet1", "cells": {
            "A10": {"v": "x", "f": null, "t": "string"},
            "B2": {"v": "1", "f": "A1+1", "t": "n"},
            "A2": {"v": null, "f": "B2", "t": "n"}}}]});
        let u = units("xlsx", &c).unwrap();
        let locs: Vec<&str> = u.iter().map(|x| x.locator.as_str()).collect();
        assert_eq!(locs, ["Sheet1!A2", "Sheet1!B2", "Sheet1!A10"]);
        assert_eq!(u[0].text, "=B2");
        // The same value at another address has another key.
        let moved = json!({"sheets": [{"name": "Sheet1", "cells": {"C2": {"v": "1", "f": null, "t": "n"}}}]});
        let m = units("xlsx", &moved).unwrap();
        assert_ne!(m[0].key, u[1].key);
    }

    #[test]
    fn json_units_are_leaves_by_pointer_path() {
        let c = json!({"a": {"b/c": [1, "x"]}, "d": true});
        let u = units("json", &c).unwrap();
        let locs: Vec<&str> = u.iter().map(|x| x.locator.as_str()).collect();
        assert_eq!(locs, ["/a/b~1c/0", "/a/b~1c/1", "/d"]);
        assert_eq!(u[1].text, "x");
    }

    #[test]
    fn pptx_pdf_and_ipynb_units() {
        let s = units(
            "pptx",
            &json!({"slides": [{"title": "T", "shapes": [{"name": "a", "text": "body"}], "notes": "n"}]}),
        )
        .unwrap();
        assert_eq!(s[0].locator, "slide=1");
        assert!(s[0].text.contains("body"));
        let p = units("pdf", &json!({"pages": [["l1", "l2"], ["m"]]})).unwrap();
        assert_eq!(
            (p[0].text.as_str(), p[1].locator.as_str()),
            ("l1\nl2", "page=2")
        );
        let n = units(
            "ipynb",
            &json!({"cells": [{"id": "abc", "source": "print(1)"}, {"id": null, "source": "x"}]}),
        )
        .unwrap();
        assert_eq!(n[0].locator, "cell id=abc");
        assert_eq!(n[1].locator, "cell=2");
    }

    #[test]
    fn match_units_pairs_equal_keys() {
        let a: Vec<String> = ["x", "y", "z"].iter().map(|s| s.to_string()).collect();
        let b: Vec<String> = ["w", "x", "z"].iter().map(|s| s.to_string()).collect();
        assert_eq!(match_units(&a, &b), vec![(0, 1), (2, 2)]);
    }
}
