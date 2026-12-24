//! Shared unified-signature DOT layout phases (T-060/T-065).
use crate::cgraph::model::{AttrCat, Graph};
use crate::layout::dot::dotinit::{self, CL_OFFSET};
use crate::layout::dot::state::{DOT_ROOT, DotState, EDGETYPE_SPLINE, NEW_RANK};
use crate::layout::dot::{
    acyclic, aspect, compound, dotsplines, mincross, position, postproc, rank, sameport,
};
use crate::layout::{LayoutCtx, LayoutFailure};
use drawing_ir::pass::PassOptions;

pub(crate) struct DotPhaseProblem<'a> {
    pub graph: &'a mut Graph,
    pub ctx: &'a mut LayoutCtx,
}

pub(crate) struct DotPhaseOptions<'a> {
    pub maxphase: i32,
    pub path: &'a [usize],
    pub options: &'a PassOptions,
}

pub(crate) fn phase_prepare(
    problem: &mut DotPhaseProblem<'_>,
    state: &mut DotState,
    opts: &DotPhaseOptions<'_>,
) -> Result<(), LayoutFailure> {
    let _ = opts.options;
    dotinit::dot_init_subg_at(problem.graph, state, problem.ctx, opts.path);
    dotinit::set_edge_type(problem.ctx, problem.graph, state, EDGETYPE_SPLINE);
    aspect::set_aspect(problem.ctx, problem.graph);
    dotinit::dot_init_node_edge_at(
        problem.graph,
        state,
        &mut problem.ctx.diagnostics,
        opts.path,
    );
    Ok(())
}

pub(crate) fn phase_rank(
    problem: &mut DotPhaseProblem<'_>,
    state: &mut DotState,
    opts: &DotPhaseOptions<'_>,
) -> Result<(), LayoutFailure> {
    let _ = opts.options;
    rank::dot_rank_via_schedule(problem.ctx, problem.graph, state)
}

pub(crate) fn phase_acyclic(
    problem: &mut DotPhaseProblem<'_>,
    state: &mut DotState,
    _opts: &DotPhaseOptions<'_>,
) -> Result<(), LayoutFailure> {
    acyclic::acyclic(problem.ctx, state, DOT_ROOT);
    Ok(())
}

pub(crate) fn phase_order(
    problem: &mut DotPhaseProblem<'_>,
    state: &mut DotState,
    opts: &DotPhaseOptions<'_>,
) -> Result<(), LayoutFailure> {
    let _ = opts.options;
    if opts.maxphase == 1 {
        return Ok(());
    }
    mincross::dot_mincross(problem.ctx, problem.graph, state)
}

pub(crate) fn phase_position(
    problem: &mut DotPhaseProblem<'_>,
    state: &mut DotState,
    opts: &DotPhaseOptions<'_>,
) -> Result<(), LayoutFailure> {
    let _ = opts.options;
    if matches!(opts.maxphase, 1 | 2) {
        return Ok(());
    }
    match position::dot_position(problem.ctx, problem.graph, state) {
        Ok(0) => Ok(()),
        Ok(_) => Err(LayoutFailure::Aborted {
            message: std::borrow::Cow::Borrowed("dot_position failed\n"),
            anchor: "dotinit.c:323",
        }),
        Err(failure) => Err(failure),
    }
}

pub(crate) fn phase_route(
    problem: &mut DotPhaseProblem<'_>,
    state: &mut DotState,
    opts: &DotPhaseOptions<'_>,
) -> Result<(), LayoutFailure> {
    let _ = opts.options;
    match opts.maxphase {
        1 => {
            dotinit::attach_phase_attrs(problem.graph, state, opts.path, 1);
            return Ok(());
        }
        2 | 3 => {
            dotinit::attach_phase_attrs(problem.graph, state, opts.path, 2);
            return Ok(());
        }
        _ => {}
    }
    if (state.graph(DOT_ROOT).flags & NEW_RANK) != 0 {
        dotinit::remove_fill(problem.graph, state)?;
    }
    sameport::dot_sameports(problem.ctx, problem.graph, state, DOT_ROOT)?;
    let rc = dotsplines::dot_splines(problem.ctx, problem.graph, state, DOT_ROOT)?;
    debug_assert_eq!(
        rc, 0,
        "dotsplines.c:335 — nonzero dot_splines rc (ortho/aux-graph abort paths)"
    );
    if crate::layout::mapbool(
        problem
            .graph
            .attr(&[], AttrCat::Graph, "compound")
            .unwrap_or(""),
    ) {
        compound::dot_compound_edges(problem.ctx, problem.graph, state)?;
    }
    Ok(())
}

pub(crate) fn phase_postproc(
    problem: &mut DotPhaseProblem<'_>,
    state: &mut DotState,
    opts: &DotPhaseOptions<'_>,
) -> Result<(), LayoutFailure> {
    let _ = (opts.maxphase, opts.path, opts.options);
    postproc::dotneato_postprocess(problem.ctx, problem.graph, state)
}

pub(crate) fn phase_publish(
    problem: &mut DotPhaseProblem<'_>,
    state: &mut DotState,
    opts: &DotPhaseOptions<'_>,
) -> Result<(), LayoutFailure> {
    let _ = (opts.maxphase, opts.path, opts.options);
    dotinit::attach_layout_rows(problem.graph, state)
}

pub(crate) fn pack_margin(g: &Graph) -> i32 {
    dotinit::get_pack(g, -1, CL_OFFSET)
}

pub(crate) fn pack_mode_undef(g: &Graph) -> bool {
    dotinit::pack_mode_undef(g)
}

pub(crate) fn phase_publish_layout_state(
    problem: &drawing_ir::layout_problem::LayoutProblem,
    layout_state: &mut drawing_ir::layout_problem::LayoutState,
    graph: &Graph,
    state: &DotState,
    edge_slots: &[Option<usize>],
) -> Result<(), LayoutFailure> {
    *layout_state =
        crate::layout::adapter::dot_state_to_layout_state(problem, graph, state, edge_slots);
    Ok(())
}
