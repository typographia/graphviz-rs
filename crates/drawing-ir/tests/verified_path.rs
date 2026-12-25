//! Verified-module token and chunk-backed consumer path parity.

use drawing_ir::{
    Attr, ContainerView, LayoutProblem, LayoutResult, Module, Operation, Point, ProblemNode,
    StorageModule, Type, VerifiedModule, encode_container, render_svg_container_str,
    render_svg_storage_str, render_svg_str, render_svg_str_verified, verify_at_boundary,
};

fn normalize(result: Result<(), Vec<drawing_ir::VerifyError>>) -> Vec<(String, String)> {
    match result {
        Ok(()) => Vec::new(),
        Err(errors) => errors
            .into_iter()
            .map(|error| (error.op, error.message))
            .collect(),
    }
}

fn valid_draw_module() -> Module {
    let shape = Operation::new("draw.shape")
        .with_attr("id", Attr::str("box"))
        .with_attr(
            "geometry",
            Attr::dict([
                ("shape", Attr::str("rect")),
                ("x", Attr::float(1.0)),
                ("y", Attr::float(2.0)),
                ("width", Attr::float(3.0)),
                ("height", Attr::float(4.0)),
            ]),
        )
        .with_result(0, Type::new("draw.shape"));
    let scene = Operation::new("draw.scene")
        .with_attr("id", Attr::str("scene"))
        .with_region(vec![shape])
        .with_result(1, Type::new("draw.scene"));
    Module::new(vec![scene])
}

fn storage_and_container(module: &Module) -> (StorageModule, Vec<u8>) {
    let storage = StorageModule::from_model(module).expect("encode storage");
    let bytes = encode_container(&storage);
    (storage, bytes)
}

fn image_of(node: &str) -> Module {
    Module::new(vec![
        Operation::new("draw.image")
            .with_attr("id", Attr::str(node))
            .with_attr("source", Attr::str("a.png"))
            .with_attr(
                "crop_policy",
                Attr::dict([("policy", Attr::str("no-crop"))]),
            )
            .with_result(0, Type::new("draw.image")),
    ])
}

fn assert_module_error_parity(module: &Module) {
    let expected = normalize(verify_at_boundary(module));
    assert!(!expected.is_empty(), "test module must be invalid");
    assert_eq!(
        expected,
        normalize(VerifiedModule::verify_ref(module).map(|_| ())),
        "owned token error parity"
    );
    assert_eq!(
        expected,
        normalize(VerifiedModule::verify(module.clone()).map(|_| ())),
        "owned owned-token error parity"
    );
    let (storage, bytes) = storage_and_container(module);
    let view = ContainerView::parse(&bytes).expect("parse container");
    assert_eq!(
        expected,
        normalize(
            VerifiedModule::from_storage(&storage)
                .map_err(|e| e.into_verify_errors())
                .map(|_| ())
        ),
        "storage token error parity"
    );
    assert_eq!(
        expected,
        normalize(
            VerifiedModule::from_container(&view)
                .map_err(|e| e.into_verify_errors())
                .map(|_| ())
        ),
        "container token error parity"
    );
    let mut scratch = drawing_ir::VerifyScratch::default();
    assert_eq!(
        expected,
        normalize(
            VerifiedModule::from_storage_with_scratch(&storage, &mut scratch)
                .map_err(|e| e.into_verify_errors())
                .map(|_| ()),
        ),
        "warm-scratch storage token error parity"
    );
    assert_eq!(
        expected,
        normalize(
            VerifiedModule::from_container_with_scratch(&view, &mut scratch)
                .map_err(|e| e.into_verify_errors())
                .map(|_| ()),
        ),
        "warm-scratch container token error parity"
    );
}

#[test]
fn verified_module_constructors_agree_and_reject_identically() {
    let valid = valid_draw_module();
    let verified_ref = VerifiedModule::verify_ref(&valid).expect("verified ref");
    assert_eq!(verified_ref.as_module(), &valid);
    let verified = VerifiedModule::verify(valid.clone()).expect("verified owned");
    assert_eq!(verified.into_module(), valid);

    let (storage, bytes) = storage_and_container(&valid);
    let view = ContainerView::parse(&bytes).expect("parse container");
    assert_eq!(
        VerifiedModule::from_storage(&storage)
            .expect("verified storage")
            .into_module(),
        valid
    );
    assert_eq!(
        VerifiedModule::from_container(&view)
            .expect("verified container")
            .into_module(),
        valid
    );
    let mut scratch = drawing_ir::VerifyScratch::default();
    for _ in 0..2 {
        assert_eq!(
            VerifiedModule::from_storage_with_scratch(&storage, &mut scratch)
                .expect("warm storage")
                .into_module(),
            valid
        );
        assert_eq!(
            VerifiedModule::from_container_with_scratch(&view, &mut scratch)
                .expect("warm container")
                .into_module(),
            valid
        );
    }

    assert_module_error_parity(&image_of("bad"));
}

#[test]
fn chunk_backed_svg_paths_match_owned_verification_path() {
    let module = valid_draw_module();
    let expected = render_svg_str(&module).expect("owned svg");
    let verified = VerifiedModule::verify_ref(&module).expect("verified");
    assert_eq!(
        render_svg_str_verified(&verified).expect("verified token svg"),
        expected
    );
    let (storage, bytes) = storage_and_container(&module);
    let view = ContainerView::parse(&bytes).expect("parse container");
    assert_eq!(
        render_svg_storage_str(&storage).expect("storage svg"),
        expected
    );
    assert_eq!(
        render_svg_container_str(&view).expect("container svg"),
        expected
    );
}

#[test]
fn chunk_backed_layout_bridge_paths_match_owned_path() {
    let problem = LayoutProblem {
        nodes: vec![ProblemNode {
            id: "n0".to_string(),
            width: 10.0,
            height: 12.0,
            ..ProblemNode::default()
        }],
        ..LayoutProblem::default()
    };
    let diagram = problem.to_diagram_module().expect("diagram module");
    let verified = problem
        .to_verified_diagram_module()
        .expect("verified diagram");
    assert_eq!(verified.as_module(), &diagram);
    let (diagram_storage, diagram_bytes) = storage_and_container(&diagram);
    let diagram_view = ContainerView::parse(&diagram_bytes).expect("diagram container");
    let owned_problem = LayoutProblem::from_diagram_module(&diagram).expect("owned problem");
    assert_eq!(
        LayoutProblem::from_diagram_storage(&diagram_storage).expect("storage problem"),
        owned_problem
    );
    assert_eq!(
        LayoutProblem::from_diagram_container(&diagram_view).expect("container problem"),
        owned_problem
    );

    let result = LayoutResult {
        nodes: vec![drawing_ir::PlacedNode {
            id: "n0".to_string(),
            x: 5.0,
            y: 6.0,
            width: 10.0,
            height: 12.0,
            ..drawing_ir::PlacedNode::default()
        }],
        graph_size: Point::new(20.0, 24.0),
        ..LayoutResult::default()
    };
    let layout_module = result.to_layout_module().expect("layout module");
    let verified_layout = result
        .to_verified_layout_module()
        .expect("verified layout module");
    assert_eq!(verified_layout.as_module(), &layout_module);
    let (layout_storage, layout_bytes) = storage_and_container(&layout_module);
    let layout_view = ContainerView::parse(&layout_bytes).expect("layout container");
    assert_eq!(
        LayoutResult::from_layout_storage(&layout_storage).expect("storage result"),
        result
    );
    assert_eq!(
        LayoutResult::from_layout_container(&layout_view).expect("container result"),
        result
    );
}
