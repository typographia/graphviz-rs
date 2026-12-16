//! Bézier evaluation and the boundary bisection — `Bezier` (utils.c,
use super::Pt;
pub fn bezier(v: &[Pt; 4], t: f64) -> ([Pt; 4], [Pt; 4]) {
    let mut vtemp = [[(0.0, 0.0); 4]; 4];
    vtemp[0].copy_from_slice(&v[..4]);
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
fn pt_to_line2(a: Pt, b: Pt, p: Pt) -> f64 {
    const SMALL: f64 = 0.0000000001;
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let mut a2 = (p.1 - a.1) * dx - (p.0 - a.0) * dy;
    a2 *= a2;
    if a2 < SMALL {
        return 0.0;
    }
    a2 / (dx * dx + dy * dy)
}
pub(crate) fn check_control_points(cp: &[Pt; 4]) -> bool {
    const HW: f64 = 2.0;
    let dis1 = pt_to_line2(cp[0], cp[3], cp[1]);
    let dis2 = pt_to_line2(cp[0], cp[3], cp[2]);
    dis1 < HW * HW && dis2 < HW * HW
}
pub fn update_bb_bz(bb: &mut (Pt, Pt), cp: &[Pt; 4]) {
    let outside = cp
        .iter()
        .any(|p| p.0 > bb.1.0 || p.0 < bb.0.0 || p.1 > bb.1.1 || p.1 < bb.0.1);
    if !outside {
        return;
    }
    if check_control_points(cp) {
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
        let (left, right) = bezier(cp, 0.5);
        update_bb_bz(bb, &left);
        update_bb_bz(bb, &right);
    }
}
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
pub fn shape_clip(inside: Option<&dyn Fn(Pt) -> bool>, coord: Pt, curve: &mut [Pt; 4]) {
    let Some(inside) = inside else {
        return;
    };
    let left_inside = inside((curve[0].0 - coord.0, curve[0].1 - coord.1));
    shape_clip0(inside, coord, curve, left_inside);
}
