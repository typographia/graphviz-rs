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
        for (id, node) in g.iter_nodes() {
            let p = g.layout.pos[id].expect("placed");
            out.push((
                node.name.clone(),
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
    for (id, node) in g.iter_nodes() {
        let p = g.layout.pos[id].expect("placed");
        out.push((node.name.clone(), p.0, p.1));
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
            .find(|&id| g.node(id).name == name)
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
        for (id, node) in g.iter_nodes() {
            let p = g.layout.pos[id].expect("placed");
            out.push((node.name.clone(), p.0, p.1));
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
            "direction",
            "spacing_node_node",
            "spacing_layer_layer",
            "spacing_edge_node",
            "port_constraints"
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
#[test]
fn layered_port_constraints_fixed_side_requires_edge_sides() {
    let mut ok =
        parse_dot("digraph L { port_constraints=fixed_side; a -> b [tailport=ne, headport=sw] }")
            .unwrap();
    gvc::layout(&mut ok, Engine::Layered).expect("named sides accepted");
    let mut field = parse_dot(
        r#"digraph L { port_constraints=fixed_side; a -> b [tailport="f0:n", headport="f1:s"] }"#,
    )
    .unwrap();
    gvc::layout(&mut field, Engine::Layered).expect("record field + side accepted");
    let msg = |source: &str| {
        let mut g = parse_dot(source).unwrap();
        match gvc::layout(&mut g, Engine::Layered).expect_err("rejected") {
            gvc::LayoutFailure::Aborted { message, .. } => message.to_string(),
            other => format!("{other:?}"),
        }
    };
    let missing = msg("digraph L { port_constraints=fixed_side; a -> b }");
    assert!(missing.contains("needs a valid tailport"), "{missing}");
    let bogus =
        msg("digraph L { port_constraints=fixed_side; a -> b [tailport=n, headport=sideways] }");
    assert!(bogus.contains("needs a valid headport"), "{bogus}");
    let mode = msg("digraph L { port_constraints=fixed_order; a -> b }");
    assert!(mode.contains("not one of free, fixed_side"), "{mode}");
    // free keeps ports optional.
    let mut free = parse_dot("digraph L { a -> b }").unwrap();
    gvc::layout(&mut free, Engine::Layered).expect("free ports optional");
}
