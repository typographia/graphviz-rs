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
    assert_eq!(schema_gen::OPS.len(), 98);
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

fn rejected(module: &Module, expected: &str) {
    let errs = verify_module(module)
        .err()
        .unwrap_or_else(|| panic!("expected rejection containing '{expected}'"));
    assert!(
        errs.iter().any(|e| e.message.contains(expected)),
        "expected '{expected}' in {errs:?}"
    );
}

fn layout_node(id: u32) -> Operation {
    Operation::new("layout.node")
        .with_attr("id", Attr::str(format!("n{id}")))
        .with_attr("x", Attr::float(0.0))
        .with_attr("y", Attr::float(0.0))
        .with_attr("width", Attr::float(1.0))
        .with_attr("height", Attr::float(1.0))
        .with_result(id, Type::new("layout.node"))
}

/// Port constraints are positional.  layout.edge takes
/// (source: !diagram.edge, tail: !layout.node, head: !layout.node); a lone
/// node operand sits in the `source` slot and must be rejected even though
/// !layout.node is in the union of the op's operand types.
#[test]
fn verifier_checks_port_types_positionally() {
    let edge = Operation::new("layout.edge")
        .with_attr("id", Attr::str("e"))
        .with_operand(0, Type::new("layout.node"))
        .with_result(1, Type::new("layout.edge"));
    rejected(
        &Module::new(vec![layout_node(0), edge]),
        "operand type !layout.node not allowed at #0 (port 'source'",
    );
    // Same operand in the `tail` slot (after the diagram.edge source) is fine.
    let diagram_edge = Operation::new("diagram.edge")
        .with_attr("id", Attr::str("de"))
        .with_result(0, Type::new("diagram.edge"));
    let ok = Operation::new("layout.edge")
        .with_attr("id", Attr::str("e"))
        .with_operand(0, Type::new("diagram.edge"))
        .with_operand(1, Type::new("layout.node"))
        .with_result(2, Type::new("layout.edge"));
    verify_module(&Module::new(vec![diagram_edge, layout_node(1), ok])).expect("positional ok");
}

#[test]
fn verifier_enforces_definition_before_use() {
    // %1 is used by the first op but only defined by the second.
    let use_first = Operation::new("layout.edge")
        .with_attr("id", Attr::str("e"))
        .with_operand(1, Type::new("diagram.edge"))
        .with_operand(0, Type::new("layout.node"))
        .with_result(2, Type::new("layout.edge"));
    let diagram_edge = Operation::new("diagram.edge")
        .with_attr("id", Attr::str("de"))
        .with_result(1, Type::new("diagram.edge"));
    rejected(
        &Module::new(vec![layout_node(0), use_first, diagram_edge]),
        "operand %1 is not defined (definitions must precede uses",
    );
}

#[test]
fn verifier_scopes_values_to_enclosing_regions() {
    // A value defined inside a region is not visible to the outer block,
    // while outer values are visible inside the region.
    let inner = layout_node(5);
    let scene = Operation::new("draw.scene")
        .with_attr("id", Attr::str("s"))
        .with_region(vec![inner])
        .with_result(0, Type::new("draw.scene"));
    let outer_use = Operation::new("draw.connector")
        .with_attr("id", Attr::str("c"))
        .with_operand(5, Type::new("layout.node"))
        .with_result(1, Type::new("draw.connector"));
    rejected(
        &Module::new(vec![scene, outer_use]),
        "operand %5 is not defined (definitions must precede uses",
    );
}

#[test]
fn verifier_rejects_nested_non_finite_floats() {
    let nan = layout_node(0).with_attr(
        "metadata",
        Attr::dict([("bbox", Attr::dict([("w", Attr::Float(f64::NAN))]))]),
    );
    rejected(&Module::new(vec![nan]), "has non-finite float");
    let inf = layout_node(0).with_attr(
        "metadata",
        Attr::dict([("pts", Attr::Array(vec![Attr::Float(f64::INFINITY)]))]),
    );
    rejected(&Module::new(vec![inf]), "has non-finite float");
}

fn image(embedded: Option<Attr>) -> Operation {
    let mut op = Operation::new("draw.image")
        .with_attr("id", Attr::str("img"))
        .with_attr("source", Attr::str("hero.png"))
        .with_attr(
            "bbox",
            Attr::dict([
                ("x", Attr::float(0.0)),
                ("y", Attr::float(0.0)),
                ("w", Attr::float(1.0)),
                ("h", Attr::float(1.0)),
            ]),
        )
        .with_result(0, Type::new("draw.image"));
    if let Some(e) = embedded {
        op = op.with_attr("embedded", e);
    }
    op
}

/// `BytesAttr` ports carry raw bytes losslessly through text and bitcode and
/// are never confused with `StrAttr`.
#[test]
fn bytes_attr_roundtrips_and_stays_distinct_from_str() {
    let module = Module::new(vec![image(Some(Attr::bytes([
        0x68, 0x69, 0xff, 0x00, 0xfe,
    ])))]);
    verify_module(&module).expect("bytes attr verifies");
    let text = print_generic(&module);
    assert!(text.contains("embedded = bytes\"6869ff00fe\""), "{text}");
    let parsed = parse_generic(&text).expect("parse bytes");
    // Parsed ops carry source spans; compare canonically instead.
    assert_eq!(print_generic(&parsed), text);
    let decoded = decode_bitcode(&encode_bitcode(&module).expect("encode")).expect("decode");
    assert_eq!(decoded, module);

    let empty = print_generic(&Module::new(vec![image(Some(Attr::bytes([])))]));
    assert!(empty.contains("embedded = bytes\"\""), "{empty}");
    assert_ne!(
        print_generic(&Module::new(vec![image(Some(Attr::bytes(b"ab".to_vec())))])),
        print_generic(&Module::new(vec![image(Some(Attr::str("ab")))]))
    );
    // A bytes port rejects a string and vice versa.
    rejected(
        &Module::new(vec![image(Some(Attr::str("ab")))]),
        "attribute 'embedded' expects bytes",
    );
    rejected(
        &Module::new(vec![
            image(None).with_attr("source", Attr::bytes(b"ab".to_vec())),
        ]),
        "attribute 'source' expects str",
    );
    assert!(
        parse_generic("%0 = \"draw.image\"() {embedded = bytes\"abc\"} : () -> !draw.image")
            .is_err(),
        "odd hex digits rejected"
    );
    assert!(
        parse_generic("%0 = \"draw.image\"() {embedded = bytes\"gg\"} : () -> !draw.image")
            .is_err(),
        "non-hex digits rejected"
    );
}

#[test]
fn bitcode_version_policy_reads_v1_and_v2_only() {
    assert!(drawing_ir::bitcode::VERSION_POLICY.can_read(1));
    assert!(drawing_ir::bitcode::VERSION_POLICY.can_read(2));
    assert!(!drawing_ir::bitcode::VERSION_POLICY.can_read(0));
    assert!(!drawing_ir::bitcode::VERSION_POLICY.can_read(3));
    assert_eq!(drawing_ir::FORMAT_VERSION, 2);
}
