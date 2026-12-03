//! `mincross.c` (1794 lines) — crossing minimization: the rank lists, the
//! initial BFS ordering, the flat-edge cycle breaking, the median/transpose
//! iteration, and the cluster expansion driver.
//!
//! # UNWIRED at T4 (scaffold)
//!
//! This module is a **scaffold against the T3-frozen [`DotState`] schema**;
//! nothing calls it yet.  Wiring, at T4 integration, is exactly:
//! `dotinit.c:312`'s `dot_mincross(g)` call ([`dot_mincross`], rc != 0
//! propagates), the `expand_cluster` stub flip (cluster.rs:414-593 currently
//! calls its own `unimplemented!` scaffolds; they must re-point at
//! [`allocate_ranks`]/[`build_ranks`]/[`install_in_rank`]/[`enqueue_neighbors`]
//! and thread the [`Mcc`] through), and the `class2` consumption that comes
//! with it.  The `pub` surface here is exactly C's non-static set
//! (`dot_mincross`, `save_vlist`, `rec_save_vlists`, `rec_reset_vlists`,
//! `allocate_ranks`, `install_in_rank`, `build_ranks`, `enqueue_neighbors`)
//! plus [`check_label_order`], which flat.c:332 (T6) calls; everything else
//! is `static` in C and private here.
//!
//! # The `Mcc` table — C's file statics
//!
//! mincross.c:159-166 is a block of file statics; per RULEBOOK §1 they become
//! fields of [`Mcc`], created by [`dot_mincross`] and threaded through the
//! calls (an explicit stand-in for C's implicit module scope):
//! `MinQuit`/`MaxIter` (`MaxIter` is the globals.h:64 process global —
//! mincross_options writes it, mincross reads it), `Root`,
//! `GlobalMinRank`/`GlobalMaxRank`, `TE_list`/`TI_list` (mincross.c:164-165),
//! `ReMincross`.
//!
//! # The rank-window model (C's `GD_rank(subg)[r].v` aliasing)
//!
//! C points a cluster's `rank_t.v` **into the root's allocated array**
//! (`merge_ranks`, cluster.c:242 `GD_rank(subg)[r].v = GD_rank(root)[r].v +
//! ipos`; re-established per rank by `rec_reset_vlists`, mincross.c:951-952),
//! so `exchange`/`flat_reorder`/`restore_best` mutate the root's array while
//! the cluster code reads it live.  The T3 copy in cluster.rs:351-360 is a
//! snapshot that goes stale the moment mincross reorders.  This module owns
//! the model: [`Mcc::vwin`] maps `(graph, rank) → (storage graph, base)` and
//! every C `GD_rank(g)[r].v[i]` here goes through [`Mcc::v_get`]/[`Mcc::v_set`]
//! — the root's window is its own array with base = C's advanced `v` pointer
//! (init_mccomp, mincross.c:429), a cluster's window is the root's array at
//! its `ipos` (installed by [`install_windows`] right after
//! `expand_cluster` returns, i.e. before `flat_breakcycles`/`flat_reorder`
//! can touch it, and refreshed by [`rec_reset_vlists`]).
//!
//! # Failure classes (DEV-009), verified against C's control flow
//!
//! * mincross.c:346 `removing empty cluster` — `agwarningf`, then the scan
//!   continues (the memmove shrink is the *success* path): CONTINUE, a
//!   [`DiagLevel::Warn`] record.
//! * mincross.c:501 `ordering '%s' not recognized for node '%s'.` —
//!   `agerrorf` inside `do_ordering_for_nodes`'s per-node loop; the next
//!   statement is the loop's closing brace, i.e. **continue with the next
//!   node**: CONTINUE, an [`DiagLevel::Err`] record.
//! * mincross.c:524 `ordering '%s' not recognized.` — `agerrorf` in
//!   `ordered_edges`; it falls out of the if/else chain and the (void)
//!   function returns: CONTINUE, an [`DiagLevel::Err`] record.
//! * mincross.c:1157/:1177/:1183/:1188 `install_in_rank, line %d: …` — each
//!   is immediately followed by `return -1`, which `build_ranks` propagates
//!   to `dot_mincross`'s `rc = -1` and dotinit.c:312's `return rc` (exit 1,
//!   zero stdout): ABORT — [`LayoutFailure::Aborted`].  C renders the format
//!   arguments at abort time (`__LINE__` is a compile-time constant and the
//!   `%s`s are `agnameof` spellings), so each port site carries the rendered
//!   bytes as `Cow::Owned` (see the four sites).
//! * mincross.c:1726 (the `virtual_weight` overflow) is class2.rs:45-56 per
//!   pre-ruling T4-R1 — `virtual_weight` **stays hosted there** (its only C
//!   caller is class2.c:92).  There is no call site in this file; importing
//!   it would fail on visibility (it is a private `fn`), so the T4-R1
//!   pointer is documentation, not a `use`.
//!
//! On the ABORT path C still runs `cleanup2` (dot_mincross's `goto done`,
//! mincross.c:365-402) before returning -1; the port's `Err` propagation
//! skips it — equivalent because the abort emits nothing (zero stdout,
//! exit 1) and `cleanup2` raises no diagnostic, only Verbose traces.
//!
//! # Documented-unported channels
//!
//! * The `if (Verbose) fprintf(stderr, …)` sites — mincross.c:726 (pass
//!   progress), :822 (merge2 short rank), :867 (crossings + elapsed_sec),
//!   :1014 (`start_timer`) — are the pre-ruling T2-R1 unported trace
//!   channel: never emitted here.  The *side effects* under those guards
//!   (merge2:823-826's `n = i; break;`) are ported.
//! * The `#ifdef DEBUG` bodies — check_order (mincross.c:1734-1747),
//!   check_vlists (:1765-1783), node_in_root_vlist (:1785-1793), and
//!   install_in_rank's nlist-membership assert (:1166-1175) — are not
//!   compiled in the reference build and are not ported.
//!
//! # Frozen-schema stand-ins (each also a report schema_gap)
//!
//! * `ND_mval` (types.h:508, field :466) — now the real
//!   [`DotState::NodeInfo::mval`] field (the T5-R16 promotion); [`Mcc::mval`]
//!   is the thin accessor over it.
//! * `ND_has_port` (types.h:495, field :440) — now the real
//!   [`DotState::NodeInfo::has_port`] field: `common_init_edge`'s
//!   tailport/headport parsing writes it (utils.c:555/:563, wired at the T6
//!   integration), sameport.c:188 re-sets it post-mincross.
//! * `port.order` (types.h:58 `unsigned char`, "for mincross") — now the
//!   real `Port.order` field; chkPort's value half stays render-side (the
//!   boundary debt below), so the fast path reads C's zero fill.
//! * `ND_alg` (types.h:484) — set by flat.c:183 (T6); [`check_label_order`]
//!   takes the gate as a caller-supplied predicate.
//! * `realFillRanks`'s rank-filler nodes (mincross.c:988-999) are real
//!   model nodes created after parsing ([`real_fill_ranks`]): `add_node`
//!   appends to the node table and installs the dict images (`agsubnode`'s
//!   ancestor walk), and `removeFill` truncates the table again — see the
//!   helper docs.
//!
//! # Boundary debt — port-aware crossing evaluation's value half
//!
//! The *bit* half is live since the T6 integration: `rcross`'s has_port
//! arms (mincross.c:1532-1538) fire on the real `ND_has_port`, and
//! `VAL(node, port)` (mincross.c:1611) reads the real `port.order` — both
//! through [`local_cross`] and [`port_order`].  What still stands in is
//! chkPort's *value* half: for a non-empty tailport/headport, C resolves a
//! defined port (boundary point + order, shapes.c:2865/:2871) where the
//! fast path carries the zero record, so port-aware crossing evaluation
//! consumes C's zero fill where C consumes resolved values.  Unobservable
//! today, on evidence: canon prints neither positions nor orderings (the
//! fuzz pool's `tailport=ne` seeds stay byte-identical), and the corpus has
//! zero tailport/headport files (scan-verified).  Numerically the zero
//! ports make `local_cross` return 0 — C's arms-not-taken value — so the
//! live arms cannot flip a ranking on zero data.  chkPort's value half is
//! T7a's attach work; it must land before any position-bearing surface
//! (-Tplain/-Tsvg) consumes a port-carrying graph.

// The phase entry points are complete but UNWIRED at T4 (module docs): the
// dead-code analysis cannot see the integration callers, so the module opts
// out.
#![allow(dead_code, reason = "module transcribed from C; unwired shapes kept for parity")]

use std::borrow::Cow;

use crate::cgraph::model::{AttrCat, Graph};
use crate::layout::dot::class2;
use crate::layout::dot::cluster;
use crate::layout::dot::decomp;
use crate::layout::dot::dotinit::mapbool;
use crate::layout::dot::state::{
    self, find_flat_edge, flat_edge, graph_out_edges, members_of, merge_oneway, AdjMatrix,
    DotState, EdgeIx, GraphIx, VNodeId, CLUSTER, DOT_ROOT, FLATORDER, NEW_RANK, NORMAL, VIRTUAL,
};
use crate::layout::{DiagLevel, LayoutCtx, LayoutFailure};

/// const.h:27 — `ED_edge_type` of a reversed flat edge (`flat_rev`).
const REVERSED: u8 = 3;
/// const.h:99 — the `VAL(node, port)` scale (mincross.c:1611).
const MC_SCALE: i32 = 256;
/// mincross.c:160 — `static const double Convergence = .995;`
const CONVERGENCE: f64 = 0.995;

/// F-1's enablement threshold: the mean out-degree over a graph's rank rows
/// at which the transpose-step tables pay.  A step's evaluation does
/// deg(v)·deg(w) products per pair while its rebuild is one O(row + edges)
/// pass, so the break-even is a density question, and the corpus separates
/// cleanly: the audit's crossings files measure 15-17 (a dense two-rank
/// boundary), every other perf class ≤ 2 (layered chains, cluster leaves,
/// flat/record graphs).  8 sits mid-band; the whole decision costs one
/// `bool` read per step — deliberately NOT a per-rank check, which the
/// audit's variants priced as a regression cause (rebuild-churn +
/// density-check overhead on the narrow-row shapes).  Falsifier knob:
/// setting this to 0 forces the tables on for every graph, which is how the
/// forced-on leg sweeps the fuzz seeds and the corpus.
const XT_MIN_MEAN_DEG: i64 = 8;

/// C's NULL `node_t *` in a rank array — cluster.rs's `make_slots` already
/// writes this sentinel for C's NULL (cluster.rs:57), so the convention is
/// module-wide.
const NULLV: VNodeId = usize::MAX;

/// The window of `GD_rank(g)[r].v`: C's `v` pointer is `storage`'s array at
/// `base` — the root's own array (base = init_mccomp's advanced pointer,
/// mincross.c:429) or the root's array at a cluster's `ipos` (cluster.c:242,
/// mincross.c:951).
#[derive(Clone, Copy)]
struct Win {
    storage: GraphIx,
    base: i32,
}

/// C's mincross.c:159-166 file statics (see the module docs) — the file
/// statics plus the rank windows; the `mval`/`has_port` stand-in tables
/// were promoted to real `DotState::NodeInfo` fields (T5-R16, T6).
pub struct Mcc {
    /// `static int MinQuit` (mincross.c:159) — mincross_options sets it.
    min_quit: i32,
    /// `MaxIter` (globals.h:64 process global) — mincross_options sets it.
    max_iter: i32,
    /// `static graph_t *Root` (mincross.c:162) — init_mincross sets it.
    root: GraphIx,
    /// `static int GlobalMinRank` / `GlobalMaxRank` (mincross.c:163).
    global_min_rank: i32,
    global_max_rank: i32,
    /// `static edge_t **TE_list` (mincross.c:164) — the do_ordering scratch
    /// allocation (`agnedges(dot_root) + 1`, mincross.c:1020-1021); C's
    /// sortlist writes are call-local, so the port fills a local Vec and this
    /// field records the allocation cleanup2 frees (mincross.c:842-845).
    te_list: Vec<EdgeIx>,
    /// `static int *TI_list` (mincross.c:165) — medians' working buffer.
    ti_list: Vec<i32>,
    /// `static bool ReMincross` (mincross.c:166).
    re_mincross: bool,
    /// The rank windows (module docs); indexed `[g][r]`.
    vwin: Vec<Vec<Win>>,
    /// T9-C F6 scratch buffers, reused across calls (each consumer fills
    /// before it reads, so nothing leaks between them): `count` is rcross's
    /// `Count` (C gv_calloc/frees one per call, mincross.c:1512/:1538),
    /// `row` is the hoisted `GD_rank(g)[r].v` window copy of medians and
    /// reorder, `best` is restore_best's sort rows.
    count: Vec<i32>,
    row: Vec<VNodeId>,
    best: Vec<(i32, VNodeId)>,
    /// F-1: the transpose-step adjacency tables plus their per-graph
    /// enablement decisions (the T11 audit's measured variant — tables +
    /// buffer reuse + a static gate; see [`Mcc::xt_gate`] and the F-1 block
    /// above [`in_cross`]).
    xt: Xt,
}

impl Default for Mcc {
    fn default() -> Mcc {
        Mcc {
            min_quit: 0,
            max_iter: 0,
            root: DOT_ROOT,
            global_min_rank: 0,
            global_max_rank: 0,
            te_list: Vec::new(),
            ti_list: Vec::new(),
            re_mincross: false,
            vwin: Vec::new(),
            count: Vec::new(),
            row: Vec::new(),
            best: Vec::new(),
            xt: Xt::default(),
        }
    }
}

impl Mcc {
    /// `GD_rank(g)[r].v[i]` through the window table.  The window table is
    /// indexed by *row* (`r` minus the graph's rank base) — identical to
    /// rank-indexing while `base == 0` (all of mincross), and the fresh-row
    /// rebase (`abomination`, flat.c:186) only precedes the identity-window
    /// readers in flat.rs.
    fn v_get(&self, st: &DotState, g: GraphIx, r: i32, i: i32) -> VNodeId {
        let w = self.vwin[g][(r - st.graph(g).rank.base()) as usize];
        st.graphs[w.storage].rank[r].v[(w.base + i) as usize]
    }

    /// `GD_rank(g)[r].v[i] = v` through the window table.
    fn v_set(&mut self, st: &mut DotState, g: GraphIx, r: i32, i: i32, v: VNodeId) {
        let w = self.vwin[g][(r - st.graph(g).rank.base()) as usize];
        st.graphs[w.storage].rank[r].v[(w.base + i) as usize] = v;
    }

    /// The window record itself (slice sorts, rec_reset_vlists).
    fn win(&self, st: &DotState, g: GraphIx, r: i32) -> Win {
        self.vwin[g][(r - st.graph(g).rank.base()) as usize]
    }

    /// F-1's enablement rule: mean out-degree ≥ [`XT_MIN_MEAN_DEG`] over the
    /// graph's rank rows (the rows `transpose` walks).
    ///
    /// The scan is O(row + edges) and touches the whole node arena, so it
    /// must not run per step; [`Mcc::xt_refresh`] pins its answer per graph
    /// at the two points the rows are (re)filled — the end of `build_ranks`
    /// and the end of `merge2` — and every [`transpose`] of that graph
    /// between two refills reads the stored `bool`.  That is exact: a
    /// graph's row membership and its rows' out-degree sum change only when
    /// the rows are refilled (`build_ranks`, `merge2`, `expand_cluster`'s
    /// own `build_ranks`); reordering (`flat_reorder`, `restore_best`) and
    /// rank-array re-pointing (`merge_ranks`) move neither, and reversing
    /// an edge inside `build_ranks`/`flat_breakcycles` moves an out-edge
    /// between nodes of the SAME rows, leaving both sums untouched.
    fn xt_gate(&self, st: &DotState, gi: GraphIx) -> bool {
        let gd = st.graph(gi);
        let mut n: i64 = 0;
        let mut e: i64 = 0;
        for r in gd.minrank..=gd.maxrank {
            let w = self.win(st, gi, r);
            let rn = st.graph(gi).rank[r].n.max(0);
            let row =
                &st.graphs[w.storage].rank[r].v[w.base as usize..(w.base + rn) as usize];
            n += row.len() as i64;
            for &u in row {
                e += st.node[u].out.len() as i64;
            }
        }
        n > 0 && e / n >= XT_MIN_MEAN_DEG
    }

    /// Recompute and store `gi`'s decision ([`Mcc::xt_gate`]).
    fn xt_refresh(&mut self, st: &DotState, gi: GraphIx) {
        let on = self.xt_gate(st, gi);
        self.xt.store(gi, on);
    }

    /// `ND_mval(v)` (types.h:508 macro, field :466) — since the T5-R16
    /// promotion this is the thin accessor over the real
    /// [`DotState::NodeInfo::mval`] field (C zero-fills it in the
    /// `agbindrec` record); associated so the borrow comes out of `st`.
    fn mval(st: &mut DotState, v: VNodeId) -> &mut f64 {
        &mut st.node[v].mval
    }

    /// Identity windows for the post-mincross readers — `flat_edges` runs
    /// `rec_save_vlists`/`checkLabelOrder`/`rec_reset_vlists` from the
    /// position phase (flat.c:294/:332-333), after the [`Mcc`] that
    /// installed the mincross windows is gone.  C has no windowing at all —
    /// those calls read the raw `GD_rank(g)[r].v` arrays — and identity
    /// windows (`storage = g`, `base = 0`) reproduce exactly that on the
    /// port's model: the root's rank Vecs *are* the storage, and the
    /// clusters' hold the materialized window copies [`rec_reset_vlists`]
    /// wrote at cleanup2 (module docs), so a raw read is C's aliased view.
    pub fn with_identity_windows(st: &DotState) -> Mcc {
        let mut mcc = Mcc::default();
        mcc.vwin = st
            .graphs
            .iter()
            .enumerate()
            .map(|(gi, gd)| vec![Win { storage: gi, base: 0 }; gd.rank.n_rows()])
            .collect();
        mcc
    }
}

/// `(port).order` (types.h:58 `unsigned char`, "for mincross") — the real
/// `Port.order` field.  C's writer is chkPort's value half (the shape port
/// resolution, shapes.c:2865/:2871), which stays render-side (T7a): the
/// fast path's ports are the zero-record default, except sameport.c:170-173's
/// writes — which run after mincross (dotinit.c:333 vs :312) and so never
/// feed these reads.
fn port_order(st: &DotState, e: EdgeIx, head: bool) -> i32 {
    let p = if head {
        &st.edge[e].head_port
    } else {
        &st.edge[e].tail_port
    };
    i32::from(p.order)
}

/// `new_matrix` (mincross.c:406-414): a zeroed bit-packed matrix.  These
/// matrices dynamically expand on demand (state.rs's `AdjMatrix::set`), so
/// the initial dimensions can be exceeded at runtime — C's comment, still
/// true.
fn new_matrix(initial_rows: usize, initial_columns: usize) -> AdjMatrix {
    AdjMatrix {
        nrows: initial_rows,
        ncols: initial_columns,
        data: vec![0u8; initial_rows * initial_columns / 8 + usize::from(initial_rows * initial_columns % 8 != 0)],
    }
}

/// `free_matrix` (mincross.c:416-421) — `RankInfo::flat` is `Option`;
/// dropping is the free.
fn free_matrix(flat: &mut Option<AdjMatrix>) {
    *flat = None;
}

/// `zapinlist` (fastgr.c:103-114): fill the hole with the last member —
/// state.rs's copy is private; this is the same transcription.
fn zapinlist(list: &mut Vec<EdgeIx>, e: EdgeIx) {
    if let Some(i) = list.iter().position(|&x| x == e) {
        let last = list.len() - 1;
        list[i] = list[last];
        list.pop();
    }
}

/// `delete_flat_edge` (fastgr.c:222-229): unset the original's
/// `ED_to_virt` when this edge is it, then zap both flat lists.
/// This is the canonical transcription (with [`zapinlist`] just above) —
/// state.rs's TODO(T6) note points here; the T6 splines wave consumes this
/// one instead of re-porting (mincross.c:858/:1078/:1388 are this file's
/// own callers).
fn delete_flat_edge(st: &mut DotState, e: EdgeIx) {
    if let Some(o) = st.edge[e].to_orig
        && st.edge[o].to_virt == Some(e)
    {
        st.edge[o].to_virt = None;
    }
    let (tail, head) = (st.edge[e].tail, st.edge[e].head);
    zapinlist(&mut st.node[tail].flat_out, e);
    zapinlist(&mut st.node[head].flat_in, e);
}

/// `new_virtual_edge` (fastgr.c:155-200) without the `fast_edge` wiring —
/// state.rs's transcription is private there and `flat_rev` needs the bare
/// form (mincross.c:1050); same field-for-field copy.
fn new_virtual_edge(st: &mut DotState, u: VNodeId, v: VNodeId, orig: Option<EdgeIx>) -> EdgeIx {
    let e = st.edge.len();
    let (count, xpenalty, weight, minlen, tail_port, head_port, to_orig, set_to_virt) =
        match orig {
            Some(o) => {
                let (otail, ohead) = (st.edge[o].tail, st.edge[o].head);
                let tail_port = if u == otail {
                    st.edge[o].tail_port.clone()
                } else if u == ohead {
                    st.edge[o].head_port.clone()
                } else {
                    crate::common::shape::Port::center()
                };
                let head_port = if v == ohead {
                    st.edge[o].head_port.clone()
                } else if v == otail {
                    st.edge[o].tail_port.clone()
                } else {
                    crate::common::shape::Port::center()
                };
                (
                    st.edge[o].count,
                    st.edge[o].xpenalty,
                    st.edge[o].weight,
                    st.edge[o].minlen,
                    tail_port,
                    head_port,
                    Some(o),
                    st.edge[o].to_virt.is_none(),
                )
            }
            None => (1, 1, 1, 1, crate::common::shape::Port::center(), crate::common::shape::Port::center(), None, false),
        };
    st.edge.push(state::EdgeInfo {
        tail: u,
        head: v,
        edge_type: state::VIRTUAL,
        count,
        xpenalty,
        weight,
        minlen,
        tail_port,
        head_port,
        to_orig,
        ..state::EdgeInfo::default()
    });
    if let Some(o) = orig {
        if set_to_virt {
            st.edge[o].to_virt = Some(e);
        }
    }
    e
}

/// `AGSEQ(e)` for [`edgeidcmpf`]: a fast edge inherits its original's
/// sequence (fastgr.c:143 `AGSEQ(e) = AGSEQ(orig);`), and the model's
/// creation sequence is the edge arena index.  Edges without an original
/// have raw-malloc garbage in C — none reach a sortlist (the
/// `do_ordering_node` filter only collects chain edges, every one built by
/// `virtual_edge(…, Some(orig))`).
fn seq_of(st: &DotState, e: EdgeIx) -> usize {
    st.edge[e].to_orig.unwrap_or(e)
}

/// `scale_clamp` (util/gv_math.h:79-92) — rank.rs's copy is private; same
/// transcription: scale a non-negative integer, clamping to [0, INT_MAX]
/// with C's double arithmetic.
fn scale_clamp(original: i32, scale: f64) -> i32 {
    debug_assert!(original >= 0, "gv_math.h:80 assert(original >= 0)");
    if scale < 0.0 {
        return 0;
    }
    if scale > 1.0 && (original as f64) > i32::MAX as f64 / scale {
        return i32::MAX;
    }
    (original as f64 * scale) as i32
}

/// `is_a_cluster` (utils.c:695-699) — rank.rs's copy is private; same
/// transcription: the root itself, a case-insensitive "cluster" name prefix,
/// or a true `cluster` attribute.
fn is_a_cluster(st: &DotState, g: &Graph, gi: GraphIx) -> bool {
    if gi == DOT_ROOT {
        return true; // g == g->root
    }
    let name = g.subgraph(&st.graph(gi).path).name.as_bytes();
    if name.len() >= 7 && name[..7].eq_ignore_ascii_case(b"cluster") {
        return true;
    }
    mapbool(g.attr(&st.graph(gi).path, AttrCat::Graph, "cluster").unwrap_or(""))
}

/// `agcontains(g, v)` (obj.c:235-253) for a *node*: model membership of the
/// graph at `gi`.  C's dict lookup fails for the raw-allocated virtual
/// nodes (fastgr.c:200-214 — no `AGID`), so only real model nodes can
/// contain: the port states that de-facto rule directly.
fn agcontains_node(st: &DotState, g: &Graph, gi: GraphIx, v: VNodeId) -> bool {
    // the node table's bound, not `n_real_nodes`: a `realFillRanks` filler is
    // a real model node and IS contained (mincross.c:999's `agsubnode`)
    if v >= g.n_nodes() {
        return false;
    }
    // `dtsearch` probes by name without materializing it: the cdt Dict
    // hashes the borrowed `&str` (dtstrhash), so the model-owned name is
    // never copied per probe.
    let name = g.node_key(v);
    g.subgraph(&st.graph(gi).path).nodes.contains_key(&name)
}

/// `agcontains(g, e)` (obj.c:235-253) for an *edge*: the identity triple is
/// installed in the subgraph (cluster.rs:309-316's `subg_contains_edge`).
fn agcontains_edge(st: &DotState, g: &Graph, gi: GraphIx, e: EdgeIx) -> bool {
    let sub = g.subgraph(&st.graph(gi).path);
    let re = &g.edges[e];
    sub.edges
        .iter()
        .any(|s| s.tail == re.tail && s.head == re.head && s.key == re.key)
}

// ---------------------------------------------------------------------------
// checkLabelOrder's scratch cgraph (mincross.c:168-327)
//
// C builds a throwaway strict digraph `lg` whose nodes carry an `info_t`
// (mincross.c:168-172: x, lo, hi, np) and walks it with agnode/agedge/
// agsubnode/agdelnode/agdeledge.  The model's node arena is frozen at T4, so
// the port transcribes that scratch as this local record; the cgraph
// primitives reduce as documented per method.  Dead until T6: the only C
// caller is flat.c:332 (the flat-edge label pass), and the ND_alg gate
// (types.h:484) is set at flat.c:183.
// ---------------------------------------------------------------------------

/// `info_t` (mincross.c:168-172) plus the scratch node's identity and
/// adjacency.  `np` is the rank vnode the scratch node stands for
/// (`ND_np(n)`, mincross.c:177).
struct LabelNode {
    x: i32,
    lo: i32,
    hi: i32,
    np: VNodeId,
    /// `ND_out`/`ND_in` of the scratch node (edge indices into
    /// [`LabelGraph::edges`]); liveness is on the edge, so walks filter.
    out: Vec<usize>,
    inn: Vec<usize>,
    /// live iff not `agdelnode`d
    live: bool,
}

struct LabelEdge {
    tail: usize,
    head: usize,
    /// live iff not `agdeledge`d
    live: bool,
}

/// The scratch digraph.  `live` masks are the dict membership: the root
/// graph `lg` and its "comp" subgraph (`sg`, mincross.c:264) share objects,
/// so deletion differs by which dict is addressed — `agdelnode(sg, n)`
/// removes n from the subgraph only (cgraph applies downward from the
/// addressed graph), while `agdeledge(g, e)` really destroys the edge.
struct LabelGraph {
    nodes: Vec<LabelNode>,
    edges: Vec<LabelEdge>,
    /// `sg`'s membership (`agsubnode(comp, n, 1)` / `agdelnode(sg, n)`).
    sg: Vec<bool>,
}

impl LabelGraph {
    fn new() -> LabelGraph {
        LabelGraph {
            nodes: Vec::new(),
            edges: Vec::new(),
            sg: Vec::new(),
        }
    }

    /// `agnnodes(g)` (utils.c): live node count.
    fn agnnodes(&self) -> usize {
        self.nodes.iter().filter(|n| n.live).count()
    }

    /// `agnnodes(sg)`: live members of the subgraph.
    fn agnnodes_sg(&self) -> usize {
        self.sg.iter().filter(|&&m| m).count()
    }

    /// `agdegree(g, n, use_in, use_out)` (edge.c).
    fn agdegree(&self, n: usize, use_in: bool, use_out: bool) -> usize {
        let mut d = 0;
        if use_in {
            d += self.nodes[n].inn.iter().filter(|&&e| self.edges[e].live).count();
        }
        if use_out {
            d += self.nodes[n].out.iter().filter(|&&e| self.edges[e].live).count();
        }
        d
    }

    /// `agedge(g, tail, head, NULL, 1)` (edge.c): append one directed edge.
    fn agedge(&mut self, tail: usize, head: usize) {
        let e = self.edges.len();
        self.edges.push(LabelEdge {
            tail,
            head,
            live: true,
        });
        self.nodes[tail].out.push(e);
        self.nodes[head].inn.push(e);
    }

    /// `agdelnode(sg, n)` (node.c): remove from the subgraph (the port's
    /// membership mask); `agdelnode`'s incident-edge cleanup is subgraph
    /// membership only, so `g`'s dicts keep the node — exactly what
    /// `emptyComp`'s drain and `topsort`'s re-probe rely on.
    fn agdelnode_sg(&mut self, n: usize) {
        self.sg[n] = false;
    }

    /// `agdeledge(g, e)` (edge.c): destroy the edge object.
    fn agdeledge(&mut self, e: usize) {
        self.edges[e].live = false;
    }

    /// `agsubnode(comp, n, 1)` (node.c): add to the subgraph's membership.
    fn agsubnode(&mut self, n: usize) {
        self.sg[n] = true;
    }

    /// `emptyComp(sg)` (mincross.c:180-188): drain the subgraph.
    fn empty_comp(&mut self) {
        for m in self.sg.iter_mut() {
            *m = false;
        }
    }
}

/// `ND_idx(n)` (mincross.c:178): `ND_order(ND_np(n))` — the rank order of
/// the label vnode.
fn label_idx(st: &DotState, lg: &LabelGraph, n: usize) -> i32 {
    st.node[lg.nodes[n].np].order
}

/// `isBackedge(e)` (mincross.c:190): `ND_idx(head) > ND_idx(tail)`.
fn is_backedge(st: &DotState, lg: &LabelGraph, e: usize) -> bool {
    label_idx(st, lg, lg.edges[e].head) > label_idx(st, lg, lg.edges[e].tail)
}

/// `findSource` (mincross.c:192-199): the first live sg member with no
/// in-edges in `g`, insertion order.
///
/// order_analysis: C walks the throwaway cgraph with `agfstnode`/`agnxtnode`,
/// i.e. its dict iteration; the port's scratch [`LabelGraph`] iterates in
/// insertion order, which is the cgraph creation-order precedent (P16) — the
/// M0 canon-fuzz differential is the standing proof class for
/// dict-iteration equivalence.  Residual risk lands only at T6/T7
/// observability (this scratch graph is dead until flat.c:332 calls
/// [`check_label_order`]); the T4 integration added the label-cycle oracle
/// pins (`tests/mincross_c.rs`, RULEBOOK §10 item 11) — the full
/// `fix_label_order` bite is exercised from T6's flat.c wiring.
fn find_source(lg: &LabelGraph) -> Option<usize> {
    for n in 0..lg.nodes.len() {
        if lg.sg[n] && lg.agdegree(n, true, false) == 0 {
            return Some(n);
        }
    }
    None
}

/// `topsort` (mincross.c:203-218): repeatedly take a source, record its
/// `ND_np`, delete it from sg and its out-edges from g.  Returns the
/// `ND_np` values in topological order.
fn topsort(lg: &mut LabelGraph, arr: &mut Vec<VNodeId>) {
    while let Some(n) = find_source(lg) {
        arr.push(lg.nodes[n].np);
        lg.agdelnode_sg(n);
        let outs = lg.nodes[n].out.clone();
        for e in outs {
            lg.agdeledge(e);
        }
    }
}

/// `getComp` (mincross.c:220-240): recursive DFS over g (out-edges then
/// in-edges), counting backedges; each visited node joins `comp` at index
/// `agnnodes(comp)` in `indices`.
fn get_comp(
    st: &DotState,
    lg: &mut LabelGraph,
    n: usize,
    indices: &mut [i32],
) -> i32 {
    let mut backedge = 0;
    lg.nodes[n].x = 1;
    indices[lg.agnnodes_sg()] = label_idx(st, lg, n);
    lg.agsubnode(n);
    let outs = lg.nodes[n].out.clone();
    for e in outs {
        if !lg.edges[e].live {
            continue; // deleted edges are off agfstout(g, n)
        }
        if is_backedge(st, lg, e) {
            backedge += 1;
        }
        let head = lg.edges[e].head;
        if lg.nodes[head].x == 0 {
            backedge += get_comp(st, lg, head, indices);
        }
    }
    let inns = lg.nodes[n].inn.clone();
    for e in inns {
        if !lg.edges[e].live {
            continue;
        }
        if is_backedge(st, lg, e) {
            backedge += 1;
        }
        let tail = lg.edges[e].tail;
        if lg.nodes[tail].x == 0 {
            backedge += get_comp(st, lg, tail, indices);
        }
    }
    backedge
}

/// `fixLabelOrder` (mincross.c:243-288): for each pair of label nodes, add
/// an edge for the ordering constraint; when a backedge arose, topologically
/// sort each cyclic component and write the fixed orders into `ND_order`
/// and the rank array `rk`.
fn fix_label_order(
    mcc: &mut Mcc,
    st: &mut DotState,
    gi: GraphIx,
    r: i32,
    lg: &mut LabelGraph,
) {
    let mut have_backedge = false;
    // `for (n = agfstnode(g); n; n = nxtp) { v = nxtp = agnxtnode(g, n);
    // for (; v; v = agnxtnode(g, v)) … }` — nxtp is captured once; the
    // inner walk does not advance it.
    for ni in 0..lg.nodes.len() {
        let mut vi = ni + 1;
        while vi < lg.nodes.len() {
            if lg.nodes[vi].hi <= lg.nodes[ni].lo {
                have_backedge = true;
                lg.agedge(vi, ni);
            } else if lg.nodes[ni].hi <= lg.nodes[vi].lo {
                lg.agedge(ni, vi);
            }
            vi += 1;
        }
    }
    if !have_backedge {
        return;
    }

    // sg = agsubg(g, "comp", 1); indices = gv_calloc(agnnodes_z(g), …)
    let mut indices = vec![0i32; lg.agnnodes()];

    for ni in 0..lg.nodes.len() {
        if lg.nodes[ni].x != 0 || lg.agdegree(ni, true, true) == 0 {
            continue;
        }
        if get_comp(st, lg, ni, &mut indices) != 0 {
            let sz_before = lg.agnnodes_sg();
            let mut arr: Vec<VNodeId> = Vec::new();
            topsort(lg, &mut arr);
            debug_assert_eq!(
                arr.len(),
                sz_before,
                "mincross.c:277 assert(LIST_SIZE(&arr) == sz_before)"
            );
            // qsort(indices, LIST_SIZE(&arr), sizeof(int), ordercmpf) —
            // distinct rank orders, so the unstable qsort's tie behavior is
            // unobservable (see the report's order_analysis).
            indices[..arr.len()].sort_unstable();
            for (i, &np) in arr.iter().enumerate() {
                st.node[np].order = indices[i];
                // rk->v[indices[i]] = LIST_GET(&arr, i) — the window write
                mcc.v_set(st, gi, r, indices[i], np);
            }
        }
        lg.empty_comp();
    }
}

/// `checkLabelOrder` (mincross.c:298-327): per rank, collect the flat-edge
/// label vnodes into a scratch graph and let [`fix_label_order`] repair
/// inconsistent label orders.
///
/// `ND_alg(u)` (types.h:484) is set by flat.c:183 — T6's label-attachment
/// pass, outside the frozen schema — so the gate rides the `alg` predicate;
/// the T6 caller (flat.c:332) supplies `|st, u| st.node[u].alg.is_some()`
/// once that field lands.  `ND_out(u).list[0]`/`[1]` are the label vnode's
/// two chain edges; a vnode with fewer is C's own crash (unreachable from
/// the flat pass that creates exactly two).
pub fn check_label_order(
    mcc: &mut Mcc,
    st: &mut DotState,
    _g: &Graph,
    gi: GraphIx,
    alg: &dyn Fn(&DotState, VNodeId) -> bool,
) {
    let mut lg: Option<LabelGraph> = None;
    for r in st.graph(gi).minrank..=st.graph(gi).maxrank {
        let rk_n = st.graph(gi).rank[r].n;
        for j in 0..rk_n {
            let u = mcc.v_get(st, gi, r, j);
            if alg(st, u) {
                lg.get_or_insert_with(LabelGraph::new);
                // ND_order(aghead(ND_out(u).list[0])) / [1]
                let lo = st.node[st.edge[st.node[u].out[0]].head].order;
                let hi = st.node[st.edge[st.node[u].out[1]].head].order;
                let (lo, hi) = if lo > hi { (hi, lo) } else { (lo, hi) };
                let lg = lg.as_mut().expect("lg just inserted");
                lg.nodes.push(LabelNode {
                    x: 0,
                    lo,
                    hi,
                    np: u,
                    out: Vec::new(),
                    inn: Vec::new(),
                    live: true,
                });
                lg.sg.push(false);
            }
        }
        if let Some(mut lg) = lg.take() {
            if lg.agnnodes() > 1 {
                fix_label_order(mcc, st, gi, r, &mut lg);
            }
            // agclose(lg); lg = NULL — the scratch is dropped per rank
        }
    }
}

/// `dot_mincross` (mincross.c:333-404): find an ordering that avoids edge
/// crossings; clusters are expanded.  C returns `rc` (dotinit.c:312 propagates
/// a non-zero rc); the port's failure channel is [`LayoutFailure`] — the
/// `rc = -1` arms below were reachable only through `build_ranks`' failure,
/// which is `Err` here.
pub fn dot_mincross(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
) -> Result<(), LayoutFailure> {
    let gi = DOT_ROOT;
    // C's file statics begin zero/NULL (MinQuit/MaxIter set by
    // mincross_options); the port threads them through this handle.
    let mut mcc = Mcc::default();

    // check whether malformed input has led to empty cluster that the
    // crossing functions will not anticipate (mincross.c:342-354)
    let mut i = 1usize;
    while i <= st.graph(gi).n_cluster {
        let clust = st.graph(gi).clusters[i - 1];
        if members_of(st, g, clust).is_empty() {
            // agwarningf("removing empty cluster\n") — CONTINUE class
            // (pre-ruling T4-R2); the memmove shrink keeps scanning the
            // same index.
            ctx.diagnostics.record(DiagLevel::Warn, "removing empty cluster\n");
            st.graph_mut(gi).clusters.remove(i - 1);
            st.graph_mut(gi).n_cluster -= 1;
        } else {
            i += 1;
        }
    }

    init_mincross(&mut mcc, ctx, g, st, gi)?;
    // C initializes this false because the `goto done` abort paths reach
    // `cleanup2(g, nc, has_set_vlists)` with it still false (mincross.c:357/
    // :402); the port's documented deviation skips cleanup2 on abort
    // (module docs), so every read below sees the `true` — the shape is
    // kept for the C mirror.
    #[allow(unused_assignments, reason = "C parity: the store is kept from C's control flow")]
    let mut has_set_vlists = false;

    let mut nc: i64 = 0;
    for comp in 0..st.graph(gi).comp.len() {
        init_mccomp(&mut mcc, st, gi, comp);
        let mc = mincross(&mut mcc, ctx, g, st, gi, 0)?;
        nc += mc;
    }

    merge2(&mut mcc, st, gi);

    // run mincross on contents of each cluster
    let n_cluster = st.graph(gi).n_cluster;
    for c in 1..=n_cluster {
        let clust = st.graph(gi).clusters[c - 1];
        // C: `if (expand_cluster(g) != 0) { rc = -1; goto done; }` — the
        // port's Err carries the same abort (module docs).
        let mc = mincross_clust(&mut mcc, ctx, g, st, clust)?;
        nc += mc;
    }
    has_set_vlists = true;

    // C: `if (GD_n_cluster(g) > 0 && (!(s = agget(g, "remincross")) ||
    // mapbool(s)))` — undeclared runs the branch, declared is mapbool'd.
    let s = g.attr(&st.graph(gi).path, AttrCat::Graph, "remincross");
    let remincross = match s {
        None => true,
        Some(s) => mapbool(s),
    };
    if st.graph(gi).n_cluster > 0 && remincross {
        cluster::mark_lowclusters(g, st, gi);
        mcc.re_mincross = true;
        let mc = mincross(&mut mcc, ctx, g, st, gi, 2)?;
        nc = mc;
    }

    cleanup2(&mut mcc, g, st, gi, nc, has_set_vlists);
    Ok(())
}

/// `init_mccomp` (mincross.c:423-433): point `GD_nlist` at component `c`'s
/// head and, from the second component on, advance each rank's `v` pointer
/// past the previous component (the port's window base) and reset `n`.
fn init_mccomp(mcc: &mut Mcc, st: &mut DotState, gi: GraphIx, c: usize) {
    let head = st.graph(gi).comp[c];
    st.graph_mut(gi).nlist = Some(head.expect("GD_comp(g).list[c]"));
    if c > 0 {
        for r in st.graph(gi).minrank..=st.graph(gi).maxrank {
            let advance = st.graph(gi).rank[r].n;
            mcc.vwin[gi][(r - st.graph(gi).rank.base()) as usize].base += advance; // GD_rank(g)[r].v += n
            st.graph_mut(gi).rank[r].n = 0;
        }
    }
}

/// `betweenclust` (mincross.c:435-439): walk to the original edge, then
/// compare the endpoints' clusters.
fn betweenclust(st: &DotState, e: EdgeIx) -> bool {
    let mut e = e;
    while let Some(o) = st.edge[e].to_orig {
        e = o;
    }
    st.node[st.edge[e].tail].clust != st.node[st.edge[e].head].clust
}

/// `do_ordering_node` (mincross.c:441-478): enforce the `ordered`
/// attribute's left-to-right (or right-to-left) discipline at one node.
fn do_ordering_node(
    _mcc: &mut Mcc,
    _g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    n: VNodeId,
    outflag: bool,
) {
    if st.node[n].clust.is_some() {
        return;
    }
    // sortlist = TE_list (mincross.c:445) — the call-local scratch; C's
    // shared-buffer + null-terimator mechanics reduce to a local Vec.
    let mut sortlist: Vec<EdgeIx> = Vec::new();
    if outflag {
        for &e in &st.node[n].out {
            if !betweenclust(st, e) {
                sortlist.push(e);
            }
        }
    } else {
        for &e in &st.node[n].inn {
            if !betweenclust(st, e) {
                sortlist.push(e);
            }
        }
    }
    if sortlist.len() <= 1 {
        return;
    }
    // qsort(sortlist, ne, …, edgeidcmpf) — AGSEQ order; the entries are
    // distinct chain edges of distinct originals (one fast edge per
    // original per node), so the keys are distinct and the unstable
    // qsort's tie behavior is unobservable (report order_analysis).
    sortlist.sort_by(|&a, &b| edgeidcmpf(st, a, b));
    for k in 1..sortlist.len() {
        let f = sortlist[k];
        let e = sortlist[k - 1];
        let (u, v) = if outflag {
            (st.edge[e].head, st.edge[f].head)
        } else {
            (st.edge[e].tail, st.edge[f].tail)
        };
        if find_flat_edge(st, u, v).is_some() {
            return;
        }
        let fe = new_virtual_edge(st, u, v, None);
        st.edge[fe].edge_type = FLATORDER;
        flat_edge(st, gi, fe);
    }
}

/// `do_ordering` (mincross.c:480-487): order all nodes in graph.
fn do_ordering(mcc: &mut Mcc, g: &Graph, st: &mut DotState, gi: GraphIx, outflag: bool) {
    for n in members_of(st, g, gi) {
        do_ordering_node(mcc, g, st, gi, n, outflag);
    }
}

/// `do_ordering_for_nodes` (mincross.c:489-505): order the nodes carrying a
/// node-level `ordering` attribute.  The unrecognized-value `agerrorf`
/// (mincross.c:501) is followed by the loop's closing brace — the next node —
/// so it is CONTINUE class (pre-ruling T4-R2, verified).
fn do_ordering_for_nodes(ctx: &mut LayoutCtx, mcc: &mut Mcc, g: &Graph, st: &mut DotState, gi: GraphIx) {
    let declared = g.attr_def(&[], AttrCat::Node, "ordering").is_some();
    if !declared {
        return; // late_string(n, N_ordering, NULL) is NULL throughout
    }
    for n in members_of(st, g, gi) {
        let ordering = crate::common::shape::text::late_string_node(g, n, "ordering", "");
        if streq(ordering, "out") {
            do_ordering_node(mcc, g, st, gi, n, true);
        } else if streq(ordering, "in") {
            do_ordering_node(mcc, g, st, gi, n, false);
        } else if !ordering.is_empty() {
            ctx.diagnostics.record(
                DiagLevel::Err,
                format!(
                    "ordering '{ordering}' not recognized for node '{}'.\n",
                    g.node(n).name
                ),
            );
        }
    }
}

/// `streq` (util/streq.h).
fn streq(a: &str, b: &str) -> bool {
    a == b
}

/// `ordered_edges` (mincross.c:513-536): the graph-level `ordering`
/// attribute dominates the node-level one; non-cluster subgraphs recurse
/// (clusters are processed by the separate `mincross_clust` calls).  The
/// unrecognized-value `agerrorf` (mincross.c:524) falls out of the
/// if/else chain and the void function returns — CONTINUE class
/// (pre-ruling T4-R2, verified).
fn ordered_edges(ctx: &mut LayoutCtx, mcc: &mut Mcc, g: &Graph, st: &mut DotState, gi: GraphIx) {
    let g_ordering = g.attr_def(&[], AttrCat::Graph, "ordering").is_some();
    let n_ordering = g.attr_def(&[], AttrCat::Node, "ordering").is_some();
    if !g_ordering && !n_ordering {
        return;
    }
    if g_ordering {
        let ordering = g
            .attr(&st.graph(gi).path, AttrCat::Graph, "ordering")
            .unwrap_or("");
        if streq(ordering, "out") {
            do_ordering(mcc, g, st, gi, true);
        } else if streq(ordering, "in") {
            do_ordering(mcc, g, st, gi, false);
        } else if !ordering.is_empty() {
            ctx.diagnostics
                .record(DiagLevel::Err, format!("ordering '{ordering}' not recognized.\n"));
        }
    } else {
        for subg in st.graph(gi).children.clone() {
            if !is_a_cluster(st, g, subg) {
                ordered_edges(ctx, mcc, g, st, subg);
            }
        }
        if n_ordering {
            do_ordering_for_nodes(ctx, mcc, g, st, gi);
        }
    }
}

/// `mincross_clust` (mincross.c:538-562): expand the cluster, order its flat
/// edges, then run the crossing iteration on its window; recurse into
/// sub-clusters.  Returns the cluster's crossing count.
fn mincross_clust(
    mcc: &mut Mcc,
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    gi: GraphIx,
) -> Result<i64, LayoutFailure> {
    // C: `if (expand_cluster(g) != 0) return -1;` (mincross.c:541)
    cluster::expand_cluster(mcc, ctx, g, st, gi)?;
    // cluster.c:242's aliasing, installed for the T4 window model (module
    // docs): each rank's window is the root array at the first element's
    // order — merge_ranks spliced the block there, and root index ==
    // ND_order holds at this point.
    install_windows(mcc, st, gi);

    ordered_edges(ctx, mcc, g, st, gi);
    flat_breakcycles(mcc, ctx, g, st, gi);
    flat_reorder(mcc, ctx, g, st, gi);
    let mut nc = mincross(mcc, ctx, g, st, gi, 2)?;

    let n_cluster = st.graph(gi).n_cluster;
    for c in 1..=n_cluster {
        let clust = st.graph(gi).clusters[c - 1];
        let mc = mincross_clust(mcc, ctx, g, st, clust)?;
        nc += mc;
    }

    save_vlist(mcc, st, gi);
    Ok(nc)
}

/// Install `GD_rank(g)[r].v = GD_rank(root)[r].v + ipos` (cluster.c:242)
/// into the window table — the base is the window copy's first element's
/// order, which merge_ranks set to the block's `ipos`.
fn install_windows(mcc: &mut Mcc, st: &mut DotState, gi: GraphIx) {
    for r in st.graph(gi).minrank..=st.graph(gi).maxrank {
        let ri = r;
        let n = st.graph(gi).rank[ri].n;
        let first = st.graph(gi).rank[ri].v.first().copied().unwrap_or(NULLV);
        let base = if n > 0 && first != NULLV {
            st.node[first].order
        } else {
            0
        };
        mcc.vwin[gi][(ri - st.graph(gi).rank.base()) as usize] = Win {
            storage: DOT_ROOT,
            base,
        };
    }
}

/// `left2right` (mincross.c:564-586): must `v` stay left of `w`?
fn left2right(mcc: &Mcc, _g: &Graph, st: &DotState, gi: GraphIx, v: VNodeId, w: VNodeId) -> bool {
    // CLUSTER indicates orig nodes of clusters, and vnodes of skeletons
    if !mcc.re_mincross {
        if st.node[v].clust != st.node[w].clust
            && st.node[v].clust.is_some()
            && st.node[w].clust.is_some()
        {
            // the following allows cluster skeletons to be swapped
            if st.node[v].ranktype == CLUSTER && st.node[v].node_type == VIRTUAL {
                return false;
            }
            if st.node[w].ranktype == CLUSTER && st.node[w].node_type == VIRTUAL {
                return false;
            }
            return true;
        }
    } else if st.node[v].clust != st.node[w].clust {
        return true;
    }
    let m = st.graph(gi).rank[st.node[v].rank].flat.as_ref();
    let Some(m) = m else {
        return false;
    };
    let (v, w) = if st.graph(gi).flip() { (w, v) } else { (v, w) };
    m.get(st.node[v].low.max(0) as usize, st.node[w].low.max(0) as usize)
}

// --------------------------------------------------------------------- F-1
// The transpose-step adjacency tables (T11 exhaustion audit, finding F-1).
//
// `transpose_step`'s crossing evaluation is the port's hottest loop
// (out_cross + in_cross ≈ 89% of the crossings files), and each inner
// iteration walks `edge arena → EdgeInfo.tail/head → NodeInfo.order` — three
// dependent touches over 1072 B / 936 B records.  The tables freeze the three
// fields each read actually uses into one 16-byte record per edge, rebuilt
// once per step ([`Xt::build`], called from [`transpose_step_xt`]) and
// consulted by [`in_cross_xt`]/[`out_cross_xt`]; the gated-off shapes keep
// C's verbatim [`transpose_step`] body, dispatched once per rank in
// [`transpose`] on the per-graph decision ([`Mcc::xt_gate`]/[`Mcc::xt_refresh`],
// threshold [`XT_MIN_MEAN_DEG`]).  The tables are pure lookup — never
// iterated for output — and engine-local: no RULEBOOK amendment (audit F-1,
// "RULEBOOK amendment: not needed").

/// One adjacency record of the F-1 tables: exactly the three fields
/// `in_cross`/`out_cross` read per edge (mincross.c:596-598/:614-616), packed
/// side by side so one inner-loop iteration is one sequential 16-byte record
/// load instead of the dependent-load chain.
#[derive(Clone, Copy)]
struct Triple {
    /// `ND_order(agtail(*e))` (in) / `ND_order(aghead(*e))` (out).
    order: i32,
    /// `ED_xpenalty(*e)` (types.h:573 short).
    xpen: i32,
    /// `ED_tail_port(*e).p.x` (in) / `ED_head_port(*e).p.x` (out).
    port: f64,
}

/// The F-1 scratch: one snapshot of a rank row's in/out adjacency, hosted on
/// [`Mcc`] beside the `count`/`row`/`best` T9-C F6 precedent.  The Vecs are
/// reused across steps (each [`Xt::build`] clears and rewrites them before
/// any read — the RouteScratch full-rewrite discipline, RULEBOOK ledger #35
/// item 6), so a step allocates nothing in steady state.
#[derive(Default)]
struct Xt {
    /// Per-graph enablement decisions, indexed by `GraphIx` (the audit's
    /// enablement policy: one `bool` read per step, no per-rank check).
    /// Written only by [`Mcc::xt_refresh`] at the two row-fill points;
    /// `false` while a graph has no decision yet.
    on: Vec<bool>,
    /// Slot `i`'s in-triples are `inn[off_in[i]..off_in[i + 1]]`, in row
    /// order (the list order `in_cross` walks).
    off_in: Vec<u32>,
    /// Slot `i`'s out-triples, same shape ([`Self::out_range`]).
    off_out: Vec<u32>,
    inn: Vec<Triple>,
    out: Vec<Triple>,
}

impl Xt {
    /// The stored decision for `gi` (absent = off).
    #[inline]
    fn on(&self, gi: GraphIx) -> bool {
        self.on.get(gi).copied().unwrap_or(false)
    }

    fn store(&mut self, gi: GraphIx, on: bool) {
        if self.on.len() <= gi {
            self.on.resize(gi + 1, false);
        }
        self.on[gi] = on;
    }

    /// Rebuild the tables for rank `r`'s row (`n` nodes at window `w`): slot
    /// `i` holds row node `i`'s triples, in the node's own in/out list order.
    ///
    /// The snapshot is valid for the whole step: `exchange`
    /// (mincross.c:624-634) — the step's only `ND_order` writer — rewrites
    /// the two rank-`r` nodes it swaps, while every tabled edge endpoint
    /// lies OUTSIDE rank `r` (C's `in_cross`/`out_cross` read
    /// `ND_order(agtail/aghead(e))` of the adjacent-rank endpoints only;
    /// debug-pinned at build).  The row copy itself is not needed after the
    /// build: `transpose_step_xt` carries `(node, slot)` for `left`, and its
    /// `right` read at slot `i + 1` is untouched by the step's earlier
    /// exchanges (they reach slots ≤ `i` — C's own live-array read).
    fn build(&mut self, st: &DotState, w: Win, gi: GraphIx, r: i32, n: i32) {
        self.off_in.clear();
        self.off_in.push(0);
        self.off_out.clear();
        self.off_out.push(0);
        self.inn.clear();
        self.out.clear();
        let row =
            &st.graphs[w.storage].rank[r].v[w.base as usize..(w.base + n) as usize];
        for (i, &u) in row.iter().enumerate() {
            // The reorder pin at build time, in the phase's own coordinates
            // (slot-local over the graph's own array, base-offset for a
            // cluster window into the root — see reorder's pin note); the
            // exchanges inside the step preserve it for every slot they
            // have not reached, which is all the snapshot needs.
            let order_pin = if w.storage == gi {
                i as i32
            } else {
                w.base + i as i32
            };
            debug_assert_eq!(
                st.node[u].order,
                order_pin,
                "F-1 snapshot: ND_order == the phase's reorder pin"
            );
            for &e in &st.node[u].inn {
                let t = st.edge[e].tail;
                debug_assert_ne!(
                    st.node[t].rank,
                    r,
                    "F-1: tabled in-edge endpoint outside rank r (exchange-safety, mincross.c:624-634)"
                );
                self.inn.push(Triple {
                    order: st.node[t].order,
                    xpen: st.edge[e].xpenalty,
                    port: st.edge[e].tail_port.p.0,
                });
            }
            self.off_in.push(self.inn.len() as u32);
            for &e in &st.node[u].out {
                let h = st.edge[e].head;
                debug_assert_ne!(
                    st.node[h].rank,
                    r,
                    "F-1: tabled out-edge endpoint outside rank r (exchange-safety, mincross.c:624-634)"
                );
                self.out.push(Triple {
                    order: st.node[h].order,
                    xpen: st.edge[e].xpenalty,
                    port: st.edge[e].head_port.p.0,
                });
            }
            self.off_out.push(self.out.len() as u32);
        }
    }

    #[inline]
    fn in_range(&self, s: usize) -> &[Triple] {
        &self.inn[self.off_in[s] as usize..self.off_in[s + 1] as usize]
    }

    #[inline]
    fn out_range(&self, s: usize) -> &[Triple] {
        &self.out[self.off_out[s] as usize..self.off_out[s + 1] as usize]
    }
}

/// `in_cross` (mincross.c:588-605).  C's `cross` is int64_t while the
/// per-pair term is an int product.
fn in_cross(st: &DotState, v: VNodeId, w: VNodeId) -> i64 {
    let mut cross: i64 = 0;
    for &e2 in &st.node[w].inn {
        let cnt = st.edge[e2].xpenalty;
        let inv = st.node[st.edge[e2].tail].order;
        for &e1 in &st.node[v].inn {
            let t = st.node[st.edge[e1].tail].order - inv;
            if t > 0
                || (t == 0
                    && st.edge[e1].tail_port.p.0 > st.edge[e2].tail_port.p.0)
            {
                // C: `cross += ED_xpenalty(*e1) * cnt` — int product
                cross += (st.edge[e1].xpenalty * cnt) as i64;
            }
        }
    }
    cross
}

/// `out_cross` (mincross.c:607-622).  C's accumulator is plain `int`.
fn out_cross(st: &DotState, v: VNodeId, w: VNodeId) -> i32 {
    let mut cross: i32 = 0;
    for &e2 in &st.node[w].out {
        let cnt = st.edge[e2].xpenalty;
        let inv = st.node[st.edge[e2].head].order;
        for &e1 in &st.node[v].out {
            let t = st.node[st.edge[e1].head].order - inv;
            if t > 0
                || (t == 0 && st.edge[e1].head_port.p.0 > st.edge[e2].head_port.p.0)
            {
                cross += st.edge[e1].xpenalty * cnt;
            }
        }
    }
    cross
}

/// `in_cross` over the F-1 tables: the mincross.c:588-605 loop with each
/// `ND_order(agtail(e))` / `ED_xpenalty(e)` / `ED_tail_port(e).p.x` read
/// served by the snapshot triple.  Iteration order (w's in-list outer, v's
/// inner), the int product into the int64 accumulator, and the tie-break
/// compare are the original's verbatim.
fn in_cross_xt(xt: &Xt, vs: usize, ws: usize) -> i64 {
    let mut cross: i64 = 0;
    for e2 in xt.in_range(ws) {
        let cnt = e2.xpen;
        let inv = e2.order;
        for e1 in xt.in_range(vs) {
            let t = e1.order - inv;
            if t > 0 || (t == 0 && e1.port > e2.port) {
                cross += (e1.xpen * cnt) as i64;
            }
        }
    }
    cross
}

/// `out_cross` over the F-1 tables (mincross.c:607-622); the accumulator
/// stays a plain `int` like the original.
fn out_cross_xt(xt: &Xt, vs: usize, ws: usize) -> i32 {
    let mut cross: i32 = 0;
    for e2 in xt.out_range(ws) {
        let cnt = e2.xpen;
        let inv = e2.order;
        for e1 in xt.out_range(vs) {
            let t = e1.order - inv;
            if t > 0 || (t == 0 && e1.port > e2.port) {
                cross += e1.xpen * cnt;
            }
        }
    }
    cross
}

/// `exchange` (mincross.c:624-634): swap two nodes' positions — the ND_order
/// fields and the ROOT's rank-array slots (the window write is what makes
/// C's aliasing work; see the module docs).
fn exchange(mcc: &mut Mcc, st: &mut DotState, v: VNodeId, w: VNodeId) {
    let r = st.node[v].rank;
    let vi = st.node[v].order;
    let wi = st.node[w].order;
    st.node[v].order = wi;
    mcc.v_set(st, mcc.root, r, wi, v);
    st.node[w].order = vi;
    mcc.v_set(st, mcc.root, r, vi, w);
}

/// `transpose_step` (mincross.c:636-675): one bubble pass over rank `r`.
/// C walks the rank array with pointers; the port reads one slot per step
/// (`right`) and carries `left` across the iteration — after an exchange
/// slot `i + 1` holds the previous `left`, exactly as the array would.
///
/// This is the F-1-gated-off body: C's loop verbatim, reading `DotState`
/// directly.  It is kept as its own function — not an in-loop branch of the
/// table twin below — so the shapes the density gate skips execute exactly
/// the pre-F-1 code (byte-faithful by construction, and the gated-off
/// corpus classes keep their original codegen).  [`transpose`] dispatches.
fn transpose_step(mcc: &mut Mcc, g: &Graph, st: &mut DotState, gi: GraphIx, r: i32, reverse: bool) -> i64 {
    let mut rv: i64 = 0;
    st.graph_mut(gi).rank[r].candidate = false;
    let n = st.graph(gi).rank[r].n;
    let mut left = if n > 0 { mcc.v_get(st, gi, r, 0) } else { NULLV };
    for i in 0..n.max(0) - 1 {
        let i = i as i32;
        let right = mcc.v_get(st, gi, r, i + 1);
        debug_assert!(
            st.node[left].order < st.node[right].order,
            "mincross.c:645 assert(ND_order(v) < ND_order(w))"
        );
        if left2right(mcc, g, st, gi, left, right) {
            left = right;
            continue;
        }
        let mut c0: i64 = 0;
        let mut c1: i64 = 0;
        if r > 0 {
            c0 += in_cross(st, left, right) as i64;
            c1 += in_cross(st, right, left) as i64;
        }
        if st.graph(gi).rank[r + 1].n > 0 {
            c0 += out_cross(st, left, right) as i64;
            c1 += out_cross(st, right, left) as i64;
        }
        if c1 < c0 || (c0 > 0 && reverse && c1 == c0) {
            exchange(mcc, st, left, right);
            rv += c0 - c1;
            st.graph_mut(mcc.root).rank[r].valid = false;
            st.graph_mut(gi).rank[r].candidate = true;

            if r > st.graph(gi).minrank {
                st.graph_mut(mcc.root).rank[r - 1].valid = false;
                st.graph_mut(gi).rank[r - 1].candidate = true;
            }
            if r < st.graph(gi).maxrank {
                st.graph_mut(mcc.root).rank[r + 1].valid = false;
                st.graph_mut(gi).rank[r + 1].candidate = true;
            }
            // the exchange put `left` in slot i + 1: C's next v[i+1] read
            // sees it, so the carried node stays
        } else {
            // no exchange: slot i + 1 still holds `right`
            left = right;
        }
    }
    rv
}

/// [`transpose_step`] over the F-1 tables: the identical bubble pass with
/// each crossing evaluation served by the step's snapshot triples
/// ([`Xt::build`]).  Validity: the tables freeze `ND_order` values that
/// `exchange` cannot change within the step (mincross.c:624-634 rewrites
/// only the two rank-`r` nodes; every tabled edge endpoint is outside rank
/// `r`, debug-pinned at build), so the two twins decide every pair alike.
fn transpose_step_xt(mcc: &mut Mcc, g: &Graph, st: &mut DotState, gi: GraphIx, r: i32, reverse: bool) -> i64 {
    let mut rv: i64 = 0;
    st.graph_mut(gi).rank[r].candidate = false;
    let n = st.graph(gi).rank[r].n;
    // The step's tables, taken out of `mcc` for the loop (the exchange below
    // needs `&mut Mcc`) and put back at return — the buffers survive across
    // steps and `Xt::build` fully rewrites them before any read.
    let mut xt = std::mem::take(&mut mcc.xt);
    if n > 1 {
        let w = mcc.win(st, gi, r);
        xt.build(st, w, gi, r, n);
    }
    let mut left = if n > 0 { mcc.v_get(st, gi, r, 0) } else { NULLV };
    // `left`'s slot in the snapshot; the two move together (`right` is always
    // slot i + 1 — untouched by the step's earlier exchanges, which reach
    // slots ≤ i, so the live read is still the snapshot's node).
    let mut lslot = 0usize;
    for i in 0..n.max(0) - 1 {
        let i = i as i32;
        let right = mcc.v_get(st, gi, r, i + 1);
        let rslot = i as usize + 1;
        debug_assert!(
            st.node[left].order < st.node[right].order,
            "mincross.c:645 assert(ND_order(v) < ND_order(w))"
        );
        if left2right(mcc, g, st, gi, left, right) {
            left = right;
            lslot = rslot;
            continue;
        }
        let mut c0: i64 = 0;
        let mut c1: i64 = 0;
        if r > 0 {
            c0 += in_cross_xt(&xt, lslot, rslot);
            c1 += in_cross_xt(&xt, rslot, lslot);
        }
        if st.graph(gi).rank[r + 1].n > 0 {
            c0 += out_cross_xt(&xt, lslot, rslot) as i64;
            c1 += out_cross_xt(&xt, rslot, lslot) as i64;
        }
        if c1 < c0 || (c0 > 0 && reverse && c1 == c0) {
            exchange(mcc, st, left, right);
            rv += c0 - c1;
            st.graph_mut(mcc.root).rank[r].valid = false;
            st.graph_mut(gi).rank[r].candidate = true;

            if r > st.graph(gi).minrank {
                st.graph_mut(mcc.root).rank[r - 1].valid = false;
                st.graph_mut(gi).rank[r - 1].candidate = true;
            }
            if r < st.graph(gi).maxrank {
                st.graph_mut(mcc.root).rank[r + 1].valid = false;
                st.graph_mut(gi).rank[r + 1].candidate = true;
            }
            // the exchange put `left` in slot i + 1: C's next v[i+1] read
            // sees it, so the carried node stays (its snapshot slot too)
        } else {
            // no exchange: slot i + 1 still holds `right`
            left = right;
            lslot = rslot;
        }
    }
    mcc.xt = xt;
    rv
}

/// `transpose` (mincross.c:677-691): bubble until a whole round changes
/// nothing (`while (delta >= 1)`).
fn transpose(mcc: &mut Mcc, g: &Graph, st: &mut DotState, gi: GraphIx, reverse: bool) {
    for r in st.graph(gi).minrank..=st.graph(gi).maxrank {
        st.graph_mut(gi).rank[r].candidate = true;
    }
    let mut delta: i64;
    loop {
        delta = 0;
        for r in st.graph(gi).minrank..=st.graph(gi).maxrank {
            if st.graph(gi).rank[r].candidate {
                // F-1 dispatch: one decision per graph per phase, pinned by
                // [`Mcc::xt_refresh`] at the row-fill points.
                delta += if mcc.xt.on(gi) {
                    transpose_step_xt(mcc, g, st, gi, r, reverse)
                } else {
                    transpose_step(mcc, g, st, gi, r, reverse)
                };
            }
        }
        if delta < 1 {
            break;
        }
    }
}

/// `mincross` (mincross.c:693-754): the iteration driver.  C returns the
/// best crossing count, -1 on the build_ranks failure (the port's `Err`).
fn mincross(
    mcc: &mut Mcc,
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    gi: GraphIx,
    startpass: i32,
) -> Result<i64, LayoutFailure> {
    let endpass = 2;
    let mut maxthispass;
    let (mut cur_cross, mut best_cross) = if startpass > 1 {
        let c = ncross(mcc, st);
        save_best(mcc, st, gi);
        (c, c)
    } else {
        (i64::MAX, i64::MAX)
    };
    for pass in startpass..=endpass {
        if pass <= 1 {
            maxthispass = 4.min(mcc.max_iter);
            if gi == DOT_ROOT {
                build_ranks(mcc, g, st, gi, pass)?;
            }
            if pass == 0 {
                flat_breakcycles(mcc, ctx, g, st, gi);
            }
            flat_reorder(mcc, ctx, g, st, gi);

            cur_cross = ncross(mcc, st);
            if cur_cross <= best_cross {
                save_best(mcc, st, gi);
                best_cross = cur_cross;
            }
        } else {
            maxthispass = mcc.max_iter;
            if cur_cross > best_cross {
                restore_best(mcc, st, gi);
            }
            cur_cross = best_cross;
        }
        let mut trying: i32 = 0;
        for iter in 0..maxthispass {
            // mincross.c:726-730 — `if (Verbose) fprintf(stderr, "mincross:
            // pass %d iter %d trying %d cur_cross %lld best_cross %lld\n",
            // …)` — the documented-unported trace channel; no side effects.
            let _ = (pass, iter, trying, cur_cross, best_cross);
            if trying >= mcc.min_quit {
                break;
            }
            trying += 1;
            if cur_cross == 0 {
                break;
            }
            mincross_step(mcc, g, st, gi, iter);
            cur_cross = ncross(mcc, st);
            if cur_cross <= best_cross {
                save_best(mcc, st, gi);
                if (cur_cross as f64) < CONVERGENCE * best_cross as f64 {
                    trying = 0;
                }
                best_cross = cur_cross;
            }
        }
        if cur_cross == 0 {
            break;
        }
    }
    if cur_cross > best_cross {
        restore_best(mcc, st, gi);
    }
    if best_cross > 0 {
        transpose(mcc, g, st, gi, false);
        best_cross = ncross(mcc, st);
    }

    Ok(best_cross)
}

/// `restore_best` (mincross.c:756-771): ND_order = saveorder (the
/// `ND_coord.x` overload, mincross.c:113), then re-sort each rank's window
/// by that order (nodeposcmpf).
fn restore_best(mcc: &mut Mcc, st: &mut DotState, gi: GraphIx) {
    for r in st.graph(gi).minrank..=st.graph(gi).maxrank {
        let n = st.graph(gi).rank[r].n;
        for i in 0..n {
            let v = mcc.v_get(st, gi, r, i);
            // ND_order(n) = saveorder(n) — C's int = (double) conversion.
            // saveorder IS ND_coord(v).x (mincross.c:113), and ND_coord is
            // the T5-R1 additive state.rs field, so this cross-lane
            // dependency (mincross over a position-phase field) is per C.
            st.node[v].order = st.node[v].coord.0 as i32;
        }
    }
    for r in st.graph(gi).minrank..=st.graph(gi).maxrank {
        st.graph_mut(mcc.root).rank[r].valid = false;
        // qsort(GD_rank(g)[r].v, n, nodeposcmpf) — sorts the window, i.e.
        // the root's array slice in C.  Keys are the nodes' ND_order values
        // (cached in the row — no orders change inside the sort), unique
        // within the rank, so the sort's stability is unobservable and the
        // integer compare is nodeposcmpf verbatim.  T9-C F6: the rows live
        // in the shared Mcc scratch, not a fresh Vec per rank per call.
        let w = mcc.win(st, gi, r);
        let n = st.graph(gi).rank[r].n as usize;
        mcc.best.clear();
        mcc.best.extend(
            st.graphs[w.storage].rank[r].v[w.base as usize..w.base as usize + n]
                .iter()
                .map(|&v| (st.node[v].order, v)),
        );
        mcc.best.sort_unstable_by_key(|&(key, _)| key);
        for (i, &(_, v)) in mcc.best.iter().enumerate() {
            st.graphs[w.storage].rank[r].v[w.base as usize + i] = v;
        }
    }
}

/// `save_best` (mincross.c:773-782): saveorder(n) = ND_order(n).
fn save_best(mcc: &mut Mcc, st: &mut DotState, gi: GraphIx) {
    for r in st.graph(gi).minrank..=st.graph(gi).maxrank {
        let n = st.graph(gi).rank[r].n;
        for i in 0..n {
            let v = mcc.v_get(st, gi, r, i);
            st.node[v].coord.0 = st.node[v].order as f64;
        }
    }
}

/// `merge_components` (mincross.c:785-805): splice the component lists into
/// one, and adopt the global rank limits.
fn merge_components(mcc: &mut Mcc, st: &mut DotState, gi: GraphIx) {
    if st.graph(gi).comp.len() <= 1 {
        return;
    }
    let mut u: Option<VNodeId> = None;
    for c in 0..st.graph(gi).comp.len() {
        let mut v = st.graph(gi).comp[c].expect("GD_comp(g).list[c]");
        if let Some(uu) = u {
            st.node[uu].next = Some(v);
        }
        st.node[v].prev = u;
        while let Some(next) = st.node[v].next {
            v = next;
        }
        u = Some(v);
    }
    st.graph_mut(gi).comp = vec![st.graph(gi).comp[0]]; // GD_comp(g).size = 1
    st.graph_mut(gi).nlist = st.graph(gi).comp[0];
    st.graph_mut(gi).minrank = mcc.global_min_rank;
    st.graph_mut(gi).maxrank = mcc.global_max_rank;
}

/// `merge2` (mincross.c:808-831): merge connected components, create
/// globally consistent rank lists (`v = av` is the window base reset).
fn merge2(mcc: &mut Mcc, st: &mut DotState, gi: GraphIx) {
    merge_components(mcc, st, gi);

    for r in st.graph(gi).minrank..=st.graph(gi).maxrank {
        let ri = r;
        let an = st.graph(gi).rank[ri].an;
        st.graph_mut(gi).rank[ri].n = an;
        // GD_rank(g)[r].v = GD_rank(g)[r].av — one buffer in C; the port's
        // materialized pair re-sync here keeps flat.c:25's assert true
        // through the clone/split sites (flat.rs make_vn_slot).
        {
            let cur = st.graph(gi).rank[ri].v.clone();
            st.graph_mut(gi).rank[ri].av = cur;
        }
        mcc.vwin[gi][(ri - st.graph(gi).rank.base()) as usize].base = 0; // GD_rank(g)[r].v = GD_rank(g)[r].av
        for i in 0..an {
            let v = st.graph(gi).rank[ri].v[i as usize];
            if v == NULLV {
                // mincross.c:822-824 — `if (Verbose) fprintf(stderr,
                // "merge2: graph %s, rank %d has only %d < %d nodes\n", …)`
                // — unported trace; the guarded side effect is ported.
                st.graph_mut(gi).rank[ri].n = i;
                break;
            }
            st.node[v].order = i;
        }
    }
    // F-1: merge2 just refilled the root's rows with the merged components —
    // the remincross pass's transposes (and any later ones) read the decision
    // pinned here (see [`Mcc::xt_gate`]'s validity note).
    mcc.xt_refresh(st, gi);
}

/// `cleanup2` (mincross.c:833-870): free the scratch lists, fix the
/// clusters' vlists, finalize ND_order, and drop the FLATORDER temporaries
/// and the per-rank flat matrices.
fn cleanup2(mcc: &mut Mcc, g: &Graph, st: &mut DotState, gi: GraphIx, nc: i64, has_vlists: bool) {
    if !mcc.ti_list.is_empty() {
        mcc.ti_list = Vec::new(); // free(TI_list); TI_list = NULL
    }
    if !mcc.te_list.is_empty() {
        mcc.te_list = Vec::new(); // free(TE_list); TE_list = NULL
    }
    // fix vlists of clusters
    if has_vlists {
        let n_cluster = st.graph(gi).n_cluster;
        for c in 1..=n_cluster {
            let clust = st.graph(gi).clusters[c - 1];
            rec_reset_vlists(mcc, g, st, clust);
        }
    }

    // remove node temporary edges for ordering nodes
    for r in st.graph(gi).minrank..=st.graph(gi).maxrank {
        let ri = r;
        let n = st.graph(gi).rank[ri].n;
        for i in 0..n {
            let v = mcc.v_get(st, gi, r, i);
            st.node[v].order = i;
            // `for (j = 0; (e = ND_flat_out(v).list[j]); j++) if FLATORDER
            // { delete_flat_edge(e); free(e); j--; }` — the delete shifts
            // the swapped-in element into slot j, so j does not advance.
            let mut j = 0usize;
            while j < st.node[v].flat_out.len() {
                let e = st.node[v].flat_out[j];
                if st.edge[e].edge_type == FLATORDER {
                    // C also frees the edge record; the port's arena entry
                    // simply becomes unreachable.
                    delete_flat_edge(st, e);
                } else {
                    j += 1;
                }
            }
        }
        free_matrix(&mut st.graph_mut(gi).rank[ri].flat);
    }
    // mincross.c:867-869 — `if (Verbose) fprintf(stderr, "mincross %s: %lld
    // crossings, %.2f secs.\n", agnameof(g), nc, elapsed_sec())` — unported
    // trace channel (and C's timer), no side effects.
    let _ = nc;
}

/// `neighbor` (mincross.c:872-882): the node `dir` steps away in the ROOT's
/// rank array, or C's NULL.  C reads `v[ND_order(v) + 1]` unchecked for
/// dir > 0 — in-bounds NULL while the sentinel sits inside the allocation,
/// one-past-the-end UB at `order + 1 == an` (never hit on the corpus); the
/// port's out-of-range read is C's NULL.
fn neighbor(mcc: &Mcc, st: &DotState, v: VNodeId, dir: i32) -> Option<VNodeId> {
    // C's `assert(v)` is a non-NULL check on a reference the port cannot
    // violate (VNodeId is always valid).
    let r = st.node[v].rank;
    let order = st.node[v].order;
    let w = mcc.vwin[mcc.root][(r - st.graph(mcc.root).rank.base()) as usize];
    let idx = w.base + if dir < 0 {
        if order > 0 {
            order - 1
        } else {
            // C reads v[-1] — UB the callers' guards preclude; the port
            // returns NULL, the assert's `rv == 0` arm.
            return None;
        }
    } else {
        order + 1
    };
    if idx < 0 {
        return None;
    }
    let slot = st.graphs[w.storage].rank[r].v.get(idx as usize).copied();
    match slot {
        Some(rv) if rv != NULLV => {
            debug_assert!(
                (st.node[rv].order - order) * dir > 0,
                "mincross.c:880 assert(rv == 0 || (ND_order(rv) - ND_order(v)) * dir > 0)"
            );
            Some(rv)
        }
        _ => None,
    }
}

/// `is_a_normal_node_of` (mincross.c:884-886).
fn is_a_normal_node_of(g: &Graph, st: &DotState, gi: GraphIx, v: VNodeId) -> bool {
    st.node[v].node_type == NORMAL && agcontains_node(st, g, gi, v)
}

/// `is_a_vnode_of_an_edge_of` (mincross.c:888-897).
fn is_a_vnode_of_an_edge_of(g: &Graph, st: &DotState, gi: GraphIx, v: VNodeId) -> bool {
    if st.node[v].node_type == VIRTUAL && st.node[v].inn.len() == 1 && st.node[v].out.len() == 1 {
        let mut e = st.node[v].out[0];
        // `while (ED_edge_type(e) != NORMAL) e = ED_to_orig(e);` — C would
        // NULL-deref on a chain without an original; the port names it.
        while st.edge[e].edge_type != NORMAL {
            e = st.edge[e]
                .to_orig
                .expect("mincross.c:891 ED_to_orig chain reaches a NORMAL edge");
        }
        if agcontains_edge(st, g, gi, e) {
            return true;
        }
    }
    false
}

/// `inside_cluster` (mincross.c:899-901).
fn inside_cluster(g: &Graph, st: &DotState, gi: GraphIx, v: VNodeId) -> bool {
    is_a_normal_node_of(g, st, gi, v) || is_a_vnode_of_an_edge_of(g, st, gi, v)
}

/// `furthestnode` (mincross.c:903-912).
fn furthestnode(mcc: &Mcc, g: &Graph, st: &DotState, gi: GraphIx, v: VNodeId, dir: i32) -> VNodeId {
    let mut rv = v;
    let mut u = v;
    while let Some(next) = neighbor(mcc, st, u, dir) {
        u = next;
        if is_a_normal_node_of(g, st, gi, u) {
            rv = u;
        } else if is_a_vnode_of_an_edge_of(g, st, gi, u) {
            rv = u;
        }
    }
    rv
}

/// `save_vlist` (mincross.c:914-921): remember each rank's first element so
/// `rec_reset_vlists` can re-derive the window after the final reordering.
/// C exports this (`void save_vlist`, mincross.c:914) — the cluster code's
/// vlist maintenance sits on top of it.
pub fn save_vlist(mcc: &mut Mcc, st: &mut DotState, gi: GraphIx) {
    if !st.graph(gi).rankleader.is_empty() {
        for r in st.graph(gi).minrank..=st.graph(gi).maxrank {
            let v0 = mcc.v_get(st, gi, r, 0);
            st.graph_mut(gi).rankleader[r as usize] = if v0 == NULLV { None } else { Some(v0) };
        }
    }
}

/// `rec_save_vlists` (mincross.c:923-929).
pub fn rec_save_vlists(mcc: &mut Mcc, g: &Graph, st: &mut DotState, gi: GraphIx) {
    save_vlist(mcc, st, gi);
    let n_cluster = st.graph(gi).n_cluster;
    for c in 1..=n_cluster {
        let clust = st.graph(gi).clusters[c - 1];
        rec_save_vlists(mcc, g, st, clust);
    }
}

/// `rec_reset_vlists` (mincross.c:931-954): re-install
/// `GD_rank(g)[r].v = GD_rank(dot_root(g))[r].v + ND_order(u)` — the
/// window model's second installation point (module docs).  The DEBUG-only
/// `node_in_root_vlist(v)` (mincross.c:943) and
/// `assert(GD_rank(dot_root(g))[r].v[ND_order(u)] == u)` (mincross.c:948-950)
/// are documented-not-ported.
pub fn rec_reset_vlists(mcc: &mut Mcc, g: &Graph, st: &mut DotState, gi: GraphIx) {
    // fix vlists of sub-clusters
    let n_cluster = st.graph(gi).n_cluster;
    for c in 1..=n_cluster {
        let clust = st.graph(gi).clusters[c - 1];
        rec_reset_vlists(mcc, g, st, clust);
    }

    if !st.graph(gi).rankleader.is_empty() {
        for r in st.graph(gi).minrank..=st.graph(gi).maxrank {
            let v = match st.graph(gi).rankleader[r as usize] {
                Some(v) => v,
                None => continue,
            };
            let u = furthestnode(mcc, g, st, gi, v, -1);
            let w = furthestnode(mcc, g, st, gi, v, 1);
            st.graph_mut(gi).rankleader[r as usize] = Some(u);
            let u_order = st.node[u].order;
            let w_order = st.node[w].order;
            // GD_rank(g)[r].v = GD_rank(dot_root(g))[r].v + ND_order(u)
            mcc.vwin[gi][(r - st.graph(gi).rank.base()) as usize] = Win {
                storage: DOT_ROOT,
                base: u_order,
            };
            st.graph_mut(gi).rank[r].n = w_order - u_order + 1;
            // Materialize the window copy: C's GD_rank(g)[r].v is a live
            // pointer into the root's array (cluster.c:242 aliasing), so
            // every reader after cleanup2 — position.c's contain_nodes/
            // separate_subclust and T6's flat/conc/splines — sees the
            // reordered window.  The port's Vec cannot alias the root
            // arena, and cleanup2 runs after mincross's last reorder, so
            // copying the slice here is exact for the rest of dot_layout.
            let win = st.graph(DOT_ROOT).rank[r].v
                [u_order as usize..=(w_order as usize)]
                .to_vec();
            st.graph_mut(gi).rank[r].av.clone_from(&win);
            st.graph_mut(gi).rank[r].v = win;
        }
    }
}

/// The filler nodes' model-name prefix.  C's `agnode(sg, NULL, 1)`
/// (mincross.c:991) leaves the node anonymous — `agnameof` renders `%<id>`
/// (id.c:155-167) from the shared odd-stride counter, which the port cannot
/// reproduce after parsing.  The model keys nodes by name, so the filler gets
/// a name no input can spell: the lexer routes every `%`-spelled name through
/// the internal map, which replaces it with a drawn odd id (`%1`, `%3`, …),
/// so a `%`-prefixed *non-numeric* spelling never becomes a model key.  The
/// name is unobservable in every completed run — `removeFill`
/// (dotinit.c:258-274) deletes the filler before every output surface; the
/// reference's `phase=2`/`phase=3` paths, the only ones that would print it,
/// crash (out of contract), and there the port at least emits valid syntax.
const FILLER_NAME_PREFIX: &str = "%_new_rank_";

/// `sg = agsubg(dot_root(g), "_new_rank", 1)` (mincross.c:990): open (or find)
/// the root's filler subgraph and give it a [`state::GraphInfo`].  The
/// subgraph is the root's LAST child, so its preorder slot is the arena's end
/// (`dot_init_subg`'s invariant: GraphIx is preorder).
fn new_rank_subgraph(g: &mut Graph, st: &mut DotState) -> GraphIx {
    let idx = g.open_subgraph(&[], Some("_new_rank"));
    // a user-written `_new_rank` subgraph already has a GraphInfo (dot_init_subg
    // walked it) — C's `agsubg(…, 1)` reuses the same object, so must we
    if let Some(gi) = (0..st.graphs.len()).find(|&gi| st.graphs[gi].path == [idx]) {
        return gi;
    }
    let gi = st.graphs.len();
    st.graphs.push(state::GraphInfo {
        path: vec![idx],
        parent: Some(DOT_ROOT),
        ..state::GraphInfo::default()
    });
    st.graph_mut(DOT_ROOT).children.push(gi);
    st.touch_model_all();
    gi
}

/// `realFillRanks` (mincross.c:967-1002): guarantee every cluster has a node
/// on every rank, creating a small filler node in the `_new_rank` subgraph
/// where none exists.
///
/// The filler is a REAL model node (`agnode`, mincross.c:991) — it enters the
/// node table and the root's dict, is installed into the cluster's dict
/// (`agsubnode`, :999) and only there, and lives in [`DotState::node`] at the
/// arena index that equals its `NodeId`.  C then sets `ND_rank`, `ND_lw`/
/// `ND_rw` (0.5), `ND_ht` (1) and `ND_UF_size` (1); everything else is the
/// zeroed `agbindrec` record — `ND_node_type` stays NORMAL.
fn real_fill_ranks(
    g: &mut Graph,
    st: &mut DotState,
    gi: GraphIx,
    ranks: &mut Vec<bool>,
    sg: &mut Option<GraphIx>,
    fill_seq: &mut u32,
) {
    let n_cluster = st.graph(gi).n_cluster;
    for c in 1..=n_cluster {
        let clust = st.graph(gi).clusters[c - 1];
        real_fill_ranks(g, st, clust, ranks, sg, fill_seq);
    }

    if gi == DOT_ROOT {
        return; // dot_root(g) == g (mincross.c:975)
    }
    for b in ranks.iter_mut() {
        *b = false; // bitarray_clear
    }
    for n in members_of(st, g, gi) {
        let rank = st.node[n].rank.max(0) as usize;
        if rank < ranks.len() {
            ranks[rank] = true;
        }
        // `for (e = agfstout(g, n); e; e = agnxtout(g, e))` — the graph's
        // member edges, not the node's global fast list
        for e in graph_out_edges(st, g, gi, n) {
            let head_rank = st.node[st.edge[e].head].rank;
            let mut i = st.node[n].rank + 1;
            while i <= head_rank {
                if (i as usize) < ranks.len() {
                    ranks[i as usize] = true;
                }
                i += 1;
            }
        }
    }
    let mut name = String::new();
    for i in st.graph(gi).minrank..=st.graph(gi).maxrank {
        if !ranks[i as usize] {
            // mincross.c:987-999
            let sgi = *sg.get_or_insert_with(|| new_rank_subgraph(g, st));
            let sg_path = st.graph(sgi).path.clone();
            name.clear();
            let _ = std::fmt::Write::write_fmt(&mut name, format_args!("{FILLER_NAME_PREFIX}{fill_seq}"));
            *fill_seq += 1;
            let id = g.add_node(&sg_path, &name); // agnode(sg, NULL, 1)
            debug_assert_eq!(id, st.node.len(), "arena index == NodeId");
            let cluster_path = st.graph(gi).path.clone();
            g.add_node(&cluster_path, &name); // agsubnode(g, n, 1)
            st.node.push(state::NodeInfo {
                rank: i,
                lw: 0.5,
                rw: 0.5,
                ht: 1.0,
                uf_size: 1,
                ..state::NodeInfo::default()
            });
            st.touch_model_all(); // the new node's dict images
        }
    }
}

/// `fillRanks` (mincross.c:1004-1009).
fn fill_ranks(g: &mut Graph, st: &mut DotState, gi: GraphIx) {
    let rnks_sz = (st.graph(gi).maxrank + 2).max(0) as usize;
    let mut rnks = vec![false; rnks_sz]; // bitarray_new
    let mut sg: Option<GraphIx> = None;
    let mut fill_seq = 0u32;
    real_fill_ranks(g, st, gi, &mut rnks, &mut sg, &mut fill_seq);
    // bitarray_reset(&rnks) — drop
}

/// `init_mincross` (mincross.c:1011-1032).  mincross.c:1014-1015 — `if
/// (Verbose) start_timer();` — the unported trace/timer channel.
fn init_mincross(
    mcc: &mut Mcc,
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    gi: GraphIx,
) -> Result<(), LayoutFailure> {
    mcc.re_mincross = false;
    mcc.root = gi;
    // alloc +1 for the null terminator usage in do_ordering() — the port's
    // Vec does not need the slack; the +1 is kept for the allocation-size
    // audit trail.  `agnedges(dot_root(g))` counts the model graph's edges.
    let size = g.edges.len() + 1;
    mcc.te_list = vec![NULLV; size]; // gv_calloc zeros; NULLV is C's NULL
    mcc.ti_list = vec![0; size];
    mincross_options(mcc, g);
    if st.graph(gi).flags & NEW_RANK != 0 {
        fill_ranks(g, st, gi);
    }
    // class2(g) — T4-R1: mincross consumes class2; its virtual_weight
    // (class2.rs:45, anchored at mincross.c:1726) stays hosted there and is
    // PRIVATE, so this pointer is documentation, not an import.
    class2::class2(ctx, g, st, gi)?;
    decomp::decompose(ctx, g, st, gi, 1);
    allocate_ranks(mcc, g, st, gi);
    ordered_edges(ctx, mcc, g, st, gi);
    mcc.global_min_rank = st.graph(gi).minrank;
    mcc.global_max_rank = st.graph(gi).maxrank;
    Ok(())
}

/// `flat_rev` (mincross.c:1034-1058): reverse a flat edge that closes a
/// cycle — merge into an existing reverse flat edge or create one.
fn flat_rev(
    _mcc: &mut Mcc,
    ctx: &mut LayoutCtx,
    _g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    e: EdgeIx,
) {
    let head = st.edge[e].head;
    let tail = st.edge[e].tail;
    // scan the head's flat_out for an edge whose head is `e`'s tail
    let mut rev: Option<EdgeIx> = None;
    for j in 0..st.node[head].flat_out.len() {
        let cand = st.node[head].flat_out[j];
        if st.edge[cand].head == tail {
            rev = Some(cand);
            break;
        }
    }
    match rev {
        Some(rev) => {
            merge_oneway(ctx, st, e, rev);
            if st.edge[rev].edge_type == FLATORDER && st.edge[rev].to_orig.is_none() {
                st.edge[rev].to_orig = Some(e);
            }
            // AD-5: C's elist_append(e, ND_other(agtail(e))) also allocates
            // the list, so the pointer is non-NULL afterwards; the port
            // models that pointer as the other_list bit, and the dotsplines
            // collection gates its ND_other arm on the bit — without it the
            // moved edge is invisible at routing time and the opposite flat
            // edge loses its group partner (g038/g132/g143 class).
            // AD-5: C's elist_append also allocates ND_other's list, so the
            // pointer is non-NULL afterwards; the port models that pointer
            // as the other_list bit and the dotsplines collection gates its
            // ND_other arm on the bit.
            st.node[tail].other_list = true;
            st.node[tail].other.push(e);
        }
        None => {
            let rev = new_virtual_edge(st, head, tail, Some(e));
            if st.edge[e].edge_type == FLATORDER {
                st.edge[rev].edge_type = FLATORDER;
            } else {
                st.edge[rev].edge_type = REVERSED;
            }
            // `ED_label(rev) = ED_label(e);` (mincross.c:1055) — one record:
            // the clone carries the values, `label_alias` routes the writes
            st.edge[rev].label = st.edge[e].label.clone();
            st.edge[rev].label_alias = Some(st.label_owner(e));
            flat_edge(st, gi, rev);
        }
    }
}

/// `flat_search` (mincross.c:1060-1091): DFS over the rank's flat edges,
/// recording the constraint matrix and deleting/reversing the edges that
/// close cycles.  C holds `M = GD_rank(g)[ND_rank(v)].flat` (mincross.c:1064)
/// as a pointer every recursion frame re-reads — all frames of one rank
/// share it, since flat edges never leave the rank.  The port carries it as
/// the `m` parameter instead: [`flat_breakcycles`] owns the matrix across
/// the whole search window and stores it into `rank[r].flat` where C's
/// allocation arm stored it (nothing reads that field in between — C's only
/// readers are flat_search itself, `left2right`'s post-search reads at
/// mincross.c:579, and cleanup2's free at :865).
fn flat_search(
    mcc: &mut Mcc,
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    m: &mut AdjMatrix,
    v: VNodeId,
) {
    st.node[v].mark = 1;
    st.node[v].onstack = true;
    let hascl = st.graph(DOT_ROOT).n_cluster > 0;
    // C's `for (i = 0; (e = list[i]); i++)` — BOTH onstack sub-arms net a
    // zero index advance, so the swap-in edge at slot i is revisited: C's
    // `delete_flat_edge(e); i--;` (mincross.c:1078-1079) is followed, in
    // both arms, by the for's own `i++` — the FLATORDER arm reaches it via
    // `continue` (mincross.c:1080-1081), the flat_rev arm by fall-through
    // (:1082).  Net: i unchanged, swap-in edge revisited.
    let mut i = 0usize;
    while i < st.node[v].flat_out.len() {
        let e = st.node[v].flat_out[i];
        if hascl && !(agcontains_node(st, g, gi, st.edge[e].tail)
            && agcontains_node(st, g, gi, st.edge[e].head))
        {
            i += 1;
            continue;
        }
        if st.edge[e].weight == 0 {
            i += 1;
            continue;
        }
        let head = st.edge[e].head;
        let tail = st.edge[e].tail;
        if st.node[head].onstack {
            // flatindex = ND_low (mincross.c:114), the within-rank index
            // flat_breakcycles installed; C's argument order is
            // (flatindex(aghead(e)), flatindex(agtail(e)))
            // (mincross.c:1076-1077).
            m.set(
                st.node[head].low.max(0) as usize,
                st.node[tail].low.max(0) as usize,
            );
            delete_flat_edge(st, e);
            if st.edge[e].edge_type == FLATORDER {
                // C: `i--; continue` — i-- (:1079) + the for's i++ net zero
                continue; // i stays: the swap-in edge is revisited
            }
            flat_rev(mcc, ctx, g, st, gi, e);
            // C: `i--` (:1079) + the for's `i++` net zero — no advance
            // here either; the swap-in edge at slot i is revisited.
        } else {
            m.set(
                st.node[tail].low.max(0) as usize,
                st.node[head].low.max(0) as usize,
            );
            if st.node[head].mark == 0 {
                flat_search(mcc, ctx, g, st, gi, m, head);
            }
            i += 1;
        }
    }
    st.node[v].onstack = false;
}

/// `flat_breakcycles` (mincross.c:1093-1118): build each rank's flat-edge
/// constraint matrix and break the cycles in it.  C stores the matrix into
/// `GD_rank(g)[r].flat` inside the ND_low scan (mincross.c:1105-1106); the
/// port keeps it in the local `m` through [`flat_search`]'s window and
/// stores it into the same field afterwards — observationally identical,
/// because nothing reads `rank[r].flat` between the allocation and the
/// searches (see [`flat_search`]'s doc).
fn flat_breakcycles(mcc: &mut Mcc, ctx: &mut LayoutCtx, g: &Graph, st: &mut DotState, gi: GraphIx) {
    for r in st.graph(gi).minrank..=st.graph(gi).maxrank {
        let ri = r;
        let n = st.graph(gi).rank[ri].n;
        let mut m: Option<AdjMatrix> = None; // GD_rank(g)[r].flat
        for i in 0..n {
            let v = mcc.v_get(st, gi, r, i);
            st.node[v].mark = 0;
            st.node[v].onstack = false;
            st.node[v].low = i; // flatindex (mincross.c:114)
            if !st.node[v].flat_out.is_empty() && m.is_none() {
                m = Some(new_matrix(n.max(0) as usize, n.max(0) as usize));
            }
        }
        if let Some(mut m) = m {
            for i in 0..n {
                let v = mcc.v_get(st, gi, r, i);
                if st.node[v].mark == 0 {
                    flat_search(mcc, ctx, g, st, gi, &mut m, v);
                }
            }
            st.graph_mut(gi).rank[ri].flat = Some(m);
            // C frees this matrix by value in cleanup2, leaving the field
            // dangling-non-NULL; the port frees to None and records the
            // allocation here (state.rs's `flat_allocated`, flat.c:279's
            // abomination gate reads it).
            st.graph_mut(gi).rank[ri].flat_allocated = true;
        }
    }
}

/// `constraining_flat_edge` (mincross.c:1298-1306).
fn constraining_flat_edge(g: &Graph, st: &DotState, gi: GraphIx, e: EdgeIx) -> bool {
    if st.edge[e].weight == 0 {
        return false;
    }
    if !inside_cluster(g, st, gi, st.edge[e].tail) {
        return false;
    }
    if !inside_cluster(g, st, gi, st.edge[e].head) {
        return false;
    }
    true
}

/// `postorder` (mincross.c:1311-1326): construct nodes reachable from `v`
/// in post-order — the same as a reverse topological sort.
fn postorder(
    mcc: &mut Mcc,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    v: VNodeId,
    list: &mut Vec<VNodeId>,
    r: i32,
) {
    st.node[v].mark = 1;
    // `for (i = 0; (e = ND_flat_out(v).list[i]); i++)` — no deletion in this
    // walk, so a snapshot is safe
    for &e in st.node[v].flat_out.clone().iter() {
        if !constraining_flat_edge(g, st, gi, e) {
            continue;
        }
        let head = st.edge[e].head;
        if st.node[head].mark == 0 {
            postorder(mcc, g, st, gi, head, list, r);
        }
    }
    debug_assert!(
        st.node[v].rank == r,
        "mincross.c:1324 assert(ND_rank(v) == r)"
    );
    list.push(v);
}

/// `flat_reorder` (mincross.c:1328-1401): topologically order each rank's
/// flat-edge constraints, then force the nonconstraint flat edges LR.
fn flat_reorder(mcc: &mut Mcc, ctx: &mut LayoutCtx, g: &Graph, st: &mut DotState, gi: GraphIx) {
    if !st.graph(gi).has_flat_edges {
        return;
    }
    for r in st.graph(gi).minrank..=st.graph(gi).maxrank {
        let ri = r;
        if st.graph(gi).rank[ri].n == 0 {
            continue;
        }
        let base_order = {
            let v0 = mcc.v_get(st, gi, r, 0);
            st.node[v0].order
        };
        for i in 0..st.graph(gi).rank[ri].n {
            let v = mcc.v_get(st, gi, r, i);
            st.node[v].mark = 0;
        }
        let mut temprank: Vec<VNodeId> = Vec::new();

        // construct reverse topological sort order in temprank
        for i in 0..st.graph(gi).rank[ri].n {
            let v = if st.graph(gi).flip() {
                mcc.v_get(st, gi, r, i)
            } else {
                mcc.v_get(st, gi, r, st.graph(gi).rank[ri].n - i - 1)
            };

            let mut local_in_cnt = 0usize;
            let mut local_out_cnt = 0usize;
            // ND_flat_in/ND_flat_out walks — no mutation, snapshots safe
            for &flat_e in &st.node[v].flat_in {
                if constraining_flat_edge(g, st, gi, flat_e) {
                    local_in_cnt += 1;
                }
            }
            for &flat_e in &st.node[v].flat_out {
                if constraining_flat_edge(g, st, gi, flat_e) {
                    local_out_cnt += 1;
                }
            }
            if local_in_cnt == 0 && local_out_cnt == 0 {
                temprank.push(v);
            } else if st.node[v].mark == 0 && local_in_cnt == 0 {
                postorder(mcc, g, st, gi, v, &mut temprank, r);
            }
        }

        if !temprank.is_empty() {
            if !st.graph(gi).flip() {
                temprank.reverse();
            }
            let n = st.graph(gi).rank[ri].n;
            for i in 0..n {
                // C: `v = GD_rank(g)[r].v[i] = LIST_GET(&temprank, i)` —
                // LIST_GET asserts index < size (util/list.h:211) and the
                // release build reads out of bounds; flat_breakcycles has
                // made the constraining subgraph acyclic by then, so the
                // sizes match.  The port's indexing panics on violation.
                let v = temprank[i as usize];
                mcc.v_set(st, gi, r, i, v);
                st.node[v].order = i + base_order;
            }

            // nonconstraint flat edges must be made LR
            for i in 0..n {
                let v = mcc.v_get(st, gi, r, i);
                let mut j = 0usize;
                while j < st.node[v].flat_out.len() {
                    let e = st.node[v].flat_out[j];
                    let head_order = st.node[st.edge[e].head].order;
                    let tail_order = st.node[st.edge[e].tail].order;
                    let wrong = if !st.graph(gi).flip() {
                        head_order < tail_order
                    } else {
                        head_order > tail_order
                    };
                    if wrong {
                        debug_assert!(
                            !constraining_flat_edge(g, st, gi, e),
                            "mincross.c:1387 assert(!constraining_flat_edge(g, e))"
                        );
                        delete_flat_edge(st, e);
                        flat_rev(mcc, ctx, g, st, gi, e);
                        // the C `j--` after delete_flat_edge: the swapped-in
                        // edge is revisited (no index advance)
                    } else {
                        j += 1;
                    }
                }
            }
            /* postprocess to restore intended order */
        }
        /* else do no harm! */
        st.graph_mut(mcc.root).rank[ri].valid = false;
    }
}

/// `reorder` (mincross.c:1403-1452): one median-directed pass over rank `r`
/// — C's pointer walk (`lp`/`rp`/`ep` over the rank array) becomes index
/// arithmetic on the window.
fn reorder(mcc: &mut Mcc, g: &Graph, st: &mut DotState, gi: GraphIx, r: i32, reverse: bool, hasfixed: bool) {
    let mut changed = 0usize;
    let n = st.graph(gi).rank[r].n;
    let mut ep = n; // ep = vlist + GD_rank(g)[r].n

    // T9-C F6: C walks the rank array with pointers; the port works on one
    // hoisted copy of the window and mirrors each exchange into it (the
    // real array is updated by `exchange` itself, at ND_order positions
    // that are these window positions).
    let w = mcc.win(st, gi, r);
    mcc.row.clear();
    mcc.row.extend_from_slice(
        &st.graphs[w.storage].rank[r].v[w.base as usize..(w.base + n.max(0)) as usize],
    );

    let mut nelt = n - 1;
    while nelt >= 0 {
        let mut lp = 0i32;
        while lp < ep {
            // find leftmost node that can be compared
            loop {
                if lp >= ep {
                    break;
                }
                let lp_node = mcc.row[lp as usize];
                if *Mcc::mval(st, lp_node) >= 0.0 {
                    break;
                }
                lp += 1;
            }
            if lp >= ep {
                break;
            }
            // find the node that can be compared
            let mut sawclust = false;
            let mut muststay = false;
            let mut rp = lp + 1;
            while rp < ep {
                let rp_node = mcc.row[rp as usize];
                if sawclust && st.node[rp_node].clust.is_some() {
                    rp += 1;
                    continue; /* ### */
                }
                let lp_node = mcc.row[lp as usize];
                if left2right(mcc, g, st, gi, lp_node, rp_node) {
                    muststay = true;
                    break;
                }
                if *Mcc::mval(st, rp_node) >= 0.0 {
                    break;
                }
                if st.node[rp_node].clust.is_some() {
                    sawclust = true; /* ### */
                }
                rp += 1;
            }
            if rp >= ep {
                break;
            }
            if !muststay {
                let lp_node = mcc.row[lp as usize];
                let rp_node = mcc.row[rp as usize];
                let p1 = *Mcc::mval(st, lp_node);
                let p2 = *Mcc::mval(st, rp_node);
                if p1 > p2 || (p1 >= p2 && reverse) {
                    // exchange writes the array at ND_order positions, so the
                    // port pins ND_order to the phase's own coordinates.
                    // The reorder pin, in the phase's own coordinates.  C
                    // stamps ND_order WINDOW-LOCALLY during the component
                    // phase (install_in_rank, mincross.c:1163, inside
                    // init_mccomp's advanced window, mincross.c:429) and in
                    // ROOT coordinates for the cluster windows (merge_ranks
                    // stamps at ipos, cluster.c:236-242) and after merge2
                    // (mincross.c:826-828, v = av re-stamped 0..n).  The
                    // window's storage graph separates the regimes: a
                    // window over the walked graph's own array (the
                    // component phase, storage == gi) carries slot-local
                    // orders; a window into the root's array (a cluster's,
                    // storage == dot root != gi) carries orders offset by
                    // the base.  (AD-3: the first form is what g004's
                    // second component trips — the assert used to demand
                    // base + slot in both regimes.)
                    let order_pin = if w.storage == gi {
                        lp
                    } else {
                        w.base + lp
                    };
                    debug_assert_eq!(
                        st.node[lp_node].order,
                        order_pin,
                        "ND_order == the phase's reorder pin"
                    );
                    let order_pin = if w.storage == gi {
                        rp
                    } else {
                        w.base + rp
                    };
                    debug_assert_eq!(
                        st.node[rp_node].order,
                        order_pin,
                        "ND_order == the phase's reorder pin"
                    );
                    exchange(mcc, st, lp_node, rp_node);
                    mcc.row.swap(lp as usize, rp as usize);
                    changed += 1;
                }
            }
            lp = rp;
        }
        if !hasfixed && !reverse {
            ep -= 1;
        }
        nelt -= 1;
    }

    if changed > 0 {
        st.graph_mut(mcc.root).rank[r].valid = false;
        if r > 0 {
            st.graph_mut(mcc.root).rank[r - 1].valid = false;
        }
    }
}

/// `mincross_step` (mincross.c:1454-1479).
fn mincross_step(mcc: &mut Mcc, g: &Graph, st: &mut DotState, gi: GraphIx, pass: i32) {
    let reverse = pass % 4 < 2;

    let (first, last, dir) = if pass % 2 == 0 {
        // down pass
        let mut first = st.graph(gi).minrank + 1;
        if st.graph(gi).minrank > st.graph(mcc.root).minrank {
            first -= 1;
        }
        (first, st.graph(gi).maxrank, 1)
    } else {
        // up pass
        let mut first = st.graph(gi).maxrank - 1;
        let last = st.graph(gi).minrank;
        if st.graph(gi).maxrank < st.graph(mcc.root).maxrank {
            first += 1;
        }
        (first, last, -1)
    };

    let mut r = first;
    while r != last + dir {
        let other = r - dir;
        let hasfixed = medians(mcc, st, gi, r, other);
        reorder(mcc, g, st, gi, r, reverse, hasfixed);
        r += dir;
    }
    transpose(mcc, g, st, gi, !reverse);
}

/// `local_cross` (mincross.c:1481-1503): crossings among the parallel edges
/// of one node's fan.  The order compared is the FAR endpoint's; the port
/// x is the NEAR endpoint's (ED_tail_port in the out branch, ED_head_port
/// in the in branch).
fn local_cross(st: &DotState, l: &[EdgeIx], dir: i32) -> i32 {
    let mut cross = 0;
    let is_out = dir > 0;
    for i in 0..l.len() {
        let e = l[i];
        if is_out {
            for &f in l.iter().take(l.len()).skip(i + 1) {
                // C: `(ND_order(hd f) - ND_order(hd e)) * (p.x f - p.x e)`
                // — int * double, so the product is double
                if ((st.node[st.edge[f].head].order - st.node[st.edge[e].head].order) as f64)
                    * (st.edge[f].tail_port.p.0 - st.edge[e].tail_port.p.0)
                    < 0.0
                {
                    cross += st.edge[e].xpenalty * st.edge[f].xpenalty;
                }
            }
        } else {
            for &f in l.iter().take(l.len()).skip(i + 1) {
                if ((st.node[st.edge[f].tail].order - st.node[st.edge[e].tail].order) as f64)
                    * (st.edge[f].head_port.p.0 - st.edge[e].head_port.p.0)
                    < 0.0
                {
                    cross += st.edge[e].xpenalty * st.edge[f].xpenalty;
                }
            }
        }
    }
    cross
}

/// `rcross` (mincross.c:1505-1542): crossings between rank `r` and `r + 1`.
/// Only ever called with `g == Root` (ncross, mincross.c:1553), so the
/// window degenerates to the storage array; Count is indexed by ND_order,
/// which the init_mccomp base advance keeps component-relative.
/// T9-C F6: `Count` is the shared [`Mcc::count`] scratch (C calloc/frees a
/// fresh one per call) and the rank rows are read through one hoisted
/// window slice per loop instead of a `v_get` per node.
fn rcross(mcc: &mut Mcc, st: &DotState, r: i32) -> i64 {
    let mut cross: i64 = 0;
    let mut max: i32 = 0;
    let root = mcc.root;
    let n = st.graph(root).rank[r].n;
    let m = st.graph(root).rank[r + 1].n;
    let w = mcc.win(st, root, r);
    let w1 = mcc.win(st, root, r + 1);

    let count = &mut mcc.count;
    count.clear();
    count.resize(m as usize + 1, 0);

    let row: &[VNodeId] = &st.graphs[w.storage].rank[r].v
        [w.base as usize..(w.base + n.max(0)) as usize];
    let row1: &[VNodeId] = &st.graphs[w1.storage].rank[r + 1].v
        [w1.base as usize..(w1.base + m.max(0)) as usize];

    for top in 0..n as usize {
        let v = row[top];
        if max > 0 {
            for &e in &st.node[v].out {
                let head_order = st.node[st.edge[e].head].order;
                let mut k = head_order + 1;
                while k <= max {
                    cross += (count[k as usize] * st.edge[e].xpenalty) as i64;
                    k += 1;
                }
            }
        }
        for &e in &st.node[v].out {
            let inv = st.node[st.edge[e].head].order;
            if inv > max {
                max = inv;
            }
            count[inv as usize] += st.edge[e].xpenalty;
        }
    }
    for top in 0..n as usize {
        let v = row[top];
        if st.node[v].has_port {
            cross += local_cross(st, &st.node[v].out, 1) as i64;
        }
    }
    for bot in 0..m as usize {
        let v = row1[bot];
        if st.node[v].has_port {
            cross += local_cross(st, &st.node[v].inn, -1) as i64;
        }
    }
    cross
}

/// `ncross` (mincross.c:1544-1559): total crossings, with the per-rank
/// cache (`cache_nc`/`valid` in the frozen RankInfo).
fn ncross(mcc: &mut Mcc, st: &mut DotState) -> i64 {
    let g = mcc.root;
    let mut count: i64 = 0;
    let minrank = st.graph(g).minrank;
    let maxrank = st.graph(g).maxrank;
    for r in minrank..maxrank {
        if st.graph(g).rank[r].valid {
            count += st.graph(g).rank[r].cache_nc;
        } else {
            let nc = rcross(mcc, st, r);
            st.graph_mut(g).rank[r].cache_nc = nc;
            count += nc;
            st.graph_mut(g).rank[r].valid = true;
        }
    }
    count
}

/// `ordercmpf` (mincross.c:1561-1571) — the qsort comparator of
/// `medians` (mincross.c:1645).
fn ordercmpf(i0: i32, i1: i32) -> std::cmp::Ordering {
    i0.cmp(&i1)
}

// `nodeposcmpf` (mincross.c:1671-1681, restore_best's qsort comparator on
// ND_order) has no separate port body: restore_best sorts the (order, node)
// rows by the cached order integer, which is that comparator verbatim — see
// the sort site.

/// `edgeidcmpf` (mincross.c:1683-1693) — the qsort comparator of
/// `do_ordering_node` (mincross.c:466), on AGSEQ.  Fast edges inherit the
/// original's AGSEQ (fastgr.c:143), so the port compares
/// `seq_of = to_orig.unwrap_or(e)`.
fn edgeidcmpf(st: &DotState, e0: EdgeIx, e1: EdgeIx) -> std::cmp::Ordering {
    seq_of(st, e0).cmp(&seq_of(st, e1))
}

/// `flat_mval` (mincross.c:1582-1609): calculate an mval for nodes with no
/// in or out non-flat edges.  Returns true when mval stays -1 (a fixed node
/// for sorting).  The max/min scans are strict comparisons, so the FIRST
/// extremal edge wins ties.
fn flat_mval(st: &mut DotState, n: VNodeId) -> bool {
    if !st.node[n].flat_in.is_empty() {
        let first = st.node[n].flat_in[0];
        let mut nn = st.edge[first].tail;
        for &e in st.node[n].flat_in.iter().skip(1) {
            if st.node[st.edge[e].tail].order > st.node[nn].order {
                nn = st.edge[e].tail;
            }
        }
        if *Mcc::mval(st, nn) >= 0.0 {
            let mnn = *Mcc::mval(st, nn);
            *Mcc::mval(st, n) = mnn + 1.0;
            return false;
        }
    } else if !st.node[n].flat_out.is_empty() {
        let first = st.node[n].flat_out[0];
        let mut nn = st.edge[first].head;
        for &e in st.node[n].flat_out.iter().skip(1) {
            if st.node[st.edge[e].head].order < st.node[nn].order {
                nn = st.edge[e].head;
            }
        }
        if *Mcc::mval(st, nn) > 0.0 {
            let mnn = *Mcc::mval(st, nn);
            *Mcc::mval(st, n) = mnn - 1.0;
            return false;
        }
    }
    true
}

/// `VAL(node, port)` (mincross.c:1611) — `MC_SCALE * ND_order(node) +
/// (port).order`.  `Port.order` (types.h:58) is not in the frozen schema;
/// [`port_order`] is the documented stand-in (module docs, P24 boundary
/// debt).
fn val(st: &DotState, e: EdgeIx, head: bool) -> i32 {
    let node = if head {
        st.edge[e].head
    } else {
        st.edge[e].tail
    };
    MC_SCALE * st.node[node].order + port_order(st, e, head)
}

/// `medians` (mincross.c:1613-1669): calculate an mval for each node of rank
/// `r0` from the adjacent rank `r1`; second pass runs flat_mval on
/// isolated nodes.  `list = TI_list` is the module scratch buffer
/// (mincross.c:1619) — [`Mcc::ti_list`].
fn medians(mcc: &mut Mcc, st: &mut DotState, gi: GraphIx, r0: i32, r1: i32) -> bool {
    let mut hasfixed = false;

    let n = st.graph(gi).rank[r0].n;
    // T9-C F6: one hoisted copy of the rank's window replaces a `v_get` per
    // node (the row is read-only for the rest of the call).
    let w = mcc.win(st, gi, r0);
    mcc.row.clear();
    mcc.row.extend_from_slice(
        &st.graphs[w.storage].rank[r0].v[w.base as usize..(w.base + n.max(0)) as usize],
    );
    for i in 0..n {
        let n0 = mcc.row[i as usize];
        let mut j = 0usize;
        if r1 > r0 {
            // C bounds TI_list by `agnedges(dot_root) + 1`
            // (mincross.c:1019-1022) — one node's out list cannot exceed it;
            // the port indexes the same-sized Vec.
            for &e in &st.node[n0].out {
                if st.edge[e].xpenalty > 0 {
                    let v = val(st, e, true);
                    mcc.ti_list[j] = v;
                    j += 1;
                }
            }
        } else {
            for &e in &st.node[n0].inn {
                if st.edge[e].xpenalty > 0 {
                    let v = val(st, e, false);
                    mcc.ti_list[j] = v;
                    j += 1;
                }
            }
        }
        match j {
            0 => *Mcc::mval(st, n0) = -1.0,
            1 => *Mcc::mval(st, n0) = mcc.ti_list[0] as f64,
            2 => {
                // C int division `(list[0] + list[1]) / 2` truncates toward
                // zero; the sum of two non-negative VALs cannot overflow
                *Mcc::mval(st, n0) = ((mcc.ti_list[0] + mcc.ti_list[1]) / 2) as f64
            }
            _ => {
                // qsort(list, j, sizeof(int), ordercmpf) — ordercmpf
                // (mincross.c:1561) on ints; equal keys are
                // indistinguishable, so the unstable sort is faithful
                mcc.ti_list[..j].sort_unstable_by(|&a, &b| ordercmpf(a, b));
                if j % 2 == 1 {
                    *Mcc::mval(st, n0) = mcc.ti_list[j / 2] as f64;
                } else {
                    // weighted median
                    let rm = j / 2;
                    let lm = rm - 1;
                    let rspan = mcc.ti_list[j - 1] - mcc.ti_list[rm];
                    let lspan = mcc.ti_list[lm] - mcc.ti_list[0];
                    if lspan == rspan {
                        *Mcc::mval(st, n0) = ((mcc.ti_list[lm] + mcc.ti_list[rm]) / 2) as f64;
                    } else {
                        let w = mcc.ti_list[lm] as f64 * rspan as f64
                            + mcc.ti_list[rm] as f64 * lspan as f64;
                        *Mcc::mval(st, n0) = w / (lspan + rspan) as f64;
                    }
                }
            }
        }
    }
    for i in 0..st.graph(gi).rank[r0].n {
        let n0 = mcc.row[i as usize];
        if st.node[n0].out.is_empty() && st.node[n0].inn.is_empty() {
            hasfixed |= flat_mval(st, n0);
        }
    }
    hasfixed
}

/// `mincross_options` (mincross.c:1749-1762): defaults + the `mclimit`
/// attribute (`atof(p) > 0` gates; MaxIter is the globals.h:64 process
/// global, hosted in [`Mcc`]).
fn mincross_options(mcc: &mut Mcc, g: &Graph) {
    // set default values
    mcc.min_quit = 8;
    mcc.max_iter = 24;

    // `agget(g, "mclimit")` — init_mincross is only ever called with the
    // root graph (dot_mincross, mincross.c:356), whose model path is `&[]`.
    let p = g.attr(&[], AttrCat::Graph, "mclimit");
    if let Some(p) = p {
        if let Some(f) = crate::common::shape::text::c_atof(p) {
            if f > 0.0 {
                mcc.min_quit = 1.max(scale_clamp(mcc.min_quit, f));
                mcc.max_iter = 1.max(scale_clamp(mcc.max_iter, f));
            }
        }
    }
}

/// `allocate_ranks` (mincross.c:1123-1148): allocate the rank structure,
/// determining the number of nodes per rank.  No nodes are installed yet.
/// C exports this (`void allocate_ranks`, mincross.c:1123) — cluster.rs's
/// `expand_cluster` is its second caller (the stub flip re-points there).
pub fn allocate_ranks(mcc: &mut Mcc, g: &Graph, st: &mut DotState, gi: GraphIx) {
    let maxrank = st.graph(gi).maxrank;
    // must be 0 based, not GD_minrank (mincross.c:1129)
    let mut cn = vec![0i32; (maxrank + 2).max(0) as usize];
    for n in members_of(st, g, gi) {
        // C writes cn[ND_rank(n)] unchecked (mincross.c:1131) — out of range
        // is C UB; the port indexes directly so the same input is a loud
        // index panic (DEV-009's loud translation of C UB, position.rs's
        // documented policy).
        let rank = st.node[n].rank.max(0) as usize;
        cn[rank] += 1;
        // `for (e = agfstout(g, n); …)` — the graph's member edges
        for e in graph_out_edges(st, g, gi, n) {
            let mut low = st.node[st.edge[e].tail].rank;
            let mut high = st.node[st.edge[e].head].rank;
            if low > high {
                std::mem::swap(&mut low, &mut high);
            }
            let mut r = low + 1;
            while r < high {
                // cn[r] unchecked in C (mincross.c:1139) — same policy: the
                // loud index panic stands in for C's UB.
                cn[r as usize] += 1;
                r += 1;
            }
        }
    }

    st.graph_mut(gi).rank =
        state::RankVec::from_rows(vec![state::RankInfo::default(); (maxrank + 2).max(0) as usize]);
    // the window table is sparse over the graph arena — grow to index `gi`
    if mcc.vwin.len() <= gi {
        mcc.vwin.resize(gi + 1, Vec::new());
    }
    mcc.vwin[gi] = vec![
        Win {
            storage: gi,
            base: 0,
        };
        (maxrank + 2).max(0) as usize
    ];
    for r in st.graph(gi).minrank..=st.graph(gi).maxrank {
        let ri = r;
        let an = cn[ri as usize] + 1;
        st.graph_mut(gi).rank[ri].an = an; // .an = .n = cn[r] + 1
        st.graph_mut(gi).rank[ri].n = an;
        st.graph_mut(gi).rank[ri].v = vec![NULLV; cn[ri as usize] as usize + 1];
        // av = v: one &mut borrow covers both fields, so clone_from reuses av's
        // buffer instead of dropping it on every re-rank (C: rank[ri].av = rank[ri].v).
        let row = &mut st.graph_mut(gi).rank[ri];
        row.av.clone_from(&row.v);
    }
}

/// `agnameof(g)` for the abort messages (mincross.c:1158 etc.): the model
/// subgraph's name — the same accessor [`is_a_cluster`] and
/// `super::position::contain_nodes` read.
fn agnameof_graph<'a>(g: &'a Graph, st: &DotState, gi: GraphIx) -> &'a str {
    g.subgraph(&st.graph(gi).path).name.as_str()
}

/// `agnameof(n)` for the abort messages (mincross.c:1158 etc.).  A model
/// node renders its table name — the accessor every sink record uses
/// (`do_ordering_for_nodes`'s `g.node(n).name`); a `realFillRanks` filler
/// is in the table, so it renders its synthetic `%_new_rank_<n>` spelling
/// where C renders the anonymous `%<id>` (unobservable: the filler cannot
/// reach these guards).  A fastgr virtual node is
/// raw-allocated (`virtual_node`, fastgr.c:199-213): C zero-fills the record
/// (`gv_alloc` = `gv_calloc(1, …)`, alloc.h:47) and sets only `AGTYPE`, so
/// `agnameof` (id.c:145-167) reads the never-assigned `AGID` 0 — bytes that
/// ride whichever name happens to hold internal-map id 0, an aliasing
/// accident the port does not model.  The port renders C's fallback shape
/// instead: the `LOCALNAMEPREFIX` `%<id>` render (cghdr.h:46, id.c:163) over
/// the node's arena index.
fn agnameof_node(g: &Graph, n: VNodeId) -> String {
    if n < g.n_nodes() {
        g.node(n).name.clone()
    } else {
        format!("%{n}")
    }
}

/// `install_in_rank` (mincross.c:1151-1194): install a node at the current
/// right end of its rank.  The four `agerrorf … return -1` guards
/// (mincross.c:1156-1160, :1176-1181, :1182-1186, :1187-1192) are ABORT
/// class.  C renders the format arguments at abort time — `__LINE__` is a
/// compile-time constant (1157, 1177, 1183, 1188) and the `%s`s are the
/// `agnameof` spellings — so each port site renders the same bytes into
/// `Cow::Owned` here (see the module docs).
/// C exports this (`int install_in_rank`, mincross.c:1151) — cluster.rs's
/// `install_cluster` is its second caller (its T4-integration flip passes
/// the model graph, exactly like [`build_ranks`]).
pub fn install_in_rank(
    mcc: &mut Mcc,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    n: VNodeId,
) -> Result<(), LayoutFailure> {
    let r = st.node[n].rank;
    let ri = r;
    let i = st.graph(gi).rank[ri].n;

    if st.graph(gi).rank[ri].an <= 0 {
        let gname = agnameof_graph(g, st, gi);
        let nname = agnameof_node(g, n);
        return Err(LayoutFailure::Aborted {
            message: Cow::Owned(format!(
                "install_in_rank, line 1157: {gname} {nname} rank {r} i = {i} an = 0\n"
            )),
            anchor: "mincross.c:1157",
        });
    }

    mcc.v_set(st, gi, r, i, n);
    st.node[n].order = i;
    st.graph_mut(gi).rank[ri].n += 1;
    debug_assert!(
        st.graph(gi).rank[ri].n <= st.graph(gi).rank[ri].an,
        "mincross.c:1165 assert(GD_rank(g)[r].n <= GD_rank(g)[r].an)"
    );
    // (mincross.c:1166-1175) DEBUG-only GD_nlist membership walk —
    // documented-not-ported.
    if st.node[n].order > st.graph(mcc.root).rank[ri].an {
        let nname = agnameof_node(g, n);
        let root_an = st.graph(mcc.root).rank[ri].an;
        return Err(LayoutFailure::Aborted {
            message: Cow::Owned(format!(
                "install_in_rank, line 1177: ND_order({nname}) [{}] > GD_rank(Root)[{r}].an [{root_an}]\n",
                st.node[n].order
            )),
            anchor: "mincross.c:1177",
        });
    }
    if r < st.graph(gi).minrank || r > st.graph(gi).maxrank {
        let minrank = st.graph(gi).minrank;
        let maxrank = st.graph(gi).maxrank;
        return Err(LayoutFailure::Aborted {
            message: Cow::Owned(format!(
                "install_in_rank, line 1183: rank {r} not in rank range [{minrank},{maxrank}]\n"
            )),
            anchor: "mincross.c:1183",
        });
    }
    // `GD_rank(g)[r].v + ND_order(n) > GD_rank(g)[r].av +
    // GD_rank(Root)[r].an` — pointer arithmetic: base + order > Root.an
    if mcc.win(st, gi, r).base + st.node[n].order > st.graph(mcc.root).rank[ri].an {
        let nname = agnameof_node(g, n);
        let order = st.node[n].order;
        let root_an = st.graph(mcc.root).rank[ri].an;
        return Err(LayoutFailure::Aborted {
            message: Cow::Owned(format!(
                "install_in_rank, line 1188: GD_rank(g)[{r}].v + ND_order({nname}) [{order}] > GD_rank(g)[{r}].av + GD_rank(Root)[{r}].an [{root_an}]\n"
            )),
            anchor: "mincross.c:1188",
        });
    }
    Ok(())
}

/// `build_ranks` (mincross.c:1200-1274): install nodes in ranks.  The
/// initial ordering ensures series-parallel graphs such as trees are drawn
/// with no crossings; it tries in- and out-edge searches and takes the
/// better of the two initial orderings (via `pass`).
/// C exports this (`int build_ranks`, mincross.c:1200) — cluster.rs's
/// `build_ranks` stub is the same C function for the cluster path.
pub fn build_ranks(
    mcc: &mut Mcc,
    g: &mut Graph,
    st: &mut DotState,
    gi: GraphIx,
    pass: i32,
) -> Result<(), LayoutFailure> {
    // `for (n = GD_nlist(g); n; n = ND_next(n)) MARK(n) = false;` — the
    // FAST node list (class2's virtual nodes included), not the model
    // members.
    let mut cur = st.graph(gi).nlist;
    while let Some(n) = cur {
        st.node[n].mark = 0; // MARK(n) = false
        cur = st.node[n].next;
    }
    // (mincross.c:1208-1218) DEBUG-only MARK-heads/Tails assertion walk —
    // documented-not-ported.

    for i in st.graph(gi).minrank..=st.graph(gi).maxrank {
        st.graph_mut(gi).rank[i].n = 0;
    }

    // if this is a cluster, we need to walk GD_nlist backward to preserve
    // input node order (mincross.c:1223-1225).  C walks ND_prev from the
    // chain's tail; a consistent doubly-linked chain makes that the
    // reversed ND_next order, which is what the port walks.
    let walkbackwards = !st.is_main_root(gi); // g != agroot(g)
    let mut nlist: Vec<VNodeId> = Vec::new();
    let mut cur = st.graph(gi).nlist;
    while let Some(n) = cur {
        nlist.push(n);
        cur = st.node[n].next;
    }
    // C's node_queue_t is a FIFO; the port models it as a Vec with a drain
    // cursor so the type matches cluster.rs's already-wired install_cluster
    // stub (`q: &mut Vec<VNodeId>`).
    let mut q: Vec<VNodeId> = Vec::new();
    if walkbackwards {
        for &n in nlist.iter().rev() {
            build_ranks_bfs(mcc, g, st, gi, pass, n, &mut q)?;
        }
    } else {
        for &n in nlist.iter() {
            build_ranks_bfs(mcc, g, st, gi, pass, n, &mut q)?;
        }
    }
    debug_assert!(q.is_empty(), "mincross.c:1258 assert(LIST_IS_EMPTY(&q))");
    // F-1: the rows for `gi` were just (re)filled — pin the tables'
    // enablement decision here so every transpose until the next refill
    // reads a stored `bool` (see [`Mcc::xt_gate`]'s validity note).  This
    // covers build_ranks's own trailing transpose below, the mincross_step
    // transposes of passes 0/1, and expand_cluster's cluster rows.
    mcc.xt_refresh(st, gi);
    for i in st.graph(gi).minrank..=st.graph(gi).maxrank {
        st.graph_mut(mcc.root).rank[i].valid = false;
        // GD_flip(cluster) is always false in C: dot_init_subg
        // (dotinit.c:29-46) allocates the record zero-filled and propagates
        // no flip, so the exchange arm is dead — kept for fidelity.
        if st.graph(gi).flip() && st.graph(gi).rank[i].n > 0 {
            let num_nodes_1 = st.graph(gi).rank[i].n - 1;
            let half_num_nodes_1 = num_nodes_1 / 2;
            for j in 0..=half_num_nodes_1 {
                let vj = mcc.v_get(st, gi, i, j);
                let vnum1 = mcc.v_get(st, gi, i, num_nodes_1 - j);
                exchange(mcc, st, vj, vnum1);
            }
        }
    }

    if gi == DOT_ROOT && ncross(mcc, st) > 0 {
        transpose(mcc, g, st, gi, false);
    }
    Ok(())
}

/// The per-seed BFS of `build_ranks`'s outer loop body
/// (mincross.c:1233-1257), factored out of the walk direction.  C's
/// `if (otheredges[0] != NULL) continue;` SKIPS nodes that still have an
/// unprocessed in-edge (pass 0) or out-edge (pass 1) — BFS sources are the
/// edge-less nodes.
fn build_ranks_bfs(
    mcc: &mut Mcc,
    g: &mut Graph,
    st: &mut DotState,
    gi: GraphIx,
    pass: i32,
    n: VNodeId,
    q: &mut Vec<VNodeId>,
) -> Result<(), LayoutFailure> {
    let otheredges_nonempty = if pass == 0 {
        !st.node[n].inn.is_empty()
    } else {
        !st.node[n].out.is_empty()
    };
    if otheredges_nonempty {
        return Ok(()); // continue
    }
    if st.node[n].mark == 0 {
        st.node[n].mark = 1;
        q.push(n); // LIST_PUSH_BACK
        let mut head = 0usize;
        while head < q.len() {
            let n0 = q[head]; // LIST_POP_FRONT
            head += 1;
            if st.node[n0].ranktype != CLUSTER {
                install_in_rank(mcc, g, st, gi, n0)?;
                enqueue_neighbors(st, q, n0, pass);
            } else {
                cluster::install_cluster(mcc, g, st, gi, n0, pass, q)?;
            }
        }
        q.clear(); // LIST_POP_FRONT removes; the drain leaves the queue empty
    }
    Ok(())
}

/// `enqueue_neighbors` (mincross.c:1276-1296).
/// C exports this (`void enqueue_neighbors`, mincross.c:1276).
pub fn enqueue_neighbors(st: &mut DotState, q: &mut Vec<VNodeId>, n0: VNodeId, pass: i32) {
    if pass == 0 {
        // C iterates ND_out(n0).list in place; the clone is the borrow split
        let out = st.node[n0].out.clone();
        for &e in &out {
            let head = st.edge[e].head;
            if st.node[head].mark == 0 {
                st.node[head].mark = 1;
                q.push(head); // LIST_PUSH_BACK
            }
        }
    } else {
        let inn = st.node[n0].inn.clone();
        for &e in &inn {
            let tail = st.edge[e].tail;
            if st.node[tail].mark == 0 {
                st.node[tail].mark = 1;
                q.push(tail); // LIST_PUSH_BACK
            }
        }
    }
}

#[cfg(test)]
mod gate_tests {
    use super::ordercmpf;
    use std::cmp::Ordering;

    /// `ordercmpf` (mincross.c:1561-1571) is an ascending `int` compare.
    /// The median walk sorts `TI_list` with it and then indexes from the
    /// low end, so a flipped comparator changes the weighted median of any
    /// node with four or more cross-penalty edges. No corpus graph carries
    /// that shape, hence this direct pin.
    #[test]
    fn ordercmpf_sorts_ascending() {
        assert_eq!(ordercmpf(1, 2), Ordering::Less);
        assert_eq!(ordercmpf(2, 1), Ordering::Greater);
        assert_eq!(ordercmpf(2, 2), Ordering::Equal);
    }
}
