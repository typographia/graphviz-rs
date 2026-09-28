//! Bézier evaluation and the boundary bisection — `Bezier` (utils.c,
//! Glassner) and `bezier_clip` (splines.c).  M1 T1.5 relocation (design §4):
//! moved verbatim from `rich/spline.rs` into the shape stack, because
//! `compassPort` aims its ray with the clip (shapes.c:2650-2672) and the
//! compass lives below the engines now; `rich::spline`'s arrow and shape
//! clips call the same one implementation (the once-rule, RULEBOOK §4).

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
