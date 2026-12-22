//! T-020: generated closed interned-id enums are complete and reversible.

use drawing_ir::schema_gen::{ATTR_KEY_NAMES, OP_KIND_NAMES, TYPE_NAMES};

#[test]
fn op_kind_ids_roundtrip_by_name() {
    assert_eq!(OP_KIND_NAMES.len(), 113);
    for name in &OP_KIND_NAMES[1..] {
        let id = drawing_ir::schema_gen::OpKindId::from_name(name).expect("op kind id");
        assert_eq!(id.name(), Some(*name));
        assert_eq!(drawing_ir::schema_gen::OpKindId::from_u16(id.as_u16()), id);
        assert_ne!(id.as_u16(), 0);
    }
    assert_eq!(
        drawing_ir::schema_gen::OpKindId::from_name("not.an.op"),
        None
    );
    assert_eq!(
        drawing_ir::schema_gen::OpKindId::from_u16(0),
        drawing_ir::schema_gen::OpKindId::Unknown
    );
}

#[test]
fn attribute_key_and_type_ids_roundtrip_by_name() {
    for name in &ATTR_KEY_NAMES[1..] {
        let id = drawing_ir::schema_gen::AttrKeyId::from_name(name).expect("attr key id");
        assert_eq!(id.name(), Some(*name));
    }
    for name in &TYPE_NAMES[1..] {
        let id = drawing_ir::schema_gen::TypeId::from_name(name).expect("type id");
        assert_eq!(id.name(), Some(*name));
    }
    assert!(
        drawing_ir::schema_gen::AttrKeyId::from_name("label").is_some(),
        "label is used by diagram ops"
    );
    assert!(
        drawing_ir::schema_gen::TypeId::from_name("diagram.node").is_some(),
        "diagram.node is a declared type"
    );
}
