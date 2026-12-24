//! SPEC-004 T-6c tests: `butler graph` (FR-16, AC-11).
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn butler(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_butler"))
        .env("CI", "1")
        .current_dir(dir)
        .env(
            "BUTLER_USER_CONFIG",
            std::env::temp_dir().join("butler-test-no-user-config.toml"),
        )
        .args(args)
        .output()
        .unwrap()
}
fn ok(dir: &Path, args: &[&str]) -> String {
    let o = butler(dir, args);
    assert!(
        o.status.success(),
        "butler {args:?} failed: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8(o.stdout).unwrap()
}
fn save(d: &Path, file: &str, msg: &str) {
    fs::write(d.join(file), msg).unwrap();
    ok(d, &["commit", "-m", msg]);
}
/// The AC-10 history: a tag, a branch, a merge, a milestone, one version after it.
pub fn history() -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    ok(d, &["init"]);
    ok(d, &["config", "set", "user.name", "T"]);
    save(d, "a.txt", "base");
    ok(d, &["tag", "v0"]);
    ok(d, &["switch", "-c", "feat"]);
    save(d, "b.txt", "feature work");
    ok(d, &["switch", "main"]);
    save(d, "c.txt", "main work");
    ok(d, &["merge", "feat", "-m", "merge feat"]);
    ok(d, &["milestone", "m1"]);
    save(d, "d.txt", "after merge");
    t
}
fn decode(p: &Path) -> (u32, u32, Vec<u8>) {
    let bytes = fs::read(p).unwrap();
    let img = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).unwrap();
    (img.width(), img.height(), bytes)
}
fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

#[test]
fn ac11_png_in_repo_root_ignored_by_status_and_commit() {
    let t = history();
    let d = t.path();
    let out = ok(d, &["graph", "--no-open"]);
    assert!(out.contains("Drew 5 versions"), "{out}");
    let (w, h, bytes) = decode(&d.join("butler-graph.png"));
    assert_eq!((w, h), (1200, 56 + 32 * 5 + 36));
    assert!(contains(&bytes, b"Software\0Butler"));

    // CI=1 is set by the helper: no viewer even without --no-open, and the run still succeeds.
    ok(d, &["graph"]);

    assert!(!ok(d, &["status"]).contains("butler-graph"));
    fs::write(d.join("e.txt"), "e").unwrap();
    ok(d, &["commit", "-m", "e"]);
    let shown = ok(d, &["show", "HEAD"]);
    assert!(!shown.contains("butler-graph"), "{shown}");
}

#[test]
fn json_is_the_layout_and_matches_the_schema() {
    let t = history();
    let d = t.path();
    let schema: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/schemas/graph.schema.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let v: serde_json::Value =
        serde_json::from_str(&ok(d, &["--json", "graph", "--all-branches"])).unwrap();
    assert!(
        jsonschema::validator_for(&schema).unwrap().is_valid(&v),
        "{v}"
    );
    assert_eq!(v["rows"].as_array().unwrap().len(), 5);
    assert_eq!(v["lane_count"], 2);
    let kinds: Vec<_> = v["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["kind"].as_str().unwrap())
        .collect();
    assert!(kinds.contains(&"open") && kinds.contains(&"close"));
    assert!(
        !d.join("butler-graph.png").exists(),
        "--json writes nothing"
    );
}

#[test]
fn limit_notes_the_omitted_and_theme_changes_the_picture() {
    let t = history();
    let d = t.path();
    let out = ok(
        d,
        &["graph", "--no-open", "--limit", "2", "--out", "light.png"],
    );
    assert!(out.contains("older versions are not shown"), "{out}");
    let (_, h, _) = decode(&d.join("light.png"));
    assert_eq!(h, 56 + 32 * 2 + 36);
    ok(
        d,
        &[
            "graph",
            "--no-open",
            "--limit",
            "2",
            "--theme",
            "dark",
            "--out",
            "dark.png",
        ],
    );
    assert_ne!(
        fs::read(d.join("light.png")).unwrap(),
        fs::read(d.join("dark.png")).unwrap()
    );
}

#[test]
fn will_not_overwrite_a_file_that_is_not_a_butler_graph() {
    let t = history();
    let d = t.path();
    fs::write(d.join("notes.png"), "my own file").unwrap();
    let o = butler(d, &["graph", "--no-open", "--out", "notes.png"]);
    assert!(!o.status.success());
    assert_eq!(fs::read(d.join("notes.png")).unwrap(), b"my own file");
    // Its own earlier output may be replaced, with no temporary file left behind.
    ok(d, &["graph", "--no-open", "--out", "g.png"]);
    ok(d, &["graph", "--no-open", "--out", "g.png"]);
    assert!(!d.join("g.png.tmp").exists());
}

#[test]
fn long_and_unicode_messages_still_draw() {
    let t = history();
    let d = t.path();
    save(d, "f.txt", &"a very long message ".repeat(30));
    save(d, "g.txt", "\u{ba46}\u{c9c0} \u{939}\u{93f}\u{928}\u{94d}\u{926}\u{940} \u{ba24}\u{bae}\u{bbf}\u{bb4}\u{bcd}");
    ok(d, &["graph", "--no-open"]);
    let (w, _, _) = decode(&d.join("butler-graph.png"));
    assert_eq!(w, 1200);
}

#[test]
fn empty_history_is_a_clear_error() {
    let t = tempfile::tempdir().unwrap();
    ok(t.path(), &["init"]);
    let o = butler(t.path(), &["graph", "--no-open"]);
    assert!(!o.status.success());
    assert!(String::from_utf8_lossy(&o.stderr).contains("no versions"));
}

#[test]
fn only_png_names_are_accepted() {
    let t = history();
    let d = t.path();
    for bad in ["x.bat", "x.png.exe", "x", "x.png."] {
        let o = butler(d, &["graph", "--no-open", "--out", bad]);
        assert!(!o.status.success(), "{bad}");
        assert!(String::from_utf8_lossy(&o.stderr).contains(".png"), "{bad}");
        assert!(!d.join(bad).exists(), "{bad} must not be created");
    }
    // Refused before anything is read: an existing file of that name is left alone.
    fs::write(d.join("keep.bat"), "echo hi").unwrap();
    assert!(!butler(d, &["graph", "--no-open", "--out", "keep.bat"])
        .status
        .success());
    assert_eq!(fs::read(d.join("keep.bat")).unwrap(), b"echo hi");
    ok(d, &["graph", "--no-open", "--out", "X.PNG"]);
    assert!(d.join("X.PNG").exists());
}

#[test]
fn control_characters_in_text_do_not_break_the_picture() {
    let t = history();
    let d = t.path();
    ok(d, &["config", "set", "user.name", "Bad\u{2}Name"]);
    save(d, "z.txt", "bell \u{1} and escape \u{1b} and \u{7f}");
    ok(d, &["graph", "--no-open"]);
    let (w, _, _) = decode(&d.join("butler-graph.png"));
    assert_eq!(w, 1200);
}

#[test]
fn hindi_and_tamil_draw_with_the_embedded_fonts() {
    let t = history();
    let d = t.path();
    save(
        d,
        "h.txt",
        "Hindi summary: \u{939}\u{93f}\u{928}\u{94d}\u{926}\u{940}",
    );
    save(d, "t.txt", "\u{ba4}\u{bae}\u{bbf}\u{bb4}\u{bcd}");
    ok(d, &["graph", "--no-open", "--out", "scripts.png"]);
    let (w, h, _) = decode(&d.join("scripts.png"));
    assert_eq!((w, h), (1200, 56 + 32 * 7 + 36));
}

/// 100 versions with different Chinese messages, over 1,000 distinct characters in all. That each character
/// has a glyph is asserted on the typesetter itself (graph_text tests, by glyph id); here the whole command.
#[test]
fn a_hundred_chinese_versions_draw() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    let (r, _) = butler_core::Repo::init(d).unwrap();
    r.config_set("user.name", "T", false).unwrap();
    let mut seen = std::collections::BTreeSet::new();
    for i in 0..100u32 {
        let msg: String = (0..40u32)
            .filter_map(|k| char::from_u32(0x4e00 + (i * 11 + k) % 1100))
            .collect();
        seen.extend(msg.chars());
        fs::write(d.join("f.txt"), &msg).unwrap();
        r.commit(&msg, false, &[]).unwrap();
    }
    assert!(seen.len() > 1000, "{}", seen.len());
    let start = std::time::Instant::now();
    ok(d, &["graph", "--no-open"]);
    eprintln!("100 Chinese versions took {:?}", start.elapsed());
    let (w, h, _) = decode(&d.join("butler-graph.png"));
    assert_eq!((w, h), (1200, 56 + 32 * 100 + 36));
}

/// Hostile text: many distinct characters no font has, emoji, a pile of marks, a very long line, a 1 MB message.
#[test]
fn hostile_messages_finish_fast() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    let (r, _) = butler_core::Repo::init(d).unwrap();
    r.config_set("user.name", "T", false).unwrap();
    let cjk: String = (0..400u32)
        .filter_map(|i| char::from_u32(0x4e00 + i))
        .collect();
    let odd: String = (0..500u32)
        .filter_map(|i| char::from_u32(if i % 2 == 0 { 0xe000 + i } else { 0x378 + i }))
        .collect();
    let emoji = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}\u{200d}\u{1f466} \u{1f600}".repeat(60);
    let marks = format!("a{}", "\u{301}".repeat(2000));
    let indic = "\u{939}\u{93f}\u{928}\u{94d}\u{926}\u{940}".repeat(5000);
    let big = "\u{e9}".repeat(1 << 20);
    for (i, m) in [cjk, odd, emoji, marks, indic, big].iter().enumerate() {
        fs::write(d.join(format!("f{i}.txt")), m).unwrap();
        r.commit(m, false, &[]).unwrap();
    }
    ok(d, &["config", "set", "user.name", &"\u{e000}".repeat(3000)]);
    fs::write(d.join("last.txt"), "x").unwrap();
    r.commit("last", false, &[]).unwrap();
    let start = std::time::Instant::now();
    ok(d, &["graph", "--no-open"]);
    let took = start.elapsed();
    eprintln!("hostile graph took {took:?}");
    assert!(took.as_secs() < 30, "{took:?}");
    let (w, h, _) = decode(&d.join("butler-graph.png"));
    assert_eq!((w, h), (1200, 56 + 32 * 7 + 36));
    if let Some(k) = std::env::var_os("BUTLER_HOSTILE_KEEP") {
        let _ = fs::rename(d, k); // to measure peak memory by hand
    }
}
