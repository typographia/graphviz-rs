//! Bézier evaluation and the boundary bisection — `Bezier` (utils.c,
//! Glassner) and `bezier_clip` (splines.c).  M1 T1.5 relocation (design §4):
//! moved verbatim from `rich/spline.rs` into the shape stack, because
//! `compassPort` aims its ray with the clip (shapes.c:2650-2672) and the
//! compass lives below the engines now; `rich::spline`'s arrow and shape
//! clips call the same one implementation (the once-rule, RULEBOOK §4).
//!
//! T6 additions (same geometry rule): the pure box/clip primitives the dot
//! spline router and `sameport` consume — `update_bb_bz` (emit.c:754, with
//! `check_control_points` :746 and `ptToLine2` geom.c:181) and
//! `shape_clip0`/`shape_clip` (splines.c:160/:193), the latter
//! parameterized on the shape's inside test (C's `insidefn` closure) since
//! the port's inside functions are [`super::poly_inside`]/[`super::record_inside`]
//! behind a plain predicate.  `rich::spline` carries the reviewed private
//! twins of `check_control_points`/`update_bb_bz`/`shape_clip0`; they are
//! the recorded dedup debt (the engines may not import `rich`, so the one
//! implementation lives here).

use super::Pt;

/// C: `Bezier` (utils.c, Glassner) — evaluate and split at `t`.
pub fn bezier(v: &[Pt; 4], t: f64) -> ([Pt; 4], [Pt; 4]) {
    let mut vtemp = [[(0.0, 0.0); 4]; 4];
    for j in 0..4 {
        vtemp[0][j] = v[j];
    }
    for i in 1..4 {
        for j in 0..4 - i {
            vtemp[i][j] = (
                (1.0 - t) * vtemp[i - 1][j].0 + t * vtemp[i - 1][j + 1].0,
                (1.0 - t) * vtemp[i - 1][j].1 + t * vtemp[i - 1][j + 1].1,
            );
        }
    }
    let mut left = [(0.0, 0.0); 4];
    let mut right = [(0.0, 0.0); 4];
    for j in 0..4 {
        left[j] = vtemp[j][0];
        right[j] = vtemp[3 - j][j];
    }
    (left, right)
}

/// C: `bezier_clip(inside, sp, left_inside)` — binary search for the boundary.
pub(crate) fn bezier_clip(inside: &dyn Fn(Pt) -> bool, sp: &mut [Pt; 4], left_inside: bool) {
    let mut seg;
    let mut best = *sp;
    let mut low = 0.0f64;
    let mut high = 1.0f64;
    let mut found = false;
    let mut pt = if left_inside { sp[0] } else { sp[3] };
    loop {
        let opt = pt;
        let t = (high + low) / 2.0;
        let (left, right) = bezier(sp, t);
        if left_inside {
            // C: `Right[j] = Vtemp[degree - j][j]`, so the evaluated point is
            // Right[0] and the kept half is [t, 1]
            pt = right[0];
            seg = right;
        } else {
            pt = left[3];
            seg = left;
        }
        if inside(pt) {
            if left_inside {
                low = t;
            } else {
                high = t;
            }
            best = seg;
            found = true;
        } else if left_inside {
            high = t;
        } else {
            low = t;
        }
        if !((opt.0 - pt.0).abs() > 0.5 || (opt.1 - pt.1).abs() > 0.5) {
            break;
        }
    }
    *sp = if found { best } else { seg };
}

/// C: `ptToLine2` (geom.c:181-190) — the squared distance from `p` to the
/// infinite line `a`-`b`, with C's `SMALL` early-out against 0/0.
fn pt_to_line2(a: Pt, b: Pt, p: Pt) -> f64 {
    const SMALL: f64 = 0.0000000001; // geom.c:176
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let mut a2 = (p.1 - a.1) * dx - (p.0 - a.0) * dy;
    a2 *= a2; // square - ensures that it is positive
    if a2 < SMALL {
        return 0.0; // avoid 0/0 problems
    }
    a2 / (dx * dx + dy * dy)
}

/// C: `check_control_points` (emit.c:746-752) — true when the four control
/// points are (nearly) in line, so the box can just absorb them.  The
/// `+ MIN_POSITIVE` guard C reaches for through its `ptToLine2` denominator
/// is the `bot == 0` arm here (degenerate segment: all points coincide).
pub(crate) fn check_control_points(cp: &[Pt; 4]) -> bool {
    const HW: f64 = 2.0; // emit.c:738 — maximum distance away from line, in points
    let dis1 = pt_to_line2(cp[0], cp[3], cp[1]);
    let dis2 = pt_to_line2(cp[0], cp[3], cp[2]);
    dis1 < HW * HW && dis2 < HW * HW
}

/// C: `update_bb_bz` (emit.c:754-791) — expand `bb` to contain the Bézier
/// segment `cp`, subdividing until the control points are near the chord.
pub fn update_bb_bz(bb: &mut (Pt, Pt), cp: &[Pt; 4]) {
    // "if any control point of the segment is outside the bounding box"
    let outside = cp
        .iter()
        .any(|p| p.0 > bb.1.0 || p.0 < bb.0.0 || p.1 > bb.1.1 || p.1 < bb.0.1);
    if !outside {
        return;
    }
    if check_control_points(cp) {
        // expand the bounding box
        for p in cp {
            if p.0 > bb.1.0 {
                bb.1.0 = p.0;
            } else if p.0 < bb.0.0 {
                bb.0.0 = p.0;
            }
            if p.1 > bb.1.1 {
                bb.1.1 = p.1;
            } else if p.1 < bb.0.1 {
                bb.0.1 = p.1;
            }
        }
    } else {
        // else refine the segment
        let (left, right) = bezier(cp, 0.5);
        update_bb_bz(bb, &left);
        update_bb_bz(bb, &right);
    }
}

/// C: `shape_clip0` (splines.c:159-182) — clip the (node-absolute) curve to
/// the node shape, working node-relative.  `inside` is the shape's insidefn
/// with any port box already bound (C threads an `inside_t`; the port's
/// predicate closes over it).  C's `ND_rw` save/restore guards an insidefn
/// that reads the node's real size — the port's inside functions take their
/// geometry as captured values, so there is nothing to restore.
pub fn shape_clip0(inside: &dyn Fn(Pt) -> bool, coord: Pt, curve: &mut [Pt; 4], left_inside: bool) {
    let mut c = *curve;
    for p in &mut c {
        *p = (p.0 - coord.0, p.1 - coord.1);
    }
    bezier_clip(inside, &mut c, left_inside);
    for p in &mut c {
        *p = (p.0 + coord.0, p.1 + coord.1);
    }
    *curve = c;
}

/// C: `shape_clip` (splines.c:193-209) — clip the curve to the node shape,
/// using `inside(curve[0])` to pick which end starts inside.  A `None`
/// inside test is C's `ND_shape(n) == NULL || insidefn == NULL` early
/// return (the curve is left untouched).
pub fn shape_clip(inside: Option<&dyn Fn(Pt) -> bool>, coord: Pt, curve: &mut [Pt; 4]) {
    let Some(inside) = inside else {
        return;
    };
    let left_inside = inside((curve[0].0 - coord.0, curve[0].1 - coord.1));
    shape_clip0(inside, coord, curve, left_inside);
}
