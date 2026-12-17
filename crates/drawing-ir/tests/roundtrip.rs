use drawing_ir::schema_gen;
use drawing_ir::{
    Attr, Module, Operation, Type, decode_bitcode, encode_bitcode, parse_generic, print_generic,
    semantic_hash, verify_module,
};

fn demo_document() -> Module {
    let diagram_a = Operation::new("diagram.node")
        .with_attr("id", Attr::str("a"))
        .with_result(0, Type::new("diagram.node"));
    let diagram_b = Operation::new("diagram.node")
        .with_attr("id", Attr::str("b"))
        .with_result(1, Type::new("diagram.node"));
    let diagram_edge = Operation::new("diagram.edge")
        .with_attr("id", Attr::str("a_to_b"))
        .with_operand(0, Type::new("diagram.node"))
        .with_operand(1, Type::new("diagram.node"))
        .with_result(2, Type::new("diagram.edge"));
    let layout_a = Operation::new("layout.node")
        .with_attr("id", Attr::str("a"))
        .with_attr("x", Attr::float(10.0))
        .with_attr("y", Attr::float(20.0))
        .with_attr("width", Attr::float(54.0))
        .with_attr("height", Attr::float(36.0))
        .with_operand(0, Type::new("diagram.node"))
        .with_result(3, Type::new("layout.node"));
    let layout_b = Operation::new("layout.node")
        .with_attr("id", Attr::str("b"))
        .with_attr("x", Attr::float(80.0))
        .with_attr("y", Attr::float(20.0))
        .with_attr("width", Attr::float(54.0))
        .with_attr("height", Attr::float(36.0))
        .with_operand(1, Type::new("diagram.node"))
        .with_result(4, Type::new("layout.node"));
    let layout_edge = Operation::new("layout.edge")
        .with_attr("id", Attr::str("a_to_b"))
        .with_operand(2, Type::new("diagram.edge"))
        .with_operand(3, Type::new("layout.node"))
        .with_operand(4, Type::new("layout.node"))
        .with_attr(
            "spline",
            Attr::dict([
                (
                    "points",
                    Attr::Array(vec![
                        Attr::Array(vec![Attr::float(37.0), Attr::float(20.0)]),
                        Attr::Array(vec![Attr::float(53.0), Attr::float(20.0)]),
                        Attr::Array(vec![Attr::float(67.0), Attr::float(20.0)]),
                        Attr::Array(vec![Attr::float(83.0), Attr::float(20.0)]),
                    ]),
                ),
                ("sflag", Attr::bool(false)),
                ("eflag", Attr::bool(false)),
            ]),
        )
        .with_result(5, Type::new("layout.edge"));
    let shape = Operation::new("draw.shape")
        .with_attr("id", Attr::str("shape_a"))
        .with_attr(
            "geometry",
            Attr::dict([
                ("shape", Attr::str("box")),
                ("x", Attr::float(10.0)),
                ("y", Attr::float(20.0)),
                ("width", Attr::float(54.0)),
                ("height", Attr::float(36.0)),
            ]),
        )
        .with_attr(
            "metadata",
            Attr::dict([
                ("page_role", Attr::str("content")),
                ("semantic_role", Attr::str("diagram-node")),
            ]),
        )
        .with_result(6, Type::new("draw.shape"));
    let slide = Operation::new("pptx.slide")
        .with_attr("id", Attr::str("slide_1"))
        .with_attr("index", Attr::int(0))
        .with_attr("structure_mode", Attr::str("flat"))
        .with_attr(
            "motion",
            Attr::dict([("purpose", Attr::str("fade-in")), ("order", Attr::int(1))]),
        )
        .with_region(vec![shape])
        .with_result(7, Type::new("pptx.slide"));
    Module::new(vec![
        diagram_a,
        diagram_b,
        diagram_edge,
        layout_a,
        layout_b,
        layout_edge,
        slide,
    ])
}

#[test]
fn tablegen_schema_registry_is_generated() {
    assert_eq!(schema_gen::SCHEMA_VERSION, 1);
    assert_eq!(schema_gen::OPS.len(), 66);
    for name in [
        "plan.deck",
        "diagram.node",
        "diagram.edge",
        "layout.edge",
        "draw.text",
        "pptx.slide",
        "pptx.native_object",
    ] {
        assert!(schema_gen::lookup(name).is_some(), "missing op {name}");
    }
    assert!(schema_gen::lookup("diagram.bogus").is_none());
    assert!(schema_gen::DIALECTS.contains(&"diagram"));
    assert!(schema_gen::TYPES.iter().any(|t| t.name == "layout.edge"));
    assert!(
        schema_gen::ATTRS
            .iter()
            .any(|a| a.name == "zero" || a.name == "str")
    );
}

#[test]
fn demo_lowers_through_diagram_layout_draw_pptx() {
    let module = demo_document();
    verify_module(&module).expect("demo module should pass schema verification");
    let text = print_generic(&module);
    assert!(text.contains("diagram.node"));
    assert!(text.contains("layout.edge"));
    assert!(text.contains("draw.shape"));
    assert!(text.contains("pptx.slide"));
    let parsed = parse_generic(&text).expect("parse generic form");
    verify_module(&parsed).expect("parsed module verifies");
    assert_eq!(print_generic(&parsed), text, "canonical text round-trip");
    assert_eq!(semantic_hash(&parsed), semantic_hash(&module));
}

#[test]
fn llvm_bitstream_style_roundtrip() {
    let mut module = demo_document();
    verify_module(&module).unwrap();
    let bytes = encode_bitcode(&module).expect("encode");
    assert_eq!(&bytes[..4], &drawing_ir::bitcode::MAGIC);
    let decoded = decode_bitcode(&bytes).expect("decode");
    assert_eq!(decoded, module);
    verify_module(&decoded).unwrap();
    // Spans are preserved across binary serialization but do not affect
    // semantic hash.
    module.clear_spans();
    assert_eq!(semantic_hash(&module), semantic_hash(&decoded));
    let bad_magic = [0u8; 8];
    assert!(decode_bitcode(&bad_magic).is_err());
}

#[test]
fn verifier_rejects_unknown_ops_and_missing_attrs() {
    let bad = Module::new(vec![Operation::new("diagram.nope")]);
    assert!(verify_module(&bad).is_err());
    let missing = Module::new(vec![
        Operation::new("diagram.node").with_result(0, Type::new("diagram.node")),
    ]);
    assert!(verify_module(&missing).is_err());
}
