//! `search` and `blame`: find text in every version, and say which version last changed each unit (SPEC-004 FR-1, FR-2).
use super::diff::{DiffOpts, Src};
use super::*;
use butler_adapters::units::{match_units, units, Unit};
use butler_adapters::Limits;
use std::collections::hash_map::Entry;
use std::path::Path;
use std::rc::Rc;

#[derive(Debug, Serialize)]
pub struct SearchHit {
    pub commit: String,
    pub time: i64,
    pub tz_offset_min: i16,
    pub author: String,
    pub path: String,
    pub adapter: String,
    /// added | removed
    pub op: &'static str,
    pub kind: String,
    pub locator: String,
    pub text: String,
}

pub struct SearchOpts<'a> {
    pub text: &'a str,
    pub regex: bool,
    /// Glob on the file path, e.g. `*.docx`.
    pub path: Option<&'a str>,
    pub all_branches: bool,
}

#[derive(Debug, Serialize)]
pub struct BlameLine {
    pub kind: String,
    pub locator: String,
    /// Empty for a whole-file line.
    pub text: String,
    pub commit: String,
    pub time: i64,
    pub tz_offset_min: i16,
    pub author: String,
}

#[derive(Debug, Serialize)]
pub struct Blame {
    pub path: String,
    pub commit: String,
    pub adapter: String,
    pub lines: Vec<BlameLine>,
}

enum Matcher {
    Text(String),
    Re(regex::Regex),
}
impl Matcher {
    fn count(&self, s: &str) -> usize {
        match self {
            Matcher::Text(t) => s.matches(t.as_str()).count(),
            Matcher::Re(r) => r.find_iter(s).count(),
        }
    }
}

/// Unit lists per (path, blob id, for blame), with the adapter id.
type UnitCache = HashMap<(String, ObjectId, bool), (String, Rc<Vec<Unit>>)>;

/// Per-run caches: unit lists by blob, and warnings (one per file for adapter failures).
#[derive(Default)]
struct Views {
    units: UnitCache,
    failed: HashSet<String>,
    warnings: Vec<String>,
}

impl Repo {
    /// Adapter id and units of one stored file version. A file without a unit view is one whole-file unit.
    /// PDF pages are units for search only; blame treats a PDF as one file.
    fn view(
        &self,
        reg: &Registry,
        attrs: &butler_policy::Attrs,
        v: &mut Views,
        path: &str,
        leaf: &Leaf,
        for_blame: bool,
    ) -> Result<(String, Rc<Vec<Unit>>)> {
        let key = (path.to_string(), leaf.id, for_blame);
        if let Some((a, u)) = v.units.get(&key) {
            return Ok((a.clone(), Rc::clone(u)));
        }
        let src = Src::Stored(*leaf);
        let head = self.head_bytes(&src);
        let id = reg
            .select(
                Path::new(path),
                &head,
                attrs.resolve(path).format.as_deref(),
            )
            .id();
        let hash = self.manifest_hash(leaf)?.to_hex();
        let whole = vec![Unit {
            kind: "file",
            locator: "file".into(),
            key: hash.clone(),
            text: hash,
        }];
        let us = match self.canonical(reg, id, &src, &Limits::default()) {
            Ok((c, _)) => {
                if for_blame && id == "pdf" {
                    whole
                } else {
                    units(id, &c).unwrap_or(whole)
                }
            }
            Err(e) => {
                if v.failed.insert(path.to_string()) {
                    v.warnings.push(format!(
                        "adapter '{id}' failed on {path}: {e}; treated as a whole file"
                    ));
                }
                whole
            }
        };
        let out = (id.to_string(), Rc::new(us));
        v.units.insert(key, (out.0.clone(), Rc::clone(&out.1)));
        Ok(out)
    }

    /// Every version where the text was added or removed, newest first (FR-1).
    pub fn search(&self, reg: &Registry, o: &SearchOpts) -> Result<(Vec<SearchHit>, Vec<String>)> {
        if o.text.is_empty() {
            return Err(Error::User("search text is empty".into()));
        }
        let m = if o.regex {
            // The size limit keeps a hostile pattern from using unbounded memory.
            Matcher::Re(
                regex::RegexBuilder::new(o.text)
                    .size_limit(2 << 20)
                    .build()
                    .map_err(|e| {
                        Error::User(format!(
                            "bad regular expression, or too large (limit 2 MiB): {e}"
                        ))
                    })?,
            )
        } else {
            Matcher::Text(o.text.to_string())
        };
        let glob = match o.path {
            Some(g) => Some(
                globset::Glob::new(g)
                    .map_err(|e| Error::User(format!("bad --path pattern '{g}': {e}")))?
                    .compile_matcher(),
            ),
            None => None,
        };
        let selected = |p: &str| glob.as_ref().is_none_or(|g| g.is_match(p));
        let starts: Vec<ObjectId> = if o.all_branches {
            let mut v = vec![];
            for r in self.store.list_refs("refs/branches")? {
                v.extend(self.store.read_ref(&r)?);
            }
            v
        } else {
            self.head_commit()?.into_iter().collect()
        };
        let (mut seen, mut stack, mut commits) = (HashSet::new(), starts, vec![]);
        while let Some(id) = stack.pop() {
            if seen.insert(id) {
                let c = self.commit_obj(&id)?;
                stack.extend(c.parents.iter().copied());
                commits.push((id, c));
            }
        }
        // Children before parents, newest first. Times can tie within one second, so a commit is
        // emitted only after all its children (a heap on time alone could put a parent first).
        let idx: HashMap<ObjectId, usize> = commits
            .iter()
            .enumerate()
            .map(|(i, (id, _))| (*id, i))
            .collect();
        let mut pending = vec![0usize; commits.len()];
        for (_, c) in &commits {
            for p in &c.parents {
                pending[idx[p]] += 1;
            }
        }
        let mut heap: BinaryHeap<(i64, ObjectId)> = (0..commits.len())
            .filter(|&i| pending[i] == 0)
            .map(|i| (commits[i].1.time, commits[i].0))
            .collect();
        let mut order = vec![];
        while let Some((_, id)) = heap.pop() {
            let i = idx[&id];
            order.push(i);
            for p in &commits[i].1.parents {
                let j = idx[p];
                pending[j] -= 1;
                if pending[j] == 0 {
                    heap.push((commits[j].1.time, *p));
                }
            }
        }

        let (attrs, _) = butler_policy::Attrs::load(&self.root)?;
        let opts = DiffOpts {
            max_changes: 100_000,
            show_recalc: false,
            previews: false,
        };
        let mut views = Views::default();
        let mut hits = vec![];
        for (id, c) in order.iter().map(|&i| &commits[i]) {
            // A merge only joins versions that are already in the walk, so it adds no change of its own.
            if c.parents.len() > 1 {
                continue;
            }
            let short = &id.to_hex()[..12];
            let mk = |path: &str,
                      adapter: &str,
                      op: &'static str,
                      kind: &str,
                      locator: &str,
                      text: &str| SearchHit {
                commit: id.to_hex(),
                time: c.time,
                tz_offset_min: c.tz_offset_min,
                author: c.author.name.clone(),
                path: path.into(),
                adapter: adapter.into(),
                op,
                kind: kind.into(),
                locator: locator.into(),
                text: text.into(),
            };
            let new = self.files_of_all(id)?;
            let old = match c.parents.first() {
                Some(p) => self.files_of_all(p)?,
                None => BTreeMap::new(),
            };
            let mut here = vec![];
            // Files on both sides: units that are new or gone by key tell what the version added or
            // removed. Formats without units use the adapter diff for that one file.
            for path in new.keys().filter(|p| old.contains_key(*p) && selected(p)) {
                let (o, n) = (old[path], new[path]);
                if o.id == n.id {
                    continue;
                }
                let (ad, ou) = self.view(reg, &attrs, &mut views, path, &o, false)?;
                let (_, nu) = self.view(reg, &attrs, &mut views, path, &n, false)?;
                if ou.iter().chain(nu.iter()).all(|u| u.kind == "file") {
                    let Some(p) = c.parents.first() else { continue };
                    let fds = self.diff(
                        reg,
                        Some(&p.to_hex()),
                        Some(&id.to_hex()),
                        std::slice::from_ref(path),
                        &opts,
                    )?;
                    for fd in fds.iter().filter(|f| f.status == "modified") {
                        if fd.changeset.truncated {
                            views.warnings.push(format!(
                                "{path} at {short} has more than 100000 changes; some may be missing"
                            ));
                        }
                        let fad = &fd.changeset.adapter;
                        for ch in &fd.changeset.changes {
                            let b = ch.before.as_deref().map_or(0, |s| m.count(s));
                            let a = ch.after.as_deref().map_or(0, |s| m.count(s));
                            if a > b {
                                let t = ch.after.as_deref().unwrap_or("");
                                here.push(mk(path, fad, "added", &ch.kind, &ch.locator, t));
                            } else if b > a {
                                let t = ch.before.as_deref().unwrap_or("");
                                here.push(mk(path, fad, "removed", &ch.kind, &ch.locator, t));
                            }
                        }
                    }
                    continue;
                }
                let ok: Vec<String> = ou.iter().map(|u| u.key.clone()).collect();
                let nk: Vec<String> = nu.iter().map(|u| u.key.clone()).collect();
                let pairs = match_units(&ok, &nk);
                let kept_old: HashSet<usize> = pairs.iter().map(|p| p.0).collect();
                let kept_new: HashSet<usize> = pairs.iter().map(|p| p.1).collect();
                for u in nu
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| !kept_new.contains(j))
                    .map(|(_, u)| u)
                {
                    if m.count(&u.text) > 0 {
                        here.push(mk(path, &ad, "added", u.kind, &u.locator, &u.text));
                    }
                }
                for u in ou
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| !kept_old.contains(i))
                    .map(|(_, u)| u)
                {
                    if m.count(&u.text) > 0 {
                        here.push(mk(path, &ad, "removed", u.kind, &u.locator, &u.text));
                    }
                }
            }
            // Files that appeared or vanished: every unit counts.
            for (path, leaf) in new.iter().filter(|(p, _)| !old.contains_key(*p)) {
                if !selected(path) {
                    continue;
                }
                let (ad, us) = self.view(reg, &attrs, &mut views, path, leaf, false)?;
                for u in us
                    .iter()
                    .filter(|u| u.kind != "file" && m.count(&u.text) > 0)
                {
                    here.push(mk(path, &ad, "added", u.kind, &u.locator, &u.text));
                }
            }
            for (path, leaf) in old.iter().filter(|(p, _)| !new.contains_key(*p)) {
                if !selected(path) {
                    continue;
                }
                let (ad, us) = self.view(reg, &attrs, &mut views, path, leaf, false)?;
                for u in us
                    .iter()
                    .filter(|u| u.kind != "file" && m.count(&u.text) > 0)
                {
                    here.push(mk(path, &ad, "removed", u.kind, &u.locator, &u.text));
                }
            }
            hits.extend(here);
        }
        Ok((hits, views.warnings))
    }

    /// The version that last changed each unit of a file at `rev` (FR-2). Units are matched across
    /// versions by key, so a moved paragraph or row keeps its original author. At a merge, a unit that
    /// a parent already has is followed into the first such parent, so merged-in work keeps its author.
    pub fn blame(
        &self,
        reg: &Registry,
        path: &str,
        rev: Option<&str>,
    ) -> Result<(Blame, Vec<String>)> {
        let path = norm_user_path(path)?;
        let start = self.resolve(rev.unwrap_or("HEAD"))?;
        let (attrs, _) = butler_policy::Attrs::load(&self.root)?;
        let mut views = Views::default();
        let leaf0 = *self.files_of_all(&start)?.get(&path).ok_or_else(|| {
            Error::User(format!(
                "'{path}' is not in that version; check the path and the revision"
            ))
        })?;
        let (adapter, now) = self.view(reg, &attrs, &mut views, &path, &leaf0, true)?;
        // Per commit: the leaf of the path (None when absent); per (child, parent): unit map child -> parent.
        let mut leaf_at: HashMap<ObjectId, Option<Leaf>> = HashMap::new();
        leaf_at.insert(start, Some(leaf0));
        let mut parents_of: HashMap<ObjectId, Vec<ObjectId>> = HashMap::new();
        let mut maps: HashMap<(ObjectId, ObjectId), HashMap<usize, usize>> = HashMap::new();
        let mut lines = vec![];
        for (i, u) in now.iter().enumerate() {
            let (mut c, mut j) = (start, i);
            let introduced_at = loop {
                if let Entry::Vacant(e) = parents_of.entry(c) {
                    e.insert(self.commit_obj(&c)?.parents);
                }
                let parents = parents_of[&c].clone();
                let Some(cl) = leaf_at.get(&c).copied().flatten() else {
                    break c;
                };
                let mut step = None;
                for p in &parents {
                    if !leaf_at.contains_key(p) {
                        let l = self.files_of_all(p)?.get(&path).copied();
                        leaf_at.insert(*p, l);
                    }
                    let Some(pl) = leaf_at[p] else { continue };
                    if pl.id == cl.id {
                        step = Some((*p, j));
                        break;
                    }
                    if let Entry::Vacant(e) = maps.entry((c, *p)) {
                        let (_, cu) = self.view(reg, &attrs, &mut views, &path, &cl, true)?;
                        let (_, pu) = self.view(reg, &attrs, &mut views, &path, &pl, true)?;
                        let ck: Vec<String> = cu.iter().map(|u| u.key.clone()).collect();
                        let pk: Vec<String> = pu.iter().map(|u| u.key.clone()).collect();
                        let m: HashMap<usize, usize> = match_units(&pk, &ck)
                            .into_iter()
                            .map(|(old, new)| (new, old))
                            .collect();
                        e.insert(m);
                    }
                    if let Some(&k) = maps[&(c, *p)].get(&j) {
                        step = Some((*p, k));
                        break;
                    }
                }
                match step {
                    Some((p, k)) => {
                        c = p;
                        j = k;
                    }
                    // No parent has this unit: this version introduced it.
                    None => break c,
                }
            };
            let cobj = self.commit_obj(&introduced_at)?;
            lines.push(BlameLine {
                kind: u.kind.into(),
                locator: u.locator.clone(),
                text: if u.kind == "file" {
                    String::new()
                } else {
                    u.text.clone()
                },
                commit: introduced_at.to_hex(),
                time: cobj.time,
                tz_offset_min: cobj.tz_offset_min,
                author: cobj.author.name,
            });
        }
        Ok((
            Blame {
                path,
                commit: start.to_hex(),
                adapter,
                lines,
            },
            views.warnings,
        ))
    }
}
