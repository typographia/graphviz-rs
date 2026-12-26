//! Content-addressed memo for pure shape geometry and record layout (T-101).
//!
//! This follows the [`drawing_ir::text_metrics::MemoizedMetrics`] pattern:
//! one memo instance belongs to one pipeline/run, is not a process-global
//! cache, and never depends on clocks or randomness.  Results are keyed by the
//! complete set of inputs that the underlying geometry routine reads.
//!
//! # Keys
//!
//! Both key types snapshot every input instead of hashing an ad-hoc subset:
//!
//! * shape kind/template (`regular`, `peripheries`, `sides`, `orientation`,
//!   `distortion`, `skew`, `plain`, `PolyOption`) and `PolyDesc`;
//! * the node's full attribute table (name, value and HTML flag) plus the
//!   graph's root attribute tables and own attributes; this conservatively
//!   covers `width`, `height`, `margin`, `fixedsize`, `penwidth`,
//!   `peripheries`, `orientation`, `sides`, `skew`, `distortion`, `regular`,
//!   `rankdir`, `quantum`, `labelloc`, `nojustify`, `shape`, `image`, ...
//! * graph name, node name and charset (escape substitution);
//! * the parsed label's text, HTML mode, font name/size/color, `dimen` and
//!   `space`;
//! * the width/height arguments passed to `poly_init*`;
//! * for records, the raw label text used for `\L` substitution.
//!
//! Floats are keyed by their IEEE-754 bit patterns so ordering and equality
//! are total and deterministic.  Attribute snapshots are sorted, so insertion
//! order in the cgraph tables cannot change a key.
//!
//! Records whose label is HTML, or shapes that reference an external usershape
//! image, are intentionally *not* memoized here: their measurement can consult
//! files outside the graph.  They still build the same key (so a caller can
//! observe the inputs) but fall through to the direct routine.

use crate::cgraph::model::{AttrList, Graph, NodeId};
use crate::common::shape::text::TextLabel;
use crate::common::shape::{
    Field, PolyDesc, PolyInfo, PolyTemplate, init_record, poly_init_desc_quiet,
};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

/// One attribute definition captured as part of a memo key.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AttrSnapshot {
    pub name: String,
    pub value: String,
    pub html: bool,
}

fn snapshot(attrs: &AttrList) -> Vec<AttrSnapshot> {
    let mut out: Vec<AttrSnapshot> = attrs
        .iter()
        .map(|d| AttrSnapshot {
            name: d.name.to_string(),
            value: d.defval.to_string(),
            html: d.html,
        })
        .collect();
    out.sort();
    out
}

fn graph_snapshot(graph: &Graph) -> Vec<AttrSnapshot> {
    let mut out = snapshot(&graph.attrs.graph);
    out.extend(snapshot(&graph.attrs.own));
    out.sort();
    out
}

fn bits(value: f64) -> u64 {
    if value == 0.0 {
        0f64.to_bits()
    } else {
        value.to_bits()
    }
}

/// Key for one `poly_init*` geometry result.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PolyGeometryKey {
    pub regular: bool,
    pub peripheries: usize,
    pub sides: usize,
    pub orientation_bits: u64,
    pub distortion_bits: u64,
    pub skew_bits: u64,
    pub option_rounded: bool,
    pub option_diagonals: bool,
    pub option_auxlabels: bool,
    pub option_underline: bool,
    pub option_shape: u8,
    pub plain: bool,
    pub desc: u8,
    pub graph_name: String,
    pub node_name: String,
    pub charset: String,
    pub node_attrs: Vec<AttrSnapshot>,
    pub graph_attrs: Vec<AttrSnapshot>,
    pub label_dimen: (u64, u64),
    pub label_space: (u64, u64),
    pub width_bits: u64,
    pub height_bits: u64,
}

impl PolyGeometryKey {
    pub fn new(
        graph: &Graph,
        id: NodeId,
        template: &PolyTemplate,
        desc: PolyDesc,
        label: &TextLabel,
        width: f64,
        height: f64,
    ) -> Self {
        Self {
            regular: template.regular,
            peripheries: template.peripheries,
            sides: template.sides,
            orientation_bits: bits(template.orientation),
            distortion_bits: bits(template.distortion),
            skew_bits: bits(template.skew),
            option_rounded: template.option.rounded,
            option_diagonals: template.option.diagonals,
            option_auxlabels: template.option.auxlabels,
            option_underline: template.option.underline,
            option_shape: template.option.shape,
            plain: template.plain,
            desc: match desc {
                PolyDesc::None => 0,
                PolyDesc::Star => 1,
                PolyDesc::Cylinder => 2,
            },
            graph_name: graph.name().to_string(),
            node_name: graph.node_name(id).to_string(),
            charset: graph.layout.charset.to_str().to_string(),
            node_attrs: snapshot(&graph.node(id).attrs),
            graph_attrs: graph_snapshot(graph),
            label_dimen: (bits(label.dimen.0), bits(label.dimen.1)),
            label_space: (bits(label.space.0), bits(label.space.1)),
            width_bits: bits(width),
            height_bits: bits(height),
        }
    }
}

/// Key for one record layout (`init_record`) result.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RecordLayoutKey {
    pub graph_name: String,
    pub node_name: String,
    pub charset: String,
    pub node_attrs: Vec<AttrSnapshot>,
    pub graph_attrs: Vec<AttrSnapshot>,
    pub label_text: String,
    pub label_l_str: String,
    pub label_html: bool,
    pub label_fontsize_bits: u64,
    pub label_fontname: String,
    pub label_fontcolor: String,
    pub label_dimen: (u64, u64),
    pub label_space: (u64, u64),
}

impl RecordLayoutKey {
    pub fn new(graph: &Graph, id: NodeId, label: &TextLabel, text: &str) -> Self {
        Self {
            graph_name: graph.name().to_string(),
            node_name: graph.node_name(id).to_string(),
            charset: graph.layout.charset.to_str().to_string(),
            node_attrs: snapshot(&graph.node(id).attrs),
            graph_attrs: graph_snapshot(graph),
            label_text: text.to_string(),
            label_l_str: label.text.clone(),
            label_html: label.html,
            label_fontsize_bits: bits(label.fontsize),
            label_fontname: label.fontname.clone(),
            label_fontcolor: label.fontcolor.clone(),
            label_dimen: (bits(label.dimen.0), bits(label.dimen.1)),
            label_space: (bits(label.space.0), bits(label.space.1)),
        }
    }
}

/// Result of one record layout: `(width_in, height_in, field, bad_format)`.
pub type RecordLayout = (f64, f64, Field, bool);

/// Result of one poly geometry computation: `(info, label_space)`.
pub type PolyGeometry = (PolyInfo, (f64, f64));

/// Per-run content-addressed memo for shape geometry and record layout.
///
/// The instance is cheap to create and owns its maps; callers should keep one
/// alive for the duration of a pipeline pass (for example a `dot_sameports`
/// walk) and drop it afterwards.
pub struct ShapeGeometryMemo {
    poly: RefCell<BTreeMap<PolyGeometryKey, PolyGeometry>>,
    record: RefCell<BTreeMap<RecordLayoutKey, RecordLayout>>,
    poly_hits: Cell<u64>,
    poly_misses: Cell<u64>,
    record_hits: Cell<u64>,
    record_misses: Cell<u64>,
}

impl Default for ShapeGeometryMemo {
    fn default() -> Self {
        Self::new()
    }
}

impl ShapeGeometryMemo {
    pub fn new() -> Self {
        Self {
            poly: RefCell::new(BTreeMap::new()),
            record: RefCell::new(BTreeMap::new()),
            poly_hits: Cell::new(0),
            poly_misses: Cell::new(0),
            record_hits: Cell::new(0),
            record_misses: Cell::new(0),
        }
    }

    pub fn poly_hits(&self) -> u64 {
        self.poly_hits.get()
    }

    pub fn poly_misses(&self) -> u64 {
        self.poly_misses.get()
    }

    pub fn record_hits(&self) -> u64 {
        self.record_hits.get()
    }

    pub fn record_misses(&self) -> u64 {
        self.record_misses.get()
    }

    pub fn len(&self) -> usize {
        self.poly.borrow().len() + self.record.borrow().len()
    }

    pub fn is_empty(&self) -> bool {
        self.poly.borrow().is_empty() && self.record.borrow().is_empty()
    }

    pub fn clear(&self) {
        self.poly.borrow_mut().clear();
        self.record.borrow_mut().clear();
        self.poly_hits.set(0);
        self.poly_misses.set(0);
        self.record_hits.set(0);
        self.record_misses.set(0);
    }

    /// Look up `key`; on a miss compute and store it exactly once.
    pub fn poly_geometry(
        &self,
        key: PolyGeometryKey,
        compute: impl FnOnce() -> PolyGeometry,
    ) -> PolyGeometry {
        if let Some(cached) = self.poly.borrow().get(&key).cloned() {
            self.poly_hits.set(self.poly_hits.get() + 1);
            return cached;
        }
        let value = compute();
        self.poly.borrow_mut().insert(key, value.clone());
        self.poly_misses.set(self.poly_misses.get() + 1);
        value
    }

    /// Look up `key`; on a miss compute and store it exactly once.
    pub fn record_layout(
        &self,
        key: RecordLayoutKey,
        compute: impl FnOnce() -> RecordLayout,
    ) -> RecordLayout {
        if let Some(cached) = self.record.borrow().get(&key).cloned() {
            self.record_hits.set(self.record_hits.get() + 1);
            return cached;
        }
        let value = compute();
        self.record.borrow_mut().insert(key, value.clone());
        self.record_misses.set(self.record_misses.get() + 1);
        value
    }
}

fn has_external_usershape(graph: &Graph, id: NodeId) -> bool {
    let node = graph.node(id);
    let shape = node.attrs.get("shape").unwrap_or("");
    shape == "custom"
        || node.attrs.get("shapefile").is_some_and(|v| !v.is_empty())
        || node.attrs.get("image").is_some_and(|v| !v.is_empty())
}

/// Memoized `init_record`.  HTML record labels fall through to the direct
/// routine because their measurement can read external image files.
pub fn init_record_memoized(
    memo: &ShapeGeometryMemo,
    graph: &Graph,
    id: NodeId,
    label: &TextLabel,
    text: &str,
) -> RecordLayout {
    if label.html {
        return init_record(graph, id, label, text);
    }
    let key = RecordLayoutKey::new(graph, id, label, text);
    memo.record_layout(key, || init_record(graph, id, label, text))
}

/// Memoized `poly_init_quiet` (no warning side effects).
pub fn poly_init_quiet_memoized(
    memo: &ShapeGeometryMemo,
    graph: &Graph,
    id: NodeId,
    template: &PolyTemplate,
    label: &TextLabel,
    width: f64,
    height: f64,
) -> PolyGeometry {
    poly_init_desc_quiet_memoized(
        memo,
        graph,
        id,
        template,
        PolyDesc::None,
        label,
        width,
        height,
    )
}

/// Memoized `poly_init_desc_quiet` (no warning side effects).
pub fn poly_init_desc_quiet_memoized(
    memo: &ShapeGeometryMemo,
    graph: &Graph,
    id: NodeId,
    template: &PolyTemplate,
    desc: PolyDesc,
    label: &TextLabel,
    width: f64,
    height: f64,
) -> PolyGeometry {
    if has_external_usershape(graph, id) {
        return poly_init_desc_quiet(graph, id, template, desc, label, width, height);
    }
    let key = PolyGeometryKey::new(graph, id, template, desc, label, width, height);
    memo.poly_geometry(key, || {
        poly_init_desc_quiet(graph, id, template, desc, label, width, height)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cgraph::model::{AttrCat, Graph, GraphKind};
    use crate::common::shape::text::{make_plain_label, node_font};
    use crate::common::shape::{POINTS_PER_INCH, PolyOption, poly_init_quiet};
    use std::cell::Cell;

    fn graph_with_record(label: &str) -> (Graph, NodeId, TextLabel) {
        let mut g = Graph::new(GraphKind::Digraph, "G", false);
        for name in [
            "label", "shape", "width", "height", "margin", "fontsize", "fontname",
        ] {
            g.declare_attr(&[], AttrCat::Node, name);
        }
        g.declare_attr(&[], AttrCat::Graph, "rankdir");
        let id = g.add_node(&[], "n0");
        g.node_mut(id).attrs.set("shape", "record");
        g.node_mut(id).attrs.set("label", label);
        let font = node_font(&g, id);
        let mut tl = make_plain_label(&g, id, &font, label, false, None);
        tl.html = false;
        tl.text = label.to_string();
        (g, id, tl)
    }

    fn box_template() -> PolyTemplate {
        PolyTemplate {
            regular: false,
            peripheries: 1,
            sides: 4,
            orientation: 0.0,
            distortion: 0.0,
            skew: 0.0,
            option: PolyOption::PLAIN,
            plain: false,
        }
    }

    fn assert_field_same(a: &Field, b: &Field) {
        assert_eq!(a.id, b.id);
        assert_eq!(a.size, b.size);
        assert_eq!(a.b, b.b);
        assert_eq!(a.n_flds, b.n_flds);
        assert_eq!(a.lr, b.lr);
        assert_eq!(a.sides, b.sides);
        assert_eq!(a.fld.len(), b.fld.len());
        for (x, y) in a.fld.iter().zip(&b.fld) {
            assert_field_same(x, y);
        }
    }

    fn assert_record_same(a: &RecordLayout, b: &RecordLayout) {
        assert_eq!(a.0, b.0);
        assert_eq!(a.1, b.1);
        assert_eq!(a.3, b.3);
        assert_field_same(&a.2, &b.2);
    }

    #[test]
    fn record_same_key_computes_once() {
        let (g, id, label) = graph_with_record("{a|b}");
        let memo = ShapeGeometryMemo::new();
        let calls = Cell::new(0);
        let compute = || {
            calls.set(calls.get() + 1);
            init_record(&g, id, &label, &label.text)
        };
        let first = memo.record_layout(RecordLayoutKey::new(&g, id, &label, &label.text), compute);
        let second = memo.record_layout(RecordLayoutKey::new(&g, id, &label, &label.text), compute);
        assert_record_same(&first, &second);
        assert_eq!(calls.get(), 1);
        assert_eq!(memo.record_misses(), 1);
        assert_eq!(memo.record_hits(), 1);
        assert_eq!(memo.len(), 1);
    }

    #[test]
    fn record_distinct_text_font_and_dimensions_miss() {
        let memo = ShapeGeometryMemo::new();
        let (g, id, label) = graph_with_record("{a|b}");
        let key =
            |g: &Graph, id, label: &TextLabel, text: &str| RecordLayoutKey::new(g, id, label, text);
        memo.record_layout(key(&g, id, &label, &label.text), || {
            init_record(&g, id, &label, &label.text)
        });
        let (g2, id2, label2) = graph_with_record("{a|c}");
        memo.record_layout(key(&g2, id2, &label2, &label2.text), || {
            init_record(&g2, id2, &label2, &label2.text)
        });
        let (mut g3, id3, label3) = graph_with_record("{a|b}");
        g3.node_mut(id3).attrs.set("fontsize", "20");
        memo.record_layout(key(&g3, id3, &label3, &label3.text), || {
            init_record(&g3, id3, &label3, &label3.text)
        });
        let (mut g4, id4, label4) = graph_with_record("{a|b}");
        g4.node_mut(id4).attrs.set("width", "3");
        memo.record_layout(key(&g4, id4, &label4, &label4.text), || {
            init_record(&g4, id4, &label4, &label4.text)
        });
        let (mut g5, id5, label5) = graph_with_record("{a|b}");
        g5.node_mut(id5).attrs.set("margin", "0.5,0.25");
        memo.record_layout(key(&g5, id5, &label5, &label5.text), || {
            init_record(&g5, id5, &label5, &label5.text)
        });
        assert_eq!(memo.record_misses(), 5);
        assert_eq!(memo.record_hits(), 0);
    }

    #[test]
    fn record_memo_matches_direct() {
        let (g, id, label) = graph_with_record("{a|{b|c}}");
        let memo = ShapeGeometryMemo::new();
        let direct = init_record(&g, id, &label, &label.text);
        let via_memo = init_record_memoized(&memo, &g, id, &label, &label.text);
        assert_record_same(&direct, &via_memo);
        let again = init_record_memoized(&memo, &g, id, &label, &label.text);
        assert_record_same(&direct, &again);
        assert_eq!(memo.record_misses(), 1);
        assert_eq!(memo.record_hits(), 1);
    }

    #[test]
    fn record_empty_unicode_and_htmlish_labels_are_keyed_exactly() {
        let memo = ShapeGeometryMemo::new();
        for text in ["", "café", "naïve", "<b>html-ish</b>", "{a|\\N}"] {
            let (g, id, label) = graph_with_record(text);
            let direct = init_record(&g, id, &label, &label.text);
            let via_memo = init_record_memoized(&memo, &g, id, &label, &label.text);
            assert_record_same(&direct, &via_memo);
        }
        assert_eq!(memo.record_misses(), 5);
        assert_eq!(memo.record_hits(), 0);

        let (g, id, _) = graph_with_record("x");
        let composed = TextLabel {
            text: "café".to_string(),
            ..TextLabel::default()
        };
        let decomposed = TextLabel {
            text: "cafe\u{301}".to_string(),
            ..TextLabel::default()
        };
        let a = RecordLayoutKey::new(&g, id, &composed, &composed.text);
        let b = RecordLayoutKey::new(&g, id, &decomposed, &decomposed.text);
        assert_ne!(a, b);
    }

    #[test]
    fn poly_same_key_computes_once_and_matches_direct() {
        let (g, id, mut label) = graph_with_record("hello");
        label.dimen = (40.0, 12.0);
        label.space = (40.0, 12.0);
        let template = box_template();
        let memo = ShapeGeometryMemo::new();
        let calls = Cell::new(0);
        let compute = || {
            calls.set(calls.get() + 1);
            poly_init_quiet(&g, id, &template, &label, 1.0, 0.5)
        };
        let key = PolyGeometryKey::new(&g, id, &template, PolyDesc::None, &label, 1.0, 0.5);
        let first = memo.poly_geometry(key.clone(), compute);
        let second = memo.poly_geometry(key, compute);
        let direct = poly_init_quiet(&g, id, &template, &label, 1.0, 0.5);
        assert_eq!(first, direct);
        assert_eq!(second, direct);
        assert_eq!(calls.get(), 1);
        assert_eq!(memo.poly_misses(), 1);
        assert_eq!(memo.poly_hits(), 1);
    }

    #[test]
    fn poly_distinct_shape_text_font_and_dimensions_miss() {
        let memo = ShapeGeometryMemo::new();
        let (g, id, mut label) = graph_with_record("hello");
        label.dimen = (30.0, 10.0);
        label.space = label.dimen;
        let mut boxed = box_template();
        memo.poly_geometry(
            PolyGeometryKey::new(&g, id, &boxed, PolyDesc::None, &label, 1.0, 0.5),
            || poly_init_quiet(&g, id, &boxed, &label, 1.0, 0.5),
        );
        boxed.sides = 6;
        memo.poly_geometry(
            PolyGeometryKey::new(&g, id, &boxed, PolyDesc::None, &label, 1.0, 0.5),
            || poly_init_quiet(&g, id, &boxed, &label, 1.0, 0.5),
        );
        let mut bigger = label.clone();
        bigger.dimen = (60.0, 10.0);
        bigger.space = bigger.dimen;
        memo.poly_geometry(
            PolyGeometryKey::new(&g, id, &box_template(), PolyDesc::None, &bigger, 1.0, 0.5),
            || poly_init_quiet(&g, id, &box_template(), &bigger, 1.0, 0.5),
        );
        let (mut g2, id2, label2) = graph_with_record("hello");
        g2.node_mut(id2).attrs.set("fontsize", "20");
        memo.poly_geometry(
            PolyGeometryKey::new(&g2, id2, &box_template(), PolyDesc::None, &label2, 1.0, 0.5),
            || poly_init_quiet(&g2, id2, &box_template(), &label2, 1.0, 0.5),
        );
        memo.poly_geometry(
            PolyGeometryKey::new(&g, id, &box_template(), PolyDesc::None, &label, 2.0, 0.5),
            || poly_init_quiet(&g, id, &box_template(), &label, 2.0, 0.5),
        );
        assert_eq!(memo.poly_misses(), 5);
        assert_eq!(memo.poly_hits(), 0);
    }

    #[test]
    fn poly_memo_matches_direct_for_box_and_record_style_label() {
        let (g, id, mut label) = graph_with_record("{a|b}");
        label.dimen = (POINTS_PER_INCH, 20.0);
        label.space = label.dimen;
        let memo = ShapeGeometryMemo::new();
        let direct =
            poly_init_desc_quiet(&g, id, &box_template(), PolyDesc::None, &label, 0.75, 0.5);
        let via = poly_init_desc_quiet_memoized(
            &memo,
            &g,
            id,
            &box_template(),
            PolyDesc::None,
            &label,
            0.75,
            0.5,
        );
        assert_eq!(direct, via);
        let via2 = poly_init_quiet_memoized(&memo, &g, id, &box_template(), &label, 0.75, 0.5);
        assert_eq!(direct, via2);
        assert_eq!(memo.poly_misses(), 1);
        assert_eq!(memo.poly_hits(), 1);
    }

    #[test]
    fn ordering_is_deterministic_across_instances() {
        let a = ShapeGeometryMemo::new();
        let b = ShapeGeometryMemo::new();
        let inputs = ["{a|b}", "{b|c}", "{c|d}"];
        let mut results_a = Vec::new();
        for text in inputs {
            let (g, id, label) = graph_with_record(text);
            results_a.push(init_record_memoized(&a, &g, id, &label, &label.text));
        }
        let mut results_b_rev = Vec::new();
        for text in inputs.iter().rev() {
            let (g, id, label) = graph_with_record(text);
            results_b_rev.push(init_record_memoized(&b, &g, id, &label, &label.text));
        }
        results_b_rev.reverse();
        assert_eq!(a.len(), b.len());
        for (x, y) in results_a.iter().zip(&results_b_rev) {
            assert_record_same(x, y);
        }
    }

    #[test]
    fn memo_is_isolated_per_instance() {
        let (g, id, label) = graph_with_record("{a|b}");
        let a = ShapeGeometryMemo::new();
        let b = ShapeGeometryMemo::new();
        init_record_memoized(&a, &g, id, &label, &label.text);
        init_record_memoized(&a, &g, id, &label, &label.text);
        init_record_memoized(&b, &g, id, &label, &label.text);
        assert_eq!(a.record_hits(), 1);
        assert_eq!(b.record_hits(), 0);
        assert_eq!(a.record_misses(), 1);
        assert_eq!(b.record_misses(), 1);
    }

    #[test]
    fn zero_float_is_canonical_in_keys() {
        let mut g = Graph::new(GraphKind::Digraph, "G", false);
        let id = g.add_node(&[], "n0");
        let template = box_template();
        let key_pos = PolyGeometryKey::new(
            &g,
            id,
            &template,
            PolyDesc::None,
            &TextLabel {
                dimen: (0.0, 0.0),
                ..TextLabel::default()
            },
            0.0,
            0.0,
        );
        let key_neg = PolyGeometryKey::new(
            &g,
            id,
            &template,
            PolyDesc::None,
            &TextLabel {
                dimen: (-0.0, -0.0),
                ..TextLabel::default()
            },
            -0.0,
            -0.0,
        );
        assert_eq!(key_pos, key_neg);
    }

    #[test]
    fn attr_snapshot_ignores_insertion_order() {
        let mut a = AttrList::default();
        a.set("width", "1");
        a.set("height", "2");
        let mut b = AttrList::default();
        b.set("height", "2");
        b.set("width", "1");
        assert_eq!(snapshot(&a), snapshot(&b));
    }

    #[test]
    fn external_usershape_bypasses_poly_memo() {
        let (mut g, id, mut label) = graph_with_record("hello");
        label.dimen = (10.0, 10.0);
        label.space = label.dimen;
        g.node_mut(id).attrs.set("shape", "custom");
        let memo = ShapeGeometryMemo::new();
        let _ = poly_init_quiet_memoized(&memo, &g, id, &box_template(), &label, 1.0, 0.5);
        let _ = poly_init_quiet_memoized(&memo, &g, id, &box_template(), &label, 1.0, 0.5);
        assert!(memo.is_empty());
    }
}
