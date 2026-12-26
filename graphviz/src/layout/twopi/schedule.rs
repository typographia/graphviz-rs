//! Twopi layout-level schedule (T-065).
use crate::cgraph::model::Graph;
use crate::layout::schedule::{FourPhaseEngine, run_four_phase};
use crate::layout::twopi::{
    TwopiPrep, twopi_layout_phase, twopi_postprocess_phase, twopi_prepare, twopi_publish_phase,
};
use crate::layout::{LayoutCtx, LayoutFailure};
use drawing_ir::layout_bridge::LayoutEngineOptions;
use drawing_ir::layout_problem::{LayoutProblem, LayoutState};
use drawing_ir::pass::Schedule;

pub fn twopi_layout_schedule() -> Schedule {
    drawing_ir::pass::algorithm_layout_schedule("twopi")
        .expect("twopi layout schedule is declared in algorithms.td")
}

struct TwopiPhases<'a> {
    graph: &'a mut Graph,
    ctx: &'a mut LayoutCtx,
    edge_slots: &'a [Option<usize>],
}

impl FourPhaseEngine for TwopiPhases<'_> {
    type Prep = TwopiPrep;
    type Post = crate::layout::neato::postproc::PostState;
    const NAME: &'static str = "twopi";

    fn prepare(&mut self) -> Result<TwopiPrep, LayoutFailure> {
        twopi_prepare(self.graph, self.ctx)
    }

    fn layout(&mut self, prep: &mut TwopiPrep) -> Result<(), LayoutFailure> {
        twopi_layout_phase(self.graph, prep)
    }

    fn postproc(
        &mut self,
        prep: &mut TwopiPrep,
    ) -> Result<crate::layout::neato::postproc::PostState, LayoutFailure> {
        twopi_postprocess_phase(self.graph, prep)
    }

    fn publish(
        &mut self,
        prep: &mut TwopiPrep,
        post: &crate::layout::neato::postproc::PostState,
        problem: Option<&LayoutProblem>,
        state: Option<&mut LayoutState>,
    ) -> Result<(), LayoutFailure> {
        twopi_publish_phase(self.graph, self.ctx, prep, post);
        if let (Some(problem), Some(state)) = (problem, state) {
            *state = if prep.empty {
                crate::layout::adapter::publish_state(self.graph, problem, self.edge_slots)
            } else {
                crate::layout::adapter::post_state_to_layout_state(
                    problem,
                    post,
                    &[],
                    self.edge_slots,
                )
            };
        }
        Ok(())
    }

    fn counts(&self) -> (usize, usize) {
        (self.graph.iter_nodes().count(), self.graph.edges.len())
    }
}

#[allow(dead_code, reason = "exercised by the twopi schedule equivalence gate")]
pub fn twopi_layout_via_schedule(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    let schedule = twopi_layout_schedule();
    let mut phases = TwopiPhases {
        graph: g,
        ctx,
        edge_slots: &[],
    };
    run_four_phase(&mut phases, &schedule, None, None)
}

#[cfg(feature = "layout-twopi")]
#[allow(
    dead_code,
    reason = "exercised by the LayoutProblem/LayoutState phase equivalence gate"
)]
pub(crate) fn twopi_layout_state_via_schedule(
    problem: &LayoutProblem,
    options: &LayoutEngineOptions,
    previous: Option<&LayoutState>,
) -> Result<LayoutState, LayoutFailure> {
    let effective =
        crate::layout::profile::effective_engine_for_options(crate::gvc::Engine::Twopi, options)?;
    if effective != crate::gvc::Engine::Twopi
        && let Some(direct) = crate::layout::adapter::profile_fallback_state(
            crate::gvc::Engine::Twopi,
            effective,
            problem,
            options,
            previous,
        )
    {
        return direct;
    }
    let (mut graph, edge_slots) = crate::layout::adapter::prepare_cgraph(
        crate::gvc::Engine::Twopi,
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
    if effective != crate::gvc::Engine::Twopi {
        crate::gvc::layout(&mut graph, crate::gvc::Engine::Twopi)?;
        return Ok(crate::layout::adapter::publish_state(
            &graph,
            problem,
            &edge_slots,
        ));
    }
    let mut state = LayoutState::for_problem(problem);
    let schedule = twopi_layout_schedule();
    let mut phases = TwopiPhases {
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
            ("root", r#"digraph G { root="b"; a -> b -> c; b -> d; }"#),
            ("disconnected", r#"digraph G { a -> b; c -> d; }"#),
        ]
    }

    #[test]
    fn twopi_schedule_lists_the_phase_passes_in_order() {
        let schedule = twopi_layout_schedule();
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
                "twopi.prepare",
                "twopi.layout",
                "twopi.postproc",
                "twopi.publish"
            ]
        );
    }

    #[test]
    fn twopi_schedule_matches_atomic_layout() {
        for (name, source) in fixtures() {
            let mut atomic_g = parse(source);
            let mut atomic_ctx = ctx_for(&atomic_g);
            crate::layout::twopi::twopi_layout_direct(&mut atomic_g, &mut atomic_ctx)
                .unwrap_or_else(|e| panic!("{name}: atomic twopi failed: {e:?}"));
            let mut sched_g = parse(source);
            let mut sched_ctx = ctx_for(&sched_g);
            twopi_layout_via_schedule(&mut sched_g, &mut sched_ctx)
                .unwrap_or_else(|e| panic!("{name}: scheduled twopi failed: {e:?}"));
            assert_eq!(
                atomic_g.layout, sched_g.layout,
                "{name}: twopi layout rows differ between atomic and scheduled paths"
            );
        }
    }

    #[cfg(feature = "layout-twopi")]
    #[test]
    fn direct_state_publish_matches_graphviz_algorithm_state() {
        use crate::gvc::Engine;
        use crate::layout_algorithm::GraphvizAlgorithm;
        use drawing_ir::layout_engine::LayoutAlgorithm;
        use drawing_ir::layout_problem::{
            LayoutEndpoint, LayoutLabel, LayoutProblem, ProblemEdge, ProblemNode,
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

        let problem = LayoutProblem {
            nodes: vec![
                node("a", 72.0, 36.0),
                node("b", 90.0, 40.0),
                node("c", 60.0, 30.0),
            ],
            edges: vec![edge("ab", 0, 1), edge("bc", 1, 2)],
            ..LayoutProblem::default()
        };
        let options = LayoutEngineOptions::default();
        let expected = crate::layout::adapter::legacy_state_from_cgraph(
            Engine::Twopi,
            &problem,
            &options,
            None,
        )
        .unwrap_or_else(|e| panic!("cgraph state failed: {e:?}"));
        let algorithm = GraphvizAlgorithm::new(Engine::Twopi);
        let mut public = LayoutState::for_problem(&problem);
        algorithm
            .layout(&problem, &options, &mut public, None)
            .unwrap_or_else(|e| panic!("algorithm failed: {e:?}"));
        assert_eq!(expected, public, "GraphvizAlgorithm state mismatch");
        let direct = twopi_layout_state_via_schedule(&problem, &options, None)
            .unwrap_or_else(|e| panic!("direct state failed: {e:?}"));
        assert_eq!(expected, direct, "LayoutState mismatch");
    }
}
