//! Layout algorithms beyond the Graphviz 16.1.3 reference set: the IR
//! algorithm registry (`drawing_ir::schema_gen::ALGORITHMS`) and the compiled
//! engines must agree.
use drawing_ir::schema_gen;
#[cfg(feature = "layout-force")]
use graphviz::cgraph::parser::parse_dot;
#[cfg(feature = "layout-force")]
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
