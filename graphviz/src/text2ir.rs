//! Unified text2ir facade for DOT and future drawing frontends.
//!
//! This module is the single high-level entry point over
//! [`drawing_ir::FrontendRegistry`]:
//!
//! - built-in DOT frontend registration (id `dot`, aliases `graphviz`/`gv`);
//! - custom registries/frontends can be passed through
//!   [`parse_text_with_registry`] / [`render_text_with_registry`] (a frontend
//!   only needs to implement [`drawing_ir::TextFrontend`]);
//! - Markdown code-fence extraction (```dot, ```graphviz, ```gv, ```diamond,
//!   ...) with registry alias normalization and deterministic behavior;
//! - structured errors carrying `frontend`, `message`, `span` and `code`; and
//! - rendering to SVG: DOT runs the full Text -> Drawing IR -> LayoutIR ->
//!   DrawIR/SceneIR pipeline (rich parity by default, optional DrawIR
//!   backend), while other frontends are parsed/verified by the registry and
//!   rendered from their DrawIR/SceneIR module by the shared zero-dependency
//!   renderer.
//!
//! Formatting differences (DOT facade default vs DrawIR backend):
//! the default DOT path emits the byte-compatible Graphviz 16.1.3 rich SVG
//! (`SvgRenderBackend::RichParity`).  Selecting `SvgRenderBackend::DrawIr`
//! renders the materialized `draw.scene`/`draw.page` through
//! `drawing_ir::render_svg_str`, which produces valid SVG with DrawIR markup
//! and formatting (no Graphviz XML prologue/DOCTYPE/page transform, DrawIR
//! ids/classes, default left text anchors, normalized style output).  The two
//! backends share the same verified IR artifacts but are not byte-identical;
//! default DOT output remains unchanged.
//!
//! External frontend names (`d2`/`d2lang`, `mermaid`/`mmd`,
//! `plantuml`/`puml`, `penrose`/`pen`/`penrose-dsl`,
//! `paperdraw`/`pdraw`, `textusm`/`usm`) resolve to the compiled adapter for
//! their opt-in Cargo feature and render through the frontend's shared
//! DrawIR/SVG materializer (`frontends::render_module_svg`).  Recognized names
//! whose feature is not compiled return a structured `unsupported_frontend`
//! error; no stub implementation is fabricated here.
//!
//! Wasm size-budget path: in `wasm32` builds the default `render_text`
//! convenience keeps the same facade contract (fences, alias/reserved
//! routing, structured errors, byte-identical rich SVG for DOT) but routes
//! DOT through the already-linked cgraph parser/layout/rich renderer instead
//! of instantiating the full Drawing IR pipeline + DrawIR SVG renderer, which
//! would blow the wasm size budget.  When an external text feature is
//! compiled in, wasm routes that frontend through the same shared renderer
//! as native builds; the default wasm build remains dot-only.  Native builds use the full
//! registry/IR-pipeline/DrawIR-backend facade; `render_text_with_registry`
//! and `parse_text` remain the full custom-frontend APIs.

#![allow(
    clippy::result_large_err,
    reason = "structured facade errors carry frontend/message/span/code; the cold error path is not hot"
)]

use crate::ir_frontend::register_dot_frontend;
use crate::ir_pipeline::{
    DotIrOptions, IrPipelineError, SvgRenderBackend, render_dot_via_ir_with_options,
    render_drawir_module,
};
use drawing_ir::{FrontendError, FrontendOptions, FrontendRegistry, Module, Span, TextFrontend};
use std::fmt;

/// Canonical id of the built-in DOT frontend.
pub const DOT_FRONTEND: &str = "dot";

/// Reserved external frontend names: (canonical id, accepted aliases).
///
/// These are routed (recognized) but not compiled until a real adapter is
/// registered in the registry; resolving one without a registered adapter
/// fails with [`ERROR_UNSUPPORTED_FRONTEND`].
pub const RESERVED_FRONTEND_ALIASES: &[(&str, &[&str])] = &[
    ("d2", &["d2", "d2lang", "d2-lang"]),
    ("mermaid", &["mermaid", "mmd"]),
    ("plantuml", &["plantuml", "puml"]),
    ("penrose", &["penrose", "pen", "penrose-dsl"]),
    ("paperdraw", &["paperdraw", "pdraw", "paper-draw"]),
    ("textusm", &["textusm", "usm", "text-usm"]),
];

/// Error code: frontend name is unknown (not registered and not reserved).
pub const ERROR_UNKNOWN_FRONTEND: &str = "unknown_frontend";
/// Error code: frontend is recognized/reserved but no adapter is compiled in.
pub const ERROR_UNSUPPORTED_FRONTEND: &str = "unsupported_frontend";
/// Error code: frontend rejected the input (syntax error / invalid IR).
pub const ERROR_PARSE: &str = "parse_error";
/// Error code: shared pipeline stage failed (layout/artifact/option failure).
pub const ERROR_PIPELINE: &str = "pipeline_error";
/// Error code: SVG rendering failed.
pub const ERROR_RENDER: &str = "render_error";
/// Error code: malformed/unterminated Markdown code fence.
pub const ERROR_INVALID_FENCE: &str = "invalid_fence";

/// Structured facade failure.  Every variant carries the frontend involved,
/// a human message, an optional source span and a stable machine code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Text2IrError {
    pub frontend: String,
    pub message: String,
    pub span: Option<Span>,
    pub code: &'static str,
}

impl Text2IrError {
    pub fn new(
        frontend: impl Into<String>,
        code: &'static str,
        message: impl Into<String>,
    ) -> Self {
        Text2IrError {
            frontend: frontend.into(),
            message: message.into(),
            span: None,
            code,
        }
    }

    pub fn at(
        frontend: impl Into<String>,
        code: &'static str,
        message: impl Into<String>,
        span: Span,
    ) -> Self {
        Text2IrError {
            frontend: frontend.into(),
            message: message.into(),
            span: Some(span),
            code,
        }
    }
}

impl fmt::Display for Text2IrError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:", self.frontend)?;
        if let Some(span) = &self.span {
            write!(f, "{}:{}:", span.line, span.column)?;
        }
        write!(f, " [{}] {}", self.code, self.message)
    }
}

impl std::error::Error for Text2IrError {}

/// A Markdown fenced code block extracted from a source string.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fence<'a> {
    /// Language/info token after the opening fence (empty when omitted).
    pub info: &'a str,
    /// Source between the opening and closing fence lines.
    pub body: &'a str,
    /// Number of source lines before `body` (offset added to spans).
    pub line_offset: u32,
}

/// Facade options for parsing and rendering text frontends.
#[derive(Clone, Debug, PartialEq)]
pub struct Text2IrOptions {
    /// Per-frontend parse options (deterministic/strict).
    pub frontend_options: FrontendOptions,
    /// Strip a Markdown code fence if present (default true).
    pub strip_fences: bool,
    /// Layout engine used by the DOT frontend route (default `dot`).
    pub engine: String,
    /// Enable per-subgraph layout engine selection for DOT (default off).
    pub subgraph_layouts: bool,
    /// Emit inline SVG (no XML declaration) when supported by the backend.
    pub inline_svg: bool,
    /// SVG backend used by the DOT route (default rich parity).
    pub render_backend: SvgRenderBackend,
}

impl Default for Text2IrOptions {
    fn default() -> Self {
        Text2IrOptions {
            frontend_options: FrontendOptions::default(),
            strip_fences: true,
            engine: "dot".to_string(),
            subgraph_layouts: false,
            inline_svg: false,
            render_backend: SvgRenderBackend::RichParity,
        }
    }
}

impl Text2IrOptions {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_frontend_options(mut self, options: FrontendOptions) -> Self {
        self.frontend_options = options;
        self
    }

    pub fn with_strip_fences(mut self, enabled: bool) -> Self {
        self.strip_fences = enabled;
        self
    }

    pub fn with_engine(mut self, engine: impl Into<String>) -> Self {
        self.engine = engine.into();
        self
    }

    pub fn with_subgraph_layouts(mut self, enabled: bool) -> Self {
        self.subgraph_layouts = enabled;
        self
    }

    pub fn with_inline_svg(mut self, enabled: bool) -> Self {
        self.inline_svg = enabled;
        self
    }

    pub fn with_render_backend(mut self, backend: SvgRenderBackend) -> Self {
        self.render_backend = backend;
        self
    }
}

/// The result of rendering a source string through the facade.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenderedText {
    /// Canonical id of the frontend that handled the source.
    pub frontend: String,
    /// Rendered SVG document.
    pub svg: String,
}

/// Register the built-in frontends in `registry`: `dot` plus every external
/// frontend whose Cargo feature is compiled into this build.
pub fn register_builtin_frontends(registry: &mut FrontendRegistry) -> Result<(), FrontendError> {
    register_dot_frontend(registry)?;
    #[cfg(feature = "text-d2")]
    crate::frontends::d2::register_d2(registry)?;
    #[cfg(feature = "text-mermaid")]
    crate::frontends::mermaid::register_mermaid_frontend(registry)?;
    #[cfg(feature = "text-paperdraw")]
    crate::frontends::paperdraw::register_paperdraw(registry)?;
    #[cfg(feature = "text-penrose")]
    crate::frontends::penrose::register_penrose(registry)?;
    #[cfg(feature = "text-plantuml")]
    crate::frontends::plantuml::register_plantuml(registry)?;
    #[cfg(feature = "text-textusm")]
    crate::frontends::textusm::register_textusm_frontend(registry)?;
    Ok(())
}

/// Build the default registry with all built-in frontends registered.
pub fn default_registry() -> FrontendRegistry {
    let mut registry = FrontendRegistry::new();
    let registered = register_builtin_frontends(&mut registry);
    debug_assert!(
        registered.is_ok(),
        "built-in frontend registration failed: {registered:?}"
    );
    registry
}

/// Resolve a reserved external frontend name/alias to its canonical id.
pub fn reserved_frontend_canonical(name: &str) -> Option<&'static str> {
    let key = name.trim();
    if key.is_empty() {
        return None;
    }
    RESERVED_FRONTEND_ALIASES
        .iter()
        .find_map(|(canonical, aliases)| {
            if canonical.eq_ignore_ascii_case(key)
                || aliases.iter().any(|alias| alias.eq_ignore_ascii_case(key))
            {
                Some(*canonical)
            } else {
                None
            }
        })
}

/// Extract the first Markdown fenced code block from `source`.
///
/// Returns `Ok(None)` when no fence line is present.  Leading/trailing prose
/// around the block is ignored.  A fence opens with a line whose first
/// non-whitespace run is at least three backticks (optionally followed by an
/// info/language token) and closes with a line containing only a run of
/// backticks at least as long as the opening run.  Unterminated fences return
/// [`ERROR_INVALID_FENCE`] with the opening line span.
pub fn extract_fence(source: &str) -> Result<Option<Fence<'_>>, Text2IrError> {
    extract_fence_with_frontend(source, "")
}

#[derive(Clone, Copy)]
struct FenceOpen<'a> {
    run_len: usize,
    body_start: usize,
    line: u32,
    column: u32,
    info: &'a str,
}

fn extract_fence_with_frontend<'a>(
    source: &'a str,
    fallback_frontend: &str,
) -> Result<Option<Fence<'a>>, Text2IrError> {
    let mut offset = 0usize;
    let mut line_no = 0u32;
    let mut open: Option<FenceOpen<'a>> = None;
    for segment in source.split_inclusive('\n') {
        line_no += 1;
        let line_offset = offset;
        offset += segment.len();
        let line = segment.strip_suffix('\n').unwrap_or(segment);
        let line = line.strip_suffix('\r').unwrap_or(line);
        let trimmed_start = line.trim_start();
        let indent = line.len() - trimmed_start.len();
        let run = trimmed_start.bytes().take_while(|&b| b == b'`').count();
        if run < 3 {
            continue;
        }
        let rest = &trimmed_start[run..];
        match open {
            None => {
                let info = rest.split_whitespace().next().unwrap_or("");
                open = Some(FenceOpen {
                    run_len: run,
                    body_start: offset,
                    line: line_no,
                    column: (indent + 1) as u32,
                    info,
                });
            }
            Some(current) => {
                if run >= current.run_len && rest.trim().is_empty() {
                    return Ok(Some(Fence {
                        info: current.info,
                        body: &source[current.body_start..line_offset],
                        line_offset: current.line,
                    }));
                }
            }
        }
    }
    if let Some(current) = open {
        let frontend = if current.info.is_empty() {
            fallback_frontend.to_string()
        } else {
            current.info.to_string()
        };
        return Err(Text2IrError::at(
            frontend,
            ERROR_INVALID_FENCE,
            "unterminated Markdown code fence",
            Span {
                file: None,
                line: current.line,
                column: current.column,
            },
        ));
    }
    Ok(None)
}

struct PreparedInput<'a> {
    canonical: String,
    body: &'a str,
    line_offset: u32,
}

fn available_frontends(registry: &FrontendRegistry) -> String {
    let available = registry.canonical_ids();
    if available.is_empty() {
        "<none>".to_string()
    } else {
        available.join(", ")
    }
}

fn prepare_input<'a>(
    registry: &FrontendRegistry,
    requested: &str,
    source: &'a str,
    options: &Text2IrOptions,
) -> Result<PreparedInput<'a>, Text2IrError> {
    let fence = if options.strip_fences {
        extract_fence_with_frontend(source, requested)?
    } else {
        None
    };
    let (fence_info, body, line_offset) = match fence {
        Some(fence) => (fence.info, fence.body, fence.line_offset),
        None => ("", source, 0),
    };
    let effective = if fence_info.trim().is_empty() {
        requested
    } else {
        fence_info
    };
    let effective = effective.trim();
    if effective.is_empty() {
        return Err(Text2IrError::new(
            "",
            ERROR_UNKNOWN_FRONTEND,
            format!(
                "frontend name must not be empty; available: {}",
                available_frontends(registry)
            ),
        ));
    }
    if let Some(frontend) = registry.resolve(effective) {
        return Ok(PreparedInput {
            canonical: frontend.id().to_string(),
            body,
            line_offset,
        });
    }
    if let Some(canonical) = reserved_frontend_canonical(effective) {
        return Err(Text2IrError::new(
            canonical,
            ERROR_UNSUPPORTED_FRONTEND,
            format!(
                "frontend '{effective}' is recognized but not compiled in this build; available: {}",
                available_frontends(registry)
            ),
        ));
    }
    Err(Text2IrError::new(
        effective,
        ERROR_UNKNOWN_FRONTEND,
        format!(
            "unknown text2ir frontend '{effective}'; available: {}",
            available_frontends(registry)
        ),
    ))
}

fn adjust_span(span: Option<Span>, line_offset: u32) -> Option<Span> {
    span.map(|mut span| {
        if line_offset > 0 {
            span.line = span.line.saturating_add(line_offset);
        }
        span
    })
}

fn map_frontend_error(err: FrontendError, frontend: &str, line_offset: u32) -> Text2IrError {
    let error_frontend = if err.frontend.trim().is_empty() {
        frontend.to_string()
    } else {
        err.frontend
    };
    Text2IrError {
        frontend: error_frontend,
        message: err.message,
        span: adjust_span(err.span, line_offset),
        code: ERROR_PARSE,
    }
}

fn map_pipeline_error(err: IrPipelineError, frontend: &str, line_offset: u32) -> Text2IrError {
    match err {
        IrPipelineError::Frontend(frontend_err) => {
            map_frontend_error(frontend_err, frontend, line_offset)
        }
        IrPipelineError::Render { message } => Text2IrError::new(frontend, ERROR_RENDER, message),
        other => Text2IrError::new(frontend, ERROR_PIPELINE, other.to_string()),
    }
}

fn map_render_frontend_error(err: FrontendError, frontend: &str, line_offset: u32) -> Text2IrError {
    let error_frontend = if err.frontend.trim().is_empty() {
        frontend.to_string()
    } else {
        err.frontend
    };
    Text2IrError {
        frontend: error_frontend,
        message: err.message,
        span: adjust_span(err.span, line_offset),
        code: ERROR_RENDER,
    }
}

fn render_module_svg_by_frontend(
    frontend_id: &str,
    module: &Module,
    inline_svg: bool,
) -> Option<Result<String, FrontendError>> {
    #[cfg(any(
        feature = "text-plantuml",
        feature = "text-mermaid",
        feature = "text-d2",
        feature = "text-paperdraw",
        feature = "text-penrose",
        feature = "text-textusm"
    ))]
    {
        crate::frontends::render_module_svg(frontend_id, module, inline_svg)
    }
    #[cfg(not(any(
        feature = "text-plantuml",
        feature = "text-mermaid",
        feature = "text-d2",
        feature = "text-paperdraw",
        feature = "text-penrose",
        feature = "text-textusm"
    )))]
    {
        let _ = (frontend_id, module, inline_svg);
        None
    }
}

/// Parse `source` with `frontend` using the built-in registry.
pub fn parse_text(
    frontend: &str,
    source: &str,
    options: &Text2IrOptions,
) -> Result<Module, Text2IrError> {
    let registry = default_registry();
    parse_text_with_registry(&registry, frontend, source, options)
}

/// Parse `source` with `frontend` using a caller-provided registry.
///
/// The selected frontend is resolved via the registry (canonical id or
/// alias); its output is verified by [`FrontendRegistry::parse`] before being
/// returned.
pub fn parse_text_with_registry(
    registry: &FrontendRegistry,
    frontend: &str,
    source: &str,
    options: &Text2IrOptions,
) -> Result<Module, Text2IrError> {
    let prepared = prepare_input(registry, frontend, source, options)?;
    registry
        .parse(
            &prepared.canonical,
            prepared.body,
            &options.frontend_options,
        )
        .map_err(|err| map_frontend_error(err, &prepared.canonical, prepared.line_offset))
}

/// Parse and render `source` to SVG using the built-in registry.
#[cfg(not(target_family = "wasm"))]
pub fn render_text(
    frontend: &str,
    source: &str,
    options: &Text2IrOptions,
) -> Result<RenderedText, Text2IrError> {
    let registry = default_registry();
    render_text_with_registry(&registry, frontend, source, options)
}

/// Parse and render `source` to SVG using the built-in dot route.
///
/// On wasm32 this keeps the facade contract and byte-identical rich SVG output
/// while avoiding linking the full registry/DOT-IR/DrawIR-SVG stack (see the
/// module docs).
#[cfg(target_family = "wasm")]
pub fn render_text(
    frontend: &str,
    source: &str,
    options: &Text2IrOptions,
) -> Result<RenderedText, Text2IrError> {
    render_text_wasm(frontend, source, options)
}

#[cfg(all(
    any(target_family = "wasm", test),
    not(any(
        feature = "text-plantuml",
        feature = "text-mermaid",
        feature = "text-d2",
        feature = "text-paperdraw",
        feature = "text-penrose",
        feature = "text-textusm"
    ))
))]
fn wasm_available_frontends() -> &'static str {
    "dot"
}

#[cfg(all(
    any(target_family = "wasm", test),
    any(
        feature = "text-plantuml",
        feature = "text-mermaid",
        feature = "text-d2",
        feature = "text-paperdraw",
        feature = "text-penrose",
        feature = "text-textusm"
    )
))]
fn wasm_available_frontends() -> String {
    let mut ids = vec!["dot"];
    ids.extend(crate::frontends::compiled_external_frontend_ids());
    ids.sort_unstable();
    ids.join(", ")
}

#[cfg(all(
    any(target_family = "wasm", test),
    any(
        feature = "text-plantuml",
        feature = "text-mermaid",
        feature = "text-d2",
        feature = "text-paperdraw",
        feature = "text-penrose",
        feature = "text-textusm"
    )
))]
fn render_text_wasm_compiled_external(
    effective: &str,
    body: &str,
    options: &Text2IrOptions,
    line_offset: u32,
) -> Option<Result<RenderedText, Text2IrError>> {
    let registry = default_registry();
    let frontend = registry.resolve(effective)?;
    let canonical = frontend.id().to_string();
    if canonical == DOT_FRONTEND {
        return None;
    }
    let result = registry
        .parse(&canonical, body, &options.frontend_options)
        .map_err(|err| map_frontend_error(err, &canonical, line_offset))
        .and_then(|module| {
            match crate::frontends::render_module_svg(&canonical, &module, options.inline_svg) {
                Some(Ok(svg)) => Ok(svg),
                Some(Err(err)) => Err(map_render_frontend_error(err, &canonical, line_offset)),
                None => Err(Text2IrError::new(
                    &canonical,
                    ERROR_UNSUPPORTED_FRONTEND,
                    format!(
                        "frontend '{canonical}' has no shared wasm renderer in this build; available: {}",
                        wasm_available_frontends()
                    ),
                )),
            }
        })
        .map(|svg| RenderedText {
            frontend: canonical,
            svg,
        });
    Some(result)
}

#[cfg(any(target_family = "wasm", test))]
fn render_text_wasm(
    frontend: &str,
    source: &str,
    options: &Text2IrOptions,
) -> Result<RenderedText, Text2IrError> {
    let fence = if options.strip_fences {
        extract_fence_with_frontend(source, frontend)?
    } else {
        None
    };
    let (fence_info, body, line_offset) = match fence {
        Some(fence) => (fence.info, fence.body, fence.line_offset),
        None => ("", source, 0),
    };
    let effective = if fence_info.trim().is_empty() {
        frontend
    } else {
        fence_info
    };
    let effective = effective.trim();
    if effective.is_empty() {
        return Err(Text2IrError::new(
            "",
            ERROR_UNKNOWN_FRONTEND,
            format!(
                "frontend name must not be empty; available: {}",
                wasm_available_frontends()
            ),
        ));
    }
    let is_dot = effective.eq_ignore_ascii_case("dot")
        || effective.eq_ignore_ascii_case("graphviz")
        || effective.eq_ignore_ascii_case("gv");
    if !is_dot {
        #[cfg(any(
            feature = "text-plantuml",
            feature = "text-mermaid",
            feature = "text-d2",
            feature = "text-paperdraw",
            feature = "text-penrose",
            feature = "text-textusm"
        ))]
        if let Some(result) =
            render_text_wasm_compiled_external(effective, body, options, line_offset)
        {
            return result;
        }
        if let Some(canonical) = reserved_frontend_canonical(effective) {
            return Err(Text2IrError::new(
                canonical,
                ERROR_UNSUPPORTED_FRONTEND,
                format!(
                    "frontend '{effective}' is recognized but not compiled in this build; available: {}",
                    wasm_available_frontends()
                ),
            ));
        }
        return Err(Text2IrError::new(
            effective,
            ERROR_UNKNOWN_FRONTEND,
            format!(
                "unknown text2ir frontend '{effective}'; available: {}",
                wasm_available_frontends()
            ),
        ));
    }
    if options.render_backend != SvgRenderBackend::RichParity {
        return Err(Text2IrError::new(
            "dot",
            ERROR_PIPELINE,
            "DrawIR render backend is not available in the wasm size-budget build",
        ));
    }

    let mut warnings = Vec::new();
    let graph =
        crate::cgraph::parser::parse_dot_with_warnings(body, &mut warnings).map_err(|err| {
            let message = if err.msg.is_empty() {
                "DOT syntax error".to_string()
            } else {
                err.msg
            };
            let line = (err.line.min(u32::MAX as usize) as u32)
                .max(1)
                .saturating_add(line_offset);
            let column = (err.col.min(u32::MAX as usize) as u32).max(1);
            Text2IrError::at(
                "dot",
                ERROR_PARSE,
                message,
                Span {
                    file: None,
                    line,
                    column,
                },
            )
        })?;
    let Some(mut graph) = graph else {
        return Err(Text2IrError::at(
            "dot",
            ERROR_PARSE,
            "no graph found in DOT input",
            Span {
                file: None,
                line: 1u32.saturating_add(line_offset),
                column: 1,
            },
        ));
    };
    let engine_name = options.engine.trim();
    let Some(engine) = crate::gvc::Engine::parse(engine_name) else {
        return Err(Text2IrError::new(
            "dot",
            ERROR_PIPELINE,
            format!("invalid layout engine '{engine_name}'"),
        ));
    };
    let layout = if options.subgraph_layouts {
        crate::gvc::layout_with_options(&mut graph, engine, true)
    } else {
        crate::gvc::layout(&mut graph, engine)
    };
    if let Err(err) = layout {
        return Err(Text2IrError::new(
            "dot",
            ERROR_PIPELINE,
            format!("layout error: {err:?}"),
        ));
    }
    let mut bytes = Vec::new();
    crate::render::svg::render_svg(&graph, &mut bytes, options.inline_svg)
        .map_err(|err| Text2IrError::new("dot", ERROR_RENDER, format!("render error: {err}")))?;
    let svg = String::from_utf8(bytes).map_err(|err| {
        Text2IrError::new(
            "dot",
            ERROR_RENDER,
            format!("SVG output is not valid UTF-8: {err}"),
        )
    })?;
    Ok(RenderedText {
        frontend: "dot".to_string(),
        svg,
    })
}

/// Parse and render `source` to SVG using a caller-provided registry.
///
/// The DOT frontend runs the full IR pipeline (rich parity output by default,
/// optional DrawIR backend via [`Text2IrOptions::render_backend`]).  Other
/// registered frontends are parsed and verified by the registry; their
/// DrawIR/SceneIR module is rendered by the shared zero-dependency renderer.
pub fn render_text_with_registry(
    registry: &FrontendRegistry,
    frontend: &str,
    source: &str,
    options: &Text2IrOptions,
) -> Result<RenderedText, Text2IrError> {
    let prepared = prepare_input(registry, frontend, source, options)?;
    if prepared.canonical == DOT_FRONTEND {
        let dot_options = DotIrOptions::new(options.engine.clone())
            .with_subgraph_layouts(options.subgraph_layouts)
            .with_inline_svg(options.inline_svg)
            .with_render_backend(options.render_backend);
        let rendered = render_dot_via_ir_with_options(prepared.body, &dot_options)
            .map_err(|err| map_pipeline_error(err, &prepared.canonical, prepared.line_offset))?;
        return Ok(RenderedText {
            frontend: prepared.canonical,
            svg: rendered.svg,
        });
    }
    let module = registry
        .parse(
            &prepared.canonical,
            prepared.body,
            &options.frontend_options,
        )
        .map_err(|err| map_frontend_error(err, &prepared.canonical, prepared.line_offset))?;
    let svg = match render_module_svg_by_frontend(&prepared.canonical, &module, options.inline_svg)
    {
        Some(result) => result.map_err(|err| {
            map_render_frontend_error(err, &prepared.canonical, prepared.line_offset)
        })?,
        None => render_drawir_module(&module, options.inline_svg)
            .map_err(|err| map_pipeline_error(err, &prepared.canonical, prepared.line_offset))?,
    };
    Ok(RenderedText {
        frontend: prepared.canonical,
        svg,
    })
}

/// Helper for callers that need the frontend trait object type in scope.
pub fn resolve_frontend<'a>(
    registry: &'a FrontendRegistry,
    frontend: &str,
) -> Option<&'a dyn TextFrontend> {
    registry.resolve(frontend)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wasm_render_path_matches_native_rich_and_errors() {
        let options = Text2IrOptions::default();
        let source = "digraph G { a -> b }";
        let wasm = render_text_wasm("dot", source, &options).expect("wasm rich");
        let native = render_text("dot", source, &options).expect("native rich");
        assert_eq!(wasm, native);

        let fenced = "prose\n```graphviz\ndigraph G { a -> b }\n```\n";
        assert_eq!(
            render_text_wasm("dot", fenced, &options).expect("fenced"),
            native
        );

        #[cfg(not(feature = "text-plantuml"))]
        {
            let reserved = render_text_wasm("puml", "x", &options).expect_err("reserved");
            assert_eq!(reserved.code, ERROR_UNSUPPORTED_FRONTEND);
            assert_eq!(reserved.frontend, "plantuml");
        }
        let mut ids: Vec<&str> = Vec::new();
        ids.extend(std::iter::once("dot"));
        #[cfg(feature = "text-d2")]
        ids.extend(std::iter::once("d2"));
        #[cfg(feature = "text-mermaid")]
        ids.extend(std::iter::once("mermaid"));
        #[cfg(feature = "text-paperdraw")]
        ids.extend(std::iter::once("paperdraw"));
        #[cfg(feature = "text-penrose")]
        ids.extend(std::iter::once("penrose"));
        #[cfg(feature = "text-plantuml")]
        ids.extend(std::iter::once("plantuml"));
        #[cfg(feature = "text-textusm")]
        ids.extend(std::iter::once("textusm"));
        ids.sort_unstable();
        let available = format!("available: {}", ids.join(", "));
        let unknown = render_text_wasm("nope", "x", &options).expect_err("unknown");
        assert_eq!(unknown.code, ERROR_UNKNOWN_FRONTEND);
        assert!(unknown.message.contains(&available), "{}", unknown.message);

        let malformed = "intro\n```dot\ndigraph { a -> }\n```\n";
        let err = render_text_wasm("dot", malformed, &options).expect_err("malformed");
        assert_eq!(err.code, ERROR_PARSE);
        assert!(err.span.expect("span").line >= 3);

        let drawir = render_text_wasm(
            "dot",
            source,
            &options.with_render_backend(SvgRenderBackend::DrawIr),
        )
        .expect_err("drawir unavailable in wasm");
        assert_eq!(drawir.code, ERROR_PIPELINE);
    }

    #[test]
    fn wasm_render_path_routes_compiled_external_frontends() {
        let options = Text2IrOptions::default();
        assert_eq!(options.engine, "dot");
        #[cfg(feature = "text-mermaid")]
        {
            let src = "flowchart TD\n    A[Start] --> B[Done]\n";
            let wasm = render_text_wasm("mmd", src, &options).expect("wasm mermaid");
            let native = render_text("mmd", src, &options).expect("native mermaid");
            assert_eq!(wasm, native);
            assert_eq!(wasm.frontend, "mermaid");
        }
        #[cfg(feature = "text-plantuml")]
        {
            let src = "@startuml\nclass A\n@enduml\n";
            let wasm = render_text_wasm("puml", src, &options).expect("wasm plantuml");
            let native = render_text("puml", src, &options).expect("native plantuml");
            assert_eq!(wasm, native);
            assert_eq!(wasm.frontend, "plantuml");
        }
        #[cfg(feature = "text-d2")]
        {
            let src = "a -> b\n";
            let wasm = render_text_wasm("d2lang", src, &options).expect("wasm d2");
            let native = render_text("d2lang", src, &options).expect("native d2");
            assert_eq!(wasm, native);
            assert_eq!(wasm.frontend, "d2");
        }
        #[cfg(feature = "text-paperdraw")]
        {
            let src = include_str!("../tests/fixtures/paperdraw/plan.json");
            let wasm = render_text_wasm("pdraw", src, &options).expect("wasm paperdraw");
            let native = render_text("pdraw", src, &options).expect("native paperdraw");
            assert_eq!(wasm, native);
            assert_eq!(wasm.frontend, "paperdraw");
        }
        #[cfg(feature = "text-penrose")]
        {
            let src = concat!(
                "--- domain ---\n",
                "type Set\n",
                "predicate Subset(Set, Set)\n",
                "--- substance ---\n",
                "Set A, B\n",
                "Subset(B, A)\n",
                "AutoLabel All\n",
                "--- style ---\n",
                "canvas {\n",
                "  width = 400\n",
                "  height = 400\n",
                "}\n",
                "forall Set x {\n",
                "  shape x.icon = Circle { }\n",
                "  shape x.text = Equation {\n",
                "    string : x.label\n",
                "    fontSize : \"20px\"\n",
                "  }\n",
                "}\n",
            );
            let wasm = render_text_wasm("pen", src, &options).expect("wasm penrose");
            let native = render_text("pen", src, &options).expect("native penrose");
            assert_eq!(wasm, native);
            assert_eq!(wasm.frontend, "penrose");
        }
        #[cfg(feature = "text-textusm")]
        {
            let src = "#userstorymap\n# title: Demo\nRoot\n    Child\n";
            let wasm = render_text_wasm("usm", src, &options).expect("wasm textusm");
            let native = render_text("usm", src, &options).expect("native textusm");
            assert_eq!(wasm, native);
            assert_eq!(wasm.frontend, "textusm");
        }
    }
}
