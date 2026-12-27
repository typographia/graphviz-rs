//! Mermaid chart materializers (T-153/T-155 migration slice).
//!
//! Chart geometry moved out of `ir_lowering`; palette values live in
//! `dialect::style::mermaid_chart_colors`, so this module contains no color
//! literals of its own.

use crate::dialect::emit::ContentLayout;
use crate::dialect::style::mermaid_chart_colors as colors;
use crate::dialect_profile::{mermaid_browser_line_height, mermaid_browser_text_width};
use crate::frontends::common::DrawBuilder;
use drawing_ir::path::PathSegment;
use drawing_ir::{Attr, Operation};
use std::collections::BTreeMap;

fn attr_str_opt<'a>(op: &'a Operation, key: &str) -> Option<&'a str> {
    match op.attrs.get(key) {
        Some(Attr::Str(value)) => Some(value.as_str()),
        _ => None,
    }
}

fn attr_dict<'a>(op: &'a Operation, key: &str) -> Option<&'a BTreeMap<String, Attr>> {
    match op.attrs.get(key) {
        Some(Attr::Dict(map)) => Some(map),
        _ => None,
    }
}

fn attr_dict_from<'a>(
    map: &'a BTreeMap<String, Attr>,
    key: &str,
) -> Option<&'a BTreeMap<String, Attr>> {
    match map.get(key) {
        Some(Attr::Dict(inner)) => Some(inner),
        _ => None,
    }
}

fn attr_str_opt_from<'a>(map: &'a BTreeMap<String, Attr>, key: &str) -> Option<&'a str> {
    match map.get(key) {
        Some(Attr::Str(value)) => Some(value.as_str()),
        _ => None,
    }
}

fn mermaid_attr_f64(map: &BTreeMap<String, Attr>, key: &str) -> Option<f64> {
    match map.get(key) {
        Some(Attr::Float(v)) if v.is_finite() => Some(*v),
        Some(Attr::Int(v)) => Some(*v as f64),
        _ => None,
    }
}

fn mermaid_attr_bool(map: &BTreeMap<String, Attr>, key: &str) -> Option<bool> {
    match map.get(key) {
        Some(Attr::Bool(v)) => Some(*v),
        _ => None,
    }
}

fn mermaid_attr_array<'a>(map: &'a BTreeMap<String, Attr>, key: &str) -> Option<&'a [Attr]> {
    match map.get(key) {
        Some(Attr::Array(items)) => Some(items.as_slice()),
        _ => None,
    }
}

fn mermaid_number_list(attr: &Attr) -> Vec<f64> {
    match attr {
        Attr::Array(items) => items
            .iter()
            .filter_map(|item| match item {
                Attr::Float(v) if v.is_finite() => Some(*v),
                Attr::Int(v) => Some(*v as f64),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn mermaid_string_list(attr: &Attr) -> Vec<String> {
    match attr {
        Attr::Array(items) => items
            .iter()
            .filter_map(|item| match item {
                Attr::Str(value) => Some(value.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn mermaid_emit_line(
    builder: &mut DrawBuilder,
    id: String,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    stroke: &str,
    width: f64,
) {
    let segments = [
        PathSegment::new('M', vec![x1, y1]),
        PathSegment::new('L', vec![x2, y2]),
    ];
    let _ = builder.path_styled(id, &segments, stroke, width, &[]);
}

fn mermaid_emit_path(
    builder: &mut DrawBuilder,
    id: String,
    segments: &[PathSegment],
    stroke: &str,
    width: f64,
) {
    let _ = builder.path_styled(id, segments, stroke, width, &[]);
}

fn mermaid_emit_rect(
    builder: &mut DrawBuilder,
    id: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    fill: &str,
    stroke: &str,
    stroke_width: f64,
) {
    let _ = builder.shape_typed_styled(
        id,
        "rect",
        x,
        y,
        width,
        height,
        fill,
        stroke,
        stroke_width,
        &[],
    );
}

fn mermaid_emit_circle(
    builder: &mut DrawBuilder,
    id: String,
    cx: f64,
    cy: f64,
    radius: f64,
    fill: &str,
    stroke: &str,
    stroke_width: f64,
) {
    let _ = builder.shape_typed_styled(
        id,
        "circle",
        cx - radius,
        cy - radius,
        radius * 2.0,
        radius * 2.0,
        fill,
        stroke,
        stroke_width,
        &[],
    );
}

fn mermaid_emit_text(
    builder: &mut DrawBuilder,
    id: String,
    x: f64,
    y: f64,
    text: &str,
    anchor: &str,
    size: f64,
    color: &str,
) {
    if text.is_empty() {
        return;
    }
    let _ = builder.text_styled(
        id,
        x,
        y,
        &[text.to_string()],
        anchor,
        size,
        color,
        Some("trebuchet ms"),
        false,
    );
}

fn mermaid_emit_round_rect(
    builder: &mut DrawBuilder,
    id: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    fill: &str,
    stroke: &str,
    stroke_width: f64,
    radius: f64,
) {
    let mut geometry = BTreeMap::new();
    geometry.insert("shape".to_string(), Attr::str("rect"));
    geometry.insert("x".to_string(), Attr::float(x));
    geometry.insert("y".to_string(), Attr::float(y));
    geometry.insert("width".to_string(), Attr::float(width));
    geometry.insert("height".to_string(), Attr::float(height));
    geometry.insert("rx".to_string(), Attr::float(radius));
    geometry.insert("ry".to_string(), Attr::float(radius));
    builder.shape_geometry_styled(id, geometry, fill, stroke, stroke_width, &[]);
}

fn mermaid_emit_filled_path(
    builder: &mut DrawBuilder,
    id: String,
    segments: &[PathSegment],
    fill: &str,
    stroke: &str,
    stroke_width: f64,
) {
    let mut op = Operation::new("draw.path")
        .with_attr("id", Attr::str(id))
        .with_attr("d", drawing_ir::path::encode(segments))
        .with_attr(
            "fill",
            Attr::dict([("kind", Attr::str("solid")), ("color", Attr::str(fill))]),
        );
    let mut stroke_map = BTreeMap::new();
    stroke_map.insert("color".to_string(), Attr::str(stroke));
    stroke_map.insert("width".to_string(), Attr::float(stroke_width));
    op = op.with_attr("stroke", Attr::Dict(stroke_map));
    builder.push(op, "draw.path");
}

fn mermaid_emit_line_opacity(
    builder: &mut DrawBuilder,
    id: String,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    stroke: &str,
    width: f64,
    opacity: f64,
) {
    let segments = [
        PathSegment::new('M', vec![x1, y1]),
        PathSegment::new('L', vec![x2, y2]),
    ];
    let mut stroke_map = BTreeMap::new();
    stroke_map.insert("color".to_string(), Attr::str(stroke));
    stroke_map.insert("width".to_string(), Attr::float(width));
    stroke_map.insert("opacity".to_string(), Attr::float(opacity));
    let mut op = Operation::new("draw.path")
        .with_attr("id", Attr::str(id))
        .with_attr("d", drawing_ir::path::encode(&segments))
        .with_attr("stroke", Attr::Dict(stroke_map));
    op.span = None;
    builder.push(op, "draw.path");
}

fn mermaid_emit_dashed_line(
    builder: &mut DrawBuilder,
    id: String,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    stroke: &str,
    width: f64,
    dash: &str,
) {
    let segments = [
        PathSegment::new('M', vec![x1, y1]),
        PathSegment::new('L', vec![x2, y2]),
    ];
    let _ = builder.path_styled(id, &segments, stroke, width, &[("dash", dash)]);
}

fn mermaid_emit_marker_line(
    builder: &mut DrawBuilder,
    id: String,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    stroke: &str,
    width: f64,
) {
    let segments = [
        PathSegment::new('M', vec![x1, y1]),
        PathSegment::new('L', vec![x2, y2]),
    ];
    let _ = builder.path_styled_marked(
        id,
        &segments,
        stroke,
        width,
        &[],
        Some(mermaid_arrow_marker_end()),
    );
}

fn mermaid_arrow_marker_end() -> Attr {
    let marker = Attr::dict([
        ("width", Attr::float(6.0)),
        ("height", Attr::float(4.0)),
        ("ref_x", Attr::float(5.0)),
        ("ref_y", Attr::float(2.0)),
        ("orient", Attr::str("auto")),
        ("marker_units", Attr::str("strokeWidth")),
        ("shape", Attr::str("polygon")),
        (
            "points",
            Attr::Array(vec![
                Attr::float(0.0),
                Attr::float(0.0),
                Attr::float(0.0),
                Attr::float(4.0),
                Attr::float(6.0),
                Attr::float(2.0),
            ]),
        ),
        ("fill", Attr::str(colors::C0)),
    ]);
    Attr::dict([("end", marker)])
}

fn mermaid_journey_chart(op: &Operation, builder: &mut DrawBuilder) -> Option<ContentLayout> {
    let chart = attr_dict(op, "chart")?;
    let title = attr_str_opt(op, "title").unwrap_or("").to_string();
    let sections = mermaid_attr_array(chart, "sections")?;
    let mut section_defs: Vec<(String, Vec<(String, f64, Vec<String>)>)> = Vec::new();
    for section in sections {
        let Attr::Dict(map) = section else { continue };
        let name = attr_str_opt_from(map, "name")?.to_string();
        let mut tasks = Vec::new();
        if let Some(items) = mermaid_attr_array(map, "tasks") {
            for item in items {
                let Attr::Dict(tm) = item else { continue };
                let label = attr_str_opt_from(tm, "label").unwrap_or("").to_string();
                let score = mermaid_attr_f64(tm, "score").unwrap_or(0.0);
                let actors =
                    mermaid_string_list(tm.get("actors").unwrap_or(&Attr::Array(Vec::new())));
                tasks.push((label, score, actors));
            }
        }
        section_defs.push((name, tasks));
    }
    if section_defs.is_empty() {
        return None;
    }
    let fill_types = [
        colors::C1,
        colors::C2,
        colors::C3,
        colors::C4,
        colors::C5,
        colors::C6,
        colors::C7,
        colors::C8,
    ];
    let actor_colours = [
        colors::C9,
        colors::C10,
        colors::C11,
        colors::C12,
        colors::C13,
        colors::C14,
    ];
    let left_margin_cfg = 150.0f64;
    let task_width = 150.0f64;
    let task_height = 50.0f64;
    let task_margin = 50.0f64;
    let diagram_margin_x = 50.0f64;
    let diagram_margin_y = 10.0f64;
    let mut actor_names: Vec<String> = Vec::new();
    for (_, tasks) in &section_defs {
        for (_, _, actors) in tasks {
            for actor in actors {
                if !actor_names.iter().any(|a| a == actor) {
                    actor_names.push(actor.clone());
                }
            }
        }
    }
    actor_names.sort();
    let actor_index =
        |name: &str| -> usize { actor_names.iter().position(|a| a == name).unwrap_or(0) };
    let mut max_label_width = 0.0f64;
    for actor in &actor_names {
        let line_width = crate::dialect_profile::mermaid_browser_layout_text_width(actor, 16.0);
        if line_width > max_label_width && line_width > left_margin_cfg - line_width {
            max_label_width = line_width;
        }
    }
    let left_margin = left_margin_cfg + max_label_width;
    let section_v_height = task_height * 2.0 + diagram_margin_y;
    let task_pos = section_v_height;
    let total_tasks: usize = section_defs.iter().map(|(_, tasks)| tasks.len()).sum();
    let last_stopx = if total_tasks > 0 {
        let last = total_tasks - 1;
        left_margin + last as f64 * (task_margin + task_width) + diagram_margin_x + task_margin
    } else {
        left_margin
    };
    let width = left_margin + last_stopx.max(left_margin) + 2.0 * diagram_margin_x;
    let max_y = if total_tasks > 0 {
        (actor_names.len() as f64 * 50.0).max(450.0)
    } else {
        actor_names.len() as f64 * 50.0
    };
    let height = max_y + 2.0 * diagram_margin_y;
    let extra_title = if title.is_empty() { 0.0 } else { 70.0 };
    let viewbox_height = height + extra_title;
    let height_attr = height + extra_title + 25.0;
    let orig_view_y = -25.0f64;
    let auto_offset_y = (height_attr - viewbox_height) / 2.0;
    let adjusted_view_y = orig_view_y + auto_offset_y;
    mermaid_emit_rect(
        builder,
        "journey-background".to_string(),
        0.0,
        orig_view_y,
        width,
        viewbox_height,
        colors::C15,
        "none",
        0.0,
    );
    let mut task_index = 0usize;
    for (section_number, (section_name, tasks)) in section_defs.iter().enumerate() {
        if tasks.is_empty() {
            continue;
        }
        let num = section_number % 8;
        let fill = fill_types[num];
        let start_index = task_index;
        let section_x =
            start_index as f64 * task_margin + start_index as f64 * task_width + left_margin;
        let section_width =
            task_width * tasks.len() as f64 + diagram_margin_x * (tasks.len() as f64 - 1.0);
        mermaid_emit_round_rect(
            builder,
            format!("journey-section-{section_number}"),
            section_x,
            50.0,
            section_width,
            task_height,
            fill,
            colors::C16,
            1.0,
            3.0,
        );
        let _ = builder.text_styled(
            format!("journey-section-label-{section_number}"),
            section_x + section_width / 2.0,
            50.0 + task_height / 2.0 + 5.0,
            std::slice::from_ref(&section_name),
            "middle",
            14.0,
            colors::C15,
            Some("Open Sans"),
            false,
        );
        for (local_index, (task_label, score, actors)) in tasks.iter().enumerate() {
            let i = start_index + local_index;
            let x = i as f64 * task_margin + i as f64 * task_width + left_margin;
            let y = task_pos;
            let center = x + task_width / 2.0;
            let max_height = 450.0f64;
            mermaid_emit_dashed_line(
                builder,
                format!("journey-task-line-{task_index}"),
                center,
                y,
                center,
                max_height,
                colors::C0,
                1.0,
                "4 2",
            );
            let face_cy = 300.0 + (5.0 - score) * 30.0;
            mermaid_emit_circle(
                builder,
                format!("journey-face-{task_index}"),
                center,
                face_cy,
                15.0,
                colors::C17,
                colors::C18,
                2.0,
            );
            mermaid_emit_circle(
                builder,
                format!("journey-eye-left-{task_index}"),
                center - 5.0,
                face_cy - 5.0,
                1.5,
                colors::C16,
                colors::C16,
                2.0,
            );
            mermaid_emit_circle(
                builder,
                format!("journey-eye-right-{task_index}"),
                center + 5.0,
                face_cy - 5.0,
                1.5,
                colors::C16,
                colors::C16,
                2.0,
            );
            if *score > 3.0 {
                let cy = face_cy + 2.0;
                let outer = 7.5f64;
                let inner = 6.818;
                let segments = [
                    PathSegment::new('M', vec![center + outer, cy]),
                    PathSegment::new('A', vec![outer, outer, 0.0, 1.0, 1.0, center - outer, cy]),
                    PathSegment::new('L', vec![center - inner, cy]),
                    PathSegment::new('A', vec![inner, inner, 0.0, 1.0, 0.0, center + inner, cy]),
                    PathSegment::new('Z', vec![]),
                ];
                mermaid_emit_filled_path(
                    builder,
                    format!("journey-mouth-{task_index}"),
                    &segments,
                    colors::C0,
                    colors::C16,
                    1.0,
                );
            } else if *score < 3.0 {
                let cy = face_cy + 7.0;
                let outer = 7.5f64;
                let inner = 6.818;
                let segments = [
                    PathSegment::new('M', vec![center - outer, cy]),
                    PathSegment::new('A', vec![outer, outer, 0.0, 1.0, 1.0, center + outer, cy]),
                    PathSegment::new('L', vec![center + inner, cy]),
                    PathSegment::new('A', vec![inner, inner, 0.0, 1.0, 0.0, center - inner, cy]),
                    PathSegment::new('Z', vec![]),
                ];
                mermaid_emit_filled_path(
                    builder,
                    format!("journey-mouth-{task_index}"),
                    &segments,
                    colors::C0,
                    colors::C16,
                    1.0,
                );
            } else {
                mermaid_emit_line(
                    builder,
                    format!("journey-mouth-{task_index}"),
                    center - 5.0,
                    face_cy + 7.0,
                    center + 5.0,
                    face_cy + 7.0,
                    colors::C16,
                    1.0,
                );
            }
            mermaid_emit_round_rect(
                builder,
                format!("journey-task-{task_index}"),
                x,
                y,
                task_width,
                task_height,
                fill,
                colors::C16,
                1.0,
                3.0,
            );
            let mut x_pos = x + 14.0;
            for actor in actors {
                let idx = actor_index(actor);
                mermaid_emit_circle(
                    builder,
                    format!("journey-task-actor-{task_index}-{idx}"),
                    x_pos,
                    y,
                    7.0,
                    actor_colours[idx % actor_colours.len()],
                    colors::C19,
                    1.0,
                );
                x_pos += 10.0;
            }
            let _ = builder.text_styled(
                format!("journey-task-label-{task_index}"),
                x + task_width / 2.0,
                y + task_height / 2.0 + 5.0,
                std::slice::from_ref(&task_label),
                "middle",
                14.0,
                colors::C19,
                Some("Open Sans"),
                false,
            );
            task_index += 1;
        }
    }
    for (idx, actor) in actor_names.iter().enumerate() {
        let cy = 60.0 + idx as f64 * 20.0;
        mermaid_emit_circle(
            builder,
            format!("journey-actor-{idx}"),
            20.0,
            cy,
            7.0,
            actor_colours[idx % actor_colours.len()],
            colors::C19,
            1.0,
        );
        let _ = builder.text_styled(
            format!("journey-actor-label-{idx}"),
            40.0,
            cy + 7.0,
            std::slice::from_ref(&actor),
            "start",
            16.0,
            colors::C16,
            Some("Open Sans"),
            false,
        );
    }
    mermaid_emit_marker_line(
        builder,
        "journey-activity-line".to_string(),
        left_margin,
        task_height * 4.0,
        width - left_margin - 4.0,
        task_height * 4.0,
        colors::C0,
        4.0,
    );
    if !title.is_empty() {
        let _ = builder.text_styled(
            "journey-title".to_string(),
            left_margin,
            25.0,
            std::slice::from_ref(&title),
            "start",
            16.0,
            colors::C0,
            Some("trebuchet ms"),
            true,
        );
    }
    Some(ContentLayout {
        width,
        height: height_attr,
        exact_canvas: Some((width, height_attr)),
        view_box: Some((0.0, adjusted_view_y, width, viewbox_height)),
        suppress_background: true,
    })
}

fn mermaid_wrap_timeline_lines(text: &str, width: f64) -> Vec<String> {
    let mut tokens: Vec<String> = Vec::new();
    let mut current = String::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i].is_whitespace() {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
            let mut space = String::new();
            while i < chars.len() && chars[i].is_whitespace() {
                space.push(chars[i]);
                i += 1;
            }
            tokens.push(space);
        } else if chars[i] == '<' && text[i..].starts_with("<br>") {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
            tokens.push("<br>".to_string());
            i += 4;
        } else {
            current.push(chars[i]);
            i += 1;
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    let mut lines: Vec<String> = Vec::new();
    let mut line: Vec<String> = Vec::new();
    let mut line_open = false;
    for token in &tokens {
        line.push(token.clone());
        let candidate = line.join(" ").trim().to_string();
        let measured = candidate.split_whitespace().collect::<Vec<_>>().join(" ");
        let over =
            crate::dialect_profile::mermaid_browser_layout_text_width(&measured, 16.0) > width;
        if over || token == "<br>" {
            line.pop();
            let prev = line.join(" ").trim().to_string();
            if !prev.is_empty() || line_open {
                lines.push(prev);
            }
            line_open = true;
            if token == "<br>" {
                line = vec![String::new()];
            } else {
                line = vec![token.clone()];
            }
        }
    }
    let last = line.join(" ").trim().to_string();
    if !last.is_empty() || lines.is_empty() {
        lines.push(last);
    }
    lines
}

fn mermaid_timeline_node_height(lines: &[String]) -> f64 {
    let count = lines.len().max(1) as f64;
    let raw = 17.015625 + (count - 1.0) * 17.6;
    (raw as f32) as f64
}

fn mermaid_hsl_rgb_bytes(hue: f64, sat: f64, light: f64) -> String {
    let c = (1.0 - (2.0 * light - 1.0).abs()) * sat;
    let hp = hue / 60.0;
    let x = c * (1.0 - ((hp % 2.0) - 1.0).abs());
    let (r, g, b) = if hp < 1.0 {
        (c, x, 0.0)
    } else if hp < 2.0 {
        (x, c, 0.0)
    } else if hp < 3.0 {
        (0.0, c, x)
    } else if hp < 4.0 {
        (0.0, x, c)
    } else if hp < 5.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    let m = light - c / 2.0;
    let byte = |v: f64| -> u8 { ((v + m).clamp(0.0, 1.0) * 255.0 + 0.5 + 1e-9).floor() as u8 };
    format!("#{:02X}{:02X}{:02X}", byte(r), byte(g), byte(b))
}

#[derive(Clone)]
enum TimelineItem {
    Node {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        section_index: usize,
        event: bool,
        lines: Vec<String>,
    },
    Connector {
        x: f64,
        y1: f64,
        y2: f64,
    },
    Activity {
        x1: f64,
        x2: f64,
        y: f64,
    },
}

fn mermaid_timeline_chart(op: &Operation, builder: &mut DrawBuilder) -> Option<ContentLayout> {
    let chart = attr_dict(op, "chart")?;
    let title = attr_str_opt(op, "title").unwrap_or("").to_string();
    let sections: Vec<String> = mermaid_attr_array(chart, "sections")
        .map(|items| {
            items
                .iter()
                .filter_map(|a| match a {
                    Attr::Str(s) => Some(s.clone()),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    let mut tasks: Vec<(String, Vec<String>, Option<String>)> = Vec::new();
    if let Some(periods) = mermaid_attr_array(chart, "periods") {
        for item in periods {
            let Attr::Dict(map) = item else { continue };
            let period = attr_str_opt_from(map, "period").unwrap_or("").to_string();
            let events = map
                .get("events")
                .map(mermaid_string_list)
                .unwrap_or_default();
            let section = attr_str_opt_from(map, "section").map(str::to_string);
            tasks.push((period, events, section));
        }
    }
    if tasks.is_empty() {
        return None;
    }
    let has_sections = !sections.is_empty();
    let left_margin = 150.0f64;
    let font_size = 16.0f64;
    let padding = 20.0f64;
    let line_half = font_size * 1.1 * 0.5;
    let wrap_width_node = 150.0f64;
    let virtual_height = |text: &str, width: f64| -> (Vec<String>, f64, f64) {
        let lines = mermaid_wrap_timeline_lines(text, width);
        let bbox_h = mermaid_timeline_node_height(&lines);
        let virt = bbox_h + line_half + padding;
        (lines, bbox_h, virt)
    };
    let mut max_section_height = 0.0f64;
    for section in &sections {
        let (_, _, virt) = virtual_height(section, wrap_width_node);
        max_section_height = max_section_height.max(virt + 20.0);
    }
    let mut max_task_height = 0.0f64;
    let mut max_event_line_length = 0.0f64;
    for (period, events, _) in &tasks {
        let (_, _, virt) = virtual_height(period, wrap_width_node);
        max_task_height = max_task_height.max(virt + 20.0);
        let mut temp = 0.0f64;
        for event in events {
            let (_, _, evirt) = virtual_height(event, wrap_width_node);
            temp += evirt;
        }
        if !events.is_empty() {
            temp += (events.len() as f64 - 1.0) * 10.0;
        }
        max_event_line_length = max_event_line_length.max(temp);
    }
    let make_node = |width_before: f64, max_height: f64, descr: &str| -> (f64, f64, Vec<String>) {
        let lines = mermaid_wrap_timeline_lines(descr, width_before);
        let bbox_h = mermaid_timeline_node_height(&lines);
        let height = (bbox_h + line_half + padding).max(max_height);
        (width_before + 2.0 * padding, height, lines)
    };
    let mut items: Vec<TimelineItem> = Vec::new();
    let mut initial_nodes: Vec<(f64, f64, f64, f64)> = Vec::new();
    let mut connector_lines: Vec<(f64, f64, f64)> = Vec::new();
    let draw_tasks = |task_list: &[(String, Vec<String>, Option<String>)],
                      master_x_start: f64,
                      master_y_start: f64,
                      section_color_start: usize,
                      is_without_sections: bool,
                      items: &mut Vec<TimelineItem>,
                      initial_nodes: &mut Vec<(f64, f64, f64, f64)>,
                      connector_lines: &mut Vec<(f64, f64, f64)>| {
        let mut master_x = master_x_start;
        let master_y = master_y_start;
        let mut section_color = section_color_start;
        let mut max_task_h = max_task_height;
        for (period, events, _) in task_list {
            let idx = section_color % 12;
            let (w, h, lines) = make_node(wrap_width_node, max_task_h, period);
            items.push(TimelineItem::Node {
                x: master_x,
                y: master_y,
                width: w,
                height: h,
                section_index: idx,
                event: false,
                lines,
            });
            initial_nodes.push((master_x, master_y, w, h));
            max_task_h = max_task_h.max(h);
            if !events.is_empty() {
                let line_x = master_x + 190.0 / 2.0;
                let y1 = master_y + max_task_h;
                let y2 = master_y + max_task_h + 100.0 + max_event_line_length + 100.0;
                items.push(TimelineItem::Connector { x: line_x, y1, y2 });
                connector_lines.push((line_x, y1, y2));
                let mut event_y = master_y + 200.0;
                for event in events {
                    let (ew, eh, els) = make_node(wrap_width_node, 50.0, event);
                    items.push(TimelineItem::Node {
                        x: master_x,
                        y: event_y,
                        width: ew,
                        height: eh,
                        section_index: idx,
                        event: true,
                        lines: els,
                    });
                    initial_nodes.push((master_x, event_y, ew, eh));
                    event_y += 10.0 + eh;
                }
            }
            master_x += 200.0;
            if is_without_sections {
                section_color += 1;
            }
        }
        let _ = master_y;
    };
    if has_sections {
        let mut master_x = 50.0 + left_margin;
        let section_begin_y = 50.0f64;
        let mut master_y = section_begin_y;
        let mut section_number = 0usize;
        for section in &sections {
            let section_tasks: Vec<usize> = tasks
                .iter()
                .enumerate()
                .filter(|(_, (_, _, sec))| sec.as_deref() == Some(section.as_str()))
                .map(|(i, _)| i)
                .collect();
            let task_count = section_tasks.len().max(1) as f64;
            let width_before = 200.0 * task_count - 50.0;
            let idx = section_number % 12;
            let (w, h, lines) = make_node(width_before, max_section_height, section);
            items.push(TimelineItem::Node {
                x: master_x,
                y: section_begin_y,
                width: w,
                height: h,
                section_index: idx,
                event: false,
                lines,
            });
            initial_nodes.push((master_x, section_begin_y, w, h));
            master_y += max_section_height + 50.0;
            if !section_tasks.is_empty() {
                let section_color = section_number;
                let mut local_tasks: Vec<(String, Vec<String>, Option<String>)> = Vec::new();
                for idx in &section_tasks {
                    local_tasks.push(tasks[*idx].clone());
                }
                draw_tasks(
                    &local_tasks,
                    master_x,
                    master_y,
                    section_color,
                    false,
                    &mut items,
                    &mut initial_nodes,
                    &mut connector_lines,
                );
            }
            master_x += 200.0 * task_count;
            master_y = section_begin_y;
            section_number += 1;
        }
    } else {
        draw_tasks(
            &tasks,
            50.0 + left_margin,
            50.0,
            0,
            true,
            &mut items,
            &mut initial_nodes,
            &mut connector_lines,
        );
    }
    let mut initial_min_x = f64::INFINITY;
    let mut initial_max_x = f64::NEG_INFINITY;
    let mut initial_min_y = f64::INFINITY;
    let mut initial_max_y = f64::NEG_INFINITY;
    for (x, y, w, h) in &initial_nodes {
        initial_min_x = initial_min_x.min(*x);
        initial_max_x = initial_max_x.max(x + w);
        initial_min_y = initial_min_y.min(*y);
        initial_max_y = initial_max_y.max(y + h);
    }
    for (x, y1, y2) in &connector_lines {
        initial_min_x = initial_min_x.min(*x);
        initial_max_x = initial_max_x.max(*x);
        initial_min_y = initial_min_y.min(*y1);
        initial_max_y = initial_max_y.max(*y2);
    }
    if !initial_min_x.is_finite() {
        return None;
    }
    let box_width = initial_max_x - initial_min_x;
    let title_x = if title.is_empty() {
        initial_min_x
    } else {
        box_width / 2.0 - left_margin
    };
    let depth_y = if has_sections {
        max_section_height + max_task_height + 150.0
    } else {
        max_task_height + 100.0
    };
    let activity_x1 = left_margin;
    let activity_x2 = box_width + 3.0 * left_margin;
    items.push(TimelineItem::Activity {
        x1: activity_x1,
        x2: activity_x2,
        y: depth_y,
    });
    let mut min_x = initial_min_x.min(activity_x1).min(activity_x2);
    let max_x = initial_max_x.max(activity_x1).max(activity_x2);
    let mut min_y = initial_min_y.min(depth_y);
    let mut max_y = initial_max_y.max(depth_y);
    if !title.is_empty() {
        min_x = min_x.min(title_x);
        min_y = min_y.min(-11.0);
        max_y = max_y.max(27.0);
    }
    let f32_val = |v: f64| -> f64 { (v as f32) as f64 };
    let min_x = f32_val(min_x);
    let max_x = f32_val(max_x);
    let min_y = f32_val(min_y);
    let max_y = f32_val(max_y);
    let width = max_x - min_x + 100.0;
    let height = max_y - min_y + 100.0;
    let ox = 50.0 - min_x;
    let oy = 50.0 - min_y;
    let fill_hues = [
        (240.0, 76.2745098039),
        (60.0, 73.5294117647),
        (80.0, 76.2745098039),
        (270.0, 76.2745098039),
        (300.0, 76.2745098039),
        (330.0, 76.2745098039),
        (0.0, 76.2745098039),
        (30.0, 76.2745098039),
        (90.0, 76.2745098039),
        (150.0, 76.2745098039),
        (180.0, 76.2745098039),
        (210.0, 76.2745098039),
    ];
    let line_hues = [
        (60.0, 86.2745098039),
        (240.0, 83.5294117647),
        (260.0, 86.2745098039),
        (90.0, 86.2745098039),
        (120.0, 86.2745098039),
        (150.0, 86.2745098039),
        (180.0, 86.2745098039),
        (210.0, 86.2745098039),
        (270.0, 86.2745098039),
        (330.0, 86.2745098039),
        (0.0, 86.2745098039),
        (30.0, 86.2745098039),
    ];
    let mut node_count = 0usize;
    for (item_index, item) in items.iter().enumerate() {
        match item {
            TimelineItem::Node {
                x,
                y,
                width: nw,
                height: nh,
                section_index,
                event,
                lines,
            } => {
                let fill = mermaid_hsl_rgb_bytes(
                    fill_hues[*section_index].0,
                    1.0,
                    fill_hues[*section_index].1 / 100.0,
                );
                let stroke_line = mermaid_hsl_rgb_bytes(
                    line_hues[*section_index].0,
                    1.0,
                    line_hues[*section_index].1 / 100.0,
                );
                let group_start = builder.children.len();
                let ax = x + ox;
                let ay = y + oy;
                let rd = 5.0f64;
                let r = 5.0f64;
                let segs = [
                    PathSegment::new('M', vec![ax, ay + nh - rd]),
                    PathSegment::new('L', vec![ax, ay + r]),
                    PathSegment::new('Q', vec![ax, ay, ax + r, ay]),
                    PathSegment::new('L', vec![ax + nw - r, ay]),
                    PathSegment::new('Q', vec![ax + nw, ay, ax + nw, ay + r]),
                    PathSegment::new('L', vec![ax + nw, ay + nh]),
                    PathSegment::new('L', vec![ax, ay + nh]),
                    PathSegment::new('Z', vec![]),
                ];
                mermaid_emit_filled_path(
                    builder,
                    format!("timeline-node-{node_count}"),
                    &segs,
                    &fill,
                    "none",
                    0.0,
                );
                mermaid_emit_line(
                    builder,
                    format!("timeline-node-line-{node_count}"),
                    ax,
                    ay + nh,
                    ax + nw,
                    ay + nh,
                    &stroke_line,
                    3.0,
                );
                if let Some(first) = lines.first() {
                    let _ = builder.text_styled(
                        format!("timeline-label-{node_count}"),
                        ax + nw / 2.0,
                        ay + padding / 2.0,
                        std::slice::from_ref(&first),
                        "middle",
                        16.0,
                        if *event { colors::C19 } else { colors::C0 },
                        Some("trebuchet ms"),
                        false,
                    );
                }
                if *event {
                    let children: Vec<Operation> = builder.children.drain(group_start..).collect();
                    let mut group = Operation::new("draw.group")
                        .with_attr(
                            "id",
                            Attr::str(format!("timeline-event-group-{node_count}")),
                        )
                        .with_attr("effect", Attr::dict([("brightness", Attr::float(1.2))]))
                        .with_region(children);
                    group.span = None;
                    builder.push(group, "draw.group");
                }
                node_count += 1;
            }
            TimelineItem::Connector { x, y1, y2 } => {
                let _ = builder.path_styled_marked(
                    format!("timeline-connector-{item_index}"),
                    &[
                        PathSegment::new('M', vec![x + ox, y1 + oy]),
                        PathSegment::new('L', vec![x + ox, y2 + oy]),
                    ],
                    colors::C19,
                    2.0,
                    &[("dash", "5,5")],
                    Some(mermaid_arrow_marker_end()),
                );
            }
            TimelineItem::Activity { x1, x2, y } => {
                let _ = builder.path_styled_marked(
                    "timeline-activity-line".to_string(),
                    &[
                        PathSegment::new('M', vec![x1 + ox, y + oy]),
                        PathSegment::new('L', vec![x2 + ox, y + oy]),
                    ],
                    colors::C19,
                    4.0,
                    &[],
                    Some(mermaid_arrow_marker_end()),
                );
            }
        }
    }
    if !title.is_empty() {
        let _ = builder.text_styled(
            "timeline-title".to_string(),
            title_x + ox,
            20.0 + oy,
            std::slice::from_ref(&title),
            "start",
            38.0,
            colors::C0,
            Some("trebuchet ms"),
            true,
        );
    }
    Some(ContentLayout {
        width,
        height,
        exact_canvas: Some((width, height)),
        view_box: None,
        suppress_background: false,
    })
}

fn gantt_days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = m + if m > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn gantt_civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn gantt_weekday_sun0(days: i64) -> i64 {
    (days + 4).rem_euclid(7)
}

fn gantt_timestamp(days: i64) -> i64 {
    let (y, _, _) = gantt_civil_from_days(days);
    let offset_hours = if y >= 2007 {
        let mar1 = gantt_days_from_civil(y, 3, 1);
        let first_sun = mar1 + (7 - gantt_weekday_sun0(mar1)) % 7;
        let dst_start = first_sun + 7;
        let nov1 = gantt_days_from_civil(y, 11, 1);
        let first_sun_nov = nov1 + (7 - gantt_weekday_sun0(nov1)) % 7;
        if days > dst_start && days <= first_sun_nov {
            4
        } else {
            5
        }
    } else {
        5
    };
    days * 86400 + offset_hours * 3600
}

fn gantt_parse_date_token(token: &str) -> Option<i64> {
    let token = token.trim();
    let mut parts = token.split('-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let d: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    Some(gantt_days_from_civil(y, m, d))
}

fn gantt_duration_days(token: &str) -> Option<i64> {
    let token = token.trim();
    if token.is_empty() {
        return None;
    }
    let mut idx = 0usize;
    let bytes = token.as_bytes();
    let mut dot = false;
    while idx < bytes.len() {
        let b = bytes[idx];
        if b.is_ascii_digit() {
            idx += 1;
        } else if b == b'.' && !dot {
            dot = true;
            idx += 1;
        } else {
            break;
        }
    }
    if idx == 0 || idx >= token.len() {
        return None;
    }
    let value: f64 = token[..idx].parse().ok()?;
    let unit = &token[idx..];
    let factor = match unit {
        "d" => 1.0,
        "w" => 7.0,
        "M" => 30.0,
        "y" => 365.0,
        "h" => 1.0 / 24.0,
        "m" => 1.0 / 1440.0,
        "s" => 1.0 / 86400.0,
        "ms" => 1.0 / 86400000.0,
        _ => return None,
    };
    Some((value * factor).round() as i64)
}

fn gantt_is_invalid_day(days: i64, excludes: &[String], includes: &[String]) -> bool {
    if includes.contains(&String::new()) {
        return false;
    }
    if excludes.iter().any(|e| e == "weekends") {
        let weekday = gantt_weekday_sun0(days);
        let iso = if weekday == 0 { 7 } else { weekday };
        if iso == 6 || iso == 7 {
            return true;
        }
    }
    let names = [
        "sunday",
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
    ];
    let weekday = gantt_weekday_sun0(days) as usize;
    if excludes.iter().any(|e| e == names[weekday]) {
        return true;
    }
    let (y, m, d) = gantt_civil_from_days(days);
    let ds = format!("{:04}-{:02}-{:02}", y, m, d);
    if includes.iter().any(|i| i == &ds) {
        return false;
    }
    excludes.iter().any(|e| e == &ds)
}

fn gantt_time_ticks(start_days: i64, end_days: i64) -> Vec<i64> {
    let start_ms = gantt_timestamp(start_days) as f64 * 1000.0;
    let end_ms = gantt_timestamp(end_days) as f64 * 1000.0;
    let span = (end_ms - start_ms).abs();
    let target = span / 10.0;
    let steps: [(u8, i64, f64); 6] = [
        (0, 1, 86400000.0),
        (0, 2, 2.0 * 86400000.0),
        (1, 1, 7.0 * 86400000.0),
        (2, 1, 30.0 * 86400000.0),
        (2, 3, 90.0 * 86400000.0),
        (3, 1, 365.0 * 86400000.0),
    ];
    let mut i = steps.len();
    for (idx, (_, _, step)) in steps.iter().enumerate() {
        if *step > target {
            i = idx;
            break;
        }
    }
    let chosen = if i == steps.len() {
        steps.len() - 1
    } else if i == 0 {
        0
    } else {
        let prev = steps[i - 1].2;
        let next = steps[i].2;
        if target / prev < next / target {
            i - 1
        } else {
            i
        }
    };
    let (kind, step, _) = steps[chosen];
    let mut ticks: Vec<i64> = Vec::new();
    match kind {
        0 => {
            let (_, _, sd) = gantt_civil_from_days(start_days);
            let mut day = start_days;
            while day <= end_days {
                let (_, _, dm) = gantt_civil_from_days(day);
                let _ = sd;
                if step <= 1 || (dm - 1) % step == 0 {
                    ticks.push(day);
                }
                day += 1;
            }
        }
        1 => {
            let offset = (7 - gantt_weekday_sun0(start_days)) % 7;
            let mut day = start_days + offset;
            while day <= end_days {
                ticks.push(day);
                day += 7 * step;
            }
        }
        2 => {
            let (y, m, _) = gantt_civil_from_days(start_days);
            let mut yy = y;
            let mut mm = m;
            if mm > 1 {
                mm = 1;
            }
            let mut day = gantt_days_from_civil(yy, mm, 1);
            while day < start_days {
                if mm == 12 {
                    yy += 1;
                    mm = 1;
                } else {
                    mm += 1;
                }
                day = gantt_days_from_civil(yy, mm, 1);
            }
            while day <= end_days {
                ticks.push(day);
                let mut add_months = step;
                while add_months > 0 {
                    if mm == 12 {
                        yy += 1;
                        mm = 1;
                    } else {
                        mm += 1;
                    }
                    add_months -= 1;
                }
                day = gantt_days_from_civil(yy, mm, 1);
            }
        }
        _ => {
            let (y, _, _) = gantt_civil_from_days(start_days);
            let mut yy = y + 1;
            let mut day = gantt_days_from_civil(yy, 1, 1);
            while day < start_days {
                yy += 1;
                day = gantt_days_from_civil(yy, 1, 1);
            }
            while day <= end_days {
                ticks.push(day);
                yy += step;
                day = gantt_days_from_civil(yy, 1, 1);
            }
        }
    }
    ticks
}

fn mermaid_gantt_chart(op: &Operation, builder: &mut DrawBuilder) -> Option<ContentLayout> {
    let chart = attr_dict(op, "chart")?;
    let sections = mermaid_attr_array(chart, "series")?;
    let excludes: Vec<String> = match chart.get("excludes") {
        Some(Attr::Str(s)) => s
            .to_ascii_lowercase()
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    };
    let includes: Vec<String> = match chart.get("includes") {
        Some(Attr::Str(s)) => s
            .to_ascii_lowercase()
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    };
    let inclusive = matches!(chart.get("inclusiveEndDates"), Some(Attr::Bool(true)));
    let mut raw: Vec<String> = Vec::new();
    let mut raw_sections: Vec<usize> = Vec::new();
    let mut raw_ids: Vec<Option<String>> = Vec::new();
    let mut section_names: Vec<String> = Vec::new();
    let mut raw_status: Vec<(bool, bool, bool, bool)> = Vec::new();
    let mut raw_timing: Vec<Vec<String>> = Vec::new();
    for section in sections {
        let Attr::Dict(smap) = section else { continue };
        let sname = attr_str_opt_from(smap, "name").unwrap_or("").to_string();
        let tasks = mermaid_attr_array(smap, "tasks").unwrap_or(&[]);
        if tasks.is_empty() {
            continue;
        }
        if !section_names.iter().any(|s| s == &sname) {
            section_names.push(sname.clone());
        }
        let sec_idx = section_names.iter().position(|s| s == &sname).unwrap_or(0);
        for task in tasks {
            let Attr::Dict(tm) = task else { continue };
            let status = mermaid_string_list(tm.get("status").unwrap_or(&Attr::Array(Vec::new())));
            let milestone = mermaid_attr_bool(tm, "milestone").unwrap_or(false)
                || status.iter().any(|s| s == "milestone");
            let active = status.iter().any(|s| s == "active");
            let done = status.iter().any(|s| s == "done");
            let crit = status.iter().any(|s| s == "crit");
            let id = attr_str_opt_from(tm, "id").map(str::to_string);
            let timing = tm
                .get("timing")
                .map(mermaid_string_list)
                .unwrap_or_default();
            raw.push(attr_str_opt_from(tm, "label").unwrap_or("").to_string());
            raw_sections.push(sec_idx);
            raw_ids.push(id);
            raw_status.push((active, done, crit, milestone));
            raw_timing.push(timing);
        }
    }
    if raw.is_empty() {
        return None;
    }
    let mut auto_id = 0usize;
    let mut ids: Vec<String> = Vec::new();
    for id in &raw_ids {
        if let Some(id) = id {
            ids.push(id.clone());
        } else {
            auto_id += 1;
            ids.push(format!("task{}", auto_id));
        }
    }
    #[derive(Clone)]
    struct GT {
        label: String,
        section_idx: usize,
        order: usize,
        id: String,
        active: bool,
        done: bool,
        crit: bool,
        milestone: bool,
        start: Option<i64>,
        end: Option<i64>,
        render_end: Option<i64>,
        manual_end: bool,
    }
    let mut tasks: Vec<GT> = (0..raw.len())
        .map(|i| GT {
            label: raw[i].clone(),
            section_idx: raw_sections[i],
            order: i,
            id: ids[i].clone(),
            active: raw_status[i].0,
            done: raw_status[i].1,
            crit: raw_status[i].2,
            milestone: raw_status[i].3,
            start: None,
            end: None,
            render_end: None,
            manual_end: false,
        })
        .collect();
    let mut processed = vec![false; tasks.len()];
    for _ in 0..100 {
        let mut changed = false;
        for i in 0..tasks.len() {
            if processed[i] {
                continue;
            }
            let timing = &raw_timing[i];
            let end_data: String;
            let computed_start: Option<i64>;
            if timing.len() == 1 {
                let Some(prev_end) = tasks[i - 1].end else {
                    continue;
                };
                computed_start = Some(prev_end);
                end_data = timing[0].clone();
            } else if timing.len() >= 2 {
                end_data = timing[1].clone();
                let tok = timing[0].trim();
                if let Some(rest) = tok.strip_prefix("after ") {
                    let mut latest: Option<i64> = None;
                    let mut all_found = true;
                    for rid in rest.split_whitespace() {
                        if let Some(pos) = tasks.iter().position(|t| t.id == rid) {
                            if let Some(end) = tasks[pos].end {
                                latest = Some(latest.map_or(end, |v| v.max(end)));
                            } else {
                                all_found = false;
                                break;
                            }
                        }
                    }
                    if !all_found {
                        continue;
                    }
                    computed_start = latest;
                    if computed_start.is_none() {
                        continue;
                    }
                } else if let Some(d) = gantt_parse_date_token(tok) {
                    computed_start = Some(d);
                } else {
                    continue;
                }
            } else {
                continue;
            }
            let end_data = end_data.trim();
            let end = if let Some(d) = gantt_parse_date_token(end_data) {
                tasks[i].manual_end = true;
                Some(d + if inclusive { 1 } else { 0 })
            } else {
                match computed_start.and_then(|s| gantt_duration_days(end_data).map(|d| s + d)) {
                    Some(e) => Some(e),
                    None => continue,
                }
            };
            let Some(start_day) = computed_start else {
                continue;
            };
            let Some(mut end_day) = end else { continue };
            let mut render_end = None;
            if !excludes.is_empty() && !tasks[i].manual_end {
                let mut cur = start_day + 1;
                let mut invalid = false;
                while cur <= end_day {
                    if !invalid {
                        render_end = Some(end_day);
                    }
                    invalid = gantt_is_invalid_day(cur, &excludes, &includes);
                    if invalid {
                        end_day += 1;
                    }
                    cur += 1;
                }
            }
            tasks[i].start = Some(start_day);
            tasks[i].end = Some(end_day);
            tasks[i].render_end = render_end;
            processed[i] = true;
            changed = true;
        }
        if !changed || processed.iter().all(|p| *p) {
            break;
        }
    }
    if tasks.iter().any(|t| t.start.is_none() || t.end.is_none()) {
        return None;
    }
    let min_start = tasks.iter().map(|t| t.start.unwrap()).min().unwrap();
    let max_end = tasks.iter().map(|t| t.end.unwrap()).max().unwrap();
    let min_ts = gantt_timestamp(min_start) as f64;
    let max_ts = gantt_timestamp(max_end) as f64;
    let span = max_ts - min_ts;
    let scale_raw = |day: i64| -> f64 {
        if span.abs() < f64::EPSILON {
            0.0
        } else {
            (gantt_timestamp(day) as f64 - min_ts) / span * 634.0
        }
    };
    let scale = |day: i64| -> i64 { (scale_raw(day)).round() as i64 };
    let w = 784.0f64;
    let h = 100.0 + 24.0 * tasks.len() as f64;
    let sorted: Vec<GT> = {
        let mut v = tasks.clone();
        v.sort_by(|a, b| {
            let ta = gantt_timestamp(a.start.unwrap());
            let tb = gantt_timestamp(b.start.unwrap());
            ta.cmp(&tb)
        });
        v
    };
    if !excludes.is_empty() || !includes.is_empty() {
        let mut ranges: Vec<(i64, i64)> = Vec::new();
        let mut range: Option<(i64, i64)> = None;
        let mut day = min_start;
        while day <= max_end {
            if gantt_is_invalid_day(day, &excludes, &includes) {
                if let Some(r) = &mut range {
                    r.1 = day;
                } else {
                    range = Some((day, day));
                }
            } else if let Some(r) = range.take() {
                ranges.push(r);
            }
            day += 1;
        }
        if let Some(r) = range {
            ranges.push(r);
        }
        for (idx, (s, e)) in ranges.iter().enumerate() {
            let x = 75.0 + scale(*s) as f64;
            let width = (scale(e + 1) - scale(*s)) as f64;
            let height = h - 50.0 - 35.0;
            let mut geom = BTreeMap::new();
            geom.insert("shape".to_string(), Attr::str("rect"));
            geom.insert("x".to_string(), Attr::float(x));
            geom.insert("y".to_string(), Attr::float(35.0));
            geom.insert("width".to_string(), Attr::float(width));
            geom.insert("height".to_string(), Attr::float(height));
            builder.shape_geometry_styled(
                format!("gantt-exclude-{idx}"),
                geom,
                colors::C20,
                "none",
                0.0,
                &[],
            );
        }
    }
    let ticks = gantt_time_ticks(min_start, max_end);
    for (idx, tick) in ticks.iter().enumerate() {
        let x = 75.0 + scale(*tick) as f64 + 0.5;
        mermaid_emit_line_opacity(
            builder,
            format!("gantt-tick-{idx}"),
            x,
            h - 50.0,
            x,
            35.0,
            colors::C19,
            1.0,
            0.8,
        );
    }
    let section_fill = |idx: usize| -> &'static str {
        match idx % 4 {
            0 => colors::C21,
            1 => colors::C15,
            2 => colors::C22,
            _ => colors::C15,
        }
    };
    for task in &sorted {
        let color = section_fill(task.section_idx);
        let y = task.order as f64 * 24.0 + 48.0;
        let mut geom = BTreeMap::new();
        geom.insert("shape".to_string(), Attr::str("rect"));
        geom.insert("x".to_string(), Attr::float(0.0));
        geom.insert("y".to_string(), Attr::float(y));
        geom.insert("width".to_string(), Attr::float(w - 37.5));
        geom.insert("height".to_string(), Attr::float(24.0));
        let fill = Attr::dict([("kind", Attr::str("solid")), ("color", Attr::str(color))]);
        let start = builder.children.len();
        let mut op = Operation::new("draw.shape")
            .with_attr("id", Attr::str(format!("gantt-section-{}", task.order)))
            .with_attr("geometry", Attr::Dict(geom))
            .with_attr("fill", fill)
            .with_attr(
                "stroke",
                Attr::dict([("color", Attr::str("none")), ("width", Attr::float(0.0))]),
            );
        op.span = None;
        builder.push(op, "draw.shape");
        let children: Vec<Operation> = builder.children.drain(start..).collect();
        let mut group = Operation::new("draw.group")
            .with_attr(
                "id",
                Attr::str(format!("gantt-section-group-{}", task.order)),
            )
            .with_attr("opacity", Attr::float(0.2))
            .with_region(children);
        group.span = None;
        builder.push(group, "draw.group");
    }
    for task in &sorted {
        let start = task.start.unwrap();
        let end_scaled = task.render_end.unwrap_or(task.end.unwrap());
        let x = if task.milestone {
            scale(start) as f64 + 75.0 + 0.5 * (scale(task.end.unwrap()) - scale(start)) as f64
                - 10.0
        } else {
            scale(start) as f64 + 75.0
        };
        let width = if task.milestone {
            20.0
        } else {
            (scale(end_scaled) - scale(start)) as f64
        };
        let y = task.order as f64 * 24.0 + 50.0;
        let (fill, stroke) = if task.active && task.crit {
            (colors::C23, colors::C24)
        } else if task.active {
            (colors::C23, colors::C25)
        } else if task.done && task.crit {
            (colors::C26, colors::C24)
        } else if task.done {
            (colors::C26, colors::C27)
        } else if task.crit {
            (colors::C28, colors::C24)
        } else {
            (colors::C29, colors::C25)
        };
        let mut geom = BTreeMap::new();
        geom.insert("shape".to_string(), Attr::str("rect"));
        geom.insert("x".to_string(), Attr::float(x));
        geom.insert("y".to_string(), Attr::float(y));
        geom.insert("width".to_string(), Attr::float(width));
        geom.insert("height".to_string(), Attr::float(20.0));
        geom.insert("rx".to_string(), Attr::float(3.0));
        geom.insert("ry".to_string(), Attr::float(3.0));
        builder.shape_geometry_styled(
            format!("gantt-task-{}", task.id),
            geom,
            fill,
            stroke,
            2.0,
            &[],
        );
        let _ = task.label;
    }
    Some(ContentLayout {
        width: w,
        height: h,
        exact_canvas: Some((w, h)),
        view_box: None,
        suppress_background: false,
    })
}

const MERMAID_GIT_PALETTE: [(f64, f64); 8] = [
    (240.0, 46.2745098039),
    (60.0, 43.5294117647),
    (80.0, 46.2745098039),
    (210.0, 46.2745098039),
    (180.0, 46.2745098039),
    (150.0, 46.2745098039),
    (300.0, 46.2745098039),
    (0.0, 46.2745098039),
];

fn mermaid_git_color(index: usize) -> String {
    let (hue, light) = MERMAID_GIT_PALETTE[index % MERMAID_GIT_PALETTE.len()];
    mermaid_hsl_rgb_bytes(hue, 1.0, light / 100.0)
}

fn mermaid_git_find_lane_depth(lanes: &mut Vec<f64>, y1: f64, y2: f64, depth: u32) -> f64 {
    let candidate = y1 + (y1 - y2).abs() / 2.0;
    if depth > 5 {
        return candidate;
    }
    let free = lanes.iter().all(|lane| (lane - candidate).abs() >= 10.0);
    if free {
        lanes.push(candidate);
        return candidate;
    }
    let diff = (y1 - y2).abs();
    mermaid_git_find_lane_depth(lanes, y1, y2 - diff / 5.0, depth + 1)
}

fn mermaid_git_find_lane(lanes: &mut Vec<f64>, y1: f64, y2: f64) -> f64 {
    mermaid_git_find_lane_depth(lanes, y1, y2, 0)
}

fn mermaid_git_path_m(segments: &mut Vec<PathSegment>, x: f64, y: f64) {
    segments.push(PathSegment::new('M', vec![x, y]));
}

fn mermaid_git_path_l(segments: &mut Vec<PathSegment>, x: f64, y: f64) {
    segments.push(PathSegment::new('L', vec![x, y]));
}

fn mermaid_git_path_a(segments: &mut Vec<PathSegment>, radius: f64, sweep: f64, x: f64, y: f64) {
    segments.push(PathSegment::new(
        'A',
        vec![radius, radius, 0.0, 0.0, sweep, x, y],
    ));
}

fn mermaid_git_translate(tx: f64, ty: f64) -> Attr {
    Attr::dict([(
        "translate",
        Attr::Array(vec![Attr::float(tx), Attr::float(ty)]),
    )])
}

fn mermaid_git_translate_rotate(tx: f64, ty: f64, cx: f64, cy: f64) -> Attr {
    let mut map = BTreeMap::new();
    map.insert(
        "translate".to_string(),
        Attr::Array(vec![Attr::float(tx), Attr::float(ty)]),
    );
    map.insert("rotate".to_string(), Attr::float(-45.0));
    map.insert("cx".to_string(), Attr::float(cx));
    map.insert("cy".to_string(), Attr::float(cy));
    Attr::Dict(map)
}

fn mermaid_git_attach_transform(builder: &mut DrawBuilder, transform: Attr) {
    if let Some(op) = builder.children.last_mut() {
        op.attrs.insert("transform".to_string(), transform);
    }
}

fn mermaid_git_emit_polygon(
    builder: &mut DrawBuilder,
    id: String,
    points: &[(f64, f64)],
    fill: &str,
    stroke: &str,
    stroke_width: f64,
) {
    let mut geometry = BTreeMap::new();
    geometry.insert("shape".to_string(), Attr::str("polygon"));
    geometry.insert(
        "points".to_string(),
        Attr::Array(
            points
                .iter()
                .map(|(x, y)| Attr::Array(vec![Attr::float(*x), Attr::float(*y)]))
                .collect(),
        ),
    );
    builder.shape_geometry_styled(id, geometry, fill, stroke, stroke_width, &[]);
}

struct MermaidGitCommit {
    id: String,
    kind: String,
    symbol: String,
    custom_id: bool,
    branch_index: usize,
    parents: Vec<usize>,
    tags: Vec<String>,
}

fn mermaid_gitgraph_chart(op: &Operation, builder: &mut DrawBuilder) -> Option<ContentLayout> {
    let chart = attr_dict(op, "chart")?;
    let branch_attrs = mermaid_attr_array(chart, "branches")?;
    let branch_names: Vec<String> = branch_attrs
        .iter()
        .filter_map(|item| match item {
            Attr::Str(name) => Some(name.clone()),
            _ => None,
        })
        .collect();
    if branch_names.is_empty() {
        return None;
    }
    let branch_index: BTreeMap<String, usize> = branch_names
        .iter()
        .enumerate()
        .map(|(index, name)| (name.clone(), index))
        .collect();
    let commit_attrs = mermaid_attr_array(chart, "commits")?;
    let mut commits: Vec<MermaidGitCommit> = Vec::new();
    for item in commit_attrs {
        let map = match item {
            Attr::Dict(map) => map,
            _ => continue,
        };
        let id = attr_str_opt_from(map, "id")?.to_string();
        let kind = attr_str_opt_from(map, "type")
            .unwrap_or("NORMAL")
            .to_ascii_uppercase();
        let custom_type =
            attr_str_opt_from(map, "custom_type").map(|value| value.to_ascii_uppercase());
        let symbol = custom_type.unwrap_or_else(|| kind.clone());
        let custom_id = mermaid_attr_bool(map, "custom_id").unwrap_or(false);
        let branch = attr_str_opt_from(map, "branch")?.to_string();
        let branch_index = *branch_index.get(&branch)?;
        let parents: Vec<usize> = match map.get("parents") {
            Some(Attr::Array(items)) => items
                .iter()
                .filter_map(|value| match value {
                    Attr::Int(index) if *index >= 0 => Some(*index as usize),
                    Attr::Float(index) if *index >= 0.0 => Some(*index as usize),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        let tags: Vec<String> = match map.get("tags") {
            Some(Attr::Array(items)) => items
                .iter()
                .filter_map(|value| match value {
                    Attr::Str(text) => Some(text.clone()),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        commits.push(MermaidGitCommit {
            id,
            kind,
            symbol,
            custom_id,
            branch_index,
            parents,
            tags,
        });
    }
    let branch_count = branch_names.len();
    let commit_count = commits.len();
    let max_pos = 50.0 * commit_count as f64;
    let branch_widths: Vec<f64> = branch_names
        .iter()
        .map(|name| mermaid_browser_text_width(name, 16.0))
        .collect();
    let commit_x: Vec<f64> = (0..commit_count)
        .map(|index| 10.0 + 50.0 * index as f64)
        .collect();
    let commit_y: Vec<f64> = commits
        .iter()
        .map(|commit| 90.0 * commit.branch_index as f64)
        .collect();

    let mut arrows: Vec<(Vec<PathSegment>, usize)> = Vec::new();
    let mut lanes: Vec<f64> = (0..branch_count).map(|index| 90.0 * index as f64).collect();
    for (child_index, child) in commits.iter().enumerate() {
        for &parent_index in &child.parents {
            if parent_index >= commit_count {
                continue;
            }
            let parent = &commits[parent_index];
            let p1x = commit_x[parent_index];
            let p1y = commit_y[parent_index];
            let p2x = commit_x[child_index];
            let p2y = commit_y[child_index];
            let parent0_matches = child.parents.first().copied() == Some(parent_index);
            let merge_second = child.kind == "MERGE" && !parent0_matches;
            let mut color_index = child.branch_index;
            if merge_second {
                color_index = parent.branch_index;
            }
            let commit_b_is_furthest = p1y < p2y;
            let branch_to_get_curve = if commit_b_is_furthest {
                child.branch_index
            } else {
                parent.branch_index
            };
            let reroute = commits.iter().enumerate().any(|(index, commit)| {
                index > parent_index
                    && index < child_index
                    && commit.branch_index == branch_to_get_curve
            });
            let mut segments = Vec::new();
            if reroute {
                let radius = 10.0f64;
                let offset = 10.0f64;
                let line_y = if p1y < p2y {
                    mermaid_git_find_lane(&mut lanes, p1y, p2y)
                } else {
                    mermaid_git_find_lane(&mut lanes, p2y, p1y)
                };
                let line_x = if p1x < p2x {
                    mermaid_git_find_lane(&mut lanes, p1x, p2x)
                } else {
                    mermaid_git_find_lane(&mut lanes, p2x, p1x)
                };
                let _ = line_x;
                if p1y < p2y {
                    if merge_second {
                        mermaid_git_path_m(&mut segments, p1x, p1y);
                        mermaid_git_path_l(&mut segments, p2x - radius, p1y);
                        mermaid_git_path_a(&mut segments, radius, 1.0, p2x, line_y + offset);
                        mermaid_git_path_l(&mut segments, p2x, p2y);
                    } else {
                        mermaid_git_path_m(&mut segments, p1x, p1y);
                        mermaid_git_path_l(&mut segments, p1x, line_y - radius);
                        mermaid_git_path_a(&mut segments, radius, 0.0, p1x + offset, line_y);
                        mermaid_git_path_l(&mut segments, p2x - radius, line_y);
                        mermaid_git_path_a(&mut segments, radius, 1.0, p2x, line_y + offset);
                        mermaid_git_path_l(&mut segments, p2x, p2y);
                    }
                } else {
                    color_index = parent.branch_index;
                    if merge_second {
                        mermaid_git_path_m(&mut segments, p1x, p1y);
                        mermaid_git_path_l(&mut segments, p2x - radius, p1y);
                        mermaid_git_path_a(&mut segments, radius, 0.0, p2x, line_y - offset);
                        mermaid_git_path_l(&mut segments, p2x, p2y);
                    } else {
                        mermaid_git_path_m(&mut segments, p1x, p1y);
                        mermaid_git_path_l(&mut segments, p1x, line_y + radius);
                        mermaid_git_path_a(&mut segments, radius, 1.0, p1x + offset, line_y);
                        mermaid_git_path_l(&mut segments, p2x - radius, line_y);
                        mermaid_git_path_a(&mut segments, radius, 0.0, p2x, line_y - offset);
                        mermaid_git_path_l(&mut segments, p2x, p2y);
                    }
                }
            } else {
                let radius = 20.0f64;
                let offset = 20.0f64;
                if p1y < p2y {
                    if merge_second {
                        mermaid_git_path_m(&mut segments, p1x, p1y);
                        mermaid_git_path_l(&mut segments, p2x - radius, p1y);
                        mermaid_git_path_a(&mut segments, radius, 1.0, p2x, p1y + offset);
                        mermaid_git_path_l(&mut segments, p2x, p2y);
                    } else {
                        mermaid_git_path_m(&mut segments, p1x, p1y);
                        mermaid_git_path_l(&mut segments, p1x, p2y - radius);
                        mermaid_git_path_a(&mut segments, radius, 0.0, p1x + offset, p2y);
                        mermaid_git_path_l(&mut segments, p2x, p2y);
                    }
                } else if p1y > p2y {
                    if merge_second {
                        mermaid_git_path_m(&mut segments, p1x, p1y);
                        mermaid_git_path_l(&mut segments, p2x - radius, p1y);
                        mermaid_git_path_a(&mut segments, radius, 0.0, p2x, p1y - offset);
                        mermaid_git_path_l(&mut segments, p2x, p2y);
                    } else {
                        mermaid_git_path_m(&mut segments, p1x, p1y);
                        mermaid_git_path_l(&mut segments, p1x, p2y + radius);
                        mermaid_git_path_a(&mut segments, radius, 1.0, p1x + offset, p2y);
                        mermaid_git_path_l(&mut segments, p2x, p2y);
                    }
                } else {
                    mermaid_git_path_m(&mut segments, p1x, p1y);
                    mermaid_git_path_l(&mut segments, p2x, p2y);
                }
            }
            arrows.push((segments, color_index));
        }
    }

    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut expand = |x0: f64, y0: f64, x1: f64, y1: f64| {
        min_x = min_x.min(x0).min(x1);
        min_y = min_y.min(y0).min(y1);
        max_x = max_x.max(x0).max(x1);
        max_y = max_y.max(y0).max(y1);
    };
    for (index, width) in branch_widths.iter().enumerate() {
        let pos = 90.0 * index as f64;
        expand(0.0, pos, max_pos, pos);
        let local_x = -*width - 4.0 - 30.0;
        let local_y = -17.0 / 2.0 + 8.0;
        let rect_w = *width + 18.0;
        let rect_h = 17.0 + 4.0;
        let tx = -19.0;
        let ty = pos - 17.0 / 2.0;
        expand(
            local_x + tx,
            local_y + ty,
            local_x + tx + rect_w,
            local_y + ty + rect_h,
        );
    }
    for (index, commit) in commits.iter().enumerate() {
        let x = commit_x[index];
        let y = commit_y[index];
        let radius = if commit.kind == "MERGE" { 9.0 } else { 10.0 };
        expand(x - radius, y - radius, x + radius, y + radius);
        let show_label = commit.kind != "CHERRY_PICK"
            && ((commit.custom_id && commit.kind == "MERGE") || commit.kind != "MERGE");
        if show_label {
            let width = mermaid_browser_text_width(&commit.id, 10.0);
            let r_x = -7.5 - ((width + 10.0) / 25.0) * 9.5;
            let r_y = 10.0 + (width / 25.0) * 8.5;
            let pos_before = 50.0 * index as f64;
            let rect_x = x - width / 2.0 - 2.0;
            let rect_y = y + 13.5;
            let rect_w = width + 4.0;
            let rect_h = 15.0;
            let angle = (-45.0f64).to_radians();
            let cos_a = angle.cos();
            let sin_a = angle.sin();
            for (px, py) in [
                (rect_x, rect_y),
                (rect_x + rect_w, rect_y),
                (rect_x, rect_y + rect_h),
                (rect_x + rect_w, rect_y + rect_h),
            ] {
                let dx = px - pos_before;
                let dy = py - y;
                let rx = pos_before + dx * cos_a - dy * sin_a + r_x;
                let ry = y + dx * sin_a + dy * cos_a + r_y;
                expand(rx, ry, rx, ry);
            }
        }
        if !commit.tags.is_empty() {
            let mut max_tag_width = 0.0f64;
            let mut max_tag_height = 0.0f64;
            let mut items: Vec<(String, f64)> = Vec::new();
            let mut y_offset = 0.0f64;
            for tag in commit.tags.iter().rev() {
                let width = mermaid_browser_text_width(tag, 10.0);
                let height = 11.0f64;
                max_tag_width = max_tag_width.max(width);
                max_tag_height = max_tag_height.max(height);
                items.push((tag.clone(), y_offset));
                y_offset += 20.0;
            }
            let h2 = max_tag_height / 2.0;
            let pos_before = 50.0 * index as f64;
            for (_, item_y_offset) in &items {
                let ly = y - 19.2 - *item_y_offset;
                let points = [
                    (pos_before - max_tag_width / 2.0 - 2.0, ly + 2.0),
                    (pos_before - max_tag_width / 2.0 - 2.0, ly - 2.0),
                    (x - max_tag_width / 2.0 - 4.0, ly - h2 - 2.0),
                    (x + max_tag_width / 2.0 + 4.0, ly - h2 - 2.0),
                    (x + max_tag_width / 2.0 + 4.0, ly + h2 + 2.0),
                    (x - max_tag_width / 2.0 - 4.0, ly + h2 + 2.0),
                ];
                for (px, py) in points {
                    expand(px, py, px, py);
                }
                let hole_x = pos_before - max_tag_width / 2.0 + 2.0;
                expand(hole_x - 1.5, ly - 1.5, hole_x + 1.5, ly + 1.5);
            }
        }
    }
    drop(expand);
    let vx = ((min_x - 8.0) as f32) as f64;
    let vy = ((min_y - 8.0) as f32) as f64;
    let vw = (((max_x - min_x) + 16.0) as f32) as f64;
    let vh = (((max_y - min_y) + 16.0) as f32) as f64;

    mermaid_emit_rect(
        builder,
        "gitgraph-background".to_string(),
        vx,
        vy,
        vw,
        vh,
        colors::C15,
        "none",
        0.0,
    );

    for (index, name) in branch_names.iter().enumerate() {
        let pos = 90.0 * index as f64;
        let width = branch_widths[index];
        let color = mermaid_git_color(index);
        let line = [
            PathSegment::new('M', vec![0.0, pos]),
            PathSegment::new('L', vec![max_pos, pos]),
        ];
        let _ = builder.path_styled(
            format!("git-branch-line-{index}"),
            &line,
            colors::C0,
            1.0,
            &[("dash", "2")],
        );
        let local_x = -width - 4.0 - 30.0;
        let local_y = -17.0 / 2.0 + 8.0;
        let rect_w = width + 18.0;
        let rect_h = 17.0 + 4.0;
        mermaid_emit_round_rect(
            builder,
            format!("git-branch-label-bg-{index}"),
            local_x,
            local_y,
            rect_w,
            rect_h,
            &color,
            "none",
            0.0,
            4.0,
        );
        mermaid_git_attach_transform(builder, mermaid_git_translate(-19.0, pos - 17.0 / 2.0));
        let text_color = if index % 8 == 0 { colors::C30 } else { "black" };
        let _ = builder.text_styled(
            format!("git-branch-label-{index}"),
            0.0,
            16.0,
            std::slice::from_ref(name),
            "start",
            16.0,
            text_color,
            Some("trebuchet ms"),
            false,
        );
        mermaid_git_attach_transform(
            builder,
            mermaid_git_translate(-width - 44.0, pos - 17.0 / 2.0 - 1.0),
        );
    }

    for (index, (segments, color_index)) in arrows.iter().enumerate() {
        let color = mermaid_git_color(*color_index);
        let _ = builder.path_styled(
            format!("git-arrow-{index}"),
            segments,
            &color,
            8.0,
            &[("cap", "round")],
        );
    }

    for (index, commit) in commits.iter().enumerate() {
        let x = commit_x[index];
        let y = commit_y[index];
        let color = mermaid_git_color(commit.branch_index);
        if commit.symbol == "HIGHLIGHT" {
            mermaid_emit_rect(
                builder,
                format!("git-commit-outer-{index}"),
                x - 10.0,
                y - 10.0,
                20.0,
                20.0,
                &color,
                &color,
                1.0,
            );
            mermaid_emit_rect(
                builder,
                format!("git-commit-inner-{index}"),
                x - 6.0,
                y - 6.0,
                12.0,
                12.0,
                colors::C1,
                colors::C1,
                1.0,
            );
        } else if commit.symbol == "CHERRY_PICK" {
            mermaid_emit_circle(
                builder,
                format!("git-commit-{index}"),
                x,
                y,
                10.0,
                &color,
                &color,
                1.0,
            );
            mermaid_emit_circle(
                builder,
                format!("git-commit-cherry-a-{index}"),
                x - 3.0,
                y + 2.0,
                2.75,
                colors::C15,
                "none",
                0.0,
            );
            mermaid_emit_circle(
                builder,
                format!("git-commit-cherry-b-{index}"),
                x + 3.0,
                y + 2.0,
                2.75,
                colors::C15,
                "none",
                0.0,
            );
            for (line_index, (x1, y1, x2, y2)) in [
                (x + 3.0, y + 1.0, x, y - 5.0),
                (x - 3.0, y + 1.0, x, y - 5.0),
            ]
            .into_iter()
            .enumerate()
            {
                let segments = [
                    PathSegment::new('M', vec![x1, y1]),
                    PathSegment::new('L', vec![x2, y2]),
                ];
                let _ = builder.path_styled(
                    format!("git-commit-cherry-line-{index}-{line_index}"),
                    &segments,
                    colors::C15,
                    1.0,
                    &[],
                );
            }
        } else {
            let radius = if commit.kind == "MERGE" { 9.0 } else { 10.0 };
            mermaid_emit_circle(
                builder,
                format!("git-commit-{index}"),
                x,
                y,
                radius,
                &color,
                &color,
                1.0,
            );
            if commit.symbol == "MERGE" {
                mermaid_emit_circle(
                    builder,
                    format!("git-commit-merge-{index}"),
                    x,
                    y,
                    6.0,
                    colors::C1,
                    colors::C1,
                    1.0,
                );
            }
            if commit.symbol == "REVERSE" {
                let segments = [
                    PathSegment::new('M', vec![x - 5.0, y - 5.0]),
                    PathSegment::new('L', vec![x + 5.0, y + 5.0]),
                    PathSegment::new('M', vec![x - 5.0, y + 5.0]),
                    PathSegment::new('L', vec![x + 5.0, y - 5.0]),
                ];
                let _ = builder.path_styled(
                    format!("git-commit-reverse-{index}"),
                    &segments,
                    colors::C1,
                    3.0,
                    &[],
                );
            }
        }
    }

    let tag_border = mermaid_hsl_rgb_bytes(240.0, 0.6, 86.2745098039 / 100.0);
    for (index, commit) in commits.iter().enumerate() {
        let x = commit_x[index];
        let y = commit_y[index];
        let pos_before = 50.0 * index as f64;
        let show_label = commit.kind != "CHERRY_PICK"
            && ((commit.custom_id && commit.kind == "MERGE") || commit.kind != "MERGE");
        if show_label {
            let width = mermaid_browser_text_width(&commit.id, 10.0);
            let r_x = -7.5 - ((width + 10.0) / 25.0) * 9.5;
            let r_y = 10.0 + (width / 25.0) * 8.5;
            let rect_x = x - width / 2.0 - 2.0;
            let rect_y = y + 13.5;
            let rect_w = width + 4.0;
            let rect_h = 15.0;
            let label_bg_start = builder.children.len();
            mermaid_emit_rect(
                builder,
                format!("git-commit-label-bg-{index}"),
                rect_x,
                rect_y,
                rect_w,
                rect_h,
                colors::C31,
                "none",
                0.0,
            );
            mermaid_git_attach_transform(
                builder,
                mermaid_git_translate_rotate(r_x, r_y, pos_before, y),
            );
            builder.group_since(
                label_bg_start,
                format!("git-commit-label-bg-group-{index}"),
                Some(0.5),
                false,
            );
            let _ = builder.text_styled(
                format!("git-commit-label-{index}"),
                x - width / 2.0,
                y + 25.0,
                std::slice::from_ref(&commit.id),
                "start",
                10.0,
                colors::C32,
                Some("trebuchet ms"),
                false,
            );
            mermaid_git_attach_transform(
                builder,
                mermaid_git_translate_rotate(r_x, r_y, pos_before, y),
            );
        }
        if !commit.tags.is_empty() {
            let mut max_tag_width = 0.0f64;
            let mut max_tag_height = 0.0f64;
            let mut items: Vec<(String, f64)> = Vec::new();
            let mut y_offset = 0.0f64;
            for tag in commit.tags.iter().rev() {
                let width = mermaid_browser_text_width(tag, 10.0);
                let height = 11.0f64;
                max_tag_width = max_tag_width.max(width);
                max_tag_height = max_tag_height.max(height);
                items.push((tag.clone(), y_offset));
                y_offset += 20.0;
            }
            let h2 = max_tag_height / 2.0;
            for (tag_index, (tag, item_y_offset)) in items.iter().enumerate() {
                let ly = y - 19.2 - *item_y_offset;
                let points = [
                    (pos_before - max_tag_width / 2.0 - 2.0, ly + 2.0),
                    (pos_before - max_tag_width / 2.0 - 2.0, ly - 2.0),
                    (x - max_tag_width / 2.0 - 4.0, ly - h2 - 2.0),
                    (x + max_tag_width / 2.0 + 4.0, ly - h2 - 2.0),
                    (x + max_tag_width / 2.0 + 4.0, ly + h2 + 2.0),
                    (x - max_tag_width / 2.0 - 4.0, ly + h2 + 2.0),
                ];
                mermaid_git_emit_polygon(
                    builder,
                    format!("git-tag-bg-{index}-{tag_index}"),
                    &points,
                    colors::C1,
                    &tag_border,
                    1.0,
                );
                let hole_x = pos_before - max_tag_width / 2.0 + 2.0;
                mermaid_emit_circle(
                    builder,
                    format!("git-tag-hole-{index}-{tag_index}"),
                    hole_x,
                    ly,
                    1.5,
                    colors::C0,
                    "none",
                    0.0,
                );
                let tag_width = mermaid_browser_text_width(tag, 10.0);
                let _ = builder.text_styled(
                    format!("git-tag-label-{index}-{tag_index}"),
                    x - tag_width / 2.0,
                    y - 16.0 - *item_y_offset,
                    std::slice::from_ref(tag),
                    "start",
                    10.0,
                    colors::C33,
                    Some("trebuchet ms"),
                    false,
                );
            }
        }
    }

    Some(ContentLayout {
        width: vw,
        height: vh,
        exact_canvas: Some((vw, vh)),
        view_box: Some((vx, vy, vw, vh)),
        suppress_background: true,
    })
}

struct MermaidSankeyNode {
    id: String,
    source_links: Vec<usize>,
    target_links: Vec<usize>,
    value: f64,
    depth: usize,
    height: usize,
    layer: usize,
    x0: f64,
    x1: f64,
    y0: f64,
    y1: f64,
}

struct MermaidSankeyLink {
    source: usize,
    target: usize,
    value: f64,
    width: f64,
    y0: f64,
    y1: f64,
}

fn mermaid_sankey_sort_source_links(
    links: &[MermaidSankeyLink],
    source_links: &mut Vec<usize>,
    y0s: &[f64],
) {
    source_links.sort_by(|&a, &b| {
        let ta = links[a].target;
        let tb = links[b].target;
        let diff = y0s[ta] - y0s[tb];
        if diff.is_nan() || diff == 0.0 {
            a.cmp(&b)
        } else if diff < 0.0 {
            std::cmp::Ordering::Less
        } else {
            std::cmp::Ordering::Greater
        }
    });
}

fn mermaid_sankey_sort_target_links(
    links: &[MermaidSankeyLink],
    target_links: &mut Vec<usize>,
    y0s: &[f64],
) {
    target_links.sort_by(|&a, &b| {
        let sa = links[a].source;
        let sb = links[b].source;
        let diff = y0s[sa] - y0s[sb];
        if diff.is_nan() || diff == 0.0 {
            a.cmp(&b)
        } else if diff < 0.0 {
            std::cmp::Ordering::Less
        } else {
            std::cmp::Ordering::Greater
        }
    });
}

fn mermaid_sankey_reorder_node_links(
    nodes: &mut [MermaidSankeyNode],
    links: &[MermaidSankeyLink],
    node_index: usize,
) {
    let y0s: Vec<f64> = nodes.iter().map(|node| node.y0).collect();
    let upstream: Vec<usize> = nodes[node_index]
        .target_links
        .iter()
        .map(|&link| links[link].source)
        .collect();
    for source in upstream {
        mermaid_sankey_sort_source_links(links, &mut nodes[source].source_links, &y0s);
    }
    let downstream: Vec<usize> = nodes[node_index]
        .source_links
        .iter()
        .map(|&link| links[link].target)
        .collect();
    for target in downstream {
        mermaid_sankey_sort_target_links(links, &mut nodes[target].target_links, &y0s);
    }
}

fn mermaid_sankey_reorder_links(
    nodes: &mut [MermaidSankeyNode],
    links: &[MermaidSankeyLink],
    indices: &[usize],
) {
    for &node_index in indices {
        let y0s: Vec<f64> = nodes.iter().map(|node| node.y0).collect();
        let source_links = std::mem::take(&mut nodes[node_index].source_links);
        let mut sorted_source = source_links;
        mermaid_sankey_sort_source_links(links, &mut sorted_source, &y0s);
        nodes[node_index].source_links = sorted_source;
        let target_links = std::mem::take(&mut nodes[node_index].target_links);
        let mut sorted_target = target_links;
        mermaid_sankey_sort_target_links(links, &mut sorted_target, &y0s);
        nodes[node_index].target_links = sorted_target;
    }
}

fn mermaid_sankey_sort_column_by_y0(nodes: &[MermaidSankeyNode], column: &mut Vec<usize>) {
    let y0s: Vec<f64> = nodes.iter().map(|node| node.y0).collect();
    column.sort_by(|&a, &b| {
        let diff = y0s[a] - y0s[b];
        if diff.is_nan() || diff == 0.0 {
            std::cmp::Ordering::Equal
        } else if diff < 0.0 {
            std::cmp::Ordering::Less
        } else {
            std::cmp::Ordering::Greater
        }
    });
}

fn mermaid_sankey_resolve_collisions_top_to_bottom(
    nodes: &mut [MermaidSankeyNode],
    column: &[usize],
    mut y: f64,
    start: usize,
    alpha: f64,
    py: f64,
) {
    for &node_index in column.iter().skip(start) {
        let node = &mut nodes[node_index];
        let dy = (y - node.y0) * alpha;
        if dy > 1e-6 {
            node.y0 += dy;
            node.y1 += dy;
        }
        y = node.y1 + py;
    }
}

fn mermaid_sankey_resolve_collisions_bottom_to_top(
    nodes: &mut [MermaidSankeyNode],
    column: &[usize],
    mut y: f64,
    start: isize,
    alpha: f64,
    py: f64,
) {
    let mut i = start;
    while i >= 0 {
        let node_index = column[i as usize];
        let node = &mut nodes[node_index];
        let dy = (node.y1 - y) * alpha;
        if dy > 1e-6 {
            node.y0 -= dy;
            node.y1 -= dy;
        }
        y = node.y0 - py;
        i -= 1;
    }
}

fn mermaid_sankey_resolve_collisions(
    nodes: &mut [MermaidSankeyNode],
    column: &[usize],
    alpha: f64,
    py: f64,
    height: f64,
) {
    if column.is_empty() {
        return;
    }
    let middle = column.len() >> 1;
    let subject = column[middle];
    let subject_y0 = nodes[subject].y0;
    let subject_y1 = nodes[subject].y1;
    mermaid_sankey_resolve_collisions_bottom_to_top(
        nodes,
        column,
        subject_y0 - py,
        middle as isize - 1,
        alpha,
        py,
    );
    mermaid_sankey_resolve_collisions_top_to_bottom(
        nodes,
        column,
        subject_y1 + py,
        middle + 1,
        alpha,
        py,
    );
    mermaid_sankey_resolve_collisions_bottom_to_top(
        nodes,
        column,
        height,
        column.len() as isize - 1,
        alpha,
        py,
    );
    mermaid_sankey_resolve_collisions_top_to_bottom(nodes, column, 0.0, 0, alpha, py);
}

fn mermaid_sankey_target_top(
    nodes: &[MermaidSankeyNode],
    links: &[MermaidSankeyLink],
    source: usize,
    target: usize,
    py: f64,
) -> f64 {
    let mut y = nodes[source].y0 - (nodes[source].source_links.len() as f64 - 1.0) * py / 2.0;
    for &link_index in &nodes[source].source_links {
        if links[link_index].target == target {
            break;
        }
        y += links[link_index].width + py;
    }
    for &link_index in &nodes[target].target_links {
        if links[link_index].source == source {
            break;
        }
        y -= links[link_index].width;
    }
    y
}

fn mermaid_sankey_source_top(
    nodes: &[MermaidSankeyNode],
    links: &[MermaidSankeyLink],
    source: usize,
    target: usize,
    py: f64,
) -> f64 {
    let mut y = nodes[target].y0 - (nodes[target].target_links.len() as f64 - 1.0) * py / 2.0;
    for &link_index in &nodes[target].target_links {
        if links[link_index].source == source {
            break;
        }
        y += links[link_index].width + py;
    }
    for &link_index in &nodes[source].source_links {
        if links[link_index].target == target {
            break;
        }
        y -= links[link_index].width;
    }
    y
}

fn mermaid_sankey_chart(op: &Operation, builder: &mut DrawBuilder) -> Option<ContentLayout> {
    let chart = attr_dict(op, "chart")?;
    let category_attrs = mermaid_attr_array(chart, "categories")?;
    let flow_attrs = mermaid_attr_array(chart, "flows")?;
    let mut nodes: Vec<MermaidSankeyNode> = Vec::new();
    let mut node_index: BTreeMap<String, usize> = BTreeMap::new();
    for item in category_attrs {
        if let Attr::Str(id) = item
            && !node_index.contains_key(id)
        {
            let index = nodes.len();
            node_index.insert(id.clone(), index);
            nodes.push(MermaidSankeyNode {
                id: id.clone(),
                source_links: Vec::new(),
                target_links: Vec::new(),
                value: 0.0,
                depth: 0,
                height: 0,
                layer: 0,
                x0: f64::NAN,
                x1: f64::NAN,
                y0: f64::NAN,
                y1: f64::NAN,
            });
        }
    }
    if nodes.is_empty() {
        return None;
    }
    let mut links: Vec<MermaidSankeyLink> = Vec::new();
    for item in flow_attrs {
        let map = match item {
            Attr::Dict(map) => map,
            _ => continue,
        };
        let from = attr_str_opt_from(map, "from")?.to_string();
        let to = attr_str_opt_from(map, "to")?.to_string();
        let value = mermaid_attr_f64(map, "value")?.max(0.0);
        let source = *node_index.get(&from)?;
        let target = *node_index.get(&to)?;
        let link_index = links.len();
        links.push(MermaidSankeyLink {
            source,
            target,
            value,
            width: 0.0,
            y0: 0.0,
            y1: 0.0,
        });
        nodes[source].source_links.push(link_index);
        nodes[target].target_links.push(link_index);
    }
    if links.is_empty() {
        return None;
    }
    for node in nodes.iter_mut() {
        let out_sum: f64 = node
            .source_links
            .iter()
            .map(|&link| links[link].value)
            .sum();
        let in_sum: f64 = node
            .target_links
            .iter()
            .map(|&link| links[link].value)
            .sum();
        node.value = out_sum.max(in_sum);
    }
    let node_count = nodes.len();
    {
        let mut current: Vec<usize> = (0..node_count).collect();
        let mut depth = 0usize;
        while !current.is_empty() {
            let mut next = Vec::new();
            let mut seen = vec![false; node_count];
            for &node_index in &current {
                nodes[node_index].depth = depth;
                let source_links = nodes[node_index].source_links.clone();
                for link_index in source_links {
                    let target = links[link_index].target;
                    if !seen[target] {
                        seen[target] = true;
                        next.push(target);
                    }
                }
            }
            depth += 1;
            if depth > node_count {
                break;
            }
            current = next;
        }
        let mut current: Vec<usize> = (0..node_count).collect();
        let mut height = 0usize;
        while !current.is_empty() {
            let mut next = Vec::new();
            let mut seen = vec![false; node_count];
            for &node_index in &current {
                nodes[node_index].height = height;
                let target_links = nodes[node_index].target_links.clone();
                for link_index in target_links {
                    let source = links[link_index].source;
                    if !seen[source] {
                        seen[source] = true;
                        next.push(source);
                    }
                }
            }
            height += 1;
            if height > node_count {
                break;
            }
            current = next;
        }
    }
    let width = 600.0f64;
    let height = 400.0f64;
    let node_width = 10.0f64;
    let dy = 25.0f64;
    let x_count = nodes.iter().map(|node| node.depth).max().unwrap_or(0) + 1;
    let kx = if x_count > 1 {
        (width - node_width) / (x_count - 1) as f64
    } else {
        0.0
    };
    let mut columns: Vec<Vec<usize>> = vec![Vec::new(); x_count];
    for index in 0..node_count {
        let justify = if !nodes[index].source_links.is_empty() {
            nodes[index].depth as f64
        } else {
            (x_count - 1) as f64
        };
        let layer = justify.floor().clamp(0.0, (x_count - 1) as f64) as usize;
        nodes[index].layer = layer;
        nodes[index].x0 = layer as f64 * kx;
        nodes[index].x1 = nodes[index].x0 + node_width;
        columns[layer].push(index);
    }
    let max_column = columns.iter().map(|column| column.len()).max().unwrap_or(0);
    let mut py = if max_column > 1 {
        dy.min(height / (max_column - 1) as f64)
    } else {
        dy
    };
    let _ = &mut py;
    let mut ky = f64::INFINITY;
    for column in &columns {
        if column.is_empty() {
            continue;
        }
        let total: f64 = column.iter().map(|&index| nodes[index].value).sum();
        let gaps = (column.len() as f64 - 1.0) * py;
        let candidate = (height - gaps) / total;
        if candidate < ky {
            ky = candidate;
        }
    }
    if !ky.is_finite() {
        ky = 0.0;
    }
    for column in &columns {
        let mut y = 0.0f64;
        for &node_index in column {
            nodes[node_index].y0 = y;
            nodes[node_index].y1 = y + nodes[node_index].value * ky;
            y = nodes[node_index].y1 + py;
            let source_links = nodes[node_index].source_links.clone();
            for link_index in source_links {
                links[link_index].width = links[link_index].value * ky;
            }
        }
        let shift = (height - y + py) / (column.len() as f64 + 1.0);
        for (i, &node_index) in column.iter().enumerate() {
            let delta = shift * (i + 1) as f64;
            nodes[node_index].y0 += delta;
            nodes[node_index].y1 += delta;
        }
        mermaid_sankey_reorder_links(&mut nodes, &links, column);
    }
    let iterations = 6usize;
    for iteration in 0..iterations {
        let alpha = 0.99f64.powi(iteration as i32);
        let beta = (1.0 - alpha).max((iteration + 1) as f64 / iterations as f64);
        for column_index in (0..columns.len().saturating_sub(1)).rev() {
            let column = columns[column_index].clone();
            for source_index in column {
                let mut y = 0.0f64;
                let mut w = 0.0f64;
                let source_links = nodes[source_index].source_links.clone();
                for link_index in source_links {
                    let target = links[link_index].target;
                    let v = links[link_index].value
                        * (nodes[target].layer as f64 - nodes[source_index].layer as f64);
                    y += mermaid_sankey_source_top(&nodes, &links, source_index, target, py) * v;
                    w += v;
                }
                if w > 0.0 {
                    let dy_value = (y / w - nodes[source_index].y0) * alpha;
                    nodes[source_index].y0 += dy_value;
                    nodes[source_index].y1 += dy_value;
                    mermaid_sankey_reorder_node_links(&mut nodes, &links, source_index);
                }
            }
            mermaid_sankey_sort_column_by_y0(&nodes, &mut columns[column_index]);
            mermaid_sankey_resolve_collisions(&mut nodes, &columns[column_index], beta, py, height);
        }
        for column_index in 1..columns.len() {
            let column = columns[column_index].clone();
            for target_index in column {
                let mut y = 0.0f64;
                let mut w = 0.0f64;
                let target_links = nodes[target_index].target_links.clone();
                for link_index in target_links {
                    let source = links[link_index].source;
                    let v = links[link_index].value
                        * (nodes[target_index].layer as f64 - nodes[source].layer as f64);
                    y += mermaid_sankey_target_top(&nodes, &links, source, target_index, py) * v;
                    w += v;
                }
                if w > 0.0 {
                    let dy_value = (y / w - nodes[target_index].y0) * alpha;
                    nodes[target_index].y0 += dy_value;
                    nodes[target_index].y1 += dy_value;
                    mermaid_sankey_reorder_node_links(&mut nodes, &links, target_index);
                }
            }
            mermaid_sankey_sort_column_by_y0(&nodes, &mut columns[column_index]);
            mermaid_sankey_resolve_collisions(&mut nodes, &columns[column_index], beta, py, height);
        }
    }
    for node_index in 0..node_count {
        let mut y0 = nodes[node_index].y0;
        let mut y1 = nodes[node_index].y0;
        let source_links = nodes[node_index].source_links.clone();
        for link_index in source_links {
            links[link_index].y0 = y0 + links[link_index].width / 2.0;
            y0 += links[link_index].width;
        }
        let target_links = nodes[node_index].target_links.clone();
        for link_index in target_links {
            links[link_index].y1 = y1 + links[link_index].width / 2.0;
            y1 += links[link_index].width;
        }
    }
    let palette = [
        colors::C34,
        colors::C35,
        colors::C36,
        colors::C37,
        colors::C38,
        colors::C39,
        colors::C40,
        colors::C41,
        colors::C42,
        colors::C43,
    ];
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for node in &nodes {
        min_x = min_x.min(node.x0).min(node.x1);
        max_x = max_x.max(node.x0).max(node.x1);
        min_y = min_y.min(node.y0).min(node.y1);
        max_y = max_y.max(node.y0).max(node.y1);
        let baseline = (node.y1 + node.y0) / 2.0;
        min_y = min_y.min(baseline - 13.0);
        max_y = max_y.max(baseline + 3.0);
    }
    let vx = (min_x as f32) as f64;
    let vy = (min_y as f32) as f64;
    let vw = ((max_x - min_x) as f32) as f64;
    let vh = ((max_y - min_y) as f32) as f64;
    mermaid_emit_rect(
        builder,
        "sankey-background".to_string(),
        vx,
        vy,
        vw,
        vh,
        colors::C15,
        "none",
        0.0,
    );
    for (index, node) in nodes.iter().enumerate() {
        let fill = palette[index % palette.len()];
        mermaid_emit_rect(
            builder,
            format!("sankey-node-{index}"),
            node.x0,
            node.y0,
            node.x1 - node.x0,
            node.y1 - node.y0,
            fill,
            "none",
            0.0,
        );
    }
    for (index, node) in nodes.iter().enumerate() {
        let baseline = (node.y1 + node.y0) / 2.0;
        let label = format!("{}\n{}", node.id, mermaid_sankey_round_value(node.value));
        let x = if node.x0 < width / 2.0 {
            node.x1 + 6.0
        } else {
            node.x0 - 6.0
        };
        let anchor = if node.x0 < width / 2.0 {
            "start"
        } else {
            "end"
        };
        let _ = builder.text_styled(
            format!("sankey-label-{index}"),
            x,
            baseline,
            &[label],
            anchor,
            14.0,
            colors::C0,
            Some("trebuchet ms"),
            false,
        );
    }
    for (index, link) in links.iter().enumerate() {
        let source = &nodes[link.source];
        let target = &nodes[link.target];
        let mid = (source.x1 + target.x0) / 2.0;
        let segments = [
            PathSegment::new('M', vec![source.x1, link.y0]),
            PathSegment::new('C', vec![mid, link.y0, mid, link.y1, target.x0, link.y1]),
        ];
        let mut stroke = BTreeMap::new();
        stroke.insert("kind".to_string(), Attr::str("linear"));
        stroke.insert(
            "stops".to_string(),
            Attr::Array(vec![
                Attr::dict([
                    ("color", Attr::str(palette[link.source % palette.len()])),
                    ("offset", Attr::float(0.0)),
                ]),
                Attr::dict([
                    ("color", Attr::str(palette[link.target % palette.len()])),
                    ("offset", Attr::float(1.0)),
                ]),
            ]),
        );
        stroke.insert("width".to_string(), Attr::float(link.width.max(1.0)));
        stroke.insert("opacity".to_string(), Attr::float(0.5));
        let op = Operation::new("draw.path")
            .with_attr("id", Attr::str(format!("sankey-link-{index}")))
            .with_attr("d", drawing_ir::path::encode(&segments))
            .with_attr("stroke", Attr::Dict(stroke))
            .with_attr("blend_mode", Attr::str("multiply"));
        builder.push(op, "draw.path");
    }
    Some(ContentLayout {
        width: vw,
        height: vh,
        exact_canvas: Some((vw, vh)),
        view_box: Some((vx, vy, vw, vh)),
        suppress_background: true,
    })
}

fn mermaid_sankey_round_value(value: f64) -> String {
    let rounded = (value * 100.0).round() / 100.0;
    if rounded.fract() == 0.0 {
        format!("{:.0}", rounded)
    } else {
        format!("{}", rounded)
    }
}

fn mermaid_block_chart(op: &Operation, builder: &mut DrawBuilder) -> Option<ContentLayout> {
    let chart = attr_dict(op, "chart")?;
    let cell_attrs = mermaid_attr_array(chart, "nodes")?;
    if cell_attrs.is_empty() {
        return None;
    }
    let columns = match chart.get("columns") {
        Some(Attr::Int(value)) if *value > 0 => *value as usize,
        Some(Attr::Float(value)) if *value >= 1.0 => *value as usize,
        _ => cell_attrs.len().max(1),
    };
    let padding = 8.0f64;
    struct BlockCell {
        label: String,
        span: usize,
        shape: String,
        base_width: f64,
        base_height: f64,
    }
    let mut cells: Vec<BlockCell> = Vec::new();
    for item in cell_attrs {
        let map = match item {
            Attr::Dict(map) => map,
            _ => continue,
        };
        let label = attr_str_opt_from(map, "label").unwrap_or("").to_string();
        let span = match map.get("span") {
            Some(Attr::Int(value)) if *value > 0 => *value as usize,
            Some(Attr::Float(value)) if *value >= 1.0 => *value as usize,
            _ => 1,
        };
        let shape = attr_str_opt_from(map, "shape")
            .unwrap_or("rect")
            .to_string();
        let label_width = crate::dialect_profile::mermaid_browser_layout_text_width(&label, 16.0);
        let label_height = 18.0f64;
        cells.push(BlockCell {
            label,
            span,
            shape,
            base_width: label_width + padding,
            base_height: label_height + padding,
        });
    }
    let mut max_width = 0.0f64;
    let mut max_height = 0.0f64;
    for cell in &cells {
        let width = cell.base_width / cell.span as f64;
        if width > max_width {
            max_width = width;
        }
        if cell.base_height > max_height {
            max_height = cell.base_height;
        }
    }
    let mut widths = Vec::with_capacity(cells.len());
    let mut heights = Vec::with_capacity(cells.len());
    for cell in &cells {
        widths.push(max_width * cell.span as f64 + padding * (cell.span as f64 - 1.0));
        heights.push(max_height);
    }
    let num_items: usize = cells.iter().map(|cell| cell.span).sum();
    let x_size = if columns > 0 && columns < num_items {
        columns
    } else {
        cells.len().max(1)
    };
    let y_size = num_items.div_ceil(x_size).max(1);
    let root_height = y_size as f64 * (max_height + padding) + padding;
    let mut centers: Vec<(f64, f64)> = Vec::with_capacity(cells.len());
    let mut column_pos = 0usize;
    let mut row_pos = 0usize;
    let mut starting_pos_x = -padding;
    for (index, cell) in cells.iter().enumerate() {
        let py = if columns == 1 {
            column_pos
        } else {
            column_pos / columns
        };
        if py != row_pos {
            row_pos = py;
            starting_pos_x = -padding;
        }
        let width = widths[index];
        let half_width = width / 2.0;
        let cx = starting_pos_x + padding + half_width;
        starting_pos_x = cx + half_width;
        let cy = 0.0 - root_height / 2.0
            + py as f64 * (max_height + padding)
            + max_height / 2.0
            + padding;
        centers.push((cx, cy));
        column_pos += cell.span;
    }
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for (index, (cx, cy)) in centers.iter().enumerate() {
        let half_w = widths[index] / 2.0;
        let half_h = heights[index] / 2.0;
        min_x = min_x.min(cx - half_w);
        max_x = max_x.max(cx + half_w);
        min_y = min_y.min(cy - half_h);
        max_y = max_y.max(cy + half_h);
    }
    let vx = (min_x - 5.0) as f32 as f64;
    let vy = (min_y - 5.0) as f32 as f64;
    let vw = ((max_x - min_x) + 10.0) as f32 as f64;
    let vh = ((max_y - min_y) + 10.0) as f32 as f64;
    mermaid_emit_rect(
        builder,
        "block-background".to_string(),
        vx,
        vy,
        vw,
        vh,
        colors::C15,
        "none",
        0.0,
    );
    for (index, cell) in cells.iter().enumerate() {
        let (cx, cy) = centers[index];
        let width = widths[index];
        let height = heights[index];
        let radius = if cell.shape == "round" { 5.0 } else { 0.0 };
        if radius > 0.0 {
            mermaid_emit_round_rect(
                builder,
                format!("block-node-{index}"),
                cx - width / 2.0,
                cy - height / 2.0,
                width,
                height,
                colors::C1,
                colors::C44,
                1.0,
                radius,
            );
        } else {
            mermaid_emit_rect(
                builder,
                format!("block-node-{index}"),
                cx - width / 2.0,
                cy - height / 2.0,
                width,
                height,
                colors::C1,
                colors::C44,
                1.0,
            );
        }
        if !cell.label.is_empty() {
            let _ = builder.text_styled(
                format!("block-node-label-{index}"),
                cx,
                cy + 6.0,
                std::slice::from_ref(&cell.label),
                "middle",
                16.0,
                colors::C0,
                Some("trebuchet ms"),
                false,
            );
        }
    }
    Some(ContentLayout {
        width: vw,
        height: vh,
        exact_canvas: Some((vw, vh)),
        view_box: Some((vx, vy, vw, vh)),
        suppress_background: true,
    })
}

fn mermaid_kanban_label_width(text: &str, size: f64) -> f64 {
    crate::dialect_profile::mermaid_browser_layout_text_width(text, size)
}

fn mermaid_kanban_wrapped_lines(text: &str, max_width: f64) -> usize {
    if text.is_empty() {
        return 1;
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return 1;
    }
    let mut lines = 1usize;
    let mut current = String::new();
    for word in words {
        if current.is_empty() {
            current.push_str(word);
            continue;
        }
        let candidate = format!("{current} {word}");
        if mermaid_kanban_label_width(&candidate, 16.0) > max_width {
            lines += 1;
            current = word.to_string();
        } else {
            current = candidate;
        }
    }
    lines
}

fn mermaid_kanban_chart(op: &Operation, builder: &mut DrawBuilder) -> Option<ContentLayout> {
    let chart = attr_dict(op, "chart")?;
    let column_attrs = mermaid_attr_array(chart, "nodes")?;
    if column_attrs.is_empty() {
        return None;
    }
    let padding = 10.0f64;
    let width = 200.0f64;
    let max_label_height = 25.0f64;
    struct KanbanCard {
        center_x: f64,
        center_y: f64,
        height: f64,
    }
    struct KanbanSection {
        center_x: f64,
        color: String,
        height: f64,
    }
    let palette = [
        (240.0, 76.2745098039),
        (60.0, 73.5294117647),
        (80.0, 76.2745098039),
        (270.0, 76.2745098039),
        (300.0, 76.2745098039),
        (330.0, 76.2745098039),
        (0.0, 76.2745098039),
        (30.0, 76.2745098039),
        (90.0, 76.2745098039),
        (150.0, 76.2745098039),
        (180.0, 76.2745098039),
        (210.0, 76.2745098039),
    ];
    let mut sections: Vec<KanbanSection> = Vec::new();
    let mut cards: Vec<KanbanCard> = Vec::new();
    let top = (-width * 3.0) / 2.0 + max_label_height;
    for (column_index, item) in column_attrs.iter().enumerate() {
        let map = match item {
            Attr::Dict(map) => map,
            _ => continue,
        };
        let count = (column_index + 1) as f64;
        let center_x = width * count + ((count - 1.0) * padding) / 2.0;
        let tasks = match map.get("tasks") {
            Some(Attr::Array(tasks)) => tasks.as_slice(),
            _ => &[],
        };
        let mut y = top;
        for task in tasks {
            let task_map = match task {
                Attr::Dict(map) => map,
                _ => continue,
            };
            let label = attr_str_opt_from(task_map, "label").unwrap_or("");
            let lines = mermaid_kanban_wrapped_lines(label, 175.0);
            let height = lines as f64 * 24.0 + 20.0;
            let center_y = y + height / 2.0;
            cards.push(KanbanCard {
                center_x,
                center_y,
                height,
            });
            y = center_y + height / 2.0 + padding / 2.0;
        }
        let height = (y - top + 3.0 * padding).max(50.0) + (max_label_height - 25.0);
        let (hue, light) = palette[(column_index + 2) % palette.len()];
        let color = mermaid_hsl_rgb_bytes(hue, 1.0, (light + 10.0) / 100.0);
        sections.push(KanbanSection {
            center_x,
            color,
            height,
        });
    }
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for section in &sections {
        min_x = min_x.min(section.center_x - width / 2.0);
        max_x = max_x.max(section.center_x + width / 2.0);
        min_y = min_y.min(-width * 3.0 / 2.0);
        max_y = max_y.max(-width * 3.0 / 2.0 + section.height);
    }
    for card in &cards {
        min_x = min_x.min(card.center_x - 185.0 / 2.0);
        max_x = max_x.max(card.center_x + 185.0 / 2.0);
        min_y = min_y.min(card.center_y - card.height / 2.0);
        max_y = max_y.max(card.center_y + card.height / 2.0);
    }
    let vx = ((min_x - padding) as f32) as f64;
    let vy = ((min_y - padding) as f32) as f64;
    let vw = (((max_x - min_x) + 2.0 * padding) as f32) as f64;
    let vh = (((max_y - min_y) + 2.0 * padding) as f32) as f64;
    mermaid_emit_rect(
        builder,
        "kanban-background".to_string(),
        vx,
        vy,
        vw,
        vh,
        colors::C15,
        "none",
        0.0,
    );
    for (index, section) in sections.iter().enumerate() {
        mermaid_emit_round_rect(
            builder,
            format!("kanban-section-{index}"),
            section.center_x - width / 2.0,
            -width * 3.0 / 2.0,
            width,
            section.height,
            &section.color,
            &section.color,
            1.0,
            5.0,
        );
    }
    for (index, card) in cards.iter().enumerate() {
        mermaid_emit_round_rect(
            builder,
            format!("kanban-card-{index}"),
            card.center_x - 185.0 / 2.0,
            card.center_y - card.height / 2.0,
            185.0,
            card.height,
            colors::C15,
            colors::C44,
            1.0,
            5.0,
        );
    }
    Some(ContentLayout {
        width: vw,
        height: vh,
        exact_canvas: Some((vw, vh)),
        view_box: Some((vx, vy, vw, vh)),
        suppress_background: true,
    })
}

const MERMAID_C4_PERSON_ICON: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAADAAAAAwCAIAAADYYG7QAAACD0lEQVR4Xu2YoU4EMRCGT+4j8Ai8AhaH4QHgAUjQuFMECUgMIUgwJAgMhgQsAYUiJCiQIBBY+EITsjfTdme6V24v4c8vyGbb+ZjOtN0bNcvjQXmkH83WvYBWto6PLm6v7p7uH1/w2fXD+PBycX1Pv2l3IdDm/vn7x+dXQiAubRzoURa7gRZWd0iGRIiJbOnhnfYBQZNJjNbuyY2eJG8fkDE3bbG4ep6MHUAsgYxmE3nVs6VsBWJSGccsOlFPmLIViMzLOB7pCVO2AtHJMohH7Fh6zqitQK7m0rJvAVYgGcEpe//PLdDz65sM4pF9N7ICcXDKIB5Nv6j7tD0NoSdM2QrU9Gg0ewE1LqBhHR3BBdvj2vapnidjHxD/q6vd7Pvhr31AwcY8eXMTXAKECZZJFXuEq27aLgQK5uLMohCenGGuGewOxSjBvYBqeG6B+Nqiblggdjnc+ZXDy+FNFpFzw76O3UBAROuXh6FoiAcf5g9eTvUgzy0nWg6I8cXHRUpg5bOVBCo+KDpFajOf23GgPme7RSQ+lacIENUgJ6gg1k6HjgOlqnLqip4tEuhv0hNEMXUD0clyXE3p6pZA0S2nnvTlXwLJEZWlb7cTQH1+USgTN4VhAenm/wea1OCAOmqo6fE1WCb9WSKBah+rbUWPWAmE2Rvk0ApiB45eOyNAzU8xcTvj8KvkKEoOaIYeHNA3ZuygAvFMUO0AAAAASUVORK5CYII=";

#[derive(Clone)]
struct MermaidC4Shape {
    id: String,
    kind: String,
    parent: String,
    width: f64,
    height: f64,
    margin: f64,
    x: f64,
    y: f64,
}

#[derive(Clone)]
struct MermaidC4Boundary {
    id: String,
    label: String,
    boundary_type: String,
    parent: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[derive(Clone)]
struct MermaidC4BoundsData {
    startx: f64,
    stopx: f64,
    starty: f64,
    stopy: f64,
    width_limit: f64,
}

struct MermaidC4Bounds {
    data: MermaidC4BoundsData,
    next_startx: f64,
    next_stopx: f64,
    next_starty: f64,
    next_stopy: f64,
    next_cnt: usize,
}

impl MermaidC4Bounds {
    fn new() -> Self {
        MermaidC4Bounds {
            data: MermaidC4BoundsData {
                startx: 0.0,
                stopx: 0.0,
                starty: 0.0,
                stopy: 0.0,
                width_limit: 0.0,
            },
            next_startx: 0.0,
            next_stopx: 0.0,
            next_starty: 0.0,
            next_stopy: 0.0,
            next_cnt: 0,
        }
    }

    fn set_data(&mut self, startx: f64, stopx: f64, starty: f64, stopy: f64) {
        self.data.startx = startx;
        self.data.stopx = stopx;
        self.data.starty = starty;
        self.data.stopy = stopy;
        self.next_startx = startx;
        self.next_stopx = stopx;
        self.next_starty = starty;
        self.next_stopy = stopy;
        self.next_cnt = 0;
    }

    fn bump_last_margin(&mut self, margin: f64) {
        self.data.stopx += margin;
        self.data.stopy += margin;
    }

    fn insert(&mut self, width: f64, height: f64, margin: f64) -> (f64, f64) {
        self.next_cnt += 1;
        let mut startx = if self.next_startx == self.next_stopx {
            self.next_stopx + margin
        } else {
            self.next_stopx + margin * 2.0
        };
        let mut stopx = startx + width;
        let mut starty = self.next_starty + margin * 2.0;
        let mut stopy = starty + height;
        if startx >= self.data.width_limit || stopx >= self.data.width_limit || self.next_cnt > 4 {
            startx = self.next_startx + margin;
            starty = self.next_stopy + margin * 2.0;
            stopx = startx + width;
            stopy = starty + height;
            self.next_stopx = stopx;
            self.next_starty = self.next_stopy;
            self.next_stopy = stopy;
            self.next_cnt = 1;
        }
        self.data.startx = self.data.startx.min(startx);
        self.data.starty = self.data.starty.min(starty);
        self.data.stopx = self.data.stopx.max(stopx);
        self.data.stopy = self.data.stopy.max(stopy);
        self.next_startx = self.next_startx.min(startx);
        self.next_starty = self.next_starty.min(starty);
        self.next_stopx = self.next_stopx.max(stopx);
        self.next_stopy = self.next_stopy.max(stopy);
        (startx, starty)
    }
}

fn mermaid_c4_bold16_height(text: &str) -> f64 {
    if text
        .chars()
        .any(|ch| matches!(ch, 'g' | 'j' | 'p' | 'q' | 'y'))
    {
        18.0
    } else {
        17.0
    }
}

fn mermaid_c4_normal14_height(_text: &str) -> f64 {
    16.0
}

fn mermaid_c4_normalize_kind(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    match lower.as_str() {
        "person" => "person".to_string(),
        "person_ext" | "external_person" => "external_person".to_string(),
        "system" => "system".to_string(),
        "system_ext" | "external_system" => "external_system".to_string(),
        "systemdb" | "system_db" | "database" => "system_db".to_string(),
        "systemdb_ext" | "external_system_db" => "external_system_db".to_string(),
        "systemqueue" | "system_queue" | "queue" => "system_queue".to_string(),
        "systemqueue_ext" | "external_system_queue" => "external_system_queue".to_string(),
        "container" => "container".to_string(),
        "container_ext" | "external_container" => "external_container".to_string(),
        "containerdb" | "container_db" => "container_db".to_string(),
        "containerdb_ext" | "external_container_db" => "external_container_db".to_string(),
        "containerqueue" | "container_queue" => "container_queue".to_string(),
        "containerqueue_ext" | "external_container_queue" => "external_container_queue".to_string(),
        "component" => "component".to_string(),
        "component_ext" | "external_component" => "external_component".to_string(),
        "componentdb" | "component_db" => "component_db".to_string(),
        "componentdb_ext" | "external_component_db" => "external_component_db".to_string(),
        "componentqueue" | "component_queue" => "component_queue".to_string(),
        "componentqueue_ext" | "external_component_queue" => "external_component_queue".to_string(),
        _ => lower,
    }
}

fn mermaid_c4_shape_height(kind: &str, label: &str, descr: &str) -> f64 {
    let mut y = 30.0f64;
    if matches!(kind, "person" | "external_person") {
        y += 48.0;
    }
    let label_y = y + 8.0;
    y = label_y + mermaid_c4_bold16_height(label);
    if !descr.is_empty() {
        let descr_y = y + 20.0;
        y = descr_y + mermaid_c4_normal14_height(descr);
        y -= 5.0;
    }
    y.max(60.0)
}

fn mermaid_c4_boundary_y(label: &str, boundary_type: &str, descr: &str) -> f64 {
    let mut y = 8.0 + mermaid_c4_bold16_height(label);
    if !boundary_type.is_empty() {
        let type_text = format!("[{boundary_type}]");
        y += 5.0 + mermaid_c4_normal14_height(&type_text);
    }
    if !descr.is_empty() {
        y += 20.0 + mermaid_c4_normal14_height(descr);
    }
    y
}

#[derive(Clone, Copy)]
enum MermaidC4Event {
    Shape(usize),
    Boundary(usize),
}

#[allow(clippy::too_many_arguments)]
fn mermaid_c4_layout_boundaries(
    parent_data: &mut MermaidC4BoundsData,
    boundary_ids: &[usize],
    boundaries: &mut [MermaidC4Boundary],
    shapes: &mut [MermaidC4Shape],
    shapes_by_parent: &BTreeMap<String, Vec<usize>>,
    boundaries_by_parent: &BTreeMap<String, Vec<usize>>,
    events: &mut Vec<MermaidC4Event>,
) {
    if boundary_ids.is_empty() {
        return;
    }
    let mut current = MermaidC4Bounds::new();
    current.data.width_limit = parent_data.width_limit / (2usize.min(boundary_ids.len())) as f64;
    for (index, &boundary_index) in boundary_ids.iter().enumerate() {
        let boundary = boundaries[boundary_index].clone();
        let y_for_text = mermaid_c4_boundary_y(&boundary.label, &boundary.boundary_type, "");
        if index == 0 || index % 2 == 0 {
            let startx = parent_data.startx + 50.0;
            let starty = parent_data.stopy + 10.0 + y_for_text;
            current.set_data(startx, startx, starty, starty);
        } else {
            let startx = if current.data.stopx != current.data.startx {
                current.data.stopx + 50.0
            } else {
                current.data.startx
            };
            let starty = current.data.starty;
            current.set_data(startx, startx, starty, starty);
        }
        if let Some(shape_ids) = shapes_by_parent.get(&boundary.id)
            && !shape_ids.is_empty()
        {
            for &shape_index in shape_ids {
                let width = shapes[shape_index].width;
                let height = shapes[shape_index].height;
                let margin = shapes[shape_index].margin;
                let (x, y) = current.insert(width, height, margin);
                shapes[shape_index].x = x;
                shapes[shape_index].y = y;
                events.push(MermaidC4Event::Shape(shape_index));
            }
            current.bump_last_margin(50.0);
        }
        if let Some(child_ids) = boundaries_by_parent.get(&boundary.id)
            && !child_ids.is_empty()
        {
            mermaid_c4_layout_boundaries(
                &mut current.data,
                child_ids,
                boundaries,
                shapes,
                shapes_by_parent,
                boundaries_by_parent,
                events,
            );
        }
        if boundary.id != "global" {
            boundaries[boundary_index].x = current.data.startx;
            boundaries[boundary_index].y = current.data.starty;
            boundaries[boundary_index].width = current.data.stopx - current.data.startx;
            boundaries[boundary_index].height = current.data.stopy - current.data.starty;
            events.push(MermaidC4Event::Boundary(boundary_index));
        }
        parent_data.stopy = (current.data.stopy + 50.0).max(parent_data.stopy);
        parent_data.stopx = (current.data.stopx + 50.0).max(parent_data.stopx);
    }
}

fn mermaid_c4_intersect_point(shape: &MermaidC4Shape, end_x: f64, end_y: f64) -> (f64, f64) {
    let x1 = shape.x;
    let y1 = shape.y;
    let x2 = end_x;
    let y2 = end_y;
    let from_center_x = x1 + shape.width / 2.0;
    let from_center_y = y1 + shape.height / 2.0;
    let dx = (x1 - x2).abs();
    let dy = (y1 - y2).abs();
    let tan_dyx = dy / dx;
    let from_dyx = shape.height / shape.width;
    let mut point = (0.0f64, 0.0f64);
    if y1 == y2 && x1 < x2 {
        point = (x1 + shape.width, from_center_y);
    } else if y1 == y2 && x1 > x2 {
        point = (x1, from_center_y);
    } else if x1 == x2 && y1 < y2 {
        point = (from_center_x, y1 + shape.height);
    } else if x1 == x2 && y1 > y2 {
        point = (from_center_x, y1);
    }
    if x1 > x2 && y1 < y2 {
        if from_dyx >= tan_dyx {
            point = (x1, from_center_y + (tan_dyx * shape.width) / 2.0);
        } else {
            point = (
                from_center_x - ((dx / dy) * shape.height) / 2.0,
                y1 + shape.height,
            );
        }
    } else if x1 < x2 && y1 < y2 {
        if from_dyx >= tan_dyx {
            point = (
                x1 + shape.width,
                from_center_y + (tan_dyx * shape.width) / 2.0,
            );
        } else {
            point = (
                from_center_x + ((dx / dy) * shape.height) / 2.0,
                y1 + shape.height,
            );
        }
    } else if x1 < x2 && y1 > y2 {
        if from_dyx >= tan_dyx {
            point = (
                x1 + shape.width,
                from_center_y - (tan_dyx * shape.width) / 2.0,
            );
        } else {
            point = (from_center_x + ((shape.height / 2.0) * dx) / dy, y1);
        }
    } else if x1 > x2 && y1 > y2 {
        if from_dyx >= tan_dyx {
            point = (x1, from_center_y - (shape.width / 2.0) * tan_dyx);
        } else {
            point = (from_center_x - ((shape.height / 2.0) * dx) / dy, y1);
        }
    }
    point
}

fn mermaid_c4_get_intersect_points(
    from: &MermaidC4Shape,
    to: &MermaidC4Shape,
) -> ((f64, f64), (f64, f64)) {
    let to_center = (to.x + to.width / 2.0, to.y + to.height / 2.0);
    let start = mermaid_c4_intersect_point(from, to_center.0, to_center.1);
    let from_center = (from.x + from.width / 2.0, from.y + from.height / 2.0);
    let end = mermaid_c4_intersect_point(to, from_center.0, from_center.1);
    (start, end)
}

fn mermaid_c4_marker_end() -> Attr {
    let mut map = BTreeMap::new();
    map.insert("width".to_string(), Attr::float(12.0));
    map.insert("height".to_string(), Attr::float(12.0));
    map.insert("ref_x".to_string(), Attr::float(9.0));
    map.insert("ref_y".to_string(), Attr::float(5.0));
    map.insert("orient".to_string(), Attr::str("auto"));
    map.insert("marker_units".to_string(), Attr::str("userSpaceOnUse"));
    map.insert(
        "body".to_string(),
        Attr::str(format!(
            "<path d=\"M 0 0 L 10 5 L 0 10 z\" fill=\"{}\"/>",
            colors::C0
        )),
    );
    Attr::dict([("end", Attr::Dict(map))])
}

fn mermaid_c4_emit_raw_path(
    builder: &mut DrawBuilder,
    id: String,
    d: String,
    fill: &str,
    stroke: &str,
    stroke_width: f64,
) {
    let mut geometry = BTreeMap::new();
    geometry.insert("shape".to_string(), Attr::str("path"));
    geometry.insert("d".to_string(), Attr::str(d));
    builder.shape_geometry_styled(id, geometry, fill, stroke, stroke_width, &[]);
}

fn mermaid_c4_chart(op: &Operation, builder: &mut DrawBuilder) -> Option<ContentLayout> {
    let chart = attr_dict(op, "chart")?;
    let shape_attrs = mermaid_attr_array(chart, "nodes")?;
    let boundary_attrs = mermaid_attr_array(chart, "boundaries")?;
    let relation_attrs = mermaid_attr_array(chart, "relations")?;
    let mut shapes: Vec<MermaidC4Shape> = Vec::new();
    for item in shape_attrs {
        let map = match item {
            Attr::Dict(map) => map,
            _ => continue,
        };
        let id = attr_str_opt_from(map, "id")?.to_string();
        let kind = mermaid_c4_normalize_kind(attr_str_opt_from(map, "kind").unwrap_or("system"));
        let label = attr_str_opt_from(map, "label").unwrap_or("").to_string();
        let descr = attr_str_opt_from(map, "descr").unwrap_or("").to_string();
        let parent = attr_str_opt_from(map, "parent")
            .filter(|value| !value.is_empty())
            .unwrap_or("global")
            .to_string();
        let height = mermaid_c4_shape_height(&kind, &label, &descr);
        shapes.push(MermaidC4Shape {
            id,
            kind,
            parent,
            width: 216.0,
            height,
            margin: 50.0,
            x: 0.0,
            y: 0.0,
        });
    }
    let mut boundaries: Vec<MermaidC4Boundary> = vec![MermaidC4Boundary {
        id: "global".to_string(),
        label: "global".to_string(),
        boundary_type: "global".to_string(),
        parent: String::new(),
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 0.0,
    }];
    for item in boundary_attrs {
        let map = match item {
            Attr::Dict(map) => map,
            _ => continue,
        };
        let id = attr_str_opt_from(map, "id")?.to_string();
        let label = attr_str_opt_from(map, "label").unwrap_or("").to_string();
        let boundary_type = attr_str_opt_from(map, "type")
            .filter(|value| !value.is_empty())
            .unwrap_or("system")
            .to_string();
        let parent = attr_str_opt_from(map, "parent")
            .filter(|value| !value.is_empty())
            .unwrap_or("global")
            .to_string();
        boundaries.push(MermaidC4Boundary {
            id,
            label,
            boundary_type,
            parent,
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        });
    }
    let mut shapes_by_parent: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (index, shape) in shapes.iter().enumerate() {
        shapes_by_parent
            .entry(shape.parent.clone())
            .or_default()
            .push(index);
    }
    let mut boundaries_by_parent: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (index, boundary) in boundaries.iter().enumerate() {
        boundaries_by_parent
            .entry(boundary.parent.clone())
            .or_default()
            .push(index);
    }
    let root_boundaries = boundaries_by_parent.get("").cloned().unwrap_or_default();
    let mut screen = MermaidC4BoundsData {
        startx: 50.0,
        stopx: 50.0,
        starty: 10.0,
        stopy: 10.0,
        width_limit: 800.0,
    };
    let mut events: Vec<MermaidC4Event> = Vec::new();
    mermaid_c4_layout_boundaries(
        &mut screen,
        &root_boundaries,
        &mut boundaries,
        &mut shapes,
        &shapes_by_parent,
        &boundaries_by_parent,
        &mut events,
    );
    let box_width = screen.stopx - screen.startx;
    let box_height = screen.stopy - screen.starty;
    let width = box_width + 100.0;
    let height = box_height + 20.0;
    let vx = screen.startx - 50.0;
    let vy = -10.0f64;
    mermaid_emit_rect(
        builder,
        "c4-background".to_string(),
        vx,
        vy,
        width,
        height,
        colors::C15,
        "none",
        0.0,
    );
    let shape_index: BTreeMap<&str, usize> = shapes
        .iter()
        .enumerate()
        .map(|(index, shape)| (shape.id.as_str(), index))
        .collect();
    for event in &events {
        match *event {
            MermaidC4Event::Boundary(index) => {
                let boundary = &boundaries[index];
                let mut geometry = BTreeMap::new();
                geometry.insert("shape".to_string(), Attr::str("rect"));
                geometry.insert("x".to_string(), Attr::float(boundary.x));
                geometry.insert("y".to_string(), Attr::float(boundary.y));
                geometry.insert("width".to_string(), Attr::float(boundary.width));
                geometry.insert("height".to_string(), Attr::float(boundary.height));
                geometry.insert("rx".to_string(), Attr::float(2.5));
                geometry.insert("ry".to_string(), Attr::float(2.5));
                builder.shape_geometry_styled(
                    format!("c4-boundary-{}", boundary.id),
                    geometry,
                    "none",
                    colors::C45,
                    1.0,
                    &[("dash", "7.0,7.0")],
                );
            }
            MermaidC4Event::Shape(index) => {
                let shape = &shapes[index];
                let (fill, stroke) = match shape.kind.as_str() {
                    "person" => (colors::C46, colors::C47),
                    "external_person" => (colors::C48, colors::C49),
                    "system" => (colors::C50, colors::C51),
                    "external_system" => (colors::C18, colors::C49),
                    "system_db" => (colors::C50, colors::C51),
                    "external_system_db" => (colors::C18, colors::C49),
                    "system_queue" => (colors::C50, colors::C51),
                    "external_system_queue" => (colors::C18, colors::C49),
                    "container" => (colors::C52, colors::C51),
                    "external_container" => (colors::C53, colors::C49),
                    "container_db" => (colors::C52, colors::C51),
                    "external_container_db" => (colors::C53, colors::C49),
                    "container_queue" => (colors::C52, colors::C51),
                    "external_container_queue" => (colors::C53, colors::C49),
                    "component" => (colors::C54, colors::C55),
                    "external_component" => (colors::C56, colors::C57),
                    "component_db" => (colors::C54, colors::C55),
                    "external_component_db" => (colors::C56, colors::C57),
                    "component_queue" => (colors::C54, colors::C55),
                    "external_component_queue" => (colors::C56, colors::C57),
                    _ => (colors::C50, colors::C51),
                };
                let x = shape.x;
                let y = shape.y;
                let w = shape.width;
                let h = shape.height;
                if matches!(
                    shape.kind.as_str(),
                    "system_db"
                        | "external_system_db"
                        | "container_db"
                        | "external_container_db"
                        | "component_db"
                        | "external_component_db"
                ) {
                    let half = w / 2.0;
                    let main_d = format!(
                        "M{},{y}c0,-10 {half},-10 {half},-10c0,0 {half},0 {half},10l0,{h}c0,10 -{half},10 -{half},10c0,0 -{half},0 -{half},-10l0,-{h}",
                        shape.x
                    );
                    mermaid_c4_emit_raw_path(
                        builder,
                        format!("c4-shape-{}-main", shape.id),
                        main_d,
                        fill,
                        stroke,
                        0.5,
                    );
                    let overlay_d = format!(
                        "M{},{y}c0,10 {half},10 {half},10c0,0 {half},0 {half},-10",
                        shape.x
                    );
                    mermaid_c4_emit_raw_path(
                        builder,
                        format!("c4-shape-{}-overlay", shape.id),
                        overlay_d,
                        "none",
                        stroke,
                        0.5,
                    );
                } else if matches!(
                    shape.kind.as_str(),
                    "system_queue"
                        | "external_system_queue"
                        | "container_queue"
                        | "external_container_queue"
                        | "component_queue"
                        | "external_component_queue"
                ) {
                    let half = h / 2.0;
                    let main_d = format!(
                        "M{},{y}l{w},0c5,0 5,{half} 5,{half}c0,0 0,{half} -5,{half}l-{w},0c-5,0 -5,-{half} -5,-{half}c0,0 0,-{half} 5,-{half}",
                        shape.x
                    );
                    mermaid_c4_emit_raw_path(
                        builder,
                        format!("c4-shape-{}-main", shape.id),
                        main_d,
                        fill,
                        stroke,
                        0.5,
                    );
                    let overlay_d = format!(
                        "M{},{y}c-5,0 -5,{half} -5,{half}c0,{half} 5,{half} 5,{half}",
                        shape.x + shape.width
                    );
                    mermaid_c4_emit_raw_path(
                        builder,
                        format!("c4-shape-{}-overlay", shape.id),
                        overlay_d,
                        "none",
                        stroke,
                        0.5,
                    );
                } else {
                    let mut geometry = BTreeMap::new();
                    geometry.insert("shape".to_string(), Attr::str("rect"));
                    geometry.insert("x".to_string(), Attr::float(x));
                    geometry.insert("y".to_string(), Attr::float(y));
                    geometry.insert("width".to_string(), Attr::float(w));
                    geometry.insert("height".to_string(), Attr::float(h));
                    geometry.insert("rx".to_string(), Attr::float(2.5));
                    geometry.insert("ry".to_string(), Attr::float(2.5));
                    builder.shape_geometry_styled(
                        format!("c4-shape-{}", shape.id),
                        geometry,
                        fill,
                        stroke,
                        0.5,
                        &[],
                    );
                }
                if matches!(shape.kind.as_str(), "person" | "external_person") {
                    let image = Operation::new("draw.image")
                        .with_attr("id", Attr::str(format!("c4-shape-{}-image", shape.id)))
                        .with_attr("source", Attr::str(MERMAID_C4_PERSON_ICON))
                        .with_attr(
                            "bbox",
                            Attr::dict([
                                ("x", Attr::float(x + w / 2.0 - 24.0)),
                                ("y", Attr::float(y + 30.0)),
                                ("w", Attr::float(48.0)),
                                ("h", Attr::float(48.0)),
                            ]),
                        );
                    builder.push(image, "draw.image");
                }
            }
        }
    }
    let marker = mermaid_c4_marker_end();
    let mut relation_index = 0usize;
    for item in relation_attrs {
        let map = match item {
            Attr::Dict(map) => map,
            _ => continue,
        };
        let from = attr_str_opt_from(map, "from")?.to_string();
        let to = attr_str_opt_from(map, "to")?.to_string();
        let Some(&from_index) = shape_index.get(from.as_str()) else {
            continue;
        };
        let Some(&to_index) = shape_index.get(to.as_str()) else {
            continue;
        };
        let (start, end) = mermaid_c4_get_intersect_points(&shapes[from_index], &shapes[to_index]);
        let segments = if relation_index == 0 {
            vec![
                PathSegment::new('M', vec![start.0, start.1]),
                PathSegment::new('L', vec![end.0, end.1]),
            ]
        } else {
            let cx = start.0 + (end.0 - start.0) / 2.0 - (end.0 - start.0) / 4.0;
            let cy = start.1 + (end.1 - start.1) / 2.0;
            vec![
                PathSegment::new('M', vec![start.0, start.1]),
                PathSegment::new('Q', vec![cx, cy, end.0, end.1]),
            ]
        };
        let _ = builder.path_styled_marked(
            format!("c4-rel-{relation_index}"),
            &segments,
            colors::C45,
            1.0,
            &[],
            Some(marker.clone()),
        );
        relation_index += 1;
    }
    Some(ContentLayout {
        width,
        height,
        exact_canvas: Some((width, height)),
        view_box: Some((vx, vy, width, height)),
        suppress_background: true,
    })
}

fn mermaid_packet_chart(
    op: &Operation,
    ops: &[&Operation],
    builder: &mut DrawBuilder,
) -> Option<ContentLayout> {
    let packet = attr_dict(op, "packet")?;
    let fields_attr = packet.get("fields")?;
    let fields = mermaid_attr_array(packet, "fields")?;
    let _ = fields_attr;
    let title_present = ops
        .iter()
        .find(|op| op.name == "mermaid.source")
        .and_then(|op| attr_dict(op, "source"))
        .and_then(|source| attr_str_opt_from(source, "title"))
        .is_some_and(|title| !title.is_empty());
    let title = ops
        .iter()
        .find(|op| op.name == "mermaid.source")
        .and_then(|op| attr_dict(op, "source"))
        .and_then(|source| attr_str_opt_from(source, "title"))
        .map(str::to_string);
    let row_height = 32.0f64;
    let padding_y = 15.0f64;
    let padding_x = 5.0f64;
    let bit_width = 32.0f64;
    let bits_per_row = 32i64;
    let total_row_height = row_height + padding_y;
    let raw_fields: Vec<(i64, i64, String)> = fields
        .iter()
        .filter_map(|item| {
            let map = match item {
                Attr::Dict(map) => map,
                _ => return None,
            };
            let start = match map.get("start") {
                Some(Attr::Int(v)) => *v,
                Some(Attr::Float(v)) => *v as i64,
                _ => return None,
            };
            let end = match map.get("end") {
                Some(Attr::Int(v)) => *v,
                Some(Attr::Float(v)) => *v as i64,
                _ => return None,
            };
            let label = attr_str_opt_from(map, "label").unwrap_or("").to_string();
            Some((start, end, label))
        })
        .collect();
    if raw_fields.is_empty() {
        return None;
    }
    let mut words: Vec<Vec<(i64, i64, String)>> = Vec::new();
    let mut row = 1i64;
    let mut word: Vec<(i64, i64, String)> = Vec::new();
    for (mut start, end, label) in raw_fields {
        loop {
            let row_end = row * bits_per_row - 1;
            let fit_end = end.min(row_end);
            word.push((start, fit_end, label.clone()));
            if fit_end == row_end {
                words.push(std::mem::take(&mut word));
                row += 1;
                if fit_end == end {
                    break;
                }
                start = fit_end + 1;
            } else {
                break;
            }
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    if words.is_empty() {
        return None;
    }
    let svg_width = bit_width * bits_per_row as f64 + 2.0;
    let svg_height = total_row_height * (words.len() as f64 + 1.0)
        - if title_present { 0.0 } else { row_height };
    for (row_number, word) in words.iter().enumerate() {
        let word_y = row_number as f64 * (row_height + padding_y) + padding_y;
        for (block_index, (start, end, label)) in word.iter().enumerate() {
            let block_x = (*start % bits_per_row) as f64 * bit_width + 1.0;
            let width = (*end - *start + 1) as f64 * bit_width - padding_x;
            let id = format!("packet-block:{row_number}:{block_index}");
            mermaid_emit_rect(
                builder,
                id,
                block_x,
                word_y,
                width,
                row_height,
                colors::C58,
                colors::C19,
                1.0,
            );
            mermaid_emit_text(
                builder,
                format!("packet-label:{row_number}:{block_index}"),
                block_x + width / 2.0,
                word_y + row_height / 2.0,
                label,
                "middle",
                12.0,
                colors::C19,
            );
            mermaid_emit_text(
                builder,
                format!("packet-start:{row_number}:{block_index}"),
                block_x,
                word_y - 2.0,
                &start.to_string(),
                "start",
                10.0,
                colors::C19,
            );
            mermaid_emit_text(
                builder,
                format!("packet-end:{row_number}:{block_index}"),
                block_x + width,
                word_y - 2.0,
                &end.to_string(),
                "end",
                10.0,
                colors::C19,
            );
        }
    }
    if let Some(title) = title.filter(|t| !t.is_empty()) {
        mermaid_emit_text(
            builder,
            "packet-title".to_string(),
            svg_width / 2.0,
            svg_height - total_row_height / 2.0,
            &title,
            "middle",
            14.0,
            colors::C19,
        );
    }
    Some(ContentLayout {
        width: svg_width,
        height: svg_height,
        exact_canvas: Some((svg_width, svg_height)),
        view_box: None,
        suppress_background: false,
    })
}

fn mermaid_quadrant_chart(op: &Operation, builder: &mut DrawBuilder) -> Option<ContentLayout> {
    let chart = attr_dict(op, "chart")?;
    let title = attr_str_opt(op, "title").unwrap_or("").to_string();
    let x_axis = attr_dict_from(chart, "xAxis");
    let y_axis = attr_dict_from(chart, "yAxis");
    let x_left = x_axis
        .and_then(|m| attr_str_opt_from(m, "low"))
        .unwrap_or("")
        .to_string();
    let x_right = x_axis
        .and_then(|m| attr_str_opt_from(m, "high"))
        .unwrap_or("")
        .to_string();
    let y_bottom = y_axis
        .and_then(|m| attr_str_opt_from(m, "low"))
        .unwrap_or("")
        .to_string();
    let y_top = y_axis
        .and_then(|m| attr_str_opt_from(m, "high"))
        .unwrap_or("")
        .to_string();
    let quadrants = attr_dict_from(chart, "quadrants");
    let quadrant_label = |key: &str| -> String {
        quadrants
            .and_then(|m| attr_str_opt_from(m, key))
            .unwrap_or("")
            .to_string()
    };
    let points: Vec<(String, f64, f64)> = mermaid_attr_array(chart, "points")
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let map = match item {
                        Attr::Dict(map) => map,
                        _ => return None,
                    };
                    let label = attr_str_opt_from(map, "label")?.to_string();
                    let x = mermaid_attr_f64(map, "x")?;
                    let y = mermaid_attr_f64(map, "y")?;
                    Some((label, x, y))
                })
                .collect()
        })
        .unwrap_or_default();
    let chart_width = 500.0f64;
    let chart_height = 500.0f64;
    let title_font_size = 20.0f64;
    let title_padding = 10.0f64;
    let quadrant_padding = 5.0f64;
    let x_axis_label_padding = 5.0f64;
    let y_axis_label_padding = 5.0f64;
    let x_axis_label_font_size = 16.0f64;
    let y_axis_label_font_size = 16.0f64;
    let quadrant_label_font_size = 16.0f64;
    let quadrant_text_top_padding = 5.0f64;
    let point_text_padding = 5.0f64;
    let point_label_font_size = 12.0f64;
    let point_radius = 5.0f64;
    let external_border_width = 2.0f64;
    let internal_border_width = 1.0f64;
    let show_x_axis = !x_left.is_empty() || !x_right.is_empty();
    let show_y_axis = !y_bottom.is_empty() || !y_top.is_empty();
    let show_title = !title.is_empty();
    let x_axis_position_bottom = !points.is_empty();
    let x_axis_space = x_axis_label_padding * 2.0 + x_axis_label_font_size;
    let y_axis_space = y_axis_label_padding * 2.0 + y_axis_label_font_size;
    let x_space_top = if !x_axis_position_bottom && show_x_axis {
        x_axis_space
    } else {
        0.0
    };
    let x_space_bottom = if x_axis_position_bottom && show_x_axis {
        x_axis_space
    } else {
        0.0
    };
    let y_space_left = if show_y_axis { y_axis_space } else { 0.0 };
    let title_space = if show_title {
        title_font_size + title_padding * 2.0
    } else {
        0.0
    };
    let quadrant_left = quadrant_padding + y_space_left;
    let quadrant_top = quadrant_padding + x_space_top + title_space;
    let quadrant_width = chart_width - quadrant_padding * 2.0 - y_space_left;
    let quadrant_height =
        chart_height - quadrant_padding * 2.0 - x_space_top - x_space_bottom - title_space;
    let quadrant_half_width = quadrant_width / 2.0;
    let quadrant_half_height = quadrant_height / 2.0;
    let quadrant_specs = [
        (
            "quadrant-1",
            quadrant_left + quadrant_half_width,
            quadrant_top,
            colors::C1,
            colors::C33,
            "Execute",
        ),
        (
            "quadrant-2",
            quadrant_left,
            quadrant_top,
            colors::C59,
            colors::C60,
            "Expand",
        ),
        (
            "quadrant-3",
            quadrant_left,
            quadrant_top + quadrant_half_height,
            colors::C61,
            colors::C62,
            "Monitor",
        ),
        (
            "quadrant-4",
            quadrant_left + quadrant_half_width,
            quadrant_top + quadrant_half_height,
            colors::C63,
            colors::C64,
            "Re-evaluate",
        ),
    ];
    for (index, (key, qx, qy, fill, text_fill, fallback)) in quadrant_specs.iter().enumerate() {
        mermaid_emit_rect(
            builder,
            format!("quadrant-{index}"),
            *qx,
            *qy,
            quadrant_half_width,
            quadrant_half_height,
            fill,
            "none",
            0.0,
        );
        let label = {
            let found = quadrant_label(key);
            if found.is_empty() {
                fallback.to_string()
            } else {
                found
            }
        };
        let text_y = if points.is_empty() {
            qy + quadrant_half_height / 2.0
        } else {
            qy + quadrant_text_top_padding
        };
        mermaid_emit_text(
            builder,
            format!("quadrant-label-{index}"),
            qx + quadrant_half_width / 2.0,
            text_y,
            &label,
            "middle",
            quadrant_label_font_size,
            text_fill,
        );
    }
    let border = colors::C65;
    let half_ext = external_border_width / 2.0;
    let border_lines = [
        (
            quadrant_left - half_ext,
            quadrant_top,
            quadrant_left + quadrant_width + half_ext,
            quadrant_top,
            external_border_width,
        ),
        (
            quadrant_left + quadrant_width,
            quadrant_top + half_ext,
            quadrant_left + quadrant_width,
            quadrant_top + quadrant_height - half_ext,
            external_border_width,
        ),
        (
            quadrant_left - half_ext,
            quadrant_top + quadrant_height,
            quadrant_left + quadrant_width + half_ext,
            quadrant_top + quadrant_height,
            external_border_width,
        ),
        (
            quadrant_left,
            quadrant_top + half_ext,
            quadrant_left,
            quadrant_top + quadrant_height - half_ext,
            external_border_width,
        ),
        (
            quadrant_left + quadrant_half_width,
            quadrant_top + half_ext,
            quadrant_left + quadrant_half_width,
            quadrant_top + quadrant_height - half_ext,
            internal_border_width,
        ),
        (
            quadrant_left + half_ext,
            quadrant_top + quadrant_half_height,
            quadrant_left + quadrant_width - half_ext,
            quadrant_top + quadrant_half_height,
            internal_border_width,
        ),
    ];
    for (index, (x1, y1, x2, y2, width)) in border_lines.iter().enumerate() {
        mermaid_emit_line(
            builder,
            format!("quadrant-border-{index}"),
            *x1,
            *y1,
            *x2,
            *y2,
            border,
            *width,
        );
    }
    for (index, (label, px, py)) in points.iter().rev().enumerate() {
        let cx = quadrant_left + px * quadrant_width;
        let cy = quadrant_top + quadrant_height - py * quadrant_height;
        mermaid_emit_circle(
            builder,
            format!("quadrant-point-{index}"),
            cx,
            cy,
            point_radius,
            colors::C19,
            "none",
            0.0,
        );
        mermaid_emit_text(
            builder,
            format!("quadrant-point-label-{index}"),
            cx,
            cy + point_text_padding,
            label,
            "middle",
            point_label_font_size,
            colors::C33,
        );
    }
    let draw_x_middle = !x_right.is_empty();
    let draw_y_middle = !y_top.is_empty();
    if show_x_axis {
        if !x_left.is_empty() {
            let x = quadrant_left
                + if draw_x_middle {
                    quadrant_half_width / 2.0
                } else {
                    0.0
                };
            let y = if x_axis_position_bottom {
                x_axis_label_padding + quadrant_top + quadrant_height + quadrant_padding
            } else {
                x_axis_label_padding + title_space
            };
            mermaid_emit_text(
                builder,
                "quadrant-axis-x-left".to_string(),
                x,
                y,
                &x_left,
                if draw_x_middle { "middle" } else { "start" },
                x_axis_label_font_size,
                colors::C33,
            );
        }
        if !x_right.is_empty() {
            let x = quadrant_left
                + quadrant_half_width
                + if draw_x_middle {
                    quadrant_half_width / 2.0
                } else {
                    0.0
                };
            let y = if x_axis_position_bottom {
                x_axis_label_padding + quadrant_top + quadrant_height + quadrant_padding
            } else {
                x_axis_label_padding + title_space
            };
            mermaid_emit_text(
                builder,
                "quadrant-axis-x-right".to_string(),
                x,
                y,
                &x_right,
                if draw_x_middle { "middle" } else { "start" },
                x_axis_label_font_size,
                colors::C33,
            );
        }
    }
    if show_y_axis {
        let x = y_axis_label_padding;
        if !y_bottom.is_empty() {
            let y = quadrant_top + quadrant_height
                - if draw_y_middle {
                    quadrant_half_height / 2.0
                } else {
                    0.0
                };
            mermaid_emit_text(
                builder,
                "quadrant-axis-y-bottom".to_string(),
                x,
                y,
                &y_bottom,
                "middle",
                y_axis_label_font_size,
                colors::C33,
            );
        }
        if !y_top.is_empty() {
            let y = quadrant_top + quadrant_half_height
                - if draw_y_middle {
                    quadrant_half_height / 2.0
                } else {
                    0.0
                };
            mermaid_emit_text(
                builder,
                "quadrant-axis-y-top".to_string(),
                x,
                y,
                &y_top,
                "middle",
                y_axis_label_font_size,
                colors::C33,
            );
        }
    }
    if show_title {
        mermaid_emit_text(
            builder,
            "quadrant-title".to_string(),
            chart_width / 2.0,
            title_padding,
            &title,
            "middle",
            title_font_size,
            colors::C33,
        );
    }
    Some(ContentLayout {
        width: chart_width,
        height: chart_height,
        exact_canvas: Some((chart_width, chart_height)),
        view_box: None,
        suppress_background: false,
    })
}

fn mermaid_d3_tick_increment(start: f64, stop: f64, count: f64) -> f64 {
    let step = (stop - start) / count.max(0.0);
    let power = (step.ln() / std::f64::consts::LN_10).floor();
    let error = step / 10f64.powf(power);
    let e10 = 50f64.sqrt();
    let e5 = 10f64.sqrt();
    let e2 = 2f64.sqrt();
    let factor = if error >= e10 {
        10.0
    } else if error >= e5 {
        5.0
    } else if error >= e2 {
        2.0
    } else {
        1.0
    };
    if power >= 0.0 {
        factor * 10f64.powf(power)
    } else {
        -10f64.powf(-power) / factor
    }
}

fn mermaid_d3_ticks(start: f64, stop: f64, count: f64) -> Vec<f64> {
    if start == stop && count > 0.0 {
        return vec![start];
    }
    let reverse = stop < start;
    let (start, stop) = if reverse {
        (stop, start)
    } else {
        (start, stop)
    };
    let step = mermaid_d3_tick_increment(start, stop, count);
    if step == 0.0 || !step.is_finite() {
        return Vec::new();
    }
    let mut ticks = Vec::new();
    if step > 0.0 {
        let mut r0 = (start / step).round();
        let mut r1 = (stop / step).round();
        if r0 * step < start {
            r0 += 1.0;
        }
        if r1 * step > stop {
            r1 -= 1.0;
        }
        let n = r1 - r0 + 1.0;
        let mut i = 0.0;
        while i < n {
            ticks.push((r0 + i) * step);
            i += 1.0;
        }
    } else {
        let step = -step;
        let mut r0 = (start * step).round();
        let mut r1 = (stop * step).round();
        if r0 / step < start {
            r0 += 1.0;
        }
        if r1 / step > stop {
            r1 -= 1.0;
        }
        let n = r1 - r0 + 1.0;
        let mut i = 0.0;
        while i < n {
            ticks.push((r0 + i) / step);
            i += 1.0;
        }
    }
    if reverse {
        ticks.reverse();
    }
    ticks
}

fn mermaid_format_tick(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

fn mermaid_d3_scale_linear(value: f64, d0: f64, d1: f64, r0: f64, r1: f64) -> f64 {
    let t = (value - d0) / (d1 - d0);
    r0 * (1.0 - t) + r1 * t
}

fn mermaid_xy_chart(op: &Operation, builder: &mut DrawBuilder) -> Option<ContentLayout> {
    let chart = attr_dict(op, "chart")?;
    let title = attr_str_opt(op, "title").unwrap_or("").to_string();
    let categories = chart
        .get("categories")
        .map(mermaid_string_list)
        .unwrap_or_default();
    let series_attr = mermaid_attr_array(chart, "series")?;
    let mut series: Vec<(String, Vec<f64>)> = Vec::new();
    for item in series_attr {
        let map = match item {
            Attr::Dict(map) => map,
            _ => continue,
        };
        let kind = attr_str_opt_from(map, "type")
            .or_else(|| attr_str_opt_from(map, "kind"))
            .unwrap_or("bar")
            .to_string();
        let values = map
            .get("values")
            .map(mermaid_number_list)
            .unwrap_or_default();
        series.push((kind, values));
    }
    if series.is_empty() || categories.is_empty() {
        return None;
    }
    let y_axis = attr_dict_from(chart, "yAxis");
    let x_axis = attr_dict_from(chart, "xAxis");
    let y_title = y_axis
        .and_then(|m| attr_str_opt_from(m, "label"))
        .unwrap_or("")
        .to_string();
    let x_title = x_axis
        .and_then(|m| attr_str_opt_from(m, "label"))
        .unwrap_or("")
        .to_string();
    let mut y_min = y_axis.and_then(|m| mermaid_attr_f64(m, "min"));
    let mut y_max = y_axis.and_then(|m| mermaid_attr_f64(m, "max"));
    let all_values: Vec<f64> = series
        .iter()
        .flat_map(|(_, values)| values.iter().copied())
        .filter(|v| v.is_finite())
        .collect();
    if y_min.is_none() {
        y_min = all_values.iter().copied().fold(None::<f64>, |acc, v| {
            Some(match acc {
                Some(a) => a.min(v),
                None => v,
            })
        });
    }
    if y_max.is_none() {
        y_max = all_values.iter().copied().fold(None::<f64>, |acc, v| {
            Some(match acc {
                Some(a) => a.max(v),
                None => v,
            })
        });
    }
    let y_min = y_min.unwrap_or(0.0);
    let y_max = y_max.unwrap_or(1.0);
    let width = 700.0f64;
    let height = 500.0f64;
    let label_font_size = 14.0f64;
    let label_padding = 5.0f64;
    let tick_length = 5.0f64;
    let tick_width = 2.0f64;
    let axis_line_width = 2.0f64;
    let axis_title_font_size = 16.0f64;
    let axis_title_padding = 5.0f64;
    let title_font_size = 20.0f64;
    let title_padding = 10.0f64;
    let plot_reserved_percent = 50.0f64;
    let mut available_width = width;
    let mut available_height = height;
    let mut chart_width = (width * plot_reserved_percent / 100.0).floor();
    let mut chart_height = (height * plot_reserved_percent / 100.0).floor();
    available_width -= chart_width;
    available_height -= chart_height;
    let title_height = if title.is_empty() {
        0.0
    } else {
        mermaid_browser_line_height(title_font_size) + 2.0 * title_padding
    };
    let plot_y = title_height;
    available_height -= title_height;
    let x_label_width_max = categories
        .iter()
        .map(|label| mermaid_browser_text_width(label, label_font_size))
        .fold(0.0f64, f64::max);
    let x_label_height_max = categories
        .iter()
        .map(|_| mermaid_browser_line_height(label_font_size))
        .fold(0.0f64, f64::max);
    let mut x_available_height = available_height;
    let mut x_show_axis_line = false;
    if x_show_axis_line || x_available_height > axis_line_width {
        x_show_axis_line = true;
        x_available_height -= axis_line_width;
    }
    let max_padding_x = 0.2 * available_width;
    let x_outer_padding = (x_label_width_max / 2.0).min(max_padding_x);
    let x_label_height_required = x_label_height_max + 2.0 * label_padding;
    let x_show_label = x_label_height_required <= x_available_height;
    if x_show_label {
        x_available_height -= x_label_height_required;
    }
    let x_show_tick = x_available_height >= tick_length;
    if x_show_tick {
        x_available_height -= tick_length;
    }
    let x_show_title = !x_title.is_empty();
    let mut x_title_height = 0.0f64;
    if x_show_title {
        let title_h = mermaid_browser_line_height(axis_title_font_size);
        let height_required = title_h + 2.0 * axis_title_padding;
        if height_required <= x_available_height {
            x_available_height -= height_required;
            x_title_height = title_h;
        }
    }
    let x_axis_height = available_height - x_available_height;
    let _ = x_title_height;
    available_height -= x_axis_height;
    let y_ticks = mermaid_d3_ticks(y_min, y_max, 10.0);
    let y_tick_labels: Vec<String> = y_ticks.iter().map(|v| mermaid_format_tick(*v)).collect();
    let y_label_width_max = y_tick_labels
        .iter()
        .map(|label| mermaid_browser_text_width(label, label_font_size))
        .fold(0.0f64, f64::max);
    let y_label_height_max = y_tick_labels
        .iter()
        .map(|_| mermaid_browser_line_height(label_font_size))
        .fold(0.0f64, f64::max);
    let mut y_available_width = available_width;
    let mut y_show_axis_line = false;
    if y_available_width > axis_line_width {
        y_show_axis_line = true;
        y_available_width -= axis_line_width;
    }
    let max_padding_y = 0.2 * available_height;
    let y_outer_padding = (y_label_height_max / 2.0).min(max_padding_y);
    let y_label_width_required = y_label_width_max + 2.0 * label_padding;
    let y_show_label = y_label_width_required <= y_available_width;
    if y_show_label {
        y_available_width -= y_label_width_required;
    }
    let y_show_tick = y_available_width >= tick_length;
    if y_show_tick {
        y_available_width -= tick_length;
    }
    let mut y_show_title = false;
    let mut y_title_height = 0.0f64;
    if !y_title.is_empty() {
        let title_h = mermaid_browser_line_height(axis_title_font_size);
        let width_required = title_h + 2.0 * axis_title_padding;
        y_title_height = title_h;
        if width_required <= y_available_width {
            y_available_width -= width_required;
            y_show_title = true;
        }
    }
    let plot_x = available_width - y_available_width;
    available_width -= plot_x;
    if available_width > 0.0 {
        chart_width += available_width;
    }
    if available_height > 0.0 {
        chart_height += available_height;
    }
    let x_range = [plot_x, plot_x + chart_width];
    let y_range = [plot_y, plot_y + chart_height];
    let category_count = categories.len();
    let band_positions = |outer: f64| -> Vec<f64> {
        let r0 = x_range[0] + outer;
        let r1 = x_range[1] - outer;
        let n = category_count as f64;
        let padding_inner = 1.0f64;
        let padding_outer = 0.0f64;
        let step = (r1 - r0) / (n - padding_inner + padding_outer * 2.0).max(1.0);
        let start = r0 + (r1 - r0 - step * (n - padding_inner)) * 0.5;
        (0..category_count)
            .map(|i| start + i as f64 * step)
            .collect()
    };
    let mut outer = x_outer_padding;
    let mut x_tick_distance =
        ((x_range[0] + outer) - (x_range[1] - outer)).abs() / category_count as f64;
    let has_bars = series.iter().any(|(kind, _)| kind == "bar");
    if has_bars && 0.7 * x_tick_distance > outer * 2.0 {
        outer = (0.7 * x_tick_distance / 2.0).floor();
        x_tick_distance =
            ((x_range[0] + outer) - (x_range[1] - outer)).abs() / category_count as f64;
    }
    let x_positions = band_positions(outer);
    let bar_width = if has_bars {
        (outer * 2.0).min(x_tick_distance) * (1.0 - 0.05)
    } else {
        0.0
    };
    let y_domain_max = y_max;
    let y_domain_min = y_min;
    let y_r0 = y_range[0] + y_outer_padding;
    let y_r1 = y_range[1] - y_outer_padding;
    let y_position = |value: f64| -> f64 {
        mermaid_d3_scale_linear(value, y_domain_max, y_domain_min, y_r0, y_r1)
    };
    let palette = [
        colors::C1,
        colors::C66,
        colors::C67,
        colors::C68,
        colors::C69,
        colors::C70,
        colors::C71,
        colors::C72,
        colors::C73,
        colors::C74,
    ];
    for (series_index, (kind, values)) in series.iter().enumerate() {
        let color = palette[if series_index == 0 {
            0
        } else {
            series_index % palette.len()
        }];
        if kind == "bar" {
            for (index, value) in values.iter().enumerate() {
                if index >= x_positions.len() || !value.is_finite() {
                    continue;
                }
                let center = x_positions[index];
                let y = y_position(*value);
                mermaid_emit_rect(
                    builder,
                    format!("xy-bar-{series_index}-{index}"),
                    center - bar_width / 2.0,
                    y,
                    bar_width,
                    plot_y + chart_height - y,
                    color,
                    color,
                    0.0,
                );
            }
        } else {
            let mut segments = Vec::new();
            for (index, value) in values.iter().enumerate() {
                if index >= x_positions.len() || !value.is_finite() {
                    continue;
                }
                let x = x_positions[index];
                let y = y_position(*value);
                segments.push(PathSegment::new(
                    if segments.is_empty() { 'M' } else { 'L' },
                    vec![x, y],
                ));
            }
            if segments.len() >= 2 {
                mermaid_emit_path(
                    builder,
                    format!("xy-line-{series_index}"),
                    &segments,
                    color,
                    2.0,
                );
            }
        }
    }
    let bottom_axis_y = plot_y + chart_height;
    let axis_line_y = bottom_axis_y + axis_line_width / 2.0;
    mermaid_emit_line(
        builder,
        "xy-x-axis-line".to_string(),
        x_range[0],
        axis_line_y,
        x_range[1],
        axis_line_y,
        colors::C33,
        tick_width,
    );
    if x_show_tick {
        let tick_y = bottom_axis_y
            + if x_show_axis_line {
                axis_line_width
            } else {
                0.0
            };
        for (index, x) in x_positions.iter().enumerate() {
            mermaid_emit_line(
                builder,
                format!("xy-x-tick-{index}"),
                *x,
                tick_y,
                *x,
                tick_y + tick_length,
                colors::C33,
                tick_width,
            );
        }
    }
    let y_axis_x = plot_x - axis_line_width / 2.0;
    mermaid_emit_line(
        builder,
        "xy-y-axis-line".to_string(),
        y_axis_x,
        y_range[0],
        y_axis_x,
        y_range[1],
        colors::C33,
        tick_width,
    );
    if y_show_tick {
        let tick_x = plot_x
            - if y_show_axis_line {
                axis_line_width
            } else {
                0.0
            };
        for (index, tick) in y_ticks.iter().enumerate() {
            let y = y_position(*tick);
            mermaid_emit_line(
                builder,
                format!("xy-y-tick-{index}"),
                tick_x,
                y,
                tick_x - tick_length,
                y,
                colors::C33,
                tick_width,
            );
        }
    }
    if !title.is_empty() {
        mermaid_emit_text(
            builder,
            "xy-title".to_string(),
            width / 2.0,
            title_height / 2.0,
            &title,
            "middle",
            title_font_size,
            colors::C33,
        );
    }
    if x_show_label {
        for (index, (label, x)) in categories.iter().zip(x_positions.iter()).enumerate() {
            mermaid_emit_text(
                builder,
                format!("xy-x-label-{index}"),
                *x,
                bottom_axis_y + label_padding + tick_length + axis_line_width,
                label,
                "middle",
                label_font_size,
                colors::C33,
            );
        }
    }
    if y_show_label {
        let label_x = plot_x - label_padding - tick_length - axis_line_width;
        for (index, (label, tick)) in y_tick_labels.iter().zip(y_ticks.iter()).enumerate() {
            mermaid_emit_text(
                builder,
                format!("xy-y-label-{index}"),
                label_x,
                y_position(*tick),
                label,
                "end",
                label_font_size,
                colors::C33,
            );
        }
    }
    if !x_title.is_empty() {
        mermaid_emit_text(
            builder,
            "xy-x-title".to_string(),
            x_range[0] + (x_range[1] - x_range[0]) / 2.0,
            plot_y + chart_height + x_axis_height - axis_title_padding,
            &x_title,
            "middle",
            axis_title_font_size,
            colors::C33,
        );
    }
    if y_show_title {
        mermaid_emit_text(
            builder,
            "xy-y-title".to_string(),
            axis_title_padding,
            y_range[0] + y_title_height / 2.0,
            &y_title,
            "middle",
            axis_title_font_size,
            colors::C33,
        );
    }
    Some(ContentLayout {
        width,
        height,
        exact_canvas: Some((width, height)),
        view_box: None,
        suppress_background: false,
    })
}

fn mermaid_pie_value(value: f64) -> String {
    let sanitized = if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    };
    let rounded = (sanitized * 100.0).round() / 100.0;
    if (rounded - rounded.round()).abs() < 0.001 {
        format!("{:.0}", rounded)
    } else {
        format!("{:.2}", rounded)
    }
}

fn mermaid_pie_chart(op: &Operation, builder: &mut DrawBuilder) -> Option<ContentLayout> {
    let chart = attr_dict(op, "chart")?;
    let slices_attr = mermaid_attr_array(chart, "slices")?;
    let mut slices: Vec<(String, f64)> = Vec::new();
    for item in slices_attr {
        let map = match item {
            Attr::Dict(map) => map,
            _ => continue,
        };
        let label = attr_str_opt_from(map, "label")?.to_string();
        let value = mermaid_attr_f64(map, "value")?;
        slices.push((label, value));
    }
    if slices.is_empty() {
        return None;
    }
    let show_data = mermaid_attr_bool(chart, "showData").unwrap_or(false);
    let title = attr_str_opt(op, "title").unwrap_or("").to_string();
    let margin = 40.0f64;
    let legend_rect_size = 18.0f64;
    let legend_spacing = 4.0f64;
    let height = 450.0f64;
    let pie_width = height;
    let outer_stroke_width = 2.0f64;
    let radius = pie_width.min(height) / 2.0 - margin;
    let center_x = pie_width / 2.0;
    let center_y = height / 2.0;
    let text_position = 0.75f64;
    let palette = [
        colors::C1,
        colors::C2,
        colors::C75,
        colors::C76,
        colors::C77,
        colors::C78,
        colors::C79,
        colors::C80,
        colors::C81,
        colors::C82,
        colors::C83,
        colors::C84,
    ];
    let total: f64 = slices.iter().map(|(_, v)| v.max(0.0)).sum();
    let fallback_total = slices.len() as f64;
    let total = if total > 0.0 { total } else { fallback_total };
    let mut order: Vec<usize> = (0..slices.len()).collect();
    order.sort_by(|&a, &b| {
        let av = if total == fallback_total && slices.iter().all(|(_, v)| *v <= 0.0) {
            1.0
        } else {
            slices[a].1.max(0.0)
        };
        let bv = if total == fallback_total && slices.iter().all(|(_, v)| *v <= 0.0) {
            1.0
        } else {
            slices[b].1.max(0.0)
        };
        bv.partial_cmp(&av)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.cmp(&b))
    });
    let mut label_colors: BTreeMap<String, String> = BTreeMap::new();
    let mut color_index = 0usize;
    let mut arcs: Vec<(String, f64, f64, f64, String)> = Vec::new();
    let mut angle = 0.0f64;
    for index in order {
        let (label, value) = &slices[index];
        let val = if total == fallback_total && slices.iter().all(|(_, v)| *v <= 0.0) {
            1.0
        } else {
            value.max(0.0)
        };
        let span = val / total * std::f64::consts::TAU;
        let color = if let Some(existing) = label_colors.get(label) {
            existing.clone()
        } else {
            let color = palette[color_index % palette.len()].to_string();
            color_index += 1;
            label_colors.insert(label.clone(), color.clone());
            color
        };
        arcs.push((label.clone(), val, angle, angle + span, color));
        angle += span;
    }
    let group_start = builder.children.len();
    mermaid_emit_circle(
        builder,
        "pie-outer-circle".to_string(),
        0.0,
        0.0,
        radius + outer_stroke_width / 2.0,
        "none",
        colors::C19,
        outer_stroke_width,
    );
    let round3 = |value: f64| (value * 1000.0).round() / 1000.0;
    for (slice_index, (label, value, start, end, color)) in arcs.iter().enumerate() {
        let x0 = radius * start.sin();
        let y0 = -radius * start.cos();
        let x1 = radius * end.sin();
        let y1 = -radius * end.cos();
        let large_arc = if (end - start).abs() > std::f64::consts::PI {
            1.0
        } else {
            0.0
        };
        let segments = [
            PathSegment::new('M', vec![round3(x0), round3(y0)]),
            PathSegment::new(
                'A',
                vec![radius, radius, 0.0, large_arc, 1.0, round3(x1), round3(y1)],
            ),
            PathSegment::new('L', vec![0.0, 0.0]),
            PathSegment::new('Z', vec![]),
        ];
        let group_start = builder.children.len();
        let mut path_op = Operation::new("draw.path")
            .with_attr("id", Attr::str(format!("pie-slice-{slice_index}")))
            .with_attr("d", drawing_ir::path::encode(&segments))
            .with_attr(
                "fill",
                Attr::dict([
                    ("kind", Attr::str("solid")),
                    ("color", Attr::str(color.clone())),
                ]),
            )
            .with_attr(
                "stroke",
                Attr::dict([
                    ("color", Attr::str(colors::C19)),
                    ("width", Attr::float(2.0)),
                ]),
            );
        path_op.span = None;
        builder.push(path_op, "draw.path");
        let _ = builder.group_since(
            group_start,
            format!("pie-slice-group-{slice_index}"),
            Some(0.7),
            false,
        );
        let percent = if total > 0.0 {
            (value / total * 100.0).round()
        } else {
            0.0
        };
        let mid = (start + end) / 2.0;
        let label_radius = radius * text_position;
        let lx = label_radius * mid.sin();
        let ly = -label_radius * mid.cos();
        mermaid_emit_text(
            builder,
            format!("pie-slice-label-{slice_index}"),
            lx,
            ly,
            &format!("{percent:.0}%"),
            "middle",
            17.0,
            colors::C0,
        );
        let _ = label;
    }
    if !title.is_empty() {
        mermaid_emit_text(
            builder,
            "pie-title".to_string(),
            0.0,
            -(height - 50.0) / 2.0,
            &title,
            "middle",
            25.0,
            colors::C19,
        );
    }
    let legend_count = slices.len();
    let legend_item_height = legend_rect_size + legend_spacing;
    let offset = legend_item_height * legend_count as f64 / 2.0;
    let mut longest_text_width = 0.0f64;
    let legend_labels: Vec<String> = slices
        .iter()
        .map(|(label, value)| {
            if show_data {
                format!("{label} [{}]", mermaid_pie_value(*value))
            } else {
                label.clone()
            }
        })
        .collect();
    for text in &legend_labels {
        longest_text_width = longest_text_width.max(mermaid_browser_text_width(text, 17.0));
    }
    let total_width = pie_width + margin + legend_rect_size + legend_spacing + longest_text_width;
    for (index, (label, text)) in slices
        .iter()
        .map(|(label, _)| label)
        .zip(legend_labels.iter())
        .enumerate()
    {
        let x = 216.0;
        let y = index as f64 * legend_item_height - offset;
        let color = label_colors
            .get(label)
            .cloned()
            .unwrap_or_else(|| palette[0].to_string());
        mermaid_emit_rect(
            builder,
            format!("pie-legend-rect-{index}"),
            x,
            y,
            legend_rect_size,
            legend_rect_size,
            &color,
            &color,
            1.0,
        );
        mermaid_emit_text(
            builder,
            format!("pie-legend-text-{index}"),
            x + legend_rect_size + legend_spacing,
            y + legend_rect_size - legend_spacing,
            text,
            "start",
            17.0,
            colors::C19,
        );
    }
    let children: Vec<Operation> = builder.children.drain(group_start..).collect();
    let mut pie_group = Operation::new("draw.group")
        .with_attr("id", Attr::str("pie-root"))
        .with_attr(
            "transform",
            Attr::dict([(
                "translate",
                Attr::Array(vec![Attr::float(center_x), Attr::float(center_y)]),
            )]),
        )
        .with_region(children);
    pie_group.span = None;
    builder.push(pie_group, "draw.group");
    Some(ContentLayout {
        width: total_width,
        height,
        exact_canvas: Some((total_width, height)),
        view_box: None,
        suppress_background: false,
    })
}

pub(crate) fn materialize(ops: &[&Operation], builder: &mut DrawBuilder) -> Option<ContentLayout> {
    if let Some(layout) = super::sequence::materialize(ops, builder) {
        return Some(layout);
    }
    if let Some(packet_op) = ops.iter().find(|op| op.name == "mermaid.packet") {
        if let Some(layout) = mermaid_packet_chart(packet_op, ops, builder) {
            return Some(layout);
        }
    }
    let chart_op = ops.iter().find(|op| op.name == "diagram.chart")?;
    let kind = attr_str_opt(chart_op, "chart_kind")?;
    match kind {
        "quadrant" => mermaid_quadrant_chart(chart_op, builder),
        "xy" => mermaid_xy_chart(chart_op, builder),
        "pie" => mermaid_pie_chart(chart_op, builder),
        "journey" => mermaid_journey_chart(chart_op, builder),
        "timeline" => mermaid_timeline_chart(chart_op, builder),
        "gantt" => mermaid_gantt_chart(chart_op, builder),
        "git" => mermaid_gitgraph_chart(chart_op, builder),
        "sankey" => mermaid_sankey_chart(chart_op, builder),
        "block" => mermaid_block_chart(chart_op, builder),
        "kanban" => mermaid_kanban_chart(chart_op, builder),
        "c4" => mermaid_c4_chart(chart_op, builder),
        _ => None,
    }
}
