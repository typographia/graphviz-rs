//! ELK graph engines (elk-force, elk-stress, elk-radial, elk-mrtree) behind
//! the opt-in layout-elk-graph feature.
#![cfg(feature = "layout-elk-graph")]
use drawing_ir::schema_gen;
use graphviz::cgraph::model::Graph;
use graphviz::cgraph::parser::parse_dot;
use graphviz::gvc::{self, Engine};
use std::collections::HashMap;

fn layout(source: &str, engine: Engine) -> Graph {
    let mut g = parse_dot(source).expect("parse");
    gvc::layout(&mut g, engine).expect("layout");
    g
}

fn named_positions(g: &Graph) -> HashMap<String, (f64, f64)> {
    let mut out = HashMap::new();
    for (id, node) in g.iter_nodes() {
        let p = g.layout.pos[id].expect("placed");
        out.insert(node.name.clone(), p);
    }
    out
}

fn failure_message(e: gvc::LayoutFailure) -> String {
    match e {
        gvc::LayoutFailure::Aborted { message, .. } => message.to_string(),
        other => format!("{other:?}"),
    }
}

const FORCE_GRAPH: &str = "digraph G { a -> b; b -> c; c -> a; a -> d; d -> e; e -> f; b -> f }";
const RADIAL_GRAPH: &str = "digraph R { a -> b; a -> c; b -> d; b -> e; c -> f; c -> g; d -> h }";
const MRTREE_FOREST: &str = "digraph F { r1 -> a; r1 -> b; a -> c; r2 -> d; r2 -> e; e -> f }";
const FAN_GRAPH: &str = "digraph G { a -> b; a -> c; a -> d; b -> e; c -> f; d -> g }";

#[test]
fn elk_graph_engines_are_registered_and_parse() {
    let manifest = include_str!("../Cargo.toml");
    assert!(manifest.contains("layout-elk-graph = ["));
    for (ir_name, engine_name, family, engine) in [
        ("elk.force", "elk-force", "force", Engine::ElkForce),
        ("elk.stress", "elk-stress", "stress", Engine::ElkStress),
        ("elk.radial", "elk-radial", "radial", Engine::ElkRadial),
        ("elk.mrtree", "elk-mrtree", "tree", Engine::ElkMrTree),
    ] {
        let alg = schema_gen::algorithm(ir_name).expect("registered");
        assert_eq!(alg.name, ir_name);
        assert_eq!(alg.family, family);
        assert_eq!(alg.provider, "layout-elk-graph");
        assert!(alg.open, "{ir_name} declares an open ELK option set");
        assert_eq!(Engine::parse(engine_name), Some(engine));
        assert_eq!(engine.name(), engine_name);
        assert!(
            gvc::layout_plugin_list()
                .split(' ')
                .all(|n| n != engine_name),
            "{engine_name} must stay out of the reference engine list"
        );
    }
}

#[test]
fn elk_graph_engines_are_finite_deterministic_and_render() {
    for (name, engine, source) in [
        ("elk-force", Engine::ElkForce, FORCE_GRAPH),
        ("elk-stress", Engine::ElkStress, FORCE_GRAPH),
        ("elk-radial", Engine::ElkRadial, RADIAL_GRAPH),
        ("elk-mrtree", Engine::ElkMrTree, MRTREE_FOREST),
    ] {
        let first = layout(source, engine);
        let second = layout(source, engine);
        assert_eq!(
            first.layout.pos, second.layout.pos,
            "{name}: layout must be deterministic"
        );
        assert!(!first.layout.pos.is_empty());
        let mut min_x = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for (i, p) in first.layout.pos.iter().enumerate() {
            let (x, y) = p.unwrap_or_else(|| panic!("{name}: node {i} unplaced"));
            assert!(
                x.is_finite() && y.is_finite(),
                "{name}: node {i} has non-finite position ({x}, {y})"
            );
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
        assert!(
            max_x - min_x < 100_000.0 && max_y - min_y < 100_000.0,
            "{name}: layout exploded"
        );
        let mut svg = Vec::new();
        graphviz::render::svg::render_svg(&first, &mut svg, false).expect("svg render");
        let text = String::from_utf8(svg).expect("utf8 svg");
        assert!(text.contains("<svg"), "{name}: expected SVG output");
        assert!(
            text.contains("a") || text.contains("r1") || text.contains("r2"),
            "{name}: rendered SVG has no node labels"
        );
    }
}

#[test]
fn elk_force_and_stress_spread_nodes() {
    for (name, engine) in [
        ("elk-force", Engine::ElkForce),
        ("elk-stress", Engine::ElkStress),
    ] {
        let g = layout(FAN_GRAPH, engine);
        let n = g.iter_nodes().count();
        let mut pts = Vec::with_capacity(n);
        for id in 0..n {
            pts.push(g.layout.pos[id].expect("placed"));
        }
        // Every node gets an identically zero self-distance only; distinct
        // nodes must be visibly separated and cover some area.
        let mut min_pair = f64::INFINITY;
        let mut max_pair = 0.0f64;
        for i in 0..n {
            for j in (i + 1)..n {
                let d = ((pts[i].0 - pts[j].0).powi(2) + (pts[i].1 - pts[j].1).powi(2)).sqrt();
                assert!(d > 1e-3, "{name}: nodes {i} and {j} coincide");
                min_pair = min_pair.min(d);
                max_pair = max_pair.max(d);
            }
        }
        assert!(
            min_pair > 20.0,
            "{name}: nodes overlap/pack too tight: {min_pair}"
        );
        assert!(
            max_pair > 100.0,
            "{name}: layout did not spread: {max_pair}"
        );
        let xs: Vec<f64> = pts.iter().map(|p| p.0).collect();
        let ys: Vec<f64> = pts.iter().map(|p| p.1).collect();
        let width = xs.iter().fold(f64::NEG_INFINITY, |a, &b| a.max(b))
            - xs.iter().fold(f64::INFINITY, |a, &b| a.min(b));
        let height = ys.iter().fold(f64::NEG_INFINITY, |a, &b| a.max(b))
            - ys.iter().fold(f64::INFINITY, |a, &b| a.min(b));
        assert!(
            width > 50.0 && height > 50.0,
            "{name}: two-dimensional spread expected ({width}x{height})"
        );
    }
}

#[test]
fn elk_radial_puts_each_depth_on_its_ring() {
    let g = layout(RADIAL_GRAPH, Engine::ElkRadial);
    let pos = named_positions(&g);
    let root = pos["a"];
    let depth = [
        ("a", 0usize),
        ("b", 1),
        ("c", 1),
        ("d", 2),
        ("e", 2),
        ("f", 2),
        ("g", 2),
        ("h", 3),
    ];
    let radius = |name: &str| {
        let p = pos[name];
        ((p.0 - root.0).powi(2) + (p.1 - root.1).powi(2)).sqrt()
    };
    let by_depth = |d: usize| -> Vec<f64> {
        depth
            .iter()
            .filter(|(_, dd)| *dd == d)
            .map(|(name, _)| radius(name))
            .collect()
    };
    for d in 0..=3 {
        let radii = by_depth(d);
        for &r in &radii {
            assert!(
                (r - radii[0]).abs() < 1e-6,
                "depth {d} nodes not on one ring: {radii:?}"
            );
        }
    }
    assert!(radius("a").abs() < 1e-9, "root must sit at ring center");
    let r1 = by_depth(1)[0];
    let r2 = by_depth(2)[0];
    let r3 = by_depth(3)[0];
    assert!(r1 > 1.0, "depth 1 must be off center: {r1}");
    assert!(r2 > r1 + 1e-6, "deeper ring must be farther: {r2} <= {r1}");
    assert!(r3 > r2 + 1e-6, "deeper ring must be farther: {r3} <= {r2}");
    // Evenly spaced angles on each multi-node ring.
    for d in [1usize, 2] {
        let ring: Vec<f64> = depth
            .iter()
            .filter(|(_, dd)| *dd == d)
            .map(|(name, _)| {
                let p = pos[*name];
                (p.0 - root.0).atan2(p.1 - root.1)
            })
            .collect();
        let mut angles: Vec<f64> = ring
            .iter()
            .map(|a| a.rem_euclid(std::f64::consts::TAU))
            .collect();
        angles.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let expected = std::f64::consts::TAU / angles.len() as f64;
        for i in 0..angles.len() {
            let next = if i + 1 < angles.len() {
                angles[i + 1]
            } else {
                angles[0] + std::f64::consts::TAU
            };
            assert!(
                ((next - angles[i]) - expected).abs() < 1e-6,
                "depth {d} angles not evenly spaced: {angles:?}"
            );
        }
    }
}

fn node_box(p: (f64, f64)) -> ((f64, f64), (f64, f64)) {
    let (w, h) = (0.75 * 72.0, 0.5 * 72.0);
    (
        (p.0 - w / 2.0, p.1 - h / 2.0),
        (p.0 + w / 2.0, p.1 + h / 2.0),
    )
}

fn boxes_overlap(a: ((f64, f64), (f64, f64)), b: ((f64, f64), (f64, f64))) -> bool {
    a.0.0 < b.1.0 - 1e-6 && b.0.0 < a.1.0 - 1e-6 && a.0.1 < b.1.1 - 1e-6 && b.0.1 < a.1.1 - 1e-6
}

#[test]
fn elk_mrtree_lays_forest_roots_in_a_row_without_overlap() {
    let g = layout(MRTREE_FOREST, Engine::ElkMrTree);
    let pos = named_positions(&g);
    let r1 = pos["r1"];
    let r2 = pos["r2"];
    assert!(
        (r1.1 - r2.1).abs() < 1e-6,
        "forest roots must share one depth row: {r1:?} vs {r2:?}"
    );
    assert!(
        r1.0 < r2.0,
        "components ordered left to right: {r1:?} vs {r2:?}"
    );
    assert!(pos["a"].1 < r1.1 && pos["c"].1 < pos["a"].1);
    assert!(pos["e"].1 < r2.1 && pos["f"].1 < pos["e"].1);
    let names: Vec<&String> = pos.keys().collect();
    for i in 0..names.len() {
        for j in (i + 1)..names.len() {
            let a = node_box(pos[names[i]]);
            let b = node_box(pos[names[j]]);
            assert!(
                !boxes_overlap(a, b),
                "nodes {} and {} overlap: {a:?} vs {b:?}",
                names[i],
                names[j]
            );
        }
    }

    let mut cycle = parse_dot("digraph C { a -> b; b -> c; c -> a }").expect("parse");
    let msg = failure_message(
        gvc::layout(&mut cycle, Engine::ElkMrTree).expect_err("cycle must be rejected"),
    );
    assert!(msg.contains("elk mrtree requires a tree input"), "{msg}");
    assert!(
        msg.contains("cycle") || msg.contains("extra edges"),
        "{msg}"
    );

    let mut self_loop = parse_dot("digraph S { a -> b; b -> b }").expect("parse");
    let msg = failure_message(
        gvc::layout(&mut self_loop, Engine::ElkMrTree).expect_err("self loop must be rejected"),
    );
    assert!(msg.contains("elk mrtree requires a tree input"), "{msg}");
    assert!(msg.contains("self loop"), "{msg}");

    let mut extra = parse_dot("digraph E { a -> b; a -> c; b -> d; c -> d }").expect("parse");
    let msg = failure_message(
        gvc::layout(&mut extra, Engine::ElkMrTree).expect_err("diamond is not a tree"),
    );
    assert!(msg.contains("elk mrtree requires a tree input"), "{msg}");
    assert!(
        msg.contains("cycle") || msg.contains("extra edges"),
        "{msg}"
    );
}
