//! T-023: canonical text printer uses the generated op-name table.

use drawing_ir::{Module, Operation, print_generic};

#[test]
fn known_ops_print_their_generated_canonical_name() {
    let module = Module::new(vec![Operation::new("diagram.document")]);
    let text = print_generic(&module);
    assert!(text.contains("\"diagram.document\""));
}

#[test]
fn unknown_extension_ops_are_preserved_verbatim() {
    let module = Module::new(vec![Operation::new("vendor.custom.op")]);
    let text = print_generic(&module);
    assert!(text.contains("\"vendor.custom.op\""));
}
