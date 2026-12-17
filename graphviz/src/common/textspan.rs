//! 文本测量估算器 —— 对照 graphviz 16.1.0 `lib/common/textspan.c` +
use super::textspan_lut::{ALL_FONT_METRICS, FontFamilyMetrics};
pub const LINESPACING: f64 = 1.20;
pub const HTML_BF: u32 = 1 << 0;
pub const HTML_IF: u32 = 1 << 1;
pub const HTML_UL: u32 = 1 << 2;
pub const HTML_SUP: u32 = 1 << 3;
pub const HTML_SUB: u32 = 1 << 4;
pub const HTML_S: u32 = 1 << 5;
pub const HTML_OL: u32 = 1 << 6;
#[derive(Debug, Clone, PartialEq)]
pub struct Font {
    pub name: String,
    pub size: f64,
    pub flags: u32,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextSpan {
    pub size: (f64, f64),
    pub yoffset_layout: f64,
    pub yoffset_centerline: f64,
}
#[derive(Clone, Copy, Debug)]
pub struct PsAlias {
    pub name: &'static str,
    pub family: &'static str,
    pub xfig_code: i32,
}
pub static PS_ALIASES: &[PsAlias] = &[
    PsAlias {
        name: "AvantGarde-Book",
        family: "URW Gothic L",
        xfig_code: 4,
    },
    PsAlias {
        name: "AvantGarde-BookOblique",
        family: "URW Gothic L",
        xfig_code: 5,
    },
    PsAlias {
        name: "AvantGarde-Demi",
        family: "URW Gothic L",
        xfig_code: 6,
    },
    PsAlias {
        name: "AvantGarde-DemiOblique",
        family: "URW Gothic L",
        xfig_code: 7,
    },
    PsAlias {
        name: "Bookman-Demi",
        family: "URW Bookman L",
        xfig_code: 10,
    },
    PsAlias {
        name: "Bookman-DemiItalic",
        family: "URW Bookman L",
        xfig_code: 11,
    },
    PsAlias {
        name: "Bookman-Light",
        family: "URW Bookman L",
        xfig_code: 8,
    },
    PsAlias {
        name: "Bookman-LightItalic",
        family: "URW Bookman L",
        xfig_code: 9,
    },
    PsAlias {
        name: "Courier",
        family: "Courier",
        xfig_code: 12,
    },
    PsAlias {
        name: "Courier-Bold",
        family: "Courier",
        xfig_code: 14,
    },
    PsAlias {
        name: "Courier-BoldOblique",
        family: "Courier",
        xfig_code: 15,
    },
    PsAlias {
        name: "Courier-Oblique",
        family: "Courier",
        xfig_code: 13,
    },
    PsAlias {
        name: "Helvetica",
        family: "Helvetica",
        xfig_code: 16,
    },
    PsAlias {
        name: "Helvetica-Bold",
        family: "Helvetica",
        xfig_code: 18,
    },
    PsAlias {
        name: "Helvetica-BoldOblique",
        family: "Helvetica",
        xfig_code: 19,
    },
    PsAlias {
        name: "Helvetica-Narrow",
        family: "Helvetica",
        xfig_code: 20,
    },
    PsAlias {
        name: "Helvetica-Narrow-Bold",
        family: "Helvetica",
        xfig_code: 22,
    },
    PsAlias {
        name: "Helvetica-Narrow-BoldOblique",
        family: "Helvetica",
        xfig_code: 23,
    },
    PsAlias {
        name: "Helvetica-Narrow-Oblique",
        family: "Helvetica",
        xfig_code: 21,
    },
    PsAlias {
        name: "Helvetica-Oblique",
        family: "Helvetica",
        xfig_code: 17,
    },
    PsAlias {
        name: "NewCenturySchlbk-Bold",
        family: "Century Schoolbook L",
        xfig_code: 26,
    },
    PsAlias {
        name: "NewCenturySchlbk-BoldItalic",
        family: "Century Schoolbook L",
        xfig_code: 27,
    },
    PsAlias {
        name: "NewCenturySchlbk-Italic",
        family: "Century Schoolbook L",
        xfig_code: 25,
    },
    PsAlias {
        name: "NewCenturySchlbk-Roman",
        family: "Century Schoolbook L",
        xfig_code: 24,
    },
    PsAlias {
        name: "Palatino-Bold",
        family: "Palatino Linotype",
        xfig_code: 30,
    },
    PsAlias {
        name: "Palatino-BoldItalic",
        family: "Palatino Linotype",
        xfig_code: 31,
    },
    PsAlias {
        name: "Palatino-Italic",
        family: "Palatino Linotype",
        xfig_code: 29,
    },
    PsAlias {
        name: "Palatino-Roman",
        family: "Palatino Linotype",
        xfig_code: 28,
    },
    PsAlias {
        name: "Symbol",
        family: "Symbol",
        xfig_code: 32,
    },
    PsAlias {
        name: "Times-Bold",
        family: "Times",
        xfig_code: 2,
    },
    PsAlias {
        name: "Times-BoldItalic",
        family: "Times",
        xfig_code: 3,
    },
    PsAlias {
        name: "Times-Italic",
        family: "Times",
        xfig_code: 1,
    },
    PsAlias {
        name: "Times-Roman",
        family: "Times",
        xfig_code: 0,
    },
    PsAlias {
        name: "ZapfChancery-MediumItalic",
        family: "URW Chancery L",
        xfig_code: 33,
    },
    PsAlias {
        name: "ZapfDingbats",
        family: "Dingbats",
        xfig_code: 34,
    },
];
pub fn postscript_alias(name: &str) -> Option<&'static PsAlias> {
    let mut lo = 0usize;
    let mut hi = PS_ALIASES.len();
    while lo < hi {
        let mid = (lo + hi) / 2;
        match alias_cmp(name, PS_ALIASES[mid].name) {
            std::cmp::Ordering::Equal => return Some(&PS_ALIASES[mid]),
            std::cmp::Ordering::Less => hi = mid,
            std::cmp::Ordering::Greater => lo = mid + 1,
        }
    }
    None
}
fn alias_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let (ab, bb) = (a.as_bytes(), b.as_bytes());
    let n = ab.len().min(bb.len());
    for i in 0..n {
        match ab[i].to_ascii_lowercase().cmp(&bb[i].to_ascii_lowercase()) {
            std::cmp::Ordering::Equal => {}
            other => return other,
        }
    }
    ab.len().cmp(&bb.len())
}
fn font_name_equal_permissive(a: &str, b: &str) -> bool {
    let mut a = a
        .bytes()
        .filter(|c| c.is_ascii_alphabetic())
        .map(|c| c.to_ascii_lowercase());
    let mut b = b
        .bytes()
        .filter(|c| c.is_ascii_alphabetic())
        .map(|c| c.to_ascii_lowercase());
    loop {
        match (a.next(), b.next()) {
            (Some(x), Some(y)) => {
                if x != y {
                    return false;
                }
            }
            (None, None) => return true,
            _ => return false,
        }
    }
}
fn font_in_list_permissive(value: &str, list: &[&str]) -> bool {
    list.iter()
        .any(|name| font_name_equal_permissive(value, name))
}
pub fn font_family_is_known(font_name: &str) -> bool {
    ALL_FONT_METRICS
        .iter()
        .any(|family| font_in_list_permissive(font_name, family.font_name))
}
fn get_metrics_for_font_family(font_name: &str) -> &'static FontFamilyMetrics {
    for family in ALL_FONT_METRICS {
        if font_in_list_permissive(font_name, family.font_name) {
            return family;
        }
    }
    if let Some(text) = metrics_notice(font_name) {
        crate::common::warn_stderr(&text);
    }
    get_metrics_for_font_family("Times")
}
pub fn metrics_notice(font_name: &str) -> Option<String> {
    if font_family_is_known(font_name) {
        return None;
    }
    if !crate::common::once(&format!("metrics-{font_name}")) {
        return None;
    }
    Some(format!(
        "Warning: no hard-coded metrics for '{font_name}'.  Falling back to 'Times' metrics\n"
    ))
}
fn get_metrics_for_font_variant(
    family_metrics: &'static FontFamilyMetrics,
    bold: bool,
    italic: bool,
) -> (&'static [i16], usize) {
    let idx = usize::from(bold) + 2 * usize::from(italic);
    let widths = match (bold, italic) {
        (true, true) => family_metrics.widths_bold_italic,
        (true, false) => family_metrics.widths_bold,
        (false, true) => family_metrics.widths_italic,
        (false, false) => family_metrics.widths_regular,
    };
    (widths, usize::from(family_metrics.width_base[idx]))
}
fn estimate_character_width_canonical(variant_metrics: (&[i16], usize), character: u32) -> u16 {
    let character = if character >= 128 {
        if crate::common::once("width-non-ascii") {
            crate::common::warn_stderr(&format!(
                "Warning: no value for width of non-ASCII character {character}. Falling back to width of space character\n"
            ));
        }
        u32::from(b' ')
    } else {
        character
    };
    let (metrics, base) = variant_metrics;
    let idx = usize::try_from(character).expect("character < 128");
    let width = if idx >= base && idx - base < metrics.len() {
        metrics[idx - base]
    } else {
        -1
    };
    if width == -1 {
        if crate::common::once("width-ascii") {
            crate::common::warn_stderr(&format!(
                "Warning: no value for width of ASCII character {character}. Falling back to 0\n"
            ));
        }
        return 0;
    }
    debug_assert!(width >= 0);
    width as u16
}
pub fn estimate_text_width_1pt(fontname: &str, text: &str, bold: bool, italic: bool) -> f64 {
    estimate_text_width_1pt_from_bytes(fontname, text.as_bytes(), bold, italic)
}
pub fn estimate_text_width_1pt_from_bytes(
    fontname: &str,
    text: &[u8],
    bold: bool,
    italic: bool,
) -> f64 {
    debug_assert!(!fontname.is_empty(), "font name must not be empty");
    let family_metrics = get_metrics_for_font_family(fontname);
    let variant_metrics = get_metrics_for_font_variant(family_metrics, bold, italic);
    let mut text_width_canonical: u32 = 0;
    for &byte in text {
        if byte == 0 {
            break;
        }
        text_width_canonical += u32::from(estimate_character_width_canonical(
            variant_metrics,
            u32::from(byte),
        ));
    }
    f64::from(text_width_canonical) / family_metrics.units_per_em
}
pub fn textspan_size_from_bytes(text: &[u8], font: &Font) -> TextSpan {
    let bold = (font.flags & HTML_BF) != 0;
    let italic = (font.flags & HTML_IF) != 0;
    let fontsize = font.size;
    let size = (0.0, fontsize * LINESPACING);
    let yoffset_layout = fontsize;
    let yoffset_centerline = 0.1 * fontsize;
    let mut span = TextSpan {
        size,
        yoffset_layout,
        yoffset_centerline,
    };
    span.size.0 = fontsize * estimate_text_width_1pt_from_bytes(&font.name, text, bold, italic);
    span
}
pub fn textspan_size(text: &str, font: &Font) -> TextSpan {
    let bold = (font.flags & HTML_BF) != 0;
    let italic = (font.flags & HTML_IF) != 0;
    let fontsize = font.size;
    let size = (0.0, fontsize * LINESPACING);
    let yoffset_layout = fontsize;
    let yoffset_centerline = 0.1 * fontsize;
    let mut span = TextSpan {
        size,
        yoffset_layout,
        yoffset_centerline,
    };
    span.size.0 = fontsize * estimate_text_width_1pt(&font.name, text, bold, italic);
    span
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PostscriptAlias {
    pub name: &'static str,
    pub family: &'static str,
    pub weight: Option<&'static str>,
    pub stretch: Option<&'static str>,
    pub style: Option<&'static str>,
    pub xfig_code: i32,
    pub svg_font_family: &'static str,
    pub svg_font_weight: Option<&'static str>,
    pub svg_font_style: Option<&'static str>,
}
pub static POSTSCRIPT_ALIAS: &[PostscriptAlias] = &[
    PostscriptAlias {
        name: "AvantGarde-Book",
        family: "URW Gothic L",
        weight: Some("book"),
        stretch: None,
        style: None,
        xfig_code: 4,
        svg_font_family: "sans-Serif",
        svg_font_weight: None,
        svg_font_style: None,
    },
    PostscriptAlias {
        name: "AvantGarde-BookOblique",
        family: "URW Gothic L",
        weight: Some("book"),
        stretch: None,
        style: Some("oblique"),
        xfig_code: 5,
        svg_font_family: "sans-Serif",
        svg_font_weight: None,
        svg_font_style: Some("italic"),
    },
    PostscriptAlias {
        name: "AvantGarde-Demi",
        family: "URW Gothic L",
        weight: Some("demi"),
        stretch: None,
        style: None,
        xfig_code: 6,
        svg_font_family: "sans-Serif",
        svg_font_weight: Some("bold"),
        svg_font_style: None,
    },
    PostscriptAlias {
        name: "AvantGarde-DemiOblique",
        family: "URW Gothic L",
        weight: Some("demi"),
        stretch: None,
        style: Some("oblique"),
        xfig_code: 7,
        svg_font_family: "sans-Serif",
        svg_font_weight: Some("bold"),
        svg_font_style: Some("italic"),
    },
    PostscriptAlias {
        name: "Bookman-Demi",
        family: "URW Bookman L",
        weight: Some("demi"),
        stretch: None,
        style: None,
        xfig_code: 10,
        svg_font_family: "serif",
        svg_font_weight: Some("bold"),
        svg_font_style: None,
    },
    PostscriptAlias {
        name: "Bookman-DemiItalic",
        family: "URW Bookman L",
        weight: Some("demi"),
        stretch: None,
        style: Some("italic"),
        xfig_code: 11,
        svg_font_family: "serif",
        svg_font_weight: Some("bold"),
        svg_font_style: Some("italic"),
    },
    PostscriptAlias {
        name: "Bookman-Light",
        family: "URW Bookman L",
        weight: Some("light"),
        stretch: None,
        style: None,
        xfig_code: 8,
        svg_font_family: "serif",
        svg_font_weight: None,
        svg_font_style: None,
    },
    PostscriptAlias {
        name: "Bookman-LightItalic",
        family: "URW Bookman L",
        weight: Some("light"),
        stretch: None,
        style: Some("italic"),
        xfig_code: 9,
        svg_font_family: "serif",
        svg_font_weight: None,
        svg_font_style: Some("italic"),
    },
    PostscriptAlias {
        name: "Courier",
        family: "Courier",
        weight: None,
        stretch: None,
        style: None,
        xfig_code: 12,
        svg_font_family: "monospace",
        svg_font_weight: None,
        svg_font_style: None,
    },
    PostscriptAlias {
        name: "Courier-Bold",
        family: "Courier",
        weight: Some("bold"),
        stretch: None,
        style: None,
        xfig_code: 14,
        svg_font_family: "monospace",
        svg_font_weight: Some("bold"),
        svg_font_style: None,
    },
    PostscriptAlias {
        name: "Courier-BoldOblique",
        family: "Courier",
        weight: Some("bold"),
        stretch: None,
        style: Some("oblique"),
        xfig_code: 15,
        svg_font_family: "monospace",
        svg_font_weight: Some("bold"),
        svg_font_style: Some("italic"),
    },
    PostscriptAlias {
        name: "Courier-Oblique",
        family: "Courier",
        weight: None,
        stretch: None,
        style: Some("oblique"),
        xfig_code: 13,
        svg_font_family: "monospace",
        svg_font_weight: None,
        svg_font_style: Some("italic"),
    },
    PostscriptAlias {
        name: "Helvetica",
        family: "Helvetica",
        weight: None,
        stretch: None,
        style: None,
        xfig_code: 16,
        svg_font_family: "sans-Serif",
        svg_font_weight: None,
        svg_font_style: None,
    },
    PostscriptAlias {
        name: "Helvetica-Bold",
        family: "Helvetica",
        weight: Some("bold"),
        stretch: None,
        style: None,
        xfig_code: 18,
        svg_font_family: "sans-Serif",
        svg_font_weight: Some("bold"),
        svg_font_style: None,
    },
    PostscriptAlias {
        name: "Helvetica-BoldOblique",
        family: "Helvetica",
        weight: Some("bold"),
        stretch: None,
        style: Some("oblique"),
        xfig_code: 19,
        svg_font_family: "sans-Serif",
        svg_font_weight: Some("bold"),
        svg_font_style: Some("italic"),
    },
    PostscriptAlias {
        name: "Helvetica-Narrow",
        family: "Helvetica",
        weight: None,
        stretch: Some("condensed"),
        style: None,
        xfig_code: 20,
        svg_font_family: "sans-Serif",
        svg_font_weight: None,
        svg_font_style: None,
    },
    PostscriptAlias {
        name: "Helvetica-Narrow-Bold",
        family: "Helvetica",
        weight: Some("bold"),
        stretch: Some("condensed"),
        style: None,
        xfig_code: 22,
        svg_font_family: "sans-Serif",
        svg_font_weight: Some("bold"),
        svg_font_style: None,
    },
    PostscriptAlias {
        name: "Helvetica-Narrow-BoldOblique",
        family: "Helvetica",
        weight: Some("bold"),
        stretch: Some("condensed"),
        style: Some("oblique"),
        xfig_code: 23,
        svg_font_family: "sans-Serif",
        svg_font_weight: Some("bold"),
        svg_font_style: Some("italic"),
    },
    PostscriptAlias {
        name: "Helvetica-Narrow-Oblique",
        family: "Helvetica",
        weight: None,
        stretch: Some("condensed"),
        style: Some("oblique"),
        xfig_code: 21,
        svg_font_family: "sans-Serif",
        svg_font_weight: None,
        svg_font_style: Some("italic"),
    },
    PostscriptAlias {
        name: "Helvetica-Oblique",
        family: "Helvetica",
        weight: None,
        stretch: None,
        style: Some("oblique"),
        xfig_code: 17,
        svg_font_family: "sans-Serif",
        svg_font_weight: None,
        svg_font_style: Some("italic"),
    },
    PostscriptAlias {
        name: "NewCenturySchlbk-Bold",
        family: "Century Schoolbook L",
        weight: Some("bold"),
        stretch: None,
        style: None,
        xfig_code: 26,
        svg_font_family: "serif",
        svg_font_weight: Some("bold"),
        svg_font_style: None,
    },
    PostscriptAlias {
        name: "NewCenturySchlbk-BoldItalic",
        family: "Century Schoolbook L",
        weight: Some("bold"),
        stretch: None,
        style: Some("italic"),
        xfig_code: 27,
        svg_font_family: "serif",
        svg_font_weight: Some("bold"),
        svg_font_style: Some("italic"),
    },
    PostscriptAlias {
        name: "NewCenturySchlbk-Italic",
        family: "Century Schoolbook L",
        weight: None,
        stretch: None,
        style: Some("italic"),
        xfig_code: 25,
        svg_font_family: "serif",
        svg_font_weight: None,
        svg_font_style: Some("italic"),
    },
    PostscriptAlias {
        name: "NewCenturySchlbk-Roman",
        family: "Century Schoolbook L",
        weight: Some("roman"),
        stretch: None,
        style: None,
        xfig_code: 24,
        svg_font_family: "serif",
        svg_font_weight: None,
        svg_font_style: None,
    },
    PostscriptAlias {
        name: "Palatino-Bold",
        family: "Palatino Linotype",
        weight: Some("bold"),
        stretch: None,
        style: None,
        xfig_code: 30,
        svg_font_family: "serif",
        svg_font_weight: Some("bold"),
        svg_font_style: None,
    },
    PostscriptAlias {
        name: "Palatino-BoldItalic",
        family: "Palatino Linotype",
        weight: Some("bold"),
        stretch: None,
        style: Some("italic"),
        xfig_code: 31,
        svg_font_family: "serif",
        svg_font_weight: Some("bold"),
        svg_font_style: Some("italic"),
    },
    PostscriptAlias {
        name: "Palatino-Italic",
        family: "Palatino Linotype",
        weight: None,
        stretch: None,
        style: Some("italic"),
        xfig_code: 29,
        svg_font_family: "serif",
        svg_font_weight: None,
        svg_font_style: Some("italic"),
    },
    PostscriptAlias {
        name: "Palatino-Roman",
        family: "Palatino Linotype",
        weight: Some("roman"),
        stretch: None,
        style: None,
        xfig_code: 28,
        svg_font_family: "serif",
        svg_font_weight: None,
        svg_font_style: None,
    },
    PostscriptAlias {
        name: "Symbol",
        family: "Symbol",
        weight: None,
        stretch: None,
        style: None,
        xfig_code: 32,
        svg_font_family: "fantasy",
        svg_font_weight: None,
        svg_font_style: None,
    },
    PostscriptAlias {
        name: "Times-Bold",
        family: "Times",
        weight: Some("bold"),
        stretch: None,
        style: None,
        xfig_code: 2,
        svg_font_family: "serif",
        svg_font_weight: Some("bold"),
        svg_font_style: None,
    },
    PostscriptAlias {
        name: "Times-BoldItalic",
        family: "Times",
        weight: Some("bold"),
        stretch: None,
        style: Some("italic"),
        xfig_code: 3,
        svg_font_family: "serif",
        svg_font_weight: Some("bold"),
        svg_font_style: Some("italic"),
    },
    PostscriptAlias {
        name: "Times-Italic",
        family: "Times",
        weight: None,
        stretch: None,
        style: Some("italic"),
        xfig_code: 1,
        svg_font_family: "serif",
        svg_font_weight: None,
        svg_font_style: Some("italic"),
    },
    PostscriptAlias {
        name: "Times-Roman",
        family: "Times",
        weight: None,
        stretch: None,
        style: None,
        xfig_code: 0,
        svg_font_family: "serif",
        svg_font_weight: None,
        svg_font_style: None,
    },
    PostscriptAlias {
        name: "ZapfChancery-MediumItalic",
        family: "URW Chancery L",
        weight: Some("medium"),
        stretch: None,
        style: Some("italic"),
        xfig_code: 33,
        svg_font_family: "serif",
        svg_font_weight: None,
        svg_font_style: Some("italic"),
    },
    PostscriptAlias {
        name: "ZapfDingbats",
        family: "Dingbats",
        weight: None,
        stretch: None,
        style: None,
        xfig_code: 34,
        svg_font_family: "fantasy",
        svg_font_weight: None,
        svg_font_style: None,
    },
];
fn strcasecmp(a: &str, b: &str) -> std::cmp::Ordering {
    let mut a = a.bytes().map(|c| c.to_ascii_lowercase());
    let mut b = b.bytes().map(|c| c.to_ascii_lowercase());
    loop {
        match (a.next(), b.next()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(x), Some(y)) => {
                if x != y {
                    return x.cmp(&y);
                }
            }
        }
    }
}
pub fn translate_postscript_fontname(fontname: &str) -> Option<&'static PostscriptAlias> {
    let mut low = 0usize;
    let mut high = POSTSCRIPT_ALIAS.len();
    while low < high {
        let mid = (low + high) / 2;
        match strcasecmp(fontname, POSTSCRIPT_ALIAS[mid].name) {
            std::cmp::Ordering::Equal => return Some(&POSTSCRIPT_ALIAS[mid]),
            std::cmp::Ordering::Less => high = mid,
            std::cmp::Ordering::Greater => low = mid + 1,
        }
    }
    None
}
