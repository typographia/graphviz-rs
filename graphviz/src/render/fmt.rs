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

/// The C `printf` spelling of the non-finite values, shared by all three
/// conversion styles: `inf`/`-inf`/`nan`/`-nan` (glibc prints `nan`'s sign
/// bit, and none of them grows a decimal point or exponent). `None` when `v`
/// is finite.
fn nonfinite(v: f64) -> Option<String> {
    if v.is_nan() {
        return Some(if v.is_sign_negative() { "-nan" } else { "nan" }.to_owned());
    }
    if v.is_infinite() {
        return Some(if v.is_sign_negative() { "-inf" } else { "inf" }.to_owned());
    }
    None
}

/// Format `v` the way glibc `printf("%.*f", prec, v)` does: round-half-even
/// applied to the exact binary value, `inf`/`-inf`/`nan`/`-nan` C forms, and
/// the sign kept even for results that round to zero.
pub fn fmt_f(v: f64, prec: usize) -> String {
    let mut out = Vec::new();
    fmt_f_into(&mut out, v, prec);
    String::from_utf8(out).expect("digits and C text forms are ascii")
}

/// [`fmt_f`] writing straight into `out` — the same digits, no intermediate
/// `String`. Every SVG coordinate reaches its page buffer through here
/// (rich's `print_double_into`), so the exact-float arithmetic is the only
/// work the hot path does; the digit scratch lives on the stack.
pub fn fmt_f_into(out: &mut Vec<u8>, v: f64, prec: usize) {
    if v.is_nan() {
        out.extend_from_slice(if v.is_sign_negative() {
            b"-nan" as &[u8]
        } else {
            b"nan"
        });
        return;
    }
    if v.is_infinite() {
        out.extend_from_slice(if v.is_sign_negative() {
            b"-inf" as &[u8]
        } else {
            b"inf"
        });
        return;
    }
    fmt_finite_into(out, v, prec.min(MAX_PREC));
}

/// Upper bound on the significant digits the exact decimal expansion of any
/// double can supply: a subnormal expands to `m * 5^1074`, i.e. at most 16
/// mantissa digits on top of the 751 digits of `5^1074`.  Requesting more
/// than [`MAX_SIG`] significant digits can therefore only ever append zeros
/// to the output, so clamping never changes a digit that survives -- it only
/// keeps the digit loops and the output buffer bounded (same contract as
/// [`MAX_PREC`]).
const MAX_SIG: usize = 1074;

/// IEEE-754 decomposition of a finite double: `|v| == m * 2^e` with `m` an
/// integer `<= 2^53` (subnormals included, no implicit bit) and `e` the
/// binary exponent.
fn decompose(v: f64) -> (u64, i32) {
    let bits = v.to_bits();
    let exp_field = ((bits >> 52) & 0x7ff) as i32;
    let frac = bits & ((1u64 << 52) - 1);
    if exp_field == 0 {
        // Subnormal (or zero): no implicit bit, fixed exponent.
        (frac, -1074)
    } else {
        (frac | (1u64 << 52), exp_field - 1075)
    }
}

/// Format `v` the way C prints a `long long` (`%lld`); integer formatting has
/// no rounding degree of freedom, so `i64::to_string` == `%lld` exactly.
pub fn fmt_d(v: i64) -> String {
    v.to_string()
}

/// Format `v` the way glibc `printf("%.*e", prec, v)` does: `prec + 1`
/// significant digits of the exact binary value rounded half-to-even, then
/// C's exponent form `e+-XX` -- a sign and at least two digits, three as soon
/// as the magnitude reaches 100 (`1.000000e+100`).  A rounding carry that
/// passes a power of ten bumps the exponent (`printf("%.1e", 9.99)` ==
/// `1.0e+01`).
pub fn fmt_e(v: f64, prec: usize) -> String {
    if let Some(text) = nonfinite(v) {
        return text;
    }
    let neg = v.is_sign_negative();
    let prec = prec.min(MAX_SIG);
    let (m, e) = decompose(v);
    // `prec + 1` significant digits; zero has no leading nonzero digit, so it
    // gets an all-zero digit string whose exponent is 0 (`0e+00`), the sign
    // still kept (`printf("%.0e", -0.0)` == "-0e+00").
    let (digits, x) = if m == 0 {
        ("0".repeat(prec + 1), 0)
    } else {
        sig_digits(m, e, prec + 1)
    };
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    push_e_form(&mut out, &digits, x, false);
    out
}

/// Format `v` the way glibc `printf("%.*g", prec, v)` does.  `prec` counts
/// significant digits, with `0` meaning `1`; let `X` be the decimal exponent
/// of the value *after* rounding to that many digits.  For `-4 <= X < P` the
/// result is the `%f` form with precision `P - 1 - X`, otherwise the `%e`
/// form with precision `P - 1`; trailing fraction zeros (and then the point)
/// are removed, but at least one digit always stays.  `inf`/`nan` carry no
/// exponent in this style.
pub fn fmt_g(v: f64, prec: usize) -> String {
    if let Some(text) = nonfinite(v) {
        return text;
    }
    let neg = v.is_sign_negative();
    let p = prec.clamp(1, MAX_SIG) as i32;
    let (m, e) = decompose(v);
    if m == 0 {
        // +-0 is %f style with all digits stripped away but one.
        let mut out = String::new();
        if neg {
            out.push('-');
        }
        out.push('0');
        return out;
    }
    let (digits, x) = sig_digits(m, e, p as usize);
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    if x >= -4 && x < p {
        // %f style with precision p - 1 - x: the point sits after x + 1
        // digits, which is exactly how many the rounded digit string owns
        // before it (for x < 0 the leading zeros are part of that precision).
        if x < 0 {
            out.push('0');
            let mut frac = String::with_capacity((-x - 1) as usize + digits.len());
            for _ in 0..(-x - 1) {
                frac.push('0');
            }
            frac.push_str(&digits);
            push_fraction(&mut out, &frac);
        } else {
            let int_len = (x + 1) as usize;
            out.push_str(&digits[..int_len]);
            push_fraction(&mut out, &digits[int_len..]);
        }
    } else {
        // %e style with precision p - 1 (the digit string already holds p
        // digits, i.e. one for the integer position and p - 1 after the
        // point).
        push_e_form(&mut out, &digits, x, true);
    }
    out
}

/// Round the exact decimal expansion of a finite `|v| = m * 2^e` to `n`
/// significant digits -- round-half-to-even decided on the exact value, the
/// same discipline as [`fmt_f`] -- and return those digits together with `x`,
/// the decimal exponent of the leading one: `|v| ~= d1.d2...dn * 10^x`.  The
/// returned digit string is exactly `n` characters long, zero-padded when the
/// exact expansion is shorter than the requested precision, and its leading
/// digit is nonzero (only `+-0` has none, and callers special-case it).
fn sig_digits(m: u64, e: i32, n: usize) -> (String, i32) {
    // |v| * 10^d == M with M = m * 5^(-e) for e < 0 and M = m * 2^e for
    // e >= 0: the exact expansion is M's digits with the point `d` places
    // from the right, so the leading digit sits at 10^(len - 1 - d).
    let mut dig = digits_from(m);
    let d = if e >= 0 {
        for _ in 0..e {
            mul_small(&mut dig, 2);
        }
        0
    } else {
        for _ in 0..(-e) {
            mul_small(&mut dig, 5);
        }
        -e
    };
    // Most-significant-first, as the rounding below wants.
    let s = digits_to_string(&dig);
    let x = s.len() as i32 - 1 - d;

    if s.len() > n {
        // Round at the (n+1)-th digit, half-to-even: up when the first
        // discarded digit beats 5, or on an exact tie when the last kept one
        // is odd.
        let fb = s.as_bytes();
        let round_up = fb[n] > b'5'
            || (fb[n] == b'5'
                && (fb[n + 1..].iter().any(|&c| c != b'0') || (fb[n - 1] - b'0') & 1 == 1));
        let mut kept = s[..n].to_owned();
        if round_up {
            kept = inc_decimal(&kept);
        }
        if kept.len() > n {
            // All nines carried over: "99..9" -> "100..0" is the leading 1
            // plus n - 1 zeros at the next exponent up.
            kept.truncate(n);
            return (kept, x + 1);
        }
        (kept, x)
    } else {
        // The exact expansion is shorter than n digits: pad with the zeros
        // the requested precision still prints.
        let mut digits = s;
        digits.extend(std::iter::repeat_n('0', n - digits.len()));
        (digits, x)
    }
}

/// Append `digits[0]` and, when more than one digit is given, the point and
/// the rest -- trailing zeros stripped when `trim` (`%g`) -- followed by the
/// `e+-XX` exponent (two digits minimum, three from 100 on).
fn push_e_form(out: &mut String, digits: &str, x: i32, trim: bool) {
    out.push_str(&digits[..1]);
    if digits.len() > 1 {
        if trim {
            push_fraction(out, &digits[1..]);
        } else {
            out.push('.');
            out.push_str(&digits[1..]);
        }
    }
    out.push('e');
    out.push(if x < 0 { '-' } else { '+' });
    let mut a = x.unsigned_abs();
    if a < 10 {
        out.push('0');
    }
    // |x| <= 324 (5e-324), so three digits always suffice; no allocation.
    let mut buf = [0u8; 3];
    let mut i = buf.len();
    loop {
        i -= 1;
        buf[i] = b'0' + (a % 10) as u8;
        a /= 10;
        if a == 0 {
            break;
        }
    }
    out.push_str(std::str::from_utf8(&buf[i..]).expect("digits are ascii"));
}

/// Append a fraction only once its trailing zeros are gone, dropping the
/// point with them (`printf("%.*g")` stripping); an all-zero fraction
/// disappears entirely, leaving at least the integer digit.
fn push_fraction(out: &mut String, frac: &str) {
    let kept = frac.trim_end_matches('0');
    if !kept.is_empty() {
        out.push('.');
        out.push_str(kept);
    }
}

/// Rounding/assembly for a finite `v`, appending to `out`. The u128 fast
/// path (every coordinate the dot engine produces: `prec <= 20` and the
/// scaled product inside the u128) runs with zero heap traffic — the digits
/// are decimal-expanded into a fixed stack scratch and assembled in place.
/// Anything the fast path declines falls to [`fmt_finite_bignum`] unchanged.
fn fmt_finite_into(out: &mut Vec<u8>, v: f64, prec: usize) {
    debug_assert!(v.is_finite(), "hot path must only see finite values");
    let neg = v.is_sign_negative();
    let (m, e) = decompose(v);
    if m == 0 {
        // +-0: C keeps the sign (`printf("%.1f", -0.0)` == "-0.0").
        assemble_into(out, neg, b"0", prec);
        return;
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
                let mut digits = [0u8; 64]; // u128: at most 39 decimal digits
                let start = write_u128_msd(&mut digits, s << shift);
                assemble_into(out, neg, &digits[start..], prec);
                return;
            }
            // s * 2^shift leaves the u128 range (huge coordinate magnitudes
            // are exactly this class) but is still a tiny binary bignum:
            // s < 2^100 and shift <= 971 + 20 bound the product by 2^1091.
            // Shift in binary (limb-wise, near-free), then convert to
            // decimal once -- no per-step decimal carries.
            debug_assert!(shift <= 991, "finite-double binary exponent bound");
            let mut limbs = [0u64; LIMB_SCRATCH];
            limbs[0] = s as u64;
            limbs[1] = (s >> 64) as u64;
            shl_limbs(&mut limbs, shift);
            let mut digits = [0u8; 340]; // 2^1091 expands to <= 329 digits
            let start = write_limbs_msd(&mut digits, &mut limbs);
            assemble_into(out, neg, &digits[start..], prec);
            return;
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
            let mut digits = [0u8; 64];
            let start = write_u128_msd(&mut digits, q);
            assemble_into(out, neg, &digits[start..], prec);
            return;
        }
    }
    fmt_finite_bignum(out, m, e, t, prec, neg);
}

/// `q`'s decimal digits, most-significant first, into `buf`; returns the
/// index of the leading digit (`u128` never exceeds 39 digits, and 64 slots
/// bound the scratch). Stack-only counterpart of `u128::to_string`.
fn write_u128_msd(buf: &mut [u8; 64], mut q: u128) -> usize {
    let mut i = buf.len();
    loop {
        i -= 1;
        buf[i] = b'0' + (q % 10) as u8;
        q /= 10;
        if q == 0 {
            break;
        }
    }
    i
}

/// Limbs of scratch room for the shifted binary bignum: two limbs for
/// `s < 2^100` plus the 15 whole words of the largest shift (991) and one
/// carried bit -- 18 used, one spare.
const LIMB_SCRATCH: usize = 19;

/// `10^19`, the widest power of ten below `2^64`; the decimal-conversion
/// chunk. `rem < 10^19` keeps `(rem << 64) | limb` inside a `u128`.
const CHUNK: u128 = 10_000_000_000_000_000_000;

/// Shift a little-endian u64-limb bignum left by `shift` bits in place.
/// Exact by construction: a bit shift loses nothing.
fn shl_limbs(limbs: &mut [u64], shift: u32) {
    let words = (shift / 64) as usize;
    let bits = shift % 64;
    if words > 0 {
        limbs.copy_within(..limbs.len() - words, words);
        limbs[..words].fill(0);
    }
    if bits > 0 {
        let mut carry = 0u64;
        for limb in limbs.iter_mut() {
            let next = *limb >> (64 - bits);
            *limb = (*limb << bits) | carry;
            carry = next;
        }
    }
}

/// Decimal digits of a little-endian u64-limb binary bignum, most-significant
/// first into `buf`; returns the index of the leading digit. Exactness: the
/// only arithmetic is division by [`CHUNK`] -- `10^19` divides the binary
/// bignum with remainder `rem < 10^19`, and `(rem << 64) | limb` never
/// truncates a `u128`, so every digit is the integer's true digit. The value
/// zero comes out as the single digit `0`.
fn write_limbs_msd(buf: &mut [u8], limbs: &mut [u64]) -> usize {
    let mut n = limbs.len();
    while n > 0 && limbs[n - 1] == 0 {
        n -= 1;
    }
    debug_assert!(n > 0, "bignum path only runs on nonzero values");
    let mut i = buf.len();
    let mut chunk = [0u8; 19];
    while n > 0 {
        // One full division of the active limbs by 10^19.
        let mut rem: u128 = 0;
        for j in (0..n).rev() {
            let cur = (rem << 64) | u128::from(limbs[j]);
            limbs[j] = (cur / CHUNK) as u64;
            rem = cur % CHUNK;
        }
        while n > 0 && limbs[n - 1] == 0 {
            n -= 1;
        }
        // `rem < 10^19`: exactly 19 digits, zero-padded.
        for cell in chunk.iter_mut().rev() {
            *cell = b'0' + (rem % 10) as u8;
            rem /= 10;
        }
        if n == 0 {
            // Most significant chunk: strip its leading zeros.
            let first = chunk.iter().position(|&c| c != b'0').unwrap_or(18);
            let lead = &chunk[first..];
            i -= lead.len();
            buf[i..i + lead.len()].copy_from_slice(lead);
        } else {
            i -= chunk.len();
            buf[i..i + chunk.len()].copy_from_slice(&chunk);
        }
    }
    i
}

/// Decimal bignum fallback for `prec > 20` (the rounding block is the only
/// thing it owns now): the binary-limb path above covers every `prec <= 20`
/// case, shifted or not.
fn fmt_finite_bignum(out: &mut Vec<u8>, m: u64, e: i32, t: i32, prec: usize, neg: bool) {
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
        assemble_into(out, neg, digits_to_string(&dig).as_bytes(), prec);
        return;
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
    assemble_into(out, neg, q.as_bytes(), prec);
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
/// Byte-level twin of the original `assemble` (`String` form): the digit
/// bytes are ASCII by construction, so the projection to `String` was a
/// per-coordinate heap round trip with no information content.
fn assemble_into(out: &mut Vec<u8>, neg: bool, digits: &[u8], prec: usize) {
    if neg {
        out.push(b'-');
    }
    if prec == 0 {
        out.extend_from_slice(digits);
        return;
    }
    let len = digits.len();
    if len > prec {
        out.extend_from_slice(&digits[..len - prec]);
        out.push(b'.');
        out.extend_from_slice(&digits[len - prec..]);
    } else {
        out.extend_from_slice(b"0.");
        for _ in 0..prec - len {
            out.push(b'0');
        }
        out.extend_from_slice(digits);
    }
}

#[cfg(test)]
mod tests {
    use super::fmt_f;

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
    fn binary_limb_path_matches_decimal_bignum_everywhere() {
        // Differential proof of the shifted binary-limb fast path: for every
        // finite value the decimal bignum (`fmt_finite_bignum`, unchanged)
        // and the binary-limb path must produce byte-identical digits.  The
        // value sweep pins both exact-tie shapes (odd/even floors) and
        // random bit patterns across the whole magnitude range the shifted
        // path serves (t in 0..=991), the u128 in-range boundary
        // (t <= s.leading_zeros()), and the bignum-side sizes just past it.
        fn xorshift(seed: &mut u64) -> u64 {
            *seed ^= *seed << 13;
            *seed ^= *seed >> 7;
            *seed ^= *seed << 17;
            *seed
        }
        let mut seed = 0x9E3779B97F4A7C15u64;
        let mut check = |bits: u64, prec: usize| {
            let v = f64::from_bits(bits);
            if !v.is_finite() {
                return;
            }
            let (m, e) = super::decompose(v.abs());
            if m == 0 {
                return;
            }
            let t = e + prec as i32;
            if !(0..=991).contains(&t) {
                return;
            }
            // Slow reference: the unchanged decimal bignum, assembled the
            // same way.
            let neg = v.is_sign_negative();
            let mut slow = Vec::new();
            super::fmt_finite_bignum(&mut slow, m, e, t, prec, neg);
            let mut fast = Vec::new();
            super::fmt_f_into(&mut fast, v, prec);
            assert_eq!(fast, slow, "bits {bits:#018x} prec {prec}");
        };
        // 2^-61 * 10^60-style exact ties through the shifted path at prec 2:
        // pick exponents so the scaled product crosses the u128 boundary.
        for t in 960..=991 {
            // m = 2^52 (frac 0), binary exponent t - 2 so t = e + prec.
            check(((t - 2 + 1023) as u64) << 52, 2);
        }
        // Random mantissas across the whole exponent range, prec 0..=20
        // (covers the tie-heavy low bits and both boundary sides).
        for _ in 0..200_000 {
            let bits = xorshift(&mut seed) & ((1u64 << 63) - 1);
            let prec = (xorshift(&mut seed) % 21) as usize;
            check(bits, prec);
        }
        // Named anchors: huge coordinate magnitudes of the perf corpus class.
        for (v, prec) in [
            (2.38e48_f64, 2),
            (f64::from_bits(0x7FE0_0000_0000_0000), 2),
            (1e300, 0),
            (f64::MAX, 20),
            (f64::from_bits(0x7FEF_FFFF_FFFF_FFFF), 2),
        ] {
            let mut out = Vec::new();
            super::fmt_f_into(&mut out, v, prec);
            let neg = v.is_sign_negative();
            let (m, e) = super::decompose(v.abs());
            let mut slow = Vec::new();
            super::fmt_finite_bignum(&mut slow, m, e, e + prec as i32, prec, neg);
            assert_eq!(out, slow);
        }
    }

    #[test]
    fn non_finite_uses_c_forms() {        assert_eq!(fmt_f(f64::INFINITY, 3), "inf");
        assert_eq!(fmt_f(f64::NEG_INFINITY, 3), "-inf");
        assert_eq!(fmt_f(f64::NAN, 0), "nan");
        assert_eq!(fmt_f(-f64::NAN, 2), "-nan");
    }
}
