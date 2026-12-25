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
        #[cfg(not(target_arch = "wasm32"))]
        {
            let direct: Option<Result<LayoutState, crate::layout::LayoutFailure>> = match self
                .engine
            {
                #[cfg(feature = "layout-dot")]
                Engine::Dot => Some(crate::layout::dot::schedule::dot_layout_state_via_schedule(
                    problem,
                    options,
                    previous_state.as_ref(),
                )),
                #[cfg(feature = "layout-neato")]
                Engine::Neato => Some(
                    crate::layout::neato::schedule::neato_layout_state_via_schedule(
                        problem,
                        options,
                        previous_state.as_ref(),
                    ),
                ),
                #[cfg(feature = "layout-fdp")]
                Engine::Fdp => Some(crate::layout::fdp::schedule::fdp_layout_state_via_schedule(
                    problem,
                    options,
                    previous_state.as_ref(),
                )),
                #[cfg(feature = "layout-sfdp")]
                Engine::Sfdp => Some(
                    crate::layout::sfdp::schedule::sfdp_layout_state_via_schedule(
                        problem,
                        options,
                        previous_state.as_ref(),
                    ),
                ),
                #[cfg(feature = "layout-twopi")]
                Engine::Twopi => Some(
                    crate::layout::twopi::schedule::twopi_layout_state_via_schedule(
                        problem,
                        options,
                        previous_state.as_ref(),
                    ),
                ),
                #[cfg(feature = "layout-circo")]
                Engine::Circo => Some(
                    crate::layout::circo::schedule::circo_layout_state_via_schedule(
                        problem,
                        options,
                        previous_state.as_ref(),
                    ),
                ),
                #[cfg(feature = "layout-osage")]
                Engine::Osage => Some(
                    crate::layout::osage::schedule::osage_layout_state_via_schedule(
                        problem,
                        options,
                        previous_state.as_ref(),
                    ),
                ),
                #[cfg(feature = "layout-patchwork")]
                Engine::Patchwork => Some(
                    crate::layout::patchwork::schedule::patchwork_layout_state_via_schedule(
                        problem,
                        options,
                        previous_state.as_ref(),
                    ),
                ),
                #[cfg(feature = "layout-layered")]
                Engine::Layered => Some(
                    crate::layout::dot::schedule::layered_layout_state_via_schedule(
                        problem,
                        options,
                        previous_state.as_ref(),
                    ),
                ),
                Engine::Nop1 | Engine::Nop2 => {
                    Some(crate::layout::nop_schedule::nop_layout_state_via_schedule(
                        self.engine,
                        problem,
                        options,
                        previous_state.as_ref(),
                    ))
                }
                _ => None,
            };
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
