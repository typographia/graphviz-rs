//! The number and string spellings the plain-text device cores share:
//! `gvprintnum`, `gvprintdouble`, `gvprintpointf` (gvdevice.c:470-551) and
//! `gvputs_nonascii` (:286-296).  fig, pic and tk all print coordinates
//! through these, so their bytes are identical to C's down to the leading
//! `0` that `gvprintnum` strips from `0.5`.

use crate::render::fmt::fmt_f;
use crate::common::shape::Pt;

/// C: `gvprintnum` (gvdevice.c:430-468): `%.03f`, trailing zeros and the
/// period trimmed, a leading `0` dropped from `0.x`/`-0.x`, and the
/// `±999999999999999.99` clamp for values outside the working range.
pub fn num(v: f64) -> String {
    const LIMIT: f64 = 999_999_999_999_999.99;
    if v < -LIMIT {
        return "-999999999999999.99".to_string();
    }
    if v > LIMIT {
        return "999999999999999.99".to_string();
    }
    let mut s = fmt_f(v, 3);
    if let Some(dot) = s.rfind('.') {
        // `agxbuf_trim_zeros` (agxbuf.h:382-427): drop trailing zeros and
        // then the period; a leftover `-0` becomes `0`
        let bytes = s.as_bytes();
        let mut end = s.len();
        while end > dot {
            if end - 1 == dot {
                end -= 1;
                break;
            }
            if bytes[end - 1] != b'0' {
                break;
            }
            end -= 1;
        }
        s.truncate(end);
        if s == "-0" {
            s = "0".to_string();
        }
    }
    if let Some(rest) = s.strip_prefix("0.") {
        return format!(".{rest}");
    }
    if let Some(rest) = s.strip_prefix("-0.") {
        return format!("-.{rest}");
    }
    s
}

/// [`num`] appended to a byte buffer.
pub fn num_into(out: &mut Vec<u8>, v: f64) {
    out.extend_from_slice(num(v).as_bytes());
}

/// C: `gvprintdouble` (gvdevice.c:513-528) — `%.02f` with `gv_trim_zeros`'
/// two-digit rule, and `0` for anything in (-0.005, 0.005).
pub fn double_into(out: &mut Vec<u8>, v: f64) {
    crate::rich::print_double_into(out, v);
}

/// C: `gvprintpointf` (gvdevice.c:530-542): `<x> <y>`, no separator around
/// the space beyond the single blank.
pub fn point(p: Pt) -> String {
    format!("{} {}", num(p.0), num(p.1))
}

/// C: `gvprintpointflist` (gvdevice.c:544-551): points separated by one
/// blank, no trailing separator.
pub fn point_list(pts: &[Pt]) -> String {
    let mut s = String::new();
    for (i, p) in pts.iter().enumerate() {
        if i > 0 {
            s.push(' ');
        }
        s.push_str(&point(*p));
    }
    s
}

/// C: `gvputs_nonascii` (gvdevice.c:286-296): a backslash is doubled, ASCII
/// bytes pass through, and every byte >= 0x80 is printed as `%03o` of the
/// *sign-extended* `char` — so a UTF-8 lead byte 0xC3 comes out as the
/// 11-digit octal of `(unsigned)(char)0xC3`.
pub fn puts_nonascii(out: &mut Vec<u8>, s: &str) {
    // the model stores the Latin-1 projection (one char per input byte), so
    // each char is one output byte
    for c in s.chars() {
        let b = c as u32 as u8;
        if b == b'\\' {
            out.extend_from_slice(b"\\\\");
        } else if b < 0x80 {
            out.push(b);
        } else {
            let _ = std::io::Write::write_fmt(out, format_args!("{:o}", (b as i8 as i32) as u32));
        }
    }
}

/// Appends a Latin-1-projected string as raw bytes: the model keeps one
/// `char` per input byte (see `crate::common::shape::text`), and C prints
/// those bytes verbatim, so a plain `as_bytes()` would re-encode them as
/// UTF-8 and corrupt every non-ASCII name, comment or label.
pub fn push_latin1(out: &mut Vec<u8>, s: &str) {
    if s.is_ascii() {
        out.extend_from_slice(s.as_bytes());
        return;
    }
    for c in s.chars() {
        debug_assert!(
            c as u32 <= 0xFF,
            "model holds a char above U+00FF: non-Latin-1 projection"
        );
        out.push(c as u8);
    }
}

/// C: `PS2INCH(a)` (const.h) — points to inches.
pub fn ps2inch(v: f64) -> f64 {
    v / 72.0
}
