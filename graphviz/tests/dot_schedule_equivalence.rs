//! T-074(a) byte-equivalence gate: the atomic `layout(dot)` entry and the
//! data-driven layout-level phase schedule must produce identical layout rows
//! and SVG bytes.
#![cfg(feature = "layout-dot")]

use graphviz::cgraph::model::{AttrCat, Graph};
use graphviz::cgraph::parser::parse_dot;
use graphviz::common::map_bool;
use graphviz::common::shape::html::find_charset;
use graphviz::gvc::{self, Engine};
use graphviz::layout::LayoutCtx;
use graphviz::layout::dot::dotinit::dot_layout_entry;
use graphviz::layout::dot::schedule::dot_layout_entry_via_schedule;
use graphviz::render::svg::render_svg;

const MINIMAL: &str = r#"digraph G { a -> b }"#;

const DIAMOND: &str = r#"digraph G {
  a -> b;
  a -> c;
  b -> d;
  c -> d;
}"#;

const LABELS: &str = r#"digraph labels {
  node [shape=box, style="rounded,filled", fillcolor=lightyellow];
  a [label="{a|b|c}"];
  b [label=<<b>bold</b> <i>html</i>>, shape=plaintext];
  a -> b [label="edge label", taillabel="tail", headlabel="head", xlabel="xl"];
}"#;

const CLUSTERS: &str = r#"digraph clusters {
  compound=true;
  subgraph cluster_a {
    label="A";
    a1 -> a2;
    subgraph cluster_inner {
      label="Inner";
      i1 -> i2;
    }
  }
  b -> a1;
  subgraph cluster_b { label="B"; b1; }
  a2 -> b1;
}"#;

const SELF_LOOPS: &str = r#"digraph loops {
  a -> a;
  a -> b;
  b -> b [label="self"];
  b -> a;
}"#;

const MULTI_EDGES: &str = r#"digraph multi {
  a -> b;
  a -> b [label="second"];
  a -> b [weight=5, color=red];
  b -> c;
}"#;

const FLAT_EDGES: &str = r#"digraph flat {
  rankdir=LR;
  a -> b;
  { rank=same; b; c; }
  b -> d;
  c -> d;
  a -> c [constraint=false];
}"#;

const PORTS: &str = r#"digraph ports {
  node [shape=record];
  a [label="{<p1>one|<p2>two}"];
  b [label="{<q1>three|<q2>four}"];
  a:p1 -> b:q2;
  a:p2 -> a:p2;
}"#;

const DISCONNECTED: &str = r#"digraph parts {
  a -> b;
  c -> d;
  e;
}"#;

const PACK: &str = r#"digraph parts {
  pack=true;
  a -> b;
  c -> d;
  e;
}"#;

const PACK_ARRAY: &str = r#"digraph parts {
  pack=true;
  packmode=array;
  a -> b;
  c -> d;
  e;
  f;
}"#;

const UNDIRECTED: &str = r#"graph U {
  a -- b [label="q"];
  b -- c;
  c -- c [label="loop"];
}"#;

const PHASE1: &str = r#"digraph p1 { phase=1; a -> b; }"#;
const PHASE2: &str = r#"digraph p2 { phase=2; a -> b; b -> c; }"#;
const PHASE3: &str = r#"digraph p3 { phase=3; a -> b; b -> c; }"#;

const NEWRANK: &str = r#"digraph nr {
  newrank=true;
  subgraph cluster_x { label="X"; a -> b; }
  c -> a;
}"#;

const ORTHO: &str = r#"digraph o {
  splines=ortho;
  a -> b;
  a -> c;
  b -> d;
  c -> d;
}"#;

fn fixtures() -> Vec<(&'static str, &'static str)> {
    vec![
        ("minimal", MINIMAL),
        ("diamond", DIAMOND),
        ("labels", LABELS),
        ("clusters", CLUSTERS),
        ("self_loops", SELF_LOOPS),
        ("multi_edges", MULTI_EDGES),
        ("flat_edges", FLAT_EDGES),
        ("ports", PORTS),
        ("disconnected", DISCONNECTED),
        ("pack", PACK),
        ("pack_array", PACK_ARRAY),
        ("undirected", UNDIRECTED),
        ("phase1", PHASE1),
        ("phase2", PHASE2),
        ("phase3", PHASE3),
        ("newrank", NEWRANK),
        ("ortho", ORTHO),
    ]
}

fn prepare(source: &str) -> Graph {
    let mut graph = parse_dot(source).expect("parse dot");
    graph.layout.charset = find_charset(&graph);
    graph
}

fn atomic(source: &str) -> Graph {
    let mut graph = prepare(source);
    let mut ctx = LayoutCtx::default();
    ctx.concentrate = map_bool(
        graph
            .attr(&[], AttrCat::Graph, "concentrate")
            .unwrap_or_default(),
    );
    dot_layout_entry(&mut graph, &mut ctx).expect("atomic dot layout");
    graph
}

fn scheduled(source: &str) -> Graph {
    let mut graph = prepare(source);
    let mut ctx = LayoutCtx::default();
    ctx.concentrate = map_bool(
        graph
            .attr(&[], AttrCat::Graph, "concentrate")
            .unwrap_or_default(),
    );
    dot_layout_entry_via_schedule(&mut graph, &mut ctx).expect("scheduled dot layout");
    graph
}

fn svg(graph: &Graph, inline: bool) -> Vec<u8> {
    let mut out = Vec::new();
    render_svg(graph, &mut out, inline).expect("render svg");
    out
}

#[test]
fn schedule_matches_atomic_layout_and_svg() {
    for (name, source) in fixtures() {
        let atomic = atomic(source);
        let scheduled = scheduled(source);
        assert_eq!(
            atomic.layout, scheduled.layout,
            "{name}: layout rows differ between atomic and scheduled dot"
        );
        for inline in [false, true] {
            assert_eq!(
                svg(&atomic, inline),
                svg(&scheduled, inline),
                "{name}: SVG bytes differ (inline={inline})"
            );
        }
    }
}

#[test]
fn production_dot_entry_matches_atomic_layout_and_svg() {
    for (name, source) in fixtures() {
        let atomic = atomic(source);
        let mut production = prepare(source);
        gvc::layout(&mut production, Engine::Dot).expect("production dot layout");
        assert_eq!(
            atomic.layout, production.layout,
            "{name}: production dot layout differs from atomic"
        );
        assert_eq!(
            svg(&atomic, false),
            svg(&production, false),
            "{name}: production dot SVG differs from atomic"
        );
    }
}

#[test]
fn schedule_run_is_deterministic() {
    for (name, source) in fixtures() {
        let first = scheduled(source);
        let second = scheduled(source);
        assert_eq!(
            first.layout, second.layout,
            "{name}: layout not deterministic"
        );
        assert_eq!(
            svg(&first, false),
            svg(&second, false),
            "{name}: SVG not deterministic"
        );
    }
}
