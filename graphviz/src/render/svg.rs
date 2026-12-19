//! SVG output (`gvrender_core_svg.c`) — the compat projection of the nop
use crate::cgraph::model::{AttrCat, Graph};
use std::io;

/// Render through the rich Graphviz-compatible backend without additional IR
/// projection (used by the IR pipeline itself after reconstructing the graph
/// from verified artifacts).
pub(crate) fn render_svg_raw(g: &Graph, w: &mut dyn io::Write, inline: bool) -> io::Result<bool> {
    let rich = if g.layout.nop_level == 0 {
        crate::rich::from_graph_post_dot(g, crate::rich::ImageTarget::Svg)
    } else {
        crate::rich::from_graph_post_nop(g, crate::rich::ImageTarget::Svg, true)
    };
    rich.to_svg_compat(w, inline).map(|()| rich.error_seen)
}

/// Default SVG path: project the laid-out graph through verified Drawing IR ->
/// LayoutIR -> DrawIR artifacts, reconstruct it from those artifacts, then
/// render through the byte-compatible rich SVG backend.  This applies on all
/// targets including wasm32 (the release wasm budget was relaxed for the full
/// IR pipeline; see `perf-baseline.json`).
pub(crate) fn render_svg_with_engine(
    g: &Graph,
    w: &mut dyn io::Write,
    inline: bool,
    engine: &str,
) -> io::Result<bool> {
    match crate::ir_pipeline::render_svg_through_ir(g, w, inline, engine) {
        Ok(seen) => Ok(seen),
        Err(crate::ir_pipeline::IrPipelineError::Render { message }) => {
            Err(io::Error::other(message))
        }
        Err(err) => Err(io::Error::other(err.to_string())),
    }
}

pub fn render_svg(g: &Graph, w: &mut dyn io::Write, inline: bool) -> io::Result<bool> {
    let engine = g.attr(&[], AttrCat::Graph, "layout").unwrap_or("dot");
    render_svg_with_engine(g, w, inline, engine)
}
