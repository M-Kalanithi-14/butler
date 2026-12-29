//! SPEC-004 FR-12/FR-13: every text key the UI and the tour use exists in all three languages.
use butler_gui::i18n::{catalogue, LANGUAGES};

#[test]
fn clinical_hides_the_whole_free_space_section() {
    let js = include_str!("../ui/app.js");
    assert!(js.contains("$('care-gc').hidden = c.clinical"));
    assert!(include_str!("window/care.mjs").contains("page.isHidden('#care-gc')"));
}

#[test]
fn free_space_result_includes_retention_notes_and_warnings() {
    let js = include_str!("../ui/app.js");
    let run = js
        .split("'care_gc_run'")
        .nth(1)
        .unwrap()
        .split("function careGit")
        .next()
        .unwrap();
    assert!(run.contains("r.retention.note") && run.contains("r.retention.warnings"));
    assert!(
        run.contains("care.gc.details") && run.contains("$('care-gc-result').textContent = msg")
    );
}

#[test]
fn changed_free_space_question_explains_why_it_is_asked_again() {
    let js = include_str!("../ui/app.js");
    let question = js
        .split("while (trial)")
        .nth(1)
        .unwrap()
        .split("'care_gc_run'")
        .next()
        .unwrap();
    assert!(question.contains("care.gc.changed") && question.contains("care.gc.trial"));
}

#[test]
fn research_package_progress_is_in_versions() {
    let html = include_str!("../ui/index.html");
    let versions = html
        .split("<section data-view=\"versions\"")
        .nth(1)
        .unwrap()
        .split("</section>")
        .next()
        .unwrap();
    assert!(versions.contains("id=\"crate-working\"") && versions.contains("role=\"status\""));
    let js = include_str!("../ui/app.js");
    assert!(js.contains("'crate-working'"));
}

#[test]
fn file_list_window_test_expects_the_txt_action() {
    let script = include_str!("window/lists.mjs");
    let actions = script
        .lines()
        .find(|s| {
            s.contains("assert.deepEqual(names(l.ents)")
                && s.contains("Save a copy of this version")
        })
        .unwrap();
    assert!(
        actions.contains("Never save files of this type (*.txt)"),
        "{actions}"
    );
}

#[test]
fn version_list_window_test_includes_the_research_package() {
    let script = include_str!("window/lists.mjs");
    let actions = script
        .lines()
        .find(|s| s.contains("const VERSION ="))
        .unwrap();
    assert!(
        actions.contains(catalogue("en")["care.crate.entry"]),
        "{actions}"
    );
}

#[test]
fn branch_guide_marks_one_actions_button() {
    let script = include_str!("window/guide-pictures.mjs");
    let marks = script
        .lines()
        .find(|s| s.contains("pic('branches',"))
        .unwrap();
    assert_eq!(
        marks
            .matches("#branches li|text=experiment >> button")
            .count(),
        1
    );
    assert!(marks.contains("button[aria-haspopup=menu]"));
}

#[test]
fn managed_updates_offer_the_package_page_in_each_language() {
    for (code, ..) in LANGUAGES {
        let c = catalogue(code);
        assert!(c["update.managed"].contains("{cmd}") && !c["update.managed"].contains("{url}"));
        for key in ["update.package", "update.package_only"] {
            assert!(
                c[key].contains("{v}") && c[key].contains("{url}"),
                "{code}: {key}"
            );
            assert_eq!(c[key].contains("{cmd}"), key == "update.package");
        }
    }
}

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
/// guide. A label that needs no guide text goes in NO_GUIDE_TEXT, with why.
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
