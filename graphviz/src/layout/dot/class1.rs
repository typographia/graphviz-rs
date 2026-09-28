//! `class1.c` (101 lines) — classify edges for the rank assignment phase,
//! creating the fast graph's temporary edges.
//!
//! UNWIRED at T2: the only caller is `dot1_rank` (rank.c:513) — T3's file
//! (controller wiring truth: class1 is called FROM rank.c).
//! TODO(T3): wire `class1` at dot1_rank (right after `collapse_sets`).

// The phase entry points are complete but UNWIRED at T2 (module docs): the
// dead-code analysis cannot see the T3/T4 callers, so the module opts out.
#![allow(dead_code)]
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

/// `class1` (class1.c:63-100): mark the clusters, then classify every
/// root edge in `agfstnode`/`agfstout` order.
pub fn class1(ctx: &mut LayoutCtx, g: &mut Graph, st: &mut DotState) {
    let root = state::DOT_ROOT;
    cluster::mark_clusters(ctx, g, st, root);
    let edges = model_edges_in_walk_order(g);
    for i in edges {
        // skip edges already processed
        if st.edge[i].to_virt.is_some() {
            continue;
        }
        // skip edges that we want to ignore in this phase
        if nonconstraint_edge(g, i) {
            continue;
        }
        let t = uf_find(st, g.edges[i].tail);
        let h = uf_find(st, g.edges[i].head);

        // skip self, flat, and intra-cluster edges
        if t == h {
            continue;
        }

        // inter-cluster edges require special treatment
        if st.node[t].clust.is_some() || st.node[h].clust.is_some() {
            let (tail, head) = (g.edges[i].tail, g.edges[i].head);
            interclust1(ctx, st, root, tail, head, i);
            continue;
        }

        if let Some(rep) = find_fast_edge(st, t, h) {
            merge_oneway(ctx, st, i, rep);
        } else {
            virtual_edge(st, t, h, Some(i));
        }
    }
}

/// The `agfstnode`/`agfstout` walk order over the root's edges: per tail in
/// creation order, out-edges by `(head AGSEQ, edge AGSEQ)` (edge.c:381-396).
pub fn model_edges_in_walk_order(g: &Graph) -> Vec<EdgeIx> {
    let n = g.iter_nodes().count();
    let mut out = Vec::new();
    for tail in 0..n {
        let mut list: Vec<EdgeIx> = (0..g.edges.len()).filter(|&i| g.edges[i].tail == tail).collect();
        list.sort_by_key(|&i| (g.edges[i].head, i));
        out.extend(list);
    }
    out
}
