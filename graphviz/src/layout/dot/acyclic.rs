//! `acyclic.c` (70 lines) — break cycles in a directed graph by depth-first
use crate::layout::LayoutCtx;
use crate::layout::dot::state::{
    DotState, EdgeIx, GraphIx, VNodeId, delete_fast_edge, find_fast_edge, merge_oneway,
    virtual_edge,
};
pub(crate) fn reverse_edge(ctx: &mut LayoutCtx, st: &mut DotState, e: EdgeIx) {
    let (head, tail) = (st.edge[e].head, st.edge[e].tail);
    delete_fast_edge(st, e);
    if let Some(f) = find_fast_edge(st, head, tail) {
        merge_oneway(ctx, st, e, f);
    } else {
        virtual_edge(st, head, tail, Some(e));
    }
}
fn dfs(ctx: &mut LayoutCtx, st: &mut DotState, n: VNodeId) {
    if st.node[n].mark != 0 {
        return;
    }
    st.node[n].mark = 1;
    st.node[n].onstack = true;
    let mut i = 0usize;
    while i < st.node[n].out.len() {
        let e = st.node[n].out[i];
        let w = st.edge[e].head;
        if st.node[w].onstack {
            reverse_edge(ctx, st, e);
        } else {
            if st.node[w].mark == 0 {
                dfs(ctx, st, w);
            }
            i += 1;
        }
    }
    st.node[n].onstack = false;
}
pub fn acyclic(ctx: &mut LayoutCtx, st: &mut DotState, g: GraphIx) {
    for c in 0..st.graph(g).comp.len() {
        let head = st.graph(g).comp[c].expect(
            "GD_comp(g).list[c] — a NULL head would make C skip the component loops silently \
             (acyclic.c:62); None is unreachable here",
        );
        st.graph_mut(g).nlist = Some(head);
        let mut n = Some(head);
        while let Some(v) = n {
            st.node[v].mark = 0;
            n = st.node[v].next;
        }
        let mut n = Some(head);
        while let Some(v) = n {
            dfs(ctx, st, v);
            n = st.node[v].next;
        }
    }
}
