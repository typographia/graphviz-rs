//! SVG output (`gvrender_core_svg.c`) — the compat projection of the nop
//! path's [`crate::rich::RichResult`].
//!
//! The two-layer flow lands here: `render_svg` builds the display list with
//! the pipeline the run's `Layout` rows name — the nop geometry run
//! ([`crate::rich::from_graph_post_nop`]) or the dot engine's placed rows
//! ([`crate::rich::from_graph_post_dot`], `Layout::nop_level == 0`, the
//! not-a-nop-run state) — and then writes the bytes.  It never serializes
//! from the `&Graph` directly.

use std::io;

use crate::cgraph::model::Graph;

/// Renders the laid-out graph as SVG, byte-identical to the reference build.
/// Returns the write result plus the render-side recorded-error bit (the
/// html fatal arm's CONTINUE class — output written, exit 1; DEV-009).
pub fn render_svg(g: &Graph, w: &mut dyn io::Write, inline: bool) -> io::Result<bool> {
    let rich = if g.layout.nop_level == 0 {
        crate::rich::from_graph_post_dot(g, crate::rich::ImageTarget::Svg)
    } else {
        crate::rich::from_graph_post_nop(g, crate::rich::ImageTarget::Svg, true)
    };
    rich.to_svg_compat(w, inline).map(|()| rich.error_seen)
}
