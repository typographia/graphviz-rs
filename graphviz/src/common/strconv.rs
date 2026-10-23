//! C's numeric-parse prefixes — `strtod` (the full grammar: `inf`/`nan`,
//! hex floats, decimal floats), `strtol` base 10, and the `sscanf("%lf,%lf")`
//! shapes the `pos` grammars read through.  M1 T1.5 relocation (design §4):
//! moved verbatim from `gvc.rs` so `rich` (the spline `pos` scan,
//! `simpleScale`) and the engines (nop's `user_pos`, T2's dotgen) parse
//! attribute numbers through `common` instead of reaching into `gvc` —
//! the once-rule, one `strtod` for every caller.

/// C `isspace` (matches `\v`, unlike Rust's `is_ascii_whitespace`) followed
/// by `strtod`'s grammar: optional sign, then `inf`/`infinity`, `nan[(…)]`,
/// a hexadecimal float, or a decimal float. Returns the value and the
/// consumed byte length; `None` when no conversion happens (which is what
/// makes `sscanf`'s conversion count come up short).
/// C `strtod`'s prefix (the `pos` grammars of neatoinit.c read attribute
/// numbers through it).
pub(crate) fn c_strtod(s: &str) -> Option<(f64, usize)> {
    let bytes = s.as_bytes();
    let mut i = bytes
        .iter()
        .position(|b| !matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C))
        .unwrap_or(bytes.len());
    let negative = match bytes.get(i) {
        Some(b'-') => {
            i += 1;
            true
        }
        Some(b'+') => {
            i += 1;
            false
        }
        _ => false,
    };
    let body = &s[i..];
    let (value, used) = strtod_body(body)?;
    let value = if negative { -value } else { value };
    Some((value, i + used))
}

/// C `sscanf(s, "%lf,%lf") == 2`: two `%lf` conversions with the literal
/// comma matched in place (no whitespace skip), so `"10 ,20"` converts only
/// once and fails.  The `lp` grammars of `nop_init_graphs`//// `user_spline` read through it.
pub(crate) fn c_scan_lf_pair(s: &str) -> Option<(f64, f64)> {
    let (x, n) = c_strtod(s)?;
    if s.as_bytes().get(n) != Some(&b',') {
        return None;
    }
    let (y, _) = c_strtod(&s[n + 1..])?;
    Some((x, y))
}

/// [`c_strtod`] after the whitespace and sign.
fn strtod_body(s: &str) -> Option<(f64, usize)> {
    let lower = s.to_ascii_lowercase();
    // "infinity" must be tested first: strtod consumes the longest name
    if lower.starts_with("infinity") {
        return Some((f64::INFINITY, 8));
    }
    if lower.starts_with("inf") {
        return Some((f64::INFINITY, 3));
    }
    if let Some(rest) = lower.strip_prefix("nan") {
        // glibc also consumes a `(n-char-sequence)`
        let mut used = 3;
        if rest.as_bytes().first() == Some(&b'(')
            && let Some(close) = rest.bytes().position(|b| b == b')')
        {
            used += close + 1;
        }
        return Some((f64::NAN, used));
    }
    if lower.starts_with("0x") {
        // the sign was already peeled, so only the bare form can appear;
        // hex_float measures past the prefix, which belongs to the count
        return hex_float(&s[2..]).map(|(value, used)| (value, used + 2));
    }
    decimal_float(s)
}

/// A hexadecimal float after the `0x`: `hexdigits[.hexdigits][p[±]digits]`.
/// Long mantissas stop accumulating (with a matching binary exponent), so
/// extreme inputs lose low bits — the pos grammar's hex floats are a
/// curiosity, and glibc's exact rounding of those is not reproduced.
fn hex_float(s: &str) -> Option<(f64, usize)> {
    let bytes = s.as_bytes();
    let mut mantissa: u128 = 0;
    let mut exp2: i32 = 0;
    let mut i = 0;
    let mut digits = 0;
    while i < bytes.len() && bytes[i].is_ascii_hexdigit() {
        let digit = (bytes[i] as char).to_digit(16).expect("hexdigit") as u128;
        if mantissa >> 120 == 0 {
            mantissa = mantissa * 16 + digit;
        } else {
            exp2 += 4;
        }
        i += 1;
        digits += 1;
    }
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_hexdigit() {
            let digit = (bytes[i] as char).to_digit(16).expect("hexdigit") as u128;
            if mantissa >> 120 == 0 {
                mantissa = mantissa * 16 + digit;
                exp2 -= 4;
            }
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return None;
    }
    let rest = &s[i..];
    if rest.starts_with('p') || rest.starts_with('P') {
        let exp_bytes = &rest[1..];
        let (sign, magnitude) = match exp_bytes.as_bytes().first() {
            Some(b'-') => (-1, &exp_bytes[1..]),
            Some(b'+') => (1, &exp_bytes[1..]),
            _ => (1, exp_bytes),
        };
        let digits = magnitude.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 {
            let parsed: i64 = magnitude[..digits].parse().ok()?;
            exp2 = exp2.saturating_add(sign * parsed.clamp(-1 << 20, 1 << 20) as i32);
            i += 1 + digits;
        }
    }
    Some((mantissa as f64 * 2f64.powi(exp2), i))
}

/// A decimal float: `digits[.digits]` or `.digits`, plus an optional
/// exponent. Parsed with `f64::from_str` (both it and glibc's `strtod` are
/// correctly rounded).
fn decimal_float(s: &str) -> Option<(f64, usize)> {
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut digits = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
        digits += 1;
    }
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return None;
    }
    let mut end = i;
    if matches!(bytes.get(end), Some(b'e') | Some(b'E')) {
        let mut j = end + 1;
        if matches!(bytes.get(j), Some(b'+') | Some(b'-')) {
            j += 1;
        }
        let exp_digits = bytes[j..].iter().take_while(|b| b.is_ascii_digit()).count();
        if exp_digits > 0 {
            end = j + exp_digits;
        }
    }
    let value = s[..end].parse::<f64>().expect("validated float prefix");
    Some((value, end))
}

/// C `strtol(s, &endp, 10)`'s prefix: optional C whitespace and sign, then
/// base-10 digits, saturating at `LONG_MAX`/`LONG_MIN` (mirror of the CLI's
/// `atoi`, minus the int truncation `late_int` applies explicitly).
pub(crate) fn c_strtol(s: &str) -> Option<i64> {
    let bytes = s.as_bytes();
    let start = bytes
        .iter()
        .position(|b| !matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C))
        .unwrap_or(bytes.len());
    let (negative, digits_at) = match bytes.get(start) {
        Some(b'-') => (true, start + 1),
        Some(b'+') => (false, start + 1),
        _ => (false, start),
    };
    let count = bytes[digits_at..]
        .iter()
        .take_while(|b| b.is_ascii_digit())
        .count();
    if count == 0 {
        return None;
    }
    let mut acc: i64 = 0;
    for b in &bytes[digits_at..digits_at + count] {
        acc = if negative {
            acc.saturating_mul(10).saturating_sub(i64::from(b - b'0'))
        } else {
            acc.saturating_mul(10).saturating_add(i64::from(b - b'0'))
        };
    }
    Some(acc)
}

/// C `strtoul(s, &endp, 0)`: optional C whitespace and sign, then a base-0
/// integer — `0x`/`0X` hex, a leading `0` octal, else decimal — saturating at
/// `ULONG_MAX` and negating modulo 2^64 under a `-` (strtoul's wrap).  `None`
/// is "no conversion happened" (`endp == s`); the caller supplies the default.
pub(crate) fn c_strtoul_base0(s: &str) -> Option<u64> {
    let bytes = s.as_bytes();
    let start = bytes
        .iter()
        .position(|b| !matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C))
        .unwrap_or(bytes.len());
    let (negative, digits_at) = match bytes.get(start) {
        Some(b'-') => (true, start + 1),
        Some(b'+') => (false, start + 1),
        _ => (false, start),
    };
    let (base, digits_at) = match bytes.get(digits_at) {
        Some(b'0') => match bytes.get(digits_at + 1) {
            Some(b'x') | Some(b'X') => (16u32, digits_at + 2),
            _ => (8u32, digits_at),
        },
        _ => (10u32, digits_at),
    };
    let digit = |b: u8| -> Option<u64> {
        match b {
            b'0'..=b'9' => Some(u64::from(b - b'0')),
            b'a'..=b'f' => Some(u64::from(b - b'a' + 10)),
            b'A'..=b'F' => Some(u64::from(b - b'A' + 10)),
            _ => None,
        }
    };
    let mut acc: u64 = 0;
    let mut count = 0usize;
    for b in &bytes[digits_at..] {
        let Some(d) = digit(*b) else { break };
        if d >= u64::from(base) {
            break;
        }
        count += 1;
        acc = acc.saturating_mul(u64::from(base)).saturating_add(d);
    }
    if count == 0 {
        return None;
    }
    Some(if negative { acc.wrapping_neg() } else { acc })
}
