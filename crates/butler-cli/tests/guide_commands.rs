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

/// SPEC-011 NFR-3: every visible command of `butler` is in this table: `alfred:<call>` (an arm of `dispatch` in
/// `butler-gui/src/lib.rs`, or a Tauri command `fn <call>(` in `src-tauri/src/main.rs`, as `update_install`), `planned:<FR of SPEC-011>`, or `out:<reason>`. A new command must be added here.
const PARITY: &[(&str, &str)] = &[
    ("adapters", "out:works on programs, not on files"),
    ("adapters list", "out:works on programs, not on files"),
    ("adapters test", "out:works on programs, not on files"),
    ("adapters trust", "out:works on programs, not on files"),
    ("audit", "out:clinical set-up, owner decides"),
    ("audit verify", "out:clinical set-up, owner decides"),
    ("autosaves", "alfred:autosaves"),
    ("autosaves drop", "alfred:autosave_drop"),
    ("autosaves list", "alfred:autosaves"),
    ("autosaves restore", "alfred:autosave_restore"),
    ("autosaves show", "alfred:autosave_show"),
    ("blame", "alfred:blame"),
    ("branch", "alfred:branches"),
    ("branch create", "alfred:branch_create"),
    ("branch delete", "alfred:branch_delete"),
    ("branch list", "alfred:branches"),
    ("branch rename", "alfred:branch_rename"),
    ("clone", "alfred:clone"),
    ("commit", "alfred:commit"),
    ("config", "alfred:config_get"),
    ("config get", "alfred:config_get"),
    ("config list", "alfred:config_get"),
    ("config set", "alfred:config_set"),
    ("diff", "alfred:diff"),
    ("export", "alfred:care_export_git"),
    ("export git", "alfred:care_export_git"),
    ("export prov", "out:works on commands, not on files"),
    ("export rocrate", "alfred:care_export_crate"),
    ("fsck", "alfred:care_fsck"),
    ("gc", "alfred:care_gc_run"),
    ("graph", "alfred:graph"),
    ("init", "alfred:init"),
    ("install", "out:installs Alfred itself"),
    ("install alfred", "out:installs Alfred itself"),
    ("keys", "out:signing set-up, owner decides"),
    ("keys generate", "out:signing set-up, owner decides"),
    ("keys show", "out:signing set-up, owner decides"),
    ("lock", "alfred:lock"),
    ("locks", "planned:FR-6"),
    ("log", "alfred:timeline"),
    ("merge", "alfred:merge"),
    ("milestone", "alfred:name_version"),
    ("pick", "alfred:pick"),
    ("profile", "out:clinical set-up, owner decides"),
    ("profile show", "out:clinical set-up, owner decides"),
    ("pull", "alfred:pull"),
    ("push", "alfred:push"),
    ("recover", "alfred:recover"),
    ("remote", "alfred:remote_list"),
    ("remote add", "alfred:remote_add"),
    ("remote list", "alfred:remote_list"),
    ("remote remove", "alfred:remote_remove"),
    ("rerun", "out:works on commands, not on files"),
    ("resolve", "alfred:resolve"),
    ("restore", "alfred:restore"),
    ("revert", "alfred:revert"),
    ("review", "alfred:reviews"),
    ("review approve", "alfred:review"),
    ("review comment", "alfred:review"),
    ("review list", "alfred:reviews"),
    ("review request", "alfred:review"),
    ("run", "out:works on commands, not on files"),
    ("search", "alfred:search"),
    ("shell", "alfred:shell_status"),
    ("shell install", "alfred:shell_install"),
    ("shell status", "alfred:shell_status"),
    ("shell uninstall", "alfred:shell_uninstall"),
    ("show", "alfred:show"),
    ("squash-autosave", "alfred:autosave_save_version"),
    ("stash", "alfred:stash_list"),
    ("stash drop", "alfred:stash_drop"),
    ("stash list", "alfred:stash_list"),
    ("stash pop", "alfred:stash_pop"),
    ("stash push", "alfred:stash_push"),
    ("status", "alfred:status"),
    ("switch", "alfred:switch"),
    ("tag", "alfred:name_version"),
    ("unlock", "alfred:unlock"),
    ("update", "alfred:update_install"),
    ("verify", "out:signing set-up, owner decides"),
    ("watch", "alfred:autosave_set"),
    ("whoami", "alfred:config_get"),
];

/// Faults of `table` against the commands `real` and the text `dispatch` of Alfred's calls and the text `tauri` of its Tauri commands.
fn parity_faults(
    table: &[(&str, &str)],
    real: &BTreeMap<String, BTreeSet<String>>,
    dispatch: &str,
    tauri: &str,
) -> Vec<String> {
    let mut faults = vec![];
    for cmd in real.keys() {
        match table.iter().filter(|(c, _)| c == cmd).count() {
            1 => {}
            0 => faults.push(format!("command `{cmd}` has no entry in PARITY")),
            _ => faults.push(format!("command `{cmd}` has two entries in PARITY")),
        }
    }
    for (cmd, how) in table {
        if !real.contains_key(*cmd) {
            faults.push(format!("PARITY has `{cmd}`, which is not a command"));
        }
        match how.split_once(':') {
            Some(("alfred", call))
                if !dispatch.contains(&format!("\"{call}\" =>"))
                    && !tauri.contains(&format!("fn {call}(")) =>
            {
                faults.push(format!("`{cmd}`: Alfred has no call `{call}`"))
            }
            Some(("planned", fr)) if !fr.starts_with("FR-") => {
                faults.push(format!("`{cmd}`: `{fr}` is not an FR"))
            }
            Some(("out", "")) => faults.push(format!("`{cmd}`: no reason")),
            Some(("alfred" | "planned" | "out", _)) => {}
            _ => faults.push(format!(
                "`{cmd}`: entry `{how}` is not alfred:, planned: or out:"
            )),
        }
    }
    faults
}

#[test]
fn every_command_is_in_the_alfred_parity_table() {
    let read = |p: &str| {
        std::fs::read_to_string(format!("{}/../butler-gui/{p}", env!("CARGO_MANIFEST_DIR")))
            .expect(p)
            .replace('\r', "") // a Windows checkout can have CRLF line ends
    };
    let lib = read("src/lib.rs");
    let start = lib.find("fn dispatch(").expect("fn dispatch");
    let dispatch = &lib[start..start + lib[start..].find("\n}\n").expect("end of dispatch")];
    let faults = parity_faults(PARITY, &real(), dispatch, &read("src-tauri/src/main.rs"));
    assert!(faults.is_empty(), "parity table:\n{}", faults.join("\n"));
}

#[test]
fn the_parity_check_sees_a_missing_extra_and_wrong_entry() {
    let real = real();
    let gui = "\"commit\" => {}";
    let faults = |t: &[(&str, &str)], d: &str, m: &str| parity_faults(t, &real, d, m).join("\n");
    let without: Vec<_> = PARITY
        .iter()
        .copied()
        .filter(|(c, _)| *c != "tag")
        .collect();
    assert!(faults(&without, "", "").contains("`tag` has no entry"));
    assert!(faults(&[("gone", "out:x")], gui, "").contains("`gone`, which is not"));
    assert!(faults(&[("commit", "alfred:nope")], gui, "").contains("no call `nope`"));
    let twice = [("tag", "planned:FR-2"), ("tag", "planned:FR-2")];
    assert!(faults(&twice, gui, "").contains("`tag` has two entries"));
    // a call that is only an arm outside `dispatch`, or only a function of the Tauri side, counts only as the latter
    let other = [("commit", "alfred:save")];
    assert!(faults(&other, gui, "").contains("no call `save`"));
    assert!(!faults(&[("commit", "alfred:go")], gui, "async fn go(x)").contains("no call"));
}
