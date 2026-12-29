use super::layout::{DrawCmd, SaltLayout};
use crate::frontends::common::DrawBuilder;
use drawing_ir::Attr;
use std::collections::BTreeMap;

const BLACK: &str = crate::dialect::style::PLANTUML_PROFILE_BLACK;

pub(super) fn render_salt(layout: &SaltLayout, builder: &mut DrawBuilder) {
    for (idx, cmd) in layout.commands.iter().enumerate() {
        emit_command(builder, idx, cmd);
    }
}

fn emit_command(builder: &mut DrawBuilder, idx: usize, cmd: &DrawCmd) {
    match cmd {
        DrawCmd::Text {
            x,
            y,
            text,
            text_length: _,
        } => {
            let _ = builder.text_styled(
                format!("salt-text-{idx}"),
                *x,
                *y,
                std::slice::from_ref(text),
                "start",
                12.0,
                BLACK,
                Some("sans-serif"),
                false,
            );
        }
        DrawCmd::Line { x1, y1, x2, y2 } => {
            let mut g = BTreeMap::new();
            g.insert("shape".to_string(), Attr::str("line"));
            g.insert(
                "points".to_string(),
                Attr::Array(vec![
                    Attr::float(*x1),
                    Attr::float(*y1),
                    Attr::float(*x2),
                    Attr::float(*y2),
                ]),
            );
            builder.shape_geometry_styled(
                format!("salt-line-{idx}"),
                g,
                "none",
                BLACK,
                1.0,
                &[],
            );
        }
        DrawCmd::RectOutline {
            x,
            y,
            w,
            h,
            stroke_width,
        } => {
            let mut g = BTreeMap::new();
            g.insert("shape".to_string(), Attr::str("rect"));
            g.insert("x".to_string(), Attr::float(*x));
            g.insert("y".to_string(), Attr::float(*y));
            g.insert("width".to_string(), Attr::float(*w));
            g.insert("height".to_string(), Attr::float(*h));
            builder.shape_geometry_styled(
                format!("salt-rect-{idx}"),
                g,
                "none",
                BLACK,
                *stroke_width,
                &[],
            );
        }
        DrawCmd::RectFilled {
            x,
            y,
            w,
            h,
            rx,
            fill,
            stroke_width,
        } => {
            let mut g = BTreeMap::new();
            g.insert("shape".to_string(), Attr::str("rect"));
            g.insert("x".to_string(), Attr::float(*x));
            g.insert("y".to_string(), Attr::float(*y));
            g.insert("width".to_string(), Attr::float(*w));
            g.insert("height".to_string(), Attr::float(*h));
            g.insert("rx".to_string(), Attr::float(*rx));
            g.insert("ry".to_string(), Attr::float(*rx));
            builder.shape_geometry_styled(
                format!("salt-filled-{idx}"),
                g,
                fill,
                BLACK,
                *stroke_width,
                &[],
            );
        }
        DrawCmd::Ellipse {
            cx,
            cy,
            rx,
            ry,
            stroke_width,
        } => {
            let mut g = BTreeMap::new();
            g.insert("shape".to_string(), Attr::str("ellipse"));
            g.insert("x".to_string(), Attr::float(cx - rx));
            g.insert("y".to_string(), Attr::float(cy - ry));
            g.insert("width".to_string(), Attr::float(2.0 * rx));
            g.insert("height".to_string(), Attr::float(2.0 * ry));
            builder.shape_geometry_styled(
                format!("salt-ellipse-{idx}"),
                g,
                "none",
                BLACK,
                *stroke_width,
                &[],
            );
        }
        DrawCmd::EllipseFilled {
            cx,
            cy,
            rx,
            ry,
            stroke_width,
        } => {
            let mut g = BTreeMap::new();
            g.insert("shape".to_string(), Attr::str("ellipse"));
            g.insert("x".to_string(), Attr::float(cx - rx));
            g.insert("y".to_string(), Attr::float(cy - ry));
            g.insert("width".to_string(), Attr::float(2.0 * rx));
            g.insert("height".to_string(), Attr::float(2.0 * ry));
            builder.shape_geometry_styled(
                format!("salt-ellipse-filled-{idx}"),
                g,
                BLACK,
                BLACK,
                *stroke_width,
                &[],
            );
        }
        DrawCmd::Polygon {
            points,
            stroke_width,
        } => {
            let flat: Vec<Attr> = points
                .iter()
                .flat_map(|(x, y)| [Attr::float(*x), Attr::float(*y)])
                .collect();
            let mut g = BTreeMap::new();
            g.insert("shape".to_string(), Attr::str("polygon"));
            g.insert("points".to_string(), Attr::Array(flat));
            builder.shape_geometry_styled(
                format!("salt-polygon-{idx}"),
                g,
                BLACK,
                BLACK,
                *stroke_width,
                &[],
            );
        }
    }
}
