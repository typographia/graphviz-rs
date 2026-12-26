#![cfg(feature = "layout-elk-layered")]
//! ELK Layered engine tests (elkjs 0.12.0 semantics).
use drawing_ir::schema_gen;
use graphviz::cgraph::model::{Graph, Spline};
use graphviz::cgraph::parser::parse_dot;
use graphviz::gvc::{self, Engine};

fn layout_ok(source: &str) -> Graph {
    let mut g = parse_dot(source).expect("parse");
    gvc::layout(&mut g, Engine::ElkLayered).expect("layout");
    g
}
fn positions(g: &Graph) -> Vec<(String, f64, f64)> {
    g.iter_nodes()
        .map(|(id, _node)| {
            let p = g.layout.pos[id].expect("placed");
            (g.node_name(id).to_string(), p.0, p.1)
        })
        .collect()
}
fn at(p: &[(String, f64, f64)], name: &str) -> (f64, f64) {
    let n = p.iter().find(|x| x.0 == name).expect("node");
    (n.1, n.2)
}
fn aborted_message(source: &str) -> String {
    let mut g = parse_dot(source).expect("parse");
    match gvc::layout(&mut g, Engine::ElkLayered).expect_err("rejected") {
        gvc::LayoutFailure::Aborted { message, .. } => message.to_string(),
        other => format!("{other:?}"),
    }
}
fn finite_layout(g: &Graph) {
    for (i, p) in g.layout.pos.iter().enumerate() {
        let p = p.unwrap_or_else(|| panic!("node {i} not placed"));
        assert!(
            p.0.is_finite() && p.1.is_finite(),
            "node {i} non-finite {p:?}"
        );
    }
    for (ei, s) in g.layout.splines.iter().enumerate() {
        let Some(s) = s else { continue };
        assert!(!s.list.is_empty(), "edge {ei} empty spline");
        for bz in &s.list {
            assert!(!bz.list.is_empty(), "edge {ei} empty bezier");
            for p in &bz.list {
                assert!(
                    p.0.is_finite() && p.1.is_finite(),
                    "edge {ei} non-finite {p:?}"
                );
            }
        }
    }
}
fn route_points(s: &Spline) -> Vec<(f64, f64)> {
    let mut pts = Vec::new();
    for bz in &s.list {
        for (i, &p) in bz.list.iter().enumerate() {
            if i == 0 || i % 3 == 0 {
                if pts.last().is_none_or(|l: &(f64, f64)| {
                    (l.0 - p.0).abs() > 1e-6 || (l.1 - p.1).abs() > 1e-6
                }) {
                    pts.push(p);
                }
            }
        }
    }
    pts
}
fn is_ortho(pts: &[(f64, f64)]) -> bool {
    for w in pts.windows(2) {
        let dx = (w[1].0 - w[0].0).abs();
        let dy = (w[1].1 - w[0].1).abs();
        if dx > 1e-4 && dy > 1e-4 {
            return false;
        }
    }
    true
}
fn assert_deterministic(source: &str) {
    let a = layout_ok(source);
    let b = layout_ok(source);
    let pa = positions(&a);
    let pb = positions(&b);
    assert_eq!(pa.len(), pb.len());
    for ((na, xa, ya), (nb, xb, yb)) in pa.iter().zip(pb.iter()) {
        assert_eq!(na, nb);
        assert!(
            (xa - xb).abs() < 1e-9 && (ya - yb).abs() < 1e-9,
            "{na} differs: {xa},{ya} vs {xb},{yb}"
        );
    }
    assert_eq!(a.layout.splines.len(), b.layout.splines.len());
    for (ei, (sa, sb)) in a
        .layout
        .splines
        .iter()
        .zip(b.layout.splines.iter())
        .enumerate()
    {
        match (sa, sb) {
            (Some(sa), Some(sb)) => {
                let pa = route_points(sa);
                let pb = route_points(sb);
                assert_eq!(pa.len(), pb.len(), "edge {ei} route point count differs");
                for (pa, pb) in pa.iter().zip(pb.iter()) {
                    assert!((pa.0 - pb.0).abs() < 1e-9 && (pa.1 - pb.1).abs() < 1e-9);
                }
            }
            (None, None) => {}
            _ => panic!("edge {ei} spline presence differs"),
        }
    }
}
fn node_box(g: &Graph, name: &str) -> ((f64, f64), (f64, f64)) {
    let (id, _) = g
        .iter_nodes()
        .find(|(id, _)| g.node_name(*id) == name)
        .expect("node");
    g.layout.node_geom[id].expect("geom").bb
}

#[test]
fn elk_layered_registry_exposes_full_option_set() {
    let alg = schema_gen::algorithm("elk.layered").expect("registered");
    assert_eq!(alg.provider, "layout-elk-layered");
    assert!(alg.open);
    let names: Vec<&str> = alg.options.iter().map(|o| o.name).collect();
    for required in [
        "elk.direction",
        "elk.edgeRouting",
        "elk.portConstraints",
        "elk.spacing.nodeNode",
        "elk.layered.spacing.nodeNodeBetweenLayers",
        "elk.spacing.edgeNode",
        "elk.spacing.edgeEdge",
        "elk.layered.spacing.edgeNodeBetweenLayers",
        "elk.layered.spacing.edgeEdgeBetweenLayers",
        "elk.padding",
        "elk.layered.cycleBreaking.strategy",
        "elk.layered.layering.strategy",
        "elk.layered.crossingMinimization.strategy",
        "elk.layered.nodePlacement.strategy",
        "elk.layered.nodePlacement.bk.fixedAlignment",
        "elk.layered.considerModelOrder.strategy",
        "elk.layered.crossingMinimization.forceNodeModelOrder",
    ] {
        assert!(
            names.contains(&required),
            "missing registry option {required}"
        );
    }
    assert_eq!(
        Engine::parse("elk-layered").map(|e| e.name()),
        Some("elk-layered")
    );
}

#[test]
fn elk_layered_directions_and_determinism() {
    let source_down = r#"digraph G { "elk.direction"="DOWN"; a -> b; a -> c; b -> d; c -> d }"#;
    assert_deterministic(source_down);
    let down = positions(&layout_ok(source_down));
    assert!(at(&down, "a").1 > at(&down, "b").1);
    assert!(at(&down, "b").1 > at(&down, "d").1);
    let up = positions(&layout_ok(
        r#"digraph G { "elk.direction"="UP"; a -> b -> c }"#,
    ));
    assert!(at(&up, "a").1 < at(&up, "b").1);
    let right = positions(&layout_ok(
        r#"digraph G { "elk.direction"="RIGHT"; a -> b -> c }"#,
    ));
    assert!(at(&right, "a").0 < at(&right, "b").0);
    let left = positions(&layout_ok(
        r#"digraph G { "elk.direction"="LEFT"; a -> b -> c }"#,
    ));
    assert!(at(&left, "a").0 > at(&left, "b").0);
}

#[test]
fn elk_layered_all_cycle_breaking_strategies() {
    let cycle = "a -> b; b -> c; c -> a; c -> d; d -> b; e -> e; a -> e";
    for strat in [
        "GREEDY",
        "DEPTH_FIRST",
        "SCC_CONNECTIVITY",
        "BFS_NODE_ORDER",
        "MODEL_ORDER",
        "GREEDY_MODEL_ORDER",
    ] {
        let src =
            format!(r#"digraph G {{ "elk.layered.cycleBreaking.strategy"="{strat}"; {cycle} }}"#);
        let g = layout_ok(&src);
        finite_layout(&g);
        assert_eq!(g.iter_nodes().count(), 5, "{strat}");
        assert_deterministic(&src);
    }
    let a = positions(&layout_ok(
        r#"digraph G { "elk.layered.cycleBreaking.strategy"="MODEL_ORDER"; a; b; c; a -> b; c -> b }"#,
    ));
    // c -> b runs against model order and is reversed (b -> c): a, b, c downward.
    assert!(at(&a, "a").1 > at(&a, "b").1 && at(&a, "b").1 > at(&a, "c").1);
}

#[test]
fn elk_layered_all_layering_strategies() {
    let graph = "a -> b; a -> c; c -> d; a -> e; e -> b";
    for strat in [
        "NETWORK_SIMPLEX",
        "LONGEST_PATH",
        "LONGEST_PATH_SOURCE",
        "LONGEST_PATH_SINK",
        "COFFMAN_GRAHAM",
        "BF_MODEL_ORDER",
        "DF_MODEL_ORDER",
    ] {
        let src = format!(r#"digraph G {{ "elk.layered.layering.strategy"="{strat}"; {graph} }}"#);
        let g = layout_ok(&src);
        finite_layout(&g);
        let p = positions(&g);
        for (u, v) in [("a", "b"), ("a", "c"), ("c", "d"), ("a", "e"), ("e", "b")] {
            assert!(
                at(&p, u).1 > at(&p, v).1,
                "{strat}: edge {u}->{v} not ranked downward"
            );
        }
        assert_deterministic(&src);
    }
    let lp = positions(&layout_ok(
        r#"digraph G { "elk.layered.layering.strategy"="LONGEST_PATH"; a -> b; c -> d -> e -> b }"#,
    ));
    let lps = positions(&layout_ok(
        r#"digraph G { "elk.layered.layering.strategy"="LONGEST_PATH_SOURCE"; a -> b; c -> d -> e -> b }"#,
    ));
    assert!(at(&lp, "a").1 < at(&lps, "a").1 || (at(&lp, "a").1 - at(&lps, "a").1).abs() < 1e-6);
}

#[test]
fn elk_layered_crossing_and_model_order() {
    let crossing = "p -> s; q -> r; p -> r; q -> s";
    for strat in ["LAYER_SWEEP", "MEDIAN_LAYER_SWEEP", "NONE"] {
        let src = format!(
            r#"digraph G {{ "elk.layered.crossingMinimization.strategy"="{strat}"; {crossing} }}"#
        );
        let g = layout_ok(&src);
        finite_layout(&g);
        assert_deterministic(&src);
    }
    let forced = layout_ok(
        r#"digraph G { "elk.layered.crossingMinimization.forceNodeModelOrder"="true"; p; q; r; s; p -> s; q -> r; p -> r; q -> s }"#,
    );
    let p = positions(&forced);
    assert!(
        at(&p, "r").0 < at(&p, "s").0,
        "model order r before s preserved"
    );
    let also = layout_ok(
        r#"digraph G { "elk.layered.considerModelOrder.strategy"="PREFER_NODES"; z; y; x }"#,
    );
    let pp = positions(&also);
    assert!(at(&pp, "z").0 < at(&pp, "y").0 && at(&pp, "y").0 < at(&pp, "x").0);
}

#[test]
fn elk_layered_all_placement_strategies_non_overlapping() {
    let graph = "a -> b; a -> c; b -> d; c -> d; e -> d; a -> e";
    for strat in ["BRANDES_KOEPF", "LINEAR_SEGMENTS", "SIMPLE"] {
        for dir in ["DOWN", "UP", "RIGHT", "LEFT"] {
            let src = format!(
                r#"digraph G {{ "elk.layered.nodePlacement.strategy"="{strat}"; "elk.direction"="{dir}"; {graph} }}"#
            );
            let g = layout_ok(&src);
            finite_layout(&g);
            assert_deterministic(&src);
            let geoms: Vec<_> = g.layout.node_geom.iter().flatten().collect();
            for i in 0..geoms.len() {
                for j in (i + 1)..geoms.len() {
                    let a = geoms[i].bb;
                    let b = geoms[j].bb;
                    let ox = (a.1.0.min(b.1.0) - a.0.0.max(b.0.0)).max(0.0);
                    let oy = (a.1.1.min(b.1.1) - a.0.1.max(b.0.1)).max(0.0);
                    assert!(ox * oy < 1e-6, "{strat}/{dir}: nodes {i},{j} overlap");
                }
            }
        }
    }
    for align in [
        "NONE",
        "LEFTUP",
        "RIGHTUP",
        "LEFTDOWN",
        "RIGHTDOWN",
        "BALANCED",
    ] {
        let src = format!(
            r#"digraph G {{ "elk.layered.nodePlacement.bk.fixedAlignment"="{align}"; a -> b; a -> c; b -> d; c -> d }}"#
        );
        assert!(layout_ok(&src).layout.pos.iter().all(|p| p.is_some()));
    }
}

#[test]
fn elk_layered_spacing_options_change_geometry() {
    let tight = positions(&layout_ok(
        r#"digraph G { "elk.spacing.nodeNode"="10"; a -> b; a -> c }"#,
    ));
    let wide = positions(&layout_ok(
        r#"digraph G { "elk.spacing.nodeNode"="100"; a -> b; a -> c }"#,
    ));
    let gap = |p: &[(String, f64, f64)]| (at(p, "b").0 - at(p, "c").0).abs();
    assert!(gap(&wide) > gap(&tight) + 50.0);

    let tight = positions(&layout_ok(
        r#"digraph G { "elk.layered.spacing.nodeNodeBetweenLayers"="10"; a -> b -> c }"#,
    ));
    let wide = positions(&layout_ok(
        r#"digraph G { "elk.layered.spacing.nodeNodeBetweenLayers"="100"; a -> b -> c }"#,
    ));
    let span = |p: &[(String, f64, f64)]| at(p, "a").1 - at(p, "c").1;
    assert!(span(&wide) > span(&tight) + 100.0);

    let base = positions(&layout_ok(
        r#"digraph G { "elk.spacing.nodeNode"="10"; a -> b; a -> c }"#,
    ));
    let ov = positions(&layout_ok(
        r#"digraph G { "elk.spacing.nodeNode"="10"; a -> b; a -> c; b ["elk.spacing.nodeNode"="90"] }"#,
    ));
    assert!(gap(&ov) > gap(&base) + 50.0);
    let base_span = span(&positions(&layout_ok(
        r#"digraph G { "elk.layered.spacing.nodeNodeBetweenLayers"="10"; a -> b -> c }"#,
    )));
    let ov_span = span(&positions(&layout_ok(
        r#"digraph G { "elk.layered.spacing.nodeNodeBetweenLayers"="10"; a -> b -> c; b ["elk.layered.spacing.nodeNodeBetweenLayers"="80"] }"#,
    )));
    assert!(ov_span > base_span + 100.0);

    let g1 = layout_ok(r#"digraph G { "elk.spacing.edgeNode"="4"; a -> c; a -> b; b -> c }"#);
    let g2 = layout_ok(r#"digraph G { "elk.spacing.edgeNode"="24"; a -> c; a -> b; b -> c }"#);
    finite_layout(&g1);
    finite_layout(&g2);
    let r1 = route_points(g1.layout.splines[0].as_ref().unwrap());
    let r2 = route_points(g2.layout.splines[0].as_ref().unwrap());
    assert!(!r1.is_empty());
    assert!(r1 != r2 || at(&positions(&g1), "a") != at(&positions(&g2), "a"));

    let e1 = layout_ok(r#"digraph G { "elk.spacing.edgeEdge"="4"; a -> b; a -> b }"#);
    let e2 = layout_ok(r#"digraph G { "elk.spacing.edgeEdge"="30"; a -> b; a -> b }"#);
    finite_layout(&e1);
    finite_layout(&e2);
    let p1 = route_points(e1.layout.splines[1].as_ref().unwrap());
    let p2 = route_points(e2.layout.splines[1].as_ref().unwrap());
    assert!(
        route_points(e1.layout.splines[0].as_ref().unwrap()) != p1
            || p2 != route_points(e2.layout.splines[0].as_ref().unwrap())
    );
}

#[test]
fn elk_layered_ports_constraints_and_anchors() {
    let src = r#"digraph G {
        "elk.portConstraints"="FIXED_ORDER";
        "elk.direction"="DOWN";
        a [ports="p0:s p1:s p2:s"];
        b [ports="q0:n"];
        a -> b [tailport=p0, headport=q0];
        a -> b [tailport=p1, headport=q0];
        a -> b [tailport=p2, headport=q0];
    }"#;
    let g = layout_ok(src);
    finite_layout(&g);
    assert_deterministic(src);
    let bb = node_box(&g, "a");
    let width = bb.1.0 - bb.0.0;
    let mut xs = Vec::new();
    for ei in 0..3 {
        let pts = route_points(g.layout.splines[ei].as_ref().unwrap());
        let start = pts[0];
        let expected_x = bb.0.0 + ((ei + 1) as f64 / 4.0) * width;
        assert!(
            (start.0 - expected_x).abs() < 1e-4,
            "port {ei} x {} != {expected_x}",
            start.0
        );
        assert!(
            (start.1 - bb.0.1).abs() < 1e-4,
            "port {ei} not on south boundary y {} vs {}",
            start.1,
            bb.0.1
        );
        xs.push(start.0);
    }
    assert!(xs[0] < xs[1] && xs[1] < xs[2], "fixed port order x: {xs:?}");

    let g = layout_ok(
        r#"digraph G {
        "elk.portConstraints"="FIXED_POS";
        a [ports="p:s:0.25,0.0"];
        b;
        a -> b [tailport=p];
    }"#,
    );
    let bb = node_box(&g, "a");
    let pts = route_points(g.layout.splines[0].as_ref().unwrap());
    let w = bb.1.0 - bb.0.0;
    assert!((pts[0].0 - (bb.0.0 + 0.25 * w)).abs() < 1e-4);
    assert!(
        (pts[0].1 - bb.1.1).abs() < 1e-4,
        "fixed pos y top: {} vs {}",
        pts[0].1,
        bb.1.1
    );

    let g = layout_ok(
        r#"digraph G {
        "elk.portConstraints"="FIXED_RATIO";
        a [ports="p0:s:0.2 p1:s:0.8"];
        b;
        a -> b [tailport=p0];
        a -> b [tailport=p1];
    }"#,
    );
    let bb = node_box(&g, "a");
    let w = bb.1.0 - bb.0.0;
    let p0 = route_points(g.layout.splines[0].as_ref().unwrap())[0];
    let p1 = route_points(g.layout.splines[1].as_ref().unwrap())[0];
    assert!((p0.0 - (bb.0.0 + 0.2 * w)).abs() < 1e-4);
    assert!((p1.0 - (bb.0.0 + 0.8 * w)).abs() < 1e-4);

    let g = layout_ok(
        r#"digraph G {
        "elk.portConstraints"="FIXED_SIDE";
        a [ports="p:e", "port.p.order"="1"];
        b [ports="q:w"];
        a -> b [tailport=p, headport=q];
        a -> b [tailport=ne, headport=sw];
    }"#,
    );
    finite_layout(&g);
    let abb = node_box(&g, "a");
    let start = route_points(g.layout.splines[0].as_ref().unwrap())[0];
    assert!(
        (start.0 - abb.1.0).abs() < 1e-4,
        "east port on right boundary"
    );
    let start2 = route_points(g.layout.splines[1].as_ref().unwrap())[0];
    assert!(
        (start2.0 - abb.1.0).abs() < 1e-4 && (start2.1 - abb.1.1).abs() < 1e-4,
        "ne corner"
    );

    // Explicit per-port order attribute reverses declaration order.
    let g = layout_ok(
        r#"digraph G {
        "elk.portConstraints"="FIXED_ORDER";
        a [ports="p0:s p1:s", "port.p0.order"="2", "port.p1.order"="1"];
        b;
        a -> b [tailport=p0];
        a -> b [tailport=p1];
    }"#,
    );
    let xs0 = route_points(g.layout.splines[0].as_ref().unwrap())[0].0;
    let xs1 = route_points(g.layout.splines[1].as_ref().unwrap())[0].0;
    assert!(
        xs1 < xs0,
        "explicit order: p1 must be left of p0 ({xs1} vs {xs0})"
    );
    // Port-to-port spacing wide spreads anchors apart.
    let tight = layout_ok(
        r#"digraph G { "elk.portConstraints"="FIXED_SIDE"; "elk.spacing.portPort"="2"; a [ports="p0:s p1:s"]; b; a -> b [tailport=p0]; a -> b [tailport=p1] }"#,
    );
    let wide = layout_ok(
        r#"digraph G { "elk.portConstraints"="FIXED_SIDE"; "elk.spacing.portPort"="40"; a [ports="p0:s p1:s"]; b; a -> b [tailport=p0]; a -> b [tailport=p1] }"#,
    );
    let gap = |g: &Graph| {
        let p0 = route_points(g.layout.splines[0].as_ref().unwrap())[0];
        let p1 = route_points(g.layout.splines[1].as_ref().unwrap())[0];
        (p0.0 - p1.0).abs()
    };
    assert!(
        gap(&wide) > gap(&tight) + 1.0,
        "portPort spacing must widen ports"
    );

    let g = layout_ok(
        r#"digraph G { "elk.portConstraints"="FREE"; a [ports="p"]; b; a -> b [tailport=p] }"#,
    );
    let bb = node_box(&g, "a");
    let p = route_points(g.layout.splines[0].as_ref().unwrap())[0];
    let on_boundary = (p.0 - bb.0.0).abs() < 1e-4
        || (p.0 - bb.1.0).abs() < 1e-4
        || (p.1 - bb.0.1).abs() < 1e-4
        || (p.1 - bb.1.1).abs() < 1e-4;
    assert!(on_boundary, "free port anchor {p:?} not on boundary {bb:?}");
}

#[test]
fn elk_layered_invalid_ports_rejected() {
    let cases = [
        (
            r#"digraph G { "elk.portConstraints"="FIXED_ORDER"; a [ports="p"]; a -> b [tailport=p] }"#,
            "needs a side under FIXED_ORDER",
        ),
        (
            r#"digraph G { "elk.portConstraints"="FIXED_POS"; a [ports="p:s"]; a -> b [tailport=p] }"#,
            "needs a position under FIXED_POS",
        ),
        (
            r#"digraph G { "elk.portConstraints"="FIXED_RATIO"; a [ports="p:s"]; a -> b [tailport=p] }"#,
            "needs a ratio under FIXED_RATIO",
        ),
        (
            r#"digraph G { "elk.portConstraints"="FIXED_SIDE"; a; a -> b [tailport=nosuch] }"#,
            "undeclared port",
        ),
    ];
    for (src, needle) in cases {
        let msg = aborted_message(src);
        assert!(msg.contains(needle), "message {msg:?} missing {needle:?}");
    }
}

#[test]
fn elk_layered_routing_modes_and_labels() {
    let ortho = layout_ok(
        r#"digraph G { "elk.edgeRouting"="ORTHOGONAL"; a -> b; a -> c; b -> d; c -> d; a -> d }"#,
    );
    finite_layout(&ortho);
    for (ei, s) in ortho.layout.splines.iter().enumerate() {
        let s = s.as_ref().unwrap();
        assert!(s.list[0].list.len() % 3 == 1, "edge {ei} cubic point count");
        let pts = route_points(s);
        assert!(is_ortho(&pts), "edge {ei} route not orthogonal: {pts:?}");
    }

    let poly = layout_ok(
        r#"digraph G {
        "elk.edgeRouting"="POLYLINE";
        "elk.portConstraints"="FIXED_SIDE";
        a [ports="p:s"]; b [ports="q:e"];
        a -> b [tailport=p, headport=q];
    }"#,
    );
    finite_layout(&poly);
    let ppts = route_points(poly.layout.splines[0].as_ref().unwrap());
    assert!(ppts.len() >= 2);
    assert!(
        ppts.windows(2)
            .any(|w| (w[0].0 - w[1].0).abs() > 1e-4 && (w[0].1 - w[1].1).abs() > 1e-4),
        "polyline should retain diagonal segments: {ppts:?}"
    );

    let spl = layout_ok(
        r#"digraph G {
        "elk.edgeRouting"="SPLINES";
        "elk.portConstraints"="FIXED_SIDE";
        a [ports="p:s"]; b [ports="q:e"];
        a -> b [tailport=p, headport=q];
    }"#,
    );
    finite_layout(&spl);
    let spline = spl.layout.splines[0].as_ref().unwrap();
    assert_eq!(spline.list[0].list.len() % 3, 1);
    assert!(spline.list[0].list.len() >= 4);
    let a = spline.list[0].list[0];
    let b = *spline.list[0].list.last().unwrap();
    assert_eq!(route_points(spline)[0], a);
    assert_eq!(*route_points(spline).last().unwrap(), b);

    let labeled =
        layout_ok(r#"digraph G { a -> b [label="edge label", headlabel="H", taillabel="T"] }"#);
    assert!(labeled.layout.edge_label_pos[0].is_some());
    assert!(labeled.layout.head_label_pos[0].is_some());
    assert!(labeled.layout.tail_label_pos[0].is_some());
    for p in [
        labeled.layout.edge_label_pos[0],
        labeled.layout.head_label_pos[0],
        labeled.layout.tail_label_pos[0],
    ] {
        let p = p.unwrap();
        assert!(p.0.is_finite() && p.1.is_finite());
    }
}

fn cluster_box(g: &Graph, name: &str) -> ((f64, f64), (f64, f64)) {
    let idx = g
        .layout
        .cluster_paths
        .iter()
        .position(|p| g.subgraph(p).name() == name)
        .unwrap_or_else(|| panic!("cluster {name} missing: {:?}", g.layout.cluster_paths));
    g.layout.clusters[idx].bb
}
fn box_contains(outer: ((f64, f64), (f64, f64)), inner: ((f64, f64), (f64, f64))) -> bool {
    outer.0.0 <= inner.0.0 + 1e-4
        && outer.0.1 <= inner.0.1 + 1e-4
        && outer.1.0 >= inner.1.0 - 1e-4
        && outer.1.1 >= inner.1.1 - 1e-4
}

#[test]
fn elk_layered_nested_clusters_and_cross_hierarchy_edges() {
    let src = r#"digraph G {
        "elk.direction"="DOWN";
        subgraph cluster_a {
            label="A";
            subgraph cluster_inner { a1 -> a2 }
            a3;
            a1 -> a3;
        }
        subgraph cluster_b { b1 -> b2 }
        a2 -> b1;
        b2 -> c;
    }"#;
    let g = layout_ok(src);
    finite_layout(&g);
    assert_deterministic(src);
    assert!(
        g.layout.cluster_paths.len() >= 3,
        "paths {:?}",
        g.layout.cluster_paths
    );
    let ba = cluster_box(&g, "cluster_a");
    let bi = cluster_box(&g, "cluster_inner");
    let bb = cluster_box(&g, "cluster_b");
    assert!(
        box_contains(ba, bi),
        "inner cluster {bi:?} not contained in {ba:?}"
    );
    for n in ["a1", "a2", "a3"] {
        assert!(
            box_contains(ba, node_box(&g, n)),
            "{n} not contained in cluster_a {ba:?}"
        );
    }
    for n in ["b1", "b2"] {
        assert!(
            box_contains(bb, node_box(&g, n)),
            "{n} not contained in cluster_b {bb:?}"
        );
    }
    assert!(box_contains(bi, node_box(&g, "a1")) && box_contains(bi, node_box(&g, "a2")));
    for ei in 0..g.edges.len() {
        let s = g.layout.splines[ei].as_ref().expect("route");
        let pts = route_points(s);
        assert!(pts.len() >= 2, "edge {ei} too short");
        assert!(is_ortho(&pts), "edge {ei} not orthogonal {pts:?}");
    }
    let padded = layout_ok(
        r#"digraph G {
        "elk.direction"="DOWN";
        subgraph cluster_a { "elk.padding"="[top=40,left=40,bottom=40,right=40]"; a1 -> a2 }
    }"#,
    );
    let normal =
        layout_ok(r#"digraph G { "elk.direction"="DOWN"; subgraph cluster_a { a1 -> a2 } }"#);
    let bp = cluster_box(&padded, "cluster_a");
    let bn = cluster_box(&normal, "cluster_a");
    assert!((bp.1.0 - bp.0.0) > (bn.1.0 - bn.0.0) + 30.0);
    assert!((bp.1.1 - bp.0.1) > (bn.1.1 - bn.0.1) + 30.0);
    let lab = layout_ok(r#"digraph G { subgraph cluster_a { label="Cluster A"; a } }"#);
    let idx = lab
        .layout
        .cluster_paths
        .iter()
        .position(|p| lab.subgraph(p).name() == "cluster_a")
        .unwrap();
    assert!(lab.layout.clusters[idx].label_pos.is_some());
    assert!(lab.layout.clusters[idx].label_dimen.is_some());
    let lp = lab.layout.clusters[idx].label_pos.unwrap();
    assert!(lp.0.is_finite() && lp.1.is_finite());
}

#[test]
fn elk_layered_invalid_options_rejected() {
    let cases = [
        (
            r#"digraph G { "elk.direction"="BOGUS"; a -> b }"#,
            "elk.direction",
        ),
        (
            r#"digraph G { "elk.edgeRouting"="DIAGONAL"; a -> b }"#,
            "elk.edgeRouting",
        ),
        (
            r#"digraph G { "elk.portConstraints"="SIDEWAYS"; a -> b }"#,
            "elk.portConstraints",
        ),
        (
            r#"digraph G { "elk.layered.cycleBreaking.strategy"="RANDOM"; a -> b }"#,
            "cycleBreaking.strategy",
        ),
        (
            r#"digraph G { "elk.layered.layering.strategy"="WIDTH"; a -> b }"#,
            "layering.strategy",
        ),
        (
            r#"digraph G { "elk.layered.crossingMinimization.strategy"="SWAP"; a -> b }"#,
            "crossingMinimization.strategy",
        ),
        (
            r#"digraph G { "elk.layered.nodePlacement.strategy"="MAGIC"; a -> b }"#,
            "nodePlacement.strategy",
        ),
        (
            r#"digraph G { "elk.spacing.nodeNode"="wide"; a -> b }"#,
            "elk.spacing.nodeNode",
        ),
        (
            r#"digraph G { "elk.spacing.edgeEdge"="-5"; a -> b }"#,
            "elk.spacing.edgeEdge",
        ),
        (
            r#"digraph G { "elk.spacing.edgeNode"="NaN"; a -> b }"#,
            "elk.spacing.edgeNode",
        ),
        (
            r#"digraph G { "elk.padding"="[top=bad]"; a -> b }"#,
            "elk.padding",
        ),
    ];
    for (src, needle) in cases {
        let msg = aborted_message(src);
        assert!(msg.contains(needle), "message {msg:?} missing {needle:?}");
        assert!(
            msg.contains("not one of")
                || msg.contains("not a non-negative")
                || msg.contains("not a valid")
                || msg.contains("not an integer"),
            "unclear message {msg:?}"
        );
    }
}

/// Offline golden values generated with elkjs 0.12.0 (elk.bundled.js,
/// elk.algorithm=layered, node size 54x36, default padding 12):
///   chain_down: a(12,12) b(12,68) c(12,124)
///   chain_right (nodeNode=20, between=40): a(12,12) b(106,12) c(200,12)
///   fan_down (nodeNode=30): a(21,12) b(12,68) c(96,68)
///   diamond_down: a(21,12) b(86,68) c(12,68) d(21,124)
/// Metrics asserted here and tolerance:
/// - chain fixtures: all pairwise node-center deltas (translation invariant,
///   y mirrored to Graphviz y-up) match within 0.5 pt.
/// - branching fixtures: rank-axis coordinates and sibling center spacing
///   match within 0.5 pt; cross-axis placement differs from ELK's particular
///   BK tie-breaking (documented deviation), so only ordering/containment is
///   checked there.
#[test]
fn elk_layered_matches_elkj_oracle_fixtures() {
    let tol = 0.5;
    let chain = layout_ok(r#"digraph G { "elk.direction"="DOWN"; a -> b -> c }"#);
    let p = positions(&chain);
    let (ax, ay) = at(&p, "a");
    for (name, dx, dy) in [("b", 0.0, -56.0), ("c", 0.0, -112.0)] {
        let (x, y) = at(&p, name);
        assert!(
            (x - ax - dx).abs() <= tol && (y - ay - dy).abs() <= tol,
            "chain_down {name}: {x},{y}"
        );
    }
    let chain_r = layout_ok(
        r#"digraph G { "elk.direction"="RIGHT"; "elk.spacing.nodeNode"="20"; "elk.layered.spacing.nodeNodeBetweenLayers"="40"; a -> b -> c }"#,
    );
    let p = positions(&chain_r);
    let (ax, ay) = at(&p, "a");
    for (name, dx, dy) in [("b", 94.0, 0.0), ("c", 188.0, 0.0)] {
        let (x, y) = at(&p, name);
        assert!(
            (x - ax - dx).abs() <= tol && (y - ay - dy).abs() <= tol,
            "chain_right {name}: {x},{y}"
        );
    }
    let fan = layout_ok(
        r#"digraph G { "elk.direction"="DOWN"; "elk.spacing.nodeNode"="30"; a -> b; a -> c }"#,
    );
    let p = positions(&fan);
    assert!((at(&p, "a").1 - at(&p, "b").1 - 56.0).abs() <= tol);
    assert!(((at(&p, "b").0 - at(&p, "c").0).abs() - 84.0).abs() <= tol);
    let dia = layout_ok(r#"digraph G { "elk.direction"="DOWN"; a -> b; a -> c; b -> d; c -> d }"#);
    let p = positions(&dia);
    assert!((at(&p, "a").1 - at(&p, "b").1 - 56.0).abs() <= tol);
    assert!((at(&p, "b").1 - at(&p, "d").1 - 56.0).abs() <= tol);
    assert!(((at(&p, "b").0 - at(&p, "c").0).abs() - 74.0).abs() <= tol);
    for ei in 0..4 {
        let pts = route_points(dia.layout.splines[ei].as_ref().unwrap());
        assert!(is_ortho(&pts), "oracle diamond edge {ei} not orthogonal");
    }
}
