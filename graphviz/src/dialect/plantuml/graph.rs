//! PlantUML generic/class/state/component node materializer (T-154 family split).

use super::*;

fn state_description_lines(description: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for part in description.split('\n') {
        let bytes = part.as_bytes();
        let mut start = 0usize;
        let mut index = 0usize;
        while index < bytes.len() {
            if bytes[index] == b'\\' && index + 1 < bytes.len() && bytes[index + 1] == b'n' {
                lines.push(part[start..index].to_string());
                start = index + 2;
                index += 2;
            } else {
                index += 1;
            }
        }
        lines.push(part[start..].to_string());
    }
    lines
}

fn state_tab_width(metrics: &MemoizedMetrics<DialectTextMetrics>) -> f64 {
    text_width(metrics, "        ", "SansSerif", 12.0, false, false)
}

fn state_visual_width(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    text: &str,
    font_size: f64,
    tab_width: f64,
) -> f64 {
    let mut x = 0.0f64;
    let mut rest = text;
    while let Some(pos) = rest.find("\\t") {
        if pos > 0 {
            x += text_width(metrics, &rest[..pos], "SansSerif", font_size, false, false);
        }
        let remainder = x % tab_width;
        x += tab_width - remainder;
        rest = &rest[pos + 2..];
    }
    if !rest.is_empty() {
        x += text_width(metrics, rest, "SansSerif", font_size, false, false);
    }
    x
}

fn materialize_state_node(
    op: &Operation,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    let name = op_str(op, "label")?;
    let body = op_dict(op, "body");
    let description = body.and_then(|b| dict_str(b, "description")).unwrap_or("");
    let lines = if description.is_empty() {
        Vec::new()
    } else {
        state_description_lines(description)
    };
    let tab_width = state_tab_width(metrics);
    let name_width = text_width(metrics, name, "SansSerif", 14.0, false, false);
    let name_w = name_width + 20.0;
    let desc_w = lines
        .iter()
        .map(|line| state_visual_width(metrics, line, 12.0, tab_width) + 20.0)
        .fold(0.0f64, f64::max);
    let width = name_w.max(desc_w).max(50.0);
    let name_h = metrics
        .inner()
        .measure_with_family("", "SansSerif", 14.0, false, false)
        .height;
    let desc_h = metrics
        .inner()
        .measure_with_family("", "SansSerif", 12.0, false, false)
        .height;
    let height = (name_h + lines.len() as f64 * desc_h + 20.0).max(50.0);
    let x = 7.0;
    let y = 7.0;
    rounded_rect(
        builder,
        "state-node".to_string(),
        x,
        y,
        width,
        height,
        12.5,
        12.5,
        PLANTUML_PROFILE_PANEL,
        PLANTUML_PROFILE_INK,
        0.5,
    );
    let sep_y = y + 26.2969;
    line_geometry(
        builder,
        "state-sep".to_string(),
        x,
        sep_y,
        x + width,
        sep_y,
        PLANTUML_PROFILE_INK,
        0.5,
    );
    let name_x = x + (width - name_width) / 2.0;
    let _ = builder.text_styled(
        "state-name".to_string(),
        name_x,
        y + 17.9951,
        &[name.to_string()],
        "start",
        14.0,
        PLANTUML_PROFILE_BLACK,
        Some("sans-serif"),
        false,
    );
    for (index, line) in lines.iter().enumerate() {
        let tabs = line.len() - line.trim_start_matches("\\t").len();
        let text = line.trim_start_matches("\\t");
        let display = if text.is_empty() {
            "\u{00a0}".to_string()
        } else {
            text.to_string()
        };
        let _ = builder.text_styled(
            format!("state-desc:{index}"),
            x + 5.0 + (tabs / 2) as f64 * tab_width,
            sep_y + 16.1386 + index as f64 * desc_h,
            &[display],
            "start",
            12.0,
            PLANTUML_PROFILE_BLACK,
            Some("sans-serif"),
            false,
        );
    }
    let canvas_w = (x + width + 7.0).floor().max(10.0);
    let canvas_h = (y + height + 6.0).floor().max(10.0);
    Some((canvas_w, canvas_h))
}

fn materialize_component_node(
    op: &Operation,
    kind: &str,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    let label = op_str(op, "label").unwrap_or("");
    let lines: Vec<&str> = label.split('\n').collect();
    let (ml, mr, mt, mb) = if kind == "component" {
        (15.0, 25.0, 20.0, 10.0)
    } else {
        (10.0, 10.0, 10.0, 10.0)
    };
    let text_widths: Vec<f64> = lines
        .iter()
        .map(|line| text_width(metrics, line, "SansSerif", 14.0, false, false))
        .collect();
    let max_text = text_widths.iter().copied().fold(0.0f64, f64::max);
    let width = max_text + ml + mr;
    let line_height = metrics
        .inner()
        .measure_with_family("", "SansSerif", 14.0, false, false)
        .height;
    let height = lines.len().max(1) as f64 * line_height + mt + mb;
    let x = 7.0;
    let y = 7.0;
    rounded_rect(
        builder,
        "comp-node".to_string(),
        x,
        y,
        width,
        height,
        2.5,
        2.5,
        PLANTUML_PROFILE_PANEL,
        PLANTUML_PROFILE_INK,
        0.5,
    );
    if kind == "component" {
        builder.shape_typed_styled(
            "comp-icon".to_string(),
            "rect",
            x + width - 20.0,
            y + 5.0,
            15.0,
            10.0,
            PLANTUML_PROFILE_PANEL,
            PLANTUML_PROFILE_INK,
            0.5,
            &[],
        );
        builder.shape_typed_styled(
            "comp-icon-1".to_string(),
            "rect",
            x + width - 22.0,
            y + 7.0,
            4.0,
            2.0,
            PLANTUML_PROFILE_PANEL,
            PLANTUML_PROFILE_INK,
            0.5,
            &[],
        );
        builder.shape_typed_styled(
            "comp-icon-2".to_string(),
            "rect",
            x + width - 22.0,
            y + 11.0,
            4.0,
            2.0,
            PLANTUML_PROFILE_PANEL,
            PLANTUML_PROFILE_INK,
            0.5,
            &[],
        );
    }
    let ascent = font_ascent(metrics, "SansSerif", 14.0, false, false);
    for (index, line) in lines.iter().enumerate() {
        let _ = builder.text_styled(
            format!("comp-text:{index}"),
            x + ml,
            y + mt + ascent + index as f64 * line_height,
            &[(*line).to_string()],
            "start",
            14.0,
            PLANTUML_PROFILE_BLACK,
            Some("sans-serif"),
            false,
        );
    }
    let canvas_w = (width + 20.0).ceil().max(10.0);
    let canvas_h = (height + 20.0).ceil().max(10.0);
    Some((canvas_w, canvas_h))
}

fn materialize_rounded_node(
    builder: &mut DrawBuilder,
    id: &str,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    rx: f64,
) {
    rounded_rect(
        builder,
        id.to_string(),
        x,
        y,
        width,
        height,
        rx,
        rx,
        PLANTUML_PROFILE_PANEL,
        PLANTUML_PROFILE_INK,
        0.5,
    );
}

pub(crate) fn materialize_graph_profile(
    ops: &[&Operation],
    nodes: &[&Operation],
    edge_count: usize,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    if nodes.is_empty() {
        return None;
    }
    let all_actions = nodes
        .iter()
        .all(|op| op_dict(op, "activity").and_then(|a| dict_str(a, "kind")) == Some("action"));
    if all_actions {
        return materialize_activity_actions(ops, nodes, edge_count, metrics, builder);
    }
    if nodes.len() != 1 || edge_count != 0 {
        return None;
    }
    let op = nodes[0];
    let element_kind = op_str(op, "element_kind").unwrap_or("");
    if element_kind == "state" {
        return materialize_state_node(op, metrics, builder);
    }
    let body = op_dict(op, "body");
    let uml_kind = body.and_then(|b| dict_str(b, "uml_kind")).unwrap_or("");
    let shape = op_str(op, "shape").unwrap_or("");
    if element_kind == "component" || uml_kind == "component" || shape == "component" {
        return materialize_component_node(op, "component", metrics, builder);
    }
    if element_kind == "rectangle" || uml_kind == "rectangle" {
        return materialize_component_node(op, "rectangle", metrics, builder);
    }
    let _ = materialize_rounded_node;
    None
}
