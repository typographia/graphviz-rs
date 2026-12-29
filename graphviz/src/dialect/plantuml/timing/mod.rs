#![allow(dead_code)]
macro_rules! tm_debug { ($($arg:tt)*) => {}; }

mod layout;
mod model;
mod parser;
mod render;

use crate::dialect_profile::DialectProfile;
use crate::frontends::common::DrawBuilder;
use drawing_ir::text_metrics::MemoizedMetrics;

const NEWLINE_CHAR: char = '\u{E100}';

#[derive(Default, Debug, Clone)]
pub(crate) struct TimingStyle {
    pub default_font_size: Option<f64>,
    pub default_font_color: Option<String>,
    pub arrow_font_size: Option<f64>,
    pub arrow_font_color: Option<String>,
    pub arrow_line_color: Option<String>,
    pub timing_font_color: Option<String>,
    pub timing_line_color: Option<String>,
    pub timing_fill_color: Option<String>,
}

mod font_metrics {
    use super::DialectProfile;

    fn m(family: &str, size: f64, bold: bool, italic: bool) -> drawing_ir::TextMeasurement {
        DialectProfile::PlantUml
            .metrics()
            .measure_with_family("", family, size, bold, italic)
    }

    pub fn text_width(text: &str, family: &str, size: f64, bold: bool, italic: bool) -> f64 {
        DialectProfile::PlantUml
            .metrics()
            .measure_with_family(text, family, size, bold, italic)
            .width
    }

    pub fn ascent(family: &str, size: f64, bold: bool, italic: bool) -> f64 {
        m(family, size, bold, italic).ascent
    }

    pub fn line_height(family: &str, size: f64, bold: bool, italic: bool) -> f64 {
        m(family, size, bold, italic).height
    }
}

fn extract_block(source: &str) -> Option<String> {
    let lines: Vec<&str> = source.lines().collect();
    let start = lines.iter().position(|l| l.trim().starts_with("@startuml"))?;
    let end = lines.iter().rposition(|l| l.trim().starts_with("@enduml"))?;
    Some(lines[start + 1..end].join("\n"))
}

fn parse_timing_style(source: &str) -> TimingStyle {
    let mut style = TimingStyle::default();
    let mut in_style = false;
    let mut in_arrow = false;
    for line in source.lines() {
        let trimmed = line.trim();
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("skinparam ") {
            let rest = trimmed[10..].trim();
            let mut parts = rest.splitn(2, char::is_whitespace);
            let key = parts.next().unwrap_or("").to_ascii_lowercase();
            let value = parts.next().unwrap_or("").trim().trim_matches('"');
            match key.as_str() {
                "defaultfontsize" => style.default_font_size = value.parse().ok(),
                "defaultfontcolor" => style.default_font_color = Some(value.to_string()),
                "arrowfontsize" => style.arrow_font_size = value.parse().ok(),
                "arrowfontcolor" => style.arrow_font_color = Some(value.to_string()),
                "arrowlinecolor" | "arrowcolor" => style.arrow_line_color = Some(value.to_string()),
                _ => {}
            }
            continue;
        }
        if lower.starts_with("<style>") {
            in_style = true;
            continue;
        }
        if lower.starts_with("</style>") {
            in_style = false;
            in_arrow = false;
            continue;
        }
        if !in_style {
            continue;
        }
        if !in_arrow {
            if lower.starts_with("arrow") && trimmed.contains('{') {
                in_arrow = true;
            }
            continue;
        }
        if trimmed == "}" {
            in_arrow = false;
            continue;
        }
        let mut parts = trimmed.splitn(2, char::is_whitespace);
        let key = parts.next().unwrap_or("").to_ascii_lowercase();
        let value = parts.next().unwrap_or("").trim();
        match key.as_str() {
            "fontsize" => style.arrow_font_size = value.parse().ok(),
            "fontcolor" => style.arrow_font_color = Some(value.to_string()),
            "linecolor" => style.arrow_line_color = Some(value.to_string()),
            _ => {}
        }
    }
    style
}

pub(crate) fn draw_timing(
    source: &str,
    _metrics: &MemoizedMetrics<crate::dialect_profile::DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    let full = format!("@startuml\n{source}\n@enduml");
    let diagram = parser::parse_timing_diagram(&full).ok()?;
    let style = parse_timing_style(source);
    let layout = layout::layout_timing(&diagram, &style).ok()?;
    render::render_timing(&layout, &style, builder);
    let w = if layout.width.is_finite() && layout.width > 0.0 {
        ((layout.width + 1.0) as i32).max(10) as f64
    } else {
        10.0
    };
    let h = if layout.height.is_finite() && layout.height > 0.0 {
        ((layout.height + 1.0) as i32).max(10) as f64
    } else {
        10.0
    };
    Some((w, h))
}
