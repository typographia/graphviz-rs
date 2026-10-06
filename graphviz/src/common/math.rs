//! C-faithful float math helpers — drift insurance for functions where a
//! toolchain update could break the `f64` method's libm equivalence.
//!
//! `hypot` (W5, FloatLawNotes note 2).  TOOLCHAIN FACT, CORRECTED 2026-10-04
//! (the W5 opus review's A1; the handback's "7999/10000 disagree" claim was
//! an artifact of the first gate's own reader — it compared against the
//! wrong battery column, a §7.7-class false record): on THIS toolchain
//! `f64::hypot` is BIT-IDENTICAL to glibc — re-verified over a 200000-pair
//! wide-magnitude battery (`tests/neato_math_c.rs`'s `f64_hypot` direct
//! leg), alongside exp/ln/powf/sin/cos which also match.  The transcription
//! below (glibc 2.43's `sysdeps/ieee754/dbl-64/e_hypot.c`, Borges' MyHypot3,
//! the no-FMA kernel — the reference build carries no FMA anywhere, see the
//! FloatLawNotes pre-check; constants `SCALE = 2^-600`, `LARGE_VAL = 2^511`,
//! `TINY_VAL = 2^-459`, `EPS = 2^-54`) is DRIFT INSURANCE: the W5 solvers
//! call it so a future rustc/libc update that changes `f64::hypot`'s bits
//! cannot move the corpus bytes.  The direct leg in the math gate pins the
//! toolchain fact and fires if it ever stops holding.
//!
//! `math_narrow_eval`/`math_check_force_underflow_nonneg` and the errno side
//! effects have no value effect on x86-64 and are not modeled; every other
//! line follows the C, including the widely-varying `ay <= ax * EPS`
//! short-circuit and the scaled huge/tiny paths.

/// glibc `hypot(x, y)` — the Euclidean distance, bit-identical to the
/// reference libm (pinned by `tests/neato_math_c.rs`).
pub fn hypot(x: f64, y: f64) -> f64 {
    const SCALE: f64 = f64::from_bits(0x1A70000000000000); // 2^-600
    const LARGE_VAL: f64 = f64::from_bits(0x5FE0000000000000); // 2^511
    const TINY_VAL: f64 = f64::from_bits(0x2340000000000000); // 2^-459
    const EPS: f64 = f64::from_bits(0x3C90000000000000); // 2^-54

    // `if (!isfinite(x) || !isfinite(y))`: inf+quiet-inf → INFINITY,
    // everything else (any NaN flavor, inf+NaN) → x + y
    if !x.is_finite() || !y.is_finite() {
        if (x.is_infinite() || y.is_infinite()) && !is_signaling(x) && !is_signaling(y) {
            return f64::INFINITY;
        }
        return x + y;
    }
    let x = x.abs();
    let y = y.abs();
    // fmax/fmin (USE_FMAX_BUILTIN): NaN-free here, so plain comparisons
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

/// `issignaling` — the x86-64 shape: bit 51 of the significand set.
fn is_signaling(x: f64) -> bool {
    let bits = x.to_bits();
    (bits & 0x7ff0_0000_0000_0000) == 0x7ff0_0000_0000_0000
        && (bits & 0x0007_ffff_ffff_ffff) != 0
        && (bits & 0x0008_0000_0000_0000) == 0
}

/// The Borges correction kernel (glibc's no-FMA arm): `ax >= ay >= 0` and no
/// overflow/underflow in `ax*ax`, `ay*ay`, `(ax-ay)^2` — the caller scales.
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
