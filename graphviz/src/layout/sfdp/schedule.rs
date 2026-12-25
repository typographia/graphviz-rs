//! SFDP layout-level schedule (T-065).
use crate::cgraph::model::Graph;
use crate::layout::neato::postproc::PostState;
use crate::layout::schedule::{FourPhaseEngine, run_four_phase};
use crate::layout::sfdp::{
    SfdpPrep, sfdp_layout_core, sfdp_postprocess_phase, sfdp_prepare, sfdp_publish_phase,
};
use crate::layout::{LayoutCtx, LayoutFailure};
use drawing_ir::layout_bridge::LayoutEngineOptions;
use drawing_ir::layout_problem::{LayoutProblem, LayoutState};
use drawing_ir::pass::Schedule;

#[allow(dead_code, reason = "exercised by the sfdp schedule equivalence gate")]
pub fn sfdp_layout_schedule() -> Schedule {
    drawing_ir::pass::algorithm_layout_schedule("sfdp")
        .expect("sfdp layout schedule is declared in algorithms.td")
}

struct SfdpPhases<'a> {
    graph: &'a mut Graph,
    ctx: &'a mut LayoutCtx,
    edge_slots: &'a [Option<usize>],
}

impl FourPhaseEngine for SfdpPhases<'_> {
    type Prep = SfdpPrep;
    type Post = PostState;
    const NAME: &'static str = "sfdp";

    fn prepare(&mut self) -> Result<SfdpPrep, LayoutFailure> {
        Ok(sfdp_prepare(self.graph, self.ctx))
    }

    fn layout(&mut self, prep: &mut SfdpPrep) -> Result<(), LayoutFailure> {
        sfdp_layout_core(self.graph, self.ctx, prep)
    }

    fn postproc(&mut self, prep: &mut SfdpPrep) -> Result<PostState, LayoutFailure> {
        sfdp_postprocess_phase(self.graph, self.ctx, prep)
    }

    fn publish(
        &mut self,
        prep: &mut SfdpPrep,
        post: &PostState,
        problem: Option<&LayoutProblem>,
        state: Option<&mut LayoutState>,
    ) -> Result<(), LayoutFailure> {
        sfdp_publish_phase(self.graph, prep, post);
        if let (Some(problem), Some(state)) = (problem, state) {
            *state = crate::layout::adapter::post_state_to_layout_state(
                problem,
                self.graph,
                post,
                &[],
                self.edge_slots,
            );
        }
        Ok(())
    }

    fn counts(&self) -> (usize, usize) {
        (self.graph.iter_nodes().count(), self.graph.edges.len())
    }
}

/// Scheduled equivalent of [`crate::layout::sfdp::sfdp_layout`].
#[allow(dead_code, reason = "exercised by the sfdp schedule equivalence gate")]
pub fn sfdp_layout_via_schedule(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    let schedule = sfdp_layout_schedule();
    let mut phases = SfdpPhases {
        graph: g,
        ctx,
        edge_slots: &[],
    };
    run_four_phase(&mut phases, &schedule, None, None)
}

#[cfg(feature = "layout-sfdp")]
#[allow(
    dead_code,
    reason = "exercised by the LayoutProblem/LayoutState phase equivalence gate"
)]
pub(crate) fn sfdp_layout_state_via_schedule(
    problem: &LayoutProblem,
    options: &LayoutEngineOptions,
    previous: Option<&LayoutState>,
) -> Result<LayoutState, LayoutFailure> {
    let (mut graph, edge_slots) = crate::layout::adapter::prepare_cgraph(
        crate::gvc::Engine::Sfdp,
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
    if crate::layout::profile::effective_engine(&graph, crate::gvc::Engine::Sfdp)?
        != crate::gvc::Engine::Sfdp
    {
        crate::gvc::layout(&mut graph, crate::gvc::Engine::Sfdp)?;
        return Ok(crate::layout::adapter::publish_state(
            &graph,
            problem,
            &edge_slots,
        ));
    }
    let mut state = LayoutState::for_problem(problem);
    let schedule = sfdp_layout_schedule();
    let mut phases = SfdpPhases {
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
            (
                "chain",
                r#"digraph G { start=1; overlap=true; a -> b -> c; }"#,
            ),
            (
                "diamond",
                r#"digraph G { start=1; overlap=true; a -> b; a -> c; b -> d; c -> d; }"#,
            ),
            (
                "labels",
                r#"digraph G { start=1; overlap=true; a -> b [label="edge"]; }"#,
            ),
            (
                "disconnected",
                r#"digraph G { start=1; overlap=true; a -> b; c -> d; }"#,
            ),
        ]
    }

    #[test]
    fn sfdp_schedule_matches_atomic_layout() {
        for (name, source) in fixtures() {
            let mut atomic_g = parse(source);
            let mut atomic_ctx = ctx_for(&atomic_g);
            crate::layout::sfdp::sfdp_layout_direct(&mut atomic_g, &mut atomic_ctx)
                .unwrap_or_else(|e| panic!("{name}: atomic sfdp failed: {e:?}"));
            let mut sched_g = parse(source);
            let mut sched_ctx = ctx_for(&sched_g);
            sfdp_layout_via_schedule(&mut sched_g, &mut sched_ctx)
                .unwrap_or_else(|e| panic!("{name}: scheduled sfdp failed: {e:?}"));
            assert_eq!(
                atomic_g.layout, sched_g.layout,
                "{name}: sfdp layout rows differ between atomic and scheduled paths"
            );
        }
    }

    #[test]
    fn sfdp_schedule_lists_the_phase_passes_in_order() {
        let schedule = sfdp_layout_schedule();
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
                "sfdp.prepare",
                "sfdp.layout",
                "sfdp.postproc",
                "sfdp.publish"
            ]
        );
    }

    #[cfg(feature = "layout-sfdp")]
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
        let mut options = LayoutEngineOptions::default();
        options.engine_specific.insert(
            "start".into(),
            drawing_ir::layout_bridge::EngineValue::Int(1),
        );
        let expected = crate::layout::adapter::legacy_state_from_cgraph(
            Engine::Sfdp,
            &problem,
            &options,
            None,
        )
        .unwrap_or_else(|e| panic!("cgraph state failed: {e:?}"));
        let algorithm = GraphvizAlgorithm::new(Engine::Sfdp);
        let mut public = LayoutState::for_problem(&problem);
        algorithm
            .layout(&problem, &options, &mut public, None)
            .unwrap_or_else(|e| panic!("algorithm failed: {e:?}"));
        assert_eq!(expected, public, "GraphvizAlgorithm state mismatch");
        let direct = sfdp_layout_state_via_schedule(&problem, &options, None)
            .unwrap_or_else(|e| panic!("direct state failed: {e:?}"));
        assert_eq!(expected, direct, "LayoutState mismatch");
    }
}
