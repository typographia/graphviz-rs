//! `cluster.c` (447 lines) — cluster installation: the skeleton chains, the
#![allow(
    dead_code,
    reason = "module transcribed from C; unwired shapes kept for parity"
)]
use crate::cgraph::model::Graph;
use crate::layout::dot::class2;
use crate::layout::dot::state::{
    self, CL_CROSS, CLUSTER, DotState, EdgeIx, GraphIx, NORMAL, VIRTUAL, VNodeId, delete_fast_edge,
    find_fast_edge, flat_edge, merge_oneway, ports_eq, uf_setname, uf_singleton, virtual_edge,
    virtual_node,
};
use crate::layout::{DiagLevel, LayoutCtx};
fn map_interclust_node(st: &mut DotState, n: VNodeId) -> VNodeId {
    match st.node[n].clust {
        Some(clust) if !st.graph(clust).expanded => st.graph(clust).rankleader
            [st.node[n].rank.max(0) as usize]
            .expect("GD_rankleader(ND_clust(n))[ND_rank(n)]"),
        _ => n,
    }
}
fn make_slots(st: &mut DotState, root: GraphIx, r: i32, pos: i32, d: i32) {
    let rank_n = st.graph(root).rank[r].n;
    if d <= 0 {
        for i in (pos - d + 1)..rank_n {
            let v = st.graph(root).rank[r].v[i as usize];
            let order = i + d - 1;
            st.node[v].order = order;
            st.graph_mut(root).rank[r].v[order as usize] = v;
            st.graph_mut(root).rank[r].av[order as usize] = v;
        }
        let start = (rank_n + d - 1).max(0);
        for i in start..rank_n {
            st.graph_mut(root).rank[r].v[i as usize] = usize::MAX;
            st.graph_mut(root).rank[r].av[i as usize] = usize::MAX;
        }
    } else {
        let mut i = rank_n - 1;
        while i > pos {
            let v = st.graph(root).rank[r].v[i as usize];
            let order = i + d - 1;
            st.node[v].order = order;
            st.graph_mut(root).rank[r].v[order as usize] = v;
            st.graph_mut(root).rank[r].av[order as usize] = v;
            i -= 1;
        }
        for i in (pos + 1)..(pos + d) {
            st.graph_mut(root).rank[r].v[i as usize] = usize::MAX;
            st.graph_mut(root).rank[r].av[i as usize] = usize::MAX;
        }
    }
    st.graph_mut(root).rank[r].n += d - 1;
}
fn clone_vn(st: &mut DotState, g: GraphIx, vn: VNodeId) -> VNodeId {
    let r = st.node[vn].rank;
    make_slots(st, g, r, st.node[vn].order, 2);
    let rv = virtual_node(st, g);
    st.node[rv].lw = st.node[vn].lw;
    st.node[rv].rw = st.node[vn].rw;
    st.node[rv].rank = st.node[vn].rank;
    st.node[rv].order = st.node[vn].order + 1;
    let order = st.node[rv].order;
    st.graph_mut(g).rank[r].v[order as usize] = rv;
    rv
}
fn map_path(
    ctx: &mut LayoutCtx,
    st: &mut DotState,
    from: VNodeId,
    to: VNodeId,
    orig: EdgeIx,
    ve: EdgeIx,
    etype: u8,
) {
    debug_assert!(
        st.node[from].rank < st.node[to].rank,
        "ND_rank(from) < ND_rank(to)"
    );
    if st.edge[ve].tail == from && st.edge[ve].head == to {
        return;
    }
    if st.edge[ve].count > 1 {
        st.edge[orig].to_virt = None;
        if st.node[to].rank - st.node[from].rank == 1 {
            if let Some(e) = find_fast_edge(st, from, to)
                && ports_eq(st, orig, e)
            {
                merge_oneway(ctx, st, orig, e);
                if st.node[from].node_type == NORMAL && st.node[to].node_type == NORMAL {
                    state::other_edge(st, orig);
                }
                return;
            }
        }
        let mut u = from;
        let mut ve = ve;
        let mut r = st.node[from].rank;
        while r < st.node[to].rank {
            let v = if r < st.node[to].rank - 1 {
                clone_vn(st, st.dot_root(), st.edge[ve].head)
            } else {
                to
            };
            let e = virtual_edge(st, u, v, Some(orig));
            st.edge[e].edge_type = etype;
            u = v;
            st.edge[ve].count -= 1;
            r += 1;
            if r < st.node[to].rank {
                ve = st.node[st.edge[ve].head]
                    .out
                    .first()
                    .copied()
                    .expect("chain next");
            }
        }
    } else {
        if st.node[to].rank - st.node[from].rank == 1 {
            let found = find_fast_edge(st, from, to);
            if let Some(ve2) = found
                && ports_eq(st, orig, ve2)
            {
                st.edge[orig].to_virt = Some(ve2);
                st.edge[ve2].edge_type = etype;
                st.edge[ve2].count += 1;
                if st.node[from].node_type == NORMAL && st.node[to].node_type == NORMAL {
                    state::other_edge(st, orig);
                }
            } else {
                st.edge[orig].to_virt = None;
                let ve2 = virtual_edge(st, from, to, Some(orig));
                st.edge[ve2].edge_type = etype;
            }
        }
        if st.node[to].rank - st.node[from].rank > 1 {
            let mut e = ve;
            if st.edge[ve].tail != from {
                st.edge[orig].to_virt = None;
                let new_e = virtual_edge(st, from, st.edge[ve].head, Some(orig));
                st.edge[orig].to_virt = Some(new_e);
                delete_fast_edge(st, ve);
                e = new_e;
            }
            while st.node[st.edge[e].head].rank != st.node[to].rank {
                e = st.node[st.edge[e].head]
                    .out
                    .first()
                    .copied()
                    .expect("chain next");
            }
            if st.edge[e].head != to {
                let ve2 = e;
                e = virtual_edge(st, st.edge[e].tail, to, Some(orig));
                st.edge[e].edge_type = etype;
                delete_fast_edge(st, ve2);
            }
        }
    }
}
fn make_interclust_chain(
    ctx: &mut LayoutCtx,
    st: &mut DotState,
    from: VNodeId,
    to: VNodeId,
    orig: EdgeIx,
) {
    let u = map_interclust_node(st, from);
    let v = map_interclust_node(st, to);
    let newtype = if u == from && v == to {
        VIRTUAL
    } else {
        crate::layout::dot::state::CLUSTER_EDGE
    };
    let ve = st.edge[orig].to_virt.expect("ED_to_virt(orig)");
    map_path(ctx, st, u, v, orig, ve, newtype);
}
fn interclexp(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    subg: GraphIx,
) -> Result<(), crate::layout::LayoutFailure> {
    let path = st.graph(subg).path.clone();
    let nodes: Vec<VNodeId> = {
        let sub = g.subgraph(&path);
        (0..g.iter_nodes().count())
            .filter(|id| sub.nodes.contains_key(&g.node_key(*id)))
            .collect()
    };
    for n in nodes {
        let mut prev: Option<EdgeIx> = None;
        for e in incident_edges(st, g, n) {
            if subg_contains_edge(g, &path, e) {
                continue;
            }
            if mergeable_class2(st, prev, e) {
                if st.node[st.edge[e].tail].rank == st.node[st.edge[e].head].rank {
                    st.edge[e].to_virt = prev;
                } else {
                    st.edge[e].to_virt = None;
                }
                let pv = prev.expect("mergeable(prev, …) true");
                if st.edge[pv].to_virt.is_none() {
                    continue;
                }
                st.edge[e].to_virt = None;
                let pv_to_virt = st.edge[pv].to_virt;
                if let Some(pvv) = pv_to_virt {
                    class2::merge_chain(st, subg, e, pvv, false);
                }
                state::safe_other_edge(st, e);
                continue;
            }
            if st.node[st.edge[e].tail].rank == st.node[st.edge[e].head].rank {
                if let Some(fe) = state::find_flat_edge(st, st.edge[e].tail, st.edge[e].head) {
                    if e != fe {
                        state::safe_other_edge(st, e);
                        if st.edge[e].to_virt.is_none() {
                            merge_oneway(ctx, st, e, fe);
                        }
                    }
                } else {
                    if st.edge[e].to_virt.is_none() {
                        flat_edge(st, st.dot_root(), e);
                    }
                    prev = Some(e);
                }
                continue;
            }
            if st.node[st.edge[e].head].rank > st.node[st.edge[e].tail].rank {
                let (t, h) = (st.edge[e].tail, st.edge[e].head);
                make_interclust_chain(ctx, st, t, h, e);
                prev = Some(e);
                continue;
            }
            let (h, t) = (st.edge[e].head, st.edge[e].tail);
            make_interclust_chain(ctx, st, h, t, e);
            prev = Some(e);
        }
    }
    Ok(())
}
fn mergeable_class2(st: &DotState, prev: Option<EdgeIx>, e: EdgeIx) -> bool {
    match prev {
        Some(p) => {
            st.edge[p].tail == st.edge[e].tail
                && st.edge[p].head == st.edge[e].head
                && state::label_ptr_eq(&st.edge[p].label, &st.edge[e].label)
                && state::ports_eq(st, p, e)
        }
        None => false,
    }
}
fn incident_edges(st: &DotState, g: &Graph, n: VNodeId) -> Vec<EdgeIx> {
    let gi = st.dot_root();
    let mut out = state::graph_out_edges(st, g, gi, n);
    let mut inn = state::graph_in_edges(st, g, gi, n);
    inn.retain(|&e| st.edge[e].tail != n);
    out.extend(inn);
    out
}
fn subg_contains_edge(g: &Graph, path: &[usize], e: EdgeIx) -> bool {
    let sub = g.subgraph(path);
    let root_edge = &g.edges[e];
    sub.edges
        .iter()
        .any(|s| s.tail == root_edge.tail && s.head == root_edge.head && s.key == root_edge.key)
}
fn merge_ranks(st: &mut DotState, subg: GraphIx) {
    debug_assert!(
        st.graph(subg).minrank <= st.graph(subg).maxrank,
        "corrupted rank bounds"
    );
    let root = st.dot_root();
    if st.graph(subg).minrank > 0 {
        let r = st.graph(subg).minrank - 1;
        st.graph_mut(root).rank[r].valid = false;
    }
    let mut r = st.graph(subg).minrank;
    while r <= st.graph(subg).maxrank {
        let ri = r;
        let d = st.graph(subg).rank[ri].n;
        let ipos = st.graph(subg).rankleader[ri as usize]
            .map(|rl| st.node[rl].order)
            .expect("GD_rankleader[subg][r]");
        let mut pos = ipos;
        make_slots(st, root, ri, pos, d);
        for i in 0..d {
            let v = st.graph(subg).rank[ri].v[i as usize];
            st.graph_mut(root).rank[ri].v[pos.max(0) as usize] = v;
            st.graph_mut(root).rank[ri].av[pos.max(0) as usize] = v;
            st.node[v].order = pos;
            pos += 1;
            state::delete_fast_node(st, subg, v);
            state::fast_node(st, root, v);
        }
        {
            let start = ipos.max(0) as usize;
            let window: Vec<VNodeId> =
                st.graph(root).rank[ri].v[start..start + d as usize].to_vec();
            st.graph_mut(subg).rank[ri].v.clone_from(&window);
            st.graph_mut(subg).rank[ri].av = window;
        }
        st.graph_mut(root).rank[ri].valid = false;
        r += 1;
    }
    if r < st.graph(root).maxrank {
        st.graph_mut(root).rank[r].valid = false;
    }
    st.graph_mut(subg).expanded = true;
}
fn remove_rankleaders(st: &mut DotState, g: GraphIx) {
    let mut r = st.graph(g).minrank;
    while r <= st.graph(g).maxrank {
        let ri = r as usize;
        if let Some(v) = st.graph(g).rankleader[ri] {
            while let Some(e) = st.node[v].out.first().copied() {
                delete_fast_edge(st, e);
            }
            while let Some(e) = st.node[v].inn.first().copied() {
                delete_fast_edge(st, e);
            }
            state::delete_fast_node(st, st.dot_root(), v);
            st.graph_mut(g).rankleader[ri] = None;
        }
        r += 1;
    }
}
pub fn expand_cluster(
    mcc: &mut super::mincross::Mcc,
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    subg: GraphIx,
) -> Result<(), crate::layout::LayoutFailure> {
    class2::class2(ctx, g, st, subg)?;
    let head = st.graph(subg).nlist;
    st.graph_mut(subg).comp = vec![Some(head.expect("GD_nlist(subg)"))];
    st.graph_mut(subg).comp_head = None;
    super::mincross::allocate_ranks(mcc, g, st, subg);
    super::mincross::build_ranks(mcc, g, st, subg, 0)?;
    merge_ranks(st, subg);
    interclexp(ctx, g, st, subg)?;
    remove_rankleaders(st, subg);
    Ok(())
}
pub fn mark_clusters(ctx: &mut LayoutCtx, g: &mut Graph, st: &mut DotState, gi: GraphIx) {
    let path = st.graph(gi).path.clone();
    let nodes: Vec<VNodeId> = {
        let sub = g.subgraph(&path);
        (0..g.iter_nodes().count())
            .filter(|id| sub.nodes.contains_key(&g.node_key(*id)))
            .collect()
    };
    for n in nodes {
        if st.node[n].ranktype == CLUSTER {
            uf_singleton(st, n);
        }
        st.node[n].clust = None;
    }
    for c in st.graph(gi).clusters.clone() {
        let cpath = st.graph(c).path.clone();
        let members: Vec<VNodeId> = {
            let clust = g.subgraph(&cpath);
            (0..g.iter_nodes().count())
                .filter(|id| clust.nodes.contains_key(&g.node_key(*id)))
                .collect()
        };
        for n in members {
            if st.node[n].ranktype != NORMAL {
                let name = g.node(n).name.clone();
                let gname = g.subgraph(st.graph(gi).path.as_slice()).name.clone();
                ctx.diagnostics.record(
                    DiagLevel::Warn,
                    format!("{name} was already in a rankset, deleted from cluster {gname}\n"),
                );
                agdelete(g, st, c, n);
                continue;
            }
            let leader = st.graph(c).leader.expect("GD_leader(clust)");
            uf_setname(st, n, leader);
            st.node[n].clust = Some(c);
            st.node[n].ranktype = CLUSTER;
            let out = per_tail_edges(st, g, c, n);
            for orig in out {
                let mut e = st.edge[orig].to_virt;
                while let Some(v) = e {
                    if st.node[st.edge[v].head].node_type != VIRTUAL {
                        break;
                    }
                    st.node[st.edge[v].head].clust = Some(c);
                    e = st.node[st.edge[v].head].out.first().copied();
                }
            }
        }
    }
}
fn agdelete(g: &mut Graph, st: &mut DotState, clust: GraphIx, id: VNodeId) {
    let prefix = st.graph(clust).path.clone();
    let name = g.node(id).name.clone();
    for i in 0..st.graphs.len() {
        let p = st.graphs[i].path.clone();
        if p.starts_with(&prefix) {
            st.touch_model(i);
            let sub = g.subgraph_mut(&p);
            sub.nodes.remove(&name);
            sub.retain_edges(|e| e.tail != id && e.head != id);
        }
    }
}
pub fn build_skeleton(
    _ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    gi: GraphIx,
    subg: GraphIx,
) {
    let mut prev: Option<VNodeId> = None;
    let minrank = st.graph(subg).minrank;
    let maxrank = st.graph(subg).maxrank;
    st.graph_mut(subg).rankleader = vec![None; (maxrank.max(0) + 2) as usize];
    let mut r = minrank;
    while r <= maxrank {
        let v = virtual_node(st, gi);
        st.node[v].rank = r;
        st.node[v].ranktype = CLUSTER;
        st.node[v].clust = Some(subg);
        if let Some(p) = prev {
            let e = virtual_edge(st, p, v, None);
            st.edge[e].xpenalty *= CL_CROSS;
        }
        prev = Some(v);
        st.graph_mut(subg).rankleader[r as usize] = Some(v);
        r += 1;
    }
    let cpath = st.graph(subg).path.clone();
    let members: Vec<VNodeId> = {
        let sub = g.subgraph(&cpath);
        (0..g.iter_nodes().count())
            .filter(|id| sub.nodes.contains_key(&g.node_key(*id)))
            .collect()
    };
    for v in members {
        let rank = st.node[v].rank.max(0) as usize;
        let rl = st.graph(subg).rankleader[rank].expect("rankleader");
        st.node[rl].uf_size += 1;
        let out = per_tail_edges(st, g, subg, v);
        for e in out {
            let mut r2 = st.node[g.edges[e].tail].rank;
            while r2 < st.node[g.edges[e].head].rank {
                let first = st.node[rl]
                    .out
                    .first()
                    .copied()
                    .expect("ND_out(rl).list[0]");
                st.edge[first].count += 1;
                r2 += 1;
            }
        }
    }
    let mut r = minrank;
    while r <= maxrank {
        let rl = st.graph(subg).rankleader[r as usize].expect("rankleader");
        if st.node[rl].uf_size > 1 {
            st.node[rl].uf_size -= 1;
        }
        r += 1;
    }
}
pub fn install_cluster(
    mcc: &mut super::mincross::Mcc,
    g: &mut Graph,
    st: &mut DotState,
    gi: GraphIx,
    n: VNodeId,
    pass: i32,
    q: &mut Vec<VNodeId>,
) -> Result<(), crate::layout::LayoutFailure> {
    let clust = st.node[n].clust.expect("ND_clust(n)");
    if st.graph(clust).installed != (pass + 1) as u8 {
        let mut r = st.graph(clust).minrank;
        while r <= st.graph(clust).maxrank {
            let rl = st.graph(clust).rankleader[r as usize].expect("rankleader");
            super::mincross::install_in_rank(mcc, g, st, gi, rl)?;
            r += 1;
        }
        let mut r = st.graph(clust).minrank;
        while r <= st.graph(clust).maxrank {
            let rl = st.graph(clust).rankleader[r as usize].expect("rankleader");
            super::mincross::enqueue_neighbors(st, q, rl, pass);
            r += 1;
        }
        st.graph_mut(clust).installed = (pass + 1) as u8;
    }
    Ok(())
}
pub fn mark_lowclusters(g: &mut Graph, st: &mut DotState, root: GraphIx) {
    let rpath = st.graph(root).path.clone();
    let nodes: Vec<VNodeId> = {
        let sub = g.subgraph(&rpath);
        (0..g.iter_nodes().count())
            .filter(|id| sub.nodes.contains_key(&g.node_key(*id)))
            .collect()
    };
    for n in nodes {
        st.node[n].clust = None;
        let out = per_tail_edges(st, g, root, n);
        for orig in out {
            let mut e = st.edge[orig].to_virt;
            while let Some(v) = e {
                if st.node[st.edge[v].head].node_type != VIRTUAL {
                    break;
                }
                st.node[st.edge[v].head].clust = None;
                e = st.node[st.edge[v].head].out.first().copied();
            }
        }
    }
    mark_lowcluster_basic(g, st, root);
}
fn mark_lowcluster_basic(g: &mut Graph, st: &mut DotState, gi: GraphIx) {
    for c in st.graph(gi).clusters.clone() {
        mark_lowcluster_basic(g, st, c);
    }
    let path = st.graph(gi).path.clone();
    let nodes: Vec<VNodeId> = {
        let sub = g.subgraph(&path);
        (0..g.iter_nodes().count())
            .filter(|id| sub.nodes.contains_key(&g.node_key(*id)))
            .collect()
    };
    for n in nodes {
        if st.node[n].clust.is_none() {
            st.node[n].clust = Some(gi);
        }
        let out = per_tail_edges(st, g, gi, n);
        for orig in out {
            let mut e = st.edge[orig].to_virt;
            while let Some(v) = e {
                if st.node[st.edge[v].head].node_type != VIRTUAL {
                    break;
                }
                if st.node[st.edge[v].head].clust.is_none() {
                    st.node[st.edge[v].head].clust = Some(gi);
                }
                e = st.node[st.edge[v].head].out.first().copied();
            }
        }
    }
}
fn per_tail_edges(st: &DotState, g: &Graph, gi: GraphIx, n: VNodeId) -> Vec<EdgeIx> {
    state::graph_out_edges(st, g, gi, n)
}
