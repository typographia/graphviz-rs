//! C-faithful float math helpers — drift insurance for functions where a
pub fn hypot(x: f64, y: f64) -> f64 {
    const SCALE: f64 = f64::from_bits(0x1A70000000000000);
    const LARGE_VAL: f64 = f64::from_bits(0x5FE0000000000000);
    const TINY_VAL: f64 = f64::from_bits(0x2340000000000000);
    const EPS: f64 = f64::from_bits(0x3C90000000000000);
    if !x.is_finite() || !y.is_finite() {
        if (x.is_infinite() || y.is_infinite()) && !is_signaling(x) && !is_signaling(y) {
            return f64::INFINITY;
        }
        return x + y;
    }
    let x = x.abs();
    let y = y.abs();
    let (ax, ay) = if x < y { (y, x) } else { (x, y) };
    if ax > LARGE_VAL {
        if ay <= ax * EPS {
            return ax + ay;
        }
        return kernel(ax * SCALE, ay * SCALE) / SCALE;
    }
    if ay < TINY_VAL {
        if ax >= ay / EPS {
            return ax + ay;
        }
        return kernel(ax / SCALE, ay / SCALE) * SCALE;
    }
    if ay <= ax * EPS {
        return ax + ay;
    }
    kernel(ax, ay)
}
fn is_signaling(x: f64) -> bool {
    let bits = x.to_bits();
    (bits & 0x7ff0_0000_0000_0000) == 0x7ff0_0000_0000_0000
        && (bits & 0x0007_ffff_ffff_ffff) != 0
        && (bits & 0x0008_0000_0000_0000) == 0
}
fn kernel(ax: f64, ay: f64) -> f64 {
    let mut h = (ax * ax + ay * ay).sqrt();
    if h <= 2.0 * ay {
        let delta = h - ay;
        let t1 = ax * (2.0 * delta - ax);
        let t2 = (delta - 2.0 * (ax - ay)) * delta;
        h -= (t1 + t2) / (2.0 * h);
    } else {
        let delta = h - ax;
        let t1 = 2.0 * delta * (ax - 2.0 * ay);
        let t2 = (4.0 * delta - ay) * ay + delta * delta;
        h -= (t1 + t2) / (2.0 * h);
    }
    h
}
