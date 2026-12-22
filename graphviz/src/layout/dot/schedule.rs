//! DOT layout-level sub-schedule (T-074a).
//!
//! `layout(dot)` has two equivalent entry points:
//!
//! * [`dotinit::dot_layout_entry`] — the atomic algorithm, unchanged and still
//!   the default path;
//! * [`dot_layout_entry_via_schedule`] — executes the same phase functions as
//!   ordered, data-driven [`LayoutPass`] entries.
//!
//! The phase sequence is the one the driver in `dotinit.rs` really calls:
//!
//! ```text
//! dot.prepare   init subgraphs, edge type, aspect, node/edge tables
//! dot.rank      rank::dot_rank  (cycle breaking lives *inside* this phase)
//! dot.order     mincross
//! dot.position  position
//! dot.route     sameports + splines (+ compound), or a `phase=N` cutoff
//! dot.postproc  dotneato_postprocess
//! dot.publish   attach layout rows
//! ```
//!
//! `acyclic` is not a standalone driver call in this port: `dot1_rank`
//! interleaves cycle breaking with the rank-set/network-simplex state that is
//! local to `dot_rank`.  The schedule therefore records it on the rank entry
//! (`includes=acyclic`) instead of inventing a separate no-op phase.  Splitting
//! it out honestly is T-060/T-065 work.
//!
//! Inputs that take `do_dot`'s component-packing branch (or a graph with no
//! nodes) fall back to the atomic entry: per-component scheduling is the
//! anchored sub-schedule of T-074(c), not part of the flat `layout(dot)` phase
//! list.  The fallback keeps the entry point total without changing output.

use crate::cgraph::model::Graph;
use crate::layout::dot::dotinit;
use crate::layout::dot::phase::{self, DotPhaseOptions, DotPhaseProblem};
use crate::layout::dot::state::{self, DotState};
use crate::layout::{LayoutCtx, LayoutFailure};
use drawing_ir::pass::{
    Anchor, AnchorKind, ExecutionScope, LayoutPass, PassContext, PassError, PassManager, Schedule,
};

/// The complete layout-level phase schedule for `layout(dot)`.
///
/// This is data: the executor looks each name up in its pass registry, so the
/// driver never hard-codes the call order.
pub fn dot_layout_schedule() -> Schedule {
    drawing_ir::pass::algorithm_layout_schedule("dot")
        .expect("dot layout schedule is declared in algorithms.td")
}

/// Component-anchored middle schedule used by the production pack path
/// (T-074c): run the per-component layout pass for each connected component,
/// then the global pack/merge pass.
pub(crate) fn dot_pack_component_schedule() -> Schedule {
    Schedule::new()
        .with_nested(
            Anchor::component("components"),
            Schedule::new().with_pass(drawing_ir::pass::Pass::new("dot.component.layout")),
        )
        .with_pass(drawing_ir::pass::Pass::new("dot.pack"))
}

/// Run the DOT layout entry through the data-driven phase schedule.
///
/// Callers must prepare `ctx` exactly as they would for
/// [`dotinit::dot_layout_entry`] (`charset`, `concentrate`, …).  The output is
/// byte-identical to the atomic entry for every input on which the phase
/// schedule is executed; packing/no-node inputs delegate to the atomic entry.
pub fn dot_layout_entry_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    if !schedule_applicable(g) {
        return dotinit::dot_layout_entry(g, ctx);
    }
    run_dot_layout_schedule(g, ctx, &[])
}

fn schedule_applicable(g: &Graph) -> bool {
    if state::agnnodes(g) == 0 {
        return false;
    }
    let pack = phase::pack_margin(g);
    let mode_undef = phase::pack_mode_undef(g);
    if mode_undef && pack < 0 {
        return true;
    }
    if crate::render::plain::ratio_kind(g).is_some() {
        return true;
    }
    let mut warn = |_message: String| {};
    crate::layout::support::ccomps::cccomps(g, &mut warn).len() <= 1
}

fn run_dot_layout_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    path: &[usize],
) -> Result<(), LayoutFailure> {
    let maxphase = state::late_int_graph_at(g, path, "phase", -1, 1) as i32;
    let mut st = DotState::new();
    let mut manager: PassManager<DotScheduleScope<'_>> = PassManager::new();
    manager.register_layout(PreparePass);
    manager.register_layout(RankPass);
    manager.register_layout(OrderPass);
    manager.register_layout(PositionPass);
    manager.register_layout(RoutePass);
    manager.register_layout(PostprocPass);
    manager.register_layout(PublishPass);

    let mut scope = DotScheduleScope {
        graph: g,
        ctx,
        state: &mut st,
        path,
        maxphase,
        failure: None,
    };
    let result = manager.run(&mut scope, &dot_layout_schedule());
    if let Some(failure) = scope.failure.take() {
        return Err(failure);
    }
    result.map_err(|error| LayoutFailure::Aborted {
        message: error.to_string().into(),
        anchor: "layout/dot/schedule",
    })
}

/// The layout working set one phase operates on: the complete graph, layout
/// context and DOT state.  It is the layout-level scope analogue of the
/// `LayoutProblem`/`LayoutState` pair used by `drawing_ir::pass`.
struct DotScheduleScope<'a> {
    graph: &'a mut Graph,
    ctx: &'a mut LayoutCtx,
    state: &'a mut DotState,
    path: &'a [usize],
    maxphase: i32,
    failure: Option<LayoutFailure>,
}

impl ExecutionScope for DotScheduleScope<'_> {
    fn content_hash(&self) -> u64 {
        layout_state_hash(self.state)
    }

    fn anchor_children(&self, kind: AnchorKind) -> Vec<Anchor> {
        match kind {
            AnchorKind::Module => vec![Anchor::Module],
            _ => Vec::new(),
        }
    }

    fn with_anchor(
        &mut self,
        anchor: &Anchor,
        f: &mut dyn FnMut(&mut Self) -> Result<(), PassError>,
    ) -> Result<bool, PassError> {
        match anchor {
            Anchor::Module => {
                f(self)?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}

fn record_failure(
    scope: &mut DotScheduleScope<'_>,
    pass: &str,
    failure: LayoutFailure,
) -> Result<(), PassError> {
    let message = format!("{failure:?}");
    scope.failure = Some(failure);
    Err(PassError::Failed {
        pass: pass.to_string(),
        message,
    })
}

fn run_phase(
    scope: &mut DotScheduleScope<'_>,
    pass_name: &str,
    pass_ctx: &PassContext<'_>,
    phase_fn: fn(
        &mut DotPhaseProblem<'_>,
        &mut DotState,
        &DotPhaseOptions<'_>,
    ) -> Result<(), LayoutFailure>,
) -> Result<(), PassError> {
    let result = {
        let DotScheduleScope {
            graph,
            ctx,
            state,
            path,
            maxphase,
            ..
        } = scope;
        let mut problem = DotPhaseProblem { graph, ctx };
        let opts = DotPhaseOptions {
            maxphase: *maxphase,
            path,
            options: pass_ctx.options,
        };
        phase_fn(&mut problem, state, &opts)
    };
    if let Err(failure) = result {
        return record_failure(scope, pass_name, failure);
    }
    Ok(())
}

struct PreparePass;

impl LayoutPass<DotScheduleScope<'_>> for PreparePass {
    fn name(&self) -> &str {
        "dot.prepare"
    }

    fn run(
        &mut self,
        scope: &mut DotScheduleScope<'_>,
        ctx: &mut PassContext<'_>,
    ) -> Result<(), PassError> {
        run_phase(scope, "dot.prepare", ctx, phase::phase_prepare)
    }
}

struct RankPass;

impl LayoutPass<DotScheduleScope<'_>> for RankPass {
    fn name(&self) -> &str {
        "dot.rank"
    }

    fn run(
        &mut self,
        scope: &mut DotScheduleScope<'_>,
        ctx: &mut PassContext<'_>,
    ) -> Result<(), PassError> {
        run_phase(scope, "dot.rank", ctx, phase::phase_rank)
    }
}

struct OrderPass;

impl LayoutPass<DotScheduleScope<'_>> for OrderPass {
    fn name(&self) -> &str {
        "dot.order"
    }

    fn run(
        &mut self,
        scope: &mut DotScheduleScope<'_>,
        ctx: &mut PassContext<'_>,
    ) -> Result<(), PassError> {
        run_phase(scope, "dot.order", ctx, phase::phase_order)
    }
}

struct PositionPass;

impl LayoutPass<DotScheduleScope<'_>> for PositionPass {
    fn name(&self) -> &str {
        "dot.position"
    }

    fn run(
        &mut self,
        scope: &mut DotScheduleScope<'_>,
        ctx: &mut PassContext<'_>,
    ) -> Result<(), PassError> {
        run_phase(scope, "dot.position", ctx, phase::phase_position)
    }
}

struct RoutePass;

impl LayoutPass<DotScheduleScope<'_>> for RoutePass {
    fn name(&self) -> &str {
        "dot.route"
    }

    fn run(
        &mut self,
        scope: &mut DotScheduleScope<'_>,
        ctx: &mut PassContext<'_>,
    ) -> Result<(), PassError> {
        run_phase(scope, "dot.route", ctx, phase::phase_route)
    }
}

struct PostprocPass;

impl LayoutPass<DotScheduleScope<'_>> for PostprocPass {
    fn name(&self) -> &str {
        "dot.postproc"
    }

    fn run(
        &mut self,
        scope: &mut DotScheduleScope<'_>,
        ctx: &mut PassContext<'_>,
    ) -> Result<(), PassError> {
        run_phase(scope, "dot.postproc", ctx, phase::phase_postproc)
    }
}

struct PublishPass;

impl LayoutPass<DotScheduleScope<'_>> for PublishPass {
    fn name(&self) -> &str {
        "dot.publish"
    }

    fn run(
        &mut self,
        scope: &mut DotScheduleScope<'_>,
        ctx: &mut PassContext<'_>,
    ) -> Result<(), PassError> {
        run_phase(scope, "dot.publish", ctx, phase::phase_publish)
    }
}

/// Documented deterministic FNV-1a hash over the DOT working state.
///
/// It exists for analysis invalidation and provenance only; it never feeds the
/// rendered output.
pub(crate) fn layout_state_hash(st: &DotState) -> u64 {
    const OFFSET: u64 = 0xcbf29ce484222325;
    let mut hash = OFFSET;
    fn write(hash: &mut u64, bytes: &[u8]) {
        const PRIME: u64 = 0x100000001b3;
        for &byte in bytes {
            *hash ^= u64::from(byte);
            *hash = hash.wrapping_mul(PRIME);
        }
    }
    write(&mut hash, b"dot-layout");
    write(&mut hash, &(st.n_real_nodes as u64).to_le_bytes());
    write(&mut hash, &(st.n_real_edges as u64).to_le_bytes());
    write(&mut hash, &(st.graphs.len() as u64).to_le_bytes());
    for node in &st.node {
        write(&mut hash, &node.rank.to_le_bytes());
        write(&mut hash, &node.order.to_le_bytes());
        write(&mut hash, &node.coord.0.to_bits().to_le_bytes());
        write(&mut hash, &node.coord.1.to_bits().to_le_bytes());
    }
    for edge in &st.edge {
        write(&mut hash, &(edge.tail as u64).to_le_bytes());
        write(&mut hash, &(edge.head as u64).to_le_bytes());
        write(&mut hash, &edge.weight.to_le_bytes());
        write(&mut hash, &edge.minlen.to_le_bytes());
        if let Some(splines) = &edge.spl {
            write(&mut hash, &(splines.list.len() as u64).to_le_bytes());
            for bezier in &splines.list {
                write(&mut hash, &(bezier.list.len() as u64).to_le_bytes());
                for point in &bezier.list {
                    write(&mut hash, &point.0.to_bits().to_le_bytes());
                    write(&mut hash, &point.1.to_bits().to_le_bytes());
                }
            }
        }
    }
    for graph in &st.graphs {
        write(&mut hash, &(graph.minrank as u64).to_le_bytes());
        write(&mut hash, &(graph.maxrank as u64).to_le_bytes());
        write(&mut hash, &graph.bb.0.0.to_bits().to_le_bytes());
        write(&mut hash, &graph.bb.0.1.to_bits().to_le_bytes());
        write(&mut hash, &graph.bb.1.0.to_bits().to_le_bytes());
        write(&mut hash, &graph.bb.1.1.to_bits().to_le_bytes());
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dot_schedule_comes_from_the_declared_registry_table() {
        let schedule = dot_layout_schedule();
        let generated =
            drawing_ir::pass::algorithm_layout_schedule("dot").expect("declared dot schedule");
        assert_eq!(schedule, generated);
        assert_eq!(schedule.entries.len(), 7);
    }

    #[test]
    fn pack_component_schedule_anchors_layout_then_packs() {
        let schedule = dot_pack_component_schedule();
        assert_eq!(schedule.entries.len(), 2);
        match &schedule.entries[0] {
            drawing_ir::pass::Entry::Nested { anchor, schedule } => {
                assert_eq!(anchor.kind(), drawing_ir::pass::AnchorKind::Component);
                assert_eq!(schedule.entries.len(), 1);
            }
            other => panic!("unexpected entry: {other:?}"),
        }
        match &schedule.entries[1] {
            drawing_ir::pass::Entry::Pass(pass) => assert_eq!(pass.name, "dot.pack"),
            other => panic!("unexpected entry: {other:?}"),
        }
    }
}
