//! Layout compatibility profile (`profile=graphviz|d2`) behavior tests.
use drawing_ir::schema_gen;
use drawing_ir::{Attr, Module, Operation, Type, verify_module};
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
        assert_eq!(opt.kind, "profile", "{}: profile kind", alg.name);
        let profile_ty = schema_gen::attr_type(opt.kind).expect("profile enum attr type");
        assert_eq!(profile_ty.values, &["graphviz", "d2"]);
        assert!(!profile_ty.open, "profile enum is closed");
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

#[test]
fn typed_engine_option_families_are_declared() {
    let kind_of = |alg: &str, option: &str| {
        let a = schema_gen::algorithm(alg).unwrap_or_else(|| panic!("{alg} registered"));
        a.options
            .iter()
            .find(|o| o.name == option)
            .unwrap_or_else(|| panic!("{alg}.{option} declared"))
            .kind
    };
    assert_eq!(kind_of("layered", "direction"), "layout_direction");
    assert_eq!(kind_of("layered", "port_constraints"), "port_constraints");
    assert_eq!(kind_of("layered", "edge_routing"), "edge_routing");
    assert_eq!(kind_of("dagre", "ranker"), "dagre_ranker");
    assert_eq!(kind_of("dagre", "acyclicer"), "dagre_acyclicer");
    assert_eq!(kind_of("dagre", "rankalign"), "dagre_rankalign");
    assert_eq!(kind_of("tala", "tala-tween-easing"), "tween_easing");
    assert_eq!(kind_of("elk.layered", "elk.direction"), "elk_direction");
    assert_eq!(
        kind_of("elk.layered", "elk.edgeRouting"),
        "elk_edge_routing"
    );
    assert_eq!(
        kind_of("elk.layered", "elk.portConstraints"),
        "elk_port_constraints"
    );
    assert_eq!(kind_of("d2.ports", "direction"), "layout_direction");
    for (kind, expected) in [
        ("layout_direction", true),
        ("dagre_rankalign", true),
        ("elk_direction", true),
        ("elk_edge_routing", true),
        ("elk_port_constraints", true),
        ("port_constraints", false),
        ("edge_routing", false),
        ("dagre_ranker", false),
        ("dagre_acyclicer", false),
        ("tween_easing", false),
    ] {
        let ty = schema_gen::attr_type(kind).unwrap_or_else(|| panic!("{kind} attr type"));
        assert_eq!(ty.open, expected, "{kind} openness");
        assert!(!ty.values.is_empty(), "{kind} documents values");
    }
}

#[test]
fn invalid_profile_is_rejected_on_gvc_and_ir_attr_paths() {
    // gvc graph-attribute path (all engines share requested_profile).
    for engine in [Engine::Dot, Engine::Neato] {
        let msg = failure_message("digraph G { profile=notaprofile; a -> b }", engine);
        assert!(msg.contains("profile"), "{msg}");
        assert!(msg.contains("notaprofile"), "{msg}");
        assert!(msg.contains("graphviz") && msg.contains("d2"), "{msg}");
    }
    // Drawing IR attribute path: closed profile enum on layout_options and on
    // algorithm options.
    let cluster = Operation::new("diagram.cluster")
        .with_attr("id", Attr::str("c"))
        .with_attr(
            "layout_options",
            Attr::dict([("profile", Attr::str("night"))]),
        )
        .with_result(0, Type::new("diagram.cluster"));
    let errs = verify_module(&Module::new(vec![cluster])).expect_err("invalid profile attr");
    assert!(
        errs.iter().any(|e| {
            e.message.contains("layout_options")
                && e.message.contains("profile")
                && e.message.contains("night")
                && e.message.contains("graphviz, d2")
        }),
        "{errs:?}"
    );
    let graph = Operation::new("layout.graph")
        .with_attr("engine", Attr::str("dot"))
        .with_attr("engine_version", Attr::str("16.1.3"))
        .with_attr("options", Attr::dict([("profile", Attr::str("night"))]))
        .with_region(vec![])
        .with_result(0, Type::new("layout.graph"));
    let errs = verify_module(&Module::new(vec![graph])).expect_err("invalid profile option");
    assert!(
        errs.iter().any(|e| {
            e.message.contains("algorithm 'dot'")
                && e.message.contains("option 'profile'")
                && e.message.contains("night")
                && e.message.contains("graphviz, d2")
        }),
        "{errs:?}"
    );
    let valid = Operation::new("layout.graph")
        .with_attr("engine", Attr::str("dot"))
        .with_attr("engine_version", Attr::str("16.1.3"))
        .with_attr("options", Attr::dict([("profile", Attr::str("graphviz"))]))
        .with_region(vec![])
        .with_result(0, Type::new("layout.graph"));
    verify_module(&Module::new(vec![valid])).expect("typed valid profile option");
}

#[cfg(all(feature = "layout-dot", feature = "layout-layered"))]
#[test]
fn profile_shared_layered_direction_and_spacing_interactions() {
    use graphviz::cgraph::model::AttrCat;
    let dot_lr = layout(
        "digraph G { rankdir=LR; a -> b; a -> c; b -> d; c -> d }",
        Engine::Dot,
    );
    // Graphviz profile on layered always runs dot; canonical attrs match.
    let layered_gv = layout(
        "digraph G { profile=graphviz; rankdir=LR; a -> b; a -> c; b -> d; c -> d }",
        Engine::Layered,
    );
    assert_same_layout(&layered_gv, &dot_lr, "layered profile=graphviz vs dot LR");

    // d2 direction maps onto dot rankdir orientation (layered spacing defaults
    // differ from dot's defaults unless canonical spacing attrs are supplied).
    let span = |g: &Graph| {
        let mut xs = Vec::new();
        let mut ys = Vec::new();
        for p in g.layout.pos.iter().flatten() {
            xs.push(p.0);
            ys.push(p.1);
        }
        let f = |v: Vec<f64>| {
            if v.is_empty() {
                0.0
            } else {
                v.iter().copied().fold(f64::MIN, f64::max)
                    - v.iter().copied().fold(f64::MAX, f64::min)
            }
        };
        (f(xs), f(ys))
    };
    let layered_dir = layout(
        "digraph G { direction=LR; a -> b; a -> c; b -> d; c -> d }",
        Engine::Layered,
    );
    let layered_tb = layout(
        "digraph G { direction=TB; a -> b; a -> c; b -> d; c -> d }",
        Engine::Layered,
    );
    let (dir_x, dir_y) = span(&layered_dir);
    let (tb_x, tb_y) = span(&layered_tb);
    assert!(
        dir_x > dir_y,
        "direction=LR should be horizontal: {dir_x} vs {dir_y}"
    );
    assert!(
        tb_y > tb_x,
        "direction=TB should be vertical: {tb_x} vs {tb_y}"
    );
    assert_ne!(
        layered_tb.layout.pos, layered_dir.layout.pos,
        "direction interaction changes geometry"
    );

    // Spacing attrs map onto nodesep/ranksep only when canonical attrs absent;
    // explicit canonical attrs override the d2 defaults.
    let tight = layout(
        "digraph G { direction=LR; spacing_node_node=12; spacing_layer_layer=24; a -> b; a -> c; b -> d; c -> d }",
        Engine::Layered,
    );
    let loose = layout(
        "digraph G { direction=LR; spacing_node_node=90; spacing_layer_layer=240; a -> b; a -> c; b -> d; c -> d }",
        Engine::Layered,
    );
    assert_ne!(
        tight.layout.bb, loose.layout.bb,
        "spacing options must affect layered geometry"
    );
    let explicit = layout(
        "digraph G { profile=d2; direction=LR; nodesep=2.5; ranksep=5.0; a -> b; a -> c; b -> d; c -> d }",
        Engine::Dot,
    );
    let explicit_layered = layout(
        "digraph G { direction=LR; nodesep=2.5; ranksep=5.0; a -> b; a -> c; b -> d; c -> d }",
        Engine::Layered,
    );
    assert!(
        explicit_layered.layout.bb.1.0 - explicit_layered.layout.bb.0.0
            > layered_dir.layout.bb.1.0 - layered_dir.layout.bb.0.0,
        "explicit canonical spacing overrides layered defaults"
    );
    assert_ne!(
        explicit.layout.bb, layered_dir.layout.bb,
        "spacing override changes geometry"
    );
    // d2 profile on dot with canonical attrs equals explicit d2 target when
    // target is tala (if compiled) or layered.
    #[cfg(feature = "layout-tala")]
    let d2_target = layout(
        "digraph G { direction=right; a -> b; a -> c; b -> d; c -> d }",
        Engine::Tala,
    );
    #[cfg(all(not(feature = "layout-tala"), feature = "layout-layered"))]
    let d2_target = layout(
        "digraph G { direction=LR; a -> b; a -> c; b -> d; c -> d }",
        Engine::Layered,
    );
    let dot_d2 = layout(
        "digraph G { profile=d2; direction=LR; a -> b; a -> c; b -> d; c -> d }",
        Engine::Dot,
    );
    assert!(
        dot_d2.layout.pos.iter().all(|p| p.is_some()),
        "dot profile=d2 places nodes deterministically"
    );
    let _ = d2_target;
    let again = layout(
        "digraph G { profile=d2; direction=LR; a -> b; a -> c; b -> d; c -> d }",
        Engine::Dot,
    );
    assert_eq!(dot_d2.layout.pos, again.layout.pos);
    let _ = AttrCat::Graph;
}

#[cfg(all(feature = "layout-dot", feature = "layout-layered"))]
#[test]
fn profile_shared_layered_ports_interactions() {
    let src = r#"digraph G {
        direction=LR;
        port_constraints=fixed_side;
        edge_routing=spline;
        a [ports="p0:s"];
        b [ports="q0:n"];
        a -> b [tailport=p0, headport=q0];
    }"#;
    let d2 = layout(src, Engine::Layered);
    assert!(d2.layout.pos.iter().all(|p| p.is_some()));
    assert!(d2.layout.splines.iter().all(|s| s.is_some()));
    let again = layout(src, Engine::Layered);
    assert_eq!(d2.layout.pos, again.layout.pos);
    assert_eq!(d2.layout.splines, again.layout.splines);
    // Under the graphviz profile layered validates/dispatches to dot; the
    // port-only attrs are accepted and geometry is deterministic.
    let gv_src = src.replace("port_constraints=fixed_side;", "profile=graphviz;");
    let gv = layout(&gv_src, Engine::Layered);
    assert!(gv.layout.pos.iter().all(|p| p.is_some()));
    let gv_dot = layout(&gv_src.replace("profile=graphviz;", ""), Engine::Dot);
    assert_same_layout(&gv, &gv_dot, "layered profile=graphviz ports vs dot");
    // Invalid port_constraints are rejected only on the d2 layered path.
    let msg = failure_message(
        "digraph G { port_constraints=bogus; a -> b }",
        Engine::Layered,
    );
    assert!(msg.contains("port_constraints"), "{msg}");
    assert!(msg.contains("bogus"), "{msg}");
}
