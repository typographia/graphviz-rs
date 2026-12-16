//! Edge geometry — port of `lib/common/splines.c` (`clip_and_install`,
pub use crate::cgraph::model::Bezier;
pub use crate::common::spline::{
    ARR_MOD_INV, ARR_MOD_LEFT, ARR_MOD_OPEN, ARR_MOD_RIGHT, ARR_TYPE_BOX, ARR_TYPE_CROW,
    ARR_TYPE_CURVE, ARR_TYPE_DIAMOND, ARR_TYPE_DOT, ARR_TYPE_GAP, ARR_TYPE_NONE, ARR_TYPE_NORM,
    ARR_TYPE_TEE, arrow_flags, arrow_flags_warned, arrow_match_name, parse_user_spline,
};
pub use crate::common::spline::{
    BITS_PER_ARROW, BITS_PER_ARROW_TYPE, EndShape, MILLIPOINT, NUMB_OF_ARROW_HEADS, arrow_end_clip,
    arrow_start_clip, clip_and_install,
};
pub type Pt = (f64, f64);
pub const ARROW_LENGTH: f64 = 10.0;
pub const ARROW_EPSILON: f64 = 0.0001;
pub const NODESSEP: f64 = 14.0;
pub fn arrow_bb(p: Pt, u: Pt, arrowsize: f64) -> (Pt, Pt) {
    let mut u = (u.0 - p.0, u.1 - p.1);
    let eps = ARROW_EPSILON;
    let s = ARROW_LENGTH * arrowsize / (u.0.hypot(u.1) + eps);
    u.0 += if u.0 >= 0.0 { eps } else { -eps };
    u.1 += if u.1 >= 0.0 { eps } else { -eps };
    u.0 *= s;
    u.1 *= s;
    let ux2 = u.0 / 2.0;
    let uy2 = u.1 / 2.0;
    let ax = p.0 - uy2;
    let ay = p.1 - ux2;
    let bx = p.0 + uy2;
    let by = p.1 + ux2;
    let cx = ax + u.0;
    let cy = ay + u.1;
    let dx = bx + u.0;
    let dy = by + u.1;
    (
        (ax.min(bx.min(cx.min(dx))), ay.min(by.min(cy.min(dy)))),
        (ax.max(bx.max(cx.max(dx))), ay.max(by.max(cy.max(dy)))),
    )
}
pub fn dist(p: Pt, q: Pt) -> f64 {
    ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt()
}
fn approx_eqpt(p: Pt, q: Pt, eps: f64) -> bool {
    dist(p, q) <= eps
}
pub fn arrow_type_normal0(p: Pt, u: Pt, penwidth: f64, flag: u32) -> (Pt, [Pt; 5]) {
    let mut arrowwidth = 0.35;
    if penwidth > 4.0 {
        arrowwidth *= penwidth / 4.0;
    }
    let v = (-u.1 * arrowwidth, u.0 * arrowwidth);
    let mut q = (p.0 + u.0, p.1 + u.1);
    let origin = (0.0, 0.0);
    let v_inv = (-v.0, -v.1);
    let normal_left = if flag & ARR_MOD_RIGHT != 0 {
        origin
    } else {
        v_inv
    };
    let normal_right = if flag & ARR_MOD_LEFT != 0 { origin } else { v };
    let base_left = if flag & ARR_MOD_INV != 0 {
        normal_right
    } else {
        normal_left
    };
    let base_right = if flag & ARR_MOD_INV != 0 {
        normal_left
    } else {
        normal_right
    };
    let normal_tip = (-u.0, -u.1);
    let inv_tip = u;
    let big_p = if flag & ARR_MOD_INV != 0 {
        inv_tip
    } else {
        normal_tip
    };
    let mut delta_base = (0.0, 0.0);
    let mut delta_tip = (0.0, 0.0);
    if u.0 != 0.0 || u.1 != 0.0 {
        let hyp = (big_p.0 * big_p.0 + big_p.1 * big_p.1).sqrt();
        let cos_phi = big_p.0 / hyp;
        let sin_phi = big_p.1 / hyp;
        let phi = if big_p.1 > 0.0 {
            cos_phi.acos()
        } else {
            -cos_phi.acos()
        };
        if flag & ARR_MOD_LEFT != 0 {
            let shape = miter_shape(base_left, big_p, base_right, penwidth);
            let p1 = shape.1;
            let dx = p1.0 - big_p.0;
            let dy = p1.1 - big_p.1;
            let h = (dx * dx + dy * dy).sqrt();
            let cos_alpha = dx / h;
            let alpha = if dy > 0.0 {
                cos_alpha.acos()
            } else {
                -cos_alpha.acos()
            };
            let gamma = alpha - phi;
            let l = h * gamma.cos();
            delta_tip = (l * cos_phi, l * sin_phi);
        } else if flag & ARR_MOD_RIGHT != 0 {
            let shape = miter_shape(base_left, big_p, base_right, penwidth);
            let p2 = shape.2;
            let dx = p2.0 - big_p.0;
            let dy = p2.1 - big_p.1;
            let h = (dx * dx + dy * dy).sqrt();
            let cos_alpha = dx / h;
            let alpha = if dy > 0.0 {
                cos_alpha.acos()
            } else {
                -cos_alpha.acos()
            };
            let gamma = alpha - phi;
            let l = h * gamma.cos();
            delta_tip = (l * cos_phi, l * sin_phi);
        } else {
            let shape = miter_shape(base_left, big_p, base_right, penwidth);
            let p3 = shape.0;
            delta_tip = (p3.0 - big_p.0, p3.1 - big_p.1);
        }
        delta_base = (penwidth / 2.0 * cos_phi, penwidth / 2.0 * sin_phi);
    }
    let mut a = [(0.0, 0.0); 5];
    let mut p = p;
    if flag & ARR_MOD_INV != 0 {
        let np = (p.0 + delta_base.0, p.1 + delta_base.1);
        p = np;
        let nq = (q.0 + delta_base.0, q.1 + delta_base.1);
        q = nq;
        a[0] = p;
        a[4] = p;
        a[1] = (p.0 - v.0, p.1 - v.1);
        a[2] = q;
        a[3] = (p.0 + v.0, p.1 + v.1);
        q.0 += delta_tip.0;
        q.1 += delta_tip.1;
    } else {
        let np = (p.0 - delta_tip.0, p.1 - delta_tip.1);
        p = np;
        let nq = (q.0 - delta_tip.0, q.1 - delta_tip.1);
        q = nq;
        a[0] = q;
        a[4] = q;
        a[1] = (q.0 - v.0, q.1 - v.1);
        a[2] = p;
        a[3] = (q.0 + v.0, q.1 + v.1);
        q.0 -= delta_base.0;
        q.1 -= delta_base.1;
    }
    (q, a)
}
fn miter_shape(base_left: Pt, p: Pt, base_right: Pt, penwidth: f64) -> (Pt, Pt, Pt) {
    if (base_left == p) || (base_right == p) {
        return (p, p, p);
    }
    let dxa = p.0 - base_left.0;
    let dya = p.1 - base_left.1;
    let hypota = (dxa * dxa + dya * dya).sqrt();
    let cos_alpha = dxa / hypota;
    let sin_alpha = dya / hypota;
    let alpha = if dya > 0.0 {
        cos_alpha.acos()
    } else {
        -cos_alpha.acos()
    };
    let p1 = (
        p.0 - penwidth / 2.0 * sin_alpha,
        p.1 + penwidth / 2.0 * cos_alpha,
    );
    let dxb = base_right.0 - p.0;
    let dyb = base_right.1 - p.1;
    let hypotb = (dxb * dxb + dyb * dyb).sqrt();
    let cos_beta = dxb / hypotb;
    let beta = if dyb > 0.0 {
        cos_beta.acos()
    } else {
        -cos_beta.acos()
    };
    let beta_rev = beta - std::f64::consts::PI;
    let mut theta = beta_rev - alpha;
    if theta <= -std::f64::consts::PI {
        theta += 2.0 * std::f64::consts::PI;
    }
    let stroke_miterlimit = 4.0f64;
    let normalized_miter_length = 1.0 / (theta / 2.0).sin();
    let sin_beta = dyb / hypotb;
    let sin_beta_minus_pi = -sin_beta;
    let cos_beta_minus_pi = -cos_beta;
    let p2 = (
        p.0 + penwidth / 2.0 * sin_beta_minus_pi,
        p.1 - penwidth / 2.0 * cos_beta_minus_pi,
    );
    if normalized_miter_length > stroke_miterlimit {
        let pbevel = ((p1.0 + p2.0) / 2.0, (p1.1 + p2.1) / 2.0);
        return (pbevel, p1, p2);
    }
    let l = penwidth / 2.0 / (theta / 2.0).tan();
    let p3 = (p1.0 + l * cos_alpha, p1.1 + l * sin_alpha);
    (p3, p1, p2)
}
pub fn arrow_gen_normal(p: Pt, u: Pt, penwidth: f64, flag: u32) -> ([Pt; 3], bool) {
    let (_, a) = arrow_type_normal0(p, u, penwidth, flag);
    let filled = flag & ARR_MOD_OPEN == 0;
    if flag & ARR_MOD_LEFT != 0 {
        ([a[0], a[1], a[2]], filled)
    } else if flag & ARR_MOD_RIGHT != 0 {
        ([a[2], a[3], a[4]], filled)
    } else {
        ([a[1], a[2], a[3]], filled)
    }
}
pub fn end_points(spl: &Bezier) -> (Pt, Pt) {
    let last = spl.list[spl.list.len() - 1];
    let p = if spl.sflag != 0 { spl.sp } else { spl.list[0] };
    let q = if spl.eflag != 0 { spl.ep } else { last };
    (p, q)
}
pub fn polyline_midpoint(spl: &Bezier) -> Pt {
    let list = &spl.list;
    let mut total = 0.0f64;
    let (mut j, mut k) = (0usize, 3usize);
    while k < list.len() {
        total += dist(list[j], list[k]);
        j += 3;
        k += 3;
    }
    let mut remaining = total / 2.0;
    let (mut j, mut k) = (0usize, 3usize);
    while k < list.len() {
        let d = dist(list[j], list[k]);
        if d >= remaining {
            let f = remaining / d;
            return (
                list[k].0 * f + list[j].0 * (1.0 - f),
                list[k].1 * f + list[j].1 * (1.0 - f),
            );
        }
        remaining -= d;
        j += 3;
        k += 3;
    }
    list[0]
}
pub fn edge_midpoint(spl: &Bezier) -> Pt {
    let (p, q) = end_points(spl);
    if approx_eqpt(p, q, MILLIPOINT) {
        return p;
    }
    polyline_midpoint(spl)
}
pub fn make_straight_edges(
    tail_coord: Pt,
    head_coord: Pt,
    _leader_tail_port: &crate::common::shape::Port,
    _leader_head_port: &crate::common::shape::Port,
    nodesep: f64,
    penwidth: f64,
    #[allow(
        unused_variables,
        reason = "C parity: the binding exists in C's control flow"
    )]
    arrowsize: f64,
    specs: &[(
        Pt,
        Pt,
        &crate::common::shape::Port,
        &crate::common::shape::Port,
        EndShape<'_>,
        EndShape<'_>,
        u32,
        u32,
        f64,
    )],
    bb: &mut (Pt, Pt),
) -> Vec<Bezier> {
    let e_cnt = specs.len();
    let (leader_tp, leader_hp) = (specs[0].2.p, specs[0].3.p);
    let mut dumb = [
        (tail_coord.0 + leader_tp.0, tail_coord.1 + leader_tp.1),
        (tail_coord.0 + leader_tp.0, tail_coord.1 + leader_tp.1),
        (head_coord.0 + leader_hp.0, head_coord.1 + leader_hp.1),
        (head_coord.0 + leader_hp.0, head_coord.1 + leader_hp.1),
    ];
    let mut out = Vec::new();
    if e_cnt == 1 {
        let (tc, hc, tp, hp, ts, hs, sf, ef, arsz) = &specs[0];
        out.push(clip_and_install(
            &dumb, ts, hs, *tc, *hc, tp, hp, *sf, *ef, penwidth, penwidth, *arsz, *arsz, bb, false,
        ));
        return out;
    }
    let mut del = (0.0, 0.0);
    if approx_eqpt(dumb[0], dumb[3], MILLIPOINT) {
        dumb[1] = dumb[0];
        dumb[2] = dumb[3];
    } else {
        let perp = (dumb[0].1 - dumb[3].1, dumb[3].0 - dumb[0].0);
        let l_perp = perp.0.hypot(perp.1);
        let xstep = nodesep;
        let dx = xstep * (e_cnt as f64 - 1.0) / 2.0;
        dumb[1] = (
            dumb[0].0 + dx * perp.0 / l_perp,
            dumb[0].1 + dx * perp.1 / l_perp,
        );
        dumb[2] = (
            dumb[3].0 + dx * perp.0 / l_perp,
            dumb[3].1 + dx * perp.1 / l_perp,
        );
        del = (-xstep * perp.0 / l_perp, -xstep * perp.1 / l_perp);
    }
    let leader_head = head_coord;
    for spec in specs {
        let (tc, hc, tp, hp, ts, hs, sf, ef, arsz) = spec;
        let mut dumber = dumb;
        if *hc != leader_head {
            dumber.reverse();
        }
        out.push(clip_and_install(
            &dumber, ts, hs, *tc, *hc, tp, hp, *sf, *ef, penwidth, penwidth, *arsz, *arsz, bb,
            false,
        ));
        dumb[1] = (dumb[1].0 + del.0, dumb[1].1 + del.1);
        dumb[2] = (dumb[2].0 + del.0, dumb[2].1 + del.1);
    }
    out
}
pub use crate::common::selfarc::{
    SelfArcParams, convert_sides_to_points, make_self_edge, self_bottom, self_left, self_right,
    self_top,
};
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn arrow_bb_of_a_degenerate_direction() {
        let p = (0.0, 0.0);
        let bb = arrow_bb(p, (0.0, 0.0), 1.0);
        assert!(bb.0.0 < 0.0 && bb.1.0 > 10.0, "{bb:?}");
        assert!(bb.0.1 < 0.0 && bb.1.1 > 10.0, "{bb:?}");
    }
}
#[cfg(test)]
mod user_spline_tests {
    use super::*;
    #[test]
    fn user_spline_parses_infinite_points() {
        let spl = parse_user_spline("inf,-inf 2,2 3,3 4,4", 0, 1).expect("parses");
        assert_eq!(spl.len(), 1);
        assert_eq!(spl[0].list[0], (f64::INFINITY, f64::NEG_INFINITY));
        assert_eq!(spl[0].eflag, 0);
        assert!(
            parse_user_spline("nan,0 1,1 2,2 3,3", 0, 1).expect("nan parses")[0].list[0]
                .0
                .is_nan()
        );
    }
    #[test]
    fn c_strtod_prefixes() {
        assert_eq!(
            crate::common::strconv::c_strtod("inf"),
            Some((f64::INFINITY, 3))
        );
        assert_eq!(
            crate::common::strconv::c_strtod("  -INFx"),
            Some((f64::NEG_INFINITY, 6))
        );
        let (v, used) = crate::common::strconv::c_strtod("nan(3)").expect("nan parses");
        assert_eq!(used, 6);
        assert!(v.is_nan());
        assert_eq!(crate::common::strconv::c_strtod("0x10p1"), Some((32.0, 6)));
    }
}
type Triangle = (Pt, Pt, Pt);
fn miter2(base_left: Pt, p: Pt, base_right: Pt, penwidth: f64) -> Triangle {
    miter_shape(base_left, p, base_right, penwidth)
}
#[derive(Clone, Debug)]
pub enum ArrowOp {
    Polygon(Vec<Pt>, bool),
    Polyline(Vec<Pt>),
    Ellipse((Pt, Pt), bool),
    Curve(Vec<Pt>),
}
pub fn arrow_type_crow0(
    mut p: Pt,
    u: Pt,
    arrowsize: f64,
    penwidth: f64,
    flag: u32,
    a: &mut [Pt; 9],
) -> Pt {
    let mut arrowwidth = 0.45;
    if penwidth > 4.0 * arrowsize && (flag & ARR_MOD_INV) != 0 {
        arrowwidth *= penwidth / (4.0 * arrowsize);
    }
    let mut shaftwidth = 0.0;
    if penwidth > 1.0 && (flag & ARR_MOD_INV) != 0 {
        shaftwidth = 0.05 * (penwidth - 1.0) / arrowsize;
    }
    let v = (-u.1 * arrowwidth, u.0 * arrowwidth);
    let w = (-u.1 * shaftwidth, u.0 * shaftwidth);
    let mut q = (p.0 + u.0, p.1 + u.1);
    let m = (p.0 + u.0 * 0.5, p.1 + u.1 * 0.5);
    let origin = (0.0, 0.0);
    let v_inv = (-v.0, -v.1);
    let normal_left = if flag & ARR_MOD_RIGHT != 0 { origin } else { v };
    let normal_right = if flag & ARR_MOD_LEFT != 0 {
        origin
    } else {
        v_inv
    };
    let base_left = if flag & ARR_MOD_INV != 0 {
        normal_right
    } else {
        normal_left
    };
    let base_right = if flag & ARR_MOD_INV != 0 {
        normal_left
    } else {
        normal_right
    };
    let normal_tip = u;
    let inv_tip = (-u.0, -u.1);
    let big_p = if flag & ARR_MOD_INV != 0 {
        inv_tip
    } else {
        normal_tip
    };
    let mut delta_base = (0.0, 0.0);
    let mut delta_tip = (0.0, 0.0);
    if u.0 != 0.0 || u.1 != 0.0 {
        let hyp = big_p.0.hypot(big_p.1);
        let cos_phi = big_p.0 / hyp;
        let sin_phi = big_p.1 / hyp;
        let phi = if big_p.1 > 0.0 {
            cos_phi.acos()
        } else {
            -cos_phi.acos()
        };
        if (flag & ARR_MOD_LEFT != 0 && flag & ARR_MOD_INV != 0)
            || (flag & ARR_MOD_RIGHT != 0 && !(flag & ARR_MOD_INV != 0))
        {
            let shape = miter2(base_left, big_p, base_right, penwidth);
            let p2 = shape.2;
            let dx = p2.0 - big_p.0;
            let dy = p2.1 - big_p.1;
            let h = dx.hypot(dy);
            let cos_alpha = dx / h;
            let alpha = if dy > 0.0 {
                cos_alpha.acos()
            } else {
                -cos_alpha.acos()
            };
            let gamma = alpha - phi;
            let len = h * gamma.cos();
            delta_tip = (len * cos_phi, len * sin_phi);
        } else if (flag & ARR_MOD_LEFT != 0 && !(flag & ARR_MOD_INV != 0))
            || (flag & ARR_MOD_RIGHT != 0 && flag & ARR_MOD_INV != 0)
        {
            let shape = miter2(base_left, big_p, base_right, penwidth);
            let p1 = shape.1;
            let dx = p1.0 - big_p.0;
            let dy = p1.1 - big_p.1;
            let h = dx.hypot(dy);
            let cos_alpha = dx / h;
            let alpha = if dy > 0.0 {
                cos_alpha.acos()
            } else {
                -cos_alpha.acos()
            };
            let gamma = alpha - phi;
            let len = h * gamma.cos();
            delta_tip = (len * cos_phi, len * sin_phi);
        } else {
            let shape = miter2(base_left, big_p, base_right, penwidth);
            let p3 = shape.0;
            delta_tip = (p3.0 - big_p.0, p3.1 - big_p.1);
        }
        if flag & ARR_MOD_INV != 0 {
            delta_base = (penwidth / 2.0 * cos_phi, penwidth / 2.0 * sin_phi);
        } else {
            let toe_base_left = ((m.0 - q.0) + w.0, (m.1 - q.1) + w.1);
            let toe_base_right = origin;
            let toe_p = (v.0 - u.0, v.1 - u.1);
            let toe_shape = miter2(toe_base_left, toe_p, toe_base_right, penwidth);
            let p1 = toe_shape.1;
            let dx = p1.0 - toe_p.0;
            let dy = p1.1 - toe_p.1;
            let h = dx.hypot(dy);
            let cos_alpha = dx / h;
            let alpha = if dy > 0.0 {
                cos_alpha.acos()
            } else {
                -cos_alpha.acos()
            };
            let gamma = alpha - phi;
            let len = -h * gamma.cos();
            delta_base = (len * cos_phi, len * sin_phi);
        }
    }
    if flag & ARR_MOD_INV != 0 {
        p.0 -= delta_tip.0;
        p.1 -= delta_tip.1;
        q.0 -= delta_tip.0;
        q.1 -= delta_tip.1;
        a[0] = p;
        a[8] = p;
        a[1] = (q.0 - v.0, q.1 - v.1);
        a[2] = (m.0 - w.0, m.1 - w.1);
        a[3] = (q.0 - w.0, q.1 - w.1);
        a[4] = q;
        a[5] = (q.0 + w.0, q.1 + w.1);
        a[6] = (m.0 + w.0, m.1 + w.1);
        a[7] = (q.0 + v.0, q.1 + v.1);
        q.0 -= delta_base.0;
        q.1 -= delta_base.1;
    } else {
        p.0 += delta_base.0;
        p.1 += delta_base.1;
        q.0 += delta_base.0;
        q.1 += delta_base.1;
        a[0] = q;
        a[8] = q;
        a[1] = (p.0 - v.0, p.1 - v.1);
        a[2] = (m.0 - w.0, m.1 - w.1);
        a[3] = (p.0 + delta_base.0, p.1 + delta_base.1);
        a[4] = (p.0 + delta_base.0, p.1 + delta_base.1);
        a[5] = (p.0 + delta_base.0, p.1 + delta_base.1);
        a[6] = (m.0 + w.0, m.1 + w.1);
        a[7] = (p.0 + v.0, p.1 + v.1);
        q.0 += delta_tip.0;
        q.1 += delta_tip.1;
    }
    q
}
pub fn arrow_type_gap(p: Pt, u: Pt) -> (Pt, Vec<ArrowOp>) {
    let q = (p.0 + u.0, p.1 + u.1);
    (q, vec![ArrowOp::Polyline(vec![p, q])])
}
pub fn arrow_type_tee(mut p: Pt, u: Pt, penwidth: f64, flag: u32) -> (Pt, Vec<ArrowOp>) {
    let v = (-u.1, u.0);
    let mut q = (p.0 + u.0, p.1 + u.1);
    let mut m = (p.0 + u.0 * 0.2, p.1 + u.1 * 0.2);
    let mut n = (p.0 + u.0 * 0.6, p.1 + u.1 * 0.6);
    let length = u.0.hypot(u.1);
    let polygon_extend_over_polyline = penwidth / 2.0 - 0.2 * length;
    if length > 0.0 && polygon_extend_over_polyline > 0.0 {
        let big_p = (-u.0, -u.1);
        let hyp = big_p.0.hypot(big_p.1);
        let cos_phi = big_p.0 / hyp;
        let sin_phi = big_p.1 / hyp;
        let delta = (
            polygon_extend_over_polyline * cos_phi,
            polygon_extend_over_polyline * sin_phi,
        );
        p.0 -= delta.0;
        p.1 -= delta.1;
        m.0 -= delta.0;
        m.1 -= delta.1;
        n.0 -= delta.0;
        n.1 -= delta.1;
        q.0 -= delta.0;
        q.1 -= delta.1;
    }
    let mut a0 = (m.0 + v.0, m.1 + v.1);
    let mut a1 = (m.0 - v.0, m.1 - v.1);
    let mut a2 = (n.0 - v.0, n.1 - v.1);
    let mut a3 = (n.0 + v.0, n.1 + v.1);
    if flag & ARR_MOD_LEFT != 0 {
        a0 = m;
        a3 = n;
    } else if flag & ARR_MOD_RIGHT != 0 {
        a1 = m;
        a2 = n;
    }
    let mut ops = vec![
        ArrowOp::Polygon(vec![a0, a1, a2, a3], true),
        ArrowOp::Polyline(vec![p, q]),
    ];
    ops.shrink_to_fit();
    (q, ops)
}
pub fn arrow_type_box(mut p: Pt, u: Pt, penwidth: f64, flag: u32) -> (Pt, Vec<ArrowOp>) {
    let v = (-u.1 * 0.4, u.0 * 0.4);
    let mut m = (p.0 + u.0 * 0.8, p.1 + u.1 * 0.8);
    let mut q = (p.0 + u.0, p.1 + u.1);
    let mut delta = (0.0, 0.0);
    if u.0 != 0.0 || u.1 != 0.0 {
        let big_p = (-u.0, -u.1);
        let hyp = big_p.0.hypot(big_p.1);
        let cos_phi = big_p.0 / hyp;
        let sin_phi = big_p.1 / hyp;
        delta = (penwidth / 2.0 * cos_phi, penwidth / 2.0 * sin_phi);
    }
    p.0 -= delta.0;
    p.1 -= delta.1;
    m.0 -= delta.0;
    m.1 -= delta.1;
    q.0 -= delta.0;
    q.1 -= delta.1;
    let mut a0 = (p.0 + v.0, p.1 + v.1);
    let mut a1 = (p.0 - v.0, p.1 - v.1);
    let mut a2 = (m.0 - v.0, m.1 - v.1);
    let mut a3 = (m.0 + v.0, m.1 + v.1);
    if flag & ARR_MOD_LEFT != 0 {
        a0 = p;
        a3 = m;
    } else if flag & ARR_MOD_RIGHT != 0 {
        a1 = p;
        a2 = m;
    }
    let filled = flag & ARR_MOD_OPEN == 0;
    (
        q,
        vec![
            ArrowOp::Polygon(vec![a0, a1, a2, a3], filled),
            ArrowOp::Polyline(vec![m, q]),
        ],
    )
}
pub fn arrow_type_diamond0(mut p: Pt, u: Pt, penwidth: f64, flag: u32, a: &mut [Pt; 5]) -> Pt {
    let v = (-u.1 / 3.0, u.0 / 3.0);
    let mut r = (p.0 + u.0 / 2.0, p.1 + u.1 / 2.0);
    let mut q = (p.0 + u.0, p.1 + u.1);
    let origin = (0.0, 0.0);
    let unmod_left = (-0.5 * u.0 - v.0, -0.5 * u.1 - v.1);
    let unmod_right = (-0.5 * u.0 + v.0, -0.5 * u.1 + v.1);
    let base_left = if flag & ARR_MOD_RIGHT != 0 {
        origin
    } else {
        unmod_left
    };
    let base_right = if flag & ARR_MOD_LEFT != 0 {
        origin
    } else {
        unmod_right
    };
    let tip = (-u.0, -u.1);
    let shape = miter2(base_left, tip, base_right, penwidth);
    let p3 = shape.0;
    let delta = (p3.0 - tip.0, p3.1 - tip.1);
    p.0 -= delta.0;
    p.1 -= delta.1;
    r.0 -= delta.0;
    r.1 -= delta.1;
    q.0 -= delta.0;
    q.1 -= delta.1;
    a[0] = q;
    a[4] = q;
    a[1] = (r.0 + v.0, r.1 + v.1);
    a[2] = p;
    a[3] = (r.0 - v.0, r.1 - v.1);
    q = (q.0 - delta.0, q.1 - delta.1);
    q
}
pub fn arrow_type_diamond(p: Pt, u: Pt, penwidth: f64, flag: u32) -> (Pt, Vec<ArrowOp>) {
    let mut a = [(0.0, 0.0); 5];
    let q = arrow_type_diamond0(p, u, penwidth, flag, &mut a);
    let filled = flag & ARR_MOD_OPEN == 0;
    let op = if flag & ARR_MOD_LEFT != 0 {
        ArrowOp::Polygon(vec![a[2], a[3], a[4]], filled)
    } else if flag & ARR_MOD_RIGHT != 0 {
        ArrowOp::Polygon(vec![a[0], a[1], a[2]], filled)
    } else {
        ArrowOp::Polygon(vec![a[0], a[1], a[2], a[3]], filled)
    };
    (q, vec![op])
}
pub fn arrow_type_dot(mut p: Pt, u: Pt, penwidth: f64, flag: u32) -> (Pt, Vec<ArrowOp>) {
    let r = u.0.hypot(u.1) / 2.0;
    let mut delta = (0.0, 0.0);
    if u.0 != 0.0 || u.1 != 0.0 {
        let big_p = (-u.0, -u.1);
        let hyp = big_p.0.hypot(big_p.1);
        let cos_phi = big_p.0 / hyp;
        let sin_phi = big_p.1 / hyp;
        delta = (penwidth / 2.0 * cos_phi, penwidth / 2.0 * sin_phi);
        p.0 -= delta.0;
        p.1 -= delta.1;
    }
    let af = (
        (p.0 + u.0 / 2.0 - r, p.1 + u.1 / 2.0 - r),
        (p.0 + u.0 / 2.0 + r, p.1 + u.1 / 2.0 + r),
    );
    let filled = flag & ARR_MOD_OPEN == 0;
    let mut q = (p.0 + u.0, p.1 + u.1);
    q.0 -= delta.0;
    q.1 -= delta.1;
    (q, vec![ArrowOp::Ellipse(af, filled)])
}
pub fn arrow_type_curve(mut p: Pt, u: Pt, penwidth: f64, flag: u32) -> (Pt, Vec<ArrowOp>) {
    let arrowwidth = if penwidth > 4.0 {
        0.5 * penwidth / 4.0
    } else {
        0.5
    };
    let a0 = p;
    if !(flag & ARR_MOD_INV != 0) && (u.0 != 0.0 || u.1 != 0.0) {
        let big_p = (-u.0, -u.1);
        let hyp = big_p.0.hypot(big_p.1);
        let cos_phi = big_p.0 / hyp;
        let sin_phi = big_p.1 / hyp;
        let delta = (penwidth / 2.0 * cos_phi, penwidth / 2.0 * sin_phi);
        p.0 -= delta.0;
        p.1 -= delta.1;
    }
    let q = (p.0 + u.0, p.1 + u.1);
    let v = (-u.1 * arrowwidth, u.0 * arrowwidth);
    let w = (v.1, -v.0);
    let mut af = [(0.0, 0.0); 4];
    af[0] = (p.0 + v.0 + w.0, p.1 + v.1 + w.1);
    af[3] = (p.0 - v.0 + w.0, p.1 - v.1 + w.1);
    if flag & ARR_MOD_INV != 0 {
        af[1] = (
            p.0 + 0.95 * v.0 + w.0 + w.0 * 4.0 / 3.0,
            af[0].1 + w.1 * 4.0 / 3.0,
        );
        af[2] = (
            p.0 - 0.95 * v.0 + w.0 + w.0 * 4.0 / 3.0,
            af[3].1 + w.1 * 4.0 / 3.0,
        );
    } else {
        af[1] = (
            p.0 + 0.95 * v.0 + w.0 - w.0 * 4.0 / 3.0,
            af[0].1 - w.1 * 4.0 / 3.0,
        );
        af[2] = (
            p.0 - 0.95 * v.0 + w.0 - w.0 * 4.0 / 3.0,
            af[3].1 - w.1 * 4.0 / 3.0,
        );
    }
    let mut af = af;
    if flag & ARR_MOD_LEFT != 0 {
        let (left, right) = crate::common::shape::bezier::bezier(&af, 0.5);
        af = [right[0], right[1], right[2], right[3]];
        let _ = left;
    } else if flag & ARR_MOD_RIGHT != 0 {
        let (left, _) = crate::common::shape::bezier::bezier(&af, 0.5);
        af = [left[0], left[1], left[2], left[3]];
    }
    (
        q,
        vec![ArrowOp::Polyline(vec![a0, q]), ArrowOp::Curve(af.to_vec())],
    )
}
pub fn arrow_length_total(flag: u32, penwidth: f64, arrowsize: f64) -> f64 {
    if arrowsize == 0.0 {
        return 0.0;
    }
    let mut length = 0.0;
    for i in 0..NUMB_OF_ARROW_HEADS {
        let f = (flag >> (i as u32 * BITS_PER_ARROW)) & ((1 << BITS_PER_ARROW_TYPE) - 1);
        length += arrow_length_one(f, penwidth, arrowsize);
    }
    length
}
pub fn arrow_length_one(f: u32, penwidth: f64, arrowsize: f64) -> f64 {
    match f {
        ARR_TYPE_NORM => arrow_length_normal(1.0, arrowsize, penwidth),
        ARR_TYPE_CROW => arrow_length_crow(1.0, arrowsize, penwidth),
        ARR_TYPE_TEE => arrow_length_tee(0.5, arrowsize, penwidth),
        ARR_TYPE_BOX => arrowsize * ARROW_LENGTH + penwidth / 2.0,
        ARR_TYPE_DIAMOND => arrow_length_diamond(1.2, arrowsize, penwidth),
        ARR_TYPE_DOT => 0.8 * arrowsize * ARROW_LENGTH + penwidth,
        ARR_TYPE_CURVE => arrowsize * ARROW_LENGTH + penwidth / 2.0,
        ARR_TYPE_GAP => 0.5 * arrowsize * ARROW_LENGTH,
        _ => 0.0,
    }
}
pub fn arrow_length_tee(lenfact: f64, arrowsize: f64, penwidth: f64) -> f64 {
    let nominal_length = lenfact * arrowsize * ARROW_LENGTH;
    let mut length = nominal_length;
    let at_start = penwidth / 2.0 - (1.0 - 0.6) * nominal_length;
    if at_start > 0.0 {
        length += at_start;
    }
    let at_end = penwidth / 2.0 - 0.2 * nominal_length;
    if at_start > 0.0 {
        length += at_end;
    }
    length
}
pub fn arrow_length_normal(lenfact: f64, arrowsize: f64, penwidth: f64) -> f64 {
    arrow_length_normal_flagged(lenfact, arrowsize, penwidth, ARR_TYPE_NORM)
}
pub fn arrow_length_normal_flagged(lenfact: f64, arrowsize: f64, penwidth: f64, flag: u32) -> f64 {
    let p = (0.0, 0.0);
    let u = (lenfact * arrowsize * ARROW_LENGTH, 0.0);
    let (q, a) = arrow_type_normal0(p, u, penwidth, flag);
    let base1 = a[1];
    let base2 = a[3];
    let tip = a[2];
    let full_length: f64 = q.0;
    let nominal_length = (base1.0 - tip.0).abs();
    let nominal_base_width = base2.1 - base1.1;
    let full_base_width = nominal_base_width * full_length / nominal_length;
    let overlap_at_base = penwidth / 2.0;
    let length_where_width_is_penwidth = full_length * penwidth / full_base_width;
    let overlap_at_tip = length_where_width_is_penwidth;
    let overlap = if flag & ARR_MOD_INV != 0 {
        overlap_at_tip
    } else {
        overlap_at_base
    };
    full_length - overlap
}
pub fn arrow_length_crow(lenfact: f64, arrowsize: f64, penwidth: f64) -> f64 {
    arrow_length_crow_flagged(lenfact, arrowsize, penwidth, ARR_TYPE_CROW)
}
pub fn arrow_length_crow_flagged(lenfact: f64, arrowsize: f64, penwidth: f64, flag: u32) -> f64 {
    let mut a = [(0.0, 0.0); 9];
    let p = (0.0, 0.0);
    let u = (lenfact * arrowsize * ARROW_LENGTH, 0.0);
    let q = arrow_type_crow0(p, u, arrowsize, penwidth, flag, &mut a);
    let base1 = a[1];
    let base2 = a[7];
    let tip = a[0];
    let shaft1 = a[3];
    let full_length: f64 = q.0;
    let full_length_without_shaft = full_length - (base1.0 - shaft1.0);
    let nominal_length = (base1.0 - tip.0).abs();
    let nominal_base_width = base2.1 - base1.1;
    let full_base_width = nominal_base_width * full_length_without_shaft / nominal_length;
    let overlap_at_base = penwidth / 2.0;
    let length_where_width_is_penwidth = full_length_without_shaft * penwidth / full_base_width;
    let overlap_at_tip = length_where_width_is_penwidth;
    let overlap = if flag & ARR_MOD_INV != 0 {
        overlap_at_base
    } else {
        overlap_at_tip
    };
    full_length - overlap
}
pub fn arrow_length_diamond(lenfact: f64, arrowsize: f64, penwidth: f64) -> f64 {
    let mut a = [(0.0, 0.0); 5];
    let p = (0.0, 0.0);
    let u = (lenfact * arrowsize * ARROW_LENGTH, 0.0);
    let q = arrow_type_diamond0(p, u, penwidth, ARR_TYPE_DIAMOND, &mut a);
    let base1 = a[3];
    let base2 = a[1];
    let tip = a[2];
    let full_length = q.0 / 2.0;
    let nominal_length = (base1.0 - tip.0).abs();
    let nominal_base_width = base2.1 - base1.1;
    let full_base_width = nominal_base_width * full_length / nominal_length;
    let length_where_width_is_penwidth = full_length * penwidth / full_base_width;
    let overlap_at_tip = length_where_width_is_penwidth;
    2.0 * full_length - overlap_at_tip
}
pub fn arrow_gen_type(
    p: Pt,
    u: Pt,
    arrowsize: f64,
    penwidth: f64,
    flag: u32,
) -> (Pt, Vec<ArrowOp>) {
    let f = flag & ((1 << BITS_PER_ARROW_TYPE) - 1);
    let lenfact = match f {
        ARR_TYPE_NORM => 1.0,
        ARR_TYPE_CROW => 1.0,
        ARR_TYPE_TEE => 0.5,
        ARR_TYPE_BOX => 1.0,
        ARR_TYPE_DIAMOND => 1.2,
        ARR_TYPE_DOT => 0.8,
        ARR_TYPE_CURVE => 1.0,
        ARR_TYPE_GAP => 0.5,
        _ => return (p, Vec::new()),
    };
    let u = (u.0 * lenfact * arrowsize, u.1 * lenfact * arrowsize);
    match f {
        ARR_TYPE_NORM => {
            let (q, a) = arrow_type_normal0(p, u, penwidth, flag);
            let filled = flag & ARR_MOD_OPEN == 0;
            let pts = if flag & ARR_MOD_LEFT != 0 {
                vec![a[0], a[1], a[2]]
            } else if flag & ARR_MOD_RIGHT != 0 {
                vec![a[2], a[3], a[4]]
            } else {
                vec![a[1], a[2], a[3]]
            };
            (q, vec![ArrowOp::Polygon(pts, filled)])
        }
        ARR_TYPE_CROW => {
            let mut a = [(0.0, 0.0); 9];
            let q = arrow_type_crow0(p, u, arrowsize, penwidth, flag, &mut a);
            let pts = if flag & ARR_MOD_LEFT != 0 {
                a[0..5].to_vec()
            } else if flag & ARR_MOD_RIGHT != 0 {
                a[4..9].to_vec()
            } else {
                a[0..8].to_vec()
            };
            (q, vec![ArrowOp::Polygon(pts, true)])
        }
        ARR_TYPE_TEE => arrow_type_tee(p, u, penwidth, flag),
        ARR_TYPE_BOX => arrow_type_box(p, u, penwidth, flag),
        ARR_TYPE_DIAMOND => arrow_type_diamond(p, u, penwidth, flag),
        ARR_TYPE_DOT => arrow_type_dot(p, u, penwidth, flag),
        ARR_TYPE_CURVE => arrow_type_curve(p, u, penwidth, flag),
        ARR_TYPE_GAP => arrow_type_gap(p, u),
        _ => (p, Vec::new()),
    }
}
pub fn arrow_gen(mut p: Pt, mut u: Pt, arrowsize: f64, penwidth: f64, flag: u32) -> Vec<ArrowOp> {
    let mut ops = Vec::new();
    u = (u.0 - p.0, u.1 - p.1);
    let eps = ARROW_EPSILON;
    let s = ARROW_LENGTH / (u.0.hypot(u.1) + eps);
    u.0 += if u.0 >= 0.0 { eps } else { -eps };
    u.1 += if u.1 >= 0.0 { eps } else { -eps };
    u.0 *= s;
    u.1 *= s;
    for i in 0..NUMB_OF_ARROW_HEADS {
        let f = (flag >> (i as u32 * BITS_PER_ARROW)) & ((1 << BITS_PER_ARROW) - 1);
        if f == ARR_TYPE_NONE {
            break;
        }
        let (np, o) = arrow_gen_type(p, u, arrowsize, penwidth, f);
        ops.extend(o);
        p = np;
    }
    ops
}
