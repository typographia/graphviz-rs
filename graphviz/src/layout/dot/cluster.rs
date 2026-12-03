//! `cluster.c` (447 lines) — cluster installation: the skeleton chains, the
//! rank merging, the inter-cluster edge re-classification, and the
//! `ND_clust` marking.
//!
//! `mark_clusters` is WIRED at T3 (its caller `class1` runs from
//! `dot1_rank`/`dot_rank` now; `GD_leader` is set by rank.c's
//! `cluster_leader`, rank.c:303).  `expand_cluster` (mincross.c:541's
//! `mincross_clust`) and `install_cluster` (mincross's `build_ranks_bfs`,
//! mincross.c:1249) are WIRED at T4 integration — both take mincross's
//! `Mcc` handle and dispatch to mincross.rs's `allocate_ranks`/
//! `build_ranks`/`install_in_rank`/`enqueue_neighbors`.  `merge_ranks`'s
//! rank-array *aliasing* — C points `GD_rank(subg)[r].v` into the root's
//! allocated array (cluster.c:242) — is copied at T2 (see the function's
//! note; mincross's window model (`Mcc.vwin`) is the reordered-ranks
//! counterpart).
//!
//! Still unwired: `build_skeleton` by `class2` (T4's `expand_cluster`
//! caller), `mark_lowclusters` by `class2`'s callers.

// The phase entry points are complete but UNWIRED at T2 (module docs): the
// dead-code analysis cannot see the T3/T4 callers, so the module opts out.
#![allow(dead_code, reason = "module transcribed from C; unwired shapes kept for parity")]
use crate::cgraph::model::Graph;
use crate::layout::dot::class2;
use crate::layout::dot::state::{
    self, delete_fast_edge, find_fast_edge, flat_edge, merge_oneway, ports_eq,
    uf_setname, uf_singleton, virtual_edge, virtual_node, DotState, EdgeIx, GraphIx, VNodeId,
    CL_CROSS, CLUSTER, NORMAL, VIRTUAL,
};
use crate::layout::{DiagLevel, LayoutCtx};

/// `map_interclust_node` (cluster.c:20-29).
fn map_interclust_node(st: &mut DotState, n: VNodeId) -> VNodeId {
    match st.node[n].clust {
        Some(clust) if !st.graph(clust).expanded => {
            st.graph(clust).rankleader[st.node[n].rank.max(0) as usize]
                .expect("GD_rankleader(ND_clust(n))[ND_rank(n)]")
        }
        _ => n,
    }
}

/// `make_slots` (cluster.c:33-57): make `d` slots at position `pos` (where 1
/// already exists), shifting the tail of the rank array and fixing the
/// displaced nodes' `ND_order`.
fn make_slots(st: &mut DotState, root: GraphIx, r: i32, pos: i32, d: i32) {
    // C mutates `GD_rank(root)[r].v` in place — the same buffer `av` points
    // at, which is what keeps flat.c:25's `av == v` assert true through a
    // clone; the port keeps two Vecs, so every write mirrors into `av`.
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
            st.graph_mut(root).rank[r].v[i as usize] = usize::MAX; // C writes NULL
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
            st.graph_mut(root).rank[r].v[i as usize] = usize::MAX; // C writes NULL
            st.graph_mut(root).rank[r].av[i as usize] = usize::MAX;
        }
    }
    st.graph_mut(root).rank[r].n += d - 1;
}

/// `clone_vn` (cluster.c:60-71).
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

/// `map_path` (cluster.c:74-139): route one inter-cluster original edge
/// along the (already-built) virtual chain `ve`, cloning slots where edges
/// share chains.
fn map_path(ctx: &mut LayoutCtx, st: &mut DotState, from: VNodeId, to: VNodeId, orig: EdgeIx, ve: EdgeIx, etype: u8) {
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
            // C's final `ve = ND_out(aghead(ve)).list[0];` runs on the last
            // iteration too, where the head may be the chain's end node with
            // an empty out list — alloc_elist calloc-zeroes the slot
            // (types.h:267), so C reads NULL and the loop then exits with
            // `ve` dead.  The port therefore advances only while the loop
            // can continue, where the chain guarantees a continuation edge.
            r += 1;
            if r < st.node[to].rank {
                ve = st.node[st.edge[ve].head].out.first().copied().expect("chain next");
            }
        }
    } else {
        if st.node[to].rank - st.node[from].rank == 1 {
            let found = find_fast_edge(st, from, to);
            if let Some(ve2) = found
                && ports_eq(st, orig, ve2)
            {
                /*ED_to_orig(ve) = orig; */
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
                e = st.node[st.edge[e].head].out.first().copied().expect("chain next");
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

/// `make_interclust_chain` (cluster.c:141-152).
fn make_interclust_chain(ctx: &mut LayoutCtx, st: &mut DotState, from: VNodeId, to: VNodeId, orig: EdgeIx) {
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

/// `interclexp` (cluster.c:158-215): attach and install edges between
/// clusters — essentially `class2()` for the interclust edges.
fn interclexp(ctx: &mut LayoutCtx, g: &mut Graph, st: &mut DotState, subg: GraphIx) -> Result<(), crate::layout::LayoutFailure> {
    let path = st.graph(subg).path.clone();
    // agfstnode(subg) walk
    let nodes: Vec<VNodeId> = {
        let sub = g.subgraph(&path);
        (0..g.iter_nodes().count())
            .filter(|id| sub.nodes.contains_key(&g.node_key(*id)))
            .collect()
    };
    for n in nodes {
        // N.B. n may be in a sub-cluster of subg
        let mut prev: Option<EdgeIx> = None;
        // agfstedge/agnxtedge over dot_root(subg) (cluster.c:160-162): the
        // out-edges in dict order, then the in-edges (self-loops only once,
        // as out-edges); the subg path only feeds the containment filter
        for e in incident_edges(st, g, n) {
            // agcontains(subg, e): the edge is installed in subg
            if subg_contains_edge(g, &path, e) {
                continue;
            }

            // canonicalize edge — AGMKOUT maps an in-twin to its out twin;
            // the arena keeps one record per identity, so `e` is canonical
            // already.  short/flat multi edges:
            if mergeable_class2(st, prev, e) {
                if st.node[st.edge[e].tail].rank == st.node[st.edge[e].head].rank {
                    st.edge[e].to_virt = prev;
                } else {
                    st.edge[e].to_virt = None;
                }
                let pv = prev.expect("mergeable(prev, …) true");
                if st.edge[pv].to_virt.is_none() {
                    continue; // internal edge
                }
                st.edge[e].to_virt = None;
                let pv_to_virt = st.edge[pv].to_virt;
                if let Some(pvv) = pv_to_virt {
                    class2::merge_chain(st, subg, e, pvv, false);
                }
                state::safe_other_edge(st, e);
                continue;
            }

            // flat edges
            if st.node[st.edge[e].tail].rank == st.node[st.edge[e].head].rank {
                if let Some(fe) = state::find_flat_edge(st, st.edge[e].tail, st.edge[e].head) {
                    if e != fe {
                        state::safe_other_edge(st, e);
                        if st.edge[e].to_virt.is_none() {
                            merge_oneway(ctx, st, e, fe);
                        }
                    }
                    // e == fe: nothing (C's empty branch)
                } else {
                    if st.edge[e].to_virt.is_none() {
                        // C's interclexp binds `g = dot_root(subg)`
                        // (cluster.c:163) and passes THAT to flat_edge
                        // (cluster.c:193) — the flag lands on the ROOT
                        // (`GD_has_flat_edges(dot_root(g)) =
                        // GD_has_flat_edges(g) = true`, fastgr.c:217-220),
                        // never on the cluster: a cluster pass's
                        // flat_reorder gates on its OWN flag
                        // (mincross.c:1331) and must early-return for these
                        // edges.  (AD-5: passing `subg` armed the cluster's
                        // LR-fix, whose flat_rev merge_oneway'd a cross-
                        // cluster flat pair and fanned what C draws as two
                        // overlapping straight lines.)
                        flat_edge(st, st.dot_root(), e);
                    }
                    prev = Some(e);
                }
                continue;
            }

            // forward edges
            if st.node[st.edge[e].head].rank > st.node[st.edge[e].tail].rank {
                let (t, h) = (st.edge[e].tail, st.edge[e].head);
                make_interclust_chain(ctx, st, t, h, e);
                prev = Some(e);
                continue;
            }

            // backward edges
            let (h, t) = (st.edge[e].head, st.edge[e].tail);
            make_interclust_chain(ctx, st, h, t, e);
            prev = Some(e);
        }
    }
    Ok(())
}

/// `mergeable(prev, e)` — the class2.c:150 predicate (`cluster.c:175` calls
/// it with `e` possibly from the in-side; the arena's single record per
/// identity keeps the endpoints as written).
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

/// `agfstedge`/`agnxtedge` (edge.c:89-116) over `dot_root(subg)` — C walks
/// THAT graph's incident edges (cluster.c:160-162), not the subgraph's own
/// edge images and not the model root: the out-edges in `(head AGSEQ, edge
/// AGSEQ)` order, then the in-edges (self loops excluded — they already
/// appeared as out-edges).  For a plain run `dot_root` is the model root,
/// so the walk is every root edge; for a packed component it is the
/// component subgraph, so a root edge that the component did not induce
/// (the collision case's `x->y` in the `{x}` component) is invisible here,
/// exactly as in C.  The `agcontains(subg, e)` filter below still decides
/// the CLUSTER's membership on top of that.
fn incident_edges(st: &DotState, g: &Graph, n: VNodeId) -> Vec<EdgeIx> {
    let gi = st.dot_root();
    let mut out = state::graph_out_edges(st, g, gi, n);
    let mut inn = state::graph_in_edges(st, g, gi, n);
    inn.retain(|&e| st.edge[e].tail != n);
    out.extend(inn);
    out
}

/// `agcontains(subg, e)` (obj.c:235-253): the edge is installed in `subg`.
fn subg_contains_edge(g: &Graph, path: &[usize], e: EdgeIx) -> bool {
    let sub = g.subgraph(path);
    let root_edge = &g.edges[e];
    sub.edges
        .iter()
        .any(|s| s.tail == root_edge.tail && s.head == root_edge.head && s.key == root_edge.key)
}

/// `merge_ranks` (cluster.c:218-248): splice the cluster's ranks into the
/// root's, in `GD_rankleader`'s order.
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
            // `v->root = agroot(root)` (cluster.c:237-238): the port's
            // dot_root is the constant root (state::DOT_ROOT), so the
            // re-rooting is the identity here
            state::delete_fast_node(st, subg, v);
            state::fast_node(st, root, v);
        }
        // `GD_rank(subg)[r].v = GD_rank(root)[r].v + ipos` (cluster.c:242):
        // C aliases the root's allocated array into the subgraph's rank
        // record; the port copies the window's current values — T4 owns the
        // window model when mincross starts reordering rank arrays (module
        // docs)
        {
            let start = ipos.max(0) as usize;
            let window: Vec<VNodeId> = st.graph(root).rank[ri].v[start..start + d as usize].to_vec();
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

/// `remove_rankleaders` (cluster.c:251-277).
fn remove_rankleaders(st: &mut DotState, g: GraphIx) {
    let mut r = st.graph(g).minrank;
    while r <= st.graph(g).maxrank {
        let ri = r as usize;
        if let Some(v) = st.graph(g).rankleader[ri] {
            // remove the entire chain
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

/// `expand_cluster` (cluster.c:280-296): the cluster's internal structure
/// (`class2` + the rank phase pieces), then the external one.  Wired at T4
/// integration — the caller is [`super::mincross::mincross_clust`]
/// (mincross.c:541), which threads its `Mcc` handle here.
pub fn expand_cluster(
    mcc: &mut super::mincross::Mcc,
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    subg: GraphIx,
) -> Result<(), crate::layout::LayoutFailure> {
    // build internal structure of the cluster
    class2::class2(ctx, g, st, subg)?;
    // `GD_comp(subg).size = 1; GD_comp(subg).list[0] = GD_nlist(subg);`
    // (cluster.c:283-284) — promote the class2 seed to a real component.
    let head = st.graph(subg).nlist;
    st.graph_mut(subg).comp = vec![Some(head.expect("GD_nlist(subg)"))];
    st.graph_mut(subg).comp_head = None;
    super::mincross::allocate_ranks(mcc, g, st, subg);
    super::mincross::build_ranks(mcc, g, st, subg, 0)?;
    merge_ranks(st, subg);

    // build external structure of the cluster
    interclexp(ctx, g, st, subg)?;
    remove_rankleaders(st, subg);
    Ok(())
}

/// `mark_clusters` (cluster.c:299-341), the full 1:1 port: clear the
/// sub-cluster marks, then per registered cluster evict rankset members
/// (the `agwarningf` rides the diagnostics sink — see the module docs of
/// `super::dotinit`), UF-join the members to the leader, mark `ND_clust`,
/// and mark the vnodes of the cluster's edges.
pub fn mark_clusters(ctx: &mut LayoutCtx, g: &mut Graph, st: &mut DotState, gi: GraphIx) {
    // remove sub-clusters below this level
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
            // nn = agnxtnode(clust, n) is captured before the possible
            // deletion — the collected `members` order is that walk
            if st.node[n].ranktype != NORMAL {
                // agwarningf("%s was already in a rankset, deleted from
                // cluster %s\n", agnameof(n), agnameof(g)) — recorded, not
                // printed (T8's diagnostics completion)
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

            // here we mark the vnodes of edges in the cluster
            let out = per_tail_edges(st, g, c, n);
            for orig in out {
                let mut e = st.edge[orig].to_virt;
                while let Some(v) = e {
                    if st.node[st.edge[v].head].node_type != VIRTUAL {
                        break;
                    }
                    st.node[st.edge[v].head].clust = Some(c);
                    e = st.node[st.edge[v].head].out.first().copied();
                    // trouble if concentrators and clusters are mixed
                }
            }
        }
    }
}

/// `agdelete(clust, n)` (node.c `agdelnode` + apply.c `rec_apply`) — the
/// physical model deletion (see `super::rank`, home of `node_induce` /
/// `delete_node` since T3).
fn agdelete(g: &mut Graph, st: &mut DotState, clust: GraphIx, id: VNodeId) {
    let prefix = st.graph(clust).path.clone();
    let name = g.node(id).name.clone();
    for i in 0..st.graphs.len() {
        let p = st.graphs[i].path.clone();
        if p.starts_with(&prefix) {
            st.touch_model(i); // the enumeration index (see DotState::touch_model)
            let sub = g.subgraph_mut(&p);
            sub.nodes.remove(&name);
            sub.retain_edges(|e| e.tail != id && e.head != id); // T9-C F4
        }
    }
}

/// `build_skeleton` (cluster.c:343-378).
pub fn build_skeleton(_ctx: &mut LayoutCtx, g: &mut Graph, st: &mut DotState, gi: GraphIx, subg: GraphIx) {
    let mut prev: Option<VNodeId> = None;
    let minrank = st.graph(subg).minrank;
    let maxrank = st.graph(subg).maxrank;
    // GD_rankleader(subg) = gv_calloc(GD_maxrank(subg) + 2, …)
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

    // set the counts on virtual edges of the cluster skeleton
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
        st.node[rl].uf_size += 1; // ND_UF_size(rl)++
        let out = per_tail_edges(st, g, subg, v);
        for e in out {
            let mut r2 = st.node[g.edges[e].tail].rank;
            while r2 < st.node[g.edges[e].head].rank {
                // ED_count(ND_out(rl).list[0])++ — the chain edge out of the
                // leader; NULL there is C's own crash on an unranked
                // crossing edge (unreachable from valid input)
                let first = st.node[rl].out.first().copied().expect("ND_out(rl).list[0]");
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

/// `install_cluster` (cluster.c:380-397) — wired at T4 integration; the
/// caller is mincross's `build_ranks_bfs` (mincross.c:1249), threading its
/// `Mcc` and the graph being installed into.  `install_in_rank` and
/// `enqueue_neighbors` are mincross.rs's.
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

/// `mark_lowclusters` (cluster.c:400-420): zap the previous cluster
/// labelings, then the recursive basic pass.
pub fn mark_lowclusters(g: &mut Graph, st: &mut DotState, root: GraphIx) {
    // first, zap any previous cluster labelings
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
    // do the recursion
    mark_lowcluster_basic(g, st, root);
}

/// `mark_lowcluster_basic` (cluster.c:422-447).
fn mark_lowcluster_basic(g: &mut Graph, st: &mut DotState, gi: GraphIx) {    for c in st.graph(gi).clusters.clone() {
        mark_lowcluster_basic(g, st, c);
    }
    // see what belongs to this graph that wasn't already marked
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

/// The `agfstout(g, n)` slice for a model node: the root-edge indices of the
/// graph at `path` whose tail is `n`, in `(head AGSEQ, edge AGSEQ)` order.
/// (The shared `state::graph_out_edges` is this walk; the local alias keeps
/// the call sites' shape.)
fn per_tail_edges(st: &DotState, g: &Graph, gi: GraphIx, n: VNodeId) -> Vec<EdgeIx> {
    state::graph_out_edges(st, g, gi, n)
}

