//! Unified layout algorithm contract and pipeline (T-051).
//!
//! One [`LayoutAlgorithm`] trait is the layout-level contract for every
//! engine (Graphviz plugins, extension algorithms, mock engines and layout
//! phase compositions).  Algorithms read the canonical SoA/CSR
//! [`LayoutProblem`], mutate typed [`LayoutState`] columns, and may consume a
//! previous [`LayoutResult`] for continuity.  The driver validates input,
//! negotiates both layout-core capabilities and the algorithm registry's
//! `requires`/`provides` declarations, runs the algorithm, validates finite
//! output, applies optional post-passes and can emit verified `layout.*`
//! Drawing IR.

use crate::ir::{ContainerView, StorageModule};
use crate::layout_bridge::LayoutEngineOptions;
use crate::layout_problem::{LayoutEndpoint, LayoutProblem, LayoutResult, LayoutState};
use crate::model::Module;
use crate::verify::{VerifiedModule, verify_at_boundary};
use std::collections::BTreeSet;
use std::fmt;

/// Compatibility alias matching layout-core's `EngineOptions` name.
pub type EngineOptions = LayoutEngineOptions;

/// Capability features (layout-core v1 feature set plus named registry
/// capabilities).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Feature {
    /// Ordinary self-loop (u == v, u is not a container).
    SelfLoops,
    /// Connections involving a container and its descendants (including
    /// container self-loops).
    ContainerEdges,
    /// A container node carries a requested size.
    ContainerDimensions,
    /// Edges may carry labels.
    EdgeLabels,
    /// Named capability declared in `defs/algorithms.td` `requires`/`provides`.
    Capability(&'static str),
}

impl Feature {
    pub const ALL: [Feature; 4] = [
        Feature::SelfLoops,
        Feature::ContainerEdges,
        Feature::ContainerDimensions,
        Feature::EdgeLabels,
    ];
}

/// How an engine participates in incremental layout (T-093, GOAL.md D-04).
///
/// `Continuity` engines consume the previous revision's layout and keep
/// surviving geometry; `Fresh` engines always lay out the current input from
/// scratch, which is byte-identical to a one-shot layout.  The policy is
/// declared once in `defs/algorithms.td` and read from the generated registry
/// instead of being hard-coded per engine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IncrementalPolicy {
    /// Recompute the whole layout from scratch on every revision.
    #[default]
    Fresh,
    /// Reuse previous geometry for surviving ids and place only new elements.
    Continuity,
}

impl IncrementalPolicy {
    /// Policy declared by the algorithm registry, if the name is registered.
    pub fn for_algorithm(name: &str) -> Option<IncrementalPolicy> {
        crate::schema_gen::algorithm(name).map(|info| {
            if info.continuity {
                IncrementalPolicy::Continuity
            } else {
                IncrementalPolicy::Fresh
            }
        })
    }

    pub fn is_continuity(self) -> bool {
        matches!(self, IncrementalPolicy::Continuity)
    }
}

/// Immutable capability declaration fixed at construction time.
#[derive(Debug, Clone)]
pub struct Capabilities {
    supported: &'static [Feature],
}

impl Capabilities {
    pub fn new(supported: &'static [Feature]) -> Self {
        Capabilities { supported }
    }

    pub fn supports(&self, feature: Feature) -> bool {
        self.supported.contains(&feature)
    }
}

/// Typed layout errors.
#[derive(Debug, Clone, PartialEq)]
pub enum LayoutError {
    /// Input graph is malformed (duplicate ids, dangling endpoints, ...).
    InvalidInput(String),
    /// Engine declares the feature unsupported.
    UnsupportedFeature {
        engine: &'static str,
        feature: Feature,
    },
    /// Engine execution or result validation failure.
    Engine(String),
}

impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LayoutError::InvalidInput(m) => write!(f, "invalid layout input: {m}"),
            LayoutError::UnsupportedFeature { engine, feature } => {
                write!(
                    f,
                    "layout engine \"{engine}\" does not support feature {feature:?}"
                )
            }
            LayoutError::Engine(m) => write!(f, "layout engine error: {m}"),
        }
    }
}

impl std::error::Error for LayoutError {}

/// Unified layout-algorithm contract over the SoA problem/state (T-051).
///
/// This is the only engine trait in the workspace: an algorithm consumes a
/// [`LayoutProblem`], mutates typed [`LayoutState`] columns, and optionally
/// receives the previous revision's result for continuity.
pub trait LayoutAlgorithm: Sync {
    fn id(&self) -> &'static str;
    fn version(&self) -> &'static str;
    fn capabilities(&self) -> Capabilities;
    fn incremental_policy(&self) -> IncrementalPolicy {
        self.algorithm_name()
            .and_then(IncrementalPolicy::for_algorithm)
            .unwrap_or_default()
    }

    /// Registry name in `defs/algorithms.td` (e.g. `"dot"` for the stable
    /// shared id `"graphviz.dot"`).  `None` for unregistered mock/test
    /// algorithms.
    fn algorithm_name(&self) -> Option<&'static str> {
        None
    }

    /// Capabilities consumed by this algorithm, read from the registry.
    fn requires(&self) -> &'static [&'static str] {
        self.algorithm_name()
            .and_then(crate::schema_gen::algorithm)
            .map(|info| info.requires)
            .unwrap_or(&[])
    }

    /// Capabilities produced by this algorithm, read from the registry.
    fn provides(&self) -> &'static [&'static str] {
        self.algorithm_name()
            .and_then(crate::schema_gen::algorithm)
            .map(|info| info.provides)
            .unwrap_or(&[])
    }

    fn layout(
        &self,
        problem: &LayoutProblem,
        options: &LayoutEngineOptions,
        state: &mut LayoutState,
        previous: Option<&LayoutResult>,
    ) -> Result<(), LayoutError>;
}

/// A post-pass transforms a layout result in place; any error short-circuits.
pub trait PostPass: Sync {
    fn name(&self) -> &'static str;
    fn apply(&self, result: &mut LayoutResult, problem: &LayoutProblem) -> Result<(), LayoutError>;
}

/// Ordered post-pass chain.
pub struct PostPassChain {
    passes: Vec<Box<dyn PostPass>>,
}

impl PostPassChain {
    pub fn new(passes: Vec<Box<dyn PostPass>>) -> Self {
        PostPassChain { passes }
    }

    pub fn is_empty(&self) -> bool {
        self.passes.is_empty()
    }

    pub fn len(&self) -> usize {
        self.passes.len()
    }

    pub fn pass_names(&self) -> Vec<&'static str> {
        self.passes.iter().map(|p| p.name()).collect()
    }

    pub fn run(
        &self,
        result: &mut LayoutResult,
        problem: &LayoutProblem,
    ) -> Result<(), LayoutError> {
        for pass in &self.passes {
            pass.apply(result, problem)?;
        }
        Ok(())
    }
}

fn node_descends_from(problem: &LayoutProblem, desc: u32, anc: u32) -> bool {
    let mut current = desc;
    let mut steps = 0usize;
    while let Some(parent) = problem
        .nodes
        .get(current as usize)
        .and_then(|n| n.parent_node)
    {
        if parent == anc {
            return true;
        }
        current = parent;
        steps += 1;
        if steps > problem.nodes.len() {
            break;
        }
    }
    false
}

/// Determine which layout-core v1 features a problem requires.
///
/// A node is a container when another node names it as parent.  Explicit
/// cluster entries are handled by the problem's cluster tree and are not
/// counted as v1 container-node features.
pub fn required_features(problem: &LayoutProblem) -> Vec<Feature> {
    let containers: BTreeSet<u32> = problem
        .nodes
        .iter()
        .filter_map(|node| node.parent_node)
        .collect();
    let mut features = Vec::new();
    let mut self_loops = false;
    let mut container_edges = false;
    let mut edge_labels = false;
    for edge in &problem.edges {
        let (LayoutEndpoint::Node(source), LayoutEndpoint::Node(target)) =
            (edge.source, edge.target)
        else {
            continue;
        };
        if source == target {
            if containers.contains(&source) {
                container_edges = true;
            } else {
                self_loops = true;
            }
        } else {
            let src_container = containers.contains(&source);
            let tgt_container = containers.contains(&target);
            if (src_container && node_descends_from(problem, target, source))
                || (tgt_container && node_descends_from(problem, source, target))
            {
                container_edges = true;
            }
        }
        if edge.label.is_some() {
            edge_labels = true;
        }
    }
    let container_dims = problem.nodes.iter().enumerate().any(|(i, node)| {
        containers.contains(&(i as u32)) && (node.width > 0.0 || node.height > 0.0)
    });
    if self_loops {
        features.push(Feature::SelfLoops);
    }
    if container_edges {
        features.push(Feature::ContainerEdges);
    }
    if container_dims {
        features.push(Feature::ContainerDimensions);
    }
    if edge_labels {
        features.push(Feature::EdgeLabels);
    }
    features
}

/// Check that the algorithm declares every v1 feature required by the problem.
pub fn check_capabilities(
    algorithm: &dyn LayoutAlgorithm,
    problem: &LayoutProblem,
) -> Result<(), LayoutError> {
    let capabilities = algorithm.capabilities();
    for feature in required_features(problem) {
        if !capabilities.supports(feature) {
            return Err(LayoutError::UnsupportedFeature {
                engine: algorithm.id(),
                feature,
            });
        }
    }
    Ok(())
}

/// Runtime negotiation of `defs/algorithms.td` `requires`/`provides`.
///
/// Every requirement must be supplied by the problem representation (or by a
/// previous stage in a composition).  Missing capabilities fail closed with a
/// typed [`LayoutError::UnsupportedFeature`] instead of silently degrading.
pub fn negotiate_requirements(
    algorithm: &dyn LayoutAlgorithm,
    problem: &LayoutProblem,
) -> Result<(), LayoutError> {
    negotiate_stage(algorithm, problem, &BTreeSet::new())
}

fn negotiate_stage(
    algorithm: &dyn LayoutAlgorithm,
    problem: &LayoutProblem,
    provided: &BTreeSet<&'static str>,
) -> Result<(), LayoutError> {
    for requirement in algorithm.requires() {
        if problem.supports_capability(requirement) || provided.contains(requirement) {
            continue;
        }
        return Err(LayoutError::UnsupportedFeature {
            engine: algorithm.id(),
            feature: Feature::Capability(requirement),
        });
    }
    Ok(())
}

/// Negotiate `requires`/`provides` across an ordered composition of
/// algorithms: every stage's requirements must be supplied by the problem or
/// by an earlier stage's `provides`, and each stage's `provides` become
/// available to subsequent stages.
pub fn negotiate_composition(
    problem: &LayoutProblem,
    stages: &[&dyn LayoutAlgorithm],
) -> Result<(), LayoutError> {
    let mut provided: BTreeSet<&'static str> = BTreeSet::new();
    for stage in stages {
        check_capabilities(*stage, problem)?;
        negotiate_stage(*stage, problem, &provided)?;
        provided.extend(stage.provides().iter().copied());
    }
    Ok(())
}

/// Negotiate capabilities and registry requirements before running an
/// algorithm.
pub fn negotiate(
    algorithm: &dyn LayoutAlgorithm,
    problem: &LayoutProblem,
) -> Result<(), LayoutError> {
    check_capabilities(algorithm, problem)?;
    negotiate_requirements(algorithm, problem)
}

/// Validate a layout problem and options.
pub fn validate_input(
    problem: &LayoutProblem,
    options: &LayoutEngineOptions,
) -> Result<(), LayoutError> {
    problem
        .validate()
        .map_err(|err| LayoutError::InvalidInput(err.to_string()))?;
    options
        .validate_finite()
        .map_err(|err| LayoutError::InvalidInput(err.to_string()))?;
    Ok(())
}

fn validate_result(engine_id: &str, result: &LayoutResult) -> Result<(), LayoutError> {
    result.validate_finite().map_err(|err| {
        LayoutError::Engine(format!(
            "engine '{engine_id}' produced non-finite layout result: {err}"
        ))
    })
}

/// Execute the shared layout pipeline: validate input, negotiate capabilities,
/// run the algorithm into typed state, publish/validate finite output and apply
/// the post-pass chain.
pub fn run_layout_pipeline(
    algorithm: &dyn LayoutAlgorithm,
    problem: &LayoutProblem,
    options: &LayoutEngineOptions,
    previous: Option<&LayoutResult>,
    post_passes: Option<&PostPassChain>,
) -> Result<LayoutResult, LayoutError> {
    validate_input(problem, options)?;
    negotiate(algorithm, problem)?;
    let mut state = LayoutState::for_problem(problem);
    algorithm.layout(problem, options, &mut state, previous)?;
    state.validate_finite().map_err(|err| {
        LayoutError::Engine(format!(
            "engine '{}' produced non-finite layout state: {err}",
            algorithm.id()
        ))
    })?;
    let mut result = state.to_result(problem);
    validate_result(algorithm.id(), &result)?;
    if let Some(chain) = post_passes {
        chain.run(&mut result, problem)?;
        validate_result(algorithm.id(), &result)?;
    }
    Ok(result)
}

/// Complete verified artifacts produced by the shared layout pipeline from a
/// frontend Drawing IR module.
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutPipelineOutput {
    pub problem: LayoutProblem,
    pub result: LayoutResult,
    pub layout_module: Module,
}

fn invalid_diagram(errors: &[crate::verify::VerifyError]) -> LayoutError {
    let details = errors
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("; ");
    LayoutError::InvalidInput(format!("invalid diagram module: {details}"))
}

/// Run the shared layout pipeline on a diagram module, verifying it at the
/// boundary first, and emit a verified layout.* module.
pub fn layout_diagram_module(
    algorithm: &dyn LayoutAlgorithm,
    diagram: &Module,
    options: &LayoutEngineOptions,
    post_passes: Option<&PostPassChain>,
) -> Result<LayoutPipelineOutput, LayoutError> {
    verify_at_boundary(diagram).map_err(|errors| invalid_diagram(&errors))?;
    layout_diagram_module_inner(algorithm, diagram, options, post_passes)
}

/// Run the shared layout pipeline on an already verified diagram module
/// without repeating the boundary verifier.
pub fn layout_diagram_module_verified(
    algorithm: &dyn LayoutAlgorithm,
    diagram: &VerifiedModule<'_>,
    options: &LayoutEngineOptions,
    post_passes: Option<&PostPassChain>,
) -> Result<LayoutPipelineOutput, LayoutError> {
    layout_diagram_module_inner(algorithm, diagram.as_module(), options, post_passes)
}

/// Chunk-backed boundary path: verify the diagram directly from
/// [`StorageModule`] chunks, decode it, and run the layout pipeline without
/// repeating the owned verifier.
pub fn layout_diagram_storage(
    algorithm: &dyn LayoutAlgorithm,
    diagram: &StorageModule,
    options: &LayoutEngineOptions,
    post_passes: Option<&PostPassChain>,
) -> Result<LayoutPipelineOutput, LayoutError> {
    let verified = VerifiedModule::from_storage(diagram)
        .map_err(|errors| invalid_diagram(&errors.into_verify_errors()))?;
    layout_diagram_module_verified(algorithm, &verified, options, post_passes)
}

/// Chunk-backed boundary path for a borrowed container.
pub fn layout_diagram_container(
    algorithm: &dyn LayoutAlgorithm,
    diagram: &ContainerView<'_>,
    options: &LayoutEngineOptions,
    post_passes: Option<&PostPassChain>,
) -> Result<LayoutPipelineOutput, LayoutError> {
    let verified = VerifiedModule::from_container(diagram)
        .map_err(|errors| invalid_diagram(&errors.into_verify_errors()))?;
    layout_diagram_module_verified(algorithm, &verified, options, post_passes)
}

fn layout_diagram_module_inner(
    algorithm: &dyn LayoutAlgorithm,
    diagram: &Module,
    options: &LayoutEngineOptions,
    post_passes: Option<&PostPassChain>,
) -> Result<LayoutPipelineOutput, LayoutError> {
    let problem = LayoutProblem::from_diagram_module(diagram)
        .map_err(|err| LayoutError::InvalidInput(err.to_string()))?;
    let result = run_layout_pipeline(algorithm, &problem, options, None, post_passes)?;
    let layout_module = result
        .to_verified_layout_module()
        .map_err(|err| LayoutError::Engine(err.to_string()))?
        .into_module();
    Ok(LayoutPipelineOutput {
        problem,
        result,
        layout_module,
    })
}

/// Contract-testing helpers (layout-core v1 port).
pub mod contract {
    use super::*;
    use crate::layout_problem::{LayoutLabel, ProblemEdge, ProblemNode};

    /// Contract failure (check = violated property name).
    #[derive(Debug, Clone, PartialEq)]
    pub struct ContractFailure {
        pub check: &'static str,
        pub detail: String,
    }

    impl fmt::Display for ContractFailure {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "contract [{}] violated: {}", self.check, self.detail)
        }
    }

    impl std::error::Error for ContractFailure {}

    /// Property 1: success results have finite geometry.
    pub fn assert_finite(result: &LayoutResult) -> Result<(), String> {
        result.validate_finite().map_err(|err| err.to_string())
    }

    fn node(id: &str) -> ProblemNode {
        ProblemNode {
            id: id.into(),
            width: 100.0,
            height: 50.0,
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

    /// Three-node, two-edge baseline problem.
    pub fn simple_graph() -> LayoutProblem {
        LayoutProblem {
            nodes: vec![node("a"), node("b"), node("c")],
            edges: vec![edge("ab", 0, 1), edge("bc", 1, 2)],
            ..LayoutProblem::default()
        }
    }

    /// Minimal problem requiring a given feature.
    pub fn feature_graph(feature: Feature) -> LayoutProblem {
        let mut problem = simple_graph();
        match feature {
            Feature::SelfLoops => problem.edges.push(edge("self", 0, 0)),
            Feature::ContainerEdges | Feature::ContainerDimensions => {
                problem.nodes[1].parent_node = Some(0);
            }
            Feature::EdgeLabels => {
                problem.edges[0].label = Some(LayoutLabel {
                    text: "t".into(),
                    width: 8.0,
                    height: 12.0,
                });
            }
            Feature::Capability(_) => {}
        }
        problem
    }

    /// Malformed inputs (property 3).
    pub fn bad_inputs() -> Vec<(&'static str, LayoutProblem)> {
        let mut dup = simple_graph();
        dup.nodes[1].id = "a".into();
        let mut dangling = simple_graph();
        dangling.edges[0].target = LayoutEndpoint::Node(9);
        vec![
            ("duplicate node id", dup),
            ("dangling edge endpoint", dangling),
        ]
    }

    fn layout_caught(
        algorithm: &dyn LayoutAlgorithm,
        problem: &LayoutProblem,
    ) -> Result<Result<LayoutResult, LayoutError>, ContractFailure> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut state = LayoutState::for_problem(problem);
            match algorithm.layout(problem, &EngineOptions::default(), &mut state, None) {
                Ok(()) => {
                    let result = state.to_result(problem);
                    match result.validate_finite() {
                        Ok(()) => Ok(result),
                        Err(err) => Err(LayoutError::Engine(err.to_string())),
                    }
                }
                Err(err) => Err(err),
            }
        }))
        .map_err(|payload| {
            let detail = payload
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "panic".into());
            ContractFailure {
                check: "no-panic",
                detail,
            }
        })
    }

    /// Run the full five-property contract suite against an algorithm.
    pub fn run_full_suite(algorithm: &dyn LayoutAlgorithm) -> Result<(), ContractFailure> {
        // Property 5: trivial cases succeed finitely.
        for (name, problem) in [
            ("empty graph", LayoutProblem::default()),
            (
                "single node",
                LayoutProblem {
                    nodes: vec![node("x")],
                    ..LayoutProblem::default()
                },
            ),
        ] {
            let result = layout_caught(algorithm, &problem)?.map_err(|err| ContractFailure {
                check: "trivial",
                detail: format!("{name}: expected Ok, got {err}"),
            })?;
            assert_finite(&result).map_err(|detail| ContractFailure {
                check: "finiteness",
                detail: format!("{name}: {detail}"),
            })?;
        }

        // Property 2: determinism.
        {
            let problem = simple_graph();
            let first = layout_caught(algorithm, &problem)?.map_err(|err| ContractFailure {
                check: "determinism",
                detail: format!("first run: {err}"),
            })?;
            let second = layout_caught(algorithm, &problem)?.map_err(|err| ContractFailure {
                check: "determinism",
                detail: format!("second run: {err}"),
            })?;
            if first != second {
                return Err(ContractFailure {
                    check: "determinism",
                    detail: "two runs differ".into(),
                });
            }
        }

        // Property 4: capability honesty.
        for feature in Feature::ALL {
            let supported = algorithm.capabilities().supports(feature);
            let problem = feature_graph(feature);
            match layout_caught(algorithm, &problem)? {
                Ok(result) => {
                    if !supported {
                        return Err(ContractFailure {
                            check: "capability-honesty",
                            detail: format!("engine claims !{feature:?} but accepted the graph"),
                        });
                    }
                    assert_finite(&result).map_err(|detail| ContractFailure {
                        check: "finiteness",
                        detail: format!("{feature:?}: {detail}"),
                    })?;
                }
                Err(LayoutError::UnsupportedFeature { .. }) => {
                    if supported {
                        return Err(ContractFailure {
                            check: "capability-honesty",
                            detail: format!(
                                "engine claims {feature:?} but returned UnsupportedFeature"
                            ),
                        });
                    }
                }
                Err(err) => {
                    if supported {
                        return Err(ContractFailure {
                            check: "capability-honesty",
                            detail: format!("{feature:?}: declared supported but failed: {err}"),
                        });
                    }
                }
            }
        }

        // Property 3: bad inputs rejected as InvalidInput, never panic/Ok.
        for (name, problem) in bad_inputs() {
            match layout_caught(algorithm, &problem)? {
                Err(LayoutError::InvalidInput(_)) => {}
                Err(err) => {
                    return Err(ContractFailure {
                        check: "bad-input-rejection",
                        detail: format!("{name}: expected InvalidInput, got {err}"),
                    });
                }
                Ok(_) => {
                    return Err(ContractFailure {
                        check: "bad-input-rejection",
                        detail: format!("{name}: expected Err, got Ok"),
                    });
                }
            }
        }

        // Property 1: baseline graph succeeds finitely.
        {
            let problem = simple_graph();
            let result = layout_caught(algorithm, &problem)?.map_err(|err| ContractFailure {
                check: "baseline",
                detail: format!("simple graph: {err}"),
            })?;
            assert_finite(&result).map_err(|detail| ContractFailure {
                check: "finiteness",
                detail,
            })?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout_problem::{LayoutEndpoint, Point, ProblemEdge, ProblemNode};

    struct Pass {
        name: &'static str,
        order: &'static std::sync::atomic::AtomicUsize,
        fail: bool,
    }

    impl PostPass for Pass {
        fn name(&self) -> &'static str {
            self.name
        }

        fn apply(
            &self,
            result: &mut LayoutResult,
            _problem: &LayoutProblem,
        ) -> Result<(), LayoutError> {
            self.order.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if self.fail {
                return Err(LayoutError::Engine("boom".into()));
            }
            for node in &mut result.nodes {
                node.x += 1.0;
            }
            Ok(())
        }
    }

    struct MockEngine {
        supported: &'static [Feature],
        require_tree: bool,
    }

    impl MockEngine {
        fn new(supported: &'static [Feature]) -> MockEngine {
            MockEngine {
                supported,
                require_tree: false,
            }
        }
    }

    impl LayoutAlgorithm for MockEngine {
        fn id(&self) -> &'static str {
            "mock"
        }
        fn version(&self) -> &'static str {
            "0.1"
        }
        fn algorithm_name(&self) -> Option<&'static str> {
            self.require_tree.then_some("tree")
        }
        fn requires(&self) -> &'static [&'static str] {
            if self.require_tree {
                &["tree_input"]
            } else {
                &[]
            }
        }
        fn capabilities(&self) -> Capabilities {
            Capabilities::new(self.supported)
        }
        fn layout(
            &self,
            problem: &LayoutProblem,
            _options: &LayoutEngineOptions,
            state: &mut LayoutState,
            _previous: Option<&LayoutResult>,
        ) -> Result<(), LayoutError> {
            problem
                .validate()
                .map_err(|err| LayoutError::InvalidInput(err.to_string()))?;
            check_capabilities(self, problem)?;
            for (idx, node) in problem.nodes.iter().enumerate() {
                state.node_x[idx] = 50.0 + 120.0 * idx as f64;
                state.node_y[idx] = 60.0;
                state.node_width[idx] = node.width.max(10.0);
                state.node_height[idx] = node.height.max(10.0);
            }
            for (idx, edge) in problem.edges.iter().enumerate() {
                let start = state.points.len();
                state.points.push(Point::new(0.0, 0.0));
                state.points.push(Point::new(10.0, 10.0));
                state.edge_points[idx] = crate::CsrRange::new(start, 2);
                if edge.label.is_some() {
                    state.edge_label_pos[idx] = Some(Point::new(5.0, 5.0));
                }
            }
            state.graph_width = 50.0 + 120.0 * problem.nodes.len().max(1) as f64;
            state.graph_height = 120.0;
            Ok(())
        }
    }

    #[test]
    fn capability_and_error_display_shapes() {
        let caps = Capabilities::new(&[Feature::SelfLoops, Feature::EdgeLabels]);
        assert!(caps.supports(Feature::SelfLoops));
        assert!(!caps.supports(Feature::ContainerEdges));
        let err = LayoutError::UnsupportedFeature {
            engine: "dagro",
            feature: Feature::ContainerEdges,
        };
        assert!(err.to_string().contains("dagro"));
        let invalid = LayoutError::InvalidInput("dup id".into());
        assert!(invalid.to_string().contains("dup id"));
    }

    #[test]
    fn post_pass_chain_runs_in_order_and_short_circuits() {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let chain = PostPassChain::new(vec![
            Box::new(Pass {
                name: "p1",
                order: &N,
                fail: false,
            }),
            Box::new(Pass {
                name: "p2",
                order: &N,
                fail: true,
            }),
            Box::new(Pass {
                name: "p3",
                order: &N,
                fail: false,
            }),
        ]);
        let problem = LayoutProblem::default();
        let mut result = LayoutResult::default();
        let err = chain.run(&mut result, &problem).unwrap_err();
        assert!(matches!(err, LayoutError::Engine(m) if m == "boom"));
        assert_eq!(N.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    #[test]
    fn pipeline_negotiates_capabilities_and_runs_post_passes() {
        let engine = MockEngine::new(&[Feature::SelfLoops, Feature::EdgeLabels]);
        let problem = contract::feature_graph(Feature::EdgeLabels);
        let mut result =
            run_layout_pipeline(&engine, &problem, &EngineOptions::default(), None, None)
                .expect("supported feature graph");
        assert_eq!(result.edges[0].label_pos, Some(Point::new(5.0, 5.0)));

        let unsupported = contract::feature_graph(Feature::ContainerDimensions);
        let err = run_layout_pipeline(&engine, &unsupported, &EngineOptions::default(), None, None)
            .unwrap_err();
        assert!(matches!(err, LayoutError::UnsupportedFeature { .. }));

        static M: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let chain = PostPassChain::new(vec![Box::new(Pass {
            name: "shift",
            order: &M,
            fail: false,
        })]);
        let before = result.nodes[0].x;
        result = run_layout_pipeline(
            &engine,
            &contract::simple_graph(),
            &EngineOptions::default(),
            None,
            Some(&chain),
        )
        .expect("post pass pipeline");
        assert_eq!(result.nodes[0].x, before + 1.0);
        assert_eq!(chain.pass_names(), vec!["shift"]);
    }

    #[test]
    fn pipeline_rejects_bad_input_before_engine() {
        let engine = MockEngine::new(&[Feature::SelfLoops]);
        let (_, dup) = contract::bad_inputs().remove(0);
        let err =
            run_layout_pipeline(&engine, &dup, &EngineOptions::default(), None, None).unwrap_err();
        assert!(matches!(err, LayoutError::InvalidInput(_)));
    }

    #[test]
    fn mock_engine_passes_full_contract_suite() {
        let engine = MockEngine::new(&Feature::ALL);
        assert_eq!(contract::run_full_suite(&engine), Ok(()));
    }

    #[test]
    fn mock_engine_dishonest_capability_is_caught() {
        struct AlwaysOkEngine;
        impl LayoutAlgorithm for AlwaysOkEngine {
            fn id(&self) -> &'static str {
                "dishonest"
            }
            fn version(&self) -> &'static str {
                "0"
            }
            fn capabilities(&self) -> Capabilities {
                Capabilities::new(&[])
            }
            fn layout(
                &self,
                problem: &LayoutProblem,
                _options: &LayoutEngineOptions,
                state: &mut LayoutState,
                _previous: Option<&LayoutResult>,
            ) -> Result<(), LayoutError> {
                for (idx, node) in problem.nodes.iter().enumerate() {
                    state.node_width[idx] = node.width;
                    state.node_height[idx] = node.height;
                }
                Ok(())
            }
        }
        let err = contract::run_full_suite(&AlwaysOkEngine).unwrap_err();
        assert_eq!(err.check, "capability-honesty");
    }

    #[test]
    fn registry_requires_are_negotiated_at_runtime() {
        let mut engine = MockEngine::new(&Feature::ALL);
        engine.require_tree = true;
        let cyclic = LayoutProblem {
            nodes: vec![
                ProblemNode {
                    id: "a".into(),
                    ..ProblemNode::default()
                },
                ProblemNode {
                    id: "b".into(),
                    ..ProblemNode::default()
                },
                ProblemNode {
                    id: "c".into(),
                    ..ProblemNode::default()
                },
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
                ProblemEdge {
                    id: "ca".into(),
                    source: LayoutEndpoint::Node(2),
                    target: LayoutEndpoint::Node(0),
                    ..ProblemEdge::default()
                },
            ],
            ..LayoutProblem::default()
        };
        let err = negotiate(&engine, &cyclic).unwrap_err();
        assert!(
            matches!(
                err,
                LayoutError::UnsupportedFeature {
                    feature: Feature::Capability("tree_input"),
                    ..
                }
            ),
            "{err:?}"
        );
        let tree = problem_with_edges(&[(0, 1), (1, 2)]);
        negotiate(&engine, &tree).expect("tree satisfies tree_input");
        assert_eq!(engine.requires(), &["tree_input"]);
        assert_eq!(engine.provides(), &["tree"]);
    }

    fn problem_with_edges(edges: &[(u32, u32)]) -> LayoutProblem {
        let n = edges.iter().flat_map(|&(a, b)| [a, b]).max().unwrap_or(0) + 1;
        LayoutProblem {
            nodes: (0..n)
                .map(|i| ProblemNode {
                    id: format!("n{i}"),
                    ..ProblemNode::default()
                })
                .collect(),
            edges: edges
                .iter()
                .enumerate()
                .map(|(i, &(a, b))| ProblemEdge {
                    id: format!("e{i}"),
                    source: LayoutEndpoint::Node(a),
                    target: LayoutEndpoint::Node(b),
                    ..ProblemEdge::default()
                })
                .collect(),
            ..LayoutProblem::default()
        }
    }

    struct StagedAlgorithm {
        id: &'static str,
        requires: &'static [&'static str],
        provides: &'static [&'static str],
    }

    impl LayoutAlgorithm for StagedAlgorithm {
        fn id(&self) -> &'static str {
            self.id
        }
        fn version(&self) -> &'static str {
            "1"
        }
        fn capabilities(&self) -> Capabilities {
            Capabilities::new(&Feature::ALL)
        }
        fn requires(&self) -> &'static [&'static str] {
            self.requires
        }
        fn provides(&self) -> &'static [&'static str] {
            self.provides
        }
        fn layout(
            &self,
            problem: &LayoutProblem,
            _options: &LayoutEngineOptions,
            state: &mut LayoutState,
            _previous: Option<&LayoutResult>,
        ) -> Result<(), LayoutError> {
            *state = LayoutState::for_problem(problem);
            Ok(())
        }
    }

    #[test]
    fn composition_negotiates_requires_against_prior_provides() {
        let provider = StagedAlgorithm {
            id: "provider",
            requires: &[],
            provides: &["custom_cap"],
        };
        let consumer = StagedAlgorithm {
            id: "consumer",
            requires: &["custom_cap"],
            provides: &[],
        };
        let problem = LayoutProblem::default();
        let err = negotiate(&consumer, &problem).unwrap_err();
        assert!(matches!(
            err,
            LayoutError::UnsupportedFeature {
                feature: Feature::Capability("custom_cap"),
                ..
            }
        ));
        negotiate_composition(&problem, &[&provider, &consumer])
            .expect("prior stage provides the capability");
        let err = negotiate_composition(&problem, &[&consumer, &provider]).unwrap_err();
        assert!(matches!(
            err,
            LayoutError::UnsupportedFeature {
                feature: Feature::Capability("custom_cap"),
                ..
            }
        ));
    }

    #[test]
    fn verified_and_chunk_backed_layout_inputs_match_owned_pipeline() {
        let diagram = contract::simple_graph()
            .to_diagram_module()
            .expect("diagram module");
        let storage = StorageModule::from_model(&diagram).expect("diagram storage");
        let bytes = storage.to_container();
        let view = ContainerView::parse(&bytes).expect("diagram container");
        let engine = MockEngine::new(&Feature::ALL);
        let options = EngineOptions::default();
        let owned = layout_diagram_module(&engine, &diagram, &options, None)
            .expect("owned layout pipeline");
        let verified = VerifiedModule::verify_ref(&diagram).expect("verified diagram");
        let by_verified = layout_diagram_module_verified(&engine, &verified, &options, None)
            .expect("verified layout pipeline");
        let by_storage = layout_diagram_storage(&engine, &storage, &options, None)
            .expect("storage layout pipeline");
        let by_container = layout_diagram_container(&engine, &view, &options, None)
            .expect("container layout pipeline");
        assert_eq!(by_verified, owned);
        assert_eq!(by_storage, owned);
        assert_eq!(by_container, owned);
    }

    #[test]
    fn layout_diagram_module_emits_verified_layout_ir() {
        let b = contract::simple_graph();
        let diagram = b.to_diagram_module().expect("diagram module");
        let engine = MockEngine::new(&Feature::ALL);
        let output = layout_diagram_module(&engine, &diagram, &EngineOptions::default(), None)
            .expect("layout pipeline");
        verify_at_boundary(&output.layout_module).expect("layout module verifies");
        assert_eq!(output.result.nodes.len(), 3);
        assert_eq!(output.problem.nodes.len(), 3);
        let ops: Vec<&str> = output
            .layout_module
            .ops
            .iter()
            .map(|op| op.name.as_str())
            .collect();
        assert!(ops.contains(&"layout.graph"));
        fn count_ops(ops: &[crate::Operation], name: &str) -> usize {
            ops.iter()
                .map(|op| {
                    usize::from(op.name == name)
                        + op.regions
                            .iter()
                            .map(|r| count_ops(&r.ops, name))
                            .sum::<usize>()
                })
                .sum()
        }
        assert_eq!(count_ops(&output.layout_module.ops, "layout.node"), 3);
    }
}
