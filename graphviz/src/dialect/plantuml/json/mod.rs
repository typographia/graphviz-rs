#![allow(dead_code)]
macro_rules! debug { ($($arg:tt)*) => {}; }
macro_rules! trace { ($($arg:tt)*) => {}; }
macro_rules! warn { ($($arg:tt)*) => {}; }

mod json_parser;
mod layout;
mod model;
mod render;
mod yaml_parser;

use crate::dialect_profile::DialectProfile;
use crate::frontends::common::DrawBuilder;
use drawing_ir::text_metrics::MemoizedMetrics;

const NEWLINE_CHAR: char = '\n';

mod font_metrics {
    use super::DialectProfile;

    fn m(family: &str, size: f64, bold: bool, italic: bool) -> drawing_ir::TextMeasurement {
        DialectProfile::PlantUml
            .metrics()
            .measure_with_family("", family, size, bold, italic)
    }

    pub fn text_width(text: &str, family: &str, size: f64, bold: bool, italic: bool) -> f64 {
        let mut width = DialectProfile::PlantUml
            .metrics()
            .measure_with_family(text, family, size, bold, italic)
            .width;
        let symbol_extra = size * (1836.0 / 2048.0 - 0.6);
        for ch in text.chars() {
            if matches!(ch, '\u{2610}' | '\u{2611}') {
                width += symbol_extra;
            }
        }
        width
    }

    pub fn ascent(family: &str, size: f64, bold: bool, italic: bool) -> f64 {
        m(family, size, bold, italic).ascent
    }

    pub fn descent(family: &str, size: f64, bold: bool, italic: bool) -> f64 {
        let v = m(family, size, bold, italic);
        v.height - v.ascent
    }

    pub fn line_height(family: &str, size: f64, bold: bool, italic: bool) -> f64 {
        m(family, size, bold, italic).height
    }
}

fn extract_block(source: &str) -> Option<String> {
    let lines: Vec<&str> = source.lines().collect();
    let start = lines.iter().position(|l| {
        let t = l.trim();
        t.starts_with("@startjson") || t.starts_with("@startyaml")
    })?;
    let end = lines.iter().rposition(|l| {
        let t = l.trim();
        t.starts_with("@endjson") || t.starts_with("@endyaml")
    })?;
    Some(lines[start + 1..end].join("\n"))
}

pub(crate) fn draw_json(
    source: &str,
    _metrics: &MemoizedMetrics<crate::dialect_profile::DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    let full = format!("@startjson\n{source}\n@endjson");
    let diagram = json_parser::parse_json_diagram(&full).ok()?;
    let layout = layout::layout_json(&diagram).ok()?;
    render::render_layout(&layout, builder);
    Some((
        if layout.width.is_finite() && layout.width > 0.0 {
            ((layout.width + 1.0) as i32).max(10) as f64
        } else {
            10.0
        },
        if layout.height.is_finite() && layout.height > 0.0 {
            ((layout.height + 1.0) as i32).max(10) as f64
        } else {
            10.0
        },
    ))
}

pub(crate) fn draw_yaml(
    source: &str,
    _metrics: &MemoizedMetrics<crate::dialect_profile::DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    let full = format!("@startyaml\n{source}\n@endyaml");
    let diagram = yaml_parser::parse_yaml_diagram(&full).ok()?;
    let layout = layout::layout_json(&diagram).ok()?;
    render::render_layout(&layout, builder);
    Some((
        if layout.width.is_finite() && layout.width > 0.0 {
            ((layout.width + 1.0) as i32).max(10) as f64
        } else {
            10.0
        },
        if layout.height.is_finite() && layout.height > 0.0 {
            ((layout.height + 1.0) as i32).max(10) as f64
        } else {
            10.0
        },
    ))
}
