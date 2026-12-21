//! Jupyter notebooks (nbformat 4): cells, outputs summary, volatile keys ignored (SPEC §8.4).
use super::*;
use serde_json::{json, Value};

pub struct Ipynb;

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
        _ => String::new(),
    }
}

fn output_summary(o: &Value) -> String {
    match o["output_type"].as_str().unwrap_or("") {
        "stream" => format!(
            "stream:{}:{}",
            o["name"].as_str().unwrap_or(""),
            text(&o["text"])
        ),
        "error" => format!(
            "error:{}:{}",
            o["ename"].as_str().unwrap_or(""),
            o["evalue"].as_str().unwrap_or("")
        ),
        t => {
            let mut parts: Vec<String> = o["data"]
                .as_object()
                .map(|d| {
                    d.iter()
                        .map(|(mime, v)| {
                            let s = text(v);
                            if mime.starts_with("text/") && s.len() < 4000 {
                                format!("{mime}:{s}")
                            } else {
                                format!("{mime}:#{}", &blake3::hash(s.as_bytes()).to_hex()[..16])
                            }
                        })
                        .collect()
                })
                .unwrap_or_default();
            parts.sort();
            format!("{t}:{}", parts.join("|"))
        }
    }
}

/// Volatile keys are dropped here, so they never reach the cache or a diff (SPEC §8.4).
fn without(v: &Value, drop: &[&str]) -> Value {
    match v {
        Value::Object(m) => Value::Object(
            m.iter()
                .filter(|(k, _)| !drop.contains(&k.as_str()))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        ),
        o => o.clone(),
    }
}

fn first_line(s: &str) -> String {
    s.lines().next().unwrap_or("").chars().take(60).collect()
}

impl FormatAdapter for Ipynb {
    fn id(&self) -> &'static str {
        "ipynb"
    }
    fn version(&self) -> u32 {
        1
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["ipynb"]
    }
    fn detect(&self, path: &Path, _: &[u8]) -> Detection {
        Detection {
            confidence: if ext_of(path) == "ipynb" { 95 } else { 0 },
        }
    }
    fn default_policy(&self) -> Policy {
        Policy::Merge
    }
    fn extract(&self, input: &mut dyn Read, limits: &Limits) -> Result<Canonical, AdapterError> {
        let bytes = read_all(input, limits)?;
        let nb: Value =
            serde_json::from_slice(&bytes).map_err(|e| AdapterError::Parse(e.to_string()))?;
        let cells = nb["cells"].as_array().ok_or_else(|| {
            AdapterError::Parse("no 'cells' list; is this an nbformat 4 notebook?".into())
        })?;
        let minor = nb["nbformat_minor"].as_u64().unwrap_or(0);
        let cells: Vec<Value> = cells
            .iter()
            .map(|c| {
                let outputs: Vec<String> = c["outputs"].as_array().map(|o| o.iter().map(output_summary).collect()).unwrap_or_default();
                // Cell ids are stable only from nbformat 4.5 (SPEC §8.4).
                let id = if minor >= 5 { c["id"].clone() } else { Value::Null };
                json!({"id": id, "cell_type": c["cell_type"], "source": text(&c["source"]), "outputs": outputs, "metadata": without(&c["metadata"], &["execution"])})
            })
            .collect();
        Ok(
            json!({"nbformat": nb["nbformat"], "nbformat_minor": minor, "metadata": without(&nb["metadata"], &["widgets"]), "cells": cells}),
        )
    }
    fn diff(
        &self,
        a: &Canonical,
        b: &Canonical,
        opts: &DiffOptions,
    ) -> Result<ChangeSet, AdapterError> {
        let mut cs = ChangeSet::new("ipynb", 1, opts);
        let cells = |c: &Canonical| c["cells"].as_array().cloned().unwrap_or_default();
        let (ca, cb) = (cells(a), cells(b));
        let use_ids = ca.iter().chain(cb.iter()).all(|c| c["id"].is_string());
        let key = |c: &Value| {
            if use_ids {
                c["id"].as_str().unwrap_or("").to_string()
            } else {
                format!(
                    "{}\n{}",
                    c["cell_type"].as_str().unwrap_or(""),
                    c["source"].as_str().unwrap_or("")
                )
            }
        };
        let (ka, kb): (Vec<String>, Vec<String>) =
            (ca.iter().map(key).collect(), cb.iter().map(key).collect());
        let mut removed: Vec<usize> = vec![];
        let mut added: Vec<usize> = vec![];
        let compare = |i: usize, j: usize, cs: &mut ChangeSet| {
            let (x, y) = (&ca[i], &cb[j]);
            let loc = format!("cells/{j}");
            if x["cell_type"] != y["cell_type"] {
                cs.push(
                    Change::new(Op::Modify, "cell_type", loc.clone())
                        .before(x["cell_type"].as_str().unwrap_or(""))
                        .after(y["cell_type"].as_str().unwrap_or("")),
                );
            }
            if x["source"] != y["source"] {
                let (s, t) = (
                    x["source"].as_str().unwrap_or(""),
                    y["source"].as_str().unwrap_or(""),
                );
                let mut c = Change::new(Op::Modify, "cell_source", loc.clone())
                    .before(s)
                    .after(t);
                c.inline = word_inline(s, t);
                c.label = Some(first_line(t));
                cs.push(c);
            }
            if x["outputs"] != y["outputs"] {
                let join = |v: &Value| {
                    v.as_array()
                        .map(|o| {
                            o.iter()
                                .filter_map(Value::as_str)
                                .collect::<Vec<_>>()
                                .join("\n")
                        })
                        .unwrap_or_default()
                };
                cs.push(
                    Change::new(Op::Modify, "cell_outputs", loc)
                        .before(join(&x["outputs"]))
                        .after(join(&y["outputs"])),
                );
            }
            if x["metadata"] != y["metadata"] {
                cs.push(Change::new(
                    Op::Modify,
                    "cell_metadata",
                    format!("cells/{j}/metadata"),
                ));
            }
        };
        for op in similar::capture_diff_slices(similar::Algorithm::Patience, &ka, &kb) {
            match op {
                similar::DiffOp::Equal {
                    old_index,
                    new_index,
                    len,
                } => (0..len).for_each(|k| compare(old_index + k, new_index + k, &mut cs)),
                similar::DiffOp::Delete {
                    old_index, old_len, ..
                } => removed.extend(old_index..old_index + old_len),
                similar::DiffOp::Insert {
                    new_index, new_len, ..
                } => added.extend(new_index..new_index + new_len),
                similar::DiffOp::Replace {
                    old_index,
                    old_len,
                    new_index,
                    new_len,
                } => {
                    let n = if use_ids { 0 } else { old_len.min(new_len) };
                    (0..n).for_each(|k| compare(old_index + k, new_index + k, &mut cs));
                    removed.extend(old_index + n..old_index + old_len);
                    added.extend(new_index + n..new_index + new_len);
                }
            }
        }
        // The same cell removed in one place and added in another is a move.
        for &i in &removed {
            match added.iter().position(|&j| kb[j] == ka[i]) {
                Some(p) => {
                    let j = added.remove(p);
                    cs.push(Change::new(
                        Op::Move,
                        "cell",
                        format!("cells/{i}->cells/{j}"),
                    ));
                    compare(i, j, &mut cs);
                }
                None => cs.push(
                    Change::new(Op::Remove, "cell", format!("cells/{i}"))
                        .before(ca[i]["source"].as_str().unwrap_or("")),
                ),
            }
        }
        for j in added {
            cs.push(
                Change::new(Op::Add, "cell", format!("cells/{j}"))
                    .after(cb[j]["source"].as_str().unwrap_or("")),
            );
        }
        if let (Some(x), Some(y)) = (a["metadata"].as_object(), b["metadata"].as_object()) {
            for k in x
                .keys()
                .chain(y.keys())
                .collect::<std::collections::BTreeSet<_>>()
            {
                if x.get(k) != y.get(k) {
                    cs.push(
                        Change::new(Op::Modify, "metadata", format!("metadata/{k}"))
                            .before(x.get(k).map_or(String::new(), Value::to_string))
                            .after(y.get(k).map_or(String::new(), Value::to_string)),
                    );
                }
            }
        }
        Ok(cs)
    }
    fn merge(&self, base: &[u8], ours: &[u8], theirs: &[u8]) -> Result<MergeOutcome, AdapterError> {
        merge3::ipynb_outcome(base, ours, theirs)
    }
    fn metadata(&self, c: &Canonical) -> BTreeMap<String, serde_json::Value> {
        BTreeMap::from([(
            "cells".to_string(),
            json!(c["cells"].as_array().map_or(0, Vec::len)),
        )])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nb(cells: Value, minor: u32) -> Canonical {
        let raw = json!({"nbformat": 4, "nbformat_minor": minor, "metadata": {"kernelspec": {"name": "python3"}}, "cells": cells});
        Ipynb
            .extract(&mut raw.to_string().as_bytes(), &Limits::default())
            .unwrap()
    }
    fn code(id: &str, src: &str, n: u32, out: &str) -> Value {
        json!({"id": id, "cell_type": "code", "source": src, "execution_count": n, "metadata": {"execution": {"iopub.execute_input": format!("t{n}")}},
               "outputs": [{"output_type": "stream", "name": "stdout", "text": out}]})
    }

    #[test]
    fn rerun_with_only_execution_count_changes_nothing() {
        let a = nb(
            json!([code("a", "x=1", 1, "ok\n"), code("b", "print(x)", 2, "1\n")]),
            5,
        );
        let b = nb(
            json!([code("a", "x=1", 7, "ok\n"), code("b", "print(x)", 8, "1\n")]),
            5,
        );
        assert!(Ipynb
            .diff(&a, &b, &DiffOptions::default())
            .unwrap()
            .is_empty());
        let a = nb(json!([code("", "x=1", 1, "ok\n")]), 4);
        let b = nb(json!([code("", "x=1", 3, "ok\n")]), 4);
        assert!(Ipynb
            .diff(&a, &b, &DiffOptions::default())
            .unwrap()
            .is_empty());
    }

    #[test]
    fn cell_edit_add_and_move() {
        let a = nb(
            json!([
                code("a", "x=1", 1, "1\n"),
                code("b", "y=2", 2, "2\n"),
                code("c", "z=3", 3, "3\n")
            ]),
            5,
        );
        let b = nb(
            json!([
                code("b", "y=2", 2, "2\n"),
                code("a", "x=10", 1, "10\n"),
                code("c", "z=3", 3, "3\n"),
                code("d", "new", 4, "")
            ]),
            5,
        );
        insta::assert_json_snapshot!(Ipynb.diff(&a, &b, &DiffOptions::default()).unwrap());
    }

    #[test]
    fn edit_without_ids_is_modify_and_not_notebook() {
        let a = nb(json!([code("", "x=1", 1, "1\n")]), 4);
        let b = nb(json!([code("", "x=2", 1, "1\n")]), 4);
        let cs = Ipynb.diff(&a, &b, &DiffOptions::default()).unwrap();
        assert_eq!(cs.summary.modified, 1);
        assert!(Ipynb
            .extract(&mut &b"{\"a\":1}"[..], &Limits::default())
            .is_err());
    }
}
