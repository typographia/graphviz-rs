use crate::dialect::plantuml::creole::{self, CreoleSize, CreoleSpan};
use crate::dialect::style::{
    PLANTUML_PROFILE_ACTIVATION, PLANTUML_PROFILE_BACKGROUND, PLANTUML_PROFILE_BLACK,
    PLANTUML_PROFILE_BLUE, PLANTUML_PROFILE_DARK, PLANTUML_PROFILE_FILE_BODY,
    PLANTUML_PROFILE_FILE_DETAIL, PLANTUML_PROFILE_FILE_FOLD, PLANTUML_PROFILE_FOLDER_BACK,
    PLANTUML_PROFILE_FOLDER_FRONT, PLANTUML_PROFILE_GRAY, PLANTUML_PROFILE_GROUP,
    PLANTUML_PROFILE_INK, PLANTUML_PROFILE_LIFELINE, PLANTUML_PROFILE_MAROON,
    PLANTUML_PROFILE_PANEL, PLANTUML_PROFILE_RED,
};
use crate::dialect_profile::{DialectProfile, DialectTextMetrics};
use crate::frontends::common::DrawBuilder;
use drawing_ir::text_metrics::MemoizedMetrics;
use drawing_ir::{Attr, Module, Operation};
use std::collections::BTreeMap;

struct Extension<'a> {
    kind: &'a str,
    source: &'a str,
}

fn extension<'a>(ops: &[&'a Operation]) -> Option<Extension<'a>> {
    for op in ops {
        if op.name != "plantuml.extension" {
            continue;
        }
        let Some(Attr::Dict(map)) = op.attrs.get("extension") else {
            continue;
        };
        let kind = match map.get("kind") {
            Some(Attr::Str(kind)) => kind.as_str(),
            _ => continue,
        };
        let source = match map.get("source") {
            Some(Attr::Str(source)) => source.as_str(),
            _ => "",
        };
        return Some(Extension { kind, source });
    }
    None
}

fn text_width(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    text: &str,
    family: &str,
    size: f64,
    bold: bool,
    italic: bool,
) -> f64 {
    metrics
        .inner()
        .measure_with_family(text, family, size, bold, italic)
        .width
}

fn font_ascent(
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    family: &str,
    size: f64,
    bold: bool,
    italic: bool,
) -> f64 {
    metrics
        .inner()
        .measure_with_family("", family, size, bold, italic)
        .ascent
}

fn canvas_dim(raw: f64) -> f64 {
    if raw.is_finite() && raw > 0.0 {
        ((raw + 1.0) as i32).max(10) as f64
    } else {
        10.0
    }
}

fn points_attr(points: &[(f64, f64)]) -> Attr {
    Attr::Array(
        points
            .iter()
            .flat_map(|(x, y)| [Attr::float(*x), Attr::float(*y)])
            .collect(),
    )
}

fn path_d(segments: &[char], values: &[f64]) -> String {
    let mut out = String::new();
    let mut index = 0usize;
    for cmd in segments {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push(*cmd);
        let count = match cmd {
            'M' | 'L' | 'T' => 2,
            'C' => 6,
            _ => 0,
        };
        for _ in 0..count {
            if let Some(v) = values.get(index) {
                out.push(' ');
                out.push_str(&format!("{v}"));
                index += 1;
            }
        }
    }
    out
}

fn line_geometry(
    builder: &mut DrawBuilder,
    id: String,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    stroke: &str,
    width: f64,
) {
    let mut geometry = BTreeMap::new();
    geometry.insert("shape".to_string(), Attr::str("line"));
    geometry.insert("points".to_string(), points_attr(&[(x1, y1), (x2, y2)]));
    builder.shape_geometry_styled(id, geometry, "none", stroke, width, &[]);
}

fn polygon_fill_geometry(builder: &mut DrawBuilder, id: String, d: String, fill: &str) {
    let mut geometry = BTreeMap::new();
    geometry.insert("shape".to_string(), Attr::str("path"));
    geometry.insert("d".to_string(), Attr::str(d));
    builder.shape_geometry_styled(id, geometry, fill, "none", 0.0, &[]);
}

fn path_geometry(builder: &mut DrawBuilder, id: String, d: String, stroke: &str, width: f64) {
    let mut geometry = BTreeMap::new();
    geometry.insert("shape".to_string(), Attr::str("path"));
    geometry.insert("d".to_string(), Attr::str(d));
    builder.shape_geometry_styled(id, geometry, "none", stroke, width, &[]);
}

fn rounded_rect(
    builder: &mut DrawBuilder,
    id: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    rx: f64,
    ry: f64,
    fill: &str,
    stroke: &str,
    stroke_width: f64,
) {
    let mut geometry = BTreeMap::new();
    geometry.insert("shape".to_string(), Attr::str("rect"));
    geometry.insert("x".to_string(), Attr::float(x));
    geometry.insert("y".to_string(), Attr::float(y));
    geometry.insert("width".to_string(), Attr::float(width));
    geometry.insert("height".to_string(), Attr::float(height));
    geometry.insert("rx".to_string(), Attr::float(rx));
    geometry.insert("ry".to_string(), Attr::float(ry));
    builder.shape_geometry_styled(id, geometry, fill, stroke, stroke_width, &[]);
}

pub(crate) fn materialize_text_profile(
    op: &Operation,
    profile: DialectProfile,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    if profile != DialectProfile::PlantUml {
        return None;
    }
    let kind = op_str(op, "text_kind")?.trim().to_ascii_lowercase();
    let id = op_str(op, "id").unwrap_or("text");
    let content = op_str(op, "content").unwrap_or("");
    let metrics = profile.metrics();
    match kind.as_str() {
        "math" | "latex" => {
            let display = content.trim().replace(' ', "\u{a0}");
            let measure = metrics.measure_with_family(&display, "Monospaced", 14.0, false, false);
            let layout_w = 5.0 + measure.width + 1.0;
            let layout_h = 5.0 + measure.height - 1.0;
            let _ = builder.text_styled(
                format!("plantuml-text:{id}"),
                5.0,
                5.0 + measure.ascent,
                &[display],
                "start",
                14.0,
                PLANTUML_PROFILE_BLACK,
                Some("monospace"),
                false,
            );
            Some((
                ((layout_w + 1.0) as i32 as f64).max(10.0),
                ((layout_h + 1.0) as i32 as f64).max(10.0),
            ))
        }
        "def" => {
            let display = content.trim();
            let measure = metrics.measure_with_family(display, "SansSerif", 14.0, false, false);
            let layout_w = measure.width + 1.0;
            let layout_h = measure.height - 1.0;
            let _ = builder.text_styled(
                format!("plantuml-text:{id}"),
                0.0,
                measure.ascent,
                &[display.to_string()],
                "start",
                14.0,
                PLANTUML_PROFILE_BLACK,
                Some("sans-serif"),
                false,
            );
            Some((
                ((layout_w + 1.0) as i32 as f64).max(10.0),
                ((layout_h + 1.0) as i32 as f64).max(10.0),
            ))
        }
        "creole" => {
            let bullet_radius = 2.5;
            let bullet_dim_w = 12.0;
            let bullet_dim_h = 5.0;
            let bullet_starting_altitude = -5.0;
            let bullet_dx = 3.0;
            let text_limit_footprint = 1.5;
            let mut y_top = 0.0f64;
            let mut max_x = 0.0f64;
            let mut max_y = 0.0f64;
            let mut index = 0usize;
            for line in content.lines() {
                let t = line.trim();
                if t.is_empty() {
                    continue;
                }
                let heading_level = t.chars().take_while(|&c| c == '=').count();
                if heading_level > 0 && heading_level <= 5 {
                    let text = t[heading_level..].trim();
                    if text.is_empty() {
                        continue;
                    }
                    let fs = match heading_level {
                        1 => 18.0,
                        2 => 16.0,
                        _ => 14.0,
                    };
                    let measure = metrics.measure_with_family(text, "Serif", fs, true, false);
                    let baseline = y_top + measure.ascent;
                    let _ = builder.text_styled(
                        format!("plantuml-creole:{id}:{index}"),
                        0.0,
                        baseline,
                        &[text.to_string()],
                        "start",
                        fs,
                        PLANTUML_PROFILE_BLACK,
                        Some("Serif"),
                        true,
                    );
                    max_x = max_x.max(measure.width);
                    max_y = max_y.max(baseline + text_limit_footprint);
                    y_top += measure.height;
                    index += 1;
                    continue;
                }
                let bullet_level = t.chars().take_while(|&c| c == '*').count();
                if bullet_level > 0 {
                    let text = t[bullet_level..].trim();
                    let measure = metrics.measure_with_family(text, "Serif", 14.0, false, false);
                    let bullet_atom_y =
                        y_top + measure.height - (bullet_dim_h - bullet_starting_altitude);
                    let cx = bullet_dx + bullet_radius;
                    let cy = bullet_atom_y + bullet_radius;
                    let baseline = y_top + measure.ascent;
                    builder.shape_typed(
                        format!("plantuml-bullet:{id}:{index}"),
                        "ellipse",
                        cx - bullet_radius,
                        cy - bullet_radius,
                        bullet_radius * 2.0,
                        bullet_radius * 2.0,
                        PLANTUML_PROFILE_BLACK,
                        "none",
                        0.0,
                    );
                    let _ = builder.text_styled(
                        format!("plantuml-creole:{id}:{index}"),
                        bullet_dim_w,
                        baseline,
                        &[text.to_string()],
                        "start",
                        14.0,
                        PLANTUML_PROFILE_BLACK,
                        Some("Serif"),
                        false,
                    );
                    max_x = max_x.max(bullet_dim_w + measure.width);
                    max_y = max_y
                        .max(baseline + text_limit_footprint)
                        .max(bullet_atom_y + bullet_dim_h - 1.0);
                    y_top += measure.height;
                    index += 1;
                    continue;
                }
                let measure = metrics.measure_with_family(t, "Serif", 14.0, false, false);
                let baseline = y_top + measure.ascent;
                let _ = builder.text_styled(
                    format!("plantuml-creole:{id}:{index}"),
                    0.0,
                    baseline,
                    &[t.to_string()],
                    "start",
                    14.0,
                    PLANTUML_PROFILE_BLACK,
                    Some("Serif"),
                    false,
                );
                max_x = max_x.max(measure.width);
                max_y = max_y.max(baseline + text_limit_footprint);
                y_top += measure.height;
                index += 1;
            }
            let layout_w = max_x + 1.0;
            let layout_h = max_y + 1.0;
            Some((
                ((layout_w + 1.0) as i32 as f64).max(10.0),
                ((layout_h + 1.0) as i32 as f64).max(10.0),
            ))
        }
        _ => None,
    }
}

pub(crate) fn materialize_unsupported_release_profile(
    ops: &[&Operation],
    profile: DialectProfile,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    if profile != DialectProfile::PlantUml {
        return None;
    }
    let kind = ops.iter().find_map(|op| {
        if op.name != "plantuml.extension" {
            return None;
        }
        let map = op_dict(op, "extension")?;
        dict_str(map, "kind")
    })?;
    if kind != "project" {
        return None;
    }
    let lines = [
        (
            "Diagram not supported by this release of PlantUML",
            true,
            "plantuml-unsupported-title",
        ),
        (
            "PlantUML version 1.2026.2 / bb8550d [2026-02-27 17:45:29 UTC]",
            false,
            "plantuml-unsupported-version",
        ),
        ("License GPL", false, "plantuml-unsupported-license"),
    ];
    let dm = metrics.inner();
    let base = dm.measure_with_family("", "SansSerif", 12.0, false, false);
    let x = 5.0;
    let mut max_right = 0.0f64;
    for (index, (text, bold, id)) in lines.iter().enumerate() {
        let measure = dm.measure_with_family(text, "SansSerif", 12.0, *bold, false);
        max_right = max_right.max(x + measure.width);
        let baseline = x + base.ascent + (base.ascent + (base.height - base.ascent)) * index as f64;
        let _ = builder.text_styled(
            (*id).to_string(),
            x,
            baseline,
            &[(*text).to_string()],
            "start",
            12.0,
            PLANTUML_PROFILE_BLACK,
            Some("sans-serif"),
            *bold,
        );
    }
    let last_baseline = x + base.ascent + (base.ascent + (base.height - base.ascent)) * 2.0;
    let width = (max_right + 1.0).ceil().max(10.0);
    let height = (last_baseline + (base.height - base.ascent))
        .ceil()
        .max(10.0);
    Some((width, height))
}

pub(crate) fn materialize_title_profile(
    ops: &[&Operation],
    profile: DialectProfile,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    if profile != DialectProfile::PlantUml {
        return None;
    }
    if ops.iter().any(|op| {
        matches!(
            op.name.as_str(),
            "diagram.node"
                | "diagram.cluster"
                | "diagram.edge"
                | "diagram.text"
                | "diagram.table"
                | "diagram.chart"
        )
    }) {
        return None;
    }
    if let Some(extension) = ops.iter().find(|op| op.name == "plantuml.extension") {
        let map = op_dict(extension, "extension")?;
        if dict_str(map, "diagram_kind") == Some("dot") {
            return Some((100.0, 100.0));
        }
    }
    let metadata = ops
        .iter()
        .find(|op| op.name == "plantuml.metadata")
        .and_then(|op| op_dict(op, "metadata"))?;
    let title = dict_str(metadata, "title")?;
    let lines: Vec<String> = title.split('\n').map(str::to_string).collect();
    let metrics = profile.metrics();
    let mut max_w = 0.0f64;
    let mut line_h = 0.0f64;
    for line in &lines {
        let m = metrics.measure_with_family(line, "SansSerif", 14.0, true, false);
        max_w = max_w.max(m.width);
        line_h = m.height;
    }
    let text_h = line_h * lines.len().max(1) as f64;
    let bordered_w = max_w + 2.0 * 5.0 + 1.0;
    let bordered_h = text_h + 2.0 * 5.0 + 1.0;
    let title_w = bordered_w + 2.0 * 5.0;
    let title_h = bordered_h + 2.0 * 5.0;
    let canvas_w = ((title_w + 1.0 + 5.0) as i32 as f64 + 1.0).max(10.0);
    let canvas_h = ((title_h + 1.0 + 5.0) as i32 as f64 + 1.0).max(10.0);
    let ascent = metrics
        .measure_with_family("", "SansSerif", 14.0, true, false)
        .ascent;
    let _ = builder.text_styled(
        "plantuml-title".to_string(),
        10.0,
        5.0 + 5.0 + ascent,
        &lines,
        "start",
        14.0,
        PLANTUML_PROFILE_BLACK,
        Some("sans-serif"),
        true,
    );
    Some((canvas_w, canvas_h))
}

fn op_str<'a>(op: &'a Operation, key: &str) -> Option<&'a str> {
    match op.attrs.get(key) {
        Some(Attr::Str(value)) => Some(value.as_str()),
        _ => None,
    }
}

fn op_dict<'a>(op: &'a Operation, key: &str) -> Option<&'a BTreeMap<String, Attr>> {
    match op.attrs.get(key) {
        Some(Attr::Dict(map)) => Some(map),
        _ => None,
    }
}

fn dict_str<'a>(map: &'a BTreeMap<String, Attr>, key: &str) -> Option<&'a str> {
    match map.get(key) {
        Some(Attr::Str(value)) => Some(value.as_str()),
        _ => None,
    }
}

#[path = "ebnf/mod.rs"]
mod ebnf;

#[path = "json/mod.rs"]
mod json;

#[path = "salt/mod.rs"]
mod salt;

#[path = "nwdiag/mod.rs"]
mod nwdiag;

#[path = "mindmap/mod.rs"]
mod mindmap;

#[path = "timing/mod.rs"]
mod timing;

#[path = "extensions.rs"]
mod extensions;

#[path = "hand.rs"]
mod hand;

#[path = "activity.rs"]
mod activity;

#[path = "graph.rs"]
mod graph;

#[path = "sequence.rs"]
mod sequence;

pub(crate) use activity::materialize_activity_actions;
pub(crate) use activity::materialize_activity_profile;
pub(crate) use activity::split_activity_cell_lines;
pub(crate) use extensions::fmt4;
pub(crate) use extensions::materialize_extension_profile;
pub(crate) use graph::materialize_graph_profile;
pub(crate) use sequence::materialize_sequence_profile;

pub(crate) fn materialize_non_graph_profile(
    ops: &[&Operation],
    profile: DialectProfile,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    materialize_extension_profile(ops, metrics, builder)
        .or_else(|| materialize_unsupported_release_profile(ops, profile, metrics, builder))
        .or_else(|| materialize_title_profile(ops, profile, builder))
}

pub(crate) fn materialize_custom_canvas(
    profile: DialectProfile,
    ops: &[&Operation],
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    builder: &mut DrawBuilder,
    layout_clusters_empty: bool,
    layout_node_count: usize,
    layout_edge_count: usize,
) -> Option<(f64, f64)> {
    if profile != DialectProfile::PlantUml {
        return None;
    }
    if let Some(canvas) = materialize_activity_profile(ops, metrics, builder) {
        return Some(canvas);
    }
    if let Some(canvas) = materialize_sequence_profile(ops, metrics, builder) {
        return Some(canvas);
    }
    if layout_clusters_empty {
        let node_list: Vec<&Operation> = ops
            .iter()
            .copied()
            .filter(|op| op.name == "diagram.node")
            .collect();
        if node_list.len() == layout_node_count {
            return materialize_graph_profile(
                ops,
                &node_list,
                layout_edge_count,
                metrics,
                builder,
            );
        }
    }
    None
}

pub(crate) fn materialize_non_graph_content(
    profile: DialectProfile,
    ops: &[&Operation],
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    builder: &mut DrawBuilder,
) -> Option<crate::dialect::emit::ContentLayout> {
    if profile != DialectProfile::PlantUml {
        return None;
    }
    let (w, h) = materialize_non_graph_profile(ops, profile, metrics, builder)?;
    Some(crate::dialect::emit::ContentLayout {
        width: w,
        height: h,
        exact_canvas: Some((w, h)),
        view_box: None,
        suppress_background: false,
    })
}

pub(crate) fn materialize_text_profile_content(
    profile: DialectProfile,
    op: &Operation,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    if profile == DialectProfile::PlantUml {
        materialize_text_profile(op, profile, builder)
    } else {
        None
    }
}

const PLANTUML_LINE_HEIGHT: f64 = 16.296875;

fn apply_plantuml_node_sizes(ops: &mut [Operation]) -> bool {
    let metrics = DialectProfile::PlantUml.metrics();
    let mut changed = false;
    for op in ops.iter_mut() {
        for region in op.regions.iter_mut() {
            changed |= apply_plantuml_node_sizes(&mut region.ops);
        }
        if op.name != "diagram.node" {
            continue;
        }
        let kind = op_str(op, "element_kind").unwrap_or("");
        if !matches!(kind, "actor" | "usecase" | "object") {
            continue;
        }
        let label = op_str(op, "label").unwrap_or("");
        let lines: Vec<&str> = label.split('\n').collect();
        let metrics_w = lines
            .iter()
            .map(|line| {
                metrics
                    .measure_with_family(line, "SansSerif", 14.0, false, false)
                    .width
            })
            .fold(0.0f64, f64::max);
        let line_count = lines.len().max(1) as f64;
        let (w, h) = if kind == "object" {
            (metrics_w + 14.0, PLANTUML_LINE_HEIGHT + 20.0)
        } else if kind == "actor" {
            (27.0f64.max(metrics_w), 60.0 + 15.85 * line_count)
        } else {
            let th = PLANTUML_LINE_HEIGHT * line_count;
            let alpha = (th / metrics_w.max(1.0)).clamp(0.2, 0.8);
            let scaled_h = th / alpha;
            let radius = (metrics_w * metrics_w + scaled_h * scaled_h).sqrt() / 2.0;
            (2.0 * radius + 6.0, 2.0 * radius * alpha + 6.0)
        };
        let size = Attr::dict([("width", Attr::float(w)), ("height", Attr::float(h))]);
        if op.attrs.get("size") != Some(&size) {
            op.attrs.insert("size".to_string(), size);
            changed = true;
        }
    }
    changed
}

pub(crate) fn layout_input_module(module: &Module) -> Option<Module> {
    let mut ops = module.ops.clone();
    let mut changed = apply_plantuml_node_sizes(&mut ops);
    let (sanitized, sanitized_changed) = super::super::sanitize_ops(&ops);
    changed |= sanitized_changed;
    changed.then(|| Module::new(sanitized))
}
