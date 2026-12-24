//! install.ps1 (SPEC-009 FR-2 to FR-6, AC-3, AC-4). Windows only. It runs a changed COPY of the script in Windows PowerShell
//! and in pwsh (when present) against a web server on 127.0.0.1, a made-up setup.exe (built with csc) and a throw-away key
//! HKCU\Software\ButlerTest-<random>. The real internet, registry, PATH and programs are never touched: the copy is checked to
//! hold no real address and no HKLM, and the child gets a PATH of its own. A real installation is proved on a GitHub runner.
#![cfg(windows)]

use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use winreg::{enums::HKEY_CURRENT_USER, RegKey};

const SCRIPT: &str = concat!(env!("CARGO_MANIFEST_DIR"), r"\..\..\install.ps1");
const FAKE: &str = r#"using System;using System.IO;using Microsoft.Win32;
class P{static int Main(string[] a){
string d=Environment.GetEnvironmentVariable("FAKE_DIR");
if(Environment.GetEnvironmentVariable("FAKE_SLEEP")!=null){System.Threading.Thread.Sleep(60000);return 0;}
File.AppendAllText(Path.Combine(d,"args.txt"),string.Join(" ",a)+"\n");
string c=Environment.GetEnvironmentVariable("FAKE_CODE");string w=Environment.GetEnvironmentVariable("FAKE_ONLY");
if(c!=null&&c!="3"&&(w==null||(w=="alfred")==(a.Length==1))) return int.Parse(c);
Directory.CreateDirectory(Path.Combine(d,"bin"));File.WriteAllText(Path.Combine(d,"bin","butler.exe"),"x");
var k=Registry.CurrentUser.CreateSubKey(Environment.GetEnvironmentVariable("FAKE_KEY"));
k.SetValue("DisplayVersion",Environment.GetEnvironmentVariable("FAKE_VER"));k.SetValue("InstallLocation",Path.Combine(d,"bin"));return c=="3"?3:0;}}"#;

struct Server {
    port: u16,
    stop: Arc<AtomicBool>,
    hits: Arc<Mutex<Vec<String>>>,
}

fn serve(body: Option<Vec<u8>>) -> Server {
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
            let mut buf = [0u8; 4096];
            let n = c.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let path = req.split_whitespace().nth(1).unwrap_or("").to_string();
            h.lock().unwrap().push(path);
            let _ = match &body {
                Some(b) => {
                    let _ = write!(
                        c,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        b.len()
                    );
                    c.write_all(b)
                }
                None => c.write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                ),
            };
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

fn sha(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}

fn shells() -> Vec<String> {
    let root = std::env::var("SystemRoot").unwrap();
    let mut v = vec![format!(
        r"{root}\System32\WindowsPowerShell\v1.0\powershell.exe"
    )];
    let path = std::env::var("PATH").unwrap();
    if let Some(p) = std::env::split_paths(&path)
        .map(|d| d.join("pwsh.exe"))
        .find(|p| p.exists())
    {
        v.push(p.to_string_lossy().to_string());
    }
    v
}

struct T {
    dir: tempfile::TempDir,
    key: String,
    exe: Vec<u8>,
    srv: Server,
    hits_before: usize,
    /// what the script is told: Butler version, Alfred version, the SHA-256 of Butler's file
    bv: String,
    bsha: Option<String>,
    code: Option<String>,
    fake_ver: String,
    extra_path: Option<PathBuf>,
    /// the process name that stands for a running Alfred (never the real one)
    ap: String,
    only_alfred: bool,
}

impl T {
    fn new() -> T {
        let dir = tempfile::tempdir().unwrap();
        let csc = format!(
            r"{}\Microsoft.NET\Framework64\v4.0.30319\csc.exe",
            std::env::var("SystemRoot").unwrap()
        );
        std::fs::write(dir.path().join("fake.cs"), FAKE).unwrap();
        let o = Command::new(csc)
            .args(["/nologo", "/out:fake.exe", "fake.cs"])
            .current_dir(dir.path())
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout));
        std::fs::create_dir(dir.path().join("tmp")).unwrap();
        let exe = std::fs::read(dir.path().join("fake.exe")).unwrap();
        // the name of the temp folder is unique; the clock gave two tests the same key once
        let n = dir.path().file_name().unwrap().to_string_lossy();
        let key = format!(r"Software\ButlerTest-{n}");
        T {
            srv: serve(Some(exe.clone())),
            dir,
            key,
            exe,
            hits_before: 0,
            bv: "1.2.3".into(),
            bsha: None,
            code: None,
            fake_ver: "1.2.3".into(),
            extra_path: None,
            ap: "butler-test-no-such-process".into(),
            only_alfred: false,
        }
    }
    fn reg(&self, which: &str, ver: &str, loc: &str) {
        let (k, _) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(format!(r"{}\{which}", self.key))
            .unwrap();
        k.set_value("DisplayVersion", &ver).unwrap();
        k.set_value("InstallLocation", &loc).unwrap();
    }
    /// The changed copy. `fill`: false gives the placeholders that stand in the script before a release.
    fn script(&self, fill: bool) -> PathBuf {
        let mut s = std::fs::read_to_string(SCRIPT).unwrap();
        let uk = r"HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Butler";
        let ak = uk.replace("Butler", "Alfred");
        s = s.replace(
            &ak.replace("HKCU", "HKLM"),
            &format!(r"HKCU:\{}\alfredall", self.key),
        );
        s = s.replace(&ak, &format!(r"HKCU:\{}\alfred", self.key));
        s = s.replace("'butler-desktop'", &format!("'{}'", self.ap));
        s = s.replace(uk, &format!(r"HKCU:\{}\cu", self.key));
        s = s.replace(
            &uk.replace("HKCU", "HKLM"),
            &format!(r"HKCU:\{}\all", self.key),
        );
        s = s.replace(
            "https://github.com/M-Kalanithi-14/butler/releases/download",
            &format!("http://127.0.0.1:{}", self.srv.port),
        );
        // The release fills in the real values, so set them whatever they are now.
        let (bsha, asha) = (
            self.bsha.clone().unwrap_or_else(|| sha(&self.exe)),
            sha(&self.exe),
        );
        for (name, value, empty) in [
            ("BV", self.bv.as_str(), "@BUTLER_VERSION@"),
            ("BSHA", &bsha, "@BUTLER_SHA256@"),
            ("AV", "2.0.0", "@ALFRED_VERSION@"),
            ("ASHA", &asha, "@ALFRED_SHA256@"),
        ] {
            let start = format!("${name} = '");
            let from = s.find(&start).expect(name) + start.len();
            let to = from + s[from..].find('\'').expect(name);
            s.replace_range(from..to, if fill { value } else { empty });
        }
        assert!(
            !s.contains("HKLM:") && !s.contains("github.com"),
            "the copy still points at the real system"
        );
        let p = self.dir.path().join("install-copy.ps1");
        std::fs::write(&p, s).unwrap();
        p
    }
    fn run(&self, shell: &str, script: &Path, alfred: bool, before: &str) -> String {
        let load = format!("$s = Get-Content -Raw -LiteralPath '{}'", script.display());
        let call = if alfred {
            "& ([scriptblock]::Create($s)) -Alfred"
        } else {
            "Invoke-Expression $s"
        };
        let cmd = format!("{before}; $sp0 = [Net.ServicePointManager]::SecurityProtocol; {load}; {call}; 'AFTER'; 'EAP=' + $ErrorActionPreference; 'SPSAME=' + ($sp0 -eq [Net.ServicePointManager]::SecurityProtocol); 'PP=' + $ProgressPreference; 'PATH=' + $env:Path");
        let mut path = format!(
            r"{0}\System32;{0}\System32\WindowsPowerShell\v1.0",
            std::env::var("SystemRoot").unwrap()
        );
        if let Some(p) = &self.extra_path {
            path = format!("{};{path}", p.display());
        }
        let mut c = Command::new(shell);
        c.args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &cmd,
        ])
        .env("PATH", path)
        .env("TEMP", self.dir.path().join("tmp"))
        .env("TMP", self.dir.path().join("tmp"))
        .env("FAKE_DIR", self.dir.path())
        .env("FAKE_KEY", format!(r"{}\cu", self.key))
        .env("FAKE_VER", &self.fake_ver)
        .env_remove("FAKE_CODE")
        .env_remove("FAKE_ONLY");
        if self.only_alfred {
            c.env("FAKE_ONLY", "alfred");
        }
        if let Some(code) = &self.code {
            c.env("FAKE_CODE", code);
        }
        let o = c.output().unwrap();
        format!(
            "{}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        )
    }
    fn hits(&self) -> Vec<String> {
        self.srv.hits.lock().unwrap()[self.hits_before..].to_vec()
    }
    fn args(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("args.txt")).unwrap_or_default()
    }
    fn nothing_left(&self) {
        let left: Vec<_> = std::fs::read_dir(self.dir.path().join("tmp"))
            .unwrap()
            .collect();
        assert!(left.is_empty(), "downloaded file not deleted: {left:?}");
    }
    /// A new round on the same folder: forget the earlier requests and arguments.
    fn again(&mut self) {
        self.hits_before = self.srv.hits.lock().unwrap().len();
        let _ = std::fs::remove_file(self.dir.path().join("args.txt"));
    }
}

impl Drop for T {
    fn drop(&mut self) {
        let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(&self.key);
    }
}

#[test]
fn the_file_is_plain_ascii_short_and_has_one_entry() {
    let b = std::fs::read(SCRIPT).unwrap();
    assert!(
        b.is_ascii() && !b.starts_with(&[0xEF, 0xBB, 0xBF]),
        "pure ASCII, no BOM"
    );
    let s = String::from_utf8(b).unwrap();
    assert!(s.lines().count() <= 150);
    assert!(!s
        .lines()
        .any(|l| l.trim_start().starts_with("exit ") || l.trim() == "exit"));
    assert_eq!(s.lines().last().unwrap(), "Install-Butler ([bool]$Alfred)");
    for k in ["BV", "BSHA", "AV", "ASHA"] {
        assert!(s.contains(&format!("${k} = '")), "constant {k}"); // a placeholder or a value that the release script wrote
    }
    // nothing but the comments, the param block and the one function comes before the last line
    let top: Vec<_> = s
        .lines()
        .filter(|l| !l.starts_with('#') && !l.starts_with(' ') && !l.starts_with('}'))
        .collect();
    assert_eq!(top, ["param([switch]$Alfred)", "function Install-Butler([bool]$WithAlfred = $(throw 'Incomplete script, nothing was done.')) {", "Install-Butler ([bool]$Alfred)"]);
}

#[test]
fn fresh_install_then_second_run_then_update() {
    for sh in shells() {
        let mut t = T::new();
        let p = t.script(true);
        let o = t.run(&sh, &p, false, "Set-StrictMode -Version Latest");
        let bin = t.dir.path().join("bin").display().to_string();
        assert!(
            o.contains("Butler 1.2.3 is ready in") && o.contains("Windows Settings, Apps"),
            "{sh}: {o}"
        );
        assert!(
            o.contains("AFTER") && o.contains("EAP=Continue"),
            "{sh}: {o}"
        );
        assert!(
            o.contains(&format!(";{bin}")),
            "FR-4: the folder is in this session's PATH: {o}"
        );
        assert_eq!(t.args().trim(), "/S /CURRENTUSER", "FR-2");
        assert_eq!(t.hits(), ["/v1.2.3/Butler_1.2.3_x64-setup.exe"]);
        t.nothing_left();
        // second run: current, nothing downloaded
        t.again();
        let o = t.run(&sh, &p, false, "");
        assert!(
            o.contains("up to date") && t.hits().is_empty() && t.args().is_empty(),
            "{sh}: {o}"
        );
        // an older version is updated
        t.reg("cu", "1.0.0", &bin);
        let o = t.run(&sh, &p, false, "");
        assert!(
            o.contains("Updating Butler 1.0.0 to 1.2.3") && t.hits().len() == 1,
            "{sh}: {o}"
        );
        // a newer one is left alone
        t.reg("cu", "1.3.0", &bin);
        t.again();
        let o = t.run(&sh, &p, false, "");
        assert!(o.contains("up to date") && t.hits().is_empty(), "{sh}: {o}");
    }
}

#[test]
fn alfred_switch_installs_both() {
    for sh in shells() {
        let t = T::new();
        let o = t.run(&sh, &t.script(true), true, "");
        assert_eq!(
            t.hits(),
            [
                "/v1.2.3/Butler_1.2.3_x64-setup.exe",
                "/alfred-v2.0.0/Alfred_2.0.0_x64-setup.exe"
            ],
            "{sh}: {o}"
        );
        assert_eq!(
            t.args().lines().collect::<Vec<_>>(),
            ["/S /CURRENTUSER", "/S"]
        );
        assert!(
            o.contains("Alfred is installed") && o.contains("AFTER"),
            "{o}"
        );
        t.nothing_left();
        // without the switch Alfred is not fetched
        let t = T::new();
        t.run(&sh, &t.script(true), false, "");
        assert_eq!(t.hits().len(), 1);
    }
}

#[test]
fn other_butlers_are_not_touched() {
    for sh in shells() {
        // for everyone (the HKLM entry)
        let t = T::new();
        t.reg("all", "1.1.0", r"C:\Program Files\Butler");
        let o = t.run(&sh, &t.script(true), false, "");
        assert!(
            o.contains("installed for everyone") && t.hits().is_empty() && t.args().is_empty(),
            "{sh}: {o}"
        );
        // Scoop, winget and any other butler in PATH
        for (folder, hint) in [
            (r"scoop\apps\butler\current", "scoop update butler"),
            (r"WinGet\Links", "winget upgrade"),
            (r"tools", ""),
        ] {
            let mut t = T::new();
            let d = t.dir.path().join(folder);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("butler.exe"), "x").unwrap();
            t.extra_path = Some(d);
            let o = t.run(&sh, &t.script(true), false, "");
            assert!(
                o.contains("Another Butler is already installed") && o.contains(hint),
                "{sh} {folder}: {o}"
            );
            assert!(
                t.hits().is_empty() && t.args().is_empty() && o.contains("AFTER"),
                "{o}"
            );
        }
    }
}

#[test]
fn every_failure_gives_one_message_and_leaves_the_window_open() {
    for sh in shells() {
        // wrong SHA-256
        let mut t = T::new();
        t.bsha = Some("0".repeat(64));
        let o = t.run(&sh, &t.script(true), false, "");
        assert!(
            o.contains("does not match its SHA-256") && t.args().is_empty() && o.contains("AFTER"),
            "{sh}: {o}"
        );
        t.nothing_left();
        // a broken (cut) download
        let mut t = T::new();
        t.bsha = Some(sha(&t.exe[..100]));
        let o = t.run(&sh, &t.script(true), false, "");
        assert!(
            o.contains("does not match") && t.args().is_empty(),
            "{sh}: {o}"
        );
        // 404
        let mut t = T::new();
        t.srv = serve(None);
        let o = t.run(&sh, &t.script(true), false, "");
        assert!(
            o.contains("Could not download Butler") && t.args().is_empty() && o.contains("AFTER"),
            "{sh}: {o}"
        );
        t.nothing_left();
        // no network: nothing listens on the port
        let mut t = T::new();
        t.srv = serve(None);
        let p = t.srv.port;
        drop(std::mem::replace(&mut t.srv, serve(None)));
        std::thread::sleep(std::time::Duration::from_millis(300));
        let s = std::fs::read_to_string(t.script(true)).unwrap().replace(
            &format!("127.0.0.1:{}", t.srv.port),
            &format!("127.0.0.1:{p}"),
        );
        let q = t.dir.path().join("down.ps1");
        std::fs::write(&q, s).unwrap();
        let o = t.run(&sh, &q, false, "");
        assert!(
            o.contains("Could not download Butler") && o.contains("AFTER"),
            "{sh}: {o}"
        );
        // the setup fails: known codes have a plain sentence, others name the code and the log
        for (code, text) in [
            ("32", "butler.exe is running"),
            ("740", "administrator"),
            ("1638", "newer"),
            ("2", "stopped"),
            ("1603", "helper"),
            ("87", "folder"),
            ("5", "code 5"),
        ] {
            let mut t = T::new();
            t.code = Some(code.into());
            let o = t.run(&sh, &t.script(true), false, "");
            assert!(
                o.contains("Butler was not installed.") && o.contains(text) && o.contains("AFTER"),
                "{sh} {code}: {o}"
            );
            assert!(!o.contains("is ready"), "{o}");
            t.nothing_left();
        }
        // placeholders: the script as it stands in the repository stops before it asks the network for anything
        let t = T::new();
        let o = t.run(&sh, &t.script(false), false, "");
        assert!(
            o.contains("not ready")
                && t.hits().is_empty()
                && t.args().is_empty()
                && o.contains("AFTER"),
            "{sh}: {o}"
        );
    }
}

#[test]
fn a_script_cut_anywhere_does_nothing() {
    for sh in shells() {
        let t = T::new();
        let p = t.script(true);
        let cmd = r#"$s = Get-Content -Raw -LiteralPath '@P@'; $last = $s.LastIndexOf('Install-Butler')
$cuts = @(0..([math]::Floor($s.Length / 200)) | ForEach-Object { $_ * 200 }) + @($last, $last + 14, $s.Length - 1)
foreach ($n in $cuts) { try { & ([scriptblock]::Create('Invoke-Expression $args[0]')) $s.Substring(0, [math]::Min($n, $s.Length)) } catch { } }
'DONE'"#
            .replace("@P@", &p.display().to_string());
        let o = Command::new(&sh)
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                &cmd,
            ])
            .env(
                "PATH",
                format!(
                    r"{0}\System32;{0}\System32\WindowsPowerShell\v1.0",
                    std::env::var("SystemRoot").unwrap()
                ),
            )
            .env("TEMP", t.dir.path().join("tmp"))
            .env("FAKE_DIR", t.dir.path())
            .env("FAKE_KEY", format!(r"{}\cu", t.key))
            .output()
            .unwrap();
        let o = format!(
            "{}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        );
        assert!(o.contains("DONE"), "{sh}: {o}");
        assert!(
            t.hits().is_empty() && t.args().is_empty(),
            "{sh}: a cut script did something: {o}"
        );
        t.nothing_left();
    }
}

#[test]
fn exit_code_3_is_a_partly_finished_install_and_butler_still_works_in_the_window() {
    for sh in shells() {
        let mut t = T::new();
        t.code = Some("3".into());
        let o = t.run(&sh, &t.script(true), false, "");
        let bin = t.dir.path().join("bin").display().to_string();
        assert!(
            o.contains("Butler is installed, but its folder could not be added to PATH"),
            "{sh}: {o}"
        );
        assert!(
            !o.contains("not installed") && !o.contains("Not installed"),
            "{o}"
        );
        assert!(
            o.contains("is ready in") && o.contains(&format!(";{bin}")),
            "{o}"
        );
        assert_eq!(o.matches("could not be added").count(), 1, "said once: {o}");
    }
}

#[test]
fn alfred_failure_names_alfred_and_butler_is_finished_first() {
    for sh in shells() {
        let mut t = T::new();
        t.code = Some("1".into());
        t.only_alfred = true;
        let o = t.run(&sh, &t.script(true), true, "");
        let bin = t.dir.path().join("bin").display().to_string();
        assert!(
            o.contains("Butler 1.2.3 is ready in") && o.contains(&format!(";{bin}")),
            "{sh}: {o}"
        );
        assert!(
            o.contains("Alfred was not installed. The setup stopped with code 1."),
            "{o}"
        );
        assert!(
            !o.contains("64-bit")
                && !o.contains("butler-setup.log")
                && !o.contains("Not installed"),
            "{o}"
        );
        t.nothing_left();
    }
}

#[test]
fn alfred_is_updated_or_left_like_butler() {
    for sh in shells() {
        let mut t = T::new();
        t.reg("cu", "1.2.3", "x"); // Butler is current: only Alfred is judged
        let p = t.script(true);
        for (ver, run) in [("1.0.0", true), ("2.0.0", false), ("2.5.0", false)] {
            t.reg("alfred", ver, r#""C:\Alfred""#);
            t.again();
            let o = t.run(&sh, &p, true, "");
            assert_eq!(!t.hits().is_empty(), run, "{sh} {ver}: {o}");
            if run {
                assert!(
                    o.contains("Updating Alfred 1.0.0 to 2.0.0") && t.args().trim() == "/S",
                    "{o}"
                );
            } else {
                assert!(
                    o.contains(&format!("Alfred {ver} is installed"))
                        && o.contains("left as it is"),
                    "{o}"
                );
            }
        }
        // for everyone: not touched
        let t = T::new();
        t.reg("cu", "1.2.3", "x");
        t.reg("alfredall", "1.0.0", "x");
        let o = t.run(&sh, &t.script(true), true, "");
        assert!(
            o.contains("Alfred 1.0.0 is installed for everyone") && t.hits().is_empty(),
            "{sh}: {o}"
        );
    }
}

#[test]
fn an_open_alfred_stops_the_run_before_its_download() {
    for sh in shells() {
        let mut t = T::new();
        t.ap = "openalfred".into();
        let exe = t.dir.path().join("openalfred.exe");
        std::fs::write(&exe, &t.exe).unwrap();
        let mut child = Command::new(&exe).env("FAKE_SLEEP", "1").spawn().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(500));
        let o = t.run(&sh, &t.script(true), true, "");
        let _ = child.kill();
        let _ = child.wait();
        assert!(
            o.contains("Alfred is open. Close it, then run this again.") && o.contains("AFTER"),
            "{sh}: {o}"
        );
        assert_eq!(
            t.hits(),
            ["/v1.2.3/Butler_1.2.3_x64-setup.exe"],
            "only Butler was fetched"
        );
        assert_eq!(t.args().trim(), "/S /CURRENTUSER");
    }
}

impl T {
    /// An entry with parts that may be missing; `loc` is also made a folder with a butler.exe in it and put in PATH.
    fn entry(&mut self, which: &str, ver: Option<&str>, loc: Option<&str>) {
        let (k, _) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(format!(r"{}\{which}", self.key))
            .unwrap();
        if let Some(v) = ver {
            k.set_value("DisplayVersion", &v).unwrap();
        }
        if let Some(l) = loc {
            k.set_value("InstallLocation", &l).unwrap();
        }
    }
    fn tool(&mut self, folder: &str, exe: &str) -> PathBuf {
        let d = self.dir.path().join(folder);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(exe), "x").unwrap();
        self.extra_path = Some(d.clone());
        d
    }
}

#[test]
fn the_own_butler_in_path_is_not_another_one_whatever_the_folder_looks_like() {
    for sh in shells() {
        // normal second run: own folder in PATH, also with [ ] in the name and a closing backslash and quotes
        for (folder, fmt) in [
            ("bin", "{}"),
            ("a[1] b", "{}"),
            ("c", "{}\\"),
            ("d", "\"{}\""),
        ] {
            let mut t = T::new();
            let d = t.tool(folder, "butler.exe");
            let loc = fmt.replace("{}", &d.display().to_string());
            t.entry("cu", Some("1.2.3"), Some(&loc));
            let p = t.script(true);
            let o = t.run(&sh, &p, false, "");
            assert!(
                o.contains("up to date") && !o.contains("Another") && t.hits().is_empty(),
                "{sh} {folder}: {o}"
            );
            t.entry("cu", Some("1.0.0"), Some(&loc));
            let o = t.run(&sh, &p, false, "");
            assert!(
                o.contains("Updating Butler 1.0.0 to 1.2.3") && t.hits().len() == 1,
                "{sh} {folder}: {o}"
            );
        }
        // an entry without InstallLocation does not turn the own copy into "another"
        let mut t = T::new();
        t.tool("bin", "butler.exe");
        t.entry("cu", Some("1.0.0"), None);
        let o = t.run(
            &sh,
            &t.script(true),
            false,
            "Set-StrictMode -Version Latest",
        );
        assert!(
            o.contains("Updating Butler") && !o.contains("Another"),
            "{sh}: {o}"
        );
    }
}

#[test]
fn odd_or_missing_versions_and_folders_are_said_and_left_alone() {
    for sh in shells() {
        for ver in [Some("1.2.0-beta"), Some("abc"), None] {
            let mut t = T::new();
            t.entry("cu", ver, Some(r"C:\x"));
            t.entry("alfred", ver, Some(r"C:\y"));
            let o = t.run(&sh, &t.script(true), true, "Set-StrictMode -Version Latest");
            assert!(
                o.contains("Butler") && o.contains("version could not be read. It is not changed."),
                "{sh} {ver:?}: {o}"
            );
            assert!(
                o.matches("could not be read").count() == 2
                    && t.hits().is_empty()
                    && t.args().is_empty(),
                "both products are judged: {o}"
            );
        }
        // Alfred without InstallLocation, old: updated
        let mut t = T::new();
        t.entry("cu", Some("1.2.3"), Some(r"C:\x"));
        t.entry("alfred", Some("1.0.0"), None);
        let o = t.run(&sh, &t.script(true), true, "");
        assert!(
            o.contains("Updating Alfred 1.0.0 to 2.0.0") && o.contains("Alfred is installed"),
            "{sh}: {o}"
        );
    }
}

#[test]
fn another_alfred_in_path_is_not_touched() {
    for sh in shells() {
        let mut t = T::new();
        t.ap = "otheralfred".into();
        t.tool("scoop", "otheralfred.exe");
        t.entry("cu", Some("1.2.3"), Some(r"C:\x"));
        let o = t.run(&sh, &t.script(true), true, "");
        assert!(
            o.contains("Another Alfred is already installed at") && t.hits().is_empty(),
            "{sh}: {o}"
        );
    }
}

#[test]
fn a_failed_butler_says_alfred_was_not_tried_and_x86_powershell_stops_early() {
    for sh in shells() {
        let mut t = T::new();
        t.code = Some("32".into());
        let o = t.run(&sh, &t.script(true), true, "");
        assert!(
            o.contains("Alfred was not tried.") && t.hits().len() == 1,
            "{sh}: {o}"
        );
        let t = T::new();
        let o = t.run(&sh, &t.script(true), false, "");
        assert!(!o.contains("Alfred was not tried"), "{o}");
    }
    let x86 = format!(
        r"{}\SysWOW64\WindowsPowerShell\v1.0\powershell.exe",
        std::env::var("SystemRoot").unwrap()
    );
    if Path::new(&x86).exists() {
        let t = T::new();
        let o = t.run(&x86, &t.script(true), false, "");
        assert!(
            o.contains("Open the normal PowerShell, not the one marked (x86)")
                && t.hits().is_empty()
                && o.contains("AFTER"),
            "{o}"
        );
    }
}
