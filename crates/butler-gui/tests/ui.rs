//! SPEC-004 FR-12/FR-13: every text key the UI and the tour use exists in all three languages.
use butler_gui::i18n::{catalogue, LANGUAGES};

/// Values of `attr="..."` in a text.
fn attr_values<'a>(text: &'a str, attr: &str) -> Vec<&'a str> {
    let pat = format!("{attr}=\"");
    text.split(&pat)
        .skip(1)
        .filter_map(|r| r.split('"').next())
        .collect()
}

#[test]
fn ui_and_tour_keys_exist_in_every_language() {
    let html = include_str!("../ui/index.html");
    let js = include_str!("../ui/app.js");
    let mut keys: Vec<String> = [
        "data-i18n",
        "data-i18n-title",
        "data-i18n-label",
        "data-i18n-placeholder",
        "data-lw",
    ]
    .iter()
    .flat_map(|a| attr_values(html, a))
    .map(String::from)
    .collect();
    // TOUR_STEPS: `{ key: 'name', view: ...` gives tour.<name>.title and .text.
    let steps = js
        .split("const TOUR_STEPS = [")
        .nth(1)
        .unwrap()
        .split("\n];")
        .next()
        .unwrap();
    let names: Vec<&str> = steps
        .split("key: '")
        .skip(1)
        .filter_map(|r| r.split('\'').next())
        .collect();
    assert!(names.len() >= 16, "tour steps: {names:?}");
    for n in &names {
        keys.push(format!("tour.{n}.title"));
        keys.push(format!("tour.{n}.text"));
    }
    for k in [
        "tour.step",
        "tour.back",
        "tour.next",
        "tour.finish",
        "tour.skip",
        "tour.later",
        "tour.close",
        "tour.label",
        "tour.again",
    ] {
        keys.push(k.into());
    }
    for (code, ..) in LANGUAGES {
        let c = catalogue(code);
        for k in &keys {
            assert!(c.contains_key(k.as_str()), "{code} lacks {k}");
        }
        assert!(
            c["tour.step"].contains("{n}") && c["tour.step"].contains("{m}"),
            "{code} step counter"
        );
    }
}

/// Every request goes through one of four wrappers; no call site sends a request without naming how it is bound to a
/// folder (SPEC-004 review): there is no bare `call(` and `send(` is used only by the wrappers themselves.
#[test]
fn every_request_goes_through_an_operation_object() {
    let js = include_str!("../ui/app.js");
    let bare: Vec<&str> = js
        .lines()
        .filter(|l| {
            let b = l.as_bytes();
            l.match_indices("call(").any(|(i, _)| {
                i == 0
                    || !(b[i - 1] == b'.' || b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_')
            })
        })
        .collect();
    assert!(bare.is_empty(), "bare call( found: {bare:?}");
    assert_eq!(
        js.matches("send(").count(),
        4,
        "send( is for the four wrappers only (plus its definition)"
    );
    assert_eq!(js.matches("invoke('call'").count(), 1);
    for w in ["appCall(", "begin(", "task(", "at("] {
        assert!(js.contains(w), "{w}");
    }
}

/// SPEC-004 FR-30: every visible label of Alfred (button, switch, menu entry, screen title in `index.html`) is named in the
/// guide. `release.ps1` runs this test before it builds. A label that needs no guide text goes in NO_GUIDE_TEXT, with why.
#[test]
fn every_alfred_label_is_named_in_the_guide() {
    const NO_GUIDE_TEXT: &[&str] = &[];
    let html = include_str!("../ui/index.html");
    let en = catalogue("en");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/guide");
    let guide: String = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "md"))
        .map(|p| std::fs::read_to_string(p).unwrap())
        .collect::<String>()
        .replace(['*', '`'], "")
        .to_lowercase();
    let mut missing = vec![];
    for piece in html.split('<').skip(1) {
        let tag = piece.split([' ', '>']).next().unwrap();
        if !["button", "label", "option", "legend", "a", "h1", "h2", "h3"].contains(&tag) {
            continue;
        }
        let head = piece.split('>').next().unwrap();
        for key in attr_values(head, "data-i18n") {
            let text = en[key]
                .replace(['*', '`'], "")
                .trim_end_matches(['.', ':', '\u{2026}'])
                .to_lowercase();
            if !text.contains('{') && !NO_GUIDE_TEXT.contains(&key) && !guide.contains(&text) {
                missing.push(format!("{key}: {}", en[key]));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "labels of Alfred that no guide page names (add a sentence to docs/guide/alfred.md):\n{}",
        missing.join("\n")
    );
}
