#![allow(dead_code)]
macro_rules! mm_debug { ($($arg:tt)*) => {}; }

mod layout;
mod model;
mod parser;
mod render;

use crate::dialect_profile::DialectProfile;
use crate::frontends::common::DrawBuilder;
use drawing_ir::text_metrics::MemoizedMetrics;

const NEWLINE_CHAR: char = '\u{E100}';

#[derive(Default, Debug, Clone)]
pub(crate) struct MindmapStyle {
    pub node_padding: Option<f64>,
    pub node_margin: Option<f64>,
    pub node_bg: Option<String>,
    pub node_border: Option<String>,
    pub node_line_width: Option<f64>,
    pub node_corner: Option<f64>,
    pub font_color: Option<String>,
    pub arrow_color: Option<String>,
    pub arrow_line_width: Option<f64>,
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

    pub fn line_height(family: &str, size: f64, bold: bool, italic: bool) -> f64 {
        m(family, size, bold, italic).height
    }
}

fn named_color(value: &str) -> String {
    let v = value.trim().trim_matches('"');
    if v.starts_with('#') {
        return v.to_string();
    }
    crate::dialect::style::plantuml_named_color(v)
        .map(str::to_string)
        .unwrap_or_else(|| v.to_string())
}

fn parse_style(source: &str) -> MindmapStyle {
    let mut style = MindmapStyle::default();
    let mut in_style = false;
    let mut in_node = false;
    for line in source.lines() {
        let trimmed = line.trim();
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("<style>") {
            in_style = true;
            continue;
        }
        if lower.starts_with("</style>") {
            in_style = false;
            in_node = false;
            continue;
        }
        if !in_style {
            continue;
        }
        if !in_node {
            if lower.starts_with("node") && trimmed.contains('{') {
                in_node = true;
            }
            continue;
        }
        if trimmed == "}" {
            in_node = false;
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let key = parts.next().unwrap_or("");
        let value = trimmed[key.len()..].trim();
        match key.to_ascii_lowercase().as_str() {
            "padding" => style.node_padding = value.parse().ok(),
            "margin" => style.node_margin = value.parse().ok(),
            "backgroundcolor" => style.node_bg = Some(named_color(value)),
            "linecolor" => style.node_border = Some(named_color(value)),
            "linethickness" => style.node_line_width = value.parse().ok(),
            "roundcorner" => style.node_corner = value.parse().ok(),
            "fontcolor" => style.font_color = Some(named_color(value)),
            _ => {}
        }
    }
    style
}

pub(crate) fn draw_mindmap(
    source: &str,
    _metrics: &MemoizedMetrics<crate::dialect_profile::DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    let full = format!("@startmindmap\n{source}\n@endmindmap");
    let diagram = parser::parse_mindmap_diagram(&full).ok()?;
    let style = parse_style(source);
    let layout = layout::layout_mindmap(&diagram, &style).ok()?;
    let offset_y = 0.0;
    let (canvas_w, canvas_h);
    if let Some(caption) = diagram.caption.as_deref().filter(|c| !c.is_empty()) {
        let (body_w, body_h) = layout.raw_body_dim.unwrap_or((layout.width, layout.height));
        let cap_w = mb_metrics::text_width(caption, "SansSerif", 14.0, false, false);
        let cap_h = mb_metrics::line_height("SansSerif", 14.0, false, false);
        let cap_dim_w = cap_w + 3.0;
        let cap_dim_h = cap_h + 3.0;
        let after_w = body_w.max(cap_dim_w);
        let cap_block_x = 10.0 + ((after_w - cap_dim_w) / 2.0).max(0.0);
        let text_x = cap_block_x + 1.0;
        let text_y = 10.0
            + body_h
            + 1.0
            + mb_metrics::ascent("SansSerif", 14.0, false, false);
        let _ = builder.text_styled(
            "mindmap-caption".to_string(),
            text_x,
            text_y,
            std::slice::from_ref(&caption.to_string()),
            "start",
            14.0,
            crate::dialect::style::PLANTUML_PROFILE_BLACK,
            Some("sans-serif"),
            false,
        );
        canvas_w = ((after_w + 1.0 + 20.0 + 1.0) as i32).max(10) as f64;
        canvas_h = ((body_h + cap_dim_h + 1.0 + 10.0 + 10.0 + 1.0) as i32).max(10) as f64;
    } else {
        canvas_w = ((layout.width + 1.0) as i32).max(10) as f64;
        canvas_h = ((layout.height + 1.0) as i32).max(10) as f64;
    }
    render::render_layout(&layout, &style, builder, offset_y);
    Some((canvas_w, canvas_h))
}

mod mb_metrics {
    use super::DialectProfile;
    pub fn text_width(text: &str, family: &str, size: f64, bold: bool, italic: bool) -> f64 {
        DialectProfile::PlantUml
            .metrics()
            .measure_with_family(text, family, size, bold, italic)
            .width
    }
    pub fn ascent(family: &str, size: f64, bold: bool, italic: bool) -> f64 {
        DialectProfile::PlantUml
            .metrics()
            .measure_with_family("", family, size, bold, italic)
            .ascent
    }
    pub fn line_height(family: &str, size: f64, bold: bool, italic: bool) -> f64 {
        DialectProfile::PlantUml
            .metrics()
            .measure_with_family("", family, size, bold, italic)
            .height
    }
}
