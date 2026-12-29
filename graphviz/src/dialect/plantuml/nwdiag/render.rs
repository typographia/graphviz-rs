use super::layout::{LinkOrLabel, NwdiagLayout};
use crate::dialect::style::{
    PLANTUML_PROFILE_BLACK, PLANTUML_PROFILE_INK, PLANTUML_PROFILE_LIFELINE,
    PLANTUML_PROFILE_PANEL,
};
use crate::frontends::common::DrawBuilder;
use drawing_ir::Attr;
use std::collections::BTreeMap;

const TUBE_FILL: &str = PLANTUML_PROFILE_LIFELINE;
const LINE_COLOR: &str = PLANTUML_PROFILE_INK;
const BOX_FILL: &str = PLANTUML_PROFILE_PANEL;
const BOX_STROKE: &str = PLANTUML_PROFILE_INK;
const TEXT_COLOR: &str = PLANTUML_PROFILE_BLACK;

pub(super) fn render_nwdiag(layout: &NwdiagLayout, builder: &mut DrawBuilder, offset_y: f64) {
    let mut n = 0usize;
    for nl in &layout.net_labels {
        let _ = builder.text_styled(
            format!("nw-net-{n}"),
            nl.x,
            nl.y + offset_y,
            std::slice::from_ref(&nl.name),
            "start",
            12.0,
            TEXT_COLOR,
            Some("sans-serif"),
            false,
        );
        n += 1;
        if let Some(addr) = &nl.address {
            let name_w = super::font_metrics::text_width(&nl.name, "SansSerif", 12.0, false, false);
            let addr_w = super::font_metrics::text_width(addr, "SansSerif", 12.0, false, false);
            let actual_addr_x = nl.x + name_w - addr_w;
            let _ = builder.text_styled(
                format!("nw-net-addr-{n}"),
                actual_addr_x,
                nl.addr_y + offset_y,
                std::slice::from_ref(addr),
                "start",
                12.0,
                TEXT_COLOR,
                Some("sans-serif"),
                false,
            );
            n += 1;
        }
    }
    for tube in &layout.tubes {
        let fill = tube.color.as_deref().unwrap_or(TUBE_FILL);
        let mut g = BTreeMap::new();
        g.insert("shape".to_string(), Attr::str("rect"));
        g.insert("x".to_string(), Attr::float(tube.x));
        g.insert("y".to_string(), Attr::float(tube.y + offset_y));
        g.insert("width".to_string(), Attr::float(tube.width));
        g.insert("height".to_string(), Attr::float((tube.height as i32) as f64));
        builder.shape_geometry_styled(
            format!("nw-tube-{n}"),
            g,
            fill,
            LINE_COLOR,
            1.0,
            &[],
        );
        n += 1;
    }
    for group in &layout.server_link_groups {
        for item in &group.links_and_labels {
            match item {
                LinkOrLabel::Link(link) => {
                    let mut g = BTreeMap::new();
                    g.insert("shape".to_string(), Attr::str("line"));
                    g.insert(
                        "points".to_string(),
                        Attr::Array(vec![
                            Attr::float(link.x),
                            Attr::float(link.y1 + offset_y),
                            Attr::float(link.x),
                            Attr::float(link.y2 + offset_y),
                        ]),
                    );
                    builder.shape_geometry_styled(
                        format!("nw-link-{n}"),
                        g,
                        "none",
                        LINE_COLOR,
                        1.0,
                        &[],
                    );
                    n += 1;
                }
                LinkOrLabel::Label(al) => {
                    let _ = builder.text_styled(
                        format!("nw-label-{n}"),
                        al.x,
                        al.y + offset_y,
                        std::slice::from_ref(&al.text),
                        "start",
                        11.0,
                        TEXT_COLOR,
                        Some("sans-serif"),
                        false,
                    );
                    n += 1;
                }
            }
        }
    }
    for sb in &layout.server_boxes {
        let mut g = BTreeMap::new();
        g.insert("shape".to_string(), Attr::str("rect"));
        g.insert("x".to_string(), Attr::float(sb.rect_x));
        g.insert("y".to_string(), Attr::float(sb.rect_y + offset_y));
        g.insert("width".to_string(), Attr::float(sb.rect_w));
        g.insert("height".to_string(), Attr::float(sb.rect_h));
        builder.shape_geometry_styled(
            format!("nw-box-{n}"),
            g,
            BOX_FILL,
            BOX_STROKE,
            0.5,
            &[],
        );
        let _ = builder.text_styled(
            format!("nw-box-text-{n}"),
            sb.text_x,
            sb.text_y + offset_y,
            std::slice::from_ref(&sb.label),
            "start",
            12.0,
            TEXT_COLOR,
            Some("sans-serif"),
            false,
        );
        n += 1;
    }
}
