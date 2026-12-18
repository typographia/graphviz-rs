//! Layout compatibility profile (`profile=graphviz|d2`) behavior tests.
use drawing_ir::schema_gen;
use graphviz::cgraph::model::Graph;
use graphviz::cgraph::parser::parse_dot;
use graphviz::gvc::{self, Engine, LayoutFailure};

fn layout(source: &str, engine: Engine) -> Graph {
    let mut g = parse_dot(source).expect("parse");
    gvc::layout(&mut g, engine).expect("layout");
    g
}

fn failure_message(source: &str, engine: Engine) -> String {
    let mut g = parse_dot(source).expect("parse");
    match gvc::layout(&mut g, engine).expect_err("layout must be rejected") {
        LayoutFailure::Aborted { message, .. } => message.to_string(),
        other => format!("{other:?}"),
    }
}

fn svg(g: &Graph) -> String {
    let mut out = Vec::new();
    graphviz::render::svg::render_svg(g, &mut out, false).expect("render svg");
    String::from_utf8(out).expect("utf8 svg")
}

fn assert_same_layout(a: &Graph, b: &Graph, context: &str) {
    assert_eq!(a.layout.pos, b.layout.pos, "{context}: positions");
    assert_eq!(a.layout.bb, b.layout.bb, "{context}: bounding box");
}

const DIAMOND: &str = "digraph G { a -> b; a -> c; b -> d; c -> d }";

#[test]
fn profile_option_is_registered_for_every_algorithm() {
    let graphviz_native = [
        "circo",
        "dot",
        "fdp",
        "neato",
        "nop1",
        "nop2",
        "osage",
        "patchwork",
        "sfdp",
        "twopi",
    ];
    for alg in schema_gen::ALGORITHMS {
        let opt = alg
            .options
            .iter()
            .find(|o| o.name == "profile")
            .unwrap_or_else(|| panic!("{}: missing profile option", alg.name));
        assert_eq!(opt.kind, "str", "{}: profile kind", alg.name);
        let expected = if graphviz_native.contains(&alg.name) {
            "graphviz"
        } else {
            "d2"
        };
        assert_eq!(opt.default, expected, "{}: profile default", alg.name);
    }
}

#[test]
fn invalid_profile_value_is_rejected() {
    let msg = failure_message("digraph G { profile=bogus; a -> b }", Engine::Dot);
    assert!(msg.contains("profile"), "{msg}");
    assert!(msg.contains("bogus"), "{msg}");
    assert!(msg.contains("graphviz") && msg.contains("d2"), "{msg}");
}

#[test]
fn engines_without_counterpart_reject_unsupported_profile() {
    for (engine, name) in [
        (Engine::Sfdp, "sfdp"),
        (Engine::Circo, "circo"),
        (Engine::Patchwork, "patchwork"),
        (Engine::Nop1, "nop1"),
        (Engine::Nop2, "nop2"),
    ] {
        let msg = failure_message("digraph G { profile=d2; a -> b }", engine);
        assert!(msg.contains("not supported"), "{name}: {msg}");
        assert!(msg.contains(name), "{name}: {msg}");
    }
}

#[cfg(all(not(feature = "layout-tala"), not(feature = "layout-layered")))]
#[test]
fn dot_d2_profile_reports_missing_feature() {
    let msg = failure_message("digraph G { profile=d2; a -> b }", Engine::Dot);
    assert!(
        msg.contains("layout-tala") || msg.contains("layout-layered"),
        "{msg}"
    );
    assert!(msg.contains("not compiled"), "{msg}");
}

#[cfg(not(feature = "layout-elk-graph"))]
#[test]
fn neato_d2_profile_reports_missing_feature() {
    let msg = failure_message("digraph G { profile=d2; a -> b }", Engine::Neato);
    assert!(msg.contains("layout-elk-graph"), "{msg}");
    assert!(msg.contains("not compiled"), "{msg}");
}

#[cfg(feature = "layout-dot")]
#[test]
fn dot_default_profile_matches_explicit_graphviz() {
    let base = layout(DIAMOND, Engine::Dot);
    let explicit = layout(
        "digraph G { profile=graphviz; a -> b; a -> c; b -> d; c -> d }",
        Engine::Dot,
    );
    assert_same_layout(&base, &explicit, "dot default vs graphviz");
    let svg_text = svg(&base);
    assert!(svg_text.contains("<svg"), "dot render");
    assert!(svg_text.contains('a'), "dot labels");
}

#[cfg(all(
    feature = "layout-dot",
    any(feature = "layout-tala", feature = "layout-layered")
))]
#[test]
fn dot_profile_d2_matches_d2_layered_mapping() {
    let base = layout(DIAMOND, Engine::Dot);
    let d2_src = "digraph G { profile=d2; a -> b; a -> c; b -> d; c -> d }";
    let d2 = layout(d2_src, Engine::Dot);
    assert_ne!(
        d2.layout.pos, base.layout.pos,
        "dot profile=d2 must change geometry"
    );
    let again = layout(d2_src, Engine::Dot);
    assert_eq!(
        d2.layout.pos, again.layout.pos,
        "profile=d2 must be deterministic"
    );

    #[cfg(feature = "layout-tala")]
    let target = {
        let expected = layout(DIAMOND, Engine::Tala);
        assert_same_layout(&d2, &expected, "dot profile=d2 vs tala");
        "tala"
    };
    #[cfg(all(feature = "layout-layered", not(feature = "layout-tala")))]
    let target = {
        let expected = layout(DIAMOND, Engine::Layered);
        assert_same_layout(&d2, &expected, "dot profile=d2 vs layered");
        "layered"
    };
    assert!(!target.is_empty(), "d2 layered target");
    let svg_text = svg(&d2);
    assert!(
        svg_text.contains("<svg") && svg_text.contains('a'),
        "d2 render"
    );
}

#[cfg(feature = "layout-tala")]
#[test]
fn tala_explicit_d2_preserves_default() {
    let base = layout(DIAMOND, Engine::Tala);
    let explicit = layout(
        "digraph G { profile=d2; a -> b; a -> c; b -> d; c -> d }",
        Engine::Tala,
    );
    assert_same_layout(&base, &explicit, "tala default vs d2");
}

#[cfg(feature = "layout-layered")]
#[test]
fn layered_explicit_d2_preserves_default() {
    let base = layout(DIAMOND, Engine::Layered);
    let explicit = layout(
        "digraph G { profile=d2; a -> b; a -> c; b -> d; c -> d }",
        Engine::Layered,
    );
    assert_same_layout(&base, &explicit, "layered default vs d2");
}

#[cfg(any(
    feature = "layout-layered",
    feature = "layout-elk-layered",
    feature = "layout-dagre",
    feature = "layout-tala"
))]
#[test]
#[allow(
    clippy::vec_init_then_push,
    reason = "compiled engines are assembled under cfg feature flags"
)]
fn layered_family_profile_graphviz_matches_dot() {
    let mut cases: Vec<(Engine, &str)> = Vec::new();
    #[cfg(feature = "layout-layered")]
    cases.push((Engine::Layered, "layered"));
    #[cfg(feature = "layout-elk-layered")]
    cases.push((Engine::ElkLayered, "elk-layered"));
    #[cfg(feature = "layout-dagre")]
    cases.push((Engine::Dagre, "dagre"));
    #[cfg(feature = "layout-tala")]
    cases.push((Engine::Tala, "tala"));

    let dot = layout(DIAMOND, Engine::Dot);
    let gv_src = "digraph G { profile=graphviz; a -> b; a -> c; b -> d; c -> d }";
    for (engine, name) in cases {
        let default = layout(DIAMOND, engine);
        assert_ne!(
            default.layout.pos, dot.layout.pos,
            "{name}: default d2 profile should differ from dot"
        );
        let graphviz = layout(gv_src, engine);
        assert_same_layout(&graphviz, &dot, name);
    }
}

#[cfg(all(feature = "layout-fdp", feature = "layout-elk-graph"))]
#[test]
fn force_profile_switching_changes_and_aligns() {
    const FORCE: &str = "digraph G { a -> b; b -> c; c -> a; a -> d; d -> e; e -> c }";
    let fdp = layout(FORCE, Engine::Fdp);
    let fdp_d2 = layout(
        "digraph G { profile=d2; a -> b; b -> c; c -> a; a -> d; d -> e; e -> c }",
        Engine::Fdp,
    );
    let elk_force = layout(FORCE, Engine::ElkForce);
    assert_ne!(
        fdp_d2.layout.pos, fdp.layout.pos,
        "fdp profile=d2 must change geometry"
    );
    assert_same_layout(&fdp_d2, &elk_force, "fdp profile=d2 vs elk-force");

    let elk_force_gv = layout(
        "digraph G { profile=graphviz; a -> b; b -> c; c -> a; a -> d; d -> e; e -> c }",
        Engine::ElkForce,
    );
    assert_same_layout(&elk_force_gv, &fdp, "elk-force profile=graphviz vs fdp");
    assert_ne!(
        elk_force_gv.layout.pos, elk_force.layout.pos,
        "elk-force profile=graphviz must change geometry"
    );
}

#[cfg(all(feature = "layout-force", feature = "layout-fdp"))]
#[test]
fn extra_force_engines_profile_graphviz_matches_fdp() {
    const FORCE: &str = "digraph G { a -> b; b -> c; c -> a; a -> d; d -> e; e -> c }";
    let fdp = layout(FORCE, Engine::Fdp);
    for engine in [Engine::ForceAtlas2, Engine::LinLog] {
        let gv = layout(
            "digraph G { profile=graphviz; a -> b; b -> c; c -> a; a -> d; d -> e; e -> c }",
            engine,
        );
        assert_same_layout(&gv, &fdp, "force extra profile=graphviz vs fdp");
        let d2 = layout(FORCE, engine);
        assert_ne!(gv.layout.pos, d2.layout.pos, "profile=graphviz must change");
    }
}

#[cfg(all(feature = "layout-neato", feature = "layout-elk-graph"))]
#[test]
fn stress_profile_switching_changes_and_aligns() {
    const STRESS: &str = "digraph G { a -> b; b -> c; c -> a; a -> d; d -> e; e -> c }";
    let neato = layout(STRESS, Engine::Neato);
    let neato_d2 = layout(
        "digraph G { profile=d2; a -> b; b -> c; c -> a; a -> d; d -> e; e -> c }",
        Engine::Neato,
    );
    let elk_stress = layout(STRESS, Engine::ElkStress);
    assert_ne!(
        neato_d2.layout.pos, neato.layout.pos,
        "neato profile=d2 must change geometry"
    );
    assert_same_layout(&neato_d2, &elk_stress, "neato profile=d2 vs elk-stress");

    let elk_stress_gv = layout(
        "digraph G { profile=graphviz; a -> b; b -> c; c -> a; a -> d; d -> e; e -> c }",
        Engine::ElkStress,
    );
    assert_same_layout(
        &elk_stress_gv,
        &neato,
        "elk-stress profile=graphviz vs neato",
    );
    assert_ne!(
        elk_stress_gv.layout.pos, elk_stress.layout.pos,
        "elk-stress profile=graphviz must change geometry"
    );
}

#[cfg(all(feature = "layout-twopi", feature = "layout-elk-graph"))]
#[test]
fn radial_profile_switching_changes_and_aligns() {
    const RADIAL: &str = "digraph R { a -> b; a -> c; b -> d; b -> e; c -> f; c -> g; d -> h }";
    let twopi = layout(RADIAL, Engine::Twopi);
    let twopi_d2 = layout(
        "digraph R { profile=d2; a -> b; a -> c; b -> d; b -> e; c -> f; c -> g; d -> h }",
        Engine::Twopi,
    );
    let elk_radial = layout(RADIAL, Engine::ElkRadial);
    assert_ne!(
        twopi_d2.layout.pos, twopi.layout.pos,
        "twopi profile=d2 must change geometry"
    );
    assert_same_layout(&twopi_d2, &elk_radial, "twopi profile=d2 vs elk-radial");

    let elk_radial_gv = layout(
        "digraph R { profile=graphviz; a -> b; a -> c; b -> d; b -> e; c -> f; c -> g; d -> h }",
        Engine::ElkRadial,
    );
    assert_same_layout(
        &elk_radial_gv,
        &twopi,
        "elk-radial profile=graphviz vs twopi",
    );
    assert_ne!(
        elk_radial_gv.layout.pos, elk_radial.layout.pos,
        "elk-radial profile=graphviz must change geometry"
    );
}

#[cfg(all(
    feature = "layout-tree",
    feature = "layout-elk-graph",
    feature = "layout-dot"
))]
#[test]
fn mrtree_and_tree_profile_switching_changes_and_aligns() {
    const FOREST: &str = "digraph F { r1 -> a; r1 -> b; r2 -> c }";
    let tree = layout(FOREST, Engine::Tree);
    let mrtree = layout(FOREST, Engine::ElkMrTree);
    assert_ne!(
        mrtree.layout.pos, tree.layout.pos,
        "mrtree and tree differ on a forest"
    );
    let mrtree_gv = layout(
        "digraph F { profile=graphviz; r1 -> a; r1 -> b; r2 -> c }",
        Engine::ElkMrTree,
    );
    assert_same_layout(&mrtree_gv, &tree, "elk-mrtree profile=graphviz vs tree");

    let dot = layout(FOREST, Engine::Dot);
    let tree_gv = layout(
        "digraph F { profile=graphviz; r1 -> a; r1 -> b; r2 -> c }",
        Engine::Tree,
    );
    assert_same_layout(&tree_gv, &dot, "tree profile=graphviz vs dot");
    assert_ne!(
        tree_gv.layout.pos, tree.layout.pos,
        "tree profile=graphviz must change geometry"
    );
}

#[cfg(all(feature = "layout-osage", feature = "layout-elk-pack"))]
#[test]
fn packing_profile_switching_changes_and_aligns() {
    let osage = layout(DIAMOND, Engine::Osage);
    let osage_d2 = layout(
        "digraph G { profile=d2; a -> b; a -> c; b -> d; c -> d }",
        Engine::Osage,
    );
    let elk_box = layout(DIAMOND, Engine::ElkBox);
    assert_ne!(
        osage_d2.layout.pos, osage.layout.pos,
        "osage profile=d2 must change geometry"
    );
    assert_same_layout(&osage_d2, &elk_box, "osage profile=d2 vs elk-box");

    let elk_box_gv = layout(
        "digraph G { profile=graphviz; a -> b; a -> c; b -> d; c -> d }",
        Engine::ElkBox,
    );
    assert_same_layout(&elk_box_gv, &osage, "elk-box profile=graphviz vs osage");
    assert_ne!(
        elk_box_gv.layout.pos, elk_box.layout.pos,
        "elk-box profile=graphviz must change geometry"
    );
}

#[cfg(any(
    feature = "layout-structured",
    feature = "layout-sequence2",
    feature = "layout-near",
    feature = "layout-d2-ports"
))]
#[test]
#[allow(
    clippy::vec_init_then_push,
    reason = "compiled engines are assembled under cfg feature flags"
)]
fn d2_only_engines_reject_graphviz_profile() {
    let mut engines: Vec<(Engine, &str)> = Vec::new();
    #[cfg(feature = "layout-structured")]
    {
        engines.push((Engine::Grid, "grid"));
        engines.push((Engine::Sequence, "sequence"));
    }
    #[cfg(feature = "layout-sequence2")]
    engines.push((Engine::Sequence2, "sequence2"));
    #[cfg(feature = "layout-near")]
    engines.push((Engine::Near, "near"));
    #[cfg(feature = "layout-d2-ports")]
    engines.push((Engine::D2Ports, "d2-ports"));
    for (engine, name) in engines {
        let msg = failure_message("digraph G { profile=graphviz; a -> b }", engine);
        assert!(msg.contains("not supported"), "{name}: {msg}");
        assert!(msg.contains(name), "{name}: {msg}");
    }
}
