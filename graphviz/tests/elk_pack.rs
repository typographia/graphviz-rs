//! ELK packing engines: registered names, determinism, finite centered
//! positions, non-overlap where promised, fixed positions and bounds.
#![cfg(feature = "layout-elk-pack")]
use drawing_ir::schema_gen;
use graphviz::cgraph::model::Graph;
use graphviz::cgraph::parser::parse_dot;
use graphviz::gvc;
use graphviz::gvc::Engine;

const PT: f64 = 72.0;

fn run(source: &str, engine: Engine) -> Graph {
    let mut g = parse_dot(source).expect("parse");
    gvc::layout(&mut g, engine).expect("layout");
    g
}

fn positions(g: &Graph) -> Vec<(String, f64, f64)> {
    g.iter_nodes()
        .map(|(id, node)| {
            let p = g.layout.pos[id].expect("placed node");
            (node.name.clone(), p.0, p.1)
        })
        .collect()
}

fn node_size_pt(g: &Graph, id: usize) -> (f64, f64) {
    let w = g
        .node_attr(id, "width")
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(0.75);
    let h = g
        .node_attr(id, "height")
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(0.5);
    (w * PT, h * PT)
}

fn assert_finite(g: &Graph, engine: Engine) {
    let n = g.iter_nodes().count();
    assert_eq!(g.layout.pos.len(), n);
    for (id, node) in g.iter_nodes() {
        let (x, y) = g.layout.pos[id]
            .unwrap_or_else(|| panic!("{}: node {} not placed", engine.name(), node.name));
        assert!(
            x.is_finite() && y.is_finite(),
            "{}: node {} non-finite ({x}, {y})",
            engine.name(),
            node.name
        );
        assert!(
            x.abs() < 1e6 && y.abs() < 1e6,
            "{}: node {} out of bounds ({x}, {y})",
            engine.name(),
            node.name
        );
    }
}

fn assert_no_overlap(g: &Graph, engine: Engine) {
    let ids: Vec<usize> = g.iter_nodes().map(|(id, _)| id).collect();
    for a in 0..ids.len() {
        for b in (a + 1)..ids.len() {
            let (ia, ib) = (ids[a], ids[b]);
            let (pa, pb) = (
                g.layout.pos[ia].expect("placed"),
                g.layout.pos[ib].expect("placed"),
            );
            let (wa, ha) = node_size_pt(g, ia);
            let (wb, hb) = node_size_pt(g, ib);
            let sep_x = (wa + wb) / 2.0;
            let sep_y = (ha + hb) / 2.0;
            let separated =
                (pa.0 - pb.0).abs() >= sep_x - 1e-6 || (pa.1 - pb.1).abs() >= sep_y - 1e-6;
            assert!(
                separated,
                "{}: nodes {} and {} overlap: {pa:?} vs {pb:?}, need x>={sep_x} or y>={sep_y}",
                engine.name(),
                g.node(ia).name,
                g.node(ib).name
            );
        }
    }
}

fn bbox_center(g: &Graph) -> (f64, f64) {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for (id, _) in g.iter_nodes() {
        let (x, y) = g.layout.pos[id].expect("placed");
        let (w, h) = node_size_pt(g, id);
        min_x = min_x.min(x - w / 2.0);
        max_x = max_x.max(x + w / 2.0);
        min_y = min_y.min(y - h / 2.0);
        max_y = max_y.max(y + h / 2.0);
    }
    ((min_x + max_x) / 2.0, (min_y + max_y) / 2.0)
}

fn span(g: &Graph) -> (f64, f64) {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for (id, _) in g.iter_nodes() {
        let (x, y) = g.layout.pos[id].expect("placed");
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
    }
    (max_x - min_x, max_y - min_y)
}

const ALL_ENGINES: [(&str, Engine); 6] = [
    ("elk-box", Engine::ElkBox),
    ("elk-fixed", Engine::ElkFixed),
    ("elk-random", Engine::ElkRandom),
    ("elk-spore-overlap", Engine::ElkSporeOverlap),
    ("elk-spore-compaction", Engine::ElkSporeCompaction),
    ("elk-rectangle-packing", Engine::ElkRectanglePacking),
];

#[test]
fn engine_registry_and_ir_algorithm_registry_agree() {
    let plugin_list = gvc::layout_plugin_list();
    for (name, engine) in ALL_ENGINES {
        assert_eq!(Engine::parse(name), Some(engine));
        assert_eq!(engine.name(), name);
        assert!(
            plugin_list.split(' ').all(|n| n != name),
            "{name} must stay out of the reference plugin list"
        );
        let alg_name = name.replacen("elk-", "elk.", 1);
        let alg = schema_gen::algorithm(&alg_name).expect("registered algorithm");
        assert_eq!(alg.provider, "layout-elk-pack");
        assert_eq!(alg.family, "packing");
        assert!(alg.open, "{name} is an open ELK algorithm");
        assert_eq!(Engine::parse(name), Some(engine));
    }
    // The provider feature is declared in the graphviz manifest and is not
    // part of the reference full feature set.
    let manifest = include_str!("../Cargo.toml");
    assert!(manifest.contains("layout-elk-pack = [\"layout-neato\"]"));
    let full_start = manifest.find("full = [").expect("full feature");
    let full_end = manifest[full_start..]
        .find(']')
        .map(|i| full_start + i)
        .expect("full end");
    assert!(
        !manifest[full_start..full_end].contains("layout-elk-pack"),
        "layout-elk-pack must not be in full"
    );
}

#[test]
fn all_pack_engines_are_finite_deterministic_and_centered() {
    let source = "digraph G { notranslate=true; node [width=0.9, height=0.45]; \
        a; b; c; d; e; f; g; h; i; a -> b; c -> d }";
    for (name, engine) in ALL_ENGINES {
        let first = run(source, engine);
        assert_finite(&first, engine);
        let again = run(source, engine);
        assert_eq!(
            first.layout.pos, again.layout.pos,
            "{name}: layout must be deterministic"
        );
        if engine != Engine::ElkFixed {
            let (cx, cy) = bbox_center(&first);
            assert!(
                cx.abs() < 1e-6 && cy.abs() < 1e-6,
                "{name}: bounding box not centered: ({cx}, {cy})"
            );
        }
    }
}

#[test]
fn fixed_engine_keeps_node_positions_and_defaults_to_zero() {
    let source = "digraph G { notranslate=true; a [pos=\"1,2\"]; b [pos=\"3,1\"]; c }";
    let g = run(source, Engine::ElkFixed);
    let pos: std::collections::BTreeMap<String, (f64, f64)> = positions(&g)
        .into_iter()
        .map(|(n, x, y)| (n, (x, y)))
        .collect();
    let close = |got: (f64, f64), want: (f64, f64)| {
        (got.0 - want.0).abs() < 1e-9 && (got.1 - want.1).abs() < 1e-9
    };
    assert!(close(pos["a"], (1.0 * PT, 2.0 * PT)), "a: {:?}", pos["a"]);
    assert!(close(pos["b"], (3.0 * PT, 1.0 * PT)), "b: {:?}", pos["b"]);
    assert!(close(pos["c"], (0.0, 0.0)), "c: {:?}", pos["c"]);
}

#[test]
fn box_spore_and_rectangle_packings_do_not_overlap() {
    let source = "digraph G { node [width=1.0, height=0.5]; \
        a; b; c; d; e; f; g; h; i; j; k; l; a -> b }";
    for engine in [
        Engine::ElkBox,
        Engine::ElkSporeOverlap,
        Engine::ElkSporeCompaction,
        Engine::ElkRectanglePacking,
    ] {
        let g = run(source, engine);
        assert_finite(&g, engine);
        assert_no_overlap(&g, engine);
    }
}

#[test]
fn spore_overlap_separates_coincident_positions() {
    let source = "digraph G { node [width=1.0, height=0.5, pos=\"0,0\"]; \
        a; b; c; d; e; f }";
    let g = run(source, Engine::ElkSporeOverlap);
    assert_finite(&g, Engine::ElkSporeOverlap);
    assert_no_overlap(&g, Engine::ElkSporeOverlap);
    let pos = positions(&g);
    let spread = pos
        .iter()
        .map(|(_, x, y)| x.abs().max(y.abs()))
        .fold(0.0, f64::max);
    assert!(spread > 1.0, "coincident nodes were not moved: {pos:?}");
}

#[test]
fn spore_compaction_pulls_inward_and_keeps_non_overlap() {
    let source = "digraph G { node [width=1.0, height=0.5]; \
        a [pos=\"10,0\"]; b [pos=\"0,10\"]; c [pos=\"-10,0\"]; d [pos=\"0,-10\"] }";
    let before = run(source, Engine::ElkSporeOverlap);
    let after = run(source, Engine::ElkSporeCompaction);
    assert_finite(&after, Engine::ElkSporeCompaction);
    assert_no_overlap(&after, Engine::ElkSporeCompaction);
    let (bx, by) = span(&before);
    let (ax, ay) = span(&after);
    assert!(
        ax < bx * 0.75 && ay < by * 0.75,
        "compaction did not pull inward: before ({bx}, {by}), after ({ax}, {ay})"
    );
}

#[test]
fn random_engine_is_bounded_square_spread_and_seeded() {
    let source = |seed: i64| {
        format!(
            "digraph G {{ notranslate=true; \"elk.randomSeed\"={seed}; \
             node [width=1.0, height=0.5]; a; b; c; d; e; f; g; h }}"
        )
    };
    let g1 = run(&source(1), Engine::ElkRandom);
    assert_finite(&g1, Engine::ElkRandom);
    let again = run(&source(1), Engine::ElkRandom);
    assert_eq!(g1.layout.pos, again.layout.pos);
    let other = run(&source(42), Engine::ElkRandom);
    assert_ne!(g1.layout.pos, other.layout.pos, "seed must affect layout");
    let (sx, sy) = span(&g1);
    assert!(sx.is_finite() && sy.is_finite() && sx > 0.0 && sy > 0.0);
    assert!(
        sx < 800.0 && sy < 800.0,
        "random spread too large: ({sx}, {sy})"
    );
}

#[test]
fn rectangle_packing_is_near_square_within_bounds() {
    let source = "digraph G { notranslate=true; node [width=1.0, height=0.5]; \
        a; b; c; d; e; f; g; h; i; j; k; l }";
    let g = run(source, Engine::ElkRectanglePacking);
    assert_finite(&g, Engine::ElkRectanglePacking);
    assert_no_overlap(&g, Engine::ElkRectanglePacking);
    let (sx, sy) = span(&g);
    let ratio = sx.max(sy) / sx.min(sy);
    assert!(ratio < 2.5, "packing not near-square: span ({sx}, {sy})");
    let (cx, cy) = bbox_center(&g);
    assert!(cx.abs() < 1e-6 && cy.abs() < 1e-6);
}
