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
//! All targets (native and wasm32) use the same full registry / DOT IR
//! pipeline / DrawIR-SVG facade; the wasm release budget was relaxed to cover
//! the full IR stack.  External text features remain opt-in and are forwarded
//! by the wasm crate when enabled.

#![allow(
    clippy::result_large_err,
    reason = "structured facade errors carry frontend/message/span/code; the cold error path is not hot"
)]

use crate::frontends::{BuiltinRender, builtin_frontend};
use crate::ir_pipeline::{
    DotIrOptions, IrPipelineError, SvgRenderBackend, render_dot_via_ir_with_options,
    render_drawir_module_verified,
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
    crate::frontends::register_builtin_frontends(registry)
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
pub fn render_text(
    frontend: &str,
    source: &str,
    options: &Text2IrOptions,
) -> Result<RenderedText, Text2IrError> {
    let registry = default_registry();
    render_text_with_registry(&registry, frontend, source, options)
}

/// Render `source` to SVG with the default options and no explicit artifact
/// export.  The DOT rich-parity path runs the zero-conversion IR-storage
/// pipeline (chunk-backed `Graph` parse, typed layout columns, layout chunk
/// publication, rich SVG) instead of materializing unconsumed text/layout/draw
/// modules; other registered frontends use the shared DrawIR renderer.
pub fn render_text_default(frontend: &str, source: &str) -> Result<RenderedText, Text2IrError> {
    let registry = default_registry();
    let options = Text2IrOptions::default();
    let prepared = prepare_input(&registry, frontend, source, &options)?;
    let route = builtin_frontend(&prepared.canonical).map(|entry| entry.render);
    if matches!(route, Some(BuiltinRender::RichParityDot)) {
        let mut graph = crate::ir_frontend::parse_dot_graph(prepared.body)
            .map_err(|err| map_frontend_error(err, &prepared.canonical, prepared.line_offset))?;
        crate::gvc::layout(&mut graph, crate::gvc::Engine::Dot).map_err(|err| {
            map_pipeline_error(
                IrPipelineError::from(err),
                &prepared.canonical,
                prepared.line_offset,
            )
        })?;
        let mut out = Vec::new();
        crate::render::svg::render_svg(&graph, &mut out, false).map_err(|err| {
            map_pipeline_error(
                IrPipelineError::from(err),
                &prepared.canonical,
                prepared.line_offset,
            )
        })?;
        let svg = String::from_utf8(out).map_err(|err| {
            map_pipeline_error(
                IrPipelineError::Render {
                    message: format!("SVG output is not valid UTF-8: {err}"),
                },
                &prepared.canonical,
                prepared.line_offset,
            )
        })?;
        return Ok(RenderedText {
            frontend: prepared.canonical,
            svg,
        });
    }
    let module = registry
        .parse_verified(
            &prepared.canonical,
            prepared.body,
            &options.frontend_options,
        )
        .map_err(|err| map_frontend_error(err, &prepared.canonical, prepared.line_offset))?;
    let svg =
        match crate::frontends::render_verified_module_svg(&prepared.canonical, &module, false) {
            Some(result) => result.map_err(|err| {
                map_render_frontend_error(err, &prepared.canonical, prepared.line_offset)
            })?,
            None => render_drawir_module_verified(&module, false).map_err(|err| {
                map_pipeline_error(err, &prepared.canonical, prepared.line_offset)
            })?,
        };
    Ok(RenderedText {
        frontend: prepared.canonical,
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
    let route = builtin_frontend(&prepared.canonical).map(|entry| entry.render);
    if matches!(route, Some(BuiltinRender::RichParityDot)) {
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
        .parse_verified(
            &prepared.canonical,
            prepared.body,
            &options.frontend_options,
        )
        .map_err(|err| map_frontend_error(err, &prepared.canonical, prepared.line_offset))?;
    let svg = match crate::frontends::render_verified_module_svg(
        &prepared.canonical,
        &module,
        options.inline_svg,
    ) {
        Some(result) => result.map_err(|err| {
            map_render_frontend_error(err, &prepared.canonical, prepared.line_offset)
        })?,
        None => render_drawir_module_verified(&module, options.inline_svg)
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
    fn render_text_dot_rich_parity_and_drawir_backend() {
        let options = Text2IrOptions::default();
        let source = "digraph G { a -> b }";
        let rendered = render_text("dot", source, &options).expect("dot rich");
        assert_eq!(rendered.frontend, "dot");
        assert!(rendered.svg.contains("<svg"));

        let mut raw = Vec::new();
        let mut graph = crate::cgraph::parser::parse_dot(source).expect("parse");
        crate::gvc::layout(&mut graph, crate::gvc::Engine::Dot).expect("layout");
        crate::render::svg::render_svg_raw(&graph, &mut raw, false).expect("raw svg");
        assert_eq!(rendered.svg, String::from_utf8(raw).expect("utf8"));

        let fenced = "prose
```graphviz
digraph G { a -> b }
```
";
        assert_eq!(
            render_text("dot", fenced, &options).expect("fenced"),
            rendered
        );

        let drawir = render_text(
            "dot",
            source,
            &options
                .clone()
                .with_render_backend(SvgRenderBackend::DrawIr),
        )
        .expect("drawir backend");
        assert_eq!(drawir.frontend, "dot");
        assert!(drawir.svg.contains("<svg"));
        assert_ne!(drawir.svg, rendered.svg);

        let inline = render_text("dot", source, &options.with_inline_svg(true)).expect("inline");
        assert!(inline.svg.contains("<svg"));
        assert!(!inline.svg.starts_with("<?xml"));
    }

    #[test]
    fn render_text_errors_are_structured_with_spans() {
        let options = Text2IrOptions::default();
        #[cfg(not(feature = "text-plantuml"))]
        {
            let reserved = render_text("puml", "x", &options).expect_err("reserved");
            assert_eq!(reserved.code, ERROR_UNSUPPORTED_FRONTEND);
            assert_eq!(reserved.frontend, "plantuml");
        }
        let mut ids: Vec<&str> = vec!["dot"];
        #[cfg(feature = "text-d2")]
        ids.push("d2");
        #[cfg(feature = "text-mermaid")]
        ids.push("mermaid");
        #[cfg(feature = "text-paperdraw")]
        ids.push("paperdraw");
        #[cfg(feature = "text-penrose")]
        ids.push("penrose");
        #[cfg(feature = "text-plantuml")]
        ids.push("plantuml");
        #[cfg(feature = "text-textusm")]
        ids.push("textusm");
        ids.sort_unstable();
        let unknown = render_text("nope", "x", &options).expect_err("unknown");
        assert_eq!(unknown.code, ERROR_UNKNOWN_FRONTEND);
        assert!(
            unknown
                .message
                .contains(&format!("available: {}", ids.join(", "))),
            "{}",
            unknown.message
        );

        let malformed = "intro
```dot
digraph { a -> }
```
";
        let err = render_text("dot", malformed, &options).expect_err("malformed");
        assert_eq!(err.code, ERROR_PARSE);
        assert!(err.span.expect("span").line >= 3);

        let empty = render_text("", "x", &options).expect_err("empty");
        assert_eq!(empty.code, ERROR_UNKNOWN_FRONTEND);
    }

    #[test]
    fn render_text_routes_compiled_external_frontends() {
        let options = Text2IrOptions::default();
        let _ = &options;
        #[cfg(feature = "text-mermaid")]
        {
            let src = "flowchart TD
    A[Start] --> B[Done]
";
            let first = render_text("mmd", src, &options).expect("mermaid");
            let second = render_text("mermaid", src, &options).expect("mermaid again");
            assert_eq!(first, second);
            assert_eq!(first.frontend, "mermaid");
            assert!(first.svg.contains("<svg"));
        }
        #[cfg(feature = "text-plantuml")]
        {
            let src = "@startuml
class A
@enduml
";
            let rendered = render_text("puml", src, &options).expect("plantuml");
            assert_eq!(rendered.frontend, "plantuml");
            assert!(rendered.svg.contains("<svg"));
        }
        #[cfg(feature = "text-d2")]
        {
            let src = "a -> b
";
            let rendered = render_text("d2lang", src, &options).expect("d2");
            assert_eq!(rendered.frontend, "d2");
            assert!(rendered.svg.contains("<svg"));
        }
        #[cfg(feature = "text-paperdraw")]
        {
            let src = include_str!("../tests/fixtures/paperdraw/plan.json");
            let rendered = render_text("pdraw", src, &options).expect("paperdraw");
            assert_eq!(rendered.frontend, "paperdraw");
            assert!(rendered.svg.contains("<svg"));
        }
        #[cfg(feature = "text-penrose")]
        {
            let src = concat!(
                "--- domain ---
            ",
                "type Set
            ",
                "predicate Subset(Set, Set)
            ",
                "--- substance ---
            ",
                "Set A, B
            ",
                "Subset(B, A)
            ",
                "AutoLabel All
            ",
                "--- style ---
            ",
                "canvas {
            ",
                "  width = 400
            ",
                "  height = 400
            ",
                "}
            ",
                "forall Set x {
            ",
                "  shape x.icon = Circle { }
            ",
                "  shape x.text = Equation {
            ",
                "    string : x.label
            ",
                "    fontSize : \"20px\"
            ",
                "  }
            ",
                "}
            ",
            );
            let rendered = render_text("pen", src, &options).expect("penrose");
            assert_eq!(rendered.frontend, "penrose");
            assert!(rendered.svg.contains("<svg"));
        }
        #[cfg(feature = "text-textusm")]
        {
            let src = "#userstorymap
# title: Demo
Root
    Child
";
            let rendered = render_text("usm", src, &options).expect("textusm");
            assert_eq!(rendered.frontend, "textusm");
            assert!(rendered.svg.contains("<svg"));
        }
    }
}
