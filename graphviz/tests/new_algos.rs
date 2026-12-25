//! Tests for the registered layout algorithm families added by PLAN P6:
//! Barnes-Hut acceleration for ForceAtlas2/LinLog, PivotMDS, maxent-stress,
//! radial-tree, strip-treemap and FM3.  Each test group is gated by the
//! opt-in feature that provides the engine; the default build stays untouched.
#[cfg(any(
    feature = "layout-force",
    feature = "layout-stress-extra",
    feature = "layout-tree-extra",
    feature = "layout-treemap-extra",
    feature = "layout-fm3"
))]
use drawing_ir::schema_gen;
#[cfg(any(
    feature = "layout-force",
    feature = "layout-stress-extra",
    feature = "layout-tree-extra",
    feature = "layout-treemap-extra",
    feature = "layout-fm3"
))]
use graphviz::cgraph::model::Graph;
#[cfg(any(
    feature = "layout-force",
    feature = "layout-stress-extra",
    feature = "layout-tree-extra",
    feature = "layout-treemap-extra",
    feature = "layout-fm3"
))]
use graphviz::cgraph::parser::parse_dot;
#[cfg(any(
    feature = "layout-force",
    feature = "layout-stress-extra",
    feature = "layout-tree-extra",
    feature = "layout-treemap-extra",
    feature = "layout-fm3"
))]
use graphviz::gvc::{self, Engine};

#[cfg(any(
    feature = "layout-force",
    feature = "layout-stress-extra",
    feature = "layout-tree-extra",
    feature = "layout-treemap-extra",
    feature = "layout-fm3"
))]
fn run(source: &str, engine: Engine) -> Graph {
    let mut g = parse_dot(source).expect("parse");
    gvc::layout(&mut g, engine).expect("layout");
    g
}

#[cfg(any(feature = "layout-force", feature = "layout-tree-extra"))]
fn failure_message(e: gvc::LayoutFailure) -> String {
    match e {
        gvc::LayoutFailure::Aborted { message, .. } => message.to_string(),
        other => format!("{other:?}"),
    }
}

#[cfg(any(
    feature = "layout-stress-extra",
    feature = "layout-tree-extra",
    feature = "layout-treemap-extra",
    feature = "layout-fm3"
))]
fn assert_finite_positions(g: &Graph, what: &str) -> (f64, f64, f64, f64) {
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for (i, p) in g.layout.pos.iter().enumerate() {
        let (x, y) = p.unwrap_or_else(|| panic!("{what}: node {i} unplaced"));
        assert!(
            x.is_finite() && y.is_finite(),
            "{what}: node {i} non-finite ({x}, {y})"
        );
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
    }
    (min_x, max_x, min_y, max_y)
}

#[cfg(any(
    feature = "layout-stress-extra",
    feature = "layout-tree-extra",
    feature = "layout-treemap-extra",
    feature = "layout-fm3"
))]
fn assert_renders(g: &Graph, what: &str) {
    let mut svg = Vec::new();
    graphviz::render::svg::render_svg(g, &mut svg, false).expect("svg render");
    let text = String::from_utf8(svg).expect("utf8 svg");
    assert!(text.contains("<svg"), "{what}: expected SVG output");
}

#[cfg(any(feature = "layout-tree-extra", feature = "layout-treemap-extra"))]
fn node_boxes(g: &Graph) -> Vec<(usize, (f64, f64), (f64, f64))> {
    let mut out = Vec::new();
    for (id, _node) in g.iter_nodes() {
        let geom = g.layout.node_geom[id].expect("node geometry");
        assert!(
            geom.bb.0.0 <= geom.bb.1.0 && geom.bb.0.1 <= geom.bb.1.1,
            "node {} has inverted geometry",
            g.node_name(id)
        );
        out.push((id, geom.bb.0, geom.bb.1));
    }
    out
}

#[cfg(any(feature = "layout-tree-extra", feature = "layout-treemap-extra"))]
fn boxes_overlap(a: ((f64, f64), (f64, f64)), b: ((f64, f64), (f64, f64))) -> bool {
    const EPS: f64 = 1e-4;
    a.0.0 < b.1.0 - EPS && b.0.0 < a.1.0 - EPS && a.0.1 < b.1.1 - EPS && b.0.1 < a.1.1 - EPS
}

#[cfg(any(feature = "layout-tree-extra", feature = "layout-treemap-extra"))]
fn assert_no_box_overlap(g: &Graph, what: &str) {
    let boxes = node_boxes(g);
    for i in 0..boxes.len() {
        for j in (i + 1)..boxes.len() {
            assert!(
                !boxes_overlap((boxes[i].1, boxes[i].2), (boxes[j].1, boxes[j].2)),
                "{what}: boxes of nodes {} and {} overlap: {:?} {:?}",
                boxes[i].0,
                boxes[j].0,
                boxes[i],
                boxes[j]
            );
        }
    }
}

#[cfg(any(feature = "layout-force", feature = "layout-fm3"))]
fn grid_source(rows: usize, cols: usize, extra_attr: &str, undirected_chords: bool) -> String {
    let mut s = format!("digraph G {{ {extra_attr} ");
    for r in 0..rows {
        for c in 0..cols {
            let id = r * cols + c;
            if c + 1 < cols {
                s.push_str(&format!("n{id} -> n{}; ", id + 1));
            }
            if r + 1 < rows {
                s.push_str(&format!("n{id} -> n{}; ", id + cols));
            }
            if undirected_chords && (id + cols + 1) < rows * cols && id % 3 == 0 {
                s.push_str(&format!("n{id} -> n{}; ", id + cols + 1));
            }
        }
    }
    s.push('}');
    s
}

#[cfg(feature = "layout-force")]
#[test]
fn force_barnes_hut_options_registered_and_default_exact() {
    for name in ["forceatlas2", "linlog"] {
        let alg = schema_gen::algorithm(name).expect("registered");
        assert_eq!(alg.family, "force");
        assert_eq!(alg.provider, "layout-force");
        assert!(!alg.open);
        let opt = |key: &str| {
            alg.options
                .iter()
                .find(|o| o.name == key)
                .unwrap_or_else(|| panic!("{name}: option {key} missing"))
        };
        assert_eq!(opt("approx").kind, "str");
        assert_eq!(opt("approx").default, "exact");
        assert_eq!(opt("theta").kind, "f64");
        assert_eq!(opt("theta").default, "0.5");
    }
    let source = grid_source(3, 3, "", false);
    let implicit = run(&source, Engine::ForceAtlas2);
    // Default and explicit exact must agree bit-for-bit.
    let with_attr = grid_source(3, 3, "approx=exact;", false);
    let exp = run(&with_attr, Engine::ForceAtlas2);
    assert_eq!(
        implicit.layout.pos, exp.layout.pos,
        "default approx must be exact and preserve the legacy output"
    );

    let mut bad = parse_dot(&grid_source(3, 3, "approx=quadtree;", false)).unwrap();
    let msg = failure_message(
        gvc::layout(&mut bad, Engine::ForceAtlas2).expect_err("bad approx must be rejected"),
    );
    assert!(msg.contains("approx") && msg.contains("exact"), "{msg}");
    let mut bad_theta = parse_dot(&grid_source(3, 3, "theta=-1;", false)).unwrap();
    let msg = failure_message(
        gvc::layout(&mut bad_theta, Engine::LinLog).expect_err("negative theta rejected"),
    );
    assert!(msg.contains("theta"), "{msg}");
}

#[cfg(feature = "layout-force")]
#[test]
fn force_barnes_hut_is_accurate_and_deterministic() {
    let exact_src = grid_source(
        6,
        6,
        "iterations=60; prevent_overlap=false; approx=exact; theta=0.5;",
        true,
    );
    let bh_src = exact_src.replace("approx=exact", "approx=barnes_hut");
    let exact = run(&exact_src, Engine::ForceAtlas2);
    let bh = run(&bh_src, Engine::ForceAtlas2);
    let bh2 = run(&bh_src, Engine::ForceAtlas2);
    assert_eq!(
        bh.layout.pos, bh2.layout.pos,
        "BH layout must be deterministic"
    );
    let n = exact.layout.pos.len();
    assert!(n >= 20);
    let mut sum_err = 0.0;
    let mut sum_radius = 0.0;
    for i in 0..n {
        let (ex, ey) = exact.layout.pos[i].expect("exact node");
        let (bx, by) = bh.layout.pos[i].expect("bh node");
        assert!(bx.is_finite() && by.is_finite());
        sum_err += ((ex - bx).powi(2) + (ey - by).powi(2)).sqrt();
        sum_radius += (ex * ex + ey * ey).sqrt();
    }
    let rel_err = sum_err / sum_radius.max(1e-9);
    assert!(
        rel_err < 0.35,
        "Barnes-Hut approximation too far from exact: relative error {rel_err}"
    );
    assert!(
        rel_err > 1e-9,
        "Barnes-Hut must differ from exact when theta > 0"
    );

    // Theta opens/closes cells and changes the approximation.
    let coarse_src = bh_src.replace("theta=0.5", "theta=1.5");
    let coarse = run(&coarse_src, Engine::ForceAtlas2);
    assert_ne!(
        bh.layout.pos, coarse.layout.pos,
        "theta must change BH forces"
    );

    // LinLog also supports the quadtree path.
    let lin_exact = run(
        &grid_source(6, 6, "iterations=40; prevent_overlap=false;", false),
        Engine::LinLog,
    );
    let lin_bh = run(
        &grid_source(
            6,
            6,
            "iterations=40; prevent_overlap=false; approx=barnes_hut; theta=0.5;",
            false,
        ),
        Engine::LinLog,
    );
    for p in lin_bh.layout.pos.iter().flatten() {
        assert!(p.0.is_finite() && p.1.is_finite());
    }
    assert_ne!(
        lin_exact.layout.pos, lin_bh.layout.pos,
        "LinLog Barnes-Hut must be active"
    );
}

#[cfg(feature = "layout-force")]
#[test]
fn force_barnes_hut_runs_on_300_nodes_fast() {
    let source = grid_source(
        15,
        20,
        "iterations=12; prevent_overlap=false; approx=barnes_hut; theta=0.5;",
        true,
    );
    let start = std::time::Instant::now();
    let g = run(&source, Engine::ForceAtlas2);
    let elapsed = start.elapsed();
    assert!(g.layout.pos.len() == 300);
    for p in g.layout.pos.iter().flatten() {
        assert!(p.0.is_finite() && p.1.is_finite());
    }
    assert!(
        elapsed.as_secs_f64() < 5.0,
        "Barnes-Hut on 300 nodes took too long: {elapsed:?}"
    );
}

#[cfg(feature = "layout-stress-extra")]
#[test]
fn pivot_mds_and_maxent_stress_registered_deterministic_and_render() {
    let manifest = include_str!("../Cargo.toml");
    assert!(manifest.contains("layout-stress-extra = ["));
    for (name, engine_name, family, engine) in [
        ("pivot-mds", "pivot-mds", "stress", Engine::PivotMds),
        (
            "maxent-stress",
            "maxent-stress",
            "stress",
            Engine::MaxentStress,
        ),
    ] {
        let alg = schema_gen::algorithm(name).expect("registered");
        assert_eq!(alg.family, family);
        assert_eq!(alg.provider, "layout-stress-extra");
        assert!(!alg.open);
        assert_eq!(Engine::parse(engine_name), Some(engine));
        assert_eq!(engine.name(), engine_name);
        assert!(
            gvc::layout_plugin_list()
                .split(' ')
                .all(|n| n != engine_name)
        );
        assert!(
            alg.options
                .iter()
                .any(|o| o.name == "profile" && o.default == "d2"),
            "{name}: profile option"
        );
    }
    let pivot = schema_gen::algorithm("pivot-mds").unwrap();
    let p = |k: &str| pivot.options.iter().find(|o| o.name == k).expect(k);
    assert_eq!(p("pivots").default, "20");
    assert_eq!(p("iterations").default, "100");
    assert_eq!(p("prevent_overlap").default, "true");
    let maxent = schema_gen::algorithm("maxent-stress").unwrap();
    let m = |k: &str| maxent.options.iter().find(|o| o.name == k).expect(k);
    assert_eq!(m("iterations").default, "300");
    assert_eq!(m("entropy").default, "0.1");
    assert_eq!(m("spacing").default, "72.0");

    let graph_src = "digraph G { a -> b; b -> c; c -> d; d -> e; e -> f; f -> g; g -> h; h -> a; a -> d; b -> f; c -> g; e -> a; h -> c }";
    for (name, engine) in [
        ("pivot-mds", Engine::PivotMds),
        ("maxent-stress", Engine::MaxentStress),
    ] {
        let first = run(graph_src, engine);
        let second = run(graph_src, engine);
        assert_eq!(first.layout.pos, second.layout.pos, "{name}: deterministic");
        let (min_x, max_x, min_y, max_y) = assert_finite_positions(&first, name);
        assert!(max_x - min_x > 20.0, "{name}: no horizontal spread");
        assert!(max_y - min_y > 20.0, "{name}: no vertical spread");
        assert_renders(&first, name);
        assert!(
            first.layout.splines.iter().any(|s| s.is_some()),
            "{name}: expected routed splines"
        );
    }
}

#[cfg(feature = "layout-stress-extra")]
#[test]
fn pivot_mds_options_change_layout() {
    let base_src = "digraph G { a -> b; b -> c; c -> d; d -> e; e -> f; f -> a; a -> c; b -> d; c -> e; d -> f }";
    let a = run(base_src, Engine::PivotMds);
    let fewer = run(
        "digraph G { pivots=3; a -> b; b -> c; c -> d; d -> e; e -> f; f -> a; a -> c; b -> d; c -> e; d -> f }",
        Engine::PivotMds,
    );
    assert_ne!(
        a.layout.pos, fewer.layout.pos,
        "pivots must affect PivotMDS"
    );
    for p in fewer.layout.pos.iter().flatten() {
        assert!(p.0.is_finite() && p.1.is_finite());
    }
    let skip_adjust = run(
        "digraph G { prevent_overlap=false; a -> b; b -> c; c -> d; d -> e; e -> f; f -> a; a -> c; b -> d; c -> e; d -> f }",
        Engine::PivotMds,
    );
    assert!(
        skip_adjust
            .layout
            .pos
            .iter()
            .flatten()
            .all(|p| p.0.is_finite() && p.1.is_finite()),
        "prevent_overlap=false must keep finite geometry"
    );
}

#[cfg(feature = "layout-stress-extra")]
#[test]
fn maxent_stress_entropy_and_spacing_options() {
    let base = "a -> b; b -> c; c -> d; d -> e; e -> f; f -> a; a -> c; b -> d; c -> e; d -> f";
    let normal = run(&format!("digraph G {{ {base} }}"), Engine::MaxentStress);
    let no_entropy = run(
        &format!("digraph G {{ entropy=0.0; {base} }}"),
        Engine::MaxentStress,
    );
    assert_ne!(
        normal.layout.pos, no_entropy.layout.pos,
        "entropy term must affect maxent-stress"
    );
    let high_entropy = run(
        &format!("digraph G {{ entropy=1.0; {base} }}"),
        Engine::MaxentStress,
    );
    assert_ne!(normal.layout.pos, high_entropy.layout.pos);
    let tight = run(
        &format!("digraph G {{ spacing=24.0; {base} }}"),
        Engine::MaxentStress,
    );
    let wide = run(
        &format!("digraph G {{ spacing=240.0; {base} }}"),
        Engine::MaxentStress,
    );
    let span = |g: &Graph| {
        let (min_x, max_x, min_y, max_y) = assert_finite_positions(g, "maxent");
        (max_x - min_x) + (max_y - min_y)
    };
    assert!(span(&wide) > span(&tight), "spacing must scale the layout");
    let zero = run(
        &format!("digraph G {{ iterations=0; {base} }}"),
        Engine::MaxentStress,
    );
    let zero2 = run(
        &format!("digraph G {{ iterations=0; {base} }}"),
        Engine::MaxentStress,
    );
    assert_eq!(zero.layout.pos, zero2.layout.pos);
    for p in zero.layout.pos.iter().flatten() {
        assert!(p.0.is_finite() && p.1.is_finite());
    }
}

#[cfg(feature = "layout-tree-extra")]
#[test]
fn radial_tree_registered_and_rings_do_not_overlap() {
    let manifest = include_str!("../Cargo.toml");
    assert!(manifest.contains("layout-tree-extra = ["));
    let alg = schema_gen::algorithm("radial-tree").expect("registered");
    assert_eq!(alg.family, "tree");
    assert_eq!(alg.provider, "layout-tree-extra");
    assert!(!alg.open);
    assert_eq!(Engine::parse("radial-tree"), Some(Engine::RadialTree));
    assert_eq!(Engine::RadialTree.name(), "radial-tree");
    assert!(
        gvc::layout_plugin_list()
            .split(' ')
            .all(|n| n != "radial-tree")
    );
    let opt = |k: &str| alg.options.iter().find(|o| o.name == k).expect(k);
    assert_eq!(opt("root").default, "");
    assert_eq!(opt("ring_gap").default, "60.0");
    assert_eq!(opt("node_gap").default, "20.0");
    assert_eq!(opt("start_angle").default, "0.0");

    let tree_src = "digraph T { r -> a; r -> b; a -> c; a -> d; b -> e; b -> f; c -> g; c -> h }";
    let g = run(tree_src, Engine::RadialTree);
    let g2 = run(tree_src, Engine::RadialTree);
    assert_eq!(g.layout.pos, g2.layout.pos, "radial-tree deterministic");
    assert_finite_positions(&g, "radial-tree");
    assert_renders(&g, "radial-tree");
    assert_no_box_overlap(&g, "radial-tree");

    let id_of = |g: &Graph, name: &str| {
        g.iter_nodes()
            .find(|(id, _)| g.node_name(*id) == name)
            .expect(name)
            .0
    };
    let center = |g: &Graph, id: usize| {
        let geom = g.layout.node_geom[id].expect("geom");
        (
            (geom.bb.0.0 + geom.bb.1.0) * 0.5,
            (geom.bb.0.1 + geom.bb.1.1) * 0.5,
        )
    };
    let root = center(&g, id_of(&g, "r"));
    let radius = |name: &str| {
        let c = center(&g, id_of(&g, name));
        ((c.0 - root.0).powi(2) + (c.1 - root.1).powi(2)).sqrt()
    };
    let r1 = radius("a");
    let r1b = radius("b");
    let r2 = radius("c");
    let r2b = radius("e");
    let r3 = radius("g");
    assert!((r1 - r1b).abs() < 1e-6, "same-depth nodes share a ring");
    assert!((r2 - r2b).abs() < 1e-6);
    assert!(
        r1 > 1.0 && r2 > r1 + 1.0 && r3 > r2 + 1.0,
        "depth rings widen"
    );

    // Options affect radii or orientation.
    let wide = run(
        "digraph T { ring_gap=120.0; r -> a; r -> b; a -> c; a -> d; b -> e; b -> f; c -> g; c -> h }",
        Engine::RadialTree,
    );
    let wide_root = center(&wide, id_of(&wide, "r"));
    let wr = {
        let c = center(&wide, id_of(&wide, "a"));
        ((c.0 - wide_root.0).powi(2) + (c.1 - wide_root.1).powi(2)).sqrt()
    };
    assert!(wr > r1, "ring_gap must increase ring radius");
    let rotated = run(
        "digraph T { start_angle=45.0; r -> a; r -> b; a -> c; a -> d; b -> e; b -> f; c -> g; c -> h }",
        Engine::RadialTree,
    );
    assert_ne!(g.layout.pos, rotated.layout.pos, "start_angle must rotate");
    let rooted = run(
        "digraph T { root=a; r -> a; r -> b; a -> c; a -> d; b -> e; b -> f; c -> g; c -> h }",
        Engine::RadialTree,
    );
    assert_finite_positions(&rooted, "radial-tree rooted");
    assert_no_box_overlap(&rooted, "radial-tree rooted");

    let forest = run("digraph F { a -> b; c -> d }", Engine::RadialTree);
    assert_finite_positions(&forest, "radial-tree forest");
    assert_no_box_overlap(&forest, "radial-tree forest");

    let mut cycle = parse_dot("digraph C { a -> b; b -> c; c -> a }").unwrap();
    let msg =
        failure_message(gvc::layout(&mut cycle, Engine::RadialTree).expect_err("cycle must fail"));
    assert!(
        msg.contains("radial tree layout requires a tree input"),
        "{msg}"
    );
    let mut diamond = parse_dot("digraph D { a -> b; a -> c; b -> d; c -> d }").unwrap();
    let msg = failure_message(
        gvc::layout(&mut diamond, Engine::RadialTree).expect_err("diamond must fail"),
    );
    assert!(
        msg.contains("radial tree layout requires a tree input"),
        "{msg}"
    );
}

#[cfg(feature = "layout-treemap-extra")]
#[test]
fn strip_treemap_tiles_area_and_respects_weights() {
    let manifest = include_str!("../Cargo.toml");
    assert!(manifest.contains("layout-treemap-extra = ["));
    let alg = schema_gen::algorithm("strip-treemap").expect("registered");
    assert_eq!(alg.family, "treemap");
    assert_eq!(alg.provider, "layout-treemap-extra");
    assert!(!alg.open);
    assert_eq!(Engine::parse("strip-treemap"), Some(Engine::StripTreemap));
    assert_eq!(Engine::StripTreemap.name(), "strip-treemap");
    assert!(
        gvc::layout_plugin_list()
            .split(' ')
            .all(|n| n != "strip-treemap")
    );
    let opt = |k: &str| alg.options.iter().find(|o| o.name == k).expect(k);
    assert_eq!(opt("orientation").default, "horizontal");
    assert_eq!(opt("aspect").default, "1.0");
    assert_eq!(opt("padding").default, "0.0");
    assert_eq!(opt("area").default, "0.0");

    let weights = [4.0, 1.0, 3.0, 2.0, 5.0, 2.0];
    let source = "digraph T { a0 [area=4]; a1 [area=1]; a2 [area=3]; a3 [area=2]; a4 [area=5]; a5 [area=2] }";
    let g = run(source, Engine::StripTreemap);
    let g2 = run(source, Engine::StripTreemap);
    assert_eq!(g.layout.pos, g2.layout.pos, "strip-treemap deterministic");
    assert_finite_positions(&g, "strip-treemap");
    assert_renders(&g, "strip-treemap");

    let boxes = node_boxes(&g);
    assert_eq!(boxes.len(), weights.len());
    assert_no_box_overlap(&g, "strip-treemap");
    let mut sum_area = 0.0;
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut ratios = Vec::new();
    for (i, &(_, lo, hi)) in boxes.iter().enumerate() {
        let w = hi.0 - lo.0;
        let h = hi.1 - lo.1;
        assert!(w > 0.0 && h > 0.0, "degenerate treemap box");
        let area = w * h;
        sum_area += area;
        ratios.push(area / weights[i]);
        min_x = min_x.min(lo.0);
        max_x = max_x.max(hi.0);
        min_y = min_y.min(lo.1);
        max_y = max_y.max(hi.1);
    }
    let bbox_w = max_x - min_x;
    let bbox_h = max_y - min_y;
    let bbox_area = bbox_w * bbox_h;
    assert!(
        (sum_area - bbox_area).abs() / bbox_area < 1e-4,
        "boxes must tile the target: sum {sum_area} vs bbox {bbox_area}"
    );
    let ref_ratio = ratios[0];
    for (i, &r) in ratios.iter().enumerate() {
        assert!(
            (r - ref_ratio).abs() / ref_ratio < 1e-3,
            "node {i} area ratio {r} != {ref_ratio}"
        );
    }
    let total: f64 = weights.iter().sum();
    let pt = 72.0;
    assert!(
        (bbox_w - total.sqrt() * pt).abs() < 0.05,
        "target width {} != {}",
        bbox_w,
        total.sqrt() * pt
    );
    assert!(
        (bbox_h - total.sqrt() * pt).abs() < 0.05,
        "target height {} != {}",
        bbox_h,
        total.sqrt() * pt
    );

    // Aspect shapes the target rectangle and yields multiple strips.
    let wide = run(
        "digraph T { aspect=4.0; a0 [area=4]; a1 [area=1]; a2 [area=3]; a3 [area=2]; a4 [area=5]; a5 [area=2] }",
        Engine::StripTreemap,
    );
    let wide_boxes = node_boxes(&wide);
    let wx = wide_boxes
        .iter()
        .map(|b| b.2.0)
        .fold(f64::NEG_INFINITY, f64::max)
        - wide_boxes
            .iter()
            .map(|b| b.1.0)
            .fold(f64::INFINITY, f64::min);
    let wy = wide_boxes
        .iter()
        .map(|b| b.2.1)
        .fold(f64::NEG_INFINITY, f64::max)
        - wide_boxes
            .iter()
            .map(|b| b.1.1)
            .fold(f64::INFINITY, f64::min);
    assert!(
        (wx / wy - 4.0).abs() / 4.0 < 1e-3,
        "aspect must shape target: {wx}/{wy}"
    );
    let rows = wide_boxes
        .iter()
        .map(|b| ((b.1.1 + b.2.1) * 0.5 * 1000.0).round() as i64)
        .collect::<std::collections::BTreeSet<_>>();
    assert!(rows.len() > 1, "varied weights/aspect must produce strips");

    let vertical = run(
        "digraph T { orientation=vertical; a0 [area=4]; a1 [area=1]; a2 [area=3]; a3 [area=2]; a4 [area=5]; a5 [area=2] }",
        Engine::StripTreemap,
    );
    assert_ne!(
        g.layout.pos, vertical.layout.pos,
        "orientation changes layout"
    );
    assert_no_box_overlap(&vertical, "strip-treemap vertical");

    let padded = run(
        "digraph T { padding=2.0; a0 [area=4]; a1 [area=1]; a2 [area=3]; a3 [area=2]; a4 [area=5]; a5 [area=2] }",
        Engine::StripTreemap,
    );
    assert_no_box_overlap(&padded, "strip-treemap padded");
    let pboxes = node_boxes(&padded);
    let psum: f64 = pboxes
        .iter()
        .map(|b| (b.2.0 - b.1.0) * (b.2.1 - b.1.1))
        .sum();
    let pbx = pboxes
        .iter()
        .map(|b| b.2.0)
        .fold(f64::NEG_INFINITY, f64::max)
        - pboxes.iter().map(|b| b.1.0).fold(f64::INFINITY, f64::min);
    let pby = pboxes
        .iter()
        .map(|b| b.2.1)
        .fold(f64::NEG_INFINITY, f64::max)
        - pboxes.iter().map(|b| b.1.1).fold(f64::INFINITY, f64::min);
    assert!(psum < pbx * pby * 0.99, "padding must create gaps");

    let sized = run(
        "digraph S { b0 [size=2]; b1 [size=2] }",
        Engine::StripTreemap,
    );
    let sboxes = node_boxes(&sized);
    let a0 = (sboxes[0].2.0 - sboxes[0].1.0) * (sboxes[0].2.1 - sboxes[0].1.1);
    let a1 = (sboxes[1].2.0 - sboxes[1].1.0) * (sboxes[1].2.1 - sboxes[1].1.1);
    assert!(
        (a0 - a1).abs() / a0 < 1e-3,
        "size attr fallback must weight equally"
    );
}

#[cfg(feature = "layout-fm3")]
#[test]
fn fm3_is_deterministic_finite_and_scales() {
    let manifest = include_str!("../Cargo.toml");
    assert!(manifest.contains("layout-fm3 = ["));
    let alg = schema_gen::algorithm("fm3").expect("registered");
    assert_eq!(alg.family, "force");
    assert_eq!(alg.provider, "layout-fm3");
    assert!(!alg.open);
    assert_eq!(Engine::parse("fm3"), Some(Engine::Fm3));
    assert_eq!(Engine::Fm3.name(), "fm3");
    assert!(gvc::layout_plugin_list().split(' ').all(|n| n != "fm3"));
    let opt = |k: &str| alg.options.iter().find(|o| o.name == k).expect(k);
    assert_eq!(opt("iterations").default, "200");
    assert_eq!(opt("scale").default, "1.0");
    assert_eq!(opt("max_levels").default, "8");
    assert_eq!(opt("prevent_overlap").default, "true");

    let source = grid_source(10, 10, "iterations=40; prevent_overlap=false;", true);
    let start = std::time::Instant::now();
    let g = run(&source, Engine::Fm3);
    let elapsed = start.elapsed();
    let g2 = run(&source, Engine::Fm3);
    assert_eq!(g.layout.pos, g2.layout.pos, "fm3 deterministic");
    assert_eq!(g.layout.pos.len(), 100);
    let (min_x, max_x, min_y, max_y) = assert_finite_positions(&g, "fm3");
    assert!(
        max_x - min_x > 100.0 && max_y - min_y > 100.0,
        "fm3 must spread a 100-node grid"
    );
    assert!(
        elapsed.as_secs_f64() < 10.0,
        "fm3 too slow on 100 nodes: {elapsed:?}"
    );
    assert_renders(&g, "fm3");

    let small = grid_source(
        4,
        4,
        "scale=0.5; iterations=30; prevent_overlap=false;",
        false,
    );
    let large = grid_source(
        4,
        4,
        "scale=2.0; iterations=30; prevent_overlap=false;",
        false,
    );
    let sp = run(&small, Engine::Fm3);
    let lg = run(&large, Engine::Fm3);
    let span = |g: &Graph| {
        let (x0, x1, y0, y1) = assert_finite_positions(g, "fm3");
        (x1 - x0) + (y1 - y0)
    };
    assert!(span(&lg) > span(&sp), "scale must enlarge fm3 layout");

    let flat = run(
        "digraph G { max_levels=1; iterations=10; a -> b; b -> c; c -> a; a -> d; d -> e }",
        Engine::Fm3,
    );
    assert_finite_positions(&flat, "fm3 flat");
    let zero = run(
        "digraph G { iterations=0; a -> b; b -> c; c -> a }",
        Engine::Fm3,
    );
    assert_finite_positions(&zero, "fm3 zero iterations");
}
