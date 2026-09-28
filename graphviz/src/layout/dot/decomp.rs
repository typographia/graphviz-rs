//! `decomp.c` (130 lines) — the connected components of the fast graph.
//! The search runs over the temporary edges and ignores non-root nodes; the
//! component heads are appended to `GD_comp` in the order the walk finds
//! them.
//!
//! WIRED at T3: the callers are `dot1_rank` (rank.c:515/:519, with
//! `pass = 0`), reached through `dot_rank` at dotinit.c:306; `mincross`'s
//! `decompose(g, 1)` (T4) is the next one.

use crate::cgraph::model::Graph;
use crate::layout::dot::state::{uf_find, DotState, EdgeIx, GraphIx, VNodeId};
use crate::layout::LayoutCtx;

/// C `static size_t Cmark` (decomp.c:29) — the mark generation.  A
/// [`DotState`] field instead of a process global; C wraps it at zero
/// (`if (++Cmark == 0) Cmark = 1`, decomp.c:114-115).
fn next_cmark(st: &mut DotState) -> usize {
    let mark = st.comp_mark.wrapping_add(1);
    let mark = if mark == 0 { 1 } else { mark };
    st.comp_mark = mark;
    mark
}

/// `begin_component` (decomp.c:32-35): `Last_node = GD_nlist(g) = NULL`.
fn begin_component(st: &mut DotState, g: GraphIx) {
    st.graph_mut(g).nlist = None;
    st.last_node = None;
}

/// `add_to_component` (decomp.c:38-50): append to the list via
/// `ND_prev`/`ND_next`; `GD_nlist` takes the first.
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

/// `end_component` (decomp.c:53-59): append `GD_nlist` to `GD_comp`.  C
/// stores the head pointer verbatim — a NULL head would make C skip the
/// component loops silently (acyclic.c:62), not crash.  The expect is the
/// unreachable-guard translation.
fn end_component(st: &mut DotState, g: GraphIx) {
    let head = st.graph(g).nlist;
    st.graph_mut(g).comp.push(Some(head.expect("component head")));
}

/// `push` (decomp.c:63-66): mark `Cmark + 1` ("on the stack") and push.
fn push(st: &mut DotState, stk: &mut Vec<VNodeId>, np: VNodeId) {
    st.node[np].mark = st.comp_mark.wrapping_add(1);
    stk.push(np);
}

/// `pop` (decomp.c:68-75): `NULL` when the stack is empty, else
/// `LIST_POP_BACK` — [`Vec::pop`] is that exactly.
fn pop(stk: &mut Vec<VNodeId>) -> Option<VNodeId> {
    stk.pop()
}

/// `search_component` (decomp.c:85-106): iterative dfs.  C scans the four
/// edge lists of each node — `ND_flat_in, ND_flat_out, ND_in, ND_out` — each
/// **last index first**, to keep the recursive version's node order.  The
/// lists are snapshotted per node: nothing in the loop adds or removes fast
/// edges (only marks and UF links move).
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

/// `decompose` (decomp.c:108-130).
pub fn decompose(_ctx: &mut LayoutCtx, g: &Graph, st: &mut DotState, gi: GraphIx, pass: i32) {
    next_cmark(st);
    st.graph_mut(gi).comp.clear(); // GD_comp(g).size = 0
    let path = st.graph(gi).path.clone();
    let nodes: Vec<VNodeId> = {
        let sub = g.subgraph(&path);
        (0..g.iter_nodes().count())
            .filter(|id| sub.nodes.contains_key(&g.node(*id).name))
            .collect()
    };
    for n in nodes {
        let mut v = n;
        // C: `if (pass > 0 && (subg = ND_clust(v))) v = GD_rankleader(...);
        // else if (v != UF_find(v)) continue;` — the UF filter is the *else*
        // arm, so a pass>0 clustered node skips it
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
