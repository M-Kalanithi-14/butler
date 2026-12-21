//! Fallback adapter: size and hash only (SPEC §8.4).
use super::*;
use serde_json::json;

pub struct Binary;

impl FormatAdapter for Binary {
    fn id(&self) -> &'static str {
        "binary"
    }
    fn version(&self) -> u32 {
        1
    }
    fn extensions(&self) -> &'static [&'static str] {
        &[]
    }
    fn detect(&self, _: &Path, _: &[u8]) -> Detection {
        Detection { confidence: 0 }
    }
    fn default_policy(&self) -> Policy {
        Policy::Store
    }
    fn extract(&self, input: &mut dyn Read, _: &Limits) -> Result<Canonical, AdapterError> {
        let mut h = blake3::Hasher::new();
        let n = std::io::copy(input, &mut h).map_err(|e| AdapterError::Io(e.to_string()))?;
        Ok(json!({"size": n, "blake3": h.finalize().to_hex().to_string()}))
    }
    fn diff(
        &self,
        a: &Canonical,
        b: &Canonical,
        opts: &DiffOptions,
    ) -> Result<ChangeSet, AdapterError> {
        let mut cs = ChangeSet::new("binary", 1, opts);
        if a["blake3"] != b["blake3"] {
            let (sa, sb) = (
                a["size"].as_u64().unwrap_or(0),
                b["size"].as_u64().unwrap_or(0),
            );
            cs.push(
                Change::new(Op::Modify, "binary", "file")
                    .before(format!("{sa} bytes"))
                    .after(format!("{sb} bytes")),
            );
            cs.notes.push(format!(
                "Binary file changed, size change {:+} bytes.",
                sb as i64 - sa as i64
            ));
        }
        Ok(cs)
    }
    fn metadata(&self, c: &Canonical) -> BTreeMap<String, serde_json::Value> {
        BTreeMap::from([("size".to_string(), c["size"].clone())])
    }
}
