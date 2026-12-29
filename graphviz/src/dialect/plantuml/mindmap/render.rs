use super::layout::{DrawItem, MindmapEdgeLayout, MindmapLayout};
use super::MindmapStyle;
use crate::frontends::common::DrawBuilder;
use drawing_ir::Attr;
use std::collections::BTreeMap;

const FONT_SIZE: f64 = 14.0;
const NOTE_FOLD: f64 = 8.0;

fn fc(v: f64) -> String {
    if v == 0.0 {
        "0".to_string()
    } else {
        let s = format!("{v:.4}");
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
}

fn rect_geom(x: f64, y: f64, w: f64, h: f64, rx: f64) -> BTreeMap<String, Attr> {
    let mut g = BTreeMap::new();
    g.insert("shape".to_string(), Attr::str("rect"));
    g.insert("x".to_string(), Attr::float(x));
    g.insert("y".to_string(), Attr::float(y));
    g.insert("width".to_string(), Attr::float(w));
    g.insert("height".to_string(), Attr::float(h));
    if rx > 0.0 {
        g.insert("rx".to_string(), Attr::float(rx));
        g.insert("ry".to_string(), Attr::float(rx));
    }
    g
}

fn path_geom(d: String) -> BTreeMap<String, Attr> {
    let mut g = BTreeMap::new();
    g.insert("shape".to_string(), Attr::str("path"));
    g.insert("d".to_string(), Attr::str(d));
    g
}

pub(super) fn render_layout(
    layout: &MindmapLayout,
    style: &MindmapStyle,
    builder: &mut DrawBuilder,
    offset_y: f64,
) {
    let node_bg = style
        .node_bg
        .clone()
        .unwrap_or_else(|| crate::dialect::style::PLANTUML_PROFILE_PANEL.to_string());
    let root_bg = if style.node_bg.is_some() {
        node_bg.clone()
    } else {
        crate::dialect::style::PLANTUML_PROFILE_MINDMAP_ROOT.to_string()
    };
    let border = style
        .node_border
        .clone()
        .unwrap_or_else(|| crate::dialect::style::PLANTUML_PROFILE_INK.to_string());
    let border_w = style.node_line_width.unwrap_or(0.5);
    let corner = style.node_corner.map(|v| v / 2.0).unwrap_or(10.0);
    let font_color = style
        .font_color
        .clone()
        .unwrap_or_else(|| crate::dialect::style::PLANTUML_PROFILE_BLACK.to_string());
    let edge_color = style
        .arrow_color
        .clone()
        .unwrap_or_else(|| crate::dialect::style::PLANTUML_PROFILE_INK.to_string());
    let edge_w = style.arrow_line_width.unwrap_or(1.0);

    let mut seq = 0usize;
    if layout.draw_order.is_empty() {
        for (idx, node) in layout.nodes.iter().enumerate() {
            render_node(builder, seq, node, &root_bg, &node_bg, &border, &font_color, border_w, corner, offset_y);
            let _ = idx;
            seq += 1;
        }
        for edge in &layout.edges {
            render_edge(builder, seq, edge, &edge_color, edge_w, offset_y);
            seq += 1;
        }
    } else {
        for item in &layout.draw_order {
            match item {
                DrawItem::Node(idx) => {
                    let node = &layout.nodes[*idx];
                    render_node(builder, seq, node, &root_bg, &node_bg, &border, &font_color, border_w, corner, offset_y);
                }
                DrawItem::Edge(idx) => {
                    render_edge(builder, seq, &layout.edges[*idx], &edge_color, edge_w, offset_y);
                }
            }
            seq += 1;
        }
    }
    for note in &layout.notes {
        if let Some((x1, y1, x2, y2)) = note.connector {
            let mut g = BTreeMap::new();
            g.insert("shape".to_string(), Attr::str("line"));
            g.insert(
                "points".to_string(),
                Attr::Array(vec![
                    Attr::float(x1),
                    Attr::float(y1 + offset_y),
                    Attr::float(x2),
                    Attr::float(y2 + offset_y),
                ]),
            );
            builder.shape_geometry_styled(
                format!("mm-note-line-{seq}"),
                g,
                "none",
                crate::dialect::style::PLANTUML_PROFILE_INK,
                0.5,
                &[("dash", "4,4")],
            );
        }
        let fold_x = note.x + note.width - NOTE_FOLD;
        let fold_y = note.y + NOTE_FOLD + offset_y;
        let x2 = note.x + note.width;
        let y2 = note.y + note.height + offset_y;
        let pts = vec![
            Attr::float(note.x),
            Attr::float(note.y + offset_y),
            Attr::float(fold_x),
            Attr::float(note.y + offset_y),
            Attr::float(x2),
            Attr::float(fold_y),
            Attr::float(x2),
            Attr::float(y2),
            Attr::float(note.x),
            Attr::float(y2),
        ];
        let mut g = BTreeMap::new();
        g.insert("shape".to_string(), Attr::str("polygon"));
        g.insert("points".to_string(), Attr::Array(pts));
        builder.shape_geometry_styled(
            format!("mm-note-{seq}"),
            g,
            crate::dialect::style::PLANTUML_PROFILE_NOTE,
            crate::dialect::style::PLANTUML_PROFILE_INK,
            0.5,
            &[],
        );
        let d = format!(
            "M{} {} L{} {} L{} {}",
            fc(fold_x),
            fc(note.y + offset_y),
            fc(fold_x),
            fc(fold_y),
            fc(x2),
            fc(fold_y)
        );
        builder.shape_geometry_styled(
            format!("mm-note-fold-{seq}"),
            path_geom(d),
            "none",
            crate::dialect::style::PLANTUML_PROFILE_INK,
            0.5,
            &[],
        );
        let _ = builder.text_styled(
            format!("mm-note-text-{seq}"),
            note.x + 6.0,
            note.y + NOTE_FOLD + 12.0 + offset_y,
            std::slice::from_ref(&note.text),
            "start",
            13.0,
            &font_color,
            Some("sans-serif"),
            false,
        );
        seq += 1;
    }
}

#[allow(clippy::too_many_arguments)]
fn render_node(
    builder: &mut DrawBuilder,
    seq: usize,
    node: &super::layout::MindmapNodeLayout,
    root_bg: &str,
    child_bg: &str,
    border: &str,
    font_color: &str,
    border_w: f64,
    corner: f64,
    offset_y: f64,
) {
    let bg = if node.level == 1 { root_bg } else { child_bg };
    builder.shape_geometry_styled(
        format!("mm-node-{seq}"),
        rect_geom(node.x, node.y + offset_y, node.width, node.height, corner),
        bg,
        border,
        border_w,
        &[],
    );
    let raw_lines: Vec<String> = node
        .text
        .split("\\n")
        .flat_map(|s| s.split(super::NEWLINE_CHAR))
        .map(str::to_string)
        .collect();
    let n_lines = raw_lines.len().max(1);
    let text_h = super::mb_metrics::line_height("SansSerif", FONT_SIZE, false, false);
    let total_text_height = n_lines as f64 * text_h;
    let ascent = super::mb_metrics::ascent("SansSerif", FONT_SIZE, false, false);
    let text_start_y = node.y + offset_y + (node.height - total_text_height) / 2.0 + ascent;
    for (idx, raw_line) in raw_lines.iter().enumerate() {
        let full_w = super::mb_metrics::text_width(raw_line, "SansSerif", FONT_SIZE, false, false);
        let line_x = node.x + (node.width - full_w) / 2.0;
        let trimmed = raw_line.trim();
        let leading_space_w = if raw_line.starts_with(' ') {
            let left_trimmed = raw_line.trim_start();
            full_w - super::mb_metrics::text_width(left_trimmed, "SansSerif", FONT_SIZE, false, false)
        } else {
            0.0
        };
        let render_x = line_x + leading_space_w;
        let line_y = text_start_y + idx as f64 * text_h;
        let trimmed_line = trimmed.to_string();
        let _ = builder.text_styled(
            format!("mm-text-{seq}-{idx}"),
            render_x,
            line_y,
            std::slice::from_ref(&trimmed_line),
            "start",
            FONT_SIZE,
            font_color,
            Some("sans-serif"),
            false,
        );
    }
}

fn render_edge(
    builder: &mut DrawBuilder,
    seq: usize,
    edge: &MindmapEdgeLayout,
    color: &str,
    stroke_w: f64,
    offset_y: f64,
) {
    let line_seg = 10.0;
    let l1_x = edge.from_x + line_seg;
    let l2_x = edge.to_x - line_seg;
    let cx1 = (l1_x + l2_x) / 2.0;
    let cy1 = edge.from_y;
    let cx2 = (l1_x + l2_x) / 2.0;
    let cy2 = edge.to_y;
    let d = format!(
        "M{} {} L{} {} C{} {} {} {} {} {} L{} {}",
        fc(edge.from_x),
        fc(edge.from_y + offset_y),
        fc(l1_x),
        fc(edge.from_y + offset_y),
        fc(cx1),
        fc(cy1 + offset_y),
        fc(cx2),
        fc(cy2 + offset_y),
        fc(l2_x),
        fc(edge.to_y + offset_y),
        fc(edge.to_x),
        fc(edge.to_y + offset_y)
    );
    builder.shape_geometry_styled(
        format!("mm-edge-{seq}"),
        path_geom(d),
        "none",
        color,
        stroke_w,
        &[],
    );
}
