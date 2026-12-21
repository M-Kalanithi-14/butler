//! M4 adapter tests on small generated packages (SPEC §14 M4 A3, A5, A6, A7).
use super::*;
use crate::{docx::Docx, pptx::Pptx, xlsx::Xlsx};
use std::io::Write;

pub fn zipf(parts: &[(String, String)]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    for (n, d) in parts {
        z.start_file(n.as_str(), zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(d.as_bytes()).unwrap();
    }
    z.finish().unwrap().into_inner()
}
fn p(n: &str, d: &str) -> (String, String) {
    (n.to_string(), d.to_string())
}
const ROOT_RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="MAIN"/></Relationships>"#;
const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;

fn ex(a: &dyn FormatAdapter, bytes: &[u8]) -> Canonical {
    a.extract(&mut &bytes[..], &Limits::default()).unwrap()
}
fn diff(a: &dyn FormatAdapter, x: &[u8], y: &[u8]) -> ChangeSet {
    a.diff(&ex(a, x), &ex(a, y), &DiffOptions::default())
        .unwrap()
}

// ---- docx ----
/// blocks: ("H1", text) heading level 1, ("H2", ..), ("P", ..), ("T", "a|b;c|d") table
fn docx(blocks: &[(&str, &str)], modified: &str) -> Vec<u8> {
    let body: String = blocks
        .iter()
        .map(|(k, t)| match *k {
            "T" => {
                let rows: String = t
                    .split(';')
                    .map(|r| format!("<w:tr>{}</w:tr>", r.split('|').map(|c| format!("<w:tc><w:p><w:r><w:t>{c}</w:t></w:r></w:p></w:tc>")).collect::<String>()))
                    .collect();
                format!("<w:tbl>{rows}</w:tbl>")
            }
            k => {
                let style = k.strip_prefix('H').map(|l| format!("<w:pPr><w:pStyle w:val=\"Heading{l}\"/></w:pPr>")).unwrap_or_default();
                // two runs: the text is split so run boundaries must not matter
                let (x, y) = t.split_at(t.len() / 2);
                format!("<w:p {W}>{style}<w:r><w:t xml:space=\"preserve\">{x}</w:t></w:r><w:r><w:t xml:space=\"preserve\">{y}</w:t></w:r></w:p>")
            }
        })
        .collect();
    zipf(&[
        p("_rels/.rels", &ROOT_RELS.replace("MAIN", "word/document.xml")),
        p("word/document.xml", &format!("<w:document {W}><w:body>{body}</w:body></w:document>")),
        p("word/styles.xml", &format!("<w:styles {W}><w:style w:styleId=\"Heading1\"><w:name w:val=\"heading 1\"/></w:style><w:style w:styleId=\"Heading2\"><w:name w:val=\"heading 2\"/></w:style></w:styles>")),
        p("docProps/core.xml", &format!("<cp:coreProperties xmlns:cp=\"c\" xmlns:dc=\"d\" xmlns:dcterms=\"t\"><dc:title>Report</dc:title><dcterms:modified>{modified}</dcterms:modified></cp:coreProperties>")),
    ])
}

#[test]
fn docx_one_word_heading_level_and_table_row() {
    let base = docx(
        &[
            ("H1", "Introduction"),
            ("P", "the PV array is 180 MW in size"),
            ("T", "a|b;c|d"),
        ],
        "t1",
    );
    let word = docx(
        &[
            ("H1", "Introduction"),
            ("P", "the PV array is 185 MW in size"),
            ("T", "a|b;c|d"),
        ],
        "t1",
    );
    let cs = diff(&Docx, &base, &word);
    assert_eq!(cs.changes.len(), 1, "{cs:?}");
    assert_eq!(
        (
            cs.changes[0].op,
            cs.changes[0].kind.as_str(),
            cs.changes[0].locator.as_str()
        ),
        (Op::Modify, "paragraph", "block=2")
    );
    let ins: Vec<_> = cs.changes[0]
        .inline
        .iter()
        .map(|i| (i.op.as_str(), i.text.trim()))
        .collect();
    assert_eq!(ins, [("delete", "180"), ("insert", "185")]);

    let lvl = docx(
        &[
            ("H2", "Introduction"),
            ("P", "the PV array is 180 MW in size"),
            ("T", "a|b;c|d"),
        ],
        "t1",
    );
    let cs = diff(&Docx, &base, &lvl);
    assert_eq!(cs.changes.len(), 1);
    assert_eq!(
        (
            cs.changes[0].kind.as_str(),
            cs.changes[0].before.as_deref(),
            cs.changes[0].after.as_deref()
        ),
        ("heading_level", Some("level 1"), Some("level 2"))
    );

    let heading = docx(
        &[
            ("H1", "Introductions"),
            ("P", "the PV array is 180 MW in size"),
            ("T", "a|b;c|d"),
        ],
        "t1",
    );
    let cs = diff(&Docx, &base, &heading);
    assert_eq!(
        (cs.changes[0].kind.as_str(), cs.changes[0].label.as_deref()),
        ("heading", Some("Heading 1"))
    );

    let row = docx(
        &[
            ("H1", "Introduction"),
            ("P", "the PV array is 180 MW in size"),
            ("T", "a|b;c|d;e|f"),
        ],
        "t1",
    );
    let cs = diff(&Docx, &base, &row);
    assert_eq!(cs.changes.len(), 1);
    assert_eq!(
        (
            cs.changes[0].op,
            cs.changes[0].kind.as_str(),
            cs.changes[0].locator.as_str()
        ),
        (Op::Add, "table_row", "block=3,row=3")
    );
}

#[test]
fn docx_resave_has_no_changes() {
    let a = docx(
        &[("H1", "Intro"), ("P", "same text")],
        "2026-01-01T00:00:00Z",
    );
    let b = docx(
        &[("H1", "Intro"), ("P", "same text")],
        "2026-02-02T09:09:09Z",
    );
    assert_ne!(a, b);
    assert!(diff(&Docx, &a, &b).is_empty());
}

// ---- xlsx ----
fn xlsx(sheets: &[(&str, &str, &str)]) -> Vec<u8> {
    // (sheetId, name, cell xml); shared string 0 = "alpha"
    let ns = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
    let list: String = sheets
        .iter()
        .map(|(id, n, _)| format!("<sheet name=\"{n}\" sheetId=\"{id}\" r:id=\"s{id}\"/>"))
        .collect();
    let rels: String = sheets.iter().map(|(id, ..)| format!("<Relationship Id=\"s{id}\" Type=\"x/worksheet\" Target=\"worksheets/sheet{id}.xml\"/>")).collect();
    let mut parts = vec![
        p("_rels/.rels", &ROOT_RELS.replace("MAIN", "xl/workbook.xml")),
        p(
            "xl/workbook.xml",
            &format!("<workbook {ns}><sheets>{list}</sheets></workbook>"),
        ),
        p(
            "xl/_rels/workbook.xml.rels",
            &format!("<Relationships xmlns=\"x\">{rels}</Relationships>"),
        ),
        p(
            "xl/sharedStrings.xml",
            &format!("<sst {ns}><si><t>alpha</t></si></sst>"),
        ),
    ];
    for (id, _, cells) in sheets {
        parts.push(p(
            &format!("xl/worksheets/sheet{id}.xml"),
            &format!(
                "<worksheet {ns}><sheetData><row r=\"1\">{cells}</row></sheetData></worksheet>"
            ),
        ));
    }
    zipf(&parts)
}

#[test]
fn xlsx_cell_formula_and_recalc() {
    let base = xlsx(&[(
        "1",
        "Sheet1",
        r#"<c r="A1"><v>1</v></c><c r="B4"><v>10</v></c><c r="C1"><f>A1+B4</f><v>11</v></c><c r="D1" t="s"><v>0</v></c>"#,
    )]);
    let edit = xlsx(&[(
        "1",
        "Sheet1",
        r#"<c r="A1"><v>1</v></c><c r="B4"><v>12</v></c><c r="C1"><f>A1+B4</f><v>13</v></c><c r="D1" t="s"><v>0</v></c>"#,
    )]);
    let cs = diff(&Xlsx, &base, &edit);
    assert_eq!(
        cs.changes.len(),
        1,
        "recalculated C1 must be hidden: {cs:?}"
    );
    assert_eq!(
        (
            cs.changes[0].locator.as_str(),
            cs.changes[0].kind.as_str(),
            cs.changes[0].before.as_deref(),
            cs.changes[0].after.as_deref()
        ),
        ("Sheet1!B4", "cell_value", Some("10"), Some("12"))
    );
    assert_eq!(cs.notes.len(), 1);
    let shown = Xlsx
        .diff(
            &ex(&Xlsx, &base),
            &ex(&Xlsx, &edit),
            &DiffOptions {
                show_recalc: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(shown.changes.len(), 2);

    let f = xlsx(&[(
        "1",
        "Sheet1",
        r#"<c r="A1"><v>1</v></c><c r="B4"><v>10</v></c><c r="C1"><f>A1*B4</f><v>10</v></c><c r="D1" t="s"><v>0</v></c>"#,
    )]);
    let cs = diff(&Xlsx, &base, &f);
    assert_eq!(cs.changes.len(), 1);
    assert_eq!(
        (
            cs.changes[0].kind.as_str(),
            cs.changes[0].label.as_deref(),
            cs.changes[0].locator.as_str()
        ),
        ("formula", Some("formula change"), "Sheet1!C1")
    );
}

#[test]
fn xlsx_sheets_add_rename_move() {
    let a = xlsx(&[
        ("1", "A", "<c r=\"A1\"><v>1</v></c>"),
        ("2", "B", "<c r=\"A1\"><v>1</v></c>"),
    ]);
    let b = xlsx(&[
        ("2", "Bee", "<c r=\"A1\"><v>1</v></c>"),
        ("1", "A", "<c r=\"A1\"><v>1</v></c>"),
        ("3", "C", ""),
    ]);
    let cs = diff(&Xlsx, &a, &b);
    let k: Vec<_> = cs.changes.iter().map(|c| (c.op, c.kind.as_str())).collect();
    assert!(
        k.contains(&(Op::Add, "sheet"))
            && k.contains(&(Op::Modify, "sheet_name"))
            && k.contains(&(Op::Move, "sheet")),
        "{k:?}"
    );
}

// ---- pptx ----
fn pptx(slides: &[(&str, &str)]) -> Vec<u8> {
    // (slide id, title)
    let ns = r#"xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
    let ids: String = slides
        .iter()
        .map(|(id, _)| format!("<p:sldId id=\"{id}\" r:id=\"r{id}\"/>"))
        .collect();
    let rels: String = slides
        .iter()
        .map(|(id, _)| {
            format!("<Relationship Id=\"r{id}\" Type=\"x/slide\" Target=\"slides/slide{id}.xml\"/>")
        })
        .collect();
    let mut parts = vec![
        p(
            "_rels/.rels",
            &ROOT_RELS.replace("MAIN", "ppt/presentation.xml"),
        ),
        p(
            "ppt/presentation.xml",
            &format!("<p:presentation {ns}><p:sldIdLst>{ids}</p:sldIdLst></p:presentation>"),
        ),
        p(
            "ppt/_rels/presentation.xml.rels",
            &format!("<Relationships xmlns=\"x\">{rels}</Relationships>"),
        ),
    ];
    for (id, title) in slides {
        parts.push(p(
            &format!("ppt/slides/slide{id}.xml"),
            &format!("<p:sld {ns}><p:cSld><p:spTree><p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Title\"/><p:nvPr><p:ph type=\"title\"/></p:nvPr></p:nvSpPr><p:txBody><a:p><a:r><a:t>{title}</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"),
        ));
    }
    zipf(&parts)
}

#[test]
fn pptx_move_and_title_edit() {
    let five = |order: [&str; 5]| {
        pptx(&order.map(|i| {
            (
                i,
                ["One", "Two", "Three", "Four", "Five"][i.parse::<usize>().unwrap() - 1],
            )
        }))
    };
    let base = five(["1", "2", "3", "4", "5"]);
    let moved = five(["1", "2", "4", "5", "3"]);
    let cs = diff(&Pptx, &base, &moved);
    assert_eq!(cs.changes.len(), 1, "{cs:?}");
    assert_eq!(
        (
            cs.changes[0].op,
            cs.changes[0].locator.as_str(),
            cs.changes[0].label.as_deref()
        ),
        (Op::Move, "slide=3->5", Some("Three"))
    );

    let edit = pptx(&[
        ("1", "One"),
        ("2", "Two"),
        ("3", "Three!"),
        ("4", "Four"),
        ("5", "Five"),
    ]);
    let cs = diff(&Pptx, &base, &edit);
    assert_eq!(cs.changes.len(), 1, "{cs:?}");
    assert_eq!(
        (
            cs.changes[0].op,
            cs.changes[0].kind.as_str(),
            cs.changes[0].locator.as_str()
        ),
        (Op::Modify, "slide_title", "slide=3")
    );
}

// ---- limits ----
#[test]
fn zip_bomb_and_entry_flood_are_refused_fast() {
    let t = std::time::Instant::now();
    let zeros = "\0".repeat(64 << 20);
    let bomb = zipf(&[p("word/document.xml", &zeros)]);
    assert!(
        bomb.len() < 1 << 20,
        "fixture must be small: {}",
        bomb.len()
    );
    let limits = Limits {
        max_uncompressed_bytes: 8 << 20,
        ..Default::default()
    };
    assert!(matches!(
        Docx.extract(&mut &bomb[..], &limits),
        Err(AdapterError::TooLarge(_))
    ));
    let many: Vec<_> = (0..50).map(|i| p(&format!("f{i}"), "x")).collect();
    let flood = zipf(&many);
    let limits = Limits {
        max_zip_entries: 10,
        ..Default::default()
    };
    assert!(matches!(
        Xlsx.extract(&mut &flood[..], &limits),
        Err(AdapterError::TooLarge(_))
    ));
    assert!(t.elapsed().as_secs() < 2, "took {:?}", t.elapsed());
    assert!(Pptx
        .extract(&mut &b"not a zip"[..], &Limits::default())
        .is_err());
}
