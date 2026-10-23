//! The shared post-layout arithmetic of `lib/common/postproc.c` +
//! `utils.c`/`splines.c` — the once-rule copy (design §5 item 4): dot's
//! flavor (`layout::dot::postproc`) and the neato family's
//! ([`crate::layout::neato::postproc`]) both consume these, so an arithmetic
//! fix lands once.  Everything here is pure geometry over primitives and the
//! model `Bezier`/[`crate::common::xlabel`] types; the state-plumbing halves
//! (which graph record, which sink) stay with the flavors.
//!
//! # Not here
//!
//! * `addXLabels`' driver loop — its object order is engine state (the
//!   per-node out-edge walk); the flavors own it and call [`place_labels`]'
//!   solver (`common::xlabel`, the P22 single copy) over [`Obj`]/[`XLabel`].
//! * The `Verbose` traces (`printData`, postproc.c:217-240) — the T2-R1
//!   documented-unported channel.

use crate::cgraph::model::Bezier;
use crate::common::xlabel::{Obj, XLabel};

pub(crate) type Pt = (f64, f64);

/// geom.h:74.
pub(crate) const MILLIPOINT: f64 = 0.001;

/// const.h:111-114 — `GD_border(g)`'s indices.
pub const BOTTOM_IX: usize = 0;
pub const RIGHT_IX: usize = 1;
pub const TOP_IX: usize = 2;
pub const LEFT_IX: usize = 3;

/// `map_point` (postproc.c:90-96) — the rankdir rotation then the offset.
pub fn map_point(p: Pt, rankdir: i32, offset: Pt) -> Pt {
    let p = crate::common::shape::ccwrotatepf(p, 90 * rankdir);
    (p.0 - offset.0, p.1 - offset.1)
}

/// `addLabelBB` (utils.c:569-597): grow `bb` by the label's pos/dimen pair
/// (swapped when the drawing is flipped).
pub fn add_label_bb(bb: (Pt, Pt), pos: Pt, dimen: Pt, flipxy: bool) -> (Pt, Pt) {
    let mut bb = bb;
    let (width, height) = if flipxy {
        (dimen.1, dimen.0)
    } else {
        dimen
    };
    let min = pos.0 - width / 2.0;
    let max = pos.0 + width / 2.0;
    if min < bb.0.0 {
        bb.0.0 = min;
    }
    if max > bb.1.0 {
        bb.1.0 = max;
    }
    let min = pos.1 - height / 2.0;
    let max = pos.1 + height / 2.0;
    if min < bb.0.1 {
        bb.0.1 = min;
    }
    if max > bb.1.1 {
        bb.1.1 = max;
    }
    bb
}

/// `adjustBB` (postproc.c:282-296).
pub fn adjust_bb(bb: &mut (Pt, Pt), objp: &Obj) {
    bb.0.0 = bb.0.0.min(objp.pos.0);
    bb.0.1 = bb.0.1.min(objp.pos.1);
    let ur = (objp.pos.0 + objp.sz.0, objp.pos.1 + objp.sz.1);
    bb.1.0 = bb.1.0.max(ur.0);
    bb.1.1 = bb.1.1.max(ur.1);
}

/// `addLabelObj` (postproc.c:327-343) — the object of a set label; returns
/// the adjusted box.
pub fn add_label_obj(lp_pos: Pt, lp_dimen: Pt, objp: &mut Obj, mut bb: (Pt, Pt), flip: bool) -> (Pt, Pt) {
    objp.sz = if flip {
        (lp_dimen.1, lp_dimen.0)
    } else {
        lp_dimen
    };
    objp.pos = (lp_pos.0 - objp.sz.0 / 2.0, lp_pos.1 - objp.sz.1 / 2.0);
    adjust_bb(&mut bb, objp);
    bb
}

/// `addXLabel` (postproc.c:302-319) — the unset-label slot: push the object
/// when `init_obj` (C's `*objp = (object_t){.pos = pos}`), hang the new
/// `xlabel_t` (dimen swapped under Flip) off it.
pub fn add_x_label(
    lp_dimen: Pt,
    objs: &mut Vec<Obj>,
    lbls: &mut Vec<XLabel>,
    init_obj: bool,
    pos: Pt,
    flip: bool,
) {
    if init_obj {
        objs.push(Obj { pos, sz: (0.0, 0.0), lbl: Some(lbls.len()) });
    }
    let sz = if flip { (lp_dimen.1, lp_dimen.0) } else { lp_dimen };
    lbls.push(XLabel { pos, sz, set: false });
    let li = lbls.len() - 1;
    if let Some(o) = objs.last_mut() {
        o.lbl = Some(li);
    }
}

/// `gv_postprocess`'s root-label box growth (postproc.c:617-660) for the
/// non-flipped TB case — the only one the neato family reaches (`GD_flip`
/// is 0, `Rankdir` is TB).  `dimen` is the PAD'd label size.
pub fn grow_bb_for_root_label(bb: (Pt, Pt), dimen: Pt, pos_flag: u8) -> (Pt, Pt) {
    let (mut ll, mut ur) = bb;
    // LABEL_AT_TOP
    if pos_flag & 1 != 0 {
        ur.1 += dimen.1;
    } else {
        ll.1 -= dimen.1;
    }
    if dimen.0 > ur.0 - ll.0 {
        let diff = (dimen.0 - (ur.0 - ll.0)) / 2.0;
        ll.0 -= diff;
        ur.0 += diff;
    }
    (ll, ur)
}

/// `place_graph_label`'s position math (postproc.c:734-759) for a CLUSTER:
/// the label sits inside its own box against the `labelloc` edge, offset by
/// half the PADDED `dimen` (`GD_border[TOP_IX/BOTTOM_IX]` was set to
/// `PAD(label dimen)` by `do_graph_label`, input.c:876-881).  Unlike the
/// root label the box is not grown — C assumes the label already fits.
pub fn place_cluster_label_pos(pos_flag: u8, bb: (Pt, Pt), d: Pt) -> Pt {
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
    p
}

/// `place_root_label`'s position math (postproc.c:184-196) — the label point
/// inside the grown `GD_bb`; the caller writes `pos`/`set = true`.
pub fn place_root_label_pos(pos_flag: u8, bb: (Pt, Pt), d: Pt) -> Pt {
    let mut p: Pt;
    // LABEL_AT_RIGHT / LABEL_AT_LEFT
    if pos_flag & 4 != 0 {
        p = (bb.1.0 - d.0 / 2.0, 0.0);
    } else if pos_flag & 2 != 0 {
        p = (bb.0.0 + d.0 / 2.0, 0.0);
    } else {
        p = ((bb.0.0 + bb.1.0) / 2.0, 0.0);
    }
    // LABEL_AT_TOP
    if pos_flag & 1 != 0 {
        p.1 = bb.1.1 - d.1 / 2.0;
    } else {
        p.1 = bb.0.1 + d.1 / 2.0;
    }
    p
}

/// `place_graph_label`'s position math, NON-flip (postproc.c:734-757): the
/// cluster label point from the TOP/BOTTOM border allowance.
pub fn place_graph_label_pos(pos_flag: u8, bb: (Pt, Pt), border_top: Pt, border_bottom: Pt) -> Pt {
    let d = if pos_flag & 1 != 0 {
        border_top
    } else {
        border_bottom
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
    p
}

/// `place_flip_graph_label`'s position math (postproc.c:699-722) — the
/// flipped frame, where the allowance lives on the LEFT/RIGHT axis.
pub fn place_flip_graph_label_pos(pos_flag: u8, bb: (Pt, Pt), border_right: Pt, border_left: Pt) -> Pt {
    let d = if pos_flag & 1 != 0 {
        border_right
    } else {
        border_left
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
    p
}

/// `centerPt` (postproc.c:206-215) — the placed xlabel slot's CENTER (the
/// solver works in lower-left corners; the label record wants the center).
pub fn center_pt(xl: &XLabel) -> Pt {
    (xl.pos.0 + xl.sz.0 / 2.0, xl.pos.1 + xl.sz.1 / 2.0)
}

// ---------------------------------------------------------- spline points

/// C `APPROXEQPT` (geom.h).
pub fn approx_eqpt(p: Pt, q: Pt, eps: f64) -> bool {
    ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt() <= eps
}

/// C `mid_pointf` (geom.h).
pub fn mid_pointf(p: Pt, q: Pt) -> Pt {
    ((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0)
}

pub(crate) fn dist2(p: Pt, q: Pt) -> f64 {
    (p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)
}

/// `endPoints` (splines.c:1223-1241).
pub fn end_points(spl: &[Bezier]) -> (Pt, Pt) {
    let first = spl.first().expect("non-empty ED_spl");
    let p = if first.sflag != 0 { first.sp } else { first.list[0] };
    let last = spl.last().expect("non-empty ED_spl");
    let q = if last.eflag != 0 {
        last.ep
    } else {
        last.list[last.list.len() - 1]
    };
    (p, q)
}

/// `edgeTailpoint` (postproc.c:242-257).
pub fn edge_tailpoint(spl: &[Bezier]) -> Pt {
    let Some(bez) = spl.first() else {
        return (0.0, 0.0);
    };
    if bez.sflag != 0 {
        bez.sp
    } else {
        bez.list[0]
    }
}

/// `edgeHeadpoint` (postproc.c:260-275).
pub fn edge_headpoint(spl: &[Bezier]) -> Pt {
    let Some(bez) = spl.last() else {
        return (0.0, 0.0);
    };
    if bez.eflag != 0 {
        bez.ep
    } else {
        bez.list[bez.list.len() - 1]
    }
}

/// `edgeMidpoint` (splines.c:1282-1299): the degenerate case keeps the
/// endpoint; the spline modes use [`dotneato_closest`] toward the midpoint
/// of the endpoints; the line modes use [`polyline_midpoint`].  `et` is the
/// `EDGE_TYPE(g)` mask (`EDGETYPE_*`, the dot state module's constants).
pub fn edge_midpoint(et: u16, spl: &[Bezier]) -> Pt {
    let (p, q) = end_points(spl);
    if approx_eqpt(p, q, MILLIPOINT) {
        return p;
    }
    if et == crate::common::spline::EDGETYPE_SPLINE || et == crate::common::spline::EDGETYPE_CURVED {
        let d = mid_pointf(p, q);
        dotneato_closest(spl, d)
    } else {
        polyline_midpoint(spl)
    }
}

/// `polylineMidpoint` (splines.c:1246-1280) — the half-arc-length point of
/// the control polygon.
pub fn polyline_midpoint(spl: &[Bezier]) -> Pt {
    let mut dist = 0.0f64;
    for bz in spl {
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
    for bz in spl {
        let n = bz.list.len();
        let mut j = 0usize;
        let mut k = 3usize;
        while k < n {
            let pf = bz.list[j];
            let qf = bz.list[k];
            let d = ((pf.0 - qf.0).powi(2) + (pf.1 - qf.1).powi(2)).sqrt();
            if d >= dist {
                return (
                    (qf.0 * dist + pf.0 * (d - dist)) / d,
                    (qf.1 * dist + pf.1 * (d - dist)) / d,
                );
            }
            dist -= d;
            j += 3;
            k += 3;
        }
    }
    // splines.c:1277 - UNREACHABLE(): the reference prints and aborts
    crate::common::c_unreachable("splines.c", 1277)
}

/// `dotneato_closest` (utils.c:560-615) — the point on the spline closest to
/// `pt`, by a bisection on the best Bézier segment.
pub fn dotneato_closest(spl: &[Bezier], pt: Pt) -> Pt {
    let mut besti = usize::MAX;
    let mut bestj = usize::MAX;
    let mut bestdist2 = f64::MAX;
    for (i, bz) in spl.iter().enumerate() {
        for (j, b) in bz.list.iter().enumerate() {
            let d2 = dist2(*b, pt);
            if bestj == usize::MAX || d2 < bestdist2 {
                besti = i;
                bestj = j;
                bestdist2 = d2;
            }
        }
    }
    let bz = &spl[besti];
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
