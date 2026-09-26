//! Cross-language validation of [`graphviz::render::fmt`]'s float formatters
//! against a glibc `printf` oracle (`%.*f`, `%.*e` and `%.*g`).
//!
//! The oracle (`cross-validate/c_harness/fmt_harness.c`) is compiled on the
//! fly with `cc` from `std::process::Command`.  Per the no-runtime-dependency
//! global constraint there is no build wiring: a missing C compiler makes the
//! tests print a skip notice and pass, while a compiler that fails to build
//! the harness is a hard error.
//!
//! Values are compared for byte equality across `prec { 0, 2, 3, 6, 60 }` for
//! `fmt_f`, `prec { 0, 2, 6 }` for `fmt_e` and `prec { 1, 2, 6, 9 }` for
//! `fmt_g`, each over a deterministic pseudo-random sample (~200 values,
//! linear congruential generator -- the `rand` crate is deliberately not
//! introduced) plus sets of boundary values: 0, +-denormal, +-1e300,
//! neighbourhoods of powers of 0.5, and half-way (tie) cases for `%f`; the
//! `%g` style-switch exponents (`X == -4`, `X == P`), the carries just below
//! them, powers of ten, two- and three-digit exponents, and inf/nan for
//! `%e`/`%g`.
//!
//! `prec = 60` forces `m * 5^prec` past the u128 range for every mantissa
//! (5^60 > 2^138), routing the whole sample through the decimal bignum path,
//! including its rounding branch.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use graphviz::render::fmt::{fmt_e, fmt_f, fmt_g};

const PRECS: [usize; 5] = [0, 2, 3, 6, 60];
/// `%e` precisions exercised by the property matrix.
const E_PRECS: [usize; 3] = [0, 2, 6];
/// `%g` precisions exercised by the property matrix (`0` would mean 1).
const G_PRECS: [usize; 4] = [1, 2, 6, 9];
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

/// Literal handed to `strtod` on the C side.  Rust's LowerExp formatting
/// round-trips every finite double exactly (both are correctly rounded), but
/// it drops the sign of a negative NaN, so that one case is spelled out.
fn c_arg(v: f64) -> String {
    if v.is_nan() && v.is_sign_negative() {
        "-NaN".to_owned()
    } else {
        format!("{v:e}")
    }
}

/// Compare `fmt` against `printf("%.*<mode>")` for every value.
fn check_against_oracle(mode: char, values: &[f64], prec: usize, fmt: fn(f64, usize) -> String) {
    let Some(harness) = oracle() else { return };
    let mut cmd = Command::new(harness);
    cmd.arg(mode.to_string()).arg(prec.to_string());
    for v in values {
        cmd.arg(c_arg(*v));
    }
    let out = cmd.output().expect("run fmt_harness");
    assert!(
        out.status.success(),
        "fmt_harness failed for {mode} prec {prec}"
    );
    let stdout = String::from_utf8(out.stdout).expect("harness output is ascii");
    let expected: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        expected.len(),
        values.len(),
        "harness returned {} lines for {} values ({mode} prec {prec})",
        expected.len(),
        values.len()
    );
    for (v, want) in values.iter().zip(expected) {
        let got = fmt(*v, prec);
        assert_eq!(
            got,
            want,
            "fmt_{mode}({v:e}, {prec}) differs from glibc: rust {got:?} vs c {want:?} (bits {:#x})",
            v.to_bits()
        );
    }
}

/// Boundaries that matter specifically to `%e`/`%g`: the style-switch
/// exponents (`X == -4` and `X == P`), the rounding carries just below them,
/// magnitudes with two- and three-digit exponents, and the non-finite C
/// forms (`%g` prints `inf`/`nan` without any exponent).
fn eg_boundary_values() -> Vec<f64> {
    let mut vals: Vec<f64> = Vec::new();

    // Powers of ten around the `%g` threshold, plus the half-way values the
    // rounding carry sits on.
    for &v in &[
        0.0001,  // X == -4 exactly: %f style
        0.00001, // X == -5: %e style
        0.0000999,
        0.0009999,
        0.001,
        0.9999,
        99999.0,
        99999.5,
        100000.5, // tie that half-even rounds *down*
        999999.0,
        999999.5, // tie that half-even rounds *up* and carries X past P
        9999995.0,
        1000000.0,
        120000.0,
        123456.0,
        1234567.0,
        0.5,
        0.25,
        1.5,
        2.5,
        256.5,
        1024.0,
        1e21,
        1e22,
        1e100,
        1e-100,
        1e308,
        1e-308,
        f64::MAX,
        -f64::MAX,
        5e-324,
        -5e-324,
        f64::MIN_POSITIVE,
        // Non-finite C forms (the LCG random sample filters these out).
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
        -f64::NAN,
    ] {
        vals.push(v);
    }

    // +-10^k across the whole style-relevant exponent range, with one-ulp
    // neighbours so the carries just below each power are covered too.
    for k in -10i32..=10 {
        let p = 10f64.powi(k);
        vals.extend_from_slice(&ulp_neighbours(p));
        vals.push(-p);
    }

    vals
}

#[test]
fn fmt_f_matches_glibc_across_precs() {
    let values = sample_values();
    for prec in PRECS {
        check_against_oracle('f', &values, prec, fmt_f);
    }
}

#[test]
fn fmt_e_known_values() {
    // Zero keeps its sign; the exponent is always `e+-XX` with at least two
    // digits.
    assert_eq!(fmt_e(0.0, 0), "0e+00");
    assert_eq!(fmt_e(-0.0, 0), "-0e+00");
    assert_eq!(fmt_e(0.0, 6), "0.000000e+00");
    // Three exponent digits from |exp| == 100 on.
    assert_eq!(fmt_e(1e100, 6), "1.000000e+100");
    assert_eq!(fmt_e(1e-100, 2), "1.00e-100");
    assert_eq!(fmt_e(1e21, 1), "1.0e+21");
    assert_eq!(fmt_e(5e-324, 6), "4.940656e-324");
    // A rounding carry must bump the exponent (9.99 -> 1.0e+01), including
    // from an exact tie (99.5 -> 1.0e+02, half-to-even rounds 99|5 up).
    assert_eq!(fmt_e(9.99, 1), "1.0e+01");
    assert_eq!(fmt_e(99.5, 1), "1.0e+02");
    // 9.95 is really 9.949999999999999289...: below the tie, so no carry.
    assert_eq!(fmt_e(9.95, 1), "9.9e+00");
    assert_eq!(fmt_e(f64::MAX, 2), "1.80e+308");
    assert_eq!(fmt_e(2.675, 3), "2.675e+00");
    assert_eq!(fmt_e(-72.5, 3), "-7.250e+01");
    assert_eq!(fmt_e(f64::INFINITY, 3), "inf");
    assert_eq!(fmt_e(f64::NEG_INFINITY, 3), "-inf");
    assert_eq!(fmt_e(f64::NAN, 0), "nan");
    assert_eq!(fmt_e(-f64::NAN, 2), "-nan");
}

#[test]
fn fmt_g_known_values() {
    // The style switch sits on the *rounded* decimal exponent X = -4 / P.
    assert_eq!(fmt_g(100000.0, 6), "100000");
    assert_eq!(fmt_g(1000000.0, 6), "1e+06");
    assert_eq!(fmt_g(0.0001, 6), "0.0001");
    assert_eq!(fmt_g(0.00001, 6), "1e-05");
    assert_eq!(fmt_g(256.5, 4), "256.5");
    // X is taken after rounding: 999999.5 rounds up to 1.00000e+06, so the
    // carry flips it to %e style, while the same tie at 100000.5 rounds down.
    assert_eq!(fmt_g(999999.5, 6), "1e+06");
    assert_eq!(fmt_g(100000.5, 6), "100000");
    assert_eq!(fmt_g(9999995.0, 6), "1e+07");
    // Trailing-zero stripping inside both styles; at least one digit stays.
    assert_eq!(fmt_g(120000.0, 5), "1.2e+05");
    assert_eq!(fmt_g(120000.0, 6), "120000");
    assert_eq!(fmt_g(1024.0, 8), "1024");
    assert_eq!(fmt_g(0.1, 9), "0.1");
    assert_eq!(fmt_g(0.5, 1), "0.5");
    // Half-to-even at one significant digit.
    assert_eq!(fmt_g(1.5, 1), "2");
    assert_eq!(fmt_g(2.5, 1), "2");
    assert_eq!(fmt_g(0.25, 1), "0.2");
    // Three exponent digits survive the %e style.
    assert_eq!(fmt_g(1e100, 6), "1e+100");
    assert_eq!(fmt_g(1e-100, 6), "1e-100");
    assert_eq!(fmt_g(5e-324, 6), "4.94066e-324");
    assert_eq!(fmt_g(1e22, 9), "1e+22");
    // Zero and the non-finite forms have no exponent in %g.
    assert_eq!(fmt_g(0.0, 6), "0");
    assert_eq!(fmt_g(-0.0, 6), "-0");
    assert_eq!(fmt_g(f64::INFINITY, 6), "inf");
    assert_eq!(fmt_g(f64::NEG_INFINITY, 6), "-inf");
    assert_eq!(fmt_g(f64::NAN, 0), "nan");
    assert_eq!(fmt_g(-f64::NAN, 2), "-nan");
}

#[test]
fn fmt_e_matches_glibc_across_precs() {
    let values = sample_values();
    for prec in E_PRECS {
        check_against_oracle('e', &values, prec, fmt_e);
    }
    let boundaries = eg_boundary_values();
    for prec in E_PRECS {
        check_against_oracle('e', &boundaries, prec, fmt_e);
    }
}

#[test]
fn fmt_g_matches_glibc_across_precs() {
    let values = sample_values();
    for prec in G_PRECS {
        check_against_oracle('g', &values, prec, fmt_g);
    }
    let boundaries = eg_boundary_values();
    for prec in G_PRECS {
        check_against_oracle('g', &boundaries, prec, fmt_g);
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

/// The `MAX_PREC`/`MAX_SIG` clamps (fmt.rs 1074): past the boundary a
/// double's exact expansion owns no further nonzero digit, so requesting more
/// precision can only append zeros — the clamp trades those zeros for a bound
/// on the digit loops. Anchored three ways: the output is constant in `prec`
/// from the boundary on, and at the boundary itself the output still equals
/// glibc's (the port never drops a digit C prints).
#[test]
fn precision_clamps_pin_at_1074_and_stay_constant_beyond() {
    // the extreme subnormal has the longest exact expansion of any double
    let v = 5e-324;

    // constant from the boundary on (both clamps)
    assert_eq!(fmt_f(v, 1074), fmt_f(v, 1075));
    assert_eq!(fmt_f(v, 1074), fmt_f(v, 100_000));
    assert_eq!(fmt_e(v, 1074), fmt_e(v, 1075));
    assert_eq!(fmt_e(v, 1074), fmt_e(v, 100_000));
    assert_eq!(fmt_g(v, 1074), fmt_g(v, 1075));
    assert_eq!(fmt_g(v, 1074), fmt_g(v, 100_000));

    // ...and glibc agrees digit for digit AT the boundary (prec 1074 = the
    // whole exact expansion; nothing is truncated)
    let values = [v, -v, f64::MAX, 1e-300];
    check_against_oracle('f', &values, 1074, fmt_f);
    check_against_oracle('e', &values, 1074, fmt_e);
    check_against_oracle('g', &values, 1074, fmt_g);
}

/// The deep differential fuzz as a committed `#[ignore]` test (186,000
/// comparisons; run with `cargo test -- --ignored`). Same oracle as the
/// matrix above, over a much wider deterministic sample: 31,000 finite bit
/// patterns (uniform over the whole f64 range) crossed with six
/// (conversion, precision) pairs — `f` at 0/6/60 (60 forcing the decimal
/// bignum path on every mantissa), `e` at 2, `g` at 1 and 17. Chunked into
/// 2,000-value harness invocations to stay well under `ARG_MAX`.
#[test]
#[ignore = "186k-comparison deep sweep; a few seconds, run before releases"]
fn fmt_deep_fuzz_matches_glibc() {
    let mut rng = Lcg(0x2026_0927_5eed_f00d);
    let mut values: Vec<f64> = Vec::with_capacity(31_000);
    let mut taken = 0;
    while taken < 31_000 {
        let v = rng.next_f64();
        if v.is_finite() {
            values.push(v);
            taken += 1;
        }
    }
    const COMBOS: [(char, usize); 6] =
        [('f', 0), ('f', 6), ('f', 60), ('e', 2), ('g', 1), ('g', 17)];
    // unlike the matrix above, an explicit deep run must not pass by
    // silently skipping: demand the oracle
    if oracle().is_none() {
        panic!("deep fuzz needs a C compiler to build fmt_harness");
    }
    for (mode, prec) in COMBOS {
        for chunk in values.chunks(2_000) {
            check_against_oracle(
                mode,
                chunk,
                prec,
                match mode {
                    'f' => fmt_f,
                    'e' => fmt_e,
                    _ => fmt_g,
                },
            );
        }
        eprintln!(
            "deep fuzz: {} prec {prec} clean over {} values",
            mode,
            values.len()
        );
    }
}
