//! M10 acceptance tests: review, signing, clinical profile (SPEC §14 M10 A1-A4).
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// Each device has its own user config folder, so its own signing key.
fn butler(dir: &Path, cfg: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_butler"))
        .env("CI", "1")
        .current_dir(dir)
        .env("BUTLER_USER_CONFIG", cfg.join("config.toml"))
        .args(args)
        .output()
        .unwrap()
}
struct Dev {
    dir: PathBuf,
    cfg: PathBuf,
}
impl Dev {
    fn new(root: &Path, name: &str) -> Dev {
        Dev {
            dir: root.join(name),
            cfg: root.join(format!("cfg-{name}")),
        }
    }
    fn ok(&self, args: &[&str]) -> String {
        let o = butler(&self.dir, &self.cfg, args);
        assert!(
            o.status.success(),
            "butler {args:?} failed: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8(o.stdout).unwrap()
    }
    fn fail(&self, args: &[&str], code: i32) -> String {
        let o = butler(&self.dir, &self.cfg, args);
        assert_eq!(
            o.status.code(),
            Some(code),
            "butler {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8_lossy(&o.stderr).into_owned()
    }
    fn w(&self, n: &str, s: impl AsRef<[u8]>) {
        std::fs::write(self.dir.join(n), s).unwrap();
    }
}
fn init(root: &Path, name: &str) -> Dev {
    let d = Dev::new(root, name);
    std::fs::create_dir_all(&d.dir).unwrap();
    d.ok(&["init"]);
    d.ok(&["config", "set", "user.name", name]);
    d
}

#[test]
fn a1_supervisor_review_flow() {
    let t = tempfile::tempdir().unwrap();
    let remote = t.path().join("shared");
    std::fs::create_dir(&remote).unwrap();
    let a = init(t.path(), "student");
    a.ok(&["keys", "generate"]);
    assert!(a.fail(&["keys", "generate"], 1).contains("already exists"));
    a.w("thesis.txt", "chapter 1\n");
    a.ok(&["commit", "-m", "draft"]);
    a.ok(&["milestone", "draft-1"]);
    a.ok(&["remote", "add", "origin", remote.to_str().unwrap()]);
    a.ok(&[
        "review",
        "request",
        "draft-1",
        "-m",
        "please check chapter 1",
    ]);
    a.ok(&["push"]);
    // the supervisor's device
    let b = Dev::new(t.path(), "supervisor");
    let o = butler(
        t.path(),
        &b.cfg,
        &["clone", remote.to_str().unwrap(), b.dir.to_str().unwrap()],
    );
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    b.ok(&["config", "set", "user.name", "supervisor"]);
    assert!(b
        .fail(&["review", "approve", "draft-1"], 1)
        .contains("keys generate"));
    b.ok(&["keys", "generate"]);
    assert!(b
        .ok(&["review", "list", "draft-1"])
        .contains("review requested by student"));
    b.ok(&["review", "approve", "draft-1", "-m", "OK"]);
    b.ok(&[
        "review",
        "comment",
        "draft-1",
        "-m",
        "check the figure",
        "--path",
        "thesis.txt",
        "--locator",
        "line=1",
    ]);
    b.ok(&["push"]);
    a.ok(&["pull"]);
    let log = a.ok(&["log"]);
    assert!(log.contains("approved by supervisor"), "{log}");
    let v = a.ok(&["verify", "draft-1"]);
    assert!(v.contains("approved by supervisor, signature valid"), "{v}");
    assert!(
        v.contains("review requested by student, signature valid"),
        "{v}"
    );
}

/// One DICOM element, explicit VR little endian.
fn elem(g: u16, e: u16, vr: &str, val: &[u8]) -> Vec<u8> {
    let mut v = val.to_vec();
    if v.len() % 2 == 1 {
        v.push(b' ');
    }
    let mut o = vec![];
    o.extend(g.to_le_bytes());
    o.extend(e.to_le_bytes());
    o.extend(vr.as_bytes());
    o.extend((v.len() as u16).to_le_bytes());
    o.extend(v);
    o
}
fn dicom(patient: &str) -> Vec<u8> {
    let mut b = vec![0u8; 128];
    b.extend(b"DICM");
    b.extend(elem(2, 0x10, "UI", b"1.2.840.10008.1.2.1\0"));
    b.extend(elem(8, 0x60, "CS", b"CT"));
    b.extend(elem(0x10, 0x10, "PN", patient.as_bytes()));
    b
}

#[test]
fn a2_a3_a4_clinical_profile() {
    let t = tempfile::tempdir().unwrap();
    let d = init(t.path(), "lab");
    d.ok(&["keys", "generate"]);
    assert!(d.ok(&["profile", "show"]).contains("default"));
    d.ok(&["config", "set", "profile.name", "clinical"]);
    let p = d.ok(&["profile", "show"]);
    assert!(
        p.contains("clinical") && p.contains("do not make the system compliant"),
        "{p}"
    );
    d.w(".butlerattributes", "*.csv phi\n");
    d.w("notes.txt", "scan notes\n");
    // reason for change
    assert!(d.fail(&["commit", "-m", "start"], 4).contains("--reason"));
    assert!(d
        .fail(&["commit", "-m", "start", "--reason", "short"], 4)
        .contains("10 characters"));
    d.ok(&[
        "commit",
        "-m",
        "start",
        "--reason",
        "set up the study folder",
    ]);
    assert!(d.ok(&["verify", "HEAD"]).contains("signature valid"));
    // A2: de-identification gate
    d.w("scan.dcm", dicom("DOE^JOHN"));
    let e = d.fail(
        &["commit", "-m", "scan", "--reason", "add the first scan"],
        4,
    );
    assert!(e.contains("PatientName"), "{e}");
    d.w("scan.dcm", dicom(""));
    d.ok(&[
        "commit",
        "-m",
        "scan",
        "--reason",
        "add the anonymised scan",
    ]);
    d.w("p.csv", "Patient Name,age\nx,1\n");
    let e = d.fail(
        &["commit", "-m", "table", "--reason", "add the patient table"],
        4,
    );
    assert!(e.contains("Patient Name"), "{e}");
    d.fail(
        &[
            "commit",
            "-m",
            "table",
            "--reason",
            "add the patient table",
            "--deid-override",
            "x",
        ],
        4,
    );
    d.ok(&[
        "commit",
        "-m",
        "table",
        "--reason",
        "add the patient table",
        "--deid-override",
        "ethics board approved on request 17",
    ]);
    let audit = std::fs::read_to_string(d.dir.join(".butler/logs/audit.log")).unwrap();
    assert!(
        audit.contains("deid_override") && audit.contains("ethics board approved"),
        "{audit}"
    );
    for ev in ["config", "commit"] {
        assert!(
            audit.contains(&format!("\"event\":\"{ev}\"")),
            "no {ev} event"
        );
    }
    // events beyond commit
    d.ok(&["milestone", "m1"]);
    d.ok(&["restore", "--force", "--rev", "HEAD", "notes.txt"]);
    // A3: audit verify
    assert!(d.ok(&["audit", "verify"]).contains("intact"));
    let path = d.dir.join(".butler/logs/audit.log");
    let good = std::fs::read_to_string(&path).unwrap();
    let lines: Vec<&str> = good.lines().collect();
    for i in [0, lines.len() / 2, lines.len() - 1] {
        let mut v: Vec<String> = lines.iter().map(|s| s.to_string()).collect();
        v[i] = v[i].replacen("\"event\":\"", "\"event\":\"x", 1);
        std::fs::write(&path, v.join("\n") + "\n").unwrap();
        d.fail(&["audit", "verify"], 3);
    }
    // removing a line from the middle, and cutting the end, are caught too
    let mut v: Vec<&str> = lines.clone();
    v.remove(1);
    std::fs::write(&path, v.join("\n") + "\n").unwrap();
    d.fail(&["audit", "verify"], 3);
    std::fs::write(&path, lines[..lines.len() - 1].join("\n") + "\n").unwrap();
    d.fail(&["audit", "verify"], 3);
    std::fs::write(&path, good).unwrap();
    d.ok(&["audit", "verify"]);
    // A4: no history rewrite
    d.ok(&["branch", "create", "side"]);
    assert!(d
        .fail(&["branch", "delete", "side", "--force"], 4)
        .contains("clinical"));
    d.ok(&["branch", "delete", "side"]);
    d.fail(&["gc"], 4);
    d.fail(&["squash-autosave"], 4);
    d.fail(&["watch"], 4);
    d.ok(&["audit", "verify"]);
}
