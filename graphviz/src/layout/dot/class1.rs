//! `class1.c` (101 lines) — classify edges for the rank assignment phase,
use crate::cgraph::model::Graph;
use crate::layout::LayoutCtx;
use crate::layout::dot::cluster;
use crate::layout::dot::dotinit::nonconstraint_edge;
use crate::layout::dot::state::{
    self, CL_BACK, DotState, EdgeIx, GraphIx, SLACKNODE, VNodeId, find_fast_edge, make_aux_edge,
    merge_oneway, uf_find, virtual_edge, virtual_node,
};
fn interclust1(
    ctx: &mut LayoutCtx,
    st: &mut DotState,
    g: GraphIx,
    t: VNodeId,
    h: VNodeId,
    e: EdgeIx,
) {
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
pub fn class1(ctx: &mut LayoutCtx, g: &mut Graph, st: &mut DotState, gi: GraphIx) {
    cluster::mark_clusters(ctx, g, st, gi);
    let tails = state::members_of(st, g, gi);
    let edges: Vec<(VNodeId, EdgeIx)> = tails
        .iter()
        .flat_map(|&t| {
            state::graph_out_edges(st, g, gi, t)
                .into_iter()
                .map(move |e| (t, e))
        })
        .collect();
    for (tail, i) in edges {
        if st.edge[i].to_virt.is_some() {
            continue;
        }
        if nonconstraint_edge(g, i) {
            continue;
        }
        let t = uf_find(st, st.edge[i].tail);
        let h = uf_find(st, st.edge[i].head);
        if t == h {
            continue;
        }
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
