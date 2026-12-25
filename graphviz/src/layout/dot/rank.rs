//! `lib/dotgen/rank.c` (1113 lines) — the rank phase, wholly: the dot1
use crate::cgraph::model::{AttrCat, EdgeSlot, Graph, GraphKind};
use crate::layout::dot::acyclic;
use crate::layout::dot::class1;
use crate::layout::dot::decomp;
use crate::layout::dot::dotinit::{mapbool, nonconstraint_edge};
use crate::layout::dot::ns;
use crate::layout::dot::state::{
    self, CLUSTER, DOT_ROOT, DotState, EdgeInfo, EdgeIx, GraphIx, LEAFSET, LOCAL, MAXRANK, MINRANK,
    NEW_RANK, NORMAL, NodeInfo, SAMERANK, SINKRANK, SLACKNODE, SOURCERANK, VNodeId,
    graph_out_edges, members_of, root_out_edges, uf_find, uf_singleton, uf_union, virtual_edge,
};
use crate::layout::{DiagLevel, LayoutCtx, LayoutFailure};
const BACKWARD_PENALTY: i32 = 1000;
const STRONG_CLUSTER_WEIGHT: i32 = 1000;
const NORANK: u8 = 6;
const ROOT: &str = "\u{7f}root";
const TOPNODE: &str = "\u{7f}top";
const BOTNODE: &str = "\u{7f}bot";
pub fn dot_rank(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
) -> Result<(), LayoutFailure> {
    if mapbool(g.attr(&[], AttrCat::Graph, "newrank").unwrap_or("")) {
        st.graph_mut(DOT_ROOT).flags |= NEW_RANK;
        dot2_rank(ctx, g, st)?;
    } else {
        dot1_rank(ctx, g, st, DOT_ROOT)?;
    }
    Ok(())
}
fn dot1_rank(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    gi: GraphIx,
) -> Result<(), LayoutFailure> {
    edgelabel_ranks(g, st, gi);
    collapse_sets(ctx, g, st, gi, gi)?;
    class1::class1(ctx, g, st, gi);
    let p = minmax_edges(ctx, g, st, gi);
    decomp::decompose(ctx, g, st, gi, 0);
    acyclic::acyclic(ctx, st, gi);
    if minmax_edges2(g, st, gi, p) {
        decomp::decompose(ctx, g, st, gi, 0);
    }
    rank1(ctx, g, st, gi)?;
    expand_ranksets(ctx, g, st, gi)?;
    cleanup1(g, st, gi);
    Ok(())
}
fn rank1(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
) -> Result<(), LayoutFailure> {
    let maxiter = match g.attr(&st.graph(gi).path, AttrCat::Graph, "nslimit1") {
        Some(s) => {
            let v = crate::common::strconv::c_strtod(s).map_or(0.0, |(v, _)| v);
            scale_clamp(members_of(st, g, gi).len() as i32, v)
        }
        None => i32::MAX,
    };
    let balance = if st.graph(gi).n_cluster == 0 { 1 } else { 0 };
    for c in 0..st.graph(gi).comp.len() {
        let head = st.graph(gi).comp[c];
        st.graph_mut(gi).nlist = head;
        ns::rank(ctx, g, st, gi, balance, maxiter)?;
    }
    Ok(())
}
pub(crate) fn scale_clamp(original: i32, scale: f64) -> i32 {
    debug_assert!(original >= 0, "gv_math.h:80 assert(original >= 0)");
    if scale < 0.0 {
        return 0;
    }
    if scale > 1.0 && (original as f64) > i32::MAX as f64 / scale {
        return i32::MAX;
    }
    (original as f64 * scale) as i32
}
fn edgelabel_ranks(g: &Graph, st: &mut DotState, gi: GraphIx) {
    if (st.graph(gi).has_labels & crate::cgraph::model::has_labels::EDGE_LABEL) != 0 {
        for n in members_of(st, g, gi) {
            for e in graph_out_edges(st, g, gi, n) {
                st.edge[e].minlen *= 2;
            }
        }
        let rs = st.graph(gi).ranksep;
        st.graph_mut(gi).ranksep = (rs + 1) / 2;
    }
}
fn renewlist(st: &mut DotState, track: Option<&mut Vec<EdgeIx>>, n: VNodeId, inn: bool) {
    let list = if inn {
        &mut st.node[n].inn
    } else {
        &mut st.node[n].out
    };
    if let Some(track) = track {
        for &e in list.iter().rev() {
            track.push(e);
        }
    }
    list.clear();
}
fn cleanup1(g: &Graph, st: &mut DotState, gi: GraphIx) {
    let mut to_free: Vec<EdgeIx> = Vec::new();
    for c in 0..st.graph(gi).comp.len() {
        let head = st.graph(gi).comp[c];
        st.graph_mut(gi).nlist = head;
        let mut prev: Option<VNodeId> = None;
        let mut n = st.graph(gi).nlist;
        while let Some(v) = n {
            let next = st.node[v].next;
            renewlist(st, None, v, true);
            renewlist(st, Some(&mut to_free), v, false);
            st.node[v].mark = 0;
            if st.node[v].node_type == SLACKNODE {
                match prev {
                    None => {
                        st.graph_mut(gi).comp[c] = next;
                        st.graph_mut(gi).nlist = next;
                    }
                    Some(p) => st.node[p].next = next,
                }
                if let Some(nx) = next {
                    st.node[nx].prev = prev;
                }
            } else {
                prev = Some(v);
            }
            n = next;
        }
    }
    for pass in 0..2 {
        for n in members_of(st, g, gi) {
            for e in graph_out_edges(st, g, gi, n) {
                let owned = match st.edge[e].to_virt {
                    Some(f) => st.edge[f].to_orig == Some(e),
                    None => false,
                };
                if pass == 0 {
                    if st.edge[e].to_virt.is_some() && !owned {
                        st.edge[e].to_virt = None;
                    }
                } else if owned {
                    to_free.push(st.edge[e].to_virt.unwrap());
                    st.edge[e].to_virt = None;
                }
            }
        }
    }
    crate::common::sort::sort_by(&mut to_free, &mut |&a, &b| edge_ptr_cmp(a, b));
    let mut previous: Option<EdgeIx> = None;
    for &current in &to_free {
        if Some(current) != previous {
            previous = Some(current);
        }
    }
    st.graph_mut(gi).comp.clear();
}
fn edge_ptr_cmp(a: EdgeIx, b: EdgeIx) -> std::cmp::Ordering {
    a.cmp(&b)
}
fn expand_ranksets(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    gi: GraphIx,
) -> Result<(), LayoutFailure> {
    let members = members_of(st, g, gi);
    if !members.is_empty() {
        let mut minrank = i32::MAX;
        let mut maxrank = -1;
        for &n in &members {
            let leader = uf_find(st, n);
            if leader != n {
                let lr = st.node[leader].rank;
                st.node[n].rank += lr;
            }
            if maxrank < st.node[n].rank {
                maxrank = st.node[n].rank;
            }
            if minrank > st.node[n].rank {
                minrank = st.node[n].rank;
            }
            if st.node[n].ranktype != 0 && st.node[n].ranktype != LEAFSET {
                uf_singleton(st, n);
            }
        }
        st.graph_mut(gi).minrank = minrank;
        st.graph_mut(gi).maxrank = maxrank;
        if gi == DOT_ROOT {
            if st.graph(DOT_ROOT).cl_type == LOCAL {
                for c in st.graph(gi).clusters.clone() {
                    set_minmax(st, g, c);
                }
            } else {
                find_clusters(ctx, g, st, gi)?;
            }
        }
    } else {
        st.graph_mut(gi).minrank = 0;
        st.graph_mut(gi).maxrank = 0;
    }
    Ok(())
}
fn set_minmax(st: &mut DotState, g: &Graph, gi: GraphIx) {
    let leader = st.graph(gi).leader.expect("GD_leader(g) (rank.c:386)");
    let lr = st.node[leader].rank;
    st.graph_mut(gi).minrank += lr;
    st.graph_mut(gi).maxrank += lr;
    for c in st.graph(gi).clusters.clone() {
        set_minmax(st, g, c);
    }
}
fn find_clusters(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    gi: GraphIx,
) -> Result<(), LayoutFailure> {
    for i in 0..st.graph(DOT_ROOT).children.len() {
        let subg = st.graph(DOT_ROOT).children[i];
        if st.graph(subg).set_type == CLUSTER {
            collapse_cluster(ctx, g, st, gi, subg)?;
        }
    }
    Ok(())
}
fn minmax_edges(ctx: &mut LayoutCtx, _g: &Graph, st: &mut DotState, gi: GraphIx) -> (i32, i32) {
    let mut slen = (0i32, 0i32);
    if st.graph(gi).maxset.is_none() && st.graph(gi).minset.is_none() {
        return slen;
    }
    let minset = st.graph(gi).minset;
    let maxset = st.graph(gi).maxset;
    if let Some(ms) = minset {
        let r = uf_find(st, ms);
        st.graph_mut(gi).minset = Some(r);
    }
    if let Some(ms) = maxset {
        let r = uf_find(st, ms);
        st.graph_mut(gi).maxset = Some(r);
    }
    let maxset = st.graph(gi).maxset;
    if let Some(n) = maxset {
        slen.1 = i32::from(st.node[n].ranktype == SINKRANK);
        while let Some(e) = st.node[n].out.first().copied() {
            let h = st.edge[e].head;
            debug_assert_eq!(
                uf_find(st, h),
                h,
                "rank.c:413 assert(aghead(e) == UF_find(aghead(e)))"
            );
            acyclic::reverse_edge(ctx, st, e);
        }
    }
    let minset = st.graph(gi).minset;
    if let Some(n) = minset {
        slen.0 = i32::from(st.node[n].ranktype == SOURCERANK);
        while let Some(e) = st.node[n].inn.first().copied() {
            let t = st.edge[e].tail;
            debug_assert_eq!(
                uf_find(st, t),
                t,
                "rank.c:420 assert(agtail(e) == UF_find(agtail(e)))"
            );
            acyclic::reverse_edge(ctx, st, e);
        }
    }
    slen
}
fn minmax_edges2(g: &Graph, st: &mut DotState, gi: GraphIx, slen: (i32, i32)) -> bool {
    let mut e: Option<EdgeIx> = None;
    if st.graph(gi).maxset.is_some() || st.graph(gi).minset.is_some() {
        for n in members_of(st, g, gi) {
            if uf_find(st, n) != n {
                continue;
            }
            let maxset = st.graph(gi).maxset;
            if st.node[n].out.is_empty() && maxset.is_some() && Some(n) != maxset {
                let ve = virtual_edge(st, n, maxset.unwrap(), None);
                st.edge[ve].minlen = slen.1;
                st.edge[ve].weight = 0;
                e = Some(ve);
            }
            let minset = st.graph(gi).minset;
            if st.node[n].inn.is_empty() && minset.is_some() && Some(n) != minset {
                let ve = virtual_edge(st, minset.unwrap(), n, None);
                st.edge[ve].minlen = slen.0;
                st.edge[ve].weight = 0;
                e = Some(ve);
            }
        }
    }
    e.is_some()
}
fn collapse_sets(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    rg: GraphIx,
    gi: GraphIx,
) -> Result<(), LayoutFailure> {
    for i in 0..st.graph(gi).children.len() {
        let subg = st.graph(gi).children[i];
        let c = rank_set_class(g, st, subg);
        if c != 0 {
            if c == CLUSTER && st.graph(DOT_ROOT).cl_type == LOCAL {
                collapse_cluster(ctx, g, st, rg, subg)?;
            } else {
                collapse_rankset(g, st, rg, subg, c);
            }
        } else {
            collapse_sets(ctx, g, st, rg, subg)?;
        }
    }
    Ok(())
}
fn rank_set_class(g: &Graph, st: &mut DotState, gi: GraphIx) -> u8 {
    if is_a_cluster(st, g, gi) {
        return CLUSTER;
    }
    let val = match g.attr(&st.graph(gi).path, AttrCat::Graph, "rank") {
        Some("same") => SAMERANK,
        Some("min") => MINRANK,
        Some("source") => SOURCERANK,
        Some("max") => MAXRANK,
        Some("sink") => SINKRANK,
        _ => 0,
    };
    st.graph_mut(gi).set_type = val;
    val
}
fn is_a_cluster(st: &DotState, g: &Graph, gi: GraphIx) -> bool {
    if st.is_main_root(gi) {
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
fn collapse_rankset(g: &Graph, st: &mut DotState, rg: GraphIx, subg: GraphIx, kind: u8) {
    let members = members_of(st, g, subg);
    if let Some(&u) = members.first() {
        st.node[u].ranktype = kind;
        for &v in members.iter().skip(1) {
            uf_union(st, u, v);
            st.node[v].ranktype = st.node[u].ranktype;
        }
        match kind {
            MINRANK | SOURCERANK => {
                let cur = st.graph(rg).minset;
                match cur {
                    None => st.graph_mut(rg).minset = Some(u),
                    Some(ms) => {
                        let r = uf_union(st, ms, u);
                        st.graph_mut(rg).minset = Some(r);
                    }
                }
            }
            MAXRANK | SINKRANK => {
                let cur = st.graph(rg).maxset;
                match cur {
                    None => st.graph_mut(rg).maxset = Some(u),
                    Some(ms) => {
                        let r = uf_union(st, ms, u);
                        st.graph_mut(rg).maxset = Some(r);
                    }
                }
            }
            _ => {}
        }
        match kind {
            SOURCERANK => {
                let ms = st.graph(rg).minset.expect("GD_minset (rank.c:215)");
                st.node[ms].ranktype = kind;
            }
            SINKRANK => {
                let ms = st.graph(rg).maxset.expect("GD_maxset (rank.c:218)");
                st.node[ms].ranktype = kind;
            }
            _ => {}
        }
    }
}
fn make_new_cluster(
    g: &Graph,
    st: &mut DotState,
    rg: GraphIx,
    subg: GraphIx,
    diag: &mut crate::layout::Diagnostics,
) -> i32 {
    st.graph_mut(rg).clusters.push(subg);
    let cno = st.graph(rg).clusters.len() as i32;
    st.graph_mut(rg).n_cluster = cno as usize;
    state::do_graph_label(g, st, subg, diag);
    cno
}
fn node_induce(g: &mut Graph, st: &mut DotState, par: GraphIx, gi: GraphIx) {
    let members = members_of(st, g, gi);
    let mut to_delete: Vec<VNodeId> = Vec::new();
    for n in &members {
        if st.node[*n].ranktype != 0 {
            to_delete.push(*n);
            continue;
        }
        let n_cluster = st.graph(par).n_cluster;
        let mut i = 1;
        while i < n_cluster {
            if is_member(st, g, st.graph(par).clusters[i - 1], *n) {
                break;
            }
            i += 1;
        }
        if i < n_cluster {
            to_delete.push(*n);
        }
        st.node[*n].clust = None;
    }
    for id in to_delete {
        delete_node(g, st, gi, id);
    }
    let members = members_of(st, g, gi);
    for t in members {
        for e in root_out_edges(st, g, t) {
            let h = g.edges[e].head;
            if is_member(st, g, gi, h) {
                install_edge_up(g, st, gi, e);
            }
        }
    }
}
fn collapse_cluster(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    rg: GraphIx,
    subg: GraphIx,
) -> Result<(), LayoutFailure> {
    if st.graph(subg).dot_parent.is_some() {
        return Ok(());
    }
    st.graph_mut(subg).dot_parent = Some(rg);
    node_induce(g, st, rg, subg);
    if members_of(st, g, subg).is_empty() {
        return Ok(());
    }
    make_new_cluster(g, st, rg, subg, &mut ctx.diagnostics);
    if st.graph(DOT_ROOT).cl_type == LOCAL {
        dot1_rank(ctx, g, st, subg)?;
        cluster_leader(st, g, subg);
    } else {
        dot_scan_ranks(st, g, subg);
    }
    Ok(())
}
pub fn dot_scan_ranks(st: &mut DotState, g: &Graph, gi: GraphIx) {
    st.graph_mut(gi).minrank = i32::MAX;
    st.graph_mut(gi).maxrank = -1;
    let mut leader: Option<VNodeId> = None;
    for n in members_of(st, g, gi) {
        if st.graph(gi).maxrank < st.node[n].rank {
            let r = st.node[n].rank;
            st.graph_mut(gi).maxrank = r;
        }
        if st.graph(gi).minrank > st.node[n].rank {
            let r = st.node[n].rank;
            st.graph_mut(gi).minrank = r;
        }
        if leader.is_none() {
            leader = Some(n);
        } else if let Some(l) = leader {
            if st.node[n].rank < st.node[l].rank {
                leader = Some(n);
            }
        }
    }
    st.graph_mut(gi).leader = leader;
}
fn cluster_leader(st: &mut DotState, g: &Graph, clust: GraphIx) {
    let mut leader: Option<VNodeId> = None;
    let mut maxrank = 0;
    let mut n = st.graph(clust).nlist;
    while let Some(v) = n {
        if st.node[v].rank == 0 && st.node[v].node_type == NORMAL {
            leader = Some(v);
        }
        if maxrank < st.node[v].rank {
            maxrank = st.node[v].rank;
        }
        n = st.node[v].next;
    }
    debug_assert!(leader.is_some(), "rank.c:316 assert(leader != NULL)");
    st.graph_mut(clust).leader = leader;
    let leader = leader.expect("leader (rank.c:316)");
    for n in members_of(st, g, clust) {
        debug_assert!(
            st.node[n].uf_size <= 1 || n == leader,
            "rank.c:320 assert(ND_UF_size(n) <= 1 || n == leader)"
        );
        uf_union(st, n, leader);
        st.node[n].ranktype = CLUSTER;
    }
}
fn delete_node(g: &mut Graph, st: &mut DotState, gi: GraphIx, id: VNodeId) {
    let name = g.node_name(id).to_string();
    for (d, p) in subtree_paths(st, gi) {
        st.touch_model(d);
        let sub = g.subgraph_mut(&p);
        sub.nodes.remove(&name);
        sub.retain_edges(|e| e.tail != id && e.head != id);
    }
}
fn install_edge_up(g: &mut Graph, st: &mut DotState, gi: GraphIx, edge: EdgeIx) {
    let image = g.edges[edge].clone();
    let (tail, head, key) = (image.tail, image.head, image.key.clone());
    let mut cur = gi;
    loop {
        let path = st.graph(cur).path.clone();
        if holds_edge(g, &path, tail, head, &key) {
            return;
        }
        st.touch_model(cur);
        g.subgraph_mut(&path).push_edge(image.clone());
        match st.graph(cur).parent {
            Some(p) => cur = p,
            None => return,
        }
    }
}
fn holds_edge(g: &Graph, path: &[usize], tail: VNodeId, head: VNodeId, key: &str) -> bool {
    g.subgraph(path)
        .edges
        .iter()
        .any(|e| e.tail == tail && e.head == head && e.key == key)
}
fn is_member(st: &DotState, g: &Graph, gi: GraphIx, id: VNodeId) -> bool {
    let path = st.graph(gi).path.clone();
    g.subgraph(&path).nodes.contains_key(&g.node_key(id))
}
fn subtree_paths(st: &DotState, gi: GraphIx) -> Vec<(GraphIx, Vec<usize>)> {
    let prefix = st.graph(gi).path.clone();
    let mut out = Vec::new();
    for i in 0..st.graphs.len() {
        let p = &st.graphs[i].path;
        if p.starts_with(&prefix) {
            out.push((i, p.clone()));
        }
    }
    out
}
fn set_parent(ctx: &mut LayoutCtx, g: &mut Graph, st: &mut DotState, gsub: GraphIx, p: GraphIx) {
    st.graph_mut(gsub).dot_parent = Some(p);
    make_new_cluster(g, st, p, gsub, &mut ctx.diagnostics);
    node_induce(g, st, p, gsub);
}
fn is_empty(st: &DotState, g: &Graph, gi: GraphIx) -> bool {
    members_of(st, g, gi).is_empty()
}
fn is_a_strong_cluster(g: &Graph, st: &DotState, gi: GraphIx) -> bool {
    mapbool(
        g.attr(&st.graph(gi).path, AttrCat::Graph, "compact")
            .unwrap_or(""),
    )
}
fn rankset_kind(g: &Graph, st: &DotState, gi: GraphIx) -> u8 {
    if let Some(s) = g.attr(&st.graph(gi).path, AttrCat::Graph, "rank") {
        if !s.is_empty() {
            if s == "min" {
                return MINRANK;
            }
            if s == "source" {
                return SOURCERANK;
            }
            if s == "max" {
                return MAXRANK;
            }
            if s == "sink" {
                return SINKRANK;
            }
            if s == "same" {
                return SAMERANK;
            }
        }
    }
    NORANK
}
fn find(st: &mut DotState, n: VNodeId) -> VNodeId {
    let set = st.node[n].set;
    match set {
        Some(s) => {
            if s != n {
                let r = find(st, s);
                st.node[n].set = Some(r);
                r
            } else {
                n
            }
        }
        None => {
            st.node[n].set = Some(n);
            n
        }
    }
}
fn union_one(st: &mut DotState, leader: VNodeId, n: Option<VNodeId>) -> VNodeId {
    match n {
        Some(n) => {
            let f = find(st, n);
            let l = find(st, leader);
            st.node[f].set = Some(l);
            l
        }
        None => leader,
    }
}
fn union_all(st: &mut DotState, g: &Graph, gi: GraphIx) -> VNodeId {
    let members = members_of(st, g, gi);
    let leader = find(st, members[0]);
    for &n in members.iter().skip(1) {
        union_one(st, leader, Some(n));
    }
    leader
}
fn compile_samerank(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    ug: GraphIx,
    parent_clust: Option<GraphIx>,
) -> Result<(), LayoutFailure> {
    if is_empty(st, g, ug) {
        return Ok(());
    }
    let clust;
    if is_a_cluster(st, g, ug) {
        clust = Some(ug);
        match parent_clust {
            Some(pc) => {
                let lvl = st.graph(pc).level + 1;
                st.graph_mut(ug).level = lvl;
                set_parent(ctx, g, st, ug, pc);
            }
            None => {
                st.graph_mut(ug).level = 0;
            }
        }
    } else {
        clust = parent_clust;
    }
    for i in 0..st.graph(ug).children.len() {
        let s = st.graph(ug).children[i];
        compile_samerank(ctx, g, st, s, clust)?;
    }
    if is_a_cluster(st, g, ug) {
        for n in members_of(st, g, ug) {
            if st.node[n].clust.is_none() {
                st.node[n].clust = Some(ug);
            }
        }
    }
    match rankset_kind(g, st, ug) {
        SOURCERANK | MINRANK => {
            let leader = union_all(st, g, ug);
            if let Some(c) = clust {
                let mr = st.graph(c).minrep;
                let r = union_one(st, leader, mr);
                st.graph_mut(c).minrep = Some(r);
            }
        }
        SINKRANK | MAXRANK => {
            let leader = union_all(st, g, ug);
            if let Some(c) = clust {
                let mr = st.graph(c).maxrep;
                let r = union_one(st, leader, mr);
                st.graph_mut(c).maxrep = Some(r);
            }
        }
        SAMERANK => {
            let _leader = union_all(st, g, ug);
        }
        NORANK => {}
        _ => {
            let name = g.subgraph(&st.graph(ug).path).name.clone();
            let rank = g
                .attr(&st.graph(ug).path, AttrCat::Graph, "rank")
                .unwrap_or("");
            ctx.diagnostics.record(
                DiagLevel::Warn,
                format!("{name} has unrecognized rank={rank}"),
            );
        }
    }
    if is_a_cluster(st, g, ug) && st.graph(ug).minrep.is_some() {
        if st.graph(ug).minrep == st.graph(ug).maxrep {
            let up = union_all(st, g, ug);
            st.graph_mut(ug).minrep = Some(up);
            st.graph_mut(ug).maxrep = Some(up);
        }
    }
    Ok(())
}
fn dot_lca(st: &DotState, mut c0: GraphIx, mut c1: GraphIx) -> GraphIx {
    while c0 != c1 {
        if st.graph(c0).level >= st.graph(c1).level {
            c0 = st.graph(c0).dot_parent.expect("GD_parent(c0) (rank.c:712)");
        } else {
            c1 = st.graph(c1).dot_parent.expect("GD_parent(c1) (rank.c:714)");
        }
    }
    c0
}
fn is_internal_to_cluster(st: &DotState, t: VNodeId, h: VNodeId) -> bool {
    let ct = st.node[t].clust;
    let ch = st.node[h].clust;
    if ct == ch {
        return true;
    }
    let ctp = ct.expect("ND_clust(agtail(e)) (rank.c:726)");
    let chp = ch.expect("ND_clust(aghead(e)) (rank.c:726)");
    let par = dot_lca(st, ctp, chp);
    par == ctp || par == chp
}
fn make_xnode(g: &mut Graph, xst: &mut DotState, name: &str) -> VNodeId {
    let n = g.add_node(&[], name);
    if xst.node.len() <= n {
        debug_assert_eq!(xst.node.len(), n, "Xg arena mirrors Xg's node table");
        xst.node.push(NodeInfo::default());
    }
    match xst.last_node {
        Some(last) => {
            xst.node[n].prev = Some(last);
            xst.node[last].next = Some(n);
        }
        None => {
            xst.node[n].prev = None;
            xst.graph_mut(0).nlist = Some(n);
        }
    }
    xst.last_node = Some(n);
    xst.node[n].next = None;
    n
}
fn xfind(g: &Graph, t: VNodeId, h: VNodeId) -> Option<EdgeIx> {
    g.find_edge(&[], t, h, None)
}
fn xedge(g: &mut Graph, xst: &mut DotState, t: VNodeId, h: VNodeId) -> Option<EdgeIx> {
    match g.add_edge(&[], t, h, None) {
        EdgeSlot::Existing(i) => Some(i),
        EdgeSlot::New(i) => {
            debug_assert_eq!(i, xst.edge.len(), "Xg arena mirrors Xg's edge list");
            xst.edge.push(EdgeInfo {
                tail: t,
                head: h,
                ..EdgeInfo::default()
            });
            Some(i)
        }
        EdgeSlot::Refused => None,
    }
}
fn xdelete_edge(g: &mut Graph, xst: &mut DotState, e: EdgeIx) {
    let (t, h, key) = (g.edges[e].tail, g.edges[e].head, g.edges[e].key.clone());
    g.retain_edges(|x| !(x.tail == t && x.head == h && x.key == key));
    xst.edge.retain(|x| !(x.tail == t && x.head == h));
}
fn compile_nodes(g: &Graph, xg: &mut Graph, st: &mut DotState, xst: &mut DotState) {
    xst.last_node = None;
    let members = state::members_of(st, g, DOT_ROOT);
    for &id in &members {
        if find(st, id) == id {
            let name = g.node_name(id).to_string();
            let xn = make_xnode(xg, xst, &name);
            st.node[id].rep = Some(xn);
        }
    }
    for &id in &members {
        if st.node[id].rep.is_none() {
            let r = find(st, id);
            let rep = st.node[r].rep;
            st.node[id].rep = rep;
        }
    }
}
fn merge(xst: &mut DotState, e: EdgeIx, minlen: i32, weight: i32) {
    xst.edge[e].minlen = xst.edge[e].minlen.max(minlen);
    xst.edge[e].weight += weight;
}
fn strong(
    ctx: &mut LayoutCtx,
    xg: &mut Graph,
    xst: &mut DotState,
    st: &DotState,
    t: VNodeId,
    h: VNodeId,
    orig: EdgeIx,
) -> Result<(), LayoutFailure> {
    let e = match xfind(xg, t, h) {
        Some(e) => Some(e),
        None => match xfind(xg, h, t) {
            Some(e) => Some(e),
            None => xedge(xg, xst, t, h),
        },
    };
    match e {
        Some(e) => {
            let (minlen, weight) = (st.edge[orig].minlen, st.edge[orig].weight);
            merge(xst, e, minlen, weight);
        }
        None => {
            let tn = xg.node_name(t).to_string();
            let hn = xg.node_name(h).to_string();
            ctx.diagnostics.record(DiagLevel::Err, format!("ranking: failure to create strong constraint edge between nodes {tn} and {hn}\n"));
        }
    }
    Ok(())
}
fn weak(
    xg: &mut Graph,
    xst: &mut DotState,
    st: &DotState,
    t: VNodeId,
    h: VNodeId,
    orig: EdgeIx,
) -> Result<(), LayoutFailure> {
    let mut in_edges: Vec<(VNodeId, EdgeIx)> = (0..xg.edges.len())
        .filter(|&i| xg.edges[i].head == t)
        .map_collect(|i| (xg.edges[i].tail, i));
    crate::common::sort::sort_by_key(&mut in_edges, &mut |&(tail, i)| (tail, i));
    for (v, _) in in_edges {
        let f = xg_first_out(xg, v);
        if let Some(f) = f {
            if xg.edges[f].head == h {
                return Ok(());
            }
        }
    }
    let name = format!("_weak_{}", xst.weak_id);
    xst.weak_id += 1;
    let v = make_xnode(xg, xst, &name);
    let e = xedge(xg, xst, v, t).expect("agedge(v, t)");
    let f = xedge(xg, xst, v, h).expect("agedge(v, h)");
    xst.edge[e].minlen = xst.edge[e].minlen.max(0);
    xst.edge[e].weight += st.edge[orig].weight * BACKWARD_PENALTY;
    xst.edge[f].minlen = xst.edge[f].minlen.max(st.edge[orig].minlen);
    xst.edge[f].weight += st.edge[orig].weight;
    Ok(())
}
fn xg_first_out(g: &Graph, v: VNodeId) -> Option<EdgeIx> {
    let mut list: Vec<EdgeIx> = (0..g.edges.len()).filter_collect(|&i| g.edges[i].tail == v);
    crate::common::sort::sort_by_key(&mut list, &mut |&i| (g.edges[i].head, i));
    list.first().copied()
}
fn compile_edges(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    xg: &mut Graph,
    xst: &mut DotState,
) -> Result<(), LayoutFailure> {
    let members = state::members_of(st, g, DOT_ROOT);
    for &n in &members {
        let mut xt = st.node[n].rep.expect("ND_rep(n) (rank.c:819)");
        for e in root_out_edges(st, g, n) {
            if nonconstraint_edge(g, e) {
                continue;
            }
            let head = g.edges[e].head;
            let head_set = find(st, head);
            let mut xh = st.node[head_set].rep.expect("ND_rep(find(aghead(e)))");
            if xt == xh {
                continue;
            }
            let tc = st.node[g.edges[e].tail].clust;
            let hc = st.node[head].clust;
            if is_internal_to_cluster(st, g.edges[e].tail, head) {
                let clust_tail = st.node[g.edges[e].tail].clust;
                let clust_head = st.node[head].clust;
                let et = g.edges[e].tail;
                let tail_rep = find(st, et);
                let head_rep = find(st, head);
                let reversed = clust_tail.is_some_and(|c| Some(tail_rep) == st.graph(c).maxrep)
                    || clust_head.is_some_and(|c| Some(head_rep) == st.graph(c).minrep);
                if reversed {
                    std::mem::swap(&mut xt, &mut xh);
                }
                strong(ctx, xg, xst, st, xt, xh, e)?;
            } else {
                let strongish = tc.is_some_and(|c| is_a_strong_cluster(g, st, c))
                    || hc.is_some_and(|c| is_a_strong_cluster(g, st, c));
                if strongish {
                    weak(xg, xst, st, xt, xh, e)?;
                } else {
                    strong(ctx, xg, xst, st, xt, xh, e)?;
                }
            }
        }
    }
    Ok(())
}
fn compile_clusters(
    g: &Graph,
    xg: &mut Graph,
    xst: &mut DotState,
    st: &mut DotState,
    gi: GraphIx,
    mut top: Option<VNodeId>,
    mut bot: Option<VNodeId>,
) -> Result<(), LayoutFailure> {
    if is_a_cluster(st, g, gi) && is_a_strong_cluster(g, st, gi) {
        for n in members_of(st, g, gi) {
            let has_in = graph_in_edges(st, g, gi, n).is_empty();
            if !has_in {
                let nset = find(st, n);
                let rep = st.node[nset].rep.expect("ND_rep(find(n))");
                if top.is_none() {
                    top = Some(make_xnode(xg, xst, TOPNODE));
                }
                xedge(xg, xst, top.unwrap(), rep);
            }
            if graph_out_edges(st, g, gi, n).is_empty() {
                let nset = find(st, n);
                let rep = st.node[nset].rep.expect("ND_rep(find(n))");
                if bot.is_none() {
                    bot = Some(make_xnode(xg, xst, BOTNODE));
                }
                xedge(xg, xst, rep, bot.unwrap());
            }
        }
        if let (Some(t), Some(b)) = (top, bot) {
            let e = xedge(xg, xst, t, b).expect("agedge(top, bot)");
            merge(xst, e, 0, STRONG_CLUSTER_WEIGHT);
        }
    }
    for i in 0..st.graph(gi).children.len() {
        let sub = st.graph(gi).children[i];
        compile_clusters(g, xg, xst, st, sub, top, bot)?;
    }
    Ok(())
}
fn graph_in_edges(st: &DotState, g: &Graph, gi: GraphIx, n: VNodeId) -> Vec<EdgeIx> {
    state::graph_in_edges(st, g, gi, n)
}
fn reverse_edge2(xg: &mut Graph, xst: &mut DotState, e: EdgeIx) {
    let (h, t) = (xst.edge[e].head, xst.edge[e].tail);
    let rev = match xfind(xg, h, t) {
        Some(rev) => Some(rev),
        None => xedge(xg, xst, h, t),
    };
    if let Some(rev) = rev {
        let (minlen, weight) = (xst.edge[e].minlen, xst.edge[e].weight);
        merge(xst, rev, minlen, weight);
    }
    xdelete_edge(xg, xst, e);
}
fn dfs(xg: &mut Graph, xst: &mut DotState, v: VNodeId) {
    if xst.node[v].mark != 0 {
        return;
    }
    xst.node[v].mark = 1;
    xst.node[v].onstack = true;
    let mut out: Vec<(VNodeId, usize)> = xg
        .edges
        .iter()
        .enumerate()
        .filter(|(_, e)| e.tail == v)
        .map_collect(|(i, e)| (e.head, i));
    crate::common::sort::sort(&mut out);
    for (h, _) in out {
        let Some(e) = xfind(xg, v, h) else {
            continue;
        };
        let w = xst.edge[e].head;
        if xst.node[w].onstack {
            reverse_edge2(xg, xst, e);
        } else {
            if xst.node[w].mark == 0 {
                dfs(xg, xst, w);
            }
        }
    }
    xst.node[v].onstack = false;
}
fn break_cycles(xg: &mut Graph, xst: &mut DotState) {
    for i in 0..xst.node.len() {
        xst.node[i].mark = 0;
        xst.node[i].onstack = false;
    }
    for n in 0..xst.node.len() {
        dfs(xg, xst, n);
    }
}
fn dfscc(g: &Graph, xst: &mut DotState, n: VNodeId, cc: i32) {
    if xst.node[n].hops == 0 {
        xst.node[n].hops = cc;
        let mut out: Vec<VNodeId> = (0..g.edges.len())
            .filter(|&i| g.edges[i].tail == n)
            .map_collect(|i| g.edges[i].head);
        crate::common::sort::sort(&mut out);
        for w in out {
            dfscc(g, xst, w, cc);
        }
        let mut inn: Vec<VNodeId> = (0..g.edges.len())
            .filter(|&i| g.edges[i].head == n)
            .map_collect(|i| g.edges[i].tail);
        crate::common::sort::sort(&mut inn);
        for w in inn {
            dfscc(g, xst, w, cc);
        }
    }
}
fn connect_components(g: &mut Graph, xst: &mut DotState) -> i32 {
    let mut cc = 0;
    for n in 0..xst.node.len() {
        xst.node[n].hops = 0;
    }
    let mut n = 0usize;
    while n < xst.node.len() {
        if xst.node[n].hops == 0 {
            cc += 1;
            dfscc(g, xst, n, cc);
        }
        n += 1;
    }
    if cc > 1 {
        let root = make_xnode(g, xst, ROOT);
        let mut ncc = 1;
        let mut n = 0usize;
        while n < xst.node.len() {
            if xst.node[n].hops == ncc {
                xedge(g, xst, root, n);
                ncc += 1;
            }
            n += 1;
        }
    }
    cc
}
fn add_fast_edges(g: &Graph, xst: &mut DotState) {
    let mut order: Vec<EdgeIx> = (0..g.edges.len()).collect_vec();
    crate::common::sort::sort_by_key(&mut order, &mut |&i| (g.edges[i].tail, g.edges[i].head, i));
    let mut cursor = 0usize;
    for n in 0..xst.node.len() {
        while cursor < order.len() && g.edges[order[cursor]].tail == n {
            let i = order[cursor];
            let h = g.edges[i].head;
            xst.node[n].out.push(i);
            xst.node[h].inn.push(i);
            cursor += 1;
        }
    }
}
fn readout_levels(st: &mut DotState, g: &Graph, xst: &DotState, ncc: i32) {
    st.graph_mut(DOT_ROOT).minrank = i32::MAX;
    st.graph_mut(DOT_ROOT).maxrank = -1;
    let mut minrk: Option<Vec<i32>> = None;
    let mut do_root = 0;
    if ncc > 1 {
        let mut v = vec![0i32; ncc as usize + 1];
        for i in 1..=ncc as usize {
            v[i] = i32::MAX;
        }
        minrk = Some(v);
    }
    let members = state::members_of(st, g, DOT_ROOT);
    for &id in &members {
        let leader = find(st, id);
        let xn = st.node[leader].rep.expect("ND_rep(find(n)) (rank.c:976)");
        st.node[id].rank = xst.node[xn].rank;
        if st.graph(DOT_ROOT).maxrank < st.node[id].rank {
            let r = st.node[id].rank;
            st.graph_mut(DOT_ROOT).maxrank = r;
        }
        if st.graph(DOT_ROOT).minrank > st.node[id].rank {
            let r = st.node[id].rank;
            st.graph_mut(DOT_ROOT).minrank = r;
        }
        if let Some(mr) = &mut minrk {
            st.node[id].hops = xst.node[xn].hops;
            let c = st.node[id].hops as usize;
            let r = st.node[id].rank;
            mr[c] = mr[c].min(r);
        }
    }
    if let Some(mr) = &minrk {
        for &id in &members {
            st.node[id].rank -= mr[st.node[id].hops as usize];
        }
        do_root = 1;
    } else if st.graph(DOT_ROOT).minrank > 0 {
        let delta = st.graph(DOT_ROOT).minrank;
        for &id in &members {
            st.node[id].rank -= delta;
        }
        let (mut minr, mut maxr) = (st.graph(DOT_ROOT).minrank, st.graph(DOT_ROOT).maxrank);
        minr -= delta;
        maxr -= delta;
        st.graph_mut(DOT_ROOT).minrank = minr;
        st.graph_mut(DOT_ROOT).maxrank = maxr;
    }
    set_min_max(st, g, DOT_ROOT, do_root);
}
fn set_min_max(st: &mut DotState, g: &Graph, gi: GraphIx, do_root: i32) {
    for c in st.graph(gi).clusters.clone() {
        set_min_max(st, g, c, 0);
    }
    if st.graph(gi).dot_parent.is_none() && do_root == 0 {
        return;
    }
    st.graph_mut(gi).minrank = i32::MAX;
    st.graph_mut(gi).maxrank = -1;
    let mut leader: Option<VNodeId> = None;
    for n in members_of(st, g, gi) {
        let v = st.node[n].rank;
        if st.graph(gi).maxrank < v {
            st.graph_mut(gi).maxrank = v;
        }
        if st.graph(gi).minrank > v {
            let minr = v;
            st.graph_mut(gi).minrank = minr;
            leader = Some(n);
        }
    }
    st.graph_mut(gi).leader = leader;
}
fn dot2_rank(ctx: &mut LayoutCtx, g: &mut Graph, st: &mut DotState) -> Result<(), LayoutFailure> {
    let mut xg = Graph::new(GraphKind::Digraph, "level assignment constraints", true);
    let mut xst = DotState::new();
    xst.graphs.push(state::GraphInfo::default());
    xst.last_node = None;
    edgelabel_ranks(g, st, DOT_ROOT);
    let maxiter = match g.attr(&[], AttrCat::Graph, "nslimit1") {
        Some(s) => {
            let v = crate::common::strconv::c_strtod(s).map_or(0.0, |(v, _)| v);
            scale_clamp(members_of(st, g, DOT_ROOT).len() as i32, v)
        }
        None => i32::MAX,
    };
    compile_samerank(ctx, g, st, DOT_ROOT, None)?;
    compile_nodes(g, &mut xg, st, &mut xst);
    compile_edges(ctx, g, st, &mut xg, &mut xst)?;
    compile_clusters(g, &mut xg, &mut xst, st, DOT_ROOT, None, None)?;
    break_cycles(&mut xg, &mut xst);
    let ncc = connect_components(&mut xg, &mut xst);
    add_fast_edges(&xg, &mut xst);
    let ssize = match g.attr(&[], AttrCat::Graph, "searchsize") {
        Some(s) => crate::common::shape::text::c_atoi(s),
        None => -1,
    };
    ns::rank2(ctx, &xg, &mut xst, 0, 1, maxiter, ssize)?;
    readout_levels(st, g, &xst, ncc);
    Ok(())
}
use crate::common::iter::IteratorExt as _;

#[cfg(not(target_arch = "wasm32"))]
mod nano {
    use super::*;
    use drawing_ir::pass::{
        Anchor, AnchorKind, Entry, ExecutionScope, LayoutPass, Pass, PassContext, PassError,
        PassManager, Schedule,
    };

    // ---------------------------------------------------------------------------
    // T-060/T-065: rank nano-pass schedule
    // ---------------------------------------------------------------------------

    pub(crate) fn rank_nano_schedule() -> Schedule {
        Schedule {
            entries: vec![
                Entry::Pass(Pass::new("dot.rank.edgelabel")),
                Entry::Pass(Pass::new("dot.rank.collapse")),
                Entry::Pass(Pass::new("dot.rank.class1")),
                Entry::Pass(Pass::new("dot.rank.minmax")),
                Entry::Pass(Pass::new("dot.rank.decompose")),
                Entry::Pass(Pass::new("dot.rank.acyclic")),
                Entry::Pass(Pass::new("dot.rank.minmax2")),
                Entry::Pass(Pass::new("dot.rank.decompose2")),
                Entry::Pass(Pass::new("dot.rank.rank1")),
                Entry::Pass(Pass::new("dot.rank.expand")),
                Entry::Pass(Pass::new("dot.rank.cleanup")),
            ],
        }
    }

    struct RankNanoScope<'a> {
        ctx: &'a mut LayoutCtx,
        graph: &'a mut Graph,
        state: &'a mut DotState,
        gi: GraphIx,
        slen: (i32, i32),
        decompose_again: bool,
        failure: Option<LayoutFailure>,
    }

    impl ExecutionScope for RankNanoScope<'_> {
        fn content_hash(&self) -> u64 {
            crate::layout::dot::schedule::layout_state_hash(self.state)
        }

        fn anchor_children(&self, kind: AnchorKind) -> Vec<Anchor> {
            match kind {
                AnchorKind::Module => vec![Anchor::Module],
                _ => Vec::new(),
            }
        }

        fn with_anchor(
            &mut self,
            anchor: &Anchor,
            f: &mut dyn FnMut(&mut Self) -> Result<(), PassError>,
        ) -> Result<bool, PassError> {
            match anchor {
                Anchor::Module => {
                    f(self)?;
                    Ok(true)
                }
                _ => Ok(false),
            }
        }
    }

    fn rank_failure(
        scope: &mut RankNanoScope<'_>,
        pass: &str,
        failure: LayoutFailure,
    ) -> Result<(), PassError> {
        let message = format!("{failure:?}");
        scope.failure = Some(failure);
        Err(PassError::Failed {
            pass: pass.to_string(),
            message,
        })
    }

    macro_rules! rank_nano_pass {
        ($struct_name:ident, $pass_name:literal, $run:expr) => {
            struct $struct_name;
            impl LayoutPass<RankNanoScope<'_>> for $struct_name {
                fn name(&self) -> &str {
                    $pass_name
                }

                fn run(
                    &mut self,
                    scope: &mut RankNanoScope<'_>,
                    _ctx: &mut PassContext<'_>,
                ) -> Result<(), PassError> {
                    let f: fn(&mut RankNanoScope<'_>) -> Result<(), PassError> = $run;
                    f(scope)
                }
            }
        };
    }

    rank_nano_pass!(EdgeLabelNano, "dot.rank.edgelabel", |scope| {
        edgelabel_ranks(scope.graph, scope.state, scope.gi);
        Ok(())
    });
    rank_nano_pass!(CollapseNano, "dot.rank.collapse", |scope| {
        let gi = scope.gi;
        if let Err(failure) = collapse_sets(scope.ctx, scope.graph, scope.state, gi, gi) {
            return rank_failure(scope, "dot.rank.collapse", failure);
        }
        Ok(())
    });
    rank_nano_pass!(Class1Nano, "dot.rank.class1", |scope| {
        class1::class1(scope.ctx, scope.graph, scope.state, scope.gi);
        Ok(())
    });
    rank_nano_pass!(MinmaxNano, "dot.rank.minmax", |scope| {
        scope.slen = minmax_edges(scope.ctx, scope.graph, scope.state, scope.gi);
        Ok(())
    });
    rank_nano_pass!(DecomposeNano, "dot.rank.decompose", |scope| {
        decomp::decompose(scope.ctx, scope.graph, scope.state, scope.gi, 0);
        Ok(())
    });
    rank_nano_pass!(AcyclicNano, "dot.rank.acyclic", |scope| {
        let options = drawing_ir::pass::PassOptions::new();
        let mut problem = crate::layout::dot::phase::DotPhaseProblem {
            graph: scope.graph,
            ctx: scope.ctx,
        };
        let opts = crate::layout::dot::phase::DotPhaseOptions {
            maxphase: -1,
            path: &[],
            options: &options,
        };
        if let Err(failure) =
            crate::layout::dot::phase::phase_acyclic(&mut problem, scope.state, &opts)
        {
            return rank_failure(scope, "dot.rank.acyclic", failure);
        }
        Ok(())
    });
    rank_nano_pass!(Minmax2Nano, "dot.rank.minmax2", |scope| {
        scope.decompose_again = minmax_edges2(scope.graph, scope.state, scope.gi, scope.slen);
        Ok(())
    });
    rank_nano_pass!(Decompose2Nano, "dot.rank.decompose2", |scope| {
        if scope.decompose_again {
            decomp::decompose(scope.ctx, scope.graph, scope.state, scope.gi, 0);
        }
        Ok(())
    });
    rank_nano_pass!(Rank1Nano, "dot.rank.rank1", |scope| {
        let gi = scope.gi;
        if let Err(failure) = rank1(scope.ctx, scope.graph, scope.state, gi) {
            return rank_failure(scope, "dot.rank.rank1", failure);
        }
        Ok(())
    });
    rank_nano_pass!(ExpandNano, "dot.rank.expand", |scope| {
        let gi = scope.gi;
        if let Err(failure) = expand_ranksets(scope.ctx, scope.graph, scope.state, gi) {
            return rank_failure(scope, "dot.rank.expand", failure);
        }
        Ok(())
    });
    rank_nano_pass!(CleanupNano, "dot.rank.cleanup", |scope| {
        cleanup1(scope.graph, scope.state, scope.gi);
        Ok(())
    });

    /// Execute `dot1_rank` through the nano-pass schedule.  The atomic
    /// `dot1_rank` path stays intact; this is the scheduled equivalent used by
    /// `phase_rank` and proven byte-identical by the dot schedule gate.
    pub(crate) fn dot1_rank_via_schedule(
        ctx: &mut LayoutCtx,
        g: &mut Graph,
        st: &mut DotState,
        gi: GraphIx,
    ) -> Result<(), LayoutFailure> {
        let mut manager: PassManager<RankNanoScope<'_>> = PassManager::new();
        manager.register_layout(EdgeLabelNano);
        manager.register_layout(CollapseNano);
        manager.register_layout(Class1Nano);
        manager.register_layout(MinmaxNano);
        manager.register_layout(DecomposeNano);
        manager.register_layout(AcyclicNano);
        manager.register_layout(Minmax2Nano);
        manager.register_layout(Decompose2Nano);
        manager.register_layout(Rank1Nano);
        manager.register_layout(ExpandNano);
        manager.register_layout(CleanupNano);
        let mut scope = RankNanoScope {
            ctx,
            graph: g,
            state: st,
            gi,
            slen: (0, 0),
            decompose_again: false,
            failure: None,
        };
        let result = manager.run(&mut scope, &rank_nano_schedule());
        if let Some(failure) = scope.failure.take() {
            return Err(failure);
        }
        result.map_err(|error| LayoutFailure::Aborted {
            message: error.to_string().into(),
            anchor: "layout/dot/rank",
        })
    }

    pub(crate) fn dot_rank_via_schedule(
        ctx: &mut LayoutCtx,
        g: &mut Graph,
        st: &mut DotState,
    ) -> Result<(), LayoutFailure> {
        if mapbool(g.attr(&[], AttrCat::Graph, "newrank").unwrap_or("")) {
            st.graph_mut(DOT_ROOT).flags |= NEW_RANK;
            dot2_rank(ctx, g, st)?;
            Ok(())
        } else {
            dot1_rank_via_schedule(ctx, g, st, DOT_ROOT)
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use nano::dot_rank_via_schedule;
#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) use nano::rank_nano_schedule;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cgraph::parser::parse_dot;
    use crate::layout::dot::phase::{DotPhaseOptions, DotPhaseProblem, phase_prepare};
    use crate::layout::dot::schedule::layout_state_hash;
    use drawing_ir::pass::{Entry, PassOptions};

    fn prepare(source: &str) -> (Graph, DotState, LayoutCtx) {
        let mut g = parse_dot(source).expect("parse dot");
        g.layout.charset = crate::common::shape::html::find_charset(&g);
        let mut ctx = LayoutCtx::default();
        let mut st = DotState::new();
        let opts = PassOptions::new();
        let mut problem = DotPhaseProblem {
            graph: &mut g,
            ctx: &mut ctx,
        };
        let phase_opts = DotPhaseOptions {
            maxphase: -1,
            path: &[],
            options: &opts,
        };
        phase_prepare(&mut problem, &mut st, &phase_opts).expect("dot prepare");
        (g, st, ctx)
    }

    #[test]
    fn rank_nano_schedule_lists_acyclic_and_rank_passes() {
        let names: Vec<String> = rank_nano_schedule()
            .entries
            .into_iter()
            .map(|entry| match entry {
                Entry::Pass(pass) => pass.name,
                Entry::Nested { .. } => "<nested>".to_string(),
            })
            .collect();
        assert_eq!(
            names,
            [
                "dot.rank.edgelabel",
                "dot.rank.collapse",
                "dot.rank.class1",
                "dot.rank.minmax",
                "dot.rank.decompose",
                "dot.rank.acyclic",
                "dot.rank.minmax2",
                "dot.rank.decompose2",
                "dot.rank.rank1",
                "dot.rank.expand",
                "dot.rank.cleanup",
            ]
        );
    }

    #[test]
    fn rank_nano_schedule_matches_dot1_rank() {
        for (name, source) in [
            ("chain", "digraph G { a -> b -> c; }"),
            ("diamond", "digraph G { a -> b; a -> c; b -> d; c -> d; }"),
            (
                "clusters",
                "digraph G { subgraph cluster_a { label=\"A\"; a1 -> a2; } b -> a1; }",
            ),
            (
                "same_rank",
                "digraph G { rankdir=LR; { rank=same; b; c; } a -> b; a -> c; b -> d; c -> d; }",
            ),
            ("cycle", "digraph G { a -> b; b -> c; c -> a; }"),
        ] {
            let (mut g_atomic, mut st_atomic, mut ctx_atomic) = prepare(source);
            dot_rank(&mut ctx_atomic, &mut g_atomic, &mut st_atomic)
                .unwrap_or_else(|e| panic!("{name}: atomic rank failed: {e:?}"));

            let (mut g_sched, mut st_sched, mut ctx_sched) = prepare(source);
            dot_rank_via_schedule(&mut ctx_sched, &mut g_sched, &mut st_sched)
                .unwrap_or_else(|e| panic!("{name}: scheduled rank failed: {e:?}"));

            assert_eq!(
                layout_state_hash(&st_atomic),
                layout_state_hash(&st_sched),
                "{name}: rank state differs between atomic and nano-pass paths"
            );
        }
    }
}
