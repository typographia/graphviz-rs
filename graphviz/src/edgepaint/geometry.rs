//! `lib/edgepaint/intersection.c` and the spline intersection helper of
//! `lib/edgepaint/edge_distinct_coloring.c`.
const MACHINEACC: f64 = 1.0e-16;
fn cross(u: &[f64; 2], v: &[f64; 2]) -> f64 {
    u[0] * v[1] - u[1] * v[0]
}
fn point_dist(p: &[f64], q: &[f64]) -> f64 {
    let mut d = 0.0;
    for i in 0..2 {
        let t = p[i] - q[i];
        d += t * t;
    }
    d.sqrt()
}
fn point_line_distance(p: &[f64], q: &[f64], r: &[f64]) -> f64 {
    let mut t = 0.0;
    let mut b = 0.0;
    for i in 0..2 {
        t += (p[i] - q[i]) * (r[i] - q[i]);
        b += (r[i] - q[i]) * (r[i] - q[i]);
    }
    if b <= MACHINEACC {
        return point_dist(p, q);
    }
    t /= b;
    if (0.0..=1.0).contains(&t) {
        let mut d = 0.0;
        for i in 0..2 {
            let tmp = p[i] - (q[i] + t * (r[i] - q[i]));
            d += tmp * tmp;
        }
        return d.sqrt();
    }
    let d1 = point_dist(p, q);
    let d2 = point_dist(p, r);
    if d1 < d2 { d1 } else { d2 }
}
fn line_segments_distance(p1: &[f64], p2: &[f64], q1: &[f64], q2: &[f64]) -> f64 {
    let t1 = point_line_distance(p1, q1, q2);
    let t2 = point_line_distance(p2, q1, q2);
    let t3 = point_line_distance(q1, p1, p2);
    let t4 = point_line_distance(q2, p1, p2);
    let t12 = if t1 < t2 { t1 } else { t2 };
    let t34 = if t3 < t4 { t3 } else { t4 };
    if t12 < t34 { t12 } else { t34 }
}
pub(crate) fn intersection_angle(p1: &[f64], p2: &[f64], q1: &[f64], q2: &[f64]) -> f64 {
    let mut r = [0.0f64; 2];
    let mut s = [0.0f64; 2];
    let mut qp = [0.0f64; 2];
    let mut rnorm = 0.0;
    let mut snorm = 0.0;
    for i in 0..2 {
        r[i] = p2[i] - p1[i];
        rnorm += r[i] * r[i];
    }
    rnorm = rnorm.sqrt();
    for i in 0..2 {
        s[i] = q2[i] - q1[i];
        snorm += s[i] * s[i];
    }
    snorm = snorm.sqrt();
    let b = cross(&r, &s);
    let epsilon = (1.0f64 / 180.0).sin();
    let close = 0.01;
    let line_dist_close =
        line_segments_distance(p1, p2, q1, q2) <= close * if rnorm > snorm { rnorm } else { snorm };
    if b.abs() <= epsilon * snorm * rnorm {
        if line_dist_close {
            return 1.0;
        }
        return -2.0;
    }
    for i in 0..2 {
        qp[i] = q1[i] - p1[i];
    }
    let t = cross(&qp, &s) / b;
    let u = cross(&qp, &r) / b;
    if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) || line_dist_close {
        let mut rs = 0.0;
        if rnorm * snorm < MACHINEACC {
            return 0.0;
        }
        for i in 0..2 {
            rs += r[i] * s[i];
        }
        let res = rs / (rnorm * snorm);
        if p1[0] == q1[0] && p1[1] == q1[1] {
            return res;
        } else if p1[0] == q2[0] && p1[1] == q2[1] {
            return -res;
        } else if p2[0] == q1[0] && p2[1] == q1[1] {
            return -res;
        } else if p2[0] == q2[0] && p2[1] == q2[1] {
            return res;
        }
        return res.abs();
    }
    -2.0
}
fn parse_double_prefix(s: &[u8]) -> Option<(f64, usize)> {
    let mut i = 0usize;
    while i < s.len() && s[i].is_ascii_whitespace() {
        i += 1;
    }
    let start = i;
    if i < s.len() && (s[i] == b'+' || s[i] == b'-') {
        i += 1;
    }
    let mut digits = 0usize;
    while i < s.len() && s[i].is_ascii_digit() {
        i += 1;
        digits += 1;
    }
    if i < s.len() && s[i] == b'.' {
        i += 1;
        while i < s.len() && s[i].is_ascii_digit() {
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return None;
    }
    if i < s.len() && (s[i] == b'e' || s[i] == b'E') {
        let save = i;
        i += 1;
        if i < s.len() && (s[i] == b'+' || s[i] == b'-') {
            i += 1;
        }
        let ed = i;
        while i < s.len() && s[i].is_ascii_digit() {
            i += 1;
        }
        if i == ed {
            i = save;
        }
    }
    let text = std::str::from_utf8(&s[start..i]).ok()?;
    text.parse::<f64>().ok().map(|v| (v, i))
}
fn parse_pair(bytes: &[u8]) -> Option<(f64, f64)> {
    let (x, used1) = parse_double_prefix(bytes)?;
    if bytes.get(used1) != Some(&b',') {
        return None;
    }
    let (y, _) = parse_double_prefix(&bytes[used1 + 1..])?;
    Some((x, y))
}
fn parse_spline_points(mut text: &str, endp: &mut bool) -> Vec<f64> {
    let mut out = Vec::new();
    let mut tmp = [0.0f64; 2];
    let mut iter = 0usize;
    if let Some(pos) = text.find("e,") {
        *endp = true;
        text = &text[pos + 2..];
    } else if let Some(pos) = text.find("s,") {
        text = &text[pos + 2..];
    }
    let bytes = text.as_bytes();
    let mut p = 0usize;
    while p < bytes.len() {
        let Some((x, y)) = parse_pair(&bytes[p..]) else {
            break;
        };
        if *endp && iter == 0 {
            tmp = [x, y];
        } else {
            out.push(x);
            out.push(y);
        }
        iter += 1;
        let Some(space) = bytes[p..].iter().position(|&c| c == b' ') else {
            break;
        };
        p += space + 1;
    }
    if *endp {
        out.push(tmp[0]);
        out.push(tmp[1]);
    }
    out
}

pub(crate) fn splines_intersect(
    cos_critical: f64,
    check_same_endpoint: bool,
    s1: &str,
    s2: &str,
) -> bool {
    let mut endp1 = false;
    let mut endp2 = false;
    let x1 = parse_spline_points(s1, &mut endp1);
    let x2 = parse_spline_points(s2, &mut endp2);
    let n1 = x1.len() / 2;
    let n2 = x2.len() / 2;
    if n1 == 0 || n2 == 0 {
        return false;
    }
    for i in 0..n1 - 1 {
        for j in 0..n2 - 1 {
            let mut cos_a = intersection_angle(
                &x1[2 * i..2 * i + 2],
                &x1[2 * (i + 1)..2 * (i + 1) + 2],
                &x2[2 * j..2 * j + 2],
                &x2[2 * (j + 1)..2 * (j + 1) + 2],
            );
            if !check_same_endpoint && cos_a >= -1.0 {
                cos_a = cos_a.abs();
            }
            if cos_a > cos_critical {
                return true;
            }
        }
    }
    false
}
