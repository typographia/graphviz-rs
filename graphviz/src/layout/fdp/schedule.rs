//! FDP layout-level schedule (T-065).
use crate::cgraph::model::Graph;
use crate::layout::fdp::{
    FdpPrep, fdp_layout_phase, fdp_postprocess_phase, fdp_prepare, fdp_publish_phase,
};
use crate::layout::schedule::{FourPhaseEngine, run_four_phase};
use crate::layout::{LayoutCtx, LayoutFailure};
use drawing_ir::layout_bridge::LayoutEngineOptions;
use drawing_ir::layout_problem::{LayoutProblem, LayoutState};
use drawing_ir::pass::Schedule;

pub fn fdp_layout_schedule() -> Schedule {
    drawing_ir::pass::algorithm_layout_schedule("fdp")
        .expect("fdp layout schedule is declared in algorithms.td")
}

struct FdpPhases<'a> {
    graph: &'a mut Graph,
    ctx: &'a mut LayoutCtx,
    edge_slots: &'a [Option<usize>],
}

impl FourPhaseEngine for FdpPhases<'_> {
    type Prep = FdpPrep;
    type Post = Option<crate::layout::neato::postproc::PostState>;
    const NAME: &'static str = "fdp";

    fn prepare(&mut self) -> Result<FdpPrep, LayoutFailure> {
        fdp_prepare(self.graph, self.ctx)
    }

    fn layout(&mut self, prep: &mut FdpPrep) -> Result<(), LayoutFailure> {
        fdp_layout_phase(self.graph, self.ctx, prep)
    }

    fn postproc(
        &mut self,
        prep: &mut FdpPrep,
    ) -> Result<Option<crate::layout::neato::postproc::PostState>, LayoutFailure> {
        fdp_postprocess_phase(self.graph, self.ctx, prep)
    }

    fn publish(
        &mut self,
        prep: &mut FdpPrep,
        post: &Option<crate::layout::neato::postproc::PostState>,
        problem: Option<&LayoutProblem>,
        state: Option<&mut LayoutState>,
    ) -> Result<(), LayoutFailure> {
        fdp_publish_phase(self.graph, prep, post.as_ref());
        if let (Some(problem), Some(state)) = (problem, state) {
            let cluster_paths = self.graph.layout.cluster_paths.clone();
            *state = match post.as_ref() {
                Some(post) => crate::layout::adapter::post_state_to_layout_state(
                    problem,
                    post,
                    &cluster_paths,
                    self.edge_slots,
                ),
                None => crate::layout::adapter::publish_state(self.graph, problem, self.edge_slots),
            };
        }
        Ok(())
    }

    fn counts(&self) -> (usize, usize) {
        (self.graph.iter_nodes().count(), self.graph.edges.len())
    }

    fn finish(&mut self, prep: Option<&mut FdpPrep>) {
        if let Some(prep) = prep {
            prep.streams.store_to(&mut self.ctx.process_streams);
        }
    }
}

#[allow(dead_code, reason = "exercised by the fdp schedule equivalence gate")]
pub fn fdp_layout_via_schedule(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    let schedule = fdp_layout_schedule();
    let mut phases = FdpPhases {
        graph: g,
        ctx,
        edge_slots: &[],
    };
    run_four_phase(&mut phases, &schedule, None, None)
}

#[cfg(feature = "layout-fdp")]
#[allow(
    dead_code,
    reason = "exercised by the LayoutProblem/LayoutState phase equivalence gate"
)]
pub(crate) fn fdp_layout_state_via_schedule(
    problem: &LayoutProblem,
    options: &LayoutEngineOptions,
    previous: Option<&LayoutState>,
) -> Result<LayoutState, LayoutFailure> {
    let effective =
        crate::layout::profile::effective_engine_for_options(crate::gvc::Engine::Fdp, options)?;
    if effective != crate::gvc::Engine::Fdp
        && let Some(direct) = crate::layout::adapter::profile_fallback_state(
            crate::gvc::Engine::Fdp,
            effective,
            problem,
            options,
            previous,
        )
    {
        return direct;
    }
    let (mut graph, edge_slots) =
        crate::layout::adapter::prepare_cgraph(crate::gvc::Engine::Fdp, problem, options, previous);
    graph.layout.charset = crate::common::shape::html::find_charset(&graph);
    let mut ctx = LayoutCtx::default();
    ctx.concentrate = crate::common::map_bool(
        graph
            .attr(&[], crate::cgraph::model::AttrCat::Graph, "concentrate")
            .unwrap_or_default(),
    );
    if effective != crate::gvc::Engine::Fdp {
        crate::gvc::layout(&mut graph, crate::gvc::Engine::Fdp)?;
        return Ok(crate::layout::adapter::publish_state(
            &graph,
            problem,
            &edge_slots,
        ));
    }
    let mut state = LayoutState::for_problem(problem);
    let schedule = fdp_layout_schedule();
    let mut phases = FdpPhases {
        graph: &mut graph,
        ctx: &mut ctx,
        edge_slots: &edge_slots,
    };
    run_four_phase(&mut phases, &schedule, Some(problem), Some(&mut state))?;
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

    fn ctx_for(g: &Graph) -> LayoutCtx {
        let mut ctx = LayoutCtx::default();
        ctx.concentrate = crate::common::map_bool(
            g.attr(&[], crate::cgraph::model::AttrCat::Graph, "concentrate")
                .unwrap_or_default(),
        );
        ctx
    }

    fn fixtures() -> Vec<(&'static str, &'static str)> {
        vec![
            ("chain", r#"digraph G { start=1; a -> b -> c; }"#),
            (
                "diamond",
                r#"digraph G { start=1; a -> b; a -> c; b -> d; c -> d; }"#,
            ),
            (
                "labels",
                r#"digraph G { start=1; a -> b [label="edge"]; b -> c [taillabel="t", headlabel="h"]; }"#,
            ),
            (
                "cluster",
                r#"digraph G { start=1; subgraph cluster_a { label="A"; a -> b; } c -> a; }"#,
            ),
        ]
    }

    #[test]
    fn fdp_schedule_lists_the_phase_passes_in_order() {
        let schedule = fdp_layout_schedule();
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
            ["fdp.prepare", "fdp.layout", "fdp.postproc", "fdp.publish"]
        );
    }

    #[test]
    fn fdp_schedule_matches_atomic_layout() {
        for (name, source) in fixtures() {
            let mut atomic_g = parse(source);
            let mut atomic_ctx = ctx_for(&atomic_g);
            crate::layout::fdp::fdp_layout_direct(&mut atomic_g, &mut atomic_ctx)
                .unwrap_or_else(|e| panic!("{name}: atomic fdp failed: {e:?}"));
            let mut sched_g = parse(source);
            let mut sched_ctx = ctx_for(&sched_g);
            fdp_layout_via_schedule(&mut sched_g, &mut sched_ctx)
                .unwrap_or_else(|e| panic!("{name}: scheduled fdp failed: {e:?}"));
            assert_eq!(
                atomic_g.layout, sched_g.layout,
                "{name}: fdp layout rows differ between atomic and scheduled paths"
            );
        }
    }

    #[test]
    fn fdp_schedule_preserves_routed_splines() {
        let source = r#"digraph G { start=1; splines=true; a -> b -> c; }"#;
        let mut direct = parse(source);
        let mut direct_ctx = ctx_for(&direct);
        crate::layout::fdp::fdp_layout_direct(&mut direct, &mut direct_ctx).expect("direct fdp");
        let mut sched = parse(source);
        let mut sched_ctx = ctx_for(&sched);
        fdp_layout_via_schedule(&mut sched, &mut sched_ctx).expect("scheduled fdp");
        assert_eq!(direct.layout, sched.layout);
        assert!(
            sched
                .layout
                .splines
                .iter()
                .flatten()
                .any(|spline| !spline.list.is_empty()),
            "fdp postprocess/publication dropped routed splines"
        );
    }

    #[cfg(feature = "layout-fdp")]
    #[test]
    fn direct_state_publish_matches_graphviz_algorithm_state() {
        use crate::gvc::Engine;
        use crate::layout_algorithm::GraphvizAlgorithm;
        use drawing_ir::layout_engine::LayoutAlgorithm;
        use drawing_ir::layout_problem::{
            LayoutEndpoint, LayoutLabel, LayoutProblem, ProblemCluster, ProblemEdge, ProblemNode,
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
        let mut with_cluster = LayoutProblem {
            nodes: vec![node("a", 72.0, 36.0), node("b", 72.0, 36.0)],
            edges: vec![edge("ab", 0, 1)],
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
        with_cluster.nodes[0].parent = Some(0);
        with_cluster.nodes[1].parent = Some(0);
        with_cluster.rebuild_indexes();
        problems.push(with_cluster);

        for (i, problem) in problems.iter().enumerate() {
            let mut options = LayoutEngineOptions::default();
            options.engine_specific.insert(
                "start".into(),
                drawing_ir::layout_bridge::EngineValue::Int(1),
            );
            let expected = crate::layout::adapter::legacy_state_from_cgraph(
                Engine::Fdp,
                problem,
                &options,
                None,
            )
            .unwrap_or_else(|e| panic!("problem {i}: cgraph state failed: {e:?}"));
            let algorithm = GraphvizAlgorithm::new(Engine::Fdp);
            let mut public = LayoutState::for_problem(problem);
            algorithm
                .layout(problem, &options, &mut public, None)
                .unwrap_or_else(|e| panic!("problem {i}: algorithm failed: {e:?}"));
            assert_eq!(
                expected, public,
                "problem {i}: GraphvizAlgorithm state mismatch"
            );
            let direct = fdp_layout_state_via_schedule(problem, &options, None)
                .unwrap_or_else(|e| panic!("problem {i}: direct state failed: {e:?}"));
            assert_eq!(expected, direct, "problem {i}: LayoutState mismatch");
        }
    }
}
