//! Graphviz layouts as the unified `drawing_ir::LayoutAlgorithm` contract
//! (T-051/T-052).
//!
//! `GraphvizAlgorithm` consumes the canonical SoA/CSR `LayoutProblem`, maps it
//! to the cgraph `Graph` consumed by the registered layout plugins, runs the
//! selected engine (profile resolution remains inside `gvc`), and publishes
//! geometry directly into `LayoutState` columns.  No intermediate
//! `LayoutGraph`/`LayoutResult` conversion is needed on the engine path.

use drawing_ir::layout_bridge::LayoutEngineOptions;
use drawing_ir::layout_engine::{
    Capabilities, Feature, IncrementalPolicy, LayoutAlgorithm, LayoutError, negotiate_requirements,
    required_features,
};
use drawing_ir::layout_problem::{LayoutProblem, LayoutResult, LayoutState};

use crate::gvc::{self, Engine};

/// Graphviz engine wrapped as the unified `drawing_ir::LayoutAlgorithm`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GraphvizAlgorithm {
    engine: Engine,
    /// Opt-in gate for the force/layered continuity experiments (T-097).
    /// TALA's chunk-based continuity is always available because the engine
    /// declares it in `algorithms.td`; the force and layered families are not
    /// declared and only run their experiment when this flag is set.
    continuity_experiment: bool,
}

impl GraphvizAlgorithm {
    pub fn new(engine: Engine) -> Self {
        GraphvizAlgorithm {
            engine,
            continuity_experiment: false,
        }
    }

    /// Construct an algorithm with the opt-in force/layered continuity
    /// experiments enabled (T-097).  Never the default: the experiments may
    /// deviate from a fresh layout and are not declared in `algorithms.td`.
    pub fn with_continuity_experiment(engine: Engine) -> Self {
        GraphvizAlgorithm {
            engine,
            continuity_experiment: true,
        }
    }

    pub fn engine(&self) -> Engine {
        self.engine
    }
}

/// Resolve the direct `LayoutState` publisher for an engine whose layout is
/// declared as a schedule.  Returns `None` for engines with no schedule-backed
/// publisher so the caller can use the cgraph atomic path.
pub(crate) fn schedule_state_for_engine(
    engine: Engine,
    problem: &LayoutProblem,
    options: &LayoutEngineOptions,
    previous: Option<&LayoutState>,
) -> Option<Result<LayoutState, crate::layout::LayoutFailure>> {
    match engine {
        #[cfg(feature = "layout-dot")]
        Engine::Dot => Some(crate::layout::dot::schedule::dot_layout_state_via_schedule(
            problem, options, previous,
        )),
        #[cfg(feature = "layout-fdp")]
        Engine::Fdp => Some(crate::layout::fdp::schedule::fdp_layout_state_via_schedule(
            problem, options, previous,
        )),
        #[cfg(feature = "layout-sfdp")]
        Engine::Sfdp => Some(
            crate::layout::sfdp::schedule::sfdp_layout_state_via_schedule(
                problem, options, previous,
            ),
        ),
        #[cfg(feature = "layout-twopi")]
        Engine::Twopi => Some(
            crate::layout::twopi::schedule::twopi_layout_state_via_schedule(
                problem, options, previous,
            ),
        ),
        #[cfg(feature = "layout-circo")]
        Engine::Circo => Some(
            crate::layout::circo::schedule::circo_layout_state_via_schedule(
                problem, options, previous,
            ),
        ),
        #[cfg(feature = "layout-osage")]
        Engine::Osage => Some(
            crate::layout::osage::schedule::osage_layout_state_via_schedule(
                problem, options, previous,
            ),
        ),
        #[cfg(feature = "layout-patchwork")]
        Engine::Patchwork => Some(
            crate::layout::patchwork::schedule::patchwork_layout_state_via_schedule(
                problem, options, previous,
            ),
        ),
        #[cfg(feature = "layout-layered")]
        Engine::Layered => Some(
            crate::layout::dot::schedule::layered_layout_state_via_schedule(
                problem, options, previous,
            ),
        ),
        Engine::Nop1 | Engine::Nop2 => {
            Some(crate::layout::nop_schedule::nop_layout_state_via_schedule(
                engine, problem, options, previous,
            ))
        }
        engine => crate::layout::neato::schedule::scaffold_layout_state_via_schedule(
            engine, problem, options, previous,
        ),
    }
}

impl LayoutAlgorithm for GraphvizAlgorithm {
    fn id(&self) -> &'static str {
        // Keep a stable shared-engine id independent of the wrapped plugin;
        // the concrete plugin name is reported through version-like metadata
        // by gvc options and output attributes.
        match self.engine {
            Engine::Dot => "graphviz.dot",
            Engine::Neato => "graphviz.neato",
            Engine::Fdp => "graphviz.fdp",
            Engine::Sfdp => "graphviz.sfdp",
            Engine::Twopi => "graphviz.twopi",
            Engine::Circo => "graphviz.circo",
            Engine::Osage => "graphviz.osage",
            Engine::Patchwork => "graphviz.patchwork",
            Engine::Nop1 => "graphviz.nop1",
            Engine::Nop2 => "graphviz.nop2",
            #[cfg(feature = "layout-structured")]
            Engine::Grid => "graphviz.grid",
            #[cfg(feature = "layout-structured")]
            Engine::Sequence => "graphviz.sequence",
            #[cfg(feature = "layout-sequence2")]
            Engine::Sequence2 => "graphviz.sequence2",
            #[cfg(feature = "layout-layered")]
            Engine::Layered => "graphviz.layered",
            #[cfg(feature = "layout-elk-layered")]
            Engine::ElkLayered => "graphviz.elk-layered",
            #[cfg(feature = "layout-dagre")]
            Engine::Dagre => "graphviz.dagre",
            #[cfg(feature = "layout-tala")]
            Engine::Tala => "graphviz.tala",
            #[cfg(feature = "layout-d2-ports")]
            Engine::D2Ports => "graphviz.d2-ports",
            #[cfg(feature = "layout-near")]
            Engine::Near => "graphviz.near",
            #[allow(unreachable_patterns)]
            _ => "graphviz",
        }
    }

    fn version(&self) -> &'static str {
        self.engine.name()
    }

    fn algorithm_name(&self) -> Option<&'static str> {
        Some(self.engine.name())
    }

    fn capabilities(&self) -> Capabilities {
        // Graphviz cgraph handles self-loops and edge labels; v1 node-container
        // semantics (a node acting as cluster) are not negotiated here.
        Capabilities::new(&[Feature::SelfLoops, Feature::EdgeLabels])
    }

    fn layout(
        &self,
        problem: &LayoutProblem,
        options: &LayoutEngineOptions,
        state: &mut LayoutState,
        previous: Option<&LayoutResult>,
    ) -> Result<(), LayoutError> {
        drawing_ir::validate_input(problem, options)?;
        let caps = self.capabilities();
        for feature in required_features(problem) {
            if !caps.supports(feature) {
                return Err(LayoutError::UnsupportedFeature {
                    engine: self.id(),
                    feature,
                });
            }
        }
        negotiate_requirements(self, problem)?;

        let previous_state = previous.map(|prev| LayoutState::from_result(problem, prev));
        {
            let direct =
                schedule_state_for_engine(self.engine, problem, options, previous_state.as_ref());
            if let Some(result) = direct {
                *state = result.map_err(|err| LayoutError::Engine(format!("{err:?}")))?;
                return Ok(());
            }
        }
        let (mut cgraph, edge_slots) = crate::layout::adapter::prepare_cgraph(
            self.engine,
            problem,
            options,
            previous_state.as_ref(),
        );
        gvc::layout(&mut cgraph, self.engine)
            .map_err(|err| LayoutError::Engine(format!("{err:?}")))?;
        *state = crate::layout::adapter::publish_state(&cgraph, problem, &edge_slots);
        #[cfg(feature = "layout-dagre")]
        if self.engine == Engine::Dagre
            && options
                .engine_specific
                .get("d2_cluster_order")
                .is_some_and(|value| matches!(value, drawing_ir::EngineValue::Bool(true)))
            && let Some(height) = cgraph.layout.dagre_height
            && height.is_finite()
        {
            state.graph_height = height;
        }
        Ok(())
    }

    fn incremental_policy(&self) -> IncrementalPolicy {
        // The registry names are the engine names (`tala`, `neato`, ...), not
        // the stable shared ids (`graphviz.tala`), so resolve continuity from
        // the wrapped plugin.
        IncrementalPolicy::for_algorithm(self.engine.name()).unwrap_or_default()
    }
}

#[cfg(all(test, feature = "layout-dot"))]
mod tests {
    use super::*;
    use drawing_ir::layout_engine::{
        contract::{run_full_suite, simple_graph},
        layout_diagram_module, run_layout_pipeline,
    };

    #[test]
    fn dot_engine_passes_shared_contract_suite() {
        let engine = GraphvizAlgorithm::new(Engine::Dot);
        assert_eq!(run_full_suite(&engine), Ok(()));
    }

    #[test]
    fn dot_engine_produces_deterministic_finite_layout() {
        let engine = GraphvizAlgorithm::new(Engine::Dot);
        let graph = simple_graph();
        let first =
            run_layout_pipeline(&engine, &graph, &LayoutEngineOptions::default(), None, None)
                .expect("first layout");
        let second =
            run_layout_pipeline(&engine, &graph, &LayoutEngineOptions::default(), None, None)
                .expect("second layout");
        assert_eq!(first, second);
        assert_eq!(first.nodes.len(), 3);
        assert_eq!(first.edges.len(), 2);
        assert!(first.graph_size.x.is_finite() && first.graph_size.y.is_finite());
    }

    #[test]
    fn shared_layout_pipeline_emits_layout_ir_for_diagram_module() {
        let engine = GraphvizAlgorithm::new(Engine::Dot);
        let diagram = simple_graph().to_diagram_module().expect("diagram module");
        let output =
            layout_diagram_module(&engine, &diagram, &LayoutEngineOptions::default(), None)
                .expect("shared layout pipeline");
        drawing_ir::verify_module(&output.layout_module).expect("verified layout IR");
        assert_eq!(output.result.nodes.len(), 3);
        assert!(output.problem.nodes.iter().any(|n| n.id == "a"));
    }
}

/// Cross-engine `profile` fallbacks publish the resolved target's typed
/// `LayoutState` directly instead of reading the target's cgraph rows back.
/// Each gate lives under the feature that decides the fallback target.
#[cfg(test)]
mod profile_fallback_tests {
    use super::*;
    use crate::layout::schedule::typed_layout_state_hash;
    use drawing_ir::layout_bridge::EngineValue;
    use drawing_ir::layout_problem::{
        LayoutEndpoint, LayoutLabel, ProblemCluster, ProblemEdge, ProblemNode,
    };

    fn fallback_problem() -> LayoutProblem {
        let node = |id: &str, width: f64, height: f64| ProblemNode {
            id: id.into(),
            width,
            height,
            label: Some(LayoutLabel {
                text: id.into(),
                width: 14.0,
                height: 12.0,
            }),
            ..ProblemNode::default()
        };
        let edge = |id: &str, source: u32, target: u32| ProblemEdge {
            id: id.into(),
            source: LayoutEndpoint::Node(source),
            target: LayoutEndpoint::Node(target),
            ..ProblemEdge::default()
        };
        let mut problem = LayoutProblem {
            nodes: vec![
                node("a", 72.0, 36.0),
                node("b", 144.0, 72.0),
                node("c", 72.0, 36.0),
            ],
            edges: vec![edge("ab", 0, 1), edge("bc", 1, 2)],
            ..LayoutProblem::default()
        };
        problem.rebuild_indexes();
        problem
    }

    fn fallback_clustered_problem() -> LayoutProblem {
        let node = |id: &str| ProblemNode {
            id: id.into(),
            width: 72.0,
            height: 36.0,
            label: Some(LayoutLabel {
                text: id.into(),
                width: 14.0,
                height: 12.0,
            }),
            ..ProblemNode::default()
        };
        let edge = |id: &str, source: u32, target: u32| ProblemEdge {
            id: id.into(),
            source: LayoutEndpoint::Node(source),
            target: LayoutEndpoint::Node(target),
            ..ProblemEdge::default()
        };
        let mut problem = LayoutProblem {
            nodes: vec![node("a"), node("b"), node("c"), node("d")],
            edges: vec![edge("ab", 0, 1), edge("bc", 1, 2), edge("cd", 2, 3)],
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
        problem.nodes[0].parent = Some(0);
        problem.nodes[1].parent = Some(0);
        problem.rebuild_indexes();
        problem
    }

    /// The algorithm path must equal the old cgraph readback byte for byte,
    /// including the typed-column hash.
    fn assert_direct_fallback(source: Engine, profile: &str) {
        let problem = fallback_problem();
        let mut options = LayoutEngineOptions::default();
        options
            .engine_specific
            .insert("profile".into(), EngineValue::Str(profile.into()));
        let expected =
            crate::layout::adapter::legacy_state_from_cgraph(source, &problem, &options, None)
                .unwrap_or_else(|e| panic!("{source:?} profile={profile} legacy: {e:?}"));
        let mut direct = LayoutState::for_problem(&problem);
        GraphvizAlgorithm::new(source)
            .layout(&problem, &options, &mut direct, None)
            .unwrap_or_else(|e| panic!("{source:?} profile={profile} algorithm: {e:?}"));
        assert_eq!(
            direct, expected,
            "{source:?} profile={profile}: LayoutState"
        );
        assert_eq!(
            typed_layout_state_hash(&direct),
            typed_layout_state_hash(&expected),
            "{source:?} profile={profile}: typed hash"
        );
        // The fallback must be the target engine's own typed publication, not
        // the old cgraph readback path.
        let target = crate::layout::profile::effective_engine_for_options(source, &options)
            .expect("fallback target");
        let target_state = schedule_state_for_engine(target, &problem, &options, None)
            .expect("target has a schedule publisher")
            .expect("target schedule state");
        assert_eq!(
            direct, target_state,
            "{source:?} profile={profile}: fallback vs {target:?} schedule"
        );
    }

    /// Incremental two-non-TALA-engine fallbacks must publish the target's
    /// typed `LayoutState` directly and still match the readback byte for byte.
    fn assert_direct_fallback_with_previous(
        source: Engine,
        profile: &str,
        problem: &LayoutProblem,
    ) {
        let mut options = LayoutEngineOptions::default();
        options
            .engine_specific
            .insert("profile".into(), EngineValue::Str(profile.into()));
        let mut prev_state = LayoutState::for_problem(problem);
        GraphvizAlgorithm::new(source)
            .layout(problem, &options, &mut prev_state, None)
            .unwrap_or_else(|e| panic!("{source:?}: previous layout failed: {e:?}"));
        let prev_result = prev_state.to_result(problem);
        let expected = crate::layout::adapter::legacy_state_from_cgraph(
            source,
            problem,
            &options,
            Some(&prev_state),
        )
        .unwrap_or_else(|e| panic!("{source:?} profile={profile} legacy: {e:?}"));
        let mut direct = LayoutState::for_problem(problem);
        GraphvizAlgorithm::new(source)
            .layout(problem, &options, &mut direct, Some(&prev_result))
            .unwrap_or_else(|e| panic!("{source:?} profile={profile} algorithm: {e:?}"));
        assert_eq!(
            direct, expected,
            "{source:?} profile={profile} previous: LayoutState"
        );
        assert_eq!(
            typed_layout_state_hash(&direct),
            typed_layout_state_hash(&expected),
            "{source:?} profile={profile} previous: typed hash"
        );
        let target = crate::layout::profile::effective_engine_for_options(source, &options)
            .expect("fallback target");
        let target_state = schedule_state_for_engine(target, problem, &options, Some(&prev_state))
            .expect("target has a schedule publisher")
            .expect("target schedule state");
        assert_eq!(
            direct, target_state,
            "{source:?} profile={profile} previous: fallback vs {target:?} schedule"
        );
    }

    #[cfg(feature = "layout-tala")]
    #[test]
    fn dot_profile_d2_publishes_tala_state_directly() {
        assert_direct_fallback(Engine::Dot, "d2");
    }

    #[cfg(feature = "layout-tala")]
    #[test]
    fn tala_previous_fallback_stays_on_readback() {
        let problem = fallback_problem();
        let options = LayoutEngineOptions::default();
        let prev = LayoutState::for_problem(&problem);
        assert!(
            crate::layout::adapter::profile_fallback_state(
                Engine::Dot,
                Engine::Tala,
                &problem,
                &options,
                Some(&prev),
            )
            .is_none(),
            "a previous-state redirect to TALA must keep the cgraph readback"
        );
        assert!(
            crate::layout::adapter::profile_fallback_state(
                Engine::Tala,
                Engine::Dot,
                &problem,
                &options,
                Some(&prev),
            )
            .is_none(),
            "a previous-state redirect from TALA must keep the cgraph readback"
        );
    }

    #[cfg(all(feature = "layout-neato", feature = "layout-elk-graph"))]
    #[test]
    fn neato_profile_d2_publishes_elk_stress_state_directly_with_previous() {
        let basic = fallback_problem();
        assert_direct_fallback_with_previous(Engine::Neato, "d2", &basic);
        let clustered = fallback_clustered_problem();
        assert_direct_fallback_with_previous(Engine::Neato, "d2", &clustered);
    }

    #[cfg(all(feature = "layout-layered", not(feature = "layout-tala")))]
    #[test]
    fn dot_profile_d2_publishes_layered_state_directly() {
        assert_direct_fallback(Engine::Dot, "d2");
    }

    #[cfg(all(feature = "layout-layered", not(feature = "layout-tala")))]
    #[test]
    fn dot_profile_d2_publishes_layered_state_directly_with_previous() {
        let basic = fallback_problem();
        assert_direct_fallback_with_previous(Engine::Dot, "d2", &basic);
        let clustered = fallback_clustered_problem();
        assert_direct_fallback_with_previous(Engine::Dot, "d2", &clustered);
    }

    #[cfg(all(feature = "layout-dot", feature = "layout-tala"))]
    #[test]
    fn tala_profile_graphviz_publishes_dot_state_directly() {
        assert_direct_fallback(Engine::Tala, "graphviz");
    }

    #[cfg(all(feature = "layout-elk-layered", not(feature = "layout-tala")))]
    #[test]
    fn elk_layered_profile_graphviz_publishes_dot_state_directly_with_previous() {
        let basic = fallback_problem();
        assert_direct_fallback_with_previous(Engine::ElkLayered, "graphviz", &basic);
        let clustered = fallback_clustered_problem();
        assert_direct_fallback_with_previous(Engine::ElkLayered, "graphviz", &clustered);
    }

    #[cfg(all(feature = "layout-neato", feature = "layout-elk-graph"))]
    #[test]
    fn neato_profile_d2_publishes_elk_stress_state_directly() {
        assert_direct_fallback(Engine::Neato, "d2");
    }

    #[cfg(all(feature = "layout-fdp", feature = "layout-elk-graph"))]
    #[test]
    fn fdp_profile_d2_publishes_elk_force_state_directly() {
        assert_direct_fallback(Engine::Fdp, "d2");
    }

    #[cfg(all(feature = "layout-fdp", feature = "layout-elk-graph"))]
    #[test]
    fn fdp_profile_d2_publishes_elk_force_state_directly_with_previous() {
        let basic = fallback_problem();
        assert_direct_fallback_with_previous(Engine::Fdp, "d2", &basic);
        let clustered = fallback_clustered_problem();
        assert_direct_fallback_with_previous(Engine::Fdp, "d2", &clustered);
    }

    #[cfg(all(feature = "layout-twopi", feature = "layout-elk-graph"))]
    #[test]
    fn twopi_profile_d2_publishes_elk_radial_state_directly() {
        assert_direct_fallback(Engine::Twopi, "d2");
    }

    #[cfg(all(feature = "layout-osage", feature = "layout-elk-pack"))]
    #[test]
    fn osage_profile_d2_publishes_elk_box_state_directly() {
        assert_direct_fallback(Engine::Osage, "d2");
    }
}
