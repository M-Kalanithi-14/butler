//! `.butlerignore`, `.butlerattributes` and policy resolution (SPEC §9).
use butler_types::{Error, Result};
use globset::{GlobBuilder, GlobMatcher};
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use std::collections::BTreeMap;
use std::path::Path;

/// Built-in ignore patterns, always on unless negated in `.butlerignore` (SPEC §9.2).
pub const DEFAULT_IGNORE: &str = ".butler/\n~$*\n*.tmp\n.~lock.*#\nThumbs.db\ndesktop.ini\n.DS_Store\n*.dwl\n*.dwl2\n*.bak\n*.[0-9][0-9][0-9][0-9].rvt\n*.[0-9][0-9][0-9][0-9].rfa\n.ipynb_checkpoints/\n__pycache__/\n*.pyc\nslprj/\n*.asv\n*.autosave\n/butler-graph.png\n";

/// One name of another version control system (`.git`, `.hg`, `.svn`), in every spelling that Windows or macOS
/// reads as the same name, as Git itself refuses them: any letter case, trailing dots and spaces, an NTFS stream
/// (`.git:x`), the short names (`git~1`) and the characters that macOS ignores. `.gitignore` and `.github` are
/// normal names (SPEC.md 9.2).
pub fn reserved_name(name: &str) -> bool {
    let s = plain(name);
    // the short names NTFS gives a folder when GIT~1 is taken (Git refuses ~1 to ~4 as well); the hashed names
    // after that are not covered (shortcut: Git does not cover them either, so no check can be more exact)
    let short = |stem: &str| {
        s.strip_prefix(stem)
            .is_some_and(|n| matches!(n, "~1" | "~2" | "~3" | "~4"))
    };
    matches!(s.as_str(), ".git" | ".hg" | ".svn") || short("git") || short("hg") || short("svn")
}

/// A name as a disk may read it: no characters that macOS ignores, no NTFS stream, no trailing dots or spaces, lower case.
fn plain(name: &str) -> String {
    let s: String = name
        .chars()
        .filter(|c| {
            !matches!(*c, '\u{200c}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{206a}'..='\u{206f}' | '\u{feff}')
        })
        .collect();
    let s = s.split(':').next().unwrap_or("");
    s.trim_end_matches(['.', ' ']).to_lowercase()
}

/// Butler's own folder `.butler`, in every spelling that a disk may read as the same name (FR-44). Checked on every
/// system: a version that is fine on Linux must not be able to harm a Windows or macOS disk.
pub fn butler_dir(name: &str) -> bool {
    plain(name) == ".butler"
}

/// A path with a reserved part, at any depth (folder or file): never read, saved, written or removed.
pub fn reserved(rel: &str) -> bool {
    rel.split(['/', '\\']).any(reserved_name)
}

/// Ignore rules: defaults plus the root `.butlerignore`.
pub struct Ignore(Gitignore);

impl Ignore {
    pub fn load(root: &Path) -> Result<Ignore> {
        let mut b = GitignoreBuilder::new(root);
        for l in DEFAULT_IGNORE.lines() {
            b.add_line(None, l)
                .map_err(|e| Error::Internal(e.to_string()))?;
        }
        let f = root.join(".butlerignore");
        // a link here is not read through (FR-31): the rules of a project are in its own file
        if std::fs::symlink_metadata(&f).is_ok_and(|m| m.is_file()) {
            if let Some(e) = b.add(&f) {
                return Err(Error::User(format!(
                    "{}: {e}; fix the pattern",
                    f.display()
                )));
            }
        }
        b.build()
            .map(Ignore)
            .map_err(|e| Error::Internal(e.to_string()))
    }
    /// The rules the text of a `.butlerignore` would give, or the first line that cannot be read (1-based) and why.
    pub fn from_text(root: &Path, text: &str) -> std::result::Result<Ignore, (usize, String)> {
        let mut b = GitignoreBuilder::new(root);
        for l in DEFAULT_IGNORE.lines() {
            b.add_line(None, l).map_err(|e| (0, e.to_string()))?;
        }
        for (n, l) in text.lines().enumerate() {
            let l = if n == 0 {
                l.trim_start_matches('\u{feff}')
            } else {
                l
            };
            b.add_line(None, l).map_err(|e| (n + 1, e.to_string()))?;
        }
        b.build().map(Ignore).map_err(|e| (0, e.to_string()))
    }
    /// `rel` uses `/` and is relative to the repository root.
    pub fn is_ignored(&self, rel: &str, is_dir: bool) -> bool {
        self.0.matched(Path::new(rel), is_dir).is_ignore()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Policy {
    Merge,
    Lock,
    Store,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AttrVal {
    On,
    Off,
    Str(String),
}

/// Attributes that apply to one path (SPEC §9.1). Later lines win.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Resolved {
    pub policy: Option<Policy>,
    pub format: Option<String>,
    pub chunker: Option<String>,
    pub key: Vec<String>,
    pub proxy: Vec<String>,
    /// `-diff` sets this to false.
    pub diff: Option<bool>,
    pub phi: bool,
    /// Keys this version does not know, kept for later milestones.
    pub other: BTreeMap<String, AttrVal>,
}

#[derive(Default)]
pub struct Attrs {
    rules: Vec<(GlobMatcher, Vec<(String, AttrVal)>)>,
}

impl Attrs {
    /// Parse attribute text. Returns the rules and warnings for lines that were skipped.
    pub fn parse(text: &str) -> (Attrs, Vec<String>) {
        let (mut rules, mut warns) = (vec![], vec![]);
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut tok = line.split_whitespace();
            let Some(pat) = tok.next() else { continue };
            let pat = pat.trim_start_matches('/');
            let glob = if pat.contains('/') {
                pat.to_string()
            } else {
                format!("**/{pat}")
            };
            let m = match GlobBuilder::new(&glob)
                .literal_separator(true)
                .case_insensitive(true)
                .build()
            {
                Ok(g) => g.compile_matcher(),
                Err(e) => {
                    warns.push(format!(
                        ".butlerattributes line {}: bad pattern '{pat}': {e}",
                        n + 1
                    ));
                    continue;
                }
            };
            let attrs = tok
                .map(|t| match t.split_once('=') {
                    Some((k, v)) => (k.to_string(), AttrVal::Str(v.to_string())),
                    None => match t.strip_prefix('-') {
                        Some(k) => (k.to_string(), AttrVal::Off),
                        None => (t.to_string(), AttrVal::On),
                    },
                })
                .collect();
            rules.push((m, attrs));
        }
        (Attrs { rules }, warns)
    }

    pub fn load(root: &Path) -> Result<(Attrs, Vec<String>)> {
        let f = root.join(".butlerattributes");
        if std::fs::symlink_metadata(&f).is_ok_and(|m| m.file_type().is_symlink()) {
            return Ok((Attrs::default(), vec![])); // never read through a link
        }
        match std::fs::read_to_string(&f) {
            Ok(t) => Ok(Attrs::parse(&t)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok((Attrs::default(), vec![])),
            Err(e) => Err(Error::io(&f, e)),
        }
    }

    pub fn resolve(&self, rel: &str) -> Resolved {
        let mut r = Resolved::default();
        let list = |v: &str| {
            v.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect::<Vec<_>>()
        };
        for (m, attrs) in &self.rules {
            if !m.is_match(rel) {
                continue;
            }
            for (k, v) in attrs {
                match (k.as_str(), v) {
                    ("policy", AttrVal::Str(s)) => {
                        r.policy = match s.as_str() {
                            "merge" => Some(Policy::Merge),
                            "lock" => Some(Policy::Lock),
                            "store" => Some(Policy::Store),
                            _ => r.policy,
                        }
                    }
                    ("format", AttrVal::Str(s)) => r.format = Some(s.clone()),
                    ("chunker", AttrVal::Str(s)) => r.chunker = Some(s.clone()),
                    ("key", AttrVal::Str(s)) => r.key = list(s),
                    ("proxy", AttrVal::Str(s)) => r.proxy = list(s),
                    ("diff", AttrVal::Off) => r.diff = Some(false),
                    ("diff", AttrVal::On) => r.diff = Some(true),
                    ("phi", AttrVal::On) => r.phi = true,
                    ("phi", AttrVal::Str(s)) => r.phi = s == "true",
                    ("phi", AttrVal::Off) => r.phi = false,
                    (k, v) => {
                        r.other.insert(k.to_string(), v.clone());
                    }
                }
            }
        }
        r
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn reserved_names_in_every_spelling() {
        for p in [
            ".git",
            ".GIT/config",
            "a/.Git./x",
            ".git /x",
            "git~1/hooks",
            "git~2/hooks/post-checkout",
            "GIT~4",
            "hg~3/x",
            "svn~2",
            "GIT~1",
            "sub/.git",
            ".git::$INDEX_ALLOCATION/x",
            ".g\u{200c}it/x",
            ".hg/x",
            ".svn",
            "a\\.git\\b",
        ] {
            assert!(super::reserved(p), "{p}");
        }
        for p in [
            ".gitignore",
            ".github/x",
            ".git-notes",
            ".gitattributes",
            "git/x",
            "a.git/x",
            ".gi",
            "git~5",
            "git~12",
        ] {
            assert!(!super::reserved(p), "{p}");
        }
    }

    use super::*;

    #[test]
    fn default_ignores() {
        let d = tempfile::tempdir().unwrap();
        let i = Ignore::load(d.path()).unwrap();
        for p in [
            "~$report.docx",
            ".~lock.x.xlsx#",
            "model.0001.rvt",
            "Thumbs.db",
            "a/b/desktop.ini",
            "x.pyc",
            "slprj/a.mat",
        ] {
            assert!(
                i.is_ignored(p, false) || i.is_ignored(p.split('/').next().unwrap(), true),
                "{p}"
            );
        }
        assert!(i.is_ignored("__pycache__", true));
        assert!(
            i.is_ignored("butler-graph.png", false),
            "the `butler graph` image"
        );
        assert!(!i.is_ignored("a/butler-graph.png", false));
        for p in ["report.docx", "model.rvt", "notes.txt"] {
            assert!(!i.is_ignored(p, false), "{p}");
        }
    }

    #[test]
    fn user_negation_wins() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join(".butlerignore"), "!keep.bak\nsecret/\n").unwrap();
        let i = Ignore::load(d.path()).unwrap();
        assert!(!i.is_ignored("keep.bak", false));
        assert!(i.is_ignored("other.bak", false));
        assert!(i.is_ignored("secret", true));
    }

    #[test]
    fn attributes_later_lines_win() {
        let (a, w) = Attrs::parse("# c\n*.homer policy=lock proxy=exports/{stem}*.csv\nmodels/*.rvt policy=lock\n*.csv key=id,date\ndata/*.csv -diff phi\n*.homer policy=store\n");
        assert!(w.is_empty());
        assert_eq!(a.resolve("sim/a.homer").policy, Some(Policy::Store));
        assert_eq!(a.resolve("models/p.rvt").policy, Some(Policy::Lock));
        assert_eq!(a.resolve("models/deep/p.rvt").policy, None);
        let r = a.resolve("data/x.csv");
        assert_eq!(r.key, vec!["id", "date"]);
        assert_eq!(r.diff, Some(false));
        assert!(r.phi);
        assert_eq!(a.resolve("A.HOMER").proxy, vec!["exports/{stem}*.csv"]);
    }
}
