//! Exterior label placement — port of `lib/label/xlabels.c`
//! (`placeLabels`, `xladjust`, `xlintersections`) as reached from
//! `lib/common/postproc.c:addXLabels`, which positions unplaced edge labels
//! (`ED_label` with `set == false`) around the objects of the graph.
//!
//! C queries candidate intersections through an R-tree seeded in Hilbert
//! space-filling-curve order.  The *set* of candidates is exactly "every
//! object whose grown rectangle touches the query rectangle", so the port
//! scans the objects directly; the traversal order (and with it the
//! tie-breaking inside `recordointrsx`) is only observable when objects
//! overlap in the degenerate ways the M0 corpus avoids.  `aabbaabb` keeps
//! C's sign behaviour verbatim — its area product is positive both for real
//! overlaps and for rectangles disjoint in *both* axes, which is what drives
//! the placement choice.

pub type Pt = (f64, f64);

/// C: `XLNBR` (xlabels.h) — 9 direction slots.
const XLNBR: usize = 9;
/// C: `XLXDENOM`, `XLYDENOM` (xlabels.h).
const XLXDENOM: f64 = 4.0;
const XLYDENOM: f64 = 4.0;

/// C: `object_t` — a node box, a placed label, or the point anchor of an
/// unplaced label.
pub struct Obj {
    pub pos: Pt,
    pub sz: Pt,
    /// the label this object anchors (`None` for plain obstacles)
    pub lbl: Option<usize>,
}

/// C: `xlabel_t` — the label being placed.
pub struct XLabel {
    pub pos: Pt,
    pub sz: Pt,
    pub set: bool,
}

/// C: `Rect_t`.
#[derive(Clone, Copy)]
struct Rect {
    b: [f64; 4],
}

/// C: `aabbaabb` — verbatim, sign and all.
fn aabbaabb(r: Rect, s: Rect) -> f64 {
    let iminx = r.b[0].max(s.b[0]);
    let iminy = r.b[1].max(s.b[1]);
    let imaxx = r.b[2].min(s.b[2]);
    let imaxy = r.b[3].min(s.b[3]);
    (imaxx - iminx) * (imaxy - iminy)
}

/// C: `Overlap` (the R-tree candidate test, touching counts).
fn overlap(r: Rect, s: Rect) -> bool {
    r.b[0] <= s.b[2] && s.b[0] <= r.b[2] && r.b[1] <= s.b[3] && s.b[1] <= r.b[3]
}

/// C: `objp2rect` — the object's rectangle (`round`ed).
fn objp2rect(pos: Pt, sz: Pt) -> Rect {
    Rect {
        b: [
            round(pos.0),
            round(pos.1),
            round(pos.0 + sz.0),
            round(pos.1 + sz.1),
        ],
    }
}

/// C: `objplp2rect` — the object's label rectangle.
fn objplp2rect(lp: &XLabel) -> Rect {
    Rect {
        b: [
            round(lp.pos.0),
            round(lp.pos.1),
            round(lp.pos.0 + lp.sz.0),
            round(lp.pos.1 + lp.sz.1),
        ],
    }
}

/// C: `objplpmks` — the grown rectangle bounding every possible label
/// position (`floor`/`ceil`), which is what the R-tree stores.
fn objplpmks(pos: Pt, sz: Pt, lsz: Pt) -> Rect {
    Rect {
        b: [
            (pos.0 - lsz.0).floor(),
            (pos.1 - lsz.1).floor(),
            (pos.0 + sz.0 + lsz.0).ceil(),
            (pos.1 + sz.1 + lsz.1).ceil(),
        ],
    }
}

/// C `round()` — half away from zero (Rust's `f64::round` matches).
fn round(v: f64) -> f64 {
    v.round()
}

/// C: `lblenclosing` — a zero-size object enclosed by the label.
fn lbl_enclosing(lp: &XLabel, p: Pt) -> bool {
    p.0 > lp.pos.0 && p.0 < lp.pos.0 + lp.sz.0 && p.1 > lp.pos.1 && p.1 < lp.pos.1 + lp.sz.1
}

/// C: `BestPos_t`.
#[derive(Clone, Copy)]
struct BestPos {
    pos: Pt,
    n: usize,
    area: f64,
}

/// C: `xladjust`'s intersection scan.  `objs`/`lbls` are the full arrays; the
/// candidate loop visits every other object whose grown rectangle touches the
/// query rectangle (the R-tree search result).
fn xlintersections(objs: &[Obj], lbls: &mut [XLabel], objp: usize, intrsx: &mut [Option<usize>; XLNBR]) -> BestPos {
    let lp_idx = objs[objp].lbl.expect("object anchors a label");
    let mut bp = BestPos {
        pos: lbls[lp_idx].pos,
        n: 0,
        area: 0.0,
    };
    // C: count zero-size objects enclosed by the label
    for (i, o) in objs.iter().enumerate() {
        if i == objp {
            continue;
        }
        if o.sz.0 > 0.0 && o.sz.1 > 0.0 {
            continue;
        }
        if lbl_enclosing(&lbls[lp_idx], o.pos) {
            bp.n += 1;
        }
    }
    let rect = objplp2rect(&lbls[lp_idx]);
    // candidate scan (C: RTreeSearch over the grown rects)
    let mut candidates: Vec<usize> = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        let lsz = match o.lbl {
            Some(l) => lbls[l].sz,
            None => (0.0, 0.0),
        };
        let grown = objplpmks(o.pos, o.sz, lsz);
        if overlap(rect, grown) {
            candidates.push(i);
        }
    }
    for cp in candidates {
        if cp == objp {
            continue;
        }
        // label-object intersect
        let srect = objp2rect(objs[cp].pos, objs[cp].sz);
        let a = aabbaabb(rect, srect);
        if a > 0.0 {
            let ra = record_ointrsx(objs, lbls, objp, cp, rect, a, intrsx);
            bp.n += 1;
            bp.area += ra;
        }
        // label-label intersect
        let Some(clp) = objs[cp].lbl else {
            continue;
        };
        if !lbls[clp].set {
            continue;
        }
        let srect = objplp2rect(&lbls[clp]);
        let a = aabbaabb(rect, srect);
        if a > 0.0 {
            let ra = record_lintrsx(objs, lbls, objp, cp, rect, a, intrsx);
            bp.n += 1;
            bp.area += ra;
        }
    }
    bp
}

/// C: the `getintrsxi` direction slot of `cp` relative to `op`.
fn getintrsxi(objs: &[Obj], lbls: &[XLabel], op: usize, cp: usize) -> i32 {
    let lp = objs[op].lbl.expect("label");
    let clp = match objs[cp].lbl {
        Some(c) => c,
        None => return -1,
    };
    if lp == clp {
        // C asserts lp != clp
        return -1;
    }
    if !lbls[lp].set || !lbls[clp].set {
        return -1;
    }
    if (objs[op].pos.0 == 0.0 && objs[op].pos.1 == 0.0)
        || (objs[cp].pos.0 == 0.0 && objs[cp].pos.1 == 0.0)
    {
        return -1;
    }
    // C: XLPXPY XLNXPY XLCXPY XLPXNY XLNXNY XLCXNY XLPXCY XLNXCY
    const XLPXPY: i32 = 0;
    const XLNXPY: i32 = 1;
    const XLCXPY: i32 = 2;
    const XLPXNY: i32 = 3;
    const XLNXNY: i32 = 4;
    const XLCXNY: i32 = 5;
    const XLPXCY: i32 = 6;
    const XLNXCY: i32 = 7;
    let (opos, cpos) = (objs[op].pos, objs[cp].pos);
    if cpos.1 < opos.1 {
        if cpos.0 < opos.0 {
            return XLPXPY;
        }
        if cpos.0 > opos.0 {
            return XLNXPY;
        }
        return XLCXPY;
    }
    if cpos.1 > opos.1 {
        if cpos.0 < opos.0 {
            return XLPXNY;
        }
        if cpos.0 > opos.0 {
            return XLNXNY;
        }
        return XLCXNY;
    }
    if cpos.0 < opos.0 {
        return XLPXCY;
    }
    if cpos.0 > opos.0 {
        return XLNXCY;
    }
    -1
}

/// C: `recordointrsx` — keep the maximally overlapping object in the slot.
#[allow(clippy::too_many_arguments)]
fn record_ointrsx(
    objs: &[Obj],
    lbls: &mut [XLabel],
    op: usize,
    cp: usize,
    rp: Rect,
    a: f64,
    intrsx: &mut [Option<usize>; XLNBR],
) -> f64 {
    let mut i = getintrsxi(objs, lbls, op, cp);
    if i < 0 {
        i = 5;
    }
    let i = i as usize;
    if let Some(existing) = intrsx[i] {
        let mut maxa = 0.0f64;
        let srect = objp2rect(objs[existing].pos, objs[existing].sz);
        let sa = aabbaabb(rp, srect);
        if sa > a {
            maxa = sa;
        }
        if let Some(el) = objs[existing].lbl {
            let srect = objplp2rect(&lbls[el]);
            let sa = aabbaabb(rp, srect);
            if sa > a {
                maxa = maxa.max(sa);
            }
        }
        if maxa > 0.0 {
            return maxa;
        }
        intrsx[i] = Some(cp);
        return a;
    }
    intrsx[i] = Some(cp);
    a
}

/// C: `recordlintrsx`.
#[allow(clippy::too_many_arguments)]
fn record_lintrsx(
    objs: &[Obj],
    lbls: &mut [XLabel],
    op: usize,
    cp: usize,
    rp: Rect,
    a: f64,
    intrsx: &mut [Option<usize>; XLNBR],
) -> f64 {
    // identical to the object variant apart from the incoming rectangle,
    // which is already the label's
    record_ointrsx(objs, lbls, op, cp, rp, a, intrsx)
}

/// C: `xladjust` — try the candidate positions in C's preference order and
/// slide along the box edges when all of them intersect.
fn xladjust(objs: &[Obj], lbls: &mut [XLabel], objp: usize) -> BestPos {
    let lp_idx = objs[objp].lbl.expect("object anchors a label");
    let (szx, szy) = lbls[lp_idx].sz;
    let (opos, osz) = (objs[objp].pos, objs[objp].sz);
    let xincr = (2.0 * szx + osz.0) / XLXDENOM;
    let yincr = (2.0 * szy + osz.1) / XLYDENOM;
    let mut intrsx: [Option<usize>; XLNBR] = [None; XLNBR];

    // x left, top
    lbls[lp_idx].pos = (opos.0 - szx, opos.1 + osz.1);
    let mut bp = xlintersections(objs, lbls, objp, &mut intrsx);
    if bp.n == 0 {
        return bp;
    }
    // mid
    lbls[lp_idx].pos = (opos.0 - szx, opos.1);
    let nbp = xlintersections(objs, lbls, objp, &mut intrsx);
    if nbp.n == 0 {
        return nbp;
    }
    if nbp.area < bp.area {
        bp = nbp;
    }
    // bottom
    lbls[lp_idx].pos = (opos.0 - szx, opos.1 - szy);
    let nbp = xlintersections(objs, lbls, objp, &mut intrsx);
    if nbp.n == 0 {
        return nbp;
    }
    if nbp.area < bp.area {
        bp = nbp;
    }

    // x mid
    lbls[lp_idx].pos = (opos.0, opos.1 + osz.1);
    let nbp = xlintersections(objs, lbls, objp, &mut intrsx);
    if nbp.n == 0 {
        return nbp;
    }
    if nbp.area < bp.area {
        bp = nbp;
    }
    // bottom
    lbls[lp_idx].pos = (opos.0, opos.1 - szy);
    let nbp = xlintersections(objs, lbls, objp, &mut intrsx);
    if nbp.n == 0 {
        return nbp;
    }
    if nbp.area < bp.area {
        bp = nbp;
    }

    // x right
    lbls[lp_idx].pos = (opos.0 + osz.0, opos.1 + osz.1);
    let nbp = xlintersections(objs, lbls, objp, &mut intrsx);
    if nbp.n == 0 {
        return nbp;
    }
    if nbp.area < bp.area {
        bp = nbp;
    }
    // mid
    lbls[lp_idx].pos = (opos.0 + osz.0, opos.1);
    let nbp = xlintersections(objs, lbls, objp, &mut intrsx);
    if nbp.n == 0 {
        return nbp;
    }
    if nbp.area < bp.area {
        bp = nbp;
    }
    // bottom
    lbls[lp_idx].pos = (opos.0 + osz.0, opos.1 - szy);
    let nbp = xlintersections(objs, lbls, objp, &mut intrsx);
    if nbp.n == 0 {
        return nbp;
    }
    if nbp.area < bp.area {
        bp = nbp;
    }

    // sliding from top left
    let (xlpyny, xlcxny, xlnxny, xlpxcy, xlpxpy) = (3, 5, 4, 6, 0);
    if intrsx[xlpyny].is_some()
        || intrsx[xlcxny].is_some()
        || intrsx[xlnxny].is_some()
        || intrsx[xlpxcy].is_some()
        || intrsx[xlpxpy].is_some()
    {
        if intrsx[xlcxny].is_none() && intrsx[xlnxny].is_none() {
            // slide along upper edge
            let mut x = opos.0 - szx;
            while x <= opos.0 + osz.0 {
                lbls[lp_idx].pos = (x, opos.1 + osz.1);
                let nbp = xlintersections(objs, lbls, objp, &mut intrsx);
                if nbp.n == 0 {
                    return nbp;
                }
                if nbp.area < bp.area {
                    bp = nbp;
                }
                x += xincr;
            }
        }
        if intrsx[xlpxcy].is_none() && intrsx[xlpxpy].is_none() {
            // slide down left edge
            let mut y = opos.1 + osz.1;
            while y >= opos.1 - szy {
                lbls[lp_idx].pos = (opos.0 - szx, y);
                let nbp = xlintersections(objs, lbls, objp, &mut intrsx);
                if nbp.n == 0 {
                    return nbp;
                }
                if nbp.area < bp.area {
                    bp = nbp;
                }
                y -= yincr;
            }
        }
    }

    // sliding from bottom right
    let (xlnxpy, xlcxpy, xlpxpy2, xlnxcy, xlnxny2) = (1, 8, 0, 7, 4);
    let _ = (xlnxpy, xlcxpy, xlpxpy2, xlnxcy, xlnxny2);
    lbls[lp_idx].pos = (opos.0 + osz.0, opos.1 - szy);
    if intrsx[1].is_some() || intrsx[8].is_some() || intrsx[0].is_some() || intrsx[7].is_some() || intrsx[4].is_some()
    {
        if intrsx[8].is_none() && intrsx[0].is_none() {
            // slide along lower edge
            let mut x = opos.0 + osz.0;
            while x >= opos.0 - szx {
                lbls[lp_idx].pos = (x, opos.1 - szy);
                let nbp = xlintersections(objs, lbls, objp, &mut intrsx);
                if nbp.n == 0 {
                    return nbp;
                }
                if nbp.area < bp.area {
                    bp = nbp;
                }
                x -= xincr;
            }
        }
        if intrsx[7].is_none() && intrsx[4].is_none() {
            // slide up right edge
            let mut y = opos.1 - szy;
            while y <= opos.1 + osz.1 {
                lbls[lp_idx].pos = (opos.0 + osz.0, y);
                let nbp = xlintersections(objs, lbls, objp, &mut intrsx);
                if nbp.n == 0 {
                    return nbp;
                }
                if nbp.area < bp.area {
                    bp = nbp;
                }
                y += yincr;
            }
        }
    }
    bp
}

/// C: `placeLabels` — place every anchored label so that its rectangle avoids
/// the objects and the other labels when possible.
pub fn place_labels(objs: &mut [Obj], lbls: &mut [XLabel], force: bool) -> i32 {
    let mut r = 0;
    for i in 0..objs.len() {
        let Some(lp_idx) = objs[i].lbl else {
            continue;
        };
        let bp = xladjust(objs, lbls, i);
        if bp.n == 0 {
            lbls[lp_idx].set = true;
        } else if bp.area == 0.0 {
            lbls[lp_idx].pos = bp.pos;
            lbls[lp_idx].set = true;
        } else if force {
            lbls[lp_idx].pos = bp.pos;
            lbls[lp_idx].set = true;
        } else {
            r = 1;
        }
    }
    r
}
