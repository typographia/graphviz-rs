use drawing_ir::{Attr, Module, Operation, Type, verify_module};
use std::collections::BTreeMap;

fn layout_page(meta: BTreeMap<String, Attr>) -> Module {
    let op = Operation::new("layout.page")
        .with_attr("id", Attr::str("page"))
        .with_attr("metadata", Attr::Dict(meta))
        .with_result(1, Type::new("layout.page"));
    Module::new(vec![op])
}

#[test]
fn layout_metadata_rejects_engine_private_blobs() {
    for key in [
        "graphviz_layout_state",
        "graphviz_attrs_state",
        "engine_state",
        "some_blob",
    ] {
        let mut meta = BTreeMap::new();
        meta.insert(key.to_string(), Attr::str("opaque"));
        let errors = verify_module(&layout_page(meta)).expect_err("blob must be rejected");
        assert!(
            errors
                .iter()
                .any(|e| e.message.contains("engine-private blob")),
            "{key}: {errors:?}"
        );
    }
}

#[test]
fn layout_metadata_accepts_engine_identity() {
    let mut meta = BTreeMap::new();
    meta.insert("graphviz_engine".to_string(), Attr::str("dot"));
    meta.insert("graphviz_version".to_string(), Attr::str("1.0"));
    verify_module(&layout_page(meta)).expect("engine identity is allowed");
}
