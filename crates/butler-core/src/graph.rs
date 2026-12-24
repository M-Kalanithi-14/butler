//! Branch-graph layout shared by `butler graph` and Alfred (SPEC-004 FR-15, FR-16).
//!
//! Same ordering as `log --graph` (newest first, children always before parents, ties on the
//! second broken by object id), so the layout is deterministic. Pure data: drawing is the caller's job.
use super::*;
use std::collections::BTreeSet;

/// Lane colours repeat after this many; drawers pick their own palette of this size.
pub const GRAPH_COLOURS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum EdgeKind {
    /// Same lane, parent below.
    Straight,
    /// A branch's lane curves into its parent's lane in the row just below the branch's last version.
    /// Only the curve is drawn: the parent's lane already has a line down to the parent.
    Open,
    /// A merge version's lane curves out to its second parent's lane in the row just below, then runs down to it.
    Close,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GraphNode {
    pub id: String,
    pub short: String,
    pub message: String,
    pub author: String,
    pub time: i64,
    pub tz_offset_min: i16,
    pub kind: String,
    pub lane: usize,
    pub colour: usize,
    pub branches: Vec<String>,
    pub tags: Vec<String>,
    pub milestones: Vec<String>,
    /// The version the working folder is based on.
    pub head: bool,
    /// More than 1: this many consecutive autosaves drawn as one small dot.
    pub autosave_group: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GraphEdge {
    pub from_row: usize,
    pub from_lane: usize,
    /// Equals the row count when the parent was left out by the limit; the line then runs off the bottom.
    pub to_row: usize,
    pub to_lane: usize,
    pub kind: EdgeKind,
    pub colour: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GraphLane {
    /// Column.
    pub lane: usize,
    pub colour: usize,
    /// Branch whose head sits on this lane, when there is one.
    pub branch: Option<String>,
    pub first_row: usize,
    pub last_row: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GraphLayout {
    pub rows: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    pub lanes: Vec<GraphLane>,
    pub lane_count: usize,
    /// Versions left out by the limit: exact for a full walk, otherwise at least this many.
    pub omitted: usize,
    /// There is older history than the rows show.
    pub more: bool,
}

/// Names on a commit: (branches, tags, milestones).
type Marks = (Vec<String>, Vec<String>, Vec<String>);

struct Ctx {
    starts: Vec<ObjectId>,
    marks: HashMap<ObjectId, Marks>,
    head: Option<ObjectId>,
    cur: String,
    limit: Option<usize>,
}

impl Repo {
    /// Lay out the history for drawing: `all` starts from every branch, else from the current one.
    pub fn graph_layout(&self, all: bool, limit: Option<usize>) -> Result<GraphLayout> {
        let mut starts = vec![];
        if all {
            for r in self.store.list_refs("refs/branches")? {
                starts.extend(self.store.read_ref(&r)?);
            }
        } else {
            starts.extend(self.head_commit()?);
        }
        let mut marks: HashMap<ObjectId, Marks> = HashMap::new();
        for (dir, slot) in [("branches", 0), ("tags", 1), ("milestones", 2)] {
            for r in self.store.list_refs(&format!("refs/{dir}"))? {
                let Some(id) = self.store.read_ref(&r)? else {
                    continue;
                };
                let name = r.trim_start_matches(&format!("refs/{dir}/")).to_string();
                if let Ok(c) = self.peel(id) {
                    let m = marks.entry(c).or_default();
                    [&mut m.0, &mut m.1, &mut m.2][slot].push(name);
                }
            }
        }
        let head = self.head_commit()?;
        let cur = self.current_branch().unwrap_or_default();
        let ctx = Ctx {
            starts,
            marks,
            head,
            cur,
            limit,
        };
        // A limited layout reads only as much history as it needs; clock skew sends it to the full walk.
        if limit.is_some() {
            if let Some(g) = self.layout_pass(&ctx, false)? {
                return Ok(g);
            }
        }
        match self.layout_pass(&ctx, true)? {
            Some(g) => Ok(g),
            None => Err(Error::Internal("graph layout needs the full walk".into())),
        }
    }

    /// One layout run. `exact` reads every commit first; otherwise commits are read as the walk reaches
    /// them and `None` comes back when a parent is newer than its child (the cheap order is then unsafe).
    fn layout_pass(&self, ctx: &Ctx, exact: bool) -> Result<Option<GraphLayout>> {
        let Ctx {
            starts,
            marks,
            head,
            cur,
            limit,
        } = ctx;
        let (head, limit) = (*head, *limit);
        let mut commits: HashMap<ObjectId, Commit> = HashMap::new();
        let mut waiting: HashMap<ObjectId, usize> = HashMap::new();
        // Commits whose children are not all placed yet, or (lazy) that nothing has placed yet.
        let mut frontier: BTreeSet<(i64, ObjectId)> = BTreeSet::new();
        if exact {
            let mut stack = starts.clone();
            while let Some(id) = stack.pop() {
                if let std::collections::hash_map::Entry::Vacant(e) = commits.entry(id) {
                    let c = self.commit_obj(&id)?;
                    stack.extend(c.parents.iter().copied());
                    e.insert(c);
                }
            }
            for c in commits.values() {
                for p in &c.parents {
                    *waiting.entry(*p).or_default() += 1;
                }
            }
            for s in starts {
                if !waiting.contains_key(s) {
                    frontier.insert((commits[s].time, *s));
                }
            }
        } else {
            for s in starts {
                let t = self.load(&mut commits, s)?.time;
                frontier.insert((t, *s));
            }
        }

        // `lanes[i]` is the commit lane i waits for; `strand_of[i]` the strand that owns the lane.
        let (mut lanes, mut strand_of): (Vec<Option<ObjectId>>, Vec<usize>) = (vec![], vec![]);
        let mut strands: Vec<GraphLane> = vec![];
        let mut rows: Vec<GraphNode> = vec![];
        // (from_row, from_lane, parent, kind, colour, parent's lane)
        let mut pending: Vec<(usize, usize, ObjectId, EdgeKind, usize, usize)> = vec![];
        let mut seen_versions = 0;
        let mut at: HashMap<ObjectId, (usize, usize)> = HashMap::new();
        let new_strand = |strands: &mut Vec<GraphLane>, lane: usize, row: usize| {
            strands.push(GraphLane {
                lane,
                colour: strands.len() % GRAPH_COLOURS,
                branch: None,
                first_row: row,
                last_row: row,
            });
            strands.len() - 1
        };
        loop {
            // Newest first; a commit waits while another one still to be placed leads to it.
            let mut next = None;
            for &(t, id) in frontier.iter().rev() {
                if exact {
                    next = Some((t, id));
                    break;
                }
                match self.leads_here(&mut commits, &frontier, (t, id))? {
                    None => return Ok(None),
                    Some(false) => {
                        next = Some((t, id));
                        break;
                    }
                    Some(true) => {}
                }
            }
            let Some((t, id)) = next else { break };
            frontier.remove(&(t, id));
            let row = rows.len();
            let top = commits[&id].clone();
            let marked = |i: &ObjectId| marks.contains_key(i);
            // Fold a plain chain of autosaves into one row.
            let (mut tail, mut group) = (top.clone(), 1);
            while tail.kind == CommitKind::Autosave && tail.parents.len() == 1 {
                let p = tail.parents[0];
                let pc = self.load(&mut commits, &p)?.clone();
                let alone = if exact {
                    waiting[&p] == 1
                } else {
                    match self.leads_here(&mut commits, &frontier, (pc.time, p))? {
                        None => return Ok(None),
                        Some(l) => !l && !frontier.contains(&(pc.time, p)),
                    }
                };
                if pc.kind != CommitKind::Autosave || marked(&p) || !alone {
                    break;
                }
                tail = pc;
                group += 1;
            }
            seen_versions += group;
            let col = match lanes.iter().position(|l| *l == Some(id)) {
                Some(i) => i,
                None => {
                    let i = lanes.iter().position(Option::is_none).unwrap_or_else(|| {
                        lanes.push(None);
                        strand_of.push(0);
                        lanes.len() - 1
                    });
                    lanes[i] = Some(id);
                    strand_of[i] = new_strand(&mut strands, i, row);
                    i
                }
            };
            let s = strand_of[col];
            strands[s].last_row = row;
            for (j, l) in lanes.iter_mut().enumerate() {
                if j != col && *l == Some(id) {
                    *l = None;
                    strands[strand_of[j]].last_row = row;
                }
            }
            lanes[col] = None;
            for (n, p) in tail.parents.iter().enumerate() {
                let target = match lanes.iter().position(|l| *l == Some(*p)) {
                    Some(i) => i,
                    None => {
                        let i = match (n, lanes[col]) {
                            (0, None) => col,
                            _ => lanes.iter().position(Option::is_none).unwrap_or_else(|| {
                                lanes.push(None);
                                strand_of.push(0);
                                lanes.len() - 1
                            }),
                        };
                        lanes[i] = Some(*p);
                        strand_of[i] = if i == col {
                            s
                        } else {
                            new_strand(&mut strands, i, row)
                        };
                        i
                    }
                };
                let kind = if n > 0 {
                    EdgeKind::Close
                } else if target == col {
                    EdgeKind::Straight
                } else {
                    EdgeKind::Open
                };
                let colour = strands[if n == 0 { s } else { strand_of[target] }].colour;
                pending.push((row, col, *p, kind, colour, target));
            }
            while lanes.last().is_some_and(Option::is_none) {
                lanes.pop();
                strand_of.pop();
            }
            for p in &tail.parents {
                if exact {
                    if let Some(w) = waiting.get_mut(p) {
                        *w -= 1;
                        if *w == 0 {
                            frontier.insert((commits[p].time, *p));
                        }
                    }
                } else {
                    let pt = self.load(&mut commits, p)?.time;
                    if pt > tail.time {
                        return Ok(None);
                    }
                    frontier.insert((pt, *p));
                }
            }
            let (mut branches, tags, milestones) = marks.get(&id).cloned().unwrap_or_default();
            branches.sort();
            if strands[s].branch.is_none() {
                strands[s].branch = branches
                    .iter()
                    .find(|b| *b == cur)
                    .or(branches.first())
                    .cloned();
            }
            let hex = id.to_hex();
            at.insert(id, (row, col));
            rows.push(GraphNode {
                short: hex[..12].to_string(),
                id: hex,
                message: top.message.lines().next().unwrap_or("").to_string(),
                author: top.author.name.clone(),
                time: top.time,
                tz_offset_min: top.tz_offset_min,
                kind: format!("{:?}", top.kind),
                lane: col,
                colour: strands[s].colour,
                branches,
                tags,
                milestones,
                head: head == Some(id),
                autosave_group: group,
            });
            if limit.is_some_and(|n| rows.len() >= n) {
                break;
            }
        }
        let n = rows.len();
        let edges: Vec<GraphEdge> = pending
            .into_iter()
            .map(
                |(from_row, from_lane, p, kind, colour, target)| match at.get(&p) {
                    Some(&(to_row, to_lane)) => GraphEdge {
                        from_row,
                        from_lane,
                        to_row,
                        to_lane,
                        kind,
                        colour,
                    },
                    None => GraphEdge {
                        from_row,
                        from_lane,
                        to_row: n,
                        to_lane: target,
                        kind,
                        colour,
                    },
                },
            )
            .collect();

        let lane_count = rows
            .iter()
            .map(|r| r.lane)
            .chain(
                edges
                    .iter()
                    .flat_map(|e: &GraphEdge| [e.from_lane, e.to_lane]),
            )
            .map(|l| l + 1)
            .max()
            .unwrap_or(0);
        // The full walk counts what is left; the cheap one only knows the commits waiting at the cut.
        let omitted = if exact {
            commits.len() - seen_versions
        } else {
            frontier.len()
        };
        Ok(Some(GraphLayout {
            rows,
            edges,
            lanes: strands,
            lane_count,
            omitted,
            more: omitted > 0,
        }))
    }

    /// Read a commit once.
    fn load<'a>(&self, m: &'a mut HashMap<ObjectId, Commit>, id: &ObjectId) -> Result<&'a Commit> {
        if !m.contains_key(id) {
            m.insert(*id, self.commit_obj(id)?);
        }
        Ok(&m[id])
    }

    /// `Some(true)` when another commit in `frontier` has `x` as an ancestor, so `x` must wait; `None` on clock skew. Looks only at
    /// commits at least as new as `x`: with parents never newer than their children nothing older can lead
    /// to it (equal times are searched, which is what makes same-second commits come out right).
    fn leads_here(
        &self,
        commits: &mut HashMap<ObjectId, Commit>,
        frontier: &BTreeSet<(i64, ObjectId)>,
        x: (i64, ObjectId),
    ) -> Result<Option<bool>> {
        let mut seen = HashSet::new();
        let mut stack: Vec<ObjectId> = frontier
            .iter()
            .filter(|f| **f != x && f.0 >= x.0)
            .map(|f| f.1)
            .collect();
        while let Some(id) = stack.pop() {
            if !seen.insert(id) {
                continue;
            }
            let (t, parents) = {
                let c = self.load(commits, &id)?;
                (c.time, c.parents.clone())
            };
            for p in parents {
                if p == x.1 {
                    return Ok(Some(true));
                }
                let pt = self.load(commits, &p)?.time;
                if pt > t {
                    return Ok(None);
                }
                if pt >= x.0 {
                    stack.push(p);
                }
            }
        }
        Ok(Some(false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> (tempfile::TempDir, Repo) {
        let t = tempfile::tempdir().unwrap();
        let (r, _) = Repo::init(t.path()).unwrap();
        r.config_set("user.name", "T", false).unwrap();
        (t, r)
    }

    fn save(t: &tempfile::TempDir, r: &Repo, file: &str, msg: &str) {
        std::fs::write(t.path().join(file), msg).unwrap();
        r.commit(msg, false, &[]).unwrap();
    }

    /// base, a branch `feat` with one version, one more on main, the merge, then one after it.
    fn history() -> (tempfile::TempDir, Repo) {
        let (t, r) = repo();
        save(&t, &r, "a.txt", "base");
        r.tag("v0", None, None).unwrap();
        r.switch("feat", true, false).unwrap();
        save(&t, &r, "b.txt", "feature work");
        r.switch("main", false, false).unwrap();
        save(&t, &r, "c.txt", "main work");
        r.merge("feat", Some("merge feat")).unwrap();
        r.milestone("m1", None, None).unwrap();
        save(&t, &r, "d.txt", "after merge");
        (t, r)
    }

    #[test]
    fn branch_opens_and_merge_closes() {
        let (_t, r) = history();
        let g = r.graph_layout(true, None).unwrap();
        let msgs: Vec<_> = g.rows.iter().map(|x| x.message.as_str()).collect();
        assert_eq!(msgs[0], "after merge");
        assert_eq!(msgs[1], "merge feat");
        assert_eq!(*msgs.last().unwrap(), "base");
        assert_eq!(g.rows.len(), 5);
        assert_eq!(g.lane_count, 2);
        assert_eq!(g.omitted, 0);
        // children before parents, whatever the timestamps
        for e in &g.edges {
            assert!(e.to_row > e.from_row, "{e:?}");
        }
        let close: Vec<_> = g
            .edges
            .iter()
            .filter(|e| e.kind == EdgeKind::Close)
            .collect();
        let open: Vec<_> = g
            .edges
            .iter()
            .filter(|e| e.kind == EdgeKind::Open)
            .collect();
        assert_eq!((close.len(), open.len()), (1, 1), "{:?}", g.edges);
        assert_eq!(g.rows[close[0].from_row].message, "merge feat");
        assert_eq!(g.rows[open[0].to_row].message, "base");
        // the feature version sits on another lane than main
        let feat = g.rows.iter().find(|x| x.message == "feature work").unwrap();
        let main = g.rows.iter().find(|x| x.message == "main work").unwrap();
        assert_ne!(feat.lane, main.lane);
        assert_ne!(feat.colour, main.colour);
        assert!(g.lanes.iter().any(|l| l.branch.as_deref() == Some("feat")));
        assert!(g.lanes.iter().any(|l| l.branch.as_deref() == Some("main")));
    }

    #[test]
    fn marks_and_head() {
        let (_t, r) = history();
        let g = r.graph_layout(false, None).unwrap();
        assert!(g.rows[0].head && g.rows[0].branches == ["main"]);
        let m = g.rows.iter().find(|x| x.message == "merge feat").unwrap();
        assert_eq!(m.milestones, ["m1"]);
        assert_eq!(m.kind, "Merge");
        let b = g.rows.iter().find(|x| x.message == "base").unwrap();
        assert_eq!(b.tags, ["v0"]);
        assert_eq!(b.short.len(), 12);
    }

    #[test]
    fn layout_is_deterministic_and_json() {
        let (_t, r) = history();
        let a = serde_json::to_string(&r.graph_layout(true, None).unwrap()).unwrap();
        let b = serde_json::to_string(&r.graph_layout(true, None).unwrap()).unwrap();
        assert_eq!(a, b);
        assert!(a.contains(r#""kind":"close""#));
    }

    #[test]
    fn limit_reports_omitted_and_edges_run_off() {
        let (_t, r) = history();
        let g = r.graph_layout(true, Some(2)).unwrap();
        assert_eq!(g.rows.len(), 2);
        assert!(g.more && g.omitted >= 1);
        let all = r.graph_layout(true, None).unwrap();
        assert!(!all.more);
        assert!(g.edges.iter().any(|e| e.to_row == 2));
    }

    #[test]
    fn two_roots_start_two_lanes() {
        let (t, r) = repo();
        save(&t, &r, "a.txt", "root one");
        let orphan = r.commit_obj(&r.head_commit().unwrap().unwrap()).unwrap();
        // a second branch whose history shares nothing: reuse the tree with no parent
        let mut c = orphan.clone();
        c.parents.clear();
        c.message = "root two".into();
        let (id, _) = r.write(TAG_COMMIT, &c).unwrap();
        r.store
            .update_ref("refs/branches/other", None, id, "T", "test")
            .unwrap();
        let g = r.graph_layout(true, None).unwrap();
        assert_eq!(g.rows.len(), 2);
        assert_eq!(g.lanes.len(), 2, "each root starts its own lane");
        assert_ne!(g.rows[0].colour, g.rows[1].colour);
        assert!(g.edges.is_empty());
    }

    #[test]
    fn autosave_chain_is_one_row() {
        let (t, r) = repo();
        save(&t, &r, "a.txt", "base");
        let base = r.head_commit().unwrap().unwrap();
        let mut parent = base;
        for i in 0..3 {
            let mut c = r.commit_obj(&base).unwrap();
            c.parents = vec![parent];
            c.kind = CommitKind::Autosave;
            c.message = format!("auto {i}");
            parent = r.write(TAG_COMMIT, &c).unwrap().0;
        }
        r.store
            .update_ref("refs/branches/main", Some(base), parent, "T", "test")
            .unwrap();
        let g = r.graph_layout(false, None).unwrap();
        assert_eq!(g.rows.len(), 2);
        assert_eq!(g.rows[0].autosave_group, 3);
        assert_eq!(g.omitted, 0);
        assert_eq!(g.edges.len(), 1);
    }

    /// A commit shaped like the first one, with other parents, message and time.
    fn mk(r: &Repo, parents: &[ObjectId], msg: &str, time: i64) -> ObjectId {
        let mut c = r.commit_obj(&r.head_commit().unwrap().unwrap()).unwrap();
        c.parents = parents.to_vec();
        c.message = msg.into();
        c.time = time;
        c.kind = if parents.len() > 1 {
            CommitKind::Merge
        } else {
            CommitKind::Normal
        };
        r.write(TAG_COMMIT, &c).unwrap().0
    }

    fn point(r: &Repo, branch: &str, id: ObjectId) {
        let name = format!("refs/branches/{branch}");
        let old = r.store.read_ref(&name).unwrap();
        r.store.update_ref(&name, old, id, "T", "test").unwrap();
    }

    /// No two lines of different colours share a cell, and none runs through a dot.
    fn assert_no_overlap(g: &GraphLayout) {
        let n = g.rows.len();
        let dots: HashSet<(usize, usize)> = g
            .rows
            .iter()
            .enumerate()
            .map(|(i, r)| (i, r.lane))
            .collect();
        let mut cells: HashMap<(usize, usize), usize> = HashMap::new();
        for e in &g.edges {
            assert!(e.to_row > e.from_row, "{e:?}");
            let (lane, rows) = match e.kind {
                EdgeKind::Straight => (e.from_lane, e.from_row + 1..e.to_row.min(n)),
                EdgeKind::Close => (e.to_lane, e.from_row + 1..e.to_row.min(n)),
                EdgeKind::Open => continue,
            };
            for row in rows {
                assert!(!dots.contains(&(row, lane)), "{e:?} runs through a dot");
                if let Some(c) = cells.insert((row, lane), e.colour) {
                    assert_eq!(c, e.colour, "{e:?} overlaps another colour at row {row}");
                }
            }
        }
        assert!(g.lane_count >= g.rows.iter().map(|r| r.lane + 1).max().unwrap_or(0));
        for e in &g.edges {
            assert!(g.lane_count > e.from_lane.max(e.to_lane));
        }
    }

    #[test]
    fn octopus_merge_has_three_edges() {
        let (t, r) = repo();
        save(&t, &r, "a.txt", "base");
        let root = r.head_commit().unwrap().unwrap();
        let kids: Vec<_> = (0..3)
            .map(|i| mk(&r, &[root], &format!("k{i}"), 10 + i))
            .collect();
        let o = mk(&r, &kids, "octopus", 20);
        point(&r, "main", o);
        let g = r.graph_layout(false, None).unwrap();
        assert_eq!(g.rows.len(), 5);
        let from_top: Vec<_> = g.edges.iter().filter(|e| e.from_row == 0).collect();
        assert_eq!(from_top.len(), 3);
        assert_eq!(
            from_top
                .iter()
                .filter(|e| e.kind == EdgeKind::Close)
                .count(),
            2
        );
        assert_eq!(g.lane_count, 3);
        assert_no_overlap(&g);
    }

    #[test]
    fn criss_cross_merge() {
        let (t, r) = repo();
        save(&t, &r, "a.txt", "base");
        let root = r.head_commit().unwrap().unwrap();
        let x = mk(&r, &[root], "x", 10);
        let y = mk(&r, &[root], "y", 11);
        let a = mk(&r, &[x, y], "a merges y into x", 20);
        let b = mk(&r, &[y, x], "b merges x into y", 21);
        point(&r, "main", a);
        r.store
            .update_ref("refs/branches/other", None, b, "T", "test")
            .unwrap();
        let g = r.graph_layout(true, None).unwrap();
        assert_eq!(g.rows.len(), 5);
        assert_eq!(g.edges.len(), 6);
        assert_eq!(
            g.edges.iter().filter(|e| e.kind == EdgeKind::Close).count(),
            2
        );
        assert_no_overlap(&g);
    }

    #[test]
    fn second_parent_past_the_limit_runs_off_the_bottom() {
        let (t, r) = repo();
        save(&t, &r, "a.txt", "base");
        let root = r.head_commit().unwrap().unwrap();
        let side = mk(&r, &[root], "side", 10);
        let m1 = mk(&r, &[root], "m1", 11);
        let merge = mk(&r, &[m1, side], "merge", 20);
        point(&r, "main", merge);
        let g = r.graph_layout(false, Some(2)).unwrap();
        assert_eq!(g.rows.len(), 2);
        assert!(g.more);
        let close = g.edges.iter().find(|e| e.kind == EdgeKind::Close).unwrap();
        assert_eq!(close.to_row, 2);
        assert_eq!(close.to_lane, 1);
        assert_eq!(g.lane_count, 2);
        assert_no_overlap(&g);
    }

    #[test]
    fn a_reused_lane_does_not_overlap_the_branch_that_left_it() {
        let (t, r) = repo();
        save(&t, &r, "a.txt", "base");
        let root = r.head_commit().unwrap().unwrap();
        let m1 = mk(&r, &[root], "m1", 2);
        let m2 = mk(&r, &[m1], "m2", 3);
        let m3 = mk(&r, &[m2], "m3", 4);
        let a = mk(&r, &[m1], "a", 9);
        let b = mk(&r, &[m1], "b", 5);
        point(&r, "main", m3);
        for (n, id) in [("a", a), ("b", b)] {
            r.store
                .update_ref(&format!("refs/branches/{n}"), None, id, "T", "test")
                .unwrap();
        }
        let g = r.graph_layout(true, None).unwrap();
        let msgs: Vec<_> = g.rows.iter().map(|x| x.message.as_str()).collect();
        assert_eq!(&msgs[..3], ["a", "b", "m3"]);
        assert_eq!(g.rows[1].lane, g.rows[2].lane, "m3 reuses the lane b left");
        assert!(g.edges.iter().any(|e| e.kind == EdgeKind::Open));
        assert_no_overlap(&g);
    }

    #[test]
    fn the_sample_history_has_no_overlap() {
        let (_t, r) = history();
        assert_no_overlap(&r.graph_layout(true, None).unwrap());
    }

    /// The lazy walk gives the same first rows as the full one, with skewed and same-second times too.
    #[test]
    fn limited_layout_is_a_prefix_of_the_full_one() {
        let (t, r) = repo();
        save(&t, &r, "a.txt", "base");
        let root = r.head_commit().unwrap().unwrap();
        // all at one second: a diamond with a side branch
        let l = mk(&r, &[root], "l", 50);
        let rr = mk(&r, &[root], "r", 50);
        let m = mk(&r, &[l, rr], "m", 50);
        let m2 = mk(&r, &[m], "m2", 50);
        let side = mk(&r, &[l], "side", 50);
        point(&r, "main", m2);
        r.store
            .update_ref("refs/branches/side", None, side, "T", "test")
            .unwrap();
        let full = r.graph_layout(true, None).unwrap();
        let pos = |g: &GraphLayout, id: &str| g.rows.iter().position(|x| x.id == id).unwrap();
        for e in &full.edges {
            assert!(e.to_row > e.from_row);
        }
        assert!(pos(&full, &m.to_hex()) < pos(&full, &l.to_hex()));
        for k in 1..=full.rows.len() {
            let g = r.graph_layout(true, Some(k)).unwrap();
            let ids = |g: &GraphLayout| {
                g.rows
                    .iter()
                    .take(k)
                    .map(|x| x.id.clone())
                    .collect::<Vec<_>>()
            };
            assert_eq!(ids(&g), ids(&full), "limit {k}");
            assert_eq!(g.more, k < full.rows.len(), "limit {k}");
        }
    }

    #[test]
    fn clock_skew_still_puts_children_first() {
        let (t, r) = repo();
        save(&t, &r, "a.txt", "base");
        let root = r.head_commit().unwrap().unwrap();
        let old = mk(&r, &[root], "parent with a later clock", 900);
        let new = mk(&r, &[old], "child with an earlier clock", 100);
        point(&r, "main", new);
        for k in [1, 2, 3] {
            let g = r.graph_layout(false, Some(k)).unwrap();
            let msgs: Vec<_> = g.rows.iter().map(|x| x.message.as_str()).collect();
            assert_eq!(msgs[0], "child with an earlier clock");
        }
    }

    /// `cargo test -p butler-core --release graph::tests::ten_thousand -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn ten_thousand_versions() {
        let (t, r) = repo();
        save(&t, &r, "a.txt", "base");
        let mut tip = r.head_commit().unwrap().unwrap();
        for i in 0..10_000 {
            tip = mk(&r, &[tip], &format!("v{i}"), 100 + i);
        }
        point(&r, "main", tip);
        let start = std::time::Instant::now();
        let g = r.graph_layout(false, Some(200)).unwrap();
        eprintln!(
            "layout of 200 of 10,001: {:?}, omitted {}",
            start.elapsed(),
            g.omitted
        );
        if let Some(d) = std::env::var_os("BUTLER_BENCH_KEEP") {
            let _ = std::fs::rename(t.path(), d);
        }
    }
}
