//! Adapter exposing graphviz-rs layout engines through the shared
//! Drawing IR layout-engine contract.
//!
//! The adapter accepts a value-passed `LayoutGraph`, maps it to the cgraph
//! Graph consumed by the registered layout pipeline, runs the selected engine
//! (profile resolution remains inside `gvc`), and reads the resulting geometry
//! back into a `LayoutResult`.  It validates input before dispatch and rejects
//! layout-core features the Graphviz bridge does not negotiate (container
//! nodes in the v1 feature sense).

use drawing_ir::layout_engine::{IncrementalPolicy, required_features};
use drawing_ir::{
    Capabilities, Feature, LayoutBridgeError, LayoutCluster, LayoutEngine, LayoutEngineOptions,
    LayoutError, LayoutGraph, LayoutNode, LayoutResult, PlacedCluster, PlacedEdge, PlacedNode,
    Point,
};

use crate::cgraph::model::{AttrCat, Edge as CEdge, Graph, GraphKind};
use crate::gvc::{self, Engine};
use std::collections::BTreeMap;

/// Graphviz engine wrapped as a shared `drawing_ir::LayoutEngine`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CgraphLayoutEngine {
    engine: Engine,
    /// Opt-in gate for the force/layered continuity experiments (T-097).
    /// TALA's chunk-based continuity is always available because the engine
    /// declares it in `algorithms.td`; the force and layered families are not
    /// declared and only run their experiment when this flag is set.
    continuity_experiment: bool,
}

impl CgraphLayoutEngine {
    pub fn new(engine: Engine) -> Self {
        CgraphLayoutEngine {
            engine,
            continuity_experiment: false,
        }
    }

    /// Construct an engine with the opt-in force/layered continuity
    /// experiments enabled (T-097).  Never the default: the experiments may
    /// deviate from a fresh layout and are not declared in `algorithms.td`.
    pub fn with_continuity_experiment(engine: Engine) -> Self {
        CgraphLayoutEngine {
            engine,
            continuity_experiment: true,
        }
    }

    pub fn engine(&self) -> Engine {
        self.engine
    }

    fn is_tala_engine(self) -> bool {
        #[cfg(feature = "layout-tala")]
        {
            self.engine == Engine::Tala
        }
        #[cfg(not(feature = "layout-tala"))]
        {
            false
        }
    }

    fn to_cgraph(
        self,
        input: &LayoutGraph,
        options: &LayoutEngineOptions,
        previous: Option<&LayoutResult>,
    ) -> Graph {
        let mut graph = Graph::new(GraphKind::Digraph, "layout", false);
        for name in [
            "label", "width", "height", "pos", "pin", "ports", "tailport", "headport",
        ] {
            graph.declare_attr(&[], AttrCat::Node, name);
            graph.declare_attr(&[], AttrCat::Edge, name);
        }
        let previous_nodes: BTreeMap<&str, &PlacedNode> = previous
            .map(|prev| {
                prev.nodes
                    .iter()
                    .map(|node| (node.id.as_str(), node))
                    .collect()
            })
            .unwrap_or_default();
        let previous_edges: BTreeMap<&str, &PlacedEdge> = previous
            .map(|prev| {
                prev.edges
                    .iter()
                    .map(|edge| (edge.id.as_str(), edge))
                    .collect()
            })
            .unwrap_or_default();
        let previous_clusters: BTreeMap<&str, &PlacedCluster> = previous
            .map(|prev| {
                prev.clusters
                    .iter()
                    .map(|cluster| (cluster.id.as_str(), cluster))
                    .collect()
            })
            .unwrap_or_default();
        if previous.is_some() && self.is_tala_engine() {
            graph.set_local_graph_attr(&[], "tala-continuity", "true", false);
        }
        if previous.is_some() && !self.is_tala_engine() {
            // The force/layered experiments keep absolute previous
            // coordinates, so the scaffold must not translate the result to
            // the origin (TALA makes the same decision internally).
            graph.set_local_graph_attr(&[], "notranslate", "true", false);
        }
        graph.set_local_graph_attr(&[], "rankdir", options.rankdir.as_str(), false);
        let opt_value = |v: f64| format!("{}", v / 72.0);
        graph.set_local_graph_attr(&[], "nodesep", &opt_value(options.nodesep), false);
        graph.set_local_graph_attr(&[], "edgesep", &opt_value(options.edgesep), false);
        graph.set_local_graph_attr(&[], "ranksep", &opt_value(options.ranksep), false);
        for (key, value) in &options.engine_specific {
            use drawing_ir::layout_bridge::EngineValue;
            let raw = match value {
                EngineValue::Bool(b) => b.to_string(),
                EngineValue::Int(i) => i.to_string(),
                EngineValue::Float(f) => f.to_string(),
                EngineValue::Str(s) => s.clone(),
            };
            graph.set_local_graph_attr(&[], key, &raw, false);
        }

        let mut cluster_paths: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for cluster in &input.clusters {
            let parent_path = cluster
                .parent
                .as_deref()
                .and_then(|p| cluster_paths.get(p))
                .cloned()
                .unwrap_or_default();
            let name = format!("cluster_{}", sanitize(&cluster.id));
            let idx = graph.append_subgraph(&parent_path, &name);
            let mut path = parent_path;
            path.push(idx);
            if let Some(label) = &cluster.label {
                graph.set_local_graph_attr(&path, "label", label, false);
            }
            if self.is_tala_engine()
                && let Some(prev) = previous_clusters.get(cluster.id.as_str())
            {
                graph.set_local_graph_attr(
                    &path,
                    "tala-prev-box",
                    &format!(
                        "{} {} {} {}",
                        prev.x,
                        prev.y,
                        prev.x + prev.width,
                        prev.y + prev.height
                    ),
                    false,
                );
            }
            cluster_paths.insert(cluster.id.clone(), path);
        }

        let mut node_ids: BTreeMap<String, usize> = BTreeMap::new();
        for node in &input.nodes {
            let parent_path = node
                .parent
                .as_deref()
                .and_then(|p| cluster_paths.get(p))
                .cloned()
                .unwrap_or_default();
            let idx = graph.add_node(&parent_path, &node.id);
            node_ids.insert(node.id.clone(), idx);
            let attrs = &mut graph.node_mut(idx).attrs;
            if let Some(label) = &node.label {
                attrs.set("label", label);
            }
            if node.width > 0.0 {
                attrs.set("width", &format!("{}", node.width / 72.0));
            }
            if node.height > 0.0 {
                attrs.set("height", &format!("{}", node.height / 72.0));
            }
            if !node.ports.is_empty() {
                let ports = node
                    .ports
                    .iter()
                    .map(|p| p.name.as_str())
                    .collect::<Vec<_>>()
                    .join(",");
                attrs.set("ports", &ports);
            }
            if let Some(prev) = previous_nodes.get(node.id.as_str()) {
                // TALA reads previous node centres from `pos`; the force
                // experiment additionally pins every surviving node.
                attrs.set("pos", &pos_in_inches(prev.x, prev.y));
                if !self.is_tala_engine() {
                    attrs.set("pin", "true");
                }
            }
        }

        for edge in &input.edges {
            let (Some(&tail), Some(&head)) =
                (node_ids.get(&edge.source), node_ids.get(&edge.target))
            else {
                continue;
            };
            let mut attrs = crate::cgraph::model::AttrList::default();
            if let Some(label) = &edge.label {
                attrs.set("label", &label.text);
            }
            if let Some(port) = &edge.source_port {
                attrs.set("tailport", port);
            }
            if let Some(port) = &edge.target_port {
                attrs.set("headport", port);
            }
            graph.push_edge(CEdge {
                tail,
                head,
                key: edge.id.clone(),
                attrs,
            });
            if self.is_tala_engine()
                && let Some(prev) = previous_edges.get(edge.id.as_str())
                && prev.points.len() >= 2
                && let Some(placed) = graph.edges.last_mut()
            {
                let route = prev
                    .points
                    .iter()
                    .map(|point| format!("{},{}", point.x, point.y))
                    .collect::<Vec<_>>()
                    .join(" ");
                placed.attrs.set("tala-prev-route", &route);
            }
        }
        graph
    }

    fn run(
        self,
        graph: &LayoutGraph,
        options: &LayoutEngineOptions,
        previous: Option<&LayoutResult>,
    ) -> Result<LayoutResult, LayoutError> {
        drawing_ir::validate_input(graph, options)?;
        let caps = self.capabilities();
        for feature in required_features(graph) {
            if !caps.supports(feature) {
                return Err(LayoutError::UnsupportedFeature {
                    engine: self.id(),
                    feature,
                });
            }
        }

        let mut cgraph = self.to_cgraph(graph, options, previous);
        gvc::layout(&mut cgraph, self.engine)
            .map_err(|err| LayoutError::Engine(format!("{err:?}")))?;
        Ok(self.collect_result(&cgraph, graph))
    }

    fn collect_result(&self, cgraph: &Graph, graph: &LayoutGraph) -> LayoutResult {
        let mut nodes = Vec::with_capacity(graph.nodes.len());
        let mut node_lookup: BTreeMap<String, usize> = BTreeMap::new();
        for (idx, (_, node)) in cgraph.iter_nodes().enumerate() {
            node_lookup.insert(node.name.clone(), idx);
        }
        for node in &graph.nodes {
            let Some(&node_id) = node_lookup.get(&node.id) else {
                continue;
            };
            let (x, y, width, height) = finite_position_from_node(cgraph, node_id, node);
            nodes.push(PlacedNode {
                id: node.id.clone(),
                x,
                y,
                width,
                height,
                xlabel_pos: cgraph
                    .layout
                    .node_xlabel_pos
                    .get(node_id)
                    .and_then(|slot| *slot)
                    .map(|(px, py)| Point::new(px, py)),
                ports: node.ports.clone(),
            });
        }

        let mut edges = Vec::with_capacity(graph.edges.len());
        for (edge_idx, edge) in graph.edges.iter().enumerate() {
            if edge_idx >= cgraph.edges.len() {
                break;
            }
            let spline = cgraph
                .layout
                .splines
                .get(edge_idx)
                .and_then(|slot| slot.as_ref());
            let points = spline.map(spline_points).unwrap_or_default();
            let label_pos = cgraph
                .layout
                .edge_label_pos
                .get(edge_idx)
                .and_then(|slot| *slot)
                .map(|(x, y)| Point::new(x, y));
            let head_label_pos = cgraph
                .layout
                .head_label_pos
                .get(edge_idx)
                .and_then(|slot| *slot)
                .map(|(x, y)| Point::new(x, y));
            let tail_label_pos = cgraph
                .layout
                .tail_label_pos
                .get(edge_idx)
                .and_then(|slot| *slot)
                .map(|(x, y)| Point::new(x, y));
            let xlabel_pos = cgraph
                .layout
                .edge_xlabel_pos
                .get(edge_idx)
                .and_then(|slot| *slot)
                .map(|(x, y)| Point::new(x, y));
            edges.push(PlacedEdge {
                id: edge.id.clone(),
                points,
                label_pos,
                head_label_pos,
                tail_label_pos,
                xlabel_pos,
                routing_kind: edge.routing_kind,
                source_port: edge.source_port.clone(),
                target_port: edge.target_port.clone(),
            });
        }

        let mut cluster_geoms_by_path: BTreeMap<Vec<usize>, _> = BTreeMap::new();
        for (geom_idx, geom) in cgraph.layout.clusters.iter().enumerate() {
            if let Some(path) = cgraph.layout.cluster_paths.get(geom_idx) {
                cluster_geoms_by_path.insert(path.clone(), geom);
            }
        }
        let mut clusters = Vec::with_capacity(graph.clusters.len());
        let mut path_by_id: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for cluster in &graph.clusters {
            let parent_path = cluster
                .parent
                .as_deref()
                .and_then(|p| path_by_id.get(p))
                .cloned()
                .unwrap_or_default();
            let name = format!("cluster_{}", sanitize(&cluster.id));
            let mut path = parent_path;
            if let Some(sub) = cgraph
                .subgraph(&path)
                .subgraphs
                .iter()
                .position(|s| s.name == name)
            {
                path.push(sub);
            }
            path_by_id.insert(cluster.id.clone(), path.clone());
            if let Some(geom) = cluster_geoms_by_path.get(&path) {
                let mut placed = bbox_cluster(cluster, geom);
                placed.path = Some(
                    path.iter()
                        .map(usize::to_string)
                        .collect::<Vec<_>>()
                        .join("."),
                );
                clusters.push(placed);
            }
        }

        let bb = cgraph.layout.bb;
        let mut graph_size = Point::new((bb.1.0 - bb.0.0).abs(), (bb.1.1 - bb.0.1).abs());
        if !(graph_size.x.is_finite() && graph_size.y.is_finite()) {
            graph_size = Point::new(0.0, 0.0);
        }
        if graph_size.x == 0.0 && graph_size.y == 0.0 && !nodes.is_empty() {
            let max_x = nodes
                .iter()
                .map(|n| n.x + n.width / 2.0)
                .fold(0.0_f64, f64::max);
            let max_y = nodes
                .iter()
                .map(|n| n.y + n.height / 2.0)
                .fold(0.0_f64, f64::max);
            graph_size = Point::new(max_x.max(0.0), max_y.max(0.0));
        }

        LayoutResult {
            nodes,
            edges,
            clusters,
            graph_size,
        }
    }
}

fn pos_in_inches(x: f64, y: f64) -> String {
    format!("{},{}", x / 72.0, y / 72.0)
}

fn sanitize(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        out.push_str("cluster");
    }
    out
}

fn finite_position_from_node(
    graph: &Graph,
    node_id: usize,
    requested: &LayoutNode,
) -> (f64, f64, f64, f64) {
    let geom = graph.layout.node_geom.get(node_id).and_then(|slot| *slot);
    if let Some(geom) = geom {
        let ((x0, y0), (x1, y1)) = geom.bb;
        let width = (x1 - x0).abs();
        let height = (y1 - y0).abs();
        if width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0 {
            return ((x0 + x1) / 2.0, (y0 + y1) / 2.0, width, height);
        }
    }
    let pos = graph
        .layout
        .pos
        .get(node_id)
        .and_then(|slot| *slot)
        .or_else(|| {
            graph
                .layout
                .pos_attr
                .get(node_id)
                .and_then(|slot| *slot)
                .map(|p| (p[0], p[1]))
        });
    let (x, y) = pos.unwrap_or((0.0, 0.0));
    let attr_width = graph
        .node(node_id)
        .attrs
        .get("width")
        .and_then(|v| v.trim().parse::<f64>().ok())
        .map(|v| v * 72.0)
        .filter(|v| v.is_finite() && *v > 0.0);
    let attr_height = graph
        .node(node_id)
        .attrs
        .get("height")
        .and_then(|v| v.trim().parse::<f64>().ok())
        .map(|v| v * 72.0)
        .filter(|v| v.is_finite() && *v > 0.0);
    (
        x,
        y,
        attr_width.unwrap_or(requested.width),
        attr_height.unwrap_or(requested.height),
    )
}

fn spline_points(spline: &crate::cgraph::model::Spline) -> Vec<Point> {
    let mut points = Vec::new();
    for bezier in &spline.list {
        if bezier.list.is_empty() {
            points.push(Point::new(bezier.sp.0, bezier.sp.1));
            points.push(Point::new(bezier.ep.0, bezier.ep.1));
        } else {
            for (x, y) in &bezier.list {
                points.push(Point::new(*x, *y));
            }
        }
    }
    if points.is_empty() && spline.list.is_empty() {
        let ((x0, y0), (x1, y1)) = spline.bb;
        points.push(Point::new(x0, y0));
        points.push(Point::new(x1, y1));
    }
    points
}

fn bbox_cluster(
    cluster: &LayoutCluster,
    geom: &crate::cgraph::model::ClusterGeom,
) -> PlacedCluster {
    let ((x0, y0), (x1, y1)) = geom.bb;
    PlacedCluster {
        id: cluster.id.clone(),
        path: None,
        x: x0,
        y: y0,
        width: (x1 - x0).abs(),
        height: (y1 - y0).abs(),
        label_pos: geom.label_pos.map(|(x, y)| Point::new(x, y)),
        label_size: geom
            .label_dimen
            .map(|(w, h)| drawing_ir::layout_bridge::LayoutSize {
                width: w,
                height: h,
            }),
    }
}

impl LayoutEngine for CgraphLayoutEngine {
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

    fn capabilities(&self) -> Capabilities {
        // Graphviz cgraph handles self-loops and edge labels; v1 node-container
        // semantics (a node acting as cluster) are not negotiated here.
        Capabilities::new(&[Feature::SelfLoops, Feature::EdgeLabels])
    }

    fn layout(
        &self,
        graph: &LayoutGraph,
        options: &LayoutEngineOptions,
    ) -> Result<LayoutResult, LayoutError> {
        self.run(graph, options, None)
    }

    fn layout_with_previous(
        &self,
        graph: &LayoutGraph,
        options: &LayoutEngineOptions,
        previous: &LayoutResult,
    ) -> Option<Result<LayoutResult, LayoutError>> {
        let supported = match self.engine {
            #[cfg(feature = "layout-tala")]
            Engine::Tala => true,
            // Force-directed family experiment: previous coordinates as seed
            // plus pinned survivors.  Off by default and not declared in
            // `algorithms.td` until it is proven byte-deterministic here.
            #[cfg(feature = "layout-force")]
            Engine::ForceAtlas2 | Engine::LinLog => self.continuity_experiment,
            Engine::Neato | Engine::Fdp | Engine::Sfdp => self.continuity_experiment,
            // Layered-family experiment: seed previous coordinates and pin
            // survivors.  This alone does not freeze ranks or in-layer order,
            // so it is opt-in and documented as a downgrade to delta+tween.
            Engine::Dot => self.continuity_experiment,
            _ => false,
        };
        supported.then(|| self.run(graph, options, Some(previous)))
    }

    fn incremental_policy(&self) -> IncrementalPolicy {
        // The registry names are the engine names (`tala`, `neato`, ...), not
        // the stable shared ids (`graphviz.tala`), so resolve continuity from
        // the wrapped plugin.
        IncrementalPolicy::for_algorithm(self.engine.name()).unwrap_or_default()
    }
}

/// Bridge conversion errors are re-exported for consumers handling the shared
/// pipeline directly.
pub type AdapterBridgeError = LayoutBridgeError;

#[cfg(all(test, feature = "layout-dot"))]
mod tests {
    use super::*;
    use drawing_ir::layout_engine::{
        contract::{run_full_suite, simple_graph},
        layout_diagram_module, run_layout_pipeline,
    };

    #[test]
    fn dot_engine_passes_shared_contract_suite() {
        let engine = CgraphLayoutEngine::new(Engine::Dot);
        assert_eq!(run_full_suite(&engine), Ok(()));
    }

    #[test]
    fn dot_engine_produces_deterministic_finite_layout() {
        let engine = CgraphLayoutEngine::new(Engine::Dot);
        let graph = simple_graph();
        let first = run_layout_pipeline(&engine, &graph, &LayoutEngineOptions::default(), None)
            .expect("first layout");
        let second = run_layout_pipeline(&engine, &graph, &LayoutEngineOptions::default(), None)
            .expect("second layout");
        assert_eq!(first, second);
        assert_eq!(first.nodes.len(), 3);
        assert_eq!(first.edges.len(), 2);
        assert!(first.graph_size.x.is_finite() && first.graph_size.y.is_finite());
    }

    #[test]
    fn shared_layout_pipeline_emits_layout_ir_for_diagram_module() {
        let engine = CgraphLayoutEngine::new(Engine::Dot);
        let diagram = simple_graph().to_diagram_module().expect("diagram module");
        let output =
            layout_diagram_module(&engine, &diagram, &LayoutEngineOptions::default(), None)
                .expect("shared layout pipeline");
        drawing_ir::verify_module(&output.layout_module).expect("verified layout IR");
        assert_eq!(output.result.nodes.len(), 3);
        assert!(output.graph.nodes.iter().any(|n| n.id == "a"));
    }
}
