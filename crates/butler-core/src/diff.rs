//! `diff`: adapter-based change views between two versions or the working tree (SPEC §8, §13.2).
use super::*;
use butler_adapters::{
    guarded, AdapterError, Canonical, Change, ChangeSet, DiffOptions, Limits, Op, Registry,
};
use std::io::Read;

#[derive(Debug, Serialize)]
pub struct FileDiff {
    pub path: String,
    /// added | deleted | modified | renamed
    pub status: &'static str,
    pub changeset: ChangeSet,
    pub warnings: Vec<String>,
    /// Changes of the matching `proxy=` export files (SPEC §8.7).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub via_proxy: Vec<ChangeSet>,
    /// Before and after pictures as data URIs, for the HTML view of images.
    #[serde(skip)]
    pub preview: Option<Preview>,
}

#[derive(Debug, Clone)]
pub struct Preview {
    pub old: Option<String>,
    pub new: Option<String>,
}

fn b64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        o.push(T[(n >> 18) as usize & 63] as char);
        o.push(T[(n >> 12) as usize & 63] as char);
        o.push(if c.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        o.push(if c.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    o
}

/// What a diff run needs besides the two versions.
#[derive(Debug, Clone)]
pub struct DiffOpts {
    pub max_changes: usize,
    /// Show values Excel recalculated (same formula, new result).
    pub show_recalc: bool,
    /// Build picture previews (only the HTML view needs them).
    pub previews: bool,
}

/// Most changes shown for each new file when several files are compared (one file asked for alone gets `max_changes`).
const PREVIEW_CHANGES: usize = 20;
/// New files above this size are not parsed whole: type and size, and for text and tables the start of the file.
const BIG_FILE: u64 = 20 << 20;

/// Bytes read from new files by previews since the program started (a work counter for tests, not for use).
#[doc(hidden)]
pub static ADDED_BYTES_READ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

struct Counted<R>(R);
impl<R: Read> Read for Counted<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.0.read(buf)?;
        ADDED_BYTES_READ.fetch_add(n as u64, std::sync::atomic::Ordering::Relaxed);
        Ok(n)
    }
}

/// The left side of a version comparison.
#[derive(Debug, Clone, Copy)]
pub enum Left<'a> {
    /// A version (default HEAD).
    Rev(Option<&'a str>),
    /// Nothing at all: every file of the right version is new. For the first version of a history, which has no parent.
    Nothing,
}

/// One side of a file comparison.
#[derive(Clone)]
pub(crate) enum Src {
    Stored(Leaf),
    Work(PathBuf),
}

struct ChunkReader<'a> {
    store: &'a Store,
    chunks: std::vec::IntoIter<ChunkRef>,
    cur: std::io::Cursor<Vec<u8>>,
}
impl Read for ChunkReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        loop {
            let n = self.cur.read(buf)?;
            if n > 0 {
                return Ok(n);
            }
            match self.chunks.next() {
                None => return Ok(0),
                Some(c) => {
                    let d = self
                        .store
                        .get(TAG_CHUNK, &c.id)
                        .map_err(std::io::Error::other)?;
                    self.cur = std::io::Cursor::new(d);
                }
            }
        }
    }
}

fn hash_path(p: &Path) -> Result<ObjectId> {
    let (r, _) = links::work_reader(p).map_err(|e| Error::io(p, e))?;
    let mut h = blake3::Hasher::new();
    h.update_reader(r).map_err(|e| Error::io(p, e))?;
    Ok(ObjectId(*h.finalize().as_bytes()))
}

/// `c` with its contents taken out (the cells of each sheet, the shapes of each slide, a JSON document's members), so that a diff against it lists that content as added.
fn emptied(adapter: &str, c: &Canonical) -> Option<Canonical> {
    let mut e = c.clone();
    match adapter {
        "json" if c.is_object() => e = serde_json::json!({}),
        "json" if c.is_array() => e = serde_json::json!([]),
        "xlsx" => e["sheets"].as_array_mut()?.iter_mut().for_each(|s| {
            s["cells"] = serde_json::json!({});
        }),
        "pptx" => e["slides"].as_array_mut()?.iter_mut().for_each(|s| {
            s["shapes"] = serde_json::json!([]);
            s["notes"] = serde_json::json!("");
            s["images"] = serde_json::json!({});
        }),
        _ => return None,
    }
    Some(e)
}

impl Repo {
    fn open_src(&self, s: &Src) -> Result<(Box<dyn Read + '_>, u64, ObjectId)> {
        match s {
            Src::Stored(l) => {
                let m: BlobManifest = self.read(TAG_BLOB, &l.id)?;
                let r = ChunkReader {
                    store: &self.store,
                    chunks: m.chunks.into_iter(),
                    cur: std::io::Cursor::new(vec![]),
                };
                Ok((Box::new(r), m.size, m.content_hash))
            }
            Src::Work(p) => {
                let (r, size) = links::work_reader(p).map_err(|e| Error::io(p, e))?;
                Ok((r, size, hash_path(p)?))
            }
        }
    }

    /// Canonical form of one file version, cached by content hash (SPEC §8.2).
    pub(crate) fn canonical(
        &self,
        reg: &Registry,
        adapter: &str,
        s: &Src,
        limits: &Limits,
    ) -> std::result::Result<(Canonical, ObjectId), AdapterError> {
        let io = |e: Error| AdapterError::Io(e.to_string());
        let a = reg.get(adapter).ok_or(AdapterError::Unsupported)?;
        let (mut r, size, hash) = self.open_src(s).map_err(io)?;
        if size > limits.max_input_bytes {
            return Err(AdapterError::TooLarge(format!(
                "file is {size} bytes; the limit is {}",
                limits.max_input_bytes
            )));
        }
        let cache = self
            .store
            .root
            .join("cache")
            .join("canonical")
            .join(adapter)
            .join(a.version().to_string())
            .join(hash.to_hex());
        if let Some(v) = fs::read(&cache)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
        {
            return Ok((v, hash));
        }
        let v = guarded(|| a.extract(&mut r, limits))?;
        if let Ok(b) = serde_json::to_vec(&v) {
            let _ = atomic_write(&self.store.root.join("tmp"), &cache, &b); // the cache is optional
        }
        Ok((v, hash))
    }

    /// A data URI for a browser-readable picture of at most 4 MiB.
    fn data_uri(&self, s: &Src, path: &str) -> Option<String> {
        let mime = match path.rsplit('.').next()?.to_lowercase().as_str() {
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "bmp" => "image/bmp",
            "webp" => "image/webp",
            _ => return None,
        };
        let (r, size, _) = self.open_src(s).ok()?;
        if size > 4 << 20 {
            return None;
        }
        let mut b = vec![];
        r.take(size).read_to_end(&mut b).ok()?;
        Some(format!("data:{mime};base64,{}", b64(&b)))
    }

    /// The bytes of one side without hashing it: reader, size and, for a stored file, its content hash.
    fn open_raw(&self, s: &Src) -> Result<(Box<dyn Read + '_>, u64, Option<ObjectId>)> {
        match s {
            Src::Stored(l) => {
                let m: BlobManifest = self.read(TAG_BLOB, &l.id)?;
                let (size, hash) = (m.size, m.content_hash);
                let r = ChunkReader {
                    store: &self.store,
                    chunks: m.chunks.into_iter(),
                    cur: std::io::Cursor::new(vec![]),
                };
                Ok((Box::new(Counted(r)), size, Some(hash)))
            }
            Src::Work(p) => {
                let (r, size) = links::work_reader(p).map_err(|e| Error::io(p, e))?;
                Ok((Box::new(Counted(r)), size, None))
            }
        }
    }

    pub(crate) fn head_bytes(&self, s: &Src) -> Vec<u8> {
        let mut buf = vec![];
        if let Ok((r, _, _)) = self.open_raw(s) {
            let _ = r.take(8192).read_to_end(&mut buf);
        }
        buf
    }

    fn one_diff(
        &self,
        reg: &Registry,
        path: &str,
        left: &Src,
        right: &Src,
        attrs: &butler_policy::Attrs,
        o: &DiffOpts,
    ) -> FileDiff {
        let r = attrs.resolve(path);
        let mut warnings = vec![];
        let opts = DiffOptions {
            max_changes: o.max_changes,
            show_recalc: o.show_recalc,
            key: r.key.clone(),
        };
        let limits = Limits::default();
        let fin = |mut cs: ChangeSet,
                   status: &'static str,
                   ws: Vec<String>,
                   old: ObjectId,
                   new: ObjectId| {
            // bytes differ but the adapter sees no change: a re-save (SPEC §8.4 "touched")
            let status = if status == "modified"
                && cs.is_empty()
                && cs.notes.is_empty()
                && cs.adapter != "binary"
            {
                "touched"
            } else {
                status
            };
            cs.path = path.into();
            cs.old = Some(old.to_hex());
            cs.new = Some(new.to_hex());
            FileDiff {
                path: path.into(),
                status,
                changeset: cs,
                warnings: ws,
                via_proxy: vec![],
                preview: None,
            }
        };
        let adapter = reg.select(
            Path::new(path),
            &self.head_bytes(right),
            r.format.as_deref(),
        );
        let attempt =
            |id: &str| -> std::result::Result<(ChangeSet, ObjectId, ObjectId), AdapterError> {
                let (ca, ha) = self.canonical(reg, id, left, &limits)?;
                let (cb, hb) = self.canonical(reg, id, right, &limits)?;
                let a = reg.get(id).ok_or(AdapterError::Unsupported)?;
                Ok((guarded(|| a.diff(&ca, &cb, &opts))?, ha, hb))
            };
        if r.diff == Some(false) {
            let (cs, ha, hb) = attempt("binary").unwrap_or_else(|_| {
                (
                    ChangeSet::new("binary", 1, &opts),
                    ObjectId([0; 32]),
                    ObjectId([0; 32]),
                )
            });
            let mut cs = cs;
            cs.notes
                .push("Content diff is switched off for this path (-diff).".into());
            return fin(cs, "modified", warnings, ha, hb);
        }
        match attempt(adapter.id()) {
            Ok((cs, ha, hb)) => {
                let mut fd = fin(cs, "modified", warnings, ha, hb);
                if o.previews && adapter.id() == "image" {
                    fd.preview = Some(Preview {
                        old: self.data_uri(left, path),
                        new: self.data_uri(right, path),
                    });
                }
                fd
            }
            Err(e) => {
                warnings.push(format!(
                    "adapter '{}' failed on {path}: {e}; showing the binary view",
                    adapter.id()
                ));
                match attempt("binary") {
                    Ok((cs, ha, hb)) => fin(cs, "modified", warnings, ha, hb),
                    Err(e2) => {
                        warnings.push(format!("binary view failed on {path}: {e2}"));
                        fin(
                            ChangeSet::new("binary", 1, &opts),
                            "modified",
                            warnings,
                            ObjectId([0; 32]),
                            ObjectId([0; 32]),
                        )
                    }
                }
            }
        }
    }

    fn whole_file(
        &self,
        path: &str,
        status: &'static str,
        op: Op,
        size: Option<u64>,
        extra: &str,
        max: usize,
    ) -> FileDiff {
        let opts = DiffOptions {
            max_changes: max,
            ..Default::default()
        };
        let mut cs = ChangeSet::new("binary", 1, &opts);
        cs.path = path.into();
        let mut c = Change::new(
            op,
            "file",
            if extra.is_empty() {
                path.to_string()
            } else {
                extra.to_string()
            },
        );
        if let Some(n) = size {
            c = if op == Op::Remove {
                c.before(format!("{n} bytes"))
            } else {
                c.after(format!("{n} bytes"))
            };
        }
        cs.push(c);
        FileDiff {
            path: path.into(),
            status,
            changeset: cs,
            warnings: vec![],
            via_proxy: vec![],
            preview: None,
        }
    }

    /// A new file: its content as additions, through the adapter chosen for it (a paragraph, row, cell or slide per
    /// change), at most `limit` changes (0: its size only). Only the start of a text or table file is read, and a file
    /// above `BIG_FILE` of another type is not parsed. Files without a readable view (unknown binary, `-diff`, a
    /// failing adapter) show their size only. Nothing is written to the extraction cache.
    #[allow(clippy::too_many_arguments)]
    fn added_diff(
        &self,
        reg: &Registry,
        path: &str,
        src: &Src,
        attrs: &butler_policy::Attrs,
        o: &DiffOpts,
        limit: usize,
        previews: bool,
    ) -> FileDiff {
        // one open for the size, the type check and the content
        let (mut rd, size, hash) = match self.open_raw(src) {
            Ok((r, n, h)) => (Some(r), Some(n), h),
            Err(_) => (None, None, None),
        };
        let mut head = vec![];
        if let Some(r) = rd.as_mut() {
            let _ = r.take(8192).read_to_end(&mut head);
        }
        let plain = || self.whole_file(path, "added", Op::Add, size, "", o.max_changes);
        let note = |mut f: FileDiff, n: String| {
            f.changeset.notes.push(n);
            f
        };
        if limit == 0 {
            return note(plain(), "Content not shown: too many new files.".into());
        }
        let r = attrs.resolve(path);
        let adapter = reg.select(Path::new(path), &head, r.format.as_deref());
        let id = adapter.id();
        if r.diff == Some(false) || id == "binary" || size == Some(0) || rd.is_none() {
            return plain();
        }
        let text_like = matches!(id, "text" | "csv");
        if size.unwrap_or(0) > BIG_FILE && !text_like {
            let mut f = plain();
            f.changeset.adapter = id.into();
            return note(f, format!("Large {id} file: only its size is shown."));
        }
        let opts = DiffOptions {
            max_changes: limit,
            show_recalc: o.show_recalc,
            key: r.key.clone(),
        };
        let limits = Limits::default();
        let mut partial = false;
        let canon = (|| -> std::result::Result<Canonical, AdapterError> {
            let total = size.unwrap_or(0);
            let rest = rd.take().ok_or(AdapterError::Unsupported)?;
            let mut rd = std::io::Cursor::new(std::mem::take(&mut head)).chain(rest);
            if !text_like {
                return guarded(|| adapter.extract(&mut rd, &limits));
            }
            // the start of the file is enough for a preview: about 512 bytes for each change, 16 KiB to 1 MiB
            let cap = ((limit * 512) as u64).clamp(16 << 10, 1 << 20);
            let mut buf = vec![];
            rd.take(cap)
                .read_to_end(&mut buf)
                .map_err(|e| AdapterError::Io(e.to_string()))?;
            if (buf.len() as u64) < total {
                partial = true;
                if let Some(i) = buf.iter().rposition(|b| *b == b'\n') {
                    buf.truncate(i + 1);
                }
            }
            guarded(|| adapter.extract(&mut buf.as_slice(), &limits))
        })();
        let made = canon.and_then(|c| {
            let mut cs = ChangeSet::new(id, adapter.version(), &opts);
            if id == "image" {
                let s = |k: &str| c[k].to_string().trim_matches('"').to_string();
                cs.push(Change::new(Op::Add, "image", "image").after(format!(
                    "{}x{}, {}, {}",
                    s("width"),
                    s("height"),
                    s("color"),
                    s("format")
                )));
                return Ok(cs);
            }
            // Against nothing, document properties come out as "changed from null": only content is kept, and a
            // new sheet or slide also lists what is in it (the same parts, emptied, are compared).
            for l in [Some(Canonical::Null), emptied(id, &c)]
                .into_iter()
                .flatten()
            {
                for mut ch in guarded(|| adapter.diff(&l, &c, &opts))?.changes {
                    if ch.op == Op::Modify && ch.before.as_deref().unwrap_or("").is_empty() {
                        ch.op = Op::Add;
                        ch.before = None;
                    }
                    // an empty paragraph or cell is not worth a line
                    if ch.op == Op::Add && ch.after.as_deref().is_some_and(|a| a.trim().is_empty())
                    {
                        continue;
                    }
                    if ch.op == Op::Add {
                        cs.push(ch);
                    }
                }
            }
            Ok(cs)
        });
        match made {
            Ok(mut cs) if !cs.is_empty() => {
                // a text file is one change holding all its lines: keep the first `limit` of them
                for ch in cs.changes.iter_mut().filter(|c| c.kind == "lines") {
                    if let Some(a) = ch.after.as_mut().filter(|a| a.lines().count() > limit) {
                        *a = a.lines().take(limit).collect::<Vec<_>>().join("\n");
                        cs.truncated = true;
                    }
                }
                cs.truncated |= partial;
                cs.path = path.into();
                cs.new = hash.map(|h| h.to_hex());
                if cs.truncated {
                    cs.notes.push(if limit == PREVIEW_CHANGES {
                        format!("Only the first {limit} changes of this new file are shown; ask for this file alone to see more.")
                    } else {
                        format!("Only the first {limit} changes of this new file are shown.")
                    });
                }
                let preview = (previews && id == "image").then(|| Preview {
                    old: None,
                    new: self.data_uri(src, path),
                });
                FileDiff {
                    path: path.into(),
                    status: "added",
                    changeset: cs,
                    warnings: vec![],
                    via_proxy: vec![],
                    preview,
                }
            }
            Ok(_) => plain(),
            Err(e) => {
                let mut f = plain();
                f.warnings.push(format!(
                    "adapter '{id}' failed on {path}: {e}; showing the size only"
                ));
                f
            }
        }
    }

    /// The new files of a comparison, in path order. One file alone gets up to `max_changes` changes; with several,
    /// each gets a short preview and all together at most `max_changes`; the rest are listed by size only, and the
    /// first of them carries a warning that says how many.
    fn added_files(
        &self,
        reg: &Registry,
        mut added: Vec<(String, Src)>,
        attrs: &butler_policy::Attrs,
        o: &DiffOpts,
    ) -> Vec<FileDiff> {
        added.sort_by(|a, b| a.0.cmp(&b.0));
        let single = added.len() == 1;
        let per = if single {
            o.max_changes
        } else {
            PREVIEW_CHANGES.min(o.max_changes)
        };
        let mut budget = o.max_changes;
        let mut out: Vec<FileDiff> = vec![];
        let mut first_bare = None;
        for (k, src) in &added {
            let limit = per.min(budget);
            // pictures are embedded in the page only for one file alone or small ones
            let small = match src {
                Src::Work(p) => fs::symlink_metadata(p).map_or(true, |m| m.len() <= 256 << 10),
                Src::Stored(_) => true,
            };
            let f = self.added_diff(
                reg,
                k,
                src,
                attrs,
                o,
                limit,
                o.previews && (single || small),
            );
            budget = budget.saturating_sub(f.changeset.changes.len().max(1));
            if limit == 0 && first_bare.is_none() {
                first_bare = Some(out.len());
            }
            out.push(f);
        }
        if let Some(i) = first_bare {
            let n = out
                .iter()
                .filter(|f| {
                    f.changeset
                        .notes
                        .iter()
                        .any(|x| x.starts_with("Content not shown"))
                })
                .count();
            out[i].warnings.push(format!(
                "{n} new files are listed without their content (there are too many to read at once); name a file to see it."
            ));
        }
        out
    }

    /// Compare `a` (default HEAD) with `b` (default: the working tree). `paths` limits the files.
    pub fn diff(
        &self,
        reg: &Registry,
        a: Option<&str>,
        b: Option<&str>,
        paths: &[String],
        o: &DiffOpts,
    ) -> Result<Vec<FileDiff>> {
        self.diff_from(reg, Left::Rev(a), b, paths, o)
    }

    /// Like [`Repo::diff`], with an explicit left side. `Left::Nothing` needs `b`: each file of that version is
    /// shown as added, with its content read through the adapters (a paragraph, row, cell or slide per change).
    pub fn diff_from(
        &self,
        reg: &Registry,
        from: Left,
        b: Option<&str>,
        paths: &[String],
        o: &DiffOpts,
    ) -> Result<Vec<FileDiff>> {
        let (a, nothing) = match from {
            Left::Rev(a) => (a, false),
            Left::Nothing if b.is_none() => {
                return Err(Error::User(
                    "name the version to compare with nothing".into(),
                ))
            }
            Left::Nothing => (None, true),
        };
        let sel: Vec<String> = paths
            .iter()
            .map(|p| norm_user_path(p))
            .collect::<Result<_>>()?;
        let selected = |k: &str| {
            sel.is_empty()
                || sel
                    .iter()
                    .any(|s| s.is_empty() || k == s || k.starts_with(&format!("{s}/")))
        };
        // no versions yet: the working folder is compared with nothing
        let left = if nothing || (a.is_none() && self.head_commit()?.is_none()) {
            BTreeMap::new()
        } else {
            // two versions: the old copy of a reserved path is shown; against the folder it is not compared
            let v = self.resolve(a.unwrap_or("HEAD"))?;
            if b.is_some() {
                self.files_of_all(&v)?
            } else {
                self.files_of(&v)?
            }
        };
        let (attrs, _) = butler_policy::Attrs::load(&self.root)?;
        let proxy_of = |src: &str| -> Vec<globset::GlobMatcher> {
            let name = src.rsplit('/').next().unwrap_or(src);
            let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
            attrs
                .resolve(src)
                .proxy
                .iter()
                .filter_map(|p| {
                    globset::GlobBuilder::new(&p.replace("{stem}", stem))
                        .literal_separator(true)
                        .build()
                        .ok()
                })
                .map(|g| g.compile_matcher())
                .collect()
        };
        // Proxy files of the selected sources are compared too, even outside the path filter.
        let proxy_ms: Vec<globset::GlobMatcher> = if sel.is_empty() {
            vec![]
        } else {
            left.keys()
                .filter(|k| selected(k))
                .flat_map(|k| proxy_of(k))
                .collect()
        };
        let under = |k: &str| selected(k) || proxy_ms.iter().any(|m| m.is_match(k));
        let size_of = |l: &Leaf| {
            self.read::<BlobManifest>(TAG_BLOB, &l.id)
                .map(|m| m.size)
                .ok()
        };
        let mut out = vec![];
        // new files: their content is read afterwards, within a total limit
        let mut added: Vec<(String, Src)> = vec![];
        // (path, left, right) for files that exist on both sides and differ
        let mut pairs: Vec<(String, Src, Src)> = vec![];
        match b {
            Some(rb) => {
                let right = self.files_of_all(&self.resolve(rb)?)?;
                for (k, r) in &right {
                    match left.get(k) {
                        None if under(k) => added.push((k.clone(), Src::Stored(*r))),
                        Some(l) if l.id != r.id && under(k) => {
                            pairs.push((k.clone(), Src::Stored(*l), Src::Stored(*r)))
                        }
                        _ => {}
                    }
                }
                for (k, l) in &left {
                    if !right.contains_key(k) && under(k) {
                        out.push(self.whole_file(
                            k,
                            "deleted",
                            Op::Remove,
                            size_of(l),
                            "",
                            o.max_changes,
                        ));
                    }
                }
            }
            None if a.is_none() => {
                let st = self.status(false)?;
                for k in st.added.iter().filter(|k| under(k)) {
                    added.push((k.clone(), Src::Work(self.root.join(k))));
                }
                for k in st.deleted.iter().filter(|k| under(k)) {
                    out.push(self.whole_file(
                        k,
                        "deleted",
                        Op::Remove,
                        left.get(k).and_then(size_of),
                        "",
                        o.max_changes,
                    ));
                }
                for r in st
                    .renamed
                    .iter()
                    .filter(|r| selected(&r.to) || selected(&r.from))
                {
                    out.push(self.whole_file(
                        &r.to,
                        "renamed",
                        Op::Move,
                        None,
                        &format!("{}->{}", r.from, r.to),
                        o.max_changes,
                    ));
                }
                for k in st.modified.iter().filter(|k| under(k)) {
                    if let Some(l) = left.get(k) {
                        pairs.push((k.clone(), Src::Stored(*l), Src::Work(self.root.join(k))));
                    }
                }
            }
            None => {
                let ignore = butler_policy::Ignore::load(&self.root)?;
                let walked = walk::walk(&self.root, &ignore, &left)?;
                let mut seen = HashSet::new();
                for f in walked.files.iter().filter(|f| under(&f.rel)) {
                    seen.insert(f.rel.clone());
                    match left.get(&f.rel) {
                        None => added.push((f.rel.clone(), Src::Work(f.abs.clone()))),
                        Some(l) if self.manifest_hash(l)? != hash_path(&f.abs)? => {
                            pairs.push((f.rel.clone(), Src::Stored(*l), Src::Work(f.abs.clone())))
                        }
                        _ => {}
                    }
                }
                for (k, l) in left.iter().filter(|(k, _)| under(k) && !seen.contains(*k)) {
                    out.push(self.whole_file(
                        k,
                        "deleted",
                        Op::Remove,
                        size_of(l),
                        "",
                        o.max_changes,
                    ));
                }
            }
        }
        out.extend(self.added_files(reg, added, &attrs, o));
        let mut cache: HashMap<&str, FileDiff> = pairs
            .iter()
            .filter(|p| under(&p.0))
            .map(|(k, l, r)| (k.as_str(), self.one_diff(reg, k, l, r, &attrs, o)))
            .collect();
        let mut files: Vec<FileDiff> = vec![];
        for (k, _, _) in pairs.iter().filter(|p| selected(&p.0)) {
            let Some(mut f) = cache.remove(k.as_str()) else {
                continue;
            };
            let ms = proxy_of(k);
            for (pk, _, _) in pairs.iter().filter(|p| p.0 != *k) {
                if ms.iter().any(|m| m.is_match(pk)) {
                    if let Some(c) = cache
                        .get(pk.as_str())
                        .or_else(|| files.iter().find(|x| x.path == *pk))
                    {
                        f.via_proxy.push(c.changeset.clone());
                    }
                }
            }
            for x in out
                .iter()
                .filter(|x| ms.iter().any(|m| m.is_match(&x.path)))
            {
                f.via_proxy.push(x.changeset.clone());
            }
            files.push(f);
        }
        out.retain(|f| f.status == "renamed" || selected(&f.path));
        out.extend(files);
        out.sort_by(|x, y| x.path.cmp(&y.path));
        Ok(out)
    }
}
