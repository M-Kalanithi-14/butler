//! Folder remote (SPEC §10). One transport today; the `Transport` trait keeps room for HTTP and Git export.
use butler_store::atomic_write;
use butler_store::pack::{ids_in, pack_names, PackWriter};
use butler_types::{Error, ObjectId, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

pub const FORMAT: &str = "butler-remote 1\n";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Owner {
    pub name: String,
    pub email: String,
    pub device: String,
}

/// A lock record (SPEC §9.3).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LockRecord {
    pub path: String,
    pub owner: Owner,
    pub time: i64,
    pub branch: String,
    pub note: String,
}

/// One ref written by one device.
#[derive(Clone, Debug, PartialEq)]
pub struct RemoteRef {
    pub device: String,
    /// For example `branches/main`.
    pub name: String,
    pub id: ObjectId,
}

pub trait Transport {
    /// Ids the remote already holds.
    fn have(&self) -> Result<HashSet<ObjectId>>;
    fn pack_names(&self) -> Vec<String>;
    /// Copy one pack and its index into `dir`.
    fn fetch_pack(&self, name: &str, dir: &Path) -> Result<()>;
    fn push_pack(&self, w: PackWriter) -> Result<String>;
    fn write_ref(&self, device: &str, name: &str, id: ObjectId) -> Result<()>;
    /// All valid refs, plus a warning for each entry that was ignored.
    fn read_refs(&self) -> Result<(Vec<RemoteRef>, Vec<String>)>;
    /// Exclusive create. `Err(existing)` when somebody holds it.
    fn lock_create(&self, rec: &LockRecord) -> Result<std::result::Result<(), LockRecord>>;
    fn lock_read(&self, path: &str) -> Result<Option<LockRecord>>;
    fn lock_release(&self, rec: &LockRecord, by: &Owner, forced: bool) -> Result<()>;
    fn locks(&self) -> Result<Vec<LockRecord>>;
}

pub struct FolderRemote {
    pub root: PathBuf,
}

fn io(p: &Path) -> impl Fn(std::io::Error) -> Error + '_ {
    move |e| Error::io(p, e)
}

/// First 32 hex digits of BLAKE3 of the normalised path (SPEC §10.4).
pub fn path_hash(path: &str) -> String {
    blake3::hash(path.as_bytes()).to_hex()[..32].to_string()
}

fn is_device(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Ref names the folder accepts. A cloud "conflict copy" such as `main (1)` fails this.
fn valid_ref_name(s: &str) -> bool {
    !s.is_empty()
        && s.split('/').all(|p| {
            !p.is_empty()
                && !p.starts_with('.')
                && p.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        })
}

impl FolderRemote {
    /// Open an existing remote folder, or make a new one when the folder is empty or missing.
    pub fn open_or_init(root: &Path) -> Result<Self> {
        let f = root.join("FORMAT");
        match fs::read_to_string(&f) {
            Ok(s) if s == FORMAT => {}
            Ok(_) => {
                return Err(Error::User(format!(
                    "{} is not a Butler remote (unknown FORMAT); pick another folder",
                    root.display()
                )))
            }
            Err(_) => {
                let empty = fs::read_dir(root)
                    .map(|mut d| d.next().is_none())
                    .unwrap_or(true);
                if !empty {
                    return Err(Error::User(format!(
                        "{} has files but is not a Butler remote; pick an empty folder",
                        root.display()
                    )));
                }
                for d in ["packs", "refs", "locks", "locks-history"] {
                    fs::create_dir_all(root.join(d)).map_err(io(&root.join(d)))?;
                }
                atomic_write(&root.join("tmp"), &f, FORMAT.as_bytes())?;
                let _ = fs::remove_dir(root.join("tmp"));
            }
        }
        Ok(FolderRemote {
            root: root.to_path_buf(),
        })
    }

    /// Open a remote that must exist.
    pub fn open(root: &Path) -> Result<Self> {
        if !root.join("FORMAT").is_file() {
            return Err(Error::User(format!(
                "{} is not a Butler remote; check the folder, or run `butler push` once to make it",
                root.display()
            )));
        }
        Self::open_or_init(root)
    }

    fn packs(&self) -> PathBuf {
        self.root.join("packs")
    }
    fn lock_file(&self, path: &str) -> PathBuf {
        self.root
            .join("locks")
            .join(format!("{}.json", path_hash(path)))
    }
}

impl Transport for FolderRemote {
    fn have(&self) -> Result<HashSet<ObjectId>> {
        ids_in(&self.packs())
    }

    fn pack_names(&self) -> Vec<String> {
        pack_names(&self.packs())
    }

    fn fetch_pack(&self, name: &str, dir: &Path) -> Result<()> {
        fs::create_dir_all(dir).map_err(io(dir))?;
        for ext in ["pack", "idx"] {
            let (from, to) = (
                self.packs().join(format!("{name}.{ext}")),
                dir.join(format!("{name}.{ext}")),
            );
            if to.exists() {
                continue;
            }
            // pack first, index last: an index marks a complete pack
            let tmp = dir.join(format!(".fetch-{}-{name}.{ext}", std::process::id()));
            fs::copy(&from, &tmp).map_err(io(&from))?;
            fs::rename(&tmp, &to).map_err(io(&to))?;
        }
        Ok(())
    }

    fn push_pack(&self, w: PackWriter) -> Result<String> {
        w.finish(&self.packs())
    }

    fn write_ref(&self, device: &str, name: &str, id: ObjectId) -> Result<()> {
        if !is_device(device) || !valid_ref_name(name) {
            return Err(Error::User(format!(
                "cannot write ref '{name}' for device '{device}'"
            )));
        }
        atomic_write(
            &self.root.join("tmp"),
            &self.root.join("refs").join(device).join(name),
            format!("{id}\n").as_bytes(),
        )?;
        let _ = fs::remove_dir(self.root.join("tmp"));
        Ok(())
    }

    fn read_refs(&self) -> Result<(Vec<RemoteRef>, Vec<String>)> {
        let (mut out, mut warns) = (vec![], vec![]);
        let base = self.root.join("refs");
        let Ok(devs) = fs::read_dir(&base) else {
            return Ok((out, warns));
        };
        for d in devs.flatten() {
            let dn = d.file_name().to_string_lossy().into_owned();
            if !d.path().is_dir() || !is_device(&dn) {
                warns.push(format!(
                    "ignored remote entry refs/{dn}: not a device folder (a sync conflict copy?)"
                ));
                continue;
            }
            let mut stack = vec![(d.path(), String::new())];
            while let Some((dir, pre)) = stack.pop() {
                for e in fs::read_dir(&dir).map_err(io(&dir))?.flatten() {
                    let n = e.file_name().to_string_lossy().into_owned();
                    let rel = if pre.is_empty() {
                        n.clone()
                    } else {
                        format!("{pre}/{n}")
                    };
                    if e.path().is_dir() {
                        stack.push((e.path(), rel));
                        continue;
                    }
                    let id = fs::read_to_string(e.path())
                        .ok()
                        .and_then(|s| ObjectId::from_hex(s.trim()));
                    match (valid_ref_name(&rel), id) {
                        (true, Some(id)) => out.push(RemoteRef { device: dn.clone(), name: rel, id }),
                        _ => warns.push(format!("ignored remote ref refs/{dn}/{rel}: not a valid ref (a sync conflict copy?)")),
                    }
                }
            }
        }
        out.sort_by(|a, b| (&a.device, &a.name).cmp(&(&b.device, &b.name)));
        Ok((out, warns))
    }

    fn lock_create(&self, rec: &LockRecord) -> Result<std::result::Result<(), LockRecord>> {
        let p = self.lock_file(&rec.path);
        if let Some(d) = p.parent() {
            fs::create_dir_all(d).map_err(io(d))?;
        }
        let body = serde_json::to_vec_pretty(rec).map_err(|e| Error::Internal(e.to_string()))?;
        match fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(mut f) => {
                use std::io::Write;
                f.write_all(&body)
                    .and_then(|()| f.sync_all())
                    .map_err(io(&p))?;
                Ok(Ok(()))
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                match self.lock_read(&rec.path)? {
                    Some(cur) => Ok(Err(cur)),
                    // the other side may still be writing the file: treat as held by an unknown owner
                    None => Ok(Err(LockRecord {
                        owner: Owner {
                            name: "someone".into(),
                            email: String::new(),
                            device: String::new(),
                        },
                        ..rec.clone()
                    })),
                }
            }
            Err(e) => Err(Error::io(&p, e)),
        }
    }

    fn lock_read(&self, path: &str) -> Result<Option<LockRecord>> {
        let p = self.lock_file(path);
        match fs::read(&p) {
            Ok(b) => Ok(serde_json::from_slice(&b).ok()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(Error::io(&p, e)),
        }
    }

    fn lock_release(&self, rec: &LockRecord, by: &Owner, forced: bool) -> Result<()> {
        let h = self.root.join("locks-history");
        fs::create_dir_all(&h).map_err(io(&h))?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let note = serde_json::json!({"lock": rec, "released_by": by, "forced": forced, "released_at": now});
        let f = h.join(format!("{now}-{}-{}.json", path_hash(&rec.path), by.device));
        atomic_write(&self.root.join("tmp"), &f, note.to_string().as_bytes())?;
        let _ = fs::remove_dir(self.root.join("tmp"));
        let p = self.lock_file(&rec.path);
        match fs::remove_file(&p) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(Error::io(&p, e)),
        }
    }

    fn locks(&self) -> Result<Vec<LockRecord>> {
        let d = self.root.join("locks");
        let mut v: Vec<LockRecord> = fs::read_dir(&d)
            .map(|rd| {
                rd.flatten()
                    .filter_map(|e| serde_json::from_slice(&fs::read(e.path()).ok()?).ok())
                    .collect()
            })
            .unwrap_or_default();
        v.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(v)
    }
}

/// Group refs by name for quick lookup of every device's tip.
pub fn tips(refs: &[RemoteRef], name: &str) -> BTreeMap<String, ObjectId> {
    refs.iter()
        .filter(|r| r.name == name)
        .map(|r| (r.device.clone(), r.id))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owner(d: &str) -> Owner {
        Owner {
            name: "n".into(),
            email: "e".into(),
            device: d.repeat(32),
        }
    }

    #[test]
    fn refs_ignore_conflict_copies_and_locks_are_exclusive() {
        let t = tempfile::tempdir().unwrap();
        let r = FolderRemote::open_or_init(t.path()).unwrap();
        let id = ObjectId::of("commit", b"x");
        r.write_ref(&"a".repeat(32), "branches/main", id).unwrap();
        fs::write(
            t.path()
                .join("refs")
                .join("a".repeat(32))
                .join("branches")
                .join("main (1)"),
            format!("{id}\n"),
        )
        .unwrap();
        let (refs, warns) = r.read_refs().unwrap();
        assert_eq!(refs.len(), 1);
        assert_eq!(warns.len(), 1, "{warns:?}");
        assert_eq!(tips(&refs, "branches/main").len(), 1);

        let rec = |d: &str| LockRecord {
            path: "a/b.docx".into(),
            owner: owner(d),
            time: 1,
            branch: "main".into(),
            note: String::new(),
        };
        assert!(r.lock_create(&rec("a")).unwrap().is_ok());
        let held = r.lock_create(&rec("b")).unwrap().unwrap_err();
        assert_eq!(held.owner.device, "a".repeat(32));
        r.lock_release(&rec("a"), &owner("b"), true).unwrap();
        assert!(r.lock_create(&rec("b")).unwrap().is_ok());
        assert_eq!(
            fs::read_dir(t.path().join("locks-history"))
                .unwrap()
                .count(),
            1
        );
    }
}
