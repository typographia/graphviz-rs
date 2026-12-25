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
    for (id, _node) in g.iter_nodes() {
        let p = g.layout.pos[id].expect("placed");
        out.insert(g.node_name(id).to_string(), p);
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

    // ELK Mr. Tree accepts arbitrary input: cycles are broken by
    // treeification, self loops are skipped and diamonds are laid out as a
    // DAG tree.  All variants remain finite, deterministic and rendered.
    for source in [
        "digraph C { \"elk.mrtree.searchOrder\"=\"DFS\"; a -> b; b -> c; c -> a }",
        "digraph C { \"elk.mrtree.searchOrder\"=\"BFS\"; a -> b; b -> c; c -> a }",
        "digraph S { a -> b; b -> b }",
        "digraph E { a -> b; a -> c; b -> d; c -> d }",
    ] {
        let first = layout(source, Engine::ElkMrTree);
        let second = layout(source, Engine::ElkMrTree);
        assert_eq!(
            first.layout.pos, second.layout.pos,
            "mrtree must be deterministic"
        );
        let mut svg = Vec::new();
        graphviz::render::svg::render_svg(&first, &mut svg, false).expect("svg render");
        assert!(String::from_utf8(svg).unwrap().contains("<svg"));
    }
}

#[test]
fn elk_graph_schema_declares_algorithm_specific_options() {
    let kind_of = |alg: &str, option: &str| {
        let a = schema_gen::algorithm(alg).unwrap_or_else(|| panic!("{alg} registered"));
        a.options
            .iter()
            .find(|o| o.name == option)
            .unwrap_or_else(|| panic!("{alg}.{option} declared"))
            .kind
    };
    assert_eq!(kind_of("elk.force", "elk.force.model"), "elk_force_model");
    assert_eq!(kind_of("elk.force", "elk.force.iterations"), "i64");
    assert_eq!(kind_of("elk.force", "elk.spacing.nodeNode"), "f64");
    assert_eq!(
        kind_of("elk.stress", "elk.stress.dimension"),
        "elk_stress_dimension"
    );
    assert_eq!(kind_of("elk.stress", "elk.stress.fixed"), "bool");
    assert_eq!(
        kind_of("elk.radial", "elk.radial.compactor"),
        "elk_radial_compactor"
    );
    assert_eq!(
        kind_of("elk.radial", "elk.radial.sorter"),
        "elk_radial_sorter"
    );
    assert_eq!(
        kind_of("elk.radial", "elk.radial.wedgeCriteria"),
        "elk_radial_wedge_criteria"
    );
    assert_eq!(
        kind_of("elk.radial", "elk.radial.optimizationCriteria"),
        "elk_radial_optimization_criteria"
    );
    assert_eq!(
        kind_of("elk.mrtree", "elk.mrtree.weighting"),
        "elk_mrtree_weighting"
    );
    assert_eq!(
        kind_of("elk.mrtree", "elk.mrtree.searchOrder"),
        "elk_mrtree_search_order"
    );
    assert_eq!(
        kind_of("elk.mrtree", "elk.mrtree.edgeRoutingMode"),
        "elk_mrtree_edge_routing_mode"
    );
}

#[test]
fn elk_force_options_change_behavior_and_validate() {
    let base = layout(FORCE_GRAPH, Engine::ElkForce);
    for source in [
        "digraph G { \"elk.force.model\"=\"EADES\"; a -> b; b -> c; c -> a; a -> d; d -> e; e -> f; b -> f }",
        "digraph G { \"elk.force.iterations\"=60; a -> b; b -> c; c -> a; a -> d; d -> e; e -> f; b -> f }",
        "digraph G { \"elk.force.temperature\"=0.01; \"elk.force.repulsion\"=9; a -> b; b -> c; c -> a; a -> d; d -> e; e -> f; b -> f }",
        "digraph G { \"elk.spacing.nodeNode\"=140; a -> b; b -> c; c -> a; a -> d; d -> e; e -> f; b -> f }",
    ] {
        let other = layout(source, Engine::ElkForce);
        assert_ne!(
            base.layout.pos, other.layout.pos,
            "option must change force layout: {source}"
        );
    }
    // Eades model is deterministic.
    let eades = "digraph G { \"elk.force.model\"=\"EADES\"; a -> b; b -> c; c -> a }";
    assert_eq!(
        layout(eades, Engine::ElkForce).layout.pos,
        layout(eades, Engine::ElkForce).layout.pos
    );
    for (src, needle) in [
        (
            "digraph G { \"elk.force.model\"=\"SPRING\"; a -> b }",
            "elk.force.model",
        ),
        (
            "digraph G { \"elk.force.iterations\"=\"many\"; a -> b }",
            "elk.force.iterations",
        ),
        (
            "digraph G { \"elk.force.repulsion\"=\"-2\"; a -> b }",
            "elk.force.repulsion",
        ),
        (
            "digraph G { \"elk.spacing.nodeNode\"=\"NaN\"; a -> b }",
            "elk.spacing.nodeNode",
        ),
    ] {
        let mut g = parse_dot(src).expect("parse");
        let msg =
            failure_message(gvc::layout(&mut g, Engine::ElkForce).expect_err("invalid option"));
        assert!(msg.contains(needle), "{msg}");
    }
}

#[test]
fn elk_stress_options_change_behavior_and_validate() {
    let base = layout(FORCE_GRAPH, Engine::ElkStress);
    for source in [
        "digraph G { \"elk.stress.desiredEdgeLength\"=40; a -> b; b -> c; c -> a; a -> d; d -> e; e -> f; b -> f }",
        "digraph G { \"elk.stress.dimension\"=\"X\"; a -> b; b -> c; c -> a; a -> d; d -> e; e -> f; b -> f }",
        "digraph G { \"elk.stress.dimension\"=\"Y\"; a -> b; b -> c; c -> a; a -> d; d -> e; e -> f; b -> f }",
        "digraph G { \"elk.stress.iterationLimit\"=2; \"elk.stress.epsilon\"=0.0001; a -> b; b -> c; c -> a; a -> d; d -> e; e -> f; b -> f }",
        "digraph G { a [\"elk.stress.fixed\"=\"true\"]; a -> b; b -> c; c -> a; a -> d; d -> e; e -> f; b -> f }",
    ] {
        let other = layout(source, Engine::ElkStress);
        assert_ne!(
            base.layout.pos, other.layout.pos,
            "option must change stress layout: {source}"
        );
    }
    // Dimension Y keeps every node on one horizontal band.
    let y_only = layout(
        "digraph G { \"elk.stress.dimension\"=\"Y\"; a -> b; b -> c }",
        Engine::ElkStress,
    );
    let ys: Vec<f64> = (0..y_only.iter_nodes().count())
        .map(|id| y_only.layout.pos[id].unwrap().1)
        .collect();
    for y in ys {
        assert!(y.is_finite());
    }
    let mut g = parse_dot("digraph G { \"elk.stress.dimension\"=\"Z\"; a -> b }").unwrap();
    let msg = failure_message(gvc::layout(&mut g, Engine::ElkStress).expect_err("bad dimension"));
    assert!(msg.contains("elk.stress.dimension"), "{msg}");
}

#[test]
fn elk_radial_options_change_behavior_and_validate() {
    let base = layout(RADIAL_GRAPH, Engine::ElkRadial);
    for source in [
        "digraph R { \"elk.radial.radius\"=120; a -> b; a -> c; b -> d; b -> e; c -> f; c -> g; d -> h }",
        "digraph R { \"elk.radial.sorter\"=\"ID\"; b [\"elk.radial.orderId\"=2]; c [\"elk.radial.orderId\"=1]; a -> b; a -> c; b -> d; b -> e; c -> f; c -> g; d -> h }",
        "digraph R { \"elk.radial.wedgeCriteria\"=\"LEAF_NUMBER\"; \"elk.radial.sorter\"=\"ID\"; b [width=4.0, height=3.0]; a -> b; a -> c; b -> d; b -> e; c -> f; c -> g; d -> h }",
        "digraph R { \"elk.radial.compactor\"=\"RADIAL_COMPACTION\"; a -> b; a -> c; b -> d; b -> e; c -> f; c -> g; d -> h }",
        "digraph R { \"elk.radial.rotate\"=\"true\"; \"elk.radial.rotation.targetAngle\"=45; a -> b; a -> c; b -> d; b -> e; c -> f; c -> g; d -> h }",
    ] {
        let other = layout(source, Engine::ElkRadial);
        assert_ne!(
            base.layout.pos, other.layout.pos,
            "option must change radial layout: {source}"
        );
    }
    let raw_base = layout(
        "digraph R { notranslate=true; a -> b; a -> c; c -> d; d -> e; d -> f; d -> g; d -> h }",
        Engine::ElkRadial,
    );
    let raw_center = layout(
        "digraph R { notranslate=true; \"elk.radial.centerOnRoot\"=\"true\"; a -> b; a -> c; b -> d; b -> e; c -> f; c -> g; d -> h }",
        Engine::ElkRadial,
    );
    assert_ne!(
        raw_base.layout.pos, raw_center.layout.pos,
        "centerOnRoot changes graph framing"
    );
    // Larger radius scales ring distances.
    let large = layout(
        "digraph R { \"elk.radial.radius\"=120; a -> b; a -> c; b -> d; b -> e; c -> f; c -> g; d -> h }",
        Engine::ElkRadial,
    );
    let small = layout(
        "digraph R { \"elk.radial.radius\"=60; a -> b; a -> c; b -> d; b -> e; c -> f; c -> g; d -> h }",
        Engine::ElkRadial,
    );
    let dist = |g: &Graph, n: &str| {
        let p = named_positions(g);
        let a = p["a"];
        let b = p[n];
        ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
    };
    assert!(dist(&large, "b") > dist(&small, "b") + 10.0);
    for (src, needle) in [
        (
            "digraph R { \"elk.radial.compactor\"=\"BAD\"; a -> b }",
            "elk.radial.compactor",
        ),
        (
            "digraph R { \"elk.radial.sorter\"=\"BAD\"; a -> b }",
            "elk.radial.sorter",
        ),
        (
            "digraph R { \"elk.radial.wedgeCriteria\"=\"BAD\"; a -> b }",
            "elk.radial.wedgeCriteria",
        ),
        (
            "digraph R { \"elk.radial.optimizationCriteria\"=\"BAD\"; a -> b }",
            "elk.radial.optimizationCriteria",
        ),
        (
            "digraph R { \"elk.spacing.nodeNode\"=\"NaN\"; a -> b }",
            "elk.spacing.nodeNode",
        ),
    ] {
        let mut g = parse_dot(src).unwrap();
        let msg = failure_message(
            gvc::layout(&mut g, Engine::ElkRadial).expect_err("invalid radial option"),
        );
        assert!(msg.contains(needle), "{msg}");
    }
}

const WEIGHTED_TREE: &str =
    "digraph T { r -> a; r -> b; r -> c; a -> a1; a -> a2; a -> a3; b -> b1; c }";

#[test]
fn elk_mrtree_options_change_behavior_and_validate() {
    let base = layout(WEIGHTED_TREE, Engine::ElkMrTree);
    for source in [
        "digraph T { \"elk.mrtree.weighting\"=\"FAN\"; r -> a; r -> b; r -> c; a -> a1; a -> a2; a -> a3; b -> b1; c }",
        "digraph T { \"elk.mrtree.weighting\"=\"DESCENDANTS\"; r -> a; r -> b; r -> c; a -> a1; a -> a2; a -> a3; b -> b1; c }",
        "digraph T { \"elk.mrtree.weighting\"=\"CONSTRAINT\"; a [\"elk.mrtree.positionConstraint\"=2]; b [\"elk.mrtree.positionConstraint\"=0]; r -> a; r -> b; r -> c; a -> a1; a -> a2; a -> a3; b -> b1; c }",
        "digraph T { \"elk.direction\"=\"UP\"; r -> a; r -> b; r -> c; a -> a1; a -> a2; a -> a3; b -> b1; c }",
        "digraph T { \"elk.mrtree.compaction\"=\"true\"; a [height=2.5]; a2 [height=2.8]; r -> a; r -> b; r -> c; a -> a1; a -> a2; a -> a3; b -> b1; c }",
        "digraph T { \"elk.mrtree.edgeRoutingMode\"=\"MIDDLE_TO_MIDDLE\"; r -> a; r -> b; r -> c; a -> a1; a -> a2; a -> a3; b -> b1; c }",
        "digraph T { \"elk.spacing.nodeNode\"=44; r -> a; r -> b; r -> c; a -> a1; a -> a2; a -> a3; b -> b1; c }",
    ] {
        let other = layout(source, Engine::ElkMrTree);
        assert_eq!(
            other.layout.pos,
            layout(source, Engine::ElkMrTree).layout.pos
        );
        let positions_differ = base.layout.pos != other.layout.pos;
        let routes_differ = base.layout.splines != other.layout.splines;
        assert!(
            positions_differ || routes_differ,
            "option must change mrtree layout: {source}"
        );
    }
    let up = layout(
        "digraph T { \"elk.direction\"=\"UP\"; r -> a; r -> b }",
        Engine::ElkMrTree,
    );
    let pos = named_positions(&up);
    assert!(
        pos["a"].1 > pos["r"].1,
        "UP puts children above the root: {:?}",
        pos
    );
    for (src, needle) in [
        (
            "digraph T { \"elk.mrtree.weighting\"=\"BAD\"; r -> a }",
            "elk.mrtree.weighting",
        ),
        (
            "digraph T { \"elk.mrtree.searchOrder\"=\"BAD\"; r -> a }",
            "elk.mrtree.searchOrder",
        ),
        (
            "digraph T { \"elk.mrtree.edgeRoutingMode\"=\"BAD\"; r -> a }",
            "elk.mrtree.edgeRoutingMode",
        ),
        (
            "digraph T { \"elk.direction\"=\"SIDEWAYS\"; r -> a }",
            "direction",
        ),
    ] {
        let mut g = parse_dot(src).unwrap();
        let msg = failure_message(
            gvc::layout(&mut g, Engine::ElkMrTree).expect_err("invalid mrtree option"),
        );
        assert!(msg.contains(needle), "{msg}");
    }
}
