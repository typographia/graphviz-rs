//! The self-arc router family — `lib/common/splines.c`'s `makeSelfEdge`
use crate::cgraph::model::Bezier;
use crate::common::spline::{EndShape, clip_and_install};
pub type Pt = (f64, f64);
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
pub fn self_left(
    coord: Pt,
    lw: f64,
    shape: &EndShape<'_>,
    tail_port: &crate::common::shape::Port,
    head_port: &crate::common::shape::Port,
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
            &points, shape, shape, np, np, tail_port, head_port, flags[i].0, flags[i].1, penwidth,
            penwidth, arrowsize, arrowsize, bb, false,
        ));
    }
    (out, label_positions)
}
pub fn self_top(
    coord: Pt,
    lw: f64,
    rw: f64,
    ht: f64,
    shape: &EndShape<'_>,
    tail_port: &crate::common::shape::Port,
    head_port: &crate::common::shape::Port,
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
            &points, shape, shape, np, np, tail_port, head_port, flags[i].0, flags[i].1, penwidth,
            penwidth, arrowsize, arrowsize, bb, false,
        ));
    }
    (out, label_positions)
}
pub fn self_bottom(
    coord: Pt,
    ht: f64,
    shape: &EndShape<'_>,
    tail_port: &crate::common::shape::Port,
    head_port: &crate::common::shape::Port,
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
            &points, shape, shape, np, np, tail_port, head_port, flags[i].0, flags[i].1, penwidth,
            penwidth, arrowsize, arrowsize, bb, false,
        ));
    }
    (out, label_positions)
}
pub struct SelfArcParams<'a> {
    pub coord: Pt,
    pub lw: f64,
    pub rw: f64,
    pub ht: f64,
    pub shape: &'a EndShape<'a>,
    pub member_flags: &'a [(u32, u32)],
    pub cnt: usize,
    pub stepx: f64,
    pub penwidth: f64,
    pub arrowsize: f64,
    pub label_sizes: &'a [Option<(f64, f64)>],
}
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
pub fn self_right(
    coord: Pt,
    rw: f64,
    shape: &EndShape<'_>,
    tail_port: &crate::common::shape::Port,
    head_port: &crate::common::shape::Port,
    flags: &[(u32, u32)],
    #[allow(
        unused_variables,
        reason = "C parity: the binding exists in C's control flow"
    )]
    cnt: usize,
    stepx: f64,
    penwidth: f64,
    arrowsize: f64,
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
        let mut label_pos = None;
        if let Some(width) = label_sizes.get(i).copied().flatten().map(|d| d.0) {
            label_pos = Some((np.0 + dx + width / 2.0, np.1));
            if width > stepx {
                dx += width - stepx;
            }
        }
        label_positions.push(label_pos);
        let bz = clip_and_install(
            &points, shape, shape, np, np, tail_port, head_port, flags[i].0, flags[i].1, penwidth,
            penwidth, arrowsize, arrowsize, bb, false,
        );
        out.push(bz);
    }
    (out, label_positions)
}
