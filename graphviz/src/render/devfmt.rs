//! The number and string spellings the plain-text device cores share:
use crate::common::shape::Pt;
use crate::render::fmt::fmt_f;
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
pub fn num_into(out: &mut Vec<u8>, v: f64) {
    out.extend_from_slice(num(v).as_bytes());
}
pub fn double_into(out: &mut Vec<u8>, v: f64) {
    crate::rich::print_double_into(out, v);
}
pub fn point(p: Pt) -> String {
    format!("{} {}", num(p.0), num(p.1))
}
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
pub fn puts_nonascii(out: &mut Vec<u8>, s: &str) {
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
pub fn ps2inch(v: f64) -> f64 {
    v / 72.0
}
