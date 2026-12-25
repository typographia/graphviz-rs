use drawing_ir::{
    Attr, ContainerView, Module, Operation, Session, StorageModule, Type, VerifyError,
    VerifyScratch, decode_bitcode, encode_bitcode, encode_container, verify_at_boundary,
    verify_container_at_boundary, verify_container_with_scratch, verify_storage_at_boundary,
    verify_storage_with_scratch,
};

fn normalize(result: Result<(), Vec<VerifyError>>) -> Vec<(String, String)> {
    match result {
        Ok(()) => Vec::new(),
        Err(errors) => errors
            .into_iter()
            .map(|error| (error.op, error.message))
            .collect(),
    }
}

fn parity(label: &str, module: &Module) -> Vec<(String, String)> {
    let expected = normalize(verify_at_boundary(module));
    let storage = StorageModule::from_model(module).unwrap_or_else(|error| {
        panic!("{label}: encode storage: {error}");
    });
    let storage_errors = normalize(verify_storage_at_boundary(&storage));
    assert_eq!(expected, storage_errors, "{label}: storage parity");
    assert_eq!(
        expected,
        normalize(storage.verify_at_boundary()),
        "{label}: storage method parity"
    );
    let bytes = encode_container(&storage);
    let view = ContainerView::parse(&bytes).unwrap_or_else(|error| {
        panic!("{label}: parse container: {error}");
    });
    let container_errors = normalize(verify_container_at_boundary(&view));
    assert_eq!(expected, container_errors, "{label}: container parity");
    assert_eq!(
        expected,
        normalize(view.verify_at_boundary()),
        "{label}: container method parity"
    );
    expected
}

fn layout_node(id: u32, name: &str) -> Operation {
    Operation::new("layout.node")
        .with_attr("id", Attr::str(name))
        .with_attr("x", Attr::float(10.0 + id as f64))
        .with_attr("y", Attr::float(20.0))
        .with_attr("width", Attr::float(54.0))
        .with_attr("height", Attr::float(36.0))
        .with_result(id, Type::new("layout.node"))
}

fn rich_module() -> Module {
    let diagram_a = Operation::new("diagram.node")
        .with_attr("id", Attr::str("a"))
        .with_attr("label", Attr::str("A"))
        .with_result(0, Type::new("diagram.node"));
    let diagram_b = Operation::new("diagram.node")
        .with_attr("id", Attr::str("b"))
        .with_attr("label", Attr::str("B"))
        .with_result(1, Type::new("diagram.node"));
    let diagram_edge = Operation::new("diagram.edge")
        .with_attr("id", Attr::str("a_to_b"))
        .with_operand(0, Type::new("diagram.node"))
        .with_operand(1, Type::new("diagram.node"))
        .with_result(2, Type::new("diagram.edge"));
    let layout_a = layout_node(3, "a").with_operand(0, Type::new("diagram.node"));
    let layout_b = layout_node(4, "b").with_operand(1, Type::new("diagram.node"));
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
                    ]),
                ),
                ("sflag", Attr::bool(false)),
                ("eflag", Attr::bool(false)),
            ]),
        )
        .with_result(5, Type::new("layout.edge"));
    let text = Operation::new("draw.text")
        .with_attr("id", Attr::str("t"))
        .with_attr(
            "text_layout",
            Attr::dict([(
                "lines",
                Attr::Array(vec![
                    Attr::dict([(
                        "runs",
                        Attr::Array(vec![
                            Attr::dict([("text", Attr::str("hello "))]),
                            Attr::dict([("text", Attr::str("world"))]),
                        ]),
                    )]),
                    Attr::dict([("runs", Attr::Array(vec![]))]),
                ]),
            )]),
        )
        .with_result(6, Type::new("draw.text"));
    let page = Operation::new("layout.page")
        .with_attr("id", Attr::str("page"))
        .with_attr(
            "metadata",
            Attr::dict([
                ("graphviz_engine", Attr::str("dot")),
                ("graphviz_version", Attr::str("16.1.3")),
            ]),
        )
        .with_result(7, Type::new("layout.page"));
    let layout_graph = Operation::new("layout.graph")
        .with_attr("engine", Attr::str("dagre"))
        .with_attr("engine_version", Attr::str("0.1.0"))
        .with_attr("options", Attr::dict([("ranker", Attr::str("tight-tree"))]))
        .with_region(vec![layout_a, layout_b, layout_edge, text, page])
        .with_result(8, Type::new("layout.graph"));
    Module::new(vec![diagram_a, diagram_b, diagram_edge, layout_graph])
}

#[allow(clippy::vec_init_then_push)]
fn invalid_cases() -> Vec<(&'static str, Module)> {
    let mut cases = Vec::new();
    cases.push((
        "unknown op with id",
        Module::new(vec![
            Operation::new("diagram.nope")
                .with_attr("id", Attr::str("x"))
                .with_result(0, Type::new("diagram.node")),
        ]),
    ));
    cases.push((
        "missing required attr",
        Module::new(vec![
            Operation::new("diagram.node").with_result(0, Type::new("diagram.node")),
        ]),
    ));
    cases.push((
        "unknown attr",
        Module::new(vec![
            Operation::new("diagram.node")
                .with_attr("id", Attr::str("a"))
                .with_attr("bogus", Attr::int(1))
                .with_result(0, Type::new("diagram.node")),
        ]),
    ));
    cases.push((
        "discardable attr",
        Module::new(vec![
            Operation::new("diagram.node")
                .with_attr("id", Attr::str("a"))
                .with_attr("discardable.extra_id", Attr::str("a"))
                .with_result(0, Type::new("diagram.node")),
        ]),
    ));
    cases.push((
        "wrong scalar kind",
        Module::new(vec![layout_node(0, "n").with_attr("x", Attr::int(1))]),
    ));
    cases.push((
        "non-finite scalar",
        Module::new(vec![
            layout_node(0, "n").with_attr("y", Attr::float(f64::NAN)),
        ]),
    ));
    cases.push((
        "nested non-finite metadata",
        Module::new(vec![layout_node(0, "n").with_attr(
            "metadata",
            Attr::dict([
                ("bbox", Attr::dict([("w", Attr::float(f64::INFINITY))])),
                ("pts", Attr::Array(vec![Attr::float(f64::NAN)])),
            ]),
        )]),
    ));
    cases.push((
        "metadata blob",
        Module::new(vec![
            Operation::new("layout.page")
                .with_attr("id", Attr::str("page"))
                .with_attr(
                    "metadata",
                    Attr::dict([("graphviz_layout_state", Attr::str("blob"))]),
                )
                .with_result(0, Type::new("layout.page")),
        ]),
    ));
    cases.push((
        "layout metadata unknown attr",
        Module::new(vec![
            Operation::new("layout.diagnostic")
                .with_attr("level", Attr::str("warning"))
                .with_attr("message", Attr::str("x"))
                .with_attr(
                    "metadata",
                    Attr::dict([("engine_state", Attr::str("blob"))]),
                )
                .with_result(0, Type::new("layout.diagnostic")),
        ]),
    ));
    cases.push((
        "bad enum value",
        Module::new(vec![
            Operation::new("opm.thing")
                .with_attr("id", Attr::str("t"))
                .with_attr("name", Attr::str("T"))
                .with_attr("kind", Attr::str("widget"))
                .with_result(0, Type::new("opm.thing")),
        ]),
    ));
    cases.push((
        "bad enum type",
        Module::new(vec![
            Operation::new("opm.thing")
                .with_attr("id", Attr::str("t"))
                .with_attr("name", Attr::str("T"))
                .with_attr("kind", Attr::int(1))
                .with_result(0, Type::new("opm.thing")),
        ]),
    ));
    cases.push((
        "struct wrong type",
        Module::new(vec![
            Operation::new("layout.node")
                .with_attr("id", Attr::str("n"))
                .with_attr("x", Attr::float(0.0))
                .with_attr("y", Attr::float(0.0))
                .with_attr("width", Attr::float(1.0))
                .with_attr("height", Attr::float(1.0))
                .with_attr("geometry", Attr::str("bad"))
                .with_result(0, Type::new("layout.node")),
        ]),
    ));
    cases.push((
        "struct missing required key",
        Module::new(vec![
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
                .with_attr("crop_policy", Attr::dict([]))
                .with_result(0, Type::new("draw.image")),
        ]),
    ));
    cases.push((
        "struct undeclared key",
        Module::new(vec![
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
                .with_attr(
                    "crop_policy",
                    Attr::dict([("policy", Attr::str("no-crop")), ("extra", Attr::int(1))]),
                )
                .with_result(0, Type::new("draw.image")),
        ]),
    ));
    cases.push((
        "struct key wrong kind",
        Module::new(vec![
            Operation::new("draw.image")
                .with_attr("id", Attr::str("i"))
                .with_attr("source", Attr::str("a.png"))
                .with_attr(
                    "bbox",
                    Attr::dict([
                        ("x", Attr::str("bad")),
                        ("y", Attr::float(0.0)),
                        ("w", Attr::float(1.0)),
                        ("h", Attr::float(1.0)),
                    ]),
                )
                .with_result(0, Type::new("draw.image")),
        ]),
    ));
    cases.push((
        "list inner struct",
        Module::new(vec![
            Operation::new("draw.text")
                .with_attr("id", Attr::str("t"))
                .with_attr(
                    "text_layout",
                    Attr::dict([(
                        "lines",
                        Attr::Array(vec![
                            Attr::str("bad"),
                            Attr::dict([(
                                "runs",
                                Attr::Array(vec![
                                    Attr::str("bad"),
                                    Attr::dict([("x", Attr::str("bad"))]),
                                    Attr::dict([("bogus", Attr::int(1))]),
                                ]),
                            )]),
                        ]),
                    )]),
                )
                .with_result(0, Type::new("draw.text")),
        ]),
    ));
    cases.push((
        "self reference",
        Module::new(vec![
            Operation::new("diagram.node")
                .with_attr("id", Attr::str("b"))
                .with_attr("parent_id", Attr::str("b"))
                .with_result(0, Type::new("diagram.node")),
        ]),
    ));
    cases.push((
        "unknown id reference",
        Module::new(vec![
            Operation::new("diagram.node")
                .with_attr("id", Attr::str("b"))
                .with_attr("unknown_id", Attr::str("b"))
                .with_result(0, Type::new("diagram.node")),
        ]),
    ));
    cases.push((
        "algorithm option errors",
        Module::new(vec![
            Operation::new("layout.graph")
                .with_attr("engine", Attr::str("forceatlas2"))
                .with_attr("engine_version", Attr::str("0.1.0"))
                .with_attr(
                    "options",
                    Attr::dict([("iterations", Attr::str("300")), ("gravity", Attr::int(1))]),
                )
                .with_region(vec![])
                .with_result(0, Type::new("layout.graph")),
        ]),
    ));
    cases.push((
        "algorithm unknown option",
        Module::new(vec![
            Operation::new("layout.graph")
                .with_attr("engine", Attr::str("forceatlas2"))
                .with_attr("engine_version", Attr::str("0.1.0"))
                .with_attr("options", Attr::dict([("bogus", Attr::int(1))]))
                .with_region(vec![])
                .with_result(0, Type::new("layout.graph")),
        ]),
    ));
    cases.push((
        "algorithm enum option",
        Module::new(vec![
            Operation::new("layout.graph")
                .with_attr("engine", Attr::str("dot"))
                .with_attr("engine_version", Attr::str("16.1.3"))
                .with_attr("options", Attr::dict([("profile", Attr::str("bogus"))]))
                .with_region(vec![])
                .with_result(0, Type::new("layout.graph")),
        ]),
    ));
    cases.push((
        "port type positional",
        Module::new(vec![
            layout_node(0, "n"),
            Operation::new("layout.edge")
                .with_attr("id", Attr::str("e"))
                .with_operand(0, Type::new("layout.node"))
                .with_result(1, Type::new("layout.edge")),
        ]),
    ));
    cases.push((
        "undefined operand",
        Module::new(vec![
            layout_node(0, "n"),
            Operation::new("layout.edge")
                .with_attr("id", Attr::str("e"))
                .with_operand(0, Type::new("diagram.edge"))
                .with_operand(99, Type::new("layout.node"))
                .with_result(1, Type::new("layout.edge")),
        ]),
    ));
    cases.push((
        "operand type mismatch",
        Module::new(vec![
            layout_node(0, "n"),
            Operation::new("draw.scene")
                .with_attr("id", Attr::str("s"))
                .with_operand(0, Type::new("layout.node"))
                .with_result(1, Type::new("draw.scene")),
        ]),
    ));
    cases.push((
        "duplicate SSA",
        Module::new(vec![layout_node(0, "a"), layout_node(0, "b")]),
    ));
    cases.push((
        "duplicate identity",
        Module::new(vec![
            Operation::new("diagram.node")
                .with_attr("id", Attr::str("a"))
                .with_result(1, Type::new("diagram.node")),
            Operation::new("diagram.node")
                .with_attr("id", Attr::str("a"))
                .with_result(2, Type::new("diagram.node")),
        ]),
    ));
    cases.push((
        "multiple duplicate identities",
        Module::new(vec![
            Operation::new("diagram.node")
                .with_attr("id", Attr::str("a"))
                .with_result(1, Type::new("diagram.node")),
            Operation::new("diagram.node")
                .with_attr("id", Attr::str("b"))
                .with_result(2, Type::new("diagram.node")),
            Operation::new("diagram.node")
                .with_attr("id", Attr::str("a"))
                .with_result(3, Type::new("diagram.node")),
            Operation::new("diagram.node")
                .with_attr("id", Attr::str("b"))
                .with_result(4, Type::new("diagram.node")),
        ]),
    ));
    {
        let mut op = Operation::new("diagram.node")
            .with_attr("id", Attr::str("a"))
            .with_result(0, Type::new("diagram.node"));
        op.successors = vec![0, 1];
        cases.push(("too many successors", Module::new(vec![op])));
    }
    cases.push((
        "region scope",
        Module::new(vec![
            Operation::new("draw.scene")
                .with_attr("id", Attr::str("s"))
                .with_region(vec![layout_node(5, "inner")])
                .with_result(0, Type::new("draw.scene")),
            Operation::new("draw.connector")
                .with_attr("id", Attr::str("c"))
                .with_operand(5, Type::new("layout.node"))
                .with_result(1, Type::new("draw.connector")),
        ]),
    ));
    cases.push((
        "missing region",
        Module::new(vec![
            Operation::new("layout.graph")
                .with_attr("engine", Attr::str("dot"))
                .with_attr("engine_version", Attr::str("16.1.3"))
                .with_attr("options", Attr::dict([]))
                .with_result(0, Type::new("layout.graph")),
        ]),
    ));
    cases
}

#[test]
fn chunk_verifier_parity_on_valid_module() {
    let errors = parity("rich", &rich_module());
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn chunk_verifier_parity_on_invalid_modules() {
    for (label, module) in invalid_cases() {
        let errors = parity(label, &module);
        assert!(!errors.is_empty(), "{label}: expected rejection");
    }
}

#[test]
fn chunk_verifier_scratch_reuse_and_patch_fallback() {
    let module = rich_module();
    let storage = StorageModule::from_model(&module).expect("encode");
    let mut scratch = VerifyScratch::default();
    for _ in 0..3 {
        verify_storage_with_scratch(&storage, &mut scratch).expect("valid storage");
        storage
            .verify_with_scratch(&mut scratch)
            .expect("valid storage method");
        let bytes = encode_container(&storage);
        let view = ContainerView::parse(&bytes).expect("parse");
        verify_container_with_scratch(&view, &mut scratch).expect("valid container");
        view.verify_with_scratch(&mut scratch)
            .expect("valid container method");
    }

    let mut patched = Module::new(module.ops.clone());
    let mut layout_node = patched.ops.pop().expect("layout graph");
    let modified = Operation::new("layout.page")
        .with_attr("id", Attr::str("page"))
        .with_attr(
            "metadata",
            Attr::dict([("graphviz_layout_state", Attr::str("blob"))]),
        )
        .with_result(7, Type::new("layout.page"));
    let region = layout_node.regions.first_mut().expect("region");
    let page_index = region
        .ops
        .iter()
        .position(|op| op.name == "layout.page")
        .expect("page");
    region.ops[page_index] = modified;
    patched.ops.push(layout_node);
    let expected = normalize(verify_at_boundary(&patched));
    assert!(!expected.is_empty());

    let mut incremental = StorageModule::from_model(&module).expect("base storage");
    let before = incremental.dir.len();
    incremental.append_model(&patched).expect("append revision");
    assert_eq!(incremental.dir.len(), before + 1, "attr-only patch");
    assert_eq!(
        expected,
        normalize(verify_storage_at_boundary(&incremental)),
        "patched storage falls back to the decoded verifier"
    );
    let bytes = encode_container(&incremental);
    let view = ContainerView::parse(&bytes).expect("parse patched container");
    assert_eq!(
        expected,
        normalize(verify_container_at_boundary(&view)),
        "patched container parity"
    );
}

fn valid_node_module() -> Module {
    Module::new(vec![
        Operation::new("diagram.node")
            .with_attr("id", Attr::str("a"))
            .with_attr("label", Attr::str("A"))
            .with_result(0, Type::new("diagram.node")),
        Operation::new("diagram.node")
            .with_attr("id", Attr::str("b"))
            .with_attr("label", Attr::str("B"))
            .with_result(1, Type::new("diagram.node")),
    ])
}

fn rendered_errors(result: Result<(), Vec<VerifyError>>) -> String {
    match result {
        Ok(()) => String::new(),
        Err(errors) => errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; "),
    }
}

#[test]
fn session_boundary_verify_tracks_patched_revisions_with_exact_parity() {
    let base = valid_node_module();
    let mut session = Session::from_model(&base).expect("session");
    session.verify_at_boundary().expect("base verifies");
    let mut scratch = VerifyScratch::default();
    session
        .verify_with_scratch(&mut scratch)
        .expect("base verifies with scratch");

    let mut valid = base.clone();
    valid.ops[0].attrs.insert("label".into(), Attr::str("A2"));
    session.apply(&valid).expect("valid patch revision");
    assert_eq!(
        normalize(verify_at_boundary(&valid)),
        normalize(session.verify_at_boundary()),
        "session verification matches owned verification after an attr patch"
    );
    session
        .verify_with_scratch(&mut scratch)
        .expect("patched valid revision verifies");

    let mut invalid = valid.clone();
    invalid.ops[1].attrs.insert("label".into(), Attr::int(7));
    session
        .apply(&invalid)
        .expect("invalid patch still encodes");
    let expected = normalize(verify_at_boundary(&invalid));
    assert!(!expected.is_empty(), "wrong attr type must be rejected");
    assert_eq!(
        expected,
        normalize(session.verify_at_boundary()),
        "session verification error parity on patched storage"
    );
    assert_eq!(
        expected,
        normalize(session.verify_with_scratch(&mut scratch)),
        "warm-scratch session verification error parity"
    );
}

#[test]
fn bitcode_encode_and_decode_verify_through_chunk_storage() {
    let valid = valid_node_module();
    let bytes = encode_bitcode(&valid).expect("valid encode");
    let decoded = decode_bitcode(&bytes).expect("valid decode");
    assert_eq!(decoded, valid);

    let invalid = Module::new(vec![
        Operation::new("diagram.node")
            .with_attr("id", Attr::str("a"))
            .with_attr("bogus", Attr::str("x"))
            .with_result(0, Type::new("diagram.node")),
    ]);
    let expected = rendered_errors(verify_at_boundary(&invalid));
    assert!(!expected.is_empty());
    assert_eq!(
        encode_bitcode(&invalid).expect_err("invalid encode rejected"),
        format!("refusing to encode invalid Drawing IR: {expected}")
    );

    let storage = StorageModule::from_model(&invalid).expect("raw encode skips verification");
    let raw = encode_container(&storage);
    let view = ContainerView::parse(&raw).expect("structural container parse");
    assert_eq!(
        rendered_errors(view.verify_at_boundary()),
        expected,
        "chunk verifier details match owned diagnostics"
    );
    assert_eq!(
        decode_bitcode(&raw).expect_err("invalid decode rejected"),
        format!("refusing to decode invalid Drawing IR: {expected}")
    );
}

#[test]
fn pooled_boundary_scratch_is_isolated_across_threads() {
    let valid = valid_node_module();
    let storage = StorageModule::from_model(&valid).expect("encode valid storage");
    let bytes = encode_container(&storage);
    let view = ContainerView::parse(&bytes).expect("parse valid container");
    let invalid = Module::new(vec![
        Operation::new("diagram.node")
            .with_attr("id", Attr::str("a"))
            .with_attr("label", Attr::int(7))
            .with_result(0, Type::new("diagram.node")),
    ]);
    let bad_storage = StorageModule::from_model(&invalid).expect("encode invalid storage");
    let bad_bytes = encode_container(&bad_storage);
    let bad_view = ContainerView::parse(&bad_bytes).expect("parse invalid container");
    let expected_invalid = normalize(verify_at_boundary(&invalid));
    assert!(!expected_invalid.is_empty());

    std::thread::scope(|scope| {
        for _ in 0..8 {
            let valid = valid.clone();
            let storage = storage.clone();
            let view = view.clone();
            let bad_storage = bad_storage.clone();
            let bad_view = bad_view.clone();
            let expected_invalid = expected_invalid.clone();
            scope.spawn(move || {
                for _ in 0..20 {
                    verify_at_boundary(&valid).expect("valid owned verifies");
                    verify_storage_at_boundary(&storage).expect("valid storage verifies");
                    verify_container_at_boundary(&view).expect("valid container verifies");
                    assert_eq!(
                        normalize(verify_storage_at_boundary(&bad_storage)),
                        expected_invalid
                    );
                    assert_eq!(
                        normalize(verify_container_at_boundary(&bad_view)),
                        expected_invalid
                    );
                }
            });
        }
    });
}
