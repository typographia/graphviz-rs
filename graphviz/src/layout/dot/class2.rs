//! `class2.c` (294 lines) — classify edges for mincross/nodepos/splines,
#![allow(
    dead_code,
    reason = "module transcribed from C; unwired shapes kept for parity"
)]
use crate::cgraph::model::Graph;
use crate::layout::LayoutCtx;
use crate::layout::dot::cluster;
use crate::layout::dot::state::{
    self, CLUSTER, DotState, EdgeIx, GraphIx, IGNORED, VIRTUAL, VNodeId, find_fast_edge, flat_edge,
    merge_oneway, other_edge, ports_eq, uf_find, virtual_edge, virtual_node,
};
use std::borrow::Cow;
const ORDINARY: usize = 0;
const SINGLETON: usize = 1;
const VIRTUALNODE: usize = 2;
const WEIGHT_TABLE: [[i32; 3]; 3] = [[1, 1, 1], [1, 2, 2], [1, 2, 4]];
fn endpoint_class(st: &DotState, n: VNodeId) -> usize {
    if st.node[n].node_type == VIRTUAL {
        return VIRTUALNODE;
    }
    if st.node[n].weight_class <= 1 {
        return SINGLETON;
    }
    ORDINARY
}
fn virtual_weight(
    _ctx: &mut LayoutCtx,
    st: &mut DotState,
    e: EdgeIx,
) -> Result<(), crate::layout::LayoutFailure> {
    let t = WEIGHT_TABLE[endpoint_class(st, st.edge[e].tail)][endpoint_class(st, st.edge[e].head)];
    let weight = st.edge[e].weight;
    if i32::MAX / t < weight {
        return Err(crate::layout::LayoutFailure::Aborted {
            message: Cow::Borrowed("overflow when calculating virtual weight of edge\n"),
            anchor: "mincross.c:1726",
        });
    }
    st.edge[e].weight = weight * t;
    Ok(())
}
fn label_vnode(st: &mut DotState, g: GraphIx, orig: EdgeIx) -> VNodeId {
    let dimen = st.edge[orig].label.as_ref().map(|l| l.dimen);
    let v = virtual_node(st, g);
    st.node[v].label = st.edge[orig].label.clone();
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
fn incr_width(st: &mut DotState, g: GraphIx, v: VNodeId) {
    let width = (st.graph(g).nodesep / 2) as f64;
    st.node[v].lw += width;
    st.node[v].rw += width;
}
fn plain_vnode(st: &mut DotState, g: GraphIx) -> VNodeId {
    let v = virtual_node(st, g);
    incr_width(st, g, v);
    v
}
fn leader_of(st: &mut DotState, v: VNodeId) -> VNodeId {
    if st.node[v].ranktype != CLUSTER {
        uf_find(st, v)
    } else {
        let clust = st.node[v].clust.expect("ND_clust of a CLUSTER node");
        st.graph(clust).rankleader[st.node[v].rank.max(0) as usize]
            .expect("GD_rankleader[ND_rank(v)]")
    }
}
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
fn interclrep(
    ctx: &mut LayoutCtx,
    st: &mut DotState,
    g: GraphIx,
    e: EdgeIx,
) -> Result<(), crate::layout::LayoutFailure> {
    let mut t = leader_of(st, st.edge[e].tail);
    let mut h = leader_of(st, st.edge[e].head);
    if st.node[t].rank > st.node[h].rank {
        std::mem::swap(&mut t, &mut h);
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
        let mut ve = st.edge[e].to_virt;
        while let Some(v) = ve {
            if st.node[st.edge[v].head].rank > st.node[h].rank {
                break;
            }
            st.edge[v].edge_type = crate::layout::dot::state::CLUSTER_EDGE;
            ve = st.node[st.edge[v].head].out.first().copied();
        }
    }
    Ok(())
}
fn is_cluster_edge(st: &DotState, e: EdgeIx) -> bool {
    st.node[st.edge[e].tail].ranktype == CLUSTER || st.node[st.edge[e].head].ranktype == CLUSTER
}
pub(crate) fn merge_chain(st: &mut DotState, g: GraphIx, e: EdgeIx, f: EdgeIx, update_count: bool) {
    let lastrank = st.node[st.edge[e].tail]
        .rank
        .max(st.node[st.edge[e].head].rank);
    debug_assert!(
        st.edge[e].to_virt.is_none(),
        "ED_to_virt(e) == NULL (class2.c:134)"
    );
    st.edge[e].to_virt = Some(f);
    let mut rep = Some(f);
    while let Some(r) = rep {
        if update_count {
            st.edge[r].count += st.edge[e].count;
        }
        st.edge[r].xpenalty += st.edge[e].xpenalty;
        st.edge[r].weight = st.edge[r].weight.wrapping_add(st.edge[e].weight);
        if st.node[st.edge[r].head].rank == lastrank {
            break;
        }
        incr_width(st, g, st.edge[r].head);
        rep = st.node[st.edge[r].head].out.first().copied();
    }
}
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
pub fn class2(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    gi: GraphIx,
) -> Result<(), crate::layout::LayoutFailure> {
    let path = st.graph(gi).path.clone();
    st.graph_mut(gi).nlist = None;
    cluster::mark_clusters(ctx, g, st, gi);
    for c in st.graph(gi).clusters.clone() {
        cluster::build_skeleton(ctx, g, st, gi, c);
    }
    let walk = Walk::build(g, &path);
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
            if st.edge[i].to_virt.is_some() {
                prev = Some(i);
                continue;
            }
            if is_cluster_edge(st, i) {
                if mergeable(st, prev, i) {
                    let p = prev.expect("mergeable(prev, …) true");
                    if let Some(pv) = st.edge[p].to_virt {
                        merge_chain(st, gi, i, pv, false);
                        other_edge(st, i);
                    } else if st.node[st.edge[i].tail].rank == st.node[st.edge[i].head].rank {
                        merge_oneway(ctx, st, i, p);
                        other_edge(st, i);
                    }
                    continue;
                }
                interclrep(ctx, st, gi, i)?;
                prev = Some(i);
                continue;
            }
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
                }
            }
            if st.edge[i].tail == st.edge[i].head {
                other_edge(st, i);
                prev = Some(i);
                continue;
            }
            let t = uf_find(st, st.edge[i].tail);
            let h = uf_find(st, st.edge[i].head);
            if st.edge[i].tail != t || st.edge[i].head != h {
                continue;
            }
            if st.node[st.edge[i].tail].rank == st.node[st.edge[i].head].rank {
                flat_edge(st, gi, i);
                prev = Some(i);
                continue;
            }
            if st.node[st.edge[i].head].rank > st.node[st.edge[i].tail].rank {
                let (tail, head) = (st.edge[i].tail, st.edge[i].head);
                make_chain(ctx, st, gi, tail, head, i)?;
                prev = Some(i);
                continue;
            } else {
                let (tail, head) = (st.edge[i].tail, st.edge[i].head);
                let mut opp: Option<EdgeIx> = None;
                for &o in walk.out_of(head) {
                    let skip = g.edges[o].head != tail
                        || g.edges[o].head == head
                        || st.edge[o].edge_type == IGNORED;
                    if skip {
                        continue;
                    }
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
    if gi != state::DOT_ROOT {
        st.graph_mut(gi).comp.clear();
        st.graph_mut(gi).comp_head = st.graph(gi).nlist;
    }
    Ok(())
}
struct Walk {
    nodes: Vec<VNodeId>,
    out: Vec<Vec<usize>>,
}
impl Walk {
    fn build(g: &Graph, path: &[usize]) -> Walk {
        let node_len = g.iter_nodes().count();
        let mut identity: Vec<(u32, u32, u32)> = g
            .edges
            .iter()
            .enumerate()
            .map_collect(|(i, e)| (e.tail as u32, e.head as u32, i as u32));
        crate::common::sort::sort(&mut identity);
        let sub = g.subgraph(path);
        let nodes: Vec<VNodeId> =
            (0..node_len).filter_collect(|id| sub.nodes.contains_key(&g.node_key(*id)));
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
            crate::common::sort::sort_by_key(&mut *list, &mut |&i| (g.edges[i].head, i));
        }
        Walk { nodes, out }
    }
    fn edges(&self) -> impl Iterator<Item = usize> + '_ {
        self.out.iter().flatten().copied()
    }
    fn out_of(&self, tail: VNodeId) -> &[usize] {
        &self.out[tail]
    }
}
use crate::common::iter::IteratorExt as _;
