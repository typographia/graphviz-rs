//! `decomp.c` (130 lines) — the connected components of the fast graph.
use crate::cgraph::model::Graph;
use crate::layout::LayoutCtx;
use crate::layout::dot::state::{DotState, EdgeIx, GraphIx, VNodeId, uf_find};
fn next_cmark(st: &mut DotState) -> usize {
    let mark = st.comp_mark.wrapping_add(1);
    let mark = if mark == 0 { 1 } else { mark };
    st.comp_mark = mark;
    mark
}
fn begin_component(st: &mut DotState, g: GraphIx) {
    st.graph_mut(g).nlist = None;
    st.last_node = None;
}
fn add_to_component(st: &mut DotState, g: GraphIx, n: VNodeId) {
    st.node[n].mark = st.comp_mark;
    match st.last_node {
        Some(last) => {
            st.node[n].prev = Some(last);
            st.node[last].next = Some(n);
        }
        None => {
            st.node[n].prev = None;
            st.graph_mut(g).nlist = Some(n);
        }
    }
    st.last_node = Some(n);
    st.node[n].next = None;
}
fn end_component(st: &mut DotState, g: GraphIx) {
    let head = st.graph(g).nlist;
    st.graph_mut(g)
        .comp
        .push(Some(head.expect("component head")));
}
fn push(st: &mut DotState, stk: &mut Vec<VNodeId>, np: VNodeId) {
    st.node[np].mark = st.comp_mark.wrapping_add(1);
    stk.push(np);
}
fn pop(stk: &mut Vec<VNodeId>) -> Option<VNodeId> {
    stk.pop()
}
fn search_component(st: &mut DotState, g: GraphIx, start: VNodeId) {
    let mut stk: Vec<VNodeId> = Vec::new();
    push(st, &mut stk, start);
    while let Some(n) = pop(&mut stk) {
        if st.node[n].mark == st.comp_mark {
            continue;
        }
        add_to_component(st, g, n);
        let lists: [Vec<EdgeIx>; 4] = [
            st.node[n].flat_in.clone(),
            st.node[n].flat_out.clone(),
            st.node[n].inn.clone(),
            st.node[n].out.clone(),
        ];
        for list in &lists {
            if list.is_empty() {
                continue;
            }
            for i in (0..list.len()).rev() {
                let e = list[i];
                let mut other = st.edge[e].head;
                if other == n {
                    other = st.edge[e].tail;
                }
                if st.node[other].mark != st.comp_mark && uf_find(st, other) == other {
                    push(st, &mut stk, other);
                }
            }
        }
    }
}
pub fn decompose(_ctx: &mut LayoutCtx, g: &Graph, st: &mut DotState, gi: GraphIx, pass: i32) {
    next_cmark(st);
    st.graph_mut(gi).comp.clear();
    let path = st.graph(gi).path.clone();
    let nodes: Vec<VNodeId> = {
        let sub = g.subgraph(&path);
        (0..g.iter_nodes().count()).filter_collect(|id| sub.nodes.contains_key(&g.node_key(*id)))
    };
    for n in nodes {
        let mut v = n;
        if pass > 0 {
            if let Some(subg) = st.node[v].clust {
                let r = st.node[v].rank.max(0) as usize;
                v = st.graph(subg).rankleader[r].expect("GD_rankleader[ND_rank(v)]");
            } else if uf_find(st, v) != v {
                continue;
            }
        } else if uf_find(st, v) != v {
            continue;
        }
        if st.node[v].mark != st.comp_mark {
            begin_component(st, gi);
            search_component(st, gi, v);
            end_component(st, gi);
        }
    }
}
use crate::common::iter::IteratorExt as _;
