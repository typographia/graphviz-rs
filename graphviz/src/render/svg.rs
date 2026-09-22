//! SVG output (`gvrender_core_svg.c` + `lib/common/render.c`'s emit order) —
//! pre-stubbed so Task 14 can fill this in.

use std::io;

use crate::cgraph::model::Graph;

/// Renders the laid-out graph as SVG. M0 stub: the renderer lands with
/// Task 14, so the dispatch reports the boundary instead of producing bytes
/// (the same honest failure the unimplemented layout engines give).
pub fn render_svg(_g: &Graph, _w: &mut dyn io::Write) -> io::Result<()> {
    Err(io::Error::other(
        "output format \"svg\" is not implemented in this build (M0 renders canon, dot and gv)",
    ))
}
