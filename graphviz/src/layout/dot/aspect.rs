//! `aspect.c` (35 lines) — `setAspect` (aspect.c:27-35), a warn-and-ignore
use crate::cgraph::model::{AttrCat, Graph};
use crate::layout::{DiagLevel, LayoutCtx};
pub fn set_aspect(ctx: &mut LayoutCtx, g: &Graph) {
    let Some(p) = g.attr(&[], AttrCat::Graph, "aspect") else {
        return;
    };
    if crate::common::strconv::c_strtod(p).is_none() {
        return;
    }
    ctx.diagnostics.record(
        DiagLevel::Warn,
        "the aspect attribute has been disabled due to implementation flaws - attribute ignored.\n",
    );
}
