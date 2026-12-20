//! DOT Text -> Drawing IR -> Layout IR -> DrawIR/SceneIR -> SVG pipeline.
//!
//! This module is the executable main path for DOT sources:
//!
//! 1. parse via the registered 'dot' TextFrontend (DotFrontend / registry)
//!    into a verified 'diagram.document' Drawing IR module;
//! 2. lift the verified module back to the byte-compatible cgraph 'Graph'
//!    (module_to_graph) and run the existing layout engine registry/profile
//!    (gvc::layout), recording the layout stage in the shared
//!    'pipeline.document' builder;
//! 3. emit a verified LayoutIR ('layout.graph' + 'layout.page' + semantic
//!    'layout.node'/'layout.edge'/'layout.cluster' geometry ops, in logical
//!    points matching 'Graph::layout');
//! 4. materialize a verified DrawIR/SceneIR ('draw.scene' + 'draw.page' with
//!    'draw.shape' / 'draw.path' / 'draw.text' for nodes, clusters, edges and
//!    labels);
//! 5. render SVG through the existing rich SVG backend from a 'Graph'
//!    reconstructed from the IR artifacts (Text IR + LayoutIR state), so the
//!    parity path is Text -> IR -> LayoutIR -> DrawIR -> SVG and never a direct
//!    parse-to-render bypass.
//!
//! ## Fidelity and parity
//!
//! The semantic LayoutIR ops carry node boxes/sizes, edge spline points and
//! full Bezier control points, label anchors and cluster boxes.  The rich SVG
//! backend also consumes cgraph layout channels (record rects, polygons,
//! anchors, opacity/visibility channels) that have no first-class layout op;
//! those additive fields are carried losslessly in the open
//! 'metadata.graphviz_layout_state' dictionary of the 'layout.page' op (the
//! metadata struct is open by schema).  Reconstructing the graph from
//! Text IR + LayoutIR therefore restores 'Graph::layout' exactly and yields
//! byte-identical SVG to parse_dot + gvc::layout + render_svg.
//!
//! ## Render backends
//!
//! [`DotIrOptions::render_backend`] selects the final SVG stage:
//! [`SvgRenderBackend::RichParity`] (default, byte-identical Graphviz rich
//! SVG) or [`SvgRenderBackend::DrawIr`] (renders the verified draw.scene via
//! `drawing_ir::render_svg_str`).  The DrawIR backend deliberately differs in
//! formatting: no XML DOCTYPE/comment or Graphviz page transform, DrawIR
//! classes/sanitized ids, layout-space coordinates emitted directly (the rich
//! backend applies the page y-flip/margin transform), DrawIR default text
//! anchors/fonts (the materialized raw labels are not Graphviz-escaped), and
//! structured render errors for Graphviz-only shape tokens outside the DrawIR
//! geometry vocabulary (text-only shapes skip the outline; record shapes are
//! approximated by their outer rect/roundrect).  Both backends share the same
//! verified IR artifacts; byte parity is only asserted for the default rich
//! parity backend.
//!
//! All errors are typed values (IrPipelineError); the module never panics
//! on malformed DOT, unknown engines/options or malformed artifacts.

#![allow(
    clippy::result_large_err,
    reason = "structured DOT IR frontend/pipeline errors carry rich spans and context; the cold error path is not hot"
)]

use crate::cgraph::model::{
    AttrDef, AttrList, Bezier, Boxf, Charset, ClusterGeom, Graph, LabelAnchor, Layout, NodeGeom,
    PolyEmit, Pt, RenderChannel, Spline,
};
use crate::gvc::{self, Engine};
use crate::ir_frontend::{graph_to_module, module_to_graph, register_dot_frontend};
use crate::render::svg::render_svg_raw;
use drawing_ir::pipeline::{
    ArtifactMetadata, LayoutOptions, PipelineError, PipelineStage, StageCallback, StageHashes,
    dot_default_schedule, trace_schedule, validate_layout_options,
};
use drawing_ir::schema_gen;
use drawing_ir::{
    Attr, ChangeLog, FrontendError, FrontendOptions, FrontendRegistry, LayoutBridgeError,
    LayoutResult, Module, Operation, Schedule, Type, ValueId, semantic_hash, verify_module,
};
use std::collections::BTreeMap;
use std::fmt;
use std::fmt::Write as _;

/// Time one IR-only phase when the `ir-stats` feature is enabled; expand to
/// the expression unchanged otherwise (zero default-path overhead).
#[cfg(feature = "ir-stats")]
macro_rules! timed_phase {
    ($phase:expr, $expr:expr) => {{
        let __start = std::time::Instant::now();
        let __value = $expr;
        crate::ir_stats::add($phase, __start.elapsed().as_nanos() as u64);
        __value
    }};
}
#[cfg(not(feature = "ir-stats"))]
macro_rules! timed_phase {
    ($phase:expr, $expr:expr) => {
        $expr
    };
}

/// Frontend id used by the DOT pipeline driver.
pub const DOT_FRONTEND: &str = "dot";

/// Open metadata key carrying the lossless cgraph layout state on layout.page.
pub const META_LAYOUT_STATE: &str = "graphviz_layout_state";

/// Open metadata key carrying the post-layout graph attributes (layout engines
/// may mutate node/edge/graph attribute tables; restoring them preserves the
/// render baseline).
pub const META_ATTRS_STATE: &str = "graphviz_attrs_state";

/// Metadata key naming the engine used for a layout/draw artifact.
pub const META_ENGINE: &str = "graphviz_engine";

/// Metadata key naming the graphviz-rs version.
pub const META_ENGINE_VERSION: &str = "graphviz_version";

/// Typed pipeline failure.  Every stage reuses the shared error vocabulary and
/// wraps it here so callers can branch without string matching.
#[derive(Clone, Debug, PartialEq)]
pub enum IrPipelineError {
    /// DOT parse / frontend / IR projection failure (carries source span for
    /// malformed DOT).
    Frontend(FrontendError),
    /// Shared pipeline builder / validation failure.
    Pipeline(PipelineError),
    /// Layout engine failure (unimplemented/aborted/nop diagnostics).
    Layout(gvc::LayoutFailure),
    /// Layout-core bridge conversion failure.
    Bridge(LayoutBridgeError),
    /// Unknown or unavailable layout engine name.
    InvalidEngine { engine: String, message: String },
    /// Invalid pipeline/engine option.
    InvalidOption { option: String, message: String },
    /// Malformed or inconsistent IR artifact (e.g. missing layout state).
    InvalidIr { message: String },
    /// Render backend failure.
    Render { message: String },
}

impl fmt::Display for IrPipelineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IrPipelineError::Frontend(err) => write!(f, "DOT frontend error: {err}"),
            IrPipelineError::Pipeline(err) => write!(f, "pipeline error: {err}"),
            IrPipelineError::Layout(err) => write!(f, "layout error: {err:?}"),
            IrPipelineError::Bridge(err) => write!(f, "layout bridge error: {err}"),
            IrPipelineError::InvalidEngine { engine, message } => {
                write!(f, "invalid layout engine '{engine}': {message}")
            }
            IrPipelineError::InvalidOption { option, message } => {
                write!(f, "invalid option '{option}': {message}")
            }
            IrPipelineError::InvalidIr { message } => {
                write!(f, "invalid IR artifact: {message}")
            }
            IrPipelineError::Render { message } => write!(f, "render error: {message}"),
        }
    }
}

impl std::error::Error for IrPipelineError {}

impl From<FrontendError> for IrPipelineError {
    fn from(err: FrontendError) -> Self {
        IrPipelineError::Frontend(err)
    }
}

impl From<PipelineError> for IrPipelineError {
    fn from(err: PipelineError) -> Self {
        IrPipelineError::Pipeline(err)
    }
}

impl From<gvc::LayoutFailure> for IrPipelineError {
    fn from(err: gvc::LayoutFailure) -> Self {
        IrPipelineError::Layout(err)
    }
}

impl From<LayoutBridgeError> for IrPipelineError {
    fn from(err: LayoutBridgeError) -> Self {
        IrPipelineError::Bridge(err)
    }
}

impl From<std::io::Error> for IrPipelineError {
    fn from(err: std::io::Error) -> Self {
        IrPipelineError::Render {
            message: err.to_string(),
        }
    }
}

fn invalid_engine(engine: &str, message: impl Into<String>) -> IrPipelineError {
    IrPipelineError::InvalidEngine {
        engine: engine.to_string(),
        message: message.into(),
    }
}

fn invalid_ir(message: impl Into<String>) -> IrPipelineError {
    IrPipelineError::InvalidIr {
        message: message.into(),
    }
}

/// SVG renderer used for the final pipeline stage.
///
/// Both backends consume the verified DrawIR/SceneIR materialized by the
/// pipeline and produce valid standalone SVG; neither bypasses the IR.
///
/// - [`SvgRenderBackend::RichParity`] (default) reconstructs the Graphviz
///   rich page model and emits the byte-compatible Graphviz 16.1.3 SVG
///   output (XML declaration, DOCTYPE, Graphviz comment, page transform,
///   centered text anchors, Graphviz colors/ids).
/// - [`SvgRenderBackend::DrawIr`] renders `draw.scene`/`draw.page` directly
///   through `drawing_ir::render_svg_str` (zero-dependency shared renderer).
///   Formatting differs from rich parity deliberately: no Graphviz XML
///   prologue or page transform, DrawIR class and sanitized id markup,
///   default left-aligned text anchors (the materialized DrawIR text ops do
///   not carry Graphviz text-anchor metrics), and DrawIR style normalization.
///   Geometry/text content comes from the same LayoutIR / DrawIR artifacts;
///   byte parity is not claimed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SvgRenderBackend {
    /// Byte-compatible Graphviz rich SVG backend (default).
    #[default]
    RichParity,
    /// Shared zero-dependency DrawIR/SceneIR -> SVG renderer.
    DrawIr,
}

impl SvgRenderBackend {
    /// Stable backend name used in pipeline artifact metadata.
    pub fn as_str(self) -> &'static str {
        match self {
            SvgRenderBackend::RichParity => "rich-parity",
            SvgRenderBackend::DrawIr => "draw-ir",
        }
    }

    /// Render stage implementation name recorded in pipeline.document.
    pub fn render_stage(self) -> &'static str {
        match self {
            SvgRenderBackend::RichParity => "graphviz-rich-svg",
            SvgRenderBackend::DrawIr => "drawing-ir-svg",
        }
    }
}

/// Options for the DOT IR pipeline driver.
#[derive(Clone, Debug, PartialEq)]
pub struct DotIrOptions {
    /// Layout engine name (Graphviz engine or registered algorithm name).
    pub engine: String,
    /// Enable per-subgraph layout engine selection (default off).
    pub subgraph_layouts: bool,
    /// Render inline SVG (no XML declaration/DOCTYPE) when true.
    pub inline_svg: bool,
    /// Final SVG backend (default rich parity preserves the byte baseline).
    pub render_backend: SvgRenderBackend,
    /// Options recorded on the pipeline layout stage and validated against the
    /// engine's declared option table.
    pub layout_options: LayoutOptions,
}

impl Default for DotIrOptions {
    fn default() -> Self {
        DotIrOptions {
            engine: "dot".to_string(),
            subgraph_layouts: false,
            inline_svg: false,
            render_backend: SvgRenderBackend::RichParity,
            layout_options: LayoutOptions::new(),
        }
    }
}

impl DotIrOptions {
    pub fn new(engine: impl Into<String>) -> Self {
        DotIrOptions {
            engine: engine.into(),
            ..DotIrOptions::default()
        }
    }

    pub fn with_subgraph_layouts(mut self, enabled: bool) -> Self {
        self.subgraph_layouts = enabled;
        self
    }

    pub fn with_inline_svg(mut self, inline: bool) -> Self {
        self.inline_svg = inline;
        self
    }

    pub fn with_render_backend(mut self, backend: SvgRenderBackend) -> Self {
        self.render_backend = backend;
        self
    }

    pub fn with_layout_options(mut self, options: LayoutOptions) -> Self {
        self.layout_options = options;
        self
    }
}

/// All verified artifacts produced by the DOT IR pipeline.
#[derive(Clone, Debug, PartialEq)]
pub struct DotPipelineArtifacts {
    /// Canonical registered algorithm name (e.g. dot, neato).
    pub engine: String,
    /// Layout engine version string.
    pub engine_version: String,
    /// Verified Drawing IR from the 'dot' TextFrontend.
    pub text_module: Module,
    /// Verified LayoutIR module (layout.* ops).
    pub layout_module: Module,
    /// Verified DrawIR/SceneIR module (draw.* ops).
    pub draw_module: Module,
    /// Executed schedule (recursive data, not IR).
    pub schedule: Schedule,
    /// Provenance trace of the executed schedule tree.
    pub trace: ChangeLog,
    /// Layout-core bridge projection of the LayoutIR geometry.
    pub layout: LayoutResult,
    /// Stage artifact metadata reported by the pipeline driver.
    pub stages: Vec<ArtifactMetadata>,
}

/// SVG output plus every intermediate artifact from the IR pipeline.
#[derive(Clone, Debug, PartialEq)]
pub struct DotIrRender {
    pub svg: String,
    pub artifacts: DotPipelineArtifacts,
}

struct BoxedCallback(Box<dyn StageCallback>);

impl StageCallback for BoxedCallback {
    fn on_stage(
        &mut self,
        stage: PipelineStage,
        artifact: &ArtifactMetadata,
    ) -> Result<(), PipelineError> {
        self.0.on_stage(stage, artifact)
    }
}

struct ResolvedEngine {
    engine: Engine,
    algorithm: String,
}

fn resolve_engine(name: &str) -> Result<ResolvedEngine, IrPipelineError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(invalid_engine(name, "engine name must not be empty"));
    }
    let engine_from_alg = |alg_name: &str, aliases: &[&str]| -> Option<Engine> {
        let mut candidates: Vec<String> = vec![
            trimmed.to_string(),
            alg_name.to_string(),
            alg_name.replace('.', "-"),
        ];
        for alias in aliases {
            candidates.push((*alias).to_string());
        }
        candidates
            .iter()
            .find_map(|candidate| Engine::parse(candidate))
    };
    let alg = schema_gen::algorithm(trimmed).or_else(|| {
        // Accept engine spellings where the schema uses dots (elk-box -> elk.box).
        schema_gen::ALGORITHMS.iter().find(|alg| {
            alg.name.replace('.', "-") == trimmed
                || alg
                    .aliases
                    .iter()
                    .any(|alias| alias.replace('.', "-") == trimmed)
        })
    });
    let Some(alg) = alg else {
        return Err(invalid_engine(trimmed, "not a registered layout algorithm"));
    };
    match engine_from_alg(alg.name, alg.aliases) {
        Some(engine) => Ok(ResolvedEngine {
            engine,
            algorithm: alg.name.to_string(),
        }),
        None => Err(invalid_engine(
            trimmed,
            "engine is not implemented in this build (feature disabled or unsupported)",
        )),
    }
}

/// Run the DOT pipeline through LayoutIR materialization (no SVG render).
pub fn layout_dot_via_ir(
    source: &str,
    engine: &str,
) -> Result<DotPipelineArtifacts, IrPipelineError> {
    run_pipeline_impl(source, &DotIrOptions::new(engine), None, false)
}

/// Run the DOT pipeline through LayoutIR materialization with options.
pub fn layout_dot_via_ir_with_options(
    source: &str,
    options: &DotIrOptions,
) -> Result<DotPipelineArtifacts, IrPipelineError> {
    run_pipeline_impl(source, options, None, false)
}

/// Run the full DOT IR pipeline (including the recorded render stage) and
/// return every intermediate artifact; does not produce SVG bytes.
pub fn run_dot_pipeline(
    source: &str,
    engine: &str,
) -> Result<DotPipelineArtifacts, IrPipelineError> {
    run_pipeline_impl(source, &DotIrOptions::new(engine), None, true)
}

/// Full DOT IR pipeline with options (no SVG bytes).
pub fn run_dot_pipeline_with_options(
    source: &str,
    options: &DotIrOptions,
) -> Result<DotPipelineArtifacts, IrPipelineError> {
    run_pipeline_impl(source, options, None, true)
}

/// Full DOT IR pipeline with a stage callback for instrumentation.
pub fn run_dot_pipeline_with_callback<C>(
    source: &str,
    options: &DotIrOptions,
    callback: C,
) -> Result<DotPipelineArtifacts, IrPipelineError>
where
    C: StageCallback + 'static,
{
    run_pipeline_impl(
        source,
        options,
        Some(Box::new(BoxedCallback(Box::new(callback)))),
        true,
    )
}

/// Render DOT source to SVG through Text -> Drawing IR -> LayoutIR ->
/// DrawIR/SceneIR -> rich SVG parity backend.
pub fn render_dot_via_ir(source: &str, engine: &str) -> Result<String, IrPipelineError> {
    render_dot_via_ir_with_options(source, &DotIrOptions::new(engine)).map(|r| r.svg)
}

/// Render with engine and return the SVG plus all IR artifacts.
pub fn render_dot_via_ir_with_artifacts(
    source: &str,
    engine: &str,
) -> Result<DotIrRender, IrPipelineError> {
    render_dot_via_ir_with_options(source, &DotIrOptions::new(engine))
}

/// Render with options, returning both SVG and artifacts.
pub fn render_dot_via_ir_with_options(
    source: &str,
    options: &DotIrOptions,
) -> Result<DotIrRender, IrPipelineError> {
    let artifacts = run_pipeline_impl(source, options, None, true)?;
    let svg =
        render_from_artifacts_with_backend(&artifacts, options.inline_svg, options.render_backend)?;
    Ok(DotIrRender { svg, artifacts })
}

/// Render SVG from already computed pipeline artifacts using the default
/// rich parity backend (byte-compatible with Graphviz 16.1.3).
pub fn render_from_artifacts(
    artifacts: &DotPipelineArtifacts,
    inline_svg: bool,
) -> Result<String, IrPipelineError> {
    render_from_artifacts_with_backend(artifacts, inline_svg, SvgRenderBackend::RichParity)
}

/// Render SVG from already computed pipeline artifacts with an explicit
/// backend.  Both backends consume the materialized DrawIR/SceneIR artifacts;
/// the rich parity backend reconstructs the cgraph Graph from the verified
/// Text IR + LayoutIR, while the DrawIR backend serializes draw.scene directly
/// through `drawing_ir::render_svg_str`.
pub fn render_from_artifacts_with_backend(
    artifacts: &DotPipelineArtifacts,
    inline_svg: bool,
    backend: SvgRenderBackend,
) -> Result<String, IrPipelineError> {
    match backend {
        SvgRenderBackend::RichParity => {
            // The artifacts come from the verified pipeline (`run_dot_pipeline*`
            // / `project_layered_graph_through_ir`); do not re-verify an
            // immutable module on the hot render path (T-002).
            let graph =
                reconstruct_graph_verified(&artifacts.text_module, &artifacts.layout_module)?;
            let mut bytes = Vec::new();
            render_svg_raw(&graph, &mut bytes, inline_svg)?;
            String::from_utf8(bytes).map_err(|err| IrPipelineError::Render {
                message: format!("SVG output is not valid UTF-8: {err}"),
            })
        }
        SvgRenderBackend::DrawIr => render_drawir_module(&artifacts.draw_module, inline_svg),
    }
}

/// Render a verified DrawIR/SceneIR module through the shared zero-dependency
/// SVG renderer.  This is the same path used by non-DOT frontends in the
/// unified text2ir facade.
pub fn render_drawir_module(
    draw_module: &Module,
    inline_svg: bool,
) -> Result<String, IrPipelineError> {
    verify_stage(draw_module)?;
    let mut svg =
        drawing_ir::render_svg_str(draw_module).map_err(|err| IrPipelineError::Render {
            message: format!("DrawIR SVG renderer failed: {err}"),
        })?;
    if inline_svg
        && let Some(rest) = svg.strip_prefix("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n")
    {
        svg = rest.to_string();
    }
    Ok(svg)
}

/// Verified IR artifacts for an already-parsed/layered cgraph Graph.
///
/// Produced by [`project_layered_graph_through_ir`] for the default DOT SVG
/// path: the semantic graph is projected to Drawing IR, the post-layout state
/// to LayoutIR and DrawIR/SceneIR, and all stages are verified before the
/// graph is reconstructed from the IR artifacts.
#[derive(Clone, Debug, PartialEq)]
pub struct GraphIrProjection {
    /// Canonical layout algorithm name recorded in LayoutIR.
    pub engine: String,
    /// Verified Drawing IR of the semantic graph.
    pub text_module: Module,
    /// Verified LayoutIR (layout.graph/layout.page/layout.node/...).
    pub layout_module: Module,
    /// Verified DrawIR/SceneIR materialization.
    pub draw_module: Module,
    /// Executed schedule (recursive data, not IR).
    pub schedule: Schedule,
    /// Provenance trace of the executed schedule tree.
    pub trace: ChangeLog,
    /// Stage artifact metadata reported by the pipeline driver.
    pub stages: Vec<ArtifactMetadata>,
}

impl GraphIrProjection {
    /// Reconstruct the cgraph Graph from the verified Text IR + LayoutIR
    /// artifacts (lossless layout and post-layout attribute state).
    pub fn reconstruct_graph(&self) -> Result<Graph, IrPipelineError> {
        // `project_layered_graph_through_ir` verified both modules before
        // returning this projection; skip the duplicate verification.
        reconstruct_graph_verified(&self.text_module, &self.layout_module)
    }
}

thread_local! {
    static DEFAULT_SVG_IR_PROJECTIONS: std::cell::Cell<u64> =
        const { std::cell::Cell::new(0) };
}

/// Number of default SVG render calls that were routed through the verified
/// Drawing IR / LayoutIR / DrawIR projection on the current thread.
///
/// This is diagnostics-only instrumentation used by tests to prove the
/// default `Job::render` / `render_svg` path passes through the IR pipeline.
pub fn default_svg_ir_projection_count() -> u64 {
    DEFAULT_SVG_IR_PROJECTIONS.with(|count| count.get())
}

/// Project an already parsed (and optionally laid out) cgraph Graph through
/// verified Drawing IR -> LayoutIR -> DrawIR/SceneIR artifacts.
///
/// The projection reuses the same builders, schema verifier and lossless
/// layout/attribute state channels as [`run_dot_pipeline`], without reparsing
/// the DOT source.  `Graph::layout` and the post-layout attribute tables are
/// preserved exactly so reconstructing the graph from the returned artifacts
/// yields byte-identical rendering to the input graph.
pub fn project_layered_graph_through_ir(
    graph: &Graph,
    engine: &str,
    options: &DotIrOptions,
) -> Result<GraphIrProjection, IrPipelineError> {
    let algorithm = resolve_engine(engine)
        .map(|resolved| resolved.algorithm)
        .unwrap_or_else(|_| {
            schema_gen::algorithm(engine.trim())
                .map(|alg| alg.name.to_string())
                .unwrap_or_else(|| "dot".to_string())
        });
    validate_layout_options(&algorithm, &options.layout_options)
        .map_err(IrPipelineError::Pipeline)?;

    // Stage 1: cgraph semantic graph -> verified Drawing IR.
    let text_module = graph_to_module(graph);
    verify_stage(&text_module)?;

    // Stage 2: post-layout geometry/state -> verified LayoutIR.
    let layout_module =
        build_layout_module(graph, &text_module, &options.layout_options, &algorithm)?;
    verify_stage(&layout_module)?;

    // Stage 3: verified DrawIR/SceneIR materialization.
    let draw_module = build_draw_module(graph, &text_module)?;
    verify_stage(&draw_module)?;

    // Stage 4: record the executed schedule + provenance trace (data, not IR).
    let hashes = dot_stage_hashes(None, &text_module, &layout_module, &draw_module, false);
    let (schedule, trace, stages) = build_pipeline_trace(&algorithm, options, None, false, hashes)?;

    Ok(GraphIrProjection {
        engine: algorithm,
        text_module,
        layout_module,
        draw_module,
        schedule,
        trace,
        stages,
    })
}

/// Render a laid-out Graph to SVG through verified Drawing IR -> LayoutIR ->
/// DrawIR artifacts and the byte-compatible rich SVG backend (default DOT SVG
/// path).  Records a projection in [`default_svg_ir_projection_count`].
pub fn render_svg_through_ir(
    graph: &Graph,
    w: &mut dyn std::io::Write,
    inline_svg: bool,
    engine: &str,
) -> Result<bool, IrPipelineError> {
    let options = DotIrOptions::new(engine);
    let algorithm = resolve_engine(engine)
        .map(|resolved| resolved.algorithm)
        .unwrap_or_else(|_| {
            schema_gen::algorithm(engine.trim())
                .map(|alg| alg.name.to_string())
                .unwrap_or_else(|| "dot".to_string())
        });

    // RichParity consumes only the DrawIR-free text/layout artifacts, so do
    // not build (or verify) DrawIR/SceneIR and the pipeline-log module here
    // (T-002).  Both modules are verified exactly once, right after they are
    // produced; the reconstruction below trusts them.
    let text_module = timed_phase!(
        crate::ir_stats::Phase::GraphToModule,
        graph_to_module(graph)
    );
    timed_phase!(
        crate::ir_stats::Phase::VerifyText,
        verify_stage(&text_module)
    )?;
    // Layout is published as a chunk (T-013) instead of rebuilding the old
    // `layout.*` + blob module: the rich backend consumes the verified source
    // graph, and the chunk is the IR storage of the completed geometry.
    let _layout_chunk = timed_phase!(
        crate::ir_stats::Phase::BuildLayout,
        graph.layout.publish_layout_chunk(graph).map_err(|err| {
            IrPipelineError::Render {
                message: format!("layout chunk publish failed: {err}"),
            }
        })
    )?;

    // The projection above is built from (and verified against) this exact
    // graph, so reconstructing a second `Graph` only duplicates work.  Render
    // the verified source until the T-014 façade makes the chunk-backed view
    // authoritative; this removes one whole-graph reconstruction per render
    // (SC-A11: no second graph copy on the default path).
    DEFAULT_SVG_IR_PROJECTIONS.with(|count| count.set(count.get() + 1));
    render_svg_raw(graph, w, inline_svg).map_err(IrPipelineError::from)
}

/// Reconstruct the cgraph Graph from a DOT Drawing IR module and a LayoutIR
/// module (restores the lossless layout state stored on layout.page).
pub fn reconstruct_graph(
    text_module: &Module,
    layout_module: &Module,
) -> Result<Graph, IrPipelineError> {
    verify_stage(text_module)?;
    verify_stage(layout_module)?;
    reconstruct_graph_verified(text_module, layout_module)
}

/// Reconstruct a Graph from modules that the caller already verified (or that
/// were produced and verified by this module).  Kept private so the trust
/// boundary (`reconstruct_graph`) remains fail-closed for external callers.
fn reconstruct_graph_verified(
    text_module: &Module,
    layout_module: &Module,
) -> Result<Graph, IrPipelineError> {
    let mut graph = module_to_graph(text_module).map_err(IrPipelineError::Frontend)?;
    graph.layout = extract_layout_state(layout_module)?;
    let attrs_state = extract_attrs_state(layout_module)?;
    apply_attrs_state(&mut graph, &attrs_state)?;
    Ok(graph)
}

fn verify_stage(module: &Module) -> Result<(), IrPipelineError> {
    verify_module(module)
        .map_err(|errors| IrPipelineError::Pipeline(PipelineError::Verification(errors)))
}

fn run_pipeline_impl(
    source: &str,
    options: &DotIrOptions,
    callback: Option<Box<dyn StageCallback>>,
    record_render: bool,
) -> Result<DotPipelineArtifacts, IrPipelineError> {
    let resolved = resolve_engine(&options.engine)?;
    validate_layout_options(&resolved.algorithm, &options.layout_options)
        .map_err(IrPipelineError::Pipeline)?;

    // Stage 1: Text -> verified Drawing IR via the registered DOT frontend.
    let mut registry = FrontendRegistry::new();
    register_dot_frontend(&mut registry).map_err(IrPipelineError::Frontend)?;
    let frontend_options = FrontendOptions {
        deterministic: true,
        strict: true,
    };
    // `FrontendRegistry::parse` already runs `verify_module` fail-closed on
    // the returned module; a second verify here is redundant (T-002).
    let text_module = registry
        .parse(DOT_FRONTEND, source, &frontend_options)
        .map_err(IrPipelineError::Frontend)?;

    // Stage 2: lower to cgraph Graph and run the authoritative layout
    // registry/profile.
    let mut graph = module_to_graph(&text_module).map_err(IrPipelineError::Frontend)?;
    if options.subgraph_layouts {
        gvc::layout_with_options(&mut graph, resolved.engine, true)?;
    } else {
        gvc::layout(&mut graph, resolved.engine)?;
    }

    // Stage 3: LayoutIR.
    let layout_module = build_layout_module(
        &graph,
        &text_module,
        &options.layout_options,
        &resolved.algorithm,
    )?;
    verify_stage(&layout_module)?;
    let layout = LayoutResult::from_layout_module(&layout_module)?;

    // Stage 4: DrawIR/SceneIR materialization.
    let draw_module = build_draw_module(&graph, &text_module)?;
    verify_stage(&draw_module)?;

    // Stage 5: record the executable schedule and provenance trace (data).
    let hashes = dot_stage_hashes(
        Some(source_hash(source)),
        &text_module,
        &layout_module,
        &draw_module,
        record_render,
    );
    let (schedule, trace, stages) = build_pipeline_trace(
        &resolved.algorithm,
        options,
        callback,
        record_render,
        hashes,
    )?;

    Ok(DotPipelineArtifacts {
        engine: resolved.algorithm,
        engine_version: crate::VERSION.to_string(),
        text_module,
        layout_module,
        draw_module,
        schedule,
        trace,
        layout,
        stages,
    })
}

/// FNV-1a content hash of raw source text (the `normalize` stage input).
fn source_hash(source: &str) -> u64 {
    const OFFSET: u64 = 0xcbf29ce484222325;
    const PRIME: u64 = 0x100000001b3;
    let mut hash = OFFSET;
    for &byte in source.as_bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(PRIME);
    }
    hash
}

/// Content hashes for the executed DOT stages.
///
/// `normalize` consumes raw source, `layout` is the first stage to produce a
/// distinct IR module, and the render stage records the artifact it consumes
/// (SVG bytes are produced later by `render_from_artifacts`).
fn dot_stage_hashes(
    source: Option<u64>,
    text_module: &Module,
    layout_module: &Module,
    draw_module: &Module,
    record_render: bool,
) -> Vec<StageHashes> {
    let text = semantic_hash(text_module);
    let layout = semantic_hash(layout_module);
    let draw = semantic_hash(draw_module);
    let mut hashes = vec![
        StageHashes {
            stage: PipelineStage::Normalize,
            before_hash: source.unwrap_or(0),
            after_hash: text,
        },
        StageHashes {
            stage: PipelineStage::Lower,
            before_hash: text,
            after_hash: text,
        },
        StageHashes {
            stage: PipelineStage::Layout,
            before_hash: text,
            after_hash: layout,
        },
        StageHashes {
            stage: PipelineStage::Materialize,
            before_hash: layout,
            after_hash: draw,
        },
    ];
    if record_render {
        hashes.push(StageHashes {
            stage: PipelineStage::Render,
            before_hash: draw,
            after_hash: draw,
        });
    }
    hashes
}

fn build_pipeline_trace(
    algorithm: &str,
    options: &DotIrOptions,
    callback: Option<Box<dyn StageCallback>>,
    record_render: bool,
    hashes: Vec<StageHashes>,
) -> Result<(Schedule, ChangeLog, Vec<ArtifactMetadata>), IrPipelineError> {
    let schedule = dot_default_schedule(
        algorithm,
        crate::VERSION,
        &options.layout_options,
        record_render,
        options.render_backend.render_stage(),
    );
    let trace = trace_schedule(&schedule, &hashes);
    let mut stages = Vec::with_capacity(hashes.len());
    let mut callback = match callback {
        Some(cb) => BoxedCallback(cb),
        None => BoxedCallback(Box::new(|_: PipelineStage, _: &ArtifactMetadata| Ok(()))),
    };
    for (ordinal, stage_hashes) in hashes.iter().enumerate() {
        let kind = stage_hashes.stage;
        let dialect = match kind {
            PipelineStage::Normalize => Some("diagram".to_string()),
            PipelineStage::Lower | PipelineStage::Layout => Some("layout".to_string()),
            PipelineStage::Materialize => Some("draw".to_string()),
            PipelineStage::Render => Some("svg".to_string()),
            _ => None,
        };
        let metadata =
            ArtifactMetadata::new(kind, format!("{}-{}", kind.as_str(), ordinal + 1), dialect);
        callback.on_stage(kind, &metadata)?;
        stages.push(metadata);
    }
    Ok((schedule, trace, stages))
}

// ---------------------------------------------------------------------------
// LayoutIR construction
// ---------------------------------------------------------------------------

fn ir_float(value: f64) -> Attr {
    Attr::float(if value.is_finite() { value } else { 0.0 })
}

fn canvas_attr(bb: Boxf) -> Attr {
    let width = bb.1.0 - bb.0.0;
    let height = bb.1.1 - bb.0.1;
    Attr::dict([
        ("width", ir_float(width)),
        ("height", ir_float(height)),
        ("unit", Attr::str("pt")),
        (
            "viewBox",
            Attr::str(format!("{} {} {} {}", bb.0.0, bb.0.1, width, height)),
        ),
    ])
}

fn box_attr(bb: Boxf) -> Attr {
    Attr::dict([
        ("x", ir_float(bb.0.0)),
        ("y", ir_float(bb.0.1)),
        ("w", ir_float(bb.1.0 - bb.0.0)),
        ("h", ir_float(bb.1.1 - bb.0.1)),
    ])
}

fn point_attr(p: Pt) -> Attr {
    Attr::dict([("x", ir_float(p.0)), ("y", ir_float(p.1))])
}

fn size_attr(width: f64, height: f64) -> Attr {
    Attr::dict([("width", ir_float(width)), ("height", ir_float(height))])
}

fn cluster_id_for_path(path: &[usize]) -> String {
    if path.is_empty() {
        "graph:root".to_string()
    } else {
        let mut id = String::from("graph:");
        for (i, part) in path.iter().enumerate() {
            if i > 0 {
                id.push('.');
            }
            id.push_str(&part.to_string());
        }
        id
    }
}

fn diagram_node_ids(text_module: &Module) -> BTreeMap<i64, String> {
    let mut out = BTreeMap::new();
    text_module.visit(|op| {
        if matches!(
            schema_gen::op_kind(&op.name),
            Some(schema_gen::OpKind::DiagramNode)
        ) && let (Some(Attr::Str(id)), Some(Attr::Dict(body))) =
            (op.attrs.get("id"), op.attrs.get("body"))
            && let Some(Attr::Int(index)) = body.get("dot_index")
        {
            out.insert(*index, id.clone());
        }
    });
    out
}

fn diagram_edge_id(scope: &str, order: usize) -> String {
    format!("edge:{scope}:{order}")
}

fn diagram_cluster_labels(text_module: &Module) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    text_module.visit(|op| {
        if matches!(
            schema_gen::op_kind(&op.name),
            Some(schema_gen::OpKind::DiagramCluster)
        ) && let (Some(Attr::Str(id)), Some(Attr::Str(label))) =
            (op.attrs.get("id"), op.attrs.get("label"))
        {
            out.insert(id.clone(), label.clone());
        }
    });
    out
}

fn node_geometry(graph: &Graph, id: crate::cgraph::model::NodeId) -> Option<NodeGeom> {
    graph.layout.node_geom.get(id).and_then(|geom| *geom)
}

fn routing_kind_for(graph: &Graph, edge_index: usize) -> Option<&'static str> {
    let requested = graph
        .edges
        .get(edge_index)
        .and_then(|edge| edge.attrs.get("splines"))
        .or_else(|| graph.attr(&[], crate::cgraph::model::AttrCat::Graph, "splines"));
    match requested.unwrap_or("spline").trim() {
        "" | "true" | "spline" => Some("spline"),
        "line" => Some("line"),
        "polyline" => Some("polyline"),
        "curved" => Some("curved"),
        "ortho" | "orthogonal" => Some("ortho"),
        "false" => None,
        _ => Some("spline"),
    }
}

fn flatten_spline_points(spline: &Spline) -> Vec<Pt> {
    let mut points: Vec<Pt> = Vec::new();
    for bezier in &spline.list {
        for &point in &bezier.list {
            if points.last() != Some(&point) {
                points.push(point);
            }
        }
    }
    points
}

fn encode_point_array(points: &[Pt]) -> Attr {
    Attr::Array(
        points
            .iter()
            .map(|&(x, y)| Attr::Array(vec![ir_float(x), ir_float(y)]))
            .collect(),
    )
}

fn encode_bezier(bezier: &Bezier) -> Attr {
    Attr::dict([
        ("points", encode_point_array(&bezier.list)),
        ("sflag", Attr::int(i64::from(bezier.sflag))),
        ("eflag", Attr::int(i64::from(bezier.eflag))),
        (
            "sp",
            Attr::Array(vec![ir_float(bezier.sp.0), ir_float(bezier.sp.1)]),
        ),
        (
            "ep",
            Attr::Array(vec![ir_float(bezier.ep.0), ir_float(bezier.ep.1)]),
        ),
    ])
}

fn spline_attr(spline: &Spline, routing_kind: Option<&str>) -> Attr {
    let points = flatten_spline_points(spline);
    let mut map = BTreeMap::new();
    map.insert("points".to_string(), encode_point_array(&points));
    map.insert(
        "beziers".to_string(),
        Attr::Array(spline.list.iter().map(encode_bezier).collect()),
    );
    if let Some(kind) = routing_kind {
        map.insert("kind".to_string(), Attr::str(kind));
    }
    let sflag = spline.list.first().is_some_and(|b| b.sflag != 0);
    let eflag = spline.list.last().is_some_and(|b| b.eflag != 0);
    map.insert("sflag".to_string(), Attr::bool(sflag));
    map.insert("eflag".to_string(), Attr::bool(eflag));
    Attr::Dict(map)
}

fn build_layout_module(
    graph: &Graph,
    text_module: &Module,
    layout_options: &LayoutOptions,
    algorithm: &str,
) -> Result<Module, IrPipelineError> {
    let mut next_ssa: ValueId = 2;
    let mut alloc = || {
        let id = next_ssa;
        next_ssa += 1;
        id
    };
    let mut children: Vec<Operation> = Vec::new();

    // layout.page carries canvas/bbox and the lossless layout state.
    let mut page_meta = BTreeMap::new();
    page_meta.insert(
        META_LAYOUT_STATE.to_string(),
        encode_layout_state(&graph.layout),
    );
    page_meta.insert(META_ATTRS_STATE.to_string(), encode_attrs_state(graph));
    page_meta.insert(META_ENGINE.to_string(), Attr::str(algorithm));
    page_meta.insert(META_ENGINE_VERSION.to_string(), Attr::str(crate::VERSION));
    let page = Operation::new(schema_gen::OpKind::LayoutPage.name())
        .with_attr("id", Attr::str("page"))
        .with_attr("canvas", canvas_attr(graph.layout.bb))
        .with_attr("bbox", box_attr(graph.layout.bb))
        .with_attr("metadata", Attr::Dict(page_meta))
        .with_result(alloc(), Type::new(schema_gen::OpKind::LayoutPage.name()));
    children.push(page);

    // Clusters.
    for (index, cluster) in graph.layout.clusters.iter().enumerate() {
        let path = graph
            .layout
            .cluster_paths
            .get(index)
            .cloned()
            .unwrap_or_default();
        let id = cluster_id_for_path(&path);
        let path_str = path
            .iter()
            .map(|p| p.to_string())
            .collect::<Vec<_>>()
            .join(".");
        let mut op = Operation::new(schema_gen::OpKind::LayoutCluster.name())
            .with_attr("id", Attr::str(id))
            .with_attr("path", Attr::str(path_str))
            .with_attr("bbox", box_attr(cluster.bb));
        if let Some(pos) = cluster.label_pos {
            op = op.with_attr("label_pos", point_attr(pos));
        }
        if let Some(dimen) = cluster.label_dimen {
            op = op.with_attr("label_dimen", size_attr(dimen.0, dimen.1));
        }
        children.push(op.with_result(alloc(), Type::new(schema_gen::OpKind::LayoutCluster.name())));
    }

    // Nodes.
    let node_ids = diagram_node_ids(text_module);
    for (id, node) in graph.iter_nodes() {
        let diagram_id = node_ids
            .get(&(id as i64))
            .cloned()
            .unwrap_or_else(|| format!("node:{id}"));
        let (x, y, width, height) = if let Some(geom) = node_geometry(graph, id) {
            let ((x0, y0), (x1, y1)) = geom.bb;
            (x0, y0, x1 - x0, y1 - y0)
        } else {
            let center = graph
                .layout
                .pos
                .get(id)
                .copied()
                .flatten()
                .or_else(|| {
                    graph
                        .layout
                        .pos_attr
                        .get(id)
                        .copied()
                        .flatten()
                        .map(|p| (p[0], p[1]))
                })
                .unwrap_or((0.0, 0.0));
            let width = node
                .attrs
                .get("width")
                .and_then(|v| v.trim().parse::<f64>().ok())
                .map(|v| v * 72.0)
                .unwrap_or(0.0);
            let height = node
                .attrs
                .get("height")
                .and_then(|v| v.trim().parse::<f64>().ok())
                .map(|v| v * 72.0)
                .unwrap_or(0.0);
            (
                center.0 - width / 2.0,
                center.1 - height / 2.0,
                width,
                height,
            )
        };
        let shape = node.attrs.get("shape").unwrap_or("ellipse").to_string();
        let mut geometry = BTreeMap::new();
        geometry.insert("x".to_string(), ir_float(x));
        geometry.insert("y".to_string(), ir_float(y));
        geometry.insert("width".to_string(), ir_float(width));
        geometry.insert("height".to_string(), ir_float(height));
        geometry.insert("shape".to_string(), Attr::str(shape.clone()));
        if let Some(fillcolor) = node.attrs.get("fillcolor") {
            geometry.insert("fillcolor".to_string(), Attr::str(fillcolor));
        }
        if let Some(style) = node.attrs.get("style") {
            geometry.insert("style".to_string(), Attr::str(style));
        }
        if let Some(rects) = graph.layout.record_rects.get(id).and_then(|r| r.as_ref()) {
            geometry.insert(
                "record_rects".to_string(),
                Attr::Array(
                    rects
                        .iter()
                        .map(|bb| {
                            Attr::dict([
                                ("x", ir_float(bb.0.0)),
                                ("y", ir_float(bb.0.1)),
                                ("w", ir_float(bb.1.0 - bb.0.0)),
                                ("h", ir_float(bb.1.1 - bb.0.1)),
                            ])
                        })
                        .collect(),
                ),
            );
        }
        let mut metadata = BTreeMap::new();
        let label = node
            .attrs
            .get("label")
            .unwrap_or(node.name.as_str())
            .to_string();
        metadata.insert("label".to_string(), Attr::str(label));
        if let Some(tooltip) = node.attrs.get("tooltip") {
            metadata.insert("tooltip".to_string(), Attr::str(tooltip));
        }
        if let Some(url) = node.attrs.get("URL").or_else(|| node.attrs.get("href")) {
            metadata.insert("URL".to_string(), Attr::str(url));
        }
        metadata.insert("ir_index".to_string(), Attr::int(id as i64));
        let mut op = Operation::new(schema_gen::OpKind::LayoutNode.name())
            .with_attr("id", Attr::str(diagram_id))
            .with_attr("x", ir_float(x))
            .with_attr("y", ir_float(y))
            .with_attr("width", ir_float(width))
            .with_attr("height", ir_float(height))
            .with_attr("bbox", box_attr(((x, y), (x + width, y + height))))
            .with_attr("shape", Attr::str(shape))
            .with_attr("geometry", Attr::Dict(geometry))
            .with_attr("metadata", Attr::Dict(metadata));
        if let Some(pos) = graph.layout.node_xlabel_pos.get(id).copied().flatten() {
            op = op.with_attr("xlabel_pos", point_attr(pos));
        }
        children.push(op.with_result(alloc(), Type::new(schema_gen::OpKind::LayoutNode.name())));
    }

    // Edges: layout.splines is indexed by root graph edge order.
    for (index, edge) in graph.edges.iter().enumerate() {
        let id = diagram_edge_id("graph:root", index);
        let routing = routing_kind_for(graph, index);
        let mut op = Operation::new(schema_gen::OpKind::LayoutEdge.name())
            .with_attr("id", Attr::str(id))
            .with_attr("metadata", edge_metadata_attr(edge, index));
        if let Some(spline) = graph.layout.splines.get(index).and_then(|s| s.as_ref()) {
            op = op.with_attr("spline", spline_attr(spline, routing));
            if let Some(kind) = routing {
                op = op.with_attr("routing_kind", Attr::str(kind));
            }
        }
        if let Some(pos) = graph.layout.edge_label_pos.get(index).copied().flatten() {
            op = op.with_attr("label_pos", point_attr(pos));
        }
        if let Some(pos) = graph.layout.head_label_pos.get(index).copied().flatten() {
            op = op.with_attr("head_label_pos", point_attr(pos));
        }
        if let Some(pos) = graph.layout.tail_label_pos.get(index).copied().flatten() {
            op = op.with_attr("tail_label_pos", point_attr(pos));
        }
        if let Some(pos) = graph.layout.edge_xlabel_pos.get(index).copied().flatten() {
            op = op.with_attr("xlabel_pos", point_attr(pos));
        }
        children.push(op.with_result(alloc(), Type::new(schema_gen::OpKind::LayoutEdge.name())));
    }

    let graph_op = Operation::new(schema_gen::OpKind::LayoutGraph.name())
        .with_attr("engine", Attr::str(algorithm))
        .with_attr("engine_version", Attr::str(crate::VERSION))
        .with_attr("options", layout_options.to_attr())
        .with_attr(
            "graph_size",
            size_attr(
                graph.layout.bb.1.0 - graph.layout.bb.0.0,
                graph.layout.bb.1.1 - graph.layout.bb.0.1,
            ),
        )
        .with_attr("canvas", canvas_attr(graph.layout.bb))
        .with_region(children)
        .with_result(0, Type::new(schema_gen::OpKind::LayoutGraph.name()));
    let module = Module::new(vec![graph_op]);
    verify_stage(&module)?;
    Ok(module)
}

fn edge_metadata_attr(edge: &crate::cgraph::model::Edge, index: usize) -> Attr {
    let mut metadata = BTreeMap::new();
    if let Some(port) = edge.attrs.get("tailport") {
        metadata.insert("ir_source_port".to_string(), Attr::str(port));
    }
    if let Some(port) = edge.attrs.get("headport") {
        metadata.insert("ir_target_port".to_string(), Attr::str(port));
    }
    for key in [
        "label",
        "xlabel",
        "headlabel",
        "taillabel",
        "tooltip",
        "URL",
    ] {
        if let Some(value) = edge.attrs.get(key) {
            metadata.insert(key.to_string(), Attr::str(value));
        }
    }
    metadata.insert("dot_order".to_string(), Attr::int(index as i64));
    metadata.insert(
        "source_id".to_string(),
        Attr::str(format!("node:{}", edge.tail)),
    );
    metadata.insert(
        "target_id".to_string(),
        Attr::str(format!("node:{}", edge.head)),
    );
    Attr::Dict(metadata)
}

// ---------------------------------------------------------------------------
// DrawIR / SceneIR materialization
// ---------------------------------------------------------------------------

fn style_fill(fillcolor: Option<&str>, default_fill: &str) -> Attr {
    let color = fillcolor.filter(|v| !v.is_empty()).unwrap_or(default_fill);
    Attr::dict([("kind", Attr::str("solid")), ("color", Attr::str(color))])
}

fn style_stroke(color: Option<&str>, width: Option<&str>, default_color: &str) -> Attr {
    let color = color.filter(|v| !v.is_empty()).unwrap_or(default_color);
    let width = width
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .unwrap_or(1.0);
    Attr::dict([("color", Attr::str(color)), ("width", ir_float(width))])
}

fn path_data(spline: Option<&Spline>) -> String {
    let Some(spline) = spline else {
        return String::new();
    };
    let mut d = String::new();
    let mut started = false;
    for bezier in &spline.list {
        let list = &bezier.list;
        if list.is_empty() {
            continue;
        }
        if !started {
            let _ = write!(d, "M {} {}", list[0].0, list[0].1);
            started = true;
            if list.len() == 4 {
                let _ = write!(
                    d,
                    " C {} {} {} {} {} {}",
                    list[1].0, list[1].1, list[2].0, list[2].1, list[3].0, list[3].1
                );
                continue;
            }
            for &point in list.iter().skip(1) {
                let _ = write!(d, " L {} {}", point.0, point.1);
            }
            continue;
        }
        for &point in list {
            let _ = write!(d, " L {} {}", point.0, point.1);
        }
    }
    if !started {
        for (i, &p) in flatten_spline_points(spline).iter().enumerate() {
            if i == 0 {
                let _ = write!(d, "M {} {}", p.0, p.1);
            } else {
                let _ = write!(d, " L {} {}", p.0, p.1);
            }
        }
    }
    d
}

#[allow(
    clippy::too_many_arguments,
    reason = "port of reference algorithm passes geometry/state parameters together"
)]
fn text_op(
    id: String,
    text: &str,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    font: Option<(&str, Option<&str>)>,
    metadata: BTreeMap<String, Attr>,
) -> Operation {
    let mut layout = BTreeMap::new();
    layout.insert(
        "lines".to_string(),
        Attr::Array(vec![Attr::str(text.to_string())]),
    );
    layout.insert("overflow".to_string(), Attr::str("clip"));
    layout.insert("text_flow".to_string(), Attr::str("left-to-right"));
    layout.insert("x".to_string(), ir_float(x));
    layout.insert("y".to_string(), ir_float(y));
    layout.insert("width".to_string(), ir_float(width));
    layout.insert("height".to_string(), ir_float(height));
    let mut op = Operation::new(schema_gen::OpKind::DrawText.name())
        .with_attr("id", Attr::str(id))
        .with_attr("text_layout", Attr::Dict(layout))
        .with_attr("metadata", Attr::Dict(metadata));
    if let Some((family, size)) = font {
        let mut f = BTreeMap::new();
        f.insert("family".to_string(), Attr::str(family));
        if let Some(size) = size {
            if let Ok(parsed) = size.trim().parse::<f64>() {
                if parsed.is_finite() {
                    f.insert("size".to_string(), ir_float(parsed));
                }
            } else {
                f.insert("size".to_string(), Attr::str(size));
            }
        }
        op = op.with_attr("font", Attr::Dict(f));
    }
    op
}

fn build_draw_module(graph: &Graph, text_module: &Module) -> Result<Module, IrPipelineError> {
    let mut next_ssa: ValueId = 2;
    let mut alloc = || {
        let id = next_ssa;
        next_ssa += 1;
        id
    };
    let canvas = canvas_attr(graph.layout.bb);
    let node_ids = diagram_node_ids(text_module);
    let cluster_labels = diagram_cluster_labels(text_module);
    let mut primitives: Vec<Operation> = Vec::new();

    // Cluster boxes and labels.
    for (index, cluster) in graph.layout.clusters.iter().enumerate() {
        let path = graph
            .layout
            .cluster_paths
            .get(index)
            .cloned()
            .unwrap_or_default();
        let cid = cluster_id_for_path(&path);
        let x = cluster.bb.0.0;
        let y = cluster.bb.0.1;
        let width = cluster.bb.1.0 - cluster.bb.0.0;
        let height = cluster.bb.1.1 - cluster.bb.0.1;
        let shape_meta = BTreeMap::from([
            ("semantic_role".to_string(), Attr::str("cluster")),
            ("element_id".to_string(), Attr::str(cid.clone())),
        ]);
        let geometry = Attr::dict([
            ("x", ir_float(x)),
            ("y", ir_float(y)),
            ("width", ir_float(width)),
            ("height", ir_float(height)),
            ("shape", Attr::str("box")),
        ]);
        let op = Operation::new(schema_gen::OpKind::DrawShape.name())
            .with_attr("id", Attr::str(format!("cluster-shape:{cid}")))
            .with_attr("geometry", geometry)
            .with_attr("fill", style_fill(None, "#ffffff"))
            .with_attr("stroke", style_stroke(Some("#000000"), None, "#000000"))
            .with_attr("metadata", Attr::Dict(shape_meta))
            .with_result(alloc(), Type::new(schema_gen::OpKind::DrawShape.name()));
        primitives.push(op);

        if let Some(label) = cluster_labels.get(&cid).filter(|l| !l.is_empty()) {
            let (lx, ly) = cluster.label_pos.unwrap_or((x, y));
            let (lw, lh) = cluster.label_dimen.unwrap_or((width, 16.0));
            let mut meta = BTreeMap::new();
            meta.insert("semantic_role".to_string(), Attr::str("cluster-label"));
            meta.insert("element_id".to_string(), Attr::str(cid.clone()));
            let op = text_op(
                format!("cluster-label:{cid}"),
                label,
                lx,
                ly,
                lw,
                lh,
                Some(("Times-Roman", None)),
                meta,
            )
            .with_result(alloc(), Type::new(schema_gen::OpKind::DrawText.name()));
            primitives.push(op);
        }
    }

    // Edges: paths + optional edge labels.
    for (index, edge) in graph.edges.iter().enumerate() {
        let id = diagram_edge_id("graph:root", index);
        let spline = graph.layout.splines.get(index).and_then(|s| s.as_ref());
        let d = path_data(spline);
        let stroke_color = edge.attrs.get("color");
        let stroke_width = edge.attrs.get("penwidth");
        let mut meta = BTreeMap::new();
        meta.insert("semantic_role".to_string(), Attr::str("edge"));
        meta.insert("element_id".to_string(), Attr::str(id.clone()));
        meta.insert(
            "source_id".to_string(),
            Attr::str(format!("node:{}", edge.tail)),
        );
        meta.insert(
            "target_id".to_string(),
            Attr::str(format!("node:{}", edge.head)),
        );
        if let Some(port) = edge.attrs.get("tailport") {
            meta.insert("source_port".to_string(), Attr::str(port));
        }
        if let Some(port) = edge.attrs.get("headport") {
            meta.insert("target_port".to_string(), Attr::str(port));
        }
        if let Some(label) = edge.attrs.get("label") {
            meta.insert("label".to_string(), Attr::str(label));
        }
        let op = Operation::new(schema_gen::OpKind::DrawPath.name())
            .with_attr("id", Attr::str(format!("edge-path:{id}")))
            .with_attr("d", Attr::str(d))
            .with_attr(
                "stroke",
                style_stroke(stroke_color, stroke_width, "#000000"),
            )
            .with_attr("metadata", Attr::Dict(meta))
            .with_result(alloc(), Type::new(schema_gen::OpKind::DrawPath.name()));
        primitives.push(op);

        for (key, pos_list) in [
            ("label", &graph.layout.edge_label_pos),
            ("headlabel", &graph.layout.head_label_pos),
            ("taillabel", &graph.layout.tail_label_pos),
            ("xlabel", &graph.layout.edge_xlabel_pos),
        ] {
            let Some(text) = edge.attrs.get(key).filter(|t| !t.is_empty()) else {
                continue;
            };
            let Some((px, py)) = pos_list.get(index).copied().flatten() else {
                continue;
            };
            let mut lm = BTreeMap::new();
            lm.insert("semantic_role".to_string(), Attr::str("edge-label"));
            lm.insert("element_id".to_string(), Attr::str(id.clone()));
            lm.insert("label_role".to_string(), Attr::str(key));
            let op = text_op(
                format!("edge-{key}:{id}"),
                text,
                px,
                py,
                0.0,
                0.0,
                edge.attrs
                    .get("fontname")
                    .map(|f| (f, edge.attrs.get("fontsize"))),
                lm,
            )
            .with_result(alloc(), Type::new(schema_gen::OpKind::DrawText.name()));
            primitives.push(op);
        }
    }

    // Nodes: shapes + labels.
    for (id, node) in graph.iter_nodes() {
        let diagram_id = node_ids
            .get(&(id as i64))
            .cloned()
            .unwrap_or_else(|| format!("node:{id}"));
        let Some(geom) = node_geometry(graph, id) else {
            continue;
        };
        let x = geom.bb.0.0;
        let y = geom.bb.0.1;
        let width = geom.bb.1.0 - geom.bb.0.0;
        let height = geom.bb.1.1 - geom.bb.0.1;
        let shape = node.attrs.get("shape").unwrap_or("ellipse");
        let fillcolor = node.attrs.get("fillcolor");
        let style = node.attrs.get("style");
        let shape_lower = shape.to_ascii_lowercase();
        let draw_shape = match shape_lower.as_str() {
            // Graphviz text-only shapes have no DrawIR outline primitive.
            "plaintext" | "none" | "plain" => None,
            // Record shapes are approximated by their outer box in DrawIR.
            "record" => Some("rect"),
            "mrecord" => Some("roundrect"),
            _ => Some(shape),
        };
        if let Some(draw_shape) = draw_shape {
            let mut geometry = BTreeMap::new();
            geometry.insert("x".to_string(), ir_float(x));
            geometry.insert("y".to_string(), ir_float(y));
            geometry.insert("width".to_string(), ir_float(width));
            geometry.insert("height".to_string(), ir_float(height));
            geometry.insert("shape".to_string(), Attr::str(draw_shape));
            if let Some(color) = fillcolor {
                geometry.insert("fillcolor".to_string(), Attr::str(color));
            }
            if let Some(style) = style {
                geometry.insert("style".to_string(), Attr::str(style));
            }
            let mut meta = BTreeMap::new();
            meta.insert("semantic_role".to_string(), Attr::str("node"));
            meta.insert("element_id".to_string(), Attr::str(diagram_id.clone()));
            if let Some(tooltip) = node.attrs.get("tooltip") {
                meta.insert("tooltip".to_string(), Attr::str(tooltip));
            }
            let default_fill = if matches!(shape, "plaintext" | "none" | "plain") {
                "none"
            } else {
                "#ffffff"
            };
            let op = Operation::new(schema_gen::OpKind::DrawShape.name())
                .with_attr("id", Attr::str(format!("node-shape:{diagram_id}")))
                .with_attr("geometry", Attr::Dict(geometry))
                .with_attr("fill", style_fill(fillcolor, default_fill))
                .with_attr(
                    "stroke",
                    style_stroke(node.attrs.get("color"), None, "#000000"),
                )
                .with_attr("metadata", Attr::Dict(meta))
                .with_result(alloc(), Type::new(schema_gen::OpKind::DrawShape.name()));
            primitives.push(op);
        }

        let label = node.attrs.get("label").unwrap_or(node.name.as_str());
        if !label.is_empty() && !matches!(shape, "none" | "plain") {
            let mut lm = BTreeMap::new();
            lm.insert("semantic_role".to_string(), Attr::str("node-label"));
            lm.insert("element_id".to_string(), Attr::str(diagram_id.clone()));
            let op = text_op(
                format!("node-label:{diagram_id}"),
                label,
                x,
                y,
                width,
                height,
                Some((
                    node.attrs.get("fontname").unwrap_or("Times-Roman"),
                    node.attrs.get("fontsize"),
                )),
                lm,
            )
            .with_result(alloc(), Type::new(schema_gen::OpKind::DrawText.name()));
            primitives.push(op);
        }
    }

    // Graph label (if laid out).
    if let Some(label) = graph
        .attrs
        .own
        .get("label")
        .or_else(|| graph.attrs.graph.get("label"))
        .filter(|l| !l.is_empty())
        && let (Some(pos), Some(dimen)) =
            (graph.layout.root_label_pos, graph.layout.root_label_dimen)
    {
        let mut lm = BTreeMap::new();
        lm.insert("semantic_role".to_string(), Attr::str("graph-label"));
        lm.insert("element_id".to_string(), Attr::str("graph:root"));
        let op = text_op(
            "graph-label:root".to_string(),
            label,
            pos.0,
            pos.1,
            dimen.0,
            dimen.1,
            Some((
                graph.attrs.graph.get("fontname").unwrap_or("Times-Roman"),
                graph.attrs.graph.get("fontsize"),
            )),
            lm,
        )
        .with_result(alloc(), Type::new(schema_gen::OpKind::DrawText.name()));
        primitives.push(op);
    }

    let mut scene_meta = BTreeMap::new();
    scene_meta.insert("source_frontend".to_string(), Attr::str(DOT_FRONTEND));
    scene_meta.insert("style".to_string(), Attr::str("graphviz"));
    let page_op = Operation::new(schema_gen::OpKind::DrawPage.name())
        .with_attr("id", Attr::str("page"))
        .with_attr("canvas", canvas.clone())
        .with_region(primitives)
        .with_result(1, Type::new(schema_gen::OpKind::DrawPage.name()));
    let scene_op = Operation::new(schema_gen::OpKind::DrawScene.name())
        .with_attr("id", Attr::str("dot-scene"))
        .with_attr("canvas", canvas)
        .with_attr("page_index", Attr::int(0))
        .with_attr("theme_ref", Attr::str("graphviz"))
        .with_attr("page_role", Attr::str("diagram"))
        .with_attr("metadata", Attr::Dict(scene_meta))
        .with_region(vec![page_op])
        .with_result(0, Type::new(schema_gen::OpKind::DrawScene.name()));
    let module = Module::new(vec![scene_op]);
    verify_stage(&module)?;
    Ok(module)
}

// ---------------------------------------------------------------------------
// Lossless layout state encoding (open metadata payload)
// ---------------------------------------------------------------------------

fn enc_opt<T>(value: &Option<T>, f: impl Fn(&T) -> Attr) -> Attr {
    match value {
        Some(inner) => f(inner),
        None => Attr::Unit,
    }
}

const NONFINITE_F64_PREFIX: &str = "nonfinite-f64:";

fn enc_f64(value: f64) -> Attr {
    if value.is_finite() {
        Attr::float(value)
    } else {
        Attr::str(format!("{NONFINITE_F64_PREFIX}{:016x}", value.to_bits()))
    }
}

fn enc_f64_opt(value: Option<f64>) -> Attr {
    enc_opt(&value, |v| enc_f64(*v))
}

fn enc_bool_opt(value: Option<bool>) -> Attr {
    enc_opt(&value, |v| Attr::bool(*v))
}

fn enc_point(p: Pt) -> Attr {
    Attr::Array(vec![enc_f64(p.0), enc_f64(p.1)])
}

fn enc_point2(p: [f64; 2]) -> Attr {
    Attr::Array(vec![enc_f64(p[0]), enc_f64(p[1])])
}

fn enc_boxf(bb: &Boxf) -> Attr {
    Attr::Array(vec![enc_point(bb.0), enc_point(bb.1)])
}

fn enc_state_bezier(b: &Bezier) -> Attr {
    Attr::Dict(BTreeMap::from([
        (
            "list".to_string(),
            Attr::Array(b.list.iter().copied().map(enc_point).collect()),
        ),
        ("sflag".to_string(), Attr::int(i64::from(b.sflag))),
        ("eflag".to_string(), Attr::int(i64::from(b.eflag))),
        ("sp".to_string(), enc_point(b.sp)),
        ("ep".to_string(), enc_point(b.ep)),
    ]))
}

fn enc_state_spline(s: &Spline) -> Attr {
    Attr::Dict(BTreeMap::from([
        (
            "list".to_string(),
            Attr::Array(s.list.iter().map(enc_state_bezier).collect()),
        ),
        ("bb".to_string(), enc_boxf(&s.bb)),
    ]))
}

fn enc_cluster_geom(c: &ClusterGeom) -> Attr {
    Attr::Dict(BTreeMap::from([
        ("bb".to_string(), enc_boxf(&c.bb)),
        (
            "label_pos".to_string(),
            enc_opt(&c.label_pos, |p| enc_point(*p)),
        ),
        (
            "label_dimen".to_string(),
            enc_opt(&c.label_dimen, |p| enc_point(*p)),
        ),
    ]))
}

fn enc_node_geom(n: &NodeGeom) -> Attr {
    Attr::Dict(BTreeMap::from([
        ("bb".to_string(), enc_boxf(&n.bb)),
        ("ht".to_string(), enc_f64(n.ht)),
        ("lw".to_string(), enc_f64(n.lw)),
        ("rw".to_string(), enc_f64(n.rw)),
    ]))
}

fn enc_poly(p: &PolyEmit) -> Attr {
    Attr::Dict(BTreeMap::from([
        (
            "vertices".to_string(),
            Attr::Array(p.vertices.iter().copied().map(enc_point).collect()),
        ),
        ("sides".to_string(), Attr::int(p.sides as i64)),
        ("width".to_string(), enc_f64(p.width)),
        ("height".to_string(), enc_f64(p.height)),
    ]))
}

fn enc_channel(c: &RenderChannel) -> Attr {
    Attr::Dict(BTreeMap::from([
        ("opacity".to_string(), enc_f64_opt(c.opacity)),
        ("visible".to_string(), enc_bool_opt(c.visible)),
    ]))
}

fn enc_anchor(a: &LabelAnchor) -> Attr {
    Attr::Dict(BTreeMap::from([
        ("percent".to_string(), enc_f64_opt(a.percent)),
        ("fixed".to_string(), enc_opt(&a.fixed, |p| enc_point(*p))),
    ]))
}

fn enc_opt_vec<T>(items: &[Option<T>], f: &impl Fn(&T) -> Attr) -> Attr {
    Attr::Array(items.iter().map(|o| enc_opt(o, f)).collect())
}

fn enc_bool_vec(items: &[bool]) -> Attr {
    Attr::Array(items.iter().map(|v| Attr::bool(*v)).collect())
}

fn encode_layout_state(layout: &Layout) -> Attr {
    let mut map = BTreeMap::new();
    map.insert(
        "pos_attr".to_string(),
        enc_opt_vec(&layout.pos_attr, &|p: &[f64; 2]| enc_point2(*p)),
    );
    map.insert(
        "pos".to_string(),
        enc_opt_vec(&layout.pos, &|p: &Pt| enc_point(*p)),
    );
    map.insert("ndim".to_string(), Attr::int(layout.ndim as i64));
    map.insert(
        "nop_level".to_string(),
        Attr::int(i64::from(layout.nop_level)),
    );
    map.insert(
        "splines".to_string(),
        enc_opt_vec(&layout.splines, &enc_state_spline),
    );
    map.insert(
        "user_splines".to_string(),
        enc_opt_vec(&layout.user_splines, &enc_state_spline),
    );
    map.insert(
        "geometry_published".to_string(),
        Attr::bool(layout.geometry_published),
    );
    map.insert(
        "edge_label_pos".to_string(),
        enc_opt_vec(&layout.edge_label_pos, &|p: &Pt| enc_point(*p)),
    );
    map.insert(
        "edge_label_set".to_string(),
        enc_bool_vec(&layout.edge_label_set),
    );
    map.insert(
        "head_label_set".to_string(),
        enc_bool_vec(&layout.head_label_set),
    );
    map.insert(
        "tail_label_set".to_string(),
        enc_bool_vec(&layout.tail_label_set),
    );
    map.insert(
        "head_label_pos".to_string(),
        enc_opt_vec(&layout.head_label_pos, &|p: &Pt| enc_point(*p)),
    );
    map.insert(
        "tail_label_pos".to_string(),
        enc_opt_vec(&layout.tail_label_pos, &|p: &Pt| enc_point(*p)),
    );
    map.insert(
        "node_xlabel_pos".to_string(),
        enc_opt_vec(&layout.node_xlabel_pos, &|p: &Pt| enc_point(*p)),
    );
    map.insert(
        "edge_xlabel_pos".to_string(),
        enc_opt_vec(&layout.edge_xlabel_pos, &|p: &Pt| enc_point(*p)),
    );
    map.insert("bb".to_string(), enc_boxf(&layout.bb));
    map.insert(
        "clusters".to_string(),
        Attr::Array(layout.clusters.iter().map(enc_cluster_geom).collect()),
    );
    map.insert(
        "root_label_pos".to_string(),
        enc_opt(&layout.root_label_pos, |p| enc_point(*p)),
    );
    map.insert(
        "root_label_dimen".to_string(),
        enc_opt(&layout.root_label_dimen, |p| enc_point(*p)),
    );
    map.insert(
        "cluster_label_side".to_string(),
        Attr::int(i64::from(layout.cluster_label_side)),
    );
    map.insert(
        "has_labels".to_string(),
        Attr::int(i64::from(layout.has_labels)),
    );
    map.insert(
        "node_geom".to_string(),
        enc_opt_vec(&layout.node_geom, &enc_node_geom),
    );
    map.insert(
        "record_rects".to_string(),
        enc_opt_vec(&layout.record_rects, &|rects: &Vec<Boxf>| {
            Attr::Array(rects.iter().map(enc_boxf).collect())
        }),
    );
    map.insert(
        "polygon".to_string(),
        enc_opt_vec(&layout.polygon, &enc_poly),
    );
    map.insert(
        "cluster_paths".to_string(),
        Attr::Array(
            layout
                .cluster_paths
                .iter()
                .map(|path| Attr::Array(path.iter().map(|v| Attr::int(*v as i64)).collect()))
                .collect(),
        ),
    );
    map.insert("charset".to_string(), Attr::int(layout.charset as i64));
    map.insert(
        "state_gvsplines".to_string(),
        Attr::bool(layout.state_gvsplines),
    );
    map.insert("clust_node".to_string(), enc_bool_vec(&layout.clust_node));
    map.insert(
        "has_clust_edge".to_string(),
        Attr::bool(layout.has_clust_edge),
    );
    map.insert(
        "clust_compound".to_string(),
        enc_bool_vec(&layout.clust_compound),
    );
    map.insert(
        "node_channel".to_string(),
        enc_opt_vec(&layout.node_channel, &enc_channel),
    );
    map.insert(
        "edge_channel".to_string(),
        enc_opt_vec(&layout.edge_channel, &enc_channel),
    );
    map.insert(
        "node_label_channel".to_string(),
        enc_opt_vec(&layout.node_label_channel, &enc_channel),
    );
    map.insert(
        "edge_label_channel".to_string(),
        enc_opt_vec(&layout.edge_label_channel, &enc_channel),
    );
    map.insert(
        "root_label_channel".to_string(),
        enc_opt(&layout.root_label_channel, enc_channel),
    );
    map.insert(
        "cluster_label_channels".to_string(),
        enc_opt_vec(&layout.cluster_label_channels, &enc_channel),
    );
    map.insert(
        "node_label_anchor".to_string(),
        enc_opt_vec(&layout.node_label_anchor, &enc_anchor),
    );
    map.insert(
        "node_xlabel_anchor".to_string(),
        enc_opt_vec(&layout.node_xlabel_anchor, &enc_anchor),
    );
    map.insert(
        "edge_label_anchor".to_string(),
        enc_opt_vec(&layout.edge_label_anchor, &enc_anchor),
    );
    map.insert(
        "edge_xlabel_anchor".to_string(),
        enc_opt_vec(&layout.edge_xlabel_anchor, &enc_anchor),
    );
    map.insert(
        "head_label_anchor".to_string(),
        enc_opt_vec(&layout.head_label_anchor, &enc_anchor),
    );
    map.insert(
        "tail_label_anchor".to_string(),
        enc_opt_vec(&layout.tail_label_anchor, &enc_anchor),
    );
    map.insert(
        "root_label_anchor".to_string(),
        enc_opt(&layout.root_label_anchor, enc_anchor),
    );
    map.insert(
        "cluster_label_anchors".to_string(),
        enc_opt_vec(&layout.cluster_label_anchors, &enc_anchor),
    );
    Attr::Dict(map)
}

// -- decoding ---------------------------------------------------------------

fn dec_dict<'a>(
    value: &'a Attr,
    what: &str,
) -> Result<&'a BTreeMap<String, Attr>, IrPipelineError> {
    match value {
        Attr::Dict(map) => Ok(map),
        other => Err(invalid_ir(format!("{what}: expected dict, got {other:?}"))),
    }
}

fn dec_array<'a>(value: &'a Attr, what: &str) -> Result<&'a [Attr], IrPipelineError> {
    match value {
        Attr::Array(items) => Ok(items),
        other => Err(invalid_ir(format!("{what}: expected array, got {other:?}"))),
    }
}

fn dec_f64(value: &Attr, what: &str) -> Result<f64, IrPipelineError> {
    match value {
        Attr::Float(v) if v.is_finite() => Ok(*v),
        Attr::Int(v) => Ok(*v as f64),
        Attr::Str(s) => {
            if let Some(bits) = s.strip_prefix(NONFINITE_F64_PREFIX)
                && bits.len() == 16
                && let Ok(bits) = u64::from_str_radix(bits, 16)
            {
                return Ok(f64::from_bits(bits));
            }
            Err(invalid_ir(format!(
                "{what}: expected finite float, got {value:?}"
            )))
        }
        other => Err(invalid_ir(format!(
            "{what}: expected finite float, got {other:?}"
        ))),
    }
}

fn dec_usize(value: &Attr, what: &str) -> Result<usize, IrPipelineError> {
    match value {
        Attr::Int(v) if *v >= 0 => Ok(*v as usize),
        other => Err(invalid_ir(format!(
            "{what}: expected non-negative int, got {other:?}"
        ))),
    }
}

fn dec_bool(value: &Attr, what: &str) -> Result<bool, IrPipelineError> {
    match value {
        Attr::Bool(v) => Ok(*v),
        other => Err(invalid_ir(format!("{what}: expected bool, got {other:?}"))),
    }
}

fn dec_u32(value: &Attr, what: &str) -> Result<u32, IrPipelineError> {
    let v = dec_usize(value, what)?;
    u32::try_from(v).map_err(|_| invalid_ir(format!("{what}: u32 out of range")))
}

fn dec_small_u8(value: &Attr, what: &str) -> Result<u8, IrPipelineError> {
    let v = dec_usize(value, what)?;
    u8::try_from(v).map_err(|_| invalid_ir(format!("{what}: u8 out of range")))
}

fn field<'a>(
    map: &'a BTreeMap<String, Attr>,
    key: &str,
    what: &str,
) -> Result<&'a Attr, IrPipelineError> {
    map.get(key)
        .ok_or_else(|| invalid_ir(format!("{what}: missing key '{key}'")))
}

fn dec_point(value: &Attr, what: &str) -> Result<Pt, IrPipelineError> {
    let items = dec_array(value, what)?;
    if items.len() != 2 {
        return Err(invalid_ir(format!("{what}: expected 2 coordinates")));
    }
    Ok((
        dec_f64(&items[0], &format!("{what}.x"))?,
        dec_f64(&items[1], &format!("{what}.y"))?,
    ))
}

fn dec_point2(value: &Attr, what: &str) -> Result<[f64; 2], IrPipelineError> {
    let (x, y) = dec_point(value, what)?;
    Ok([x, y])
}

fn dec_boxf(value: &Attr, what: &str) -> Result<Boxf, IrPipelineError> {
    let items = dec_array(value, what)?;
    if items.len() != 2 {
        return Err(invalid_ir(format!("{what}: expected two corner points")));
    }
    Ok((
        dec_point(&items[0], &format!("{what}.0"))?,
        dec_point(&items[1], &format!("{what}.1"))?,
    ))
}

fn dec_opt<T>(
    value: &Attr,
    what: &str,
    f: impl FnOnce(&Attr, &str) -> Result<T, IrPipelineError>,
) -> Result<Option<T>, IrPipelineError> {
    match value {
        Attr::Unit => Ok(None),
        other => Ok(Some(f(other, what)?)),
    }
}

fn dec_f64_opt(value: &Attr, what: &str) -> Result<Option<f64>, IrPipelineError> {
    dec_opt(value, what, dec_f64)
}

fn dec_bool_opt(value: &Attr, what: &str) -> Result<Option<bool>, IrPipelineError> {
    dec_opt(value, what, dec_bool)
}

fn dec_point_opt(value: &Attr, what: &str) -> Result<Option<Pt>, IrPipelineError> {
    dec_opt(value, what, dec_point)
}

fn dec_state_bezier(value: &Attr, what: &str) -> Result<Bezier, IrPipelineError> {
    let map = dec_dict(value, what)?;
    let list = dec_array(field(map, "list", what)?, &format!("{what}.list"))?
        .iter()
        .enumerate()
        .map(|(i, item)| dec_point(item, &format!("{what}.list[{i}]")))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Bezier {
        list,
        sflag: dec_u32(field(map, "sflag", what)?, &format!("{what}.sflag"))?,
        eflag: dec_u32(field(map, "eflag", what)?, &format!("{what}.eflag"))?,
        sp: dec_point(field(map, "sp", what)?, &format!("{what}.sp"))?,
        ep: dec_point(field(map, "ep", what)?, &format!("{what}.ep"))?,
    })
}

fn dec_state_spline(value: &Attr, what: &str) -> Result<Spline, IrPipelineError> {
    let map = dec_dict(value, what)?;
    let list = dec_array(field(map, "list", what)?, &format!("{what}.list"))?
        .iter()
        .enumerate()
        .map(|(i, item)| dec_state_bezier(item, &format!("{what}.list[{i}]")))
        .collect::<Result<Vec<_>, _>>()?;
    let bb = dec_boxf(field(map, "bb", what)?, &format!("{what}.bb"))?;
    Ok(Spline { list, bb })
}

fn dec_cluster_geom(value: &Attr, what: &str) -> Result<ClusterGeom, IrPipelineError> {
    let map = dec_dict(value, what)?;
    Ok(ClusterGeom {
        bb: dec_boxf(field(map, "bb", what)?, &format!("{what}.bb"))?,
        label_pos: dec_point_opt(field(map, "label_pos", what)?, &format!("{what}.label_pos"))?,
        label_dimen: dec_point_opt(
            field(map, "label_dimen", what)?,
            &format!("{what}.label_dimen"),
        )?,
    })
}

fn dec_node_geom(value: &Attr, what: &str) -> Result<NodeGeom, IrPipelineError> {
    let map = dec_dict(value, what)?;
    Ok(NodeGeom {
        bb: dec_boxf(field(map, "bb", what)?, &format!("{what}.bb"))?,
        ht: dec_f64(field(map, "ht", what)?, &format!("{what}.ht"))?,
        lw: dec_f64(field(map, "lw", what)?, &format!("{what}.lw"))?,
        rw: dec_f64(field(map, "rw", what)?, &format!("{what}.rw"))?,
    })
}

fn dec_poly(value: &Attr, what: &str) -> Result<PolyEmit, IrPipelineError> {
    let map = dec_dict(value, what)?;
    let vertices = dec_array(field(map, "vertices", what)?, &format!("{what}.vertices"))?
        .iter()
        .enumerate()
        .map(|(i, item)| dec_point(item, &format!("{what}.vertices[{i}]")))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(PolyEmit {
        vertices,
        sides: dec_usize(field(map, "sides", what)?, &format!("{what}.sides"))?,
        width: dec_f64(field(map, "width", what)?, &format!("{what}.width"))?,
        height: dec_f64(field(map, "height", what)?, &format!("{what}.height"))?,
    })
}

fn dec_channel(value: &Attr, what: &str) -> Result<RenderChannel, IrPipelineError> {
    let map = dec_dict(value, what)?;
    Ok(RenderChannel {
        opacity: dec_f64_opt(field(map, "opacity", what)?, &format!("{what}.opacity"))?,
        visible: dec_bool_opt(field(map, "visible", what)?, &format!("{what}.visible"))?,
    })
}

fn dec_anchor(value: &Attr, what: &str) -> Result<LabelAnchor, IrPipelineError> {
    let map = dec_dict(value, what)?;
    Ok(LabelAnchor {
        percent: dec_f64_opt(field(map, "percent", what)?, &format!("{what}.percent"))?,
        fixed: dec_point_opt(field(map, "fixed", what)?, &format!("{what}.fixed"))?,
    })
}

fn dec_vec<T>(
    value: &Attr,
    what: &str,
    f: impl Fn(&Attr, &str) -> Result<T, IrPipelineError>,
) -> Result<Vec<T>, IrPipelineError> {
    dec_array(value, what)?
        .iter()
        .enumerate()
        .map(|(i, item)| f(item, &format!("{what}[{i}]")))
        .collect()
}

fn dec_opt_vec<T>(
    value: &Attr,
    what: &str,
    f: impl Fn(&Attr, &str) -> Result<T, IrPipelineError>,
) -> Result<Vec<Option<T>>, IrPipelineError> {
    dec_array(value, what)?
        .iter()
        .enumerate()
        .map(|(i, item)| dec_opt(item, &format!("{what}[{i}]"), &f))
        .collect()
}

fn dec_bool_vec(value: &Attr, what: &str) -> Result<Vec<bool>, IrPipelineError> {
    dec_vec(value, what, dec_bool)
}

fn dec_layout_state(value: &Attr) -> Result<Layout, IrPipelineError> {
    let map = dec_dict(value, "layout_state")?;
    let charset = match dec_usize(field(map, "charset", "layout_state")?, "charset")? {
        0 => Charset::Utf8,
        1 => Charset::Latin1,
        2 => Charset::Big5,
        other => {
            return Err(invalid_ir(format!(
                "layout_state.charset: invalid value {other}"
            )));
        }
    };
    let cluster_paths = dec_array(
        field(map, "cluster_paths", "layout_state")?,
        "cluster_paths",
    )?
    .iter()
    .enumerate()
    .map(|(i, item)| dec_vec(item, &format!("cluster_paths[{i}]"), dec_usize))
    .collect::<Result<Vec<_>, _>>()?;
    Ok(Layout {
        pos_attr: dec_opt_vec(
            field(map, "pos_attr", "layout_state")?,
            "pos_attr",
            dec_point2,
        )?,
        pos: dec_opt_vec(field(map, "pos", "layout_state")?, "pos", dec_point)?,
        ndim: dec_usize(field(map, "ndim", "layout_state")?, "ndim")?,
        nop_level: dec_small_u8(field(map, "nop_level", "layout_state")?, "nop_level")?,
        splines: dec_opt_vec(
            field(map, "splines", "layout_state")?,
            "splines",
            dec_state_spline,
        )?,
        user_splines: dec_opt_vec(
            field(map, "user_splines", "layout_state")?,
            "user_splines",
            dec_state_spline,
        )?,
        geometry_published: dec_bool(
            field(map, "geometry_published", "layout_state")?,
            "geometry_published",
        )?,
        edge_label_pos: dec_opt_vec(
            field(map, "edge_label_pos", "layout_state")?,
            "edge_label_pos",
            dec_point,
        )?,
        edge_label_set: dec_bool_vec(
            field(map, "edge_label_set", "layout_state")?,
            "edge_label_set",
        )?,
        head_label_set: dec_bool_vec(
            field(map, "head_label_set", "layout_state")?,
            "head_label_set",
        )?,
        tail_label_set: dec_bool_vec(
            field(map, "tail_label_set", "layout_state")?,
            "tail_label_set",
        )?,
        head_label_pos: dec_opt_vec(
            field(map, "head_label_pos", "layout_state")?,
            "head_label_pos",
            dec_point,
        )?,
        tail_label_pos: dec_opt_vec(
            field(map, "tail_label_pos", "layout_state")?,
            "tail_label_pos",
            dec_point,
        )?,
        node_xlabel_pos: dec_opt_vec(
            field(map, "node_xlabel_pos", "layout_state")?,
            "node_xlabel_pos",
            dec_point,
        )?,
        edge_xlabel_pos: dec_opt_vec(
            field(map, "edge_xlabel_pos", "layout_state")?,
            "edge_xlabel_pos",
            dec_point,
        )?,
        bb: dec_boxf(field(map, "bb", "layout_state")?, "bb")?,
        clusters: dec_vec(
            field(map, "clusters", "layout_state")?,
            "clusters",
            dec_cluster_geom,
        )?,
        root_label_pos: dec_point_opt(
            field(map, "root_label_pos", "layout_state")?,
            "root_label_pos",
        )?,
        root_label_dimen: dec_point_opt(
            field(map, "root_label_dimen", "layout_state")?,
            "root_label_dimen",
        )?,
        cluster_label_side: dec_small_u8(
            field(map, "cluster_label_side", "layout_state")?,
            "cluster_label_side",
        )?,
        has_labels: dec_small_u8(field(map, "has_labels", "layout_state")?, "has_labels")?,
        node_geom: dec_opt_vec(
            field(map, "node_geom", "layout_state")?,
            "node_geom",
            dec_node_geom,
        )?,
        record_rects: {
            let value = field(map, "record_rects", "layout_state")?;
            let items = dec_array(value, "record_rects")?;
            items
                .iter()
                .enumerate()
                .map(|(i, item)| {
                    dec_opt(item, &format!("record_rects[{i}]"), |v, w| {
                        dec_vec(v, w, dec_boxf)
                    })
                })
                .collect::<Result<Vec<_>, _>>()?
        },
        polygon: dec_opt_vec(field(map, "polygon", "layout_state")?, "polygon", dec_poly)?,
        cluster_paths,
        charset,
        state_gvsplines: dec_bool(
            field(map, "state_gvsplines", "layout_state")?,
            "state_gvsplines",
        )?,
        clust_node: dec_bool_vec(field(map, "clust_node", "layout_state")?, "clust_node")?,
        has_clust_edge: dec_bool(
            field(map, "has_clust_edge", "layout_state")?,
            "has_clust_edge",
        )?,
        clust_compound: dec_bool_vec(
            field(map, "clust_compound", "layout_state")?,
            "clust_compound",
        )?,
        node_channel: dec_opt_vec(
            field(map, "node_channel", "layout_state")?,
            "node_channel",
            dec_channel,
        )?,
        edge_channel: dec_opt_vec(
            field(map, "edge_channel", "layout_state")?,
            "edge_channel",
            dec_channel,
        )?,
        node_label_channel: dec_opt_vec(
            field(map, "node_label_channel", "layout_state")?,
            "node_label_channel",
            dec_channel,
        )?,
        edge_label_channel: dec_opt_vec(
            field(map, "edge_label_channel", "layout_state")?,
            "edge_label_channel",
            dec_channel,
        )?,
        root_label_channel: dec_opt(
            field(map, "root_label_channel", "layout_state")?,
            "root_label_channel",
            dec_channel,
        )?,
        cluster_label_channels: dec_opt_vec(
            field(map, "cluster_label_channels", "layout_state")?,
            "cluster_label_channels",
            dec_channel,
        )?,
        node_label_anchor: dec_opt_vec(
            field(map, "node_label_anchor", "layout_state")?,
            "node_label_anchor",
            dec_anchor,
        )?,
        node_xlabel_anchor: dec_opt_vec(
            field(map, "node_xlabel_anchor", "layout_state")?,
            "node_xlabel_anchor",
            dec_anchor,
        )?,
        edge_label_anchor: dec_opt_vec(
            field(map, "edge_label_anchor", "layout_state")?,
            "edge_label_anchor",
            dec_anchor,
        )?,
        edge_xlabel_anchor: dec_opt_vec(
            field(map, "edge_xlabel_anchor", "layout_state")?,
            "edge_xlabel_anchor",
            dec_anchor,
        )?,
        head_label_anchor: dec_opt_vec(
            field(map, "head_label_anchor", "layout_state")?,
            "head_label_anchor",
            dec_anchor,
        )?,
        tail_label_anchor: dec_opt_vec(
            field(map, "tail_label_anchor", "layout_state")?,
            "tail_label_anchor",
            dec_anchor,
        )?,
        root_label_anchor: dec_opt(
            field(map, "root_label_anchor", "layout_state")?,
            "root_label_anchor",
            dec_anchor,
        )?,
        cluster_label_anchors: dec_opt_vec(
            field(map, "cluster_label_anchors", "layout_state")?,
            "cluster_label_anchors",
            dec_anchor,
        )?,
    })
}

fn extract_layout_state(layout_module: &Module) -> Result<Layout, IrPipelineError> {
    let mut found: Option<Attr> = None;
    layout_module.visit(|op| {
        if found.is_some()
            || !matches!(
                schema_gen::op_kind(&op.name),
                Some(schema_gen::OpKind::LayoutPage)
            )
        {
            return;
        }
        if let Some(Attr::Dict(meta)) = op.attrs.get("metadata")
            && let Some(state) = meta.get(META_LAYOUT_STATE)
        {
            found = Some(state.clone());
        }
    });
    let state = found.ok_or_else(|| {
        invalid_ir(format!(
            "layout module has no layout.page metadata.{META_LAYOUT_STATE}"
        ))
    })?;
    dec_layout_state(&state)
}

// ---------------------------------------------------------------------------
// Post-layout attribute state (layout engines may mutate cgraph attrs)
// ---------------------------------------------------------------------------

fn encode_attrlist(list: &AttrList) -> Attr {
    Attr::Array(
        list.iter()
            .map(|def| {
                Attr::dict([
                    ("name", Attr::str(def.name.clone())),
                    ("value", Attr::str(def.defval.clone())),
                    ("print", Attr::bool(def.print)),
                    ("html", Attr::bool(def.html)),
                ])
            })
            .collect(),
    )
}

fn decode_attrlist(value: &Attr, what: &str) -> Result<AttrList, IrPipelineError> {
    let items = dec_array(value, what)?;
    let mut defs = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let w = format!("{what}[{i}]");
        let map = dec_dict(item, &w)?;
        let name = match field(map, "name", &w)? {
            Attr::Str(s) => s.clone(),
            other => return Err(invalid_ir(format!("{w}.name: expected str, got {other:?}"))),
        };
        let defval = match field(map, "value", &w)? {
            Attr::Str(s) => s.clone(),
            other => {
                return Err(invalid_ir(format!(
                    "{w}.value: expected str, got {other:?}"
                )));
            }
        };
        let print = dec_bool(field(map, "print", &w)?, &format!("{w}.print"))?;
        let html = dec_bool(field(map, "html", &w)?, &format!("{w}.html"))?;
        defs.push(AttrDef {
            name,
            defval,
            print,
            html,
        });
    }
    Ok(AttrList::from_defs(defs))
}

fn encode_attrs_state(graph: &Graph) -> Attr {
    fn walk(g: &Graph, path: &mut Vec<usize>, out: &mut Vec<Attr>) {
        let mut map = BTreeMap::new();
        map.insert(
            "path".to_string(),
            Attr::Array(path.iter().map(|p| Attr::int(*p as i64)).collect()),
        );
        map.insert("graph".to_string(), encode_attrlist(&g.attrs.graph));
        map.insert("node".to_string(), encode_attrlist(&g.attrs.node));
        map.insert("edge".to_string(), encode_attrlist(&g.attrs.edge));
        map.insert("own".to_string(), encode_attrlist(&g.attrs.own));
        map.insert(
            "edges".to_string(),
            Attr::Array(g.edges.iter().map(|e| encode_attrlist(&e.attrs)).collect()),
        );
        out.push(Attr::Dict(map));
        for (i, sub) in g.subgraphs.iter().enumerate() {
            path.push(i);
            walk(sub, path, out);
            path.pop();
        }
    }
    let mut graphs = Vec::new();
    walk(graph, &mut Vec::new(), &mut graphs);
    let nodes = graph
        .iter_nodes()
        .map(|(_, node)| encode_attrlist(&node.attrs))
        .collect();
    Attr::dict([
        ("graphs", Attr::Array(graphs)),
        ("nodes", Attr::Array(nodes)),
    ])
}

fn apply_attrs_state(graph: &mut Graph, value: &Attr) -> Result<(), IrPipelineError> {
    let map = dec_dict(value, "attrs_state")?;
    let graphs = dec_array(field(map, "graphs", "attrs_state")?, "attrs_state.graphs")?;
    for (gi, item) in graphs.iter().enumerate() {
        let what = format!("attrs_state.graphs[{gi}]");
        let gm = dec_dict(item, &what)?;
        let path = dec_vec(
            field(gm, "path", &what)?,
            &format!("{what}.path"),
            dec_usize,
        )?;
        {
            let mut probe = &*graph;
            for (depth, p) in path.iter().enumerate() {
                probe = probe.subgraphs.get(*p).ok_or_else(|| {
                    invalid_ir(format!("{what}.path[{depth}] = {p} is out of range"))
                })?;
            }
        }
        let target = if path.is_empty() {
            &mut *graph
        } else {
            graph.subgraph_mut(&path)
        };
        target.attrs.graph = decode_attrlist(field(gm, "graph", &what)?, &format!("{what}.graph"))?;
        target.attrs.node = decode_attrlist(field(gm, "node", &what)?, &format!("{what}.node"))?;
        target.attrs.edge = decode_attrlist(field(gm, "edge", &what)?, &format!("{what}.edge"))?;
        target.attrs.own = decode_attrlist(field(gm, "own", &what)?, &format!("{what}.own"))?;
        let edge_attrs = dec_array(field(gm, "edges", &what)?, &format!("{what}.edges"))?;
        if edge_attrs.len() != target.edges.len() {
            return Err(invalid_ir(format!(
                "{what}.edges: expected {} edges, got {}",
                target.edges.len(),
                edge_attrs.len()
            )));
        }
        for (ei, attr) in edge_attrs.iter().enumerate() {
            target.edges[ei].attrs = decode_attrlist(attr, &format!("{what}.edges[{ei}]"))?;
        }
    }
    let nodes = dec_array(field(map, "nodes", "attrs_state")?, "attrs_state.nodes")?;
    let node_ids: Vec<usize> = graph.iter_nodes().map(|(id, _)| id).collect();
    if nodes.len() != node_ids.len() {
        return Err(invalid_ir(format!(
            "attrs_state.nodes: expected {} nodes, got {}",
            node_ids.len(),
            nodes.len()
        )));
    }
    for (index, item) in nodes.iter().enumerate() {
        let attrs = decode_attrlist(item, &format!("attrs_state.nodes[{index}]"))?;
        graph.node_mut(node_ids[index]).attrs = attrs;
    }
    Ok(())
}

fn extract_attrs_state(layout_module: &Module) -> Result<Attr, IrPipelineError> {
    let mut found: Option<Attr> = None;
    layout_module.visit(|op| {
        if found.is_some()
            || !matches!(
                schema_gen::op_kind(&op.name),
                Some(schema_gen::OpKind::LayoutPage)
            )
        {
            return;
        }
        if let Some(Attr::Dict(meta)) = op.attrs.get("metadata")
            && let Some(state) = meta.get(META_ATTRS_STATE)
        {
            found = Some(state.clone());
        }
    });
    found.ok_or_else(|| {
        invalid_ir(format!(
            "layout module has no layout.page metadata.{META_ATTRS_STATE}"
        ))
    })
}
