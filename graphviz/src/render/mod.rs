//! Render-path helpers shared by the output formats.

pub mod fmt;
pub mod plain;
pub mod svg;

/// C: `init_job_viewport`'s size fitting (emit.c:3376-3386) — the zoom a
/// `size` graph attribute would apply to a drawing whose page box measures
/// `drawing` points (the layout bb plus the renderer's default pad, which is
/// 4 for the svg core and 0 for the dot core).  `None` when no scale applies:
/// nothing parsed positive, or the drawing already fits (`!` only grows a
/// drawing, so an exactly-fitting `!` also stays at zoom 1).
pub fn size_zoom(size: Option<&str>, drawing: (f64, f64)) -> Option<f64> {
    let (size, bang) = getdoubles2ptf(size?)?;
    if !(size.0 > 0.001 && size.1 > 0.001) {
        return None;
    }
    let mut sz = drawing;
    if sz.0 <= 0.001 {
        sz.0 = size.0;
    }
    if sz.1 <= 0.001 {
        sz.1 = size.1;
    }
    if size.0 < sz.0 || size.1 < sz.1 || (bang && size.0 > sz.0 && size.1 > sz.1) {
        Some((size.0 / sz.0).min(size.1 / sz.1))
    } else {
        None
    }
}

/// C: `getdoubles2ptf` (input.c:476-501) — `sscanf(p, "%lf,%lf%c")`, falling
/// back to `sscanf(p, "%lf%c")` when the two-double form does not convert two
/// positive values; `POINTS()` rounds whole points.  Returns the size in
/// points and whether the value ended in `!` (the `filled` flag
/// `init_job_viewport` reads).
fn getdoubles2ptf(p: &str) -> Option<((f64, f64), bool)> {
    // `i = sscanf(p, "%lf,%lf%c", &xf, &yf, &c)`
    let (mut i, mut c) = (0, '\0');
    let (mut xf, mut yf) = (0.0, 0.0);
    if let Some((v, at)) = scan_lf(p, 0) {
        i = 1;
        xf = v;
        if p.as_bytes().get(at) == Some(&b',')
            && let Some((v2, at2)) = scan_lf(p, at + 1)
        {
            i = 2;
            yf = v2;
            if let Some(ch) = p[at2..].chars().next() {
                c = ch;
                i += 1;
            }
        }
    }
    if i > 1 && xf > 0.0 && yf > 0.0 {
        return Some(((points(xf), points(yf)), c == '!'));
    }
    // else `i = sscanf(p, "%lf%c", &xf, &c)`
    let (v, at) = scan_lf(p, 0)?;
    if v <= 0.0 {
        return None;
    }
    let c = p[at..].chars().next().unwrap_or('\0');
    Some(((points(v), points(v)), c == '!'))
}

/// `sscanf`'s `%lf` at `from`: C whitespace, then a `strtod` decimal prefix
/// (`digits[.digits][e[±]digits]`; gvc's attribute numbers are decimals).
/// Returns the value and the index past it.
fn scan_lf(s: &str, from: usize) -> Option<(f64, usize)> {
    let b = s.as_bytes();
    let mut i = from;
    while matches!(b.get(i), Some(b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C)) {
        i += 1;
    }
    let start = i;
    let mut digits = 0;
    if matches!(b.get(i), Some(b'+') | Some(b'-')) {
        i += 1;
    }
    while matches!(b.get(i), Some(c) if c.is_ascii_digit()) {
        i += 1;
        digits += 1;
    }
    if matches!(b.get(i), Some(b'.')) {
        let mut j = i + 1;
        while matches!(b.get(j), Some(c) if c.is_ascii_digit()) {
            j += 1;
            digits += 1;
        }
        if digits > 0 {
            i = j;
        }
    }
    if digits == 0 {
        return None;
    }
    let mut end = i;
    if matches!(b.get(end), Some(b'e') | Some(b'E')) {
        let mut j = end + 1;
        if matches!(b.get(j), Some(b'+') | Some(b'-')) {
            j += 1;
        }
        let exp = b[j..].iter().take_while(|c| c.is_ascii_digit()).count();
        if exp > 0 {
            end = j + exp;
        }
    }
    Some((s[start..end].parse::<f64>().ok()?, end))
}

/// `POINTS(a_inches)` (const.h): `ROUND(a_inches * POINTS_PER_INCH)`.
fn points(inches: f64) -> f64 {
    (inches * 72.0 + 0.5).floor()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Probed zooms (`dot -Knop1 -Tsvg`'s `scale(…)` factor) on a drawing
    /// whose page box is 262×144: the two-double, single-double, `!` and junk
    /// tail forms all read through `getdoubles2ptf`, and `POINTS` rounds
    /// (`0.05in` = 3.6pt lands as 4pt).
    #[test]
    fn size_zoom_mirrors_the_reference_readings() {
        let drawing = (262.0, 144.0);
        let zoom = |s: &str| size_zoom(Some(s), drawing);
        assert!((zoom("1,1").unwrap() - 72.0 / 262.0).abs() < 1e-9);
        assert_eq!(zoom("100,100"), None, "the drawing fits");
        assert!((zoom("8.05,8.05!").unwrap() - 580.0 / 262.0).abs() < 1e-9);
        assert!((zoom("3.5,1.9!").unwrap() - 137.0 / 144.0).abs() < 1e-9);
        assert!((zoom("0.05,0.05").unwrap() - 4.0 / 262.0).abs() < 1e-9);
        assert!((zoom("3").unwrap() - 216.0 / 262.0).abs() < 1e-9);
        assert!((zoom("3,abc").unwrap() - 216.0 / 262.0).abs() < 1e-9);
        assert_eq!(zoom(""), None);
        assert_eq!(zoom("abc"), None);
        assert_eq!(zoom("0,0"), None);
        assert_eq!(size_zoom(None, drawing), None);
        // an exactly-fitting drawing needs no scale, `!` or not
        assert_eq!(zoom("3.638,2"), None);
        assert_eq!(zoom("3.638,2!"), None);
    }
}
