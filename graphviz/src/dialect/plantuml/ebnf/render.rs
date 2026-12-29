use super::font_metrics;
use super::layout::{EbnfElement, EbnfLayout};

const FONT_SIZE: f64 = 14.0;
const COMMENT_FS: f64 = 13.0;
const STROKE: &str = crate::dialect::style::PLANTUML_PROFILE_INK;
const TEXT_C: &str = crate::dialect::style::PLANTUML_PROFILE_BLACK;
const NOTE_BG: &str = crate::dialect::style::PLANTUML_PROFILE_NOTE;

pub(super) fn render_ebnf(layout: &EbnfLayout, builder: &mut crate::frontends::common::DrawBuilder) {
    let _ = builder;
    for (idx, e) in layout.elements.iter().enumerate() {
        render_element(idx, e, builder);
    }
}

fn text_id(kind: &str, idx: usize) -> String {
    format!("ebnf-{kind}-{idx}")
}

fn render_element(
    idx: usize,
    e: &EbnfElement,
    builder: &mut crate::frontends::common::DrawBuilder,
) {
    use drawing_ir::Attr;
    match e {
        EbnfElement::Title { x, y, text } => {
            let _ = builder.text_styled(
                text_id("title", idx),
                *x,
                *y,
                std::slice::from_ref(text),
                "start",
                FONT_SIZE,
                TEXT_C,
                Some("sans-serif"),
                true,
            );
        }
        EbnfElement::Comment {
            x,
            y,
            width,
            height,
            text,
        } => {
            let fold = 10.0;
            let d1 = format!(
                "M{:.4},{:.4} L{:.4},{:.4} L{:.4},{:.4} L{:.4},{:.4} L{:.4},{:.4} L{:.4},{:.4}",
                x,
                y,
                x,
                y + height,
                x + width,
                y + height,
                x + width,
                y + fold,
                x + width - fold,
                y,
                x,
                y
            );
            let mut g = std::collections::BTreeMap::new();
            g.insert("shape".to_string(), Attr::str("path"));
            g.insert("d".to_string(), Attr::str(d1));
            builder.shape_geometry_styled(
                format!("ebnf-note-{idx}"),
                g,
                NOTE_BG,
                STROKE,
                0.5,
                &[],
            );
            let d2 = format!(
                "M{:.4},{:.4} L{:.4},{:.4} L{:.4},{:.4} L{:.4},{:.4}",
                x + width - fold,
                y,
                x + width - fold,
                y + fold,
                x + width,
                y + fold,
                x + width - fold,
                y
            );
            let mut g2 = std::collections::BTreeMap::new();
            g2.insert("shape".to_string(), Attr::str("path"));
            g2.insert("d".to_string(), Attr::str(d2));
            builder.shape_geometry_styled(
                format!("ebnf-note-fold-{idx}"),
                g2,
                NOTE_BG,
                STROKE,
                0.5,
                &[],
            );
            let asc = font_metrics::ascent("SansSerif", COMMENT_FS, false, false);
            let space_w = font_metrics::text_width(" ", "SansSerif", COMMENT_FS, false, false);
            let _ = builder.text_styled(
                text_id("comment", idx),
                x + 6.0 + space_w,
                y + 5.0 + asc,
                std::slice::from_ref(text),
                "start",
                COMMENT_FS,
                TEXT_C,
                Some("sans-serif"),
                false,
            );
        }
        EbnfElement::RuleName { x, y, text } => {
            let _ = builder.text_styled(
                text_id("rule", idx),
                *x,
                *y,
                std::slice::from_ref(text),
                "start",
                FONT_SIZE,
                TEXT_C,
                Some("sans-serif"),
                true,
            );
        }
        EbnfElement::TerminalBox {
            x,
            y,
            width,
            height,
            text,
        } => {
            builder.shape_typed_styled(
                format!("ebnf-terminal-{idx}"),
                "rect",
                *x,
                *y,
                *width,
                *height,
                "none",
                STROKE,
                0.5,
                &[],
            );
            let asc = font_metrics::ascent("SansSerif", FONT_SIZE, false, false);
            let _ = builder.text_styled(
                text_id("terminal-text", idx),
                x + 5.0,
                y + asc + 5.0,
                std::slice::from_ref(text),
                "start",
                FONT_SIZE,
                TEXT_C,
                Some("sans-serif"),
                false,
            );
        }
        EbnfElement::NonTerminalBox {
            x,
            y,
            width,
            height,
            text,
        } => {
            let mut g = std::collections::BTreeMap::new();
            g.insert("shape".to_string(), Attr::str("rect"));
            g.insert("x".to_string(), Attr::float(*x));
            g.insert("y".to_string(), Attr::float(*y));
            g.insert("width".to_string(), Attr::float(*width));
            g.insert("height".to_string(), Attr::float(*height));
            g.insert("rx".to_string(), Attr::float(5.0));
            g.insert("ry".to_string(), Attr::float(5.0));
            builder.shape_geometry_styled(
                format!("ebnf-nonterminal-{idx}"),
                g,
                crate::dialect::style::PLANTUML_PROFILE_PANEL,
                STROKE,
                1.5,
                &[],
            );
            let asc = font_metrics::ascent("SansSerif", FONT_SIZE, false, false);
            let _ = builder.text_styled(
                text_id("nonterminal-text", idx),
                x + 5.0,
                y + asc + 5.0,
                std::slice::from_ref(text),
                "start",
                FONT_SIZE,
                TEXT_C,
                Some("sans-serif"),
                false,
            );
        }
        EbnfElement::HLine {
            x1,
            y1,
            x2,
            y2,
            stroke_width,
        } => {
            let mut g = std::collections::BTreeMap::new();
            g.insert("shape".to_string(), Attr::str("line"));
            let pts = vec![
                Attr::float(*x1),
                Attr::float(*y1),
                Attr::float(*x2),
                Attr::float(*y2),
            ];
            g.insert("points".to_string(), Attr::Array(pts));
            builder.shape_geometry_styled(
                format!("ebnf-hline-{idx}"),
                g,
                "none",
                STROKE,
                *stroke_width,
                &[],
            );
        }
        EbnfElement::VLine {
            x1,
            y1,
            x2,
            y2,
            stroke_width,
        } => {
            let mut g = std::collections::BTreeMap::new();
            g.insert("shape".to_string(), Attr::str("line"));
            let pts = vec![
                Attr::float(*x1),
                Attr::float(*y1),
                Attr::float(*x2),
                Attr::float(*y2),
            ];
            g.insert("points".to_string(), Attr::Array(pts));
            builder.shape_geometry_styled(
                format!("ebnf-vline-{idx}"),
                g,
                "none",
                STROKE,
                *stroke_width,
                &[],
            );
        }
        EbnfElement::Path {
            d,
            fill,
            stroke_width,
        } => {
            let mut g = std::collections::BTreeMap::new();
            g.insert("shape".to_string(), Attr::str("path"));
            g.insert("d".to_string(), Attr::str(d.clone()));
            let fill_c = if *fill { STROKE } else { "none" };
            builder.shape_geometry_styled(
                format!("ebnf-path-{idx}"),
                g,
                fill_c,
                STROKE,
                *stroke_width,
                &[],
            );
        }
        EbnfElement::StartCircle { cx, cy, r } => {
            let mut g = std::collections::BTreeMap::new();
            g.insert("shape".to_string(), Attr::str("ellipse"));
            g.insert("x".to_string(), Attr::float(cx - r));
            g.insert("y".to_string(), Attr::float(cy - r));
            g.insert("width".to_string(), Attr::float(2.0 * r));
            g.insert("height".to_string(), Attr::float(2.0 * r));
            builder.shape_geometry_styled(
                format!("ebnf-start-{idx}"),
                g,
                "none",
                STROKE,
                2.0,
                &[],
            );
        }
        EbnfElement::EndCircle { cx, cy, r } => {
            let mut g = std::collections::BTreeMap::new();
            g.insert("shape".to_string(), Attr::str("ellipse"));
            g.insert("x".to_string(), Attr::float(cx - r));
            g.insert("y".to_string(), Attr::float(cy - r));
            g.insert("width".to_string(), Attr::float(2.0 * r));
            g.insert("height".to_string(), Attr::float(2.0 * r));
            builder.shape_geometry_styled(
                format!("ebnf-end-{idx}"),
                g,
                STROKE,
                STROKE,
                1.0,
                &[],
            );
        }
        EbnfElement::Arrow { x, y } => {
            let d = format!(
                "M{:.4},{:.4} L{:.4},{:.4} L{:.4},{:.4} L{:.4},{:.4} L{:.4},{:.4}",
                x,
                y,
                x,
                y - 3.0,
                x + 6.0,
                y,
                x,
                y + 3.0,
                x,
                y
            );
            let mut g = std::collections::BTreeMap::new();
            g.insert("shape".to_string(), Attr::str("path"));
            g.insert("d".to_string(), Attr::str(d));
            builder.shape_geometry_styled(
                format!("ebnf-arrow-{idx}"),
                g,
                STROKE,
                "none",
                0.0,
                &[],
            );
        }
        EbnfElement::LeftArrow { x, y } => {
            let d = format!(
                "M{:.4},{:.4} L{:.4},{:.4} L{:.4},{:.4} L{:.4},{:.4} L{:.4},{:.4}",
                x,
                y,
                x,
                y - 3.0,
                x - 6.0,
                y,
                x,
                y + 3.0,
                x,
                y
            );
            let mut g = std::collections::BTreeMap::new();
            g.insert("shape".to_string(), Attr::str("path"));
            g.insert("d".to_string(), Attr::str(d));
            builder.shape_geometry_styled(
                format!("ebnf-leftarrow-{idx}"),
                g,
                STROKE,
                "none",
                0.0,
                &[],
            );
        }
        EbnfElement::DashedBox { .. }
        | EbnfElement::TerminalText { .. }
        | EbnfElement::RepetitionLabel { .. } => {}
    }
}
