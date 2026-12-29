//! install.sh (SPEC-007 FR-2 to FR-8, NFR-1, NFR-2, AC-2 to AC-4). Linux only. It runs a changed COPY of the script (local
//! web server instead of GitHub, version and SHA-256 filled in) with the shells named in INSTALL_SH_SHELLS (default: sh,dash,bash;
//! a name may hold arguments, for example "busybox ash"). The child gets a PATH of its own that holds links to the tools only,
//! and a throw-away HOME. The real internet, home folder and start files are never touched. No other crate is needed, so the file
//! can also be built alone with rustc. INSTALL_SH names the script when it is not at ../../install.sh.
#![cfg(target_os = "linux")]

use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    os::unix::{fs::symlink, fs::PermissionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

unsafe extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
}

static COUNT: AtomicU32 = AtomicU32::new(0);
const TOOLS: &[&str] = &[
    "uname",
    "id",
    "mkdir",
    "rmdir",
    "rm",
    "mv",
    "chmod",
    "mktemp",
    "grep",
    "dd",
    "truncate",
    "sed",
    "ln",
    "wc",
    "curl",
    "sha256sum",
    "sleep",
    "cat",
];

fn script_path() -> PathBuf {
    std::env::var_os("INSTALL_SH")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(option_env!("CARGO_MANIFEST_DIR").unwrap_or(".")).join("../../install.sh")
        })
}

struct D(PathBuf);
impl D {
    fn new() -> D {
        let n = COUNT.fetch_add(1, Ordering::SeqCst);
        let p = std::env::temp_dir().join(format!("install-sh-{}-{n}", std::process::id()));
        fs::create_dir_all(&p).unwrap();
        D(p)
    }
}
impl Drop for D {
    fn drop(&mut self) {
        let _ = Command::new("chmod")
            .args(["-R", "u+rwx"])
            .arg(&self.0)
            .status();
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn sha(b: &[u8]) -> String {
    let mut c = Command::new("sha256sum")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    if let Err(e) = c.stdin.take().unwrap().write_all(b) {
        assert_eq!(e.kind(), std::io::ErrorKind::BrokenPipe, "{e}");
    }
    let o = c.wait_with_output().unwrap();
    String::from_utf8(o.stdout)
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .to_string()
}

fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

fn uid() -> String {
    let o = Command::new("id").arg("-u").output().unwrap();
    String::from_utf8(o.stdout).unwrap().trim().to_string()
}

/// A test part that cannot run here: it says so, and with the variable CI set (a real test machine) it fails.
fn skipped(what: &str) {
    eprintln!("SKIPPED: {what}");
    assert!(
        std::env::var_os("CI").is_none(),
        "SKIPPED on a CI machine: {what}"
    );
}

/// The shells to test with. A name that was asked for and is missing is an error, not a skip.
fn shells() -> Vec<Vec<String>> {
    let asked = std::env::var("INSTALL_SH_SHELLS");
    let spec = asked.clone().unwrap_or_else(|_| "sh,dash,bash".into());
    let mut out = vec![];
    for s in spec.split(',') {
        let mut v: Vec<String> = s.split_whitespace().map(String::from).collect();
        if v.is_empty() {
            continue;
        }
        match which(&v[0]) {
            Some(p) => v[0] = p.to_string_lossy().to_string(),
            None if asked.is_ok() => panic!("the shell {} was asked for and is not there", v[0]),
            None => {
                // a missing bash is never a quiet skip on a CI machine; the other shells may be missing there
                if v[0] == "bash" {
                    skipped("the shell bash is not there");
                } else {
                    eprintln!("SKIPPED: the shell {} is not there", v[0]);
                }
                continue;
            }
        }
        eprintln!("shell: {}", v.join(" "));
        out.push(v);
    }
    out
}

/// What the fake release file prints.
fn fake(v: &str) -> Vec<u8> {
    format!("#!/bin/sh\ncase \"$1\" in --version) echo 'butler {v}';; hang) sleep 30;; esac\n")
        .into_bytes()
}

#[derive(Clone)]
enum R {
    Body(Vec<u8>),
    /// the connection ends before the announced length
    Short(Vec<u8>),
    /// sends the headers and then nothing, until the server is dropped
    Stall,
}

struct Server {
    port: u16,
    stop: Arc<AtomicBool>,
    hits: Arc<Mutex<Vec<String>>>,
}

fn answer(c: &mut TcpStream, r: Option<R>, stop: &AtomicBool) -> std::io::Result<()> {
    match r {
        Some(R::Body(b)) => {
            write!(
                c,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                b.len()
            )?;
            c.write_all(&b)
        }
        Some(R::Short(b)) => {
            write!(
                c,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                b.len() + 1000
            )?;
            c.write_all(&b)
        }
        Some(R::Stall) => {
            write!(
                c,
                "HTTP/1.1 200 OK\r\nContent-Length: 1000000\r\nConnection: close\r\n\r\n"
            )?;
            c.flush()?;
            for _ in 0..600 {
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Ok(())
        }
        None => {
            c.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
        }
    }
}

fn serve(routes: Vec<(String, R)>) -> Server {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let (stop, hits) = (
        Arc::new(AtomicBool::new(false)),
        Arc::new(Mutex::new(vec![])),
    );
    let (s, h) = (stop.clone(), hits.clone());
    std::thread::spawn(move || {
        for c in l.incoming() {
            if s.load(Ordering::SeqCst) {
                break;
            }
            let Ok(mut c) = c else { continue };
            let (routes, s, h) = (routes.clone(), s.clone(), h.clone());
            std::thread::spawn(move || {
                let mut buf = [0u8; 4096];
                let n = c.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req.split_whitespace().nth(1).unwrap_or("").to_string();
                h.lock().unwrap().push(path.clone());
                let r = routes
                    .iter()
                    .find(|(p, _)| *p == path)
                    .map(|(_, r)| r.clone());
                let _ = answer(&mut c, r, &s);
            });
        }
    });
    Server { port, stop, hits }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(("127.0.0.1", self.port));
    }
}

fn routes() -> Vec<(String, R)> {
    let mut v = vec![];
    for ver in ["1.2.3", "1.2.4", "1.0.0", "0.9.0"] {
        v.push((
            format!("/v{ver}/butler-{ver}-linux-x64"),
            R::Body(fake(ver)),
        ));
    }
    let sums = |v: &str, h: String| {
        R::Body(
            format!(
                "{}  other-file\n{h}  butler-{v}-linux-x64\n",
                "0".repeat(64)
            )
            .into_bytes(),
        )
    };
    v.push((
        "/v1.0.0/SHA256SUMS.txt".into(),
        sums("1.0.0", sha(&fake("1.0.0"))),
    ));
    v.push((
        "/v0.9.0/SHA256SUMS.txt".into(),
        sums("0.9.0", "1".repeat(64)),
    ));
    v.push((
        "/v1.2.5/butler-1.2.5-linux-x64".into(),
        R::Body(b"#!/bin/sh\nexit 1\n".to_vec()),
    ));
    v.push((
        "/v1.2.6/butler-1.2.6-linux-x64".into(),
        R::Short(fake("1.2.6")),
    ));
    v.push(("/v1.2.7/butler-1.2.7-linux-x64".into(), R::Stall));
    v
}

/// What a run may change: the fake tools, the shell variable, the PATH, the home folder.
#[derive(Default, Clone)]
struct O {
    omit: Vec<&'static str>,
    uname: Option<(&'static str, &'static str)>,
    uid0: bool,
    shell: String,
    nohome: bool,
    path: Vec<PathBuf>,
    stdin: bool,
    tmpdir: Option<PathBuf>,
    home: Option<PathBuf>,
    /// the third call of sha256sum (the check after the rewrite of a start file) waits: a file "waiting" appears, then 60 s;
    /// the fourth (the first one of the clean-up after a signal) waits 2 s, after a file "waiting2" appeared
    slow_sha: bool,
}

struct Out {
    ok: bool,
    text: String,
}

impl Out {
    fn good(&self) -> &Out {
        assert!(self.ok, "{}", self.text);
        self
    }
    fn bad(&self, msg: &str) {
        assert!(
            !self.ok,
            "it should have failed with '{msg}': {}",
            self.text
        );
        assert!(self.text.contains(msg), "missing '{msg}' in: {}", self.text);
    }
}

fn snap(root: &Path, dirs: bool) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(p: &Path, root: &Path, dirs: bool, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for e in fs::read_dir(p).unwrap() {
            let p = e.unwrap().path();
            let rel = p.strip_prefix(root).unwrap().to_path_buf();
            let m = fs::symlink_metadata(&p).unwrap();
            if m.is_symlink() {
                out.insert(
                    rel,
                    format!("L:{}", fs::read_link(&p).unwrap().display()).into_bytes(),
                );
            } else if m.is_dir() {
                if dirs {
                    out.insert(rel, b"D".to_vec());
                }
                walk(&p, root, dirs, out);
            } else {
                let mut b = b"F:".to_vec();
                b.extend(fs::read(&p).unwrap());
                out.insert(rel, b);
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, dirs, &mut out);
    out
}

struct E {
    d: D,
    home: PathBuf,
    srv: Server,
}

impl E {
    fn new() -> E {
        E::with(routes())
    }
    fn with(r: Vec<(String, R)>) -> E {
        let d = D::new();
        // a folder name with a space: the script must quote everything
        let home = d.0.join("ho me");
        fs::create_dir_all(home.join("Documents")).unwrap();
        fs::write(home.join("Documents/notes.txt"), "keep me").unwrap();
        fs::create_dir(d.0.join("tmp")).unwrap();
        E {
            d,
            home,
            srv: serve(r),
        }
    }
    /// Override both release pins in the test copy, even after a release has filled them.
    fn script(&self, fill: Option<(&str, &str)>, port: u16) -> PathBuf {
        let mut s = fs::read_to_string(script_path()).unwrap();
        for (from, to) in [
            (
                "https://github.com/M-Kalanithi-14/butler/releases/download",
                format!("http://127.0.0.1:{port}"),
            ),
            (
                "--proto '=https' --proto-redir '=https' --tlsv1.2 ",
                String::new(),
            ),
        ] {
            assert!(s.contains(from), "{from} is not in the script");
            s = s.replace(from, &to);
        }
        // a stalled download gives up after 5 seconds here instead of 30 (a script without the flag is not stopped: the stall test fails)
        s = s.replace("--speed-time 30 ", "--speed-time 5 ");
        let (v, h) = fill.unwrap_or(("@BUTLER_VERSION@", "@BUTLER_SHA256@"));
        for (key, value) in [("BV", v), ("BSHA", h)] {
            let prefix = format!("    {key}='");
            let mut lines = s.lines().filter(|line| line.starts_with(&prefix));
            let pin = lines.next().unwrap().to_owned();
            assert!(lines.next().is_none(), "duplicate {key}");
            s = s.replace(&pin, &format!("{prefix}{value}'"));
        }
        assert!(
            !s.contains("releases/download"),
            "the copy still points at GitHub"
        );
        let p = self.d.0.join(format!(
            "install-{}.sh",
            COUNT.fetch_add(1, Ordering::SeqCst)
        ));
        fs::write(&p, s).unwrap();
        p
    }
    fn ok(&self, v: &str) -> PathBuf {
        self.script(Some((v, &sha(&fake(v)))), self.srv.port)
    }
    fn stub(&self, o: &O) -> PathBuf {
        let s = self
            .d
            .0
            .join(format!("stub-{}", COUNT.fetch_add(1, Ordering::SeqCst)));
        fs::create_dir(&s).unwrap();
        for t in TOOLS.iter().filter(|t| !o.omit.contains(t)) {
            if let Some(p) = which(t) {
                symlink(p, s.join(t)).unwrap();
            }
        }
        let mut fakes = vec![];
        if let Some((sys, m)) = o.uname {
            fakes.push((
                "uname",
                format!("#!/bin/sh\ncase \"$1\" in -s) echo {sys};; -m) echo {m};; esac\n"),
            ));
        }
        if o.uid0 {
            fakes.push(("id", "#!/bin/sh\necho 0\n".to_string()));
        }
        if o.slow_sha {
            let d = self.d.0.display();
            let real = which("sha256sum").unwrap();
            fakes.push((
                "sha256sum",
                format!("#!/bin/sh\nn=$(cat '{d}/count' 2>/dev/null || echo 0); n=$((n+1)); echo $n >'{d}/count'\nif [ $n -eq 3 ]; then : >'{d}/waiting'; sleep 60; fi\nif [ $n -eq 4 ]; then : >'{d}/waiting2'; sleep 2; fi\nexec {} \"$@\"\n", real.display()),
            ));
        }
        for (n, body) in fakes {
            let _ = fs::remove_file(s.join(n));
            fs::write(s.join(n), body).unwrap();
            fs::set_permissions(s.join(n), fs::Permissions::from_mode(0o755)).unwrap();
        }
        s
    }
    fn cmd(&self, sh: &[String], script: &Path, o: &O, args: &[&str]) -> Command {
        let mut c = Command::new(&sh[0]);
        c.args(&sh[1..]);
        if o.stdin {
            c.args(["-s", "--"]).stdin(fs::File::open(script).unwrap());
        } else {
            c.arg(script).stdin(Stdio::null());
        }
        let path = std::env::join_paths([self.stub(o)].into_iter().chain(o.path.clone())).unwrap();
        c.args(args)
            .env_clear()
            .env("PATH", path)
            .env("SHELL", &o.shell)
            .env("TMPDIR", o.tmpdir.clone().unwrap_or(self.d.0.join("tmp")));
        if !o.nohome {
            c.env("HOME", o.home.as_ref().unwrap_or(&self.home));
        }
        c
    }
    fn run(&self, sh: &[String], script: &Path, o: &O, args: &[&str]) -> Out {
        let out = self.cmd(sh, script, o, args).output().unwrap();
        Out {
            ok: out.status.success(),
            text: format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            ),
        }
    }
    fn bin(&self) -> PathBuf {
        self.home.join(".local/bin/butler")
    }
    fn hits(&self) -> Vec<String> {
        self.srv.hits.lock().unwrap().clone()
    }
}

fn plain() -> O {
    O {
        shell: "/bin/bash".into(),
        ..O::default()
    }
}

fn default_dir_not_made(e: &E) {
    assert!(
        !e.home.join(".local").exists(),
        "the folder was left behind"
    );
}

#[test]
fn the_file_is_short_plain_and_all_code_is_in_functions() {
    let bytes = fs::read(script_path()).unwrap();
    assert!(bytes.is_ascii(), "not plain ASCII");
    let text = String::from_utf8(bytes).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines.len() <= 530, "{} lines", lines.len());
    assert_eq!(lines[0], "#!/bin/sh");
    assert_eq!(*lines.last().unwrap(), "main \"$@\" --script-complete");
    for l in &lines[..lines.len() - 1] {
        let top = !l.starts_with(char::is_whitespace) && !l.is_empty();
        assert!(
            !top || l.starts_with('#') || *l == "}" || l.ends_with("() {") || l.contains("() { "),
            "code outside a function: {l}"
        );
        assert!(
            !l.contains("sudo ")
                || l.contains("say ")
                || l.contains("die ")
                || l.starts_with('#')
                || l.contains("printf"),
            "sudo: {l}"
        );
    }
    for sh in shells() {
        let o = Command::new(&sh[0])
            .args(&sh[1..])
            .arg("-n")
            .arg(script_path())
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "{sh:?} -n: {}",
            String::from_utf8_lossy(&o.stderr)
        );
    }
    // shellcheck is run by the CI job as well; here only when it is installed
    if let Some(sc) = which("shellcheck") {
        let o = Command::new(sc)
            .args(["-s", "sh"])
            .arg(script_path())
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout));
    }
}

#[test]
fn help_lists_every_option() {
    let e = E::new();
    for sh in shells() {
        let r = e.run(&sh, &e.ok("1.2.3"), &plain(), &["--help"]);
        r.good();
        for o in [
            "--version",
            "--dir",
            "--no-path",
            "--force",
            "--uninstall",
            "--alfred",
            "--help",
        ] {
            assert!(r.text.contains(o), "{o}");
        }
        e.run(&sh, &e.ok("1.2.3"), &plain(), &["--nonsense"])
            .bad("Unknown option");
    }
    assert!(e.hits().is_empty());
}

#[test]
fn alfred_uses_the_checked_butler_even_in_a_pipe_and_never_receives_force() {
    let file = b"#!/bin/sh\ncase \"$*\" in\n\
        --version) echo 'butler 1.2.3';;\n\
        'install alfred --yes --from-install-sh') echo 'Alfred requested';;\n\
        *) exit 1;;\nesac\n";
    for sh in shells() {
        let e = E::with(vec![(
            "/v1.2.3/butler-1.2.3-linux-x64".into(),
            R::Body(file.to_vec()),
        )]);
        let script = e.script(Some(("1.2.3", &sha(file))), e.srv.port);
        let dir = e.home.join("custom bin");
        let args = ["--dir", dir.to_str().unwrap(), "--force", "--alfred"];
        let o = O {
            stdin: true,
            ..plain()
        };
        let r = e.run(&sh, &script, &o, &args);
        r.good();
        assert_eq!(r.text.matches("Alfred requested").count(), 1, "{}", r.text);
        assert_eq!(fs::read(dir.join("butler")).unwrap(), file);
    }
}

#[test]
fn a_failed_alfred_install_keeps_the_new_butler_and_path() {
    alfred_result("bad signature", false);
    alfred_result("no Alfred download for linux-x86_64", false);
}

#[cfg(feature = "test-hooks")]
#[test]
fn real_butler_skips_managed_and_offline_alfred() {
    let binary = fs::read(env!("CARGO_BIN_EXE_butler")).unwrap();
    let hash = sha(&binary);
    let sh = &shells()[0];
    for managed in [true, false] {
        let e = E::with(vec![(
            "/v1.2.3/butler-1.2.3-linux-x64".into(),
            R::Body(binary.clone()),
        )]);
        let script = e.script(Some(("1.2.3", &hash)), e.srv.port);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/alfred.json", listener.local_addr().unwrap());
        drop(listener);
        let mut cmd = e.cmd(sh, &script, &plain(), &["--alfred"]);
        cmd.env("CI", "1")
            .env("BUTLER_ALFRED_TEST_ROOT", &e.home)
            .env("BUTLER_ALFRED_UPDATE_URL", url);
        if managed {
            cmd.env("BUTLER_ALFRED_TEST_OWNER", "apt");
        }
        let out = cmd.output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        let reason = if managed { "apt install" } else { "connection" };
        assert!(out.status.success() && text.contains(reason), "{out:?}");
        assert_eq!(sha(&fs::read(e.bin()).unwrap()), hash);
        assert!(!e.home.join(".local/bin/alfred.AppImage").exists());
    }
}

#[test]
fn package_owned_alfred_is_a_note() {
    alfred_result("package manager owns Alfred", true);
}

#[test]
fn offline_alfred_is_a_note() {
    alfred_result("no network", true);
}

fn alfred_result(reason: &str, skipped: bool) {
    let script_body = format!("#!/bin/sh\n[ \"$1\" = --version ] && exit 0\necho '{reason}' >&2\n[ \"$*\" = 'install alfred --yes --from-install-sh' ] && exit {}\nexit 1\n", if skipped { 0 } else { 1 });
    let fail = script_body.as_bytes();
    for sh in shells() {
        for update in [false, true] {
            let mut r = routes();
            r.push((
                "/v2.0.0/butler-2.0.0-linux-x64".into(),
                R::Body(fail.to_vec()),
            ));
            let e = E::with(r);
            let script = e.script(Some(("2.0.0", &sha(fail))), e.srv.port);
            if update {
                e.run(&sh, &e.ok("1.2.3"), &plain(), &["--no-path"]).good();
            }
            let out = e.run(&sh, &script, &plain(), &["--alfred"]);
            assert!(out.text.contains(reason), "{}", out.text);
            if skipped {
                out.good();
            } else {
                out.bad("Retry with: butler install alfred");
                assert!(
                    out.text.contains("Butler remains installed."),
                    "{}",
                    out.text
                );
                assert!(out.text.find("Next:").unwrap() < out.text.find("Retry with:").unwrap());
            }
            assert_eq!(fs::read(e.bin()).unwrap(), fail);
            assert!(fs::read_to_string(e.home.join(".bashrc"))
                .unwrap()
                .contains(".local/bin"));
        }
    }
}

/// Install, update, uninstall: the home folder is byte-identical afterwards, including directories.
fn roundtrip(
    sh: &[String],
    shell: &str,
    rc: &str,
    initial: Option<&[u8]>,
    link: bool,
    stdin: bool,
) {
    let e = E::new();
    let rcp = e.home.join(rc);
    fs::create_dir_all(rcp.parent().unwrap()).unwrap();
    if let Some(c) = initial {
        if link {
            let t = e.home.join("dotfiles/target");
            fs::create_dir_all(t.parent().unwrap()).unwrap();
            fs::write(&t, c).unwrap();
            symlink(&t, &rcp).unwrap();
        } else {
            fs::write(&rcp, c).unwrap();
        }
    }
    let before = snap(&e.home, true);
    let o = O {
        shell: shell.into(),
        stdin,
        ..O::default()
    };
    let r = e.run(sh, &e.ok("1.2.3"), &o, &[]);
    r.good();
    assert!(
        r.text.contains(rc),
        "the start file is not named: {}",
        r.text
    );
    assert_eq!(fs::read(e.bin()).unwrap(), fake("1.2.3"));
    let marked = |e: &E| {
        fs::read_to_string(e.home.join(rc))
            .unwrap()
            .matches("# butler-install")
            .count()
    };
    assert_eq!(marked(&e), 1, "{rc}");
    // a second run updates and adds no second line
    e.run(sh, &e.ok("1.2.4"), &o, &[]).good();
    assert_eq!(fs::read(e.bin()).unwrap(), fake("1.2.4"));
    assert_eq!(marked(&e), 1);
    if link {
        assert!(
            fs::symlink_metadata(&rcp).unwrap().is_symlink(),
            "the link was replaced by a file"
        );
    }
    e.run(sh, &e.ok("1.2.4"), &o, &["--uninstall"]).good();
    assert!(!e.bin().exists());
    assert_eq!(snap(&e.home, true), before, "{sh:?} {rc}");
}

#[test]
fn install_update_uninstall_leave_the_start_files_as_they_were() {
    for (i, sh) in shells().iter().enumerate() {
        let b = "/usr/bin/bash";
        roundtrip(sh, b, ".bashrc", Some(b"alias a=b"), false, i == 0); // no line end; the script comes on stdin
        roundtrip(sh, b, ".bashrc", Some(b"alias a=b\n"), false, false);
        roundtrip(sh, b, ".bashrc", None, false, false); // made by the script: deleted again
        roundtrip(sh, b, ".bashrc", Some(b""), false, false); // empty before: stays there, empty
        roundtrip(sh, b, ".bashrc", Some(b"alias a=b"), true, false); // a link (dotfiles)
        roundtrip(sh, b, ".bashrc", Some(b"alias a=b\n"), true, false);
        roundtrip(sh, "/bin/zsh", ".zshrc", Some(b"x=1"), false, false);
        roundtrip(
            sh,
            "/usr/bin/fish",
            ".config/fish/config.fish",
            Some(b"set x 1\n"),
            false,
            false,
        );
        roundtrip(
            sh,
            "/usr/bin/fish",
            ".config/fish/config.fish",
            None,
            false,
            false,
        );
    }
}

#[test]
fn profile_login_shells_find_butler() {
    for (shell, program) in [("sh", "sh"), ("ash", "busybox"), ("dash", "dash")] {
        let Some(exe) = which(program) else {
            eprintln!("SKIPPED: {program} is not installed");
            continue;
        };
        let mut sh = vec![exe.display().to_string()];
        if program == "busybox" {
            sh.push("ash".into());
        }
        let e = E::new();
        let o = O {
            shell: format!("/bin/{shell}"),
            ..plain()
        };
        e.run(&sh, &e.ok("1.2.3"), &o, &[]).good();
        let out = Command::new(&sh[0])
            .args(&sh[1..])
            .args(["-l", "-c", "command -v butler"])
            .env_clear()
            .env("HOME", &e.home)
            .env("PATH", "/usr/local/bin:/usr/bin:/bin")
            .output()
            .unwrap();
        assert!(out.status.success(), "{shell}: {out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            e.bin().to_string_lossy(),
            "{shell}"
        );
    }
}

#[test]
fn uninstall_removes_only_new_empty_default_folders() {
    let sh = &shells()[0];
    for existing in [None, Some(".local"), Some(".local/bin")] {
        let e = E::new();
        if let Some(dir) = existing {
            fs::create_dir_all(e.home.join(dir)).unwrap();
        }
        let before = snap(&e.home, true);
        let script = e.ok("1.2.3");
        e.run(sh, &script, &plain(), &[]).good();
        e.run(sh, &script, &plain(), &["--uninstall"]).good();
        assert_eq!(snap(&e.home, true), before, "{existing:?}");
    }
    let e = E::new();
    let script = e.ok("1.2.3");
    e.run(sh, &script, &plain(), &[]).good();
    let other = e.home.join(".local/bin/other");
    fs::write(&other, "keep").unwrap();
    e.run(sh, &script, &plain(), &["--uninstall"]).good();
    assert_eq!(fs::read_to_string(other).unwrap(), "keep");
}

#[test]
fn path_choices() {
    let sh = &shells()[0];
    // --no-path: nothing written, the line is shown
    let e = E::new();
    let r = e.run(sh, &e.ok("1.2.3"), &plain(), &["--no-path"]);
    r.good();
    assert!(r.text.contains("export PATH="));
    assert!(!e.home.join(".bashrc").exists());
    // the folder is in PATH already: no line, no file
    let e = E::new();
    let o = O {
        path: vec![e.home.join(".local/bin")],
        ..plain()
    };
    let r = e.run(sh, &e.ok("1.2.3"), &o, &[]);
    r.good();
    assert!(
        !e.home.join(".bashrc").exists() && !r.text.contains("Added one line"),
        "{}",
        r.text
    );
    // an unknown shell: the line is shown, nothing is written
    let e = E::new();
    let r = e.run(
        sh,
        &e.ok("1.2.3"),
        &O {
            shell: "/bin/csh".into(),
            ..O::default()
        },
        &[],
    );
    r.good();
    assert!(r.text.contains("Could not tell which start file"));
    // --dir with a space, and its quoted line
    let e = E::new();
    let dir = e.home.join("my bin");
    let r = e.run(
        sh,
        &e.ok("1.2.3"),
        &plain(),
        &["--dir", dir.to_str().unwrap()],
    );
    r.good();
    assert_eq!(fs::read(dir.join("butler")).unwrap(), fake("1.2.3"));
    assert!(fs::read_to_string(e.home.join(".bashrc"))
        .unwrap()
        .contains(&format!("export PATH=\"{}:$PATH\"", dir.display())));
    e.run(sh, &e.ok("1.2.3"), &plain(), &["--dir", "relative/bin"])
        .bad("full path");
    // without HOME: refused, unless --dir and --no-path say everything
    let e = E::new();
    let o = O {
        nohome: true,
        ..plain()
    };
    e.run(sh, &e.ok("1.2.3"), &o, &[]).bad("HOME is not set");
    let d2 = e.d.0.join("elsewhere");
    e.run(
        sh,
        &e.ok("1.2.3"),
        &o,
        &["--dir", d2.to_str().unwrap(), "--no-path"],
    )
    .good();
    assert!(d2.join("butler").exists());
}

#[test]
fn an_unsigned_release_index_cannot_authorize_another_version() {
    let sh = &shells()[0];
    let e = E::new();
    e.run(sh, &e.ok("1.2.3"), &plain(), &["--version", "1.0.0"])
        .bad("No pinned checksum");
    assert!(e.hits().is_empty());
    default_dir_not_made(&e);
    // the same version as the script knows: no list is fetched
    let e = E::new();
    e.run(sh, &e.ok("1.2.3"), &plain(), &["--version", "1.2.3"])
        .good();
    assert!(!e.hits().iter().any(|h| h.contains("SHA256SUMS")));
    // a list with a wrong checksum, a bad version, a version without files
    let e = E::new();
    let before = snap(&e.home, true);
    e.run(sh, &e.ok("1.2.3"), &plain(), &["--version", "0.9.0"])
        .bad("No pinned checksum");
    e.run(sh, &e.ok("1.2.3"), &plain(), &["--version", "1.2"])
        .bad("three numbers");
    e.run(sh, &e.ok("1.2.3"), &plain(), &["--version", "../x"])
        .bad("three numbers");
    e.run(sh, &e.ok("1.2.3"), &plain(), &["--version", "7.7.7"])
        .bad("No pinned checksum");
    assert!(e.hits().is_empty());
    assert_eq!(snap(&e.home, true), before);
}

#[test]
fn every_failure_says_why_and_changes_nothing() {
    let mut uname_cases = vec![];
    for (s, m, msg) in [
        ("Darwin", "arm64", "does not run on Darwin"),
        ("Linux", "aarch64", "x86_64 only"),
        ("MINGW64_NT-10.0", "x86_64", "This is Windows"),
    ] {
        uname_cases.push((
            O {
                uname: Some((s, m)),
                ..plain()
            },
            msg,
        ));
    }
    for sh in shells() {
        let e = E::new();
        let good = e.sha_of("1.2.3");
        let mut cases: Vec<(PathBuf, O, Vec<String>, &str)> = vec![];
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let (s123, other) = (
            e.ok("1.2.3"),
            e.script(Some(("1.2.3", &"0".repeat(64))), e.srv.port),
        );
        cases.push((
            e.script(None, e.srv.port),
            plain(),
            args(&[]),
            "not the one from the website",
        ));
        cases.push((other, plain(), args(&[]), "does not match"));
        cases.push((
            e.script(Some(("1.2.5", &sha(b"#!/bin/sh\nexit 1\n"))), e.srv.port),
            plain(),
            args(&[]),
            "does not run",
        ));
        cases.push((
            e.script(Some(("1.2.6", &sha(&fake("1.2.6")))), e.srv.port),
            plain(),
            args(&[]),
            "did not finish",
        ));
        cases.push((
            e.script(Some(("9.9.9", &good)), e.srv.port),
            plain(),
            args(&[]),
            "did not finish",
        ));
        let dead = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        cases.push((
            e.script(Some(("1.2.3", &good)), dead),
            plain(),
            args(&[]),
            "did not finish",
        ));
        cases.push((
            s123.clone(),
            O {
                omit: vec!["curl"],
                ..plain()
            },
            args(&[]),
            "curl is not installed",
        ));
        cases.push((
            s123.clone(),
            O {
                omit: vec!["sha256sum"],
                ..plain()
            },
            args(&[]),
            "sha256sum is not installed",
        ));
        for (o, msg) in &uname_cases {
            cases.push((s123.clone(), o.clone(), args(&[]), *msg));
        }
        cases.push((
            s123.clone(),
            plain(),
            args(&["--alfred", "--uninstall"]),
            "cannot be used with --uninstall",
        ));
        let file = e.home.join("afile");
        fs::write(&file, "x").unwrap();
        cases.push((
            s123.clone(),
            plain(),
            vec!["--dir".into(), format!("{}/bin", file.display())],
            "Could not create",
        ));
        // a busybox that has the tools built in finds them without PATH, so a missing or a made-up tool does not show there
        let builtin = builtin_tools(&sh);
        for (script, o, a, msg) in cases {
            if builtin && (!o.omit.is_empty() || o.uname.is_some()) {
                continue;
            }
            let before = snap(&e.home, true);
            let a: Vec<&str> = a.iter().map(String::as_str).collect();
            e.run(&sh, &script, &o, &a).bad(msg);
            assert_eq!(snap(&e.home, true), before, "{msg}");
            assert_eq!(fs::read_dir(e.d.0.join("tmp")).unwrap().count(), 0);
        }
        default_dir_not_made(&e);
        // a folder without write access (a root user ignores the rights, so not then)
        if uid() != "0" {
            let ro = e.home.join("ro");
            fs::create_dir(&ro).unwrap();
            fs::set_permissions(&ro, fs::Permissions::from_mode(0o555)).unwrap();
            e.run(&sh, &s123, &plain(), &["--dir", ro.to_str().unwrap()])
                .bad("No write access");
            assert_eq!(fs::read_dir(&ro).unwrap().count(), 0);
        }
    }
}

impl E {
    fn sha_of(&self, v: &str) -> String {
        sha(&fake(v))
    }
}

#[test]
fn a_butler_that_something_else_installed_is_not_replaced_without_force() {
    for sh in shells() {
        // an own copy in the folder
        let e = E::new();
        fs::create_dir_all(e.home.join(".local/bin")).unwrap();
        fs::write(e.bin(), "mine").unwrap();
        let before = snap(&e.home, true);
        e.run(&sh, &e.ok("1.2.3"), &plain(), &[]).bad("--force");
        assert_eq!(snap(&e.home, true), before);
        // uninstall leaves it too
        e.run(&sh, &e.ok("1.2.3"), &plain(), &["--uninstall"])
            .good();
        assert_eq!(fs::read(e.bin()).unwrap(), b"mine");
        e.run(&sh, &e.ok("1.2.3"), &plain(), &["--force"]).good();
        assert_eq!(fs::read(e.bin()).unwrap(), fake("1.2.3"));
        // a copy somewhere else in PATH (a package, cargo)
        let e = E::new();
        let other = e.d.0.join("usr-bin");
        fs::create_dir(&other).unwrap();
        fs::write(other.join("butler"), "#!/bin/sh\n").unwrap();
        fs::set_permissions(other.join("butler"), fs::Permissions::from_mode(0o755)).unwrap();
        let o = O {
            path: vec![other.clone()],
            ..plain()
        };
        let before = snap(&e.home, true);
        let r = e.run(&sh, &e.ok("1.2.3"), &o, &[]);
        r.bad(&other.join("butler").display().to_string());
        assert_eq!(snap(&e.home, true), before);
        e.run(&sh, &e.ok("1.2.3"), &o, &["--force"]).good();
        // a second run of our own copy is an update, although the other butler is in PATH
        e.run(&sh, &e.ok("1.2.4"), &o, &[]).good();
        assert_eq!(fs::read(e.bin()).unwrap(), fake("1.2.4"));
    }
}

#[test]
fn a_running_butler_is_replaced_and_root_is_told() {
    let sh = &shells()[0];
    let e = E::new();
    e.run(sh, &e.ok("1.2.3"), &plain(), &[]).good();
    let mut running = Command::new(e.bin())
        .arg("hang")
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let r = e.run(
        sh,
        &e.ok("1.2.4"),
        &O {
            uid0: true,
            ..plain()
        },
        &[],
    );
    let _ = running.kill();
    let _ = running.wait();
    r.good();
    assert!(
        r.text.contains("root only") && r.text.contains("sudo is not used"),
        "{}",
        r.text
    );
    assert_eq!(fs::read(e.bin()).unwrap(), fake("1.2.4"));
}

#[test]
fn a_script_cut_anywhere_does_nothing() {
    let sh = &shells()[0];
    let e = E::new();
    e.run(sh, &e.ok("1.2.3"), &plain(), &[]).good();
    let hits = e.hits().len();
    let before = snap(&e.home, true);
    let full = fs::read(e.ok("1.2.4")).unwrap();
    let mut cuts: Vec<usize> = (0..full.len()).step_by(200).collect();
    // (minus 1 byte only drops the final line end: that is the whole script)
    cuts.extend((2..=60).map(|k| full.len() - k));
    for n in cuts {
        let p = e.d.0.join("cut.sh");
        fs::write(&p, &full[..n]).unwrap();
        for stdin in [false, true] {
            // arguments as a user gives them to "sh -s --", and none
            for a in [&["--uninstall"][..], &[], &["--version", "1.2.4"]] {
                let o = O { stdin, ..plain() };
                e.run(sh, &p, &o, a);
                assert_eq!(
                    snap(&e.home, true),
                    before,
                    "cut at {n}, stdin {stdin}, {a:?}"
                );
            }
        }
    }
    assert_eq!(e.hits().len(), hits, "a cut script went to the network");
}

fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "waited too long for {what}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn ctrl_c_and_terminate_clean_up() {
    for sh in shells() {
        for sig in [2, 15, 1] {
            let e = E::new();
            let s = e.script(Some(("1.2.7", &sha(b"x"))), e.srv.port);
            let mut child = e
                .cmd(&sh, &s, &plain(), &[])
                .process_group(0)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            wait_for("the download to start", || {
                e.hits().iter().any(|h| h.ends_with("linux-x64"))
            });
            std::thread::sleep(Duration::from_millis(300));
            // like the terminal: the signal goes to the whole group, curl too
            // SAFETY: plain system call with the group of a child that this test started
            unsafe { kill(-(child.id() as i32), sig) };
            wait_for("the script to end", || child.try_wait().unwrap().is_some());
            assert!(!child.try_wait().unwrap().unwrap().success());
            let mut said = String::new();
            child
                .stdout
                .take()
                .unwrap()
                .read_to_string(&mut said)
                .unwrap();
            no_shell_errors(&mut child);
            assert!(
                said.contains("Stopped.")
                    && said.contains("Nothing was installed")
                    && said.contains("again"),
                "{said}"
            );
            assert!(
                !e.home.join(".local").exists(),
                "{sh:?} signal {sig}: files were left behind"
            );
        }
    }
}

/// A busybox that has the tools built in finds them without PATH: a made-up or slow tool in PATH does not show there.
fn builtin_tools(sh: &[String]) -> bool {
    Command::new(&sh[0])
        .args(&sh[1..])
        .args(["-c", "command -v uname"])
        .env_clear()
        .env("PATH", "/nonexistent")
        .output()
        .unwrap()
        .status
        .success()
}

fn bashrc_lines(e: &E) -> Vec<String> {
    let t = fs::read_to_string(e.home.join(".bashrc")).unwrap_or_default();
    t.lines()
        .filter(|l| l.contains("# butler-install"))
        .map(String::from)
        .collect()
}

fn leftovers(e: &E) -> usize {
    fs::read_dir(&e.home)
        .unwrap()
        .filter(|f| {
            f.as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .contains("butler-")
        })
        .count()
}

#[test]
fn the_butler_line_of_another_folder_stays() {
    let sh = &shells()[0];
    let e = E::new();
    let (a, b) = (e.home.join("bin a"), e.home.join("bin b"));
    for d in [&a, &b] {
        e.run(
            sh,
            &e.ok("1.2.3"),
            &plain(),
            &["--dir", d.to_str().unwrap()],
        )
        .good();
    }
    assert_eq!(bashrc_lines(&e).len(), 2);
    e.run(
        sh,
        &e.ok("1.2.3"),
        &plain(),
        &["--uninstall", "--dir", b.to_str().unwrap()],
    )
    .good();
    let left = bashrc_lines(&e);
    assert!(left.len() == 1 && left[0].contains("bin a"), "{left:?}");
    assert!(a.join("butler").exists() && !b.join("butler").exists());
}

#[test]
fn bad_folder_names_are_refused() {
    let sh = &shells()[0];
    let e = E::new();
    let before = snap(&e.home, true);
    for (d, msg) in [
        ("/x/../y", ". or .."),
        ("/x/./y", ". or .."),
        ("/", "not allowed"),
        ("//", "not allowed"),
        ("/a\nb", "line break"),
        ("/a\"b", "quote"),
    ] {
        e.run(sh, &e.ok("1.2.3"), &plain(), &["--dir", d]).bad(msg);
        e.run(sh, &e.ok("1.2.3"), &plain(), &["--uninstall", "--dir", d])
            .bad(msg);
    }
    assert_eq!(snap(&e.home, true), before);
    // trailing slashes are only removed
    let d = format!("{}/t//", e.home.display());
    e.run(sh, &e.ok("1.2.3"), &plain(), &["--dir", &d, "--no-path"])
        .good();
    assert!(e.home.join("t/butler").exists());
}

#[test]
fn ownership_checks_never_execute_the_existing_file() {
    for sh in shells() {
        let e = E::new();
        e.run(&sh, &e.ok("1.2.3"), &plain(), &[]).good();
        let bin = e.bin();
        let put = |c: &str| {
            let _ = fs::remove_file(&bin);
            fs::write(&bin, c).unwrap();
            fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
        };
        let candidate = "#!/bin/sh\n: >\"$HOME/ran\"\n";
        put(candidate);
        e.run(&sh, &e.ok("1.2.4"), &plain(), &[]).good();
        assert!(!e.home.join("ran").exists());
        put(candidate);
        e.run(&sh, &e.ok("1.2.4"), &plain(), &["--uninstall"])
            .good();
        assert!(!bin.exists() && !e.home.join("ran").exists());
        e.run(&sh, &e.ok("1.2.3"), &plain(), &[]).good();
        // a link, also a dangling one, is something else
        for target in [e.d.0.join("nowhere"), e.d.0.join("real")] {
            fs::write(e.d.0.join("real"), fake("1.2.3")).unwrap();
            fs::set_permissions(e.d.0.join("real"), fs::Permissions::from_mode(0o755)).unwrap();
            let _ = fs::remove_file(&bin);
            symlink(&target, &bin).unwrap();
            e.run(&sh, &e.ok("1.2.4"), &plain(), &[]).bad("--force");
            e.run(&sh, &e.ok("1.2.4"), &plain(), &["--uninstall"])
                .good();
            assert!(fs::symlink_metadata(&bin).unwrap().is_symlink());
        }
        // --force takes it over; a file that "butler update" replaced is ours and is updated without --force
        e.run(&sh, &e.ok("1.2.4"), &plain(), &["--force"]).good();
        assert_eq!(fs::read(&bin).unwrap(), fake("1.2.4"));
        put("#!/bin/sh\necho 'butler 9.9.9'\n");
        e.run(&sh, &e.ok("1.2.3"), &plain(), &[]).good();
        assert_eq!(fs::read(&bin).unwrap(), fake("1.2.3"));
    }
}

#[test]
fn the_marker_goes_again_when_the_file_cannot_be_placed() {
    let sh = &shells()[0];
    let e = E::new();
    let before = snap(&e.home, true);
    e.run(
        sh,
        &e.ok("1.2.3"),
        &O {
            omit: vec!["mv"],
            ..plain()
        },
        &[],
    )
    .bad("Could not place");
    assert_eq!(snap(&e.home, true), before);
    default_dir_not_made(&e);
}

#[test]
fn a_folder_named_butler_is_never_touched() {
    let sh = &shells()[0];
    let e = E::new();
    fs::create_dir_all(e.bin()).unwrap();
    fs::write(e.bin().join("x"), "keep").unwrap();
    let before = snap(&e.home, true);
    for a in [
        &["--force"][..],
        &[],
        &["--uninstall"],
        &["--uninstall", "--force"],
    ] {
        e.run(sh, &e.ok("1.2.3"), &plain(), a).bad("is a folder");
        assert_eq!(snap(&e.home, true), before, "{a:?}");
    }
}

#[test]
fn a_download_that_stalls_gives_up() {
    let sh = &shells()[0];
    let e = E::new();
    let before = snap(&e.home, true);
    let t = Instant::now();
    let s = e.script(Some(("1.2.7", &sha(b"x"))), e.srv.port);
    e.run(sh, &s, &plain(), &[]).bad("did not finish");
    assert!(t.elapsed() < Duration::from_secs(30));
    assert_eq!(snap(&e.home, true), before);
}

#[test]
fn a_start_file_that_cannot_be_written_is_not_reported_as_changed() {
    if uid() == "0" {
        eprintln!("root ignores file rights: skipped, the full disk tests cover the same code");
        return;
    }
    for sh in shells() {
        let e = E::new();
        let rc = e.home.join(".bashrc");
        fs::write(&rc, "alias a=b\n").unwrap();
        fs::set_permissions(&rc, fs::Permissions::from_mode(0o444)).unwrap();
        let r = e.run(&sh, &e.ok("1.2.3"), &plain(), &[]);
        r.good();
        assert!(
            r.text.contains("Could not change") && r.text.contains("export PATH="),
            "{}",
            r.text
        );
        assert_eq!(fs::read_to_string(&rc).unwrap(), "alias a=b\n");
        // our line is in the file, which is read-only now
        fs::set_permissions(&rc, fs::Permissions::from_mode(0o644)).unwrap();
        e.run(&sh, &e.ok("1.2.3"), &plain(), &["--force"]).good();
        let full = fs::read(&rc).unwrap();
        fs::set_permissions(&rc, fs::Permissions::from_mode(0o444)).unwrap();
        let r = e.run(&sh, &e.ok("1.2.3"), &plain(), &["--uninstall"]);
        r.bad("still in it");
        assert!(
            r.text.contains("# butler-install"),
            "the line is not shown: {}",
            r.text
        );
        assert_eq!(fs::read(&rc).unwrap(), full);
        assert_eq!(leftovers(&e), 0);
    }
}

struct Mnt(PathBuf);
impl Drop for Mnt {
    fn drop(&mut self) {
        let _ = Command::new("umount").arg(&self.0).status();
    }
}

/// A small tmpfs, only as root. INSTALL_SH_NEED_TMPFS makes a missing one an error (the CI sets it for root).
fn tmpfs(e: &E, kb: u32) -> Option<Mnt> {
    let p =
        e.d.0
            .join(format!("small-{}", COUNT.fetch_add(1, Ordering::SeqCst)));
    fs::create_dir(&p).unwrap();
    let ok = uid() == "0"
        && Command::new("mount")
            .args(["-t", "tmpfs", "-o", &format!("size={kb}k"), "tmpfs"])
            .arg(&p)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
    if ok {
        return Some(Mnt(p));
    }
    assert!(
        std::env::var_os("INSTALL_SH_NEED_TMPFS").is_none(),
        "no tmpfs could be mounted"
    );
    eprintln!("no tmpfs: test skipped");
    None
}

#[test]
fn a_full_disk_stops_the_download_and_leaves_nothing() {
    let mut big = b"#!/bin/sh\n".to_vec();
    big.extend(std::iter::repeat_n(b'#', 300_000));
    let e = E::with(vec![(
        "/v2.0.0/butler-2.0.0-linux-x64".into(),
        R::Body(big.clone()),
    )]);
    let Some(m) = tmpfs(&e, 100) else { return };
    let s = e.script(Some(("2.0.0", &sha(&big))), e.srv.port);
    for sh in shells() {
        let d = m.0.join("bin");
        e.run(
            &sh,
            &s,
            &plain(),
            &["--dir", d.to_str().unwrap(), "--no-path"],
        )
        .bad("did not finish");
        assert_eq!(
            fs::read_dir(&m.0).unwrap().count(),
            0,
            "{sh:?}: files or folders were left on the full disk"
        );
    }
}

#[test]
fn a_full_tmp_never_cuts_a_start_file() {
    for sh in shells() {
        let e = E::new();
        let Some(m) = tmpfs(&e, 16) else { return };
        let rc = e.home.join(".bashrc");
        let old = "alias a=b\n".repeat(2000);
        fs::write(&rc, &old).unwrap();
        let small = O {
            tmpdir: Some(m.0.clone()),
            ..plain()
        };
        // install appends in place, the small tmp does not matter
        e.run(&sh, &e.ok("1.2.3"), &small, &[]).good();
        let full = fs::read(&rc).unwrap();
        assert!(full.starts_with(old.as_bytes()) && full.len() > old.len());
        let r = e.run(&sh, &e.ok("1.2.3"), &small, &["--uninstall"]);
        r.bad("still in it");
        assert_eq!(fs::read(&rc).unwrap(), full);
        assert_eq!(leftovers(&e), 0);
        assert_eq!(
            fs::read_dir(&m.0).unwrap().count(),
            0,
            "temporary files were left"
        );
    }
}

#[test]
fn a_signal_during_the_rewrite_puts_the_old_start_file_back() {
    for sh in shells() {
        for (sig, twice) in [(2, false), (15, false), (2, true), (15, true)] {
            if builtin_tools(&sh) {
                continue;
            }
            let e = E::new();
            let rc = e.home.join(".bashrc");
            fs::write(&rc, "alias a=b\n").unwrap();
            e.run(&sh, &e.ok("1.2.3"), &plain(), &[]).good();
            let full = fs::read(&rc).unwrap();
            let o = O {
                slow_sha: true,
                ..plain()
            };
            let mut child = e
                .cmd(&sh, &e.ok("1.2.3"), &o, &["--uninstall"])
                .process_group(0)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            wait_for("the check after the write", || {
                e.d.0.join("waiting").exists()
            });
            assert_ne!(
                fs::read(&rc).unwrap(),
                full,
                "the new content was not written yet"
            );
            // SAFETY: plain system call with the group of a child that this test started
            unsafe { kill(-(child.id() as i32), sig) };
            if twice {
                // a second signal while the script puts the old content back must change nothing
                wait_for("the clean-up", || e.d.0.join("waiting2").exists());
                // SAFETY: as above
                unsafe { kill(-(child.id() as i32), sig) };
            }
            wait_for("the script to end", || child.try_wait().unwrap().is_some());
            let mut said = String::new();
            child
                .stdout
                .take()
                .unwrap()
                .read_to_string(&mut said)
                .unwrap();
            no_shell_errors(&mut child);
            assert!(
                said.contains("Stopped.") && said.contains("removal"),
                "{said}"
            );
            assert_eq!(
                fs::read(&rc).unwrap(),
                full,
                "{sh:?} signal {sig} twice {twice}"
            );
            assert_eq!(leftovers(&e), 0);
            assert_eq!(
                fs::read_dir(e.d.0.join("tmp")).unwrap().count(),
                0,
                "temporary files were left"
            );
        }
    }
}

#[test]
fn a_dangling_link_as_start_file_is_never_deleted() {
    let sh = &shells()[0];
    let e = E::new();
    let rc = e.home.join(".bashrc");
    fs::create_dir(e.home.join("dot")).unwrap();
    symlink(e.home.join("dot/rc"), &rc).unwrap();
    e.run(sh, &e.ok("1.2.3"), &plain(), &[]).good();
    assert!(fs::symlink_metadata(&rc).unwrap().is_symlink());
    e.run(sh, &e.ok("1.2.3"), &plain(), &["--uninstall"]).good();
    assert!(
        fs::symlink_metadata(&rc).unwrap().is_symlink(),
        "the link is gone"
    );
}

#[test]
fn a_butler_that_cannot_be_removed_is_said_and_the_exit_code_is_not_0() {
    if uid() == "0" {
        return;
    }
    let sh = &shells()[0];
    let e = E::new();
    e.run(sh, &e.ok("1.2.3"), &plain(), &[]).good();
    let dir = e.home.join(".local/bin");
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
    e.run(sh, &e.ok("1.2.3"), &plain(), &["--uninstall"])
        .bad("Could not remove");
    assert!(e.bin().exists());
}

#[test]
fn a_full_disk_under_the_start_file_is_said_and_nothing_is_lost() {
    let e = E::new();
    let Some(m) = tmpfs(&e, 8) else { return };
    // the start file fills one page of the tmpfs and a second file the other: no room to append
    let rc = m.0.join(".bashrc");
    let old = "alias a=b\n".repeat(409) + "12345\n";
    assert_eq!(old.len(), 4096);
    fs::write(&rc, &old).unwrap();
    fs::write(m.0.join("filler"), vec![b'x'; 4096]).unwrap();
    for sh in shells() {
        let o = O {
            home: Some(m.0.clone()),
            ..plain()
        };
        let d =
            e.d.0
                .join(format!("bin-{}", COUNT.fetch_add(1, Ordering::SeqCst)));
        let r = e.run(&sh, &e.ok("1.2.3"), &o, &["--dir", d.to_str().unwrap()]);
        r.good();
        assert!(
            r.text.contains("not all of the line arrived") && r.text.contains("# butler-install"),
            "{}",
            r.text
        );
        assert!(fs::read(&rc).unwrap().starts_with(old.as_bytes()));
    }
}

/// What a bash login shell finds (SSH, some terminals): it reads the first of .bash_profile, .bash_login, .profile, not .bashrc.
fn login_bash_finds(e: &E) -> Option<bool> {
    let Some(bash) = which("bash") else {
        skipped("a bash login shell needs bash");
        return None;
    };
    let out = Command::new(bash)
        .args(["-l", "-c", "command -v butler"])
        .env_clear()
        .env("HOME", &e.home)
        .env("PATH", "/usr/local/bin:/usr/bin:/bin")
        .output()
        .unwrap();
    Some(
        String::from_utf8_lossy(&out.stdout)
            .trim()
            .ends_with(".local/bin/butler"),
    )
}

#[test]
fn a_bash_login_shell_finds_butler_too() {
    const DEBIAN: &str = "if [ -n \"$BASH_VERSION\" ]; then\n    # include .bashrc if it exists\n    if [ -f \"$HOME/.bashrc\" ]; then\n        . \"$HOME/.bashrc\"\n    fi\nfi\n";
    const LOADS: &str = "if [ -f \"$HOME/.bashrc\" ]; then . \"$HOME/.bashrc\"; fi\n";
    // (name, start files before, files that must hold the line afterwards, files that must stay without it)
    type Case = (
        &'static str,
        Vec<(&'static str, &'static str)>,
        Vec<&'static str>,
        Vec<&'static str>,
    );
    let cases: Vec<Case> = vec![
        (
            "no file at all: .profile is made, never .bash_profile",
            vec![],
            vec![".bashrc", ".profile"],
            vec![".bash_profile", ".bash_login"],
        ),
        (
            ".profile that does not load .bashrc",
            vec![(".profile", "echo hi\n")],
            vec![".bashrc", ".profile"],
            vec![".bash_profile"],
        ),
        (
            ".profile that loads .bashrc",
            vec![(".profile", LOADS)],
            vec![".bashrc"],
            vec![".profile", ".bash_profile"],
        ),
        (
            ".bash_profile without .bashrc beside a .profile",
            vec![(".bash_profile", "echo hi"), (".profile", "x\n")],
            vec![".bashrc", ".bash_profile"],
            vec![".profile"],
        ),
        (
            ".bash_profile that loads .bashrc",
            vec![(".bash_profile", LOADS), (".profile", "x\n")],
            vec![".bashrc"],
            vec![".bash_profile", ".profile"],
        ),
        (
            ".bash_login only",
            vec![(".bash_login", "echo hi\n")],
            vec![".bashrc", ".bash_login"],
            vec![".bash_profile", ".profile"],
        ),
        (
            "a comment that names .bashrc",
            vec![(".bash_profile", "# I do not load .bashrc here\necho hi\n")],
            vec![".bashrc", ".bash_profile"],
            vec![".profile"],
        ),
        (
            "[ -f ~/.bashrc ] && . ~/.bashrc",
            vec![(".bash_profile", "[ -f ~/.bashrc ] && . ~/.bashrc\n")],
            vec![".bashrc"],
            vec![".bash_profile", ".profile"],
        ),
        (
            "source \"$HOME/.bashrc\"",
            vec![(".profile", "source \"$HOME/.bashrc\"\n")],
            vec![".bashrc"],
            vec![".profile", ".bash_profile"],
        ),
        (
            "the form of Debian",
            vec![(".profile", DEBIAN)],
            vec![".bashrc"],
            vec![".profile", ".bash_profile"],
        ),
        (
            "another .bashrc (not the one of the home folder)",
            vec![(".profile", ". /etc/bash.bashrc\n")],
            vec![".bashrc", ".profile"],
            vec![".bash_profile"],
        ),
        (
            "a comment after a command",
            vec![(".bash_profile", "echo hi # . ~/.bashrc\n")],
            vec![".bashrc", ".bash_profile"],
            vec![".profile"],
        ),
        (
            ".bash_profile loads .profile, which loads .bashrc: in doubt the line is added",
            vec![
                (".bash_profile", ". ~/.profile\n"),
                (".profile", "[ -f ~/.bashrc ] && . ~/.bashrc\n"),
            ],
            vec![".bashrc", ".bash_profile"],
            vec![".profile"],
        ),
        (
            "a test of .bashrc without loading it",
            vec![(
                ".profile",
                "if [ -f \"$HOME/.bashrc\" ]; then echo yes; fi\n",
            )],
            vec![".bashrc", ".profile"],
            vec![".bash_profile"],
        ),
    ];
    for sh in shells() {
        for (name, files, with, without) in &cases {
            let e = E::new();
            for (f, c) in files {
                fs::write(e.home.join(f), c).unwrap();
            }
            let before = snap(&e.home, true);
            e.run(&sh, &e.ok("1.2.3"), &plain(), &[]).good();
            let count = |f: &str| {
                fs::read_to_string(e.home.join(f))
                    .unwrap_or_default()
                    .matches("# butler-install")
                    .count()
            };
            for f in with {
                assert_eq!(count(f), 1, "{name}: {f}");
            }
            for f in without {
                assert_eq!(count(f), 0, "{name}: {f}");
            }
            if let Some(found) = login_bash_finds(&e) {
                assert!(found, "{name}: a login shell does not find butler");
            }
            // a second run adds nothing, the uninstall takes out every line and the files that the script made
            e.run(&sh, &e.ok("1.2.4"), &plain(), &[]).good();
            for f in with {
                assert_eq!(count(f), 1, "{name}: {f} after the second run");
            }
            e.run(&sh, &e.ok("1.2.3"), &plain(), &["--uninstall"])
                .good();
            assert_eq!(snap(&e.home, true), before, "{name}");
        }
        // zsh and fish read their one start file in every interactive shell: the bash login files stay as they are
        for (shell, dir) in [("/bin/zsh", ""), ("/usr/bin/fish", ".config/fish")] {
            let e = E::new();
            fs::create_dir_all(e.home.join(dir)).unwrap();
            let o = O {
                shell: shell.into(),
                ..O::default()
            };
            e.run(&sh, &e.ok("1.2.3"), &o, &[]).good();
            assert!(
                !e.home.join(".profile").exists() && !e.home.join(".bash_profile").exists(),
                "{shell}"
            );
        }
    }
}

/// A folder that only a start file names: the start file, and a butler (ours with the marker, or not ours).
fn found_dir(e: &E, ours: bool) -> PathBuf {
    let d = e.home.join("my bin");
    fs::create_dir_all(&d).unwrap();
    let b = d.join("butler");
    fs::write(
        &b,
        if ours {
            fake("1.2.3")
        } else {
            b"#!/bin/sh\necho other\n".to_vec()
        },
    )
    .unwrap();
    fs::set_permissions(&b, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(d.join(".butler-install-sh"), "").unwrap();
    fs::write(
        e.home.join(".bashrc"),
        format!(
            "alias a=b\nexport PATH=\"{}:$PATH\" # butler-install\n",
            d.display()
        ),
    )
    .unwrap();
    d
}

fn confirmed(e: &E, sh: &[String], args: &[&str]) -> Out {
    let input = e.d.0.join("answer");
    fs::write(&input, "yes\n").unwrap();
    let out = e
        .cmd(sh, &e.ok("1.2.3"), &plain(), args)
        .stdin(fs::File::open(input).unwrap())
        .output()
        .unwrap();
    let text = String::from_utf8(out.stdout).unwrap() + &String::from_utf8(out.stderr).unwrap();
    assert!(text.contains("[y/N]"), "{text}");
    Out {
        ok: out.status.success(),
        text,
    }
}

#[test]
fn a_refused_uninstall_prints_commands_with_the_found_folder() {
    for sh in shells() {
        let e = E::new();
        let d = found_dir(&e, false);
        let before = snap(&e.home, true);
        let r = e.run(&sh, &e.ok("1.2.3"), &plain(), &["--uninstall"]);
        r.bad(&format!("--dir '{}' --uninstall --force", d.display()));
        assert_eq!(snap(&e.home, true), before);
        let r = confirmed(
            &e,
            &sh,
            &["--dir", d.to_str().unwrap(), "--uninstall", "--force"],
        );
        r.good();
        assert!(!d.join("butler").exists(), "{}", r.text);
    }
}

#[test]
fn force_needs_confirmation_in_a_folder_that_only_a_start_file_names() {
    for sh in shells() {
        let e = E::new();
        let d = found_dir(&e, true);
        let before = snap(&e.home, true);
        let r = e.run(&sh, &e.ok("1.2.3"), &plain(), &["--uninstall", "--force"]);
        r.bad("Nothing was changed");
        assert!(r.text.contains("[y/N]"));
        assert_eq!(snap(&e.home, true), before);
        confirmed(&e, &sh, &["--uninstall", "--force"]).good();
        assert!(!d.join("butler").exists() && !d.join(".butler-install-sh").exists());
        assert_eq!(fs::read(e.home.join(".bashrc")).unwrap(), b"alias a=b\n");
    }
}

#[test]
fn a_butler_line_changed_by_hand_does_not_stop_the_uninstall() {
    for sh in shells() {
        let e = E::new();
        let d = found_dir(&e, true);
        let rc = e.home.join(".bashrc");
        let line = fs::read_to_string(&rc)
            .unwrap()
            .replace("alias a=b\n", "export PATH=\"foo\" # butler-install\n");
        fs::write(&rc, &line).unwrap();
        let r = confirmed(&e, &sh, &["--uninstall", "--force"]);
        r.good();
        assert!(r.text.contains("changed by hand"), "{}", r.text);
        assert!(!d.join("butler").exists(), "{}", r.text);
        assert_eq!(
            fs::read_to_string(&rc).unwrap(),
            "export PATH=\"foo\" # butler-install\n"
        );
        // only a hand-made line: nothing to find, the default folder is named
        let r = e.run(&sh, &e.ok("1.2.3"), &plain(), &["--uninstall"]);
        r.good();
        assert!(
            r.text.contains("changed by hand") && r.text.contains(".local/bin"),
            "{}",
            r.text
        );
    }
}

#[test]
fn an_uninstall_without_sha256sum_changes_no_start_file() {
    for sh in shells() {
        if builtin_tools(&sh) {
            continue;
        }
        let e = E::new();
        e.run(&sh, &e.ok("1.2.3"), &plain(), &[]).good();
        let rc = e.home.join(".bashrc");
        let full = fs::read(&rc).unwrap();
        let o = O {
            omit: vec!["sha256sum"],
            ..plain()
        };
        let r = e.run(&sh, &e.ok("1.2.3"), &o, &["--uninstall"]);
        r.bad("Could not change");
        assert_eq!(fs::read(&rc).unwrap(), full);
        assert_eq!(leftovers(&e), 0);
    }
}

#[test]
fn the_next_step_is_a_new_terminal_only_when_the_path_changed() {
    let sh = &shells()[0];
    let e = E::new();
    let r = e.run(sh, &e.ok("1.2.3"), &plain(), &[]);
    r.good();
    assert!(r.text.contains("open a new terminal window"), "{}", r.text);
    let e = E::new();
    let o = O {
        path: vec![e.home.join(".local/bin")],
        ..plain()
    };
    let r = e.run(sh, &e.ok("1.2.3"), &o, &[]);
    r.good();
    assert!(
        r.text.contains("Next: type  butler --help") && !r.text.contains("new terminal"),
        "{}",
        r.text
    );
}

#[test]
fn a_start_file_that_is_a_folder_is_left_alone() {
    for sh in shells() {
        let e = E::new();
        fs::create_dir(e.home.join(".bashrc")).unwrap();
        let r = e.run(&sh, &e.ok("1.2.3"), &plain(), &[]);
        r.good();
        assert!(r.text.contains("Could not change"), "{}", r.text);
        e.run(&sh, &e.ok("1.2.3"), &plain(), &["--uninstall"])
            .good();
        assert!(e.home.join(".bashrc").is_dir());
        assert!(!e.bin().exists());
    }
}

#[test]
fn messages_name_the_next_step() {
    let sh = &shells()[0];
    let e = E::new();
    let raw = "https://raw.githubusercontent.com/M-Kalanithi-14/butler/main/install.sh";
    let site = "https://github.com/M-Kalanithi-14/butler";
    // the full command, also in --help, where a saved script does not exist
    let r = e.run(sh, &e.ok("1.2.3"), &plain(), &["--help"]);
    r.good();
    for o in ["--uninstall", "--force"] {
        assert!(
            r.text.contains(&format!("curl -fsSL {raw} | sh -s -- {o}")),
            "{o}: {}",
            r.text
        );
    }
    // a copy without a release
    let r = e.run(sh, &e.script(None, e.srv.port), &plain(), &[]);
    r.bad("not the one from the website");
    assert!(r.text.contains(raw), "{}", r.text);
    // a damaged download, and a file that does not run
    let r = e.run(
        sh,
        &e.script(Some(("1.2.3", &"0".repeat(64))), e.srv.port),
        &plain(),
        &[],
    );
    r.bad("damaged or was changed");
    assert!(
        r.text.contains("Try again") && r.text.contains(&format!("{site}/issues")),
        "{}",
        r.text
    );
    let r = e.run(
        sh,
        &e.script(Some(("1.2.5", &sha(b"#!/bin/sh\nexit 1\n"))), e.srv.port),
        &plain(),
        &[],
    );
    r.bad("does not run on this computer");
    assert!(
        r.text.contains("64-bit Linux") && r.text.contains(&format!("{site}\n")),
        "{}",
        r.text
    );
    assert!(e
        .run(sh, &e.ok("1.2.3"), &plain(), &["--help"])
        .text
        .contains("PATH line (the line that lets the terminal find butler)"));
    // a foreign butler: the whole command with --force
    fs::create_dir_all(e.home.join(".local/bin")).unwrap();
    fs::write(e.bin(), "mine").unwrap();
    let r = e.run(sh, &e.ok("1.2.3"), &plain(), &[]);
    r.bad("--force");
    assert!(
        r.text
            .contains(&format!("curl -fsSL {raw} | sh -s -- --force")),
        "{}",
        r.text
    );
    // no start file known: what a start file and the PATH are, and the candidates
    let e = E::new();
    let r = e.run(
        sh,
        &e.ok("1.2.3"),
        &O {
            shell: "/bin/csh".into(),
            ..O::default()
        },
        &[],
    );
    r.good();
    for w in [
        "PATH",
        "start file",
        "~/.bashrc",
        "~/.zshrc",
        "~/.config/fish/config.fish",
    ] {
        assert!(r.text.contains(w), "{w}: {}", r.text);
    }
}

/// Reads what the shell said on standard error: a trap that cannot run shows up here ("unexpected EOF while looking for matching").
fn no_shell_errors(child: &mut std::process::Child) {
    let mut err = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut err)
        .unwrap();
    assert!(
        !err.contains("unexpected EOF")
            && !err.contains("interrupt trap")
            && !err.contains("syntax error"),
        "the shell complained: {err}"
    );
}

/// The words of a shell command line with single quotes ('it'\''s').
fn words(s: &str) -> Vec<String> {
    let (mut out, mut cur, mut quoted, mut has) = (vec![], String::new(), false, false);
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match (c, quoted) {
            ('\'', _) => {
                quoted = !quoted;
                has = true;
            }
            ('\\', false) => {
                cur.extend(it.next());
                has = true;
            }
            (c, false) if c.is_whitespace() => {
                if has {
                    out.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            (c, _) => {
                cur.push(c);
                has = true;
            }
        }
    }
    if has {
        out.push(cur);
    }
    out
}

/// The options of the printed command (after "| sh -s -- ") on the line that ends with `last`.
fn printed(text: &str, last: &str) -> Vec<String> {
    let line = text
        .lines()
        .find(|l| l.contains("| sh -s -- ") && l.ends_with(last))
        .unwrap_or_else(|| panic!("no printed command ending in {last}: {text}"));
    words(line.split("| sh -s -- ").last().unwrap())
}

#[test]
fn printed_commands_repeat_the_options_that_matter() {
    for sh in shells() {
        let e = E::new();
        let dir = e.home.join("it's a dir"); // a space and an apostrophe
        let d = dir.to_str().unwrap();
        let r = e.run(&sh, &e.ok("1.2.3"), &plain(), &["--dir", d]);
        r.good();
        let args = printed(&r.text, "--uninstall");
        assert_eq!(args, ["--dir", d, "--uninstall"], "{}", r.text);
        // run as printed, it removes the file and the line
        let a: Vec<&str> = args.iter().map(String::as_str).collect();
        e.run(&sh, &e.ok("1.2.3"), &plain(), &a).good();
        assert!(!dir.join("butler").exists() && bashrc_lines(&e).is_empty());
        // another butler is there: the printed --force command keeps --dir and --version
        fs::write(dir.join("butler"), "mine").unwrap();
        let r = e.run(
            &sh,
            &e.ok("1.0.0"),
            &plain(),
            &["--dir", d, "--version", "1.0.0"],
        );
        r.bad("--force");
        let args = printed(&r.text, "--force");
        assert_eq!(
            args,
            ["--dir", d, "--version", "1.0.0", "--force"],
            "{}",
            r.text
        );
        let a: Vec<&str> = args.iter().map(String::as_str).collect();
        e.run(&sh, &e.ok("1.0.0"), &plain(), &a).good();
        assert_eq!(fs::read(dir.join("butler")).unwrap(), fake("1.0.0"));
    }
}

#[test]
fn uninstall_finds_the_folder_in_the_start_files() {
    for sh in shells() {
        let e = E::new();
        let before = snap(&e.home, false);
        let dir = e.home.join("my bin");
        e.run(
            &sh,
            &e.ok("1.2.3"),
            &plain(),
            &["--dir", dir.to_str().unwrap()],
        )
        .good();
        let r = confirmed(&e, &sh, &["--uninstall", "--force"]);
        r.good();
        assert!(r.text.contains(dir.to_str().unwrap()), "{}", r.text);
        assert_eq!(snap(&e.home, false), before);
        // nothing there any more: it says which folder it looked in and how to name another one
        let r = e.run(&sh, &e.ok("1.2.3"), &plain(), &["--uninstall"]);
        r.good();
        assert!(
            r.text.contains(".local/bin") && r.text.contains("--dir FOLDER"),
            "{}",
            r.text
        );
    }
}

#[test]
fn uninstall_names_a_second_folder_in_the_start_files() {
    for sh in shells() {
        let e = E::new();
        let (a, b) = (e.home.join("bin a"), e.home.join("bin b"));
        for d in [&a, &b] {
            e.run(
                &sh,
                &e.ok("1.2.3"),
                &plain(),
                &["--dir", d.to_str().unwrap()],
            )
            .good();
        }
        let r = confirmed(&e, &sh, &["--uninstall", "--force"]);
        r.good();
        assert!(r.text.contains("second folder"), "{}", r.text);
        assert!(r.text.contains(b.to_str().unwrap()), "{}", r.text);
        assert!(r.text.contains("--uninstall"), "{}", r.text);
        // the first folder is gone, the second one is still there
        assert!(!a.join("butler").exists() && b.join("butler").exists());
    }
}

#[test]
fn a_stop_during_an_update_says_that_the_old_version_is_there() {
    for sh in shells() {
        let e = E::new();
        e.run(&sh, &e.ok("1.2.3"), &plain(), &[]).good();
        let s = e.script(Some(("1.2.7", &sha(b"x"))), e.srv.port);
        let mut child = e
            .cmd(&sh, &s, &plain(), &[])
            .process_group(0)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        wait_for("the download to start", || {
            e.hits().iter().any(|h| h.ends_with("1.2.7-linux-x64"))
        });
        std::thread::sleep(Duration::from_millis(300));
        // SAFETY: plain system call with the group of a child that this test started
        unsafe { kill(-(child.id() as i32), 2) };
        wait_for("the script to end", || child.try_wait().unwrap().is_some());
        let mut said = String::new();
        child
            .stdout
            .take()
            .unwrap()
            .read_to_string(&mut said)
            .unwrap();
        no_shell_errors(&mut child);
        assert!(
            said.contains("Stopped.")
                && said.contains("old Butler is still")
                && !said.contains("Nothing was installed"),
            "{said}"
        );
        assert_eq!(fs::read(e.bin()).unwrap(), fake("1.2.3"));
    }
}
