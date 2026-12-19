//! Per-engine continuity layout (T-093, GOAL.md D-04 tier 3 / D-07 / D-08).
//!
//! The layout result of a revision is itself a chunk.  For engines that
//! declare `continuity` in the algorithm registry the driver reuses the
//! previous revision's geometry for every surviving element id and only
//! places newly added nodes/edges/clusters; for all other engines the current
//! graph is laid out from scratch, so the output is byte-identical to a
//! one-shot layout of the same content.  Both paths produce a
//! [`LayoutDelta`] against the previous revision.
//!
//! Continuity is a session-level optimization: its output may differ from a
//! fresh layout until the append log crosses the regeneration threshold.  At
//! that point the driver drops the retained chunk and recomputes from scratch,
//! restoring exact fresh-layout equality.  Non-continuity engines always take
//! the fresh path and therefore always match a reference layout.

use crate::delta::LayoutDelta;
use crate::layout_bridge::{
    LayoutEngineOptions, LayoutGraph, LayoutResult, PlacedCluster, PlacedEdge, PlacedNode, Point,
};
use crate::layout_chunk::{LayoutChunk, LayoutChunkError};
use crate::layout_engine::{
    IncrementalPolicy, LayoutEngine, LayoutError, check_capabilities, run_layout_pipeline,
    validate_input,
};
use std::collections::{BTreeMap, BTreeSet};

/// Inputs for one revision's layout.
#[derive(Clone, Copy, Debug)]
pub struct ContinuityRequest<'a> {
    /// Layout chunk retained from the previous revision, if any.
    pub previous: Option<&'a LayoutChunk>,
    /// Engine-declared incremental policy (from the algorithm registry).
    pub policy: IncrementalPolicy,
    /// Bytes appended since the last full regeneration.
    pub appended_bytes: usize,
    /// Regenerate from scratch once `appended_bytes` reaches this value.
    pub regenerate_threshold: Option<usize>,
    /// Optional fresh layout chunk for the *same* graph; non-continuity paths
    /// must match it byte-for-byte.
    pub reference: Option<&'a LayoutChunk>,
}

impl Default for ContinuityRequest<'_> {
    fn default() -> Self {
        ContinuityRequest {
            previous: None,
            policy: IncrementalPolicy::Fresh,
            appended_bytes: 0,
            regenerate_threshold: None,
            reference: None,
        }
    }
}

/// Result of one revision's layout.
#[derive(Clone, Debug)]
pub struct ContinuityOutput {
    pub layout: LayoutResult,
    pub chunk: LayoutChunk,
    pub delta: LayoutDelta,
    /// True when the append log crossed the threshold (or there was no prior
    /// layout) and the result was recomputed from scratch.
    pub regenerated: bool,
    /// True when surviving geometry was reused from `previous`.
    pub used_continuity: bool,
    /// Whether a supplied reference layout matched (non-continuity paths must
    /// report `Some(true)`; `None` when no reference was supplied).
    pub reference_matches: Option<bool>,
}

/// Run one revision of layout under the engine's incremental policy.
pub fn layout_with_continuity(
    engine: &dyn LayoutEngine,
    graph: &LayoutGraph,
    options: &LayoutEngineOptions,
    request: ContinuityRequest<'_>,
) -> Result<ContinuityOutput, LayoutError> {
    validate_input(graph, options)?;
    check_capabilities(engine, graph)?;

    let regenerate = match (request.previous, request.regenerate_threshold) {
        (None, _) => true,
        (Some(_), Some(threshold)) => request.appended_bytes >= threshold,
        (Some(_), None) => false,
    };
    let use_continuity =
        request.policy.is_continuity() && !regenerate && request.previous.is_some();

    let layout = if use_continuity {
        let previous = request
            .previous
            .expect("checked above")
            .decode()
            .map_err(chunk_error)?;
        // T-097: an engine that implements the native continuity hook consumes
        // the previous revision's geometry itself (TALA reads it as a layout
        // chunk at the driver boundary).  Engines without the hook keep the
        // generic surviving-geometry path from T-093.
        let result = match engine.layout_with_previous(graph, options, &previous) {
            Some(result) => result?,
            None => reuse_layout(&previous, graph, options)?,
        };
        result.validate_finite().map_err(|err| {
            LayoutError::Engine(format!(
                "engine '{}' produced non-finite continuity layout: {err}",
                engine.id()
            ))
        })?;
        result
    } else {
        run_layout_pipeline(engine, graph, options, None)?
    };
    let chunk = LayoutChunk::encode(&layout).map_err(chunk_error)?;

    let before = match request.previous {
        Some(previous) => previous.decode().map_err(chunk_error)?,
        None => LayoutResult::default(),
    };
    let delta = LayoutDelta::compute(&before, &layout);

    let reference_matches = request
        .reference
        .map(|reference| chunk.equivalent(reference));
    if !use_continuity && reference_matches == Some(false) {
        return Err(LayoutError::Engine(
            "fresh layout differs from the supplied reference layout".to_string(),
        ));
    }

    Ok(ContinuityOutput {
        layout,
        chunk,
        delta,
        regenerated: regenerate,
        used_continuity: use_continuity,
        reference_matches,
    })
}

fn chunk_error(err: LayoutChunkError) -> LayoutError {
    LayoutError::Engine(err.to_string())
}

/// Reuse surviving geometry and deterministically place new elements.
fn reuse_layout(
    previous: &LayoutResult,
    graph: &LayoutGraph,
    options: &LayoutEngineOptions,
) -> Result<LayoutResult, LayoutError> {
    let previous_nodes: BTreeMap<&str, &PlacedNode> = previous
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), node))
        .collect();
    let previous_edges: BTreeMap<&str, &PlacedEdge> = previous
        .edges
        .iter()
        .map(|edge| (edge.id.as_str(), edge))
        .collect();
    let previous_clusters: BTreeMap<&str, &PlacedCluster> = previous
        .clusters
        .iter()
        .map(|cluster| (cluster.id.as_str(), cluster))
        .collect();

    // A revision that only changes element order (or nothing at all) keeps the
    // previous layout verbatim, so its delta is empty.
    let unchanged = graph.nodes.len() == previous.nodes.len()
        && graph.edges.len() == previous.edges.len()
        && graph.clusters.len() == previous.clusters.len()
        && graph
            .nodes
            .iter()
            .all(|node| previous_nodes.contains_key(node.id.as_str()))
        && graph
            .edges
            .iter()
            .all(|edge| previous_edges.contains_key(edge.id.as_str()))
        && graph
            .clusters
            .iter()
            .all(|cluster| previous_clusters.contains_key(cluster.id.as_str()));
    if unchanged {
        return Ok(previous.clone());
    }

    let mut positions: BTreeMap<&str, PlacedNode> = BTreeMap::new();
    for node in &graph.nodes {
        if let Some(placed) = previous_nodes.get(node.id.as_str()) {
            positions.insert(node.id.as_str(), (*placed).clone());
        }
    }

    let gap = options.nodesep.abs().max(1.0);
    let mut fallback_bounds = Bounds::from_nodes(positions.values());
    let mut anchor_slots: BTreeMap<String, usize> = BTreeMap::new();
    let mut orphan_slot = 0usize;
    let mut placed_nodes = Vec::with_capacity(graph.nodes.len());
    for node in &graph.nodes {
        if let Some(placed) = positions.get(node.id.as_str()) {
            placed_nodes.push(placed.clone());
            continue;
        }
        let width = positive_or(node.width, 50.0);
        let height = positive_or(node.height, 30.0);
        let anchor = surviving_neighbor(node.id.as_str(), graph, &positions);
        let (x, y) = match anchor {
            Some(anchor) => {
                let slot = anchor_slots.entry(anchor.id.clone()).or_insert(0);
                let rank = *slot;
                *slot += 1;
                let dx = (anchor.width + width) * 0.5 + gap;
                let dy = if rank == 0 {
                    0.0
                } else {
                    let direction = if rank % 2 == 1 { 1.0 } else { -1.0 };
                    let step = (rank as f64 + 1.0) * 0.5;
                    direction * step * (anchor.height + height + gap)
                };
                (anchor.x + dx, anchor.y + dy)
            }
            None => {
                let slot = orphan_slot;
                orphan_slot += 1;
                let base_x = fallback_bounds.max_x + gap;
                let base_y = fallback_bounds.min_y.max(0.0);
                (base_x, base_y + slot as f64 * (height + gap))
            }
        };
        let placed = PlacedNode {
            id: node.id.clone(),
            x,
            y,
            width,
            height,
            xlabel_pos: None,
            ports: node.ports.clone(),
        };
        fallback_bounds.include_node(&placed);
        positions.insert(node.id.as_str(), placed.clone());
        placed_nodes.push(placed);
    }

    let mut placed_edges = Vec::with_capacity(graph.edges.len());
    for edge in &graph.edges {
        if let Some(placed) = previous_edges.get(edge.id.as_str()) {
            placed_edges.push((*placed).clone());
            continue;
        }
        let source = positions.get(edge.source.as_str());
        let target = positions.get(edge.target.as_str());
        let points = match (source, target) {
            (Some(source), Some(target)) => vec![
                Point::new(source.x, source.y),
                Point::new(target.x, target.y),
            ],
            _ => Vec::new(),
        };
        let label_pos = edge.label.as_ref().and_then(|_| {
            if points.len() >= 2 {
                Some(Point::new(
                    (points[0].x + points[1].x) * 0.5,
                    (points[0].y + points[1].y) * 0.5,
                ))
            } else {
                None
            }
        });
        placed_edges.push(PlacedEdge {
            id: edge.id.clone(),
            points,
            label_pos,
            head_label_pos: None,
            tail_label_pos: None,
            xlabel_pos: None,
            routing_kind: edge.routing_kind,
            source_port: edge.source_port.clone(),
            target_port: edge.target_port.clone(),
        });
    }

    let mut placed_clusters = Vec::with_capacity(graph.clusters.len());
    for cluster in &graph.clusters {
        if let Some(placed) = previous_clusters.get(cluster.id.as_str()) {
            placed_clusters.push((*placed).clone());
            continue;
        }
        let mut bounds = Bounds::default();
        let mut has_child = false;
        for node in &graph.nodes {
            if node.parent.as_deref() == Some(cluster.id.as_str())
                && let Some(child) = positions.get(node.id.as_str())
            {
                bounds.include_node(child);
                has_child = true;
            }
        }
        for child in graph.clusters.iter() {
            if child.parent.as_deref() == Some(cluster.id.as_str())
                && let Some(placed) = placed_clusters
                    .iter()
                    .find(|placed: &&PlacedCluster| placed.id == child.id)
            {
                bounds.include_cluster(placed);
                has_child = true;
            }
        }
        let (x, y, width, height) = if has_child {
            (
                bounds.min_x - gap,
                bounds.min_y - gap,
                (bounds.max_x - bounds.min_x) + 2.0 * gap,
                (bounds.max_y - bounds.min_y) + 2.0 * gap,
            )
        } else {
            (0.0, 0.0, 100.0, 60.0)
        };
        placed_clusters.push(PlacedCluster {
            id: cluster.id.clone(),
            path: None,
            x,
            y,
            width,
            height,
            label_pos: None,
            label_size: None,
        });
    }
    let mut graph_bounds = Bounds::default();
    for node in &placed_nodes {
        graph_bounds.include_node(node);
    }
    for edge in &placed_edges {
        for point in &edge.points {
            graph_bounds.include_point(*point);
        }
    }
    for cluster in &placed_clusters {
        graph_bounds.include_cluster(cluster);
    }
    let graph_size = Point::new(
        if graph_bounds.is_empty() {
            0.0
        } else {
            (graph_bounds.max_x + gap).max(0.0)
        },
        if graph_bounds.is_empty() {
            0.0
        } else {
            (graph_bounds.max_y + gap).max(0.0)
        },
    );

    Ok(LayoutResult {
        nodes: placed_nodes,
        edges: placed_edges,
        clusters: placed_clusters,
        graph_size,
    })
}

fn surviving_neighbor(
    node: &str,
    graph: &LayoutGraph,
    positions: &BTreeMap<&str, PlacedNode>,
) -> Option<PlacedNode> {
    let mut seen = BTreeSet::new();
    for edge in &graph.edges {
        let other = if edge.source == node {
            edge.target.as_str()
        } else if edge.target == node {
            edge.source.as_str()
        } else {
            continue;
        };
        if other == node || !seen.insert(other) {
            continue;
        }
        if let Some(placed) = positions.get(other) {
            return Some(placed.clone());
        }
    }
    None
}

fn positive_or(value: f64, fallback: f64) -> f64 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        fallback
    }
}

#[derive(Clone, Copy, Debug)]
struct Bounds {
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
    empty: bool,
}

impl Default for Bounds {
    fn default() -> Self {
        Bounds {
            min_x: f64::INFINITY,
            min_y: f64::INFINITY,
            max_x: f64::NEG_INFINITY,
            max_y: f64::NEG_INFINITY,
            empty: true,
        }
    }
}

impl Bounds {
    fn from_nodes<'a>(nodes: impl Iterator<Item = &'a PlacedNode>) -> Bounds {
        let mut bounds = Bounds::default();
        for node in nodes {
            bounds.include_node(node);
        }
        bounds
    }

    fn include_point(&mut self, point: Point) {
        self.min_x = self.min_x.min(point.x);
        self.min_y = self.min_y.min(point.y);
        self.max_x = self.max_x.max(point.x);
        self.max_y = self.max_y.max(point.y);
        self.empty = false;
    }

    fn include_node(&mut self, node: &PlacedNode) {
        self.include_point(Point::new(
            node.x - node.width * 0.5,
            node.y - node.height * 0.5,
        ));
        self.include_point(Point::new(
            node.x + node.width * 0.5,
            node.y + node.height * 0.5,
        ));
    }

    fn include_cluster(&mut self, cluster: &PlacedCluster) {
        self.include_point(Point::new(cluster.x, cluster.y));
        self.include_point(Point::new(
            cluster.x + cluster.width,
            cluster.y + cluster.height,
        ));
    }

    fn is_empty(&self) -> bool {
        self.empty
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout_bridge::{
        LayoutEdge, LayoutEngineOptions, LayoutNode, LayoutPort, PlacedEdge, PlacedNode, Point,
        SplineKind,
    };
    use crate::layout_engine::{Capabilities, Feature, IncrementalPolicy, run_layout_pipeline};
    use crate::model::{Attr, Module, Operation};
    use crate::session::Session;

    struct GridEngine;

    impl LayoutEngine for GridEngine {
        fn id(&self) -> &'static str {
            "test-grid"
        }

        fn version(&self) -> &'static str {
            "1"
        }

        fn capabilities(&self) -> Capabilities {
            Capabilities::new(&Feature::ALL)
        }

        fn layout(
            &self,
            graph: &LayoutGraph,
            _options: &LayoutEngineOptions,
        ) -> Result<LayoutResult, LayoutError> {
            let nodes: Vec<PlacedNode> = graph
                .nodes
                .iter()
                .enumerate()
                .map(|(index, node)| PlacedNode {
                    id: node.id.clone(),
                    x: 10.0 + index as f64 * 100.0,
                    y: 20.0 + index as f64 * 10.0,
                    width: node.width.max(10.0),
                    height: node.height.max(10.0),
                    xlabel_pos: None,
                    ports: node.ports.clone(),
                })
                .collect();
            let by_id: BTreeMap<&str, &PlacedNode> =
                nodes.iter().map(|node| (node.id.as_str(), node)).collect();
            let edges = graph
                .edges
                .iter()
                .map(|edge| {
                    let source = by_id[edge.source.as_str()];
                    let target = by_id[edge.target.as_str()];
                    PlacedEdge {
                        id: edge.id.clone(),
                        points: vec![
                            Point::new(source.x, source.y),
                            Point::new(target.x, target.y),
                        ],
                        routing_kind: edge.routing_kind,
                        ..PlacedEdge::default()
                    }
                })
                .collect();
            Ok(LayoutResult {
                nodes,
                edges,
                clusters: Vec::new(),
                graph_size: Point::new(10.0 + graph.nodes.len() as f64 * 100.0, 100.0),
            })
        }
    }

    fn node(id: &str, width: f64, height: f64) -> LayoutNode {
        LayoutNode {
            id: id.into(),
            width,
            height,
            ..LayoutNode::default()
        }
    }

    fn edge(id: &str, source: &str, target: &str) -> LayoutEdge {
        LayoutEdge {
            id: id.into(),
            source: source.into(),
            target: target.into(),
            ..LayoutEdge::default()
        }
    }

    fn previous_layout() -> LayoutResult {
        LayoutResult {
            nodes: vec![
                PlacedNode {
                    id: "a".into(),
                    x: 5.0,
                    y: 6.0,
                    width: 30.0,
                    height: 20.0,
                    xlabel_pos: Some(Point::new(1.0, 2.0)),
                    ports: vec![LayoutPort {
                        name: "p".into(),
                        compass: Some("s".into()),
                    }],
                },
                PlacedNode {
                    id: "b".into(),
                    x: 200.0,
                    y: 60.0,
                    width: 40.0,
                    height: 30.0,
                    xlabel_pos: None,
                    ports: Vec::new(),
                },
            ],
            edges: vec![PlacedEdge {
                id: "ab".into(),
                points: vec![Point::new(5.0, 6.0), Point::new(100.0, 30.0)],
                label_pos: Some(Point::new(50.0, 18.0)),
                routing_kind: Some(SplineKind::Polyline),
                ..PlacedEdge::default()
            }],
            clusters: Vec::new(),
            graph_size: Point::new(240.0, 100.0),
        }
    }

    fn added_graph() -> LayoutGraph {
        LayoutGraph {
            nodes: vec![
                node("a", 30.0, 20.0),
                node("b", 40.0, 30.0),
                node("c", 50.0, 25.0),
            ],
            edges: vec![edge("ab", "a", "b"), edge("bc", "b", "c")],
            clusters: Vec::new(),
        }
    }

    fn find_node<'a>(layout: &'a LayoutResult, id: &str) -> &'a PlacedNode {
        layout.nodes.iter().find(|node| node.id == id).unwrap()
    }

    fn find_edge<'a>(layout: &'a LayoutResult, id: &str) -> &'a PlacedEdge {
        layout.edges.iter().find(|edge| edge.id == id).unwrap()
    }

    fn continuity_request<'a>(previous: &'a LayoutChunk) -> ContinuityRequest<'a> {
        ContinuityRequest {
            previous: Some(previous),
            policy: IncrementalPolicy::Continuity,
            appended_bytes: 0,
            regenerate_threshold: Some(1_000_000),
            reference: None,
        }
    }

    #[test]
    fn surviving_elements_keep_geometry_and_new_elements_are_placed_near_hosts() {
        let previous_layout = previous_layout();
        let previous = LayoutChunk::encode(&previous_layout).unwrap();
        let output = layout_with_continuity(
            &GridEngine,
            &added_graph(),
            &LayoutEngineOptions::default(),
            continuity_request(&previous),
        )
        .unwrap();

        assert!(output.used_continuity);
        assert!(!output.regenerated);
        let a = find_node(&output.layout, "a");
        let b = find_node(&output.layout, "b");
        assert_eq!(a, find_node(&previous_layout, "a"));
        assert_eq!(b, find_node(&previous_layout, "b"));
        assert_eq!(
            find_edge(&output.layout, "ab"),
            find_edge(&previous_layout, "ab")
        );

        let c = find_node(&output.layout, "c");
        assert!(c.x > b.x, "new node should sit beside its host");
        assert_eq!(c.y, b.y);
        let bc = find_edge(&output.layout, "bc");
        assert_eq!(bc.points, vec![Point::new(b.x, b.y), Point::new(c.x, c.y)]);
        assert_eq!(bc.routing_kind, None);
        assert!(output.layout.graph_size.x >= c.x + c.width * 0.5);
    }

    #[test]
    fn new_element_placement_is_deterministic() {
        let previous = LayoutChunk::encode(&previous_layout()).unwrap();
        let first = layout_with_continuity(
            &GridEngine,
            &added_graph(),
            &LayoutEngineOptions::default(),
            continuity_request(&previous),
        )
        .unwrap();
        let second = layout_with_continuity(
            &GridEngine,
            &added_graph(),
            &LayoutEngineOptions::default(),
            continuity_request(&previous),
        )
        .unwrap();
        assert_eq!(first.layout, second.layout);
        assert!(first.chunk.equivalent(&second.chunk));
    }

    #[test]
    fn non_continuity_path_matches_fresh_and_reference() {
        let previous = LayoutChunk::encode(&previous_layout()).unwrap();
        let graph = added_graph();
        let options = LayoutEngineOptions::default();
        let fresh = run_layout_pipeline(&GridEngine, &graph, &options, None).unwrap();
        let reference = LayoutChunk::encode(&fresh).unwrap();
        let output = layout_with_continuity(
            &GridEngine,
            &graph,
            &options,
            ContinuityRequest {
                previous: Some(&previous),
                policy: IncrementalPolicy::Fresh,
                appended_bytes: 0,
                regenerate_threshold: None,
                reference: Some(&reference),
            },
        )
        .unwrap();
        assert!(!output.used_continuity);
        assert!(!output.regenerated);
        assert_eq!(output.layout, fresh);
        assert_eq!(output.reference_matches, Some(true));
        assert!(output.chunk.equivalent(&reference));

        let err = layout_with_continuity(
            &GridEngine,
            &graph,
            &options,
            ContinuityRequest {
                previous: Some(&previous),
                policy: IncrementalPolicy::Fresh,
                reference: Some(&LayoutChunk::encode(&previous_layout()).unwrap()),
                ..ContinuityRequest::default()
            },
        )
        .unwrap_err();
        assert!(err.to_string().contains("reference"));
    }

    #[test]
    fn delta_reports_added_and_unchanged_elements() {
        let previous = LayoutChunk::encode(&previous_layout()).unwrap();
        let output = layout_with_continuity(
            &GridEngine,
            &added_graph(),
            &LayoutEngineOptions::default(),
            continuity_request(&previous),
        )
        .unwrap();
        let node_delta = output
            .delta
            .elements
            .iter()
            .find(|element| element.kind == crate::ElementKind::Node && element.id == "a")
            .unwrap();
        assert!(node_delta.is_unchanged());
        let added = output
            .delta
            .elements
            .iter()
            .find(|element| element.kind == crate::ElementKind::Node && element.id == "c")
            .unwrap();
        assert!(added.added && !added.removed);
        assert!(output.delta.added().any(|element| element.id == "bc"));
        assert_eq!(output.delta.before_size, previous_layout().graph_size);
    }

    #[test]
    fn threshold_regeneration_restores_fresh_equality() {
        let previous = LayoutChunk::encode(&previous_layout()).unwrap();
        let graph = added_graph();
        let options = LayoutEngineOptions::default();
        let fresh = run_layout_pipeline(&GridEngine, &graph, &options, None).unwrap();
        let reference = LayoutChunk::encode(&fresh).unwrap();
        let output = layout_with_continuity(
            &GridEngine,
            &graph,
            &options,
            ContinuityRequest {
                previous: Some(&previous),
                policy: IncrementalPolicy::Continuity,
                appended_bytes: 512,
                regenerate_threshold: Some(512),
                reference: Some(&reference),
            },
        )
        .unwrap();
        assert!(output.regenerated);
        assert!(!output.used_continuity);
        assert_eq!(output.layout, fresh);
        assert!(output.chunk.equivalent(&reference));
        assert_eq!(output.reference_matches, Some(true));
    }

    #[test]
    fn sessions_isolate_continuity_state_and_clear_it_on_regenerate() {
        let model = |id: &str| {
            Module::new(vec![
                Operation::new("diagram.node").with_attr("id", Attr::str(id)),
            ])
        };
        let layout_a = LayoutChunk::encode(&previous_layout()).unwrap();
        let layout_b = LayoutChunk::encode(&LayoutResult::default()).unwrap();

        let mut a = Session::new();
        let mut b = Session::new();
        a.set_layout_chunk(Some(layout_a.clone()));
        b.set_layout_chunk(Some(layout_b.clone()));
        a.apply(&model("a")).unwrap();
        b.apply(&model("b")).unwrap();

        assert!(a.layout_chunk().unwrap().equivalent(&layout_a));
        assert!(b.layout_chunk().unwrap().equivalent(&layout_b));
        assert!(
            !a.layout_chunk()
                .unwrap()
                .equivalent(b.layout_chunk().unwrap())
        );

        a.regenerate().unwrap();
        assert!(a.layout_chunk().is_none());
        assert!(b.layout_chunk().is_some());
        assert_eq!(b.revision(), 1);
    }

    #[test]
    fn registry_policy_is_read_from_the_schema() {
        assert_eq!(
            IncrementalPolicy::for_algorithm("tala"),
            Some(IncrementalPolicy::Continuity)
        );
        assert_eq!(
            IncrementalPolicy::for_algorithm("dot"),
            Some(IncrementalPolicy::Fresh)
        );
        assert_eq!(IncrementalPolicy::for_algorithm("not-an-engine"), None);
        assert!(IncrementalPolicy::Continuity.is_continuity());
        assert!(!IncrementalPolicy::Fresh.is_continuity());
    }
}
