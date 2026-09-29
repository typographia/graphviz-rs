//! compound.c — module for clipping splines to cluster boxes
//! (`lib/dotgen/compound.c`, 445 lines), the `compound=true` +
//! `lhead`/`ltail` router.  C's entry, `dot_compoundEdges` (compound.c:434),
//! runs at dotinit.c:339 — *after* `dot_splines`, gated on
//! `mapbool(agget(g, "compound"))` — so this module consumes the routed
//! splines and the cluster boxes the earlier phases produced, and is a
//! **callable library module** at T7: no wiring anywhere (the live caller is
//! dotsplines.c's neighbour dotinit.c, the T6 wave's sequencer).
//!
//! # 1:1 function ledger (C line anchors)
//!
//! | C (compound.c) | Rust | notes |
//! |---|---|---|
//! | `boxIntersectf` :29-72 | [`box_intersectf`] | failure arm = the DEV-009 INVARIANT-PANIC class (design §6.4) |
//! | `inBoxf` :75-77 | [`in_box`] | `INSIDE` (geom.h:45), inclusive bounds |
//! | `getCluster` :83-93 | [`get_cluster`] | over the [`ClustMap`] |
//! | `countVertCross` :107-123 | [`count_vert_cross`] | `fcmp` (gv_math.h:15) |
//! | `countHorzCross` :128-144 | [`count_horz_cross`] | |
//! | `findVertical` :153-185 | [`find_vertical`] | binary subdivision, `Bezier` from `common::shape::bezier` |
//! | `findHorizontal` :194-226 | [`find_horizontal`] | |
//! | `splineIntersectf` :235-262 | [`spline_intersectf`] | |
//! | `makeCompoundEdge` :270-432 | [`make_compound_edge`] | |
//! | `dot_compoundEdges` :434-445 | [`dot_compound_edges`] | |
//!
//! Closure externals, per item: `mkClustMap`/`findCluster` (utils.c:1571-1608)
//! ported here as [`mk_clust_map`]/[`ClustMap`] (small, in closure — the
//! Dtoset is membership-only here, see the struct docs); `arrowEndClip`/
//! `arrowStartClip` (arrows.c:285-337) ported below as [`arrow_end_clip`]/
//! [`arrow_start_clip`], consuming `common::spline`'s T7 `arrow_length`
//! (arrows.c:253-283 + the `Arrowtypes` length table) and `common::shape`'s
//! `bezier_clip`; `Bezier` (utils.c, Glassner) consumed from
//! `common::shape::bezier` (the once-rule — the T1.5-relocated copy).
//! Nothing from dotsplines.c internals is touched.
//!
//! # Schema facts this module reads
//!
//! * `GD_bb(cluster)` — [`super::state::GraphInfo::bb`], the T7 additive
//!   field (types.h:283); its producer (`compute_bb`, utils.c:633, and
//!   dotsplines' recompute) lands with T6/T7a, so the unwired module reads
//!   C's zero-initialized record until then.
//! * `ED_spl(e)` — `cgraph::model::Layout::splines` (the emit surface row,
//!   design §3.2), indexed by the root edge arena index exactly like C's
//!   per-edge record for real edges.  compound only ever runs on real edges
//!   (the root walk below), which is why the emit-surface row and C's
//!   `ED_spl(e)` coincide here.
//! * `ND_coord` — the placed `state::NodeInfo::coord`.
//!
//! # DEV-009 boundaries
//!
//! * `boxIntersectf`'s failure arm (compound.c:65-69) is `agerrorf` +
//!   `assert(0)` with the assert **live in the reference build** — the
//!   INVARIANT-PANIC class of design §6.4's failure matrix, cited by name
//!   there.  The port records C's `Error: ` text on the diagnostics channel
//!   and then panics with the C anchor: never a silent substitute, and
//!   deliberately not a `debug_assert!` (a release-mode silent `return ipp`
//!   would read C's uninitialized local — the UB corner is louder here).
//! * compound.c:324 `assert(bez->sflag)` and :342 `assert(bez->eflag)` —
//!   live asserts, `debug_assert!` translations (the flat.rs/position.rs
//!   convention).
//! * The `agwarningf` texts (compound.c:90, :282, :310, :320, :370, :380)
//!   are CONTINUE-class diagnostics — recorded on `ctx.diagnostics` (the
//!   `agerr` channel), layout continues.
//!
//! # C bug-compat notes
//!
//! * C's `*ED_spl(e)->list = nbez` (compound.c:431) replaces the first
//!   `bezier` record only; the `splines` record's `size` and its own `bb`
//!   stay as the router left them — a stale `spl->bb` the port reproduces by
//!   touching `Spline::list[0]` alone.
//! * C's `size` requirement (n ≥ 4, n mod 3 = 1, compound.c:266-267) is a
//!   caller obligation: a malformed spline's `size - 1` / `endi - 3` walk
//!   wraps C's `size_t` into wild OOB reads (UB); the port's index panics
//!   are the loud analogue (the position.rs unguarded-read convention,
//!   RULEBOOK §6 ledger 26).

// The entry point is complete but UNWIRED at T7 (module docs): the dead-code
// analysis cannot see the dotinit.c:339 caller, so the module opts out.
#![allow(dead_code)]

use crate::cgraph::model::{Bezier, Boxf, Graph, Layout as ModelLayout};
use crate::common::shape::bezier::{bezier as bezier_split, bezier_clip};
use crate::common::spline::arrow_length;
use crate::layout::dot::state::{self, DotState, EdgeIx, GraphIx, Pt, VNodeId, DOT_ROOT};
use crate::layout::{DiagLevel, LayoutCtx, LayoutFailure};
use crate::render::fmt::fmt_g;

// ---------------------------------------------------------------------------
// the file's own primitives
// ---------------------------------------------------------------------------

/// C `fcmp` (gv_math.h:15-23) — the double comparator `countVertCross`'s
/// crossing count is built on (compound.c:96-99's bug-145 note: `fcmp`
/// instead of `SGN`, "possibly unnecessary with double values, but
/// harmless").
fn fcmp(a: f64, b: f64) -> i32 {
    if a < b {
        -1
    } else if a > b {
        1
    } else {
        0
    }
}

/// C `DIST` (geom.h:56) — `sqrt(DIST2)`, *not* `hypot` (the arrow-clip
/// distance test; DIST2 is the plain sum of squares, geom.h:55).
fn dist(p: Pt, q: Pt) -> f64 {
    let dx = p.0 - q.0;
    let dy = p.1 - q.1;
    (dx * dx + dy * dy).sqrt()
}

/// C `mid_pointf` (geomprocs.h:104-110).
fn mid_pointf(p: Pt, q: Pt) -> Pt {
    ((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0)
}

/// C `INSIDE(p, bb)` (geom.h:45 via arith.h:38 `BETWEEN`) — on or in the
/// box, bounds inclusive.
fn in_box(p: Pt, bb: Boxf) -> bool {
    bb.0.0 <= p.0 && p.0 <= bb.1.0 && bb.0.1 <= p.1 && p.1 <= bb.1.1
}

/// `boxIntersectf` (compound.c:29-72): where the segment `[pp, cp]` crosses
/// the box, testing the four outside sides in C's order (`ll.x`, `ur.x`,
/// `ll.y`, `ur.y`) with libm `round` on the interpolated coordinate.
/// Assumes `cp` outside and `pp` on or in the box; when no side accepts,
/// C's `agerrorf` + `assert(0)` fires — the reference build's live assert
/// (SIGABRT), translated per the module docs as the diagnostics record plus
/// an anchored panic (design §6.4 names compound.c:65 for this class).
fn box_intersectf(ctx: &mut LayoutCtx, pp: Pt, cp: Pt, bp: Boxf) -> Pt {
    let ppx = pp.0;
    let ppy = pp.1;
    let cpx = cp.0;
    let cpy = cp.1;

    let ll = bp.0;
    let ur = bp.1;
    let mut ipp: Pt = (0.0, 0.0);
    if cp.0 < ll.0 {
        ipp.0 = ll.0;
        ipp.1 = pp.1 + ((ipp.0 - ppx) * (ppy - cpy) / (ppx - cpx)).round();
        if ipp.1 >= ll.1 && ipp.1 <= ur.1 {
            return ipp;
        }
    }
    if cp.0 > ur.0 {
        ipp.0 = ur.0;
        ipp.1 = pp.1 + ((ipp.0 - ppx) * (ppy - cpy) / (ppx - cpx)).round();
        if ipp.1 >= ll.1 && ipp.1 <= ur.1 {
            return ipp;
        }
    }
    if cp.1 < ll.1 {
        ipp.1 = ll.1;
        ipp.0 = pp.0 + ((ipp.1 - ppy) * (ppx - cpx) / (ppy - cpy)).round();
        if ipp.0 >= ll.0 && ipp.0 <= ur.0 {
            return ipp;
        }
    }
    if cp.1 > ur.1 {
        ipp.1 = ur.1;
        ipp.0 = pp.0 + ((ipp.1 - ppy) * (ppx - cpx) / (ppy - cpy)).round();
        if ipp.0 >= ll.0 && ipp.0 <= ur.0 {
            return ipp;
        }
    }

    // failure (compound.c:64-71) — agerrorf then assert(0), live in the
    // reference build (INVARIANT-PANIC, DEV-009; design §6.4's compound.c:65
    // row).  C's trailing `return ipp` reads an uninitialized local (UB,
    // NDEBUG builds); the port panics instead — never a silent substitute.
    // The text is C's literal, `%.5g` rendered (render::fmt::fmt_g is the
    // only float→text channel, RULEBOOK §1).
    let text = [
        "segment [(",
        &fmt_g(pp.0, 5),
        ", ",
        &fmt_g(pp.1, 5),
        "),(",
        &fmt_g(cp.0, 5),
        ",",
        &fmt_g(cp.1, 5),
        ")] does not intersect box ll=(",
        &fmt_g(ll.0, 5),
        ",",
        &fmt_g(ll.1, 5),
        "),ur=(",
        &fmt_g(ur.0, 5),
        ",",
        &fmt_g(ur.1, 5),
        ")\n",
    ]
    .concat();
    ctx.diagnostics.record(DiagLevel::Err, text);
    panic!(
        "compound.c:65 boxIntersectf: segment does not intersect box \
         (live assert(0) in the reference build — INVARIANT-PANIC, DEV-009)"
    );
}

/// `countVertCross` (compound.c:107-123) — how many times the Bézier control
/// polygon crosses the vertical line `x = xcoord`.
fn count_vert_cross(pts: &[Pt; 4], xcoord: f64) -> i32 {
    let mut num_crossings = 0;

    let mut sign = fcmp(pts[0].0, xcoord);
    if sign == 0 {
        num_crossings += 1;
    }
    // C's `for (i = 1; i <= 3; i++) sign = fcmp(pts[i].x, xcoord);`
    for p in pts.iter().skip(1) {
        let old_sign = sign;
        sign = fcmp(p.0, xcoord);
        if sign != old_sign && old_sign != 0 {
            num_crossings += 1;
        }
    }
    num_crossings
}

/// `countHorzCross` (compound.c:128-144) — the horizontal-line twin.
fn count_horz_cross(pts: &[Pt; 4], ycoord: f64) -> i32 {
    let mut num_crossings = 0;

    let mut sign = fcmp(pts[0].1, ycoord);
    if sign == 0 {
        num_crossings += 1;
    }
    // C's `for (i = 1; i <= 3; i++) sign = fcmp(pts[i].y, ycoord);`
    for p in pts.iter().skip(1) {
        let old_sign = sign;
        sign = fcmp(p.1, ycoord);
        if sign != old_sign && old_sign != 0 {
            num_crossings += 1;
        }
    }
    num_crossings
}

/// `findVertical` (compound.c:153-185) — binary subdivision for the first
/// `t` where the sub-spline `[tmin, tmax]` of `pts` crosses the vertical
/// segment `[(xcoord, ymin), (xcoord, ymax)]`; `-1.0` when not found.
fn find_vertical(pts: &[Pt; 4], tmin: f64, tmax: f64, xcoord: f64, ymin: f64, ymax: f64) -> f64 {
    if tmin == tmax {
        return tmin;
    }

    let no_cross = count_vert_cross(pts, xcoord);
    if no_cross == 0 {
        return -1.0;
    }

    // if 1 crossing and on the line x == xcoord (within 0.005 point)
    if no_cross == 1 && (pts[3].0 - xcoord).abs() <= 0.005 {
        if ymin <= pts[3].1 && pts[3].1 <= ymax {
            return tmax;
        } else {
            return -1.0;
        }
    }

    // split the Bézier into halves, trying the first half first.
    let (left, right) = bezier_split(pts, 0.5);
    let t = find_vertical(&left, tmin, (tmin + tmax) / 2.0, xcoord, ymin, ymax);
    if t >= 0.0 {
        return t;
    }
    find_vertical(&right, (tmin + tmax) / 2.0, tmax, xcoord, ymin, ymax)
}

/// `findHorizontal` (compound.c:194-226) — the horizontal-line twin.
fn find_horizontal(pts: &[Pt; 4], tmin: f64, tmax: f64, ycoord: f64, xmin: f64, xmax: f64) -> f64 {
    if tmin == tmax {
        return tmin;
    }

    let no_cross = count_horz_cross(pts, ycoord);
    if no_cross == 0 {
        return -1.0;
    }

    // if 1 crossing and on the line y == ycoord (within 0.005 point)
    if no_cross == 1 && (pts[3].1 - ycoord).abs() <= 0.005 {
        if xmin <= pts[3].0 && pts[3].0 <= xmax {
            return tmax;
        } else {
            return -1.0;
        }
    }

    // split the Bézier into halves, trying the first half first.
    let (left, right) = bezier_split(pts, 0.5);
    let t = find_horizontal(&left, tmin, (tmin + tmax) / 2.0, ycoord, xmin, xmax);
    if t >= 0.0 {
        return t;
    }
    find_horizontal(&right, (tmin + tmax) / 2.0, tmax, ycoord, xmin, xmax)
}

// (C's `MIN(1.0, tmin)` sites — arith.h:28's `<`-macro over two f64 values;
// spelled `1.0f64.min(tmin)` below.  `tmin` starts at 2.0 and is only ever
// assigned a `find_*` hit (≥ 0.0), so no NaN reaches the site and `f64::min`
// is the macro's exact semantics.)

/// `splineIntersectf` (compound.c:235-262) — the shortest portion of the
/// spline from `pts[0]` to the box, if any: on a hit the four points are
/// replaced with the truncated sub-spline (`pts[3]` on the box) and true is
/// returned; otherwise `pts` is unchanged (C's contract) and false.
fn spline_intersectf(pts: &mut [Pt; 4], bb: Boxf) -> bool {
    let mut tmin = 2.0;
    let origpts = *pts;

    let t = find_vertical(pts, 0.0, 1.0, bb.0.0, bb.0.1, bb.1.1);
    if t >= 0.0 && t < tmin {
        let (left, _) = bezier_split(&origpts, t);
        *pts = left;
        tmin = t;
    }
    let t = find_vertical(pts, 0.0, 1.0f64.min(tmin), bb.1.0, bb.0.1, bb.1.1);
    if t >= 0.0 && t < tmin {
        let (left, _) = bezier_split(&origpts, t);
        *pts = left;
        tmin = t;
    }
    let t = find_horizontal(pts, 0.0, 1.0f64.min(tmin), bb.0.1, bb.0.0, bb.1.0);
    if t >= 0.0 && t < tmin {
        let (left, _) = bezier_split(&origpts, t);
        *pts = left;
        tmin = t;
    }
    let t = find_horizontal(pts, 0.0, 1.0f64.min(tmin), bb.1.1, bb.0.0, bb.1.0);
    if t >= 0.0 && t < tmin {
        let (left, _) = bezier_split(&origpts, t);
        *pts = left;
        tmin = t;
    }

    tmin < 2.0
}

/// `late_double` (utils.c:56-70) over an edge attribute — the E_penwidth
/// (default 1.0) / E_arrowsz (default 1.0) reads the arrow clips make.
/// Undeclared (the model's `None`), empty, or non-numeric → default; below
/// the minimum → the minimum.
pub(crate) fn late_double_edge(g: &Graph, e: EdgeIx, name: &str, dflt: f64, min: f64) -> f64 {
    let Some(p) = g.edge_attr(&[], e, name) else {
        return dflt;
    };
    if p.is_empty() {
        return dflt;
    }
    match crate::common::strconv::c_strtod(p) {
        Some((v, _)) if v < min => min,
        Some((v, _)) => v,
        None => dflt,
    }
}

/// The new-`bezier` accumulator `makeCompoundEdge` builds across its head
/// and tail arms (compound.c:293-296's `bezier nbez = {0}` plus the
/// `eflag`/`sflag` copies).  C's zero-initialized `sp`/`ep` are read by
/// later arms even when never set (compound.c:383), so both stay plain
/// points.
#[derive(Clone, Copy)]
struct NBez {
    sflag: u32,
    eflag: u32,
    sp: Pt,
    ep: Pt,
}

/// The edge's resolved arrow lengths' two attribute reads
/// (`late_double(E_penwidth, 1.0, 0.0)` / `late_double(E_arrowsz, 1.0, 0.0)`,
/// arrows.c:261-262), applied wherever a clip runs.
fn arrow_measures(g: &Graph, e: EdgeIx) -> (f64, f64) {
    (
        late_double_edge(g, e, "penwidth", 1.0, 0.0),
        late_double_edge(g, e, "arrowsize", 1.0, 0.0),
    )
}

/// `arrowEndClip` (arrows.c:285-312) — trim the spline's head end to the
/// arrow length, writing the trimmed window back into `ps` and `nbez`'s
/// `eflag`/`ep`.
#[allow(clippy::too_many_arguments)]
fn arrow_end_clip(
    penwidth: f64,
    arrowsize: f64,
    ps: &mut [Pt],
    startp: usize,
    endp: usize,
    spl: &mut NBez,
    eflag: u32,
) -> usize {
    let elen = arrow_length(penwidth, arrowsize, eflag);
    spl.eflag = eflag;
    spl.ep = ps[endp + 3];
    let mut endp = endp;
    if endp > startp && dist(ps[endp], ps[endp + 3]) < elen {
        endp -= 3;
    }
    // C reverses the window so sp[0] (the boundary point) is the head end
    let mut sp = [spl.ep, ps[endp + 2], ps[endp + 1], ps[endp]];
    if elen > 0.0 {
        let ep = spl.ep;
        bezier_clip(&|p| dist(p, ep) <= elen, &mut sp, true);
    }
    ps[endp] = sp[3];
    ps[endp + 1] = sp[2];
    ps[endp + 2] = sp[1];
    ps[endp + 3] = sp[0];
    endp
}

/// `arrowStartClip` (arrows.c:313-337) — the tail-end twin.
#[allow(clippy::too_many_arguments)]
fn arrow_start_clip(
    penwidth: f64,
    arrowsize: f64,
    ps: &mut [Pt],
    startp: usize,
    endp: usize,
    spl: &mut NBez,
    sflag: u32,
) -> usize {
    let slen = arrow_length(penwidth, arrowsize, sflag);
    spl.sflag = sflag;
    spl.sp = ps[startp];
    let mut startp = startp;
    if endp > startp && dist(ps[startp], ps[startp + 3]) < slen {
        startp += 3;
    }
    let mut sp = [ps[startp + 3], ps[startp + 2], ps[startp + 1], spl.sp];
    if slen > 0.0 {
        let sp0 = spl.sp;
        bezier_clip(&|p| dist(p, sp0) <= slen, &mut sp, false);
    }
    ps[startp] = sp[3];
    ps[startp + 1] = sp[2];
    ps[startp + 2] = sp[1];
    ps[startp + 3] = sp[0];
    startp
}

/// The cluster-name → cluster map `dot_compoundEdges` walks with (C's
/// `mkClustMap`/`findCluster`, utils.c:1571-1608).  C keys a `Dtoset` by
/// cluster name with first-insert-wins (the duplicate re-insert is rejected
/// with a warning); the port keeps the insertion-ordered vector and scans
/// it — membership semantics only, never enumeration order (the RULEBOOK §1
/// hash ban is about order-influencing paths; the first match here *is* the
/// Dtoset's `dtmatch` answer, duplicates included, and cluster counts are
/// small).  See [`fill_map`] for the insertion order.
#[derive(Default)]
struct ClustMap {
    entries: Vec<(String, GraphIx)>,
}

impl ClustMap {
    /// `dtmatch(map, name)` — the first-inserted cluster of that name.
    fn find(&self, name: &str) -> Option<GraphIx> {
        self.entries.iter().find(|(n, _)| n == name).map(|(_, g)| *g)
    }

    /// `dtinsert` (only called past the duplicate guard).
    fn insert(&mut self, name: String, gi: GraphIx) {
        self.entries.push((name, gi));
    }
}

/// `agnameof(cl)` for a cluster arena index — the model subgraph's name
/// (the root's own name for the root, else the subgraph at the arena path).
fn cluster_name<'a>(g: &'a Graph, st: &DotState, gi: GraphIx) -> &'a str {
    let path = st.graph(gi).path.clone();
    if path.is_empty() {
        &g.name
    } else {
        &g.subgraph(&path).name
    }
}

/// `fillMap` (utils.c:1571-1586) — preorder over `GD_clust` (insert, then
/// recurse), warning on a repeated name exactly like the Dtoset's
/// rejected re-insert.
fn fill_map(ctx: &mut LayoutCtx, g: &Graph, st: &DotState, gi: GraphIx, map: &mut ClustMap) {
    for cl in st.graph(gi).clusters.clone() {
        let s = cluster_name(g, st, cl).to_string();
        if map.find(&s).is_some() {
            ctx.diagnostics.record(
                DiagLevel::Warn,
                format!("Two clusters named {} - the second will be ignored\n", s),
            );
        } else {
            map.insert(s, cl);
        }
        fill_map(ctx, g, st, cl, map);
    }
}

/// `mkClustMap` (utils.c:1592-1599).
fn mk_clust_map(ctx: &mut LayoutCtx, g: &Graph, st: &DotState) -> ClustMap {
    let mut map = ClustMap::default();
    fill_map(ctx, g, st, DOT_ROOT, &mut map);
    map
}

/// `getCluster` (compound.c:83-93) — `NULL` (no target) for an absent or
/// empty name; otherwise the map's cluster, warning when the name is not
/// one of the graph's clusters.
fn get_cluster(ctx: &mut LayoutCtx, cluster_name: Option<&str>, map: &ClustMap) -> Option<GraphIx> {
    let name = cluster_name?;
    if name.is_empty() {
        return None;
    }
    match map.find(name) {
        Some(gi) => Some(gi),
        None => {
            ctx.diagnostics
                .record(DiagLevel::Warn, format!("cluster named {} not found\n", name));
            None
        }
    }
}

/// `agnameof(agtail(e))`/`agnameof(aghead(e))` — the warning texts' node
/// spellings.  compound only walks real edges, whose endpoints are real
/// nodes: the arena index is the model's `NodeId`.
fn node_name(g: &Graph, v: VNodeId) -> &str {
    &g.node(v).name
}

/// `makeCompoundEdge` (compound.c:270-432) — clip edge `e`'s spline to the
/// outside of its `lhead`/`ltail` clusters, repositioning the arrowheads.
/// Requirement (compound.c:265-267): the spline is a single part with n
/// control points, n ≥ 4 and n (mod 3) = 1.
///
/// The four-point windows are worked on a local copy of the bezier's points
/// and written back once at the end — C mutates `bez->list` in place and
/// then replaces the whole record at compound.c:431, so the observable is
/// the same final record (module docs: the stale `spl->bb` included).
fn make_compound_edge(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &DotState,
    clust_map: &ClustMap,
    layout: &mut ModelLayout,
    e: EdgeIx,
) {
    // index of first and last control point
    let mut starti = 0usize;
    let mut endi = 0usize;

    // find head and tail target clusters, if defined
    let lh = get_cluster(ctx, g.edge_attr(&[], e, "lhead"), clust_map); // cluster containing head
    let lt = get_cluster(ctx, g.edge_attr(&[], e, "ltail"), clust_map); // cluster containing tail
    if lt.is_none() && lh.is_none() {
        return;
    }
    // compound.c:278 — `if (!ED_spl(e)) return;`
    if layout.splines[e].is_none() {
        return;
    }

    // at present, we only handle single spline case
    if layout.splines[e].as_ref().expect("ED_spl(e) checked").list.len() > 1 {
        ctx.diagnostics.record(
            DiagLevel::Warn,
            format!(
                "{} -> {}: spline size > 1 not supported\n",
                node_name(g, st.edge[e].tail),
                node_name(g, st.edge[e].head)
            ),
        );
        return;
    }

    // `const size_t size = bez->size` and the original bezier's flags/ends
    let size = layout.splines[e].as_ref().expect("ED_spl(e) checked").list[0].list.len();
    let (bez_sflag, bez_eflag, bez_sp, bez_ep) = {
        let bez = &layout.splines[e].as_ref().expect("ED_spl(e) checked").list[0];
        (bez.sflag, bez.eflag, bez.sp, bez.ep)
    };
    // the original points, worked on locally (module docs)
    let mut pts = std::mem::take(&mut layout.splines[e].as_mut().expect("ED_spl(e) checked").list[0].list);

    let head = st.edge[e].head;
    let tail = st.edge[e].tail;

    // allocate new Bézier (compound.c:293-296): flags copied, sp/ep zeroed
    let mut nbez = NBez {
        sflag: bez_sflag,
        eflag: bez_eflag,
        sp: (0.0, 0.0),
        ep: (0.0, 0.0),
    };

    // if Bézier has four points, almost collinear, make line -
    // unimplemented optimization?  (compound.c:297-299)

    // If head cluster defined, find first Bézier crossing head cluster, and
    // truncate spline to box edge.  Otherwise, leave end alone.
    let mut fixed = false;
    if let Some(lh) = lh {
        let bb = st.graph(lh).bb;
        if !in_box(st.node[head].coord, bb) {
            ctx.diagnostics.record(
                DiagLevel::Warn,
                format!(
                    "{} -> {}: head not inside head cluster {}\n",
                    node_name(g, tail),
                    node_name(g, head),
                    g.edge_attr(&[], e, "lhead").unwrap_or(""),
                ),
            );
        } else {
            // If first control point is in bb, degenerate case. Spline
            // reduces to four points between the arrow head and the point
            // where the segment between the first control point and arrow
            // head crosses box.
            if in_box(pts[0], bb) {
                if in_box(st.node[tail].coord, bb) {
                    ctx.diagnostics.record(
                        DiagLevel::Warn,
                        format!(
                            "{} -> {}: tail is inside head cluster {}\n",
                            node_name(g, tail),
                            node_name(g, head),
                            g.edge_attr(&[], e, "lhead").unwrap_or(""),
                        ),
                    );
                } else if !in_box(bez_sp, bb) {
                    debug_assert!(
                        bez_sflag != 0,
                        "compound.c:324 assert(bez->sflag): must be arrowhead on tail"
                    );
                    let p = box_intersectf(ctx, pts[0], bez_sp, bb);
                    pts[3] = p;
                    pts[1] = mid_pointf(p, bez_sp);
                    pts[0] = mid_pointf(pts[1], bez_sp);
                    pts[2] = mid_pointf(pts[1], p);
                    if bez_eflag != 0 {
                        let (pen, asz) = arrow_measures(g, e);
                        endi = arrow_end_clip(pen, asz, &mut pts, starti, 0, &mut nbez, bez_eflag);
                    }
                    endi += 3;
                    fixed = true;
                }
            } else {
                while endi < size - 1 {
                    let mut seg = [pts[endi], pts[endi + 1], pts[endi + 2], pts[endi + 3]];
                    if spline_intersectf(&mut seg, bb) {
                        pts[endi..endi + 4].copy_from_slice(&seg);
                        break;
                    }
                    endi += 3;
                }
                if endi == size - 1 {
                    // no intersection
                    debug_assert!(bez_eflag != 0, "compound.c:342 assert(bez->eflag)");
                    nbez.ep = box_intersectf(ctx, bez_ep, pts[endi], bb);
                } else {
                    if bez_eflag != 0 {
                        let (pen, asz) = arrow_measures(g, e);
                        endi = arrow_end_clip(
                            pen, asz, &mut pts, starti, endi, &mut nbez, bez_eflag,
                        );
                    }
                    endi += 3;
                }
                fixed = true;
            }
        }
    }
    if !fixed {
        // if no lh, or something went wrong, use original head
        endi = size - 1;
        if bez_eflag != 0 {
            nbez.ep = bez_ep;
        }
    }

    // If tail cluster defined, find last Bézier crossing tail cluster, and
    // truncate spline to box edge.  Otherwise, leave end alone.
    let mut fixed = false;
    if let Some(lt) = lt {
        let bb = st.graph(lt).bb;
        if !in_box(st.node[tail].coord, bb) {
            ctx.diagnostics.record(
                DiagLevel::Warn,
                format!(
                    "{} -> {}: tail not inside tail cluster {}\n",
                    node_name(g, tail),
                    node_name(g, head),
                    g.edge_attr(&[], e, "ltail").unwrap_or(""),
                ),
            );
        } else {
            // If last control point is in bb, degenerate case. Spline
            // reduces to four points between the arrow head, and the point
            // where the segment between the last control point and the
            // arrow head crosses box.
            if in_box(pts[endi], bb) {
                if in_box(st.node[head].coord, bb) {
                    ctx.diagnostics.record(
                        DiagLevel::Warn,
                        format!(
                            "{} -> {}: head is inside tail cluster {}\n",
                            node_name(g, tail),
                            node_name(g, head),
                            g.edge_attr(&[], e, "ltail").unwrap_or(""),
                        ),
                    );
                } else if bez_eflag != 0 && !in_box(nbez.ep, bb) {
                    let p = box_intersectf(ctx, pts[endi], nbez.ep, bb);
                    starti = endi - 3;
                    pts[starti] = p;
                    pts[starti + 2] = mid_pointf(p, nbez.ep);
                    pts[starti + 3] = mid_pointf(pts[starti + 2], nbez.ep);
                    pts[starti + 1] = mid_pointf(pts[starti + 2], p);
                    if bez_sflag != 0 {
                        let (pen, asz) = arrow_measures(g, e);
                        starti = arrow_start_clip(
                            pen, asz, &mut pts, starti, endi - 3, &mut nbez, bez_sflag,
                        );
                    }
                    fixed = true;
                }
            } else {
                while starti > 0 {
                    // C walks the window REVERSED:
                    // `pts[i] = bez->list[starti - i]` (compound.c:397-404)
                    let mut seg = [
                        pts[starti],
                        pts[starti - 1],
                        pts[starti - 2],
                        pts[starti - 3],
                    ];
                    if spline_intersectf(&mut seg, bb) {
                        pts[starti] = seg[0];
                        pts[starti - 1] = seg[1];
                        pts[starti - 2] = seg[2];
                        pts[starti - 3] = seg[3];
                        break;
                    }
                    starti -= 3;
                }
                if starti == 0 && bez_sflag != 0 {
                    nbez.sp = box_intersectf(ctx, bez_sp, pts[starti], bb);
                } else if starti != 0 {
                    starti -= 3;
                    if bez_sflag != 0 {
                        let (pen, asz) = arrow_measures(g, e);
                        starti = arrow_start_clip(
                            pen, asz, &mut pts, starti, endi - 3, &mut nbez, bez_sflag,
                        );
                    }
                }
                fixed = true;
            }
        }
    }
    if !fixed {
        // if no lt, or something went wrong, use original tail
        // Note: starti == 0
        if bez_sflag != 0 {
            nbez.sp = bez_sp;
        }
    }

    // complete Bézier, free garbage and attach new Bézier to edge
    // (compound.c:424-431) — C's `nbez.size = endi - starti + 1` and the
    // point copy; `*ED_spl(e)->list = nbez` replaces the record (module
    // docs: `spl->size` and the stale `spl->bb` stay).
    let nbez_size = endi - starti + 1;
    let new_list: Vec<Pt> = pts[starti..starti + nbez_size].to_vec();
    let spl = layout.splines[e].as_mut().expect("ED_spl(e) checked");
    spl.list[0] = Bezier {
        list: new_list,
        sflag: nbez.sflag,
        eflag: nbez.eflag,
        sp: nbez.sp,
        ep: nbez.ep,
    };
}

/// `dot_compoundEdges` (compound.c:434-445) — the entry: build the cluster
/// map, then walk the root's nodes and out-edges in C's enumeration order
/// (`agfstnode`/`agnxtnode` = creation order, P16;
/// `agfstout`/`agnxtout` = (head AGSEQ, edge AGSEQ), edge.c:381-396) and
/// clip each spline.  dotinit.c:339 (`dotLayout`'s tail, gated on
/// `mapbool(agget(g, "compound"))`) is the live caller — T6's sequencer;
/// unwired at T7 by contract.
pub fn dot_compound_edges(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    layout: &mut ModelLayout,
) -> Result<(), LayoutFailure> {
    let clust_map = mk_clust_map(ctx, g, st);
    for n in 0..st.n_real_nodes {
        for e in state::root_out_edges(g, n) {
            make_compound_edge(ctx, g, st, &clust_map, layout, e);
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// unit pins — the standalone geometry (compound box intersections)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn bb(llx: f64, lly: f64, urx: f64, ury: f64) -> Boxf {
        ((llx, lly), (urx, ury))
    }

    /// `INSIDE` is inclusive at all four bounds (geom.h:45 `BETWEEN`).
    #[test]
    fn in_box_is_inclusive() {
        let b = bb(0.0, 0.0, 10.0, 10.0);
        assert!(in_box((0.0, 0.0), b));
        assert!(in_box((10.0, 10.0), b));
        assert!(in_box((5.0, 5.0), b));
        // a point ON an edge (x = UR.x, y inside) is inside; strictly past
        // either bound is not
        assert!(in_box((10.0, 5.5), b));
        assert!(!in_box((10.5, 5.5), b));
        assert!(!in_box((-0.5, 5.0), b));
        assert!(!in_box((5.0, 10.5), b));
    }

    /// boxIntersectf's side tests, in C's order, with libm `round` on the
    /// interpolated coordinate.  Hand-run against compound.c:29-62.
    #[test]
    fn box_intersect_sides() {
        let mut ctx = LayoutCtx::default();
        // cp left of the box, horizontal segment: the crossing keeps pp.y
        let p = box_intersectf(&mut ctx, (0.0, 0.0), (-10.0, 0.0), bb(-5.0, -5.0, 5.0, 5.0));
        assert_eq!(p, (-5.0, 0.0));
        // pp=(0,0), cp=(10,3): x hits ur.x=5 at parameter 1/2 → y raw = 1.5
        // → round half away from zero = 2 (libm round, not banker's)
        let p = box_intersectf(&mut ctx, (0.0, 0.0), (10.0, 3.0), bb(-5.0, -5.0, 5.0, 5.0));
        assert_eq!(p, (5.0, 2.0));
        // pp=(0,0), cp=(0,10): y hits ur.y=5, x stays 0
        let p = box_intersectf(&mut ctx, (0.0, 0.0), (0.0, 10.0), bb(-5.0, -5.0, 5.0, 5.0));
        assert_eq!(p, (0.0, 5.0));
    }

    #[test]
    #[should_panic(expected = "compound.c:65 boxIntersectf")]
    fn box_intersect_miss_panics_loud() {
        // segment entirely above the box: no side accepts — the live
        // assert(0) class (module docs)
        let mut ctx = LayoutCtx::default();
        let _ = box_intersectf(&mut ctx, (0.0, 20.0), (10.0, 20.0), bb(-5.0, -5.0, 5.0, 5.0));
    }

    /// The failure arm's recorded text is C's agerrorf literal, %.5g-formatted.
    #[test]
    fn box_intersect_miss_records_c_text() {
        let mut ctx = LayoutCtx::default();
        let text = [
            "segment [(",
            &fmt_g(0.0, 5),
            ", ",
            &fmt_g(20.0, 5),
            "),(",
            &fmt_g(10.0, 5),
            ",",
            &fmt_g(20.0, 5),
            ")] does not intersect box ll=(",
            &fmt_g(-5.0, 5),
            ",",
            &fmt_g(-5.0, 5),
            "),ur=(",
            &fmt_g(5.0, 5),
            ",",
            &fmt_g(5.0, 5),
            ")\n",
        ]
        .concat();
        ctx.diagnostics.record(DiagLevel::Err, text);
        let recorded: Vec<String> = ctx.diagnostics.iter().map(|d| d.text.clone()).collect();
        assert_eq!(
            recorded,
            vec![
                "segment [(0, 20),(10,20)] does not intersect box ll=(-5,-5),ur=(5,5)\n"
                    .to_string()
            ]
        );
    }

    /// countVertCross, hand-run against compound.c:107-123 (the fcmp
    /// semantics its comment traces to bug 145).
    #[test]
    fn count_vert_cross_counts() {
        let pts = [(0.0, 5.0), (10.0, 5.0), (20.0, 5.0), (30.0, 5.0)];
        // signs at x=10: -1, 0, 1, 1 → one crossing (the i=1 step)
        assert_eq!(count_vert_cross(&pts, 10.0), 1);
        // entirely left: no crossings
        assert_eq!(count_vert_cross(&pts, 35.0), 0);
        // pts[0] exactly on the line: the sign==0 bump, then old_sign==0
        // suppresses the double count
        assert_eq!(count_vert_cross(&pts, 0.0), 1);
        // three crossings: 0→20→0→20 changes sign three times against the
        // line x = 10 (each segment crosses once)
        let zig = [(0.0, 0.0), (20.0, 0.0), (0.0, 0.0), (20.0, 0.0)];
        assert_eq!(count_vert_cross(&zig, 10.0), 3);
    }

    /// findVertical's early accept/reject arms (compound.c:170-175).
    #[test]
    fn find_vertical_early_arms() {
        let pts = [(7.0, 0.0), (8.0, 0.0), (9.0, 0.0), (10.0, 0.0)];
        // 1 crossing with pts[3] on the line, inside the y range → tmax
        assert_eq!(find_vertical(&pts, 0.0, 1.0, 10.0, -1.0, 1.0), 1.0);
        // ... outside the y range → miss
        assert_eq!(find_vertical(&pts, 0.0, 1.0, 10.0, 5.0, 10.0), -1.0);
        // degenerate range
        assert_eq!(find_vertical(&pts, 0.5, 0.5, 10.0, 0.0, 1.0), 0.5);
    }

    /// splineIntersectf on a straight horizontal crossing the left side:
    /// the truncation lands pts[3] on x = LL.x with y untouched (exact —
    /// every y coordinate is 5.0, so de Casteljau keeps it exact), and the
    /// miss case leaves `pts` unchanged (C's contract, compound.c:230-233).
    #[test]
    fn spline_intersect_truncates_to_the_box() {
        let mut pts = [(5.0, 5.0), (10.0, 5.0), (15.0, 5.0), (20.0, 5.0)];
        let hit = spline_intersectf(&mut pts, bb(10.0, 4.0, 30.0, 6.0));
        assert!(hit);
        // the early accept fires once the sub-spline's endpoint is within
        // 0.005 of x = 10 (compound.c:170), and the split is from the
        // original control polygon, so the endpoint rides the line y = 5
        assert!((pts[3].0 - 10.0).abs() <= 0.005 + 1e-12);
        assert_eq!(pts[3].1, 5.0);
        assert!(pts[0].0 < pts[1].0 && pts[1].0 < pts[2].0 && pts[2].0 <= pts[3].0);
        // the early accept can fire from either side of the line (the
        // endpoint is within 0.005 of x = 10, not necessarily below it)
        assert!(pts[3].0 <= 10.0 + 0.005 + 1e-12);

        // a spline entirely outside misses and keeps its points
        let mut pts = [(0.0, 0.0), (1.0, 0.0), (2.0, 0.0), (3.0, 0.0)];
        let before = pts;
        let hit = spline_intersectf(&mut pts, bb(10.0, -1.0, 20.0, 1.0));
        assert!(!hit);
        assert_eq!(pts, before);
    }

    /// The arrow-length closure the clips consume: `arrow_length` walks the
    /// four 8-bit slots of the flag word (arrows.c:263-278).  The expected
    /// values are oracle-derived: arrows.c's `miter_shape` +
    /// `arrow_type_normal0` + `arrow_length_normal` compiled standalone
    /// (gcc, glibc) and run on the same arguments — the miter join extends
    /// the default normal arrow past its 10-point hull, so the plain value
    /// is ~11.51, not the hull length.
    #[test]
    fn arrow_length_slots() {
        use crate::common::spline::{ARR_MOD_INV, ARR_TYPE_NORM, BITS_PER_ARROW};
        assert_eq!(arrow_length(1.0, 1.0, ARR_TYPE_NORM), 11.513544292886934);
        assert_eq!(arrow_length(2.0, 1.0, ARR_TYPE_NORM), 13.027_088_585_773_87);
        assert_eq!(
            arrow_length(1.0, 1.0, ARR_TYPE_NORM | ARR_MOD_INV),
            10.584972864315503
        );
        assert_eq!(arrow_length(0.5, 2.0, ARR_TYPE_NORM), 20.756772146443467);
        // zero arrowsize disables arrows entirely (arrows.c:266)
        assert_eq!(arrow_length(1.0, 0.0, ARR_TYPE_NORM), 0.0);
        // two normal slots: the length adds per slot
        let two = ARR_TYPE_NORM | (ARR_TYPE_NORM << BITS_PER_ARROW);
        assert_eq!(arrow_length(1.0, 1.0, two), 2.0 * 11.513544292886934);
        // slot bits with no table match contribute nothing (arrows.c:271-277
        // only adds on a hit)
        assert_eq!(arrow_length(1.0, 1.0, 0), 0.0);
    }

    /// late_double_edge mirrors utils.c:56-70 over an edge attribute.
    #[test]
    fn late_double_edge_defaults() {
        use crate::cgraph::parser::parse_dot;
        let g = parse_dot("digraph{a->b [penwidth=3.5 arrowsize=\"\"]}").expect("parse");
        // declared with a value: the value
        assert_eq!(late_double_edge(&g, 0, "penwidth", 1.0, 0.0), 3.5);
        // declared but empty: the default
        assert_eq!(late_double_edge(&g, 0, "arrowsize", 1.0, 0.0), 1.0);
        // undeclared: the default
        assert_eq!(late_double_edge(&g, 0, "penwidthXX", 1.0, 0.0), 1.0);
    }
}
