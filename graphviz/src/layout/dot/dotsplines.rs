//! `lib/dotgen/dotsplines.c` (2316 lines) — the spline-routing phase
#![allow(
    dead_code,
    reason = "module transcribed from C; unwired shapes kept for parity"
)]
use crate::cgraph::model::{AttrCat, Graph};
use crate::common::iter::IteratorExt as _;
use crate::layout::dot::cluster::mark_lowclusters;
use crate::layout::dot::state::{
    self, BoxF, DOT_ROOT, DotState, EDGETYPE_CURVED, EDGETYPE_LINE, EDGETYPE_NONE, EDGETYPE_ORTHO,
    EDGETYPE_PLINE, EDGETYPE_SPLINE, EdgeIx, FLATORDER, GraphIx, IGNORED, Label, NORMAL, Pt,
    Splines, VIRTUAL, VNodeId, graph_out_edges, members_of,
};
use crate::layout::support::spline_memo::{
    EndpointKey, RoutingKind, SplineLabelMemo, SplineRouteKey, StyleKey,
};
use crate::layout::{DiagLevel, LayoutCtx, LayoutFailure};
use std::cmp::Ordering;
const REGULAREDGE: i32 = 1;
const FLATEDGE: i32 = 2;
const SELFWPEDGE: i32 = 4;
const SELFNPEDGE: i32 = 8;
const EDGETYPEMASK: i32 = 15;
const FWDEDGE: i32 = 16;
const BWDEDGE: i32 = 32;
const MAINGRAPH: i32 = 64;
const AUXGRAPH: i32 = 128;
const GRAPHTYPEMASK: i32 = 192;
const NSUB: usize = 9;
const MINW: f64 = 16.0;
const HALFMINW: f64 = 8.0;
const LBL_SPACE: f64 = 6.0;
const FUDGE: f64 = 4.0;
const SIDE_BOTTOM: i32 = 1 << 0;
const SIDE_TOP: i32 = 1 << 2;
const SIDE_RIGHT: i32 = 1 << 1;
const SIDE_LEFT: i32 = 1 << 3;
const SELF_EDGE_KIND: i32 = 8;
const SPLINES_FUDGE: f64 = 2.0;
#[derive(Clone, Default)]
struct SplineInfoTbl {
    left_bound: f64,
    right_bound: f64,
    splinesep: f64,
    multisep: f64,
    rank_box: Vec<BoxF>,
    nodes: Vec<NodeShape>,
    memo: SplineLabelMemo,
}
#[derive(Clone)]
struct NodeShape {
    poly: Option<crate::common::shape::PolyInfo>,
    record: Option<crate::common::shape::Field>,
    width: f64,
    height: f64,
    outline_width: f64,
    outline_height: f64,
    penwidth: f64,
    flipped: bool,
    rankdir: u8,
    epsf: bool,
}
impl NodeShape {
    fn dims_of(&self, st: &DotState, v: VNodeId) -> crate::common::shape::NodeDims {
        crate::common::shape::NodeDims {
            width: self.width,
            height: self.height,
            outline_width: self.outline_width,
            outline_height: self.outline_height,
            lw: st.node[v].lw,
            rw: st.node[v].rw,
            ht: st.node[v].ht,
            penwidth: self.penwidth,
            flipped: self.flipped,
        }
    }
}
impl SplineInfoTbl {
    fn parts(&self, v: VNodeId) -> ShapeParts<'_> {
        let Some(ns) = self.nodes.get(v) else {
            return ShapeParts::None;
        };
        if let Some(info) = &ns.poly {
            return ShapeParts::Poly(info, ns.rankdir);
        }
        if let Some(root) = &ns.record {
            return ShapeParts::Record(root, ns.penwidth, ns.rankdir);
        }
        if ns.epsf {
            return ShapeParts::Epsf(ns.rankdir);
        }
        ShapeParts::None
    }
}
enum ShapeParts<'a> {
    Poly(&'a crate::common::shape::PolyInfo, u8),
    Record(&'a crate::common::shape::Field, f64, u8),
    Epsf(u8),
    None,
}
#[derive(Clone)]
struct Path {
    start: crate::common::shape::Port,
    end: crate::common::shape::Port,
    boxes: Vec<BoxF>,
    data: Option<EdgeIx>,
}
fn add_box(p: &mut Path, b: BoxF) {
    if b.ll.0 < b.ur.0 && b.ll.1 < b.ur.1 {
        p.boxes.push(b);
    }
}
impl Default for Path {
    fn default() -> Path {
        let zero = crate::common::shape::Port {
            p: (0.0, 0.0),
            theta: 0.0,
            bp: None,
            side: 0,
            clip: false,
            defined: false,
            dyna: false,
            constrained: false,
            order: 0,
            name: None,
        };
        Path {
            start: zero.clone(),
            end: zero,
            boxes: Vec::new(),
            data: None,
        }
    }
}
#[derive(Clone, Debug, Default)]
struct PathEnd {
    nb: BoxF,
    np: Pt,
    sidemask: i32,
    boxes: Vec<BoxF>,
}
fn getmainedge(st: &DotState, e: EdgeIx) -> EdgeIx {
    let mut le = e;
    while let Some(v) = st.edge[le].to_virt {
        le = v;
    }
    while let Some(o) = st.edge[le].to_orig {
        le = o;
    }
    le
}
fn spline_merge(st: &DotState, n: VNodeId) -> bool {
    st.node[n].node_type == VIRTUAL && (st.node[n].inn.len() > 1 || st.node[n].out.len() > 1)
}
fn swap_ends_p(st: &DotState, e: EdgeIx) -> bool {
    let mut e = e;
    while let Some(o) = st.edge[e].to_orig {
        e = o;
    }
    let (hr, tr) = (st.node[st.edge[e].head].rank, st.node[st.edge[e].tail].rank);
    if hr > tr {
        return false;
    }
    if hr < tr {
        return true;
    }
    let (ho, to) = (
        st.node[st.edge[e].head].order,
        st.node[st.edge[e].tail].order,
    );
    !(ho >= to)
}
pub fn portcmp(p0: &crate::common::shape::Port, p1: &crate::common::shape::Port) -> Ordering {
    if !p1.defined {
        return if p0.defined {
            Ordering::Greater
        } else {
            Ordering::Equal
        };
    }
    if !p0.defined {
        return Ordering::Less;
    }
    if p0.p.0 < p1.p.0 {
        return Ordering::Less;
    }
    if p0.p.0 > p1.p.0 {
        return Ordering::Greater;
    }
    if p0.p.1 < p1.p.1 {
        return Ordering::Less;
    }
    if p0.p.1 > p1.p.1 {
        return Ordering::Greater;
    }
    Ordering::Equal
}
fn swap_bezier(b: &mut crate::cgraph::model::Bezier) {
    b.list.reverse();
    std::mem::swap(&mut b.sflag, &mut b.eflag);
    std::mem::swap(&mut b.sp, &mut b.ep);
}
fn swap_spline(s: &mut Splines) {
    s.list.reverse();
    for b in &mut s.list {
        swap_bezier(b);
    }
}
fn edge_normalize(ctx: &mut LayoutCtx, g: &Graph, st: &mut DotState, gi: GraphIx) {
    for n in members_of(st, g, gi) {
        for e in graph_out_edges(st, g, gi, n) {
            if swap_ends_p(st, e)
                && let Some(s) = st.edge[e].spl.as_mut()
            {
                swap_spline(s);
            }
        }
    }
    let _ = ctx;
}
fn reset_rw(st: &mut DotState) {
    for n in 0..st.n_real_nodes {
        if st.node[n].other_list {
            let nd = &mut st.node[n];
            std::mem::swap(&mut nd.rw, &mut nd.mval);
        }
    }
}
fn place_vnlabel(st: &mut DotState, gi: GraphIx, n: VNodeId) {
    if st.node[n].inn.is_empty() {
        return;
    }
    let mut e = st.node[n].out[0];
    while st.edge[e].edge_type != NORMAL {
        e = st.edge[e]
            .to_orig
            .expect("place_vnlabel: chain escapes to no NORMAL edge");
    }
    let dimen = st.edge[e]
        .label
        .as_ref()
        .expect("dotsplines.c:497 ED_label(e)->dimen on a labeled vnode's edge")
        .dimen;
    let width = if st.graph(gi).flip() {
        dimen.1
    } else {
        dimen.0
    };
    let coord = st.node[n].coord;
    let label = st.edge[e]
        .label
        .as_mut()
        .expect("dotsplines.c:499 ED_label(e) on a labeled vnode's edge");
    label.pos = (coord.0 + width / 2.0, coord.1);
    label.set = true;
    if let Some(vn_label) = st.node[n].label.as_mut() {
        vn_label.pos = label.pos;
        vn_label.set = true;
    }
}
fn setflags(st: &mut DotState, e: EdgeIx, hint1: i32, hint2: i32, f3: i32) {
    let f1;
    if hint1 != 0 {
        f1 = hint1;
    } else if st.edge[e].tail == st.edge[e].head {
        if st.edge[e].tail_port.defined || st.edge[e].head_port.defined {
            f1 = SELFWPEDGE;
        } else {
            f1 = SELFNPEDGE;
        }
    } else if st.node[st.edge[e].tail].rank == st.node[st.edge[e].head].rank {
        f1 = FLATEDGE;
    } else {
        f1 = REGULAREDGE;
    }
    let f2 = if hint2 != 0 {
        hint2
    } else if f1 == REGULAREDGE {
        if st.node[st.edge[e].tail].rank < st.node[st.edge[e].head].rank {
            FWDEDGE
        } else {
            BWDEDGE
        }
    } else if f1 == FLATEDGE {
        if st.node[st.edge[e].tail].order < st.node[st.edge[e].head].order {
            FWDEDGE
        } else {
            BWDEDGE
        }
    } else {
        FWDEDGE
    };
    st.edge[e].tree_index = f1 | f2 | f3;
}
fn label_ptr_ne(st: &DotState, e0: EdgeIx, e1: EdgeIx) -> bool {
    match (&st.edge[e0].label, &st.edge[e1].label) {
        (None, None) => false,
        (Some(_), Some(_)) => e0 != e1,
        _ => true,
    }
}
fn label_ptr_cmp(st: &DotState, e0: EdgeIx, e1: EdgeIx) -> Ordering {
    match (&st.edge[e0].label, &st.edge[e1].label) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
        (Some(_), Some(_)) => e0.cmp(&e1),
    }
}
fn edge_cmp_ports(
    st: &DotState,
    e: EdgeIx,
    le: EdgeIx,
) -> (crate::common::shape::Port, crate::common::shape::Port) {
    let chosen = if st.edge[e].tail_port.defined || st.edge[e].head_port.defined {
        e
    } else {
        le
    };
    let (t, h) = (&st.edge[chosen].tail_port, &st.edge[chosen].head_port);
    if st.edge[chosen].tree_index & BWDEDGE != 0 {
        (h.clone(), t.clone())
    } else {
        (t.clone(), h.clone())
    }
}
fn make_fwd_edge(st: &mut DotState, old: EdgeIx) -> EdgeIx {
    let mut info = st.edge[old].clone();
    std::mem::swap(&mut info.tail, &mut info.head);
    std::mem::swap(&mut info.tail_port, &mut info.head_port);
    info.edge_type = VIRTUAL;
    info.to_orig = Some(old);
    let e = st.edge.len();
    st.edge.push(info);
    e
}
fn clone_detached(st: &mut DotState, old: EdgeIx) -> EdgeIx {
    let e = st.edge.len();
    st.edge.push(st.edge[old].clone());
    e
}
fn edgecmp(st: &DotState, e0: EdgeIx, e1: EdgeIx) -> Ordering {
    let mut et0 = st.edge[e0].tree_index & EDGETYPEMASK;
    let mut et1 = st.edge[e1].tree_index & EDGETYPEMASK;
    if et0 < et1 {
        return Ordering::Greater;
    }
    if et0 > et1 {
        return Ordering::Less;
    }
    let le0 = getmainedge(st, e0);
    let le1 = getmainedge(st, e1);
    {
        let rank_diff0 = st.node[st.edge[le0].tail].rank - st.node[st.edge[le0].head].rank;
        let rank_diff1 = st.node[st.edge[le1].tail].rank - st.node[st.edge[le1].head].rank;
        let (v0, v1) = (rank_diff0.abs(), rank_diff1.abs());
        if v0 < v1 {
            return Ordering::Less;
        }
        if v0 > v1 {
            return Ordering::Greater;
        }
    }
    {
        let t0 = st.node[st.edge[le0].tail].coord.0 - st.node[st.edge[le0].head].coord.0;
        let t1 = st.node[st.edge[le1].tail].coord.0 - st.node[st.edge[le1].head].coord.0;
        let (v0, v1) = (t0.abs(), t1.abs());
        if v0 < v1 {
            return Ordering::Less;
        }
        if v0 > v1 {
            return Ordering::Greater;
        }
    }
    match state::agseq(st, le0).cmp(&state::agseq(st, le1)) {
        Ordering::Equal => {}
        other => return other,
    }
    let (ea_tail, ea_head) = edge_cmp_ports(st, e0, le0);
    let (eb_tail, eb_head) = edge_cmp_ports(st, e1, le1);
    let rv = portcmp(&ea_tail, &eb_tail);
    if rv != Ordering::Equal {
        return rv;
    }
    let rv = portcmp(&ea_head, &eb_head);
    if rv != Ordering::Equal {
        return rv;
    }
    et0 = st.edge[e0].tree_index & GRAPHTYPEMASK;
    et1 = st.edge[e1].tree_index & GRAPHTYPEMASK;
    if et0 < et1 {
        return Ordering::Less;
    }
    if et0 > et1 {
        return Ordering::Greater;
    }
    if et0 == FLATEDGE {
        let rv = label_ptr_cmp(st, e0, e1);
        if rv != Ordering::Equal {
            return rv;
        }
    }
    state::agseq(st, e0).cmp(&state::agseq(st, e1))
}
fn set_edge_label_pos(
    _ctx: &mut LayoutCtx,
    st: &mut DotState,
    gi: GraphIx,
) -> Result<(), LayoutFailure> {
    let mut n = st.graph(gi).nlist;
    while let Some(cur) = n {
        n = st.node[cur].next;
        if st.node[cur].node_type == VIRTUAL {
            let mut l: Option<Box<Label>> = None;
            if let Some(fe) = st.node[cur].alg {
                let owner = st.label_owner(fe);
                debug_assert!(
                    st.edge[owner].label.is_some(),
                    "dotsplines.c:208 assert(ED_label(fe))"
                );
                let coord = st.node[cur].coord;
                let label = st.edge[owner]
                    .label
                    .as_mut()
                    .expect("dotsplines.c:208 assert(ED_label(fe))");
                label.pos = coord;
                label.set = true;
                l.clone_from(&st.edge[owner].label);
            } else if st.node[cur].label.is_some() {
                place_vnlabel(st, gi, cur);
                l.clone_from(&st.node[cur].label);
            }
            if let Some(l) = &l {
                update_bb(st, gi, l);
            }
        }
    }
    Ok(())
}
pub fn dot_splines(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    gi: GraphIx,
) -> Result<i32, LayoutFailure> {
    dot_splines_(ctx, g, st, gi, true)
}
fn dot_splines_(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    gi: GraphIx,
    normalize: bool,
) -> Result<i32, LayoutFailure> {
    let et = st.graph(gi).flags & (7 << 1);
    if et == EDGETYPE_NONE {
        return Ok(0);
    }
    if et == EDGETYPE_CURVED {
        reset_rw(st);
        if st.root_has_labels & crate::cgraph::model::has_labels::EDGE_LABEL != 0 {
            ctx.diagnostics.record(
                DiagLevel::Warn,
                "edge labels with splines=curved not supported in dot - use xlabels\n",
            );
        }
    }
    let mut sd = SplineInfoTbl {
        ..SplineInfoTbl::default()
    };
    if et == EDGETYPE_ORTHO {
        reset_rw(st);
        if st.root_has_labels & crate::cgraph::model::has_labels::EDGE_LABEL != 0 {
            set_edge_label_pos(ctx, st, DOT_ROOT)?;
            ctx.diagnostics.record(
                DiagLevel::Warn,
                "Orthogonal edges do not currently handle edge labels. Try using xlabels.\n",
            );
        }
        let mut sd = SplineInfoTbl::default();
        sd.nodes = build_node_shapes(g, st);
        ortho_edges(ctx, g, st, &sd, DOT_ROOT)?;
        place_port_labels(ctx, g, st, DOT_ROOT)?;
        g.layout.state_gvsplines = true;
        st.edge_labels_done = true;
        return Ok(0);
    }
    mark_lowclusters(g, st, gi);
    routesplinesinit(st);
    sd.nodes = build_node_shapes(g, st);
    {
        sd.splinesep = (st.graph(gi).nodesep / 4) as f64;
        sd.multisep = st.graph(gi).nodesep as f64;
        let mut n_nodes: i32 = 0;
        let mut edges: Vec<EdgeIx> = Vec::new();
        for i in st.graph(gi).minrank..=st.graph(gi).maxrank {
            n_nodes += st.graph(gi).rank[i].n;
            if let Some(&n0) = st.graph(gi).rank[i].v.first()
                && n0 != usize::MAX
            {
                sd.left_bound = sd.left_bound.min(st.node[n0].coord.0 - st.node[n0].lw);
            }
            if st.graph(gi).rank[i].n > 0
                && let Some(&nl) = st.graph(gi).rank[i]
                    .v
                    .get(st.graph(gi).rank[i].n as usize - 1)
                && nl != usize::MAX
            {
                sd.right_bound = sd.right_bound.max(st.node[nl].coord.0 + st.node[nl].rw);
            }
            sd.left_bound -= MINW;
            sd.right_bound += MINW;
            for j in 0..st.graph(gi).rank[i].n.max(0) as usize {
                let n = st.graph(gi).rank[i].v[j];
                if let Some(fe) = st.node[n].alg {
                    debug_assert!(
                        st.edge[fe].label.is_some(),
                        "dotsplines.c:295 assert(ED_label(fe))"
                    );
                    let coord = st.node[n].coord;
                    let owner = st.label_owner(fe);
                    let label = st.edge[owner]
                        .label
                        .as_mut()
                        .expect("dotsplines.c:295 assert(ED_label(fe))");
                    label.pos = coord;
                    label.set = true;
                }
                if st.node[n].node_type != NORMAL && !spline_merge(st, n) {
                    continue;
                }
                let outs = st.node[n].out.clone();
                for &e in &outs {
                    if st.edge[e].edge_type == FLATORDER || st.edge[e].edge_type == IGNORED {
                        continue;
                    }
                    setflags(st, e, REGULAREDGE, FWDEDGE, MAINGRAPH);
                    edges.push(e);
                }
                if st.node[n].flat_out_list {
                    let flats = st.node[n].flat_out.clone();
                    for &e in &flats {
                        setflags(st, e, FLATEDGE, 0, AUXGRAPH);
                        edges.push(e);
                    }
                }
                if st.node[n].other_list {
                    if st.node[n].node_type == NORMAL {
                        let nd = &mut st.node[n];
                        std::mem::swap(&mut nd.rw, &mut nd.mval);
                    }
                    let others = st.node[n].other.clone();
                    for &e in &others {
                        setflags(st, e, 0, 0, AUXGRAPH);
                        edges.push(e);
                    }
                }
            }
        }
        crate::common::sort::sort_by(&mut edges, &mut |&a, &b| edgecmp(st, a, b));
        let mut path = Path {
            boxes: Vec::with_capacity(n_nodes.max(0) as usize + 20 * 2 * NSUB),
            ..Path::default()
        };
        sd.rank_box = vec![BoxF::default(); (st.graph(gi).maxrank + 1).max(0) as usize];
        if et == EDGETYPE_LINE {
            let mut n = st.graph(gi).nlist;
            while let Some(cur) = n {
                n = st.node[cur].next;
                if st.node[cur].node_type == VIRTUAL && st.node[cur].label.is_some() {
                    place_vnlabel(st, gi, cur);
                }
            }
        }
        let mut l: usize = 0;
        while l < edges.len() {
            let ind = l;
            let e0 = edges[l];
            l += 1;
            let le0 = getmainedge(st, e0);
            let (ea_tail, ea_head) = edge_cmp_ports(st, e0, le0);
            let mut cnt: usize = 1;
            while l < edges.len() {
                let e1 = edges[l];
                let le1 = getmainedge(st, e1);
                if le0 != le1 {
                    break;
                }
                if st.edge[e0].adjacent {
                    l += 1;
                    cnt += 1;
                    continue;
                }
                let (eb_tail, eb_head) = edge_cmp_ports(st, e1, le1);
                if portcmp(&ea_tail, &eb_tail) != Ordering::Equal {
                    break;
                }
                if portcmp(&ea_head, &eb_head) != Ordering::Equal {
                    break;
                }
                if (st.edge[e0].tree_index & EDGETYPEMASK) == FLATEDGE && label_ptr_ne(st, e0, e1) {
                    break;
                }
                if st.edge[edges[l]].tree_index & MAINGRAPH != 0 {
                    break;
                }
                l += 1;
                cnt += 1;
            }
            if et == EDGETYPE_CURVED {
                let mut edgelist: Vec<EdgeIx> = Vec::with_capacity(cnt);
                edgelist.push(getmainedge(st, edges[ind]));
                for k in 1..cnt {
                    edgelist.push(edges[ind + k]);
                }
                make_straight_edges(ctx, g, st, &sd, gi, &edgelist, et)?;
            } else if st.edge[e0].tail == st.edge[e0].head {
                let n = st.edge[e0].tail;
                let r = st.node[n].rank;
                let minr = st.graph(gi).minrank;
                let maxr = st.graph(gi).maxrank;
                let row_first = |rr: i32| -> Option<VNodeId> {
                    if rr < minr || rr > maxr {
                        return None;
                    }
                    let v = st.graph(gi).rank[rr].v.first().copied();
                    v.filter(|&x| x != usize::MAX)
                };
                let up = row_first(r - 1);
                let down = row_first(r + 1);
                let sizey;
                if r == maxr || down.is_none() {
                    if r > 0
                        && let Some(up) = up
                    {
                        sizey = st.node[up].coord.1 - st.node[n].coord.1;
                    } else {
                        sizey = st.node[n].ht;
                    }
                } else if r == minr || up.is_none() {
                    let down = down.expect("down checked above");
                    sizey = st.node[n].coord.1 - st.node[down].coord.1;
                } else {
                    let up = up.expect("up checked above");
                    let down = down.expect("down checked above");
                    let upy = st.node[up].coord.1 - st.node[n].coord.1;
                    let dwny = st.node[n].coord.1 - st.node[down].coord.1;
                    sizey = upy.min(dwny);
                }
                make_self_edge(
                    ctx,
                    g,
                    st,
                    &sd,
                    gi,
                    &edges[ind..ind + cnt],
                    sd.multisep,
                    sizey / 2.0,
                )?;
                for b in 0..cnt {
                    let e = edges[ind + b];
                    if let Some(l) = st.edge[e].label.clone() {
                        update_bb(st, gi, &l);
                    }
                }
            } else if st.node[st.edge[e0].tail].rank == st.node[st.edge[e0].head].rank {
                let rc = make_flat_edge(
                    ctx,
                    g,
                    st,
                    gi,
                    &mut sd,
                    &mut path,
                    &edges[ind..ind + cnt],
                    et,
                )?;
                if rc != 0 {
                    return Ok(rc);
                }
            } else {
                make_regular_edge(
                    ctx,
                    g,
                    st,
                    gi,
                    &mut sd,
                    &mut path,
                    &edges[ind..ind + cnt],
                    et,
                )?;
            }
        }
        let mut n = st.graph(gi).nlist;
        while let Some(cur) = n {
            n = st.node[cur].next;
            if st.node[cur].node_type == VIRTUAL && st.node[cur].label.is_some() {
                place_vnlabel(st, gi, cur);
                let l = match st.node_label_owner(cur) {
                    Some(owner) => st.edge[owner].label.clone(),
                    None => st.node[cur].label.clone(),
                };
                if let Some(l) = l {
                    update_bb(st, gi, &l);
                }
            }
        }
        if normalize {
            edge_normalize(ctx, g, st, gi);
        }
        place_port_labels(ctx, g, st, gi)?;
        if et != EDGETYPE_CURVED {
            routesplinesterm(st);
        }
        g.layout.state_gvsplines = true;
        st.edge_labels_done = true;
        Ok(0)
    }
}
fn build_node_shapes(g: &Graph, st: &DotState) -> Vec<NodeShape> {
    let rankdir = st.graph(DOT_ROOT).rankdir;
    let flipped = st.graph(DOT_ROOT).flip();
    let mut out = Vec::with_capacity(st.n_real_nodes);
    for id in 0..st.n_real_nodes {
        let lw = st.node[id].lw;
        let rw = st.node[id].rw;
        let ht = st.node[id].ht;
        let penwidth = crate::common::shape::text::late_double_node(
            g,
            id,
            "penwidth",
            crate::common::shape::DEFAULT_NODE_PENWIDTH,
            0.0,
        );
        let shape_name = crate::common::shape::text::late_nnstring_node(g, id, "shape", "ellipse");
        let _ = (lw, rw, ht);
        let ns = match crate::common::shape::bind_shape(&shape_name) {
            None => {
                let root = st.node[id].shape_field.clone().unwrap_or_default();
                NodeShape {
                    poly: None,
                    record: Some(root),
                    width: 0.0,
                    height: 0.0,
                    outline_width: 0.0,
                    outline_height: 0.0,
                    penwidth,
                    flipped,
                    rankdir,
                    epsf: false,
                }
            }
            Some(crate::common::shape::ShapeBind::GeometryOnly("point", _t, _d)) => {
                let info = crate::common::shape::point_init(g, id);
                NodeShape {
                    width: info.final_width,
                    height: info.final_height,
                    outline_width: info.outline.0 / crate::common::shape::POINTS_PER_INCH,
                    outline_height: info.outline.1 / crate::common::shape::POINTS_PER_INCH,
                    penwidth,
                    flipped,
                    rankdir,
                    epsf: false,
                    poly: Some(info),
                    record: None,
                }
            }
            Some(crate::common::shape::ShapeBind::GeometryOnly(_name, template, desc)) => {
                let label = st.node[id].label.clone().unwrap_or_default();
                let width = crate::common::shape::text::late_double_node(
                    g,
                    id,
                    "width",
                    crate::common::shape::DEFAULT_NODE_WIDTH,
                    crate::common::shape::MIN_NODE_WIDTH,
                );
                let height = crate::common::shape::text::late_double_node(
                    g,
                    id,
                    "height",
                    crate::common::shape::DEFAULT_NODE_HEIGHT,
                    crate::common::shape::MIN_NODE_HEIGHT,
                );
                let (info, _space) = crate::common::shape::poly_init_desc_quiet(
                    g, id, &template, desc, &label, width, height,
                );
                NodeShape {
                    width: info.final_width,
                    height: info.final_height,
                    outline_width: info.outline.0 / crate::common::shape::POINTS_PER_INCH,
                    outline_height: info.outline.1 / crate::common::shape::POINTS_PER_INCH,
                    penwidth,
                    flipped,
                    rankdir,
                    epsf: false,
                    poly: Some(info),
                    record: None,
                }
            }
            Some(crate::common::shape::ShapeBind::Matched(_bound, template)) => {
                let label = st.node[id].label.clone().unwrap_or_default();
                let width = crate::common::shape::text::late_double_node(
                    g,
                    id,
                    "width",
                    crate::common::shape::DEFAULT_NODE_WIDTH,
                    crate::common::shape::MIN_NODE_WIDTH,
                );
                let height = crate::common::shape::text::late_double_node(
                    g,
                    id,
                    "height",
                    crate::common::shape::DEFAULT_NODE_HEIGHT,
                    crate::common::shape::MIN_NODE_HEIGHT,
                );
                let (info, _space) =
                    crate::common::shape::poly_init_quiet(g, id, &template, &label, width, height);
                NodeShape {
                    width: info.final_width,
                    height: info.final_height,
                    outline_width: info.outline.0 / crate::common::shape::POINTS_PER_INCH,
                    outline_height: info.outline.1 / crate::common::shape::POINTS_PER_INCH,
                    penwidth,
                    flipped,
                    rankdir,
                    epsf: false,
                    poly: Some(info),
                    record: None,
                }
            }
            Some(crate::common::shape::ShapeBind::Epsf) => {
                let width = crate::common::shape::text::late_double_node(
                    g,
                    id,
                    "width",
                    crate::common::shape::DEFAULT_NODE_WIDTH,
                    crate::common::shape::MIN_NODE_WIDTH,
                );
                let height = crate::common::shape::text::late_double_node(
                    g,
                    id,
                    "height",
                    crate::common::shape::DEFAULT_NODE_HEIGHT,
                    crate::common::shape::MIN_NODE_HEIGHT,
                );
                let (w, h) = crate::common::epsf::quiet(g, id)
                    .map(|(_, (w, h))| (w / 72.0, h / 72.0))
                    .unwrap_or((width, height));
                NodeShape {
                    poly: None,
                    record: None,
                    width: w,
                    height: h,
                    outline_width: 0.0,
                    outline_height: 0.0,
                    penwidth,
                    flipped,
                    rankdir,
                    epsf: true,
                }
            }
            Some(crate::common::shape::ShapeBind::Unknown) => {
                let template = crate::common::shape::bind_box_template();
                let label = st.node[id].label.clone().unwrap_or_default();
                let width = crate::common::shape::text::late_double_node(
                    g,
                    id,
                    "width",
                    crate::common::shape::DEFAULT_NODE_WIDTH,
                    crate::common::shape::MIN_NODE_WIDTH,
                );
                let height = crate::common::shape::text::late_double_node(
                    g,
                    id,
                    "height",
                    crate::common::shape::DEFAULT_NODE_HEIGHT,
                    crate::common::shape::MIN_NODE_HEIGHT,
                );
                let (info, _space) =
                    crate::common::shape::poly_init_quiet(g, id, &template, &label, width, height);
                NodeShape {
                    width: info.final_width,
                    height: info.final_height,
                    outline_width: info.outline.0 / crate::common::shape::POINTS_PER_INCH,
                    outline_height: info.outline.1 / crate::common::shape::POINTS_PER_INCH,
                    penwidth,
                    flipped,
                    rankdir,
                    epsf: false,
                    poly: Some(info),
                    record: None,
                }
            }
        };
        out.push(ns);
    }
    out
}
fn routesplinesinit(st: &mut DotState) {
    crate::layout::support::routespl::routesplinesinit(st);
}
fn routesplinesterm(st: &mut DotState) {
    crate::layout::support::routespl::routesplinesterm(st);
}
fn route_splines(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    p: &mut Path,
    spline: bool,
) -> Vec<Pt> {
    let data = p.data;
    let mut start = p.start.clone();
    let mut end = p.end.clone();
    let mut boxes = std::mem::take(&mut p.boxes);
    let ps = if spline {
        crate::layout::support::routespl::routesplines(
            ctx, st, g, &mut start, &mut end, &mut boxes, data,
        )
    } else {
        crate::layout::support::routespl::routepolylines(
            ctx, st, g, &mut start, &mut end, &mut boxes, data,
        )
    };
    let _ = gi;
    p.start = start;
    p.end = end;
    p.boxes = boxes;
    ps
}
fn conc_slope(st: &DotState, n: VNodeId) -> f64 {
    let mut s_in = 0.0f64;
    let mut s_out = 0.0f64;
    let mut cnt_in = 0usize;
    while cnt_in < st.node[n].inn.len() {
        let e = st.node[n].inn[cnt_in];
        s_in += st.node[st.edge[e].tail].coord.0;
        cnt_in += 1;
    }
    let mut cnt_out = 0usize;
    while cnt_out < st.node[n].out.len() {
        let e = st.node[n].out[cnt_out];
        s_out += st.node[st.edge[e].head].coord.0;
        cnt_out += 1;
    }
    let m_in = if cnt_in > 0 {
        let x1 = st.node[n].coord.0 - s_in / cnt_in as f64;
        let y1 = st.node[n].coord.1 - st.node[st.edge[st.node[n].inn[0]].tail].coord.1;
        y1.atan2(x1)
    } else {
        st.node[n].coord.1.atan2(st.node[n].coord.0)
    };
    let m_out = if cnt_out > 0 {
        let x2 = s_out / cnt_out as f64 - st.node[n].coord.0;
        let y2 = st.node[st.edge[st.node[n].out[0]].head].coord.1 - st.node[n].coord.1;
        y2.atan2(x2)
    } else {
        (-st.node[n].coord.1).atan2(-st.node[n].coord.0)
    };
    (m_in + m_out) / 2.0
}
fn pbox_fn(
    st: &DotState,
    g: &Graph,
    n: VNodeId,
    prt: &crate::common::shape::Port,
    side: i32,
    rv: &mut Vec<BoxF>,
) -> i32 {
    if n >= st.n_real_nodes {
        return 0;
    }
    let name = crate::common::shape::text::late_nnstring_node(g, n, "shape", "ellipse");
    match crate::common::shape::bind_shape(&name) {
        None => record_path(st, g, n, prt, side, rv),
        _ => 0,
    }
}
fn record_path(
    st: &DotState,
    g: &Graph,
    n: VNodeId,
    prt: &crate::common::shape::Port,
    side: i32,
    rv: &mut Vec<BoxF>,
) -> i32 {
    if !prt.defined {
        return 0;
    }
    let p = prt.p;
    let info = st.node[n]
        .shape_field
        .as_ref()
        .expect("record_path: ND_shape_info(n) for a record node");
    let flip = st.graph(DOT_ROOT).flip();
    for fld in info.fld.iter().take(info.n_flds) {
        let (ls, rs) = if !flip {
            (fld.b.0.0, fld.b.1.0)
        } else {
            (fld.b.0.1, fld.b.1.1)
        };
        if between(ls, p.0, rs) {
            if flip {
                let fb = BoxF {
                    ll: fld.b.0,
                    ur: fld.b.1,
                };
                let b = flip_rec_boxf(fb, st.node[n].coord);
                if rv.is_empty() {
                    rv.push(b);
                } else {
                    rv[0] = b;
                }
            } else {
                let mut b = BoxF::default();
                b.ll.0 = st.node[n].coord.0 + ls;
                b.ll.1 = st.node[n].coord.1 - (st.node[n].ht / 2.0);
                b.ur.0 = st.node[n].coord.0 + rs;
                if rv.is_empty() {
                    rv.push(b);
                } else {
                    rv[0] = b;
                }
            }
            if let Some(b) = rv.last_mut() {
                b.ur.1 = st.node[n].coord.1 + (st.node[n].ht / 2.0);
            }
            return side;
        }
    }
    let _ = g;
    side
}
fn between_ls_rs(a: f64, x: f64, b: f64) -> bool {
    a <= x && x <= b
}
fn flip_rec_boxf(b: BoxF, p: Pt) -> BoxF {
    BoxF {
        ll: (b.ll.1 + p.0, b.ll.0 + p.1),
        ur: (b.ur.1 + p.0, b.ur.0 + p.1),
    }
}
fn beginpath(
    _ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    p: &mut Path,
    e: EdgeIx,
    et: i32,
    endp: &mut PathEnd,
    merge: bool,
) -> Result<(), LayoutFailure> {
    let n = st.edge[e].tail;
    if st.edge[e].tail_port.dyna {
        let coord = st.node[n].coord;
        let other = st.node[st.edge[e].head].coord;
        let node_box = (
            (-st.node[n].lw, -st.node[n].ht / 2.0),
            (st.node[n].lw, st.node[n].ht / 2.0),
        );
        let old = st.edge[e].tail_port.clone();
        let rd = st.graph(DOT_ROOT).rankdir;
        st.edge[e].tail_port = crate::common::shape::resolve_port(&old, coord, other, node_box, rd);
    }
    let coord = st.node[n].coord;
    p.start.p = (
        coord.0 + st.edge[e].tail_port.p.0,
        coord.1 + st.edge[e].tail_port.p.1,
    );
    if merge {
        p.start.theta = conc_slope(st, st.edge[e].tail);
        p.start.constrained = true;
    } else if st.edge[e].tail_port.constrained {
        p.start.theta = st.edge[e].tail_port.theta;
        p.start.constrained = true;
    } else {
        p.start.constrained = false;
    }
    p.boxes.clear();
    p.data = Some(e);
    endp.np = p.start.p;
    let side_ = st.edge[e].tail_port.side;
    if et == REGULAREDGE && st.node[n].node_type == NORMAL && side_ != 0 {
        let side = side_ as i32;
        let mut b0;
        let mut b = endp.nb;
        if side & SIDE_TOP != 0 {
            endp.sidemask = SIDE_TOP;
            if p.start.p.0 < coord.0 {
                b0 = b;
                b0.ll.0 = b.ll.0 - 1.0;
                b0.ll.1 = p.start.p.1;
                b0.ur.0 = b.ur.0;
                b0.ur.1 = coord.1 + st.node[n].ht / 2.0 + (st.graph(DOT_ROOT).ranksep / 2) as f64;
                b.ur.0 = coord.0 - st.node[n].lw - (SPLINES_FUDGE - 2.0);
                b.ur.1 = b0.ll.1;
                b.ll.1 = coord.1 - st.node[n].ht / 2.0;
                b.ll.0 -= 1.0;
                endp.boxes.clear();
                endp.boxes.push(b0);
                endp.boxes.push(b);
            } else {
                b0 = b;
                b0.ll.0 = b.ll.0;
                b0.ll.1 = p.start.p.1;
                b0.ur.0 = b.ur.0 + 1.0;
                b0.ur.1 = coord.1 + st.node[n].ht / 2.0 + (st.graph(DOT_ROOT).ranksep / 2) as f64;
                b.ll.0 = coord.0 + st.node[n].rw + (SPLINES_FUDGE - 2.0);
                b.ur.1 = b0.ll.1;
                b.ll.1 = coord.1 - st.node[n].ht / 2.0;
                b.ur.0 += 1.0;
                endp.boxes.clear();
                endp.boxes.push(b0);
                endp.boxes.push(b);
            }
            p.start.p.1 += 1.0;
        } else if side & SIDE_BOTTOM != 0 {
            endp.sidemask = SIDE_BOTTOM;
            b.ur.1 = b.ur.1.max(p.start.p.1);
            endp.boxes.clear();
            endp.boxes.push(b);
            p.start.p.1 -= 1.0;
        } else if side & SIDE_LEFT != 0 {
            endp.sidemask = SIDE_LEFT;
            b.ur.0 = p.start.p.0;
            b.ll.1 = coord.1 - st.node[n].ht / 2.0;
            b.ur.1 = p.start.p.1;
            endp.boxes.clear();
            endp.boxes.push(b);
            p.start.p.0 -= 1.0;
        } else {
            endp.sidemask = SIDE_RIGHT;
            b.ll.0 = p.start.p.0;
            b.ll.1 = coord.1 - st.node[n].ht / 2.0;
            b.ur.1 = p.start.p.1;
            endp.boxes.clear();
            endp.boxes.push(b);
            p.start.p.0 += 1.0;
        }
        let mut orig = e;
        while st.edge[orig].to_orig.is_some() && st.edge[orig].edge_type != NORMAL {
            orig = st.edge[orig].to_orig.expect("to_orig checked");
        }
        if n == st.edge[orig].tail {
            st.edge[orig].tail_port.clip = false;
        } else {
            st.edge[orig].head_port.clip = false;
        }
        return Ok(());
    }
    if et == FLATEDGE && st.edge[e].tail_port.side != 0 {
        let side = st.edge[e].tail_port.side as i32;
        let mut b0;
        let mut b = endp.nb;
        if side & SIDE_TOP != 0 {
            b.ll.1 = b.ll.1.min(p.start.p.1);
            endp.boxes.clear();
            endp.boxes.push(b);
            p.start.p.1 += 1.0;
        } else if side & SIDE_BOTTOM != 0 {
            if endp.sidemask == SIDE_TOP {
                b0 = BoxF::default();
                b0.ur.1 = coord.1 - st.node[n].ht / 2.0;
                b0.ur.0 = b.ur.0 + 1.0;
                b0.ll.0 = p.start.p.0;
                b0.ll.1 = b0.ur.1 - (st.graph(DOT_ROOT).ranksep / 2) as f64;
                b.ll.0 = coord.0 + st.node[n].rw + (SPLINES_FUDGE - 2.0);
                b.ll.1 = b0.ur.1;
                b.ur.1 = coord.1 + st.node[n].ht / 2.0;
                b.ur.0 += 1.0;
                endp.boxes.clear();
                endp.boxes.push(b0);
                endp.boxes.push(b);
            } else {
                b.ur.1 = b.ur.1.max(p.start.p.1);
                endp.boxes.clear();
                endp.boxes.push(b);
            }
            p.start.p.1 -= 1.0;
        } else if side & SIDE_LEFT != 0 {
            b.ur.0 = p.start.p.0 + 1.0;
            if endp.sidemask == SIDE_TOP {
                b.ur.1 = coord.1 + st.node[n].ht / 2.0;
                b.ll.1 = p.start.p.1 - 1.0;
            } else {
                b.ll.1 = coord.1 - st.node[n].ht / 2.0;
                b.ur.1 = p.start.p.1 + 1.0;
            }
            endp.boxes.clear();
            endp.boxes.push(b);
            p.start.p.0 -= 1.0;
        } else {
            b.ll.0 = p.start.p.0;
            if endp.sidemask == SIDE_TOP {
                b.ur.1 = coord.1 + st.node[n].ht / 2.0;
                b.ll.1 = p.start.p.1;
            } else {
                b.ll.1 = coord.1 - st.node[n].ht / 2.0;
                b.ur.1 = p.start.p.1 + 1.0;
            }
            endp.boxes.clear();
            endp.boxes.push(b);
            p.start.p.0 += 1.0;
        }
        let mut orig = e;
        while st.edge[orig].to_orig.is_some() && st.edge[orig].edge_type != NORMAL {
            orig = st.edge[orig].to_orig.expect("to_orig checked");
        }
        if n == st.edge[orig].tail {
            st.edge[orig].tail_port.clip = false;
        } else {
            st.edge[orig].head_port.clip = false;
        }
        endp.sidemask = side;
        return Ok(());
    }
    let side = if et == REGULAREDGE {
        SIDE_BOTTOM
    } else {
        endp.sidemask
    };
    let mask = pbox_fn(
        st,
        g,
        n,
        &st.edge[e].tail_port.clone(),
        side,
        &mut endp.boxes,
    );
    if mask != 0 {
        endp.sidemask = mask;
    } else {
        endp.boxes.clear();
        endp.boxes.push(endp.nb);
        match et {
            SELF_EDGE_KIND => {
                panic!("splines.c:554 assert(0): beginpath on a self edge");
            }
            FLATEDGE => {
                if endp.sidemask == SIDE_TOP {
                    endp.boxes[0].ll.1 = p.start.p.1;
                } else {
                    endp.boxes[0].ur.1 = p.start.p.1;
                }
            }
            REGULAREDGE => {
                endp.boxes[0].ur.1 = p.start.p.1;
                endp.sidemask = SIDE_BOTTOM;
                p.start.p.1 -= 1.0;
            }
            _ => {}
        }
    }
    let _ = gi;
    Ok(())
}
fn endpath(
    _ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    p: &mut Path,
    e: EdgeIx,
    et: i32,
    endp: &mut PathEnd,
    merge: bool,
) -> Result<(), LayoutFailure> {
    let n = st.edge[e].head;
    if st.edge[e].head_port.dyna {
        let coord = st.node[n].coord;
        let other = st.node[st.edge[e].tail].coord;
        let node_box = (
            (-st.node[n].lw, -st.node[n].ht / 2.0),
            (st.node[n].lw, st.node[n].ht / 2.0),
        );
        let old = st.edge[e].head_port.clone();
        let rd = st.graph(DOT_ROOT).rankdir;
        st.edge[e].head_port = crate::common::shape::resolve_port(&old, coord, other, node_box, rd);
    }
    let coord = st.node[n].coord;
    p.end.p = (
        coord.0 + st.edge[e].head_port.p.0,
        coord.1 + st.edge[e].head_port.p.1,
    );
    if merge {
        p.end.theta = conc_slope(st, st.edge[e].head) + std::f64::consts::PI;
        debug_assert!(
            p.end.theta < 2.0 * std::f64::consts::PI,
            "splines.c:591 assert(P->end.theta < 2 * M_PI)"
        );
        p.end.constrained = true;
    } else if st.edge[e].head_port.constrained {
        p.end.theta = st.edge[e].head_port.theta;
        p.end.constrained = true;
    } else {
        p.end.constrained = false;
    }
    endp.np = p.end.p;
    let side_ = st.edge[e].head_port.side;
    if et == REGULAREDGE && st.node[n].node_type == NORMAL && side_ != 0 {
        let side = side_ as i32;
        let mut b0;
        let mut b = endp.nb;
        if side & SIDE_TOP != 0 {
            endp.sidemask = SIDE_TOP;
            b.ll.1 = b.ll.1.min(p.end.p.1);
            endp.boxes.clear();
            endp.boxes.push(b);
            p.end.p.1 += 1.0;
        } else if side & SIDE_BOTTOM != 0 {
            endp.sidemask = SIDE_BOTTOM;
            if p.end.p.0 < coord.0 {
                b0 = b;
                b0.ll.0 = b.ll.0 - 1.0;
                b0.ur.1 = p.end.p.1;
                b0.ur.0 = b.ur.0;
                b0.ll.1 = coord.1 - st.node[n].ht / 2.0 - (st.graph(DOT_ROOT).ranksep / 2) as f64;
                b.ur.0 = coord.0 - st.node[n].lw - (SPLINES_FUDGE - 2.0);
                b.ll.1 = b0.ur.1;
                b.ur.1 = coord.1 + st.node[n].ht / 2.0;
                b.ll.0 -= 1.0;
                endp.boxes.clear();
                endp.boxes.push(b0);
                endp.boxes.push(b);
            } else {
                b0 = b;
                b0.ll.0 = b.ll.0;
                b0.ur.1 = p.end.p.1;
                b0.ur.0 = b.ur.0 + 1.0;
                b0.ll.1 = coord.1 - st.node[n].ht / 2.0 - (st.graph(DOT_ROOT).ranksep / 2) as f64;
                b.ll.0 = coord.0 + st.node[n].rw + (SPLINES_FUDGE - 2.0);
                b.ll.1 = b0.ur.1;
                b.ur.1 = coord.1 + st.node[n].ht / 2.0;
                b.ur.0 += 1.0;
                endp.boxes.clear();
                endp.boxes.push(b0);
                endp.boxes.push(b);
            }
            p.end.p.1 -= 1.0;
        } else if side & SIDE_LEFT != 0 {
            endp.sidemask = SIDE_LEFT;
            b.ur.0 = p.end.p.0;
            b.ur.1 = coord.1 + st.node[n].ht / 2.0;
            b.ll.1 = p.end.p.1;
            endp.boxes.clear();
            endp.boxes.push(b);
            p.end.p.0 -= 1.0;
        } else {
            endp.sidemask = SIDE_RIGHT;
            b.ll.0 = p.end.p.0;
            b.ur.1 = coord.1 + st.node[n].ht / 2.0;
            b.ll.1 = p.end.p.1;
            endp.boxes.clear();
            endp.boxes.push(b);
            p.end.p.0 += 1.0;
        }
        let mut orig = e;
        while st.edge[orig].to_orig.is_some() && st.edge[orig].edge_type != NORMAL {
            orig = st.edge[orig].to_orig.expect("to_orig checked");
        }
        if n == st.edge[orig].head {
            st.edge[orig].head_port.clip = false;
        } else {
            st.edge[orig].tail_port.clip = false;
        }
        endp.sidemask = side;
        return Ok(());
    }
    if et == FLATEDGE && st.edge[e].head_port.side != 0 {
        let side = st.edge[e].head_port.side as i32;
        let mut b0;
        let mut b = endp.nb;
        if side & SIDE_TOP != 0 {
            b.ll.1 = b.ll.1.min(p.end.p.1);
            endp.boxes.clear();
            endp.boxes.push(b);
            p.end.p.1 += 1.0;
        } else if side & SIDE_BOTTOM != 0 {
            if endp.sidemask == SIDE_TOP {
                b0 = b;
                b0.ll.0 = b.ll.0 - 1.0;
                b0.ur.1 = coord.1 - st.node[n].ht / 2.0;
                b0.ur.0 = p.end.p.0;
                b0.ll.1 = b0.ur.1 - (st.graph(DOT_ROOT).ranksep / 2) as f64;
                b.ur.0 = coord.0 - st.node[n].lw - 2.0;
                b.ll.1 = b0.ur.1;
                b.ur.1 = coord.1 + st.node[n].ht / 2.0;
                b.ll.0 -= 1.0;
                endp.boxes.clear();
                endp.boxes.push(b0);
                endp.boxes.push(b);
            } else {
                b.ur.1 = b.ur.1.max(p.start.p.1);
                endp.boxes.clear();
                endp.boxes.push(b);
            }
            p.end.p.1 -= 1.0;
        } else if side & SIDE_LEFT != 0 {
            b.ur.0 = p.end.p.0 + 1.0;
            if endp.sidemask == SIDE_TOP {
                b.ur.1 = coord.1 + st.node[n].ht / 2.0;
                b.ll.1 = p.end.p.1 - 1.0;
            } else {
                b.ll.1 = coord.1 - st.node[n].ht / 2.0;
                b.ur.1 = p.end.p.1 + 1.0;
            }
            endp.boxes.clear();
            endp.boxes.push(b);
            p.end.p.0 -= 1.0;
        } else {
            b.ll.0 = p.end.p.0 - 1.0;
            if endp.sidemask == SIDE_TOP {
                b.ur.1 = coord.1 + st.node[n].ht / 2.0;
                b.ll.1 = p.end.p.1 - 1.0;
            } else {
                b.ll.1 = coord.1 - st.node[n].ht / 2.0;
                b.ur.1 = p.end.p.1;
            }
            endp.boxes.clear();
            endp.boxes.push(b);
            p.end.p.0 += 1.0;
        }
        let mut orig = e;
        while st.edge[orig].to_orig.is_some() && st.edge[orig].edge_type != NORMAL {
            orig = st.edge[orig].to_orig.expect("to_orig checked");
        }
        if n == st.edge[orig].head {
            st.edge[orig].head_port.clip = false;
        } else {
            st.edge[orig].tail_port.clip = false;
        }
        endp.sidemask = side;
        return Ok(());
    }
    let side = if et == REGULAREDGE {
        SIDE_TOP
    } else {
        endp.sidemask
    };
    let mask = pbox_fn(
        st,
        g,
        n,
        &st.edge[e].head_port.clone(),
        side,
        &mut endp.boxes,
    );
    if mask != 0 {
        endp.sidemask = mask;
    } else {
        endp.boxes.clear();
        endp.boxes.push(endp.nb);
        match et {
            SELF_EDGE_KIND => {
                panic!("splines.c:752 assert(0): endpath on a self edge");
            }
            FLATEDGE => {
                if endp.sidemask == SIDE_TOP {
                    endp.boxes[0].ll.1 = p.end.p.1;
                } else {
                    endp.boxes[0].ur.1 = p.end.p.1;
                }
            }
            REGULAREDGE => {
                endp.boxes[0].ll.1 = p.end.p.1;
                endp.sidemask = SIDE_TOP;
                p.end.p.1 += 1.0;
            }
            _ => {}
        }
    }
    let _ = gi;
    Ok(())
}
fn clip_and_install(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    sp: &SplineInfoTbl,
    gi: GraphIx,
    fe: EdgeIx,
    hn: VNodeId,
    ps: &[Pt],
) -> Result<(), LayoutFailure> {
    clip_and_install_impl(ctx, g, st, sp, gi, fe, hn, ps, false, false)
}
fn clip_and_install_ortho(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    sp: &SplineInfoTbl,
    gi: GraphIx,
    fe: EdgeIx,
    hn: VNodeId,
    ps: &[Pt],
) -> Result<(), LayoutFailure> {
    clip_and_install_impl(ctx, g, st, sp, gi, fe, hn, ps, true, true)
}
fn clip_and_install_impl(
    _ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    sp: &SplineInfoTbl,
    gi: GraphIx,
    fe: EdgeIx,
    hn: VNodeId,
    ps: &[Pt],
    is_ortho: bool,
    ignore_swap: bool,
) -> Result<(), LayoutFailure> {
    let tn = st.edge[fe].tail;
    let bb_is_root = st.is_main_root(gi);
    let mut orig = fe;
    while st.edge[orig].to_orig.is_some() && st.edge[orig].edge_type != NORMAL {
        orig = st.edge[orig].to_orig.expect("to_orig checked");
    }
    debug_assert!(
        orig < st.n_real_edges,
        "clip_and_install: the NORMAL orig is a root edge"
    );
    let (mut tn, mut hn) = (tn, hn);
    if !ignore_swap && st.node[tn].rank == st.node[hn].rank && st.node[tn].order > st.node[hn].order
    {
        std::mem::swap(&mut tn, &mut hn);
    }
    let reversed = tn != st.edge[orig].tail;
    let tail_port = if !reversed {
        st.edge[orig].tail_port.clone()
    } else {
        st.edge[orig].head_port.clone()
    };
    let head_port = if !reversed {
        st.edge[orig].head_port.clone()
    } else {
        st.edge[orig].tail_port.clone()
    };
    let (mut sflag, mut eflag) = arrow_flags_of(g, st, orig);
    if spline_merge(st, hn) {
        eflag = 0;
    }
    if spline_merge(st, st.edge[fe].tail) {
        sflag = 0;
    }
    if !ignore_swap && swap_ends_p(st, orig) {
        std::mem::swap(&mut sflag, &mut eflag);
    }
    let tail_shape;
    let head_shape;
    let tdims;
    let hdims;
    match sp.parts(tn) {
        ShapeParts::Poly(info, rd) => {
            tdims = sp.nodes[tn].dims_of(st, tn);
            tail_shape = crate::common::spline::EndShape::Poly(info, &tdims, rd);
        }
        ShapeParts::Record(root, pw, rd) => {
            tail_shape = crate::common::spline::EndShape::Record(root, pw, rd);
        }
        ShapeParts::Epsf(rd) => {
            tdims = sp.nodes[tn].dims_of(st, tn);
            tail_shape = crate::common::spline::EndShape::Epsf(&tdims, rd);
        }
        ShapeParts::None => {
            tail_shape = crate::common::spline::EndShape::None;
        }
    }
    match sp.parts(hn) {
        ShapeParts::Poly(info, rd) => {
            hdims = sp.nodes[hn].dims_of(st, hn);
            head_shape = crate::common::spline::EndShape::Poly(info, &hdims, rd);
        }
        ShapeParts::Record(root, pw, rd) => {
            head_shape = crate::common::spline::EndShape::Record(root, pw, rd);
        }
        ShapeParts::Epsf(rd) => {
            hdims = sp.nodes[hn].dims_of(st, hn);
            head_shape = crate::common::spline::EndShape::Epsf(&hdims, rd);
        }
        ShapeParts::None => {
            head_shape = crate::common::spline::EndShape::None;
        }
    }
    let tail_coord = st.node[tn].coord;
    let head_coord = st.node[hn].coord;
    let penwidth = crate::layout::dot::compound::late_double_edge(g, orig, "penwidth", 1.0, 0.0);
    let arrowsize = crate::layout::dot::compound::late_double_edge(g, orig, "arrowsize", 1.0, 0.0);
    let mut bb = if bb_is_root {
        st.graph(gi).bb
    } else {
        st.main_root_bb
    };
    let bez = crate::common::spline::clip_and_install(
        ps,
        &tail_shape,
        &head_shape,
        tail_coord,
        head_coord,
        &tail_port,
        &head_port,
        sflag,
        eflag,
        penwidth,
        penwidth,
        arrowsize,
        arrowsize,
        &mut bb,
        is_ortho,
    );
    if bb_is_root {
        st.graph_mut(gi).bb = bb;
    } else {
        st.main_root_bb = bb;
    }
    let newspl = new_spline(st, fe, ps.len());
    newspl.list = bez.list;
    newspl.sflag = bez.sflag;
    newspl.eflag = bez.eflag;
    newspl.sp = bez.sp;
    newspl.ep = bez.ep;
    Ok(())
}
#[derive(Clone, Copy)]
struct StProbe(VNodeId);
fn st_rank_probe(v: VNodeId) -> StProbe {
    StProbe(v)
}
fn arrow_flags_of(g: &Graph, st: &DotState, e: EdgeIx) -> (u32, u32) {
    let ((mut sflag, mut eflag), arrow_warn) = crate::common::spline::arrow_flags_warned(
        g.kind() == crate::cgraph::model::GraphKind::Digraph,
        g.edges[e].attrs.get("dir").filter(|v| !v.is_empty()),
        g.edges[e].attrs.get("arrowhead").filter(|v| !v.is_empty()),
        g.edges[e].attrs.get("arrowtail").filter(|v| !v.is_empty()),
    );
    if let Some(w) = arrow_warn.as_deref() {
        crate::common::warn_stderr(w);
    }
    if st.edge[e].conc_opp_flag {
        let (ht, hd) = (st.edge[e].head, st.edge[e].tail);
        if let Some(f) =
            (0..st.n_real_edges).find(|&i| st.edge[i].tail == ht && st.edge[i].head == hd)
        {
            let (s0, e0) = arrow_flags_of(g, st, f);
            eflag |= s0;
            sflag |= e0;
        }
    }
    (sflag, eflag)
}
fn make_self_edge(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    sp: &SplineInfoTbl,
    gi: GraphIx,
    edges: &[EdgeIx],
    sizex: f64,
    sizey: f64,
) -> Result<(), LayoutFailure> {
    let e = edges[0];
    let tside = st.edge[e].tail_port.side as i32;
    let hside = st.edge[e].head_port.side as i32;
    if (!st.edge[e].tail_port.defined && !st.edge[e].head_port.defined)
        || ((tside & SIDE_LEFT == 0)
            && (hside & SIDE_LEFT == 0)
            && (tside != hside || (tside & (SIDE_TOP | SIDE_BOTTOM)) == 0))
    {
        self_right(ctx, g, st, sp, gi, edges, sizex, sizey)?;
    } else if (tside & SIDE_LEFT) != 0 || (hside & SIDE_LEFT) != 0 {
        if (tside & SIDE_RIGHT) != 0 || (hside & SIDE_RIGHT) != 0 {
            self_top(ctx, g, st, sp, gi, edges, sizex, sizey)?;
        } else {
            self_left(ctx, g, st, sp, gi, edges, sizex, sizey)?;
        }
    } else if (tside & SIDE_TOP) != 0 {
        self_top(ctx, g, st, sp, gi, edges, sizex, sizey)?;
    } else {
        debug_assert!(
            (tside & SIDE_BOTTOM) != 0,
            "splines.c:1199 assert(0): makeSelfEdge tail port on BOTTOM"
        );
        self_bottom(ctx, g, st, sp, gi, edges, sizex, sizey)?;
    }
    Ok(())
}
fn convert_sides_to_points(tail_side: u8, head_side: u8) -> i32 {
    const VERTICES: [u8; 8] = [12, 4, 6, 2, 3, 1, 9, 8];
    let mut tail_i = -1i32;
    let mut head_i = -1i32;
    for (i, v) in VERTICES.iter().enumerate() {
        if head_side == *v {
            head_i = i as i32;
            break;
        }
    }
    for (i, v) in VERTICES.iter().enumerate() {
        if tail_side == *v {
            tail_i = i as i32;
            break;
        }
    }
    if tail_i < 0 || head_i < 0 {
        0
    } else {
        (tail_i + 1) * 10 + (head_i + 1)
    }
}
fn self_bottom(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    sp: &SplineInfoTbl,
    gi: GraphIx,
    edges: &[EdgeIx],
    sizex: f64,
    stepy: f64,
) -> Result<(), LayoutFailure> {
    let e0 = edges[0];
    let n = st.edge[e0].tail;
    let stepx = (sizex / 2.0 / edges.len() as f64).max(2.0);
    let np = st.node[n].coord;
    let mut tp = st.edge[e0].tail_port.p;
    tp.0 += np.0;
    tp.1 += np.1;
    let mut hp = st.edge[e0].head_port.p;
    hp.0 += np.0;
    hp.1 += np.1;
    let mut sgn = if tp.0 >= hp.0 { 1.0 } else { -1.0 };
    let mut dy = st.node[n].ht / 2.0;
    let mut dx = 0.0f64;
    let point_pair =
        convert_sides_to_points(st.edge[e0].tail_port.side, st.edge[e0].head_port.side);
    if point_pair == 67 {
        sgn = -sgn;
    }
    let mut ty = dy.min(3.0 * (tp.1 + dy - np.1));
    let mut hy = dy.min(3.0 * (hp.1 + dy - np.1));
    for (i, &ei) in edges.iter().enumerate() {
        let _ = i;
        dy += stepy;
        ty += stepy;
        hy += stepy;
        dx += sgn * stepx;
        let points = [
            tp,
            (tp.0 + dx, tp.1 - ty / 3.0),
            (tp.0 + dx, np.1 - dy),
            ((tp.0 + hp.0) / 2.0, np.1 - dy),
            (hp.0 - dx, np.1 - dy),
            (hp.0 - dx, hp.1 - hy / 3.0),
            hp,
        ];
        if let Some(label) = st.edge[ei].label.as_ref() {
            let height = if st.graph(DOT_ROOT).flip() {
                label.dimen.0
            } else {
                label.dimen.1
            };
            let pos = (np.0, np.1 - dy - height / 2.0);
            let l = st.edge[ei].label.as_mut().expect("checked above");
            l.pos = pos;
            l.set = true;
            if height > stepy {
                dy += height - stepy;
            }
        }
        clip_and_install(ctx, g, st, sp, gi, ei, st.edge[ei].head, &points)?;
    }
    Ok(())
}
fn self_top(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    sp: &SplineInfoTbl,
    gi: GraphIx,
    edges: &[EdgeIx],
    sizex: f64,
    stepy: f64,
) -> Result<(), LayoutFailure> {
    let e0 = edges[0];
    let n = st.edge[e0].tail;
    let stepx = (sizex / 2.0 / edges.len() as f64).max(2.0);
    let np = st.node[n].coord;
    let mut tp = st.edge[e0].tail_port.p;
    tp.0 += np.0;
    tp.1 += np.1;
    let mut hp = st.edge[e0].head_port.p;
    hp.0 += np.0;
    hp.1 += np.1;
    let sgn = if tp.0 >= hp.0 { 1.0 } else { -1.0 };
    let mut dy = st.node[n].ht / 2.0;
    let mut dx = 0.0f64;
    let point_pair =
        convert_sides_to_points(st.edge[e0].tail_port.side, st.edge[e0].head_port.side);
    match point_pair {
        15 => dx = sgn * (st.node[n].rw - (hp.0 - np.0) + stepx),
        38 => dx = sgn * (st.node[n].lw - (np.0 - hp.0) + stepx),
        41 | 48 => dx = sgn * (st.node[n].rw - (tp.0 - np.0) + stepx),
        14 | 37 | 47 | 51 | 57 | 58 => {
            dx = sgn * ((st.node[n].lw - (np.0 - tp.0) + (st.node[n].rw - (hp.0 - np.0))) / 3.0)
        }
        73 => dx = sgn * (st.node[n].lw - (np.0 - tp.0) + stepx),
        83 => dx = sgn * (st.node[n].lw - (np.0 - tp.0)),
        84 => {
            dx = sgn
                * ((st.node[n].lw - (np.0 - tp.0) + (st.node[n].rw - (hp.0 - np.0))) / 2.0 + stepx)
        }
        74 | 75 | 85 => {
            dx = sgn
                * ((st.node[n].lw - (np.0 - tp.0) + (st.node[n].rw - (hp.0 - np.0))) / 2.0
                    + 2.0 * stepx)
        }
        _ => {}
    }
    let mut ty = dy.min(3.0 * (np.1 + dy - tp.1));
    let mut hy = dy.min(3.0 * (np.1 + dy - hp.1));
    for &ei in edges {
        dy += stepy;
        ty += stepy;
        hy += stepy;
        dx += sgn * stepx;
        let points = [
            tp,
            (tp.0 + dx, tp.1 + ty / 3.0),
            (tp.0 + dx, np.1 + dy),
            ((tp.0 + hp.0) / 2.0, np.1 + dy),
            (hp.0 - dx, np.1 + dy),
            (hp.0 - dx, hp.1 + hy / 3.0),
            hp,
        ];
        if let Some(label) = st.edge[ei].label.as_ref() {
            let height = if st.graph(DOT_ROOT).flip() {
                label.dimen.0
            } else {
                label.dimen.1
            };
            let pos = (np.0, np.1 + dy + height / 2.0);
            let l = st.edge[ei].label.as_mut().expect("checked above");
            l.pos = pos;
            l.set = true;
            if height > stepy {
                dy += height - stepy;
            }
        }
        clip_and_install(ctx, g, st, sp, gi, ei, st.edge[ei].head, &points)?;
    }
    Ok(())
}
fn self_right(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    sp: &SplineInfoTbl,
    gi: GraphIx,
    edges: &[EdgeIx],
    stepx: f64,
    sizey: f64,
) -> Result<(), LayoutFailure> {
    let e0 = edges[0];
    let n = st.edge[e0].tail;
    let stepy = (sizey / 2.0 / edges.len() as f64).max(2.0);
    let np = st.node[n].coord;
    let mut tp = st.edge[e0].tail_port.p;
    tp.0 += np.0;
    tp.1 += np.1;
    let mut hp = st.edge[e0].head_port.p;
    hp.0 += np.0;
    hp.1 += np.1;
    let mut sgn = if tp.1 >= hp.1 { 1.0 } else { -1.0 };
    let mut dx = st.node[n].rw;
    let mut dy = 0.0f64;
    let point_pair =
        convert_sides_to_points(st.edge[e0].tail_port.side, st.edge[e0].head_port.side);
    if (point_pair == 32 || point_pair == 65) && tp.1 == hp.1 {
        sgn = -sgn;
    }
    let mut tx = dx.min(3.0 * (np.0 + dx - tp.0));
    let mut hx = dx.min(3.0 * (np.0 + dx - hp.0));
    for &ei in edges {
        dx += stepx;
        tx += stepx;
        hx += stepx;
        dy += sgn * stepy;
        let points = [
            tp,
            (tp.0 + tx / 3.0, tp.1 + dy),
            (np.0 + dx, tp.1 + dy),
            (np.0 + dx, (tp.1 + hp.1) / 2.0),
            (np.0 + dx, hp.1 - dy),
            (hp.0 + hx / 3.0, hp.1 - dy),
            hp,
        ];
        if let Some(label) = st.edge[ei].label.as_ref() {
            let width = if st.graph(DOT_ROOT).flip() {
                label.dimen.1
            } else {
                label.dimen.0
            };
            let pos = (np.0 + dx + width / 2.0, np.1);
            let l = st.edge[ei].label.as_mut().expect("checked above");
            l.pos = pos;
            l.set = true;
            if width > stepx {
                dx += width - stepx;
            }
        }
        clip_and_install(ctx, g, st, sp, gi, ei, st.edge[ei].head, &points)?;
    }
    Ok(())
}
fn self_left(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    sp: &SplineInfoTbl,
    gi: GraphIx,
    edges: &[EdgeIx],
    stepx: f64,
    sizey: f64,
) -> Result<(), LayoutFailure> {
    let e0 = edges[0];
    let n = st.edge[e0].tail;
    let stepy = (sizey / 2.0 / edges.len() as f64).max(2.0);
    let np = st.node[n].coord;
    let mut tp = st.edge[e0].tail_port.p;
    tp.0 += np.0;
    tp.1 += np.1;
    let mut hp = st.edge[e0].head_port.p;
    hp.0 += np.0;
    hp.1 += np.1;
    let mut sgn = if tp.1 >= hp.1 { 1.0 } else { -1.0 };
    let mut dx = st.node[n].lw;
    let mut dy = 0.0f64;
    let point_pair =
        convert_sides_to_points(st.edge[e0].tail_port.side, st.edge[e0].head_port.side);
    if (point_pair == 12 || point_pair == 67) && tp.1 == hp.1 {
        sgn = -sgn;
    }
    let mut tx = dx.min(3.0 * (tp.0 + dx - np.0));
    let mut hx = dx.min(3.0 * (hp.0 + dx - np.0));
    for &ei in edges {
        dx += stepx;
        tx += stepx;
        hx += stepx;
        dy += sgn * stepy;
        let points = [
            tp,
            (tp.0 - tx / 3.0, tp.1 + dy),
            (np.0 - dx, tp.1 + dy),
            (np.0 - dx, (tp.1 + hp.1) / 2.0),
            (np.0 - dx, hp.1 - dy),
            (hp.0 - hx / 3.0, hp.1 - dy),
            hp,
        ];
        if let Some(label) = st.edge[ei].label.as_ref() {
            let width = if st.graph(DOT_ROOT).flip() {
                label.dimen.1
            } else {
                label.dimen.0
            };
            let pos = (np.0 - dx - width / 2.0, np.1);
            let l = st.edge[ei].label.as_mut().expect("checked above");
            l.pos = pos;
            l.set = true;
            if width > stepx {
                dx += width - stepx;
            }
        }
        clip_and_install(ctx, g, st, sp, gi, ei, st.edge[ei].head, &points)?;
    }
    Ok(())
}
fn add_label_bb(bb: &mut (Pt, Pt), lp: &Label, flipxy: bool) {
    let p = lp.pos;
    let (width, height) = if flipxy {
        (lp.dimen.1, lp.dimen.0)
    } else {
        (lp.dimen.0, lp.dimen.1)
    };
    let min = p.0 - width / 2.0;
    let max = p.0 + width / 2.0;
    if min < bb.0.0 {
        bb.0.0 = min;
    }
    if max > bb.1.0 {
        bb.1.0 = max;
    }
    let min = p.1 - height / 2.0;
    let max = p.1 + height / 2.0;
    if min < bb.0.1 {
        bb.0.1 = min;
    }
    if max > bb.1.1 {
        bb.1.1 = max;
    }
}
fn update_bb(st: &mut DotState, gi: GraphIx, lp: &Label) {
    let flip = st.graph(gi).flip();
    let mut bb = st.graph(gi).bb;
    add_label_bb(&mut bb, lp, flip);
    st.graph_mut(gi).bb = bb;
}
fn simple_spline_route(ctx: &mut LayoutCtx, tp: Pt, hp: Pt, poly: &[Pt], pline: bool) -> Vec<Pt> {
    crate::layout::support::routespl::simple_spline_route(ctx, tp, hp, poly, pline)
}
fn normal_routing_edge(st: &DotState, e: EdgeIx) -> EdgeIx {
    let mut orig = e;
    while st.edge[orig].to_orig.is_some() && st.edge[orig].edge_type != NORMAL {
        orig = st.edge[orig].to_orig.expect("to_orig checked");
    }
    orig
}
#[allow(
    clippy::too_many_arguments,
    reason = "mirrors the C routing call and keeps the memo key explicit"
)]
fn memoized_simple_spline_route(
    ctx: &mut LayoutCtx,
    sp: &SplineInfoTbl,
    st: &DotState,
    g: &Graph,
    e: EdgeIx,
    tn: VNodeId,
    hn: VNodeId,
    tp: Pt,
    hp: Pt,
    poly: &[Pt],
    pline: bool,
) -> Vec<Pt> {
    let style = StyleKey::from_graph_edge(g, normal_routing_edge(st, e));
    let key = SplineRouteKey::new(
        EndpointKey::new(tp, tn, st.node[tn].order, &st.edge[e].tail_port),
        EndpointKey::new(hp, hn, st.node[hn].order, &st.edge[e].head_port),
        poly.iter().copied(),
        if pline {
            RoutingKind::Polyline
        } else {
            RoutingKind::Spline
        },
        style,
    );
    sp.memo
        .spline_route(key, || simple_spline_route(ctx, tp, hp, poly, pline))
}
fn new_spline(st: &mut DotState, e: EdgeIx, sz: usize) -> &mut crate::cgraph::model::Bezier {
    let mut e = e;
    while st.edge[e].to_orig.is_some() && st.edge[e].edge_type != NORMAL {
        e = st.edge[e].to_orig.expect("to_orig checked");
    }
    if st.edge[e].spl.is_none() {
        st.edge[e].spl = Some(Splines::default());
    }
    let spl = st.edge[e].spl.as_mut().expect("just set");
    spl.list.push(crate::cgraph::model::Bezier {
        list: vec![(0.0, 0.0); sz],
        sflag: 0,
        eflag: 0,
        sp: (0.0, 0.0),
        ep: (0.0, 0.0),
    });
    spl.list.last_mut().expect("just pushed")
}
fn getsplinepoints(ctx: &mut LayoutCtx, st: &mut DotState, g: &Graph, e: EdgeIx) -> bool {
    let mut le = e;
    let mut spl = st.edge[le].spl.clone();
    while spl.is_none() && st.edge[le].edge_type != NORMAL {
        match st.edge[le].to_orig {
            Some(o) => {
                le = o;
                spl.clone_from(&st.edge[le].spl);
            }
            None => break,
        }
    }
    if spl.is_none() {
        let name = |v: VNodeId| -> String {
            if v < st.n_real_nodes {
                g.node_name(v).to_string()
            } else {
                "(null)".to_string()
            }
        };
        ctx.diagnostics.record(
            DiagLevel::Err,
            format!(
                "getsplinepoints: no spline points available for edge ({},{})\n",
                name(st.edge[e].tail),
                name(st.edge[e].head)
            ),
        );
        return false;
    }
    true
}
fn edgelblcmpfn(st: &DotState, e0: EdgeIx, e1: EdgeIx) -> Ordering {
    match (&st.edge[e0].label, &st.edge[e1].label) {
        (Some(l0), Some(l1)) => {
            let (sz0, sz1) = (l0.dimen, l1.dimen);
            if sz0.0 > sz1.0 {
                return Ordering::Less;
            }
            if sz0.0 < sz1.0 {
                return Ordering::Greater;
            }
            if sz0.1 > sz1.1 {
                return Ordering::Less;
            }
            if sz0.1 < sz1.1 {
                return Ordering::Greater;
            }
            Ordering::Equal
        }
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}
fn make_simple_flat_labels(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    sp: &SplineInfoTbl,
    gi: GraphIx,
    tn: VNodeId,
    hn: VNodeId,
    edges: &[EdgeIx],
    et: u16,
    n_lbls: usize,
) -> Result<(), LayoutFailure> {
    let e = edges[0];
    let mut points = [(0.0, 0.0); 10];
    let mut lminx = 0.0f64;
    let mut lmaxx = 0.0f64;
    let mut earray: Vec<EdgeIx> = edges.to_vec();
    crate::common::sort::sort_by(&mut earray, &mut |&a, &b| edgelblcmpfn(st, a, b));
    let tp = (
        st.node[tn].coord.0 + st.edge[e].tail_port.p.0,
        st.node[tn].coord.1 + st.edge[e].tail_port.p.1,
    );
    let hp = (
        st.node[hn].coord.0 + st.edge[e].head_port.p.0,
        st.node[hn].coord.1 + st.edge[e].head_port.p.1,
    );
    let leftend = tp.0 + st.node[tn].rw;
    let rightend = hp.0 - st.node[hn].lw;
    let ctrx = (leftend + rightend) / 2.0;
    let e0 = earray[0];
    points[0] = tp;
    points[1] = tp;
    points[2] = hp;
    points[3] = hp;
    clip_and_install(ctx, g, st, sp, gi, e0, st.edge[e0].head, &points[..4])?;
    {
        let owner = st.label_owner(e0);
        let label = st.edge[owner]
            .label
            .as_mut()
            .expect("makeSimpleFlatLabels: labeled edges only");
        label.pos = (ctrx, tp.1 + (label.dimen.1 + LBL_SPACE) / 2.0);
        label.set = true;
    }
    let lbl0 = st.edge[e0]
        .label
        .as_ref()
        .expect("makeSimpleFlatLabels: labeled edges only")
        .dimen;
    let mut miny = tp.1 + LBL_SPACE / 2.0;
    let mut maxy = miny + lbl0.1;
    let uminx = ctrx - lbl0.0 / 2.0;
    let umaxx = ctrx + lbl0.0 / 2.0;
    let mut i = 1usize;
    while i < n_lbls {
        let e = earray[i];
        let dimen = st.edge[e]
            .label
            .as_ref()
            .expect("makeSimpleFlatLabels: labeled edges only")
            .dimen;
        let ctry;
        if i % 2 == 1 {
            if i == 1 {
                lminx = ctrx - dimen.0 / 2.0;
                lmaxx = ctrx + dimen.0 / 2.0;
            }
            miny -= LBL_SPACE + dimen.1;
            points[0] = tp;
            points[1] = (tp.0, miny - LBL_SPACE);
            points[2] = (hp.0, points[1].1);
            points[3] = hp;
            points[4] = (lmaxx, hp.1);
            points[5] = (lmaxx, miny);
            points[6] = (lminx, miny);
            points[7] = (lminx, tp.1);
            ctry = miny + dimen.1 / 2.0;
        } else {
            points[0] = tp;
            points[1] = (uminx, tp.1);
            points[2] = (uminx, maxy);
            points[3] = (umaxx, maxy);
            points[4] = (umaxx, hp.1);
            points[5] = hp;
            points[6] = (hp.0, maxy + LBL_SPACE);
            points[7] = (tp.0, maxy + LBL_SPACE);
            ctry = maxy + dimen.1 / 2.0 + LBL_SPACE;
            maxy += dimen.1 + LBL_SPACE;
        }
        let ps = memoized_simple_spline_route(
            ctx,
            sp,
            st,
            g,
            e,
            tn,
            hn,
            tp,
            hp,
            &points[..8],
            et == EDGETYPE_PLINE,
        );
        if ps.is_empty() {
            return Ok(());
        }
        {
            let owner = st.label_owner(e);
            let label = st.edge[owner]
                .label
                .as_mut()
                .expect("makeSimpleFlatLabels: labeled edges only");
            label.pos = (ctrx, ctry);
            label.set = true;
        }
        clip_and_install(ctx, g, st, sp, gi, e, st.edge[e].head, &ps)?;
        i += 1;
    }
    while i < edges.len() {
        let e = earray[i];
        if i % 2 == 1 {
            if i == 1 {
                lminx = (2.0 * leftend + rightend) / 3.0;
                lmaxx = (leftend + 2.0 * rightend) / 3.0;
            }
            miny -= LBL_SPACE;
            points[0] = tp;
            points[1] = (tp.0, miny - LBL_SPACE);
            points[2] = (hp.0, points[1].1);
            points[3] = hp;
            points[4] = (lmaxx, hp.1);
            points[5] = (lmaxx, miny);
            points[6] = (lminx, miny);
            points[7] = (lminx, tp.1);
        } else {
            points[0] = tp;
            points[1] = (uminx, tp.1);
            points[2] = (uminx, maxy);
            points[3] = (umaxx, maxy);
            points[4] = (umaxx, hp.1);
            points[5] = hp;
            points[6] = (hp.0, maxy + LBL_SPACE);
            points[7] = (tp.0, maxy + LBL_SPACE);
            maxy += LBL_SPACE;
        }
        let ps = memoized_simple_spline_route(
            ctx,
            sp,
            st,
            g,
            e,
            tn,
            hn,
            tp,
            hp,
            &points[..8],
            et == EDGETYPE_PLINE,
        );
        if ps.is_empty() {
            return Ok(());
        }
        clip_and_install(ctx, g, st, sp, gi, e, st.edge[e].head, &ps)?;
        i += 1;
    }
    Ok(())
}
fn make_simple_flat(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    sp: &SplineInfoTbl,
    gi: GraphIx,
    tn: VNodeId,
    hn: VNodeId,
    edges: &[EdgeIx],
    et: u16,
) -> Result<(), LayoutFailure> {
    let e = edges[0];
    let mut points = [(0.0, 0.0); 10];
    let tp = (
        st.node[tn].coord.0 + st.edge[e].tail_port.p.0,
        st.node[tn].coord.1 + st.edge[e].tail_port.p.1,
    );
    let hp = (
        st.node[hn].coord.0 + st.edge[e].head_port.p.0,
        st.node[hn].coord.1 + st.edge[e].head_port.p.1,
    );
    let stepy = if edges.len() > 1 {
        st.node[tn].ht / (edges.len() - 1) as f64
    } else {
        0.0
    };
    let mut dy = tp.1
        - if edges.len() > 1 {
            st.node[tn].ht / 2.0
        } else {
            0.0
        };
    for &e in edges {
        let mut pointn = 0usize;
        if et == EDGETYPE_SPLINE || et == EDGETYPE_LINE {
            points[pointn] = tp;
            pointn += 1;
            points[pointn] = ((2.0 * tp.0 + hp.0) / 3.0, dy);
            pointn += 1;
            points[pointn] = ((2.0 * hp.0 + tp.0) / 3.0, dy);
            pointn += 1;
            points[pointn] = hp;
            pointn += 1;
        } else {
            points[pointn] = tp;
            pointn += 1;
            points[pointn] = tp;
            pointn += 1;
            let mid1 = (2.0 * tp.0 + hp.0) / 3.0;
            let dyv = (mid1, dy);
            points[pointn] = dyv;
            pointn += 1;
            points[pointn] = dyv;
            pointn += 1;
            points[pointn] = dyv;
            pointn += 1;
            let mid2 = (2.0 * hp.0 + tp.0) / 3.0;
            let dyv2 = (mid2, dy);
            points[pointn] = dyv2;
            pointn += 1;
            points[pointn] = dyv2;
            pointn += 1;
            points[pointn] = dyv2;
            pointn += 1;
            points[pointn] = hp;
            pointn += 1;
            points[pointn] = hp;
            pointn += 1;
        }
        dy += stepy;
        clip_and_install(ctx, g, st, sp, gi, e, st.edge[e].head, &points[..pointn])?;
    }
    Ok(())
}
fn make_flat_adj_edges(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    sp: &SplineInfoTbl,
    gi: GraphIx,
    edges: &[EdgeIx],
    e0: EdgeIx,
    et: u16,
) -> Result<i32, LayoutFailure> {
    let tn = st.edge[e0].tail;
    let hn = st.edge[e0].head;
    let shape_of = |v: VNodeId| -> Option<String> {
        if v < st.n_real_nodes {
            Some(crate::common::shape::text::late_nnstring_node(
                g, v, "shape", "ellipse",
            ))
        } else {
            None
        }
    };
    let tn_shape = shape_of(tn);
    let hn_shape = shape_of(hn);
    if tn_shape.as_deref() == Some("record")
        || tn_shape.as_deref() == Some("Mrecord")
        || hn_shape.as_deref() == Some("record")
        || hn_shape.as_deref() == Some("Mrecord")
    {
        if !st.flat_record_warned {
            st.flat_record_warned = true;
            ctx.diagnostics.record(DiagLevel::Warn, "flat edge between adjacent nodes one of which has a record shape - replace records with HTML-like labels\n");
            let arrow = if g.kind() == crate::cgraph::model::GraphKind::Digraph {
                "->"
            } else {
                "--"
            };
            let name = |v: VNodeId| -> String {
                if v < st.n_real_nodes {
                    g.node_name(v).to_string()
                } else {
                    "(null)".to_string()
                }
            };
            ctx.diagnostics
                .record_prev(&format!("  Edge {} {} {}\n", name(tn), arrow, name(hn)));
        }
        return Ok(0);
    }
    let mut labels = 0usize;
    let mut ports = false;
    for &e in edges {
        if st.edge[e].label.is_some() {
            labels += 1;
        }
        if st.edge[e].tail_port.defined || st.edge[e].head_port.defined {
            ports = true;
        }
    }
    if !ports {
        if labels == 0 {
            make_simple_flat(ctx, g, st, sp, gi, tn, hn, edges, et)?;
        } else {
            make_simple_flat_labels(ctx, g, st, sp, gi, tn, hn, edges, et, labels)?;
        }
        return Ok(0);
    }
    make_flat_adj_edges_aux(ctx, g, st, gi, edges, tn, hn, et)
}
fn transformf(p: Pt, del: Pt, flip: bool) -> Pt {
    if flip {
        let i = p.0;
        let p = (p.1, -i);
        return (p.0 + del.0, p.1 + del.1);
    }
    (p.0 + del.0, p.1 + del.1)
}
fn clone_graph_model(g: &Graph) -> Graph {
    let _ = g;
    let mut auxg = Graph::new(g.kind(), "auxg", false);
    for name in NODE_AUX_DECLS {
        auxg.declare_attr(&[], AttrCat::Node, name);
    }
    for name in EDGE_AUX_DECLS {
        auxg.declare_attr(&[], AttrCat::Edge, name);
    }
    for name in [
        "dir",
        "samehead",
        "sametail",
        "weight",
        "fontname",
        "fontsize",
        "headclip",
        "tailclip",
        "label",
        "labelfontname",
        "labelfontsize",
        "headport",
        "tailport",
    ] {
        auxg.declare_attr(&[], AttrCat::Edge, name);
    }
    for name in [
        "height",
        "width",
        "shape",
        "fontsize",
        "fontname",
        "label",
        "ordering",
        "sides",
        "peripheries",
        "skew",
        "orientation",
        "distortion",
        "fixed",
    ] {
        auxg.declare_attr(&[], AttrCat::Node, name);
    }
    auxg.declare_attr(&[], AttrCat::Graph, "rank");
    auxg
}
const NODE_AUX_DECLS: &[&str] = &[
    "shape",
    "label",
    "height",
    "width",
    "fontsize",
    "fontname",
    "ordering",
    "sides",
    "peripheries",
    "skew",
    "orientation",
    "distortion",
    "fixed",
];
const EDGE_AUX_DECLS: &[&str] = &[
    "dir",
    "samehead",
    "sametail",
    "weight",
    "minlen",
    "fontsize",
    "fontname",
    "fontcolor",
    "headclip",
    "tailclip",
    "label",
    "labelfontcolor",
    "labelfontname",
    "labelfontsize",
    "headport",
    "tailport",
    "penwidth",
];
fn clone_node_model(
    auxg: &mut Graph,
    g: &Graph,
    v: VNodeId,
    subg: Option<&[usize]>,
) -> crate::cgraph::model::NodeId {
    let name = g.node_name(v).to_string();
    let path = subg.unwrap_or(&[]).to_vec();
    let id = auxg.add_node(&path, &name);
    for name in NODE_AUX_DECLS {
        if let Some(val) = g.node_attr(v, name) {
            auxg.set_node_attr(id, name, val);
        }
    }
    if let Some(t) = st_node_record_label(g, v) {
        auxg.set_node_attr(id, "label", &format!("{{{}}}", t.text));
    }
    id
}
fn st_node_record_label(g: &Graph, v: VNodeId) -> Option<crate::common::shape::text::TextLabel> {
    let shape_name = crate::common::shape::text::late_nnstring_node(g, v, "shape", "ellipse");
    if crate::common::shape::bind_shape(&shape_name).is_none() {
        let raw = g.node_attr(v, "label").unwrap_or("");
        return Some(crate::common::shape::text::TextLabel {
            text: raw.to_string(),
            ..crate::common::shape::text::TextLabel::default()
        });
    }
    None
}
fn make_flat_adj_edges_aux(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    gi: GraphIx,
    edges: &[EdgeIx],
    tn: VNodeId,
    hn: VNodeId,
    et: u16,
) -> Result<i32, LayoutFailure> {
    let mut auxg = clone_graph_model(g);
    let xxx = auxg.open_subgraph(&[], Some("xxx"));
    auxg.set_attr(&[xxx], AttrCat::Graph, "rank", "source");
    let mut auxst = DotState::new();
    auxst.graphs.push(state::GraphInfo::default());
    auxst.graph_mut(0).drawing.quantum = st.graph(gi).drawing.quantum;
    auxst.graph_mut(0).drawing.dpi = st.graph(gi).drawing.dpi;
    let flip = st.graph(DOT_ROOT).flip();
    auxst.graph_mut(0).rankdir = if flip { 0 } else { 1 };
    auxst.graph_mut(0).nodesep = st.graph(gi).nodesep;
    auxst.graph_mut(0).ranksep = st.graph(gi).ranksep;
    auxst.graph_mut(0).flags |= et;
    let rightx = st.node[hn].coord.0;
    let leftx = st.node[tn].coord.0;
    let (mut itn, mut ihn) = (tn, hn);
    if flip {
        std::mem::swap(&mut itn, &mut ihn);
    }
    let auxt = clone_node_model(&mut auxg, g, itn, Some(&[xxx]));
    let auxh = clone_node_model(&mut auxg, g, ihn, None);
    let mut hvye_model: Option<usize> = None;
    let mut aux_of_orig: Vec<(EdgeIx, usize)> = Vec::new();
    for &e in edges {
        let mut orig = e;
        while st.edge[orig].to_orig.is_some() && st.edge[orig].edge_type != NORMAL {
            orig = st.edge[orig].to_orig.expect("to_orig checked");
        }
        let (u, v) = if st.edge[orig].tail == itn {
            (auxt, auxh)
        } else {
            (auxh, auxt)
        };
        let slot = auxg.add_edge(&[], u, v, None);
        let auxe = match slot {
            crate::cgraph::model::EdgeSlot::New(i)
            | crate::cgraph::model::EdgeSlot::Existing(i) => i,
            crate::cgraph::model::EdgeSlot::Refused => unreachable!("auxg is not strict"),
        };
        for name in EDGE_AUX_DECLS {
            if let Some(val) = g.edges[orig].attrs.get(name) {
                auxg.set_edge_attr(&[], auxe, name, val);
            }
        }
        if hvye_model.is_none()
            && !st.edge[orig].tail_port.defined
            && !st.edge[orig].head_port.defined
        {
            hvye_model = Some(auxe);
        }
        aux_of_orig.push((orig, auxe));
    }
    let hvye = match hvye_model {
        Some(e) => e,
        None => {
            let slot = auxg.add_edge(&[], auxt, auxh, None);
            match slot {
                crate::cgraph::model::EdgeSlot::New(i)
                | crate::cgraph::model::EdgeSlot::Existing(i) => i,
                crate::cgraph::model::EdgeSlot::Refused => unreachable!("auxg is not strict"),
            }
        }
    };
    auxg.set_edge_attr(&[], hvye, "weight", "10000");
    super::dotinit::dot_init_node_edge(&mut auxg, &mut auxst, &mut Default::default());
    super::rank::dot_rank(ctx, &mut auxg, &mut auxst)?;
    super::mincross::dot_mincross(ctx, &mut auxg, &mut auxst)?;
    let rc = super::position::dot_position(ctx, &mut auxg, &mut auxst)?;
    if rc != 0 {
        return Err(LayoutFailure::Aborted {
            message: std::borrow::Cow::Borrowed("dot_position failed\n"),
            anchor: "dotsplines.c:1216 (aux)",
        });
    }
    let midx =
        (st.node[itn].coord.0 - st.node[itn].rw + st.node[ihn].coord.0 + st.node[ihn].lw) / 2.0;
    let midy = (auxst.node[auxt].coord.0 + auxst.node[auxh].coord.0) / 2.0;
    let mut n = auxst.graph(0).nlist;
    while let Some(cur) = n {
        n = auxst.node[cur].next;
        if cur == auxt {
            auxst.node[cur].coord.1 = rightx;
            auxst.node[cur].coord.0 = midy;
        } else if cur == auxh {
            auxst.node[cur].coord.1 = leftx;
            auxst.node[cur].coord.0 = midy;
        } else {
            auxst.node[cur].coord.1 = midx;
        }
    }
    super::sameport::dot_sameports(ctx, &auxg, &mut auxst, 0)?;
    let rc = dot_splines_(ctx, &mut auxg, &mut auxst, 0, false)?;
    if rc != 0 {
        return Ok(rc);
    }
    super::postproc::dotneato_postprocess(ctx, &mut auxg, &mut auxst)?;
    let del: Pt = if flip {
        (
            st.node[itn].coord.0 - auxst.node[auxt].coord.1,
            st.node[itn].coord.1 + auxst.node[auxt].coord.0,
        )
    } else {
        (
            st.node[itn].coord.0 - auxst.node[auxt].coord.0,
            st.node[itn].coord.1 - auxst.node[auxt].coord.1,
        )
    };
    for &e in edges {
        let mut orig = e;
        while st.edge[orig].to_orig.is_some() && st.edge[orig].edge_type != NORMAL {
            orig = st.edge[orig].to_orig.expect("to_orig checked");
        }
        let auxe = aux_of_orig
            .iter()
            .find(|(o, _)| *o == orig)
            .map(|(_, a)| *a)
            .expect("ED_alg(e): the aux edge of the original");
        if auxe == hvye && aux_of_orig.iter().all(|(_, a)| *a != hvye) {
            continue;
        }
        let Some(auxspl) = &auxst.edge[auxe].spl else {
            continue;
        };
        let auxbz = &auxspl.list[0];
        let (sflag, eflag) = (auxbz.sflag, auxbz.eflag);
        let sp_pt = transformf(auxbz.sp, del, flip);
        let ep_pt = transformf(auxbz.ep, del, flip);
        let aux_pts: Vec<Pt> = auxbz.list.clone();
        let n = aux_pts.len();
        let mut cps: Vec<[Pt; 4]> = Vec::new();
        let mut writes: Vec<usize> = Vec::new();
        let mut j = 0usize;
        while j < n {
            let mut cp = [(0.0, 0.0); 4];
            let mut wrote = 1usize;
            cp[0] = transformf(aux_pts[j], del, flip);
            j += 1;
            if j < n {
                cp[1] = transformf(aux_pts[j], del, flip);
                wrote = 2;
                j += 1;
                if j < n {
                    cp[2] = transformf(aux_pts[j], del, flip);
                    wrote = 3;
                    j += 1;
                    cp[3] = transformf(aux_pts[j.min(n - 1)], del, flip);
                }
            }
            cps.push(cp);
            writes.push(wrote);
        }
        {
            let newspl = new_spline(st, e, n);
            newspl.sflag = sflag;
            newspl.sp = sp_pt;
            newspl.eflag = eflag;
            newspl.ep = ep_pt;
            for (i, cp) in cps.iter().enumerate() {
                let base = i * 3;
                newspl.list[base..base + writes[i]].copy_from_slice(&cp[..writes[i]]);
            }
        }
        for cp in &cps {
            crate::common::shape::bezier::update_bb_bz(&mut st.graph_mut(gi).bb, cp);
        }
        if let (Some(auxl), Some(l)) = (auxst.edge[auxe].label.as_ref(), st.edge[e].label.as_mut())
        {
            l.pos = transformf(auxl.pos, del, flip);
            l.set = true;
            let lp = l.clone();
            update_bb(st, gi, &lp);
        }
    }
    Ok(0)
}
fn make_flat_end(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    sp: &SplineInfoTbl,
    p: &mut Path,
    n: VNodeId,
    e: EdgeIx,
    endp: &mut PathEnd,
    is_begin: bool,
) -> Result<(), LayoutFailure> {
    let b0 = maximal_bbox(st, gi, sp, n, None, Some(e));
    endp.nb = b0;
    endp.sidemask = SIDE_TOP;
    if is_begin {
        beginpath(ctx, g, st, gi, p, e, FLATEDGE, endp, false)?;
    } else {
        endpath(ctx, g, st, gi, p, e, FLATEDGE, endp, false)?;
    }
    let mut b = b0;
    b.ur.1 = endp.boxes[endp.boxes.len() - 1].ur.1;
    b.ll.1 = endp.boxes[endp.boxes.len() - 1].ll.1;
    let b = makeregularend(
        b,
        SIDE_TOP,
        st.node[n].coord.1 + st.graph(gi).rank[st.node[n].rank].ht2,
    );
    if b.ll.0 < b.ur.0 && b.ll.1 < b.ur.1 {
        endp.boxes.push(b);
    }
    Ok(())
}
fn make_bottom_flat_end(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    sp: &SplineInfoTbl,
    p: &mut Path,
    n: VNodeId,
    e: EdgeIx,
    endp: &mut PathEnd,
    is_begin: bool,
) -> Result<(), LayoutFailure> {
    let b0 = maximal_bbox(st, gi, sp, n, None, Some(e));
    endp.nb = b0;
    endp.sidemask = SIDE_BOTTOM;
    if is_begin {
        beginpath(ctx, g, st, gi, p, e, FLATEDGE, endp, false)?;
    } else {
        endpath(ctx, g, st, gi, p, e, FLATEDGE, endp, false)?;
    }
    let mut b = b0;
    b.ur.1 = endp.boxes[endp.boxes.len() - 1].ur.1;
    b.ll.1 = endp.boxes[endp.boxes.len() - 1].ll.1;
    let b = makeregularend(
        b,
        SIDE_BOTTOM,
        st.node[n].coord.1 - st.graph(gi).rank[st.node[n].rank].ht2,
    );
    if b.ll.0 < b.ur.0 && b.ll.1 < b.ur.1 {
        endp.boxes.push(b);
    }
    Ok(())
}
fn make_flat_labeled_edge(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    sp: &SplineInfoTbl,
    p: &mut Path,
    e: EdgeIx,
    et: u16,
) -> Result<(), LayoutFailure> {
    let tn = st.edge[e].tail;
    let hn = st.edge[e].head;
    let mut f = st.edge[e]
        .to_virt
        .expect("make_flat_labeled_edge: dotsplines.c:1335 ED_to_virt(e)");
    while let Some(tv) = st.edge[f].to_virt {
        f = tv;
    }
    let ln = st.edge[f].tail;
    let coord_ln = st.node[ln].coord;
    {
        let owner = st.label_owner(e);
        let label = st.edge[owner]
            .label
            .as_mut()
            .expect("make_flat_labeled_edge: labeled edge");
        label.pos = coord_ln;
        label.set = true;
    }
    if et == EDGETYPE_LINE {
        let mut points = [(0.0, 0.0); 7];
        let startp = (
            st.node[tn].coord.0 + st.edge[e].tail_port.p.0,
            st.node[tn].coord.1 + st.edge[e].tail_port.p.1,
        );
        let endp = (
            st.node[hn].coord.0 + st.edge[e].head_port.p.0,
            st.node[hn].coord.1 + st.edge[e].head_port.p.1,
        );
        let label = st.edge[st.label_owner(e)]
            .label
            .as_ref()
            .expect("make_flat_labeled_edge: labeled edge");
        let mut lp = label.pos;
        lp.1 -= label.dimen.1 / 2.0;
        points[0] = startp;
        points[1] = startp;
        points[2] = lp;
        points[3] = lp;
        points[4] = lp;
        points[5] = endp;
        points[6] = endp;
        clip_and_install(ctx, g, st, sp, gi, e, st.edge[e].head, &points)?;
        return Ok(());
    }
    let mut lb = BoxF::default();
    lb.ll.0 = st.node[ln].coord.0 - st.node[ln].lw;
    lb.ur.0 = st.node[ln].coord.0 + st.node[ln].rw;
    lb.ur.1 = st.node[ln].coord.1 + st.node[ln].ht / 2.0;
    let mut ydelta =
        st.node[ln].coord.1 - st.graph(gi).rank[st.node[tn].rank].ht1 - st.node[tn].coord.1
            + st.graph(gi).rank[st.node[tn].rank].ht2;
    ydelta /= 6.0;
    lb.ll.1 = lb.ur.1 - 5.0f64.max(ydelta);
    let mut tend = PathEnd::default();
    let mut hend = PathEnd::default();
    make_flat_end(ctx, g, st, gi, sp, p, tn, e, &mut tend, true)?;
    make_flat_end(ctx, g, st, gi, sp, p, hn, e, &mut hend, false)?;
    let tend_last = *tend.boxes.last().expect("makeFlatEnd filled boxes");
    let hend_last = *hend.boxes.last().expect("makeFlatEnd filled boxes");
    let boxes = [
        BoxF {
            ll: (tend_last.ll.0, tend_last.ur.1),
            ur: lb.ll,
        },
        BoxF {
            ll: (tend_last.ll.0, lb.ll.1),
            ur: (hend_last.ur.0, lb.ur.1),
        },
        BoxF {
            ll: (lb.ur.0, hend_last.ur.1),
            ur: (hend_last.ur.0, lb.ll.1),
        },
    ];
    for b in &tend.boxes {
        add_box(p, *b);
    }
    for b in &boxes {
        add_box(p, *b);
    }
    for b in hend.boxes.iter().rev() {
        add_box(p, *b);
    }
    let ps = route_splines(ctx, g, st, gi, p, et == EDGETYPE_SPLINE);
    if ps.is_empty() {
        return Ok(());
    }
    clip_and_install(ctx, g, st, sp, gi, e, st.edge[e].head, &ps)?;
    Ok(())
}
fn make_flat_bottom_edges(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    sp: &SplineInfoTbl,
    p: &mut Path,
    edges: &[EdgeIx],
    e: EdgeIx,
    use_splines: bool,
) -> Result<(), LayoutFailure> {
    let tn = st.edge[e].tail;
    let hn = st.edge[e].head;
    let r = st.node[tn].rank;
    let vspace = if r < st.graph(gi).maxrank {
        let next0 = st.graph(gi).rank[r + 1].v[0];
        st.node[tn].coord.1
            - st.graph(gi).rank[r].pht1
            - (st.node[next0].coord.1 + st.graph(gi).rank[r + 1].pht2)
    } else {
        st.graph(gi).ranksep as f64
    };
    let stepx = sp.multisep / (edges.len() + 1) as f64;
    let stepy = vspace / (edges.len() + 1) as f64;
    let mut tend = PathEnd::default();
    let mut hend = PathEnd::default();
    make_bottom_flat_end(ctx, g, st, gi, sp, p, tn, e, &mut tend, true)?;
    make_bottom_flat_end(ctx, g, st, gi, sp, p, hn, e, &mut hend, false)?;
    for (i, &ei) in edges.iter().enumerate() {
        p.boxes.clear();
        let mut boxes = [BoxF::default(); 3];
        let tend_last = *tend.boxes.last().expect("makeBottomFlatEnd filled boxes");
        boxes[0].ll.0 = tend_last.ll.0;
        boxes[0].ur.1 = tend_last.ll.1;
        boxes[0].ur.0 = tend_last.ur.0 + (i + 1) as f64 * stepx;
        boxes[0].ll.1 = tend_last.ll.1 - (i + 1) as f64 * stepy;
        boxes[1].ll.0 = tend_last.ll.0;
        boxes[1].ur.1 = boxes[0].ll.1;
        boxes[1].ur.0 = hend
            .boxes
            .last()
            .expect("makeBottomFlatEnd filled boxes")
            .ur
            .0;
        boxes[1].ll.1 = boxes[1].ur.1 - stepy;
        let hend_last = *hend.boxes.last().expect("makeBottomFlatEnd filled boxes");
        boxes[2].ur.0 = hend_last.ur.0;
        boxes[2].ur.1 = hend_last.ll.1;
        boxes[2].ll.0 = hend_last.ll.0 - (i + 1) as f64 * stepx;
        boxes[2].ll.1 = boxes[1].ur.1;
        debug_assert_eq!(boxes.len(), 3, "dotsplines.c:1474 assert(boxn == 3)");
        for b in &tend.boxes {
            add_box(p, *b);
        }
        for b in &boxes {
            add_box(p, *b);
        }
        for b in hend.boxes.iter().rev() {
            add_box(p, *b);
        }
        let ps = route_splines(ctx, g, st, gi, p, use_splines);
        if ps.is_empty() {
            return Ok(());
        }
        clip_and_install(ctx, g, st, sp, gi, ei, st.edge[ei].head, &ps)?;
    }
    Ok(())
}
fn make_flat_edge(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    gi: GraphIx,
    sp: &mut SplineInfoTbl,
    p: &mut Path,
    edges: &[EdgeIx],
    et: u16,
) -> Result<i32, LayoutFailure> {
    let mut e = edges[0];
    let mut is_adjacent = st.edge[e].adjacent;
    if st.edge[e].tree_index & BWDEDGE != 0 {
        e = make_fwd_edge(st, e);
    }
    for &ei in &edges[1..] {
        if st.edge[ei].adjacent {
            is_adjacent = true;
            break;
        }
    }
    if is_adjacent {
        return make_flat_adj_edges(ctx, g, st, sp, gi, edges, e, et);
    }
    if st.edge[e].label.is_some() {
        make_flat_labeled_edge(ctx, g, st, gi, sp, p, e, et)?;
        return Ok(0);
    }
    if et == EDGETYPE_LINE {
        make_simple_flat(
            ctx,
            g,
            st,
            sp,
            gi,
            st.edge[e].tail,
            st.edge[e].head,
            edges,
            et,
        )?;
        return Ok(0);
    }
    let tside = st.edge[e].tail_port.side;
    let hside = st.edge[e].head_port.side;
    if (tside == SIDE_BOTTOM as u8 && hside != SIDE_TOP as u8)
        || (hside == SIDE_BOTTOM as u8 && tside != SIDE_TOP as u8)
    {
        make_flat_bottom_edges(ctx, g, st, gi, sp, p, edges, e, et == EDGETYPE_SPLINE)?;
        return Ok(0);
    }
    let tn = st.edge[e].tail;
    let hn = st.edge[e].head;
    let r = st.node[tn].rank;
    let vspace = if r > 0 {
        let prevr = if st.root_has_labels & crate::cgraph::model::has_labels::EDGE_LABEL != 0 {
            r - 2
        } else {
            r - 1
        };
        if prevr < st.graph(gi).minrank {
            panic!(
                "dotsplines.c:1559-1562 vspace reads GD_rank(g)[{prevr}].v[0] (r == {r} with a root EDGE_LABEL): C segfaults here, the port aborts"
            );
        }
        let prev0 = st.graph(gi).rank[prevr].v[0];
        st.node[prev0].coord.1
            - st.graph(gi).rank[prevr].ht1
            - st.node[tn].coord.1
            - st.graph(gi).rank[r].ht2
    } else {
        st.graph(gi).ranksep as f64
    };
    let stepx = sp.multisep / (edges.len() + 1) as f64;
    let stepy = vspace / (edges.len() + 1) as f64;
    let mut tend = PathEnd::default();
    let mut hend = PathEnd::default();
    make_flat_end(ctx, g, st, gi, sp, p, tn, e, &mut tend, true)?;
    make_flat_end(ctx, g, st, gi, sp, p, hn, e, &mut hend, false)?;
    for (i, &ei) in edges.iter().enumerate() {
        p.boxes.clear();
        let mut boxes = [BoxF::default(); 3];
        let tend_last = *tend.boxes.last().expect("makeFlatEnd filled boxes");
        boxes[0].ll.0 = tend_last.ll.0;
        boxes[0].ll.1 = tend_last.ur.1;
        boxes[0].ur.0 = tend_last.ur.0 + (i + 1) as f64 * stepx;
        boxes[0].ur.1 = tend_last.ur.1 + (i + 1) as f64 * stepy;
        boxes[1].ll.0 = tend_last.ll.0;
        boxes[1].ll.1 = boxes[0].ur.1;
        boxes[1].ur.0 = hend.boxes.last().expect("makeFlatEnd filled boxes").ur.0;
        boxes[1].ur.1 = boxes[1].ll.1 + stepy;
        let hend_last = *hend.boxes.last().expect("makeFlatEnd filled boxes");
        boxes[2].ur.0 = hend_last.ur.0;
        boxes[2].ll.1 = hend_last.ur.1;
        boxes[2].ll.0 = hend_last.ll.0 - (i + 1) as f64 * stepx;
        boxes[2].ur.1 = boxes[1].ll.1;
        debug_assert_eq!(boxes.len(), 3, "dotsplines.c:1598 assert(boxn == 3)");
        for b in &tend.boxes {
            add_box(p, *b);
        }
        for b in &boxes {
            add_box(p, *b);
        }
        for b in hend.boxes.iter().rev() {
            add_box(p, *b);
        }
        let ps = route_splines(ctx, g, st, gi, p, et == EDGETYPE_SPLINE);
        if ps.is_empty() {
            return Ok(0);
        }
        clip_and_install(ctx, g, st, sp, gi, ei, st.edge[ei].head, &ps)?;
    }
    Ok(0)
}
fn left_of(p1: Pt, p2: Pt, p3: Pt) -> bool {
    (p1.1 - p2.1) * (p3.0 - p2.0) - (p3.1 - p2.1) * (p1.0 - p2.0) > 0.0
}
fn make_line_edge(
    st: &mut DotState,
    gi: GraphIx,
    fe: EdgeIx,
    points: &mut Vec<Pt>,
) -> (usize, VNodeId) {
    let mut e = fe;
    while st.edge[e].edge_type != NORMAL {
        e = st.edge[e].to_orig.expect("makeLineEdge: chain escapes");
    }
    let hn = st.edge[e].head;
    let tn = st.edge[e].tail;
    let delr = (st.node[hn].rank - st.node[tn].rank).abs();
    if delr == 1
        || (delr == 2 && st.root_has_labels & crate::cgraph::model::has_labels::EDGE_LABEL != 0)
    {
        return (0, hn);
    }
    let (hp, startp, endp) = if st.edge[fe].tail == st.edge[e].tail {
        (
            hn,
            (
                st.node[tn].coord.0 + st.edge[e].tail_port.p.0,
                st.node[tn].coord.1 + st.edge[e].tail_port.p.1,
            ),
            (
                st.node[hn].coord.0 + st.edge[e].head_port.p.0,
                st.node[hn].coord.1 + st.edge[e].head_port.p.1,
            ),
        )
    } else {
        (
            tn,
            (
                st.node[hn].coord.0 + st.edge[e].head_port.p.0,
                st.node[hn].coord.1 + st.edge[e].head_port.p.1,
            ),
            (
                st.node[tn].coord.0 + st.edge[e].tail_port.p.0,
                st.node[tn].coord.1 + st.edge[e].tail_port.p.1,
            ),
        )
    };
    if let Some(label) = st.edge[e].label.as_ref() {
        let dimen = label.dimen;
        let (width, height) = if st.graph(gi).flip() {
            (dimen.1, dimen.0)
        } else {
            (dimen.0, dimen.1)
        };
        let mut lp = label.pos;
        if left_of(endp, startp, lp) {
            lp.0 += width / 2.0;
            lp.1 -= height / 2.0;
        } else {
            lp.0 -= width / 2.0;
            lp.1 += height / 2.0;
        }
        points.push(startp);
        points.push(startp);
        points.push(lp);
        points.push(lp);
        points.push(lp);
        points.push(endp);
        points.push(endp);
        (7, hp)
    } else {
        points.push(startp);
        points.push(startp);
        points.push(endp);
        points.push(endp);
        (4, hp)
    }
}
fn place_port_labels(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
) -> Result<(), LayoutFailure> {
    let head_or_tail = g.attr_def(&[], AttrCat::Edge, "headlabel").is_some()
        || g.attr_def(&[], AttrCat::Edge, "taillabel").is_some();
    let angle_or_dist = g.attr_def(&[], AttrCat::Edge, "labelangle").is_some()
        || g.attr_def(&[], AttrCat::Edge, "labeldistance").is_some();
    if head_or_tail && angle_or_dist {
        for n in 0..st.n_real_nodes {
            if g.attr_def(&[], AttrCat::Edge, "headlabel").is_some() {
                for e in state::graph_in_edges(st, g, DOT_ROOT, n) {
                    if st.edge[e].head_label.is_some() {
                        super::postproc::place_portlabel(ctx, g, st, e, true);
                        if let Some(l) = st.edge[e].head_label.clone() {
                            update_bb(st, gi, &l);
                        }
                    }
                }
            }
            if g.attr_def(&[], AttrCat::Edge, "taillabel").is_some() {
                for e in state::root_out_edges(st, g, n) {
                    if st.edge[e].tail_label.is_some() {
                        if super::postproc::place_portlabel(ctx, g, st, e, false) {
                            if let Some(l) = st.edge[e].tail_label.clone() {
                                update_bb(st, gi, &l);
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(())
}
fn ortho_edges(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    sp: &SplineInfoTbl,
    gi: GraphIx,
) -> Result<(), LayoutFailure> {
    let members = state::members_of(st, g, gi);
    let mut node_ix = vec![usize::MAX; st.node.len()];
    let mut coords: Vec<Pt> = Vec::with_capacity(members.len());
    let mut sizes: Vec<(f64, f64)> = Vec::with_capacity(members.len());
    for &n in &members {
        node_ix[n] = coords.len();
        coords.push(st.node[n].coord);
        sizes.push((st.node[n].lw + st.node[n].rw, st.node[n].ht));
    }
    let tails: Vec<usize> = g.edges.iter().map_collect(|e| node_ix[e.tail]);
    let heads: Vec<usize> = g.edges.iter().map_collect(|e| node_ix[e.head]);
    let tail_pt: Vec<Pt> = g
        .edges
        .iter()
        .enumerate()
        .map_collect(|(i, e)| match node_ix[e.tail] {
            usize::MAX => (0.0, 0.0),
            t => (
                coords[t].0 + st.edge[i].tail_port.p.0,
                coords[t].1 + st.edge[i].tail_port.p.1,
            ),
        });
    let head_pt: Vec<Pt> = g
        .edges
        .iter()
        .enumerate()
        .map_collect(|(i, e)| match node_ix[e.head] {
            usize::MAX => (0.0, 0.0),
            h => (
                coords[h].0 + st.edge[i].head_port.p.0,
                coords[h].1 + st.edge[i].head_port.p.1,
            ),
        });
    let mut walk: Vec<usize> = Vec::with_capacity(g.edges.len());
    for n in &members {
        for i in state::graph_out_edges(st, g, gi, *n) {
            walk.push(i);
        }
    }
    let input = crate::layout::support::ortho::OrthoInput {
        coords: &coords,
        sizes: &sizes,
        tails: &tails,
        heads: &heads,
        tail_pt: &tail_pt,
        head_pt: &head_pt,
        edges: &walk,
    };
    let Some(routes) = crate::layout::support::ortho::ortho_routes(&input) else {
        return Ok(());
    };
    for (rte, poly) in routes.poly.iter().enumerate() {
        if let Some(ps) = poly {
            let ei = routes.edge_of[rte];
            let hn = st.edge[ei].head;
            clip_and_install_ortho(ctx, g, st, sp, gi, ei, hn, ps)?;
        }
    }
    Ok(())
}
fn make_straight_edges(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    sp: &SplineInfoTbl,
    gi: GraphIx,
    edge_list: &[EdgeIx],
    et: u16,
) -> Result<(), LayoutFailure> {
    let e0 = edge_list[0];
    let n = st.edge[e0].tail;
    let head = st.edge[e0].head;
    let p0 = (
        st.node[n].coord.0 + st.edge[e0].tail_port.p.0,
        st.node[n].coord.1 + st.edge[e0].tail_port.p.1,
    );
    let p3 = (
        st.node[head].coord.0 + st.edge[e0].head_port.p.0,
        st.node[head].coord.1 + st.edge[e0].head_port.p.1,
    );
    let mut dumb: [Pt; 4] = [p0, p0, p3, p3];
    if edge_list.len() == 1 || ctx.concentrate {
        if et == EDGETYPE_CURVED {
            let nodes: Vec<usize> = state::members_of(st, g, gi);
            let bb = st.graph(gi).bb;
            let centroid = crate::layout::support::cycles::cycle_centroid(
                g,
                &nodes,
                &mut |x| st.node[x].coord,
                e0,
                bb,
            );
            crate::layout::support::cycles::bend(&mut dumb, centroid);
        }
        clip_and_install(ctx, g, st, sp, gi, e0, head, &dumb)?;
        return Ok(());
    }
    let del: Pt;
    if crate::common::postproc::approx_eqpt(dumb[0], dumb[3], 0.001) {
        dumb[1] = dumb[0];
        dumb[2] = dumb[3];
        del = (0.0, 0.0);
    } else {
        let perp = (dumb[0].1 - dumb[3].1, dumb[3].0 - dumb[0].0);
        let l_perp = perp.0.hypot(perp.1);
        let xstep = st.graph(DOT_ROOT).nodesep as i64;
        let dx = (xstep * (edge_list.len() as i64 - 1)) / 2;
        let dxf = dx as f64;
        dumb[1].0 = dumb[0].0 + dxf * perp.0 / l_perp;
        dumb[1].1 = dumb[0].1 + dxf * perp.1 / l_perp;
        dumb[2].0 = dumb[3].0 + dxf * perp.0 / l_perp;
        dumb[2].1 = dumb[3].1 + dxf * perp.1 / l_perp;
        del = (
            -(xstep as f64) * perp.0 / l_perp,
            -(xstep as f64) * perp.1 / l_perp,
        );
    }
    for &e in edge_list {
        let dumber: [Pt; 4] = if st.edge[e].head == head {
            dumb
        } else {
            [dumb[3], dumb[2], dumb[1], dumb[0]]
        };
        clip_and_install(ctx, g, st, sp, gi, e, st.edge[e].head, &dumber)?;
        dumb[1] = (dumb[1].0 + del.0, dumb[1].1 + del.1);
        dumb[2] = (dumb[2].0 + del.0, dumb[2].1 + del.1);
    }
    Ok(())
}
fn make_regular_edge(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    sp: &mut SplineInfoTbl,
    p: &mut Path,
    edges: &[EdgeIx],
    et: u16,
) -> Result<(), LayoutFailure> {
    let mut pointfs: Vec<Pt> = Vec::new();
    let mut sl: i32 = 0;
    let first = edges[0];
    let mut hackflag = false;
    let mut e: EdgeIx;
    let fwdedgeb: EdgeIx;
    if (st.node[st.edge[first].tail].rank - st.node[st.edge[first].head].rank).abs() > 1 {
        let fa = clone_detached(st, first);
        if st.edge[first].tree_index & BWDEDGE != 0 {
            fwdedgeb = make_fwd_edge(st, first);
            st.edge[fa].tail = st.edge[first].head;
            st.edge[fa].tail_port = st.edge[first].head_port.clone();
        } else {
            fwdedgeb = clone_detached(st, first);
        }
        let mut le = getmainedge(st, first);
        while let Some(tv) = st.edge[le].to_virt {
            le = tv;
        }
        st.edge[fa].head = st.edge[le].head;
        st.edge[fa].head_port.defined = false;
        st.edge[fa].edge_type = VIRTUAL;
        st.edge[fa].head_port.p = (0.0, 0.0);
        st.edge[fa].to_orig = Some(first);
        e = fa;
        hackflag = true;
    } else if st.edge[first].tree_index & BWDEDGE != 0 {
        e = make_fwd_edge(st, first);
        fwdedgeb = e;
    } else {
        e = first;
        fwdedgeb = e;
    }
    let fe = e;
    #[allow(
        unused_assignments,
        reason = "C leaves `tn` uninitialized on the makeLineEdge path"
    )]
    let mut tn: VNodeId;
    let mut hn: VNodeId;
    let mut line_done = false;
    if et == EDGETYPE_LINE {
        let (pn, h) = make_line_edge(st, gi, fe, &mut pointfs);
        line_done = pn != 0;
        hn = h;
    } else {
        hn = st.edge[fe].head;
    }
    if !line_done {
        let is_spline = et == EDGETYPE_SPLINE;
        let mut boxes: Vec<BoxF> = Vec::new();
        let mut segfirst = e;
        tn = st.edge[e].tail;
        hn = st.edge[e].head;
        let b0 = maximal_bbox(st, gi, &*sp, tn, None, Some(e));
        let mut tend = PathEnd {
            nb: b0,
            ..PathEnd::default()
        };
        beginpath(
            ctx,
            g,
            st,
            gi,
            p,
            e,
            REGULAREDGE,
            &mut tend,
            spline_merge(st, tn),
        )?;
        let mut b = b0;
        b.ur.1 = tend.boxes[tend.boxes.len() - 1].ur.1;
        b.ll.1 = tend.boxes[tend.boxes.len() - 1].ll.1;
        let b = makeregularend(
            b,
            SIDE_BOTTOM,
            st.node[tn].coord.1 - st.graph(gi).rank[st.node[tn].rank].ht1,
        );
        if b.ll.0 < b.ur.0 && b.ll.1 < b.ur.1 {
            tend.boxes.push(b);
        }
        let mut smode = false;
        let mut si = false;
        while st.node[hn].node_type == VIRTUAL && !spline_merge(st, hn) {
            boxes.push(rank_box(st, gi, sp, st.node[tn].rank));
            if !smode {
                sl = straight_len(st, hn);
                let thresh =
                    if st.root_has_labels & crate::cgraph::model::has_labels::EDGE_LABEL != 0 {
                        4 + 1
                    } else {
                        2 + 1
                    };
                if sl >= thresh {
                    smode = true;
                    si = true;
                    sl -= 2;
                }
            }
            let next_out = st.node[hn].out.first().copied();
            if (!smode || si) && next_out.is_some() {
                si = false;
                boxes.push(maximal_bbox(st, gi, &*sp, hn, Some(e), next_out));
                e = next_out.expect("checked");
                tn = st.edge[e].tail;
                hn = st.edge[e].head;
                continue;
            }
            let mut hend = PathEnd {
                nb: maximal_bbox(st, gi, &*sp, hn, Some(e), next_out),
                ..PathEnd::default()
            };
            endpath(
                ctx,
                g,
                st,
                gi,
                p,
                e,
                REGULAREDGE,
                &mut hend,
                spline_merge(st, st.edge[e].head),
            )?;
            let b = makeregularend(
                *hend.boxes.last().expect("endpath filled boxes"),
                SIDE_TOP,
                st.node[hn].coord.1 + st.graph(gi).rank[st.node[hn].rank].ht2,
            );
            if b.ll.0 < b.ur.0 && b.ll.1 < b.ur.1 {
                hend.boxes.push(b);
            }
            p.end.theta = std::f64::consts::PI / 2.0;
            p.end.constrained = true;
            completeregularpath(ctx, g, st, p, segfirst, e, &mut tend, &mut hend, &boxes)?;
            let ps = route_splines(ctx, g, st, gi, p, is_spline);
            let mut ps = ps;
            if !is_spline && et == EDGETYPE_LINE && ps.len() > 4 {
                ps[1] = ps[0];
                let last = ps[ps.len() - 1];
                ps[2] = last;
                ps[3] = last;
                ps.truncate(4);
            }
            if ps.is_empty() {
                return Ok(());
            }
            for pt in &ps {
                pointfs.push(*pt);
            }
            let straight_e = st.node[hn].out.first().copied();
            let e_next = straight_e.map(|next| straight_path(st, next, sl, &mut pointfs));
            recover_slack(st, segfirst, p);
            let Some(e_next) = e_next else {
                return Ok(());
            };
            e = e_next;
            segfirst = e;
            tn = st.edge[e].tail;
            hn = st.edge[e].head;
            boxes.clear();
            tend = PathEnd {
                nb: maximal_bbox(st, gi, &*sp, tn, Some(st.node[tn].inn[0]), Some(e)),
                ..PathEnd::default()
            };
            beginpath(
                ctx,
                g,
                st,
                gi,
                p,
                e,
                REGULAREDGE,
                &mut tend,
                spline_merge(st, tn),
            )?;
            let b = makeregularend(
                *tend.boxes.last().expect("beginpath filled boxes"),
                SIDE_BOTTOM,
                st.node[tn].coord.1 - st.graph(gi).rank[st.node[tn].rank].ht1,
            );
            if b.ll.0 < b.ur.0 && b.ll.1 < b.ur.1 {
                tend.boxes.push(b);
            }
            p.start.theta = -std::f64::consts::PI / 2.0;
            p.start.constrained = true;
            smode = false;
        }
        boxes.push(rank_box(st, gi, sp, st.node[tn].rank));
        let hb = maximal_bbox(st, gi, &*sp, hn, Some(e), None);
        let mut hend = PathEnd {
            nb: hb,
            ..PathEnd::default()
        };
        endpath(
            ctx,
            g,
            st,
            gi,
            p,
            if hackflag { fwdedgeb } else { e },
            REGULAREDGE,
            &mut hend,
            spline_merge(st, st.edge[e].head),
        )?;
        let mut b = hb;
        b.ur.1 = hend.boxes[hend.boxes.len() - 1].ur.1;
        b.ll.1 = hend.boxes[hend.boxes.len() - 1].ll.1;
        let b = makeregularend(
            b,
            SIDE_TOP,
            st.node[hn].coord.1 + st.graph(gi).rank[st.node[hn].rank].ht2,
        );
        if b.ll.0 < b.ur.0 && b.ll.1 < b.ur.1 {
            hend.boxes.push(b);
        }
        completeregularpath(ctx, g, st, p, segfirst, e, &mut tend, &mut hend, &boxes)?;
        let ps = route_splines(ctx, g, st, gi, p, is_spline);
        let mut ps = ps;
        if et == EDGETYPE_LINE && ps.len() > 4 {
            ps[1] = ps[0];
            let last = ps[ps.len() - 1];
            ps[2] = last;
            ps[3] = last;
            ps.truncate(4);
        }
        if ps.is_empty() {
            return Ok(());
        }
        for pt in &ps {
            pointfs.push(*pt);
        }
        recover_slack(st, segfirst, p);
        hn = if hackflag {
            st.edge[fwdedgeb].head
        } else {
            st.edge[e].head
        };
    }
    if edges.len() == 1 {
        clip_and_install(ctx, g, st, sp, gi, fe, hn, &pointfs)?;
        return Ok(());
    }
    let dx = sp.multisep * (edges.len() - 1) as f64 / 2.0;
    for k in 1..pointfs.len() - 1 {
        pointfs[k].0 -= dx;
    }
    let mut pointfs2 = pointfs.clone();
    clip_and_install(ctx, g, st, sp, gi, fe, hn, &pointfs2)?;
    for &ej in &edges[1..] {
        let mut e = ej;
        if st.edge[e].tree_index & BWDEDGE != 0 {
            e = make_fwd_edge(st, e);
        }
        for k in 1..pointfs.len() - 1 {
            pointfs[k].0 += sp.multisep;
        }
        pointfs2.clone_from(&pointfs);
        clip_and_install(ctx, g, st, sp, gi, e, st.edge[e].head, &pointfs2)?;
    }
    Ok(())
}
fn completeregularpath(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    p: &mut Path,
    first: EdgeIx,
    last: EdgeIx,
    tendp: &mut PathEnd,
    hendp: &mut PathEnd,
    boxes: &[BoxF],
) -> Result<(), LayoutFailure> {
    let uleft = top_bound(st, first, -1);
    let uright = top_bound(st, first, 1);
    if let Some(u) = uleft
        && !getsplinepoints(ctx, st, g, u)
    {
        return Ok(());
    }
    if let Some(u) = uright
        && !getsplinepoints(ctx, st, g, u)
    {
        return Ok(());
    }
    let lleft = bot_bound(st, last, -1);
    let lright = bot_bound(st, last, 1);
    if let Some(l) = lleft
        && !getsplinepoints(ctx, st, g, l)
    {
        return Ok(());
    }
    if let Some(l) = lright
        && !getsplinepoints(ctx, st, g, l)
    {
        return Ok(());
    }
    for b in &tendp.boxes {
        add_box(p, *b);
    }
    let fb = p.boxes.len().wrapping_add(1);
    let lb = fb.wrapping_add(boxes.len()).wrapping_sub(3);
    for b in boxes.iter() {
        add_box(p, *b);
    }
    for b in hendp.boxes.iter().rev() {
        add_box(p, *b);
    }
    adjustregularpath(p, fb, lb);
    Ok(())
}
fn makeregularend(b: BoxF, side: i32, y: f64) -> BoxF {
    debug_assert!(
        side == SIDE_BOTTOM || side == SIDE_TOP,
        "dotsplines.c:1960 assert(side == BOTTOM || side == TOP)"
    );
    if side == SIDE_BOTTOM {
        BoxF {
            ll: (b.ll.0, y),
            ur: (b.ur.0, b.ll.1),
        }
    } else {
        BoxF {
            ll: (b.ll.0, b.ur.1),
            ur: (b.ur.0, y),
        }
    }
}
fn adjustregularpath(p: &mut Path, fb: usize, lb: usize) {
    let end = lb.wrapping_add(1);
    let mut i = fb.wrapping_sub(1);
    while i < end && i < p.boxes.len() {
        let bp1 = &mut p.boxes[i];
        if i.wrapping_sub(fb) % 2 == 0 {
            if bp1.ll.0 >= bp1.ur.0 {
                let x = (bp1.ll.0 + bp1.ur.0) / 2.0;
                bp1.ll.0 = x - HALFMINW;
                bp1.ur.0 = x + HALFMINW;
            }
        } else if bp1.ll.0 + MINW > bp1.ur.0 {
            let x = (bp1.ll.0 + bp1.ur.0) / 2.0;
            bp1.ll.0 = x - HALFMINW;
            bp1.ur.0 = x + HALFMINW;
        }
        i = i.wrapping_add(1);
    }
    let nbox = p.boxes.len();
    for i in 0..nbox.saturating_sub(1) {
        let (ll1, ur1) = (p.boxes[i].ll.0, p.boxes[i].ur.0);
        if i >= fb && i <= lb && i.wrapping_sub(fb) % 2 == 0 {
            if ll1 + MINW > p.boxes[i + 1].ur.0 {
                p.boxes[i + 1].ur.0 = ll1 + MINW;
            }
            if ur1 - MINW < p.boxes[i + 1].ll.0 {
                p.boxes[i + 1].ll.0 = ur1 - MINW;
            }
        } else if i + 1 >= fb && i < lb && i.wrapping_add(1).wrapping_sub(fb) % 2 == 0 {
            if ll1 + MINW > p.boxes[i + 1].ur.0 {
                p.boxes[i].ll.0 = p.boxes[i + 1].ur.0 - MINW;
            }
            if ur1 - MINW < p.boxes[i + 1].ll.0 {
                p.boxes[i].ur.0 = p.boxes[i + 1].ll.0 + MINW;
            }
        }
    }
}
fn rank_box(st: &mut DotState, gi: GraphIx, sp: &mut SplineInfoTbl, r: i32) -> BoxF {
    let mut b = sp.rank_box[r as usize];
    if b.ll.0 == b.ur.0 {
        let left0 = st.graph(gi).rank[r].v[0];
        let left1 = st.graph(gi).rank[r + 1].v[0];
        b.ll.0 = sp.left_bound;
        b.ll.1 = st.node[left1].coord.1 + st.graph(gi).rank[r + 1].ht2;
        b.ur.0 = sp.right_bound;
        b.ur.1 = st.node[left0].coord.1 - st.graph(gi).rank[r].ht1;
        sp.rank_box[r as usize] = b;
    }
    b
}
fn straight_len(st: &DotState, n: VNodeId) -> i32 {
    let mut cnt = 0;
    let mut v = n;
    while !st.node[v].out.is_empty() {
        v = st.edge[st.node[v].out[0]].head;
        if st.node[v].node_type != VIRTUAL {
            break;
        }
        if st.node[v].out.len() != 1 || st.node[v].inn.len() != 1 {
            break;
        }
        if st.node[v].coord.0 != st.node[n].coord.0 {
            break;
        }
        cnt += 1;
    }
    cnt
}
fn straight_path(st: &mut DotState, e: EdgeIx, cnt: i32, plist: &mut Vec<Pt>) -> EdgeIx {
    let mut f = e;
    let mut cnt = cnt;
    while cnt > 0 {
        cnt -= 1;
        f = st.node[st.edge[f].head].out[0];
    }
    debug_assert!(
        !plist.is_empty(),
        "dotsplines.c:2054 assert(!LIST_IS_EMPTY(plist))"
    );
    let last = *plist.last().expect("checked");
    plist.push(last);
    plist.push(last);
    f
}
fn recover_slack(st: &mut DotState, e: EdgeIx, p: &Path) {
    let mut b = 0usize;
    let mut vn = st.edge[e].head;
    while st.node[vn].node_type == VIRTUAL && !spline_merge(st, vn) {
        while b < p.boxes.len() && p.boxes[b].ll.1 > st.node[vn].coord.1 {
            b += 1;
        }
        if b >= p.boxes.len() {
            break;
        }
        if p.boxes[b].ur.1 < st.node[vn].coord.1 {
            if st.node[vn].out.is_empty() {
                break;
            }
            vn = st.edge[st.node[vn].out[0]].head;
            continue;
        }
        if st.node[vn].label.is_some() {
            resize_vn(
                st,
                vn,
                p.boxes[b].ll.0,
                p.boxes[b].ur.0,
                p.boxes[b].ur.0 + st.node[vn].rw,
            );
        } else {
            resize_vn(
                st,
                vn,
                p.boxes[b].ll.0,
                (p.boxes[b].ll.0 + p.boxes[b].ur.0) / 2.0,
                p.boxes[b].ur.0,
            );
        }
        if st.node[vn].out.is_empty() {
            break;
        }
        vn = st.edge[st.node[vn].out[0]].head;
    }
}
fn resize_vn(st: &mut DotState, vn: VNodeId, lx: f64, cx: f64, rx: f64) {
    st.node[vn].coord.0 = cx;
    st.node[vn].lw = cx - lx;
    st.node[vn].rw = rx - cx;
}
fn top_bound(st: &DotState, e: EdgeIx, side: i32) -> Option<EdgeIx> {
    let mut ans: Option<EdgeIx> = None;
    let tail = st.edge[e].tail;
    for &f in &st.node[tail].out {
        if side * (st.node[st.edge[f].head].order - st.node[st.edge[e].head].order) <= 0 {
            continue;
        }
        if st.edge[f].spl.is_none()
            && match st.edge[f].to_orig {
                None => true,
                Some(o) => st.edge[o].spl.is_none(),
            }
        {
            continue;
        }
        let better = match ans {
            None => true,
            Some(a) => side * (st.node[st.edge[a].head].order - st.node[st.edge[f].head].order) > 0,
        };
        if better {
            ans = Some(f);
        }
    }
    ans
}
fn bot_bound(st: &DotState, e: EdgeIx, side: i32) -> Option<EdgeIx> {
    let mut ans: Option<EdgeIx> = None;
    let head = st.edge[e].head;
    for &f in &st.node[head].inn {
        if side * (st.node[st.edge[f].tail].order - st.node[st.edge[e].tail].order) <= 0 {
            continue;
        }
        if st.edge[f].spl.is_none()
            && match st.edge[f].to_orig {
                None => true,
                Some(o) => st.edge[o].spl.is_none(),
            }
        {
            continue;
        }
        let better = match ans {
            None => true,
            Some(a) => side * (st.node[st.edge[a].tail].order - st.node[st.edge[f].tail].order) > 0,
        };
        if better {
            ans = Some(f);
        }
    }
    ans
}
fn cl_vninside(st: &DotState, cl: GraphIx, n: VNodeId) -> bool {
    let bb = st.graph(cl).bb;
    between(bb.0.0, st.node[n].coord.0, bb.1.0) && between(bb.0.1, st.node[n].coord.1, bb.1.1)
}
fn between(a: f64, x: f64, b: f64) -> bool {
    a <= x && x <= b
}
fn real_cluster(st: &DotState, gi: GraphIx, n: VNodeId) -> Option<GraphIx> {
    match st.node[n].clust {
        Some(c) if c == gi => None,
        other => other,
    }
}
fn cl_bound(st: &DotState, gi: GraphIx, n: VNodeId, adj: VNodeId) -> Option<GraphIx> {
    let mut rv: Option<GraphIx> = None;
    let (tcl, hcl) = if st.node[n].node_type == NORMAL || st.node[n].out.is_empty() {
        (st.node[n].clust, st.node[n].clust)
    } else {
        let orig = st.edge[st.node[n].out[0]]
            .to_orig
            .expect("cl_bound: vnode out-edge orig");
        (
            st.node[st.edge[orig].tail].clust,
            st.node[st.edge[orig].head].clust,
        )
    };
    let differs = |cl: Option<GraphIx>| -> bool {
        matches!(cl, Some(cl) if Some(cl) != tcl && Some(cl) != hcl)
    };
    if st.node[adj].node_type == NORMAL {
        let cl = real_cluster(st, gi, adj);
        if differs(cl) {
            rv = cl;
        }
    } else if !st.node[adj].out.is_empty() {
        let orig = st.edge[st.node[adj].out[0]]
            .to_orig
            .expect("cl_bound: vnode out-edge orig");
        let cl = real_cluster(st, gi, st.edge[orig].tail);
        if differs(cl) && cl.is_some_and(|c| cl_vninside(st, c, adj)) {
            rv = cl;
        } else {
            let cl = real_cluster(st, gi, st.edge[orig].head);
            if differs(cl) && cl.is_some_and(|c| cl_vninside(st, c, adj)) {
                rv = cl;
            }
        }
    }
    rv
}
fn maximal_bbox(
    st: &mut DotState,
    gi: GraphIx,
    sp: &SplineInfoTbl,
    vn: VNodeId,
    ie: Option<EdgeIx>,
    oe: Option<EdgeIx>,
) -> BoxF {
    let mut rv = BoxF::default();
    let mut b = st.node[vn].coord.0 - st.node[vn].lw - FUDGE;
    if let Some(left) = neighbor(st, gi, vn, ie, oe, -1) {
        if let Some(left_cl) = cl_bound(st, gi, vn, left) {
            let nb = st.graph(left_cl).bb.1.0 + sp.splinesep;
            if nb < b {
                b = nb;
            }
        } else {
            let mut nb = st.node[left].coord.0 + st.node[left].mval;
            if st.node[left].node_type == NORMAL {
                nb += st.graph(gi).nodesep as f64 / 2.0;
            } else {
                nb += sp.splinesep;
            }
            if nb < b {
                b = nb;
            }
        }
        rv.ll.0 = b.round();
    } else {
        rv.ll.0 = b.round().min(sp.left_bound);
    }
    if st.node[vn].node_type == VIRTUAL && st.node[vn].label.is_some() {
        b = st.node[vn].coord.0 + 10.0;
    } else {
        b = st.node[vn].coord.0 + st.node[vn].rw + FUDGE;
    }
    if let Some(right) = neighbor(st, gi, vn, ie, oe, 1) {
        if let Some(right_cl) = cl_bound(st, gi, vn, right) {
            let nb = st.graph(right_cl).bb.0.0 - sp.splinesep;
            if nb > b {
                b = nb;
            }
        } else {
            let mut nb = st.node[right].coord.0 - st.node[right].lw;
            if st.node[right].node_type == NORMAL {
                nb -= st.graph(gi).nodesep as f64 / 2.0;
            } else {
                nb -= sp.splinesep;
            }
            if nb > b {
                b = nb;
            }
        }
        rv.ur.0 = b.round();
    } else {
        rv.ur.0 = b.round().max(sp.right_bound);
    }
    if st.node[vn].node_type == VIRTUAL && st.node[vn].label.is_some() {
        rv.ur.0 -= st.node[vn].rw;
        if rv.ur.0 < rv.ll.0 {
            rv.ur.0 = st.node[vn].coord.0;
        }
    }
    rv.ll.1 = st.node[vn].coord.1 - st.graph(gi).rank[st.node[vn].rank].ht1;
    rv.ur.1 = st.node[vn].coord.1 + st.graph(gi).rank[st.node[vn].rank].ht2;
    rv
}
fn neighbor(
    st: &DotState,
    gi: GraphIx,
    vn: VNodeId,
    ie: Option<EdgeIx>,
    oe: Option<EdgeIx>,
    dir: i32,
) -> Option<VNodeId> {
    let rank_i = st.node[vn].rank;
    let rank_n = st.graph(gi).rank[rank_i].n;
    let mut rv: Option<VNodeId> = None;
    let mut i = st.node[vn].order + dir;
    while i >= 0 && i < rank_n {
        let n = st.graph(gi).rank[rank_i].v[i as usize];
        if st.node[n].node_type == VIRTUAL && st.node[n].label.is_some() {
            rv = Some(n);
            break;
        }
        if st.node[n].node_type == NORMAL {
            rv = Some(n);
            break;
        }
        if !pathscross(st, n, vn, ie, oe) {
            rv = Some(n);
            break;
        }
        i += dir;
    }
    rv
}
fn pathscross(
    st: &DotState,
    n0: VNodeId,
    n1: VNodeId,
    ie1: Option<EdgeIx>,
    oe1: Option<EdgeIx>,
) -> bool {
    let order = (st.node[n0].order > st.node[n1].order) as i32;
    if st.node[n0].out.len() != 1 && st.node[n1].out.len() != 1 {
        return false;
    }
    if st.node[n0].out.len() == 1
        && let Some(e1_0) = oe1
    {
        let mut e0 = st.node[n0].out[0];
        let mut e1 = e1_0;
        for _cnt in 0..2 {
            let na = st.edge[e0].head;
            let nb = st.edge[e1].head;
            if na == nb {
                break;
            }
            if order != (st.node[na].order > st.node[nb].order) as i32 {
                return true;
            }
            if st.node[na].out.len() != 1 || st.node[na].node_type == NORMAL {
                break;
            }
            e0 = st.node[na].out[0];
            if st.node[nb].out.len() != 1 || st.node[nb].node_type == NORMAL {
                break;
            }
            e1 = st.node[nb].out[0];
        }
    }
    if st.node[n0].inn.len() == 1
        && let Some(e1_0) = ie1
    {
        let mut e0 = st.node[n0].inn[0];
        let mut e1 = e1_0;
        for _cnt in 0..2 {
            let na = st.edge[e0].tail;
            let nb = st.edge[e1].tail;
            if na == nb {
                break;
            }
            if order != (st.node[na].order > st.node[nb].order) as i32 {
                return true;
            }
            if st.node[na].inn.len() != 1 || st.node[na].node_type == NORMAL {
                break;
            }
            e0 = st.node[na].inn[0];
            if st.node[nb].inn.len() != 1 || st.node[nb].node_type == NORMAL {
                break;
            }
            e1 = st.node[nb].inn[0];
        }
    }
    false
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::cgraph::model::Bezier;
    #[test]
    fn portcmp_orders_by_defined_then_x_then_y() {
        let undef = crate::common::shape::Port::center();
        let at = |x: f64, y: f64| crate::common::shape::Port {
            p: (x, y),
            defined: true,
            ..crate::common::shape::Port::center()
        };
        assert_eq!(portcmp(&undef, &undef), Ordering::Equal);
        assert_eq!(portcmp(&at(0.0, 0.0), &undef), Ordering::Greater);
        assert_eq!(portcmp(&undef, &at(0.0, 0.0)), Ordering::Less);
        assert_eq!(portcmp(&at(1.0, 9.0), &at(2.0, 0.0)), Ordering::Less);
        assert_eq!(portcmp(&at(2.0, 9.0), &at(1.0, 0.0)), Ordering::Greater);
        assert_eq!(portcmp(&at(1.0, 2.0), &at(1.0, 3.0)), Ordering::Less);
        assert_eq!(portcmp(&at(1.0, 3.0), &at(1.0, 2.0)), Ordering::Greater);
        assert_eq!(portcmp(&at(1.0, 2.0), &at(1.0, 2.0)), Ordering::Equal);
    }
    #[test]
    fn makeregularend_fills_from_the_box_side() {
        let b = BoxF {
            ll: (10.0, 20.0),
            ur: (30.0, 40.0),
        };
        assert_eq!(
            makeregularend(b, SIDE_BOTTOM, 5.0),
            BoxF {
                ll: (10.0, 5.0),
                ur: (30.0, 20.0)
            }
        );
        assert_eq!(
            makeregularend(b, SIDE_TOP, 55.0),
            BoxF {
                ll: (10.0, 40.0),
                ur: (30.0, 55.0)
            }
        );
    }
    #[test]
    fn adjustregularpath_widens_a_degenerate_box() {
        let mut p = Path {
            boxes: vec![
                BoxF {
                    ll: (0.0, 0.0),
                    ur: (100.0, 10.0),
                },
                BoxF {
                    ll: (50.0, 10.0),
                    ur: (50.0, 20.0),
                },
                BoxF {
                    ll: (0.0, 20.0),
                    ur: (100.0, 30.0),
                },
            ],
            ..Path::default()
        };
        adjustregularpath(&mut p, 2, 2);
        assert_eq!(p.boxes[1].ur.0 - p.boxes[1].ll.0, MINW);
    }
    #[test]
    fn adjustregularpath_wrapped_lb_is_a_no_op() {
        let wide = BoxF {
            ll: (-1000.0, 0.0),
            ur: (1000.0, 10.0),
        };
        let mut p = Path {
            boxes: vec![wide, wide],
            ..Path::default()
        };
        adjustregularpath(&mut p, 1, 1usize.wrapping_add(1).wrapping_sub(3));
        assert_eq!(p.boxes[0].ll.0, -1000.0);
        assert_eq!(p.boxes[1].ur.0, 1000.0);
    }
    #[test]
    fn swap_spline_reverses_points_and_arrows() {
        let mut s = Splines {
            list: vec![
                Bezier {
                    list: vec![(0.0, 0.0), (1.0, 0.0), (2.0, 0.0), (3.0, 0.0)],
                    sflag: 7,
                    eflag: 9,
                    sp: (1.0, 1.0),
                    ep: (2.0, 2.0),
                },
                Bezier {
                    list: vec![(3.0, 0.0), (4.0, 0.0), (5.0, 0.0), (6.0, 0.0)],
                    sflag: 0,
                    eflag: 0,
                    sp: (3.0, 3.0),
                    ep: (4.0, 4.0),
                },
            ],
            bb: ((0.0, 0.0), (6.0, 4.0)),
        };
        swap_spline(&mut s);
        assert_eq!(s.list[0].list[0], (6.0, 0.0));
        assert_eq!(s.list[0].list[3], (3.0, 0.0));
        assert_eq!((s.list[0].sflag, s.list[0].eflag), (0, 0));
        assert_eq!((s.list[0].sp, s.list[0].ep), ((4.0, 4.0), (3.0, 3.0)));
        assert_eq!(s.list[1].list[0], (3.0, 0.0));
        assert_eq!((s.list[1].sflag, s.list[1].eflag), (9, 7));
    }
    fn two_node_state() -> DotState {
        let mut st = DotState::new();
        st.graphs.push(state::GraphInfo::default());
        st.node.push(state::NodeInfo::default());
        st.node.push(state::NodeInfo::default());
        st.node[0].rank = 0;
        st.node[1].rank = 2;
        st.node[1].order = 1;
        st.node[0].coord = (0.0, 0.0);
        st.node[1].coord = (10.0, 0.0);
        st.edge.push(state::EdgeInfo {
            tail: 0,
            head: 1,
            ..state::EdgeInfo::default()
        });
        st
    }
    #[test]
    fn setflags_classifies_edges() {
        let mut st = two_node_state();
        setflags(&mut st, 0, REGULAREDGE, FWDEDGE, MAINGRAPH);
        assert_eq!(st.edge[0].tree_index, REGULAREDGE | FWDEDGE | MAINGRAPH);
        setflags(&mut st, 0, 0, 0, AUXGRAPH);
        assert_eq!(st.edge[0].tree_index, REGULAREDGE | FWDEDGE | AUXGRAPH);
        st.edge[0].head = 0;
        setflags(&mut st, 0, 0, 0, AUXGRAPH);
        assert_eq!(st.edge[0].tree_index, SELFNPEDGE | FWDEDGE | AUXGRAPH);
    }
    #[test]
    fn edge_cmp_ports_swaps_back_edges() {
        let mut st = two_node_state();
        st.edge[0].tail_port = crate::common::shape::Port {
            p: (3.0, 4.0),
            defined: true,
            ..crate::common::shape::Port::center()
        };
        st.edge[0].head_port = crate::common::shape::Port {
            p: (5.0, 6.0),
            defined: true,
            ..crate::common::shape::Port::center()
        };
        st.edge[0].tree_index = FWDEDGE;
        let (t, h) = edge_cmp_ports(&st, 0, 0);
        assert_eq!((t.p, h.p), ((3.0, 4.0), (5.0, 6.0)));
        st.edge[0].tree_index = BWDEDGE;
        let (t, h) = edge_cmp_ports(&st, 0, 0);
        assert_eq!((t.p, h.p), ((5.0, 6.0), (3.0, 4.0)));
        st.edge[0].tree_index = 0;
        st.edge[0].tail_port = crate::common::shape::Port::center();
        st.edge[0].head_port = crate::common::shape::Port::center();
        let mut le = state::EdgeInfo {
            tail: 0,
            head: 1,
            tree_index: FWDEDGE,
            ..state::EdgeInfo::default()
        };
        le.tail_port = crate::common::shape::Port {
            p: (7.0, 8.0),
            defined: true,
            ..crate::common::shape::Port::center()
        };
        le.head_port = crate::common::shape::Port {
            p: (9.0, 10.0),
            defined: true,
            ..crate::common::shape::Port::center()
        };
        st.edge.push(le);
        let (t, h) = edge_cmp_ports(&st, 0, 1);
        assert_eq!((t.p, h.p), ((7.0, 8.0), (9.0, 10.0)));
    }
    #[test]
    fn label_pointer_identity() {
        let mut st = two_node_state();
        assert!(!label_ptr_ne(&st, 0, 0));
        assert_eq!(label_ptr_cmp(&st, 0, 0), Ordering::Equal);
        st.edge[0].label = Some(Box::new(Label::default()));
        st.edge.push(state::EdgeInfo {
            tail: 0,
            head: 1,
            label: Some(Box::new(Label::default())),
            ..state::EdgeInfo::default()
        });
        assert!(!label_ptr_ne(&st, 0, 0));
        assert_eq!(label_ptr_cmp(&st, 0, 0), Ordering::Equal);
        assert!(label_ptr_ne(&st, 0, 1));
        assert_eq!(label_ptr_cmp(&st, 0, 1), Ordering::Less);
    }
    #[test]
    fn left_of_matches_c() {
        assert!(left_of((0.0, 1.0), (0.0, 0.0), (1.0, 0.0)));
        assert!(!left_of((0.0, 1.0), (0.0, 0.0), (-1.0, 0.0)));
    }
    #[test]
    fn beginpath_clears_nbox() {
        let mut g = crate::cgraph::parser::parse_dot("digraph{a->b [tailport=s]}").expect("parse");
        let mut ctx = LayoutCtx::default();
        let mut st = DotState::new();
        crate::layout::dot::dotinit::dot_init_subg(&g, &mut st, &mut ctx);
        crate::layout::dot::dotinit::dot_init_node_edge(&mut g, &mut st, &mut Default::default());
        let mut p = Path {
            boxes: vec![
                BoxF {
                    ll: (1.0, 1.0),
                    ur: (2.0, 2.0)
                };
                5
            ],
            ..Path::default()
        };
        let mut endp = PathEnd {
            nb: BoxF {
                ll: (-27.0, -32.0),
                ur: (27.0, 32.0),
            },
            ..PathEnd::default()
        };
        st.edge[0].tail_port.side = crate::common::shape::SIDE_BOTTOM;
        beginpath(
            &mut ctx,
            &g,
            &mut st,
            0,
            &mut p,
            0,
            REGULAREDGE,
            &mut endp,
            false,
        )
        .expect("beginpath");
        assert_eq!(p.boxes.len(), 0);
        assert_eq!(endp.boxes.len(), 1);
        p.boxes.push(BoxF {
            ll: (0.0, 0.0),
            ur: (9.0, 9.0),
        });
        st.edge[0].tail_port.side = 0;
        beginpath(
            &mut ctx,
            &g,
            &mut st,
            0,
            &mut p,
            0,
            REGULAREDGE,
            &mut endp,
            false,
        )
        .expect("beginpath");
        assert_eq!(p.boxes.len(), 0);
        assert_eq!(endp.boxes.len(), 1);
        let port_p = st.edge[0].tail_port.p;
        assert_eq!(
            endp.boxes[0],
            BoxF {
                ll: (-27.0, -32.0),
                ur: (27.0, port_p.1)
            }
        );
        assert_eq!(endp.sidemask, SIDE_BOTTOM);
        assert_eq!(p.start.p, (0.0, port_p.1 - 1.0), "--P->start.p.y");
        assert!(port_p.0.abs() < 1e-9 && port_p.1 < 0.0);
    }
    #[test]
    fn beginpath_regular_top_side_arm_boxes() {
        let mut g = crate::cgraph::parser::parse_dot("digraph{a -> b}").expect("parse");
        let mut ctx = LayoutCtx::default();
        let mut st = DotState::new();
        crate::layout::dot::dotinit::dot_init_subg(&g, &mut st, &mut ctx);
        crate::layout::dot::dotinit::dot_init_node_edge(&mut g, &mut st, &mut Default::default());
        st.node[0].coord = (100.0, 100.0);
        st.node[0].lw = 27.0;
        st.node[0].rw = 27.0;
        st.node[0].ht = 36.0;
        st.graph_mut(DOT_ROOT).ranksep = 36;
        let mut p = Path::default();
        let mut endp = PathEnd {
            nb: BoxF {
                ll: (73.0, 82.0),
                ur: (127.0, 118.0),
            },
            ..PathEnd::default()
        };
        st.edge[0].tail_port.side = crate::common::shape::SIDE_TOP;
        beginpath(
            &mut ctx,
            &g,
            &mut st,
            0,
            &mut p,
            0,
            REGULAREDGE,
            &mut endp,
            false,
        )
        .expect("beginpath");
        assert_eq!(endp.boxes.len(), 2);
        assert_eq!(endp.sidemask, SIDE_TOP);
        assert_eq!(
            endp.boxes[0],
            BoxF {
                ll: (73.0, 100.0),
                ur: (128.0, 136.0)
            },
            "b0: LL.x = nb.LL.x, LL.y = start.p.y, UR.x = nb.UR.x+1, UR.y = coord.y+ht/2+ranksep/2"
        );
        assert_eq!(
            endp.boxes[1],
            BoxF {
                ll: (127.0, 82.0),
                ur: (128.0, 100.0)
            },
            "b: LL.x = coord.x + rw + (FUDGE-2) = 127 (the splines.c:372 FUDGE; \
             dotsplines' FUDGE 4 would put it at 129)"
        );
        assert_eq!(p.start.p.1, 101.0);
    }
    #[test]
    fn clip_and_install_reversed_flat_swap_and_edg_spl() {
        let mut g = crate::cgraph::parser::parse_dot("digraph{a->b}").expect("parse");
        let mut ctx = LayoutCtx::default();
        let mut st = DotState::new();
        crate::layout::dot::dotinit::dot_init_subg(&g, &mut st, &mut ctx);
        crate::layout::dot::dotinit::dot_init_node_edge(&mut g, &mut st, &mut Default::default());
        st.node[0].rank = 0;
        st.node[1].rank = 0;
        st.node[0].order = 1;
        st.node[1].order = 0;
        st.node[0].coord = (100.0, 0.0);
        st.node[1].coord = (0.0, 0.0);
        st.node[0].lw = 10.0;
        st.node[0].rw = 10.0;
        st.node[0].ht = 20.0;
        st.node[1].lw = 10.0;
        st.node[1].rw = 10.0;
        st.node[1].ht = 20.0;
        let sp = SplineInfoTbl::default();
        let ps = [(10.0, 0.0), (40.0, 0.0), (70.0, 0.0), (90.0, 0.0)];
        let hn = st.edge[0].head;
        clip_and_install(&mut ctx, &g, &mut st, &sp, 0, 0, hn, &ps).expect("clip_and_install");
        let spl = st.edge[0].spl.as_ref().expect("ED_spl written");
        assert_eq!(spl.list.len(), 1);
        let bez = &spl.list[0];
        assert_ne!(bez.sflag, 0, "swapEnds moved the arrow to the tail");
        assert_eq!(bez.eflag, 0);
        assert!(bez.list.len() >= 4);
        assert_eq!(bez.list[0], (21.23046875, 0.0));
        assert_eq!(st.graph(0).bb.1.0, 90.0);
    }
    #[test]
    fn update_bb_grows_by_the_label_dimen() {
        let mut st = DotState::new();
        st.graphs.push(state::GraphInfo::default());
        st.graphs[0].rankdir = 0;
        let mut l = Label::default();
        l.pos = (50.0, 60.0);
        l.dimen = (20.0, 8.0);
        update_bb(&mut st, 0, &l);
        assert_eq!(st.graph(0).bb, ((0.0, 0.0), (60.0, 64.0)), "addLabelBB");
        st.graph_mut(0).rankdir = 1;
        update_bb(&mut st, 0, &l);
        assert_eq!(
            st.graph(0).bb.0.0,
            0.0,
            "LL never grows in the positive quadrant"
        );
        assert_eq!(st.graph(0).bb.1.1, 70.0, "the flipped height is dimen.x");
    }
    #[test]
    fn path_default_is_c_zeroed() {
        let p = Path::default();
        assert!(!p.start.clip);
        assert_eq!(p.start.theta, 0.0);
        assert!(!p.end.defined);
        assert!(p.boxes.is_empty());
        assert!(p.data.is_none());
    }
    #[test]
    fn add_box_drops_nonpositive_area_boxes() {
        let mut p = Path::default();
        add_box(
            &mut p,
            BoxF {
                ll: (0.0, 0.0),
                ur: (9.0, 9.0),
            },
        );
        add_box(
            &mut p,
            BoxF {
                ll: (0.0, 0.0),
                ur: (0.0, 9.0),
            },
        );
        add_box(
            &mut p,
            BoxF {
                ll: (0.0, 5.0),
                ur: (9.0, 5.0),
            },
        );
        add_box(
            &mut p,
            BoxF {
                ll: (5.0, 0.0),
                ur: (1.0, 9.0),
            },
        );
        add_box(
            &mut p,
            BoxF {
                ll: (0.0, 9.0),
                ur: (9.0, 1.0),
            },
        );
        assert_eq!(p.boxes.len(), 1);
        assert_eq!(
            p.boxes[0],
            BoxF {
                ll: (0.0, 0.0),
                ur: (9.0, 9.0)
            }
        );
    }
    fn under_cross_validate(rel: &[&str]) -> Option<std::path::PathBuf> {
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let roots = [manifest.join("../../../.."), manifest.join("..")];
        roots
            .iter()
            .map(|root| root.join("cross-validate"))
            .find_map(|cv| {
                let mut p = cv.clone();
                for part in rel {
                    p.push(part);
                }
                p.exists().then_some(p)
            })
    }
    #[test]
    #[ignore]
    fn dot_router_matches_oracle_edge_pos() {
        use crate::render::fmt::fmt_g;
        use std::process::{Command, Stdio};
        let oracle = under_cross_validate(&["ref-root", "bin", "dot"])
            .expect("the reference build is required for this pin");
        assert!(
            oracle.exists(),
            "oracle binary missing at {}",
            oracle.display()
        );
        let cases = [
            "digraph{a->b}",
            "digraph{a->b; a->c; b->d; c->d}",
            "digraph{a->b; a->c; b->d; c->e; d->f}",
            "digraph{b->c; a->b; c->d; a->e; e->d}",
            "digraph{a->b; b->c; b->d; d->e; a->e}",
            "digraph{a->a}",
            "digraph{a->a; a->a}",
            "digraph{{rank=same; a; b} a->b}",
            "digraph{a->b [label=\"xx\"]}",
            "digraph{a->b; a->b}",
            "digraph{splines=polyline; a->b; b->c}",
            "digraph{a->b [penwidth=3]; b->c [arrowsize=2]}",
            "digraph{x1->x2 [dir=both]; x2->x3 [dir=back]}",
        ];
        let rotated_cases = [
            "digraph{rankdir=LR; a->b; b->c; a->c}",
            "digraph{rankdir=LR; a->b; a->c; c->d}",
            "digraph{rankdir=BT; a->b; a->c; c->d}",
            "digraph{rankdir=RL; a->b; a->c; c->d}",
        ];
        for (src, rotated) in cases
            .iter()
            .map(|c| (*c, false))
            .chain(rotated_cases.iter().map(|c| (*c, true)))
        {
            let c_out = Command::new(&oracle)
                .arg("-Tdot")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .and_then(|mut ch| {
                    use std::io::Write as _;
                    ch.stdin
                        .as_mut()
                        .expect("piped")
                        .write_all(src.as_bytes())?;
                    ch.wait_with_output()
                })
                .expect("run the oracle");
            assert!(
                c_out.status.success(),
                "{src}: oracle rc {:?}",
                c_out.status
            );
            let c_text = String::from_utf8_lossy(&c_out.stdout).into_owned();
            let mut c_pos: Vec<String> = Vec::new();
            {
                let mut scan = c_text.as_str();
                while let Some(idx) = scan.find("pos=\"") {
                    let rest = &scan[idx + 5..];
                    let Some(end) = rest.find('"') else {
                        break;
                    };
                    let value = &rest[..end];
                    if value.starts_with("e,") || value.starts_with("s,") {
                        c_pos.push(value.replace("\\\n", ""));
                    }
                    scan = &rest[end + 1..];
                }
            }
            let mut c_node_at: Vec<(String, f64, f64)> = Vec::new();
            let mut current_node: Option<String> = None;
            for line in c_text.lines() {
                let trimmed = line.trim_start();
                if let Some((name, tail)) = trimmed.split_once('\t')
                    && tail.starts_with('[')
                    && !name.is_empty()
                    && !name.contains([' ', '"', '='])
                {
                    current_node = Some(name.to_string());
                    continue;
                }
                let Some(idx) = line.find("pos=\"") else {
                    continue;
                };
                let rest = &line[idx + 5..];
                let Some(end) = rest.find('"') else {
                    continue;
                };
                let value = &rest[..end];
                if let (Some((x, y)), Some(name)) = (parse_xy(value), &current_node) {
                    c_node_at.push((name.clone(), x, y));
                }
            }
            let mut g = crate::cgraph::parser::parse_dot(src).expect("parse");
            let mut ctx = LayoutCtx::default();
            let st = crate::layout::dot::dotinit::dot_layout(&mut g, &mut ctx)
                .unwrap_or_else(|e| panic!("{src}: layout failed: {e:?}"));
            let mut port_spl: Vec<(u32, u32, Pt, Pt, Vec<Pt>)> = Vec::new();
            for e in 0..st.n_real_edges {
                if st.edge[e].edge_type == IGNORED {
                    continue;
                }
                let Some(spl) = &st.edge[e].spl else {
                    continue;
                };
                for bez in &spl.list {
                    port_spl.push((bez.sflag, bez.eflag, bez.sp, bez.ep, bez.list.clone()));
                }
            }
            assert_eq!(
                port_spl.len(),
                c_pos.len(),
                "{src}: bezier count mismatch\nport: {port_spl:?}\noracle: {c_pos:?}"
            );
            let rd = st.graph(DOT_ROOT).rankdir;
            let xform = |p: Pt| match if rotated { rd } else { 0 } {
                1 => (-p.1, p.0),
                2 => (p.0, -p.1),
                3 => (p.1, p.0),
                _ => p,
            };
            let our_at = |name: &str| -> Option<Pt> {
                (0..st.n_real_nodes)
                    .find_map(|i| (g.node_name(i) == name).then(|| xform(st.node[i].coord)))
            };
            let (dx, dy) = {
                let bb = st.graph(DOT_ROOT).bb;
                match if rotated { rd } else { 0 } {
                    1 => (bb.1.1, -bb.0.0),
                    2 => (-bb.0.0, bb.1.1),
                    3 => (-bb.0.1, -bb.0.0),
                    _ => (-bb.0.0, -bb.0.1),
                }
            };
            for (name, cx, cy) in &c_node_at {
                let Some((ox, oy)) = our_at(name) else {
                    panic!("{src}: oracle node {name} unknown");
                };
                assert!(
                    (cx - (ox + dx)).abs() < 1e-9 && (cy - (oy + dy)).abs() < 1e-9,
                    "{src}: node {name} pos is not a pure transform of the placed coord \
                     (c=({cx},{cy}) ours=({},{}), shift=({dx},{dy}))",
                    ox,
                    oy
                );
            }
            let y_dir = |y: f64| y;
            let mut port_pos: Vec<String> = Vec::new();
            for (sflag, eflag, sp, ep, list) in &port_spl {
                let mut out = String::new();
                let (spx, spy) = xform(*sp);
                let (epx, epy) = xform(*ep);
                if *sflag != 0 {
                    out.push_str(&format!(
                        "s,{},{} ",
                        fmt_g(spx + dx, 5),
                        fmt_g(y_dir(spy + dy), 5)
                    ));
                }
                if *eflag != 0 {
                    out.push_str(&format!(
                        "e,{},{} ",
                        fmt_g(epx + dx, 5),
                        fmt_g(y_dir(epy + dy), 5)
                    ));
                }
                for (j, p) in list.iter().enumerate() {
                    if j > 0 {
                        out.push(' ');
                    }
                    let (px, py) = xform(*p);
                    out.push_str(&format!(
                        "{},{}",
                        fmt_g(px + dx, 5),
                        fmt_g(y_dir(py + dy), 5)
                    ));
                }
                port_pos.push(out);
            }
            for (i, (a, b)) in port_pos.iter().zip(c_pos.iter()).enumerate() {
                assert_eq!(a, b, "{src}: spline {i} diverges");
            }
        }
    }
    #[test]
    #[ignore]
    fn dot_router_port_cases_match_oracle() {
        let cases = [
            "digraph{a [shape=box]; b; a:ne -> b:sw}",
            "digraph{a [shape=box]; b; a:s -> b:n; b:e -> a:w}",
            "digraph{a [shape=record, label=\"<p1> x|<p2> y\"]; b [shape=record, label=\"<q1> m|<q2> n\"]; a:p1 -> b:q2}",
            "digraph{a [shape=record, label=\"<f0> in|<f1> out\"]; b; a:f0:e -> b:n}",
            "digraph{a; b; a:_ -> b}",
            "digraph{a [shape=box, style=rounded]; b; c [shape=record, label=\"<n> north|<s> south\"]; a:ne -> b:sw; a:s -> b:n; b:e -> a:w; c:n -> a:n; b:se -> c:s}",
        ];
        let mut diverged: Vec<(usize, String)> = Vec::new();
        for (ci, src) in cases.iter().enumerate() {
            if let Err(detail) = assert_port_case(src) {
                diverged.push((ci, detail));
            }
        }
        assert!(diverged.is_empty(), "port-case divergences: {diverged:#?}");
    }
    fn assert_port_case(src: &str) -> Result<(), String> {
        use crate::render::fmt::fmt_g;
        use std::process::{Command, Stdio};
        let oracle = under_cross_validate(&["ref-root", "bin", "dot"])
            .expect("the reference build is required for this pin");
        let c_out = Command::new(&oracle)
            .arg("-Tdot")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .and_then(|mut ch| {
                use std::io::Write as _;
                ch.stdin
                    .as_mut()
                    .expect("piped")
                    .write_all(src.as_bytes())?;
                ch.wait_with_output()
            })
            .expect("run the oracle");
        assert!(
            c_out.status.success(),
            "{src}: oracle rc {:?}",
            c_out.status
        );
        let c_text = String::from_utf8_lossy(&c_out.stdout).into_owned();
        let mut c_pos: Vec<String> = Vec::new();
        {
            let mut scan = c_text.as_str();
            while let Some(idx) = scan.find("pos=\"") {
                let rest = &scan[idx + 5..];
                let Some(end) = rest.find('"') else { break };
                let value = &rest[..end];
                if value.starts_with("e,") || value.starts_with("s,") {
                    c_pos.push(value.replace("\\\n", ""));
                }
                scan = &rest[end + 1..];
            }
        }
        let mut g = crate::cgraph::parser::parse_dot(src).expect("parse");
        let mut ctx = LayoutCtx::default();
        let st = crate::layout::dot::dotinit::dot_layout(&mut g, &mut ctx)
            .map_err(|e| format!("layout failed: {e:?}"))?;
        let mut c_node_at: Vec<(String, f64, f64)> = Vec::new();
        let mut current_node: Option<String> = None;
        for line in c_text.lines() {
            let trimmed = line.trim_start();
            if let Some((name, tail)) = trimmed.split_once('\t')
                && tail.starts_with('[')
                && !name.is_empty()
                && !name.contains([' ', '"', '='])
            {
                current_node = Some(name.to_string());
                continue;
            }
            let Some(idx) = line.find("pos=\"") else {
                continue;
            };
            let rest = &line[idx + 5..];
            let Some(end) = rest.find('"') else { continue };
            let value = &rest[..end];
            if let (Some((x, y)), Some(name)) = (parse_xy(value), &current_node) {
                c_node_at.push((name.clone(), x, y));
            }
        }
        let our_at = |name: &str| -> Option<Pt> {
            (0..st.n_real_nodes).find_map(|i| (g.node_name(i) == name).then_some(st.node[i].coord))
        };
        let (dx, dy) = {
            let bb = st.graph(DOT_ROOT).bb;
            (-bb.0.0, -bb.0.1)
        };
        for (name, cx, cy) in &c_node_at {
            let Some((ox, oy)) = our_at(name) else {
                panic!("oracle node {name} unknown");
            };
            assert!(
                (cx - (ox + dx)).abs() < 1e-3 && (cy - (oy + dy)).abs() < 1e-3,
                "node {name} pos is not one translation of the placed coord                  (c=({cx},{cy}) ours=({ox},{oy}), shift=({dx},{dy}))"
            );
        }
        let mut port_pos: Vec<String> = Vec::new();
        for e in 0..st.n_real_edges {
            if st.edge[e].edge_type == IGNORED {
                continue;
            }
            let Some(spl) = &st.edge[e].spl else { continue };
            for bez in &spl.list {
                let mut out = String::new();
                if bez.sflag != 0 {
                    out.push_str(&format!(
                        "s,{},{} ",
                        fmt_g(bez.sp.0 + dx, 5),
                        fmt_g(bez.sp.1 + dy, 5)
                    ));
                }
                if bez.eflag != 0 {
                    out.push_str(&format!(
                        "e,{},{} ",
                        fmt_g(bez.ep.0 + dx, 5),
                        fmt_g(bez.ep.1 + dy, 5)
                    ));
                }
                for (j, p) in bez.list.iter().enumerate() {
                    if j > 0 {
                        out.push(' ');
                    }
                    out.push_str(&format!("{},{}", fmt_g(p.0 + dx, 5), fmt_g(p.1 + dy, 5)));
                }
                port_pos.push(out);
            }
        }
        if port_pos.len() != c_pos.len() {
            return Err(format!(
                "bezier count mismatch: port {port_pos:?} vs oracle {c_pos:?}"
            ));
        }
        for (i, (a, b)) in port_pos.iter().zip(c_pos.iter()).enumerate() {
            if a != b {
                return Err(format!("spline {i}: port {a:?} vs oracle {b:?}"));
            }
        }
        Ok(())
    }
    fn parse_xy(v: &str) -> Option<(f64, f64)> {
        let (x, rest) = v.split_once(',')?;
        let x: f64 = x.parse().ok()?;
        let y: f64 = rest.parse().ok()?;
        Some((x, y))
    }
}
