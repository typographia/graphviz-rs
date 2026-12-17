//! `gvusershape.c`'s size half: the `imagetype` sniff refines to a format
use crate::cgraph::model::{AttrCat, Graph};
use crate::common::iter::IteratorExt as _;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Png,
    Ps,
    Bmp,
    Gif,
    Jpeg,
    Pdf,
    Eps,
    Xml,
    Svg,
    Riff,
    Webp,
    Ico,
}
impl Kind {
    pub fn stringtype(self) -> &'static str {
        match self {
            Kind::Png => "png",
            Kind::Ps => "ps",
            Kind::Bmp => "bmp",
            Kind::Gif => "gif",
            Kind::Jpeg => "jpeg",
            Kind::Pdf => "pdf",
            Kind::Eps => "eps",
            Kind::Xml => "xml",
            Kind::Svg => "svg",
            Kind::Riff => "riff",
            Kind::Webp => "webp",
            Kind::Ico => "ico",
        }
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Size {
    pub w: i32,
    pub h: i32,
    pub dpi: i32,
}
fn msb(bytes: &[u8], pos: usize, sz: usize) -> Option<i32> {
    let mut value: u32 = 0;
    for i in 0..sz {
        let b = *bytes.get(pos + i)?;
        value = (value << 8) | b as u32;
    }
    if value > i32::MAX as u32 {
        return None;
    }
    Some(value as i32)
}
fn lsb(bytes: &[u8], pos: usize, sz: usize) -> Option<i32> {
    let mut value: u32 = 0;
    for i in 0..sz {
        let b = *bytes.get(pos + i)?;
        value |= (b as u32) << (8 * i);
    }
    if value > i32::MAX as u32 {
        return None;
    }
    Some(value as i32)
}
fn png_size(bytes: &[u8], us: &mut Size) {
    us.dpi = 0;
    if let (Some(w), Some(h)) = (msb(bytes, 16, 4), msb(bytes, 20, 4)) {
        us.w = w;
        us.h = h;
    }
}
fn ico_size(bytes: &[u8], us: &mut Size) {
    us.dpi = 0;
    if let (Some(w), Some(h)) = (msb(bytes, 6, 1), msb(bytes, 7, 1)) {
        us.w = w;
        us.h = h;
    }
}
fn webp_size(bytes: &[u8], us: &mut Size) {
    us.dpi = 0;
    if bytes.get(15) == Some(&b'X') {
        if let (Some(w), Some(h)) = (lsb(bytes, 24, 4), lsb(bytes, 28, 4)) {
            us.w = w;
            us.h = h;
        }
    } else {
        if let (Some(w), Some(h)) = (lsb(bytes, 26, 2), lsb(bytes, 28, 2)) {
            us.w = w;
            us.h = h;
        }
    }
}
fn gif_size(bytes: &[u8], us: &mut Size) {
    us.dpi = 0;
    if let (Some(w), Some(h)) = (lsb(bytes, 6, 2), lsb(bytes, 8, 2)) {
        us.w = w;
        us.h = h;
    }
}
fn bmp_size(bytes: &[u8], us: &mut Size) {
    us.dpi = 0;
    if let (Some(xm), Some(xl), Some(ym), Some(yl)) = (
        lsb(bytes, 16, 2),
        lsb(bytes, 18, 2),
        lsb(bytes, 20, 2),
        lsb(bytes, 22, 2),
    ) {
        us.w = (xm << 16) | xl;
        us.h = (ym << 16) | yl;
    }
}
fn jpeg_size(bytes: &[u8], name: &str, us: &mut Size, warnings: &mut Vec<String>) {
    const STANDALONE: &[u8] = &[
        0x01, 0xd0, 0xd1, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9,
    ];
    us.dpi = 0;
    let mut pos = 0usize;
    loop {
        let Some(marker) = msb(bytes, pos, 1) else {
            push_parse_failed(warnings, name);
            return;
        };
        pos += 1;
        if marker == 0xff {
            continue;
        }
        if STANDALONE.contains(&(marker as u8)) {
            continue;
        }
        if marker == 0xc0 {
            pos += 3;
            if let (Some(h), Some(w)) = (msb(bytes, pos, 2), msb(bytes, pos + 2, 2)) {
                us.h = h;
                us.w = w;
            }
            return;
        }
        if marker == 0xc2 {
            pos += 3;
            if let (Some(h), Some(w)) = (msb(bytes, pos, 2), msb(bytes, pos + 2, 2)) {
                us.h = h;
                us.w = w;
            }
            return;
        }
        let Some(length) = msb(bytes, pos, 2) else {
            return;
        };
        pos += 2;
        if length < 2 {
            return;
        }
        pos += (length - 2) as usize;
        if pos > bytes.len() {
            return;
        }
    }
}
fn svg_units_convert(n: f64, u: &str) -> f64 {
    let v = match u {
        "in" => n * 72.0,
        "px" => n * 72.0 / 96.0,
        "pc" => n * 72.0 / 6.0,
        "pt" | "\"" => n,
        "cm" => n * 72.0 / 2.54,
        "mm" => n * 72.0 / 25.4,
        _ => return 0.0,
    };
    v.round()
}
fn scan_len(value: &str) -> Option<f64> {
    let (n, used) = crate::common::strconv::c_strtod(value)?;
    let rest = &value[used..];
    let skip = rest
        .bytes()
        .take_while(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C))
        .count();
    let rest = &rest[skip..];
    let unit: String = rest
        .chars()
        .take(2)
        .take_while(|c| !c.is_ascii_whitespace())
        .collect_string();
    if unit.is_empty() {
        Some(svg_units_convert(n, "pt"))
    } else {
        Some(svg_units_convert(n, &unit))
    }
}
struct Attr<'a> {
    key: &'a str,
    value: &'a str,
    end: usize,
}
fn find_attribute(s: &str, from: usize) -> Option<Attr<'_>> {
    let b = s.as_bytes();
    let space = |c: u8| matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C);
    let mut i = from;
    while i < b.len() {
        if b[i].is_ascii_lowercase() {
            let key_start = i;
            i += 1;
            while i < b.len() && b[i].is_ascii_alphabetic() {
                i += 1;
            }
            let key_end = i;
            while i < b.len() && space(b[i]) {
                i += 1;
            }
            if b.get(i) == Some(&b'=') {
                i += 1;
                while i < b.len() && space(b[i]) {
                    i += 1;
                }
                if let Some(&quote @ (b'"' | b'\'')) = b.get(i) {
                    i += 1;
                    let val_start = i;
                    while i < b.len() && b[i] != quote {
                        i += 1;
                    }
                    if b.get(i) == Some(&quote) {
                        return Some(Attr {
                            key: &s[key_start..key_end],
                            value: &s[val_start..i],
                            end: i + 1,
                        });
                    }
                    return None;
                }
            }
        } else {
            i += 1;
        }
    }
    None
}
fn svg_size(bytes: &[u8], us: &mut Size) {
    let text = String::from_utf8_lossy(bytes);
    let mut hard_w: Option<f64> = None;
    let mut hard_h: Option<f64> = None;
    let mut soft_w: Option<f64> = None;
    let mut soft_h: Option<f64> = None;
    let mut pos = 0usize;
    let mut eof = false;
    while !eof && (hard_w.is_none() || hard_h.is_none()) {
        let start = pos;
        loop {
            match bytes.get(pos) {
                None => {
                    eof = true;
                    break;
                }
                Some(b'\n') => {
                    pos += 1;
                    break;
                }
                Some(_) => pos += 1,
            }
        }
        let end = if eof { bytes.len() } else { pos - 1 };
        let line = &text[start.min(text.len())..end.min(text.len())];
        let mut at = 0usize;
        while let Some(a) = find_attribute(line, at) {
            at = a.end;
            match a.key {
                "width" => {
                    if let Some(v) = scan_len(a.value) {
                        hard_w = Some(v);
                    }
                    if hard_h.is_some() {
                        break;
                    }
                }
                "height" => {
                    if let Some(v) = scan_len(a.value) {
                        hard_h = Some(v);
                    }
                    if hard_w.is_some() {
                        break;
                    }
                }
                "viewBox" => {
                    let mut rest = a.value;
                    let mut nums = Vec::new();
                    for _ in 0..4 {
                        let Some((v, used)) = crate::common::strconv::c_strtod(rest) else {
                            break;
                        };
                        nums.push(v);
                        rest = &rest[used..];
                    }
                    if nums.len() == 4 {
                        soft_w = Some(nums[2]);
                        soft_h = Some(nums[3]);
                    }
                }
                _ => {}
            }
        }
        if let (Some(sh), Some(sw)) = (soft_h, soft_w) {
            if hard_h.is_none() {
                hard_h = Some(sh);
            }
            if hard_w.is_none() {
                hard_w = Some(sw);
            }
            break;
        }
    }
    us.dpi = 0;
    us.w = hard_w.unwrap_or(0.0) as i32;
    us.h = hard_h.unwrap_or(0.0) as i32;
}
fn ps_size(bytes: &[u8], us: &mut Size) {
    us.dpi = 72;
    let text = String::from_utf8_lossy(bytes);
    for line in text.split('\n') {
        let Some(at) = line.find("%%BoundingBox:") else {
            continue;
        };
        let rest = &line[at + "%%BoundingBox:".len()..];
        let nums: Vec<i32> = rest
            .split_ascii_whitespace()
            .take(4)
            .map_while(|t| t.parse::<i32>().ok())
            .collect_vec();
        if nums.len() == 4 {
            us.w = nums[2] - nums[0];
            us.h = nums[3] - nums[1];
            return;
        }
    }
}
fn pdf_num(bytes: &[u8], pos: &mut usize) -> Option<f64> {
    while matches!(
        bytes.get(*pos),
        Some(b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C)
    ) {
        *pos += 1;
    }
    let start = *pos;
    while matches!(bytes.get(*pos), Some(b'0'..=b'9' | b'.')) {
        *pos += 1;
    }
    if start == *pos {
        return None;
    }
    let tok = std::str::from_utf8(&bytes[start..*pos]).ok()?;
    tok.parse::<f64>().ok()
}
fn pdf_size(bytes: &[u8], us: &mut Size) {
    us.dpi = 0;
    let Some(at) = find_bytes(bytes, b"/MediaBox") else {
        return;
    };
    let mut pos = at + b"/MediaBox".len();
    while matches!(
        bytes.get(pos),
        Some(b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C)
    ) {
        pos += 1;
    }
    if bytes.get(pos) != Some(&b'[') {
        return;
    }
    pos += 1;
    let Some(x0) = pdf_num(bytes, &mut pos) else {
        return;
    };
    let Some(y0) = pdf_num(bytes, &mut pos) else {
        return;
    };
    let Some(x1) = pdf_num(bytes, &mut pos) else {
        return;
    };
    let Some(y1) = pdf_num(bytes, &mut pos) else {
        return;
    };
    us.w = (x1 - x0) as i32;
    us.h = (y1 - y0) as i32;
}
fn find_bytes(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}
pub fn size(kind: Kind, bytes: &[u8], name: &str, warnings: &mut Vec<String>) -> Size {
    let mut us = Size::default();
    match kind {
        Kind::Png => png_size(bytes, &mut us),
        Kind::Ps => ps_size(bytes, &mut us),
        Kind::Bmp => bmp_size(bytes, &mut us),
        Kind::Gif => gif_size(bytes, &mut us),
        Kind::Jpeg => jpeg_size(bytes, name, &mut us, warnings),
        Kind::Pdf => pdf_size(bytes, &mut us),
        Kind::Svg => svg_size(bytes, &mut us),
        Kind::Webp => webp_size(bytes, &mut us),
        Kind::Ico => ico_size(bytes, &mut us),
        Kind::Eps | Kind::Xml | Kind::Riff => {}
    }
    us
}
fn drawing_dpi(g: &Graph) -> f64 {
    let late = |name: &str, default: f64| -> f64 {
        match g.attr(&[], AttrCat::Graph, name) {
            Some(v) if !v.is_empty() => match crate::common::strconv::c_strtod(v) {
                Some((rv, _)) if rv >= 0.0 => rv,
                _ => default,
            },
            _ => default,
        }
    };
    late("dpi", late("resolution", 0.0))
}
pub fn gvusershape_size(g: &Graph, name: Option<&str>) -> (f64, f64) {
    gvusershape_size_with_warnings(g, name).0
}
pub fn gvusershape_size_with_warnings(
    g: &Graph,
    name: Option<&str>,
) -> ((f64, f64), Option<Kind>, Vec<String>) {
    let Some(name) = name.filter(|n| !n.is_empty()) else {
        return ((-1.0, -1.0), None, Vec::new());
    };
    let probe = crate::common::shape::probe_usershape(g, Some(name));
    let warnings = probe.warnings;
    let kind = probe.kind;
    let Some((w, h, file_dpi)) = probe.size else {
        return ((-1.0, -1.0), kind, warnings);
    };
    let dpi = if file_dpi != 0 {
        file_dpi as f64
    } else {
        let d = drawing_dpi(g);
        if d >= 1.0 { d } else { 96.0 }
    };
    let conv = |v: i32| (v as f64 * 72.0 / dpi) as i32 as f64;
    ((conv(w), conv(h)), kind, warnings)
}
#[cold]
fn push_parse_failed(warnings: &mut Vec<String>, name: &str) {
    warnings.push(format!("Parsing of \"{name}\" failed\n"));
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn png_header_is_big_endian() {
        let mut b = vec![0u8; 24];
        b[0..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        b[16..20].copy_from_slice(&187u32.to_be_bytes());
        b[20..24].copy_from_slice(&20u32.to_be_bytes());
        let s = size(Kind::Png, &b, "x.png", &mut Vec::new());
        assert_eq!((s.w, s.h, s.dpi), (187, 20, 0));
    }
    #[test]
    fn svg_units_and_viewbox() {
        let b = br#"<svg width="100" height="50">"#;
        let s = size(Kind::Svg, b, "x.svg", &mut Vec::new());
        assert_eq!((s.w, s.h), (100, 50));
        let b = br#"<svg width="2in" height="1in">"#;
        let s = size(Kind::Svg, b, "x.svg", &mut Vec::new());
        assert_eq!((s.w, s.h), (144, 72));
        let b = br#"<svg viewBox="0 0 30 40">"#;
        let s = size(Kind::Svg, b, "x.svg", &mut Vec::new());
        assert_eq!((s.w, s.h), (30, 40));
    }
    #[test]
    fn gif_and_bmp_are_little_endian() {
        let mut b = vec![0u8; 24];
        b[0..4].copy_from_slice(b"GIF8");
        b[6..8].copy_from_slice(&7u16.to_le_bytes());
        b[8..10].copy_from_slice(&9u16.to_le_bytes());
        let s = size(Kind::Gif, &b, "x.gif", &mut Vec::new());
        assert_eq!((s.w, s.h), (7, 9));
        let mut b = vec![0u8; 24];
        b[0..2].copy_from_slice(b"BM");
        b[18..20].copy_from_slice(&12u16.to_le_bytes());
        b[22..24].copy_from_slice(&13u16.to_le_bytes());
        let s = size(Kind::Bmp, &b, "x.bmp", &mut Vec::new());
        assert_eq!((s.w, s.h), (12, 13));
    }
    #[test]
    fn jpeg_walks_to_the_sof_marker() {
        let mut b = vec![0xff, 0xd8];
        b.extend_from_slice(&[0xff, 0xe0, 0x00, 0x04, 0x00, 0x00]);
        b.extend_from_slice(&[0xff, 0xc0, 0x00, 0x11, 0x08]);
        b.extend_from_slice(&21u16.to_be_bytes());
        b.extend_from_slice(&34u16.to_be_bytes());
        let s = size(Kind::Jpeg, &b, "x.jpg", &mut Vec::new());
        assert_eq!((s.w, s.h), (34, 21));
    }
    #[test]
    fn jpeg_short_file_warns() {
        let mut w = Vec::new();
        let s = size(Kind::Jpeg, &[0xff], "x.jpg", &mut w);
        assert_eq!((s.w, s.h), (0, 0));
        assert_eq!(w, vec!["Parsing of \"x.jpg\" failed\n".to_string()]);
    }
}
