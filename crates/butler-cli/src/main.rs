//! Binary `butler` (SPEC §13).
use butler_adapters::{Limits, Registry};
use butler_core::{DiffOpts, FileDiff, Repo, SearchOpts};
use butler_types::Error;
use clap::{Parser, Subcommand};
use serde_json::{json, Value};
use std::path::PathBuf;

mod detach;
mod graph_png;
mod graph_text;
mod reltime;
mod update;
mod winenv;

// The feedback address in `after_help` is the one in Alfred (crates/butler-gui/ui/app.js, FEEDBACK_URL); a test compares them.
#[derive(Parser)]
#[command(
    name = "butler",
    version,
    about = "One version history for every file in a project",
    after_help = concat!("Ask a question or share feedback: ", "https://docs.google.com/forms/d/e/1FAIpQLSdRWFoRvF4u3Csy8uVrl1GZpuF95JDZNZMysz8Any_ON_uItg/viewform")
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

#[derive(Subcommand, Clone)]
enum StashCmd {
    /// Put the working changes aside (the default).
    Push {
        #[arg(short, long)]
        message: Option<String>,
    },
    /// List stashes, newest first.
    List,
    /// Bring a stash back and drop it when that is clean. Default: 0 (the newest).
    Pop {
        n: Option<usize>,
        /// Act on the stash with this id (from `stash list`) instead of a number.
        #[arg(long)]
        id: Option<String>,
    },
    /// Delete a stash without applying it. Default: 0 (the newest).
    Drop {
        n: Option<usize>,
        /// Act on the stash with this id (from `stash list`) instead of a number.
        #[arg(long)]
        id: Option<String>,
    },
}

#[derive(Subcommand, Clone)]
enum AutosavesCmd {
    /// List autosaves, newest first (the default).
    List {
        /// Another branch than the current one.
        #[arg(long, conflicts_with = "all")]
        branch: Option<String>,
        /// Every branch.
        #[arg(long)]
        all: bool,
        /// Show this many, newest first.
        #[arg(long, default_value_t = 50)]
        limit: usize,
        /// Skip this many first (the next page).
        #[arg(long, default_value_t = 0)]
        skip: usize,
        /// Show every autosave, not one page.
        #[arg(long)]
        no_limit: bool,
    },
    /// Show what an autosave changed since the version it was based on.
    Show {
        /// Id from `butler autosaves` (the first characters are enough).
        id: String,
        /// Only these files or folders.
        #[arg(last = true)]
        paths: Vec<String>,
    },
    /// Put the folder back to an autosave. The present state is saved as an autosave first.
    Restore {
        id: String,
        /// Write the files into this new folder instead of the project.
        #[arg(long)]
        copy: Option<PathBuf>,
        /// For an autosave of a renamed branch: restore it here without asking.
        #[arg(long)]
        yes: bool,
        /// Only these files or folders.
        #[arg(last = true)]
        paths: Vec<String>,
    },
    /// Delete one autosave.
    Drop {
        id: String,
        /// Do not ask.
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum InstallCmd {
    /// Install or update Alfred for this user. Check the release signature first.
    /// Copies installed by a package manager are left alone.
    Alfred {
        // Only for install.sh: refusals exit 0 with this flag.
        #[arg(long, hide = true)]
        from_install_sh: bool,
        /// Install a separate user copy beside a package-managed Alfred.
        #[arg(long)]
        force: bool,
        /// Skip the confirmation question, not the signature check.
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum ShellCmd {
    /// Add Butler to the File Explorer right-click menu (Windows, this user only). Example: butler shell install
    Install {
        /// Alfred to start from the menu (default: butler-desktop.exe next to butler).
        #[arg(long)]
        alfred: Option<PathBuf>,
    },
    /// Remove the File Explorer menu entries.
    Uninstall,
    /// Check that the File Explorer menu entries are present.
    Status,
}

#[derive(Subcommand)]
enum PathCmd {
    /// Add one folder at the end of PATH (nothing happens if it is there). Example: butler path add --dir "C:\\Tools"
    Add {
        /// Change the PATH of all users (needs administrator rights), not only yours.
        #[arg(long)]
        system: bool,
        /// The folder.
        #[arg(long)]
        dir: String,
    },
    /// Remove that one folder from PATH and nothing else.
    Remove {
        #[arg(long)]
        system: bool,
        #[arg(long)]
        dir: String,
    },
    /// Put back the PATH as it was before the last change (the backup Butler made).
    Restore {
        #[arg(long)]
        system: bool,
    },
    /// Check an install folder with the installer's rules (exit code 0 = allowed).
    CheckDir {
        /// The folder of an install "only for me".
        #[arg(long)]
        dir: Option<String>,
        /// The one folder of an install "for everyone", Program Files\Butler: no links, owned and writable only by administrators.
        #[arg(long)]
        everyone: bool,
        /// With `--everyone`: also check this file in the folder (for example butler.exe).
        #[arg(long, requires = "everyone")]
        file: Option<String>,
    },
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
        message: Option<String>,
        /// Replace the latest version (new message, and the working folder as its content). Refused once it is shared, reviewed, signed or tagged.
        #[arg(long)]
        amend: bool,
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
        /// Commit although the de-identification check fired; the justification goes in the audit log. The check reads certain DICOM header fields and, in CSV files marked `phi`, only the column names in the first row, never the values. Word, Excel and PDF files are not read at all; a commit that changes such a file marked `phi` warns.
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
        /// text, json (one JSON object per file) or html (a web page; save it with `> diff.html` and open it in a browser)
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
        /// Compare nothing with one version (default HEAD): every file in it is shown as new. For the first version, which has nothing before it.
        #[arg(long)]
        root: bool,
    },
    /// Find text in every version, newest first. Example: butler search "termination" --path "*.docx"
    Search {
        text: String,
        /// Only files whose path matches this glob. Example: --path "*.csv"
        #[arg(long)]
        path: Option<String>,
        /// Read the text as a regular expression.
        #[arg(long)]
        regex: bool,
        /// Search every branch, not only the current one.
        #[arg(long)]
        all_branches: bool,
    },
    /// Show which version last changed each paragraph, row or line. Example: butler blame budget.csv
    Blame {
        file: String,
        /// Version to show (default HEAD). Example: --rev HEAD~3
        #[arg(long)]
        rev: Option<String>,
    },
    /// Undo a version with a new version. Example: butler revert HEAD~1 -- notes.md
    Revert {
        rev: String,
        /// Only these files or folders.
        #[arg(last = true)]
        paths: Vec<String>,
        #[arg(short, long)]
        message: Option<String>,
        /// Why the change is made, 10 characters at least. Needed in the clinical profile.
        #[arg(long)]
        reason: Option<String>,
    },
    /// Copy one version's changes onto this branch as a new version. Example: butler pick 3f2a9c
    Pick {
        rev: String,
        /// Only these files or folders.
        #[arg(last = true)]
        paths: Vec<String>,
        #[arg(short, long)]
        message: Option<String>,
        /// Why the change is made, 10 characters at least. Needed in the clinical profile.
        #[arg(long)]
        reason: Option<String>,
    },
    /// Put working changes aside, or bring them back. Example: butler stash push -m "half a table"
    Stash {
        #[command(subcommand)]
        action: Option<StashCmd>,
        /// Message for a plain `butler stash` (same as `stash push -m`).
        #[arg(short, long)]
        message: Option<String>,
    },
    /// List adapters or test one file. Example: butler adapters list
    Adapters {
        #[command(subcommand)]
        action: AdaptersCmd,
    },
    /// Used by the Butler installer: add or remove one folder in PATH (Windows).
    #[command(hide = true)]
    Path {
        #[command(subcommand)]
        action: PathCmd,
    },
    /// Add or remove the File Explorer right-click menu. Example: butler shell install
    Shell {
        #[command(subcommand)]
        action: ShellCmd,
    },
    /// Check for a newer Butler and install it. Example: butler update --check
    ///
    /// The new program is downloaded, its SHA-256 and signature are checked, and only then it replaces
    /// this one. Before that, a copy of this program is saved beside it as .butler-backup-<number>.exe
    /// and is deleted when the update has succeeded.
    ///
    /// If butler.exe is missing after a power cut or a crash, that copy is still there. In the folder
    /// of butler, list it with `dir /a .butler-backup-*`, then restore it with
    /// `copy /Y .butler-backup-<number>.exe butler.exe` (on macOS and Linux:
    /// `cp .butler-backup-<number>.exe butler`).
    ///
    /// When Butler was installed by Scoop or winget, update it with `scoop update butler` or
    /// `winget upgrade MK.Butler`; this command then stops and says so, unless you add --force.
    Update {
        /// Only report whether a newer version exists.
        #[arg(long)]
        check: bool,
        /// Install without asking.
        #[arg(long)]
        yes: bool,
        /// Replace the file even when Scoop or winget installed it.
        #[arg(long)]
        force: bool,
        /// Set by Butler itself when it starts the update again with administrator rights.
        #[arg(long, hide = true)]
        elevated: bool,
        /// Started by Butler itself for the update choices `download` and `install`.
        #[arg(long, hide = true, value_name = "MODE")]
        background: Option<String>,
    },
    /// Install Alfred for Linux or Windows. Example: butler install alfred
    Install {
        #[command(subcommand)]
        action: InstallCmd,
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
    /// Draw the branches and merges as a picture (PNG) and open it. Example: butler graph --all-branches --theme dark
    Graph {
        /// Where to save the PNG (default: butler-graph.png in the repository folder).
        #[arg(long)]
        out: Option<PathBuf>,
        /// How many versions to draw, newest first (default 200, at most 400).
        #[arg(short = 'n', long, value_parser = clap::value_parser!(u32).range(1..))]
        limit: Option<u32>,
        /// Every branch, not only the current one.
        #[arg(long)]
        all_branches: bool,
        #[arg(long, value_parser = ["light", "dark"], default_value = "light")]
        theme: String,
        /// Save the picture but do not open it.
        #[arg(long)]
        no_open: bool,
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
    /// Mark conflicts as fixed, or keep one side whole. Examples: butler resolve report.docx;
    /// butler resolve --keep theirs a.txt b.txt
    Resolve {
        /// Take one side of each file instead of the edited file: `mine` or `theirs`.
        #[arg(long, value_parser = ["mine", "theirs"])]
        keep: Option<String>,
        #[arg(required = true)]
        paths: Vec<String>,
    },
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
    /// List, show, restore or delete autosaves. Example: butler autosaves restore 3fa9 --copy ..\\old
    Autosaves {
        #[command(subcommand)]
        action: Option<AutosavesCmd>,
        /// Another branch than the current one.
        #[arg(long, conflicts_with = "all")]
        branch: Option<String>,
        /// Every branch.
        #[arg(long)]
        all: bool,
        /// Show this many, newest first.
        #[arg(long, default_value_t = 50)]
        limit: usize,
        /// Skip this many first (the next page).
        #[arg(long, default_value_t = 0)]
        skip: usize,
        /// Show every autosave, not one page.
        #[arg(long)]
        no_limit: bool,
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
    /// Put the folder back after a switch, merge or similar was stopped part-way (power cut, crash).
    /// Only the files that command changed are touched; the branch, the unfinished merge and the other
    /// records it had changed are put back too. Example: butler recover
    Recover {
        /// Do not undo anything: move the kept originals and the record of the stopped change into a new
        /// folder next to the project and let Butler work again. For a record that is damaged.
        #[arg(long)]
        discard: bool,
        /// With --discard: do not ask.
        #[arg(long)]
        yes: bool,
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

/// `date` plus " (2 hours ago)" by the clock `now`; the JSON `date` fields stay plain (SPEC-004 FR-29).
fn date_at(t: i64, tz: i16, now: i64) -> String {
    let d = date(t, tz);
    reltime::relative(t, now).map_or(d.clone(), |r| format!("{d} ({r})"))
}

fn date_rel(t: i64, tz: i16) -> String {
    date_at(t, tz, reltime::now())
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

fn run(cli: &Cli, warnings: &mut Vec<String>) -> Result<(Value, String), Error> {
    let (v, text) = match &cli.cmd {
        Cmd::Init { path } => {
            let p = path
                .clone()
                .or_else(|| cli.repo.clone())
                .unwrap_or_else(|| ".".into());
            let (r, w) = Repo::init(&p)?;
            *warnings = w;
            (
                json!({"root": r.root.display().to_string(), "branch": "main", "device_id": r.config.core.device_id}),
                format!("Made a repository in {}", r.root.display()),
            )
        }
        Cmd::Commit {
            message,
            amend,
            allow_empty,
            paths,
            allow_stale_proxy,
            reason,
            deid_override,
            ..
        } => {
            let r = repo(cli)?;
            let res = if *amend {
                if !paths.is_empty() {
                    return Err(Error::User(
                        "--amend replaces the whole latest version; leave out the paths".into(),
                    ));
                }
                warnings.extend(r.pdf_setting_warning()?);
                r.amend(message.as_deref(), None)?
            } else {
                let m = message.as_deref().ok_or_else(|| {
                    Error::User("give a message: butler commit -m \"...\"".into())
                })?;
                r.commit_with(
                    m,
                    *allow_empty,
                    paths,
                    *allow_stale_proxy,
                    reason.as_deref(),
                    deid_override.as_deref(),
                )?
            };
            warnings.extend(res.warnings.iter().cloned());
            let mut text = format!(
                "[{}] {} files, {} new objects",
                &res.id[..12],
                res.files,
                res.new_objects
            );
            if !res.amended_files.is_empty() {
                text += &format!(
                    "\nChanged files of the folder that went into this version: {}.",
                    Repo::names_text(&res.amended_files)
                );
            }
            (serde_json::to_value(&res).unwrap_or_default(), text)
        }
        Cmd::Diff {
            revs,
            paths,
            format,
            stat,
            max_changes,
            show_recalc,
            root,
        } => {
            if revs.len() > 2 || (*root && revs.len() > 1) {
                return Err(Error::User(
                    if *root {
                        "--root takes one version"
                    } else {
                        "give at most two versions to compare"
                    }
                    .into(),
                ));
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
            let files = if *root {
                let rev = revs.first().map_or("HEAD", String::as_str);
                r.diff_from(&reg, butler_core::Left::Nothing, Some(rev), paths, &o)?
            } else {
                r.diff(
                    &reg,
                    revs.first().map(String::as_str),
                    revs.get(1).map(String::as_str),
                    paths,
                    &o,
                )?
            };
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
                        for w in warnings.iter() {
                            eprintln!("warning: {w}");
                        }
                        std::process::exit(0);
                    }
                    (json!({"files": files}), String::new())
                }
                "html" => {
                    println!("{}", butler_core::render_html(&files));
                    for w in warnings.iter() {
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
        Cmd::Search {
            text,
            path,
            regex,
            all_branches,
        } => {
            let r = repo(cli)?;
            let (reg, w) = r.registry()?;
            warnings.extend(w);
            let o = SearchOpts {
                text,
                regex: *regex,
                path: path.as_deref(),
                all_branches: *all_branches,
            };
            let (hits, w) = r.search(&reg, &o)?;
            warnings.extend(w);
            let out = hits
                .iter()
                .map(|h| {
                    format!(
                        "{} {} {}  {} {} {}  {}",
                        &h.commit[..12],
                        date_rel(h.time, h.tz_offset_min),
                        h.author,
                        h.path,
                        h.locator,
                        h.op,
                        snippet(&h.text)
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            let text = if hits.is_empty() {
                "No matching versions.".to_string()
            } else {
                out
            };
            (json!({"hits": hits}), text)
        }
        Cmd::Blame { file, rev } => {
            let r = repo(cli)?;
            let (reg, w) = r.registry()?;
            warnings.extend(w);
            let (b, w) = r.blame(&reg, file, rev.as_deref())?;
            warnings.extend(w);
            let out = b
                .lines
                .iter()
                .map(|l| {
                    let shown = if l.kind == "file" {
                        "(whole file)"
                    } else {
                        l.text.as_str()
                    };
                    format!(
                        "{} {} {}  {}  {}",
                        &l.commit[..12],
                        date_rel(l.time, l.tz_offset_min),
                        l.author,
                        l.locator,
                        snippet(shown)
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            (serde_json::to_value(&b).unwrap_or_default(), out)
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
            warnings.extend(r.unfinished_note());
            warnings.extend(r.pdf_setting_warning()?);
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
            if st.other_vcs > 0 {
                lines.push(format!("Note: the latest version holds {} file(s) of another version control system (.git and the like). Butler never changes them in your folder; your next commit leaves them out, and older versions keep them.", st.other_vcs));
            }
            let mut v = serde_json::to_value(&st).unwrap_or_default();
            v["clean"] = json!(st.is_clean());
            (v, lines.join("\n"))
        }
        Cmd::Update {
            check,
            yes,
            force,
            elevated,
            background,
        } => {
            if let Some(mode) = background {
                update::background(mode);
                (json!({}), String::new())
            } else {
                update::run(cli.json, *check, *yes, *force, *elevated)?
            }
        }
        Cmd::Install {
            action:
                InstallCmd::Alfred {
                    yes,
                    force,
                    from_install_sh,
                },
        } => update::install_alfred::run(cli.json, *yes, *force, *from_install_sh)?,
        Cmd::Path { action } => {
            let r = match action {
                PathCmd::Add { system, dir } => winenv::path_cmd(true, *system, dir)?,
                PathCmd::Remove { system, dir } => winenv::path_cmd(false, *system, dir)?,
                PathCmd::Restore { system } => winenv::restore_cmd(*system)?,
                PathCmd::CheckDir {
                    dir,
                    everyone,
                    file,
                } => winenv::PathResult {
                    changed: false,
                    text: winenv::check_dir_cmd(dir.as_deref(), *everyone, file.as_deref())?,
                },
            };
            (json!({"changed": r.changed}), r.text)
        }
        Cmd::Shell { action } => shell_cmd(action)?,
        Cmd::Config { action } => match action {
            ConfigCmd::Get { key } => {
                let r = repo(cli)?;
                let v = r.config_get(key)?.ok_or_else(|| {
                    if key == "adapters.pdftotext" {
                        return Error::User(format!(
                            "No user PDF program is set. Use: {}",
                            Repo::PDF_COMMAND
                        ));
                    }
                    Error::User(format!(
                        "'{key}' is not set; set it with `butler config set {key} <value>`"
                    ))
                })?;
                (json!({"key": key, "value": v}), v)
            }
            ConfigCmd::Set { key, value, global } => {
                // `--global` outside any project (right after the installation) needs no project; a project that
                // is found but cannot be opened, or a wrong --repo, still gives its error
                let here = std::path::absolute(".").unwrap_or_default();
                let in_project = here
                    .ancestors()
                    .any(|d| d.join(".butler").join("FORMAT").is_file());
                if *global && cli.repo.is_none() && !in_project {
                    *warnings = butler_core::user_config_set(key, value)?;
                } else {
                    *warnings = repo(cli)?.config_set(key, value, *global)?;
                }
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
        Cmd::Graph {
            out,
            limit,
            all_branches,
            theme,
            no_open,
        } => {
            // First of all, so a bad name touches nothing (not even a read).
            if let Some(o) = out {
                if !graph_png::is_png_name(o) {
                    return Err(Error::User(format!(
                        "{}: the picture must be saved as a .png file; pick a name that ends in .png",
                        o.display()
                    )));
                }
            }
            let r = repo(cli)?;
            let mut n = limit.unwrap_or(200) as usize;
            if n > graph_png::MAX_ROWS {
                warnings.push(format!(
                    "drawing {} versions at most; the rest are left out",
                    graph_png::MAX_ROWS
                ));
                n = graph_png::MAX_ROWS;
            }
            let l = r.graph_layout(*all_branches, Some(n))?;
            if cli.json {
                // The layout only: scripts get the data, nothing is written or opened.
                (serde_json::to_value(&l).unwrap_or_default(), String::new())
            } else {
                if l.rows.is_empty() {
                    return Err(Error::User(
                        "there are no versions to draw yet; save one with `butler commit` first"
                            .into(),
                    ));
                }
                let path = out
                    .clone()
                    .unwrap_or_else(|| r.root.join("butler-graph.png"));
                if let Ok(mut f) = std::fs::File::open(&path) {
                    let mut head = [0u8; 4096];
                    let got = std::io::Read::read(&mut f, &mut head).unwrap_or(0);
                    if !graph_png::is_butler_graph(&head[..got]) {
                        return Err(Error::User(format!(
                            "{} already exists and is not a Butler graph; choose another name with --out",
                            path.display()
                        )));
                    }
                }
                let now = reltime::now();
                let zone = jiff::ZonedDateTime::now();
                let drawn = format!(
                    "Drawn on {}",
                    date(now, (zone.offset().seconds() / 60) as i16)
                );
                let bytes =
                    graph_png::png(&l, theme == "dark", &|t, tz| date_at(t, tz, now), &drawn)
                        .map_err(Error::Internal)?;
                graph_png::write_new(&path, &bytes).map_err(|e| Error::io(&path, e))?;
                let mut text = format!("Drew {} versions to {}", l.rows.len(), path.display());
                if l.more {
                    text += " (older versions are not shown; use --limit)";
                }
                let may_open = !*no_open
                    && graph_png::is_png_name(&path)
                    && std::env::var_os("CI").is_none()
                    && std::io::IsTerminal::is_terminal(&std::io::stdout());
                if may_open {
                    // The system's default viewer, by path; no shell is involved.
                    if let Err(e) = open::that_detached(&path) {
                        warnings.push(format!("could not open the picture: {e}"));
                    }
                }
                (
                    json!({"path": path.display().to_string(), "versions": l.rows.len(), "more": l.more, "opened": may_open}),
                    text,
                )
            }
        }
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
                            date_rel(c.time, c.tz_offset_min),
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
            *warnings = r.switch(name, *create, *carry)?;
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
                let mut m = r.merge(b, message.as_deref())?;
                *warnings = m.notes.clone();
                m.notes.retain(|note| !note.ends_with(Repo::PDF_COMMAND));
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
        Cmd::Autosaves {
            action,
            branch,
            all,
            limit,
            skip,
            no_limit,
        } => {
            let r = repo(cli)?;
            let act = action.clone().unwrap_or(AutosavesCmd::List {
                branch: branch.clone(),
                all: *all,
                limit: *limit,
                skip: *skip,
                no_limit: *no_limit,
            });
            match act {
                AutosavesCmd::List {
                    branch,
                    all,
                    limit,
                    skip,
                    no_limit,
                } => {
                    if limit == 0 && !no_limit {
                        return Err(Error::User(
                            "--limit must be at least 1; use --no-limit to list every autosave"
                                .into(),
                        ));
                    }
                    let page = r.autosaves_page(
                        branch.as_deref(),
                        all,
                        skip,
                        (!no_limit).then_some(limit),
                    )?;
                    let (l, more, past_end) = (page.items, page.more, page.past_end);
                    let mut text = if let Some(n) = past_end {
                        format!("--skip {skip} is past the end: there are only {n} autosave(s).")
                    } else if l.is_empty() {
                        "No autosaves. `butler watch` makes them while you work.".to_string()
                    } else {
                        l.iter()
                            .map(|a| {
                                format!(
                                    "{} {} {}{} +{} ~{} -{}  {}",
                                    &a.id[..12],
                                    date_rel(a.time, a.tz_offset_min),
                                    a.branch,
                                    if a.after_save {
                                        " (before a later save)"
                                    } else {
                                        ""
                                    },
                                    a.added,
                                    a.modified,
                                    a.deleted,
                                    a.message
                                )
                            })
                            .collect::<Vec<_>>()
                            .join("\n")
                    };
                    if more {
                        text.push_str(&format!(
                            "\nMore autosaves follow; add --skip {} for the next page, or --no-limit for all.",
                            skip + l.len()
                        ));
                    }
                    (
                        json!({"autosaves": l, "more": more, "total_if_past_end": past_end}),
                        text,
                    )
                }
                AutosavesCmd::Show { id, paths } => {
                    let (info, changes) = r.autosave_show(&id)?;
                    let (reg, w) = r.registry()?;
                    warnings.extend(w);
                    let o = DiffOpts {
                        max_changes: 200,
                        show_recalc: false,
                        previews: false,
                    };
                    let files = match r.autosave_diff(&reg, &id, &paths, &o) {
                        Ok(f) => f,
                        Err(Error::User(_)) => vec![], // no earlier version to compare with
                        Err(e) => return Err(e),
                    };
                    for f in &files {
                        warnings.extend(f.warnings.clone());
                    }
                    let mut t = format!(
                        "Autosave {} on {}, {}\nBased on {}: {} added, {} changed, {} deleted",
                        &info.id[..12],
                        info.branch,
                        date_rel(info.time, info.tz_offset_min),
                        info.based_on
                            .as_deref()
                            .map_or("nothing (no version yet)", |b| &b[..12]),
                        info.added,
                        info.modified,
                        info.deleted
                    );
                    for c in &changes {
                        t.push_str(&format!("\n  {} {}", c.status, c.path));
                    }
                    let body = render_text(&files, false, false);
                    if !body.is_empty() {
                        t.push_str(&format!("\n\n{body}"));
                    }
                    (
                        json!({"autosave": info, "changes": changes, "files": files}),
                        t,
                    )
                }
                AutosavesCmd::Restore {
                    id,
                    copy,
                    yes,
                    paths,
                } => {
                    let renamed_ok = copy.is_none()
                        && r.autosave_renamed_ok(&id)?
                        && (yes
                            || update::confirm(
                                "This autosave was made on a branch that was renamed, and its starting version is in this branch. Restore it here? [y/N] ",
                            ));
                    let x = r.autosave_restore_as(&id, &paths, copy.as_deref(), renamed_ok)?;
                    warnings.extend(x.notes.clone());
                    let t = match (&x.copy_to, &x.kept_as) {
                        (Some(d), _) => format!("Wrote {} file(s) into {d}.", x.restored.len()),
                        (None, Some(k)) => format!(
                            "Restored {} file(s), removed {}. Your earlier work is kept as autosave {}; bring it back with `butler autosaves restore {}`.",
                            x.restored.len(),
                            x.removed.len(),
                            &k[..12],
                            &k[..12]
                        ),
                        (None, None) => format!(
                            "Restored {} file(s), removed {}.",
                            x.restored.len(),
                            x.removed.len()
                        ),
                    };
                    (serde_json::to_value(&x).unwrap_or_default(), t)
                }
                AutosavesCmd::Drop { id, yes } => {
                    if !yes && !update::confirm(&format!("Delete autosave {id}? [y/N] ")) {
                        return Err(Error::User(
                            "nothing deleted; run again with --yes to delete without asking".into(),
                        ));
                    }
                    let d = r.autosave_drop(&id)?;
                    let mut t = format!("Deleted autosave {}.", &d.id[..12]);
                    if let Some(n) = &d.note {
                        t.push_str(&format!("\n{n}"));
                    }
                    (json!({"dropped": d.id, "note": d.note}), t)
                }
            }
        }
        Cmd::Watch { interval } => {
            let r = repo(cli)?;
            let engine = r.engine("butler watch")?;
            let warning = r.pdf_setting_warning()?;
            if cli.json {
                warnings.extend(warning);
            } else {
                if let Some(w) = warning {
                    eprintln!("warning: {w}");
                }
                println!(
                    "Watching {}; saving after {interval} s without edits. Stop with Ctrl-C.",
                    r.root.display()
                );
            }
            let stop = std::sync::atomic::AtomicBool::new(false);
            engine.watch(
                std::time::Duration::from_secs(*interval),
                std::time::Duration::from_millis(500),
                &stop,
                &mut |m| {
                    if !cli.json {
                        println!("{m}");
                    }
                },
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
            *warnings = x.warnings.clone();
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
            *warnings = x.warnings.clone();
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
            *warnings = p.warnings.clone();
            let t = p.steps.join("\n");
            (serde_json::to_value(&p).unwrap_or_default(), t)
        }
        Cmd::Clone { folder, dest } => {
            let (r, p, w) = Repo::clone_from(folder, dest)?;
            *warnings = w;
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
            let mut t = format!(
                "{}{} object(s) packed, {} loose duplicate(s) removed, {} unreachable removed, {} unreachable kept (younger than 14 days)",
                if g.dry_run { "Dry run: " } else { "" },
                g.packed, g.already_packed_loose_removed, g.unreachable_removed, g.unreachable_kept_young
            );
            let rt = &g.retention;
            for w in rt.warnings.iter().filter(|w| Some(*w) != rt.note.as_ref()) {
                t.push_str(&format!("\nWarning: {w}"));
            }
            match &rt.note {
                Some(n) => t.push_str(&format!("\nRetention: {n}")),
                None if rt.removed.is_empty() => t.push_str(&format!(
                    "\nRetention: no autosave older than {} days",
                    rt.days
                )),
                None => {
                    let verb = if g.dry_run {
                        "would be removed"
                    } else {
                        "removed"
                    };
                    t.push_str(&format!(
                        "\nRetention: {} autosave(s) older than {} days {verb}:",
                        rt.removed.len(),
                        rt.days
                    ));
                    for a in &rt.removed {
                        t.push_str(&format!("\n  {} {}", &a.id[..12], a.message));
                    }
                }
            }
            (serde_json::to_value(&g).unwrap_or_default(), t)
        }
        Cmd::Revert {
            rev,
            paths,
            message,
            reason,
        } => {
            let r = repo(cli)?;
            let m = r.revert(rev, paths, message.as_deref(), reason.as_deref())?;
            undo_done(m, "Revert", "", cli.json.then_some(warnings))?
        }
        Cmd::Pick {
            rev,
            paths,
            message,
            reason,
        } => {
            let r = repo(cli)?;
            let m = r.cherry_pick(rev, paths, message.as_deref(), reason.as_deref())?;
            undo_done(m, "Pick", "", cli.json.then_some(warnings))?
        }
        Cmd::Stash { action, message } => {
            let r = repo(cli)?;
            let act = action.clone().unwrap_or(StashCmd::Push {
                message: message.clone(),
            });
            match act {
                StashCmd::Push { message: m } => {
                    let s = r.stash_push(m.as_deref())?;
                    (
                        serde_json::to_value(&s).unwrap_or_default(),
                        format!(
                            "Stashed the changes [{}]. The folder is back at the last version.",
                            &s.id[..12]
                        ),
                    )
                }
                StashCmd::List => {
                    let l = r.stash_list()?;
                    let text = if l.is_empty() {
                        "No stashes.".to_string()
                    } else {
                        l.iter()
                            .map(|s| format!("stash {}: {} [{}]", s.index, s.message, &s.id[..12]))
                            .collect::<Vec<_>>()
                            .join("\n")
                    };
                    (json!({"stashes": l}), text)
                }
                StashCmd::Pop { n, id } => {
                    let m = r.stash_pop(n.unwrap_or(0), id.as_deref())?;
                    undo_done(
                        m,
                        "Stash pop",
                        " The stash is kept until then; run `butler stash drop` once done.",
                        cli.json.then_some(warnings),
                    )?
                }
                StashCmd::Drop { n, id } => {
                    let id = r.stash_drop(n.unwrap_or(0), id.as_deref())?;
                    (
                        json!({"dropped": id}),
                        format!("Dropped stash [{}].", &id[..12]),
                    )
                }
            }
        }
        Cmd::Resolve { keep, paths } => {
            let r = repo(cli)?;
            let (mut helpers, mut left) = (vec![], 0);
            for path in paths {
                let done = match keep.as_deref() {
                    Some("mine") => r.resolve_keep(path, false)?,
                    Some(_) => r.resolve_keep(path, true)?,
                    None => r.resolve_conflict(path)?,
                };
                helpers.extend(done.0);
                left = done.1;
            }
            let t = if left == 0 {
                "All conflicts resolved. Run `butler commit -m \"...\"` to finish the merge."
                    .to_string()
            } else {
                format!("{left} conflict(s) left.")
            };
            (
                json!({"resolved": paths.first(), "resolved_paths": paths, "removed": helpers, "remaining": left}),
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
                date_rel(c.time, c.tz_offset_min),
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
            if c.parents.is_empty() {
                text += &format!(
                    "\n\nFirst version: everything in it is new. See what is in it: butler diff --root {}",
                    &id.to_hex()[..12]
                );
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
            *warnings = w;
            let text = format!("Restored {} file(s)", done.len());
            (json!({"restored": done}), text)
        }
        Cmd::Recover { discard, yes } => {
            let r = repo(cli)?;
            if *discard {
                if !*yes
                    && !update::confirm(
                        "This does not put anything back. It moves the kept originals and the record of the stopped change into a new folder next to your project (nothing is deleted) and lets Butler work again. No file of your project is changed. Go on? [y/N] ",
                    )
                {
                    return Err(Error::User(
                        "nothing was moved; run again with --yes to go on without asking".into(),
                    ));
                }
                return Ok(match r.discard_unfinished()? {
                    None => (
                        json!({"discarded": false, "nothing_to_do": true}),
                        "Nothing to recover: no change was stopped part-way.".to_string(),
                    ),
                    Some(d) => (
                        json!({"discarded": true, "moved_to": d.moved_to, "kept_folders": d.kept_folders, "note": d.note}),
                        format!(
                            "The record of the stopped change and {} folder(s) of kept originals are now in {}. Nothing was deleted and no project file was changed. {}",
                            d.kept_folders,
                            d.moved_to,
                            d.note.as_deref().unwrap_or(
                                "Butler works again; look at the folder with `butler status`."
                            )
                        ),
                    ),
                });
            }
            match r.recover_unfinished()? {
                None => (
                    json!({"recovered": false, "nothing_to_do": true}),
                    "Nothing to recover: no change was stopped part-way.".to_string(),
                ),
                Some(x) => {
                    let mut t = if x.finished {
                        format!(
                            "{} had already finished; nothing had to be put back. Its leftover record is cleaned up.",
                            x.what
                        )
                    } else {
                        format!(
                            "{} was stopped part-way. Put {} file(s) back, removed {} new file(s).",
                            x.what,
                            x.put_back.len(),
                            x.removed.len()
                        )
                    };
                    if !x.state_back.is_empty() {
                        t.push_str(&format!("\nAlso put back: {}.", x.state_back.join(", ")));
                    }
                    if x.left_alone > 0 {
                        t.push_str(&format!(
                            "\n{} entr{} for .git, .hg or .svn left alone: Butler never changes those.",
                            x.left_alone,
                            if x.left_alone == 1 { "y" } else { "ies" }
                        ));
                    }
                    for c in &x.your_copies {
                        t.push_str(&format!(
                            "\nYou had changed a file after the stop; your version is kept as {c}."
                        ));
                    }
                    if !x.already_gone.is_empty() {
                        t.push_str(&format!(
                            "\nYou deleted {} after the stop; it stays deleted.",
                            x.already_gone.join(", ")
                        ));
                    }
                    if !x.incomplete.is_empty() || !x.refused.is_empty() {
                        t.push_str(&format!(
                            "\nNot changed: {}. Their saved originals were not found or their entries are not safe, so Butler left them alone. Your saved versions are safe; look at them with `butler status`. Running `butler restore . --force` would bring every file back to the last saved version but would lose unsaved changes. If the record itself is the problem, `butler recover --discard` moves it away.",
                            x.incomplete.iter().chain(&x.refused).cloned().collect::<Vec<_>>().join(", ")
                        ));
                        return Err(Error::Integrity(t));
                    }
                    (serde_json::to_value(&x).unwrap_or_default(), t)
                }
            }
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
    Ok((v, text))
}

fn main() {
    // shortcut: a debug build's clap parser needs more than the 1 MB main-thread stack now that
    // `shell` has nested subcommands; a 16 MB worker thread covers debug and release builds alike.
    let worker = std::thread::Builder::new()
        .stack_size(16 << 20)
        .spawn(real_main)
        .expect("the butler worker thread could not start");
    if worker.join().is_err() {
        std::process::exit(101);
    }
}

fn real_main() {
    let cli = Cli::parse();
    let skip_check = cli.json || matches!(cli.cmd, Cmd::Update { .. } | Cmd::Install { .. });
    let notice = update::start_auto_check(skip_check);
    let mut warnings = vec![];
    let exit_code = match run(&cli, &mut warnings) {
        Ok((mut v, text)) => {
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
            let mut seen = std::collections::HashSet::new();
            let warnings: Vec<_> = warnings.iter().filter(|w| seen.insert(*w)).collect();
            if cli.json {
                println!(
                    "{}",
                    json!({"error": e.to_string(), "exit_code": e.exit_code(), "warnings": warnings})
                );
            } else {
                eprintln!("error: {e}");
                for w in warnings {
                    eprintln!("warning: {w}");
                }
            }
            Some(e.exit_code())
        }
    };
    update::finish_auto_check(notice, skip_check);
    if let Some(code) = exit_code {
        std::process::exit(code);
    }
}

/// `butler shell`: the File Explorer menu (Windows). Kept out of `run` so that function's stack frame stays small.
fn shell_cmd(action: &ShellCmd) -> Result<(Value, String), Error> {
    if !butler_shell::supported() {
        return Err(butler_shell::unsupported());
    }
    Ok(match action {
        ShellCmd::Install { alfred } => {
            let exe = match alfred {
                Some(p) => p.clone(),
                None => default_alfred()?,
            };
            let n = butler_shell::install(&exe)?;
            (
                json!({"installed": true, "alfred": exe.display().to_string(), "entries": n}),
                format!(
                    "Added {n} File Explorer menu entries for {}.",
                    exe.display()
                ),
            )
        }
        ShellCmd::Uninstall => {
            butler_shell::uninstall()?;
            (
                json!({"installed": false}),
                "Removed the File Explorer menu entries.".into(),
            )
        }
        ShellCmd::Status => {
            let s = butler_shell::status()?;
            let text = if s.installed {
                "The File Explorer menu is installed.".to_string()
            } else {
                format!(
                        "The File Explorer menu is not fully installed; missing: {}. Run `butler shell install`.",
                        s.missing.join(", ")
                    )
            };
            (
                json!({"installed": s.installed, "missing": s.missing}),
                text,
            )
        }
    })
}

/// The Alfred program installed next to this butler (the installer puts both in one folder).
fn default_alfred() -> Result<PathBuf, Error> {
    let dir = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(PathBuf::from))
        .unwrap_or_default();
    ["butler-desktop.exe", "alfred.exe"]
        .iter()
        .map(|n| dir.join(n))
        .find(|p| p.is_file())
        .ok_or_else(|| {
            Error::User(
                "Alfred was not found next to butler; pass --alfred <path to Alfred>".into(),
            )
        })
}

/// Output of revert, pick and stash pop. Conflicts stop with the guidance `merge` gives, plus `tail`.
fn undo_done(
    m: butler_core::MergeResult,
    verb: &str,
    tail: &str,
    json_warnings: Option<&mut Vec<String>>,
) -> Result<(Value, String), Error> {
    if m.outcome == "conflicts" {
        let mut t = format!("{verb} stopped: {} conflict(s).\n", m.conflicts.len());
        for c in &m.conflicts {
            t += &format!("  {}: {}\n", c.path, c.description);
            for h in &c.helpers {
                t += &format!("      see also {h}\n");
            }
        }
        t += "Open both files, combine by hand, then run `butler resolve <path>` for each. Then run `butler commit -m \"...\"`. To give up, run `butler merge --abort`.";
        if let Some(warnings) = json_warnings {
            warnings.extend(m.notes);
        } else {
            for note in &m.notes {
                t += &format!("\nnote: {note}");
            }
        }
        return Err(Error::Conflict(format!("{t}{tail}")));
    }
    let text = match &m.commit {
        Some(c) => format!("{verb}: [{}]", &c[..12]),
        None if m.outcome == "applied" => {
            format!("{verb}: changes are in the folder. Save them with `butler commit -m \"...\"`.")
        }
        None => format!("{verb}: nothing to change."),
    };
    let text = m.notes.iter().fold(text, |t, n| format!("{t}\nnote: {n}"));
    Ok((serde_json::to_value(&m).unwrap_or_default(), text))
}

/// One line of text for the terminal: newlines shown as " / ", at most 100 characters.
fn snippet(s: &str) -> String {
    let one = s.replace(['\n', '\r'], " / ");
    if one.chars().count() > 100 {
        format!("{}...", one.chars().take(100).collect::<String>())
    } else {
        one
    }
}
