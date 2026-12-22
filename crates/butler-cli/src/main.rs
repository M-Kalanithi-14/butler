//! Binary `butler` (SPEC §13).
use butler_adapters::{Limits, Registry};
use butler_core::{DiffOpts, FileDiff, Repo};
use butler_types::Error;
use clap::{Parser, Subcommand};
use serde_json::{json, Value};
use std::path::PathBuf;

mod update;

#[derive(Parser)]
#[command(
    name = "butler",
    version,
    about = "One version history for every file in a project"
)]
struct Cli {
    /// Print one JSON document on stdout instead of text.
    #[arg(long, global = true)]
    json: bool,
    /// Repository folder (default: search upward from the current folder).
    #[arg(long, global = true)]
    repo: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum AdaptersCmd {
    /// List the format adapters.
    List,
    /// Run detection and extraction on one file. Example: butler adapters test data.csv
    Test { file: PathBuf },
    /// Approve a repository adapter so it may run. Example: butler adapters trust ifc
    Trust { id: String },
}

#[derive(Subcommand)]
enum ConfigCmd {
    /// Print one value.
    Get { key: String },
    /// Set a value in the repository, or in the user config with --global.
    Set {
        key: String,
        value: String,
        #[arg(long)]
        global: bool,
    },
    /// Print all values.
    List,
}

#[derive(Subcommand)]
enum Cmd {
    /// Make a repository. Example: butler init my-project
    Init { path: Option<PathBuf> },
    /// Save all changes as one version. Example: butler commit -m "first draft"
    Commit {
        #[arg(short, long)]
        message: String,
        /// Commit even when nothing changed.
        #[arg(long)]
        allow_empty: bool,
        /// Commit every change (the default when no paths are given).
        #[arg(long, conflicts_with = "paths")]
        all: bool,
        /// Commit even when an export proxy is missing or stale (see commit.require_proxies).
        #[arg(long)]
        allow_stale_proxy: bool,
        /// Why the change was made, 10 characters at least. Needed in the clinical profile.
        #[arg(long)]
        reason: Option<String>,
        /// Commit although the de-identification check fired; the justification goes in the audit log.
        #[arg(long)]
        deid_override: Option<String>,
        /// Commit only these files or folders; other changes stay. Example: butler commit -m "fix" notes.md
        paths: Vec<String>,
    },
    /// Show what changed, in a way that fits the file type. Example: butler diff HEAD~1 HEAD -- thesis.docx
    Diff {
        /// Up to two versions: `a` alone compares with the working folder; none compares HEAD with it.
        revs: Vec<String>,
        /// Only these paths.
        #[arg(last = true)]
        paths: Vec<String>,
        /// text, json (one JSON object per file) or html (not available yet)
        #[arg(long, default_value = "text")]
        format: String,
        /// Only count changes.
        #[arg(long)]
        stat: bool,
        #[arg(long, default_value_t = 2000)]
        max_changes: usize,
        /// Show spreadsheet values that Excel only recalculated.
        #[arg(long)]
        show_recalc: bool,
    },
    /// List adapters or test one file. Example: butler adapters list
    Adapters {
        #[command(subcommand)]
        action: AdaptersCmd,
    },
    /// Check for a newer Butler and install it. Example: butler update --check
    Update {
        /// Only report whether a newer version exists.
        #[arg(long)]
        check: bool,
        /// Install without asking.
        #[arg(long)]
        yes: bool,
    },
    /// Show changed files. Example: butler status
    Status {
        /// Also list ignored files.
        #[arg(long)]
        ignored: bool,
    },
    /// Read or change settings. Example: butler config set user.name "Asha"
    Config {
        #[command(subcommand)]
        action: ConfigCmd,
    },
    /// Show history, newest first. Example: butler log -n 5
    Log {
        #[arg(long)]
        path: Option<String>,
        #[arg(short = 'n', long)]
        limit: Option<usize>,
        /// Draw the branches and merges. Example: butler log --graph --all
        #[arg(long)]
        graph: bool,
        /// With --graph: every branch, not only the current one.
        #[arg(long)]
        all: bool,
    },
    /// Make, list, rename or delete branches. Example: butler branch create draft-2
    Branch {
        #[command(subcommand)]
        action: Option<BranchCmd>,
    },
    /// Change branch. Example: butler switch draft-2
    Switch {
        name: String,
        /// Make the branch first.
        #[arg(short = 'c', long)]
        create: bool,
        /// Take uncommitted changes along when they do not clash.
        #[arg(long)]
        carry: bool,
    },
    /// Bring another branch into this one. Example: butler merge draft-2
    Merge {
        /// Branch (or version) to bring in.
        branch: Option<String>,
        /// Undo a merge that stopped on conflicts.
        #[arg(long, conflicts_with = "branch")]
        abort: bool,
        #[arg(short, long)]
        message: Option<String>,
    },
    /// Mark one conflict as fixed. Example: butler resolve report.docx
    Resolve { path: String },
    /// Name an important version. Example: butler milestone v1-submitted -m "sent to journal"
    Milestone {
        name: Option<String>,
        #[arg(short, long)]
        message: Option<String>,
        /// Version to mark (default HEAD).
        #[arg(long)]
        rev: Option<String>,
        /// Delete the milestone.
        #[arg(short, long)]
        delete: bool,
    },
    /// Give a version a plain name. Example: butler tag draft-final
    Tag {
        name: Option<String>,
        #[arg(short, long)]
        message: Option<String>,
        #[arg(long)]
        rev: Option<String>,
        #[arg(short, long)]
        delete: bool,
    },
    /// Add, list or remove remote folders. Example: butler remote add backup D:\\backup
    Remote {
        #[command(subcommand)]
        action: RemoteCmd,
    },
    /// Send your versions to a remote folder. Example: butler push
    Push {
        remote: Option<String>,
        branch: Option<String>,
    },
    /// Get other devices' versions from a remote folder. Example: butler pull
    Pull { remote: Option<String> },
    /// Copy a remote folder into a new repository. Example: butler clone D:\\backup my-copy
    Clone { folder: PathBuf, dest: PathBuf },
    /// Claim a file so nobody else edits it. Advisory on cloud folders. Example: butler lock report.docx
    Lock {
        path: String,
        #[arg(short, long, default_value = "")]
        note: String,
    },
    /// Release a lock. Example: butler unlock report.docx
    Unlock {
        path: String,
        /// Release another person's lock; this is logged.
        #[arg(long)]
        force: bool,
    },
    /// List locks, local and remote.
    Locks,
    /// Show your name, email and device id.
    Whoami,
    /// Pack loose objects and drop old unreachable ones. Example: butler gc --dry-run
    Gc {
        #[arg(long)]
        dry_run: bool,
    },
    /// Make and show your signing key. Example: butler keys generate
    Keys {
        #[command(subcommand)]
        action: KeysCmd,
    },
    /// Check the signatures of a version and of its reviews. Example: butler verify draft-1
    Verify { rev: Option<String> },
    /// Ask for, give and list reviews of a milestone. Example: butler review approve draft-1 -m "OK"
    Review {
        #[command(subcommand)]
        action: ReviewCmd,
    },
    /// Check the audit log of the clinical profile. Example: butler audit verify
    Audit {
        #[command(subcommand)]
        action: AuditCmd,
    },
    /// Show the active profile and what it does. Example: butler profile show
    Profile {
        #[command(subcommand)]
        action: ProfileCmd,
    },
    /// Save your work on a hidden branch while you edit. Example: butler watch --interval 60
    Watch {
        /// Seconds without edits before a save.
        #[arg(long, default_value_t = 60)]
        interval: u64,
    },
    /// Turn autosaves into one normal commit. Example: butler squash-autosave --to draft-1
    SquashAutosave {
        /// Also make a milestone with this name.
        #[arg(long)]
        to: Option<String>,
        #[arg(short, long)]
        message: Option<String>,
    },
    /// Run a command and save what it made, with a record of how. Example: butler run --input data.csv -- python make_fig.py
    Run {
        /// A file or folder the command reads (repeat for more).
        #[arg(long = "input")]
        inputs: Vec<String>,
        /// An output to record even when unchanged (changed files are found on their own).
        #[arg(long = "output")]
        outputs: Vec<String>,
        #[arg(short, long)]
        message: Option<String>,
        /// Run through the system shell.
        #[arg(long)]
        shell: bool,
        #[arg(last = true, required = true)]
        command: Vec<String>,
    },
    /// Run a recorded command again and compare the outputs. Example: butler rerun HEAD
    Rerun { rev: Option<String> },
    /// Export for papers and archives. Example: butler export rocrate HEAD --to crate
    Export {
        #[command(subcommand)]
        what: ExportCmd,
    },
    /// Show one version and its changed files. Example: butler show HEAD~1
    Show { rev: Option<String> },
    /// Get files back from a version. Example: butler restore report.docx --rev HEAD~2
    Restore {
        paths: Vec<String>,
        #[arg(long)]
        rev: Option<String>,
        /// Write a copy here and leave the working folder alone.
        #[arg(long)]
        to: Option<PathBuf>,
        #[arg(long)]
        force: bool,
    },
    /// Check the repository. Example: butler fsck --full
    Fsck {
        #[arg(long)]
        full: bool,
    },
}

#[derive(Subcommand)]
enum KeysCmd {
    /// Make a new signing key (it is not replaced if one exists).
    Generate,
    /// Print the public key.
    Show,
}

#[derive(Subcommand)]
enum ReviewCmd {
    /// Ask a supervisor to review a milestone or version.
    Request {
        rev: String,
        #[arg(short, long, default_value = "")]
        message: String,
    },
    /// Approve a milestone or version.
    Approve {
        rev: String,
        #[arg(short, long, default_value = "")]
        message: String,
    },
    /// Comment; with --changes, ask for changes.
    Comment {
        rev: String,
        #[arg(short, long)]
        message: String,
        #[arg(long)]
        changes: bool,
        /// File the comment is about.
        #[arg(long)]
        path: Option<String>,
        /// Place in the file, for example `p=3` or `Sheet1!B4`.
        #[arg(long)]
        locator: Option<String>,
    },
    /// List reviews, of one version or of all.
    List { rev: Option<String> },
}

#[derive(Subcommand)]
enum AuditCmd {
    /// Check that no line of the audit log was changed, removed or added.
    Verify,
}

#[derive(Subcommand)]
enum ProfileCmd {
    Show,
}

#[derive(Subcommand)]
enum ExportCmd {
    /// W3C PROV-O for the recorded runs up to a version.
    Prov {
        rev: Option<String>,
        /// jsonld or ttl
        #[arg(long, default_value = "jsonld")]
        format: String,
    },
    /// A Git repository with the same commits, branches and tags. Large files become Git LFS pointers.
    Git {
        dest: PathBuf,
        /// Bytes above which a file goes to LFS (default: export.lfs_threshold, else 1 MiB).
        #[arg(long)]
        lfs_threshold: Option<u64>,
    },
    /// A folder with the files of a version and ro-crate-metadata.json.
    Rocrate {
        rev: Option<String>,
        #[arg(long)]
        to: PathBuf,
    },
}

#[derive(Subcommand)]
enum RemoteCmd {
    /// Add a remote folder.
    Add { name: String, folder: PathBuf },
    /// List remotes.
    List,
    /// Forget a remote (the folder is not touched).
    Remove { name: String },
}

#[derive(Subcommand)]
enum BranchCmd {
    /// List branches.
    List,
    /// Make a branch at HEAD (or --rev).
    Create {
        name: String,
        #[arg(long)]
        rev: Option<String>,
    },
    /// Delete a branch.
    Delete {
        name: String,
        #[arg(long)]
        force: bool,
    },
    /// Rename a branch.
    Rename { old: String, new: String },
}

fn date(t: i64, tz: i16) -> String {
    let secs = t + tz as i64 * 60;
    let (d, s) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    // Civil-from-days (Howard Hinnant).
    let z = d + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    let sign = if tz < 0 { '-' } else { '+' };
    format!(
        "{y:04}-{m:02}-{day:02} {:02}:{:02} {sign}{:02}{:02}",
        s / 3600,
        s % 3600 / 60,
        tz.abs() / 60,
        tz.abs() % 60
    )
}

fn render_text(files: &[FileDiff], stat: bool, color: bool) -> String {
    let paint = |code: &str, s: String| {
        if color {
            format!("\x1b[{code}m{s}\x1b[0m")
        } else {
            s
        }
    };
    let changes = |c: &butler_adapters::ChangeSet, ind: &str, out: &mut Vec<String>| {
        for ch in &c.changes {
            let sym = match ch.op {
                butler_adapters::Op::Add => paint("32", "+".into()),
                butler_adapters::Op::Remove => paint("31", "-".into()),
                butler_adapters::Op::Modify => paint("33", "~".into()),
                butler_adapters::Op::Move => ">".into(),
            };
            out.push(format!("{ind}{sym} {} [{}]", ch.locator, ch.kind));
            let show = |p: &str, t: &Option<String>, col: &str, out: &mut Vec<String>| {
                for l in t.as_deref().unwrap_or("").lines().take(5) {
                    out.push(paint(
                        col,
                        format!("{ind}    {p} {}", l.chars().take(200).collect::<String>()),
                    ));
                }
            };
            show("-", &ch.before, "31", out);
            show("+", &ch.after, "32", out);
        }
    };
    let mut out = vec![];
    for f in files {
        let c = &f.changeset;
        if stat {
            let s = &c.summary;
            out.push(format!(
                "{} | {} {} (+{} -{} ~{} >{})",
                f.path, f.status, c.adapter, s.added, s.removed, s.modified, s.moved
            ));
            continue;
        }
        out.push(paint(
            "1",
            format!("{} {} ({})", f.status, f.path, c.adapter),
        ));
        if matches!(f.status, "modified" | "touched") && c.changes.is_empty() {
            out.push("  no meaningful changes".into());
        }
        changes(c, "  ", &mut out);
        for n in &c.notes {
            out.push(format!("  note: {n}"));
        }
        if c.truncated {
            out.push(format!(
                "  ... more changes not shown (limit {}); use --max-changes",
                c.changes.len()
            ));
        }
        for p in &f.via_proxy {
            out.push(paint(
                "1",
                format!("  via proxy: {} ({})", p.path, p.adapter),
            ));
            changes(p, "    ", &mut out);
        }
    }
    out.join("\n")
}

fn repo(cli: &Cli) -> Result<Repo, Error> {
    Repo::discover(cli.repo.as_deref().unwrap_or(std::path::Path::new(".")))
}

fn commit_json(id: &butler_types::ObjectId, c: &butler_types::Commit) -> Value {
    json!({"id": id.to_hex(), "parents": c.parents.iter().map(|p| p.to_hex()).collect::<Vec<_>>(),
           "author": c.author.name, "time": c.time, "tz_offset_min": c.tz_offset_min,
           "date": date(c.time, c.tz_offset_min), "message": c.message})
}

fn run(cli: &Cli) -> Result<(Value, String, Vec<String>), Error> {
    let mut warnings = vec![];
    let (v, text) = match &cli.cmd {
        Cmd::Init { path } => {
            let p = path
                .clone()
                .or_else(|| cli.repo.clone())
                .unwrap_or_else(|| ".".into());
            let (r, w) = Repo::init(&p)?;
            warnings = w;
            (
                json!({"root": r.root.display().to_string(), "branch": "main", "device_id": r.config.core.device_id}),
                format!("Made a repository in {}", r.root.display()),
            )
        }
        Cmd::Commit {
            message,
            allow_empty,
            paths,
            allow_stale_proxy,
            reason,
            deid_override,
            ..
        } => {
            let r = repo(cli)?;
            let res = r.commit_with(
                message,
                *allow_empty,
                paths,
                *allow_stale_proxy,
                reason.as_deref(),
                deid_override.as_deref(),
            )?;
            warnings = res.warnings.clone();
            let text = format!(
                "[{}] {} files, {} new objects",
                &res.id[..12],
                res.files,
                res.new_objects
            );
            (serde_json::to_value(&res).unwrap_or_default(), text)
        }
        Cmd::Diff {
            revs,
            paths,
            format,
            stat,
            max_changes,
            show_recalc,
        } => {
            if revs.len() > 2 {
                return Err(Error::User("give at most two versions to compare".into()));
            }
            let r = repo(cli)?;
            let (reg, w) = r.registry()?;
            warnings.extend(w);
            let o = DiffOpts {
                max_changes: *max_changes,
                show_recalc: *show_recalc
                    || r.config_get("diff.show_recalc")?.as_deref() == Some("true"),
                previews: format == "html",
            };
            let files = r.diff(
                &reg,
                revs.first().map(String::as_str),
                revs.get(1).map(String::as_str),
                paths,
                &o,
            )?;
            for f in &files {
                warnings.extend(f.warnings.clone());
            }
            match format.as_str() {
                "text" => (
                    json!({"files": files}),
                    render_text(
                        &files,
                        *stat,
                        std::io::IsTerminal::is_terminal(&std::io::stdout())
                            && std::env::var_os("NO_COLOR").is_none(),
                    ),
                ),
                "json" => {
                    let nd = files
                        .iter()
                        .map(|f| {
                            let mut v = serde_json::to_value(&f.changeset).unwrap_or_default();
                            if !f.via_proxy.is_empty() {
                                v["via_proxy"] = json!(f.via_proxy);
                            }
                            v.to_string()
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    if !cli.json {
                        if !nd.is_empty() {
                            println!("{nd}");
                        }
                        for w in &warnings {
                            eprintln!("warning: {w}");
                        }
                        std::process::exit(0);
                    }
                    (json!({"files": files}), String::new())
                }
                "html" => {
                    println!("{}", butler_core::render_html(&files));
                    for w in &warnings {
                        eprintln!("warning: {w}");
                    }
                    std::process::exit(0);
                }
                o => {
                    return Err(Error::User(format!(
                        "unknown format '{o}'; use text, json or html"
                    )))
                }
            }
        }
        Cmd::Adapters { action } => {
            let repo_opt = repo(cli).ok();
            let (reg, w) = match &repo_opt {
                Some(r) => r.registry()?,
                None => (Registry::builtin(), vec![]),
            };
            warnings.extend(w);
            match action {
                AdaptersCmd::Trust { id } => {
                    let r = repo_opt
                        .as_ref()
                        .ok_or_else(|| Error::User("run this inside a Butler repository".into()))?;
                    let m = r.trust_adapter(id)?;
                    (json!({"trusted": id}), m)
                }
                AdaptersCmd::List => {
                    let rows: Vec<Value> = reg.list().map(|a| json!({"id": a.id(), "version": a.version(), "extensions": a.extensions(), "policy": format!("{:?}", a.default_policy()).to_lowercase()})).collect();
                    let text = rows
                        .iter()
                        .map(|r| {
                            format!(
                                "{:<8} v{} policy={:<6} {}",
                                r["id"].as_str().unwrap_or(""),
                                r["version"],
                                r["policy"].as_str().unwrap_or(""),
                                r["extensions"]
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    let ext = repo_opt
                        .as_ref()
                        .map(|r| r.external_info())
                        .unwrap_or_default();
                    let extra = ext
                        .iter()
                        .map(|e| {
                            format!(
                                "{:<8} external ({}) {}",
                                e.id,
                                e.source,
                                if e.trusted {
                                    "trusted"
                                } else {
                                    "NOT trusted: run butler adapters trust"
                                }
                            )
                        })
                        .collect::<Vec<_>>();
                    (
                        json!({"adapters": rows, "external": ext}),
                        [vec![text], extra].concat().join("\n"),
                    )
                }
                AdaptersCmd::Test { file } => {
                    let bytes = std::fs::read(file).map_err(|e| Error::io(file, e))?;
                    let head = &bytes[..bytes.len().min(8192)];
                    let a = reg.select(file, head, None);
                    let detect: Vec<Value> = reg.list().map(|x| json!({"adapter": x.id(), "confidence": x.detect(file, head).confidence})).collect();
                    let canon =
                        butler_adapters::guarded(|| a.extract(&mut &bytes[..], &Limits::default()));
                    match canon {
                        Ok(c) => {
                            let meta = a.metadata(&c);
                            (
                                json!({"selected": a.id(), "detect": detect, "metadata": meta}),
                                format!("selected: {}\nmetadata: {}", a.id(), json!(meta)),
                            )
                        }
                        Err(e) => {
                            return Err(Error::User(format!(
                                "adapter '{}' cannot read {}: {e}; the binary view is used instead",
                                a.id(),
                                file.display()
                            )))
                        }
                    }
                }
            }
        }
        Cmd::Status { ignored } => {
            let r = repo(cli)?;
            let st = r.status(*ignored)?;
            let mut lines = vec![format!("On branch {}", st.branch)];
            if st.is_clean() {
                lines.push("Nothing changed.".into());
            }
            lines.extend(st.added.iter().map(|p| format!("A  {p}")));
            lines.extend(st.modified.iter().map(|p| format!("M  {p}")));
            lines.extend(st.deleted.iter().map(|p| format!("D  {p}")));
            lines.extend(
                st.renamed
                    .iter()
                    .map(|x| format!("R  {} -> {}", x.from, x.to)),
            );
            lines.extend(st.conflicted.iter().map(|p| format!("U  {p}  (conflict)")));
            if !st.conflicted.is_empty() {
                lines.push("Fix each conflict, then run `butler resolve <path>`; or run `butler merge --abort`.".into());
            }
            lines.extend(st.ignored.iter().map(|p| format!("!  {p}")));
            let mut v = serde_json::to_value(&st).unwrap_or_default();
            v["clean"] = json!(st.is_clean());
            (v, lines.join("\n"))
        }
        Cmd::Update { check, yes } => update::run(cli.json, *check, *yes)?,
        Cmd::Config { action } => match action {
            ConfigCmd::Get { key } => {
                let r = repo(cli)?;
                let v = r.config_get(key)?.ok_or_else(|| {
                    Error::User(format!(
                        "'{key}' is not set; set it with `butler config set {key} <value>`"
                    ))
                })?;
                (json!({"key": key, "value": v}), v)
            }
            ConfigCmd::Set { key, value, global } => {
                let r = repo(cli)?;
                warnings = r.config_set(key, value, *global)?;
                (json!({"key": key, "value": value}), String::new())
            }
            ConfigCmd::List => {
                let r = repo(cli)?;
                let all = r.config_list()?;
                let text = all
                    .iter()
                    .map(|(k, v)| format!("{k} = {v}"))
                    .collect::<Vec<_>>()
                    .join("\n");
                (json!({"config": all}), text)
            }
        },
        Cmd::Log {
            path,
            limit,
            graph,
            all,
        } => {
            let r = repo(cli)?;
            if *graph {
                let rows = r.log_graph(*all, *limit)?;
                let text = rows
                    .iter()
                    .map(|g| {
                        let refs = if g.refs.is_empty() {
                            String::new()
                        } else {
                            format!(" ({})", g.refs.join(", "))
                        };
                        format!(
                            "{} {}{} {} {}",
                            g.graph,
                            &g.id.to_hex()[..12],
                            refs,
                            g.commit.author.name,
                            g.commit.message
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                let commits: Vec<Value> = rows
                    .iter()
                    .map(|g| {
                        let mut c = commit_json(&g.id, &g.commit);
                        c["graph"] = json!(g.graph);
                        c["refs"] = json!(g.refs);
                        c["kind"] = json!(format!("{:?}", g.commit.kind));
                        c
                    })
                    .collect();
                (json!({"commits": commits}), text)
            } else {
                let l = r.log(path.as_deref(), *limit)?;
                let deco = r.decorations()?;
                let marks = r.review_marks()?;
                let text = l
                    .iter()
                    .map(|(i, c)| {
                        let refs = deco
                            .get(i)
                            .map_or(String::new(), |v| format!(" ({})", v.join(", ")));
                        format!(
                            "{}{} {} {} {}{}",
                            &i.to_hex()[..12],
                            refs,
                            date(c.time, c.tz_offset_min),
                            c.author.name,
                            c.message,
                            marks.get(i).map_or(String::new(), |m| format!(" [{m}]"))
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                (
                    json!({"commits": l.iter().map(|(i, c)| { let mut j = commit_json(i, c); if let Some(m) = marks.get(i) { j["reviews"] = json!(m); } j }).collect::<Vec<_>>()}),
                    text,
                )
            }
        }
        Cmd::Branch { action } => {
            let r = repo(cli)?;
            match action.as_ref().unwrap_or(&BranchCmd::List) {
                BranchCmd::List => {
                    let b = r.branches()?;
                    let text = b
                        .iter()
                        .map(|x| {
                            format!(
                                "{} {} {} {}",
                                if x.current { "*" } else { " " },
                                x.name,
                                x.id,
                                x.subject
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    (json!({"branches": b}), text)
                }
                BranchCmd::Create { name, rev } => {
                    let at = r.create_branch(name, rev.as_deref())?;
                    (
                        json!({"branch": name, "at": at.to_hex()}),
                        format!("Made branch {name} at {}", &at.to_hex()[..12]),
                    )
                }
                BranchCmd::Delete { name, force } => {
                    r.delete_branch(name, *force)?;
                    (json!({"deleted": name}), format!("Deleted branch {name}"))
                }
                BranchCmd::Rename { old, new } => {
                    r.rename_branch(old, new)?;
                    (
                        json!({"renamed": {"from": old, "to": new}}),
                        format!("Renamed {old} to {new}"),
                    )
                }
            }
        }
        Cmd::Switch {
            name,
            create,
            carry,
        } => {
            let r = repo(cli)?;
            warnings = r.switch(name, *create, *carry)?;
            (json!({"branch": name}), format!("Switched to {name}"))
        }
        Cmd::Merge {
            branch,
            abort,
            message,
        } => {
            let r = repo(cli)?;
            if *abort {
                let n = r.merge_abort()?;
                (
                    json!({"aborted": true, "files_restored": n}),
                    format!("Merge undone; {n} file(s) put back"),
                )
            } else {
                let b = branch.as_deref().ok_or_else(|| {
                    Error::User(
                        "name the branch to merge, for example `butler merge draft-2`".into(),
                    )
                })?;
                let m = r.merge(b, message.as_deref())?;
                warnings = m.notes.clone();
                match m.outcome {
                    "conflicts" => {
                        let mut t = format!("Merge stopped: {} conflict(s).\n", m.conflicts.len());
                        for c in &m.conflicts {
                            t += &format!("  {}: {}\n", c.path, c.description);
                            for h in &c.helpers {
                                t += &format!("      see also {h}\n");
                            }
                        }
                        t += "Open both files, combine by hand (for example Word Compare/Combine), then run `butler resolve <path>` for each. Then run `butler commit -m \"...\"`. To give up, run `butler merge --abort`.";
                        return Err(Error::Conflict(t));
                    }
                    "up-to-date" => (
                        serde_json::to_value(&m).unwrap_or_default(),
                        "Already up to date.".into(),
                    ),
                    "fast-forward" => (
                        serde_json::to_value(&m).unwrap_or_default(),
                        format!(
                            "Fast-forwarded to {}",
                            &m.commit.clone().unwrap_or_default()[..12]
                        ),
                    ),
                    _ => (
                        serde_json::to_value(&m).unwrap_or_default(),
                        format!(
                            "Merged {b}: [{}]",
                            &m.commit.clone().unwrap_or_default()[..12]
                        ),
                    ),
                }
            }
        }
        Cmd::Keys { action } => match action {
            KeysCmd::Generate => {
                let k = Repo::keys_generate()?;
                (
                    json!({"public_key": k, "fingerprint": butler_core::fingerprint(&k)}),
                    format!(
                        "Made a signing key. Public key: {k}\nKeep the private key file safe: if it is lost, you cannot sign again with this key."
                    ),
                )
            }
            KeysCmd::Show => {
                let k = Repo::public_key()?;
                (json!({"public_key": k}), k)
            }
        },
        Cmd::Verify { rev } => {
            let r = repo(cli)?;
            let v = r.verify(rev.as_deref().unwrap_or("HEAD"))?;
            let mut t = format!(
                "commit {}: signature {}{}",
                &v.commit[..12],
                v.commit_signature,
                v.signer
                    .as_ref()
                    .map_or(String::new(), |s| format!(" (key {s})"))
            );
            for x in &v.reviews {
                t += &format!(
                    "\nreview {}: {} by {}, signature {}{}",
                    &x.id[..12],
                    x.verdict,
                    x.reviewer,
                    if x.valid { "valid" } else { "INVALID" },
                    x.signer
                        .as_ref()
                        .map_or(String::new(), |s| format!(" (key {s})"))
                );
            }
            if !v.ok {
                return Err(Error::Integrity(format!("a signature is not valid:\n{t}")));
            }
            (serde_json::to_value(&v).unwrap_or_default(), t)
        }
        Cmd::Review { action } => {
            let r = repo(cli)?;
            match action {
                ReviewCmd::Request { rev, message } => {
                    let i =
                        r.review_add(rev, butler_types::Verdict::Requested, message, None, None)?;
                    (
                        serde_json::to_value(&i).unwrap_or_default(),
                        format!("Asked for a review of {rev} [{}]", &i.id[..12]),
                    )
                }
                ReviewCmd::Approve { rev, message } => {
                    let i =
                        r.review_add(rev, butler_types::Verdict::Approved, message, None, None)?;
                    (
                        serde_json::to_value(&i).unwrap_or_default(),
                        format!("Approved {rev} [{}]", &i.id[..12]),
                    )
                }
                ReviewCmd::Comment {
                    rev,
                    message,
                    changes,
                    path,
                    locator,
                } => {
                    let v = if *changes {
                        butler_types::Verdict::ChangesRequested
                    } else {
                        butler_types::Verdict::Comment
                    };
                    let i = r.review_add(rev, v, message, path.as_deref(), locator.as_deref())?;
                    (
                        serde_json::to_value(&i).unwrap_or_default(),
                        format!("Added {} on {rev} [{}]", i.verdict, &i.id[..12]),
                    )
                }
                ReviewCmd::List { rev } => {
                    let target = match rev {
                        Some(x) => Some(r.resolve_commit(x)?),
                        None => None,
                    };
                    let l: Vec<_> = r
                        .reviews_of(target.as_ref())?
                        .iter()
                        .map(|(id, rv)| r.review_info(id, rv))
                        .collect();
                    let t = l
                        .iter()
                        .map(|x| {
                            format!(
                                "{} {} {} by {}{} [{}]",
                                &x.id[..12],
                                x.subject,
                                x.verdict,
                                x.reviewer,
                                if x.message.is_empty() {
                                    String::new()
                                } else {
                                    format!(": {}", x.message)
                                },
                                if x.valid {
                                    "signature valid"
                                } else {
                                    "SIGNATURE INVALID"
                                }
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    (json!({"reviews": l}), t)
                }
            }
        }
        Cmd::Audit {
            action: AuditCmd::Verify,
        } => {
            let r = repo(cli)?;
            let a = r.audit_verify()?;
            (
                json!({"entries": a.entries, "ok": true}),
                format!("Audit log is intact: {} entries.", a.entries),
            )
        }
        Cmd::Profile {
            action: ProfileCmd::Show,
        } => {
            let r = repo(cli)?;
            let (name, text) = r.profile_show()?;
            (json!({"profile": name}), text)
        }
        Cmd::Watch { interval } => {
            let r = repo(cli)?;
            println!(
                "Watching {}; saving after {interval} s without edits. Stop with Ctrl-C.",
                r.root.display()
            );
            let stop = std::sync::atomic::AtomicBool::new(false);
            r.watch(
                std::time::Duration::from_secs(*interval),
                std::time::Duration::from_millis(500),
                &stop,
                &mut |m| println!("{m}"),
            )?;
            (json!({}), String::new())
        }
        Cmd::SquashAutosave { to, message } => {
            let r = repo(cli)?;
            let id = r.squash_autosave(message.as_deref(), to.as_deref())?;
            (
                json!({"commit": id.to_hex()}),
                format!("[{}] autosaves squashed", &id.to_hex()[..12]),
            )
        }
        Cmd::Run {
            inputs,
            outputs,
            message,
            shell,
            command,
        } => {
            let r = repo(cli)?;
            let cwd = std::env::current_dir()
                .map_err(|e| Error::User(format!("cannot read the current folder: {e}")))?;
            let cwd = if cli.repo.is_some() {
                r.root.clone()
            } else {
                cwd
            };
            let x = r.run(command, inputs, outputs, message.as_deref(), *shell, &cwd)?;
            warnings = x.warnings.clone();
            let t = format!(
                "[{}] exit {}, {} output file(s)",
                &x.commit[..12],
                x.exit_code,
                x.outputs.len()
            );
            if x.exit_code != 0 {
                return Err(Error::User(format!(
                    "the command failed ({t}); the run is recorded"
                )));
            }
            (serde_json::to_value(&x).unwrap_or_default(), t)
        }
        Cmd::Rerun { rev } => {
            let r = repo(cli)?;
            let x = r.rerun(rev.as_deref().unwrap_or("HEAD"))?;
            warnings = x.warnings.clone();
            let t = x
                .outputs
                .iter()
                .map(|(p, s)| format!("{s:<9} {p}"))
                .collect::<Vec<_>>()
                .join("\n");
            if !x.identical {
                return Err(Error::User(format!("outputs are not byte-identical:\n{t}")));
            }
            (
                serde_json::to_value(&x).unwrap_or_default(),
                format!("{t}\nAll outputs are byte-identical."),
            )
        }
        Cmd::Export { what } => {
            let r = repo(cli)?;
            match what {
                ExportCmd::Prov { rev, format } => {
                    let t = r.export_prov(rev.as_deref().unwrap_or("HEAD"), format)?;
                    // the document is the payload, so --json adds nothing to it
                    println!("{t}");
                    std::process::exit(0);
                }
                ExportCmd::Git {
                    dest,
                    lfs_threshold,
                } => {
                    let th = match lfs_threshold {
                        Some(t) => *t,
                        None => r
                            .config_get("export.lfs_threshold")?
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(butler_core::LFS_THRESHOLD),
                    };
                    let g = r.export_git(dest, th)?;
                    let t = format!(
                        "Wrote {} commit(s), {} branch(es), {} tag(s) to {}; {} file(s) are Git LFS pointers (their bytes are in .git/lfs/objects).",
                        g.commits, g.branches.len(), g.tags.len(), dest.display(), g.lfs_files
                    );
                    (serde_json::to_value(&g).unwrap_or_default(), t)
                }
                ExportCmd::Rocrate { rev, to } => {
                    let n = r.export_rocrate(rev.as_deref().unwrap_or("HEAD"), to)?;
                    (
                        json!({"to": to.display().to_string(), "files": n}),
                        format!(
                            "Wrote {n} file(s) and ro-crate-metadata.json to {}",
                            to.display()
                        ),
                    )
                }
            }
        }
        Cmd::Remote { action } => {
            let r = repo(cli)?;
            match action {
                RemoteCmd::Add { name, folder } => {
                    r.remote_add(name, folder)?;
                    if r.is_clinical()? {
                        warnings.extend(butler_core::cloud_warning(folder).map(|w| {
                            format!(
                                "{w} (clinical profile: check where patient data may be stored)"
                            )
                        }));
                    }
                    (json!({"added": name}), format!("Added remote {name}"))
                }
                RemoteCmd::List => {
                    let l = r.remotes()?;
                    let t = l
                        .iter()
                        .map(|(n, p)| format!("{n}\t{p}"))
                        .collect::<Vec<_>>()
                        .join("\n");
                    (json!({"remotes": l}), t)
                }
                RemoteCmd::Remove { name } => {
                    r.remote_remove(name)?;
                    (json!({"removed": name}), format!("Removed remote {name}"))
                }
            }
        }
        Cmd::Push { remote, branch } => {
            let r = repo(cli)?;
            let p = r.push(remote.as_deref(), branch.as_deref())?;
            let t = format!(
                "Pushed {} to {}: {} object(s) sent",
                p.branch, p.remote, p.objects_sent
            );
            (serde_json::to_value(&p).unwrap_or_default(), t)
        }
        Cmd::Pull { remote } => {
            let r = repo(cli)?;
            let p = r.pull(remote.as_deref())?;
            warnings = p.warnings.clone();
            let t = p.steps.join("\n");
            (serde_json::to_value(&p).unwrap_or_default(), t)
        }
        Cmd::Clone { folder, dest } => {
            let (r, p, w) = Repo::clone_from(folder, dest)?;
            warnings = w;
            (
                json!({"root": r.root.display().to_string(), "pull": p}),
                format!("Cloned into {}", r.root.display()),
            )
        }
        Cmd::Lock { path, note } => {
            let r = repo(cli)?;
            let l = r.lock(path, note)?;
            (json!({"lock": l}), format!("Locked {}", l.path))
        }
        Cmd::Unlock { path, force } => {
            let r = repo(cli)?;
            r.unlock(path, *force)?;
            (json!({"unlocked": path}), format!("Unlocked {path}"))
        }
        Cmd::Locks => {
            let r = repo(cli)?;
            let l = r.locks()?;
            let t = l
                .iter()
                .map(|x| {
                    format!(
                        "{}\t{} <{}>\t{}",
                        x.path, x.owner.name, x.owner.email, x.note
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            (json!({"locks": l}), t)
        }
        Cmd::Whoami => {
            let r = repo(cli)?;
            let (n, e, d) = r.whoami();
            (
                json!({"name": n, "email": e, "device_id": d}),
                format!("{n} <{e}>\ndevice {d}"),
            )
        }
        Cmd::Gc { dry_run } => {
            let r = repo(cli)?;
            let g = r.gc(*dry_run)?;
            let t = format!(
                "{}{} object(s) packed, {} loose duplicate(s) removed, {} unreachable removed, {} unreachable kept (younger than 14 days)",
                if g.dry_run { "Dry run: " } else { "" },
                g.packed, g.already_packed_loose_removed, g.unreachable_removed, g.unreachable_kept_young
            );
            (serde_json::to_value(&g).unwrap_or_default(), t)
        }
        Cmd::Resolve { path } => {
            let r = repo(cli)?;
            let (helpers, left) = r.resolve_conflict(path)?;
            let t = if left == 0 {
                "All conflicts resolved. Run `butler commit -m \"...\"` to finish the merge."
                    .to_string()
            } else {
                format!("{left} conflict(s) left.")
            };
            (
                json!({"resolved": path, "removed": helpers, "remaining": left}),
                t,
            )
        }
        Cmd::Milestone {
            name,
            message,
            rev,
            delete,
        } => {
            let r = repo(cli)?;
            match name {
                None => {
                    let l = r.list_tags(true)?;
                    let t = l
                        .iter()
                        .map(|x| {
                            format!(
                                "{} {} {}",
                                x.name,
                                &x.target[..12],
                                x.message.clone().unwrap_or_default()
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    (json!({"milestones": l}), t)
                }
                Some(n) if *delete => {
                    r.delete_tag(n, true)?;
                    (json!({"deleted": n}), format!("Deleted milestone {n}"))
                }
                Some(n) => {
                    let at = r.milestone(n, rev.as_deref(), message.as_deref())?;
                    (
                        json!({"milestone": n, "at": at.to_hex()}),
                        format!("Milestone {n} at {}", &at.to_hex()[..12]),
                    )
                }
            }
        }
        Cmd::Tag {
            name,
            message,
            rev,
            delete,
        } => {
            let r = repo(cli)?;
            match name {
                None => {
                    let l = r.list_tags(false)?;
                    let t = l
                        .iter()
                        .map(|x| format!("{} {}", x.name, &x.target[..12]))
                        .collect::<Vec<_>>()
                        .join("\n");
                    (json!({"tags": l}), t)
                }
                Some(n) if *delete => {
                    r.delete_tag(n, false)?;
                    (json!({"deleted": n}), format!("Deleted tag {n}"))
                }
                Some(n) => {
                    let at = r.tag(n, rev.as_deref(), message.as_deref())?;
                    (
                        json!({"tag": n, "at": at.to_hex()}),
                        format!("Tag {n} at {}", &at.to_hex()[..12]),
                    )
                }
            }
        }
        Cmd::Show { rev } => {
            let r = repo(cli)?;
            let (id, c, ch) = r.show(rev.as_deref().unwrap_or("HEAD"))?;
            let mut text = format!(
                "commit {id}\nAuthor: {}\nDate:   {}\n\n    {}\n",
                c.author.name,
                date(c.time, c.tz_offset_min),
                c.message
            );
            for f in &ch {
                text += &format!("\n{:<9} {}", f.status, f.path);
                if let (Some(o), Some(n)) = (f.old_size, f.new_size) {
                    text += &format!(
                        "  {o} -> {n} bytes, {}% of chunks reused",
                        f.chunks_reused_pct.unwrap_or(0)
                    );
                }
            }
            (json!({"commit": commit_json(&id, &c), "changes": ch}), text)
        }
        Cmd::Restore {
            paths,
            rev,
            to,
            force,
        } => {
            let r = repo(cli)?;
            let paths: Vec<String> = if paths.is_empty() {
                vec![String::new()]
            } else {
                paths.clone()
            };
            let (done, w) = r.restore(&paths, rev.as_deref(), to.as_deref(), *force)?;
            warnings = w;
            let text = format!("Restored {} file(s)", done.len());
            (json!({"restored": done}), text)
        }
        Cmd::Fsck { full } => {
            let r = repo(cli)?;
            let (n, problems) = r.fsck(*full)?;
            if !problems.is_empty() {
                return Err(Error::Integrity(problems.join("; ")));
            }
            (
                json!({"checked": n, "problems": []}),
                format!("OK: {n} objects checked"),
            )
        }
    };
    Ok((v, text, warnings))
}

fn main() {
    let cli = Cli::parse();
    let skip_check = cli.json || matches!(cli.cmd, Cmd::Update { .. });
    let notice = update::start_auto_check(skip_check, cli.repo.as_deref());
    let exit_code = match run(&cli) {
        Ok((mut v, text, warnings)) => {
            if cli.json {
                v["warnings"] = json!(warnings);
                println!("{v}");
            } else {
                for w in &warnings {
                    eprintln!("warning: {w}");
                }
                if !text.is_empty() {
                    println!("{text}");
                }
            }
            None
        }
        Err(e) => {
            if cli.json {
                println!(
                    "{}",
                    json!({"error": e.to_string(), "exit_code": e.exit_code(), "warnings": []})
                );
            } else {
                eprintln!("error: {e}");
            }
            Some(e.exit_code())
        }
    };
    update::finish_auto_check(notice);
    if let Some(code) = exit_code {
        std::process::exit(code);
    }
}
