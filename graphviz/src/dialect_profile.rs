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
    fallback_advance: u16,
    fallback_bbox: (i16, i16),
    upem: u16,
    ascent: u16,
    descent: u16,
}

fn d2_font_table(family: &str, bold: bool, italic: bool) -> D2FontTable {
    let lower = family.trim().to_ascii_lowercase();
    let code = lower.contains("code") || lower.contains("mono") || lower.contains("courier");
    match (code, bold, italic) {
        (false, false, false) => D2FontTable {
            advances: &SOURCE_SANS_REGULAR_D2_ADVANCE,
            xmin: &SOURCE_SANS_REGULAR_XMIN,
            xmax: &SOURCE_SANS_REGULAR_XMAX,
            fallback_advance: SOURCE_SANS_REGULAR_D2_FALLBACK_ADVANCE,
            fallback_bbox: SOURCE_SANS_REGULAR_FALLBACK,
            upem: SOURCE_SANS_REGULAR_UPEM,
            ascent: SOURCE_SANS_REGULAR_ASCENT,
            descent: SOURCE_SANS_REGULAR_DESCENT,
        },
        (false, true, _) => D2FontTable {
            advances: &SOURCE_SANS_BOLD_D2_ADVANCE,
            xmin: &SOURCE_SANS_BOLD_XMIN,
            xmax: &SOURCE_SANS_BOLD_XMAX,
            fallback_advance: SOURCE_SANS_BOLD_D2_FALLBACK_ADVANCE,
            fallback_bbox: SOURCE_SANS_BOLD_FALLBACK,
            upem: SOURCE_SANS_BOLD_UPEM,
            ascent: SOURCE_SANS_BOLD_ASCENT,
            descent: SOURCE_SANS_BOLD_DESCENT,
        },
        (false, false, true) => D2FontTable {
            advances: &SOURCE_SANS_ITALIC_D2_ADVANCE,
            xmin: &SOURCE_SANS_ITALIC_XMIN,
            xmax: &SOURCE_SANS_ITALIC_XMAX,
            fallback_advance: SOURCE_SANS_ITALIC_D2_FALLBACK_ADVANCE,
            fallback_bbox: SOURCE_SANS_ITALIC_FALLBACK,
            upem: SOURCE_SANS_ITALIC_UPEM,
            ascent: SOURCE_SANS_ITALIC_ASCENT,
            descent: SOURCE_SANS_ITALIC_DESCENT,
        },
        (true, false, false) => D2FontTable {
            advances: &SOURCE_CODE_REGULAR_D2_ADVANCE,
            xmin: &SOURCE_CODE_REGULAR_XMIN,
            xmax: &SOURCE_CODE_REGULAR_XMAX,
            fallback_advance: SOURCE_CODE_REGULAR_D2_FALLBACK_ADVANCE,
            fallback_bbox: SOURCE_CODE_REGULAR_FALLBACK,
            upem: SOURCE_CODE_REGULAR_UPEM,
            ascent: SOURCE_CODE_REGULAR_ASCENT,
            descent: SOURCE_CODE_REGULAR_DESCENT,
        },
        (true, true, _) => D2FontTable {
            advances: &SOURCE_CODE_BOLD_D2_ADVANCE,
            xmin: &SOURCE_CODE_BOLD_XMIN,
            xmax: &SOURCE_CODE_BOLD_XMAX,
            fallback_advance: SOURCE_CODE_BOLD_D2_FALLBACK_ADVANCE,
            fallback_bbox: SOURCE_CODE_BOLD_FALLBACK,
            upem: SOURCE_CODE_BOLD_UPEM,
            ascent: SOURCE_CODE_BOLD_ASCENT,
            descent: SOURCE_CODE_BOLD_DESCENT,
        },
        (true, false, true) => D2FontTable {
            advances: &SOURCE_CODE_ITALIC_D2_ADVANCE,
            xmin: &SOURCE_CODE_ITALIC_XMIN,
            xmax: &SOURCE_CODE_ITALIC_XMAX,
            fallback_advance: SOURCE_CODE_ITALIC_D2_FALLBACK_ADVANCE,
            fallback_bbox: SOURCE_CODE_ITALIC_FALLBACK,
            upem: SOURCE_CODE_ITALIC_UPEM,
            ascent: SOURCE_CODE_ITALIC_ASCENT,
            descent: SOURCE_CODE_ITALIC_DESCENT,
        },
    }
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

fn d2_union(bounds: &mut Option<(f64, f64, f64, f64)>, rect: (f64, f64, f64, f64)) {
    match bounds {
        Some(b) => {
            b.0 = b.0.min(rect.0);
            b.1 = b.1.min(rect.1);
            b.2 = b.2.max(rect.2);
            b.3 = b.3.max(rect.3);
        }
        None => *bounds = Some(rect),
    }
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

fn d2_unicode_cells(ch: char) -> usize {
    let cp = ch as u32;
    if cp == 0 {
        return 0;
    }
    if (0x0300..=0x036F).contains(&cp)
        || (0x1AB0..=0x1AFF).contains(&cp)
        || (0x1DC0..=0x1DFF).contains(&cp)
        || (0x20D0..=0x20FF).contains(&cp)
        || (0xFE20..=0xFE2F).contains(&cp)
    {
        return 0;
    }
    if (0x1100..=0x115F).contains(&cp)
        || (0x2E80..=0xA4CF).contains(&cp)
        || (0xAC00..=0xD7A3).contains(&cp)
        || (0xF900..=0xFAFF).contains(&cp)
        || (0xFE10..=0xFE19).contains(&cp)
        || (0xFE30..=0xFE6F).contains(&cp)
        || (0xFF00..=0xFF60).contains(&cp)
        || (0xFFE0..=0xFFE6).contains(&cp)
        || (0x1F300..=0x1FAFF).contains(&cp)
        || (0x20000..=0x3FFFD).contains(&cp)
    {
        2
    } else {
        1
    }
}

#[allow(clippy::too_many_arguments)]
fn d2_scale_unicode_width(
    width: f64,
    text: &str,
    table: &D2FontTable,
    upem: i32,
    scale_26_6: i32,
    bold: bool,
    italic: bool,
    ascent: f64,
    descent: f64,
    tab_width: f64,
) -> f64 {
    let mono = d2_font_table("Source Code Pro", bold, italic);
    let mono_upem = mono.upem as i32;
    let mono_space = d2_scale_funit(mono.advances[0] as i32, scale_26_6, mono_upem) as f64 / 64.0;
    let mut result = width;
    for line in text.split('\n') {
        let mut pen_x = 0.0f64;
        let mut bounds: Option<(f64, f64, f64, f64)> = None;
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
            let (x0, x1, y0, y1) =
                d2_char_rect(table, upem, scale_26_6, pen_x, 0.0, ascent, descent, ch);
            if (x1 - x0) != 0.0 {
                d2_union(&mut bounds, (x0, y0, x1, y1));
            }
            pen_x += d2_char_advance(table, upem, scale_26_6, ch);
        }
        let line_width = bounds.map(|(x0, _, x1, _)| x1 - x0).unwrap_or(0.0);
        let mut adjusted = line_width;
        let chars: Vec<char> = line.chars().collect();
        let mut i = 0usize;
        while i < chars.len() {
            let ch = chars[i];
            if ch == '\r' || ch == '\t' {
                i += 1;
                continue;
            }
            let start = i;
            let mut cells = 0usize;
            i += 1;
            while i < chars.len() && d2_unicode_cells(chars[i]) == 0 {
                i += 1;
            }
            let mut pen = 0.0f64;
            let mut cluster: Option<(f64, f64)> = None;
            for &cluster_ch in &chars[start..i] {
                cells += d2_unicode_cells(cluster_ch);
                let (x0, x1, _, _) =
                    d2_char_rect(table, upem, scale_26_6, pen, 0.0, ascent, descent, cluster_ch);
                cluster = Some(match cluster {
                    Some((cur0, cur1)) => (cur0.min(x0), cur1.max(x1)),
                    None => (x0, x1),
                });
                pen += d2_char_advance(table, upem, scale_26_6, cluster_ch);
            }
            if cells == 1 {
                continue;
            }
            if let Some((x0, x1)) = cluster {
                adjusted -= x1.max(0.0) - x0.min(0.0);
            }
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
                bold,
                italic,
                ascent,
                descent,
                tab_width,
            );
        }
        (width.ceil() as i32, (y1 - y0).ceil() as i32)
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
