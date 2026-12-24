//! SPEC-004 FR-12: new files are read within limits. Counts the work done (bytes read, files given content, cache
//! entries written) instead of timing it. Synthetic data only.
use butler_core::{DiffOpts, Repo, ADDED_BYTES_READ};
use std::sync::atomic::Ordering;

fn opts(max_changes: usize) -> DiffOpts {
    DiffOpts {
        max_changes,
        show_recalc: false,
        previews: false,
    }
}
fn read() -> u64 {
    ADDED_BYTES_READ.load(Ordering::Relaxed)
}

// One test, so that nothing else adds to the byte counter while a stage is measured.
#[test]
fn new_files_are_read_within_limits() {
    let t = tempfile::tempdir().unwrap();
    let (r, _) = Repo::init(t.path()).unwrap();
    let (reg, _) = r.registry().unwrap();
    for i in 0..300 {
        let body: String = (0..30).map(|j| format!("line {j} of file {i}\n")).collect();
        std::fs::write(t.path().join(format!("f{i:03}.txt")), body).unwrap();
    }

    // several files: a short preview each, all together at most max_changes, every file still listed
    let files = r.diff(&reg, None, None, &[], &opts(100)).unwrap();
    assert_eq!(files.len(), 300);
    let with: Vec<_> = files
        .iter()
        .filter(|f| {
            !f.changeset
                .notes
                .iter()
                .any(|n| n.starts_with("Content not shown"))
        })
        .collect();
    let total: usize = files.iter().map(|f| f.changeset.changes.len()).sum();
    // files without content still list their size (one change each)
    assert_eq!(total, 300, "{total}");
    assert_eq!(with.len(), 100, "100 files with content, the rest by size");
    assert!(files
        .iter()
        .all(|f| f.status == "added" && !f.changeset.changes.is_empty()));
    let warned: Vec<_> = files.iter().flat_map(|f| &f.warnings).collect();
    assert_eq!(warned.len(), 1);
    assert!(warned[0].starts_with("200 new files"), "{}", warned[0]);
    // a preview holds at most 20 lines and says it is cut
    let first = &with[0].changeset;
    assert_eq!(first.changes[0].after.as_ref().unwrap().lines().count(), 20);
    assert!(first.truncated && first.notes.iter().any(|n| n.contains("first 20")));
    // nothing went to the extraction cache
    assert!(!t.path().join(".butler/cache/canonical").exists());

    // the same rules for a committed version compared with nothing
    let id = r.commit("first", false, &[]).unwrap().id;
    let before = read();
    let files = r
        .diff_from(&reg, butler_core::Left::Nothing, Some(&id), &[], &opts(100))
        .unwrap();
    assert_eq!(files.len(), 300);
    assert!(read() - before < 8 << 20, "{} bytes read", read() - before);

    // one file alone: up to max_changes lines, read from the start only
    std::fs::write(
        t.path().join("solo.txt"),
        (0..60).map(|n| format!("solo {n}\n")).collect::<String>(),
    )
    .unwrap();
    let one = r
        .diff(&reg, None, None, &["solo.txt".to_string()], &opts(25))
        .unwrap();
    assert_eq!(one.len(), 1);
    assert_eq!(
        one[0].changeset.changes[0]
            .after
            .as_ref()
            .unwrap()
            .lines()
            .count(),
        25
    );

    // a file above 20 MB: only its start is read, whatever its type
    let big: String = (0..700_000)
        .map(|n| format!("row {n} of a very large file\n"))
        .collect();
    assert!(big.len() > 20 << 20);
    std::fs::write(t.path().join("big.txt"), &big).unwrap();
    std::fs::write(
        t.path().join("big.csv"),
        format!(
            "id,name\n{}",
            (0..2_000_000)
                .map(|n| format!("{n},n{n}\n"))
                .collect::<String>()
        ),
    )
    .unwrap();
    std::fs::write(t.path().join("big.dat"), vec![0u8; 21 << 20]).unwrap();
    for (name, rows) in [("big.txt", 25), ("big.csv", 25)] {
        let before = read();
        let f = r
            .diff(&reg, None, None, &[name.to_string()], &opts(rows))
            .unwrap();
        let used = read() - before;
        assert!(used < 2 << 20, "{name}: {used} bytes read");
        let cs = &f[0].changeset;
        assert!(cs.truncated && !cs.changes.is_empty(), "{name}");
        assert_eq!(f[0].status, "added");
    }
    // not text or table: type and size only, nothing read beyond the first 8 KiB
    let before = read();
    let f = r
        .diff(&reg, None, None, &["big.dat".to_string()], &opts(100))
        .unwrap();
    assert!(read() - before <= 16 << 10);
    assert_eq!(
        f[0].changeset.changes[0].after.as_deref(),
        Some("22020096 bytes")
    );
}
