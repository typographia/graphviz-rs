//! Layout algorithms beyond the Graphviz 16.1.3 reference set: the IR
//! algorithm registry (`drawing_ir::schema_gen::ALGORITHMS`) and the compiled
//! engines must agree.
use drawing_ir::schema_gen;
#[cfg(any(
    feature = "layout-force",
    feature = "layout-tree",
    feature = "layout-structured",
    feature = "layout-layered"
))]
use graphviz::cgraph::parser::parse_dot;
#[cfg(any(
    feature = "layout-force",
    feature = "layout-tree",
    feature = "layout-structured",
    feature = "layout-layered"
))]
use graphviz::gvc;
use graphviz::gvc::Engine;

/// Every compiled engine name is registered in the IR algorithm registry,
/// and engines the registry says are not provided by graphviz-rs stay
/// unparseable.
#[test]
fn engine_registry_and_ir_algorithm_registry_agree() {
    let names = schema_gen::ALGORITHM_NAMES;
    let mut compiled = 0usize;
    for name in [
        "dot",
        "neato",
        "fdp",
        "sfdp",
        "twopi",
        "circo",
        "osage",
        "patchwork",
        "nop",
        "nop1",
        "nop2",
        "forceatlas2",
        "linlog",
    ] {
        match Engine::parse(name) {
            Some(engine) => {
                compiled += 1;
                assert!(
                    names.contains(&engine.name()),
                    "engine {} is compiled but missing from the IR algorithm registry",
                    engine.name()
                );
                let alg = schema_gen::algorithm(engine.name()).expect("registered");
                assert!(
                    alg.provider == "core" || alg.provider.starts_with("layout-"),
                    "{}: provider {} is not a graphviz-rs feature",
                    alg.name,
                    alg.provider
                );
            }
            None => {
                // Not compiled in this build: the registry must not claim
                // graphviz-rs implements it, and no provider should be set
                // for the feature-off case.
                if let Some(alg) = schema_gen::algorithm(name) {
                    assert_ne!(alg.provider, "core", "{}", alg.name);
                }
            }
        }
    }
    assert!(compiled >= 3, "expected core engines to compile");
    // Providers claim real features: every declared provider is a graphviz-rs
    // feature name in the manifest.
    let manifest = include_str!("../Cargo.toml");
    for alg in schema_gen::ALGORITHMS {
        if alg.provider.is_empty() || alg.provider == "core" {
            continue;
        }
        assert!(
            manifest.contains(&format!("{} = [", alg.provider)),
            "algorithm {} names provider feature {} which is not declared in graphviz/Cargo.toml",
            alg.name,
            alg.provider
        );
    }
}

#[cfg(feature = "layout-force")]
#[test]
fn force_engines_lay_out_finite_and_deterministic() {
    let source = "digraph G { a -> b; b -> c; c -> a; a -> d; d -> e; e -> c }";
    for (name, engine) in [
        ("forceatlas2", Engine::ForceAtlas2),
        ("linlog", Engine::LinLog),
    ] {
        let alg = schema_gen::algorithm(name).expect("registered");
        assert_eq!(alg.family, "force");
        assert_eq!(alg.provider, "layout-force");
        assert!(!alg.open, "force engines declare their closed option set");
        assert_eq!(Engine::parse(name).map(|e| e.name()), Some(name));
        assert!(gvc::layout_plugin_list().split(' ').all(|n| n != name));

        let mut first = parse_dot(source).expect("parse");
        gvc::layout(&mut first, engine).expect("layout");
        let mut second = parse_dot(source).expect("parse");
        gvc::layout(&mut second, engine).expect("layout");
        assert_eq!(
            first.layout.pos, second.layout.pos,
            "{name}: layout must be deterministic"
        );
        let n = first.layout.pos.len();
        assert!(n >= 5);
        for (i, p) in first.layout.pos.iter().enumerate() {
            let (x, y) = p.expect("placed node");
            assert!(
                x.is_finite() && y.is_finite(),
                "{name}: node {i} has non-finite position ({x}, {y})"
            );
        }
        // Gravity keeps the layout centered around the origin rather than
        // drifting to infinity.
        let (mut min, mut max) = (f64::INFINITY, f64::NEG_INFINITY);
        for p in first.layout.pos.iter().flatten() {
            min = min.min(p.0);
            max = max.max(p.0);
        }
        assert!(max - min < 100_000.0, "{name}: layout exploded");
    }
}

#[cfg(feature = "layout-force")]
#[test]
fn force_options_change_the_layout_and_bad_iterations_are_empty() {
    let run = |extra: &str| {
        let mut g = parse_dot(&format!(
            "digraph G {{ {extra} a -> b -> c -> a; c -> d; d -> e; e -> b }}"
        ))
        .expect("parse");
        gvc::layout(&mut g, Engine::ForceAtlas2).expect("layout");
        g.layout.pos
    };
    let base = run("");
    let strong_gravity = run("gravity=5.0;");
    let low_gravity = run("gravity=0.05;");
    assert_ne!(base, strong_gravity, "gravity must affect the result");
    assert_ne!(strong_gravity, low_gravity);
    // iterations=0 leaves the random start positions (still finite).
    let zero = run("iterations=0;");
    assert!(
        zero.iter()
            .flatten()
            .all(|p| p.0.is_finite() && p.1.is_finite())
    );
    // scaling_ratio only applies to ForceAtlas2.
    let scaled = run("scaling_ratio=8.0;");
    assert_ne!(base, scaled);
}

#[cfg(feature = "layout-tree")]
#[test]
fn tree_engine_lays_out_tidy_and_rejects_non_trees() {
    let positions = |source: &str, engine: Engine| {
        let mut g = parse_dot(source).expect("parse");
        gvc::layout(&mut g, engine).expect("layout");
        let mut out: Vec<(String, f64, f64, f64, f64)> = Vec::new();
        for (id, _node) in g.iter_nodes() {
            let p = g.layout.pos[id].expect("placed");
            out.push((
                g.node_name(id).to_string(),
                p.0,
                p.1,
                g.node_attr(id, "width")
                    .and_then(|v| v.parse::<f64>().ok())
                    .unwrap_or(0.75),
                g.node_attr(id, "height")
                    .and_then(|v| v.parse::<f64>().ok())
                    .unwrap_or(0.5),
            ));
        }
        out
    };

    let bin = "digraph T { r -> a; r -> b; a -> c; a -> d; b -> e; b -> f }";
    let pos = positions(bin, Engine::Tree);
    let get = |name: &str| pos.iter().find(|p| p.0 == name).expect("node").clone();
    let (c, d, e, f) = (get("c"), get("d"), get("e"), get("f"));
    let (a, b, r) = (get("a"), get("b"), get("r"));
    // Same depth shares one y; depth increases downward for TB.
    assert_eq!(c.2, d.2);
    assert_eq!(d.2, e.2);
    assert_eq!(e.2, f.2);
    assert!(r.2 > a.2 && a.2 > c.2);
    assert_eq!(a.2, b.2);
    // Positions are in points; leaves are separated by width (0.75in) +
    // default sibling gap (20pt).
    let min_sep = 0.75 * 72.0 + 20.0 - 1e-9;
    assert!(
        d.1 - c.1 >= min_sep,
        "siblings overlap: {} < {min_sep}",
        d.1 - c.1
    );
    assert!(e.1 - d.1 >= min_sep);
    assert!(f.1 - e.1 >= min_sep);
    // Parents are centered over their children's extent.
    assert!(((a.1 - c.1) - (d.1 - a.1)).abs() < 1e-9, "a not centered");
    assert!(((b.1 - e.1) - (f.1 - b.1)).abs() < 1e-9, "b not centered");
    assert!(
        ((r.1 - a.1) - (b.1 - r.1)).abs() < 1e-9,
        "root not centered"
    );

    // Deterministic.
    let again = positions(bin, Engine::Tree);
    assert_eq!(pos, again);

    // Directions: LR puts depth along x.
    let lr = positions(
        "digraph T { direction=LR; r -> a; r -> b; a -> c }",
        Engine::Tree,
    );
    let lr_get = |name: &str| lr.iter().find(|p| p.0 == name).expect("node").clone();
    assert!(lr_get("c").1 > lr_get("a").1 && lr_get("a").1 > lr_get("r").1);
    assert_ne!(
        lr_get("a").2,
        lr_get("b").2,
        "siblings spread along y in LR"
    );

    // Explicit root attribute.
    let rooted = positions("digraph T { root=c; r -> a; a -> c }", Engine::Tree);
    assert!(
        rooted.iter().find(|p| p.0 == "c").unwrap().2
            > rooted.iter().find(|p| p.0 == "r").unwrap().2
    );

    // Non-tree inputs are rejected with an explicit reason.
    fn failure_message(e: gvc::LayoutFailure) -> String {
        match e {
            gvc::LayoutFailure::Aborted { message, .. } => message.to_string(),
            other => format!("{other:?}"),
        }
    }
    let mut cyc = parse_dot("digraph C { a -> b; b -> c; c -> a }").unwrap();
    let msg =
        failure_message(gvc::layout(&mut cyc, Engine::Tree).expect_err("cycle must be rejected"));
    assert!(msg.contains("tree layout requires a tree input"), "{msg}");
    // A disconnected forest is a tree per component: each component is laid
    // out tidy and the components are packed without overlapping.
    let forest = positions("digraph F { a -> b; c -> d }", Engine::Tree);
    let f_get = |name: &str| forest.iter().find(|p| p.0 == name).expect("node").clone();
    assert!(f_get("a").2 > f_get("b").2);
    assert!(f_get("c").2 > f_get("d").2);
    assert!(
        (f_get("c").1 - f_get("a").1).abs() >= min_sep,
        "components must not overlap"
    );
    // A diamond is a DAG but not a tree (a node has two parents).
    let mut diamond = parse_dot("digraph D { a -> b; a -> c; b -> d; c -> d }").unwrap();
    let msg = failure_message(
        gvc::layout(&mut diamond, Engine::Tree).expect_err("diamond is not a tree"),
    );
    assert!(msg.contains("tree layout requires a tree input"), "{msg}");
    let mut bad_dir = parse_dot("digraph D { direction=XX; a -> b }").unwrap();
    let msg = failure_message(gvc::layout(&mut bad_dir, Engine::Tree).expect_err("bad direction"));
    assert!(msg.contains("not one of TB, BT, LR, RL"), "{msg}");
}

#[cfg(feature = "layout-structured")]
fn grid_positions(source: &str) -> Vec<(String, f64, f64)> {
    let mut g = parse_dot(source).expect("parse");
    gvc::layout(&mut g, Engine::Grid).expect("grid layout");
    let mut out = Vec::new();
    for (id, _node) in g.iter_nodes() {
        let p = g.layout.pos[id].expect("placed");
        out.push((g.node_name(id).to_string(), p.0, p.1));
    }
    out
}

#[cfg(feature = "layout-structured")]
#[test]
fn grid_engine_evenly_places_rows_and_columns() {
    let pos = grid_positions("digraph G { \"grid-rows\"=2; \"grid-columns\"=3; a; b; c; d; e; f }");
    let at = |n: &str| pos.iter().find(|p| p.0 == n).expect("node").clone();
    let (a, b, c, d, e, f) = (at("a"), at("b"), at("c"), at("d"), at("e"), at("f"));
    // Row-directed: a b c in the first row, d e f in the second.
    assert_eq!(a.2, b.2);
    assert_eq!(b.2, c.2);
    assert_eq!(d.2, e.2);
    assert_eq!(e.2, f.2);
    assert!(a.2 > d.2, "first row is above the second (y up)");
    assert!(a.1 < b.1 && b.1 < c.1);
    assert_eq!(a.1 + (b.1 - a.1), b.1);
    assert_eq!(d.1 + (e.1 - d.1), e.1);
    // Columns align; spacing is width (54pt) + default gap 40pt.
    assert_eq!(a.1, d.1);
    assert!(
        (b.1 - a.1 - 94.0).abs() < 1e-6,
        "column pitch {}",
        b.1 - a.1
    );
    assert!((a.2 - d.2 - 76.0).abs() < 1e-6, "row pitch {}", a.2 - d.2);

    // More objects than cells grow the grid (2x3 + g,h => 3 rows, 3 columns).
    let grown =
        grid_positions("digraph G { \"grid-rows\"=2; \"grid-columns\"=3; a; b; c; d; e; f; g; h }");
    let ys: std::collections::BTreeSet<i64> = grown
        .iter()
        .map(|p| (p.2 * 1000.0).round() as i64)
        .collect();
    assert_eq!(ys.len(), 3, "8 objects in a 3-column grid need 3 rows");
}

#[cfg(feature = "layout-structured")]
#[test]
fn grid_engine_dynamic_rows_choose_cuts_and_errors_are_reported() {
    // Five objects, two rows: the search splits them into two rows and the
    // shorter row's leftover width becomes extra gap.
    let pos = grid_positions(
        "digraph G { \"grid-rows\"=2; a [width=1.5]; b; c [width=2]; d; e [width=1.25] }",
    );
    let ys: std::collections::BTreeSet<i64> =
        pos.iter().map(|p| (p.2 * 1000.0).round() as i64).collect();
    assert_eq!(ys.len(), 2, "two rows");
    // Within a row neighbouring boxes are separated by at least the base
    // 40pt gap (leftover width is distributed into the gaps).
    let width = |name: &str| match name {
        "a" => 1.5 * 72.0,
        "c" => 2.0 * 72.0,
        "e" => 1.25 * 72.0,
        _ => 0.75 * 72.0,
    };
    for row_y in ys {
        let mut row: Vec<(f64, f64)> = pos
            .iter()
            .filter(|p| (p.2 * 1000.0).round() as i64 == row_y)
            .map(|p| (p.1, width(&p.0)))
            .collect();
        row.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        for w in row.windows(2) {
            let need = (w[0].1 + w[1].1) / 2.0 + 40.0 - 1e-6;
            assert!(w[1].0 - w[0].0 >= need, "row {row_y}: {row:?} need {need}");
        }
    }
    // Column-directed: grid-columns only.
    let cols = grid_positions("digraph G { \"grid-columns\"=3; a; b; c; d; e }");
    let xs: std::collections::BTreeSet<i64> =
        cols.iter().map(|p| (p.1 * 1000.0).round() as i64).collect();
    assert_eq!(xs.len(), 3, "three columns");

    fn failure_message(e: gvc::LayoutFailure) -> String {
        match e {
            gvc::LayoutFailure::Aborted { message, .. } => message.to_string(),
            other => format!("{other:?}"),
        }
    }
    for (source, expected) in [
        (
            "digraph G { \"grid-rows\"=0; a; b }",
            "invalid grid-rows \"0\"",
        ),
        (
            "digraph G { \"grid-rows\"=x; a; b }",
            "invalid grid-rows \"x\"",
        ),
        (
            "digraph G { \"grid-rows\"=101; a }",
            "grid-rows 101 exceeds the maximum of 100",
        ),
        (
            "digraph G { a; b }",
            "grid layout requires grid-rows or grid-columns",
        ),
    ] {
        let mut g = parse_dot(source).unwrap();
        let msg = failure_message(gvc::layout(&mut g, Engine::Grid).expect_err("rejected"));
        assert!(msg.contains(expected), "{msg} !~ {expected}");
    }
    // The gap option changes spacing.
    let tight = grid_positions("digraph G { \"grid-rows\"=1; gap=10; a; b }");
    let wide = grid_positions("digraph G { \"grid-rows\"=1; gap=80; a; b }");
    let sep = |p: Vec<(String, f64, f64)>| {
        let a = p.iter().find(|x| x.0 == "a").unwrap().1;
        let b = p.iter().find(|x| x.0 == "b").unwrap().1;
        (b - a).abs()
    };
    assert_eq!(sep(tight), 54.0 + 10.0);
    assert_eq!(sep(wide), 54.0 + 80.0);
}

#[cfg(feature = "layout-structured")]
#[test]
fn sequence_engine_places_actors_and_stacks_messages() {
    let source = "digraph S { a; b; c; a -> b [label=\"m1\"]; b -> c [label=\"m2\"]; a -> a [label=\"self\"] }";
    let mut g = parse_dot(source).expect("parse");
    gvc::layout(&mut g, Engine::Sequence).expect("layout");
    let at = |name: &str| {
        let id = (0..g.iter_nodes().count())
            .find(|&id| g.node_name(id) == name)
            .expect("node");
        g.layout.pos[id].expect("placed")
    };
    let (a, b, c) = (at("a"), at("b"), at("c"));
    // Actors share one row, input order left to right, at least 150pt apart.
    assert_eq!(a.1, b.1);
    assert_eq!(b.1, c.1);
    assert!(a.0 < b.0 && b.0 < c.0);
    assert!(b.0 - a.0 >= 150.0 - 1e-6);
    assert!(c.0 - b.0 >= 150.0 - 1e-6);
    // Message splines are supplied: first edge a->b is a horizontal segment
    // below the actors, second b->c below it, label placed at its midpoint.
    let splines = &g.layout.splines;
    let ends = |ei: usize| {
        let s = splines[ei].as_ref().expect("supplied spline");
        let list = &s.list[0].list;
        assert!(list.len() % 3 == 1, "cubic spline point count");
        let first = list[0];
        let mut last = first;
        for (i, p) in list.iter().enumerate() {
            if i % 3 == 0 && i > 0 {
                last = *p;
            }
        }
        (first, last, list.clone())
    };
    let (_, _, e0) = ends(0);
    let (f1, l1, _) = ends(1);
    assert!(e0[0].1 < a.1, "first message below actors");
    assert_eq!(e0[0].1, e0[e0.len() - 1].1, "a->b is horizontal");
    assert!(
        f1.1 < e0[0].1 && l1.1 == f1.1,
        "second message below the first"
    );
    assert!(f1.0 < l1.0, "b->c runs left to right");
    // The self message is a loop to the right of actor a.
    let (fs, ls, full) = ends(2);
    assert_eq!(fs.0, ls.0, "self loop returns to the actor centre");
    assert!(
        full.iter().any(|p| p.0 >= fs.0 + 80.0 - 1e-6),
        "loop travels right"
    );
    assert!(fs.1 < a.1);
    // Edge labels are set and placed at route midpoints.
    assert!(g.layout.edge_label_set[1]);
    let lp = g.layout.edge_label_pos[1].expect("label pos");
    assert!((lp.1 - f1.1).abs() < 1e-6);
    assert!((lp.0 - (f1.0 + l1.0) / 2.0).abs() < 1e-6);
    // Deterministic.
    let mut g2 = parse_dot(source).expect("parse");
    gvc::layout(&mut g2, Engine::Sequence).expect("layout");
    assert_eq!(g.layout.pos, g2.layout.pos);
}

#[cfg(feature = "layout-layered")]
#[test]
fn layered_engine_maps_direction_and_spacing() {
    let run = |source: &str| {
        let mut g = parse_dot(source).expect("parse");
        gvc::layout(&mut g, Engine::Layered).expect("layered layout");
        let mut out = Vec::new();
        for (id, _node) in g.iter_nodes() {
            let p = g.layout.pos[id].expect("placed");
            out.push((g.node_name(id).to_string(), p.0, p.1));
        }
        out
    };
    let at = |p: &[(String, f64, f64)], n: &str| p.iter().find(|x| x.0 == n).expect("node").clone();
    // Default TB diamond: a above b/c above d.
    let tb = run("digraph L { a -> b; a -> c; b -> d; c -> d }");
    assert!(at(&tb, "a").2 > at(&tb, "b").2);
    assert_eq!(at(&tb, "b").2, at(&tb, "c").2);
    assert_ne!(at(&tb, "b").1, at(&tb, "c").1);
    // Direction LR puts depth along x.
    let lr = run("digraph L { direction=LR; a -> b; a -> c; b -> d; c -> d }");
    assert!(at(&lr, "a").1 < at(&lr, "b").1);
    assert!(at(&lr, "b").1 < at(&lr, "d").1);
    // Spacing options change the layout.
    let wide = run(
        "digraph L { spacing_node_node=160; spacing_layer_layer=120; a -> b; a -> c; b -> d; c -> d }",
    );
    assert_ne!(tb, wide, "spacing options must affect the layered layout");
    let span = |p: &[(String, f64, f64)]| at(p, "a").2 - at(p, "d").2;
    assert!(
        span(&wide) > span(&tb),
        "larger layer spacing increases the rank span"
    );
    // The registry only exposes the options milestone 1 implements.
    let alg = schema_gen::algorithm("layered").expect("registered");
    let names: Vec<&str> = alg.options.iter().map(|o| o.name).collect();
    assert_eq!(
        names,
        [
            "profile",
            "direction",
            "spacing_node_node",
            "spacing_layer_layer",
            "spacing_edge_node",
            "port_constraints",
            "edge_routing"
        ]
    );
    assert_eq!(alg.provider, "layout-layered");
    // Invalid direction is rejected.
    let mut bad = parse_dot("digraph L { direction=XX; a -> b }").unwrap();
    let msg = match gvc::layout(&mut bad, Engine::Layered).expect_err("bad direction") {
        gvc::LayoutFailure::Aborted { message, .. } => message.to_string(),
        other => format!("{other:?}"),
    };
    assert!(msg.contains("not one of TB, BT, LR, RL"), "{msg}");
}

#[cfg(feature = "layout-layered")]
fn layered_run(source: &str, engine: Engine) -> graphviz::cgraph::model::Graph {
    let mut g = parse_dot(source).expect("parse");
    gvc::layout(&mut g, engine).expect("layout");
    g
}

#[cfg(feature = "layout-layered")]
fn layered_failure(source: &str) -> String {
    let mut g = parse_dot(source).expect("parse");
    match gvc::layout(&mut g, Engine::Layered).expect_err("rejected") {
        gvc::LayoutFailure::Aborted { message, .. } => message.to_string(),
        other => format!("{other:?}"),
    }
}

/// First point of the first bezier of edge ei.
#[cfg(feature = "layout-layered")]
fn spline_start(g: &graphviz::cgraph::model::Graph, ei: usize) -> (f64, f64) {
    g.layout.splines[ei].as_ref().expect("spline").list[0].list[0]
}

#[cfg(feature = "layout-layered")]
#[test]
fn layered_port_constraints_fixed_side_and_fixed_order() {
    // fixed_side: compass sides and declared ports.
    let g = layered_run(
        "digraph L { port_constraints=fixed_side; a -> b [tailport=ne, headport=sw] }",
        Engine::Layered,
    );
    assert!(g.layout.splines[0].is_some());
    let g2 = layered_run(
        r#"digraph L { port_constraints=fixed_side; a [ports="p0:s"]; b [ports="p1:n"]; a -> b [tailport=p0, headport=p1] }"#,
        Engine::Layered,
    );
    assert_ne!(spline_start(&g, 0), (0.0, 0.0));
    let bb_a = g2.layout.node_geom[0].unwrap().bb;
    let s0 = spline_start(&g2, 0);
    assert!(
        (s0.1 - bb_a.0.1).abs() < 1e-6,
        "port on south side: {s0:?} {bb_a:?}"
    );
    let missing = layered_failure("digraph L { port_constraints=fixed_side; a -> b }");
    assert!(missing.contains("needs a tailport"), "{missing}");
    let bogus = layered_failure(
        "digraph L { port_constraints=fixed_side; a -> b [tailport=n, headport=sideways] }",
    );
    assert!(bogus.contains("undeclared port 'sideways'"), "{bogus}");
    let mode = layered_failure("digraph L { port_constraints=fixed_foo; a -> b }");
    assert!(
        mode.contains("not one of free, fixed_side, fixed_order, fixed_pos"),
        "{mode}"
    );

    // fixed_order: declared ports on one side are spaced in declaration order
    // regardless of which edge asks for them first.
    let ord1 = layered_run(
        r#"digraph L { port_constraints=fixed_order; edge_routing=spline; a [ports="p0:s p1:s"]; b; c; a -> b [tailport=p0]; a -> c [tailport=p1] }"#,
        Engine::Layered,
    );
    let ord2 = layered_run(
        r#"digraph L { port_constraints=fixed_order; edge_routing=spline; a [ports="p0:s p1:s"]; b; c; a -> b [tailport=p1]; a -> c [tailport=p0] }"#,
        Engine::Layered,
    );
    let bb = ord1.layout.node_geom[0].unwrap().bb;
    let (x_p0, x_p1) = (spline_start(&ord1, 0).0, spline_start(&ord1, 1).0);
    assert!(x_p0 < x_p1, "declaration order p0 before p1: {x_p0} {x_p1}");
    assert!((x_p1 - x_p0 - (bb.1.0 - bb.0.0) / 3.0).abs() < 1e-6);
    for a in [&ord1, &ord2] {
        for ei in 0..2 {
            assert!((spline_start(a, ei).1 - bb.0.1).abs() < 1e-6);
        }
    }
    // p0 stays left of p1 even when edge 0 names p1.
    let x_p1_swapped = spline_start(&ord2, 0).0;
    let x_p0_swapped = spline_start(&ord2, 1).0;
    assert!((x_p0_swapped - x_p0).abs() < 1e-6 && (x_p1_swapped - x_p1).abs() < 1e-6);
    let undeclared = layered_failure(
        r#"digraph L { port_constraints=fixed_order; a [ports="p0:s"]; a -> b [tailport=p0, headport=n] }"#,
    );
    assert!(
        undeclared.contains("must name a declared port"),
        "{undeclared}"
    );
    let no_side = layered_failure(
        r#"digraph L { port_constraints=fixed_order; a [ports="p0"]; a -> b [tailport=p0] }"#,
    );
    assert!(no_side.contains("needs a side"), "{no_side}");
}

#[cfg(feature = "layout-layered")]
#[test]
fn layered_fixed_pos_and_orthogonal_routing() {
    let g = layered_run(
        r#"digraph L { port_constraints=fixed_pos; edge_routing=spline; a [ports="p0:s:0.25,0.0 p1:s:0.75,0.0"]; b [ports="q0:n:0.5,1.0"]; a -> b [tailport=p0, headport=q0]; a -> b [tailport=p1, headport=q0] }"#,
        Engine::Layered,
    );
    let bb = g.layout.node_geom[0].unwrap().bb;
    let w = bb.1.0 - bb.0.0;
    let (s0, s1) = (spline_start(&g, 0), spline_start(&g, 1));
    assert!((s0.0 - (bb.0.0 + 0.25 * w)).abs() < 1e-6, "{s0:?} {bb:?}");
    assert!((s1.0 - (bb.0.0 + 0.75 * w)).abs() < 1e-6, "{s1:?}");
    assert!((s0.1 - bb.0.1).abs() < 1e-6);
    let no_pos = layered_failure(
        r#"digraph L { port_constraints=fixed_pos; a [ports="p0:s"]; a -> b [tailport=p0] }"#,
    );
    assert!(no_pos.contains("needs a fixed x,y position"), "{no_pos}");
    let bad_pos = layered_failure(
        r#"digraph L { port_constraints=fixed_pos; a [ports="p0:s:1.5,0.0"]; a -> b [tailport=p0] }"#,
    );
    assert!(bad_pos.contains("invalid position"), "{bad_pos}");

    // Orthogonal routing is the default: every segment of the produced
    // cubic polyline is axis-aligned.
    let ortho = layered_run(
        "digraph L { a -> b; a -> c; b -> d; c -> d; a -> d }",
        Engine::Layered,
    );
    assert!(ortho.layout.splines.len() >= 5);
    for (ei, spl) in ortho.layout.splines.iter().enumerate() {
        let Some(spl) = spl else { continue };
        let list = &spl.list[0].list;
        assert!(list.len() % 3 == 1, "edge {ei}: cubic point count");
        let mut prev = list[0];
        for p in list.iter().skip(3).step_by(3) {
            let axis = (p.0 - prev.0).abs() < 1e-6 || (p.1 - prev.1).abs() < 1e-6;
            assert!(
                axis,
                "edge {ei}: segment {prev:?} -> {p:?} is not orthogonal"
            );
            prev = *p;
        }
    }
    let bad_routing = layered_failure("digraph L { edge_routing=diagonal; a -> b }");
    assert!(
        bad_routing.contains("not one of spline, orthogonal"),
        "{bad_routing}"
    );
}

#[cfg(feature = "layout-layered")]
#[test]
fn layered_orthogonal_routing_avoids_other_nodes() {
    // a at rank 0, b at rank 1, c at rank 2.  The a -> c shortcut would
    // cross b straight through; the BFS router must go around its box.
    let g = layered_run("digraph L { a -> b; b -> c; a -> c }", Engine::Layered);
    let bbox = g.layout.node_geom[1].unwrap().bb;
    let spl = g.layout.splines[2].as_ref().expect("shortcut spline");
    let list = &spl.list[0].list;
    // Polyline vertices are the segment ends of the cubic list.
    let mut verts = vec![list[0]];
    for p in list.iter().skip(3).step_by(3) {
        verts.push(*p);
    }
    assert!(
        verts.len() >= 4,
        "shortcut needs at least one detour bend: {verts:?}"
    );
    let m = 4.0;
    let (x0, y0) = (bbox.0.0 - m, bbox.0.1 - m);
    let (x1, y1) = (bbox.1.0 + m, bbox.1.1 + m);
    for w in verts.windows(2) {
        let (p, q) = (w[0], w[1]);
        // Skip the two endpoint stubs leaving a / entering c.
        let near_b = p.1.min(q.1) <= y1 && p.1.max(q.1) >= y0;
        if !near_b {
            continue;
        }
        let horizontal = (p.1 - q.1).abs() < 1e-6;
        let vertical = (p.0 - q.0).abs() < 1e-6;
        assert!(
            horizontal || vertical,
            "segment {p:?}->{q:?} not axis aligned"
        );
        let hits = if horizontal {
            p.1 > y0 && p.1 < y1 && p.0.max(q.0) > x0 && p.0.min(q.0) < x1
        } else {
            p.0 > x0 && p.0 < x1 && p.1.max(q.1) > y0 && p.1.min(q.1) < y1
        };
        assert!(
            !hits,
            "shortcut segment {p:?}->{q:?} crosses node b {bbox:?}"
        );
    }
}

#[cfg(feature = "layout-layered")]
fn ortho_polyline(g: &graphviz::cgraph::model::Graph, ei: usize) -> Vec<(f64, f64)> {
    let spl = g.layout.splines[ei].as_ref().expect("spline");
    let list = &spl.list[0].list;
    let mut verts = vec![list[0]];
    for p in list.iter().skip(3).step_by(3) {
        verts.push(*p);
    }
    verts
}

#[cfg(feature = "layout-layered")]
fn segment_hits_box(
    p: (f64, f64),
    q: (f64, f64),
    bb: ((f64, f64), (f64, f64)),
    margin: f64,
) -> bool {
    let (x0, y0) = (bb.0.0 - margin, bb.0.1 - margin);
    let (x1, y1) = (bb.1.0 + margin, bb.1.1 + margin);
    let horizontal = (p.1 - q.1).abs() < 1e-6;
    let vertical = (p.0 - q.0).abs() < 1e-6;
    if horizontal {
        p.1 > y0 && p.1 < y1 && p.0.max(q.0) > x0 && p.0.min(q.0) < x1
    } else if vertical {
        p.0 > x0 && p.0 < x1 && p.1.max(q.1) > y0 && p.1.min(q.1) < y1
    } else {
        false
    }
}

#[cfg(feature = "layout-layered")]
#[test]
fn layered_bfs_routing_detours_around_several_obstacles() {
    // a -> b -> c -> d -> e chain with an a -> e shortcut: the shortcut
    // must pass all three intermediate boxes and stay axis-aligned.
    let g = layered_run(
        "digraph L { a -> b; b -> c; c -> d; d -> e; a -> e }",
        Engine::Layered,
    );
    let verts = ortho_polyline(&g, 4);
    for w in verts.windows(2) {
        let (p, q) = (w[0], w[1]);
        assert!(
            (p.0 - q.0).abs() < 1e-6 || (p.1 - q.1).abs() < 1e-6,
            "segment {p:?} -> {q:?} is not orthogonal"
        );
    }
    let mut bends = 0usize;
    for w in verts.windows(2) {
        let h = (w[0].1 - w[1].1).abs() < 1e-6;
        if w.len() == 2 {
            let _ = h;
        }
    }
    for w in verts.windows(3) {
        let same_dir =
            |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6;
        let d1 = ((w[1].0 - w[0].0).signum(), (w[1].1 - w[0].1).signum());
        let d2 = ((w[2].0 - w[1].0).signum(), (w[2].1 - w[1].1).signum());
        if !same_dir(d1, d2) {
            bends += 1;
        }
    }
    assert!(
        bends >= 2,
        "shortcut must bend around middle nodes: {verts:?}"
    );
    for node in 1..=3 {
        let bb = g.layout.node_geom[node].unwrap().bb;
        for w in verts.windows(2) {
            assert!(
                !segment_hits_box(w[0], w[1], bb, 4.0),
                "shortcut segment {:?} -> {:?} hits node {node} {bb:?}",
                w[0],
                w[1]
            );
        }
    }
    // Deterministic: same layout on a fresh parse gives identical splines.
    let g2 = layered_run(
        "digraph L { a -> b; b -> c; c -> d; d -> e; a -> e }",
        Engine::Layered,
    );
    assert_eq!(g.layout.splines, g2.layout.splines);
}

#[cfg(feature = "layout-layered")]
#[test]
fn layered_bfs_routing_detours_past_side_obstacle_and_self_loops() {
    // Diamond with a diagonal shortcut a -> d: b and c sit side by side on
    // the middle layer; the shortcut goes between or around them, never
    // through either box.
    let src = "digraph L { a -> b; a -> c; b -> d; c -> d; a -> d; d -> d }";
    let g = layered_run(src, Engine::Layered);
    let verts = ortho_polyline(&g, 4);
    for w in verts.windows(2) {
        assert!(
            (w[0].0 - w[1].0).abs() < 1e-6 || (w[0].1 - w[1].1).abs() < 1e-6,
            "shortcut segment {:?} -> {:?} not orthogonal",
            w[0],
            w[1]
        );
        for node in 1..=2 {
            let bb = g.layout.node_geom[node].unwrap().bb;
            assert!(
                !segment_hits_box(w[0], w[1], bb, 4.0),
                "shortcut segment {:?} -> {:?} hits node {node}",
                w[0],
                w[1]
            );
        }
    }
    // Orthogonal self loop on d: axis aligned, closed back onto d, and
    // outside the other node boxes.
    let dbox = g.layout.node_geom[3].unwrap().bb;
    let loop_verts = ortho_polyline(&g, 5);
    assert!(
        loop_verts.len() >= 4,
        "self loop needs a rectangle path: {loop_verts:?}"
    );
    assert!(
        (loop_verts[0].0 - loop_verts[loop_verts.len() - 1].0).abs() < 1e-6
            && (loop_verts[0].1 - loop_verts[loop_verts.len() - 1].1).abs() < 1e-6,
        "self loop must start and end at the same anchor: {loop_verts:?}"
    );
    for w in loop_verts.windows(2) {
        assert!(
            (w[0].0 - w[1].0).abs() < 1e-6 || (w[0].1 - w[1].1).abs() < 1e-6,
            "self loop segment {:?} -> {:?} not orthogonal",
            w[0],
            w[1]
        );
        for node in 0..=2 {
            let bb = g.layout.node_geom[node].unwrap().bb;
            assert!(
                !segment_hits_box(w[0], w[1], bb, 4.0),
                "self loop segment {:?} -> {:?} hits node {node}",
                w[0],
                w[1]
            );
        }
    }
    let _ = dbox;
}

#[cfg(feature = "layout-layered")]
#[test]
fn layered_self_loop_detours_around_adjacent_node() {
    // d and e sit side by side at the bottom rank (nodesep gap 20).  d
    // declares a port on its east side pointing at e and a self loop on it:
    // the naive 30-point rectangle would reach into e's box, so the loop
    // must route around it (BFS to a second stub point along d's side).
    let g = layered_run(
        r#"digraph L { a -> b; a -> c; b -> d; c -> e; d [ports="p:e"]; d -> d [tailport=p, headport=p] }"#,
        Engine::Layered,
    );
    let d = g.layout.node_geom[3].unwrap().bb;
    let e = g.layout.node_geom[4].unwrap().bb;
    assert!(
        d.1.0 <= e.0.0 + 1e-6,
        "d should be left of e for this case: d={d:?} e={e:?}"
    );
    let verts = ortho_polyline(&g, 4);
    assert!(
        verts.len() >= 4,
        "self loop must be a closed detour: {verts:?}"
    );
    assert!(
        (verts[0].0 - verts[verts.len() - 1].0).abs() < 1e-6
            && (verts[0].1 - verts[verts.len() - 1].1).abs() < 1e-6,
        "loop must close on d's anchor: {verts:?}"
    );
    for w in verts.windows(2) {
        assert!(
            (w[0].0 - w[1].0).abs() < 1e-6 || (w[0].1 - w[1].1).abs() < 1e-6,
            "self loop segment {:?} -> {:?} not orthogonal",
            w[0],
            w[1]
        );
        assert!(
            !segment_hits_box(w[0], w[1], e, 4.0),
            "self loop segment {:?} -> {:?} hits adjacent node e {e:?}",
            w[0],
            w[1]
        );
        assert!(
            !segment_hits_box(w[0], w[1], d, 0.0),
            "self loop segment {:?} -> {:?} enters d {d:?}",
            w[0],
            w[1]
        );
    }
}

#[cfg(feature = "layout-layered")]
fn loop_is_clean(g: &graphviz::cgraph::model::Graph, ei: usize, others: &[usize], tight: bool) {
    let verts = ortho_polyline(g, ei);
    assert!(verts.len() >= 4, "loop needs a closed detour: {verts:?}");
    assert!(
        (verts[0].0 - verts[verts.len() - 1].0).abs() < 1e-6
            && (verts[0].1 - verts[verts.len() - 1].1).abs() < 1e-6,
        "loop must close on its anchor: {verts:?}"
    );
    for w in verts.windows(2) {
        assert!(
            (w[0].0 - w[1].0).abs() < 1e-6 || (w[0].1 - w[1].1).abs() < 1e-6,
            "loop segment {:?} -> {:?} not orthogonal",
            w[0],
            w[1]
        );
        for &node in others {
            let bb = g.layout.node_geom[node].unwrap().bb;
            let margin = if tight { 0.0 } else { 4.0 };
            assert!(
                !segment_hits_box(w[0], w[1], bb, margin),
                "loop segment {:?} -> {:?} hits node {node} {bb:?}",
                w[0],
                w[1]
            );
        }
    }
}

#[cfg(feature = "layout-layered")]
#[test]
fn layered_self_loops_on_a_middle_layer_avoid_both_neighbours() {
    // Chain a -> m -> c plus same-rank neighbours: m sits on the middle
    // layer with nodes above, below and to both sides.  Every port side must
    // give a closed, orthogonal loop clear of all four neighbours.
    for port in ["n", "e", "s", "w"] {
        let src = format!(
            "digraph L {{ a -> m; a -> n; m -> c; n -> c; m [ports=\"p:{port}\"]; m -> m [tailport=p, headport=p] }}"
        );
        let g = layered_run(&src, Engine::Layered);
        let my = g.layout.pos[1].expect("m placed").1;
        let (ay, cy) = (g.layout.pos[0].expect("a").1, g.layout.pos[3].expect("c").1);
        assert!(
            ay > my && my > cy,
            "m must be on the middle layer (port {port})"
        );
        loop_is_clean(&g, 4, &[0, 2, 3], false);
    }
}

#[cfg(feature = "layout-layered")]
#[test]
fn layered_self_loops_reroute_when_rank_gap_is_tight() {
    // With spacing_layer_layer 0 or 10 the loop side faces the adjacent rank
    // node 8 or 10 points away: the stub cannot leave there, so the loop
    // moves to a free side along the node boundary instead of cutting
    // through a or c (the old fallback rectangle did).
    for spacing in [0, 10] {
        for port in ["n", "s"] {
            let src = format!(
                "digraph L {{ spacing_layer_layer={spacing}; a -> m; m -> c; m [ports=\"p:{port}\"]; m -> m [tailport=p, headport=p] }}"
            );
            let g = layered_run(&src, Engine::Layered);
            let my = g.layout.pos[1].expect("m placed").1;
            assert!(g.layout.pos[0].expect("a").1 > my);
            assert!(g.layout.pos[2].expect("c").1 < my);
            loop_is_clean(&g, 2, &[0, 2], true);
        }
    }
}
