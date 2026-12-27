//! Shared `diagram -> layout -> draw` lowering (T-080).
//!
//! Every text frontend parses into `diagram.*` (plus dialect feature ops),
//! then uses this single lowering: the shared layout-engine contract turns
//! the diagram module into a `LayoutResult`/`layout.*` module, and the shared
//! materializer emits a verified `draw.scene` from the semantic module plus
//! layout geometry.  Label sizes go through the shared `TextMetrics` service.

use crate::dialect::d2::render::*;
use crate::dialect::emit::{
    attr_dict, attr_str_opt, attr_str_opt_from, collect_ops,
    materialize_diagram_draw_verified_with_profile_and_flip,
};
pub use crate::dialect::emit::{
    materialize_diagram_draw, materialize_diagram_draw_verified,
    materialize_diagram_draw_verified_with_profile, materialize_diagram_draw_with_profile,
};
#[cfg(any(
    feature = "text-d2",
    feature = "text-mermaid",
    feature = "text-plantuml"
))]
use crate::dialect::scene::DialectLayout;
use crate::dialect_profile::DialectProfile;
use crate::gvc::Engine;
use crate::layout_algorithm::GraphvizAlgorithm;
use drawing_ir::layout_engine::{layout_diagram_module, layout_diagram_module_verified};
use drawing_ir::{Attr, FrontendError, Module, Operation, VerifiedModule};
use drawing_ir::{LayoutEngineOptions, LayoutResult, RankDir};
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

pub(crate) fn draw_verify_error(errors: &[drawing_ir::VerifyError]) -> DiagramLoweringError {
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
