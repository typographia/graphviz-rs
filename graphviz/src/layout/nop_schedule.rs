#![allow(dead_code, reason = "exercised by the nop schedule equivalence gate")]
//! Nop layout-level schedule (T-065).
use crate::cgraph::model::Graph;
use crate::layout::nop::{NopPrep, nop_layout_phase, nop_prepare};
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
    problem: Option<&'a LayoutProblem>,
    layout_state: Option<&'a mut LayoutState>,
    edge_slots: &'a [Option<usize>],
}

impl ExecutionScope for NopScheduleScope<'_> {
    fn content_hash(&self) -> u64 {
        let mut hash = crate::layout::schedule::ScopeHasher::new(b"nop-layout");
        hash.u64(self.graph.iter_nodes().count() as u64);
        hash.u64(self.graph.edges.len() as u64);
        hash.bool(self.prep.is_some());
        if let Some(prep) = &self.prep {
            hash.u64(prep.positions.len() as u64);
            for pos in &prep.positions {
                match pos {
                    Some(p) => {
                        hash.bool(true);
                        hash.u64(p[0].to_bits());
                        hash.u64(p[1].to_bits());
                    }
                    None => hash.bool(false),
                }
            }
        }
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
            problem,
            layout_state,
            edge_slots,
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
                let Some(data) = prep.as_ref() else {
                    return Err(PassError::Failed {
                        pass: pass_name,
                        message: "nop.prepare did not run".to_string(),
                    });
                };
                let splines =
                    crate::layout::nop::nop_parse_user_splines(graph, &mut ctx.diagnostics);
                if let (Some(problem), Some(layout_state)) = (*problem, layout_state.as_deref_mut())
                {
                    *layout_state = crate::layout::adapter::nop_state_to_layout_state(
                        problem,
                        data,
                        splines.as_deref(),
                        edge_slots,
                    );
                }
                if let Some(splines) = splines {
                    crate::layout::nop::nop_write_user_splines(graph, splines);
                }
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
    nop_layout_via_schedule_with(g, ctx, name, None, None, &[])
}

fn nop_layout_via_schedule_with(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    name: &str,
    problem: Option<&LayoutProblem>,
    layout_state: Option<&mut LayoutState>,
    edge_slots: &[Option<usize>],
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
        return Err(LayoutFailure::Aborted {
            message: format!(
                "layout profile fallback for {} has no direct state publisher",
                engine.name()
            )
            .into(),
            anchor: "layout/profile",
        });
    }
    let name = if engine == crate::gvc::Engine::Nop2 {
        "nop2"
    } else {
        "nop1"
    };
    let mut state = LayoutState::for_problem(problem);
    nop_layout_via_schedule_with(
        &mut graph,
        &mut ctx,
        name,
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

    #[test]
    fn nop_direct_state_matches_atomic_legacy_and_algorithm_hashes() {
        use crate::gvc::Engine;
        use crate::layout::schedule::typed_layout_state_hash;
        use crate::layout_algorithm::GraphvizAlgorithm;
        use drawing_ir::layout_bridge::{EngineValue, LayoutEngineOptions};
        use drawing_ir::layout_engine::LayoutAlgorithm;
        use drawing_ir::layout_problem::{
            ConstraintTarget, ConstraintValue, LayoutConstraint, LayoutEndpoint, LayoutLabel,
            LayoutProblem, ProblemCluster, ProblemEdge, ProblemNode,
        };

        fn node(id: &str, width: f64, height: f64) -> ProblemNode {
            ProblemNode {
                id: id.into(),
                width,
                height,
                label: Some(LayoutLabel {
                    text: id.into(),
                    width: 8.0,
                    height: 12.0,
                }),
                ..ProblemNode::default()
            }
        }
        let mut basic = LayoutProblem {
            nodes: vec![node("a", 54.0, 36.0), node("b", 54.0, 36.0)],
            edges: vec![ProblemEdge {
                id: "ab".into(),
                source: LayoutEndpoint::Node(0),
                target: LayoutEndpoint::Node(1),
                ..ProblemEdge::default()
            }],
            ..LayoutProblem::default()
        };
        basic.rebuild_indexes();
        let mut basic_prev = LayoutState::for_problem(&basic);
        basic_prev.node_x[0] = 10.0;
        basic_prev.node_y[0] = 20.0;
        basic_prev.node_x[1] = 40.0;
        basic_prev.node_y[1] = 50.0;

        let mut fractional = LayoutProblem {
            nodes: vec![
                node("a", 54.3, 36.7),
                node("b", 61.1, 42.2),
                node("c", 72.0, 36.0),
            ],
            edges: vec![
                ProblemEdge {
                    id: "ab".into(),
                    source: LayoutEndpoint::Node(0),
                    target: LayoutEndpoint::Node(1),
                    ..ProblemEdge::default()
                },
                ProblemEdge {
                    id: "bc".into(),
                    source: LayoutEndpoint::Node(1),
                    target: LayoutEndpoint::Node(2),
                    ..ProblemEdge::default()
                },
            ],
            clusters: vec![ProblemCluster {
                attrs: Default::default(),
                id: "c0".into(),
                parent: None,
                label: Some(LayoutLabel {
                    text: "group".into(),
                    width: 24.0,
                    height: 12.0,
                }),
            }],
            constraints: vec![LayoutConstraint {
                target: ConstraintTarget::Edge(0),
                name: "pos".into(),
                value: ConstraintValue::Str("e,38,44 12,24 20,30 30,40 36,42".into()),
            }],
            ..LayoutProblem::default()
        };
        fractional.nodes[0].parent = Some(0);
        fractional.rebuild_indexes();
        let mut fractional_prev = LayoutState::for_problem(&fractional);
        for (i, x) in [10.0, 40.0, 70.0].into_iter().enumerate() {
            fractional_prev.node_x[i] = x;
            fractional_prev.node_y[i] = 20.0 + i as f64 * 30.0;
        }
        let mut silence = LayoutEngineOptions::default();
        silence
            .engine_specific
            .insert("concentrate".into(), EngineValue::Bool(true));
        let fixtures: [(&LayoutProblem, &LayoutState, LayoutEngineOptions); 2] = [
            (&basic, &basic_prev, LayoutEngineOptions::default()),
            (&fractional, &fractional_prev, silence),
        ];
        for (fixture, (problem, previous, options)) in fixtures.iter().enumerate() {
            for (engine, level) in [(Engine::Nop1, 1u8), (Engine::Nop2, 2)] {
                let (mut graph, edge_slots) = crate::layout::adapter::prepare_cgraph(
                    engine,
                    problem,
                    options,
                    Some(previous),
                );
                graph.layout.charset = crate::common::shape::html::find_charset(&graph);
                graph.layout.nop_level = level;
                let mut ctx = LayoutCtx::default();
                ctx.concentrate = crate::common::map_bool(
                    graph
                        .attr(&[], crate::cgraph::model::AttrCat::Graph, "concentrate")
                        .unwrap_or_default(),
                );
                crate::layout::nop::nop(&mut graph, &mut ctx.diagnostics)
                    .unwrap_or_else(|e| panic!("fixture {fixture}: atomic nop failed: {e:?}"));
                let legacy = crate::layout::adapter::publish_state(&graph, problem, &edge_slots);
                let scheduled =
                    nop_layout_state_via_schedule(engine, problem, options, Some(previous))
                        .unwrap_or_else(|e| {
                            panic!("fixture {fixture}: scheduled nop failed: {e:?}")
                        });
                let previous_result = previous.to_result(problem);
                let mut published = LayoutState::for_problem(problem);
                GraphvizAlgorithm::new(engine)
                    .layout(problem, options, &mut published, Some(&previous_result))
                    .unwrap_or_else(|e| panic!("fixture {fixture}: algorithm failed: {e:?}"));
                assert_eq!(
                    scheduled, legacy,
                    "fixture {fixture}: scheduled vs atomic legacy"
                );
                assert_eq!(
                    scheduled, published,
                    "fixture {fixture}: scheduled vs algorithm"
                );
                assert_eq!(
                    typed_layout_state_hash(&scheduled),
                    typed_layout_state_hash(&legacy),
                    "fixture {fixture}: atomic-vs-scheduled state hash"
                );
                assert_eq!(
                    typed_layout_state_hash(&scheduled),
                    typed_layout_state_hash(&published),
                    "fixture {fixture}: direct-vs-published state hash"
                );
                if fixture == 1 && engine == Engine::Nop2 {
                    assert!(
                        !scheduled.points.is_empty(),
                        "nop2 user spline should publish edge points"
                    );
                }
            }
        }
    }
}
