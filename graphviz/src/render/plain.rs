//! plain-text output (`gvrender_core_plain.c`: `graph scale width height`,
//! `node name x y w h …`, `stop`) — pre-stubbed so Task 15 can fill this in.

use std::io;

use crate::cgraph::model::Graph;

/// Renders the laid-out graph in the plain format. M0 stub: the renderer
/// lands with Task 15, so the dispatch reports the boundary instead of
/// producing bytes (the same honest failure the unimplemented layout engines
/// give).
pub fn render_plain(_g: &Graph, _w: &mut dyn io::Write) -> io::Result<()> {
    Err(io::Error::other(
        "output format \"plain\" is not implemented in this build (M0 renders canon, dot and gv)",
    ))
}
