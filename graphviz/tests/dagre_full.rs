//! Dagre 3.1.1 engine conformance suite (feature `layout-dagre`).
//!
//! Golden fixtures in `dagre_goldens.json` were produced offline with the
//! dagre 3.1.1 distribution (`dist/dagre.cjs` with @dagrejs/graphlib 4.0.5;
//! the generated JSON is byte-identical to the dagre 3.1.1 ESM bundle) by
//! running `dagre.layout` on the equivalent graphlib graph for each DOT
//! fixture. Expected geometry is converted to the graphviz y-up frame with
//! `y_gv = graph_height - y_dagre` and stored in points.
//!
//! Tolerances: node positions/sizes, edge polyline vertices, edge label
//! centers and cluster boxes are compared with an absolute tolerance of
//! 1e-6 points. (The Rust port matches the oracle exactly at f64 precision on
//! these fixtures; the tolerance only allows for platform arithmetic-order
//! differences.) Points are extracted from the cubic control list at indices
//! 0, 3, 6, ... which correspond one-to-one to the dagre polyline vertices.
#![cfg(feature = "layout-dagre")]

use graphviz::cgraph::model::Graph;
use graphviz::cgraph::parser::parse_dot;
use graphviz::gvc::{self, Engine};
use std::cell::RefCell;
use std::collections::HashMap;

const TOL: f64 = 1e-6;

#[derive(Clone, Debug)]
enum J {
    Null,
    Bool,
    Num(f64),
    Str(String),
    Arr(Vec<J>),
    Obj(HashMap<String, J>),
}

impl J {
    fn obj(&self) -> &HashMap<String, J> {
        match self {
            J::Obj(m) => m,
            _ => panic!("expected json object"),
        }
    }
    fn arr(&self) -> &Vec<J> {
        match self {
            J::Arr(a) => a,
            _ => panic!("expected json array"),
        }
    }
    fn num(&self) -> f64 {
        match self {
            J::Num(n) => *n,
            _ => panic!("expected json number"),
        }
    }
    fn str(&self) -> &str {
        match self {
            J::Str(s) => s,
            _ => panic!("expected json string"),
        }
    }
    fn get(&self, k: &str) -> Option<&J> {
        self.obj().get(k)
    }
    fn at(&self, k: &str) -> &J {
        self.get(k)
            .unwrap_or_else(|| panic!("missing json key {k}"))
    }
}

struct JsonParser<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> JsonParser<'a> {
    fn ws(&mut self) {
        while self.i < self.b.len() && self.b[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }
    fn parse(&mut self) -> J {
        self.ws();
        match self.b[self.i] {
            b'{' => self.parse_obj(),
            b'[' => self.parse_arr(),
            b'"' => J::Str(self.parse_string()),
            b't' => {
                self.i += 4;
                J::Bool
            }
            b'f' => {
                self.i += 5;
                J::Bool
            }
            b'n' => {
                self.i += 4;
                J::Null
            }
            _ => self.parse_num(),
        }
    }
    fn parse_string(&mut self) -> String {
        self.i += 1;
        let mut s = String::new();
        while self.i < self.b.len() {
            let c = self.b[self.i];
            self.i += 1;
            if c == b'"' {
                break;
            }
            if c == b'\\' {
                let e = self.b[self.i];
                self.i += 1;
                match e {
                    b'"' => s.push('"'),
                    b'\\' => s.push('\\'),
                    b'/' => s.push('/'),
                    b'n' => s.push('\n'),
                    b't' => s.push('\t'),
                    b'r' => s.push('\r'),
                    b'b' => s.push('\u{0008}'),
                    b'f' => s.push('\u{000c}'),
                    b'u' => {
                        let hex = std::str::from_utf8(&self.b[self.i..self.i + 4]).expect("hex");
                        self.i += 4;
                        let code = u32::from_str_radix(hex, 16).expect("unicode");
                        s.push(char::from_u32(code).expect("scalar"));
                    }
                    other => s.push(other as char),
                }
            } else {
                s.push(c as char);
            }
        }
        s
    }
    fn parse_num(&mut self) -> J {
        let start = self.i;
        while self.i < self.b.len() {
            let c = self.b[self.i];
            if c.is_ascii_digit() || matches!(c, b'-' | b'+' | b'.' | b'e' | b'E') {
                self.i += 1;
            } else {
                break;
            }
        }
        let raw = std::str::from_utf8(&self.b[start..self.i]).expect("number utf8");
        J::Num(raw.parse().expect("json number"))
    }
    fn parse_obj(&mut self) -> J {
        self.i += 1;
        let mut m = HashMap::new();
        self.ws();
        if self.b[self.i] == b'}' {
            self.i += 1;
            return J::Obj(m);
        }
        loop {
            self.ws();
            let k = self.parse_string();
            self.ws();
            assert_eq!(self.b[self.i], b':');
            self.i += 1;
            let v = self.parse();
            m.insert(k, v);
            self.ws();
            if self.b[self.i] == b',' {
                self.i += 1;
                continue;
            }
            assert_eq!(self.b[self.i], b'}');
            self.i += 1;
            break;
        }
        J::Obj(m)
    }
    fn parse_arr(&mut self) -> J {
        self.i += 1;
        let mut a = Vec::new();
        self.ws();
        if self.b[self.i] == b']' {
            self.i += 1;
            return J::Arr(a);
        }
        loop {
            let v = self.parse();
            a.push(v);
            self.ws();
            if self.b[self.i] == b',' {
                self.i += 1;
                continue;
            }
            assert_eq!(self.b[self.i], b']');
            self.i += 1;
            break;
        }
        J::Arr(a)
    }
}

fn parse_json(s: &str) -> J {
    let mut p = JsonParser {
        b: s.as_bytes(),
        i: 0,
    };
    let v = p.parse();
    p.ws();
    assert_eq!(p.i, p.b.len(), "trailing json bytes");
    v
}

fn layout_ok(src: &str) -> Result<Graph, gvc::LayoutFailure> {
    let mut g = parse_dot(src).expect("parse dot");
    gvc::layout(&mut g, Engine::Dagre)?;
    Ok(g)
}

fn layout(src: &str) -> Graph {
    layout_ok(src).unwrap_or_else(|e| panic!("dagre layout failed: {e:?}"))
}

fn node_id(g: &Graph, name: &str) -> usize {
    g.iter_nodes()
        .find(|(id, _)| g.node_name(*id) == name)
        .map(|(id, _)| id)
        .unwrap_or_else(|| panic!("node {name} missing"))
}

fn polyline_vertices(g: &Graph, ei: usize) -> Vec<(f64, f64)> {
    let spline = g.layout.splines[ei].as_ref().expect("spline");
    spline
        .list
        .iter()
        .flat_map(|b| {
            b.list
                .iter()
                .enumerate()
                .filter(|(i, _)| i % 3 == 0)
                .map(|(_, p)| *p)
        })
        .collect()
}

fn aborted_message(src: &str) -> String {
    let mut g = parse_dot(src).expect("parse dot");
    match gvc::layout(&mut g, Engine::Dagre) {
        Ok(()) => panic!("expected layout to abort for: {src}"),
        Err(gvc::LayoutFailure::Aborted { message, anchor }) => {
            assert_eq!(anchor, "layout/dagre");
            message.to_string()
        }
        Err(other) => panic!("expected Aborted, got {other:?}"),
    }
}

fn close(a: f64, b: f64, what: &str) {
    assert!(
        (a - b).abs() <= TOL,
        "{what}: got {a}, expected {b}, diff {}",
        (a - b).abs()
    );
}

#[test]
fn golden_reference_graphs_match_dagre_311() {
    let data = include_str!("dagre_goldens.json");
    let root = parse_json(data);
    let cases = root.arr();
    assert!(cases.len() >= 20, "expected 20+ reference fixtures");
    let mut names = Vec::new();
    let mut max_diff = 0.0_f64;

    for case in cases {
        let name = case.at("name").str();
        names.push(name.to_string());
        let dot = case.at("dot").str();
        let exp = case.at("expected");
        let g = layout(dot);

        // Nodes: center position and box size.
        for (id, ev) in exp.at("nodes").obj() {
            let gid = node_id(&g, id);
            let pos = g.layout.pos[gid].unwrap_or_else(|| panic!("{name}: node {id} unplaced"));
            let ex = ev.at("x").num();
            let ey = ev.at("y").num();
            max_diff = max_diff.max((pos.0 - ex).abs()).max((pos.1 - ey).abs());
            close(pos.0, ex, &format!("{name}: node {id} x"));
            close(pos.1, ey, &format!("{name}: node {id} y"));
            let geom =
                g.layout.node_geom[gid].unwrap_or_else(|| panic!("{name}: node {id} geom missing"));
            close(
                geom.bb.1.0 - geom.bb.0.0,
                ev.at("width").num(),
                &format!("{name}: node {id} width"),
            );
            close(
                geom.bb.1.1 - geom.bb.0.1,
                ev.at("height").num(),
                &format!("{name}: node {id} height"),
            );
        }

        // Edges: endpoints, ordered polyline points, label center.
        let eexp = exp.at("edges").arr();
        assert_eq!(g.edges.len(), eexp.len(), "{name}: edge count mismatch");
        for (ei, ee) in eexp.iter().enumerate() {
            let v = ee.at("v").str();
            let w = ee.at("w").str();
            let edge = &g.edges[ei];
            assert_eq!(g.node_name(edge.tail), v, "{name}: edge {ei} tail");
            assert_eq!(g.node_name(edge.head), w, "{name}: edge {ei} head");
            let got = polyline_vertices(&g, ei);
            let pts = ee.at("points").arr();
            assert_eq!(
                got.len(),
                pts.len(),
                "{name}: edge {ei} vertex count (got {got:?})"
            );
            for (pi, (gp, pp)) in got.iter().zip(pts.iter()).enumerate() {
                let ex = pp.arr()[0].num();
                let ey = pp.arr()[1].num();
                max_diff = max_diff.max((gp.0 - ex).abs()).max((gp.1 - ey).abs());
                close(gp.0, ex, &format!("{name}: edge {ei} pt {pi} x"));
                close(gp.1, ey, &format!("{name}: edge {ei} pt {pi} y"));
            }
            if let Some(el) = ee.get("label") {
                let ex = el.arr()[0].num();
                let ey = el.arr()[1].num();
                let lp = g.layout.edge_label_pos[ei]
                    .unwrap_or_else(|| panic!("{name}: edge {ei} label pos missing"));
                max_diff = max_diff.max((lp.0 - ex).abs()).max((lp.1 - ey).abs());
                close(lp.0, ex, &format!("{name}: edge {ei} label x"));
                close(lp.1, ey, &format!("{name}: edge {ei} label y"));
            }
        }

        // Compound cluster boxes in discovery order.
        let cexp = exp.at("clusters").arr();
        assert_eq!(
            g.layout.clusters.len(),
            cexp.len(),
            "{name}: cluster count mismatch"
        );
        for (ci, ce) in cexp.iter().enumerate() {
            let bb = ce.at("bb").arr();
            let e0 = (bb[0].arr()[0].num(), bb[0].arr()[1].num());
            let e1 = (bb[1].arr()[0].num(), bb[1].arr()[1].num());
            let gb = g.layout.clusters[ci].bb;
            max_diff = max_diff
                .max((gb.0.0 - e0.0).abs())
                .max((gb.0.1 - e0.1).abs())
                .max((gb.1.0 - e1.0).abs())
                .max((gb.1.1 - e1.1).abs());
            for (gi, ex, ey) in [(0, e0.0, e0.1), (1, e1.0, e1.1)] {
                let got = if gi == 0 { gb.0 } else { gb.1 };
                close(got.0, ex, &format!("{name}: cluster {ci} corner {gi} x"));
                close(got.1, ey, &format!("{name}: cluster {ci} corner {gi} y"));
            }
        }
    }

    // Option coverage is pinned by named fixtures.
    for required in [
        "single_node",
        "two_nodes_tb",
        "diamond_long_edge",
        "rankdir_bt",
        "rankdir_lr",
        "rankdir_rl",
        "cycle_greedy",
        "cycle_dfs",
        "cycle_greedy_diff",
        "cycle_dfs_diff",
        "ranker_ns_isolated",
        "ranker_lp_isolated",
        "ranker_tt_isolated",
        "align_ul",
        "align_ur",
        "align_dl",
        "align_dr",
        "rankalign_top",
        "rankalign_bottom",
        "spacing_custom",
        "margins",
        "labelpos_l",
        "labelpos_c",
        "labelpos_r",
        "long_edge_label",
        "multigraph_parallel",
        "parallel_no_cycle",
        "self_loop",
        "self_loop_label",
        "cluster_simple",
        "cluster_nested",
        "cluster_cross",
        "cluster_lr",
    ] {
        assert!(
            names.iter().any(|n| n == required),
            "missing golden fixture {required}"
        );
    }
    assert!(max_diff <= TOL, "max coordinate diff {max_diff} > {TOL}");
}

#[test]
fn options_individually_change_geometry() {
    // rankdir flips orientation.
    let tb = layout("digraph G { rankdir=TB; a; b; a -> b }");
    let bt = layout("digraph G { rankdir=BT; a; b; a -> b }");
    let lr = layout("digraph G { rankdir=LR; a; b; a -> b }");
    let rl = layout("digraph G { rankdir=RL; a; b; a -> b }");
    let p = |g: &Graph, n: &str| g.layout.pos[node_id(g, n)].unwrap();
    assert!(p(&tb, "a").1 > p(&tb, "b").1);
    assert!(p(&bt, "a").1 < p(&bt, "b").1);
    assert!(p(&lr, "a").0 < p(&lr, "b").0);
    assert!(p(&rl, "a").0 > p(&rl, "b").0);

    // align selects one of the four BK extreme alignments.
    let align_graph = |align: &str| {
        layout(&format!(
            "digraph G {{ align={align}; a [width=0.75]; b [width=1.25]; c [width=1.0,height=0.75]; d [width=1.0]; e [width=0.75,height=0.75]; a -> b; a -> c; b -> d; c -> d; a -> e; e -> d }}"
        ))
    };
    let ul = align_graph("UL");
    let dr = align_graph("DR");
    assert!(
        p(&ul, "a").0 != p(&dr, "a").0 || p(&ul, "b").0 != p(&dr, "b").0,
        "align UL/DR must change x coordinates"
    );

    // rankalign top/bottom changes vertical placement of shorter nodes.
    let rank_graph = |ra: &str| {
        layout(&format!(
            "digraph G {{ rankalign={ra}; a [height=0.5]; b [height=0.75]; c [width=1.25,height=1.0]; d [height=0.5]; a -> b; a -> c; b -> d; c -> d }}"
        ))
    };
    let top = rank_graph("top");
    let bottom = rank_graph("bottom");
    let center = rank_graph("center");
    assert!(p(&top, "b").1 > p(&bottom, "b").1);
    assert!(p(&center, "b").1 != p(&top, "b").1);

    // labelpos l/c/r changes edge label placement.
    let label_graph = |lp: &str| {
        layout(&format!(
            r#"digraph G {{ a [width=1.0,height=0.5]; b [width=1.0,height=0.5]; a -> b [label="x", width=60, height=20, labelpos={lp}, labeloffset=12] }}"#
        ))
    };
    let l = label_graph("l");
    let c = label_graph("c");
    let r = label_graph("r");
    let lx = |g: &Graph| g.layout.edge_label_pos[0].expect("label").0;
    assert!(
        lx(&l) < lx(&c),
        "labelpos l {} left of c {}",
        lx(&l),
        lx(&c)
    );
    assert!(
        lx(&c) < lx(&r),
        "labelpos c {} left of r {}",
        lx(&c),
        lx(&r)
    );

    // rankers differ on an isolated-node graph.
    let ranker_graph = |rk: &str| {
        layout(&format!(
            r#"digraph G {{ ranker="{rk}"; a; b; c; d; e; a -> b; a -> c; b -> d }}"#
        ))
    };
    let ns = ranker_graph("network-simplex");
    let lp = ranker_graph("longest-path");
    let tt = ranker_graph("tight-tree");
    assert!(p(&ns, "e").1 != p(&lp, "e").1);
    assert!(p(&tt, "e").1 == p(&ns, "e").1);
    assert!(p(&lp, "c").1 != p(&ns, "c").1);

    // acyclizers differ on a cyclic graph.
    let cyc_graph = |ac: &str| {
        layout(&format!(
            "digraph G {{ acyclicer={ac}; a; b; c; d; e; a -> b; b -> c; c -> a; b -> d; d -> e; e -> b }}"
        ))
    };
    let greedy = cyc_graph("greedy");
    let dfs = cyc_graph("dfs");
    let any_diff = (0..5).any(|i| {
        let id = i;
        greedy.layout.pos[id] != dfs.layout.pos[id]
    }) || (0..6).any(|ei| greedy.layout.splines[ei] != dfs.layout.splines[ei]);
    assert!(any_diff, "greedy and dfs FAS must differ on this graph");
}

#[test]
fn invalid_option_values_abort_with_clear_errors() {
    let cases = [
        (
            "digraph G { rankdir=XX; a -> b }",
            "dagre: rankdir 'XX' is not one of TB, BT, LR, RL",
        ),
        (
            "digraph G { align=XX; a -> b }",
            "dagre: align 'XX' is not one of UL, UR, DL, DR",
        ),
        (
            "digraph G { ranker=bogus; a -> b }",
            "dagre: ranker 'bogus' is not one of network-simplex, tight-tree, longest-path",
        ),
        (
            "digraph G { acyclicer=bogus; a -> b }",
            "dagre: acyclicer 'bogus' is not one of greedy, dfs",
        ),
        (
            "digraph G { rankalign=sideways; a -> b }",
            "dagre: rankalign 'sideways' is not one of top, center, bottom",
        ),
        (
            "digraph G { nodesep=-1; a -> b }",
            "dagre: nodesep '-1' is not a non-negative finite number",
        ),
        (
            "digraph G { edgesep=abc; a -> b }",
            "dagre: edgesep 'abc' is not a non-negative finite number",
        ),
        (
            "digraph G { ranksep=nan; a -> b }",
            "dagre: ranksep 'nan' is not a non-negative finite number",
        ),
        (
            "digraph G { marginx=-2; a -> b }",
            "dagre: marginx '-2' is not a non-negative finite number",
        ),
        (
            "digraph G { marginy=oops; a -> b }",
            "dagre: marginy 'oops' is not a non-negative finite number",
        ),
        (
            "digraph G { a -> b [labelpos=z] }",
            "dagre: edge 0 labelpos 'z' is not one of l, c, r",
        ),
        (
            "digraph G { a -> b [labeloffset=-2] }",
            "dagre: edge 0 labeloffset '-2' is not a non-negative finite number",
        ),
        (
            "digraph G { a -> b [width=-1] }",
            "dagre: edge 0 width '-1' is not a non-negative finite number",
        ),
        (
            "digraph G { a -> b [height=abc] }",
            "dagre: edge 0 height 'abc' is not a non-negative finite number",
        ),
        (
            "digraph G { a -> b [minlen=abc] }",
            "dagre: edge 0 minlen 'abc' is not a non-negative finite number",
        ),
        (
            "digraph G { a -> b [weight=oops] }",
            "dagre: edge 0 weight 'oops' is not a non-negative finite number",
        ),
    ];
    for (src, needle) in cases {
        let msg = aborted_message(src);
        assert!(msg.contains(needle), "expected {needle:?} in {msg:?}");
    }
}

#[test]
fn cluster_labels_boxes_and_text_labels() {
    let src = r#"digraph G {
        rankdir=TB;
        a [label="long node label"];
        b;
        c;
        a -> b [label="edge label"];
        b -> c;
        subgraph cluster_outer {
            label="Outer Cluster";
            a; b;
            subgraph cluster_inner {
                label="Inner";
                b;
            }
        }
    }"#;
    let g = layout(src);
    assert_eq!(g.layout.clusters.len(), 2, "outer + nested cluster");
    let a_bb = g.layout.node_geom[node_id(&g, "a")].expect("a geom").bb;
    let b_bb = g.layout.node_geom[node_id(&g, "b")].expect("b geom").bb;
    let inner = g.layout.clusters[1].bb;
    let outer = g.layout.clusters[0].bb;
    assert!(
        inner.0.0 <= b_bb.0.0 + TOL
            && inner.0.1 <= b_bb.0.1 + TOL
            && inner.1.0 >= b_bb.1.0 - TOL
            && inner.1.1 >= b_bb.1.1 - TOL,
        "inner cluster box {inner:?} must contain b box {b_bb:?}"
    );
    assert!(
        outer.0.0 <= a_bb.0.0 + TOL
            && outer.0.1 <= a_bb.0.1 + TOL
            && outer.1.0 >= a_bb.1.0 - TOL
            && outer.1.1 >= a_bb.1.1 - TOL
            && outer.0.0 <= inner.0.0 + TOL
            && outer.1.0 >= inner.1.0 - TOL,
        "outer cluster box {outer:?} must contain a and inner"
    );
    for (ci, c) in g.layout.clusters.iter().enumerate() {
        let lp = c
            .label_pos
            .unwrap_or_else(|| panic!("cluster {ci} label pos"));
        let dim = c
            .label_dimen
            .unwrap_or_else(|| panic!("cluster {ci} label dimen"));
        assert!(dim.0 > 0.0 && dim.1 > 0.0, "cluster label measured");
        assert!(
            lp.0 >= c.bb.0.0 && lp.0 <= c.bb.1.0 && lp.1 >= c.bb.0.1 && lp.1 <= c.bb.1.1,
            "cluster {ci} label {lp:?} inside {:?}",
            c.bb
        );
    }
    let a_w = a_bb.1.0 - a_bb.0.0;
    assert!(a_w > 54.0, "long node label widened the node: {a_w}");
    assert!(g.layout.edge_label_pos[0].is_some(), "edge label placed");
    // Graph viewport covers nodes, edges, labels and clusters.
    let bb = g.layout.bb;
    for id in 0..g.iter_nodes().count() {
        let b = g.layout.node_geom[id].expect("node geom").bb;
        assert!(bb.0.0 <= b.0.0 + TOL && bb.0.1 <= b.0.1 + TOL);
        assert!(bb.1.0 >= b.1.0 - TOL && bb.1.1 >= b.1.1 - TOL);
    }
    for s in g.layout.splines.iter().flatten() {
        for b in &s.list {
            for p in &b.list {
                assert!(p.0.is_finite() && p.1.is_finite());
                assert!(bb.0.0 <= p.0 + TOL && bb.1.0 >= p.0 - TOL);
                assert!(bb.0.1 <= p.1 + TOL && bb.1.1 >= p.1 - TOL);
            }
        }
    }
    for c in &g.layout.clusters {
        assert!(bb.0.0 <= c.bb.0.0 + TOL && bb.1.0 >= c.bb.1.0 - TOL);
        assert!(bb.0.1 <= c.bb.0.1 + TOL && bb.1.1 >= c.bb.1.1 - TOL);
    }
}

#[test]
fn deterministic_and_finite_geometry() {
    let src = r#"digraph G {
        rankdir=LR; nodesep=31; edgesep=11; ranksep=47; align=DR; ranker="tight-tree"; acyclicer=dfs;
        a [width=1.0,height=0.5];
        b [width=1.25,height=0.75];
        c [width=1.0,height=0.75];
        d [width=0.75,height=0.5];
        a -> b [label="x", width=42, height=16, labelpos=l, labeloffset=8];
        b -> c [weight=3];
        c -> a;
        c -> d [minlen=2];
        d -> d;
        subgraph cluster_c { label="C"; b; c; }
    }"#;
    let g1 = layout(src);
    let g2 = layout(src);
    assert_eq!(g1.layout.pos, g2.layout.pos);
    assert_eq!(g1.layout.node_geom, g2.layout.node_geom);
    assert_eq!(g1.layout.splines, g2.layout.splines);
    assert_eq!(g1.layout.edge_label_pos, g2.layout.edge_label_pos);
    assert_eq!(g1.layout.clusters, g2.layout.clusters);
    assert_eq!(g1.layout.bb, g2.layout.bb);
    for p in g1.layout.pos.iter().flatten() {
        assert!(p.0.is_finite() && p.1.is_finite());
    }
    for s in g1.layout.splines.iter().flatten() {
        for b in &s.list {
            for p in &b.list {
                assert!(p.0.is_finite() && p.1.is_finite());
            }
        }
    }
    for p in g1.layout.edge_label_pos.iter().flatten() {
        assert!(p.0.is_finite() && p.1.is_finite());
    }
    for c in &g1.layout.clusters {
        for p in [c.bb.0, c.bb.1] {
            assert!(p.0.is_finite() && p.1.is_finite());
        }
    }
}

#[test]
fn empty_and_single_node_graphs_are_finite() {
    let empty = layout("digraph G {}");
    assert!(empty.layout.pos.is_empty());
    assert!(empty.layout.bb.0.0.is_finite());
    let single = layout("digraph G { solo [width=1.0,height=0.5] }");
    let id = node_id(&single, "solo");
    let p = single.layout.pos[id].expect("single node placed");
    assert!(p.0.is_finite() && p.1.is_finite());
    let geom = single.layout.node_geom[id].expect("single node geom");
    close(geom.bb.1.0 - geom.bb.0.0, 72.0, "single node width");
    close(geom.bb.1.1 - geom.bb.0.1, 36.0, "single node height");
}

#[test]
fn svg_render_dagre_layout() {
    let src = r#"digraph G {
        rankdir=LR;
        subgraph cluster_group { label="Group"; a [label="alpha"]; b; }
        a -> b [label="edge"];
        b -> b;
    }"#;
    let mut g = parse_dot(src).expect("parse");
    let job = gvc::Job {
        engine: Engine::Dagre,
        format: gvc::Format::Svg,
        diagnostics: RefCell::new(graphviz::layout::Diagnostics::default()),
        y_invert: false,
        subgraph_layouts: false,
    };
    job.layout(&mut g).expect("dagre layout via job");
    assert!(g.layout.splines.iter().all(|s| s.is_some()));
    assert!(g.layout.edge_label_pos.iter().all(|p| p.is_some()));
    let mut out = Vec::new();
    job.render(&mut g, &mut out).expect("render svg");
    let svg = String::from_utf8(out).expect("utf8 svg");
    assert!(svg.contains("<svg"), "svg root expected");
    assert!(svg.contains("alpha"), "node label rendered");
    assert!(svg.contains("edge"), "edge label rendered");
    assert!(
        svg.contains("<path") || svg.contains("<polygon"),
        "edge geometry rendered"
    );
}
