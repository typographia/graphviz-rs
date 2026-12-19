//! Per-run content-addressed memo for spline routing and label placement (T-102).
//!
//! This follows the same contract as
//! [`crate::common::shape::memo::ShapeGeometryMemo`]: one memo belongs to one
//! pipeline/run, owns its maps, and never consults clocks, randomness or
//! process-global state.  A caller must not share an instance across layout
//! runs.
//!
//! # Keys
//!
//! Keys snapshot every value that can change the result, plus conservative
//! provenance so two call sites that happen to share geometry cannot
//! accidentally share a cached value:
//!
//! * [`SplineRouteKey`]: tail/head endpoint points, endpoint node ids and
//!   orders, endpoint [`Port`]s (point, theta, base point, side, clip/defined/
//!   dyna/constrained/order/name), the control polygon, the routing kind
//!   (spline vs polyline) and a [`StyleKey`] of geometry-affecting edge
//!   attributes (`penwidth`, `arrowsize`, `arrowhead`, `arrowtail`, `dir`,
//!   `style`, colours, label/font attributes, ...).  The routing routines we
//!   integrate today only read the geometric fields; the remaining fields are
//!   deliberately over-keyed so later call sites cannot under-key by mistake.
//! * [`LabelPlacementKey`]: placement kind, `pos_flag`, bounding box, label
//!   dimensions/space, graph border arguments and label text/HTML flag/font
//!   name/size/colour.
//!
//! Floats are keyed by their IEEE-754 bit patterns.  `-0.0` is canonicalised
//! to `+0.0`, matching the T-101 shape memo.  NaN and infinities are *not*
//! cached: a key containing a non-finite value bypasses the memo and calls the
//! direct routine every time, so a poisoned value can never be replayed from a
//! cache.
//!
//! # Failure results
//!
//! The spline router reports failure by returning an empty point list while
//! recording diagnostics through the caller's context.  Empty results are
//! therefore computed but never stored, so repeated identical failures still
//! emit the same diagnostics.  Successful results are at least two points.

use crate::cgraph::model::{Graph, Pt};
use crate::common::shape::Port;
use crate::common::shape::memo::AttrSnapshot;
use crate::common::shape::text::TextLabel;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

fn float_bits(value: f64) -> u64 {
    if value == 0.0 {
        0f64.to_bits()
    } else {
        value.to_bits()
    }
}

/// One coordinate pair keyed by IEEE-754 bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PointKey {
    pub x: u64,
    pub y: u64,
}

impl PointKey {
    pub fn new(point: Pt) -> Self {
        Self {
            x: float_bits(point.0),
            y: float_bits(point.1),
        }
    }

    pub fn point(self) -> Pt {
        (f64::from_bits(self.x), f64::from_bits(self.y))
    }

    pub fn is_finite(self) -> bool {
        self.point().0.is_finite() && self.point().1.is_finite()
    }
}

/// Base point of an endpoint port.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PortBaseKey {
    pub a: PointKey,
    pub b: PointKey,
}

/// A complete [`Port`] snapshot used as part of an endpoint key.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PortKey {
    pub p: PointKey,
    pub theta: u64,
    pub bp: Option<PortBaseKey>,
    pub side: u8,
    pub clip: bool,
    pub defined: bool,
    pub dyna: bool,
    pub constrained: bool,
    pub order: u8,
    pub name: Option<String>,
}

impl PortKey {
    pub fn new(port: &Port) -> Self {
        Self {
            p: PointKey::new(port.p),
            theta: float_bits(port.theta),
            bp: port.bp.map(|(a, b)| PortBaseKey {
                a: PointKey::new(a),
                b: PointKey::new(b),
            }),
            side: port.side,
            clip: port.clip,
            defined: port.defined,
            dyna: port.dyna,
            constrained: port.constrained,
            order: port.order,
            name: port.name.clone(),
        }
    }

    fn is_finite(&self) -> bool {
        self.p.is_finite()
            && f64::from_bits(self.theta).is_finite()
            && self
                .bp
                .is_none_or(|bp| bp.a.is_finite() && bp.b.is_finite())
    }
}

/// One edge endpoint: its resolved point plus routing provenance.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EndpointKey {
    pub point: PointKey,
    pub node: usize,
    pub order: i32,
    pub port: PortKey,
}

impl EndpointKey {
    pub fn new(point: Pt, node: usize, order: i32, port: &Port) -> Self {
        Self {
            point: PointKey::new(point),
            node,
            order,
            port: PortKey::new(port),
        }
    }

    fn is_finite(&self) -> bool {
        self.point.is_finite() && self.port.is_finite()
    }
}

/// Routing kind passed to the pure router.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RoutingKind {
    Spline,
    Polyline,
}

/// Geometry-affecting edge attributes, resolved through graph defaults.
///
/// Values are sorted by attribute name, so declaration/insertion order cannot
/// influence the key.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StyleKey {
    pub attrs: Vec<AttrSnapshot>,
}

impl StyleKey {
    /// Attributes that can influence edge geometry or the clip/arrow stage
    /// that follows routing.  The set is intentionally broader than the pure
    /// router needs today.
    pub const GEOMETRY_ATTRS: &'static [&'static str] = &[
        "arrowhead",
        "arrowsize",
        "arrowtail",
        "color",
        "dir",
        "fillcolor",
        "fontcolor",
        "fontname",
        "fontsize",
        "label",
        "len",
        "penwidth",
        "style",
        "weight",
    ];

    pub fn empty() -> Self {
        Self::default()
    }

    /// Snapshot the effective geometry attributes of graph edge `edge`.
    pub fn from_graph_edge(graph: &Graph, edge: usize) -> Self {
        if graph.edges.get(edge).is_none() {
            return Self::default();
        }
        let mut attrs = Vec::new();
        for name in Self::GEOMETRY_ATTRS {
            if let Some(value) = graph.edge_attr(&[], edge, name) {
                attrs.push(AttrSnapshot {
                    name: (*name).to_string(),
                    value: value.to_string(),
                    html: false,
                });
            }
        }
        attrs.sort();
        Self { attrs }
    }
}

/// Key for one pure spline/polyline routing result.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SplineRouteKey {
    pub tail: EndpointKey,
    pub head: EndpointKey,
    pub control: Vec<PointKey>,
    pub routing: RoutingKind,
    pub style: StyleKey,
}

impl SplineRouteKey {
    pub fn new(
        tail: EndpointKey,
        head: EndpointKey,
        control: impl IntoIterator<Item = Pt>,
        routing: RoutingKind,
        style: StyleKey,
    ) -> Self {
        Self {
            tail,
            head,
            control: control.into_iter().map(PointKey::new).collect(),
            routing,
            style,
        }
    }

    /// True when every geometric field can be cached.
    pub fn is_finite(&self) -> bool {
        self.tail.is_finite() && self.head.is_finite() && self.control.iter().all(|p| p.is_finite())
    }
}

/// Which pure label-position helper produced a result.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LabelPlacementKind {
    Cluster,
    Root,
    Graph,
    FlipGraph,
}

/// Key for one pure label-position result.
///
/// The placement helpers themselves only read `pos_flag`, the bounding box,
/// the label dimensions and (for graph labels) the border points.  The label
/// text/font fields are included so a future placement step that consults the
/// text cannot silently reuse a position computed for a different label.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LabelPlacementKey {
    pub kind: LabelPlacementKind,
    pub pos_flag: u8,
    pub bb_ll: PointKey,
    pub bb_ur: PointKey,
    pub dimen: (u64, u64),
    pub border_a: PointKey,
    pub border_b: PointKey,
    pub label_text: String,
    pub label_html: bool,
    pub label_fontname: String,
    pub label_fontsize_bits: u64,
    pub label_fontcolor: String,
    pub label_dimen: (u64, u64),
    pub label_space: (u64, u64),
}

impl LabelPlacementKey {
    pub fn new(
        kind: LabelPlacementKind,
        pos_flag: u8,
        bb: (Pt, Pt),
        dimen: Pt,
        border_a: Pt,
        border_b: Pt,
        label: &TextLabel,
    ) -> Self {
        Self {
            kind,
            pos_flag,
            bb_ll: PointKey::new(bb.0),
            bb_ur: PointKey::new(bb.1),
            dimen: (float_bits(dimen.0), float_bits(dimen.1)),
            border_a: PointKey::new(border_a),
            border_b: PointKey::new(border_b),
            label_text: label.text.clone(),
            label_html: label.html,
            label_fontname: label.fontname.clone(),
            label_fontsize_bits: float_bits(label.fontsize),
            label_fontcolor: label.fontcolor.clone(),
            label_dimen: (float_bits(label.dimen.0), float_bits(label.dimen.1)),
            label_space: (float_bits(label.space.0), float_bits(label.space.1)),
        }
    }

    pub fn is_finite(&self) -> bool {
        self.bb_ll.is_finite()
            && self.bb_ur.is_finite()
            && f64::from_bits(self.dimen.0).is_finite()
            && f64::from_bits(self.dimen.1).is_finite()
            && self.border_a.is_finite()
            && self.border_b.is_finite()
            && f64::from_bits(self.label_fontsize_bits).is_finite()
            && f64::from_bits(self.label_dimen.0).is_finite()
            && f64::from_bits(self.label_dimen.1).is_finite()
            && f64::from_bits(self.label_space.0).is_finite()
            && f64::from_bits(self.label_space.1).is_finite()
    }
}

/// Per-run content-addressed memo for spline routing and label placement.
///
/// Cheap to create; keep one alive for a layout pass (for `dot`, the
/// `SplineInfoTbl` owns it) and drop it with that pass.
#[derive(Clone, Default)]
pub struct SplineLabelMemo {
    splines: RefCell<BTreeMap<SplineRouteKey, Vec<Pt>>>,
    labels: RefCell<BTreeMap<LabelPlacementKey, Pt>>,
    spline_hits: Cell<u64>,
    spline_misses: Cell<u64>,
    spline_bypasses: Cell<u64>,
    label_hits: Cell<u64>,
    label_misses: Cell<u64>,
    label_bypasses: Cell<u64>,
}

impl SplineLabelMemo {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn spline_hits(&self) -> u64 {
        self.spline_hits.get()
    }

    pub fn spline_misses(&self) -> u64 {
        self.spline_misses.get()
    }

    /// Calls that skipped the memo because the key was not finite.
    pub fn spline_bypasses(&self) -> u64 {
        self.spline_bypasses.get()
    }

    pub fn label_hits(&self) -> u64 {
        self.label_hits.get()
    }

    pub fn label_misses(&self) -> u64 {
        self.label_misses.get()
    }

    /// Calls that skipped the memo because the key was not finite.
    pub fn label_bypasses(&self) -> u64 {
        self.label_bypasses.get()
    }

    pub fn len(&self) -> usize {
        self.splines.borrow().len() + self.labels.borrow().len()
    }

    pub fn is_empty(&self) -> bool {
        self.splines.borrow().is_empty() && self.labels.borrow().is_empty()
    }

    pub fn clear(&self) {
        self.splines.borrow_mut().clear();
        self.labels.borrow_mut().clear();
        self.spline_hits.set(0);
        self.spline_misses.set(0);
        self.spline_bypasses.set(0);
        self.label_hits.set(0);
        self.label_misses.set(0);
        self.label_bypasses.set(0);
    }

    /// Look up one routed point list; compute on a miss and cache successes.
    ///
    /// An empty result denotes router failure (the direct routine also records
    /// diagnostics).  Failures are never cached so diagnostics are not lost on
    /// a repeated call with the same key.
    pub fn spline_route(&self, key: SplineRouteKey, compute: impl FnOnce() -> Vec<Pt>) -> Vec<Pt> {
        if !key.is_finite() {
            self.spline_bypasses.set(self.spline_bypasses.get() + 1);
            return compute();
        }
        if let Some(cached) = self.splines.borrow().get(&key).cloned() {
            self.spline_hits.set(self.spline_hits.get() + 1);
            return cached;
        }
        self.spline_misses.set(self.spline_misses.get() + 1);
        let value = compute();
        if !value.is_empty() {
            self.splines.borrow_mut().insert(key, value.clone());
        }
        value
    }

    /// Look up one label position; compute on a miss and cache it.
    pub fn label_position(&self, key: LabelPlacementKey, compute: impl FnOnce() -> Pt) -> Pt {
        if !key.is_finite() {
            self.label_bypasses.set(self.label_bypasses.get() + 1);
            return compute();
        }
        if let Some(cached) = self.labels.borrow().get(&key).copied() {
            self.label_hits.set(self.label_hits.get() + 1);
            return cached;
        }
        self.label_misses.set(self.label_misses.get() + 1);
        let value = compute();
        self.labels.borrow_mut().insert(key, value);
        value
    }
}

fn zero_point() -> Pt {
    (0.0, 0.0)
}

/// Memoized [`crate::common::postproc::place_cluster_label_pos`].
///
/// Adapter kept next to the key type so render/postproc call sites can opt in
/// without rebuilding the key by hand.
pub fn place_cluster_label_pos_memoized(
    memo: &SplineLabelMemo,
    pos_flag: u8,
    bb: (Pt, Pt),
    d: Pt,
    label: &TextLabel,
) -> Pt {
    let key = LabelPlacementKey::new(
        LabelPlacementKind::Cluster,
        pos_flag,
        bb,
        d,
        zero_point(),
        zero_point(),
        label,
    );
    memo.label_position(key, || {
        crate::common::postproc::place_cluster_label_pos(pos_flag, bb, d)
    })
}

/// Memoized [`crate::common::postproc::place_root_label_pos`].
pub fn place_root_label_pos_memoized(
    memo: &SplineLabelMemo,
    pos_flag: u8,
    bb: (Pt, Pt),
    d: Pt,
    label: &TextLabel,
) -> Pt {
    let key = LabelPlacementKey::new(
        LabelPlacementKind::Root,
        pos_flag,
        bb,
        d,
        zero_point(),
        zero_point(),
        label,
    );
    memo.label_position(key, || {
        crate::common::postproc::place_root_label_pos(pos_flag, bb, d)
    })
}

/// Memoized [`crate::common::postproc::place_graph_label_pos`].
pub fn place_graph_label_pos_memoized(
    memo: &SplineLabelMemo,
    pos_flag: u8,
    bb: (Pt, Pt),
    border_top: Pt,
    border_bottom: Pt,
    label: &TextLabel,
) -> Pt {
    let key = LabelPlacementKey::new(
        LabelPlacementKind::Graph,
        pos_flag,
        bb,
        label.dimen,
        border_top,
        border_bottom,
        label,
    );
    memo.label_position(key, || {
        crate::common::postproc::place_graph_label_pos(pos_flag, bb, border_top, border_bottom)
    })
}

/// Memoized [`crate::common::postproc::place_flip_graph_label_pos`].
pub fn place_flip_graph_label_pos_memoized(
    memo: &SplineLabelMemo,
    pos_flag: u8,
    bb: (Pt, Pt),
    border_right: Pt,
    border_left: Pt,
    label: &TextLabel,
) -> Pt {
    let key = LabelPlacementKey::new(
        LabelPlacementKind::FlipGraph,
        pos_flag,
        bb,
        label.dimen,
        border_right,
        border_left,
        label,
    );
    memo.label_position(key, || {
        crate::common::postproc::place_flip_graph_label_pos(pos_flag, bb, border_right, border_left)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cgraph::parser::parse_dot;
    use crate::common::postproc::{
        place_cluster_label_pos, place_flip_graph_label_pos, place_graph_label_pos,
        place_root_label_pos,
    };
    use crate::common::shape::Port;
    use crate::layout::LayoutCtx;
    use crate::layout::support::routespl::simple_spline_route;
    use std::cell::Cell as StdCell;

    fn port(p: Pt, theta: f64) -> Port {
        let mut port = Port::center();
        port.p = p;
        port.theta = theta;
        port.constrained = true;
        port.defined = true;
        port
    }

    fn label(text: &str, dimen: Pt) -> TextLabel {
        TextLabel {
            text: text.to_string(),
            fontsize: 14.0,
            fontname: "Times".to_string(),
            fontcolor: "black".to_string(),
            dimen,
            space: dimen,
            ..TextLabel::default()
        }
    }

    fn key(
        tail: Pt,
        head: Pt,
        control: &[Pt],
        routing: RoutingKind,
        style: StyleKey,
    ) -> SplineRouteKey {
        SplineRouteKey::new(
            EndpointKey::new(tail, 0, 0, &port(tail, 0.0)),
            EndpointKey::new(head, 1, 1, &port(head, 0.0)),
            control.iter().copied(),
            routing,
            style,
        )
    }

    fn straight_key() -> SplineRouteKey {
        key(
            (0.0, 0.0),
            (30.0, 30.0),
            &[(0.0, 0.0), (30.0, 30.0), (30.0, 0.0)],
            RoutingKind::Spline,
            StyleKey::empty(),
        )
    }

    #[test]
    fn spline_same_key_computes_once() {
        let memo = SplineLabelMemo::new();
        let calls = StdCell::new(0);
        let compute = || {
            calls.set(calls.get() + 1);
            vec![(0.0, 0.0), (10.0, 20.0), (30.0, 30.0)]
        };
        let first = memo.spline_route(straight_key(), compute);
        let second = memo.spline_route(straight_key(), compute);
        assert_eq!(first, second);
        assert_eq!(calls.get(), 1);
        assert_eq!(memo.spline_misses(), 1);
        assert_eq!(memo.spline_hits(), 1);
        assert_eq!(memo.len(), 1);
    }

    #[test]
    fn spline_changed_endpoint_port_control_routing_or_style_misses() {
        let memo = SplineLabelMemo::new();
        let compute = || vec![(0.0, 0.0), (1.0, 1.0)];
        let base = straight_key();
        memo.spline_route(base.clone(), compute);

        let mut moved = base.clone();
        moved.head.point = PointKey::new((31.0, 30.0));
        memo.spline_route(moved, compute);

        let mut reordered = base.clone();
        reordered.tail.order = 7;
        memo.spline_route(reordered, compute);

        let mut reput = base.clone();
        reput.tail.port.theta = float_bits(1.5);
        memo.spline_route(reput, compute);

        let mut new_control = base.clone();
        new_control.control[1] = PointKey::new((15.0, 15.0));
        memo.spline_route(new_control, compute);

        let mut routed = base.clone();
        routed.routing = RoutingKind::Polyline;
        memo.spline_route(routed, compute);

        let mut styled = base.clone();
        styled.style.attrs.push(AttrSnapshot {
            name: "penwidth".to_string(),
            value: "3".to_string(),
            html: false,
        });
        memo.spline_route(styled, compute);

        assert_eq!(memo.spline_misses(), 7);
        assert_eq!(memo.spline_hits(), 0);
    }

    #[test]
    fn spline_memo_matches_direct_bit_for_bit() {
        let memo = SplineLabelMemo::new();
        let poly = [(-10.0, -10.0), (40.0, -10.0), (40.0, 40.0), (-10.0, 40.0)];
        let tail = (0.0, 0.0);
        let head = (30.0, 30.0);
        let mut ctx = LayoutCtx::default();
        let direct = simple_spline_route(&mut ctx, tail, head, &poly, false);
        let via = memo.spline_route(straight_key(), || {
            simple_spline_route(&mut ctx, tail, head, &poly, false)
        });
        assert_eq!(direct, via);
        assert!(!direct.is_empty());
        let again = memo.spline_route(straight_key(), || {
            simple_spline_route(&mut ctx, tail, head, &poly, false)
        });
        assert_eq!(direct, again);
        assert_eq!(memo.spline_misses(), 1);
        assert_eq!(memo.spline_hits(), 1);
    }

    #[test]
    fn spline_route_failures_are_not_cached() {
        let memo = SplineLabelMemo::new();
        let calls = StdCell::new(0);
        let compute = || {
            calls.set(calls.get() + 1);
            Vec::new()
        };
        let a = memo.spline_route(straight_key(), compute);
        let b = memo.spline_route(straight_key(), compute);
        assert!(a.is_empty() && b.is_empty());
        assert_eq!(calls.get(), 2);
        assert_eq!(memo.spline_misses(), 2);
        assert_eq!(memo.spline_hits(), 0);
        assert!(memo.is_empty());
    }

    #[test]
    fn spline_non_finite_key_bypasses_cache() {
        let memo = SplineLabelMemo::new();
        let mut key = straight_key();
        key.tail.point = PointKey::new((f64::NAN, 0.0));
        let calls = StdCell::new(0);
        let compute = || {
            calls.set(calls.get() + 1);
            vec![(0.0, 0.0), (1.0, 1.0)]
        };
        memo.spline_route(key.clone(), compute);
        memo.spline_route(key, compute);
        assert_eq!(calls.get(), 2);
        assert_eq!(memo.spline_bypasses(), 2);
        assert_eq!(memo.spline_misses(), 0);
        assert!(memo.is_empty());
    }

    #[test]
    fn label_same_key_computes_once() {
        let memo = SplineLabelMemo::new();
        let lab = label("hello", (20.0, 10.0));
        let key = LabelPlacementKey::new(
            LabelPlacementKind::Cluster,
            0b100,
            ((0.0, 0.0), (100.0, 100.0)),
            lab.dimen,
            (0.0, 0.0),
            (0.0, 0.0),
            &lab,
        );
        let calls = StdCell::new(0);
        let compute = || {
            calls.set(calls.get() + 1);
            place_cluster_label_pos(0b100, ((0.0, 0.0), (100.0, 100.0)), lab.dimen)
        };
        let first = memo.label_position(key.clone(), compute);
        let second = memo.label_position(key, compute);
        assert_eq!(first, second);
        assert_eq!(calls.get(), 1);
        assert_eq!(memo.label_misses(), 1);
        assert_eq!(memo.label_hits(), 1);
    }

    #[test]
    fn label_text_font_geometry_and_flag_changes_miss() {
        let memo = SplineLabelMemo::new();
        let compute = || (0.0, 0.0);
        let bb = ((0.0, 0.0), (100.0, 100.0));
        let base_label = label("hello", (20.0, 10.0));
        let base = LabelPlacementKey::new(
            LabelPlacementKind::Cluster,
            0,
            bb,
            base_label.dimen,
            (0.0, 0.0),
            (0.0, 0.0),
            &base_label,
        );
        memo.label_position(base.clone(), compute);

        let other_text = label("world", (20.0, 10.0));
        memo.label_position(
            LabelPlacementKey::new(
                LabelPlacementKind::Cluster,
                0,
                bb,
                other_text.dimen,
                (0.0, 0.0),
                (0.0, 0.0),
                &other_text,
            ),
            compute,
        );

        let mut other_font = base_label.clone();
        other_font.fontsize = 20.0;
        memo.label_position(
            LabelPlacementKey::new(
                LabelPlacementKind::Cluster,
                0,
                bb,
                other_font.dimen,
                (0.0, 0.0),
                (0.0, 0.0),
                &other_font,
            ),
            compute,
        );

        let mut other_bb = base.clone();
        other_bb.bb_ur = PointKey::new((101.0, 100.0));
        memo.label_position(other_bb, compute);

        let mut other_flag = base.clone();
        other_flag.pos_flag = 1;
        memo.label_position(other_flag, compute);

        let mut other_dimen = base.clone();
        other_dimen.dimen = (float_bits(25.0), float_bits(10.0));
        memo.label_position(other_dimen, compute);

        assert_eq!(memo.label_misses(), 6);
        assert_eq!(memo.label_hits(), 0);
    }

    #[test]
    fn label_positions_match_direct_helpers() {
        let memo = SplineLabelMemo::new();
        let bb = ((-10.0, -20.0), (110.0, 120.0));
        let lab = label("root", (40.0, 12.0));
        let d = lab.dimen;
        let bt = (40.0, 12.0);
        let bb2 = (40.0, 12.0);

        let cluster_key = LabelPlacementKey::new(
            LabelPlacementKind::Cluster,
            0b101,
            bb,
            d,
            (0.0, 0.0),
            (0.0, 0.0),
            &lab,
        );
        assert_eq!(
            memo.label_position(cluster_key, || place_cluster_label_pos(0b101, bb, d)),
            place_cluster_label_pos(0b101, bb, d)
        );

        let root_key = LabelPlacementKey::new(
            LabelPlacementKind::Root,
            0b010,
            bb,
            d,
            (0.0, 0.0),
            (0.0, 0.0),
            &lab,
        );
        assert_eq!(
            memo.label_position(root_key, || place_root_label_pos(0b010, bb, d)),
            place_root_label_pos(0b010, bb, d)
        );

        let graph_key =
            LabelPlacementKey::new(LabelPlacementKind::Graph, 0b001, bb, d, bt, bb2, &lab);
        assert_eq!(
            memo.label_position(graph_key, || place_graph_label_pos(0b001, bb, bt, bb2)),
            place_graph_label_pos(0b001, bb, bt, bb2)
        );

        let flip_key =
            LabelPlacementKey::new(LabelPlacementKind::FlipGraph, 0b100, bb, d, bt, bb2, &lab);
        assert_eq!(
            memo.label_position(flip_key, || place_flip_graph_label_pos(0b100, bb, bt, bb2)),
            place_flip_graph_label_pos(0b100, bb, bt, bb2)
        );

        assert_eq!(
            place_cluster_label_pos_memoized(&memo, 0b101, bb, d, &lab),
            place_cluster_label_pos(0b101, bb, d)
        );
        assert_eq!(
            place_root_label_pos_memoized(&memo, 0b010, bb, d, &lab),
            place_root_label_pos(0b010, bb, d)
        );
        assert_eq!(
            place_graph_label_pos_memoized(&memo, 0b001, bb, bt, bb2, &lab),
            place_graph_label_pos(0b001, bb, bt, bb2)
        );
        assert_eq!(
            place_flip_graph_label_pos_memoized(&memo, 0b100, bb, bt, bb2, &lab),
            place_flip_graph_label_pos(0b100, bb, bt, bb2)
        );
        assert_eq!(memo.label_hits(), 4);
    }

    #[test]
    fn deterministic_across_instances_and_insertion_order() {
        let inputs: Vec<SplineRouteKey> = (0..4)
            .map(|i| {
                key(
                    (i as f64, 0.0),
                    (30.0, i as f64),
                    &[(0.0, 0.0), (30.0, 30.0), (30.0, 0.0)],
                    RoutingKind::Spline,
                    StyleKey::empty(),
                )
            })
            .collect();
        let a = SplineLabelMemo::new();
        let b = SplineLabelMemo::new();
        let mut out_a = Vec::new();
        for k in &inputs {
            out_a.push(a.spline_route(k.clone(), || vec![(1.0, 2.0), (3.0, 4.0)]));
        }
        let mut out_b_rev = Vec::new();
        for k in inputs.iter().rev() {
            out_b_rev.push(b.spline_route(k.clone(), || vec![(1.0, 2.0), (3.0, 4.0)]));
        }
        out_b_rev.reverse();
        assert_eq!(out_a, out_b_rev);
        assert_eq!(a.len(), b.len());
    }

    #[test]
    fn memo_is_isolated_per_instance() {
        let a = SplineLabelMemo::new();
        let b = SplineLabelMemo::new();
        let compute = || vec![(0.0, 0.0), (1.0, 1.0)];
        a.spline_route(straight_key(), compute);
        a.spline_route(straight_key(), compute);
        b.spline_route(straight_key(), compute);
        assert_eq!(a.spline_hits(), 1);
        assert_eq!(b.spline_hits(), 0);
        assert_eq!(a.spline_misses(), 1);
        assert_eq!(b.spline_misses(), 1);
    }

    #[test]
    fn label_non_finite_key_bypasses_cache() {
        let memo = SplineLabelMemo::new();
        let lab = label("x", (10.0, 10.0));
        let mut key = LabelPlacementKey::new(
            LabelPlacementKind::Root,
            0,
            ((0.0, 0.0), (100.0, 100.0)),
            lab.dimen,
            (0.0, 0.0),
            (0.0, 0.0),
            &lab,
        );
        key.bb_ur = PointKey::new((f64::INFINITY, 100.0));
        let calls = StdCell::new(0);
        let compute = || {
            calls.set(calls.get() + 1);
            (0.0, 0.0)
        };
        memo.label_position(key.clone(), compute);
        memo.label_position(key, compute);
        assert_eq!(calls.get(), 2);
        assert_eq!(memo.label_bypasses(), 2);
        assert_eq!(memo.label_misses(), 0);
    }

    #[test]
    fn zero_float_is_canonical_in_spline_keys() {
        let positive = key(
            (0.0, 0.0),
            (0.0, 0.0),
            &[(0.0, 0.0)],
            RoutingKind::Spline,
            StyleKey::empty(),
        );
        let negative = key(
            (-0.0, -0.0),
            (-0.0, -0.0),
            &[(-0.0, -0.0)],
            RoutingKind::Spline,
            StyleKey::empty(),
        );
        assert_eq!(positive, negative);
    }

    #[test]
    fn style_snapshot_reads_graph_edge_and_sorts_attrs() {
        let g = parse_dot("digraph{a->b [penwidth=3 arrowhead=none]}").expect("parse");
        let style = StyleKey::from_graph_edge(&g, 0);
        let names: Vec<&str> = style.attrs.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, vec!["arrowhead", "penwidth"]);
    }
}
