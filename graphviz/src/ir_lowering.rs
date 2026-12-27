//! Shared `diagram -> layout -> draw` lowering (T-080).
//!
//! Every text frontend parses into `diagram.*` (plus dialect feature ops),
//! then uses this single lowering: the shared layout-engine contract turns
//! the diagram module into a `LayoutResult`/`layout.*` module, and the shared
//! materializer emits a verified `draw.scene` from the semantic module plus
//! layout geometry.  Label sizes go through the shared `TextMetrics` service.

use crate::common::text_metrics::measure_label_lines;
#[cfg(any(
    feature = "text-d2",
    feature = "text-mermaid",
    feature = "text-plantuml"
))]
use crate::dialect::scene::DialectLayout;
use crate::dialect_profile::{DialectProfile, DialectTextMetrics, DialectTheme};
use crate::frontends::common::DrawBuilder;
use crate::gvc::Engine;
use crate::layout_algorithm::GraphvizAlgorithm;
use drawing_ir::layout_engine::{layout_diagram_module, layout_diagram_module_verified};
use drawing_ir::path::PathSegment;
use drawing_ir::semantics::{chart_info, table_info};
use drawing_ir::text_metrics::{FontSpec, MemoizedMetrics};
use drawing_ir::{Attr, FrontendError, Module, Operation, Type, VerifiedModule};
use drawing_ir::{LayoutEngineOptions, LayoutResult, Point, RankDir};
use std::collections::BTreeMap;
use std::fmt;

/// Structured failure from the shared diagram lowering.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiagramLoweringError {
    Layout(String),
    Draw(String),
    Render(String),
}

impl fmt::Display for DiagramLoweringError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DiagramLoweringError::Layout(message) => write!(f, "layout failed: {message}"),
            DiagramLoweringError::Draw(message) => {
                write!(f, "draw materialization failed: {message}")
            }
            DiagramLoweringError::Render(message) => write!(f, "SVG render failed: {message}"),
        }
    }
}

impl std::error::Error for DiagramLoweringError {}

impl DiagramLoweringError {
    pub fn into_frontend_error(self, frontend: &str) -> FrontendError {
        FrontendError::new(frontend, self.to_string())
    }
}

/// Artifacts produced by the shared lowering.
#[derive(Clone, Debug, PartialEq)]
pub struct LoweredDiagram {
    pub layout: LayoutResult,
    pub layout_module: Module,
    pub draw_module: Module,
}

/// Artifacts produced by the verified shared lowering.  `draw_module` carries
/// the one-time boundary verification proof so SVG rendering and frontend
/// materializers do not re-run the verifier on the same immutable module.
#[derive(Clone, Debug, PartialEq)]
pub struct VerifiedLoweredDiagram {
    pub layout: LayoutResult,
    pub layout_module: Module,
    pub draw_module: VerifiedModule<'static>,
}

/// Default engine for a compiled feature set: prefer the layered engines that
/// match the frontend profiles, then fall back to the Graphviz core engines.
pub fn default_layout_engine() -> Option<Engine> {
    for name in [
        "dagre",
        "tala",
        "dot",
        "neato",
        "fdp",
        "sfdp",
        "twopi",
        "circo",
        "osage",
        "patchwork",
        "layered",
        "elk-layered",
    ] {
        if let Some(engine) = Engine::parse(name) {
            return Some(engine);
        }
    }
    None
}

fn sanitize_attr(attr: &Attr) -> (Attr, bool) {
    match attr {
        Attr::Str(value) => {
            if value.chars().all(|ch| ch as u32 <= 0xFF) {
                (attr.clone(), false)
            } else {
                let sanitized: String = value
                    .chars()
                    .map(|ch| if ch as u32 <= 0xFF { ch } else { '?' })
                    .collect();
                (Attr::Str(sanitized), true)
            }
        }
        Attr::Array(items) => {
            let mut changed = false;
            let out = items
                .iter()
                .map(|item| {
                    let (value, did) = sanitize_attr(item);
                    changed |= did;
                    value
                })
                .collect();
            (Attr::Array(out), changed)
        }
        Attr::Dict(map) => {
            let mut changed = false;
            let out = map
                .iter()
                .map(|(key, value)| {
                    let (value, did) = sanitize_attr(value);
                    changed |= did;
                    (key.clone(), value)
                })
                .collect();
            (Attr::Dict(out), changed)
        }
        other => (other.clone(), false),
    }
}

fn sanitize_ops(ops: &[Operation]) -> (Vec<Operation>, bool) {
    let mut changed = false;
    let out = ops
        .iter()
        .map(|op| {
            let mut next = op.clone();
            let mut op_changed = false;
            next.attrs = next
                .attrs
                .iter()
                .map(|(key, value)| {
                    let (value, did) = sanitize_attr(value);
                    op_changed |= did;
                    (key.clone(), value)
                })
                .collect();
            changed |= op_changed;
            next.regions = next
                .regions
                .iter()
                .map(|region| {
                    let (ops, did) = sanitize_ops(&region.ops);
                    changed |= did;
                    drawing_ir::Region { ops }
                })
                .collect();
            next
        })
        .collect();
    (out, changed)
}

pub(crate) fn layout_input_module(module: &Module, profile: DialectProfile) -> Option<Module> {
    if profile == DialectProfile::D2 {
        let mut ops = module.ops.clone();
        let doc_theme = d2_doc_theme(module);
        let mut profile_changed = prepare_profile_ops(&mut ops, profile, Some(&doc_theme));
        let gaps = d2_parallel_edge_gaps(module);
        if !gaps.is_empty() {
            let horizontal = matches!(d2_root_rankdir(module), Some(RankDir::Lr | RankDir::Rl));
            profile_changed |= apply_d2_parallel_edge_gaps(&mut ops, &gaps, horizontal);
        }
        let (ops, sanitized) = sanitize_ops(&ops);
        return (profile_changed || sanitized).then(|| Module::new(ops));
    }
    let (mut ops, changed) = sanitize_ops(&module.ops);
    let profile_changed = prepare_profile_ops(&mut ops, profile, None);
    (changed || profile_changed).then(|| Module::new(ops))
}

fn ensure_dict_entry(op: &mut Operation, attr: &str, key: &str, value: Attr) -> bool {
    if let Some(Attr::Dict(map)) = op.attrs.get_mut(attr) {
        map.insert(key.to_string(), value);
        return true;
    }
    if op.attrs.contains_key(attr) {
        return false;
    }
    let mut map = BTreeMap::new();
    map.insert(key.to_string(), value);
    op.attrs.insert(attr.to_string(), Attr::Dict(map));
    true
}

fn d2_font_from_style<'a>(
    op: &'a Operation,
    default_family: &'a str,
) -> (&'a str, i32, bool, bool) {
    let family = match edge_style_raw(op, "font-family").or_else(|| edge_style_raw(op, "font")) {
        Some(font) if font.eq_ignore_ascii_case("mono") || font.contains("Source Code Pro") => {
            "Source Code Pro"
        }
        _ => default_family,
    };
    let size = edge_style_f64(op, "font-size")
        .filter(|v| *v > 0.0)
        .map(|v| v as i32)
        .unwrap_or(16);
    let bold = d2_style_bold(op, false);
    let italic = edge_style_bool(op, "italic", false);
    (family, size, bold, italic)
}

fn d2_style_bold(op: &Operation, default: bool) -> bool {
    if edge_style_bool(op, "bold", false) || edge_style_bool(op, "font-weight", false) {
        true
    } else {
        default
    }
}

fn d2_node_prop<'a>(op: &'a Operation, key: &str) -> Option<&'a str> {
    attr_dict(op, "d2_node")
        .and_then(|map| attr_dict_from(map, "props"))
        .and_then(|props| match props.get(key) {
            Some(Attr::Str(value)) => Some(value.as_str()),
            _ => None,
        })
}

fn d2_object_prop<'a>(op: &'a Operation, key: &str) -> Option<&'a str> {
    d2_node_prop(op, key).or_else(|| {
        attr_dict(op, "d2_cluster")
            .and_then(|map| attr_dict_from(map, "props"))
            .and_then(|props| attr_str_opt_from(props, key))
    })
}

fn d2_node_language(op: &Operation) -> Option<String> {
    let kind = attr_dict(op, "d2_node").and_then(|map| attr_str_opt_from(map, "label_kind"))?;
    if kind == "markdown" {
        return Some("markdown".to_string());
    }
    let tag = kind.strip_prefix("block:")?;
    let full = match tag {
        "md" | "markdown" => "markdown",
        "tex" | "latex" => "latex",
        "js" => "javascript",
        "go" => "golang",
        "py" => "python",
        "rb" => "ruby",
        "ts" => "typescript",
        other => other,
    };
    Some(full.to_string())
}

fn d2_edge_language(op: &Operation) -> Option<String> {
    let kind = attr_dict(op, "d2_edge")
        .and_then(|map| attr_dict_from(map, "props"))
        .and_then(|props| attr_str_opt_from(props, "label_kind"))?;
    if kind == "markdown" {
        return Some("markdown".to_string());
    }
    let tag = kind.strip_prefix("block:")?;
    let full = match tag {
        "md" | "markdown" => "markdown",
        "tex" | "latex" => "latex",
        "js" => "javascript",
        "go" => "golang",
        "py" => "python",
        "rb" => "ruby",
        "ts" => "typescript",
        other => other,
    };
    Some(full.to_string())
}

fn d2_explicit_node_shape(op: &Operation) -> Option<&str> {
    attr_str_opt(op, "shape")
        .or_else(|| {
            attr_dict(op, "geometry").and_then(|map| match map.get("shape") {
                Some(Attr::Str(s)) => Some(s.as_str()),
                _ => None,
            })
        })
        .filter(|s| !s.trim().is_empty())
}

fn d2_effective_language(op: &Operation) -> Option<String> {
    if let Some(shape) = d2_explicit_node_shape(op)
        && shape.trim().eq_ignore_ascii_case("code")
    {
        return Some("text".to_string());
    }
    d2_node_language(op)
}

fn d2_effective_node_shape(op: &Operation) -> String {
    if let Some(shape) = d2_explicit_node_shape(op) {
        return shape.trim().to_ascii_lowercase();
    }
    match d2_effective_language(op).as_deref() {
        Some("markdown" | "latex") => "text".to_string(),
        Some(_) => "code".to_string(),
        None => "rect".to_string(),
    }
}

fn d2_label_is_markdown(op: &Operation) -> bool {
    d2_effective_language(op).as_deref() == Some("markdown")
}

fn d2_markdown_label_size(label: &str, family: &str, size: f64) -> (f64, f64) {
    let metrics = DialectProfile::D2.metrics();
    let (w, h) = crate::d2_markdown::measure_markdown(
        &metrics,
        label,
        family,
        "Source Code Pro",
        size as i32,
    );
    (w as f64, h as f64)
}

fn d2_code_label_size(label: &str, size: i32) -> (f64, f64) {
    let metrics = DialectProfile::D2.metrics();
    let style = crate::dialect_profile::D2FontStyle::Regular;
    let (w, h) = metrics.measure_d2_precise_style(label, "Source Code Pro", size, style, 1.3, true);
    let w = metrics.d2_scale_unicode_style(w, label, "Source Code Pro", size, style, false);
    let w = w.ceil() as i32;
    let mut h = h.ceil() as i32;
    let lines: Vec<&str> = label.split('\n').collect();
    let has_leading =
        !lines.is_empty() && lines.first().map(|l| l.trim().is_empty()).unwrap_or(false);
    let mut num_trailing = 0usize;
    for l in lines.iter().rev() {
        if l.trim().is_empty() {
            num_trailing += 1;
        } else {
            break;
        }
    }
    if has_leading && num_trailing < lines.len() {
        h += size;
    }
    h += (1.3 * f64::from(size * num_trailing as i32)).ceil() as i32;
    (w as f64, h as f64)
}

fn d2_node_label_size(
    op: Option<&Operation>,
    label: &str,
    family: &str,
    size: f64,
    bold: bool,
    italic: bool,
) -> (f64, f64) {
    if let Some(op) = op {
        let language = d2_effective_language(op);
        let shape = d2_effective_node_shape(op);
        if let Some(language) = language.as_deref() {
            if language == "markdown" {
                return d2_markdown_label_size(label, family, size);
            }
            if language == "latex" {
                return d2_label_size(label, family, size, bold, italic);
            }
            if shape == "code" {
                return d2_code_label_size(label, size as i32);
            }
            return d2_markdown_label_size(label, family, size);
        }
    }
    d2_label_size(label, family, size, bold, italic)
}

fn d2_columns(op: &Operation, key: &str) -> Vec<(String, String, Vec<String>)> {
    let Some(Attr::Array(items)) = attr_dict(op, "d2_node").and_then(|map| map.get(key)) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let Attr::Dict(map) = item else {
                return None;
            };
            let name = match map.get("name") {
                Some(Attr::Str(value)) => value.clone(),
                _ => return None,
            };
            let ty = match map.get("type") {
                Some(Attr::Str(value)) => value.clone(),
                _ => String::new(),
            };
            let constraints = match map.get("constraints") {
                Some(Attr::Array(values)) => values
                    .iter()
                    .filter_map(|value| match value {
                        Attr::Str(text) => Some(text.clone()),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            };
            Some((name, ty, constraints))
        })
        .collect()
}

fn d2_shape_padding(shape: &str) -> (f64, f64) {
    match shape {
        "circle" => (
            40.0 / std::f64::consts::SQRT_2,
            40.0 / std::f64::consts::SQRT_2,
        ),
        "diamond" => (10.0, 20.0),
        "hexagon" => (20.0, 20.0),
        "cloud" => (40.0, 20.0),
        "person" | "c4-person" | "c4_person" => (10.0, 40.0),
        "cylinder" => (40.0, 20.0),
        "queue" => (20.0, 40.0),
        "package" => (40.0, 32.0),
        "step" => (10.0, 75.0),
        "callout" => (40.0, 20.0),
        "stored_data" => (30.0, 40.0),
        "page" => (40.0, 60.348),
        "document" => (40.0, 40.0 * 14.0 / 18.925),
        "text" | "code" | "class" | "sql_table" | "table" | "image" => (0.0, 0.0),
        _ => (40.0, 40.0),
    }
}

fn d2_limit_ar(width: f64, height: f64, aspect_ratio: f64) -> (f64, f64) {
    let mut w = width;
    let mut h = height;
    if w > aspect_ratio * h {
        h = (w / aspect_ratio).round();
    } else if h > aspect_ratio * w {
        w = (h / aspect_ratio).round();
    }
    (w, h)
}

fn d2_fit_shape(shape: &str, content_w: f64, content_h: f64, px: f64, py: f64) -> (f64, f64) {
    let w = content_w;
    let h = content_h;
    match shape {
        "square" => {
            let side = (w + px).max(h + py).ceil();
            (side, side)
        }
        "circle" => {
            let length = (w + px).max(h + py);
            let diameter = (std::f64::consts::SQRT_2 * length).ceil();
            (diameter, diameter)
        }
        "oval" => {
            let theta = (h.atan2(w) as f32) as f64;
            let padded_width = w + px * theta.cos();
            let padded_height = h + py * theta.sin();
            let tw = (std::f64::consts::SQRT_2 * padded_width).ceil();
            let th = (std::f64::consts::SQRT_2 * padded_height).ceil();
            d2_limit_ar(tw, th, 3.0)
        }
        "diamond" => ((2.0 * (w + px)).ceil(), (2.0 * (h + py)).ceil()),
        "hexagon" => ((1.5 * (w + px)).ceil(), (1.5 * (h + py)).ceil()),
        "cylinder" => ((w + px).ceil(), (h + py + 3.0 * 24.0).ceil()),
        "queue" => ((3.0 * 24.0 + w + px).ceil(), (h + py).ceil()),
        "package" => {
            let inner_height = h + py;
            let top_height = inner_height * 0.2 / (1.0 - 0.2);
            let total_height = inner_height + top_height.min(55.0);
            ((w + px).ceil(), total_height.ceil())
        }
        "step" => ((w + px + 2.0 * 35.0).ceil(), (h + py).ceil()),
        "callout" => {
            let mut base_height = h + py;
            if base_height < 45.0 {
                base_height *= 2.0;
            } else {
                base_height += 45.0;
            }
            ((w + px).ceil(), base_height.ceil())
        }
        "stored_data" => ((w + px + 2.0 * 15.0).ceil(), (h + py).ceil()),
        "page" => {
            let mut tw = w + px;
            let mut th = h + py;
            if th < 3.0 * 20.348 {
                tw += 20.8164;
            }
            tw = tw.max(2.0 * 20.8164);
            th = th.max(20.348);
            (tw.ceil(), th.ceil())
        }
        "parallelogram" => ((w + px + 2.0 * 26.0).ceil(), (h + py).ceil()),
        "document" => {
            let base_height = (h + py) * 18.925 / 14.0;
            ((w + px).ceil(), base_height.ceil())
        }
        "person" => ((w + px).ceil(), (h + py).ceil()),
        "c4-person" | "c4_person" => {
            let content_width = w + px;
            let content_height = h + py;
            let total_width = content_width / 0.9;
            let head_radius = total_width * 0.22;
            let head_center_y = head_radius;
            let body_top = head_center_y + head_radius * 0.8;
            let vertical_padding = total_width * 0.06;
            let mut total_height = content_height + body_top + vertical_padding;
            let min_height = total_width * 0.95;
            if total_height < min_height {
                total_height = min_height;
            }
            let (tw, th) = d2_limit_ar(total_width, total_height, 1.5);
            (tw.ceil(), th.ceil())
        }
        "cloud" => {
            let cw = w + px;
            let ch = h + py;
            let ratio = cw / ch;
            if ratio > (1.0 + 0.819 / 0.548) / 2.0 {
                ((cw / 0.819).ceil(), (ch / 0.548).ceil())
            } else if ratio < (1.0 + 0.549 / 0.820) / 2.0 {
                ((cw / 0.549).ceil(), (ch / 0.820).ceil())
            } else {
                ((cw / 0.663).ceil(), (ch / 0.663).ceil())
            }
        }
        "text" => (w.max(5.0), h.max(5.0)),
        _ => ((w + px).ceil(), (h + py).ceil()),
    }
}

fn d2_desired_size(op: &Operation, key: &str) -> f64 {
    let from_props = d2_node_prop(op, key)
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v > 0.0);
    if let Some(v) = from_props {
        return v;
    }
    attr_dict(op, "size")
        .and_then(|map| match map.get(key) {
            Some(Attr::Float(v)) if v.is_finite() && *v > 0.0 => Some(*v),
            Some(Attr::Int(v)) if *v > 0 => Some(*v as f64),
            _ => None,
        })
        .unwrap_or(0.0)
}

fn d2_class_size(
    op: &Operation,
    label: &str,
    desired_width: f64,
    desired_height: f64,
) -> (f64, f64) {
    let metrics = DialectProfile::D2.metrics();
    let class_font_size = edge_style_f64(op, "font-size")
        .filter(|v| *v > 0.0)
        .map(|v| v as i32)
        .unwrap_or(20);
    let header_font_size = class_font_size + 4;
    let (header_w, header_h) = if label.is_empty() {
        (0, 0)
    } else {
        metrics.measure_d2_go(label, "Source Code Pro", header_font_size, false, false)
    };
    let with_label_padding = desired_width == 0.0 && desired_height == 0.0 && !label.is_empty();
    let pad = if with_label_padding { 5 } else { 0 };
    let padded_header_w = header_w + pad;
    let padded_header_h = header_h + pad;
    let members = d2_columns(op, "class_members");
    let mut max_width = 12.max(padded_header_w);
    let mut row_h = 0;
    for (raw_name, raw_ty, _) in &members {
        let (_, name, ty, _) = d2_split_class_member(raw_name, raw_ty);
        let combined = format!("{name}{ty}");
        let (w, h) =
            metrics.measure_d2_go(&combined, "Source Code Pro", class_font_size, false, false);
        max_width = max_width.max(w);
        row_h = row_h.max(h);
    }
    let w = 10 + 20 + max_width + 50 + 20;
    let row_count = members.len() as i32;
    let h = if row_h > 0 {
        let row_height = row_h + 20;
        let header_reserve = (2 * row_height).max(padded_header_h + 2 * 5);
        row_height * row_count + header_reserve
    } else {
        2 * 12.max(padded_header_h) + 20
    };
    (
        if desired_width > 0.0 {
            desired_width
        } else {
            w as f64
        },
        if desired_height > 0.0 {
            desired_height
        } else {
            h as f64
        },
    )
}

fn d2_sql_table_size(
    op: &Operation,
    label: &str,
    desired_width: f64,
    desired_height: f64,
) -> (f64, f64) {
    let metrics = DialectProfile::D2.metrics();
    let table_font_size = edge_style_f64(op, "font-size")
        .filter(|v| *v > 0.0)
        .map(|v| v as i32)
        .unwrap_or(20);
    let header_font_size = table_font_size + 4;
    let columns = d2_columns(op, "columns");
    let header_text = if label.is_empty() {
        if columns.is_empty() { "" } else { "Table" }
    } else {
        label
    };
    let (raw_header_w, raw_header_h) = if header_text.is_empty() {
        (0, 0)
    } else {
        metrics.measure_d2_go(
            header_text,
            "Source Sans Pro",
            header_font_size,
            true,
            false,
        )
    };
    let with_label_padding = desired_width == 0.0 && desired_height == 0.0 && !label.is_empty();
    let pad = if with_label_padding { 5 } else { 0 };
    let header_w = raw_header_w + pad;
    let header_h = raw_header_h + pad;
    let mut longest_name_w = 0;
    let mut longest_type_w = 0;
    let mut longest_constraint_w = 0;
    for (name, ty, constraints) in &columns {
        let (nw, _) = metrics.measure_d2_go(name, "Source Sans Pro", table_font_size, false, false);
        longest_name_w = longest_name_w.max(nw);
        let (tw, _) = metrics.measure_d2_go(ty, "Source Sans Pro", table_font_size, false, false);
        longest_type_w = longest_type_w.max(tw);
        if !constraints.is_empty() {
            let abbr = constraints
                .iter()
                .map(|c| match c.as_str() {
                    "primary_key" => "PK",
                    "foreign_key" => "FK",
                    "unique" => "UNQ",
                    other => other,
                })
                .collect::<Vec<_>>()
                .join(", ");
            let (cw, _) =
                metrics.measure_d2_go(&abbr, "Source Sans Pro", table_font_size, false, false);
            longest_constraint_w = longest_constraint_w.max(cw);
        }
    }
    let header_width = 2 * 10 + header_w;
    let mut rows_width = 10 + longest_name_w + 20 + longest_type_w + 20 + longest_constraint_w;
    if longest_constraint_w != 0 {
        rows_width += 20;
    }
    let w = 12.max(header_width.max(rows_width));
    let row_count = columns.len() as i32;
    let h = 12.max(header_h * (row_count + 1));
    (
        if desired_width > 0.0 {
            desired_width
        } else {
            w as f64
        },
        if desired_height > 0.0 {
            desired_height
        } else {
            h as f64
        },
    )
}

fn d2_node_size(op: &Operation, default_family: &str) -> Option<(f64, f64)> {
    let effective_shape = d2_effective_node_shape(op);
    let shape = match effective_shape.as_str() {
        "" => "rect",
        "sql-table" => "sql_table",
        other => other,
    };
    let language = d2_effective_language(op);
    let label = attr_str_opt(op, "label").unwrap_or("");
    let desired_width = d2_desired_size(op, "width");
    let desired_height = d2_desired_size(op, "height");
    if shape == "class" {
        return Some(d2_class_size(op, label, desired_width, desired_height));
    }
    if matches!(shape, "sql_table" | "table") {
        return Some(d2_sql_table_size(op, label, desired_width, desired_height));
    }
    if shape == "image" {
        let w = if desired_width > 0.0 {
            desired_width
        } else {
            128.0
        };
        let h = if desired_height > 0.0 {
            desired_height
        } else {
            128.0
        };
        return Some((w, h));
    }
    if label.is_empty() {
        if shape == "circle" || shape == "square" {
            let side = if desired_width > 0.0 || desired_height > 0.0 {
                desired_width.max(desired_height)
            } else {
                100.0
            };
            return Some((side, side));
        }
        return Some((
            if desired_width > 0.0 {
                desired_width
            } else {
                100.0
            },
            if desired_height > 0.0 {
                desired_height
            } else {
                100.0
            },
        ));
    }
    let (family, size, style_bold, style_italic) = d2_font_from_style(op, default_family);
    let bold = shape != "text" || style_bold;
    let metrics = DialectProfile::D2.metrics();
    let (tw, th) = match language.as_deref() {
        Some("markdown") => {
            let (w, h) = d2_markdown_label_size(label, family, size as f64);
            (w as i32, h as i32)
        }
        Some("latex") => metrics.measure_d2_go(label, family, size, bold, style_italic),
        Some(_) if shape == "code" => {
            let (w, h) = d2_code_label_size(label, size);
            (w as i32, h as i32)
        }
        Some(_) => {
            let (w, h) = d2_markdown_label_size(label, family, size as f64);
            (w as i32, h as i32)
        }
        None => metrics.measure_d2_go(label, family, size, bold, style_italic),
    };
    let with_label_padding =
        desired_width == 0.0 && desired_height == 0.0 && shape != "text" && !label.is_empty();
    let (label_pad_x, label_pad_y) = if shape == "code" {
        (size as f64, size as f64)
    } else if with_label_padding {
        (5.0, 5.0)
    } else {
        (0.0, 0.0)
    };
    let content_w = if shape == "text" {
        (tw as f64).max(5.0)
    } else {
        (tw as f64 + label_pad_x).max(5.0)
    };
    let content_h = if shape == "text" {
        (th as f64).max(5.0)
    } else {
        (th as f64 + label_pad_y).max(5.0)
    };
    let (mut pad_x, mut pad_y) = d2_shape_padding(shape);
    if desired_width != 0.0 {
        pad_x = 0.0;
    }
    if desired_height != 0.0 {
        pad_y = 0.0;
    }
    if attr_str_opt(op, "icon").is_some()
        && !matches!(shape, "sql_table" | "class" | "code" | "text" | "image")
    {
        let label_height = th as f64 + 5.0;
        if desired_width == 0.0 {
            pad_x += label_height;
        }
        if desired_height == 0.0 {
            pad_y += label_height;
        }
    }
    if desired_width == 0.0
        && !matches!(shape, "sql_table" | "class" | "code")
        && attr_str_opt_from_opt_metadata(op, "URL").is_some()
        && attr_str_opt_from_opt_metadata(op, "tooltip").is_some()
    {
        pad_x += 64.0;
    }
    let (fit_w, fit_h) = d2_fit_shape(shape, content_w, content_h, pad_x, pad_y);
    let mut w = if desired_width > 0.0 {
        desired_width
    } else {
        fit_w
    };
    let mut h = if desired_height > 0.0 {
        desired_height
    } else {
        fit_h
    };
    if language.is_some() {
        w = desired_width.max(fit_w);
        h = desired_height.max(fit_h);
    }
    if matches!(shape, "square" | "circle") {
        let side = w.max(h);
        w = side;
        h = side;
    } else if desired_width == 0.0 || desired_height == 0.0 {
        match shape {
            "person" => {
                let (lw, lh) = d2_limit_ar(w, h, 1.5);
                w = lw;
                h = lh;
            }
            "oval" => {
                let (lw, lh) = d2_limit_ar(w, h, 3.0);
                w = lw;
                h = lh;
            }
            _ => {}
        }
    }
    Some((w, h))
}

fn attr_str_opt_from_opt_metadata<'a>(op: &'a Operation, key: &str) -> Option<&'a str> {
    attr_dict(op, "metadata").and_then(|map| match map.get(key) {
        Some(Attr::Str(value)) => Some(value.as_str()),
        _ => None,
    })
}

fn d2_edge_label_size(op: &Operation, default_family: &str) -> Option<(f64, f64)> {
    let label = attr_str_opt(op, "label")?;
    if label.is_empty() {
        return None;
    }
    let (family, size, style_bold, style_italic) = d2_font_from_style(op, default_family);
    let italic = match op_style(op, "italic") {
        Some(Attr::Str(v)) => v.eq_ignore_ascii_case("true"),
        Some(Attr::Bool(v)) => *v,
        _ => style_italic || edge_style_raw(op, "italic").is_none(),
    };
    if let Some(language) = d2_edge_language(op) {
        if language == "markdown" {
            return Some(d2_markdown_label_size(label, family, size as f64));
        }
        if language != "latex" {
            return Some(d2_code_label_size(label, size));
        }
    }
    let metrics = DialectProfile::D2.metrics();
    let (w, h) = metrics.measure_d2_go(label, family, size, style_bold, italic);
    Some((w as f64, h as f64))
}

const D2_EDGE_LABEL_GAP: f64 = 20.0;

fn collect_d2_edge_endpoints<'a>(
    ops: &'a [Operation],
    value_ids: &'a BTreeMap<drawing_ir::ValueId, String>,
    out: &mut Vec<(String, String, String)>,
) {
    for op in ops {
        if op.name == "diagram.edge"
            && let Some(id) = attr_str_opt(op, "id")
            && let (Some(src), Some(dst)) = (
                drawing_ir::semantics::edge_endpoint_id(op, 0, value_ids),
                drawing_ir::semantics::edge_endpoint_id(op, 1, value_ids),
            )
        {
            out.push((id.to_string(), src.to_string(), dst.to_string()));
        }
        for region in &op.regions {
            collect_d2_edge_endpoints(&region.ops, value_ids, out);
        }
    }
}

fn d2_parallel_edge_gaps(module: &Module) -> BTreeMap<String, f64> {
    let value_ids = drawing_ir::semantics::value_id_map(module);
    let mut edges = Vec::new();
    collect_d2_edge_endpoints(&module.ops, &value_ids, &mut edges);
    let mut counts: BTreeMap<(String, String), usize> = BTreeMap::new();
    for (_, src, dst) in &edges {
        if src == dst {
            *counts.entry((src.clone(), dst.clone())).or_insert(0) += 1;
        } else {
            let key = if src <= dst {
                (src.clone(), dst.clone())
            } else {
                (dst.clone(), src.clone())
            };
            *counts.entry(key).or_insert(0) += 1;
        }
    }
    let mut out = BTreeMap::new();
    for (id, src, dst) in edges {
        let key = if src <= dst {
            (src.clone(), dst.clone())
        } else {
            (dst.clone(), src.clone())
        };
        if counts.get(&key).copied().unwrap_or(0) > 1 {
            out.insert(id, D2_EDGE_LABEL_GAP);
        }
    }
    out
}

fn apply_d2_parallel_edge_gaps(
    ops: &mut [Operation],
    gaps: &BTreeMap<String, f64>,
    horizontal: bool,
) -> bool {
    let mut changed = false;
    for op in ops.iter_mut() {
        if op.name == "diagram.edge"
            && let Some(id) = attr_str_opt(op, "id").map(str::to_string)
            && let Some(gap) = gaps.get(&id)
            && let Some(Attr::Dict(meta)) = op.attrs.get_mut("metadata")
            && let Some(Attr::Dict(size)) = meta.get_mut("ir_label_size")
        {
            let (key, other) = if horizontal {
                ("height", "width")
            } else {
                ("width", "height")
            };
            if size.get(other).is_some()
                && let Some(Attr::Float(value)) = size.get_mut(key)
            {
                *value += *gap;
                changed = true;
            }
        }
        for region in op.regions.iter_mut() {
            changed |= apply_d2_parallel_edge_gaps(&mut region.ops, gaps, horizontal);
        }
    }
    changed
}

fn prepare_profile_ops(
    ops: &mut [Operation],
    profile: DialectProfile,
    d2_theme: Option<&D2DocTheme>,
) -> bool {
    let mut changed = false;
    for op in ops.iter_mut() {
        for region in op.regions.iter_mut() {
            changed |= prepare_profile_ops(&mut region.ops, profile, d2_theme);
        }
        if profile != DialectProfile::D2 {
            continue;
        }
        match op.name.as_str() {
            "diagram.node" => {
                if op.attrs.contains_key("geometry") {
                    continue;
                }
                let family = d2_theme
                    .map(|theme| {
                        if theme.palette.mono {
                            "Source Code Pro"
                        } else {
                            "Source Sans Pro"
                        }
                    })
                    .unwrap_or("Source Sans Pro");
                if let Some((w, h)) = d2_node_size(op, family) {
                    let size = Attr::dict([("width", Attr::float(w)), ("height", Attr::float(h))]);
                    if op.attrs.get("size") != Some(&size) {
                        op.attrs.insert("size".to_string(), size);
                        changed = true;
                    }
                }
            }
            "diagram.edge" => {
                let family = d2_theme
                    .map(|theme| {
                        if theme.palette.mono {
                            "Source Code Pro"
                        } else {
                            "Source Sans Pro"
                        }
                    })
                    .unwrap_or("Source Sans Pro");
                if let Some((w, h)) = d2_edge_label_size(op, family) {
                    changed |= ensure_dict_entry(
                        op,
                        "metadata",
                        "ir_label_size",
                        Attr::dict([("width", Attr::float(w)), ("height", Attr::float(h))]),
                    );
                }
            }
            _ => {}
        }
    }
    changed
}

pub(crate) fn d2_root_rankdir(module: &Module) -> Option<RankDir> {
    let mut ops = Vec::new();
    collect_ops(&module.ops, &mut ops);
    for op in ops {
        if op.name == "d2.metadata"
            && let Some(meta) = attr_dict(op, "metadata")
            && let Some(dir) = attr_str_opt_from(meta, "direction")
        {
            return Some(match dir.trim().to_ascii_lowercase().as_str() {
                "right" | "lr" => RankDir::Lr,
                "left" | "rl" => RankDir::Rl,
                "up" | "bt" => RankDir::Bt,
                _ => RankDir::Tb,
            });
        }
    }
    None
}

/// Root-level D2 grid properties (`grid-rows`, `grid-columns`, gaps).
///
/// D2 stores them in `d2.metadata.root_props`; the grid layout engine reads
/// them from graph attributes, so the shared lowering forwards them through
/// `engine_specific` when the root container itself is a grid.
pub(crate) fn d2_root_grid_props(module: &Module) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    let mut ops = Vec::new();
    collect_ops(&module.ops, &mut ops);
    for &op in &ops {
        if op.name != "d2.metadata" {
            continue;
        }
        let Some(root) = attr_dict(op, "metadata").and_then(|m| attr_dict_from(m, "root_props"))
        else {
            continue;
        };
        for key in [
            "grid-rows",
            "grid-columns",
            "grid-gap",
            "horizontal-gap",
            "vertical-gap",
            "gap",
        ] {
            let value = match root.get(key) {
                Some(Attr::Str(text)) if !text.trim().is_empty() => Some(text.trim().to_string()),
                Some(Attr::Int(n)) => Some(n.to_string()),
                Some(Attr::Float(n)) if n.is_finite() => Some(format_f64(*n)),
                _ => None,
            };
            if let Some(value) = value {
                out.insert(key.to_string(), value);
            }
        }
    }
    // A board whose only child is a single grid panel uses the grid engine at
    // the root as well: the root panel is a one-cell wrapper around the panel,
    // which is laid out recursively from its own track attributes.
    if out.is_empty() && d2_single_grid_panel_root(&ops) {
        out.insert("grid-rows".to_string(), "1".to_string());
    }
    out
}

/// True when the D2 document root declares `shape: sequence_diagram`.
///
/// D2 runs its sequence layout engine for a root board with that shape
/// (`d2layouts/d2sequence`) instead of the node/edge dagre engine.
fn d2_root_is_sequence(module: &Module) -> bool {
    let mut ops = Vec::new();
    collect_ops(&module.ops, &mut ops);
    for &op in &ops {
        if op.name != "d2.metadata" {
            continue;
        }
        let Some(meta) = attr_dict(op, "metadata") else {
            continue;
        };
        let shape = attr_str_opt_from(meta, "shape").or_else(|| {
            attr_dict_from(meta, "root_props").and_then(|root| attr_str_opt_from(root, "shape"))
        });
        if let Some(shape) = shape {
            let normalized = shape.trim().replace('-', "_").to_ascii_lowercase();
            if normalized == "sequence_diagram" || normalized == "sequence" {
                return true;
            }
        }
    }
    false
}

/// True when the root board has exactly one top-level container that declares
/// grid tracks and no top-level nodes of its own.
fn d2_single_grid_panel_root(ops: &[&Operation]) -> bool {
    let mut top_nodes = 0usize;
    let mut grid_panels = 0usize;
    for op in ops {
        let parent = attr_str_opt(op, "parent_id");
        if parent.is_some() {
            continue;
        }
        match op.name.as_str() {
            "diagram.node" => top_nodes += 1,
            "diagram.cluster"
                if d2_object_prop(op, "grid-rows").is_some()
                    || d2_object_prop(op, "grid-columns").is_some() =>
            {
                grid_panels += 1;
            }
            _ => {}
        }
    }
    top_nodes == 0 && grid_panels == 1
}

pub(crate) fn mermaid_root_rankdir(module: &Module) -> Option<RankDir> {
    let mut ops = Vec::new();
    collect_ops(&module.ops, &mut ops);
    for op in ops {
        if op.name == "mermaid.source"
            && let Some(source) = attr_dict(op, "source")
            && let Some(dir) = attr_str_opt_from(source, "direction")
        {
            return Some(match dir.trim().to_ascii_uppercase().as_str() {
                "LR" => RankDir::Lr,
                "RL" => RankDir::Rl,
                "BT" => RankDir::Bt,
                _ => RankDir::Tb,
            });
        }
    }
    None
}

pub(crate) fn max_edge_label_size(module: &Module, profile: DialectProfile) -> (f64, f64) {
    let mut ops = Vec::new();
    collect_ops(&module.ops, &mut ops);
    let mut max_w = 0.0f64;
    let mut max_h = 0.0f64;
    for op in ops {
        if op.name != "diagram.edge" {
            continue;
        }
        let size = match profile {
            DialectProfile::D2 => {
                let doc_theme = d2_doc_theme(module);
                let family = if doc_theme.palette.mono {
                    "Source Code Pro"
                } else {
                    "Source Sans Pro"
                };
                d2_edge_label_size(op, family)
            }
            _ => None,
        };
        if let Some((w, h)) = size {
            max_w = max_w.max(w);
            max_h = max_h.max(h);
        }
    }
    (max_w, max_h)
}

pub(crate) fn profile_layout_options(
    module: &Module,
    profile: DialectProfile,
    base: &LayoutEngineOptions,
) -> LayoutEngineOptions {
    let mut options = base.clone();
    match profile {
        DialectProfile::D2 => {
            options.nodesep = 60.0;
            options.edgesep = 20.0;
            options.engine_specific.insert(
                "tie_keep_first".to_string(),
                drawing_ir::EngineValue::Bool(true),
            );
            options.engine_specific.insert(
                "fixed_node_sizes".to_string(),
                drawing_ir::EngineValue::Bool(true),
            );
            options.engine_specific.insert(
                "d2_cluster_order".to_string(),
                drawing_ir::EngineValue::Bool(true),
            );
            for (key, value) in d2_root_grid_props(module) {
                options
                    .engine_specific
                    .insert(key, drawing_ir::EngineValue::Str(value));
            }
            if let Some(rankdir) = d2_root_rankdir(module) {
                options.rankdir = rankdir;
            }
            let (max_w, max_h) = max_edge_label_size(module, profile);
            options.ranksep = if matches!(options.rankdir, RankDir::Lr | RankDir::Rl) {
                100.0f64.max(max_w + 40.0)
            } else {
                100.0f64.max(max_h + 40.0)
            };
        }
        DialectProfile::Mermaid => {
            options.nodesep = 50.0;
            options.edgesep = 20.0;
            options.ranksep = 50.0;
            if let Some(rankdir) = mermaid_root_rankdir(module) {
                options.rankdir = rankdir;
            }
        }
        _ => {}
    }
    options
}

/// Dialect rendering profile inferred from the verified document header.
pub fn profile_for_module(module: &Module) -> DialectProfile {
    let Some(document) = module.ops.iter().find(|op| op.name == "diagram.document") else {
        return DialectProfile::Graphviz;
    };
    let id = attr_str_opt(document, "source_frontend")
        .or_else(|| attr_str_opt(document, "kind"))
        .unwrap_or("");
    DialectProfile::for_frontend(id)
}

/// Preferred layout engine for a dialect profile.
pub fn layout_engine_for(profile: DialectProfile) -> Option<Engine> {
    profile.engine()
}

/// Preferred engine for a concrete module: the dialect default unless the
/// document declares a layout family that has its own registered engine.
///
/// D2 root containers with `grid-rows`/`grid-columns` are laid out by the
/// grid engine (the shared port of `d2layouts/d2grid`); everything else keeps
/// the profile preference.
pub fn layout_engine_for_module(module: &Module, profile: DialectProfile) -> Option<Engine> {
    if profile == DialectProfile::D2 {
        if d2_root_is_sequence(module)
            && let Some(engine) = Engine::parse("sequence")
        {
            return Some(engine);
        }
        if !d2_root_grid_props(module).is_empty()
            && let Some(engine) = Engine::parse("grid")
        {
            return Some(engine);
        }
    }
    layout_engine_for(profile)
}

/// Run the shared `diagram -> layout -> draw` lowering.
pub fn lower_diagram_module(
    module: &Module,
    engine: Engine,
    options: &LayoutEngineOptions,
) -> Result<LoweredDiagram, DiagramLoweringError> {
    lower_diagram_module_with_profile(module, engine, options, profile_for_module(module))
}

fn layout_input_error(errors: &[drawing_ir::VerifyError]) -> DiagramLoweringError {
    let details = errors
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("; ");
    DiagramLoweringError::Layout(
        drawing_ir::LayoutError::InvalidInput(format!("invalid diagram module: {details}"))
            .to_string(),
    )
}

fn draw_verify_error(errors: &[drawing_ir::VerifyError]) -> DiagramLoweringError {
    DiagramLoweringError::Draw(
        errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; "),
    )
}

/// Run the shared `diagram -> layout -> draw` lowering with an explicit
/// dialect profile (font metrics, theme defaults and shape vocabulary).
pub fn lower_diagram_module_with_profile(
    module: &Module,
    engine: Engine,
    options: &LayoutEngineOptions,
    profile: DialectProfile,
) -> Result<LoweredDiagram, DiagramLoweringError> {
    let driver = GraphvizAlgorithm::new(engine);
    let options = profile_layout_options(module, profile, options);
    let layout_input = layout_input_module(module, profile);
    let (output, verified) = match layout_input.as_ref() {
        Some(input) => {
            let output = layout_diagram_module(&driver, input, &options, None)
                .map_err(|err| DiagramLoweringError::Layout(err.to_string()))?;
            let verified =
                VerifiedModule::verify_ref(module).map_err(|errors| draw_verify_error(&errors))?;
            (output, verified)
        }
        None => {
            let verified =
                VerifiedModule::verify_ref(module).map_err(|errors| layout_input_error(&errors))?;
            let output = layout_diagram_module_verified(&driver, &verified, &options, None)
                .map_err(|err| DiagramLoweringError::Layout(err.to_string()))?;
            (output, verified)
        }
    };
    let mut result = output.result;
    let d2_flip = (profile == DialectProfile::D2 && !result.nodes.is_empty())
        .then(|| d2_flip_height(&result));
    if let Some(flip_height) = d2_flip {
        d2_adjust_layout_result(module, profile, &mut result, flip_height);
    }
    let draw_module = materialize_diagram_draw_verified_with_profile_and_flip(
        &verified, &result, profile, d2_flip,
    )?;
    Ok(LoweredDiagram {
        layout: result,
        layout_module: output.layout_module,
        draw_module: draw_module.into_module(),
    })
}

/// Run the shared `diagram -> layout -> draw` lowering on an already verified
/// module, returning a verified DrawIR token without repeating boundary
/// verification.
pub fn lower_verified_diagram_module(
    module: &VerifiedModule<'_>,
    engine: Engine,
    options: &LayoutEngineOptions,
) -> Result<VerifiedLoweredDiagram, DiagramLoweringError> {
    lower_verified_diagram_module_with_profile(
        module,
        engine,
        options,
        profile_for_module(module.as_module()),
    )
}

/// Verified-module variant of [`lower_diagram_module_with_profile`].
pub fn lower_verified_diagram_module_with_profile(
    module: &VerifiedModule<'_>,
    engine: Engine,
    options: &LayoutEngineOptions,
    profile: DialectProfile,
) -> Result<VerifiedLoweredDiagram, DiagramLoweringError> {
    let module_ref = module.as_module();
    let driver = GraphvizAlgorithm::new(engine);
    let options = profile_layout_options(module_ref, profile, options);
    let layout_input = layout_input_module(module_ref, profile);
    let output = match layout_input.as_ref() {
        Some(input) => layout_diagram_module(&driver, input, &options, None)
            .map_err(|err| DiagramLoweringError::Layout(err.to_string()))?,
        None => layout_diagram_module_verified(&driver, module, &options, None)
            .map_err(|err| DiagramLoweringError::Layout(err.to_string()))?,
    };
    let mut result = output.result;
    let d2_flip = (profile == DialectProfile::D2 && !result.nodes.is_empty())
        .then(|| d2_flip_height(&result));
    if let Some(flip_height) = d2_flip {
        d2_adjust_layout_result(module_ref, profile, &mut result, flip_height);
    }
    let draw_module =
        materialize_diagram_draw_verified_with_profile_and_flip(module, &result, profile, d2_flip)?;
    Ok(VerifiedLoweredDiagram {
        layout: result,
        layout_module: output.layout_module,
        draw_module,
    })
}

/// Render a D2 module through the new semantic scene + family layout plugin
/// path.  This is an opt-in migration path (T-152): the default D2 lowering and
/// byte/pixel baselines remain on the existing path until the plugin reaches
/// layout parity.
#[cfg(feature = "text-d2")]
pub fn render_d2_scene_plugin_svg(module: &Module) -> Result<String, DiagramLoweringError> {
    let scene = crate::dialect::d2::scene(module);
    let plugin =
        crate::dialect::d2::layout::D2FamilyLayout::for_family(scene.family).ok_or_else(|| {
            DiagramLoweringError::Layout(format!(
                "no D2 layout plugin compiled for family {:?}",
                scene.family
            ))
        })?;
    let placed = plugin
        .layout(&scene)
        .map_err(|error| DiagramLoweringError::Layout(error.to_string()))?;
    let verified =
        VerifiedModule::verify_ref(module).map_err(|errors| layout_input_error(&errors))?;
    let d2_flip = if placed.layout.nodes.is_empty() {
        None
    } else {
        Some(d2_flip_height(&placed.layout))
    };
    let draw = materialize_diagram_draw_verified_with_profile_and_flip(
        &verified,
        &placed.layout,
        DialectProfile::D2,
        d2_flip,
    )?;
    drawing_ir::render_svg_str_verified(&draw)
        .map(crate::frontends::d2::wrap_d2_viewport)
        .map_err(|err| DiagramLoweringError::Render(err.to_string()))
}

/// Render a Mermaid module through the semantic scene + family layout plugin
/// path.  Existing Mermaid bytes are preserved by the migration shim until
/// each family layout core replaces the legacy core.
#[cfg(feature = "text-mermaid")]
pub fn render_mermaid_scene_plugin_svg(module: &Module) -> Result<String, DiagramLoweringError> {
    let scene = crate::dialect::mermaid::scene(module);
    let plugin = crate::dialect::mermaid::layout::MermaidFamilyLayout::for_family(scene.family);
    let placed = plugin
        .layout(&scene)
        .map_err(|error| DiagramLoweringError::Layout(error.to_string()))?;
    let verified =
        VerifiedModule::verify_ref(module).map_err(|errors| layout_input_error(&errors))?;
    let draw = materialize_diagram_draw_verified_with_profile_and_flip(
        &verified,
        &placed.layout,
        DialectProfile::Mermaid,
        None,
    )?;
    drawing_ir::render_svg_str_verified(&draw)
        .map_err(|err| DiagramLoweringError::Render(err.to_string()))
}

/// Render a PlantUML module through the semantic scene + family layout plugin
/// path.  Existing PlantUML bytes are preserved by the migration shim.
#[cfg(feature = "text-plantuml")]
pub fn render_plantuml_scene_plugin_svg(module: &Module) -> Result<String, DiagramLoweringError> {
    let scene = crate::dialect::plantuml::scene(module);
    let plugin = crate::dialect::plantuml::layout::PlantUmlFamilyLayout::for_family(scene.family);
    let placed = plugin
        .layout(&scene)
        .map_err(|error| DiagramLoweringError::Layout(error.to_string()))?;
    let verified =
        VerifiedModule::verify_ref(module).map_err(|errors| layout_input_error(&errors))?;
    let draw = materialize_diagram_draw_verified_with_profile_and_flip(
        &verified,
        &placed.layout,
        DialectProfile::PlantUml,
        None,
    )?;
    drawing_ir::render_svg_str_verified(&draw)
        .map_err(|err| DiagramLoweringError::Render(err.to_string()))
}

/// Lower and render a diagram module to SVG through the shared DrawIR
/// renderer, verifying the input once at this boundary.
pub fn render_diagram_svg(module: &Module, engine: Engine) -> Result<String, DiagramLoweringError> {
    let verified =
        VerifiedModule::verify_ref(module).map_err(|errors| layout_input_error(&errors))?;
    render_verified_diagram_svg(&verified, engine)
}

/// Render an already verified diagram module to SVG through the shared DrawIR
/// renderer without repeating boundary verification.
pub fn render_verified_diagram_svg(
    module: &VerifiedModule<'_>,
    engine: Engine,
) -> Result<String, DiagramLoweringError> {
    let lowered = lower_verified_diagram_module(module, engine, &LayoutEngineOptions::default())?;
    drawing_ir::render_svg_str_verified(&lowered.draw_module)
        .map_err(|err| DiagramLoweringError::Render(err.to_string()))
}

fn collect_ops<'a>(ops: &'a [Operation], out: &mut Vec<&'a Operation>) {
    for op in ops {
        out.push(op);
        for region in &op.regions {
            collect_ops(&region.ops, out);
        }
    }
}

fn attr_str_opt<'a>(op: &'a Operation, key: &str) -> Option<&'a str> {
    match op.attrs.get(key) {
        Some(Attr::Str(value)) => Some(value.as_str()),
        _ => None,
    }
}

fn op_style<'a>(op: &'a Operation, key: &str) -> Option<&'a Attr> {
    let Attr::Dict(style) = op.attrs.get("style")? else {
        return None;
    };
    style.get(key)
}

fn style_color_cow<'a>(op: &'a Operation, key: &str) -> Option<std::borrow::Cow<'a, str>> {
    op_style(op, key).and_then(|value| match value {
        Attr::Str(text) if !text.is_empty() => Some(std::borrow::Cow::Borrowed(text.as_str())),
        Attr::Float(n) if n.is_finite() => Some(std::borrow::Cow::Owned(format_f64(*n))),
        Attr::Int(n) => Some(std::borrow::Cow::Owned(n.to_string())),
        _ => None,
    })
}

fn style_f64(op: &Operation, key: &str) -> Option<f64> {
    match op_style(op, key)? {
        Attr::Float(n) if n.is_finite() => Some(*n),
        Attr::Int(n) => Some(*n as f64),
        Attr::Str(text) => {
            let trimmed = text.trim().trim_end_matches("px").trim();
            trimmed.parse::<f64>().ok().filter(|n| n.is_finite())
        }
        _ => None,
    }
}

fn style_str<'a>(op: &'a Operation, key: &str) -> Option<&'a str> {
    match op_style(op, key)? {
        Attr::Str(text) => Some(text.as_str()),
        _ => None,
    }
}

fn edge_style_raw<'a>(op: &'a Operation, key: &str) -> Option<std::borrow::Cow<'a, str>> {
    if let Some(value) = style_color_cow(op, key) {
        return Some(value);
    }
    let Some(Attr::Str(raw)) = op.attrs.get("style") else {
        return None;
    };
    for part in raw.split(';') {
        let Some((k, v)) = part.split_once('=') else {
            continue;
        };
        if k.trim() == key {
            return Some(std::borrow::Cow::Borrowed(v.trim().trim_matches('"')));
        }
    }
    None
}

fn edge_style_f64(op: &Operation, key: &str) -> Option<f64> {
    edge_style_raw(op, key)
        .and_then(|v| v.trim().trim_end_matches("px").trim().parse::<f64>().ok())
        .filter(|n| n.is_finite())
}

fn edge_style_bool(op: &Operation, key: &str, default: bool) -> bool {
    match edge_style_raw(op, key) {
        Some(v) => {
            let v = v.trim().to_ascii_lowercase();
            if matches!(v.as_str(), "true" | "yes" | "1" | "bold") {
                true
            } else if matches!(v.as_str(), "false" | "no" | "0" | "normal") {
                false
            } else {
                default
            }
        }
        None => default,
    }
}

fn style_bold(op: &Operation, default: bool) -> bool {
    match op_style(op, "font-weight") {
        Some(Attr::Str(v)) => matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "bold" | "700" | "800" | "900"
        ),
        Some(Attr::Int(v)) => *v >= 600,
        _ => default,
    }
}

fn format_f64(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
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

fn geom_f64(geom: &BTreeMap<String, Attr>, key: &str) -> Option<f64> {
    match geom.get(key) {
        Some(Attr::Float(n)) if n.is_finite() => Some(*n),
        Some(Attr::Int(n)) => Some(*n as f64),
        _ => None,
    }
}

fn label_lines(op: &Operation) -> Vec<String> {
    let label = attr_str_opt(op, "label").unwrap_or("");
    let mut lines: Vec<String> = if label.is_empty() {
        Vec::new()
    } else {
        label.split('\n').map(str::to_string).collect()
    };
    for field in drawing_ir::semantics::entity_fields(op) {
        lines.push(match (&field.ty, &field.raw) {
            (Some(ty), _) if !ty.is_empty() => format!("{}: {ty}", field.name),
            _ => field.name.clone(),
        });
    }
    for member in drawing_ir::semantics::class_members(op) {
        if let Some(raw) = &member.raw {
            lines.push(raw.clone());
        } else if let Some(name) = &member.name {
            match &member.ty {
                Some(ty) if !ty.is_empty() => lines.push(format!("{name}: {ty}")),
                _ => lines.push(name.clone()),
            }
        }
    }
    lines
}

fn line_segments(points: &[Point]) -> Vec<PathSegment> {
    let mut segments = Vec::new();
    for (index, point) in points.iter().enumerate() {
        if index == 0 {
            segments.push(PathSegment::new('M', vec![point.x, point.y]));
        } else {
            segments.push(PathSegment::new('L', vec![point.x, point.y]));
        }
    }
    segments
}

fn content_frame(
    builder: &mut DrawBuilder,
    index: usize,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    lines: &[String],
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    font: &FontSpec,
    theme: &crate::dialect_profile::DialectTheme,
) {
    builder.shape(
        format!("content-shape-{index}"),
        x,
        y,
        width,
        height,
        theme.fill,
        theme.stroke,
    );
    let extent = measure_label_lines(metrics, font, lines);
    let _ = builder.text_styled(
        format!("content-text-{index}"),
        x + 8.0,
        y + 4.0 + extent.ascent,
        lines,
        "start",
        theme.font_size,
        theme.text_color,
        Some(theme.font_family),
        theme.text_bold,
    );
}

#[allow(clippy::too_many_arguments)]
fn materialize_table(
    op: &Operation,
    index: &mut usize,
    cursor_y: &mut f64,
    start_x: f64,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    font: &FontSpec,
    builder: &mut DrawBuilder,
    theme: &crate::dialect_profile::DialectTheme,
) -> f64 {
    let Some(info) = table_info(op) else {
        return start_x;
    };
    let table_id = attr_str_opt(op, "id").unwrap_or("table").to_string();
    let ncols = info
        .columns
        .len()
        .max(info.rows.iter().map(Vec::len).max().unwrap_or(0))
        .max(1);
    if let Some(caption) = info.caption.filter(|c| !c.is_empty()) {
        let extent = measure_label_lines(metrics, font, std::slice::from_ref(&caption));
        let _ = builder.text_styled(
            format!("table-caption:{}", table_id),
            start_x,
            *cursor_y + extent.ascent,
            &[caption],
            "start",
            theme.font_size,
            theme.text_color,
            Some(theme.font_family),
            theme.text_bold,
        );
        *cursor_y += extent.height + 4.0;
    }
    let mut rows: Vec<(Vec<String>, bool)> = Vec::new();
    if info.header && !info.columns.is_empty() {
        rows.push((info.columns.iter().map(|c| c.name.clone()).collect(), true));
    }
    for row in &info.rows {
        let mut padded = row.clone();
        padded.resize(ncols, String::new());
        rows.push((padded, false));
    }
    if rows.is_empty() && !info.columns.is_empty() {
        rows.push((info.columns.iter().map(|c| c.name.clone()).collect(), true));
    }
    let mut col_w = vec![60.0f64; ncols];
    for (cells, _) in &rows {
        for (c, cell) in cells.iter().enumerate().take(ncols) {
            let extent = measure_label_lines(metrics, font, std::slice::from_ref(cell));
            col_w[c] = col_w[c].max((extent.width + 16.0).max(60.0));
        }
    }
    let row_h = measure_label_lines(metrics, font, &["Mg".to_string()]).height + 8.0;
    let table_top = *cursor_y;
    for (r, (cells, header)) in rows.iter().enumerate() {
        let y = table_top + r as f64 * row_h;
        let mut x = start_x;
        for (c, cell) in cells.iter().enumerate() {
            let w = col_w[c];
            let fill = if *header { "#eef2f7" } else { "#ffffff" };
            builder.shape(
                format!("table-cell:{}:{r}:{c}", table_id),
                x,
                y,
                w,
                row_h,
                fill,
                theme.stroke,
            );
            if !cell.is_empty() {
                let extent = measure_label_lines(metrics, font, std::slice::from_ref(cell));
                let _ = builder.text_styled(
                    format!("table-text:{}:{r}:{c}", table_id),
                    x + w / 2.0,
                    y + (row_h - extent.height) / 2.0 + extent.ascent,
                    std::slice::from_ref(cell),
                    "middle",
                    theme.font_size,
                    theme.text_color,
                    Some(theme.font_family),
                    theme.text_bold,
                );
            }
            x += w;
        }
    }
    let total_w: f64 = col_w.iter().sum();
    *cursor_y = table_top + rows.len() as f64 * row_h;
    if let Some(notes) = info.notes.filter(|n| !n.is_empty()) {
        let extent = measure_label_lines(metrics, font, std::slice::from_ref(&notes));
        let _ = builder.text_styled(
            format!("table-notes:{}", table_id),
            start_x,
            *cursor_y + extent.ascent + 4.0,
            &[notes],
            "start",
            (theme.font_size - 2.0).max(1.0),
            theme.text_color,
            Some(theme.font_family),
            theme.text_bold,
        );
        *cursor_y += extent.height + 4.0;
    }
    *index += 1;
    start_x + total_w
}

pub(crate) struct ContentLayout {
    pub(crate) width: f64,
    pub(crate) height: f64,
    pub(crate) exact_canvas: Option<(f64, f64)>,
    pub(crate) view_box: Option<(f64, f64, f64, f64)>,
    pub(crate) suppress_background: bool,
}

fn plantuml_text_profile(
    op: &Operation,
    profile: DialectProfile,
    builder: &mut DrawBuilder,
) -> Option<(f64, f64)> {
    if profile != DialectProfile::PlantUml {
        return None;
    }
    let kind = attr_str_opt(op, "text_kind")?.trim().to_ascii_lowercase();
    let id = attr_str_opt(op, "id").unwrap_or("text");
    let content = attr_str_opt(op, "content").unwrap_or("");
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
                "#000000",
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
                "#000000",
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
                        "#000000",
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
                        "#000000",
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
                        "#000000",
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
                    "#000000",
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

fn plantuml_unsupported_release_profile(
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
        let map = attr_dict(op, "extension")?;
        attr_str_opt_from(map, "kind")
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
            "#000000",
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

fn plantuml_title_profile(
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
        let map = attr_dict(extension, "extension")?;
        if attr_str_opt_from(map, "diagram_kind") == Some("dot") {
            return Some((100.0, 100.0));
        }
    }
    let metadata = ops
        .iter()
        .find(|op| op.name == "plantuml.metadata")
        .and_then(|op| attr_dict(op, "metadata"))?;
    let title = attr_str_opt_from(metadata, "title")?;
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
        "#000000",
        Some("sans-serif"),
        true,
    );
    Some((canvas_w, canvas_h))
}

fn attr_str_opt_from<'a>(map: &'a BTreeMap<String, Attr>, key: &str) -> Option<&'a str> {
    match map.get(key) {
        Some(Attr::Str(value)) => Some(value.as_str()),
        _ => None,
    }
}

fn materialize_non_graph(
    ops: &[&Operation],
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    font: &FontSpec,
    builder: &mut DrawBuilder,
    start_y: f64,
    profile: DialectProfile,
) -> Option<ContentLayout> {
    let theme = profile.theme();
    #[cfg(feature = "text-mermaid")]
    if profile == DialectProfile::Mermaid
        && let Some(layout) = crate::dialect::mermaid::chart::materialize(ops, builder)
    {
        return Some(layout);
    }
    #[cfg(feature = "text-plantuml")]
    if profile == DialectProfile::PlantUml
        && let Some((w, h)) =
            crate::dialect::plantuml::profile::materialize_extension_profile(ops, metrics, builder)
    {
        return Some(ContentLayout {
            width: w,
            height: h,
            exact_canvas: Some((w, h)),
            view_box: None,
            suppress_background: false,
        });
    }
    if let Some((w, h)) = plantuml_unsupported_release_profile(ops, profile, metrics, builder) {
        return Some(ContentLayout {
            width: w,
            height: h,
            exact_canvas: Some((w, h)),
            view_box: None,
            suppress_background: false,
        });
    }
    if let Some((w, h)) = plantuml_title_profile(ops, profile, builder) {
        return Some(ContentLayout {
            width: w,
            height: h,
            exact_canvas: Some((w, h)),
            view_box: None,
            suppress_background: false,
        });
    }
    let mut cursor_y = start_y;
    let mut max_right = 1.0f64;
    let mut index = 0usize;
    let mut emitted = false;
    let mut exact_canvas: Option<(f64, f64)> = None;
    for op in ops {
        let mut lines: Vec<String> = Vec::new();
        let mut title: Option<String> = None;
        if profile == DialectProfile::D2 && op.name == "diagram.text" {
            continue;
        }
        match op.name.as_str() {
            "diagram.table" => {
                let right = materialize_table(
                    op,
                    &mut index,
                    &mut cursor_y,
                    start_y,
                    metrics,
                    font,
                    builder,
                    &theme,
                );
                max_right = max_right.max(right);
                cursor_y += 8.0;
                emitted = true;
                continue;
            }
            "diagram.chart" => {
                if let Some(chart) = chart_info(op) {
                    title = Some(chart.title.unwrap_or_else(|| chart.kind.clone()));
                    if !chart.categories.is_empty() {
                        lines.push(chart.categories.join(", "));
                    }
                    for series in chart.series {
                        if let Some(name) = series.name {
                            lines.push(name);
                        }
                    }
                    for slice in chart.slices {
                        lines.push(slice.label);
                    }
                }
            }
            "diagram.text" => {
                if let Some((w, h)) = plantuml_text_profile(op, profile, builder) {
                    exact_canvas = Some(match exact_canvas {
                        Some((ew, eh)) => (ew.max(w), eh.max(h)),
                        None => (w, h),
                    });
                    max_right = max_right.max(w);
                    cursor_y = cursor_y.max(h);
                    emitted = true;
                    index += 1;
                    continue;
                }
                let content = attr_str_opt(op, "content").unwrap_or("");
                lines.extend(content.lines().take(16).map(str::to_string));
            }
            _ => continue,
        }
        if let Some(title) = title
            && !title.is_empty()
        {
            lines.insert(0, title);
        }
        if lines.is_empty() {
            continue;
        }
        let extent = measure_label_lines(metrics, font, &lines);
        let width = extent.width + 16.0;
        let height = extent.height + 8.0;
        let x = 8.0;
        let y = cursor_y;
        content_frame(
            builder, index, x, y, width, height, &lines, metrics, font, &theme,
        );
        max_right = max_right.max(x + width);
        cursor_y += height + 8.0;
        index += 1;
        emitted = true;
    }
    emitted.then_some(ContentLayout {
        width: if let Some((w, _)) = exact_canvas {
            w
        } else {
            max_right + 8.0
        },
        height: if let Some((_, h)) = exact_canvas {
            h
        } else {
            (cursor_y + 8.0).max(1.0)
        },
        exact_canvas,
        view_box: None,
        suppress_background: false,
    })
}

#[allow(clippy::too_many_arguments)]
fn emit_explicit_shape(
    builder: &mut DrawBuilder,
    id: String,
    geom: &BTreeMap<String, Attr>,
    fill: &str,
    stroke: &str,
    stroke_width: f64,
    shape: &str,
    stroke_extra: &[(&str, &str)],
) {
    let mut geometry = geom.clone();
    geometry.insert("shape".to_string(), Attr::str(shape));
    builder.shape_geometry_styled(id, geometry, fill, stroke, stroke_width, stroke_extra);
}

fn theme_stroke_extra(
    theme: &DialectTheme,
    cap: bool,
    join: bool,
) -> Vec<(&'static str, &'static str)> {
    let mut extra = Vec::new();
    if cap && let Some(value) = theme.edge_linecap {
        extra.push(("cap", value));
    }
    if join {
        if let Some(value) = theme.shape_linejoin {
            extra.push(("join", value));
        } else if let Some(value) = theme.edge_linejoin {
            extra.push(("join", value));
        }
    }
    extra
}

fn d2_segment_intersection(u0: Point, u1: Point, v0: Point, v1: Point) -> Option<Point> {
    let udx = u1.x - u0.x;
    let vdx = v1.x - v0.x;
    let uvdx = v0.x - u0.x;
    let udy = u1.y - u0.y;
    let vdy = v1.y - v0.y;
    let uvdy = v0.y - u0.y;
    let denom = udy * vdx - udx * vdy;
    if denom == 0.0 {
        return None;
    }
    let s = (vdx * uvdy - vdy * uvdx) / denom;
    let t = (udx * uvdy - udy * uvdx) / denom;
    if !(0.0..=1.0).contains(&s) || !(0.0..=1.0).contains(&t) {
        return None;
    }
    Some(Point::new(
        u0.x + (s * udx).round(),
        u0.y + (s * udy).round(),
    ))
}

fn d2_box_intersections(bbox: (f64, f64, f64, f64), start: Point, end: Point) -> Vec<Point> {
    let (x, y, w, h) = bbox;
    let tl = Point::new(x, y);
    let tr = Point::new(x + w, y);
    let br = Point::new(x + w, y + h);
    let bl = Point::new(x, y + h);
    let mut pts = Vec::new();
    for (a, b) in [(tl, tr), (tr, br), (br, bl), (bl, tl)] {
        if let Some(p) = d2_segment_intersection(start, end, a, b) {
            pts.push(p);
        }
    }
    pts
}

fn d2_postprocess_route(
    points: &[Point],
    src_box: (f64, f64, f64, f64),
    dst_box: (f64, f64, f64, f64),
    same_node: bool,
) -> Vec<Point> {
    let mut pts = points.to_vec();
    if pts.len() < 2 {
        return pts;
    }
    if !same_node {
        let mut start_index = 0usize;
        let mut end_index = pts.len() - 1;
        let mut start = pts[0];
        let mut end = pts[end_index];
        for i in 1..pts.len() {
            let seg_a = pts[i - 1];
            let seg_b = pts[i];
            let src_ints = d2_box_intersections(src_box, seg_a, seg_b);
            if let Some(p) = src_ints.first() {
                start = *p;
                start_index = i - 1;
            }
            let dst_ints = d2_box_intersections(dst_box, seg_a, seg_b);
            if let Some(p) = dst_ints.first() {
                end = *p;
                end_index = i;
                break;
            }
        }
        pts = pts[start_index..=end_index].to_vec();
        pts[0] = start;
        let last = pts.len() - 1;
        pts[last] = end;
    }
    if pts.len() >= 2 {
        let last = pts.len() - 1;
        let src_ints = d2_box_intersections(src_box, pts[1], pts[0]);
        if let Some(p) = src_ints.first() {
            pts[0] = *p;
        }
        let dst_ints = d2_box_intersections(dst_box, pts[last - 1], pts[last]);
        if let Some(p) = dst_ints.first() {
            pts[last] = *p;
        }
    }
    pts
}

fn d2_trace_shape_is_rect(shape: &str) -> bool {
    matches!(
        shape,
        "" | "rect"
            | "rectangle"
            | "square"
            | "real-square"
            | "image"
            | "text"
            | "code"
            | "class"
            | "sql_table"
            | "table"
    )
}

fn d2_path_number(tokens: &mut std::slice::Iter<'_, &str>) -> Option<f64> {
    tokens.next()?.parse::<f64>().ok()
}

fn d2_path_perimeter(
    shape: &str,
    bbox: (f64, f64, f64, f64),
) -> (
    Vec<(Point, Point)>,
    Vec<[Point; 4]>,
    Option<(Point, f64, f64)>,
) {
    let (x, y, w, h) = bbox;
    if matches!(shape, "oval" | "circle") {
        return (
            Vec::new(),
            Vec::new(),
            Some((Point::new(x + w / 2.0, y + h / 2.0), w / 2.0, h / 2.0)),
        );
    }
    let paths = d2_shape_paths(shape, x, y, w, h);
    let mut lines = Vec::new();
    let mut cubics = Vec::new();
    for path in paths {
        let toks: Vec<&str> = path.split_whitespace().collect();
        let mut it = toks.iter();
        let mut cur = Point::new(0.0, 0.0);
        let mut start = cur;
        while let Some(cmd) = it.next() {
            match *cmd {
                "M" => {
                    if let (Some(px), Some(py)) = (d2_path_number(&mut it), d2_path_number(&mut it))
                    {
                        cur = Point::new(px, py);
                        start = cur;
                    }
                }
                "L" => {
                    if let (Some(px), Some(py)) = (d2_path_number(&mut it), d2_path_number(&mut it))
                    {
                        let p = Point::new(px, py);
                        if p != cur {
                            lines.push((cur, p));
                        }
                        cur = p;
                    }
                }
                "H" => {
                    if let Some(px) = d2_path_number(&mut it) {
                        let p = Point::new(px, cur.y);
                        if p != cur {
                            lines.push((cur, p));
                        }
                        cur = p;
                    }
                }
                "V" => {
                    if let Some(py) = d2_path_number(&mut it) {
                        let p = Point::new(cur.x, py);
                        if p != cur {
                            lines.push((cur, p));
                        }
                        cur = p;
                    }
                }
                "C" => {
                    let vals = [
                        d2_path_number(&mut it),
                        d2_path_number(&mut it),
                        d2_path_number(&mut it),
                        d2_path_number(&mut it),
                        d2_path_number(&mut it),
                        d2_path_number(&mut it),
                    ];
                    if let [Some(x1), Some(y1), Some(x2), Some(y2), Some(x3), Some(y3)] = vals {
                        let p0 = cur;
                        let p1 = Point::new(x1, y1);
                        let p2 = Point::new(x2, y2);
                        let p3 = Point::new(x3, y3);
                        cubics.push([p0, p1, p2, p3]);
                        cur = p3;
                    }
                }
                "Z" => {
                    if cur != start {
                        lines.push((cur, start));
                    }
                    cur = start;
                }
                _ => {}
            }
        }
    }
    (lines, cubics, None)
}

fn d2_trace_line_hits(a: Point, b: Point, c: Point, d: Point) -> Option<Point> {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let ex = d.x - c.x;
    let ey = d.y - c.y;
    let denom = dy * ex - dx * ey;
    if denom == 0.0 {
        return None;
    }
    let ux = c.x - a.x;
    let uy = c.y - a.y;
    let s = (ex * uy - ey * ux) / denom;
    let t = (dx * uy - dy * ux) / denom;
    if !(0.0..=1.0).contains(&s) || !(0.0..=1.0).contains(&t) {
        return None;
    }
    Some(Point::new(a.x + s * dx, a.y + s * dy))
}

fn d2_ellipse_hits(center: Point, rx: f64, ry: f64, seg_a: Point, seg_b: Point) -> Vec<Point> {
    let mut out = Vec::new();
    if rx <= 0.0 || ry <= 0.0 {
        return out;
    }
    let x1 = seg_a.x - center.x;
    let y1 = seg_a.y - center.y;
    let x2 = seg_b.x - center.x;
    let y2 = seg_b.y - center.y;
    let a2 = rx * rx;
    let b2 = ry * ry;
    if x1 == x2 {
        let disc = a2 - x1 * x1;
        if disc < 0.0 {
            return out;
        }
        let iy = ry * disc.sqrt() / rx;
        let is_on = |py: f64| {
            let mut ys = [py, y1, y2];
            ys.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            ys[1] == py
        };
        if is_on(iy) {
            out.push(Point::new(x1 + center.x, iy + center.y));
        }
        if iy != 0.0 && is_on(-iy) {
            out.push(Point::new(x1 + center.x, -iy + center.y));
        }
        return out;
    }
    let m = (y2 - y1) / (x2 - x1);
    let c = y1 - m * x1;
    let denom = a2 * m * m + b2;
    let inner = a2 * b2 * (denom - c * c);
    if inner < -1e-6 {
        return out;
    }
    let root = inner.max(0.0).sqrt();
    let i1 = Point::new((-m * c * a2 + root) / denom, (c * b2 + m * root) / denom);
    let i2 = Point::new((-m * c * a2 - root) / denom, (c * b2 - m * root) / denom);
    let is_on = |p: Point| {
        let dx = x2 - x1;
        let dy = y2 - y1;
        let len2 = dx * dx + dy * dy;
        if len2 == 0.0 {
            return false;
        }
        let t = ((p.x - x1) * dx + (p.y - y1) * dy) / len2;
        (-1e-6..=1.0 + 1e-6).contains(&t)
    };
    if is_on(i1) {
        out.push(Point::new(i1.x + center.x, i1.y + center.y));
    }
    if (i1.x - i2.x).abs() > 1e-9 && is_on(i2) {
        out.push(Point::new(i2.x + center.x, i2.y + center.y));
    }
    out
}

fn d2_trace_to_shape_border(
    shape: &str,
    bbox: (f64, f64, f64, f64),
    rect_point: Point,
    prev_point: Point,
) -> Option<Point> {
    if d2_trace_shape_is_rect(shape) {
        return None;
    }
    let (_, _, w, h) = bbox;
    let mut scale_size = w;
    if prev_point.x == rect_point.x {
        scale_size = h;
    }
    let vx = rect_point.x - prev_point.x;
    let vy = rect_point.y - prev_point.y;
    let len = (vx * vx + vy * vy).sqrt();
    if len == 0.0 {
        return None;
    }
    let new_len = len + scale_size;
    let extended_end = Point::new(
        prev_point.x + vx / len * new_len,
        prev_point.y + vy / len * new_len,
    );
    let (lines, cubics, ellipse) = d2_path_perimeter(shape, bbox);
    let mut closest: Option<(f64, Point)> = None;
    let mut consider = |p: Point| {
        let dx = rect_point.x - p.x;
        let dy = rect_point.y - p.y;
        let d = (dx * dx + dy * dy).sqrt();
        if closest.as_ref().is_none_or(|(best, _)| d < *best) {
            closest = Some((d, p));
        }
    };
    if let Some((center, rx, ry)) = ellipse {
        for p in d2_ellipse_hits(center, rx, ry, prev_point, extended_end) {
            consider(p);
        }
    }
    for (a, b) in lines {
        if let Some(p) = d2_segment_intersection(a, b, prev_point, extended_end) {
            consider(p);
        }
    }
    for cp in cubics {
        let mut prev = cp[0];
        for step in 1..=24 {
            let t = step as f64 / 24.0;
            let u = 1.0 - t;
            let p = Point::new(
                u * u * u * cp[0].x
                    + 3.0 * u * u * t * cp[1].x
                    + 3.0 * u * t * t * cp[2].x
                    + t * t * t * cp[3].x,
                u * u * u * cp[0].y
                    + 3.0 * u * u * t * cp[1].y
                    + 3.0 * u * t * t * cp[2].y
                    + t * t * t * cp[3].y,
            );
            if let Some(hit) = d2_trace_line_hits(prev, p, prev_point, extended_end) {
                consider(hit);
            }
            prev = p;
        }
    }
    let (_, p) = closest?;
    let px = (p.x as f32) as f64;
    let py = (p.y as f32) as f64;
    Some(Point::new(px.round(), py.round()))
}

fn d2_outside_label_box(
    bbox: (f64, f64, f64, f64),
    label: (f64, f64, &str),
) -> Option<((f64, f64, f64, f64), &'static str)> {
    let (x, y, w, h) = bbox;
    let (lw, lh, pos) = label;
    if !pos.starts_with("OUTSIDE") {
        return None;
    }
    let pos_static = match pos {
        "OUTSIDE_TOP_LEFT" => "OUTSIDE_TOP_LEFT",
        "OUTSIDE_TOP_CENTER" => "OUTSIDE_TOP_CENTER",
        "OUTSIDE_TOP_RIGHT" => "OUTSIDE_TOP_RIGHT",
        "OUTSIDE_LEFT_TOP" => "OUTSIDE_LEFT_TOP",
        "OUTSIDE_LEFT_MIDDLE" => "OUTSIDE_LEFT_MIDDLE",
        "OUTSIDE_LEFT_BOTTOM" => "OUTSIDE_LEFT_BOTTOM",
        "OUTSIDE_RIGHT_TOP" => "OUTSIDE_RIGHT_TOP",
        "OUTSIDE_RIGHT_MIDDLE" => "OUTSIDE_RIGHT_MIDDLE",
        "OUTSIDE_RIGHT_BOTTOM" => "OUTSIDE_RIGHT_BOTTOM",
        "OUTSIDE_BOTTOM_LEFT" => "OUTSIDE_BOTTOM_LEFT",
        "OUTSIDE_BOTTOM_CENTER" => "OUTSIDE_BOTTOM_CENTER",
        "OUTSIDE_BOTTOM_RIGHT" => "OUTSIDE_BOTTOM_RIGHT",
        _ => return None,
    };
    let (lx, ly) = d2_label_top_left(pos_static, x, y, w, h, lw, lh);
    Some(((lx - 5.0, ly, lw + 10.0, lh), pos_static))
}

fn d2_outer_label_hit(
    bbox: (f64, f64, f64, f64),
    pos: &str,
    from: Point,
    to: Point,
) -> Option<Point> {
    let hits = d2_box_intersections(bbox, from, to);
    if hits.is_empty() {
        return None;
    }
    let mut sorted = hits;
    match pos {
        "OUTSIDE_TOP_LEFT" | "OUTSIDE_TOP_CENTER" | "OUTSIDE_TOP_RIGHT" => {
            sorted.sort_by(|a, b| a.y.partial_cmp(&b.y).unwrap_or(std::cmp::Ordering::Equal));
        }
        "OUTSIDE_BOTTOM_LEFT" | "OUTSIDE_BOTTOM_CENTER" | "OUTSIDE_BOTTOM_RIGHT" => {
            sorted.sort_by(|a, b| b.y.partial_cmp(&a.y).unwrap_or(std::cmp::Ordering::Equal));
        }
        "OUTSIDE_LEFT_TOP" | "OUTSIDE_LEFT_MIDDLE" | "OUTSIDE_LEFT_BOTTOM" => {
            sorted.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));
        }
        "OUTSIDE_RIGHT_TOP" | "OUTSIDE_RIGHT_MIDDLE" | "OUTSIDE_RIGHT_BOTTOM" => {
            sorted.sort_by(|a, b| b.x.partial_cmp(&a.x).unwrap_or(std::cmp::Ordering::Equal));
        }
        _ => {}
    }
    sorted.first().copied()
}

fn d2_modifier_offset(op: Option<&Operation>) -> (f64, f64) {
    let mut offset = 0.0;
    if d2_style_flag(op, "3d") {
        offset += 15.0;
    }
    if d2_style_flag(op, "multiple") {
        offset += 10.0;
    }
    (offset, offset)
}

fn d2_shift_trace_box(
    bbox: (f64, f64, f64, f64),
    modifier: (f64, f64),
    endpoint: Point,
) -> Option<(f64, f64, f64, f64)> {
    let (dx, dy) = modifier;
    let (x, y, w, h) = bbox;
    if (dx != 0.0 || dy != 0.0) && endpoint.x > x + dx && endpoint.y < y + h - dy {
        Some((x + dx, y - dy, w, h))
    } else {
        None
    }
}

fn d2_point_in_box(p: Point, bbox: (f64, f64, f64, f64)) -> bool {
    let (x, y, w, h) = bbox;
    !(p.x < x || x + w < p.x || p.y < y || y + h < p.y)
}

fn d2_shift_label_box(
    label: Option<((f64, f64, f64, f64), &str)>,
    shape_box: Option<(f64, f64, f64, f64)>,
    modifier: (f64, f64),
    endpoint: Point,
) -> Option<((f64, f64, f64, f64), &str)> {
    let (bbox, pos) = label?;
    let (dx, dy) = modifier;
    let shifted = shape_box.is_some_and(|shape| {
        (dx != 0.0 || dy != 0.0) && endpoint.x > shape.0 + dx && endpoint.y < shape.1 + shape.3 - dy
    });
    if shifted {
        Some(((bbox.0 + dx, bbox.1 - dy, bbox.2, bbox.3), pos))
    } else {
        Some((bbox, pos))
    }
}

fn d2_trace_route_ends(
    route: &mut Vec<Point>,
    src_shape: Option<&str>,
    dst_shape: Option<&str>,
    src_box: Option<(f64, f64, f64, f64)>,
    dst_box: Option<(f64, f64, f64, f64)>,
    src_label: Option<((f64, f64, f64, f64), &str)>,
    dst_label: Option<((f64, f64, f64, f64), &str)>,
    src_modifier: (f64, f64),
    dst_modifier: (f64, f64),
) {
    if route.len() < 2 {
        return;
    }
    let src_label = d2_shift_label_box(src_label, src_box, src_modifier, route[0]);
    let src_hit =
        src_label.and_then(|(bbox, pos)| d2_outer_label_hit(bbox, pos, route[1], route[0]));
    if let Some(p) = src_hit {
        route[0] = p;
    } else {
        let mut src_trace_box = src_box;
        if let Some(bbox) = src_box
            && let Some(shifted) = d2_shift_trace_box(bbox, src_modifier, route[0])
        {
            if let Some(p) = d2_box_intersections(shifted, route[1], route[0]).first() {
                route[0] = *p;
            }
            src_trace_box = Some(shifted);
        }
        if let (Some(shape), Some(bbox)) = (src_shape, src_trace_box)
            && let Some(p) = d2_trace_to_shape_border(shape, bbox, route[0], route[1])
        {
            route[0] = p;
        }
    }
    let last = route.len() - 1;
    let dst_label = d2_shift_label_box(dst_label, dst_box, dst_modifier, route[last]);
    if let Some((bbox, pos)) = dst_label {
        let mut end_idx = route.len() - 1;
        while end_idx > 1 && d2_point_in_box(route[end_idx - 1], bbox) {
            end_idx -= 1;
        }
        if let Some(p) = d2_outer_label_hit(bbox, pos, route[end_idx - 1], route[end_idx]) {
            route[end_idx] = p;
            if end_idx > 1 {
                let dx = route[end_idx - 1].x - p.x;
                let dy = route[end_idx - 1].y - p.y;
                if (dx * dx + dy * dy).sqrt() < 10.0 {
                    route[end_idx - 1] = p;
                    end_idx -= 1;
                }
            }
            route.truncate(end_idx + 1);
            return;
        }
    }
    let n = route.len();
    let dst_hit =
        dst_label.and_then(|(bbox, pos)| d2_outer_label_hit(bbox, pos, route[n - 2], route[n - 1]));
    if let Some(p) = dst_hit {
        route[n - 1] = p;
    } else {
        let mut dst_trace_box = dst_box;
        if let Some(bbox) = dst_box
            && let Some(shifted) = d2_shift_trace_box(bbox, dst_modifier, route[n - 1])
        {
            if let Some(p) = d2_box_intersections(shifted, route[n - 2], route[n - 1]).first() {
                route[n - 1] = *p;
            }
            dst_trace_box = Some(shifted);
        }
        if let (Some(shape), Some(bbox)) = (dst_shape, dst_trace_box)
            && let Some(p) = d2_trace_to_shape_border(shape, bbox, route[n - 1], route[n - 2])
        {
            route[n - 1] = p;
        }
    }
}

fn d2_adjust_cluster_route_point(
    p: &mut Point,
    raw: (f64, f64, f64, f64),
    fitted: (f64, f64, f64, f64),
) {
    let (rx, ry, rw, rh) = raw;
    let (fx, fy, fw, fh) = fitted;
    let eps = 1.0;
    if (p.y - ry).abs() <= eps {
        p.y += fy - ry;
    } else if (p.y - (ry + rh)).abs() <= eps {
        p.y += (fy + fh) - (ry + rh);
    }
    if (p.x - rx).abs() <= eps {
        p.x += fx - rx;
    } else if (p.x - (rx + rw)).abs() <= eps {
        p.x += (fx + fw) - (rx + rw);
    }
}

fn d2_simplify_route(points: &[Point]) -> Vec<Point> {
    if points.len() <= 2 {
        return points.to_vec();
    }
    let mut out: Vec<Point> = vec![points[0]];
    for i in 1..points.len() - 1 {
        let prev = *out.last().expect("route has start");
        let cur = points[i];
        let next = points[i + 1];
        let ax = cur.x - prev.x;
        let ay = cur.y - prev.y;
        let bx = next.x - cur.x;
        let by = next.y - cur.y;
        let cross = ax * by - ay * bx;
        let dot = ax * bx + ay * by;
        if cross.abs() > 1e-6 || dot < 0.0 {
            out.push(cur);
        }
    }
    out.push(*points.last().expect("route has end"));
    out
}

fn d2_curve_route(points: &[Point]) -> (Vec<Point>, bool) {
    if points.len() <= 2 {
        return (points.to_vec(), false);
    }
    let vectors: Vec<(f64, f64)> = points
        .windows(2)
        .map(|w| (w[1].x - w[0].x, w[1].y - w[0].y))
        .collect();
    let mut path = vec![points[0]];
    if vectors.len() > 1 {
        let v0 = vectors[0];
        path.push(Point::new(
            points[0].x + v0.0 * 0.8,
            points[0].y + v0.1 * 0.8,
        ));
        if vectors.len() >= 3 {
            for i in 1..vectors.len() - 2 {
                let p = points[i];
                let v = vectors[i];
                path.push(Point::new(p.x + v.0 * 0.2, p.y + v.1 * 0.2));
                path.push(Point::new(p.x + v.0 * 0.5, p.y + v.1 * 0.5));
                path.push(Point::new(p.x + v.0 * 0.8, p.y + v.1 * 0.8));
            }
        }
        let last_pt = points[points.len() - 2];
        let last_v = vectors[vectors.len() - 1];
        path.push(Point::new(
            last_pt.x + last_v.0 * 0.2,
            last_pt.y + last_v.1 * 0.2,
        ));
        path.push(*points.last().expect("route has end"));
        (path, true)
    } else {
        (points.to_vec(), false)
    }
}

fn d2_arrow_adjustment(
    start: Point,
    end: Point,
    has_arrow: bool,
    edge_stroke: f64,
    shape_stroke: f64,
) -> Point {
    let mut distance = (edge_stroke + shape_stroke) / 2.0;
    if has_arrow {
        distance += edge_stroke;
    }
    let vx = end.x - start.x;
    let vy = end.y - start.y;
    let len = (vx * vx + vy * vy).sqrt();
    if len == 0.0 {
        return Point::new(0.0, 0.0);
    }
    Point::new(-distance * vx / len, -distance * vy / len)
}

fn d2_truncate_point(point: Point) -> Point {
    let trunc = |v: f64| (v * 1000.0) as i64 as f64 / 1000.0;
    Point::new(trunc(point.x) as f32 as f64, trunc(point.y) as f32 as f64)
}

fn d2_truncate_route(points: &mut [Point]) {
    for point in points {
        *point = d2_truncate_point(*point);
    }
}

fn d2_route_midpoint(points: &[Point]) -> Option<Point> {
    if points.len() < 2 {
        return points.first().copied();
    }
    let mut total = 0.0f64;
    for pair in points.windows(2) {
        let dx = pair[1].x - pair[0].x;
        let dy = pair[1].y - pair[0].y;
        total += (dx * dx + dy * dy).sqrt();
    }
    if total <= 0.0 {
        return points.first().copied();
    }
    let target = total / 2.0;
    let mut remaining = target;
    for pair in points.windows(2) {
        let dx = pair[1].x - pair[0].x;
        let dy = pair[1].y - pair[0].y;
        let len = (dx * dx + dy * dy).sqrt();
        if remaining <= len && len > 0.0 {
            let t = remaining / len;
            return Some(Point::new(pair[0].x + dx * t, pair[0].y + dy * t));
        }
        remaining -= len;
    }
    points.last().copied()
}

fn d2_edge_segments(
    route: &[Point],
    src_arrow: bool,
    dst_arrow: bool,
    edge_stroke: f64,
    src_shape_stroke: f64,
    dst_shape_stroke: f64,
) -> Vec<PathSegment> {
    if route.len() < 2 {
        return Vec::new();
    }
    let (mut curve, is_curve) = d2_curve_route(route);
    d2_truncate_route(&mut curve);
    let route = curve.as_slice();
    let src_adj = d2_arrow_adjustment(route[1], route[0], src_arrow, edge_stroke, src_shape_stroke);
    let n = route.len();
    let dst_adj = d2_arrow_adjustment(
        route[n - 2],
        route[n - 1],
        dst_arrow,
        edge_stroke,
        dst_shape_stroke,
    );
    let mut segments = Vec::new();
    if is_curve && route.len() >= 4 {
        segments.push(PathSegment::new(
            'M',
            vec![curve[0].x + src_adj.x, curve[0].y + src_adj.y],
        ));
        let mut i = 1usize;
        while i + 2 < curve.len() {
            let last = i + 3 == curve.len();
            let (cx, cy) = if last {
                (curve[i + 2].x + dst_adj.x, curve[i + 2].y + dst_adj.y)
            } else {
                (curve[i + 2].x, curve[i + 2].y)
            };
            segments.push(PathSegment::new(
                'C',
                vec![
                    curve[i].x,
                    curve[i].y,
                    curve[i + 1].x,
                    curve[i + 1].y,
                    cx,
                    cy,
                ],
            ));
            i += 3;
        }
    } else {
        segments.push(PathSegment::new(
            'M',
            vec![route[0].x + src_adj.x, route[0].y + src_adj.y],
        ));
        for point in &route[1..route.len() - 1] {
            segments.push(PathSegment::new('L', vec![point.x, point.y]));
        }
        segments.push(PathSegment::new(
            'L',
            vec![route[n - 1].x + dst_adj.x, route[n - 1].y + dst_adj.y],
        ));
    }
    segments
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum D2Arrowhead {
    None,
    Arrow,
    UnfilledTriangle,
    Triangle,
    Diamond,
    FilledDiamond,
    Circle,
    FilledCircle,
    Cross,
    Box,
    FilledBox,
    Line,
    CfOne,
    CfMany,
    CfOneRequired,
    CfManyRequired,
}

impl D2Arrowhead {
    fn from_shape(shape: &str, filled: Option<bool>) -> Self {
        match shape {
            "none" => Self::None,
            "arrow" => Self::Arrow,
            "triangle" => {
                if filled == Some(false) {
                    Self::UnfilledTriangle
                } else {
                    Self::Triangle
                }
            }
            "diamond" => {
                if filled == Some(true) {
                    Self::FilledDiamond
                } else {
                    Self::Diamond
                }
            }
            "circle" => {
                if filled == Some(true) {
                    Self::FilledCircle
                } else {
                    Self::Circle
                }
            }
            "cross" => Self::Cross,
            "box" => {
                if filled == Some(true) {
                    Self::FilledBox
                } else {
                    Self::Box
                }
            }
            "line" => Self::Line,
            "cf-one" => Self::CfOne,
            "cf-many" => Self::CfMany,
            "cf-one-required" => Self::CfOneRequired,
            "cf-many-required" => Self::CfManyRequired,
            _ => {
                if filled == Some(false) {
                    Self::UnfilledTriangle
                } else {
                    Self::Triangle
                }
            }
        }
    }

    fn is_none(self) -> bool {
        matches!(self, Self::None)
    }

    fn dimensions(self, stroke_width: f64) -> (f64, f64) {
        let (base_w, base_h, w_mul, h_mul) = match self {
            Self::Arrow => (4.0, 4.0, 4.0, 4.0),
            Self::Triangle => (4.0, 4.0, 3.0, 4.0),
            Self::UnfilledTriangle => (7.0, 7.0, 3.0, 4.0),
            Self::Line => (0.0, 0.0, 5.0, 8.0),
            Self::FilledDiamond => (11.0, 7.0, 5.5, 3.5),
            Self::Diamond => (11.0, 9.0, 5.5, 4.5),
            Self::Cross => (7.0, 7.0, 5.0, 5.0),
            Self::FilledCircle | Self::Circle => (8.0, 8.0, 5.0, 5.0),
            Self::FilledBox | Self::Box => (6.0, 6.0, 5.0, 5.0),
            Self::CfOne | Self::CfMany | Self::CfOneRequired | Self::CfManyRequired => {
                (9.0, 9.0, 4.5, 4.5)
            }
            Self::None => (0.0, 0.0, 0.0, 0.0),
        };
        let clipped = stroke_width.max(2.0);
        (base_w + clipped * w_mul, base_h + clipped * h_mul)
    }
}

fn d2_fmt6(value: f64) -> String {
    format!("{:.6}", value)
}

fn d2_round6(value: f64) -> f64 {
    (value * 1_000_000.0).round() / 1_000_000.0
}

fn d2_round6_f64(value: f64) -> f64 {
    format!("{:.6}", value).parse().unwrap_or(value)
}

fn d2_bezier_curve_segment(
    p1: (f64, f64),
    p2: (f64, f64),
    p3: (f64, f64),
    p4: (f64, f64),
    t0: f64,
    t1: f64,
) -> ((f64, f64), (f64, f64), (f64, f64), (f64, f64)) {
    let u0 = 1.0 - t0;
    let u1 = 1.0 - t1;
    let q1 = (
        (u0 * u0 * u0) * p1.0
            + (3.0 * t0 * u0 * u0) * p2.0
            + (3.0 * t0 * t0 * u0) * p3.0
            + t0 * t0 * t0 * p4.0,
        (u0 * u0 * u0) * p1.1
            + (3.0 * t0 * u0 * u0) * p2.1
            + (3.0 * t0 * t0 * u0) * p3.1
            + t0 * t0 * t0 * p4.1,
    );
    let q2 = (
        (u0 * u0 * u1) * p1.0
            + (2.0 * t0 * u0 * u1 + u0 * u0 * t1) * p2.0
            + (t0 * t0 * u1 + 2.0 * u0 * t0 * t1) * p3.0
            + t0 * t0 * t1 * p4.0,
        (u0 * u0 * u1) * p1.1
            + (2.0 * t0 * u0 * u1 + u0 * u0 * t1) * p2.1
            + (t0 * t0 * u1 + 2.0 * u0 * t0 * t1) * p3.1
            + t0 * t0 * t1 * p4.1,
    );
    let q3 = (
        (u0 * u1 * u1) * p1.0
            + (t0 * u1 * u1 + 2.0 * u0 * t1 * u1) * p2.0
            + (2.0 * t0 * t1 * u1 + u0 * t1 * t1) * p3.0
            + t0 * t1 * t1 * p4.0,
        (u0 * u1 * u1) * p1.1
            + (t0 * u1 * u1 + 2.0 * u0 * t1 * u1) * p2.1
            + (2.0 * t0 * t1 * u1 + u0 * t1 * t1) * p3.1
            + t0 * t1 * t1 * p4.1,
    );
    let q4 = (
        (u1 * u1 * u1) * p1.0
            + (3.0 * t1 * u1 * u1) * p2.0
            + (3.0 * t1 * t1 * u1) * p3.0
            + t1 * t1 * t1 * p4.0,
        (u1 * u1 * u1) * p1.1
            + (3.0 * t1 * u1 * u1) * p2.1
            + (3.0 * t1 * t1 * u1) * p3.1
            + t1 * t1 * t1 * p4.1,
    );
    (q1, q2, q3, q4)
}

fn d2_split_segments(
    segments: &[PathSegment],
    percentage: f64,
) -> Option<(Vec<PathSegment>, Vec<PathSegment>)> {
    let mut total_len = 0.0f64;
    let mut prev = (0.0f64, 0.0f64);
    for seg in segments {
        match seg.cmd {
            'M' => {
                if seg.args.len() >= 2 {
                    prev = (seg.args[0], seg.args[1]);
                }
            }
            'L' => {
                if seg.args.len() >= 2 {
                    let next = (seg.args[0], seg.args[1]);
                    total_len += ((next.0 - prev.0).powi(2) + (next.1 - prev.1).powi(2)).sqrt();
                    prev = next;
                }
            }
            'C' => {
                if seg.args.len() >= 6 {
                    let next = (seg.args[4], seg.args[5]);
                    total_len += ((next.0 - prev.0).powi(2) + (next.1 - prev.1).powi(2)).sqrt();
                    prev = next;
                }
            }
            _ => return None,
        }
    }
    let mut path1: Vec<PathSegment> = Vec::new();
    let mut path2: Vec<PathSegment> = Vec::new();
    let mut sum_lens = 0.0f64;
    let mut past_half = false;
    let mut prev = (0.0f64, 0.0f64);
    for seg in segments {
        let cur;
        let cur_len;
        match seg.cmd {
            'M' => {
                if seg.args.len() < 2 {
                    return None;
                }
                cur = (seg.args[0], seg.args[1]);
                cur_len = 0.0;
            }
            'L' => {
                if seg.args.len() < 2 {
                    return None;
                }
                cur = (seg.args[0], seg.args[1]);
                cur_len = ((cur.0 - prev.0).powi(2) + (cur.1 - prev.1).powi(2)).sqrt();
            }
            'C' => {
                if seg.args.len() < 6 {
                    return None;
                }
                cur = (seg.args[4], seg.args[5]);
                cur_len = ((cur.0 - prev.0).powi(2) + (cur.1 - prev.1).powi(2)).sqrt();
            }
            _ => return None,
        }
        sum_lens += cur_len;
        if past_half {
            path2.push(seg.clone());
        } else if sum_lens < total_len * percentage || seg.cmd == 'M' && sum_lens == 0.0 {
            path1.push(seg.clone());
        } else {
            let t = (total_len * percentage - sum_lens + cur_len) / cur_len;
            match seg.cmd {
                'L' => {
                    let nx = (cur.0 - prev.0) * t + prev.0;
                    let ny = (cur.1 - prev.1) * t + prev.1;
                    path1.push(PathSegment::new('L', vec![nx, ny]));
                    path2.push(PathSegment::new('M', vec![nx, ny]));
                    path2.push(PathSegment::new('L', vec![cur.0, cur.1]));
                }
                'C' => {
                    let h1 = (seg.args[0], seg.args[1]);
                    let h2 = (seg.args[2], seg.args[3]);
                    let (_, q2, q3, q4) = d2_bezier_curve_segment(prev, h1, h2, cur, 0.0, 0.5);
                    path1.push(PathSegment::new(
                        'C',
                        vec![
                            d2_round6_f64(q2.0),
                            d2_round6_f64(q2.1),
                            d2_round6_f64(q3.0),
                            d2_round6_f64(q3.1),
                            d2_round6_f64(q4.0),
                            d2_round6_f64(q4.1),
                        ],
                    ));
                    let (q1, q2, q3, q4) = d2_bezier_curve_segment(prev, h1, h2, cur, 0.5, 1.0);
                    path2.push(PathSegment::new(
                        'M',
                        vec![d2_round6_f64(q1.0), d2_round6_f64(q1.1)],
                    ));
                    path2.push(PathSegment::new(
                        'C',
                        vec![
                            d2_round6_f64(q2.0),
                            d2_round6_f64(q2.1),
                            d2_round6_f64(q3.0),
                            d2_round6_f64(q3.1),
                            d2_round6_f64(q4.0),
                            d2_round6_f64(q4.1),
                        ],
                    ));
                }
                'M' if path2.len() >= 2 => {
                    path2.push(seg.clone());
                }
                _ => {}
            }
            past_half = true;
        }
        prev = cur;
    }
    if path2.is_empty() {
        None
    } else {
        Some((path1, path2))
    }
}

fn d2_round_segments(segments: &[PathSegment]) -> Vec<PathSegment> {
    segments
        .iter()
        .map(|segment| {
            PathSegment::new(
                segment.cmd,
                segment.args.iter().map(|arg| d2_round6(*arg)).collect(),
            )
        })
        .collect()
}

fn d2_sw_attr(width: f64) -> String {
    if (width - width.round()).abs() < 1e-9 {
        format!("{}", width.round() as i64)
    } else {
        d2_fmt6(width)
    }
}

fn d2_marker_attr(
    is_target: bool,
    arrowhead: D2Arrowhead,
    color: &str,
    edge_stroke: f64,
    opacity: Option<f64>,
) -> Attr {
    let stroke_width = edge_stroke;
    let (width, height) = arrowhead.dimensions(stroke_width);
    let bg = "#FFFFFF";
    let sw = d2_sw_attr(stroke_width);
    let mut body = match arrowhead {
        D2Arrowhead::None => String::new(),
        D2Arrowhead::Arrow => {
            let points = if is_target {
                format!(
                    "{},{} {},{} {},{} {},{}",
                    d2_fmt6(0.0),
                    d2_fmt6(0.0),
                    d2_fmt6(width),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(0.0),
                    d2_fmt6(height),
                    d2_fmt6(width / 4.0),
                    d2_fmt6(height / 2.0)
                )
            } else {
                format!(
                    "{},{} {},{} {},{} {},{}",
                    d2_fmt6(0.0),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(width),
                    d2_fmt6(0.0),
                    d2_fmt6(width * 3.0 / 4.0),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(width),
                    d2_fmt6(height)
                )
            };
            format!(
                "<polygon points=\"{}\" fill=\"{}\" stroke-width=\"{}\"",
                points,
                escape_marker_attr(color),
                sw
            )
        }
        D2Arrowhead::Triangle => {
            let points = if is_target {
                format!(
                    "{},{} {},{} {},{}",
                    d2_fmt6(0.0),
                    d2_fmt6(0.0),
                    d2_fmt6(width),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(0.0),
                    d2_fmt6(height)
                )
            } else {
                format!(
                    "{},{} {},{} {},{}",
                    d2_fmt6(width),
                    d2_fmt6(0.0),
                    d2_fmt6(0.0),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(width),
                    d2_fmt6(height)
                )
            };
            format!(
                "<polygon points=\"{}\" fill=\"{}\" stroke-width=\"{}\"",
                points,
                escape_marker_attr(color),
                sw
            )
        }
        D2Arrowhead::UnfilledTriangle => {
            let inset = stroke_width / 2.0;
            let points = if is_target {
                format!(
                    "{},{} {},{} {},{}",
                    d2_fmt6(inset),
                    d2_fmt6(inset),
                    d2_fmt6(width - inset),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(inset),
                    d2_fmt6(height - inset)
                )
            } else {
                format!(
                    "{},{} {},{} {},{}",
                    d2_fmt6(width - inset),
                    d2_fmt6(inset),
                    d2_fmt6(inset),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(width - inset),
                    d2_fmt6(height - inset)
                )
            };
            format!(
                "<polygon points=\"{}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{}\"",
                points,
                bg,
                escape_marker_attr(color),
                sw
            )
        }
        D2Arrowhead::Line => {
            let points = if is_target {
                format!(
                    "{},{} {},{} {},{}",
                    d2_fmt6(stroke_width / 2.0),
                    d2_fmt6(stroke_width / 2.0),
                    d2_fmt6(width - stroke_width / 2.0),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(stroke_width / 2.0),
                    d2_fmt6(height - stroke_width / 2.0)
                )
            } else {
                format!(
                    "{},{} {},{} {},{}",
                    d2_fmt6(width - stroke_width / 2.0),
                    d2_fmt6(stroke_width / 2.0),
                    d2_fmt6(stroke_width / 2.0),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(width - stroke_width / 2.0),
                    d2_fmt6(height - stroke_width / 2.0)
                )
            };
            format!(
                "<polyline points=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\"",
                points,
                escape_marker_attr(color),
                sw
            )
        }
        D2Arrowhead::FilledDiamond => {
            let points = format!(
                "{},{} {},{} {},{} {},{}",
                d2_fmt6(0.0),
                d2_fmt6(height / 2.0),
                d2_fmt6(width / 2.0),
                d2_fmt6(0.0),
                d2_fmt6(width),
                d2_fmt6(height / 2.0),
                d2_fmt6(width / 2.0),
                d2_fmt6(height)
            );
            format!(
                "<polygon points=\"{}\" fill=\"{}\" stroke-width=\"{}\"",
                points,
                escape_marker_attr(color),
                sw
            )
        }
        D2Arrowhead::Diamond => {
            let points = if is_target {
                format!(
                    "{},{} {},{} {},{} {},{}",
                    d2_fmt6(0.0),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(width / 2.0),
                    d2_fmt6(height / 8.0),
                    d2_fmt6(width),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(width / 2.0),
                    d2_fmt6(height * 0.9)
                )
            } else {
                format!(
                    "{},{} {},{} {},{} {},{}",
                    d2_fmt6(width / 8.0),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(width * 0.6),
                    d2_fmt6(height / 8.0),
                    d2_fmt6(width * 1.1),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(width * 0.6),
                    d2_fmt6(height * 7.0 / 8.0)
                )
            };
            format!(
                "<polygon points=\"{}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{}\"",
                points,
                bg,
                escape_marker_attr(color),
                sw
            )
        }
        D2Arrowhead::FilledCircle => {
            let radius = width / 2.0;
            let cx = if is_target {
                radius + stroke_width / 2.0
            } else {
                radius - stroke_width / 2.0
            };
            format!(
                "<circle cy=\"{}\" r=\"{}\" cx=\"{}\" fill=\"{}\" stroke-width=\"{}\"",
                d2_fmt6(radius),
                d2_fmt6(radius - stroke_width / 2.0),
                d2_fmt6(cx),
                escape_marker_attr(color),
                sw
            )
        }
        D2Arrowhead::Circle => {
            let radius = width / 2.0;
            let cx = if is_target {
                radius + stroke_width / 2.0
            } else {
                radius - stroke_width / 2.0
            };
            format!(
                "<circle cy=\"{}\" r=\"{}\" cx=\"{}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{}\"",
                d2_fmt6(radius),
                d2_fmt6(radius - stroke_width),
                d2_fmt6(cx),
                bg,
                escape_marker_attr(color),
                sw
            )
        }
        D2Arrowhead::FilledBox => {
            let points = format!(
                "{},{} {},{} {},{} {},{}",
                d2_fmt6(0.0),
                d2_fmt6(0.0),
                d2_fmt6(0.0),
                d2_fmt6(height),
                d2_fmt6(width),
                d2_fmt6(height),
                d2_fmt6(width),
                d2_fmt6(0.0)
            );
            format!(
                "<polygon points=\"{}\" fill=\"{}\" stroke-width=\"{}\"",
                points,
                escape_marker_attr(color),
                sw
            )
        }
        D2Arrowhead::Box => {
            let inset = stroke_width / 2.0;
            let points = format!(
                "{},{} {},{} {},{} {},{}",
                d2_fmt6(inset),
                d2_fmt6(inset),
                d2_fmt6(inset),
                d2_fmt6(height - inset),
                d2_fmt6(width - inset),
                d2_fmt6(height - inset),
                d2_fmt6(width - inset),
                d2_fmt6(inset)
            );
            format!(
                "<polygon points=\"{}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{}\" style=\"stroke-linejoin:miter;\"",
                points,
                bg,
                escape_marker_attr(color),
                sw
            )
        }
        D2Arrowhead::Cross => {
            let inset = stroke_width / 8.0;
            let rotation_angle = std::f64::consts::PI / 4.0;
            let ox = width / 2.0;
            let oy = height / 2.0;
            let new_ox = rotation_angle.cos() * ox - rotation_angle.sin() * oy;
            let new_oy = rotation_angle.sin() * ox + rotation_angle.cos() * oy;
            let raw_points = [
                (0.0, height / 2.0 + inset),
                (width / 2.0 - inset, height / 2.0 + inset),
                (width / 2.0 - inset, height),
                (width / 2.0 + inset, height),
                (width / 2.0 + inset, height / 2.0 + inset),
                (width, height / 2.0 + inset),
                (width, height / 2.0 - inset),
                (width / 2.0 + inset, height / 2.0 - inset),
                (width / 2.0 + inset, 0.0),
                (width / 2.0 - inset, 0.0),
                (width / 2.0 - inset, height / 2.0 - inset),
                (0.0, height / 2.0 - inset),
            ];
            let points = raw_points
                .iter()
                .map(|(x, y)| format!("{},{}", d2_fmt6(*x), d2_fmt6(*y)))
                .collect::<Vec<_>>()
                .join(" ");
            let path = if is_target {
                format!(
                    "M{},{} {},{}",
                    d2_fmt6(width / 2.0),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(width),
                    d2_fmt6(height / 2.0)
                )
            } else {
                format!(
                    "M{},{} {},{}",
                    d2_fmt6(width / 2.0),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(0.0),
                    d2_fmt6(height / 2.0)
                )
            };
            format!(
                "<g fill=\"{}\" stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><polygon points=\"{}\" transform=\"translate({}, {}) rotate(45)\" /><path d=\"{}\" /></g>",
                bg,
                escape_marker_attr(color),
                sw,
                points,
                d2_fmt6(-new_ox + width / 2.0),
                d2_fmt6(-new_oy + height / 2.0),
                path
            )
        }
        D2Arrowhead::CfOne
        | D2Arrowhead::CfMany
        | D2Arrowhead::CfOneRequired
        | D2Arrowhead::CfManyRequired => {
            let offset = 3.0 + stroke_width * 1.8;
            let modifier = match arrowhead {
                D2Arrowhead::CfOneRequired | D2Arrowhead::CfManyRequired => format!(
                    "<path d=\"M{},{} {},{} \" fill=\"{}\" stroke=\"{}\" stroke-width=\"{}\" />",
                    d2_fmt6(offset),
                    d2_fmt6(0.0),
                    d2_fmt6(offset),
                    d2_fmt6(height),
                    bg,
                    escape_marker_attr(color),
                    sw
                ),
                _ => format!(
                    "<circle r=\"{}\" cx=\"{}\" cy=\"{}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{}\" />",
                    d2_fmt6(offset / 2.0),
                    d2_fmt6(offset / 2.0 + 2.0),
                    d2_fmt6(height / 2.0),
                    bg,
                    escape_marker_attr(color),
                    sw
                ),
            };
            let path_d = match arrowhead {
                D2Arrowhead::CfMany | D2Arrowhead::CfManyRequired => format!(
                    "M{},{} {},{} M{},{} {},{} M{},{} {},{}",
                    d2_fmt6(width - 3.0),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(width + offset),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(offset + 3.0),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(width + offset),
                    d2_fmt6(0.0),
                    d2_fmt6(offset + 3.0),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(width + offset),
                    d2_fmt6(height)
                ),
                _ => format!(
                    "M{},{} {},{} M{},{} {},{}",
                    d2_fmt6(width - 3.0),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(width + offset),
                    d2_fmt6(height / 2.0),
                    d2_fmt6(offset * 2.0),
                    d2_fmt6(0.0),
                    d2_fmt6(offset * 2.0),
                    d2_fmt6(height)
                ),
            };
            let transform = if is_target {
                String::new()
            } else {
                format!(
                    " transform=\"scale(-1) translate(-{}, -{})\"",
                    d2_fmt6(width),
                    d2_fmt6(height)
                )
            };
            format!(
                "<g{} fill=\"{}\" stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\">{}{}<path d=\"{}\" /></g>",
                transform,
                bg,
                escape_marker_attr(color),
                sw,
                modifier,
                "",
                path_d
            )
        }
    };
    let mut final_width = width;
    let ref_y = height / 2.0;
    let ref_x = match arrowhead {
        D2Arrowhead::Diamond => {
            let ref_x = if is_target {
                final_width - 0.6 * stroke_width
            } else {
                final_width / 8.0 + 0.6 * stroke_width
            };
            final_width *= 1.1;
            ref_x
        }
        _ => {
            if is_target {
                final_width - 1.5 * stroke_width
            } else {
                1.5 * stroke_width
            }
        }
    };
    if !body.trim_end().ends_with('>') {
        body.push_str(" />");
    }
    if let Some(opacity) = opacity.filter(|o| *o < 1.0) {
        body = format!("<g opacity=\"{:.6}\">{}</g>", opacity, body);
    }
    if !body.is_empty() {
        body = format!(
            "<g stroke-linecap=\"round\" stroke-linejoin=\"round\">{}</g>",
            body
        );
    }
    Attr::dict([
        ("body", Attr::str(body)),
        ("width", Attr::float(final_width)),
        ("height", Attr::float(height)),
        ("ref_x", Attr::float(ref_x)),
        ("ref_y", Attr::float(ref_y)),
        (
            "view_box",
            Attr::str(format!(
                "{} {} {} {}",
                d2_fmt6(0.0),
                d2_fmt6(0.0),
                d2_fmt6(final_width),
                d2_fmt6(height)
            )),
        ),
    ])
}

fn escape_marker_attr(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[derive(Clone)]
struct D2Palette {
    n1: String,
    n2: String,
    n3: String,
    n4: String,
    n5: String,
    n6: String,
    n7: String,
    b1: String,
    b2: String,
    b3: String,
    b4: String,
    b5: String,
    b6: String,
    aa2: String,
    aa4: String,
    aa5: String,
    ab4: String,
    ab5: String,
    mono: bool,
    _caps_lock: bool,
    _no_corner_radius: bool,
    _outer_container_double_border: bool,
    container_dots: bool,
    all_paper: bool,
}

impl D2Palette {
    fn catalog(theme_id: i64) -> Self {
        let (
            n1,
            n2,
            n3,
            n4,
            n5,
            n6,
            n7,
            b1,
            b2,
            b3,
            b4,
            b5,
            b6,
            aa2,
            aa4,
            aa5,
            ab4,
            ab5,
            mono,
            caps_lock,
            no_corner_radius,
            outer_container_double_border,
            container_dots,
            all_paper,
        ) = match theme_id {
            300 => (
                "#000410", "#0000B8", "#9499AB", "#CFD2DD", "#C3DEF3", "#EEF1F8", "#FFFFFF",
                "#000410", "#0000E4", "#5AA4DC", "#E7E9EE", "#F5F6F9", "#FFFFFF", "#008566",
                "#45BBA5", "#7ACCBD", "#F1C759", "#F9E088", true, true, true, true, true, false,
            ),
            301 => (
                "#000410", "#000410", "#9499AB", "#FFFFFF", "#FFFFFF", "#EEF1F8", "#FFFFFF",
                "#000410", "#000410", "#FFFFFF", "#E7E9EE", "#F5F6F9", "#FFFFFF", "#6D7284",
                "#F5F6F9", "#FFFFFF", "#F5F6F9", "#FFFFFF", true, true, true, true, true, false,
            ),
            302 => (
                "#170206", "#6F0019", "#FFFFFF", "#E07088", "#D2B098", "#FFFFFF", "#FFFFFF",
                "#170206", "#A62543", "#E07088", "#F3E0D2", "#FAF1E6", "#FFFBF8", "#0A4EA6",
                "#3182CD", "#68A8E4", "#E07088", "#F19CAE", false, false, true, true, false, true,
            ),
            201 => (
                "#F4F6FA", "#BBBEC9", "#868A96", "#676D7D", "#3A3D49", "#191C28", "#000410",
                "#F4F6FA", "#6B8AFB", "#3733E9", "#070B67", "#0B1197", "#3733E9", "#8B5DEE",
                "#4918B1", "#7240DD", "#00607C", "#01799D", false, false, false, false, false,
                false,
            ),
            _ => (
                "#0A0F25", "#676C7E", "#9499AB", "#CFD2DD", "#DEE1EB", "#EEF1F8", "#FFFFFF",
                "#0D32B2", "#0D32B2", "#E3E9FD", "#E3E9FD", "#EDF0FD", "#F7F8FE", "#4A6FF3",
                "#EDF0FD", "#F7F8FE", "#EDF0FD", "#F7F8FE", false, false, false, false, false,
                false,
            ),
        };
        Self {
            n1: n1.to_string(),
            n2: n2.to_string(),
            n3: n3.to_string(),
            n4: n4.to_string(),
            n5: n5.to_string(),
            n6: n6.to_string(),
            n7: n7.to_string(),
            b1: b1.to_string(),
            b2: b2.to_string(),
            b3: b3.to_string(),
            b4: b4.to_string(),
            b5: b5.to_string(),
            b6: b6.to_string(),
            aa2: aa2.to_string(),
            aa4: aa4.to_string(),
            aa5: aa5.to_string(),
            ab4: ab4.to_string(),
            ab5: ab5.to_string(),
            mono,
            _caps_lock: caps_lock,
            _no_corner_radius: no_corner_radius,
            _outer_container_double_border: outer_container_double_border,
            container_dots,
            all_paper,
        }
    }

    fn apply_overrides(&mut self, map: &BTreeMap<String, Attr>) {
        for (key, value) in map {
            let Some(text) = (match value {
                Attr::Str(text) => Some(text.as_str()),
                _ => None,
            }) else {
                continue;
            };
            match key.trim().to_ascii_lowercase().as_str() {
                "n1" => self.n1 = text.to_string(),
                "n2" => self.n2 = text.to_string(),
                "n3" => self.n3 = text.to_string(),
                "n4" => self.n4 = text.to_string(),
                "n5" => self.n5 = text.to_string(),
                "n6" => self.n6 = text.to_string(),
                "n7" => self.n7 = text.to_string(),
                "b1" => self.b1 = text.to_string(),
                "b2" => self.b2 = text.to_string(),
                "b3" => self.b3 = text.to_string(),
                "b4" => self.b4 = text.to_string(),
                "b5" => self.b5 = text.to_string(),
                "b6" => self.b6 = text.to_string(),
                "aa2" => self.aa2 = text.to_string(),
                "aa4" => self.aa4 = text.to_string(),
                "aa5" => self.aa5 = text.to_string(),
                "ab4" => self.ab4 = text.to_string(),
                "ab5" => self.ab5 = text.to_string(),
                _ => {}
            }
        }
    }
}

struct D2DocTheme {
    palette: D2Palette,
}

impl D2DocTheme {
    fn apply_to_theme(&self, theme: &mut DialectTheme) {
        if self.palette.mono {
            theme.font_family = "Source Code Pro";
        }
    }
}

fn d2_doc_theme(module: &Module) -> D2DocTheme {
    let mut ops = Vec::new();
    collect_ops(&module.ops, &mut ops);
    let config = ops
        .iter()
        .find(|op| op.name == "d2.metadata")
        .and_then(|op| attr_dict(op, "metadata"))
        .and_then(|meta| attr_dict_from(meta, "vars"))
        .and_then(|vars| attr_dict_from(vars, "d2-config"));
    let mut palette = D2Palette::catalog(0);
    if let Some(config) = config {
        let theme_id = match config.get("theme-id") {
            Some(Attr::Int(value)) => *value,
            Some(Attr::Float(value)) => *value as i64,
            Some(Attr::Str(text)) => text.trim().parse::<i64>().unwrap_or(0),
            _ => 0,
        };
        palette = D2Palette::catalog(theme_id);
        if let Some(Attr::Dict(map)) = config.get("theme-overrides") {
            palette.apply_overrides(map);
        }
    }
    D2DocTheme { palette }
}

fn d2_cluster_is_grid(op: &Operation) -> bool {
    d2_object_prop(op, "grid-rows").is_some() || d2_object_prop(op, "grid-columns").is_some()
}

fn d2_cluster_shape(op: Option<&Operation>) -> String {
    let Some(op) = op else {
        return "rect".to_string();
    };
    if let Some(shape) = attr_str_opt(op, "shape") {
        return shape.trim().to_ascii_lowercase();
    }
    if let Some(d2) = attr_dict(op, "d2_cluster") {
        if let Some(Attr::Str(shape)) = d2.get("shape") {
            return shape.trim().to_ascii_lowercase();
        }
        if let Some(props) = attr_dict_from(d2, "props")
            && let Some(Attr::Str(shape)) = props.get("shape")
        {
            return shape.trim().to_ascii_lowercase();
        }
    }
    "rect".to_string()
}

fn d2_cluster_parents(cluster_ops: &BTreeMap<String, &Operation>) -> BTreeMap<String, String> {
    cluster_ops
        .iter()
        .filter_map(|(id, op)| {
            attr_str_opt(op, "parent_id").map(|parent| (id.clone(), parent.to_string()))
        })
        .collect()
}

fn d2_cluster_level(id: &str, parents: &BTreeMap<String, String>) -> u32 {
    let mut level = 1u32;
    let mut current = id;
    let mut guard = 0usize;
    while let Some(parent) = parents.get(current) {
        level += 1;
        current = parent;
        guard += 1;
        if guard > 64 {
            break;
        }
    }
    level
}

fn d2_node_level(op: Option<&Operation>, parents: &BTreeMap<String, String>) -> u32 {
    op.and_then(|op| attr_str_opt(op, "parent_id"))
        .map(|parent| d2_cluster_level(parent, parents) + 1)
        .unwrap_or(1)
}

fn d2_fill_for<'a>(
    op: Option<&'a Operation>,
    shape: &str,
    level: u32,
    is_container: bool,
    fallback: &'a str,
    palette: &'a D2Palette,
) -> std::borrow::Cow<'a, str> {
    if let Some(fill) = op.and_then(|op| style_color_cow(op, "fill")) {
        return fill;
    }
    let token = match shape {
        "sql_table" | "class" => palette.n7.as_str(),
        "" | "rect" | "rectangle" | "square" | "circle" | "oval" | "hierarchy" => match level {
            1 => {
                if is_container {
                    palette.b4.as_str()
                } else {
                    palette.b6.as_str()
                }
            }
            2 => palette.b5.as_str(),
            3 => palette.b6.as_str(),
            _ => palette.n7.as_str(),
        },
        "cylinder" | "stored_data" | "package" => {
            if level == 1 {
                palette.aa4.as_str()
            } else {
                palette.aa5.as_str()
            }
        }
        "step" | "page" | "document" => {
            if level == 1 {
                palette.ab4.as_str()
            } else {
                palette.ab5.as_str()
            }
        }
        "person" | "c4-person" | "c4_person" => palette.b3.as_str(),
        "diamond" => palette.n4.as_str(),
        "cloud" | "callout" => palette.n7.as_str(),
        "queue" | "parallelogram" | "hexagon" => palette.n5.as_str(),
        "sequence_diagram" | "text" | "code" => palette.n7.as_str(),
        _ => fallback,
    };
    std::borrow::Cow::Borrowed(token)
}

fn d2_stroke_for<'a>(
    op: Option<&'a Operation>,
    shape: &str,
    stroke_dash: Option<f64>,
    fallback: &'a str,
    palette: &'a D2Palette,
) -> std::borrow::Cow<'a, str> {
    if let Some(stroke) = op.and_then(|op| style_color_cow(op, "stroke")) {
        return stroke;
    }
    if matches!(shape, "code" | "text" | "class" | "sql_table") {
        return std::borrow::Cow::Borrowed(palette.n1.as_str());
    }
    if stroke_dash.is_some() {
        return std::borrow::Cow::Borrowed(palette.b1.as_str());
    }
    std::borrow::Cow::Borrowed(fallback)
}

fn d2_font_family_for<'a>(op: Option<&Operation>, fallback: &'a str) -> &'a str {
    let Some(op) = op else {
        return fallback;
    };
    if let Some(family) = style_str(op, "font-family").or_else(|| style_str(op, "font")) {
        let lower = family.trim().to_ascii_lowercase();
        if lower == "mono" || lower.contains("code") || lower.contains("mono") {
            return "Source Code Pro";
        }
        if lower.contains("sans") || lower.contains("source") {
            return fallback;
        }
    }
    fallback
}

fn d2_font_size_for(
    op: Option<&Operation>,
    shape: &str,
    is_container: bool,
    level: u32,
    fallback: f64,
) -> f64 {
    if let Some(size) = op
        .and_then(|op| style_f64(op, "font-size"))
        .filter(|v| v.is_finite() && *v > 0.0)
    {
        return size;
    }
    if is_container && shape != "text" {
        return match level {
            1 => 28.0,
            2 => 24.0,
            3 => 20.0,
            _ => 16.0,
        };
    }
    if matches!(shape, "class" | "sql_table") {
        return 20.0;
    }
    fallback
}

fn d2_text_bold(op: Option<&Operation>, shape: &str, is_container: bool) -> bool {
    let default = !is_container && shape != "text";
    op.map_or(default, |op| d2_style_bold(op, default))
}

fn d2_text_italic(op: Option<&Operation>) -> bool {
    op.is_some_and(|op| edge_style_bool(op, "italic", false))
}

fn d2_text_color<'a>(
    op: Option<&'a Operation>,
    italic: bool,
    theme_color: &'a str,
    palette: &'a D2Palette,
) -> std::borrow::Cow<'a, str> {
    if let Some(color) = op.and_then(|op| style_color_cow(op, "font-color")) {
        return color;
    }
    if italic {
        return std::borrow::Cow::Borrowed(palette.n2.as_str());
    }
    std::borrow::Cow::Borrowed(theme_color)
}

fn d2_chop_precision(v: f64) -> f64 {
    let scaled = (v * 10000.0) as f32;
    let result = (scaled as f64 / 10000.0).round();
    if result == 0.0 { 0.0 } else { result }
}

struct D2PathBuilder {
    top_x: f64,
    top_y: f64,
    sx: f64,
    sy: f64,
    start: (f64, f64),
    current: (f64, f64),
    commands: String,
}

impl D2PathBuilder {
    fn new(top_x: f64, top_y: f64, sx: f64, sy: f64) -> Self {
        Self {
            top_x,
            top_y,
            sx,
            sy,
            start: (0.0, 0.0),
            current: (0.0, 0.0),
            commands: String::new(),
        }
    }

    fn relative(&self, base: (f64, f64), dx: f64, dy: f64) -> (f64, f64) {
        (
            d2_chop_precision(base.0 + self.sx * dx),
            d2_chop_precision(base.1 + self.sy * dy),
        )
    }

    fn absolute(&self, x: f64, y: f64) -> (f64, f64) {
        self.relative((self.top_x, self.top_y), x, y)
    }

    fn push_cmd(&mut self, cmd: String) {
        if !self.commands.is_empty() {
            self.commands.push(' ');
        }
        self.commands.push_str(&cmd);
    }

    fn start_at(&mut self, p: (f64, f64)) {
        self.start = p;
        self.push_cmd(format!("M {} {}", p.0, p.1));
        self.current = p;
    }

    fn z(&mut self) {
        self.push_cmd("Z".to_string());
        self.current = self.start;
    }

    fn l(&mut self, rel: bool, x: f64, y: f64) {
        let end = if rel {
            self.relative(self.current, x, y)
        } else {
            self.absolute(x, y)
        };
        self.push_cmd(format!("L {} {}", end.0, end.1));
        self.current = end;
    }

    fn c(&mut self, rel: bool, ctrls: [(f64, f64); 3]) {
        let map = |x: f64, y: f64| {
            if rel {
                self.relative(self.current, x, y)
            } else {
                self.absolute(x, y)
            }
        };
        let p2 = map(ctrls[0].0, ctrls[0].1);
        let p3 = map(ctrls[1].0, ctrls[1].1);
        let p4 = map(ctrls[2].0, ctrls[2].1);
        self.push_cmd(format!(
            "C {} {} {} {} {} {}",
            p2.0, p2.1, p3.0, p3.1, p4.0, p4.1
        ));
        self.current = p4;
    }

    fn h(&mut self, rel: bool, x: f64) {
        let end = if rel {
            self.relative(self.current, x, 0.0)
        } else {
            let mut pt = self.absolute(x, 0.0);
            pt.1 = self.current.1;
            pt
        };
        self.push_cmd(format!("H {}", end.0));
        self.current = end;
    }

    fn v(&mut self, rel: bool, y: f64) {
        let end = if rel {
            self.relative(self.current, 0.0, y)
        } else {
            let mut pt = self.absolute(0.0, y);
            pt.0 = self.current.0;
            pt
        };
        self.push_cmd(format!("V {}", end.1));
        self.current = end;
    }
}

fn d2_diamond_path(x: f64, y: f64, w: f64, h: f64) -> String {
    let mut pc = D2PathBuilder::new(x, y, w / 77.0, h / 76.9);
    let p = pc.absolute(38.5, 76.9);
    pc.start_at(p);
    pc.c(true, [(-0.3, 0.0), (-0.5, -0.1), (-0.7, -0.3)]);
    pc.l(false, 0.3, 39.2);
    pc.c(true, [(-0.4, -0.4), (-0.4, -1.0), (0.0, -1.4)]);
    pc.l(false, 37.8, 0.3);
    pc.c(true, [(0.4, -0.4), (1.0, -0.4), (1.4, 0.0)]);
    pc.l(true, 37.5, 37.5);
    pc.c(true, [(0.4, 0.4), (0.4, 1.0), (0.0, 1.4)]);
    pc.l(false, 39.2, 76.6);
    pc.c(false, [(39.0, 76.8), (38.8, 76.9), (38.5, 76.9)]);
    pc.z();
    pc.commands
}

fn d2_hexagon_path(x: f64, y: f64, w: f64, h: f64) -> String {
    let half_y_factor = 43.6 / 87.3;
    let mut pc = D2PathBuilder::new(x, y, w, h);
    let p = pc.absolute(0.25, 0.0);
    pc.start_at(p);
    pc.l(false, 0.0, half_y_factor);
    pc.l(false, 0.25, 1.0);
    pc.l(false, 0.75, 1.0);
    pc.l(false, 1.0, half_y_factor);
    pc.l(false, 0.75, 0.0);
    pc.z();
    pc.commands
}

fn d2_cloud_path(x: f64, y: f64, w: f64, h: f64) -> String {
    let mut pc = D2PathBuilder::new(x, y, w / 834.0, h / 523.0);
    let p = pc.absolute(137.833, 182.833);
    pc.start_at(p);
    pc.c(true, [(0.0, 5.556), (-5.556, 11.111), (-11.111, 11.111)]);
    pc.c(
        true,
        [(-70.833, 6.944), (-126.389, 77.778), (-126.389, 163.889)],
    );
    pc.c(true, [(0.0, 91.667), (62.5, 165.278), (141.667, 165.278)]);
    pc.h(true, 537.5);
    pc.c(true, [(84.723, 0.0), (154.167, -79.167), (154.167, -175.0)]);
    pc.c(
        true,
        [(0.0, -91.667), (-63.89, -168.056), (-144.444, -173.611)],
    );
    pc.c(true, [(-5.556, 0.0), (-11.111, -4.167), (-12.5, -11.111)]);
    pc.c(
        true,
        [(-18.056, -93.055), (-101.39, -162.5), (-198.611, -162.5)],
    );
    pc.c(true, [(-63.889, 0.0), (-120.834, 29.167), (-156.944, 75.0)]);
    pc.c(true, [(-4.167, 5.556), (-11.111, 6.945), (-15.278, 5.556)]);
    pc.c(
        true,
        [(-13.889, -5.556), (-29.166, -8.333), (-45.833, -8.333)],
    );
    pc.c(
        false,
        [(196.167, 71.722), (143.389, 120.333), (137.833, 182.833)],
    );
    pc.z();
    pc.commands
}

fn d2_person_path(x: f64, y: f64, w: f64, h: f64) -> String {
    let mut pc = D2PathBuilder::new(x, y, w / 68.3, h / 77.4);
    let p = pc.absolute(68.3, 77.4);
    pc.start_at(p);
    pc.h(false, 0.0);
    pc.v(true, -1.1);
    pc.c(true, [(0.0, -13.2), (7.5, -25.1), (19.3, -30.8)]);
    pc.c(false, [(12.8, 40.9), (8.9, 33.4), (8.9, 25.2)]);
    pc.c(false, [(8.9, 11.3), (20.2, 0.0), (34.1, 0.0)]);
    pc.c(true, [(13.9, 0.0), (25.2, 11.3), (25.2, 25.2)]);
    pc.c(true, [(0.0, 8.2), (-3.8, 15.6), (-10.4, 20.4)]);
    pc.c(true, [(11.8, 5.7), (19.3, 17.6), (19.3, 30.8)]);
    pc.v(true, 1.0);
    pc.h(false, 68.3);
    pc.z();
    pc.commands
}

fn d2_c4_person_paths(x: f64, y: f64, w: f64, h: f64) -> Vec<String> {
    let mut body = D2PathBuilder::new(x, y, 1.0, 1.0);
    let head_radius = w * 0.22;
    let body_top = head_radius * 1.8;
    let body_height = h - body_top;
    let corner_radius = (w * 0.175).min(body_height * 0.25);
    let k = 4.0 * (std::f64::consts::SQRT_2 - 1.0) / 3.0;
    let p = body.absolute(0.0, body_top + corner_radius);
    body.start_at(p);
    body.c(
        true,
        [
            (0.0, -k * corner_radius),
            (k * corner_radius, -corner_radius),
            (corner_radius, -corner_radius),
        ],
    );
    body.h(true, w - 2.0 * corner_radius);
    body.c(
        true,
        [
            (k * corner_radius, 0.0),
            (corner_radius, k * corner_radius),
            (corner_radius, corner_radius),
        ],
    );
    body.v(true, body_height - 2.0 * corner_radius);
    body.c(
        true,
        [
            (0.0, k * corner_radius),
            (-k * corner_radius, corner_radius),
            (-corner_radius, corner_radius),
        ],
    );
    body.h(true, -(w - 2.0 * corner_radius));
    body.c(
        true,
        [
            (-k * corner_radius, 0.0),
            (-corner_radius, -k * corner_radius),
            (-corner_radius, -corner_radius),
        ],
    );
    body.z();

    let mut head = D2PathBuilder::new(x, y, 1.0, 1.0);
    let cx = w / 2.0;
    let cy = head_radius;
    let hp = head.absolute(cx, cy - head_radius);
    head.start_at(hp);
    head.c(
        false,
        [
            (cx + head_radius * k, cy - head_radius),
            (cx + head_radius, cy - head_radius * k),
            (cx + head_radius, cy),
        ],
    );
    head.c(
        false,
        [
            (cx + head_radius, cy + head_radius * k),
            (cx + head_radius * k, cy + head_radius),
            (cx, cy + head_radius),
        ],
    );
    head.c(
        false,
        [
            (cx - head_radius * k, cy + head_radius),
            (cx - head_radius, cy + head_radius * k),
            (cx - head_radius, cy),
        ],
    );
    head.c(
        false,
        [
            (cx - head_radius, cy - head_radius * k),
            (cx - head_radius * k, cy - head_radius),
            (cx, cy - head_radius),
        ],
    );
    vec![body.commands, head.commands]
}

fn d2_cylinder_paths(x: f64, y: f64, w: f64, h: f64) -> Vec<String> {
    let mut arc_height = 24.0;
    if h < arc_height * 2.0 {
        arc_height = h / 2.0;
    }
    let multiplier = 0.45;
    let mut outer = D2PathBuilder::new(x, y, 1.0, 1.0);
    let p = outer.absolute(0.0, arc_height);
    outer.start_at(p);
    outer.c(false, [(0.0, 0.0), (w * multiplier, 0.0), (w / 2.0, 0.0)]);
    outer.c(
        false,
        [(w - w * multiplier, 0.0), (w, 0.0), (w, arc_height)],
    );
    outer.v(true, h - arc_height * 2.0);
    outer.c(false, [(w, h), (w - w * multiplier, h), (w / 2.0, h)]);
    outer.c(
        false,
        [(w * multiplier, h), (0.0, h), (0.0, h - arc_height)],
    );
    outer.v(true, -(h - arc_height * 2.0));
    outer.z();
    let mut inner = D2PathBuilder::new(x, y, 1.0, 1.0);
    let p = inner.absolute(0.0, arc_height);
    inner.start_at(p);
    inner.c(
        false,
        [
            (0.0, arc_height * 2.0),
            (w * multiplier, arc_height * 2.0),
            (w / 2.0, arc_height * 2.0),
        ],
    );
    inner.c(
        false,
        [
            (w - w * multiplier, arc_height * 2.0),
            (w, arc_height * 2.0),
            (w, arc_height),
        ],
    );
    vec![outer.commands, inner.commands]
}

fn d2_queue_paths(x: f64, y: f64, w: f64, h: f64) -> Vec<String> {
    let mut arc_width = 24.0;
    if w < arc_width * 2.0 {
        arc_width = w / 2.0;
    }
    let multiplier = 0.45;
    let mut outer = D2PathBuilder::new(x, y, 1.0, 1.0);
    let p = outer.absolute(arc_width, 0.0);
    outer.start_at(p);
    outer.h(true, w - 2.0 * arc_width);
    outer.c(false, [(w, 0.0), (w, h * multiplier), (w, h / 2.0)]);
    outer.c(false, [(w, h - h * multiplier), (w, h), (w - arc_width, h)]);
    outer.h(true, -(w - 2.0 * arc_width));
    outer.c(false, [(0.0, h), (0.0, h - h * multiplier), (0.0, h / 2.0)]);
    outer.c(false, [(0.0, h * multiplier), (0.0, 0.0), (arc_width, 0.0)]);
    outer.z();
    let mut inner = D2PathBuilder::new(x, y, 1.0, 1.0);
    let p = inner.absolute(w - arc_width, 0.0);
    inner.start_at(p);
    inner.c(
        false,
        [
            (w - 2.0 * arc_width, 0.0),
            (w - 2.0 * arc_width, h * multiplier),
            (w - 2.0 * arc_width, h / 2.0),
        ],
    );
    inner.c(
        false,
        [
            (w - 2.0 * arc_width, h - h * multiplier),
            (w - 2.0 * arc_width, h),
            (w - arc_width, h),
        ],
    );
    vec![outer.commands, inner.commands]
}

fn d2_package_path(x: f64, y: f64, w: f64, h: f64) -> String {
    let mut top_width = w * 0.5;
    if w >= 2.0 * 50.0 {
        top_width = top_width.clamp(50.0, 150.0);
    }
    let top_height = (h * 0.2).min(55.0);
    let mut pc = D2PathBuilder::new(x, y, 1.0, 1.0);
    let p = pc.absolute(0.0, 0.0);
    pc.start_at(p);
    pc.l(false, top_width, 0.0);
    pc.l(false, top_width, top_height);
    pc.l(false, w, top_height);
    pc.l(false, w, h);
    pc.l(false, 0.0, h);
    pc.z();
    pc.commands
}

fn d2_step_path(x: f64, y: f64, w: f64, h: f64) -> String {
    let mut wedge_width = 35.0;
    if w <= wedge_width {
        wedge_width = w / 2.0;
    }
    let mut pc = D2PathBuilder::new(x, y, 1.0, 1.0);
    let p = pc.absolute(0.0, 0.0);
    pc.start_at(p);
    pc.l(false, w - wedge_width, 0.0);
    pc.l(false, w, h / 2.0);
    pc.l(false, w - wedge_width, h);
    pc.l(false, 0.0, h);
    pc.l(false, wedge_width, h / 2.0);
    pc.z();
    pc.commands
}

fn d2_callout_path(x: f64, y: f64, w: f64, h: f64) -> String {
    let mut tip_width = 30.0;
    if w < tip_width * 2.0 {
        tip_width = w / 2.0;
    }
    let mut tip_height = 45.0;
    if h < tip_height * 2.0 {
        tip_height = h / 2.0;
    }
    let mut pc = D2PathBuilder::new(x, y, 1.0, 1.0);
    let p = pc.absolute(0.0, 0.0);
    pc.start_at(p);
    pc.v(true, h - tip_height);
    pc.h(true, w / 2.0);
    pc.v(true, tip_height);
    pc.l(true, tip_width, -tip_height);
    pc.h(true, w / 2.0 - tip_width);
    pc.v(true, -(h - tip_height));
    pc.h(true, -w);
    pc.z();
    pc.commands
}

fn d2_stored_data_path(x: f64, y: f64, w: f64, h: f64) -> String {
    let mut wedge_width = 15.0;
    let multiplier = 0.27;
    if w < wedge_width * 2.0 {
        wedge_width = w / 2.0;
    }
    let mut pc = D2PathBuilder::new(x, y, 1.0, 1.0);
    let p = pc.absolute(wedge_width, 0.0);
    pc.start_at(p);
    pc.h(true, w - wedge_width);
    pc.c(
        false,
        [
            (w - wedge_width * multiplier, 0.0),
            (w - wedge_width, h * multiplier),
            (w - wedge_width, h / 2.0),
        ],
    );
    pc.c(
        false,
        [
            (w - wedge_width, h - h * multiplier),
            (w - wedge_width * multiplier, h),
            (w, h),
        ],
    );
    pc.h(true, -(w - wedge_width));
    pc.c(
        false,
        [
            (wedge_width - wedge_width * multiplier, h),
            (0.0, h - h * multiplier),
            (0.0, h / 2.0),
        ],
    );
    pc.c(
        false,
        [
            (0.0, h * multiplier),
            (wedge_width - wedge_width * multiplier, 0.0),
            (wedge_width, 0.0),
        ],
    );
    pc.z();
    pc.commands
}

fn d2_page_paths(x: f64, y: f64, w: f64, h: f64) -> Vec<String> {
    let mut outer = D2PathBuilder::new(x, y, 1.0, 1.0);
    let p = outer.absolute(0.5, 0.0);
    outer.start_at(p);
    outer.h(false, w - 20.8164);
    outer.c(
        false,
        [
            (w - 19.6456, 0.0),
            (w - 18.521, 0.456297),
            (w - 17.6811, 1.27202),
        ],
    );
    outer.l(false, w - 1.3647, 17.12);
    outer.c(false, [(w - 0.4923, 17.9674), (w, 19.1318), (w, 20.348)]);
    outer.v(false, h - 0.5);
    outer.c(false, [(w, h - 0.2239), (w - 0.2239, h), (w - 0.5, h)]);
    outer.h(false, 0.499999);
    outer.c(false, [(0.223857, h), (0.0, h - 0.2239), (0.0, h - 0.5)]);
    outer.v(false, 0.499999);
    outer.c(false, [(0.0, 0.223857), (0.223857, 0.0), (0.5, 0.0)]);
    outer.z();

    let mut inner = D2PathBuilder::new(x, y, 1.0, 1.0);
    let p = inner.absolute(w - 1.08197, h);
    inner.start_at(p);
    inner.h(false, 1.08196);
    inner.c(
        true,
        [(-0.64918, 0.0), (-1.08196, -0.43287), (-1.08196, -1.08219)],
    );
    inner.v(false, 1.08219);
    inner.c(
        true,
        [(0.0, -0.64931), (0.43278, -1.08219), (1.08196, -1.08219)],
    );
    inner.h(true, w - 22.72132);
    inner.c(
        true,
        [(0.64918, 0.0), (1.08196, 0.43287), (1.08196, 1.08219)],
    );
    inner.v(true, 17.09863);
    inner.c(
        true,
        [(0.0, 1.29863), (0.86557, 2.38082), (2.38032, 2.38082)],
    );
    inner.h(false, w - 1.08197);
    inner.c(
        true,
        [(0.64918, 0.0), (1.08196, 0.43287), (1.08196, 1.08196)],
    );
    inner.v(false, h - 1.0822);
    inner.c(
        false,
        [(w - 1.0, h - 0.43288), (w - 0.43279, h), (w - 1.08197, h)],
    );
    inner.z();
    vec![outer.commands, inner.commands]
}

fn d2_parallelogram_path(x: f64, y: f64, w: f64, h: f64) -> String {
    let mut wedge_width = 26.0;
    if w <= wedge_width {
        wedge_width = w / 2.0;
    }
    let mut pc = D2PathBuilder::new(x, y, 1.0, 1.0);
    let p = pc.absolute(wedge_width, 0.0);
    pc.start_at(p);
    pc.l(false, w, 0.0);
    pc.l(false, w - wedge_width, h);
    pc.l(false, 0.0, h);
    pc.l(false, 0.0, h);
    pc.z();
    pc.commands
}

fn d2_document_path(x: f64, y: f64, w: f64, h: f64) -> String {
    const DOC_PATH_HEIGHT: f64 = 18.925;
    const DOC_PATH_BOTTOM: f64 = 16.3;
    let mut pc = D2PathBuilder::new(x, y, w, h);
    let p = pc.absolute(0.0, DOC_PATH_BOTTOM / DOC_PATH_HEIGHT);
    pc.start_at(p);
    pc.l(false, 0.0, 0.0);
    pc.l(false, 1.0, 0.0);
    pc.l(false, 1.0, DOC_PATH_BOTTOM / DOC_PATH_HEIGHT);
    pc.c(
        false,
        [
            (5.0 / 6.0, 12.8 / DOC_PATH_HEIGHT),
            (2.0 / 3.0, 12.8 / DOC_PATH_HEIGHT),
            (1.0 / 2.0, DOC_PATH_BOTTOM / DOC_PATH_HEIGHT),
        ],
    );
    pc.c(
        false,
        [
            (1.0 / 3.0, 19.8 / DOC_PATH_HEIGHT),
            (1.0 / 6.0, 19.8 / DOC_PATH_HEIGHT),
            (0.0, DOC_PATH_BOTTOM / DOC_PATH_HEIGHT),
        ],
    );
    pc.z();
    pc.commands
}

fn d2_shape_paths(shape: &str, x: f64, y: f64, w: f64, h: f64) -> Vec<String> {
    match shape {
        "diamond" => vec![d2_diamond_path(x, y, w, h)],
        "hexagon" => vec![d2_hexagon_path(x, y, w, h)],
        "cloud" => vec![d2_cloud_path(x, y, w, h)],
        "person" => vec![d2_person_path(x, y, w, h)],
        "c4-person" | "c4_person" => d2_c4_person_paths(x, y, w, h),
        "cylinder" => d2_cylinder_paths(x, y, w, h),
        "queue" => d2_queue_paths(x, y, w, h),
        "package" => vec![d2_package_path(x, y, w, h)],
        "step" => vec![d2_step_path(x, y, w, h)],
        "callout" => vec![d2_callout_path(x, y, w, h)],
        "stored_data" => vec![d2_stored_data_path(x, y, w, h)],
        "page" => d2_page_paths(x, y, w, h),
        "parallelogram" => vec![d2_parallelogram_path(x, y, w, h)],
        "document" => vec![d2_document_path(x, y, w, h)],
        _ => Vec::new(),
    }
}

fn d2_shape_paths_at(shape: &str, x: f64, y: f64, w: f64, h: f64) -> Vec<String> {
    d2_shape_paths(shape, x, y, w, h)
}

fn d2_inner_box(shape: &str, x: f64, y: f64, w: f64, h: f64) -> (f64, f64, f64, f64) {
    match shape {
        "oval" => {
            let rx = w / 2.0;
            let ry = h / 2.0;
            let theta = (ry.atan2(rx) as f32) as f64;
            let (sin, cos) = (theta.sin(), theta.cos());
            let r = rx * ry / ((rx * sin).powi(2) + (ry * cos).powi(2)).sqrt();
            let dx = (rx - cos * r).ceil();
            let dy = (ry - sin * r).ceil();
            (x + dx, y + dy, w - 2.0 * dx, h - 2.0 * dy)
        }
        "circle" => {
            let r = w / 2.0;
            let half_length = r * std::f64::consts::SQRT_2 / 2.0;
            let d = (r - half_length).ceil();
            (x + d, y + d, w - 2.0 * d, h - 2.0 * d)
        }
        "diamond" => (x + w / 4.0, y + h / 4.0, w / 2.0, h / 2.0),
        "hexagon" => (x + w / 6.0, y + h / 6.0, w / 1.5, h / 1.5),
        "person" => {
            let shoulder = (20.2 / 68.3) * w;
            (x + shoulder, y, w - 2.0 * shoulder, h)
        }
        "c4-person" | "c4_person" => {
            let head_radius = w * 0.22;
            let body_top = head_radius + head_radius * 0.8;
            let horizontal = w * 0.05;
            let vertical = h * 0.03;
            (
                x + horizontal,
                y + body_top + vertical,
                w - 2.0 * horizontal,
                h - body_top - 2.0 * vertical,
            )
        }
        "cylinder" => {
            let mut arc = 24.0;
            if h < 48.0 {
                arc = h / 2.0;
            }
            (x, y + 2.0 * arc, w, h - 3.0 * arc)
        }
        "queue" => {
            let mut arc = 24.0;
            if w < 48.0 {
                arc = w / 2.0;
            }
            (x + arc, y, w - 3.0 * arc, h)
        }
        "package" => {
            let top_height = (h * 0.2).min(55.0);
            (x, y + top_height, w, h - top_height)
        }
        "step" => (x + 35.0, y, w - 70.0, h),
        "callout" => {
            let tip = if h < 90.0 { h / 2.0 } else { 45.0 };
            (x, y, w, h - tip)
        }
        "stored_data" => (x + 15.0, y, w - 30.0, h),
        "parallelogram" => {
            let wedge = if w <= 26.0 { w / 2.0 } else { 26.0 };
            (x + wedge, y, w - 2.0 * wedge, h)
        }
        "document" => (x, y, w, h * 14.0 / 18.925),
        "page" => {
            let mut width = w;
            if h < 3.0 * 20.348 {
                width -= 20.8164;
            }
            (x, y, width, h)
        }
        _ => (x, y, w, h),
    }
}

fn d2_label_top_left(
    pos: &str,
    sx: f64,
    sy: f64,
    sw: f64,
    sh: f64,
    lw: f64,
    lh: f64,
) -> (f64, f64) {
    let padding = 5.0;
    let cx = sx + sw / 2.0;
    let cy = sy + sh / 2.0;
    match pos {
        "OUTSIDE_TOP_LEFT" => (sx - padding, sy - padding - lh),
        "OUTSIDE_TOP_CENTER" => (cx - lw / 2.0, sy - padding - lh),
        "OUTSIDE_TOP_RIGHT" => (sx + sw - lw - padding, sy - padding - lh),
        "OUTSIDE_LEFT_TOP" => (sx - padding - lw, sy + padding),
        "OUTSIDE_LEFT_MIDDLE" => (sx - padding - lw, cy - lh / 2.0),
        "OUTSIDE_LEFT_BOTTOM" => (sx - padding - lw, sy + sh - lh - padding),
        "OUTSIDE_RIGHT_TOP" => (sx + sw + padding, sy + padding),
        "OUTSIDE_RIGHT_MIDDLE" => (sx + sw + padding, cy - lh / 2.0),
        "OUTSIDE_RIGHT_BOTTOM" => (sx + sw + padding, sy + sh - lh - padding),
        "OUTSIDE_BOTTOM_LEFT" => (sx + padding, sy + sh + padding),
        "OUTSIDE_BOTTOM_CENTER" => (cx - lw / 2.0, sy + sh + padding),
        "OUTSIDE_BOTTOM_RIGHT" => (sx + sw - lw - padding, sy + sh + padding),
        "INSIDE_TOP_LEFT" => (sx + padding, sy + padding),
        "INSIDE_TOP_CENTER" => (cx - lw / 2.0, sy + padding),
        "INSIDE_TOP_RIGHT" => (sx + sw - lw - padding, sy + padding),
        "INSIDE_MIDDLE_LEFT" => (sx + padding, cy - lh / 2.0),
        "INSIDE_MIDDLE_RIGHT" => (sx + sw - lw - padding, cy - lh / 2.0),
        "INSIDE_BOTTOM_LEFT" => (sx + padding, sy + sh - lh - padding),
        "INSIDE_BOTTOM_CENTER" => (cx - lw / 2.0, sy + sh - lh - padding),
        "INSIDE_BOTTOM_RIGHT" => (sx + sw - lw - padding, sy + sh - lh - padding),
        "BORDER_TOP_LEFT" => (sx + padding, sy - lh / 2.0),
        "BORDER_TOP_CENTER" => (cx - lw / 2.0, sy - lh / 2.0),
        "BORDER_TOP_RIGHT" => (sx + sw - lw - padding, sy - lh / 2.0),
        "BORDER_LEFT_TOP" => (sx - lw / 2.0, sy + padding),
        "BORDER_LEFT_MIDDLE" => (sx - lw / 2.0, cy - lh / 2.0),
        "BORDER_LEFT_BOTTOM" => (sx - lw / 2.0, sy + sh - lh - padding),
        "BORDER_RIGHT_TOP" => (sx + sw - lw / 2.0, sy + padding),
        "BORDER_RIGHT_MIDDLE" => (sx + sw - lw / 2.0, cy - lh / 2.0),
        "BORDER_RIGHT_BOTTOM" => (sx + sw - lw / 2.0, sy + sh - lh - padding),
        "BORDER_BOTTOM_LEFT" => (sx + padding, sy + sh - lh / 2.0),
        "BORDER_BOTTOM_CENTER" => (cx - lw / 2.0, sy + sh - lh / 2.0),
        "BORDER_BOTTOM_RIGHT" => (sx + sw - lw - padding, sy + sh - lh / 2.0),
        _ => (cx - lw / 2.0, cy - lh / 2.0),
    }
}

fn d2_node_label_position(
    shape: &str,
    has_icon: bool,
    label_w: f64,
    label_h: f64,
    width: f64,
    height: f64,
) -> &'static str {
    let mut pos = if matches!(shape, "image" | "person") {
        "OUTSIDE_BOTTOM_CENTER"
    } else if has_icon {
        "INSIDE_TOP_CENTER"
    } else {
        "INSIDE_MIDDLE_CENTER"
    };
    if label_w > width || label_h > height {
        pos = "OUTSIDE_BOTTOM_CENTER";
    }
    pos
}

fn d2_label_size(label: &str, family: &str, size: f64, bold: bool, italic: bool) -> (f64, f64) {
    if label.is_empty() {
        return (0.0, 0.0);
    }
    let metrics = DialectProfile::D2.metrics();
    let (w, h) = metrics.measure_d2_go(label, family, size as i32, bold, italic);
    (w as f64, h as f64)
}

fn d2_split_class_member<'a>(
    raw_name: &'a str,
    raw_ty: &'a str,
) -> (&'static str, &'a str, String, bool) {
    let (token, name) = match raw_name.as_bytes().first() {
        Some(b'+') => ("+", &raw_name[1..]),
        Some(b'-') => ("-", &raw_name[1..]),
        Some(b'#') => ("#", &raw_name[1..]),
        _ => ("+", raw_name),
    };
    if name.contains('(') {
        let ret = if raw_ty.is_empty() { "void" } else { raw_ty };
        (token, name, ret.to_string(), true)
    } else {
        (token, name, raw_ty.to_string(), false)
    }
}

fn d2_constraint_abbr(constraints: &[String]) -> String {
    constraints
        .iter()
        .map(|c| match c.as_str() {
            "primary_key" => "PK",
            "foreign_key" => "FK",
            "unique" => "UNQ",
            other => other,
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn d2_emit_class_or_table(
    builder: &mut DrawBuilder,
    op: Option<&Operation>,
    shape: &str,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    theme: &DialectTheme,
    palette: &D2Palette,
) -> Option<f64> {
    if !matches!(shape, "class" | "sql_table") {
        return None;
    }
    let metrics = DialectProfile::D2.metrics();
    let fill_color = op
        .and_then(|op| style_color_cow(op, "fill"))
        .unwrap_or(std::borrow::Cow::Borrowed(palette.n1.as_str()));
    let stroke_color = op
        .and_then(|op| style_color_cow(op, "stroke"))
        .unwrap_or(std::borrow::Cow::Borrowed(palette.n7.as_str()));
    let stroke_width = op
        .and_then(|op| style_f64(op, "stroke-width"))
        .filter(|v| v.is_finite() && *v >= 0.0)
        .unwrap_or(theme.stroke_width);
    let radius = op
        .and_then(|op| style_f64(op, "border-radius"))
        .filter(|v| v.is_finite() && *v >= 0.0)
        .unwrap_or(0.0);
    let font_size = op
        .and_then(|op| style_f64(op, "font-size"))
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or(20.0);
    let header_font_size = font_size + 4.0;
    let label = op.and_then(|op| attr_str_opt(op, "label")).unwrap_or("");
    let header_color = op
        .and_then(|op| style_color_cow(op, "font-color"))
        .unwrap_or_else(|| stroke_color.clone());
    let id = op.and_then(|op| attr_str_opt(op, "id")).unwrap_or("node");
    let outline_extra = [("join", "round")];
    if radius > 0.0 {
        let mut geometry = BTreeMap::new();
        geometry.insert("shape".to_string(), Attr::str("rect"));
        geometry.insert("x".to_string(), Attr::float(x));
        geometry.insert("y".to_string(), Attr::float(y));
        geometry.insert("width".to_string(), Attr::float(w));
        geometry.insert("height".to_string(), Attr::float(h));
        geometry.insert("rx".to_string(), Attr::float(radius));
        builder.shape_geometry_styled(
            format!("node-shape:{}", id),
            geometry,
            stroke_color.as_ref(),
            fill_color.as_ref(),
            stroke_width,
            &outline_extra,
        );
    } else {
        builder.shape_typed_styled(
            format!("node-shape:{}", id),
            "rect",
            x,
            y,
            w,
            h,
            stroke_color.as_ref(),
            fill_color.as_ref(),
            stroke_width,
            &outline_extra,
        );
    }
    let label_lines: Vec<String> = if label.is_empty() {
        Vec::new()
    } else {
        label.split('\n').map(str::to_string).collect()
    };
    if shape == "class" {
        let members = op
            .map(|op| d2_columns(op, "class_members"))
            .unwrap_or_default();
        let mut fields = Vec::new();
        let mut methods = Vec::new();
        for (raw_name, raw_ty, _) in &members {
            let (token, name, ty, is_method) = d2_split_class_member(raw_name, raw_ty);
            if is_method {
                methods.push((token, name.to_string(), ty));
            } else {
                fields.push((token, name.to_string(), ty));
            }
        }
        let n_rows = 2 + fields.len() + methods.len();
        let row_height = h / n_rows as f64;
        let (_, lh) = if label.is_empty() {
            (0, 0)
        } else {
            metrics.measure_d2_go(
                label,
                "Source Code Pro",
                header_font_size as i32,
                false,
                false,
            )
        };
        let header_height = (2.0 * row_height).max(lh as f64 + 10.0);
        builder.shape_typed_styled(
            format!("class-header:{}", id),
            "rect",
            x,
            y,
            w,
            header_height,
            fill_color.as_ref(),
            "none",
            0.0,
            &[],
        );
        if !label_lines.is_empty() {
            let tx = x + w / 2.0;
            let lty = y + (header_height - lh as f64) / 2.0;
            let ty = lty + font_size;
            let _ = builder.text_styled(
                format!("class-title:{}", id),
                tx,
                ty,
                &label_lines,
                "middle",
                header_font_size,
                header_color.as_ref(),
                Some("Source Code Pro"),
                false,
            );
        }
        let mut row_y = y + header_height;
        for (token, name, ty) in &fields {
            let text_y = row_y + (row_height - font_size) / 2.0 + font_size * 0.75;
            let _ = builder.text_styled(
                format!("class-prefix:{}:{}", id, name),
                x + 10.0,
                text_y,
                &[(*token).to_string()],
                "start",
                font_size,
                palette.b1.as_str(),
                Some("Source Code Pro"),
                false,
            );
            if !name.is_empty() {
                let _ = builder.text_styled(
                    format!("class-name:{}:{}", id, name),
                    x + 30.0,
                    text_y,
                    std::slice::from_ref(name),
                    "start",
                    font_size,
                    fill_color.as_ref(),
                    Some("Source Code Pro"),
                    false,
                );
            }
            if !ty.is_empty() {
                let _ = builder.text_styled(
                    format!("class-type:{}:{}", id, name),
                    x + w - 20.0,
                    text_y,
                    std::slice::from_ref(ty),
                    "end",
                    font_size,
                    "#4A6FF3",
                    Some("Source Code Pro"),
                    false,
                );
            }
            row_y += row_height;
        }
        let sep_inset = if radius > 0.0 && methods.is_empty() {
            radius.min(w / 2.0)
        } else {
            0.0
        };
        let sep = vec![
            PathSegment::new('M', vec![x + sep_inset, row_y]),
            PathSegment::new('L', vec![x + w - sep_inset, row_y]),
        ];
        builder.path_styled(
            format!("class-separator:{}", id),
            &sep,
            fill_color.as_ref(),
            1.0,
            &[],
        );
        for (token, name, ty) in &methods {
            let text_y = row_y + (row_height - font_size) / 2.0 + font_size * 0.75;
            let _ = builder.text_styled(
                format!("class-prefix:{}:{}", id, name),
                x + 10.0,
                text_y,
                &[(*token).to_string()],
                "start",
                font_size,
                palette.b1.as_str(),
                Some("Source Code Pro"),
                false,
            );
            if !name.is_empty() {
                let _ = builder.text_styled(
                    format!("class-name:{}:{}", id, name),
                    x + 30.0,
                    text_y,
                    std::slice::from_ref(name),
                    "start",
                    font_size,
                    fill_color.as_ref(),
                    Some("Source Code Pro"),
                    false,
                );
            }
            if !ty.is_empty() {
                let _ = builder.text_styled(
                    format!("class-type:{}:{}", id, name),
                    x + w - 20.0,
                    text_y,
                    std::slice::from_ref(ty),
                    "end",
                    font_size,
                    "#4A6FF3",
                    Some("Source Code Pro"),
                    false,
                );
            }
            row_y += row_height;
        }
        return Some(stroke_width);
    }
    let columns = op.map(|op| d2_columns(op, "columns")).unwrap_or_default();
    let col_count = columns.len();
    let row_height = h / (1 + col_count) as f64;
    builder.shape_typed_styled(
        format!("table-header:{}", id),
        "rect",
        x,
        y,
        w,
        row_height,
        fill_color.as_ref(),
        "none",
        0.0,
        &[],
    );
    if !label_lines.is_empty() {
        let (_, lh) = metrics.measure_d2_go(
            label,
            "Source Sans Pro",
            header_font_size as i32,
            true,
            false,
        );
        let lty = y + (row_height - lh as f64) / 2.0;
        let ty = lty + lh as f64 * 0.75;
        let _ = builder.text_styled(
            format!("table-title:{}", id),
            x + 10.0,
            ty,
            &label_lines,
            "start",
            header_font_size,
            header_color.as_ref(),
            Some("Source Sans Pro"),
            false,
        );
    }
    let longest_name_w = columns
        .iter()
        .map(|(name, _, _)| {
            metrics
                .measure_d2_go(name, "Source Sans Pro", font_size as i32, false, false)
                .0 as f64
        })
        .fold(0.0f64, f64::max);
    let mut row_y = y + row_height;
    let column_count = columns.len();
    for (col_idx, (name, ty, constraints)) in columns.iter().enumerate() {
        let text_y = row_y + (row_height - font_size) / 2.0 + font_size * 0.75;
        if !name.is_empty() {
            let _ = builder.text_styled(
                format!("table-name:{}:{}", id, name),
                x + 10.0,
                text_y,
                std::slice::from_ref(name),
                "start",
                font_size,
                palette.b1.as_str(),
                Some("Source Sans Pro"),
                false,
            );
        }
        if !ty.is_empty() {
            let _ = builder.text_styled(
                format!("table-type:{}:{}", id, name),
                x + 10.0 + longest_name_w + 20.0,
                text_y,
                std::slice::from_ref(ty),
                "start",
                font_size,
                palette.n2.as_str(),
                Some("Source Sans Pro"),
                false,
            );
        }
        let abbr = d2_constraint_abbr(constraints);
        if !abbr.is_empty() {
            let _ = builder.text_styled(
                format!("table-constraint:{}:{}", id, name),
                x + w - 10.0,
                text_y,
                &[abbr],
                "end",
                font_size,
                "#4A6FF3",
                Some("Source Sans Pro"),
                false,
            );
        }
        row_y += row_height;
        let sep_inset = if radius > 0.0 && col_idx + 1 == column_count {
            radius.min(w / 2.0)
        } else {
            0.0
        };
        let sep = vec![
            PathSegment::new('M', vec![x + sep_inset, row_y]),
            PathSegment::new('L', vec![x + w - sep_inset, row_y]),
        ];
        builder.path_styled(
            format!("table-separator:{}:{}", id, name),
            &sep,
            fill_color.as_ref(),
            2.0,
            &[],
        );
    }
    Some(stroke_width)
}

const D2_TOOLTIP_SVG: &str = include_str!("d2_icons/tooltip.svg");
const D2_LINK_SVG: &str = include_str!("d2_icons/link.svg");

fn d2_icon_id(raw: &str) -> String {
    raw.chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
        .collect()
}

fn d2_clean_link(raw: &str) -> Option<String> {
    let val = raw.trim();
    if val.is_empty() {
        return None;
    }
    let is_remote = |s: &str| -> bool {
        if s.starts_with('/') {
            return true;
        }
        let bytes = s.as_bytes();
        if bytes.is_empty() || !bytes[0].is_ascii_alphabetic() {
            return false;
        }
        let mut i = 1;
        while i < bytes.len() {
            let b = bytes[i];
            if b == b':' {
                return true;
            }
            if !(b.is_ascii_alphanumeric() || b == b'+' || b == b'-' || b == b'.') {
                break;
            }
            i += 1;
        }
        false
    };
    let normalized = if is_remote(val) {
        val.to_string()
    } else {
        let first = val.split('.').next().unwrap_or("");
        if matches!(first, "layers" | "scenarios" | "steps") {
            format!("root.{val}")
        } else {
            val.to_string()
        }
    };
    if is_remote(&normalized) {
        return Some(normalized);
    }
    let first = normalized.split('.').next().unwrap_or("");
    (first == "root").then_some(normalized)
}

fn d2_emit_appendix(
    appendix: &mut Vec<Operation>,
    op: Option<&Operation>,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    shape: &str,
    id: &str,
) {
    let Some(op) = op else {
        return;
    };
    let tooltip = attr_str_opt_from_opt_metadata(op, "tooltip")
        .or_else(|| d2_node_prop(op, "tooltip"))
        .filter(|value| !value.is_empty());
    let link = attr_str_opt_from_opt_metadata(op, "URL")
        .or_else(|| d2_node_prop(op, "link"))
        .filter(|value| !value.is_empty())
        .and_then(d2_clean_link);
    if tooltip.is_none() && link.is_none() {
        return;
    }
    let both_icons = tooltip.is_some() && link.is_some();
    let mut corner = Point::new(x + width, y);
    let mut center = Point::new(x + width / 2.0, y + height / 2.0);
    let offset = (-32.0, 0.0);
    let mut left_on_shape = false;
    match shape {
        "step" | "hexagon" | "queue" | "page" => {
            center.y = y;
        }
        "package" => {
            center.x = x + width;
        }
        "circle" | "oval" | "diamond" | "person" | "cloud" | "cylinder" if both_icons => {
            left_on_shape = true;
            corner.x += offset.0;
            corner.y += offset.1;
        }
        _ => {}
    }
    let v1 = (corner.x - center.x, corner.y - center.y);
    let end = Point::new(corner.x + v1.0, corner.y + v1.1);
    let bbox = (x, y, width, height);
    let p1 = if d2_trace_shape_is_rect(shape) {
        corner
    } else {
        d2_trace_to_shape_border(shape, bbox, corner, end).unwrap_or(corner)
    };
    let p2 = if both_icons {
        if left_on_shape {
            Some(Point::new(p1.x - offset.0, p1.y - offset.1))
        } else {
            Some(Point::new(p1.x + offset.0, p1.y + offset.1))
        }
    } else {
        None
    };
    let (tooltip_p, link_p) = if both_icons && left_on_shape {
        (p2.unwrap_or(p1), p1)
    } else {
        (p1, p2.unwrap_or(p1))
    };
    let suffix = d2_icon_id(id);
    let push_icon =
        |appendix: &mut Vec<Operation>, name: &str, template: &str, px: f64, py: f64| {
            let svg = template
                .replace("%[1]s", "d2icons")
                .replace("%[2]s", &suffix);
            let ix = px.ceil() - 16.0;
            let iy = py.ceil() - 16.0;
            let image = Operation::new("draw.image")
                .with_attr("id", Attr::str(format!("appendix-{name}:{id}")))
                .with_attr("source", Attr::str(format!("{name}.svg")))
                .with_attr("embedded", Attr::Bytes(svg.into_bytes()))
                .with_attr(
                    "bbox",
                    Attr::dict([
                        ("x", Attr::float(ix)),
                        ("y", Attr::float(iy)),
                        ("w", Attr::float(32.0)),
                        ("h", Attr::float(32.0)),
                    ]),
                );
            appendix.push(image);
        };
    if tooltip.is_some() {
        push_icon(
            appendix,
            "tooltip",
            D2_TOOLTIP_SVG,
            tooltip_p.x,
            tooltip_p.y,
        );
    }
    if link.is_some() {
        push_icon(appendix, "link", D2_LINK_SVG, link_p.x, link_p.y);
    }
}

fn d2_parse_color(color: &str) -> Option<(f64, f64, f64)> {
    let color = color.trim();
    if let Some(hex) = color.strip_prefix('#') {
        return match hex.len() {
            3 => {
                let val = u32::from_str_radix(hex, 16).ok()?;
                let r = ((val >> 8) & 0xF) as u8;
                let g = ((val >> 4) & 0xF) as u8;
                let b = (val & 0xF) as u8;
                Some((
                    ((r << 4) | r) as f64 / 255.0,
                    ((g << 4) | g) as f64 / 255.0,
                    ((b << 4) | b) as f64 / 255.0,
                ))
            }
            6 | 8 => {
                let val = u32::from_str_radix(hex, 16).ok()?;
                Some((
                    ((val >> 16) & 0xFF) as f64 / 255.0,
                    ((val >> 8) & 0xFF) as f64 / 255.0,
                    (val & 0xFF) as f64 / 255.0,
                ))
            }
            _ => None,
        };
    }
    let lower = color.to_ascii_lowercase();
    let named = match lower.as_str() {
        "black" => Some(0x000000u32),
        "white" => Some(0xFFFFFF),
        "red" => Some(0xFF0000),
        "green" => Some(0x008000),
        "blue" => Some(0x0000FF),
        "yellow" => Some(0xFFFF00),
        "orange" => Some(0xFFA500),
        "purple" => Some(0x800080),
        "maroon" => Some(0x800000),
        "beige" => Some(0xF5F5DC),
        "cornflowerblue" => Some(0x6495ED),
        "darkcyan" => Some(0x008B8B),
        "darkorange" => Some(0xFF8C00),
        "gold" => Some(0xFFD700),
        "honeydew" => Some(0xF0FFF0),
        "lavender" => Some(0xE6E6FA),
        "lightcyan" => Some(0xE0FFFF),
        "lightgray" => Some(0xD3D3D3),
        "lightgrey" => Some(0xD3D3D3),
        "lightsteelblue" => Some(0xB0C4DE),
        "mistyrose" => Some(0xFFE4E1),
        _ => None,
    };
    if let Some(rgb) = named {
        return Some((
            ((rgb >> 16) & 0xFF) as f64 / 255.0,
            ((rgb >> 8) & 0xFF) as f64 / 255.0,
            (rgb & 0xFF) as f64 / 255.0,
        ));
    }
    for prefix in ["rgb(", "rgba("] {
        if let Some(rest) = lower.strip_prefix(prefix).and_then(|s| s.strip_suffix(')')) {
            let parts: Vec<&str> = rest.split(',').collect();
            if parts.len() >= 3 {
                let parse = |p: &str| -> Option<f64> {
                    let p = p.trim();
                    if let Some(pct) = p.strip_suffix('%') {
                        pct.trim().parse::<f64>().ok().map(|v| v / 100.0)
                    } else {
                        p.parse::<f64>().ok().map(|v| v / 255.0)
                    }
                };
                return Some((parse(parts[0])?, parse(parts[1])?, parse(parts[2])?));
            }
        }
    }
    None
}

fn d2_darken_color(color: &str) -> String {
    match color.trim().to_ascii_uppercase().as_str() {
        "#0A0F25" => return "#0A0F25".to_string(),
        "#676C7E" => return "#0A0F25".to_string(),
        "#9499AB" => return "#676C7E".to_string(),
        "#CFD2DD" => return "#9499AB".to_string(),
        "#DEE1EB" => return "#CFD2DD".to_string(),
        "#EEF1F8" => return "#DEE1EB".to_string(),
        "#FFFFFF" => return "#EEF1F8".to_string(),
        "#0D32B2" => return "#0D32B2".to_string(),
        "#E3E9FD" => return "#E3E9FD".to_string(),
        "#EDF0FD" => return "#E3E9FD".to_string(),
        "#F7F8FE" => return "#EDF0FD".to_string(),
        "#4A6FF3" => return "#4A6FF3".to_string(),
        _ => {}
    }
    let Some((r, g, b)) = d2_parse_color(color) else {
        return color.to_string();
    };
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let (h, s) = if (max - min).abs() < f64::EPSILON {
        (0.0, 0.0)
    } else {
        let d = max - min;
        let s = if l > 0.5 {
            d / (2.0 - max - min)
        } else {
            d / (max + min)
        };
        let h = if (max - r).abs() < f64::EPSILON {
            let mut h = (g - b) / d;
            if g < b {
                h += 6.0;
            }
            h
        } else if (max - g).abs() < f64::EPSILON {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        (h / 6.0, s)
    };
    let new_l = (l - 0.1).max(0.0);
    let q = if new_l < 0.5 {
        new_l * (1.0 + s)
    } else {
        new_l + s - new_l * s
    };
    let p = 2.0 * new_l - q;
    let hue = |mut t: f64| -> f64 {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            return p + (q - p) * 6.0 * t;
        }
        if t < 1.0 / 2.0 {
            return q;
        }
        if t < 2.0 / 3.0 {
            return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
        }
        p
    };
    let (nr, ng, nb) = if s == 0.0 {
        (new_l, new_l, new_l)
    } else {
        (hue(h + 1.0 / 3.0), hue(h), hue(h - 1.0 / 3.0))
    };
    let to_u8 = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", to_u8(nr), to_u8(ng), to_u8(nb))
}

fn d2_border_mask_attr(
    shape: &str,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    stroke_width: f64,
    dash: Option<&str>,
) -> Attr {
    let px = x as i64;
    let py = y as i64;
    let wi = w as i64;
    let hi = h as i64;
    let off = 15i64;
    let d = if shape == "hexagon" {
        let wi_i = wi as i32;
        let hi_i = hi as i32;
        let off_i = off as i32;
        let y_off = off_i / 2;
        let half_y_factor = 43.6f64 / 87.3f64;
        let sc = |v: i32, f: f64| (v as f64 * f) as i32;
        let mut segments: Vec<String> = Vec::new();
        let move_to = |mx: i32, my: i32| format!("M{},{}", mx + px as i32, my + py as i32);
        let line_to = |mx: i32, my: i32| format!("L{},{}", mx + px as i32, my + py as i32);
        segments.push(move_to(sc(wi_i, 0.25), 0));
        for (mx, my) in [
            (sc(wi_i, 0.25) + off_i, -y_off),
            (sc(wi_i, 0.75) + off_i, -y_off),
            (wi_i + off_i, sc(hi_i, half_y_factor) - y_off),
            (sc(wi_i, 0.75) + off_i, hi_i - y_off),
            (sc(wi_i, 0.75), hi_i),
            (sc(wi_i, 0.25), hi_i),
            (0, sc(hi_i, half_y_factor)),
            (sc(wi_i, 0.25), 0),
            (sc(wi_i, 0.75), 0),
            (wi_i, sc(hi_i, half_y_factor)),
            (sc(wi_i, 0.75), hi_i),
        ] {
            segments.push(line_to(mx, my));
        }
        for (mx, my) in [
            (sc(wi_i, 0.75), 0),
            (wi_i, sc(hi_i, half_y_factor)),
            (sc(wi_i, 0.75), hi_i),
        ] {
            segments.push(move_to(mx, my));
            segments.push(line_to(mx + off_i, my - y_off));
        }
        segments.join("")
    } else {
        format!(
            "M{},{}L{},{}L{},{}L{},{}L{},{}L{},{}L{},{}L{},{}L{},{}M{},{}L{},{}",
            px,
            py,
            px + off,
            py - off,
            px + wi + off,
            py - off,
            px + wi + off,
            py + hi - off,
            px + wi,
            py + hi,
            px,
            py + hi,
            px,
            py,
            px + wi,
            py,
            px + wi,
            py + hi,
            px + wi,
            py,
            px + wi + off,
            py - off,
        )
    };
    let mut path = BTreeMap::new();
    path.insert("d".to_string(), Attr::str(d));
    path.insert("stroke_width".to_string(), Attr::float(stroke_width));
    if let Some(dash) = dash {
        path.insert("dash".to_string(), Attr::str(dash));
    }
    path.insert("linejoin".to_string(), Attr::str("round"));
    Attr::dict([
        ("x", Attr::float(px as f64)),
        ("y", Attr::float((py - off) as f64)),
        ("width", Attr::float((wi + off) as f64)),
        ("height", Attr::float((hi + off) as f64)),
        ("paths", Attr::Array(vec![Attr::Dict(path)])),
    ])
}

fn d2_emit_3d_rect(
    builder: &mut DrawBuilder,
    id: &str,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    fill: &str,
    stroke: &str,
    stroke_width: f64,
    stroke_extra: &[(&str, &str)],
    mask: &Attr,
) {
    let px = x as i64;
    let py = y as i64;
    let wi = w as i64;
    let hi = h as i64;
    let off = 15i64;
    let darker = d2_darken_color(fill);
    let side_d = format!(
        "M {} {} L {} {} L {} {} L {} {} L {} {} L {} {} Z",
        px,
        py,
        px + off,
        py - off,
        px + wi + off,
        py - off,
        px + wi + off,
        py + hi - off,
        px + wi,
        py + hi,
        px + wi,
        py
    );
    let mut geometry = BTreeMap::new();
    geometry.insert("shape".to_string(), Attr::str("path"));
    geometry.insert("d".to_string(), Attr::str(side_d));
    builder.shape_geometry_styled(format!("{id}-3d-side"), geometry, &darker, "none", 0.0, &[]);
    if let Some(op) = builder.children.last_mut() {
        op.attrs.insert("mask".to_string(), mask.clone());
    }
    let mut main_geom = BTreeMap::new();
    main_geom.insert("shape".to_string(), Attr::str("rect"));
    main_geom.insert("x".to_string(), Attr::float(px as f64));
    main_geom.insert("y".to_string(), Attr::float(py as f64));
    main_geom.insert("width".to_string(), Attr::float(wi as f64));
    main_geom.insert("height".to_string(), Attr::float(hi as f64));
    builder.shape_geometry_styled(format!("{id}-3d-main"), main_geom, fill, "none", 0.0, &[]);
    if let Some(op) = builder.children.last_mut() {
        op.attrs.insert("mask".to_string(), mask.clone());
    }
    let border_d = format!(
        "M {},{} L {},{} L {},{} L {},{} L {},{} L {},{} L {},{} L {},{} L {},{} M {},{} L {},{}",
        px,
        py,
        px + off,
        py - off,
        px + wi + off,
        py - off,
        px + wi + off,
        py + hi - off,
        px + wi,
        py + hi,
        px,
        py + hi,
        px,
        py,
        px + wi,
        py,
        px + wi,
        py + hi,
        px + wi,
        py,
        px + wi + off,
        py - off,
    );
    let mut border_geom = BTreeMap::new();
    border_geom.insert("shape".to_string(), Attr::str("path"));
    border_geom.insert("d".to_string(), Attr::str(border_d));
    builder.shape_geometry_styled(
        format!("{id}-3d-border"),
        border_geom,
        "none",
        stroke,
        stroke_width,
        stroke_extra,
    );
}

fn d2_emit_3d_hexagon(
    builder: &mut DrawBuilder,
    id: &str,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    fill: &str,
    stroke: &str,
    stroke_width: f64,
    stroke_extra: &[(&str, &str)],
    mask: &Attr,
) {
    let px = x as i32;
    let py = y as i32;
    let wi = w as i32;
    let hi = h as i32;
    let off = 15i32;
    let y_off = off / 2;
    let half_y_factor = 43.6f64 / 87.3f64;
    let sc = |v: i32, f: f64| (v as f64 * f) as i32;
    let darker = d2_darken_color(fill);
    let main_pts = [
        (sc(wi, 0.25), 0),
        (sc(wi, 0.75), 0),
        (wi, sc(hi, half_y_factor)),
        (sc(wi, 0.75), hi),
        (sc(wi, 0.25), hi),
        (0, sc(hi, half_y_factor)),
    ];
    let mut main_d = String::from("M");
    for (i, (mx, my)) in main_pts.iter().enumerate() {
        if i > 0 {
            main_d.push_str(" L");
        }
        main_d.push_str(&format!(" {} {}", mx + px, my + py));
    }
    main_d.push_str(" Z");
    let mut geom = BTreeMap::new();
    geom.insert("shape".to_string(), Attr::str("path"));
    geom.insert("d".to_string(), Attr::str(main_d));
    builder.shape_geometry_styled(format!("{id}-3d-main"), geom, fill, "none", 0.0, &[]);
    if let Some(op) = builder.children.last_mut() {
        op.attrs.insert("mask".to_string(), mask.clone());
    }
    let side_pts = [
        (sc(wi, 0.25) + off, -y_off),
        (sc(wi, 0.75) + off, -y_off),
        (wi + off, sc(hi, half_y_factor) - y_off),
        (sc(wi, 0.75) + off, hi - y_off),
        (sc(wi, 0.75), hi),
        (wi, sc(hi, half_y_factor)),
        (sc(wi, 0.75), 0),
        (sc(wi, 0.25), 0),
    ];
    let mut side_d = String::from("M");
    for (i, (mx, my)) in side_pts.iter().enumerate() {
        if i > 0 {
            side_d.push_str(" L");
        }
        side_d.push_str(&format!(" {} {}", mx + px, my + py));
    }
    side_d.push_str(" Z");
    let mut geom = BTreeMap::new();
    geom.insert("shape".to_string(), Attr::str("path"));
    geom.insert("d".to_string(), Attr::str(side_d));
    builder.shape_geometry_styled(format!("{id}-3d-side"), geom, &darker, "none", 0.0, &[]);
    if let Some(op) = builder.children.last_mut() {
        op.attrs.insert("mask".to_string(), mask.clone());
    }
    let mut border_segments: Vec<String> = Vec::new();
    let abs = |mx: i32, my: i32| (mx + px, my + py);
    let first = abs(sc(wi, 0.25), 0);
    let border_list = [
        (sc(wi, 0.25) + off, -y_off),
        (sc(wi, 0.75) + off, -y_off),
        (wi + off, sc(hi, half_y_factor) - y_off),
        (sc(wi, 0.75) + off, hi - y_off),
        (sc(wi, 0.75), hi),
        (sc(wi, 0.25), hi),
        (0, sc(hi, half_y_factor)),
        (sc(wi, 0.25), 0),
        (sc(wi, 0.75), 0),
        (wi, sc(hi, half_y_factor)),
        (sc(wi, 0.75), hi),
    ];
    border_segments.push(format!("M {} {}", first.0, first.1));
    for (mx, my) in border_list {
        let (ax, ay) = abs(mx, my);
        border_segments.push(format!("L {} {}", ax, ay));
    }
    for (mx, my) in [
        (sc(wi, 0.75), 0),
        (wi, sc(hi, half_y_factor)),
        (sc(wi, 0.75), hi),
    ] {
        let (ax, ay) = abs(mx, my);
        border_segments.push(format!("M {} {}", ax, ay));
        border_segments.push(format!("L {} {}", ax + off, ay - y_off));
    }
    let mut geom = BTreeMap::new();
    geom.insert("shape".to_string(), Attr::str("path"));
    geom.insert("d".to_string(), Attr::str(border_segments.join(" ")));
    builder.shape_geometry_styled(
        format!("{id}-3d-border"),
        geom,
        "none",
        stroke,
        stroke_width,
        stroke_extra,
    );
}

fn d2_emit_remote_image(
    builder: &mut DrawBuilder,
    id: String,
    source: &str,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
) {
    let image = Operation::new("draw.image")
        .with_attr("id", Attr::str(id))
        .with_attr("source", Attr::str(source))
        .with_attr(
            "bbox",
            Attr::dict([
                ("x", Attr::float(x)),
                ("y", Attr::float(y)),
                ("w", Attr::float(w)),
                ("h", Attr::float(h)),
            ]),
        );
    builder.push(image, "draw.image");
}

fn d2_effective_fill_pattern(
    op: Option<&Operation>,
    is_container: bool,
    palette: &D2Palette,
) -> Option<String> {
    let raw = op.and_then(|op| {
        style_str(op, "fill-pattern")
            .or_else(|| d2_node_prop(op, "fill-pattern"))
            .or_else(|| d2_object_prop(op, "fill-pattern"))
    });
    if let Some(raw) = raw {
        let kind = raw.trim().to_ascii_lowercase();
        if kind.is_empty() || kind == "none" {
            return None;
        }
        return Some(kind);
    }
    if palette.container_dots && is_container {
        Some("dots".to_string())
    } else if palette.all_paper {
        Some("paper".to_string())
    } else {
        None
    }
}

fn d2_apply_shape_pattern(builder: &mut DrawBuilder, start: usize, pattern: Option<&str>) {
    let Some(kind) = pattern else {
        return;
    };
    for op in &mut builder.children[start..] {
        if op.name != "draw.shape" {
            continue;
        }
        let id = op
            .attrs
            .get("id")
            .and_then(|value| match value {
                Attr::Str(text) => Some(text.as_str()),
                _ => None,
            })
            .unwrap_or("");
        if id.starts_with("node-inner-border:")
            || id.starts_with("node-shape-multiple:")
            || id.ends_with("-3d-side")
            || id.ends_with("-3d-border")
        {
            continue;
        }
        let mut map = BTreeMap::new();
        map.insert("kind".to_string(), Attr::str(kind));
        op.attrs.insert("pattern".to_string(), Attr::Dict(map));
    }
}

#[derive(Clone, Copy, Debug)]
struct D2Box {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

#[derive(Clone, Copy, Default)]
struct D2Margin {
    top: f64,
    bottom: f64,
    left: f64,
    right: f64,
}

struct D2NodeInfo {
    rect: D2Box,
    shape: String,
    stroke_width: f64,
    label: Option<(f64, f64, &'static str)>,
    margin: D2Margin,
    link_tooltip: bool,
    three_dee: bool,
    multiple: bool,
    shadow: bool,
    icon: Option<(&'static str, String)>,
}

struct D2ClusterInfo {
    shape: String,
    stroke_width: f64,
    label: Option<(f64, f64, &'static str)>,
    margin: D2Margin,
    three_dee: bool,
    multiple: bool,
    icon: Option<(&'static str, String)>,
}

struct D2PlanEdge {
    src: String,
    dst: String,
    route: Vec<Point>,
    label_mid: Option<Point>,
    label_dims: Option<(f64, f64)>,
    stroke_width: f64,
}

struct D2Plan {
    clusters: BTreeMap<String, D2Box>,
    ox: f64,
    oy: f64,
    view_x: f64,
    view_y: f64,
    width: f64,
    height: f64,
}

fn d2_style_flag(op: Option<&Operation>, key: &str) -> bool {
    op.is_some_and(|op| edge_style_bool(op, key, false))
}

fn d2_icon_position(
    op: Option<&Operation>,
    shape: &str,
    is_container: bool,
) -> Option<&'static str> {
    let op = op?;
    if shape == "image" {
        return None;
    }
    let has_icon = attr_str_opt(op, "icon").is_some() || d2_object_prop(op, "icon").is_some();
    if !has_icon {
        return None;
    }
    if let Some(pos) = d2_object_prop(op, "icon.near").and_then(d2_near_to_position) {
        return Some(pos);
    }
    if is_container || matches!(shape, "class" | "sql_table" | "code" | "text") {
        Some("OUTSIDE_TOP_LEFT")
    } else {
        Some("INSIDE_MIDDLE_CENTER")
    }
}

fn d2_icon_size(shape: &str, width: f64, height: f64, pos: &str) -> f64 {
    let (_, _, inner_w, inner_h) = d2_inner_box(shape, 0.0, 0.0, width, height);
    let min_dim = inner_w.min(inner_h) as i32;
    let half_min = (0.5 * min_dim as f64).ceil() as i32;
    let mut size = if pos == "INSIDE_MIDDLE_CENTER" {
        half_min
    } else {
        min_dim.min(32.max(half_min))
    };
    size = size.min(64);
    if !pos.starts_with("OUTSIDE") {
        let cap_w = (inner_w as i32 - 10).max(0);
        let cap_h = (inner_h as i32 - 10).max(0);
        size = size.min(cap_w.min(cap_h));
    }
    size.max(0) as f64
}

fn d2_spacing_for(
    op: Option<&Operation>,
    shape: &str,
    width: f64,
    height: f64,
    theme: &DialectTheme,
    is_container: bool,
    level: u32,
) -> (D2Margin, D2Margin) {
    let mut margin = D2Margin::default();
    let mut padding = D2Margin::default();
    let has_label_shape = !matches!(shape, "text" | "class" | "sql_table" | "code");
    if has_label_shape
        && let Some((lw, lh, pos)) = d2_node_label_info(
            op,
            shape,
            width,
            height,
            theme.font_size,
            theme,
            is_container,
            level,
        )
    {
        let w = lw + 10.0;
        let h = lh + 10.0;
        if pos.starts_with("OUTSIDE_TOP") {
            margin.top = margin.top.max(h);
        } else if pos.starts_with("OUTSIDE_BOTTOM") {
            margin.bottom = margin.bottom.max(h);
        } else if pos.starts_with("OUTSIDE_LEFT") {
            margin.left = margin.left.max(w);
        } else if pos.starts_with("OUTSIDE_RIGHT") {
            margin.right = margin.right.max(w);
        } else if pos.starts_with("INSIDE_TOP") {
            padding.top = padding.top.max(h);
        } else if pos.starts_with("INSIDE_BOTTOM") {
            padding.bottom = padding.bottom.max(h);
        } else if pos == "INSIDE_MIDDLE_LEFT" {
            padding.left = padding.left.max(w);
        } else if pos == "INSIDE_MIDDLE_RIGHT" {
            padding.right = padding.right.max(w);
        }
    }
    if let Some(pos) = d2_icon_position(op, shape, is_container) {
        let side = 74.0;
        if pos.starts_with("OUTSIDE_TOP") {
            margin.top = margin.top.max(side);
        } else if pos.starts_with("OUTSIDE_BOTTOM") {
            margin.bottom = margin.bottom.max(side);
        } else if pos.starts_with("OUTSIDE_LEFT") {
            margin.left = margin.left.max(side);
        } else if pos.starts_with("OUTSIDE_RIGHT") {
            margin.right = margin.right.max(side);
        } else if pos.starts_with("INSIDE_TOP") {
            padding.top = padding.top.max(side);
        } else if pos.starts_with("INSIDE_BOTTOM") {
            padding.bottom = padding.bottom.max(side);
        } else if pos == "INSIDE_MIDDLE_LEFT" {
            padding.left = padding.left.max(side);
        } else if pos == "INSIDE_MIDDLE_RIGHT" {
            padding.right = padding.right.max(side);
        }
    }
    let (dx, dy) = d2_modifier_offset(op);
    margin.right += dx;
    margin.top += dy;
    (margin, padding)
}

struct D2AdjNode {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    margin: D2Margin,
    padding: D2Margin,
}

struct D2AdjEdge {
    src: Option<usize>,
    dst: Option<usize>,
    points: Vec<Point>,
}

fn d2_shift_axis(
    nodes: &mut [D2AdjNode],
    edges: &mut [D2AdjEdge],
    start_idx: usize,
    start: f64,
    distance: f64,
    shift_x: bool,
    is_margin: bool,
) -> Vec<usize> {
    let n = nodes.len();
    let mut needs_move = vec![false; n];
    let mut seen = vec![false; n];
    let mut shifted = vec![false; n];
    let mut shifted_edges = vec![false; edges.len()];
    let mut q = vec![start_idx];
    let mut head = 0usize;
    while head < q.len() {
        let curr = q[head];
        head += 1;
        if seen[curr] {
            continue;
        }
        let curr_coord = if shift_x {
            nodes[curr].x
        } else {
            nodes[curr].y
        };
        if curr != start_idx && !needs_move[curr] && curr_coord < start {
            continue;
        }
        let shift = needs_move[curr]
            || if is_margin {
                start <= curr_coord
            } else {
                start < curr_coord
            };
        if shift {
            if shift_x {
                nodes[curr].x += distance;
            } else {
                nodes[curr].y += distance;
            }
            shifted[curr] = true;
        }
        seen[curr] = true;
        let curr_x = nodes[curr].x;
        let curr_y = nodes[curr].y;
        let curr_w = nodes[curr].w;
        let curr_h = nodes[curr].h;
        for ei in 0..edges.len() {
            if shifted_edges[ei] {
                continue;
            }
            let src = edges[ei].src;
            let dst = edges[ei].dst;
            if src == Some(curr) && dst == Some(curr) {
                for p in &mut edges[ei].points {
                    if shift_x {
                        p.x += distance;
                    } else {
                        p.y += distance;
                    }
                }
                shifted_edges[ei] = true;
                continue;
            }
            if src == Some(curr) {
                let Some(d) = dst else {
                    continue;
                };
                let (dx, dy, dw, dh) = (nodes[d].x, nodes[d].y, nodes[d].w, nodes[d].h);
                if let Some(last) = edges[ei].points.last() {
                    let cond = if shift_x {
                        start <= last.x && dx + dw < last.x + distance
                    } else {
                        start <= last.y && dy + dh < last.y + distance
                    };
                    if cond {
                        needs_move[d] = true;
                    }
                }
                if !seen[d] {
                    q.push(d);
                }
                let was_shifted = shifted[curr];
                let curr_c = if shift_x { curr_x } else { curr_y };
                let mut begin = 0usize;
                if was_shifted && let Some(first) = edges[ei].points.first_mut() {
                    let fc = if shift_x { first.x } else { first.y };
                    if fc < curr_c && fc < start {
                        if shift_x {
                            first.x += distance;
                        } else {
                            first.y += distance;
                        }
                        begin = 1;
                    }
                }
                for p in edges[ei].points.iter_mut().skip(begin) {
                    let pc = if shift_x { p.x } else { p.y };
                    if start <= pc {
                        if shift_x {
                            p.x += distance;
                        } else {
                            p.y += distance;
                        }
                    }
                }
                shifted_edges[ei] = true;
                continue;
            }
            if dst == Some(curr) {
                let Some(s) = src else {
                    continue;
                };
                let (sx, sy, sw, sh) = (nodes[s].x, nodes[s].y, nodes[s].w, nodes[s].h);
                if let Some(first) = edges[ei].points.first() {
                    let cond = if shift_x {
                        start <= first.x && sx + sw < first.x + distance
                    } else {
                        start <= first.y && sy + sh < first.y + distance
                    };
                    if cond {
                        needs_move[s] = true;
                    }
                }
                if !seen[s] {
                    q.push(s);
                }
                let was_shifted = shifted[curr];
                let curr_c = if shift_x { curr_x } else { curr_y };
                let mut end = edges[ei].points.len();
                if was_shifted && let Some(last) = edges[ei].points.last_mut() {
                    let lc = if shift_x { last.x } else { last.y };
                    if lc < curr_c && lc < start {
                        if shift_x {
                            last.x += distance;
                        } else {
                            last.y += distance;
                        }
                        end = end.saturating_sub(1);
                    }
                }
                for p in edges[ei].points.iter_mut().take(end) {
                    let pc = if shift_x { p.x } else { p.y };
                    if start <= pc {
                        if shift_x {
                            p.x += distance;
                        } else {
                            p.y += distance;
                        }
                    }
                }
                shifted_edges[ei] = true;
            }
        }
        if shift_x {
            let mut original_right = curr_x + curr_w;
            if shifted[curr] {
                original_right -= distance;
            }
            for o in 0..n {
                if o == curr {
                    continue;
                }
                if original_right < nodes[o].x
                    && nodes[o].x < original_right + distance + 100.0
                    && curr_y < nodes[o].y + nodes[o].h
                    && nodes[o].y < curr_y + curr_h
                    && !seen[o]
                {
                    q.push(o);
                }
            }
        } else {
            let mut original_bottom = curr_y + curr_h;
            if shifted[curr] {
                original_bottom -= distance;
            }
            for o in 0..n {
                if o == curr {
                    continue;
                }
                if original_bottom < nodes[o].y
                    && nodes[o].y < original_bottom + distance + 100.0
                    && curr_x < nodes[o].x + nodes[o].w
                    && nodes[o].x < curr_x + curr_w
                    && !seen[o]
                {
                    q.push(o);
                }
            }
        }
    }
    let moved: Vec<usize> = (0..n).filter(|i| shifted[*i]).collect();
    let mut out = Vec::new();
    for &m in &moved {
        let mut counts = true;
        for &o in &moved {
            if o == m {
                continue;
            }
            if shift_x {
                if nodes[o].y + nodes[o].h < nodes[m].y || nodes[m].y + nodes[m].h < nodes[o].y {
                    continue;
                }
                if nodes[o].x < nodes[m].x && nodes[m].x < nodes[o].x + nodes[o].w + 100.0 {
                    counts = false;
                    break;
                }
            } else {
                if nodes[o].x + nodes[o].w < nodes[m].x || nodes[m].x + nodes[m].w < nodes[o].x {
                    continue;
                }
                if nodes[o].y < nodes[m].y && nodes[m].y < nodes[o].y + nodes[o].h + 100.0 {
                    counts = false;
                    break;
                }
            }
        }
        if counts {
            out.push(m);
        }
    }
    out
}

fn d2_adjust_cross_rank_spacing(nodes: &mut [D2AdjNode], edges: &mut [D2AdjEdge], shift_x: bool) {
    let n = nodes.len();
    let mut prev_lower = vec![0.0f64; n];
    let mut has_lower = vec![false; n];
    let mut prev_upper = vec![0.0f64; n];
    let mut has_upper = vec![false; n];
    for i in 0..n {
        let margin = nodes[i].margin;
        let padding = nodes[i].padding;
        if !shift_x {
            let mut mb = margin.bottom;
            if has_lower[i] {
                mb -= prev_lower[i];
            }
            if mb > 0.0 {
                let start = nodes[i].y + nodes[i].h;
                let inc = d2_shift_axis(nodes, edges, i, start, mb, false, true);
                for o in inc {
                    if !has_lower[o] || prev_lower[o] < mb {
                        prev_lower[o] = mb;
                        has_lower[o] = true;
                    }
                }
            }
            if padding.bottom > 0.0 {
                let start = nodes[i].y + nodes[i].h;
                d2_shift_axis(nodes, edges, i, start, padding.bottom, false, false);
                nodes[i].h += padding.bottom;
            }
            let mut mt = margin.top;
            if has_upper[i] {
                mt -= prev_upper[i];
            }
            if mt > 0.0 {
                let start = nodes[i].y;
                let inc = d2_shift_axis(nodes, edges, i, start, mt, false, true);
                for o in inc {
                    if !has_upper[o] || prev_upper[o] < mt {
                        prev_upper[o] = mt;
                        has_upper[o] = true;
                    }
                }
            }
            if padding.top > 0.0 {
                let start = nodes[i].y;
                d2_shift_axis(nodes, edges, i, start, padding.top, false, false);
                nodes[i].h += padding.top;
            }
        } else {
            let mut mr = margin.right;
            if has_lower[i] {
                mr -= prev_lower[i];
            }
            if mr > 0.0 {
                let start = nodes[i].x + nodes[i].w;
                let inc = d2_shift_axis(nodes, edges, i, start, mr, true, true);
                for o in inc {
                    if !has_lower[o] || prev_lower[o] < mr {
                        prev_lower[o] = mr;
                        has_lower[o] = true;
                    }
                }
            }
            if padding.right > 0.0 {
                let start = nodes[i].x + nodes[i].w;
                d2_shift_axis(nodes, edges, i, start, padding.right, true, false);
                nodes[i].w += padding.right;
            }
            let mut ml = margin.left;
            if has_upper[i] {
                ml -= prev_upper[i];
            }
            if ml > 0.0 {
                let start = nodes[i].x;
                let inc = d2_shift_axis(nodes, edges, i, start, ml, true, true);
                for o in inc {
                    if !has_upper[o] || prev_upper[o] < ml {
                        prev_upper[o] = ml;
                        has_upper[o] = true;
                    }
                }
            }
            if padding.left > 0.0 {
                let start = nodes[i].x;
                d2_shift_axis(nodes, edges, i, start, padding.left, true, false);
                nodes[i].w += padding.left;
            }
        }
    }
}

pub(crate) fn d2_flip_height(layout: &LayoutResult) -> f64 {
    if layout.graph_size.y.is_finite() && layout.graph_size.y > 0.0 {
        return layout.graph_size.y;
    }
    let mut min_top = f64::INFINITY;
    let mut max_bottom = f64::NEG_INFINITY;
    for node in &layout.nodes {
        let half = node.height / 2.0;
        min_top = min_top.min(node.y - half);
        max_bottom = max_bottom.max(node.y + half);
    }
    if !min_top.is_finite() || !max_bottom.is_finite() {
        return 0.0;
    }
    (min_top + max_bottom).round()
}

pub(crate) fn d2_adjust_layout_result(
    module: &Module,
    profile: DialectProfile,
    layout: &mut LayoutResult,
    flip_height: f64,
) {
    if profile != DialectProfile::D2 || layout.nodes.is_empty() {
        return;
    }
    let mut ops = Vec::new();
    collect_ops(&module.ops, &mut ops);
    let mut node_ops: BTreeMap<String, &Operation> = BTreeMap::new();
    let mut cluster_ops: BTreeMap<String, &Operation> = BTreeMap::new();
    let mut edge_ops: BTreeMap<String, &Operation> = BTreeMap::new();
    for op in &ops {
        let Some(id) = attr_str_opt(op, "id") else {
            continue;
        };
        match op.name.as_str() {
            "diagram.node" => {
                node_ops.insert(id.to_string(), op);
            }
            "diagram.cluster" => {
                cluster_ops.insert(id.to_string(), op);
            }
            "diagram.edge" => {
                edge_ops.insert(id.to_string(), op);
            }
            _ => {}
        }
    }
    let cluster_parents = d2_cluster_parents(&cluster_ops);
    let d2_doc = d2_doc_theme(module);
    let mut theme = profile.theme();
    d2_doc.apply_to_theme(&mut theme);
    let flip = flip_height > 0.0;
    let map_y = |y: f64| if flip { flip_height - y } else { y };
    let mut id_to_idx: BTreeMap<String, usize> = BTreeMap::new();
    for (idx, node) in layout.nodes.iter().enumerate() {
        id_to_idx.insert(node.id.clone(), idx);
    }
    let mut adj_nodes = Vec::with_capacity(layout.nodes.len());
    for node in &layout.nodes {
        let op = node_ops.get(&node.id).copied();
        let shape_key = op
            .map(d2_effective_node_shape)
            .map(|shape| match shape.as_str() {
                "" => "rect".to_string(),
                "sql-table" => "sql_table".to_string(),
                other => other.to_string(),
            })
            .unwrap_or_else(|| "rect".to_string());
        let level = d2_node_level(op, &cluster_parents);
        let (margin, padding) = d2_spacing_for(
            op,
            &shape_key,
            node.width,
            node.height,
            &theme,
            false,
            level,
        );
        adj_nodes.push(D2AdjNode {
            x: (node.x - node.width / 2.0).round(),
            y: (map_y(node.y) - node.height / 2.0).round(),
            w: node.width,
            h: node.height,
            margin,
            padding,
        });
    }
    let value_ids = drawing_ir::semantics::value_id_map(module);
    let mut adj_edges = Vec::with_capacity(layout.edges.len());
    for edge in &layout.edges {
        let op = edge_ops.get(&edge.id).copied();
        let mut src = None;
        let mut dst = None;
        if let Some(op) = op {
            if let (Some(s), Some(d)) = (
                drawing_ir::semantics::edge_endpoint_id(op, 0, &value_ids),
                drawing_ir::semantics::edge_endpoint_id(op, 1, &value_ids),
            ) {
                src = id_to_idx.get(s).copied();
                dst = id_to_idx.get(d).copied();
            }
        }
        adj_edges.push(D2AdjEdge {
            src,
            dst,
            points: edge
                .points
                .iter()
                .map(|p| Point::new(p.x, map_y(p.y)))
                .collect(),
        });
    }
    let dir = d2_root_rankdir(module).unwrap_or(RankDir::Tb);
    let shift_x = !matches!(dir, RankDir::Lr | RankDir::Rl);
    d2_adjust_cross_rank_spacing(&mut adj_nodes, &mut adj_edges, shift_x);
    for (node, adj) in layout.nodes.iter_mut().zip(adj_nodes.iter()) {
        node.width = adj.w;
        node.height = adj.h;
        node.x = adj.x + adj.w / 2.0;
        node.y = map_y(adj.y + adj.h / 2.0);
    }
    for (edge, adj) in layout.edges.iter_mut().zip(adj_edges.iter()) {
        edge.points = adj
            .points
            .iter()
            .map(|p| Point::new(p.x, map_y(p.y)))
            .collect();
    }
}

fn d2_apply_icon_margin(margin: &mut D2Margin, pos: &str) {
    let side = 74.0;
    if pos.starts_with("OUTSIDE_TOP") {
        margin.top = margin.top.max(side);
    } else if pos.starts_with("OUTSIDE_BOTTOM") {
        margin.bottom = margin.bottom.max(side);
    } else if pos.starts_with("OUTSIDE_LEFT") {
        margin.left = margin.left.max(side);
    } else if pos.starts_with("OUTSIDE_RIGHT") {
        margin.right = margin.right.max(side);
    }
}

fn d2_label_margin(label: Option<(f64, f64, &'static str)>, link_tooltip: bool) -> D2Margin {
    let mut margin = D2Margin::default();
    if let Some((lw, lh, pos)) = label {
        match pos {
            "OUTSIDE_TOP_LEFT" | "OUTSIDE_TOP_CENTER" | "OUTSIDE_TOP_RIGHT" => {
                margin.top = lh + 10.0
            }
            "OUTSIDE_BOTTOM_LEFT" | "OUTSIDE_BOTTOM_CENTER" | "OUTSIDE_BOTTOM_RIGHT" => {
                margin.bottom = lh + 10.0
            }
            "OUTSIDE_LEFT_TOP" | "OUTSIDE_LEFT_MIDDLE" | "OUTSIDE_LEFT_BOTTOM" => {
                margin.left = lw + 10.0
            }
            "OUTSIDE_RIGHT_TOP" | "OUTSIDE_RIGHT_MIDDLE" | "OUTSIDE_RIGHT_BOTTOM" => {
                margin.right = lw + 10.0
            }
            _ => {}
        }
    }
    if link_tooltip {
        margin.top = margin.top.max(0.0);
    }
    margin
}

fn d2_near_to_position(value: &str) -> Option<&'static str> {
    Some(match value.trim().to_ascii_lowercase().as_str() {
        "top-left" => "INSIDE_TOP_LEFT",
        "top-center" => "INSIDE_TOP_CENTER",
        "top-right" => "INSIDE_TOP_RIGHT",
        "center-left" => "INSIDE_MIDDLE_LEFT",
        "center-center" => "INSIDE_MIDDLE_CENTER",
        "center-right" => "INSIDE_MIDDLE_RIGHT",
        "bottom-left" => "INSIDE_BOTTOM_LEFT",
        "bottom-center" => "INSIDE_BOTTOM_CENTER",
        "bottom-right" => "INSIDE_BOTTOM_RIGHT",
        "outside-top-left" => "OUTSIDE_TOP_LEFT",
        "outside-top-center" => "OUTSIDE_TOP_CENTER",
        "outside-top-right" => "OUTSIDE_TOP_RIGHT",
        "outside-left-top" => "OUTSIDE_LEFT_TOP",
        "outside-left-center" => "OUTSIDE_LEFT_MIDDLE",
        "outside-left-bottom" => "OUTSIDE_LEFT_BOTTOM",
        "outside-right-top" => "OUTSIDE_RIGHT_TOP",
        "outside-right-center" => "OUTSIDE_RIGHT_MIDDLE",
        "outside-right-bottom" => "OUTSIDE_RIGHT_BOTTOM",
        "outside-bottom-left" => "OUTSIDE_BOTTOM_LEFT",
        "outside-bottom-center" => "OUTSIDE_BOTTOM_CENTER",
        "outside-bottom-right" => "OUTSIDE_BOTTOM_RIGHT",
        "border-top-left" => "BORDER_TOP_LEFT",
        "border-top-center" => "BORDER_TOP_CENTER",
        "border-top-right" => "BORDER_TOP_RIGHT",
        "border-left-top" => "BORDER_LEFT_TOP",
        "border-left-center" => "BORDER_LEFT_MIDDLE",
        "border-left-bottom" => "BORDER_LEFT_BOTTOM",
        "border-right-top" => "BORDER_RIGHT_TOP",
        "border-right-center" => "BORDER_RIGHT_MIDDLE",
        "border-right-bottom" => "BORDER_RIGHT_BOTTOM",
        "border-bottom-left" => "BORDER_BOTTOM_LEFT",
        "border-bottom-center" => "BORDER_BOTTOM_CENTER",
        "border-bottom-right" => "BORDER_BOTTOM_RIGHT",
        _ => return None,
    })
}

fn d2_node_label_info(
    op: Option<&Operation>,
    shape: &str,
    width: f64,
    height: f64,
    fallback_size: f64,
    theme: &DialectTheme,
    is_container: bool,
    level: u32,
) -> Option<(f64, f64, &'static str)> {
    let op = op?;
    let label = attr_str_opt(op, "label").unwrap_or("");
    if label.is_empty() {
        return None;
    }
    let family = d2_font_family_for(Some(op), theme.font_family);
    let size = d2_font_size_for(Some(op), shape, is_container, level, fallback_size);
    let bold = d2_text_bold(Some(op), shape, is_container);
    let italic = d2_text_italic(Some(op));
    let (lw, lh) = d2_node_label_size(Some(op), label, family, size, bold, italic);
    let has_icon = attr_str_opt(op, "icon").is_some() || d2_object_prop(op, "icon").is_some();
    let near = d2_object_prop(op, "label.near").and_then(d2_near_to_position);
    let pos = if let Some(pos) = near {
        pos
    } else if is_container {
        let grid_container = d2_object_prop(op, "grid-rows").is_some()
            || d2_object_prop(op, "grid-columns").is_some();
        if has_icon {
            "OUTSIDE_TOP_RIGHT"
        } else if grid_container {
            "INSIDE_TOP_CENTER"
        } else {
            "OUTSIDE_TOP_CENTER"
        }
    } else {
        d2_node_label_position(shape, has_icon, lw, lh, width, height)
    };
    Some((lw, lh, pos))
}

fn d2_descends_from(
    id: &str,
    cluster_id: &str,
    node_parents: &BTreeMap<String, String>,
    cluster_parents: &BTreeMap<String, String>,
) -> bool {
    if id == cluster_id {
        return true;
    }
    let mut current = node_parents
        .get(id)
        .or_else(|| cluster_parents.get(id))
        .cloned();
    let mut guard = 0usize;
    while let Some(parent) = current {
        if parent == cluster_id {
            return true;
        }
        current = cluster_parents.get(&parent).cloned();
        guard += 1;
        if guard > 64 {
            break;
        }
    }
    false
}

fn d2_extend_shape_bbox(
    bounds: &mut (f64, f64, f64, f64),
    rect: D2Box,
    shape: &str,
    stroke_width: f64,
    label: Option<(f64, f64, &'static str)>,
    three_dee: bool,
    multiple: bool,
    shadow: bool,
    link_tooltip: bool,
    icon_pos: Option<&str>,
) {
    let (x1, y1, x2, y2) = bounds;
    let pos_x = rect.x as i64;
    let pos_y = rect.y as i64;
    let width = rect.w as i64;
    let height = rect.h as i64;
    let half_stroke = (stroke_width / 2.0).ceil() as i64;
    *x1 = (*x1).min((pos_x - half_stroke) as f64);
    *y1 = (*y1).min((pos_y - half_stroke) as f64);
    *x2 = (*x2).max((pos_x + width + half_stroke) as f64);
    *y2 = (*y2).max((pos_y + height + half_stroke) as f64);
    if shape == "c4_person" || shape == "c4-person" {
        let head_radius = (rect.w * 0.22) as i64;
        let head_center_y = (rect.h * 0.18) as i64;
        let head_top = pos_y + head_center_y - head_radius;
        *y1 = (*y1).min((head_top - stroke_width as i64) as f64);
    }
    if let Some(pos) = icon_pos.filter(|pos| pos.starts_with("OUTSIDE")) {
        let side = d2_icon_size(shape, rect.w, rect.h, pos) as i64;
        if pos.starts_with("OUTSIDE_TOP") {
            *y1 = (*y1).min((pos_y - 5 - side) as f64);
        } else if pos.starts_with("OUTSIDE_BOTTOM") {
            *y2 = (*y2).max((pos_y + height + 5 + side) as f64);
        } else if pos.starts_with("OUTSIDE_LEFT") {
            *x1 = (*x1).min((pos_x - 5 - side) as f64);
        } else if pos.starts_with("OUTSIDE_RIGHT") {
            *x2 = (*x2).max((pos_x + width + 5 + side) as f64);
        }
    }
    let stroke_i = stroke_width as i64;
    if link_tooltip {
        *y1 = (*y1).min((pos_y - stroke_i - 16) as f64);
        *x2 = (*x2).max((pos_x + stroke_i + width + 16) as f64);
    }
    if shadow {
        *y2 = (*y2).max((pos_y + height + half_stroke + 5) as f64);
        *x2 = (*x2).max((pos_x + width + half_stroke + 3) as f64);
    }
    if three_dee {
        let offset_y = if shape == "hexagon" { 7 } else { 15 };
        *y1 = (*y1).min((pos_y - offset_y - stroke_i) as f64);
        *x2 = (*x2).max((pos_x + 15 + width + stroke_i) as f64);
    }
    if multiple {
        *y1 = (*y1).min((pos_y - 10 - stroke_i) as f64);
        *x2 = (*x2).max((pos_x + 10 + width + stroke_i) as f64);
    }
    if let Some((lw, lh, pos)) = label {
        let (mut lx, mut ly) = d2_label_top_left(pos, rect.x, rect.y, rect.w, rect.h, lw, lh);
        if three_dee {
            let offset = if shape == "hexagon" { 7.5 } else { 15.0 };
            if pos.starts_with("OUTSIDE_RIGHT") {
                lx += offset;
            }
            if pos.starts_with("OUTSIDE_TOP") {
                ly -= offset;
            }
        }
        if multiple {
            if pos.starts_with("OUTSIDE_RIGHT") {
                lx += 10.0;
            }
            if pos.starts_with("OUTSIDE_TOP") {
                ly -= 10.0;
            }
        }
        let lx_i = lx as i64;
        let ly_i = ly as i64;
        *x1 = (*x1).min(lx_i as f64);
        *y1 = (*y1).min(ly_i as f64);
        *x2 = (*x2).max((lx_i + lw as i64) as f64);
        *y2 = (*y2).max((ly_i + lh as i64) as f64);
    }
    let _ = (x1, y1, x2, y2);
}

#[allow(clippy::too_many_arguments)]
fn d2_build_plan(
    module: &Module,
    layout: &LayoutResult,
    node_ops: &BTreeMap<String, &Operation>,
    cluster_ops: &BTreeMap<String, &Operation>,
    edge_ops: &BTreeMap<String, &Operation>,
    cluster_parents: &BTreeMap<String, String>,
    theme: &DialectTheme,
    root_shift: f64,
    d2_flip: Option<f64>,
) -> Option<D2Plan> {
    let flip_height = d2_flip.unwrap_or_else(|| {
        if layout.nodes.is_empty() {
            0.0
        } else {
            d2_flip_height(layout)
        }
    });
    let flip_y = |y: f64| {
        if flip_height > 0.0 {
            flip_height - y
        } else {
            y
        }
    };
    let mut node_parents: BTreeMap<String, String> = BTreeMap::new();
    for (id, op) in node_ops {
        if let Some(parent) = attr_str_opt(op, "parent_id") {
            node_parents.insert((*id).clone(), parent.to_string());
        }
    }
    let mut node_infos: BTreeMap<String, D2NodeInfo> = BTreeMap::new();
    for node in &layout.nodes {
        let op = node_ops.get(&node.id).copied();
        let shape_key = op
            .map(d2_effective_node_shape)
            .map(|shape| match shape.as_str() {
                "" => "rect".to_string(),
                "sql-table" => "sql_table".to_string(),
                other => other.to_string(),
            })
            .unwrap_or_else(|| "rect".to_string());
        let width = if node.width > 0.0 { node.width } else { 1.0 };
        let height = if node.height > 0.0 { node.height } else { 1.0 };
        let box_ = D2Box {
            x: (node.x - width / 2.0).round(),
            y: (flip_y(node.y) - height / 2.0).round(),
            w: width,
            h: height,
        };
        let level = d2_node_level(op, cluster_parents);
        let label = d2_node_label_info(
            op,
            &shape_key,
            width,
            height,
            theme.font_size,
            theme,
            false,
            level,
        );
        let stroke_width = op
            .and_then(|op| style_f64(op, "stroke-width"))
            .filter(|v| v.is_finite() && *v >= 0.0)
            .unwrap_or(theme.stroke_width);
        let three_dee = d2_style_flag(op, "3d");
        let multiple = d2_style_flag(op, "multiple");
        let shadow = d2_style_flag(op, "shadow");
        let link_tooltip = op.is_some_and(|op| {
            let tooltip = attr_str_opt_from_opt_metadata(op, "tooltip")
                .or_else(|| d2_node_prop(op, "tooltip"))
                .is_some_and(|value| !value.is_empty());
            let link = attr_str_opt_from_opt_metadata(op, "URL")
                .or_else(|| d2_node_prop(op, "link"))
                .filter(|value| !value.is_empty())
                .and_then(d2_clean_link)
                .is_some();
            tooltip || link
        });
        let icon = if shape_key == "image" {
            None
        } else {
            op.and_then(|op| attr_str_opt(op, "icon"))
                .filter(|icon| !icon.is_empty())
                .map(|url| {
                    let pos =
                        d2_icon_position(op, &shape_key, false).unwrap_or("INSIDE_MIDDLE_CENTER");
                    (pos, url.to_string())
                })
        };
        let mut margin = d2_label_margin(label, link_tooltip);
        if let Some((pos, _)) = &icon {
            d2_apply_icon_margin(&mut margin, pos);
        }
        let dx = (if three_dee { 15.0 } else { 0.0 }) + (if multiple { 10.0 } else { 0.0 });
        let dy = dx;
        margin.right += dx;
        margin.top += dy;
        node_infos.insert(
            node.id.clone(),
            D2NodeInfo {
                rect: box_,
                shape: shape_key,
                stroke_width,
                label,
                margin,
                link_tooltip,
                three_dee,
                multiple,
                shadow,
                icon,
            },
        );
    }
    let mut cluster_infos: BTreeMap<String, D2ClusterInfo> = BTreeMap::new();
    for (id, op) in cluster_ops {
        let op = *op;
        let shape = d2_cluster_shape(Some(op));
        let level = d2_cluster_level(id, cluster_parents);
        let label = d2_node_label_info(
            Some(op),
            &shape,
            0.0,
            0.0,
            theme.font_size,
            theme,
            true,
            level,
        );
        let stroke_width = style_f64(op, "stroke-width")
            .filter(|v| v.is_finite() && *v >= 0.0)
            .unwrap_or(theme.stroke_width);
        let three_dee = d2_style_flag(Some(op), "3d");
        let multiple = d2_style_flag(Some(op), "multiple");
        let icon = d2_object_prop(op, "icon")
            .filter(|icon| !icon.is_empty())
            .map(|url| {
                let pos = d2_icon_position(Some(op), &shape, true).unwrap_or("OUTSIDE_TOP_LEFT");
                (pos, url.to_string())
            });
        let mut margin = d2_label_margin(label, false);
        if let Some((pos, _)) = &icon {
            d2_apply_icon_margin(&mut margin, pos);
        }
        let dx = (if three_dee { 15.0 } else { 0.0 }) + (if multiple { 10.0 } else { 0.0 });
        margin.right += dx;
        margin.top += dx;
        cluster_infos.insert(
            id.clone(),
            D2ClusterInfo {
                shape,
                stroke_width,
                label,
                margin,
                three_dee,
                multiple,
                icon,
            },
        );
    }
    let mut raw_cluster_boxes: BTreeMap<String, D2Box> = BTreeMap::new();
    for cluster in &layout.clusters {
        raw_cluster_boxes.insert(
            cluster.id.clone(),
            D2Box {
                x: cluster.x,
                y: flip_y(cluster.y + cluster.height),
                w: cluster.width,
                h: cluster.height,
            },
        );
    }
    let mut endpoint_boxes: BTreeMap<String, (f64, f64, f64, f64)> = node_infos
        .iter()
        .map(|(id, info)| {
            (
                id.clone(),
                (info.rect.x, info.rect.y, info.rect.w, info.rect.h),
            )
        })
        .collect();
    for (id, box_) in &raw_cluster_boxes {
        endpoint_boxes.insert(id.clone(), (box_.x, box_.y, box_.w, box_.h));
    }
    let mut endpoint_shapes: BTreeMap<String, String> = node_infos
        .iter()
        .map(|(id, info)| (id.clone(), info.shape.clone()))
        .collect();
    for (id, info) in &cluster_infos {
        endpoint_shapes.insert(id.clone(), info.shape.clone());
    }
    let value_ids = drawing_ir::semantics::value_id_map(module);
    let mut plan_edges: Vec<D2PlanEdge> = Vec::new();
    for edge in &layout.edges {
        let op = edge_ops.get(&edge.id).copied();
        let endpoints = op.and_then(|op| {
            let src = drawing_ir::semantics::edge_endpoint_id(op, 0, &value_ids)?;
            let dst = drawing_ir::semantics::edge_endpoint_id(op, 1, &value_ids)?;
            Some((src.to_string(), dst.to_string()))
        });
        let mut points: Vec<Point> = edge
            .points
            .iter()
            .map(|p| Point::new(p.x, flip_y(p.y)))
            .collect();
        if points.len() < 2
            && let Some((src, dst)) = endpoints.as_ref()
            && let (Some(a), Some(b)) = (endpoint_boxes.get(src), endpoint_boxes.get(dst))
        {
            points = vec![
                Point::new(a.0 + a.2 / 2.0, a.1 + a.3 / 2.0),
                Point::new(b.0 + b.2 / 2.0, b.1 + b.3 / 2.0),
            ];
        }
        if points.len() < 2 {
            continue;
        }
        if points.len() >= 4 && (points.len() - 1) % 3 == 0 {
            points = points.into_iter().step_by(3).collect();
        }
        let src_box = endpoints
            .as_ref()
            .and_then(|(src, _)| endpoint_boxes.get(src).copied());
        let dst_box = endpoints
            .as_ref()
            .and_then(|(_, dst)| endpoint_boxes.get(dst).copied());
        let same = endpoints.as_ref().is_some_and(|(src, dst)| src == dst);
        let mut route = match (src_box, dst_box) {
            (Some(a), Some(b)) => d2_postprocess_route(&points, a, b, same),
            _ => d2_simplify_route(&points),
        };
        if route.len() < 2 {
            continue;
        }
        if !same {
            let src_shape = endpoints
                .as_ref()
                .and_then(|(src, _)| endpoint_shapes.get(src))
                .map(String::as_str);
            let dst_shape = endpoints
                .as_ref()
                .and_then(|(_, dst)| endpoint_shapes.get(dst))
                .map(String::as_str);
            let src_label = endpoints.as_ref().and_then(|(src, _)| {
                node_infos
                    .get(src)
                    .and_then(|info| {
                        d2_outside_label_box(
                            (info.rect.x, info.rect.y, info.rect.w, info.rect.h),
                            info.label?,
                        )
                    })
                    .or_else(|| {
                        let info = cluster_infos.get(src)?;
                        let box_ = endpoint_boxes.get(src)?;
                        d2_outside_label_box(*box_, info.label?)
                    })
            });
            let dst_label = endpoints.as_ref().and_then(|(_, dst)| {
                node_infos
                    .get(dst)
                    .and_then(|info| {
                        d2_outside_label_box(
                            (info.rect.x, info.rect.y, info.rect.w, info.rect.h),
                            info.label?,
                        )
                    })
                    .or_else(|| {
                        let info = cluster_infos.get(dst)?;
                        let box_ = endpoint_boxes.get(dst)?;
                        d2_outside_label_box(*box_, info.label?)
                    })
            });
            let src_modifier = endpoints
                .as_ref()
                .and_then(|(src, _)| node_ops.get(src))
                .map(|op| d2_modifier_offset(Some(op)))
                .unwrap_or((0.0, 0.0));
            let dst_modifier = endpoints
                .as_ref()
                .and_then(|(_, dst)| node_ops.get(dst))
                .map(|op| d2_modifier_offset(Some(op)))
                .unwrap_or((0.0, 0.0));
            d2_trace_route_ends(
                &mut route,
                src_shape,
                dst_shape,
                src_box,
                dst_box,
                src_label,
                dst_label,
                src_modifier,
                dst_modifier,
            );
        }
        let (curve_route, _) = d2_curve_route(&route);
        let stroke_width = op
            .and_then(|op| edge_style_f64(op, "stroke-width"))
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(theme.edge_width);
        let label_dims = op.and_then(|op| d2_edge_label_size(op, theme.font_family));
        let label_mid = d2_route_midpoint(&curve_route);
        plan_edges.push(D2PlanEdge {
            src: endpoints
                .as_ref()
                .map(|(src, _)| src.clone())
                .unwrap_or_default(),
            dst: endpoints
                .as_ref()
                .map(|(_, dst)| dst.clone())
                .unwrap_or_default(),
            route: curve_route,
            label_mid,
            label_dims,
            stroke_width,
        });
    }
    let mut fitted_clusters: BTreeMap<String, D2Box> = BTreeMap::new();
    let mut cluster_ids: Vec<String> = cluster_ops.keys().cloned().collect();
    cluster_ids.sort_by_key(|id| std::cmp::Reverse(d2_cluster_level(id, cluster_parents)));
    for cluster_id in &cluster_ids {
        let raw = raw_cluster_boxes.get(cluster_id).copied().unwrap_or(D2Box {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        });
        let info = cluster_infos.get(cluster_id);
        // Grid panels are sized by the grid engine (track sizes, gaps and
        // label band); keep that box instead of re-fitting it to the content.
        if cluster_ops
            .get(cluster_id)
            .is_some_and(|op| d2_cluster_is_grid(op))
        {
            fitted_clusters.insert(cluster_id.clone(), raw);
            continue;
        }
        let square = info.is_some_and(|info| {
            matches!(
                info.shape.as_str(),
                "" | "rect" | "rectangle" | "sequence_diagram" | "hierarchy"
            )
        });
        let has_children = node_parents.values().any(|parent| parent == cluster_id)
            || cluster_parents.values().any(|parent| parent == cluster_id);
        if !square || !has_children {
            fitted_clusters.insert(cluster_id.clone(), raw);
            continue;
        }
        let mut inner_top = f64::INFINITY;
        let mut inner_bottom = f64::NEG_INFINITY;
        let mut inner_left = f64::INFINITY;
        let mut inner_right = f64::NEG_INFINITY;
        let mut force_top = false;
        let mut force_bottom = false;
        let mut force_left = false;
        let mut force_right = false;
        let mut found = false;
        for (node_id, node_info) in &node_infos {
            if node_parents.get(node_id).map(String::as_str) != Some(cluster_id.as_str()) {
                continue;
            }
            found = true;
            let b = node_info.rect;
            let margin = &node_info.margin;
            let dx = (if node_info.three_dee { 15.0 } else { 0.0 })
                + (if node_info.multiple { 10.0 } else { 0.0 });
            let dy = dx;
            if margin.top > 30.0 {
                force_top = true;
            }
            if margin.bottom > 30.0 {
                force_bottom = true;
            }
            if margin.left > 30.0 {
                force_left = true;
            }
            if margin.right > 30.0 {
                force_right = true;
            }
            inner_top = inner_top.min(b.y - dy - margin.top.max(30.0));
            inner_bottom = inner_bottom.max(b.y + b.h + margin.bottom.max(30.0));
            inner_left = inner_left.min(b.x - margin.left.max(30.0));
            inner_right = inner_right.max(b.x + b.w + dx + margin.right.max(30.0));
        }
        for (child_id, child_parent) in cluster_parents {
            if child_parent != cluster_id {
                continue;
            }
            let Some(child_box) = fitted_clusters.get(child_id).copied() else {
                continue;
            };
            let Some(child_info) = cluster_infos.get(child_id) else {
                continue;
            };
            found = true;
            let margin = &child_info.margin;
            let dx = (if child_info.three_dee { 15.0 } else { 0.0 })
                + (if child_info.multiple { 10.0 } else { 0.0 });
            let dy = dx;
            if margin.top > 30.0 {
                force_top = true;
            }
            if margin.bottom > 30.0 {
                force_bottom = true;
            }
            if margin.left > 30.0 {
                force_left = true;
            }
            if margin.right > 30.0 {
                force_right = true;
            }
            inner_top = inner_top.min(child_box.y - dy - margin.top.max(30.0));
            inner_bottom = inner_bottom.max(child_box.y + child_box.h + margin.bottom.max(30.0));
            inner_left = inner_left.min(child_box.x - margin.left.max(30.0));
            inner_right = inner_right.max(child_box.x + child_box.w + dx + margin.right.max(30.0));
        }
        for edge in &plan_edges {
            if edge.src.is_empty() || edge.dst.is_empty() {
                continue;
            }
            if !d2_descends_from(&edge.src, cluster_id, &node_parents, cluster_parents)
                || !d2_descends_from(&edge.dst, cluster_id, &node_parents, cluster_parents)
            {
                continue;
            }
            found = true;
            if let (Some((lw, lh)), Some(mid)) = (edge.label_dims, edge.label_mid) {
                let tl_x = (mid.x - lw / 2.0).round();
                let tl_y = (mid.y - lh / 2.0).round();
                inner_top = inner_top.min(tl_y - 30.0);
                inner_bottom = inner_bottom.max(tl_y + lh + 30.0);
                inner_left = inner_left.min(tl_x - 30.0);
                inner_right = inner_right.max(tl_x + lw + 30.0);
            }
            for pt in &edge.route {
                inner_top = inner_top.min(pt.y - 30.0);
                inner_bottom = inner_bottom.max(pt.y + 30.0);
                inner_left = inner_left.min(pt.x - 30.0);
                inner_right = inner_right.max(pt.x + 30.0);
            }
        }
        if !found {
            fitted_clusters.insert(cluster_id.clone(), raw);
            continue;
        }
        let x = if force_left {
            inner_left
        } else {
            raw.x.max(inner_left).min(raw.x + raw.w)
        };
        let y = if force_top {
            inner_top
        } else {
            raw.y.max(inner_top).min(raw.y + raw.h)
        };
        let right = if force_right {
            inner_right
        } else {
            (raw.x + raw.w).min(inner_right).max(x)
        };
        let bottom = if force_bottom {
            inner_bottom
        } else {
            (raw.y + raw.h).min(inner_bottom).max(y)
        };
        fitted_clusters.insert(
            cluster_id.clone(),
            D2Box {
                x,
                y,
                w: (right - x).max(1.0),
                h: (bottom - y).max(1.0),
            },
        );
    }
    let mut bounds = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for info in node_infos.values() {
        d2_extend_shape_bbox(
            &mut bounds,
            info.rect,
            &info.shape,
            info.stroke_width,
            info.label,
            info.three_dee,
            info.multiple,
            info.shadow,
            info.link_tooltip,
            info.icon.as_ref().map(|(pos, _)| *pos),
        );
    }
    for (id, info) in cluster_infos.iter() {
        let Some(box_) = fitted_clusters.get(id).copied() else {
            continue;
        };
        d2_extend_shape_bbox(
            &mut bounds,
            box_,
            &info.shape,
            info.stroke_width,
            info.label,
            info.three_dee,
            info.multiple,
            false,
            false,
            info.icon.as_ref().map(|(pos, _)| *pos),
        );
    }
    for edge in &plan_edges {
        let half_stroke = (edge.stroke_width / 2.0).ceil();
        for pt in &edge.route {
            bounds.0 = bounds.0.min(pt.x.floor() - half_stroke);
            bounds.1 = bounds.1.min(pt.y.floor() - half_stroke);
            bounds.2 = bounds.2.max(pt.x.ceil() + half_stroke);
            bounds.3 = bounds.3.max(pt.y.ceil() + half_stroke);
        }
        if let (Some((lw, lh)), Some(mid)) = (edge.label_dims, edge.label_mid) {
            let tl_x = (mid.x - lw / 2.0).round();
            let tl_y = (mid.y - lh / 2.0).round();
            bounds.0 = bounds.0.min(tl_x);
            bounds.1 = bounds.1.min(tl_y);
            bounds.2 = bounds.2.max(tl_x + lw);
            bounds.3 = bounds.3.max(tl_y + lh);
        }
    }
    if !bounds.0.is_finite() {
        return None;
    }
    let pad = root_shift;
    Some(D2Plan {
        clusters: fitted_clusters,
        ox: 0.0,
        oy: 0.0,
        view_x: bounds.0 - pad,
        view_y: bounds.1 - pad,
        width: (bounds.2 - bounds.0) + 2.0 * pad,
        height: (bounds.3 - bounds.1) + 2.0 * pad,
    })
}

/// Materialize a verified DrawIR `draw.scene` from a diagram module and its
/// legal layout result.
pub fn materialize_diagram_draw(
    module: &Module,
    layout: &LayoutResult,
) -> Result<Module, DiagramLoweringError> {
    materialize_diagram_draw_with_profile(module, layout, profile_for_module(module))
}

/// Materialize a verified DrawIR `draw.scene` using an explicit dialect
/// profile (theme defaults, font metrics and profile text lowering).
fn d2_apply_edge_masks(
    ops: &mut [Operation],
    cutouts: &[(String, Vec<(f64, f64, f64, f64)>)],
    view_x: f64,
    view_y: f64,
    width: f64,
    height: f64,
) {
    for op in ops.iter_mut() {
        let path_id = op.attrs.get("id").and_then(|v| match v {
            Attr::Str(id) => Some(id.as_str()),
            _ => None,
        });
        if op.name == "draw.path"
            && let Some(id) = path_id
            && let Some((_, rects)) = cutouts.iter().find(|(key, _)| key == id)
            && !op.attrs.contains_key("mask")
        {
            let rects = rects
                .iter()
                .map(|(x, y, w, h)| {
                    Attr::dict([
                        ("x", Attr::float(*x)),
                        ("y", Attr::float(*y)),
                        ("width", Attr::float(*w)),
                        ("height", Attr::float(*h)),
                    ])
                })
                .collect::<Vec<_>>();
            op.attrs.insert(
                "mask".to_string(),
                Attr::dict([
                    ("x", Attr::float(view_x)),
                    ("y", Attr::float(view_y)),
                    ("width", Attr::float(width)),
                    ("height", Attr::float(height)),
                    ("rects", Attr::Array(rects)),
                ]),
            );
        }
        for region in op.regions.iter_mut() {
            d2_apply_edge_masks(&mut region.ops, cutouts, view_x, view_y, width, height);
        }
    }
}

pub fn materialize_diagram_draw_with_profile(
    module: &Module,
    layout: &LayoutResult,
    profile: DialectProfile,
) -> Result<Module, DiagramLoweringError> {
    let verified = VerifiedModule::verify_ref(module).map_err(|e| draw_verify_error(&e))?;
    materialize_diagram_draw_verified_with_profile(&verified, layout, profile)
        .map(VerifiedModule::into_module)
}

/// Materialize a DrawIR `draw.scene` from an already verified diagram module,
/// returning a verified DrawIR token without repeating input verification.
pub fn materialize_diagram_draw_verified(
    module: &VerifiedModule<'_>,
    layout: &LayoutResult,
) -> Result<VerifiedModule<'static>, DiagramLoweringError> {
    materialize_diagram_draw_verified_with_profile(
        module,
        layout,
        profile_for_module(module.as_module()),
    )
}

/// Verified-module variant of [`materialize_diagram_draw_with_profile`].
pub fn materialize_diagram_draw_verified_with_profile(
    module: &VerifiedModule<'_>,
    layout: &LayoutResult,
    profile: DialectProfile,
) -> Result<VerifiedModule<'static>, DiagramLoweringError> {
    materialize_diagram_draw_verified_with_profile_and_flip(module, layout, profile, None)
}

fn materialize_diagram_draw_verified_with_profile_and_flip(
    module: &VerifiedModule<'_>,
    layout: &LayoutResult,
    profile: DialectProfile,
    d2_flip: Option<f64>,
) -> Result<VerifiedModule<'static>, DiagramLoweringError> {
    let module = module.as_module();
    let mut ops = Vec::new();
    collect_ops(&module.ops, &mut ops);
    let mut node_ops: BTreeMap<String, &Operation> = BTreeMap::new();
    let mut cluster_ops: BTreeMap<String, &Operation> = BTreeMap::new();
    let mut edge_ops: BTreeMap<String, &Operation> = BTreeMap::new();
    for op in &ops {
        let id = attr_str_opt(op, "id");
        match op.name.as_str() {
            "diagram.node" => {
                if let Some(id) = id {
                    node_ops.insert(id.to_string(), op);
                }
            }
            "diagram.cluster" => {
                if let Some(id) = id {
                    cluster_ops.insert(id.to_string(), op);
                }
            }
            "diagram.edge" => {
                if let Some(id) = id {
                    edge_ops.insert(id.to_string(), op);
                }
            }
            _ => {}
        }
    }

    let document = ops.iter().find(|op| op.name == "diagram.document").copied();
    let doc_metadata = document.and_then(|op| attr_dict(op, "metadata")).cloned();
    let d2_doc = d2_doc_theme(module);
    let d2_palette = &d2_doc.palette;
    let mut theme = profile.theme();
    if profile == DialectProfile::D2 {
        d2_doc.apply_to_theme(&mut theme);
    }
    let metrics = MemoizedMetrics::new(profile.metrics());
    let font = FontSpec::new(theme.font_family, theme.font_size, theme.text_bold, false)
        .map_err(|err| DiagramLoweringError::Draw(err.to_string()))?;
    let mut builder = DrawBuilder::new(0);
    let mut max_x = 0.0f64;
    let mut max_y = 0.0f64;
    let mut background_fill = if profile == DialectProfile::D2 {
        d2_palette.n7.clone()
    } else {
        theme.background.to_string()
    };
    let mut background_stroke = "none".to_string();
    let mut root_stroke_width = 0.0f64;
    let mut root_stroke_dash: Option<f64> = None;
    let mut root_radius = 0.0f64;
    let mut root_double_border = false;
    let mut root_fill_pattern: Option<String> = None;
    if profile == DialectProfile::D2 {
        let root_props = ops
            .iter()
            .find(|op| op.name == "d2.metadata")
            .and_then(|op| attr_dict(op, "metadata"))
            .and_then(|meta| attr_dict_from(meta, "root_props"));
        if let Some(root_props) = root_props {
            if let Some(fill) = attr_str_opt_from(root_props, "style.fill") {
                background_fill = fill.to_string();
            }
            if let Some(stroke) = attr_str_opt_from(root_props, "style.stroke") {
                background_stroke = stroke.to_string();
            }
            if let Some(sw) = attr_str_opt_from(root_props, "style.stroke-width")
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|v| v.is_finite() && *v >= 0.0)
            {
                root_stroke_width = sw;
            }
            if let Some(dash) = attr_str_opt_from(root_props, "style.stroke-dash")
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|v| v.is_finite() && *v > 0.0)
            {
                root_stroke_dash = Some(dash);
            }
            if let Some(radius) = attr_str_opt_from(root_props, "style.border-radius")
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|v| v.is_finite() && *v >= 0.0)
            {
                root_radius = radius;
            }
            if let Some(double) = attr_str_opt_from(root_props, "style.double-border") {
                root_double_border = double.eq_ignore_ascii_case("true");
            }
            if let Some(pattern) = attr_str_opt_from(root_props, "style.fill-pattern") {
                let kind = pattern.trim().to_ascii_lowercase();
                if !kind.is_empty() && kind != "none" {
                    root_fill_pattern = Some(kind);
                }
            }
        }
    }
    let root_half_sw = if root_stroke_width > 0.0 {
        (root_stroke_width / 2.0).ceil()
    } else {
        0.0
    };
    let root_offset = if root_double_border { 5.0 } else { 0.0 };
    let root_shift = if root_double_border {
        4.0 * root_half_sw + root_offset
    } else {
        2.0 * root_half_sw
    };
    let flip_height = d2_flip.unwrap_or_else(|| {
        if layout.nodes.is_empty() {
            0.0
        } else {
            d2_flip_height(layout)
        }
    });
    let flip = flip_height > 0.0;
    let flip_y = |y: f64| if flip { flip_height - y } else { y };

    let has_graph =
        !layout.nodes.is_empty() || !layout.clusters.is_empty() || !layout.edges.is_empty();
    let has_non_graph = ops.iter().any(|op| {
        if profile == DialectProfile::D2 {
            matches!(op.name.as_str(), "plantuml.extension" | "plantuml.metadata")
        } else {
            matches!(
                op.name.as_str(),
                "diagram.table"
                    | "diagram.chart"
                    | "diagram.text"
                    | "plantuml.extension"
                    | "plantuml.metadata"
            )
        }
    });
    let has_content = has_graph || has_non_graph;
    let d2_cluster_parent_map = if profile == DialectProfile::D2 {
        d2_cluster_parents(&cluster_ops)
    } else {
        BTreeMap::new()
    };
    let d2_plan = if profile == DialectProfile::D2 && has_graph && !has_non_graph {
        d2_build_plan(
            module,
            layout,
            &node_ops,
            &cluster_ops,
            &edge_ops,
            &d2_cluster_parent_map,
            &theme,
            root_shift,
            d2_flip,
        )
    } else {
        None
    };
    let (ox, oy) = if let Some(plan) = &d2_plan {
        (plan.ox, plan.oy)
    } else {
        (theme.margin + root_shift, theme.margin + root_shift)
    };
    let (view_x, view_y) = if let Some(plan) = &d2_plan {
        (plan.view_x, plan.view_y)
    } else {
        (0.0, 0.0)
    };
    let dash_attr = root_stroke_dash.map(|dash| {
        let scale = (-0.6 * root_stroke_width + 10.6).log10() * 0.5 + 0.5;
        let scaled_dash = root_stroke_width * dash;
        let gap = scale * scaled_dash;
        format!("{:.6}, {:.6}", scaled_dash, gap)
    });
    let mut bg_indices: Vec<usize> = Vec::new();
    if theme.emit_background && has_content {
        let mut bg_extras: Vec<(&str, &str)> = Vec::new();
        if let Some(dash) = &dash_attr {
            bg_extras.push(("dash", dash.as_str()));
        }
        if root_double_border {
            let _ = builder.shape_typed_styled(
                "background".to_string(),
                "rect",
                0.0,
                0.0,
                1.0,
                1.0,
                &background_fill,
                &background_stroke,
                root_stroke_width,
                &bg_extras,
            );
            bg_indices.push(builder.children.len() - 1);
            let _ = builder.shape_typed_styled(
                "background-inner".to_string(),
                "rect",
                0.0,
                0.0,
                1.0,
                1.0,
                "transparent",
                &background_stroke,
                root_stroke_width,
                &bg_extras,
            );
            bg_indices.push(builder.children.len() - 1);
        } else {
            let _ = builder.shape_typed_styled(
                "background".to_string(),
                "rect",
                0.0,
                0.0,
                1.0,
                1.0,
                &background_fill,
                &background_stroke,
                root_stroke_width,
                &bg_extras,
            );
            bg_indices.push(builder.children.len() - 1);
        }
    }

    let content = materialize_non_graph(&ops, &metrics, &font, &mut builder, 8.0, profile);
    if content
        .as_ref()
        .is_some_and(|layout| layout.suppress_background)
        && !bg_indices.is_empty()
    {
        for idx in bg_indices.drain(..).rev() {
            if idx < builder.children.len() {
                builder.children.remove(idx);
            }
        }
    }
    let custom_view_box = content.as_ref().and_then(|layout| layout.view_box);
    let mut custom_canvas: Option<(f64, f64)> = None;
    #[cfg(feature = "text-plantuml")]
    if profile == DialectProfile::PlantUml {
        custom_canvas = crate::dialect::plantuml::profile::materialize_activity_profile(
            &ops,
            &metrics,
            &mut builder,
        );
    }
    #[cfg(feature = "text-plantuml")]
    if profile == DialectProfile::PlantUml && custom_canvas.is_none() {
        custom_canvas = crate::dialect::plantuml::profile::materialize_sequence_profile(
            &ops,
            &metrics,
            &mut builder,
        );
    }
    #[cfg(feature = "text-plantuml")]
    if profile == DialectProfile::PlantUml && layout.clusters.is_empty() && custom_canvas.is_none()
    {
        let node_list: Vec<&Operation> = ops
            .iter()
            .copied()
            .filter(|op| op.name == "diagram.node")
            .collect();
        if node_list.len() == layout.nodes.len() {
            custom_canvas = crate::dialect::plantuml::profile::materialize_graph_profile(
                &node_list,
                layout.edges.len(),
                &metrics,
                &mut builder,
            );
        }
    }
    let exact_canvas = content.as_ref().and_then(|layout| layout.exact_canvas);
    if custom_canvas.is_none()
        && profile == DialectProfile::Mermaid
        && has_graph
        && let Some((cw, ch)) = exact_canvas
    {
        custom_canvas = Some((cw, ch));
    }
    if let Some(layout) = &content {
        max_x = max_x.max(layout.width);
        max_y = max_y.max(layout.height);
    }
    let graph_dy = content
        .as_ref()
        .map(|layout| layout.height + 8.0)
        .unwrap_or(0.0);

    for cluster in &layout.clusters {
        if custom_canvas.is_some() {
            continue;
        }
        let op = cluster_ops.get(&cluster.id).copied();
        let label = op.and_then(|op| attr_str_opt(op, "label"));
        let plan_box = if profile == DialectProfile::D2 {
            d2_plan
                .as_ref()
                .and_then(|plan| plan.clusters.get(&cluster.id).copied())
        } else {
            None
        };
        let (x, y, cw, ch) = if let Some(box_) = plan_box {
            (box_.x + ox, box_.y + oy, box_.w.max(1.0), box_.h.max(1.0))
        } else {
            (
                cluster.x + ox,
                flip_y(cluster.y + cluster.height) + graph_dy + oy,
                cluster.width.max(1.0),
                cluster.height.max(1.0),
            )
        };
        if profile == DialectProfile::D2 {
            let shape = d2_cluster_shape(op);
            let level = d2_cluster_level(&cluster.id, &d2_cluster_parent_map);
            let stroke_dash = op
                .and_then(|op| style_f64(op, "stroke-dash"))
                .filter(|v| v.is_finite() && *v > 0.0);
            let fill = d2_fill_for(op, &shape, level, true, d2_palette.b6.as_str(), d2_palette);
            let stroke = d2_stroke_for(op, &shape, stroke_dash, d2_palette.b1.as_str(), d2_palette);
            let stroke_width = op
                .and_then(|op| style_f64(op, "stroke-width"))
                .filter(|v| v.is_finite() && *v >= 0.0)
                .unwrap_or(theme.stroke_width);
            let mut stroke_extra = theme_stroke_extra(&theme, false, true);
            let dash_attr = stroke_dash.map(|dash| {
                let scale = (-0.6 * stroke_width + 10.6).log10() * 0.5 + 0.5;
                let scaled_dash = stroke_width * dash;
                format!("{:.6}, {:.6}", scaled_dash, scale * scaled_dash)
            });
            if let Some(dash) = &dash_attr {
                stroke_extra.push(("dash", dash.as_str()));
            }
            let radius = op
                .and_then(|op| style_f64(op, "border-radius"))
                .filter(|v| v.is_finite() && *v >= 0.0)
                .unwrap_or(0.0)
                .min(cw.min(ch) / 2.0);
            let cluster_shape_start = builder.children.len();
            let cluster_three_dee = d2_style_flag(op, "3d");
            let cluster_multiple = d2_style_flag(op, "multiple");
            let cluster_double_border = d2_style_flag(op, "double-border");
            let cluster_3d_shape = cluster_three_dee
                && matches!(
                    shape.as_str(),
                    "" | "rect" | "rectangle" | "square" | "hexagon"
                );
            let cluster_paths = if cluster_3d_shape {
                Vec::new()
            } else {
                d2_shape_paths(&shape, x, y, cw, ch)
            };
            if cluster_3d_shape {
                let mask =
                    d2_border_mask_attr(&shape, x, y, cw, ch, stroke_width, dash_attr.as_deref());
                if shape == "hexagon" {
                    d2_emit_3d_hexagon(
                        &mut builder,
                        &format!("cluster-shape:{}", cluster.id),
                        x,
                        y,
                        cw,
                        ch,
                        fill.as_ref(),
                        stroke.as_ref(),
                        stroke_width,
                        &stroke_extra,
                        &mask,
                    );
                } else {
                    d2_emit_3d_rect(
                        &mut builder,
                        &format!("cluster-shape:{}", cluster.id),
                        x,
                        y,
                        cw,
                        ch,
                        fill.as_ref(),
                        stroke.as_ref(),
                        stroke_width,
                        &stroke_extra,
                        &mask,
                    );
                }
            } else if cluster_double_border
                && matches!(shape.as_str(), "" | "rect" | "rectangle" | "square")
            {
                builder.shape_typed_styled(
                    format!("cluster-shape:{}", cluster.id),
                    "rect",
                    x,
                    y,
                    cw,
                    ch,
                    fill.as_ref(),
                    stroke.as_ref(),
                    stroke_width,
                    &stroke_extra,
                );
                builder.shape_typed_styled(
                    format!("cluster-shape:{}:inner", cluster.id),
                    "rect",
                    x + 5.0,
                    y + 5.0,
                    (cw - 10.0).max(0.0),
                    (ch - 10.0).max(0.0),
                    "transparent",
                    stroke.as_ref(),
                    stroke_width,
                    &stroke_extra,
                );
            } else if matches!(shape.as_str(), "circle" | "oval") {
                builder.shape_typed_styled(
                    format!("cluster-shape:{}", cluster.id),
                    "ellipse",
                    x,
                    y,
                    cw,
                    ch,
                    fill.as_ref(),
                    stroke.as_ref(),
                    stroke_width,
                    &stroke_extra,
                );
            } else if !cluster_paths.is_empty() {
                for (idx, d) in cluster_paths.into_iter().enumerate() {
                    let mut geometry = BTreeMap::new();
                    geometry.insert("shape".to_string(), Attr::str("path"));
                    geometry.insert("d".to_string(), Attr::str(d));
                    let id = if idx == 0 {
                        format!("cluster-shape:{}", cluster.id)
                    } else {
                        format!("cluster-shape:{}:{}", cluster.id, idx)
                    };
                    builder.shape_geometry_styled(
                        id,
                        geometry,
                        fill.as_ref(),
                        stroke.as_ref(),
                        stroke_width,
                        &stroke_extra,
                    );
                }
            } else if radius > 0.0 {
                let mut geometry = BTreeMap::new();
                geometry.insert("shape".to_string(), Attr::str("rect"));
                geometry.insert("x".to_string(), Attr::float(x));
                geometry.insert("y".to_string(), Attr::float(y));
                geometry.insert("width".to_string(), Attr::float(cw));
                geometry.insert("height".to_string(), Attr::float(ch));
                geometry.insert("rx".to_string(), Attr::float(radius));
                builder.shape_geometry_styled(
                    format!("cluster-shape:{}", cluster.id),
                    geometry,
                    fill.as_ref(),
                    stroke.as_ref(),
                    stroke_width,
                    &stroke_extra,
                );
            } else {
                builder.shape_typed_styled(
                    format!("cluster-shape:{}", cluster.id),
                    "rect",
                    x,
                    y,
                    cw,
                    ch,
                    fill.as_ref(),
                    stroke.as_ref(),
                    stroke_width,
                    &stroke_extra,
                );
            }
            let cluster_pattern = d2_effective_fill_pattern(op, true, d2_palette);
            d2_apply_shape_pattern(
                &mut builder,
                cluster_shape_start,
                cluster_pattern.as_deref(),
            );
            max_x = max_x.max(x + cw);
            max_y = max_y.max(y + ch);
            if let Some(label) = label.filter(|l| !l.is_empty()) {
                let lines: Vec<String> = label.split('\n').map(str::to_string).collect();
                let family = d2_font_family_for(op, theme.font_family);
                let size = d2_font_size_for(op, &shape, true, level, theme.font_size);
                let bold = d2_text_bold(op, &shape, true);
                let italic = d2_text_italic(op);
                let color = d2_text_color(op, italic, d2_palette.n1.as_str(), d2_palette);
                let (lw, lh) = d2_node_label_size(op, label, family, size, bold, italic);
                let has_icon = op.is_some_and(|op| {
                    attr_str_opt(op, "icon").is_some() || d2_object_prop(op, "icon").is_some()
                });
                let grid_container = op.is_some_and(|op| {
                    d2_object_prop(op, "grid-rows").is_some()
                        || d2_object_prop(op, "grid-columns").is_some()
                });
                let pos = op
                    .and_then(|op| d2_object_prop(op, "label.near"))
                    .and_then(d2_near_to_position)
                    .unwrap_or(if has_icon {
                        "OUTSIDE_TOP_RIGHT"
                    } else if grid_container {
                        // D2 lays a grid container out as its own sub-board
                        // first, which leaves its label inside the top edge.
                        "INSIDE_TOP_CENTER"
                    } else {
                        "OUTSIDE_TOP_CENTER"
                    });
                let (mut ltx, mut lty) = d2_label_top_left(pos, x, y, cw, ch, lw, lh);
                if cluster_three_dee {
                    let offset = if shape == "hexagon" { 7.5 } else { 15.0 };
                    if pos.starts_with("OUTSIDE_RIGHT") {
                        ltx += offset;
                    }
                    if pos.starts_with("OUTSIDE_TOP") {
                        lty -= offset;
                    }
                }
                if cluster_multiple {
                    if pos.starts_with("OUTSIDE_RIGHT") {
                        ltx += 10.0;
                    }
                    if pos.starts_with("OUTSIDE_TOP") {
                        lty -= 10.0;
                    }
                }
                let _ = builder.text_styled_italic(
                    format!("cluster-label:{}", cluster.id),
                    ltx + lw / 2.0,
                    lty + size,
                    &lines,
                    "middle",
                    size,
                    color.as_ref(),
                    Some(family),
                    bold,
                    italic,
                );
                max_x = max_x.max(ltx + lw);
                max_y = max_y.max(lty + lh);
            }
            if let Some(icon) = op
                .and_then(|op| attr_str_opt(op, "icon").or_else(|| d2_object_prop(op, "icon")))
                .filter(|icon| !icon.is_empty())
            {
                let pos = d2_icon_position(op, &shape, true).unwrap_or("OUTSIDE_TOP_LEFT");
                let size_f = d2_icon_size(&shape, cw, ch, pos);
                let (ix, iy) = if pos.starts_with("OUTSIDE") {
                    d2_label_top_left(pos, x, y, cw, ch, size_f, size_f)
                } else {
                    let (bx, by, bw, bh) = d2_inner_box(&shape, x, y, cw, ch);
                    d2_label_top_left(pos, bx, by, bw, bh, size_f, size_f)
                };
                d2_emit_remote_image(
                    &mut builder,
                    format!("cluster-icon:{}", cluster.id),
                    icon,
                    ix,
                    iy,
                    size_f,
                    size_f,
                );
            }
            continue;
        }
        let fill = op.and_then(|op| style_color_cow(op, "fill"));
        let fill = fill.as_deref().unwrap_or(theme.fill);
        let stroke = op.and_then(|op| style_color_cow(op, "stroke"));
        let stroke = stroke.as_deref().unwrap_or(theme.stroke);
        let stroke_extra = theme_stroke_extra(&theme, false, true);
        builder.shape_typed_styled(
            format!("cluster-shape:{}", cluster.id),
            "rect",
            x,
            y,
            cw,
            ch,
            fill,
            stroke,
            theme.stroke_width,
            &stroke_extra,
        );
        max_x = max_x.max(x + cw);
        max_y = max_y.max(y + ch);
        if let Some(label) = label.filter(|l| !l.is_empty()) {
            let lines: Vec<String> = label.split('\n').map(str::to_string).collect();
            let extent = measure_label_lines(&metrics, &font, &lines);
            let (lx, ly) = cluster
                .label_pos
                .map(|p| (p.x + ox, flip_y(p.y) + graph_dy + oy))
                .unwrap_or((x + 4.0, y + 4.0 + extent.ascent));
            let _ = builder.text_styled(
                format!("cluster-label:{}", cluster.id),
                lx,
                ly,
                &lines,
                "start",
                theme.font_size,
                theme.text_color,
                Some(theme.font_family),
                theme.text_bold,
            );
        }
    }

    let mut d2_pending_appendix: Vec<Operation> = Vec::new();
    let mut node_boxes: BTreeMap<String, (f64, f64, f64, f64)> = BTreeMap::new();
    let mut node_stroke_widths: BTreeMap<String, f64> = BTreeMap::new();
    let mut node_shapes: BTreeMap<String, String> = BTreeMap::new();
    let mut node_label_boxes: BTreeMap<String, ((f64, f64, f64, f64), &'static str)> =
        BTreeMap::new();
    let mut cluster_boxes: BTreeMap<String, (f64, f64, f64, f64)> = BTreeMap::new();
    let mut cluster_raw_boxes: BTreeMap<String, (f64, f64, f64, f64)> = BTreeMap::new();
    let mut cluster_stroke_widths: BTreeMap<String, f64> = BTreeMap::new();
    let mut cluster_shapes: BTreeMap<String, String> = BTreeMap::new();
    let mut cluster_label_boxes: BTreeMap<String, ((f64, f64, f64, f64), &'static str)> =
        BTreeMap::new();
    if profile == DialectProfile::D2 {
        for cluster in &layout.clusters {
            cluster_raw_boxes.insert(
                cluster.id.clone(),
                (
                    cluster.x + ox,
                    flip_y(cluster.y + cluster.height) + oy,
                    cluster.width.max(1.0),
                    cluster.height.max(1.0),
                ),
            );
        }
        if let Some(plan) = &d2_plan {
            for (id, box_) in &plan.clusters {
                cluster_boxes.insert(
                    id.clone(),
                    (box_.x + ox, box_.y + oy, box_.w.max(1.0), box_.h.max(1.0)),
                );
            }
        }
        for (id, op) in &cluster_ops {
            let stroke_width = op
                .attrs
                .get("style")
                .and_then(|style| match style {
                    Attr::Dict(map) => match map.get("stroke-width") {
                        Some(Attr::Float(v)) => Some(*v),
                        Some(Attr::Int(v)) => Some(*v as f64),
                        Some(Attr::Str(s)) => s.trim().parse::<f64>().ok(),
                        _ => None,
                    },
                    _ => None,
                })
                .filter(|v| v.is_finite() && *v >= 0.0)
                .unwrap_or(theme.stroke_width);
            cluster_stroke_widths.insert((*id).clone(), stroke_width);
            let shape = d2_cluster_shape(Some(op));
            cluster_shapes.insert((*id).clone(), shape.clone());
            if let Some(bbox) = cluster_boxes.get(id.as_str()).copied() {
                let level = d2_cluster_level(id, &d2_cluster_parent_map);
                if let Some(label) = d2_node_label_info(
                    Some(op),
                    &shape,
                    bbox.2,
                    bbox.3,
                    theme.font_size,
                    &theme,
                    true,
                    level,
                ) && let Some(box_) = d2_outside_label_box(bbox, label)
                {
                    cluster_label_boxes.insert((*id).clone(), box_);
                }
            }
        }
    }
    for node in &layout.nodes {
        if custom_canvas.is_some() {
            continue;
        }
        let op = node_ops.get(&node.id).copied();
        if profile == DialectProfile::Mermaid
            && op.and_then(|op| attr_str_opt(op, "element_kind")) == Some("packet")
        {
            continue;
        }
        let node_start = builder.children.len();
        let lines = op.map(label_lines).unwrap_or_default();
        let geom = op.and_then(|op| attr_dict(op, "geometry"));
        let raw_shape = if profile == DialectProfile::D2 {
            op.map(d2_effective_node_shape)
                .unwrap_or_else(|| "rect".to_string())
        } else {
            op.and_then(|op| attr_str_opt(op, "shape"))
                .or_else(|| {
                    geom.as_ref().and_then(|map| match map.get("shape") {
                        Some(Attr::Str(s)) => Some(s.as_str()),
                        _ => None,
                    })
                })
                .unwrap_or("rect")
                .to_string()
        };
        let raw_shape = raw_shape.as_str();
        let shape_key = raw_shape.trim().to_ascii_lowercase();
        let shape_key = match shape_key.as_str() {
            "" => "rect".to_string(),
            "sql-table" => "sql_table".to_string(),
            other => other.to_string(),
        };
        let shape_key = shape_key.as_str();
        node_shapes.insert(node.id.clone(), shape_key.to_string());
        let d2_level = if profile == DialectProfile::D2 {
            d2_node_level(op, &d2_cluster_parent_map)
        } else {
            1
        };
        let (font_size, font_family, text_bold, text_italic, text_color) = if profile
            == DialectProfile::D2
        {
            let family = d2_font_family_for(op, theme.font_family);
            let size = d2_font_size_for(op, shape_key, false, d2_level, theme.font_size);
            let bold = d2_text_bold(op, shape_key, false);
            let italic = d2_text_italic(op);
            let color = d2_text_color(op, italic, d2_palette.n1.as_str(), d2_palette);
            (size, family, bold, italic, color)
        } else {
            let style_font_size = op.and_then(|op| style_f64(op, "font-size"));
            let size = style_font_size
                .filter(|v| *v > 0.0)
                .unwrap_or(theme.font_size);
            let style_family = op.and_then(|op| style_str(op, "font-family")).or_else(|| {
                op.and_then(|op| style_str(op, "font")).and_then(|f| {
                    if f.eq_ignore_ascii_case("mono") {
                        Some("Source Code Pro")
                    } else {
                        None
                    }
                })
            });
            let family = style_family.unwrap_or(theme.font_family);
            let bold = op.map_or(theme.text_bold, |op| style_bold(op, theme.text_bold));
            let italic = op.is_some_and(|op| {
                    matches!(op_style(op, "italic"), Some(Attr::Str(v)) if v.eq_ignore_ascii_case("true"))
                });
            let color = op
                .and_then(|op| {
                    style_color_cow(op, "font-color").or_else(|| style_color_cow(op, "color"))
                })
                .unwrap_or(std::borrow::Cow::Borrowed(theme.text_color));
            (size, family, bold, italic, color)
        };
        let text_font = FontSpec::new(font_family, font_size, text_bold, text_italic)
            .map_err(|err| DiagramLoweringError::Draw(err.to_string()))?;
        let node_opacity = if profile == DialectProfile::D2 {
            op.and_then(|op| style_f64(op, "opacity"))
                .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
                .unwrap_or(1.0)
        } else {
            1.0
        };
        let node_text_opacity: Option<f64> = None;

        if raw_shape.eq_ignore_ascii_case("text") {
            let (center_x, center_y) = if let Some(map) = geom.as_ref() {
                (
                    geom_f64(map, "x").unwrap_or(node.x) + ox,
                    geom_f64(map, "y").unwrap_or(node.y) + oy,
                )
            } else if profile == DialectProfile::D2 {
                let width = node.width as i32 as f64;
                let height = node.height as i32 as f64;
                let left = (node.x - width / 2.0).round() + ox;
                let top = (flip_y(node.y) - height / 2.0).round() + graph_dy + oy;
                (left + width / 2.0, top + height / 2.0)
            } else {
                (node.x + ox, flip_y(node.y) + graph_dy + oy)
            };
            let extent = measure_label_lines(&metrics, &text_font, &lines);
            let width = geom
                .as_ref()
                .and_then(|map| geom_f64(map, "width"))
                .filter(|w| *w > 0.0)
                .or_else(|| (node.width > 0.0).then_some(node.width))
                .unwrap_or(extent.width + 16.0);
            let height = geom
                .as_ref()
                .and_then(|map| geom_f64(map, "height"))
                .filter(|h| *h > 0.0)
                .or_else(|| (node.height > 0.0).then_some(node.height))
                .unwrap_or(extent.height + 8.0);
            node_boxes.insert(
                node.id.clone(),
                (
                    center_x - width / 2.0,
                    center_y - height / 2.0,
                    width,
                    height,
                ),
            );
            node_stroke_widths.insert(node.id.clone(), theme.stroke_width);
            if !lines.is_empty() {
                if profile == DialectProfile::D2 {
                    let label_text = op.and_then(|op| attr_str_opt(op, "label")).unwrap_or("");
                    let (lw, lh) = d2_node_label_size(
                        op,
                        label_text,
                        font_family,
                        font_size,
                        text_bold,
                        text_italic,
                    );
                    let (ltx, lty) = d2_label_top_left(
                        "INSIDE_MIDDLE_CENTER",
                        center_x - width / 2.0,
                        center_y - height / 2.0,
                        width,
                        height,
                        lw,
                        lh,
                    );
                    if !op.is_some_and(d2_label_is_markdown) {
                        let _ = builder.text_styled_full(
                            format!("node-label:{}", node.id),
                            ltx + lw / 2.0,
                            lty + font_size,
                            &lines,
                            "middle",
                            font_size,
                            text_color.as_ref(),
                            Some(font_family),
                            text_bold,
                            text_italic,
                            d2_style_flag(op, "underline"),
                            None,
                            node_text_opacity,
                        );
                    }
                } else {
                    let _ = builder.text_styled_italic(
                        format!("node-label:{}", node.id),
                        center_x,
                        center_y - extent.height / 2.0 + extent.ascent,
                        &lines,
                        "middle",
                        font_size,
                        text_color.as_ref(),
                        Some(font_family),
                        text_bold,
                        text_italic,
                    );
                }
            }
            max_x = max_x.max(center_x + width / 2.0);
            max_y = max_y.max(center_y + height / 2.0);
            if profile == DialectProfile::D2 && node_opacity < 1.0 {
                builder.group_since(
                    node_start,
                    format!("node-group:{}", node.id),
                    Some(node_opacity),
                    false,
                );
            }
            continue;
        }

        let extent = measure_label_lines(&metrics, &text_font, &lines);
        let explicit = geom.as_ref().and_then(|map| {
            let x = geom_f64(map, "x")?;
            let y = geom_f64(map, "y")?;
            let width = geom_f64(map, "width").unwrap_or(0.0);
            let height = geom_f64(map, "height").unwrap_or(0.0);
            Some((x, y, width, height))
        });
        let (x, y, width, height) = if let Some((x, y, w, h)) = explicit {
            let width = if w > 0.0 { w } else { node.width.max(1.0) };
            let height = if h > 0.0 { h } else { node.height.max(1.0) };
            (x + ox, y + graph_dy + oy, width, height)
        } else {
            let width = if node.width > 0.0 {
                node.width
            } else {
                extent.width + 16.0
            };
            let height = if node.height > 0.0 {
                node.height
            } else {
                extent.height + 8.0
            };
            if profile == DialectProfile::D2 {
                (
                    (node.x - width / 2.0).round() + ox,
                    (flip_y(node.y) - height / 2.0).round() + graph_dy + oy,
                    width,
                    height,
                )
            } else {
                (
                    node.x - width / 2.0 + ox,
                    flip_y(node.y) - height / 2.0 + graph_dy + oy,
                    width,
                    height,
                )
            }
        };
        node_boxes.insert(node.id.clone(), (x, y, width, height));
        if profile == DialectProfile::D2 && matches!(shape_key, "class" | "sql_table") {
            let stroke_width = d2_emit_class_or_table(
                &mut builder,
                op,
                shape_key,
                x,
                y,
                width,
                height,
                &theme,
                d2_palette,
            )
            .unwrap_or(theme.stroke_width);
            node_stroke_widths.insert(node.id.clone(), stroke_width);
            max_x = max_x.max(x + width);
            max_y = max_y.max(y + height);
            if profile == DialectProfile::D2 && node_opacity < 1.0 {
                builder.group_since(
                    node_start,
                    format!("node-group:{}", node.id),
                    Some(node_opacity),
                    false,
                );
            }
            continue;
        }
        let shape = profile.node_shape(raw_shape);
        let (fill, stroke, stroke_width) = if profile == DialectProfile::D2 {
            let bump_dash = op
                .and_then(|op| style_f64(op, "stroke-dash"))
                .filter(|v| v.is_finite() && *v > 0.0);
            (
                d2_fill_for(
                    op,
                    shape_key,
                    d2_level,
                    false,
                    d2_palette.b6.as_str(),
                    d2_palette,
                ),
                d2_stroke_for(op, shape_key, bump_dash, d2_palette.b1.as_str(), d2_palette),
                op.and_then(|op| style_f64(op, "stroke-width"))
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .unwrap_or(theme.stroke_width),
            )
        } else {
            let f = op
                .and_then(|op| style_color_cow(op, "fill"))
                .unwrap_or(std::borrow::Cow::Borrowed(theme.fill));
            let s = op
                .and_then(|op| style_color_cow(op, "stroke"))
                .unwrap_or(std::borrow::Cow::Borrowed(theme.stroke));
            let w = op
                .and_then(|op| style_f64(op, "stroke-width"))
                .filter(|v| v.is_finite() && *v > 0.0)
                .unwrap_or(theme.stroke_width);
            (f, s, w)
        };
        node_stroke_widths.insert(node.id.clone(), stroke_width);
        let mut stroke_extra = theme_stroke_extra(&theme, false, true);
        let dash_attr = op
            .and_then(|op| style_f64(op, "stroke-dash"))
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(|dash| {
                let scale = (-0.6 * stroke_width + 10.6).log10() * 0.5 + 0.5;
                let scaled_dash = stroke_width * dash;
                format!("{:.6}, {:.6}", scaled_dash, scale * scaled_dash)
            });
        if let Some(dash) = &dash_attr {
            stroke_extra.push(("dash", dash.as_str()));
        }
        let radius = op
            .and_then(|op| style_f64(op, "border-radius"))
            .filter(|v| v.is_finite() && *v >= 0.0)
            .unwrap_or(0.0)
            .min(width.min(height) / 2.0);
        let has_custom_geometry = geom
            .as_ref()
            .is_some_and(|map| map.contains_key("points") || map.contains_key("d"))
            && matches!(shape, "polygon" | "polyline" | "line" | "path");
        let is_image_shape = profile == DialectProfile::D2 && shape_key == "image";
        let is_3d_shape = profile == DialectProfile::D2
            && d2_style_flag(op, "3d")
            && matches!(shape_key, "" | "rect" | "rectangle" | "square" | "hexagon");
        let d2_shape_paths = if profile == DialectProfile::D2 {
            let three_dee = d2_style_flag(op, "3d");
            if three_dee {
                Vec::new()
            } else {
                d2_shape_paths(shape_key, x, y, width, height)
            }
        } else {
            Vec::new()
        };
        let shape_start = builder.children.len();
        if profile == DialectProfile::D2
            && d2_style_flag(op, "multiple")
            && !is_image_shape
            && !is_3d_shape
        {
            let mx = x + 10.0;
            let my = y - 10.0;
            if !d2_shape_paths.is_empty() {
                let multi_paths = d2_shape_paths_at(shape_key, mx, my, width, height);
                for (idx, d) in multi_paths.into_iter().enumerate() {
                    let mut geometry = BTreeMap::new();
                    geometry.insert("shape".to_string(), Attr::str("path"));
                    geometry.insert("d".to_string(), Attr::str(d));
                    builder.shape_geometry_styled(
                        format!("node-shape-multiple:{}:{}", node.id, idx),
                        geometry,
                        fill.as_ref(),
                        stroke.as_ref(),
                        stroke_width,
                        &stroke_extra,
                    );
                }
            } else if radius > 0.0
                && matches!(shape, "rect" | "roundrect" | "rounded" | "roundedrect")
            {
                let mut geometry = BTreeMap::new();
                geometry.insert("shape".to_string(), Attr::str("rect"));
                geometry.insert("x".to_string(), Attr::float(mx));
                geometry.insert("y".to_string(), Attr::float(my));
                geometry.insert("width".to_string(), Attr::float(width));
                geometry.insert("height".to_string(), Attr::float(height));
                geometry.insert("rx".to_string(), Attr::float(radius));
                builder.shape_geometry_styled(
                    format!("node-shape-multiple:{}", node.id),
                    geometry,
                    fill.as_ref(),
                    stroke.as_ref(),
                    stroke_width,
                    &stroke_extra,
                );
            } else {
                builder.shape_typed_styled(
                    format!("node-shape-multiple:{}", node.id),
                    shape,
                    mx,
                    my,
                    width,
                    height,
                    fill.as_ref(),
                    stroke.as_ref(),
                    stroke_width,
                    &stroke_extra,
                );
            }
        }
        if is_3d_shape {
            let id = format!("node-shape:{}", node.id);
            let mask = d2_border_mask_attr(
                shape_key,
                x,
                y,
                width,
                height,
                stroke_width,
                dash_attr.as_deref(),
            );
            if shape_key == "hexagon" {
                d2_emit_3d_hexagon(
                    &mut builder,
                    &id,
                    x,
                    y,
                    width,
                    height,
                    fill.as_ref(),
                    stroke.as_ref(),
                    stroke_width,
                    &stroke_extra,
                    &mask,
                );
            } else {
                d2_emit_3d_rect(
                    &mut builder,
                    &id,
                    x,
                    y,
                    width,
                    height,
                    fill.as_ref(),
                    stroke.as_ref(),
                    stroke_width,
                    &stroke_extra,
                    &mask,
                );
            }
        } else if is_image_shape {
            let url = op.and_then(|op| attr_str_opt(op, "icon")).unwrap_or("");
            d2_emit_remote_image(
                &mut builder,
                format!("node-shape:{}", node.id),
                url,
                x,
                y,
                width,
                height,
            );
        } else if !d2_shape_paths.is_empty() {
            for (idx, d) in d2_shape_paths.into_iter().enumerate() {
                let mut geometry = BTreeMap::new();
                geometry.insert("shape".to_string(), Attr::str("path"));
                geometry.insert("d".to_string(), Attr::str(d));
                let id = if idx == 0 {
                    format!("node-shape:{}", node.id)
                } else {
                    format!("node-shape:{}:{}", node.id, idx)
                };
                builder.shape_geometry_styled(
                    id,
                    geometry,
                    fill.as_ref(),
                    stroke.as_ref(),
                    stroke_width,
                    &stroke_extra,
                );
            }
        } else if has_custom_geometry {
            let mut geom = geom.expect("explicit geometry present").clone();
            if let Some(Attr::Float(v)) = geom.get_mut("x") {
                *v += ox;
            }
            if let Some(Attr::Float(v)) = geom.get_mut("y") {
                *v += graph_dy + oy;
            }
            emit_explicit_shape(
                &mut builder,
                format!("node-shape:{}", node.id),
                &geom,
                fill.as_ref(),
                stroke.as_ref(),
                stroke_width,
                shape,
                &stroke_extra,
            );
        } else if radius > 0.0 && matches!(shape, "rect" | "roundrect" | "rounded" | "roundedrect")
        {
            let mut geometry = BTreeMap::new();
            geometry.insert("shape".to_string(), Attr::str("rect"));
            geometry.insert("x".to_string(), Attr::float(x));
            geometry.insert("y".to_string(), Attr::float(y));
            geometry.insert("width".to_string(), Attr::float(width));
            geometry.insert("height".to_string(), Attr::float(height));
            geometry.insert("rx".to_string(), Attr::float(radius));
            builder.shape_geometry_styled(
                format!("node-shape:{}", node.id),
                geometry,
                fill.as_ref(),
                stroke.as_ref(),
                stroke_width,
                &stroke_extra,
            );
        } else {
            builder.shape_typed_styled(
                format!("node-shape:{}", node.id),
                shape,
                x,
                y,
                width,
                height,
                fill.as_ref(),
                stroke.as_ref(),
                stroke_width,
                &stroke_extra,
            );
        }
        if profile == DialectProfile::D2
            && d2_style_flag(op, "double-border")
            && !is_3d_shape
            && matches!(shape, "rect" | "roundrect" | "rounded" | "roundedrect")
        {
            let inset = 5.0;
            let inner_x = x + inset;
            let inner_y = y + inset;
            let inner_w = (width - 2.0 * inset).max(0.0);
            let inner_h = (height - 2.0 * inset).max(0.0);
            let inner_radius = radius.min(inner_w.min(inner_h) / 2.0);
            if inner_radius > 0.0 {
                let mut geometry = BTreeMap::new();
                geometry.insert("shape".to_string(), Attr::str("rect"));
                geometry.insert("x".to_string(), Attr::float(inner_x));
                geometry.insert("y".to_string(), Attr::float(inner_y));
                geometry.insert("width".to_string(), Attr::float(inner_w));
                geometry.insert("height".to_string(), Attr::float(inner_h));
                geometry.insert("rx".to_string(), Attr::float(inner_radius));
                builder.shape_geometry_styled(
                    format!("node-inner-border:{}", node.id),
                    geometry,
                    "none",
                    stroke.as_ref(),
                    stroke_width,
                    &stroke_extra,
                );
            } else {
                builder.shape_typed_styled(
                    format!("node-inner-border:{}", node.id),
                    "rect",
                    inner_x,
                    inner_y,
                    inner_w,
                    inner_h,
                    "none",
                    stroke.as_ref(),
                    stroke_width,
                    &stroke_extra,
                );
            }
        }
        if profile == DialectProfile::D2 {
            let pattern = d2_effective_fill_pattern(op, false, d2_palette);
            d2_apply_shape_pattern(&mut builder, shape_start, pattern.as_deref());
            if d2_style_flag(op, "shadow")
                && !matches!(shape_key, "text" | "code" | "class" | "sql_table")
            {
                builder.group_since(
                    shape_start,
                    format!("node-shape-group:{}", node.id),
                    None,
                    true,
                );
            }
        }
        max_x = max_x.max(x + width);
        max_y = max_y.max(y + height);
        if !lines.is_empty() {
            if profile == DialectProfile::D2 {
                let label_text = op.and_then(|op| attr_str_opt(op, "label")).unwrap_or("");
                let has_icon = op.is_some_and(|op| attr_str_opt(op, "icon").is_some());
                let (lw, lh) = d2_node_label_size(
                    op,
                    label_text,
                    font_family,
                    font_size,
                    text_bold,
                    text_italic,
                );
                let pos = op
                    .and_then(|op| d2_node_prop(op, "label.near"))
                    .and_then(d2_near_to_position)
                    .unwrap_or_else(|| {
                        d2_node_label_position(shape_key, has_icon, lw, lh, width, height)
                    });
                let (bx, by, bw, bh) = if pos.starts_with("INSIDE") {
                    d2_inner_box(shape_key, x, y, width, height)
                } else {
                    (x, y, width, height)
                };
                let (ltx, lty) = d2_label_top_left(pos, bx, by, bw, bh, lw, lh);
                let tx = ltx + lw / 2.0;
                let ty = lty + font_size;
                if !op.is_some_and(d2_label_is_markdown) {
                    let _ = builder.text_styled_full(
                        format!("node-label:{}", node.id),
                        tx,
                        ty,
                        &lines,
                        "middle",
                        font_size,
                        text_color.as_ref(),
                        Some(font_family),
                        text_bold,
                        text_italic,
                        profile == DialectProfile::D2 && d2_style_flag(op, "underline"),
                        None,
                        node_text_opacity,
                    );
                }
                max_x = max_x.max(ltx + lw);
                max_y = max_y.max(lty + lh);
            } else {
                let tx = x + width / 2.0;
                let ty = y + (height - extent.height) / 2.0 + extent.ascent;
                let _ = builder.text_styled_full(
                    format!("node-label:{}", node.id),
                    tx,
                    ty,
                    &lines,
                    "middle",
                    font_size,
                    text_color.as_ref(),
                    Some(font_family),
                    text_bold,
                    text_italic,
                    profile == DialectProfile::D2 && d2_style_flag(op, "underline"),
                    None,
                    node_text_opacity,
                );
            }
        }
        if profile == DialectProfile::D2 {
            d2_emit_appendix(
                &mut d2_pending_appendix,
                op,
                x,
                y,
                width,
                height,
                shape_key,
                &node.id,
            );
            if !is_image_shape
                && let Some(icon) = op
                    .and_then(|op| attr_str_opt(op, "icon"))
                    .filter(|icon| !icon.is_empty())
            {
                let icon_pos =
                    d2_icon_position(op, shape_key, false).unwrap_or("INSIDE_MIDDLE_CENTER");
                let size_f = d2_icon_size(shape_key, width, height, icon_pos);
                let (ix, iy) = if icon_pos.starts_with("OUTSIDE") {
                    d2_label_top_left(icon_pos, x, y, width, height, size_f, size_f)
                } else {
                    let (bx, by, bw, bh) = d2_inner_box(shape_key, x, y, width, height);
                    d2_label_top_left(icon_pos, bx, by, bw, bh, size_f, size_f)
                };
                d2_emit_remote_image(
                    &mut builder,
                    format!("node-icon:{}", node.id),
                    icon,
                    ix,
                    iy,
                    size_f,
                    size_f,
                );
            }
        }
        if profile == DialectProfile::D2 && node_opacity < 1.0 {
            builder.group_since(
                node_start,
                format!("node-group:{}", node.id),
                Some(node_opacity),
                false,
            );
        }
    }

    let value_ids = drawing_ir::semantics::value_id_map(module);
    let mut d2_mask_cutouts: Vec<(String, Vec<(f64, f64, f64, f64)>)> = Vec::new();
    let mut last_d2_path_ids: Vec<String> = Vec::new();
    if profile == DialectProfile::D2 {
        for (id, bbox) in &node_boxes {
            let Some(op) = node_ops.get(id).copied() else {
                continue;
            };
            let shape = node_shapes.get(id).map(String::as_str).unwrap_or("rect");
            let level = d2_node_level(Some(op), &d2_cluster_parent_map);
            if let Some(label) = d2_node_label_info(
                Some(op),
                shape,
                bbox.2,
                bbox.3,
                theme.font_size,
                &theme,
                false,
                level,
            ) && let Some(box_) = d2_outside_label_box(*bbox, label)
            {
                node_label_boxes.insert((*id).clone(), box_);
            }
        }
    }
    for edge in &layout.edges {
        if custom_canvas.is_some() {
            continue;
        }
        last_d2_path_ids.clear();
        let edge_start = builder.children.len();
        let op = edge_ops.get(&edge.id).copied();
        let mut points: Vec<Point> = edge
            .points
            .iter()
            .map(|p| Point::new(p.x + ox, flip_y(p.y) + graph_dy + oy))
            .collect();
        let mut endpoints: Option<(String, String)> = None;
        if let Some(op) = op {
            if let (Some(from), Some(to)) = (
                drawing_ir::semantics::edge_endpoint_id(op, 0, &value_ids),
                drawing_ir::semantics::edge_endpoint_id(op, 1, &value_ids),
            ) {
                endpoints = Some((from.to_string(), to.to_string()));
            }
        }
        let endpoint_box = |id: &str| -> Option<(f64, f64, f64, f64)> {
            node_boxes
                .get(id)
                .copied()
                .or_else(|| cluster_boxes.get(id).copied())
        };
        if points.len() < 2
            && let Some((from, to)) = endpoints.as_ref()
            && let (Some((fx, fy, fw, fh)), Some((tx, ty, tw, th))) =
                (endpoint_box(from), endpoint_box(to))
        {
            points = vec![
                Point::new(fx + fw / 2.0, fy + fh / 2.0),
                Point::new(tx + tw / 2.0, ty + th / 2.0),
            ];
        }
        if points.len() < 2 {
            continue;
        }
        let stroke = op.and_then(|op| edge_style_raw(op, "stroke"));
        let stroke = stroke
            .as_deref()
            .unwrap_or(if profile == DialectProfile::D2 {
                d2_palette.b1.as_str()
            } else {
                theme.edge_color
            });
        let edge_stroke_width = op
            .and_then(|op| edge_style_f64(op, "stroke-width"))
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(theme.edge_width);
        let edge_opacity = if profile == DialectProfile::D2 {
            op.and_then(|op| edge_style_f64(op, "opacity"))
                .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
                .unwrap_or(1.0)
        } else {
            1.0
        };
        let mut edge_extra = theme_stroke_extra(&theme, true, true);
        let edge_animated = op.is_some_and(|op| edge_style_bool(op, "animated", false));
        let d2_edge_dash = if profile == DialectProfile::D2 {
            op.and_then(|op| edge_style_f64(op, "stroke-dash"))
                .filter(|v| v.is_finite() && *v > 0.0)
                .or_else(|| edge_animated.then_some(5.0))
                .map(|dash| {
                    let scale = (-0.6 * edge_stroke_width + 10.6).log10() * 0.5 + 0.5;
                    let scaled = edge_stroke_width * dash;
                    format!("{:.6}, {:.6}", scaled, scale * scaled)
                })
        } else {
            None
        };
        if let Some(dash) = &d2_edge_dash {
            edge_extra.push(("dash", dash.as_str()));
        }
        let mut d2_label_midpoint: Option<Point> = None;
        if profile == DialectProfile::D2 {
            let d2_edge = op.and_then(|op| attr_dict(op, "d2_edge"));
            let arrow = d2_edge
                .and_then(|map| attr_str_opt_from(map, "arrow"))
                .unwrap_or("->");
            let edge_props = d2_edge.and_then(|map| attr_dict_from(map, "props"));
            let arrowhead_from = |key: &str, filled_key: &str| -> Option<D2Arrowhead> {
                let props = edge_props?;
                let shape = attr_str_opt_from(props, key).unwrap_or("");
                let filled =
                    attr_str_opt_from(props, filled_key).map(|v| v.eq_ignore_ascii_case("true"));
                Some(D2Arrowhead::from_shape(shape, filled))
            };
            let src_arrow = arrow.starts_with('<') || arrow.starts_with('*');
            let dst_arrow = arrow.ends_with('>') || arrow.ends_with('*');
            let src_arrowhead = if src_arrow {
                arrowhead_from("source-arrowhead.shape", "source-arrowhead.style.filled")
                    .unwrap_or(D2Arrowhead::Triangle)
            } else {
                D2Arrowhead::None
            };
            let dst_arrowhead = if dst_arrow {
                arrowhead_from("target-arrowhead.shape", "target-arrowhead.style.filled")
                    .unwrap_or(D2Arrowhead::Triangle)
            } else {
                D2Arrowhead::None
            };
            let src_arrow = !src_arrowhead.is_none();
            let dst_arrow = !dst_arrowhead.is_none();
            let src_shape_stroke = endpoints
                .as_ref()
                .and_then(|(from, _)| {
                    node_stroke_widths
                        .get(from)
                        .or_else(|| cluster_stroke_widths.get(from))
                        .copied()
                })
                .unwrap_or(theme.stroke_width);
            let dst_shape_stroke = endpoints
                .as_ref()
                .and_then(|(_, to)| {
                    node_stroke_widths
                        .get(to)
                        .or_else(|| cluster_stroke_widths.get(to))
                        .copied()
                })
                .unwrap_or(theme.stroke_width);
            let src_box = endpoints.as_ref().and_then(|(from, _)| endpoint_box(from));
            let dst_box = endpoints.as_ref().and_then(|(_, to)| endpoint_box(to));
            if points.len() >= 4 && (points.len() - 1) % 3 == 0 {
                points = points.into_iter().step_by(3).collect();
            }
            let same_edge = endpoints.as_ref().is_some_and(|(from, to)| from == to);
            let raw_endpoint_box = |id: &str| -> Option<(f64, f64, f64, f64)> {
                node_boxes
                    .get(id)
                    .copied()
                    .or_else(|| cluster_raw_boxes.get(id).copied())
            };
            let src_raw_box = endpoints
                .as_ref()
                .and_then(|(from, _)| raw_endpoint_box(from));
            let dst_raw_box = endpoints.as_ref().and_then(|(_, to)| raw_endpoint_box(to));
            let mut route = match (src_raw_box, dst_raw_box) {
                (Some(src_box), Some(dst_box)) => {
                    d2_postprocess_route(&points, src_box, dst_box, same_edge)
                }
                _ => d2_simplify_route(&points),
            };
            if let Some((from, to)) = endpoints.as_ref() {
                if let Some(raw) = cluster_raw_boxes.get(from)
                    && let Some(fitted) = cluster_boxes.get(from)
                    && let Some(p) = route.first_mut()
                {
                    d2_adjust_cluster_route_point(p, *raw, *fitted);
                }
                if let Some(raw) = cluster_raw_boxes.get(to)
                    && let Some(fitted) = cluster_boxes.get(to)
                    && let Some(p) = route.last_mut()
                {
                    d2_adjust_cluster_route_point(p, *raw, *fitted);
                }
            }
            if !same_edge {
                let src_shape = endpoints.as_ref().and_then(|(from, _)| {
                    node_shapes
                        .get(from)
                        .or_else(|| cluster_shapes.get(from))
                        .map(String::as_str)
                });
                let dst_shape = endpoints.as_ref().and_then(|(_, to)| {
                    node_shapes
                        .get(to)
                        .or_else(|| cluster_shapes.get(to))
                        .map(String::as_str)
                });
                let src_label = endpoints.as_ref().and_then(|(from, _)| {
                    node_label_boxes
                        .get(from)
                        .or_else(|| cluster_label_boxes.get(from))
                        .copied()
                });
                let dst_label = endpoints.as_ref().and_then(|(_, to)| {
                    node_label_boxes
                        .get(to)
                        .or_else(|| cluster_label_boxes.get(to))
                        .copied()
                });
                let src_modifier = endpoints
                    .as_ref()
                    .and_then(|(from, _)| {
                        node_ops
                            .get(from)
                            .copied()
                            .or_else(|| cluster_ops.get(from).copied())
                    })
                    .map(|op| d2_modifier_offset(Some(op)))
                    .unwrap_or((0.0, 0.0));
                let dst_modifier = endpoints
                    .as_ref()
                    .and_then(|(_, to)| {
                        node_ops
                            .get(to)
                            .copied()
                            .or_else(|| cluster_ops.get(to).copied())
                    })
                    .map(|op| d2_modifier_offset(Some(op)))
                    .unwrap_or((0.0, 0.0));
                d2_trace_route_ends(
                    &mut route,
                    src_shape,
                    dst_shape,
                    src_box,
                    dst_box,
                    src_label,
                    dst_label,
                    src_modifier,
                    dst_modifier,
                );
            }
            let (curve_route, _) = d2_curve_route(&route);
            d2_label_midpoint = d2_route_midpoint(&curve_route);
            let segments = d2_edge_segments(
                &route,
                src_arrow,
                dst_arrow,
                edge_stroke_width,
                src_shape_stroke,
                dst_shape_stroke,
            );
            if segments.is_empty() {
                continue;
            }
            let mut marker_map = BTreeMap::new();
            if !src_arrowhead.is_none() {
                marker_map.insert(
                    "start".to_string(),
                    d2_marker_attr(false, src_arrowhead, stroke, edge_stroke_width, None),
                );
            }
            if !dst_arrowhead.is_none() {
                marker_map.insert(
                    "end".to_string(),
                    d2_marker_attr(true, dst_arrowhead, stroke, edge_stroke_width, None),
                );
            }
            let segments = d2_round_segments(&segments);
            let path_id = format!("edge-path:{}", edge.id);
            let bidirectional_animated = edge_animated
                && ((src_arrowhead.is_none() && dst_arrowhead.is_none())
                    || (!src_arrowhead.is_none() && !dst_arrowhead.is_none()));
            let mut split_written = false;
            if bidirectional_animated
                && let Some((path1, path2)) = d2_split_segments(&segments, 0.5)
            {
                let path2_id = format!("edge-path:{}:1", edge.id);
                let mut markers1 = marker_map.clone();
                markers1.remove("end");
                let mut markers2 = marker_map.clone();
                markers2.remove("start");
                let markers1 = (!markers1.is_empty()).then_some(Attr::Dict(markers1));
                let markers2 = (!markers2.is_empty()).then_some(Attr::Dict(markers2));
                builder.path_styled_marked(
                    path_id.clone(),
                    &path1,
                    stroke,
                    edge_stroke_width,
                    &edge_extra,
                    markers1,
                );
                builder.path_styled_marked(
                    path2_id.clone(),
                    &path2,
                    stroke,
                    edge_stroke_width,
                    &edge_extra,
                    markers2,
                );
                d2_mask_cutouts.push((path_id.clone(), Vec::new()));
                d2_mask_cutouts.push((path2_id.clone(), Vec::new()));
                last_d2_path_ids = vec![path_id.clone(), path2_id];
                split_written = true;
            }
            if !split_written {
                builder.path_styled_marked(
                    path_id.clone(),
                    &segments,
                    stroke,
                    edge_stroke_width,
                    &edge_extra,
                    (!marker_map.is_empty()).then_some(Attr::Dict(marker_map)),
                );
                d2_mask_cutouts.push((path_id.clone(), Vec::new()));
                last_d2_path_ids = vec![path_id.clone()];
            }
        } else {
            builder.path_styled(
                format!("edge-path:{}", edge.id),
                &line_segments(&points),
                stroke,
                edge_stroke_width,
                &edge_extra,
            );
        }
        let mut d2_edge_icon_mask: Option<(f64, f64, f64, f64)> = None;
        if profile == DialectProfile::D2
            && let Some(op) = op
        {
            let edge_icon = attr_dict(op, "d2_edge")
                .and_then(|map| attr_dict_from(map, "props"))
                .and_then(|props| attr_str_opt_from(props, "icon"))
                .filter(|icon| !icon.is_empty())
                .map(str::to_string);
            if let (Some(icon), Some(mid)) = (edge_icon, d2_label_midpoint) {
                let label_dims = d2_edge_label_size(op, theme.font_family);
                let (icon_x, icon_y) = if let Some((lw, lh)) = label_dims {
                    let tl_x = (mid.x - lw / 2.0).round();
                    let tl_y = (mid.y - lh / 2.0).round();
                    (tl_x - 8.0 - 32.0, tl_y + lh / 2.0 - 16.0)
                } else {
                    ((mid.x - 16.0).round(), (mid.y - 16.0).round())
                };
                d2_emit_remote_image(
                    &mut builder,
                    format!("edge-icon:{}", edge.id),
                    &icon,
                    icon_x,
                    icon_y,
                    32.0,
                    32.0,
                );
                if let Some((lw, lh)) = label_dims {
                    let tl_x = (mid.x - lw / 2.0).round();
                    let tl_y = (mid.y - lh / 2.0).round();
                    d2_edge_icon_mask =
                        Some((tl_x - 8.0 - 32.0 - 2.0, tl_y, lw + 8.0 + 32.0 + 4.0, lh));
                } else {
                    for path_id in &last_d2_path_ids {
                        if let Some((_, rects)) =
                            d2_mask_cutouts.iter_mut().find(|(id, _)| id == path_id)
                        {
                            rects.push((icon_x - 2.0, icon_y, 36.0, 32.0));
                        }
                    }
                }
            }
        }
        if let Some(op) = op
            && let Some(label) = attr_str_opt(op, "label").filter(|l| !l.is_empty())
        {
            let lines: Vec<String> = label.split('\n').map(str::to_string).collect();
            let (label_size, label_bold, label_italic, label_family, label_color) =
                if profile == DialectProfile::D2 {
                    let label_size = edge_style_f64(op, "font-size")
                        .filter(|v| *v > 0.0)
                        .unwrap_or(theme.edge_label_size);
                    let label_bold = d2_style_bold(op, theme.edge_label_bold);
                    let label_italic = edge_style_bool(op, "italic", theme.edge_label_italic);
                    let label_family = {
                        let raw = edge_style_raw(op, "font-family")
                            .or_else(|| edge_style_raw(op, "font"));
                        match raw.as_deref() {
                            Some(f)
                                if f.eq_ignore_ascii_case("mono")
                                    || f.contains("Source Code Pro")
                                    || f.contains("mono") =>
                            {
                                "Source Code Pro"
                            }
                            _ => "Source Sans Pro",
                        }
                    };
                    let explicit =
                        edge_style_raw(op, "font-color").or_else(|| edge_style_raw(op, "color"));
                    let color = if explicit.is_some() {
                        explicit.unwrap().into_owned()
                    } else if label_italic {
                        d2_palette.n2.clone()
                    } else {
                        d2_palette.n1.clone()
                    };
                    (label_size, label_bold, label_italic, label_family, color)
                } else {
                    let label_size = style_f64(op, "font-size")
                        .filter(|v| *v > 0.0)
                        .unwrap_or(theme.edge_label_size);
                    let label_bold = style_bold(op, theme.edge_label_bold);
                    let label_italic = match op_style(op, "italic") {
                        Some(Attr::Str(v)) => v.eq_ignore_ascii_case("true"),
                        Some(Attr::Bool(v)) => *v,
                        _ => theme.edge_label_italic,
                    };
                    let label_family = style_str(op, "font-family")
                        .or_else(|| {
                            style_str(op, "font").and_then(|f| {
                                if f.eq_ignore_ascii_case("mono") {
                                    Some("Source Code Pro")
                                } else {
                                    None
                                }
                            })
                        })
                        .unwrap_or(theme.font_family);
                    let label_color = style_color_cow(op, "font-color")
                        .map(|c| c.into_owned())
                        .unwrap_or_else(|| theme.edge_label_color.to_string());
                    (
                        label_size,
                        label_bold,
                        label_italic,
                        label_family,
                        label_color,
                    )
                };
            let label_font = FontSpec::new(label_family, label_size, label_bold, false)
                .map_err(|err| DiagramLoweringError::Draw(err.to_string()))?;
            let extent = measure_label_lines(&metrics, &label_font, &lines);
            let d2_label_dims = if profile == DialectProfile::D2 {
                d2_edge_label_size(op, theme.font_family)
            } else {
                None
            };
            let midpoint = if profile == DialectProfile::D2 {
                d2_label_midpoint.unwrap_or_else(|| {
                    let first = points[0];
                    let last = points[points.len() - 1];
                    Point::new((first.x + last.x) / 2.0, (first.y + last.y) / 2.0)
                })
            } else {
                edge.label_pos
                    .map(|p| Point::new(p.x + ox, flip_y(p.y) + graph_dy + oy))
                    .unwrap_or_else(|| {
                        let first = points[0];
                        let last = points[points.len() - 1];
                        Point::new((first.x + last.x) / 2.0, (first.y + last.y) / 2.0)
                    })
            };
            let (label_x, label_y) = if let Some((label_w, label_h)) = d2_label_dims {
                let tl_x = (midpoint.x - label_w / 2.0).round();
                let tl_y = (midpoint.y - label_h / 2.0).round();
                if profile == DialectProfile::D2
                    && let Some(fill) = edge_style_raw(op, "fill")
                        .filter(|f| !f.is_empty() && !f.eq_ignore_ascii_case("transparent"))
                {
                    let bg_start = builder.children.len();
                    let mut geometry = BTreeMap::new();
                    geometry.insert("shape".to_string(), Attr::str("rect"));
                    geometry.insert("x".to_string(), Attr::float(tl_x - 4.0));
                    geometry.insert("y".to_string(), Attr::float(tl_y - 3.0));
                    geometry.insert("width".to_string(), Attr::float(label_w + 8.0));
                    geometry.insert("height".to_string(), Attr::float(label_h + 6.0));
                    geometry.insert("rx".to_string(), Attr::float(10.0));
                    builder.shape_geometry_styled(
                        format!("edge-label-bg:{}", edge.id),
                        geometry,
                        fill.as_ref(),
                        "none",
                        0.0,
                        &[],
                    );
                    let _ = bg_start;
                }
                max_x = max_x.max(tl_x + label_w - ox);
                max_y = max_y.max(tl_y + label_h - oy);
                for path_id in &last_d2_path_ids {
                    if let Some((_, rects)) =
                        d2_mask_cutouts.iter_mut().find(|(id, _)| id == path_id)
                    {
                        if let Some(mask_rect) = d2_edge_icon_mask {
                            rects.push(mask_rect);
                        } else {
                            rects.push((tl_x - 2.0, tl_y, label_w + 4.0, label_h));
                        }
                    }
                }
                (tl_x + label_w / 2.0, tl_y + label_size as f64)
            } else {
                (midpoint.x, midpoint.y - extent.height / 2.0 + extent.ascent)
            };
            let (label_underline, label_link) = if profile == DialectProfile::D2 {
                let edge_props =
                    attr_dict(op, "d2_edge").and_then(|map| attr_dict_from(map, "props"));
                let link = edge_props
                    .and_then(|props| attr_str_opt_from(props, "link"))
                    .or_else(|| attr_str_opt_from_opt_metadata(op, "URL"))
                    .map(str::to_string);
                let underline = edge_style_bool(op, "underline", false) || link.is_some();
                (underline, link)
            } else {
                (false, None)
            };
            let label_color = if label_link.is_some() {
                "blue".to_string()
            } else {
                label_color
            };
            let _ = builder.text_styled_full(
                format!("edge-label:{}", edge.id),
                label_x,
                label_y,
                &lines,
                "middle",
                label_size,
                &label_color,
                Some(label_family),
                label_bold,
                label_italic,
                label_underline,
                label_link.as_deref(),
                None,
            );
        }
        if profile == DialectProfile::D2 && edge_opacity < 1.0 {
            builder.group_since(
                edge_start,
                format!("edge-group:{}", edge.id),
                Some(edge_opacity),
                false,
            );
        }
    }

    for op in d2_pending_appendix {
        builder.push(op, "draw.image");
    }

    let mut width;
    let mut height;
    if let Some(plan) = &d2_plan {
        width = plan.width;
        height = plan.height;
    } else if let Some((ew, eh)) = custom_canvas {
        width = ew;
        height = eh;
    } else if let Some((ew, eh)) = exact_canvas {
        width = ew;
        height = eh;
    } else if !has_content {
        width = 0.0;
        height = 0.0;
    } else if theme.margin > 0.0 {
        width = (max_x + ox).max(layout.graph_size.x);
        height = (max_y + oy).max(layout.graph_size.y + graph_dy + 2.0 * oy);
    } else {
        width = if layout.graph_size.x > 0.0 {
            layout.graph_size.x.max(max_x)
        } else {
            max_x
        };
        height = if layout.graph_size.y > 0.0 {
            layout.graph_size.y + graph_dy
        } else {
            max_y
        };
        height = height.max(max_y);
    }
    if has_content && exact_canvas.is_none() && theme.margin == 0.0 {
        width = width.max(1.0);
        height = height.max(1.0);
    }
    if profile == DialectProfile::D2 && has_content {
        d2_apply_edge_masks(
            &mut builder.children,
            &d2_mask_cutouts,
            view_x,
            view_y,
            width,
            height,
        );
    }
    for (position, idx) in bg_indices.iter().enumerate() {
        let inset = if root_double_border {
            if position == 0 {
                root_half_sw
            } else {
                3.0 * root_half_sw + root_offset
            }
        } else {
            root_half_sw
        };
        if let Some(Attr::Dict(geom)) = builder.children[*idx].attrs.get_mut("geometry") {
            geom.insert("x".to_string(), Attr::float(inset + view_x));
            geom.insert("y".to_string(), Attr::float(inset + view_y));
            geom.insert("width".to_string(), Attr::float(width - 2.0 * inset));
            geom.insert("height".to_string(), Attr::float(height - 2.0 * inset));
            if root_radius > 0.0 {
                geom.insert("rx".to_string(), Attr::float(root_radius));
            }
        }
    }
    if profile == DialectProfile::D2 && !bg_indices.is_empty() {
        for idx in &bg_indices {
            if let Some(op) = builder.children.get_mut(*idx)
                && op.name == "draw.shape"
                && let Some(kind) = &root_fill_pattern
            {
                let mut map = BTreeMap::new();
                map.insert("kind".to_string(), Attr::str(kind));
                op.attrs.insert("pattern".to_string(), Attr::Dict(map));
            }
        }
    }
    let canvas = Attr::dict([
        ("width", Attr::float(width)),
        ("height", Attr::float(height)),
        ("unit", Attr::str("px")),
        (
            "viewBox",
            Attr::str(match custom_view_box {
                Some((x, y, w, h)) => format!("{x} {y} {w} {h}"),
                None => format!("{view_x} {view_y} {width} {height}"),
            }),
        ),
    ]);
    let scene_id = builder.next;
    builder.next += 1;
    let mut scene_metadata = doc_metadata.unwrap_or_default();
    match profile {
        DialectProfile::PlantUml => {
            scene_metadata.insert("source_frontend".to_string(), Attr::str("plantuml"));
        }
        DialectProfile::D2 => {
            scene_metadata.insert("source_frontend".to_string(), Attr::str("d2"));
        }
        DialectProfile::Mermaid => {
            scene_metadata.insert("source_frontend".to_string(), Attr::str("mermaid"));
        }
        DialectProfile::Graphviz => {}
    }
    let mut scene = Operation::new("draw.scene")
        .with_attr("id", Attr::str("shared-scene"))
        .with_attr("canvas", canvas)
        .with_attr("metadata", Attr::Dict(scene_metadata))
        .with_region(builder.children)
        .with_result(scene_id, Type::new("draw.scene"));
    scene.span = None;
    let module = Module::new(vec![scene]);
    VerifiedModule::verify(module).map_err(|errors| draw_verify_error(&errors))
}

/// Build and render an SVG from a diagram module using a caller-chosen engine.
pub fn render_diagram_svg_with_engine(
    module: &Module,
    engine: Option<Engine>,
) -> Result<String, DiagramLoweringError> {
    let profile = profile_for_module(module);
    let Some(engine) = engine.or_else(|| layout_engine_for_module(module, profile)) else {
        return Err(DiagramLoweringError::Layout(
            "no layout engine compiled into this build".to_string(),
        ));
    };
    let verified =
        VerifiedModule::verify_ref(module).map_err(|errors| layout_input_error(&errors))?;
    render_verified_diagram_svg(&verified, engine)
}

/// Render an already verified diagram module using a caller-chosen engine
/// without repeating boundary verification.
pub fn render_verified_diagram_svg_with_engine(
    module: &VerifiedModule<'_>,
    engine: Option<Engine>,
) -> Result<String, DiagramLoweringError> {
    let profile = profile_for_module(module.as_module());
    let Some(engine) = engine.or_else(|| layout_engine_for_module(module.as_module(), profile))
    else {
        return Err(DiagramLoweringError::Layout(
            "no layout engine compiled into this build".to_string(),
        ));
    };
    render_verified_diagram_svg(module, engine)
}
