#![allow(dead_code)]
macro_rules! nw_debug { ($($arg:tt)*) => {}; }

mod layout;
mod model;
mod parser;
mod render;

use crate::dialect_profile::DialectProfile;
use crate::frontends::common::DrawBuilder;
use drawing_ir::text_metrics::MemoizedMetrics;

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
    let start = lines
        .iter()
        .position(|l| l.trim().starts_with("@startnwdiag"))?;
    let end = lines
        .iter()
        .rposition(|l| l.trim().starts_with("@endnwdiag"))?;
    Some(lines[start + 1..end].join("\n"))
}

pub(crate) fn draw_nwdiag(
    source: &str,
    _metrics: &MemoizedMetrics<crate::dialect_profile::DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    let full = format!("@startnwdiag\n{source}\n@endnwdiag");
    let diagram = parser::parse_nwdiag_diagram(&full).ok()?;
    let layout = layout::layout_nwdiag(&diagram).ok()?;
    let mut offset_y = 0.0;
    let mut canvas_w;
    let mut canvas_h;
    if let Some(title) = diagram.title.as_deref().filter(|t| !t.is_empty()) {
        let title_w = font_metrics::text_width(title, "SansSerif", 14.0, true, false);
        let title_h = font_metrics::line_height("SansSerif", 14.0, true, false);
        let title_dim_w = title_w + 21.0;
        let title_dim_h = title_h + 21.0;
        let after_w = layout.width.max(title_dim_w);
        let block_x = ((after_w - title_dim_w) / 2.0).max(0.0);
        let text_x = block_x + 10.0;
        let text_y = 10.0 + font_metrics::ascent("SansSerif", 14.0, true, false);
        let _ = builder.text_styled(
            "nwdiag-title".to_string(),
            text_x,
            text_y,
            std::slice::from_ref(&title.to_string()),
            "start",
            14.0,
            crate::dialect::style::PLANTUML_PROFILE_BLACK,
            Some("sans-serif"),
            true,
        );
        offset_y = title_dim_h;
        canvas_w = ((after_w + 1.0 + 1.0) as i32).max(10) as f64;
        canvas_h = ((layout.height + title_dim_h + 1.0 + 1.0) as i32).max(10) as f64;
    } else {
        canvas_w = if layout.width.is_finite() && layout.width > 0.0 {
            ((layout.width + 1.0) as i32).max(10) as f64
        } else {
            10.0
        };
        canvas_h = if layout.height.is_finite() && layout.height > 0.0 {
            ((layout.height + 1.0) as i32).max(10) as f64
        } else {
            10.0
        };
    }
    render::render_nwdiag(&layout, builder, offset_y);
    if canvas_w < 10.0 { canvas_w = 10.0; }
    if canvas_h < 10.0 { canvas_h = 10.0; }
    Some((canvas_w, canvas_h))
}
