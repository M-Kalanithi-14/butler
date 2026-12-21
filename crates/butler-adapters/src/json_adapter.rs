//! JSON: parsed value tree, changes by JSON Pointer (SPEC §8.4).
use super::*;
use serde_json::Value;

pub struct Json;

fn esc(k: &str) -> String {
    k.replace('~', "~0").replace('/', "~1")
}

fn show(v: &Value) -> String {
    v.to_string()
}

fn walk(p: &str, a: &Value, b: &Value, cs: &mut ChangeSet) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for (k, va) in x {
                let q = format!("{p}/{}", esc(k));
                match y.get(k) {
                    Some(vb) => walk(&q, va, vb, cs),
                    None => cs.push(Change::new(Op::Remove, "value", q).before(show(va))),
                }
            }
            for (k, vb) in y {
                if !x.contains_key(k) {
                    cs.push(
                        Change::new(Op::Add, "value", format!("{p}/{}", esc(k))).after(show(vb)),
                    );
                }
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            for i in 0..x.len().max(y.len()) {
                let q = format!("{p}/{i}");
                match (x.get(i), y.get(i)) {
                    (Some(va), Some(vb)) => walk(&q, va, vb, cs),
                    (Some(va), None) => {
                        cs.push(Change::new(Op::Remove, "value", q).before(show(va)))
                    }
                    (None, Some(vb)) => cs.push(Change::new(Op::Add, "value", q).after(show(vb))),
                    (None, None) => {}
                }
            }
        }
        _ if a == b => {}
        _ => {
            let mut c = Change::new(
                Op::Modify,
                "value",
                if p.is_empty() {
                    "/".to_string()
                } else {
                    p.to_string()
                },
            )
            .before(show(a))
            .after(show(b));
            if let (Value::String(x), Value::String(y)) = (a, b) {
                c.inline = word_inline(x, y);
            }
            cs.push(c);
        }
    }
}

impl FormatAdapter for Json {
    fn id(&self) -> &'static str {
        "json"
    }
    fn version(&self) -> u32 {
        1
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["json"]
    }
    fn detect(&self, path: &Path, head: &[u8]) -> Detection {
        let t = head.iter().find(|b| !b.is_ascii_whitespace());
        let c = match (ext_of(path) == "json", t) {
            (true, _) => 90,
            (false, Some(b'{')) | (false, Some(b'[')) if text_like(head) => 20,
            _ => 0,
        };
        Detection { confidence: c }
    }
    fn default_policy(&self) -> Policy {
        Policy::Merge
    }
    fn extract(&self, input: &mut dyn Read, limits: &Limits) -> Result<Canonical, AdapterError> {
        let bytes = read_all(input, limits)?;
        let b = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
        serde_json::from_slice(b).map_err(|e| AdapterError::Parse(e.to_string()))
    }
    fn diff(
        &self,
        a: &Canonical,
        b: &Canonical,
        opts: &DiffOptions,
    ) -> Result<ChangeSet, AdapterError> {
        let mut cs = ChangeSet::new("json", 1, opts);
        walk("", a, b, &mut cs);
        Ok(cs)
    }
    fn merge(&self, base: &[u8], ours: &[u8], theirs: &[u8]) -> Result<MergeOutcome, AdapterError> {
        merge3::json_outcome(base, ours, theirs)
    }
    fn metadata(&self, c: &Canonical) -> BTreeMap<String, serde_json::Value> {
        let kind = match c {
            Value::Object(_) => "object",
            Value::Array(_) => "array",
            _ => "scalar",
        };
        BTreeMap::from([("root".to_string(), kind.into())])
    }
}

fn text_like(head: &[u8]) -> bool {
    !head.contains(&0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ex(s: &str) -> Canonical {
        Json.extract(&mut s.as_bytes(), &Limits::default()).unwrap()
    }

    #[test]
    fn pointer_changes() {
        let cs = Json
            .diff(
                &ex(r#"{"a":{"b":1,"c/d":[1,2]},"gone":true}"#),
                &ex(r#"{"a":{"b":2,"c/d":[1,2,3]},"new":"x"}"#),
                &DiffOptions::default(),
            )
            .unwrap();
        insta::assert_json_snapshot!(cs);
    }

    #[test]
    fn key_order_and_spacing_do_not_matter() {
        assert!(Json
            .diff(
                &ex(r#"{"a":1,"b":2}"#),
                &ex("{ \"b\": 2,\n \"a\": 1 }"),
                &DiffOptions::default()
            )
            .unwrap()
            .is_empty());
    }

    #[test]
    fn corrupt_is_an_error() {
        assert!(Json.extract(&mut &b"{"[..], &Limits::default()).is_err());
    }
}
