//! `lib/common/ns.c` (1414 lines) — the network simplex that ranks a DAG,
//! 1:1 with the C file's functions.
//!
//! Controller pre-ruling T3-R1: C's `lib/common` placement is historical —
//! the file operates purely on dotgen's `node_t`/`edge_t` and its only
//! consumers are `rank.c`'s `rank1`/`dot2_rank` (rank.c:462/:1107) — with
//! `position.c:142-144` (`rank(g, 2, nsiter2(g))`, T5) behind them — so the
//! port lands beside its consumer as `layout/dot/ns.rs`.
//!
//! # State mapping
//!
//! * C's `network_simplex_ctx_t` (ns.c:47-53) is [`NetworkSimplex`] here:
//!   `G` becomes the ranked graph's [`GraphIx`], `Tree_edge`/`S_i`/
//!   `N_edges`/`N_nodes`/`Search_size` carry over verbatim.  The per-node
//!   and per-edge records live on [`DotState`] (`ND_tree_in`/`ND_tree_out`/
//!   `ND_par`/`ND_low`/`ND_lim`/`ND_priority`, `ED_cutvalue`/
//!   `ED_tree_index`).
//! * C's `feasible_tree`-local `subtree_t`/`STheap_t` (ns.c:310-422) are the
//!   [`Subtree`] arena + the `tree: Vec<SubtreeIx>` heap array inside
//!   [`feasible_tree`].  C's `ND_subtree` macro *overloads* `ND_par` with
//!   the subtree pointer for the duration (ns.c:306-308, "borrow field from
//!   network simplex - overwritten in init_cutvalues() forgive me"); the
//!   port keeps the dedicated [`NodeInfo::subtree`] slot and never aliases
//!   `ND_par` — nothing reads `ND_par` between the overload and
//!   `init_cutvalues`' rewrite, so the observable state is identical.
//! * The `SEARCHSIZE` constant is ns.c:55's file-local `enum`, *not* a
//!   const.h entry ([`SEARCHSIZE`]).
//! * The iterative ladders (`tight_subtree_search`, `inter_tree_edge_search`,
//!   `dfs_cutval`, `dfs_range_init`, `dfs_range`, `dfs_enter_*`) keep C's
//!   explicit `LIST(...)` stacks frame-for-frame: `LIST_BACK` is `last()`,
//!   `LIST_PUSH_BACK`/`LIST_POP_BACK`/`LIST_DROP_BACK` are
//!   `push`/`pop`.  Each frame's `*_i` cursors advance exactly where C's
//!   `++s->field` does.
//!
//! # Failure classes (RULEBOOK DEV-009)
//!
//! * `agerrorf` sites whose error codes the callers ignore
//!   (`add_tree_edge`'s three, `init_rank`'s trouble report,
//!   `invalidate_path`'s LCA note, `update`'s mismatched LCA) are
//!   CONTINUE-class: recorded in the [`LayoutCtx`] diagnostics sink, layout
//!   continues with the same return code.
//! * `x_cutval`'s `sadd_overflow` → `agerrorf` + `graphviz_exit`
//!   (ns.c:1060-1068) is ABORT-class: `Err(LayoutFailure::Aborted)` with
//!   C's literal text including its trailing newline.
//! * `assert(...)` is live in the reference build (build-ref.sh's CFLAGS
//!   carry no `-DNDEBUG`) — C's INVARIANT-PANIC class — translated to
//!   documented `debug_assert!`s; `rank2`'s NULL `enter_edge` dereference
//!   (ns.c:990) is the unreachable-guard translation (DEV-009).
//!
//! # Unported trace channel (the dotinit.rs T2-R1 ruling class)
//!
//! `rank2`'s `if (Verbose)` blocks (ns.c:961-967, :997-1003, :1020-1025)
//! are plain `fprintf(stderr, …)` progress lines; the last carries
//! `elapsed_sec()` wall-clock time, nondeterministic in C itself.  Like
//! dotinit.c's `GV_INFO` lines (see [`super::dotinit`]'s module docs) the
//! port does not emit them; this paragraph is the record.  `graphSize`
//! (ns.c:926-937) exists only to feed the first of those prints, so it has
//! no ported caller.
//!
//! `#ifdef DEBUG` bodies (`check_cycles`/`tchk`/`dump_node`/`dump_graph`/
//! `checkdfs`, ns.c:1318-1414, plus `rank2`'s :958-960 call) are not
//! compiled into the reference build at all (no `-DDEBUG`); verified by
//! grep that `check_cycles`' only call site is the `#ifdef DEBUG` one.

use std::borrow::Cow;

use crate::cgraph::model::{AttrCat, Graph};
use crate::layout::dot::state::{DotState, EdgeIx, GraphIx, VNodeId, NORMAL};
use crate::layout::{DiagLevel, LayoutCtx, LayoutFailure};

/// ns.c:42 `LENGTH(e)` — `ND_rank(aghead(e)) - ND_rank(agtail(e))`.
fn length(st: &DotState, e: EdgeIx) -> i32 {
    st.node[st.edge[e].head].rank - st.node[st.edge[e].tail].rank
}

/// ns.c:43 `SLACK(e)` — `LENGTH(e) - ED_minlen(e)`.
fn slack(st: &DotState, e: EdgeIx) -> i32 {
    length(st, e) - st.edge[e].minlen
}

/// ns.c:44 `SEQ(a, b, c)` — `a <= b && b <= c`.
fn seq(a: i32, b: i32, c: i32) -> bool {
    a <= b && b <= c
}

/// ns.c:45 `TREE_EDGE(e)` — `ED_tree_index(e) >= 0`.
fn tree_edge(st: &DotState, e: EdgeIx) -> bool {
    st.edge[e].tree_index >= 0
}

/// ns.c:55 `enum { SEARCHSIZE = 30 }` — the file-local default scan size
/// (`rank`'s fallback when `searchsize` is absent, ns.c:1037; `rank2`'s
/// when the caller passes a negative value, ns.c:975).
const SEARCHSIZE: i32 = 30;

/// ns.c:47-53 `network_simplex_ctx_t`.  C's `graph_t *G` becomes the ranked
/// graph's arena index; the rest carries C's types (`Search_size` is C
/// `int`; `S_i`/`N_edges`/`N_nodes` C `size_t`).
pub struct NetworkSimplex {
    /// `ctx->G`.
    pub g: GraphIx,
    /// `ctx->Tree_edge` — the spanning tree, in edge-add order.
    tree_edge: Vec<EdgeIx>,
    /// `ctx->S_i` — `leave_edge`'s rotating search index.
    s_i: usize,
    /// `ctx->N_edges`.
    n_edges: usize,
    /// `ctx->N_nodes`.
    n_nodes: usize,
    /// `ctx->Search_size`.
    search_size: i32,
}

/// `add_tree_edge` (ns.c:57-83).  Returns C's `0`/`-1`; the three
/// `agerrorf` texts are CONTINUE-class records.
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
    st.node[n].mark = 1; // ND_mark(n) = true
    st.node[n].tree_out.push(e);
    // `if (ND_out(n).list[ND_tree_out(n).size - 1] == 0)` (ns.c:70-73): C
    // probes the plain out list at the just-filled tree slot — the Vec
    // length is that list's extent.
    if st.node[n].out.len() < st.node[n].tree_out.len() {
        ctx.diagnostics
            .record(DiagLevel::Err, "add_tree_edge: empty outedge list\n");
        return -1;
    }
    n = st.edge[e].head;
    st.node[n].mark = 1;
    st.node[n].tree_in.push(e);
    if st.node[n].inn.len() < st.node[n].tree_in.len() {
        ctx.diagnostics
            .record(DiagLevel::Err, "add_tree_edge: empty inedge list\n");
        return -1;
    }
    0
}

/// `invalidate_path` (ns.c:90-112): walk up from `to_node` to `lca`
/// (inclusive), setting `ND_low = -1` to prune `dfs_range`'s cache.
fn invalidate_path(ctx: &mut LayoutCtx, st: &mut DotState, lca: VNodeId, to_node: VNodeId) {
    let mut to_node = to_node;
    loop {
        if st.node[to_node].low == -1 {
            break;
        }
        st.node[to_node].low = -1;
        let par = st.node[to_node].par;
        let Some(e) = par else {
            break;
        };
        if st.node[to_node].lim >= st.node[lca].lim {
            if to_node != lca {
                ctx.diagnostics
                    .record(DiagLevel::Err, "invalidate_path: skipped over LCA\n");
            }
            break;
        }
        to_node = if st.node[st.edge[e].tail].lim > st.node[st.edge[e].head].lim {
            st.edge[e].tail
        } else {
            st.edge[e].head
        };
    }
}

/// `exchange_tree_edges` (ns.c:114-143): swap the leaving tree edge `e`
/// for the entering `f` in the tree lists (C's swap-with-last elist
/// removal).
fn exchange_tree_edges(st: &mut DotState, ns: &mut NetworkSimplex, e: EdgeIx, f: EdgeIx) {
    st.edge[f].tree_index = st.edge[e].tree_index;
    debug_assert!(st.edge[e].tree_index >= 0, "ns.c:117");
    ns.tree_edge[st.edge[e].tree_index as usize] = f;
    st.edge[e].tree_index = -1;

    let mut n = st.edge[e].tail;
    // `size_t i = --ND_tree_out(n).size; for (j = 0; j <= i; j++) if
    // (list[j] == e) break; list[j] = list[i]; list[i] = NULL;`
    let i = st.node[n].tree_out.len() - 1;
    let mut j = 0;
    while j <= i {
        if st.node[n].tree_out[j] == e {
            break;
        }
        j += 1;
    }
    st.node[n].tree_out[j] = st.node[n].tree_out[i];
    st.node[n].tree_out.truncate(i);
    n = st.edge[e].head;
    let i = st.node[n].tree_in.len() - 1;
    let mut j = 0;
    while j <= i {
        if st.node[n].tree_in[j] == e {
            break;
        }
        j += 1;
    }
    st.node[n].tree_in[j] = st.node[n].tree_in[i];
    st.node[n].tree_in.truncate(i);

    let n = st.edge[f].tail;
    st.node[n].tree_out.push(f);
    let n = st.edge[f].head;
    st.node[n].tree_in.push(f);
}

/// `init_rank` (ns.c:145-177): the longest-path ranking that makes the
/// graph feasible.  C's `LIST(node_t *) Q` is a FIFO (`LIST_POP_FRONT`) —
/// the port keeps the Vec + head cursor.  Nodes can be enqueued more than
/// once when a priority is decremented to `<= 0` again (C re-pushes on
/// every such decrement), and the transcription keeps that.
fn init_rank(ctx: &mut LayoutCtx, g: &Graph, st: &mut DotState, ns: &mut NetworkSimplex) {
    let mut q: Vec<VNodeId> = Vec::with_capacity(ns.n_nodes); // LIST_RESERVE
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
        // The in/out lists are not mutated by this loop; the snapshots are
        // C's iteration order verbatim.
        // T9-C F5: index reads — the body writes ND_rank/ND_priority, but
        // never touches the in/out lists, so C's in-place walk is preserved.
        let inn_len = st.node[v].inn.len();
        for i in 0..inn_len {
            let e = st.node[v].inn[i];
            let t = st.edge[e].tail;
            st.node[v].rank = st.node[v].rank.max(st.node[t].rank + st.edge[e].minlen);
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
                // `agerr(AGPREV, "\t%s %d\n", agnameof(v), ND_priority(v))`
                // — the AGPREV continuation of the previous record
                let name = g.node(v).name.clone();
                let pri = st.node[v].priority;
                ctx.diagnostics.record_prev(&format!("\t{name} {pri}\n"));
            }
            n = st.node[v].next;
        }
    }
}

/// `leave_edge` (ns.c:179-213): scan `Tree_edge` from `S_i` (wrapping once)
/// for the most negative cut value, returning early after `Search_size`
/// candidates.  C replaces `rv` only on a strictly greater cut value, so
/// ties keep the first candidate in list order — deterministic.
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

/// `dfs_enter_outedge` (ns.c:215-246).  C's `LIST(node_t *) todo` is a
/// LIFO (`LIST_APPEND` + `LIST_POP_BACK`) — the port's Vec push/pop is
/// that exactly.
fn dfs_enter_outedge(st: &DotState, v: VNodeId, low: i32, lim: i32) -> Option<EdgeIx> {
    let mut enter: Option<EdgeIx> = None;
    let mut best_slack = i32::MAX; // C: int slack

    let mut todo: Vec<VNodeId> = vec![v];
    while !todo.is_empty() {
        // `v = LIST_POP_BACK(&todo)` — the frame is popped before processing,
        // so pushes inside the body survive as work for later iterations.
        let v = todo.pop().unwrap();

        // `for (int i = 0; (e = ND_out(v).list[i]); i++)` — T9-C F5: C walks
        // the list in place (ns.c:222); the port iterates by reference (the
        // frame's pushes go to the local `todo`, never into `st`).
        for &e in &st.node[v].out {
            if !tree_edge(st, e) {
                let h = st.edge[e].head;
                if !seq(low, st.node[h].lim, lim) {
                    let s = slack(st, e);
                    if s < best_slack || enter.is_none() {
                        enter = Some(e);
                        best_slack = s;
                    }
                }
            } else {
                let h = st.edge[e].head;
                if st.node[h].lim < st.node[v].lim {
                    todo.push(h);
                }
            }
        }
        // `for (int i = 0; (e = ND_tree_in(v).list[i]) && Slack > 0; i++)`
        for &e in &st.node[v].tree_in {
            if best_slack <= 0 {
                break;
            }
            let t = st.edge[e].tail;
            if st.node[t].lim < st.node[v].lim {
                todo.push(t);
            }
        }
    }
    enter
}

/// `dfs_enter_inedge` (ns.c:248-280) — `dfs_enter_outedge` mirrored.
fn dfs_enter_inedge(st: &DotState, v: VNodeId, low: i32, lim: i32) -> Option<EdgeIx> {
    let mut enter: Option<EdgeIx> = None;
    let mut best_slack = i32::MAX; // C: int slack

    let mut todo: Vec<VNodeId> = vec![v];
    while !todo.is_empty() {
        // `v = LIST_POP_BACK(&todo)` — popped before processing, as above.
        let v = todo.pop().unwrap();

        for &e in &st.node[v].inn {
            if !tree_edge(st, e) {
                let t = st.edge[e].tail;
                if !seq(low, st.node[t].lim, lim) {
                    let s = slack(st, e);
                    if s < best_slack || enter.is_none() {
                        enter = Some(e);
                        best_slack = s;
                    }
                }
            } else {
                let t = st.edge[e].tail;
                if st.node[t].lim < st.node[v].lim {
                    todo.push(t);
                }
            }
        }
        for &e in &st.node[v].tree_out {
            if best_slack <= 0 {
                break;
            }
            let h = st.edge[e].head;
            if st.node[h].lim < st.node[v].lim {
                todo.push(h);
            }
        }
    }
    enter
}

/// `enter_edge` (ns.c:282-297): pick the down node and search outward from
/// it.
fn enter_edge(st: &DotState, e: EdgeIx) -> Option<EdgeIx> {
    // v is the down node
    let (v, outsearch) = if st.node[st.edge[e].tail].lim < st.node[st.edge[e].head].lim {
        (st.edge[e].tail, false)
    } else {
        (st.edge[e].head, true)
    };
    if outsearch {
        dfs_enter_outedge(st, v, st.node[v].low, st.node[v].lim)
    } else {
        dfs_enter_inedge(st, v, st.node[v].low, st.node[v].lim)
    }
}

/// `init_cutvalues` (ns.c:299-303).
fn init_cutvalues(
    ctx: &mut LayoutCtx,
    st: &mut DotState,
    ns: &mut NetworkSimplex,
) -> Result<(), LayoutFailure> {
    let root = st.graph(ns.g).nlist.expect("GD_nlist (ns.c:301)");
    dfs_range_init(st, root);
    dfs_cutval(ctx, st, root, None)
}

// -- initial tight tree construction (ns.c:305-615) --------------------------

/// The arena index of C's `subtree_t`.
type SubtreeIx = usize;

/// ns.c:310-315 `subtree_t`.  C pointers become [`SubtreeIx`] arena
/// indices; `heap_index`'s "not on heap" sentinel is C's `SIZE_MAX`.
#[derive(Clone, Copy)]
struct Subtree {
    /// subtree_t.rep — some node in the tree.
    rep: VNodeId,
    /// subtree_t.size — total tight tree size.
    size: i32,
    /// subtree_t.heap_index — required to find non-min elts when merged.
    heap_index: usize,
    /// subtree_t.par — union find (`None` = C's NULL).
    par: Option<SubtreeIx>,
}

/// `on_heap` (ns.c:318-320) — is this subtree stored in an STheap?
fn on_heap(tree: &Subtree) -> bool {
    tree.heap_index != usize::MAX
}

/// C's `ND_subtree(n)` read/write (ns.c:306-308) over the port's subtree
/// slot: `set == None` reads (C compares the pointer against 0), `set ==
/// Some(ix)` writes.  C parks the pointer in `ND_par`; the port keeps
/// [`NodeInfo::subtree`] — see the module docs.
fn subtree_of(st: &mut DotState, n: VNodeId, set: Option<SubtreeIx>) -> Option<SubtreeIx> {
    if set.is_some() {
        st.node[n].subtree = set;
    }
    st.node[n].subtree
}

/// ns.c:323-328 `tst_t` — `tight_subtree_search`'s per-frame state
/// (`in_i`/`out_i` C `int` cursors, `rv` the frame's result value).
struct Tst {
    v: VNodeId,
    in_i: usize,
    out_i: usize,
    rv: i32,
}

/// `tight_subtree_search` (ns.c:331-404): grow the tight subtree at `v`,
/// iteratively (C's explicit `LIST(tst_t) todo` stack, same shape here).
/// Returns the subtree size, or C's `-1` when `add_tree_edge` failed.
fn tight_subtree_search(
    ctx: &mut LayoutCtx,
    st: &mut DotState,
    ns: &mut NetworkSimplex,
    // C's tight_subtree_search(ctx, v, st) receives the subtree record
    // itself — carried here as `st_ix`; the array only lives at
    // find_tight_subtree (ns.c:407-419)
    _subtrees: &mut [Subtree],
    v: VNodeId,
    st_ix: SubtreeIx,
) -> i32 {
    let mut rv = 1;
    // ND_subtree_set(v, st)
    subtree_of(st, v, Some(st_ix));

    let mut todo: Vec<Tst> = vec![Tst { v, in_i: 0, out_i: 0, rv: 1 }];

    while !todo.is_empty() {
        let mut updated = false;

        // `for (; (e = ND_in(top->v).list[top->in_i]); top->in_i++)`
        // T9-C F5: iterate the live list (no per-frame snapshot).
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
                todo.pop(); // LIST_DROP_BACK
                match todo.last_mut() {
                    None => rv = -1,
                    Some(parent) => parent.rv -= 1,
                }
            } else {
                todo.last_mut().unwrap().in_i = i + 1; // ++top->in_i
                let t = st.edge[e].tail;
                subtree_of(st, t, Some(st_ix));
                todo.push(Tst { v: t, in_i: 0, out_i: 0, rv: 1 });
            }
            updated = true;
        }
        if updated {
            continue;
        }

        // the ND_out half (ns.c:369-391), mirrored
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
                todo.push(Tst { v: h, in_i: 0, out_i: 0, rv: 1 });
            }
            updated = true;
        }
        if updated {
            continue;
        }

        // `const tst_t last = LIST_POP_BACK(&todo);`
        let last = todo.pop().unwrap();
        match todo.last_mut() {
            None => rv = last.rv,
            Some(parent) => parent.rv += last.rv,
        }
    }

    rv
}

/// `find_tight_subtree` (ns.c:406-417): `None` = C's NULL (the search
/// failed and freed the record).
fn find_tight_subtree(
    ctx: &mut LayoutCtx,
    st: &mut DotState,
    ns: &mut NetworkSimplex,
    subtrees: &mut Vec<Subtree>,
    v: VNodeId,
) -> Option<SubtreeIx> {
    let rv = subtrees.len();
    subtrees.push(Subtree { rep: v, size: 0, heap_index: usize::MAX, par: None });
    let size = tight_subtree_search(ctx, st, ns, subtrees, v, rv);
    if size < 0 {
        subtrees.truncate(rv); // free(rv)
        return None;
    }
    subtrees[rv].size = size;
    subtrees[rv].par = Some(rv); // rv->par = rv
    Some(rv)
}

/// `STsetFind` (ns.c:424-432) with C's path compression.
fn st_set_find(st: &mut DotState, subtrees: &mut [Subtree], n0: VNodeId) -> SubtreeIx {
    let mut s0 = subtree_of(st, n0, None).expect("ND_subtree(n0) (ns.c:426)");
    loop {
        let Some(par) = subtrees[s0].par else {
            break;
        };
        if par == s0 {
            break;
        }
        // `if (s0->par->par) { s0->par = s0->par->par; }`
        if let Some(gp) = subtrees[par].par {
            subtrees[s0].par = Some(gp);
        }
        s0 = subtrees[s0].par.unwrap();
    }
    s0
}

/// `STsetUnion` (ns.c:434-451) — works purely on `subtree_t` records; the
/// node→subtree mapping was resolved by the callers' `st_set_find`.
fn st_set_union(_st: &mut DotState, subtrees: &mut [Subtree], s0: SubtreeIx, s1: SubtreeIx) -> SubtreeIx {
    // C's two root ladders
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
        return r0; // safety code but shouldn't happen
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

/// `inter_tree_edge_search` (ns.c:454-525): find the tightest edge to
/// another tree incident on the given tree.  C's per-frame `state_t`
/// (`v`, `ts`, `from`, `out_i`, `in_i`), LIFO todo.
fn inter_tree_edge_search(st: &mut DotState, subtrees: &mut [Subtree], v: VNodeId) -> Option<EdgeIx> {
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
                todo.pop(); // LIST_DROP_BACK
                continue;
            }
        }

        let mut updated = false;

        // `for (; (e = ND_out(s->v).list[s->out_i]) != NULL; ++s->out_i)`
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
                        i += 1; // do not search back in tree
                        continue;
                    }
                    b = Some((h, i));
                    break;
                }
                let h = st.edge[e].head;
                if st_set_find(st, subtrees, h) != s.ts {
                    // encountered candidate edge
                    if best.is_none() || slack(st, e) < slack(st, best.unwrap()) {
                        best = Some(e);
                    }
                }
                // else ignore non-tree edge between nodes in the same tree
                i += 1;
            }
            todo.last_mut().unwrap().out_i = i;
            b
        };
        if let Some((h, i)) = branch {
            // search forward in tree
            let ts = st_set_find(st, subtrees, h);
            let from = todo.last().unwrap().v;
            todo.last_mut().unwrap().out_i = i + 1; // ++s->out_i (before push)
            todo.push(State { v: h, ts, from: Some(from), out_i: 0, in_i: 0 });
            updated = true;
        }
        if updated {
            continue;
        }

        // the following code must mirror the above, but for in-edges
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
            todo.push(State { v: t, ts, from: Some(from), out_i: 0, in_i: 0 });
            updated = true;
        }
        if updated {
            continue;
        }

        todo.pop(); // LIST_DROP_BACK
    }

    best
}

/// `inter_tree_edge` (ns.c:527-530).
fn inter_tree_edge(st: &mut DotState, subtrees: &mut [Subtree], tree: SubtreeIx) -> Option<EdgeIx> {
    let rep = subtrees[tree].rep;
    inter_tree_edge_search(st, subtrees, rep)
}

/// `STheapify` (ns.c:534-550) over the shared `tree` array (`heap->elt`)
/// with the shrinking `heap->size`.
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
                break; // the do-while's `i < heap->size` condition
            }
        } else {
            break;
        }
    }
}

/// `STbuildheap` (ns.c:552-560) on the shared array.
fn st_build_heap(tree: &mut [SubtreeIx], subtrees: &mut [Subtree], heap_size: usize) {
    for i in 0..heap_size {
        subtrees[tree[i]].heap_index = i;
    }
    // `for (size_t i = heap->size / 2; i != SIZE_MAX; i--)` — down to and
    // including 0.
    for i in (0..=heap_size / 2).rev() {
        st_heapify(tree, subtrees, heap_size, i);
    }
}

/// `STextractmin` (ns.c:562-574): the minimum leaves the heap (`heap_index`
/// → SIZE_MAX) and the last slot's element moves to the root — C's in-place
/// shuffle on the shared array.
fn st_extract_min(
    tree: &mut [SubtreeIx],
    subtrees: &mut [Subtree],
    heap_size: &mut usize,
) -> SubtreeIx {
    let rv = tree[0];
    subtrees[rv].heap_index = usize::MAX; // mark this as not participating
    let last = tree[*heap_size - 1];
    tree[0] = last;
    subtrees[last].heap_index = 0;
    tree[*heap_size - 1] = rv; /* needed to free storage later */
    *heap_size -= 1;
    st_heapify(tree, subtrees, *heap_size, 0);
    rv
}

/// `tree_adjust` (ns.c:576-591): shift the subtree at `v` by `delta`.
/// C recurses (`from` is the node to skip); so does the port — depth
/// bounded by the tree size, C burns the same stack.
fn tree_adjust(st: &mut DotState, v: VNodeId, from: Option<VNodeId>, delta: i32) {
    st.node[v].rank += delta;
    // T9-C F5: per-element index reads — the recursive callee needs &mut,
    // but only writes ND_rank, so the tree lists it walks are stable.
    let tin_len = st.node[v].tree_in.len();
    for i in 0..tin_len {
        let e = st.node[v].tree_in[i];
        let w = st.edge[e].tail;
        if Some(w) != from {
            tree_adjust(st, w, Some(v), delta);
        }
    }
    let tout_len = st.node[v].tree_out.len();
    for i in 0..tout_len {
        let e = st.node[v].tree_out[i];
        let w = st.edge[e].head;
        if Some(w) != from {
            tree_adjust(st, w, Some(v), delta);
        }
    }
}

/// `merge_trees` (ns.c:593-615) — `e` is the entering tree edge.  `None` =
/// C's NULL (`add_tree_edge` failed).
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
        // move t0
        let delta = slack(st, e);
        if delta != 0 {
            tree_adjust(st, subtrees[t0].rep, None, delta);
        }
    } else {
        // move t1
        let delta = -slack(st, e);
        if delta != 0 {
            tree_adjust(st, subtrees[t1].rep, None, delta);
        }
    }
    if add_tree_edge(ctx, st, ns, e) != 0 {
        return None;
    }
    Some(st_set_union(st, subtrees, t0, t1))
}

/// `feasible_tree` (ns.c:622-672).  Returns C's `int` (0 ok; 1 graph not
/// connected; 2 something seriously wrong) — both rank.c callers discard
/// it, as C does.
fn feasible_tree(
    ctx: &mut LayoutCtx,
    st: &mut DotState,
    ns: &mut NetworkSimplex,
) -> Result<i32, LayoutFailure> {
    let mut error = 0;

    // initialization: ND_subtree_set(n, 0)
    let mut n = st.graph(ns.g).nlist;
    while let Some(v) = n {
        st.node[v].subtree = None;
        n = st.node[v].next;
    }

    let mut subtrees: Vec<Subtree> = Vec::new();
    // `subtree_t **tree = gv_calloc(ctx->N_nodes, …)` — the STheap array;
    // only `subtree_count` slots fill.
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
        // incrementally merge subtrees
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

    // `end:` — free(heap), free(tree[i])…: the arena and array drop here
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

/// `treeupdate` (ns.c:675-689): walk up from `v` to the LCA with `w`,
/// adjusting cut values.
fn treeupdate(st: &mut DotState, mut v: VNodeId, w: VNodeId, cutvalue: i32, dir: bool) -> VNodeId {
    while !seq(st.node[v].low, st.node[w].lim, st.node[v].lim) {
        let e = st.node[v].par.expect("ND_par(v) (ns.c:677)");
        let d = if st.edge[e].tail == v { dir } else { !dir };
        if d {
            st.edge[e].cutvalue += cutvalue;
        } else {
            st.edge[e].cutvalue -= cutvalue;
        }
        v = if st.node[st.edge[e].tail].lim > st.node[st.edge[e].head].lim {
            st.edge[e].tail
        } else {
            st.edge[e].head
        };
    }
    v
}

/// `rerank` (ns.c:691-702): shift `v`'s whole subtree.  Recursive like C.
fn rerank(st: &mut DotState, v: VNodeId, delta: i32) {
    st.node[v].rank -= delta;
    // T9-C F5: per-element index reads — the recursive callee needs &mut st
    // (it writes ND_rank only, so the tree lists stay stable, as in C).
    let tout_len = st.node[v].tree_out.len();
    for i in 0..tout_len {
        let e = st.node[v].tree_out[i];
        if Some(e) != st.node[v].par {
            let h = st.edge[e].head;
            rerank(st, h, delta);
        }
    }
    let tin_len = st.node[v].tree_in.len();
    for i in 0..tin_len {
        let e = st.node[v].tree_in[i];
        if Some(e) != st.node[v].par {
            let t = st.edge[e].tail;
            rerank(st, t, delta);
        }
    }
}

/// `update` (ns.c:707-746): `e` is the tree edge that is leaving and `f`
/// the nontree edge that is entering; compute new cut values, ranks, and
/// exchange them.  Returns C's `int` (`0`, or `2` on the mismatched-LCA
/// error whose code both callers discard).
fn update(
    ctx: &mut LayoutCtx,
    st: &mut DotState,
    ns: &mut NetworkSimplex,
    e: EdgeIx,
    f: EdgeIx,
) -> Result<i32, LayoutFailure> {
    let delta = slack(st, f);
    // "for (v = in nodes in tail side of e) do ND_rank(v) -= delta;"
    if delta > 0 {
        let et = st.edge[e].tail;
        let eh = st.edge[e].head;
        let s = st.node[et].tree_in.len() + st.node[et].tree_out.len();
        if s == 1 {
            rerank(st, et, delta);
        } else {
            let s = st.node[eh].tree_in.len() + st.node[eh].tree_out.len();
            if s == 1 {
                rerank(st, eh, -delta);
            } else if st.node[et].lim < st.node[eh].lim {
                rerank(st, et, delta);
            } else {
                rerank(st, eh, -delta);
            }
        }
    }

    let cutvalue = st.edge[e].cutvalue;
    let (ft, fh) = (st.edge[f].tail, st.edge[f].head);
    let lca = treeupdate(st, ft, fh, cutvalue, true);
    if treeupdate(st, fh, ft, cutvalue, false) != lca {
        ctx.diagnostics
            .record(DiagLevel::Err, "update: mismatched lca in treeupdates\n");
        return Ok(2);
    }

    // invalidate paths from LCA till affected nodes:
    let lca_low = st.node[lca].low;
    invalidate_path(ctx, st, lca, fh);
    invalidate_path(ctx, st, lca, ft);

    st.edge[f].cutvalue = -cutvalue;
    st.edge[e].cutvalue = 0;
    exchange_tree_edges(st, ns, e, f);
    let par = st.node[lca].par;
    dfs_range(st, lca, par, lca_low);
    Ok(0)
}

/// `scan_and_normalize` (ns.c:748-761): shift every rank so the minimum
/// NORMAL node sits at 0; returns the (shifted) max.  C's
/// `INT_MAX`/`INT_MIN` sentinels preserved.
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
        st.node[v].rank -= minrank;
        n = st.node[v].next;
    }
    maxrank - minrank
}

/// `reset_lists` (ns.c:763-765).
fn reset_lists(ns: &mut NetworkSimplex) {
    ns.tree_edge.clear(); // LIST_FREE(&ctx->Tree_edge)
}

/// `freeTreeList` (ns.c:767-776).
fn free_tree_list(st: &mut DotState, ns: &mut NetworkSimplex, g: GraphIx) {
    let mut n = st.graph(g).nlist;
    while let Some(v) = n {
        st.node[v].tree_in.clear(); // free_list(ND_tree_in(n))
        st.node[v].tree_out.clear();
        st.node[v].mark = 0; // ND_mark(n) = false
        n = st.node[v].next;
    }
    reset_lists(ns);
}

/// `LR_balance` (ns.c:778-796).
fn lr_balance(st: &mut DotState, ns: &mut NetworkSimplex) {
    for &e in &ns.tree_edge {
        if st.edge[e].cutvalue == 0 {
            let Some(f) = enter_edge(st, e) else {
                continue;
            };
            let delta = slack(st, f);
            if delta <= 1 {
                continue;
            }
            let (et, eh) = (st.edge[e].tail, st.edge[e].head);
            if st.node[et].lim < st.node[eh].lim {
                rerank(st, et, delta / 2);
            } else {
                rerank(st, eh, -delta / 2);
            }
        }
    }
    let g = ns.g;
    free_tree_list(st, ns, g);
}

/// `decreasingrankcmpf` (ns.c:798-808): descending by rank.
///
/// # Order analysis (design §8 risk 1)
///
/// The comparator reads only `ND_rank`; ties return 0 and are REACHABLE
/// (every rank with two nodes ties).  C sorts with `LIST_SORT` →
/// `gv_list_sort_` → `qsort` (util/list.c:355-367).  On the reference
/// build's libc (Ubuntu glibc 2.43), `qsort` is the stable mergesort
/// reinstated by commit 84c49d5c88c ("stdlib: Reinstate stable mergesort
/// implementation on qsort", glibc 2.39): element size 8 ≤ 32 takes
/// `msort_with_tmp`'s direct path, the merge takes the LEFT half on
/// `cmp(...) <= 0`, and the heapsort fallback fires only on malloc failure
/// — so **equal-rank nodes keep their pre-sort (`GD_nlist`) order**.  The
/// port's [`Vec::sort_by`] is stable, reproducing that order exactly.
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

/// `increasingrankcmpf` (ns.c:810-812) — `-decreasingrankcmpf`.
fn increasingrankcmpf(st: &DotState, n0: VNodeId, n1: VNodeId) -> std::cmp::Ordering {
    decreasingrankcmpf(st, n0, n1).reverse()
}

/// `TB_balance` (ns.c:814-888).
fn tb_balance(g: &Graph, st: &mut DotState, ns: &mut NetworkSimplex) {
    let mut adj = 0;

    let maxrank = scan_and_normalize(st, ns);
    debug_assert!(maxrank >= 0, "ns.c:823 assert(Maxrank >= 0)");

    // `int *nrank = gv_calloc((size_t)Maxrank + 1, sizeof(int));`
    let mut nrank = vec![0i32; (maxrank + 1) as usize];

    // `if ((s = agget(ctx->G, "TBbalance")))` — declared attribute (possibly
    // empty); `streq` against "min"/"max".  (The attr read is hoisted so no
    // scrutinee temporary holds a borrow of `st` across the mutations.)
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

    // `LIST(node_t *) Tree_node` — every node in nlist order, then the
    // stable rank sort (see `decreasingrankcmpf`'s order analysis).
    let mut tree_node: Vec<VNodeId> = Vec::with_capacity(ns.n_nodes);
    let mut n = st.graph(ns.g).nlist;
    while let Some(v) = n {
        tree_node.push(v);
        n = st.node[v].next;
    }
    if adj > 1 {
        tree_node.sort_by(|&a, &b| decreasingrankcmpf(st, a, b));
    } else {
        tree_node.sort_by(|&a, &b| increasingrankcmpf(st, a, b));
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
        let mut inweight = 0;
        let mut outweight = 0;
        let mut low = 0;
        let mut high = maxrank;
        // T9-C F5: index reads (the body writes ND_rank and clears the
        // tree lists — never these in/out lists).
        let inn_len = st.node[n].inn.len();
        for i in 0..inn_len {
            let e = st.node[n].inn[i];
            inweight += st.edge[e].weight;
            low = low.max(st.node[st.edge[e].tail].rank + st.edge[e].minlen);
        }
        let out_len = st.node[n].out.len();
        for i in 0..out_len {
            let e = st.node[n].out[i];
            outweight += st.edge[e].weight;
            high = high.min(st.node[st.edge[e].head].rank - st.edge[e].minlen);
        }
        if low < 0 {
            low = 0; // vnodes can have ranks < 0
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
        st.node[n].tree_in.clear(); // free_list(ND_tree_in(n))
        st.node[n].tree_out.clear();
        st.node[n].mark = 0; // ND_mark(n) = false
    }
}

/// `init_graph` (ns.c:890-921): count, clear marks, zero priorities, reset
/// the tree bookkeeping, and report feasibility.  Returns C's `bool
/// feasible`.
fn init_graph(st: &mut DotState, ns: &mut NetworkSimplex, g: GraphIx) -> bool {
    ns.tree_edge = Vec::new();
    let mut n = st.graph(g).nlist;
    while let Some(v) = n {
        st.node[v].mark = 0;
        ns.n_nodes += 1;
        ns.n_edges += st.node[v].out.len();
        n = st.node[v].next;
    }

    ns.tree_edge.reserve(ns.n_nodes); // LIST_RESERVE(&ctx->Tree_edge, N_nodes)

    let mut feasible = true;
    let mut n = st.graph(g).nlist;
    while let Some(v) = n {
        st.node[v].priority = 0;
        // T9-C F5: index reads — the body resets cut values and REPLACES the
        // tree Vecs (never the in/out lists being read).
        let inn_len = st.node[v].inn.len();
        for i in 0..inn_len {
            let e = st.node[v].inn[i];
            st.node[v].priority += 1;
            st.edge[e].cutvalue = 0;
            st.edge[e].tree_index = -1;
            if st.node[st.edge[e].head].rank - st.node[st.edge[e].tail].rank
                < st.edge[e].minlen
            {
                feasible = false;
            }
        }
        // `ND_tree_in(n).list = gv_calloc(i + 1, …); ND_tree_in(n).size = 0;`
        // — fresh tree lists per call; the +1 NULL slot is the Vec's slack.
        let out_len = st.node[v].out.len();
        st.node[v].tree_in = Vec::with_capacity(inn_len + 1);
        st.node[v].tree_out = Vec::with_capacity(out_len + 1);
        n = st.node[v].next;
    }
    feasible
}

/// `rank2` (ns.c:951-1027): apply the network simplex to rank the nodes of
/// a graph.  Returns C's `int` — 0 successful, 1 graph not connected, 2
/// something seriously wrong (`rank1`/`dot2_rank` discard it, as C does;
/// `position.c:142-144` reads it at T5).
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
    };

    // `#ifdef DEBUG check_cycles(g); #endif` (ns.c:958-960) — DEBUG is not
    // defined in the reference build (module docs).
    // `if (Verbose) { graphSize…; fprintf(…); start_timer(); }` — the
    // unported Verbose trace channel (module docs).

    let feasible = init_graph(st, &mut ns, gi);
    if !feasible {
        init_rank(ctx, g, st, &mut ns);
    }

    ns.search_size = if search_size >= 0 { search_size } else { SEARCHSIZE };

    {
        let err = feasible_tree(ctx, st, &mut ns)?;
        if err != 0 {
            free_tree_list(st, &mut ns, gi);
            return Ok(err);
        }
    }
    if maxiter <= 0 {
        free_tree_list(st, &mut ns, gi);
        return Ok(0);
    }

    while let Some(e) = leave_edge(st, &mut ns) {
        // C dereferences `f` unconditionally in `update`; NULL here would be
        // C's own crash — the unreachable-guard translation (DEV-009).
        let f = enter_edge(st, e).expect("enter_edge (ns.c:990)");
        let err = update(ctx, st, &mut ns, e, f)?;
        if err != 0 {
            free_tree_list(st, &mut ns, gi);
            return Ok(err);
        }
        iter += 1;
        // `if (Verbose && iter % 100 == 0) { … }` — unported trace (module
        // docs).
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
    // `if (Verbose) { … "%s%… nodes %… edges %d iter %.2f sec\n" }` —
    // unported trace (module docs).
    Ok(0)
}

/// `rank` (ns.c:1029-1040): `rank2` with the `searchsize` attribute read
/// (`atoi`; absent → `SEARCHSIZE`).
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

// -- cut values (ns.c:1042-1159) ---------------------------------------------

/// `x_cutval` (ns.c:1043-1070): set cut value of `f`, assuming values of
/// edges on one side were already set.  The two `sadd_overflow` guards are
/// ABORT class (agerrorf + graphviz_exit) — carried as `Err`, so no sink
/// record or other ctx use exists here.
fn x_cutval(_ctx: &mut LayoutCtx, st: &mut DotState, f: EdgeIx) -> Result<(), LayoutFailure> {
    // set v to the node on the side of the edge already searched
    let (v, dir) = if st.node[st.edge[f].tail].par == Some(f) {
        (st.edge[f].tail, 1)
    } else {
        (st.edge[f].head, -1)
    };

    let mut sum = 0i32;
    for &e in &st.node[v].out {
        match sum.checked_add(x_val(st, e, v, dir)) {
            Some(s) => sum = s,
            None => {
                return Err(LayoutFailure::Aborted {
                    // no format arguments in C's literal (ns.c:1061) —
                    // Borrowed
                    message: Cow::Borrowed("overflow when computing edge weight sum\n"),
                    anchor: "ns.c:1061",
                });
            }
        }
    }
    for &e in &st.node[v].inn {
        match sum.checked_add(x_val(st, e, v, dir)) {
            Some(s) => sum = s,
            None => {
                return Err(LayoutFailure::Aborted {
                    // no format arguments in C's literal (ns.c:1066) —
                    // Borrowed
                    message: Cow::Borrowed("overflow when computing edge weight sum\n"),
                    anchor: "ns.c:1066",
                });
            }
        }
    }
    st.edge[f].cutvalue = sum;
    Ok(())
}

/// `x_val` (ns.c:1072-1108).
fn x_val(st: &DotState, e: EdgeIx, v: VNodeId, dir: i32) -> i32 {
    let other = if st.edge[e].tail == v {
        st.edge[e].head
    } else {
        st.edge[e].tail
    };
    let (f, mut rv) = if !seq(st.node[v].low, st.node[other].lim, st.node[v].lim) {
        (1, st.edge[e].weight)
    } else {
        // f = 0; rv = TREE_EDGE(e) ? ED_cutvalue(e) : 0; rv -= ED_weight(e)
        let base = if tree_edge(st, e) { st.edge[e].cutvalue } else { 0 };
        (0, base - st.edge[e].weight)
    };
    let mut d = if dir > 0 {
        if st.edge[e].head == v {
            1
        } else {
            -1
        }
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

/// ns.c:1112-1118 `state_t` — `dfs_cutval`'s per-frame state.
struct CutvalState {
    v: VNodeId,
    par: Option<EdgeIx>,
    out_i: usize,
    in_i: usize,
}

/// `dfs_cutval` (ns.c:1110-1159): set the cut values below `v` in the
/// spanning tree, iteratively (C's explicit `LIST(state_t) todo`).
fn dfs_cutval(
    ctx: &mut LayoutCtx,
    st: &mut DotState,
    v: VNodeId,
    par: Option<EdgeIx>,
) -> Result<(), LayoutFailure> {
    let mut todo: Vec<CutvalState> = vec![CutvalState { v, par, out_i: 0, in_i: 0 }];

    while !todo.is_empty() {
        let mut updated = false;

        // `for (; (e = ND_tree_out(top->v).list[top->out_i]); ++top->out_i)`
        let branch = {
            let top = todo.last().unwrap();
            let list = &st.node[top.v].tree_out;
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
            todo.last_mut().unwrap().out_i = i + 1; // ++top->out_i
            todo.push(CutvalState { v: h, par: Some(e), out_i: 0, in_i: 0 });
            updated = true;
        }
        if updated {
            continue;
        }

        // the ND_tree_in half (ns.c:1140-1147), mirrored
        let branch = {
            let top = todo.last().unwrap();
            let list = &st.node[top.v].tree_in;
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
            todo.push(CutvalState { v: t, par: Some(e), out_i: 0, in_i: 0 });
            updated = true;
        }
        if updated {
            continue;
        }

        let top = todo.pop().unwrap(); // LIST_DROP_BACK
        if let Some(par) = top.par {
            x_cutval(ctx, st, par)?;
        }
    }

    Ok(())
}

// -- DFS ranges (ns.c:1161-1316) ---------------------------------------------

/// ns.c:1162-1168 `dfs_state_t` — `dfs_range*`'s per-frame state.
#[derive(Clone, Copy)]
struct DfsState {
    v: VNodeId,
    par: Option<EdgeIx>,
    lim: i32,
    tree_out_i: usize,
    tree_in_i: usize,
}

/// `dfs_range_init` (ns.c:1176-1237): initialize `ND_par`/`ND_low`/`ND_lim`
/// over the tree nodes such that `ND_par(n)` is the parent tree edge,
/// `ND_low(n)` the min DFS index in the sub-tree (>= 1) and `ND_lim(n)` the
/// max.  Returns `lim + 1` like C.
fn dfs_range_init(st: &mut DotState, v: VNodeId) -> i32 {
    let mut lim = 0;

    st.node[v].par = None;
    st.node[v].low = 1;
    let mut todo: Vec<DfsState> = vec![DfsState { v, par: None, lim: 1, tree_out_i: 0, tree_in_i: 0 }];

    while !todo.is_empty() {
        let mut pushed_new = false;

        // `while (ND_tree_out(s->v).list[s->tree_out_i])` — the cursor
        // advances past every examined edge, including on push.
        let branch = {
            let s = todo.last().unwrap();
            let list = &st.node[s.v].tree_out;
            let mut i = s.tree_out_i;
            let mut b = None;
            while i < list.len() {
                let e = list[i];
                i += 1;
                if Some(e) != s.par {
                    b = Some((e, i));
                    break;
                }
            }
            todo.last_mut().unwrap().tree_out_i = i;
            b
        };
        if let Some((e, _)) = branch {
            let n = st.edge[e].head;
            let s_lim = todo.last().unwrap().lim;
            st.node[n].par = Some(e);
            st.node[n].low = s_lim;
            todo.push(DfsState { v: n, par: Some(e), lim: s_lim, tree_out_i: 0, tree_in_i: 0 });
            pushed_new = true;
        }
        if pushed_new {
            continue;
        }

        // the ND_tree_in ladder (ns.c:1207-1219), mirrored
        let branch = {
            let s = todo.last().unwrap();
            let list = &st.node[s.v].tree_in;
            let mut i = s.tree_in_i;
            let mut b = None;
            while i < list.len() {
                let e = list[i];
                i += 1;
                if Some(e) != s.par {
                    b = Some((e, i));
                    break;
                }
            }
            todo.last_mut().unwrap().tree_in_i = i;
            b
        };
        if let Some((e, _)) = branch {
            let n = st.edge[e].tail;
            let s_lim = todo.last().unwrap().lim;
            st.node[n].par = Some(e);
            st.node[n].low = s_lim;
            todo.push(DfsState { v: n, par: Some(e), lim: s_lim, tree_out_i: 0, tree_in_i: 0 });
            pushed_new = true;
        }
        if pushed_new {
            continue;
        }

        let s = todo.pop().unwrap(); // LIST_DROP_BACK
        st.node[s.v].lim = s.lim; // ND_lim(s->v) = s->lim
        lim = s.lim;
        if let Some(parent) = todo.last_mut() {
            parent.lim = lim + 1;
        }
    }

    lim + 1
}

/// `dfs_range` (ns.c:1242-1316): incrementally update the DFS range
/// attributes.  Same ladder as `dfs_range_init` plus the valid-cache early
/// return (`ND_par(v) == par && ND_low(v) == low`) and the cached-child
/// branch (`ND_par(n) == e && ND_low(n) == s->lim` → steal `ND_lim(n)+1`).
fn dfs_range(st: &mut DotState, v: VNodeId, par: Option<EdgeIx>, low: i32) -> i32 {
    let mut lim = 0;

    if st.node[v].par == par && st.node[v].low == low {
        return st.node[v].lim + 1;
    }

    st.node[v].par = par;
    st.node[v].low = low;
    let mut todo: Vec<DfsState> = vec![DfsState { v, par, lim: low, tree_out_i: 0, tree_in_i: 0 }];

    while !todo.is_empty() {
        let mut processed_child = false;

        let branch = {
            let s = todo.last().unwrap();
            let list = &st.node[s.v].tree_out;
            let mut i = s.tree_out_i;
            let mut b = None;
            while i < list.len() {
                let e = list[i];
                i += 1;
                if Some(e) != s.par {
                    b = Some((e, i));
                    break;
                }
            }
            todo.last_mut().unwrap().tree_out_i = i;
            b
        };
        if let Some((e, _)) = branch {
            let n = st.edge[e].head;
            let s_lim = todo.last().unwrap().lim;
            if st.node[n].par == Some(e) && st.node[n].low == s_lim {
                todo.last_mut().unwrap().lim = st.node[n].lim + 1;
            } else {
                st.node[n].par = Some(e);
                st.node[n].low = s_lim;
                todo.push(DfsState { v: n, par: Some(e), lim: s_lim, tree_out_i: 0, tree_in_i: 0 });
            }
            processed_child = true;
        }
        if processed_child {
            continue;
        }

        let branch = {
            let s = todo.last().unwrap();
            let list = &st.node[s.v].tree_in;
            let mut i = s.tree_in_i;
            let mut b = None;
            while i < list.len() {
                let e = list[i];
                i += 1;
                if Some(e) != s.par {
                    b = Some((e, i));
                    break;
                }
            }
            todo.last_mut().unwrap().tree_in_i = i;
            b
        };
        if let Some((e, _)) = branch {
            let n = st.edge[e].tail;
            let s_lim = todo.last().unwrap().lim;
            if st.node[n].par == Some(e) && st.node[n].low == s_lim {
                todo.last_mut().unwrap().lim = st.node[n].lim + 1;
            } else {
                st.node[n].par = Some(e);
                st.node[n].low = s_lim;
                todo.push(DfsState { v: n, par: Some(e), lim: s_lim, tree_out_i: 0, tree_in_i: 0 });
            }
            processed_child = true;
        }
        if processed_child {
            continue;
        }

        let s = todo.pop().unwrap();
        st.node[s.v].lim = s.lim;
        lim = s.lim;
        if let Some(parent) = todo.last_mut() {
            parent.lim = lim + 1;
        }
    }

    lim + 1
}
