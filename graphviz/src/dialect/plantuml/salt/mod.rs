#![allow(dead_code)]
mod layout;
mod model;
mod parser;
mod render;

use crate::dialect_profile::DialectProfile;
use crate::frontends::common::DrawBuilder;
use drawing_ir::text_metrics::MemoizedMetrics;

const NEWLINE_CHAR: char = '\u{E100}';

mod font_metrics {
    use super::DialectProfile;

    pub fn text_width(text: &str, family: &str, size: f64, bold: bool, italic: bool) -> f64 {
        DialectProfile::PlantUml
            .metrics()
            .measure_with_family(text, family, size, bold, italic)
            .width
    }
}

pub(crate) fn draw_salt(
    source: &str,
    _metrics: &MemoizedMetrics<crate::dialect_profile::DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    let full = format!("@startsalt\n{source}\n@endsalt");
    let diagram = parser::parse_salt_diagram(&full).ok()?;
    let layout = layout::layout_salt(&diagram).ok()?;
    render::render_salt(&layout, builder);
    Some((layout.width, layout.height))
}
