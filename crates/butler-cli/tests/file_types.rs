//! The file type list of the website (`site/file-types.json`) and the built `butler adapters list` must agree in both directions:
//! an extension that the program reads and the list lacks fails, and so does a listed adapter that the program does not have.
use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;

/// adapter id -> extensions, from `butler adapters list` (lines such as `docx     v1 policy=lock   ["docx","docm"]`).
fn program() -> BTreeMap<String, BTreeSet<String>> {
    let dir = std::env::temp_dir().join(format!("butler-file-types-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_butler"))
        .args(["adapters", "list"])
        .current_dir(&dir)
        .env("BUTLER_USER_CONFIG", dir.join("config.toml"))
        .env("CI", "1")
        .output()
        .expect("run butler");
    assert!(out.status.success(), "butler adapters list failed");
    let mut map = BTreeMap::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let (Some(id), Some(at)) = (line.split_whitespace().next(), line.find('[')) else {
            continue;
        };
        let exts: Vec<String> = serde_json::from_str(&line[at..]).expect("extension list");
        map.insert(id.to_string(), exts.into_iter().collect());
    }
    std::fs::remove_dir_all(&dir).ok();
    map
}

/// adapter id -> extensions, from the site list; only entries that name a built-in adapter.
fn site() -> BTreeMap<String, BTreeSet<String>> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../site/file-types.json");
    let list: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("site/file-types.json"))
            .unwrap();
    list.as_array()
        .unwrap()
        .iter()
        .filter_map(|t| {
            let id = t.get("adapter")?.as_str()?.to_string();
            let exts = t["exts"]
                .as_array()?
                .iter()
                .map(|e| e.as_str().unwrap().to_string())
                .collect();
            Some((id, exts))
        })
        .collect()
}

#[test]
fn every_extension_the_program_reads_is_in_the_site_list_and_nothing_else() {
    let (program, site) = (program(), site());
    assert!(
        program.contains_key("docx") && program.contains_key("binary"),
        "unexpected adapters list: {program:?}"
    );
    assert_eq!(
        program, site,
        "site/file-types.json and `butler adapters list` differ (adapter id -> extensions)"
    );
}
