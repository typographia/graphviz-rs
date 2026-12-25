//! `mincross.c` (1794 lines) — crossing minimization: the rank lists, the
#![allow(
    dead_code,
    reason = "module transcribed from C; unwired shapes kept for parity"
)]
use crate::cgraph::model::{AttrCat, Graph};
use crate::common::iter::IteratorExt as _;
use crate::layout::dot::class2;
use crate::layout::dot::cluster;
use crate::layout::dot::decomp;
use crate::layout::dot::dotinit::mapbool;
use crate::layout::dot::state::{
    self, AdjMatrix, CLUSTER, DOT_ROOT, DotState, EdgeIx, FLATORDER, GraphIx, NEW_RANK, NORMAL,
    VIRTUAL, VNodeId, find_flat_edge, flat_edge, graph_out_edges, members_of, merge_oneway,
};
use crate::layout::{DiagLevel, LayoutCtx, LayoutFailure};
use std::borrow::Cow;
const REVERSED: u8 = 3;
const MC_SCALE: i32 = 256;
const CONVERGENCE: f64 = 0.995;
const XT_MIN_MEAN_DEG: i64 = 0;
const NULLV: VNodeId = usize::MAX;
#[derive(Clone, Copy)]
struct Win {
    storage: GraphIx,
    base: i32,
}
pub struct Mcc {
    min_quit: i32,
    max_iter: i32,
    root: GraphIx,
    global_min_rank: i32,
    global_max_rank: i32,
    te_list: Vec<EdgeIx>,
    ti_list: Vec<i32>,
    re_mincross: bool,
    vwin: Vec<Vec<Win>>,
    count: Vec<i32>,
    row: Vec<VNodeId>,
    row_mvals: Vec<f64>,
    row_meta: Vec<RowMeta>,
    bit: Vec<i64>,
    best: Vec<(i32, VNodeId)>,
    xt: Xt,
}
impl Default for Mcc {
    fn default() -> Mcc {
        Mcc {
            min_quit: 0,
            max_iter: 0,
            root: DOT_ROOT,
            global_min_rank: 0,
            global_max_rank: 0,
            te_list: Vec::new(),
            ti_list: Vec::new(),
            re_mincross: false,
            vwin: Vec::new(),
            count: Vec::new(),
            row: Vec::new(),
            row_mvals: Vec::new(),
            row_meta: Vec::new(),
            bit: Vec::new(),
            best: Vec::new(),
            xt: Xt::default(),
        }
    }
}
impl Mcc {
    fn v_get(&self, st: &DotState, g: GraphIx, r: i32, i: i32) -> VNodeId {
        let w = self.vwin[g][(r - st.graph(g).rank.base()) as usize];
        st.graphs[w.storage].rank[r].v[(w.base + i) as usize]
    }
    fn v_set(&mut self, st: &mut DotState, g: GraphIx, r: i32, i: i32, v: VNodeId) {
        let w = self.vwin[g][(r - st.graph(g).rank.base()) as usize];
        st.graphs[w.storage].rank[r].v[(w.base + i) as usize] = v;
    }
    fn win(&self, st: &DotState, g: GraphIx, r: i32) -> Win {
        self.vwin[g][(r - st.graph(g).rank.base()) as usize]
    }
    fn xt_gate(&self, st: &DotState, gi: GraphIx) -> bool {
        let gd = st.graph(gi);
        let mut n: i64 = 0;
        let mut e: i64 = 0;
        for r in gd.minrank..=gd.maxrank {
            let w = self.win(st, gi, r);
            let rn = st.graph(gi).rank[r].n.max(0);
            let row = &st.graphs[w.storage].rank[r].v[w.base as usize..(w.base + rn) as usize];
            n += row.len() as i64;
            for &u in row {
                e += st.node[u].out.len() as i64;
            }
        }
        n > 0 && e / n >= XT_MIN_MEAN_DEG
    }
    fn xt_refresh(&mut self, st: &DotState, gi: GraphIx) {
        let on = self.xt_gate(st, gi);
        self.xt.store(gi, on);
    }
    fn mval(st: &mut DotState, v: VNodeId) -> &mut f64 {
        &mut st.node[v].mval
    }
    pub fn with_identity_windows(st: &DotState) -> Mcc {
        let mut mcc = Mcc::default();
        mcc.vwin = st.graphs.iter().enumerate().map_collect(|(gi, gd)| {
            vec![
                Win {
                    storage: gi,
                    base: 0
                };
                gd.rank.n_rows()
            ]
        });
        mcc
    }
}
fn port_order(st: &DotState, e: EdgeIx, head: bool) -> i32 {
    let p = if head {
        &st.edge[e].head_port
    } else {
        &st.edge[e].tail_port
    };
    i32::from(p.order)
}
fn new_matrix(initial_rows: usize, initial_columns: usize) -> AdjMatrix {
    AdjMatrix {
        nrows: initial_rows,
        ncols: initial_columns,
        data: vec![
            0u8;
            initial_rows * initial_columns / 8
                + usize::from(initial_rows * initial_columns % 8 != 0)
        ],
    }
}
fn free_matrix(flat: &mut Option<AdjMatrix>) {
    *flat = None;
}
fn zapinlist(list: &mut Vec<EdgeIx>, e: EdgeIx) {
    if let Some(i) = list.iter().position(|&x| x == e) {
        let last = list.len() - 1;
        list[i] = list[last];
        list.pop();
    }
}
fn delete_flat_edge(st: &mut DotState, e: EdgeIx) {
    if let Some(o) = st.edge[e].to_orig
        && st.edge[o].to_virt == Some(e)
    {
        st.edge[o].to_virt = None;
    }
    let (tail, head) = (st.edge[e].tail, st.edge[e].head);
    zapinlist(&mut st.node[tail].flat_out, e);
    zapinlist(&mut st.node[head].flat_in, e);
}
fn new_virtual_edge(st: &mut DotState, u: VNodeId, v: VNodeId, orig: Option<EdgeIx>) -> EdgeIx {
    let e = st.edge.len();
    let (count, xpenalty, weight, minlen, tail_port, head_port, to_orig, set_to_virt) = match orig {
        Some(o) => {
            let (otail, ohead) = (st.edge[o].tail, st.edge[o].head);
            let tail_port = if u == otail {
                st.edge[o].tail_port.clone()
            } else if u == ohead {
                st.edge[o].head_port.clone()
            } else {
                crate::common::shape::Port::center()
            };
            let head_port = if v == ohead {
                st.edge[o].head_port.clone()
            } else if v == otail {
                st.edge[o].tail_port.clone()
            } else {
                crate::common::shape::Port::center()
            };
            (
                st.edge[o].count,
                st.edge[o].xpenalty,
                st.edge[o].weight,
                st.edge[o].minlen,
                tail_port,
                head_port,
                Some(o),
                st.edge[o].to_virt.is_none(),
            )
        }
        None => (
            1,
            1,
            1,
            1,
            crate::common::shape::Port::center(),
            crate::common::shape::Port::center(),
            None,
            false,
        ),
    };
    st.edge.push(state::EdgeInfo {
        tail: u,
        head: v,
        edge_type: state::VIRTUAL,
        count,
        xpenalty,
        weight,
        minlen,
        tail_port,
        head_port,
        to_orig,
        ..state::EdgeInfo::default()
    });
    if let Some(o) = orig {
        if set_to_virt {
            st.edge[o].to_virt = Some(e);
        }
    }
    e
}
fn seq_of(st: &DotState, e: EdgeIx) -> usize {
    st.edge[e].to_orig.unwrap_or(e)
}
fn scale_clamp(original: i32, scale: f64) -> i32 {
    debug_assert!(original >= 0, "gv_math.h:80 assert(original >= 0)");
    if scale < 0.0 {
        return 0;
    }
    if scale > 1.0 && (original as f64) > i32::MAX as f64 / scale {
        return i32::MAX;
    }
    (original as f64 * scale) as i32
}
fn is_a_cluster(st: &DotState, g: &Graph, gi: GraphIx) -> bool {
    if gi == DOT_ROOT {
        return true;
    }
    let name = g.subgraph(&st.graph(gi).path).name.as_bytes();
    if name.len() >= 7 && name[..7].eq_ignore_ascii_case(b"cluster") {
        return true;
    }
    mapbool(
        g.attr(&st.graph(gi).path, AttrCat::Graph, "cluster")
            .unwrap_or(""),
    )
}
fn agcontains_node(st: &DotState, g: &Graph, gi: GraphIx, v: VNodeId) -> bool {
    if v >= g.n_nodes() {
        return false;
    }
    if st.graph(gi).path.is_empty() {
        return true;
    }
    let name = g.node_key(v);
    g.subgraph(&st.graph(gi).path).nodes.contains_key(&name)
}
fn agcontains_edge(st: &DotState, g: &Graph, gi: GraphIx, e: EdgeIx) -> bool {
    if st.graph(gi).path.is_empty() && e < g.edges.len() {
        return true;
    }
    let sub = g.subgraph(&st.graph(gi).path);
    let re = &g.edges[e];
    sub.edges
        .iter()
        .any(|s| s.tail == re.tail && s.head == re.head && s.key == re.key)
}
struct LabelNode {
    x: i32,
    lo: i32,
    hi: i32,
    np: VNodeId,
    out: Vec<usize>,
    inn: Vec<usize>,
    live: bool,
}
struct LabelEdge {
    tail: usize,
    head: usize,
    live: bool,
}
struct LabelGraph {
    nodes: Vec<LabelNode>,
    edges: Vec<LabelEdge>,
    sg: Vec<bool>,
}
impl LabelGraph {
    fn new() -> LabelGraph {
        LabelGraph {
            nodes: Vec::new(),
            edges: Vec::new(),
            sg: Vec::new(),
        }
    }
    fn agnnodes(&self) -> usize {
        self.nodes.iter().filter(|n| n.live).count()
    }
    fn agnnodes_sg(&self) -> usize {
        self.sg.iter().filter(|&&m| m).count()
    }
    fn agdegree(&self, n: usize, use_in: bool, use_out: bool) -> usize {
        let mut d = 0;
        if use_in {
            d += self.nodes[n]
                .inn
                .iter()
                .filter(|&&e| self.edges[e].live)
                .count();
        }
        if use_out {
            d += self.nodes[n]
                .out
                .iter()
                .filter(|&&e| self.edges[e].live)
                .count();
        }
        d
    }
    fn agedge(&mut self, tail: usize, head: usize) {
        let e = self.edges.len();
        self.edges.push(LabelEdge {
            tail,
            head,
            live: true,
        });
        self.nodes[tail].out.push(e);
        self.nodes[head].inn.push(e);
    }
    fn agdelnode_sg(&mut self, n: usize) {
        self.sg[n] = false;
    }
    fn agdeledge(&mut self, e: usize) {
        self.edges[e].live = false;
    }
    fn agsubnode(&mut self, n: usize) {
        self.sg[n] = true;
    }
    fn empty_comp(&mut self) {
        for m in self.sg.iter_mut() {
            *m = false;
        }
    }
}
fn label_idx(st: &DotState, lg: &LabelGraph, n: usize) -> i32 {
    st.node[lg.nodes[n].np].order
}
fn is_backedge(st: &DotState, lg: &LabelGraph, e: usize) -> bool {
    label_idx(st, lg, lg.edges[e].head) > label_idx(st, lg, lg.edges[e].tail)
}
fn find_source(lg: &LabelGraph) -> Option<usize> {
    for n in 0..lg.nodes.len() {
        if lg.sg[n] && lg.agdegree(n, true, false) == 0 {
            return Some(n);
        }
    }
    None
}
fn topsort(lg: &mut LabelGraph, arr: &mut Vec<VNodeId>) {
    while let Some(n) = find_source(lg) {
        arr.push(lg.nodes[n].np);
        lg.agdelnode_sg(n);
        let outs = lg.nodes[n].out.clone();
        for e in outs {
            lg.agdeledge(e);
        }
    }
}
fn get_comp(st: &DotState, lg: &mut LabelGraph, n: usize, indices: &mut [i32]) -> i32 {
    let mut backedge = 0;
    lg.nodes[n].x = 1;
    indices[lg.agnnodes_sg()] = label_idx(st, lg, n);
    lg.agsubnode(n);
    let outs = lg.nodes[n].out.clone();
    for e in outs {
        if !lg.edges[e].live {
            continue;
        }
        if is_backedge(st, lg, e) {
            backedge += 1;
        }
        let head = lg.edges[e].head;
        if lg.nodes[head].x == 0 {
            backedge += get_comp(st, lg, head, indices);
        }
    }
    let inns = lg.nodes[n].inn.clone();
    for e in inns {
        if !lg.edges[e].live {
            continue;
        }
        if is_backedge(st, lg, e) {
            backedge += 1;
        }
        let tail = lg.edges[e].tail;
        if lg.nodes[tail].x == 0 {
            backedge += get_comp(st, lg, tail, indices);
        }
    }
    backedge
}
fn fix_label_order(mcc: &mut Mcc, st: &mut DotState, gi: GraphIx, r: i32, lg: &mut LabelGraph) {
    let mut have_backedge = false;
    for ni in 0..lg.nodes.len() {
        let mut vi = ni + 1;
        while vi < lg.nodes.len() {
            if lg.nodes[vi].hi <= lg.nodes[ni].lo {
                have_backedge = true;
                lg.agedge(vi, ni);
            } else if lg.nodes[ni].hi <= lg.nodes[vi].lo {
                lg.agedge(ni, vi);
            }
            vi += 1;
        }
    }
    if !have_backedge {
        return;
    }
    let mut indices = vec![0i32; lg.agnnodes()];
    for ni in 0..lg.nodes.len() {
        if lg.nodes[ni].x != 0 || lg.agdegree(ni, true, true) == 0 {
            continue;
        }
        if get_comp(st, lg, ni, &mut indices) != 0 {
            let sz_before = lg.agnnodes_sg();
            let mut arr: Vec<VNodeId> = Vec::new();
            topsort(lg, &mut arr);
            debug_assert_eq!(
                arr.len(),
                sz_before,
                "mincross.c:277 assert(LIST_SIZE(&arr) == sz_before)"
            );
            crate::common::sort::sort(&mut indices[..arr.len()]);
            for (i, &np) in arr.iter().enumerate() {
                st.node[np].order = indices[i];
                mcc.v_set(st, gi, r, indices[i], np);
            }
        }
        lg.empty_comp();
    }
}
pub fn check_label_order(
    mcc: &mut Mcc,
    st: &mut DotState,
    _g: &Graph,
    gi: GraphIx,
    alg: &dyn Fn(&DotState, VNodeId) -> bool,
) {
    let mut lg: Option<LabelGraph> = None;
    for r in st.graph(gi).minrank..=st.graph(gi).maxrank {
        let rk_n = st.graph(gi).rank[r].n;
        for j in 0..rk_n {
            let u = mcc.v_get(st, gi, r, j);
            if alg(st, u) {
                lg.get_or_insert_with(LabelGraph::new);
                let lo = st.node[st.edge[st.node[u].out[0]].head].order;
                let hi = st.node[st.edge[st.node[u].out[1]].head].order;
                let (lo, hi) = if lo > hi { (hi, lo) } else { (lo, hi) };
                let lg = lg.as_mut().expect("lg just inserted");
                lg.nodes.push(LabelNode {
                    x: 0,
                    lo,
                    hi,
                    np: u,
                    out: Vec::new(),
                    inn: Vec::new(),
                    live: true,
                });
                lg.sg.push(false);
            }
        }
        if let Some(mut lg) = lg.take() {
            if lg.agnnodes() > 1 {
                fix_label_order(mcc, st, gi, r, &mut lg);
            }
        }
    }
}
pub fn dot_mincross(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
) -> Result<(), LayoutFailure> {
    let gi = DOT_ROOT;
    let mut mcc = Mcc::default();
    let mut i = 1usize;
    while i <= st.graph(gi).n_cluster {
        let clust = st.graph(gi).clusters[i - 1];
        if members_of(st, g, clust).is_empty() {
            ctx.diagnostics
                .record(DiagLevel::Warn, "removing empty cluster\n");
            st.graph_mut(gi).clusters.remove(i - 1);
            st.graph_mut(gi).n_cluster -= 1;
        } else {
            i += 1;
        }
    }
    init_mincross(&mut mcc, ctx, g, st, gi)?;
    #[allow(
        unused_assignments,
        reason = "C parity: the store is kept from C's control flow"
    )]
    let mut has_set_vlists = false;
    let mut nc: i64 = 0;
    for comp in 0..st.graph(gi).comp.len() {
        init_mccomp(&mut mcc, st, gi, comp);
        let mc = mincross(&mut mcc, ctx, g, st, gi, 0)?;
        nc += mc;
    }
    merge2(&mut mcc, st, gi);
    let n_cluster = st.graph(gi).n_cluster;
    for c in 1..=n_cluster {
        let clust = st.graph(gi).clusters[c - 1];
        let mc = mincross_clust(&mut mcc, ctx, g, st, clust)?;
        nc += mc;
    }
    has_set_vlists = true;
    let s = g.attr(&st.graph(gi).path, AttrCat::Graph, "remincross");
    let remincross = match s {
        None => true,
        Some(s) => mapbool(s),
    };
    if st.graph(gi).n_cluster > 0 && remincross {
        cluster::mark_lowclusters(g, st, gi);
        mcc.re_mincross = true;
        let mc = mincross(&mut mcc, ctx, g, st, gi, 2)?;
        nc = mc;
    }
    cleanup2(&mut mcc, g, st, gi, nc, has_set_vlists);
    Ok(())
}
fn init_mccomp(mcc: &mut Mcc, st: &mut DotState, gi: GraphIx, c: usize) {
    let head = st.graph(gi).comp[c];
    st.graph_mut(gi).nlist = Some(head.expect("GD_comp(g).list[c]"));
    if c > 0 {
        for r in st.graph(gi).minrank..=st.graph(gi).maxrank {
            let advance = st.graph(gi).rank[r].n;
            mcc.vwin[gi][(r - st.graph(gi).rank.base()) as usize].base += advance;
            st.graph_mut(gi).rank[r].n = 0;
        }
    }
}
fn betweenclust(st: &DotState, e: EdgeIx) -> bool {
    let mut e = e;
    while let Some(o) = st.edge[e].to_orig {
        e = o;
    }
    st.node[st.edge[e].tail].clust != st.node[st.edge[e].head].clust
}
fn do_ordering_node(
    _mcc: &mut Mcc,
    _g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    n: VNodeId,
    outflag: bool,
) {
    if st.node[n].clust.is_some() {
        return;
    }
    let mut sortlist: Vec<EdgeIx> = Vec::new();
    if outflag {
        for &e in &st.node[n].out {
            if !betweenclust(st, e) {
                sortlist.push(e);
            }
        }
    } else {
        for &e in &st.node[n].inn {
            if !betweenclust(st, e) {
                sortlist.push(e);
            }
        }
    }
    crate::common::sort::sort_by(&mut sortlist, &mut |&a, &b| edgeidcmpf(st, a, b));
    for k in 1..sortlist.len() {
        let f = sortlist[k];
        let e = sortlist[k - 1];
        let (u, v) = if outflag {
            (st.edge[e].head, st.edge[f].head)
        } else {
            (st.edge[e].tail, st.edge[f].tail)
        };
        if find_flat_edge(st, u, v).is_some() {
            return;
        }
        let fe = new_virtual_edge(st, u, v, None);
        st.edge[fe].edge_type = FLATORDER;
        flat_edge(st, gi, fe);
    }
}
fn do_ordering(mcc: &mut Mcc, g: &Graph, st: &mut DotState, gi: GraphIx, outflag: bool) {
    for n in members_of(st, g, gi) {
        do_ordering_node(mcc, g, st, gi, n, outflag);
    }
}
fn do_ordering_for_nodes(
    ctx: &mut LayoutCtx,
    mcc: &mut Mcc,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
) {
    let declared = g.attr_def(&[], AttrCat::Node, "ordering").is_some();
    if !declared {
        return;
    }
    for n in members_of(st, g, gi) {
        let ordering = crate::common::shape::text::late_string_node(g, n, "ordering", "");
        if streq(ordering, "out") {
            do_ordering_node(mcc, g, st, gi, n, true);
        } else if streq(ordering, "in") {
            do_ordering_node(mcc, g, st, gi, n, false);
        } else if !ordering.is_empty() {
            ctx.diagnostics.record(
                DiagLevel::Err,
                format!(
                    "ordering '{ordering}' not recognized for node '{}'.\n",
                    g.node_name(n)
                ),
            );
        }
    }
}
fn streq(a: &str, b: &str) -> bool {
    a == b
}
fn ordered_edges(ctx: &mut LayoutCtx, mcc: &mut Mcc, g: &Graph, st: &mut DotState, gi: GraphIx) {
    let g_ordering = g.attr_def(&[], AttrCat::Graph, "ordering").is_some();
    let n_ordering = g.attr_def(&[], AttrCat::Node, "ordering").is_some();
    if !g_ordering && !n_ordering {
        return;
    }
    if g_ordering {
        let ordering = g
            .attr(&st.graph(gi).path, AttrCat::Graph, "ordering")
            .unwrap_or("");
        if streq(ordering, "out") {
            do_ordering(mcc, g, st, gi, true);
        } else if streq(ordering, "in") {
            do_ordering(mcc, g, st, gi, false);
        } else if !ordering.is_empty() {
            ctx.diagnostics.record(
                DiagLevel::Err,
                format!("ordering '{ordering}' not recognized.\n"),
            );
        }
    } else {
        for subg in st.graph(gi).children.clone() {
            if !is_a_cluster(st, g, subg) {
                ordered_edges(ctx, mcc, g, st, subg);
            }
        }
        if n_ordering {
            do_ordering_for_nodes(ctx, mcc, g, st, gi);
        }
    }
}
fn mincross_clust(
    mcc: &mut Mcc,
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    gi: GraphIx,
) -> Result<i64, LayoutFailure> {
    cluster::expand_cluster(mcc, ctx, g, st, gi)?;
    install_windows(mcc, st, gi);
    ordered_edges(ctx, mcc, g, st, gi);
    flat_breakcycles(mcc, ctx, g, st, gi);
    flat_reorder(mcc, ctx, g, st, gi);
    let mut nc = mincross(mcc, ctx, g, st, gi, 2)?;
    let n_cluster = st.graph(gi).n_cluster;
    for c in 1..=n_cluster {
        let clust = st.graph(gi).clusters[c - 1];
        let mc = mincross_clust(mcc, ctx, g, st, clust)?;
        nc += mc;
    }
    save_vlist(mcc, st, gi);
    Ok(nc)
}
fn install_windows(mcc: &mut Mcc, st: &mut DotState, gi: GraphIx) {
    for r in st.graph(gi).minrank..=st.graph(gi).maxrank {
        let ri = r;
        let n = st.graph(gi).rank[ri].n;
        let first = st.graph(gi).rank[ri].v.first().copied().unwrap_or(NULLV);
        let base = if n > 0 && first != NULLV {
            st.node[first].order
        } else {
            0
        };
        mcc.vwin[gi][(ri - st.graph(gi).rank.base()) as usize] = Win {
            storage: DOT_ROOT,
            base,
        };
    }
}
#[inline(always)]
fn left2right(mcc: &Mcc, _g: &Graph, st: &DotState, gi: GraphIx, v: VNodeId, w: VNodeId) -> bool {
    let (nv, nw) = (&st.node[v], &st.node[w]);
    if !mcc.re_mincross {
        if nv.clust != nw.clust && nv.clust.is_some() && nw.clust.is_some() {
            let vv = nv.ranktype == CLUSTER && nv.node_type == VIRTUAL;
            let wv = nw.ranktype == CLUSTER && nw.node_type == VIRTUAL;
            return !(vv || wv);
        }
    } else if nv.clust != nw.clust {
        return true;
    }
    let Some(m) = st.graph(gi).rank[nv.rank].flat.as_ref() else {
        return false;
    };
    let (v, w) = if st.graph(gi).flip() { (w, v) } else { (v, w) };
    m.get(
        st.node[v].low.max(0) as usize,
        st.node[w].low.max(0) as usize,
    )
}

#[derive(Clone, Copy, Default)]
struct RowMeta {
    clust: Option<GraphIx>,
    low: i32,
    clvirt: bool,
}
#[inline(always)]
fn l2r_fast(
    re_mincross: bool,
    lm: RowMeta,
    rm: RowMeta,
    flat: Option<&AdjMatrix>,
    flip: bool,
) -> bool {
    if !re_mincross {
        if lm.clust != rm.clust && lm.clust.is_some() && rm.clust.is_some() {
            if lm.clvirt || rm.clvirt {
                return false;
            }
            return true;
        }
    } else if lm.clust != rm.clust {
        return true;
    }
    let Some(m) = flat else {
        return false;
    };
    let (lv, rv) = if flip {
        (rm.low, lm.low)
    } else {
        (lm.low, rm.low)
    };
    m.get(lv.max(0) as usize, rv.max(0) as usize)
}
#[derive(Clone, Copy)]
struct Triple {
    order: i32,
    xpen: i32,
    port: f64,
    suf: i64,
}
fn cmp_triple(a: &Triple, b: &Triple) -> std::cmp::Ordering {
    a.order
        .cmp(&b.order)
        .then_with(|| a.port.total_cmp(&b.port))
}
fn insertion_sort_triples(items: &mut [Triple]) {
    use std::cmp::Ordering;
    for i in 1..items.len() {
        let value = items[i];
        let mut j = i;
        while j > 0 {
            let prev = &items[j - 1];
            if cmp_triple(prev, &value) != Ordering::Greater {
                break;
            }
            items[j] = *prev;
            j -= 1;
        }
        items[j] = value;
    }
}
// Crossing minimization sorts the same rank slices on every pass; keep the
// stable merge concrete (inlined `cmp_triple`) and reuse one scratch buffer per
// Xt build so hot sorts do not allocate or pay an erased comparator per compare.
fn sort_triples(s: &mut [Triple], scratch: &mut Vec<Triple>) {
    const INSERTION_MAX: usize = 16;
    let n = s.len();
    if n < 2 {
        return;
    }
    if n <= INSERTION_MAX {
        insertion_sort_triples(s);
        return;
    }
    scratch.clear();
    scratch.extend_from_slice(s);
    for chunk in scratch.chunks_mut(INSERTION_MAX) {
        insertion_sort_triples(chunk);
    }
    let in_items = {
        let mut src: &mut [Triple] = &mut scratch[..];
        let mut dst: &mut [Triple] = s;
        let mut width = INSERTION_MAX;
        let mut in_items = false;
        while width < n {
            let mut start = 0usize;
            while start < n {
                let mid = (start + width).min(n);
                let end = (start + 2 * width).min(n);
                if mid == end {
                    dst[start..end].copy_from_slice(&src[start..end]);
                    start = end;
                    continue;
                }
                let left = &src[start..mid];
                let right = &src[mid..end];
                let out = &mut dst[start..end];
                let (mut i, mut j, mut k) = (0usize, 0usize, 0usize);
                while i < left.len() && j < right.len() {
                    if cmp_triple(&left[i], &right[j]) != std::cmp::Ordering::Greater {
                        out[k] = left[i];
                        i += 1;
                    } else {
                        out[k] = right[j];
                        j += 1;
                    }
                    k += 1;
                }
                if i < left.len() {
                    out[k..].copy_from_slice(&left[i..]);
                } else if j < right.len() {
                    out[k..].copy_from_slice(&right[j..]);
                }
                start = end;
            }
            std::mem::swap(&mut src, &mut dst);
            in_items = !in_items;
            width = width.saturating_mul(2);
        }
        in_items
    };
    if !in_items {
        s.copy_from_slice(&scratch[..n]);
    }
}
fn finish_suffix(s: &mut [Triple]) {
    let mut acc: i64 = 0;
    for t in s.iter_mut().rev() {
        acc += t.xpen as i64;
        t.suf = acc;
    }
}
#[derive(Clone, Copy, Default)]
struct CEdge {
    to: VNodeId,
    port: f64,
    xpen: i32,
}
#[derive(Clone, Copy, Default)]
struct CAdj {
    tag: u32,
    io: u32,
    il: u32,
    oo: u32,
    ol: u32,
}
#[derive(Default)]
struct Xt {
    on: Vec<bool>,
    off_in: Vec<u32>,
    off_out: Vec<u32>,
    inn: Vec<Triple>,
    out: Vec<Triple>,
    sort_scratch: Vec<Triple>,
    slow: bool,
    adj_gen: u32,
    adj: Vec<CAdj>,
    c_in: Vec<CEdge>,
    c_out: Vec<CEdge>,
    meta: Vec<RowMeta>,
}
impl Xt {
    #[inline]
    fn on(&self, gi: GraphIx) -> bool {
        self.on.get(gi).copied().unwrap_or(false)
    }
    fn store(&mut self, gi: GraphIx, on: bool) {
        if self.on.len() <= gi {
            self.on.resize(gi + 1, false);
        }
        self.on[gi] = on;
    }
    fn reset_adj(&mut self) {
        self.adj_gen = self.adj_gen.wrapping_add(1);
        if self.adj_gen == 0 {
            for a in self.adj.iter_mut() {
                a.tag = 0;
            }
            self.adj_gen = 1;
        }
        self.c_in.clear();
        self.c_out.clear();
    }
    fn ensure_adj(&mut self, st: &DotState, u: VNodeId) -> CAdj {
        let cur_gen = self.adj_gen;
        if self.adj.len() <= u {
            self.adj.resize(u + 1, CAdj::default());
        }
        let a = self.adj[u];
        if a.tag == cur_gen && cur_gen != 0 {
            return a;
        }
        let io = self.c_in.len() as u32;
        let oo = self.c_out.len() as u32;
        for &e in &st.node[u].inn {
            let t = st.edge[e].tail;
            self.c_in.push(CEdge {
                to: t,
                port: st.edge[e].tail_port.p.0,
                xpen: st.edge[e].xpenalty,
            });
        }
        let il = self.c_in.len() as u32 - io;
        for &e in &st.node[u].out {
            let h = st.edge[e].head;
            self.c_out.push(CEdge {
                to: h,
                port: st.edge[e].head_port.p.0,
                xpen: st.edge[e].xpenalty,
            });
        }
        let ol = self.c_out.len() as u32 - oo;
        let c = CAdj {
            tag: cur_gen,
            io,
            il,
            oo,
            ol,
        };
        self.adj[u] = c;
        c
    }
    fn build(&mut self, st: &DotState, w: Win, gi: GraphIx, r: i32, n: i32) {
        self.off_in.clear();
        self.off_in.push(0);
        self.off_out.clear();
        self.off_out.push(0);
        self.inn.clear();
        self.out.clear();
        self.slow = false;
        self.meta.clear();
        let row = &st.graphs[w.storage].rank[r].v[w.base as usize..(w.base + n) as usize];
        for (i, &u) in row.iter().enumerate() {
            let order_pin = if w.storage == gi {
                i as i32
            } else {
                w.base + i as i32
            };
            debug_assert_eq!(
                st.node[u].order, order_pin,
                "F-1 snapshot: ND_order == the phase's reorder pin"
            );
            let nd = &st.node[u];
            self.meta.push(RowMeta {
                clust: nd.clust,
                low: nd.low,
                clvirt: nd.ranktype == CLUSTER && nd.node_type == VIRTUAL,
            });
            let a = self.ensure_adj(st, u);
            let in_start = self.inn.len();
            if a.il == 1 {
                let ce = self.c_in[a.io as usize];
                let port = ce.port;
                let xpen = ce.xpen;
                if port.is_nan() || xpen.unsigned_abs() > 46340 {
                    self.slow = true;
                }
                self.inn.push(Triple {
                    order: st.node[ce.to].order,
                    xpen,
                    port,
                    suf: xpen as i64,
                });
            } else if a.il > 1 {
                for j in a.io as usize..(a.io + a.il) as usize {
                    let ce = self.c_in[j];
                    let port = ce.port;
                    let xpen = ce.xpen;
                    if port.is_nan() || xpen.unsigned_abs() > 46340 {
                        self.slow = true;
                    }
                    self.inn.push(Triple {
                        order: st.node[ce.to].order,
                        xpen,
                        port,
                        suf: 0,
                    });
                }
                sort_triples(&mut self.inn[in_start..], &mut self.sort_scratch);
                finish_suffix(&mut self.inn[in_start..]);
            }
            self.off_in.push(self.inn.len() as u32);
            let out_start = self.out.len();
            if a.ol == 1 {
                let ce = self.c_out[a.oo as usize];
                let port = ce.port;
                let xpen = ce.xpen;
                if port.is_nan() || xpen.unsigned_abs() > 46340 {
                    self.slow = true;
                }
                self.out.push(Triple {
                    order: st.node[ce.to].order,
                    xpen,
                    port,
                    suf: xpen as i64,
                });
            } else if a.ol > 1 {
                for j in a.oo as usize..(a.oo + a.ol) as usize {
                    let ce = self.c_out[j];
                    let port = ce.port;
                    let xpen = ce.xpen;
                    if port.is_nan() || xpen.unsigned_abs() > 46340 {
                        self.slow = true;
                    }
                    self.out.push(Triple {
                        order: st.node[ce.to].order,
                        xpen,
                        port,
                        suf: 0,
                    });
                }
                sort_triples(&mut self.out[out_start..], &mut self.sort_scratch);
                finish_suffix(&mut self.out[out_start..]);
            }
            self.off_out.push(self.out.len() as u32);
        }
    }
    #[inline]
    fn in_range(&self, s: usize) -> &[Triple] {
        &self.inn[self.off_in[s] as usize..self.off_in[s + 1] as usize]
    }
    #[inline]
    fn out_range(&self, s: usize) -> &[Triple] {
        &self.out[self.off_out[s] as usize..self.off_out[s + 1] as usize]
    }
}
fn in_cross(st: &DotState, v: VNodeId, w: VNodeId) -> i64 {
    let mut cross: i64 = 0;
    for &e2 in &st.node[w].inn {
        let cnt = st.edge[e2].xpenalty;
        let inv = st.node[st.edge[e2].tail].order;
        for &e1 in &st.node[v].inn {
            let t = st.node[st.edge[e1].tail].order - inv;
            if t > 0 || (t == 0 && st.edge[e1].tail_port.p.0 > st.edge[e2].tail_port.p.0) {
                cross += (st.edge[e1].xpenalty * cnt) as i64;
            }
        }
    }
    cross
}
fn out_cross(st: &DotState, v: VNodeId, w: VNodeId) -> i32 {
    let mut cross: i32 = 0;
    for &e2 in &st.node[w].out {
        let cnt = st.edge[e2].xpenalty;
        let inv = st.node[st.edge[e2].head].order;
        for &e1 in &st.node[v].out {
            let t = st.node[st.edge[e1].head].order - inv;
            if t > 0 || (t == 0 && st.edge[e1].head_port.p.0 > st.edge[e2].head_port.p.0) {
                cross += st.edge[e1].xpenalty * cnt;
            }
        }
    }
    cross
}
#[inline]
fn cross_slices(a: &[Triple], b: &[Triple]) -> (i64, i64) {
    if a.is_empty() || b.is_empty() {
        return (0, 0);
    }
    let total_a = a[0].suf;
    let mut p_lt = 0usize;
    let mut p_gt = 0usize;
    let mut c0: i64 = 0;
    let mut c1: i64 = 0;
    for e2 in b {
        let ord = e2.order;
        let port = e2.port;
        let xp = e2.xpen as i64;
        while p_lt < a.len()
            && (a[p_lt].order < ord || (a[p_lt].order == ord && a[p_lt].port < port))
        {
            p_lt += 1;
        }
        if p_gt < p_lt {
            p_gt = p_lt;
        }
        while p_gt < a.len()
            && !(a[p_gt].order > ord || (a[p_gt].order == ord && a[p_gt].port > port))
        {
            p_gt += 1;
        }
        let suf_lt = if p_lt < a.len() { a[p_lt].suf } else { 0 };
        let suf_gt = if p_gt < a.len() { a[p_gt].suf } else { 0 };
        c0 += suf_gt * xp;
        c1 += (total_a - suf_lt) * xp;
    }
    (c0, c1)
}
fn exchange(mcc: &mut Mcc, st: &mut DotState, v: VNodeId, w: VNodeId) {
    let r = st.node[v].rank;
    let vi = st.node[v].order;
    let wi = st.node[w].order;
    st.node[v].order = wi;
    mcc.v_set(st, mcc.root, r, wi, v);
    st.node[w].order = vi;
    mcc.v_set(st, mcc.root, r, vi, w);
}
fn transpose_step(
    mcc: &mut Mcc,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    r: i32,
    reverse: bool,
) -> i64 {
    let mut rv: i64 = 0;
    st.graph_mut(gi).rank[r].candidate = false;
    let n = st.graph(gi).rank[r].n;
    let mut left = if n > 0 {
        mcc.v_get(st, gi, r, 0)
    } else {
        NULLV
    };
    for i in 0..n.max(0) - 1 {
        let i = i as i32;
        let right = mcc.v_get(st, gi, r, i + 1);
        debug_assert!(
            st.node[left].order < st.node[right].order,
            "mincross.c:645 assert(ND_order(v) < ND_order(w))"
        );
        if left2right(mcc, g, st, gi, left, right) {
            left = right;
            continue;
        }
        let mut c0: i64 = 0;
        let mut c1: i64 = 0;
        if r > 0 {
            c0 += in_cross(st, left, right) as i64;
            c1 += in_cross(st, right, left) as i64;
        }
        if st.graph(gi).rank[r + 1].n > 0 {
            c0 += out_cross(st, left, right) as i64;
            c1 += out_cross(st, right, left) as i64;
        }
        if c1 < c0 || (c0 > 0 && reverse && c1 == c0) {
            exchange(mcc, st, left, right);
            rv += c0 - c1;
            st.graph_mut(mcc.root).rank[r].valid = false;
            st.graph_mut(gi).rank[r].candidate = true;
            if r > st.graph(gi).minrank {
                st.graph_mut(mcc.root).rank[r - 1].valid = false;
                st.graph_mut(gi).rank[r - 1].candidate = true;
            }
            if r < st.graph(gi).maxrank {
                st.graph_mut(mcc.root).rank[r + 1].valid = false;
                st.graph_mut(gi).rank[r + 1].candidate = true;
            }
        } else {
            left = right;
        }
    }
    rv
}
fn transpose_step_xt(
    mcc: &mut Mcc,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    r: i32,
    reverse: bool,
) -> i64 {
    let mut rv: i64 = 0;
    st.graph_mut(gi).rank[r].candidate = false;
    let n = st.graph(gi).rank[r].n;
    let mut xt = std::mem::take(&mut mcc.xt);
    if n > 1 {
        let w = mcc.win(st, gi, r);
        xt.build(st, w, gi, r, n);
    }
    if xt.slow {
        mcc.xt = xt;
        return transpose_step(mcc, g, st, gi, r, reverse);
    }
    // Hoist the rank window and graph bounds out of the pair sweep; exchange()
    // still updates the root window exactly as the C transpose_step does.
    let w = mcc.win(st, gi, r);
    let storage = w.storage;
    let base = w.base as usize;
    let gmin = st.graph(gi).minrank;
    let gmax = st.graph(gi).maxrank;
    let next_nonempty = st.graph(gi).rank[r + 1].n > 0;
    let flip = st.graph(gi).flip();
    let re_mincross = mcc.re_mincross;
    let mut left = if n > 0 {
        st.graphs[storage].rank[r].v[base]
    } else {
        NULLV
    };
    let mut lslot = 0usize;
    for i in 0..n.max(0) - 1 {
        let i = i as i32;
        let right = st.graphs[storage].rank[r].v[base + i as usize + 1];
        let rslot = i as usize + 1;
        debug_assert!(
            st.node[left].order < st.node[right].order,
            "mincross.c:645 assert(ND_order(v) < ND_order(w))"
        );
        let l2r = {
            let flat = st.graph(gi).rank[r].flat.as_ref();
            l2r_fast(re_mincross, xt.meta[lslot], xt.meta[rslot], flat, flip)
        };
        if l2r {
            left = right;
            lslot = rslot;
            continue;
        }
        let mut c0: i64 = 0;
        let mut c1: i64 = 0;
        if r > 0 {
            let (x0, x1) = cross_slices(xt.in_range(lslot), xt.in_range(rslot));
            c0 += x0;
            c1 += x1;
        }
        if next_nonempty {
            let (o0, o1) = cross_slices(xt.out_range(lslot), xt.out_range(rslot));
            c0 += o0 as i32 as i64;
            c1 += o1 as i32 as i64;
        }
        if c1 < c0 || (c0 > 0 && reverse && c1 == c0) {
            exchange(mcc, st, left, right);
            rv += c0 - c1;
            st.graph_mut(mcc.root).rank[r].valid = false;
            st.graph_mut(gi).rank[r].candidate = true;
            if r > gmin {
                st.graph_mut(mcc.root).rank[r - 1].valid = false;
                st.graph_mut(gi).rank[r - 1].candidate = true;
            }
            if r < gmax {
                st.graph_mut(mcc.root).rank[r + 1].valid = false;
                st.graph_mut(gi).rank[r + 1].candidate = true;
            }
        } else {
            left = right;
            lslot = rslot;
        }
    }
    mcc.xt = xt;
    rv
}
fn transpose(mcc: &mut Mcc, g: &Graph, st: &mut DotState, gi: GraphIx, reverse: bool) {
    for r in st.graph(gi).minrank..=st.graph(gi).maxrank {
        st.graph_mut(gi).rank[r].candidate = true;
    }
    let mut delta: i64;
    loop {
        delta = 0;
        for r in st.graph(gi).minrank..=st.graph(gi).maxrank {
            if st.graph(gi).rank[r].candidate {
                delta += if mcc.xt.on(gi) {
                    transpose_step_xt(mcc, g, st, gi, r, reverse)
                } else {
                    transpose_step(mcc, g, st, gi, r, reverse)
                };
            }
        }
        if delta < 1 {
            break;
        }
    }
}
fn mincross(
    mcc: &mut Mcc,
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    gi: GraphIx,
    startpass: i32,
) -> Result<i64, LayoutFailure> {
    mcc.xt.reset_adj();
    let endpass = 2;
    let mut maxthispass;
    let (mut cur_cross, mut best_cross) = if startpass > 1 {
        let c = ncross(mcc, st);
        save_best(mcc, st, gi);
        (c, c)
    } else {
        (i64::MAX, i64::MAX)
    };
    for pass in startpass..=endpass {
        if pass <= 1 {
            maxthispass = 4.min(mcc.max_iter);
            if gi == DOT_ROOT {
                build_ranks(mcc, g, st, gi, pass)?;
            }
            if pass == 0 {
                flat_breakcycles(mcc, ctx, g, st, gi);
            }
            flat_reorder(mcc, ctx, g, st, gi);
            mcc.xt.reset_adj();
            cur_cross = ncross(mcc, st);
            if cur_cross <= best_cross {
                save_best(mcc, st, gi);
                best_cross = cur_cross;
            }
        } else {
            maxthispass = mcc.max_iter;
            if cur_cross > best_cross {
                restore_best(mcc, st, gi);
            }
            cur_cross = best_cross;
        }
        let mut trying: i32 = 0;
        for iter in 0..maxthispass {
            let _ = (pass, iter, trying, cur_cross, best_cross);
            if trying >= mcc.min_quit {
                break;
            }
            trying += 1;
            if cur_cross == 0 {
                break;
            }
            mincross_step(mcc, g, st, gi, iter);
            cur_cross = ncross(mcc, st);
            if cur_cross <= best_cross {
                save_best(mcc, st, gi);
                if (cur_cross as f64) < CONVERGENCE * best_cross as f64 {
                    trying = 0;
                }
                best_cross = cur_cross;
            }
        }
        if cur_cross == 0 {
            break;
        }
    }
    if cur_cross > best_cross {
        restore_best(mcc, st, gi);
    }
    if best_cross > 0 {
        transpose(mcc, g, st, gi, false);
        best_cross = ncross(mcc, st);
    }
    Ok(best_cross)
}
fn restore_best(mcc: &mut Mcc, st: &mut DotState, gi: GraphIx) {
    for r in st.graph(gi).minrank..=st.graph(gi).maxrank {
        let n = st.graph(gi).rank[r].n;
        for i in 0..n {
            let v = mcc.v_get(st, gi, r, i);
            st.node[v].order = st.node[v].coord.0 as i32;
        }
    }
    for r in st.graph(gi).minrank..=st.graph(gi).maxrank {
        st.graph_mut(mcc.root).rank[r].valid = false;
        let w = mcc.win(st, gi, r);
        let n = st.graph(gi).rank[r].n as usize;
        mcc.best.clear();
        mcc.best.extend(
            st.graphs[w.storage].rank[r].v[w.base as usize..w.base as usize + n]
                .iter()
                .map(|&v| (st.node[v].order, v)),
        );
        crate::common::sort::sort_by_key(&mut mcc.best, &mut |&(key, _)| key);
        for (i, &(_, v)) in mcc.best.iter().enumerate() {
            st.graphs[w.storage].rank[r].v[w.base as usize + i] = v;
        }
    }
}
fn save_best(mcc: &mut Mcc, st: &mut DotState, gi: GraphIx) {
    for r in st.graph(gi).minrank..=st.graph(gi).maxrank {
        let n = st.graph(gi).rank[r].n;
        for i in 0..n {
            let v = mcc.v_get(st, gi, r, i);
            st.node[v].coord.0 = st.node[v].order as f64;
        }
    }
}
fn merge_components(mcc: &mut Mcc, st: &mut DotState, gi: GraphIx) {
    if st.graph(gi).comp.len() <= 1 {
        return;
    }
    let mut u: Option<VNodeId> = None;
    for c in 0..st.graph(gi).comp.len() {
        let mut v = st.graph(gi).comp[c].expect("GD_comp(g).list[c]");
        if let Some(uu) = u {
            st.node[uu].next = Some(v);
        }
        st.node[v].prev = u;
        while let Some(next) = st.node[v].next {
            v = next;
        }
        u = Some(v);
    }
    st.graph_mut(gi).comp = vec![st.graph(gi).comp[0]];
    st.graph_mut(gi).nlist = st.graph(gi).comp[0];
    st.graph_mut(gi).minrank = mcc.global_min_rank;
    st.graph_mut(gi).maxrank = mcc.global_max_rank;
}
fn merge2(mcc: &mut Mcc, st: &mut DotState, gi: GraphIx) {
    merge_components(mcc, st, gi);
    for r in st.graph(gi).minrank..=st.graph(gi).maxrank {
        let ri = r;
        let an = st.graph(gi).rank[ri].an;
        st.graph_mut(gi).rank[ri].n = an;
        mcc.vwin[gi][(ri - st.graph(gi).rank.base()) as usize].base = 0;
        for i in 0..an {
            let v = st.graph(gi).rank[ri].v[i as usize];
            if v == NULLV {
                st.graph_mut(gi).rank[ri].n = i;
                break;
            }
            st.node[v].order = i;
        }
    }
    mcc.xt_refresh(st, gi);
}
fn cleanup2(mcc: &mut Mcc, g: &Graph, st: &mut DotState, gi: GraphIx, nc: i64, has_vlists: bool) {
    if !mcc.ti_list.is_empty() {
        mcc.ti_list = Vec::new();
    }
    if !mcc.te_list.is_empty() {
        mcc.te_list = Vec::new();
    }
    if has_vlists {
        let n_cluster = st.graph(gi).n_cluster;
        for c in 1..=n_cluster {
            let clust = st.graph(gi).clusters[c - 1];
            rec_reset_vlists(mcc, g, st, clust);
        }
    }
    for r in st.graph(gi).minrank..=st.graph(gi).maxrank {
        let ri = r;
        let n = st.graph(gi).rank[ri].n;
        for i in 0..n {
            let v = mcc.v_get(st, gi, r, i);
            st.node[v].order = i;
            let mut j = 0usize;
            while j < st.node[v].flat_out.len() {
                let e = st.node[v].flat_out[j];
                if st.edge[e].edge_type == FLATORDER {
                    delete_flat_edge(st, e);
                } else {
                    j += 1;
                }
            }
        }
        free_matrix(&mut st.graph_mut(gi).rank[ri].flat);
    }
    let _ = nc;
}
fn neighbor(mcc: &Mcc, st: &DotState, v: VNodeId, dir: i32) -> Option<VNodeId> {
    let r = st.node[v].rank;
    let order = st.node[v].order;
    let w = mcc.vwin[mcc.root][(r - st.graph(mcc.root).rank.base()) as usize];
    let idx = w.base
        + if dir < 0 {
            if order > 0 {
                order - 1
            } else {
                return None;
            }
        } else {
            order + 1
        };
    if idx < 0 {
        return None;
    }
    let slot = st.graphs[w.storage].rank[r].v.get(idx as usize).copied();
    match slot {
        Some(rv) if rv != NULLV => {
            debug_assert!(
                (st.node[rv].order - order) * dir > 0,
                "mincross.c:880 assert(rv == 0 || (ND_order(rv) - ND_order(v)) * dir > 0)"
            );
            Some(rv)
        }
        _ => None,
    }
}
fn is_a_normal_node_of(g: &Graph, st: &DotState, gi: GraphIx, v: VNodeId) -> bool {
    st.node[v].node_type == NORMAL && agcontains_node(st, g, gi, v)
}
fn is_a_vnode_of_an_edge_of(g: &Graph, st: &DotState, gi: GraphIx, v: VNodeId) -> bool {
    if st.node[v].node_type == VIRTUAL && st.node[v].inn.len() == 1 && st.node[v].out.len() == 1 {
        if st.graph(gi).path.is_empty() {
            return true;
        }
        let mut e = st.node[v].out[0];
        while st.edge[e].edge_type != NORMAL {
            e = st.edge[e]
                .to_orig
                .expect("mincross.c:891 ED_to_orig chain reaches a NORMAL edge");
        }
        if agcontains_edge(st, g, gi, e) {
            return true;
        }
    }
    false
}
fn inside_cluster(g: &Graph, st: &DotState, gi: GraphIx, v: VNodeId) -> bool {
    is_a_normal_node_of(g, st, gi, v) || is_a_vnode_of_an_edge_of(g, st, gi, v)
}
fn furthestnode(mcc: &Mcc, g: &Graph, st: &DotState, gi: GraphIx, v: VNodeId, dir: i32) -> VNodeId {
    let mut rv = v;
    let mut u = v;
    while let Some(next) = neighbor(mcc, st, u, dir) {
        u = next;
        if is_a_normal_node_of(g, st, gi, u) {
            rv = u;
        } else if is_a_vnode_of_an_edge_of(g, st, gi, u) {
            rv = u;
        }
    }
    rv
}
pub fn save_vlist(mcc: &mut Mcc, st: &mut DotState, gi: GraphIx) {
    if !st.graph(gi).rankleader.is_empty() {
        for r in st.graph(gi).minrank..=st.graph(gi).maxrank {
            let v0 = if st.graph(gi).rank[r].v.is_empty() {
                NULLV
            } else {
                mcc.v_get(st, gi, r, 0)
            };
            st.graph_mut(gi).rankleader[r as usize] = if v0 == NULLV { None } else { Some(v0) };
        }
    }
}
pub fn rec_save_vlists(mcc: &mut Mcc, g: &Graph, st: &mut DotState, gi: GraphIx) {
    save_vlist(mcc, st, gi);
    let n_cluster = st.graph(gi).n_cluster;
    for c in 1..=n_cluster {
        let clust = st.graph(gi).clusters[c - 1];
        rec_save_vlists(mcc, g, st, clust);
    }
}
pub fn rec_reset_vlists(mcc: &mut Mcc, g: &Graph, st: &mut DotState, gi: GraphIx) {
    let n_cluster = st.graph(gi).n_cluster;
    for c in 1..=n_cluster {
        let clust = st.graph(gi).clusters[c - 1];
        rec_reset_vlists(mcc, g, st, clust);
    }
    if !st.graph(gi).rankleader.is_empty() {
        for r in st.graph(gi).minrank..=st.graph(gi).maxrank {
            let v = match st.graph(gi).rankleader[r as usize] {
                Some(v) => v,
                None => continue,
            };
            let u = furthestnode(mcc, g, st, gi, v, -1);
            let w = furthestnode(mcc, g, st, gi, v, 1);
            st.graph_mut(gi).rankleader[r as usize] = Some(u);
            let u_order = st.node[u].order;
            let w_order = st.node[w].order;
            mcc.vwin[gi][(r - st.graph(gi).rank.base()) as usize] = Win {
                storage: DOT_ROOT,
                base: u_order,
            };
            st.graph_mut(gi).rank[r].n = w_order - u_order + 1;
            let win = st.graph(DOT_ROOT).rank[r].v[u_order as usize..=(w_order as usize)].to_vec();
            st.graph_mut(gi).rank[r].v = win;
        }
    }
}
const FILLER_NAME_PREFIX: &str = "%_new_rank_";
fn new_rank_subgraph(g: &mut Graph, st: &mut DotState) -> GraphIx {
    let idx = g.open_subgraph(&[], Some("_new_rank"));
    if let Some(gi) = (0..st.graphs.len()).find(|&gi| st.graphs[gi].path == [idx]) {
        return gi;
    }
    let gi = st.graphs.len();
    st.graphs.push(state::GraphInfo {
        path: vec![idx],
        parent: Some(DOT_ROOT),
        ..state::GraphInfo::default()
    });
    st.graph_mut(DOT_ROOT).children.push(gi);
    st.touch_model_all();
    gi
}
fn real_fill_ranks(
    g: &mut Graph,
    st: &mut DotState,
    gi: GraphIx,
    ranks: &mut Vec<bool>,
    sg: &mut Option<GraphIx>,
    fill_seq: &mut u32,
) {
    let n_cluster = st.graph(gi).n_cluster;
    for c in 1..=n_cluster {
        let clust = st.graph(gi).clusters[c - 1];
        real_fill_ranks(g, st, clust, ranks, sg, fill_seq);
    }
    if gi == DOT_ROOT {
        return;
    }
    for b in ranks.iter_mut() {
        *b = false;
    }
    for n in members_of(st, g, gi) {
        let rank = st.node[n].rank.max(0) as usize;
        if rank < ranks.len() {
            ranks[rank] = true;
        }
        for e in graph_out_edges(st, g, gi, n) {
            let head_rank = st.node[st.edge[e].head].rank;
            let mut i = st.node[n].rank + 1;
            while i <= head_rank {
                if (i as usize) < ranks.len() {
                    ranks[i as usize] = true;
                }
                i += 1;
            }
        }
    }
    let mut name = String::new();
    for i in st.graph(gi).minrank..=st.graph(gi).maxrank {
        if !ranks[i as usize] {
            let sgi = *sg.get_or_insert_with(|| new_rank_subgraph(g, st));
            let sg_path = st.graph(sgi).path.clone();
            name.clear();
            let _ = std::fmt::Write::write_fmt(
                &mut name,
                format_args!("{FILLER_NAME_PREFIX}{fill_seq}"),
            );
            *fill_seq += 1;
            let id = g.add_node(&sg_path, &name);
            debug_assert_eq!(id, st.node.len(), "arena index == NodeId");
            let cluster_path = st.graph(gi).path.clone();
            g.add_node(&cluster_path, &name);
            st.node.push(state::NodeInfo {
                rank: i,
                lw: 0.5,
                rw: 0.5,
                ht: 1.0,
                uf_size: 1,
                ..state::NodeInfo::default()
            });
            st.touch_model_all();
        }
    }
}
fn fill_ranks(g: &mut Graph, st: &mut DotState, gi: GraphIx) {
    let rnks_sz = (st.graph(gi).maxrank + 2).max(0) as usize;
    let mut rnks = vec![false; rnks_sz];
    let mut sg: Option<GraphIx> = None;
    let mut fill_seq = 0u32;
    real_fill_ranks(g, st, gi, &mut rnks, &mut sg, &mut fill_seq);
}
fn init_mincross(
    mcc: &mut Mcc,
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    gi: GraphIx,
) -> Result<(), LayoutFailure> {
    mcc.re_mincross = false;
    mcc.root = gi;
    let size = g.edges.len() + 1;
    mcc.te_list = vec![NULLV; size];
    mcc.ti_list = vec![0; size];
    mincross_options(mcc, g);
    if st.graph(gi).flags & NEW_RANK != 0 {
        fill_ranks(g, st, gi);
    }
    class2::class2(ctx, g, st, gi)?;
    decomp::decompose(ctx, g, st, gi, 1);
    allocate_ranks(mcc, g, st, gi);
    ordered_edges(ctx, mcc, g, st, gi);
    mcc.global_min_rank = st.graph(gi).minrank;
    mcc.global_max_rank = st.graph(gi).maxrank;
    Ok(())
}
fn flat_rev(
    _mcc: &mut Mcc,
    ctx: &mut LayoutCtx,
    _g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    e: EdgeIx,
) {
    let head = st.edge[e].head;
    let tail = st.edge[e].tail;
    let mut rev: Option<EdgeIx> = None;
    for j in 0..st.node[head].flat_out.len() {
        let cand = st.node[head].flat_out[j];
        if st.edge[cand].head == tail {
            rev = Some(cand);
            break;
        }
    }
    match rev {
        Some(rev) => {
            merge_oneway(ctx, st, e, rev);
            if st.edge[rev].edge_type == FLATORDER && st.edge[rev].to_orig.is_none() {
                st.edge[rev].to_orig = Some(e);
            }
            st.node[tail].other_list = true;
            st.node[tail].other.push(e);
        }
        None => {
            let rev = new_virtual_edge(st, head, tail, Some(e));
            if st.edge[e].edge_type == FLATORDER {
                st.edge[rev].edge_type = FLATORDER;
            } else {
                st.edge[rev].edge_type = REVERSED;
            }
            st.edge[rev].label = st.edge[e].label.clone();
            st.edge[rev].label_alias = Some(st.label_owner(e));
            flat_edge(st, gi, rev);
        }
    }
}
fn flat_search(
    mcc: &mut Mcc,
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    m: &mut AdjMatrix,
    v: VNodeId,
) {
    st.node[v].mark = 1;
    st.node[v].onstack = true;
    let hascl = st.graph(DOT_ROOT).n_cluster > 0;
    let mut i = 0usize;
    while i < st.node[v].flat_out.len() {
        let e = st.node[v].flat_out[i];
        if hascl
            && !(agcontains_node(st, g, gi, st.edge[e].tail)
                && agcontains_node(st, g, gi, st.edge[e].head))
        {
            i += 1;
            continue;
        }
        if st.edge[e].weight == 0 {
            i += 1;
            continue;
        }
        let head = st.edge[e].head;
        let tail = st.edge[e].tail;
        if st.node[head].onstack {
            m.set(
                st.node[head].low.max(0) as usize,
                st.node[tail].low.max(0) as usize,
            );
            delete_flat_edge(st, e);
            if st.edge[e].edge_type == FLATORDER {
                continue;
            }
            flat_rev(mcc, ctx, g, st, gi, e);
        } else {
            m.set(
                st.node[tail].low.max(0) as usize,
                st.node[head].low.max(0) as usize,
            );
            if st.node[head].mark == 0 {
                flat_search(mcc, ctx, g, st, gi, m, head);
            }
            i += 1;
        }
    }
    st.node[v].onstack = false;
}
fn flat_breakcycles(mcc: &mut Mcc, ctx: &mut LayoutCtx, g: &Graph, st: &mut DotState, gi: GraphIx) {
    for r in st.graph(gi).minrank..=st.graph(gi).maxrank {
        let ri = r;
        let n = st.graph(gi).rank[ri].n;
        let mut m: Option<AdjMatrix> = None;
        for i in 0..n {
            let v = mcc.v_get(st, gi, r, i);
            st.node[v].mark = 0;
            st.node[v].onstack = false;
            st.node[v].low = i;
            if !st.node[v].flat_out.is_empty() && m.is_none() {
                m = Some(new_matrix(n.max(0) as usize, n.max(0) as usize));
            }
        }
        if let Some(mut m) = m {
            for i in 0..n {
                let v = mcc.v_get(st, gi, r, i);
                if st.node[v].mark == 0 {
                    flat_search(mcc, ctx, g, st, gi, &mut m, v);
                }
            }
            st.graph_mut(gi).rank[ri].flat = Some(m);
            st.graph_mut(gi).rank[ri].flat_allocated = true;
        }
    }
}
fn constraining_flat_edge(g: &Graph, st: &DotState, gi: GraphIx, e: EdgeIx) -> bool {
    if st.edge[e].weight == 0 {
        return false;
    }
    if !inside_cluster(g, st, gi, st.edge[e].tail) {
        return false;
    }
    if !inside_cluster(g, st, gi, st.edge[e].head) {
        return false;
    }
    true
}
fn postorder(
    mcc: &mut Mcc,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    v: VNodeId,
    list: &mut Vec<VNodeId>,
    r: i32,
) {
    st.node[v].mark = 1;
    for &e in st.node[v].flat_out.clone().iter() {
        if !constraining_flat_edge(g, st, gi, e) {
            continue;
        }
        let head = st.edge[e].head;
        if st.node[head].mark == 0 {
            postorder(mcc, g, st, gi, head, list, r);
        }
    }
    debug_assert!(
        st.node[v].rank == r,
        "mincross.c:1324 assert(ND_rank(v) == r)"
    );
    list.push(v);
}
fn flat_reorder(mcc: &mut Mcc, ctx: &mut LayoutCtx, g: &Graph, st: &mut DotState, gi: GraphIx) {
    if !st.graph(gi).has_flat_edges {
        return;
    }
    for r in st.graph(gi).minrank..=st.graph(gi).maxrank {
        let ri = r;
        if st.graph(gi).rank[ri].n == 0 {
            continue;
        }
        let base_order = {
            let v0 = mcc.v_get(st, gi, r, 0);
            st.node[v0].order
        };
        for i in 0..st.graph(gi).rank[ri].n {
            let v = mcc.v_get(st, gi, r, i);
            st.node[v].mark = 0;
        }
        let mut temprank: Vec<VNodeId> = Vec::new();
        let mut valid_rank = true;
        for i in 0..st.graph(gi).rank[ri].n {
            let v = if st.graph(gi).flip() {
                mcc.v_get(st, gi, r, i)
            } else {
                mcc.v_get(st, gi, r, st.graph(gi).rank[ri].n - i - 1)
            };
            let mut local_in_cnt = 0usize;
            let mut local_out_cnt = 0usize;
            for &flat_e in &st.node[v].flat_in {
                if constraining_flat_edge(g, st, gi, flat_e) {
                    local_in_cnt += 1;
                }
            }
            for &flat_e in &st.node[v].flat_out {
                if constraining_flat_edge(g, st, gi, flat_e) {
                    local_out_cnt += 1;
                }
            }
            if local_in_cnt == 0 && local_out_cnt == 0 {
                temprank.push(v);
            } else if st.node[v].mark == 0 && local_in_cnt == 0 {
                postorder(mcc, g, st, gi, v, &mut temprank, r);
            } else {
                valid_rank = false;
                break;
            }
        }
        if valid_rank && !temprank.is_empty() {
            if !st.graph(gi).flip() {
                temprank.reverse();
            }
            let n = st.graph(gi).rank[ri].n;
            for i in 0..n {
                let v = temprank[i as usize];
                mcc.v_set(st, gi, r, i, v);
                st.node[v].order = i + base_order;
            }
            for i in 0..n {
                let v = mcc.v_get(st, gi, r, i);
                let mut j = 0usize;
                while j < st.node[v].flat_out.len() {
                    let e = st.node[v].flat_out[j];
                    let head_order = st.node[st.edge[e].head].order;
                    let tail_order = st.node[st.edge[e].tail].order;
                    let wrong = if !st.graph(gi).flip() {
                        head_order < tail_order
                    } else {
                        head_order > tail_order
                    };
                    if wrong {
                        debug_assert!(
                            !constraining_flat_edge(g, st, gi, e),
                            "mincross.c:1387 assert(!constraining_flat_edge(g, e))"
                        );
                        delete_flat_edge(st, e);
                        flat_rev(mcc, ctx, g, st, gi, e);
                    } else {
                        j += 1;
                    }
                }
            }
        }
        st.graph_mut(mcc.root).rank[ri].valid = false;
    }
}
fn reorder(
    mcc: &mut Mcc,
    _g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    r: i32,
    reverse: bool,
    hasfixed: bool,
) {
    let mut changed = 0usize;
    let n = st.graph(gi).rank[r].n;
    let mut ep = n;
    let w = mcc.win(st, gi, r);
    let row_storage = w.storage;
    let row_base = w.base;
    mcc.row.clear();
    mcc.row.extend_from_slice(
        &st.graphs[row_storage].rank[r].v[row_base as usize..(row_base + n.max(0)) as usize],
    );
    let mut mvals = std::mem::take(&mut mcc.row_mvals);
    mvals.clear();
    mvals.extend(mcc.row.iter().map(|&v| st.node[v].mval));
    let mut meta = std::mem::take(&mut mcc.row_meta);
    meta.clear();
    meta.extend(mcc.row.iter().map(|&v| {
        let nd = &st.node[v];
        RowMeta {
            clust: nd.clust,
            low: nd.low,
            clvirt: nd.ranktype == CLUSTER && nd.node_type == VIRTUAL,
        }
    }));
    let re_mincross = mcc.re_mincross;
    let flip = st.graph(gi).flip();
    let flat = st.graph(gi).rank[r].flat.as_ref();
    let mut nelt = n - 1;
    while nelt >= 0 {
        let mut lp = 0i32;
        let mut pass_changed = false;
        while lp < ep {
            while lp < ep && mvals[lp as usize] < 0.0 {
                lp += 1;
            }
            if lp >= ep {
                break;
            }
            let mut sawclust = false;
            let mut muststay = false;
            let mut rp = lp + 1;
            while rp < ep {
                if sawclust && meta[rp as usize].clust.is_some() {
                    rp += 1;
                    continue;
                }
                if l2r_fast(
                    re_mincross,
                    meta[lp as usize],
                    meta[rp as usize],
                    flat,
                    flip,
                ) {
                    muststay = true;
                    break;
                }
                if mvals[rp as usize] >= 0.0 {
                    break;
                }
                if meta[rp as usize].clust.is_some() {
                    sawclust = true;
                }
                rp += 1;
            }
            if rp >= ep {
                break;
            }
            if !muststay {
                let p1 = mvals[lp as usize];
                let p2 = mvals[rp as usize];
                if p1 > p2 || (p1 >= p2 && reverse) {
                    mcc.row.swap(lp as usize, rp as usize);
                    mvals.swap(lp as usize, rp as usize);
                    meta.swap(lp as usize, rp as usize);
                    changed += 1;
                    pass_changed = true;
                }
            }
            lp = rp;
        }
        if !pass_changed {
            break;
        }
        if !hasfixed && !reverse {
            ep -= 1;
        }
        nelt -= 1;
    }
    mcc.row_mvals = mvals;
    mcc.row_meta = meta;
    if changed > 0 {
        for i in 0..n.max(0) as usize {
            let node = mcc.row[i];
            let ord = if row_storage == gi {
                i as i32
            } else {
                row_base + i as i32
            };
            st.node[node].order = ord;
            st.graphs[row_storage].rank[r].v[(row_base + i as i32) as usize] = node;
        }
        st.graph_mut(mcc.root).rank[r].valid = false;
        if r > 0 {
            st.graph_mut(mcc.root).rank[r - 1].valid = false;
        }
    }
}
fn mincross_step(mcc: &mut Mcc, g: &Graph, st: &mut DotState, gi: GraphIx, pass: i32) {
    let reverse = pass % 4 < 2;
    let (first, last, dir) = if pass % 2 == 0 {
        let mut first = st.graph(gi).minrank + 1;
        if st.graph(gi).minrank > st.graph(mcc.root).minrank {
            first -= 1;
        }
        (first, st.graph(gi).maxrank, 1)
    } else {
        let mut first = st.graph(gi).maxrank - 1;
        let last = st.graph(gi).minrank;
        if st.graph(gi).maxrank < st.graph(mcc.root).maxrank {
            first += 1;
        }
        (first, last, -1)
    };
    let mut r = first;
    while r != last + dir {
        let other = r - dir;
        let hasfixed = medians(mcc, st, gi, r, other);
        reorder(mcc, g, st, gi, r, reverse, hasfixed);
        r += dir;
    }
    transpose(mcc, g, st, gi, !reverse);
}
fn local_cross(st: &DotState, l: &[EdgeIx], dir: i32) -> i32 {
    let mut cross = 0;
    let is_out = dir > 0;
    for i in 0..l.len() {
        let e = l[i];
        if is_out {
            for &f in l.iter().take(l.len()).skip(i + 1) {
                if ((st.node[st.edge[f].head].order - st.node[st.edge[e].head].order) as f64)
                    * (st.edge[f].tail_port.p.0 - st.edge[e].tail_port.p.0)
                    < 0.0
                {
                    cross += st.edge[e].xpenalty * st.edge[f].xpenalty;
                }
            }
        } else {
            for &f in l.iter().take(l.len()).skip(i + 1) {
                if ((st.node[st.edge[f].tail].order - st.node[st.edge[e].tail].order) as f64)
                    * (st.edge[f].head_port.p.0 - st.edge[e].head_port.p.0)
                    < 0.0
                {
                    cross += st.edge[e].xpenalty * st.edge[f].xpenalty;
                }
            }
        }
    }
    cross
}
fn rcross_slow(mcc: &mut Mcc, st: &DotState, r: i32) -> i64 {
    let mut cross: i64 = 0;
    let mut max: i32 = 0;
    let root = mcc.root;
    let n = st.graph(root).rank[r].n;
    let m = st.graph(root).rank[r + 1].n;
    let w = mcc.win(st, root, r);
    let w1 = mcc.win(st, root, r + 1);
    let count = &mut mcc.count;
    count.clear();
    count.resize(m as usize + 1, 0);
    let row: &[VNodeId] =
        &st.graphs[w.storage].rank[r].v[w.base as usize..(w.base + n.max(0)) as usize];
    let row1: &[VNodeId] =
        &st.graphs[w1.storage].rank[r + 1].v[w1.base as usize..(w1.base + m.max(0)) as usize];
    for top in 0..n as usize {
        let v = row[top];
        if max > 0 {
            for &e in &st.node[v].out {
                let head_order = st.node[st.edge[e].head].order;
                let mut k = head_order + 1;
                while k <= max {
                    cross += (count[k as usize] * st.edge[e].xpenalty) as i64;
                    k += 1;
                }
            }
        }
        for &e in &st.node[v].out {
            let inv = st.node[st.edge[e].head].order;
            if inv > max {
                max = inv;
            }
            count[inv as usize] += st.edge[e].xpenalty;
        }
    }
    for top in 0..n as usize {
        let v = row[top];
        if st.node[v].has_port {
            cross += local_cross(st, &st.node[v].out, 1) as i64;
        }
    }
    for bot in 0..m as usize {
        let v = row1[bot];
        if st.node[v].has_port {
            cross += local_cross(st, &st.node[v].inn, -1) as i64;
        }
    }
    cross
}
fn rcross(mcc: &mut Mcc, st: &DotState, r: i32) -> i64 {
    let root = mcc.root;
    let n = st.graph(root).rank[r].n;
    let m = st.graph(root).rank[r + 1].n;
    let w = mcc.win(st, root, r);
    let w1 = mcc.win(st, root, r + 1);
    let row: &[VNodeId] =
        &st.graphs[w.storage].rank[r].v[w.base as usize..(w.base + n.max(0)) as usize];
    let row1: &[VNodeId] =
        &st.graphs[w1.storage].rank[r + 1].v[w1.base as usize..(w1.base + m.max(0)) as usize];
    let mut sum_abs: i64 = 0;
    for &v in row {
        for &e in &st.node[v].out {
            let a = st.edge[e].xpenalty.unsigned_abs();
            sum_abs += a as i64;
            if a > 46340 || sum_abs > 46340 {
                return rcross_slow(mcc, st, r);
            }
        }
    }
    let mut bit = std::mem::take(&mut mcc.bit);
    let m_usize = m.max(0) as usize;
    bit.clear();
    bit.resize(m_usize + 2, 0);
    let mut cross: i64 = 0;
    let mut total: i64 = 0;
    for top in 0..n as usize {
        let v = row[top];
        for &e in &st.node[v].out {
            let inv = st.node[st.edge[e].head].order;
            let xp = st.edge[e].xpenalty as i64;
            let mut s: i64 = 0;
            let mut idx = inv as usize + 1;
            while idx > 0 {
                s += bit[idx];
                idx &= idx - 1;
            }
            cross += (total - s) * xp;
        }
        for &e in &st.node[v].out {
            let inv = st.node[st.edge[e].head].order;
            let xp = st.edge[e].xpenalty as i64;
            total += xp;
            let mut idx = inv as usize + 1;
            while idx < bit.len() {
                bit[idx] += xp;
                idx += idx.isolate_lowest_one();
            }
        }
    }
    mcc.bit = bit;
    for top in 0..n as usize {
        let v = row[top];
        if st.node[v].has_port {
            cross += local_cross(st, &st.node[v].out, 1) as i64;
        }
    }
    for bot in 0..m as usize {
        let v = row1[bot];
        if st.node[v].has_port {
            cross += local_cross(st, &st.node[v].inn, -1) as i64;
        }
    }
    cross
}
fn ncross(mcc: &mut Mcc, st: &mut DotState) -> i64 {
    let g = mcc.root;
    let mut count: i64 = 0;
    let minrank = st.graph(g).minrank;
    let maxrank = st.graph(g).maxrank;
    for r in minrank..maxrank {
        if st.graph(g).rank[r].valid {
            count += st.graph(g).rank[r].cache_nc;
        } else {
            let nc = rcross(mcc, st, r);
            st.graph_mut(g).rank[r].cache_nc = nc;
            count += nc;
            st.graph_mut(g).rank[r].valid = true;
        }
    }
    count
}
fn ordercmpf(i0: i32, i1: i32) -> std::cmp::Ordering {
    i0.cmp(&i1)
}
fn edgeidcmpf(st: &DotState, e0: EdgeIx, e1: EdgeIx) -> std::cmp::Ordering {
    seq_of(st, e0).cmp(&seq_of(st, e1))
}
fn flat_mval(st: &mut DotState, n: VNodeId) -> bool {
    if !st.node[n].flat_in.is_empty() {
        let first = st.node[n].flat_in[0];
        let mut nn = st.edge[first].tail;
        for &e in st.node[n].flat_in.iter().skip(1) {
            if st.node[st.edge[e].tail].order > st.node[nn].order {
                nn = st.edge[e].tail;
            }
        }
        if *Mcc::mval(st, nn) >= 0.0 {
            let mnn = *Mcc::mval(st, nn);
            *Mcc::mval(st, n) = mnn + 1.0;
            return false;
        }
    } else if !st.node[n].flat_out.is_empty() {
        let first = st.node[n].flat_out[0];
        let mut nn = st.edge[first].head;
        for &e in st.node[n].flat_out.iter().skip(1) {
            if st.node[st.edge[e].head].order < st.node[nn].order {
                nn = st.edge[e].head;
            }
        }
        if *Mcc::mval(st, nn) > 0.0 {
            let mnn = *Mcc::mval(st, nn);
            *Mcc::mval(st, n) = mnn - 1.0;
            return false;
        }
    }
    true
}
fn val(st: &DotState, e: EdgeIx, head: bool) -> i32 {
    let node = if head {
        st.edge[e].head
    } else {
        st.edge[e].tail
    };
    MC_SCALE * st.node[node].order + port_order(st, e, head)
}
fn medians(mcc: &mut Mcc, st: &mut DotState, gi: GraphIx, r0: i32, r1: i32) -> bool {
    let mut hasfixed = false;
    let n = st.graph(gi).rank[r0].n;
    let w = mcc.win(st, gi, r0);
    mcc.row.clear();
    mcc.row.extend_from_slice(
        &st.graphs[w.storage].rank[r0].v[w.base as usize..(w.base + n.max(0)) as usize],
    );
    for i in 0..n {
        let n0 = mcc.row[i as usize];
        let mut j = 0usize;
        if r1 > r0 {
            for &e in &st.node[n0].out {
                if st.edge[e].xpenalty > 0 {
                    let v = val(st, e, true);
                    mcc.ti_list[j] = v;
                    j += 1;
                }
            }
        } else {
            for &e in &st.node[n0].inn {
                if st.edge[e].xpenalty > 0 {
                    let v = val(st, e, false);
                    mcc.ti_list[j] = v;
                    j += 1;
                }
            }
        }
        match j {
            0 => *Mcc::mval(st, n0) = -1.0,
            1 => *Mcc::mval(st, n0) = mcc.ti_list[0] as f64,
            2 => *Mcc::mval(st, n0) = ((mcc.ti_list[0] + mcc.ti_list[1]) / 2) as f64,
            _ => {
                crate::common::sort::sort_by(&mut mcc.ti_list[..j], &mut |&a, &b| ordercmpf(a, b));
                if j % 2 == 1 {
                    *Mcc::mval(st, n0) = mcc.ti_list[j / 2] as f64;
                } else {
                    let rm = j / 2;
                    let lm = rm - 1;
                    let rspan = mcc.ti_list[j - 1] - mcc.ti_list[rm];
                    let lspan = mcc.ti_list[lm] - mcc.ti_list[0];
                    if lspan == rspan {
                        *Mcc::mval(st, n0) = ((mcc.ti_list[lm] + mcc.ti_list[rm]) / 2) as f64;
                    } else {
                        let w = mcc.ti_list[lm] as f64 * rspan as f64
                            + mcc.ti_list[rm] as f64 * lspan as f64;
                        *Mcc::mval(st, n0) = w / (lspan + rspan) as f64;
                    }
                }
            }
        }
    }
    for i in 0..st.graph(gi).rank[r0].n {
        let n0 = mcc.row[i as usize];
        if st.node[n0].out.is_empty() && st.node[n0].inn.is_empty() {
            hasfixed |= flat_mval(st, n0);
        }
    }
    hasfixed
}
fn mincross_options(mcc: &mut Mcc, g: &Graph) {
    mcc.min_quit = 8;
    mcc.max_iter = 24;
    let p = g.attr(&[], AttrCat::Graph, "mclimit");
    if let Some(p) = p {
        if let Some(f) = crate::common::shape::text::c_atof(p) {
            if f > 0.0 {
                mcc.min_quit = 1.max(scale_clamp(mcc.min_quit, f));
                mcc.max_iter = 1.max(scale_clamp(mcc.max_iter, f));
            }
        }
    }
}
pub fn allocate_ranks(mcc: &mut Mcc, g: &Graph, st: &mut DotState, gi: GraphIx) {
    let maxrank = st.graph(gi).maxrank;
    let mut cn = vec![0i32; (maxrank + 2).max(0) as usize];
    for n in members_of(st, g, gi) {
        let rank = st.node[n].rank.max(0) as usize;
        cn[rank] += 1;
        for e in graph_out_edges(st, g, gi, n) {
            let mut low = st.node[st.edge[e].tail].rank;
            let mut high = st.node[st.edge[e].head].rank;
            if low > high {
                std::mem::swap(&mut low, &mut high);
            }
            let mut r = low + 1;
            while r < high {
                cn[r as usize] += 1;
                r += 1;
            }
        }
    }
    st.graph_mut(gi).rank = state::RankVec::from_rows(vec![
        state::RankInfo::default();
        (maxrank + 2).max(0) as usize
    ]);
    if mcc.vwin.len() <= gi {
        mcc.vwin.resize(gi + 1, Vec::new());
    }
    mcc.vwin[gi] = vec![
        Win {
            storage: gi,
            base: 0
        };
        (maxrank + 2).max(0) as usize
    ];
    for r in st.graph(gi).minrank..=st.graph(gi).maxrank {
        let ri = r;
        let an = cn[ri as usize] + 1;
        st.graph_mut(gi).rank[ri].an = an;
        st.graph_mut(gi).rank[ri].n = an;
        st.graph_mut(gi).rank[ri].v = vec![NULLV; cn[ri as usize] as usize + 1];
    }
}
fn agnameof_graph<'a>(g: &'a Graph, st: &DotState, gi: GraphIx) -> &'a str {
    g.subgraph(&st.graph(gi).path).name.as_str()
}
fn agnameof_node(g: &Graph, n: VNodeId) -> String {
    if n < g.n_nodes() {
        g.node_name(n).to_string()
    } else {
        format!("%{n}")
    }
}
pub fn install_in_rank(
    mcc: &mut Mcc,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    n: VNodeId,
) -> Result<(), LayoutFailure> {
    let r = st.node[n].rank;
    let ri = r;
    let i = st.graph(gi).rank[ri].n;
    if st.graph(gi).rank[ri].an <= 0 {
        let gname = agnameof_graph(g, st, gi);
        let nname = agnameof_node(g, n);
        return Err(LayoutFailure::Aborted {
            message: Cow::Owned(format!(
                "install_in_rank, line 1157: {gname} {nname} rank {r} i = {i} an = 0\n"
            )),
            anchor: "mincross.c:1157",
        });
    }
    mcc.v_set(st, gi, r, i, n);
    st.node[n].order = i;
    st.graph_mut(gi).rank[ri].n += 1;
    debug_assert!(
        st.graph(gi).rank[ri].n <= st.graph(gi).rank[ri].an,
        "mincross.c:1165 assert(GD_rank(g)[r].n <= GD_rank(g)[r].an)"
    );
    if st.node[n].order > st.graph(mcc.root).rank[ri].an {
        let nname = agnameof_node(g, n);
        let root_an = st.graph(mcc.root).rank[ri].an;
        return Err(LayoutFailure::Aborted {
            message: Cow::Owned(format!(
                "install_in_rank, line 1177: ND_order({nname}) [{}] > GD_rank(Root)[{r}].an [{root_an}]\n",
                st.node[n].order
            )),
            anchor: "mincross.c:1177",
        });
    }
    if r < st.graph(gi).minrank || r > st.graph(gi).maxrank {
        let minrank = st.graph(gi).minrank;
        let maxrank = st.graph(gi).maxrank;
        return Err(LayoutFailure::Aborted {
            message: Cow::Owned(format!(
                "install_in_rank, line 1183: rank {r} not in rank range [{minrank},{maxrank}]\n"
            )),
            anchor: "mincross.c:1183",
        });
    }
    if mcc.win(st, gi, r).base + st.node[n].order > st.graph(mcc.root).rank[ri].an {
        let nname = agnameof_node(g, n);
        let order = st.node[n].order;
        let root_an = st.graph(mcc.root).rank[ri].an;
        return Err(LayoutFailure::Aborted {
            message: Cow::Owned(format!(
                "install_in_rank, line 1188: GD_rank(g)[{r}].v + ND_order({nname}) [{order}] > GD_rank(g)[{r}].av + GD_rank(Root)[{r}].an [{root_an}]\n"
            )),
            anchor: "mincross.c:1188",
        });
    }
    Ok(())
}
pub fn build_ranks(
    mcc: &mut Mcc,
    g: &mut Graph,
    st: &mut DotState,
    gi: GraphIx,
    pass: i32,
) -> Result<(), LayoutFailure> {
    let mut cur = st.graph(gi).nlist;
    while let Some(n) = cur {
        st.node[n].mark = 0;
        cur = st.node[n].next;
    }
    for i in st.graph(gi).minrank..=st.graph(gi).maxrank {
        st.graph_mut(gi).rank[i].n = 0;
    }
    let walkbackwards = !st.is_main_root(gi);
    let mut nlist: Vec<VNodeId> = Vec::new();
    let mut cur = st.graph(gi).nlist;
    while let Some(n) = cur {
        nlist.push(n);
        cur = st.node[n].next;
    }
    let mut q: Vec<VNodeId> = Vec::new();
    if walkbackwards {
        for &n in nlist.iter().rev() {
            build_ranks_bfs(mcc, g, st, gi, pass, n, &mut q)?;
        }
    } else {
        for &n in nlist.iter() {
            build_ranks_bfs(mcc, g, st, gi, pass, n, &mut q)?;
        }
    }
    debug_assert!(q.is_empty(), "mincross.c:1258 assert(LIST_IS_EMPTY(&q))");
    mcc.xt_refresh(st, gi);
    for i in st.graph(gi).minrank..=st.graph(gi).maxrank {
        st.graph_mut(mcc.root).rank[i].valid = false;
        if st.graph(gi).flip() && st.graph(gi).rank[i].n > 0 {
            let num_nodes_1 = st.graph(gi).rank[i].n - 1;
            let half_num_nodes_1 = num_nodes_1 / 2;
            for j in 0..=half_num_nodes_1 {
                let vj = mcc.v_get(st, gi, i, j);
                let vnum1 = mcc.v_get(st, gi, i, num_nodes_1 - j);
                exchange(mcc, st, vj, vnum1);
            }
        }
    }
    if gi == DOT_ROOT && ncross(mcc, st) > 0 {
        transpose(mcc, g, st, gi, false);
    }
    Ok(())
}
fn build_ranks_bfs(
    mcc: &mut Mcc,
    g: &mut Graph,
    st: &mut DotState,
    gi: GraphIx,
    pass: i32,
    n: VNodeId,
    q: &mut Vec<VNodeId>,
) -> Result<(), LayoutFailure> {
    let otheredges_nonempty = if pass == 0 {
        !st.node[n].inn.is_empty()
    } else {
        !st.node[n].out.is_empty()
    };
    if otheredges_nonempty {
        return Ok(());
    }
    if st.node[n].mark == 0 {
        st.node[n].mark = 1;
        q.push(n);
        let mut head = 0usize;
        while head < q.len() {
            let n0 = q[head];
            head += 1;
            if st.node[n0].ranktype != CLUSTER {
                install_in_rank(mcc, g, st, gi, n0)?;
                enqueue_neighbors(st, q, n0, pass);
            } else {
                cluster::install_cluster(mcc, g, st, gi, n0, pass, q)?;
            }
        }
        q.clear();
    }
    Ok(())
}
pub fn enqueue_neighbors(st: &mut DotState, q: &mut Vec<VNodeId>, n0: VNodeId, pass: i32) {
    if pass == 0 {
        let out = st.node[n0].out.clone();
        for &e in &out {
            let head = st.edge[e].head;
            if st.node[head].mark == 0 {
                st.node[head].mark = 1;
                q.push(head);
            }
        }
    } else {
        let inn = st.node[n0].inn.clone();
        for &e in &inn {
            let tail = st.edge[e].tail;
            if st.node[tail].mark == 0 {
                st.node[tail].mark = 1;
                q.push(tail);
            }
        }
    }
}
#[cfg(test)]
mod gate_tests {
    use super::ordercmpf;
    use std::cmp::Ordering;
    #[test]
    fn ordercmpf_sorts_ascending() {
        assert_eq!(ordercmpf(1, 2), Ordering::Less);
        assert_eq!(ordercmpf(2, 1), Ordering::Greater);
        assert_eq!(ordercmpf(2, 2), Ordering::Equal);
    }
}
