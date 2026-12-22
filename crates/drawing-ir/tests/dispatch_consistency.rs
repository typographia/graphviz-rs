//! T-025: generated op dispatch stays complete and consistent with consumers.
//!
//! These tests pin the invariants the consumer migration relies on:
//!
//! * every generated [`OpKindId`] resolves to the same name as [`OpKind`] and
//!   the schema lookup table;
//! * the generated interfaces agree with the declared schema;
//! * migrated consumers still handle representative operations; and
//! * unknown op names are handled defensively (no panic, no fabricated kind).

use drawing_ir::schema_gen::{
    self, OpInterfaceId, OpKind, OpKindId, has_interface, op_interfaces, op_kind,
};
use drawing_ir::{
    Attr, LayoutProblem, LayoutResult, LoweringRuleRegistry, Module, Operation, PlacedNode, Point,
    ProblemNode, Type, render_svg_str,
};

fn with_result(mut op: Operation, next: &mut u32) -> Operation {
    let ty = op.name.clone();
    op.results.push((*next, Type::new(ty)));
    *next += 1;
    op
}

fn rect_geom(x: f64, y: f64, w: f64, h: f64) -> Attr {
    Attr::Dict(
        [
            ("shape", Attr::str("rect")),
            ("x", Attr::float(x)),
            ("y", Attr::float(y)),
            ("width", Attr::float(w)),
            ("height", Attr::float(h)),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect(),
    )
}

#[test]
fn every_generated_op_kind_has_a_name() {
    // `Unknown` is the reserved zero id and has no name.
    assert_eq!(OpKindId::Unknown.name(), None);

    for raw in 1..=schema_gen::OPS.len() as u16 {
        let id = OpKindId::from_u16(raw);
        let name = id.name().unwrap_or_else(|| panic!("id {raw} has no name"));

        let kind = op_kind(name).unwrap_or_else(|| panic!("{name} has no OpKind"));
        assert_eq!(kind.name(), name);
        assert_eq!(OpKind::from_name(name), Some(kind));
        assert_eq!(OpKindId::from_name(name), Some(id));
        assert_eq!(id.name(), Some(name));
        assert_eq!(kind.info().name, name);
    }

    // The ordered name table and the enum are the same set.
    assert_eq!(schema_gen::OP_KIND_NAMES.len(), schema_gen::OPS.len() + 1);
    for (index, name) in schema_gen::OP_KIND_NAMES.iter().enumerate().skip(1) {
        let id = OpKindId::from_u16(index as u16);
        assert_eq!(id.name(), Some(*name), "name table index {index}");
    }
}

#[test]
fn generated_lookup_agrees_with_ops_table() {
    for op in schema_gen::OPS {
        let info = schema_gen::lookup(op.name).expect("schema op is indexed");
        assert_eq!(info.name, op.name);

        let kind = op_kind(op.name).expect("schema op has a kind");
        assert_eq!(kind.name(), op.name);
        assert_eq!(kind.interfaces(), op_interfaces(op.name));

        for interface in OpInterfaceId::ALL {
            let kind_flag = kind.has_interface(*interface);
            assert_eq!(kind_flag, has_interface(op.name, *interface));
            assert_eq!(
                kind_flag,
                schema_gen::ops_with_interface(*interface).contains(&op.name),
                "{} {:?}",
                op.name,
                interface
            );
        }
    }

    // Names are sorted so binary search is valid, and lookups miss cleanly.
    assert!(
        schema_gen::OP_KIND_NAMES[1..]
            .windows(2)
            .all(|pair| pair[0] < pair[1])
    );
    assert!(schema_gen::lookup("no.such.op").is_none());
    assert_eq!(op_kind("no.such.op"), None);
    assert!(op_interfaces("no.such.op").is_empty());
}

#[test]
fn svg_consumer_dispatches_generated_draw_kinds() {
    let mut next = 0u32;
    let shape = with_result(
        Operation::new(OpKind::DrawShape.name())
            .with_attr("id", Attr::str("box"))
            .with_attr("geometry", rect_geom(1.0, 2.0, 3.0, 4.0)),
        &mut next,
    );
    let metadata = with_result(
        Operation::new(OpKind::DrawMetadata.name())
            .with_attr("id", Attr::str("meta"))
            .with_attr(
                "metadata",
                Attr::Dict(
                    [("tooltip".to_string(), Attr::str("ignored"))]
                        .into_iter()
                        .collect(),
                ),
            ),
        &mut next,
    );
    let scene = with_result(
        Operation::new(OpKind::DrawScene.name())
            .with_attr("id", Attr::str("scene"))
            .with_region(vec![metadata, shape]),
        &mut next,
    );

    let svg = render_svg_str(&Module::new(vec![scene])).expect("render generated draw kinds");
    assert!(svg.contains("id=\"box\""), "{svg}");
    assert!(svg.contains("class=\"draw-scene\""), "{svg}");
}

#[test]
fn layout_bridge_consumer_emits_generated_kinds() {
    let graph = LayoutProblem {
        nodes: vec![ProblemNode {
            id: "n0".to_string(),
            width: 10.0,
            height: 12.0,
            ..ProblemNode::default()
        }],
        ..LayoutProblem::default()
    };

    let diagram = graph.to_diagram_module().expect("emit diagram module");
    let names: Vec<&str> = diagram.ops.iter().map(|op| op.name.as_str()).collect();
    assert_eq!(
        names,
        vec!["diagram.document", "diagram.page", "diagram.node"]
    );

    let layout = LayoutResult {
        nodes: vec![PlacedNode {
            id: "n0".to_string(),
            x: 5.0,
            y: 6.0,
            width: 10.0,
            height: 12.0,
            ..PlacedNode::default()
        }],
        graph_size: Point::new(20.0, 24.0),
        ..LayoutResult::default()
    }
    .to_layout_module()
    .expect("emit layout module");
    assert_eq!(layout.ops[0].name, OpKind::LayoutGraph.name());
    let child_names: Vec<&str> = layout.ops[0].regions[0]
        .ops
        .iter()
        .map(|op| op.name.as_str())
        .collect();
    assert_eq!(child_names, vec![OpKind::LayoutNode.name()]);
}

#[test]
fn pipeline_consumer_dispatches_generated_dialect_op_kind() {
    let registry = LoweringRuleRegistry::with_builtin_patterns();
    let text = Operation::new(OpKind::DiagramText.name())
        .with_attr("id", Attr::str("text"))
        .with_attr("text_kind", Attr::str("plain"))
        .with_attr("content", Attr::str("kept"))
        .with_result(1, Type::new(OpKind::DiagramText.name()));
    let module = Module::new(vec![text]);

    let out = registry
        .apply("reject-retired-diagram-extension", &module)
        .expect("clean diagram module passes retired extension guard");
    assert_eq!(out.module, module);
    assert_eq!(op_kind("d2.image"), Some(OpKind::D2Image));
    assert_eq!(op_kind("mermaid.source"), Some(OpKind::MermaidSource));
    assert_eq!(op_kind("diagram.extension"), None);
}

#[test]
fn unknown_op_kinds_do_not_panic() {
    // Deterministic property sweep: no shape of unknown name may resolve to a
    // generated kind or panic in the generated interface helpers.
    let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
    for iteration in 0..512 {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let name = format!("unknown.{iteration}.{:x}", state);
        assert_eq!(op_kind(&name), None);
        assert_eq!(OpKind::from_name(&name), None);
        assert_eq!(OpKindId::from_name(&name), None);
        assert!(op_interfaces(&name).is_empty());
        for interface in OpInterfaceId::ALL {
            assert!(!has_interface(&name, *interface));
        }
    }

    // The SVG consumer's unknown-op path is an error, never a panic.
    let unknown = Operation::new("draw.unknown")
        .with_attr("id", Attr::str("x"))
        .with_result(0, Type::new("draw.unknown"));
    assert!(render_svg_str(&Module::new(vec![unknown])).is_err());
}
