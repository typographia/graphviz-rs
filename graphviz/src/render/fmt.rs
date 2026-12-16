//! glibc-compatible fixed-point float formatting (`%.*f`).
const MAX_PREC: usize = 1074;
fn nonfinite(v: f64) -> Option<String> {
    if v.is_nan() {
        return Some(if v.is_sign_negative() { "-nan" } else { "nan" }.to_owned());
    }
    if v.is_infinite() {
        return Some(if v.is_sign_negative() { "-inf" } else { "inf" }.to_owned());
    }
    None
}
pub fn fmt_f(v: f64, prec: usize) -> String {
    let mut out = Vec::new();
    fmt_f_into(&mut out, v, prec);
    String::from_utf8(out).expect("digits and C text forms are ascii")
}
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
const MAX_SIG: usize = 1074;
fn decompose(v: f64) -> (u64, i32) {
    let bits = v.to_bits();
    let exp_field = ((bits >> 52) & 0x7ff) as i32;
    let frac = bits & ((1u64 << 52) - 1);
    if exp_field == 0 {
        (frac, -1074)
    } else {
        (frac | (1u64 << 52), exp_field - 1075)
    }
}
pub fn fmt_d(v: i64) -> String {
    v.to_string()
}
pub fn fmt_e(v: f64, prec: usize) -> String {
    if let Some(text) = nonfinite(v) {
        return text;
    }
    let neg = v.is_sign_negative();
    let prec = prec.min(MAX_SIG);
    let (m, e) = decompose(v);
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
pub fn fmt_g(v: f64, prec: usize) -> String {
    if let Some(text) = nonfinite(v) {
        return text;
    }
    let neg = v.is_sign_negative();
    let p = prec.clamp(1, MAX_SIG) as i32;
    let (m, e) = decompose(v);
    if m == 0 {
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
        push_e_form(&mut out, &digits, x, true);
    }
    out
}
fn sig_digits(m: u64, e: i32, n: usize) -> (String, i32) {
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
    let s = digits_to_string(&dig);
    let x = s.len() as i32 - 1 - d;
    if s.len() > n {
        let fb = s.as_bytes();
        let round_up = fb[n] > b'5'
            || (fb[n] == b'5'
                && (fb[n + 1..].iter().any(|&c| c != b'0') || (fb[n - 1] - b'0') & 1 == 1));
        let mut kept = s[..n].to_owned();
        if round_up {
            kept = inc_decimal(&kept);
        }
        if kept.len() > n {
            kept.truncate(n);
            return (kept, x + 1);
        }
        (kept, x)
    } else {
        let mut digits = s;
        digits.extend(std::iter::repeat_n('0', n - digits.len()));
        (digits, x)
    }
}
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
fn push_fraction(out: &mut String, frac: &str) {
    let kept = frac.trim_end_matches('0');
    if !kept.is_empty() {
        out.push('.');
        out.push_str(kept);
    }
}
fn fmt_finite_into(out: &mut Vec<u8>, v: f64, prec: usize) {
    debug_assert!(v.is_finite(), "hot path must only see finite values");
    let neg = v.is_sign_negative();
    let (m, e) = decompose(v);
    if m == 0 {
        assemble_into(out, neg, b"0", prec);
        return;
    }
    let t = e + prec as i32;
    if prec <= 20
        && let Some(s) = pow5_mul(m, prec)
    {
        if t >= 0 {
            let shift = t as u32;
            if shift <= s.leading_zeros() {
                let mut digits = [0u8; 64];
                let start = write_u128_msd(&mut digits, s << shift);
                assemble_into(out, neg, &digits[start..], prec);
                return;
            }
            debug_assert!(shift <= 991, "finite-double binary exponent bound");
            let mut limbs = [0u64; LIMB_SCRATCH];
            limbs[0] = s as u64;
            limbs[1] = (s >> 64) as u64;
            shl_limbs(&mut limbs, shift);
            let mut digits = [0u8; 340];
            let start = write_limbs_msd(&mut digits, &mut limbs);
            assemble_into(out, neg, &digits[start..], prec);
            return;
        } else {
            let d = (-t) as u32;
            let q: u128 = if d <= 127 {
                let den = 1u128 << d;
                let mut q = s >> d;
                let rem = s & (den - 1);
                let twice = rem << 1;
                if twice > den || (twice == den && (q & 1) == 1) {
                    q += 1;
                }
                q
            } else if d == 128 {
                u128::from(s > (1u128 << 127))
            } else {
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
const LIMB_SCRATCH: usize = 19;
const CHUNK: u128 = 10_000_000_000_000_000_000;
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
fn write_limbs_msd(buf: &mut [u8], limbs: &mut [u64]) -> usize {
    let mut n = limbs.len();
    while n > 0 && limbs[n - 1] == 0 {
        n -= 1;
    }
    debug_assert!(n > 0, "bignum path only runs on nonzero values");
    let mut i = buf.len();
    let mut chunk = [0u8; 19];
    while n > 0 {
        let mut rem: u128 = 0;
        for j in (0..n).rev() {
            let cur = (rem << 64) | u128::from(limbs[j]);
            limbs[j] = (cur / CHUNK) as u64;
            rem = cur % CHUNK;
        }
        while n > 0 && limbs[n - 1] == 0 {
            n -= 1;
        }
        for cell in chunk.iter_mut().rev() {
            *cell = b'0' + (rem % 10) as u8;
            rem /= 10;
        }
        if n == 0 {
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
fn fmt_finite_bignum(out: &mut Vec<u8>, m: u64, e: i32, t: i32, prec: usize, neg: bool) {
    let mut dig = digits_from(m);
    if t >= 0 {
        for _ in 0..prec {
            mul_small(&mut dig, 5);
        }
        for _ in 0..t {
            mul_small(&mut dig, 2);
        }
        assemble_into(out, neg, digits_to_string(&dig).as_bytes(), prec);
        return;
    }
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
// 5^0..5^20: the fast decimal path only runs for precision <= 20, so one
// multiply replaces the repeated multiply-by-5 loop.
const POW5: [u128; 21] = [
    1,
    5,
    25,
    125,
    625,
    3125,
    15625,
    78125,
    390625,
    1953125,
    9765625,
    48828125,
    244140625,
    1220703125,
    6103515625,
    30517578125,
    152587890625,
    762939453125,
    3814697265625,
    19073486328125,
    95367431640625,
];
fn pow5_mul(m: u64, prec: usize) -> Option<u128> {
    if prec < POW5.len() {
        return Some(m as u128 * POW5[prec]);
    }
    let mut acc = m as u128;
    for _ in 0..prec {
        acc = acc.checked_mul(5)?;
    }
    Some(acc)
}
fn digits_from(mut n: u64) -> Vec<u8> {
    let mut v = Vec::with_capacity(20);
    while n >= 10 {
        v.push((n % 10) as u8);
        n /= 10;
    }
    v.push(n as u8);
    v
}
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
fn digits_to_string(dig: &[u8]) -> String {
    let mut s = String::with_capacity(dig.len());
    for &d in dig.iter().rev() {
        s.push((b'0' + d) as char);
    }
    s
}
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
        assert_eq!(fmt_f(0.5, 0), "0");
        assert_eq!(fmt_f(1.5, 0), "2");
        assert_eq!(fmt_f(2.5, 0), "2");
        assert_eq!(fmt_f(-0.5, 0), "-0");
        assert_eq!(fmt_f(-3.5, 0), "-4");
        assert_eq!(fmt_f(0.125, 2), "0.12");
        assert_eq!(fmt_f(-0.125, 2), "-0.12");
        assert_eq!(fmt_f(0.0, 3), "0.000");
        assert_eq!(fmt_f(-0.0, 1), "-0.0");
        assert_eq!(fmt_f(72.0, 2), "72.00");
        assert_eq!(fmt_f(1e17, 0), "100000000000000000");
        assert_eq!(fmt_f(2.675, 2), "2.67");
        assert_eq!(fmt_f(1.0000005, 6), "1.000001");
        assert_eq!(fmt_f(1.00000025, 6), "1.000000");
        assert_eq!(fmt_f(0.99999999, 3), "1.000");
        assert_eq!(fmt_f(9.9999999, 3), "10.000");
    }
    #[test]
    fn tiny_and_huge_magnitudes_edge_cases() {
        assert_eq!(fmt_f(5e-324, 6), "0.000000");
        assert_eq!(fmt_f(-5e-324, 2), "-0.00");
        assert_eq!(fmt_f(f64::MIN_POSITIVE, 3), "0.000");
        assert_eq!(fmt_f(-1e-300, 6), "-0.000000");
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
        let two_pow_neg = |n: i32| f64::from_bits(((1023 - n) as u64) << 52);
        assert_eq!(
            fmt_f(two_pow_neg(61), 60),
            "0.000000000000000000433680868994201773602981120347976684570312"
        );
        assert_eq!(
            fmt_f(3.0 * two_pow_neg(61), 60),
            "0.000000000000000001301042606982605320808943361043930053710938"
        );
        assert_eq!(
            fmt_f(two_pow_neg(70), 60),
            "0.000000000000000000000847032947254300339068322500679641962051"
        );
        assert_eq!(fmt_f(5e-324, 60), format!("0.{}", "0".repeat(60)));
        assert_eq!(fmt_f(-5e-324, 60), format!("-0.{}", "0".repeat(60)));
        assert_eq!(
            fmt_f(0.1, 60),
            "0.100000000000000005551115123125782702118158340454101562500000"
        );
    }
    #[test]
    fn binary_limb_path_matches_decimal_bignum_everywhere() {
        fn xorshift(seed: &mut u64) -> u64 {
            *seed ^= *seed << 13;
            *seed ^= *seed >> 7;
            *seed ^= *seed << 17;
            *seed
        }
        let mut seed = 0x9E3779B97F4A7C15u64;
        let check = |bits: u64, prec: usize| {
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
            let neg = v.is_sign_negative();
            let mut slow = Vec::new();
            super::fmt_finite_bignum(&mut slow, m, e, t, prec, neg);
            let mut fast = Vec::new();
            super::fmt_f_into(&mut fast, v, prec);
            assert_eq!(fast, slow, "bits {bits:#018x} prec {prec}");
        };
        for t in 960..=991 {
            check(((t - 2 + 1023) as u64) << 52, 2);
        }
        for _ in 0..200_000 {
            let bits = xorshift(&mut seed) & ((1u64 << 63) - 1);
            let prec = (xorshift(&mut seed) % 21) as usize;
            check(bits, prec);
        }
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
    fn non_finite_uses_c_forms() {
        assert_eq!(fmt_f(f64::INFINITY, 3), "inf");
        assert_eq!(fmt_f(f64::NEG_INFINITY, 3), "-inf");
        assert_eq!(fmt_f(f64::NAN, 0), "nan");
        assert_eq!(fmt_f(-f64::NAN, 2), "-nan");
    }
}
