#![allow(dead_code, reason = "exercised by the nop schedule equivalence gate")]
//! Nop layout-level schedule (T-065).
use crate::cgraph::model::Graph;
use crate::layout::nop::{NopPrep, nop_layout_phase, nop_prepare, nop_publish_phase};
use crate::layout::{LayoutCtx, LayoutFailure};
use drawing_ir::layout_bridge::LayoutEngineOptions;
use drawing_ir::layout_problem::{LayoutProblem, LayoutState};
use drawing_ir::pass::{
    Anchor, AnchorKind, ExecutionScope, LayoutPass, PassContext, PassError, PassManager, Schedule,
};

pub(crate) fn nop_layout_schedule(name: &str) -> Schedule {
    drawing_ir::pass::algorithm_layout_schedule(name)
        .unwrap_or_else(|| panic!("{name} layout schedule is declared in algorithms.td"))
}

struct NopScheduleScope<'a> {
    graph: &'a mut Graph,
    ctx: &'a mut LayoutCtx,
    prep: Option<NopPrep>,
    failure: Option<LayoutFailure>,
}

impl ExecutionScope for NopScheduleScope<'_> {
    fn content_hash(&self) -> u64 {
        let mut hash = crate::layout::schedule::ScopeHasher::new(b"nop-layout");
        hash.u64(self.graph.iter_nodes().count() as u64);
        hash.u64(self.graph.edges.len() as u64);
        hash.bool(self.prep.is_some());
        hash.finish()
    }

    fn anchor_children(&self, kind: AnchorKind) -> Vec<Anchor> {
        crate::layout::schedule::module_anchor_children(kind)
    }

    fn with_anchor(
        &mut self,
        anchor: &Anchor,
        f: &mut dyn FnMut(&mut Self) -> Result<(), PassError>,
    ) -> Result<bool, PassError> {
        crate::layout::schedule::with_module_anchor(self, anchor, f)
    }
}

#[derive(Clone, Copy)]
enum NopPhase {
    Prepare,
    Layout,
    Publish,
}

struct NopPhasePass {
    name: String,
    phase: NopPhase,
}

impl LayoutPass<NopScheduleScope<'_>> for NopPhasePass {
    fn name(&self) -> &str {
        &self.name
    }

    fn run(
        &mut self,
        scope: &mut NopScheduleScope<'_>,
        _ctx: &mut PassContext<'_>,
    ) -> Result<(), PassError> {
        let pass_name = self.name.clone();
        let NopScheduleScope {
            graph,
            ctx,
            prep,
            failure,
        } = scope;
        match self.phase {
            NopPhase::Prepare => match nop_prepare(graph, &mut ctx.diagnostics) {
                Ok(data) => {
                    *prep = Some(data);
                    Ok(())
                }
                Err(err) => crate::layout::schedule::record_failure(failure, &pass_name, err),
            },
            NopPhase::Layout => {
                let Some(data) = prep.as_mut() else {
                    return Err(PassError::Failed {
                        pass: pass_name,
                        message: "nop.prepare did not run".to_string(),
                    });
                };
                match nop_layout_phase(graph, &mut ctx.diagnostics, data) {
                    Ok(()) => Ok(()),
                    Err(err) => crate::layout::schedule::record_failure(failure, &pass_name, err),
                }
            }
            NopPhase::Publish => {
                let Some(_data) = prep.as_ref() else {
                    return Err(PassError::Failed {
                        pass: pass_name,
                        message: "nop.prepare did not run".to_string(),
                    });
                };
                nop_publish_phase(graph, &mut ctx.diagnostics);
                Ok(())
            }
        }
    }
}

pub(crate) fn nop_layout_via_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    name: &str,
) -> Result<(), LayoutFailure> {
    let schedule = nop_layout_schedule(name);
    let mut manager: PassManager<NopScheduleScope<'_>> = PassManager::new();
    for phase in [NopPhase::Prepare, NopPhase::Layout, NopPhase::Publish] {
        let suffix = match phase {
            NopPhase::Prepare => "prepare",
            NopPhase::Layout => "layout",
            NopPhase::Publish => "publish",
        };
        manager.register_layout(NopPhasePass {
            name: format!("nop.{suffix}"),
            phase,
        });
    }
    let mut scope = NopScheduleScope {
        graph: g,
        ctx,
        prep: None,
        failure: None,
    };
    let result = manager.run(&mut scope, &schedule);
    if let Some(failure) = scope.failure.take() {
        return Err(failure);
    }
    result.map_err(|error| LayoutFailure::Aborted {
        message: error.to_string().into(),
        anchor: "layout/nop/schedule",
    })
}

/// Run nop through its declared schedule and publish a `LayoutState`
/// directly from the working graph (T-053).
pub(crate) fn nop_layout_state_via_schedule(
    engine: crate::gvc::Engine,
    problem: &LayoutProblem,
    options: &LayoutEngineOptions,
    previous: Option<&LayoutState>,
) -> Result<LayoutState, LayoutFailure> {
    let (mut graph, edge_slots) =
        crate::layout::adapter::prepare_cgraph(engine, problem, options, previous);
    graph.layout.charset = crate::common::shape::html::find_charset(&graph);
    graph.layout.nop_level = match engine {
        crate::gvc::Engine::Nop2 => 2,
        _ => 1,
    };
    let mut ctx = LayoutCtx::default();
    ctx.concentrate = crate::common::map_bool(
        graph
            .attr(&[], crate::cgraph::model::AttrCat::Graph, "concentrate")
            .unwrap_or_default(),
    );
    if crate::layout::profile::effective_engine(&graph, engine)? != engine {
        crate::gvc::layout(&mut graph, engine)?;
        return Ok(crate::layout::adapter::publish_state(
            &graph,
            problem,
            &edge_slots,
        ));
    }
    let name = if engine == crate::gvc::Engine::Nop2 {
        "nop2"
    } else {
        "nop1"
    };
    nop_layout_via_schedule(&mut graph, &mut ctx, name)?;
    Ok(crate::layout::adapter::publish_state(
        &graph,
        problem,
        &edge_slots,
    ))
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
    fn nop_schedule_lists_the_phase_passes_in_order() {
        let schedule = nop_layout_schedule("nop1");
        let names: Vec<String> = schedule
            .entries
            .iter()
            .map(|entry| match entry {
                drawing_ir::pass::Entry::Pass(pass) => pass.name.clone(),
                drawing_ir::pass::Entry::Nested { .. } => "<nested>".to_string(),
            })
            .collect();
        assert_eq!(names, ["nop.prepare", "nop.layout", "nop.publish"]);
    }

    #[test]
    fn nop_schedule_matches_atomic_layout() {
        let source = r#"digraph G { a [pos="10,20"]; b [pos="40,50"]; a -> b [pos="e,38,44 12,24 20,30 30,40 36,42"]; }"#;
        for (name, level) in [("nop1", 1u8), ("nop2", 2)] {
            let mut atomic_g = parse(source);
            atomic_g.layout.nop_level = level;
            let mut atomic_ctx = LayoutCtx::default();
            crate::layout::nop::nop(&mut atomic_g, &mut atomic_ctx.diagnostics)
                .unwrap_or_else(|e| panic!("atomic {name} failed: {e:?}"));

            let mut sched_g = parse(source);
            sched_g.layout.nop_level = level;
            let mut sched_ctx = LayoutCtx::default();
            nop_layout_via_schedule(&mut sched_g, &mut sched_ctx, name)
                .unwrap_or_else(|e| panic!("scheduled {name} failed: {e:?}"));

            assert_eq!(
                atomic_g.layout, sched_g.layout,
                "{name}: layout rows differ between atomic and scheduled paths"
            );
            assert_eq!(atomic_ctx.diagnostics, sched_ctx.diagnostics);
        }
    }

    #[test]
    fn production_nop_engine_entry_matches_atomic() {
        let source = r#"digraph G { a [pos="10,20"]; b [pos="40,50"]; a -> b [pos="e,38,44 12,24 20,30 30,40 36,42"]; }"#;
        for (engine, name, level) in [
            (crate::gvc::Engine::Nop1, "nop1", 1u8),
            (crate::gvc::Engine::Nop2, "nop2", 2),
        ] {
            let mut atomic_g = parse(source);
            atomic_g.layout.nop_level = level;
            let mut atomic_ctx = LayoutCtx::default();
            crate::layout::nop::nop(&mut atomic_g, &mut atomic_ctx.diagnostics)
                .unwrap_or_else(|e| panic!("atomic {name} failed: {e:?}"));
            let mut prod_g = parse(source);
            crate::gvc::layout(&mut prod_g, engine)
                .unwrap_or_else(|e| panic!("production {name} failed: {e:?}"));
            assert_eq!(
                atomic_g.layout, prod_g.layout,
                "{name}: production mismatch"
            );
        }
    }

    #[test]
    fn scheduled_nop_engines_publish_same_layout_state_as_direct() {
        use crate::gvc::Engine;
        use crate::layout::adapter;
        use drawing_ir::layout_bridge::LayoutEngineOptions;
        use drawing_ir::layout_problem::{
            LayoutEndpoint, LayoutLabel, LayoutProblem, ProblemEdge, ProblemNode,
        };

        let problem = LayoutProblem {
            nodes: vec![
                ProblemNode {
                    id: "a".into(),
                    width: 54.0,
                    height: 36.0,
                    label: Some(LayoutLabel {
                        text: "a".into(),
                        width: 8.0,
                        height: 12.0,
                    }),
                    ..ProblemNode::default()
                },
                ProblemNode {
                    id: "b".into(),
                    width: 54.0,
                    height: 36.0,
                    label: Some(LayoutLabel {
                        text: "b".into(),
                        width: 8.0,
                        height: 12.0,
                    }),
                    ..ProblemNode::default()
                },
            ],
            edges: vec![ProblemEdge {
                id: "ab".into(),
                source: LayoutEndpoint::Node(0),
                target: LayoutEndpoint::Node(1),
                ..ProblemEdge::default()
            }],
            ..LayoutProblem::default()
        };
        let mut previous = LayoutState::for_problem(&problem);
        previous.node_x[0] = 10.0;
        previous.node_y[0] = 20.0;
        previous.node_x[1] = 40.0;
        previous.node_y[1] = 50.0;
        for (engine, name) in [(Engine::Nop1, "nop1"), (Engine::Nop2, "nop2")] {
            let options = LayoutEngineOptions::default();
            let (mut direct, edge_slots) =
                crate::layout::adapter::prepare_cgraph(engine, &problem, &options, Some(&previous));
            direct.layout.charset = crate::common::shape::html::find_charset(&direct);
            direct.layout.nop_level = if engine == Engine::Nop2 { 2 } else { 1 };
            let mut ctx = LayoutCtx::default();
            crate::layout::nop::nop(&mut direct, &mut ctx.diagnostics)
                .unwrap_or_else(|e| panic!("direct {name} failed: {e:?}"));
            let direct_state = adapter::publish_state(&direct, &problem, &edge_slots);
            let scheduled =
                nop_layout_state_via_schedule(engine, &problem, &options, Some(&previous))
                    .unwrap_or_else(|e| panic!("scheduled {name} state failed: {e:?}"));
            assert_eq!(scheduled, direct_state, "{name}: LayoutState mismatch");
        }
    }
}
