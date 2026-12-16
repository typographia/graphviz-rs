//! C's numeric-parse prefixes — `strtod` (the full grammar: `inf`/`nan`,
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
pub(crate) fn c_scan_lf_pair(s: &str) -> Option<(f64, f64)> {
    let (x, n) = c_strtod(s)?;
    if s.as_bytes().get(n) != Some(&b',') {
        return None;
    }
    let (y, _) = c_strtod(&s[n + 1..])?;
    Some((x, y))
}
fn strtod_body(s: &str) -> Option<(f64, usize)> {
    let lower = s.to_ascii_lowercase();
    if lower.starts_with("infinity") {
        return Some((f64::INFINITY, 8));
    }
    if lower.starts_with("inf") {
        return Some((f64::INFINITY, 3));
    }
    if let Some(rest) = lower.strip_prefix("nan") {
        let mut used = 3;
        if rest.as_bytes().first() == Some(&b'(')
            && let Some(close) = rest.bytes().position(|b| b == b')')
        {
            used += close + 1;
        }
        return Some((f64::NAN, used));
    }
    if lower.starts_with("0x") {
        return hex_float(&s[2..]).map(|(value, used)| (value, used + 2));
    }
    decimal_float(s)
}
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
