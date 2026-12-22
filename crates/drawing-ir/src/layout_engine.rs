//! Shared layout engine contract and pipeline (layout-core v1 port).
//!
//! This module ports the shared layout contract from
//! `src.diagram-port/layout-core` onto the richer Drawing IR layout bridge:
//! an engine declares immutable capabilities, consumes a value-passed
//! `LayoutGraph` and returns a value-passed `LayoutResult`; optional post-pass
//! chains transform results; a driver validates input, negotiates capabilities,
//! runs the engine, validates finite output, and can emit verified
//! `layout.*` Drawing IR.  A contract suite exercises determinism, finiteness,
//! bad-input rejection and capability honesty for any engine implementation.

use crate::layout_bridge::{LayoutEngineOptions, LayoutGraph, LayoutResult};
use crate::model::Module;
use crate::verify::verify_at_boundary;
use std::collections::BTreeSet;
use std::fmt;

/// Compatibility alias matching layout-core's `EngineOptions` name.
pub type EngineOptions = LayoutEngineOptions;

/// Capability features (layout-core v1 feature set).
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
/// `Continuity` engines consume the previous revision's layout chunk and keep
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

/// Shared layout engine trait (single-shot, immutable capabilities).
pub trait LayoutEngine: Sync {
    fn id(&self) -> &'static str;
    fn version(&self) -> &'static str;
    fn capabilities(&self) -> Capabilities;
    fn layout(
        &self,
        graph: &LayoutGraph,
        options: &LayoutEngineOptions,
    ) -> Result<LayoutResult, LayoutError>;

    /// Native continuity hook (T-097).
    ///
    /// Engines whose own layout driver can consume a previous revision's
    /// geometry return their native result here; the shared continuity driver
    /// uses it instead of its generic surviving-geometry placement.  Returning
    /// `None` (the default) keeps the engine on the generic path, so a
    /// capability declaration never silently changes an engine that has not
    /// implemented this hook.
    fn layout_with_previous(
        &self,
        _graph: &LayoutGraph,
        _options: &LayoutEngineOptions,
        _previous: &LayoutResult,
    ) -> Option<Result<LayoutResult, LayoutError>> {
        None
    }

    /// Incremental policy declared for this engine in the algorithm registry.
    /// Unknown engine ids default to [`IncrementalPolicy::Fresh`] so shared
    /// code never guesses continuity support.
    fn incremental_policy(&self) -> IncrementalPolicy {
        IncrementalPolicy::for_algorithm(self.id()).unwrap_or_default()
    }
}

/// A post-pass transforms a layout result in place; any error short-circuits.
pub trait PostPass: Sync {
    fn name(&self) -> &'static str;
    fn apply(&self, result: &mut LayoutResult, graph: &LayoutGraph) -> Result<(), LayoutError>;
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

    pub fn run(&self, result: &mut LayoutResult, graph: &LayoutGraph) -> Result<(), LayoutError> {
        for pass in &self.passes {
            pass.apply(result, graph)?;
        }
        Ok(())
    }
}

/// Determine which layout-core v1 features a graph requires.
///
/// A node is a container when another node or cluster names it as parent.
/// Explicit cluster entries are handled by the bridge/v2 extension and are
/// not counted as v1 container-node features.
pub fn required_features(graph: &LayoutGraph) -> Vec<Feature> {
    let node_ids: BTreeSet<&str> = graph.nodes.iter().map(|n| n.id.as_str()).collect();
    let mut container_nodes: BTreeSet<&str> = BTreeSet::new();
    let mut parents: std::collections::BTreeMap<&str, &str> = std::collections::BTreeMap::new();
    for node in &graph.nodes {
        if let Some(parent) = node.parent.as_deref() {
            parents.insert(node.id.as_str(), parent);
            if node_ids.contains(parent) {
                container_nodes.insert(parent);
            }
        }
    }
    for cluster in &graph.clusters {
        if let Some(parent) = cluster.parent.as_deref()
            && node_ids.contains(parent)
        {
            container_nodes.insert(parent);
        }
    }
    let is_descendant = |desc: &str, anc: &str| -> bool {
        let mut current = desc;
        let mut steps = 0usize;
        while let Some(parent) = parents.get(current).copied() {
            if parent == anc {
                return true;
            }
            current = parent;
            steps += 1;
            if steps > parents.len() {
                break;
            }
        }
        false
    };
    let mut features = Vec::new();
    let mut self_loops = false;
    let mut container_edges = false;
    let mut edge_labels = false;
    for edge in &graph.edges {
        if edge.source == edge.target {
            if container_nodes.contains(edge.source.as_str()) {
                container_edges = true;
            } else {
                self_loops = true;
            }
        } else {
            let source_container = container_nodes.contains(edge.source.as_str());
            let target_container = container_nodes.contains(edge.target.as_str());
            if (source_container && is_descendant(&edge.target, &edge.source))
                || (target_container && is_descendant(&edge.source, &edge.target))
            {
                container_edges = true;
            }
        }
        if edge.label.is_some() {
            edge_labels = true;
        }
    }
    let container_dims = graph.nodes.iter().any(|node| {
        container_nodes.contains(node.id.as_str()) && (node.width > 0.0 || node.height > 0.0)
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

/// Check that the engine declares every feature required by the graph.
pub fn check_capabilities(
    engine: &dyn LayoutEngine,
    graph: &LayoutGraph,
) -> Result<(), LayoutError> {
    let capabilities = engine.capabilities();
    for feature in required_features(graph) {
        if !capabilities.supports(feature) {
            return Err(LayoutError::UnsupportedFeature {
                engine: engine.id(),
                feature,
            });
        }
    }
    Ok(())
}

/// Validate a layout input graph and options.
pub fn validate_input(
    graph: &LayoutGraph,
    options: &LayoutEngineOptions,
) -> Result<(), LayoutError> {
    graph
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
/// run the engine, validate finite output and apply the post-pass chain.
pub fn run_layout_pipeline(
    engine: &dyn LayoutEngine,
    graph: &LayoutGraph,
    options: &LayoutEngineOptions,
    post_passes: Option<&PostPassChain>,
) -> Result<LayoutResult, LayoutError> {
    validate_input(graph, options)?;
    check_capabilities(engine, graph)?;
    let mut result = engine.layout(graph, options)?;
    validate_result(engine.id(), &result)?;
    if let Some(chain) = post_passes {
        chain.run(&mut result, graph)?;
        validate_result(engine.id(), &result)?;
    }
    Ok(result)
}

/// Complete verified artifacts produced by the shared layout pipeline from a
/// frontend Drawing IR module.
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutPipelineOutput {
    pub graph: LayoutGraph,
    pub result: LayoutResult,
    pub layout_module: Module,
}

/// Run the shared layout pipeline on a verified diagram module and emit a
/// verified layout.* module.
pub fn layout_diagram_module(
    engine: &dyn LayoutEngine,
    diagram: &Module,
    options: &LayoutEngineOptions,
    post_passes: Option<&PostPassChain>,
) -> Result<LayoutPipelineOutput, LayoutError> {
    verify_at_boundary(diagram).map_err(|errors| {
        let details = errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ");
        LayoutError::InvalidInput(format!("invalid diagram module: {details}"))
    })?;
    let graph = LayoutGraph::from_diagram_module(diagram)
        .map_err(|err| LayoutError::InvalidInput(err.to_string()))?;
    let result = run_layout_pipeline(engine, &graph, options, post_passes)?;
    let layout_module = result
        .to_layout_module()
        .map_err(|err| LayoutError::Engine(err.to_string()))?;
    Ok(LayoutPipelineOutput {
        graph,
        result,
        layout_module,
    })
}

/// Contract-testing helpers (layout-core v1 port).
pub mod contract {
    use super::*;
    use crate::layout_bridge::{
        LayoutEdge, LayoutEdgeLabel, LayoutGraph, LayoutNode, LayoutResult,
    };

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

    /// Three-node, two-edge baseline graph.
    pub fn simple_graph() -> LayoutGraph {
        LayoutGraph {
            nodes: vec![
                LayoutNode {
                    id: "a".into(),
                    parent: None,
                    width: 100.0,
                    height: 50.0,
                    label: None,
                    ports: Vec::new(),
                },
                LayoutNode {
                    id: "b".into(),
                    parent: None,
                    width: 100.0,
                    height: 50.0,
                    label: None,
                    ports: Vec::new(),
                },
                LayoutNode {
                    id: "c".into(),
                    parent: None,
                    width: 100.0,
                    height: 50.0,
                    label: None,
                    ports: Vec::new(),
                },
            ],
            edges: vec![
                LayoutEdge {
                    id: "ab".into(),
                    source: "a".into(),
                    target: "b".into(),
                    name: None,
                    label: None,
                    source_port: None,
                    target_port: None,
                    routing_kind: None,
                },
                LayoutEdge {
                    id: "bc".into(),
                    source: "b".into(),
                    target: "c".into(),
                    name: None,
                    label: None,
                    source_port: None,
                    target_port: None,
                    routing_kind: None,
                },
            ],
            clusters: Vec::new(),
        }
    }

    /// Minimal graph requiring a given feature.
    pub fn feature_graph(feature: Feature) -> LayoutGraph {
        let mut graph = simple_graph();
        match feature {
            Feature::SelfLoops => graph.edges.push(LayoutEdge {
                id: "self".into(),
                source: "a".into(),
                target: "a".into(),
                name: None,
                label: None,
                source_port: None,
                target_port: None,
                routing_kind: None,
            }),
            Feature::ContainerEdges | Feature::ContainerDimensions => {
                graph.nodes[1].parent = Some("a".into());
            }
            Feature::EdgeLabels => {
                graph.edges[0].label = Some(LayoutEdgeLabel {
                    text: "t".into(),
                    width: 8.0,
                    height: 12.0,
                });
            }
        }
        graph
    }

    /// Malformed inputs (property 3).
    pub fn bad_inputs() -> Vec<(&'static str, LayoutGraph)> {
        let mut dup = simple_graph();
        dup.nodes[1].id = "a".into();
        let mut dangling = simple_graph();
        dangling.edges[0].target = "zz".into();
        vec![
            ("duplicate node id", dup),
            ("dangling edge endpoint", dangling),
        ]
    }

    fn layout_caught(
        engine: &dyn LayoutEngine,
        graph: &LayoutGraph,
    ) -> Result<Result<LayoutResult, LayoutError>, ContractFailure> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            engine.layout(graph, &EngineOptions::default())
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

    /// Run the full five-property contract suite against an engine.
    pub fn run_full_suite(engine: &dyn LayoutEngine) -> Result<(), ContractFailure> {
        // Property 5: trivial cases succeed finitely.
        for (name, graph) in [
            ("empty graph", LayoutGraph::default()),
            (
                "single node",
                LayoutGraph {
                    nodes: vec![LayoutNode {
                        id: "x".into(),
                        parent: None,
                        width: 10.0,
                        height: 10.0,
                        label: None,
                        ports: Vec::new(),
                    }],
                    edges: Vec::new(),
                    clusters: Vec::new(),
                },
            ),
        ] {
            let result = layout_caught(engine, &graph)?.map_err(|err| ContractFailure {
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
            let graph = simple_graph();
            let first = layout_caught(engine, &graph)?.map_err(|err| ContractFailure {
                check: "determinism",
                detail: format!("first run: {err}"),
            })?;
            let second = layout_caught(engine, &graph)?.map_err(|err| ContractFailure {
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
            let supported = engine.capabilities().supports(feature);
            let graph = feature_graph(feature);
            match layout_caught(engine, &graph)? {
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
        for (name, graph) in bad_inputs() {
            match layout_caught(engine, &graph)? {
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
            let graph = simple_graph();
            let result = layout_caught(engine, &graph)?.map_err(|err| ContractFailure {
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

/// Unified layout-algorithm contract over the SoA problem/state (T-051).
///
/// This is the target contract: an algorithm consumes `LayoutProblem`,
/// mutates typed `LayoutState` columns, and optionally receives the previous
/// revision's result for continuity.  `EngineAlgorithm` adapts the existing
/// value-passed [`LayoutEngine`] implementations, so engines can migrate one
/// at a time without changing their gates.
pub trait LayoutAlgorithm: Sync {
    fn id(&self) -> &'static str;
    fn version(&self) -> &'static str;
    fn capabilities(&self) -> Capabilities;
    fn incremental_policy(&self) -> IncrementalPolicy;

    fn layout(
        &self,
        problem: &crate::layout_problem::LayoutProblem,
        options: &LayoutEngineOptions,
        state: &mut crate::layout_problem::LayoutState,
        previous: Option<&LayoutResult>,
    ) -> Result<(), LayoutError>;
}

/// Transitional adapter: a value-passed [`LayoutEngine`] as a
/// [`LayoutAlgorithm`].  It rebuilds the bridge graph, runs the engine (using
/// its native continuity hook when a previous result is supplied), and loads
/// the result into the typed columns.
pub struct EngineAlgorithm<E: LayoutEngine> {
    engine: E,
}

impl<E: LayoutEngine> EngineAlgorithm<E> {
    pub fn new(engine: E) -> EngineAlgorithm<E> {
        EngineAlgorithm { engine }
    }

    pub fn inner(&self) -> &E {
        &self.engine
    }
}

impl<E: LayoutEngine> LayoutAlgorithm for EngineAlgorithm<E> {
    fn id(&self) -> &'static str {
        self.engine.id()
    }

    fn version(&self) -> &'static str {
        self.engine.version()
    }

    fn capabilities(&self) -> Capabilities {
        self.engine.capabilities()
    }

    fn incremental_policy(&self) -> IncrementalPolicy {
        self.engine.incremental_policy()
    }

    fn layout(
        &self,
        problem: &crate::layout_problem::LayoutProblem,
        options: &LayoutEngineOptions,
        state: &mut crate::layout_problem::LayoutState,
        previous: Option<&LayoutResult>,
    ) -> Result<(), LayoutError> {
        let graph = problem.to_graph();
        let result = match previous {
            Some(previous) => match self.engine.layout_with_previous(&graph, options, previous) {
                Some(result) => result?,
                None => self.engine.layout(&graph, options)?,
            },
            None => self.engine.layout(&graph, options)?,
        };
        *state = crate::layout_problem::LayoutState::from_result(problem, &result);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout_bridge::{PlacedEdge, PlacedNode, Point};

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
            _graph: &LayoutGraph,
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
    }

    impl LayoutEngine for MockEngine {
        fn id(&self) -> &'static str {
            "mock"
        }
        fn version(&self) -> &'static str {
            "0.1"
        }
        fn capabilities(&self) -> Capabilities {
            Capabilities::new(self.supported)
        }
        fn layout(
            &self,
            graph: &LayoutGraph,
            _options: &LayoutEngineOptions,
        ) -> Result<LayoutResult, LayoutError> {
            graph
                .validate()
                .map_err(|err| LayoutError::InvalidInput(err.to_string()))?;
            check_capabilities(self, graph)?;
            let mut nodes = Vec::new();
            for (idx, node) in graph.nodes.iter().enumerate() {
                nodes.push(PlacedNode {
                    id: node.id.clone(),
                    x: 50.0 + 120.0 * idx as f64,
                    y: 60.0,
                    width: node.width.max(10.0),
                    height: node.height.max(10.0),
                    xlabel_pos: None,
                    ports: Vec::new(),
                });
            }
            let edges = graph
                .edges
                .iter()
                .map(|edge| PlacedEdge {
                    id: edge.id.clone(),
                    points: vec![Point::new(0.0, 0.0), Point::new(10.0, 10.0)],
                    label_pos: edge.label.as_ref().map(|_| Point::new(5.0, 5.0)),
                    ..PlacedEdge::default()
                })
                .collect();
            let graph_size = Point::new(50.0 + 120.0 * graph.nodes.len().max(1) as f64, 120.0);
            Ok(LayoutResult {
                nodes,
                edges,
                clusters: Vec::new(),
                graph_size,
            })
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
        let graph = LayoutGraph::default();
        let mut result = LayoutResult::default();
        let err = chain.run(&mut result, &graph).unwrap_err();
        assert!(matches!(err, LayoutError::Engine(m) if m == "boom"));
        assert_eq!(N.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    #[test]
    fn pipeline_negotiates_capabilities_and_runs_post_passes() {
        let engine = MockEngine {
            supported: &[Feature::SelfLoops, Feature::EdgeLabels],
        };
        let graph = contract::feature_graph(Feature::EdgeLabels);
        let mut result = run_layout_pipeline(&engine, &graph, &EngineOptions::default(), None)
            .expect("supported feature graph");
        assert_eq!(result.edges[0].label_pos, Some(Point::new(5.0, 5.0)));

        let unsupported = contract::feature_graph(Feature::ContainerDimensions);
        let err = run_layout_pipeline(&engine, &unsupported, &EngineOptions::default(), None)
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
            Some(&chain),
        )
        .expect("post pass pipeline");
        assert_eq!(result.nodes[0].x, before + 1.0);
        assert_eq!(chain.pass_names(), vec!["shift"]);
    }

    #[test]
    fn pipeline_rejects_bad_input_before_engine() {
        let engine = MockEngine {
            supported: &[Feature::SelfLoops],
        };
        let (_, dup) = contract::bad_inputs().remove(0);
        let err = run_layout_pipeline(&engine, &dup, &EngineOptions::default(), None).unwrap_err();
        assert!(matches!(err, LayoutError::InvalidInput(_)));
    }

    #[test]
    fn mock_engine_passes_full_contract_suite() {
        let engine = MockEngine {
            supported: &Feature::ALL,
        };
        assert_eq!(contract::run_full_suite(&engine), Ok(()));
    }

    #[test]
    fn mock_engine_dishonest_capability_is_caught() {
        struct AlwaysOkEngine;
        impl LayoutEngine for AlwaysOkEngine {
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
                graph: &LayoutGraph,
                _options: &LayoutEngineOptions,
            ) -> Result<LayoutResult, LayoutError> {
                Ok(LayoutResult {
                    nodes: graph
                        .nodes
                        .iter()
                        .map(|n| PlacedNode {
                            id: n.id.clone(),
                            width: n.width,
                            height: n.height,
                            ..PlacedNode::default()
                        })
                        .collect(),
                    ..LayoutResult::default()
                })
            }
        }
        let err = contract::run_full_suite(&AlwaysOkEngine).unwrap_err();
        assert_eq!(err.check, "capability-honesty");
    }

    #[test]
    fn layout_diagram_module_emits_verified_layout_ir() {
        // A small frontend-style diagram module exercised through the shared
        // layout pipeline and bridge.
        let b = contract::simple_graph();
        let diagram = b.to_diagram_module().expect("diagram module");
        let engine = MockEngine {
            supported: &Feature::ALL,
        };
        let output = layout_diagram_module(&engine, &diagram, &EngineOptions::default(), None)
            .expect("layout pipeline");
        verify_at_boundary(&output.layout_module).expect("layout module verifies");
        assert_eq!(output.result.nodes.len(), 3);
        assert_eq!(output.graph.nodes.len(), 3);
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
