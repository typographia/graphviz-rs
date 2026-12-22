//! Graphviz layouts as the unified `drawing_ir::LayoutAlgorithm` contract
//! (T-051/T-052).
//!
//! `GraphvizAlgorithm` consumes the canonical SoA/CSR `LayoutProblem`, maps it
//! to the cgraph `Graph` consumed by the registered layout plugins, runs the
//! selected engine (profile resolution remains inside `gvc`), and publishes
//! geometry directly into `LayoutState` columns.  No intermediate
//! `LayoutGraph`/`LayoutResult` conversion is needed on the engine path.

use drawing_ir::layout_bridge::{EngineValue, LayoutEngineOptions};
use drawing_ir::layout_engine::{
    Capabilities, Feature, IncrementalPolicy, LayoutAlgorithm, LayoutError, negotiate_requirements,
    required_features,
};
use drawing_ir::layout_problem::{
    ConstraintValue, LayoutEndpoint, LayoutProblem, LayoutResult, LayoutSize, LayoutState, Point,
};

use crate::cgraph::model::{AttrCat, Edge as CEdge, Graph, GraphKind};
use crate::gvc::{self, Engine};
use std::collections::BTreeMap;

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
        problem: &LayoutProblem,
        options: &LayoutEngineOptions,
        previous: Option<&LayoutState>,
    ) -> (Graph, Vec<Option<usize>>) {
        let mut graph = Graph::new(GraphKind::Digraph, "layout", false);
        for name in [
            "label",
            "width",
            "height",
            "pos",
            "pin",
            "ports",
            "tailport",
            "headport",
            "constraint",
            "minlen",
            "weight",
            "rank",
            "splines",
            "overlap",
        ] {
            graph.declare_attr(&[], AttrCat::Node, name);
            graph.declare_attr(&[], AttrCat::Edge, name);
        }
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
            let raw = match value {
                EngineValue::Bool(b) => b.to_string(),
                EngineValue::Int(i) => i.to_string(),
                EngineValue::Float(f) => f.to_string(),
                EngineValue::Str(s) => s.clone(),
            };
            graph.set_local_graph_attr(&[], key, &raw, false);
        }

        let mut cluster_paths: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
        for (ci, cluster) in problem.clusters.iter().enumerate() {
            let parent_path = cluster
                .parent
                .and_then(|p| cluster_paths.get(&p))
                .cloned()
                .unwrap_or_default();
            let name = format!("cluster_{}", sanitize(&cluster.id));
            let idx = graph.append_subgraph(&parent_path, &name);
            let mut path = parent_path;
            path.push(idx);
            if let Some(label) = &cluster.label {
                graph.set_local_graph_attr(&path, "label", &label.text, false);
            }
            if self.is_tala_engine()
                && let Some(prev) = previous
                && prev.cluster_placed.get(ci).copied().unwrap_or(false)
            {
                let x = prev.cluster_x.get(ci).copied().unwrap_or(0.0);
                let y = prev.cluster_y.get(ci).copied().unwrap_or(0.0);
                let w = prev.cluster_width.get(ci).copied().unwrap_or(0.0);
                let h = prev.cluster_height.get(ci).copied().unwrap_or(0.0);
                graph.set_local_graph_attr(
                    &path,
                    "tala-prev-box",
                    &format!("{} {} {} {}", x, y, x + w, y + h),
                    false,
                );
            }
            cluster_paths.insert(ci as u32, path);
        }

        let mut node_ids: Vec<Option<usize>> = vec![None; problem.nodes.len()];
        for (ni, node) in problem.nodes.iter().enumerate() {
            let parent_path = node
                .parent
                .and_then(|p| cluster_paths.get(&p))
                .cloned()
                .unwrap_or_default();
            let idx = graph.add_node(&parent_path, &node.id);
            node_ids[ni] = Some(idx);
            let attrs = &mut graph.node_mut(idx).attrs;
            if let Some(label) = &node.label {
                attrs.set("label", &label.text);
            }
            if node.width > 0.0 {
                attrs.set("width", &format!("{}", node.width / 72.0));
            }
            if node.height > 0.0 {
                attrs.set("height", &format!("{}", node.height / 72.0));
            }
            let ports = problem.node_ports(ni);
            if !ports.is_empty() {
                let ports = ports
                    .iter()
                    .map(|p| p.name.as_str())
                    .collect::<Vec<_>>()
                    .join(",");
                attrs.set("ports", &ports);
            }
            if let Some(prev) = previous {
                let x = prev.node_x.get(ni).copied().unwrap_or(0.0);
                let y = prev.node_y.get(ni).copied().unwrap_or(0.0);
                attrs.set("pos", &pos_in_inches(x, y));
                if !self.is_tala_engine() {
                    attrs.set("pin", "true");
                }
            }
        }

        let mut edge_slots: Vec<Option<usize>> = vec![None; problem.edges.len()];
        for (ei, edge) in problem.edges.iter().enumerate() {
            let tail = match edge.source {
                LayoutEndpoint::Node(i) => node_ids.get(i as usize).copied().flatten(),
                LayoutEndpoint::Cluster(_) => None,
            };
            let head = match edge.target {
                LayoutEndpoint::Node(i) => node_ids.get(i as usize).copied().flatten(),
                LayoutEndpoint::Cluster(_) => None,
            };
            let (Some(tail), Some(head)) = (tail, head) else {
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
            for constraint in problem.edge_constraints(ei) {
                let value = match &constraint.value {
                    ConstraintValue::Str(v) => v.clone(),
                    ConstraintValue::Int(v) => v.to_string(),
                    ConstraintValue::Float(v) => v.to_string(),
                    ConstraintValue::Point(x, y) => format!("{x},{y}"),
                };
                attrs.set(&constraint.name, &value);
            }
            edge_slots[ei] = Some(graph.edges.len());
            graph.push_edge(CEdge {
                tail,
                head,
                key: edge.id.clone(),
                attrs,
            });
            if self.is_tala_engine()
                && let Some(prev) = previous
            {
                let points = prev.edge_point_slice(ei);
                if points.len() >= 2
                    && let Some(placed) = graph.edges.last_mut()
                {
                    let route = points
                        .iter()
                        .map(|point| format!("{},{}", point.x, point.y))
                        .collect::<Vec<_>>()
                        .join(" ");
                    placed.attrs.set("tala-prev-route", &route);
                }
            }
        }
        (graph, edge_slots)
    }

    fn collect_state(
        &self,
        cgraph: &Graph,
        problem: &LayoutProblem,
        edge_slots: &[Option<usize>],
    ) -> LayoutState {
        let mut state = LayoutState::for_problem(problem);
        let mut node_lookup: BTreeMap<String, usize> = BTreeMap::new();
        for (idx, (_, node)) in cgraph.iter_nodes().enumerate() {
            node_lookup.insert(node.name.clone(), idx);
        }
        for (ni, node) in problem.nodes.iter().enumerate() {
            let Some(&node_id) = node_lookup.get(&node.id) else {
                continue;
            };
            let (x, y, width, height) =
                finite_position_from_node(cgraph, node_id, node.width, node.height);
            state.node_x[ni] = x;
            state.node_y[ni] = y;
            state.node_width[ni] = width;
            state.node_height[ni] = height;
            state.node_xlabel_pos[ni] = cgraph
                .layout
                .node_xlabel_pos
                .get(node_id)
                .and_then(|slot| *slot)
                .map(|(px, py)| Point::new(px, py));
        }

        for (ei, _edge) in problem.edges.iter().enumerate() {
            let Some(Some(edge_idx)) = edge_slots.get(ei).copied() else {
                continue;
            };
            let spline = cgraph
                .layout
                .splines
                .get(edge_idx)
                .and_then(|slot| slot.as_ref());
            let points = spline.map(spline_points).unwrap_or_default();
            let start = state.points.len();
            state.points.extend(points);
            state.edge_points[ei] = drawing_ir::CsrRange::new(start, state.points.len() - start);
            state.edge_label_pos[ei] = cgraph
                .layout
                .edge_label_pos
                .get(edge_idx)
                .and_then(|slot| *slot)
                .map(|(x, y)| Point::new(x, y));
            state.edge_head_label_pos[ei] = cgraph
                .layout
                .head_label_pos
                .get(edge_idx)
                .and_then(|slot| *slot)
                .map(|(x, y)| Point::new(x, y));
            state.edge_tail_label_pos[ei] = cgraph
                .layout
                .tail_label_pos
                .get(edge_idx)
                .and_then(|slot| *slot)
                .map(|(x, y)| Point::new(x, y));
            state.edge_xlabel_pos[ei] = cgraph
                .layout
                .edge_xlabel_pos
                .get(edge_idx)
                .and_then(|slot| *slot)
                .map(|(x, y)| Point::new(x, y));
        }

        let mut cluster_geoms_by_path: BTreeMap<Vec<usize>, _> = BTreeMap::new();
        for (geom_idx, geom) in cgraph.layout.clusters.iter().enumerate() {
            if let Some(path) = cgraph.layout.cluster_paths.get(geom_idx) {
                cluster_geoms_by_path.insert(path.clone(), geom);
            }
        }
        let mut path_by_id: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (ci, cluster) in problem.clusters.iter().enumerate() {
            let parent_path = cluster
                .parent
                .and_then(|p| path_by_id.get(&p.to_string()))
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
            path_by_id.insert(ci.to_string(), path.clone());
            if let Some(geom) = cluster_geoms_by_path.get(&path) {
                let ((x0, y0), (x1, y1)) = geom.bb;
                state.cluster_x[ci] = x0;
                state.cluster_y[ci] = y0;
                state.cluster_width[ci] = (x1 - x0).abs();
                state.cluster_height[ci] = (y1 - y0).abs();
                state.cluster_placed[ci] = true;
                state.cluster_path[ci] = Some(
                    path.iter()
                        .map(usize::to_string)
                        .collect::<Vec<_>>()
                        .join("."),
                );
                state.cluster_label_pos[ci] = geom.label_pos.map(|(x, y)| Point::new(x, y));
                state.cluster_label_size[ci] = geom.label_dimen.map(|(w, h)| LayoutSize {
                    width: w,
                    height: h,
                });
            }
        }

        let bb = cgraph.layout.bb;
        let mut graph_size = Point::new((bb.1.0 - bb.0.0).abs(), (bb.1.1 - bb.0.1).abs());
        if !(graph_size.x.is_finite() && graph_size.y.is_finite()) {
            graph_size = Point::new(0.0, 0.0);
        }
        if graph_size.x == 0.0 && graph_size.y == 0.0 && !problem.nodes.is_empty() {
            let max_x = state
                .node_x
                .iter()
                .zip(&state.node_width)
                .map(|(x, w)| x + w / 2.0)
                .fold(0.0_f64, f64::max);
            let max_y = state
                .node_y
                .iter()
                .zip(&state.node_height)
                .map(|(y, h)| y + h / 2.0)
                .fold(0.0_f64, f64::max);
            graph_size = Point::new(max_x.max(0.0), max_y.max(0.0));
        }
        state.graph_width = graph_size.x;
        state.graph_height = graph_size.y;
        state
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
    requested_width: f64,
    requested_height: f64,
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
        attr_width.unwrap_or(requested_width),
        attr_height.unwrap_or(requested_height),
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
        let (mut cgraph, edge_slots) = self.to_cgraph(problem, options, previous_state.as_ref());
        gvc::layout(&mut cgraph, self.engine)
            .map_err(|err| LayoutError::Engine(format!("{err:?}")))?;
        *state = self.collect_state(&cgraph, problem, &edge_slots);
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
