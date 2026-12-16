//! SVG output (`gvrender_core_svg.c`) — the compat projection of the nop
use crate::cgraph::model::Graph;
use std::io;
pub fn render_svg(g: &Graph, w: &mut dyn io::Write, inline: bool) -> io::Result<bool> {
    let rich = if g.layout.nop_level == 0 {
        crate::rich::from_graph_post_dot(g, crate::rich::ImageTarget::Svg)
    } else {
        crate::rich::from_graph_post_nop(g, crate::rich::ImageTarget::Svg, true)
    };
    rich.to_svg_compat(w, inline).map(|()| rich.error_seen)
}
