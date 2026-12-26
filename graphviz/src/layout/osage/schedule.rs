//! Osage layout-level schedule (T-065).
use crate::cgraph::model::Graph;
use crate::layout::osage::{
    OsagePrep, osage_layout_phase, osage_postprocess_phase, osage_prepare, osage_publish_phase,
};
use crate::layout::schedule::{FourPhaseEngine, run_four_phase};
use crate::layout::{LayoutCtx, LayoutFailure};
use drawing_ir::layout_bridge::LayoutEngineOptions;
use drawing_ir::layout_problem::{LayoutProblem, LayoutState};
use drawing_ir::pass::Schedule;

pub fn osage_layout_schedule() -> Schedule {
    drawing_ir::pass::algorithm_layout_schedule("osage")
        .expect("osage layout schedule is declared in algorithms.td")
}

struct OsagePhases<'a> {
    graph: &'a mut Graph,
    ctx: &'a mut LayoutCtx,
    edge_slots: &'a [Option<usize>],
}

impl FourPhaseEngine for OsagePhases<'_> {
    type Prep = OsagePrep;
    type Post = crate::layout::neato::postproc::PostState;
    const NAME: &'static str = "osage";

    fn prepare(&mut self) -> Result<OsagePrep, LayoutFailure> {
        osage_prepare(self.graph, self.ctx)
    }

    fn layout(&mut self, prep: &mut OsagePrep) -> Result<(), LayoutFailure> {
        osage_layout_phase(self.graph, self.ctx, prep)
    }

    fn postproc(
        &mut self,
        prep: &mut OsagePrep,
    ) -> Result<crate::layout::neato::postproc::PostState, LayoutFailure> {
        osage_postprocess_phase(self.graph, self.ctx, prep)
    }

    fn publish(
        &mut self,
        prep: &mut OsagePrep,
        post: &crate::layout::neato::postproc::PostState,
        problem: Option<&LayoutProblem>,
        state: Option<&mut LayoutState>,
    ) -> Result<(), LayoutFailure> {
        osage_publish_phase(self.graph, prep, post)?;
        if let (Some(problem), Some(state)) = (problem, state) {
            let cluster_paths: Vec<Vec<usize>> = prep
                .st
                .graphs
                .iter()
                .skip(1)
                .map(|row| row.path.clone())
                .collect();
            *state = crate::layout::adapter::post_state_to_layout_state(
                problem,
                post,
                &cluster_paths,
                self.edge_slots,
            );
        }
        Ok(())
    }

    fn counts(&self) -> (usize, usize) {
        (self.graph.iter_nodes().count(), self.graph.edges.len())
    }
}

#[allow(dead_code, reason = "exercised by the osage schedule equivalence gate")]
pub fn osage_layout_via_schedule(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    let schedule = osage_layout_schedule();
    let mut phases = OsagePhases {
        graph: g,
        ctx,
        edge_slots: &[],
    };
    run_four_phase(&mut phases, &schedule, None, None)
}

#[cfg(feature = "layout-osage")]
#[allow(
    dead_code,
    reason = "exercised by the LayoutProblem/LayoutState phase equivalence gate"
)]
pub(crate) fn osage_layout_state_via_schedule(
    problem: &LayoutProblem,
    options: &LayoutEngineOptions,
    previous: Option<&LayoutState>,
) -> Result<LayoutState, LayoutFailure> {
    let effective =
        crate::layout::profile::effective_engine_for_options(crate::gvc::Engine::Osage, options)?;
    if effective != crate::gvc::Engine::Osage
        && let Some(direct) = crate::layout::adapter::profile_fallback_state(
            crate::gvc::Engine::Osage,
            effective,
            problem,
            options,
            previous,
        )
    {
        return direct;
    }
    let (mut graph, edge_slots) = crate::layout::adapter::prepare_cgraph(
        crate::gvc::Engine::Osage,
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
    if effective != crate::gvc::Engine::Osage {
        crate::gvc::layout(&mut graph, crate::gvc::Engine::Osage)?;
        return Ok(crate::layout::adapter::publish_state(
            &graph,
            problem,
            &edge_slots,
        ));
    }
    let mut state = LayoutState::for_problem(problem);
    let schedule = osage_layout_schedule();
    let mut phases = OsagePhases {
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
            ("chain", r#"digraph G { a -> b -> c; }"#),
            (
                "diamond",
                r#"digraph G { a -> b; a -> c; b -> d; c -> d; }"#,
            ),
            (
                "cluster",
                r#"digraph G { subgraph cluster_a { label="A"; a -> b; } c -> a; }"#,
            ),
        ]
    }

    #[test]
    fn osage_schedule_lists_the_phase_passes_in_order() {
        let schedule = osage_layout_schedule();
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
            [
                "osage.prepare",
                "osage.layout",
                "osage.postproc",
                "osage.publish"
            ]
        );
    }

    #[test]
    fn osage_schedule_matches_atomic_layout() {
        for (name, source) in fixtures() {
            let mut atomic_g = parse(source);
            let mut atomic_ctx = ctx_for(&atomic_g);
            crate::layout::osage::osage_layout_direct(&mut atomic_g, &mut atomic_ctx)
                .unwrap_or_else(|e| panic!("{name}: atomic osage failed: {e:?}"));
            let mut sched_g = parse(source);
            let mut sched_ctx = ctx_for(&sched_g);
            osage_layout_via_schedule(&mut sched_g, &mut sched_ctx)
                .unwrap_or_else(|e| panic!("{name}: scheduled osage failed: {e:?}"));
            assert_eq!(
                atomic_g.layout, sched_g.layout,
                "{name}: osage layout rows differ between atomic and scheduled paths"
            );
        }
    }

    #[cfg(feature = "layout-osage")]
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
            let options = LayoutEngineOptions::default();
            let expected = crate::layout::adapter::legacy_state_from_cgraph(
                Engine::Osage,
                problem,
                &options,
                None,
            )
            .unwrap_or_else(|e| panic!("problem {i}: cgraph state failed: {e:?}"));
            let algorithm = GraphvizAlgorithm::new(Engine::Osage);
            let mut public = LayoutState::for_problem(problem);
            algorithm
                .layout(problem, &options, &mut public, None)
                .unwrap_or_else(|e| panic!("problem {i}: algorithm failed: {e:?}"));
            assert_eq!(
                expected, public,
                "problem {i}: GraphvizAlgorithm state mismatch"
            );
            let direct = osage_layout_state_via_schedule(problem, &options, None)
                .unwrap_or_else(|e| panic!("problem {i}: direct state failed: {e:?}"));
            assert_eq!(expected, direct, "problem {i}: LayoutState mismatch");
        }
    }
}
