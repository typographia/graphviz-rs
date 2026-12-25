//! The shared post-layout arithmetic of `lib/common/postproc.c` +
use crate::cgraph::model::Bezier;
use crate::common::xlabel::{Obj, XLabel};
pub(crate) type Pt = (f64, f64);
pub(crate) const MILLIPOINT: f64 = 0.001;
pub const BOTTOM_IX: usize = 0;
pub const RIGHT_IX: usize = 1;
pub const TOP_IX: usize = 2;
pub const LEFT_IX: usize = 3;
pub fn map_point(p: Pt, rankdir: i32, offset: Pt) -> Pt {
    let p = crate::common::shape::ccwrotatepf(p, 90 * rankdir);
    (p.0 - offset.0, p.1 - offset.1)
}
/// Rotate and translate every point of a routed spline, including its
/// endpoint arrow flags.
pub fn translate_bezier_list(list: &mut [Bezier], rankdir: i32, offset: Pt) {
    for bez in list.iter_mut() {
        for p in bez.list.iter_mut() {
            *p = map_point(*p, rankdir, offset);
        }
        if bez.sflag != 0 {
            bez.sp = map_point(bez.sp, rankdir, offset);
        }
        if bez.eflag != 0 {
            bez.ep = map_point(bez.ep, rankdir, offset);
        }
    }
}

pub fn add_label_bb(bb: (Pt, Pt), pos: Pt, dimen: Pt, flipxy: bool) -> (Pt, Pt) {
    let mut bb = bb;
    let (width, height) = if flipxy { (dimen.1, dimen.0) } else { dimen };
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
pub fn adjust_bb(bb: &mut (Pt, Pt), objp: &Obj) {
    bb.0.0 = bb.0.0.min(objp.pos.0);
    bb.0.1 = bb.0.1.min(objp.pos.1);
    let ur = (objp.pos.0 + objp.sz.0, objp.pos.1 + objp.sz.1);
    bb.1.0 = bb.1.0.max(ur.0);
    bb.1.1 = bb.1.1.max(ur.1);
}
pub fn add_label_obj(
    lp_pos: Pt,
    lp_dimen: Pt,
    objp: &mut Obj,
    mut bb: (Pt, Pt),
    flip: bool,
) -> (Pt, Pt) {
    objp.sz = if flip {
        (lp_dimen.1, lp_dimen.0)
    } else {
        lp_dimen
    };
    objp.pos = (lp_pos.0 - objp.sz.0 / 2.0, lp_pos.1 - objp.sz.1 / 2.0);
    adjust_bb(&mut bb, objp);
    bb
}
pub fn add_x_label(
    lp_dimen: Pt,
    objs: &mut Vec<Obj>,
    lbls: &mut Vec<XLabel>,
    init_obj: bool,
    pos: Pt,
    flip: bool,
) {
    if init_obj {
        objs.push(Obj {
            pos,
            sz: (0.0, 0.0),
            lbl: Some(lbls.len()),
        });
    }
    let sz = if flip {
        (lp_dimen.1, lp_dimen.0)
    } else {
        lp_dimen
    };
    lbls.push(XLabel {
        pos,
        sz,
        set: false,
    });
    let li = lbls.len() - 1;
    if let Some(o) = objs.last_mut() {
        o.lbl = Some(li);
    }
}
/// Expand the root drawing bounds to hold a still-unset graph/cluster label.
///
/// This is the shared post-layout arithmetic of `dotneato_postprocess`: the
/// caller supplies whether the rank direction flips the drawing and the
/// numeric `rankdir` token.
pub fn grow_root_bb_for_label(
    bb: (Pt, Pt),
    dimen: Pt,
    pos_flag: u8,
    flip: bool,
    rankdir: u8,
) -> (Pt, Pt) {
    let mut bb = bb;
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
    bb
}

/// Translation offset that moves a finished drawing to the page origin for
/// `rankdir` (0=TB, 1=LR, 2=BT, 3=RL).
pub fn root_label_offset(bb: (Pt, Pt), rankdir: u8) -> Pt {
    match rankdir {
        0 => bb.0,
        1 => (-bb.1.1, bb.0.0),
        2 => (bb.0.0, -bb.1.1),
        3 => (bb.0.1, bb.0.0),
        _ => unreachable!("rankdir is two bits"),
    }
}

/// Rotate and translate a bounding box using translated corner points.
pub fn translate_bbox(bb: (Pt, Pt), rankdir: i32, offset: Pt) -> (Pt, Pt) {
    if rankdir == 1 || rankdir == 2 {
        (
            map_point((bb.0.0, bb.1.1), rankdir, offset),
            map_point((bb.1.0, bb.0.1), rankdir, offset),
        )
    } else {
        (
            map_point(bb.0, rankdir, offset),
            map_point(bb.1, rankdir, offset),
        )
    }
}

/// Resolve the exclusion-label placement once both drivers have collected
/// their objects.  The drivers still own state-specific slot writeback.
pub fn place_xlabels(
    objs: &mut Vec<Obj>,
    lbls: &mut Vec<XLabel>,
    placer_bb: (Pt, Pt),
    force: bool,
) -> Result<(), String> {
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
    let candidate_order = crate::common::xlabel::hilbert_candidate_order(&items, placer_bb)
        .map_err(|e| e.to_string())?;
    crate::common::xlabel::place_labels(objs, lbls, &candidate_order, force);
    Ok(())
}

pub fn grow_bb_for_root_label(bb: (Pt, Pt), dimen: Pt, pos_flag: u8) -> (Pt, Pt) {
    let (mut ll, mut ur) = bb;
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
pub fn place_root_label_pos(pos_flag: u8, bb: (Pt, Pt), d: Pt) -> Pt {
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
pub fn place_flip_graph_label_pos(
    pos_flag: u8,
    bb: (Pt, Pt),
    border_right: Pt,
    border_left: Pt,
) -> Pt {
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
pub fn center_pt(xl: &XLabel) -> Pt {
    (xl.pos.0 + xl.sz.0 / 2.0, xl.pos.1 + xl.sz.1 / 2.0)
}
pub fn approx_eqpt(p: Pt, q: Pt, eps: f64) -> bool {
    ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt() <= eps
}
pub fn mid_pointf(p: Pt, q: Pt) -> Pt {
    ((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0)
}
pub(crate) fn dist2(p: Pt, q: Pt) -> f64 {
    (p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)
}
pub fn end_points(spl: &[Bezier]) -> (Pt, Pt) {
    let first = spl.first().expect("non-empty ED_spl");
    let p = if first.sflag != 0 {
        first.sp
    } else {
        first.list[0]
    };
    let last = spl.last().expect("non-empty ED_spl");
    let q = if last.eflag != 0 {
        last.ep
    } else {
        last.list[last.list.len() - 1]
    };
    (p, q)
}
pub fn edge_tailpoint(spl: &[Bezier]) -> Pt {
    let Some(bez) = spl.first() else {
        return (0.0, 0.0);
    };
    if bez.sflag != 0 { bez.sp } else { bez.list[0] }
}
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
pub fn edge_midpoint(et: u16, spl: &[Bezier]) -> Pt {
    let (p, q) = end_points(spl);
    if approx_eqpt(p, q, MILLIPOINT) {
        return p;
    }
    if et == crate::common::spline::EDGETYPE_SPLINE || et == crate::common::spline::EDGETYPE_CURVED
    {
        let d = mid_pointf(p, q);
        dotneato_closest(spl, d)
    } else {
        polyline_midpoint(spl)
    }
}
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
    crate::common::c_unreachable("splines.c", 1277)
}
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_bb_and_offset_helpers_preserve_rankdir_geometry() {
        let bb = ((10.0, 20.0), (30.0, 40.0));
        let grown = grow_root_bb_for_label(bb, (4.0, 2.0), 0, false, 0);
        assert_eq!(grown, ((10.0, 18.0), (30.0, 40.0)));
        assert_eq!(root_label_offset(bb, 0), (10.0, 20.0));
        assert_eq!(root_label_offset(bb, 1), (-40.0, 10.0));
        assert_eq!(
            translate_bbox(bb, 0, (10.0, 20.0)),
            ((0.0, 0.0), (20.0, 20.0))
        );
        assert_eq!(
            translate_bbox(bb, 1, (-40.0, 10.0)),
            ((0.0, 0.0), (20.0, 20.0))
        );
    }

    #[test]
    fn place_xlabels_reports_empty_candidates_cleanly() {
        let mut objs = vec![Obj {
            pos: (0.0, 0.0),
            sz: (10.0, 10.0),
            lbl: None,
        }];
        let mut lbls = Vec::new();
        let bb = ((0.0, 0.0), (20.0, 20.0));
        assert!(place_xlabels(&mut objs, &mut lbls, bb, true).is_ok());
    }
}
