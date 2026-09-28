//! `acyclic.c` (70 lines) — break cycles in a directed graph by depth-first
//! search over the fast graph.
//!
//! WIRED at T3: the caller is `dot1_rank` (rank.c:514), reached through
//! `dot_rank` at dotinit.c:306 (see `super::rank`'s module docs).

use crate::layout::dot::state::{
    delete_fast_edge, find_fast_edge, merge_oneway, virtual_edge, DotState, EdgeIx, GraphIx,
    VNodeId,
};
use crate::layout::LayoutCtx;

/// `reverse_edge` (acyclic.c:22-31): delete the fast edge and re-create it
/// backwards — merging into an existing reverse edge when one is there.
/// Shared with rank.c's `minmax_edges`/`minmax_edges2` callers
/// (acyclic.c's own `reverse_edge` is what those sites call).
pub(crate) fn reverse_edge(ctx: &mut LayoutCtx, st: &mut DotState, e: EdgeIx) {
    let (head, tail) = (st.edge[e].head, st.edge[e].tail);
    delete_fast_edge(st, e);
    if let Some(f) = find_fast_edge(st, head, tail) {
        merge_oneway(ctx, st, e, f);
    } else {
        virtual_edge(st, head, tail, Some(e));
    }
}

/// `dfs` (acyclic.c:34-55).  C recurses here; the port keeps the recursion —
/// a deep chain recurses one frame per node (C burns the same stack), which
/// is the fuzz checklist's depth watch-item, not a correctness risk.
fn dfs(ctx: &mut LayoutCtx, st: &mut DotState, n: VNodeId) {
    if st.node[n].mark != 0 {
        return;
    }
    st.node[n].mark = 1; // ND_mark(n) = true
    st.node[n].onstack = true;
    // `for (i = 0; (e = ND_out(n).list[i]); i++)` with the `i--` retry:
    // `reverse_edge` removes `e` from this very list, and `zapinlist`
    // (fastgr.c:103-114) fills the hole with the last member — so the same
    // slot must be revisited.  Not advancing `i` on the reverse branch is
    // that retry; when `e` was last, the list shrank past `i` and the walk
    // ends, exactly like C's NULL sentinel.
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

/// `acyclic` (acyclic.c:58-69): per component, clear the marks, then dfs
/// every node in `GD_nlist` order.
pub fn acyclic(ctx: &mut LayoutCtx, st: &mut DotState, g: GraphIx) {
    for c in 0..st.graph(g).comp.len() {
        let head = st.graph(g).comp[c].expect(
            "GD_comp(g).list[c] — a NULL head would make C skip the component loops silently \
             (acyclic.c:62); None is unreachable here",
        );
        st.graph_mut(g).nlist = Some(head);
        // walk GD_nlist via ND_next, clearing ND_mark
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
