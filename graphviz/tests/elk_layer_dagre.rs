//! ELK layered and dagre adapters over the dot pipeline.
use graphviz::gvc::Engine;

#[cfg(any(feature = "layout-elk-layered", feature = "layout-dagre"))]
use drawing_ir::schema_gen;
#[cfg(any(feature = "layout-elk-layered", feature = "layout-dagre"))]
use graphviz::cgraph::model::Graph;
#[cfg(any(feature = "layout-elk-layered", feature = "layout-dagre"))]
use graphviz::cgraph::parser::parse_dot;
#[cfg(any(feature = "layout-elk-layered", feature = "layout-dagre"))]
use graphviz::gvc;

#[cfg(any(feature = "layout-elk-layered", feature = "layout-dagre"))]
fn layout_ok(source: &str, engine: Engine) -> Graph {
    let mut g = parse_dot(source).expect("parse");
    gvc::layout(&mut g, engine).expect("layout");
    g
}

#[cfg(any(feature = "layout-elk-layered", feature = "layout-dagre"))]
fn positions(g: &Graph) -> Vec<(String, f64, f64)> {
    g.iter_nodes()
        .map(|(id, _node)| {
            let p = g.layout.pos[id].expect("placed");
            (g.node_name(id).to_string(), p.0, p.1)
        })
        .collect()
}

#[cfg(any(feature = "layout-elk-layered", feature = "layout-dagre"))]
fn at(p: &[(String, f64, f64)], name: &str) -> (f64, f64) {
    let n = p.iter().find(|x| x.0 == name).expect("node");
    (n.1, n.2)
}

#[cfg(any(feature = "layout-elk-layered", feature = "layout-dagre"))]
fn aborted_message(source: &str, engine: Engine) -> String {
    let mut g = parse_dot(source).expect("parse");
    match gvc::layout(&mut g, engine).expect_err("rejected") {
        gvc::LayoutFailure::Aborted { message, .. } => message.to_string(),
        other => format!("{other:?}"),
    }
}

#[cfg(not(feature = "layout-elk-layered"))]
#[test]
fn elk_layered_engine_is_absent_when_feature_off() {
    assert_eq!(Engine::parse("elk-layered"), None);
}

#[cfg(not(feature = "layout-dagre"))]
#[test]
fn dagre_engine_is_absent_when_feature_off() {
    assert_eq!(Engine::parse("dagre"), None);
}

#[cfg(feature = "layout-elk-layered")]
#[test]
fn elk_layered_maps_direction_and_validates_values() {
    let alg = schema_gen::algorithm("elk.layered").expect("registered");
    assert_eq!(alg.provider, "layout-elk-layered");
    assert!(alg.open);
    let names: Vec<&str> = alg.options.iter().map(|o| o.name).collect();
    for required in [
        "elk.direction",
        "elk.edgeRouting",
        "elk.spacing.nodeNode",
        "elk.spacing.edgeNode",
        "elk.layered.spacing.nodeNodeBetweenLayers",
        "elk.portConstraints",
    ] {
        assert!(names.contains(&required), "missing option {required}");
    }
    assert_eq!(
        Engine::parse("elk-layered").map(|e| e.name()),
        Some("elk-layered")
    );

    let down = positions(&layout_ok(
        "digraph G { a -> b; a -> c; b -> d; c -> d }",
        Engine::ElkLayered,
    ));
    assert!(at(&down, "a").1 > at(&down, "b").1, "DOWN maps to TB");

    let right = positions(&layout_ok(
        r#"digraph G { "elk.direction"="RIGHT"; a -> b; a -> c; b -> d; c -> d }"#,
        Engine::ElkLayered,
    ));
    assert!(at(&right, "a").0 < at(&right, "b").0);
    assert!(at(&right, "b").0 < at(&right, "d").0);

    let left = positions(&layout_ok(
        r#"digraph G { "elk.direction"="LEFT"; a -> b -> c }"#,
        Engine::ElkLayered,
    ));
    assert!(at(&left, "a").0 > at(&left, "b").0);
    assert!(at(&left, "b").0 > at(&left, "c").0);

    // A direct layered target attribute wins over the ELK translation.
    let direct = positions(&layout_ok(
        r#"digraph G { "elk.direction"="RIGHT"; direction=TB; a -> b }"#,
        Engine::ElkLayered,
    ));
    assert!(
        (at(&direct, "a").0 - at(&direct, "b").0).abs() < 1e-6,
        "direct target attribute must be kept"
    );
    assert!(at(&direct, "a").1 > at(&direct, "b").1);

    for (source, needle) in [
        (
            r#"digraph G { "elk.direction"="BOGUS"; a -> b }"#,
            "elk.direction",
        ),
        (
            r#"digraph G { "elk.edgeRouting"="DIAGONAL"; a -> b }"#,
            "elk.edgeRouting",
        ),
        (
            r#"digraph G { "elk.portConstraints"="FIXED_RATIO"; a -> b }"#,
            "elk.portConstraints",
        ),
        (
            r#"digraph G { "elk.spacing.nodeNode"="wide"; a -> b }"#,
            "elk.spacing.nodeNode",
        ),
    ] {
        let msg = aborted_message(source, Engine::ElkLayered);
        assert!(
            msg.contains(needle) && msg.contains("not one of")
                || msg.contains("not a non-negative"),
            "{msg} !~ {needle}"
        );
    }
}

#[cfg(feature = "layout-elk-layered")]
#[test]
fn elk_layered_orthogonal_spacing_and_ports() {
    let ortho = layout_ok(
        r#"digraph G { "elk.edgeRouting"="ORTHOGONAL"; a -> b; a -> c; b -> d; c -> d; a -> d }"#,
        Engine::ElkLayered,
    );
    assert!(ortho.layout.splines.len() >= 5);
    for (ei, spl) in ortho.layout.splines.iter().enumerate() {
        let Some(spl) = spl else { continue };
        let list = &spl.list[0].list;
        assert!(list.len() % 3 == 1, "edge {ei}: cubic point count");
        let mut prev = list[0];
        for p in list.iter().skip(3).step_by(3) {
            assert!(
                (p.0 - prev.0).abs() < 1e-6 || (p.1 - prev.1).abs() < 1e-6,
                "edge {ei}: segment {prev:?} -> {p:?} is not axis-aligned"
            );
            prev = *p;
        }
    }
    let polyline = layout_ok(
        r#"digraph G { "elk.edgeRouting"="POLYLINE"; a -> b }"#,
        Engine::ElkLayered,
    );
    assert!(polyline.layout.splines[0].is_some());
    let splines = layout_ok(
        r#"digraph G { "elk.edgeRouting"="SPLINES"; a -> b }"#,
        Engine::ElkLayered,
    );
    assert!(splines.layout.splines[0].is_some());

    let tight = positions(&layout_ok(
        r#"digraph G { "elk.layered.spacing.nodeNodeBetweenLayers"="10"; a -> b; a -> c; b -> d; c -> d }"#,
        Engine::ElkLayered,
    ));
    let wide = positions(&layout_ok(
        r#"digraph G { "elk.layered.spacing.nodeNodeBetweenLayers"="100"; a -> b; a -> c; b -> d; c -> d }"#,
        Engine::ElkLayered,
    ));
    let span = |p: &[(String, f64, f64)]| at(p, "a").1 - at(p, "d").1;
    assert!(
        span(&wide) > span(&tight),
        "layer spacing must widen the rank span: {} <= {}",
        span(&wide),
        span(&tight)
    );
    let tight_nn = positions(&layout_ok(
        r#"digraph G { "elk.spacing.nodeNode"="10"; a -> b; a -> c }"#,
        Engine::ElkLayered,
    ));
    let wide_nn = positions(&layout_ok(
        r#"digraph G { "elk.spacing.nodeNode"="120"; a -> b; a -> c }"#,
        Engine::ElkLayered,
    ));
    let sibling_gap = |p: &[(String, f64, f64)]| (at(p, "b").0 - at(p, "c").0).abs();
    assert!(
        sibling_gap(&wide_nn) > sibling_gap(&tight_nn),
        "node spacing must separate siblings"
    );

    let _ = layout_ok(
        r#"digraph G { "elk.portConstraints"="FIXED_SIDE"; a -> b [tailport=ne, headport=sw] }"#,
        Engine::ElkLayered,
    );
}

#[cfg(feature = "layout-dagre")]
#[test]
fn dagre_maps_rankdir_spacing_and_margins() {
    let alg = schema_gen::algorithm("dagre").expect("registered");
    assert_eq!(alg.provider, "layout-dagre");
    assert!(alg.open);
    assert_eq!(Engine::parse("dagre").map(|e| e.name()), Some("dagre"));
    assert_eq!(
        schema_gen::algorithm("sugiyama").map(|a| a.name),
        Some("dagre")
    );

    let lr = positions(&layout_ok(
        "digraph G { rankdir=LR; a -> b -> c }",
        Engine::Dagre,
    ));
    assert!(at(&lr, "a").0 < at(&lr, "b").0);
    assert!(at(&lr, "b").0 < at(&lr, "c").0);

    let msg = aborted_message("digraph G { rankdir=XX; a -> b }", Engine::Dagre);
    assert!(
        msg.contains("dagre: rankdir 'XX' is not one of TB, BT, LR, RL"),
        "{msg}"
    );

    // ranker / acyclicer / align / rankalign are accepted no-ops.
    let _ = layout_ok(
        "digraph G { rankdir=LR; ranker=\"longest-path\"; acyclicer=dfs; align=UL; rankalign=TL; a -> b }",
        Engine::Dagre,
    );

    // nodesep / edgesep / ranksep are points converted to inches.
    let tight = positions(&layout_ok(
        "digraph G { ranksep=36; a -> b }",
        Engine::Dagre,
    ));
    let wide = positions(&layout_ok(
        "digraph G { ranksep=144; a -> b }",
        Engine::Dagre,
    ));
    let y_span = |p: &[(String, f64, f64)]| (at(p, "a").1 - at(p, "b").1).abs();
    assert!(
        y_span(&wide) > y_span(&tight),
        "ranksep must change the rank span: {} <= {}",
        y_span(&wide),
        y_span(&tight)
    );
    let ns_tight = positions(&layout_ok(
        "digraph G { nodesep=10; a -> b; a -> c }",
        Engine::Dagre,
    ));
    let ns_wide = positions(&layout_ok(
        "digraph G { nodesep=80; a -> b; a -> c }",
        Engine::Dagre,
    ));
    let sibling_gap = |p: &[(String, f64, f64)]| (at(p, "b").0 - at(p, "c").0).abs();
    assert!(sibling_gap(&ns_wide) > sibling_gap(&ns_tight));
    let _ = layout_ok("digraph G { edgesep=30; a -> b }", Engine::Dagre);

    // margins translate nodes, geoms, splines and labels by points.
    let base = layout_ok(r#"digraph G { a -> b [label="e"] }"#, Engine::Dagre);
    let shifted = layout_ok(
        r#"digraph G { marginx=30; marginy=40; a -> b [label="e"] }"#,
        Engine::Dagre,
    );
    let (dx, dy) = (30.0, 40.0);
    for (id, _) in base.iter_nodes() {
        let p0 = base.layout.pos[id].expect("placed");
        let p1 = shifted.layout.pos[id].expect("placed");
        assert!((p1.0 - p0.0 - dx).abs() < 1e-9, "node {id} x");
        assert!((p1.1 - p0.1 - dy).abs() < 1e-9, "node {id} y");
        let g0 = base.layout.node_geom[id].expect("geom").bb;
        let g1 = shifted.layout.node_geom[id].expect("geom").bb;
        assert!((g1.0.0 - g0.0.0 - dx).abs() < 1e-9);
        assert!((g1.0.1 - g0.0.1 - dy).abs() < 1e-9);
        assert!((g1.1.0 - g0.1.0 - dx).abs() < 1e-9);
        assert!((g1.1.1 - g0.1.1 - dy).abs() < 1e-9);
    }
    let s0 = base.layout.splines[0].as_ref().expect("spline");
    let s1 = shifted.layout.splines[0].as_ref().expect("spline");
    for (b0, b1) in s0.list.iter().zip(&s1.list) {
        for (p0, p1) in b0.list.iter().zip(&b1.list) {
            assert!((p1.0 - p0.0 - dx).abs() < 1e-9);
            assert!((p1.1 - p0.1 - dy).abs() < 1e-9);
        }
        assert!((b1.sp.0 - b0.sp.0 - dx).abs() < 1e-9);
        assert!((b1.sp.1 - b0.sp.1 - dy).abs() < 1e-9);
        assert!((b1.ep.0 - b0.ep.0 - dx).abs() < 1e-9);
        assert!((b1.ep.1 - b0.ep.1 - dy).abs() < 1e-9);
    }
    assert!((s1.bb.0.0 - s0.bb.0.0 - dx).abs() < 1e-9);
    assert!((s1.bb.1.1 - s0.bb.1.1 - dy).abs() < 1e-9);
    let l0 = base.layout.edge_label_pos[0].expect("label pos");
    let l1 = shifted.layout.edge_label_pos[0].expect("label pos");
    assert!((l1.0 - l0.0 - dx).abs() < 1e-9);
    assert!((l1.1 - l0.1 - dy).abs() < 1e-9);
}
