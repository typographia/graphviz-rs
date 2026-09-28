//! `class1.c` (101 lines) — classify edges for the rank assignment phase,
//! creating the fast graph's temporary edges.
//!
//! WIRED at T3: the caller is `dot1_rank` (rank.c:513), reached through
//! `dot_rank` at dotinit.c:306 (see `super::rank`'s module docs).  `class1`
//! runs per ranked graph — the root, or a cluster via `collapse_cluster`'s
//! recursive `dot1_rank(subg)` — so it takes the graph index and walks that
//! graph's members and edge images (`agfstnode(g)`/`agfstout(g, n)`).

use crate::cgraph::model::Graph;
use crate::layout::dot::cluster;
use crate::layout::dot::dotinit::nonconstraint_edge;
use crate::layout::dot::state::{
    self, find_fast_edge, make_aux_edge, merge_oneway, uf_find, virtual_edge, virtual_node,
    DotState, EdgeIx, GraphIx, VNodeId, CL_BACK, SLACKNODE,
};
use crate::layout::LayoutCtx;

/// `interclust1` (class1.c:33-62): a slack node per inter-cluster edge,
/// pulling the endpoints' cluster leaders together with auxiliary edges.
fn interclust1(
    ctx: &mut LayoutCtx,
    st: &mut DotState,
    g: GraphIx,
    t: VNodeId,
    h: VNodeId,
    e: EdgeIx,
) {
    // `ND_rank(agtail(e)) - ND_rank(GD_leader(ND_clust(agtail(e))))` when the
    // endpoint is clustered, else 0
    let tail_clust = st.node[t].clust;
    let head_clust = st.node[h].clust;
    let t_rank = match tail_clust {
        Some(ct) => st.node[t].rank - st.node[st.graph(ct).leader.expect("cluster leader")].rank,
        None => 0,
    };
    let h_rank = match head_clust {
        Some(ch) => st.node[h].rank - st.node[st.graph(ch).leader.expect("cluster leader")].rank,
        None => 0,
    };
    let offset = st.edge[e].minlen + t_rank - h_rank;
    let (t_len, h_len) = if offset > 0 {
        (0, offset)
    } else {
        (-offset, 0)
    };

    let v = virtual_node(st, g);
    st.node[v].node_type = SLACKNODE;
    let t0 = uf_find(st, t);
    let h0 = uf_find(st, h);
    let weight = st.edge[e].weight;
    let rt = make_aux_edge(ctx, st, v, t0, t_len as f64, CL_BACK * weight);
    let rh = make_aux_edge(ctx, st, v, h0, h_len as f64, weight);
    st.edge[rt].to_orig = Some(e);
    st.edge[rh].to_orig = Some(e);
}

/// `class1` (class1.c:63-100): mark the clusters, then classify every edge
/// of `gi` in `agfstnode`/`agfstout` order.
pub fn class1(ctx: &mut LayoutCtx, g: &mut Graph, st: &mut DotState, gi: GraphIx) {
    cluster::mark_clusters(ctx, g, st, gi);
    // The `agfstnode(g)`/`agfstout(g, n)` walk: per member tail in creation
    // order, that graph's installed out-edge images in `(head AGSEQ, edge
    // AGSEQ)` order, mapped to the root arena indices.
    let tails = state::members_of(st, g, gi);
    let edges: Vec<(VNodeId, EdgeIx)> = tails
        .iter()
        .flat_map(|&t| state::graph_out_edges(st, g, gi, t).into_iter().map(move |e| (t, e)))
        .collect();
    for (tail, i) in edges {
        // skip edges already processed
        if st.edge[i].to_virt.is_some() {
            continue;
        }
        // skip edges that we want to ignore in this phase
        if nonconstraint_edge(g, i) {
            continue;
        }
        let t = uf_find(st, st.edge[i].tail);
        let h = uf_find(st, st.edge[i].head);

        // skip self, flat, and intra-cluster edges
        if t == h {
            continue;
        }

        // inter-cluster edges require special treatment
        if st.node[t].clust.is_some() || st.node[h].clust.is_some() {
            interclust1(ctx, st, gi, tail, st.edge[i].head, i);
            continue;
        }

        if let Some(rep) = find_fast_edge(st, t, h) {
            merge_oneway(ctx, st, i, rep);
        } else {
            virtual_edge(st, t, h, Some(i));
        }
    }
}
