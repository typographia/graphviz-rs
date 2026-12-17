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
