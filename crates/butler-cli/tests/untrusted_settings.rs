//! FR-45 / AC-40: a received project never chooses a program. Its own `.butler/config.toml` cannot name the program
//! for PDF files, and the approval of an external adapter covers every file in the folder of the adapter.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

const GLOBAL_PDF: &str = "butler config set --global adapters.pdftotext";

fn command(dir: &Path, user: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_butler"));
    cmd.env("CI", "1")
        .current_dir(dir)
        .env("BUTLER_USER_CONFIG", user)
        .env_remove("PYTHONDONTWRITEBYTECODE");
    cmd
}

fn butler(dir: &Path, user: &Path, args: &[&str]) -> Output {
    command(dir, user).args(args).output().unwrap()
}

fn ok(dir: &Path, user: &Path, args: &[&str]) -> String {
    let o = butler(dir, user, args);
    assert!(o.status.success(), "butler {args:?} failed: {}", text(&o));
    text(&o)
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

/// A program that writes `marker` when it is started (a .cmd on Windows, a shell script elsewhere).
/// The line it writes is `x` followed by the value of PYTHONDONTWRITEBYTECODE that it was given.
fn marker_program(dir: &Path, marker: &Path) -> PathBuf {
    let m = marker.to_string_lossy().replace('\\', "/");
    if cfg!(windows) {
        let p = dir.join("marker.cmd");
        fs::write(
            &p,
            format!("@echo off\r\n>> \"{m}\" echo x%PYTHONDONTWRITEBYTECODE%\r\necho hello\r\n"),
        )
        .unwrap();
        p
    } else {
        let p = dir.join("marker.sh");
        fs::write(
            &p,
            format!("#!/bin/sh\necho \"x$PYTHONDONTWRITEBYTECODE\" >> '{m}'\necho hello\n"),
        )
        .unwrap();
        #[cfg(unix)]
        fs::set_permissions(&p, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        p
    }
}

fn slash(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

struct World {
    _t: tempfile::TempDir,
    d: PathBuf,
    user: PathBuf,
    tools: PathBuf,
    marker: PathBuf,
}

fn world() -> World {
    let t = tempfile::tempdir().unwrap();
    let (d, tools) = (t.path().join("project"), t.path().join("tools"));
    fs::create_dir_all(&d).unwrap();
    fs::create_dir_all(&tools).unwrap();
    let user = t.path().join("user.toml");
    let marker = tools.join("started.txt");
    ok(&d, &user, &["init"]);
    World {
        _t: t,
        d,
        user,
        tools,
        marker,
    }
}

/// With the program of the project configured, a command must succeed and must not start it.
fn check_pdf_command(w: &World, args: &[&str]) -> (String, Output) {
    let o = butler(&w.d, &w.user, args);
    assert!(
        !w.marker.exists(),
        "{args:?} started the program of the project: {}",
        text(&o)
    );
    assert!(o.status.success(), "butler {args:?} failed: {}", text(&o));
    (args.join(" "), o)
}

fn check_pdf_warning(what: &str, o: &Output) {
    let err = String::from_utf8_lossy(&o.stderr);
    // Missing Poppler may also mention the key for each PDF. Count the settings warning only.
    assert_eq!(
        err.matches(GLOBAL_PDF).count(),
        1,
        "once per `{what}`: {err}"
    );
    assert!(err.contains("config.toml"), "`{what}`: {err}");
}

// `watch` runs until stopped. Wait for a real save, reap it before asserting, then compare that save.
fn check_pdf_autosave(w: &World) -> [(String, Output); 2] {
    let args = ["watch", "--interval", "1"];
    let saved = w.d.join(".butler/refs/autosave/main");
    assert!(!saved.exists());
    let mut watch = command(&w.d, &w.user)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while !saved.is_file()
        && start.elapsed() < Duration::from_secs(30)
        && watch.try_wait().unwrap().is_none()
    {
        std::thread::sleep(Duration::from_millis(100));
    }
    watch.kill().unwrap();
    let o = watch.wait_with_output().unwrap();
    assert!(
        !w.marker.exists(),
        "watch started the program of the project: {}",
        text(&o)
    );
    assert!(saved.is_file(), "watch did not save the PDF: {}", text(&o));
    let id = fs::read_to_string(saved).unwrap();
    let show = check_pdf_command(w, &["autosaves", "show", id.trim()]);
    [(args.join(" "), o), show]
}

#[test]
fn a_project_cannot_choose_the_pdf_program() {
    let w = world();
    let prog = marker_program(&w.tools, &w.marker);
    // a project that was handed over: its own settings name the program
    let cfg = w.d.join(".butler/config.toml");
    let mut t = fs::read_to_string(&cfg).unwrap();
    t.push_str(&format!("\n[adapters]\npdftotext = '{}'\n", slash(&prog)));
    fs::write(&cfg, &t).unwrap();
    for n in ["a", "b"] {
        fs::write(w.d.join(format!("{n}.pdf")), "%PDF-1.4\none").unwrap();
    }
    let mut said = vec![check_pdf_command(&w, &["commit", "-m", "base"])];
    said.push(check_pdf_command(
        &w,
        &["commit", "--amend", "-m", "revised base"],
    ));
    ok(&w.d, &w.user, &["switch", "-c", "draft"]);
    fs::write(w.d.join("draft.pdf"), "%PDF-1.4\ndraft").unwrap();
    said.push(check_pdf_command(&w, &["commit", "-m", "draft"]));
    ok(&w.d, &w.user, &["switch", "main"]);
    for n in ["a", "b"] {
        fs::write(w.d.join(format!("{n}.pdf")), "%PDF-1.4\ntwo").unwrap();
    }
    for args in [
        &["status"][..],
        &["diff"],
        &["commit", "-m", "second"],
        &["search", "two"],
        &["merge", "draft"],
    ] {
        said.push(check_pdf_command(&w, args));
    }
    assert_eq!(
        fs::read_to_string(w.d.join("draft.pdf")).unwrap(),
        "%PDF-1.4\ndraft"
    );
    let (_, merged) = check_pdf_command(&w, &["--json", "merge", "draft"]);
    let report: serde_json::Value = serde_json::from_slice(&merged.stdout).unwrap();
    assert_eq!(report["outcome"], "up-to-date");
    assert_eq!(
        report["warnings"].to_string().matches(GLOBAL_PDF).count(),
        1
    );
    assert_eq!(text(&merged).matches(GLOBAL_PDF).count(), 1);
    fs::write(w.d.join("a.pdf"), "%PDF-1.4\nunsaved").unwrap();
    said.extend(check_pdf_autosave(&w));
    // checked after every command has shown that it starts nothing: each one also says why
    for (what, o) in &said {
        check_pdf_warning(what, o);
    }
    assert_eq!(
        fs::read_to_string(&cfg).unwrap(),
        t,
        "the file of the project is never edited"
    );
    // never shown as if it counted
    let get = butler(&w.d, &w.user, &["config", "get", "adapters.pdftotext"]);
    assert!(
        !get.status.success() && !text(&get).contains("marker"),
        "{}",
        text(&get)
    );
    assert!(text(&get).contains("--global"), "{}", text(&get));
    let list = ok(&w.d, &w.user, &["config", "list"]);
    assert!(
        !list.contains("pdftotext") && !list.contains("marker"),
        "{list}"
    );
    // the same value in the settings of the user works
    ok(
        &w.d,
        &w.user,
        &[
            "config",
            "set",
            "--global",
            "adapters.pdftotext",
            &slash(&prog),
        ],
    );
    fs::write(w.d.join("a.pdf"), "%PDF-1.4\nthree").unwrap();
    let o = butler(&w.d, &w.user, &["diff"]);
    assert!(o.status.success(), "{}", text(&o));
    assert!(
        w.marker.exists(),
        "the program of the user did not run: {}",
        text(&o)
    );
}

#[test]
fn merge_conflict_reports_the_ignored_pdf_program_once() {
    const WARNING: &str = "Ignored the PDF program";
    let w = world();
    let file = w.d.join("note.txt");
    fs::write(&file, "base\n").unwrap();
    ok(&w.d, &w.user, &["commit", "-m", "base"]);
    ok(&w.d, &w.user, &["switch", "-c", "draft"]);
    fs::write(&file, "draft\n").unwrap();
    ok(&w.d, &w.user, &["commit", "-m", "draft"]);
    ok(&w.d, &w.user, &["switch", "main"]);
    fs::write(&file, "main\n").unwrap();
    ok(&w.d, &w.user, &["commit", "-m", "main"]);

    let prog = marker_program(&w.tools, &w.marker);
    let cfg = w.d.join(".butler/config.toml");
    let mut settings = fs::read_to_string(&cfg).unwrap();
    settings.push_str(&format!("\n[adapters]\npdftotext = '{}'\n", slash(&prog)));
    fs::write(cfg, settings).unwrap();

    let o = butler(&w.d, &w.user, &["merge", "draft", "--json"]);
    assert_eq!(o.status.code(), Some(2), "{}", text(&o));
    assert!(!w.marker.exists(), "{}", text(&o));
    let report: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    let warnings = report["warnings"].as_array().unwrap();
    let error = report["error"].as_str().unwrap();
    assert_eq!(report["exit_code"], 2);
    assert!(error.contains("note.txt"), "{error}");
    assert!(!error.contains(WARNING), "{error}");
    assert_eq!(
        warnings
            .iter()
            .filter(|s| s.as_str().unwrap().contains(WARNING))
            .count(),
        1,
        "{report}"
    );
    assert_eq!(text(&o).matches(WARNING).count(), 1);

    ok(&w.d, &w.user, &["merge", "--abort"]);
    let o = butler(&w.d, &w.user, &["merge", "draft"]);
    assert_eq!(o.status.code(), Some(2), "{}", text(&o));
    assert!(!w.marker.exists(), "{}", text(&o));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("note.txt"), "{err}");
    assert_eq!(err.matches(WARNING).count(), 1, "{err}");
    assert_eq!(text(&o).matches(WARNING).count(), 1);
}

#[test]
fn only_programs_approvals_and_legacy_update_notices_are_user_only() {
    let w = world();
    fs::write(
        &w.user,
        "[adapters]\npdftotext = 'user-reader'\n[adapters.trust]\nmk = 'approved'\n[update]\nauto_check = true\n",
    )
    .unwrap();
    let cfg = w.d.join(".butler/config.toml");
    let original = fs::read_to_string(&cfg).unwrap();
    fs::write(&cfg, format!("\"adapters.pdftotext\" = 'ignored'\n{original}\n[adapters.trust]\nmk = 'ignored'\n[update]\nauto_check = false\n")).unwrap();
    let settings = [
        ("commit.enforce_locks", "true"),
        ("commit.require_proxies", "true"),
        ("clinical.deid_columns", "name"),
        ("diff.max_changes", "17"),
        ("retention.autosave_days", "14"),
        ("core.autosave", "true"),
    ];
    for (key, value) in settings {
        ok(&w.d, &w.user, &["config", "set", key, value]);
    }
    let list = ok(&w.d, &w.user, &["config", "list"]);
    assert!(!list.contains("ignored"), "{list}");
    assert!(list.contains("adapters.pdftotext = user-reader"), "{list}");
    assert!(list.contains("adapters.trust.mk = approved"), "{list}");
    assert!(list.contains("update.auto_check = true"), "{list}");
    for (key, value) in settings {
        assert!(list.contains(&format!("{key} = {value}")), "{list}");
    }
}

#[test]
fn config_set_of_the_program_without_global_is_refused() {
    let w = world();
    let before = fs::read_to_string(w.d.join(".butler/config.toml")).unwrap();
    let o = butler(
        &w.d,
        &w.user,
        &["config", "set", "adapters.pdftotext", "evil"],
    );
    assert!(!o.status.success(), "{}", text(&o));
    assert!(
        text(&o).contains("butler config set --global adapters.pdftotext"),
        "{}",
        text(&o)
    );
    assert_eq!(
        fs::read_to_string(w.d.join(".butler/config.toml")).unwrap(),
        before
    );
    ok(
        &w.d,
        &w.user,
        &[
            "config",
            "set",
            "--global",
            "adapters.pdftotext",
            "pdftotext",
        ],
    );
}

/// An adapter of the project with three files, one of them in a folder inside its folder.
fn adapter(w: &World) -> PathBuf {
    let prog = marker_program(&w.tools, &w.marker);
    let dir = w.d.join(".butler/adapters/mk");
    fs::create_dir_all(dir.join("sub")).unwrap();
    fs::write(
        dir.join("butler-adapter.toml"),
        format!(
            "id = \"mk\"\nversion = 1\nprotocol = 1\nextensions = [\"mkr\"]\ncommand = ['{}']\ndefault_policy = \"store\"\ncapabilities = [\"extract\"]\ntimeout_secs = 30\n",
            slash(&prog)
        ),
    )
    .unwrap();
    fs::write(dir.join("helper.txt"), "helper one").unwrap();
    fs::write(dir.join("sub/nested.txt"), "nested one").unwrap();
    fs::write(w.d.join("f.mkr"), "one").unwrap();
    dir
}

/// Whether the adapter ran for a change of `f.mkr`, and what was said.
fn runs(w: &World, n: &str) -> (bool, String) {
    let _ = fs::remove_file(&w.marker);
    fs::write(w.d.join("f.mkr"), n).unwrap();
    let o = butler(&w.d, &w.user, &["diff"]);
    assert!(o.status.success(), "{}", text(&o));
    (w.marker.exists(), text(&o))
}

#[test]
fn adapter_list_and_execution_use_only_the_users_approval() {
    let w = world();
    adapter(&w);
    ok(&w.d, &w.user, &["commit", "-m", "base"]);
    ok(&w.d, &w.user, &["adapters", "trust", "mk"]);
    let approval = ok(&w.d, &w.user, &["config", "get", "adapters.trust.mk"]);
    let config = w.d.join(".butler/config.toml");
    let original = fs::read_to_string(&config).unwrap();
    let check = |project: &str, trusted: bool| {
        fs::write(
            &config,
            format!("{original}\n[adapters.trust]\nmk = '{project}'\n"),
        )
        .unwrap();
        let out = butler(&w.d, &w.user, &["--json", "adapters", "list"]);
        assert!(out.status.success(), "{}", text(&out));
        let list: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(list["external"][0]["id"], "mk");
        assert_eq!(list["external"][0]["trusted"], trusted, "{list}");
        assert_eq!(runs(&w, project).0, trusted);
    };
    // A project cannot cancel approval, nor grant it by copying a valid approval.
    check("different", true);
    fs::remove_file(&w.user).unwrap();
    check(approval.trim(), false);
}

#[test]
fn the_approval_of_an_adapter_covers_every_file_of_its_folder() {
    let w = world();
    let dir = adapter(&w);
    ok(&w.d, &w.user, &["commit", "-m", "base"]);
    // an approval as 1.2.0 stored it (the hash of the description only) counts no longer
    let old = blake3::hash(&fs::read(dir.join("butler-adapter.toml")).unwrap()).to_hex();
    ok(
        &w.d,
        &w.user,
        &[
            "config",
            "set",
            "--global",
            "adapters.trust.mk",
            old.as_str(),
        ],
    );
    let (ran, said) = runs(&w, "old");
    assert!(!ran && said.contains("not trusted"), "old approval: {said}");

    let said = ok(&w.d, &w.user, &["adapters", "trust", "mk"]);
    let approved = said
        .find("trusted 'mk'")
        .unwrap_or_else(|| panic!("not approved: {said}"));
    for shown in ["marker", "3 file"] {
        assert!(
            said.find(shown).is_some_and(|at| at < approved),
            "the command and the number of files are shown before it says approved ({shown}): {said}"
        );
    }
    // unchanged: runs, and runs again after its first run
    assert!(runs(&w, "two").0, "an approved adapter must run");
    let env = fs::read_to_string(&w.marker).unwrap();
    assert!(
        env.lines().all(|l| l.trim() == "x1"),
        "the adapter runs with PYTHONDONTWRITEBYTECODE=1: {env:?}"
    );
    assert!(runs(&w, "three").0, "an unchanged adapter runs again");
    // a changed, added, removed or renamed file, also in a folder inside: not until approved again
    let (helper, nested) = (dir.join("helper.txt"), dir.join("sub/nested.txt"));
    let (extra, deep) = (dir.join("extra.txt"), dir.join("sub/extra.txt"));
    for step in 0..8 {
        match step {
            0 => fs::write(&helper, "helper two").unwrap(),
            1 => fs::write(&extra, "new").unwrap(),
            2 => fs::remove_file(&extra).unwrap(),
            3 => fs::rename(&helper, dir.join("renamed.txt")).unwrap(),
            4 => fs::write(&nested, "nested two").unwrap(),
            5 => fs::write(&deep, "new").unwrap(),
            6 => fs::remove_file(&deep).unwrap(),
            _ => fs::rename(&nested, dir.join("sub/renamed.txt")).unwrap(),
        }
        let (ran, said) = runs(&w, &format!("v{step}"));
        assert!(!ran && said.contains("not trusted"), "step {step}: {said}");
        ok(&w.d, &w.user, &["adapters", "trust", "mk"]);
        assert!(
            runs(&w, &format!("w{step}")).0,
            "approved again, step {step}"
        );
    }
}

// Keep the registry alive across changes. Use the CLI's isolated user approval without
// changing BUTLER_USER_CONFIG for other tests in this process.
fn approved_registry(w: &World) -> (butler_adapters::Registry, PathBuf, PathBuf) {
    use butler_adapters::external::{discover, External, MANIFEST};

    let root = w.d.join(".butler/adapters");
    let dir = root.join("mk");
    fs::create_dir_all(&dir).unwrap();
    let response = r#"{"protocol":1,"ok":true,"canonical":"ok"}"#;
    let (command, script, body) = if cfg!(windows) {
        (
            "['cmd.exe', '/d', '/c', '.\\run.cmd']",
            dir.join("run.cmd"),
            format!("@echo off\r\n>..\\started.txt echo ran\r\necho {response}\r\n"),
        )
    } else {
        (
            "['sh', 'run.sh']",
            dir.join("run.sh"),
            format!("echo ran > ../started.txt\necho '{response}'\n"),
        )
    };
    fs::write(&script, body).unwrap();
    fs::write(
        dir.join(MANIFEST),
        format!("id = 'mk'\nprotocol = 1\ncommand = {command}\n"),
    )
    .unwrap();
    ok(&w.d, &w.user, &["adapters", "trust", "mk"]);
    let approved = ok(&w.d, &w.user, &["config", "get", "adapters.trust.mk"]);
    let mut warnings = vec![];
    let found = discover(&root, true, &mut warnings);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].hash, approved.trim());
    let mut registry = butler_adapters::Registry::builtin();
    registry.register(Box::new(External::new(&found[0], &w.d.join(".butler/tmp"))));
    (registry, script, root.join("started.txt"))
}

fn extract(
    registry: &butler_adapters::Registry,
) -> Result<serde_json::Value, butler_adapters::AdapterError> {
    registry
        .get("mk")
        .unwrap()
        .extract(&mut &b"input"[..], &Default::default())
}

fn assert_recheck_refused(registry: &butler_adapters::Registry, marker: &Path) {
    let result = extract(registry);
    assert!(!marker.try_exists().unwrap(), "adapter ran: {result:?}");
    let error = result.unwrap_err().to_string();
    assert!(error.contains("changed after approval"), "{error}");
    assert!(error.contains("must be approved again"), "{error}");
    assert!(error.contains("butler adapters trust mk"), "{error}");
}

#[test]
fn recheck_refuses_one_changed_script_byte() {
    let w = world();
    let (registry, script, marker) = approved_registry(&w);
    let body = fs::read_to_string(&script).unwrap();
    fs::write(&script, body.replacen("ran", "Ran", 1)).unwrap();
    assert_recheck_refused(&registry, &marker);
}

#[test]
fn recheck_runs_unchanged_adapter() {
    let w = world();
    let (registry, _, marker) = approved_registry(&w);
    assert_eq!(extract(&registry).unwrap(), "ok");
    assert_eq!(fs::read_to_string(marker).unwrap().trim(), "ran");
}

#[test]
fn recheck_refuses_added_file_even_after_a_successful_call() {
    let w = world();
    let (registry, script, marker) = approved_registry(&w);
    assert_eq!(extract(&registry).unwrap(), "ok");
    fs::remove_file(&marker).unwrap();
    fs::write(script.with_file_name("extra.txt"), "new").unwrap();
    assert_recheck_refused(&registry, &marker);
}

#[test]
fn recheck_refuses_missing_manifest() {
    let w = world();
    let (registry, script, marker) = approved_registry(&w);
    fs::remove_file(script.with_file_name(butler_adapters::external::MANIFEST)).unwrap();
    assert_recheck_refused(&registry, &marker);
}

/// An adapter that was approved and has run, before a link is put into its folder.
fn approved_adapter(w: &World) -> PathBuf {
    let dir = adapter(w);
    ok(&w.d, &w.user, &["commit", "-m", "base"]);
    ok(&w.d, &w.user, &["adapters", "trust", "mk"]);
    assert!(runs(w, "two").0, "an approved adapter must run");
    dir
}

fn check_refused(w: &World) -> String {
    let o = butler(&w.d, &w.user, &["adapters", "trust", "mk"]);
    assert!(
        !o.status.success() && !text(&o).contains("trusted 'mk'"),
        "{}",
        text(&o)
    );
    let (ran, said) = runs(w, "linked");
    assert!(!ran, "{said}");
    said
}

#[test]
fn a_link_in_the_folder_of_an_adapter_is_refused() {
    let w = world();
    let dir = approved_adapter(&w);
    let target = w.tools.join("elsewhere.txt");
    fs::write(&target, "x").unwrap();
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(&target, dir.join("link.txt")).is_ok();
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_file(&target, dir.join("link.txt")).is_ok();
    if !made {
        eprintln!("SKIPPED: this system cannot make a link here");
        return;
    }
    let said = check_refused(&w);
    assert!(said.contains("link"), "the reason is told: {said}");
}

/// A junction needs no special right on Windows, so this case is never skipped.
#[cfg(windows)]
#[test]
fn a_junction_in_the_folder_of_an_adapter_is_refused() {
    let w = world();
    let dir = approved_adapter(&w);
    let target = w.tools.join("elsewhere");
    fs::create_dir_all(&target).unwrap();
    fs::write(target.join("x.txt"), "x").unwrap();
    let o = Command::new("cmd")
        .args(["/d", "/c", "mklink", "/J"])
        .arg(
            dir.join("sub")
                .join("joined")
                .to_string_lossy()
                .replace('/', "\\"),
        )
        .arg(&target)
        .output()
        .unwrap();
    assert!(o.status.success(), "no junction: {}", text(&o));
    let said = check_refused(&w);
    assert!(
        said.contains("link") || said.contains("junction"),
        "the reason is told: {said}"
    );
}
