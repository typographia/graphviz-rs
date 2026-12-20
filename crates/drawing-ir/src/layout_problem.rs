//! Unified layout problem / state representation (T-050, first cut).
//!
//! The layout stage consumes a compact SoA/CSR problem and mutates typed
//! working columns; engines no longer need their own graph-shaped inputs.
//! This module defines the shared structs and lossless adapters to/from the
//! existing `layout_bridge::{LayoutGraph, LayoutResult}` boundary types.  The
//! engine migration itself (`T-053`) is separate.

use crate::layout_bridge::{
    LayoutEdgeLabel, LayoutGraph, LayoutPort, LayoutResult, PlacedEdge, PlacedNode, SplineKind,
};
use std::collections::BTreeMap;

/// One range in a CSR column (`start..start+count`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CsrRange {
    pub start: u32,
    pub count: u32,
}

impl CsrRange {
    fn new(start: usize, count: usize) -> CsrRange {
        CsrRange {
            start: start as u32,
            count: count as u32,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProblemNode {
    pub id: String,
    pub parent: Option<u32>,
    pub width: f64,
    pub height: f64,
    pub label: Option<String>,
    pub ports: CsrRange,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProblemEdge {
    pub id: String,
    pub source: u32,
    pub target: u32,
    pub name: Option<String>,
    pub label: Option<LayoutEdgeLabel>,
    pub source_port: Option<String>,
    pub target_port: Option<String>,
    pub routing_kind: Option<SplineKind>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProblemCluster {
    pub id: String,
    pub parent: Option<u32>,
    pub label: Option<String>,
}

/// Compact layout input: nodes/edges/clusters in index order, ports and edge
/// labels in CSR columns.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayoutProblem {
    pub nodes: Vec<ProblemNode>,
    pub edges: Vec<ProblemEdge>,
    pub clusters: Vec<ProblemCluster>,
    /// Flattened ports referenced by `ProblemNode::ports`.
    pub ports: Vec<LayoutPort>,
}

impl LayoutProblem {
    /// Build from the existing bridge input, preserving order.
    pub fn from_graph(graph: &LayoutGraph) -> LayoutProblem {
        let node_index: BTreeMap<&str, u32> = graph
            .nodes
            .iter()
            .enumerate()
            .map(|(i, node)| (node.id.as_str(), i as u32))
            .collect();
        let cluster_index: BTreeMap<&str, u32> = graph
            .clusters
            .iter()
            .enumerate()
            .map(|(i, cluster)| (cluster.id.as_str(), i as u32))
            .collect();
        let mut nodes = Vec::with_capacity(graph.nodes.len());
        let mut ports = Vec::new();
        for node in &graph.nodes {
            let start = ports.len();
            ports.extend(node.ports.iter().cloned());
            nodes.push(ProblemNode {
                id: node.id.clone(),
                parent: node
                    .parent
                    .as_deref()
                    .and_then(|p| cluster_index.get(p).copied()),
                width: node.width,
                height: node.height,
                label: node.label.clone(),
                ports: CsrRange::new(start, node.ports.len()),
            });
        }
        let edges = graph
            .edges
            .iter()
            .map(|edge| ProblemEdge {
                id: edge.id.clone(),
                source: node_index.get(edge.source.as_str()).copied().unwrap_or(0),
                target: node_index.get(edge.target.as_str()).copied().unwrap_or(0),
                name: edge.name.clone(),
                label: edge.label.clone(),
                source_port: edge.source_port.clone(),
                target_port: edge.target_port.clone(),
                routing_kind: edge.routing_kind,
            })
            .collect();
        let clusters = graph
            .clusters
            .iter()
            .map(|cluster| ProblemCluster {
                id: cluster.id.clone(),
                parent: cluster
                    .parent
                    .as_deref()
                    .and_then(|p| cluster_index.get(p).copied()),
                label: cluster.label.clone(),
            })
            .collect();
        LayoutProblem {
            nodes,
            edges,
            clusters,
            ports,
        }
    }

    pub fn node_ports(&self, node: usize) -> &[LayoutPort] {
        let range = self.nodes[node].ports;
        &self.ports[range.start as usize..(range.start + range.count) as usize]
    }

    /// Rebuild a bridge input graph (used by the transitional engine adapter).
    pub fn to_graph(&self) -> LayoutGraph {
        let node_ids: Vec<&str> = self.nodes.iter().map(|n| n.id.as_str()).collect();
        let cluster_ids: Vec<&str> = self.clusters.iter().map(|c| c.id.as_str()).collect();
        LayoutGraph {
            nodes: self
                .nodes
                .iter()
                .enumerate()
                .map(|(i, node)| crate::layout_bridge::LayoutNode {
                    id: node.id.clone(),
                    parent: node
                        .parent
                        .and_then(|p| cluster_ids.get(p as usize).map(|id| id.to_string())),
                    width: node.width,
                    height: node.height,
                    label: node.label.clone(),
                    ports: self.node_ports(i).to_vec(),
                })
                .collect(),
            edges: self
                .edges
                .iter()
                .map(|edge| crate::layout_bridge::LayoutEdge {
                    id: edge.id.clone(),
                    source: node_ids
                        .get(edge.source as usize)
                        .copied()
                        .unwrap_or_default()
                        .to_string(),
                    target: node_ids
                        .get(edge.target as usize)
                        .copied()
                        .unwrap_or_default()
                        .to_string(),
                    name: edge.name.clone(),
                    label: edge.label.clone(),
                    source_port: edge.source_port.clone(),
                    target_port: edge.target_port.clone(),
                    routing_kind: edge.routing_kind,
                })
                .collect(),
            clusters: self
                .clusters
                .iter()
                .map(|cluster| crate::layout_bridge::LayoutCluster {
                    id: cluster.id.clone(),
                    parent: cluster
                        .parent
                        .and_then(|p| cluster_ids.get(p as usize).map(|id| id.to_string())),
                    label: cluster.label.clone(),
                })
                .collect(),
        }
    }

    pub fn node_by_id(&self, id: &str) -> Option<usize> {
        self.nodes.iter().position(|node| node.id == id)
    }
}

/// Typed working columns mutated by layout phases.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayoutState {
    /// Node center coordinates and placed sizes.
    pub node_x: Vec<f64>,
    pub node_y: Vec<f64>,
    pub node_width: Vec<f64>,
    pub node_height: Vec<f64>,
    /// Edge polyline points in CSR form (`edge_points[i]` indexes `points`).
    pub edge_points: Vec<CsrRange>,
    pub points: Vec<(f64, f64)>,
    pub graph_width: f64,
    pub graph_height: f64,
}

impl LayoutState {
    pub fn for_problem(problem: &LayoutProblem) -> LayoutState {
        let count = problem.nodes.len();
        LayoutState {
            node_x: vec![0.0; count],
            node_y: vec![0.0; count],
            node_width: problem.nodes.iter().map(|node| node.width).collect(),
            node_height: problem.nodes.iter().map(|node| node.height).collect(),
            edge_points: vec![CsrRange::default(); problem.edges.len()],
            points: Vec::new(),
            graph_width: 0.0,
            graph_height: 0.0,
        }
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
            state
                .points
                .extend(placed.points.iter().map(|p| (p.x, p.y)));
            state.edge_points[i] = CsrRange::new(start, placed.points.len());
        }
        state.graph_width = result.graph_size.x;
        state.graph_height = result.graph_size.y;
        state
    }

    /// Publish typed columns back to the bridge result (lossless for the
    /// fields represented here; extra label anchors come from `base` when
    /// supplied).
    pub fn to_result(&self, problem: &LayoutProblem, base: Option<&LayoutResult>) -> LayoutResult {
        let base_nodes: BTreeMap<&str, &PlacedNode> = base
            .map(|b| b.nodes.iter().map(|n| (n.id.as_str(), n)).collect())
            .unwrap_or_default();
        let nodes = problem
            .nodes
            .iter()
            .enumerate()
            .map(|(i, node)| {
                let old = base_nodes.get(node.id.as_str());
                PlacedNode {
                    id: node.id.clone(),
                    x: self.node_x[i],
                    y: self.node_y[i],
                    width: self.node_width[i],
                    height: self.node_height[i],
                    xlabel_pos: old.and_then(|n| n.xlabel_pos),
                    ports: node_ports_cloned(problem, i),
                }
            })
            .collect();
        let base_edges: BTreeMap<&str, &PlacedEdge> = base
            .map(|b| b.edges.iter().map(|e| (e.id.as_str(), e)).collect())
            .unwrap_or_default();
        let edges = problem
            .edges
            .iter()
            .enumerate()
            .map(|(i, edge)| {
                let range = self.edge_points[i];
                let points = self.points
                    [range.start as usize..(range.start + range.count) as usize]
                    .iter()
                    .map(|&(x, y)| crate::layout_bridge::Point::new(x, y))
                    .collect();
                let old = base_edges.get(edge.id.as_str());
                PlacedEdge {
                    id: edge.id.clone(),
                    points,
                    label_pos: old.and_then(|e| e.label_pos),
                    head_label_pos: old.and_then(|e| e.head_label_pos),
                    tail_label_pos: old.and_then(|e| e.tail_label_pos),
                    xlabel_pos: old.and_then(|e| e.xlabel_pos),
                    routing_kind: edge.routing_kind,
                    source_port: edge.source_port.clone(),
                    target_port: edge.target_port.clone(),
                }
            })
            .collect();
        LayoutResult {
            nodes,
            edges,
            clusters: base.map(|b| b.clusters.clone()).unwrap_or_default(),
            graph_size: crate::layout_bridge::Point::new(self.graph_width, self.graph_height),
        }
    }
}

fn node_ports_cloned(problem: &LayoutProblem, index: usize) -> Vec<LayoutPort> {
    problem.node_ports(index).to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout_bridge::{LayoutCluster, LayoutEdge, LayoutNode, Point};

    fn graph() -> LayoutGraph {
        LayoutGraph {
            nodes: vec![
                LayoutNode {
                    id: "a".into(),
                    width: 10.0,
                    height: 20.0,
                    ports: vec![LayoutPort {
                        name: "p".into(),
                        compass: None,
                    }],
                    ..LayoutNode::default()
                },
                LayoutNode {
                    id: "b".into(),
                    parent: Some("c".into()),
                    width: 5.0,
                    height: 6.0,
                    ..LayoutNode::default()
                },
            ],
            edges: vec![LayoutEdge {
                id: "e".into(),
                source: "a".into(),
                target: "b".into(),
                routing_kind: Some(SplineKind::Spline),
                ..LayoutEdge::default()
            }],
            clusters: vec![LayoutCluster {
                id: "c".into(),
                label: Some("C".into()),
                ..LayoutCluster::default()
            }],
        }
    }

    #[test]
    fn problem_keeps_indices_and_csr_ports() {
        let problem = LayoutProblem::from_graph(&graph());
        assert_eq!(problem.nodes.len(), 2);
        assert_eq!(problem.node_by_id("b"), Some(1));
        assert_eq!(problem.nodes[1].parent, Some(0));
        assert_eq!(problem.edges[0].source, 0);
        assert_eq!(problem.edges[0].target, 1);
        assert_eq!(problem.node_ports(0).len(), 1);
        assert_eq!(problem.node_ports(1).len(), 0);
        assert_eq!(problem.clusters[0].label.as_deref(), Some("C"));
    }

    #[test]
    fn state_roundtrips_through_result() {
        let problem = LayoutProblem::from_graph(&graph());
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
                ..PlacedEdge::default()
            }],
            clusters: Vec::new(),
            graph_size: Point::new(9.0, 11.0),
        };
        let state = LayoutState::from_result(&problem, &result);
        assert_eq!(state.node_x, vec![1.0, 5.0]);
        assert_eq!(state.points.len(), 2);
        let back = state.to_result(&problem, Some(&result));
        assert_eq!(back.nodes[0].x, 1.0);
        assert_eq!(back.nodes[0].xlabel_pos, Some(Point::new(3.0, 4.0)));
        assert_eq!(back.edges[0].points, result.edges[0].points);
        assert_eq!(back.edges[0].label_pos, Some(Point::new(3.0, 3.0)));
        assert_eq!(back.graph_size, Point::new(9.0, 11.0));
    }
}
