//! graphviz-rs: pure-Rust port of Graphviz 16.1.3 (spec 2026-09-22).
#![allow(
    clippy::possible_missing_else,
    clippy::needless_ifs,
    clippy::question_mark,
    reason = "compacted source layout joins block ends and follow-up statements on one line"
)]
pub mod cdt;
pub mod cgraph;
pub mod cli;
pub mod common;
mod d2_markdown;
pub mod diagram_storage;
pub mod dialect;
pub mod dialect_profile;
pub use common::text_metrics::GraphvizTextMetrics;
pub mod dot_syntax;
#[rustfmt::skip]
mod dot_syntax_gen;
#[cfg(feature = "text-mermaid")]
pub mod mermaid_syntax;
#[cfg(feature = "text-mermaid")]
#[rustfmt::skip]
mod mermaid_syntax_gen;
#[cfg(all(not(target_family = "wasm"), feature = "tool-edgepaint"))]
pub mod edgepaint;
pub mod frontends;
pub mod graph_view;
mod gts;
pub mod gvc;
#[cfg(all(not(target_family = "wasm"), feature = "tool-gvmap"))]
pub mod gvmap;
pub mod ir_frontend;
pub mod ir_lowering;
pub mod ir_path;
pub mod ir_pipeline;
#[cfg(feature = "ir-stats")]
pub mod ir_stats;
#[cfg(feature = "text-plantuml")]
mod plantuml_profile;
#[cfg(feature = "text-mermaid")]
pub use frontends::{MermaidFrontend, register_mermaid_frontend};
#[cfg(feature = "text-paperdraw")]
pub use frontends::{PaperDrawFrontend, register_paperdraw};
#[cfg(feature = "text-penrose")]
pub use frontends::{PenroseFrontend, register_penrose_frontend};
#[cfg(feature = "text-textusm")]
pub use frontends::{TextUsmFrontend, register_textusm_frontend};
pub mod layout;
pub mod layout_algorithm;
pub mod layout_storage;
pub(crate) mod plugins;
pub mod render;
pub mod rich;
pub mod text2ir;
pub use text2ir::{Text2IrError, Text2IrOptions, parse_text, render_text};
pub const VERSION: &str = "16.1.3";
pub const BUILD_DATE: &str = "20261206.1658";
/// Options declared when constructing a [`Graphviz`] instance.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GraphvizOptions {
    /// Enable per-subgraph layout engine selection (`subgraph { layout=... }`).
    /// Off by default to preserve reference Graphviz 16.1.3 behaviour.
    pub subgraph_layouts: bool,
}
/// A Graphviz instance carrying explicit initialization options.
pub struct Graphviz {
    options: GraphvizOptions,
}
impl Graphviz {
    /// Create an instance.  The caller must explicitly declare whether the
    /// optional per-subgraph layout feature is enabled.
    pub fn new(subgraph_layouts: bool) -> Graphviz {
        Graphviz {
            options: GraphvizOptions { subgraph_layouts },
        }
    }
    pub fn with_options(options: GraphvizOptions) -> Graphviz {
        Graphviz { options }
    }
    pub fn options(&self) -> GraphvizOptions {
        self.options
    }
    pub fn run(&self, argv: &[String]) -> i32 {
        cli::run_with_options(argv, self.options.subgraph_layouts)
    }
    pub fn layout(
        &self,
        g: &mut cgraph::model::Graph,
        engine: gvc::Engine,
    ) -> Result<(), gvc::LayoutFailure> {
        gvc::layout_with_options(g, engine, self.options.subgraph_layouts)
    }
    /// Render DOT source to SVG through the shared IR pipeline while honoring
    /// this instance's options; existing CLI/Job defaults are unchanged.
    pub fn render_dot_via_ir(
        &self,
        source: &str,
        engine: gvc::Engine,
    ) -> Result<String, Box<ir_pipeline::IrPipelineError>> {
        let options = ir_pipeline::DotIrOptions::new(engine.name())
            .with_subgraph_layouts(self.options.subgraph_layouts);
        ir_pipeline::render_dot_via_ir_with_options(source, &options)
            .map(|r| r.svg)
            .map_err(Box::new)
    }
}
pub fn run(argv: &[String]) -> i32 {
    cli::run(argv)
}
