//! PlantUML generic/class/state/component node materializer (T-154 family split).

use super::*;
use crate::dialect::style::PLANTUML_PROFILE_NOTE;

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

fn state_node_geometry(
    op: &Operation,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
) -> Option<(String, Vec<String>, f64, f64, f64, f64, f64)> {
    let name = op_str(op, "label")?.to_string();
    let body = op_dict(op, "body");
    let description = body.and_then(|b| dict_str(b, "description")).unwrap_or("");
    let lines = if description.is_empty() {
        Vec::new()
    } else {
        state_description_lines(description)
    };
    let tab_width = state_tab_width(metrics);
    let name_width = text_width(metrics, &name, "SansSerif", 14.0, false, false);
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
    Some((name, lines, width, height, name_width, name_h, desc_h))
}

fn draw_state_node_at(
    op: &Operation,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    builder: &mut DrawBuilder,
    x: f64,
    y: f64,
) -> Option<(f64, f64)> {
    let (name, lines, width, height, name_width, _name_h, desc_h) =
        state_node_geometry(op, metrics)?;
    let tab_width = state_tab_width(metrics);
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
        &[name],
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
    Some((width, height))
}

fn materialize_state_node(
    op: &Operation,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    let (width, height) = draw_state_node_at(op, metrics, builder, 7.0, 7.0)?;
    let canvas_w = (7.0 + width + 7.0).floor().max(10.0);
    let canvas_h = (7.0 + height + 6.0).floor().max(10.0);
    Some((canvas_w, canvas_h))
}

fn materialize_state_note_node(
    state_op: &Operation,
    note_op: &Operation,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    let (sw, sh) = draw_state_node_at(state_op, metrics, builder, 7.0, 7.0)?;
    let label = op_str(note_op, "label").unwrap_or("");
    let lines: Vec<&str> = label.split('\n').collect();
    let line_h = metrics
        .inner()
        .measure_with_family("", "SansSerif", 13.0, false, false)
        .height;
    let max_w = lines
        .iter()
        .map(|line| text_width(metrics, line, "SansSerif", 13.0, false, false))
        .fold(0.0f64, f64::max);
    let nw = (max_w + 21.0).max(60.0);
    let nh = (lines.len().max(1) as f64 * line_h + 10.0).max(25.1328);
    let layout_sw = (sw / 0.05).round() * 0.05;
    let nx = 7.0 + layout_sw + 35.0;
    let ny = ((7.0 + sh / 2.0 - nh / 2.0) * 100.0).round() / 100.0;
    let fold = 10.0;
    let body = format!(
        "M {nx} {ny} L {nx} {} L {} {} L {} {} L {} {ny} Z",
        ny + nh,
        nx + nw,
        ny + nh,
        nx + nw,
        ny + fold,
        nx + nw - fold
    );
    let mut geometry = BTreeMap::new();
    geometry.insert("shape".to_string(), Attr::str("path"));
    geometry.insert("d".to_string(), Attr::str(body));
    builder.shape_geometry_styled(
        "state-note-body".to_string(),
        geometry,
        PLANTUML_PROFILE_NOTE,
        PLANTUML_PROFILE_INK,
        0.5,
        &[],
    );
    let fold_d = format!(
        "M {} {ny} L {} {} L {} {} L {} {ny} Z",
        nx + nw - fold,
        nx + nw - fold,
        ny + fold,
        nx + nw,
        ny + fold,
        nx + nw - fold
    );
    let mut geometry = BTreeMap::new();
    geometry.insert("shape".to_string(), Attr::str("path"));
    geometry.insert("d".to_string(), Attr::str(fold_d));
    builder.shape_geometry_styled(
        "state-note-fold".to_string(),
        geometry,
        PLANTUML_PROFILE_NOTE,
        PLANTUML_PROFILE_INK,
        1.0,
        &[],
    );
    for (index, line) in lines.iter().enumerate() {
        let _ = builder.text_styled(
            format!("state-note-text:{index}"),
            nx + 6.0,
            ny + 17.0669 + index as f64 * line_h,
            &[(*line).to_string()],
            "start",
            13.0,
            PLANTUML_PROFILE_BLACK,
            Some("sans-serif"),
            false,
        );
    }
    let canvas_w = (nx + nw + 7.0).floor().max(10.0);
    let canvas_h = ((7.0 + sh).max(ny + nh) + 6.0).floor().max(10.0);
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


use crate::dialect::style::{
    PLANTUML_PROFILE_ABSTRACT_CIRCLE, PLANTUML_PROFILE_CLASS_CIRCLE, PLANTUML_PROFILE_ENUM_CIRCLE,
    PLANTUML_PROFILE_INTERFACE_CIRCLE, PLANTUML_PROFILE_VIS_PACKAGE_FILL,
    PLANTUML_PROFILE_VIS_PACKAGE_STROKE, PLANTUML_PROFILE_VIS_PRIVATE_FILL,
    PLANTUML_PROFILE_VIS_PRIVATE_STROKE, PLANTUML_PROFILE_VIS_PROTECTED,
    PLANTUML_PROFILE_VIS_PUBLIC_FILL, PLANTUML_PROFILE_VIS_PUBLIC_STROKE,
    resolve_plantuml_color_token,
};

const GLYPH_C_CENTER: (f64, f64) = (5.5, -6.5);
const GLYPH_I_CENTER: (f64, f64) = (5.0, -6.5);
const GLYPH_E_CENTER: (f64, f64) = (4.5, -6.5);
const GLYPH_A_CENTER: (f64, f64) = (4.5, -6.0);

const GLYPH_C_RAW: &[(char, &[(f64, f64)])] = &[
    ('M', &[(8.96875, -0.359375)]),
    ('Q', &[(8.390625, -0.0625), (7.75, 0.078125)]),
    ('Q', &[(7.109375, 0.234375), (6.40625, 0.234375)]),
    ('Q', &[(3.90625, 0.234375), (2.578125, -1.40625)]),
    ('Q', &[(1.265625, -3.0625), (1.265625, -6.1875)]),
    ('Q', &[(1.265625, -9.3125), (2.578125, -10.96875)]),
    ('Q', &[(3.90625, -12.625), (6.40625, -12.625)]),
    ('Q', &[(7.109375, -12.625), (7.75, -12.46875)]),
    ('Q', &[(8.40625, -12.3125), (8.96875, -12.015625)]),
    ('L', &[(8.96875, -9.296875)]),
    ('Q', &[(8.34375, -9.875), (7.75, -10.140625)]),
    ('Q', &[(7.15625, -10.421875), (6.53125, -10.421875)]),
    ('Q', &[(5.1875, -10.421875), (4.5, -9.34375)]),
    ('Q', &[(3.8125, -8.28125), (3.8125, -6.1875)]),
    ('Q', &[(3.8125, -4.09375), (4.5, -3.015625)]),
    ('Q', &[(5.1875, -1.953125), (6.53125, -1.953125)]),
    ('Q', &[(7.15625, -1.953125), (7.75, -2.21875)]),
    ('Q', &[(8.34375, -2.5), (8.96875, -3.078125)]),
    ('L', &[(8.96875, -0.359375)]),
    ('Z', &[]),
];

const GLYPH_I_RAW: &[(char, &[(f64, f64)])] = &[
    ('M', &[(1.421875, -10.234375)]),
    ('L', &[(1.421875, -12.390625)]),
    ('L', &[(8.8125, -12.390625)]),
    ('L', &[(8.8125, -10.234375)]),
    ('L', &[(6.34375, -10.234375)]),
    ('L', &[(6.34375, -2.15625)]),
    ('L', &[(8.8125, -2.15625)]),
    ('L', &[(8.8125, 0.0)]),
    ('L', &[(1.421875, 0.0)]),
    ('L', &[(1.421875, -2.15625)]),
    ('L', &[(3.890625, -2.15625)]),
    ('L', &[(3.890625, -10.234375)]),
    ('L', &[(1.421875, -10.234375)]),
    ('Z', &[]),
];

const GLYPH_E_RAW: &[(char, &[(f64, f64)])] = &[
    ('M', &[(9.109375, 0.0)]),
    ('L', &[(1.390625, 0.0)]),
    ('L', &[(1.390625, -12.390625)]),
    ('L', &[(9.109375, -12.390625)]),
    ('L', &[(9.109375, -10.234375)]),
    ('L', &[(3.84375, -10.234375)]),
    ('L', &[(3.84375, -7.5625)]),
    ('L', &[(8.609375, -7.5625)]),
    ('L', &[(8.609375, -5.40625)]),
    ('L', &[(3.84375, -5.40625)]),
    ('L', &[(3.84375, -2.15625)]),
    ('L', &[(9.109375, -2.15625)]),
    ('L', &[(9.109375, 0.0)]),
    ('Z', &[]),
];

const GLYPH_A_RAW: &[(char, &[(f64, f64)])] = &[
    ('M', &[(5.109375, -10.15625)]),
    ('L', &[(3.953125, -5.078125)]),
    ('L', &[(6.28125, -5.078125)]),
    ('L', &[(5.109375, -10.15625)]),
    ('Z', &[]),
    ('M', &[(3.625, -12.390625)]),
    ('L', &[(6.609375, -12.390625)]),
    ('L', &[(9.96875, 0.0)]),
    ('L', &[(7.515625, 0.0)]),
    ('L', &[(6.75, -3.0625)]),
    ('L', &[(3.46875, -3.0625)]),
    ('L', &[(2.71875, 0.0)]),
    ('L', &[(0.28125, 0.0)]),
    ('L', &[(3.625, -12.390625)]),
    ('Z', &[]),
];

#[derive(Clone)]
struct ClassMemberView {
    display: String,
    visibility: Option<String>,
    is_method: bool,
    is_static: bool,
    is_abstract: bool,
}

fn class_members(op: &Operation) -> Vec<ClassMemberView> {
    let Some(Attr::Array(items)) = op.attrs.get("member") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let Attr::Dict(dict) = item else { continue };
        let kind = dict_str(dict, "kind").unwrap_or("");
        if kind != "field" && kind != "method" {
            continue;
        }
        let display = dict_str(dict, "display")
            .map(str::to_string)
            .unwrap_or_else(|| dict_str(dict, "name").unwrap_or("").to_string());
        let visibility = dict_str(dict, "visibility").map(str::to_string);
        let flag = |key: &str| matches!(dict.get(key), Some(Attr::Bool(true)));
        out.push(ClassMemberView {
            display,
            visibility,
            is_method: kind == "method",
            is_static: flag("static"),
            is_abstract: flag("abstract"),
        });
    }
    out
}

fn class_member_lines(
    members: &[ClassMemberView],
    metrics: &MemoizedMetrics<DialectTextMetrics>,
) -> Vec<Vec<(String, f64)>> {
    members
        .iter()
        .map(|member| {
            let parts: Vec<&str> = member
                .display
                .split("\\n")
                .flat_map(|s| s.split('\u{E100}'))
                .flat_map(|s| s.split('\n'))
                .collect();
            let mut lines = Vec::with_capacity(parts.len());
            for (idx, part) in parts.iter().enumerate() {
                if idx == 0 {
                    lines.push(((*part).to_string(), 0.0));
                } else {
                    let trimmed = part.trim_start();
                    let leading = &part[..part.len() - trimmed.len()];
                    let indent = text_width(metrics, leading, "SansSerif", 14.0, false, false);
                    lines.push((trimmed.to_string(), indent));
                }
            }
            lines
        })
        .collect()
}

fn class_section_height(
    members: &[ClassMemberView],
    line_groups: &[Vec<(String, f64)>],
    row_h: f64,
) -> f64 {
    if members.is_empty() {
        return 8.0;
    }
    let total: usize = line_groups.iter().map(Vec::len).sum();
    8.0 + row_h + (total.saturating_sub(1) as f64) * row_h
}

fn class_members_width(
    members: &[ClassMemberView],
    line_groups: &[Vec<(String, f64)>],
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    font_size: f64,
) -> f64 {
    let mut max_w = 0.0f64;
    for (member, lines) in members.iter().zip(line_groups) {
        let base_left = if member.visibility.is_some() { 26.0 } else { 6.0 };
        for (idx, (line, indent)) in lines.iter().enumerate() {
            let w = text_width(
                metrics,
                line,
                "SansSerif",
                font_size,
                false,
                member.is_abstract,
            );
            let total = if idx == 0 {
                base_left + w
            } else {
                base_left + indent + w
            };
            max_w = max_w.max(total);
        }
    }
    max_w
}

fn class_emit_text(
    builder: &mut DrawBuilder,
    id: String,
    x: f64,
    y: f64,
    text: &str,
    size: f64,
    color: &str,
    bold: bool,
    italic: bool,
    underline: bool,
    text_length: f64,
) {
    let value = builder.text_styled_full(
        id,
        x,
        y,
        &[text.to_string()],
        "start",
        size,
        color,
        Some("sans-serif"),
        bold,
        italic,
        underline,
        None,
        None,
    );
    if value.is_some()
        && let Some(op) = builder.children.last_mut()
        && let Some(Attr::Dict(layout)) = op.attrs.get_mut("text_layout")
    {
        layout.insert("length_adjust".to_string(), Attr::str("spacing"));
        layout.insert("text_length".to_string(), Attr::float(text_length));
    }
}

fn class_text_width(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    text: &str,
    size: f64,
    bold: bool,
    italic: bool,
) -> f64 {
    text_width(metrics, text, "SansSerif", size, bold, italic)
}

fn class_split_name(name: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    let chars: Vec<char> = name.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() {
            match chars[i + 1] {
                'n' => {
                    lines.push(current);
                    current = String::new();
                    i += 2;
                    continue;
                }
                '\\' => {
                    current.push('\\');
                    i += 2;
                    continue;
                }
                _ => {}
            }
        }
        if matches!(chars[i], '\r' | '\n') || chars[i] == '\u{E100}' {
            lines.push(current);
            current = String::new();
            i += 1;
            continue;
        }
        current.push(chars[i]);
        i += 1;
    }
    lines.push(current);
    lines
}

fn class_draw_glyph(
    builder: &mut DrawBuilder,
    kind: &str,
    cx: f64,
    cy: f64,
) {
    let (raw, center) = match kind {
        "interface" => (GLYPH_I_RAW, GLYPH_I_CENTER),
        "enum" => (GLYPH_E_RAW, GLYPH_E_CENTER),
        "abstract" | "annotation" => (GLYPH_A_RAW, GLYPH_A_CENTER),
        _ => (GLYPH_C_RAW, GLYPH_C_CENTER),
    };
    let dx = cx - center.0 - 0.5;
    let dy = cy - center.1 - 0.5;
    let mut d = String::with_capacity(512);
    for (cmd, points) in raw {
        d.push(*cmd);
        for (i, (px, py)) in points.iter().enumerate() {
            if i > 0 {
                d.push(' ');
            }
            d.push_str(&format!("{},{}", fmt4(px + dx), fmt4(py + dy)));
        }
        d.push(' ');
    }
    let mut geometry = BTreeMap::new();
    geometry.insert("shape".to_string(), Attr::str("path"));
    geometry.insert("d".to_string(), Attr::str(d));
    builder.shape_geometry_styled(
        format!("class-glyph:{kind}"),
        geometry,
        PLANTUML_PROFILE_BLACK,
        "none",
        0.0,
        &[],
    );
}

fn class_polygon(
    builder: &mut DrawBuilder,
    id: String,
    points: &[(f64, f64)],
    fill: &str,
    stroke: &str,
    width: f64,
) {
    let mut geometry = BTreeMap::new();
    geometry.insert("shape".to_string(), Attr::str("polygon"));
    geometry.insert("points".to_string(), points_attr(points));
    builder.shape_geometry_styled(id, geometry, fill, stroke, width, &[]);
}

fn class_visibility_icon(
    builder: &mut DrawBuilder,
    id: String,
    visibility: &str,
    is_method: bool,
    x: f64,
    y: f64,
) {
    match visibility {
        "public" => {
            let fill = if is_method {
                PLANTUML_PROFILE_VIS_PUBLIC_FILL
            } else {
                "none"
            };
            builder.shape_typed_styled(
                format!("{id}:circle"),
                "ellipse",
                x + 2.0,
                y + 2.0,
                6.0,
                6.0,
                fill,
                PLANTUML_PROFILE_VIS_PUBLIC_STROKE,
                1.0,
                &[],
            );
        }
        "private" => {
            let fill = if is_method {
                PLANTUML_PROFILE_VIS_PRIVATE_FILL
            } else {
                "none"
            };
            builder.shape_typed_styled(
                format!("{id}:square"),
                "rect",
                x + 2.0,
                y + 2.0,
                6.0,
                6.0,
                fill,
                PLANTUML_PROFILE_VIS_PRIVATE_STROKE,
                1.0,
                &[],
            );
        }
        "protected" => {
            let fill = if is_method {
                PLANTUML_PROFILE_VIS_PROTECTED
            } else {
                "none"
            };
            let ox = x + 1.0;
            let points = [
                (ox + 4.0, y),
                (ox + 8.0, y + 4.0),
                (ox + 4.0, y + 8.0),
                (ox, y + 4.0),
            ];
            class_polygon(
                builder,
                format!("{id}:diamond"),
                &points,
                fill,
                PLANTUML_PROFILE_VIS_PROTECTED,
                1.0,
            );
        }
        "package" => {
            let fill = if is_method {
                PLANTUML_PROFILE_VIS_PACKAGE_FILL
            } else {
                "none"
            };
            let ox = x + 1.0;
            let points = [(ox + 4.0, y + 1.0), (ox, y + 7.0), (ox + 8.0, y + 7.0)];
            class_polygon(
                builder,
                format!("{id}:triangle"),
                &points,
                fill,
                PLANTUML_PROFILE_VIS_PACKAGE_STROKE,
                1.0,
            );
        }
        _ => {}
    }
}

fn class_skin_color(skin: &BTreeMap<String, String>, key: &str, fallback: &str) -> String {
    match skin.get(key) {
        Some(value) => resolve_plantuml_color_token(value, fallback),
        None => fallback.to_string(),
    }
}

fn class_skinparams(ops: &[&Operation]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for op in ops {
        if op.name != "diagram.document" {
            continue;
        }
        let Some(metadata) = op_dict(op, "metadata") else {
            continue;
        };
        let Some(Attr::Dict(skinparams)) = metadata.get("skinparams") else {
            continue;
        };
        for (key, value) in skinparams {
            if let Attr::Str(value) = value {
                out.insert(key.to_ascii_lowercase(), value.clone());
            }
        }
    }
    out
}

fn materialize_class_node(
    op: &Operation,
    ops: &[&Operation],
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    let skin = class_skinparams(ops);
    let body = op_dict(op, "body");
    let mut kind = body.and_then(|b| dict_str(b, "uml_kind")).unwrap_or("class");
    if matches!(kind, "entity" | "struct" | "exception" | "metaclass" | "protocol") {
        kind = "class";
    }
    if kind == "class" {
        let header = op_str(op, "label").unwrap_or("");
        if let Some(rest) = header.trim_start().strip_prefix("abstract") {
            if !rest.starts_with(|c: char| c.is_alphanumeric()) {
                kind = "abstract";
            }
        }
    }
    let label = op_str(op, "label").unwrap_or("");
    let members = class_members(op);
    let mut reference_fs = skin
        .get("classattributefontsize")
        .and_then(|v| v.parse::<f64>().ok());
    let class_fs_param = skin.get("classfontsize").and_then(|v| v.parse::<f64>().ok());
    if reference_fs.is_none() {
        reference_fs = class_fs_param;
    }
    let attr_font_size = reference_fs.unwrap_or(14.0);
    let class_font_size = reference_fs.unwrap_or(14.0);
    let row_h = metrics
        .inner()
        .measure_with_family("", "SansSerif", attr_font_size, false, false)
        .height;
    let field_row_h = class_fs_param
        .map(|sz| {
            metrics
                .inner()
                .measure_with_family("", "SansSerif", sz, false, false)
                .height
        })
        .unwrap_or(row_h);
    let _ = field_row_h;

    let name_display = label.replace("\\n", "\n");
    let name_lines = class_split_name(&name_display);
    let n_name_lines = name_lines.len().max(1);
    let italic_name = matches!(kind, "abstract" | "interface");
    let name_width = name_lines
        .iter()
        .map(|line| class_text_width(metrics, line, class_font_size, false, italic_name))
        .fold(0.0f64, f64::max);
    let name_ascent = font_ascent(
        metrics,
        "SansSerif",
        class_font_size,
        false,
        italic_name,
    );
    let name_metrics = metrics
        .inner()
        .measure_with_family("", "SansSerif", class_font_size, false, italic_name);
    let single_line_height = name_metrics.height;
    let name_block_height = n_name_lines as f64 * single_line_height;
    let name_block_width = name_width + 6.0;
    let stereo_label = body.and_then(|b| dict_str(b, "stereotype")).map(|s| {
        s.trim()
            .trim_start_matches("<<")
            .trim_end_matches(">>")
            .to_string()
    });
    let stereo_text = stereo_label
        .as_ref()
        .map(|s| format!("\u{00ab}{s}\u{00bb}"));
    let stereo_width = stereo_text
        .as_ref()
        .map(|s| class_text_width(metrics, s, 12.0, false, true))
        .unwrap_or(0.0);
    let stereo_block_width = if stereo_text.is_some() {
        stereo_width + 2.0
    } else {
        0.0
    };
    let stereo_height = if stereo_text.is_some() { 13.96875 } else { 0.0 };
    let header_height =
        32.0f64.max(stereo_height + name_block_height + 10.0);
    let entity_visibility = body
        .and_then(|b| dict_str(b, "visibility"))
        .map(str::to_string);
    let vis_icon_w = if entity_visibility.is_some() { 11.0 } else { 0.0 };
    let width_stereo_and_name = name_block_width.max(stereo_block_width);
    let header_width = 26.0 + vis_icon_w + width_stereo_and_name;

    let visible_fields: Vec<ClassMemberView> =
        members.iter().filter(|m| !m.is_method).cloned().collect();
    let visible_methods: Vec<ClassMemberView> =
        members.iter().filter(|m| m.is_method).cloned().collect();
    let field_lines = class_member_lines(&visible_fields, metrics);
    let method_lines = class_member_lines(&visible_methods, metrics);
    let body_width = class_members_width(&visible_fields, &field_lines, metrics, attr_font_size)
        .max(class_members_width(
            &visible_methods,
            &method_lines,
            metrics,
            attr_font_size,
        ));
    let field_section_h = class_section_height(&visible_fields, &field_lines, row_h);
    let method_section_h = class_section_height(&visible_methods, &method_lines, row_h);
    let width = header_width.max(body_width);
    let height = header_height + field_section_h + method_section_h;

    let x = 7.0f64;
    let y = 7.0f64;
    let rx = skin
        .get("roundcorner")
        .and_then(|v| v.parse::<f64>().ok())
        .map(|rc| rc / 2.0)
        .unwrap_or(2.5);
    let bg_value = skin
        .get("classbackgroundcolor")
        .cloned()
        .unwrap_or_else(|| PLANTUML_PROFILE_PANEL.to_string());
    let stroke = class_skin_color(&skin, "classbordercolor", PLANTUML_PROFILE_INK);
    let name_color = class_skin_color(&skin, "classfontcolor", PLANTUML_PROFILE_BLACK);
    let attr_color = class_skin_color(&skin, "classattributefontcolor", PLANTUML_PROFILE_BLACK);
    let gradient = bg_value.split_once('/').map(|(a, b)| {
        (
            resolve_plantuml_color_token(a, PLANTUML_PROFILE_PANEL),
            resolve_plantuml_color_token(b, PLANTUML_PROFILE_PANEL),
        )
    });
    if let Some((top, bottom)) = &gradient {
        let grad_map = |with_width: bool| {
            let mut map = BTreeMap::new();
            map.insert("kind".to_string(), Attr::str("linear"));
            map.insert("x1".to_string(), Attr::str("0%"));
            map.insert("y1".to_string(), Attr::str("0%"));
            map.insert("x2".to_string(), Attr::str("100%"));
            map.insert("y2".to_string(), Attr::str("100%"));
            map.insert(
                "stops".to_string(),
                Attr::Array(vec![
                    Attr::dict([
                        ("color", Attr::str(top.clone())),
                        ("offset", Attr::float(0.0)),
                    ]),
                    Attr::dict([
                        ("color", Attr::str(bottom.clone())),
                        ("offset", Attr::float(1.0)),
                    ]),
                ]),
            );
            if with_width {
                map.insert("width".to_string(), Attr::float(0.5));
            }
            Attr::Dict(map)
        };
        let mut add_rect = |id: &str,
                            y0: f64,
                            h0: f64,
                            rx0: f64,
                            fill: Option<Attr>,
                            stroke_attr: Option<Attr>| {
            rounded_rect(
                builder,
                id.to_string(),
                x,
                y0,
                width,
                h0,
                rx0,
                rx0,
                "none",
                &stroke,
                0.5,
            );
            if let Some(op) = builder.children.last_mut() {
                if let Some(fill) = fill {
                    op.attrs.insert("fill".to_string(), fill);
                }
                if let Some(stroke_attr) = stroke_attr {
                    op.attrs.insert("stroke".to_string(), stroke_attr);
                }
            }
        };
        add_rect(
            "class-body",
            y,
            height,
            rx,
            Some(grad_map(false)),
            None,
        );
        add_rect(
            "class-body-header",
            y,
            header_height,
            rx,
            Some(grad_map(false)),
            Some(grad_map(true)),
        );
        add_rect(
            "class-body-sep",
            y + header_height - rx,
            rx,
            0.0,
            Some(grad_map(false)),
            Some(grad_map(true)),
        );
        add_rect(
            "class-body-outline",
            y,
            height,
            rx,
            None,
            None,
        );
    } else {
        let fill = resolve_plantuml_color_token(&bg_value, PLANTUML_PROFILE_PANEL);
        rounded_rect(
            builder,
            "class-body".to_string(),
            x,
            y,
            width,
            height,
            rx,
            rx,
            &fill,
            &stroke,
            0.5,
        );
    }
    let supp_width =
        (width - 26.0 - vis_icon_w - width_stereo_and_name).max(0.0);
    let h2 = (26.0 / 4.0f64).min(supp_width * 0.1);
    let h1 = (supp_width - h2) / 2.0;
    let circle_color = match kind {
        "interface" => PLANTUML_PROFILE_INTERFACE_CIRCLE,
        "enum" => PLANTUML_PROFILE_ENUM_CIRCLE,
        "abstract" | "annotation" => PLANTUML_PROFILE_ABSTRACT_CIRCLE,
        _ => PLANTUML_PROFILE_CLASS_CIRCLE,
    };
    let circle_block_x = x + h1;
    let ecx = circle_block_x + 15.0;
    let ecy = y + header_height / 2.0;
    builder.shape_typed_styled(
        "class-circle".to_string(),
        "ellipse",
        ecx - 11.0,
        ecy - 11.0,
        22.0,
        22.0,
        circle_color,
        PLANTUML_PROFILE_INK,
        1.0,
        &[],
    );
    class_draw_glyph(builder, kind, ecx, ecy);

    let header_top_offset = (header_height - stereo_height - name_block_height) / 2.0;
    let name_block_x = x + 26.0 + vis_icon_w + (width_stereo_and_name - name_block_width) / 2.0 + h1 + h2;
    let name_inner_x = name_block_x + 3.0;
    if let Some(vis) = &entity_visibility {
        let icon_x = name_inner_x - 11.0;
        let merged_h = name_block_height.max(11.0);
        let merged_y = (header_height - stereo_height - merged_h) / 2.0;
        let icon_y = y + merged_y + (merged_h - 11.0) / 2.0;
        class_visibility_icon(builder, "class-header-vis".to_string(), vis, true, icon_x, icon_y);
    }
    if let Some(stereo) = &stereo_text {
        let stereo_x = x + 26.0 + vis_icon_w + (width_stereo_and_name - stereo_width) / 2.0 + h1 + h2;
        let stereo_y = y + header_top_offset + 11.138672;
        class_emit_text(
            builder,
            "class-stereo".to_string(),
            stereo_x,
            stereo_y,
            stereo,
            12.0,
            &name_color,
            false,
            true,
            false,
            stereo_width,
        );
    }
    let align = if n_name_lines > 1 { "center" } else { "start" };
    for (idx, line) in name_lines.iter().enumerate() {
        let display = if line.is_empty() {
            "\u{00a0}".to_string()
        } else {
            line.clone()
        };
        let line_y = y + header_top_offset + stereo_height + name_ascent + idx as f64 * single_line_height;
        let line_width = class_text_width(metrics, &display, class_font_size, false, italic_name);
        let line_x = if align == "center" {
            name_inner_x + (name_width - line_width) / 2.0
        } else {
            name_inner_x
        };
        class_emit_text(
            builder,
            format!("class-name:{idx}"),
            line_x,
            line_y,
            &display,
            class_font_size,
            &name_color,
            false,
            italic_name,
            false,
            line_width,
        );
    }

    let mut section_y = y + header_height;
    let draw_section = |builder: &mut DrawBuilder,
                        section_id: &str,
                        section_members: &[ClassMemberView],
                        line_groups: &[Vec<(String, f64)>],
                        section_y: f64| {
        line_geometry(
            builder,
            format!("class-sep:{section_id}"),
            x + 1.0,
            section_y,
            x + width - 1.0,
            section_y,
            &stroke,
            0.5,
        );
        let margin_top = 4.0;
        let attr_ascent = font_ascent(metrics, "SansSerif", attr_font_size, false, false);
        let text_y_offset = margin_top + attr_ascent;
        let icon_y_from_sep = margin_top + 2.0 + (row_h - 11.0) / 2.0;
        let mut visual_row = 0usize;
        for (member_idx, (member, lines)) in
            section_members.iter().zip(line_groups).enumerate()
        {
            let num_lines = lines.len().max(1);
            if let Some(visibility) = &member.visibility {
                let icon_y = section_y
                    + icon_y_from_sep
                    + visual_row as f64 * row_h
                    + (num_lines.saturating_sub(1) as f64) * row_h / 2.0;
                class_visibility_icon(
                    builder,
                    format!("class-member-vis:{section_id}:{member_idx}"),
                    visibility,
                    member.is_method,
                    x + 6.0,
                    icon_y,
                );
            }
            let base_text_x = x
                + if member.visibility.is_some() {
                    20.0
                } else {
                    6.0
                };
            for (line_idx, (line_text, indent)) in lines.iter().enumerate() {
                let text_y = section_y
                    + text_y_offset
                    + (visual_row + line_idx) as f64 * row_h;
                let text_x = if line_idx == 0 {
                    base_text_x
                } else {
                    base_text_x + indent
                };
                let tw = class_text_width(
                    metrics,
                    line_text,
                    attr_font_size,
                    false,
                    member.is_abstract,
                );
                class_emit_text(
                    builder,
                    format!("class-member:{section_id}:{member_idx}:{line_idx}"),
                    text_x,
                    text_y,
                    line_text,
                    attr_font_size,
                    &attr_color,
                    false,
                    member.is_abstract,
                    member.is_static,
                    tw,
                );
            }
            visual_row += num_lines;
        }
    };
    draw_section(builder, "field", &visible_fields, &field_lines, section_y);
    section_y += field_section_h;
    draw_section(builder, "method", &visible_methods, &method_lines, section_y);

    let canvas_w = (width + 21.0) as i32 as f64;
    let canvas_h = (height + 21.0) as i32 as f64;
    Some((canvas_w.max(10.0), canvas_h.max(10.0)))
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
    if nodes.len() == 2 && edge_count == 0 {
        let note_idx = nodes
            .iter()
            .position(|node| op_str(node, "element_kind") == Some("note"));
        if let Some(note_idx) = note_idx {
            let state_idx = 1 - note_idx;
            if op_str(nodes[state_idx], "element_kind") == Some("state") {
                return materialize_state_note_node(
                    nodes[state_idx],
                    nodes[note_idx],
                    metrics,
                    builder,
                );
            }
        }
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
    if matches!(
        uml_kind,
        "class" | "interface" | "enum" | "annotation" | "abstract" | "entity" | "struct"
            | "exception" | "metaclass" | "protocol"
    ) {
        return materialize_class_node(op, ops, metrics, builder);
    }
    let _ = materialize_rounded_node;
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frontends::common::DrawBuilder;
    use drawing_ir::text_metrics::MemoizedMetrics;

    fn state_op() -> Operation {
        Operation::new("diagram.node")
            .with_attr("label", Attr::str("module"))
            .with_attr("element_kind", Attr::str("state"))
            .with_attr("body", Attr::dict([("description", Attr::str(""))]))
    }

    fn note_op() -> Operation {
        Operation::new("diagram.node")
            .with_attr(
                "label",
                Attr::str("localparam MAX_VAL 10\nparameter COUNT_WIDTH 4"),
            )
            .with_attr("element_kind", Attr::str("note"))
    }

    #[test]
    fn state_note_materializer_matches_reference_canvas_and_offsets() {
        let metrics = MemoizedMetrics::new(DialectProfile::PlantUml.metrics());
        let state = state_op();
        let note = note_op();
        let mut builder = DrawBuilder::new(1);
        let canvas =
            materialize_state_note_node(&state, &note, &metrics, &mut builder).expect("canvas");
        assert_eq!(canvas, (325.0, 63.0));
        let body = builder
            .children
            .iter()
            .find(|op| op.attrs.get("id") == Some(&Attr::str("state-note-body")))
            .expect("note body path");
        let Some(Attr::Str(d)) = body.attrs.get("geometry").and_then(|g| match g {
            Attr::Dict(map) => map.get("d"),
            _ => None,
        }) else {
            panic!("note body path geometry");
        };
        assert!(d.contains("M 114.45 11.87"), "d={d}");
        assert!(d.contains("318.02128") && d.contains("52.135625"), "d={d}");
    }
}
