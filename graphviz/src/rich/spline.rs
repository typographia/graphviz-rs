//! Edge geometry — port of `lib/common/splines.c` (`clip_and_install`,
//! `bezier_clip`, `shape_clip`, `edgeMidpoint`, `polylineMidpoint`,
//! `selfRight`), `lib/common/routespl.c`'s `makeStraightEdges`,
//! `lib/common/arrows.c` (`arrow_flags`, `arrow_length`, the arrow clips and
//! `arrow_type_normal`), and `lib/common/emit.c`'s `update_bb_bz`.
//!
//! The nop engines route with `EDGETYPE_LINE` (`neato_init_graph`'s
//! `setEdgeType`), so every non-self edge is a straight 4-point Bézier clipped
//! to the endpoint shapes; the arrow clips then trim the curve and the arrow
//! is drawn at the node boundary.  Only the `normal` arrow type is ported (the
//! corpus' default head); the other types need `arrow_match_name`'s attribute
//! grammar and are an M0 boundary.
//!
//! M1 T1.5 (design §4): the shape types this module clips against, the port
//! warnings' `chkPort` and the `bezier`/`bezier_clip` primitives moved to
//! `common::shape` with the rest of the shape stack — this module consumes
//! them from there (same single implementation the engines call), and the
//! `pos` scan parses floats through `common::strconv` instead of `gvc`.
//!
//! M1 T2 (design §3.2's `splines` row): the arrow-name grammar and the
//! `user_spline` `pos` parser moved to [`crate::common::spline`] — the nop
//! engine's `Layout::splines` capture needs them below the engines; they are
//! re-exported here so the render callers and tests keep resolving.
//!
//! M1 T6b: `clip_and_install` (with `EndShape`, the arrow clips and
//! `MILLIPOINT`) completed the move — the dot router and this module share
//! the one implementation in `common::spline`, and `Bezier` collapsed onto
//! `cgraph::model::Bezier` (the model.rs TODO).  This module keeps the
//! render-side routing wrappers (`make_straight_edges`, the self-arc
//! family) over the promoted clip.

pub use crate::common::spline::{
    arrow_flags, arrow_flags_warned, arrow_match_name, parse_user_spline, ARR_MOD_INV,
    ARR_MOD_LEFT, ARR_MOD_OPEN, ARR_MOD_RIGHT, ARR_TYPE_BOX, ARR_TYPE_CROW, ARR_TYPE_CURVE,
    ARR_TYPE_DIAMOND, ARR_TYPE_DOT, ARR_TYPE_GAP, ARR_TYPE_NORM, ARR_TYPE_NONE, ARR_TYPE_TEE,
};
// T6b promotion: the `clip_and_install` clip half (with `EndShape`, the
// arrow clips and `MILLIPOINT`) is `common::spline`'s now — the dot router
// and this module share the one implementation (the once-rule, RULEBOOK
// §4); the re-export keeps the render callers and the M0 pins resolving.
// `Bezier` collapses onto the model record (cgraph/model.rs's TODO).
pub use crate::common::spline::{
    arrow_end_clip, arrow_start_clip, clip_and_install, EndShape, MILLIPOINT, BITS_PER_ARROW,
    BITS_PER_ARROW_TYPE, NUMB_OF_ARROW_HEADS,
};
pub use crate::cgraph::model::Bezier;

pub type Pt = (f64, f64);


/// C: `ARROW_LENGTH` (arrows.c).
pub const ARROW_LENGTH: f64 = 10.0;
/// C: `EPSILON` (arrows.c:26) — keeps the arrow geometry stable as the length
/// of the direction vector approaches 0.
pub const ARROW_EPSILON: f64 = 0.0001;
/// C: `nodesep`'s default (`GD_nodesep`, `late_double(g, G_nodesep, NODESSEP,
/// MIN_NODESEP)` with `NODESSEP = 14` in const.h).
pub const NODESSEP: f64 = 14.0;


/// C: `arrow_bb` (arrows.c:1107-1144) — the bounding box of the arrowhead
/// drawn at `p` pointing along `u` (from `u` toward `p`), at the standard
/// length factor.
pub fn arrow_bb(p: Pt, u: Pt, arrowsize: f64) -> (Pt, Pt) {
    let mut u = (u.0 - p.0, u.1 - p.1);
    let eps = ARROW_EPSILON;
    let s = ARROW_LENGTH * arrowsize / (u.0.hypot(u.1) + eps);
    u.0 += if u.0 >= 0.0 { eps } else { -eps };
    u.1 += if u.1 >= 0.0 { eps } else { -eps };
    u.0 *= s;
    u.1 *= s;
    // the 4 corners of the rotated arrowhead box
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


/// C: `DIST(p, q)`.
pub fn dist(p: Pt, q: Pt) -> f64 {
    ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt()
}

/// C: `APPROXEQPT(p, q, eps)`.
fn approx_eqpt(p: Pt, q: Pt, eps: f64) -> bool {
    dist(p, q) <= eps
}

/// C: `arrow_type_normal0` — the 5-point polygon of one normal arrow head,
/// plus the returned end point `q`.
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

/// C: `miter_shape` — the line-join triangle at the arrow tip.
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
        // bevel: midpoint of P1-P2 approximates the miter point
        let pbevel = ((p1.0 + p2.0) / 2.0, (p1.1 + p2.1) / 2.0);
        return (pbevel, p1, p2);
    }

    let l = penwidth / 2.0 / (theta / 2.0).tan();
    let p3 = (p1.0 + l * cos_alpha, p1.1 + l * sin_alpha);
    (p3, p1, p2)
}

/// C: `arrow_gen`'s geometry for one head: the polygon points (`a[1..4]` for a
/// plain normal arrow) and the flags deciding fill.
/// `p` is the arrow tip, `u` the control point it points away from.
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

/// C: `endPoints` — the spline's actual touch points on the nodes.
pub fn end_points(spl: &Bezier) -> (Pt, Pt) {
    // C: `endPoints` (splines.c:1259-1273) — each side prefers its anchor
    let last = spl.list[spl.list.len() - 1];
    let p = if spl.sflag != 0 { spl.sp } else { spl.list[0] };
    let q = if spl.eflag != 0 { spl.ep } else { last };
    (p, q)
}

/// C: `polylineMidpoint` — the half-way point along the chord polyline.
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

/// C: `edgeMidpoint` for `EDGETYPE_LINE` (the degenerate-spline and
/// spline/curved branches are not reachable here).
pub fn edge_midpoint(spl: &Bezier) -> Pt {
    let (p, q) = end_points(spl);
    if approx_eqpt(p, q, MILLIPOINT) {
        return p;
    }
    polyline_midpoint(spl)
}

/// C: `makeStraightEdges` — `e_cnt` parallel edges over one straight line.
/// `specs` carries each member's endpoints (which may be reversed relative to
/// the leader's, `equivEdge` classes unordered pairs), ports and shapes.
#[allow(clippy::too_many_arguments)]
pub fn make_straight_edges(
    tail_coord: Pt,
    head_coord: Pt,
    _leader_tail_port: &crate::common::shape::Port,
    _leader_head_port: &crate::common::shape::Port,
    nodesep: f64,
    penwidth: f64,
    #[allow(unused_variables)] arrowsize: f64,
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
    // C: `dumb[1] = dumb[0] = coord(tail) + tail_port.p`, with the *leader's*
    // ports (the class representative)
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
            &dumber, ts, hs, *tc, *hc, tp, hp, *sf, *ef, penwidth, penwidth, *arsz, *arsz, bb, false,
    ));
        dumb[1] = (dumb[1].0 + del.0, dumb[1].1 + del.1);
        dumb[2] = (dumb[2].0 + del.0, dumb[2].1 + del.1);
    }
    out
}

/// C: `selfRight` — a self-loop on the node's right (the no-ports case).
/// Returns one bezier per parallel edge plus the label position, if any.
#[allow(clippy::too_many_arguments)]
/// C: `convert_sides_to_points` (splines.c:772-803) — the port sides mapped to
/// the two-digit node-point pair code the self-arc routers switch on
/// (`vertices` is the cumulative side value of each of the eight node points).
fn convert_sides_to_points(tail_side: u8, head_side: u8) -> i32 {
    const VERTICES: [u8; 8] = [12, 4, 6, 2, 3, 1, 9, 8];
    let mut tail_i = -1i32;
    let mut head_i = -1i32;
    for (i, v) in VERTICES.iter().enumerate() {
        if head_side == *v {
            head_i = i as i32;
            break;
        }
    }
    for (i, v) in VERTICES.iter().enumerate() {
        if tail_side == *v {
            tail_i = i as i32;
            break;
        }
    }
    if tail_i < 0 || head_i < 0 {
        return 0;
    }
    (tail_i + 1) * 10 + (head_i + 1)
}

/// C: `selfLeft` (splines.c:1055-1133) — the arc mirrored to the node's left.
#[allow(clippy::too_many_arguments)]
fn self_left(
    coord: Pt,
    lw: f64,
    shape: &EndShape<'_>,
    tail_port: &crate::common::shape::Port,
    head_port: &crate::common::shape::Port,
    sflag: u32,
    eflag: u32,
    cnt: usize,
    stepx: f64,
    penwidth: f64,
    arrowsize: f64,
    label_sizes: &[Option<(f64, f64)>],
    bb: &mut (Pt, Pt),
) -> (Vec<Bezier>, Vec<Option<Pt>>) {
    let np = coord;
    let tp = (tail_port.p.0 + np.0, tail_port.p.1 + np.1);
    let hp = (head_port.p.0 + np.0, head_port.p.1 + np.1);
    let mut sgn = if tp.1 >= hp.1 { 1.0 } else { -1.0 };
    let stepy = f64::max(stepx / 2.0 / cnt as f64, 2.0);
    let mut dx = lw;
    let mut dy = 0.0f64;
    let point_pair = convert_sides_to_points(tail_port.side, head_port.side);
    if (point_pair == 12 || point_pair == 67) && tp.1 == hp.1 {
        sgn = -sgn;
    }
    let mut tx = f64::min(dx, 3.0 * (tp.0 + dx - np.0));
    let mut hx = f64::min(dx, 3.0 * (hp.0 + dx - np.0));
    let mut out = Vec::new();
    let mut label_positions: Vec<Option<Pt>> = Vec::new();
    for i in 0..cnt {
        dx += stepx;
        tx += stepx;
        hx += stepx;
        dy += sgn * stepy;
        let points = [
            tp,
            (tp.0 - tx / 3.0, tp.1 + dy),
            (np.0 - dx, tp.1 + dy),
            (np.0 - dx, (tp.1 + hp.1) / 2.0),
            (np.0 - dx, hp.1 - dy),
            (hp.0 - hx / 3.0, hp.1 - dy),
            hp,
        ];
        let mut label_pos = None;
        if let Some(width) = label_sizes.get(i).copied().flatten().map(|d| d.0) {
            label_pos = Some((np.0 - dx - width / 2.0, np.1));
            if width > stepx {
                dx += width - stepx;
            }
        }
        label_positions.push(label_pos);
        out.push(clip_and_install(
            &points, shape, shape, np, np, tail_port, head_port, sflag, eflag, penwidth, penwidth,
            arrowsize, arrowsize, bb, false,
    ));
    }
    (out, label_positions)
}

/// C: `selfTop` (splines.c:877-983) — the arc over the node's top.
#[allow(clippy::too_many_arguments)]
fn self_top(
    coord: Pt,
    lw: f64,
    rw: f64,
    ht: f64,
    shape: &EndShape<'_>,
    tail_port: &crate::common::shape::Port,
    head_port: &crate::common::shape::Port,
    sflag: u32,
    eflag: u32,
    cnt: usize,
    stepx: f64,
    penwidth: f64,
    arrowsize: f64,
    label_sizes: &[Option<(f64, f64)>],
    bb: &mut (Pt, Pt),
) -> (Vec<Bezier>, Vec<Option<Pt>>) {
    let np = coord;
    let tp = (tail_port.p.0 + np.0, tail_port.p.1 + np.1);
    let hp = (head_port.p.0 + np.0, head_port.p.1 + np.1);
    let sgn = if tp.0 >= hp.0 { 1.0 } else { -1.0 };
    // C's local `stepx` — the derived half-step — is what the pair switch and
    // the loop's `dx += sgn * stepx` both read (splines.c:894-920, 928-931)
    let step = f64::max(stepx / 2.0 / cnt as f64, 2.0);
    let mut dy = ht / 2.0;
    let mut dx = 0.0f64;
    let point_pair = convert_sides_to_points(tail_port.side, head_port.side);
    match point_pair {
        15 => dx = sgn * (rw - (hp.0 - np.0) + step),
        38 => dx = sgn * (lw - (np.0 - hp.0) + step),
        41 | 48 => dx = sgn * (rw - (tp.0 - np.0) + step),
        14 | 37 | 47 | 51 | 57 | 58 => {
            dx = sgn * ((lw - (np.0 - tp.0) + (rw - (hp.0 - np.0))) / 3.0)
        }
        73 => dx = sgn * (lw - (np.0 - tp.0) + step),
        83 => dx = sgn * (lw - (np.0 - tp.0)),
        84 => dx = sgn * ((lw - (np.0 - tp.0) + (rw - (hp.0 - np.0))) / 2.0 + step),
        74 | 75 | 85 => dx = sgn * ((lw - (np.0 - tp.0) + (rw - (hp.0 - np.0))) / 2.0 + 2.0 * step),
        _ => {}
    }
    let mut ty = f64::min(dy, 3.0 * (np.1 + dy - tp.1));
    let mut hy = f64::min(dy, 3.0 * (np.1 + dy - hp.1));
    let mut out = Vec::new();
    let mut label_positions: Vec<Option<Pt>> = Vec::new();
    for i in 0..cnt {
        dy += stepx;
        ty += stepx;
        hy += stepx;
        dx += sgn * step;
        let points = [
            tp,
            (tp.0 + dx, tp.1 + ty / 3.0),
            (tp.0 + dx, np.1 + dy),
            ((tp.0 + hp.0) / 2.0, np.1 + dy),
            (hp.0 - dx, np.1 + dy),
            (hp.0 - dx, hp.1 + hy / 3.0),
            hp,
        ];
        let mut label_pos = None;
        if let Some(height) = label_sizes.get(i).copied().flatten().map(|d| d.1) {
            label_pos = Some((np.0, np.1 + dy + height / 2.0));
            if height > stepx {
                dy += height - stepx;
            }
        }
        label_positions.push(label_pos);
        out.push(clip_and_install(
            &points, shape, shape, np, np, tail_port, head_port, sflag, eflag, penwidth, penwidth,
            arrowsize, arrowsize, bb, false,
    ));
    }
    (out, label_positions)
}

/// C: `selfBottom` (splines.c:807-876) — the arc under the node's bottom.
#[allow(clippy::too_many_arguments)]
fn self_bottom(
    coord: Pt,
    ht: f64,
    shape: &EndShape<'_>,
    tail_port: &crate::common::shape::Port,
    head_port: &crate::common::shape::Port,
    sflag: u32,
    eflag: u32,
    cnt: usize,
    stepx: f64,
    penwidth: f64,
    arrowsize: f64,
    label_sizes: &[Option<(f64, f64)>],
    bb: &mut (Pt, Pt),
) -> (Vec<Bezier>, Vec<Option<Pt>>) {
    let np = coord;
    let tp = (tail_port.p.0 + np.0, tail_port.p.1 + np.1);
    let hp = (head_port.p.0 + np.0, head_port.p.1 + np.1);
    let mut sgn = if tp.0 >= hp.0 { 1.0 } else { -1.0 };
    let mut dy = ht / 2.0;
    let mut dx = 0.0f64;
    let point_pair = convert_sides_to_points(tail_port.side, head_port.side);
    if point_pair == 67 {
        sgn = -sgn;
    }
    let mut ty = f64::min(dy, 3.0 * (tp.1 + dy - np.1));
    let mut hy = f64::min(dy, 3.0 * (hp.1 + dy - np.1));
    let step = f64::max(stepx / 2.0 / cnt as f64, 2.0);
    let mut out = Vec::new();
    let mut label_positions: Vec<Option<Pt>> = Vec::new();
    for i in 0..cnt {
        dy += stepx;
        ty += stepx;
        hy += stepx;
        dx += sgn * step;
        let points = [
            tp,
            (tp.0 + dx, tp.1 - ty / 3.0),
            (tp.0 + dx, np.1 - dy),
            ((tp.0 + hp.0) / 2.0, np.1 - dy),
            (hp.0 - dx, np.1 - dy),
            (hp.0 - dx, hp.1 - hy / 3.0),
            hp,
        ];
        let mut label_pos = None;
        if let Some(height) = label_sizes.get(i).copied().flatten().map(|d| d.1) {
            label_pos = Some((np.0, np.1 - dy - height / 2.0));
            if height > stepx {
                dy += height - stepx;
            }
        }
        label_positions.push(label_pos);
        out.push(clip_and_install(
            &points, shape, shape, np, np, tail_port, head_port, sflag, eflag, penwidth, penwidth,
            arrowsize, arrowsize, bb, false,
    ));
    }
    (out, label_positions)
}

/// The per-edge values the self-arc routers read beyond the two ports.
pub struct SelfArcParams<'a> {
    /// `ND_coord(n)`.
    pub coord: Pt,
    pub lw: f64,
    pub rw: f64,
    pub ht: f64,
    pub shape: &'a EndShape<'a>,
    pub sflag: u32,
    pub eflag: u32,
    pub cnt: usize,
    /// `GD_nodesep` — `makeSelfArcs`' `stepx`/`sizey` pair.
    pub stepx: f64,
    pub penwidth: f64,
    pub arrowsize: f64,
    /// each member's own label (dimen.x, dimen.y), in chain order
    pub label_sizes: &'a [Option<(f64, f64)>],
}

/// C: `makeSelfEdge` (splines.c:1162-1200) — pick the self-arc router from the
/// leader's port sides.
pub fn make_self_edge(
    p: &SelfArcParams<'_>,
    tail_port: &crate::common::shape::Port,
    head_port: &crate::common::shape::Port,
    bb: &mut (Pt, Pt),
) -> (Vec<Bezier>, Vec<Option<Pt>>) {
    use crate::common::shape::{SIDE_BOTTOM, SIDE_LEFT, SIDE_RIGHT, SIDE_TOP};
    if (!tail_port.defined && !head_port.defined)
        || ((tail_port.side & SIDE_LEFT) == 0
            && (head_port.side & SIDE_LEFT) == 0
            && (tail_port.side != head_port.side
                || (tail_port.side & (SIDE_TOP | SIDE_BOTTOM)) == 0))
    {
        self_right(
            p.coord,
            p.rw,
            p.shape,
            tail_port,
            head_port,
            p.sflag,
            p.eflag,
            p.cnt,
            p.stepx,
            p.penwidth,
            p.arrowsize,
            p.label_sizes,
            bb,
        )
    } else if (tail_port.side & SIDE_LEFT) != 0 || (head_port.side & SIDE_LEFT) != 0 {
        if (tail_port.side & SIDE_RIGHT) != 0 || (head_port.side & SIDE_RIGHT) != 0 {
            self_top(
                p.coord,
                p.lw,
                p.rw,
                p.ht,
                p.shape,
                tail_port,
                head_port,
                p.sflag,
                p.eflag,
                p.cnt,
                p.stepx,
                p.penwidth,
                p.arrowsize,
                p.label_sizes,
                bb,
            )
        } else {
            self_left(
                p.coord,
                p.lw,
                p.shape,
                tail_port,
                head_port,
                p.sflag,
                p.eflag,
                p.cnt,
                p.stepx,
                p.penwidth,
                p.arrowsize,
                p.label_sizes,
                bb,
            )
        }
    } else if (tail_port.side & SIDE_TOP) != 0 {
        self_top(
            p.coord,
            p.lw,
            p.rw,
            p.ht,
            p.shape,
            tail_port,
            head_port,
            p.sflag,
            p.eflag,
            p.cnt,
            p.stepx,
            p.penwidth,
            p.arrowsize,
            p.label_sizes,
            bb,
        )
    } else {
        // C: `assert(0)` — the remaining case has the tail port on BOTTOM
        self_bottom(
            p.coord,
            p.ht,
            p.shape,
            tail_port,
            head_port,
            p.sflag,
            p.eflag,
            p.cnt,
            p.stepx,
            p.penwidth,
            p.arrowsize,
            p.label_sizes,
            bb,
        )
    }
}

/// C: `selfRight` (splines.c:984-1053).
#[allow(clippy::too_many_arguments)]
pub fn self_right(
    coord: Pt,
    rw: f64,
    shape: &EndShape<'_>,
    tail_port: &crate::common::shape::Port,
    head_port: &crate::common::shape::Port,
    sflag: u32,
    eflag: u32,
    #[allow(unused_variables)] cnt: usize,
    stepx: f64,
    penwidth: f64,
    arrowsize: f64,
    // each member's own label (dimen.x, dimen.y), in chain order
    label_sizes: &[Option<(f64, f64)>],
    bb: &mut (Pt, Pt),
) -> (Vec<Bezier>, Vec<Option<Pt>>) {
    let np = coord;
    let mut tp = tail_port.p;
    tp.0 += np.0;
    tp.1 += np.1;
    let mut hp = head_port.p;
    hp.0 += np.0;
    hp.1 += np.1;
    let mut sgn = if tp.1 >= hp.1 { 1.0 } else { -1.0 };
    // C's `case 32: case 65:` adjustment (splines.c:1005-1010): the
    // top-right/bottom-right corner pairs — exact box corners share the other
    // port's y (`tailport=ne, headport=n`; `tailport=s, headport=se`) — and
    // the arc then runs the other way.
    let point_pair = convert_sides_to_points(tail_port.side, head_port.side);
    if (point_pair == 32 || point_pair == 65) && tp.1 == hp.1 {
        sgn = -sgn;
    }
    let stepy = f64::max(stepx / 2.0 / cnt as f64, 2.0);
    let mut dx = rw;
    let mut dy = 0.0f64;
    let mut tx = dx.min(3.0 * (np.0 + dx - tp.0));
    let mut hx = dx.min(3.0 * (np.0 + dx - hp.0));
    let mut out = Vec::new();
    let mut label_positions: Vec<Option<Pt>> = Vec::new();
    for i in 0..cnt {
        dx += stepx;
        tx += stepx;
        hx += stepx;
        dy += sgn * stepy;
        let points = [
            tp,
            (tp.0 + tx / 3.0, tp.1 + dy),
            (np.0 + dx, tp.1 + dy),
            (np.0 + dx, (tp.1 + hp.1) / 2.0),
            (np.0 + dx, hp.1 - dy),
            (hp.0 + hx / 3.0, hp.1 - dy),
            hp,
        ];
        // C: each member's own label sits at its arc's right edge, and a
        // label wider than `stepx` pushes the arcs after it
        let mut label_pos = None;
        if let Some(width) = label_sizes.get(i).copied().flatten().map(|d| d.0) {
            label_pos = Some((np.0 + dx + width / 2.0, np.1));
            if width > stepx {
                dx += width - stepx;
            }
        }
        label_positions.push(label_pos);
        out.push(clip_and_install(
            &points, shape, shape, np, np, tail_port, head_port, sflag, eflag, penwidth, penwidth,
            arrowsize, arrowsize, bb, false,
    ));
    }
    (out, label_positions)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// C: `arrow_bb` (arrows.c:1107-1144) with `p == u` — the degenerate
    /// direction a user spline can hand `arrow_gen`, where the EPSILON
    /// nudges decide the vector: (10.0001, 10.0001)·(10/(0+ε)) = (10.0001,
    /// 10.0001) scaled to 10.0001... i.e. the box sits past `p` along +x,+y.
    #[test]
    fn arrow_bb_of_a_degenerate_direction() {
        let p = (0.0, 0.0);
        let bb = arrow_bb(p, (0.0, 0.0), 1.0);
        // u = ((0+ε)·10/(0+ε), (0+ε)·10/(0+ε)) = (10.000001, 10.000001)
        assert!(bb.0.0 < 0.0 && bb.1.0 > 10.0, "{bb:?}");
        assert!(bb.0.1 < 0.0 && bb.1.1 > 10.0, "{bb:?}");
    }
}

#[cfg(test)]
mod user_spline_tests {
    use super::*;

    /// M-1: `%lf` reads `inf`/`nan` through `strtod`, so a spline with
    /// infinite control points *parses* (C's own rendering of it is its own
    /// UB regime — the port refuses the run on the non-finite extent instead
    /// of emitting it).  The grammar itself accepts it here.
    #[test]
    fn user_spline_parses_infinite_points() {
        let spl = parse_user_spline("inf,-inf 2,2 3,3 4,4", 0, 1).expect("parses");
        assert_eq!(spl.len(), 1);
        assert_eq!(spl[0].list[0], (f64::INFINITY, f64::NEG_INFINITY));
        // an arrow flag only rides on an explicit ` e,` anchor
        assert_eq!(spl[0].eflag, 0);
        assert!(
            parse_user_spline("nan,0 1,1 2,2 3,3", 0, 1).expect("nan parses")[0].list[0]
                .0
                .is_nan()
        );
    }

    /// C: `strtod`'s prefix — inf/nan and hex floats are part of `%lf`.
    #[test]
    fn c_strtod_prefixes() {
        assert_eq!(
            crate::common::strconv::c_strtod("inf"),
            Some((f64::INFINITY, 3))
        );
        // 2 whitespace + sign + 3 letters
        assert_eq!(
            crate::common::strconv::c_strtod("  -INFx"),
            Some((f64::NEG_INFINITY, 6))
        );
        // NaN != NaN, so compare the consumed length and the value separately
        let (v, used) = crate::common::strconv::c_strtod("nan(3)").expect("nan parses");
        assert_eq!(used, 6);
        assert!(v.is_nan());
        // "0x" + "10" + "p1" — the exponent counts toward the consumed length
        assert_eq!(crate::common::strconv::c_strtod("0x10p1"), Some((32.0, 6)));
    }
}


// ---------------------------------------------------------------------------
// arrows.c's drawing half (arrows.c:447-1144) — the full arrow-type grammar
// ---------------------------------------------------------------------------

/// C: `triangle` (arrows.c:466-468) — the three points of the tip's line
/// join.
type Triangle = (Pt, Pt, Pt);

/// C: `miter_shape` (arrows.c:470-537) — re-declared here as the shared tip
/// join; the M0 twin above serves `arrow_type_normal0`'s callers.
fn miter2(base_left: Pt, p: Pt, base_right: Pt, penwidth: f64) -> Triangle {
    miter_shape(base_left, p, base_right, penwidth)
}

/// One draw op of an arrow head (C's interleaved `gvrender_*` calls).
#[derive(Clone, Debug)]
pub enum ArrowOp {
    /// `gvrender_polygon(pts, filled)`.
    Polygon(Vec<Pt>, bool),
    /// `gvrender_polyline(pts)`.
    Polyline(Vec<Pt>),
    /// `gvrender_ellipse((LL, UR), filled)`.
    Ellipse((Pt, Pt), bool),
    /// `gvrender_beziercurve(pts, closed=false)`.
    Curve(Vec<Pt>),
}

/// C: `arrow_type_crow0` (arrows.c:659-791) — the 8-point crow / 7-point vee
/// polygon.
#[allow(clippy::many_single_char_names)]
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
    let normal_right = if flag & ARR_MOD_LEFT != 0 { origin } else { v_inv };
    let base_left = if flag & ARR_MOD_INV != 0 { normal_right } else { normal_left };
    let base_right = if flag & ARR_MOD_INV != 0 { normal_left } else { normal_right };
    let normal_tip = u;
    let inv_tip = (-u.0, -u.1);
    let big_p = if flag & ARR_MOD_INV != 0 { inv_tip } else { normal_tip };

    let mut delta_base = (0.0, 0.0);
    let mut delta_tip = (0.0, 0.0);
    if u.0 != 0.0 || u.1 != 0.0 {
        let hyp = big_p.0.hypot(big_p.1);
        let cos_phi = big_p.0 / hyp;
        let sin_phi = big_p.1 / hyp;
        let phi = if big_p.1 > 0.0 { cos_phi.acos() } else { -cos_phi.acos() };

        if (flag & ARR_MOD_LEFT != 0 && flag & ARR_MOD_INV != 0)
            || (flag & ARR_MOD_RIGHT != 0 && !(flag & ARR_MOD_INV != 0))
        {
            let shape = miter2(base_left, big_p, base_right, penwidth);
            let p2 = shape.2;
            let dx = p2.0 - big_p.0;
            let dy = p2.1 - big_p.1;
            let h = dx.hypot(dy);
            let cos_alpha = dx / h;
            let alpha = if dy > 0.0 { cos_alpha.acos() } else { -cos_alpha.acos() };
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
            let alpha = if dy > 0.0 { cos_alpha.acos() } else { -cos_alpha.acos() };
            let gamma = alpha - phi;
            let len = h * gamma.cos();
            delta_tip = (len * cos_phi, len * sin_phi);
        } else {
            let shape = miter2(base_left, big_p, base_right, penwidth);
            let p3 = shape.0;
            delta_tip = (p3.0 - big_p.0, p3.1 - big_p.1);
        }
        if flag & ARR_MOD_INV != 0 {
            // vee
            delta_base = (penwidth / 2.0 * cos_phi, penwidth / 2.0 * sin_phi);
        } else {
            // the left and right "toes" of the crow extend in the direction
            // of the arrow (arrows.c:761-790)
            let toe_base_left = ((m.0 - q.0) + w.0, (m.1 - q.1) + w.1);
            let toe_base_right = origin;
            let toe_p = (v.0 - u.0, v.1 - u.1);
            let toe_shape = miter2(toe_base_left, toe_p, toe_base_right, penwidth);
            let p1 = toe_shape.1;
            let dx = p1.0 - toe_p.0;
            let dy = p1.1 - toe_p.1;
            let h = dx.hypot(dy);
            let cos_alpha = dx / h;
            let alpha = if dy > 0.0 { cos_alpha.acos() } else { -cos_alpha.acos() };
            let gamma = alpha - phi;
            let len = -h * gamma.cos();
            delta_base = (len * cos_phi, len * sin_phi);
        }
    }

    if flag & ARR_MOD_INV != 0 {
        // vee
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
        // crow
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

/// C: `arrow_type_gap` (arrows.c:798-815).
pub fn arrow_type_gap(p: Pt, u: Pt) -> (Pt, Vec<ArrowOp>) {
    let q = (p.0 + u.0, p.1 + u.1);
    (q, vec![ArrowOp::Polyline(vec![p, q])])
}

/// C: `arrow_type_tee` (arrows.c:818-878).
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
        let delta = (polygon_extend_over_polyline * cos_phi, polygon_extend_over_polyline * sin_phi);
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
    let mut ops = vec![ArrowOp::Polygon(vec![a0, a1, a2, a3], true), ArrowOp::Polyline(vec![p, q])];
    ops.shrink_to_fit();
    (q, ops)
}

/// C: `arrow_type_box` (arrows.c:881-940).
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

/// C: `arrow_type_diamond0` (arrows.c:943-990).
pub fn arrow_type_diamond0(mut p: Pt, u: Pt, penwidth: f64, flag: u32, a: &mut [Pt; 5]) -> Pt {
    let v = (-u.1 / 3.0, u.0 / 3.0);
    let mut r = (p.0 + u.0 / 2.0, p.1 + u.1 / 2.0);
    let mut q = (p.0 + u.0, p.1 + u.1);

    let origin = (0.0, 0.0);
    let unmod_left = (-0.5 * u.0 - v.0, -0.5 * u.1 - v.1);
    let unmod_right = (-0.5 * u.0 + v.0, -0.5 * u.1 + v.1);
    let base_left = if flag & ARR_MOD_RIGHT != 0 { origin } else { unmod_left };
    let base_right = if flag & ARR_MOD_LEFT != 0 { origin } else { unmod_right };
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
    // the visual starting point of the arrow outline
    q = (q.0 - delta.0, q.1 - delta.1);
    q
}

/// C: `arrow_type_diamond` (arrows.c:993-1011).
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

/// C: `arrow_type_dot` (arrows.c:1014-1049).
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

/// C: `arrow_type_curve` (arrows.c:1054-1118).
#[allow(clippy::many_single_char_names)]
pub fn arrow_type_curve(mut p: Pt, u: Pt, penwidth: f64, flag: u32) -> (Pt, Vec<ArrowOp>) {
    let arrowwidth = if penwidth > 4.0 { 0.5 * penwidth / 4.0 } else { 0.5 };
    // C captures the polyline start BEFORE the tip shift (arrows.c:1069:
    // `a[0] = p;` precedes the delta block), so the stroke runs from the
    // true tip to the shifted base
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
        af[1] = (p.0 + 0.95 * v.0 + w.0 + w.0 * 4.0 / 3.0, af[0].1 + w.1 * 4.0 / 3.0);
        af[2] = (p.0 - 0.95 * v.0 + w.0 + w.0 * 4.0 / 3.0, af[3].1 + w.1 * 4.0 / 3.0);
    } else {
        af[1] = (p.0 + 0.95 * v.0 + w.0 - w.0 * 4.0 / 3.0, af[0].1 - w.1 * 4.0 / 3.0);
        af[2] = (p.0 - 0.95 * v.0 + w.0 - w.0 * 4.0 / 3.0, af[3].1 - w.1 * 4.0 / 3.0);
    }
    let mut af = af;
    if flag & ARR_MOD_LEFT != 0 {
        let (left, right) = crate::common::shape::bezier::bezier(&af, 0.5);
        // Bezier(AF, 0.5, NULL, AF): the right half overwrites AF
        af = [right[0], right[1], right[2], right[3]];
        let _ = left;
    } else if flag & ARR_MOD_RIGHT != 0 {
        let (left, _) = crate::common::shape::bezier::bezier(&af, 0.5);
        af = [left[0], left[1], left[2], left[3]];
    }
    (
        q,
        vec![
            ArrowOp::Polyline(vec![a0, q]),
            ArrowOp::Curve(af.to_vec()),
        ],
    )
}

/// C: `arrow_length` (arrows.c:253-280) — the summed length of every head in
/// `flag`.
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

/// `arrow_length`'s per-head summand (the Arrowtypes[] `len` entry).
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

/// C: `arrow_length_tee` (arrows.c) — the nominal length plus the polygon
/// overlap at both ends (C re-tests `at_start` for the end term — bug-for-bug).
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

/// C: `arrow_length_normal` (arrows.c) — the generated outline's overlap
/// correction.
pub fn arrow_length_normal(lenfact: f64, arrowsize: f64, penwidth: f64) -> f64 {
    arrow_length_normal_flagged(lenfact, arrowsize, penwidth, ARR_TYPE_NORM)
}

/// [`arrow_length_normal`] with the head's own modifier bits (`flag & 0xFF`).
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
    let overlap = if flag & ARR_MOD_INV != 0 { overlap_at_tip } else { overlap_at_base };
    full_length - overlap
}

/// C: `arrow_length_crow` (arrows.c).
pub fn arrow_length_crow(lenfact: f64, arrowsize: f64, penwidth: f64) -> f64 {
    arrow_length_crow_flagged(lenfact, arrowsize, penwidth, ARR_TYPE_CROW)
}

/// [`arrow_length_crow`] with the head's own modifier bits.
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
    let overlap = if flag & ARR_MOD_INV != 0 { overlap_at_base } else { overlap_at_tip };
    full_length - overlap
}

/// C: `arrow_length_diamond` (arrows.c).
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

/// C: `arrow_gen_type` (arrows.c:1121-1134) — one head's geometry, scaled by
/// the type's `lenfact · arrowsize`.
pub fn arrow_gen_type(p: Pt, u: Pt, arrowsize: f64, penwidth: f64, flag: u32) -> (Pt, Vec<ArrowOp>) {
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

/// C: `arrow_gen` (arrows.c:1145-1180) — the whole head stack, drawing ops
/// only (the caller supplies the arrow style: C resets to
/// `defaultlinestyle` and sets the penwidth first).
pub fn arrow_gen(
    mut p: Pt,
    mut u: Pt,
    arrowsize: f64,
    penwidth: f64,
    flag: u32,
) -> Vec<ArrowOp> {
    let mut ops = Vec::new();
    // generate arrowhead vector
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
