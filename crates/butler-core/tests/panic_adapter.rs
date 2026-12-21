//! M3-A4: a panicking adapter does not crash `diff`; the binary view is used with a warning.
use butler_adapters::*;
use butler_core::Repo;
use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

struct Boom;
impl FormatAdapter for Boom {
    fn id(&self) -> &'static str {
        "boom"
    }
    fn version(&self) -> u32 {
        1
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["boom"]
    }
    fn detect(&self, _: &Path, _: &[u8]) -> Detection {
        Detection { confidence: 100 }
    }
    fn default_policy(&self) -> Policy {
        Policy::Store
    }
    fn extract(&self, _: &mut dyn Read, _: &Limits) -> Result<Canonical, AdapterError> {
        panic!("boom");
    }
    fn diff(
        &self,
        _: &Canonical,
        _: &Canonical,
        _: &DiffOptions,
    ) -> Result<ChangeSet, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn metadata(&self, _: &Canonical) -> BTreeMap<String, serde_json::Value> {
        BTreeMap::new()
    }
}

#[test]
fn panic_falls_back_to_binary() {
    let t = tempfile::tempdir().unwrap();
    let (repo, _) = Repo::init(t.path()).unwrap();
    std::fs::write(t.path().join("x.boom"), "one").unwrap();
    repo.commit("base", false, &[]).unwrap();
    std::fs::write(t.path().join("x.boom"), "two!").unwrap();
    let mut reg = Registry::builtin();
    reg.register(Box::new(Boom));
    let d = repo
        .diff(
            &reg,
            None,
            None,
            &[],
            &butler_core::DiffOpts {
                max_changes: 2000,
                show_recalc: false,
                previews: false,
            },
        )
        .unwrap();
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].changeset.adapter, "binary");
    assert_eq!(d[0].changeset.summary.modified, 1);
    assert!(
        d[0].warnings[0].contains("adapter 'boom' failed")
            && d[0].warnings[0].contains("crashed: boom"),
        "{:?}",
        d[0].warnings
    );
}
