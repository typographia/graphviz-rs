//! Engine-independent deterministic tween pass (T-096, GOAL.md D-04).
//!
//! A tween takes two completed [`LayoutResult`]s (a "before" and an "after"
//! revision), a raw progress in `[0, 1]` and an easing specification.  It
//! aligns elements by id (nodes, edges, clusters), interpolates their geometry
//! and reports enter/exit records for elements that exist on only one side.
//!
//! The pass is a pure function of its inputs: no clocks, no engine knowledge,
//! no floating-point state, no external dependencies.  Element ids are aligned
//! deterministically (sorted by id within each element family), so the output
//! is bit-for-bit reproducible.
//!
//! Edge routes whose point counts (or shapes) differ are resampled by arc
//! length in a deterministic number of segments, capped at
//! [`MAX_RESAMPLE_SEGMENTS`] (64) so an interpolated route never grows without
//! bound.  Routes with matching point counts interpolate corresponding points
//! directly.
//!
//! [`LayoutResult`] deliberately carries no render channels, bezier control
//! metadata or engine policy (for example TALA's equal-sided shape resize
//! rule).  Those remain the calling engine's concern; this module only owns
//! the portable geometry.

use crate::delta::ElementKind;
use crate::layout_chunk::{LayoutChunk, LayoutChunkError};
use crate::layout_problem::{
    LayoutResult, LayoutSize, PlacedCluster, PlacedEdge, PlacedNode, Point,
};
use std::collections::BTreeMap;

/// Hard cap on the number of arc-length segments used when an edge route has
/// to be resampled.  A resampled route therefore has at most
/// `MAX_RESAMPLE_SEGMENTS + 1` points.
pub const MAX_RESAMPLE_SEGMENTS: usize = 64;

/// Fraction of the progress interval over which entering/exiting elements fade.
pub const ENTER_EXIT_FADE: f64 = 0.32;

/// Error from chunk-level tweening (decoding either input or encoding the
/// interpolated frame).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TweenChunkError(String);

impl TweenChunkError {
    pub fn message(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for TweenChunkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for TweenChunkError {}

impl From<LayoutChunkError> for TweenChunkError {
    fn from(error: LayoutChunkError) -> Self {
        TweenChunkError(error.to_string())
    }
}

/// Deterministic easing curve used for tween interpolation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Easing {
    /// Constant progress: `fraction(t) = t`.
    Linear,
    /// Rest-to-rest cubic curve used by d2 (`animation.EaseInOut`).
    #[default]
    EaseInOut,
}

impl Easing {
    /// Parse a textual easing name (`linear`, `ease-in-out`, `ease`, ...).
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "linear" => Some(Self::Linear),
            "ease-in-out" | "easeinout" | "ease_in_out" | "ease" => Some(Self::EaseInOut),
            _ => None,
        }
    }

    /// Canonical textual name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Linear => "linear",
            Self::EaseInOut => "ease-in-out",
        }
    }

    /// Eased fraction in `[0, 1]` for any progress value.  Non-finite progress
    /// (NaN, +/-inf) is folded to a finite endpoint so the result is always
    /// usable geometry.
    pub fn fraction(self, progress: f64) -> f64 {
        let t = sanitize_progress(progress);
        match self {
            Self::Linear => t,
            Self::EaseInOut => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    let u = 1.0 - t;
                    1.0 - 4.0 * u * u * u
                }
            }
        }
    }
}

/// Interpolate one scalar with the shared finite-geometry guard.
pub fn interpolate_value(a: f64, b: f64, u: f64) -> f64 {
    lerp(a, b, u)
}

/// Interpolate one point with the shared finite-geometry guard.
pub fn interpolate_point(a: Point, b: Point, u: f64) -> Point {
    lerp_point(a, b, u)
}

/// Interpolate a pair of box corners point-wise.
pub fn interpolate_box(a: (Point, Point), b: (Point, Point), u: f64) -> (Point, Point) {
    (lerp_point(a.0, b.0, u), lerp_point(a.1, b.1, u))
}

/// Interpolate optional label/anchor points: an absent side keeps the present
/// endpoint instead of fading to the origin.
pub fn interpolate_optional_point(a: Option<Point>, b: Option<Point>, u: f64) -> Option<Point> {
    lerp_opt_point(a, b, u)
}

/// Shared enter/exit fade opacity for a raw progress value.
pub fn enter_exit_opacity(progress: f64, easing: Easing, entering: bool) -> f64 {
    fade_alpha(progress, easing, entering)
}

/// Clamp progress into `[0, 1]`, folding NaN to the start of the interval.
pub fn sanitize_progress(progress: f64) -> f64 {
    if progress.is_nan() {
        0.0
    } else {
        progress.clamp(0.0, 1.0)
    }
}

fn lerp(a: f64, b: f64, u: f64) -> f64 {
    let v = a + (b - a) * u;
    if v.is_finite() {
        v
    } else if b.is_finite() {
        b
    } else if a.is_finite() {
        a
    } else {
        0.0
    }
}

fn lerp_point(a: Point, b: Point, u: f64) -> Point {
    Point::new(lerp(a.x, b.x, u), lerp(a.y, b.y, u))
}

fn lerp_opt_point(a: Option<Point>, b: Option<Point>, u: f64) -> Option<Point> {
    match (a, b) {
        (Some(a), Some(b)) => Some(lerp_point(a, b, u)),
        (Some(a), None) => Some(sanitize_point(a)),
        (None, Some(b)) => Some(sanitize_point(b)),
        (None, None) => None,
    }
}

fn sanitize_point(p: Point) -> Point {
    if p.is_finite() {
        p
    } else {
        Point::new(0.0, 0.0)
    }
}

fn sanitize_point_or(p: Point, fallback: Point) -> Point {
    if p.is_finite() {
        p
    } else {
        sanitize_point(fallback)
    }
}

fn lerp_size(a: Option<LayoutSize>, b: Option<LayoutSize>, u: f64) -> Option<LayoutSize> {
    match (a, b) {
        (Some(a), Some(b)) => Some(LayoutSize {
            width: lerp(a.width, b.width, u),
            height: lerp(a.height, b.height, u),
        }),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

/// Resample a polyline to exactly `segments + 1` points distributed evenly by
/// arc length.  Degenerate (zero-length / non-finite) input collapses to the
/// first point repeated, keeping the output length deterministic.
pub fn resample_polyline(points: &[Point], segments: usize) -> Vec<Point> {
    if points.is_empty() {
        return Vec::new();
    }
    if points.len() == 1 || segments == 0 {
        return vec![sanitize_point(points[0])];
    }
    let points: Vec<Point> = points.iter().copied().map(sanitize_point).collect();
    let mut lengths = Vec::with_capacity(points.len());
    lengths.push(0.0f64);
    for w in points.windows(2) {
        let d = ((w[1].x - w[0].x).powi(2) + (w[1].y - w[0].y).powi(2)).sqrt();
        lengths.push(lengths[lengths.len() - 1] + d);
    }
    let total = *lengths.last().unwrap_or(&0.0);
    if !total.is_finite() || total <= 1e-9 {
        return vec![points[0]; segments + 1];
    }
    let mut out = Vec::with_capacity(segments + 1);
    let mut seg = 0usize;
    for i in 0..=segments {
        let target = total * i as f64 / segments as f64;
        while seg + 1 < lengths.len() - 1 && lengths[seg + 1] < target {
            seg += 1;
        }
        let lo = lengths[seg];
        let hi = lengths[seg + 1];
        let u = if hi > lo {
            ((target - lo) / (hi - lo)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        out.push(lerp_point(points[seg], points[seg + 1], u));
    }
    out
}

/// Interpolate two routes, resampling by arc length when their point counts
/// differ.  The resample segment count is deterministic and never exceeds
/// [`MAX_RESAMPLE_SEGMENTS`].
pub fn interpolate_route(before: &[Point], after: &[Point], u: f64) -> Vec<Point> {
    match (before.is_empty(), after.is_empty()) {
        (true, true) => Vec::new(),
        (true, false) => after.iter().copied().map(sanitize_point).collect(),
        (false, true) => before.iter().copied().map(sanitize_point).collect(),
        (false, false) => {
            if before.len() == after.len() {
                before
                    .iter()
                    .zip(after.iter())
                    .map(|(&a, &b)| lerp_point(a, b, u))
                    .collect()
            } else {
                let longest = before.len().max(after.len());
                let segments = longest.saturating_sub(1).clamp(2, MAX_RESAMPLE_SEGMENTS);
                let a = resample_polyline(before, segments);
                let b = resample_polyline(after, segments);
                a.iter()
                    .zip(b.iter())
                    .map(|(&p, &q)| lerp_point(p, q, u))
                    .collect()
            }
        }
    }
}

/// Interpolated geometry plus provenance for one node.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeFrame {
    pub id: String,
    pub before: Option<PlacedNode>,
    pub after: Option<PlacedNode>,
    pub current: Option<PlacedNode>,
    pub entering: bool,
    pub exiting: bool,
    /// Fade/visibility alpha; `1.0` for elements present on both sides.
    pub opacity: f64,
}

/// Interpolated geometry plus provenance for one edge.
#[derive(Clone, Debug, PartialEq)]
pub struct EdgeFrame {
    pub id: String,
    pub before: Option<PlacedEdge>,
    pub after: Option<PlacedEdge>,
    pub current: Option<PlacedEdge>,
    pub entering: bool,
    pub exiting: bool,
    pub opacity: f64,
}

/// Interpolated geometry plus provenance for one cluster.
#[derive(Clone, Debug, PartialEq)]
pub struct ClusterFrame {
    pub id: String,
    pub before: Option<PlacedCluster>,
    pub after: Option<PlacedCluster>,
    pub current: Option<PlacedCluster>,
    pub entering: bool,
    pub exiting: bool,
    pub opacity: f64,
}

/// The complete interpolated frame for one progress sample.
///
/// Frames are ordered by element family (clusters, edges, nodes) and then by
/// id, which makes the output deterministic regardless of input ordering.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TweenFrame {
    pub progress: f64,
    pub eased: f64,
    pub graph_size: Point,
    pub clusters: Vec<ClusterFrame>,
    pub edges: Vec<EdgeFrame>,
    pub nodes: Vec<NodeFrame>,
}

impl TweenFrame {
    /// Entering element ids in `(kind, id)` order.
    pub fn entering(&self) -> Vec<(ElementKind, &str)> {
        let mut out = Vec::new();
        out.extend(
            self.clusters
                .iter()
                .filter(|f| f.entering)
                .map(|f| (ElementKind::Cluster, f.id.as_str())),
        );
        out.extend(
            self.edges
                .iter()
                .filter(|f| f.entering)
                .map(|f| (ElementKind::Edge, f.id.as_str())),
        );
        out.extend(
            self.nodes
                .iter()
                .filter(|f| f.entering)
                .map(|f| (ElementKind::Node, f.id.as_str())),
        );
        out
    }

    /// Exiting element ids in `(kind, id)` order.
    pub fn exiting(&self) -> Vec<(ElementKind, &str)> {
        let mut out = Vec::new();
        out.extend(
            self.clusters
                .iter()
                .filter(|f| f.exiting)
                .map(|f| (ElementKind::Cluster, f.id.as_str())),
        );
        out.extend(
            self.edges
                .iter()
                .filter(|f| f.exiting)
                .map(|f| (ElementKind::Edge, f.id.as_str())),
        );
        out.extend(
            self.nodes
                .iter()
                .filter(|f| f.exiting)
                .map(|f| (ElementKind::Node, f.id.as_str())),
        );
        out
    }

    /// Materialise the interpolated frame as a [`LayoutResult`].  Elements that
    /// only exist on one side keep the geometry recorded in their frame record
    /// (final geometry for entering elements, shrinking geometry for exiting
    /// ones).
    pub fn to_layout_result(&self) -> LayoutResult {
        let mut out = LayoutResult {
            graph_size: self.graph_size,
            ..LayoutResult::default()
        };
        for frame in &self.clusters {
            if let Some(cluster) = &frame.current {
                out.clusters.push(cluster.clone());
            }
        }
        for frame in &self.edges {
            if let Some(edge) = &frame.current {
                out.edges.push(edge.clone());
            }
        }
        for frame in &self.nodes {
            if let Some(node) = &frame.current {
                out.nodes.push(node.clone());
            }
        }
        out
    }
}

/// Deterministic entry/exit fade alpha for a given raw progress.
fn fade_alpha(progress: f64, easing: Easing, entering: bool) -> f64 {
    let p = sanitize_progress(progress);
    let t = if entering {
        (p / ENTER_EXIT_FADE).clamp(0.0, 1.0)
    } else {
        ((1.0 - p) / ENTER_EXIT_FADE).clamp(0.0, 1.0)
    };
    easing.fraction(t)
}

fn tween_node(before: &PlacedNode, after: &PlacedNode, u: f64) -> PlacedNode {
    let bc = Point::new(before.x, before.y);
    let ac = Point::new(after.x, after.y);
    let center = lerp_point(sanitize_point_or(bc, ac), sanitize_point_or(ac, bc), u);
    PlacedNode {
        id: after.id.clone(),
        x: center.x,
        y: center.y,
        width: lerp(before.width, after.width, u),
        height: lerp(before.height, after.height, u),
        xlabel_pos: lerp_opt_point(before.xlabel_pos, after.xlabel_pos, u),
        ports: after.ports.clone(),
    }
}

fn tween_edge(before: &PlacedEdge, after: &PlacedEdge, u: f64) -> PlacedEdge {
    PlacedEdge {
        id: after.id.clone(),
        points: interpolate_route(&before.points, &after.points, u),
        label_pos: lerp_opt_point(before.label_pos, after.label_pos, u),
        head_label_pos: lerp_opt_point(before.head_label_pos, after.head_label_pos, u),
        tail_label_pos: lerp_opt_point(before.tail_label_pos, after.tail_label_pos, u),
        xlabel_pos: lerp_opt_point(before.xlabel_pos, after.xlabel_pos, u),
        routing_kind: after.routing_kind.or(before.routing_kind),
        source_port: after
            .source_port
            .clone()
            .or_else(|| before.source_port.clone()),
        target_port: after
            .target_port
            .clone()
            .or_else(|| before.target_port.clone()),
    }
}

fn tween_cluster(before: &PlacedCluster, after: &PlacedCluster, u: f64) -> PlacedCluster {
    PlacedCluster {
        id: after.id.clone(),
        path: after.path.clone().or_else(|| before.path.clone()),
        x: lerp(before.x, after.x, u),
        y: lerp(before.y, after.y, u),
        width: lerp(before.width, after.width, u),
        height: lerp(before.height, after.height, u),
        label_pos: lerp_opt_point(before.label_pos, after.label_pos, u),
        label_size: lerp_size(before.label_size, after.label_size, u),
    }
}

/// Shrink an exiting node towards its own center (the portable `LayoutResult`
/// does not carry edge endpoints, so the incident-edge pivot used by TALA is
/// unavailable here).
fn exiting_node(node: &PlacedNode, scale: f64) -> PlacedNode {
    let mut out = node.clone();
    out.width *= scale;
    out.height *= scale;
    out
}

fn by_id<T>(items: &[T], id: impl Fn(&T) -> &str) -> BTreeMap<String, T>
where
    T: Clone,
{
    items
        .iter()
        .map(|item| (id(item).to_string(), item.clone()))
        .collect()
}

/// Interpolate geometry between two completed layouts.
///
/// * `before` / `after` are aligned by element id within each family.
/// * `progress` is clamped into `[0, 1]`; NaN folds to `0.0` and infinities to
///   the nearest endpoint.
/// * `easing` maps raw progress to the eased parameter used for geometry.
///
/// The returned [`TweenFrame`] carries the interpolated geometry for every
/// element plus explicit `entering` / `exiting` flags and fade opacity.
pub fn tween_layouts(
    before: &LayoutResult,
    after: &LayoutResult,
    progress: f64,
    easing: Easing,
) -> TweenFrame {
    let progress = sanitize_progress(progress);
    let u = easing.fraction(progress);
    let enter_alpha = fade_alpha(progress, easing, true);
    let exit_alpha = fade_alpha(progress, easing, false);
    let exit_scale = 0.32 + 0.68 * (1.0 - u);

    let before_nodes = by_id(&before.nodes, |n| n.id.as_str());
    let after_nodes = by_id(&after.nodes, |n| n.id.as_str());
    let before_edges = by_id(&before.edges, |e| e.id.as_str());
    let after_edges = by_id(&after.edges, |e| e.id.as_str());
    let before_clusters = by_id(&before.clusters, |c| c.id.as_str());
    let after_clusters = by_id(&after.clusters, |c| c.id.as_str());

    let mut nodes = Vec::new();
    for id in union_keys(&before_nodes, &after_nodes) {
        let before_node = before_nodes.get(&id);
        let after_node = after_nodes.get(&id);
        let (current, entering, exiting, opacity) = match (before_node, after_node) {
            (Some(b), Some(a)) => (Some(tween_node(b, a, u)), false, false, 1.0),
            (None, Some(a)) => (Some(a.clone()), true, false, enter_alpha),
            (Some(b), None) => (Some(exiting_node(b, exit_scale)), false, true, exit_alpha),
            (None, None) => (None, false, false, 1.0),
        };
        nodes.push(NodeFrame {
            id,
            before: before_node.cloned(),
            after: after_node.cloned(),
            current,
            entering,
            exiting,
            opacity,
        });
    }

    let mut edges = Vec::new();
    for id in union_keys(&before_edges, &after_edges) {
        let before_edge = before_edges.get(&id);
        let after_edge = after_edges.get(&id);
        let (current, entering, exiting, opacity) = match (before_edge, after_edge) {
            (Some(b), Some(a)) => (Some(tween_edge(b, a, u)), false, false, 1.0),
            (None, Some(a)) => (Some(a.clone()), true, false, enter_alpha),
            (Some(b), None) => (Some(b.clone()), false, true, exit_alpha),
            (None, None) => (None, false, false, 1.0),
        };
        edges.push(EdgeFrame {
            id,
            before: before_edge.cloned(),
            after: after_edge.cloned(),
            current,
            entering,
            exiting,
            opacity,
        });
    }

    let mut clusters = Vec::new();
    for id in union_keys(&before_clusters, &after_clusters) {
        let before_cluster = before_clusters.get(&id);
        let after_cluster = after_clusters.get(&id);
        let (current, entering, exiting, opacity) = match (before_cluster, after_cluster) {
            (Some(b), Some(a)) => (Some(tween_cluster(b, a, u)), false, false, 1.0),
            (None, Some(a)) => (Some(a.clone()), true, false, enter_alpha),
            (Some(b), None) => (Some(b.clone()), false, true, exit_alpha),
            (None, None) => (None, false, false, 1.0),
        };
        clusters.push(ClusterFrame {
            id,
            before: before_cluster.cloned(),
            after: after_cluster.cloned(),
            current,
            entering,
            exiting,
            opacity,
        });
    }

    TweenFrame {
        progress,
        eased: u,
        graph_size: lerp_point(
            sanitize_point_or(before.graph_size, after.graph_size),
            sanitize_point_or(after.graph_size, before.graph_size),
            u,
        ),
        clusters,
        edges,
        nodes,
    }
}

fn union_keys<T>(before: &BTreeMap<String, T>, after: &BTreeMap<String, T>) -> Vec<String> {
    let mut ids: Vec<String> = before.keys().chain(after.keys()).cloned().collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

impl TweenFrame {
    /// Encode the interpolated frame as a deterministic [`LayoutChunk`].
    pub fn to_layout_chunk(&self) -> Result<LayoutChunk, TweenChunkError> {
        self.to_layout_result()
            .to_layout_chunk()
            .map_err(Into::into)
    }
}

/// Tween two completed layout chunks directly (T-096): decode both, align by
/// element id, interpolate and re-encode the frame as a layout chunk.
///
/// Non-finite or out-of-range progress is sanitized by [`tween_layouts`].
pub fn tween_layout_chunks(
    before: &LayoutChunk,
    after: &LayoutChunk,
    progress: f64,
    easing: Easing,
) -> Result<LayoutChunk, TweenChunkError> {
    let before = before.decode()?;
    let after = after.decode()?;
    tween_layouts(&before, &after, progress, easing).to_layout_chunk()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    fn node(id: &str, x: f64, y: f64, w: f64, h: f64) -> PlacedNode {
        PlacedNode {
            id: id.to_string(),
            x,
            y,
            width: w,
            height: h,
            ..PlacedNode::default()
        }
    }

    fn edge(id: &str, points: Vec<Point>) -> PlacedEdge {
        PlacedEdge {
            id: id.to_string(),
            points,
            ..PlacedEdge::default()
        }
    }

    fn cluster(id: &str, x: f64, y: f64, w: f64, h: f64) -> PlacedCluster {
        PlacedCluster {
            id: id.to_string(),
            x,
            y,
            width: w,
            height: h,
            ..PlacedCluster::default()
        }
    }

    fn find_node<'a>(frame: &'a TweenFrame, id: &str) -> &'a NodeFrame {
        frame.nodes.iter().find(|n| n.id == id).expect("node frame")
    }

    fn find_edge<'a>(frame: &'a TweenFrame, id: &str) -> &'a EdgeFrame {
        frame.edges.iter().find(|e| e.id == id).expect("edge frame")
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-9
    }

    #[test]
    fn identical_layouts_are_unchanged_and_have_no_enter_exit() {
        let layout = LayoutResult {
            nodes: vec![node("a", 1.0, 2.0, 3.0, 4.0)],
            edges: vec![edge("e", vec![point(1.0, 2.0), point(3.0, 4.0)])],
            clusters: vec![cluster("c", 0.0, 0.0, 5.0, 5.0)],
            graph_size: point(10.0, 20.0),
        };
        for &progress in &[0.0, 0.5, 1.0] {
            let frame = tween_layouts(&layout, &layout, progress, Easing::Linear);
            assert_eq!(frame.to_layout_result(), layout);
            assert!(frame.entering().is_empty());
            assert!(frame.exiting().is_empty());
        }
    }

    #[test]
    fn node_move_and_resize_interpolate_linearly() {
        let before = LayoutResult {
            nodes: vec![node("a", 0.0, 0.0, 10.0, 10.0)],
            ..LayoutResult::default()
        };
        let after = LayoutResult {
            nodes: vec![node("a", 10.0, 20.0, 20.0, 30.0)],
            ..LayoutResult::default()
        };
        let frame = tween_layouts(&before, &after, 0.5, Easing::Linear);
        let a = find_node(&frame, "a");
        let current = a.current.as_ref().unwrap();
        assert!(close(current.x, 5.0) && close(current.y, 10.0));
        assert!(close(current.width, 15.0) && close(current.height, 20.0));
        assert!(!a.entering && !a.exiting);
        assert!(close(a.opacity, 1.0));
    }

    #[test]
    fn reroute_with_different_point_counts_resamples_by_arc_length() {
        let before = LayoutResult {
            edges: vec![edge(
                "e",
                vec![point(0.0, 0.0), point(10.0, 0.0), point(10.0, 10.0)],
            )],
            ..LayoutResult::default()
        };
        let after = LayoutResult {
            edges: vec![edge(
                "e",
                vec![point(0.0, 0.0), point(0.0, 10.0), point(10.0, 10.0)],
            )],
            ..LayoutResult::default()
        };
        let frame = tween_layouts(&before, &after, 0.5, Easing::Linear);
        let current = find_edge(&frame, "e").current.as_ref().unwrap();
        // Resampled to a deterministic, bounded point count.
        assert!(current.points.len() <= MAX_RESAMPLE_SEGMENTS + 1);
        assert!(current.points.len() > 2);
        for p in &current.points {
            assert!(p.is_finite());
        }
        // Deterministic repeated run.
        let again = tween_layouts(&before, &after, 0.5, Easing::Linear);
        assert_eq!(frame, again);
        // Endpoints stay at the held route endpoints.
        assert_eq!(current.points.first().copied(), Some(point(0.0, 0.0)));
        assert_eq!(current.points.last().copied(), Some(point(10.0, 10.0)));
    }

    #[test]
    fn equal_point_counts_interpolate_corresponding_points() {
        let before = LayoutResult {
            edges: vec![edge("e", vec![point(0.0, 0.0), point(4.0, 0.0)])],
            ..LayoutResult::default()
        };
        let after = LayoutResult {
            edges: vec![edge("e", vec![point(2.0, 2.0), point(8.0, 4.0)])],
            ..LayoutResult::default()
        };
        let frame = tween_layouts(&before, &after, 0.5, Easing::Linear);
        let current = find_edge(&frame, "e").current.as_ref().unwrap();
        assert_eq!(current.points, vec![point(1.0, 1.0), point(6.0, 2.0)]);
    }

    #[test]
    fn add_and_remove_produce_enter_exit_records() {
        let before = LayoutResult {
            nodes: vec![
                node("keep", 0.0, 0.0, 1.0, 1.0),
                node("gone", 5.0, 5.0, 2.0, 2.0),
            ],
            edges: vec![
                edge("keep-e", vec![point(0.0, 0.0), point(1.0, 1.0)]),
                edge("gone-e", vec![point(5.0, 5.0), point(6.0, 6.0)]),
            ],
            clusters: vec![cluster("gone-c", 1.0, 1.0, 2.0, 2.0)],
            ..LayoutResult::default()
        };
        let after = LayoutResult {
            nodes: vec![
                node("keep", 0.0, 0.0, 1.0, 1.0),
                node("new", 8.0, 8.0, 3.0, 3.0),
            ],
            edges: vec![
                edge("keep-e", vec![point(0.0, 0.0), point(1.0, 1.0)]),
                edge("new-e", vec![point(8.0, 8.0), point(9.0, 9.0)]),
            ],
            clusters: vec![cluster("new-c", 4.0, 4.0, 2.0, 2.0)],
            ..LayoutResult::default()
        };
        let frame = tween_layouts(&before, &after, 0.5, Easing::Linear);

        let entering: Vec<(&str, &str)> = frame
            .entering()
            .iter()
            .map(|(k, id)| (kestr(*k), *id))
            .collect();
        let exiting: Vec<(&str, &str)> = frame
            .exiting()
            .iter()
            .map(|(k, id)| (kestr(*k), *id))
            .collect();
        assert_eq!(
            entering,
            vec![("cluster", "new-c"), ("edge", "new-e"), ("node", "new")]
        );
        assert_eq!(
            exiting,
            vec![("cluster", "gone-c"), ("edge", "gone-e"), ("node", "gone")]
        );

        let new = find_node(&frame, "new");
        assert!(new.entering);
        assert_eq!(new.current.as_ref().unwrap().x, 8.0);
        let gone = find_node(&frame, "gone");
        assert!(gone.exiting);
        // Exiting geometry shrinks towards the node centre.
        let shrunken = gone.current.as_ref().unwrap();
        assert!(shrunken.width < 2.0 && shrunken.height < 2.0);
        // Exit opacity fades over the last fade interval.
        let late = tween_layouts(&before, &after, 0.85, Easing::Linear);
        assert!(find_node(&late, "gone").opacity < gone.opacity);

        // Entering opacity is at full alpha at the held endpoint.
        let at_end = tween_layouts(&before, &after, 1.0, Easing::EaseInOut);
        assert!(close(find_node(&at_end, "new").opacity, 1.0));
        let at_start = tween_layouts(&before, &after, 0.0, Easing::EaseInOut);
        assert!(close(find_node(&at_start, "gone").opacity, 1.0));
    }

    fn kestr(kind: ElementKind) -> &'static str {
        match kind {
            ElementKind::Cluster => "cluster",
            ElementKind::Edge => "edge",
            ElementKind::Node => "node",
        }
    }

    #[test]
    fn easing_endpoints_and_clamping_are_stable() {
        let before = LayoutResult {
            nodes: vec![node("a", 0.0, 0.0, 1.0, 1.0)],
            ..LayoutResult::default()
        };
        let after = LayoutResult {
            nodes: vec![node("a", 10.0, 0.0, 1.0, 1.0)],
            ..LayoutResult::default()
        };
        for easing in [Easing::Linear, Easing::EaseInOut] {
            let at0 = tween_layouts(&before, &after, 0.0, easing);
            assert_eq!(find_node(&at0, "a").current.as_ref().unwrap().x, 0.0);
            let at1 = tween_layouts(&before, &after, 1.0, easing);
            assert_eq!(find_node(&at1, "a").current.as_ref().unwrap().x, 10.0);
        }
        // EaseInOut(0.25) = 1/16, so it covers less than linear at the same raw progress.
        let linear = tween_layouts(&before, &after, 0.25, Easing::Linear);
        let eased = tween_layouts(&before, &after, 0.25, Easing::EaseInOut);
        let lx = find_node(&linear, "a").current.as_ref().unwrap().x;
        let ex = find_node(&eased, "a").current.as_ref().unwrap().x;
        assert!(close(lx, 2.5));
        assert!(close(ex, 10.0 / 16.0));
        // Out-of-range progress is clamped rather than rejected.
        let clamped_low = tween_layouts(&before, &after, -5.0, Easing::Linear);
        assert_eq!(
            find_node(&clamped_low, "a").current.as_ref().unwrap().x,
            0.0
        );
        let clamped_high = tween_layouts(&before, &after, 5.0, Easing::Linear);
        assert_eq!(
            find_node(&clamped_high, "a").current.as_ref().unwrap().x,
            10.0
        );
        let nan = tween_layouts(&before, &after, f64::NAN, Easing::Linear);
        assert_eq!(nan.progress, 0.0);
    }

    #[test]
    fn non_finite_geometry_is_guarded() {
        let before = LayoutResult {
            nodes: vec![node("bad", f64::NAN, 0.0, f64::INFINITY, 1.0)],
            ..LayoutResult::default()
        };
        let after = LayoutResult {
            nodes: vec![node("bad", 5.0, 5.0, 2.0, 2.0)],
            ..LayoutResult::default()
        };
        let frame = tween_layouts(&before, &after, 0.5, Easing::Linear);
        let current = find_node(&frame, "bad").current.as_ref().unwrap();
        assert!(current.x.is_finite() && current.y.is_finite());
        assert!(current.width.is_finite() && current.height.is_finite());
    }

    #[test]
    fn determinism_independent_of_element_input_order() {
        let a = LayoutResult {
            nodes: vec![node("a", 0.0, 0.0, 1.0, 1.0), node("b", 2.0, 2.0, 1.0, 1.0)],
            edges: vec![edge("e1", vec![point(0.0, 0.0), point(1.0, 1.0)])],
            ..LayoutResult::default()
        };
        let b = LayoutResult {
            nodes: vec![node("b", 4.0, 4.0, 2.0, 2.0), node("a", 1.0, 1.0, 3.0, 3.0)],
            edges: vec![edge("e1", vec![point(1.0, 1.0), point(2.0, 2.0)])],
            ..LayoutResult::default()
        };
        let frame = tween_layouts(&a, &b, 0.5, Easing::EaseInOut);
        let ids: Vec<&str> = frame.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids, vec!["a", "b"], "frames are sorted by id");
        let again = tween_layouts(&a, &b, 0.5, Easing::EaseInOut);
        assert_eq!(frame, again);
    }

    #[test]
    fn cluster_boxes_and_labels_interpolate() {
        let mut before = cluster("c", 0.0, 0.0, 10.0, 10.0);
        before.label_pos = Some(point(1.0, 1.0));
        before.label_size = Some(LayoutSize {
            width: 2.0,
            height: 1.0,
        });
        let mut after = cluster("c", 10.0, 10.0, 20.0, 20.0);
        after.label_pos = Some(point(5.0, 5.0));
        after.label_size = Some(LayoutSize {
            width: 4.0,
            height: 3.0,
        });
        let frame = tween_layouts(
            &LayoutResult {
                clusters: vec![before],
                ..LayoutResult::default()
            },
            &LayoutResult {
                clusters: vec![after],
                ..LayoutResult::default()
            },
            0.5,
            Easing::Linear,
        );
        let current = &frame.clusters[0].current.as_ref().unwrap();
        assert!(close(current.x, 5.0) && close(current.y, 5.0));
        assert!(close(current.width, 15.0) && close(current.height, 15.0));
        assert_eq!(current.label_pos, Some(point(3.0, 3.0)));
        let size = current.label_size.unwrap();
        assert!(close(size.width, 3.0) && close(size.height, 2.0));
    }

    #[test]
    fn layout_chunk_tween_roundtrips_the_frame() {
        let before = LayoutResult {
            nodes: vec![node("a", 0.0, 0.0, 10.0, 10.0)],
            edges: vec![],
            ..LayoutResult::default()
        };
        let after = LayoutResult {
            nodes: vec![node("a", 20.0, 10.0, 20.0, 30.0)],
            edges: vec![],
            ..LayoutResult::default()
        };
        let before_chunk = LayoutChunk::encode(&before).expect("before chunk");
        let after_chunk = LayoutChunk::encode(&after).expect("after chunk");
        let frame = tween_layouts(&before, &after, 0.5, Easing::Linear);
        let chunk = tween_layout_chunks(&before_chunk, &after_chunk, 0.5, Easing::Linear)
            .expect("tween chunks");
        assert!(chunk.byte_len() > 0);
        let decoded = chunk.decode().expect("decode tween chunk");
        assert_eq!(decoded.nodes.len(), 1);
        assert!(close(
            decoded.nodes[0].x,
            frame.to_layout_result().nodes[0].x
        ));
        assert!(close(decoded.nodes[0].width, 15.0));
        assert_eq!(
            chunk.chunks().len(),
            before_chunk.chunks().len(),
            "tweened chunk keeps the fixed layout chunk layout"
        );
    }

    #[test]
    fn shared_interpolation_primitives_guard_non_finite_values() {
        assert_eq!(interpolate_value(2.0, 6.0, 0.25), 3.0);
        let p = interpolate_point(Point::new(0.0, 0.0), Point::new(4.0, 8.0), 0.5);
        assert_eq!((p.x, p.y), (2.0, 4.0));
        let boxed = interpolate_box(
            (Point::new(0.0, 0.0), Point::new(2.0, 2.0)),
            (Point::new(2.0, 4.0), Point::new(6.0, 8.0)),
            0.5,
        );
        assert_eq!(
            (boxed.0.x, boxed.0.y, boxed.1.x, boxed.1.y),
            (1.0, 2.0, 4.0, 5.0)
        );
        assert_eq!(
            interpolate_optional_point(Some(Point::new(1.0, 1.0)), None, 0.5),
            Some(Point::new(1.0, 1.0))
        );
        let guarded = interpolate_value(f64::NAN, 5.0, 0.5);
        assert!(guarded.is_finite());
        assert!((enter_exit_opacity(0.16, Easing::Linear, true) - 0.5).abs() < 1e-12);
        assert!((enter_exit_opacity(0.84, Easing::Linear, false) - 0.5).abs() < 1e-12);
    }
}
