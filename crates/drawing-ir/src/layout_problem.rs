//! Canonical layout problem / state / result representation (T-050).
//!
//! Layout consumes one compact SoA/CSR [`LayoutProblem`] (nodes, edges,
//! cluster tree, ports, labels and constraints), engines mutate typed
//! [`LayoutState`] columns, and [`LayoutResult`] is the validated boundary
//! value published to Drawing IR `layout.*` operations and the incremental
//! chunk layer.  Drawing IR diagram modules convert directly into the problem
//! (no intermediate graph structs); layout modules convert directly from the
//! result.

use crate::layout_bridge::LayoutBridgeError;
use crate::layout_chunk::{LayoutChunk, LayoutChunkError};
use std::collections::{BTreeMap, BTreeSet};

/// One range in a CSR column (`start..start+count`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CsrRange {
    pub start: u32,
    pub count: u32,
}

impl CsrRange {
    pub const EMPTY: CsrRange = CsrRange { start: 0, count: 0 };

    pub fn new(start: usize, count: usize) -> CsrRange {
        CsrRange {
            start: start as u32,
            count: count as u32,
        }
    }

    pub fn is_empty(self) -> bool {
        self.count == 0
    }

    pub fn indices(self) -> std::ops::Range<usize> {
        self.start as usize..(self.start + self.count) as usize
    }
}

/// 2D point in logical points.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub fn new(x: f64, y: f64) -> Self {
        Point { x, y }
    }

    pub fn is_finite(&self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

/// Size in logical points.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct LayoutSize {
    pub width: f64,
    pub height: f64,
}

/// Port declaration on a node (Graphviz/IR v2 additive).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LayoutPort {
    pub name: String,
    pub compass: Option<String>,
}

/// A text label with its measured size in logical points.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayoutLabel {
    pub text: String,
    pub width: f64,
    pub height: f64,
}

impl LayoutLabel {
    pub fn text(text: impl Into<String>) -> LayoutLabel {
        LayoutLabel {
            text: text.into(),
            width: 0.0,
            height: 0.0,
        }
    }
}

impl From<&str> for LayoutLabel {
    fn from(text: &str) -> LayoutLabel {
        LayoutLabel::text(text)
    }
}

impl From<String> for LayoutLabel {
    fn from(text: String) -> LayoutLabel {
        LayoutLabel::text(text)
    }
}

/// Backwards-compatible name for edge labels (same typed label record).
pub type LayoutEdgeLabel = LayoutLabel;

/// Edge routing vocabulary (matches Drawing IR `spline_kind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplineKind {
    Line,
    Polyline,
    Curved,
    Ortho,
    Spline,
}

impl SplineKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SplineKind::Line => "line",
            SplineKind::Polyline => "polyline",
            SplineKind::Curved => "curved",
            SplineKind::Ortho => "ortho",
            SplineKind::Spline => "spline",
        }
    }

    pub fn parse(s: &str) -> Option<SplineKind> {
        match s.trim() {
            "line" => Some(SplineKind::Line),
            "polyline" => Some(SplineKind::Polyline),
            "curved" => Some(SplineKind::Curved),
            "ortho" => Some(SplineKind::Ortho),
            "spline" => Some(SplineKind::Spline),
            _ => None,
        }
    }
}

/// Indexed edge endpoint: nodes and clusters share separate index spaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutEndpoint {
    Node(u32),
    Cluster(u32),
}

impl Default for LayoutEndpoint {
    fn default() -> Self {
        LayoutEndpoint::Node(0)
    }
}

/// One problem node (id, container parent links, demand size, label, ports).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProblemNode {
    pub id: String,
    /// Owning cluster index.
    pub parent: Option<u32>,
    /// Container node parent index (container-node semantics).
    pub parent_node: Option<u32>,
    pub width: f64,
    pub height: f64,
    pub label: Option<LayoutLabel>,
    /// CSR range into [`LayoutProblem::ports`].
    pub ports: CsrRange,
}

/// One problem edge.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProblemEdge {
    pub id: String,
    pub source: LayoutEndpoint,
    pub target: LayoutEndpoint,
    pub name: Option<String>,
    pub label: Option<LayoutLabel>,
    pub source_port: Option<String>,
    pub target_port: Option<String>,
    pub routing_kind: Option<SplineKind>,
}

/// One cluster in the cluster tree (`parent` is the enclosing cluster index).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProblemCluster {
    /// Cluster-level graph attributes forwarded to the layout engine
    /// (for example grid track/gap options on a nested panel).
    pub attrs: BTreeMap<String, String>,
    pub id: String,
    pub parent: Option<u32>,
    pub label: Option<LayoutLabel>,
}

/// Target of a typed layout constraint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConstraintTarget {
    Node(u32),
    Edge(u32),
    Cluster(u32),
}

/// Typed constraint value.
#[derive(Clone, Debug, PartialEq)]
pub enum ConstraintValue {
    Str(String),
    Int(i64),
    Float(f64),
    Point(f64, f64),
}

/// One layout constraint attached to a node, edge or cluster.
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutConstraint {
    pub target: ConstraintTarget,
    pub name: String,
    pub value: ConstraintValue,
}

/// Compact layout input: nodes/edges/clusters/ports/constraints in SoA/CSR
/// order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayoutProblem {
    pub nodes: Vec<ProblemNode>,
    pub edges: Vec<ProblemEdge>,
    pub clusters: Vec<ProblemCluster>,
    /// Flattened ports referenced by `ProblemNode::ports`.
    pub ports: Vec<LayoutPort>,
    /// Typed constraints from `diagram.edge.constraints` and node hints.
    pub constraints: Vec<LayoutConstraint>,
    /// Child clusters per cluster (CSR into `cluster_child_order`).
    pub cluster_children: Vec<CsrRange>,
    pub cluster_child_order: Vec<u32>,
}

impl LayoutProblem {
    /// Rebuild derived cluster-tree CSR columns from `ProblemCluster::parent`.
    pub fn rebuild_indexes(&mut self) {
        let mut children: Vec<Vec<u32>> = vec![Vec::new(); self.clusters.len()];
        for (i, cluster) in self.clusters.iter().enumerate() {
            if let Some(parent) = cluster.parent
                && let Some(slot) = children.get_mut(parent as usize)
            {
                slot.push(i as u32);
            }
        }
        let mut order = Vec::with_capacity(self.clusters.len());
        let mut ranges = Vec::with_capacity(self.clusters.len());
        for mut list in children {
            list.sort_unstable();
            let start = order.len();
            order.extend(list);
            ranges.push(CsrRange::new(start, order.len() - start));
        }
        self.cluster_children = ranges;
        self.cluster_child_order = order;
    }

    pub fn node_by_id(&self, id: &str) -> Option<usize> {
        self.nodes.iter().position(|node| node.id == id)
    }

    pub fn node_index(&self, id: &str) -> Option<u32> {
        self.node_by_id(id).map(|i| i as u32)
    }

    pub fn edge_by_id(&self, id: &str) -> Option<usize> {
        self.edges.iter().position(|edge| edge.id == id)
    }

    pub fn cluster_by_id(&self, id: &str) -> Option<usize> {
        self.clusters.iter().position(|cluster| cluster.id == id)
    }

    pub fn cluster_index(&self, id: &str) -> Option<u32> {
        self.cluster_by_id(id).map(|i| i as u32)
    }

    pub fn node_ports(&self, node: usize) -> &[LayoutPort] {
        let Some(node) = self.nodes.get(node) else {
            return &[];
        };
        let range = node.ports.indices();
        self.ports.get(range).unwrap_or(&[])
    }

    pub fn cluster_children_of(&self, cluster: usize) -> Vec<u32> {
        if let Some(range) = self.cluster_children.get(cluster) {
            return self
                .cluster_child_order
                .get(range.indices())
                .map(|slice| slice.to_vec())
                .unwrap_or_default();
        }
        self.clusters
            .iter()
            .enumerate()
            .filter_map(|(i, child)| (child.parent == Some(cluster as u32)).then_some(i as u32))
            .collect()
    }

    pub fn cluster_ancestors(&self, mut cluster: u32) -> Vec<u32> {
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        while seen.insert(cluster) {
            let Some(parent) = self.clusters.get(cluster as usize).and_then(|c| c.parent) else {
                break;
            };
            out.push(parent);
            cluster = parent;
        }
        out
    }

    pub fn edge_constraints(&self, edge: usize) -> impl Iterator<Item = &LayoutConstraint> {
        let target = ConstraintTarget::Edge(edge as u32);
        self.constraints.iter().filter(move |c| c.target == target)
    }

    /// Check only finite geometry (sizes and label dimensions).
    pub fn validate_finite(&self) -> Result<(), LayoutBridgeError> {
        for node in &self.nodes {
            if !node.width.is_finite() || !node.height.is_finite() {
                return Err(LayoutBridgeError::NonFinite {
                    context: format!("node '{}' size", node.id),
                });
            }
            if let Some(label) = &node.label
                && (!label.width.is_finite() || !label.height.is_finite())
            {
                return Err(LayoutBridgeError::NonFinite {
                    context: format!("node '{}' label size", node.id),
                });
            }
        }
        for (i, node) in self.nodes.iter().enumerate() {
            for port in self.node_ports(i) {
                if port.name.is_empty() {
                    return Err(LayoutBridgeError::InvalidGraph {
                        message: format!("node '{}' has a port with an empty name", node.id),
                    });
                }
            }
        }
        for edge in &self.edges {
            if let Some(label) = &edge.label
                && (!label.width.is_finite() || !label.height.is_finite())
            {
                return Err(LayoutBridgeError::NonFinite {
                    context: format!("edge '{}' label size", edge.id),
                });
            }
        }
        for constraint in &self.constraints {
            if let ConstraintValue::Float(v) = &constraint.value
                && !v.is_finite()
            {
                return Err(LayoutBridgeError::NonFinite {
                    context: format!("constraint '{}'", constraint.name),
                });
            }
            if let ConstraintValue::Point(x, y) = &constraint.value
                && (!x.is_finite() || !y.is_finite())
            {
                return Err(LayoutBridgeError::NonFinite {
                    context: format!("constraint '{}'", constraint.name),
                });
            }
        }
        Ok(())
    }

    /// Check finite values, unique ids, valid endpoints and parent references.
    pub fn validate(&self) -> Result<(), LayoutBridgeError> {
        self.validate_finite()?;
        let mut node_ids = BTreeSet::new();
        for node in &self.nodes {
            if !node_ids.insert(node.id.as_str()) {
                return Err(LayoutBridgeError::DuplicateNode {
                    id: node.id.clone(),
                });
            }
            if let Some(parent) = node.parent
                && parent as usize >= self.clusters.len()
            {
                return Err(LayoutBridgeError::DanglingParent {
                    node: node.id.clone(),
                    parent: format!("cluster#{parent}"),
                });
            }
            if let Some(parent) = node.parent_node
                && parent as usize >= self.nodes.len()
            {
                return Err(LayoutBridgeError::DanglingParent {
                    node: node.id.clone(),
                    parent: format!("node#{parent}"),
                });
            }
            let range = node.ports.indices();
            if range.end > self.ports.len() {
                return Err(LayoutBridgeError::InvalidGraph {
                    message: format!("node '{}' port range out of bounds", node.id),
                });
            }
        }
        let mut cluster_ids = BTreeSet::new();
        for cluster in &self.clusters {
            if !cluster_ids.insert(cluster.id.as_str()) {
                return Err(LayoutBridgeError::DuplicateCluster {
                    id: cluster.id.clone(),
                });
            }
            if let Some(parent) = cluster.parent {
                if parent as usize >= self.clusters.len() {
                    return Err(LayoutBridgeError::DanglingParent {
                        node: cluster.id.clone(),
                        parent: format!("cluster#{parent}"),
                    });
                }
                if parent as usize == self.cluster_by_id(&cluster.id).unwrap_or(usize::MAX) {
                    return Err(LayoutBridgeError::InvalidGraph {
                        message: format!("cluster '{}' is its own parent", cluster.id),
                    });
                }
            }
        }
        for (i, cluster) in self.clusters.iter().enumerate() {
            let mut seen = BTreeSet::new();
            seen.insert(i as u32);
            let mut current = cluster.parent;
            while let Some(parent) = current {
                if !seen.insert(parent) {
                    return Err(LayoutBridgeError::InvalidGraph {
                        message: format!("cluster '{}' parent cycle", cluster.id),
                    });
                }
                current = self.clusters.get(parent as usize).and_then(|c| c.parent);
            }
        }
        let mut edge_ids = BTreeSet::new();
        for edge in &self.edges {
            if !edge_ids.insert(edge.id.as_str()) {
                return Err(LayoutBridgeError::DuplicateEdge {
                    id: edge.id.clone(),
                });
            }
            for endpoint in [edge.source, edge.target] {
                let valid = match endpoint {
                    LayoutEndpoint::Node(i) => (i as usize) < self.nodes.len(),
                    LayoutEndpoint::Cluster(i) => (i as usize) < self.clusters.len(),
                };
                if !valid {
                    return Err(LayoutBridgeError::DanglingEndpoint {
                        edge: edge.id.clone(),
                        endpoint: format!("{endpoint:?}"),
                    });
                }
            }
        }
        for constraint in &self.constraints {
            let valid = match constraint.target {
                ConstraintTarget::Node(i) => (i as usize) < self.nodes.len(),
                ConstraintTarget::Edge(i) => (i as usize) < self.edges.len(),
                ConstraintTarget::Cluster(i) => (i as usize) < self.clusters.len(),
            };
            if !valid {
                return Err(LayoutBridgeError::InvalidGraph {
                    message: format!(
                        "constraint '{}' references an unknown target",
                        constraint.name
                    ),
                });
            }
        }
        Ok(())
    }

    /// Capabilities the problem representation can supply to an algorithm.
    ///
    /// Structural columns (clusters, ports, edge labels, rank constraints) are
    /// always representable; `tree_input` is only available when the graph is
    /// a forest.
    pub fn supports_capability(&self, capability: &str) -> bool {
        match capability {
            "clusters" | "ports" | "edge_labels" | "rank_constraints" => true,
            "tree_input" => self.is_tree_forest(),
            _ => false,
        }
    }

    /// True when every connected component of the node/edge graph is a tree
    /// (no cycles, no self-loops, no parallel edges).
    pub fn is_tree_forest(&self) -> bool {
        let n = self.nodes.len();
        let mut parent: Vec<usize> = (0..n).collect();
        fn find(parent: &mut [usize], mut x: usize) -> usize {
            while parent[x] != x {
                parent[x] = parent[parent[x]];
                x = parent[x];
            }
            x
        }
        let mut seen_edges = BTreeSet::new();
        for edge in &self.edges {
            let (LayoutEndpoint::Node(u), LayoutEndpoint::Node(v)) = (edge.source, edge.target)
            else {
                continue;
            };
            let (u, v) = (u as usize, v as usize);
            if u >= n || v >= n || u == v {
                return false;
            }
            let pair = if u < v { (u, v) } else { (v, u) };
            if !seen_edges.insert(pair) {
                return false;
            }
            let ru = find(&mut parent, u);
            let rv = find(&mut parent, v);
            if ru == rv {
                return false;
            }
            parent[rv] = ru;
        }
        true
    }
}

/// Typed working columns mutated by layout phases.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayoutState {
    /// Node center coordinates and placed sizes, index-aligned with problem nodes.
    pub node_x: Vec<f64>,
    pub node_y: Vec<f64>,
    pub node_width: Vec<f64>,
    pub node_height: Vec<f64>,
    pub node_xlabel_pos: Vec<Option<Point>>,
    /// Edge polyline points in CSR form (`edge_points[i]` indexes `points`).
    pub edge_points: Vec<CsrRange>,
    pub points: Vec<Point>,
    pub edge_label_pos: Vec<Option<Point>>,
    pub edge_head_label_pos: Vec<Option<Point>>,
    pub edge_tail_label_pos: Vec<Option<Point>>,
    pub edge_xlabel_pos: Vec<Option<Point>>,
    /// Cluster boxes (top-left origin), tree paths and label geometry.
    pub cluster_x: Vec<f64>,
    pub cluster_y: Vec<f64>,
    pub cluster_width: Vec<f64>,
    pub cluster_height: Vec<f64>,
    pub cluster_placed: Vec<bool>,
    pub cluster_path: Vec<Option<String>>,
    pub cluster_label_pos: Vec<Option<Point>>,
    pub cluster_label_size: Vec<Option<LayoutSize>>,
    pub graph_width: f64,
    pub graph_height: f64,
    /// Free-form layout-pass scratch (deterministic, hashed by layout scopes).
    pub scratch: BTreeMap<String, i64>,
}

impl LayoutState {
    pub fn for_problem(problem: &LayoutProblem) -> LayoutState {
        let nodes = problem.nodes.len();
        let edges = problem.edges.len();
        let clusters = problem.clusters.len();
        LayoutState {
            node_x: vec![0.0; nodes],
            node_y: vec![0.0; nodes],
            node_width: problem.nodes.iter().map(|node| node.width).collect(),
            node_height: problem.nodes.iter().map(|node| node.height).collect(),
            node_xlabel_pos: vec![None; nodes],
            edge_points: vec![CsrRange::EMPTY; edges],
            points: Vec::new(),
            edge_label_pos: vec![None; edges],
            edge_head_label_pos: vec![None; edges],
            edge_tail_label_pos: vec![None; edges],
            edge_xlabel_pos: vec![None; edges],
            cluster_x: vec![0.0; clusters],
            cluster_y: vec![0.0; clusters],
            cluster_width: vec![0.0; clusters],
            cluster_height: vec![0.0; clusters],
            cluster_placed: vec![false; clusters],
            cluster_path: vec![None; clusters],
            cluster_label_pos: vec![None; clusters],
            cluster_label_size: vec![None; clusters],
            graph_width: 0.0,
            graph_height: 0.0,
            scratch: BTreeMap::new(),
        }
    }

    pub fn edge_point_slice(&self, edge: usize) -> &[Point] {
        let Some(range) = self.edge_points.get(edge) else {
            return &[];
        };
        self.points.get(range.indices()).unwrap_or(&[])
    }

    pub fn clear_points(&mut self) {
        self.points.clear();
        self.edge_points.fill(CsrRange::EMPTY);
    }

    /// Load a completed engine result into typed columns (index-aligned by id).
    pub fn from_result(problem: &LayoutProblem, result: &LayoutResult) -> LayoutState {
        let mut state = LayoutState::for_problem(problem);
        let node_index: BTreeMap<&str, usize> = problem
            .nodes
            .iter()
            .enumerate()
            .map(|(i, node)| (node.id.as_str(), i))
            .collect();
        for placed in &result.nodes {
            if let Some(&i) = node_index.get(placed.id.as_str()) {
                state.node_x[i] = placed.x;
                state.node_y[i] = placed.y;
                state.node_width[i] = placed.width;
                state.node_height[i] = placed.height;
                state.node_xlabel_pos[i] = placed.xlabel_pos;
            }
        }
        let edge_index: BTreeMap<&str, usize> = problem
            .edges
            .iter()
            .enumerate()
            .map(|(i, edge)| (edge.id.as_str(), i))
            .collect();
        for placed in &result.edges {
            let Some(&i) = edge_index.get(placed.id.as_str()) else {
                continue;
            };
            let start = state.points.len();
            state.points.extend(placed.points.iter().copied());
            state.edge_points[i] = CsrRange::new(start, placed.points.len());
            state.edge_label_pos[i] = placed.label_pos;
            state.edge_head_label_pos[i] = placed.head_label_pos;
            state.edge_tail_label_pos[i] = placed.tail_label_pos;
            state.edge_xlabel_pos[i] = placed.xlabel_pos;
        }
        let cluster_index: BTreeMap<&str, usize> = problem
            .clusters
            .iter()
            .enumerate()
            .map(|(i, cluster)| (cluster.id.as_str(), i))
            .collect();
        for placed in &result.clusters {
            if let Some(&i) = cluster_index.get(placed.id.as_str()) {
                state.cluster_x[i] = placed.x;
                state.cluster_y[i] = placed.y;
                state.cluster_width[i] = placed.width;
                state.cluster_height[i] = placed.height;
                state.cluster_placed[i] = true;
                state.cluster_path[i] = placed.path.clone();
                state.cluster_label_pos[i] = placed.label_pos;
                state.cluster_label_size[i] = placed.label_size;
            }
        }
        state.graph_width = result.graph_size.x;
        state.graph_height = result.graph_size.y;
        state
    }

    /// Publish typed columns back to the bridge result (lossless for all
    /// geometry represented by the problem).
    pub fn to_result(&self, problem: &LayoutProblem) -> LayoutResult {
        let nodes = problem
            .nodes
            .iter()
            .enumerate()
            .map(|(i, node)| PlacedNode {
                id: node.id.clone(),
                x: self.node_x.get(i).copied().unwrap_or(0.0),
                y: self.node_y.get(i).copied().unwrap_or(0.0),
                width: self.node_width.get(i).copied().unwrap_or(node.width),
                height: self.node_height.get(i).copied().unwrap_or(node.height),
                xlabel_pos: self.node_xlabel_pos.get(i).copied().flatten(),
                ports: self_ports(problem, i),
            })
            .collect();
        let edges = problem
            .edges
            .iter()
            .enumerate()
            .map(|(i, edge)| {
                let points = self
                    .edge_points
                    .get(i)
                    .map(|range| self.points.get(range.indices()).unwrap_or(&[]).to_vec())
                    .unwrap_or_default();
                PlacedEdge {
                    id: edge.id.clone(),
                    points,
                    label_pos: self.edge_label_pos.get(i).copied().flatten(),
                    head_label_pos: self.edge_head_label_pos.get(i).copied().flatten(),
                    tail_label_pos: self.edge_tail_label_pos.get(i).copied().flatten(),
                    xlabel_pos: self.edge_xlabel_pos.get(i).copied().flatten(),
                    routing_kind: edge.routing_kind,
                    source_port: edge.source_port.clone(),
                    target_port: edge.target_port.clone(),
                }
            })
            .collect();
        let clusters = problem
            .clusters
            .iter()
            .enumerate()
            .filter(|(i, _)| self.cluster_placed.get(*i).copied().unwrap_or(false))
            .map(|(i, cluster)| PlacedCluster {
                id: cluster.id.clone(),
                path: self.cluster_path.get(i).cloned().flatten(),
                x: self.cluster_x.get(i).copied().unwrap_or(0.0),
                y: self.cluster_y.get(i).copied().unwrap_or(0.0),
                width: self.cluster_width.get(i).copied().unwrap_or(0.0),
                height: self.cluster_height.get(i).copied().unwrap_or(0.0),
                label_pos: self.cluster_label_pos.get(i).copied().flatten(),
                label_size: self.cluster_label_size.get(i).copied().flatten(),
            })
            .collect();
        LayoutResult {
            nodes,
            edges,
            clusters,
            graph_size: Point::new(self.graph_width, self.graph_height),
        }
    }

    /// Publish the state columns as a deterministic layout chunk (T-065).
    pub fn to_layout_chunk(
        &self,
        problem: &LayoutProblem,
    ) -> Result<LayoutChunk, LayoutChunkError> {
        LayoutChunk::encode(&self.to_result(problem))
    }

    pub fn validate_finite(&self) -> Result<(), LayoutBridgeError> {
        if !self.graph_width.is_finite() || !self.graph_height.is_finite() {
            return Err(LayoutBridgeError::NonFinite {
                context: "graph_size".to_string(),
            });
        }
        for (name, values) in [
            ("node_x", &self.node_x),
            ("node_y", &self.node_y),
            ("node_width", &self.node_width),
            ("node_height", &self.node_height),
            ("cluster_x", &self.cluster_x),
            ("cluster_y", &self.cluster_y),
            ("cluster_width", &self.cluster_width),
            ("cluster_height", &self.cluster_height),
        ] {
            if values.iter().any(|v| !v.is_finite()) {
                return Err(LayoutBridgeError::NonFinite {
                    context: name.to_string(),
                });
            }
        }
        if self.points.iter().any(|p| !p.is_finite()) {
            return Err(LayoutBridgeError::NonFinite {
                context: "edge_points".to_string(),
            });
        }
        for (name, positions) in [
            ("node_xlabel_pos", &self.node_xlabel_pos),
            ("edge_label_pos", &self.edge_label_pos),
            ("edge_head_label_pos", &self.edge_head_label_pos),
            ("edge_tail_label_pos", &self.edge_tail_label_pos),
            ("edge_xlabel_pos", &self.edge_xlabel_pos),
            ("cluster_label_pos", &self.cluster_label_pos),
        ] {
            if positions.iter().flatten().any(|point| !point.is_finite()) {
                return Err(LayoutBridgeError::NonFinite {
                    context: name.to_string(),
                });
            }
        }
        for range in &self.edge_points {
            if range.indices().end > self.points.len() {
                return Err(LayoutBridgeError::InvalidGraph {
                    message: "edge point range out of bounds".to_string(),
                });
            }
        }
        Ok(())
    }
}

fn self_ports(problem: &LayoutProblem, index: usize) -> Vec<LayoutPort> {
    problem
        .nodes
        .get(index)
        .map(|node| {
            problem
                .ports
                .get(node.ports.indices())
                .unwrap_or(&[])
                .to_vec()
        })
        .unwrap_or_default()
}

/// Placed node: `x`/`y` are center coordinates in logical points.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlacedNode {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub xlabel_pos: Option<Point>,
    pub ports: Vec<LayoutPort>,
}

/// Placed edge: polyline points (including endpoints) and label anchors.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlacedEdge {
    pub id: String,
    pub points: Vec<Point>,
    pub label_pos: Option<Point>,
    pub head_label_pos: Option<Point>,
    pub tail_label_pos: Option<Point>,
    pub xlabel_pos: Option<Point>,
    pub routing_kind: Option<SplineKind>,
    pub source_port: Option<String>,
    pub target_port: Option<String>,
}

/// Placed cluster: box uses top-left origin + width/height.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlacedCluster {
    pub id: String,
    pub path: Option<String>,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub label_pos: Option<Point>,
    pub label_size: Option<LayoutSize>,
}

/// Layout result (value output; post-pass and chunk surface).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayoutResult {
    pub nodes: Vec<PlacedNode>,
    pub edges: Vec<PlacedEdge>,
    pub clusters: Vec<PlacedCluster>,
    /// Canvas width/height in logical points.
    pub graph_size: Point,
}

impl LayoutResult {
    /// Publish the completed result as a deterministic layout chunk.
    pub fn to_layout_chunk(&self) -> Result<LayoutChunk, LayoutChunkError> {
        LayoutChunk::encode(self)
    }

    /// Success requires every output coordinate/dimension to be finite.
    pub fn validate_finite(&self) -> Result<(), LayoutBridgeError> {
        if !self.graph_size.is_finite() {
            return Err(LayoutBridgeError::NonFinite {
                context: "graph_size".to_string(),
            });
        }
        for node in &self.nodes {
            if !node.x.is_finite()
                || !node.y.is_finite()
                || !node.width.is_finite()
                || !node.height.is_finite()
            {
                return Err(LayoutBridgeError::NonFinite {
                    context: format!("placed node '{}'", node.id),
                });
            }
            if let Some(point) = node.xlabel_pos
                && !point.is_finite()
            {
                return Err(LayoutBridgeError::NonFinite {
                    context: format!("placed node '{}' xlabel_pos", node.id),
                });
            }
        }
        for edge in &self.edges {
            for (i, point) in edge.points.iter().enumerate() {
                if !point.is_finite() {
                    return Err(LayoutBridgeError::NonFinite {
                        context: format!("placed edge '{}' point[{i}]", edge.id),
                    });
                }
            }
            for (name, point) in [
                ("label_pos", edge.label_pos),
                ("head_label_pos", edge.head_label_pos),
                ("tail_label_pos", edge.tail_label_pos),
                ("xlabel_pos", edge.xlabel_pos),
            ] {
                if let Some(point) = point
                    && !point.is_finite()
                {
                    return Err(LayoutBridgeError::NonFinite {
                        context: format!("placed edge '{}' {name}", edge.id),
                    });
                }
            }
        }
        for cluster in &self.clusters {
            if !cluster.x.is_finite()
                || !cluster.y.is_finite()
                || !cluster.width.is_finite()
                || !cluster.height.is_finite()
            {
                return Err(LayoutBridgeError::NonFinite {
                    context: format!("placed cluster '{}'", cluster.id),
                });
            }
            if let Some(point) = cluster.label_pos
                && !point.is_finite()
            {
                return Err(LayoutBridgeError::NonFinite {
                    context: format!("placed cluster '{}' label_pos", cluster.id),
                });
            }
            if let Some(size) = cluster.label_size
                && (!size.width.is_finite() || !size.height.is_finite())
            {
                return Err(LayoutBridgeError::NonFinite {
                    context: format!("placed cluster '{}' label_size", cluster.id),
                });
            }
        }
        Ok(())
    }

    /// Check finite geometry and unique ids.
    pub fn validate(&self) -> Result<(), LayoutBridgeError> {
        self.validate_finite()?;
        let mut nodes = BTreeSet::new();
        for node in &self.nodes {
            if !nodes.insert(node.id.as_str()) {
                return Err(LayoutBridgeError::DuplicateNode {
                    id: node.id.clone(),
                });
            }
        }
        let mut edges = BTreeSet::new();
        for edge in &self.edges {
            if !edges.insert(edge.id.as_str()) {
                return Err(LayoutBridgeError::DuplicateEdge {
                    id: edge.id.clone(),
                });
            }
        }
        let mut clusters = BTreeSet::new();
        for cluster in &self.clusters {
            if !clusters.insert(cluster.id.as_str()) {
                return Err(LayoutBridgeError::DuplicateCluster {
                    id: cluster.id.clone(),
                });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, width: f64, height: f64) -> ProblemNode {
        ProblemNode {
            id: id.into(),
            width,
            height,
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

    fn problem() -> LayoutProblem {
        let mut problem = LayoutProblem {
            nodes: vec![
                ProblemNode {
                    id: "a".into(),
                    width: 10.0,
                    height: 20.0,
                    label: Some("A".into()),
                    ports: CsrRange::new(0, 1),
                    ..ProblemNode::default()
                },
                ProblemNode {
                    id: "b".into(),
                    parent: Some(0),
                    width: 5.0,
                    height: 6.0,
                    ..ProblemNode::default()
                },
            ],
            edges: vec![ProblemEdge {
                id: "e".into(),
                source: LayoutEndpoint::Node(0),
                target: LayoutEndpoint::Node(1),
                routing_kind: Some(SplineKind::Spline),
                ..ProblemEdge::default()
            }],
            clusters: vec![ProblemCluster {
                attrs: Default::default(),
                id: "c".into(),
                label: Some("C".into()),
                ..ProblemCluster::default()
            }],
            ports: vec![LayoutPort {
                name: "p".into(),
                compass: None,
            }],
            constraints: vec![LayoutConstraint {
                target: ConstraintTarget::Edge(0),
                name: "minlen".into(),
                value: ConstraintValue::Int(2),
            }],
            ..LayoutProblem::default()
        };
        problem.rebuild_indexes();
        problem
    }

    #[test]
    fn problem_keeps_indices_and_csr_ports() {
        let problem = problem();
        assert_eq!(problem.nodes.len(), 2);
        assert_eq!(problem.node_by_id("b"), Some(1));
        assert_eq!(problem.nodes[1].parent, Some(0));
        assert_eq!(problem.edges[0].source, LayoutEndpoint::Node(0));
        assert_eq!(problem.edges[0].target, LayoutEndpoint::Node(1));
        assert_eq!(problem.node_ports(0).len(), 1);
        assert_eq!(problem.node_ports(1).len(), 0);
        assert_eq!(problem.clusters[0].label.as_ref().unwrap().text, "C");
        assert_eq!(problem.edge_constraints(0).count(), 1);
        assert_eq!(problem.cluster_children_of(0).len(), 0);
    }

    #[test]
    fn state_roundtrips_through_result() {
        let problem = problem();
        let result = LayoutResult {
            nodes: vec![
                PlacedNode {
                    id: "a".into(),
                    x: 1.0,
                    y: 2.0,
                    width: 10.0,
                    height: 20.0,
                    xlabel_pos: Some(Point::new(3.0, 4.0)),
                    ports: Vec::new(),
                },
                PlacedNode {
                    id: "b".into(),
                    x: 5.0,
                    y: 6.0,
                    width: 5.0,
                    height: 6.0,
                    xlabel_pos: None,
                    ports: Vec::new(),
                },
            ],
            edges: vec![PlacedEdge {
                id: "e".into(),
                points: vec![Point::new(1.0, 2.0), Point::new(5.0, 6.0)],
                label_pos: Some(Point::new(3.0, 3.0)),
                head_label_pos: Some(Point::new(2.0, 2.0)),
                tail_label_pos: Some(Point::new(4.0, 4.0)),
                xlabel_pos: Some(Point::new(2.5, 2.5)),
                routing_kind: Some(SplineKind::Spline),
                ..PlacedEdge::default()
            }],
            clusters: vec![PlacedCluster {
                id: "c".into(),
                path: Some("0".into()),
                x: 0.5,
                y: 0.5,
                width: 8.0,
                height: 9.0,
                label_pos: Some(Point::new(1.0, 1.0)),
                label_size: Some(LayoutSize {
                    width: 2.0,
                    height: 3.0,
                }),
            }],
            graph_size: Point::new(9.0, 11.0),
        };
        let state = LayoutState::from_result(&problem, &result);
        assert_eq!(state.node_x, vec![1.0, 5.0]);
        assert_eq!(state.points.len(), 2);
        let back = state.to_result(&problem);
        assert_eq!(back.nodes[0].x, 1.0);
        assert_eq!(back.nodes[0].xlabel_pos, Some(Point::new(3.0, 4.0)));
        assert_eq!(back.edges[0].points, result.edges[0].points);
        assert_eq!(back.edges[0].label_pos, Some(Point::new(3.0, 3.0)));
        assert_eq!(back.edges[0].head_label_pos, Some(Point::new(2.0, 2.0)));
        assert_eq!(back.clusters, result.clusters);
        assert_eq!(back.graph_size, Point::new(9.0, 11.0));
    }

    #[test]
    fn tree_input_capability_checks_cycles_and_self_loops() {
        let mut tree = LayoutProblem {
            nodes: vec![
                node("a", 1.0, 1.0),
                node("b", 1.0, 1.0),
                node("c", 1.0, 1.0),
            ],
            edges: vec![edge("ab", 0, 1), edge("bc", 1, 2)],
            ..LayoutProblem::default()
        };
        assert!(tree.supports_capability("tree_input"));
        tree.edges.push(edge("ca", 2, 0));
        assert!(!tree.supports_capability("tree_input"));
        layer_supports_structural(&tree);
    }

    fn layer_supports_structural(problem: &LayoutProblem) {
        for cap in ["clusters", "ports", "edge_labels", "rank_constraints"] {
            assert!(problem.supports_capability(cap));
        }
        assert!(!problem.supports_capability("unknown"));
    }

    #[test]
    fn diagram_module_roundtrip_preserves_problem_columns_and_constraints() {
        let mut problem = problem();
        problem.constraints.push(LayoutConstraint {
            target: ConstraintTarget::Edge(0),
            name: "weight".into(),
            value: ConstraintValue::Int(3),
        });
        problem.rebuild_indexes();
        let module = problem.to_diagram_module().expect("emit diagram module");
        let back = LayoutProblem::from_diagram_module(&module).expect("parse diagram module");
        assert_eq!(back.nodes.len(), problem.nodes.len());
        assert_eq!(back.nodes[0].label, problem.nodes[0].label);
        assert_eq!(back.nodes[0].ports, problem.nodes[0].ports);
        assert_eq!(back.nodes[1].parent, problem.nodes[1].parent);
        assert_eq!(back.node_ports(0), problem.node_ports(0));
        assert_eq!(back.edges[0].source, problem.edges[0].source);
        assert_eq!(back.edges[0].target, problem.edges[0].target);
        assert_eq!(back.edges[0].routing_kind, problem.edges[0].routing_kind);
        assert_eq!(back.clusters[0].label, problem.clusters[0].label);
        assert_eq!(back.constraints, problem.constraints);
    }

    #[test]
    fn layout_state_rejects_non_finite_columns() {
        let problem = problem();
        let mut state = LayoutState::for_problem(&problem);
        state.node_x[0] = f64::NAN;
        assert!(state.validate_finite().is_err());
        state.node_x[0] = 1.0;
        state.points.push(Point::new(f64::INFINITY, 0.0));
        state.edge_points[0] = CsrRange::new(0, 1);
        assert!(state.validate_finite().is_err());
    }

    #[test]
    fn validate_rejects_dangling_endpoints_and_parent_cycles() {
        let mut bad = LayoutProblem {
            nodes: vec![node("a", 1.0, 1.0)],
            edges: vec![edge("e", 0, 3)],
            ..LayoutProblem::default()
        };
        assert!(bad.validate().is_err());
        bad.edges.clear();
        bad.clusters = vec![
            ProblemCluster {
                attrs: Default::default(),
                id: "x".into(),
                parent: Some(1),
                ..ProblemCluster::default()
            },
            ProblemCluster {
                attrs: Default::default(),
                id: "y".into(),
                parent: Some(0),
                ..ProblemCluster::default()
            },
        ];
        assert!(bad.validate().is_err());
        let _ = node("z", 1.0, 1.0);
    }

    #[test]
    fn layout_state_publishes_the_same_chunk_as_the_result() {
        let problem = problem();
        let mut state = LayoutState::for_problem(&problem);
        state.node_x[0] = 3.0;
        state.node_y[1] = 4.0;
        state.graph_width = 10.0;
        state.graph_height = 20.0;
        let from_state = state.to_layout_chunk(&problem).expect("state chunk");
        let from_result = state
            .to_result(&problem)
            .to_layout_chunk()
            .expect("result chunk");
        assert!(from_state.equivalent(&from_result));
    }
}
