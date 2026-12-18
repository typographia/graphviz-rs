//! SVG output (`gvrender_core_svg.c`) — the compat projection of the nop
#[cfg(not(target_family = "wasm"))]
use crate::cgraph::model::AttrCat;
use crate::cgraph::model::Graph;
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
/// render through the byte-compatible rich SVG backend.
///
/// The wasm build keeps the documented rich-DOT fallback to stay inside the
/// 2.3MB wasm size budget (the native CLI/Job/library SVG path always uses
/// the verified IR projection).
pub(crate) fn render_svg_with_engine(
    g: &Graph,
    w: &mut dyn io::Write,
    inline: bool,
    engine: &str,
) -> io::Result<bool> {
    #[cfg(not(target_family = "wasm"))]
    {
        match crate::ir_pipeline::render_svg_through_ir(g, w, inline, engine) {
            Ok(seen) => Ok(seen),
            Err(crate::ir_pipeline::IrPipelineError::Render { message }) => {
                Err(io::Error::other(message))
            }
            Err(err) => Err(io::Error::other(err.to_string())),
        }
    }
    #[cfg(target_family = "wasm")]
    {
        let _ = engine;
        render_svg_raw(g, w, inline)
    }
}

#[cfg(not(target_family = "wasm"))]
pub fn render_svg(g: &Graph, w: &mut dyn io::Write, inline: bool) -> io::Result<bool> {
    let engine = g.attr(&[], AttrCat::Graph, "layout").unwrap_or("dot");
    render_svg_with_engine(g, w, inline, engine)
}

#[cfg(target_family = "wasm")]
pub fn render_svg(g: &Graph, w: &mut dyn io::Write, inline: bool) -> io::Result<bool> {
    render_svg_raw(g, w, inline)
}
