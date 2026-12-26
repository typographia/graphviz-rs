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
use crate::gvc;
use crate::layout::dot::dotinit;
use crate::layout::dot::phase::{self, DotPhaseOptions, DotPhaseProblem};
use crate::layout::dot::state::{self, DotState};
use crate::layout::schedule::{ScopeHasher, module_anchor_children, with_module_anchor};
use crate::layout::{LayoutCtx, LayoutFailure};
use drawing_ir::layout_bridge::LayoutEngineOptions;
use drawing_ir::layout_problem::{LayoutProblem, LayoutState};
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

/// Component-scoped layout schedule used by the pack path (T-065): the same
/// table-driven dot phases truncated before `dot.postproc`/`dot.publish`,
/// because the per-component state is merged and postprocessed globally.
pub(crate) fn dot_component_layout_schedule() -> Schedule {
    let mut schedule = dot_layout_schedule();
    schedule.entries.retain(|entry| match entry {
        drawing_ir::pass::Entry::Pass(pass) => {
            pass.name != "dot.postproc" && pass.name != "dot.publish"
        }
        _ => true,
    });
    schedule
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
    run_dot_layout_schedule_with(g, ctx, path, None, None, &[], false)
}

#[allow(
    clippy::too_many_arguments,
    reason = "scheduled phase executor threads optional LayoutState publication mode"
)]
fn run_dot_layout_schedule_with(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    path: &[usize],
    problem: Option<&LayoutProblem>,
    layout_state: Option<&mut LayoutState>,
    edge_slots: &[Option<usize>],
    legacy_box_geometry: bool,
) -> Result<(), LayoutFailure> {
    let schedule = dot_layout_schedule();
    execute_dot_schedule(
        g,
        ctx,
        path,
        problem,
        layout_state,
        edge_slots,
        &schedule,
        legacy_box_geometry,
    )?;
    Ok(())
}

#[allow(
    clippy::too_many_arguments,
    reason = "scheduled phase executor threads optional LayoutProblem/LayoutState publication"
)]
fn execute_dot_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    path: &[usize],
    problem: Option<&LayoutProblem>,
    layout_state: Option<&mut LayoutState>,
    edge_slots: &[Option<usize>],
    schedule: &Schedule,
    legacy_box_geometry: bool,
) -> Result<DotState, LayoutFailure> {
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

    let (result, failure) = {
        let mut scope = DotScheduleScope {
            graph: g,
            ctx,
            state: &mut st,
            path,
            maxphase,
            failure: None,
            problem,
            layout_state,
            edge_slots,
            legacy_box_geometry,
        };
        let result = manager.run(&mut scope, schedule);
        (result, scope.failure.take())
    };
    drop(manager);
    if let Some(failure) = failure {
        return Err(failure);
    }
    result.map_err(|error| LayoutFailure::Aborted {
        message: error.to_string().into(),
        anchor: "layout/dot/schedule",
    })?;
    Ok(st)
}

/// Execute one component's dot layout phases through the component schedule.
pub(crate) fn dot_component_layout_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    path: &[usize],
) -> Result<DotState, LayoutFailure> {
    let schedule = dot_component_layout_schedule();
    execute_dot_schedule(g, ctx, path, None, None, &[], &schedule, false)
}

#[cfg(feature = "layout-dot")]
#[allow(
    dead_code,
    reason = "exercised by the LayoutProblem/LayoutState phase equivalence gate"
)]
pub(crate) fn dot_layout_state_via_schedule(
    problem: &LayoutProblem,
    options: &LayoutEngineOptions,
    previous: Option<&LayoutState>,
) -> Result<LayoutState, LayoutFailure> {
    dot_layout_state_via_schedule_with_geometry(problem, options, previous, false)
}

#[cfg(feature = "layout-layered")]
#[allow(
    dead_code,
    reason = "exercised by the layered profile fallback equivalence gate"
)]
pub(crate) fn dot_layout_state_via_schedule_legacy_box(
    problem: &LayoutProblem,
    options: &LayoutEngineOptions,
    previous: Option<&LayoutState>,
) -> Result<LayoutState, LayoutFailure> {
    dot_layout_state_via_schedule_with_geometry(problem, options, previous, true)
}

fn dot_layout_state_via_schedule_with_geometry(
    problem: &LayoutProblem,
    options: &LayoutEngineOptions,
    previous: Option<&LayoutState>,
    legacy_box_geometry: bool,
) -> Result<LayoutState, LayoutFailure> {
    let effective =
        crate::layout::profile::effective_engine_for_options(gvc::Engine::Dot, options)?;
    if effective != gvc::Engine::Dot
        && let Some(direct) = crate::layout::adapter::profile_fallback_state(
            gvc::Engine::Dot,
            effective,
            problem,
            options,
            previous,
        )
    {
        return direct;
    }
    let (mut graph, edge_slots) =
        crate::layout::adapter::prepare_cgraph(gvc::Engine::Dot, problem, options, previous);
    graph.layout.charset = crate::common::shape::html::find_charset(&graph);
    let mut ctx = LayoutCtx::default();
    ctx.concentrate = crate::common::map_bool(
        graph
            .attr(&[], crate::cgraph::model::AttrCat::Graph, "concentrate")
            .unwrap_or_default(),
    );
    if effective != gvc::Engine::Dot {
        gvc::layout(&mut graph, gvc::Engine::Dot)?;
        return Ok(crate::layout::adapter::publish_state(
            &graph,
            problem,
            &edge_slots,
        ));
    }
    if !schedule_applicable(&graph) {
        let st = dotinit::dot_layout_state_core(&mut graph, &mut ctx)?;
        return Ok(
            crate::layout::adapter::dot_state_to_layout_state_box_geometry(
                problem,
                &st,
                &edge_slots,
            ),
        );
    }
    let mut state = LayoutState::for_problem(problem);
    run_dot_layout_schedule_with(
        &mut graph,
        &mut ctx,
        &[],
        Some(problem),
        Some(&mut state),
        &edge_slots,
        legacy_box_geometry,
    )?;
    Ok(state)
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
    problem: Option<&'a LayoutProblem>,
    layout_state: Option<&'a mut LayoutState>,
    edge_slots: &'a [Option<usize>],
    legacy_box_geometry: bool,
}

impl ExecutionScope for DotScheduleScope<'_> {
    fn content_hash(&self) -> u64 {
        layout_state_hash(self.state)
    }

    fn anchor_children(&self, kind: AnchorKind) -> Vec<Anchor> {
        module_anchor_children(kind)
    }

    fn with_anchor(
        &mut self,
        anchor: &Anchor,
        f: &mut dyn FnMut(&mut Self) -> Result<(), PassError>,
    ) -> Result<bool, PassError> {
        with_module_anchor(self, anchor, f)
    }
}

fn record_failure(
    scope: &mut DotScheduleScope<'_>,
    pass: &str,
    failure: LayoutFailure,
) -> Result<(), PassError> {
    crate::layout::schedule::record_failure(&mut scope.failure, pass, failure)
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
        if scope.problem.is_some() && scope.layout_state.is_some() {
            let result = {
                let DotScheduleScope {
                    state,
                    problem,
                    layout_state,
                    edge_slots,
                    legacy_box_geometry,
                    ..
                } = scope;
                let problem = problem.expect("checked");
                let layout_state = layout_state.as_deref_mut().expect("checked");
                if *legacy_box_geometry {
                    *layout_state = crate::layout::adapter::dot_state_to_layout_state_box_geometry(
                        problem, state, edge_slots,
                    );
                    Ok(())
                } else {
                    phase::phase_publish_layout_state(problem, layout_state, state, edge_slots)
                }
            };
            return match result {
                Ok(()) => Ok(()),
                Err(failure) => record_failure(scope, "dot.publish", failure),
            };
        }
        run_phase(scope, "dot.publish", ctx, phase::phase_publish)
    }
}

/// Documented deterministic FNV-1a hash over the DOT working state.
///
/// It exists for analysis invalidation and provenance only; it never feeds the
/// rendered output.
pub(crate) fn layout_state_hash(st: &DotState) -> u64 {
    let mut hash = ScopeHasher::new(b"dot-layout");
    hash.u64(st.n_real_nodes as u64);
    hash.u64(st.n_real_edges as u64);
    hash.u64(st.graphs.len() as u64);
    for node in &st.node {
        hash.i32(node.rank);
        hash.i32(node.order);
        hash.u64(node.coord.0.to_bits());
        hash.u64(node.coord.1.to_bits());
    }
    for edge in &st.edge {
        hash.u64(edge.tail as u64);
        hash.u64(edge.head as u64);
        hash.i32(edge.weight);
        hash.i32(edge.minlen);
        if let Some(splines) = &edge.spl {
            hash.u64(splines.list.len() as u64);
            for bezier in &splines.list {
                hash.u64(bezier.list.len() as u64);
                for point in &bezier.list {
                    hash.u64(point.0.to_bits());
                    hash.u64(point.1.to_bits());
                }
            }
        }
    }
    for graph in &st.graphs {
        hash.u64(graph.minrank as u64);
        hash.u64(graph.maxrank as u64);
        hash.u64(graph.bb.0.0.to_bits());
        hash.u64(graph.bb.0.1.to_bits());
        hash.u64(graph.bb.1.0.to_bits());
        hash.u64(graph.bb.1.1.to_bits());
    }
    hash.finish()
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

    #[test]
    fn component_schedule_truncates_before_postproc_and_publish() {
        let names: Vec<String> = dot_component_layout_schedule()
            .entries
            .iter()
            .filter_map(|entry| match entry {
                drawing_ir::pass::Entry::Pass(pass) => Some(pass.name.clone()),
                drawing_ir::pass::Entry::Nested { .. } => None,
            })
            .collect();
        assert_eq!(
            names,
            [
                "dot.prepare",
                "dot.rank",
                "dot.order",
                "dot.position",
                "dot.route"
            ]
        );
    }

    #[cfg(feature = "layout-dot")]
    #[test]
    fn component_schedule_matches_atomic_component_layout() {
        use crate::layout::support::ccomps;

        fn prepare(source: &str) -> (Graph, Vec<Vec<usize>>) {
            let mut g = crate::cgraph::parser::parse_dot(source).expect("parse dot");
            g.layout.charset = crate::common::shape::html::find_charset(&g);
            let comps = ccomps::cccomps(&g, &mut |_| {});
            let views = ccomps::build_component_views(&mut g, &comps);
            (g, views.into_iter().map(|view| view.path).collect())
        }

        let source = "digraph parts { a -> b; c -> d [label=\"e\"]; e; f -> f; }";
        let (mut g_atomic, atomic_paths) = prepare(source);
        let (mut g_sched, sched_paths) = prepare(source);
        assert_eq!(atomic_paths, sched_paths);
        let mut atomic_ctx = LayoutCtx::default();
        let mut sched_ctx = LayoutCtx::default();
        for (atomic_path, sched_path) in atomic_paths.iter().zip(&sched_paths) {
            let atomic = crate::layout::dot::dotinit::dot_layout_at(
                &mut g_atomic,
                &mut atomic_ctx,
                atomic_path,
            )
            .expect("atomic component");
            let scheduled =
                dot_component_layout_via_schedule(&mut g_sched, &mut sched_ctx, sched_path)
                    .expect("scheduled component");
            assert_eq!(
                layout_state_hash(&atomic),
                layout_state_hash(&scheduled),
                "component {sched_path:?}: dot component schedule differs from atomic"
            );
        }
    }

    #[cfg(feature = "layout-dot")]
    #[test]
    fn direct_state_publish_matches_graphviz_algorithm_state() {
        use crate::gvc::Engine;
        use crate::layout_algorithm::GraphvizAlgorithm;
        use drawing_ir::CsrRange;
        use drawing_ir::layout_engine::LayoutAlgorithm;
        use drawing_ir::layout_problem::{
            LayoutEndpoint, LayoutLabel, LayoutPort, ProblemCluster, ProblemEdge, ProblemNode,
        };

        fn node(id: &str, width: f64, height: f64) -> ProblemNode {
            ProblemNode {
                id: id.into(),
                width,
                height,
                label: Some(LayoutLabel {
                    text: id.into(),
                    width: 20.0,
                    height: 12.0,
                }),
                ..ProblemNode::default()
            }
        }
        fn edge(id: &str, source: u32, target: u32) -> ProblemEdge {
            ProblemEdge {
                id: id.into(),
                source: LayoutEndpoint::Node(source),
                target: LayoutEndpoint::Node(target),
                ..ProblemEdge::default()
            }
        }

        let mut problems = Vec::new();
        problems.push(LayoutProblem {
            nodes: vec![
                node("a", 72.0, 36.0),
                node("b", 90.0, 40.0),
                node("c", 60.0, 30.0),
            ],
            edges: vec![edge("ab", 0, 1), edge("bc", 1, 2)],
            ..LayoutProblem::default()
        });
        let mut labelled = LayoutProblem {
            nodes: vec![node("a", 72.0, 36.0), node("b", 72.0, 36.0)],
            edges: vec![ProblemEdge {
                id: "ab".into(),
                source: LayoutEndpoint::Node(0),
                target: LayoutEndpoint::Node(1),
                label: Some(LayoutLabel {
                    text: "edge".into(),
                    width: 18.0,
                    height: 12.0,
                }),
                source_port: Some("p".into()),
                target_port: Some("q".into()),
                routing_kind: None,
                name: None,
            }],
            ports: vec![
                LayoutPort {
                    name: "p".into(),
                    compass: None,
                },
                LayoutPort {
                    name: "q".into(),
                    compass: None,
                },
            ],
            ..LayoutProblem::default()
        };
        labelled.nodes[0].ports = CsrRange::new(0, 1);
        labelled.nodes[1].ports = CsrRange::new(1, 1);
        problems.push(labelled);
        let mut cyclic = LayoutProblem {
            nodes: vec![node("a", 72.0, 36.0), node("b", 72.0, 36.0)],
            edges: vec![
                edge("ab", 0, 1),
                edge("ba", 1, 0),
                edge("self", 0, 0),
                edge("ab2", 0, 1),
            ],
            clusters: vec![ProblemCluster {
                attrs: Default::default(),
                id: "c0".into(),
                parent: None,
                label: Some(LayoutLabel {
                    text: "cluster".into(),
                    width: 30.0,
                    height: 14.0,
                }),
            }],
            ..LayoutProblem::default()
        };
        cyclic.nodes[0].parent = Some(0);
        cyclic.rebuild_indexes();
        problems.push(cyclic);

        for (i, problem) in problems.iter().enumerate() {
            let mut options = LayoutEngineOptions::default();
            options.rankdir = if i == 2 {
                drawing_ir::layout_bridge::RankDir::Lr
            } else {
                drawing_ir::layout_bridge::RankDir::Tb
            };
            let expected = crate::layout::adapter::legacy_state_from_cgraph(
                Engine::Dot,
                problem,
                &options,
                None,
            )
            .unwrap_or_else(|e| panic!("problem {i}: cgraph state failed: {e:?}"));
            let algorithm = GraphvizAlgorithm::new(Engine::Dot);
            let mut public = LayoutState::for_problem(problem);
            algorithm
                .layout(problem, &options, &mut public, None)
                .unwrap_or_else(|e| panic!("problem {i}: algorithm failed: {e:?}"));
            assert_eq!(
                expected, public,
                "problem {i}: GraphvizAlgorithm state mismatch"
            );
            let direct = dot_layout_state_via_schedule(problem, &options, None)
                .unwrap_or_else(|e| panic!("problem {i}: direct state failed: {e:?}"));
            assert_eq!(expected, direct, "problem {i}: LayoutState mismatch");
        }
    }
}

#[cfg(feature = "layout-layered")]
#[allow(
    dead_code,
    reason = "exercised by the layered schedule equivalence gate"
)]
mod layered_schedule {
    use super::*;
    use crate::layout::dot::dotinit::{
        LayeredPrep, layered_apply_phase, layered_layout_phase, layered_prepare,
    };
    use drawing_ir::pass::{
        Anchor, AnchorKind, ExecutionScope, LayoutPass, PassContext, PassError, PassManager,
        Schedule,
    };

    pub(super) fn layered_layout_schedule() -> Schedule {
        drawing_ir::pass::algorithm_layout_schedule("layered")
            .expect("layered layout schedule is declared in algorithms.td")
    }

    struct LayeredScope<'a> {
        graph: &'a mut Graph,
        ctx: &'a mut LayoutCtx,
        prep: Option<LayeredPrep>,
        state: Option<DotState>,
        failure: Option<LayoutFailure>,
        problem: Option<&'a LayoutProblem>,
        layout_state: Option<&'a mut LayoutState>,
        edge_slots: &'a [Option<usize>],
    }

    impl ExecutionScope for LayeredScope<'_> {
        fn content_hash(&self) -> u64 {
            let mut hash = ScopeHasher::new(b"layered-layout");
            hash.u64(self.graph.iter_nodes().count() as u64);
            hash.u64(self.graph.edges.len() as u64);
            hash.bool(self.prep.is_some());
            hash.bool(self.state.is_some());
            if let Some(st) = &self.state {
                hash.u64(layout_state_hash(st));
            }
            hash.finish()
        }

        fn anchor_children(&self, kind: AnchorKind) -> Vec<Anchor> {
            module_anchor_children(kind)
        }

        fn with_anchor(
            &mut self,
            anchor: &Anchor,
            f: &mut dyn FnMut(&mut Self) -> Result<(), PassError>,
        ) -> Result<bool, PassError> {
            with_module_anchor(self, anchor, f)
        }
    }

    #[derive(Clone, Copy)]
    enum Phase {
        Prepare,
        Layout,
        Apply,
    }

    struct PhasePass {
        name: String,
        phase: Phase,
    }

    impl LayoutPass<LayeredScope<'_>> for PhasePass {
        fn name(&self) -> &str {
            &self.name
        }

        fn run(
            &mut self,
            scope: &mut LayeredScope<'_>,
            _ctx: &mut PassContext<'_>,
        ) -> Result<(), PassError> {
            let pass_name = self.name.clone();
            let LayeredScope {
                graph,
                ctx,
                prep,
                state,
                failure,
                problem,
                layout_state,
                edge_slots,
            } = scope;
            match self.phase {
                Phase::Prepare => match layered_prepare(graph, ctx) {
                    Ok(data) => {
                        *prep = Some(data);
                        Ok(())
                    }
                    Err(err) => crate::layout::schedule::record_failure(failure, &pass_name, err),
                },
                Phase::Layout => {
                    let Some(data) = prep.as_mut() else {
                        return Err(PassError::Failed {
                            pass: pass_name,
                            message: "layered.prepare did not run".to_string(),
                        });
                    };
                    match layered_layout_phase(graph, ctx, data) {
                        Ok(layered) => {
                            *state = Some(layered);
                            Ok(())
                        }
                        Err(err) => {
                            crate::layout::schedule::record_failure(failure, &pass_name, err)
                        }
                    }
                }
                Phase::Apply => {
                    let Some(data) = prep.as_ref() else {
                        return Err(PassError::Failed {
                            pass: pass_name,
                            message: "layered.prepare did not run".to_string(),
                        });
                    };
                    let Some(layered) = state.as_mut() else {
                        return Err(PassError::Failed {
                            pass: pass_name,
                            message: "layered.layout did not run".to_string(),
                        });
                    };
                    match layered_apply_phase(graph, data, layered) {
                        Ok(()) => {
                            if let (Some(problem), Some(layout_state)) =
                                (*problem, layout_state.as_deref_mut())
                            {
                                *layout_state =
                                    crate::layout::adapter::dot_state_to_layout_state_box_geometry(
                                        problem, layered, edge_slots,
                                    );
                            }
                            Ok(())
                        }
                        Err(err) => {
                            crate::layout::schedule::record_failure(failure, &pass_name, err)
                        }
                    }
                }
            }
        }
    }

    fn layered_layout_via_schedule_with(
        g: &mut Graph,
        ctx: &mut LayoutCtx,
        problem: Option<&LayoutProblem>,
        layout_state: Option<&mut LayoutState>,
        edge_slots: &[Option<usize>],
    ) -> Result<(), LayoutFailure> {
        let schedule = layered_layout_schedule();
        let mut manager: PassManager<LayeredScope<'_>> = PassManager::new();
        for phase in [Phase::Prepare, Phase::Layout, Phase::Apply] {
            let suffix = match phase {
                Phase::Prepare => "prepare",
                Phase::Layout => "layout",
                Phase::Apply => "apply",
            };
            manager.register_layout(PhasePass {
                name: format!("layered.{suffix}"),
                phase,
            });
        }
        let mut scope = LayeredScope {
            graph: g,
            ctx,
            prep: None,
            state: None,
            failure: None,
            problem,
            layout_state,
            edge_slots,
        };
        let result = manager.run(&mut scope, &schedule);
        if let Some(failure) = scope.failure.take() {
            return Err(failure);
        }
        result.map_err(|error| LayoutFailure::Aborted {
            message: error.to_string().into(),
            anchor: "layout/layered/schedule",
        })
    }

    pub fn layered_layout_via_schedule(
        g: &mut Graph,
        ctx: &mut LayoutCtx,
    ) -> Result<(), LayoutFailure> {
        layered_layout_via_schedule_with(g, ctx, None, None, &[])
    }

    #[allow(
        dead_code,
        reason = "exercised by the LayoutProblem/LayoutState phase equivalence gate"
    )]
    pub fn layered_layout_state_via_schedule(
        problem: &LayoutProblem,
        options: &LayoutEngineOptions,
        previous: Option<&LayoutState>,
    ) -> Result<LayoutState, LayoutFailure> {
        let (mut graph, edge_slots) = crate::layout::adapter::prepare_cgraph(
            crate::gvc::Engine::Layered,
            problem,
            options,
            previous,
        );
        graph.layout.charset = crate::common::shape::html::find_charset(&graph);
        let mut ctx = LayoutCtx::default();
        ctx.concentrate = crate::common::map_bool(
            graph
                .attr(&[], crate::cgraph::model::AttrCat::Graph, "concentrate")
                .unwrap_or_default(),
        );
        if crate::layout::profile::effective_engine(&graph, crate::gvc::Engine::Layered)?
            != crate::gvc::Engine::Layered
        {
            return super::dot_layout_state_via_schedule_legacy_box(problem, options, previous);
        }
        let mut state = LayoutState::for_problem(problem);
        layered_layout_via_schedule_with(
            &mut graph,
            &mut ctx,
            Some(problem),
            Some(&mut state),
            &edge_slots,
        )?;
        Ok(state)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn parse(source: &str) -> Graph {
            let mut g = crate::cgraph::parser::parse_dot(source).expect("parse dot");
            g.layout.charset = crate::common::shape::html::find_charset(&g);
            g
        }

        #[test]
        fn layered_schedule_lists_the_phase_passes_in_order() {
            let schedule = layered_layout_schedule();
            let names: Vec<String> = schedule
                .entries
                .iter()
                .map(|entry| match entry {
                    drawing_ir::pass::Entry::Pass(pass) => pass.name.clone(),
                    drawing_ir::pass::Entry::Nested { .. } => "<nested>".to_string(),
                })
                .collect();
            assert_eq!(
                names,
                ["layered.prepare", "layered.layout", "layered.apply"]
            );
        }

        #[test]
        fn layered_schedule_matches_atomic_layout() {
            for source in [
                r#"digraph G { a -> b -> c; }"#,
                r#"digraph G { direction=LR; a -> b; a -> c; b -> d; c -> d; }"#,
                r#"digraph G { subgraph cluster_0 { label="c"; a -> b; } b -> c; }"#,
                r#"digraph G { port_constraints=fixed_side; a -> b [tailport=e, headport=w]; }"#,
                r#"digraph G { edge_routing=spline; a -> b; b -> c; }"#,
            ] {
                let mut atomic_g = parse(source);
                let mut atomic_ctx = LayoutCtx::default();
                crate::layout::dot::dotinit::layered_layout(&mut atomic_g, &mut atomic_ctx)
                    .expect("atomic layered");
                let mut sched_g = parse(source);
                let mut sched_ctx = LayoutCtx::default();
                layered_layout_via_schedule(&mut sched_g, &mut sched_ctx)
                    .expect("scheduled layered");
                assert_eq!(atomic_g.layout, sched_g.layout);
                let mut prod_g = parse(source);
                crate::gvc::layout(&mut prod_g, crate::gvc::Engine::Layered)
                    .expect("production layered");
                assert_eq!(atomic_g.layout, prod_g.layout);
            }
        }

        #[test]
        fn layered_direct_state_matches_atomic_legacy_and_algorithm_hashes() {
            use crate::layout::schedule::typed_layout_state_hash;
            use crate::layout_algorithm::GraphvizAlgorithm;
            use drawing_ir::layout_bridge::{EngineValue, LayoutEngineOptions};
            use drawing_ir::layout_engine::LayoutAlgorithm;
            use drawing_ir::layout_problem::{
                LayoutEndpoint, LayoutLabel, LayoutProblem, LayoutState, ProblemCluster,
                ProblemEdge, ProblemNode,
            };

            fn node(id: &str, width: f64, height: f64) -> ProblemNode {
                ProblemNode {
                    id: id.into(),
                    width,
                    height,
                    label: Some(LayoutLabel {
                        text: id.into(),
                        width: 14.0,
                        height: 12.0,
                    }),
                    ..ProblemNode::default()
                }
            }
            fn edge(id: &str, source: u32, target: u32) -> ProblemEdge {
                ProblemEdge {
                    id: id.into(),
                    source: LayoutEndpoint::Node(source),
                    target: LayoutEndpoint::Node(target),
                    ..ProblemEdge::default()
                }
            }
            let mut basic = LayoutProblem {
                nodes: vec![
                    node("a", 72.0, 36.0),
                    node("b", 90.3, 40.7),
                    node("c", 60.0, 30.0),
                ],
                edges: vec![edge("ab", 0, 1), edge("bc", 1, 2)],
                ..LayoutProblem::default()
            };
            basic.rebuild_indexes();
            let mut clustered = LayoutProblem {
                nodes: vec![
                    node("a", 72.0, 36.0),
                    node("b", 72.0, 36.0),
                    node("c", 72.0, 36.0),
                ],
                edges: vec![edge("ab", 0, 1), edge("bc", 1, 2)],
                clusters: vec![ProblemCluster {
                    attrs: Default::default(),
                    id: "c0".into(),
                    parent: None,
                    label: Some(LayoutLabel {
                        text: "group".into(),
                        width: 30.0,
                        height: 14.0,
                    }),
                }],
                ..LayoutProblem::default()
            };
            clustered.nodes[0].parent = Some(0);
            clustered.rebuild_indexes();
            let mut spline = LayoutEngineOptions::default();
            spline
                .engine_specific
                .insert("edge_routing".into(), EngineValue::Str("spline".into()));
            let fixtures: [(&LayoutProblem, LayoutEngineOptions); 3] = [
                (&basic, LayoutEngineOptions::default()),
                (&clustered, LayoutEngineOptions::default()),
                (&basic, spline),
            ];
            for (fixture, (problem, options)) in fixtures.iter().enumerate() {
                let expected = crate::layout::adapter::legacy_state_from_cgraph(
                    crate::gvc::Engine::Layered,
                    problem,
                    options,
                    None,
                )
                .unwrap_or_else(|e| panic!("fixture {fixture}: legacy state failed: {e:?}"));
                let (mut graph, edge_slots) = crate::layout::adapter::prepare_cgraph(
                    crate::gvc::Engine::Layered,
                    problem,
                    options,
                    None,
                );
                graph.layout.charset = crate::common::shape::html::find_charset(&graph);
                let mut ctx = LayoutCtx::default();
                ctx.concentrate = crate::common::map_bool(
                    graph
                        .attr(&[], crate::cgraph::model::AttrCat::Graph, "concentrate")
                        .unwrap_or_default(),
                );
                crate::layout::dot::dotinit::layered_layout(&mut graph, &mut ctx)
                    .unwrap_or_else(|e| panic!("fixture {fixture}: atomic layered failed: {e:?}"));
                let atomic = crate::layout::adapter::publish_state(&graph, problem, &edge_slots);
                let direct = layered_layout_state_via_schedule(problem, options, None)
                    .unwrap_or_else(|e| panic!("fixture {fixture}: direct state failed: {e:?}"));
                let mut published = LayoutState::for_problem(problem);
                GraphvizAlgorithm::new(crate::gvc::Engine::Layered)
                    .layout(problem, options, &mut published, None)
                    .unwrap_or_else(|e| panic!("fixture {fixture}: algorithm failed: {e:?}"));
                assert_eq!(direct, expected, "fixture {fixture}: direct vs legacy");
                assert_eq!(direct, atomic, "fixture {fixture}: direct vs atomic");
                assert_eq!(direct, published, "fixture {fixture}: direct vs algorithm");
                assert_eq!(
                    typed_layout_state_hash(&direct),
                    typed_layout_state_hash(&expected),
                    "fixture {fixture}: direct-vs-published state hash"
                );
                assert_eq!(
                    typed_layout_state_hash(&direct),
                    typed_layout_state_hash(&atomic),
                    "fixture {fixture}: atomic-vs-scheduled state hash"
                );
                assert_eq!(
                    typed_layout_state_hash(&direct),
                    typed_layout_state_hash(&published),
                    "fixture {fixture}: direct-vs-algorithm state hash"
                );
            }

            let mut profile = LayoutEngineOptions::default();
            profile
                .engine_specific
                .insert("profile".into(), EngineValue::Str("graphviz".into()));
            let expected = crate::layout::adapter::legacy_state_from_cgraph(
                crate::gvc::Engine::Layered,
                &basic,
                &profile,
                None,
            )
            .expect("profile=graphviz legacy state");
            let direct = layered_layout_state_via_schedule(&basic, &profile, None)
                .expect("profile=graphviz direct state");
            let mut published = LayoutState::for_problem(&basic);
            GraphvizAlgorithm::new(crate::gvc::Engine::Layered)
                .layout(&basic, &profile, &mut published, None)
                .expect("profile=graphviz algorithm");
            assert_eq!(direct, expected);
            assert_eq!(direct, published);
            assert_eq!(
                typed_layout_state_hash(&direct),
                typed_layout_state_hash(&expected)
            );

            let mut packed = LayoutProblem {
                nodes: vec![
                    node("a", 72.0, 36.0),
                    node("b", 90.3, 40.7),
                    node("c", 60.0, 30.0),
                    node("d", 72.0, 36.0),
                ],
                edges: vec![edge("ab", 0, 1), edge("cd", 2, 3)],
                ..LayoutProblem::default()
            };
            packed.rebuild_indexes();
            let mut packed_options = LayoutEngineOptions::default();
            packed_options
                .engine_specific
                .insert("profile".into(), EngineValue::Str("graphviz".into()));
            packed_options
                .engine_specific
                .insert("pack".into(), EngineValue::Int(0));
            let expected = crate::layout::adapter::legacy_state_from_cgraph(
                crate::gvc::Engine::Layered,
                &packed,
                &packed_options,
                None,
            )
            .expect("packed profile=graphviz legacy state");
            let direct = layered_layout_state_via_schedule(&packed, &packed_options, None)
                .expect("packed profile=graphviz direct state");
            let mut published = LayoutState::for_problem(&packed);
            GraphvizAlgorithm::new(crate::gvc::Engine::Layered)
                .layout(&packed, &packed_options, &mut published, None)
                .expect("packed profile=graphviz algorithm");
            assert_eq!(direct, expected, "packed profile fallback direct vs legacy");
            assert_eq!(
                direct, published,
                "packed profile fallback direct vs algorithm"
            );
            assert_eq!(
                typed_layout_state_hash(&direct),
                typed_layout_state_hash(&expected)
            );
        }
    }
}
#[cfg(feature = "layout-layered")]
pub use layered_schedule::{layered_layout_state_via_schedule, layered_layout_via_schedule};
