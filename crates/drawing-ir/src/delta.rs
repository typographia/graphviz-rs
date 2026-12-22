//! Engine-independent layout delta (T-095, GOAL.md D-04).
//!
//! A delta aligns two completed [`LayoutResult`]s by element identity and
//! reports, per node/edge/cluster, whether it was added, removed, moved,
//! resized or rerouted, together with its before/after geometry.  It is a
//! pure function of the two layout results: no engine knowledge, no clocks,
//! deterministic ordering (kind, then id).

use crate::layout_problem::{LayoutResult, PlacedCluster, PlacedEdge, PlacedNode, Point};
use std::collections::BTreeMap;

/// Element family, ordered so the delta is deterministic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ElementKind {
    Cluster,
    Edge,
    Node,
}

/// Geometry snapshot for one element.
#[derive(Clone, Debug, PartialEq)]
pub enum ElementGeometry {
    Node {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    },
    Edge {
        points: Vec<Point>,
        label_pos: Option<Point>,
        head_label_pos: Option<Point>,
        tail_label_pos: Option<Point>,
        xlabel_pos: Option<Point>,
    },
    Cluster {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        label_pos: Option<Point>,
    },
}

impl ElementGeometry {
    fn node(node: &PlacedNode) -> ElementGeometry {
        ElementGeometry::Node {
            x: node.x,
            y: node.y,
            width: node.width,
            height: node.height,
        }
    }

    fn edge(edge: &PlacedEdge) -> ElementGeometry {
        ElementGeometry::Edge {
            points: edge.points.clone(),
            label_pos: edge.label_pos,
            head_label_pos: edge.head_label_pos,
            tail_label_pos: edge.tail_label_pos,
            xlabel_pos: edge.xlabel_pos,
        }
    }

    fn cluster(cluster: &PlacedCluster) -> ElementGeometry {
        ElementGeometry::Cluster {
            x: cluster.x,
            y: cluster.y,
            width: cluster.width,
            height: cluster.height,
            label_pos: cluster.label_pos,
        }
    }
}

/// Per-element change record.  `moved`/`resized`/`rerouted` may co-occur.
#[derive(Clone, Debug, PartialEq)]
pub struct ElementDelta {
    pub kind: ElementKind,
    pub id: String,
    pub added: bool,
    pub removed: bool,
    pub moved: bool,
    pub resized: bool,
    pub rerouted: bool,
    pub before: Option<ElementGeometry>,
    pub after: Option<ElementGeometry>,
}

impl ElementDelta {
    pub fn is_unchanged(&self) -> bool {
        !self.added && !self.removed && !self.moved && !self.resized && !self.rerouted
    }
}

/// Complete layout delta for two revisions.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayoutDelta {
    pub before_size: Point,
    pub after_size: Point,
    pub elements: Vec<ElementDelta>,
}

impl LayoutDelta {
    /// Align two layout results by element id.  Unchanged elements are kept in
    /// the result with every flag false so consumers can reuse their geometry.
    pub fn compute(before: &LayoutResult, after: &LayoutResult) -> LayoutDelta {
        let mut elements = Vec::new();
        collect(
            ElementKind::Cluster,
            before.clusters.iter().map(|c| (c.id.as_str(), c)),
            after.clusters.iter().map(|c| (c.id.as_str(), c)),
            ElementGeometry::cluster,
            &mut elements,
        );
        collect(
            ElementKind::Edge,
            before.edges.iter().map(|e| (e.id.as_str(), e)),
            after.edges.iter().map(|e| (e.id.as_str(), e)),
            ElementGeometry::edge,
            &mut elements,
        );
        collect(
            ElementKind::Node,
            before.nodes.iter().map(|n| (n.id.as_str(), n)),
            after.nodes.iter().map(|n| (n.id.as_str(), n)),
            ElementGeometry::node,
            &mut elements,
        );
        LayoutDelta {
            before_size: before.graph_size,
            after_size: after.graph_size,
            elements,
        }
    }

    pub fn added(&self) -> impl Iterator<Item = &ElementDelta> {
        self.elements.iter().filter(|e| e.added)
    }

    pub fn removed(&self) -> impl Iterator<Item = &ElementDelta> {
        self.elements.iter().filter(|e| e.removed)
    }

    pub fn changed(&self) -> impl Iterator<Item = &ElementDelta> {
        self.elements.iter().filter(|e| !e.is_unchanged())
    }

    pub fn is_empty(&self) -> bool {
        self.elements.iter().all(ElementDelta::is_unchanged)
    }
}

fn collect<'a, T: 'a>(
    kind: ElementKind,
    before: impl Iterator<Item = (&'a str, &'a T)>,
    after: impl Iterator<Item = (&'a str, &'a T)>,
    geometry: impl Fn(&T) -> ElementGeometry,
    out: &mut Vec<ElementDelta>,
) {
    let before: BTreeMap<&str, ElementGeometry> =
        before.map(|(id, item)| (id, geometry(item))).collect();
    let after: BTreeMap<&str, ElementGeometry> =
        after.map(|(id, item)| (id, geometry(item))).collect();
    let mut ids: Vec<&str> = before.keys().chain(after.keys()).copied().collect();
    ids.sort_unstable();
    ids.dedup();
    for id in ids {
        let old = before.get(id);
        let new = after.get(id);
        let (added, removed) = (old.is_none(), new.is_none());
        let (moved, resized, rerouted) = match (old, new) {
            (Some(old), Some(new)) => compare(old, new),
            _ => (false, false, false),
        };
        out.push(ElementDelta {
            kind,
            id: id.to_string(),
            added,
            removed,
            moved,
            resized,
            rerouted,
            before: old.cloned(),
            after: new.cloned(),
        });
    }
}

fn compare(old: &ElementGeometry, new: &ElementGeometry) -> (bool, bool, bool) {
    match (old, new) {
        (
            ElementGeometry::Node {
                x: ox,
                y: oy,
                width: ow,
                height: oh,
            },
            ElementGeometry::Node {
                x: nx,
                y: ny,
                width: nw,
                height: nh,
            },
        ) => (ox != nx || oy != ny, ow != nw || oh != nh, false),
        (
            ElementGeometry::Cluster {
                x: ox,
                y: oy,
                width: ow,
                height: oh,
                label_pos: ol,
            },
            ElementGeometry::Cluster {
                x: nx,
                y: ny,
                width: nw,
                height: nh,
                label_pos: nl,
            },
        ) => (
            ox != nx || oy != ny || ol != nl,
            ow != nw || oh != nh,
            false,
        ),
        (
            ElementGeometry::Edge {
                points: op,
                label_pos: ol,
                head_label_pos: ohl,
                tail_label_pos: otl,
                xlabel_pos: oxl,
            },
            ElementGeometry::Edge {
                points: np,
                label_pos: nl,
                head_label_pos: nhl,
                tail_label_pos: ntl,
                xlabel_pos: nxl,
            },
        ) => (
            ol != nl || ohl != nhl || otl != ntl || oxl != nxl,
            false,
            op != np,
        ),
        _ => (false, false, false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout_problem::{LayoutResult, PlacedCluster, PlacedEdge, PlacedNode, Point};

    fn node(id: &str, x: f64, y: f64, w: f64, h: f64) -> PlacedNode {
        PlacedNode {
            id: id.to_string(),
            x,
            y,
            width: w,
            height: h,
            xlabel_pos: None,
            ports: Vec::new(),
        }
    }

    fn edge(id: &str, points: Vec<Point>) -> PlacedEdge {
        PlacedEdge {
            id: id.to_string(),
            points,
            ..PlacedEdge::default()
        }
    }

    #[test]
    fn delta_reports_moves_resizes_reroutes_adds_removes() {
        let before = LayoutResult {
            nodes: vec![
                node("a", 0.0, 0.0, 10.0, 10.0),
                node("b", 20.0, 0.0, 10.0, 10.0),
            ],
            edges: vec![edge(
                "e1",
                vec![Point::new(0.0, 0.0), Point::new(20.0, 0.0)],
            )],
            clusters: vec![PlacedCluster {
                id: "c".to_string(),
                x: 0.0,
                y: 0.0,
                width: 30.0,
                height: 10.0,
                ..PlacedCluster::default()
            }],
            graph_size: Point::new(30.0, 10.0),
        };
        let after = LayoutResult {
            nodes: vec![
                node("a", 0.0, 0.0, 10.0, 10.0),
                node("b", 25.0, 5.0, 10.0, 12.0),
                node("c", 40.0, 0.0, 5.0, 5.0),
            ],
            edges: vec![edge(
                "e1",
                vec![Point::new(0.0, 0.0), Point::new(25.0, 5.0)],
            )],
            clusters: Vec::new(),
            graph_size: Point::new(45.0, 17.0),
        };
        let delta = LayoutDelta::compute(&before, &after);
        assert_eq!(delta.before_size, Point::new(30.0, 10.0));
        assert_eq!(delta.after_size, Point::new(45.0, 17.0));
        let find = |kind: ElementKind, id: &str| {
            delta
                .elements
                .iter()
                .find(|e| e.kind == kind && e.id == id)
                .unwrap()
        };
        assert!(find(ElementKind::Node, "a").is_unchanged());
        let b = find(ElementKind::Node, "b");
        assert!(b.moved && b.resized && !b.rerouted);
        assert!(find(ElementKind::Node, "c").added);
        let removed = find(ElementKind::Cluster, "c");
        assert!(removed.removed && removed.before.is_some() && removed.after.is_none());
        let e1 = find(ElementKind::Edge, "e1");
        assert!(e1.rerouted && !e1.moved);
        assert_eq!(delta.added().count(), 1);
        assert_eq!(delta.removed().count(), 1);
        assert_eq!(delta.changed().count(), 4);
        assert!(!delta.is_empty());
    }

    #[test]
    fn identical_layouts_produce_an_empty_delta() {
        let layout = LayoutResult {
            nodes: vec![node("a", 1.0, 2.0, 3.0, 4.0)],
            edges: vec![edge("e", vec![Point::new(1.0, 2.0), Point::new(3.0, 4.0)])],
            clusters: vec![PlacedCluster {
                id: "c".to_string(),
                x: 0.0,
                y: 0.0,
                width: 5.0,
                height: 6.0,
                ..PlacedCluster::default()
            }],
            graph_size: Point::new(5.0, 6.0),
        };
        let delta = LayoutDelta::compute(&layout, &layout);
        assert!(delta.is_empty());
        assert_eq!(delta.changed().count(), 0);
        assert_eq!(delta.elements.len(), 3);
    }
}
