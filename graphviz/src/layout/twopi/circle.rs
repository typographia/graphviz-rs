//! The twopi radial math — `lib/twopigen/circle.c` (343 lines) behind the
use crate::cgraph::model::{AttrCat, Graph, NodeId};
#[cfg(test)]
use crate::common::iter::IteratorExt as _;
use crate::common::strconv::c_strtod;
use crate::layout::{DiagLevel, LayoutFailure};
pub(crate) const UNSET: f64 = 10.00;
const MIN_RANKSEP: f64 = 0.02;
#[derive(Debug, Clone, Default)]
pub(crate) struct Radial {
    pub steps_to_leaf: u64,
    pub subtree_size: u64,
    pub child_count: u64,
    pub steps_to_center: u64,
    pub sparent: Option<NodeId>,
    pub span: f64,
    pub theta: f64,
    pub pos: (f64, f64),
}
impl super::splines::poscell::PosCell for Radial {
    fn pos_ref(&self) -> &(f64, f64) {
        &self.pos
    }
    fn pos_mut(&mut self) -> &mut (f64, f64) {
        &mut self.pos
    }
}
pub(crate) struct Comp {
    pub nodes: Vec<NodeId>,
    index_of: Vec<Option<usize>>,
    pub adj: Vec<Vec<(usize, usize)>>,
}
impl Comp {
    pub fn new(nodes_in: &[NodeId], edges: &[(usize, NodeId, NodeId)]) -> Comp {
        let nodes = nodes_in.to_vec();
        let n = nodes.len();
        let span = nodes.iter().copied().max().map(|m| m + 1).unwrap_or(0);
        let mut index_of: Vec<Option<usize>> = vec![None; span];
        for (i, &id) in nodes.iter().enumerate() {
            index_of[id] = Some(i);
        }
        let mut out: Vec<Vec<(NodeId, usize, usize)>> = vec![Vec::new(); n];
        let mut inn: Vec<Vec<(NodeId, usize, usize)>> = vec![Vec::new(); n];
        for &(seq, t, h) in edges {
            if let (Some(ti), Some(hi)) = (index_of[t], index_of[h]) {
                out[ti].push((h, seq, hi));
                if t != h {
                    inn[hi].push((t, seq, ti));
                }
            }
        }
        let mut adj: Vec<Vec<(usize, usize)>> = Vec::with_capacity(n);
        for i in 0..n {
            let mut row: Vec<(usize, usize)> = Vec::new();
            crate::common::sort::sort_by_key(&mut out[i], &mut |a| (a.2, a.1));
            for &(_, seq, hi) in &out[i] {
                row.push((hi, seq));
            }
            crate::common::sort::sort_by_key(&mut inn[i], &mut |a| (a.2, a.1));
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
    pub fn idx(&self, n: NodeId) -> usize {
        self.index_of[n].expect("component member")
    }
    pub fn idx_opt(&self, n: NodeId) -> Option<usize> {
        self.index_of[n]
    }
    #[allow(
        dead_code,
        reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs"
    )]
    pub fn undirected_edges(&self, at: usize) -> &[(usize, usize)] {
        &self.adj[at]
    }
    pub fn other(&self, at: usize, e: usize) -> usize {
        self.adj[at][e].0
    }
}
fn is_exactly_equal(a: f64, b: f64) -> bool {
    a.to_bits() == b.to_bits()
}
fn is_exactly_zero(v: f64) -> bool {
    is_exactly_equal(v, 0.0)
}
fn is_set(a: f64) -> bool {
    !is_exactly_equal(a, UNSET)
}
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
fn is_leaf(comp: &Comp, at: usize) -> bool {
    let mut neigh: Option<usize> = None;
    for e in 0..comp.adj[at].len() {
        let np = comp.other(at, e);
        if np == at {
            continue;
        }
        match neigh {
            Some(p) if p != np => return false,
            Some(_) => {}
            None => neigh = Some(np),
        }
    }
    true
}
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
fn find_center_node(comp: &Comp, rad: &mut [Radial]) -> usize {
    for (i, _) in comp.nodes.iter().enumerate() {
        if rad[comp.nodes[i]].steps_to_leaf == 0 {
            set_nsteps_to_leaf(comp, rad, i, None);
        }
    }
    let mut center = 0usize;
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
fn edge_weight<'a>(g: &'a Graph, e: usize) -> &'a str {
    g.edges[e].attrs.get("weight").unwrap_or("")
}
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
fn set_parent_nodes(g: &Graph, comp: &Comp, rad: &mut [Radial], center: usize) -> (u64, bool) {
    let mut maxn = 0u64;
    let unset = rad[comp.nodes[center]].steps_to_center;
    rad[comp.nodes[center]].steps_to_center = 0;
    rad[comp.nodes[center]].sparent = None;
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
fn set_child_subtree_spans(
    comp: &Comp,
    rad: &mut [Radial],
    at: usize,
) -> Result<(), LayoutFailure> {
    let n = comp.nodes[at];
    assert_stsize(rad[n].subtree_size <= 1u64 << 53, "circle.c:190")?;
    let ratio = rad[n].span / rad[n].subtree_size as f64;
    for e in 0..comp.adj[at].len() {
        let next = comp.other(at, e);
        let nn = comp.nodes[next];
        if rad[nn].sparent != Some(n) {
            continue;
        }
        if !is_exactly_zero(rad[nn].span) {
            continue;
        }
        assert_stsize(rad[nn].subtree_size <= 1u64 << 53, "circle.c:201")?;
        rad[nn].span = ratio * rad[nn].subtree_size as f64;
        if rad[nn].child_count > 0 {
            set_child_subtree_spans(comp, rad, next)?;
        }
    }
    Ok(())
}
fn set_subtree_spans(comp: &Comp, rad: &mut [Radial], center: usize) -> Result<(), LayoutFailure> {
    rad[comp.nodes[center]].span = 2.0 * std::f64::consts::PI;
    set_child_subtree_spans(comp, rad, center)
}
fn set_child_positions(comp: &Comp, rad: &mut [Radial], at: usize) {
    let n = comp.nodes[at];
    let mut theta = if rad[n].sparent.is_none() {
        0.0
    } else {
        rad[n].theta - rad[n].span / 2.0
    };
    for e in 0..comp.adj[at].len() {
        let next = comp.other(at, e);
        let nn = comp.nodes[next];
        if rad[nn].sparent != Some(n) {
            continue;
        }
        if is_set(rad[nn].theta) {
            continue;
        }
        rad[nn].theta = theta + rad[nn].span / 2.0;
        theta += rad[nn].span;
        if rad[nn].child_count > 0 {
            set_child_positions(comp, rad, next);
        }
    }
}
fn set_positions(comp: &Comp, rad: &mut [Radial], center: usize) {
    rad[comp.nodes[center]].theta = 0.0;
    set_child_positions(comp, rad, center)
}
fn ranksep_declared(g: &Graph) -> Option<String> {
    g.attr_def(&[], AttrCat::Graph, "ranksep")?;
    Some(
        g.attr(&[], AttrCat::Graph, "ranksep")
            .unwrap_or("")
            .to_string(),
    )
}
pub(crate) fn get_rankseps(g: &Graph, maxrank: u64) -> Vec<f64> {
    let mut ranks = vec![0.0f64; (maxrank + 1) as usize];
    let mut xf = 0.0f64;
    let mut delx = 0.0f64;
    let mut rk: u64 = 1;
    if let Some(text) = ranksep_declared(g) {
        let mut off = 0usize;
        let bytes = text.as_bytes();
        while rk <= maxrank {
            let Some((d, end)) = c_strtod(&text[off..]) else {
                break;
            };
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
        delx = 1.00;
    }
    let mut i = rk;
    while i <= maxrank {
        xf += delx;
        ranks[i as usize] = xf;
        i += 1;
    }
    ranks
}
fn set_absolute_pos(comp: &Comp, rad: &mut [Radial], g: &Graph, maxrank: u64) {
    let ranksep = get_rankseps(g, maxrank);
    for (i, _) in comp.nodes.iter().enumerate() {
        let r = &mut rad[comp.nodes[i]];
        let hyp = ranksep[r.steps_to_center as usize];
        r.pos = (hyp * r.theta.cos(), hyp * r.theta.sin());
    }
}
pub(crate) fn circle_layout(
    g: &Graph,
    comp: &Comp,
    rad: &mut [Radial],
    center: Option<usize>,
    diag: &mut Vec<(DiagLevel, String)>,
) -> Result<Option<usize>, LayoutFailure> {
    if comp.nodes.len() == 1 {
        rad[comp.nodes[0]].pos = (0.0, 0.0);
        return Ok(center);
    }
    init_layout(comp, rad);
    let center = center.unwrap_or_else(|| find_center_node(comp, rad));
    let (max_nsteps_to_center, reached) = set_parent_nodes(g, comp, rad, center);
    if !reached {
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
        assert_eq!(s[1], 0.5);
        assert_eq!(s[2], 1.5);
    }
    #[test]
    fn ranksep_degenerate_forms_collapse_the_rings() {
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
    #[test]
    fn leaf_distances_on_a_chain_and_a_cycle() {
        let mut g =
            crate::cgraph::parser::parse_dot("graph { a -- b -- c -- d; x -- y -- z -- x }")
                .unwrap();
        let nodes: Vec<NodeId> = (0..7).collect_vec();
        let edges: Vec<(usize, NodeId, NodeId)> = g
            .edges
            .iter()
            .enumerate()
            .map_collect(|(i, e)| (i, e.tail, e.head));
        let comp = Comp::new(&nodes, &edges);
        let mut rad: Vec<Radial> = (0..g.iter_nodes().count()).map_collect(|_| Radial::default());
        init_layout(&comp, &mut rad);
        find_center_node(&comp, &mut rad);
        let mut id = |n: &str| g.lookup_node(&[], n).unwrap();
        assert_eq!(rad[id("a")].steps_to_leaf, 0);
        assert_eq!(rad[id("b")].steps_to_leaf, 1);
        assert_eq!(rad[id("c")].steps_to_leaf, 1);
        assert_eq!(rad[id("d")].steps_to_leaf, 0);
        assert_eq!(rad[id("x")].steps_to_leaf, 49);
        assert_eq!(rad[id("y")].steps_to_leaf, 49);
        assert_eq!(rad[id("z")].steps_to_leaf, 49);
    }
}
