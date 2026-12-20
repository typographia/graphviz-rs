//! T-023: checked canonical parser validates against generated storage columns.

use drawing_ir::{
    Attr, Module, Operation, Type, parse_generic_checked, print_generic, validate_generic_module,
};

#[test]
fn known_ops_and_attrs_validate() {
    let module = Module::new(vec![
        Operation::new("diagram.document")
            .with_attr("kind", Attr::str("dot"))
            .with_result(1, Type::new("diagram.document")),
    ]);
    validate_generic_module(&module).expect("valid");
    let text = print_generic(&module);
    let parsed = parse_generic_checked(&text).expect("checked parse");
    assert_eq!(print_generic(&parsed), text);
}

#[test]
fn unknown_op_or_attribute_fails_closed() {
    let module = Module::new(vec![Operation::new("vendor.unknown")]);
    assert!(validate_generic_module(&module).is_err());
    let mut op = Operation::new("diagram.document");
    op.attrs.insert("kind".into(), drawing_ir::Attr::str("dot"));
    op.attrs
        .insert("not_a_column".into(), drawing_ir::Attr::str("x"));
    assert!(validate_generic_module(&Module::new(vec![op])).is_err());
}
