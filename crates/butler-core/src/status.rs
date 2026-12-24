//! `status`: compare the working tree with HEAD (SPEC §13.2).
use super::index::{IEntry, Index};
use super::walk::{walk, WFile};
use super::*;
use rayon::prelude::*;

#[derive(Debug, Default, Serialize)]
pub struct Status {
    pub branch: String,
    pub added: Vec<String>,
    pub modified: Vec<String>,
    pub deleted: Vec<String>,
    pub renamed: Vec<Rename>,
    pub ignored: Vec<String>,
    /// Unresolved merge conflicts.
    pub conflicted: Vec<String>,
    /// Files of other version control systems (`.git` ...) that the newest version still holds (made before
    /// FR-34). They are not compared; the next commit leaves them out.
    #[serde(skip_serializing_if = "is_zero")]
    pub other_vcs: usize,
}

#[derive(Debug, Serialize)]
pub struct Rename {
    pub from: String,
    pub to: String,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

impl Status {
    pub fn is_clean(&self) -> bool {
        self.added.is_empty()
            && self.modified.is_empty()
            && self.deleted.is_empty()
            && self.renamed.is_empty()
            && self.conflicted.is_empty()
    }
}

pub(crate) fn hash_file(f: &WFile) -> Result<ObjectId> {
    if f.symlink {
        let t = super::links::link_bytes(&f.abs)?;
        return Ok(ObjectId(*blake3::hash(&t).as_bytes()));
    }
    let file = File::open(&f.abs).map_err(|e| Error::io(&f.abs, e))?;
    let mut h = blake3::Hasher::new();
    h.update_reader(file).map_err(|e| Error::io(&f.abs, e))?;
    Ok(ObjectId(*h.finalize().as_bytes()))
}

impl Repo {
    pub(crate) fn manifest_hash(&self, l: &Leaf) -> Result<ObjectId> {
        Ok(self.read::<BlobManifest>(TAG_BLOB, &l.id)?.content_hash)
    }

    /// Changes in the working tree compared with HEAD. Updates the index cache.
    pub fn status(&self, with_ignored: bool) -> Result<Status> {
        let head_files = match self.head_commit()? {
            Some(h) => self.files_of(&h)?,
            None => BTreeMap::new(),
        };
        let ignore = butler_policy::Ignore::load(&self.root)?;
        // a stopped change can leave two spellings of one name: say how to put the folder back, not only that
        let walked = walk(&self.root, &ignore, &head_files).map_err(|e| {
            match self.stopped_note_error() {
                Some(n) if e.to_string().contains("two names differ only by case") => n,
                Some(n) => Error::User(format!("{e}\n{n}")),
                None => e,
            }
        })?;
        let mut idx = Index::load(&self.store);
        // Hash only files whose size, mtime or racy state says the cache cannot be trusted.
        let hashed: Vec<Result<(ObjectId, Option<ObjectId>)>> = walked
            .files
            .par_iter()
            .map(|f| match idx.fresh(f) {
                Some(e) => Ok((e.content_hash, e.blob)),
                None => hash_file(f).map(|h| (h, None)),
            })
            .collect();
        let mut st = Status {
            branch: self
                .head_ref()?
                .trim_start_matches("refs/branches/")
                .to_string(),
            conflicted: self.conflicted(),
            other_vcs: match self.head_commit()? {
                Some(h) => self
                    .files_of_all(&h)?
                    .keys()
                    .filter(|k| butler_policy::reserved(k))
                    .count(),
                None => 0,
            },
            ..Default::default()
        };
        let mut added: Vec<(String, ObjectId)> = vec![];
        let mut seen: HashSet<&str> = HashSet::new();
        let mut new_entries = BTreeMap::new();
        for (f, r) in walked.files.iter().zip(hashed) {
            let (hash, blob) = r?;
            seen.insert(f.rel.as_str());
            let mut entry_blob = blob;
            match head_files.get(&f.rel) {
                None => added.push((f.rel.clone(), hash)),
                // a file where a link was, or a link where a file was, with the same bytes
                Some(l) if (l.kind == EntryKind::Symlink) != f.symlink => {
                    st.modified.push(f.rel.clone());
                    entry_blob = None;
                }
                Some(l) if blob == Some(l.id) => {}
                Some(l) => {
                    if self.manifest_hash(l)? == hash {
                        entry_blob = Some(l.id);
                    } else {
                        st.modified.push(f.rel.clone());
                        entry_blob = None;
                    }
                }
            }
            new_entries.insert(
                f.rel.clone(),
                IEntry {
                    size: f.size,
                    mtime_ns: f.mtime_ns,
                    content_hash: hash,
                    blob: entry_blob,
                },
            );
        }
        let mut deleted: Vec<(String, ObjectId)> = vec![];
        // a link that Butler could not make here is not "deleted": it was never here (and a commit keeps it)
        // (status only reads the list; a command that holds the lock drops an entry whose path is here)
        let skipped = self.skipped_links()?;
        for (k, l) in &head_files {
            if l.kind == EntryKind::Symlink && skipped.contains(k) {
                continue;
            }
            if !seen.contains(k.as_str()) {
                deleted.push((k.clone(), self.manifest_hash(l)?));
            }
        }
        // Exact renames: a deleted and an added path with the same content.
        let mut by_hash: BTreeMap<ObjectId, Vec<String>> = BTreeMap::new();
        for (p, h) in &deleted {
            by_hash.entry(*h).or_default().push(p.clone());
        }
        let mut gone: HashSet<String> = HashSet::new();
        for (p, h) in added {
            match by_hash
                .get_mut(&h)
                .and_then(|v| (!v.is_empty()).then(|| v.remove(0)))
            {
                Some(from) => {
                    gone.insert(from.clone());
                    st.renamed.push(Rename { from, to: p });
                }
                None => st.added.push(p),
            }
        }
        st.deleted = deleted
            .into_iter()
            .map(|(p, _)| p)
            .filter(|p| !gone.contains(p))
            .collect();
        if with_ignored {
            st.ignored = walked.ignored;
        }
        idx.entries = new_entries;
        idx.save(&self.store);
        Ok(st)
    }
}
