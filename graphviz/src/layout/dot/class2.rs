//! `class2.c` (294 lines) — classify edges for mincross/nodepos/splines,
//! using the ranks the rank phase assigned.
//!
//! UNWIRED at T2: the only caller is `expand_cluster` (cluster.c:282),
//! reached through `mincross` (T4).  TODO(T4): wire `class2` via
//! `expand_cluster`.

// The phase entry points are complete but UNWIRED at T2 (module docs): the
// dead-code analysis cannot see the T3/T4 callers, so the module opts out.
#![allow(dead_code, reason = "module transcribed from C; unwired shapes kept for parity")]
use std::borrow::Cow;

use crate::cgraph::model::Graph;
use crate::layout::dot::cluster;
use crate::layout::dot::state::{
    self, find_fast_edge, flat_edge, merge_oneway, other_edge, ports_eq, uf_find, virtual_edge,
    virtual_node, DotState, EdgeIx, GraphIx, VNodeId, CLUSTER, IGNORED, VIRTUAL,
};
use crate::layout::LayoutCtx;

/// mincross.c:1692-1696 — the endpoint classes `virtual_weight` bills by.
const ORDINARY: usize = 0;
const SINGLETON: usize = 1;
const VIRTUALNODE: usize = 2;
/// mincross.c:1706-1710 — `table[NTYPES][NTYPES]`
/// (`C_EE=1, C_VS=2, C_SS=2, C_VV=4`).
const WEIGHT_TABLE: [[i32; 3]; 3] = [
    [1, 1, 1], // ordinary
    [1, 2, 2], // singleton
    [1, 2, 4], // virtual
];

/// mincross.c:1711-1717.
fn endpoint_class(st: &DotState, n: VNodeId) -> usize {
    if st.node[n].node_type == VIRTUAL {
        return VIRTUALNODE;
    }
    if st.node[n].weight_class <= 1 {
        return SINGLETON;
    }
    ORDINARY
}

/// `virtual_weight` (mincross.c:1719-1733) — home module mincross.rs at T4;
/// hosted here because `make_chain` bills every chain edge.  The overflow
/// arm is the DEV-009 ABORT site (zero stdout, exit 1).
fn virtual_weight(_ctx: &mut LayoutCtx, st: &mut DotState, e: EdgeIx) -> Result<(), crate::layout::LayoutFailure> {
    let t = WEIGHT_TABLE[endpoint_class(st, st.edge[e].tail)][endpoint_class(st, st.edge[e].head)];
    let weight = st.edge[e].weight;
    if i32::MAX / t < weight {
        return Err(crate::layout::LayoutFailure::Aborted {
            // no format arguments in C's literal (mincross.c:1726) — Borrowed
            message: Cow::Borrowed("overflow when calculating virtual weight of edge\n"),
            anchor: "mincross.c:1726",
        });
    }
    st.edge[e].weight = weight * t;
    Ok(())
}

/// `label_vnode` (class2.c:23-39): a virtual node carrying the original
/// edge's label.  C makes `ND_label(v)` the *same record* as
/// `ED_label(orig)`; the port copies it — nothing on the T2 paths mutates a
/// label record after init, and T5's label-pos attach owns the sharing
/// decision (see the report's risks).
fn label_vnode(st: &mut DotState, g: GraphIx, orig: EdgeIx) -> VNodeId {
    let dimen = st.edge[orig].label.as_ref().map(|l| l.dimen);
    let v = virtual_node(st, g);
    st.node[v].label = st.edge[orig].label.clone();
    // both reads are off the ROOT graph's record (class2.c:28
    // `GD_nodesep(agroot(v))`, class2.c:30 `GD_flip(agroot(g))`) — graph_init
    // fills `nodesep`/`rankdir` (hence `flip`) on `DOT_ROOT` only
    st.node[v].lw = st.graph(state::DOT_ROOT).nodesep as f64;
    if !st.edge[orig].label_ontop {
        let flip = st.graph(state::DOT_ROOT).flip();
        if let Some((dx, dy)) = dimen {
            if flip {
                st.node[v].ht = dx;
                st.node[v].rw = dy;
            } else {
                st.node[v].ht = dy;
                st.node[v].rw = dx;
            }
        }
    }
    v
}

/// `incr_width` (class2.c:42-47): `GD_nodesep(g) / 2` — C integer division
/// on the int `GD_nodesep` — added to both sides.
fn incr_width(st: &mut DotState, g: GraphIx, v: VNodeId) {
    let width = (st.graph(g).nodesep / 2) as f64;
    st.node[v].lw += width;
    st.node[v].rw += width;
}

/// `plain_vnode` (class2.c:49-53).
fn plain_vnode(st: &mut DotState, g: GraphIx) -> VNodeId {
    let v = virtual_node(st, g);
    incr_width(st, g, v);
    v
}

/// `leader_of` (class2.c:55-66): the UF leader, or the cluster's rankleader
/// at the node's rank.
fn leader_of(st: &mut DotState, v: VNodeId) -> VNodeId {
    if st.node[v].ranktype != CLUSTER {
        uf_find(st, v)
    } else {
        let clust = st.node[v].clust.expect("ND_clust of a CLUSTER node");
        st.graph(clust).rankleader[st.node[v].rank.max(0) as usize]
            .expect("GD_rankleader[ND_rank(v)]")
    }
}

/// `make_chain` (class2.c:70-96): the dummy-node chain for a rank-spanning
/// edge.
fn make_chain(
    ctx: &mut LayoutCtx,
    st: &mut DotState,
    g: GraphIx,
    from: VNodeId,
    to: VNodeId,
    orig: EdgeIx,
) -> Result<(), crate::layout::LayoutFailure> {
    let mut u = from;
    let label_rank = if st.edge[orig].label.is_some() {
        (st.node[from].rank + st.node[to].rank) / 2
    } else {
        -1
    };
    debug_assert!(
        st.edge[orig].to_virt.is_none(),
        "ED_to_virt(orig) == NULL (class2.c:81)"
    );
    let mut r = st.node[from].rank + 1;
    while r <= st.node[to].rank {
        let v = if r < st.node[to].rank {
            let v = if r == label_rank {
                label_vnode(st, g, orig)
            } else {
                plain_vnode(st, g)
            };
            st.node[v].rank = r;
            v
        } else {
            to
        };
        let e = virtual_edge(st, u, v, Some(orig));
        virtual_weight(ctx, st, e)?;
        u = v;
        r += 1;
    }
    debug_assert!(
        st.edge[orig].to_virt.is_some(),
        "ED_to_virt(orig) != NULL (class2.c:95)"
    );
    Ok(())
}

/// `interclrep` (class2.c:99-124).
fn interclrep(ctx: &mut LayoutCtx, st: &mut DotState, g: GraphIx, e: EdgeIx) -> Result<(), crate::layout::LayoutFailure> {
    let mut t = leader_of(st, st.edge[e].tail);
    let mut h = leader_of(st, st.edge[e].head);
    if st.node[t].rank > st.node[h].rank {
        std::mem::swap(&mut t, &mut h); // SWAP(&t, &h)
    }
    if st.node[t].clust != st.node[h].clust {
        if let Some(ve) = find_fast_edge(st, t, h) {
            merge_chain(st, g, e, ve, true);
            return Ok(());
        }
        if st.node[t].rank == st.node[h].rank {
            return Ok(());
        }
        make_chain(ctx, st, g, t, h, e)?;

        // mark as cluster edge
        let mut ve = st.edge[e].to_virt;
        while let Some(v) = ve {
            if st.node[st.edge[v].head].rank > st.node[h].rank {
                break;
            }
            st.edge[v].edge_type = crate::layout::dot::state::CLUSTER_EDGE;
            ve = st.node[st.edge[v].head].out.first().copied();
        }
    }
    // else ignore intra-cluster edges at this point
    Ok(())
}

/// `is_cluster_edge` (class2.c:126-128).
fn is_cluster_edge(st: &DotState, e: EdgeIx) -> bool {
    st.node[st.edge[e].tail].ranktype == CLUSTER || st.node[st.edge[e].head].ranktype == CLUSTER
}

/// `merge_chain` (class2.c:130-148).  `cluster::interclexp` merges through
/// it too (cluster.c:183).
pub(crate) fn merge_chain(st: &mut DotState, g: GraphIx, e: EdgeIx, f: EdgeIx, update_count: bool) {
    let lastrank = st.node[st.edge[e].tail].rank.max(st.node[st.edge[e].head].rank);
    debug_assert!(
        st.edge[e].to_virt.is_none(),
        "ED_to_virt(e) == NULL (class2.c:134)"
    );
    st.edge[e].to_virt = Some(f);
    let mut rep = Some(f);
    while let Some(r) = rep {
        // interclust multi-edges are not counted now
        if update_count {
            st.edge[r].count += st.edge[e].count;
        }
        st.edge[r].xpenalty += st.edge[e].xpenalty;
        st.edge[r].weight += st.edge[e].weight;
        if st.node[st.edge[r].head].rank == lastrank {
            break;
        }
        incr_width(st, g, st.edge[r].head);
        rep = st.node[st.edge[r].head].out.first().copied();
    }
}

/// `mergeable` (class2.c:150-153).  The `ED_label(e) == ED_label(f)` pointer
/// comparison is [`state::label_ptr_eq`] — `make_label` allocates fresh
/// records per object, so it is true exactly when both are `NULL`.
fn mergeable(st: &DotState, e: Option<EdgeIx>, f: EdgeIx) -> bool {
    match e {
        Some(e) => {
            st.edge[e].tail == st.edge[f].tail
                && st.edge[e].head == st.edge[f].head
                && state::label_ptr_eq(&st.edge[e].label, &st.edge[f].label)
                && ports_eq(st, e, f)
        }
        None => false,
    }
}

/// `class2` (class2.c:155-293).
pub fn class2(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    gi: GraphIx,
) -> Result<(), crate::layout::LayoutFailure> {
    let path = st.graph(gi).path.clone();

    st.graph_mut(gi).nlist = None;

    cluster::mark_clusters(ctx, g, st, gi);
    // for (c = 1; c <= GD_n_cluster(g); c++) build_skeleton(g, GD_clust(g)[c])
    for c in st.graph(gi).clusters.clone() {
        cluster::build_skeleton(ctx, g, st, gi, c);
    }
    let walk = Walk::build(g, &path);
    // the weight-class pass, over every edge in walk order
    for i in walk.edges() {
        if st.node[g.edges[i].head].weight_class <= 2 {
            st.node[g.edges[i].head].weight_class += 1;
        }
        if st.node[g.edges[i].tail].weight_class <= 2 {
            st.node[g.edges[i].tail].weight_class += 1;
        }
    }

    for n in walk.nodes.clone() {
        if st.node[n].clust.is_none() && uf_find(st, n) == n {
            state::fast_node(st, gi, n);
        }
        let mut prev: Option<EdgeIx> = None;
        for &i in walk.out_of(n) {
            // already processed
            if st.edge[i].to_virt.is_some() {
                prev = Some(i);
                continue;
            }

            // edges involving sub-clusters of g
            if is_cluster_edge(st, i) {
                // following is new cluster multi-edge code
                if mergeable(st, prev, i) {
                    let p = prev.expect("mergeable(prev, …) true");
                    if let Some(pv) = st.edge[p].to_virt {
                        merge_chain(st, gi, i, pv, false);
                        other_edge(st, i);
                    } else if st.node[st.edge[i].tail].rank == st.node[st.edge[i].head].rank {
                        // ED_to_virt(prev) is non-NULL on every reachable
                        // path here (prev was chained or merged); the None
                        // arm is the unreachable-guard translation
                        merge_oneway(ctx, st, i, p);
                        other_edge(st, i);
                    }
                    // else is an intra-cluster edge
                    continue;
                }
                interclrep(ctx, st, gi, i)?;
                prev = Some(i);
                continue;
            }
            // merge multi-edges
            if let Some(p) = prev {
                if st.edge[i].tail == st.edge[p].tail && st.edge[i].head == st.edge[p].head {
                    if st.node[st.edge[i].tail].rank == st.node[st.edge[i].head].rank {
                        merge_oneway(ctx, st, i, p);
                        other_edge(st, i);
                        continue;
                    }
                    if st.edge[i].label.is_none()
                        && st.edge[p].label.is_none()
                        && ports_eq(st, i, p)
                    {
                        if ctx.concentrate {
                            st.edge[i].edge_type = IGNORED;
                        } else {
                            if let Some(pv) = st.edge[p].to_virt {
                                merge_chain(st, gi, i, pv, true);
                            }
                            other_edge(st, i);
                        }
                        continue;
                    }
                    // parallel edges with different labels fall through here
                }
            }

            // self edges
            if st.edge[i].tail == st.edge[i].head {
                other_edge(st, i);
                prev = Some(i);
                continue;
            }

            let t = uf_find(st, st.edge[i].tail);
            let h = uf_find(st, st.edge[i].head);

            // non-leader leaf nodes
            if st.edge[i].tail != t || st.edge[i].head != h {
                // FIX need to merge stuff
                continue;
            }

            // flat edges
            if st.node[st.edge[i].tail].rank == st.node[st.edge[i].head].rank {
                flat_edge(st, gi, i);
                prev = Some(i);
                continue;
            }

            if st.node[st.edge[i].head].rank > st.node[st.edge[i].tail].rank {
                // forward edges
                let (tail, head) = (st.edge[i].tail, st.edge[i].head);
                make_chain(ctx, st, gi, tail, head, i)?;
                prev = Some(i);
                continue;
            } else {
                // backward edges
                let (tail, head) = (st.edge[i].tail, st.edge[i].head);
                let mut opp: Option<EdgeIx> = None;
                for &o in walk.out_of(head) {
                    // C (class2.c:279-281): proceed only on the true reverse
                    // shadow — aghead(opp) == agtail(e) — and not on a
                    // self-loop or an IGNORED edge; everything else skips.
                    let skip = g.edges[o].head != tail
                        || g.edges[o].head == head
                        || st.edge[o].edge_type == IGNORED;
                    if skip {
                        continue;
                    }
                    // shadows a forward edge
                    if st.edge[o].to_virt.is_none() {
                        let (otail, ohead) = (g.edges[o].tail, g.edges[o].head);
                        make_chain(ctx, st, gi, otail, ohead, o)?;
                    }
                    if st.edge[i].label.is_none()
                        && st.edge[o].label.is_none()
                        && ports_eq(st, i, o)
                    {
                        if ctx.concentrate {
                            st.edge[i].edge_type = IGNORED;
                            st.edge[o].conc_opp_flag = true;
                        } else {
                            // see above.  this is getting out of hand
                            other_edge(st, i);
                            if let Some(ov) = st.edge[o].to_virt {
                                merge_chain(st, gi, i, ov, true);
                            }
                        }
                        opp = Some(o);
                        break;
                    }
                }
                if opp.is_some() {
                    continue;
                }
                make_chain(ctx, st, gi, head, tail, i)?;
                prev = Some(i);
            }
        }
    }
    // since decompose() is not called on subgraphs
    if gi != state::DOT_ROOT {
        // class2.c:288-292: C frees the list, allocates ONE slot and stores
        // GD_nlist(g) in it — but never touches GD_comp(g).size (only
        // expand_cluster's `GD_comp(subg).size = 1`, cluster.c:283, promotes
        // the seed).  So `comp` stays empty here and the size-driven comp
        // loops (acyclic.c:62, rank.c:87/:460) see ZERO components; the head
        // rides `comp_head` until then.
        st.graph_mut(gi).comp.clear();
        st.graph_mut(gi).comp_head = st.graph(gi).nlist;
    }
    Ok(())
}

/// The `agfstnode`/`agfstout` walk over the graph at `path` (edge.c:381-396):
/// the subgraph's nodes in creation order, each with its out-edges as root
/// arena indices sorted by `(head AGSEQ, edge AGSEQ)`.  C re-walks the dict
/// for each loop; the port builds this table once per `class2` call and
/// walks it — the same order.
struct Walk {
    nodes: Vec<VNodeId>,
    /// per node-arena index, the tail's out-edges in walk order
    out: Vec<Vec<usize>>,
}

impl Walk {
    fn build(g: &Graph, path: &[usize]) -> Walk {
        let node_len = g.iter_nodes().count();
        // T9-C F4: the root-edge identity table as a sorted pair index (the
        // C1 `PairIndex` shape, state.rs) — the `identity.iter().find` this
        // replaces scanned the whole root list per sub edge, O(E_sub ×
        // E_root), 6.4% of wideflat-m.  Entries ascend by root position
        // inside a `(tail, head)` band, so the band walk finds the same
        // first match the linear scan did; `(tail, head, key)` is unique in
        // the root list (model.rs's add_edge never installs a duplicate).
        let mut identity: Vec<(u32, u32, u32)> = g
            .edges
            .iter()
            .enumerate()
            .map(|(i, e)| (e.tail as u32, e.head as u32, i as u32))
            .collect();
        identity.sort_unstable();
        let sub = g.subgraph(path);
        let nodes: Vec<VNodeId> = (0..node_len)
            .filter(|id| sub.nodes.contains_key(&g.node_key(*id)))
            .collect();
        let mut out = vec![Vec::new(); node_len];
        for e in &sub.edges {
            let pair = (e.tail as u32, e.head as u32);
            let lo = identity.partition_point(|&(t, h, _)| (t, h) < pair);
            let hi = identity.partition_point(|&(t, h, _)| (t, h) <= pair);
            if let Some(&(_, _, i)) = identity[lo..hi]
                .iter()
                .find(|&&(_, _, i)| g.edges[i as usize].key == e.key)
            {
                out[e.tail].push(i as usize);
            }
        }
        for list in out.iter_mut() {
            list.sort_by_key(|&i| (g.edges[i].head, i));
        }
        Walk { nodes, out }
    }

    /// Every edge, in walk order.
    fn edges(&self) -> impl Iterator<Item = usize> + '_ {
        self.out.iter().flatten().copied()
    }

    /// One tail's `agfstout` slice.
    fn out_of(&self, tail: VNodeId) -> &[usize] {
        &self.out[tail]
    }
}

