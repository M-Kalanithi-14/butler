//! Export to Git (SPEC M12): history through `git fast-import`, large files as Git LFS pointers.
//! shortcut: file policies come from the `.butlerattributes` in the working folder, not from each old commit.
use super::*;
use sha2::{Digest, Sha256};
use std::io::BufWriter;
use std::process::{Child, ChildStdin, Command, Stdio};

#[derive(Debug, Serialize)]
pub struct GitExport {
    pub commits: usize,
    pub branches: Vec<String>,
    pub tags: Vec<String>,
    pub lfs_files: usize,
}

/// Default size above which a file goes to Git LFS.
pub const LFS_THRESHOLD: u64 = 1 << 20;

fn quote(path: &str) -> String {
    format!(
        "\"{}\"",
        path.replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
    )
}

fn clean(s: &str, fallback: &str) -> String {
    let t: String = s
        .chars()
        .map(|c| if "<>\n\r".contains(c) { '_' } else { c })
        .collect();
    let t = t.trim().to_string();
    if t.is_empty() {
        fallback.to_string()
    } else {
        t
    }
}

fn ident(p: &Person, time: i64, tz: i16) -> String {
    let a = tz.unsigned_abs();
    format!(
        "{} <{}> {} {}{:02}{:02}",
        clean(&p.name, "unknown"),
        clean(&p.email, ""),
        time,
        if tz < 0 { '-' } else { '+' },
        a / 60,
        a % 60
    )
}

fn git_fail(what: &str, stderr: &[u8]) -> Error {
    Error::User(format!(
        "git {what} failed: {}",
        String::from_utf8_lossy(stderr).trim()
    ))
}

fn git(dir: &Path, args: &[&str]) -> Result<()> {
    let o = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .map_err(|e| {
            Error::User(format!(
                "cannot run git ({e}); install Git and put it on PATH"
            ))
        })?;
    if o.status.success() {
        Ok(())
    } else {
        Err(git_fail(args.first().copied().unwrap_or(""), &o.stderr))
    }
}

fn ref_ok(name: &str) -> bool {
    !name.is_empty()
        && !name.contains("..")
        && !name.contains(['~', '^', ':', '?', '*', '[', '\\', ' ', '@'])
        && !name.starts_with(['/', '.', '-'])
        && !name.ends_with(['/', '.'])
        && !name.ends_with(".lock")
}

impl Repo {
    /// Make a Git repository in `dest` with the same commits, branches and tags. Files above `lfs_threshold`
    /// bytes, or with policy `lock` or `store`, become LFS pointers; their bytes go to `.git/lfs/objects`.
    pub fn export_git(&self, dest: &Path, lfs_threshold: u64) -> Result<GitExport> {
        let r = self.export_git_inner(dest, lfs_threshold)?;
        self.audit(
            "export",
            json!({"what": "git", "to": dest.display().to_string(), "commits": r.commits}),
        )?;
        Ok(r)
    }

    fn export_git_inner(&self, dest: &Path, lfs_threshold: u64) -> Result<GitExport> {
        if dest.exists()
            && fs::read_dir(dest)
                .map_err(|e| Error::io(dest, e))?
                .next()
                .is_some()
        {
            return Err(Error::User(format!(
                "{} is not empty; pick a new or empty folder",
                dest.display()
            )));
        }
        let mut tips: Vec<(String, ObjectId)> = vec![];
        for r in self.store.list_refs("refs/branches")? {
            if let Some(id) = self.store.read_ref(&r)? {
                tips.push((r.trim_start_matches("refs/branches/").to_string(), id));
            }
        }
        let mut tags: Vec<(String, ObjectId)> = vec![];
        for dir in ["tags", "milestones"] {
            for r in self.store.list_refs(&format!("refs/{dir}"))? {
                let name = r.trim_start_matches(&format!("refs/{dir}/")).to_string();
                if let Some(id) = self.store.read_ref(&r)? {
                    if !tags.iter().any(|t| t.0 == name) && ref_ok(&name) {
                        tags.push((name, self.peel(id)?));
                    }
                }
            }
        }
        // parents before children
        let mut order = vec![];
        let mut seen: HashSet<ObjectId> = HashSet::new();
        let mut stack: Vec<(ObjectId, bool)> = tips
            .iter()
            .map(|t| t.1)
            .chain(tags.iter().map(|t| t.1))
            .map(|i| (i, false))
            .collect();
        while let Some((id, done)) = stack.pop() {
            if done {
                order.push(id);
            } else if seen.insert(id) {
                stack.push((id, true));
                for p in &self.commit_obj(&id)?.parents {
                    stack.push((*p, false));
                }
            }
        }

        for id in &order {
            self.vet_version(id)?; // FR-44: no path that leaves the project goes into the Git repository
        }
        let (attrs, _) = butler_policy::Attrs::load(&self.root)?;
        fs::create_dir_all(dest).map_err(|e| Error::io(dest, e))?;
        git(dest, &["init", "-q"])?;
        let lfs_dir = dest.join(".git").join("lfs");
        let mut child: Child = Command::new("git")
            .args(["fast-import", "--quiet"])
            .current_dir(dest)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| {
                Error::User(format!(
                    "cannot run git ({e}); install Git and put it on PATH"
                ))
            })?;
        let mut w: BufWriter<ChildStdin> = BufWriter::new(child.stdin.take().expect("piped stdin"));
        let io = |e: std::io::Error| Error::Internal(format!("write to git fast-import: {e}"));
        let mut next = 0u32;
        let mut marks: HashMap<ObjectId, u32> = HashMap::new();
        let mut blobs: HashMap<(ObjectId, bool), u32> = HashMap::new();
        let mut lfs_count = 0usize;
        let mut lfs_seen: HashSet<ObjectId> = HashSet::new();
        for id in &order {
            let c = self.commit_obj(id)?;
            let files = self.files_of(id)?;
            let mut lines: Vec<String> = vec![];
            let mut lfs_paths: Vec<String> = vec![];
            let mut user_attrs: Option<Vec<u8>> = None;
            for (k, l) in &files {
                if l.kind == EntryKind::Dir {
                    continue;
                }
                if k == ".gitattributes" {
                    user_attrs = Some(self.blob_bytes(&l.id)?);
                    continue;
                }
                let m: BlobManifest = self.read(TAG_BLOB, &l.id)?;
                let big = l.kind == EntryKind::File
                    && (m.size > lfs_threshold
                        || matches!(
                            attrs.resolve(k).policy,
                            Some(butler_policy::Policy::Lock | butler_policy::Policy::Store)
                        ));
                let mark = match blobs.get(&(l.id, big)) {
                    Some(m) => *m,
                    None => {
                        next += 1;
                        let mark = next;
                        self.emit_blob(&mut w, &m, big, mark, &lfs_dir)?;
                        if big && lfs_seen.insert(l.id) {
                            lfs_count += 1;
                        }
                        blobs.insert((l.id, big), mark);
                        mark
                    }
                };
                if big {
                    let esc: String = k
                        .chars()
                        .flat_map(|c| {
                            if " *?[]#!\\".contains(c) {
                                vec!['\\', c]
                            } else {
                                vec![c]
                            }
                        })
                        .collect();
                    lfs_paths.push(format!("{esc} filter=lfs diff=lfs merge=lfs -text\n"));
                }
                let mode = match l.kind {
                    EntryKind::Symlink => "120000",
                    _ if l.exec => "100755",
                    _ => "100644",
                };
                lines.push(format!("M {mode} :{mark} {}\n", quote(k)));
            }
            if !lfs_paths.is_empty() || user_attrs.is_some() {
                let mut text = user_attrs.unwrap_or_default();
                if !text.is_empty() && !text.ends_with(b"\n") {
                    text.push(b'\n');
                }
                text.extend(lfs_paths.concat().into_bytes());
                lines.push(format!(
                    "M 100644 inline \".gitattributes\"\ndata {}\n{}\n",
                    text.len(),
                    String::from_utf8_lossy(&text)
                ));
            }
            next += 1;
            marks.insert(*id, next);
            let msg = c.message.as_bytes();
            if c.parents.is_empty() {
                writeln!(w, "reset refs/butler/all").map_err(io)?;
            }
            write!(
                w,
                "commit refs/butler/all\nmark :{next}\nauthor {}\ncommitter {}\ndata {}\n",
                ident(&c.author, c.time, c.tz_offset_min),
                ident(&c.committer, c.time, c.tz_offset_min),
                msg.len()
            )
            .map_err(io)?;
            w.write_all(msg).map_err(io)?;
            w.write_all(b"\n").map_err(io)?;
            for (i, p) in c.parents.iter().enumerate() {
                let m = marks
                    .get(p)
                    .ok_or_else(|| Error::Internal("parent not exported".into()))?;
                writeln!(w, "{} :{m}", if i == 0 { "from" } else { "merge" }).map_err(io)?;
            }
            w.write_all(b"deleteall\n").map_err(io)?;
            for l in &lines {
                w.write_all(l.as_bytes()).map_err(io)?;
            }
            w.write_all(b"\n").map_err(io)?;
        }
        let mut done_branches = vec![];
        for (n, id) in &tips {
            if ref_ok(n) {
                write!(w, "reset refs/heads/{n}\nfrom :{}\n\n", marks[id]).map_err(io)?;
                done_branches.push(n.clone());
            }
        }
        for (n, id) in &tags {
            write!(w, "reset refs/tags/{n}\nfrom :{}\n\n", marks[id]).map_err(io)?;
        }
        w.flush().map_err(io)?;
        drop(w);
        let out = child
            .wait_with_output()
            .map_err(|e| Error::Internal(format!("git fast-import: {e}")))?;
        if !out.status.success() {
            return Err(git_fail("fast-import", &out.stderr));
        }
        let _ = git(dest, &["update-ref", "-d", "refs/butler/all"]);
        let cur = self.current_branch()?;
        if done_branches.contains(&cur) {
            git(
                dest,
                &["symbolic-ref", "HEAD", &format!("refs/heads/{cur}")],
            )?;
            git(dest, &["checkout", "-q", "-f", &cur])?;
        }
        let _ = fs::remove_dir_all(lfs_dir.join("tmp"));
        Ok(GitExport {
            commits: order.len(),
            branches: done_branches,
            tags: tags.into_iter().map(|t| t.0).collect(),
            lfs_files: lfs_count,
        })
    }

    fn blob_bytes(&self, id: &ObjectId) -> Result<Vec<u8>> {
        let m: BlobManifest = self.read(TAG_BLOB, id)?;
        let mut v = Vec::with_capacity(m.size as usize);
        for c in &m.chunks {
            v.extend(self.store.get(TAG_CHUNK, &c.id)?);
        }
        Ok(v)
    }

    /// One `blob` command. LFS: the pointer goes to Git, the bytes to `.git/lfs/objects/aa/bb/<sha256>`.
    fn emit_blob(
        &self,
        w: &mut impl Write,
        m: &BlobManifest,
        lfs: bool,
        mark: u32,
        lfs_dir: &Path,
    ) -> Result<()> {
        let io = |e: std::io::Error| Error::Internal(format!("write to git fast-import: {e}"));
        if lfs {
            let tmpd = lfs_dir.join("tmp");
            fs::create_dir_all(&tmpd).map_err(|e| Error::io(&tmpd, e))?;
            let tmp = tmpd.join(mark.to_string());
            let mut f = File::create(&tmp).map_err(|e| Error::io(&tmp, e))?;
            let mut sha = Sha256::new();
            for c in &m.chunks {
                let data = self.store.get(TAG_CHUNK, &c.id)?;
                sha.update(&data);
                f.write_all(&data).map_err(|e| Error::io(&tmp, e))?;
            }
            drop(f);
            let oid = sign::to_hex(&sha.finalize()[..]);
            let dir = lfs_dir.join("objects").join(&oid[..2]).join(&oid[2..4]);
            fs::create_dir_all(&dir).map_err(|e| Error::io(&dir, e))?;
            let obj = dir.join(&oid);
            if obj.exists() {
                let _ = fs::remove_file(&tmp);
            } else {
                butler_store::retry_busy(|| fs::rename(&tmp, &obj))
                    .map_err(|e| Error::io(&obj, e))?;
            }
            let ptr = format!(
                "version https://git-lfs.github.com/spec/v1\noid sha256:{oid}\nsize {}\n",
                m.size
            );
            write!(w, "blob\nmark :{mark}\ndata {}\n{ptr}\n", ptr.len()).map_err(io)?;
        } else {
            write!(w, "blob\nmark :{mark}\ndata {}\n", m.size).map_err(io)?;
            for c in &m.chunks {
                w.write_all(&self.store.get(TAG_CHUNK, &c.id)?)
                    .map_err(io)?;
            }
            w.write_all(b"\n").map_err(io)?;
        }
        Ok(())
    }
}
