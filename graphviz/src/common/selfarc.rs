//! The self-arc router family — `lib/common/splines.c`'s `makeSelfEdge`
//! dispatch and its four routers (`selfRight`/`selfLeft`/`selfTop`/
//! `selfBottom`, splines.c:807-1200) plus `convert_sides_to_points`
//! (:772-803).  Moved verbatim from `rich/spline.rs` at W4 (the T2 ledger
//! item 9 precedent): the twopi engine is the neato family's first
//! `makeSelfArcs` consumer and engines depend downward only (design §5) —
//! rich re-exports the family, so the nop render path keeps its calls.
//!
//! Every function is engine-parameterized (coords, shapes, ports, label
//! dims, the caller's bb accumulator); nothing here reads rich state.

use crate::cgraph::model::Bezier;
use crate::common::spline::{clip_and_install, EndShape};

/// The port's spline point pair.
pub type Pt = (f64, f64);


/// C: `convert_sides_to_points` (splines.c:772-803) — the port sides mapped to
/// the two-digit node-point pair code the self-arc routers switch on
/// (`vertices` is the cumulative side value of each of the eight node points).
pub fn convert_sides_to_points(tail_side: u8, head_side: u8) -> i32 {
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
pub fn self_left(
    coord: Pt,
    lw: f64,
    shape: &EndShape<'_>,
    tail_port: &crate::common::shape::Port,
    head_port: &crate::common::shape::Port,
    // each member's own `arrow_flags(e)` pair, in chain order — C's
    // `clip_and_install` resolves them per member, not per chain
    flags: &[(u32, u32)],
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
            &points,
            shape,
            shape,
            np,
            np,
            tail_port,
            head_port,
            flags[i].0,
            flags[i].1,
            penwidth,
            penwidth,
            arrowsize, arrowsize, bb, false,
        ));
    }
    (out, label_positions)
}

/// C: `selfTop` (splines.c:877-983) — the arc over the node's top.
#[allow(clippy::too_many_arguments)]
pub fn self_top(
    coord: Pt,
    lw: f64,
    rw: f64,
    ht: f64,
    shape: &EndShape<'_>,
    tail_port: &crate::common::shape::Port,
    head_port: &crate::common::shape::Port,
    // each member's own `arrow_flags(e)` pair, in chain order — C's
    // `clip_and_install` resolves them per member, not per chain
    flags: &[(u32, u32)],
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
            &points,
            shape,
            shape,
            np,
            np,
            tail_port,
            head_port,
            flags[i].0,
            flags[i].1,
            penwidth,
            penwidth,
            arrowsize, arrowsize, bb, false,
        ));
    }
    (out, label_positions)
}

/// C: `selfBottom` (splines.c:807-876) — the arc under the node's bottom.
#[allow(clippy::too_many_arguments)]
pub fn self_bottom(
    coord: Pt,
    ht: f64,
    shape: &EndShape<'_>,
    tail_port: &crate::common::shape::Port,
    head_port: &crate::common::shape::Port,
    // each member's own `arrow_flags(e)` pair, in chain order — C's
    // `clip_and_install` resolves them per member, not per chain
    flags: &[(u32, u32)],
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
            &points,
            shape,
            shape,
            np,
            np,
            tail_port,
            head_port,
            flags[i].0,
            flags[i].1,
            penwidth,
            penwidth,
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
    /// each member's own `arrow_flags(e)` pair, in chain order
    pub member_flags: &'a [(u32, u32)],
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
            p.member_flags,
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
                p.member_flags,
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
                p.member_flags,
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
            p.member_flags,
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
            p.member_flags,
            p.cnt,
            p.stepx,
            p.penwidth,
            p.arrowsize,
            p.label_sizes,
            bb,
        )
    }
}

/// C: `selfRight` (splines.c:984-1053) — a self-loop on the node's right
/// (the no-ports case).  Returns one bezier per parallel edge plus each
/// member's label position, if any.
#[allow(clippy::too_many_arguments)]
pub fn self_right(
    coord: Pt,
    rw: f64,
    shape: &EndShape<'_>,
    tail_port: &crate::common::shape::Port,
    head_port: &crate::common::shape::Port,
    // each member's own `arrow_flags(e)` pair, in chain order — C's
    // `clip_and_install` resolves them per member, not per chain
    flags: &[(u32, u32)],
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
        let bz = clip_and_install(
            &points,
            shape,
            shape,
            np,
            np,
            tail_port,
            head_port,
            flags[i].0,
            flags[i].1,
            penwidth,
            penwidth,
            arrowsize, arrowsize, bb, false,
        );
        out.push(bz);
    }
    (out, label_positions)
}
