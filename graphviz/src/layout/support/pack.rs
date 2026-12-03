//! pack.c — module for packing disconnected graphs together
//! (`lib/pack/pack.c`, 1304 lines + `pack.h`), the Freivalds polyomino
//! packer: it lays a set of already-laid-out graphs (or bare rectangles)
//! out side by side without overlap.  A **callable library module** at T7,
//! unwired by contract — C's live dot caller is `doDot`'s pack branch
//! (doDot at dotinit.c:437, the pack branch ≈:449-492, `attachPos` :484,
//! `packSubgraphs` :485), which this build's sequencer has not reached.
//!
//! # 1:1 function ledger (pack.c line anchors, pack.h API rows)
//!
//! | C (pack.c / pack.h) | Rust | tier |
//! |---|---|---|
//! | `GRID` :37-40 | [`grid`] | live |
//! | `CVAL`/`CELL` :44-47 | [`cval`]/[`cell_of`] | live |
//! | `computeStep` :65-98 | [`compute_step`] | live |
//! | `cmpf` :103-114 | [`cmpf`] | live |
//! | `sgn` :117 | (inlined in [`fill_line`]) | live |
//! | `fillLine` :122-165 | [`fill_line`] | live |
//! | `fillEdge` :170-222 | [`fill_edge`] | live (ED_spl/coord reads parameterized — see below) |
//! | `genBox` :227-265 | [`gen_box`] | live |
//! | `genPoly` :276-415 | [`gen_poly`] | graph-half, live against the schema |
//! | `fits` :420-453 | [`fits`] | live |
//! | `placeFixed` :459-474 | [`place_fixed`] | live |
//! | `placeGraph` :481-539 | [`place_graph`] | live |
//! | `ucmpf` :554-566 | [`ucmpf`] | live |
//! | `acmpf` :569-579 | [`acmpf`] | live |
//! | `INC` :588-602 | [`inc`] | live |
//! | `arrayRects` :604-714 | [`array_rects`] | live |
//! | `polyRects` :716-759 | [`poly_rects`] | live |
//! | `polyGraphs` :785-889 | [`poly_graphs`] | graph-half, `compute_bb` scaffold |
//! | `putGraphs` :891-928 | [`put_graphs`] | graph-half, `compute_bb` scaffold |
//! | `putRects` :930-940 | [`put_rects`] | live |
//! | `packRects` :951-970 | [`pack_rects`] | live |
//! | `shiftEdge` :973-996 | [`shift_edge`] | graph-half, live against the emit surface |
//! | `shiftGraph` :998-1016 | [`shift_graph`] | graph-half, live |
//! | `shiftGraphs` :1040-1079 | [`shift_graphs`] | graph-half, live |
//! | `packGraphs` :1092-1101 | [`pack_graphs`] | graph-half |
//! | `packSubgraphs` :1107-1127 | [`pack_subgraphs`] | graph-half, `compute_bb` scaffold |
//! | `pack_graph` :1130-1141 | [`pack_graph`] | graph-half, `dotneato_postprocess` scaffold |
//! | `chkFlags` :1143-1186 | [`chk_flags`] | live |
//! | `mode2Str` :1188-1206 | — | feeds only the Verbose trace (below); no port |
//! | `parsePackModeInfo` :1211-1251 | [`parse_pack_mode_info`] | live |
//! | `getPackModeInfo` :1256-1258 | [`get_pack_mode_info`] | live |
//! | `getPackMode` :1260-1263 | [`get_pack_mode`] | live |
//! | `getPack` :1269-1282 | [`get_pack`] | live |
//! | `getPackInfo` :1284-1297 | [`get_pack_info`] | live |
//!
//! pack.h's remaining API — `ccomps`/`pccomps` (+ `graphviz_node_induce`) —
//! landed at W1 as the sibling module [`crate::layout::support::ccomps`]
//! (lib/pack/ccomps.c; the controller's 2026-10-03 rulings dropped
//! `isConnected` and hold `cccomps`/`mapClust` with dot's landed surface).
//!
//! # Closure decisions (per item)
//!
//! * **`PointSet` (lib/common/pointset.c:1-116)** — ported below as the
//!   private [`PointSet`]: `newPS`/`freePS`/`insertPS`/`addPS`/`inPS`/
//!   `sizeOf`/`pointsOf`.  C's `Dtoset` keyed by `cmppair` becomes a
//!   sorted, deduped vector with the same comparator, so `pointsOf`'s
//!   iteration order — the polyomino cell order — is C's `dtflatten` order
//!   exactly, without a hash container (RULEBOOK §1).  Promotion target if
//!   a second consumer lands (ortho, M2): `common`, once-rule.
//! * **`compute_bb` (utils.c:633-693)** — NOT ported: it folds the
//!   graph-label/xlabel records (`GD_label`, `ND_xlabel`, `ED_*_label`,
//!   with their `set` bits and dims, through `addLabelBB`), whose producers
//!   are T7a's.  Loud [`compute_bb`] scaffold at its three pack.c call
//!   sites (:801, :907, :1116) — the `enqueue_neighbors` precedent.
//! * **`dotneato_postprocess` (postproc.c)** — NOT ported (T7a/T8); loud
//!   scaffold at pack.c:1139 inside [`pack_graph`].
//! * **`Verbose` traces (pack.c:89-95, 257-262, 406-411, 449-451, 635-638,
//!   722-723, 753-756, 815-818, 826-827, 883-886, 1242-1249)** — the T2-R1
//!   documented-unported trace channel (`fprintf(stderr, …)` under the
//!   process-global `Verbose`): never emitted, like rank.c:561.  No reads
//!   remain — C's `root`/`l2` locals that only traces consume are not
//!   computed.
//! * **`mkClustMap`/`findCluster`** — compound.c's closure, not pack.c's;
//!   ported in `layout::dot::compound` (that module's docs).
//! * **`ND_pos` inches** — C's pack library works in points but
//!   `shiftGraphs` adds `PS2INCH(dx)` to `ND_pos` (inches; allocated by
//!   doDot's `attachPos`, dotinit.c:358-369).  The port's
//!   [`state::NodeInfo::pos`] is the same optional inches pair (T5-R1's
//!   schema note).
//!
//! # Redesign-class parameterizations (behavior-neutral)
//!
//! * `ng` is always the array's length at every C call site, so the port
//!   takes the slice and derives it.
//! * `fillEdge(e, …)`'s two reads off the edge — `ED_spl(e)` and
//!   `coord(aghead(e))` — are [`fill_edge`]'s `spl`/`head_coord`
//!   arguments; the caller indexes the emit surface
//!   (`ModelLayout::splines`, root-edge arena order — real edges only
//!   here, where the emit row and C's `ED_spl(e)` coincide) and the arena.
//! * The graph-half's `Agraph_t **gs` is the component arena indices
//!   [`GraphIx`] of ONE shared [`DotState`] — C's components are subgraphs
//!   sharing their `ND_`/`GD_` records, and the port's arena models the
//!   same sharing (doDot's `initSubg` makes per-component `GD_` records,
//!   not per-component node pools).
//! * `genPoly`'s node coordinates: C reads `coord(n)`
//!   (utils.c:159-168 = `POINTS_PER_INCH * ND_pos(n)`), NOT
//!   `ND_coord(n)`; the port reads `NodeInfo::coord`.  Equal at the live
//!   call site only because doDot runs `attachPos` (dotinit.c:484:
//!   `ND_pos = PS2INCH(ND_coord)`) before `packSubgraphs` (:485) —
//!   `72*(x/72)` differs from `x` by ≤1 ulp, which `.round()` absorbs
//!   except within ~2 ulp of a half-integer cell boundary.  THE WIRING
//!   WAVE MUST PAIR THESE: port `attachPos`/`resetCoord` with the doDot
//!   pack branch (or switch these reads to the attachPos round-trip), so
//!   the substitution is real equivalence, not coincidence.
//!
//! # Module-DAG note (for the integration ruling)
//!
//! This module imports [`crate::layout::dot::state`] — a support→engine
//! edge the design §5 sketch did not draw.  It is the C header-sharing
//! relation, not a new dependency direction: lib/pack includes lib/common's
//! `types.h` (pack.h:41) and operates on the same `ND_`/`GD_` records
//! dotgen does; `layout::dot::state` IS those records in the port.  The
//! alternative — a private record copy in support — would duplicate the
//! schema (the once-rule's violation).  If the controller prefers strict
//! support-downward edges, the move is mechanical: promote `state`'s
//! record structs to a shared module and re-point both importers.
//!
//! # DEV-009 / bug-compat notes
//!
//! * `computeStep`'s `assert(d >= 0)` (pack.c:82) is live in the reference
//!   build — `debug_assert!` (the flat.rs convention).
//! * C's `qsort`/`gv_sort` are glibc mergesort — stable; the port's
//!   `sort_by` is stable, so perim/value ties keep C's original order (the
//!   ledger-18 dependency, now load-bearing here: the packing order IS
//!   observable output).
//! * `shiftGraphs` dereferences `ND_pos(n)` unconditionally (pack.c:1064);
//!   the port's `expect` names the missing `attachPos` precondition — C
//!   segfaults on the same path.
//! * `putGraphs`' `sortv` read and `getPack`'s `sscanf("%d")` use
//!   [`sscanf_int`] (strtol semantics, 32-bit store).

// The module is complete but UNWIRED at T7 (module docs): the dead-code
// analysis cannot see the doDot pack branch (dotinit.c:441-487), so it opts
// out.
#![allow(dead_code, reason = "module transcribed from C; unwired shapes kept for parity")]

#![allow(clippy::disallowed_macros, reason = "verbose (-v) tracing is C-parity output, transcribed verbatim")]

use crate::cgraph::model::{AttrCat, Boxf, Graph, Layout as ModelLayout, Pt, Spline};
use crate::common::shape::POINTS_PER_INCH;
use crate::common::postproc::add_label_bb;
use crate::layout::dot::state::{self, c_round, DotState, EdgeIx, GraphIx, VNodeId};

/// pack.h:57-63 — the `pack_info.flags` bits.
pub const PK_COL_MAJOR: u32 = 1 << 0;
/// pack.h:58.
pub const PK_USER_VALS: u32 = 1 << 1;
/// pack.h:59.
pub const PK_LEFT_ALIGN: u32 = 1 << 2;
/// pack.h:60.
pub const PK_RIGHT_ALIGN: u32 = 1 << 3;
/// pack.h:61.
pub const PK_TOP_ALIGN: u32 = 1 << 4;
/// pack.h:62.
pub const PK_BOT_ALIGN: u32 = 1 << 5;
/// pack.h:63.
pub const PK_INPUT_ORDER: u32 = 1 << 6;

/// pack.h:55 — `pack_mode`, granularity and method; the declaration order
/// is C's enum order (`l_undef < l_clust < … < l_aspect`), which
/// `putGraphs`' `pinfo->mode <= l_graph` dispatch compares numerically
/// (pack.c:900).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum PackMode {
    /// `l_undef` — unspecified.
    #[default]
    Undef = 0,
    /// `l_clust` — polyomino using nodes, edges and top-level clusters.
    Clust,
    /// `l_node` — polyomino using nodes and edges.
    Node,
    /// `l_graph` — polyomino using the graph bounding box.
    Graph,
    /// `l_array` — array based on graph bounding boxes.
    Array,
    /// `l_aspect` — tiling preserving aspect ratio (pack.c has no
    /// implementation: `putGraphs` falls through to `NULL` for it).
    Aspect,
}

/// pack.h:65.
pub type PackVal = u32;

/// pack.h:67-76 — `pack_info`.  C leaves `aspect` uninitialized in
/// `pack_graph`'s stack instance and never reads it (l_aspect has no
/// pack.c implementation; the only read is the Verbose trace), so the
/// port's default 0.0 is observationally identical.
#[derive(Clone, Debug, Default)]
pub struct PackInfo {
    /// pack.h:68 — desired aspect ratio (`float` in C).
    pub aspect: f32,
    /// pack.h:69 — row/column size.
    pub sz: i32,
    /// pack.h:70 — margin left around objects, in points.
    pub margin: u32,
    /// pack.h:71 — use splines in constructing graph shape.
    pub do_splines: bool,
    /// pack.h:72 — granularity and method.
    pub mode: PackMode,
    /// pack.h:73 — `fixed[i]` implies g[i] should not be moved; `None` =
    /// C's NULL.
    pub fixed: Option<Vec<bool>>,
    /// pack.h:74 — array sort numbers; `putGraphs` fills it under
    /// PK_USER_VALS and frees it after `arrayRects` (pack.c:912-922), which
    /// the port mirrors by clearing the field.
    pub vals: Option<Vec<PackVal>>,
    /// pack.h:75 — the PK_* bits.
    pub flags: u32,
}

/// const.h:142 — the cluster-box margin default (`CL_OFFSET`), the
/// `dfltMargin` both dot callers pass (doDot's `getPack(g, -1, CL_OFFSET)`
/// and `pack_graph`'s `getPackInfo(root, l_graph, CL_OFFSET, &info)`).
const CL_OFFSET: i32 = 8;

/// pack.c:32 — max. avg. polyomino size.
const C100: f64 = 100.0;

// ---------------------------------------------------------------------------
// PointSet — the lib/common/pointset.c port (module-docs closure record)
// ---------------------------------------------------------------------------

/// C `PointSet` (pointset.c) — the `Dtoset` of pointf keyed by `cmppair`
/// (pointset.c:24-38): sorted by x then y, duplicates dropped.  The port
/// keeps the sorted vector, so `pointsOf`'s order (the polyomino cell
/// order, pointset.c:96-108) is C's `dtflatten` order exactly.
#[derive(Clone, Default)]
struct PointSet {
    pts: Vec<Pt>,
}

/// `cmppair` (pointset.c:24-38) — x then y, no tolerance.  The cell values
/// are integer-valued doubles (rounded/CVAL'd), so NaN never reaches the
/// comparator; the `<`/`>` arms are transcribed directly.
fn cmppair(a: &Pt, b: &Pt) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    if a.0 > b.0 {
        return Ordering::Greater;
    }
    if a.0 < b.0 {
        return Ordering::Less;
    }
    if a.1 > b.1 {
        return Ordering::Greater;
    }
    if a.1 < b.1 {
        return Ordering::Less;
    }
    Ordering::Equal
}

impl PointSet {
    /// `newPS` (pointset.c:52-54).
    fn new() -> PointSet {
        PointSet { pts: Vec::new() }
    }

    /// `dtsearch` position (binary, by `cmppair`).
    fn position(&self, pt: Pt) -> Result<usize, usize> {
        self.pts.binary_search_by(|probe| cmppair(probe, &pt))
    }

    /// `insertPS` (pointset.c:60-69): a duplicate keeps the stored entry
    /// (the Dtoset's rejected re-insert).
    fn insert(&mut self, pt: Pt) {
        match self.position(pt) {
            Ok(_) => {}
            Err(at) => self.pts.insert(at, pt),
        }
    }

    /// `addPS` (pointset.c:71-79).
    fn add(&mut self, x: f64, y: f64) {
        self.insert((x, y));
    }

    /// `inPS` (pointset.c:81-85).
    fn contains(&self, pt: Pt) -> bool {
        self.position(pt).is_ok()
    }

    /// `sizeOf` (pointset.c:91-93).
    fn len(&self) -> usize {
        self.pts.len()
    }

    /// `pointsOf` (pointset.c:95-108) — the cells in `dtflatten` order.
    fn points(&self) -> Vec<Pt> {
        self.pts.clone()
    }
}

// ---------------------------------------------------------------------------
// the file's own primitives
// ---------------------------------------------------------------------------

/// `GRID` (pack.c:37-40) — cells required by size `x` at cell size `s`.
fn grid(x: f64, s: i32) -> i32 {
    let required = (x / s as f64).ceil();
    required as i32
}

/// `CVAL` (pack.c:44) — index of the cell containing `v`; the macro's
/// operands are doubles (`p.x`), so both arms are double arithmetic.
fn cval(v: f64, s: i32) -> f64 {
    if v >= 0.0 {
        v / s as f64
    } else {
        (v + 1.0) / s as f64 - 1.0
    }
}

/// `CELL` (pack.c:47) — set `p` to the cell containing it.
fn cell_of(p: &mut Pt, s: i32) {
    p.0 = cval(p.0, s);
    p.1 = cval(p.1, s);
}

/// `MOVEPT` (pack.c:34).
fn move_pt(p: &mut Pt, dx: f64, dy: f64) {
    p.0 += dx;
    p.1 += dy;
}

/// C `ginfo` (pack.c:49-54) — one polyomino (`nc` is the cells' length in
/// the port; C carries it beside the pointer).
#[derive(Clone, Default)]
struct GInfo {
    /// half size of the bounding rectangle perimeter.
    perim: i32,
    /// cells in covering polyomino, in `pointsOf` order.
    cells: Vec<Pt>,
    /// index in the original array.
    index: usize,
}

/// C `ainfo` (pack.c:56-60).
#[derive(Clone, Copy)]
struct AInfo {
    width: f64,
    height: f64,
    index: usize,
}

/// `computeStep` (pack.c:65-98) — the quadratic's larger root, truncated.
fn compute_step(ng: usize, bbs: &[Boxf], margin: u32) -> i32 {
    let a = C100 * ng as f64 - 1.0;
    let mut b = 0.0f64;
    let mut c = 0.0f64;
    for &bb in bbs {
        let w = bb.1.0 - bb.0.0 + 2.0 * margin as f64;
        let h = bb.1.1 - bb.0.1 + 2.0 * margin as f64;
        b -= w + h;
        c -= w * h;
    }
    let d = b * b - 4.0 * a * c;
    debug_assert!(d >= 0.0, "pack.c:82 assert(d >= 0)");
    let r = d.sqrt();
    let l1 = (-b + r) / (2.0 * a);
    // C computes `l2` beside `l1`, but reads it only under `Verbose > 2`
    // (pack.c:92) — the unported trace channel — so the port does not
    // compute it.
    let mut root = l1 as i32;
    if root == 0 {
        root = 1;
    }
    root
}

/// `cmpf` (pack.c:103-114) — polyomino order, descending perimeter; ties
/// keep the original order (the stable glibc mergesort, module docs).
fn cmpf(x: &GInfo, y: &GInfo) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    // flip order to get descending array
    if y.perim < x.perim {
        return Ordering::Less;
    }
    if y.perim > x.perim {
        return Ordering::Greater;
    }
    Ordering::Equal
}

/// `sgn` (pack.c:117) and `fillLine` (pack.c:122-165) — Bresenham's
/// algorithm (Graphics Gems I, pp. 99-100) through the integer cells from
/// `p` to `q`, `ROUND`-ing the endpoints (arith.h:48 via
/// [`state::c_round`]).
fn fill_line(p: Pt, q: Pt, ps: &mut PointSet) {
    let x1 = c_round(p.0);
    let y1 = c_round(p.1);
    let x2 = c_round(q.0);
    let y2 = c_round(q.1);

    let dx = x2 - x1;
    let ax = dx.abs() << 1;
    let sx = if dx > 0 { 1 } else { -1 }; // sgn (0 maps to -1, as in C)
    let dy = y2 - y1;
    let ay = dy.abs() << 1;
    let sy = if dy > 0 { 1 } else { -1 };

    let mut x = x1;
    let mut y = y1;
    if ax > ay {
        // x dominant
        let mut d = ay - (ax >> 1);
        loop {
            ps.add(x as f64, y as f64);
            if x == x2 {
                return;
            }
            if d >= 0 {
                y += sy;
                d -= ax;
            }
            x += sx;
            d += ay;
        }
    } else {
        // y dominant
        let mut d = ax - (ay >> 1);
        loop {
            ps.add(x as f64, y as f64);
            if y == y2 {
                return;
            }
            if d >= 0 {
                x += sx;
                d -= ay;
            }
            y += sy;
            d += ax;
        }
    }
}

/// `fillEdge` (pack.c:170-222) — the cells the edge covers: the straight
/// line to the head when `do_s` is false or the edge has no spline,
/// otherwise the polyline through the spline's control points and anchors.
/// The C signature's two edge reads (`ED_spl(e)`, `coord(aghead(e))`) are
/// the `spl`/`head_coord` parameters (module docs).
fn fill_edge(
    spl: Option<&Spline>,
    head_coord: Pt,
    p: Pt,
    ps: &mut PointSet,
    dx: f64,
    dy: f64,
    ssize: i32,
    do_s: bool,
) {
    // (C's `pt = p` is the line-segment arm's start point; the spline arm
    // below rebinds it per segment, so the outer binding never mutates.)
    let pt = p;

    // If doS is false or the edge has not splines, use line segment
    let spl = if do_s { spl } else { None };
    let Some(spl) = spl else {
        let mut hpt = head_coord;
        move_pt(&mut hpt, dx, dy);
        cell_of(&mut hpt, ssize);
        fill_line(pt, hpt, ps);
        return;
    };

    for bz in &spl.list {
        let (mut pt, mut hpt, mut k) = if bz.sflag != 0 {
            (bz.sp, bz.list[0], 1usize)
        } else {
            (bz.list[0], bz.list[1], 2usize)
        };
        move_pt(&mut pt, dx, dy);
        cell_of(&mut pt, ssize);
        move_pt(&mut hpt, dx, dy);
        cell_of(&mut hpt, ssize);
        fill_line(pt, hpt, ps);

        while k < bz.list.len() {
            pt = hpt;
            hpt = bz.list[k];
            move_pt(&mut hpt, dx, dy);
            cell_of(&mut hpt, ssize);
            fill_line(pt, hpt, ps);
            k += 1;
        }

        if bz.eflag != 0 {
            pt = hpt;
            hpt = bz.ep;
            move_pt(&mut hpt, dx, dy);
            cell_of(&mut hpt, ssize);
            fill_line(pt, hpt, ps);
        }
    }
}

/// `genBox` (pack.c:227-265) — the polyomino of the box's covered cells
/// (rounded, CELL'd from `center`, margins applied), plus the perimeter
/// half-sum from the unrounded box.
fn gen_box(bb0: Boxf, info: &mut GInfo, ssize: i32, margin: u32, center: Pt) {
    let bb = (
        (bb0.0.0.round(), bb0.0.1.round()),
        (bb0.1.0.round(), bb0.1.1.round()),
    );
    let mut ps = PointSet::new();

    let mut ll = (center.0 - margin as f64, center.1 - margin as f64);
    let mut ur = (
        center.0 + bb.1.0 - bb.0.0 + margin as f64,
        center.1 + bb.1.1 - bb.0.1 + margin as f64,
    );
    cell_of(&mut ll, ssize);
    ll = (ll.0.round(), ll.1.round());
    cell_of(&mut ur, ssize);
    ur = (ur.0.round(), ur.1.round());

    let mut x = ll.0;
    while x <= ur.0 {
        let mut y = ll.1;
        while y <= ur.1 {
            ps.add(x, y);
            y += 1.0;
        }
        x += 1.0;
    }

    info.cells = ps.points();
    let w = grid(bb0.1.0 - bb0.0.0 + 2.0 * margin as f64, ssize);
    let h = grid(bb0.1.1 - bb0.0.1 + 2.0 * margin as f64, ssize);
    info.perim = w + h;
}

/// C `ND_xsize(n)` (types.h:537).
fn nd_xsize(st: &DotState, n: usize) -> f64 {
    st.node[n].lw + st.node[n].rw
}

/// C `ND_ysize(n)` (types.h:538).
fn nd_ysize(st: &DotState, n: usize) -> f64 {
    st.node[n].ht
}

/// `genPoly` (pack.c:276-415) — the node/edge-level polyomino.  Returns 0
/// (C's only return; the nonzero arm at pack.c:845 is unreachable — C's
/// `genPoly` always returns 0 — so the port's signature mirrors the int
/// contract).
fn gen_poly(
    st: &mut DotState,
    g: &Graph,
    gi: GraphIx,
    root: Option<GraphIx>,
    info: &mut GInfo,
    ssize: i32,
    pinfo: &PackInfo,
    center: Pt,
    layout: &ModelLayout,
) -> i32 {
    // `eg = root ? root : g` — the graph whose edges the walk uses
    let eg = root.unwrap_or(gi);
    let margin = pinfo.margin;
    let do_splines = pinfo.do_splines;

    let mut ps = PointSet::new();
    let dx = center.0 - st.graph(gi).bb.0.0.round();
    let dy = center.1 - st.graph(gi).bb.0.1.round();

    if pinfo.mode == PackMode::Clust {
        // backup the alg data
        let nodes = state::members_of(st, g, gi);
        let alg_backup: Vec<Option<EdgeIx>> = nodes.iter().map(|&n| st.node[n].alg).collect();
        for &n in &nodes {
            st.node[n].alg = None;
        }

        // do bbox of top clusters
        for i in 0..st.graph(gi).n_cluster {
            let subg = st.graph(gi).clusters[i];
            let gbb = st.graph(subg).bb;
            let mut bb = (
                (gbb.0.0.round(), gbb.0.1.round()),
                (gbb.1.0.round(), gbb.1.1.round()),
            );
            if bb.1.0 > bb.0.0 && bb.1.1 > bb.0.1 {
                move_pt(&mut bb.0, dx, dy);
                move_pt(&mut bb.1, dx, dy);
                bb.0.0 -= margin as f64;
                bb.0.1 -= margin as f64;
                bb.1.0 += margin as f64;
                bb.1.1 += margin as f64;
                cell_of(&mut bb.0, ssize);
                bb.0 = (bb.0.0.round(), bb.0.1.round());
                cell_of(&mut bb.1, ssize);
                bb.1 = (bb.1.0.round(), bb.1.1.round());

                let mut x = bb.0.0;
                while x <= bb.1.0 {
                    let mut y = bb.0.1;
                    while y <= bb.1.1 {
                        ps.add(x, y);
                        y += 1.0;
                    }
                    x += 1.0;
                }

                // note which nodes are in clusters
                for n in state::members_of(st, g, subg) {
                    st.node[n].clust = Some(subg);
                }
            }
        }

        // now do remaining nodes and edges
        for &n in &nodes {
            let ptf = st.node[n].coord;
            let mut pt = (ptf.0.round(), ptf.1.round());
            move_pt(&mut pt, dx, dy);
            if st.node[n].clust.is_none() {
                // n is not in a top-level cluster
                let s2 = (
                    (margin as f64 + nd_xsize(st, n) / 2.0).round(),
                    (margin as f64 + nd_ysize(st, n) / 2.0).round(),
                );
                let mut ll = (pt.0 - s2.0, pt.1 - s2.1);
                let mut ur = (pt.0 + s2.0, pt.1 + s2.1);
                cell_of(&mut ll, ssize);
                ll = (ll.0.round(), ll.1.round());
                cell_of(&mut ur, ssize);
                ur = (ur.0.round(), ur.1.round());

                let mut x = ll.0;
                while x <= ur.0 {
                    let mut y = ll.1;
                    while y <= ur.1 {
                        ps.add(x, y);
                        y += 1.0;
                    }
                    x += 1.0;
                }

                cell_of(&mut pt, ssize);
                pt = (pt.0.round(), pt.1.round());
                for e in state::graph_out_edges(st, g, eg, n) {
                    let spl = layout.splines[e].as_ref();
                    let head_coord = st.node[st.edge[e].head].coord;
                    fill_edge(spl, head_coord, pt, &mut ps, dx, dy, ssize, do_splines);
                }
            } else {
                cell_of(&mut pt, ssize);
                pt = (pt.0.round(), pt.1.round());
                for e in state::graph_out_edges(st, g, eg, n) {
                    // `if (ND_clust(n) == ND_clust(aghead(e))) continue;`
                    if st.node[n].clust == st.node[st.edge[e].head].clust {
                        continue;
                    }
                    let spl = layout.splines[e].as_ref();
                    let head_coord = st.node[st.edge[e].head].coord;
                    fill_edge(spl, head_coord, pt, &mut ps, dx, dy, ssize, do_splines);
                }
            }
        }

        // restore the alg data
        for (i, &n) in nodes.iter().enumerate() {
            st.node[n].alg = alg_backup[i];
        }
    } else {
        for n in state::members_of(st, g, gi) {
            let ptf = st.node[n].coord;
            let mut pt = (ptf.0.round(), ptf.1.round());
            move_pt(&mut pt, dx, dy);
            let s2 = (
                (margin as f64 + nd_xsize(st, n) / 2.0).round(),
                (margin as f64 + nd_ysize(st, n) / 2.0).round(),
            );
            let mut ll = (pt.0 - s2.0, pt.1 - s2.1);
            let mut ur = (pt.0 + s2.0, pt.1 + s2.1);
            cell_of(&mut ll, ssize);
            ll = (ll.0.round(), ll.1.round());
            cell_of(&mut ur, ssize);
            ur = (ur.0.round(), ur.1.round());

            let mut x = ll.0;
            while x <= ur.0 {
                let mut y = ll.1;
                while y <= ur.1 {
                    ps.add(x, y);
                    y += 1.0;
                }
                x += 1.0;
            }

            cell_of(&mut pt, ssize);
            pt = (pt.0.round(), pt.1.round());
            for e in state::graph_out_edges(st, g, eg, n) {
                let spl = layout.splines.get(e).and_then(|s| s.as_ref());
                let head_coord = st.node[st.edge[e].head].coord;
                fill_edge(spl, head_coord, pt, &mut ps, dx, dy, ssize, do_splines);
            }
        }
    }

    info.cells = ps.points();
    let w = grid(
        st.graph(gi).bb.1.0 - st.graph(gi).bb.0.0 + 2.0 * margin as f64,
        ssize,
    );
    let h = grid(
        st.graph(gi).bb.1.1 - st.graph(gi).bb.0.1 + 2.0 * margin as f64,
        ssize,
    );
    info.perim = w + h;
    0
}

/// `fits` (pack.c:420-453) — does the polyomino fit at cell `(x, y)`?  On
/// a fit the cells enter the set and the translation is returned (`Some`);
/// C's `place` out-parameter plus 0/1 return becomes `Option`.
fn fits(x: i32, y: i32, info: &GInfo, ps: &mut PointSet, step: i32, bbs: &[Boxf]) -> Option<Pt> {
    for &c in &info.cells {
        let cell = (c.0 + x as f64, c.1 + y as f64);
        if ps.contains(cell) {
            return None;
        }
    }

    let ll = (
        bbs[info.index].0.0.round(),
        bbs[info.index].0.1.round(),
    );
    let place = ((step * x) as f64 - ll.0, (step * y) as f64 - ll.1);

    for &c in &info.cells {
        ps.insert((c.0 + x as f64, c.1 + y as f64));
    }

    // pack.c:449-451 — the `Verbose >= 2` trace: unported trace channel
    Some(place)
}

/// `placeFixed` (pack.c:459-474) — the fixed graph sits at `-center`; its
/// cells fill the set where it already is.
fn place_fixed(info: &GInfo, ps: &mut PointSet, center: Pt) -> Pt {
    let place = (-center.0, -center.1);

    for &c in &info.cells {
        ps.insert(c);
    }

    // pack.c:472-473 — the `Verbose >= 2` trace: unported trace channel
    place
}

/// `placeGraph` (pack.c:481-539) — concentric rings out from the origin;
/// the first graph (`i == 0`) tries the centered slot first.
fn place_graph(i: usize, info: &GInfo, ps: &mut PointSet, step: i32, margin: u32, bbs: &[Boxf]) -> Pt {
    let bb = bbs[info.index];

    if i == 0 {
        let w = grid(bb.1.0 - bb.0.0 + 2.0 * margin as f64, step);
        let h = grid(bb.1.1 - bb.0.1 + 2.0 * margin as f64, step);
        if let Some(place) = fits(-w / 2, -h / 2, info, ps, step, bbs) {
            return place;
        }
    }

    if let Some(place) = fits(0, 0, info, ps, step, bbs) {
        return place;
    }
    let w = (bb.1.0 - bb.0.0).ceil();
    let h = (bb.1.1 - bb.0.1).ceil();
    if w >= h {
        let mut bnd = 1;
        loop {
            let mut x;
            let mut y;
            x = 0;
            y = -bnd;
            while x < bnd {
                if let Some(place) = fits(x, y, info, ps, step, bbs) {
                    return place;
                }
                x += 1;
            }
            while y < bnd {
                if let Some(place) = fits(x, y, info, ps, step, bbs) {
                    return place;
                }
                y += 1;
            }
            while x > -bnd {
                if let Some(place) = fits(x, y, info, ps, step, bbs) {
                    return place;
                }
                x -= 1;
            }
            while y > -bnd {
                if let Some(place) = fits(x, y, info, ps, step, bbs) {
                    return place;
                }
                y -= 1;
            }
            while x < 0 {
                if let Some(place) = fits(x, y, info, ps, step, bbs) {
                    return place;
                }
                x += 1;
            }
            bnd += 1;
        }
    } else {
        let mut bnd = 1;
        loop {
            let mut x;
            let mut y;
            y = 0;
            x = -bnd;
            while y > -bnd {
                if let Some(place) = fits(x, y, info, ps, step, bbs) {
                    return place;
                }
                y -= 1;
            }
            while x < bnd {
                if let Some(place) = fits(x, y, info, ps, step, bbs) {
                    return place;
                }
                x += 1;
            }
            while y < bnd {
                if let Some(place) = fits(x, y, info, ps, step, bbs) {
                    return place;
                }
                y += 1;
            }
            while x > -bnd {
                if let Some(place) = fits(x, y, info, ps, step, bbs) {
                    return place;
                }
                x -= 1;
            }
            while y > 0 {
                if let Some(place) = fits(x, y, info, ps, step, bbs) {
                    return place;
                }
                y -= 1;
            }
            bnd += 1;
        }
    }
}

/// `ucmpf` (pack.c:554-566) — ascending by user value.
fn ucmpf(x: &AInfo, y: &AInfo, user_vals: &[PackVal]) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let dx = user_vals[x.index];
    let dy = user_vals[y.index];
    if dx > dy {
        Ordering::Greater
    } else if dx < dy {
        Ordering::Less
    } else {
        Ordering::Equal
    }
}

/// `acmpf` (pack.c:569-579) — descending by height + width.
fn acmpf(x: &AInfo, y: &AInfo) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let dx = x.height + x.width;
    let dy = y.height + y.width;
    if dx < dy {
        Ordering::Greater
    } else if dx > dy {
        Ordering::Less
    } else {
        Ordering::Equal
    }
}

/// `INC` (pack.c:588-602) — the matrix cell loop's step.
fn inc(m: bool, c: &mut usize, r: &mut usize, nc: usize, nr: usize) {
    if m {
        *c += 1;
        if *c == nc {
            *c = 0;
            *r += 1;
        }
    } else {
        *r += 1;
        if *r == nr {
            *r = 0;
            *c += 1;
        }
    }
}

/// `arrayRects` (pack.c:604-714) — the grid array layout.
fn array_rects(gs: &[Boxf], pinfo: &PackInfo) -> Option<Vec<Pt>> {
    let ng = gs.len();
    let mut places = vec![(0.0, 0.0); ng];

    // set up no. of rows and columns — C's `(ng + (nr - 1)) / nr` is
    // usize::div_ceil exactly
    let sz = pinfo.sz;
    let row_major;
    let nr;
    let nc;
    if pinfo.flags & PK_COL_MAJOR != 0 {
        row_major = false;
        if sz > 0 {
            nr = sz as usize;
            nc = ng.div_ceil(nr);
        } else {
            nr = (ng as f64).sqrt().ceil() as usize;
            nc = ng.div_ceil(nr);
        }
    } else {
        row_major = true;
        if sz > 0 {
            nc = sz as usize;
            nr = ng.div_ceil(nc);
        } else {
            nc = (ng as f64).sqrt().ceil() as usize;
            nr = ng.div_ceil(nc);
        }
    }
    // pack.c:635-638 — the `Verbose` trace: unported trace channel
    let mut widths = vec![0.0f64; nc + 1];
    let mut heights = vec![0.0f64; nr + 1];

    let info: Vec<AInfo> = (0..ng)
        .map(|i| AInfo {
            width: gs[i].1.0 - gs[i].0.0 + pinfo.margin as f64,
            height: gs[i].1.1 - gs[i].0.1 + pinfo.margin as f64,
            index: i,
        })
        .collect();

    // C sorts the POINTER array (`gv_sort`/`qsort` — the stable glibc
    // mergesort); the port sorts indices with the same comparators, so
    // ties keep the original order (module docs).
    let mut sinfo: Vec<usize> = (0..ng).collect();
    if let Some(vals) = &pinfo.vals {
        sinfo.sort_by(|&a, &b| ucmpf(&info[a], &info[b], vals));
    } else if pinfo.flags & PK_INPUT_ORDER == 0 {
        sinfo.sort_by(|&a, &b| acmpf(&info[a], &info[b]));
    }

    // compute column widths and row heights
    let mut r = 0usize;
    let mut c = 0usize;
    for i in 0..ng {
        let ip = &info[sinfo[i]];
        widths[c] = widths[c].max(ip.width);
        heights[r] = heights[r].max(ip.height);
        inc(row_major, &mut c, &mut r, nc, nr);
    }

    // convert widths and heights to positions (`for (i = 0; i <= nc; i++)`)
    let mut wd = 0.0;
    for slot in widths.iter_mut().take(nc + 1) {
        let v = *slot;
        *slot = wd;
        wd += v;
    }

    let mut ht = 0.0;
    for i in (1..=nr).rev() {
        let v = heights[i - 1];
        heights[i] = ht;
        ht += v;
    }
    heights[0] = ht;

    // position rects
    let mut r = 0usize;
    let mut c = 0usize;
    for i in 0..ng {
        let ip = &info[sinfo[i]];
        let idx = ip.index;
        let bb = gs[idx];
        if pinfo.flags & PK_LEFT_ALIGN != 0 {
            places[idx].0 = widths[c].round();
        } else if pinfo.flags & PK_RIGHT_ALIGN != 0 {
            places[idx].0 = (widths[c + 1] - (bb.1.0 - bb.0.0)).round();
        } else {
            places[idx].0 = ((widths[c] + widths[c + 1] - bb.1.0 - bb.0.0) / 2.0).round();
        }
        if pinfo.flags & PK_TOP_ALIGN != 0 {
            places[idx].1 = (heights[r] - (bb.1.1 - bb.0.1)).round();
        } else if pinfo.flags & PK_BOT_ALIGN != 0 {
            places[idx].1 = heights[r + 1].round();
        } else {
            places[idx].1 = ((heights[r] + heights[r + 1] - bb.1.1 - bb.0.1) / 2.0).round();
        }
        inc(row_major, &mut c, &mut r, nc, nr);
    }

    Some(places)
}

/// `polyRects` (pack.c:716-759) — the polyomino layout of bare rectangles.
fn poly_rects(gs: &[Boxf], pinfo: &PackInfo) -> Option<Vec<Pt>> {
    let ng = gs.len();

    // calculate grid size
    let step_size = compute_step(ng, gs, pinfo.margin);
    // pack.c:722-723 — the `Verbose` trace: unported trace channel
    //
    // pack.c:724-725's `if (stepSize <= 0) return 0` is a
    // DOCUMENTED-UNREACHABLE arm (osage.allium ruling 2): computeStep clamps
    // its root to >= 1 (pack.c:87-88, the `if (root == 0) root = 1` above)
    // and its `assert(d >= 0)` (pack.c:82) holds for every real box, so
    // stepSize >= 1 by construction — the glibc_qsort
    // documented-invariant shape, NOT a loud abort (patchwork ruling 2 is
    // scoped to REACHABLE crashes; packmode=aspect's rc 139 keeps the
    // crash-for-crash abort at the osage caller).
    //
    // NOTE for future readers: this box's sorts (`polyRects`' :735
    // `qsort(infs, ng, ...)` by descending `index.area` and the graph-half's
    // `genPoly` block sort) are glibc's STABLE MERGESORT on this toolchain —
    // ties keep the input order (the module-head note).  Do NOT "fix" the
    // equal-key tie order into Rust's `sort_by` (different algorithm, and
    // `f64` areas make the order observable through the generated polyomino
    // cover); replay glibc via `glibc_qsort` exactly like every other site.
    if step_size <= 0 {
        unreachable!(
            "pack.c:724-725: computeStep's clamp (pack.c:87-88) makes stepSize >= 1"
        );
    }

    // generate polyomino cover for the rectangles
    let mut infos: Vec<GInfo> = Vec::with_capacity(ng);
    for (i, &gbb) in gs.iter().enumerate() {
        let mut info = GInfo {
            index: i,
            ..GInfo::default()
        };
        gen_box(gbb, &mut info, step_size, pinfo.margin, (0.0, 0.0));
        infos.push(info);
    }

    // sort (stable — module docs)
    let mut order: Vec<usize> = (0..ng).collect();
    order.sort_by(|&a, &b| cmpf(&infos[a], &infos[b]));

    let mut ps = PointSet::new();
    let mut places = vec![(0.0, 0.0); ng];
    for (i, &si) in order.iter().enumerate() {
        let info = &infos[si];
        let place = place_graph(i, info, &mut ps, step_size, pinfo.margin, gs);
        places[info.index] = place;
    }

    // pack.c:753-756 — the `Verbose > 1` trace: unported trace channel
    Some(places)
}

/// `compute_bb` (utils.c:633-702) — the graph bounding box over, in order:
/// every node's `coord(n)` box (the FUNCTION `72 * ND_pos(n)`, utils.c
/// :157-164 — NOT the `ND_coord` field, which only `shiftGraphs`' `MOVEPT`
/// and `neato_set_aspect` ever write; probe-pinned on the reference build
/// 2026-10-04: at twopi's pack call every `ND_coord` field is still zero
/// while the computed bbs carry the radial geometry), each node's `set`
/// xlabel (:659-661), each out-edge's spline points and `set` label records
/// (:662-684), then the cluster boxes (:684-687) and the graph label
/// (:688-690).  The empty early return (:641-646) is the zero box.
///
/// Callers today: the twopi multi-CC pack — its scratch DotState carries
/// `pos` in inches with no labels, no splines and no clusters, the
/// probe-pinned pack-time shape.  The dot pack branch stays the P24
/// boundary above this layer (dotinit.c:449-500), so dot's rows never
/// reach here yet; the folds below read the rows such a caller fills, so
/// the transcription is complete, not stubbed.  `GD_flip` rides C's
/// `addLabelBB(..., GD_flip(g))` — the flip is false for every current
/// caller (twopi's `neatogen_features = {0}`); a flipped caller threads
/// `st.graph(DOT_ROOT).flip()` when one lands.
fn compute_bb(st: &mut DotState, g: &Graph, gi: GraphIx, layout: &ModelLayout) {
    let members: Vec<VNodeId> = state::members_of(st, g, gi);
    let clusters = st.graph(gi).clusters.clone();
    let n_cluster = st.graph(gi).n_cluster;
    if members.is_empty() && n_cluster == 0 {
        // utils.c:641-646 — the empty graph: bb = the zero box
        st.graph_mut(gi).bb = ((0.0, 0.0), (0.0, 0.0));
        return;
    }
    let mut bb: Boxf = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    for &n in &members {
        let ni = n as usize;
        // utils.c:651-658 — coord(n) (the function) + ND_xsize/ND_ysize
        let ptf = match st.node[ni].pos {
            Some(p) => (
                p.0 * crate::common::shape::POINTS_PER_INCH,
                p.1 * crate::common::shape::POINTS_PER_INCH,
            ),
            // C dereferences the allocated pair unconditionally; the None
            // arm only exists for rows whose engine never allocated ND_pos
            // (dot's) — unreachable for the live callers
            None => st.node[ni].coord,
        };
        let s2 = (
            (st.node[ni].lw + st.node[ni].rw) / 2.0,
            st.node[ni].ht / 2.0,
        );
        expand_bb(
            &mut bb,
            ((ptf.0 - s2.0, ptf.1 - s2.1), (ptf.0 + s2.0, ptf.1 + s2.1)),
        );
        // utils.c:659-661 — the set xlabel (`ND_xlabel(n)->set`)
        if st.node[ni].xlabel.is_some()
            && let Some(Some(pos)) = layout.node_xlabel_pos.get(ni)
        {
            if let Some(l) = &st.node[ni].xlabel {
                bb = add_label_bb(bb, *pos, l.dimen, false);
            }
        }
        // utils.c:662-684 — the out-edge splines and the set label records
        for e in state::graph_out_edges(st, g, gi, n) {
            // ED_spl: the engine record (dot routes before packing, so
            // `st.edge[e].spl` is live) or the caller's emit row (twopi's
            // scratch layout is empty at pack time — the pack-time shape);
            // both absent is C's unrouted NULL
            let list = st
                .edge
                .get(e)
                .and_then(|x| x.spl.as_ref())
                .map(|s| &s.list)
                .or_else(|| layout.splines.get(e).and_then(|s| s.as_ref()).map(|s| &s.list));
            let Some(list) = list else {
                continue; // utils.c:663-664 — ED_spl == 0
            };
            for b in list {
                for &p in &b.list {
                    expand_bp(&mut bb, p);
                }
            }
            // the four `set` records, in C's order: label, head, tail,
            // xlabel — the record's own pos when `set` (the dot pack
            // branch, where `place_vnlabel` already ran), else the emit row
            for (lab, row) in [
                (&st.edge[e].label, &layout.edge_label_pos),
                (&st.edge[e].head_label, &layout.head_label_pos),
                (&st.edge[e].tail_label, &layout.tail_label_pos),
                (&st.edge[e].xlabel, &layout.edge_xlabel_pos),
            ] {
                let pos = match lab {
                    Some(l) if l.set => Some(l.pos),
                    _ => row.get(e).copied().flatten(),
                };
                if let (Some(pos), Some(l)) = (pos, lab) {
                    bb = add_label_bb(bb, pos, l.dimen, false);
                }
            }
        }
    }
    // utils.c:684-687 — the cluster boxes
    for c in &clusters {
        expand_bb(&mut bb, st.graph(*c).bb);
    }
    // utils.c:688-690 — the graph label (`GD_label(g)->set`)
    if let Some(l) = &st.graph(gi).label {
        if l.set {
            bb = add_label_bb(bb, l.pos, l.dimen, false);
        }
    }
    st.graph_mut(gi).bb = bb;
}

/// `expandbp` (geom.h:75-80 via `EXPANDBB`) on a single point — the
/// pack-local twin of the box fold above.
fn expand_bp(bb: &mut Boxf, p: (f64, f64)) {
    bb.0.0 = bb.0.0.min(p.0);
    bb.0.1 = bb.0.1.min(p.1);
    bb.1.0 = bb.1.0.max(p.0);
    bb.1.1 = bb.1.1.max(p.1);
}

/// The graph attribute read behind `agget(g, name)` for the graph at `gi`.
fn graph_attr<'a>(st: &DotState, g: &'a Graph, gi: GraphIx, name: &str) -> Option<&'a str> {
    g.attr(&st.graph(gi).path, AttrCat::Graph, name)
}

/// C `sscanf(p, "%d", &i) == 1` — leading whitespace, optional sign,
/// digits; 32-bit store.  `None` when the conversion fails (EOF or no
/// digits), like sscanf's 0/EOF returns.
fn sscanf_int(p: &str) -> Option<i32> {
    crate::common::strconv::c_strtol(p).map(|v| v as i32)
}

/// `polyGraphs` (pack.c:785-889) — the polyomino layout of graphs.
fn poly_graphs(
    st: &mut DotState,
    g: &Graph,
    gis: &[GraphIx],
    root: Option<GraphIx>,
    pinfo: &PackInfo,
    layout: &ModelLayout,
) -> Option<Vec<Pt>> {
    let ng = gis.len();
    if ng == 0 {
        return None;
    }
    let fixed = pinfo.fixed.as_deref();
    let mut fixed_cnt = 0;
    let mut fixed_bb: Boxf = ((0.0, 0.0), (0.0, 0.0));

    // update bounding box info for each graph
    // If fixed, compute bbox of fixed graphs
    for (i, &gi) in gis.iter().enumerate() {
        compute_bb(st, g, gi, layout); // pack.c:801 — the P24 boundary
        if let Some(fixed) = fixed
            && fixed[i]
        {
            let gbb = st.graph(gi).bb;
            let bb = (
                (gbb.0.0.round(), gbb.0.1.round()),
                (gbb.1.0.round(), gbb.1.1.round()),
            );
            if fixed_cnt > 0 {
                fixed_bb.0.0 = fixed_bb.0.0.min(bb.0.0);
                fixed_bb.0.1 = fixed_bb.0.1.min(bb.0.1);
                fixed_bb.1.0 = fixed_bb.1.0.max(bb.1.0);
                fixed_bb.1.1 = fixed_bb.1.1.max(bb.1.1);
            } else {
                fixed_bb = bb;
            }
            fixed_cnt += 1;
        }
        // pack.c:815-818 — the `Verbose > 2` trace: unported trace channel
    }

    // calculate grid size
    let bbs: Vec<Boxf> = gis.iter().map(|&gi| st.graph(gi).bb).collect();
    let step_size = compute_step(ng, &bbs, pinfo.margin);
    // pack.c:826-827 — the `Verbose` trace: unported trace channel
    if step_size <= 0 {
        return None;
    }

    // generate polyomino cover for the graphs
    let mut center = (0.0, 0.0);
    if fixed.is_some() {
        center.0 = ((fixed_bb.0.0 + fixed_bb.1.0) / 2.0).round();
        center.1 = ((fixed_bb.0.1 + fixed_bb.1.1) / 2.0).round();
    }
    let mut infos: Vec<GInfo> = Vec::with_capacity(ng);
    for (i, &gi) in gis.iter().enumerate() {
        let mut info = GInfo {
            index: i,
            ..GInfo::default()
        };
        if pinfo.mode == PackMode::Graph {
            gen_box(st.graph(gi).bb, &mut info, step_size, pinfo.margin, center);
        } else {
            let rc = gen_poly(st, g, gi, root, &mut info, step_size, pinfo, center, layout);
            if rc != 0 {
                return None;
            }
        }
        infos.push(info);
    }

    // sort (stable — module docs)
    let mut order: Vec<usize> = (0..ng).collect();
    order.sort_by(|&a, &b| cmpf(&infos[a], &infos[b]));

    let mut ps = PointSet::new();
    let mut places = vec![(0.0, 0.0); ng];
    match fixed {
        Some(fixed) => {
            // BUG(port): pack.c:860-870 tests `fixed[i]` with `i` the
            // SORTED-position loop counter over `sinfo`, not the graph's
            // original index (the earlier bbox fold at pack.c:799-813 uses
            // the original index — C is internally inconsistent, and its
            // own comment at pack.c:780-781 concedes "FIX: fixed mode does
            // not always work").  Reproduced bug-for-bug (RULEBOOK §2).
            for (i, &si) in order.iter().enumerate() {
                let info = &infos[si];
                if fixed[i] {
                    let place = place_fixed(info, &mut ps, center);
                    places[info.index] = place;
                }
            }
            for (i, &si) in order.iter().enumerate() {
                let info = &infos[si];
                if !fixed[i] {
                    let place = place_graph(i, info, &mut ps, step_size, pinfo.margin, &bbs);
                    places[info.index] = place;
                }
            }
        }
        None => {
            for (i, &si) in order.iter().enumerate() {
                let info = &infos[si];
                let place = place_graph(i, info, &mut ps, step_size, pinfo.margin, &bbs);
                places[info.index] = place;
            }
        }
    }

    // pack.c:883-886 — the `Verbose > 1` trace: unported trace channel
    Some(places)
}

/// `putGraphs` (pack.c:891-928) — the mode dispatch behind `packGraphs`.
pub fn put_graphs(
    st: &mut DotState,
    g: &Graph,
    gis: &[GraphIx],
    root: Option<GraphIx>,
    pinfo: &mut PackInfo,
    layout: &ModelLayout,
) -> Option<Vec<Pt>> {
    if gis.is_empty() {
        return None;
    }

    if pinfo.mode <= PackMode::Graph {
        return poly_graphs(st, g, gis, root, pinfo, layout);
    }

    let ng = gis.len();
    let mut bbs: Vec<Boxf> = Vec::with_capacity(ng);

    for &gi in gis {
        compute_bb(st, g, gi, layout); // pack.c:907 — the P24 boundary
        bbs.push(st.graph(gi).bb);
    }

    let mut pts = None;
    if pinfo.mode == PackMode::Array {
        if pinfo.flags & PK_USER_VALS != 0 {
            let mut vals = vec![0 as PackVal; ng];
            for (i, &gi) in gis.iter().enumerate() {
                // `s = agget(gs[i], "sortv");
                //  if (s && sscanf(s, "%d", &v) > 0 && v >= 0) vals[i] = v;`
                let s = graph_attr(st, g, gi, "sortv");
                if let Some(s) = s
                    && let Some(v) = sscanf_int(s)
                    && v >= 0
                {
                    vals[i] = v as PackVal;
                }
            }
            pinfo.vals = Some(vals);
        }
        pts = array_rects(&bbs, pinfo);
        if pinfo.flags & PK_USER_VALS != 0 {
            pinfo.vals = None; // pack.c:922's free
        }
    }

    pts
}

/// `putRects` (pack.c:930-940) — the mode dispatch for bare rectangles.
pub fn put_rects(bbs: &[Boxf], pinfo: &PackInfo) -> Option<Vec<Pt>> {
    let ng = bbs.len();
    if ng == 0 {
        return None;
    }
    if pinfo.mode == PackMode::Node || pinfo.mode == PackMode::Clust {
        return None;
    }
    if pinfo.mode == PackMode::Graph {
        return poly_rects(bbs, pinfo);
    }
    if pinfo.mode == PackMode::Array {
        return array_rects(bbs, pinfo);
    }
    None
}

/// `packRects` (pack.c:951-970) — pack the rectangles in place.  Returns 0
/// on success, 1 when no placement came back.
pub fn pack_rects(bbs: &mut [Boxf], pinfo: &PackInfo) -> i32 {
    let ng = bbs.len();

    if ng <= 1 {
        return 0;
    }

    let Some(pp) = put_rects(bbs, pinfo) else {
        return 1;
    };

    for i in 0..ng {
        let p = pp[i];
        bbs[i].0.0 += p.0;
        bbs[i].0.1 += p.1;
        bbs[i].1.0 += p.0;
        bbs[i].1.1 += p.1;
    }
    0
}

/// `shiftEdge` (pack.c:973-996) — translate one edge's labels and spline.
fn shift_edge(layout: &mut ModelLayout, e: EdgeIx, dx: f64, dy: f64) {
    // `if (ED_label(e)) MOVEPT(ED_label(e)->pos);` — the label records'
    // emit-surface pos rows (ED_label/ED_xlabel/ED_head_label/ED_tail_label)
    for row in [
        &mut layout.edge_label_pos,
        &mut layout.edge_xlabel_pos,
        &mut layout.head_label_pos,
        &mut layout.tail_label_pos,
    ] {
        if let Some(Some(p)) = row.get_mut(e) {
            p.0 += dx;
            p.1 += dy;
        }
    }

    // an out-of-range row is the caller's empty table (dot's pack branch
    // shifts `st.edge` instead — see `shift_edge_state`)
    let Some(spl) = layout.splines.get_mut(e).and_then(|s| s.as_mut()) else {
        return;
    };

    // C copies the bezier record (`bezier bz = ED_spl(e)->list[j]`) but its
    // `list` pointer is shared, so the point writes land in the record's
    // array; the sp/ep writes are made through the record directly.  Both
    // are the same in-place mutation here.
    for bz in &mut spl.list {
        for k in 0..bz.list.len() {
            bz.list[k].0 += dx;
            bz.list[k].1 += dy;
        }
        if bz.sflag != 0 {
            bz.sp.0 += dx;
            bz.sp.1 += dy;
        }
        if bz.eflag != 0 {
            bz.ep.0 += dx;
            bz.ep.1 += dy;
        }
    }
}

/// `shiftEdge`'s engine-record half — the dot pack branch, where `ED_spl`
/// and the four label records are still the `DotState` rows (the emit rows
/// are filled after `dotneato_postprocess`).  C's `shiftEdge` moves the one
/// record it sees; here the same move is applied to the engine rows so both
/// spellings stay in step.
fn shift_edge_state(st: &mut DotState, e: EdgeIx, dx: f64, dy: f64) {
    let edge = &mut st.edge[e];
    for l in [
        &mut edge.label,
        &mut edge.xlabel,
        &mut edge.head_label,
        &mut edge.tail_label,
    ]
    .into_iter()
    .flatten()
    {
        l.pos.0 += dx;
        l.pos.1 += dy;
    }
    let Some(spl) = &mut edge.spl else {
        return;
    };
    for bz in &mut spl.list {
        for k in 0..bz.list.len() {
            bz.list[k].0 += dx;
            bz.list[k].1 += dy;
        }
        if bz.sflag != 0 {
            bz.sp.0 += dx;
            bz.sp.1 += dy;
        }
        if bz.eflag != 0 {
            bz.ep.0 += dx;
            bz.ep.1 += dy;
        }
    }
}

/// `shiftGraph` (pack.c:998-1016) — translate the graph's bb, its set
/// label, and recurse over its clusters.
fn shift_graph(st: &mut DotState, gi: GraphIx, dx: f64, dy: f64) {
    let bb = st.graph(gi).bb;
    st.graph_mut(gi).bb = (
        (bb.0.0 + dx, bb.0.1 + dy),
        (bb.1.0 + dx, bb.1.1 + dy),
    );

    if let Some(l) = &mut st.graph_mut(gi).label
        && l.set
    {
        l.pos.0 += dx;
        l.pos.1 += dy;
    }

    let clusters = st.graph(gi).clusters.clone();
    for &subg in clusters.iter().take(st.graph(gi).n_cluster) {
        shift_graph(st, subg, dx, dy);
    }
}

/// `shiftGraphs` (pack.c:1040-1079) — translate each graph so its bbox
/// corner lands on the matching point; `ND_pos` moves in inches
/// (`PS2INCH`, geom.h:64 — allocated by doDot's `attachPos`,
/// dotinit.c:358-369), everything else in points.
pub fn shift_graphs(
    st: &mut DotState,
    g: &Graph,
    gis: &[GraphIx],
    pp: &[Pt],
    root: Option<GraphIx>,
    layout: &mut ModelLayout,
    do_splines: bool,
) -> i32 {
    if gis.is_empty() {
        return 0;
    }

    for (i, &gi) in gis.iter().enumerate() {
        let eg = root.unwrap_or(gi);
        let p = pp[i];
        let dx = p.0;
        let dy = p.1;
        let fx = dx / POINTS_PER_INCH;
        let fy = dy / POINTS_PER_INCH;

        for n in state::members_of(st, g, gi) {
            // `ND_pos(n)[0] += fx;` — C dereferences the allocated pair
            let pos = st.node[n]
                .pos
                .expect("ND_pos(n) allocated (attachPos, dotinit.c:367-369)");
            st.node[n].pos = Some((pos.0 + fx, pos.1 + fy));
            st.node[n].coord.0 += dx;
            st.node[n].coord.1 += dy;
            if let Some(Some(xp)) = layout.node_xlabel_pos.get_mut(n) {
                xp.0 += dx;
                xp.1 += dy;
            }
            if do_splines {
                for e in state::graph_out_edges(st, g, eg, n) {
                    shift_edge(layout, e, dx, dy);
                    shift_edge_state(st, e, dx, dy);
                }
            }
        }
        shift_graph(st, gi, dx, dy);
    }

    0
}

/// `packGraphs` (pack.c:1092-1101) — place and translate.  Returns 0 on
/// success.
pub fn pack_graphs(
    st: &mut DotState,
    g: &Graph,
    gis: &[GraphIx],
    root: Option<GraphIx>,
    layout: &mut ModelLayout,
    pinfo: &mut PackInfo,
) -> i32 {
    let Some(pp) = put_graphs(st, g, gis, root, pinfo, layout) else {
        return 1;
    };
    shift_graphs(st, g, gis, &pp, root, layout, pinfo.do_splines)
}

/// C `EXPANDBB` (geomprocs.h:65 via `expandbbf` :60-67) — fold `b1` into
/// `b0`.
fn expand_bb(b0: &mut Boxf, b1: Boxf) {
    b0.0.0 = b0.0.0.min(b1.0.0);
    b0.0.1 = b0.0.1.min(b1.0.1);
    b0.1.0 = b0.1.0.max(b1.1.0);
    b0.1.1 = b0.1.1.max(b1.1.1);
}

/// `packSubgraphs` (pack.c:1107-1127) — pack the subgraphs, then grow the
/// root's bbox over the (translated) cluster boxes.
pub fn pack_subgraphs(
    st: &mut DotState,
    g: &Graph,
    gis: &[GraphIx],
    root: GraphIx,
    layout: &mut ModelLayout,
    pinfo: &mut PackInfo,
) -> i32 {
    let ret = pack_graphs(st, g, gis, Some(root), layout, pinfo);
    if ret == 0 {
        compute_bb(st, g, root, layout); // pack.c:1116 — the P24 boundary
        let mut bb = st.graph(root).bb;
        for &gi in gis {
            for j in 0..st.graph(gi).n_cluster {
                let cb = st.graph(st.graph(gi).clusters[j]).bb;
                expand_bb(&mut bb, cb);
            }
        }
        st.graph_mut(root).bb = bb;
    }
    ret
}

/// `pack_graph` (pack.c:1130-1141) — the doDot-branch entry.  Returns 0 on
/// success.
pub fn pack_graph(
    st: &mut DotState,
    g: &Graph,
    gis: &[GraphIx],
    root: GraphIx,
    layout: &mut ModelLayout,
    fixed: Option<Vec<bool>>,
) -> i32 {
    let mut info = PackInfo::default();

    get_pack_info(st, g, root, PackMode::Graph, CL_OFFSET, &mut info);
    info.do_splines = true;
    info.fixed = fixed;
    let ret = pack_subgraphs(st, g, gis, root, layout, &mut info);
    if ret == 0 {
        // pack.c:1139 — `dotneato_postprocess(root)` (postproc.c): the
        // postprocessing pass (leaves/splines/labels attach) is T7a/T8's.
        unimplemented!(
            "dotneato_postprocess (postproc.c) — reached from pack_graph \
             (pack.c:1139); the attach pass is T7a"
        );
    }
    ret
}

/// `chkFlags` (pack.c:1143-1186) — the `_`-led flag-character run
/// (`c`/`i`/`u`/`t`/`b`/`l`/`r`); stops at the first other byte and
/// returns the rest of the string.
fn chk_flags<'a>(p: &'a str, pinfo: &mut PackInfo) -> &'a str {
    let mut p = p;
    if p.as_bytes().first() != Some(&b'_') {
        return p;
    }
    p = &p[1..];
    loop {
        match p.as_bytes().first() {
            Some(b'c') => {
                pinfo.flags |= PK_COL_MAJOR;
                p = &p[1..];
            }
            Some(b'i') => {
                pinfo.flags |= PK_INPUT_ORDER;
                p = &p[1..];
            }
            Some(b'u') => {
                pinfo.flags |= PK_USER_VALS;
                p = &p[1..];
            }
            Some(b't') => {
                pinfo.flags |= PK_TOP_ALIGN;
                p = &p[1..];
            }
            Some(b'b') => {
                pinfo.flags |= PK_BOT_ALIGN;
                p = &p[1..];
            }
            Some(b'l') => {
                pinfo.flags |= PK_LEFT_ALIGN;
                p = &p[1..];
            }
            Some(b'r') => {
                pinfo.flags |= PK_RIGHT_ALIGN;
                p = &p[1..];
            }
            _ => break,
        }
    }
    p
}

/// `parsePackModeInfo` (pack.c:1211-1251) — the `packmode` grammar.
/// (`mode2Str`'s trace half is the unported Verbose channel.)  Note C does
/// not reset `aspect` here — the port's `PackInfo::default()` stands in
/// for the caller's stack instance (module docs).
pub fn parse_pack_mode_info(p: Option<&str>, dflt: PackMode, pinfo: &mut PackInfo) -> PackMode {
    pinfo.flags = 0;
    pinfo.mode = dflt;
    pinfo.sz = 0;
    pinfo.vals = None;
    if let Some(p) = p {
        if let Some(p) = p.strip_prefix("array") {
            pinfo.mode = PackMode::Array;
            let p = chk_flags(p, pinfo);
            // `sscanf(p, "%d", &i) > 0 && i > 0` → sz = i
            if let Some(i) = sscanf_int(p)
                && i > 0
            {
                pinfo.sz = i;
            }
        } else if let Some(rest) = p.strip_prefix("aspect") {
            pinfo.mode = PackMode::Aspect;
            // `sscanf(p + strlen("aspect"), "%f", &v) > 0 && v > 0` — a
            // float store, so the value is f32-rounded before the test
            match crate::common::strconv::c_strtod(rest) {
                Some((v, _)) if (v as f32) > 0.0 => pinfo.aspect = v as f32,
                _ => pinfo.aspect = 1.0,
            }
        } else if p == "cluster" {
            pinfo.mode = PackMode::Clust;
        } else if p == "graph" {
            pinfo.mode = PackMode::Graph;
        } else if p == "node" {
            pinfo.mode = PackMode::Node;
        }
    }

    // pack.c:1242-1249 — the `Verbose` trace: unported trace channel
    pinfo.mode
}

/// `getPackModeInfo` (pack.c:1256-1258) — the `packmode` attribute.
pub fn get_pack_mode_info(
    st: &DotState,
    g: &Graph,
    gi: GraphIx,
    dflt: PackMode,
    pinfo: &mut PackInfo,
) -> PackMode {
    parse_pack_mode_info(graph_attr(st, g, gi, "packmode"), dflt, pinfo)
}

/// `getPackMode` (pack.c:1260-1263).
pub fn get_pack_mode(st: &DotState, g: &Graph, gi: GraphIx, dflt: PackMode) -> PackMode {
    let mut info = PackInfo::default();
    get_pack_mode_info(st, g, gi, dflt, &mut info)
}

/// `getPack`'s body over the raw attribute value — the once-rule home both
/// the DotState wrapper and the W5 neato engine read (the grammar must not
/// fork).
pub fn get_pack_from_attr(p: Option<&str>, not_def: i32, dflt: i32) -> i32 {
    let mut v = not_def;

    if let Some(p) = p {
        let matched_nonneg = match sscanf_int(p) {
            Some(i) if i >= 0 => {
                v = i;
                true
            }
            // sscanf matched a negative value: C's `&& i >= 0` fails and
            // the `else if (*p == 't' ...)` still runs on the same bytes
            _ => false,
        };
        if !matched_nonneg
            && (p.as_bytes().first() == Some(&b't') || p.as_bytes().first() == Some(&b'T'))
        {
            v = dflt;
        }
    }

    v
}

/// `getPack` (pack.c:1269-1282) — the DotState wrapper over
/// [`get_pack_from_attr`].
pub fn get_pack(st: &DotState, g: &Graph, gi: GraphIx, not_def: i32, dflt: i32) -> i32 {
    get_pack_from_attr(graph_attr(st, g, gi, "pack"), not_def, dflt)
}

/// `getPackInfo` (pack.c:1284-1297) — margin first, then the mode grammar.
pub fn get_pack_info(
    st: &DotState,
    g: &Graph,
    gi: GraphIx,
    dflt: PackMode,
    dflt_margin: i32,
    pinfo: &mut PackInfo,
) -> PackMode {
    // C's int → unsigned conversion of the margin
    pinfo.margin = get_pack(st, g, gi, dflt_margin, dflt_margin) as u32;
    // pack.c:1289-1291 — the `Verbose` trace: unported trace channel
    pinfo.do_splines = false;
    pinfo.fixed = None;
    get_pack_mode_info(st, g, gi, dflt, pinfo)
}

// ---------------------------------------------------------------------------
// the neato-family node-mode packing (W5): genPoly/placeGraphs over
// per-graph node boxes and splines, without a DotState.  The algorithms
// are the landed poly_graphs machinery's; only the data source differs
// (C reads the same ND_ fields through the graph record).
// ---------------------------------------------------------------------------

/// one graph's pack input: its bb, its nodes' (coord, xsize, ysize), and
/// its per-node out-edge splines with head coords.
pub struct NodePackGraph {
    pub bb: Boxf,
    /// `ND_coord` + `ND_xsize`/`ND_ysize` per node (creation order).
    pub nodes: Vec<(Pt, f64, f64)>,
    /// per node, `agfstout`'s (spline, head coord) pairs.
    pub out_edges: Vec<Vec<(Option<Spline>, Pt)>>,
}

/// `genPoly`'s node-mode arm (pack.c:336-396) over [`NodePackGraph`]s.
fn gen_poly_nodes(
    gi: usize,
    graphs: &[NodePackGraph],
    info: &mut GInfo,
    ssize: i32,
    pinfo: &PackInfo,
    center: Pt,
) {
    let g0 = &graphs[gi];
    let margin = pinfo.margin;
    let do_splines = pinfo.do_splines;
    // an empty graph's bb is C's (0,0)-(0,0) (utils.c:641-645) — the
    // sentinel never reaches the grid math
    let (bb_ll, bb_ur) = if g0.nodes.is_empty() {
        ((0.0, 0.0), (0.0, 0.0))
    } else {
        g0.bb
    };
    let dx = center.0 - bb_ll.0.round();
    let dy = center.1 - bb_ll.1.round();

    let mut ps = PointSet::new();
    for (ni, (ptf, xsize, ysize)) in g0.nodes.iter().enumerate() {
        let mut pt = (ptf.0.round(), ptf.1.round());
        move_pt(&mut pt, dx, dy);
        let s2 = (
            (margin as f64 + xsize / 2.0).round(),
            (margin as f64 + ysize / 2.0).round(),
        );
        let mut ll = (pt.0 - s2.0, pt.1 - s2.1);
        let mut ur = (pt.0 + s2.0, pt.1 + s2.1);
        cell_of(&mut ll, ssize);
        ll = (ll.0.round(), ll.1.round());
        cell_of(&mut ur, ssize);
        ur = (ur.0.round(), ur.1.round());

        let mut x = ll.0;
        while x <= ur.0 {
            let mut y = ll.1;
            while y <= ur.1 {
                ps.add(x, y);
                y += 1.0;
            }
            x += 1.0;
        }

        cell_of(&mut pt, ssize);
        pt = (pt.0.round(), pt.1.round());
        for (spl, head_coord) in &g0.out_edges[ni] {
            fill_edge(spl.as_ref(), *head_coord, pt, &mut ps, dx, dy, ssize, do_splines);
        }
    }

    info.cells = ps.points();
    let w = grid(bb_ur.0 - bb_ll.0 + 2.0 * margin as f64, ssize);
    let h = grid(bb_ur.1 - bb_ll.1 + 2.0 * margin as f64, ssize);
    info.perim = w + h;
}

/// `packGraphs`' polyomino half for the neato family (pack.c:942-1000's
/// putGraphs with mode <= l_graph, genPoly's node arm): returns each
/// graph's placement offset.  `None` when no placement came back.
pub fn poly_graphs_nodes(
    graphs: &mut [NodePackGraph],
    pinfo: &mut PackInfo,
) -> Option<Vec<Pt>> {
    let ng = graphs.len();
    if ng == 0 {
        return None;
    }
    let fixed = pinfo.fixed.as_deref();
    let mut fixed_cnt = 0;
    let mut fixed_bb: Boxf = ((0.0, 0.0), (0.0, 0.0));

    for (i, g0) in graphs.iter().enumerate() {
        if let Some(fixed) = fixed
            && fixed[i]
        {
            let bb = (
                (g0.bb.0.0.round(), g0.bb.0.1.round()),
                (g0.bb.1.0.round(), g0.bb.1.1.round()),
            );
            if fixed_cnt > 0 {
                fixed_bb.0.0 = fixed_bb.0.0.min(bb.0.0);
                fixed_bb.0.1 = fixed_bb.0.1.min(bb.0.1);
                fixed_bb.1.0 = fixed_bb.1.0.max(bb.1.0);
                fixed_bb.1.1 = fixed_bb.1.1.max(bb.1.1);
            } else {
                fixed_bb = bb;
            }
            fixed_cnt += 1;
        }
    }

    let bbs: Vec<Boxf> = graphs.iter().map(|g0| g0.bb).collect();
    let step_size = compute_step(ng, &bbs, pinfo.margin);
    if step_size <= 0 {
        return None;
    }

    let mut center = (0.0, 0.0);
    if fixed.is_some() {
        center.0 = ((fixed_bb.0.0 + fixed_bb.1.0) / 2.0).round();
        center.1 = ((fixed_bb.0.1 + fixed_bb.1.1) / 2.0).round();
    }
    let mut infos: Vec<GInfo> = Vec::with_capacity(ng);
    for (i, _) in graphs.iter().enumerate() {
        let mut info = GInfo { index: i, ..GInfo::default() };
        // pinfo.mode <= l_graph on every neato caller (l_node default) —
        // genPoly's node arm (the gen_box bb-only arm is l_graph+)
        gen_poly_nodes(i, graphs, &mut info, step_size, pinfo, center);
        infos.push(info);
    }

    let mut order: Vec<usize> = (0..ng).collect();
    order.sort_by(|&a, &b| cmpf(&infos[a], &infos[b]));

    let mut ps = PointSet::new();
    let mut places = vec![(0.0, 0.0); ng];
    let trace = std::env::var("W5_DEBUG_PACK").is_ok();
    if trace {
        eprintln!("PACK| ng={ng} step={step_size} margin={}", pinfo.margin);
        for (i, inf) in infos.iter().enumerate() {
            eprintln!("PACK| info[{i}] idx={} perim={} nc={} bb=({:?})", inf.index, inf.perim, inf.cells.len(), bbs[i]);
        }
        eprintln!("PACK| order={order:?}");
    }
    match fixed {
        Some(fixed) => {
            // the reproduced pack.c:860-870 inconsistency (the poly_graphs
            // twin's BUG(port) note)
            for (i, &si) in order.iter().enumerate() {
                if fixed[i] {
                    let place = place_fixed(&infos[si], &mut ps, center);
                    places[infos[si].index] = place;
                }
            }
            for (i, &si) in order.iter().enumerate() {
                if !fixed[i] {
                    let place = place_graph(i, &infos[si], &mut ps, step_size, pinfo.margin, &bbs);
                    places[infos[si].index] = place;
                }
            }
        }
        None => {
            for (i, &si) in order.iter().enumerate() {
                let place = place_graph(i, &infos[si], &mut ps, step_size, pinfo.margin, &bbs);
                places[infos[si].index] = place;
            }
        }
    }
    if trace {
        for (i, p) in places.iter().enumerate() {
            eprintln!("PACK| places[{i}] = {:?}", p);
        }
    }

    Some(places)
}

#[cfg(test)]
mod gate_tests {
    use super::compute_step;

    /// `computeStep` (pack.c:65-98) adds `2 * margin` to every box edge,
    /// on both the width and the height. Two 3x3 boxes at margin 8 are
    /// 19x19, giving a=199, b=-76, c=-722, d=580488 and r=2.105 -> 2;
    /// counting the margin once on *either* axis lands at 1.60/1.86 -> 1.
    /// Margin 1 gives 0.554 -> 0, lifted to 1 by pack.c:95's zero floor.
    #[test]
    fn compute_step_counts_the_margin_on_both_sides() {
        let bbs = [((0.0, 0.0), (3.0, 3.0)), ((0.0, 0.0), (3.0, 3.0))];
        assert_eq!(compute_step(2, &bbs, 8), 2);
        assert_eq!(compute_step(2, &bbs, 1), 1);
    }
}
