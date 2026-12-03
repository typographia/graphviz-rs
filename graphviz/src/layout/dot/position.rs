//! `lib/dotgen/position.c` (1133 lines) — the position phase, wholly: the
//! x/y assignment over `GD_rank` (`set_ycoords`, the auxiliary constraint
//! graph, the second network-simplex run, `set_xcoords`), cluster
//! containment/separation constraints, the bounding boxes, and the
//! `ratio`/`size` rescale.
//!
//! # Wiring truth (T5 scaffold)
//!
//! UNWIRED: the entry [`dot_position`] is `dotinit.c:322`
//! (`GV_INFO("Starting phase 3 [dot_position]")`'s call), wired at T5
//! integration — serially, after T4's mincross lands `ND_order` (design §7:
//! rank_t is mutated by rank.c and mincross.c and read here, so file
//! ownership cannot fork).  This module is scaffolding against the frozen
//! [`DotState`] schema only; it reads `ND_order` and never mincross
//! internals.  Like T2's [`super::class2`], the dead-code analysis cannot
//! see the future caller, so the module opts out:
//!
//! ```ignore
//! #![allow(dead_code)]
//! ```
//!
//! # Rank-array indexing
//!
//! Every `GD_rank(g)[r]` is [`state::GraphInfo::rank`] indexed **by rank
//! value** — [`state::RankVec`] carries C's array-and-pointer shape with
//! the base explicit, so `r` ports verbatim, `−1` included after
//! `abomination` (flat.c:186) rebases the array one slot down.  C's
//! calloc'd slots beyond `rank[r].n` read NULL: where C *tests* such a slot
//! (`rank[i].v[j+1]`, `v[0] == NULL`) the port uses `.get()`/`.first()`
//! conditioned on `n`; where C dereferences one unguarded the port indexes
//! directly — a panic is the loud INVARIANT translation, never a silent
//! substitute (DEV-009).
//!
//! # What lives elsewhere (the 1:1 ledger)
//!
//! * `largeMinlen` (position.c:63-71) — landed at T2 as [`state`]'s private
//!   `large_minlen`, called from [`state::make_aux_edge`] (the
//!   CONTINUE-class clamp record; design §6.4).  No separate port here.
//! * `make_aux_edge` (position.c:183-199) and `ports_eq` (position.c:
//!   1004-1013) — hosted on [`state`] since T2 (`interclust1`,
//!   class1.c:55-61, creates auxiliary edges in the rank phase);
//!   re-exported below so the per-file mapping stays greppable.
//! * `dumpNS` (position.c:43-60) — `#if defined(DEBUG) && DEBUG > 1`; not
//!   compiled into the reference build (no `-DDEBUG`; the ns.c module-doc
//!   verification covers the same build), so it has no port.
//!
//! # P24 loud scaffold boundaries
//!
//! One position.c callee belongs to T6: `dot_concentrate` (conc.c,
//! position.c:133), a loud `unimplemented!` scaffold (the
//! [`super::cluster`] `enqueue_neighbors` precedent).  The other two T5-R3
//! scaffolds landed at the T5 integration: `flat_edges` as [`super::flat`]
//! (fully ported, abomination included — flat.rs module docs) and
//! `selfRightSpace` (splines.c:1137-1157) as [`self_right_space`], pulled
//! forward because self-loop graphs reach it live.
//!
//! RESOLVED at the T5 integration: flat.c's unconditional
//! `rec_save_vlists(g)` (flat.c:294) and the reset arm's
//! `checkLabelOrder(g); rec_reset_vlists(g)` (flat.c:331-334) run through
//! `super::mincross` behind an identity-window
//! [`Mcc`][super::mincross::Mcc] (`Mcc::with_identity_windows`), which
//! reproduces C's raw-array reads after the mincross-window thread is
//! gone.
//!
//! # Schema gaps (T5 scaffolding, controller-reported)
//!
//! * `ND_alg(u)` (types.h:484) and `ED_dist(e)` (types.h:602) — real
//!   `DotState` fields since the T5 integration (flat.rs writes them at
//!   flat.c:183/:301/:321); position.c:270/:307 read the fields directly.
//! * `GD_ln`/`GD_rn`/`GD_ht1`/`GD_ht2`/`GD_border`/`GD_bb`/`GD_label`
//!   (types.h:336/:337/:290/:291/:284/:283/:282) — the per-graph slice this
//!   phase owns but the frozen schema does not carry yet ([`state`] module
//!   docs: "GD_bb/GD_label/GD_ln/GD_rn (T5–T7)").  Held in the local
//!   [`PosTables::facts`] table, zero-initialized like C's `agbindrec`
//!   records.  `GD_label`/`GD_border`: C creates cluster labels in the
//!   RANK phase — `make_new_cluster` calls `do_graph_label(subg)`
//!   (rank.c:247), the same function that writes `GD_border`
//!   (input.c:884-892) — and the port's `super::rank::make_new_cluster` is
//!   transcribed and called during collapse but defers exactly that
//!   `do_graph_label` half (rank.rs's comment, T7a), so labels/borders are
//!   still zero here and arrive when that deferral closes.
//! * `ND_save_in`/`ND_save_out` (types.h:526-527) — position.c-only state
//!   (grep-verified), carried as [`PosTables::save_in`]/[`save_out`].
//! * `ND_mval` (types.h:508, field :466) — a real [`state::NodeInfo`] field
//!   since T5-R16: position.c:244's write ("keep it somewhere safe") is the
//!   only dotgen write outside mincross, and the post-phase readers are
//!   dotsplines' `resetRW` swap (dotsplines.c:186-192, :313-320) and its
//!   label-position read (:2190) — T6 — which is why it lives in `DotState`
//!   and not a phase-local table (this module's former `PosTables::mval`
//!   slot is gone).
//!
//! # C bug-compat and invariant notes
//!
//! * `expand_leaves` (position.c:1025) computes
//!   `ND_rank(aghead(e)) - ND_rank(aghead(e))` — both `aghead`; `d` is
//!   identically 0, so the `ports_eq`/`fast_edge` body below it is dead
//!   code in C 16.1.0.  Reproduced bug-for-bug ([`expand_leaves`],
//!   BUG(port)).
//! * The unguarded `rank[r].v[0]` reads (position.c:240, :472-473, :663,
//!   :777, :802-804, :872-873, connectGraph's :116-117) dereference C's
//!   calloc'd slots: NULL when the rank holds no node, i.e. C UB.  The
//!   port's `Vec` holds exactly the live entries, so the same read is an
//!   index panic — the loud analogue, never a silent substitute.  Where C
//!   *tests* the slot against NULL (position.c:401-403, :845-846,
//!   :1087-1092) the port uses `.first()`.
//! * C's `assert(hp)` (position.c:118) and `assert(rank_result == 0)`
//!   (position.c:145) are live in the reference build (INVARIANT-PANIC,
//!   DEV-009); translated like ns.c's asserts.
//! * `rank[i].v[j+1]`'s one-past read (position.c:262, `if (v)`) is C's
//!   calloc-NULL sentinel; the port conditions on `n` and uses `.get`
//!   (module docs, "Rank-array indexing").
//!
//! # Unported trace channel (the dotinit.rs T2-R1 ruling class)
//!
//! The `#ifdef DEBUG` bodies — `dumpNS` (above) and `set_ycoords`'s
//! "rank %d is empty" fprintf (position.c:784-788) — are not compiled into
//! the reference build.  No `GV_INFO`/`Verbose` site exists in this file.

// The phase entry is complete but UNWIRED (module docs): the dead-code
// analysis cannot see the T5-integration caller, so the module opts out.
#![allow(dead_code, reason = "module transcribed from C; unwired shapes kept for parity")]

use crate::cgraph::model::{AttrCat, Graph};
use crate::layout::dot::cluster;
use crate::layout::dot::ns;
use crate::layout::dot::rank::scale_clamp; // rank.rs:130 — needs `pub(crate)` at the gate (compile risk list)
use crate::layout::dot::state::{
    self, agnnodes, find_fast_edge, virtual_node, DotState, EdgeIx, GraphIx, Label, Pt, Ratio,
    VNodeId, DOT_ROOT, LEAFSET, NORMAL, SLACKNODE, VIRTUAL,
};
use crate::layout::{DiagLevel, LayoutCtx, LayoutFailure};

// position.c's `make_aux_edge` (:183-199) and `ports_eq` (:1004-1013) live
// on [`state`] since T2 (module docs); re-exported for the 1:1 mapping.
pub use crate::layout::dot::state::{make_aux_edge, ports_eq};

/// const.h:142 — the cluster-box margin default (`CL_OFFSET`, PS points).
/// (dotinit.rs carries a private copy for `getPack`; this phase reads the
/// `late_int(g, G_margin, CL_OFFSET, 0)` sites.)
const CL_OFFSET: i32 = 8;
/// const.h:111-114 — the `GD_border` side indices (bottom, right, top,
/// left).
const BOTTOM_IX: usize = 0;
const RIGHT_IX: usize = 1;
const TOP_IX: usize = 2;
const LEFT_IX: usize = 3;
/// compress_graph's clamp (position.c:521 `x = MIN(x, USHRT_MAX)`).
const USHRT_MAX: f64 = 65535.0;

/// C `boxf` — `GD_bb`'s type (types.h:283).
#[derive(Clone, Copy, Default)]
struct BoxF {
    ll: Pt,
    ur: Pt,
}

/// The per-graph `GD_` slice the position phase owns, on top of the frozen
/// schema (module docs, "Schema gaps"): `GD_ln`/`GD_rn` (types.h:336/:337,
/// macros :381/:398), `GD_ht1`/`GD_ht2` (types.h:290-291, macros :371-372),
/// `GD_border` (types.h:284 `pointf border[4]`, macro :359 — "sizes of
/// margins for graph labels", written by `do_graph_label` (input.c:884-892),
/// which the RANK phase calls per cluster via `make_new_cluster`
/// (rank.c:247); the port's `super::rank::make_new_cluster` defers that
/// call (T7a), so the table stays zero until then), `GD_bb` (types.h:283
/// `boxf`, macro :354) and `GD_label` (types.h:282, macro :374 — same
/// deferral: `None` until the rank phase's `do_graph_label` half lands).
/// Zero-initialized like C's `agbindrec` records.
#[derive(Clone, Default)]
struct GraphFacts {
    ln: Option<VNodeId>,
    rn: Option<VNodeId>,
    ht1: f64,
    ht2: f64,
    border: [Pt; 4],
    bb: BoxF,
    label: Option<Label>,
}

/// The position phase's working tables (design §3.1: engine-internal state
/// stays local to the phase).  Built by [`dot_position`], dropped with it.
struct PosTables {
    /// `ND_save_out`/`ND_save_in` (types.h:526-527) — the real edge lists
    /// `allocate_aux_edges` swaps out (position.c:207-215) and
    /// `remove_aux_edges` swaps back (position.c:547-548).  Indexed by node
    /// arena index; sized at entry, so slack nodes created after
    /// `allocate_aux_edges` read as C's zeroed records ([`Self::save_out_of`]).
    save_out: Vec<Vec<EdgeIx>>,
    save_in: Vec<Vec<EdgeIx>>,
    /// The [`GraphFacts`] slice, indexed by graph arena index (preorder,
    /// P16 — same order as `DotState::graphs`).
    facts: Vec<GraphFacts>,
}

impl PosTables {
    fn new(st: &DotState) -> PosTables {
        PosTables {
            save_out: vec![Vec::new(); st.node.len()],
            save_in: vec![Vec::new(); st.node.len()],
            // `GD_label`/`GD_border` are live since T7a's `do_graph_label`
            // landed in the rank phase (rank.c:246) and at graph_init
            // (input.c:711): the phase's working copy seeds from the records
            // instead of reading zeros.
            facts: (0..st.graphs.len())
                .map(|gi| GraphFacts {
                    border: st.graph(gi).border,
                    label: st.graph(gi).label.clone(),
                    ..GraphFacts::default()
                })
                .collect(),
        }
    }

    /// `ND_save_out(v).list` — out of range (a node created after
    /// `allocate_aux_edges`) reads as C's zeroed record: an empty list.
    fn save_out_of(&self, v: VNodeId) -> &[EdgeIx] {
        match self.save_out.get(v) {
            Some(l) => l.as_slice(),
            None => &[],
        }
    }

    /// `ND_save_in(v).list` — see [`Self::save_out_of`].
    fn save_in_of(&self, v: VNodeId) -> &[EdgeIx] {
        match self.save_in.get(v) {
            Some(l) => l.as_slice(),
            None => &[],
        }
    }
}

// ---------------------------------------------------------------------------
// the file's own primitives (hosted or local)
// ---------------------------------------------------------------------------

/// `largeMinlen` (position.c:63-71) — hosted on [`state`] as
/// `large_minlen`, called from [`state::make_aux_edge`]: the CONTINUE-class
/// `Edge length %f larger than maximum %d allowed.\nCheck for overwide
/// node(s).\n` record, then the INT_MAX clamp, layout continuing (design
/// §6.4).  `make_aux_edge` applies it before `ED_minlen = ROUND(len)`.
///
/// `ND_alg` (types.h:484) at position.c:270 — the real
/// [`state::NodeInfo::alg`] field since the T5 integration (flat.rs writes
/// it).
///
/// `ND_mval` (types.h:508, field :466) at position.c:244 — the real
/// [`state::NodeInfo::mval`] field since T5-R16 (module docs); this phase
/// only writes it.
//
// (floating field notes — C anchor record, not an item doc)
//
/// `selfRightSpace` (common/splines.c:1137-1157) — the right-side space one
/// self-edge reserves: `SELF_EDGE_SIZE` (const.h:98) plus the label width,
/// unless the ports put the edge on the left or pin both ends to the same
/// top/bottom side.  Pulled forward from T6 at the T5 integration:
/// position.c:257 needs it live for any graph holding a self-loop (the
/// RULEBOOK §2 router family it belongs to — makeSelfEdge — stays T6).
fn self_right_space(st: &DotState, e: EdgeIx) -> f64 {
    const SELF_EDGE_SIZE: f64 = 18.0; // const.h:98
    const SIDE_BOTTOM: u8 = 1 << 0; // const.h:117
    const SIDE_TOP: u8 = 1 << 2; // const.h:119
    const SIDE_LEFT: u8 = 1 << 3; // const.h:120
    let tp = &st.edge[e].tail_port;
    let hp = &st.edge[e].head_port;
    if (!tp.defined && !hp.defined)
        || ((tp.side & SIDE_LEFT) == 0
            && (hp.side & SIDE_LEFT) == 0
            && (tp.side != hp.side || (tp.side & (SIDE_TOP | SIDE_BOTTOM)) == 0))
    {
        let mut sw = SELF_EDGE_SIZE;
        if let Some(l) = &st.edge[e].label {
            // GD_flip(agraphof(aghead(e))) — the head lives on the root
            // graph at position time.
            let label_width = if st.graph(DOT_ROOT).flip() {
                l.dimen.1
            } else {
                l.dimen.0
            };
            sw += label_width;
        }
        sw
    } else {
        0.0
    }
}

/// C `ROUND(f)` (arith.h:48).  [`state`] carries a private instance (used
/// by `make_aux_edge`/`graph_init`); this is the position-phase copy until
/// the schema re-homes.
fn c_round(f: f64) -> i32 {
    if f >= 0.0 {
        (f + 0.5) as i32
    } else {
        (f - 0.5) as i32
    }
}

/// `zapinlist` (fastgr.c:103-114) — [`state`] carries the private instance
/// behind `delete_fast_edge`; this is the `ND_other` caller's copy.
fn zapinlist(list: &mut Vec<EdgeIx>, e: EdgeIx) {
    if let Some(i) = list.iter().position(|&x| x == e) {
        let last = list.len() - 1;
        list[i] = list[last];
        list.pop();
    }
}

/// `fast_edge` (fastgr.c:79-99) — [`state`] carries the private instance;
/// this is `expand_leaves`'s (dead-branch) copy.
fn fast_edge(st: &mut DotState, e: EdgeIx) {
    let (tail, head) = (st.edge[e].tail, st.edge[e].head);
    st.node[tail].out.push(e);
    st.node[head].inn.push(e);
}

/// The `GD_nlist(g)` walk order (`for (n = GD_nlist(g); n; n = ND_next(n))`)
/// as a snapshot.  C's walks here never observe the slack nodes prepended
/// *during* a walk (fast_node links them ahead of the cursor), so the
/// snapshot is the same visit set; `remove_aux_edges`' unlinking loop goes
/// through [`delete_fast_node`], whose prev/next surgery matches C's manual
/// `nprev` bookkeeping (position.c:551-566).
fn nlist_order(st: &DotState, gi: GraphIx) -> Vec<VNodeId> {
    let mut out = Vec::new();
    let mut cur = st.graph(gi).nlist;
    while let Some(n) = cur {
        out.push(n);
        cur = st.node[n].next;
    }
    out
}

/// `late_int(g, G_margin, CL_OFFSET, 0)` (utils.c:40-53) over the graph at
/// `gi`: undeclared → default, empty → default, `strtol` invalid/overflow
/// → default, `< min(0)` → 0.  [`state::late_int_graph`] is the root-path
/// instance; this is the per-cluster slice (the margin attribute is read
/// per cluster all over this phase).
fn late_int_margin(g: &Graph, st: &DotState, gi: GraphIx) -> i32 {
    if g.attr_def(&st.graph(gi).path, AttrCat::Graph, "margin").is_none() {
        return CL_OFFSET;
    }
    let raw = match g.attr(&st.graph(gi).path, AttrCat::Graph, "margin") {
        Some(raw) if !raw.is_empty() => raw,
        _ => return CL_OFFSET,
    };
    match crate::common::strconv::c_strtol(raw) {
        Some(v) if v <= i32::MAX as i64 => v.max(0) as i32,
        _ => CL_OFFSET,
    }
}

/// `agcontains(g, n)` for a real node `n` and the graph at `gi` — the
/// model-membership probe [`state::members_of`] uses, pointwise.
fn agcontains(g: &Graph, st: &DotState, gi: GraphIx, n: VNodeId) -> bool {
    let sub = g.subgraph(&st.graph(gi).path);
    sub.nodes.contains_key(&g.node_key(n))
}

// ---------------------------------------------------------------------------
// position.c in source order
// ---------------------------------------------------------------------------

/// `connectGraph` (position.c:78-125): when the aux graph still has 2-3
/// components after ranking, chain the first node of each rank with trivial
/// SLACKNODE constraints and re-rank (the caller, [`dot_position`]).
fn connect_graph(ctx: &mut LayoutCtx, st: &mut DotState, t: &mut PosTables, gi: GraphIx) {
    let minrank = st.graph(gi).minrank;
    let maxrank = st.graph(gi).maxrank;
    for r in minrank..=maxrank {
        let ru = r;
        let rp = st.graph(gi).rank[ru].clone();
        let mut found = false;
        let mut tp: Option<VNodeId> = None;
        // C: `for (i = 0; i < rp->n; i++) { tp = rp->v[i]; ... }` — tp ends
        // as the last node examined, NULL when the rank is empty.
        for &v in rp.v.iter().take(rp.n.max(0) as usize) {
            tp = Some(v);
            if !t.save_out_of(v).is_empty() {
                for &e in t.save_out_of(v) {
                    if st.node[st.edge[e].head].rank > r || st.node[st.edge[e].tail].rank > r {
                        found = true;
                        break;
                    }
                }
                if found {
                    break;
                }
            }
            if !t.save_in_of(v).is_empty() {
                for &e in t.save_in_of(v) {
                    if st.node[st.edge[e].tail].rank > r || st.node[st.edge[e].head].rank > r {
                        found = true;
                        break;
                    }
                }
                if found {
                    break;
                }
            }
        }
        if found || tp.is_none() {
            continue;
        }
        let tp = st.graph(gi).rank[ru].v[0]; // C resets `tp = rp->v[0]`
        // `hp = (rp+1)->v[0]` below maxrank, `(rp-1)->v[0]` at maxrank.
        // C's allocation is base-0 (allocate_ranks, mincross.c:1141 — no
        // −1 slot exists before abomination's rebase, whose fresh row this
        // arm reads correctly once GD_minrank went to −1), so the
        // r == minrank == maxrank == 0 corner reads heap memory one slot
        // before the array and dies at the assert — C UB feeding a live
        // assert.  The port's None arm is the INVARIANT translation: the
        // assert fires instead of guessing at garbage.  The v[0] reads
        // themselves are the unguarded-slot invariant (module docs).
        let hp = if r < maxrank {
            st.graph(gi).rank[ru + 1].v.first().copied()
        } else if r > 0 {
            st.graph(gi).rank[ru - 1].v.first().copied()
        } else {
            None // C reads GD_rank(g)[-1] — pre-allocation UB, then assert(hp)
        };
        // position.c:118 `assert(hp)` — live in the reference build
        // (INVARIANT-PANIC, DEV-009).
        let hp = hp.expect("position.c:118 assert(hp): connectGraph rank-neighbor node missing");
        let sn = virtual_node(st, gi);
        st.node[sn].node_type = SLACKNODE;
        make_aux_edge(ctx, st, sn, tp, 0.0, 0);
        make_aux_edge(ctx, st, sn, hp, 0.0, 0);
        st.node[sn].rank = st.node[tp].rank.min(st.node[hp].rank);
    }
}

/// `dot_position` (position.c:127-154) — the phase entry (`dotinit.c:322`,
/// wired at T5 integration).  Returns C's int rc (0, or `dot_concentrate`'s).
pub fn dot_position(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
) -> Result<i32, LayoutFailure> {
    let gi = DOT_ROOT;
    if st.graph(gi).nlist.is_none() {
        return Ok(0); // ignore empty graph
    }
    cluster::mark_lowclusters(g, st, gi); // "we could remove from splines.c now"
    let g = &*g;
    let mut t = PosTables::new(st);
    set_ycoords(g, st, &mut t, gi);
    if ctx.concentrate {
        // position.c:132-137 — `const int rc = dot_concentrate(g);
        // if (rc != 0) return rc;` (conc.rs, wired at the T6 integration;
        // rc != 0 never arrives — its failure paths ride the Aborted
        // channel — but the test is C's shape).
        let rc = super::conc::dot_concentrate(ctx, g, st, gi)?;
        if rc != 0 {
            return Ok(rc);
        }
    }
    expand_leaves(st, gi);
    // position.c:139-140 — `if (flat_edges(g)) set_ycoords(g);` (flat.rs,
    // wired at the T5 integration; fully ported, abomination included).
    if super::flat::flat_edges(st, g, gi)? {
        set_ycoords(g, st, &mut t, gi);
    }
    create_aux_edges(ctx, g, st, &mut t, gi);
    // position.c:142-147 — `if (rank(g, 2, nsiter2(g)))` (LR balance == 2),
    // then connectGraph and a re-rank whose success C asserts.  nsiter2 is
    // pure over `nslimit` and agnnodes (the aux nodes the engine adds are
    // arena-only, not model nodes), so the hoisted maxiter is C's second
    // recomputation, byte for byte.
    let maxiter = nsiter2(g, st, gi);
    if ns::rank(ctx, g, st, gi, 2, maxiter)? != 0 {
        connect_graph(ctx, st, &mut t, gi);
        let rank_result = ns::rank(ctx, g, st, gi, 2, maxiter)?;
        // position.c:145 `assert(rank_result == 0)` — live in the reference
        // build (INVARIANT-PANIC, DEV-009).
        debug_assert_eq!(rank_result, 0, "position.c:145 assert(rank_result == 0)");
    }
    set_xcoords(st, gi);
    set_aspect(st, &mut t, gi);
    // must come after set_aspect — GD_ln/GD_rn feed dot_compute_bb's bbox
    // width until here (position.c:150-152).
    remove_aux_edges(st, &mut t, gi);
    // C's GD_bb lives on the graph record and outlives the phase: set_aspect
    // opens with rec_bb(g, g) (position.c:909), filling root + clusters
    // (position.c:878-884) — and `ratio`'s scale_bb may rescale those boxes
    // in place.  Persist the phase-local twin ([`PosTables::facts`]) into
    // the schema field ([`state::GraphInfo::bb`]); subgraphs C never visits
    // keep the zero box on both sides.  The spline phase's updateBB and the
    // emit surface read it from here.
    for gi in 0..st.graphs.len() {
        st.graph_mut(gi).bb = (t.facts[gi].bb.ll, t.facts[gi].bb.ur);
    }
    Ok(0)
}

/// `nsiter2` (position.c:156-164): the aux-graph iteration cap — INT_MAX,
/// or `scale_clamp(agnnodes(g), atof(s))` for a declared `nslimit`
/// (`atof("") == 0.0`, so a declared-empty value pins maxiter at 0).
fn nsiter2(g: &Graph, st: &DotState, gi: GraphIx) -> i32 {
    let mut maxiter = i32::MAX;
    if let Some(s) = g.attr(&st.graph(gi).path, AttrCat::Graph, "nslimit") {
        let v = crate::common::strconv::c_strtod(s).map_or(0.0, |(v, _)| v);
        maxiter = scale_clamp(agnnodes(g) as i32, v);
    }
    maxiter
}

/// `go` (position.c:166-177): plain recursive DFS over the *auxiliary*
/// out-edges (C keeps no visited marks either) — at every caller the lists
/// hold only aux edges (`allocate_aux_edges` emptied them), and no aux edge
/// is appended while the walk runs, so the cloned list is the walked state.
fn go(st: &DotState, u: VNodeId, v: VNodeId) -> bool {
    if u == v {
        return true;
    }
    let out = st.node[u].out.clone();
    for e in out {
        if go(st, st.edge[e].head, v) {
            return true;
        }
    }
    false
}

/// `canreach` (position.c:179-181).
fn canreach(st: &DotState, u: VNodeId, v: VNodeId) -> bool {
    go(st, u, v)
}

// `make_aux_edge` (position.c:183-199) — [`state::make_aux_edge`] (module
// docs): the fresh pair-edge with `ED_minlen = ROUND(len)` after the
// `largeMinlen` INT_MAX clamp, appended via `fast_edge`.

/// `allocate_aux_edges` (position.c:201-216): swap the real edge lists into
/// the save slots and re-allocate empty ones (C's `alloc_elist` capacity
/// hints are Vec no-ops).  C counts the old sizes only for those hints.
fn allocate_aux_edges(st: &mut DotState, t: &mut PosTables, gi: GraphIx) {
    // flat_edges' label vnodes (flat.c:156 — the abomination path at
    // flat.c:186 included) grew the arena after [`PosTables::new`]; C's
    // ND_save_* fields exist zeroed on every node record, so grow the
    // tables to cover them before the swap.
    if t.save_out.len() < st.node.len() {
        t.save_out.resize(st.node.len(), Vec::new());
        t.save_in.resize(st.node.len(), Vec::new());
    }
    for n in nlist_order(st, gi) {
        t.save_out[n] = std::mem::take(&mut st.node[n].out);
        t.save_in[n] = std::mem::take(&mut st.node[n].inn);
        st.node[n].out = Vec::new(); // alloc_elist(3, ND_out(n))
        st.node[n].inn = Vec::new(); // alloc_elist(n_in + 3, ND_in(n))
    }
}

/// `make_LR_constraints` (position.c:218-324): the left-to-right ordering
/// constraints, rank by rank, left to right — node separation, flat-edge
/// label constraints, and flat-edge endpoint positioning.
fn make_lr_constraints(
    ctx: &mut LayoutCtx,
    _g: &Graph,
    st: &mut DotState,
    t: &mut PosTables,
    gi: GraphIx,
) {
    let nodesep_g = st.graph(gi).nodesep;
    // Use smaller separation on odd ranks if g has edge labels (position.c:
    // 231-237): `GD_has_labels(g->root) & EDGE_LABEL` — the ROOT's bitmask;
    // `sep[0] = GD_nodesep(g); sep[1] = 5;` vs both nodesep.
    let sep: [i32; 2] =
        if (st.root_has_labels & crate::cgraph::model::has_labels::EDGE_LABEL) != 0 {
            [nodesep_g, 5]
        } else {
            [nodesep_g, nodesep_g]
        };
    let minrank = st.graph(gi).minrank;
    let maxrank = st.graph(gi).maxrank;
    for i in minrank..=maxrank {
        let rank_i = st.graph(gi).rank[i].clone();
        // `double last = ND_rank(rank[i].v[0]) = 0;` — the unguarded v[0]
        // write is the empty-rank invariant (module docs).
        st.node[rank_i.v[0]].rank = 0;
        let mut last = 0.0f64;
        let nodesep = sep[(i & 1) as usize];
        for j in 0..rank_i.n.max(0) as usize {
            let u = rank_i.v[j];
            st.node[u].mval = st.node[u].rw; // ND_mval(u) = ND_rw(u) — "keep it somewhere safe"
            if !st.node[u].other.is_empty() {
                // compute self size (position.c:245-261) — the FIX comment
                // above it is C's own and stays unaddressed there too.
                let mut sw = 0.0f64;
                for &e in &st.node[u].other {
                    if st.edge[e].tail == st.edge[e].head {
                        sw += self_right_space(st, e);
                    }
                }
                st.node[u].rw += sw;
            }
            // `v = rank[i].v[j + 1]; if (v)` — C's calloc'd slot beyond n
            // is NULL, so the test is exactly `j + 1 < rank[i].n` (module
            // docs, "Rank-array indexing").
            let v_next = if j + 1 < rank_i.n.max(0) as usize {
                rank_i.v.get(j + 1).copied()
            } else {
                None
            };
            if let Some(v) = v_next {
                let width = st.node[u].rw + st.node[v].lw + nodesep as f64;
                make_aux_edge(ctx, st, u, v, width, 0);
                // `last = (ND_rank(v) = last + width);` — the double sum
                // truncates into the int ND_rank and `last` keeps the
                // truncated value.
                let nv = (last + width) as i32;
                st.node[v].rank = nv;
                last = nv as f64;
            }

            // constraints from labels of flat edges on previous rank
            // (position.c:269-287)
            if let Some(e) = st.node[u].alg {
                // `ND_save_out(u).list[0]`/`[1]` — unguarded slots; only
                // flat.c's label vnodes (two saved out-edges) reach here.
                let e0 = t.save_out_of(u)[0];
                let e1 = t.save_out_of(u)[1];
                let (e0, e1) =
                    if st.node[st.edge[e0].head].order > st.node[st.edge[e1].head].order {
                        (e1, e0)
                    } else {
                        (e0, e1)
                    };
                let m0 = st.edge[e].minlen * nodesep_g / 2; // int arithmetic
                let mut m1 =
                    m0 as f64 + st.node[st.edge[e0].head].rw + st.node[st.edge[e0].tail].lw;
                // these guards are needed because the flat edges work very
                // poorly with cluster layout (C's comment)
                if !canreach(st, st.edge[e0].tail, st.edge[e0].head) {
                    make_aux_edge(
                        ctx,
                        st,
                        st.edge[e0].head,
                        st.edge[e0].tail,
                        m1,
                        st.edge[e].weight,
                    );
                }
                m1 = m0 as f64 + st.node[st.edge[e1].tail].rw + st.node[st.edge[e1].head].lw;
                if !canreach(st, st.edge[e1].head, st.edge[e1].tail) {
                    make_aux_edge(
                        ctx,
                        st,
                        st.edge[e1].tail,
                        st.edge[e1].head,
                        m1,
                        st.edge[e].weight,
                    );
                }
            }

            // position flat edge endpoints (position.c:289-321)
            let flat_out = st.node[u].flat_out.clone();
            for e in flat_out {
                let (t0, h0) = if st.node[st.edge[e].tail].order < st.node[st.edge[e].head].order {
                    (st.edge[e].tail, st.edge[e].head)
                } else {
                    (st.edge[e].head, st.edge[e].tail)
                };
                let width = st.node[t0].rw + st.node[h0].lw;
                // `int m0 = ED_minlen(e) * GD_nodesep(g) + width;` — the
                // double sum truncates into C's int m0.
                let mut m0: i32 = ((st.edge[e].minlen * nodesep_g) as f64 + width) as i32;
                if let Some(e0) = find_fast_edge(st, t0, h0) {
                    // flat edge between adjacent neighbors — ED_dist
                    // contains the largest label width.  `MAX(m0, width +
                    // GD_nodesep(g) + ROUND(ED_dist(e)))` compares in double
                    // and truncates back into the int.
                    let cand = width + nodesep_g as f64 + c_round(st.edge[e].dist) as f64;
                    m0 = if m0 as f64 > cand { m0 } else { cand as i32 };
                    st.edge[e0].minlen = st.edge[e0].minlen.max(m0);
                    st.edge[e0].weight = st.edge[e0].weight.max(st.edge[e].weight);
                } else if st.edge[e].label.is_none() {
                    // unlabeled flat edge between non-neighbors — ED_minlen
                    // is max of ED_minlen of all equivalent edges; labeled
                    // ones were constrained by the label above.
                    make_aux_edge(ctx, st, t0, h0, m0 as f64, st.edge[e].weight);
                }
                // labeled flat edges between non-neighbors have already been
                // constrained by the label above (C's trailing comment)
            }
        }
    }
}

/// `make_edge_pairs` (position.c:326-352): a SLACKNODE per input edge,
/// pulling tail and head apart by the port-x difference (an int truncation
/// of the port spread — the ports are the Center default until T6 resolves
/// them engine-side, see [`state::EdgeInfo`]).
fn make_edge_pairs(ctx: &mut LayoutCtx, st: &mut DotState, t: &PosTables, gi: GraphIx) {
    for n in nlist_order(st, gi) {
        for &e in t.save_out_of(n) {
            let sn = virtual_node(st, gi);
            st.node[sn].node_type = SLACKNODE;
            // `int m0 = (ED_head_port(e).p.x - ED_tail_port(e).p.x);`
            let mut m0 = (st.edge[e].head_port.p.0 - st.edge[e].tail_port.p.0) as i32;
            let m1 = if m0 > 0 {
                0
            } else {
                let m1 = -m0;
                m0 = 0; // C: `m1 = -m0; m0 = 0;`
                m1
            };
            make_aux_edge(ctx, st, sn, st.edge[e].tail, (m0 + 1) as f64, st.edge[e].weight);
            make_aux_edge(ctx, st, sn, st.edge[e].head, (m1 + 1) as f64, st.edge[e].weight);
            st.node[sn].rank = (st.node[st.edge[e].tail].rank - m0 - 1)
                .min(st.node[st.edge[e].head].rank - m1 - 1);
        }
    }
}

/// `contain_clustnodes` (position.c:354-368): constrain `g`'s own nodes
/// between its ln/rn box nodes, add the 128-weight compaction edge (or
/// reinforce an existing ln-rn edge), then recurse over subclusters.
fn contain_clustnodes(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    t: &mut PosTables,
    gi: GraphIx,
) {
    if gi != DOT_ROOT {
        contain_nodes(ctx, g, st, t, gi);
        let ln = t.facts[gi].ln.expect("GD_ln set by make_lrvn (position.c:1081)");
        let rn = t.facts[gi].rn.expect("GD_rn set by make_lrvn (position.c:1082)");
        if let Some(e) = find_fast_edge(st, ln, rn) {
            // maybe from lrvn()? (C's comment)
            st.edge[e].weight += 128;
        } else {
            make_aux_edge(ctx, st, ln, rn, 1.0, 128); // clust compaction edge
        }
    }
    let clusters = st.graph(gi).clusters.clone();
    for c in clusters {
        contain_clustnodes(ctx, g, st, t, c);
    }
}

/// `vnode_not_related_to` (position.c:370-381): true when `v` is a VIRTUAL
/// node whose original edge touches neither `g` nor a descendant.
fn vnode_not_related_to(g: &Graph, st: &DotState, t: &PosTables, gi: GraphIx, v: VNodeId) -> bool {
    if st.node[v].node_type != VIRTUAL {
        return false;
    }
    // `for (e = ND_save_out(v).list[0]; ED_to_orig(e); e = ED_to_orig(e));`
    // — ends at the original edge.  C reads list[0] of the *saved* list
    // unguarded; the class2 virtual nodes that reach here carry one.
    let mut e = *t
        .save_out_of(v)
        .first()
        .expect("ND_save_out(v).list[0] (position.c:375)");
    while let Some(next) = st.edge[e].to_orig {
        e = next;
    }
    if agcontains(g, st, gi, st.edge[e].tail) {
        return false;
    }
    if agcontains(g, st, gi, st.edge[e].head) {
        return false;
    }
    true
}

/// `keepout_othernodes` (position.c:392-424): nodes outside cluster `g`
/// sharing its ranks are pushed outside its ln/rn box, one node per side
/// (the `break`s), then recurse over subclusters.
fn keepout_othernodes(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    t: &mut PosTables,
    gi: GraphIx,
) {
    let margin = late_int_margin(g, st, gi);
    let root = st.dot_root();
    let minrank = st.graph(gi).minrank;
    let maxrank = st.graph(gi).maxrank;
    for r in minrank..=maxrank {
        let rg = st.graph(gi).rank[r].clone();
        if rg.n == 0 {
            continue;
        }
        // `v = GD_rank(g)[r].v[0]; if (v == NULL) continue;`
        let Some(v) = rg.v.first().copied() else {
            continue;
        };
        // GD_ln(g)/GD_rn(g) are dereferenced at C's use points, inside the
        // loop bodies (position.c:408/:416) — for g == the root both loops
        // provably never execute (ND_order(v) - 1 < 0 for the rank's
        // leftmost node; ND_order(v) + n == the root's n, so the tail range
        // is empty), so C never touches GD_ln/GD_rn(root) and the port must
        // not either: the `.expect`s live at the make_aux_edge arguments.
        // can't use "is_a_vnode_of" because elists are swapped (C's comment)
        let mut i = st.node[v].order - 1;
        while i >= 0 {
            let u = st.graph(root).rank[r].v[i as usize];
            if st.node[u].node_type == NORMAL || vnode_not_related_to(g, st, t, gi, u) {
                let ln = t.facts[gi].ln.expect("GD_ln set by make_lrvn (position.c:1081)");
                make_aux_edge(ctx, st, u, ln, margin as f64 + st.node[u].rw, 0);
                break;
            }
            i -= 1;
        }
        let mut i = st.node[v].order + rg.n;
        let root_n = st.graph(root).rank[r].n;
        while i < root_n {
            let u = st.graph(root).rank[r].v[i as usize];
            if st.node[u].node_type == NORMAL || vnode_not_related_to(g, st, t, gi, u) {
                let rn = t.facts[gi].rn.expect("GD_rn set by make_lrvn (position.c:1082)");
                make_aux_edge(ctx, st, rn, u, margin as f64 + st.node[u].lw, 0);
                break;
            }
            i += 1;
        }
    }
    let clusters = st.graph(gi).clusters.clone();
    for c in clusters {
        keepout_othernodes(ctx, g, st, t, c);
    }
}

/// `contain_subclust` (position.c:431-447): box nodes for `g` and each
/// subcluster, chained with the margin + border offsets; recurse.
fn contain_subclust(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    t: &mut PosTables,
    gi: GraphIx,
) {
    let margin = late_int_margin(g, st, gi);
    make_lrvn(ctx, st, t, gi);
    let clusters = st.graph(gi).clusters.clone();
    for c in clusters {
        make_lrvn(ctx, st, t, c);
        let ln_g = t.facts[gi].ln.expect("GD_ln set by make_lrvn (position.c:1081)");
        let rn_g = t.facts[gi].rn.expect("GD_rn set by make_lrvn (position.c:1082)");
        let ln_c = t.facts[c].ln.expect("GD_ln set by make_lrvn (position.c:1081)");
        let rn_c = t.facts[c].rn.expect("GD_rn set by make_lrvn (position.c:1082)");
        make_aux_edge(
            ctx,
            st,
            ln_g,
            ln_c,
            margin as f64 + t.facts[gi].border[LEFT_IX].0,
            0,
        );
        make_aux_edge(
            ctx,
            st,
            rn_c,
            rn_g,
            margin as f64 + t.facts[gi].border[RIGHT_IX].0,
            0,
        );
        contain_subclust(ctx, g, st, t, c);
    }
}

/// `separate_subclust` (position.c:454-484): sibling-cluster boxes offset by
/// the margin — only when the two overlap in some rank; the left/right
/// roles come from comparing the ND_order of the two clusters' first nodes
/// at the higher cluster's minrank.  The j-loop and the recursion are both
/// inside the i-loop, exactly as C nests them.
fn separate_subclust(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    t: &mut PosTables,
    gi: GraphIx,
) {
    let margin = late_int_margin(g, st, gi);
    let clusters = st.graph(gi).clusters.clone();
    for &c in &clusters {
        make_lrvn(ctx, st, t, c);
    }
    for i in 0..clusters.len() {
        for j in (i + 1)..clusters.len() {
            let mut low = clusters[i];
            let mut high = clusters[j];
            if st.graph(low).minrank > st.graph(high).minrank {
                std::mem::swap(&mut low, &mut high);
            }
            if st.graph(low).maxrank < st.graph(high).minrank {
                continue;
            }
            // ND_order(v[0]) of both clusters at GD_minrank(high) — the
            // unguarded slot read is the empty-rank invariant (module docs).
            let hr = st.graph(high).minrank;
            let lo0 = st.graph(low).rank[hr].v[0];
            let hi0 = st.graph(high).rank[hr].v[0];
            let (left, right) = if st.node[lo0].order < st.node[hi0].order {
                (low, high)
            } else {
                (high, low)
            };
            let rn_l = t.facts[left].rn.expect("GD_rn set by make_lrvn (position.c:1082)");
            let ln_r = t.facts[right].ln.expect("GD_ln set by make_lrvn (position.c:1081)");
            make_aux_edge(ctx, st, rn_l, ln_r, margin as f64, 0);
        }
        separate_subclust(ctx, g, st, t, clusters[i]);
    }
}

/// `pos_clusters` (position.c:491-499): the four cluster constraint passes.
fn pos_clusters(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    t: &mut PosTables,
    gi: GraphIx,
) {
    if st.graph(gi).n_cluster > 0 {
        contain_clustnodes(ctx, g, st, t, gi);
        keepout_othernodes(ctx, g, st, t, gi);
        contain_subclust(ctx, g, st, t, gi);
        separate_subclust(ctx, g, st, t, gi);
    }
}

/// `compress_graph` (position.c:501-523): with `ratio=compress` and a real
/// size, constrain ln-rn to the (flipped) size axis, clamped to USHRT_MAX.
fn compress_graph(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    t: &mut PosTables,
    gi: GraphIx,
) {
    if st.graph(gi).drawing.ratio_kind != Ratio::Compress {
        return;
    }
    let p = st.graph(gi).drawing.size;
    if p.0 * p.1 <= 1.0 {
        return;
    }
    contain_nodes(ctx, g, st, t, gi);
    let mut x = if !st.graph(gi).flip() { p.0 } else { p.1 };
    // Guard against huge size attribute since max. edge length is USHRT_MAX
    // (C's comment)
    x = x.min(USHRT_MAX);
    let ln = t.facts[gi].ln.expect("GD_ln set by make_lrvn (position.c:1081)");
    let rn = t.facts[gi].rn.expect("GD_rn set by make_lrvn (position.c:1082)");
    make_aux_edge(ctx, st, ln, rn, x, 1000);
}

/// `create_aux_edges` (position.c:525-532).
fn create_aux_edges(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    t: &mut PosTables,
    gi: GraphIx,
) {
    allocate_aux_edges(st, t, gi);
    make_lr_constraints(ctx, g, st, t, gi);
    make_edge_pairs(ctx, st, t, gi);
    pos_clusters(ctx, g, st, t, gi);
    compress_graph(ctx, g, st, t, gi);
}

/// `remove_aux_edges` (position.c:534-567): restore the saved edge lists
/// (C's aux-edge `free`s are the arena drop here — the entries leave every
/// list, and nothing reads them again), then unlink the SLACKNODEs from
/// `GD_nlist`.  C's manual `nprev` surgery (position.c:551-566) is
/// `delete_fast_node`'s exact body.
fn remove_aux_edges(st: &mut DotState, t: &mut PosTables, gi: GraphIx) {
    for n in nlist_order(st, gi) {
        if n < t.save_out.len() {
            st.node[n].out = std::mem::take(&mut t.save_out[n]);
            st.node[n].inn = std::mem::take(&mut t.save_in[n]);
        } else {
            // slack nodes created after allocate_aux_edges: C frees their
            // lists and restores the zeroed save records — empty lists.
            st.node[n].out.clear();
            st.node[n].inn.clear();
        }
    }
    // cannot be merged with previous loop (C's comment)
    for n in nlist_order(st, gi) {
        if st.node[n].node_type == SLACKNODE {
            state::delete_fast_node(st, gi, n);
        }
    }
}

/// `set_xcoords` (position.c:569-584): the simplex left the x solution in
/// `ND_rank`; move it into `ND_coord.x` and restore `ND_rank` to the rank
/// index.  Ranks ascending, nodes left to right — the mincross order.
fn set_xcoords(st: &mut DotState, gi: GraphIx) {
    let minrank = st.graph(gi).minrank;
    let maxrank = st.graph(gi).maxrank;
    for i in minrank..=maxrank {
        let n = st.graph(gi).rank[i].n.max(0) as usize;
        for &v in st.graph(gi).rank[i].v.clone().iter().take(n) {
            let x = st.node[v].rank;
            st.node[v].coord.0 = x as f64;
            st.node[v].rank = i;
        }
    }
}

/// `adjustSimple` (position.c:596-623): expand cluster height by `delta`,
/// half to top and half to bottom, shifting the cluster's ranks (or the
/// ranks above it) up when the expansion exceeds their `ht1`/`ht2`.
fn adjust_simple(st: &mut DotState, t: &mut PosTables, gi: GraphIx, delta: f64, margin_total: i32) {
    let root = st.dot_root();
    let maxr = st.graph(gi).maxrank;
    let minr = st.graph(gi).minrank;
    // `rank_t *rank = GD_rank(root)` — indexed by rank value (module docs).
    let bottom = (delta + 1.0) / 2.0;
    let delbottom =
        t.facts[gi].ht1 + bottom - (st.graph(root).rank[maxr].ht1 - margin_total as f64);
    let deltop;
    if delbottom > 0.0 {
        let mut r = maxr;
        while r >= minr {
            if st.graph(root).rank[r].n > 0 {
                let v0 = st.graph(root).rank[r].v[0];
                st.node[v0].coord.1 += delbottom;
            }
            r -= 1;
        }
        deltop = t.facts[gi].ht2 + (delta - bottom) + delbottom
            - (st.graph(root).rank[minr].ht2 - margin_total as f64);
    } else {
        deltop = t.facts[gi].ht2 + (delta - bottom)
            - (st.graph(root).rank[minr].ht2 - margin_total as f64);
    }
    if deltop > 0.0 {
        // `for (r = minr-1; r >= GD_minrank(root); r--)` — the root's
        // minrank is 0 in dot (ranks are global), so the loop floor is the
        // 0 rank; C's own guard keeps it inside the allocated array.
        let mut r = minr - 1;
        while r >= 0 {
            if st.graph(root).rank[r].n > 0 {
                let v0 = st.graph(root).rank[r].v[0];
                st.node[v0].coord.1 += deltop;
            }
            r -= 1;
        }
    }
    t.facts[gi].ht2 += delta - bottom;
    t.facts[gi].ht1 += bottom;
}

/// `adjustRanks` (position.c:630-675): recursively make room for wide
/// cluster labels when rankdir=LR, folding subcluster ht1/ht2 up the tree
/// and updating the global rank heights.
fn adjust_ranks(g: &Graph, st: &mut DotState, t: &mut PosTables, gi: GraphIx, margin_total: i32) {
    let root = st.dot_root();
    let margin = if gi == DOT_ROOT {
        0
    } else {
        late_int_margin(g, st, gi)
    };
    let mut ht1 = t.facts[gi].ht1;
    let mut ht2 = t.facts[gi].ht2;
    let clusters = st.graph(gi).clusters.clone();
    for subg in clusters {
        adjust_ranks(g, st, t, subg, margin + margin_total);
        if st.graph(subg).maxrank == st.graph(gi).maxrank {
            ht1 = ht1.max(t.facts[subg].ht1 + margin as f64); // fmax
        }
        if st.graph(subg).minrank == st.graph(gi).minrank {
            ht2 = ht2.max(t.facts[subg].ht2 + margin as f64);
        }
    }
    t.facts[gi].ht1 = ht1;
    t.facts[gi].ht2 = ht2;

    if gi != DOT_ROOT && t.facts[gi].label.is_some() {
        let lht = t.facts[gi].border[LEFT_IX].1.max(t.facts[gi].border[RIGHT_IX].1);
        let maxr = st.graph(gi).maxrank;
        let minr = st.graph(gi).minrank;
        // ND_coord(rank[minr].v[0]).y - ND_coord(rank[maxr].v[0]).y — the
        // unguarded slot reads are the empty-rank invariant (module docs).
        let y_min = st.node[st.graph(root).rank[minr].v[0]].coord.1;
        let y_max = st.node[st.graph(root).rank[maxr].v[0]].coord.1;
        let rht = y_min - y_max;
        let delta = lht - (rht + ht1 + ht2);
        if delta > 0.0 {
            adjust_simple(st, t, gi, delta, margin_total);
        }
    }

    // update the global ranks
    if gi != DOT_ROOT {
        let ri_min = st.graph(gi).minrank;
        let ri_max = st.graph(gi).maxrank;
        st.graph_mut(root).rank[ri_min].ht2 =
            st.graph(root).rank[ri_min].ht2.max(t.facts[gi].ht2);
        st.graph_mut(root).rank[ri_max].ht1 =
            st.graph(root).rank[ri_max].ht1.max(t.facts[gi].ht1);
    }
}

/// `clust_ht` (position.c:682-727): recursively fold subcluster heights
/// into ht1/ht2 (assumed computed from primitive nodes), account for
/// cluster labels, and maintain the global rank heights.  Returns whether
/// some cluster has a label.
fn clust_ht(g: &Graph, st: &mut DotState, t: &mut PosTables, gi: GraphIx) -> bool {
    let root = st.dot_root();
    let margin = if gi == DOT_ROOT {
        CL_OFFSET
    } else {
        late_int_margin(g, st, gi)
    };
    let mut ht1 = t.facts[gi].ht1;
    let mut ht2 = t.facts[gi].ht2;
    let mut have_clust_label = false;

    // account for sub-clusters
    let clusters = st.graph(gi).clusters.clone();
    for subg in clusters {
        have_clust_label |= clust_ht(g, st, t, subg);
        if st.graph(subg).maxrank == st.graph(gi).maxrank {
            ht1 = ht1.max(t.facts[subg].ht1 + margin as f64); // MAX
        }
        if st.graph(subg).minrank == st.graph(gi).minrank {
            ht2 = ht2.max(t.facts[subg].ht2 + margin as f64);
        }
    }

    // account for a possible cluster label in clusters — room for the root
    // graph label is handled in dotneato_postprocess (C's comment)
    if gi != DOT_ROOT && t.facts[gi].label.is_some() {
        have_clust_label = true;
        if !st.graph(root).flip() {
            // GD_flip(agroot(g)) — the root graph
            ht1 += t.facts[gi].border[BOTTOM_IX].1;
            ht2 += t.facts[gi].border[TOP_IX].1;
        }
    }
    t.facts[gi].ht1 = ht1;
    t.facts[gi].ht2 = ht2;

    // update the global ranks
    if gi != DOT_ROOT {
        let ri_min = st.graph(gi).minrank;
        let ri_max = st.graph(gi).maxrank;
        let (h2, h1) = (ht2, ht1);
        let rank = &mut st.graph_mut(root).rank;
        rank[ri_min].ht2 = rank[ri_min].ht2.max(h2);
        rank[ri_max].ht1 = rank[ri_max].ht1.max(h1);
    }

    have_clust_label
}

/// `set_ycoords` (position.c:730-822): y coordinates a rank at a time —
/// scan for the tallest nodes (self-edge labels included), fold cluster
/// heights via `clust_ht`, lay the ranks out bottom-up (or to `maxht`
/// under `ranksep=equally`), then copy the leftmost node's y across each
/// rank.
fn set_ycoords(g: &Graph, st: &mut DotState, t: &mut PosTables, gi: GraphIx) {
    let root = st.dot_root();
    let minrank = st.graph(gi).minrank;
    let maxrank = st.graph(gi).maxrank;

    // scan ranks for tallest nodes (position.c:737-769)
    for r in minrank..=maxrank {
        let n = st.graph(gi).rank[r].n.max(0) as usize;
        for &node in st
            .graph(gi)
            .rank[r]
            .v
            .clone()
            .iter()
            .take(n)
        {
            // assumes symmetry, ht1 = ht2 (C's comment)
            let mut ht2 = st.node[node].ht / 2.0;

            // have to look for high self-edge labels, too
            for &e in &st.node[node].other {
                if st.edge[e].tail == st.edge[e].head {
                    if let Some(l) = &st.edge[e].label {
                        ht2 = ht2.max(l.dimen.1 / 2.0); // fmax
                    }
                }
            }

            // update global rank ht
            {
                let rank = &mut st.graph_mut(gi).rank[r];
                // C's chained `rank[r].pht2 = rank[r].ht2 = ht2;`
                // (position.c:756/:758) assigns ht2 first, then pht2 — two
                // statements here (Rust has no chained assignment).
                if rank.pht2 < ht2 {
                    rank.ht2 = ht2;
                    rank.pht2 = ht2;
                }
                if rank.pht1 < ht2 {
                    rank.ht1 = ht2;
                    rank.pht1 = ht2;
                }
            }

            // update nearest enclosing cluster rank ht
            if let Some(clust) = st.node[node].clust {
                let yoff = if clust == gi {
                    0
                } else {
                    late_int_margin(g, st, clust)
                };
                if st.node[node].rank == st.graph(clust).minrank {
                    t.facts[clust].ht2 = t.facts[clust].ht2.max(ht2 + yoff as f64);
                }
                if st.node[node].rank == st.graph(clust).maxrank {
                    t.facts[clust].ht1 = t.facts[clust].ht1.max(ht2 + yoff as f64);
                }
            }
        }
    }

    // scan sub-clusters (position.c:772)
    let lbl = clust_ht(g, st, t, gi);

    // make the initial assignment of ycoords to leftmost nodes by ranks
    // (position.c:775-790).  The v[0] reads are the unguarded-slot
    // invariant (module docs).
    let mut maxht = 0.0f64;
    let mut r = maxrank;
    {
        let top = st.graph(gi).rank[r].clone();
        st.node[top.v[0]].coord.1 = top.ht1;
    }
    loop {
        r -= 1;
        if r < minrank {
            break;
        }
        let ri = r;
        let ranksep = st.graph(gi).ranksep as f64;
        let d0 = st.graph(gi).rank[ri + 1].pht2 + st.graph(gi).rank[ri].pht1 + ranksep; // prim node sep
        let d1 = st.graph(gi).rank[ri + 1].ht2 + st.graph(gi).rank[ri].ht1 + CL_OFFSET as f64; // cluster sep
        let delta = d0.max(d1);
        if st.graph(gi).rank[ri].n > 0 {
            // this may reflect some problem (C's comment)
            let v0 = st.graph(gi).rank[ri].v[0];
            let y1 = st.node[st.graph(gi).rank[ri + 1].v[0]].coord.1;
            st.node[v0].coord.1 = y1 + delta;
        }
        // position.c:784-788 — `#ifdef DEBUG` "rank %d is empty" fprintf,
        // not compiled into the reference build (module docs).
        maxht = maxht.max(delta);
    }

    // If there are cluster labels and the drawing is rotated, we need
    // special processing to allocate enough room (position.c:797-810)
    if lbl && st.graph(gi).flip() {
        adjust_ranks(g, st, t, gi, 0);
        if st.graph(gi).exact_ranksep {
            // recompute maxht
            maxht = 0.0;
            let mut r = maxrank;
            let mut d0 = st.node[st.graph(gi).rank[r].v[0]].coord.1;
            loop {
                r -= 1;
                if r < minrank {
                    break;
                }
                let d1 = st.node[st.graph(gi).rank[r].v[0]].coord.1;
                let delta = d1 - d0;
                maxht = maxht.max(delta);
                d0 = d1;
            }
        }
    }

    // re-assign if ranks are equally spaced (position.c:813-817)
    if st.graph(gi).exact_ranksep {
        let mut r = maxrank - 1;
        while r >= minrank {
            if st.graph(gi).rank[r].n > 0 {
                // this may reflect the same problem :-() (C's comment)
                let v0 = st.graph(gi).rank[r].v[0];
                let y1 = st.node[st.graph(gi).rank[r + 1].v[0]].coord.1;
                st.node[v0].coord.1 = y1 + maxht;
            }
            r -= 1;
        }
    }

    // copy ycoord assignment from leftmost nodes to others (position.c:820-821)
    for n in nlist_order(st, gi) {
        let y = st.node[st.graph(root).rank[st.node[n].rank].v[0]].coord.1;
        st.node[n].coord.1 = y;
    }
}

/// `dot_compute_bb` (position.c:831-876): the root's x limits come from
/// scanning each rank's NORMAL endpoints plus the subcluster boxes offset
/// by CL_OFFSET; a cluster's x limits are its ln/rn ranks.  The y limits
/// come off the root's rank array at the graph's extreme ranks.
fn dot_compute_bb(st: &mut DotState, t: &mut PosTables, gi: GraphIx, root: GraphIx) {
    let minrank = st.graph(gi).minrank;
    let maxrank = st.graph(gi).maxrank;
    let mut ll = (0.0f64, 0.0f64);
    let mut ur = (0.0f64, 0.0f64);
    if gi == DOT_ROOT {
        ll.0 = i32::MAX as f64;
        ur.0 = -(i32::MAX as f64);
        for r in minrank..=maxrank {
            let rg = st.graph(gi).rank[r].clone();
            let rnkn = rg.n;
            if rnkn == 0 {
                continue;
            }
            // `if ((v = GD_rank(g)[r].v[0]) == NULL) continue;`
            let Some(mut v) = rg.v.first().copied() else {
                continue;
            };
            let mut c: i32 = 1;
            while st.node[v].node_type != NORMAL && c < rnkn {
                v = rg.v[c as usize];
                c += 1;
            }
            if st.node[v].node_type == NORMAL {
                let x = st.node[v].coord.0 - st.node[v].lw;
                ll.0 = ll.0.min(x);
            } else {
                continue;
                // At this point, we know the rank contains a NORMAL node
                // (C's comment)
            }
            let mut v = rg.v[(rnkn - 1) as usize];
            let mut c: i32 = rnkn - 2;
            while st.node[v].node_type != NORMAL {
                v = rg.v[c as usize];
                c -= 1;
            }
            let x = st.node[v].coord.0 + st.node[v].rw;
            ur.0 = ur.0.max(x);
        }
        let offset = CL_OFFSET as f64;
        let clusters = st.graph(gi).clusters.clone();
        for c in clusters {
            ll.0 = ll.0.min(t.facts[c].bb.ll.0 - offset);
            ur.0 = ur.0.max(t.facts[c].bb.ur.0 + offset);
        }
    } else {
        let ln = t.facts[gi].ln.expect("GD_ln set by make_lrvn (position.c:1081)");
        let rn = t.facts[gi].rn.expect("GD_rn set by make_lrvn (position.c:1082)");
        ll.0 = st.node[ln].rank as f64;
        ur.0 = st.node[rn].rank as f64;
    }
    // ND_coord(rank(root)[maxrank].v[0]).y etc. — the unguarded slot reads
    // are the empty-rank invariant (module docs).
    ll.1 = st.node[st.graph(root).rank[maxrank].v[0]].coord.1 - t.facts[gi].ht1;
    ur.1 = st.node[st.graph(root).rank[minrank].v[0]].coord.1 + t.facts[gi].ht2;
    t.facts[gi].bb = BoxF { ll, ur };
}

/// `rec_bb` (position.c:878-884): children first, then `dot_compute_bb`.
fn rec_bb(st: &mut DotState, t: &mut PosTables, gi: GraphIx, root: GraphIx) {
    let clusters = st.graph(gi).clusters.clone();
    for c in clusters {
        rec_bb(st, t, c, root);
    }
    dot_compute_bb(st, t, gi, root);
}

/// `scale_bb` (position.c:889-898): recursively rescale all bounding boxes
/// by xf/yf (bboxes assumed computed).
fn scale_bb(st: &mut DotState, t: &mut PosTables, gi: GraphIx, xf: f64, yf: f64) {
    let clusters = st.graph(gi).clusters.clone();
    for c in clusters {
        scale_bb(st, t, c, xf, yf);
    }
    t.facts[gi].bb.ll.0 *= xf;
    t.facts[gi].bb.ll.1 *= yf;
    t.facts[gi].bb.ur.0 *= xf;
    t.facts[gi].bb.ur.1 *= yf;
}

/// `idealsize` (position.c:1104-1133): set `GD_drawing->size` to a
/// reasonable page-fitting default; returns whether the drawing is to be
/// scaled and filled.  `margin` is the never-written layout_t field
/// (`graph_init` leaves it zeroed — [`state::Drawing::margin`]).
fn idealsize(st: &mut DotState, t: &PosTables, gi: GraphIx, minallowed: f64) -> bool {
    // try for one page
    let relpage0 = st.graph(gi).drawing.page;
    if relpage0.0 < 0.001 || relpage0.1 < 0.001 {
        return false; // no page was specified
    }
    let margin = st.graph(gi).drawing.margin;
    // `relpage = sub_pointf(relpage, margin);` twice — once per side
    let mut relpage = (relpage0.0 - margin.0, relpage0.1 - margin.1);
    relpage = (relpage.0 - margin.0, relpage.1 - margin.1);
    let b = (t.facts[gi].bb.ur.0, t.facts[gi].bb.ur.1);
    let xf = relpage.0 / b.0;
    let yf = relpage.1 / b.1;
    if xf >= 1.0 && yf >= 1.0 {
        return false; // fits on one page
    }

    let f = xf.min(yf);
    let mut xf = f.max(minallowed);
    let mut yf = xf;

    let mut big_r = (xf * b.0 / relpage.0).ceil();
    xf = big_r * relpage.0 / b.0;
    big_r = (yf * b.1 / relpage.1).ceil();
    yf = big_r * relpage.1 / b.1;
    st.graph_mut(gi).drawing.size = (b.0 * xf, b.1 * yf);
    true
}

/// `set_aspect` (position.c:904-972): compute the bounding boxes and, if
/// `ratio` is set, rescale the graph.  C's `round()` is math.h's
/// half-away-from-zero (`f64::round`), not arith.h's ROUND.
fn set_aspect(st: &mut DotState, t: &mut PosTables, gi: GraphIx) {
    let (mut xf, mut yf) = (0.0f64, 0.0f64);

    rec_bb(st, t, gi, gi);
    if st.graph(gi).maxrank > 0 && st.graph(gi).drawing.ratio_kind != Ratio::None {
        // normalize (C's comment) — sub_pointf(UR, LL), exchanged under flip
        let mut sz = (
            t.facts[gi].bb.ur.0 - t.facts[gi].bb.ll.0,
            t.facts[gi].bb.ur.1 - t.facts[gi].bb.ll.1,
        );
        if st.graph(gi).flip() {
            sz = (sz.1, sz.0); // exch_xyf
        }
        let mut scale_it = true;
        let filled = if st.graph(gi).drawing.ratio_kind == Ratio::Auto {
            idealsize(st, t, gi, 0.5)
        } else {
            st.graph(gi).drawing.ratio_kind == Ratio::Fill
        };
        if filled {
            // fill is weird because both X and Y can stretch (C's comment)
            if st.graph(gi).drawing.size.0 <= 0.0 {
                scale_it = false;
            } else {
                xf = st.graph(gi).drawing.size.0 / sz.0;
                yf = st.graph(gi).drawing.size.1 / sz.1;
                if xf < 1.0 || yf < 1.0 {
                    if xf < yf {
                        yf /= xf;
                        xf = 1.0;
                    } else {
                        xf /= yf;
                        yf = 1.0;
                    }
                }
            }
        } else if st.graph(gi).drawing.ratio_kind == Ratio::Expand {
            if st.graph(gi).drawing.size.0 <= 0.0 {
                scale_it = false;
            } else {
                xf = st.graph(gi).drawing.size.0 / t.facts[gi].bb.ur.0;
                yf = st.graph(gi).drawing.size.1 / t.facts[gi].bb.ur.1;
                if xf > 1.0 && yf > 1.0 {
                    let scale = xf.min(yf); // fmin
                    xf = scale;
                    yf = scale;
                } else {
                    scale_it = false;
                }
            }
        } else if st.graph(gi).drawing.ratio_kind == Ratio::Value {
            let desired = st.graph(gi).drawing.ratio;
            let actual = sz.1 / sz.0;
            if actual < desired {
                yf = desired / actual;
                xf = 1.0;
            } else {
                xf = actual / desired;
                yf = 1.0;
            }
        } else {
            scale_it = false;
        }
        if scale_it {
            if st.graph(gi).flip() {
                std::mem::swap(&mut xf, &mut yf); // SWAP(&xf, &yf)
            }
            for n in nlist_order(st, gi) {
                st.node[n].coord.0 = (st.node[n].coord.0 * xf).round();
                st.node[n].coord.1 = (st.node[n].coord.1 * yf).round();
            }
            scale_bb(st, t, gi, xf, yf);
        }
    }
}

/// `make_leafslots` (position.c:975-1002): make space for the leaf nodes of
/// each rank — rewrite `ND_order` to slot indices (LEAFSET nodes span
/// `ND_UF_size` slots) and, when a rank grew, rebuild its `v` array.  This
/// is a position-owned `ND_order` mutation (mincross's order feeds it).
///
/// Aliasing note: C's rebuild REPLACES `GD_rank(g)[r].v` with a fresh array
/// — while the cluster ranks alias the root's array
/// (`GD_rank(subg)[r].v = GD_rank(root)[r].v + ipos`, cluster.c:242), so C's
/// late reads of a shifted cluster rank walk freed memory (UB).  The port
/// mutates only the root's slots ([`expand_leaves`] runs at the root); a
/// cluster's rank array here is the T3 snapshot copy (cluster.rs:351-360),
/// whose zeroed windows are the documented DEV-009 loud-translation
/// divergence, not an alias of what this rebuilt.
fn make_leafslots(st: &mut DotState, gi: GraphIx) {
    let minrank = st.graph(gi).minrank;
    let maxrank = st.graph(gi).maxrank;
    for r in minrank..=maxrank {
        let mut j: i32 = 0;
        {
            let n = st.graph(gi).rank[r].n.max(0) as usize;
            let vs = st.graph(gi).rank[r].v.clone();
            for &v in vs.iter().take(n) {
                st.node[v].order = j;
                if st.node[v].ranktype == LEAFSET {
                    j += st.node[v].uf_size;
                } else {
                    j += 1;
                }
            }
        }
        let n = st.graph(gi).rank[r].n;
        if j <= n {
            continue;
        }
        // C: `new_v = gv_calloc(j + 1, ...); new_v[j] = NULL;` — the
        // calloc'd tail slots are the NULL sentinel; the fill below writes
        // every live slot (ND_order is a bijection onto 0..j), and the
        // debug tripwire fires on a port bug where it would not.  The
        // sentinel slot itself is the port's `.get()` → None (module docs,
        // "Rank-array indexing").
        let mut new_v = vec![usize::MAX; j as usize];
        let vs = st.graph(gi).rank[r].v.clone();
        for &v in vs.iter().take(n.max(0) as usize).rev() {
            new_v[st.node[v].order as usize] = v;
        }
        debug_assert!(
            new_v.iter().all(|&x| x != usize::MAX),
            "position.c:992-996 calloc'd rank slot left unwritten"
        );
        let rank = &mut st.graph_mut(gi).rank[r];
        rank.n = j;
        rank.v.clone_from(&new_v);
        rank.av = new_v; // flat.c:25 — av and v are one buffer in C
    }
}

/// `expand_leaves` (position.c:1015-1037): after [`make_leafslots`], split
/// same-rank `ND_other` edges whose endpoints carry differing ports back
/// into the fast graph.
fn expand_leaves(st: &mut DotState, gi: GraphIx) {
    make_leafslots(st, gi);
    for n in nlist_order(st, gi) {
        let mut i = 0usize;
        while i < st.node[n].other.len() {
            let e = st.node[n].other[i];
            // BUG(port): position.c:1025 reads `ND_rank(aghead(e))` on BOTH
            // sides of the subtraction — `d` is identically 0, so the
            // ports_eq/fast_edge body below is dead code in C 16.1.0.
            // Reproduced bug-for-bug (RULEBOOK §2, deterministic).  The
            // expectation is that deliberation, not an oversight (clippy::eq_op
            // is deny-by-default; RULEBOOK §10.7's allow-with-reason class).
            #[expect(clippy::eq_op, reason = "d == d reproduces C 16.1.0's dead ports_eq body")]
            let d = st.node[st.edge[e].head].rank - st.node[st.edge[e].head].rank;
            if d == 0 {
                i += 1;
                continue;
            }
            let f = st.edge[e]
                .to_orig
                .expect("ED_to_orig(e) (position.c:1027)");
            if !ports_eq(st, e, f) {
                zapinlist(&mut st.node[n].other, e);
                if d == 1 {
                    fast_edge(st, e);
                }
                // else unitize(e); ### (C's own placeholder comment)
                // no `i` increment: C's `i--` then the for's `i++`
                // re-examines the slot
            } else {
                i += 1;
            }
        }
    }
}

/// `make_lrvn` (position.c:1052-1070): the cluster's left/right bounding-box
/// slack nodes, wide enough for a side label when rankdir is not LR.
/// Idempotent on `GD_ln`.
fn make_lrvn(ctx: &mut LayoutCtx, st: &mut DotState, t: &mut PosTables, gi: GraphIx) {
    if t.facts[gi].ln.is_some() {
        return;
    }
    let ln = virtual_node(st, DOT_ROOT);
    st.node[ln].node_type = SLACKNODE;
    let rn = virtual_node(st, DOT_ROOT);
    st.node[rn].node_type = SLACKNODE;

    if t.facts[gi].label.is_some() && gi != DOT_ROOT && !st.graph(DOT_ROOT).flip() {
        // GD_flip(agroot(g)) — the root graph's flip
        let w = t.facts[gi].border[BOTTOM_IX].0.max(t.facts[gi].border[TOP_IX].0); // fmax
        make_aux_edge(ctx, st, ln, rn, w, 0);
    }

    t.facts[gi].ln = Some(ln);
    t.facts[gi].rn = Some(rn);
}

/// `contain_nodes` (position.c:1075-1099): chain the rank-endpoint nodes of
/// `g` between its ln/rn box nodes.  The missing-node branch
/// (position.c:1088-1092) is `agerrorf(...) ; continue;` — CONTINUE class
/// (DEV-009): the record is sunk and the rank is skipped, layout proceeds.
fn contain_nodes(ctx: &mut LayoutCtx, g: &Graph, st: &mut DotState, t: &mut PosTables, gi: GraphIx) {
    let margin = late_int_margin(g, st, gi);
    make_lrvn(ctx, st, t, gi);
    let ln = t.facts[gi].ln.expect("GD_ln set by make_lrvn (position.c:1081)");
    let rn = t.facts[gi].rn.expect("GD_rn set by make_lrvn (position.c:1082)");
    let name = g.subgraph(&st.graph(gi).path).name.clone(); // agnameof(g)
    let minrank = st.graph(gi).minrank;
    let maxrank = st.graph(gi).maxrank;
    for r in minrank..=maxrank {
        let rg = st.graph(gi).rank[r].clone();
        if rg.n == 0 {
            continue;
        }
        let v0 = match rg.v.first().copied() {
            Some(v) => v,
            None => {
                // position.c:1088-1092 — agerrorf + continue
                ctx.diagnostics.record(
                    DiagLevel::Err,
                    format!("contain_nodes clust {name} rank {r} missing node\n"),
                );
                continue;
            }
        };
        make_aux_edge(
            ctx,
            st,
            ln,
            v0,
            st.node[v0].lw + margin as f64 + t.facts[gi].border[LEFT_IX].0,
            0,
        );
        let v1 = rg.v[(rg.n.max(0) - 1) as usize];
        make_aux_edge(
            ctx,
            st,
            v1,
            rn,
            st.node[v1].rw + margin as f64 + t.facts[gi].border[RIGHT_IX].0,
            0,
        );
    }
}

#[cfg(test)]
mod gate_tests {
    use super::c_round;

    /// `ROUND(f)` (arith.h:48) is half-away-from-zero, not `f + 0.4`: the
    /// exact half is the only input where the two spellings differ, and no
    /// corpus graph reaches it, so this pin is the rounding operand's gate.
    #[test]
    fn c_round_is_half_away_from_zero() {
        assert_eq!(c_round(0.5), 1);
        assert_eq!(c_round(1.5), 2);
        assert_eq!(c_round(0.4), 0);
        assert_eq!(c_round(-0.5), -1);
        assert_eq!(c_round(-1.5), -2);
        assert_eq!(c_round(-0.4), 0);
    }
}
