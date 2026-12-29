//! The "never save" rules of the window: read, check and write the root `.butlerignore` (SPEC-011 FR-1).
//! A text that `Ignore::load` cannot read is never written, because `status` would then fail for the project.
use super::*;
use butler_policy::Ignore;
use std::path::Component;

const FILE: &str = ".butlerignore";

#[derive(Debug, Serialize)]
pub struct IgnoreText {
    pub text: String,
    /// Fingerprint of the bytes on disk (empty when there is no file); `ignore_set_text` refuses a text that
    /// was loaded under another one.
    pub stamp: String,
    /// `.butlerignore` is a link: it is not read and not written.
    pub link: bool,
}

#[derive(Debug, Serialize)]
pub struct IgnoreAdded {
    /// The line that is in the file now.
    pub line: String,
    /// False when the line was there already; the file is not touched then.
    pub added: bool,
    /// Files of the newest version that this rule names; they stay tracked (a rule never untracks).
    pub tracked: Vec<String>,
}

fn stamp(b: &[u8]) -> String {
    if b.is_empty() {
        return String::new();
    }
    blake3::hash(b).to_hex().to_string()
}

/// `\` before every character that a pattern reads in its own way, and before spaces at the end. The set comes from
/// the parsers of `ignore` 0.4.35 and `globset` 0.4.22 (`?`, `*`, `[`, `]`, `{`, `}`, `,`, `\`); `!` and `#` only count
/// at the start of a line, and every rule line starts with `/` or `*`.
fn esc(s: &str) -> String {
    let n = s.trim_end_matches(' ').len();
    let mut o = String::new();
    for (i, c) in s.char_indices() {
        if matches!(c, '\\' | '*' | '?' | '[' | ']' | '{' | '}' | ',') || (c == ' ' && i >= n) {
            o.push('\\');
        }
        o.push(c);
    }
    o
}

/// The rule line for `kind` and `rel`; `ext` is the ending of `rel`.
fn rule_line(kind: &str, rel: &str, ext: Option<&str>) -> Result<String> {
    Ok(match kind {
        "file" => format!("/{}", esc(rel)),
        "folder" => format!("/{}/", esc(rel)),
        "type" => match ext {
            Some(e) => format!("*.{}", esc(e)),
            None => return Err(Error::User(format!("'{rel}' has no file type (ending)"))),
        },
        _ => return Err(Error::Internal(format!("unknown rule kind '{kind}'"))),
    })
}

/// The line end that a file uses most (LF on a tie or when it has no line end).
fn most_eol(t: &str) -> &'static str {
    let crlf = t.matches("\r\n").count();
    if crlf > t.matches('\n').count() - crlf {
        "\r\n"
    } else {
        "\n"
    }
}

/// Line ends for a text from the window: a line that is the same as before keeps its own end, a new line gets the end
/// that the file uses most (LF on a tie); the last line has an end only if the new text has one.
fn keep_line_ends(old: &str, new: &str) -> String {
    let split = |t: &str| -> Vec<(String, &'static str)> {
        t.split_inclusive('\n')
            .map(|l| match l.strip_suffix("\r\n") {
                Some(c) => (c.to_string(), "\r\n"),
                None => match l.strip_suffix('\n') {
                    Some(c) => (c.to_string(), "\n"),
                    None => (l.to_string(), ""),
                },
            })
            .collect()
    };
    let most = most_eol(old);
    let old = split(old);
    let new_ends = new.ends_with('\n');
    let new: Vec<String> = split(new).into_iter().map(|l| l.0).collect();
    // the lines that are the same: common start, common end, and a longest common run between (small files only)
    let (mut a, mut b) = (0, 0);
    while a < old.len() && a < new.len() && old[a].0 == new[a] {
        a += 1;
    }
    while b < old.len() - a
        && b < new.len() - a
        && old[old.len() - 1 - b].0 == new[new.len() - 1 - b]
    {
        b += 1;
    }
    let mut end: Vec<Option<&'static str>> = vec![None; new.len()];
    for i in 0..a {
        end[i] = Some(old[i].1);
    }
    for i in 0..b {
        end[new.len() - 1 - i] = Some(old[old.len() - 1 - i].1);
    }
    let (om, nm) = (&old[a..old.len() - b], &new[a..new.len() - b]);
    if om.len() * nm.len() <= 1_000_000 {
        let w = nm.len() + 1;
        let mut t = vec![0u32; (om.len() + 1) * w];
        for i in (0..om.len()).rev() {
            for j in (0..nm.len()).rev() {
                t[i * w + j] = if om[i].0 == nm[j] {
                    t[(i + 1) * w + j + 1] + 1
                } else {
                    t[(i + 1) * w + j].max(t[i * w + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < om.len() && j < nm.len() {
            if om[i].0 == nm[j] {
                end[a + j] = Some(om[i].1);
                (i, j) = (i + 1, j + 1);
            } else if t[(i + 1) * w + j] >= t[i * w + j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    let n = new.len();
    new.into_iter()
        .enumerate()
        .map(|(i, l)| {
            let e = match end[i] {
                Some(e) if !e.is_empty() => e,
                _ => most,
            };
            // a last line has an end only when the text has one
            format!("{l}{}", if i + 1 == n && !new_ends { "" } else { e })
        })
        .collect()
}

/// A path from the window: relative, inside the project, never the rules file or the store.
fn check_rel(rel: &str) -> Result<()> {
    let bad = |why: &str| {
        Err(Error::User(format!(
            "'{rel}' cannot be used as a rule: {why}"
        )))
    };
    let p = Path::new(rel);
    if rel.is_empty() || rel.starts_with(['/', '\\']) || p.has_root() || p.is_absolute() {
        return bad("give a path inside the project");
    }
    if rel.contains(['\n', '\r', '\0']) || (cfg!(windows) && rel.contains('\\')) {
        return bad("the name has a character that a rule cannot hold");
    }
    // A shared rule must not acquire a Windows drive prefix when read on another system.
    if matches!(rel.as_bytes(), [b'a'..=b'z' | b'A'..=b'Z', b':', ..])
        || !p.components().all(|c| matches!(c, Component::Normal(_)))
        || rel.split('/').any(str::is_empty)
    {
        return bad("give a path inside the project, without '..'");
    }
    let first = rel.split('/').next().unwrap_or("");
    if rel.eq_ignore_ascii_case(FILE) || first.eq_ignore_ascii_case(".butler") {
        return bad("Butler keeps this one itself");
    }
    Ok(())
}

impl Repo {
    fn ignore_path(&self) -> PathBuf {
        self.root.join(FILE)
    }

    /// `None` when the file is a link (the caller refuses or shows nothing).
    fn ignore_bytes(&self) -> Result<Option<Vec<u8>>> {
        let f = self.ignore_path();
        match fs::symlink_metadata(&f) {
            Ok(m) if m.file_type().is_symlink() => Ok(None),
            Ok(m) if m.is_file() => Ok(Some(fs::read(&f).map_err(|e| Error::io(&f, e))?)),
            Ok(_) => Err(Error::User(format!(
                "{} is a folder, not a file; remove it to use rules",
                f.display()
            ))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Some(vec![])),
            Err(e) => Err(Error::io(&f, e)),
        }
    }

    fn ignore_text_of(b: Vec<u8>) -> Result<String> {
        String::from_utf8(b).map_err(|_| {
            Error::User(format!(
                "{FILE} is not plain text (UTF-8); open it in an editor and save it as UTF-8"
            ))
        })
    }

    pub fn ignore_text(&self) -> Result<IgnoreText> {
        match self.ignore_bytes()? {
            None => Ok(IgnoreText {
                text: String::new(),
                stamp: String::new(),
                link: true,
            }),
            Some(b) => Ok(IgnoreText {
                stamp: stamp(&b),
                text: Self::ignore_text_of(b)?,
                link: false,
            }),
        }
    }

    /// Write `text` as the rules, if it can be read and the file is as `expected` (the stamp of `ignore_text`).
    pub fn ignore_set_text(&self, text: &str, expected: &str) -> Result<()> {
        let _lock = self.store.lock()?;
        self.ignore_write(text, Some(expected), true)
    }

    fn ignore_write(&self, text: &str, expected: Option<&str>, keep_ends: bool) -> Result<()> {
        let Some(old) = self.ignore_bytes()? else {
            return Err(Error::User(format!(
                "{FILE} is a link; Butler does not write through a link. Replace it with a normal file first"
            )));
        };
        if expected.is_some_and(|e| e != stamp(&old)) {
            return Err(Error::User(format!(
                "{FILE} changed on disk after you opened it. First copy your text, because loading the rules again replaces it; then load the rules again and repeat your change"
            )));
        }
        let old = Self::ignore_text_of(old)?;
        // a text box turns a lone CR (an old Mac line end) into a line end: the rules would come back different
        if keep_ends && old.replace("\r\n", "").contains('\r') {
            return Err(Error::User(format!(
                "{FILE} has a line end of an old kind (a carriage return alone). Butler cannot keep it from this page; open the file in an editor and save it with normal line ends"
            )));
        }
        let text = &if keep_ends {
            keep_line_ends(&old, text)
        } else {
            text.to_string()
        };
        if let Err((n, why)) = Ignore::from_text(&self.root, text) {
            let at = if n > 0 {
                format!("line {n}: ")
            } else {
                String::new()
            };
            return Err(Error::User(format!("the rules were not saved. {at}{why}")));
        }
        if *text == old {
            return Ok(()); // nothing changed: nothing is written
        }
        atomic_write(
            &self.store.root.join("tmp"),
            &self.ignore_path(),
            text.as_bytes(),
        )
    }

    /// Add one rule. `kind`: "file", "folder" or "type"; `rel` is a path in the project (for "type" the file
    /// whose ending is meant). The file keeps its comments, order, line ends and a missing last line end.
    pub fn ignore_add(&self, kind: &str, rel: &str) -> Result<IgnoreAdded> {
        check_rel(rel)?;
        let ext = Path::new(rel).extension().and_then(|e| e.to_str());
        let line = rule_line(kind, rel, ext)?;
        let _lock = self.store.lock()?;
        let Some(old) = self.ignore_bytes()? else {
            return Err(Error::User(format!(
                "{FILE} is a link; Butler does not write through a link. Replace it with a normal file first"
            )));
        };
        let old = Self::ignore_text_of(old)?;
        let tracked = self.tracked_by(kind, rel, ext)?;
        let hidden = || {
            Error::User(format!(
                "'{rel}' would still be saved: a later line of {FILE} takes it back (a line that starts with '!'). Open the rules in Settings to change it"
            ))
        };
        let is_dir = kind == "folder";
        if old
            .lines()
            .any(|l| l.trim_start_matches('\u{feff}').trim_end_matches('\r') == line)
        {
            // the line is there, but a later line can take it back
            if Ignore::from_text(&self.root, &old).is_ok_and(|r| !r.is_ignored(rel, is_dir)) {
                return Err(hidden());
            }
            return Ok(IgnoreAdded {
                line,
                added: false,
                tracked,
            });
        }
        let eol = most_eol(&old);
        let sep = if old.is_empty() || old.ends_with('\n') {
            ""
        } else {
            eol
        };
        let new = format!("{old}{sep}{line}");
        // the line end after the new line is added only when the file had its ends (it keeps its shape)
        let new = if old.is_empty() || old.ends_with('\n') {
            format!("{new}{eol}")
        } else {
            new
        };
        let rules = Ignore::from_text(&self.root, &new)
            .map_err(|(n, why)| Error::User(format!("the rule was not saved. line {n}: {why}")))?;
        if !rules.is_ignored(rel, is_dir) {
            return Err(hidden());
        }
        self.ignore_write(&new, None, false)?;
        Ok(IgnoreAdded {
            line,
            added: true,
            tracked,
        })
    }

    /// Files of the newest version that the rule names (they stay tracked).
    fn tracked_by(&self, kind: &str, rel: &str, ext: Option<&str>) -> Result<Vec<String>> {
        let Some(h) = self.head_commit()? else {
            return Ok(vec![]);
        };
        let pre = format!("{rel}/");
        Ok(self
            .files_of(&h)?
            .into_keys()
            .filter(|k| match kind {
                "file" => k == rel,
                "folder" => k.starts_with(&pre),
                _ => Path::new(k).extension().and_then(|e| e.to_str()) == ext,
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> (tempfile::TempDir, Repo) {
        let d = tempfile::tempdir().unwrap();
        let (r, _) = Repo::init(d.path()).unwrap();
        (d, r)
    }
    fn rules(d: &tempfile::TempDir) -> String {
        fs::read_to_string(d.path().join(FILE)).unwrap()
    }

    #[test]
    fn escapes_and_hits_exactly() {
        let (d, r) = repo();
        for p in ["a[1].txt", "we*ird?.txt", "back\\slash"] {
            if cfg!(windows) && p.contains(['*', '?', '\\']) {
                continue; // not valid names on Windows
            }
            r.ignore_add("file", p).unwrap();
        }
        r.ignore_add("file", "a[1].txt").unwrap();
        let ig = Ignore::load(d.path()).unwrap();
        assert!(ig.is_ignored("a[1].txt", false));
        assert!(!ig.is_ignored("a1.txt", false));
        assert!(rules(&d).starts_with("/a\\[1\\].txt\n"));
        assert_eq!(esc("x "), "x\\ ");
    }

    /// Every character that `ignore` and `globset` read in their own way: the rule hits its own name and no neighbour.
    #[test]
    fn every_special_character_is_escaped() {
        let root = Path::new("/p");
        for c in [
            '\\', '*', '?', '[', ']', '{', '}', ',', '!', '#', ' ', '-', '^', '.', '$', '|', '(',
            ')', '+',
        ] {
            if cfg!(windows) && c == '\\' {
                continue; // a separator there, refused by check_rel
            }
            let name = format!("a{c}b");
            let others = [
                "ab".to_string(),
                "aXb".to_string(),
                "a".to_string(),
                format!("a{c}"),
                format!("a{c}bb"),
                format!("a{c}b2"),
                "a,b".to_string(),
                "a}b".to_string(),
            ];
            for (kind, rel, dir) in [
                ("file", name.clone(), false),
                ("folder", name.clone(), true),
                ("type", format!("f.{name}"), false),
            ] {
                let ext = Path::new(&rel).extension().and_then(|e| e.to_str());
                let line = rule_line(kind, &rel, ext).unwrap();
                let ig = Ignore::from_text(root, &line)
                    .unwrap_or_else(|e| panic!("{c:?} {line}: {e:?}"));
                assert!(
                    ig.is_ignored(&rel, dir),
                    "{kind} {c:?}: {line} misses itself"
                );
                for o in &others {
                    let o = if kind == "type" {
                        format!("f.{o}")
                    } else {
                        o.clone()
                    };
                    if o != rel {
                        assert!(
                            !ig.is_ignored(&o, dir),
                            "{kind} {c:?}: {line} also hits {o}"
                        );
                    }
                }
            }
        }
        // the pattern from the review
        let ig = Ignore::from_text(root, &rule_line("file", "a{b,a}.txt", Some("txt")).unwrap())
            .unwrap();
        assert!(
            ig.is_ignored("a{b,a}.txt", false)
                && !ig.is_ignored("ab.txt", false)
                && !ig.is_ignored("aa.txt", false)
        );
        let ig =
            Ignore::from_text(root, &rule_line("type", "x.{a,b}", Some("{a,b}")).unwrap()).unwrap();
        assert!(ig.is_ignored("x.{a,b}", false) && !ig.is_ignored("x.a", false));
    }

    #[test]
    fn braces_through_the_engine() {
        let (d, r) = repo();
        for n in ["ab.txt", "aa.txt", "a{b,c}.txt"] {
            fs::write(d.path().join(n), "x").unwrap();
        }
        r.ignore_add("file", "a{b,a}.txt").unwrap();
        r.ignore_add("file", "a{b,c}.txt").unwrap();
        let st = r.status(true).unwrap();
        assert!(st.added.contains(&"ab.txt".into()) && st.added.contains(&"aa.txt".into()));
        assert_eq!(st.ignored, vec!["a{b,c}.txt"]);
    }

    #[test]
    fn a_rule_that_a_later_line_takes_back_is_not_called_done() {
        let (d, r) = repo();
        fs::write(d.path().join(FILE), "/x.txt\n!x.txt\n").unwrap();
        assert!(r.ignore_add("file", "x.txt").is_err());
        assert_eq!(rules(&d), "/x.txt\n!x.txt\n");
    }

    #[test]
    fn mixed_line_ends_are_kept() {
        let (d, r) = repo();
        let old = "# a\r\n*.log\n*.tmp2\r\n*.bak3\r\n";
        fs::write(d.path().join(FILE), old).unwrap();
        let stamp = r.ignore_text().unwrap().stamp;
        // the window sends LF only; unchanged text writes nothing and changes nothing
        r.ignore_set_text(&old.replace("\r\n", "\n"), &stamp)
            .unwrap();
        assert_eq!(rules(&d), old);
        // a line is added above and one removed: the others keep their ends; the new one gets the most used (CRLF)
        r.ignore_set_text("# a\nnew\n*.log\n*.bak3\n", &stamp)
            .unwrap();
        assert_eq!(rules(&d), "# a\r\nnew\r\n*.log\n*.bak3\r\n");
        // add by the menu: the most used end (here CRLF: 3 of 4 lines)
        r.ignore_add("file", "z.txt").unwrap();
        assert!(rules(&d).ends_with("*.bak3\r\n/z.txt\r\n"));
    }

    #[test]
    fn folder_and_type() {
        let (d, r) = repo();
        let a = r.ignore_add("folder", "build/out").unwrap();
        assert_eq!(a.line, "/build/out/");
        r.ignore_add("type", "docs/a.PDF").unwrap();
        assert_eq!(rules(&d), "/build/out/\n*.PDF\n");
        let ig = Ignore::load(d.path()).unwrap();
        assert!(ig.is_ignored("build/out", true));
        assert!(!ig.is_ignored("x/build/out", true));
        assert!(r.ignore_add("type", "Makefile").is_err());
    }

    #[test]
    fn keeps_comments_line_ends_and_bom() {
        let (d, r) = repo();
        fs::write(d.path().join(FILE), "\u{feff}# mine\r\n\r\n*.log\r\n").unwrap();
        r.ignore_add("file", "x.txt").unwrap();
        assert_eq!(rules(&d), "\u{feff}# mine\r\n\r\n*.log\r\n/x.txt\r\n");
        // no line end at the end: stays so
        fs::write(d.path().join(FILE), "# a\n*.log").unwrap();
        r.ignore_add("file", "y.txt").unwrap();
        assert_eq!(rules(&d), "# a\n*.log\n/y.txt");
    }

    #[test]
    fn a_lone_cr_is_refused_and_the_file_stays() {
        let (d, r) = repo();
        fs::write(d.path().join(FILE), "*.a\r*.b\r\n").unwrap();
        let stamp = r.ignore_text().unwrap().stamp;
        let e = r
            .ignore_set_text("*.a\n*.b\n*.c\n", &stamp)
            .unwrap_err()
            .to_string();
        assert!(e.contains("editor"), "{e}");
        assert_eq!(rules(&d), "*.a\r*.b\r\n");
    }

    #[test]
    fn double_rule_changes_nothing() {
        let (d, r) = repo();
        assert!(r.ignore_add("file", "x.txt").unwrap().added);
        let before = rules(&d);
        assert!(!r.ignore_add("file", "x.txt").unwrap().added);
        assert_eq!(rules(&d), before);
    }

    #[test]
    fn bad_pattern_changes_nothing() {
        let (d, r) = repo();
        fs::write(d.path().join(FILE), "*.log\n").unwrap();
        let t = r.ignore_text().unwrap();
        let e = r
            .ignore_set_text("ok\n[z-a]\n", &t.stamp)
            .unwrap_err()
            .to_string();
        assert!(e.contains("line 2"), "{e}");
        assert_eq!(rules(&d), "*.log\n");
        r.ignore_set_text("*.log\n*.out\n", &t.stamp).unwrap();
        // the file changed since it was loaded
        assert!(r.ignore_set_text("x\n", &t.stamp).is_err());
        assert_eq!(rules(&d), "*.log\n*.out\n");
    }

    #[test]
    fn paths_outside_refused() {
        let (d, r) = repo();
        for p in [
            "/etc/x",
            "../x",
            "a/../b",
            "",
            ".butlerignore",
            ".butler/x",
            "C:/x",
            r"C:\x",
            "c:",
            "z:relative",
            "a:b", // Deliberately refused at the root: Windows reads it as a drive-relative path.
            "//server/x",
            r"\\server\x",
            "a//b",
            "a\nb",
        ] {
            assert!(r.ignore_add("file", p).is_err(), "{p}");
        }
        assert!(!d.path().join(FILE).exists());
        for p in ["sub/a:b", "ab:c"] {
            assert!(r.ignore_add("file", p).is_ok(), "{p}");
        }
    }

    #[test]
    fn link_refused() {
        let (d, r) = repo();
        let target = d.path().join("elsewhere");
        fs::write(&target, "*.log\n").unwrap();
        let at = d.path().join(FILE);
        #[cfg(unix)]
        let ok = std::os::unix::fs::symlink(&target, &at).is_ok();
        #[cfg(windows)]
        let ok = std::os::windows::fs::symlink_file(&target, &at).is_ok();
        if !ok {
            return; // this system cannot make links
        }
        assert!(r.ignore_text().unwrap().link);
        assert!(r.ignore_add("file", "x").is_err());
        assert!(r.ignore_set_text("x\n", "").is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), "*.log\n");
    }

    #[test]
    fn saved_file_stays_tracked() {
        let (d, r) = repo();
        fs::write(d.path().join("a.txt"), "1").unwrap();
        r.commit("one", false, &[]).unwrap();
        let a = r.ignore_add("type", "a.txt").unwrap();
        assert_eq!(a.tracked, vec!["a.txt"]);
        fs::write(d.path().join("a.txt"), "2").unwrap();
        assert_eq!(r.status(false).unwrap().modified, vec!["a.txt"]);
    }
}
