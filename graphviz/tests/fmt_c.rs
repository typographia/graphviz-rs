//! Cross-language validation of [`graphviz::render::fmt::fmt_f`] against a
//! glibc `printf("%.*f", ...)` oracle.
//!
//! The oracle (`cross-validate/c_harness/fmt_harness.c`) is compiled on the
//! fly with `cc` from `std::process::Command`.  Per the no-runtime-dependency
//! global constraint there is no build wiring: a missing C compiler makes the
//! tests print a skip notice and pass, while a compiler that fails to build
//! the harness is a hard error.
//!
//! Values are compared for byte equality across `prec { 0, 2, 3, 6, 60 }` for
//! a deterministic pseudo-random sample (~200 values, linear congruential
//! generator -- the `rand` crate is deliberately not introduced) plus a set
//! of boundary values: 0, +-denormal, +-1e300, neighbourhoods of powers of
//! 0.5, and half-way (tie) cases.
//!
//! `prec = 60` forces `m * 5^prec` past the u128 range for every mantissa
//! (5^60 > 2^138), routing the whole sample through the decimal bignum path,
//! including its rounding branch.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use graphviz::render::fmt::fmt_f;

const PRECS: [usize; 5] = [0, 2, 3, 6, 60];
const RANDOM_COUNT: usize = 200;

/// Deterministic linear congruential generator (numerical Recipes constants).
struct Lcg(u64);

impl Lcg {
    fn next_u64(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0
    }

    /// Uniform over all bit patterns; non-finite results are filtered out by
    /// the caller.
    fn next_f64(&mut self) -> f64 {
        f64::from_bits(self.next_u64())
    }
}

/// Compile the C oracle once per test binary run.  `None` => skip.
fn oracle() -> Option<&'static Path> {
    static ORACLE: OnceLock<Option<PathBuf>> = OnceLock::new();
    ORACLE
        .get_or_init(|| {
            let src = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../cross-validate/c_harness/fmt_harness.c");
            let exe = Path::new(env!("CARGO_TARGET_TMPDIR")).join("fmt_harness");
            match Command::new("cc")
                .arg("-O2")
                .arg(&src)
                .arg("-o")
                .arg(&exe)
                .output()
            {
                // No C compiler at all: per the no-runtime-dependency
                // constraint this suite skips (passes) with a notice.
                Err(err) => {
                    eprintln!("SKIP fmt cross-validation: no C compiler ({err})");
                    None
                }
                // A compiler that cannot build the harness is a real
                // breakage and must fail loudly, not skip silently.
                Ok(out) if !out.status.success() => panic!(
                    "cc is available but failed to build fmt_harness: {}",
                    String::from_utf8_lossy(&out.stderr)
                ),
                Ok(_) => Some(exe),
            }
        })
        .as_deref()
}

fn two_pow(exp: i32) -> f64 {
    // Exact power of two via bit pattern (integer-only, no float libm).
    f64::from_bits(((exp + 1023) as u64) << 52)
}

/// `v` and its immediate IEEE-754 neighbours (one ulp below / above).
fn ulp_neighbours(v: f64) -> [f64; 3] {
    let bits = v.to_bits();
    [f64::from_bits(bits - 1), v, f64::from_bits(bits + 1)]
}

fn sample_values() -> Vec<f64> {
    let mut vals: Vec<f64> = Vec::new();

    // -- hand-picked boundaries and classic tie/trouble cases ---------------
    for &v in &[
        0.0,
        -0.0,
        5e-324, // smallest positive denormal
        -5e-324,
        f64::MIN_POSITIVE, // 2^-1022
        -f64::MIN_POSITIVE,
        f64::MAX,
        -f64::MAX,
        f64::MIN,
        1e300,
        -1e300,
        1e-300,
        -1e-300,
        1e17,
        -1e17,
        1e21,
        1e22,
        0.1,
        0.2,
        0.3,
        1.0 / 3.0,
        2.675,
        1.005,
        8.835,
        4.35,
        4.45,
        1.0000005,
        1.00000025,
        0.99999999,
        9.9999999,
        72.0,
        -72.5,
        1048576.0625,
    ] {
        vals.push(v);
    }

    // -- neighbourhoods of powers of 0.5 (2^k, exact halves) ----------------
    for k in -40i32..=40 {
        let p = two_pow(k);
        vals.extend_from_slice(&ulp_neighbours(p));
        // x.5-style exact halves near the power of two.
        vals.push(p + p / 2.0);
        vals.push(-(p + p / 2.0));
    }

    // -- deterministic pseudo-random bit patterns ---------------------------
    let mut rng = Lcg(0x2026_0922_dead_4eef);
    let mut taken = 0;
    while taken < RANDOM_COUNT {
        let v = rng.next_f64();
        if v.is_finite() {
            vals.push(v);
            taken += 1;
        }
    }
    vals
}

fn check_against_oracle(values: &[f64], prec: usize) {
    let Some(harness) = oracle() else { return };
    let mut cmd = Command::new(harness);
    cmd.arg("f").arg(prec.to_string());
    // Rust's LowerExp formatting round-trips exactly through strtod (both are
    // correctly rounded), so the C side sees the very same doubles.
    for v in values {
        cmd.arg(format!("{v:e}"));
    }
    let out = cmd.output().expect("run fmt_harness");
    assert!(out.status.success(), "fmt_harness failed for prec {prec}");
    let stdout = String::from_utf8(out.stdout).expect("harness output is ascii");
    let expected: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        expected.len(),
        values.len(),
        "harness returned {} lines for {} values (prec {prec})",
        expected.len(),
        values.len()
    );
    for (v, want) in values.iter().zip(expected) {
        let got = fmt_f(*v, prec);
        assert_eq!(
            got,
            want,
            "fmt_f({v:e}, {prec}) differs from glibc: rust {got:?} vs c {want:?} (bits {:#x})",
            v.to_bits()
        );
    }
}

#[test]
fn fmt_f_matches_glibc_across_precs() {
    let values = sample_values();
    for prec in PRECS {
        check_against_oracle(&values, prec);
    }
}

#[test]
fn fmt_d_matches_c_integer_printing() {
    // Integer formatting has no rounding degree of freedom; spot-check the
    // extremes (C "%lld").
    assert_eq!(graphviz::render::fmt::fmt_d(0), "0");
    assert_eq!(graphviz::render::fmt::fmt_d(-42), "-42");
    assert_eq!(
        graphviz::render::fmt::fmt_d(i64::MAX),
        "9223372036854775807"
    );
    assert_eq!(
        graphviz::render::fmt::fmt_d(i64::MIN),
        "-9223372036854775808"
    );
}
