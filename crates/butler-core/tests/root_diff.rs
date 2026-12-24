//! SPEC-004 FR-12: the first version has no parent; `diff_from(Left::Nothing, ..)` shows every file of it as added,
//! with its content read through the adapters. Synthetic data only.
use butler_adapters::Registry;
use butler_core::{DiffOpts, FileDiff, Left, Repo};
use std::io::Write;

fn zipf(parts: &[(&str, String)]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    for (n, d) in parts {
        z.start_file(*n, zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(d.as_bytes()).unwrap();
    }
    z.finish().unwrap().into_inner()
}
const RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="MAIN"/></Relationships>"#;

fn docx() -> Vec<u8> {
    let w = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
    zipf(&[
        ("_rels/.rels", RELS.replace("MAIN", "word/document.xml")),
        ("word/document.xml", format!("<w:document {w}><w:body><w:p><w:r><w:t>Hello paragraph</w:t></w:r></w:p><w:p></w:p><w:p><w:r><w:t>Second paragraph</w:t></w:r></w:p><w:p><w:r><w:t> </w:t></w:r></w:p></w:body></w:document>")),
    ])
}

fn xlsx() -> Vec<u8> {
    let ns = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
    zipf(&[
        ("_rels/.rels", RELS.replace("MAIN", "xl/workbook.xml")),
        ("xl/workbook.xml", format!("<workbook {ns}><sheets><sheet name=\"Data\" sheetId=\"1\" r:id=\"s1\"/></sheets></workbook>")),
        ("xl/_rels/workbook.xml.rels", "<Relationships xmlns=\"x\"><Relationship Id=\"s1\" Type=\"x/worksheet\" Target=\"worksheets/sheet1.xml\"/></Relationships>".into()),
        ("xl/sharedStrings.xml", format!("<sst {ns}><si><t>alpha</t></si></sst>")),
        ("xl/worksheets/sheet1.xml", format!("<worksheet {ns}><sheetData><row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c><c r=\"B1\"><v>42</v></c></row></sheetData></worksheet>")),
    ])
}

fn pptx() -> Vec<u8> {
    let ns = r#"xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
    zipf(&[
        ("_rels/.rels", RELS.replace("MAIN", "ppt/presentation.xml")),
        ("ppt/presentation.xml", format!("<p:presentation {ns}><p:sldIdLst><p:sldId id=\"1\" r:id=\"r1\"/></p:sldIdLst></p:presentation>")),
        ("ppt/_rels/presentation.xml.rels", "<Relationships xmlns=\"x\"><Relationship Id=\"r1\" Type=\"x/slide\" Target=\"slides/slide1.xml\"/></Relationships>".into()),
        ("ppt/slides/slide1.xml", format!("<p:sld {ns}><p:cSld><p:spTree><p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Title\"/><p:nvPr><p:ph type=\"title\"/></p:nvPr></p:nvSpPr><p:txBody><a:p><a:r><a:t>Opening slide</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>")),
    ])
}

fn png() -> Vec<u8> {
    let img = image::RgbImage::from_fn(32, 24, |x, y| image::Rgb([x as u8 * 8, y as u8 * 10, 90]));
    let mut v = std::io::Cursor::new(vec![]);
    img.write_to(&mut v, image::ImageFormat::Png).unwrap();
    v.into_inner()
}

fn opts(previews: bool) -> DiffOpts {
    DiffOpts {
        max_changes: 2000,
        show_recalc: false,
        previews,
    }
}

fn first_version() -> (tempfile::TempDir, Repo, String) {
    let t = tempfile::tempdir().unwrap();
    let (r, _) = Repo::init(t.path()).unwrap();
    let w = |n: &str, b: &[u8]| std::fs::write(t.path().join(n), b).unwrap();
    w("report.docx", &docx());
    w("data.xlsx", &xlsx());
    w("deck.pptx", &pptx());
    w("scan.png", &png());
    w("rows.csv", b"id,name\n1,Ann\n2,Bo\n");
    w("notes.txt", b"first line\nsecond line\n");
    w("settings.json", br#"{"colour":"red","size":3}"#);
    w("blob.dat", &[0u8, 159, 146, 150, 1, 2, 3]);
    w("empty.txt", b"");
    w("nb.ipynb", br#"{"cells":[{"cell_type":"code","source":["x = 1\n","print(x)"],"outputs":[],"execution_count":null,"metadata":{}}],"metadata":{},"nbformat":4,"nbformat_minor":5}"#);
    let id = r.commit("first", false, &[]).unwrap().id;
    (t, r, id)
}

fn of<'a>(files: &'a [FileDiff], p: &str) -> &'a FileDiff {
    files.iter().find(|f| f.path == p).unwrap()
}

#[test]
fn every_file_of_the_first_version_is_added_with_its_content() {
    let (_t, r, id) = first_version();
    let (reg, _) = r.registry().unwrap();
    let files = r
        .diff_from(&reg, Left::Nothing, Some(&id), &[], &opts(true))
        .unwrap();
    assert_eq!(files.len(), 10);
    for f in &files {
        assert_eq!(f.status, "added", "{}", f.path);
        assert!(f.changeset.old.is_none() || f.path == "empty.txt");
        assert!(
            f.changeset
                .changes
                .iter()
                .all(|c| c.op == butler_adapters::Op::Add),
            "{}: {:?}",
            f.path,
            f.changeset.changes
        );
        assert!(!f.changeset.changes.is_empty(), "{}", f.path);
        // an empty paragraph or cell never becomes an empty "+" line
        assert!(
            f.changeset
                .changes
                .iter()
                .all(|c| c.after.as_deref().is_none_or(|a| !a.trim().is_empty())),
            "{}: {:?}",
            f.path,
            f.changeset.changes
        );
        assert!(f.warnings.is_empty(), "{}: {:?}", f.path, f.warnings);
    }
    let after = |p: &str| -> String {
        of(&files, p)
            .changeset
            .changes
            .iter()
            .filter_map(|c| c.after.clone())
            .collect::<Vec<_>>()
            .join("|")
    };
    let kinds = |p: &str, k: &str| {
        of(&files, p)
            .changeset
            .changes
            .iter()
            .filter(|c| c.kind == k)
            .count()
    };
    assert_eq!(of(&files, "report.docx").changeset.adapter, "docx");
    assert!(
        after("report.docx").contains("Hello paragraph")
            && after("report.docx").contains("Second paragraph")
    );
    assert!(kinds("report.docx", "paragraph") >= 1);
    assert_eq!(of(&files, "data.xlsx").changeset.adapter, "xlsx");
    assert!(
        after("data.xlsx").contains("alpha") && after("data.xlsx").contains("42"),
        "{:?}",
        of(&files, "data.xlsx").changeset
    );
    assert_eq!(of(&files, "deck.pptx").changeset.adapter, "pptx");
    assert!(after("deck.pptx").contains("Opening slide"));
    assert_eq!(of(&files, "rows.csv").changeset.adapter, "csv");
    assert!(after("rows.csv").contains("Ann") && after("rows.csv").contains("Bo"));
    assert!(after("notes.txt").contains("second line"));
    assert_eq!(of(&files, "settings.json").changeset.adapter, "json");
    assert!(after("settings.json").contains("red"));
    assert!(
        after("nb.ipynb").contains("print(x)"),
        "{:?}",
        of(&files, "nb.ipynb").changeset
    );
    // pictures: dimensions and a preview of the new picture, no "before"
    let img = of(&files, "scan.png");
    assert_eq!(img.changeset.adapter, "image");
    assert!(
        after("scan.png").starts_with("32x24"),
        "{}",
        after("scan.png")
    );
    let p = img.preview.as_ref().unwrap();
    assert!(
        p.old.is_none()
            && p.new
                .as_deref()
                .unwrap()
                .starts_with("data:image/png;base64,")
    );
    // unknown binary and an empty file: the size only
    assert_eq!(of(&files, "blob.dat").changeset.adapter, "binary");
    assert_eq!(after("blob.dat"), "7 bytes");
    assert_eq!(after("empty.txt"), "0 bytes");
    // and in the HTML view
    let html = butler_core::render_html(&files);
    assert!(html.contains("Hello paragraph") && html.contains("data:image/png;base64,"));
    assert!(!html.contains("alt=\"Before\""));
}

#[test]
fn path_filter_and_errors() {
    let (_t, r, id) = first_version();
    let (reg, _) = r.registry().unwrap();
    let one = r
        .diff_from(
            &reg,
            Left::Nothing,
            Some(&id),
            &["rows.csv".to_string()],
            &opts(false),
        )
        .unwrap();
    assert_eq!(one.len(), 1);
    assert!(r
        .diff_from(&reg, Left::Nothing, None, &[], &opts(false))
        .is_err());
    // an ordinary comparison is unchanged: Left::Rev(None) is HEAD against the folder
    assert!(r
        .diff_from(&reg, Left::Rev(None), None, &[], &opts(false))
        .unwrap()
        .is_empty());
}

#[test]
fn a_corrupt_office_file_shows_its_size_with_a_warning() {
    let t = tempfile::tempdir().unwrap();
    let (r, _) = Repo::init(t.path()).unwrap();
    std::fs::write(t.path().join("bad.docx"), b"PK\x03\x04 broken").unwrap();
    let id = r.commit("first", false, &[]).unwrap().id;
    let files = r
        .diff_from(
            &Registry::builtin(),
            Left::Nothing,
            Some(&id),
            &[],
            &opts(false),
        )
        .unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].status, "added");
    assert_eq!(
        files[0].changeset.changes[0].after.as_deref(),
        Some("11 bytes")
    );
    assert_eq!(files[0].warnings.len(), 1);
}
