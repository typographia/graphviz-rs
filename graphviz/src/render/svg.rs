//! SVG output (`gvrender_core_svg.c`) — the compat projection of the nop
use crate::cgraph::model::{AttrCat, Graph};
use crate::layout_storage::LayoutView;
use std::io;

/// Render through the rich Graphviz-compatible backend without additional IR
/// projection (used by the IR pipeline itself after reconstructing the graph
/// from verified artifacts).
pub(crate) fn render_svg_raw(g: &Graph, w: &mut dyn io::Write, inline: bool) -> io::Result<bool> {
    let layout = LayoutView::from_columns(&g.layout);
    render_svg_raw_with_layout(g, &layout, w, inline)
}

pub(crate) fn render_svg_raw_with_layout(
    g: &Graph,
    layout: &LayoutView<'_>,
    w: &mut dyn io::Write,
    inline: bool,
) -> io::Result<bool> {
    let render = crate::rich::RenderContext::default();
    render_svg_raw_with_layout_ctx(g, layout, w, inline, &render)
}

pub(crate) fn render_svg_raw_with_layout_ctx(
    g: &Graph,
    layout: &LayoutView<'_>,
    w: &mut dyn io::Write,
    inline: bool,
    render: &crate::rich::RenderContext,
) -> io::Result<bool> {
    let rich = if layout.nop_level() == 0 {
        crate::rich::from_graph_post_dot_with_layout_ctx(
            g,
            layout,
            crate::rich::ImageTarget::Svg,
            render,
        )
    } else {
        crate::rich::from_graph_post_nop_with_layout_ctx(
            g,
            layout,
            crate::rich::ImageTarget::Svg,
            true,
            render,
        )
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
    _engine: &str,
    render: &crate::rich::RenderContext,
) -> io::Result<bool> {
    #[cfg(feature = "ir-stats")]
    let started = std::time::Instant::now();
    let layout_chunk = crate::layout_storage::publish_layout_state_chunk(&g.layout)
        .map_err(|err| io::Error::other(format!("layout chunk publish failed: {err}")))?;
    crate::ir_path::note_layout_chunk_publish();
    #[cfg(feature = "ir-stats")]
    crate::ir_stats::add(
        crate::ir_stats::Phase::BuildLayout,
        started.elapsed().as_nanos() as u64,
    );
    crate::ir_pipeline::note_default_svg_projection();
    let layout = LayoutView::from_chunk(layout_chunk.view());
    render_svg_raw_with_layout_ctx(g, &layout, w, inline, render)
}

pub fn render_svg(g: &Graph, w: &mut dyn io::Write, inline: bool) -> io::Result<bool> {
    let engine = g.attr(&[], AttrCat::Graph, "layout").unwrap_or("dot");
    let render = crate::rich::RenderContext::default();
    render_svg_with_engine(g, w, inline, engine, &render)
}

#[cfg(all(test, feature = "layout-dot"))]
mod tests {
    use super::*;
    use crate::cgraph::model::Layout;
    use crate::cgraph::parser::parse_dot;

    #[test]
    fn default_svg_consumes_the_published_layout_chunk() {
        let mut graph = parse_dot("digraph { a -> b; a -> c; b -> d; c -> d; }").expect("parse");
        crate::gvc::layout(&mut graph, crate::gvc::Engine::Dot).expect("layout");
        let chunk = crate::layout_storage::publish_layout_state_chunk(&graph.layout)
            .expect("publish layout state chunk");
        let view = LayoutView::from_chunk(chunk.view());
        let mut expected = Vec::new();
        render_svg_raw(&graph, &mut expected, false).expect("columns render");
        graph.layout = Layout::default();
        let mut consumed = Vec::new();
        render_svg_raw_with_layout(&graph, &view, &mut consumed, false).expect("chunk render");
        assert_eq!(consumed, expected);
    }
}
