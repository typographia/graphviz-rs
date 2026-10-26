//! `lib/dotgen/dotsplines.c` (2316 lines) — the spline-routing phase
//! (`dot_splines`, dotinit.c:334), transcribed 1:1: the edge collection and
//! `edgecmp` equivalence sort, the four dispatch cases (straight/self/flat/
//! regular), and the flat- and regular-edge box machinery.
//!
//! # Wiring truth (T6b)
//!
//! WIRED in this branch: `dot_splines` runs at `dot_layout`'s
//! dotinit.c:334 slot (the controller re-applies the one-line wiring at
//! integration).  The module is complete against the frozen [`DotState`]
//! schema and opts out of the dead-code analysis:
//!
//! ```ignore
//! #![allow(dead_code)]
//! ```
//!
//! # The router stack (T6b) and the remaining P24 boundaries
//!
//! The lib/common router stack is landed and bridged: `routesplines`/
//! `routepolylines`/`simpleSplineRoute` live in
//! [`crate::layout::support::routespl`] over
//! [`crate::layout::support::pathplan`] (Pshortestpath/Proutespline), and
//! this module hosts splines.c's dot-relevant half — `beginpath`/`endpath`
//! (incl. the `pboxfn` dispatch: `poly_path` is the constant-0 stub and
//! `record_path` the record field scan), `clip_and_install`'s bridge (the
//! pure clip half is `common::spline::clip_and_install`, the promoted
//! rich-router implementation), `arrow_clip`'s flag resolution,
//! `conc_slope`, `makeSelfEdge` + the four self-arc routers, and
//! `updateBB`/`addLabelBB`.  The installed splines land in
//! [`crate::layout::dot::state::EdgeInfo::spl`] and the box growth in
//! [`crate::layout::dot::state::GraphInfo::bb`]; the oracle pin at the
//! bottom of this file byte-matches the routed splines against the
//! reference `dot -Tdot` edge `pos` strings.
//!
//! `splines=curved` and `splines=ortho` are both ported: the curved arm is
//! the shared `bend` + `cycle_centroid` ([`crate::layout::support::cycles`]),
//! and the ORTHO block below is live (the reference build defines `ORTHO`,
//! config.h:292) through [`crate::layout::support::ortho::ortho_routes`].
//! The corpus is byte-identical for both (`-Gsplines=curved`: 800 legs,
//! `-Gsplines=ortho`: 1 000 legs).
//!
//! Remaining loud boundary (each names its C anchor when reached):
//!
//! * `make_flat_adj_edges`'s aux-graph rerun (dotsplines.c:1175) — the
//!   recursive dot pipeline over a cloned graph (the region stays one
//!   boundary even though `dotneato_postprocess` itself landed in T7a:
//!   [`clone_graph_model`]'s fixed aux declaration set below is the
//!   recorded deviation to clear first).
//!
//! The dotsplines.c:445-465 port-label walk is the T4-R3 coherent-zero
//! stand-in (see its comment): C's `ED_head_label`/`ED_tail_label`
//! records are T7a's attach inputs, so both `if` tests are false for
//! every edge here exactly as C's would be with NULL records.
//!
//! Ported from `lib/common` into this module under the T3-R1 precedent
//! (operates purely on dotgen `node_t`/`edge_t`, nothing else will):
//! `new_spline` (splines.c:212) and `getsplinepoints` (splines.c:1361).
//! `shape_clip0`/`shape_clip`/`update_bb_bz` live in
//! `common::shape::bezier` (pure geometry, the once-rule home).
//!
//! # Pointer-lifecycle class (RULEBOOK §10 item 14)
//!
//! C's elist gates here are *pointer-allocation* tests, not emptiness
//! tests: `resetRW`'s `ND_other(n).list` (dotsplines.c:189), the collector's
//! `ND_flat_out(n).list` (:307) and `ND_other(n).list` (:312/:318).
//! `dot_init_node` eagerly `alloc_elist`s `ND_flat_out`/`ND_other` (+
//! `ND_flat_in`/`ND_in`/`ND_out`) on every REAL node (dotinit.c:50-54) and
//! `zapinlist` never frees the buffers, so the gates are TRUE for every
//! real node forever, and for a virtual node once an append allocated the
//! buffer (fastgr.c:118 `elist_append` recallocs NULL = malloc).  The port
//! models the bits as [`state::NodeInfo::flat_out_list`] (T5) and
//! [`state::NodeInfo::other_list`] (T6, set by
//! [`state::other_edge`]/[`state::safe_other_edge`]); the eager real-node
//! writes are dot_init_node lines and therefore integration-owned
//! (dotinit.rs is T6-frozen).  For a *virtual* node the `ND_other` gate's
//! body is the empty-list `setflags`/append loop — a no-op — so the bit's
//! empty-but-allocated state is unobservable there.
//!
//! # Label aliasing (the T5 flat.rs revisit)
//!
//! dotsplines.c's only label *pointer comparisons* are `ED_label(e0) !=
//! ED_label(e1)` (dotsplines.c:382) and its edgecmp twin (:626-631), both
//! reached only for FLATEDGE list entries sharing a main edge.  A flat
//! entry's main edge is itself (getmainedge walks `ED_to_virt` to a
//! FLATORDER edge whose `ED_to_orig` is the entry), so two entries with the
//! same main edge are the *same* edge — the comparison is C-equal
//! everywhere it can distinguish values, including the both-NULL case.
//! [`label_ptr_ne`]/[`label_ptr_cmp`] model the pointer identity with that
//! proof; the `Some`/`Some`-distinct-edges proxy (arena order = C's
//! fresh-`textlabel_t` allocation order) is documented there as
//! unreachable-with-distinguishable-values.
//!
//! The aliasing *writes* (`ED_label(fe)->pos = ND_coord(n)` :296/:209,
//! `place_vnlabel` :491) go through the EDGE's owned label record — C's
//! `ND_label(vn)` for a flat vnode IS that record, while the port's
//! `flat_node` clone stays stale.  No reader between here and the render
//! path reads the clone's `pos`/`set` (presence tests only:
//! `maximal_bbox` :2203, `recover_slack` :2073), so the divergence is
//! unobservable (flat.rs module docs' ledger note, closed).
//!
//! # Rank arrays, AGSEQ, and fwd edges
//!
//! Every `GD_rank(g)[r]` is [`state::RankVec`] indexed by rank value (`r:
//! i32`, −1 legal after abomination).  `AGSEQ(e)` for a fast edge is
//! [`state::agseq`] (real edges = the arena index; virtual edges = their
//! original's, per fastgr.c:171/:173's copies).  C's stack `Agedgepair_t`
//! fwd copies (dotsplines.c:48-62) become detached arena edges
//! ([`make_fwd_edge`]/[`clone_detached`]) where they are routed through
//! (make_regular_edge), and a pure view ([`edge_cmp_ports`] where only ports are
//! compared (the main loop, edgecmp — comparators must not mutate).
//!
//! # C bug-compat and invariant notes
//!
//! * The unguarded `rank[r].v[0]` reads (dotsplines.c:401/:405/:407/:408,
//!   :1439, :1556 via `prevr->v[0]`, :1636 via `straight_len`, :2019/:2021
//!   via `rank_box`) dereference C's calloc'd slots — NULL on an empty rank,
//!   i.e. C UB; the port indexes directly, so the same input is a loud index
//!   panic (DEV-009's loud translation, position.rs's documented policy).
//!   Where C *tests* the slot (`v[0]` at :281/:283, `v[k]` NULL sentinel)
//!   the port uses `.first()`/the live count.
//! * `prevr = GD_rank(g) + (r - 2)` with `r == 1` and `EDGE_LABEL`
//!   (dotsplines.c:1559-1560) indexes one slot BELOW the allocation — C UB
//!   feeding `prevr->v[0]`; the reference SEGFAULTS there (probed: rc 139,
//!   zero stdout, empty stderr — no byte oracle).  The port aborts loudly at
//!   the site with the anchor in the message (the weed-A A6 ruling: the
//!   intentional form of ledger item 26's loud translation, pinned by
//!   tests/ta_fix_c.rs `vspace_rank_underflow_is_a_loud_defined_abort`).
//! * `assert(ED_label(fe))` (:295, :416-ish via place_vnlabel's deref),
//!   `assert(boxn == 3)` (:1474, :1598), `makeregularend`'s
//!   `assert(side == BOTTOM || side == TOP)` (:1960),
//!   `straight_path`'s `assert(!LIST_IS_EMPTY(plist))` (:2054) — live in
//!   the reference build (INVARIANT-PANIC), translated as `debug_assert`/
//!   `expect` with the anchor.
//! * `adjustregularpath`'s `lb = fb + LIST_SIZE(boxes) - 3` (:1947) can
//!   underflow `size_t` in C when the path is shorter than three interrank
//!   boxes; the port uses the same `usize` arithmetic, so the wrapped
//!   `lb + 1` bound is a debug panic instead of a wild loop (C's loop then
//!   runs over the whole allocation — unreachable on real paths, where
//!   `boxes` carries ≥ 2 rank boxes).
//! * `#ifdef DEBUG showpath` (:2301-2316) is not compiled into the
//!   reference build — nothing to port.
//! * `State = GVSPLINES` (:477) rides the graph's `Layout`
//!   (`Layout::state_gvsplines` — the T8 `Layout::charset` precedent, set at
//!   this phase's tail and read by postproc's `translate_drawing`);
//!   `EdgeLabelsDone = 1` (:478) is the DotState's `edge_labels_done`.

// The phase entry is complete and wired in this branch (module docs): the
// dead-code analysis still cannot see the dotinit.c:334 caller through the
// sequencer's late binding, so the module opts out.
#![allow(dead_code)]

use std::cmp::Ordering;

use crate::cgraph::model::{AttrCat, Graph};
use crate::layout::dot::cluster::mark_lowclusters;
use crate::layout::dot::state::{
    self, graph_out_edges, members_of, BoxF, DotState, EdgeIx, GraphIx, Label, Pt, Splines,
    VNodeId, DOT_ROOT, FLATORDER, IGNORED, NORMAL, VIRTUAL, EDGETYPE_CURVED, EDGETYPE_LINE,
    EDGETYPE_NONE, EDGETYPE_ORTHO, EDGETYPE_PLINE, EDGETYPE_SPLINE,
};
use crate::layout::{DiagLevel, LayoutCtx, LayoutFailure};

// -- const.h + dotsplines.c constants ----------------------------------------

/// const.h:150.
const REGULAREDGE: i32 = 1;
/// const.h:151.
const FLATEDGE: i32 = 2;
/// const.h:152.
const SELFWPEDGE: i32 = 4;
/// const.h:153.
const SELFNPEDGE: i32 = 8;
/// const.h:155 — the OR of the four edge kinds above.
const EDGETYPEMASK: i32 = 15;
/// dotsplines.c:41.
const FWDEDGE: i32 = 16;
/// dotsplines.c:42.
const BWDEDGE: i32 = 32;
/// dotsplines.c:44.
const MAINGRAPH: i32 = 64;
/// dotsplines.c:45.
const AUXGRAPH: i32 = 128;
/// dotsplines.c:46 — the OR of MAINGRAPH and AUXGRAPH.
const GRAPHTYPEMASK: i32 = 192;
/// dotsplines.c:36 — number of subdivisions, re-aiming splines.
const NSUB: usize = 9;
/// dotsplines.c:38 — minimum width of a box in the edge path.
const MINW: f64 = 16.0;
/// dotsplines.c:39.
const HALFMINW: f64 = 8.0;
/// dotsplines.c:944 — space between labels, in points.
const LBL_SPACE: f64 = 6.0;
/// dotsplines.c:2173 — the extra space `beginpath`/`endpath` may use.
const FUDGE: f64 = 4.0;
/// const.h:117/119 (position.rs's `self_right_space` twins) — the side bits
/// `makeFlatEnd`/`makeBottomFlatEnd` put in `sidemask`.
const SIDE_BOTTOM: i32 = 1 << 0;
const SIDE_TOP: i32 = 1 << 2;
/// const.h:116/118 — the remaining two sides (beginpath/endpath's
/// LEFT/RIGHT arms and makeSelfEdge's dispatch).
const SIDE_RIGHT: i32 = 1 << 1;
const SIDE_LEFT: i32 = 1 << 3;
/// const.h:154 — C's `SELFEDGE` (the beginpath/endpath switch case, 8 =
/// SELFNPEDGE; unreachable — self edges do not call beginpath/endpath).
const SELF_EDGE_KIND: i32 = 8;
/// splines.c:372 — beginpath/endpath's OWN `FUDGE` (dotsplines.c:2173's
/// unrelated `FUDGE 4` is [`FUDGE`]); C's `(FUDGE-2)` side-arm term is 0.
const SPLINES_FUDGE: f64 = 2.0;

/// The P24 loud boundary (module docs): the run fails, exit 1, zero stdout,
/// naming the feature and its C anchor.
fn boundary(feature: &'static str, anchor: &'static str) -> LayoutFailure {
    LayoutFailure::UnimplementedFeature { feature, anchor }
}

// -- the C records -----------------------------------------------------------

/// C `spline_info_t` (dotsplines.c:64-70).
#[derive(Clone, Default)]
struct SplineInfoTbl {
    left_bound: f64,
    right_bound: f64,
    splinesep: f64,
    multisep: f64,
    /// `Rank_box` (dotsplines.c:339 `gv_calloc(i, …)` — `i` is maxrank+1
    /// after the collection loop), cached per rank by [`rank_box`].
    rank_box: Vec<BoxF>,
    /// The per-real-node `ND_shape` facts `clip_and_install`'s inside tests
    /// read (C: `ND_shape(n)` built at `common_init_node` time).  The port
    /// builds them once per `dot_splines` call here — the phase-local table
    /// keeps the clip call's borrows split (no `&mut st` under an
    /// `EndShape<'_>` borrowed from `st`).  `None` for a virtual node
    /// (C's `ND_shape(n) == NULL`), indexed by node arena index for the
    /// whole `[0..n_real_nodes)` prefix.
    nodes: Vec<NodeShape>,
}

/// One real node's shape facts ([`SplineInfoTbl::nodes`]).  The `ND_lw`/
/// `ND_rw`/`ND_ht` half is deliberately NOT here: C's `poly_inside` reads
/// them off the node record *at clip time*, which is after the collector's
/// `ND_rw`/`ND_mval` swap (dotsplines.c:313-320) — [`Self::dims_of`]
/// supplies them live.
#[derive(Clone)]
struct NodeShape {
    /// the `poly_fns` shape's resolved polygon (`poly_init`'s record).
    poly: Option<crate::common::shape::PolyInfo>,
    /// the record shape's parsed `field_t` root (the same parse
    /// `dot_init_node` stored — cloned into the table so the clip call
    /// borrows only `sp`).
    record: Option<crate::common::shape::Field>,
    /// the measurements `poly_inside` reads that the swap does not touch.
    width: f64,
    height: f64,
    outline_width: f64,
    outline_height: f64,
    penwidth: f64,
    flipped: bool,
    /// `GD_rankdir2`'s low bits — the inside tests rotate by it.
    rankdir: u8,
    /// `epsf_fns.insidefn = epsf_inside` (shapes.c:271) — the one shape
    /// whose inside test is the `ND_lw`/`ND_rw`/`ND_ht` box, not a polygon.
    epsf: bool,
}

impl NodeShape {
    /// The [`crate::common::shape::NodeDims`] at clip time: `ND_lw`/`ND_rw`/
    /// `ND_ht` live off the node record (see the struct docs).
    fn dims_of(&self, st: &DotState, v: VNodeId) -> crate::common::shape::NodeDims {
        crate::common::shape::NodeDims {
            width: self.width,
            height: self.height,
            outline_width: self.outline_width,
            outline_height: self.outline_height,
            lw: st.node[v].lw,
            rw: st.node[v].rw,
            ht: st.node[v].ht,
            penwidth: self.penwidth,
            flipped: self.flipped,
        }
    }
}

impl SplineInfoTbl {
    /// `ND_shape(n)` + `insidefn` as the clip's shape parts (the caller
    /// builds the [`crate::common::spline::EndShape`] with the live dims it
    /// owns): `None` for a virtual node or an unmeasured slot.
    fn parts(&self, v: VNodeId) -> ShapeParts<'_> {
        let Some(ns) = self.nodes.get(v) else {
            return ShapeParts::None;
        };
        if let Some(info) = &ns.poly {
            return ShapeParts::Poly(info, ns.rankdir);
        }
        if let Some(root) = &ns.record {
            return ShapeParts::Record(root, ns.penwidth, ns.rankdir);
        }
        if ns.epsf {
            return ShapeParts::Epsf(ns.rankdir);
        }
        ShapeParts::None
    }
}

/// The borrowed half of [`crate::common::spline::EndShape`] — the caller
/// supplies the live [`crate::common::shape::NodeDims`].
enum ShapeParts<'a> {
    Poly(&'a crate::common::shape::PolyInfo, u8),
    Record(&'a crate::common::shape::Field, f64, u8),
    /// epsf_inside: the dims box, no polygon
    Epsf(u8),
    None,
}

/// C `path` (types.h:81-88) — the box path the router consumes.
#[derive(Clone)]
struct Path {
    start: crate::common::shape::Port,
    end: crate::common::shape::Port,
    /// path.nbox — the Vec length is C's `nbox` (`add_box` appends).
    boxes: Vec<BoxF>,
    /// `path.data` (types.h:87 `edge_t *`) — `beginpath`'s
    /// `P->data = e` (splines.c:403), the edge `routesplines_` resolves the
    /// NORMAL original from (bridge constraint ii).  `None` is C's NULL.
    data: Option<EdgeIx>,
}

/// C `add_box` (splines.c:336-340) — append to the path only when the box
/// has positive area; zero-area or inverted boxes are silently dropped.
/// The drop matters beyond membership: `completeregularpath` computes
/// `adjustregularpath`'s `fb`/`lb` window from `P->nbox` *between* the fill
/// loops (dotsplines.c:1946-1947), so one dropped box re-indexes which
/// boxes get widened.  `beginpath`/`endpath`'s `endp->boxes[]` writes are
/// direct in C and stay direct below — the guard is `add_box`'s alone.
fn add_box(p: &mut Path, b: BoxF) {
    if b.ll.0 < b.ur.0 && b.ll.1 < b.ur.1 {
        p.boxes.push(b);
    }
}

/// C's `path P = {0}` — the zero record (ports zeroed, NOT `Port::center`'s
/// `{.theta = -1, .clip = true}` initializer).
impl Default for Path {
    fn default() -> Path {
        let zero = crate::common::shape::Port {
            p: (0.0, 0.0),
            theta: 0.0,
            bp: None,
            side: 0,
            clip: false,
            defined: false,
            dyna: false,
            constrained: false,
            order: 0,
            name: None,
        };
        Path {
            start: zero.clone(),
            end: zero,
            boxes: Vec::new(),
            data: None,
        }
    }
}

/// C `pathend_t` (types.h:73-79).
#[derive(Clone, Debug, Default)]
struct PathEnd {
    /// pathend_t.nb — the node box.
    nb: BoxF,
    /// pathend_t.np — the node port.
    np: Pt,
    /// pathend_t.sidemask.
    sidemask: i32,
    /// pathend_t.boxes[20] with `boxn` — C's fixed 20-slot array; the Vec
    /// grows like every other ported elist (the C fill never exceeds it on
    /// reachable paths).
    boxes: Vec<BoxF>,
}

// C `splineInfo` (types.h:81-86), the module-level `sinfo` of
// dotsplines.c:125-126: the two member functions are this module's own
// [`swap_ends_p`]/[`spline_merge`]; `ignoreSwap` is neato's (false on the
// dot path) and `isOrtho` is live only under the ORTHO build.

// -- small helpers (dotsplines.c:48-180) -------------------------------------

/// `getmainedge` (dotsplines.c:99-106): walk `ED_to_virt` to the end, then
/// `ED_to_orig` to the original.
fn getmainedge(st: &DotState, e: EdgeIx) -> EdgeIx {
    let mut le = e;
    while let Some(v) = st.edge[le].to_virt {
        le = v;
    }
    while let Some(o) = st.edge[le].to_orig {
        le = o;
    }
    le
}

/// `spline_merge` (dotsplines.c:108-111).
fn spline_merge(st: &DotState, n: VNodeId) -> bool {
    st.node[n].node_type == VIRTUAL && (st.node[n].inn.len() > 1 || st.node[n].out.len() > 1)
}

/// `swap_ends_p` (dotsplines.c:113-123).
fn swap_ends_p(st: &DotState, e: EdgeIx) -> bool {
    let mut e = e;
    while let Some(o) = st.edge[e].to_orig {
        e = o;
    }
    let (hr, tr) = (st.node[st.edge[e].head].rank, st.node[st.edge[e].tail].rank);
    if hr > tr {
        return false;
    }
    if hr < tr {
        return true;
    }
    let (ho, to) = (st.node[st.edge[e].head].order, st.node[st.edge[e].tail].order);
    !(ho >= to)
}

/// `portcmp` (dotsplines.c:128-142) — the shared port comparator
/// (dotprocs.h:73 declares it; conc.c's candidate tests are the other
/// consumer).
pub fn portcmp(p0: &crate::common::shape::Port, p1: &crate::common::shape::Port) -> Ordering {
    if !p1.defined {
        return if p0.defined { Ordering::Greater } else { Ordering::Equal };
    }
    if !p0.defined {
        return Ordering::Less;
    }
    if p0.p.0 < p1.p.0 {
        return Ordering::Less;
    }
    if p0.p.0 > p1.p.0 {
        return Ordering::Greater;
    }
    if p0.p.1 < p1.p.1 {
        return Ordering::Less;
    }
    if p0.p.1 > p1.p.1 {
        return Ordering::Greater;
    }
    Ordering::Equal
}

/// `swap_bezier` (dotsplines.c:144-152) — reverse the point list and swap
/// the arrow ends.
fn swap_bezier(b: &mut crate::cgraph::model::Bezier) {
    b.list.reverse(); // the size/2 SWAP loop is a full reverse
    std::mem::swap(&mut b.sflag, &mut b.eflag);
    std::mem::swap(&mut b.sp, &mut b.ep);
}

/// `swap_spline` (dotsplines.c:154-166) — reverse the Bézier list, then
/// reverse each Bézier.
fn swap_spline(s: &mut Splines) {
    s.list.reverse();
    for b in &mut s.list {
        swap_bezier(b);
    }
}

/// `edge_normalize` (dotsplines.c:173-180) — reverse splines so they always
/// go tail → head.
fn edge_normalize(ctx: &mut LayoutCtx, g: &Graph, st: &mut DotState, gi: GraphIx) {
    for n in members_of(st, g, gi) {
        for e in graph_out_edges(st, g, gi, n) {
            if swap_ends_p(st, e) && let Some(s) = st.edge[e].spl.as_mut() {
                swap_spline(s);
            }
        }
    }
    let _ = ctx; // no diagnostics on this path (C prints nothing)
}

/// `resetRW` (dotsplines.c:187-193) — restore the position phase's original
/// `ND_rw` from the `ND_mval` save slot, for every REAL node holding an
/// other-list buffer (the pointer gate, module docs).  C's `agfstnode` walk
/// visits real nodes only.
fn reset_rw(st: &mut DotState) {
    for n in 0..st.n_real_nodes {
        if st.node[n].other_list {
            let nd = &mut st.node[n];
            std::mem::swap(&mut nd.rw, &mut nd.mval);
        }
    }
}

/// `place_vnlabel` (dotsplines.c:491-502) — assign an edge label's position
/// from its virtual node (regular edges only).
fn place_vnlabel(st: &mut DotState, gi: GraphIx, n: VNodeId) {
    if st.node[n].inn.is_empty() {
        return; // skip flat edge labels here
    }
    let mut e = st.node[n].out[0];
    while st.edge[e].edge_type != NORMAL {
        e = st.edge[e].to_orig.expect("place_vnlabel: chain escapes to no NORMAL edge");
    }
    let dimen = st.edge[e]
        .label
        .as_ref()
        .expect("dotsplines.c:497 ED_label(e)->dimen on a labeled vnode's edge")
        .dimen;
    let width = if st.graph(gi).flip() { dimen.1 } else { dimen.0 };
    let coord = st.node[n].coord;
    let label = st.edge[e]
        .label
        .as_mut()
        .expect("dotsplines.c:499 ED_label(e) on a labeled vnode's edge");
    label.pos = (coord.0 + width / 2.0, coord.1);
    label.set = true;
    // C's `ND_label(vn)` IS `ED_label(e)` (one record); the port's clone on
    // the vnode follows so the caller's `updateBB(g, ND_label(n))`
    // (dotsplines.c:433) grows by the placed position.
    if let Some(vn_label) = st.node[n].label.as_mut() {
        vn_label.pos = label.pos;
        vn_label.set = true;
    }
}

/// `setflags` (dotsplines.c:504-530) — compute the `ED_tree_index` kind
/// bits.
fn setflags(st: &mut DotState, e: EdgeIx, hint1: i32, hint2: i32, f3: i32) {
    let f1;
    if hint1 != 0 {
        f1 = hint1;
    } else if st.edge[e].tail == st.edge[e].head {
        if st.edge[e].tail_port.defined || st.edge[e].head_port.defined {
            f1 = SELFWPEDGE;
        } else {
            f1 = SELFNPEDGE;
        }
    } else if st.node[st.edge[e].tail].rank == st.node[st.edge[e].head].rank {
        f1 = FLATEDGE;
    } else {
        f1 = REGULAREDGE;
    }
    let f2 = if hint2 != 0 {
        hint2
    } else if f1 == REGULAREDGE {
        if st.node[st.edge[e].tail].rank < st.node[st.edge[e].head].rank {
            FWDEDGE
        } else {
            BWDEDGE
        }
    } else if f1 == FLATEDGE {
        if st.node[st.edge[e].tail].order < st.node[st.edge[e].head].order {
            FWDEDGE
        } else {
            BWDEDGE
        }
    } else {
        // f1 == SELF*EDGE
        FWDEDGE
    };
    st.edge[e].tree_index = f1 | f2 | f3;
}

/// C's `ED_label(e0) != ED_label(e1)` (dotsplines.c:382) — the label
/// pointer comparison (module docs, "Label aliasing"): both `None` is C's
/// NULL == NULL; two entries of the same main edge are the same edge, hence
/// the same record; the `Some`/`Some` distinct-arena-index case is
/// unreachable with distinguishable values and keeps a total order via the
/// arena order (C's fresh-`textlabel_t` heap addresses rise with
/// allocation order — no frees precede this phase).
fn label_ptr_ne(st: &DotState, e0: EdgeIx, e1: EdgeIx) -> bool {
    match (&st.edge[e0].label, &st.edge[e1].label) {
        (None, None) => false,
        (Some(_), Some(_)) => e0 != e1,
        _ => true,
    }
}

/// The edgecmp twin (dotsplines.c:626-631) — the same identity under an
/// ordering, for the sort's total order (see [`label_ptr_ne`]).
fn label_ptr_cmp(st: &DotState, e0: EdgeIx, e1: EdgeIx) -> Ordering {
    match (&st.edge[e0].label, &st.edge[e1].label) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
        (Some(_), Some(_)) => e0.cmp(&e1),
    }
}

/// The port pair C compares through the possible `fwdedge` swap
/// (dotsplines.c:353-376 in the grouping loop, :599-614 in edgecmp): the
/// edge itself when it has defined ports, else its main edge; through the
/// swapped stack record ([`make_fwd_edge`]'s port half) when the chosen
/// edge carries the BWDEDGE bit.  Comparators must stay pure, so the view
/// is computed without touching the arena.
fn edge_cmp_ports(
    st: &DotState,
    e: EdgeIx,
    le: EdgeIx,
) -> (crate::common::shape::Port, crate::common::shape::Port) {
    let chosen = if st.edge[e].tail_port.defined || st.edge[e].head_port.defined {
        e
    } else {
        le
    };
    let (t, h) = (&st.edge[chosen].tail_port, &st.edge[chosen].head_port);
    if st.edge[chosen].tree_index & BWDEDGE != 0 {
        (h.clone(), t.clone())
    } else {
        (t.clone(), h.clone())
    }
}

/// `makefwdedge` (dotsplines.c:48-62) as a detached arena edge: a full copy
/// of `old`'s record (`*info = *old_info; *new = *old;` — tree_index,
/// label, spl, counts ride along) with the endpoints and ports swapped,
/// `ED_edge_type = VIRTUAL` and `ED_to_orig = old`.  C's copy lives on the
/// stack; the port's lives unlinked in the arena (no elist ever holds it),
/// which is the same lifetime for every reader here.  [`state::agseq`]
/// walks `ED_to_orig`, so the copy also inherits AGSEQ like C's `*new =
/// *old`.
fn make_fwd_edge(st: &mut DotState, old: EdgeIx) -> EdgeIx {
    let mut info = st.edge[old].clone();
    std::mem::swap(&mut info.tail, &mut info.head);
    std::mem::swap(&mut info.tail_port, &mut info.head_port);
    info.edge_type = VIRTUAL;
    info.to_orig = Some(old);
    let e = st.edge.len();
    st.edge.push(info);
    e
}

/// The plain (unswapped) stack copy — `fwdedgeb.out = *e` at
/// dotsplines.c:1739-1740.  Same detached-arena model as [`make_fwd_edge`].
fn clone_detached(st: &mut DotState, old: EdgeIx) -> EdgeIx {
    let e = st.edge.len();
    st.edge.push(st.edge[old].clone());
    e
}

// -- edgecmp (dotsplines.c:542-641) ------------------------------------------

/// `edgecmp` (dotsplines.c:542-641) — order edges by kind, |rank
/// difference|, |x difference|, main-edge AGSEQ, ports (through the fwd
/// views), graph type, flat labels, AGSEQ.  Ties are the virtual-chain
/// edges of one original, whose relative order the stable sort keeps (C's
/// qsort on the reference glibc is the reinstated mergesort — ns.rs's
/// `decreasingrankcmpf` note).
fn edgecmp(st: &DotState, e0: EdgeIx, e1: EdgeIx) -> Ordering {
    let mut et0 = st.edge[e0].tree_index & EDGETYPEMASK;
    let mut et1 = st.edge[e1].tree_index & EDGETYPEMASK;
    if et0 < et1 {
        return Ordering::Greater;
    }
    if et0 > et1 {
        return Ordering::Less;
    }

    let le0 = getmainedge(st, e0);
    let le1 = getmainedge(st, e1);

    {
        let rank_diff0 = st.node[st.edge[le0].tail].rank - st.node[st.edge[le0].head].rank;
        let rank_diff1 = st.node[st.edge[le1].tail].rank - st.node[st.edge[le1].head].rank;
        let (v0, v1) = (rank_diff0.abs(), rank_diff1.abs());
        if v0 < v1 {
            return Ordering::Less;
        }
        if v0 > v1 {
            return Ordering::Greater;
        }
    }

    {
        let t0 = st.node[st.edge[le0].tail].coord.0 - st.node[st.edge[le0].head].coord.0;
        let t1 = st.node[st.edge[le1].tail].coord.0 - st.node[st.edge[le1].head].coord.0;
        let (v0, v1) = (t0.abs(), t1.abs());
        if v0 < v1 {
            return Ordering::Less;
        }
        if v0 > v1 {
            return Ordering::Greater;
        }
    }

    // "This provides a cheap test for edges having the same set of
    // endpoints."
    match state::agseq(st, le0).cmp(&state::agseq(st, le1)) {
        Ordering::Equal => {}
        other => return other,
    }

    let (ea_tail, ea_head) = edge_cmp_ports(st, e0, le0);
    let (eb_tail, eb_head) = edge_cmp_ports(st, e1, le1);
    let rv = portcmp(&ea_tail, &eb_tail);
    if rv != Ordering::Equal {
        return rv;
    }
    let rv = portcmp(&ea_head, &eb_head);
    if rv != Ordering::Equal {
        return rv;
    }

    et0 = st.edge[e0].tree_index & GRAPHTYPEMASK;
    et1 = st.edge[e1].tree_index & GRAPHTYPEMASK;
    if et0 < et1 {
        return Ordering::Less;
    }
    if et0 > et1 {
        return Ordering::Greater;
    }

    if et0 == FLATEDGE {
        // dotsplines.c:626-631 — the label pointer comparison
        let rv = label_ptr_cmp(st, e0, e1);
        if rv != Ordering::Equal {
            return rv;
        }
    }

    state::agseq(st, e0).cmp(&state::agseq(st, e1))
}

// -- setEdgeLabelPos (dotsplines.c:199-218) ----------------------------------

/// `setEdgeLabelPos` (dotsplines.c:199-218) — the ORTHO-only caller
/// (dotsplines.c:254; the reference build does not define `ORTHO`, so this
/// is compiled-but-unreferenced in C exactly as here).
fn set_edge_label_pos(
    _ctx: &mut LayoutCtx,
    st: &mut DotState,
    gi: GraphIx,
) -> Result<(), LayoutFailure> {
    let mut n = st.graph(gi).nlist;
    while let Some(cur) = n {
        n = st.node[cur].next;
        if st.node[cur].node_type == VIRTUAL {
            let mut l: Option<Label> = None;
            if let Some(fe) = st.node[cur].alg {
                // label of non-adjacent flat edge.  C writes through
                // `ED_label(fe)`, the record the flat edge's virtual edges
                // share with the real one (flat.c:170) — the port's per-edge
                // values follow the alias chain to that owner.
                let owner = st.label_owner(fe);
                debug_assert!(
                    st.edge[owner].label.is_some(),
                    "dotsplines.c:208 assert(ED_label(fe))"
                );
                let coord = st.node[cur].coord;
                let label = st.edge[owner]
                    .label
                    .as_mut()
                    .expect("dotsplines.c:208 assert(ED_label(fe))");
                label.pos = coord;
                label.set = true;
                l = st.edge[owner].label.clone();
            } else if st.node[cur].label.is_some() {
                // label of regular edge
                place_vnlabel(st, gi, cur);
                l = st.node[cur].label.clone();
            }
            if let Some(l) = &l {
                update_bb(st, gi, l); // updateBB(g, l)
            }
        }
    }
    Ok(())
}

// -- the phase entry (dotsplines.c:228-486) ----------------------------------

/// `dot_splines` (dotsplines.c:486) — the wired entry (dotinit.c:334,
/// `normalize = 1`).
pub fn dot_splines(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    gi: GraphIx,
) -> Result<i32, LayoutFailure> {
    dot_splines_(ctx, g, st, gi, true)
}

/// `dot_splines_` (dotsplines.c:228-480) — the driver.  Returns C's int rc
/// (0 on success).
fn dot_splines_(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    gi: GraphIx,
    normalize: bool,
) -> Result<i32, LayoutFailure> {
    let et = st.graph(gi).flags & (7 << 1); // EDGE_TYPE (macros.h:25)
    if et == EDGETYPE_NONE {
        return Ok(0);
    }
    if et == EDGETYPE_CURVED {
        reset_rw(st);
        if st.root_has_labels & crate::cgraph::model::has_labels::EDGE_LABEL != 0 {
            ctx.diagnostics.record(
                DiagLevel::Warn,
                "edge labels with splines=curved not supported in dot - use xlabels\n",
            );
        }
    }
    let mut sd = SplineInfoTbl {
        ..SplineInfoTbl::default()
    };

    if et == EDGETYPE_ORTHO {
        // dotsplines.c:251-266 — the `#ifdef ORTHO` block, LIVE in the
        // reference build (config.h:292 `#define ORTHO 1`).  The router
        // attaches every edge itself, then C's `goto finish` skips the
        // virtual-node label pass and `edge_normalize` and lands on the port
        // label block.
        reset_rw(st);
        if st.root_has_labels & crate::cgraph::model::has_labels::EDGE_LABEL != 0 {
            set_edge_label_pos(ctx, st, DOT_ROOT)?;
            // orthoEdges(g, true) then warns and drops to useLbls = false
            // (ortho.c:1198-1201)
            ctx.diagnostics.record(
                DiagLevel::Warn,
                "Orthogonal edges do not currently handle edge labels. Try using xlabels.\n",
            );
        }
        let mut sd = SplineInfoTbl::default();
        sd.nodes = build_node_shapes(g, st);
        ortho_edges(ctx, g, st, &sd, DOT_ROOT)?;
        place_port_labels(ctx, g, st, DOT_ROOT)?;
        g.layout.state_gvsplines = true;
        st.edge_labels_done = true;
        return Ok(0);
    }

    mark_lowclusters(g, st, gi);
    // routesplinesinit (routespl.c:218) — the router's process setup; C
    // calls it before any collection effect (dotsplines.c:272-273).
    routesplinesinit(st);
    // The per-node shape facts the clip's inside tests read (the
    // `ND_shape(n)` records `common_init_node` built; see
    // [`SplineInfoTbl::nodes`]).
    sd.nodes = build_node_shapes(g, st);
    {
        // C's initializer `sd = {.Splinesep = GD_nodesep(g) / 4, …}`
        // (dotsplines.c:274-275) divides INTEGERS — `GD_nodesep` is `int`
        // (types.h:334) and `4` is `int` — so 18pt nodesep gives Splinesep
        // 4.0, not 4.5.  The double field hides it; every path box built
        // from the separator shifted by the fraction.
        sd.splinesep = (st.graph(gi).nodesep / 4) as f64;
        sd.multisep = st.graph(gi).nodesep as f64;

        // compute boundaries and list of splines (dotsplines.c:277-327)
        let mut n_nodes: i32 = 0;
        let mut edges: Vec<EdgeIx> = Vec::new();
        for i in st.graph(gi).minrank..=st.graph(gi).maxrank {
            n_nodes += st.graph(gi).rank[i].n;
            // C tests the calloc'd v[0]/v[n-1] slots against NULL
            // (dotsplines.c:281/:283).
            if let Some(&n0) = st.graph(gi).rank[i].v.first()
                && n0 != usize::MAX
            {
                sd.left_bound = sd.left_bound.min(st.node[n0].coord.0 - st.node[n0].lw);
            }
            if st.graph(gi).rank[i].n > 0
                && let Some(&nl) = st.graph(gi).rank[i]
                    .v
                    .get(st.graph(gi).rank[i].n as usize - 1)
                && nl != usize::MAX
            {
                sd.right_bound = sd.right_bound.max(st.node[nl].coord.0 + st.node[nl].rw);
            }
            sd.left_bound -= MINW;
            sd.right_bound += MINW;

            for j in 0..st.graph(gi).rank[i].n.max(0) as usize {
                let n = st.graph(gi).rank[i].v[j];
                // if n is the label of a flat edge, copy its position to the
                // label (the aliasing write goes through the edge's record —
                // module docs)
                if let Some(fe) = st.node[n].alg {
                    debug_assert!(
                        st.edge[fe].label.is_some(),
                        "dotsplines.c:295 assert(ED_label(fe))"
                    );
                    let coord = st.node[n].coord;
                    // ED_label(fe) is the flat_rev alias's shared record
                    let owner = st.label_owner(fe);
                    let label = st.edge[owner]
                        .label
                        .as_mut()
                        .expect("dotsplines.c:295 assert(ED_label(fe))");
                    label.pos = coord;
                    label.set = true;
                }
                if st.node[n].node_type != NORMAL && !spline_merge(st, n) {
                    continue;
                }
                let outs = st.node[n].out.clone();
                for &e in &outs {
                    if st.edge[e].edge_type == FLATORDER || st.edge[e].edge_type == IGNORED {
                        continue;
                    }
                    setflags(st, e, REGULAREDGE, FWDEDGE, MAINGRAPH);
                    edges.push(e);
                }
                // dotsplines.c:307 — the flat_out pointer gate (module docs)
                if st.node[n].flat_out_list {
                    let flats = st.node[n].flat_out.clone();
                    for &e in &flats {
                        setflags(st, e, FLATEDGE, 0, AUXGRAPH);
                        edges.push(e);
                    }
                }
                // dotsplines.c:312 — the other-list pointer gate, with the
                // in-loop rw/mval restore for REAL nodes (:318)
                if st.node[n].other_list {
                    if st.node[n].node_type == NORMAL {
                        let nd = &mut st.node[n];
                        std::mem::swap(&mut nd.rw, &mut nd.mval);
                    }
                    let others = st.node[n].other.clone();
                    for &e in &others {
                        setflags(st, e, 0, 0, AUXGRAPH);
                        edges.push(e);
                    }
                }
            }
        }

        // Sort so that equivalent edges are contiguous (dotsplines.c:335)
        edges.sort_by(|&a, &b| edgecmp(st, a, b));

        // "FIXME: just how many boxes can there be?" (dotsplines.c:337-339)
        let mut path = Path {
            boxes: Vec::with_capacity(n_nodes.max(0) as usize + 20 * 2 * NSUB),
            ..Path::default()
        };
        sd.rank_box = vec![BoxF::default(); (st.graph(gi).maxrank + 1).max(0) as usize];

        if et == EDGETYPE_LINE {
            // place regular edge labels (dotsplines.c:341-348)
            let mut n = st.graph(gi).nlist;
            while let Some(cur) = n {
                n = st.node[cur].next;
                if st.node[cur].node_type == VIRTUAL && st.node[cur].label.is_some() {
                    place_vnlabel(st, gi, cur);
                }
            }
        }

        // the dispatch loop (dotsplines.c:350-427)
        let mut l: usize = 0;
        while l < edges.len() {
            let ind = l;
            let e0 = edges[l];
            l += 1;
            let le0 = getmainedge(st, e0);
            let (ea_tail, ea_head) = edge_cmp_ports(st, e0, le0);
            let mut cnt: usize = 1;
            while l < edges.len() {
                let e1 = edges[l];
                let le1 = getmainedge(st, e1);
                if le0 != le1 {
                    break;
                }
                if st.edge[e0].adjacent {
                    // all flat adjacent edges at once — each is its own group
                    l += 1;
                    cnt += 1;
                    continue;
                }
                let (eb_tail, eb_head) = edge_cmp_ports(st, e1, le1);
                if portcmp(&ea_tail, &eb_tail) != Ordering::Equal {
                    break;
                }
                if portcmp(&ea_head, &eb_head) != Ordering::Equal {
                    break;
                }
                if (st.edge[e0].tree_index & EDGETYPEMASK) == FLATEDGE
                    && label_ptr_ne(st, e0, e1)
                {
                    break;
                }
                if st.edge[edges[l]].tree_index & MAINGRAPH != 0 {
                    // Aha! -C is on
                    break;
                }
                l += 1;
                cnt += 1;
            }

            if et == EDGETYPE_CURVED {
                // dotsplines.c:388-394 — makeStraightEdges over the group:
                // `edgelist[0] = getmainedge(edges[ind])`, the rest as-is
                let mut edgelist: Vec<EdgeIx> = Vec::with_capacity(cnt);
                edgelist.push(getmainedge(st, edges[ind]));
                for k in 1..cnt {
                    edgelist.push(edges[ind + k]);
                }
                make_straight_edges(ctx, g, st, &sd, gi, &edgelist, et)?;
            } else if st.edge[e0].tail == st.edge[e0].head {
                // self edge (dotsplines.c:395-416)
                let n = st.edge[e0].tail;
                let r = st.node[n].rank;
                let sizey;
                if r == st.graph(gi).maxrank {
                    if r > 0 {
                        let up = st.graph(gi).rank[r - 1].v[0];
                        sizey = st.node[up].coord.1 - st.node[n].coord.1;
                    } else {
                        sizey = st.node[n].ht;
                    }
                } else if r == st.graph(gi).minrank {
                    let down = st.graph(gi).rank[r + 1].v[0];
                    sizey = st.node[n].coord.1 - st.node[down].coord.1;
                } else {
                    let up = st.graph(gi).rank[r - 1].v[0];
                    let down = st.graph(gi).rank[r + 1].v[0];
                    let upy = st.node[up].coord.1 - st.node[n].coord.1;
                    let dwny = st.node[n].coord.1 - st.node[down].coord.1;
                    sizey = upy.min(dwny);
                }
                make_self_edge(ctx, g, st, &sd, gi, &edges[ind..ind + cnt], sd.multisep, sizey / 2.0)?;
                for b in 0..cnt {
                    let e = edges[ind + b];
                    if let Some(l) = st.edge[e].label.clone() {
                        update_bb(st, gi, &l); // updateBB(g, ED_label(e))
                    }
                }
            } else if st.node[st.edge[e0].tail].rank == st.node[st.edge[e0].head].rank {
                let rc =
                    make_flat_edge(ctx, g, st, gi, &mut sd, &mut path, &edges[ind..ind + cnt], et)?;
                if rc != 0 {
                    return Ok(rc);
                }
            } else {
                make_regular_edge(ctx, g, st, gi, &mut sd, &mut path, &edges[ind..ind + cnt], et)?;
            }
        }

        // place regular edge labels (dotsplines.c:429-435)
        let mut n = st.graph(gi).nlist;
        while let Some(cur) = n {
            n = st.node[cur].next;
            if st.node[cur].node_type == VIRTUAL && st.node[cur].label.is_some() {
                place_vnlabel(st, gi, cur);
                // updateBB(g, ND_label(n)) — ND_label is the edge's record
                // through the pointer alias, so the box read is the owner's
                let l = match st.node_label_owner(cur) {
                    Some(owner) => st.edge[owner].label.clone(),
                    None => st.node[cur].label.clone(),
                };
                if let Some(l) = l {
                    update_bb(st, gi, &l);
                }
            }
        }

        // normalize splines so they always go from tail to head
        // (dotsplines.c:437-440)
        if normalize {
            edge_normalize(ctx, g, st, gi);
        }

        // place port labels (dotsplines.c:445-465) — the shared finish tail
        place_port_labels(ctx, g, st, gi)?;

        // `if (et != EDGETYPE_ORTHO && et != EDGETYPE_CURVED)` with ORTHO
        // defined (dotsplines.c:467-472) — ORTHO returned above, so only the
        // CURVED exclusion is reachable here
        if et != EDGETYPE_CURVED {
            routesplinesterm(st);
        }
        // C: `State = GVSPLINES; EdgeLabelsDone = 1;` (dotsplines.c:477-478)
        // — State rides the graph's `Layout` (see
        // [`crate::cgraph::model::Layout::state_gvsplines`]; the
        // `EDGETYPE_NONE` early return at :239-240 leaves it GVBEGIN, which
        // is what keeps postproc.c:104's `lost %s %s edge` unreachable for
        // `splines=""`); EdgeLabelsDone gates postproc's addXLabels and
        // rides the DotState.
        g.layout.state_gvsplines = true;
        st.edge_labels_done = true;
        Ok(0)
    }
}

/// The per-real-node shape facts for [`SplineInfoTbl::nodes`] — the
/// `ND_shape(n)` records `common_init_node` built, re-derived
/// deterministically from the same attributes (the port's `dot_init_node`
/// keeps only the record parse).  The `space` half of `poly_init`'s result
/// is the label's, already consumed at init.
fn build_node_shapes(g: &Graph, st: &DotState) -> Vec<NodeShape> {
    let rankdir = st.graph(DOT_ROOT).rankdir;
    let flipped = st.graph(DOT_ROOT).flip();
    let mut out = Vec::with_capacity(st.n_real_nodes);
    for id in 0..st.n_real_nodes {
        let lw = st.node[id].lw;
        let rw = st.node[id].rw;
        let ht = st.node[id].ht;
        let penwidth = crate::common::shape::text::late_double_node(
            g,
            id,
            "penwidth",
            crate::common::shape::DEFAULT_NODE_PENWIDTH,
            0.0,
        );
        let shape_name =
            crate::common::shape::text::late_nnstring_node(g, id, "shape", "ellipse");
        let _ = (lw, rw, ht); // ND_lw/rw/ht are read live at clip time
        let ns = match crate::common::shape::bind_shape(&shape_name) {
            // record/Mrecord: the field parse dot_init_node stored
            None => {
                let root = st.node[id].shape_field.clone().unwrap_or_default();
                NodeShape {
                    poly: None,
                    record: Some(root),
                    width: 0.0,
                    height: 0.0,
                    outline_width: 0.0,
                    outline_height: 0.0,
                    penwidth,
                    flipped,
                    rankdir,
                    epsf: false,
                }
            }
            Some(crate::common::shape::ShapeBind::GeometryOnly("point", _t, _d)) => {
                // point_fns.initfn = point_init (shapes.c:252)
                let info = crate::common::shape::point_init(g, id);
                NodeShape {
                    width: info.final_width,
                    height: info.final_height,
                    outline_width: info.outline.0 / crate::common::shape::POINTS_PER_INCH,
                    outline_height: info.outline.1 / crate::common::shape::POINTS_PER_INCH,
                    penwidth,
                    flipped,
                    rankdir,
                    epsf: false,
                    poly: Some(info),
                    record: None,
                }
            }
            Some(crate::common::shape::ShapeBind::GeometryOnly(_name, template, desc)) => {
                let label = st.node[id].label.clone().unwrap_or_default();
                let width = crate::common::shape::text::late_double_node(
                    g,
                    id,
                    "width",
                    crate::common::shape::DEFAULT_NODE_WIDTH,
                    crate::common::shape::MIN_NODE_WIDTH,
                );
                let height = crate::common::shape::text::late_double_node(
                    g,
                    id,
                    "height",
                    crate::common::shape::DEFAULT_NODE_HEIGHT,
                    crate::common::shape::MIN_NODE_HEIGHT,
                );
                let (info, _space) = crate::common::shape::poly_init_desc_quiet(
                    g,
                    id,
                    &template,
                    desc,
                    &label,
                    width,
                    height,
                );
                NodeShape {
                    width: info.final_width,
                    height: info.final_height,
                    outline_width: info.outline.0 / crate::common::shape::POINTS_PER_INCH,
                    outline_height: info.outline.1 / crate::common::shape::POINTS_PER_INCH,
                    penwidth,
                    flipped,
                    rankdir,
                    epsf: false,
                    poly: Some(info),
                    record: None,
                }
            }
            Some(crate::common::shape::ShapeBind::Matched(_bound, template)) => {
                let label = st.node[id].label.clone().unwrap_or_default();
                let width = crate::common::shape::text::late_double_node(
                    g,
                    id,
                    "width",
                    crate::common::shape::DEFAULT_NODE_WIDTH,
                    crate::common::shape::MIN_NODE_WIDTH,
                );
                let height = crate::common::shape::text::late_double_node(
                    g,
                    id,
                    "height",
                    crate::common::shape::DEFAULT_NODE_HEIGHT,
                    crate::common::shape::MIN_NODE_HEIGHT,
                );
                let (info, _space) =
                    crate::common::shape::poly_init_quiet(g, id, &template, &label, width, height);
                NodeShape {
                    width: info.final_width,
                    height: info.final_height,
                    outline_width: info.outline.0 / crate::common::shape::POINTS_PER_INCH,
                    outline_height: info.outline.1 / crate::common::shape::POINTS_PER_INCH,
                    penwidth,
                    flipped,
                    rankdir,
                    epsf: false,
                    poly: Some(info),
                    record: None,
                }
            }
            // epsf_fns.initfn = epsf_init (psusershape.c:100-120): no poly,
            // and the inside test is the lw/rw/ht box (epsf_inside)
            Some(crate::common::shape::ShapeBind::Epsf) => {
                let width = crate::common::shape::text::late_double_node(
                    g,
                    id,
                    "width",
                    crate::common::shape::DEFAULT_NODE_WIDTH,
                    crate::common::shape::MIN_NODE_WIDTH,
                );
                let height = crate::common::shape::text::late_double_node(
                    g,
                    id,
                    "height",
                    crate::common::shape::DEFAULT_NODE_HEIGHT,
                    crate::common::shape::MIN_NODE_HEIGHT,
                );
                let (w, h) = crate::common::epsf::quiet(g, id)
                    .map(|(_, (w, h))| (w / 72.0, h / 72.0))
                    .unwrap_or((width, height));
                NodeShape {
                    poly: None,
                    record: None,
                    width: w,
                    height: h,
                    outline_width: 0.0,
                    outline_height: 0.0,
                    penwidth,
                    flipped,
                    rankdir,
                    epsf: true,
                }
            }
            // `user_shape`'s Shapes[0] box fallback (shapes.c:3961) — the
            // geometry half, exactly as dot_init_node sized it
            Some(crate::common::shape::ShapeBind::Unknown) => {
                let template = crate::common::shape::bind_box_template();
                let label = st.node[id].label.clone().unwrap_or_default();
                let width = crate::common::shape::text::late_double_node(
                    g,
                    id,
                    "width",
                    crate::common::shape::DEFAULT_NODE_WIDTH,
                    crate::common::shape::MIN_NODE_WIDTH,
                );
                let height = crate::common::shape::text::late_double_node(
                    g,
                    id,
                    "height",
                    crate::common::shape::DEFAULT_NODE_HEIGHT,
                    crate::common::shape::MIN_NODE_HEIGHT,
                );
                let (info, _space) =
                    crate::common::shape::poly_init_quiet(g, id, &template, &label, width, height);
                NodeShape {
                    width: info.final_width,
                    height: info.final_height,
                    outline_width: info.outline.0 / crate::common::shape::POINTS_PER_INCH,
                    outline_height: info.outline.1 / crate::common::shape::POINTS_PER_INCH,
                    penwidth,
                    flipped,
                    rankdir,
                    epsf: false,
                    poly: Some(info),
                    record: None,
                }
            }
        };
        out.push(ns);
    }
    out
}

// -- the lib/common router (T6b: splines.c + routespl.c bridged) --------------

/// `routesplinesinit` (routespl.c:218-229) — the router's setup; C's `if
/// (routesplinesinit()) return 0;` guard (dotsplines.c:272-273) is dead
/// as-built (the init cannot fail), so the port drops the `?`.
fn routesplinesinit(st: &mut DotState) {
    crate::layout::support::routespl::routesplinesinit(st);
}

/// `routesplinesterm` (routespl.c:231-236).
fn routesplinesterm(st: &mut DotState) {
    crate::layout::support::routespl::routesplinesterm(st);
}

/// `routesplines` (routespl.c:598) / `routepolylines` (routespl.c:602) —
/// the empty Vec is C's `NULL` + `*pn == 0` (the skip contract; the
/// routespl.rs module docs).  C mutates `pp->start.p`/`pp->end.p`
/// (checkpath's clamps) and `pp->boxes` (the flip and the `limitBoxes`
/// reclaim) in place; the callers' `recover_slack` and the next segment
/// read them, so the port writes all three back.
#[allow(clippy::too_many_arguments)]
fn route_splines(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    p: &mut Path,
    spline: bool,
) -> Vec<Pt> {
    let data = p.data;
    let mut start = p.start.clone();
    let mut end = p.end.clone();
    let mut boxes = std::mem::take(&mut p.boxes);
    let ps = if spline {
        crate::layout::support::routespl::routesplines(
            ctx, st, g, &mut start, &mut end, &mut boxes, data,
        )
    } else {
        crate::layout::support::routespl::routepolylines(
            ctx, st, g, &mut start, &mut end, &mut boxes, data,
        )
    };
    let _ = gi;
    p.start = start;
    p.end = end;
    p.boxes = boxes;
    ps
}

/// `conc_slope` (splines.c:315-334) — the average of the in/out slope
/// angles at a merge point.
fn conc_slope(st: &DotState, n: VNodeId) -> f64 {
    let mut s_in = 0.0f64;
    let mut s_out = 0.0f64;
    let mut cnt_in = 0usize;
    while cnt_in < st.node[n].inn.len() {
        let e = st.node[n].inn[cnt_in];
        s_in += st.node[st.edge[e].tail].coord.0;
        cnt_in += 1;
    }
    let mut cnt_out = 0usize;
    while cnt_out < st.node[n].out.len() {
        let e = st.node[n].out[cnt_out];
        s_out += st.node[st.edge[e].head].coord.0;
        cnt_out += 1;
    }
    let x1 = st.node[n].coord.0 - s_in / cnt_in as f64;
    let y1 = st.node[n].coord.1 - st.node[st.edge[st.node[n].inn[0]].tail].coord.1;
    let m_in = y1.atan2(x1);
    let x2 = s_out / cnt_out as f64 - st.node[n].coord.0;
    let y2 = st.node[st.edge[st.node[n].out[0]].head].coord.1 - st.node[n].coord.1;
    let m_out = y2.atan2(x2);
    (m_in + m_out) / 2.0
}

/// `pboxfn`'s dispatch (splines.c:386-389/:542-544): the resolved shape's
/// `pboxfn` — `poly_path` (shapes.c:2537-2549) is the constant-0 stub and
/// `record_path` (shapes.c:3793-3829) is the record field scan; `point`/
/// `epsf` shapes and virtual nodes have `pboxfn == NULL`.  Returns the
/// mask (0 = C's false, the else branch runs).
#[allow(clippy::too_many_arguments)]
fn pbox_fn(
    st: &DotState,
    g: &Graph,
    n: VNodeId,
    prt: &crate::common::shape::Port,
    side: i32,
    rv: &mut Vec<BoxF>,
) -> i32 {
    if n >= st.n_real_nodes {
        return 0; // ND_shape(n) == NULL
    }
    let name = crate::common::shape::text::late_nnstring_node(g, n, "shape", "ellipse");
    match crate::common::shape::bind_shape(&name) {
        // record/Mrecord → record_fns.pboxfn = record_path
        None => record_path(st, g, n, prt, side, rv),
        // poly_fns.pboxfn = poly_path — the constant-0 stub (shapes.c:2537);
        // point_fns/epsf_fns leave pboxfn NULL, same observable
        _ => 0,
    }
}

/// `record_path` (shapes.c:3793-3829) — the record field box holding the
/// port.  C's `kptr` write fires only on a field match; a mask != 0 without
/// a match leaves C's `endp->boxn` stale (unreachable: a defined record
/// port resolves to its own field), where the port's empty Vec panics
/// loudly downstream (DEV-009's loud translation).
#[allow(clippy::too_many_arguments)]
fn record_path(
    st: &DotState,
    g: &Graph,
    n: VNodeId,
    prt: &crate::common::shape::Port,
    side: i32,
    rv: &mut Vec<BoxF>,
) -> i32 {
    if !prt.defined {
        return 0;
    }
    let p = prt.p;
    let info = st.node[n]
        .shape_field
        .as_ref()
        .expect("record_path: ND_shape_info(n) for a record node");
    // GD_flip(agraphof(n)) — initSubg (dotinit.c:354) copies rankdir2 to
    // every subgraph, so the root's low bit is the answer everywhere
    let flip = st.graph(DOT_ROOT).flip();
    for fld in info.fld.iter().take(info.n_flds) {
        let (ls, rs) = if !flip {
            (fld.b.0.0, fld.b.1.0)
        } else {
            (fld.b.0.1, fld.b.1.1)
        };
        if between(ls, p.0, rs) {
            // FIXME (C's own comment): the flip arm compares p.x against the
            // y-ranges — transcribed bug-for-bug
            if flip {
                let fb = BoxF {
                    ll: fld.b.0,
                    ur: fld.b.1,
                };
                let b = flip_rec_boxf(fb, st.node[n].coord);
                if rv.is_empty() {
                    rv.push(b);
                } else {
                    rv[0] = b;
                }
            } else {
                let mut b = BoxF::default();
                b.ll.0 = st.node[n].coord.0 + ls;
                b.ll.1 = st.node[n].coord.1 - (st.node[n].ht / 2.0);
                b.ur.0 = st.node[n].coord.0 + rs;
                if rv.is_empty() {
                    rv.push(b);
                } else {
                    rv[0] = b;
                }
            }
            if let Some(b) = rv.last_mut() {
                b.ur.1 = st.node[n].coord.1 + (st.node[n].ht / 2.0);
            }
            return side;
        }
    }
    let _ = g;
    side
}

/// C `BETWEEN(a, x, b)` (macros.h) — inclusive.
fn between_ls_rs(a: f64, x: f64, b: f64) -> bool {
    a <= x && x <= b
}

/// `flip_rec_boxf` (geom.c:166-174) — swap the box's axes, then translate.
fn flip_rec_boxf(b: BoxF, p: Pt) -> BoxF {
    BoxF {
        ll: (b.ll.1 + p.0, b.ll.0 + p.1),
        ur: (b.ur.1 + p.0, b.ur.0 + p.1),
    }
}

/// `beginpath` (splines.c:376-571) — set up boxes near the tail node.
#[allow(clippy::too_many_arguments)]
fn beginpath(
    _ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    p: &mut Path,
    e: EdgeIx,
    et: i32,
    endp: &mut PathEnd,
    merge: bool,
) -> Result<(), LayoutFailure> {
    let n = st.edge[e].tail;

    if st.edge[e].tail_port.dyna {
        // resolvePort(agtail(e), aghead(e), &ED_tail_port(e)) (splines.c:384)
        let coord = st.node[n].coord;
        let other = st.node[st.edge[e].head].coord;
        // compassPort's `bp == NULL` box: ND_lw on BOTH x-sides
        // (shapes.c:2724-2731), never ND_rw
        let node_box = (
            (-st.node[n].lw, -st.node[n].ht / 2.0),
            (st.node[n].lw, st.node[n].ht / 2.0),
        );
        let old = st.edge[e].tail_port.clone();
        let rd = st.graph(DOT_ROOT).rankdir;
        st.edge[e].tail_port =
            crate::common::shape::resolve_port(&old, coord, other, node_box, rd);
    }
    let coord = st.node[n].coord;
    p.start.p = (coord.0 + st.edge[e].tail_port.p.0, coord.1 + st.edge[e].tail_port.p.1);
    if merge {
        // P->start.theta = conc_slope(agtail(e))
        p.start.theta = conc_slope(st, st.edge[e].tail);
        p.start.constrained = true;
    } else if st.edge[e].tail_port.constrained {
        p.start.theta = st.edge[e].tail_port.theta;
        p.start.constrained = true;
    } else {
        p.start.constrained = false;
    }
    // (bridge constraint i): the path's box list starts empty per call
    p.boxes.clear();
    // (bridge constraint ii): C's `path.data` — the edge routesplines_
    // resolves the NORMAL edge from
    p.data = Some(e);
    endp.np = p.start.p;
    let side_ = st.edge[e].tail_port.side;
    if et == REGULAREDGE && st.node[n].node_type == NORMAL && side_ != 0 {
        let side = side_ as i32;
        let mut b0;
        let mut b = endp.nb;
        if side & SIDE_TOP != 0 {
            endp.sidemask = SIDE_TOP;
            if p.start.p.0 < coord.0 {
                // go left
                b0 = b;
                b0.ll.0 = b.ll.0 - 1.0;
                b0.ll.1 = p.start.p.1;
                b0.ur.0 = b.ur.0;
                b0.ur.1 = coord.1 + st.node[n].ht / 2.0
                    + (st.graph(DOT_ROOT).ranksep / 2) as f64;
                b.ur.0 = coord.0 - st.node[n].lw - (SPLINES_FUDGE - 2.0);
                b.ur.1 = b0.ll.1;
                b.ll.1 = coord.1 - st.node[n].ht / 2.0;
                b.ll.0 -= 1.0;
                endp.boxes.clear();
                endp.boxes.push(b0);
                endp.boxes.push(b);
            } else {
                b0 = b;
                b0.ll.0 = b.ll.0;
                b0.ll.1 = p.start.p.1;
                b0.ur.0 = b.ur.0 + 1.0;
                b0.ur.1 = coord.1 + st.node[n].ht / 2.0
                    + (st.graph(DOT_ROOT).ranksep / 2) as f64;
                b.ll.0 = coord.0 + st.node[n].rw + (SPLINES_FUDGE - 2.0);
                b.ur.1 = b0.ll.1;
                b.ll.1 = coord.1 - st.node[n].ht / 2.0;
                b.ur.0 += 1.0;
                endp.boxes.clear();
                endp.boxes.push(b0);
                endp.boxes.push(b);
            }
            p.start.p.1 += 1.0;
        } else if side & SIDE_BOTTOM != 0 {
            endp.sidemask = SIDE_BOTTOM;
            b.ur.1 = b.ur.1.max(p.start.p.1);
            endp.boxes.clear();
            endp.boxes.push(b);
            p.start.p.1 -= 1.0;
        } else if side & SIDE_LEFT != 0 {
            endp.sidemask = SIDE_LEFT;
            b.ur.0 = p.start.p.0;
            b.ll.1 = coord.1 - st.node[n].ht / 2.0;
            b.ur.1 = p.start.p.1;
            endp.boxes.clear();
            endp.boxes.push(b);
            p.start.p.0 -= 1.0;
        } else {
            endp.sidemask = SIDE_RIGHT;
            b.ll.0 = p.start.p.0;
            b.ll.1 = coord.1 - st.node[n].ht / 2.0;
            b.ur.1 = p.start.p.1;
            endp.boxes.clear();
            endp.boxes.push(b);
            p.start.p.0 += 1.0;
        }
        let mut orig = e;
        while st.edge[orig].to_orig.is_some() && st.edge[orig].edge_type != NORMAL {
            orig = st.edge[orig].to_orig.expect("to_orig checked");
        }
        if n == st.edge[orig].tail {
            st.edge[orig].tail_port.clip = false;
        } else {
            st.edge[orig].head_port.clip = false;
        }
        return Ok(());
    }
    if et == FLATEDGE && st.edge[e].tail_port.side != 0 {
        let side = st.edge[e].tail_port.side as i32;
        let mut b0;
        let mut b = endp.nb;
        if side & SIDE_TOP != 0 {
            b.ll.1 = b.ll.1.min(p.start.p.1);
            endp.boxes.clear();
            endp.boxes.push(b);
            p.start.p.1 += 1.0;
        } else if side & SIDE_BOTTOM != 0 {
            if endp.sidemask == SIDE_TOP {
                b0 = BoxF::default();
                b0.ur.1 = coord.1 - st.node[n].ht / 2.0;
                b0.ur.0 = b.ur.0 + 1.0;
                b0.ll.0 = p.start.p.0;
                b0.ll.1 = b0.ur.1 - (st.graph(DOT_ROOT).ranksep / 2) as f64;
                b.ll.0 = coord.0 + st.node[n].rw + (SPLINES_FUDGE - 2.0);
                b.ll.1 = b0.ur.1;
                b.ur.1 = coord.1 + st.node[n].ht / 2.0;
                b.ur.0 += 1.0;
                endp.boxes.clear();
                endp.boxes.push(b0);
                endp.boxes.push(b);
            } else {
                b.ur.1 = b.ur.1.max(p.start.p.1);
                endp.boxes.clear();
                endp.boxes.push(b);
            }
            p.start.p.1 -= 1.0;
        } else if side & SIDE_LEFT != 0 {
            b.ur.0 = p.start.p.0 + 1.0;
            if endp.sidemask == SIDE_TOP {
                b.ur.1 = coord.1 + st.node[n].ht / 2.0;
                b.ll.1 = p.start.p.1 - 1.0;
            } else {
                b.ll.1 = coord.1 - st.node[n].ht / 2.0;
                b.ur.1 = p.start.p.1 + 1.0;
            }
            endp.boxes.clear();
            endp.boxes.push(b);
            p.start.p.0 -= 1.0;
        } else {
            b.ll.0 = p.start.p.0;
            if endp.sidemask == SIDE_TOP {
                b.ur.1 = coord.1 + st.node[n].ht / 2.0;
                b.ll.1 = p.start.p.1;
            } else {
                b.ll.1 = coord.1 - st.node[n].ht / 2.0;
                b.ur.1 = p.start.p.1 + 1.0;
            }
            endp.boxes.clear();
            endp.boxes.push(b);
            p.start.p.0 += 1.0;
        }
        let mut orig = e;
        while st.edge[orig].to_orig.is_some() && st.edge[orig].edge_type != NORMAL {
            orig = st.edge[orig].to_orig.expect("to_orig checked");
        }
        if n == st.edge[orig].tail {
            st.edge[orig].tail_port.clip = false;
        } else {
            st.edge[orig].head_port.clip = false;
        }
        endp.sidemask = side;
        return Ok(());
    }

    let side = if et == REGULAREDGE { SIDE_BOTTOM } else { endp.sidemask };
    let mask = pbox_fn(st, g, n, &st.edge[e].tail_port.clone(), side, &mut endp.boxes);
    if mask != 0 {
        endp.sidemask = mask;
    } else {
        endp.boxes.clear();
        endp.boxes.push(endp.nb);

        match et {
            SELF_EDGE_KIND => {
                // assert(0) — at present, we don't use beginpath for
                // selfedges (splines.c:554); live in the reference build
                panic!("splines.c:554 assert(0): beginpath on a self edge");
            }
            FLATEDGE => {
                if endp.sidemask == SIDE_TOP {
                    endp.boxes[0].ll.1 = p.start.p.1;
                } else {
                    endp.boxes[0].ur.1 = p.start.p.1;
                }
            }
            REGULAREDGE => {
                endp.boxes[0].ur.1 = p.start.p.1;
                endp.sidemask = SIDE_BOTTOM;
                p.start.p.1 -= 1.0;
            }
            _ => {}
        }
    }
    let _ = gi;
    Ok(())
}

/// `endpath` (splines.c:573-769) — the head-end twin.
#[allow(clippy::too_many_arguments)]
fn endpath(
    _ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    p: &mut Path,
    e: EdgeIx,
    et: i32,
    endp: &mut PathEnd,
    merge: bool,
) -> Result<(), LayoutFailure> {
    let n = st.edge[e].head;

    if st.edge[e].head_port.dyna {
        let coord = st.node[n].coord;
        let other = st.node[st.edge[e].tail].coord;
        // compassPort's `bp == NULL` box: ND_lw on BOTH x-sides
        // (shapes.c:2724-2731), never ND_rw
        let node_box = (
            (-st.node[n].lw, -st.node[n].ht / 2.0),
            (st.node[n].lw, st.node[n].ht / 2.0),
        );
        let old = st.edge[e].head_port.clone();
        let rd = st.graph(DOT_ROOT).rankdir;
        st.edge[e].head_port =
            crate::common::shape::resolve_port(&old, coord, other, node_box, rd);
    }
    let coord = st.node[n].coord;
    p.end.p = (coord.0 + st.edge[e].head_port.p.0, coord.1 + st.edge[e].head_port.p.1);
    if merge {
        p.end.theta = conc_slope(st, st.edge[e].head) + std::f64::consts::PI;
        debug_assert!(
            p.end.theta < 2.0 * std::f64::consts::PI,
            "splines.c:591 assert(P->end.theta < 2 * M_PI)"
        );
        p.end.constrained = true;
    } else if st.edge[e].head_port.constrained {
        p.end.theta = st.edge[e].head_port.theta;
        p.end.constrained = true;
    } else {
        p.end.constrained = false;
    }
    endp.np = p.end.p;
    let side_ = st.edge[e].head_port.side;
    if et == REGULAREDGE && st.node[n].node_type == NORMAL && side_ != 0 {
        let side = side_ as i32;
        let mut b0;
        let mut b = endp.nb;
        if side & SIDE_TOP != 0 {
            endp.sidemask = SIDE_TOP;
            b.ll.1 = b.ll.1.min(p.end.p.1);
            endp.boxes.clear();
            endp.boxes.push(b);
            p.end.p.1 += 1.0;
        } else if side & SIDE_BOTTOM != 0 {
            endp.sidemask = SIDE_BOTTOM;
            if p.end.p.0 < coord.0 {
                // go left
                b0 = b;
                b0.ll.0 = b.ll.0 - 1.0;
                b0.ur.1 = p.end.p.1;
                b0.ur.0 = b.ur.0;
                b0.ll.1 = coord.1 - st.node[n].ht / 2.0
                    - (st.graph(DOT_ROOT).ranksep / 2) as f64;
                b.ur.0 = coord.0 - st.node[n].lw - (SPLINES_FUDGE - 2.0);
                b.ll.1 = b0.ur.1;
                b.ur.1 = coord.1 + st.node[n].ht / 2.0;
                b.ll.0 -= 1.0;
                endp.boxes.clear();
                endp.boxes.push(b0);
                endp.boxes.push(b);
            } else {
                b0 = b;
                b0.ll.0 = b.ll.0;
                b0.ur.1 = p.end.p.1;
                b0.ur.0 = b.ur.0 + 1.0;
                b0.ll.1 = coord.1 - st.node[n].ht / 2.0
                    - (st.graph(DOT_ROOT).ranksep / 2) as f64;
                b.ll.0 = coord.0 + st.node[n].rw + (SPLINES_FUDGE - 2.0);
                b.ll.1 = b0.ur.1;
                b.ur.1 = coord.1 + st.node[n].ht / 2.0;
                b.ur.0 += 1.0;
                endp.boxes.clear();
                endp.boxes.push(b0);
                endp.boxes.push(b);
            }
            p.end.p.1 -= 1.0;
        } else if side & SIDE_LEFT != 0 {
            endp.sidemask = SIDE_LEFT;
            b.ur.0 = p.end.p.0;
            b.ur.1 = coord.1 + st.node[n].ht / 2.0;
            b.ll.1 = p.end.p.1;
            endp.boxes.clear();
            endp.boxes.push(b);
            p.end.p.0 -= 1.0;
        } else {
            endp.sidemask = SIDE_RIGHT;
            b.ll.0 = p.end.p.0;
            b.ur.1 = coord.1 + st.node[n].ht / 2.0;
            b.ll.1 = p.end.p.1;
            endp.boxes.clear();
            endp.boxes.push(b);
            p.end.p.0 += 1.0;
        }
        let mut orig = e;
        while st.edge[orig].to_orig.is_some() && st.edge[orig].edge_type != NORMAL {
            orig = st.edge[orig].to_orig.expect("to_orig checked");
        }
        if n == st.edge[orig].head {
            st.edge[orig].head_port.clip = false;
        } else {
            st.edge[orig].tail_port.clip = false;
        }
        endp.sidemask = side;
        return Ok(());
    }

    if et == FLATEDGE && st.edge[e].head_port.side != 0 {
        let side = st.edge[e].head_port.side as i32;
        let mut b0;
        let mut b = endp.nb;
        if side & SIDE_TOP != 0 {
            b.ll.1 = b.ll.1.min(p.end.p.1);
            endp.boxes.clear();
            endp.boxes.push(b);
            p.end.p.1 += 1.0;
        } else if side & SIDE_BOTTOM != 0 {
            if endp.sidemask == SIDE_TOP {
                b0 = b;
                b0.ll.0 = b.ll.0 - 1.0;
                b0.ur.1 = coord.1 - st.node[n].ht / 2.0;
                b0.ur.0 = p.end.p.0;
                b0.ll.1 = b0.ur.1 - (st.graph(DOT_ROOT).ranksep / 2) as f64;
                b.ur.0 = coord.0 - st.node[n].lw - 2.0;
                b.ll.1 = b0.ur.1;
                b.ur.1 = coord.1 + st.node[n].ht / 2.0;
                b.ll.0 -= 1.0;
                endp.boxes.clear();
                endp.boxes.push(b0);
                endp.boxes.push(b);
            } else {
                // C reads P->start.p.y here (splines.c:694) — the begin side's
                // point, on the same shared `path`
                b.ur.1 = b.ur.1.max(p.start.p.1);
                endp.boxes.clear();
                endp.boxes.push(b);
            }
            p.end.p.1 -= 1.0;
        } else if side & SIDE_LEFT != 0 {
            b.ur.0 = p.end.p.0 + 1.0;
            if endp.sidemask == SIDE_TOP {
                b.ur.1 = coord.1 + st.node[n].ht / 2.0;
                b.ll.1 = p.end.p.1 - 1.0;
            } else {
                b.ll.1 = coord.1 - st.node[n].ht / 2.0;
                b.ur.1 = p.end.p.1 + 1.0;
            }
            endp.boxes.clear();
            endp.boxes.push(b);
            p.end.p.0 -= 1.0;
        } else {
            b.ll.0 = p.end.p.0 - 1.0;
            if endp.sidemask == SIDE_TOP {
                b.ur.1 = coord.1 + st.node[n].ht / 2.0;
                b.ll.1 = p.end.p.1 - 1.0;
            } else {
                b.ll.1 = coord.1 - st.node[n].ht / 2.0;
                b.ur.1 = p.end.p.1;
            }
            endp.boxes.clear();
            endp.boxes.push(b);
            p.end.p.0 += 1.0;
        }
        let mut orig = e;
        while st.edge[orig].to_orig.is_some() && st.edge[orig].edge_type != NORMAL {
            orig = st.edge[orig].to_orig.expect("to_orig checked");
        }
        if n == st.edge[orig].head {
            st.edge[orig].head_port.clip = false;
        } else {
            st.edge[orig].tail_port.clip = false;
        }
        endp.sidemask = side;
        return Ok(());
    }

    let side = if et == REGULAREDGE { SIDE_TOP } else { endp.sidemask };
    let mask = pbox_fn(st, g, n, &st.edge[e].head_port.clone(), side, &mut endp.boxes);
    if mask != 0 {
        endp.sidemask = mask;
    } else {
        endp.boxes.clear();
        endp.boxes.push(endp.nb);

        match et {
            SELF_EDGE_KIND => {
                // assert(0) — splines.c:752, live in the reference build
                panic!("splines.c:752 assert(0): endpath on a self edge");
            }
            FLATEDGE => {
                if endp.sidemask == SIDE_TOP {
                    endp.boxes[0].ll.1 = p.end.p.1;
                } else {
                    endp.boxes[0].ur.1 = p.end.p.1;
                }
            }
            REGULAREDGE => {
                endp.boxes[0].ll.1 = p.end.p.1;
                endp.sidemask = SIDE_TOP;
                p.end.p.1 += 1.0;
            }
            _ => {}
        }
    }
    let _ = gi;
    Ok(())
}

/// `clip_and_install` (splines.c:234-313) — the full bridge: `new_spline`'s
/// ED_spl install, the reversed-flat node swap, the clip-side port
/// selection from the original edge, `arrow_clip`'s flag resolution
/// (splines.c:64-98), the promoted pure clip (common::spline, the rich
/// router's one implementation) and the `GD_bb` accumulation through
/// `update_bb_bz` (bridge constraints iv).
#[allow(clippy::too_many_arguments)]
fn clip_and_install(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    sp: &SplineInfoTbl,
    gi: GraphIx,
    fe: EdgeIx,
    hn: VNodeId,
    ps: &[Pt],
) -> Result<(), LayoutFailure> {
    clip_and_install_impl(ctx, g, st, sp, gi, fe, hn, ps, false, false)
}

/// The ortho variant (`sinfo.isOrtho = true`, ortho.c:1278): `arrow_clip`
/// takes the `arrowOrthoClip` arm (splines.c:88-97).
#[allow(clippy::too_many_arguments)]
fn clip_and_install_ortho(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    sp: &SplineInfoTbl,
    gi: GraphIx,
    fe: EdgeIx,
    hn: VNodeId,
    ps: &[Pt],
) -> Result<(), LayoutFailure> {
    clip_and_install_impl(ctx, g, st, sp, gi, fe, hn, ps, true, true)
}

#[allow(clippy::too_many_arguments)]
fn clip_and_install_impl(
    _ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    sp: &SplineInfoTbl,
    gi: GraphIx,
    fe: EdgeIx,
    hn: VNodeId,
    ps: &[Pt],
    is_ortho: bool,
    ignore_swap: bool,
) -> Result<(), LayoutFailure> {
    let tn = st.edge[fe].tail;
    // `graph_t *const g = agraphof(tn)` (splines.c:243) — cgraph's `agraphof`
    // is `obj->root` (obj.c:187-196): the ROOT graph, not the node's
    // cluster.  [Corrected at T7a: the T6b reading took the cluster, whose
    // bb then grew by the spline points — visible the moment clusters attach
    // geometry.]  Under `dotLayout(sg)` that root is the MAIN graph, not the
    // component being routed, so the accumulation lands on
    // [`DotState::main_root_bb`] there (C's shared record; see that field).
    let bb_is_root = st.is_main_root(gi);
    let mut orig = fe;
    while st.edge[orig].to_orig.is_some() && st.edge[orig].edge_type != NORMAL {
        orig = st.edge[orig].to_orig.expect("to_orig checked");
    }
    debug_assert!(
        orig < st.n_real_edges,
        "clip_and_install: the NORMAL orig is a root edge"
    );

    // may be a reversed flat edge — gated on info->ignoreSwap (splines.c:250)
    let (mut tn, mut hn) = (tn, hn);
    if !ignore_swap
        && st.node[tn].rank == st.node[hn].rank
        && st.node[tn].order > st.node[hn].order
    {
        std::mem::swap(&mut tn, &mut hn);
    }
    // the clip sides' clip flags and port boxes come from the ORIGINAL
    // edge, reversed when fe and orig run opposite ways
    let reversed = tn != st.edge[orig].tail;
    let tail_port = if !reversed {
        st.edge[orig].tail_port.clone()
    } else {
        st.edge[orig].head_port.clone()
    };
    let head_port = if !reversed {
        st.edge[orig].head_port.clone()
    } else {
        st.edge[orig].tail_port.clone()
    };

    // arrow_clip (splines.c:64-98): the original edge's flags, the merge
    // tests, and the swapEnds swap
    let (mut sflag, mut eflag) = arrow_flags_of(g, st, orig);
    if spline_merge(st, hn) {
        eflag = 0;
    }
    if spline_merge(st, st.edge[fe].tail) {
        sflag = 0;
    }
    // info->ignoreSwap (splines.c:75-78): the ortho router passes
    // {swap_ends_p, spline_merge, true, true} (ortho.c:1278), so its clip
    // skips the swap
    if !ignore_swap && swap_ends_p(st, orig) {
        std::mem::swap(&mut sflag, &mut eflag);
    }

    let tail_shape;
    let head_shape;
    let tdims;
    let hdims;
    match sp.parts(tn) {
        ShapeParts::Poly(info, rd) => {
            tdims = sp.nodes[tn].dims_of(st, tn);
            tail_shape = crate::common::spline::EndShape::Poly(info, &tdims, rd);
        }
        ShapeParts::Record(root, pw, rd) => {
            tail_shape = crate::common::spline::EndShape::Record(root, pw, rd);
        }
        ShapeParts::Epsf(rd) => {
            tdims = sp.nodes[tn].dims_of(st, tn);
            tail_shape = crate::common::spline::EndShape::Epsf(&tdims, rd);
        }
        ShapeParts::None => {
            tail_shape = crate::common::spline::EndShape::None;
        }
    }
    match sp.parts(hn) {
        ShapeParts::Poly(info, rd) => {
            hdims = sp.nodes[hn].dims_of(st, hn);
            head_shape = crate::common::spline::EndShape::Poly(info, &hdims, rd);
        }
        ShapeParts::Record(root, pw, rd) => {
            head_shape = crate::common::spline::EndShape::Record(root, pw, rd);
        }
        ShapeParts::Epsf(rd) => {
            hdims = sp.nodes[hn].dims_of(st, hn);
            head_shape = crate::common::spline::EndShape::Epsf(&hdims, rd);
        }
        ShapeParts::None => {
            head_shape = crate::common::spline::EndShape::None;
        }
    }
    let tail_coord = st.node[tn].coord;
    let head_coord = st.node[hn].coord;

    // the edge's own penwidth/arrowsize feed both clip lengths
    // (arrows.c:260-262 read `e` = the original)
    let penwidth = crate::layout::dot::compound::late_double_edge(g, orig, "penwidth", 1.0, 0.0);
    let arrowsize = crate::layout::dot::compound::late_double_edge(g, orig, "arrowsize", 1.0, 0.0);

    // the box the routed control points grow: `GD_bb(agraphof(tn))`
    let mut bb = if bb_is_root {
        st.graph(gi).bb
    } else {
        st.main_root_bb
    };
    let bez = crate::common::spline::clip_and_install(
        ps,
        &tail_shape,
        &head_shape,
        tail_coord,
        head_coord,
        &tail_port,
        &head_port,
        sflag,
        eflag,
        penwidth,
        penwidth,
        arrowsize,
        arrowsize,
        &mut bb,
        is_ortho,
    );

    if bb_is_root {
        st.graph_mut(gi).bb = bb;
    } else {
        st.main_root_bb = bb;
    }

    // the install: `new_spline(fe, pn)` allocated the record; C writes
    // newspl->list[i - start] and then records `size = end - start + 4`
    // (splines.c:296-312) — the port's Vec holds exactly the meaningful
    // prefix
    let newspl = new_spline(st, fe, ps.len());
    newspl.list = bez.list;
    newspl.sflag = bez.sflag;
    newspl.eflag = bez.eflag;
    newspl.sp = bez.sp;
    newspl.ep = bez.ep;
    Ok(())
}

/// A borrow-splitting probe: the EndShape parts live in the phase-local
/// [`SplineInfoTbl`], so the clip call needs only the node index to pick
/// the slot.
#[derive(Clone, Copy)]
struct StProbe(VNodeId);

fn st_rank_probe(v: VNodeId) -> StProbe {
    StProbe(v)
}

/// `arrow_flags` (arrows.c:216-250) over the port's edge arena: the graph's
/// directedness, the `dir` attribute, the `arrowhead`/`arrowtail` grammars
/// (each consulted only when its side would draw an arrow), and
/// `ED_conc_opp_flag`'s opposing-edge pickup.
fn arrow_flags_of(g: &Graph, st: &DotState, e: EdgeIx) -> (u32, u32) {
    // The dir/arrowhead/arrowtail table is [`crate::common::spline::
    // arrow_flags_warned`] — the one copy of `Arrowdirs`' first half
    // (arrows.c:113-250); the port's edge arena is not the shape it takes,
    // so this wraps it and adds only the ED_conc_opp_flag recursion, which
    // is the part that needs the arena (T8 dedup of the T6b debt).
    // the name grammar's warning is a ROUTING-time diagnostic in C
    // (arrow_flags inside arrow_clip, splines.c:79), so it prints here and
    // the render walk's copy stays quiet (DEV-028)
    let ((mut sflag, mut eflag), arrow_warn) = crate::common::spline::arrow_flags_warned(
        g.kind == crate::cgraph::model::GraphKind::Digraph,
        g.edges[e].attrs.get("dir").filter(|v| !v.is_empty()),
        g.edges[e].attrs.get("arrowhead").filter(|v| !v.is_empty()),
        g.edges[e].attrs.get("arrowtail").filter(|v| !v.is_empty()),
    );
    if let Some(w) = arrow_warn.as_deref() {
        crate::common::warn_stderr(w);
    }
    // ED_conc_opp_flag: pick up the opposing edge's arrows
    if st.edge[e].conc_opp_flag {
        let (ht, hd) = (st.edge[e].head, st.edge[e].tail);
        if let Some(f) = (0..st.n_real_edges).find(|&i| st.edge[i].tail == ht && st.edge[i].head == hd) {
            let (s0, e0) = arrow_flags_of(g, st, f);
            eflag |= s0;
            sflag |= e0;
        }
    }
    (sflag, eflag)
}

/// `makeSelfEdge` (splines.c:1162-1200) — pick the self-arc router from the
/// leader's port sides.
#[allow(clippy::too_many_arguments)]
fn make_self_edge(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    sp: &SplineInfoTbl,
    gi: GraphIx,
    edges: &[EdgeIx],
    sizex: f64,
    sizey: f64,
) -> Result<(), LayoutFailure> {
    let e = edges[0];
    let tside = st.edge[e].tail_port.side as i32;
    let hside = st.edge[e].head_port.side as i32;
    if (!st.edge[e].tail_port.defined && !st.edge[e].head_port.defined)
        || ((tside & SIDE_LEFT == 0)
            && (hside & SIDE_LEFT == 0)
            && (tside != hside || (tside & (SIDE_TOP | SIDE_BOTTOM)) == 0))
    {
        self_right(ctx, g, st, sp, gi, edges, sizex, sizey)?;
    } else if (tside & SIDE_LEFT) != 0 || (hside & SIDE_LEFT) != 0 {
        if (tside & SIDE_RIGHT) != 0 || (hside & SIDE_RIGHT) != 0 {
            self_top(ctx, g, st, sp, gi, edges, sizex, sizey)?;
        } else {
            self_left(ctx, g, st, sp, gi, edges, sizex, sizey)?;
        }
    } else if (tside & SIDE_TOP) != 0 {
        self_top(ctx, g, st, sp, gi, edges, sizex, sizey)?;
    } else {
        // C: assert(0) — the remaining case has the tail port on BOTTOM
        // (splines.c:1199); dispatch reaches selfBottom through the same
        // shape C's assert allows to fall through
        debug_assert!(
            (tside & SIDE_BOTTOM) != 0,
            "splines.c:1199 assert(0): makeSelfEdge tail port on BOTTOM"
        );
        self_bottom(ctx, g, st, sp, gi, edges, sizex, sizey)?;
    }
    Ok(())
}

/// `convert_sides_to_points` (splines.c:772-805) — the port sides mapped to
/// the two-digit node-point pair code the self-arc routers switch on.
fn convert_sides_to_points(tail_side: u8, head_side: u8) -> i32 {
    const VERTICES: [u8; 8] = [12, 4, 6, 2, 3, 1, 9, 8];
    let mut tail_i = -1i32;
    let mut head_i = -1i32;
    for (i, v) in VERTICES.iter().enumerate() {
        if head_side == *v {
            head_i = i as i32;
            break;
        }
    }
    for (i, v) in VERTICES.iter().enumerate() {
        if tail_side == *v {
            tail_i = i as i32;
            break;
        }
    }
    if tail_i < 0 || head_i < 0 {
        0
    } else {
        (tail_i + 1) * 10 + (head_i + 1)
    }
}

/// `selfBottom` (splines.c:807-875).
#[allow(clippy::too_many_arguments)]
fn self_bottom(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    sp: &SplineInfoTbl,
    gi: GraphIx,
    edges: &[EdgeIx],
    sizex: f64,
    stepy: f64,
) -> Result<(), LayoutFailure> {
    let e0 = edges[0];
    let n = st.edge[e0].tail;
    let stepx = (sizex / 2.0 / edges.len() as f64).max(2.0);
    let np = st.node[n].coord;
    let mut tp = st.edge[e0].tail_port.p;
    tp.0 += np.0;
    tp.1 += np.1;
    let mut hp = st.edge[e0].head_port.p;
    hp.0 += np.0;
    hp.1 += np.1;
    let mut sgn = if tp.0 >= hp.0 { 1.0 } else { -1.0 };
    let mut dy = st.node[n].ht / 2.0;
    let mut dx = 0.0f64;
    // certain adjustments are required for some point_pairs
    let point_pair = convert_sides_to_points(st.edge[e0].tail_port.side, st.edge[e0].head_port.side);
    if point_pair == 67 {
        sgn = -sgn;
    }
    let mut ty = dy.min(3.0 * (tp.1 + dy - np.1));
    let mut hy = dy.min(3.0 * (hp.1 + dy - np.1));
    for (i, &ei) in edges.iter().enumerate() {
        let _ = i;
        dy += stepy;
        ty += stepy;
        hy += stepy;
        dx += sgn * stepx;
        let points = [
            tp,
            (tp.0 + dx, tp.1 - ty / 3.0),
            (tp.0 + dx, np.1 - dy),
            ((tp.0 + hp.0) / 2.0, np.1 - dy),
            (hp.0 - dx, np.1 - dy),
            (hp.0 - dx, hp.1 - hy / 3.0),
            hp,
        ];
        if let Some(label) = st.edge[ei].label.as_ref() {
            let height = if st.graph(DOT_ROOT).flip() {
                label.dimen.0
            } else {
                label.dimen.1
            };
            let pos = (np.0, np.1 - dy - height / 2.0);
            let l = st.edge[ei].label.as_mut().expect("checked above");
            l.pos = pos;
            l.set = true;
            if height > stepy {
                dy += height - stepy;
            }
        }
        clip_and_install(ctx, g, st, sp, gi, ei, st.edge[ei].head, &points)?;
    }
    Ok(())
}

/// `selfTop` (splines.c:877-982).
#[allow(clippy::too_many_arguments)]
fn self_top(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    sp: &SplineInfoTbl,
    gi: GraphIx,
    edges: &[EdgeIx],
    sizex: f64,
    stepy: f64,
) -> Result<(), LayoutFailure> {
    let e0 = edges[0];
    let n = st.edge[e0].tail;
    let stepx = (sizex / 2.0 / edges.len() as f64).max(2.0);
    let np = st.node[n].coord;
    let mut tp = st.edge[e0].tail_port.p;
    tp.0 += np.0;
    tp.1 += np.1;
    let mut hp = st.edge[e0].head_port.p;
    hp.0 += np.0;
    hp.1 += np.1;
    let sgn = if tp.0 >= hp.0 { 1.0 } else { -1.0 };
    let mut dy = st.node[n].ht / 2.0;
    let mut dx = 0.0f64;
    let point_pair = convert_sides_to_points(st.edge[e0].tail_port.side, st.edge[e0].head_port.side);
    match point_pair {
        15 => dx = sgn * (st.node[n].rw - (hp.0 - np.0) + stepx),
        38 => dx = sgn * (st.node[n].lw - (np.0 - hp.0) + stepx),
        41 | 48 => dx = sgn * (st.node[n].rw - (tp.0 - np.0) + stepx),
        14 | 37 | 47 | 51 | 57 | 58 => {
            dx = sgn * ((st.node[n].lw - (np.0 - tp.0) + (st.node[n].rw - (hp.0 - np.0))) / 3.0)
        }
        73 => dx = sgn * (st.node[n].lw - (np.0 - tp.0) + stepx),
        83 => dx = sgn * (st.node[n].lw - (np.0 - tp.0)),
        84 => {
            dx = sgn
                * ((st.node[n].lw - (np.0 - tp.0) + (st.node[n].rw - (hp.0 - np.0))) / 2.0
                    + stepx)
        }
        74 | 75 | 85 => {
            dx = sgn
                * ((st.node[n].lw - (np.0 - tp.0) + (st.node[n].rw - (hp.0 - np.0))) / 2.0
                    + 2.0 * stepx)
        }
        _ => {}
    }
    let mut ty = dy.min(3.0 * (np.1 + dy - tp.1));
    let mut hy = dy.min(3.0 * (np.1 + dy - hp.1));
    for &ei in edges {
        dy += stepy;
        ty += stepy;
        hy += stepy;
        dx += sgn * stepx;
        let points = [
            tp,
            (tp.0 + dx, tp.1 + ty / 3.0),
            (tp.0 + dx, np.1 + dy),
            ((tp.0 + hp.0) / 2.0, np.1 + dy),
            (hp.0 - dx, np.1 + dy),
            (hp.0 - dx, hp.1 + hy / 3.0),
            hp,
        ];
        if let Some(label) = st.edge[ei].label.as_ref() {
            let height = if st.graph(DOT_ROOT).flip() {
                label.dimen.0
            } else {
                label.dimen.1
            };
            let pos = (np.0, np.1 + dy + height / 2.0);
            let l = st.edge[ei].label.as_mut().expect("checked above");
            l.pos = pos;
            l.set = true;
            if height > stepy {
                dy += height - stepy;
            }
        }
        clip_and_install(ctx, g, st, sp, gi, ei, st.edge[ei].head, &points)?;
    }
    Ok(())
}

/// `selfRight` (splines.c:984-1053).
#[allow(clippy::too_many_arguments)]
fn self_right(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    sp: &SplineInfoTbl,
    gi: GraphIx,
    edges: &[EdgeIx],
    stepx: f64,
    sizey: f64,
) -> Result<(), LayoutFailure> {
    let e0 = edges[0];
    let n = st.edge[e0].tail;
    let stepy = (sizey / 2.0 / edges.len() as f64).max(2.0);
    let np = st.node[n].coord;
    let mut tp = st.edge[e0].tail_port.p;
    tp.0 += np.0;
    tp.1 += np.1;
    let mut hp = st.edge[e0].head_port.p;
    hp.0 += np.0;
    hp.1 += np.1;
    let mut sgn = if tp.1 >= hp.1 { 1.0 } else { -1.0 };
    let mut dx = st.node[n].rw;
    let mut dy = 0.0f64;
    let point_pair = convert_sides_to_points(st.edge[e0].tail_port.side, st.edge[e0].head_port.side);
    if (point_pair == 32 || point_pair == 65) && tp.1 == hp.1 {
        sgn = -sgn;
    }
    let mut tx = dx.min(3.0 * (np.0 + dx - tp.0));
    let mut hx = dx.min(3.0 * (np.0 + dx - hp.0));
    for &ei in edges {
        dx += stepx;
        tx += stepx;
        hx += stepx;
        dy += sgn * stepy;
        let points = [
            tp,
            (tp.0 + tx / 3.0, tp.1 + dy),
            (np.0 + dx, tp.1 + dy),
            (np.0 + dx, (tp.1 + hp.1) / 2.0),
            (np.0 + dx, hp.1 - dy),
            (hp.0 + hx / 3.0, hp.1 - dy),
            hp,
        ];
        if let Some(label) = st.edge[ei].label.as_ref() {
            let width = if st.graph(DOT_ROOT).flip() {
                label.dimen.1
            } else {
                label.dimen.0
            };
            let pos = (np.0 + dx + width / 2.0, np.1);
            let l = st.edge[ei].label.as_mut().expect("checked above");
            l.pos = pos;
            l.set = true;
            if width > stepx {
                dx += width - stepx;
            }
        }
        clip_and_install(ctx, g, st, sp, gi, ei, st.edge[ei].head, &points)?;
    }
    Ok(())
}

/// `selfLeft` (splines.c:1055-1128).
#[allow(clippy::too_many_arguments)]
fn self_left(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    sp: &SplineInfoTbl,
    gi: GraphIx,
    edges: &[EdgeIx],
    stepx: f64,
    sizey: f64,
) -> Result<(), LayoutFailure> {
    let e0 = edges[0];
    let n = st.edge[e0].tail;
    let stepy = (sizey / 2.0 / edges.len() as f64).max(2.0);
    let np = st.node[n].coord;
    let mut tp = st.edge[e0].tail_port.p;
    tp.0 += np.0;
    tp.1 += np.1;
    let mut hp = st.edge[e0].head_port.p;
    hp.0 += np.0;
    hp.1 += np.1;
    let mut sgn = if tp.1 >= hp.1 { 1.0 } else { -1.0 };
    let mut dx = st.node[n].lw;
    let mut dy = 0.0f64;
    let point_pair = convert_sides_to_points(st.edge[e0].tail_port.side, st.edge[e0].head_port.side);
    if (point_pair == 12 || point_pair == 67) && tp.1 == hp.1 {
        sgn = -sgn;
    }
    let mut tx = dx.min(3.0 * (tp.0 + dx - np.0));
    let mut hx = dx.min(3.0 * (hp.0 + dx - np.0));
    for &ei in edges {
        dx += stepx;
        tx += stepx;
        hx += stepx;
        dy += sgn * stepy;
        let points = [
            tp,
            (tp.0 - tx / 3.0, tp.1 + dy),
            (np.0 - dx, tp.1 + dy),
            (np.0 - dx, (tp.1 + hp.1) / 2.0),
            (np.0 - dx, hp.1 - dy),
            (hp.0 - hx / 3.0, hp.1 - dy),
            hp,
        ];
        if let Some(label) = st.edge[ei].label.as_ref() {
            let width = if st.graph(DOT_ROOT).flip() {
                label.dimen.1
            } else {
                label.dimen.0
            };
            let pos = (np.0 - dx - width / 2.0, np.1);
            let l = st.edge[ei].label.as_mut().expect("checked above");
            l.pos = pos;
            l.set = true;
            if width > stepx {
                dx += width - stepx;
            }
        }
        clip_and_install(ctx, g, st, sp, gi, ei, st.edge[ei].head, &points)?;
    }
    Ok(())
}

/// `addLabelBB` (utils.c:569-597) — grow the box by the placed label.
fn add_label_bb(bb: &mut (Pt, Pt), lp: &Label, flipxy: bool) {
    let p = lp.pos;
    let (width, height) = if flipxy {
        (lp.dimen.1, lp.dimen.0)
    } else {
        (lp.dimen.0, lp.dimen.1)
    };
    let min = p.0 - width / 2.0;
    let max = p.0 + width / 2.0;
    if min < bb.0.0 {
        bb.0.0 = min;
    }
    if max > bb.1.0 {
        bb.1.0 = max;
    }
    let min = p.1 - height / 2.0;
    let max = p.1 + height / 2.0;
    if min < bb.0.1 {
        bb.0.1 = min;
    }
    if max > bb.1.1 {
        bb.1.1 = max;
    }
}

/// `updateBB` (utils.c:624-628) — reset the graph's bounding box to include
/// the given label's extent (bridge constraint iii: the label argument C
/// passes participates).
fn update_bb(st: &mut DotState, gi: GraphIx, lp: &Label) {
    let flip = st.graph(gi).flip();
    let mut bb = st.graph(gi).bb;
    add_label_bb(&mut bb, lp, flip);
    st.graph_mut(gi).bb = bb;
}

/// `simpleSplineRoute` (routespl.c:174) — the flat-label detour router.
fn simple_spline_route(
    ctx: &mut LayoutCtx,
    tp: Pt,
    hp: Pt,
    poly: &[Pt],
    pline: bool,
) -> Vec<Pt> {
    crate::layout::support::routespl::simple_spline_route(ctx, tp, hp, poly, pline)
}

// -- splines.c pieces hosted here (T3-R1 precedent; module docs) --------------

/// `new_spline` (splines.c:212-228) — create and attach a fresh Bézier of
/// `sz` control points to the edge's original.
fn new_spline(st: &mut DotState, e: EdgeIx, sz: usize) -> &mut crate::cgraph::model::Bezier {
    let mut e = e;
    while st.edge[e].to_orig.is_some() && st.edge[e].edge_type != NORMAL {
        e = st.edge[e].to_orig.expect("to_orig checked");
    }
    if st.edge[e].spl.is_none() {
        st.edge[e].spl = Some(Splines::default());
    }
    let spl = st.edge[e].spl.as_mut().expect("just set");
    spl.list.push(crate::cgraph::model::Bezier {
        list: vec![(0.0, 0.0); sz],
        sflag: 0,
        eflag: 0,
        sp: (0.0, 0.0),
        ep: (0.0, 0.0),
    });
    spl.list.last_mut().expect("just pushed")
}

/// `getsplinepoints` (splines.c:1361-1372) — the NULL test over an edge's
/// installed splines, with C's `agerrorf` record on the NULL arm.  (The
/// dotsplines.c callers only test NULL — `postproc.c`'s spline consumers
/// are the T7a emit surface.)
fn getsplinepoints(ctx: &mut LayoutCtx, st: &mut DotState, g: &Graph, e: EdgeIx) -> bool {
    let mut le = e;
    let mut spl = st.edge[le].spl.clone();
    while spl.is_none() && st.edge[le].edge_type != NORMAL {
        match st.edge[le].to_orig {
            Some(o) => {
                le = o;
                spl = st.edge[le].spl.clone();
            }
            None => break,
        }
    }
    if spl.is_none() {
        let name = |v: VNodeId| -> String {
            if v < st.n_real_nodes {
                g.node(v).name.clone()
            } else {
                "(null)".to_string()
            }
        };
        ctx.diagnostics.record(
            DiagLevel::Err,
            format!(
                "getsplinepoints: no spline points available for edge ({},{})\n",
                name(st.edge[e].tail),
                name(st.edge[e].head)
            ),
        );
        return false;
    }
    true
}

// -- makeSimpleFlat / makeSimpleFlatLabels (dotsplines.c:951-1117) ------------

/// `edgelblcmpfn` (dotsplines.c:914-942) — label presence, wider label,
/// higher label.  Ties (equal dimens) are reachable; the stable sort keeps
/// C's qsort order (the ns.rs mergesort note).
fn edgelblcmpfn(st: &DotState, e0: EdgeIx, e1: EdgeIx) -> Ordering {
    match (&st.edge[e0].label, &st.edge[e1].label) {
        (Some(l0), Some(l1)) => {
            let (sz0, sz1) = (l0.dimen, l1.dimen);
            if sz0.0 > sz1.0 {
                return Ordering::Less;
            }
            if sz0.0 < sz1.0 {
                return Ordering::Greater;
            }
            if sz0.1 > sz1.1 {
                return Ordering::Less;
            }
            if sz0.1 < sz1.1 {
                return Ordering::Greater;
            }
            Ordering::Equal
        }
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

/// `makeSimpleFlatLabels` (dotsplines.c:951-1080) — the second-simplest
/// adjacent-flat case: labels stacked alternately below/above the direct
/// line, each routed around the ones before it.
#[allow(clippy::too_many_arguments)]
fn make_simple_flat_labels(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    sp: &SplineInfoTbl,
    gi: GraphIx,
    tn: VNodeId,
    hn: VNodeId,
    edges: &[EdgeIx],
    et: u16,
    n_lbls: usize,
) -> Result<(), LayoutFailure> {
    let e = edges[0];
    let mut points = [(0.0, 0.0); 10];
    let mut lminx = 0.0f64;
    let mut lmaxx = 0.0f64;

    let mut earray: Vec<EdgeIx> = edges.to_vec();
    earray.sort_by(|&a, &b| edgelblcmpfn(st, a, b));

    let tp = (
        st.node[tn].coord.0 + st.edge[e].tail_port.p.0,
        st.node[tn].coord.1 + st.edge[e].tail_port.p.1,
    );
    let hp = (
        st.node[hn].coord.0 + st.edge[e].head_port.p.0,
        st.node[hn].coord.1 + st.edge[e].head_port.p.1,
    );

    let leftend = tp.0 + st.node[tn].rw;
    let rightend = hp.0 - st.node[hn].lw;
    let ctrx = (leftend + rightend) / 2.0;

    // do first edge (dotsplines.c:976-990)
    let e0 = earray[0];
    points[0] = tp;
    points[1] = tp;
    points[2] = hp;
    points[3] = hp;
    clip_and_install(ctx, g, st, sp, gi, e0, st.edge[e0].head, &points[..4])?;
    {
        // `ED_label(e0)` — the flat_rev alias's shared record when e0 is a
        // reversal virtual ([`DotState::label_owner`])
        let owner = st.label_owner(e0);
        let label = st.edge[owner]
            .label
            .as_mut()
            .expect("makeSimpleFlatLabels: labeled edges only");
        label.pos = (ctrx, tp.1 + (label.dimen.1 + LBL_SPACE) / 2.0);
        label.set = true;
    }
    let lbl0 = st.edge[e0]
        .label
        .as_ref()
        .expect("makeSimpleFlatLabels: labeled edges only")
        .dimen;
    let mut miny = tp.1 + LBL_SPACE / 2.0;
    let mut maxy = miny + lbl0.1;
    let uminx = ctrx - lbl0.0 / 2.0;
    let umaxx = ctrx + lbl0.0 / 2.0;

    let mut i = 1usize;
    while i < n_lbls {
        let e = earray[i];
        let dimen = st.edge[e]
            .label
            .as_ref()
            .expect("makeSimpleFlatLabels: labeled edges only")
            .dimen;
        let ctry;
        if i % 2 == 1 {
            // down
            if i == 1 {
                lminx = ctrx - dimen.0 / 2.0;
                lmaxx = ctrx + dimen.0 / 2.0;
            }
            miny -= LBL_SPACE + dimen.1;
            points[0] = tp;
            points[1] = (tp.0, miny - LBL_SPACE);
            points[2] = (hp.0, points[1].1);
            points[3] = hp;
            points[4] = (lmaxx, hp.1);
            points[5] = (lmaxx, miny);
            points[6] = (lminx, miny);
            points[7] = (lminx, tp.1);
            ctry = miny + dimen.1 / 2.0;
        } else {
            // up
            points[0] = tp;
            points[1] = (uminx, tp.1);
            points[2] = (uminx, maxy);
            points[3] = (umaxx, maxy);
            points[4] = (umaxx, hp.1);
            points[5] = hp;
            points[6] = (hp.0, maxy + LBL_SPACE);
            points[7] = (tp.0, maxy + LBL_SPACE);
            ctry = maxy + dimen.1 / 2.0 + LBL_SPACE;
            maxy += dimen.1 + LBL_SPACE;
        }
        let ps = simple_spline_route(ctx, tp, hp, &points[..8], et == EDGETYPE_PLINE);
        if ps.is_empty() {
            return Ok(());
        }
        {
            let owner = st.label_owner(e);
            let label = st.edge[owner]
                .label
                .as_mut()
                .expect("makeSimpleFlatLabels: labeled edges only");
            label.pos = (ctrx, ctry);
            label.set = true;
        }
        clip_and_install(ctx, g, st, sp, gi, e, st.edge[e].head, &ps)?;
        i += 1;
    }

    // edges with no labels (dotsplines.c:1039-1077)
    while i < edges.len() {
        let e = earray[i];
        if i % 2 == 1 {
            // down
            if i == 1 {
                lminx = (2.0 * leftend + rightend) / 3.0;
                lmaxx = (leftend + 2.0 * rightend) / 3.0;
            }
            miny -= LBL_SPACE;
            points[0] = tp;
            points[1] = (tp.0, miny - LBL_SPACE);
            points[2] = (hp.0, points[1].1);
            points[3] = hp;
            points[4] = (lmaxx, hp.1);
            points[5] = (lmaxx, miny);
            points[6] = (lminx, miny);
            points[7] = (lminx, tp.1);
        } else {
            // up
            points[0] = tp;
            points[1] = (uminx, tp.1);
            points[2] = (uminx, maxy);
            points[3] = (umaxx, maxy);
            points[4] = (umaxx, hp.1);
            points[5] = hp;
            points[6] = (hp.0, maxy + LBL_SPACE);
            points[7] = (tp.0, maxy + LBL_SPACE);
            maxy += LBL_SPACE;
        }
        let ps = simple_spline_route(ctx, tp, hp, &points[..8], et == EDGETYPE_PLINE);
        if ps.is_empty() {
            return Ok(());
        }
        clip_and_install(ctx, g, st, sp, gi, e, st.edge[e].head, &ps)?;
        i += 1;
    }
    Ok(())
}

/// `makeSimpleFlat` (dotsplines.c:1082-1117) — the no-labels, no-ports
/// spindle between adjacent nodes.
fn make_simple_flat(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    sp: &SplineInfoTbl,
    gi: GraphIx,
    tn: VNodeId,
    hn: VNodeId,
    edges: &[EdgeIx],
    et: u16,
) -> Result<(), LayoutFailure> {
    let e = edges[0];
    let mut points = [(0.0, 0.0); 10];

    let tp = (
        st.node[tn].coord.0 + st.edge[e].tail_port.p.0,
        st.node[tn].coord.1 + st.edge[e].tail_port.p.1,
    );
    let hp = (
        st.node[hn].coord.0 + st.edge[e].head_port.p.0,
        st.node[hn].coord.1 + st.edge[e].head_port.p.1,
    );

    let stepy = if edges.len() > 1 {
        st.node[tn].ht / (edges.len() - 1) as f64
    } else {
        0.0
    };
    let mut dy = tp.1 - if edges.len() > 1 { st.node[tn].ht / 2.0 } else { 0.0 };

    for &e in edges {
        let mut pointn = 0usize;
        if et == EDGETYPE_SPLINE || et == EDGETYPE_LINE {
            points[pointn] = tp;
            pointn += 1;
            points[pointn] = ((2.0 * tp.0 + hp.0) / 3.0, dy);
            pointn += 1;
            points[pointn] = ((2.0 * hp.0 + tp.0) / 3.0, dy);
            pointn += 1;
            points[pointn] = hp;
            pointn += 1;
        } else {
            // EDGETYPE_PLINE
            points[pointn] = tp;
            pointn += 1;
            points[pointn] = tp;
            pointn += 1;
            let mid1 = (2.0 * tp.0 + hp.0) / 3.0;
            let dyv = (mid1, dy);
            points[pointn] = dyv;
            pointn += 1;
            points[pointn] = dyv;
            pointn += 1;
            points[pointn] = dyv;
            pointn += 1;
            let mid2 = (2.0 * hp.0 + tp.0) / 3.0;
            let dyv2 = (mid2, dy);
            points[pointn] = dyv2;
            pointn += 1;
            points[pointn] = dyv2;
            pointn += 1;
            points[pointn] = dyv2;
            pointn += 1;
            points[pointn] = hp;
            pointn += 1;
            points[pointn] = hp;
            pointn += 1;
        }
        dy += stepy;
        clip_and_install(ctx, g, st, sp, gi, e, st.edge[e].head, &points[..pointn])?;
    }
    Ok(())
}

// -- make_flat_adj_edges (dotsplines.c:1129-1288) -----------------------------

/// `make_flat_adj_edges` (dotsplines.c:1129-1288) — all flat edges between
/// two ADJACENT nodes.  The record-shape warning and the no-port branches
/// are ported; the aux-graph rerun (cloneGraph → the recursive dot pipeline
/// → dotneato_postprocess, dotsplines.c:1175-1287) is the P24 boundary —
/// its `dotneato_postprocess` (postproc.c) is unported (module docs).
fn make_flat_adj_edges(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    sp: &SplineInfoTbl,
    gi: GraphIx,
    edges: &[EdgeIx],
    e0: EdgeIx,
    et: u16,
) -> Result<i32, LayoutFailure> {
    let tn = st.edge[e0].tail;
    let hn = st.edge[e0].head;
    let shape_of = |v: VNodeId| -> Option<String> {
        if v < st.n_real_nodes {
            // dotsplines.c:1144 `shapeOf(tn)` tests the RESOLVED per-node
            // shape (shapes.c:1908); record/Mrecord share record_fns
            // (shapes.c:356), so the resolved-shape-name test is exact.
            // The per-node reader (sameport.rs pattern), NOT the
            // graph-level declared default.
            Some(
                crate::common::shape::text::late_nnstring_node(g, v, "shape", "ellipse")
                    .to_string(),
            )
        } else {
            None // virtual nodes carry no shape (SH_NONE)
        }
    };
    let tn_shape = shape_of(tn);
    let hn_shape = shape_of(hn);
    if tn_shape.as_deref() == Some("record")
        || tn_shape.as_deref() == Some("Mrecord")
        || hn_shape.as_deref() == Some("record")
        || hn_shape.as_deref() == Some("Mrecord")
    {
        // dotsplines.c:1145-1151 — the one-shot warning
        if !st.flat_record_warned {
            st.flat_record_warned = true;
            ctx.diagnostics.record(
                DiagLevel::Warn,
                "flat edge between adjacent nodes one of which has a record shape - replace records with HTML-like labels\n",
            );
            let arrow = if g.kind == crate::cgraph::model::GraphKind::Digraph {
                "->"
            } else {
                "--"
            };
            let name = |v: VNodeId| -> String {
                if v < st.n_real_nodes {
                    g.node(v).name.clone()
                } else {
                    "(null)".to_string()
                }
            };
            ctx.diagnostics.record_prev(&format!(
                "  Edge {} {} {}\n",
                name(tn),
                arrow,
                name(hn)
            ));
        }
        return Ok(0);
    }
    let mut labels = 0usize;
    let mut ports = false;
    for &e in edges {
        if st.edge[e].label.is_some() {
            labels += 1;
        }
        if st.edge[e].tail_port.defined || st.edge[e].head_port.defined {
            ports = true;
        }
    }

    if !ports {
        // flat edges without ports and labels can go straight left to right
        if labels == 0 {
            make_simple_flat(ctx, g, st, sp, gi, tn, hn, edges, et)?;
        } else {
            // flat edges without ports but with labels take more work
            make_simple_flat_labels(ctx, g, st, sp, gi, tn, hn, edges, et, labels)?;
        }
        return Ok(0);
    }

    // dotsplines.c:1175-1287 — the aux-graph rerun (T7a port).
    make_flat_adj_edges_aux(ctx, g, st, gi, edges, tn, hn, et)
}

/// C's `transformf` (dotsplines.c:900-907) — rotate the aux frame back and
/// translate.
fn transformf(p: Pt, del: Pt, flip: bool) -> Pt {
    if flip {
        let i = p.0;
        let p = (p.1, -i);
        return (p.0 + del.0, p.1 + del.1);
    }
    (p.0 + del.0, p.1 + del.1)
}

/// `cloneGraph` (dotsplines.c:780-825): a fresh model graph carrying the
/// root's attribute declarations with their defaults, plus the graph-own
/// `rank` and the edge `headport`/`tailport` declarations cloneGraph adds.
/// C's `setState` (dotsplines.c:692-772) then repoints the global `N_*`/`E_*`
/// symbols at the aux copies and NULLs a list of them — the port's phases
/// read attributes per model, so the aux model's *declaration set* carries
/// the same facts: the symbols C nulls are simply not declared here
/// (`E_constr`, `E_minlen`, `E_headlabel`/`E_taillabel`/`E_xlabel`,
/// `N_style`, `N_group`, `N_showboxes`, `N_fontcolor`, and C's own
/// misspelled `"label_float"` lookup at dotsplines.c:733), which makes every
/// `late_*` read take its default, exactly as C's NULL sym does.
fn clone_graph_model(g: &Graph) -> Graph {
    let _ = g;
    let mut auxg = Graph::new(g.kind, "auxg", false);
    // cloneGraph's copies (dotsplines.c:801-815): the root-declared attr
    // set.  The port's `late_*` readers only probe names, so declaring C's
    // aux set with defaults reproduces the aux sym state.
    //
    // DELIBERATE DEVIATION (T7a-2, recorded): C's cloneGraph walks
    // `agnxtattr(root, …)` — the ROOT's declaration set at aux-build time,
    // whatever the run declared — while this constructor declares a FIXED
    // set (the constants below).  A root attribute outside the fixed set is
    // therefore undeclared on the aux graph where C would copy it.  The
    // delta is self-consistent (every aux `late_*` read takes its default
    // on both sides for the names C nulls via `setState`, and the aux run
    // never writes those names) and corpus-unreachable (the aux rerun
    // itself sits behind the make_flat_adj_edges P24 boundary); a wider
    // corpus that reaches the aux path should revisit this against
    // dotsplines.c:801-815 before trusting the bytes.
    for name in NODE_AUX_DECLS {
        auxg.declare_attr(&[], AttrCat::Node, name);
    }
    for name in EDGE_AUX_DECLS {
        auxg.declare_attr(&[], AttrCat::Edge, name);
    }
    // cloneGraph's tail (dotsplines.c:817-820) + setState's
    // find-or-declare tail (dotsplines.c:715-723)
    for name in [
        "dir", "samehead", "sametail", "weight", "fontname", "fontsize", "headclip",
        "tailclip", "label", "labelfontname", "labelfontsize", "headport", "tailport",
    ] {
        auxg.declare_attr(&[], AttrCat::Edge, name);
    }
    for name in [
        "height", "width", "shape", "fontsize", "fontname", "label", "ordering", "sides",
        "peripheries", "skew", "orientation", "distortion", "fixed",
    ] {
        auxg.declare_attr(&[], AttrCat::Node, name);
    }
    // agattr_text(auxg, AGRAPH, "rank", "") (dotsplines.c:788)
    auxg.declare_attr(&[], AttrCat::Graph, "rank");
    auxg
}

/// The node-kind attribute declarations C's aux graph carries
/// (dotsplines.c:801-807's root copies ∩ setState's finds, dotsplines.c:746-768).
const NODE_AUX_DECLS: &[&str] = &[
    "shape", "label", "height", "width", "fontsize", "fontname", "ordering",
    "sides", "peripheries", "skew", "orientation", "distortion", "fixed",
];

/// The edge-kind twin (dotsplines.c:810-820 ∩ :715-744).
const EDGE_AUX_DECLS: &[&str] = &[
    "dir", "samehead", "sametail", "weight", "minlen", "fontsize", "fontname",
    "fontcolor", "headclip", "tailclip", "label", "labelfontcolor",
    "labelfontname", "labelfontsize", "headport", "tailport", "penwidth",
];

/// `cloneNode` (dotsplines.c:877-889): agnode + agcopyattr — the original's
/// attribute VALUES; a record label wraps in `{...}` so its shape lays out
/// unrotated in the aux frame.
fn clone_node_model(
    auxg: &mut Graph,
    g: &Graph,
    v: VNodeId,
    subg: Option<&[usize]>,
) -> crate::cgraph::model::NodeId {
    let name = g.node(v).name.clone();
    let path = subg.unwrap_or(&[]).to_vec();
    let id = auxg.add_node(&path, &name);
    // agcopyattr: every value the original holds
    for name in NODE_AUX_DECLS {
        if let Some(val) = g.node_attr(v, name) {
            auxg.set_node_attr(id, name, val);
        }
    }
    if let Some(t) = st_node_record_label(g, v) {
        // shapes.c:881-886 — `agxbprint(&buf, "{%s}", ND_label(orign)->text)`
        auxg.set_node_attr(id, "label", &format!("{{{}}}", t.text));
    }
    id
}

/// The node's record-shape label text, when its shape binds record/Mrecord
/// (C's `shapeOf(orign) == SH_RECORD`).
fn st_node_record_label(
    g: &Graph,
    v: VNodeId,
) -> Option<crate::common::shape::text::TextLabel> {
    let shape_name =
        crate::common::shape::text::late_nnstring_node(g, v, "shape", "ellipse");
    if crate::common::shape::bind_shape(&shape_name).is_none() {
        // record/Mrecord: make_label kept the raw text
        let raw = g.node_attr(v, "label").unwrap_or("");
        return Some(crate::common::shape::text::TextLabel {
            text: raw.to_string(),
            ..crate::common::shape::text::TextLabel::default()
        });
    }
    None
}

/// `make_flat_adj_edges`'s tail (dotsplines.c:1175-1287) — the aux-graph
/// rerun: clone the flat-edge pair into a fresh model graph, run the whole
/// dot pipeline on it in a 90°-rotated frame, and transform the routed
/// splines back onto the original edges.
#[allow(clippy::too_many_arguments)]
fn make_flat_adj_edges_aux(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    gi: GraphIx,
    edges: &[EdgeIx],
    tn: VNodeId,
    hn: VNodeId,
    et: u16,
) -> Result<i32, LayoutFailure> {
    let mut auxg = clone_graph_model(g);
    // subg = agsubg(auxg, "xxx", 1); agset(subg, "rank", "source")
    // (dotsplines.c:1177-1179)
    let xxx = auxg.open_subgraph(&[], Some("xxx"));
    auxg.set_attr(&[xxx], AttrCat::Graph, "rank", "source");

    // GD_drawing(auxg) (dotsplines.c:789-799): quantum/dpi copied,
    // rankdir TB when flipped else LR, nodesep/ranksep copied
    let mut auxst = DotState::new();
    auxst.graphs.push(state::GraphInfo::default());
    auxst.graph_mut(0).drawing.quantum = st.graph(gi).drawing.quantum;
    auxst.graph_mut(0).drawing.dpi = st.graph(gi).drawing.dpi;
    let flip = st.graph(DOT_ROOT).flip();
    // SET_RANKDIR(auxg, flip ? RANKDIR_TB : RANKDIR_LR) (dotsplines.c:794-797):
    // the aux run inverts the rotation so the flat pair lays out along the
    // original's x axis.  RANKDIR_TB is 0, not 2 (const.h:181-184).
    auxst.graph_mut(0).rankdir = if flip { 0 } else { 1 };
    auxst.graph_mut(0).nodesep = st.graph(gi).nodesep;
    auxst.graph_mut(0).ranksep = st.graph(gi).ranksep;
    // setEdgeType(auxg, et) (dotsplines.c:1207)
    auxst.graph_mut(0).flags |= et;

    // rightx/leftx capture BEFORE the flip swap (dotsplines.c:1180-1184)
    let rightx = st.node[hn].coord.0;
    let leftx = st.node[tn].coord.0;
    let (mut itn, mut ihn) = (tn, hn);
    if flip {
        std::mem::swap(&mut itn, &mut ihn);
    }
    let auxt = clone_node_model(&mut auxg, g, itn, Some(&[xxx]));
    let auxh = clone_node_model(&mut auxg, g, ihn, None);

    // the flat edges become aux edges (dotsplines.c:1187-1200); the
    // hvye pseudo-edge is the first portless one
    let mut hvye_model: Option<usize> = None;
    let mut aux_of_orig: Vec<(EdgeIx, usize)> = Vec::new();
    for &e in edges {
        let mut orig = e;
        while st.edge[orig].to_orig.is_some() && st.edge[orig].edge_type != NORMAL {
            orig = st.edge[orig].to_orig.expect("to_orig checked");
        }
        let (u, v) = if st.edge[orig].tail == itn {
            (auxt, auxh)
        } else {
            (auxh, auxt)
        };
        // cloneEdge: agedge + agcopyattr
        let slot = auxg.add_edge(&[], u, v, None);
        let auxe = match slot {
            crate::cgraph::model::EdgeSlot::New(i) | crate::cgraph::model::EdgeSlot::Existing(i) => i,
            crate::cgraph::model::EdgeSlot::Refused => unreachable!("auxg is not strict"),
        };
        for name in EDGE_AUX_DECLS {
            if let Some(val) = g.edges[orig].attrs.get(name) {
                auxg.set_edge_attr(&[], auxe, name, val);
            }
        }
        if hvye_model.is_none()
            && !st.edge[orig].tail_port.defined
            && !st.edge[orig].head_port.defined
        {
            hvye_model = Some(auxe);
        }
        aux_of_orig.push((orig, auxe));
    }
    let hvye = match hvye_model {
        Some(e) => e,
        None => {
            // agedge(auxg, auxt, auxh, NULL, 1) (dotsplines.c:1202)
            let slot = auxg.add_edge(&[], auxt, auxh, None);
            match slot {
                crate::cgraph::model::EdgeSlot::New(i) | crate::cgraph::model::EdgeSlot::Existing(i) => i,
                crate::cgraph::model::EdgeSlot::Refused => unreachable!("auxg is not strict"),
            }
        }
    };
    // agxset(hvye, E_weight, "10000") (dotsplines.c:1204)
    auxg.set_edge_attr(&[], hvye, "weight", "10000");

    // dot_init_node_edge(auxg) (dotsplines.c:1208) — the arena build
    super::dotinit::dot_init_node_edge(&mut auxg, &mut auxst, &mut Default::default());

    // the recursive pipeline (dotsplines.c:1210-1220)
    super::rank::dot_rank(ctx, &mut auxg, &mut auxst)?;
    super::mincross::dot_mincross(ctx, &mut auxg, &mut auxst)?;
    let rc = super::position::dot_position(ctx, &mut auxg, &mut auxst)?;
    if rc != 0 {
        return Err(LayoutFailure::Aborted {
            message: std::borrow::Cow::Borrowed("dot_position failed\n"),
            anchor: "dotsplines.c:1216 (aux)",
        });
    }

    // reposition (dotsplines.c:1222-1234): fold the aux drawing into the
    // original frame — the aux y axis carries the flat pair's x span
    let midx = (st.node[itn].coord.0 - st.node[itn].rw + st.node[ihn].coord.0
        + st.node[ihn].lw)
        / 2.0;
    let midy = (auxst.node[auxt].coord.0 + auxst.node[auxh].coord.0) / 2.0;
    let mut n = auxst.graph(0).nlist;
    while let Some(cur) = n {
        n = auxst.node[cur].next;
        if cur == auxt {
            auxst.node[cur].coord.1 = rightx;
            auxst.node[cur].coord.0 = midy;
        } else if cur == auxh {
            auxst.node[cur].coord.1 = leftx;
            auxst.node[cur].coord.0 = midy;
        } else {
            auxst.node[cur].coord.1 = midx;
        }
    }
    super::sameport::dot_sameports(ctx, &auxg, &mut auxst, 0)?;
    let rc = dot_splines_(ctx, &mut auxg, &mut auxst, 0, false)?;
    if rc != 0 {
        return Ok(rc);
    }
    super::postproc::dotneato_postprocess(ctx, &mut auxg, &mut auxst)?;

    // copy splines (dotsplines.c:1242-1284)
    let del: Pt = if flip {
        (
            st.node[itn].coord.0 - auxst.node[auxt].coord.1,
            st.node[itn].coord.1 + auxst.node[auxt].coord.0,
        )
    } else {
        (
            st.node[itn].coord.0 - auxst.node[auxt].coord.0,
            st.node[itn].coord.1 - auxst.node[auxt].coord.1,
        )
    };
    for &e in edges {
        let mut orig = e;
        while st.edge[orig].to_orig.is_some() && st.edge[orig].edge_type != NORMAL {
            orig = st.edge[orig].to_orig.expect("to_orig checked");
        }
        let auxe = aux_of_orig
            .iter()
            .find(|(o, _)| *o == orig)
            .map(|(_, a)| *a)
            .expect("ED_alg(e): the aux edge of the original");
        // `if ((auxe == hvye) & !ED_alg(auxe)) continue;` — hvye's own
        // pseudo-edge (no original behind it) is skipped
        if auxe == hvye && aux_of_orig.iter().all(|(_, a)| *a != hvye) {
            continue;
        }
        let Some(auxspl) = &auxst.edge[auxe].spl else {
            continue;
        };
        let auxbz = &auxspl.list[0];
        // dotsplines.c:1263-1265 — sp/ep go through transformf too, whether
        // or not the corresponding flag is set
        let (sflag, eflag) = (auxbz.sflag, auxbz.eflag);
        let sp_pt = transformf(auxbz.sp, del, flip);
        let ep_pt = transformf(auxbz.ep, del, flip);
        let aux_pts: Vec<Pt> = auxbz.list.clone();
        let n = aux_pts.len();
        // C's copy loop (dotsplines.c:1266-1278) walks the aux control
        // points THREE at a time: cp[0..2] are written to bz->list[j] (j
        // advancing per point), then cp[3] only *reads* auxbz->list[j]
        // without advancing j — the next group's cp[0] writes that slot.  So
        // the new spline's 4th point of each group comes from the aux list
        // like every other point, and the last group writes 1..=3 points
        // depending on where the loop stops.  C's cp[3] read runs one past
        // the aux array when the count is a multiple of three
        // (dotsplines.c:1276, heap garbage into update_bb_bz only); the port
        // clamps that read to the last in-bounds point.
        let mut cps: Vec<[Pt; 4]> = Vec::new();
        let mut writes: Vec<usize> = Vec::new();
        let mut j = 0usize;
        while j < n {
            let mut cp = [(0.0, 0.0); 4];
            let mut wrote = 1usize;
            cp[0] = transformf(aux_pts[j], del, flip);
            j += 1;
            if j < n {
                cp[1] = transformf(aux_pts[j], del, flip);
                wrote = 2;
                j += 1;
                if j < n {
                    cp[2] = transformf(aux_pts[j], del, flip);
                    wrote = 3;
                    j += 1;
                    cp[3] = transformf(aux_pts[j.min(n - 1)], del, flip);
                }
            }
            cps.push(cp);
            writes.push(wrote);
        }
        {
            let newspl = new_spline(st, e, n);
            newspl.sflag = sflag;
            newspl.sp = sp_pt;
            newspl.eflag = eflag;
            newspl.ep = ep_pt;
            for (i, cp) in cps.iter().enumerate() {
                let base = i * 3;
                for k in 0..writes[i] {
                    newspl.list[base + k] = cp[k];
                }
            }
        }
        for cp in &cps {
            // update_bb_bz(&GD_bb(g), cp) (dotsplines.c:1277)
            crate::common::shape::bezier::update_bb_bz(&mut st.graph_mut(gi).bb, cp);
        }
        // ED_label(e)->pos = transformf(ED_label(auxe)->pos, del, flip)
        // + updateBB (dotsplines.c:1279-1283)
        if let (Some(auxl), Some(l)) = (
            auxst.edge[auxe].label.as_ref(),
            st.edge[e].label.as_mut(),
        ) {
            l.pos = transformf(auxl.pos, del, flip);
            l.set = true;
            let lp = l.clone();
            update_bb(st, gi, &lp);
        }
    }
    // cleanupCloneGraph: the aux model and state drop here
    Ok(0)
}

// -- flat-edge box machinery (dotsplines.c:1290-1622) -------------------------

/// `makeFlatEnd` (dotsplines.c:1290-1303).
#[allow(clippy::too_many_arguments)]
fn make_flat_end(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    sp: &SplineInfoTbl,
    p: &mut Path,
    n: VNodeId,
    e: EdgeIx,
    endp: &mut PathEnd,
    is_begin: bool,
) -> Result<(), LayoutFailure> {
    let b0 = maximal_bbox(st, gi, sp, n, None, Some(e));
    endp.nb = b0;
    endp.sidemask = SIDE_TOP;
    if is_begin {
        beginpath(ctx, g, st, gi, p, e, FLATEDGE, endp, false)?;
    } else {
        endpath(ctx, g, st, gi, p, e, FLATEDGE, endp, false)?;
    }
    let mut b = b0;
    b.ur.1 = endp.boxes[endp.boxes.len() - 1].ur.1;
    b.ll.1 = endp.boxes[endp.boxes.len() - 1].ll.1;
    let b = makeregularend(b, SIDE_TOP, st.node[n].coord.1 + st.graph(gi).rank[st.node[n].rank].ht2);
    if b.ll.0 < b.ur.0 && b.ll.1 < b.ur.1 {
        endp.boxes.push(b);
    }
    Ok(())
}

/// `makeBottomFlatEnd` (dotsplines.c:1305-1319).
#[allow(clippy::too_many_arguments)]
fn make_bottom_flat_end(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    sp: &SplineInfoTbl,
    p: &mut Path,
    n: VNodeId,
    e: EdgeIx,
    endp: &mut PathEnd,
    is_begin: bool,
) -> Result<(), LayoutFailure> {
    let b0 = maximal_bbox(st, gi, sp, n, None, Some(e));
    endp.nb = b0;
    endp.sidemask = SIDE_BOTTOM;
    if is_begin {
        beginpath(ctx, g, st, gi, p, e, FLATEDGE, endp, false)?;
    } else {
        endpath(ctx, g, st, gi, p, e, FLATEDGE, endp, false)?;
    }
    let mut b = b0;
    b.ur.1 = endp.boxes[endp.boxes.len() - 1].ur.1;
    b.ll.1 = endp.boxes[endp.boxes.len() - 1].ll.1;
    let b = makeregularend(b, SIDE_BOTTOM, st.node[n].coord.1 - st.graph(gi).rank[st.node[n].rank].ht2);
    if b.ll.0 < b.ur.0 && b.ll.1 < b.ur.1 {
        endp.boxes.push(b);
    }
    Ok(())
}

/// `make_flat_labeled_edge` (dotsplines.c:1321-1423) — one labeled flat edge
/// between non-adjacent nodes.
#[allow(clippy::too_many_arguments)]
fn make_flat_labeled_edge(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    sp: &SplineInfoTbl,
    p: &mut Path,
    e: EdgeIx,
    et: u16,
) -> Result<(), LayoutFailure> {
    let tn = st.edge[e].tail;
    let hn = st.edge[e].head;

    // C: for (f = ED_to_virt(e); ED_to_virt(f); f = ED_to_virt(f)) — the
    // deepest virtual of the flat chain (dotsplines.c:1335); C's NULL
    // ED_to_virt(e) would deref NULL at `agtail(f)` (unreachable: a labeled
    // non-adjacent flat edge always got its chain from flat_node)
    let mut f = st.edge[e]
        .to_virt
        .expect("make_flat_labeled_edge: dotsplines.c:1335 ED_to_virt(e)");
    while let Some(tv) = st.edge[f].to_virt {
        f = tv;
    }
    let ln = st.edge[f].tail;
    let coord_ln = st.node[ln].coord;
    {
        // `ED_label(e)` — the flat_rev alias's shared record when `e` is a
        // reversal virtual ([`DotState::label_owner`])
        let owner = st.label_owner(e);
        let label = st.edge[owner]
            .label
            .as_mut()
            .expect("make_flat_labeled_edge: labeled edge");
        label.pos = coord_ln;
        label.set = true;
    }

    if et == EDGETYPE_LINE {
        let mut points = [(0.0, 0.0); 7];
        let startp = (
            st.node[tn].coord.0 + st.edge[e].tail_port.p.0,
            st.node[tn].coord.1 + st.edge[e].tail_port.p.1,
        );
        let endp = (
            st.node[hn].coord.0 + st.edge[e].head_port.p.0,
            st.node[hn].coord.1 + st.edge[e].head_port.p.1,
        );
        let label = st.edge[st.label_owner(e)]
            .label
            .as_ref()
            .expect("make_flat_labeled_edge: labeled edge");
        let mut lp = label.pos;
        lp.1 -= label.dimen.1 / 2.0;
        points[0] = startp;
        points[1] = startp;
        points[2] = lp;
        points[3] = lp;
        points[4] = lp;
        points[5] = endp;
        points[6] = endp;
        clip_and_install(ctx, g, st, sp, gi, e, st.edge[e].head, &points)?;
        return Ok(());
    }

    // lb — the label box (dotsplines.c:1356-1362)
    let mut lb = BoxF::default();
    lb.ll.0 = st.node[ln].coord.0 - st.node[ln].lw;
    lb.ur.0 = st.node[ln].coord.0 + st.node[ln].rw;
    lb.ur.1 = st.node[ln].coord.1 + st.node[ln].ht / 2.0;
    let mut ydelta = st.node[ln].coord.1 - st.graph(gi).rank[st.node[tn].rank].ht1
        - st.node[tn].coord.1
        + st.graph(gi).rank[st.node[tn].rank].ht2;
    ydelta /= 6.0;
    lb.ll.1 = lb.ur.1 - 5.0f64.max(ydelta);

    let mut tend = PathEnd::default();
    let mut hend = PathEnd::default();
    make_flat_end(ctx, g, st, gi, sp, p, tn, e, &mut tend, true)?;
    make_flat_end(ctx, g, st, gi, sp, p, hn, e, &mut hend, false)?;

    let tend_last = *tend.boxes.last().expect("makeFlatEnd filled boxes");
    let hend_last = *hend.boxes.last().expect("makeFlatEnd filled boxes");
    let boxes = [
        BoxF {
            ll: (tend_last.ll.0, tend_last.ur.1),
            ur: lb.ll,
        },
        BoxF {
            ll: (tend_last.ll.0, lb.ll.1),
            ur: (hend_last.ur.0, lb.ur.1),
        },
        BoxF {
            ll: (lb.ur.0, hend_last.ur.1),
            ur: (hend_last.ur.0, lb.ll.1),
        },
    ];

    for b in &tend.boxes {
        add_box(p, *b);
    }
    for b in &boxes {
        add_box(p, *b);
    }
    for b in hend.boxes.iter().rev() {
        add_box(p, *b);
    }

    let ps = route_splines(ctx, g, st, gi, p, et == EDGETYPE_SPLINE);
    if ps.is_empty() {
        return Ok(());
    }
    clip_and_install(ctx, g, st, sp, gi, e, st.edge[e].head, &ps)?;
    Ok(())
}

/// `make_flat_bottom_edges` (dotsplines.c:1425-1497) — flat edges whose
/// ports put the route along the bottom.
#[allow(clippy::too_many_arguments)]
fn make_flat_bottom_edges(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    sp: &SplineInfoTbl,
    p: &mut Path,
    edges: &[EdgeIx],
    e: EdgeIx,
    use_splines: bool,
) -> Result<(), LayoutFailure> {
    let tn = st.edge[e].tail;
    let hn = st.edge[e].head;
    let r = st.node[tn].rank;
    let vspace = if r < st.graph(gi).maxrank {
        // nextr = GD_rank(g) + (r + 1); the v[0] read is the unguarded-slot
        // invariant (module docs)
        let next0 = st.graph(gi).rank[r + 1].v[0];
        st.node[tn].coord.1
            - st.graph(gi).rank[r].pht1
            - (st.node[next0].coord.1 + st.graph(gi).rank[r + 1].pht2)
    } else {
        st.graph(gi).ranksep as f64
    };
    let stepx = sp.multisep / (edges.len() + 1) as f64;
    let stepy = vspace / (edges.len() + 1) as f64;

    let mut tend = PathEnd::default();
    let mut hend = PathEnd::default();
    make_bottom_flat_end(ctx, g, st, gi, sp, p, tn, e, &mut tend, true)?;
    make_bottom_flat_end(ctx, g, st, gi, sp, p, hn, e, &mut hend, false)?;

    for (i, &ei) in edges.iter().enumerate() {
        p.boxes.clear();
        let mut boxes = [BoxF::default(); 3];

        let tend_last = *tend.boxes.last().expect("makeBottomFlatEnd filled boxes");
        boxes[0].ll.0 = tend_last.ll.0;
        boxes[0].ur.1 = tend_last.ll.1;
        boxes[0].ur.0 = tend_last.ur.0 + (i + 1) as f64 * stepx;
        boxes[0].ll.1 = tend_last.ll.1 - (i + 1) as f64 * stepy;
        boxes[1].ll.0 = tend_last.ll.0;
        boxes[1].ur.1 = boxes[0].ll.1;
        boxes[1].ur.0 = hend.boxes.last().expect("makeBottomFlatEnd filled boxes").ur.0;
        boxes[1].ll.1 = boxes[1].ur.1 - stepy;
        let hend_last = *hend.boxes.last().expect("makeBottomFlatEnd filled boxes");
        boxes[2].ur.0 = hend_last.ur.0;
        boxes[2].ur.1 = hend_last.ll.1;
        boxes[2].ll.0 = hend_last.ll.0 - (i + 1) as f64 * stepx;
        boxes[2].ll.1 = boxes[1].ur.1;
        debug_assert_eq!(boxes.len(), 3, "dotsplines.c:1474 assert(boxn == 3)");

        for b in &tend.boxes {
            add_box(p, *b);
        }
        for b in &boxes {
            add_box(p, *b);
        }
        for b in hend.boxes.iter().rev() {
            add_box(p, *b);
        }

        let ps = route_splines(ctx, g, st, gi, p, use_splines);
        if ps.is_empty() {
            return Ok(());
        }
        clip_and_install(ctx, g, st, sp, gi, ei, st.edge[ei].head, &ps)?;
    }
    Ok(())
}

/// `make_flat_edge` (dotsplines.c:1509-1622).
#[allow(clippy::too_many_arguments)]
fn make_flat_edge(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    gi: GraphIx,
    sp: &mut SplineInfoTbl,
    p: &mut Path,
    edges: &[EdgeIx],
    et: u16,
) -> Result<i32, LayoutFailure> {
    // Get sample edge; normalize to go from left to right
    let mut e = edges[0];
    let mut is_adjacent = st.edge[e].adjacent;
    if st.edge[e].tree_index & BWDEDGE != 0 {
        e = make_fwd_edge(st, e);
    }
    for &ei in &edges[1..] {
        if st.edge[ei].adjacent {
            is_adjacent = true;
            break;
        }
    }
    // The lead edge might not have been marked adjacent, so check them all.
    if is_adjacent {
        return make_flat_adj_edges(ctx, g, st, sp, gi, edges, e, et);
    }
    if st.edge[e].label.is_some() {
        // edges with labels aren't multi-edges
        make_flat_labeled_edge(ctx, g, st, gi, sp, p, e, et)?;
        return Ok(0);
    }

    if et == EDGETYPE_LINE {
        make_simple_flat(ctx, g, st, sp, gi, st.edge[e].tail, st.edge[e].head, edges, et)?;
        return Ok(0);
    }

    let tside = st.edge[e].tail_port.side;
    let hside = st.edge[e].head_port.side;
    if (tside == SIDE_BOTTOM as u8 && hside != SIDE_TOP as u8)
        || (hside == SIDE_BOTTOM as u8 && tside != SIDE_TOP as u8)
    {
        make_flat_bottom_edges(ctx, g, st, gi, sp, p, edges, e, et == EDGETYPE_SPLINE)?;
        return Ok(0);
    }

    let tn = st.edge[e].tail;
    let hn = st.edge[e].head;
    let r = st.node[tn].rank;
    let vspace = if r > 0 {
        // dotsplines.c:1559-1562 — one rank further up when the root has
        // edge labels (their vnodes live there)
        let prevr = if st.root_has_labels & crate::cgraph::model::has_labels::EDGE_LABEL
            != 0
        {
            r - 2
        } else {
            r - 1
        };
        // prevr->v[0] is the unguarded-slot invariant, EXCEPT the
        // r == 1 && root-EDGE_LABEL case: `prevr = r - 2 = -1` is one slot
        // BELOW the rank array C allocated (allocate_ranks covers
        // minrank..=maxrank, mincross.c:1141-1145, and dot pins sources at
        // rank 0).  C dereferences the wild pointer there and SEGFAULTS
        // deterministically — probed on the weed-A m9 shape: reference rc
        // 139, zero stdout, empty stderr, no byte oracle exists.  The port
        // aborts loudly at the site instead of reading out of bounds
        // (RULEBOOK ledger #26/#29 class: a loud defined failure, never a
        // silently invented value).
        if prevr < st.graph(gi).minrank {
            panic!(
                "dotsplines.c:1559-1562 vspace reads GD_rank(g)[{prevr}].v[0] (r == {r} with a root EDGE_LABEL): C segfaults here, the port aborts"
            );
        }
        let prev0 = st.graph(gi).rank[prevr].v[0];
        st.node[prev0].coord.1
            - st.graph(gi).rank[prevr].ht1
            - st.node[tn].coord.1
            - st.graph(gi).rank[r].ht2
    } else {
        st.graph(gi).ranksep as f64
    };
    let stepx = sp.multisep / (edges.len() + 1) as f64;
    let stepy = vspace / (edges.len() + 1) as f64;

    let mut tend = PathEnd::default();
    let mut hend = PathEnd::default();
    make_flat_end(ctx, g, st, gi, sp, p, tn, e, &mut tend, true)?;
    make_flat_end(ctx, g, st, gi, sp, p, hn, e, &mut hend, false)?;

    for (i, &ei) in edges.iter().enumerate() {
        p.boxes.clear();
        let mut boxes = [BoxF::default(); 3];

        let tend_last = *tend.boxes.last().expect("makeFlatEnd filled boxes");
        boxes[0].ll.0 = tend_last.ll.0;
        boxes[0].ll.1 = tend_last.ur.1;
        boxes[0].ur.0 = tend_last.ur.0 + (i + 1) as f64 * stepx;
        boxes[0].ur.1 = tend_last.ur.1 + (i + 1) as f64 * stepy;
        boxes[1].ll.0 = tend_last.ll.0;
        boxes[1].ll.1 = boxes[0].ur.1;
        boxes[1].ur.0 = hend.boxes.last().expect("makeFlatEnd filled boxes").ur.0;
        boxes[1].ur.1 = boxes[1].ll.1 + stepy;
        let hend_last = *hend.boxes.last().expect("makeFlatEnd filled boxes");
        boxes[2].ur.0 = hend_last.ur.0;
        boxes[2].ll.1 = hend_last.ur.1;
        boxes[2].ll.0 = hend_last.ll.0 - (i + 1) as f64 * stepx;
        boxes[2].ur.1 = boxes[1].ll.1;
        debug_assert_eq!(boxes.len(), 3, "dotsplines.c:1598 assert(boxn == 3)");

        for b in &tend.boxes {
            add_box(p, *b);
        }
        for b in &boxes {
            add_box(p, *b);
        }
        for b in hend.boxes.iter().rev() {
            add_box(p, *b);
        }

        let ps = route_splines(ctx, g, st, gi, p, et == EDGETYPE_SPLINE);
        if ps.is_empty() {
            return Ok(0);
        }
        clip_and_install(ctx, g, st, sp, gi, ei, st.edge[ei].head, &ps)?;
    }
    Ok(0)
}

// -- regular edges (dotsplines.c:1624-1917) -----------------------------------

/// `leftOf` (dotsplines.c:1625-1627) — is p3 to the left of ray p1->p2.
fn left_of(p1: Pt, p2: Pt, p3: Pt) -> bool {
    (p1.1 - p2.1) * (p3.0 - p2.0) - (p3.1 - p2.1) * (p1.0 - p2.0) > 0.0
}

/// `makeLineEdge` (dotsplines.c:1643-1705) — create an edge as a line
/// segment; returns the point count (0 = revert to the usual code) and the
/// end node.
fn make_line_edge(
    st: &mut DotState,
    gi: GraphIx,
    fe: EdgeIx,
    points: &mut Vec<Pt>,
) -> (usize, VNodeId) {
    let mut e = fe;
    while st.edge[e].edge_type != NORMAL {
        e = st.edge[e].to_orig.expect("makeLineEdge: chain escapes");
    }
    let hn = st.edge[e].head;
    let tn = st.edge[e].tail;
    let delr = (st.node[hn].rank - st.node[tn].rank).abs();
    if delr == 1
        || (delr == 2
            && st.root_has_labels & crate::cgraph::model::has_labels::EDGE_LABEL != 0)
    {
        return (0, hn);
    }
    let (hp, startp, endp) = if st.edge[fe].tail == st.edge[e].tail {
        (
            hn,
            (
                st.node[tn].coord.0 + st.edge[e].tail_port.p.0,
                st.node[tn].coord.1 + st.edge[e].tail_port.p.1,
            ),
            (
                st.node[hn].coord.0 + st.edge[e].head_port.p.0,
                st.node[hn].coord.1 + st.edge[e].head_port.p.1,
            ),
        )
    } else {
        (
            tn,
            (
                st.node[hn].coord.0 + st.edge[e].head_port.p.0,
                st.node[hn].coord.1 + st.edge[e].head_port.p.1,
            ),
            (
                st.node[tn].coord.0 + st.edge[e].tail_port.p.0,
                st.node[tn].coord.1 + st.edge[e].tail_port.p.1,
            ),
        )
    };

    if let Some(label) = st.edge[e].label.as_ref() {
        let dimen = label.dimen;
        let (width, height) = if st.graph(gi).flip() {
            (dimen.1, dimen.0)
        } else {
            (dimen.0, dimen.1)
        };
        let mut lp = label.pos;
        if left_of(endp, startp, lp) {
            lp.0 += width / 2.0;
            lp.1 -= height / 2.0;
        } else {
            lp.0 -= width / 2.0;
            lp.1 += height / 2.0;
        }
        points.push(startp);
        points.push(startp);
        points.push(lp);
        points.push(lp);
        points.push(lp);
        points.push(endp);
        points.push(endp);
        (7, hp)
    } else {
        points.push(startp);
        points.push(startp);
        points.push(endp);
        points.push(endp);
        (4, hp)
    }
}

/// `place port labels` (dotsplines.c:445-465) — the `finish` tail both the
/// normal routing path and the ORTHO `goto finish` run.  The head loop reads
/// `ED_head_label(AGMKOUT(e))` via `agfstin` (every in-edge image of the
/// node), the tail loop `ED_tail_label(e)` via `agfstout`; each found record
/// is placed by `place_portlabel` (splines.c:1314) and grows GD_bb through
/// `updateBB` — the head side unconditionally (dotsplines.c:452-453), the tail
/// side only when the placement returned 1 (:459-460).
fn place_port_labels(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
) -> Result<(), LayoutFailure> {
    let head_or_tail = g.attr_def(&[], AttrCat::Edge, "headlabel").is_some()
        || g.attr_def(&[], AttrCat::Edge, "taillabel").is_some();
    let angle_or_dist = g.attr_def(&[], AttrCat::Edge, "labelangle").is_some()
        || g.attr_def(&[], AttrCat::Edge, "labeldistance").is_some();
    if head_or_tail && angle_or_dist {
        for n in 0..st.n_real_nodes {
            if g.attr_def(&[], AttrCat::Edge, "headlabel").is_some() {
                // for (e = agfstin(g, n); …) — in-edges by
                // (tail AGSEQ, edge AGSEQ), through the shared index
                for e in state::graph_in_edges(st, g, DOT_ROOT, n) {
                    if st.edge[e].head_label.is_some() {
                        super::postproc::place_portlabel(ctx, g, st, e, true);
                        // updateBB(g, ED_head_label(AGMKOUT(e)))
                        if let Some(l) = st.edge[e].head_label.clone() {
                            update_bb(st, gi, &l);
                        }
                    }
                }
            }
            if g.attr_def(&[], AttrCat::Edge, "taillabel").is_some() {
                for e in state::root_out_edges(st, g, n) {
                    if st.edge[e].tail_label.is_some() {
                        if super::postproc::place_portlabel(ctx, g, st, e, false) {
                            if let Some(l) = st.edge[e].tail_label.clone() {
                                update_bb(st, gi, &l);
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

/// `orthoEdges` (ortho.c:1161-1291) for the dot engine: the same router the
/// neato family drives, over the root graph's real nodes and edges, installed
/// through `clip_and_install` with `sinfo.isOrtho` set (ortho.c:1278).
fn ortho_edges(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    sp: &SplineInfoTbl,
    gi: GraphIx,
) -> Result<(), LayoutFailure> {
    // mkMaze (maze.c:466) walks `agfstnode(g)` and orthoEdges' es walk
    // (ortho.c:1245-1252) `agfstout` — both scoped to the LAYOUT graph, so a
    // packed component's maze holds only that component's nodes and the
    // gcell index of a node is its position in that walk, not its arena id.
    let members = state::members_of(st, g, gi);
    let mut node_ix = vec![usize::MAX; st.node.len()];
    let mut coords: Vec<Pt> = Vec::with_capacity(members.len());
    let mut sizes: Vec<(f64, f64)> = Vec::with_capacity(members.len());
    for &n in &members {
        node_ix[n] = coords.len();
        coords.push(st.node[n].coord);
        sizes.push((st.node[n].lw + st.node[n].rw, st.node[n].ht));
    }
    let tails: Vec<usize> = g.edges.iter().map(|e| node_ix[e.tail]).collect();
    let heads: Vec<usize> = g.edges.iter().map(|e| node_ix[e.head]).collect();
    // A non-member edge (never in `walk`) keeps a dummy point; only induced
    // edges reach the router.
    let tail_pt: Vec<Pt> = g
        .edges
        .iter()
        .enumerate()
        .map(|(i, e)| match node_ix[e.tail] {
            usize::MAX => (0.0, 0.0),
            t => (
                coords[t].0 + st.edge[i].tail_port.p.0,
                coords[t].1 + st.edge[i].tail_port.p.1,
            ),
        })
        .collect();
    let head_pt: Vec<Pt> = g
        .edges
        .iter()
        .enumerate()
        .map(|(i, e)| match node_ix[e.head] {
            usize::MAX => (0.0, 0.0),
            h => (
                coords[h].0 + st.edge[i].head_port.p.0,
                coords[h].1 + st.edge[i].head_port.p.1,
            ),
        })
        .collect();
    // the es walk (ortho.c:1245-1252): agfstnode order, then agfstout
    let mut walk: Vec<usize> = Vec::with_capacity(g.edges.len());
    for n in &members {
        for i in state::graph_out_edges(st, g, gi, *n) {
            walk.push(i);
        }
    }
    let input = crate::layout::support::ortho::OrthoInput {
        coords: &coords,
        sizes: &sizes,
        tails: &tails,
        heads: &heads,
        tail_pt: &tail_pt,
        head_pt: &head_pt,
        edges: &walk,
    };
    let Some(routes) = crate::layout::support::ortho::ortho_routes(&input) else {
        return Ok(()); // mkMaze failed: C's -1, no diagnostic
    };
    for (rte, poly) in routes.poly.iter().enumerate() {
        if let Some(ps) = poly {
            let ei = routes.edge_of[rte];
            let hn = st.edge[ei].head;
            clip_and_install_ortho(ctx, g, st, sp, gi, ei, hn, ps)?;
        }
    }
    Ok(())
}

/// `makeStraightEdges` (routespl.c:975-1048) — dot's `splines=curved` arm
/// (dotsplines.c:388-394).  The lone-edge/Concentrate branch bends the two
/// control points toward the shortest cycle's centroid; the fan spreads
/// parallel edges by `nodesep`.
#[allow(clippy::too_many_arguments)]
fn make_straight_edges(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    sp: &SplineInfoTbl,
    gi: GraphIx,
    edge_list: &[EdgeIx],
    et: u16,
) -> Result<(), LayoutFailure> {
    let e0 = edge_list[0];
    let n = st.edge[e0].tail;
    let head = st.edge[e0].head;
    // dumb[1] = dumb[0] = ND_coord(n) + ED_tail_port(e).p
    let p0 = (
        st.node[n].coord.0 + st.edge[e0].tail_port.p.0,
        st.node[n].coord.1 + st.edge[e0].tail_port.p.1,
    );
    let p3 = (
        st.node[head].coord.0 + st.edge[e0].head_port.p.0,
        st.node[head].coord.1 + st.edge[e0].head_port.p.1,
    );
    let mut dumb: [Pt; 4] = [p0, p0, p3, p3];
    if edge_list.len() == 1 || ctx.concentrate {
        if et == EDGETYPE_CURVED {
            // `bend(dumb, get_cycle_centroid(g, edge_list[0]))` — the centroid
            // is computed before the clip closure borrows `st` mutably
            // `agfstnode(g)` of the LAYOUT graph (routespl.c:904's
            // `find_all_cycles(g)`/`get_centroid(g)`)
            let nodes: Vec<usize> = state::members_of(st, g, gi);
            let bb = st.graph(gi).bb;
            let centroid = crate::layout::support::cycles::cycle_centroid(
                g,
                &nodes,
                &mut |x| st.node[x].coord,
                e0,
                bb,
            );
            crate::layout::support::cycles::bend(&mut dumb, centroid);
        }
        clip_and_install(ctx, g, st, sp, gi, e0, head, &dumb)?;
        return Ok(());
    }

    let del: Pt;
    // APPROXEQPT(dumb[0], dumb[3], MILLIPOINT) (geom.h:71/:74)
    if crate::common::postproc::approx_eqpt(dumb[0], dumb[3], 0.001) {
        // the degenerate case (routespl.c:995-1002)
        dumb[1] = dumb[0];
        dumb[2] = dumb[3];
        del = (0.0, 0.0);
    } else {
        let perp = (dumb[0].1 - dumb[3].1, dumb[3].0 - dumb[0].0);
        let l_perp = perp.0.hypot(perp.1);
        // `int xstep = GD_nodesep(g->root); int dx = xstep * (int)(e_cnt-1)/2`
        let xstep = st.graph(DOT_ROOT).nodesep as i64;
        let dx = (xstep * (edge_list.len() as i64 - 1)) / 2;
        let dxf = dx as f64;
        dumb[1].0 = dumb[0].0 + dxf * perp.0 / l_perp;
        dumb[1].1 = dumb[0].1 + dxf * perp.1 / l_perp;
        dumb[2].0 = dumb[3].0 + dxf * perp.0 / l_perp;
        dumb[2].1 = dumb[3].1 + dxf * perp.1 / l_perp;
        del = (
            -(xstep as f64) * perp.0 / l_perp,
            -(xstep as f64) * perp.1 / l_perp,
        );
    }
    for &e in edge_list {
        let dumber: [Pt; 4] = if st.edge[e].head == head {
            dumb
        } else {
            [dumb[3], dumb[2], dumb[1], dumb[0]]
        };
        clip_and_install(ctx, g, st, sp, gi, e, st.edge[e].head, &dumber)?;
        dumb[1] = (dumb[1].0 + del.0, dumb[1].1 + del.1);
        dumb[2] = (dumb[2].0 + del.0, dumb[2].1 + del.1);
    }
    Ok(())
}

/// `make_regular_edge` (dotsplines.c:1707-1917).
#[allow(clippy::too_many_arguments)]
fn make_regular_edge(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    sp: &mut SplineInfoTbl,
    p: &mut Path,
    edges: &[EdgeIx],
    et: u16,
) -> Result<(), LayoutFailure> {
    let mut pointfs: Vec<Pt> = Vec::new();
    let mut sl: i32 = 0;
    let first = edges[0];
    let mut hackflag = false;
    let mut e: EdgeIx;
    let fwdedgeb: EdgeIx;

    if (st.node[st.edge[first].tail].rank - st.node[st.edge[first].head].rank).abs() > 1 {
        // dotsplines.c:1727-1753 — the "shorten the fwd path" pair
        let fa = clone_detached(st, first); // fwdedgea.out
        if st.edge[first].tree_index & BWDEDGE != 0 {
            fwdedgeb = make_fwd_edge(st, first); // fwdedgeb.out
            st.edge[fa].tail = st.edge[first].head;
            st.edge[fa].tail_port = st.edge[first].head_port.clone();
        } else {
            fwdedgeb = clone_detached(st, first); // fwdedgeb.out
                                                      // agtail(&fwdedgea.out) = agtail(e) — the plain copy already has it
        }
        let mut le = getmainedge(st, first);
        while let Some(tv) = st.edge[le].to_virt {
            le = tv;
        }
        st.edge[fa].head = st.edge[le].head;
        st.edge[fa].head_port.defined = false;
        st.edge[fa].edge_type = VIRTUAL;
        st.edge[fa].head_port.p = (0.0, 0.0);
        st.edge[fa].to_orig = Some(first);
        e = fa;
        hackflag = true;
    } else if st.edge[first].tree_index & BWDEDGE != 0 {
        e = make_fwd_edge(st, first);
        fwdedgeb = e; // unused on this path (hackflag false)
    } else {
        e = first;
        fwdedgeb = e; // unused on this path (hackflag false)
    }
    let fe = e;

    // compute the spline points for the edge — C's function-scope
    // `tn`/`hn` (dotsplines.c:1709): makeLineEdge sets only `hn`; the box
    // machinery assigns both
    #[allow(unused_assignments)] // C leaves `tn` uninitialized on the makeLineEdge path
    let mut tn: VNodeId;
    let mut hn: VNodeId;
    let mut line_done = false;
    if et == EDGETYPE_LINE {
        let (pn, h) = make_line_edge(st, gi, fe, &mut pointfs);
        line_done = pn != 0;
        hn = h;
    } else {
        hn = st.edge[fe].head;
    }

    if !line_done {
        let is_spline = et == EDGETYPE_SPLINE;
        let mut boxes: Vec<BoxF> = Vec::new();
        let mut segfirst = e;
        tn = st.edge[e].tail;
        hn = st.edge[e].head;
        let b0 = maximal_bbox(st, gi, &*sp, tn, None, Some(e));
        let mut tend = PathEnd {
            nb: b0,
            ..PathEnd::default()
        };
        beginpath(ctx, g, st, gi, p, e, REGULAREDGE, &mut tend, spline_merge(st, tn))?;
        let mut b = b0;
        b.ur.1 = tend.boxes[tend.boxes.len() - 1].ur.1;
        b.ll.1 = tend.boxes[tend.boxes.len() - 1].ll.1;
        let b = makeregularend(
            b,
            SIDE_BOTTOM,
            st.node[tn].coord.1 - st.graph(gi).rank[st.node[tn].rank].ht1,
        );
        if b.ll.0 < b.ur.0 && b.ll.1 < b.ur.1 {
            tend.boxes.push(b);
        }
        let mut smode = false;
        let mut si = false;
        while st.node[hn].node_type == VIRTUAL && !spline_merge(st, hn) {
            boxes.push(rank_box(st, gi, sp, st.node[tn].rank));
            if !smode {
                sl = straight_len(st, hn);
                // dotsplines.c:1782-1787 — the straight-run threshold is one
                // higher when the root carries edge labels
                let thresh = if st.root_has_labels
                    & crate::cgraph::model::has_labels::EDGE_LABEL
                    != 0
                {
                    4 + 1
                } else {
                    2 + 1
                };
                if sl >= thresh {
                    smode = true;
                    si = true;
                    sl -= 2;
                }
            }
            if !smode || si {
                si = false;
                boxes.push(maximal_bbox(
                    st,
                    gi,
                    &*sp,
                    hn,
                    Some(e),
                    Some(st.node[hn].out[0]),
                ));
                e = st.node[hn].out[0];
                tn = st.edge[e].tail;
                hn = st.edge[e].head;
                continue;
            }
            let mut hend = PathEnd {
                nb: maximal_bbox(st, gi, &*sp, hn, Some(e), Some(st.node[hn].out[0])),
                ..PathEnd::default()
            };
            endpath(
                ctx,
                g,
                st,
                gi,
                p,
                e,
                REGULAREDGE,
                &mut hend,
                spline_merge(st, st.edge[e].head),
            )?;
            let b = makeregularend(
                *hend.boxes.last().expect("endpath filled boxes"),
                SIDE_TOP,
                st.node[hn].coord.1 + st.graph(gi).rank[st.node[hn].rank].ht2,
            );
            if b.ll.0 < b.ur.0 && b.ll.1 < b.ur.1 {
                hend.boxes.push(b);
            }
            p.end.theta = std::f64::consts::PI / 2.0;
            p.end.constrained = true;
            completeregularpath(ctx, g, st, p, segfirst, e, &mut tend, &mut hend, &boxes)?;
            let ps = route_splines(ctx, g, st, gi, p, is_spline);
            let mut ps = ps;
            if !is_spline && et == EDGETYPE_LINE && ps.len() > 4 {
                ps[1] = ps[0];
                let last = ps[ps.len() - 1];
                ps[2] = last;
                ps[3] = last;
                ps.truncate(4);
            }
            if ps.is_empty() {
                return Ok(());
            }
            for pt in &ps {
                pointfs.push(*pt);
            }
            e = straight_path(st, st.node[hn].out[0], sl, &mut pointfs);
            recover_slack(st, segfirst, p);
            segfirst = e;
            tn = st.edge[e].tail;
            hn = st.edge[e].head;
            boxes.clear();
            tend = PathEnd {
                nb: maximal_bbox(st, gi, &*sp, tn, Some(st.node[tn].inn[0]), Some(e)),
                ..PathEnd::default()
            };
            beginpath(ctx, g, st, gi, p, e, REGULAREDGE, &mut tend, spline_merge(st, tn))?;
            let b = makeregularend(
                *tend.boxes.last().expect("beginpath filled boxes"),
                SIDE_BOTTOM,
                st.node[tn].coord.1 - st.graph(gi).rank[st.node[tn].rank].ht1,
            );
            if b.ll.0 < b.ur.0 && b.ll.1 < b.ur.1 {
                tend.boxes.push(b);
            }
            p.start.theta = -std::f64::consts::PI / 2.0;
            p.start.constrained = true;
            smode = false;
        }
        boxes.push(rank_box(st, gi, sp, st.node[tn].rank));
        let hb = maximal_bbox(st, gi, &*sp, hn, Some(e), None);
        let mut hend = PathEnd { nb: hb, ..PathEnd::default() };
        endpath(
            ctx,
            g,
            st,
            gi,
            p,
            if hackflag { fwdedgeb } else { e },
            REGULAREDGE,
            &mut hend,
            spline_merge(st, st.edge[e].head),
        )?;
        let mut b = hb;
        b.ur.1 = hend.boxes[hend.boxes.len() - 1].ur.1;
        b.ll.1 = hend.boxes[hend.boxes.len() - 1].ll.1;
        let b = makeregularend(
            b,
            SIDE_TOP,
            st.node[hn].coord.1 + st.graph(gi).rank[st.node[hn].rank].ht2,
        );
        if b.ll.0 < b.ur.0 && b.ll.1 < b.ur.1 {
            hend.boxes.push(b);
        }
        completeregularpath(ctx, g, st, p, segfirst, e, &mut tend, &mut hend, &boxes)?;
        let ps = route_splines(ctx, g, st, gi, p, is_spline);
        let mut ps = ps;
        if et == EDGETYPE_LINE && ps.len() > 4 {
            // "we used the polyline case to handle an edge between two
            // nodes on adjacent ranks; if the result really is a polyline,
            // straighten it"
            ps[1] = ps[0];
            let last = ps[ps.len() - 1];
            ps[2] = last;
            ps[3] = last;
            ps.truncate(4);
        }
        if ps.is_empty() {
            return Ok(());
        }
        for pt in &ps {
            pointfs.push(*pt);
        }
        recover_slack(st, segfirst, p);
        // dotsplines.c:1880 — hn = hackflag ? aghead(&fwdedgeb.out) : aghead(e)
        hn = if hackflag {
            st.edge[fwdedgeb].head
        } else {
            st.edge[e].head
        };
    }

    // make copies of the spline points, one per multi-edge
    if edges.len() == 1 {
        clip_and_install(ctx, g, st, sp, gi, fe, hn, &pointfs)?;
        return Ok(());
    }
    let dx = sp.multisep * (edges.len() - 1) as f64 / 2.0;
    for k in 1..pointfs.len() - 1 {
        pointfs[k].0 -= dx;
    }

    let mut pointfs2 = pointfs.clone();
    clip_and_install(
        ctx,
        g,
        st,
        sp,
        gi,
        fe,
        hn,
        &pointfs2,
    )?;
    for &ej in &edges[1..] {
        let mut e = ej;
        if st.edge[e].tree_index & BWDEDGE != 0 {
            e = make_fwd_edge(st, e);
        }
        for k in 1..pointfs.len() - 1 {
            pointfs[k].0 += sp.multisep;
        }
        pointfs2.clone_from(&pointfs);
        clip_and_install(ctx, g, st, sp, gi, e, st.edge[e].head, &pointfs2)?;
    }
    Ok(())
}

// -- regular-edge helpers (dotsplines.c:1921-2118) ----------------------------

/// `completeregularpath` (dotsplines.c:1921-1953).
#[allow(clippy::too_many_arguments)]
fn completeregularpath(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    p: &mut Path,
    first: EdgeIx,
    last: EdgeIx,
    tendp: &mut PathEnd,
    hendp: &mut PathEnd,
    boxes: &[BoxF],
) -> Result<(), LayoutFailure> {
    let uleft = top_bound(st, first, -1);
    let uright = top_bound(st, first, 1);
    if let Some(u) = uleft
        && !getsplinepoints(ctx, st, g, u)
    {
        return Ok(());
    }
    if let Some(u) = uright
        && !getsplinepoints(ctx, st, g, u)
    {
        return Ok(());
    }
    let lleft = bot_bound(st, last, -1);
    let lright = bot_bound(st, last, 1);
    if let Some(l) = lleft
        && !getsplinepoints(ctx, st, g, l)
    {
        return Ok(());
    }
    if let Some(l) = lright
        && !getsplinepoints(ctx, st, g, l)
    {
        return Ok(());
    }
    for b in &tendp.boxes {
        add_box(p, *b);
    }
    // C's size_t arithmetic (dotsplines.c:1946-1947): `lb` can wrap when the
    // path is shorter than three interrank boxes, and `lb + 1 == 0` then
    // empties adjustregularpath's first loop — the wrapping ops reproduce
    // that exactly (module docs).
    let fb = p.boxes.len().wrapping_add(1);
    let lb = fb.wrapping_add(boxes.len()).wrapping_sub(3);
    for b in boxes.iter() {
        add_box(p, *b);
    }
    for b in hendp.boxes.iter().rev() {
        add_box(p, *b);
    }
    adjustregularpath(p, fb, lb);
    Ok(())
}

/// `makeregularend` (dotsplines.c:1959-1965) — the fill box between node and
/// interrank space.
fn makeregularend(b: BoxF, side: i32, y: f64) -> BoxF {
    debug_assert!(
        side == SIDE_BOTTOM || side == SIDE_TOP,
        "dotsplines.c:1960 assert(side == BOTTOM || side == TOP)"
    );
    if side == SIDE_BOTTOM {
        BoxF {
            ll: (b.ll.0, y),
            ur: (b.ur.0, b.ll.1),
        }
    } else {
        BoxF {
            ll: (b.ll.0, b.ur.1),
            ur: (b.ur.0, y),
        }
    }
}

/// `adjustregularpath` (dotsplines.c:1981-2014) — make sure the path is
/// wide enough.
fn adjustregularpath(p: &mut Path, fb: usize, lb: usize) {
    // C's `for (i = fb - 1; i < lb + 1; i++)` — the wrapped `lb + 1 == 0`
    // empties the loop (module docs)
    for i in (fb - 1)..lb.wrapping_add(1) {
        let bp1 = &mut p.boxes[i];
        if i.wrapping_sub(fb) % 2 == 0 {
            if bp1.ll.0 >= bp1.ur.0 {
                let x = (bp1.ll.0 + bp1.ur.0) / 2.0;
                bp1.ll.0 = x - HALFMINW;
                bp1.ur.0 = x + HALFMINW;
            }
        } else if bp1.ll.0 + MINW > bp1.ur.0 {
            let x = (bp1.ll.0 + bp1.ur.0) / 2.0;
            bp1.ll.0 = x - HALFMINW;
            bp1.ur.0 = x + HALFMINW;
        }
    }
    let nbox = p.boxes.len();
    for i in 0..nbox.saturating_sub(1) {
        let (ll1, ur1) = (p.boxes[i].ll.0, p.boxes[i].ur.0);
        if i >= fb && i <= lb && i.wrapping_sub(fb) % 2 == 0 {
            if ll1 + MINW > p.boxes[i + 1].ur.0 {
                p.boxes[i + 1].ur.0 = ll1 + MINW;
            }
            if ur1 - MINW < p.boxes[i + 1].ll.0 {
                p.boxes[i + 1].ll.0 = ur1 - MINW;
            }
        } else if i + 1 >= fb && i < lb && i.wrapping_add(1).wrapping_sub(fb) % 2 == 0 {
            if ll1 + MINW > p.boxes[i + 1].ur.0 {
                p.boxes[i].ll.0 = p.boxes[i + 1].ur.0 - MINW;
            }
            if ur1 - MINW < p.boxes[i + 1].ll.0 {
                p.boxes[i].ur.0 = p.boxes[i + 1].ll.0 + MINW;
            }
        }
    }
}

/// `rank_box` (dotsplines.c:2016-2028) — the cached full-width rank box.
fn rank_box(st: &mut DotState, gi: GraphIx, sp: &mut SplineInfoTbl, r: i32) -> BoxF {
    let mut b = sp.rank_box[r as usize];
    if b.ll.0 == b.ur.0 {
        let left0 = st.graph(gi).rank[r].v[0];
        let left1 = st.graph(gi).rank[r + 1].v[0];
        b.ll.0 = sp.left_bound;
        b.ll.1 = st.node[left1].coord.1 + st.graph(gi).rank[r + 1].ht2;
        b.ur.0 = sp.right_bound;
        b.ur.1 = st.node[left0].coord.1 - st.graph(gi).rank[r].ht1;
        sp.rank_box[r as usize] = b;
    }
    b
}

/// `straight_len` (dotsplines.c:2031-2047) — the count of vertically
/// aligned edges starting at n.
fn straight_len(st: &DotState, n: VNodeId) -> i32 {
    let mut cnt = 0;
    let mut v = n;
    loop {
        v = st.edge[st.node[v].out[0]].head;
        if st.node[v].node_type != VIRTUAL {
            break;
        }
        if st.node[v].out.len() != 1 || st.node[v].inn.len() != 1 {
            break;
        }
        if st.node[v].coord.0 != st.node[n].coord.0 {
            break;
        }
        cnt += 1;
    }
    cnt
}

/// `straight_path` (dotsplines.c:2049-2059) — walk `cnt` chain edges and
/// double the point list's tail.
fn straight_path(st: &mut DotState, e: EdgeIx, cnt: i32, plist: &mut Vec<Pt>) -> EdgeIx {
    let mut f = e;
    let mut cnt = cnt;
    while cnt > 0 {
        cnt -= 1;
        f = st.node[st.edge[f].head].out[0];
    }
    debug_assert!(!plist.is_empty(), "dotsplines.c:2054 assert(!LIST_IS_EMPTY(plist))");
    let last = *plist.last().expect("checked");
    plist.push(last);
    plist.push(last);
    f
}

/// `recover_slack` (dotsplines.c:2061-2080) — widen the vnodes the path can
/// afford to grow.
fn recover_slack(st: &mut DotState, e: EdgeIx, p: &Path) {
    let mut b = 0usize; // skip first rank box
    let mut vn = st.edge[e].head;
    while st.node[vn].node_type == VIRTUAL && !spline_merge(st, vn) {
        while b < p.boxes.len() && p.boxes[b].ll.1 > st.node[vn].coord.1 {
            b += 1;
        }
        if b >= p.boxes.len() {
            break;
        }
        if p.boxes[b].ur.1 < st.node[vn].coord.1 {
            vn = st.edge[st.node[vn].out[0]].head;
            continue;
        }
        if st.node[vn].label.is_some() {
            resize_vn(
                st,
                vn,
                p.boxes[b].ll.0,
                p.boxes[b].ur.0,
                p.boxes[b].ur.0 + st.node[vn].rw,
            );
        } else {
            resize_vn(
                st,
                vn,
                p.boxes[b].ll.0,
                (p.boxes[b].ll.0 + p.boxes[b].ur.0) / 2.0,
                p.boxes[b].ur.0,
            );
        }
        vn = st.edge[st.node[vn].out[0]].head;
    }
}

/// `resize_vn` (dotsplines.c:2082-2085).
fn resize_vn(st: &mut DotState, vn: VNodeId, lx: f64, cx: f64, rx: f64) {
    st.node[vn].coord.0 = cx;
    st.node[vn].lw = cx - lx;
    st.node[vn].rw = rx - cx;
}

/// `top_bound` (dotsplines.c:2088-2102) — the nearest installed edge on the
/// given side of the tail's out list.
fn top_bound(st: &DotState, e: EdgeIx, side: i32) -> Option<EdgeIx> {
    let mut ans: Option<EdgeIx> = None;
    let tail = st.edge[e].tail;
    for &f in &st.node[tail].out {
        if side * (st.node[st.edge[f].head].order - st.node[st.edge[e].head].order) <= 0 {
            continue;
        }
        if st.edge[f].spl.is_none()
            && match st.edge[f].to_orig {
                None => true,
                Some(o) => st.edge[o].spl.is_none(),
            }
        {
            continue;
        }
        let better = match ans {
            None => true,
            Some(a) => {
                side * (st.node[st.edge[a].head].order - st.node[st.edge[f].head].order) > 0
            }
        };
        if better {
            ans = Some(f);
        }
    }
    ans
}

/// `bot_bound` (dotsplines.c:2104-2118) — the head-side twin.
fn bot_bound(st: &DotState, e: EdgeIx, side: i32) -> Option<EdgeIx> {
    let mut ans: Option<EdgeIx> = None;
    let head = st.edge[e].head;
    for &f in &st.node[head].inn {
        if side * (st.node[st.edge[f].tail].order - st.node[st.edge[e].tail].order) <= 0 {
            continue;
        }
        if st.edge[f].spl.is_none()
            && match st.edge[f].to_orig {
                None => true,
                Some(o) => st.edge[o].spl.is_none(),
            }
        {
            continue;
        }
        let better = match ans {
            None => true,
            Some(a) => {
                side * (st.node[st.edge[a].tail].order - st.node[st.edge[f].tail].order) > 0
            }
        };
        if better {
            ans = Some(f);
        }
    }
    ans
}

// -- cluster/neighborhood bounds (dotsplines.c:2120-2299) ---------------------

/// `cl_vninside` (dotsplines.c:2122-2125).
fn cl_vninside(st: &DotState, cl: GraphIx, n: VNodeId) -> bool {
    let bb = st.graph(cl).bb;
    between(bb.0.0, st.node[n].coord.0, bb.1.0)
        && between(bb.0.1, st.node[n].coord.1, bb.1.1)
}

/// C `BETWEEN(a, x, b)` (macros.h).
fn between(a: f64, x: f64, b: f64) -> bool {
    a <= x && x <= b
}

/// `REAL_CLUSTER(n)` (dotsplines.c:2132) — `ND_clust(n) == g ? NULL :
/// ND_clust(n)`.
fn real_cluster(st: &DotState, gi: GraphIx, n: VNodeId) -> Option<GraphIx> {
    match st.node[n].clust {
        Some(c) if c == gi => None,
        other => other,
    }
}

/// `cl_bound` (dotsplines.c:2136-2164) — the cluster of `adj` that
/// interferes with `n`.
fn cl_bound(st: &DotState, gi: GraphIx, n: VNodeId, adj: VNodeId) -> Option<GraphIx> {
    let mut rv: Option<GraphIx> = None;
    let (tcl, hcl) = if st.node[n].node_type == NORMAL {
        (st.node[n].clust, st.node[n].clust)
    } else {
        let orig = st.edge[st.node[n].out[0]].to_orig.expect("cl_bound: vnode out-edge orig");
        (
            st.node[st.edge[orig].tail].clust,
            st.node[st.edge[orig].head].clust,
        )
    };
    let differs = |cl: Option<GraphIx>| -> bool {
        matches!(cl, Some(cl) if Some(cl) != tcl && Some(cl) != hcl)
    };
    if st.node[adj].node_type == NORMAL {
        let cl = real_cluster(st, gi, adj);
        if differs(cl) {
            rv = cl;
        }
    } else {
        let orig = st.edge[st.node[adj].out[0]].to_orig.expect("cl_bound: vnode out-edge orig");
        let cl = real_cluster(st, gi, st.edge[orig].tail);
        if differs(cl) && cl.is_some_and(|c| cl_vninside(st, c, adj)) {
            rv = cl;
        } else {
            let cl = real_cluster(st, gi, st.edge[orig].head);
            if differs(cl) && cl.is_some_and(|c| cl_vninside(st, c, adj)) {
                rv = cl;
            }
        }
    }
    rv
}

/// `maximal_bbox` (dotsplines.c:2175-2232) — the initial box for a path
/// end; height reflects the tallest node on the rank.
fn maximal_bbox(
    st: &mut DotState,
    gi: GraphIx,
    sp: &SplineInfoTbl,
    vn: VNodeId,
    ie: Option<EdgeIx>,
    oe: Option<EdgeIx>,
) -> BoxF {
    let mut rv = BoxF::default();
    // give this node all the available space up to its neighbors
    let mut b = st.node[vn].coord.0 - st.node[vn].lw - FUDGE;
    if let Some(left) = neighbor(st, gi, vn, ie, oe, -1) {
        if let Some(left_cl) = cl_bound(st, gi, vn, left) {
            let nb = st.graph(left_cl).bb.1.0 + sp.splinesep;
            if nb < b {
                b = nb;
            }
        } else {
            let mut nb = st.node[left].coord.0 + st.node[left].mval;
            if st.node[left].node_type == NORMAL {
                nb += st.graph(gi).nodesep as f64 / 2.0;
            } else {
                nb += sp.splinesep;
            }
            if nb < b {
                b = nb;
            }
        }
        rv.ll.0 = b.round();
    } else {
        rv.ll.0 = b.round().min(sp.left_bound);
    }

    // we have to leave room for our own label!
    if st.node[vn].node_type == VIRTUAL && st.node[vn].label.is_some() {
        b = st.node[vn].coord.0 + 10.0;
    } else {
        b = st.node[vn].coord.0 + st.node[vn].rw + FUDGE;
    }
    if let Some(right) = neighbor(st, gi, vn, ie, oe, 1) {
        if let Some(right_cl) = cl_bound(st, gi, vn, right) {
            let nb = st.graph(right_cl).bb.0.0 - sp.splinesep;
            if nb > b {
                b = nb;
            }
        } else {
            let mut nb = st.node[right].coord.0 - st.node[right].lw;
            if st.node[right].node_type == NORMAL {
                nb -= st.graph(gi).nodesep as f64 / 2.0;
            } else {
                nb -= sp.splinesep;
            }
            if nb > b {
                b = nb;
            }
        }
        rv.ur.0 = b.round();
    } else {
        rv.ur.0 = b.round().max(sp.right_bound);
    }

    if st.node[vn].node_type == VIRTUAL && st.node[vn].label.is_some() {
        rv.ur.0 -= st.node[vn].rw;
        if rv.ur.0 < rv.ll.0 {
            rv.ur.0 = st.node[vn].coord.0;
        }
    }

    rv.ll.1 = st.node[vn].coord.1 - st.graph(gi).rank[st.node[vn].rank].ht1;
    rv.ur.1 = st.node[vn].coord.1 + st.graph(gi).rank[st.node[vn].rank].ht2;
    rv
}

/// `neighbor` (dotsplines.c:2234-2256) — the nearest node on `dir`'s side
/// that bounds `vn`.
fn neighbor(
    st: &DotState,
    gi: GraphIx,
    vn: VNodeId,
    ie: Option<EdgeIx>,
    oe: Option<EdgeIx>,
    dir: i32,
) -> Option<VNodeId> {
    let rank_i = st.node[vn].rank;
    let rank_n = st.graph(gi).rank[rank_i].n;
    let mut rv: Option<VNodeId> = None;
    let mut i = st.node[vn].order + dir;
    while i >= 0 && i < rank_n {
        let n = st.graph(gi).rank[rank_i].v[i as usize];
        if st.node[n].node_type == VIRTUAL && st.node[n].label.is_some() {
            rv = Some(n);
            break;
        }
        if st.node[n].node_type == NORMAL {
            rv = Some(n);
            break;
        }
        if !pathscross(st, n, vn, ie, oe) {
            rv = Some(n);
            break;
        }
        i += dir;
    }
    rv
}

/// `pathscross` (dotsplines.c:2258-2299).
fn pathscross(
    st: &DotState,
    n0: VNodeId,
    n1: VNodeId,
    ie1: Option<EdgeIx>,
    oe1: Option<EdgeIx>,
) -> bool {
    // `order` is C's int 0/1 (dotsplines.c:2263)
    let order = (st.node[n0].order > st.node[n1].order) as i32;
    if st.node[n0].out.len() != 1 && st.node[n1].out.len() != 1 {
        return false;
    }
    if st.node[n0].out.len() == 1 && let Some(e1_0) = oe1 {
        let mut e0 = st.node[n0].out[0];
        let mut e1 = e1_0;
        for _cnt in 0..2 {
            let na = st.edge[e0].head;
            let nb = st.edge[e1].head;
            if na == nb {
                break;
            }
            if order != (st.node[na].order > st.node[nb].order) as i32 {
                return true;
            }
            if st.node[na].out.len() != 1 || st.node[na].node_type == NORMAL {
                break;
            }
            e0 = st.node[na].out[0];
            if st.node[nb].out.len() != 1 || st.node[nb].node_type == NORMAL {
                break;
            }
            e1 = st.node[nb].out[0];
        }
    }
    if st.node[n0].inn.len() == 1 && let Some(e1_0) = ie1 {
        let mut e0 = st.node[n0].inn[0];
        let mut e1 = e1_0;
        for _cnt in 0..2 {
            let na = st.edge[e0].tail;
            let nb = st.edge[e1].tail;
            if na == nb {
                break;
            }
            if order != (st.node[na].order > st.node[nb].order) as i32 {
                return true;
            }
            if st.node[na].inn.len() != 1 || st.node[na].node_type == NORMAL {
                break;
            }
            e0 = st.node[na].inn[0];
            if st.node[nb].inn.len() != 1 || st.node[nb].node_type == NORMAL {
                break;
            }
            e1 = st.node[nb].inn[0];
        }
    }
    false
}

// ---------------------------------------------------------------------------
// unit pins — the standalone arithmetic of the port (no oracle needed; the
// oracle-visible surface of this phase is the T7a emit pass)
// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;
    use crate::cgraph::model::Bezier;

    /// dotsplines.c:128-142 — the port comparator's truth table.
    #[test]
    fn portcmp_orders_by_defined_then_x_then_y() {
        let undef = crate::common::shape::Port::center(); // defined = false, p = (0, 0)
        let at = |x: f64, y: f64| crate::common::shape::Port {
            p: (x, y),
            defined: true,
            ..crate::common::shape::Port::center()
        };
        // !p1.defined: p0.defined ? 1 : 0
        assert_eq!(portcmp(&undef, &undef), Ordering::Equal);
        assert_eq!(portcmp(&at(0.0, 0.0), &undef), Ordering::Greater);
        // !p0.defined: -1
        assert_eq!(portcmp(&undef, &at(0.0, 0.0)), Ordering::Less);
        // x first
        assert_eq!(portcmp(&at(1.0, 9.0), &at(2.0, 0.0)), Ordering::Less);
        assert_eq!(portcmp(&at(2.0, 9.0), &at(1.0, 0.0)), Ordering::Greater);
        // then y
        assert_eq!(portcmp(&at(1.0, 2.0), &at(1.0, 3.0)), Ordering::Less);
        assert_eq!(portcmp(&at(1.0, 3.0), &at(1.0, 2.0)), Ordering::Greater);
        assert_eq!(portcmp(&at(1.0, 2.0), &at(1.0, 2.0)), Ordering::Equal);
    }

    /// dotsplines.c:1959-1965 — makeregularend's two sides.
    #[test]
    fn makeregularend_fills_from_the_box_side() {
        let b = BoxF {
            ll: (10.0, 20.0),
            ur: (30.0, 40.0),
        };
        // BOTTOM: y from `y` up to b.LL.y
        assert_eq!(
            makeregularend(b, SIDE_BOTTOM, 5.0),
            BoxF {
                ll: (10.0, 5.0),
                ur: (30.0, 20.0)
            }
        );
        // TOP: y from b.UR.y up to `y`
        assert_eq!(
            makeregularend(b, SIDE_TOP, 55.0),
            BoxF {
                ll: (10.0, 40.0),
                ur: (30.0, 55.0)
            }
        );
    }

    /// dotsplines.c:1981-2014 — the MINW widening with a C-consistent
    /// (fb, lb): the degenerate box at index 1 sits on the wrapped-parity
    /// (`(i - fb)` is SIZE_MAX — odd) branch, so it stretches to MINW, and
    /// the even-index arm's degenerate case is the HALFMINW rewrite.
    #[test]
    fn adjustregularpath_widens_a_degenerate_box() {
        let mut p = Path {
            boxes: vec![
                BoxF {
                    ll: (0.0, 0.0),
                    ur: (100.0, 10.0)
                },
                BoxF {
                    ll: (50.0, 10.0),
                    ur: (50.0, 20.0)
                }, // zero width, odd arm
                BoxF {
                    ll: (0.0, 20.0),
                    ur: (100.0, 30.0)
                },
            ],
            ..Path::default()
        };
        // fb == 2, lb == 2 (tend 1 box + interrank 3 - 3, completeregularpath)
        adjustregularpath(&mut p, 2, 2);
        assert_eq!(p.boxes[1].ur.0 - p.boxes[1].ll.0, MINW);
    }

    /// dotsplines.c:1946-1952 — the wrapped `lb` (a path shorter than three
    /// interrank boxes) empties the first loop exactly like C's `i < lb + 1`
    /// with `lb + 1 == 0`, and the wide boxes keep their bounds.
    #[test]
    fn adjustregularpath_wrapped_lb_is_a_no_op() {
        let wide = BoxF {
            ll: (-1000.0, 0.0),
            ur: (1000.0, 10.0),
        };
        let mut p = Path {
            boxes: vec![wide, wide],
            ..Path::default()
        };
        adjustregularpath(&mut p, 1, 1usize.wrapping_add(1).wrapping_sub(3));
        assert_eq!(p.boxes[0].ll.0, -1000.0);
        assert_eq!(p.boxes[1].ur.0, 1000.0);
    }

    /// dotsplines.c:144-166 — the spline reversal.
    #[test]
    fn swap_spline_reverses_points_and_arrows() {
        let mut s = Splines {
            list: vec![
                Bezier {
                    list: vec![(0.0, 0.0), (1.0, 0.0), (2.0, 0.0), (3.0, 0.0)],
                    sflag: 7,
                    eflag: 9,
                    sp: (1.0, 1.0),
                    ep: (2.0, 2.0),
                },
                Bezier {
                    list: vec![(3.0, 0.0), (4.0, 0.0), (5.0, 0.0), (6.0, 0.0)],
                    sflag: 0,
                    eflag: 0,
                    sp: (3.0, 3.0),
                    ep: (4.0, 4.0),
                },
            ],
            bb: ((0.0, 0.0), (6.0, 4.0)),
        };
        swap_spline(&mut s);
        // list reversed, each bezier's points reversed, arrows swapped
        assert_eq!(s.list[0].list[0], (6.0, 0.0));
        assert_eq!(s.list[0].list[3], (3.0, 0.0));
        assert_eq!((s.list[0].sflag, s.list[0].eflag), (0, 0));
        assert_eq!((s.list[0].sp, s.list[0].ep), ((4.0, 4.0), (3.0, 3.0)));
        assert_eq!(s.list[1].list[0], (3.0, 0.0));
        assert_eq!((s.list[1].sflag, s.list[1].eflag), (9, 7));
    }

    /// A two-node one-edge state for the flag/view pins.
    fn two_node_state() -> DotState {
        let mut st = DotState::new();
        st.graphs.push(state::GraphInfo::default());
        st.node.push(state::NodeInfo::default());
        st.node.push(state::NodeInfo::default());
        st.node[0].rank = 0;
        st.node[1].rank = 2;
        st.node[1].order = 1;
        st.node[0].coord = (0.0, 0.0);
        st.node[1].coord = (10.0, 0.0);
        st.edge.push(state::EdgeInfo {
            tail: 0,
            head: 1,
            ..state::EdgeInfo::default()
        });
        st
    }

    /// dotsplines.c:504-530 — setflags' kind bits.
    #[test]
    fn setflags_classifies_edges() {
        let mut st = two_node_state();
        setflags(&mut st, 0, REGULAREDGE, FWDEDGE, MAINGRAPH);
        assert_eq!(st.edge[0].tree_index, REGULAREDGE | FWDEDGE | MAINGRAPH);
        // hint1 = 0: the tail/head ranks decide REGULAREDGE and the direction
        // FWDEDGE (dotsplines.c:514-523)
        setflags(&mut st, 0, 0, 0, AUXGRAPH);
        assert_eq!(st.edge[0].tree_index, REGULAREDGE | FWDEDGE | AUXGRAPH);
        // a self edge without ports is SELFNPEDGE with the SELF* f2 = FWDEDGE
        st.edge[0].head = 0;
        setflags(&mut st, 0, 0, 0, AUXGRAPH);
        assert_eq!(st.edge[0].tree_index, SELFNPEDGE | FWDEDGE | AUXGRAPH);
    }

    /// dotsplines.c:599-614 — the compared port pair goes through the
    /// swapped stack record when the chosen edge carries BWDEDGE.
    #[test]
    fn edge_cmp_ports_swaps_back_edges() {
        let mut st = two_node_state();
        st.edge[0].tail_port = crate::common::shape::Port {
            p: (3.0, 4.0),
            defined: true,
            ..crate::common::shape::Port::center()
        };
        st.edge[0].head_port = crate::common::shape::Port {
            p: (5.0, 6.0),
            defined: true,
            ..crate::common::shape::Port::center()
        };
        // ports defined on e: e itself, forward → tail/head as-is (the
        // tree_index starts at ns's -1 — all bits — so pin the collected
        // edge's post-setflags state first)
        st.edge[0].tree_index = FWDEDGE;
        let (t, h) = edge_cmp_ports(&st, 0, 0);
        assert_eq!((t.p, h.p), ((3.0, 4.0), (5.0, 6.0)));
        // BWDEDGE: the fwd record's ports are the swap
        st.edge[0].tree_index = BWDEDGE;
        let (t, h) = edge_cmp_ports(&st, 0, 0);
        assert_eq!((t.p, h.p), ((5.0, 6.0), (3.0, 4.0)));
        // ports undefined on e: the main edge's ports (dotsplines.c:600)
        st.edge[0].tree_index = 0;
        st.edge[0].tail_port = crate::common::shape::Port::center();
        st.edge[0].head_port = crate::common::shape::Port::center();
        let mut le = state::EdgeInfo {
            tail: 0,
            head: 1,
            tree_index: FWDEDGE,
            ..state::EdgeInfo::default()
        };
        le.tail_port = crate::common::shape::Port {
            p: (7.0, 8.0),
            defined: true,
            ..crate::common::shape::Port::center()
        };
        le.head_port = crate::common::shape::Port {
            p: (9.0, 10.0),
            defined: true,
            ..crate::common::shape::Port::center()
        };
        st.edge.push(le);
        let (t, h) = edge_cmp_ports(&st, 0, 1);
        assert_eq!((t.p, h.p), ((7.0, 8.0), (9.0, 10.0)));
    }

    /// dotsplines.c:382/:626 — the label pointer identity (module docs):
    /// both-None is equality, the same edge is equality, distinct labeled
    /// edges are distinct.
    #[test]
    fn label_pointer_identity() {
        let mut st = two_node_state();
        assert!(!label_ptr_ne(&st, 0, 0)); // both NULL
        assert_eq!(label_ptr_cmp(&st, 0, 0), Ordering::Equal);
        st.edge[0].label = Some(Label::default());
        st.edge.push(state::EdgeInfo {
            tail: 0,
            head: 1,
            label: Some(Label::default()),
            ..state::EdgeInfo::default()
        });
        assert!(!label_ptr_ne(&st, 0, 0)); // the same edge, the same record
        assert_eq!(label_ptr_cmp(&st, 0, 0), Ordering::Equal);
        assert!(label_ptr_ne(&st, 0, 1)); // distinct records
        assert_eq!(label_ptr_cmp(&st, 0, 1), Ordering::Less);
    }

    /// dotsplines.c:1625-1627.
    #[test]
    fn left_of_matches_c() {
        assert!(left_of((0.0, 1.0), (0.0, 0.0), (1.0, 0.0)));
        assert!(!left_of((0.0, 1.0), (0.0, 0.0), (-1.0, 0.0)));
    }

    /// splines.c:402 (bridge constraint i) — `beginpath` clears the path's
    /// box list per call: a path carrying boxes from a previous segment
    /// comes back empty before the new box is installed.
    #[test]
    fn beginpath_clears_nbox() {
        let mut g = crate::cgraph::parser::parse_dot("digraph{a->b [tailport=s]}").expect("parse");
        let mut ctx = LayoutCtx::default();
        let mut st = DotState::new();
        crate::layout::dot::dotinit::dot_init_subg(&g, &mut st, &mut ctx);
        crate::layout::dot::dotinit::dot_init_node_edge(&mut g, &mut st, &mut Default::default());
        let mut p = Path {
            boxes: vec![BoxF { ll: (1.0, 1.0), ur: (2.0, 2.0) }; 5],
            ..Path::default()
        };
        let mut endp = PathEnd {
            nb: BoxF { ll: (-27.0, -32.0), ur: (27.0, 32.0) },
            ..PathEnd::default()
        };
        // a REGULAREDGE tail with a side port takes the splines.c:405 branch
        st.edge[0].tail_port.side = crate::common::shape::SIDE_BOTTOM;
        beginpath(&mut ctx, &g, &mut st, 0, &mut p, 0, REGULAREDGE, &mut endp, false).expect("beginpath");
        // the stale boxes are gone and the side branch installed exactly one
        assert_eq!(p.boxes.len(), 0);
        assert_eq!(endp.boxes.len(), 1);
        // and the second call clears again (the straight-run re-beginpath)
        p.boxes.push(BoxF { ll: (0.0, 0.0), ur: (9.0, 9.0) });
        st.edge[0].tail_port.side = 0;
        beginpath(&mut ctx, &g, &mut st, 0, &mut p, 0, REGULAREDGE, &mut endp, false).expect("beginpath");
        assert_eq!(p.boxes.len(), 0);
        // the else branch: boxes[0] = endp->nb with UR.y rewritten to the
        // port point — chkPort's resolved boundary point now (node coord
        // (0,0) + port p), then start.p nudged down by one (splines.c:567)
        assert_eq!(endp.boxes.len(), 1);
        let port_p = st.edge[0].tail_port.p;
        assert_eq!(
            endp.boxes[0],
            BoxF { ll: (-27.0, -32.0), ur: (27.0, port_p.1) }
        );
        assert_eq!(endp.sidemask, SIDE_BOTTOM);
        assert_eq!(p.start.p, (0.0, port_p.1 - 1.0), "--P->start.p.y");
        // the resolved port really is on the shape's bottom boundary
        assert!(port_p.0.abs() < 1e-9 && port_p.1 < 0.0);
    }

    /// splines.c:405-438 — beginpath's REGULAREDGE TOP side arm: the two
    /// boxes and the `(FUDGE-2)` term, which is **0** because splines.c:372
    /// defines its own `FUDGE 2` (dotsplines.c:2173's `FUDGE 4` belongs to
    /// maximal_bbox only).  The oracle pin cannot reach these arms (they
    /// need a resolved port, T7a's chkPort half), so this pin carries the
    /// constant: on a build reading dotsplines' FUDGE the box's UR.x sits
    /// 2 further left.
    #[test]
    fn beginpath_regular_top_side_arm_boxes() {
        let mut g = crate::cgraph::parser::parse_dot("digraph{a -> b}").expect("parse");
        let mut ctx = LayoutCtx::default();
        let mut st = DotState::new();
        crate::layout::dot::dotinit::dot_init_subg(&g, &mut st, &mut ctx);
        crate::layout::dot::dotinit::dot_init_node_edge(&mut g, &mut st, &mut Default::default());
        // the node geometry C's arm reads (a default ellipse at the origin)
        st.node[0].coord = (100.0, 100.0);
        st.node[0].lw = 27.0;
        st.node[0].rw = 27.0;
        st.node[0].ht = 36.0;
        st.graph_mut(DOT_ROOT).ranksep = 36;
        let mut p = Path::default();
        let mut endp = PathEnd {
            nb: BoxF { ll: (73.0, 82.0), ur: (127.0, 118.0) },
            ..PathEnd::default()
        };
        // tailport=n with the center port value (T7a's chkPort): start.p =
        // coord + (0,0); the side comes from the attribute hand-set
        st.edge[0].tail_port.side = crate::common::shape::SIDE_TOP;
        beginpath(&mut ctx, &g, &mut st, 0, &mut p, 0, REGULAREDGE, &mut endp, false)
            .expect("beginpath");
        // the go-right arm (start.p.x == coord.x, the center port value —
        // not `< coord.x`): boxes[0] = b0 and boxes[1] = b with
        // LL.x = coord.x + rw + (FUDGE-2) = 100 + 27 + 0 = 127
        assert_eq!(endp.boxes.len(), 2);
        assert_eq!(endp.sidemask, SIDE_TOP);
        assert_eq!(
            endp.boxes[0],
            BoxF { ll: (73.0, 100.0), ur: (128.0, 136.0) },
            "b0: LL.x = nb.LL.x, LL.y = start.p.y, UR.x = nb.UR.x+1, UR.y = coord.y+ht/2+ranksep/2"
        );
        assert_eq!(
            endp.boxes[1],
            BoxF { ll: (127.0, 82.0), ur: (128.0, 100.0) },
            "b: LL.x = coord.x + rw + (FUDGE-2) = 127 (the splines.c:372 FUDGE; \
             dotsplines' FUDGE 4 would put it at 129)"
        );
        // and the port point nudged up out of the box
        assert_eq!(p.start.p.1, 101.0);
    }

    /// splines.c:250-264 + :296-312 (bridge constraint iv) — the reversed
    /// flat edge swaps the clip sides, and the install lands the spline on
    /// the edge's ORIGINAL record with the clipped point list.
    #[test]
    fn clip_and_install_reversed_flat_swap_and_edg_spl() {
        let mut g = crate::cgraph::parser::parse_dot("digraph{a->b}").expect("parse");
        let mut ctx = LayoutCtx::default();
        let mut st = DotState::new();
        crate::layout::dot::dotinit::dot_init_subg(&g, &mut st, &mut ctx);
        crate::layout::dot::dotinit::dot_init_node_edge(&mut g, &mut st, &mut Default::default());
        // a flat edge whose tail sits RIGHT of its head (order 1 > 0): C
        // swaps the two clip nodes (splines.c:250-252)
        st.node[0].rank = 0;
        st.node[1].rank = 0;
        st.node[0].order = 1;
        st.node[1].order = 0;
        st.node[0].coord = (100.0, 0.0);
        st.node[1].coord = (0.0, 0.0);
        st.node[0].lw = 10.0;
        st.node[0].rw = 10.0;
        st.node[0].ht = 20.0;
        st.node[1].lw = 10.0;
        st.node[1].rw = 10.0;
        st.node[1].ht = 20.0;
        let sp = SplineInfoTbl::default();
        // node-relative raw spline running left to right, 4 points
        let ps = [(10.0, 0.0), (40.0, 0.0), (70.0, 0.0), (90.0, 0.0)];
        let hn = st.edge[0].head;
        clip_and_install(&mut ctx, &g, &mut st, &sp, 0, 0, hn, &ps).expect("clip_and_install");
        // the spline installed on the edge (the NORMAL root edge itself)
        let spl = st.edge[0].spl.as_ref().expect("ED_spl written");
        assert_eq!(spl.list.len(), 1);
        // arrow_flags on a digraph gives (NONE, NORM); the fixture is a
        // reversed flat edge (equal ranks, tail order 1 > head order 0), so
        // arrow_clip's `swapEnds` swaps the pair onto (NORM, NONE) — the
        // tail end is the one the arrow clip trims
        let bez = &spl.list[0];
        assert_ne!(bez.sflag, 0, "swapEnds moved the arrow to the tail");
        assert_eq!(bez.eflag, 0);
        // the install kept the clipped prefix: the list is the ps window
        // from start through end+3 with the head pulled back by the arrow
        assert!(bez.list.len() >= 4);
        // the swap's geometric observable: the arrow trim runs on the TAIL
        // (sflag), so the spline's first point is pulled back into the
        // arrow-length boundary by bezier_clip's bisection (the exact
        // deterministic value), instead of the head being trimmed at the
        // far end
        assert_eq!(bez.list[0], (21.23046875, 0.0));
        // and the box grew through update_bb_bz to the spline's x extent
        assert_eq!(st.graph(0).bb.1.0, 90.0);
    }

    /// utils.c:569-597 + :624-628 (bridge constraint iii) — the label's
    /// dimen participates in the GD_bb growth.
    #[test]
    fn update_bb_grows_by_the_label_dimen() {
        let mut st = DotState::new();
        st.graphs.push(state::GraphInfo::default());
        st.graphs[0].rankdir = 0;
        let mut l = Label::default();
        l.pos = (50.0, 60.0);
        l.dimen = (20.0, 8.0);
        update_bb(&mut st, 0, &l);
        // C's GD_bb starts zeroed, so a label entirely in the positive
        // quadrant only grows UR (agbindrec's record, utils.c:582-596)
        assert_eq!(st.graph(0).bb, ((0.0, 0.0), (60.0, 64.0)), "addLabelBB");
        // a flip swaps the dimen axes (utils.c:573-577): width becomes
        // dimen.y = 8 and height dimen.x = 20, so UR.y grows to 60 + 10
        st.graph_mut(0).rankdir = 1;
        update_bb(&mut st, 0, &l);
        assert_eq!(st.graph(0).bb.0.0, 0.0, "LL never grows in the positive quadrant");
        assert_eq!(st.graph(0).bb.1.1, 70.0, "the flipped height is dimen.x");
    }

    /// splines.c:336-340 — `add_box`'s shape via its beginpath consumer:
    /// only positive-area boxes enter the path (the boxes[] arrays the flat
    /// edge machinery builds).
    #[test]
    fn path_default_is_c_zeroed() {
        let p = Path::default();
        // C's `path P = {0}`: both ports zeroed (theta 0, clip false), not
        // the Center initializer
        assert!(!p.start.clip);
        assert_eq!(p.start.theta, 0.0);
        assert!(!p.end.defined);
        assert!(p.boxes.is_empty());
        assert!(p.data.is_none());
    }

    /// splines.c:336-340 — `add_box` keeps only positive-area boxes;
    /// zero-width/zero-height/inverted boxes are silently dropped (and the
    /// drop re-indexes completeregularpath's fb/lb window).
    #[test]
    fn add_box_drops_nonpositive_area_boxes() {
        let mut p = Path::default();
        add_box(&mut p, BoxF { ll: (0.0, 0.0), ur: (9.0, 9.0) });
        add_box(&mut p, BoxF { ll: (0.0, 0.0), ur: (0.0, 9.0) }); // zero width
        add_box(&mut p, BoxF { ll: (0.0, 5.0), ur: (9.0, 5.0) }); // zero height
        add_box(&mut p, BoxF { ll: (5.0, 0.0), ur: (1.0, 9.0) }); // inverted x
        add_box(&mut p, BoxF { ll: (0.0, 9.0), ur: (9.0, 1.0) }); // inverted y
        assert_eq!(p.boxes.len(), 1);
        assert_eq!(p.boxes[0], BoxF { ll: (0.0, 0.0), ur: (9.0, 9.0) });
    }

    // -- the oracle pin -----------------------------------------------------

    /// The shared cross-validate asset resolver (the tests/cross_validate.rs
    /// fallback): a worktree prefers the main checkout's assets.
    fn under_cross_validate(rel: &[&str]) -> Option<std::path::PathBuf> {
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let roots = [
            manifest.join("../../../.."),
            manifest.join(".."),
        ];
        roots.iter().map(|root| root.join("cross-validate")).find_map(|cv| {
            let mut p = cv.clone();
            for part in rel {
                p.push(part);
            }
            p.exists().then_some(p)
        })
    }

    /// The T6b oracle pin: the router's installed splines byte-match the
    /// reference `dot -Tdot` edge `pos` strings (output.c:346-368's
    /// `attach_attrs` format, `%.5g` through render::fmt).  Oracle-required
    /// per RULEBOOK §7.6: it panics when the reference build is absent.
    #[test]
    #[ignore]
    fn dot_router_matches_oracle_edge_pos() {
        use crate::render::fmt::fmt_g;
        use std::process::{Command, Stdio};

        let oracle = under_cross_validate(&["ref-root", "bin", "dot"])
            .expect("the reference build is required for this pin");
        assert!(
            oracle.exists(),
            "oracle binary missing at {}",
            oracle.display()
        );

        // The routed shapes: regular multi-rank, a straight pair, self
        // loops, a flat edge, a labeled edge, multi-edges, penwidth /
        // arrowsize, dir=both/back, polyline mode, and a rankdir=LR flip.
        // Port-carrying edges live in the T7a companion pin below
        // ([`dot_router_port_cases_match_oracle`], #[ignore] — byte-exact
        // 6/6 since T7a-2's exact-offset comparison).
        let cases = [
            "digraph{a->b}",
            "digraph{a->b; a->c; b->d; c->d}",
            "digraph{a->b; a->c; b->d; c->e; d->f}",
            "digraph{b->c; a->b; c->d; a->e; e->d}",
            "digraph{a->b; b->c; b->d; d->e; a->e}",
            "digraph{a->a}",
            "digraph{a->a; a->a}",
            "digraph{{rank=same; a; b} a->b}",
            "digraph{a->b [label=\"xx\"]}",
            "digraph{a->b; a->b}",
            "digraph{splines=polyline; a->b; b->c}",
            "digraph{a->b [penwidth=3]; b->c [arrowsize=2]}",
            "digraph{x1->x2 [dir=both]; x2->x3 [dir=back]}",
            // -- port-carrying (T7a) --
            // "digraph{a [shape=record, label=\"<f0> in|<f1> out\"]; b; a:f0:e -> b:n}",

        ];
        // rankdir≠TB runs the router in the flipped frame (`GD_flip`'s
        // beginpath/endpath branches and record_path's flip arm); C's -Tdot
        // prints it through postproc.c's `map_point` rotation once more, so
        // the pin applies that rotation before the translation probe.
        let rotated_cases = [
            "digraph{rankdir=LR; a->b; b->c; a->c}",
            "digraph{rankdir=LR; a->b; a->c; c->d}",
            "digraph{rankdir=BT; a->b; a->c; c->d}",
            "digraph{rankdir=RL; a->b; a->c; c->d}",
        ];

        for (src, rotated) in cases.iter().map(|c| (*c, false)).chain(rotated_cases.iter().map(|c| (*c, true))) {
            // -- the oracle's edge pos strings, in write order --------------
            let c_out = Command::new(&oracle)
                .arg("-Tdot")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .and_then(|mut ch| {
                    use std::io::Write as _;
                    ch.stdin.as_mut().expect("piped").write_all(src.as_bytes())?;
                    ch.wait_with_output()
                })
                .expect("run the oracle");
            assert!(c_out.status.success(), "{src}: oracle rc {:?}", c_out.status);
            let c_text = String::from_utf8_lossy(&c_out.stdout).into_owned();
            // edge pos spans wrap across lines in the writer's output, so
            // the edge values come from a whole-text scan; the node values
            // ("x,y", never wrapped) pair with their statement head per line
            let mut c_pos: Vec<String> = Vec::new();
            {
                let mut scan = c_text.as_str();
                while let Some(idx) = scan.find("pos=\"") {
                    let rest = &scan[idx + 5..];
                    let Some(end) = rest.find('"') else {
                        break;
                    };
                    let value = &rest[..end];
                    if value.starts_with("e,") || value.starts_with("s,") {
                        // the writer wraps long values with a
                        // backslash-newline continuation
                        c_pos.push(value.replace("\\\n", ""));
                    }
                    scan = &rest[end + 1..];
                }
            }
            // node `pos="x,y"` values by NAME (the writer's node order is
            // not the creation order)
            let mut c_node_at: Vec<(String, f64, f64)> = Vec::new();
            let mut current_node: Option<String> = None;
            for line in c_text.lines() {
                let trimmed = line.trim_start();
                // a node statement head: `name\t[attrs…]`
                if let Some((name, tail)) = trimmed.split_once('\t')
                    && tail.starts_with('[')
                    && !name.is_empty()
                    && !name.contains([' ', '"', '='])
                {
                    current_node = Some(name.to_string());
                    continue;
                }
                let Some(idx) = line.find("pos=\"") else {
                    continue;
                };
                let rest = &line[idx + 5..];
                let Some(end) = rest.find('"') else {
                    continue;
                };
                let value = &rest[..end];
                if let (Some((x, y)), Some(name)) = (parse_xy(value), &current_node) {
                    // a node pos (an edge pos always carries e,/s,)
                    c_node_at.push((name.clone(), x, y));
                }
            }

            // -- the port's splines through the same pipeline ---------------
            let mut g = crate::cgraph::parser::parse_dot(src).expect("parse");
            let mut ctx = LayoutCtx::default();
            let st = crate::layout::dot::dotinit::dot_layout(&mut g, &mut ctx)
                .unwrap_or_else(|e| panic!("{src}: layout failed: {e:?}"));
            // output.c:346-368 over the root's out-edges in enumeration
            // order, skipping IGNORED edges and ED_spl == NULL — collected
            // structured, formatted after the translate probe below
            let mut port_spl: Vec<(u32, u32, Pt, Pt, Vec<Pt>)> = Vec::new();
            for n in 0..st.n_real_nodes {
                for e in state::root_out_edges(&st, &g, n) {
                    if st.edge[e].edge_type == IGNORED {
                        continue;
                    }
                    let Some(spl) = &st.edge[e].spl else {
                        continue;
                    };
                    for bez in &spl.list {
                        port_spl.push((
                            bez.sflag,
                            bez.eflag,
                            bez.sp,
                            bez.ep,
                            bez.list.clone(),
                        ));
                    }
                }
            }

            assert_eq!(
                port_spl.len(),
                c_pos.len(),
                "{src}: bezier count mismatch\nport: {port_spl:?}\noracle: {c_pos:?}"
            );
            // The pass translate: C's `gv_postprocess` rotates by Rankdir
            // (`map_point`'s `ccwrotatepf`, postproc.c:87-93 — 90° = perp =
            // (−y, x), 180° = (x, −y), 270° = (y, x)) and subtracts the
            // per-rankdir Offset (postproc.c:658-672).  The sequencer this
            // pin drives ([`dot_layout`]) stops before that pass, so the pin
            // applies it from the placed `GD_bb` — the EXACT offset, not a
            // shift fitted to the oracle's %.5g-rounded node positions
            // (which quantized the comparison and faked ≤0.001pt residuals).
            // C's `map_point` (postproc.c:87-93).
            let rd = st.graph(DOT_ROOT).rankdir;
            let xform = |p: Pt| match if rotated { rd } else { 0 } {
                1 => (-p.1, p.0),
                2 => (p.0, -p.1),
                3 => (p.1, p.0),
                _ => p,
            };
            let our_at = |name: &str| -> Option<Pt> {
                (0..st.n_real_nodes).find_map(|i| {
                    (g.node(i).name == name).then(|| xform(st.node[i].coord))
                })
            };
            // (the additive shift is `-Offset`: the pin adds it, C
            // subtracts the Offset)
            let (dx, dy) = {
                let bb = st.graph(DOT_ROOT).bb;
                match if rotated { rd } else { 0 } {
                    1 => (bb.1.1, -bb.0.0),
                    2 => (-bb.0.0, bb.1.1),
                    3 => (-bb.0.1, -bb.0.0),
                    _ => (-bb.0.0, -bb.0.1),
                }
            };
            for (name, cx, cy) in &c_node_at {
                let Some((ox, oy)) = our_at(name) else {
                    panic!("{src}: oracle node {name} unknown");
                };
                assert!(
                    (cx - (ox + dx)).abs() < 1e-9 && (cy - (oy + dy)).abs() < 1e-9,
                    "{src}: node {name} pos is not a pure transform of the placed coord \
                     (c=({cx},{cy}) ours=({},{}), shift=({dx},{dy}))",
                    ox,
                    oy
                );
            }
            let y_dir = |y: f64| y; // Y_invert is false by default
            let mut port_pos: Vec<String> = Vec::new();
            for (sflag, eflag, sp, ep, list) in &port_spl {
                let mut out = String::new();
                let (spx, spy) = xform(*sp);
                let (epx, epy) = xform(*ep);
                if *sflag != 0 {
                    out.push_str(&format!(
                        "s,{},{} ",
                        fmt_g(spx + dx, 5),
                        fmt_g(y_dir(spy + dy), 5)
                    ));
                }
                if *eflag != 0 {
                    out.push_str(&format!(
                        "e,{},{} ",
                        fmt_g(epx + dx, 5),
                        fmt_g(y_dir(epy + dy), 5)
                    ));
                }
                for (j, p) in list.iter().enumerate() {
                    if j > 0 {
                        out.push(' ');
                    }
                    let (px, py) = xform(*p);
                    out.push_str(&format!("{},{}", fmt_g(px + dx, 5), fmt_g(y_dir(py + dy), 5)));
                }
                port_pos.push(out);
            }
            for (i, (a, b)) in port_pos.iter().zip(c_pos.iter()).enumerate() {
                assert_eq!(a, b, "{src}: spline {i} diverges");
            }
        }
    }

    /// T7a companion pin: port-carrying edges through the full pipeline —
    /// compass ports on a box, user-assigned record field ports (ids defined
    /// in the record label, matched case-sensitive per `map_rec_port`
    /// shapes.c:3716-3730), mixed compass+record, dyna `_`, and the whole
    /// custom-ports.gv corpus file.  Byte-exact 6/6 (T7a-2: the two cases
    /// that carried a "≤0.001pt x-residual" were a pin artifact — the shift
    /// was fitted to the oracle's %.5g-rounded node positions, quantizing
    /// every formatted value by up to ±5e-4; the exact `-Offset` from
    /// `GD_bb` compares the placed doubles, and `dot -Tdot` is byte-identical
    /// for both cases through the binaries).  Oracle-required per RULEBOOK
    /// §7.6.
    #[test]
    #[ignore]
    fn dot_router_port_cases_match_oracle() {
        let cases = [
            "digraph{a [shape=box]; b; a:ne -> b:sw}",
            "digraph{a [shape=box]; b; a:s -> b:n; b:e -> a:w}",
            "digraph{a [shape=record, label=\"<p1> x|<p2> y\"]; b [shape=record, label=\"<q1> m|<q2> n\"]; a:p1 -> b:q2}",
            "digraph{a [shape=record, label=\"<f0> in|<f1> out\"]; b; a:f0:e -> b:n}",
            "digraph{a; b; a:_ -> b}",
            "digraph{a [shape=box, style=rounded]; b; c [shape=record, label=\"<n> north|<s> south\"]; a:ne -> b:sw; a:s -> b:n; b:e -> a:w; c:n -> a:n; b:se -> c:s}",
        ];
        let mut diverged: Vec<(usize, String)> = Vec::new();
        for (ci, src) in cases.iter().enumerate() {
            if let Err(detail) = assert_port_case(src) {
                diverged.push((ci, detail));
            }
        }
        assert!(
            diverged.is_empty(),
            "port-case divergences: {diverged:#?}"
        );
    }

    /// One port-case byte comparison; returns the divergence detail instead
    /// of panicking so the companion pin can report the whole residual set.
    fn assert_port_case(src: &str) -> Result<(), String> {
        use crate::render::fmt::fmt_g;
        use std::process::{Command, Stdio};

        let oracle = under_cross_validate(&["ref-root", "bin", "dot"])
            .expect("the reference build is required for this pin");
        let c_out = Command::new(&oracle)
            .arg("-Tdot")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .and_then(|mut ch| {
                use std::io::Write as _;
                ch.stdin.as_mut().expect("piped").write_all(src.as_bytes())?;
                ch.wait_with_output()
            })
            .expect("run the oracle");
        assert!(c_out.status.success(), "{src}: oracle rc {:?}", c_out.status);
        let c_text = String::from_utf8_lossy(&c_out.stdout).into_owned();
        let mut c_pos: Vec<String> = Vec::new();
        {
            let mut scan = c_text.as_str();
            while let Some(idx) = scan.find("pos=\"") {
                let rest = &scan[idx + 5..];
                let Some(end) = rest.find('"') else { break };
                let value = &rest[..end];
                if value.starts_with("e,") || value.starts_with("s,") {
                    c_pos.push(value.replace("\\\n", ""));
                }
                scan = &rest[end + 1..];
            }
        }
        let mut g = crate::cgraph::parser::parse_dot(src).expect("parse");
        let mut ctx = LayoutCtx::default();
        let st = crate::layout::dot::dotinit::dot_layout(&mut g, &mut ctx)
            .map_err(|e| format!("layout failed: {e:?}"))?;
        // the oracle's node pos values pair with their names; the pending
        // translate is derived from the first pair (same normalization as
        // [`dot_router_matches_oracle_edge_pos`])
        let mut c_node_at: Vec<(String, f64, f64)> = Vec::new();
        let mut current_node: Option<String> = None;
        for line in c_text.lines() {
            let trimmed = line.trim_start();
            if let Some((name, tail)) = trimmed.split_once('\t')
                && tail.starts_with('[')
                && !name.is_empty()
                && !name.contains([' ', '"', '='])
            {
                current_node = Some(name.to_string());
                continue;
            }
            let Some(idx) = line.find("pos=\"") else { continue };
            let rest = &line[idx + 5..];
            let Some(end) = rest.find('"') else { continue };
            let value = &rest[..end];
            if let (Some((x, y)), Some(name)) = (parse_xy(value), &current_node) {
                c_node_at.push((name.clone(), x, y));
            }
        }
        let our_at = |name: &str| -> Option<Pt> {
            (0..st.n_real_nodes).find_map(|i| {
                (g.node(i).name == name).then_some(st.node[i].coord)
            })
        };
        // The additive shift is the pass translate's exact `-Offset`
        // (postproc.c:658-672, rankdir TB here).  Deriving it from the
        // oracle's %.5g-rounded node positions instead quantized every
        // formatted value to ±5e-4 and faked the ≤0.001pt residuals this
        // pin's doc used to carry.
        let (dx, dy) = {
            let bb = st.graph(DOT_ROOT).bb;
            (-bb.0.0, -bb.0.1)
        };
        // every oracle node position must still be our placed coord plus
        // that one shift, to the oracle's %.5g print precision
        for (name, cx, cy) in &c_node_at {
            let Some((ox, oy)) = our_at(name) else {
                panic!("oracle node {name} unknown");
            };
            assert!(
                (cx - (ox + dx)).abs() < 1e-3 && (cy - (oy + dy)).abs() < 1e-3,
                "node {name} pos is not one translation of the placed coord                  (c=({cx},{cy}) ours=({ox},{oy}), shift=({dx},{dy}))"
            );
        }
        let mut port_pos: Vec<String> = Vec::new();
        for n in 0..st.n_real_nodes {
            for e in state::root_out_edges(&st, &g, n) {
                if st.edge[e].edge_type == IGNORED {
                    continue;
                }
                let Some(spl) = &st.edge[e].spl else { continue };
                for bez in &spl.list {
                    let mut out = String::new();
                    if bez.sflag != 0 {
                        out.push_str(&format!(
                            "s,{},{} ",
                            fmt_g(bez.sp.0 + dx, 5),
                            fmt_g(bez.sp.1 + dy, 5)
                        ));
                    }
                    if bez.eflag != 0 {
                        out.push_str(&format!(
                            "e,{},{} ",
                            fmt_g(bez.ep.0 + dx, 5),
                            fmt_g(bez.ep.1 + dy, 5)
                        ));
                    }
                    for (j, p) in bez.list.iter().enumerate() {
                        if j > 0 {
                            out.push(' ');
                        }
                        out.push_str(&format!(
                            "{},{}",
                            fmt_g(p.0 + dx, 5),
                            fmt_g(p.1 + dy, 5)
                        ));
                    }
                    port_pos.push(out);
                }
            }
        }
        if port_pos.len() != c_pos.len() {
            return Err(format!(
                "bezier count mismatch: port {port_pos:?} vs oracle {c_pos:?}"
            ));
        }
        for (i, (a, b)) in port_pos.iter().zip(c_pos.iter()).enumerate() {
            if a != b {
                return Err(format!("spline {i}: port {a:?} vs oracle {b:?}"));
            }
        }
        Ok(())
    }

    /// `%lf,%lf` for a node `pos` value.
    fn parse_xy(v: &str) -> Option<(f64, f64)> {
        let (x, rest) = v.split_once(',')?;
        let x: f64 = x.parse().ok()?;
        let y: f64 = rest.parse().ok()?;
        Some((x, y))
    }
}
