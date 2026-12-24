//! AC-17: the guide page "Every command" and the built `butler` must agree in both directions.
//!
//! Rules for `docs/guide/commands.md`: every command has a heading of level 3 or 4 whose text is its full name
//! (`### commit`, `#### branch create`); every option is the first cell of a table row, written with backticks
//! (`` `-m`, `--message` ``). Options that every command has (`--json`, `--repo`, `--help`, `--version`) are described
//! once, under a level-2 heading, and are left out here.
use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;

const GLOBAL: &[&str] = &["--json", "--repo", "--help", "--version", "-h", "-V"];

fn help(path: &[String]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_butler"))
        .args(path)
        .arg("--help")
        .output()
        .expect("run butler");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Name of the option in a line of the Options part of a help text: `-m, --message <TEXT>` gives `-m` and `--message`.
fn option_names(line: &str) -> Vec<String> {
    let t = line.trim_start();
    if !t.starts_with('-') || line.len() - t.len() > 6 {
        return vec![];
    }
    t.split_whitespace()
        .take_while(|w| w.starts_with('-'))
        .map(|w| w.trim_end_matches(',').to_string())
        .collect()
}

/// Every command path of the built program with its options (global ones left out).
fn real() -> BTreeMap<String, BTreeSet<String>> {
    fn walk(path: Vec<String>, out: &mut BTreeMap<String, BTreeSet<String>>) {
        let text = help(&path);
        let (mut section, mut subs, mut opts) = ("", vec![], BTreeSet::new());
        for l in text.lines() {
            if l.ends_with(':') && !l.starts_with(' ') {
                section = if l == "Commands:" {
                    "c"
                } else if l == "Options:" {
                    "o"
                } else {
                    ""
                };
                continue;
            }
            match section {
                "c" => {
                    if let Some(n) = l
                        .strip_prefix("  ")
                        .and_then(|r| r.split_whitespace().next())
                    {
                        if !l.starts_with("   ") && n != "help" {
                            subs.push(n.to_string());
                        }
                    }
                }
                "o" => {
                    for n in option_names(l) {
                        if !GLOBAL.contains(&n.as_str()) {
                            opts.insert(n);
                        }
                    }
                }
                _ => {}
            }
        }
        if !path.is_empty() {
            out.insert(path.join(" "), opts);
        }
        for s in subs {
            let mut p = path.clone();
            p.push(s);
            walk(p, out);
        }
    }
    let mut out = BTreeMap::new();
    walk(vec![], &mut out);
    out
}

/// What the page says: command path to the options in the first cells of its tables.
fn guide(md: &str) -> BTreeMap<String, BTreeSet<String>> {
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut cur: Option<String> = None;
    let mut fence = false;
    for l in md.lines() {
        if l.trim_start().starts_with("```") {
            fence = !fence;
        }
        if fence {
            continue;
        }
        let hashes = l.chars().take_while(|c| *c == '#').count();
        if hashes > 0 && l[hashes..].starts_with(' ') {
            cur = (hashes >= 3).then(|| l[hashes..].trim().to_string());
            if let Some(c) = &cur {
                out.entry(c.clone()).or_default();
            }
            continue;
        }
        if let (Some(c), true) = (&cur, l.starts_with("| `")) {
            let cell = l.trim_start_matches('|').split('|').next().unwrap_or("");
            for tok in cell.split('`').skip(1).step_by(2) {
                for w in tok
                    .split_whitespace()
                    .take_while(|w| w.starts_with('-') && *w != "--")
                {
                    out.get_mut(c)
                        .unwrap()
                        .insert(w.trim_end_matches(',').to_string());
                }
            }
        }
    }
    out
}

#[test]
fn every_command_and_option_is_in_the_guide_and_nothing_else() {
    let md = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/guide/commands.md"
    ))
    .expect("docs/guide/commands.md");
    let (real, guide) = (real(), guide(&md));
    let mut faults = vec![];
    for (cmd, opts) in &real {
        match guide.get(cmd) {
            None => faults.push(format!("command `{cmd}` has no heading in commands.md")),
            Some(g) => {
                for o in opts.difference(g) {
                    faults.push(format!("option {o} of `{cmd}` is not in its table"));
                }
                for o in g.difference(opts) {
                    faults.push(format!(
                        "the guide names option {o} for `{cmd}`, which does not exist"
                    ));
                }
            }
        }
    }
    for cmd in guide.keys() {
        if !real.contains_key(cmd) {
            faults.push(format!(
                "the guide has a heading `{cmd}`, which is not a command"
            ));
        }
    }
    assert!(
        faults.is_empty(),
        "guide and program differ:\n{}",
        faults.join("\n")
    );
}

#[test]
fn the_checker_sees_a_missing_and_an_invented_option() {
    let sample = "### commit\n\n| Option | Meaning |\n| --- | --- |\n| `-m`, `--message` | text |\n| `--invented` | no |\n";
    let g = guide(sample);
    assert!(g["commit"].contains("--invented") && g["commit"].contains("-m"));
    assert!(!g["commit"].contains("--amend"));
    assert!(
        real()["commit"].contains("--amend"),
        "the built butler lists --amend"
    );
    assert!(!real()["commit"].contains("--invented"));
}
