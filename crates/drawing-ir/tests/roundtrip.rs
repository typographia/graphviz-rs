use drawing_ir::schema_gen::{self, Shape};
use drawing_ir::{
    Attr, Module, Operation, Type, decode_bitcode, encode_bitcode, parse_generic, print_generic,
    semantic_hash, verify_at_boundary, verify_module,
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
    assert_eq!(schema_gen::OPS.len(), 112);
    for name in [
        "plan.deck",
        "diagram.node",
        "diagram.edge",
        "layout.edge",
        "draw.text",
        "pptx.slide",
        "pptx.native_object",
        "d2.image",
        "mermaid.source",
        "plantuml.extension",
        "textusm.source",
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
fn diagram_graph_ops_have_no_dialect_specific_semantic_columns() {
    let forbidden = [
        "gitgraph",
        "journey",
        "timeline",
        "packet",
        "ebnf",
        "regex",
        "note",
        "annotation",
        "category",
        "screen",
        "timing",
        "requirement",
        "architecture",
    ];
    for op in ["diagram.node", "diagram.edge", "diagram.cluster"] {
        let info = schema_gen::lookup(op).unwrap_or_else(|| panic!("missing {op}"));
        for attr in info.attrs {
            assert!(
                !forbidden.contains(&attr.name),
                "{op} still exposes dialect column '{}'",
                attr.name
            );
        }
    }
    assert!(schema_gen::lookup("diagram.extension").is_none());
    for op in [
        "d2.metadata",
        "d2.image",
        "d2.sql_table",
        "d2.class",
        "d2.sequence",
        "mermaid.source",
        "mermaid.gitgraph",
        "mermaid.packet",
        "mermaid.note",
        "mermaid.requirement",
        "mermaid.architecture",
        "plantuml.note",
        "plantuml.architecture",
        "plantuml.metadata",
        "plantuml.extension",
        "textusm.source",
    ] {
        assert!(schema_gen::lookup(op).is_some(), "missing dialect op {op}");
    }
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
fn boundary_and_debug_verifier_apis() {
    let valid = demo_document();
    verify_at_boundary(&valid).expect("valid module passes boundary verification");
    drawing_ir::debug_assert_valid(&valid);
    let invalid = Module::new(vec![Operation::new("diagram.nope")]);
    assert!(verify_at_boundary(&invalid).is_err());
    #[cfg(debug_assertions)]
    assert!(std::panic::catch_unwind(|| drawing_ir::debug_assert_valid(&invalid)).is_err());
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
    let diagram_a = Operation::new("diagram.node")
        .with_attr("id", Attr::str("a"))
        .with_result(0, Type::new("diagram.node"));
    let diagram_b = Operation::new("diagram.node")
        .with_attr("id", Attr::str("b"))
        .with_result(1, Type::new("diagram.node"));
    let diagram_edge = Operation::new("diagram.edge")
        .with_attr("id", Attr::str("de"))
        .with_operand(0, Type::new("diagram.node"))
        .with_operand(1, Type::new("diagram.node"))
        .with_result(2, Type::new("diagram.edge"));
    let ok = Operation::new("layout.edge")
        .with_attr("id", Attr::str("e"))
        .with_operand(2, Type::new("diagram.edge"))
        .with_operand(3, Type::new("layout.node"))
        .with_operand(4, Type::new("layout.node"))
        .with_result(5, Type::new("layout.edge"));
    verify_module(&Module::new(vec![
        diagram_a,
        diagram_b,
        diagram_edge,
        layout_node(3),
        layout_node(4),
        ok,
    ]))
    .expect("positional ok");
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

fn normalize(options: Attr) -> Operation {
    Operation::new("pipeline.normalize")
        .with_attr("id", Attr::str("n"))
        .with_attr("frontend", Attr::dict([("id", Attr::str("dot"))]))
        .with_attr(
            "rule",
            Attr::dict([
                ("name", Attr::str("dot-to-diagram")),
                ("source", Attr::str("dot")),
                ("target", Attr::str("diagram")),
            ]),
        )
        .with_attr("options", options)
        .with_result(0, Type::new("pipeline.artifact"))
}

/// StructAttr key schemas are generated from TableGen and enforced per key:
/// undeclared keys, missing required keys and wrong value kinds are rejected;
/// open structs (provenance) still accept dialect-specific keys.
#[test]
fn structured_attrs_enforce_their_key_schema() {
    let ok = normalize(Attr::dict([
        ("deterministic", Attr::Bool(true)),
        ("diagnostics", Attr::str("fail-closed")),
    ]));
    verify_module(&Module::new(vec![ok])).expect("declared keys verify");

    let unknown = normalize(Attr::dict([
        ("deterministic", Attr::Bool(true)),
        ("bogus", Attr::Bool(false)),
    ]));
    rejected(
        &Module::new(vec![unknown]),
        "attribute 'options' has undeclared key 'bogus' (declared keys of pipeline_options: deterministic, diagnostics)",
    );
    let missing = normalize(Attr::dict([("diagnostics", Attr::str("fail-closed"))]));
    rejected(
        &Module::new(vec![missing]),
        "attribute 'options' is missing required key 'deterministic' of pipeline_options",
    );
    let wrong_kind = normalize(Attr::dict([("deterministic", Attr::str("yes"))]));
    rejected(
        &Module::new(vec![wrong_kind]),
        "attribute 'options' key 'deterministic' expects bool, got Str(\"yes\")",
    );
    let not_a_dict = normalize(Attr::dict([("deterministic", Attr::Bool(true))]))
        .with_attr("frontend", Attr::str("dot"));
    rejected(
        &Module::new(vec![not_a_dict]),
        "attribute 'frontend' expects a dictionary with keys of frontend (id, aliases), got Str(\"dot\")",
    );
    // Closed struct: provenance rejects keys outside its declared schema.
    let closed = normalize(Attr::dict([("deterministic", Attr::Bool(true))])).with_attr(
        "provenance",
        Attr::dict([("tool", Attr::str("x")), ("dialect_note", Attr::int(1))]),
    );
    rejected(
        &Module::new(vec![closed]),
        "attribute 'provenance' has undeclared key 'dialect_note'",
    );
    // A key typed as an EnumAttr: fidelity.level is a closed vocabulary.
    let shape = |level: &str| {
        Operation::new("draw.shape")
            .with_attr("id", Attr::str("s"))
            .with_attr("fidelity", Attr::dict([("level", Attr::str(level))]))
            .with_attr("geometry", Attr::dict([("preset", Attr::str("rect"))]))
            .with_result(0, Type::new("draw.shape"))
    };
    verify_module(&Module::new(vec![shape("Approximate")])).expect("declared fidelity level");
    rejected(
        &Module::new(vec![shape("Perfect")]),
        "attribute 'fidelity' key 'level' value 'Perfect' is not a declared fidelity_level",
    );
}

/// Closed EnumAttrs reject undeclared values; open ones document known values
/// but accept others.
#[test]
fn enum_attrs_reject_undeclared_values() {
    let media = |kind: &str| {
        Operation::new("draw.media")
            .with_attr("id", Attr::str("m"))
            .with_attr("media_kind", Attr::str(kind))
            .with_attr("source", Attr::str("a.mp3"))
            .with_attr(
                "bbox",
                Attr::dict([
                    ("x", Attr::float(0.0)),
                    ("y", Attr::float(0.0)),
                    ("w", Attr::float(1.0)),
                    ("h", Attr::float(1.0)),
                ]),
            )
            .with_result(0, Type::new("draw.media"))
    };
    verify_module(&Module::new(vec![media("audio")])).expect("declared media kind");
    rejected(
        &Module::new(vec![media("hologram")]),
        "attribute 'media_kind' value 'hologram' is not a declared media_kind (declared: audio, video)",
    );
    let slide = |mode: &str| {
        Operation::new("pptx.slide")
            .with_attr("id", Attr::str("s"))
            .with_attr("index", Attr::int(0))
            .with_attr("structure_mode", Attr::str(mode))
            .with_region(vec![])
            .with_result(0, Type::new("pptx.slide"))
    };
    verify_module(&Module::new(vec![slide("preserve")])).expect("declared structure mode");
    rejected(
        &Module::new(vec![slide("loose")]),
        "is not a declared structure_mode",
    );
    let package = |kind: &str| {
        Operation::new("pipeline.package")
            .with_attr("id", Attr::str("p"))
            .with_attr("package_kind", Attr::str(kind))
            .with_attr("options", Attr::dict([("deterministic", Attr::Bool(true))]))
            .with_result(0, Type::new("pipeline.artifact"))
    };
    verify_module(&Module::new(vec![package("pptx")])).expect("declared package kind");
    rejected(
        &Module::new(vec![package("docx")]),
        "attribute 'package_kind' value 'docx' is not a declared package_kind",
    );
}

/// An open struct still type-checks the keys it declares while accepting
/// unknown ones; per-op `*kind` attrs are enums like the shared kinds.
#[test]
fn open_structs_type_known_keys_and_per_op_kinds_are_enums() {
    let styled = |style: Attr| {
        Operation::new("diagram.node")
            .with_attr("id", Attr::str("n"))
            .with_attr("label", Attr::str("n"))
            .with_attr("style", style)
            .with_result(0, Type::new("diagram.node"))
    };
    verify_module(&Module::new(vec![styled(Attr::dict([
        ("opacity", Attr::float(0.5)),
        ("stroke", Attr::str("#111")),
    ]))]))
    .expect("closed struct: declared keys typed");
    rejected(
        &Module::new(vec![styled(Attr::dict([
            ("opacity", Attr::float(0.5)),
            ("data-dialect-flag", Attr::int(1)),
        ]))]),
        "attribute 'style' has undeclared key 'data-dialect-flag'",
    );
    rejected(
        &Module::new(vec![styled(Attr::dict([("opacity", Attr::str("50%"))]))]),
        "attribute 'style' key 'opacity' expects f64, got Str(\"50%\")",
    );

    let thing = |kind: &str| {
        Operation::new("opm.thing")
            .with_attr("id", Attr::str("t"))
            .with_attr("name", Attr::str("T"))
            .with_attr("kind", Attr::str(kind))
            .with_result(0, Type::new("opm.thing"))
    };
    verify_module(&Module::new(vec![thing("process")])).expect("declared OPM thing kind");
    rejected(
        &Module::new(vec![thing("widget")]),
        "attribute 'kind' value 'widget' is not a declared opm.thing.kind (declared: object, process)",
    );
    rejected(
        &Module::new(vec![thing("object").with_attr("kind", Attr::int(1))]),
        "attribute 'kind' expects opm.thing.kind (string enum), got Int(1)",
    );

    let usage = |kind: &str| {
        Operation::new("sysml.usage")
            .with_attr("id", Attr::str("u"))
            .with_attr("name", Attr::str("u"))
            .with_attr("kind", Attr::str(kind))
            .with_result(0, Type::new("sysml.usage"))
    };
    verify_module(&Module::new(vec![usage("part_usage")])).expect("declared sysml usage kind");
    rejected(
        &Module::new(vec![usage("front-end-specific")]),
        "attribute 'kind' value 'front-end-specific' is not a declared sysml.usage.kind",
    );

    // A closed record rejects a misspelled key; a required key must be present.
    let crop = |policy: Option<&str>| {
        let dict = match policy {
            Some(p) => Attr::dict([("policy", Attr::str(p))]),
            None => Attr::dict([]),
        };
        Operation::new("draw.image")
            .with_attr("id", Attr::str("i"))
            .with_attr("source", Attr::str("a.png"))
            .with_attr(
                "bbox",
                Attr::dict([
                    ("x", Attr::float(0.0)),
                    ("y", Attr::float(0.0)),
                    ("w", Attr::float(1.0)),
                    ("h", Attr::float(1.0)),
                ]),
            )
            .with_attr("crop_policy", dict)
            .with_result(0, Type::new("draw.image"))
    };
    verify_module(&Module::new(vec![crop(Some("no-crop"))])).expect("declared crop policy");
    rejected(
        &Module::new(vec![crop(None)]),
        "attribute 'crop_policy' is missing required key 'policy' of crop_policy",
    );
}

/// Ops with `hasVerifier` run op-level checks: no id reference may point at
/// the op itself, and diagram.edge endpoints are operand-only.
#[test]
fn op_verifiers_reject_self_reference_and_endpoint_disagreement() {
    let node = |id: &str, parent: Option<&str>| {
        let mut op = Operation::new("diagram.node").with_attr("id", Attr::str(id));
        if let Some(p) = parent {
            op = op.with_attr("parent_id", Attr::str(p));
        }
        op.with_result(
            match id {
                "a" => 0,
                _ => 1,
            },
            Type::new("diagram.node"),
        )
    };
    verify_module(&Module::new(vec![node("a", None), node("b", Some("a"))]))
        .expect("a node may reference another node's id");
    rejected(
        &Module::new(vec![node("b", Some("b"))]),
        "attribute 'parent_id' references the op's own id 'b'",
    );

    let edge = |operands: &[u32]| {
        let mut op = Operation::new("diagram.edge").with_attr("id", Attr::str("e"));
        for operand in operands {
            op = op.with_operand(*operand, Type::new("diagram.node"));
        }
        op.with_result(2, Type::new("diagram.edge"))
    };
    verify_module(&Module::new(vec![
        node("a", None),
        node("b", Some("a")),
        edge(&[0, 1]),
    ]))
    .expect("edge operands name both endpoints");
    rejected(
        &Module::new(vec![node("a", None), edge(&[0])]),
        "operand count 1 outside schema range 2..=2",
    );
}

/// Every op with an id-reference attr declares `hasVerifier` (so the
/// self-reference check covers it), and every op with `hasVerifier` has an
/// id reference.  Every attr kind is then classified exactly once: a
/// primitive, a reviewed opaque kind, or a declared Enum / Struct schema.
/// A new structured attr must join the schema tables or this list, so
/// staying opaque is always a deliberate decision.
#[test]
fn verifier_declarations_are_consistent_and_every_attr_is_classified() {
    for op in schema_gen::OPS {
        let has_id_ref = op
            .attrs
            .iter()
            .any(|a| a.name != "id" && a.name.ends_with("_id") && a.kind == "str");
        assert_eq!(
            op.has_verifier, has_id_ref,
            "{}: hasVerifier must be declared exactly on ops carrying id references",
            op.name
        );
    }
    let primitive = ["str", "bytes", "i64", "f64", "bool", "unit", "type"];
    // Deliberately opaque: plain strings (qualified_name, penrose_selector) or
    // metadata families whose dict shape no test exercises, so no schema is
    // asserted for them yet.
    let opaque = [
        "activity",
        "class_member",
        "entity",
        "opm_attributes",
        "opm_sentence",
        "opm_state_marker",
        "path_data",
        "penrose_labels",
        "penrose_selector",
        "pipeline_stage",
        "qualified_name",
        "state",
        "text_run",
    ];
    let mut unclassified = Vec::new();
    let mut schema_count = 0;
    for a in schema_gen::ATTRS {
        match a.shape {
            Shape::Enum => {
                schema_count += 1;
                assert!(
                    a.open || !a.values.is_empty(),
                    "{}: a closed enum must declare its values",
                    a.name
                );
                assert!(
                    !a.open || !a.values.is_empty(),
                    "{}: an open enum must still document its known values",
                    a.name
                );
            }
            Shape::Struct => {
                schema_count += 1;
                assert!(
                    !a.keys.is_empty(),
                    "{}: StructAttr must declare at least one key",
                    a.name
                );
                assert!(
                    a.keys.iter().any(|k| k.required) || a.open || a.keys.len() > 1,
                    "{}: a closed record with a single optional key should be an enum or open",
                    a.name
                );
            }
            Shape::Opaque if primitive.contains(&a.name) || opaque.contains(&a.name) => {}
            _ => unclassified.push(a.name),
        }
    }
    assert!(
        unclassified.is_empty(),
        "attr kinds that are neither primitive, reviewed opaque nor schema'd: {unclassified:?}"
    );
    assert!(
        schema_count >= 100,
        "only {schema_count} attr kinds declare an enum or struct schema"
    );
}

/// Layout algorithms are declared once in defs/algorithms.td: the IR engine
/// attr only accepts registered names, and options are checked against the
/// referenced algorithm's option table (closed algorithms reject unknown
/// options, open ones document them).
#[test]
fn layout_algorithms_are_registered_and_options_checked() {
    assert!(schema_gen::ALGORITHMS.len() >= 26);
    let dot = schema_gen::algorithm("dot").expect("dot registered");
    assert_eq!(dot.family, "layered");
    assert_eq!(dot.provider, "layout-dot");
    assert!(dot.open);
    // Aliases resolve for tooling lookups, not as IR values.
    assert_eq!(
        schema_gen::algorithm("fa2").map(|a| a.name),
        Some("forceatlas2")
    );
    assert_eq!(
        schema_gen::algorithm("sugiyama").map(|a| a.name),
        Some("dagre")
    );
    assert!(schema_gen::algorithm("portfolio").is_none());
    let fa2 = schema_gen::algorithm("forceatlas2").expect("forceatlas2 registered");
    assert_eq!(fa2.family, "force");
    assert!(!fa2.open);
    assert!(fa2.options.iter().any(|o| o.name == "scaling_ratio"));
    for name in [
        "dot",
        "neato",
        "fdp",
        "sfdp",
        "twopi",
        "circo",
        "osage",
        "patchwork",
        "nop1",
        "nop2",
        "elk.layered",
        "dagre",
        "forceatlas2",
        "linlog",
        "tree",
        "layered",
        "grid",
        "sequence",
    ] {
        assert!(
            schema_gen::ALGORITHM_NAMES.contains(&name),
            "{name} missing from registry"
        );
    }

    let layout = |engine: &str, options: Vec<(&'static str, Attr)>| {
        Operation::new("layout.graph")
            .with_attr("engine", Attr::str(engine))
            .with_attr("engine_version", Attr::str("16.1.3"))
            .with_attr("options", Attr::dict(options))
            .with_region(vec![])
            .with_result(0, Type::new("layout.graph"))
    };
    verify_module(&Module::new(vec![layout(
        "forceatlas2",
        vec![("gravity", Attr::float(0.5)), ("iterations", Attr::int(50))],
    )]))
    .expect("closed algorithm accepts its declared options");

    rejected(
        &Module::new(vec![layout("portfolio", vec![])]),
        "attribute 'engine' value 'portfolio' is not a declared algorithm",
    );
    // Aliases are not IR values; only canonical names are.
    rejected(
        &Module::new(vec![layout("fa2", vec![])]),
        "attribute 'engine' value 'fa2' is not a declared algorithm",
    );
    rejected(
        &Module::new(vec![layout("forceatlas2", vec![("bogus", Attr::int(1))])]),
        "algorithm 'forceatlas2' has no option 'bogus' (declared: profile, iterations, gravity, scaling_ratio, prevent_overlap, approx, theta)",
    );
    rejected(
        &Module::new(vec![layout(
            "forceatlas2",
            vec![("iterations", Attr::str("300"))],
        )]),
        "algorithm 'forceatlas2' option 'iterations' expects i64, got Str(\"300\")",
    );
    // LayoutOptionsAttr is closed: undeclared option keys are rejected even
    // for algorithms whose per-algorithm table is marked open.
    rejected(
        &Module::new(vec![layout(
            "dot",
            vec![("weight_of_everything", Attr::int(7))],
        )]),
        "attribute 'options' has undeclared key 'weight_of_everything'",
    );
    // Declared dotted ELK option names are typed fields in layout_options.
    verify_module(&Module::new(vec![layout(
        "elk.layered",
        vec![("elk.spacing.nodeNode", Attr::float(10.0))],
    )]))
    .expect("ELK option names are accepted");

    // pipeline.layout names the same registry.
    let pipe = |engine: &str, options: Vec<(&'static str, Attr)>| {
        Operation::new("pipeline.layout")
            .with_attr("id", Attr::str("laid-out"))
            .with_attr("engine", Attr::str(engine))
            .with_attr("engine_version", Attr::str("0.1.0"))
            .with_attr("options", Attr::dict(options))
            .with_attr(
                "pipeline_options",
                Attr::dict([("deterministic", Attr::bool(true))]),
            )
            .with_result(0, Type::new("pipeline.artifact"))
    };
    verify_module(&Module::new(vec![pipe("tree", vec![])]))
        .expect("closed algorithm without options verifies");
    rejected(
        &Module::new(vec![pipe("tree", vec![("layer_gap", Attr::int(40))])]),
        "algorithm 'tree' option 'layer_gap' expects f64, got Int(40)",
    );
}

/// G-INF-01: options may use declared EnumAttr kinds; closed enums reject
/// undeclared option values with algorithm/option/allowed vocabulary, open
/// enums accept extras, and typed keys in layout_options are validated too.
#[test]
fn algorithm_enum_option_kinds_are_validated() {
    let profile = |alg: &str, value: &str| {
        Operation::new("layout.graph")
            .with_attr("engine", Attr::str(alg))
            .with_attr("engine_version", Attr::str("16.1.3"))
            .with_attr("options", Attr::dict([("profile", Attr::str(value))]))
            .with_region(vec![])
            .with_result(0, Type::new("layout.graph"))
    };
    verify_module(&Module::new(vec![profile("dot", "graphviz")]))
        .expect("closed profile enum accepts declared value");
    verify_module(&Module::new(vec![profile("tala", "d2")]))
        .expect("closed profile enum accepts d2");
    rejected(
        &Module::new(vec![profile("dot", "bogus")]),
        "algorithm 'dot' option 'profile' value 'bogus' is not a declared profile (declared: graphviz, d2)",
    );
    rejected(
        &Module::new(vec![profile("dot", "")]),
        "algorithm 'dot' option 'profile' value '' is not a declared profile",
    );

    // Open enum option kind: documented values pass, extras are accepted.
    let layered_direction = |value: &str| {
        Operation::new("layout.graph")
            .with_attr("engine", Attr::str("layered"))
            .with_attr("engine_version", Attr::str("0.1.0"))
            .with_attr("options", Attr::dict([("direction", Attr::str(value))]))
            .with_region(vec![])
            .with_result(0, Type::new("layout.graph"))
    };
    verify_module(&Module::new(vec![layered_direction("LR")]))
        .expect("documented layout direction");
    rejected(
        &Module::new(vec![layered_direction("diagonal")]),
        "algorithm 'layered' option 'direction' value 'diagonal' is not a declared layout_direction",
    );

    // Closed dagre option vocabulary and wrong value type.
    let dagre = |name: &'static str, value: Attr| {
        Operation::new("layout.graph")
            .with_attr("engine", Attr::str("dagre"))
            .with_attr("engine_version", Attr::str("0.1.0"))
            .with_attr("options", Attr::dict([(name, value)]))
            .with_region(vec![])
            .with_result(0, Type::new("layout.graph"))
    };
    verify_module(&Module::new(vec![dagre("ranker", Attr::str("tight-tree"))]))
        .expect("dagre ranker enum");
    rejected(
        &Module::new(vec![dagre("ranker", Attr::str("magic"))]),
        "algorithm 'dagre' option 'ranker' value 'magic' is not a declared dagre_ranker (declared: network-simplex, tight-tree, longest-path)",
    );
    rejected(
        &Module::new(vec![dagre("ranker", Attr::Int(1))]),
        "algorithm 'dagre' option 'ranker' expects dagre_ranker (string enum",
    );

    // Attr path: layout_options.profile is typed as the same closed enum.
    let cluster = |value: &str| {
        Operation::new("diagram.cluster")
            .with_attr("id", Attr::str("c"))
            .with_attr(
                "layout_options",
                Attr::dict([("profile", Attr::str(value))]),
            )
            .with_result(0, Type::new("diagram.cluster"))
    };
    verify_module(&Module::new(vec![cluster("d2")])).expect("typed layout_options profile");
    rejected(
        &Module::new(vec![cluster("night")]),
        "attribute 'layout_options' key 'profile' value 'night' is not a declared profile (declared: graphviz, d2)",
    );
}

#[test]
fn duplicate_identity_rejected_in_same_scope() {
    let node = |id: &str, result: u32| {
        Operation::new("diagram.node")
            .with_attr("id", Attr::str(id))
            .with_attr("page_id", Attr::str("page"))
            .with_attr("label", Attr::str("n"))
            .with_result(result, Type::new("diagram.node"))
    };
    let errors = verify_module(&Module::new(vec![node("a", 1), node("a", 2)]))
        .expect_err("same-scope duplicate identity must be rejected");
    assert!(
        errors
            .iter()
            .any(|e| e.message.contains("duplicate identity id 'a'")),
        "{errors:?}"
    );
    let document = |id: &str, result: u32, child: u32| {
        Operation::new("diagram.document")
            .with_attr("kind", Attr::str("dot"))
            .with_region(vec![node(id, child)])
            .with_result(result, Type::new("diagram.document"))
    };
    verify_module(&Module::new(vec![document("a", 3, 4), document("a", 5, 6)]))
        .expect("identities are scoped per region");
}
