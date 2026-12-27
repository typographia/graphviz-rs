//! Shared `diagram -> layout -> draw` lowering (T-080).
//!
//! Every text frontend parses into `diagram.*` (plus dialect feature ops),
//! then uses this single lowering: the shared layout-engine contract turns
//! the diagram module into a `LayoutResult`/`layout.*` module, and the shared
//! materializer emits a verified `draw.scene` from the semantic module plus
//! layout geometry.  Label sizes go through the shared `TextMetrics` service.

use crate::common::text_metrics::measure_label_lines;
use crate::dialect::d2::render::*;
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

pub(crate) fn ensure_dict_entry(op: &mut Operation, attr: &str, key: &str, value: Attr) -> bool {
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

pub(crate) fn collect_ops<'a>(ops: &'a [Operation], out: &mut Vec<&'a Operation>) {
    for op in ops {
        out.push(op);
        for region in &op.regions {
            collect_ops(&region.ops, out);
        }
    }
}

pub(crate) fn attr_str_opt<'a>(op: &'a Operation, key: &str) -> Option<&'a str> {
    match op.attrs.get(key) {
        Some(Attr::Str(value)) => Some(value.as_str()),
        _ => None,
    }
}

pub(crate) fn op_style<'a>(op: &'a Operation, key: &str) -> Option<&'a Attr> {
    let Attr::Dict(style) = op.attrs.get("style")? else {
        return None;
    };
    style.get(key)
}

pub(crate) fn style_color_cow<'a>(
    op: &'a Operation,
    key: &str,
) -> Option<std::borrow::Cow<'a, str>> {
    op_style(op, key).and_then(|value| match value {
        Attr::Str(text) if !text.is_empty() => Some(std::borrow::Cow::Borrowed(text.as_str())),
        Attr::Float(n) if n.is_finite() => Some(std::borrow::Cow::Owned(format_f64(*n))),
        Attr::Int(n) => Some(std::borrow::Cow::Owned(n.to_string())),
        _ => None,
    })
}

pub(crate) fn style_f64(op: &Operation, key: &str) -> Option<f64> {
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

pub(crate) fn style_str<'a>(op: &'a Operation, key: &str) -> Option<&'a str> {
    match op_style(op, key)? {
        Attr::Str(text) => Some(text.as_str()),
        _ => None,
    }
}

pub(crate) fn edge_style_raw<'a>(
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
            return Some(std::borrow::Cow::Borrowed(v.trim().trim_matches('"')));
        }
    }
    None
}

pub(crate) fn edge_style_f64(op: &Operation, key: &str) -> Option<f64> {
    edge_style_raw(op, key)
        .and_then(|v| v.trim().trim_end_matches("px").trim().parse::<f64>().ok())
        .filter(|n| n.is_finite())
}

pub(crate) fn edge_style_bool(op: &Operation, key: &str, default: bool) -> bool {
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

pub(crate) fn style_bold(op: &Operation, default: bool) -> bool {
    match op_style(op, "font-weight") {
        Some(Attr::Str(v)) => matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "bold" | "700" | "800" | "900"
        ),
        Some(Attr::Int(v)) => *v >= 600,
        _ => default,
    }
}

pub(crate) fn format_f64(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

pub(crate) fn attr_dict<'a>(op: &'a Operation, key: &str) -> Option<&'a BTreeMap<String, Attr>> {
    match op.attrs.get(key) {
        Some(Attr::Dict(map)) => Some(map),
        _ => None,
    }
}

pub(crate) fn attr_dict_from<'a>(
    map: &'a BTreeMap<String, Attr>,
    key: &str,
) -> Option<&'a BTreeMap<String, Attr>> {
    match map.get(key) {
        Some(Attr::Dict(inner)) => Some(inner),
        _ => None,
    }
}

pub(crate) fn geom_f64(geom: &BTreeMap<String, Attr>, key: &str) -> Option<f64> {
    match geom.get(key) {
        Some(Attr::Float(n)) if n.is_finite() => Some(*n),
        Some(Attr::Int(n)) => Some(*n as f64),
        _ => None,
    }
}

pub(crate) fn label_lines(op: &Operation) -> Vec<String> {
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

pub(crate) fn line_segments(points: &[Point]) -> Vec<PathSegment> {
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

pub(crate) fn content_frame(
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
pub(crate) fn materialize_table(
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

pub(crate) fn attr_str_opt_from<'a>(map: &'a BTreeMap<String, Attr>, key: &str) -> Option<&'a str> {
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
    #[cfg(feature = "text-plantuml")]
    if profile == DialectProfile::PlantUml
        && let Some((w, h)) =
            crate::dialect::plantuml::profile::materialize_unsupported_release_profile(
                ops, profile, metrics, builder,
            )
    {
        return Some(ContentLayout {
            width: w,
            height: h,
            exact_canvas: Some((w, h)),
            view_box: None,
            suppress_background: false,
        });
    }
    #[cfg(feature = "text-plantuml")]
    if profile == DialectProfile::PlantUml
        && let Some((w, h)) =
            crate::dialect::plantuml::profile::materialize_title_profile(ops, profile, builder)
    {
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
                #[cfg(feature = "text-plantuml")]
                if profile == DialectProfile::PlantUml
                    && let Some((w, h)) =
                        crate::dialect::plantuml::profile::materialize_text_profile(
                            op, profile, builder,
                        )
                {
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
pub(crate) fn emit_explicit_shape(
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

pub(crate) fn theme_stroke_extra(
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
