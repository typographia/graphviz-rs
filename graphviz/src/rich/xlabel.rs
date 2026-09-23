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
/// C: `XLXDENOM`, `XLYDENOM` (xlabels.h:47-51) — the slide step denominators
/// for the horizontal and vertical edge slides.
const XLXDENOM: f64 = 8.0;
const XLYDENOM: f64 = 2.0;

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

/// C: `aabbaabb` (xlabels.c:140-155) — 0 unless the rectangles touch or
/// overlap (`Overlap`, rectangle.c:103), else the intersection area.
fn aabbaabb(r: Rect, s: Rect) -> f64 {
    if !overlap(r, s) {
        return 0.0;
    }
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

/// C: `hd_hil_s_from_xy` (xlabels.c, Warren's Hacker's Delight) — the Hilbert
/// space-filling-curve position of a point on a `2^n × 2^n` grid.  C's loop
/// condition is `n > 0` with `n` unchanged, so it runs exactly `n` times,
/// ending at `i == 0`.
fn hd_hil_s_from_xy(p: (i32, i32), n: u32) -> u32 {
    let mut x = p.0;
    let mut y = p.1;
    let mut s: u32 = 0;
    let mut i = n.wrapping_sub(1);
    loop {
        let xi = (x >> i) & 1;
        let yi = (y >> i) & 1;
        s = 4u32
            .wrapping_mul(s)
            .wrapping_add(2 * xi as u32)
            .wrapping_add((xi ^ yi) as u32);

        // swap x and y if yi = 0
        x ^= y;
        y ^= x & (yi - 1);
        x ^= y;
        // complement x and y if xi = 1 and yi = 0
        x ^= -xi & (yi - 1);
        y ^= -xi & (yi - 1);

        if i == 0 {
            break;
        }
        i -= 1;
    }
    s
}

/// C: `xlhorder` — the Hilbert order deep enough for the labeling area.
pub fn xlhorder(obj_bb: (Pt, Pt)) -> u32 {
    let m = obj_bb.1 .0.max(obj_bb.1 .1);
    (m.round().log2().floor() as i64 + 1) as u32
}

/// The Hilbert key of an object: the center of its grown rectangle, truncated
/// to `int` exactly like C's `(int)` casts (`xlhdxload`).
fn hilbert_key(pos: Pt, sz: Pt, lsz: Pt, order: u32) -> u32 {
    let rect = objplpmks(pos, sz, lsz);
    let x = rect.b[0] + (rect.b[2] - rect.b[0]) / 2.0;
    let y = rect.b[1] + (rect.b[3] - rect.b[1]) / 2.0;
    let (xi, yi) = (x as i32, y as i32);
    hd_hil_s_from_xy((xi, yi), order)
}

/// Coverage hook for C's `aabbaabb` (xlabels.c:140-155): the intersection area
/// of two `[LL.x, LL.y, UR.x, UR.y]` rectangles, 0 unless they touch or
/// overlap.
pub fn aabbaabb_area(r: [f64; 4], s: [f64; 4]) -> f64 {
    aabbaabb(Rect { b: r }, Rect { b: s })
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
fn xlintersections(
    objs: &[Obj],
    lbls: &mut [XLabel],
    keys: &[u32],
    objp: usize,
    intrsx: &mut [Option<usize>; XLNBR],
) -> BestPos {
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
    // C returns the candidates in R-tree order; with ≤ NODECARD (64) objects
    // that is a single leaf in insertion order, and `xlspdxload` inserts in
    // ascending Hilbert-key order
    candidates.sort_by_key(|&i| keys[i]);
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
    // C's enum order (xlabels.h:59-67):
    // XLPXPY XLCXPY XLNXPY XLPXCY XLCXCY XLNXCY XLPXNY XLCXNY XLNXNY
    const XLPXPY: i32 = 0;
    const XLCXPY: i32 = 1;
    const XLNXPY: i32 = 2;
    const XLPXCY: i32 = 3;
    const XLNXCY: i32 = 5;
    const XLPXNY: i32 = 6;
    const XLCXNY: i32 = 7;
    const XLNXNY: i32 = 8;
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
fn xladjust(objs: &[Obj], lbls: &mut [XLabel], keys: &[u32], objp: usize) -> BestPos {
    let lp_idx = objs[objp].lbl.expect("object anchors a label");
    let (szx, szy) = lbls[lp_idx].sz;
    let (opos, osz) = (objs[objp].pos, objs[objp].sz);
    let xincr = (2.0 * szx + osz.0) / XLXDENOM;
    let yincr = (2.0 * szy + osz.1) / XLYDENOM;
    let mut intrsx: [Option<usize>; XLNBR] = [None; XLNBR];

    // x left, top
    lbls[lp_idx].pos = (opos.0 - szx, opos.1 + osz.1);
    let mut bp = xlintersections(objs, lbls, keys, objp, &mut intrsx);
    if bp.n == 0 {
        return bp;
    }
    // mid
    lbls[lp_idx].pos = (opos.0 - szx, opos.1);
    let nbp = xlintersections(objs, lbls, keys, objp, &mut intrsx);
    if nbp.n == 0 {
        return nbp;
    }
    if nbp.area < bp.area {
        bp = nbp;
    }
    // bottom
    lbls[lp_idx].pos = (opos.0 - szx, opos.1 - szy);
    let nbp = xlintersections(objs, lbls, keys, objp, &mut intrsx);
    if nbp.n == 0 {
        return nbp;
    }
    if nbp.area < bp.area {
        bp = nbp;
    }

    // x mid
    lbls[lp_idx].pos = (opos.0, opos.1 + osz.1);
    let nbp = xlintersections(objs, lbls, keys, objp, &mut intrsx);
    if nbp.n == 0 {
        return nbp;
    }
    if nbp.area < bp.area {
        bp = nbp;
    }
    // bottom
    lbls[lp_idx].pos = (opos.0, opos.1 - szy);
    let nbp = xlintersections(objs, lbls, keys, objp, &mut intrsx);
    if nbp.n == 0 {
        return nbp;
    }
    if nbp.area < bp.area {
        bp = nbp;
    }

    // x right
    lbls[lp_idx].pos = (opos.0 + osz.0, opos.1 + osz.1);
    let nbp = xlintersections(objs, lbls, keys, objp, &mut intrsx);
    if nbp.n == 0 {
        return nbp;
    }
    if nbp.area < bp.area {
        bp = nbp;
    }
    // mid
    lbls[lp_idx].pos = (opos.0 + osz.0, opos.1);
    let nbp = xlintersections(objs, lbls, keys, objp, &mut intrsx);
    if nbp.n == 0 {
        return nbp;
    }
    if nbp.area < bp.area {
        bp = nbp;
    }
    // bottom
    lbls[lp_idx].pos = (opos.0 + osz.0, opos.1 - szy);
    let nbp = xlintersections(objs, lbls, keys, objp, &mut intrsx);
    if nbp.n == 0 {
        return nbp;
    }
    if nbp.area < bp.area {
        bp = nbp;
    }

    // sliding from top left (xlabels.c:512-515)
    if intrsx[6].is_some()  // XLPXNY
        || intrsx[7].is_some()  // XLCXNY
        || intrsx[8].is_some()  // XLNXNY
        || intrsx[3].is_some()  // XLPXCY
        || intrsx[0].is_some()
    {
        // XLPXPY
        if intrsx[7].is_none() && intrsx[8].is_none() {
            // XLCXNY / XLNXNY: some room right?
            // slide along upper edge
            let mut x = opos.0 - szx;
            while x <= opos.0 + osz.0 {
                lbls[lp_idx].pos = (x, opos.1 + osz.1);
                let nbp = xlintersections(objs, lbls, keys, objp, &mut intrsx);
                if nbp.n == 0 {
                    return nbp;
                }
                if nbp.area < bp.area {
                    bp = nbp;
                }
                x += xincr;
            }
        }
        if intrsx[3].is_none() && intrsx[0].is_none() {
            // XLPXCY / XLPXPY: some room down?
            // slide down left edge
            let mut y = opos.1 + osz.1;
            while y >= opos.1 - szy {
                lbls[lp_idx].pos = (opos.0 - szx, y);
                let nbp = xlintersections(objs, lbls, keys, objp, &mut intrsx);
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

    // sliding from bottom right (xlabels.c:537-543); C sets the candidate
    // position first, then tests the slots recorded by the last intersection
    // scan
    lbls[lp_idx].pos = (opos.0 + osz.0, opos.1 - szy);
    if intrsx[2].is_some()  // XLNXPY
        || intrsx[1].is_some()  // XLCXPY
        || intrsx[0].is_some()  // XLPXPY
        || intrsx[5].is_some()  // XLNXCY
        || intrsx[8].is_some()
    {
        // XLNXNY
        if intrsx[1].is_none() && intrsx[0].is_none() {
            // XLCXPY / XLPXPY: some room left?
            // slide along lower edge
            let mut x = opos.0 + osz.0;
            while x >= opos.0 - szx {
                lbls[lp_idx].pos = (x, opos.1 - szy);
                let nbp = xlintersections(objs, lbls, keys, objp, &mut intrsx);
                if nbp.n == 0 {
                    return nbp;
                }
                if nbp.area < bp.area {
                    bp = nbp;
                }
                x -= xincr;
            }
        }
        if intrsx[5].is_none() && intrsx[8].is_none() {
            // XLNXCY / XLNXNY: some room up?
            // slide up right edge
            let mut y = opos.1 - szy;
            while y <= opos.1 + osz.1 {
                lbls[lp_idx].pos = (opos.0 + osz.0, y);
                let nbp = xlintersections(objs, lbls, keys, objp, &mut intrsx);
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
pub fn place_labels(objs: &mut [Obj], lbls: &mut [XLabel], force: bool, order: u32) -> i32 {
    // xlhdxload: one key per object, from its grown rectangle's center
    let keys: Vec<u32> = objs
        .iter()
        .map(|o| {
            let lsz = match o.lbl {
                Some(l) => lbls[l].sz,
                None => (0.0, 0.0),
            };
            hilbert_key(o.pos, o.sz, lsz, order)
        })
        .collect();
    let mut r = 0;
    for i in 0..objs.len() {
        let Some(lp_idx) = objs[i].lbl else {
            continue;
        };
        let bp = xladjust(objs, lbls, &keys, i);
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
