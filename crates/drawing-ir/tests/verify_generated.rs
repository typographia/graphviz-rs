use drawing_ir::{
    Attr, Module, Operation, Type, verify::VerifyScratch, verify_at_boundary, verify_module,
    verify_with_scratch,
};

fn errors(module: &Module) -> Vec<String> {
    verify_at_boundary(module)
        .expect_err("module must be rejected")
        .into_iter()
        .map(|error| error.message)
        .collect()
}

fn has_error(module: &Module, expected: &str) {
    let messages = errors(module);
    assert!(
        messages.iter().any(|message| message.contains(expected)),
        "expected '{expected}' in {messages:?}"
    );
}

fn text_with_lines(lines: Attr) -> Module {
    Module::new(vec![
        Operation::new("draw.text")
            .with_attr("id", Attr::str("t"))
            .with_attr("text_layout", Attr::dict([("lines", lines)]))
            .with_result(0, Type::new("draw.text")),
    ])
}

#[test]
fn generated_list_inner_verifiers_check_nested_structs() {
    let valid = text_with_lines(Attr::Array(vec![Attr::dict([(
        "runs",
        Attr::Array(vec![Attr::dict([("text", Attr::str("hi"))])]),
    )])]));
    verify_module(&valid).expect("nested text_line/text_run verify");

    has_error(
        &text_with_lines(Attr::Array(vec![Attr::str("bad")])),
        "attribute 'text_layout' key 'lines' element 0 expects a dictionary with keys of text_line",
    );
    has_error(
        &text_with_lines(Attr::Array(vec![Attr::dict([(
            "runs",
            Attr::Array(vec![Attr::str("bad")]),
        )])])),
        "attribute 'lines' key 'runs' element 0 expects a dictionary with keys of text_run",
    );
    has_error(
        &text_with_lines(Attr::Array(vec![Attr::dict([(
            "runs",
            Attr::Array(vec![Attr::dict([("x", Attr::str("bad"))])]),
        )])])),
        "attribute 'runs' key 'x' expects f64, got Str(\"bad\")",
    );
    has_error(
        &text_with_lines(Attr::Array(vec![Attr::dict([(
            "runs",
            Attr::Array(vec![Attr::dict([("bogus", Attr::int(1))])]),
        )])])),
        "attribute 'runs' has undeclared key 'bogus'",
    );
}

#[test]
fn generated_required_key_and_enum_diagnostics_survive() {
    let missing = Module::new(vec![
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
            .with_attr("options", Attr::dict([]))
            .with_result(0, Type::new("pipeline.artifact")),
    ]);
    has_error(
        &missing,
        "attribute 'options' is missing required key 'deterministic' of pipeline_options",
    );

    let bad_enum = Module::new(vec![
        Operation::new("diagram.cluster")
            .with_attr("id", Attr::str("c"))
            .with_attr(
                "layout_options",
                Attr::dict([("profile", Attr::str("night"))]),
            )
            .with_result(0, Type::new("diagram.cluster")),
    ]);
    has_error(
        &bad_enum,
        "attribute 'layout_options' key 'profile' value 'night' is not a declared profile (declared: graphviz, d2)",
    );
}

#[test]
fn layout_metadata_blob_head_checks_unknown_metadata_too() {
    let diagnostic = Module::new(vec![
        Operation::new("layout.diagnostic")
            .with_attr("level", Attr::str("warning"))
            .with_attr("message", Attr::str("x"))
            .with_attr(
                "metadata",
                Attr::dict([("graphviz_layout_state", Attr::str("blob"))]),
            )
            .with_result(0, Type::new("layout.diagnostic")),
    ]);
    has_error(
        &diagnostic,
        "layout op metadata must not carry engine-private blob 'graphviz_layout_state'",
    );
    has_error(&diagnostic, "unknown attribute 'metadata'");
}

#[test]
fn scratch_reuse_covers_sparse_value_ids_and_errors() {
    let high = (1 << 20) + 9;
    let page = Operation::new("diagram.page")
        .with_attr("id", Attr::str("p"))
        .with_result(high, Type::new("diagram.page"));
    let laid_out = Operation::new("layout.page")
        .with_attr("id", Attr::str("lp"))
        .with_operand(high, Type::new("diagram.page"))
        .with_result(0, Type::new("layout.page"));
    let valid = Module::new(vec![page.clone(), laid_out.clone()]);
    let mut scratch = VerifyScratch::default();
    for _ in 0..3 {
        verify_with_scratch(&valid, &mut scratch).expect("sparse scope verifies");
    }

    let bad = Module::new(vec![laid_out.clone()]);
    let first = verify_with_scratch(&bad, &mut scratch).expect_err("undefined sparse use");
    let second = verify_with_scratch(&bad, &mut scratch).expect_err("deterministic error");
    assert_eq!(
        first.iter().map(|error| &error.message).collect::<Vec<_>>(),
        second
            .iter()
            .map(|error| &error.message)
            .collect::<Vec<_>>()
    );
    verify_at_boundary(&valid).expect("scratch state does not leak across calls");
}

#[test]
fn metadata_schema_has_no_declared_blob_keys() {
    let metadata = drawing_ir::schema_gen::attr_type("metadata").expect("metadata schema");
    assert_eq!(metadata.shape, drawing_ir::schema_gen::Shape::Struct);
    assert!(!metadata.open);
    for key in metadata.keys {
        let name = key.name;
        let private = matches!(name, "graphviz_layout_state" | "graphviz_attrs_state")
            || name.contains("blob")
            || (name.ends_with("_state")
                && (name.starts_with("graphviz_") || name.starts_with("engine_")));
        assert!(
            !private,
            "metadata schema declares engine-private blob key {name}"
        );
    }
}

#[test]
fn boundary_verification_is_thread_independent() {
    let valid = Module::new(vec![
        Operation::new("draw.text")
            .with_attr("id", Attr::str("a"))
            .with_attr("text_layout", Attr::dict([("lines", Attr::Array(vec![]))]))
            .with_result(0, Type::new("draw.text")),
        Operation::new("draw.text")
            .with_attr("id", Attr::str("b"))
            .with_attr("text_layout", Attr::dict([("lines", Attr::Array(vec![]))]))
            .with_result(1, Type::new("draw.text")),
    ]);
    let invalid = Module::new(vec![
        Operation::new("draw.text")
            .with_attr("id", Attr::str("dup"))
            .with_result(0, Type::new("draw.text")),
        Operation::new("draw.text")
            .with_attr("id", Attr::str("dup"))
            .with_result(0, Type::new("draw.text")),
    ]);
    let expected_valid = verify_at_boundary(&valid);
    let expected_invalid = verify_at_boundary(&invalid);
    assert!(expected_valid.is_ok());
    assert!(expected_invalid.is_err());
    let (got_valid, got_invalid) = std::thread::scope(|scope| {
        let a = scope.spawn(|| verify_at_boundary(&valid));
        let b = scope.spawn(|| verify_at_boundary(&invalid));
        (
            a.join().expect("valid thread"),
            b.join().expect("invalid thread"),
        )
    });
    assert_eq!(got_valid, expected_valid);
    assert_eq!(got_invalid, expected_invalid);
}

#[test]
fn repeated_op_names_reuse_cached_schema_without_skipping_validation() {
    let valid_text = || {
        Operation::new("draw.text")
            .with_attr("id", Attr::str("ok"))
            .with_attr("text_layout", Attr::dict([("lines", Attr::Array(vec![]))]))
    };
    let invalid = Module::new(vec![
        valid_text().with_result(0, Type::new("draw.text")),
        Operation::new("draw.text")
            .with_attr("id", Attr::str("bad"))
            .with_attr(
                "text_layout",
                Attr::dict([("lines", Attr::Array(vec![Attr::str("bad")]))]),
            )
            .with_result(1, Type::new("draw.text")),
        valid_text().with_result(2, Type::new("draw.text")),
    ]);
    let mut scratch = VerifyScratch::default();
    let cached = verify_with_scratch(&invalid, &mut scratch).expect_err("bad line must fail");
    let boundary = verify_at_boundary(&invalid).expect_err("boundary must fail");
    assert_eq!(cached, boundary);
    assert!(
        cached.iter().any(|error| error
            .message
            .contains("expects a dictionary with keys of text_line")),
        "cached schema hit skipped validation: {cached:?}"
    );
}
