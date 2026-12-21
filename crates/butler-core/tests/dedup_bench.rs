//! SPEC §7.3 dedup benchmark: 10 successive saves of a DOCX and an XLSX with small edits.
//! Records stored bytes for whole-file, default CDC and zip-aware chunking. Never fails on the ratio.
//! Run: cargo test -p butler-core --test dedup_bench -- --nocapture
use butler_core::Repo;
use std::io::Write;
use std::path::Path;

fn rnd(seed: u64, len: usize) -> Vec<u8> {
    let mut s = seed | 1;
    (0..len)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s as u8
        })
        .collect()
}

/// Deflated XML text parts plus incompressible media, like a real Office file.
fn package(edit: usize, kind: &str) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    let deflate = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let words = [
        "load", "array", "inverter", "string", "battery", "feeder", "cable", "breaker",
    ];
    let main: String = (0..6000)
        .map(|i| format!("<w:t>{} {} </w:t>", words[(i * 7 + i / 13) % 8], i % 97))
        .collect();
    // a small edit: one word changes per save
    let main = main.replacen("<w:t>load", &format!("<w:t>load{edit}"), 1);
    let name = if kind == "docx" {
        "word/document.xml"
    } else {
        "xl/worksheets/sheet1.xml"
    };
    z.start_file(name, deflate).unwrap();
    z.write_all(main.as_bytes()).unwrap();
    for i in 0..3 {
        z.start_file(format!("media/image{i}.png"), deflate)
            .unwrap();
        z.write_all(&rnd(100 + i, 250_000)).unwrap();
    }
    z.start_file("docProps/core.xml", deflate).unwrap();
    z.write_all(format!("<modified>save {edit}</modified>").as_bytes())
        .unwrap();
    z.finish().unwrap().into_inner()
}

fn dir_bytes(p: &Path) -> u64 {
    std::fs::read_dir(p).map_or(0, |d| {
        d.flatten()
            .map(|e| {
                if e.path().is_dir() {
                    dir_bytes(&e.path())
                } else {
                    e.metadata().map_or(0, |m| m.len())
                }
            })
            .sum()
    })
}

#[test]
fn record_dedup_numbers() {
    println!("\nkind  mode        stored bytes   vs whole-file saves");
    for kind in ["docx", "xlsx"] {
        let mut whole_total = 0u64;
        for chunker in ["whole", "fastcdc", "zip-aware"] {
            let t = tempfile::tempdir().unwrap();
            let (repo, _) = Repo::init(t.path()).unwrap();
            std::fs::write(
                t.path().join(".butlerattributes"),
                format!("*.{kind} chunker={chunker}\n"),
            )
            .unwrap();
            let f = t.path().join(format!("file.{kind}"));
            for edit in 0..10 {
                std::fs::write(&f, package(edit, kind)).unwrap();
                repo.commit(&format!("save {edit}"), false, &[]).unwrap();
            }
            let stored = dir_bytes(&t.path().join(".butler").join("objects"));
            if chunker == "whole" {
                whole_total = stored;
            }
            println!(
                "{kind:5} {chunker:10} {stored:>12}   {:.2}x less",
                whole_total as f64 / stored as f64
            );
        }
    }
}
