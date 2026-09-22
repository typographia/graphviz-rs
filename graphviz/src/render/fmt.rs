//! glibc-compatible fixed-point float formatting (`%.*f`).
//!
//! Graphviz 16.1.0 renders coordinates through C `printf`, so the port's SVG
//! output is byte-identical only if float-to-text reproduces glibc exactly.
//! [`fmt_f`] therefore implements `%.*f` from scratch: the rounding decision
//! is taken on the *exact* binary value of the double (IEEE-754 `m * 2^e`)
//! with round-half-to-even, i.e. glibc's correctly-rounded behaviour under the
//! default `FE_TONEAREST` mode.  Rust's native float formatting is never used
//! on this path (global constraint); all arithmetic is integer-only.
//!
//! Algorithm: `|v| = m * 2^e` with `m` an integer `<= 2^53`, and target
//! decimals `p`:
//!
//! * `|v| * 10^p = m * 5^p * 2^(e+p)`; let `s = m * 5^p`, `t = e + p`.
//! * `t >= 0`: the product is the exact integer `s << t`; no rounding.
//! * `t < 0`: `Q = round_half_even(s / 2^-t)`; `Q`'s digits with the point
//!   `p` places from the right are the answer.
//!
//! `prec <= 20` keeps `s` inside a `u128` (`m <= 2^53`, `5^20 < 2^47`), so it
//! gates the u128 fast path.  Everything else -- larger precisions and huge
//! magnitudes such as `1e300`, whose `s << t` leaves the `u128` range -- runs
//! the same computation on a little decimal bignum (`Vec<u8>` digits), which
//! rounds at the decimal-string level and is byte-identical; `fmt_f` is total
//! (also in debug builds).  inf/nan/negative-zero follow C forms.

/// Hard cap on `prec`: the smallest binary exponent is -1074, so for
/// `prec >= 1074` we already have `e + prec >= 0` and `|v| * 10^prec` is an
/// exact integer for every finite double.  Larger precisions can only append
/// zeros and can never change the rounding, so clamping is output-identical
/// and keeps the decimal bignum loops bounded.
const MAX_PREC: usize = 1074;

/// Format `v` the way glibc `printf("%.*f", prec, v)` does: round-half-even
/// applied to the exact binary value, `inf`/`-inf`/`nan`/`-nan` C forms, and
/// the sign kept even for results that round to zero.
pub fn fmt_f(v: f64, prec: usize) -> String {
    if v.is_nan() {
        return if v.is_sign_negative() { "-nan" } else { "nan" }.to_owned();
    }
    if v.is_infinite() {
        return if v.is_sign_negative() { "-inf" } else { "inf" }.to_owned();
    }
    fmt_finite(v, prec.min(MAX_PREC))
}

/// Format `v` the way C prints a `long long` (`%lld`); integer formatting has
/// no rounding degree of freedom, so `i64::to_string` == `%lld` exactly.
pub fn fmt_d(v: i64) -> String {
    v.to_string()
}

/// Rounding/assembly for a finite `v`.
fn fmt_finite(v: f64, prec: usize) -> String {
    debug_assert!(v.is_finite(), "hot path must only see finite values");
    let neg = v.is_sign_negative();
    let bits = v.to_bits();
    let exp_field = ((bits >> 52) & 0x7ff) as i32;
    let frac = bits & ((1u64 << 52) - 1);
    let (m, e): (u64, i32) = if exp_field == 0 {
        // Subnormal (or zero): no implicit bit, fixed exponent.
        (frac, -1074)
    } else {
        (frac | (1u64 << 52), exp_field - 1075)
    };
    if m == 0 {
        // +-0: C keeps the sign (`printf("%.1f", -0.0)` == "-0.0").
        return assemble(neg, "0", prec);
    }

    // |v| * 10^prec == m * 5^prec * 2^(e + prec)
    let t = e + prec as i32;
    // Path gate (replaces the plan's original `debug_assert!(prec <= 20)` on
    // the u128 path, which made fmt_f trap in debug builds for prec 21..=55
    // while release produced correct output): prec <= 20 always fits the u128
    // (`m <= 2^53`, `5^20 < 2^47`), anything else -- larger precisions and
    // scaled products that leave the u128 range -- takes the exact decimal
    // bignum, which is byte-identical.  fmt_f is therefore total for every
    // (finite value, prec) pair in debug builds too.
    if prec <= 20
        && let Some(s) = pow5_mul(m, prec)
    {
        if t >= 0 {
            // Exact integer s << t: nothing to round.
            let shift = t as u32;
            // `s << shift` fits the u128 iff bitlen(s) + shift <= 128.
            if shift <= s.leading_zeros() {
                return assemble(neg, &(s << shift).to_string(), prec);
            }
        } else {
            let d = (-t) as u32;
            let q: u128 = if d <= 127 {
                let den = 1u128 << d;
                let mut q = s >> d;
                let rem = s & (den - 1);
                let twice = rem << 1; // rem < 2^d <= 2^127: no overflow
                if twice > den || (twice == den && (q & 1) == 1) {
                    q += 1;
                }
                q
            } else if d == 128 {
                // Quotient is 0 (s < 2^128); round up only past the exact
                // half, which is itself a tie (0 is even).
                u128::from(s > (1u128 << 127))
            } else {
                // 2^d >= 2^129 > 2 * s: the scaled value is below 1/2.
                0
            };
            return assemble(neg, &q.to_string(), prec);
        }
    }
    fmt_finite_bignum(m, e, t, prec, neg)
}

/// Decimal bignum fallback for everything the u128 fast path does not take:
/// `prec > 20` (its rounding block), magnitudes whose scaled integer
/// overflows the u128 (1e300 and friends), and scaled values below 2^-128.
fn fmt_finite_bignum(m: u64, e: i32, t: i32, prec: usize, neg: bool) -> String {
    let mut dig = digits_from(m);
    if t >= 0 {
        // Exact integer m * 5^prec * 2^t == |v| * 10^prec: no rounding, but
        // the point still sits `prec` places from its right end.
        for _ in 0..prec {
            mul_small(&mut dig, 5);
        }
        for _ in 0..t {
            mul_small(&mut dig, 2);
        }
        return assemble(neg, &digits_to_string(&dig), prec);
    }

    // Tiny: let M = m * 5^-e (exact integer).  Then M / 10^d == |v| * 10^prec
    // with d = -(e + prec), so the answer is Q = round_half_even(M / 10^d),
    // decided on M's exact decimal digits.
    let d = (-t) as usize;
    for _ in 0..(-e) {
        mul_small(&mut dig, 5);
    }
    let mut s = digits_to_string(&dig);
    if s.len() < d + 1 {
        let mut padded = String::with_capacity(d + 1);
        for _ in 0..(d + 1 - s.len()) {
            padded.push('0');
        }
        padded.push_str(&s);
        s = padded;
    }
    let (int_part, frac_part) = s.split_at(s.len() - d);
    let fb = frac_part.as_bytes();
    let round_up = fb[0] > b'5'
        || (fb[0] == b'5' && {
            let rest_nonzero = fb[1..].iter().any(|&c| c != b'0');
            let tie_digit = int_part.as_bytes()[int_part.len() - 1] - b'0';
            rest_nonzero || (tie_digit & 1) == 1
        });
    let mut q = int_part.to_owned();
    if round_up {
        q = inc_decimal(&q);
    }
    assemble(neg, &q, prec)
}

/// `m * 5^prec`, or `None` when it leaves the u128 range (decimal bignum
/// territory).
fn pow5_mul(m: u64, prec: usize) -> Option<u128> {
    let mut acc = m as u128;
    for _ in 0..prec {
        acc = acc.checked_mul(5)?;
    }
    Some(acc)
}

/// Little-endian decimal digits (index 0 = least significant).
fn digits_from(mut n: u64) -> Vec<u8> {
    let mut v = Vec::with_capacity(20);
    while n >= 10 {
        v.push((n % 10) as u8);
        n /= 10;
    }
    v.push(n as u8);
    v
}

/// Multiply a little-endian decimal bignum by a small factor (2 or 5 here).
fn mul_small(dig: &mut Vec<u8>, factor: u32) {
    let mut carry = 0u32;
    for d in dig.iter_mut() {
        let t = u32::from(*d) * factor + carry;
        *d = (t % 10) as u8;
        carry = t / 10;
    }
    while carry > 0 {
        dig.push((carry % 10) as u8);
        carry /= 10;
    }
}

/// Most-significant-first decimal string of a little-endian digit vector.
fn digits_to_string(dig: &[u8]) -> String {
    let mut s = String::with_capacity(dig.len());
    for &d in dig.iter().rev() {
        s.push((b'0' + d) as char);
    }
    s
}

/// Add one to an unsigned decimal digit string.
fn inc_decimal(q: &str) -> String {
    let mut b = q.as_bytes().to_vec();
    for i in (0..b.len()).rev() {
        if b[i] == b'9' {
            b[i] = b'0';
        } else {
            b[i] += 1;
            return String::from_utf8(b).expect("digits are ascii");
        }
    }
    let mut out = Vec::with_capacity(b.len() + 1);
    out.push(b'1');
    out.extend_from_slice(&b);
    String::from_utf8(out).expect("digits are ascii")
}

/// Place the decimal point `prec` places from the right of the scaled
/// integer's digits (zero-padding on the left when needed) and add the sign.
fn assemble(neg: bool, digits: &str, prec: usize) -> String {
    let mut out = String::with_capacity(digits.len() + prec + 2);
    if neg {
        out.push('-');
    }
    if prec == 0 {
        out.push_str(digits);
        return out;
    }
    let len = digits.len();
    if len > prec {
        out.push_str(&digits[..len - prec]);
        out.push('.');
        out.push_str(&digits[len - prec..]);
    } else {
        out.push_str("0.");
        for _ in 0..prec - len {
            out.push('0');
        }
        out.push_str(digits);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{fmt_d, fmt_f};

    #[test]
    fn known_half_even_values() {
        // Exact binary halves round to even.
        assert_eq!(fmt_f(0.5, 0), "0");
        assert_eq!(fmt_f(1.5, 0), "2");
        assert_eq!(fmt_f(2.5, 0), "2");
        assert_eq!(fmt_f(-0.5, 0), "-0");
        assert_eq!(fmt_f(-3.5, 0), "-4");
        assert_eq!(fmt_f(0.125, 2), "0.12");
        assert_eq!(fmt_f(-0.125, 2), "-0.12");
        assert_eq!(fmt_f(0.0, 3), "0.000");
        // Negative zero keeps its sign, like C.
        assert_eq!(fmt_f(-0.0, 1), "-0.0");
        assert_eq!(fmt_f(72.0, 2), "72.00");
        assert_eq!(fmt_f(1e17, 0), "100000000000000000");
        // glibc-oracle anchors: 2.675 is really 2.67499999...
        assert_eq!(fmt_f(2.675, 2), "2.67");
        assert_eq!(fmt_f(1.0000005, 6), "1.000001");
        assert_eq!(fmt_f(1.00000025, 6), "1.000000");
        // Carry across the decimal point.
        assert_eq!(fmt_f(0.99999999, 3), "1.000");
        assert_eq!(fmt_f(9.9999999, 3), "10.000");
    }

    #[test]
    fn tiny_and_huge_magnitudes_edge_cases() {
        // Denormals: sign is still kept even when the digits vanish.
        // (At these precisions the u128 fast path handles them via its
        // "scaled value below 1/2" branch.)
        assert_eq!(fmt_f(5e-324, 6), "0.000000");
        assert_eq!(fmt_f(-5e-324, 2), "-0.00");
        assert_eq!(fmt_f(f64::MIN_POSITIVE, 3), "0.000");
        assert_eq!(fmt_f(-1e-300, 6), "-0.000000");

        // 1e300 leaves the u128 range: decimal bignum, no-rounding branch;
        // the integer part is 301 digits.
        const E300: &str = "1000000000000000052504760255204420248704468581108159154915854115511802457988908195786371375080447864043704443832883878176942523235360430575644792184786706982848387200926575803737830233794788090059368953234970799945081119038967640880074652742780142494579258788820056842838115669472196386865459400540160";
        assert_eq!(fmt_f(1e300, 0), E300);
        assert_eq!(fmt_f(1e300, 1), format!("{E300}.0"));
        assert_eq!(fmt_f(-1e300, 0), format!("-{E300}"));

        const F64_MAX: &str = "179769313486231570814527423731704356798070567525844996598917476803157260780028538760589558632766878171540458953514382464234321326889464182768467546703537516986049910576551282076245490090389328944075868508455133942304583236903222948165808559332123348274797826204144723168738177180919299881250404026184124858368";
        assert_eq!(fmt_f(f64::MAX, 0), F64_MAX);
        assert_eq!(fmt_f(f64::MAX, 6), format!("{F64_MAX}.000000"));
    }

    #[test]
    fn bignum_rounding_path_prec_beyond_u128() {
        // prec >= 56 makes m * 5^prec overflow u128 (5^60 > 2^138), so every
        // case here runs the decimal bignum -- including its t < 0 rounding
        // block.  Anchors verified against glibc printf("%.60f").
        // 2^-61 * 10^60 == 5^60 / 2 exactly: a true tie.  The floor
        // 433680868994201773602981120347976684570312 is even -> round down.
        let two_pow_neg = |n: i32| f64::from_bits(((1023 - n) as u64) << 52);
        assert_eq!(
            fmt_f(two_pow_neg(61), 60),
            "0.000000000000000000433680868994201773602981120347976684570312"
        );
        // 3 * 2^-61 * 10^60 == 3 * 5^60 / 2, also an exact tie, but this
        // floor is odd -> round up to ...053710938.
        assert_eq!(
            fmt_f(3.0 * two_pow_neg(61), 60),
            "0.000000000000000001301042606982605320808943361043930053710938"
        );
        // Non-tie bignum rounding (discarded digits neither 0 nor a half).
        assert_eq!(
            fmt_f(two_pow_neg(70), 60),
            "0.000000000000000000000847032947254300339068322500679641962051"
        );
        // Sign kept when every digit vanishes.
        assert_eq!(fmt_f(5e-324, 60), format!("0.{}", "0".repeat(60)));
        assert_eq!(fmt_f(-5e-324, 60), format!("-0.{}", "0".repeat(60)));
        // Trailing zeros beyond the exact expansion (0.1 has exactly 55
        // binary-exact decimal digits; prec 60 pads five zeros).
        assert_eq!(
            fmt_f(0.1, 60),
            "0.100000000000000005551115123125782702118158340454101562500000"
        );
    }

    #[test]
    fn non_finite_uses_c_forms() {
        assert_eq!(fmt_f(f64::INFINITY, 3), "inf");
        assert_eq!(fmt_f(f64::NEG_INFINITY, 3), "-inf");
        assert_eq!(fmt_f(f64::NAN, 0), "nan");
        assert_eq!(fmt_f(-f64::NAN, 2), "-nan");
    }

    #[test]
    fn fmt_d_matches_c_integer_printing() {
        assert_eq!(fmt_d(0), "0");
        assert_eq!(fmt_d(-42), "-42");
        assert_eq!(fmt_d(i64::MAX), "9223372036854775807");
        assert_eq!(fmt_d(i64::MIN), "-9223372036854775808");
    }
}
