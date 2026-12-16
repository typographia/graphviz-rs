//! The spline primitives the nop engine and the renderers share: C's
use crate::cgraph::model::{Bezier, Pt};
use crate::common::shape::{SIDE_BOTTOM, SIDE_LEFT, SIDE_RIGHT, SIDE_TOP};
pub(crate) fn gv_isspace(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C)
}
pub const EDGETYPE_NONE: u16 = 0 << 1;
pub const EDGETYPE_LINE: u16 = 1 << 1;
pub const EDGETYPE_CURVED: u16 = 2 << 1;
pub const EDGETYPE_PLINE: u16 = 3 << 1;
pub const EDGETYPE_ORTHO: u16 = 4 << 1;
pub const EDGETYPE_SPLINE: u16 = 5 << 1;
pub const EDGETYPE_COMPOUND: u16 = 6 << 1;
pub const ARR_TYPE_NONE: u32 = 0;
pub const ARR_TYPE_NORM: u32 = 1;
pub const ARR_TYPE_CROW: u32 = 2;
pub const ARR_TYPE_TEE: u32 = 3;
pub const ARR_TYPE_BOX: u32 = 4;
pub const ARR_TYPE_DIAMOND: u32 = 5;
pub const ARR_TYPE_DOT: u32 = 6;
pub const ARR_TYPE_CURVE: u32 = 7;
pub const ARR_TYPE_GAP: u32 = 8;
pub const ARR_MOD_OPEN: u32 = 1 << 4;
pub const ARR_MOD_INV: u32 = 1 << 5;
pub const ARR_MOD_LEFT: u32 = 1 << 6;
pub const ARR_MOD_RIGHT: u32 = 1 << 7;
const ARROW_SYNONYMS: &[(&str, u32)] = &[("invempty", ARR_TYPE_NORM | ARR_MOD_INV | ARR_MOD_OPEN)];
const ARROW_MODS: &[(&str, u32)] = &[
    ("o", ARR_MOD_OPEN),
    ("r", ARR_MOD_RIGHT),
    ("l", ARR_MOD_LEFT),
    ("e", ARR_MOD_OPEN),
    ("half", ARR_MOD_LEFT),
];
const ARROW_NAMES: &[(&str, u32)] = &[
    ("normal", ARR_TYPE_NORM),
    ("crow", ARR_TYPE_CROW),
    ("tee", ARR_TYPE_TEE),
    ("box", ARR_TYPE_BOX),
    ("diamond", ARR_TYPE_DIAMOND),
    ("dot", ARR_TYPE_DOT),
    ("none", ARR_TYPE_GAP),
    ("inv", ARR_TYPE_NORM | ARR_MOD_INV),
    ("vee", ARR_TYPE_CROW | ARR_MOD_INV),
    ("pen", ARR_TYPE_CROW | ARR_MOD_INV),
    ("mpty", ARR_TYPE_NORM),
    ("curve", ARR_TYPE_CURVE),
    ("icurve", ARR_TYPE_CURVE | ARR_MOD_INV),
];
fn arrow_match_name_frag<'a>(
    name: &'a str,
    names: &[(&str, u32)],
    flag: &mut u32,
) -> Option<&'a str> {
    for (n, t) in names {
        if let Some(rest) = name.strip_prefix(*n) {
            *flag |= *t;
            return Some(rest);
        }
    }
    None
}
fn arrow_match_shape(name: &str) -> (&str, u32) {
    let mut f: u32 = 0;
    let mut rest = name;
    let mut matched = false;
    if let Some(r) = arrow_match_name_frag(name, ARROW_SYNONYMS, &mut f) {
        rest = r;
        matched = true;
    }
    if !matched {
        while let Some(r) = arrow_match_name_frag(rest, ARROW_MODS, &mut f) {
            rest = r;
        }
        if let Some(r) = arrow_match_name_frag(rest, ARROW_NAMES, &mut f) {
            rest = r;
        }
    }
    if f != 0 && f & 0x0F == 0 {
        f |= ARR_TYPE_NORM;
    }
    (rest, f)
}
pub fn arrow_match_name(name: &str) -> u32 {
    arrow_match_name_warned(name).0
}
thread_local! {
static SUPPRESS_ARROW_WARNINGS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
pub fn suppress_arrow_warnings(v: bool) -> bool {
    SUPPRESS_ARROW_WARNINGS.with(|c| c.replace(v))
}
pub fn arrow_match_name_warned(name: &str) -> (u32, Option<String>) {
    let quiet = SUPPRESS_ARROW_WARNINGS.with(|c| c.get());
    let mut flag: u32 = 0;
    let mut rest = name;
    let mut i = 0usize;
    while !rest.is_empty() && i < 4 {
        let (r, mut f) = arrow_match_shape(rest);
        rest = r;
        if f == ARR_TYPE_NONE {
            return (flag, (!quiet).then(|| unknown_arrow_msg(rest)));
        }
        if f == ARR_TYPE_GAP && i == 3 {
            f = ARR_TYPE_NONE;
        }
        if f == ARR_TYPE_GAP && i == 0 && rest.is_empty() {
            f = ARR_TYPE_NONE;
        }
        if f != ARR_TYPE_NONE {
            flag |= f << (i * 8);
            i += 1;
        }
    }
    (flag, None)
}
pub fn arrow_flags(
    directed: bool,
    dir_attr: Option<&str>,
    head_attr: Option<&str>,
    tail_attr: Option<&str>,
) -> (u32, u32) {
    arrow_flags_warned(directed, dir_attr, head_attr, tail_attr).0
}
pub fn arrow_flags_warned(
    directed: bool,
    dir_attr: Option<&str>,
    head_attr: Option<&str>,
    tail_attr: Option<&str>,
) -> ((u32, u32), Option<String>) {
    let mut sflag = ARR_TYPE_NONE;
    let mut eflag = if directed {
        ARR_TYPE_NORM
    } else {
        ARR_TYPE_NONE
    };
    if let Some(dir) = dir_attr
        && !dir.is_empty()
    {
        match dir {
            "forward" => {
                sflag = ARR_TYPE_NONE;
                eflag = ARR_TYPE_NORM;
            }
            "back" => {
                sflag = ARR_TYPE_NORM;
                eflag = ARR_TYPE_NONE;
            }
            "both" => {
                sflag = ARR_TYPE_NORM;
                eflag = ARR_TYPE_NORM;
            }
            "none" => {
                sflag = ARR_TYPE_NONE;
                eflag = ARR_TYPE_NONE;
            }
            _ => {}
        }
    }
    let mut warn: Option<String> = None;
    if eflag == ARR_TYPE_NORM
        && let Some(head) = head_attr
        && !head.is_empty()
    {
        let (f, w) = arrow_match_name_warned(head);
        eflag = f;
        warn = w;
    }
    if sflag == ARR_TYPE_NORM
        && let Some(tail) = tail_attr
        && !tail.is_empty()
    {
        let (f, w) = arrow_match_name_warned(tail);
        sflag = f;
        if warn.is_none() {
            warn = w;
        }
    }
    ((sflag, eflag), warn)
}
fn scan_xy_at(s: &str, at: usize) -> Option<((f64, f64), usize)> {
    let (x, n1) = crate::common::strconv::c_strtod(&s[at..])?;
    if s.as_bytes().get(at + n1) != Some(&b',') {
        return None;
    }
    let (y, n2) = crate::common::strconv::c_strtod(&s[at + n1 + 1..])?;
    Some(((x, y), at + n1 + 1 + n2))
}
fn num_fields(s: &str) -> usize {
    let b = s.as_bytes();
    let mut i = 0usize;
    let mut cnt = 0usize;
    loop {
        while i < b.len() && gv_isspace(b[i]) {
            i += 1;
        }
        let c = b.get(i).copied().unwrap_or(0);
        if c == 0 {
            return cnt;
        }
        cnt += 1;
        while i < b.len() && b[i] != 0 && !gv_isspace(b[i]) && b[i] != b';' {
            i += 1;
        }
        let c = b.get(i).copied().unwrap_or(0);
        if !gv_isspace(c) {
            return cnt;
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserSplineError {
    Empty,
    PointCount,
    Syntax,
}
pub fn parse_user_spline(
    pos: &str,
    sflag: u32,
    eflag: u32,
) -> Result<Vec<Bezier>, UserSplineError> {
    if pos.is_empty() {
        return Err(UserSplineError::Empty);
    }
    let mut out: Vec<Bezier> = Vec::new();
    let mut rest = pos;
    let mut s_anchor = false;
    let mut e_anchor = false;
    let mut sp = (0.0, 0.0);
    let mut ep = (0.0, 0.0);
    loop {
        if rest.as_bytes().first() == Some(&b's')
            && rest.as_bytes().get(1) == Some(&b',')
            && let Some((xy, used)) = scan_xy_at(rest, 2)
        {
            s_anchor = true;
            sp = xy;
            rest = &rest[used..];
        }
        let mut i = 0;
        let b = rest.as_bytes();
        while i < b.len() && gv_isspace(b[i]) {
            i += 1;
        }
        if b.get(i) == Some(&b'e')
            && b.get(i + 1) == Some(&b',')
            && let Some((xy, used)) = scan_xy_at(rest, i + 2)
        {
            e_anchor = true;
            ep = xy;
            rest = &rest[used..];
        }
        let npts = num_fields(rest);
        if npts < 4 || npts % 3 != 1 {
            return Err(UserSplineError::PointCount);
        }
        let mut list: Vec<(f64, f64)> = Vec::with_capacity(npts);
        let mut at = 0usize;
        for _ in 0..npts {
            let Some((xy, used)) = scan_xy_at(rest, at) else {
                return Err(UserSplineError::Syntax);
            };
            list.push(xy);
            at = used;
        }
        let b = rest.as_bytes();
        while at < b.len() && gv_isspace(b[at]) {
            at += 1;
        }
        let more = !matches!(b.get(at), None | Some(0));
        if more {
            rest = &rest[at + 1..];
        }
        let mut newspl = Bezier {
            list,
            sflag: 0,
            eflag: 0,
            sp: (0.0, 0.0),
            ep: (0.0, 0.0),
        };
        if s_anchor {
            newspl.sflag = sflag;
            newspl.sp = sp;
        }
        if e_anchor {
            newspl.eflag = eflag;
            newspl.ep = ep;
        }
        out.push(newspl);
        if !more {
            return Ok(out);
        }
    }
}
pub(crate) const ARROW_LENGTH: f64 = 10.0;
pub const NUMB_OF_ARROW_HEADS: usize = 4;
pub const BITS_PER_ARROW: u32 = 8;
pub const BITS_PER_ARROW_TYPE: u32 = 4;
#[derive(Clone, Copy, Debug)]
pub(crate) struct Triangle {
    pub points: [Pt; 3],
}
pub(crate) fn miter_shape(base_left: Pt, p: Pt, base_right: Pt, penwidth: f64) -> Triangle {
    if (base_left.0 == p.0 && base_left.1 == p.1) || (base_right.0 == p.0 && base_right.1 == p.1) {
        return Triangle { points: [p, p, p] };
    }
    let a = [base_left, p];
    let dxa = a[1].0 - a[0].0;
    let dya = a[1].1 - a[0].1;
    let hypota = f64::hypot(dxa, dya);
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
    let b = [p, base_right];
    let dxb = b[1].0 - b[0].0;
    let dyb = b[1].1 - b[0].1;
    let hypotb = f64::hypot(dxb, dyb);
    let cos_beta = dxb / hypotb;
    let beta = if dyb > 0.0 {
        cos_beta.acos()
    } else {
        -cos_beta.acos()
    };
    let beta_rev = beta - std::f64::consts::PI;
    let theta = beta_rev - alpha
        + if beta_rev - alpha <= -std::f64::consts::PI {
            2.0 * std::f64::consts::PI
        } else {
            0.0
        };
    debug_assert!(
        (0.0..=std::f64::consts::PI).contains(&theta),
        "theta out of range"
    );
    let stroke_miterlimit = 4.0;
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
        return Triangle {
            points: [pbevel, p1, p2],
        };
    }
    let l = penwidth / 2.0 / (theta / 2.0).tan();
    let p3 = (p1.0 + l * cos_alpha, p1.1 + l * sin_alpha);
    Triangle {
        points: [p3, p1, p2],
    }
}
pub(crate) fn arrow_type_normal0(p: Pt, u: Pt, penwidth: f64, flag: u32) -> (Pt, [Pt; 5]) {
    let mut arrowwidth = 0.35;
    if penwidth > 4.0 {
        arrowwidth *= penwidth / 4.0;
    }
    let v = (-u.1 * arrowwidth, u.0 * arrowwidth);
    let mut q = (p.0 + u.0, p.1 + u.1);
    let mut delta_base = (0.0, 0.0);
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
    let mut delta_tip = (0.0, 0.0);
    if u.0 != 0.0 || u.1 != 0.0 {
        let cos_phi = big_p.0 / f64::hypot(big_p.0, big_p.1);
        let sin_phi = big_p.1 / f64::hypot(big_p.0, big_p.1);
        let phi = if big_p.1 > 0.0 {
            cos_phi.acos()
        } else {
            -cos_phi.acos()
        };
        if flag & ARR_MOD_LEFT != 0 {
            let line_join_shape = miter_shape(base_left, big_p, base_right, penwidth);
            let p1 = line_join_shape.points[1];
            let dx_p_p1 = p1.0 - big_p.0;
            let dy_p_p1 = p1.1 - big_p.1;
            let hypot_p_p1 = f64::hypot(dx_p_p1, dy_p_p1);
            let cos_alpha = dx_p_p1 / hypot_p_p1;
            let alpha = if dy_p_p1 > 0.0 {
                cos_alpha.acos()
            } else {
                -cos_alpha.acos()
            };
            let gamma = alpha - phi;
            let delta_tip_length = hypot_p_p1 * gamma.cos();
            delta_tip = (delta_tip_length * cos_phi, delta_tip_length * sin_phi);
        } else if flag & ARR_MOD_RIGHT != 0 {
            let line_join_shape = miter_shape(base_left, big_p, base_right, penwidth);
            let p2 = line_join_shape.points[2];
            let dx_p_p2 = p2.0 - big_p.0;
            let dy_p_p2 = p2.1 - big_p.1;
            let hypot_p_p2 = f64::hypot(dx_p_p2, dy_p_p2);
            let cos_alpha = dx_p_p2 / hypot_p_p2;
            let alpha = if dy_p_p2 > 0.0 {
                cos_alpha.acos()
            } else {
                -cos_alpha.acos()
            };
            let gamma = alpha - phi;
            let delta_tip_length = hypot_p_p2 * gamma.cos();
            delta_tip = (delta_tip_length * cos_phi, delta_tip_length * sin_phi);
        } else {
            let line_join_shape = miter_shape(base_left, big_p, base_right, penwidth);
            let p3 = line_join_shape.points[0];
            delta_tip = (p3.0 - big_p.0, p3.1 - big_p.1);
        }
        delta_base = (penwidth / 2.0 * cos_phi, penwidth / 2.0 * sin_phi);
    }
    let mut a = [(0.0, 0.0); 5];
    let mut p = p;
    if flag & ARR_MOD_INV != 0 {
        p = (p.0 + delta_base.0, p.1 + delta_base.1);
        q = (q.0 + delta_base.0, q.1 + delta_base.1);
        a[0] = p;
        a[4] = p;
        a[1] = (p.0 - v.0, p.1 - v.1);
        a[2] = q;
        a[3] = (p.0 + v.0, p.1 + v.1);
        q.0 += delta_tip.0;
        q.1 += delta_tip.1;
    } else {
        p = (p.0 - delta_tip.0, p.1 - delta_tip.1);
        q = (q.0 - delta_tip.0, q.1 - delta_tip.1);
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
pub(crate) fn arrow_type_crow0(
    p: Pt,
    u: Pt,
    arrowsize: f64,
    penwidth: f64,
    flag: u32,
) -> (Pt, [Pt; 9]) {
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
    let mut delta_base = (0.0, 0.0);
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
    let mut delta_tip = (0.0, 0.0);
    if u.0 != 0.0 || u.1 != 0.0 {
        let cos_phi = big_p.0 / f64::hypot(big_p.0, big_p.1);
        let sin_phi = big_p.1 / f64::hypot(big_p.0, big_p.1);
        let phi = if big_p.1 > 0.0 {
            cos_phi.acos()
        } else {
            -cos_phi.acos()
        };
        if (flag & ARR_MOD_LEFT != 0 && flag & ARR_MOD_INV != 0)
            || (flag & ARR_MOD_RIGHT != 0 && flag & ARR_MOD_INV == 0)
        {
            let line_join_shape = miter_shape(base_left, big_p, base_right, penwidth);
            let p2 = line_join_shape.points[2];
            let dx_p_p2 = p2.0 - big_p.0;
            let dy_p_p2 = p2.1 - big_p.1;
            let hypot_p_p2 = f64::hypot(dx_p_p2, dy_p_p2);
            let cos_alpha = dx_p_p2 / hypot_p_p2;
            let alpha = if dy_p_p2 > 0.0 {
                cos_alpha.acos()
            } else {
                -cos_alpha.acos()
            };
            let gamma = alpha - phi;
            let delta_tip_length = hypot_p_p2 * gamma.cos();
            delta_tip = (delta_tip_length * cos_phi, delta_tip_length * sin_phi);
        } else if (flag & ARR_MOD_LEFT != 0 && flag & ARR_MOD_INV == 0)
            || (flag & ARR_MOD_RIGHT != 0 && flag & ARR_MOD_INV != 0)
        {
            let line_join_shape = miter_shape(base_left, big_p, base_right, penwidth);
            let p1 = line_join_shape.points[1];
            let dx_p_p1 = p1.0 - big_p.0;
            let dy_p_p1 = p1.1 - big_p.1;
            let hypot_p_p1 = f64::hypot(dx_p_p1, dy_p_p1);
            let cos_alpha = dx_p_p1 / hypot_p_p1;
            let alpha = if dy_p_p1 > 0.0 {
                cos_alpha.acos()
            } else {
                -cos_alpha.acos()
            };
            let gamma = alpha - phi;
            let delta_tip_length = hypot_p_p1 * gamma.cos();
            delta_tip = (delta_tip_length * cos_phi, delta_tip_length * sin_phi);
        } else {
            let line_join_shape = miter_shape(base_left, big_p, base_right, penwidth);
            let p3 = line_join_shape.points[0];
            delta_tip = (p3.0 - big_p.0, p3.1 - big_p.1);
        }
        if flag & ARR_MOD_INV != 0 {
            delta_base = (penwidth / 2.0 * cos_phi, penwidth / 2.0 * sin_phi);
        } else {
            let toe_base_left = (m.0 - q.0 + w.0, m.1 - q.1 + w.1);
            let toe_base_right = origin;
            let toe_p = (v.0 - u.0, v.1 - u.1);
            let toe_line_join_shape = miter_shape(toe_base_left, toe_p, toe_base_right, penwidth);
            let p1 = toe_line_join_shape.points[1];
            let dx_p_p1 = p1.0 - toe_p.0;
            let dy_p_p1 = p1.1 - toe_p.1;
            let hypot_p_p1 = f64::hypot(dx_p_p1, dy_p_p1);
            let cos_alpha = dx_p_p1 / hypot_p_p1;
            let alpha = if dy_p_p1 > 0.0 {
                cos_alpha.acos()
            } else {
                -cos_alpha.acos()
            };
            let gamma = alpha - phi;
            let delta_tip_length = -hypot_p_p1 * gamma.cos();
            delta_base = (delta_tip_length * cos_phi, delta_tip_length * sin_phi);
        }
    }
    let mut a = [(0.0, 0.0); 9];
    let mut p = p;
    if flag & ARR_MOD_INV != 0 {
        p = (p.0 - delta_tip.0, p.1 - delta_tip.1);
        q = (q.0 - delta_tip.0, q.1 - delta_tip.1);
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
        p = (p.0 + delta_base.0, p.1 + delta_base.1);
        q = (q.0 + delta_base.0, q.1 + delta_base.1);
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
    (q, a)
}
pub(crate) fn arrow_type_diamond0(p: Pt, u: Pt, penwidth: f64, flag: u32) -> (Pt, [Pt; 5]) {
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
    let big_p = tip;
    let line_join_shape = miter_shape(base_left, big_p, base_right, penwidth);
    let p3 = line_join_shape.points[0];
    let delta = (p3.0 - big_p.0, p3.1 - big_p.1);
    let p = (p.0 - delta.0, p.1 - delta.1);
    r = (r.0 - delta.0, r.1 - delta.1);
    q = (q.0 - delta.0, q.1 - delta.1);
    let mut a = [(0.0, 0.0); 5];
    a[0] = q;
    a[4] = q;
    a[1] = (r.0 + v.0, r.1 + v.1);
    a[2] = p;
    a[3] = (r.0 - v.0, r.1 - v.1);
    q = (q.0 - delta.0, q.1 - delta.1);
    (q, a)
}
fn arrow_length_generic(lenfact: f64, arrowsize: f64, _penwidth: f64, _flag: u32) -> f64 {
    lenfact * arrowsize * ARROW_LENGTH
}
fn arrow_length_normal(lenfact: f64, arrowsize: f64, penwidth: f64, flag: u32) -> f64 {
    let p = (0.0, 0.0);
    let u = (lenfact * arrowsize * ARROW_LENGTH, 0.0);
    let (q, a) = arrow_type_normal0(p, u, penwidth, flag);
    let base1 = a[1];
    let base2 = a[3];
    let tip = a[2];
    let full_length = q.0;
    debug_assert!(full_length > 0.0, "non-positive full length");
    let nominal_length = (base1.0 - tip.0).abs();
    let nominal_base_width = base2.1 - base1.1;
    debug_assert!(nominal_base_width > 0.0, "non-positive nominal base width");
    let full_base_width = nominal_base_width * full_length / nominal_length;
    debug_assert!(full_base_width > 0.0, "non-positive full base width");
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
fn arrow_length_tee(lenfact: f64, arrowsize: f64, penwidth: f64, _flag: u32) -> f64 {
    let nominal_length = lenfact * arrowsize * ARROW_LENGTH;
    let mut length = nominal_length;
    let polygon_extend_over_polyline_at_start = penwidth / 2.0 - (1.0 - 0.6) * nominal_length;
    if polygon_extend_over_polyline_at_start > 0.0 {
        length += polygon_extend_over_polyline_at_start;
    }
    let polygon_extend_over_polyline_at_end = penwidth / 2.0 - 0.2 * nominal_length;
    if polygon_extend_over_polyline_at_start > 0.0 {
        length += polygon_extend_over_polyline_at_end;
    }
    length
}
fn arrow_length_box(lenfact: f64, arrowsize: f64, penwidth: f64, _flag: u32) -> f64 {
    lenfact * arrowsize * ARROW_LENGTH + penwidth / 2.0
}
fn arrow_length_diamond(lenfact: f64, arrowsize: f64, penwidth: f64, flag: u32) -> f64 {
    let p = (0.0, 0.0);
    let u = (lenfact * arrowsize * ARROW_LENGTH, 0.0);
    let (q, a) = arrow_type_diamond0(p, u, penwidth, flag);
    let base1 = a[3];
    let base2 = a[1];
    let tip = a[2];
    let full_length = q.0 / 2.0;
    debug_assert!(full_length > 0.0, "non-positive full length");
    let nominal_length = (base1.0 - tip.0).abs();
    let nominal_base_width = base2.1 - base1.1;
    debug_assert!(nominal_base_width > 0.0, "non-positive nominal base width");
    let full_base_width = nominal_base_width * full_length / nominal_length;
    debug_assert!(full_base_width > 0.0, "non-positive full base width");
    let length_where_width_is_penwidth = full_length * penwidth / full_base_width;
    let overlap_at_tip = length_where_width_is_penwidth;
    let overlap = overlap_at_tip;
    2.0 * full_length - overlap
}
fn arrow_length_dot(lenfact: f64, arrowsize: f64, penwidth: f64, _flag: u32) -> f64 {
    lenfact * arrowsize * ARROW_LENGTH + penwidth
}
fn arrow_length_curve(lenfact: f64, arrowsize: f64, penwidth: f64, _flag: u32) -> f64 {
    lenfact * arrowsize * ARROW_LENGTH + penwidth / 2.0
}
fn arrow_length_crow(lenfact: f64, arrowsize: f64, penwidth: f64, flag: u32) -> f64 {
    let p = (0.0, 0.0);
    let u = (lenfact * arrowsize * ARROW_LENGTH, 0.0);
    let (q, a) = arrow_type_crow0(p, u, arrowsize, penwidth, flag);
    let base1 = a[1];
    let base2 = a[7];
    let tip = a[0];
    let shaft1 = a[3];
    let full_length = q.0;
    debug_assert!(full_length > 0.0, "non-positive full length");
    let full_length_without_shaft = full_length - (base1.0 - shaft1.0);
    debug_assert!(
        full_length_without_shaft > 0.0,
        "non-positive full length without shaft"
    );
    let nominal_length = (base1.0 - tip.0).abs();
    let nominal_base_width = base2.1 - base1.1;
    debug_assert!(nominal_base_width > 0.0, "non-positive nominal base width");
    let full_base_width = nominal_base_width * full_length_without_shaft / nominal_length;
    debug_assert!(full_base_width > 0.0, "non-positive full base width");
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
type ArrowLenFn = fn(f64, f64, f64, u32) -> f64;
const ARROWTYPES: &[(u32, f64, ArrowLenFn)] = &[
    (ARR_TYPE_NORM, 1.0, arrow_length_normal),
    (ARR_TYPE_CROW, 1.0, arrow_length_crow),
    (ARR_TYPE_TEE, 0.5, arrow_length_tee),
    (ARR_TYPE_BOX, 1.0, arrow_length_box),
    (ARR_TYPE_DIAMOND, 1.2, arrow_length_diamond),
    (ARR_TYPE_DOT, 0.8, arrow_length_dot),
    (ARR_TYPE_CURVE, 1.0, arrow_length_curve),
    (ARR_TYPE_GAP, 0.5, arrow_length_generic),
];
pub(crate) fn arrow_length(penwidth: f64, arrowsize: f64, flag: u32) -> f64 {
    let mut length = 0.0;
    if arrowsize == 0.0 {
        return 0.0;
    }
    for i in 0..NUMB_OF_ARROW_HEADS {
        let f = (flag >> (i as u32 * BITS_PER_ARROW)) & ((1 << BITS_PER_ARROW_TYPE) - 1);
        for arrowtype in ARROWTYPES {
            if f == arrowtype.0 {
                let arrow_flag =
                    (flag >> (i as u32 * BITS_PER_ARROW)) & ((1 << BITS_PER_ARROW) - 1);
                length += (arrowtype.2)(arrowtype.1, arrowsize, penwidth, arrow_flag);
                break;
            }
        }
    }
    length
}
pub const MILLIPOINT: f64 = 0.001;
fn dist(p: Pt, q: Pt) -> f64 {
    let dx = p.0 - q.0;
    let dy = p.1 - q.1;
    (dx * dx + dy * dy).sqrt()
}
fn approx_eqpt(p: Pt, q: Pt, eps: f64) -> bool {
    dist(p, q) <= eps
}
pub enum EndShape<'a> {
    Poly(
        &'a crate::common::shape::PolyInfo,
        &'a crate::common::shape::NodeDims,
        u8,
    ),
    Record(&'a crate::common::shape::Field, f64, u8),
    Epsf(&'a crate::common::shape::NodeDims, u8),
    None,
}
fn has_shape(shape: &EndShape<'_>) -> bool {
    !matches!(shape, EndShape::None)
}
fn inside_test(shape: &EndShape<'_>, bp: Option<&(Pt, Pt)>, p: Pt) -> bool {
    match shape {
        EndShape::Poly(info, nd, rankdir) => {
            crate::common::shape::poly_inside_rankdir(info, nd, bp, p, *rankdir)
        }
        EndShape::Record(root, pw, rankdir) => {
            crate::common::shape::record_inside_rankdir(root, bp.copied(), *pw, p, *rankdir)
        }
        EndShape::Epsf(dims, rankdir) => {
            crate::common::shape::epsf_inside_rankdir(dims, p, *rankdir)
        }
        EndShape::None => false,
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BezierEnds {
    pub sflag: u32,
    pub eflag: u32,
    pub sp: Pt,
    pub ep: Pt,
}
pub fn arrow_start_clip(
    penwidth: f64,
    arrowsize: f64,
    ps: &mut [Pt],
    startp: usize,
    endp: usize,
    spl: &mut BezierEnds,
    sflag: u32,
) -> usize {
    let slen = arrow_length(penwidth, arrowsize, sflag);
    spl.sflag = sflag;
    spl.sp = ps[startp];
    let mut startp = startp;
    if endp > startp && dist(ps[startp], ps[startp + 3]) < slen {
        startp += 3;
    }
    let mut sp = [ps[startp + 3], ps[startp + 2], ps[startp + 1], spl.sp];
    if slen > 0.0 {
        let sp0 = spl.sp;
        crate::common::shape::bezier::bezier_clip(&|p| dist(p, sp0) <= slen, &mut sp, false);
    }
    ps[startp] = sp[3];
    ps[startp + 1] = sp[2];
    ps[startp + 2] = sp[1];
    ps[startp + 3] = sp[0];
    startp
}
pub fn arrow_end_clip(
    penwidth: f64,
    arrowsize: f64,
    ps: &mut [Pt],
    startp: usize,
    endp: usize,
    spl: &mut BezierEnds,
    eflag: u32,
) -> usize {
    let elen = arrow_length(penwidth, arrowsize, eflag);
    spl.eflag = eflag;
    spl.ep = ps[endp + 3];
    let mut endp = endp;
    if endp > startp && dist(ps[endp], ps[endp + 3]) < elen {
        endp -= 3;
    }
    let mut sp = [spl.ep, ps[endp + 2], ps[endp + 1], ps[endp]];
    if elen > 0.0 {
        let ep = spl.ep;
        crate::common::shape::bezier::bezier_clip(&|p| dist(p, ep) <= elen, &mut sp, true);
    }
    ps[endp] = sp[3];
    ps[endp + 1] = sp[2];
    ps[endp + 2] = sp[1];
    ps[endp + 3] = sp[0];
    endp
}
fn shape_clip0(inside: &dyn Fn(Pt) -> bool, coord: Pt, curve: &mut [Pt; 4], left_inside: bool) {
    crate::common::shape::bezier::shape_clip0(inside, coord, curve, left_inside)
}
pub fn clip_and_install(
    ps: &[Pt],
    tail_shape: &EndShape<'_>,
    head_shape: &EndShape<'_>,
    tail_coord: Pt,
    head_coord: Pt,
    tail_port: &crate::common::shape::Port,
    head_port: &crate::common::shape::Port,
    sflag0: u32,
    eflag0: u32,
    tail_penwidth: f64,
    head_penwidth: f64,
    tail_arrowsize: f64,
    head_arrowsize: f64,
    bb: &mut (Pt, Pt),
    ortho: bool,
) -> Bezier {
    let pn = ps.len();
    let mut ps = ps.to_vec();
    let mut ends = BezierEnds::default();
    let start;
    let end;
    if tail_port.clip && has_shape(tail_shape) {
        let bp = tail_port.bp.as_ref();
        let test = |p: Pt| inside_test(tail_shape, bp, p);
        let mut s = 0usize;
        while s < pn.saturating_sub(4) {
            let p2 = (ps[s + 3].0 - tail_coord.0, ps[s + 3].1 - tail_coord.1);
            if !test(p2) {
                break;
            }
            s += 3;
        }
        let mut seg = [ps[s], ps[s + 1], ps[s + 2], ps[s + 3]];
        shape_clip0(&test, tail_coord, &mut seg, true);
        ps[s..s + 4].copy_from_slice(&seg);
        start = s;
    } else {
        start = 0;
    }
    if head_port.clip && has_shape(head_shape) {
        let bp = head_port.bp.as_ref();
        let test = |p: Pt| inside_test(head_shape, bp, p);
        let mut e = pn.saturating_sub(4);
        while e > 0 {
            let p2 = (ps[e].0 - head_coord.0, ps[e].1 - head_coord.1);
            if !test(p2) {
                break;
            }
            e -= 3;
        }
        let mut seg = [ps[e], ps[e + 1], ps[e + 2], ps[e + 3]];
        shape_clip0(&test, head_coord, &mut seg, false);
        ps[e..e + 4].copy_from_slice(&seg);
        end = e;
    } else {
        end = pn.saturating_sub(4);
    }
    let mut start = start;
    let mut end = end;
    while start < pn.saturating_sub(4) {
        if !approx_eqpt(ps[start], ps[start + 3], MILLIPOINT) {
            break;
        }
        start += 3;
    }
    while end > 0 {
        if !approx_eqpt(ps[end], ps[end + 3], MILLIPOINT) {
            break;
        }
        end -= 3;
    }
    if ortho {
        arrow_ortho_clip(
            tail_penwidth.max(head_penwidth),
            tail_arrowsize.max(head_arrowsize),
            &mut ps,
            start,
            end,
            &mut ends,
            sflag0,
            eflag0,
        );
    } else {
        if sflag0 != 0 {
            start = arrow_start_clip(
                tail_penwidth,
                tail_arrowsize,
                &mut ps,
                start,
                end,
                &mut ends,
                sflag0,
            );
        }
        if eflag0 != 0 {
            end = arrow_end_clip(
                head_penwidth,
                head_arrowsize,
                &mut ps,
                start,
                end,
                &mut ends,
                eflag0,
            );
        }
    }
    let mut list: Vec<Pt> = Vec::new();
    let mut i = start;
    while i < end + 4 {
        list.push(ps[i]);
        let j = i + 1;
        if j >= end + 4 {
            break;
        }
        list.push(ps[j]);
        list.push(ps[j + 1]);
        let cp = [ps[i], ps[j], ps[j + 1], ps[j + 2]];
        crate::common::shape::bezier::update_bb_bz(bb, &cp);
        i = j + 2;
    }
    Bezier {
        list,
        sflag: ends.sflag,
        eflag: ends.eflag,
        sp: ends.sp,
        ep: ends.ep,
    }
}
pub const SELF_EDGE_SIZE: f64 = 18.0;
pub struct SelfArc {
    pub tp: Pt,
    pub hp: Pt,
    pub np: Pt,
    pub lw: f64,
    pub rw: f64,
    pub ht: f64,
    pub tail_side: u8,
    pub head_side: u8,
    pub flip: bool,
    pub label_dimen: Option<Pt>,
    pub label_pos: Option<Pt>,
}
fn convert_sides_to_points(tail_side: u8, head_side: u8) -> i32 {
    const VERTICES: [u8; 8] = [12, 4, 6, 2, 3, 1, 9, 8];
    let head_i = VERTICES.iter().position(|&v| v == head_side);
    let tail_i = VERTICES.iter().position(|&v| v == tail_side);
    match (tail_i, head_i) {
        (Some(t), Some(h)) => ((t + 1) * 10 + (h + 1)) as i32,
        _ => 0,
    }
}
pub fn make_self_edge(
    arcs: &mut [SelfArc],
    sizex: f64,
    sizey: f64,
    clip: &mut dyn FnMut(usize, [Pt; 7]),
) {
    let cnt = arcs.len();
    let e0_side_t = arcs[0].tail_side;
    let e0_side_h = arcs[0].head_side;
    let portless = e0_side_t == 0 && e0_side_h == 0;
    if portless
        || (e0_side_t & SIDE_LEFT == 0
            && e0_side_h & SIDE_LEFT == 0
            && (e0_side_t != e0_side_h || e0_side_t & (SIDE_TOP | SIDE_BOTTOM) == 0))
    {
        self_right(arcs, cnt, sizex, sizey, clip);
    } else if e0_side_t & SIDE_LEFT != 0 || e0_side_h & SIDE_LEFT != 0 {
        if e0_side_t & SIDE_RIGHT != 0 || e0_side_h & SIDE_RIGHT != 0 {
            self_top(arcs, cnt, sizex, sizey, clip);
        } else {
            self_left(arcs, cnt, sizex, sizey, clip);
        }
    } else if e0_side_t & SIDE_TOP != 0 {
        self_top(arcs, cnt, sizex, sizey, clip);
    } else if e0_side_t & SIDE_BOTTOM != 0 {
        self_bottom(arcs, cnt, sizex, sizey, clip);
    } else {
        unreachable!("makeSelfEdge dispatch (splines.c:1195 assert(0))");
    }
}
fn self_right(
    arcs: &mut [SelfArc],
    cnt: usize,
    stepx: f64,
    sizey: f64,
    clip: &mut dyn FnMut(usize, [Pt; 7]),
) {
    let (a0_np, a0_tp, a0_hp, a0_rw, a0_tp_s, a0_hp_s) = (
        arcs[0].np,
        arcs[0].tp,
        arcs[0].hp,
        arcs[0].rw,
        arcs[0].tail_side,
        arcs[0].head_side,
    );
    let stepy = (sizey / 2.0 / cnt as f64).max(2.0);
    let np = a0_np;
    let (tp, hp) = (a0_tp, a0_hp);
    let mut sgn = if tp.1 >= hp.1 { 1.0 } else { -1.0 };
    let mut dx = a0_rw;
    let mut dy = 0.0f64;
    let pair = convert_sides_to_points(a0_tp_s, a0_hp_s);
    if (pair == 32 || pair == 65) && tp.1 == hp.1 {
        sgn = -sgn;
    }
    let mut tx = dx.min(3.0 * (np.0 + dx - tp.0));
    let mut hx = dx.min(3.0 * (np.0 + dx - hp.0));
    for (i, arc) in arcs.iter_mut().enumerate() {
        let (tp, hp) = (arc.tp, arc.hp);
        dx += stepx;
        tx += stepx;
        hx += stepx;
        dy += sgn * stepy;
        let points: [Pt; 7] = [
            tp,
            (tp.0 + tx / 3.0, tp.1 + dy),
            (np.0 + dx, tp.1 + dy),
            (np.0 + dx, (tp.1 + hp.1) / 2.0),
            (np.0 + dx, hp.1 - dy),
            (hp.0 + hx / 3.0, hp.1 - dy),
            hp,
        ];
        if let Some(dim) = arc.label_dimen {
            let width = if arc.flip { dim.1 } else { dim.0 };
            arc.label_pos = Some((np.0 + dx + width / 2.0, np.1));
            if width > stepx {
                dx += width - stepx;
            }
        }
        clip(i, points);
    }
}
fn self_left(
    arcs: &mut [SelfArc],
    cnt: usize,
    stepx: f64,
    sizey: f64,
    clip: &mut dyn FnMut(usize, [Pt; 7]),
) {
    let a0 = &arcs[0];
    let stepy = (sizey / 2.0 / cnt as f64).max(2.0);
    let np = a0.np;
    let (tp, hp) = (a0.tp, a0.hp);
    let mut sgn = if tp.1 >= hp.1 { 1.0 } else { -1.0 };
    let mut dx = a0.lw;
    let mut dy = 0.0f64;
    let pair = convert_sides_to_points(a0.tail_side, a0.head_side);
    if (pair == 12 || pair == 67) && tp.1 == hp.1 {
        sgn = -sgn;
    }
    let mut tx = dx.min(3.0 * (tp.0 + dx - np.0));
    let mut hx = dx.min(3.0 * (hp.0 + dx - np.0));
    for (i, arc) in arcs.iter_mut().enumerate() {
        let (tp, hp) = (arc.tp, arc.hp);
        dx += stepx;
        tx += stepx;
        hx += stepx;
        dy += sgn * stepy;
        let points: [Pt; 7] = [
            tp,
            (tp.0 - tx / 3.0, tp.1 + dy),
            (np.0 - dx, tp.1 + dy),
            (np.0 - dx, (tp.1 + hp.1) / 2.0),
            (np.0 - dx, hp.1 - dy),
            (hp.0 - hx / 3.0, hp.1 - dy),
            hp,
        ];
        if let Some(dim) = arc.label_dimen {
            let width = if arc.flip { dim.1 } else { dim.0 };
            arc.label_pos = Some((np.0 - dx - width / 2.0, np.1));
            if width > stepx {
                dx += width - stepx;
            }
        }
        clip(i, points);
    }
}
fn self_top(
    arcs: &mut [SelfArc],
    cnt: usize,
    sizex: f64,
    stepy: f64,
    clip: &mut dyn FnMut(usize, [Pt; 7]),
) {
    let a0 = &arcs[0];
    let stepx = (sizex / 2.0 / cnt as f64).max(2.0);
    let np = a0.np;
    let (tp, hp) = (a0.tp, a0.hp);
    let sgn = if tp.0 >= hp.0 { 1.0 } else { -1.0 };
    let mut dy = a0.ht / 2.0;
    let mut dx = 0.0f64;
    let pair = convert_sides_to_points(a0.tail_side, a0.head_side);
    match pair {
        15 => dx = sgn * (a0.rw - (hp.0 - np.0) + stepx),
        38 => dx = sgn * (a0.lw - (np.0 - hp.0) + stepx),
        41 | 48 => dx = sgn * (a0.rw - (tp.0 - np.0) + stepx),
        14 | 37 | 47 | 51 | 57 | 58 => {
            dx = sgn * ((a0.lw - (np.0 - tp.0) + (a0.rw - (hp.0 - np.0))) / 3.0)
        }
        73 => dx = sgn * (a0.lw - (np.0 - tp.0) + stepx),
        83 => dx = sgn * (a0.lw - (np.0 - tp.0)),
        84 => dx = sgn * ((a0.lw - (np.0 - tp.0) + (a0.rw - (hp.0 - np.0))) / 2.0 + stepx),
        74 | 75 | 85 => {
            dx = sgn * ((a0.lw - (np.0 - tp.0) + (a0.rw - (hp.0 - np.0))) / 2.0 + 2.0 * stepx)
        }
        _ => {}
    }
    let mut ty = dy.min(3.0 * (np.1 + dy - tp.1));
    let mut hy = dy.min(3.0 * (np.1 + dy - hp.1));
    for (i, arc) in arcs.iter_mut().enumerate() {
        let (tp, hp) = (arc.tp, arc.hp);
        dy += stepy;
        ty += stepy;
        hy += stepy;
        dx += sgn * stepx;
        let points: [Pt; 7] = [
            tp,
            (tp.0 + dx, tp.1 + ty / 3.0),
            (tp.0 + dx, np.1 + dy),
            ((tp.0 + hp.0) / 2.0, np.1 + dy),
            (hp.0 - dx, np.1 + dy),
            (hp.0 - dx, hp.1 + hy / 3.0),
            hp,
        ];
        if let Some(dim) = arc.label_dimen {
            let height = if arc.flip { dim.0 } else { dim.1 };
            arc.label_pos = Some((np.0, np.1 + dy + height / 2.0));
            if height > stepy {
                dy += height - stepy;
            }
        }
        clip(i, points);
    }
}
fn self_bottom(
    arcs: &mut [SelfArc],
    cnt: usize,
    sizex: f64,
    stepy: f64,
    clip: &mut dyn FnMut(usize, [Pt; 7]),
) {
    let a0 = &arcs[0];
    let stepx = (sizex / 2.0 / cnt as f64).max(2.0);
    let np = a0.np;
    let (tp, hp) = (a0.tp, a0.hp);
    let mut sgn = if tp.0 >= hp.0 { 1.0 } else { -1.0 };
    let mut dy = a0.ht / 2.0;
    let mut dx = 0.0f64;
    let pair = convert_sides_to_points(a0.tail_side, a0.head_side);
    if pair == 67 {
        sgn = -sgn;
    }
    let mut ty = dy.min(3.0 * (tp.1 + dy - np.1));
    let mut hy = dy.min(3.0 * (hp.1 + dy - np.1));
    for (i, arc) in arcs.iter_mut().enumerate() {
        let (tp, hp) = (arc.tp, arc.hp);
        dy += stepy;
        ty += stepy;
        hy += stepy;
        dx += sgn * stepx;
        let points: [Pt; 7] = [
            tp,
            (tp.0 + dx, tp.1 - ty / 3.0),
            (tp.0 + dx, np.1 - dy),
            ((tp.0 + hp.0) / 2.0, np.1 - dy),
            (hp.0 - dx, np.1 - dy),
            (hp.0 - dx, hp.1 - hy / 3.0),
            hp,
        ];
        if let Some(dim) = arc.label_dimen {
            let height = if arc.flip { dim.0 } else { dim.1 };
            arc.label_pos = Some((np.0, np.1 - dy - height / 2.0));
            if height > stepy {
                dy += height - stepy;
            }
        }
        clip(i, points);
    }
}
pub fn arrow_ortho_clip(
    penwidth: f64,
    arrowsize: f64,
    ps: &mut [Pt],
    startp: usize,
    endp: usize,
    spl: &mut BezierEnds,
    sflag: u32,
    eflag: u32,
) {
    let dist = |p: Pt, q: Pt| ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt();
    if sflag != 0 && eflag != 0 && endp == startp {
        let p = ps[endp];
        let q = ps[endp + 3];
        let mut tlen = arrow_length(penwidth, arrowsize, sflag);
        let mut hlen = arrow_length(penwidth, arrowsize, eflag);
        let d = dist(p, q);
        if hlen + tlen >= d {
            hlen = d / 3.0;
            tlen = d / 3.0;
        }
        let s;
        let t;
        if p.1 == q.1 {
            if p.0 < q.0 {
                t = (q.0 - hlen, p.1);
                s = (p.0 + tlen, p.1);
            } else {
                t = (q.0 + hlen, p.1);
                s = (p.0 - tlen, p.1);
            }
        } else {
            if p.1 < q.1 {
                t = (p.0, q.1 - hlen);
                s = (p.0, p.1 + tlen);
            } else {
                t = (p.0, q.1 + hlen);
                s = (p.0, p.1 - tlen);
            }
        }
        ps[endp] = s;
        ps[endp + 1] = s;
        ps[endp + 2] = t;
        ps[endp + 3] = t;
        spl.sflag = sflag;
        spl.sp = p;
        spl.eflag = eflag;
        spl.ep = q;
        return;
    }
    if eflag != 0 {
        let mut hlen = arrow_length(penwidth, arrowsize, eflag);
        let p = ps[endp];
        let q = ps[endp + 3];
        let d = dist(p, q);
        let maxd = 0.9 * d;
        if hlen >= maxd {
            hlen = maxd;
        }
        let r = if p.1 == q.1 {
            if p.0 < q.0 {
                (q.0 - hlen, p.1)
            } else {
                (q.0 + hlen, p.1)
            }
        } else {
            if p.1 < q.1 {
                (p.0, q.1 - hlen)
            } else {
                (p.0, q.1 + hlen)
            }
        };
        ps[endp + 1] = p;
        ps[endp + 2] = r;
        ps[endp + 3] = r;
        spl.eflag = eflag;
        spl.ep = q;
    }
    if sflag != 0 {
        let mut tlen = arrow_length(penwidth, arrowsize, sflag);
        let p = ps[startp];
        let q = ps[startp + 3];
        let d = dist(p, q);
        let maxd = 0.9 * d;
        if tlen >= maxd {
            tlen = maxd;
        }
        let r = if p.1 == q.1 {
            if p.0 < q.0 {
                (p.0 + tlen, p.1)
            } else {
                (p.0 - tlen, p.1)
            }
        } else {
            if p.1 < q.1 {
                (p.0, p.1 + tlen)
            } else {
                (p.0, p.1 - tlen)
            }
        };
        ps[startp] = r;
        ps[startp + 1] = r;
        ps[startp + 2] = q;
        spl.sflag = sflag;
        spl.sp = p;
    }
}
#[cold]
fn unknown_arrow_msg(rest: &str) -> String {
    format!("Arrow type \"{rest}\" unknown - ignoring\n")
}
