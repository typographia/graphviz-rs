//! `lib/dotgen/position.c` (1133 lines) — the position phase, wholly: the
#![allow(
    dead_code,
    reason = "module transcribed from C; unwired shapes kept for parity"
)]
use crate::cgraph::model::{AttrCat, Graph};
use crate::layout::dot::cluster;
use crate::layout::dot::ns;
use crate::layout::dot::rank::scale_clamp;
use crate::layout::dot::state::{
    self, DOT_ROOT, DotState, EdgeIx, GraphIx, LEAFSET, Label, NORMAL, Pt, Ratio, SLACKNODE,
    VIRTUAL, VNodeId, agnnodes, find_fast_edge, virtual_node,
};
pub use crate::layout::dot::state::{make_aux_edge, ports_eq};
use crate::layout::{DiagLevel, LayoutCtx, LayoutFailure};
const CL_OFFSET: i32 = 8;
const BOTTOM_IX: usize = 0;
const RIGHT_IX: usize = 1;
const TOP_IX: usize = 2;
const LEFT_IX: usize = 3;
const USHRT_MAX: f64 = 65535.0;
#[derive(Clone, Copy, Default)]
struct BoxF {
    ll: Pt,
    ur: Pt,
}
#[derive(Clone, Default)]
struct GraphFacts {
    ln: Option<VNodeId>,
    rn: Option<VNodeId>,
    ht1: f64,
    ht2: f64,
    border: [Pt; 4],
    bb: BoxF,
    label: Option<Box<Label>>,
}
struct PosTables {
    save_out: Vec<Vec<EdgeIx>>,
    save_in: Vec<Vec<EdgeIx>>,
    facts: Vec<GraphFacts>,
}
impl PosTables {
    fn new(st: &DotState) -> PosTables {
        PosTables {
            save_out: vec![Vec::new(); st.node.len()],
            save_in: vec![Vec::new(); st.node.len()],
            facts: (0..st.graphs.len())
                .map(|gi| GraphFacts {
                    border: st.graph(gi).border,
                    label: st.graph(gi).label.clone(),
                    ..GraphFacts::default()
                })
                .collect(),
        }
    }
    fn save_out_of(&self, v: VNodeId) -> &[EdgeIx] {
        match self.save_out.get(v) {
            Some(l) => l.as_slice(),
            None => &[],
        }
    }
    fn save_in_of(&self, v: VNodeId) -> &[EdgeIx] {
        match self.save_in.get(v) {
            Some(l) => l.as_slice(),
            None => &[],
        }
    }
}
fn self_right_space(st: &DotState, e: EdgeIx) -> f64 {
    const SELF_EDGE_SIZE: f64 = 18.0;
    const SIDE_BOTTOM: u8 = 1 << 0;
    const SIDE_TOP: u8 = 1 << 2;
    const SIDE_LEFT: u8 = 1 << 3;
    let tp = &st.edge[e].tail_port;
    let hp = &st.edge[e].head_port;
    if (!tp.defined && !hp.defined)
        || ((tp.side & SIDE_LEFT) == 0
            && (hp.side & SIDE_LEFT) == 0
            && (tp.side != hp.side || (tp.side & (SIDE_TOP | SIDE_BOTTOM)) == 0))
    {
        let mut sw = SELF_EDGE_SIZE;
        if let Some(l) = &st.edge[e].label {
            let label_width = if st.graph(DOT_ROOT).flip() {
                l.dimen.1
            } else {
                l.dimen.0
            };
            sw += label_width;
        }
        sw
    } else {
        0.0
    }
}
fn c_round(f: f64) -> i32 {
    if f >= 0.0 {
        (f + 0.5) as i32
    } else {
        (f - 0.5) as i32
    }
}
fn zapinlist(list: &mut Vec<EdgeIx>, e: EdgeIx) {
    if let Some(i) = list.iter().position(|&x| x == e) {
        let last = list.len() - 1;
        list[i] = list[last];
        list.pop();
    }
}
fn fast_edge(st: &mut DotState, e: EdgeIx) {
    let (tail, head) = (st.edge[e].tail, st.edge[e].head);
    st.node[tail].out.push(e);
    st.node[head].inn.push(e);
}
fn nlist_order(st: &DotState, gi: GraphIx) -> Vec<VNodeId> {
    let mut out = Vec::new();
    let mut cur = st.graph(gi).nlist;
    while let Some(n) = cur {
        out.push(n);
        cur = st.node[n].next;
    }
    out
}
fn late_int_margin(g: &Graph, st: &DotState, gi: GraphIx) -> i32 {
    if g.attr_def(&st.graph(gi).path, AttrCat::Graph, "margin")
        .is_none()
    {
        return CL_OFFSET;
    }
    let raw = match g.attr(&st.graph(gi).path, AttrCat::Graph, "margin") {
        Some(raw) if !raw.is_empty() => raw,
        _ => return CL_OFFSET,
    };
    match crate::common::strconv::c_strtol(raw) {
        Some(v) if v <= i32::MAX as i64 => v.max(0) as i32,
        _ => CL_OFFSET,
    }
}
fn agcontains(g: &Graph, st: &DotState, gi: GraphIx, n: VNodeId) -> bool {
    let sub = g.subgraph(&st.graph(gi).path);
    sub.nodes.contains_key(&g.node_key(n))
}
fn connect_graph(ctx: &mut LayoutCtx, st: &mut DotState, t: &mut PosTables, gi: GraphIx) {
    let minrank = st.graph(gi).minrank;
    let maxrank = st.graph(gi).maxrank;
    for r in minrank..=maxrank {
        let ru = r;
        let rp = st.graph(gi).rank[ru].clone();
        let mut found = false;
        let mut tp: Option<VNodeId> = None;
        for &v in rp.v.iter().take(rp.n.max(0) as usize) {
            tp = Some(v);
            if !t.save_out_of(v).is_empty() {
                for &e in t.save_out_of(v) {
                    if st.node[st.edge[e].head].rank > r || st.node[st.edge[e].tail].rank > r {
                        found = true;
                        break;
                    }
                }
                if found {
                    break;
                }
            }
            if !t.save_in_of(v).is_empty() {
                for &e in t.save_in_of(v) {
                    if st.node[st.edge[e].tail].rank > r || st.node[st.edge[e].head].rank > r {
                        found = true;
                        break;
                    }
                }
                if found {
                    break;
                }
            }
        }
        if found || tp.is_none() {
            continue;
        }
        let tp = st.graph(gi).rank[ru].v[0];
        let hp = if r < maxrank {
            st.graph(gi).rank[ru + 1].v.first().copied()
        } else if r > 0 {
            st.graph(gi).rank[ru - 1].v.first().copied()
        } else {
            None
        };
        let hp = hp.expect("position.c:118 assert(hp): connectGraph rank-neighbor node missing");
        let sn = virtual_node(st, gi);
        st.node[sn].node_type = SLACKNODE;
        make_aux_edge(ctx, st, sn, tp, 0.0, 0);
        make_aux_edge(ctx, st, sn, hp, 0.0, 0);
        st.node[sn].rank = st.node[tp].rank.min(st.node[hp].rank);
    }
}
pub fn dot_position(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
) -> Result<i32, LayoutFailure> {
    let gi = DOT_ROOT;
    if st.graph(gi).nlist.is_none() {
        return Ok(0);
    }
    cluster::mark_lowclusters(g, st, gi);
    let g = &*g;
    let mut t = PosTables::new(st);
    set_ycoords(g, st, &mut t, gi);
    if ctx.concentrate {
        let rc = super::conc::dot_concentrate(ctx, g, st, gi)?;
        if rc != 0 {
            return Ok(rc);
        }
    }
    expand_leaves(st, gi);
    if super::flat::flat_edges(st, g, gi)? {
        set_ycoords(g, st, &mut t, gi);
    }
    create_aux_edges(ctx, g, st, &mut t, gi);
    let maxiter = nsiter2(g, st, gi);
    if ns::rank(ctx, g, st, gi, 2, maxiter)? != 0 {
        connect_graph(ctx, st, &mut t, gi);
        let rank_result = ns::rank(ctx, g, st, gi, 2, maxiter)?;
        debug_assert_eq!(rank_result, 0, "position.c:145 assert(rank_result == 0)");
    }
    set_xcoords(st, gi);
    set_aspect(st, &mut t, gi);
    remove_aux_edges(st, &mut t, gi);
    for gi in 0..st.graphs.len() {
        st.graph_mut(gi).bb = (t.facts[gi].bb.ll, t.facts[gi].bb.ur);
    }
    Ok(0)
}
fn nsiter2(g: &Graph, st: &DotState, gi: GraphIx) -> i32 {
    let mut maxiter = i32::MAX;
    if let Some(s) = g.attr(&st.graph(gi).path, AttrCat::Graph, "nslimit") {
        let v = crate::common::strconv::c_strtod(s).map_or(0.0, |(v, _)| v);
        maxiter = scale_clamp(agnnodes(g) as i32, v);
    }
    maxiter
}
fn go(st: &DotState, u: VNodeId, v: VNodeId) -> bool {
    if u == v {
        return true;
    }
    let out = st.node[u].out.clone();
    for e in out {
        if go(st, st.edge[e].head, v) {
            return true;
        }
    }
    false
}
fn canreach(st: &DotState, u: VNodeId, v: VNodeId) -> bool {
    go(st, u, v)
}
fn allocate_aux_edges(st: &mut DotState, t: &mut PosTables, gi: GraphIx) {
    if t.save_out.len() < st.node.len() {
        t.save_out.resize(st.node.len(), Vec::new());
        t.save_in.resize(st.node.len(), Vec::new());
    }
    for n in nlist_order(st, gi) {
        t.save_out[n] = std::mem::take(&mut st.node[n].out);
        t.save_in[n] = std::mem::take(&mut st.node[n].inn);
        st.node[n].out = Vec::new();
        st.node[n].inn = Vec::new();
    }
}
fn make_lr_constraints(
    ctx: &mut LayoutCtx,
    _g: &Graph,
    st: &mut DotState,
    t: &mut PosTables,
    gi: GraphIx,
) {
    let nodesep_g = st.graph(gi).nodesep;
    let sep: [i32; 2] = if (st.root_has_labels & crate::cgraph::model::has_labels::EDGE_LABEL) != 0
    {
        [nodesep_g, 5]
    } else {
        [nodesep_g, nodesep_g]
    };
    let minrank = st.graph(gi).minrank;
    let maxrank = st.graph(gi).maxrank;
    for i in minrank..=maxrank {
        let rank_i = st.graph(gi).rank[i].clone();
        if rank_i.v.first().is_none_or(|&v| v == usize::MAX) {
            continue;
        }
        st.node[rank_i.v[0]].rank = 0;
        let mut last = 0.0f64;
        let nodesep = sep[(i & 1) as usize];
        for j in 0..rank_i.n.max(0) as usize {
            let u = rank_i.v[j];
            st.node[u].mval = st.node[u].rw;
            if !st.node[u].other.is_empty() {
                let mut sw = 0.0f64;
                for &e in &st.node[u].other {
                    if st.edge[e].tail == st.edge[e].head {
                        sw += self_right_space(st, e);
                    }
                }
                st.node[u].rw += sw;
            }
            let v_next = if j + 1 < rank_i.n.max(0) as usize {
                rank_i.v.get(j + 1).copied()
            } else {
                None
            };
            if let Some(v) = v_next {
                let width = st.node[u].rw + st.node[v].lw + nodesep as f64;
                make_aux_edge(ctx, st, u, v, width, 0);
                let nv = (last + width) as i32;
                st.node[v].rank = nv;
                last = nv as f64;
            }
            if let Some(e) = st.node[u].alg {
                let e0 = t.save_out_of(u)[0];
                let e1 = t.save_out_of(u)[1];
                let (e0, e1) = if st.node[st.edge[e0].head].order > st.node[st.edge[e1].head].order
                {
                    (e1, e0)
                } else {
                    (e0, e1)
                };
                let m0 = st.edge[e].minlen * nodesep_g / 2;
                let mut m1 =
                    m0 as f64 + st.node[st.edge[e0].head].rw + st.node[st.edge[e0].tail].lw;
                if !canreach(st, st.edge[e0].tail, st.edge[e0].head) {
                    make_aux_edge(
                        ctx,
                        st,
                        st.edge[e0].head,
                        st.edge[e0].tail,
                        m1,
                        st.edge[e].weight,
                    );
                }
                m1 = m0 as f64 + st.node[st.edge[e1].tail].rw + st.node[st.edge[e1].head].lw;
                if !canreach(st, st.edge[e1].head, st.edge[e1].tail) {
                    make_aux_edge(
                        ctx,
                        st,
                        st.edge[e1].tail,
                        st.edge[e1].head,
                        m1,
                        st.edge[e].weight,
                    );
                }
            }
            let flat_out = st.node[u].flat_out.clone();
            for e in flat_out {
                let (t0, h0) = if st.node[st.edge[e].tail].order < st.node[st.edge[e].head].order {
                    (st.edge[e].tail, st.edge[e].head)
                } else {
                    (st.edge[e].head, st.edge[e].tail)
                };
                let width = st.node[t0].rw + st.node[h0].lw;
                let mut m0: i32 = ((st.edge[e].minlen * nodesep_g) as f64 + width) as i32;
                if let Some(e0) = find_fast_edge(st, t0, h0) {
                    let cand = width + nodesep_g as f64 + c_round(st.edge[e].dist) as f64;
                    m0 = if m0 as f64 > cand { m0 } else { cand as i32 };
                    st.edge[e0].minlen = st.edge[e0].minlen.max(m0);
                    st.edge[e0].weight = st.edge[e0].weight.max(st.edge[e].weight);
                } else if st.edge[e].label.is_none() {
                    make_aux_edge(ctx, st, t0, h0, m0 as f64, st.edge[e].weight);
                }
            }
        }
    }
}
fn make_edge_pairs(ctx: &mut LayoutCtx, st: &mut DotState, t: &PosTables, gi: GraphIx) {
    for n in nlist_order(st, gi) {
        for &e in t.save_out_of(n) {
            let sn = virtual_node(st, gi);
            st.node[sn].node_type = SLACKNODE;
            let mut m0 = (st.edge[e].head_port.p.0 - st.edge[e].tail_port.p.0) as i32;
            let m1 = if m0 > 0 {
                0
            } else {
                let m1 = -m0;
                m0 = 0;
                m1
            };
            make_aux_edge(
                ctx,
                st,
                sn,
                st.edge[e].tail,
                (m0 + 1) as f64,
                st.edge[e].weight,
            );
            make_aux_edge(
                ctx,
                st,
                sn,
                st.edge[e].head,
                (m1 + 1) as f64,
                st.edge[e].weight,
            );
            st.node[sn].rank = (st.node[st.edge[e].tail].rank - m0 - 1)
                .min(st.node[st.edge[e].head].rank - m1 - 1);
        }
    }
}
fn contain_clustnodes(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    t: &mut PosTables,
    gi: GraphIx,
) {
    if gi != DOT_ROOT {
        contain_nodes(ctx, g, st, t, gi);
        let ln = t.facts[gi]
            .ln
            .expect("GD_ln set by make_lrvn (position.c:1081)");
        let rn = t.facts[gi]
            .rn
            .expect("GD_rn set by make_lrvn (position.c:1082)");
        if let Some(e) = find_fast_edge(st, ln, rn) {
            st.edge[e].weight += 128;
        } else {
            make_aux_edge(ctx, st, ln, rn, 1.0, 128);
        }
    }
    let clusters = st.graph(gi).clusters.clone();
    for c in clusters {
        contain_clustnodes(ctx, g, st, t, c);
    }
}
fn vnode_not_related_to(g: &Graph, st: &DotState, t: &PosTables, gi: GraphIx, v: VNodeId) -> bool {
    if st.node[v].node_type != VIRTUAL {
        return false;
    }
    let mut e = *t
        .save_out_of(v)
        .first()
        .expect("ND_save_out(v).list[0] (position.c:375)");
    while let Some(next) = st.edge[e].to_orig {
        e = next;
    }
    if agcontains(g, st, gi, st.edge[e].tail) {
        return false;
    }
    if agcontains(g, st, gi, st.edge[e].head) {
        return false;
    }
    true
}
fn keepout_othernodes(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    t: &mut PosTables,
    gi: GraphIx,
) {
    let margin = late_int_margin(g, st, gi);
    let root = st.dot_root();
    let minrank = st.graph(gi).minrank;
    let maxrank = st.graph(gi).maxrank;
    for r in minrank..=maxrank {
        let rg = st.graph(gi).rank[r].clone();
        if rg.n == 0 {
            continue;
        }
        let Some(v) = rg.v.first().copied() else {
            continue;
        };
        let mut i = st.node[v].order - 1;
        while i >= 0 {
            let u = st.graph(root).rank[r].v[i as usize];
            if st.node[u].node_type == NORMAL || vnode_not_related_to(g, st, t, gi, u) {
                let ln = t.facts[gi]
                    .ln
                    .expect("GD_ln set by make_lrvn (position.c:1081)");
                make_aux_edge(ctx, st, u, ln, margin as f64 + st.node[u].rw, 0);
                break;
            }
            i -= 1;
        }
        let mut i = st.node[v].order + rg.n;
        let root_n = st.graph(root).rank[r].n;
        while i < root_n {
            let u = st.graph(root).rank[r].v[i as usize];
            if st.node[u].node_type == NORMAL || vnode_not_related_to(g, st, t, gi, u) {
                let rn = t.facts[gi]
                    .rn
                    .expect("GD_rn set by make_lrvn (position.c:1082)");
                make_aux_edge(ctx, st, rn, u, margin as f64 + st.node[u].lw, 0);
                break;
            }
            i += 1;
        }
    }
    let clusters = st.graph(gi).clusters.clone();
    for c in clusters {
        keepout_othernodes(ctx, g, st, t, c);
    }
}
fn contain_subclust(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    t: &mut PosTables,
    gi: GraphIx,
) {
    let margin = late_int_margin(g, st, gi);
    make_lrvn(ctx, st, t, gi);
    let clusters = st.graph(gi).clusters.clone();
    for c in clusters {
        make_lrvn(ctx, st, t, c);
        let ln_g = t.facts[gi]
            .ln
            .expect("GD_ln set by make_lrvn (position.c:1081)");
        let rn_g = t.facts[gi]
            .rn
            .expect("GD_rn set by make_lrvn (position.c:1082)");
        let ln_c = t.facts[c]
            .ln
            .expect("GD_ln set by make_lrvn (position.c:1081)");
        let rn_c = t.facts[c]
            .rn
            .expect("GD_rn set by make_lrvn (position.c:1082)");
        make_aux_edge(
            ctx,
            st,
            ln_g,
            ln_c,
            margin as f64 + t.facts[gi].border[LEFT_IX].0,
            0,
        );
        make_aux_edge(
            ctx,
            st,
            rn_c,
            rn_g,
            margin as f64 + t.facts[gi].border[RIGHT_IX].0,
            0,
        );
        contain_subclust(ctx, g, st, t, c);
    }
}
fn separate_subclust(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    t: &mut PosTables,
    gi: GraphIx,
) {
    let margin = late_int_margin(g, st, gi);
    let clusters = st.graph(gi).clusters.clone();
    for &c in &clusters {
        make_lrvn(ctx, st, t, c);
    }
    for i in 0..clusters.len() {
        for j in (i + 1)..clusters.len() {
            let mut low = clusters[i];
            let mut high = clusters[j];
            if st.graph(low).minrank > st.graph(high).minrank {
                std::mem::swap(&mut low, &mut high);
            }
            if st.graph(low).maxrank < st.graph(high).minrank {
                continue;
            }
            let hr = st.graph(high).minrank;
            let lo0 = st.graph(low).rank[hr].v[0];
            let hi0 = st.graph(high).rank[hr].v[0];
            let (left, right) = if st.node[lo0].order < st.node[hi0].order {
                (low, high)
            } else {
                (high, low)
            };
            let rn_l = t.facts[left]
                .rn
                .expect("GD_rn set by make_lrvn (position.c:1082)");
            let ln_r = t.facts[right]
                .ln
                .expect("GD_ln set by make_lrvn (position.c:1081)");
            make_aux_edge(ctx, st, rn_l, ln_r, margin as f64, 0);
        }
        separate_subclust(ctx, g, st, t, clusters[i]);
    }
}
fn pos_clusters(ctx: &mut LayoutCtx, g: &Graph, st: &mut DotState, t: &mut PosTables, gi: GraphIx) {
    if st.graph(gi).n_cluster > 0 {
        contain_clustnodes(ctx, g, st, t, gi);
        keepout_othernodes(ctx, g, st, t, gi);
        contain_subclust(ctx, g, st, t, gi);
        separate_subclust(ctx, g, st, t, gi);
    }
}
fn compress_graph(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    t: &mut PosTables,
    gi: GraphIx,
) {
    if st.graph(gi).drawing.ratio_kind != Ratio::Compress {
        return;
    }
    let p = st.graph(gi).drawing.size;
    if p.0 * p.1 <= 1.0 {
        return;
    }
    contain_nodes(ctx, g, st, t, gi);
    let mut x = if !st.graph(gi).flip() { p.0 } else { p.1 };
    x = x.min(USHRT_MAX);
    let ln = t.facts[gi]
        .ln
        .expect("GD_ln set by make_lrvn (position.c:1081)");
    let rn = t.facts[gi]
        .rn
        .expect("GD_rn set by make_lrvn (position.c:1082)");
    make_aux_edge(ctx, st, ln, rn, x, 1000);
}
fn create_aux_edges(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    t: &mut PosTables,
    gi: GraphIx,
) {
    allocate_aux_edges(st, t, gi);
    make_lr_constraints(ctx, g, st, t, gi);
    make_edge_pairs(ctx, st, t, gi);
    pos_clusters(ctx, g, st, t, gi);
    compress_graph(ctx, g, st, t, gi);
}
fn remove_aux_edges(st: &mut DotState, t: &mut PosTables, gi: GraphIx) {
    for n in nlist_order(st, gi) {
        if n < t.save_out.len() {
            st.node[n].out = std::mem::take(&mut t.save_out[n]);
            st.node[n].inn = std::mem::take(&mut t.save_in[n]);
        } else {
            st.node[n].out.clear();
            st.node[n].inn.clear();
        }
    }
    for n in nlist_order(st, gi) {
        if st.node[n].node_type == SLACKNODE {
            state::delete_fast_node(st, gi, n);
        }
    }
}
fn set_xcoords(st: &mut DotState, gi: GraphIx) {
    let minrank = st.graph(gi).minrank;
    let maxrank = st.graph(gi).maxrank;
    for i in minrank..=maxrank {
        let n = st.graph(gi).rank[i].n.max(0) as usize;
        for &v in st.graph(gi).rank[i].v.clone().iter().take(n) {
            let x = st.node[v].rank;
            st.node[v].coord.0 = x as f64;
            st.node[v].rank = i;
        }
    }
}
fn adjust_simple(st: &mut DotState, t: &mut PosTables, gi: GraphIx, delta: f64, margin_total: i32) {
    let root = st.dot_root();
    let maxr = st.graph(gi).maxrank;
    let minr = st.graph(gi).minrank;
    let bottom = (delta + 1.0) / 2.0;
    let delbottom =
        t.facts[gi].ht1 + bottom - (st.graph(root).rank[maxr].ht1 - margin_total as f64);
    let deltop;
    if delbottom > 0.0 {
        let mut r = maxr;
        while r >= minr {
            if st.graph(root).rank[r].n > 0 {
                let v0 = st.graph(root).rank[r].v[0];
                st.node[v0].coord.1 += delbottom;
            }
            r -= 1;
        }
        deltop = t.facts[gi].ht2 + (delta - bottom) + delbottom
            - (st.graph(root).rank[minr].ht2 - margin_total as f64);
    } else {
        deltop = t.facts[gi].ht2 + (delta - bottom)
            - (st.graph(root).rank[minr].ht2 - margin_total as f64);
    }
    if deltop > 0.0 {
        let mut r = minr - 1;
        while r >= 0 {
            if st.graph(root).rank[r].n > 0 {
                let v0 = st.graph(root).rank[r].v[0];
                st.node[v0].coord.1 += deltop;
            }
            r -= 1;
        }
    }
    t.facts[gi].ht2 += delta - bottom;
    t.facts[gi].ht1 += bottom;
}
fn adjust_ranks(g: &Graph, st: &mut DotState, t: &mut PosTables, gi: GraphIx, margin_total: i32) {
    let root = st.dot_root();
    let margin = if gi == DOT_ROOT {
        0
    } else {
        late_int_margin(g, st, gi)
    };
    let mut ht1 = t.facts[gi].ht1;
    let mut ht2 = t.facts[gi].ht2;
    let clusters = st.graph(gi).clusters.clone();
    for subg in clusters {
        adjust_ranks(g, st, t, subg, margin + margin_total);
        if st.graph(subg).maxrank == st.graph(gi).maxrank {
            ht1 = ht1.max(t.facts[subg].ht1 + margin as f64);
        }
        if st.graph(subg).minrank == st.graph(gi).minrank {
            ht2 = ht2.max(t.facts[subg].ht2 + margin as f64);
        }
    }
    t.facts[gi].ht1 = ht1;
    t.facts[gi].ht2 = ht2;
    if gi != DOT_ROOT && t.facts[gi].label.is_some() {
        let lht = t.facts[gi].border[LEFT_IX]
            .1
            .max(t.facts[gi].border[RIGHT_IX].1);
        let maxr = st.graph(gi).maxrank;
        let minr = st.graph(gi).minrank;
        let y_min = st.node[st.graph(root).rank[minr].v[0]].coord.1;
        let y_max = st.node[st.graph(root).rank[maxr].v[0]].coord.1;
        let rht = y_min - y_max;
        let delta = lht - (rht + ht1 + ht2);
        if delta > 0.0 {
            adjust_simple(st, t, gi, delta, margin_total);
        }
    }
    if gi != DOT_ROOT {
        let ri_min = st.graph(gi).minrank;
        let ri_max = st.graph(gi).maxrank;
        st.graph_mut(root).rank[ri_min].ht2 = st.graph(root).rank[ri_min].ht2.max(t.facts[gi].ht2);
        st.graph_mut(root).rank[ri_max].ht1 = st.graph(root).rank[ri_max].ht1.max(t.facts[gi].ht1);
    }
}
fn clust_ht(g: &Graph, st: &mut DotState, t: &mut PosTables, gi: GraphIx) -> bool {
    let root = st.dot_root();
    let margin = if gi == DOT_ROOT {
        CL_OFFSET
    } else {
        late_int_margin(g, st, gi)
    };
    let mut ht1 = t.facts[gi].ht1;
    let mut ht2 = t.facts[gi].ht2;
    let mut have_clust_label = false;
    let clusters = st.graph(gi).clusters.clone();
    for subg in clusters {
        have_clust_label |= clust_ht(g, st, t, subg);
        if st.graph(subg).maxrank == st.graph(gi).maxrank {
            ht1 = ht1.max(t.facts[subg].ht1 + margin as f64);
        }
        if st.graph(subg).minrank == st.graph(gi).minrank {
            ht2 = ht2.max(t.facts[subg].ht2 + margin as f64);
        }
    }
    if gi != DOT_ROOT && t.facts[gi].label.is_some() {
        have_clust_label = true;
        if !st.graph(root).flip() {
            ht1 += t.facts[gi].border[BOTTOM_IX].1;
            ht2 += t.facts[gi].border[TOP_IX].1;
        }
    }
    t.facts[gi].ht1 = ht1;
    t.facts[gi].ht2 = ht2;
    if gi != DOT_ROOT {
        let ri_min = st.graph(gi).minrank;
        let ri_max = st.graph(gi).maxrank;
        let (h2, h1) = (ht2, ht1);
        let rank = &mut st.graph_mut(root).rank;
        rank[ri_min].ht2 = rank[ri_min].ht2.max(h2);
        rank[ri_max].ht1 = rank[ri_max].ht1.max(h1);
    }
    have_clust_label
}
fn set_ycoords(g: &Graph, st: &mut DotState, t: &mut PosTables, gi: GraphIx) {
    let root = st.dot_root();
    let minrank = st.graph(gi).minrank;
    let maxrank = st.graph(gi).maxrank;
    for r in minrank..=maxrank {
        let n = st.graph(gi).rank[r].n.max(0) as usize;
        for &node in st.graph(gi).rank[r].v.clone().iter().take(n) {
            let mut ht2 = st.node[node].ht / 2.0;
            for &e in &st.node[node].other {
                if st.edge[e].tail == st.edge[e].head {
                    if let Some(l) = &st.edge[e].label {
                        ht2 = ht2.max(l.dimen.1 / 2.0);
                    }
                }
            }
            {
                let rank = &mut st.graph_mut(gi).rank[r];
                if rank.pht2 < ht2 {
                    rank.ht2 = ht2;
                    rank.pht2 = ht2;
                }
                if rank.pht1 < ht2 {
                    rank.ht1 = ht2;
                    rank.pht1 = ht2;
                }
            }
            if let Some(clust) = st.node[node].clust {
                let yoff = if clust == gi {
                    0
                } else {
                    late_int_margin(g, st, clust)
                };
                if st.node[node].rank == st.graph(clust).minrank {
                    t.facts[clust].ht2 = t.facts[clust].ht2.max(ht2 + yoff as f64);
                }
                if st.node[node].rank == st.graph(clust).maxrank {
                    t.facts[clust].ht1 = t.facts[clust].ht1.max(ht2 + yoff as f64);
                }
            }
        }
    }
    let lbl = clust_ht(g, st, t, gi);
    let mut maxht = 0.0f64;
    let mut r = maxrank;
    {
        let top = st.graph(gi).rank[r].clone();
        st.node[top.v[0]].coord.1 = top.ht1;
    }
    loop {
        r -= 1;
        if r < minrank {
            break;
        }
        let ri = r;
        let ranksep = st.graph(gi).ranksep as f64;
        let d0 = st.graph(gi).rank[ri + 1].pht2 + st.graph(gi).rank[ri].pht1 + ranksep;
        let d1 = st.graph(gi).rank[ri + 1].ht2 + st.graph(gi).rank[ri].ht1 + CL_OFFSET as f64;
        let delta = d0.max(d1);
        if st.graph(gi).rank[ri].n > 0 {
            let v0 = st.graph(gi).rank[ri].v[0];
            let above = st.graph(gi).rank[ri + 1].v[0];
            // position.c:822 guards against an empty rank above (NULL v[0]).
            if above != usize::MAX {
                let y1 = st.node[above].coord.1;
                st.node[v0].coord.1 = y1 + delta;
            }
        }
        maxht = maxht.max(delta);
    }
    if lbl && st.graph(gi).flip() {
        adjust_ranks(g, st, t, gi, 0);
        if st.graph(gi).exact_ranksep {
            maxht = 0.0;
            let mut r = maxrank;
            let mut d0 = st.node[st.graph(gi).rank[r].v[0]].coord.1;
            loop {
                r -= 1;
                if r < minrank {
                    break;
                }
                let d1 = st.node[st.graph(gi).rank[r].v[0]].coord.1;
                let delta = d1 - d0;
                maxht = maxht.max(delta);
                d0 = d1;
            }
        }
    }
    if st.graph(gi).exact_ranksep {
        let mut r = maxrank - 1;
        while r >= minrank {
            if st.graph(gi).rank[r].n > 0 {
                let v0 = st.graph(gi).rank[r].v[0];
                let y1 = st.node[st.graph(gi).rank[r + 1].v[0]].coord.1;
                st.node[v0].coord.1 = y1 + maxht;
            }
            r -= 1;
        }
    }
    for n in nlist_order(st, gi) {
        let y = st.node[st.graph(root).rank[st.node[n].rank].v[0]].coord.1;
        st.node[n].coord.1 = y;
    }
}
fn dot_compute_bb(st: &mut DotState, t: &mut PosTables, gi: GraphIx, root: GraphIx) {
    let minrank = st.graph(gi).minrank;
    let maxrank = st.graph(gi).maxrank;
    let mut ll = (0.0f64, 0.0f64);
    let mut ur = (0.0f64, 0.0f64);
    if gi == DOT_ROOT {
        ll.0 = i32::MAX as f64;
        ur.0 = -(i32::MAX as f64);
        for r in minrank..=maxrank {
            let rg = st.graph(gi).rank[r].clone();
            let rnkn = rg.n;
            if rnkn == 0 {
                continue;
            }
            let Some(mut v) = rg.v.first().copied() else {
                continue;
            };
            let mut c: i32 = 1;
            while st.node[v].node_type != NORMAL && c < rnkn {
                v = rg.v[c as usize];
                c += 1;
            }
            if st.node[v].node_type == NORMAL {
                let x = st.node[v].coord.0 - st.node[v].lw;
                ll.0 = ll.0.min(x);
            } else {
                continue;
            }
            let mut v = rg.v[(rnkn - 1) as usize];
            let mut c: i32 = rnkn - 2;
            while st.node[v].node_type != NORMAL {
                v = rg.v[c as usize];
                c -= 1;
            }
            let x = st.node[v].coord.0 + st.node[v].rw;
            ur.0 = ur.0.max(x);
        }
        let offset = CL_OFFSET as f64;
        let clusters = st.graph(gi).clusters.clone();
        for c in clusters {
            ll.0 = ll.0.min(t.facts[c].bb.ll.0 - offset);
            ur.0 = ur.0.max(t.facts[c].bb.ur.0 + offset);
        }
    } else {
        let ln = t.facts[gi]
            .ln
            .expect("GD_ln set by make_lrvn (position.c:1081)");
        let rn = t.facts[gi]
            .rn
            .expect("GD_rn set by make_lrvn (position.c:1082)");
        ll.0 = st.node[ln].rank as f64;
        ur.0 = st.node[rn].rank as f64;
    }
    ll.1 = st.node[st.graph(root).rank[maxrank].v[0]].coord.1 - t.facts[gi].ht1;
    ur.1 = st.node[st.graph(root).rank[minrank].v[0]].coord.1 + t.facts[gi].ht2;
    t.facts[gi].bb = BoxF { ll, ur };
}
fn rec_bb(st: &mut DotState, t: &mut PosTables, gi: GraphIx, root: GraphIx) {
    let clusters = st.graph(gi).clusters.clone();
    for c in clusters {
        rec_bb(st, t, c, root);
    }
    dot_compute_bb(st, t, gi, root);
}
fn scale_bb(st: &mut DotState, t: &mut PosTables, gi: GraphIx, xf: f64, yf: f64) {
    let clusters = st.graph(gi).clusters.clone();
    for c in clusters {
        scale_bb(st, t, c, xf, yf);
    }
    t.facts[gi].bb.ll.0 *= xf;
    t.facts[gi].bb.ll.1 *= yf;
    t.facts[gi].bb.ur.0 *= xf;
    t.facts[gi].bb.ur.1 *= yf;
}
fn idealsize(st: &mut DotState, t: &PosTables, gi: GraphIx, minallowed: f64) -> bool {
    let relpage0 = st.graph(gi).drawing.page;
    if relpage0.0 < 0.001 || relpage0.1 < 0.001 {
        return false;
    }
    let margin = st.graph(gi).drawing.margin;
    let mut relpage = (relpage0.0 - margin.0, relpage0.1 - margin.1);
    relpage = (relpage.0 - margin.0, relpage.1 - margin.1);
    let b = (t.facts[gi].bb.ur.0, t.facts[gi].bb.ur.1);
    let xf = relpage.0 / b.0;
    let yf = relpage.1 / b.1;
    if xf >= 1.0 && yf >= 1.0 {
        return false;
    }
    let f = xf.min(yf);
    let mut xf = f.max(minallowed);
    let mut yf = xf;
    let mut big_r = (xf * b.0 / relpage.0).ceil();
    xf = big_r * relpage.0 / b.0;
    big_r = (yf * b.1 / relpage.1).ceil();
    yf = big_r * relpage.1 / b.1;
    st.graph_mut(gi).drawing.size = (b.0 * xf, b.1 * yf);
    true
}
fn set_aspect(st: &mut DotState, t: &mut PosTables, gi: GraphIx) {
    let (mut xf, mut yf) = (0.0f64, 0.0f64);
    rec_bb(st, t, gi, gi);
    if st.graph(gi).maxrank > 0 && st.graph(gi).drawing.ratio_kind != Ratio::None {
        let mut sz = (
            t.facts[gi].bb.ur.0 - t.facts[gi].bb.ll.0,
            t.facts[gi].bb.ur.1 - t.facts[gi].bb.ll.1,
        );
        if st.graph(gi).flip() {
            sz = (sz.1, sz.0);
        }
        let mut scale_it = true;
        let filled = if st.graph(gi).drawing.ratio_kind == Ratio::Auto {
            idealsize(st, t, gi, 0.5)
        } else {
            st.graph(gi).drawing.ratio_kind == Ratio::Fill
        };
        if filled {
            if st.graph(gi).drawing.size.0 <= 0.0 {
                scale_it = false;
            } else {
                xf = st.graph(gi).drawing.size.0 / sz.0;
                yf = st.graph(gi).drawing.size.1 / sz.1;
                if xf < 1.0 || yf < 1.0 {
                    if xf < yf {
                        yf /= xf;
                        xf = 1.0;
                    } else {
                        xf /= yf;
                        yf = 1.0;
                    }
                }
            }
        } else if st.graph(gi).drawing.ratio_kind == Ratio::Expand {
            if st.graph(gi).drawing.size.0 <= 0.0 {
                scale_it = false;
            } else {
                xf = st.graph(gi).drawing.size.0 / t.facts[gi].bb.ur.0;
                yf = st.graph(gi).drawing.size.1 / t.facts[gi].bb.ur.1;
                if xf > 1.0 && yf > 1.0 {
                    let scale = xf.min(yf);
                    xf = scale;
                    yf = scale;
                } else {
                    scale_it = false;
                }
            }
        } else if st.graph(gi).drawing.ratio_kind == Ratio::Value {
            let desired = st.graph(gi).drawing.ratio;
            let actual = sz.1 / sz.0;
            if actual < desired {
                yf = desired / actual;
                xf = 1.0;
            } else {
                xf = actual / desired;
                yf = 1.0;
            }
        } else {
            scale_it = false;
        }
        if scale_it {
            if st.graph(gi).flip() {
                std::mem::swap(&mut xf, &mut yf);
            }
            for n in nlist_order(st, gi) {
                st.node[n].coord.0 = (st.node[n].coord.0 * xf).round();
                st.node[n].coord.1 = (st.node[n].coord.1 * yf).round();
            }
            scale_bb(st, t, gi, xf, yf);
        }
    }
}
fn make_leafslots(st: &mut DotState, gi: GraphIx) {
    let minrank = st.graph(gi).minrank;
    let maxrank = st.graph(gi).maxrank;
    for r in minrank..=maxrank {
        let mut j: i32 = 0;
        {
            let n = st.graph(gi).rank[r].n.max(0) as usize;
            let vs = st.graph(gi).rank[r].v.clone();
            for &v in vs.iter().take(n) {
                st.node[v].order = j;
                if st.node[v].ranktype == LEAFSET {
                    j += st.node[v].uf_size;
                } else {
                    j += 1;
                }
            }
        }
        let n = st.graph(gi).rank[r].n;
        if j <= n {
            continue;
        }
        let mut new_v = vec![usize::MAX; j as usize];
        let vs = st.graph(gi).rank[r].v.clone();
        for &v in vs.iter().take(n.max(0) as usize).rev() {
            new_v[st.node[v].order as usize] = v;
        }
        debug_assert!(
            new_v.iter().all(|&x| x != usize::MAX),
            "position.c:992-996 calloc'd rank slot left unwritten"
        );
        let rank = &mut st.graph_mut(gi).rank[r];
        rank.n = j;
        rank.v.clone_from(&new_v);
    }
}
fn expand_leaves(st: &mut DotState, gi: GraphIx) {
    make_leafslots(st, gi);
    for n in nlist_order(st, gi) {
        let mut i = 0usize;
        while i < st.node[n].other.len() {
            let e = st.node[n].other[i];
            #[expect(
                clippy::eq_op,
                reason = "d == d reproduces C 16.1.0's dead ports_eq body"
            )]
            let d = st.node[st.edge[e].head].rank - st.node[st.edge[e].head].rank;
            if d == 0 {
                i += 1;
                continue;
            }
            let f = st.edge[e].to_orig.expect("ED_to_orig(e) (position.c:1027)");
            if !ports_eq(st, e, f) {
                zapinlist(&mut st.node[n].other, e);
                if d == 1 {
                    fast_edge(st, e);
                }
            } else {
                i += 1;
            }
        }
    }
}
fn make_lrvn(ctx: &mut LayoutCtx, st: &mut DotState, t: &mut PosTables, gi: GraphIx) {
    if t.facts[gi].ln.is_some() {
        return;
    }
    let ln = virtual_node(st, DOT_ROOT);
    st.node[ln].node_type = SLACKNODE;
    let rn = virtual_node(st, DOT_ROOT);
    st.node[rn].node_type = SLACKNODE;
    if t.facts[gi].label.is_some() && gi != DOT_ROOT && !st.graph(DOT_ROOT).flip() {
        let w = t.facts[gi].border[BOTTOM_IX]
            .0
            .max(t.facts[gi].border[TOP_IX].0);
        make_aux_edge(ctx, st, ln, rn, w, 0);
    }
    t.facts[gi].ln = Some(ln);
    t.facts[gi].rn = Some(rn);
}
fn contain_nodes(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    t: &mut PosTables,
    gi: GraphIx,
) {
    let margin = late_int_margin(g, st, gi);
    make_lrvn(ctx, st, t, gi);
    let ln = t.facts[gi]
        .ln
        .expect("GD_ln set by make_lrvn (position.c:1081)");
    let rn = t.facts[gi]
        .rn
        .expect("GD_rn set by make_lrvn (position.c:1082)");
    let name = g.subgraph(&st.graph(gi).path).name.clone();
    let minrank = st.graph(gi).minrank;
    let maxrank = st.graph(gi).maxrank;
    for r in minrank..=maxrank {
        let rg = st.graph(gi).rank[r].clone();
        if rg.n == 0 {
            continue;
        }
        let v0 = match rg.v.first().copied() {
            Some(v) => v,
            None => {
                ctx.diagnostics.record(
                    DiagLevel::Err,
                    format!("contain_nodes clust {name} rank {r} missing node\n"),
                );
                continue;
            }
        };
        make_aux_edge(
            ctx,
            st,
            ln,
            v0,
            st.node[v0].lw + margin as f64 + t.facts[gi].border[LEFT_IX].0,
            0,
        );
        let v1 = rg.v[(rg.n.max(0) - 1) as usize];
        make_aux_edge(
            ctx,
            st,
            v1,
            rn,
            st.node[v1].rw + margin as f64 + t.facts[gi].border[RIGHT_IX].0,
            0,
        );
    }
}
#[cfg(test)]
mod gate_tests {
    use super::c_round;
    #[test]
    fn c_round_is_half_away_from_zero() {
        assert_eq!(c_round(0.5), 1);
        assert_eq!(c_round(1.5), 2);
        assert_eq!(c_round(0.4), 0);
        assert_eq!(c_round(-0.5), -1);
        assert_eq!(c_round(-1.5), -2);
        assert_eq!(c_round(-0.4), 0);
    }
}
