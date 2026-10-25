//! C: lib/common/ellipse.c — the Maisonobe cubic-Bézier approximation of an
//! elliptical arc, used by wedgedEllipse (emit.c:549-590) to fill a
//! style=wedged ellipse with one filled path per color segment.

use crate::common::shape::Pt;

const TWOPI: f64 = 2.0 * std::f64::consts::PI;
const PI: f64 = std::f64::consts::PI;

/// C: ellipse_t (ellipse.c:70-76).
struct Ellipse {
    cx: f64,
    cy: f64,
    a: f64,
    b: f64,
    eta1: f64,
    eta2: f64,
}

/// C: initEllipse (ellipse.c:78-95) — the parametric angles of the two
/// endpoints, normalized so eta1 <= eta2 <= eta1 + 2*PI.
fn init_ellipse(cx: f64, cy: f64, a: f64, b: f64, lambda1: f64, lambda2: f64) -> Ellipse {
    let mut e = Ellipse {
        cx,
        cy,
        a,
        b,
        eta1: (lambda1.sin() / b).atan2(lambda1.cos() / a),
        eta2: (lambda2.sin() / b).atan2(lambda2.cos() / a),
    };
    e.eta2 -= TWOPI * ((e.eta2 - e.eta1) / TWOPI).floor();
    // the preceding correction fails when eta2 - eta1 is exactly 2*PI, which
    // would reduce the interval to zero length (ellipse.c:90-93)
    if lambda2 - lambda1 > PI && e.eta2 - e.eta1 < PI {
        e.eta2 += TWOPI;
    }
    e
}

/// erray_t: [2][4][4] coefficient tables (ellipse.c:97).
type Erray = [[[f64; 4]; 4]; 2];

/// coefficients for error estimation, 0 < b/a < 1/4 (ellipse.c:100-112)
const COEFFS3_LOW: Erray = [
    [
        [3.85268, -21.229, -0.330434, 0.0127842],
        [-1.61486, 0.706564, 0.225945, 0.263682],
        [-0.910164, 0.388383, 0.00551445, 0.00671814],
        [-0.630184, 0.192402, 0.0098871, 0.0102527],
    ],
    [
        [-0.162211, 9.94329, 0.13723, 0.0124084],
        [-0.253135, 0.00187735, 0.0230286, 0.01264],
        [-0.0695069, -0.0437594, 0.0120636, 0.0163087],
        [-0.0328856, -0.00926032, -0.00173573, 0.00527385],
    ],
];

/// coefficients for error estimation, 1/4 <= b/a (ellipse.c:110-120)
const COEFFS3_HIGH: Erray = [
    [
        [0.0899116, -19.2349, -4.11711, 0.183362],
        [0.138148, -1.45804, 1.32044, 1.38474],
        [0.230903, -0.450262, 0.219963, 0.414038],
        [0.0590565, -0.101062, 0.0430592, 0.0204699],
    ],
    [
        [0.0164649, 9.89394, 0.0919496, 0.00760802],
        [0.0191603, -0.0322058, 0.0134667, -0.0825018],
        [0.0156192, -0.017535, 0.00326508, -0.228157],
        [-0.0236752, 0.0405821, -0.0173086, 0.176187],
    ],
];

/// safety factor converting the "best" error approximation into a max bound
/// (ellipse.c:123)
const SAFETY3: [f64; 4] = [0.001, 4.98, 0.207, 0.0067];

/// C: RationalFunction (ellipse.c:129-131).
fn rational_function(x: f64, c: &[f64; 4]) -> f64 {
    (x * (x * c[0] + c[1]) + c[2]) / (x + c[3])
}

/// C: estimateError (ellipse.c:137-160) — an upper bound of the
/// approximation error for the sub-arc [eta_a, eta_b].
fn estimate_error(ep: &Ellipse, eta_a: f64, eta_b: f64) -> f64 {
    let eta = 0.5 * (eta_a + eta_b);
    let x = ep.b / ep.a;
    let d_eta = eta_b - eta_a;
    let cos2 = (2.0 * eta).cos();
    let cos4 = (4.0 * eta).cos();
    let cos6 = (6.0 * eta).cos();
    let coeffs: &Erray = if x < 0.25 { &COEFFS3_LOW } else { &COEFFS3_HIGH };
    let c0 = rational_function(x, &coeffs[0][0])
        + cos2 * rational_function(x, &coeffs[0][1])
        + cos4 * rational_function(x, &coeffs[0][2])
        + cos6 * rational_function(x, &coeffs[0][3]);
    let c1 = rational_function(x, &coeffs[1][0])
        + cos2 * rational_function(x, &coeffs[1][1])
        + cos4 * rational_function(x, &coeffs[1][2])
        + cos6 * rational_function(x, &coeffs[1][3]);
    rational_function(x, &SAFETY3) * ep.a * (c0 + c1 * d_eta).exp()
}

/// C: lineTo (ellipse.c:177-180) — a degenerate cubic whose control points
/// collapse onto the target, so a straight segment keeps the 3n+1 shape.
fn line_to(path: &mut Vec<Pt>, x: f64, y: f64) {
    let cur = *path.last().expect("moveTo first");
    path.push((cur.0, cur.1));
    path.push((x, y));
    path.push((x, y));
}

/// C: genEllipticPath (ellipse.c:190-268) — the path starts and ends with
/// straight segments to the ellipse center.
fn gen_elliptic_path(ep: &Ellipse) -> Vec<Pt> {
    const THRESHOLD: f64 = 0.00001;

    // find the number of Bézier curves needed.  C doubles n at the end of
    // every iteration, including the one that finds the answer, so the final
    // segment count is twice the count that passed the error test
    // (ellipse.c:196-210).
    let mut found = false;
    let mut n: usize = 1;
    while !found && n < 1024 {
        let diff_eta = (ep.eta2 - ep.eta1) / n as f64;
        if diff_eta <= 0.5 * PI {
            let mut eta_one = ep.eta1;
            found = true;
            for _ in 0..n {
                let eta_a = eta_one;
                eta_one += diff_eta;
                found = estimate_error(ep, eta_a, eta_one) <= THRESHOLD;
                if !found {
                    break;
                }
            }
        }
        n <<= 1;
    }

    let d_eta = (ep.eta2 - ep.eta1) / n as f64;
    let mut eta_b = ep.eta1;
    let mut cos_eta_b = eta_b.cos();
    let mut sin_eta_b = eta_b.sin();
    let mut a_cos_eta_b = ep.a * cos_eta_b;
    let mut b_sin_eta_b = ep.b * sin_eta_b;
    let mut a_sin_eta_b = ep.a * sin_eta_b;
    let mut b_cos_eta_b = ep.b * cos_eta_b;
    let mut x_b = ep.cx + a_cos_eta_b;
    let mut y_b = ep.cy + b_sin_eta_b;
    let mut x_b_dot = -a_sin_eta_b;
    let mut y_b_dot = b_cos_eta_b;

    let mut path: Vec<Pt> = Vec::new();
    path.push((ep.cx, ep.cy)); // moveTo
    line_to(&mut path, x_b, y_b);

    let t = (0.5 * d_eta).tan();
    let alpha = d_eta.sin() * ((4.0 + 3.0 * t * t).sqrt() - 1.0) / 3.0;

    for _ in 0..n {
        let x_a = x_b;
        let y_a = y_b;
        let x_a_dot = x_b_dot;
        let y_a_dot = y_b_dot;

        eta_b += d_eta;
        cos_eta_b = eta_b.cos();
        sin_eta_b = eta_b.sin();
        a_cos_eta_b = ep.a * cos_eta_b;
        b_sin_eta_b = ep.b * sin_eta_b;
        a_sin_eta_b = ep.a * sin_eta_b;
        b_cos_eta_b = ep.b * cos_eta_b;
        x_b = ep.cx + a_cos_eta_b;
        y_b = ep.cy + b_sin_eta_b;
        x_b_dot = -a_sin_eta_b;
        y_b_dot = b_cos_eta_b;

        path.push((x_a + alpha * x_a_dot, y_a + alpha * y_a_dot));
        path.push((x_b - alpha * x_b_dot, y_b - alpha * y_b_dot));
        path.push((x_b, y_b));
    }

    // endPath: lineTo back to the first point (the center)
    let p0 = path[0];
    line_to(&mut path, p0.0, p0.1);
    path
}

/// C: ellipticWedge (ellipse.c:270-283) — one wedge of the ellipse
/// (ctr, xsemi, ysemi) between angle0 and angle1, including the segments to
/// the center.  The result is a 3n+1 control-point path.
pub fn elliptic_wedge(ctr: Pt, xsemi: f64, ysemi: f64, angle0: f64, angle1: f64) -> Vec<Pt> {
    gen_elliptic_path(&init_ellipse(ctr.0, ctr.1, xsemi, ysemi, angle0, angle1))
}
