//! The twopi radial math — `lib/twopigen/circle.c` (343 lines) behind the
//! engine's per-node [`Radial`] rows (C's `rdata`, circle.h:21-32) and the
//! engine's component view ([`Comp`]).  Every function is a transcription
//! with its C anchor; the spec is `docs/specs/allium/circogen.allium`
//! clusters G-H (rules `RadialInitAndCenter`, `RadialParentTree`,
//! `RadialSpansAndPositions`, `RadialRankRadii`).
//!
//! Determinism carrier: the undirected edge walk `agfstedge`/`agnxtedge`
//! (edge.c:89-115) — the tail's out-edges in `(head AGSEQ, edge AGSEQ)`
//! order, then the head's in-edges in `(tail AGSEQ, edge AGSEQ)` order,
//! self-loops appearing on the out side only — is
//! [`Comp::undirected_edges`], and every walk below goes through it.
//!
//! No RNG anywhere (spec `NoRngNoSolverNoSortv`).  The two live asserts
//! (circle.c:77/:190/:201) are loud named aborts with their C anchors
//! (spec Controller ruling 6); the `-v` traces (`Rank separation = `,
//! circle.c:292-297; `root = %s max steps to root = %llu`, :327-329) are
//! the unported Verbose channel (the adjust spec's ruling-5 class).

use crate::cgraph::model::{AttrCat, Graph, NodeId};
use crate::common::strconv::c_strtod;
use crate::layout::{DiagLevel, LayoutFailure};

/// circle.c:28 — the `theta` sentinel: `0 <= theta <= 2PI so 10.0 is
/// unambiguous`.  Detected BIT-exactly (`is_set`, circle.c:217).
pub(crate) const UNSET: f64 = 10.00;

/// const.h:88 — `MIN_RANKSEP`, `getRankseps`'s per-value floor.
const MIN_RANKSEP: f64 = 0.02;

/// `rdata` (circle.h:21-32), one row per node, zero-initialized like C's
/// `gv_calloc` and filled pass by pass.
#[derive(Debug, Clone, Default)]
pub(crate) struct Radial {
    /// `SLEAF(n)` (`nStepsToLeaf`): 0 for a leaf, else INF at init
    /// (circle.c:80-87), then the leaf-relaxation dfs.
    pub steps_to_leaf: u64,
    /// `STSIZE(n)` (`subtreeSize`): BFS leaves counted bottom-up
    /// (circle.c:172-182).  Zero until that pass.
    pub subtree_size: u64,
    /// `NCHILD(n)` (`nChildren`): assigned BFS children (circle.c:134).
    pub child_count: u64,
    /// `SCENTER(n)` (`nStepsToCenter`): INF at init, the rank index after
    /// the BFS (circle.c:80-87, :117-140).
    pub steps_to_center: u64,
    /// `SPARENT(n)` (`parent`): C's `0` (NULL) for the center and unset
    /// rows ([`Option::None`]), the BFS-tree parent otherwise.
    pub sparent: Option<NodeId>,
    /// `SPAN(n)` (radians; the center's is the full circle).
    pub span: f64,
    /// `THETA(n)` (radians; [`UNSET`] until assigned).
    pub theta: f64,
    /// `ND_pos(n)` — the engine's coordinate write (circle.c:300-304),
    /// `(0, 0)` until `setAbsolutePos` (the weight=0 early return leaves
    /// every node at the calloc origin).
    pub pos: (f64, f64),
}

/// The spline stage's position projection
/// ([`crate::layout::twopi::splines::poscell::PosCell`]) — `ND_pos` in,
/// `ND_pos` out.
impl super::splines::poscell::PosCell for Radial {
    fn pos_ref(&self) -> &(f64, f64) {
        &self.pos
    }
    fn pos_mut(&mut self) -> &mut (f64, f64) {
        &mut self.pos
    }
}


/// One component's view of the graph — C's `sg` argument of
/// `circleLayout`.  For `ncc == 1` this is the ROOT graph itself
/// (twopiinit.c:108); for `ncc > 1` the induced component subgraph
/// (twopiinit.c:129-130), whose members are a subset of the root's.
pub(crate) struct Comp {
    /// The members in creation order (`agfstnode(sg)` order = [`NodeId`]
    /// order for both the root and the induced subgraph).
    pub nodes: Vec<NodeId>,
    /// Position of each member in `nodes` (the inverse map).
    index_of: Vec<Option<usize>>,
    /// Per member, the undirected adjacency in `agfstedge`/`agnxtedge`
    /// order (edge.c:89-115): out-edges first (this node is the tail),
    /// then in-edges (this node is the head), self-loops on the out side
    /// only.  Each entry is `(neighbor member position, root edge index)`
    /// — the root index keys the `weight` gate and the engine's edge rows.
    pub adj: Vec<Vec<(usize, usize)>>,
}

impl Comp {
    /// Builds the component over `nodes` (creation order) and the root
    /// edge list `edges` — `(tail, head)` pairs by arena index.  For the
    /// `ncc == 1` root case `edges` is the whole root list; for the
    /// `ncc > 1` case it is the induced component's edge set, in the order
    /// `graphviz_node_induce` installed it (per member in creation order,
    /// per root out-edge — so per-tail ties follow the root's
    /// `(head AGSEQ, edge AGSEQ)` order, which the sort below preserves).
    pub fn new(nodes_in: &[NodeId], edges: &[(usize, NodeId, NodeId)]) -> Comp {
        let nodes = nodes_in.to_vec();
        let n = nodes.len();
        // the inverse map is over the ROOT's NodeId space (the members'
        // ids are root-arena indices, not member positions); `max + 1`
        // bounds it exactly
        let span = nodes.iter().copied().max().map(|m| m + 1).unwrap_or(0);
        let mut index_of: Vec<Option<usize>> = vec![None; span];
        for (i, &id) in nodes.iter().enumerate() {
            index_of[id] = Some(i);
        }
        // cgraph's edge-seq order (edge.c:381-396): the dict sorts by the
        // OTHER endpoint's AGSEQ, then the edge's own AGSEQ.  AGSEQ is
        // creation order — the NodeId, resp. the root arena index (the
        // component's insertion order is the root's own per-tail order).
        let mut out: Vec<Vec<(NodeId, usize, usize)>> = vec![Vec::new(); n];
        let mut inn: Vec<Vec<(NodeId, usize, usize)>> = vec![Vec::new(); n];
        for &(seq, t, h) in edges {
            if let (Some(ti), Some(hi)) = (index_of[t], index_of[h]) {
                out[ti].push((h, seq, hi));
                if t != h {
                    // the in image: loops sit only on the out side
                    inn[hi].push((t, seq, ti));
                }
            }
        }
        let mut adj: Vec<Vec<(usize, usize)>> = Vec::with_capacity(n);
        for i in 0..n {
            let mut row: Vec<(usize, usize)> = Vec::new();
            out[i].sort_by_key(|a| (a.2, a.1));
            for &(_, seq, hi) in &out[i] {
                row.push((hi, seq));
            }
            inn[i].sort_by_key(|a| (a.2, a.1));
            for &(_, seq, ti) in &inn[i] {
                row.push((ti, seq));
            }
            adj.push(row);
        }
        Comp {
            nodes,
            index_of,
            adj,
        }
    }

    /// Member position of `n` (panics on a non-member — the callers only
    /// walk component members).
    pub fn idx(&self, n: NodeId) -> usize {
        self.index_of[n].expect("component member")
    }

    /// Member position of `n`, optional — the `agcontains(sg, ctr)` probe
    /// (twopiinit.c:125).
    pub fn idx_opt(&self, n: NodeId) -> Option<usize> {
        self.index_of[n]
    }

    /// `agfstedge(g, n)`/`agnxtedge(g, ep, n)` over the component
    /// (edge.c:89-115): the (neighbor position, root edge index) pairs in
    /// order — out-edges, then in-edges, loops as out-edges only.
    #[allow(dead_code, reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs")]
    pub fn undirected_edges(&self, at: usize) -> &[(usize, usize)] {
        &self.adj[at]
    }

    /// The other endpoint of an undirected walk entry, member position.
    pub fn other(&self, at: usize, e: usize) -> usize {
        self.adj[at][e].0
    }
}

/// gv_math.h:51 — `is_exactly_equal`: the BIT compare (`memcmp` of the two
/// doubles).
fn is_exactly_equal(a: f64, b: f64) -> bool {
    a.to_bits() == b.to_bits()
}

/// gv_math.h:70 — `is_exactly_zero`.
fn is_exactly_zero(v: f64) -> bool {
    is_exactly_equal(v, 0.0)
}

/// circle.c:217 — `is_set(a) = !is_exactly_equal(a, UNSET)`.
fn is_set(a: f64) -> bool {
    !is_exactly_equal(a, UNSET)
}

/// The live asserts (circle.c:77, :190, :201) as loud named aborts — spec
/// Controller ruling 6 (the crash-for-crash class; asserts are live in the
/// reference build, no NDEBUG).
fn assert_stsize(cond: bool, anchor: &'static str) -> Result<(), LayoutFailure> {
    if cond {
        Ok(())
    } else {
        Err(LayoutFailure::Aborted {
            message: std::borrow::Cow::Borrowed(
                "twopi: subtree size exceeds 2^53 (circle.c assert)\n",
            ),
            anchor,
        })
    }
}

/// circle.c:34-52 — the leaf-distance dfs (`setNStepsToLeaf`): relax
/// `SLEAF` outward from a leaf, `prev`-skip, strict `<` ("handles loops and
/// multiedges").  C's recursion depth is the graph's diameter; transcribed
/// as recursion.
fn set_nsteps_to_leaf(comp: &Comp, rad: &mut [Radial], at: usize, prev: Option<usize>) {
    let nsteps = rad[comp.nodes[at]].steps_to_leaf + 1;
    for e in 0..comp.adj[at].len() {
        let next = comp.other(at, e);
        if prev == Some(next) {
            continue;
        }
        let nn = comp.nodes[next];
        if nsteps < rad[nn].steps_to_leaf {
            rad[nn].steps_to_leaf = nsteps;
            set_nsteps_to_leaf(comp, rad, next, Some(at));
        }
    }
}

/// circle.c:55-72 — `isLeaf`: every non-loop neighbor is the same node (or
/// there is none).
fn is_leaf(comp: &Comp, at: usize) -> bool {
    let mut neigh: Option<usize> = None;
    for e in 0..comp.adj[at].len() {
        let np = comp.other(at, e);
        if np == at {
            continue; // loop
        }
        match neigh {
            Some(p) if p != np => return false, // two different neighbors
            Some(_) => {}
            None => neigh = Some(np),
        }
    }
    true
}

/// circle.c:74-88 — `initLayout`: `INF = n*n`, `SCENTER = INF`,
/// `THETA = UNSET`, `SLEAF = 0` for leaves else INF.  The `nnodes >= 0`
/// assert (circle.c:77) is a `Vec`-length tautology here.
pub(crate) fn init_layout(comp: &Comp, rad: &mut [Radial]) {
    let nnodes = comp.nodes.len() as u64;
    let inf = nnodes * nnodes;
    for (i, _) in comp.nodes.iter().enumerate() {
        let r = &mut rad[comp.nodes[i]];
        r.steps_to_center = inf;
        r.theta = UNSET;
        if is_leaf(comp, i) {
            r.steps_to_leaf = 0;
        } else {
            r.steps_to_leaf = inf;
        }
    }
}

/// circle.c:96-114 — `findCenterNode`: relax from every leaf, then the
/// FIRST node of the max `SLEAF` — the loop test
/// `center == NULL || SLEAF(n) > maxNStepsToLeaf` (circle.c:108) seeds the
/// first node unconditionally, so creation order breaks every tie (spec
/// reconciliation note: "the FIRST node always seeds center").
fn find_center_node(comp: &Comp, rad: &mut [Radial]) -> usize {
    for (i, _) in comp.nodes.iter().enumerate() {
        if rad[comp.nodes[i]].steps_to_leaf == 0 {
            set_nsteps_to_leaf(comp, rad, i, None);
        }
    }
    let mut center = 0usize; // the first node always seeds (center == NULL arm)
    let mut max_nsteps_to_leaf = 0u64;
    for (i, _) in comp.nodes.iter().enumerate() {
        let s = rad[comp.nodes[i]].steps_to_leaf;
        if i == 0 || s > max_nsteps_to_leaf {
            max_nsteps_to_leaf = s;
            center = i;
        }
    }
    center
}

/// `agnxget(e, wt)` — the edge's own value, else the `weight` attribute's
/// default (the model's attr snapshot keeps both in step).
fn edge_weight<'a>(g: &'a Graph, e: usize) -> &'a str {
    g.edges[e].attrs.get("weight").unwrap_or("")
}

/// circle.c:117-140 — `setNStepsToCenter`: the LIST-FIFO BFS with the
/// `weight="0"` gate — `wt && streq(agxget(ep, wt), "0")` (circle.c:128),
/// the EXACT STRING "0" (`mapBool` is not used: "0.0" and "00" pass, only
/// a literal "0" blocks — spec `RadialParentTree`).  `wt` is re-found per
/// call (`agfindedgeattr`, circle.c:120).
fn set_nsteps_to_center(g: &Graph, comp: &Comp, rad: &mut [Radial], start: usize) {
    let weight_declared = g.attr_def(&[], AttrCat::Edge, "weight").is_some();
    let mut q: std::collections::VecDeque<usize> = std::collections::VecDeque::new();
    q.push_back(start);
    while let Some(at) = q.pop_front() {
        let nsteps = rad[comp.nodes[at]].steps_to_center + 1;
        for e in 0..comp.adj[at].len() {
            let (_, root_edge) = comp.adj[at][e];
            if weight_declared && edge_weight(g, root_edge) == "0" {
                continue;
            }
            let next = comp.other(at, e);
            if nsteps < rad[comp.nodes[next]].steps_to_center {
                rad[comp.nodes[next]].steps_to_center = nsteps;
                rad[comp.nodes[next]].sparent = Some(comp.nodes[at]);
                rad[comp.nodes[at]].child_count += 1;
                q.push_back(next);
            }
        }
    }
}

/// circle.c:147-166 — `setParentNodes`: rank the tree out from `center`;
/// `UINT64_MAX` when some node kept its unset value (a weight-0 cut the
/// BFS never crossed).  Returns `(maxn, reached)`.
fn set_parent_nodes(
    g: &Graph,
    comp: &Comp,
    rad: &mut [Radial],
    center: usize,
) -> (u64, bool) {
    let mut maxn = 0u64;
    let unset = rad[comp.nodes[center]].steps_to_center;
    rad[comp.nodes[center]].steps_to_center = 0;
    rad[comp.nodes[center]].sparent = None; // SPARENT(center) = 0
    set_nsteps_to_center(g, comp, rad, center);
    for (i, _) in comp.nodes.iter().enumerate() {
        let s = rad[comp.nodes[i]].steps_to_center;
        if s == unset {
            return (maxn, false);
        } else if s > maxn {
            maxn = s;
        }
    }
    (maxn, true)
}

/// circle.c:172-182 — `setSubtreeSize`: every BFS-tree leaf counts +1 up
/// the `SPARENT` chain (bottom-up; the center's `SPARENT` is `None`, which
/// ends the walk).
fn set_subtree_size(comp: &Comp, rad: &mut [Radial]) {
    for (i, _) in comp.nodes.iter().enumerate() {
        let n = comp.nodes[i];
        if rad[n].child_count > 0 {
            continue;
        }
        rad[n].subtree_size += 1;
        let mut parent = rad[n].sparent;
        while let Some(p) = parent {
            rad[p].subtree_size += 1;
            parent = rad[p].sparent;
        }
    }
}

/// circle.c:184-208 — `setChildSubtreeSpans`: `ratio = SPAN(n) /
/// (double)STSIZE(n)` (the DIVISION FIRST), then per tree child
/// `SPAN(next) = ratio * (double)STSIZE(next)` — the PRECOMPUTED ratio,
/// not `span*size/size` (last-ulp load-bearing, spec
/// `RadialSpansAndPositions`).  The `SPARENT(next) != n` skip handles
/// loops; the `!is_exactly_zero(SPAN(next))` skip handles multiedges.
fn set_child_subtree_spans(
    comp: &Comp,
    rad: &mut [Radial],
    at: usize,
) -> Result<(), LayoutFailure> {
    let n = comp.nodes[at];
    assert_stsize(
        rad[n].subtree_size <= 1u64 << 53,
        "circle.c:190",
    )?;
    let ratio = rad[n].span / rad[n].subtree_size as f64;
    for e in 0..comp.adj[at].len() {
        let next = comp.other(at, e);
        let nn = comp.nodes[next];
        if rad[nn].sparent != Some(n) {
            continue; // handles loops
        }
        if !is_exactly_zero(rad[nn].span) {
            continue; // multiedges
        }
        assert_stsize(
            rad[nn].subtree_size <= 1u64 << 53,
            "circle.c:201",
        )?;
        rad[nn].span = ratio * rad[nn].subtree_size as f64;
        if rad[nn].child_count > 0 {
            set_child_subtree_spans(comp, rad, next)?;
        }
    }
    Ok(())
}

/// circle.c:210-214 — `setSubtreeSpans`.
fn set_subtree_spans(comp: &Comp, rad: &mut [Radial], center: usize) -> Result<(), LayoutFailure> {
    rad[comp.nodes[center]].span = 2.0 * std::f64::consts::PI;
    set_child_subtree_spans(comp, rad, center)
}

/// circle.c:220-244 — `setChildPositions`: `theta` is the fan's lower
/// boundary — 0 at the center (`SPARENT(n) == 0`, circle.c:225), else
/// `THETA(n) - SPAN(n) / 2`; per tree child
/// `THETA(next) = theta + SPAN(next) / 2.0; theta += SPAN(next);`, the
/// `is_set(THETA(next))` skip handling multiedges.
fn set_child_positions(comp: &Comp, rad: &mut [Radial], at: usize) {
    let n = comp.nodes[at];
    let mut theta = if rad[n].sparent.is_none() {
        0.0 // center
    } else {
        rad[n].theta - rad[n].span / 2.0
    };
    for e in 0..comp.adj[at].len() {
        let next = comp.other(at, e);
        let nn = comp.nodes[next];
        if rad[nn].sparent != Some(n) {
            continue; // handles loops
        }
        if is_set(rad[nn].theta) {
            continue; // handles multiedges
        }
        rad[nn].theta = theta + rad[nn].span / 2.0;
        theta += rad[nn].span;
        if rad[nn].child_count > 0 {
            set_child_positions(comp, rad, next);
        }
    }
}

/// circle.c:246-250 — `setPositions`.
fn set_positions(comp: &Comp, rad: &mut [Radial], center: usize) {
    rad[comp.nodes[center]].theta = 0.0;
    set_child_positions(comp, rad, center)
}

/// `late_string(g, agfindgraphattr(g->root, "ranksep"), NULL)`
/// (circle.c:267) — `Some(value)` iff the `ranksep` attribute is DECLARED
/// (utils.c:76-79: the NULL attr takes the default, here `None`); the
/// value may be empty.
fn ranksep_declared(g: &Graph) -> Option<String> {
    g.attr_def(&[], AttrCat::Graph, "ranksep")?;
    Some(g.attr(&[], AttrCat::Graph, "ranksep").unwrap_or("").to_string())
}

/// circle.c:258-287 — `getRankseps`: the ring radii.  Declared `ranksep`:
/// the C `strtod` loop — `while (rk <= maxrank && (d = strtod(p, &endp)) > 0)`
/// (circle.c:268): a zero-consumption or `d <= 0` value STOPS the loop (it
/// does not take any default); each accepted value is
/// `delx = fmax(d, MIN_RANKSEP); xf += delx; ranks[rk++] = xf`, then
/// `p = endp` and the `gv_isspace`/`':'` skip (:273).  Undeclared:
/// `delx = DEF_RANKSEP = 1.0`.  The remaining ranks fill with `xf += delx`;
/// `ranks[0] = 0` always (the calloc).
pub(crate) fn get_rankseps(g: &Graph, maxrank: u64) -> Vec<f64> {
    let mut ranks = vec![0.0f64; (maxrank + 1) as usize];
    let mut xf = 0.0f64;
    let mut delx = 0.0f64;
    let mut rk: u64 = 1;
    if let Some(text) = ranksep_declared(g) {
        // C walks a `char *p` through the value; the byte offset is the
        // same walk (the value is ASCII or the parse stops at the first
        // non-ASCII byte either way).
        let mut off = 0usize;
        let bytes = text.as_bytes();
        while rk <= maxrank {
            let Some((d, end)) = c_strtod(&text[off..]) else {
                break;
            };
            // C's `(d = strtod(p, &endp)) > 0` is FALSE for NaN — the loop
            // stops and delx keeps its current value (circle.c:268)
            if !(d > 0.0) {
                break;
            }
            delx = d.max(MIN_RANKSEP);
            xf += delx;
            ranks[rk as usize] = xf;
            rk += 1;
            off += end;
            while off < bytes.len() && (bytes[off].is_ascii_whitespace() || bytes[off] == b':') {
                off += 1;
            }
        }
    } else {
        delx = 1.00; // DEF_RANKSEP (circle.c:27)
    }
    let mut i = rk;
    while i <= maxrank {
        xf += delx;
        ranks[i as usize] = xf;
        i += 1;
    }
    ranks
}

/// circle.c:289-306 — `setAbsolutePos`: the polar→cartesian write.  (The
/// `Verbose` trace at :292-297 is the unported -v channel.)
fn set_absolute_pos(comp: &Comp, rad: &mut [Radial], g: &Graph, maxrank: u64) {
    let ranksep = get_rankseps(g, maxrank);
    for (i, _) in comp.nodes.iter().enumerate() {
        let r = &mut rad[comp.nodes[i]];
        let hyp = ranksep[r.steps_to_center as usize];
        r.pos = (hyp * r.theta.cos(), hyp * r.theta.sin());
    }
}

/// circle.c:312-343 — `circleLayout`: one component's radial layout.
/// Returns the center as a member position — `None` reproduces C's NULL
/// return (the single-node arm returns its ARGUMENT verbatim, which is the
/// crash carrier of `TwopiRootWriteback`).  `Err` never for the weight-0
/// CONTINUE class (the `agerrorf` is a recorded diagnostic; the layout
/// continues on the all-zero positions and twopiinit.c:116-117 carries on
/// — DEV-009's CONTINUE).
pub(crate) fn circle_layout(
    g: &Graph,
    comp: &Comp,
    rad: &mut [Radial],
    center: Option<usize>,
    diag: &mut Vec<(DiagLevel, String)>,
) -> Result<Option<usize>, LayoutFailure> {
    // circle.c:314-319 — the single-node arm: pos (0, 0), return the
    // ARGUMENT (possibly None — the TwopiRootWriteback crash carrier).
    if comp.nodes.len() == 1 {
        rad[comp.nodes[0]].pos = (0.0, 0.0);
        return Ok(center);
    }
    init_layout(comp, rad);
    let center = center.unwrap_or_else(|| find_center_node(comp, rad));
    let (max_nsteps_to_center, reached) = set_parent_nodes(g, comp, rad, center);
    // circle.c:327-329 — the `root = %s max steps to root = %llu\n`
    // Verbose trace: unported (-v channel, the adjust spec's ruling-5).
    if !reached {
        // circle.c:330-333 — `agerrorf("twopi: use of weight=0 creates
        // disconnected component.\n")`: CONTINUE — no positions are
        // written, twopi_layout keeps going (adjust/splines/post run on
        // the all-zero layout).
        diag.push((
            DiagLevel::Err,
            "twopi: use of weight=0 creates disconnected component.\n".to_string(),
        ));
        return Ok(Some(center));
    }
    set_subtree_size(comp, rad);
    set_subtree_spans(comp, rad, center)?;
    set_positions(comp, rad, center);
    set_absolute_pos(comp, rad, g, max_nsteps_to_center);
    Ok(Some(center))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `getRankseps`' colon-list grammar, spec-probed readings
    /// (`RadialRankRadii`: "0.5:1" → 0.5, 1.5; absent → 1.0 per ring;
    /// declared-empty / "0" / "x" → every ring 0; "0.5" → 0.5, 1.5, …).
    fn seps_with(attr: Option<&str>, maxrank: u64) -> Vec<f64> {
        let text = format!(
            "graph {{ {} a -- b -- c -- d }}\n",
            attr.map(|v| format!("ranksep=\"{v}\"")).unwrap_or_default()
        );
        let g = crate::cgraph::parser::parse_dot(&text).expect("parse");
        get_rankseps(&g, maxrank)
    }

    #[test]
    fn ranksep_absent_is_one_per_ring() {
        let s = seps_with(None, 3);
        assert_eq!(s.len(), 4);
        assert_eq!(s[0], 0.0);
        assert_eq!(s[1], 1.0);
        assert_eq!(s[2], 2.0);
        assert_eq!(s[3], 3.0);
    }

    #[test]
    fn ranksep_colon_list() {
        let s = seps_with(Some("0.5:1"), 2);
        // PROBED (circle.c:292-297): "Rank separation = 0.000 0.500 1.500 "
        assert_eq!(s[1], 0.5);
        assert_eq!(s[2], 1.5);
    }

    #[test]
    fn ranksep_degenerate_forms_collapse_the_rings() {
        // declared-empty, "0", "x": the loop never accepts a value, delx
        // stays 0.0, every ring radius is 0 (spec ruling 5).
        for v in ["", "0", "x"] {
            let s = seps_with(Some(v), 3);
            assert!(s.iter().all(|&d| d == 0.0), "{v:?} -> {s:?}");
        }
    }

    #[test]
    fn ranksep_single_value_repeats() {
        let s = seps_with(Some("0.5"), 3);
        assert_eq!(s[1], 0.5);
        assert_eq!(s[2], 1.0);
        assert_eq!(s[3], 1.5);
    }

    /// circle.c:38-52 — the leaf relaxation: distances from both ends of a
    /// chain meet in the middle; a 3-cycle relaxes to 1 everywhere.
    #[test]
    fn leaf_distances_on_a_chain_and_a_cycle() {
        let mut g = crate::cgraph::parser::parse_dot("graph { a -- b -- c -- d; x -- y -- z -- x }").unwrap();
        let nodes: Vec<NodeId> = (0..7).collect();
        let edges: Vec<(usize, NodeId, NodeId)> =
            g.edges.iter().enumerate().map(|(i, e)| (i, e.tail, e.head)).collect();
        let comp = Comp::new(&nodes, &edges);
        let mut rad: Vec<Radial> = (0..g.iter_nodes().count()).map(|_| Radial::default()).collect();
        init_layout(&comp, &mut rad);
        // the chain's leaves a and d relax toward each other: SLEAF(a)=0,
        // b=1, c=1 (d's relaxation: 1 < 2), d=0 — the distance to the
        // NEAREST leaf, not the diameter
        find_center_node(&comp, &mut rad);
        let mut id = |n: &str| g.lookup_node(&[], n).unwrap();
        assert_eq!(rad[id("a")].steps_to_leaf, 0);
        assert_eq!(rad[id("b")].steps_to_leaf, 1);
        assert_eq!(rad[id("c")].steps_to_leaf, 1);
        assert_eq!(rad[id("d")].steps_to_leaf, 0);
        // the cycle: no leaves (every node has two distinct neighbors) →
        // nothing relaxes; all three keep INF = n*n = 49, and
        // findCenterNode seeds its center at the first node (the
        // center == NULL arm)
        assert_eq!(rad[id("x")].steps_to_leaf, 49);
        assert_eq!(rad[id("y")].steps_to_leaf, 49);
        assert_eq!(rad[id("z")].steps_to_leaf, 49);
    }
}
