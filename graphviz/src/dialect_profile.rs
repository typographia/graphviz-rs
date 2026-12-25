//! Shared dialect rendering profiles (T-130/T-131/T-132).
//!
//! A profile bundles the font-metric backend, default theme tokens, shape
//! vocabulary and layout-engine preference used by the shared
//! `diagram -> layout -> draw` lowering.  Font advances are embedded tables
//! extracted from the profile fonts, so measurement is deterministic and
//! available on wasm without system fonts or external crates.

use crate::common::font_tables::*;
use crate::gvc::Engine;
use drawing_ir::text_metrics::{FontSpec, TextMeasurement, TextMetrics};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DialectProfile {
    #[default]
    Graphviz,
    D2,
    Mermaid,
    PlantUml,
}

impl DialectProfile {
    pub fn for_frontend(id: &str) -> Self {
        match id.trim().to_ascii_lowercase().as_str() {
            "d2" | "d2lang" | "d2-lang" => DialectProfile::D2,
            "mermaid" | "mmd" => DialectProfile::Mermaid,
            "plantuml" | "puml" => DialectProfile::PlantUml,
            _ => DialectProfile::Graphviz,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            DialectProfile::Graphviz => "graphviz",
            DialectProfile::D2 => "d2",
            DialectProfile::Mermaid => "mermaid",
            DialectProfile::PlantUml => "plantuml",
        }
    }

    pub fn theme(self) -> DialectTheme {
        match self {
            DialectProfile::Graphviz => DialectTheme {
                font_family: crate::common::text_metrics::DEFAULT_FONT_FAMILY,
                font_size: 12.0,
                fill: "#ffffff",
                stroke: "#000000",
                stroke_width: 1.0,
                text_color: "#111111",
                edge_color: "#333333",
                background: "#ffffff",
                node_shape: "rect",
                text_bold: false,
                emit_background: false,
                margin: 0.0,
                edge_width: 1.0,
                edge_label_size: 10.0,
                edge_label_color: "#111111",
                edge_label_bold: false,
                edge_label_italic: false,
                shape_linejoin: None,
                edge_linecap: None,
                edge_linejoin: None,
            },
            DialectProfile::D2 => DialectTheme {
                font_family: "Source Sans Pro",
                font_size: 16.0,
                fill: "#F7F8FE",
                stroke: "#0D32B2",
                stroke_width: 2.0,
                text_color: "#0A0F25",
                edge_color: "#0D32B2",
                background: "#FFFFFF",
                node_shape: "rect",
                text_bold: true,
                emit_background: true,
                margin: 1.0,
                edge_width: 2.0,
                edge_label_size: 16.0,
                edge_label_color: "#676C7E",
                edge_label_bold: false,
                edge_label_italic: true,
                shape_linejoin: Some("round"),
                edge_linecap: Some("round"),
                edge_linejoin: Some("round"),
            },
            DialectProfile::Mermaid => DialectTheme {
                font_family: "trebuchet ms",
                font_size: 16.0,
                fill: "#ECECFF",
                stroke: "#9370DB",
                stroke_width: 1.0,
                text_color: "#333333",
                edge_color: "#333333",
                background: "#FFFFFF",
                node_shape: "rect",
                text_bold: false,
                emit_background: true,
                margin: 0.0,
                edge_width: 2.0,
                edge_label_size: 16.0,
                edge_label_color: "#333333",
                edge_label_bold: false,
                edge_label_italic: false,
                shape_linejoin: None,
                edge_linecap: None,
                edge_linejoin: None,
            },
            DialectProfile::PlantUml => DialectTheme {
                font_family: "sans-serif",
                font_size: 14.0,
                fill: "#F1F1F1",
                stroke: "#181818",
                stroke_width: 0.5,
                text_color: "#000000",
                edge_color: "#181818",
                background: "#FFFFFF",
                node_shape: "rect",
                text_bold: false,
                emit_background: false,
                margin: 0.0,
                edge_width: 1.0,
                edge_label_size: 14.0,
                edge_label_color: "#000000",
                edge_label_bold: false,
                edge_label_italic: false,
                shape_linejoin: None,
                edge_linecap: None,
                edge_linejoin: None,
            },
        }
    }

    pub fn metrics(self) -> DialectTextMetrics {
        DialectTextMetrics { profile: self }
    }

    pub fn engine(self) -> Option<Engine> {
        let names: &[&str] = match self {
            DialectProfile::Graphviz => &[
                "dot",
                "neato",
                "fdp",
                "sfdp",
                "twopi",
                "circo",
                "osage",
                "patchwork",
                "layered",
                "elk-layered",
            ],
            DialectProfile::D2 | DialectProfile::Mermaid => &[
                "dagre",
                "tala",
                "layered",
                "elk-layered",
                "dot",
                "neato",
                "fdp",
                "sfdp",
                "twopi",
                "circo",
                "osage",
                "patchwork",
            ],
            DialectProfile::PlantUml => &[
                "dot",
                "dagre",
                "tala",
                "layered",
                "elk-layered",
                "neato",
                "fdp",
            ],
        };
        names.iter().find_map(|name| Engine::parse(name))
    }

    pub fn node_shape(self, raw: &str) -> &'static str {
        let token = raw.trim().to_ascii_lowercase();
        let mapped = match self {
            DialectProfile::Mermaid => match token.as_str() {
                "stadium" | "pill" => Some("roundrect"),
                "doublecircle" => Some("circle"),
                "rhombus" => Some("diamond"),
                _ => None,
            },
            DialectProfile::D2 => match token.as_str() {
                "rectangle" | "square" => Some("rect"),
                "oval" | "circle" => Some("ellipse"),
                "cylinder" | "queue" | "database" => Some("rect"),
                "stored_data" | "sql-table" | "sql_table" => Some("rect"),
                "class" | "code" | "text" => Some("rect"),
                "parallelogram" => Some("rect"),
                _ => None,
            },
            DialectProfile::PlantUml => match token.as_str() {
                "diamond" => Some("hexagon"),
                _ => None,
            },
            DialectProfile::Graphviz => None,
        };
        if let Some(shape) = mapped {
            return shape;
        }
        match token.as_str() {
            "circle" => "circle",
            "ellipse" | "oval" => "ellipse",
            "diamond" | "rhombus" => "diamond",
            "hexagon" => "hexagon",
            "triangle" => "triangle",
            "octagon" => "octagon",
            "polygon" => "polygon",
            "polyline" => "polyline",
            "line" => "line",
            "path" => "path",
            "roundrect" | "roundrectangle" | "rounded" | "roundedrect" => "roundrect",
            _ => "rect",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DialectTheme {
    pub font_family: &'static str,
    pub font_size: f64,
    pub fill: &'static str,
    pub stroke: &'static str,
    pub stroke_width: f64,
    pub text_color: &'static str,
    pub edge_color: &'static str,
    pub background: &'static str,
    pub node_shape: &'static str,
    pub text_bold: bool,
    pub emit_background: bool,
    pub margin: f64,
    pub edge_width: f64,
    pub edge_label_size: f64,
    pub edge_label_color: &'static str,
    pub edge_label_bold: bool,
    pub edge_label_italic: bool,
    pub shape_linejoin: Option<&'static str>,
    pub edge_linecap: Option<&'static str>,
    pub edge_linejoin: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DialectTextMetrics {
    profile: DialectProfile,
}

struct FontTable {
    advances: &'static [u16; LATIN_LEN],
    upem: u16,
    ascent: u16,
    descent: u16,
}

fn ft(advances: &'static [u16; LATIN_LEN], upem: u16, ascent: u16, descent: u16) -> FontTable {
    FontTable {
        advances,
        upem,
        ascent,
        descent,
    }
}

fn table_for_source(family: &str, bold: bool, italic: bool) -> FontTable {
    let lower = family.trim().to_ascii_lowercase();
    let code = lower.contains("code") || lower.contains("mono") || lower.contains("courier");
    match (code, bold, italic) {
        (false, false, false) => ft(
            &SOURCE_SANS_REGULAR,
            SOURCE_SANS_REGULAR_UPEM,
            SOURCE_SANS_REGULAR_ASCENT,
            SOURCE_SANS_REGULAR_DESCENT,
        ),
        (false, true, false) => ft(
            &SOURCE_SANS_BOLD,
            SOURCE_SANS_BOLD_UPEM,
            SOURCE_SANS_BOLD_ASCENT,
            SOURCE_SANS_BOLD_DESCENT,
        ),
        (false, false, true) => ft(
            &SOURCE_SANS_ITALIC,
            SOURCE_SANS_ITALIC_UPEM,
            SOURCE_SANS_ITALIC_ASCENT,
            SOURCE_SANS_ITALIC_DESCENT,
        ),
        (false, true, true) => ft(
            &SOURCE_SANS_BOLD,
            SOURCE_SANS_BOLD_UPEM,
            SOURCE_SANS_BOLD_ASCENT,
            SOURCE_SANS_BOLD_DESCENT,
        ),
        (true, false, false) => ft(
            &SOURCE_CODE_REGULAR,
            SOURCE_CODE_REGULAR_UPEM,
            SOURCE_CODE_REGULAR_ASCENT,
            SOURCE_CODE_REGULAR_DESCENT,
        ),
        (true, true, false) => ft(
            &SOURCE_CODE_BOLD,
            SOURCE_CODE_BOLD_UPEM,
            SOURCE_CODE_BOLD_ASCENT,
            SOURCE_CODE_BOLD_DESCENT,
        ),
        (true, false, true) => ft(
            &SOURCE_CODE_ITALIC,
            SOURCE_CODE_ITALIC_UPEM,
            SOURCE_CODE_ITALIC_ASCENT,
            SOURCE_CODE_ITALIC_DESCENT,
        ),
        (true, true, true) => ft(
            &SOURCE_CODE_BOLD,
            SOURCE_CODE_BOLD_UPEM,
            SOURCE_CODE_BOLD_ASCENT,
            SOURCE_CODE_BOLD_DESCENT,
        ),
    }
}

fn table_for_dejavu(family: &str, bold: bool, italic: bool) -> FontTable {
    let lower = family.trim().to_ascii_lowercase();
    let serif = lower.contains("serif") && !lower.contains("sans") && !lower.contains("mono");
    let mono = lower.contains("mono") || lower == "courier";
    match (serif, mono, bold, italic) {
        (false, false, false, false) => ft(
            &DEJAVU_SANS_REGULAR,
            DEJAVU_SANS_REGULAR_UPEM,
            DEJAVU_SANS_REGULAR_ASCENT,
            DEJAVU_SANS_REGULAR_DESCENT,
        ),
        (false, false, true, false) => ft(
            &DEJAVU_SANS_BOLD,
            DEJAVU_SANS_BOLD_UPEM,
            DEJAVU_SANS_BOLD_ASCENT,
            DEJAVU_SANS_BOLD_DESCENT,
        ),
        (false, false, false, true) => ft(
            &DEJAVU_SANS_ITALIC,
            DEJAVU_SANS_ITALIC_UPEM,
            DEJAVU_SANS_ITALIC_ASCENT,
            DEJAVU_SANS_ITALIC_DESCENT,
        ),
        (false, false, true, true) => ft(
            &DEJAVU_SANS_BOLD_ITALIC,
            DEJAVU_SANS_BOLD_ITALIC_UPEM,
            DEJAVU_SANS_BOLD_ITALIC_ASCENT,
            DEJAVU_SANS_BOLD_ITALIC_DESCENT,
        ),
        (true, false, false, false) => ft(
            &DEJAVU_SERIF_REGULAR,
            DEJAVU_SERIF_REGULAR_UPEM,
            DEJAVU_SERIF_REGULAR_ASCENT,
            DEJAVU_SERIF_REGULAR_DESCENT,
        ),
        (true, false, true, false) => ft(
            &DEJAVU_SERIF_BOLD,
            DEJAVU_SERIF_BOLD_UPEM,
            DEJAVU_SERIF_BOLD_ASCENT,
            DEJAVU_SERIF_BOLD_DESCENT,
        ),
        (true, false, false, true) => ft(
            &DEJAVU_SERIF_ITALIC,
            DEJAVU_SERIF_ITALIC_UPEM,
            DEJAVU_SERIF_ITALIC_ASCENT,
            DEJAVU_SERIF_ITALIC_DESCENT,
        ),
        (true, false, true, true) => ft(
            &DEJAVU_SERIF_BOLD_ITALIC,
            DEJAVU_SERIF_BOLD_ITALIC_UPEM,
            DEJAVU_SERIF_BOLD_ITALIC_ASCENT,
            DEJAVU_SERIF_BOLD_ITALIC_DESCENT,
        ),
        (false, true, false, false) => ft(
            &DEJAVU_MONO_REGULAR,
            DEJAVU_MONO_REGULAR_UPEM,
            DEJAVU_MONO_REGULAR_ASCENT,
            DEJAVU_MONO_REGULAR_DESCENT,
        ),
        (false, true, true, false) => ft(
            &DEJAVU_MONO_BOLD,
            DEJAVU_MONO_BOLD_UPEM,
            DEJAVU_MONO_BOLD_ASCENT,
            DEJAVU_MONO_BOLD_DESCENT,
        ),
        (false, true, false, true) => ft(
            &DEJAVU_MONO_ITALIC,
            DEJAVU_MONO_ITALIC_UPEM,
            DEJAVU_MONO_ITALIC_ASCENT,
            DEJAVU_MONO_ITALIC_DESCENT,
        ),
        (false, true, true, true) => ft(
            &DEJAVU_MONO_BOLD_ITALIC,
            DEJAVU_MONO_BOLD_ITALIC_UPEM,
            DEJAVU_MONO_BOLD_ITALIC_ASCENT,
            DEJAVU_MONO_BOLD_ITALIC_DESCENT,
        ),
        _ => ft(
            &DEJAVU_SANS_REGULAR,
            DEJAVU_SANS_REGULAR_UPEM,
            DEJAVU_SANS_REGULAR_ASCENT,
            DEJAVU_SANS_REGULAR_DESCENT,
        ),
    }
}

struct D2FontTable {
    advances: &'static [u16; LATIN_LEN],
    xmin: &'static [i16; LATIN_LEN],
    xmax: &'static [i16; LATIN_LEN],
    symbol_advances: &'static [u16; 96],
    symbol_xmin: &'static [i16; 96],
    symbol_xmax: &'static [i16; 96],
    fallback_advance: u16,
    fallback_bbox: (i16, i16),
    upem: u16,
    ascent: u16,
    descent: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum D2FontStyle {
    Regular,
    Bold,
    Italic,
    Semibold,
}

impl D2FontStyle {
    pub(crate) fn from_flags(bold: bool, italic: bool) -> Self {
        match (bold, italic) {
            (true, _) => D2FontStyle::Bold,
            (false, true) => D2FontStyle::Italic,
            (false, false) => D2FontStyle::Regular,
        }
    }
}

fn d2_font_table_style(family: &str, style: D2FontStyle) -> D2FontTable {
    let lower = family.trim().to_ascii_lowercase();
    let code = lower.contains("code") || lower.contains("mono") || lower.contains("courier");
    match (code, style) {
        (false, D2FontStyle::Regular) => D2FontTable {
            advances: &SOURCE_SANS_REGULAR_D2_ADVANCE,
            xmin: &SOURCE_SANS_REGULAR_XMIN,
            xmax: &SOURCE_SANS_REGULAR_XMAX,
            symbol_advances: &SOURCE_SANS_REGULAR_SYMBOL_ADVANCE,
            symbol_xmin: &SOURCE_SANS_REGULAR_SYMBOL_XMIN,
            symbol_xmax: &SOURCE_SANS_REGULAR_SYMBOL_XMAX,
            fallback_advance: SOURCE_SANS_REGULAR_D2_FALLBACK_ADVANCE,
            fallback_bbox: SOURCE_SANS_REGULAR_FALLBACK,
            upem: SOURCE_SANS_REGULAR_UPEM,
            ascent: SOURCE_SANS_REGULAR_ASCENT,
            descent: SOURCE_SANS_REGULAR_DESCENT,
        },
        (false, D2FontStyle::Bold) => D2FontTable {
            advances: &SOURCE_SANS_BOLD_D2_ADVANCE,
            xmin: &SOURCE_SANS_BOLD_XMIN,
            xmax: &SOURCE_SANS_BOLD_XMAX,
            symbol_advances: &SOURCE_SANS_BOLD_SYMBOL_ADVANCE,
            symbol_xmin: &SOURCE_SANS_BOLD_SYMBOL_XMIN,
            symbol_xmax: &SOURCE_SANS_BOLD_SYMBOL_XMAX,
            fallback_advance: SOURCE_SANS_BOLD_D2_FALLBACK_ADVANCE,
            fallback_bbox: SOURCE_SANS_BOLD_FALLBACK,
            upem: SOURCE_SANS_BOLD_UPEM,
            ascent: SOURCE_SANS_BOLD_ASCENT,
            descent: SOURCE_SANS_BOLD_DESCENT,
        },
        (false, D2FontStyle::Italic) => D2FontTable {
            advances: &SOURCE_SANS_ITALIC_D2_ADVANCE,
            xmin: &SOURCE_SANS_ITALIC_XMIN,
            xmax: &SOURCE_SANS_ITALIC_XMAX,
            symbol_advances: &SOURCE_SANS_ITALIC_SYMBOL_ADVANCE,
            symbol_xmin: &SOURCE_SANS_ITALIC_SYMBOL_XMIN,
            symbol_xmax: &SOURCE_SANS_ITALIC_SYMBOL_XMAX,
            fallback_advance: SOURCE_SANS_ITALIC_D2_FALLBACK_ADVANCE,
            fallback_bbox: SOURCE_SANS_ITALIC_FALLBACK,
            upem: SOURCE_SANS_ITALIC_UPEM,
            ascent: SOURCE_SANS_ITALIC_ASCENT,
            descent: SOURCE_SANS_ITALIC_DESCENT,
        },
        (false, D2FontStyle::Semibold) => D2FontTable {
            advances: &SOURCE_SANS_SEMIBOLD_D2_ADVANCE,
            xmin: &SOURCE_SANS_SEMIBOLD_XMIN,
            xmax: &SOURCE_SANS_SEMIBOLD_XMAX,
            symbol_advances: &SOURCE_SANS_SEMIBOLD_SYMBOL_ADVANCE,
            symbol_xmin: &SOURCE_SANS_SEMIBOLD_SYMBOL_XMIN,
            symbol_xmax: &SOURCE_SANS_SEMIBOLD_SYMBOL_XMAX,
            fallback_advance: SOURCE_SANS_SEMIBOLD_D2_FALLBACK_ADVANCE,
            fallback_bbox: SOURCE_SANS_SEMIBOLD_FALLBACK,
            upem: SOURCE_SANS_SEMIBOLD_UPEM,
            ascent: SOURCE_SANS_SEMIBOLD_ASCENT,
            descent: SOURCE_SANS_SEMIBOLD_DESCENT,
        },
        (true, D2FontStyle::Regular) => D2FontTable {
            advances: &SOURCE_CODE_REGULAR_D2_ADVANCE,
            xmin: &SOURCE_CODE_REGULAR_XMIN,
            xmax: &SOURCE_CODE_REGULAR_XMAX,
            symbol_advances: &SOURCE_CODE_REGULAR_SYMBOL_ADVANCE,
            symbol_xmin: &SOURCE_CODE_REGULAR_SYMBOL_XMIN,
            symbol_xmax: &SOURCE_CODE_REGULAR_SYMBOL_XMAX,
            fallback_advance: SOURCE_CODE_REGULAR_D2_FALLBACK_ADVANCE,
            fallback_bbox: SOURCE_CODE_REGULAR_FALLBACK,
            upem: SOURCE_CODE_REGULAR_UPEM,
            ascent: SOURCE_CODE_REGULAR_ASCENT,
            descent: SOURCE_CODE_REGULAR_DESCENT,
        },
        (true, D2FontStyle::Bold) => D2FontTable {
            advances: &SOURCE_CODE_BOLD_D2_ADVANCE,
            xmin: &SOURCE_CODE_BOLD_XMIN,
            xmax: &SOURCE_CODE_BOLD_XMAX,
            symbol_advances: &SOURCE_CODE_BOLD_SYMBOL_ADVANCE,
            symbol_xmin: &SOURCE_CODE_BOLD_SYMBOL_XMIN,
            symbol_xmax: &SOURCE_CODE_BOLD_SYMBOL_XMAX,
            fallback_advance: SOURCE_CODE_BOLD_D2_FALLBACK_ADVANCE,
            fallback_bbox: SOURCE_CODE_BOLD_FALLBACK,
            upem: SOURCE_CODE_BOLD_UPEM,
            ascent: SOURCE_CODE_BOLD_ASCENT,
            descent: SOURCE_CODE_BOLD_DESCENT,
        },
        (true, D2FontStyle::Italic) => D2FontTable {
            advances: &SOURCE_CODE_ITALIC_D2_ADVANCE,
            xmin: &SOURCE_CODE_ITALIC_XMIN,
            xmax: &SOURCE_CODE_ITALIC_XMAX,
            symbol_advances: &SOURCE_CODE_ITALIC_SYMBOL_ADVANCE,
            symbol_xmin: &SOURCE_CODE_ITALIC_SYMBOL_XMIN,
            symbol_xmax: &SOURCE_CODE_ITALIC_SYMBOL_XMAX,
            fallback_advance: SOURCE_CODE_ITALIC_D2_FALLBACK_ADVANCE,
            fallback_bbox: SOURCE_CODE_ITALIC_FALLBACK,
            upem: SOURCE_CODE_ITALIC_UPEM,
            ascent: SOURCE_CODE_ITALIC_ASCENT,
            descent: SOURCE_CODE_ITALIC_DESCENT,
        },
        (true, D2FontStyle::Semibold) => D2FontTable {
            advances: &SOURCE_CODE_SEMIBOLD_D2_ADVANCE,
            xmin: &SOURCE_CODE_SEMIBOLD_XMIN,
            xmax: &SOURCE_CODE_SEMIBOLD_XMAX,
            symbol_advances: &SOURCE_CODE_SEMIBOLD_SYMBOL_ADVANCE,
            symbol_xmin: &SOURCE_CODE_SEMIBOLD_SYMBOL_XMIN,
            symbol_xmax: &SOURCE_CODE_SEMIBOLD_SYMBOL_XMAX,
            fallback_advance: SOURCE_CODE_SEMIBOLD_D2_FALLBACK_ADVANCE,
            fallback_bbox: SOURCE_CODE_SEMIBOLD_FALLBACK,
            upem: SOURCE_CODE_SEMIBOLD_UPEM,
            ascent: SOURCE_CODE_SEMIBOLD_ASCENT,
            descent: SOURCE_CODE_SEMIBOLD_DESCENT,
        },
    }
}

fn d2_font_table(family: &str, bold: bool, italic: bool) -> D2FontTable {
    d2_font_table_style(family, D2FontStyle::from_flags(bold, italic))
}

fn d2_scale_funit(funit: i32, scale_26_6: i32, upem: i32) -> i32 {
    let prod = scale_26_6 as i64 * funit as i64;
    let fupe = upem as i64;
    let y = if prod >= 0 {
        prod + fupe / 2
    } else {
        prod - fupe / 2
    };
    (y / fupe) as i32
}

fn d2_char_metric(table: &D2FontTable, ch: char) -> (i32, i32, i32) {
    let cp = ch as u32;
    if (LATIN_BASE..LATIN_BASE + LATIN_LEN as u32).contains(&cp) {
        let i = (cp - LATIN_BASE) as usize;
        (
            table.advances[i] as i32,
            table.xmin[i] as i32,
            table.xmax[i] as i32,
        )
    } else if (0x25A0..0x2600).contains(&cp) {
        let i = (cp - 0x25A0) as usize;
        (
            table.symbol_advances[i] as i32,
            table.symbol_xmin[i] as i32,
            table.symbol_xmax[i] as i32,
        )
    } else {
        (
            table.fallback_advance as i32,
            table.fallback_bbox.0 as i32,
            table.fallback_bbox.1 as i32,
        )
    }
}

fn d2_char_advance(table: &D2FontTable, upem: i32, scale_26_6: i32, ch: char) -> f64 {
    let (adv_units, _, _) = d2_char_metric(table, ch);
    d2_scale_funit(adv_units, scale_26_6, upem) as f64 / 64.0
}

#[allow(clippy::too_many_arguments)]
fn d2_char_rect(
    table: &D2FontTable,
    upem: i32,
    scale_26_6: i32,
    pen_x: f64,
    pen_y: f64,
    ascent: f64,
    descent: f64,
    ch: char,
) -> (f64, f64, f64, f64) {
    let (_, bx_min_units, bx_max_units) = d2_char_metric(table, ch);
    let bx_min = d2_scale_funit(bx_min_units, scale_26_6, upem);
    let bx_max = d2_scale_funit(bx_max_units, scale_26_6, upem);
    let x0 = pen_x + (bx_min >> 6) as f64;
    let x1 = pen_x + ((bx_max + 63) >> 6) as f64;
    (x0, x1, pen_y - descent, pen_y + ascent)
}

const UNICODE_ZERO_WIDTH_RANGES: &[(u32, u32)] = &[
    (0x0, 0x1F),
    (0x7F, 0x9F),
    (0xAD, 0xAD),
    (0x300, 0x36F),
    (0x483, 0x489),
    (0x591, 0x5BD),
    (0x5BF, 0x5BF),
    (0x5C1, 0x5C2),
    (0x5C4, 0x5C5),
    (0x5C7, 0x5C7),
    (0x605, 0x605),
    (0x610, 0x61A),
    (0x61C, 0x61C),
    (0x64B, 0x65F),
    (0x670, 0x670),
    (0x6D6, 0x6DC),
    (0x6DF, 0x6E4),
    (0x6E7, 0x6E8),
    (0x6EA, 0x6ED),
    (0x70F, 0x70F),
    (0x711, 0x711),
    (0x730, 0x74A),
    (0x7A6, 0x7B0),
    (0x7EB, 0x7F3),
    (0x7FD, 0x7FD),
    (0x816, 0x819),
    (0x81B, 0x823),
    (0x825, 0x827),
    (0x829, 0x82D),
    (0x859, 0x85B),
    (0x890, 0x891),
    (0x898, 0x89F),
    (0x8CA, 0x902),
    (0x93A, 0x93A),
    (0x93C, 0x93C),
    (0x941, 0x948),
    (0x94D, 0x94D),
    (0x951, 0x957),
    (0x962, 0x963),
    (0x981, 0x981),
    (0x9BC, 0x9BC),
    (0x9BE, 0x9BE),
    (0x9C1, 0x9C4),
    (0x9CD, 0x9CD),
    (0x9D7, 0x9D7),
    (0x9E2, 0x9E3),
    (0x9FE, 0x9FE),
    (0xA01, 0xA02),
    (0xA3C, 0xA3C),
    (0xA41, 0xA42),
    (0xA47, 0xA48),
    (0xA4B, 0xA4D),
    (0xA51, 0xA51),
    (0xA70, 0xA71),
    (0xA75, 0xA75),
    (0xA81, 0xA82),
    (0xABC, 0xABC),
    (0xAC1, 0xAC5),
    (0xAC7, 0xAC8),
    (0xACD, 0xACD),
    (0xAE2, 0xAE3),
    (0xAFA, 0xAFF),
    (0xB01, 0xB01),
    (0xB3C, 0xB3C),
    (0xB3E, 0xB3F),
    (0xB41, 0xB44),
    (0xB4D, 0xB4D),
    (0xB55, 0xB57),
    (0xB62, 0xB63),
    (0xB82, 0xB82),
    (0xBBE, 0xBBE),
    (0xBC0, 0xBC0),
    (0xBCD, 0xBCD),
    (0xBD7, 0xBD7),
    (0xC00, 0xC00),
    (0xC04, 0xC04),
    (0xC3C, 0xC3C),
    (0xC3E, 0xC40),
    (0xC46, 0xC48),
    (0xC4A, 0xC4D),
    (0xC55, 0xC56),
    (0xC62, 0xC63),
    (0xC81, 0xC81),
    (0xCBC, 0xCBC),
    (0xCBF, 0xCC0),
    (0xCC2, 0xCC2),
    (0xCC6, 0xCC8),
    (0xCCA, 0xCCD),
    (0xCD5, 0xCD6),
    (0xCE2, 0xCE3),
    (0xD00, 0xD01),
    (0xD3B, 0xD3C),
    (0xD3E, 0xD3E),
    (0xD41, 0xD44),
    (0xD4D, 0xD4E),
    (0xD57, 0xD57),
    (0xD62, 0xD63),
    (0xD81, 0xD81),
    (0xDCA, 0xDCA),
    (0xDCF, 0xDCF),
    (0xDD2, 0xDD4),
    (0xDD6, 0xDD6),
    (0xDDF, 0xDDF),
    (0xE31, 0xE31),
    (0xE34, 0xE3A),
    (0xE47, 0xE4E),
    (0xEB1, 0xEB1),
    (0xEB4, 0xEBC),
    (0xEC8, 0xECE),
    (0xF18, 0xF19),
    (0xF35, 0xF35),
    (0xF37, 0xF37),
    (0xF39, 0xF39),
    (0xF71, 0xF7E),
    (0xF80, 0xF84),
    (0xF86, 0xF87),
    (0xF8D, 0xF97),
    (0xF99, 0xFBC),
    (0xFC6, 0xFC6),
    (0x102D, 0x1030),
    (0x1032, 0x1037),
    (0x1039, 0x103A),
    (0x103D, 0x103E),
    (0x1058, 0x1059),
    (0x105E, 0x1060),
    (0x1071, 0x1074),
    (0x1082, 0x1082),
    (0x1085, 0x1086),
    (0x108D, 0x108D),
    (0x109D, 0x109D),
    (0x1160, 0x11FF),
    (0x135D, 0x135F),
    (0x1712, 0x1714),
    (0x1732, 0x1733),
    (0x1752, 0x1753),
    (0x1772, 0x1773),
    (0x17B4, 0x17B5),
    (0x17B7, 0x17BD),
    (0x17C6, 0x17C6),
    (0x17C9, 0x17D3),
    (0x17DD, 0x17DD),
    (0x180B, 0x180F),
    (0x1885, 0x1886),
    (0x18A9, 0x18A9),
    (0x1920, 0x1922),
    (0x1927, 0x1928),
    (0x1932, 0x1932),
    (0x1939, 0x193B),
    (0x1A17, 0x1A18),
    (0x1A1B, 0x1A1B),
    (0x1A56, 0x1A56),
    (0x1A58, 0x1A5E),
    (0x1A60, 0x1A60),
    (0x1A62, 0x1A62),
    (0x1A65, 0x1A6C),
    (0x1A73, 0x1A7C),
    (0x1A7F, 0x1A7F),
    (0x1AB0, 0x1ACE),
    (0x1B00, 0x1B03),
    (0x1B34, 0x1B3D),
    (0x1B42, 0x1B43),
    (0x1B6B, 0x1B73),
    (0x1B80, 0x1B81),
    (0x1BA2, 0x1BA5),
    (0x1BA8, 0x1BA9),
    (0x1BAB, 0x1BAD),
    (0x1BE6, 0x1BE6),
    (0x1BE8, 0x1BE9),
    (0x1BED, 0x1BED),
    (0x1BEF, 0x1BF1),
    (0x1C2C, 0x1C33),
    (0x1C36, 0x1C37),
    (0x1CD0, 0x1CD2),
    (0x1CD4, 0x1CE0),
    (0x1CE2, 0x1CE8),
    (0x1CED, 0x1CED),
    (0x1CF4, 0x1CF4),
    (0x1CF8, 0x1CF9),
    (0x1DC0, 0x1DFF),
    (0x200B, 0x200F),
    (0x202A, 0x202E),
    (0x2060, 0x206F),
    (0x20D0, 0x20F0),
    (0x2CEF, 0x2CF1),
    (0x2DE0, 0x2DFF),
    (0x302A, 0x302F),
    (0x3099, 0x309A),
    (0x3164, 0x3164),
    (0xA66F, 0xA672),
    (0xA674, 0xA67D),
    (0xA69E, 0xA69F),
    (0xA6F0, 0xA6F1),
    (0xA802, 0xA802),
    (0xA806, 0xA806),
    (0xA80B, 0xA80B),
    (0xA825, 0xA826),
    (0xA82C, 0xA82C),
    (0xA8C4, 0xA8C5),
    (0xA8E0, 0xA8F1),
    (0xA8FA, 0xA8FA),
    (0xA8FF, 0xA8FF),
    (0xA926, 0xA92D),
    (0xA947, 0xA951),
    (0xA980, 0xA982),
    (0xA9B3, 0xA9B3),
    (0xA9B6, 0xA9B9),
    (0xA9BC, 0xA9BD),
    (0xA9E5, 0xA9E5),
    (0xAA29, 0xAA2E),
    (0xAA31, 0xAA32),
    (0xAA35, 0xAA36),
    (0xAA43, 0xAA43),
    (0xAA4C, 0xAA4C),
    (0xAA7C, 0xAA7C),
    (0xAAB0, 0xAAB0),
    (0xAAB2, 0xAAB4),
    (0xAAB7, 0xAAB8),
    (0xAABE, 0xAABF),
    (0xAAC1, 0xAAC1),
    (0xAAEC, 0xAAED),
    (0xAAF6, 0xAAF6),
    (0xABE5, 0xABE5),
    (0xABE8, 0xABE8),
    (0xABED, 0xABED),
    (0xD7B0, 0xD7C6),
    (0xD7CB, 0xD7FB),
    (0xFB1E, 0xFB1E),
    (0xFE00, 0xFE0F),
    (0xFE20, 0xFE2F),
    (0xFEFF, 0xFEFF),
    (0xFF9E, 0xFFA0),
    (0xFFF0, 0xFFF8),
    (0x101FD, 0x101FD),
    (0x102E0, 0x102E0),
    (0x10376, 0x1037A),
    (0x10A01, 0x10A03),
    (0x10A05, 0x10A06),
    (0x10A0C, 0x10A0F),
    (0x10A38, 0x10A3A),
    (0x10A3F, 0x10A3F),
    (0x10AE5, 0x10AE6),
    (0x10D24, 0x10D27),
    (0x10EAB, 0x10EAC),
    (0x10EFD, 0x10EFF),
    (0x10F46, 0x10F50),
    (0x10F82, 0x10F85),
    (0x11001, 0x11001),
    (0x11038, 0x11046),
    (0x11070, 0x11070),
    (0x11073, 0x11074),
    (0x1107F, 0x11081),
    (0x110B3, 0x110B6),
    (0x110B9, 0x110BA),
    (0x110C2, 0x110C2),
    (0x11100, 0x11102),
    (0x11127, 0x1112B),
    (0x1112D, 0x11134),
    (0x11173, 0x11173),
    (0x11180, 0x11181),
    (0x111B6, 0x111BE),
    (0x111C2, 0x111C3),
    (0x111C9, 0x111CC),
    (0x111CF, 0x111CF),
    (0x1122F, 0x11231),
    (0x11234, 0x11234),
    (0x11236, 0x11237),
    (0x1123E, 0x1123E),
    (0x11241, 0x11241),
    (0x112DF, 0x112DF),
    (0x112E3, 0x112EA),
    (0x11300, 0x11301),
    (0x1133B, 0x1133C),
    (0x1133E, 0x1133E),
    (0x11340, 0x11340),
    (0x11357, 0x11357),
    (0x11366, 0x1136C),
    (0x11370, 0x11374),
    (0x11438, 0x1143F),
    (0x11442, 0x11444),
    (0x11446, 0x11446),
    (0x1145E, 0x1145E),
    (0x114B0, 0x114B0),
    (0x114B3, 0x114B8),
    (0x114BA, 0x114BA),
    (0x114BD, 0x114BD),
    (0x114BF, 0x114C0),
    (0x114C2, 0x114C3),
    (0x115AF, 0x115AF),
    (0x115B2, 0x115B5),
    (0x115BC, 0x115BD),
    (0x115BF, 0x115C0),
    (0x115DC, 0x115DD),
    (0x11633, 0x1163A),
    (0x1163D, 0x1163D),
    (0x1163F, 0x11640),
    (0x116AB, 0x116AB),
    (0x116AD, 0x116AD),
    (0x116B0, 0x116B5),
    (0x116B7, 0x116B7),
    (0x1171D, 0x1171F),
    (0x11722, 0x11725),
    (0x11727, 0x1172B),
    (0x1182F, 0x11837),
    (0x11839, 0x1183A),
    (0x11930, 0x11930),
    (0x1193B, 0x1193C),
    (0x1193E, 0x1193F),
    (0x11941, 0x11941),
    (0x11943, 0x11943),
    (0x119D4, 0x119D7),
    (0x119DA, 0x119DB),
    (0x119E0, 0x119E0),
    (0x11A01, 0x11A0A),
    (0x11A33, 0x11A38),
    (0x11A3A, 0x11A3E),
    (0x11A47, 0x11A47),
    (0x11A51, 0x11A56),
    (0x11A59, 0x11A5B),
    (0x11A84, 0x11A96),
    (0x11A98, 0x11A99),
    (0x11C30, 0x11C36),
    (0x11C38, 0x11C3D),
    (0x11C3F, 0x11C3F),
    (0x11C92, 0x11CA7),
    (0x11CAA, 0x11CB0),
    (0x11CB2, 0x11CB3),
    (0x11CB5, 0x11CB6),
    (0x11D31, 0x11D36),
    (0x11D3A, 0x11D3A),
    (0x11D3C, 0x11D3D),
    (0x11D3F, 0x11D47),
    (0x11D90, 0x11D91),
    (0x11D95, 0x11D95),
    (0x11D97, 0x11D97),
    (0x11EF3, 0x11EF4),
    (0x11F00, 0x11F02),
    (0x11F36, 0x11F3A),
    (0x11F40, 0x11F40),
    (0x11F42, 0x11F42),
    (0x13440, 0x13440),
    (0x13447, 0x13455),
    (0x16AF0, 0x16AF4),
    (0x16B30, 0x16B36),
    (0x16F4F, 0x16F4F),
    (0x16F8F, 0x16F92),
    (0x16FE4, 0x16FE4),
    (0x1BC9D, 0x1BC9E),
    (0x1BCA0, 0x1BCA3),
    (0x1CF00, 0x1CF2D),
    (0x1CF30, 0x1CF46),
    (0x1D165, 0x1D165),
    (0x1D167, 0x1D169),
    (0x1D16E, 0x1D182),
    (0x1D185, 0x1D18B),
    (0x1D1AA, 0x1D1AD),
    (0x1D242, 0x1D244),
    (0x1DA00, 0x1DA36),
    (0x1DA3B, 0x1DA6C),
    (0x1DA75, 0x1DA75),
    (0x1DA84, 0x1DA84),
    (0x1DA9B, 0x1DA9F),
    (0x1DAA1, 0x1DAAF),
    (0x1E000, 0x1E006),
    (0x1E008, 0x1E018),
    (0x1E01B, 0x1E021),
    (0x1E023, 0x1E024),
    (0x1E026, 0x1E02A),
    (0x1E08F, 0x1E08F),
    (0x1E130, 0x1E136),
    (0x1E2AE, 0x1E2AE),
    (0x1E2EC, 0x1E2EF),
    (0x1E4EC, 0x1E4EF),
    (0x1E8D0, 0x1E8D6),
    (0x1E944, 0x1E94A),
    (0xE0000, 0xE0FFF),
];
const UNICODE_WIDE_RANGES: &[(u32, u32)] = &[
    (0x1100, 0x115F),
    (0x17A4, 0x17A4),
    (0x231A, 0x231B),
    (0x2329, 0x232A),
    (0x23E9, 0x23EC),
    (0x23F0, 0x23F0),
    (0x23F3, 0x23F3),
    (0x25FD, 0x25FE),
    (0x2614, 0x2615),
    (0x2648, 0x2653),
    (0x267F, 0x267F),
    (0x2693, 0x2693),
    (0x26A1, 0x26A1),
    (0x26AA, 0x26AB),
    (0x26BD, 0x26BE),
    (0x26C4, 0x26C5),
    (0x26CE, 0x26CE),
    (0x26D4, 0x26D4),
    (0x26EA, 0x26EA),
    (0x26F2, 0x26F3),
    (0x26F5, 0x26F5),
    (0x26FA, 0x26FA),
    (0x26FD, 0x26FD),
    (0x2705, 0x2705),
    (0x270A, 0x270B),
    (0x2728, 0x2728),
    (0x274C, 0x274C),
    (0x274E, 0x274E),
    (0x2753, 0x2755),
    (0x2757, 0x2757),
    (0x2795, 0x2797),
    (0x27B0, 0x27B0),
    (0x27BF, 0x27BF),
    (0x2B1B, 0x2B1C),
    (0x2B50, 0x2B50),
    (0x2B55, 0x2B55),
    (0x2E80, 0x2E99),
    (0x2E9B, 0x2EF3),
    (0x2F00, 0x2FD5),
    (0x2FF0, 0x3029),
    (0x3030, 0x303E),
    (0x3041, 0x3096),
    (0x309B, 0x30FF),
    (0x3105, 0x312F),
    (0x3131, 0x3163),
    (0x3165, 0x318E),
    (0x3190, 0x31E3),
    (0x31EF, 0x321E),
    (0x3220, 0x3247),
    (0x3250, 0x4DBF),
    (0x4E00, 0xA48C),
    (0xA490, 0xA4C6),
    (0xA960, 0xA97C),
    (0xAC00, 0xD7A3),
    (0xF900, 0xFAFF),
    (0xFE10, 0xFE19),
    (0xFE30, 0xFE52),
    (0xFE54, 0xFE66),
    (0xFE68, 0xFE6B),
    (0xFF01, 0xFF60),
    (0xFFE0, 0xFFE6),
    (0x16FE0, 0x16FE3),
    (0x16FF0, 0x16FF1),
    (0x17000, 0x187F7),
    (0x18800, 0x18CD5),
    (0x18D00, 0x18D08),
    (0x1AFF0, 0x1AFF3),
    (0x1AFF5, 0x1AFFB),
    (0x1AFFD, 0x1AFFE),
    (0x1B000, 0x1B122),
    (0x1B132, 0x1B132),
    (0x1B150, 0x1B152),
    (0x1B155, 0x1B155),
    (0x1B164, 0x1B167),
    (0x1B170, 0x1B2FB),
    (0x1F004, 0x1F004),
    (0x1F0CF, 0x1F0CF),
    (0x1F18E, 0x1F18E),
    (0x1F191, 0x1F19A),
    (0x1F200, 0x1F202),
    (0x1F210, 0x1F23B),
    (0x1F240, 0x1F248),
    (0x1F250, 0x1F251),
    (0x1F260, 0x1F265),
    (0x1F300, 0x1F320),
    (0x1F32D, 0x1F335),
    (0x1F337, 0x1F37C),
    (0x1F37E, 0x1F393),
    (0x1F3A0, 0x1F3CA),
    (0x1F3CF, 0x1F3D3),
    (0x1F3E0, 0x1F3F0),
    (0x1F3F4, 0x1F3F4),
    (0x1F3F8, 0x1F43E),
    (0x1F440, 0x1F440),
    (0x1F442, 0x1F4FC),
    (0x1F4FF, 0x1F53D),
    (0x1F54B, 0x1F54E),
    (0x1F550, 0x1F567),
    (0x1F57A, 0x1F57A),
    (0x1F595, 0x1F596),
    (0x1F5A4, 0x1F5A4),
    (0x1F5FB, 0x1F64F),
    (0x1F680, 0x1F6C5),
    (0x1F6CC, 0x1F6CC),
    (0x1F6D0, 0x1F6D2),
    (0x1F6D5, 0x1F6D7),
    (0x1F6DC, 0x1F6DF),
    (0x1F6EB, 0x1F6EC),
    (0x1F6F4, 0x1F6FC),
    (0x1F7E0, 0x1F7EB),
    (0x1F7F0, 0x1F7F0),
    (0x1F90C, 0x1F93A),
    (0x1F93C, 0x1F945),
    (0x1F947, 0x1F9FF),
    (0x1FA70, 0x1FA7C),
    (0x1FA80, 0x1FA88),
    (0x1FA90, 0x1FABD),
    (0x1FABF, 0x1FAC5),
    (0x1FACE, 0x1FADB),
    (0x1FAE0, 0x1FAE8),
    (0x1FAF0, 0x1FAF8),
    (0x20000, 0x2FFFD),
    (0x30000, 0x3FFFD),
];

fn d2_range_contains(ranges: &[(u32, u32)], cp: u32) -> bool {
    ranges
        .binary_search_by(|&(lo, hi)| {
            if cp < lo {
                std::cmp::Ordering::Greater
            } else if cp > hi {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

fn d2_char_width(ch: char) -> usize {
    let cp = ch as u32;
    if d2_range_contains(UNICODE_WIDE_RANGES, cp) {
        2
    } else if d2_range_contains(UNICODE_ZERO_WIDTH_RANGES, cp) {
        0
    } else {
        1
    }
}

fn d2_is_ri(ch: char) -> bool {
    (0x1F1E6..=0x1F1FF).contains(&(ch as u32))
}

fn d2_is_grapheme_extend(ch: char) -> bool {
    let cp = ch as u32;
    (0x1F3FB..=0x1F3FF).contains(&cp) || (cp >= 0x0300 && d2_char_width(ch) == 0)
}

fn d2_is_emoji_candidate(ch: char) -> bool {
    let cp = ch as u32;
    (0x1F000..=0x1FAFF).contains(&cp)
        || (0x2600..=0x27BF).contains(&cp)
        || (0x2300..=0x23FF).contains(&cp)
        || (0x2B00..=0x2BFF).contains(&cp)
}

fn d2_grapheme_ranges(chars: &[char]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    if chars.is_empty() {
        return out;
    }
    let mut start = 0usize;
    let mut ri_run = 0usize;
    for i in 0..chars.len() {
        if i > 0 {
            let prev = chars[i - 1];
            let cur = chars[i];
            let attach = d2_is_grapheme_extend(cur)
                || prev == '\u{200D}'
                || (d2_is_ri(prev) && d2_is_ri(cur) && ri_run % 2 == 1);
            if !attach {
                out.push((start, i));
                start = i;
                ri_run = 0;
            }
        }
        if d2_is_ri(chars[i]) {
            ri_run += 1;
        }
    }
    out.push((start, chars.len()));
    out
}

fn d2_grapheme_width(chars: &[char]) -> usize {
    if chars.len() == 1 {
        return d2_char_width(chars[0]);
    }
    let mut has_fe0f = false;
    let mut has_zwj = false;
    let mut has_keycap = false;
    let mut has_skin = false;
    let mut has_emoji = false;
    let mut ri_count = 0usize;
    for &ch in chars {
        match ch {
            '\u{FE0F}' => has_fe0f = true,
            '\u{200D}' => has_zwj = true,
            '\u{20E3}' => has_keycap = true,
            _ => {}
        }
        if (0x1F3FB..=0x1F3FF).contains(&(ch as u32)) {
            has_skin = true;
        }
        if d2_is_ri(ch) {
            ri_count += 1;
        }
        if d2_is_emoji_candidate(ch) {
            has_emoji = true;
        }
    }
    if has_keycap {
        return 2;
    }
    if ri_count >= 2 {
        return (ri_count / 2) * 2 + (ri_count % 2);
    }
    if (has_zwj || has_skin || has_fe0f) && has_emoji {
        return 2;
    }
    chars.iter().map(|&ch| d2_char_width(ch)).sum()
}

#[allow(clippy::too_many_arguments)]
fn d2_scale_unicode_width(
    width: f64,
    text: &str,
    table: &D2FontTable,
    upem: i32,
    scale_26_6: i32,
    style: D2FontStyle,
    ascent: f64,
    descent: f64,
    tab_width: f64,
    bounds_with_dot: bool,
) -> f64 {
    let mono = d2_font_table_style("Source Code Pro", style);
    let mono_upem = mono.upem as i32;
    let mono_space = d2_scale_funit(mono.advances[0] as i32, scale_26_6, mono_upem) as f64 / 64.0;
    let mut result = width;
    for line in text.split('\n') {
        let mut pen_x = 0.0f64;
        let mut tl_x = 0.0f64;
        let mut br_x = 0.0f64;
        let mut ink: Option<(f64, f64)> = None;
        for ch in line.chars() {
            if ch == '\r' {
                pen_x = 0.0;
                continue;
            }
            if ch == '\t' {
                if tab_width > 0.0 {
                    let mut rem = pen_x % tab_width;
                    rem %= rem + tab_width;
                    if rem == 0.0 {
                        rem = tab_width;
                    }
                    pen_x += rem;
                }
                continue;
            }
            let (x0, x1, _, _) =
                d2_char_rect(table, upem, scale_26_6, pen_x, 0.0, ascent, descent, ch);
            pen_x += d2_char_advance(table, upem, scale_26_6, ch);
            if bounds_with_dot {
                tl_x = tl_x.min(x0).min(pen_x);
                br_x = br_x.max(x1).max(pen_x);
            } else if (x1 - x0) != 0.0 {
                ink = Some(match ink {
                    Some((cur0, cur1)) => (cur0.min(x0), cur1.max(x1)),
                    None => (x0, x1),
                });
            }
        }
        let line_width = if bounds_with_dot {
            br_x - tl_x
        } else {
            ink.map(|(x0, x1)| x1 - x0).unwrap_or(0.0)
        };
        let mut adjusted = line_width;
        let chars: Vec<char> = line.chars().collect();
        for (start, end) in d2_grapheme_ranges(&chars) {
            let g = &chars[start..end];
            let first = g[0];
            if first == '\r' || first == '\t' {
                continue;
            }
            let cells = d2_grapheme_width(g);
            if cells == 1 {
                continue;
            }
            let mut pen = 0.0f64;
            let mut x0 = 0.0f64;
            let mut x1 = 0.0f64;
            for &cluster_ch in g {
                let (cx0, cx1, _, _) = d2_char_rect(
                    table, upem, scale_26_6, pen, 0.0, ascent, descent, cluster_ch,
                );
                x0 = x0.min(cx0);
                x1 = x1.max(cx1);
                pen += d2_char_advance(table, upem, scale_26_6, cluster_ch);
            }
            adjusted -= x1 - x0;
            adjusted += mono_space * cells as f64;
        }
        result = result.max(adjusted);
    }
    result
}

impl DialectTextMetrics {
    /// D2 Go-emulation text measurement: Int26_6 glyph frame bounds with
    /// integer ceil, matching the D2 profile layout sizing semantics.
    pub fn measure_d2_go(
        &self,
        text: &str,
        family: &str,
        size: i32,
        bold: bool,
        italic: bool,
    ) -> (i32, i32) {
        if text.is_empty() {
            return (0, 0);
        }
        let table = d2_font_table(family, bold, italic);
        let upem = table.upem as i32;
        let scale_26_6 = (0.5 + size as f64 * 72.0 * 64.0 / 72.0) as i32;
        let asc_raw = (scale_26_6 as f64 * table.ascent as f64 / upem as f64).ceil() as i32;
        let desc_raw = (scale_26_6 as f64 * table.descent as f64 / upem as f64).ceil() as i32;
        let ascent = asc_raw as f64 / 64.0;
        let descent = desc_raw as f64 / 64.0;
        let line_height = scale_26_6 as f64 / 64.0;
        let space_adv = d2_scale_funit(table.advances[0] as i32, scale_26_6, upem) as f64 / 64.0;
        let tab_width = space_adv * 4.0;

        let mut pen_x = 0.0f64;
        let mut pen_y = 0.0f64;
        let mut bounds = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        for ch in text.chars() {
            match ch {
                '\n' => {
                    pen_x = 0.0;
                    pen_y -= line_height;
                    continue;
                }
                '\r' => {
                    pen_x = 0.0;
                    continue;
                }
                '\t' => {
                    if tab_width > 0.0 {
                        let mut rem = pen_x % tab_width;
                        rem %= rem + tab_width;
                        if rem == 0.0 {
                            rem = tab_width;
                        }
                        pen_x += rem;
                    }
                    continue;
                }
                _ => {}
            }
            let (x0, x1, y0, y1) =
                d2_char_rect(&table, upem, scale_26_6, pen_x, pen_y, ascent, descent, ch);
            let rect = if (x1 - x0) * (y1 - y0) != 0.0 {
                (x0, y0, x1, y1)
            } else {
                (x0, pen_y, x1, pen_y)
            };
            if (bounds.2 - bounds.0) * (bounds.3 - bounds.1) == 0.0 {
                bounds = rect;
            } else {
                bounds = (
                    bounds.0.min(rect.0),
                    bounds.1.min(rect.1),
                    bounds.2.max(rect.2),
                    bounds.3.max(rect.3),
                );
            }
            pen_x += d2_char_advance(&table, upem, scale_26_6, ch);
        }
        let (x0, y0, x1, y1) = bounds;
        if (x1 - x0) * (y1 - y0) == 0.0 && bounds == (0.0, 0.0, 0.0, 0.0) {
            return (0, 0);
        }
        let mut width = x1 - x0;
        if text.len() != text.chars().count() {
            width = d2_scale_unicode_width(
                width,
                text,
                &table,
                upem,
                scale_26_6,
                D2FontStyle::from_flags(bold, italic),
                ascent,
                descent,
                tab_width,
                false,
            );
        }
        (width.ceil() as i32, (y1 - y0).ceil() as i32)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn measure_d2_precise_style(
        &self,
        text: &str,
        family: &str,
        size: i32,
        style: D2FontStyle,
        line_height_factor: f64,
        bounds_with_dot: bool,
    ) -> (f64, f64) {
        if text.is_empty() {
            return (0.0, 0.0);
        }
        let table = d2_font_table_style(family, style);
        let upem = table.upem as i32;
        let scale_26_6 = (0.5 + size as f64 * 72.0 * 64.0 / 72.0) as i32;
        let asc_raw = (scale_26_6 as f64 * table.ascent as f64 / upem as f64).ceil() as i32;
        let desc_raw = (scale_26_6 as f64 * table.descent as f64 / upem as f64).ceil() as i32;
        let ascent = asc_raw as f64 / 64.0;
        let descent = desc_raw as f64 / 64.0;
        let line_height = (scale_26_6 as f64 / 64.0) * line_height_factor;
        let space_adv = d2_scale_funit(table.advances[0] as i32, scale_26_6, upem) as f64 / 64.0;
        let tab_width = space_adv * 4.0;
        let mut pen_x = 0.0f64;
        let mut pen_y = 0.0f64;
        let mut bounds = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        let union = |a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)| {
            (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
        };
        for ch in text.chars() {
            match ch {
                '\n' => {
                    pen_x = 0.0;
                    pen_y -= line_height;
                    continue;
                }
                '\r' => {
                    pen_x = 0.0;
                    continue;
                }
                '\t' => {
                    if tab_width > 0.0 {
                        let mut rem = pen_x % tab_width;
                        rem %= rem + tab_width;
                        if rem == 0.0 {
                            rem = tab_width;
                        }
                        pen_x += rem;
                    }
                    continue;
                }
                _ => {}
            }
            let (x0, x1, y0, y1) =
                d2_char_rect(&table, upem, scale_26_6, pen_x, pen_y, ascent, descent, ch);
            let rect = if (x1 - x0) * (y1 - y0) != 0.0 {
                (x0, y0, x1, y1)
            } else {
                (x0, pen_y, x1, pen_y)
            };
            pen_x += d2_char_advance(&table, upem, scale_26_6, ch);
            if bounds_with_dot {
                bounds = union(bounds, (pen_x, pen_y, pen_x, pen_y));
                bounds = union(bounds, rect);
            } else if (bounds.2 - bounds.0) * (bounds.3 - bounds.1) == 0.0 {
                bounds = rect;
            } else {
                bounds = union(bounds, rect);
            }
        }
        (bounds.2 - bounds.0, bounds.3 - bounds.1)
    }

    pub(crate) fn d2_space_width_style(&self, family: &str, size: i32, style: D2FontStyle) -> f64 {
        let table = d2_font_table_style(family, style);
        let upem = table.upem as i32;
        let scale_26_6 = (0.5 + size as f64 * 72.0 * 64.0 / 72.0) as i32;
        d2_scale_funit(table.advances[0] as i32, scale_26_6, upem) as f64 / 64.0
    }

    pub(crate) fn d2_scale_unicode_style(
        &self,
        width: f64,
        text: &str,
        family: &str,
        size: i32,
        style: D2FontStyle,
        bounds_with_dot: bool,
    ) -> f64 {
        if text.len() == text.chars().count() {
            return width;
        }
        let table = d2_font_table_style(family, style);
        let upem = table.upem as i32;
        let scale_26_6 = (0.5 + size as f64 * 72.0 * 64.0 / 72.0) as i32;
        let asc_raw = (scale_26_6 as f64 * table.ascent as f64 / upem as f64).ceil() as i32;
        let desc_raw = (scale_26_6 as f64 * table.descent as f64 / upem as f64).ceil() as i32;
        let ascent = asc_raw as f64 / 64.0;
        let descent = desc_raw as f64 / 64.0;
        let space_adv = d2_scale_funit(table.advances[0] as i32, scale_26_6, upem) as f64 / 64.0;
        d2_scale_unicode_width(
            width,
            text,
            &table,
            upem,
            scale_26_6,
            style,
            ascent,
            descent,
            space_adv * 4.0,
            bounds_with_dot,
        )
    }

    pub fn measure_with_family(
        &self,
        text: &str,
        family: &str,
        size: f64,
        bold: bool,
        italic: bool,
    ) -> TextMeasurement {
        let table = match self.profile {
            DialectProfile::D2 => table_for_source(family, bold, italic),
            DialectProfile::Mermaid => table_for_dejavu("DejaVu Sans", bold, italic),
            DialectProfile::PlantUml | DialectProfile::Graphviz => {
                table_for_dejavu(family, bold, italic)
            }
        };
        let scale = size / table.upem as f64;
        let space_units = table.advances[0] as f64;
        let mut width = 0.0;
        for ch in text.chars() {
            let cp = ch as u32;
            let units = if (LATIN_BASE..LATIN_BASE + LATIN_LEN as u32).contains(&cp) {
                table.advances[(cp - LATIN_BASE) as usize] as f64
            } else if ch == '\t' {
                space_units * 4.0
            } else if cp < 0x20 {
                0.0
            } else {
                table.upem as f64 * 0.6
            };
            width += units * scale;
        }
        let ascent = table.ascent as f64 * scale;
        let descent = table.descent as f64 * scale;
        let height = ascent + descent;
        TextMeasurement {
            width,
            height,
            ascent,
            baseline_offset: ascent - height / 2.0,
        }
    }
}

impl TextMetrics for DialectTextMetrics {
    fn measure(&self, text: &str, font: &FontSpec) -> TextMeasurement {
        if self.profile == DialectProfile::Graphviz {
            return crate::common::text_metrics::GraphvizTextMetrics.measure(text, font);
        }
        self.measure_with_family(
            text,
            &font.family,
            font.normalized_size(),
            font.bold,
            font.italic,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dejavu_advance_tables_match_profile_fonts() {
        let sans = DialectProfile::PlantUml.metrics().measure_with_family(
            "foo1",
            "SansSerif",
            12.0,
            false,
            false,
        );
        assert_eq!(sans.width, 26.54296875);
        let bold_w = DialectProfile::PlantUml.metrics().measure_with_family(
            "W",
            "SansSerif",
            12.0,
            true,
            false,
        );
        let plain_w = DialectProfile::PlantUml.metrics().measure_with_family(
            "W",
            "SansSerif",
            12.0,
            false,
            false,
        );
        assert_ne!(bold_w.width, plain_w.width);
        let mono = DialectProfile::PlantUml.metrics().measure_with_family(
            "E\u{a0}=\u{a0}mc^2",
            "Monospaced",
            14.0,
            false,
            false,
        );
        assert_eq!(mono.width, 67.4296875);
        assert_eq!(mono.height, 16.296875);
        assert_eq!(mono.ascent, 12.9951171875);
    }

    #[test]
    fn d2_source_sans_metrics_are_finite_and_distinct() {
        let metrics = DialectProfile::D2.metrics();
        let regular = metrics.measure_with_family("Hello", "Source Sans Pro", 16.0, false, false);
        let bold = metrics.measure_with_family("Hello", "Source Sans Pro", 16.0, true, false);
        assert!(regular.width > 0.0 && regular.height > 0.0);
        assert_ne!(regular.width, bold.width);
        assert!(
            metrics
                .measure_with_family("x = 1", "Source Code Pro", 14.0, false, false)
                .width
                .is_finite()
        );
    }

    #[test]
    fn profiles_map_shapes_themes_and_frontends() {
        assert_eq!(DialectProfile::for_frontend("D2Lang"), DialectProfile::D2);
        assert_eq!(
            DialectProfile::for_frontend("mermaid"),
            DialectProfile::Mermaid
        );
        assert_eq!(
            DialectProfile::for_frontend("plantuml"),
            DialectProfile::PlantUml
        );
        assert_eq!(DialectProfile::D2.node_shape("circle"), "ellipse");
        assert_eq!(DialectProfile::Mermaid.node_shape("stadium"), "roundrect");
        assert_eq!(DialectProfile::PlantUml.theme().stroke_width, 0.5);
        assert_eq!(DialectProfile::D2.theme().font_family, "Source Sans Pro");
    }
}
