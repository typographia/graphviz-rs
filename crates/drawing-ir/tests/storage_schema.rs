//! T-021: generated typed-storage column schema is closed and complete.

use drawing_ir::schema_gen::{OP_STORAGE, OPS, op_attr, op_storage};

#[test]
fn every_op_has_generated_storage_columns() {
    assert_eq!(OP_STORAGE.len(), OPS.len());
    for op in OPS {
        let columns = op_storage(op.name).unwrap_or_else(|| panic!("no storage for {}", op.name));
        assert_eq!(columns.len(), op.attrs.len(), "{}", op.name);
        for (column, attr) in columns.iter().zip(op.attrs) {
            assert_eq!(column.name, attr.name);
            assert_eq!(column.kind, attr.kind);
            assert_eq!(column.optional, attr.optional);
        }
    }
    assert!(op_storage("not.an.op").is_none());
    for op in OPS {
        for column in op_storage(op.name).unwrap() {
            let found = op_attr(op.name, column.name).expect("sorted attr lookup");
            assert_eq!(found.name, column.name);
            assert_eq!(found.kind, column.kind);
        }
        assert!(op_attr(op.name, "not_an_attr").is_none());
    }
}

#[test]
fn storage_columns_cover_scalar_and_dense_kinds() {
    let node = op_storage("diagram.node").expect("diagram.node");
    assert!(node.iter().any(|c| c.name == "id" && c.kind == "str"));
    assert!(node.iter().any(|c| c.name == "size" && c.kind == "size"));
    let geom = op_storage("layout.node").expect("layout.node");
    assert!(geom.iter().any(|c| c.kind == "f64"));
    let draw = op_storage("draw.path").expect("draw.path");
    assert!(draw.iter().any(|c| c.name == "d" && c.kind == "str"));
}
