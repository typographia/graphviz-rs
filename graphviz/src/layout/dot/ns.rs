//! `lib/common/ns.c` (1414 lines) — the network simplex that ranks a DAG,
use crate::cgraph::model::{AttrCat, Graph};
use crate::layout::dot::state::{DotState, EdgeIx, GraphIx, NORMAL, VNodeId};
use crate::layout::{DiagLevel, LayoutCtx, LayoutFailure};
use std::borrow::Cow;
fn length(st: &DotState, e: EdgeIx) -> i32 {
    st.node[st.edge[e].head]
        .rank
        .wrapping_sub(st.node[st.edge[e].tail].rank)
}
fn slack(st: &DotState, e: EdgeIx) -> i32 {
    length(st, e).wrapping_sub(st.edge[e].minlen)
}
fn seq(a: i32, b: i32, c: i32) -> bool {
    a <= b && b <= c
}
fn tree_edge(st: &DotState, e: EdgeIx) -> bool {
    st.edge[e].tree_index >= 0
}
const SEARCHSIZE: i32 = 30;
#[derive(Clone, Copy)]
struct DfsState {
    v: VNodeId,
    par: EdgeIx,
    lim: i32,
    tree_out_i: u32,
    tree_in_i: u32,
}
#[derive(Default)]
struct NsNode {
    tree_out: Vec<EdgeIx>,
    tree_in: Vec<EdgeIx>,
    par: Option<EdgeIx>,
    low: i32,
    lim: i32,
}
// `scratch` reuses one DFS stack for enter_edge/rerank across simplex pivots;
// these scans dominate runtime on large graphs, so avoid a fresh Vec per call.
pub struct NetworkSimplex {
    pub g: GraphIx,
    tree_edge: Vec<EdgeIx>,
    s_i: usize,
    n_edges: usize,
    n_nodes: usize,
    search_size: i32,
    stack: Vec<DfsState>,
    nodes: Vec<NsNode>,
    scratch: Vec<VNodeId>,
}
fn add_tree_edge(
    ctx: &mut LayoutCtx,
    st: &mut DotState,
    ns: &mut NetworkSimplex,
    e: EdgeIx,
) -> i32 {
    if tree_edge(st, e) {
        ctx.diagnostics
            .record(DiagLevel::Err, "add_tree_edge: missing tree edge\n");
        return -1;
    }
    debug_assert!(ns.tree_edge.len() <= i32::MAX as usize, "ns.c:63");
    st.edge[e].tree_index = ns.tree_edge.len() as i32;
    ns.tree_edge.push(e);
    let mut n = st.edge[e].tail;
    st.node[n].mark = 1;
    ns.nodes[n].tree_out.push(e);
    if st.node[n].out.len() < ns.nodes[n].tree_out.len() {
        ctx.diagnostics
            .record(DiagLevel::Err, "add_tree_edge: empty outedge list\n");
        return -1;
    }
    n = st.edge[e].head;
    st.node[n].mark = 1;
    ns.nodes[n].tree_in.push(e);
    if st.node[n].inn.len() < ns.nodes[n].tree_in.len() {
        ctx.diagnostics
            .record(DiagLevel::Err, "add_tree_edge: empty inedge list\n");
        return -1;
    }
    0
}
fn invalidate_path(
    ctx: &mut LayoutCtx,
    st: &DotState,
    nodes: &mut [NsNode],
    lca: VNodeId,
    to_node: VNodeId,
) {
    let mut to_node = to_node;
    loop {
        if nodes[to_node].low == -1 {
            break;
        }
        nodes[to_node].low = -1;
        let par = nodes[to_node].par;
        let Some(e) = par else {
            break;
        };
        if nodes[to_node].lim >= nodes[lca].lim {
            if to_node != lca {
                ctx.diagnostics
                    .record(DiagLevel::Err, "invalidate_path: skipped over LCA\n");
            }
            break;
        }
        to_node = if nodes[st.edge[e].tail].lim > nodes[st.edge[e].head].lim {
            st.edge[e].tail
        } else {
            st.edge[e].head
        };
    }
}
fn exchange_tree_edges(st: &mut DotState, ns: &mut NetworkSimplex, e: EdgeIx, f: EdgeIx) {
    st.edge[f].tree_index = st.edge[e].tree_index;
    debug_assert!(st.edge[e].tree_index >= 0, "ns.c:117");
    ns.tree_edge[st.edge[e].tree_index as usize] = f;
    st.edge[e].tree_index = -1;
    let mut n = st.edge[e].tail;
    let i = ns.nodes[n].tree_out.len() - 1;
    let mut j = 0;
    while j <= i {
        if ns.nodes[n].tree_out[j] == e {
            break;
        }
        j += 1;
    }
    ns.nodes[n].tree_out[j] = ns.nodes[n].tree_out[i];
    ns.nodes[n].tree_out.truncate(i);
    n = st.edge[e].head;
    let i = ns.nodes[n].tree_in.len() - 1;
    let mut j = 0;
    while j <= i {
        if ns.nodes[n].tree_in[j] == e {
            break;
        }
        j += 1;
    }
    ns.nodes[n].tree_in[j] = ns.nodes[n].tree_in[i];
    ns.nodes[n].tree_in.truncate(i);
    let n = st.edge[f].tail;
    ns.nodes[n].tree_out.push(f);
    let n = st.edge[f].head;
    ns.nodes[n].tree_in.push(f);
}
fn init_rank(ctx: &mut LayoutCtx, g: &Graph, st: &mut DotState, ns: &mut NetworkSimplex) {
    let mut q: Vec<VNodeId> = Vec::with_capacity(ns.n_nodes);
    let mut head = 0usize;
    let mut ctr = 0usize;
    let mut n = st.graph(ns.g).nlist;
    while let Some(v) = n {
        if st.node[v].priority == 0 {
            q.push(v);
        }
        n = st.node[v].next;
    }
    while head < q.len() {
        let v = q[head];
        head += 1;
        st.node[v].rank = 0;
        ctr += 1;
        let inn_len = st.node[v].inn.len();
        for i in 0..inn_len {
            let e = st.node[v].inn[i];
            let t = st.edge[e].tail;
            st.node[v].rank = st.node[v]
                .rank
                .max(st.node[t].rank.wrapping_add(st.edge[e].minlen));
        }
        let out_len = st.node[v].out.len();
        for i in 0..out_len {
            let e = st.node[v].out[i];
            let h = st.edge[e].head;
            st.node[h].priority -= 1;
            if st.node[h].priority <= 0 {
                q.push(h);
            }
        }
    }
    if ctr != ns.n_nodes {
        ctx.diagnostics
            .record(DiagLevel::Err, "trouble in init_rank\n");
        let mut n = st.graph(ns.g).nlist;
        while let Some(v) = n {
            if st.node[v].priority != 0 {
                let name = g.node_name(v).to_string();
                let pri = st.node[v].priority;
                ctx.diagnostics.record_prev(&format!("\t{name} {pri}\n"));
            }
            n = st.node[v].next;
        }
    }
}
fn leave_edge(st: &DotState, ns: &mut NetworkSimplex) -> Option<EdgeIx> {
    let mut rv: Option<EdgeIx> = None;
    let mut cnt = 0;
    let j = ns.s_i;
    while ns.s_i < ns.tree_edge.len() {
        let f = ns.tree_edge[ns.s_i];
        if st.edge[f].cutvalue < 0 {
            if let Some(r) = rv {
                if st.edge[r].cutvalue > st.edge[f].cutvalue {
                    rv = Some(f);
                }
            } else {
                rv = Some(f);
            }
            cnt += 1;
            if cnt >= ns.search_size {
                return rv;
            }
        }
        ns.s_i += 1;
    }
    if j > 0 {
        ns.s_i = 0;
        while ns.s_i < j {
            let f = ns.tree_edge[ns.s_i];
            if st.edge[f].cutvalue < 0 {
                if let Some(r) = rv {
                    if st.edge[r].cutvalue > st.edge[f].cutvalue {
                        rv = Some(f);
                    }
                } else {
                    rv = Some(f);
                }
                cnt += 1;
                if cnt >= ns.search_size {
                    return rv;
                }
            }
            ns.s_i += 1;
        }
    }
    rv
}
fn dfs_enter_outedge(
    st: &DotState,
    nodes: &[NsNode],
    v: VNodeId,
    low: i32,
    lim: i32,
    todo: &mut Vec<VNodeId>,
) -> Option<EdgeIx> {
    let mut enter: Option<EdgeIx> = None;
    let mut best_slack = i32::MAX;
    todo.clear();
    todo.push(v);
    while let Some(v) = todo.pop() {
        let nv = &st.node[v];
        let v_lim = nodes[v].lim;
        for &e in &nv.out {
            let ed = &st.edge[e];
            if ed.tree_index < 0 {
                let h = ed.head;
                if !seq(low, nodes[h].lim, lim) {
                    let s = st.node[ed.head]
                        .rank
                        .wrapping_sub(st.node[ed.tail].rank)
                        .wrapping_sub(ed.minlen);
                    if s < best_slack || enter.is_none() {
                        enter = Some(e);
                        best_slack = s;
                    }
                }
            } else {
                let h = ed.head;
                if nodes[h].lim < v_lim {
                    todo.push(h);
                }
            }
        }
        for &e in &nodes[v].tree_in {
            if best_slack <= 0 {
                break;
            }
            let t = st.edge[e].tail;
            if nodes[t].lim < v_lim {
                todo.push(t);
            }
        }
    }
    enter
}
fn dfs_enter_inedge(
    st: &DotState,
    nodes: &[NsNode],
    v: VNodeId,
    low: i32,
    lim: i32,
    todo: &mut Vec<VNodeId>,
) -> Option<EdgeIx> {
    let mut enter: Option<EdgeIx> = None;
    let mut best_slack = i32::MAX;
    todo.clear();
    todo.push(v);
    while let Some(v) = todo.pop() {
        let nv = &st.node[v];
        let v_lim = nodes[v].lim;
        for &e in &nv.inn {
            let ed = &st.edge[e];
            if ed.tree_index < 0 {
                let t = ed.tail;
                if !seq(low, nodes[t].lim, lim) {
                    let s = st.node[ed.head]
                        .rank
                        .wrapping_sub(st.node[ed.tail].rank)
                        .wrapping_sub(ed.minlen);
                    if s < best_slack || enter.is_none() {
                        enter = Some(e);
                        best_slack = s;
                    }
                }
            } else {
                let t = ed.tail;
                if nodes[t].lim < v_lim {
                    todo.push(t);
                }
            }
        }
        for &e in &nodes[v].tree_out {
            if best_slack <= 0 {
                break;
            }
            let h = st.edge[e].head;
            if nodes[h].lim < v_lim {
                todo.push(h);
            }
        }
    }
    enter
}
fn enter_edge(
    st: &DotState,
    nodes: &[NsNode],
    e: EdgeIx,
    todo: &mut Vec<VNodeId>,
) -> Option<EdgeIx> {
    let (v, outsearch) = if nodes[st.edge[e].tail].lim < nodes[st.edge[e].head].lim {
        (st.edge[e].tail, false)
    } else {
        (st.edge[e].head, true)
    };
    if outsearch {
        dfs_enter_outedge(st, nodes, v, nodes[v].low, nodes[v].lim, todo)
    } else {
        dfs_enter_inedge(st, nodes, v, nodes[v].low, nodes[v].lim, todo)
    }
}
fn init_cutvalues(
    ctx: &mut LayoutCtx,
    st: &mut DotState,
    ns: &mut NetworkSimplex,
) -> Result<(), LayoutFailure> {
    let root = st.graph(ns.g).nlist.expect("GD_nlist (ns.c:301)");
    dfs_range_init(st, &mut ns.nodes, &mut ns.stack, root);
    dfs_cutval(ctx, st, &mut ns.nodes, root, None)
}
type SubtreeIx = usize;
#[derive(Clone, Copy)]
struct Subtree {
    rep: VNodeId,
    size: i32,
    heap_index: usize,
    par: Option<SubtreeIx>,
}
fn on_heap(tree: &Subtree) -> bool {
    tree.heap_index != usize::MAX
}
fn subtree_of(st: &mut DotState, n: VNodeId, set: Option<SubtreeIx>) -> Option<SubtreeIx> {
    if set.is_some() {
        st.node[n].subtree = set;
    }
    st.node[n].subtree
}
struct Tst {
    v: VNodeId,
    in_i: usize,
    out_i: usize,
    rv: i32,
}
fn tight_subtree_search(
    ctx: &mut LayoutCtx,
    st: &mut DotState,
    ns: &mut NetworkSimplex,
    _subtrees: &mut [Subtree],
    v: VNodeId,
    st_ix: SubtreeIx,
) -> i32 {
    let mut rv = 1;
    subtree_of(st, v, Some(st_ix));
    let mut todo: Vec<Tst> = vec![Tst {
        v,
        in_i: 0,
        out_i: 0,
        rv: 1,
    }];
    while !todo.is_empty() {
        let mut updated = false;
        let branch = {
            let top = todo.last().unwrap();
            let inn_len = st.node[top.v].inn.len();
            let mut i = top.in_i;
            let mut b = None;
            while i < inn_len {
                let e = st.node[top.v].inn[i];
                if tree_edge(st, e) {
                    i += 1;
                    continue;
                }
                let t = st.edge[e].tail;
                if subtree_of(st, t, None).is_none() && slack(st, e) == 0 {
                    b = Some((e, i));
                    break;
                }
                i += 1;
            }
            todo.last_mut().unwrap().in_i = i;
            b
        };
        if let Some((e, i)) = branch {
            if add_tree_edge(ctx, st, ns, e) != 0 {
                todo.pop();
                match todo.last_mut() {
                    None => rv = -1,
                    Some(parent) => parent.rv -= 1,
                }
            } else {
                todo.last_mut().unwrap().in_i = i + 1;
                let t = st.edge[e].tail;
                subtree_of(st, t, Some(st_ix));
                todo.push(Tst {
                    v: t,
                    in_i: 0,
                    out_i: 0,
                    rv: 1,
                });
            }
            updated = true;
        }
        if updated {
            continue;
        }
        let branch = {
            let top = todo.last().unwrap();
            let out_len = st.node[top.v].out.len();
            let mut i = top.out_i;
            let mut b = None;
            while i < out_len {
                let e = st.node[top.v].out[i];
                if tree_edge(st, e) {
                    i += 1;
                    continue;
                }
                let h = st.edge[e].head;
                if subtree_of(st, h, None).is_none() && slack(st, e) == 0 {
                    b = Some((e, i));
                    break;
                }
                i += 1;
            }
            todo.last_mut().unwrap().out_i = i;
            b
        };
        if let Some((e, i)) = branch {
            if add_tree_edge(ctx, st, ns, e) != 0 {
                todo.pop();
                match todo.last_mut() {
                    None => rv = -1,
                    Some(parent) => parent.rv -= 1,
                }
            } else {
                todo.last_mut().unwrap().out_i = i + 1;
                let h = st.edge[e].head;
                subtree_of(st, h, Some(st_ix));
                todo.push(Tst {
                    v: h,
                    in_i: 0,
                    out_i: 0,
                    rv: 1,
                });
            }
            updated = true;
        }
        if updated {
            continue;
        }
        let last = todo.pop().unwrap();
        match todo.last_mut() {
            None => rv = last.rv,
            Some(parent) => parent.rv += last.rv,
        }
    }
    rv
}
fn find_tight_subtree(
    ctx: &mut LayoutCtx,
    st: &mut DotState,
    ns: &mut NetworkSimplex,
    subtrees: &mut Vec<Subtree>,
    v: VNodeId,
) -> Option<SubtreeIx> {
    let rv = subtrees.len();
    subtrees.push(Subtree {
        rep: v,
        size: 0,
        heap_index: usize::MAX,
        par: None,
    });
    let size = tight_subtree_search(ctx, st, ns, subtrees, v, rv);
    if size < 0 {
        subtrees.truncate(rv);
        return None;
    }
    subtrees[rv].size = size;
    subtrees[rv].par = Some(rv);
    Some(rv)
}
fn st_set_find(st: &mut DotState, subtrees: &mut [Subtree], n0: VNodeId) -> SubtreeIx {
    let mut s0 = subtree_of(st, n0, None).expect("ND_subtree(n0) (ns.c:426)");
    loop {
        let Some(par) = subtrees[s0].par else {
            break;
        };
        if par == s0 {
            break;
        }
        if let Some(gp) = subtrees[par].par {
            subtrees[s0].par = Some(gp);
        }
        s0 = subtrees[s0].par.unwrap();
    }
    s0
}
fn st_set_union(
    _st: &mut DotState,
    subtrees: &mut [Subtree],
    s0: SubtreeIx,
    s1: SubtreeIx,
) -> SubtreeIx {
    let mut r0 = s0;
    while let Some(par) = subtrees[r0].par {
        if par == r0 {
            break;
        }
        r0 = par;
    }
    let mut r1 = s1;
    while let Some(par) = subtrees[r1].par {
        if par == r1 {
            break;
        }
        r1 = par;
    }
    if r0 == r1 {
        return r0;
    }
    debug_assert!(on_heap(&subtrees[r0]) || on_heap(&subtrees[r1]), "ns.c:441");
    let r = if !on_heap(&subtrees[r1]) {
        r0
    } else if !on_heap(&subtrees[r0]) {
        r1
    } else if subtrees[r1].size < subtrees[r0].size {
        r0
    } else {
        r1
    };
    subtrees[r0].par = Some(r);
    subtrees[r1].par = Some(r);
    subtrees[r].size = subtrees[r0].size + subtrees[r1].size;
    debug_assert!(on_heap(&subtrees[r]), "ns.c:449");
    r
}
fn inter_tree_edge_search(
    st: &mut DotState,
    subtrees: &mut [Subtree],
    v: VNodeId,
) -> Option<EdgeIx> {
    struct State {
        v: VNodeId,
        ts: SubtreeIx,
        from: Option<VNodeId>,
        out_i: usize,
        in_i: usize,
    }
    let mut todo: Vec<State> = vec![State {
        v,
        ts: st_set_find(st, subtrees, v),
        from: None,
        out_i: 0,
        in_i: 0,
    }];
    let mut best: Option<EdgeIx> = None;
    while !todo.is_empty() {
        {
            let s = todo.last().unwrap();
            if s.out_i == 0 && s.in_i == 0 && best.is_some() && slack(st, best.unwrap()) == 0 {
                todo.pop();
                continue;
            }
        }
        let mut updated = false;
        let branch = {
            let s = todo.last().unwrap();
            let out_len = st.node[s.v].out.len();
            let mut i = s.out_i;
            let mut b = None;
            while i < out_len {
                let e = st.node[s.v].out[i];
                if tree_edge(st, e) {
                    let h = st.edge[e].head;
                    if Some(h) == s.from {
                        i += 1;
                        continue;
                    }
                    b = Some((h, i));
                    break;
                }
                let h = st.edge[e].head;
                if st_set_find(st, subtrees, h) != s.ts {
                    if best.is_none() || slack(st, e) < slack(st, best.unwrap()) {
                        best = Some(e);
                    }
                }
                i += 1;
            }
            todo.last_mut().unwrap().out_i = i;
            b
        };
        if let Some((h, i)) = branch {
            let ts = st_set_find(st, subtrees, h);
            let from = todo.last().unwrap().v;
            todo.last_mut().unwrap().out_i = i + 1;
            todo.push(State {
                v: h,
                ts,
                from: Some(from),
                out_i: 0,
                in_i: 0,
            });
            updated = true;
        }
        if updated {
            continue;
        }
        let branch = {
            let s = todo.last().unwrap();
            let inn_len = st.node[s.v].inn.len();
            let mut i = s.in_i;
            let mut b = None;
            while i < inn_len {
                let e = st.node[s.v].inn[i];
                if tree_edge(st, e) {
                    let t = st.edge[e].tail;
                    if Some(t) == s.from {
                        i += 1;
                        continue;
                    }
                    b = Some((t, i));
                    break;
                }
                let t = st.edge[e].tail;
                if st_set_find(st, subtrees, t) != s.ts {
                    if best.is_none() || slack(st, e) < slack(st, best.unwrap()) {
                        best = Some(e);
                    }
                }
                i += 1;
            }
            todo.last_mut().unwrap().in_i = i;
            b
        };
        if let Some((t, i)) = branch {
            let ts = st_set_find(st, subtrees, t);
            let from = todo.last().unwrap().v;
            todo.last_mut().unwrap().in_i = i + 1;
            todo.push(State {
                v: t,
                ts,
                from: Some(from),
                out_i: 0,
                in_i: 0,
            });
            updated = true;
        }
        if updated {
            continue;
        }
        todo.pop();
    }
    best
}
fn inter_tree_edge(st: &mut DotState, subtrees: &mut [Subtree], tree: SubtreeIx) -> Option<EdgeIx> {
    let rep = subtrees[tree].rep;
    inter_tree_edge_search(st, subtrees, rep)
}
fn st_heapify(tree: &mut [SubtreeIx], subtrees: &mut [Subtree], heap_size: usize, mut i: usize) {
    loop {
        let left = 2 * (i + 1) - 1;
        let right = 2 * (i + 1);
        let mut smallest = i;
        if left < heap_size && subtrees[tree[left]].size < subtrees[tree[smallest]].size {
            smallest = left;
        }
        if right < heap_size && subtrees[tree[right]].size < subtrees[tree[smallest]].size {
            smallest = right;
        }
        if smallest != i {
            tree.swap(i, smallest);
            subtrees[tree[i]].heap_index = i;
            subtrees[tree[smallest]].heap_index = smallest;
            i = smallest;
            if i >= heap_size {
                break;
            }
        } else {
            break;
        }
    }
}
fn st_build_heap(tree: &mut [SubtreeIx], subtrees: &mut [Subtree], heap_size: usize) {
    for i in 0..heap_size {
        subtrees[tree[i]].heap_index = i;
    }
    for i in (0..=heap_size / 2).rev() {
        st_heapify(tree, subtrees, heap_size, i);
    }
}
fn st_extract_min(
    tree: &mut [SubtreeIx],
    subtrees: &mut [Subtree],
    heap_size: &mut usize,
) -> SubtreeIx {
    let rv = tree[0];
    subtrees[rv].heap_index = usize::MAX;
    let last = tree[*heap_size - 1];
    tree[0] = last;
    subtrees[last].heap_index = 0;
    tree[*heap_size - 1] = rv;
    *heap_size -= 1;
    st_heapify(tree, subtrees, *heap_size, 0);
    rv
}
fn tree_adjust(st: &mut DotState, nodes: &[NsNode], v: VNodeId, from: Option<VNodeId>, delta: i32) {
    st.node[v].rank = st.node[v].rank.wrapping_add(delta);
    let tin_len = nodes[v].tree_in.len();
    for i in 0..tin_len {
        let e = nodes[v].tree_in[i];
        let w = st.edge[e].tail;
        if Some(w) != from {
            tree_adjust(st, nodes, w, Some(v), delta);
        }
    }
    let tout_len = nodes[v].tree_out.len();
    for i in 0..tout_len {
        let e = nodes[v].tree_out[i];
        let w = st.edge[e].head;
        if Some(w) != from {
            tree_adjust(st, nodes, w, Some(v), delta);
        }
    }
}
fn merge_trees(
    ctx: &mut LayoutCtx,
    st: &mut DotState,
    ns: &mut NetworkSimplex,
    subtrees: &mut [Subtree],
    e: EdgeIx,
) -> Option<SubtreeIx> {
    debug_assert!(!tree_edge(st, e), "ns.c:596");
    let (et, eh) = (st.edge[e].tail, st.edge[e].head);
    let t0 = st_set_find(st, subtrees, et);
    let t1 = st_set_find(st, subtrees, eh);
    if !on_heap(&subtrees[t0]) {
        let delta = slack(st, e);
        if delta != 0 {
            tree_adjust(st, &ns.nodes, subtrees[t0].rep, None, delta);
        }
    } else {
        let delta = slack(st, e).wrapping_neg();
        if delta != 0 {
            tree_adjust(st, &ns.nodes, subtrees[t1].rep, None, delta);
        }
    }
    if add_tree_edge(ctx, st, ns, e) != 0 {
        return None;
    }
    Some(st_set_union(st, subtrees, t0, t1))
}
fn feasible_tree(
    ctx: &mut LayoutCtx,
    st: &mut DotState,
    ns: &mut NetworkSimplex,
) -> Result<i32, LayoutFailure> {
    let mut error = 0;
    let mut n = st.graph(ns.g).nlist;
    while let Some(v) = n {
        st.node[v].subtree = None;
        n = st.node[v].next;
    }
    let mut subtrees: Vec<Subtree> = Vec::new();
    let mut tree: Vec<SubtreeIx> = Vec::with_capacity(ns.n_nodes);
    let mut subtree_count = 0usize;
    let mut n = st.graph(ns.g).nlist;
    while let Some(v) = n {
        if st.node[v].subtree.is_none() {
            match find_tight_subtree(ctx, st, ns, &mut subtrees, v) {
                Some(s) => {
                    tree.push(s);
                    subtree_count += 1;
                }
                None => {
                    error = 2;
                    break;
                }
            }
        }
        n = st.node[v].next;
    }
    if error == 0 {
        let mut heap_size = subtree_count;
        st_build_heap(&mut tree, &mut subtrees, heap_size);
        while heap_size > 1 {
            let tree0 = st_extract_min(&mut tree, &mut subtrees, &mut heap_size);
            let Some(ee) = inter_tree_edge(st, &mut subtrees, tree0) else {
                error = 1;
                break;
            };
            let Some(tree1) = merge_trees(ctx, st, ns, &mut subtrees, ee) else {
                error = 2;
                break;
            };
            let at = subtrees[tree1].heap_index;
            st_heapify(&mut tree, &mut subtrees, heap_size, at);
        }
    }
    if error != 0 {
        return Ok(error);
    }
    debug_assert!(
        ns.tree_edge.len() == ns.n_nodes - 1,
        "ns.c:669 assert(LIST_SIZE(&ctx->Tree_edge) == ctx->N_nodes - 1)"
    );
    init_cutvalues(ctx, st, ns)?;
    Ok(0)
}
fn treeupdate(
    st: &mut DotState,
    nodes: &[NsNode],
    mut v: VNodeId,
    w: VNodeId,
    cutvalue: i32,
    dir: bool,
) -> VNodeId {
    while !seq(nodes[v].low, nodes[w].lim, nodes[v].lim) {
        let e = nodes[v].par.expect("ND_par(v) (ns.c:677)");
        let d = if st.edge[e].tail == v { dir } else { !dir };
        if d {
            st.edge[e].cutvalue = st.edge[e].cutvalue.wrapping_add(cutvalue);
        } else {
            st.edge[e].cutvalue = st.edge[e].cutvalue.wrapping_sub(cutvalue);
        }
        v = if nodes[st.edge[e].tail].lim > nodes[st.edge[e].head].lim {
            st.edge[e].tail
        } else {
            st.edge[e].head
        };
    }
    v
}
// Iterative subtree rank shift: same visited set as the C recursion, without
// recursive call overhead; the shared stack keeps capacity warm.
fn rerank(st: &mut DotState, nodes: &[NsNode], stack: &mut Vec<VNodeId>, v: VNodeId, delta: i32) {
    stack.clear();
    stack.push(v);
    while let Some(u) = stack.pop() {
        st.node[u].rank = st.node[u].rank.wrapping_sub(delta);
        let par = nodes[u].par;
        for &e in &nodes[u].tree_out {
            if Some(e) != par {
                stack.push(st.edge[e].head);
            }
        }
        for &e in &nodes[u].tree_in {
            if Some(e) != par {
                stack.push(st.edge[e].tail);
            }
        }
    }
}
fn update(
    ctx: &mut LayoutCtx,
    st: &mut DotState,
    ns: &mut NetworkSimplex,
    e: EdgeIx,
    f: EdgeIx,
) -> Result<i32, LayoutFailure> {
    let delta = slack(st, f);
    if delta > 0 {
        let et = st.edge[e].tail;
        let eh = st.edge[e].head;
        let s = ns.nodes[et].tree_in.len() + ns.nodes[et].tree_out.len();
        if s == 1 {
            rerank(st, &ns.nodes, &mut ns.scratch, et, delta);
        } else {
            let s = ns.nodes[eh].tree_in.len() + ns.nodes[eh].tree_out.len();
            if s == 1 {
                rerank(st, &ns.nodes, &mut ns.scratch, eh, delta.wrapping_neg());
            } else if ns.nodes[et].lim < ns.nodes[eh].lim {
                rerank(st, &ns.nodes, &mut ns.scratch, et, delta);
            } else {
                rerank(st, &ns.nodes, &mut ns.scratch, eh, delta.wrapping_neg());
            }
        }
    }
    let cutvalue = st.edge[e].cutvalue;
    let (ft, fh) = (st.edge[f].tail, st.edge[f].head);
    let lca = treeupdate(st, &ns.nodes, ft, fh, cutvalue, true);
    if treeupdate(st, &ns.nodes, fh, ft, cutvalue, false) != lca {
        ctx.diagnostics
            .record(DiagLevel::Err, "update: mismatched lca in treeupdates\n");
        return Ok(2);
    }
    let lca_low = ns.nodes[lca].low;
    invalidate_path(ctx, st, &mut ns.nodes, lca, fh);
    invalidate_path(ctx, st, &mut ns.nodes, lca, ft);
    st.edge[f].cutvalue = cutvalue.wrapping_neg();
    st.edge[e].cutvalue = 0;
    exchange_tree_edges(st, ns, e, f);
    let par = ns.nodes[lca].par;
    dfs_range(st, &mut ns.nodes, &mut ns.stack, lca, par, lca_low);
    Ok(0)
}
fn scan_and_normalize(st: &mut DotState, ns: &NetworkSimplex) -> i32 {
    let mut minrank = i32::MAX;
    let mut maxrank = i32::MIN;
    let mut n = st.graph(ns.g).nlist;
    while let Some(v) = n {
        if st.node[v].node_type == NORMAL {
            minrank = minrank.min(st.node[v].rank);
            maxrank = maxrank.max(st.node[v].rank);
        }
        n = st.node[v].next;
    }
    let mut n = st.graph(ns.g).nlist;
    while let Some(v) = n {
        st.node[v].rank = st.node[v].rank.wrapping_sub(minrank);
        n = st.node[v].next;
    }
    maxrank.wrapping_sub(minrank)
}
fn reset_lists(ns: &mut NetworkSimplex) {
    ns.tree_edge.clear();
}
fn free_tree_list(st: &mut DotState, ns: &mut NetworkSimplex, g: GraphIx) {
    let mut n = st.graph(g).nlist;
    while let Some(v) = n {
        ns.nodes[v].tree_in.clear();
        ns.nodes[v].tree_out.clear();
        st.node[v].mark = 0;
        n = st.node[v].next;
    }
    reset_lists(ns);
}
fn lr_balance(st: &mut DotState, ns: &mut NetworkSimplex) {
    for &e in &ns.tree_edge {
        if st.edge[e].cutvalue == 0 {
            let Some(f) = enter_edge(st, &ns.nodes, e, &mut ns.scratch) else {
                continue;
            };
            let delta = slack(st, f);
            if delta <= 1 {
                continue;
            }
            let (et, eh) = (st.edge[e].tail, st.edge[e].head);
            if ns.nodes[et].lim < ns.nodes[eh].lim {
                rerank(st, &ns.nodes, &mut ns.scratch, et, delta / 2);
            } else {
                rerank(st, &ns.nodes, &mut ns.scratch, eh, -delta / 2);
            }
        }
    }
    let g = ns.g;
    free_tree_list(st, ns, g);
}
fn decreasingrankcmpf(st: &DotState, n0: VNodeId, n1: VNodeId) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let r0 = st.node[n0].rank;
    let r1 = st.node[n1].rank;
    if r1 < r0 {
        Ordering::Less
    } else if r1 > r0 {
        Ordering::Greater
    } else {
        Ordering::Equal
    }
}
fn increasingrankcmpf(st: &DotState, n0: VNodeId, n1: VNodeId) -> std::cmp::Ordering {
    decreasingrankcmpf(st, n0, n1).reverse()
}
fn tb_balance(g: &Graph, st: &mut DotState, ns: &mut NetworkSimplex) {
    let mut adj = 0;
    let maxrank = scan_and_normalize(st, ns);
    debug_assert!(maxrank >= 0, "ns.c:823 assert(Maxrank >= 0)");
    let mut nrank = vec![0i32; (maxrank + 1) as usize];
    let tbb = g.attr(&st.graph(ns.g).path, AttrCat::Graph, "TBbalance");
    if let Some(s) = tbb {
        if s == "min" {
            adj = 1;
        } else if s == "max" {
            adj = 2;
        }
        if adj != 0 {
            let mut n = st.graph(ns.g).nlist;
            while let Some(v) = n {
                if st.node[v].node_type == NORMAL {
                    if st.node[v].inn.is_empty() && adj == 1 {
                        st.node[v].rank = 0;
                    }
                    if st.node[v].out.is_empty() && adj == 2 {
                        st.node[v].rank = maxrank;
                    }
                }
                n = st.node[v].next;
            }
        }
    }
    let mut tree_node: Vec<VNodeId> = Vec::with_capacity(ns.n_nodes);
    let mut n = st.graph(ns.g).nlist;
    while let Some(v) = n {
        tree_node.push(v);
        n = st.node[v].next;
    }
    if adj > 1 {
        crate::common::sort::sort_by(&mut tree_node, &mut |&a, &b| decreasingrankcmpf(st, a, b));
    } else {
        crate::common::sort::sort_by(&mut tree_node, &mut |&a, &b| increasingrankcmpf(st, a, b));
    }
    for &v in &tree_node {
        if st.node[v].node_type == NORMAL {
            nrank[st.node[v].rank as usize] += 1;
        }
    }
    for &n in &tree_node {
        if st.node[n].node_type != NORMAL {
            continue;
        }
        let mut inweight: i32 = 0;
        let mut outweight: i32 = 0;
        let mut low = 0;
        let mut high = maxrank;
        let inn_len = st.node[n].inn.len();
        for i in 0..inn_len {
            let e = st.node[n].inn[i];
            inweight = inweight.wrapping_add(st.edge[e].weight);
            low = low.max(
                st.node[st.edge[e].tail]
                    .rank
                    .wrapping_add(st.edge[e].minlen),
            );
        }
        let out_len = st.node[n].out.len();
        for i in 0..out_len {
            let e = st.node[n].out[i];
            outweight = outweight.wrapping_add(st.edge[e].weight);
            high = high.min(
                st.node[st.edge[e].head]
                    .rank
                    .wrapping_sub(st.edge[e].minlen),
            );
        }
        if low < 0 {
            low = 0;
        }
        if adj != 0 {
            if inweight == outweight {
                st.node[n].rank = if adj == 1 { low } else { high };
            }
        } else if inweight == outweight {
            let mut choice = low;
            let mut i = low + 1;
            while i <= high {
                if nrank[i as usize] < nrank[choice as usize] {
                    choice = i;
                }
                i += 1;
            }
            nrank[st.node[n].rank as usize] -= 1;
            nrank[choice as usize] += 1;
            st.node[n].rank = choice;
        }
        ns.nodes[n].tree_in.clear();
        ns.nodes[n].tree_out.clear();
        st.node[n].mark = 0;
    }
}
fn init_graph(st: &mut DotState, ns: &mut NetworkSimplex, g: GraphIx) -> bool {
    ns.tree_edge = Vec::new();
    let mut n = st.graph(g).nlist;
    while let Some(v) = n {
        st.node[v].mark = 0;
        ns.n_nodes += 1;
        ns.n_edges += st.node[v].out.len();
        n = st.node[v].next;
    }
    ns.tree_edge.reserve(ns.n_nodes);
    let mut feasible = true;
    let mut n = st.graph(g).nlist;
    while let Some(v) = n {
        st.node[v].priority = 0;
        let inn_len = st.node[v].inn.len();
        for i in 0..inn_len {
            let e = st.node[v].inn[i];
            st.node[v].priority += 1;
            st.edge[e].cutvalue = 0;
            st.edge[e].tree_index = -1;
            if st.node[st.edge[e].head]
                .rank
                .wrapping_sub(st.node[st.edge[e].tail].rank)
                < st.edge[e].minlen
            {
                feasible = false;
            }
        }
        let out_len = st.node[v].out.len();
        ns.nodes[v].tree_in = Vec::with_capacity(inn_len + 1);
        ns.nodes[v].tree_out = Vec::with_capacity(out_len + 1);
        n = st.node[v].next;
    }
    feasible
}
pub fn rank2(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    balance: i32,
    maxiter: i32,
    search_size: i32,
) -> Result<i32, LayoutFailure> {
    let mut iter = 0;
    let mut ns = NetworkSimplex {
        g: gi,
        tree_edge: Vec::new(),
        s_i: 0,
        n_edges: 0,
        n_nodes: 0,
        search_size: 0,
        stack: Vec::new(),
        scratch: Vec::new(),
        nodes: {
            let mut v = Vec::new();
            v.resize_with(st.node.len(), NsNode::default);
            v
        },
    };
    let feasible = init_graph(st, &mut ns, gi);
    if !feasible {
        init_rank(ctx, g, st, &mut ns);
    }
    ns.search_size = if search_size >= 0 {
        search_size
    } else {
        SEARCHSIZE
    };
    {
        let err = feasible_tree(ctx, st, &mut ns)?;
        if err != 0 {
            sync_low(st, &ns);
            free_tree_list(st, &mut ns, gi);
            return Ok(err);
        }
    }
    if maxiter <= 0 {
        sync_low(st, &ns);
        free_tree_list(st, &mut ns, gi);
        return Ok(0);
    }
    while let Some(e) = leave_edge(st, &mut ns) {
        let f = enter_edge(st, &ns.nodes, e, &mut ns.scratch).expect("enter_edge (ns.c:990)");
        let err = update(ctx, st, &mut ns, e, f)?;
        if err != 0 {
            sync_low(st, &ns);
            free_tree_list(st, &mut ns, gi);
            return Ok(err);
        }
        iter += 1;
        if iter >= maxiter {
            break;
        }
    }
    match balance {
        1 => {
            tb_balance(g, st, &mut ns);
            reset_lists(&mut ns);
        }
        2 => {
            lr_balance(st, &mut ns);
        }
        _ => {
            let _ = scan_and_normalize(st, &ns);
            let gix = ns.g;
            free_tree_list(st, &mut ns, gix);
        }
    }
    sync_low(st, &ns);
    Ok(0)
}
fn sync_low(st: &mut DotState, ns: &NetworkSimplex) {
    let head = st.graph(ns.g).nlist;
    let mut n = head;
    while let Some(v) = n {
        let next = st.node[v].next;
        st.node[v].low = ns.nodes[v].low;
        n = next;
    }
}
pub fn rank(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    balance: i32,
    maxiter: i32,
) -> Result<i32, LayoutFailure> {
    let s = g.attr(&st.graph(gi).path, AttrCat::Graph, "searchsize");
    let search_size = match s {
        Some(s) => crate::common::shape::text::c_atoi(s),
        None => SEARCHSIZE,
    };
    rank2(ctx, g, st, gi, balance, maxiter, search_size)
}
fn x_cutval(
    _ctx: &mut LayoutCtx,
    st: &mut DotState,
    nodes: &[NsNode],
    f: EdgeIx,
) -> Result<(), LayoutFailure> {
    let (v, dir) = if nodes[st.edge[f].tail].par == Some(f) {
        (st.edge[f].tail, 1)
    } else {
        (st.edge[f].head, -1)
    };
    let mut sum = 0i32;
    for &e in &st.node[v].out {
        match sum.checked_add(x_val(st, nodes, e, v, dir)) {
            Some(s) => sum = s,
            None => {
                return Err(LayoutFailure::Aborted {
                    message: Cow::Borrowed("overflow when computing edge weight sum\n"),
                    anchor: "ns.c:1061",
                });
            }
        }
    }
    for &e in &st.node[v].inn {
        match sum.checked_add(x_val(st, nodes, e, v, dir)) {
            Some(s) => sum = s,
            None => {
                return Err(LayoutFailure::Aborted {
                    message: Cow::Borrowed("overflow when computing edge weight sum\n"),
                    anchor: "ns.c:1066",
                });
            }
        }
    }
    st.edge[f].cutvalue = sum;
    Ok(())
}
fn x_val(st: &DotState, nodes: &[NsNode], e: EdgeIx, v: VNodeId, dir: i32) -> i32 {
    let other = if st.edge[e].tail == v {
        st.edge[e].head
    } else {
        st.edge[e].tail
    };
    let (f, mut rv) = if !seq(nodes[v].low, nodes[other].lim, nodes[v].lim) {
        (1, st.edge[e].weight)
    } else {
        let base = if tree_edge(st, e) {
            st.edge[e].cutvalue
        } else {
            0
        };
        (0, base.wrapping_sub(st.edge[e].weight))
    };
    let mut d = if dir > 0 {
        if st.edge[e].head == v { 1 } else { -1 }
    } else if st.edge[e].tail == v {
        1
    } else {
        -1
    };
    if f != 0 {
        d = -d;
    }
    if d < 0 {
        rv = -rv;
    }
    rv
}
struct CutvalState {
    v: VNodeId,
    par: Option<EdgeIx>,
    out_i: usize,
    in_i: usize,
}
fn dfs_cutval(
    ctx: &mut LayoutCtx,
    st: &mut DotState,
    nodes: &mut [NsNode],
    v: VNodeId,
    par: Option<EdgeIx>,
) -> Result<(), LayoutFailure> {
    let mut todo: Vec<CutvalState> = vec![CutvalState {
        v,
        par,
        out_i: 0,
        in_i: 0,
    }];
    while !todo.is_empty() {
        let mut updated = false;
        let branch = {
            let top = todo.last().unwrap();
            let list = &nodes[top.v].tree_out;
            let mut i = top.out_i;
            let mut b = None;
            while i < list.len() {
                let e = list[i];
                if Some(e) != top.par {
                    b = Some((e, i));
                    break;
                }
                i += 1;
            }
            todo.last_mut().unwrap().out_i = i;
            b
        };
        if let Some((e, i)) = branch {
            let h = st.edge[e].head;
            todo.last_mut().unwrap().out_i = i + 1;
            todo.push(CutvalState {
                v: h,
                par: Some(e),
                out_i: 0,
                in_i: 0,
            });
            updated = true;
        }
        if updated {
            continue;
        }
        let branch = {
            let top = todo.last().unwrap();
            let list = &nodes[top.v].tree_in;
            let mut i = top.in_i;
            let mut b = None;
            while i < list.len() {
                let e = list[i];
                if Some(e) != top.par {
                    b = Some((e, i));
                    break;
                }
                i += 1;
            }
            todo.last_mut().unwrap().in_i = i;
            b
        };
        if let Some((e, i)) = branch {
            let t = st.edge[e].tail;
            todo.last_mut().unwrap().in_i = i + 1;
            todo.push(CutvalState {
                v: t,
                par: Some(e),
                out_i: 0,
                in_i: 0,
            });
            updated = true;
        }
        if updated {
            continue;
        }
        let top = todo.pop().unwrap();
        if let Some(par) = top.par {
            x_cutval(ctx, st, nodes, par)?;
        }
    }
    Ok(())
}
fn dfs_range_init(
    st: &mut DotState,
    nodes: &mut [NsNode],
    stack: &mut Vec<DfsState>,
    v: VNodeId,
) -> i32 {
    nodes[v].par = None;
    nodes[v].low = 1;
    stack.clear();
    let mut cur = DfsState {
        v,
        par: usize::MAX,
        lim: 1,
        tree_out_i: 0,
        tree_in_i: 0,
    };
    loop {
        let mut branch = None;
        {
            let list = &nodes[cur.v].tree_out;
            let mut i = cur.tree_out_i as usize;
            while i < list.len() {
                let e = list[i];
                i += 1;
                if e != cur.par {
                    branch = Some((e, i));
                    break;
                }
            }
            cur.tree_out_i = i as u32;
        }
        if let Some((e, _)) = branch {
            let n = st.edge[e].head;
            let s_lim = cur.lim;
            nodes[n].par = Some(e);
            nodes[n].low = s_lim;
            stack.push(cur);
            cur = DfsState {
                v: n,
                par: e,
                lim: s_lim,
                tree_out_i: 0,
                tree_in_i: 0,
            };
            continue;
        }
        let mut branch = None;
        {
            let list = &nodes[cur.v].tree_in;
            let mut i = cur.tree_in_i as usize;
            while i < list.len() {
                let e = list[i];
                i += 1;
                if e != cur.par {
                    branch = Some((e, i));
                    break;
                }
            }
            cur.tree_in_i = i as u32;
        }
        if let Some((e, _)) = branch {
            let n = st.edge[e].tail;
            let s_lim = cur.lim;
            nodes[n].par = Some(e);
            nodes[n].low = s_lim;
            stack.push(cur);
            cur = DfsState {
                v: n,
                par: e,
                lim: s_lim,
                tree_out_i: 0,
                tree_in_i: 0,
            };
            continue;
        }
        let child_lim = cur.lim;
        nodes[cur.v].lim = child_lim;
        if let Some(mut parent) = stack.pop() {
            parent.lim = child_lim + 1;
            cur = parent;
        } else {
            return child_lim + 1;
        }
    }
}
fn dfs_range(
    st: &mut DotState,
    nodes: &mut [NsNode],
    stack: &mut Vec<DfsState>,
    v: VNodeId,
    par: Option<EdgeIx>,
    low: i32,
) -> i32 {
    if nodes[v].par == par && nodes[v].low == low {
        return nodes[v].lim + 1;
    }
    nodes[v].par = par;
    nodes[v].low = low;
    stack.clear();
    let mut cur = DfsState {
        v,
        par: par.unwrap_or(usize::MAX),
        lim: low,
        tree_out_i: 0,
        tree_in_i: 0,
    };
    loop {
        let mut branch = None;
        {
            let list = &nodes[cur.v].tree_out;
            let mut i = cur.tree_out_i as usize;
            while i < list.len() {
                let e = list[i];
                i += 1;
                if e != cur.par {
                    branch = Some((e, i));
                    break;
                }
            }
            cur.tree_out_i = i as u32;
        }
        if let Some((e, _)) = branch {
            let n = st.edge[e].head;
            let s_lim = cur.lim;
            if nodes[n].par == Some(e) && nodes[n].low == s_lim {
                cur.lim = nodes[n].lim + 1;
            } else {
                nodes[n].par = Some(e);
                nodes[n].low = s_lim;
                stack.push(cur);
                cur = DfsState {
                    v: n,
                    par: e,
                    lim: s_lim,
                    tree_out_i: 0,
                    tree_in_i: 0,
                };
            }
            continue;
        }
        let mut branch = None;
        {
            let list = &nodes[cur.v].tree_in;
            let mut i = cur.tree_in_i as usize;
            while i < list.len() {
                let e = list[i];
                i += 1;
                if e != cur.par {
                    branch = Some((e, i));
                    break;
                }
            }
            cur.tree_in_i = i as u32;
        }
        if let Some((e, _)) = branch {
            let n = st.edge[e].tail;
            let s_lim = cur.lim;
            if nodes[n].par == Some(e) && nodes[n].low == s_lim {
                cur.lim = nodes[n].lim + 1;
            } else {
                nodes[n].par = Some(e);
                nodes[n].low = s_lim;
                stack.push(cur);
                cur = DfsState {
                    v: n,
                    par: e,
                    lim: s_lim,
                    tree_out_i: 0,
                    tree_in_i: 0,
                };
            }
            continue;
        }
        let child_lim = cur.lim;
        nodes[cur.v].lim = child_lim;
        if let Some(mut parent) = stack.pop() {
            parent.lim = child_lim + 1;
            cur = parent;
        } else {
            return child_lim + 1;
        }
    }
}
