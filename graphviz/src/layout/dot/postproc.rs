//! `lib/common/postproc.c` — the dot engine's post-layout pass, 1:1 with the
//! C file: `dotneato_postprocess` = `gv_postprocess(g, 1)` (postproc.c:691).
//!
//! # What runs (dotinit.c:517)
//!
//! C's `dot_layout` calls `dotneato_postprocess(g)` after `doDot`, i.e.
//! `gv_postprocess(g, allowTranslation = 1)` (postproc.c:592-687):
//!
//! 1. `place_graph_label` (postproc.c:734) / `place_flip_graph_label`
//!    (:699) — every *cluster* label's position from its `GD_border`
//!    allowance (`do_graph_label` set it, input.c:880-901);
//! 2. `addXLabels` (:405) — node/edge xlabels, unplaced edge labels and the
//!    head/tail labels through the exterior-label solver
//!    ([`crate::common::xlabel`]), each placed label growing `GD_bb` through
//!    `updateBB` (utils.c:624);
//! 3. the root graph label's `GD_bb` growth (postproc.c:619-656);
//! 4. `translate_drawing` (:153) with `Offset` from `GD_bb`'s corner per
//!    rankdir (:658-672) — every `ND_coord`, spline point, label position and
//!    bounding box moves so the drawing's lower-left lands at the origin
//!    (`map_point`, postproc.c:90-96), and a flipped drawing's node sizes
//!    reset to the unflipped pair first (`gv_nodesize(v, false)`, :167);
//! 5. `place_root_label` (:180) — the root label that step 3 made room for.
//!
//! The state the pass touches is engine-internal ([`DotState`]); the emit
//! rows (`cgraph::model::Layout`) are filled from it by the caller
//! ([`super::dotinit::dot_layout_entry`]).
//!
//! # Not ported
//!
//! * `printData` (postproc.c:217-240) is the `Verbose`-gated trace — the
//!   T2-R1 unported trace channel.
//! * `Show_boxes` (`_showbox` hand-off, postproc.c:678-686) — the
//!   ND/GD_showboxes readers are DEBUG-only on this path (the T6b
//!   verification stands).

use crate::cgraph::model::{AttrCat, Graph};
use crate::common::shape::POINTS_PER_INCH;
use crate::common::xlabel::{self, Obj, XLabel};
use crate::layout::dot::state::{
    self, DotState, EdgeIx, GraphIx, DOT_ROOT, EDGETYPE_CURVED, EDGETYPE_NONE, EDGETYPE_SPLINE,
    IGNORED,
};
use crate::layout::{DiagLevel, LayoutCtx};

type Pt = (f64, f64);

/// geom.h:74.
const MILLIPOINT: f64 = 0.001;
/// const.h:111-114 — `GD_border(g)`'s indices.
const BOTTOM_IX: usize = 0;
const RIGHT_IX: usize = 1;
const TOP_IX: usize = 2;
const LEFT_IX: usize = 3;

/// `dotneato_postprocess` (postproc.c:691-693).
pub fn dotneato_postprocess(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
) -> Result<(), LayoutFailureAlias> {
    gv_postprocess(ctx, g, st, true)
}

/// The failure channel (`Aborted` is the only class this pass can raise —
/// the xlabel solver's >64-objects refusal, P22's loud boundary).
pub type LayoutFailureAlias = crate::layout::LayoutFailure;

/// `gv_postprocess` (postproc.c:592-687).  C's `Rankdir`/`Flip`/`Offset`
/// file statics are locals here.
pub fn gv_postprocess(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    allow_translation: bool,
) -> Result<(), LayoutFailureAlias> {
    let rankdir = st.graph(DOT_ROOT).rankdir;
    let flip = st.graph(DOT_ROOT).flip();

    // Handle cluster labels (postproc.c:605-611)
    if flip {
        place_flip_graph_label(st, DOT_ROOT);
    } else {
        place_graph_label(st, DOT_ROOT);
    }

    // Everything has been placed except the root graph label, if any.
    // The graph positions have not yet been rotated back if necessary.
    add_x_labels(ctx, g, st)?;

    // Add space for graph label if necessary (postproc.c:619-656)
    let mut dimen = (0.0f64, 0.0f64);
    let label_unset = matches!(&st.graph(DOT_ROOT).label, Some(l) if !l.set);
    if label_unset {
        dimen = st.graph(DOT_ROOT).label.as_ref().expect("checked").dimen;
        // PAD(dimen) (macros.h:29)
        dimen.0 += 4.0 * crate::common::shape::GAP;
        dimen.1 += 2.0 * crate::common::shape::GAP;
        let pos_flag = st.graph(DOT_ROOT).label_pos;
        let bb = &mut st.graph_mut(DOT_ROOT).bb;
        if flip {
            if pos_flag & 1 != 0 {
                bb.1.0 += dimen.1;
            } else {
                bb.0.0 -= dimen.1;
            }
            if dimen.0 > bb.1.1 - bb.0.1 {
                let diff = (dimen.0 - (bb.1.1 - bb.0.1)) / 2.0;
                bb.0.1 -= diff;
                bb.1.1 += diff;
            }
        } else if pos_flag & 1 != 0 {
            if rankdir == 0 {
                // RANKDIR_TB
                bb.1.1 += dimen.1;
            } else {
                bb.0.1 -= dimen.1;
            }
            if dimen.0 > bb.1.0 - bb.0.0 {
                let diff = (dimen.0 - (bb.1.0 - bb.0.0)) / 2.0;
                bb.0.0 -= diff;
                bb.1.0 += diff;
            }
        } else if rankdir == 0 {
            bb.0.1 -= dimen.1;
            if dimen.0 > bb.1.0 - bb.0.0 {
                let diff = (dimen.0 - (bb.1.0 - bb.0.0)) / 2.0;
                bb.0.0 -= diff;
                bb.1.0 += diff;
            }
        } else {
            bb.1.1 += dimen.1;
            if dimen.0 > bb.1.0 - bb.0.0 {
                let diff = (dimen.0 - (bb.1.0 - bb.0.0)) / 2.0;
                bb.0.0 -= diff;
                bb.1.0 += diff;
            }
        }
    }
    if allow_translation {
        let bb = st.graph(DOT_ROOT).bb;
        let offset: Pt = match rankdir {
            0 => bb.0,                         // TB: Offset = GD_bb.LL
            1 => (-bb.1.1, bb.0.0),            // LR
            2 => (bb.0.0, -bb.1.1),            // BT
            3 => (bb.0.1, bb.0.0),             // RL
            _ => unreachable!("rankdir is two bits"),
        };
        translate_drawing(ctx, g, st, rankdir as i32, offset);
    }
    if label_unset {
        place_root_label(st, dimen);
    }
    Ok(())
}

/// `place_flip_graph_label` (postproc.c:699-725) — the cluster labels in the
/// flipped frame, where the border allowance lives on the LEFT/RIGHT axis.
fn place_flip_graph_label(st: &mut DotState, gi: GraphIx) {
    let children = st.graph(gi).children.clone();
    let label_unset = matches!(&st.graph(gi).label, Some(l) if !l.set);
    if gi != DOT_ROOT && label_unset {
        let pos_flag = st.graph(gi).label_pos;
        let bb = st.graph(gi).bb;
        let d = if pos_flag & 1 != 0 {
            st.graph(gi).border[RIGHT_IX]
        } else {
            st.graph(gi).border[LEFT_IX]
        };
        let mut p: Pt;
        if pos_flag & 1 != 0 {
            p = (bb.1.0 - d.0 / 2.0, 0.0);
        } else {
            p = (bb.0.0 + d.0 / 2.0, 0.0);
        }
        if pos_flag & 4 != 0 {
            p.1 = bb.0.1 + d.1 / 2.0;
        } else if pos_flag & 2 != 0 {
            p.1 = bb.1.1 - d.1 / 2.0;
        } else {
            p.1 = (bb.0.1 + bb.1.1) / 2.0;
        }
        let label = st.graph_mut(gi).label.as_mut().expect("checked");
        label.pos = p;
        label.set = true;
    }
    for c in children {
        place_flip_graph_label(st, c);
    }
}

/// `place_graph_label` (postproc.c:728-762) — the cluster labels, recursive.
fn place_graph_label(st: &mut DotState, gi: GraphIx) {
    let children = st.graph(gi).children.clone();
    let label_unset = matches!(&st.graph(gi).label, Some(l) if !l.set);
    if gi != DOT_ROOT && label_unset {
        let pos_flag = st.graph(gi).label_pos;
        let bb = st.graph(gi).bb;
        let d = if pos_flag & 1 != 0 {
            st.graph(gi).border[TOP_IX]
        } else {
            st.graph(gi).border[BOTTOM_IX]
        };
        let mut p: Pt;
        if pos_flag & 1 != 0 {
            p = (0.0, bb.1.1 - d.1 / 2.0);
        } else {
            p = (0.0, bb.0.1 + d.1 / 2.0);
        }
        if pos_flag & 4 != 0 {
            p.0 = bb.1.0 - d.0 / 2.0;
        } else if pos_flag & 2 != 0 {
            p.0 = bb.0.0 + d.0 / 2.0;
        } else {
            p.0 = (bb.0.0 + bb.1.0) / 2.0;
        }
        let label = st.graph_mut(gi).label.as_mut().expect("checked");
        label.pos = p;
        label.set = true;
    }
    for c in children {
        place_graph_label(st, c);
    }
}

/// `place_root_label` (postproc.c:180-204) — the root label after the
/// translate, positioned inside the grown `GD_bb`.
fn place_root_label(st: &mut DotState, d: Pt) {
    let pos_flag = st.graph(DOT_ROOT).label_pos;
    let bb = st.graph(DOT_ROOT).bb;
    let mut p: Pt;
    if pos_flag & 4 != 0 {
        p = (bb.1.0 - d.0 / 2.0, 0.0);
    } else if pos_flag & 2 != 0 {
        p = (bb.0.0 + d.0 / 2.0, 0.0);
    } else {
        p = ((bb.0.0 + bb.1.0) / 2.0, 0.0);
    }
    if pos_flag & 1 != 0 {
        p.1 = bb.1.1 - d.1 / 2.0;
    } else {
        p.1 = bb.0.1 + d.1 / 2.0;
    }
    let label = st.graph_mut(DOT_ROOT).label.as_mut().expect("label set");
    label.pos = p;
    label.set = true;
}

/// `updateBB` (utils.c:624-628) — grow the graph's box by a placed label.
fn update_bb(bb: &mut (Pt, Pt), lp: &state::Label, flip: bool) {
    *bb = add_label_bb(*bb, lp, flip);
}

/// `addLabelBB` (utils.c:569-597).
pub fn add_label_bb(bb: (Pt, Pt), lp: &state::Label, flipxy: bool) -> (Pt, Pt) {
    let mut bb = bb;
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
    bb
}

/// `map_point` (postproc.c:90-96) — the rankdir rotation then the offset.
fn map_point(p: Pt, rankdir: i32, offset: Pt) -> Pt {
    let p = crate::common::shape::ccwrotatepf(p, 90 * rankdir);
    (p.0 - offset.0, p.1 - offset.1)
}

/// `map_edge` (postproc.c:98-125) — one edge's spline points, the arrow tips
/// and the label positions.  C runs it per node over `agfstout`'s list
/// (postproc.c:170-172); the caller walks the same per-node out-edge lists.
fn map_edge(ctx: &mut LayoutCtx, g: &Graph, st: &mut DotState, e: EdgeIx, rankdir: i32, offset: Pt) {
    let Some(spl) = st.edge[e].spl.as_mut() else {
        // postproc.c:101-105 — `if (!Concentrate && ED_edge_type(e) !=
        // IGNORED) agerrorf("lost %s %s edge\n", agnameof(agtail(e)),
        // agnameof(aghead(e)))`.  C's `return` leaves the edge untransformed;
        // the AGERR record is what makes such a run exit 1 (DEV-009
        // CONTINUE).  Unreachable after dot_splines wired (every root edge
        // routed or IGNORED) — the branch is the honest shape of C's.
        if !ctx.concentrate && st.edge[e].edge_type != IGNORED {
            ctx.diagnostics.record(
                DiagLevel::Err,
                format!(
                    "lost {} {} edge\n",
                    g.node(st.edge[e].tail).name,
                    g.node(st.edge[e].head).name
                ),
            );
        }
        return;
    };
    for bz in spl.list.iter_mut() {
        for p in bz.list.iter_mut() {
            *p = map_point(*p, rankdir, offset);
        }
        if bz.sflag != 0 {
            bz.sp = map_point(bz.sp, rankdir, offset);
        }
        if bz.eflag != 0 {
            bz.ep = map_point(bz.ep, rankdir, offset);
        }
    }
    if let Some(l) = st.edge[e].label.as_mut() {
        l.pos = map_point(l.pos, rankdir, offset);
    }
    if let Some(l) = st.edge[e].xlabel.as_mut() {
        l.pos = map_point(l.pos, rankdir, offset);
    }
    if let Some(l) = st.edge[e].head_label.as_mut() {
        l.pos = map_point(l.pos, rankdir, offset);
    }
    if let Some(l) = st.edge[e].tail_label.as_mut() {
        l.pos = map_point(l.pos, rankdir, offset);
    }
}

/// `translate_bb` (postproc.c:127-151) — the graph's and every cluster's box.
fn translate_bb(st: &mut DotState, gi: GraphIx, rankdir: i32, offset: Pt) {
    let bb = st.graph(gi).bb;
    let new_bb = if rankdir == 1 || rankdir == 2 {
        // RANKDIR_LR or RANKDIR_BT
        (
            map_point((bb.0.0, bb.1.1), rankdir, offset),
            map_point((bb.1.0, bb.0.1), rankdir, offset),
        )
    } else {
        (
            map_point(bb.0, rankdir, offset),
            map_point(bb.1, rankdir, offset),
        )
    };
    st.graph_mut(gi).bb = new_bb;
    if let Some(l) = st.graph_mut(gi).label.as_mut() {
        l.pos = map_point(l.pos, rankdir, offset);
    }
    let children = st.graph(gi).children.clone();
    for c in children {
        translate_bb(st, c, rankdir, offset);
    }
}

/// `translate_drawing` (postproc.c:153-175).
fn translate_drawing(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    rankdir: i32,
    offset: Pt,
) {
    let shift = offset != (0.0, 0.0);
    if !shift && rankdir == 0 {
        return;
    }
    let n_real = st.n_real_nodes;
    for id in 0..n_real {
        if rankdir != 0 {
            // gv_nodesize(v, false) — the UNflipped pair (postproc.c:167).
            // C reads ND_width/ND_height, the inches the shape initfns
            // stored back (poly_init's tail, shapes.c:2367-2377); the port
            // carries them on the node record (T7a-2) so this is the inches
            // themselves — the earlier (lw+rw)/72 reconstruction was not
            // 1-ulp exact ((w*72)/72 ≠ w in IEEE754).
            let (w, h) = (st.node[id].width_in, st.node[id].height_in);
            let (lw, rw, ht) = crate::common::shape::gv_nodesize(w, h);
            st.node[id].lw = lw;
            st.node[id].rw = rw;
            st.node[id].ht = ht;
        }
        st.node[id].coord = map_point(st.node[id].coord, rankdir, offset);
        if let Some(l) = st.node[id].xlabel.as_mut() {
            l.pos = map_point(l.pos, rankdir, offset);
        }
        // `if (State == GVSPLINES)` (postproc.c:167) — State rides the
        // graph's `Layout` (dotsplines.c:477's tail write; the `splines=""`
        // early return at dotsplines.c:239-240 leaves it GVBEGIN, so this
        // loop — and with it postproc.c:104's `lost %s %s edge` — is
        // unreachable for that input, exactly as in C).
        //
        // The per-tail walk is the shared index (`agfstout`, F3): the real
        // arena edges `[0..n_real_edges)` mirror the model root edges, so
        // the model-root out-list IS the `st.edge` filter this used to
        // rebuild per node — same indices, same `(head, index)` order.
        if g.layout.state_gvsplines {
            for e in state::root_out_edges(st, g, id) {
                map_edge(ctx, g, st, e, rankdir, offset);
            }
        }
    }
    translate_bb(st, DOT_ROOT, rankdir as i32, offset);
}

// ---------------------------------------------------------------------------
// addXLabels (postproc.c:405-587)
// ---------------------------------------------------------------------------

/// `HAVE_EDGE(ep)` (postproc.c:401) — edge geometry computed and present.
fn have_edge(st: &DotState, et: u16, e: EdgeIx) -> bool {
    et != EDGETYPE_NONE && st.edge[e].spl.is_some()
}

/// `edgeMidpoint` (splines.c:1282-1299): the degenerate case keeps the
/// endpoint; the spline modes use `dotneato_closest` toward the midpoint of
/// the endpoints; the line modes use `polylineMidpoint`.
fn edge_midpoint(st: &DotState, et: u16, e: EdgeIx) -> Pt {
    let spl = st.edge[e].spl.as_ref().expect("HAVE_EDGE checked");
    let (p, q) = end_points(spl);
    if approx_eqpt(p, q, MILLIPOINT) {
        return p;
    } else if et == EDGETYPE_SPLINE || et == EDGETYPE_CURVED {
        let d = mid_pointf(p, q);
        dotneato_closest(spl, d)
    } else {
        polyline_midpoint(spl)
    }
}

/// `endPoints` (splines.c:1223-1241).
fn end_points(spl: &state::Splines) -> (Pt, Pt) {
    let first = spl.list.first().expect("non-empty ED_spl");
    let p = if first.sflag != 0 { first.sp } else { first.list[0] };
    let last = spl.list.last().expect("non-empty ED_spl");
    let q = if last.eflag != 0 { last.ep } else { last.list[last.list.len() - 1] };
    (p, q)
}

/// C `APPROXEQPT` (geom.h).
fn approx_eqpt(p: Pt, q: Pt, eps: f64) -> bool {
    ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt() <= eps
}

/// C `mid_pointf` (geom.h).
fn mid_pointf(p: Pt, q: Pt) -> Pt {
    ((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0)
}

/// `polylineMidpoint` (splines.c:1246-1280) — the half-arc-length point of
/// the control polygon, reported with its segment's endpoints.
fn polyline_midpoint(spl: &state::Splines) -> Pt {
    let mut dist = 0.0f64;
    for bz in &spl.list {
        let n = bz.list.len();
        let mut j = 0usize;
        let mut k = 3usize;
        while k < n {
            let pf = bz.list[j];
            let qf = bz.list[k];
            dist += ((pf.0 - qf.0).powi(2) + (pf.1 - qf.1).powi(2)).sqrt();
            j += 3;
            k += 3;
        }
    }
    dist /= 2.0;
    for bz in &spl.list {
        let n = bz.list.len();
        let mut j = 0usize;
        let mut k = 3usize;
        while k < n {
            let pf = bz.list[j];
            let qf = bz.list[k];
            let d = ((pf.0 - qf.0).powi(2) + (pf.1 - qf.1).powi(2)).sqrt();
            if d >= dist {
                return ((qf.0 * dist + pf.0 * (d - dist)) / d, (qf.1 * dist + pf.1 * (d - dist)) / d);
            }
            dist -= d;
            j += 3;
            k += 3;
        }
    }
    unreachable!("polylineMidpoint: dist exhausted its own sum")
}

/// `edgeTailpoint` (postproc.c:242-257).
fn edge_tailpoint(st: &DotState, e: EdgeIx) -> Pt {
    let Some(spl) = st.edge[e].spl.as_ref() else {
        return (0.0, 0.0);
    };
    let bez = &spl.list[0];
    if bez.sflag != 0 {
        bez.sp
    } else {
        bez.list[0]
    }
}

/// `edgeHeadpoint` (postproc.c:260-275).
fn edge_headpoint(st: &DotState, e: EdgeIx) -> Pt {
    let Some(spl) = st.edge[e].spl.as_ref() else {
        return (0.0, 0.0);
    };
    let bez = spl.list.last().expect("non-empty");
    if bez.eflag != 0 {
        bez.ep
    } else {
        bez.list[bez.list.len() - 1]
    }
}

/// `getsplinepoints` (splines.c:1381-1394) — the ORIGINAL edge's spline
/// (C walks `ED_to_orig` until `ED_spl` is found or the edge is NORMAL).  The
/// port's engine edges carry `spl` on the root image, so a real edge index is
/// already the answer; virtual images are resolved by the caller.
fn getsplinepoints(st: &DotState, e: EdgeIx) -> bool {
    st.edge[e].spl.is_some()
}

/// `dotneato_closest` (utils.c:560-615) — the point on the spline closest to
/// `pt`, by a bisection on the best Bézier segment.
fn dotneato_closest(spl: &state::Splines, pt: Pt) -> Pt {
    let mut besti = usize::MAX;
    let mut bestj = usize::MAX;
    let mut bestdist2 = f64::MAX;
    for (i, bz) in spl.list.iter().enumerate() {
        for (j, b) in bz.list.iter().enumerate() {
            let d2 = (b.0 - pt.0).powi(2) + (b.1 - pt.1).powi(2);
            if bestj == usize::MAX || d2 < bestdist2 {
                besti = i;
                bestj = j;
                bestdist2 = d2;
            }
        }
    }
    let bz = &spl.list[besti];
    if bestj == bz.list.len() - 1 {
        bestj -= 1;
    }
    let j = 3 * (bestj / 3);
    let c: [Pt; 4] = [bz.list[j], bz.list[j + 1], bz.list[j + 2], bz.list[j + 3]];
    let mut low = 0.0f64;
    let mut high = 1.0f64;
    let mut dlow2 = dist2(c[0], pt);
    let mut dhigh2 = dist2(c[3], pt);
    let mut pt2;
    loop {
        let t = (low + high) / 2.0;
        let (_, right) = crate::common::shape::bezier::bezier(&c, t);
        pt2 = right[0];
        if (dlow2 - dhigh2).abs() < 1.0 {
            break;
        }
        if (high - low).abs() < 0.00001 {
            break;
        }
        if dlow2 < dhigh2 {
            high = t;
            dhigh2 = dist2(pt2, pt);
        } else {
            low = t;
            dlow2 = dist2(pt2, pt);
        }
    }
    pt2
}

fn dist2(p: Pt, q: Pt) -> f64 {
    (p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)
}

/// `addXLabels` (postproc.c:405-587).
fn add_x_labels(ctx: &mut LayoutCtx, g: &mut Graph, st: &mut DotState) -> Result<(), LayoutFailureAlias> {
    let has = st.graph(DOT_ROOT).has_labels;
    let et = st.graph(DOT_ROOT).flags & (7 << 1);
    let mut n_nlbls = 0usize; // # of unset node xlabels
    let mut n_elbls = 0usize; // # of unset edge labels or xlabels
    let mut n_set_lbls = 0usize; // # of set xlabels and edge labels
    let mut n_clbls = 0usize; // # of set cluster labels
    if has & crate::cgraph::model::has_labels::NODE_XLABEL == 0
        && has & crate::cgraph::model::has_labels::EDGE_XLABEL == 0
        && has & crate::cgraph::model::has_labels::TAIL_LABEL == 0
        && has & crate::cgraph::model::has_labels::HEAD_LABEL == 0
        && (has & crate::cgraph::model::has_labels::EDGE_LABEL == 0 || st.edge_labels_done)
    {
        return Ok(());
    }

    // The counts walk (postproc.c:428-464)
    for id in 0..st.n_real_nodes {
        if let Some(l) = &st.node[id].xlabel {
            if l.set {
                n_set_lbls += 1;
            } else {
                n_nlbls += 1;
            }
        }
        for e in state::root_out_edges(st, g, id) {
            if let Some(l) = &st.edge[e].xlabel {
                if l.set {
                    n_set_lbls += 1;
                } else if have_edge(st, et, e) {
                    n_elbls += 1;
                }
            }
            if let Some(l) = &st.edge[e].head_label {
                if l.set {
                    n_set_lbls += 1;
                } else if have_edge(st, et, e) {
                    n_elbls += 1;
                }
            }
            if let Some(l) = &st.edge[e].tail_label {
                if l.set {
                    n_set_lbls += 1;
                } else if have_edge(st, et, e) {
                    n_elbls += 1;
                }
            }
            if let Some(l) = &st.edge[e].label {
                if l.set {
                    n_set_lbls += 1;
                } else if have_edge(st, et, e) {
                    n_elbls += 1;
                }
            }
        }
    }
    if has & crate::cgraph::model::has_labels::GRAPH_LABEL != 0 {
        n_clbls = count_cluster_labels(st, DOT_ROOT);
    }

    // A label for each unpositioned external label
    let n_lbls = n_nlbls + n_elbls;
    if n_lbls == 0 {
        return Ok(());
    }

    let flip = st.graph(DOT_ROOT).flip();
    // An object for each node, each positioned external label, any cluster
    // label, and all unset edge labels and xlabels.
    let n_objs = st.n_real_nodes + n_set_lbls + n_clbls + n_elbls;
    let mut objs: Vec<Obj> = Vec::with_capacity(n_objs);
    let mut lbls: Vec<XLabel> = Vec::with_capacity(n_lbls);
    // C's `bb.LL = (pointf){DBL_MAX, …}` — the placer's own box
    let mut placer_bb: (Pt, Pt) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    // Which edge label each lbls slot came from, for the pos write-back:
    // (kind, edge) with kind 0 = label, 1 = tail, 2 = head, 3 = xlabel;
    // node xlabels are (4, node id).
    let mut slot_owner: Vec<(u8, usize)> = Vec::new();

    for id in 0..st.n_real_nodes {
        // addNodeObj (postproc.c:351-371)
        let (w_in, h_in) = node_dims(st, id, flip);
        let sz = (w_in * POINTS_PER_INCH, h_in * POINTS_PER_INCH);
        let pos = (st.node[id].coord.0 - sz.0 / 2.0, st.node[id].coord.1 - sz.1 / 2.0);
        objs.push(Obj { pos, sz, lbl: None });
        adjust_bb(&mut placer_bb, objs.last().expect("pushed"));
        if let Some(l) = st.node[id].xlabel.as_ref() {
            if l.set {
                objs.push(Obj { pos: (0.0, 0.0), sz: (0.0, 0.0), lbl: None });
                let o = objs.last_mut().expect("pushed");
                let bbp = add_label_obj(l, o, placer_bb, flip);
                placer_bb = bbp;
            } else {
                // C postproc.c:485-489: the UNSET node xlabel adds NO object
                // of its own — `addXLabel (lp, objp, xlp, 0, ignored)` runs
                // with initObj = 0, so it only hangs the label off the NODE's
                // object slot (`objp->lbl = xlp`).  Pushing a second zero-size
                // object here both inflates `objs` past C's `n_objs` and
                // anchors the candidate at the origin.
                add_x_label(l, &mut objs, &mut lbls, false, (0.0, 0.0), flip);
                slot_owner.push((4, id));
            }
        }
        for e in state::root_out_edges(st, g, id) {
            if let Some(l) = st.edge[e].label.clone() {
                if l.set {
                    objs.push(Obj { pos: (0.0, 0.0), sz: (0.0, 0.0), lbl: None });
                    let o = objs.last_mut().expect("pushed");
                    placer_bb = add_label_obj(&l, o, placer_bb, flip);
                } else if have_edge(st, et, e) {
                    let seed = edge_midpoint(st, et, e);
                    add_x_label(&l, &mut objs, &mut lbls, true, seed, flip);
                    slot_owner.push((0, e));
                } else {
                    ctx.diagnostics.record(
                        DiagLevel::Warn,
                        format!("no position for edge with label {}\n", l.text),
                    );
                    continue;
                }
            }
            if let Some(l) = st.edge[e].tail_label.clone() {
                if l.set {
                    objs.push(Obj { pos: (0.0, 0.0), sz: (0.0, 0.0), lbl: None });
                    let o = objs.last_mut().expect("pushed");
                    placer_bb = add_label_obj(&l, o, placer_bb, flip);
                } else if have_edge(st, et, e) && getsplinepoints(st, e) {
                    let seed = edge_tailpoint(st, e);
                    add_x_label(&l, &mut objs, &mut lbls, true, seed, flip);
                    slot_owner.push((1, e));
                } else {
                    ctx.diagnostics.record(
                        DiagLevel::Warn,
                        format!("no position for edge with tail label {}\n", l.text),
                    );
                    continue;
                }
            }
            if let Some(l) = st.edge[e].head_label.clone() {
                if l.set {
                    objs.push(Obj { pos: (0.0, 0.0), sz: (0.0, 0.0), lbl: None });
                    let o = objs.last_mut().expect("pushed");
                    placer_bb = add_label_obj(&l, o, placer_bb, flip);
                } else if have_edge(st, et, e) && getsplinepoints(st, e) {
                    let seed = edge_headpoint(st, e);
                    add_x_label(&l, &mut objs, &mut lbls, true, seed, flip);
                    slot_owner.push((2, e));
                } else {
                    ctx.diagnostics.record(
                        DiagLevel::Warn,
                        format!("no position for edge with head label {}\n", l.text),
                    );
                    continue;
                }
            }
            if let Some(l) = st.edge[e].xlabel.clone() {
                if l.set {
                    objs.push(Obj { pos: (0.0, 0.0), sz: (0.0, 0.0), lbl: None });
                    let o = objs.last_mut().expect("pushed");
                    placer_bb = add_label_obj(&l, o, placer_bb, flip);
                } else if have_edge(st, et, e) {
                    let seed = edge_midpoint(st, et, e);
                    add_x_label(&l, &mut objs, &mut lbls, true, seed, flip);
                    slot_owner.push((3, e));
                } else {
                    ctx.diagnostics.record(
                        DiagLevel::Warn,
                        format!("no position for edge with xlabel {}\n", l.text),
                    );
                    continue;
                }
            }
        }
    }
    if n_clbls != 0 {
        placer_bb = add_cluster_obj(st, DOT_ROOT, placer_bb, &mut objs);
    }

    // `late_bool(gp, force, true)` (postproc.c:568, utils.c:98-103) — the
    // `forcelabels` attribute over `mapBool(p, false)`, the same reader the
    // renderers' shared xlabel glue uses
    let force = {
        if g.attr_def(&[], crate::cgraph::model::AttrCat::Graph, "forcelabels").is_none() {
            true
        } else {
            let value = g.attr(&[], crate::cgraph::model::AttrCat::Graph, "forcelabels").unwrap_or_default();
            crate::layout::dot::dotinit::mapbool(&value)
        }
    };
    // label_params_t params = {.bb = placer_bb, …}; the verified candidate
    // scan order chain (shared with the renderers) turns the object box into
    // the candidate order.
    let items: Vec<(Pt, Pt, Pt)> = objs
        .iter()
        .map(|o| {
            let lsz = match o.lbl {
                Some(l) => lbls[l].sz,
                None => (0.0, 0.0),
            };
            (o.pos, o.sz, lsz)
        })
        .collect();
    let candidate_order = xlabel::hilbert_candidate_order(&items, placer_bb)
        .map_err(|e| crate::layout::LayoutFailure::Aborted {
            message: std::borrow::Cow::Owned(e.to_string()),
            anchor: "postproc.c:573 placeLabels",
        })?;
    xlabel::place_labels(&mut objs, &mut lbls, &candidate_order, force);

    // postproc.c:572-583 — write the placed positions back and grow GD_bb
    let mut slot_at = 0usize;
    let mut cnt = 0usize;
    for (kind, idx) in &slot_owner {
        let xl = &lbls[slot_at];
        slot_at += 1;
        if !xl.set {
            continue;
        }
        cnt += 1;
        let pos = (xl.pos.0 + xl.sz.0 / 2.0, xl.pos.1 + xl.sz.1 / 2.0);
        let dimen = {
            let lp = match *kind {
                0 => st.edge[*idx].label.as_mut(),
                1 => st.edge[*idx].tail_label.as_mut(),
                2 => st.edge[*idx].head_label.as_mut(),
                3 => st.edge[*idx].xlabel.as_mut(),
                _ => st.node[*idx].xlabel.as_mut(),
            }
            .expect("the record the slot came from");
            lp.pos = pos;
            lp.set = true;
            lp.dimen
        };
        // updateBB(gp, lp) (postproc.c:578) — the record's new pos/dimen by
        // value
        let lref = state::Label { pos, dimen, set: true, ..Default::default() };
        let bb = &mut st.graph_mut(DOT_ROOT).bb;
        update_bb(bb, &lref, flip);
    }
    // postproc.c:582-587: the Verbose arm is the documented-unported trace
    // channel (DEV-009 class 1); the non-verbose shortfall is a real
    // agwarningf.
    if cnt != n_lbls {
        ctx.diagnostics.record(
            DiagLevel::Warn,
            format!("{cnt} out of {n_lbls} exterior labels positioned.\n"),
        );
    }
    Ok(())
}

/// `countClusterLabels` (postproc.c:389-399).
fn count_cluster_labels(st: &DotState, gi: GraphIx) -> usize {
    let mut i = 0usize;
    if gi != DOT_ROOT && matches!(&st.graph(gi).label, Some(l) if l.set) {
        i += 1;
    }
    for c in st.graph(gi).children.clone() {
        i += count_cluster_labels(st, c);
    }
    i
}

/// `addClusterObj` (postproc.c:373-392) — the clusters' set labels, deepest
/// first (the recursion runs before the label at each level).
fn add_cluster_obj(st: &DotState, gi: GraphIx, mut bb: (Pt, Pt), objs: &mut Vec<Obj>) -> (Pt, Pt) {
    for c in st.graph(gi).children.clone() {
        bb = add_cluster_obj(st, c, bb, objs);
    }
    if gi != DOT_ROOT {
        if let Some(l) = st.graph(gi).label.as_ref() {
            if l.set {
                let mut o = Obj { pos: (0.0, 0.0), sz: (0.0, 0.0), lbl: None };
                bb = add_label_obj(l, &mut o, bb, false);
                objs.push(o);
            }
        }
    }
    bb
}

/// `adjustBB` (postproc.c:278-295).
fn adjust_bb(bb: &mut (Pt, Pt), objp: &Obj) {
    bb.0.0 = bb.0.0.min(objp.pos.0);
    bb.0.1 = bb.0.1.min(objp.pos.1);
    let ur = (objp.pos.0 + objp.sz.0, objp.pos.1 + objp.sz.1);
    bb.1.0 = bb.1.0.max(ur.0);
    bb.1.1 = bb.1.1.max(ur.1);
}

/// `addXLabel` (postproc.c:298-319).
fn add_x_label(
    lp: &state::Label,
    objs: &mut Vec<Obj>,
    lbls: &mut Vec<XLabel>,
    init_obj: bool,
    pos: Pt,
    flip: bool,
) {
    if init_obj {
        objs.push(Obj { pos, sz: (0.0, 0.0), lbl: Some(lbls.len()) });
    }
    let sz = if flip {
        (lp.dimen.1, lp.dimen.0)
    } else {
        lp.dimen
    };
    lbls.push(XLabel { pos, sz, set: false });
    let li = lbls.len() - 1;
    if let Some(o) = objs.last_mut() {
        o.lbl = Some(li);
    }
}

/// `addLabelObj` (postproc.c:321-349) — the object of a set label; returns
/// the adjusted box.
fn add_label_obj(lp: &state::Label, objp: &mut Obj, mut bb: (Pt, Pt), flip: bool) -> (Pt, Pt) {
    objp.sz = if flip {
        (lp.dimen.1, lp.dimen.0)
    } else {
        lp.dimen
    };
    objp.pos = (lp.pos.0 - objp.sz.0 / 2.0, lp.pos.1 - objp.sz.1 / 2.0);
    adjust_bb(&mut bb, objp);
    bb
}

/// `addNodeObj`'s size pair (postproc.c:351-371): `INCH2PS(ND_width/height)`
/// — the shape's final sizes, swapped when the drawing is flipped.
fn node_dims(st: &DotState, id: usize, flip: bool) -> (f64, f64) {
    // `ND_width(np)`/`ND_height(np)` — the shape-final inches, which the
    // engine never swaps (`gv_nodesize`'s flip swap touches ND_lw/rw/ht
    // only); `addNodeObj` swaps them itself under Flip (postproc.c:351-361:
    // `sz.x = INCH2PS(ND_height)`, `sz.y = INCH2PS(ND_width)`).  NOT
    // [`node_width_height`] — that pair is the post-`translate_drawing` row
    // the attribute printer reads, already swapped once.
    let (w, h) = (st.node[id].width_in, st.node[id].height_in);
    if flip {
        (h, w)
    } else {
        (w, h)
    }
}

/// `ND_width(n)`/`ND_height(n)` in inches — the shape-final values the
/// initfns stored back, carried on the node record (see
/// [`super::dotinit`]`::dot_init_node`); the pair swaps when the drawing is
/// still flipped.
pub fn node_width_height(st: &DotState, id: usize) -> (f64, f64) {
    if st.graph(DOT_ROOT).flip() {
        (st.node[id].height_in, st.node[id].width_in)
    } else {
        (st.node[id].width_in, st.node[id].height_in)
    }
}

/// `polylineMidpoint`'s twin for the renderers' shared Bézier list — the
/// [`edge_midpoint`] arm for the line modes.  Kept next to the C helper it
/// transcribes (`splines.c:1246-1280`).
pub fn edge_midpoint_of(st: &DotState, et: u16, e: EdgeIx) -> Pt {
    edge_midpoint(st, et, e)
}

/// The edge-type mask `addXLabels`/`place_portlabel` share with the router
/// (`EDGE_TYPE(g)`, macros.h:25).
pub fn edge_type_bits(st: &DotState) -> u16 {
    st.graph(DOT_ROOT).flags & (7 << 1)
}

/// `place_portlabel` (splines.c:1314-1379) — the head/tail label from the
/// spline's endpoint and the labelangle/labeldistance pair.  Returns whether
/// the label was placed (C's return value; the caller gates `updateBB`).
/// `late_double` for the two attributes is the engine's
/// [`crate::layout::dot::dotinit`] helper shape, inlined here over the root
/// graph's declarations.
pub fn place_portlabel(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    e: EdgeIx,
    head_p: bool,
) -> bool {
    if st.edge[e].edge_type == IGNORED {
        return false;
    }
    // add label here only if labelangle or labeldistance is defined; else,
    // use external label (splines.c:1321-1326)
    let angle_declared = g.attr_def(&[], AttrCat::Edge, "labelangle").is_some();
    let dist_declared = g.attr_def(&[], AttrCat::Edge, "labeldistance").is_some();
    let angle_empty = !angle_declared || g.edges[e].attrs.get("labelangle").unwrap_or("").is_empty();
    let dist_empty = !dist_declared || g.edges[e].attrs.get("labeldistance").unwrap_or("").is_empty();
    if angle_empty && dist_empty {
        return false;
    }
    if !getsplinepoints(st, e) {
        return false;
    }
    let spl = st.edge[e].spl.as_ref().expect("checked");
    let (pe, pf);
    if !head_p {
        let bez = &spl.list[0];
        if bez.sflag != 0 {
            pe = bez.sp;
            pf = bez.list[0];
        } else {
            pe = bez.list[0];
            let c = [bez.list[0], bez.list[1], bez.list[2], bez.list[3]];
            pf = crate::common::shape::bezier::bezier(&c, 0.1).1[0];
        }
    } else {
        let bez = spl.list.last().expect("non-empty");
        let n = bez.list.len();
        if bez.eflag != 0 {
            pe = bez.ep;
            pf = bez.list[n - 1];
        } else {
            pe = bez.list[n - 1];
            let c = [bez.list[n - 4], bez.list[n - 3], bez.list[n - 2], bez.list[n - 1]];
            pf = crate::common::shape::bezier::bezier(&c, 0.9).1[0];
        }
    }
    let angle_f64 = late_double_edge(g, e, "labelangle", -25.0, -180.0);
    // C splines.c:1363 — the angle is measured from the spline anchor `pe`,
    // not from the origin: `atan2(pf.y - pe.y, pf.x - pe.x) + RADIANS(...)`.
    let angle = (pf.1 - pe.1).atan2(pf.0 - pe.0) + angle_f64.to_radians();
    let dist = 10.0 * late_double_edge(g, e, "labeldistance", 1.0, 0.0);
    let l = if head_p {
        st.edge[e].head_label.as_mut().expect("ED_head_label")
    } else {
        st.edge[e].tail_label.as_mut().expect("ED_tail_label")
    };
    l.pos = (pe.0 + dist * angle.cos(), pe.1 + dist * angle.sin());
    l.set = true;
    let _ = ctx;
    true
}

/// `late_double(e, attr, dflt, min)` (utils.c:56-70), the edge reader
/// [`crate::layout::dot::dotinit`] owns privately; this is the same shape.
fn late_double_edge(g: &Graph, e: usize, name: &str, dflt: f64, min: f64) -> f64 {
    if g.attr_def(&[], AttrCat::Edge, name).is_none() {
        return dflt;
    }
    match g.edges[e].attrs.get(name) {
        Some(raw) if !raw.is_empty() => match crate::common::strconv::c_strtod(raw) {
            Some((v, _)) if v < min => min,
            Some((v, _)) => v,
            None => dflt,
        },
        _ => dflt,
    }
}
