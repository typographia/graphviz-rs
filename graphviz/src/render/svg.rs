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
pub fn render_svg(g: &Graph, w: &mut dyn io::Write) -> io::Result<()> {
    let rich = if g.layout.nop_level == 0 {
        crate::rich::from_graph_post_dot(g)
    } else {
        crate::rich::from_graph_post_nop(g)
    };
    rich.to_svg_compat(w)
}
