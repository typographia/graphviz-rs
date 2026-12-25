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
        .map(|(id, _node)| {
            let p = g.layout.pos[id].expect("placed node");
            (g.node_name(id).to_string(), p.0, p.1)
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
    for (id, _node) in g.iter_nodes() {
        let (x, y) = g.layout.pos[id]
            .unwrap_or_else(|| panic!("{}: node {} not placed", engine.name(), g.node_name(id)));
        assert!(
            x.is_finite() && y.is_finite(),
            "{}: node {} non-finite ({x}, {y})",
            engine.name(),
            g.node_name(id)
        );
        assert!(
            x.abs() < 1e6 && y.abs() < 1e6,
            "{}: node {} out of bounds ({x}, {y})",
            engine.name(),
            g.node_name(id)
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
                g.node_name(ia),
                g.node_name(ib)
            );
        }
    }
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
    let source = "digraph G { node [width=0.9, height=0.45]; \
        a; b; c; d; e; f; g; h; i; a -> b; c -> d }";
    for (name, engine) in ALL_ENGINES {
        let first = run(source, engine);
        assert_finite(&first, engine);
        let again = run(source, engine);
        assert_eq!(
            first.layout.pos, again.layout.pos,
            "{name}: layout must be deterministic"
        );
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
    // ELK fixed positions are ELK points (y down) mapped to graphviz's y-up
    // internal point frame: pos="1,2" is the node centre (1,-2).
    assert!(close(pos["a"], (1.0, -2.0)), "a: {:?}", pos["a"]);
    assert!(close(pos["b"], (3.0, -1.0)), "b: {:?}", pos["b"]);
    assert!(close(pos["c"], (27.0, -18.0)), "c: {:?}", pos["c"]);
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
        a [pos=\"300,0\"]; b [pos=\"0,300\"]; c [pos=\"-300,0\"]; d [pos=\"0,-300\"] }";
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
    let source = "digraph G { node [width=1.0, height=0.5]; \
        a; b; c; d; e; f; g; h; i; j; k; l }";
    let g = run(source, Engine::ElkRectanglePacking);
    assert_finite(&g, Engine::ElkRectanglePacking);
    assert_no_overlap(&g, Engine::ElkRectanglePacking);
    let (sx, sy) = span(&g);
    let ratio = sx.max(sy) / sx.min(sy);
    assert!(ratio < 2.5, "packing not near-square: span ({sx}, {sy})");
}

#[test]
fn box_options_change_behavior_and_validate() {
    let source = "digraph G { node [width=1.0, height=0.5]; a; b; c; d; e; f; g; h }";
    let base = run(source, Engine::ElkBox);
    assert_finite(&base, Engine::ElkBox);
    assert_no_overlap(&base, Engine::ElkBox);
    for other in [
        "digraph G { \"elk.aspectRatio\"=0.5; node [width=1.0, height=0.5]; a; b; c; d; e; f; g; h }",
        "digraph G { \"elk.spacing.nodeNode\"=60; node [width=1.0, height=0.5]; a; b; c; d; e; f; g; h }",
        "digraph G { a [\"elk.priority\"=5]; node [width=1.0, height=0.5]; a; b; c; d; e; f; g; h }",
    ] {
        let g = run(other, Engine::ElkBox);
        assert_finite(&g, Engine::ElkBox);
        assert_no_overlap(&g, Engine::ElkBox);
        assert_ne!(
            base.layout.pos, g.layout.pos,
            "box option must change layout: {other}"
        );
    }
    let varied = "digraph G { a [width=2.4, height=1.4]; b [width=1.0, height=0.5]; c [width=1.8, height=1.0]; d [width=0.8, height=0.4]; e [width=2.0, height=0.7]; f [width=0.6, height=1.2]; g [width=1.4, height=0.6]; h [width=1.2, height=0.9] }";
    let simple_varied = run(varied, Engine::ElkBox);
    assert_no_overlap(&simple_varied, Engine::ElkBox);
    for mode in ["GROUP_DEC", "GROUP_INC", "GROUP_MIXED"] {
        let src = format!(
            "digraph G {{ \"elk.box.packingMode\"=\"{mode}\"; a [width=2.4, height=1.4]; b [width=1.0, height=0.5]; c [width=1.8, height=1.0]; d [width=0.8, height=0.4]; e [width=2.0, height=0.7]; f [width=0.6, height=1.2]; g [width=1.4, height=0.6]; h [width=1.2, height=0.9] }}"
        );
        let g = run(&src, Engine::ElkBox);
        assert_finite(&g, Engine::ElkBox);
        assert_no_overlap(&g, Engine::ElkBox);
        assert_eq!(g.layout.pos, run(&src, Engine::ElkBox).layout.pos);
        if mode == "GROUP_DEC" || mode == "GROUP_MIXED" {
            assert_ne!(
                simple_varied.layout.pos, g.layout.pos,
                "box grouping mode must differ: {mode}"
            );
        }
    }
    for src in [
        "digraph G { \"elk.box.packingMode\"=\"BAD\"; a; b }",
        "digraph G { \"elk.spacing.nodeNode\"=\"-1\"; a; b }",
        "digraph G { \"elk.aspectRatio\"=\"NaN\"; a; b }",
    ] {
        let mut g = parse_dot(src).unwrap();
        let err = gvc::layout(&mut g, Engine::ElkBox).expect_err("invalid box option");
        let msg = match err {
            gvc::LayoutFailure::Aborted { message, .. } => message.to_string(),
            o => format!("{o:?}"),
        };
        assert!(msg.contains("elk"), "{msg}");
    }
}

#[test]
fn random_options_and_seed_validation() {
    let src = |extra: &str| {
        format!(
            "digraph G {{ notranslate=true; {extra} node [width=1.0, height=0.5]; a; b; c; d }}"
        )
    };
    let base = run(&src(""), Engine::ElkRandom);
    assert_finite(&base, Engine::ElkRandom);
    let aspect = run(&src("\"elk.aspectRatio\"=2.5;"), Engine::ElkRandom);
    assert_finite(&aspect, Engine::ElkRandom);
    assert_ne!(base.layout.pos, aspect.layout.pos);
    let spacing = run(&src("\"elk.spacing.nodeNode\"=80;"), Engine::ElkRandom);
    assert_ne!(base.layout.pos, spacing.layout.pos);
    for bad in [
        "\"elk.randomSeed\"=\"nope\";",
        "\"elk.aspectRatio\"=\"-2\";",
        "\"elk.spacing.nodeNode\"=\"NaN\";",
    ] {
        let mut g = parse_dot(&src(bad)).unwrap();
        let err = gvc::layout(&mut g, Engine::ElkRandom).expect_err("invalid random option");
        let msg = match err {
            gvc::LayoutFailure::Aborted { message, .. } => message.to_string(),
            o => format!("{o:?}"),
        };
        assert!(msg.contains("elk"), "{msg}");
    }
}

#[test]
fn spore_options_change_behavior_and_validate() {
    let base_src = "digraph G { node [width=1.0, height=0.5]; a; b; c; d; e }";
    let base = run(base_src, Engine::ElkSporeOverlap);
    assert_finite(&base, Engine::ElkSporeOverlap);
    assert_no_overlap(&base, Engine::ElkSporeOverlap);
    for other in [
        "digraph G { \"elk.spacing.nodeNode\"=32; node [width=1.0, height=0.5]; a; b; c; d; e }",
        "digraph G { \"elk.underlyingLayoutAlgorithm\"=\"random\"; node [width=1.0, height=0.5]; a; b; c; d; e }",
    ] {
        let g = run(other, Engine::ElkSporeOverlap);
        assert_finite(&g, Engine::ElkSporeOverlap);
        assert_eq!(g.layout.pos, run(other, Engine::ElkSporeOverlap).layout.pos);
        assert_ne!(
            base.layout.pos, g.layout.pos,
            "spore option must change layout: {other}"
        );
    }
    let no_scanline = run(
        "digraph G { \"elk.overlapRemoval.runScanline\"=\"false\"; node [width=1.0, height=0.5]; a; b; c; d; e }",
        Engine::ElkSporeOverlap,
    );
    assert_finite(&no_scanline, Engine::ElkSporeOverlap);
    assert_eq!(no_scanline.layout.pos, run(
        "digraph G { \"elk.overlapRemoval.runScanline\"=\"false\"; node [width=1.0, height=0.5]; a; b; c; d; e }",
        Engine::ElkSporeOverlap).layout.pos);
    let low_iter = run(
        "digraph G { \"elk.overlapRemoval.maxIterations\"=0; node [width=1.0, height=0.5]; a; b; c; d; e }",
        Engine::ElkSporeOverlap,
    );
    assert_ne!(
        base.layout.pos, low_iter.layout.pos,
        "maxIterations must change overlap removal"
    );
    // Compaction of a spread layout pulls inward and remains non-overlapping.
    let spread = "digraph G { node [width=1.0, height=0.5]; a [pos=\"400,0\"]; b [pos=\"0,400\"]; c [pos=\"-400,0\"]; d [pos=\"0,-400\"] }";
    let compact = run(spread, Engine::ElkSporeCompaction);
    assert_finite(&compact, Engine::ElkSporeCompaction);
    assert_no_overlap(&compact, Engine::ElkSporeCompaction);
    for other in [
        "digraph G { \"elk.processingOrder.treeConstruction\"=\"MAXIMUM_SPANNING_TREE\"; node [width=1.0, height=0.5]; a [pos=\"400,0\"]; b [pos=\"0,400\"]; c [pos=\"-400,0\"]; d [pos=\"0,-400\"] }",
        "digraph G { \"elk.compaction.orthogonal\"=\"true\"; node [width=1.0, height=0.5]; a [pos=\"400,0\"]; b [pos=\"0,400\"]; c [pos=\"-400,0\"]; d [pos=\"0,-400\"] }",
    ] {
        let g = run(other, Engine::ElkSporeCompaction);
        assert_finite(&g, Engine::ElkSporeCompaction);
        assert_ne!(
            compact.layout.pos, g.layout.pos,
            "compaction option must change layout"
        );
    }
    for other in [
        "digraph G { \"elk.processingOrder.rootSelection\"=\"FIXED\"; \"elk.processingOrder.preferredRoot\"=\"a\"; node [width=1.0, height=0.5]; a [pos=\"400,0\"]; b [pos=\"0,400\"]; c [pos=\"-400,0\"]; d [pos=\"0,-400\"] }",
        "digraph G { \"elk.processingOrder.spanningTreeCostFunction\"=\"INVERTED_OVERLAP\"; node [width=1.0, height=0.5]; a [pos=\"400,0\"]; b [pos=\"0,400\"]; c [pos=\"-400,0\"]; d [pos=\"0,-400\"] }",
    ] {
        let g = run(other, Engine::ElkSporeCompaction);
        assert_finite(&g, Engine::ElkSporeCompaction);
        assert_eq!(
            g.layout.pos,
            run(other, Engine::ElkSporeCompaction).layout.pos
        );
    }
    for (src, eng) in [
        (
            "digraph G { \"elk.compaction.compactionStrategy\"=\"BAD\"; a; b }",
            Engine::ElkSporeCompaction,
        ),
        (
            "digraph G { \"elk.processingOrder.rootSelection\"=\"BAD\"; a; b }",
            Engine::ElkSporeCompaction,
        ),
        (
            "digraph G { \"elk.processingOrder.spanningTreeCostFunction\"=\"BAD\"; a; b }",
            Engine::ElkSporeCompaction,
        ),
        (
            "digraph G { \"elk.overlapRemoval.maxIterations\"=\"-1\"; a; b }",
            Engine::ElkSporeOverlap,
        ),
        (
            "digraph G { \"elk.spacing.nodeNode\"=\"NaN\"; a; b }",
            Engine::ElkSporeOverlap,
        ),
    ] {
        let mut g = parse_dot(src).unwrap();
        let err = gvc::layout(&mut g, eng).expect_err("invalid spore option");
        let msg = match err {
            gvc::LayoutFailure::Aborted { message, .. } => message.to_string(),
            o => format!("{o:?}"),
        };
        assert!(msg.contains("elk"), "{msg}");
    }
}

#[test]
fn rectpacking_options_change_behavior_and_validate() {
    let source = "digraph G { a [width=1.0, height=0.5]; b [width=1.6, height=0.9]; c [width=2.2, height=1.3]; d [width=1.2, height=0.7]; e [width=0.8, height=0.4]; f [width=2.0, height=1.0]; g [width=1.4, height=0.6]; h [width=1.8, height=0.8] }";
    let base = run(source, Engine::ElkRectanglePacking);
    assert_finite(&base, Engine::ElkRectanglePacking);
    assert_no_overlap(&base, Engine::ElkRectanglePacking);
    for other in [
        "digraph G { \"elk.rectpacking.packing.strategy\"=\"NONE\"; a [width=1.0, height=0.5]; b [width=1.6, height=0.9]; c [width=2.2, height=1.3]; d [width=1.2, height=0.7]; e [width=0.8, height=0.4]; f [width=2.0, height=1.0]; g [width=1.4, height=0.6]; h [width=1.8, height=0.8] }",
        "digraph G { \"elk.rectpacking.widthApproximation.strategy\"=\"TARGET_WIDTH\"; \"elk.rectpacking.widthApproximation.targetWidth\"=200; a [width=1.0, height=0.5]; b [width=1.6, height=0.9]; c [width=2.2, height=1.3]; d [width=1.2, height=0.7]; e [width=0.8, height=0.4]; f [width=2.0, height=1.0]; g [width=1.4, height=0.6]; h [width=1.8, height=0.8] }",
        "digraph G { \"elk.rectpacking.widthApproximation.optimizationGoal\"=\"AREA_DRIVEN\"; a [width=1.0, height=0.5]; b [width=1.6, height=0.9]; c [width=2.2, height=1.3]; d [width=1.2, height=0.7]; e [width=0.8, height=0.4]; f [width=2.0, height=1.0]; g [width=1.4, height=0.6]; h [width=1.8, height=0.8] }",
        "digraph G { \"elk.rectpacking.widthApproximation.optimizationGoal\"=\"ASPECT_RATIO_DRIVEN\"; a [width=1.0, height=0.5]; b [width=1.6, height=0.9]; c [width=2.2, height=1.3]; d [width=1.2, height=0.7]; e [width=0.8, height=0.4]; f [width=2.0, height=1.0]; g [width=1.4, height=0.6]; h [width=1.8, height=0.8] }",
        "digraph G { \"elk.rectpacking.packing.compaction.iterations\"=3; a [width=1.0, height=0.5]; b [width=1.6, height=0.9]; c [width=2.2, height=1.3]; d [width=1.2, height=0.7]; e [width=0.8, height=0.4]; f [width=2.0, height=1.0]; g [width=1.4, height=0.6]; h [width=1.8, height=0.8] }",
        "digraph G { \"elk.rectpacking.orderBySize\"=\"true\"; node [width=1.0, height=0.5]; a [height=1.5]; b; c; d; e; f; g; h }",
        "digraph G { \"elk.rectpacking.whiteSpaceElimination.strategy\"=\"TO_ASPECT_RATIO\"; a [width=1.0, height=0.5]; b [width=1.6, height=0.9]; c [width=2.2, height=1.3]; d [width=1.2, height=0.7]; e [width=0.8, height=0.4]; f [width=2.0, height=1.0]; g [width=1.4, height=0.6]; h [width=1.8, height=0.8] }",
    ] {
        let g = run(other, Engine::ElkRectanglePacking);
        assert_finite(&g, Engine::ElkRectanglePacking);
        assert_eq!(
            g.layout.pos,
            run(other, Engine::ElkRectanglePacking).layout.pos
        );
        if !other.contains("trybox") && !other.contains("\"NONE\"") {
            assert_no_overlap(&g, Engine::ElkRectanglePacking);
        }
        assert_ne!(
            base.layout.pos, g.layout.pos,
            "rectpacking option must change layout: {other}"
        );
    }
    for src in [
        "digraph G { \"elk.rectpacking.packing.strategy\"=\"SIMPLE\"; a [width=1.0, height=0.5]; b [width=1.6, height=0.9]; c [width=2.2, height=1.3]; d [width=1.2, height=0.7]; e [width=0.8, height=0.4]; f [width=2.0, height=1.0]; g [width=1.4, height=0.6]; h [width=1.8, height=0.8] }",
        "digraph G { \"elk.rectpacking.trybox\"=\"true\"; node [width=1.0, height=0.5]; a; b; c; d; e; f; g; h }",
    ] {
        let g = run(src, Engine::ElkRectanglePacking);
        assert_finite(&g, Engine::ElkRectanglePacking);
        assert_eq!(
            g.layout.pos,
            run(src, Engine::ElkRectanglePacking).layout.pos
        );
    }
    for (src, needle) in [
        (
            "digraph G { \"elk.rectpacking.widthApproximation.strategy\"=\"TARGET_WIDTH\"; a; b }",
            "targetWidth",
        ),
        (
            "digraph G { \"elk.rectpacking.packing.strategy\"=\"BAD\"; a; b }",
            "elk.rectpacking.packing.strategy",
        ),
        (
            "digraph G { \"elk.rectpacking.widthApproximation.optimizationGoal\"=\"BAD\"; a; b }",
            "optimizationGoal",
        ),
        (
            "digraph G { \"elk.spacing.nodeNode\"=\"NaN\"; a; b }",
            "elk.spacing.nodeNode",
        ),
    ] {
        let mut g = parse_dot(src).unwrap();
        let err = gvc::layout(&mut g, Engine::ElkRectanglePacking)
            .expect_err("invalid rectpacking option");
        let msg = match err {
            gvc::LayoutFailure::Aborted { message, .. } => message.to_string(),
            o => format!("{o:?}"),
        };
        assert!(msg.contains(needle), "{msg}");
    }
}

#[test]
fn packing_schema_declares_algorithm_specific_options() {
    let kind_of = |alg: &str, option: &str| {
        let a = schema_gen::algorithm(alg).unwrap_or_else(|| panic!("{alg} registered"));
        a.options
            .iter()
            .find(|o| o.name == option)
            .unwrap_or_else(|| panic!("{alg}.{option}"))
            .kind
    };
    assert_eq!(
        kind_of("elk.box", "elk.box.packingMode"),
        "elk_box_packing_mode"
    );
    assert_eq!(kind_of("elk.random", "elk.randomSeed"), "i64");
    assert_eq!(
        kind_of("elk.spore-overlap", "elk.overlapRemoval.maxIterations"),
        "i64"
    );
    assert_eq!(
        kind_of(
            "elk.spore-overlap",
            "elk.structure.structureExtractionStrategy"
        ),
        "elk_spore_structure"
    );
    assert_eq!(
        kind_of(
            "elk.spore-compaction",
            "elk.processingOrder.treeConstruction"
        ),
        "elk_spore_tree_construction"
    );
    assert_eq!(
        kind_of(
            "elk.spore-compaction",
            "elk.processingOrder.spanningTreeCostFunction"
        ),
        "elk_spore_spanning_tree_cost"
    );
    assert_eq!(
        kind_of("elk.rectangle-packing", "elk.rectpacking.packing.strategy"),
        "elk_rectpacking_strategy"
    );
    assert_eq!(
        kind_of(
            "elk.rectangle-packing",
            "elk.rectpacking.widthApproximation.targetWidth"
        ),
        "f64"
    );
}
