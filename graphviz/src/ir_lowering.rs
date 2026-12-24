//! Shared `diagram -> layout -> draw` lowering (T-080).
//!
//! Every text frontend parses into `diagram.*` (plus dialect feature ops),
//! then uses this single lowering: the shared layout-engine contract turns
//! the diagram module into a `LayoutResult`/`layout.*` module, and the shared
//! materializer emits a verified `draw.scene` from the semantic module plus
//! layout geometry.  Label sizes go through the shared `TextMetrics` service.

use crate::common::text_metrics::measure_label_lines;
use crate::dialect_profile::{DialectProfile, DialectTextMetrics, DialectTheme};
use crate::frontends::common::DrawBuilder;
use crate::gvc::Engine;
use crate::layout_algorithm::GraphvizAlgorithm;
use drawing_ir::layout_engine::layout_diagram_module;
use drawing_ir::path::PathSegment;
use drawing_ir::semantics::{chart_info, table_info};
use drawing_ir::text_metrics::{FontSpec, MemoizedMetrics};
use drawing_ir::{Attr, FrontendError, Module, Operation, Type, render_svg_str};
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

fn layout_input_module(module: &Module, profile: DialectProfile) -> Option<Module> {
    let (mut ops, changed) = sanitize_ops(&module.ops);
    let profile_changed = prepare_profile_ops(&mut ops, profile);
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

fn d2_font_from_style(op: &Operation) -> (&'static str, i32, bool, bool) {
    let family = match edge_style_raw(op, "font-family").or_else(|| edge_style_raw(op, "font")) {
        Some(font)
            if font.eq_ignore_ascii_case("mono") || font.contains("Source Code Pro") =>
        {
            "Source Code Pro"
        }
        _ => "Source Sans Pro",
    };
    let size = edge_style_f64(op, "font-size")
        .filter(|v| *v > 0.0)
        .map(|v| v as i32)
        .unwrap_or(16);
    let bold = edge_style_bool(op, "bold", false)
        || edge_style_bool(op, "font-weight", false);
    let italic = edge_style_bool(op, "italic", false);
    (family, size, bold, italic)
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
        "person" | "c4_person" => (10.0, 40.0),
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

fn d2_fit_shape(shape: &str, content_w: f64, content_h: f64) -> (f64, f64) {
    let (px, py) = d2_shape_padding(shape);
    let w = content_w;
    let h = content_h;
    match shape {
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
        "person" | "c4_person" => {
            let total_width_base = w + px;
            let shoulder_width =
                total_width_base * (20.2 / 68.3) / (1.0 - 2.0 * (20.2 / 68.3));
            let total_width = total_width_base + 2.0 * shoulder_width;
            let total_height = h + py;
            let (tw, th) = d2_limit_ar(total_width, total_height, 1.5);
            (tw.ceil(), th.ceil())
        }
        "cloud" => {
            let cw = w + px;
            let ch = h + py;
            let ratio = cw / ch;
            if ratio > 0.819 / 0.548 {
                ((cw / 0.819).ceil(), (ch / 0.548).ceil())
            } else if ratio < 0.549 / 0.820 {
                ((cw / 0.549).ceil(), (ch / 0.820).ceil())
            } else {
                ((cw / 0.663).ceil(), (ch / 0.663).ceil())
            }
        }
        "text" => (w.max(5.0), h.max(5.0)),
        _ => ((w + px).ceil(), (h + py).ceil()),
    }
}

fn d2_node_size(op: &Operation) -> Option<(f64, f64)> {
    let raw_shape = op
        .attrs
        .get("shape")
        .and_then(|v| match v {
            Attr::Str(s) => Some(s.as_str()),
            _ => None,
        })
        .or_else(|| {
            attr_dict(op, "geometry").and_then(|map| match map.get("shape") {
                Some(Attr::Str(s)) => Some(s.as_str()),
                _ => None,
            })
        })
        .unwrap_or("rect");
    let shape = raw_shape.trim().to_ascii_lowercase();
    if matches!(shape.as_str(), "class" | "sql_table" | "sql-table" | "table") {
        return None;
    }
    if shape == "image" {
        return Some((128.0, 128.0));
    }
    let label = attr_str_opt(op, "label").unwrap_or("");
    if label.is_empty() {
        return Some((100.0, 100.0));
    }
    let (family, size, style_bold, style_italic) = d2_font_from_style(op);
    let bold = shape != "text" || style_bold;
    let metrics = DialectProfile::D2.metrics();
    let (tw, th) = metrics.measure_d2_go(label, family, size, bold, style_italic);
    let with_label_padding = shape != "text" && !label.is_empty();
    let (pad_x, pad_y) = if shape == "code" {
        (size as f64, size as f64)
    } else if with_label_padding {
        (5.0, 5.0)
    } else {
        (0.0, 0.0)
    };
    let content_w = (tw as f64 + pad_x).max(5.0);
    let content_h = (th as f64 + pad_y).max(5.0);
    Some(d2_fit_shape(&shape, content_w, content_h))
}

fn d2_edge_label_size(op: &Operation) -> Option<(f64, f64)> {
    let label = attr_str_opt(op, "label")?;
    if label.is_empty() {
        return None;
    }
    let (family, size, style_bold, style_italic) = d2_font_from_style(op);
    let italic = match op_style(op, "italic") {
        Some(Attr::Str(v)) => v.eq_ignore_ascii_case("true"),
        Some(Attr::Bool(v)) => *v,
        _ => style_italic || edge_style_raw(op, "italic").is_none(),
    };
    let metrics = DialectProfile::D2.metrics();
    let (w, h) = metrics.measure_d2_go(label, family, size, style_bold, italic);
    Some((w as f64, h as f64))
}

fn prepare_profile_ops(ops: &mut [Operation], profile: DialectProfile) -> bool {
    let mut changed = false;
    for op in ops.iter_mut() {
        for region in op.regions.iter_mut() {
            changed |= prepare_profile_ops(&mut region.ops, profile);
        }
        if profile != DialectProfile::D2 {
            continue;
        }
        match op.name.as_str() {
            "diagram.node" => {
                if op.attrs.contains_key("size") || op.attrs.contains_key("geometry") {
                    continue;
                }
                if let Some((w, h)) = d2_node_size(op) {
                    op.attrs.insert(
                        "size".to_string(),
                        Attr::dict([("width", Attr::float(w)), ("height", Attr::float(h))]),
                    );
                    changed = true;
                }
            }
            "diagram.edge" => {
                if let Some((w, h)) = d2_edge_label_size(op) {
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

fn d2_root_rankdir(module: &Module) -> Option<RankDir> {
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

fn mermaid_root_rankdir(module: &Module) -> Option<RankDir> {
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

fn max_edge_label_size(module: &Module, profile: DialectProfile) -> (f64, f64) {
    let mut ops = Vec::new();
    collect_ops(&module.ops, &mut ops);
    let mut max_w = 0.0f64;
    let mut max_h = 0.0f64;
    for op in ops {
        if op.name != "diagram.edge" {
            continue;
        }
        let size = match profile {
            DialectProfile::D2 => d2_edge_label_size(op),
            _ => None,
        };
        if let Some((w, h)) = size {
            max_w = max_w.max(w);
            max_h = max_h.max(h);
        }
    }
    (max_w, max_h)
}

fn profile_layout_options(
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

/// Run the shared `diagram -> layout -> draw` lowering.
pub fn lower_diagram_module(
    module: &Module,
    engine: Engine,
    options: &LayoutEngineOptions,
) -> Result<LoweredDiagram, DiagramLoweringError> {
    lower_diagram_module_with_profile(module, engine, options, profile_for_module(module))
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
    let layout_module_source = layout_input.as_ref().unwrap_or(module);
    let output = layout_diagram_module(&driver, layout_module_source, &options, None)
        .map_err(|err| DiagramLoweringError::Layout(err.to_string()))?;
    let draw_module = materialize_diagram_draw_with_profile(module, &output.result, profile)?;
    Ok(LoweredDiagram {
        layout: output.result,
        layout_module: output.layout_module,
        draw_module,
    })
}

/// Lower and render a verified diagram module to SVG through the shared
/// DrawIR renderer.
pub fn render_diagram_svg(module: &Module, engine: Engine) -> Result<String, DiagramLoweringError> {
    let lowered = lower_diagram_module(module, engine, &LayoutEngineOptions::default())?;
    render_svg_str(&lowered.draw_module)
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

fn edge_style_raw<'a>(
    op: &'a Operation,
    key: &str,
) -> Option<std::borrow::Cow<'a, str>> {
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
            return Some(std::borrow::Cow::Borrowed(
                v.trim().trim_matches('"'),
            ));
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

struct ContentLayout {
    width: f64,
    height: f64,
    exact_canvas: Option<(f64, f64)>,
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
    if let Some((w, h)) = plantuml_title_profile(ops, profile, builder) {
        return Some(ContentLayout {
            width: w,
            height: h,
            exact_canvas: Some((w, h)),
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

fn theme_stroke_extra(theme: &DialectTheme, cap: bool, join: bool) -> Vec<(&'static str, &'static str)> {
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

fn d2_box_intersections(
    bbox: (f64, f64, f64, f64),
    start: Point,
    end: Point,
) -> Vec<Point> {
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
        path.push(Point::new(points[0].x + v0.0 * 0.8, points[0].y + v0.1 * 0.8));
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
    let src_adj = d2_arrow_adjustment(
        route[1],
        route[0],
        src_arrow,
        edge_stroke,
        src_shape_stroke,
    );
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
                vec![curve[i].x, curve[i].y, curve[i + 1].x, curve[i + 1].y, cx, cy],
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
) -> Attr {
    let stroke_width = edge_stroke;
    let (width, height) = arrowhead.dimensions(stroke_width);
    let bg = "#FFFFFF";
    let sw = d2_sw_attr(stroke_width);
    let body = match arrowhead {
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
pub fn materialize_diagram_draw_with_profile(
    module: &Module,
    layout: &LayoutResult,
    profile: DialectProfile,
) -> Result<Module, DiagramLoweringError> {
    drawing_ir::verify_at_boundary(module).map_err(|errors| {
        DiagramLoweringError::Draw(
            errors
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; "),
        )
    })?;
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
    let theme = profile.theme();
    let metrics = MemoizedMetrics::new(profile.metrics());
    let font = FontSpec::new(theme.font_family, theme.font_size, theme.text_bold, false)
        .map_err(|err| DiagramLoweringError::Draw(err.to_string()))?;
    let mut builder = DrawBuilder::new(0);
    let mut max_x = 0.0f64;
    let mut max_y = 0.0f64;
    let mut background_fill = theme.background.to_string();
    let mut background_stroke = "none".to_string();
    let mut root_stroke_width = 0.0f64;
    let mut root_stroke_dash: Option<f64> = None;
    let mut root_radius = 0.0f64;
    let mut root_double_border = false;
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
    let ox = theme.margin + root_shift;
    let oy = theme.margin + root_shift;
    let flip_height = layout.graph_size.y;
    let flip = flip_height > 0.0;
    let flip_y = |y: f64| if flip { flip_height - y } else { y };

    let has_graph = !layout.nodes.is_empty()
        || !layout.clusters.is_empty()
        || !layout.edges.is_empty();
    let has_non_graph = ops.iter().any(|op| {
        matches!(
            op.name.as_str(),
            "diagram.table"
                | "diagram.chart"
                | "diagram.text"
                | "plantuml.extension"
                | "plantuml.metadata"
        )
    });
    let has_content = has_graph || has_non_graph;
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
    let exact_canvas = content.as_ref().and_then(|layout| layout.exact_canvas);
    if let Some(layout) = &content {
        max_x = max_x.max(layout.width);
        max_y = max_y.max(layout.height);
    }
    let graph_dy = content
        .as_ref()
        .map(|layout| layout.height + 8.0)
        .unwrap_or(0.0);

    for cluster in &layout.clusters {
        let op = cluster_ops.get(&cluster.id).copied();
        let label = op.and_then(|op| attr_str_opt(op, "label"));
        let x = cluster.x + ox;
        let y = flip_y(cluster.y + cluster.height) + graph_dy + oy;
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
            cluster.width.max(1.0),
            cluster.height.max(1.0),
            fill,
            stroke,
            theme.stroke_width,
            &stroke_extra,
        );
        max_x = max_x.max(x + cluster.width);
        max_y = max_y.max(y + cluster.height);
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

    let mut node_boxes: BTreeMap<String, (f64, f64, f64, f64)> = BTreeMap::new();
    let mut node_stroke_widths: BTreeMap<String, f64> = BTreeMap::new();
    for node in &layout.nodes {
        let op = node_ops.get(&node.id).copied();
        let lines = op.map(label_lines).unwrap_or_default();
        let geom = op.and_then(|op| attr_dict(op, "geometry"));
        let raw_shape = op
            .and_then(|op| attr_str_opt(op, "shape"))
            .or_else(|| {
                geom.as_ref().and_then(|map| match map.get("shape") {
                    Some(Attr::Str(s)) => Some(s.as_str()),
                    _ => None,
                })
            })
            .unwrap_or("rect");
        let style_font_size = op.and_then(|op| style_f64(op, "font-size"));
        let font_size = style_font_size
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
        let font_family = style_family.unwrap_or(theme.font_family);
        let text_bold = op.map_or(theme.text_bold, |op| style_bold(op, theme.text_bold));
        let text_italic = op.is_some_and(|op| {
            matches!(op_style(op, "italic"), Some(Attr::Str(v)) if v.eq_ignore_ascii_case("true"))
        });
        let text_color = op.and_then(|op| {
            style_color_cow(op, "font-color").or_else(|| style_color_cow(op, "color"))
        });
        let text_color = text_color.as_deref().unwrap_or(theme.text_color);
        let text_font = FontSpec::new(font_family, font_size, text_bold, false)
            .map_err(|err| DiagramLoweringError::Draw(err.to_string()))?;

        if raw_shape.eq_ignore_ascii_case("text") {
            let (center_x, center_y) = if let Some(map) = geom.as_ref() {
                (
                    geom_f64(map, "x").unwrap_or(node.x) + ox,
                    geom_f64(map, "y").unwrap_or(node.y) + oy,
                )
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
                let _ = builder.text_styled_italic(
                    format!("node-label:{}", node.id),
                    center_x,
                    center_y - extent.height / 2.0 + extent.ascent,
                    &lines,
                    "middle",
                    font_size,
                    text_color,
                    Some(font_family),
                    text_bold,
                    text_italic,
                );
            }
            max_x = max_x.max(center_x + width / 2.0);
            max_y = max_y.max(center_y + height / 2.0);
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
        let shape = profile.node_shape(raw_shape);
        let fill = op.and_then(|op| style_color_cow(op, "fill"));
        let fill = fill.as_deref().unwrap_or(theme.fill);
        let stroke = op.and_then(|op| style_color_cow(op, "stroke"));
        let stroke = stroke.as_deref().unwrap_or(theme.stroke);
        let stroke_width = op
            .and_then(|op| style_f64(op, "stroke-width"))
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(theme.stroke_width);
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
            .unwrap_or(0.0);
        let has_custom_geometry = geom
            .as_ref()
            .is_some_and(|map| map.contains_key("points") || map.contains_key("d"))
            && matches!(shape, "polygon" | "polyline" | "line" | "path");
        if has_custom_geometry {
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
                fill,
                stroke,
                stroke_width,
                shape,
                &stroke_extra,
            );
        } else if radius > 0.0 && matches!(shape, "rect" | "roundrect" | "rounded" | "roundedrect") {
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
                fill,
                stroke,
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
                fill,
                stroke,
                stroke_width,
                &stroke_extra,
            );
        }
        max_x = max_x.max(x + width);
        max_y = max_y.max(y + height);
        if !lines.is_empty() {
            let tx = x + width / 2.0;
            let ty = y + (height - extent.height) / 2.0 + extent.ascent;
            let _ = builder.text_styled_italic(
                format!("node-label:{}", node.id),
                tx,
                ty,
                &lines,
                "middle",
                font_size,
                text_color,
                Some(font_family),
                text_bold,
                text_italic,
            );
        }
    }

    let value_ids = drawing_ir::semantics::value_id_map(module);
    let mut d2_mask_cutouts: Vec<(usize, Vec<(f64, f64, f64, f64)>)> = Vec::new();
    let mut last_d2_path_index: Option<usize> = None;
    for edge in &layout.edges {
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
        if points.len() < 2
            && let Some((from, to)) = endpoints.as_ref()
            && let (Some(&(fx, fy, fw, fh)), Some(&(tx, ty, tw, th))) =
                (node_boxes.get(from), node_boxes.get(to))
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
        let stroke = stroke.as_deref().unwrap_or(theme.edge_color);
        let edge_stroke_width = op
            .and_then(|op| edge_style_f64(op, "stroke-width"))
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(theme.edge_width);
        let edge_extra = theme_stroke_extra(&theme, true, true);
        let mut d2_label_midpoint: Option<Point> = None;
        if profile == DialectProfile::D2 {
            let d2_edge = op.and_then(|op| attr_dict(op, "d2_edge"));
            let arrow = d2_edge
                .and_then(|map| attr_str_opt_from(map, "arrow"))
                .unwrap_or("->");
            let edge_props = d2_edge.and_then(|map| attr_dict_from(map, "props"));
            let arrowhead_from = |key: &str, filled_key: &str| -> Option<D2Arrowhead> {
                let props = edge_props?;
                let shape = attr_str_opt_from(props, key)?;
                let filled = attr_str_opt_from(props, filled_key)
                    .map(|v| v.eq_ignore_ascii_case("true"));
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
                .and_then(|(from, _)| node_stroke_widths.get(from).copied())
                .unwrap_or(theme.stroke_width);
            let dst_shape_stroke = endpoints
                .as_ref()
                .and_then(|(_, to)| node_stroke_widths.get(to).copied())
                .unwrap_or(theme.stroke_width);
            let src_box = endpoints
                .as_ref()
                .and_then(|(from, _)| node_boxes.get(from).copied());
            let dst_box = endpoints
                .as_ref()
                .and_then(|(_, to)| node_boxes.get(to).copied());
            if points.len() >= 4 && (points.len() - 1) % 3 == 0 {
                points = points.into_iter().step_by(3).collect();
            }
            let route = match (src_box, dst_box) {
                (Some(src_box), Some(dst_box)) => d2_postprocess_route(
                    &points,
                    src_box,
                    dst_box,
                    endpoints
                        .as_ref()
                        .is_some_and(|(from, to)| from == to),
                ),
                _ => d2_simplify_route(&points),
            };
            d2_label_midpoint = d2_route_midpoint(&route);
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
                    d2_marker_attr(false, src_arrowhead, stroke, edge_stroke_width),
                );
            }
            if !dst_arrowhead.is_none() {
                marker_map.insert(
                    "end".to_string(),
                    d2_marker_attr(true, dst_arrowhead, stroke, edge_stroke_width),
                );
            }
            let markers = (!marker_map.is_empty()).then_some(Attr::Dict(marker_map));
            builder.path_styled_marked(
                format!("edge-path:{}", edge.id),
                &segments,
                stroke,
                edge_stroke_width,
                &edge_extra,
                markers,
            );
            let path_index = builder.children.len() - 1;
            d2_mask_cutouts.push((path_index, Vec::new()));
            last_d2_path_index = Some(path_index);
        } else {
            builder.path_styled(
                format!("edge-path:{}", edge.id),
                &line_segments(&points),
                stroke,
                edge_stroke_width,
                &edge_extra,
            );
        }
        if let Some(op) = op
            && let Some(label) = attr_str_opt(op, "label").filter(|l| !l.is_empty())
        {
            let lines: Vec<String> = label.split('\n').map(str::to_string).collect();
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
            let label_font = FontSpec::new(label_family, label_size, label_bold, false)
                .map_err(|err| DiagramLoweringError::Draw(err.to_string()))?;
            let extent = measure_label_lines(&metrics, &label_font, &lines);
            let d2_label_dims = if profile == DialectProfile::D2 {
                d2_edge_label_size(op)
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
                edge
                    .label_pos
                    .map(|p| Point::new(p.x + ox, flip_y(p.y) + graph_dy + oy))
                    .unwrap_or_else(|| {
                        let first = points[0];
                        let last = points[points.len() - 1];
                        Point::new((first.x + last.x) / 2.0, (first.y + last.y) / 2.0)
                    })
            };
            let label_color = style_color_cow(op, "font-color")
                .map(|c| c.into_owned())
                .unwrap_or_else(|| theme.edge_label_color.to_string());
            let (label_x, label_y) = if let Some((label_w, label_h)) = d2_label_dims {
                let tl_x = (midpoint.x - label_w / 2.0).round();
                let tl_y = (midpoint.y - label_h / 2.0).round();
                max_x = max_x.max(tl_x + label_w - ox);
                max_y = max_y.max(tl_y + label_h - oy);
                if let Some(path_index) = last_d2_path_index
                    && let Some((_, rects)) = d2_mask_cutouts.iter_mut().find(|(idx, _)| *idx == path_index)
                {
                    rects.push((tl_x - 2.0, tl_y, label_w + 4.0, label_h));
                }
                (tl_x + label_w / 2.0, tl_y + label_size as f64)
            } else {
                (
                    midpoint.x,
                    midpoint.y - extent.height / 2.0 + extent.ascent,
                )
            };
            let _ = builder.text_styled_italic(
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
            );
        }
    }

    let mut width;
    let mut height;
    if let Some((ew, eh)) = exact_canvas {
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
        for (index, op) in builder.children.iter_mut().enumerate() {
            let is_edge_path = matches!(
                op.attrs.get("id"),
                Some(Attr::Str(id)) if id.starts_with("edge-path:")
            );
            if is_edge_path && op.name == "draw.path" && !op.attrs.contains_key("mask") {
                let rects = d2_mask_cutouts
                    .iter()
                    .find(|(idx, _)| *idx == index)
                    .map(|(_, rects)| {
                        rects
                            .iter()
                            .map(|(x, y, w, h)| {
                                Attr::dict([
                                    ("x", Attr::float(*x)),
                                    ("y", Attr::float(*y)),
                                    ("width", Attr::float(*w)),
                                    ("height", Attr::float(*h)),
                                ])
                            })
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                op.attrs.insert(
                    "mask".to_string(),
                    Attr::dict([
                        ("x", Attr::float(0.0)),
                        ("y", Attr::float(0.0)),
                        ("width", Attr::float(width)),
                        ("height", Attr::float(height)),
                        ("rects", Attr::Array(rects)),
                    ]),
                );
            }
        }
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
            geom.insert("x".to_string(), Attr::float(inset));
            geom.insert("y".to_string(), Attr::float(inset));
            geom.insert("width".to_string(), Attr::float(width - 2.0 * inset));
            geom.insert("height".to_string(), Attr::float(height - 2.0 * inset));
            if root_radius > 0.0 {
                geom.insert("rx".to_string(), Attr::float(root_radius));
            }
        }
    }
    let canvas = Attr::dict([
        ("width", Attr::float(width)),
        ("height", Attr::float(height)),
        ("unit", Attr::str("px")),
        ("viewBox", Attr::str(format!("0 0 {width} {height}"))),
    ]);
    let scene_id = builder.next;
    builder.next += 1;
    let mut scene = Operation::new("draw.scene")
        .with_attr("id", Attr::str("shared-scene"))
        .with_attr("canvas", canvas)
        .with_attr("metadata", Attr::Dict(doc_metadata.unwrap_or_default()))
        .with_region(builder.children)
        .with_result(scene_id, Type::new("draw.scene"));
    scene.span = None;
    let module = Module::new(vec![scene]);
    drawing_ir::verify_at_boundary(&module).map_err(|errors| {
        DiagramLoweringError::Draw(
            errors
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; "),
        )
    })?;
    Ok(module)
}

/// Build and render an SVG from a diagram module using a caller-chosen engine.
pub fn render_diagram_svg_with_engine(
    module: &Module,
    engine: Option<Engine>,
) -> Result<String, DiagramLoweringError> {
    let profile = profile_for_module(module);
    let Some(engine) = engine.or_else(|| layout_engine_for(profile)) else {
        return Err(DiagramLoweringError::Layout(
            "no layout engine compiled into this build".to_string(),
        ));
    };
    render_diagram_svg(module, engine)
}
