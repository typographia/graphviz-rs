//! `aspect.c` (35 lines) — `setAspect` (aspect.c:27-35), a warn-and-ignore
//! stub in C 16.1.0: the aspect computation was removed, and what remains
//! reads the `aspect` attribute, tests it with `sscanf(p, "%lf,%d", …)`, and
//! warns `the aspect attribute has been disabled due to implementation
//! flaws - attribute ignored.`.  There is nothing to store — the C stub
//! sscanf's into anonymous locals (design §1 calls the port a stub; the
//! "reads attributes into DotState::graph" half is empty by C's own
//! construction).  Anything needing position math is the T5 boundary.
//!
//! The warning rides the [`LayoutCtx`] diagnostics sink (the `agerr`
//! channel); its printing is T8's diagnostics completion, so the port's
//! stderr is unchanged until then (DEV-005's ordered subset).  No corpus
//! file sets `aspect` (verified by scan).

use crate::cgraph::model::{AttrCat, Graph};
use crate::layout::{DiagLevel, LayoutCtx};

/// `setAspect` (aspect.c:27-35).
pub fn set_aspect(ctx: &mut LayoutCtx, g: &Graph) {
    let Some(p) = g.attr(&[], AttrCat::Graph, "aspect") else {
        return;
    };
    // `sscanf(p, "%lf,%d", &(double){0}, &(int){0}) <= 0`: the test passes
    // when at least the `%lf` converted — `%lf` skips C whitespace, so a
    // leading number (which `c_strtod` reads with the same prefix grammar)
    // decides it.
    if crate::common::strconv::c_strtod(p).is_none() {
        return;
    }
    ctx.diagnostics.record(
        DiagLevel::Warn,
        "the aspect attribute has been disabled due to implementation flaws - attribute ignored.\n",
    );
}
