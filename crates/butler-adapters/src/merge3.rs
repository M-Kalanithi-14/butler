//! Three-way merge of sequences (lines, cell ids) and the text, json and notebook merges (SPEC §8.4, §13.4).
use super::*;
use similar::{capture_diff_slices, Algorithm, DiffOp};

/// One merged region.
#[derive(Debug, PartialEq)]
pub enum Seg<T> {
    Clean(Vec<T>),
    Conflict {
        base: Vec<T>,
        ours: Vec<T>,
        theirs: Vec<T>,
    },
}

/// A change to the base: replace `base[start..end]` with `with`.
struct Hunk<'a, T> {
    start: usize,
    end: usize,
    with: &'a [T],
}

fn hunks<'a, T: Eq + std::hash::Hash>(base: &[T], side: &'a [T]) -> Vec<Hunk<'a, T>> {
    capture_diff_slices(Algorithm::Patience, base, side)
        .into_iter()
        .filter_map(|op| match op {
            DiffOp::Equal { .. } => None,
            DiffOp::Delete {
                old_index, old_len, ..
            } => Some(Hunk {
                start: old_index,
                end: old_index + old_len,
                with: &side[0..0],
            }),
            DiffOp::Insert {
                old_index,
                new_index,
                new_len,
            } => Some(Hunk {
                start: old_index,
                end: old_index,
                with: &side[new_index..new_index + new_len],
            }),
            DiffOp::Replace {
                old_index,
                old_len,
                new_index,
                new_len,
            } => Some(Hunk {
                start: old_index,
                end: old_index + old_len,
                with: &side[new_index..new_index + new_len],
            }),
        })
        .collect()
}

/// Apply the hunks that fall inside `base[from..to]` to that range.
fn apply<T: Clone>(base: &[T], from: usize, to: usize, hs: &[&Hunk<T>]) -> Vec<T> {
    let (mut out, mut pos) = (vec![], from);
    for h in hs {
        out.extend_from_slice(&base[pos..h.start]);
        out.extend_from_slice(h.with);
        pos = h.end;
    }
    out.extend_from_slice(&base[pos..to]);
    out
}

/// Diff3. Edits that do not overlap merge cleanly; overlapping edits that differ are conflicts.
pub fn merge<T: Clone + Eq + std::hash::Hash>(base: &[T], ours: &[T], theirs: &[T]) -> Vec<Seg<T>> {
    let (ho, ht) = (hunks(base, ours), hunks(base, theirs));
    // (side, hunk) sorted by position
    let mut all: Vec<(bool, &Hunk<T>)> = ho
        .iter()
        .map(|h| (true, h))
        .chain(ht.iter().map(|h| (false, h)))
        .collect();
    all.sort_by_key(|(_, h)| (h.start, h.end));
    let (mut segs, mut pos, mut i) = (vec![], 0usize, 0usize);
    while i < all.len() {
        // grow a cluster of hunks that overlap or share a point
        let (from, mut to, mut j) = (all[i].1.start, all[i].1.end, i + 1);
        while j < all.len()
            && (all[j].1.start < to
                || (all[j].1.start == to && (all[j].1.start == all[j].1.end || to == from)))
        {
            to = to.max(all[j].1.end);
            j += 1;
        }
        let cluster = &all[i..j];
        let (o, t): (Vec<&Hunk<T>>, Vec<&Hunk<T>>) = (
            cluster.iter().filter(|c| c.0).map(|c| c.1).collect(),
            cluster.iter().filter(|c| !c.0).map(|c| c.1).collect(),
        );
        if pos < from {
            segs.push(Seg::Clean(base[pos..from].to_vec()));
        }
        let (ro, rt) = (apply(base, from, to, &o), apply(base, from, to, &t));
        segs.push(if t.is_empty() {
            Seg::Clean(ro)
        } else if o.is_empty() || ro == rt {
            Seg::Clean(rt)
        } else {
            Seg::Conflict {
                base: base[from..to].to_vec(),
                ours: ro,
                theirs: rt,
            }
        });
        pos = to;
        i = j;
    }
    if pos < base.len() {
        segs.push(Seg::Clean(base[pos..].to_vec()));
    }
    segs
}

// ---- text ------------------------------------------------------------------

fn lines(s: &str) -> Vec<&str> {
    s.split_inclusive('\n').collect()
}

/// Three-way line merge with conflict markers. Whole-line edits only.
pub fn merge_text(base: &str, ours: &str, theirs: &str) -> (String, usize) {
    let (b, o, t) = (lines(base), lines(ours), lines(theirs));
    let (mut out, mut conflicts) = (String::new(), 0);
    for s in merge(&b, &o, &t) {
        match s {
            Seg::Clean(v) => v.iter().for_each(|l| out.push_str(l)),
            Seg::Conflict { ours, theirs, .. } => {
                conflicts += 1;
                let nl = |out: &mut String| {
                    if !out.is_empty() && !out.ends_with('\n') {
                        out.push('\n');
                    }
                };
                nl(&mut out);
                out.push_str("<<<<<<< ours\n");
                ours.iter().for_each(|l| out.push_str(l));
                nl(&mut out);
                out.push_str("=======\n");
                theirs.iter().for_each(|l| out.push_str(l));
                nl(&mut out);
                out.push_str(">>>>>>> theirs\n");
            }
        }
    }
    (out, conflicts)
}

fn utf8(b: &[u8]) -> Result<&str, AdapterError> {
    std::str::from_utf8(b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b))
        .map_err(|_| AdapterError::Unsupported)
}

pub fn text_outcome(base: &[u8], ours: &[u8], theirs: &[u8]) -> Result<MergeOutcome, AdapterError> {
    let (merged, n) = merge_text(utf8(base)?, utf8(ours)?, utf8(theirs)?);
    Ok(if n == 0 {
        MergeOutcome::Clean(merged.into_bytes())
    } else {
        MergeOutcome::Conflicted {
            bytes_with_markers: Some(merged.into_bytes()),
            conflicts: vec![Conflict {
                locator: "file".into(),
                description: format!("{n} overlapping edits; look for <<<<<<< markers"),
            }],
        }
    })
}

// ---- json ------------------------------------------------------------------

type J = serde_json::Value;

/// Structural merge. `None` means a real conflict at some path.
fn merge_json(b: &J, o: &J, t: &J) -> Option<J> {
    if o == t || t == b {
        return Some(o.clone());
    }
    if o == b {
        return Some(t.clone());
    }
    match (b, o, t) {
        (J::Object(b), J::Object(o), J::Object(t)) => {
            let mut out = serde_json::Map::new();
            for k in b.keys().chain(o.keys()).chain(t.keys()) {
                if out.contains_key(k) {
                    continue;
                }
                let (vb, vo, vt) = (b.get(k), o.get(k), t.get(k));
                let v = match (vb, vo, vt) {
                    (Some(vb), Some(vo), Some(vt)) => Some(merge_json(vb, vo, vt)?),
                    // added on both sides
                    (None, Some(vo), Some(vt)) => (vo == vt).then(|| vo.clone())?.into(),
                    (None, Some(v), None) | (None, None, Some(v)) => Some(v.clone()),
                    // removed on one side: only when the other side left it alone
                    (Some(vb), Some(vo), None) => (vo == vb).then_some(None)?,
                    (Some(vb), None, Some(vt)) => (vt == vb).then_some(None)?,
                    _ => None,
                };
                if let Some(v) = v {
                    out.insert(k.clone(), v);
                }
            }
            Some(J::Object(out))
        }
        _ => None,
    }
}

pub fn json_outcome(base: &[u8], ours: &[u8], theirs: &[u8]) -> Result<MergeOutcome, AdapterError> {
    let text = text_outcome(base, ours, theirs)?;
    if matches!(text, MergeOutcome::Clean(_)) {
        return Ok(text);
    }
    let p = |b: &[u8]| {
        serde_json::from_slice::<J>(b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b))
            .map_err(|e| AdapterError::Parse(e.to_string()))
    };
    if let Some(m) = merge_json(&p(base)?, &p(ours)?, &p(theirs)?) {
        let mut out = serde_json::to_vec_pretty(&m).map_err(|e| AdapterError::Io(e.to_string()))?;
        out.push(b'\n');
        return Ok(MergeOutcome::Clean(out));
    }
    Ok(text)
}

// ---- notebooks -------------------------------------------------------------

fn cells(b: &[u8]) -> Result<(J, Vec<J>), AdapterError> {
    let nb: J = serde_json::from_slice(b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b))
        .map_err(|e| AdapterError::Parse(e.to_string()))?;
    let c = nb["cells"]
        .as_array()
        .cloned()
        .ok_or_else(|| AdapterError::Parse("no cells".into()))?;
    Ok((nb, c))
}

/// Cell-level merge (nbformat 4.5 ids only). Edits to different cells merge; the same cell edited on both sides conflicts.
pub fn ipynb_outcome(
    base: &[u8],
    ours: &[u8],
    theirs: &[u8],
) -> Result<MergeOutcome, AdapterError> {
    let ((_, cb), (nbo, co), (_, ct)) = (cells(base)?, cells(ours)?, cells(theirs)?);
    let ids = |c: &[J]| -> Option<Vec<String>> {
        c.iter()
            .map(|x| x["id"].as_str().map(String::from))
            .collect()
    };
    let (Some(ib), Some(io), Some(it)) = (ids(&cb), ids(&co), ids(&ct)) else {
        return text_outcome(base, ours, theirs);
    };
    let by = |c: &[J], i: &[String]| -> BTreeMap<String, J> {
        i.iter().cloned().zip(c.iter().cloned()).collect()
    };
    let (mb, mo, mt) = (by(&cb, &ib), by(&co, &io), by(&ct, &it));
    let (mut order, mut bad) = (vec![], vec![]);
    for s in merge(&ib, &io, &it) {
        match s {
            Seg::Clean(v) => order.extend(v),
            Seg::Conflict { ours, .. } => {
                bad.push(
                    "cells were added, removed or moved in the same place on both sides"
                        .to_string(),
                );
                order.extend(ours);
            }
        }
    }
    let mut out = vec![];
    for id in &order {
        let (b, o, t) = (mb.get(id), mo.get(id), mt.get(id));
        let pick = match (b, o, t) {
            (Some(_), Some(o), Some(t)) if o == t => o,
            (Some(b), Some(o), Some(t)) if o == b => t,
            (Some(b), Some(o), Some(t)) if t == b => o,
            (_, Some(o), None) | (None, Some(o), Some(_)) => {
                if t.is_none() && b.is_some() && b != Some(o) {
                    bad.push(format!(
                        "cell {id} was edited on one side and deleted on the other"
                    ));
                }
                o
            }
            (_, None, Some(t)) => {
                if b.is_some() && b != Some(t) {
                    bad.push(format!(
                        "cell {id} was edited on one side and deleted on the other"
                    ));
                }
                t
            }
            (_, Some(o), Some(_)) => {
                bad.push(format!("cell {id} was edited on both sides"));
                o
            }
            (_, None, None) => continue,
        };
        out.push(pick.clone());
    }
    if !bad.is_empty() {
        bad.dedup();
        return Ok(MergeOutcome::Conflicted {
            bytes_with_markers: None,
            conflicts: bad
                .into_iter()
                .map(|d| Conflict {
                    locator: "cells".into(),
                    description: d,
                })
                .collect(),
        });
    }
    let mut nb = nbo;
    nb["cells"] = J::Array(out);
    // nbformat writes one-space indentation
    let mut buf = vec![];
    let f = serde_json::ser::PrettyFormatter::with_indent(b" ");
    serde::Serialize::serialize(
        &nb,
        &mut serde_json::Serializer::with_formatter(&mut buf, f),
    )
    .map_err(|e| AdapterError::Io(e.to_string()))?;
    buf.push(b'\n');
    Ok(MergeOutcome::Clean(buf))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_overlapping_edits_merge_and_overlapping_conflict() {
        let base = "a\nb\nc\nd\ne\n";
        let (m, n) = merge_text(base, "A\nb\nc\nd\ne\n", "a\nb\nc\nd\nE\n");
        assert_eq!((m.as_str(), n), ("A\nb\nc\nd\nE\n", 0));
        let (m, n) = merge_text(base, "a\nX\nc\nd\ne\n", "a\nY\nc\nd\ne\n");
        assert_eq!(n, 1);
        assert_eq!(
            m,
            "a\n<<<<<<< ours\nX\n=======\nY\n>>>>>>> theirs\nc\nd\ne\n"
        );
        // same edit on both sides is not a conflict
        assert_eq!(
            merge_text(base, "a\nX\nc\nd\ne\n", "a\nX\nc\nd\ne\n"),
            ("a\nX\nc\nd\ne\n".to_string(), 0)
        );
        // an insert on one side and an edit elsewhere
        assert_eq!(
            merge_text(base, "a\nnew\nb\nc\nd\ne\n", "a\nb\nc\nd\nE\n"),
            ("a\nnew\nb\nc\nd\nE\n".to_string(), 0)
        );
        // deleted on one side, untouched on the other
        assert_eq!(
            merge_text(base, "a\nc\nd\ne\n", base),
            ("a\nc\nd\ne\n".to_string(), 0)
        );
    }

    #[test]
    fn json_structural_and_notebook_cells() {
        let b = br#"{"a":1,"b":{"x":1,"y":2}}"#;
        let o = br#"{"a":1,"b":{"x":9,"y":2}}"#;
        let t = br#"{"a":2,"b":{"x":1,"y":2}}"#;
        match json_outcome(b, o, t).unwrap() {
            MergeOutcome::Clean(v) => {
                let j: J = serde_json::from_slice(&v).unwrap();
                assert_eq!((j["a"].clone(), j["b"]["x"].clone()), (2.into(), 9.into()));
            }
            _ => panic!("expected a clean structural merge"),
        }
        assert!(matches!(
            json_outcome(b, br#"{"a":5,"b":{"x":1,"y":2}}"#, t).unwrap(),
            MergeOutcome::Conflicted { .. }
        ));

        let nb = |c: &[(&str, &str)]| {
            let cells: Vec<J> = c.iter().map(|(i, s)| serde_json::json!({"id": i, "cell_type": "code", "source": s, "metadata": {}, "outputs": [], "execution_count": null})).collect();
            serde_json::to_vec(&serde_json::json!({"nbformat": 4, "nbformat_minor": 5, "metadata": {}, "cells": cells})).unwrap()
        };
        let base = nb(&[("a", "x=1"), ("b", "y=2"), ("c", "z=3")]);
        let ours = nb(&[("a", "x=10"), ("b", "y=2"), ("c", "z=3")]);
        let theirs = nb(&[("a", "x=1"), ("b", "y=2"), ("c", "z=30"), ("d", "new")]);
        let MergeOutcome::Clean(v) = ipynb_outcome(&base, &ours, &theirs).unwrap() else {
            panic!("expected clean")
        };
        let j: J = serde_json::from_slice(&v).unwrap();
        let src: Vec<_> = j["cells"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["source"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(src, ["x=10", "y=2", "z=30", "new"]);
        let both = nb(&[("a", "x=99"), ("b", "y=2"), ("c", "z=3")]);
        assert!(matches!(
            ipynb_outcome(&base, &ours, &both).unwrap(),
            MergeOutcome::Conflicted { .. }
        ));
    }

    use proptest::prelude::*;

    fn text(n: usize, edits: &[usize], tag: &str) -> String {
        (0..n)
            .map(|i| {
                if edits.contains(&i) {
                    format!("{tag}{i}\n")
                } else {
                    format!("L{i}\n")
                }
            })
            .collect()
    }

    proptest! {
        // Edits to different lines always merge, and the result holds both sets of edits.
        #[test]
        fn disjoint_edits_merge_clean(n in 1usize..40, a in prop::collection::vec(0usize..40, 0..8), b in prop::collection::vec(0usize..40, 0..8)) {
            let a: Vec<usize> = a.into_iter().filter(|i| *i < n).collect();
            let b: Vec<usize> = b.into_iter().filter(|i| *i < n && !a.contains(i)).collect();
            let base = text(n, &[], "");
            let (m, c) = merge_text(&base, &text(n, &a, "O"), &text(n, &b, "T"));
            prop_assert_eq!(c, 0);
            let want: String = (0..n).map(|i| if a.contains(&i) { format!("O{i}\n") } else if b.contains(&i) { format!("T{i}\n") } else { format!("L{i}\n") }).collect();
            prop_assert_eq!(m, want);
        }

        // One side unchanged: the other side wins, with no conflict.
        #[test]
        fn one_sided_edit_wins(n in 1usize..40, a in prop::collection::vec(0usize..40, 0..8)) {
            let a: Vec<usize> = a.into_iter().filter(|i| *i < n).collect();
            let (base, x) = (text(n, &[], ""), text(n, &a, "O"));
            prop_assert_eq!(merge_text(&base, &x, &base), (x.clone(), 0));
            prop_assert_eq!(merge_text(&base, &base, &x), (x, 0));
        }
    }
}
