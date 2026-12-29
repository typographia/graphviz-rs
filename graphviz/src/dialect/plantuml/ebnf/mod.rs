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

    pub fn descent(family: &str, size: f64, bold: bool, italic: bool) -> f64 {
        let v = m(family, size, bold, italic);
        v.height - v.ascent
    }
}

fn fmt_coord(value: f64) -> String {
    if value == 0.0 {
        return "0".to_string();
    }
    let scaled = value * 10000.0;
    let rounded = if scaled >= 0.0 {
        (scaled + 0.5).floor()
    } else {
        (scaled - 0.5).ceil()
    } / 10000.0;
    if rounded == 0.0 {
        return "0".to_string();
    }
    let s = format!("{rounded:.4}");
    let bytes = s.as_bytes();
    let dot = s.find('.').unwrap();
    let mut end = s.len();
    while end > dot + 1 && bytes[end - 1] == b'0' {
        end -= 1;
    }
    if end == dot + 1 {
        end = dot;
    }
    s[..end].to_string()
}

pub(crate) fn draw_ebnf(
    source: &str,
    _metrics: &MemoizedMetrics<crate::dialect_profile::DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    let full = format!("@startebnf\n{source}\n@endebnf");
    let diagram = parser::parse_ebnf_diagram(&full).ok()?;
    let layout = layout::layout_ebnf(&diagram).ok()?;
    render::render_ebnf(&layout, builder);
    let sw = if layout.width.is_finite() && layout.width > 0.0 {
        ((layout.width + 1.0) as i32).max(10) as f64
    } else {
        10.0
    };
    let sh = if layout.height.is_finite() && layout.height > 0.0 {
        ((layout.height + 1.0) as i32).max(10) as f64
    } else {
        10.0
    };
    Some((sw, sh))
}
