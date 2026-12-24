//! T-021: generated typed-storage column schema is closed and complete.

use drawing_ir::ir::{ChunkBuilder, ChunkKind, ColumnType, SymbolId};
use drawing_ir::schema_gen::{
    ATTRS, OPS, StorageKind, attr_type, op_attr, op_storage, record_chunk_kind, record_columns,
};

#[test]
fn every_op_has_generated_storage_columns() {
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
    assert!(draw.iter().any(|c| c.name == "d" && c.kind == "path_data"));
}

#[test]
fn generated_hash_lookups_cover_every_schema_entry() {
    for op in OPS {
        let columns = op_storage(op.name).unwrap();
        assert_eq!(
            op.required_attrs,
            columns
                .iter()
                .filter(|column| !column.optional)
                .map(|column| column.name)
                .collect::<Vec<_>>()
                .as_slice()
        );
        for column in columns {
            let found = (op.attr_lookup)(column.name).expect("generated attr lookup");
            assert_eq!(found.name, column.name);
            assert_eq!(found.kind, column.kind);
            assert_eq!(found.attr_type.is_some(), attr_type(column.kind).is_some());
        }
        assert!((op.attr_lookup)("__missing_attr__").is_none());
    }
    for attr in ATTRS {
        for key in attr.keys {
            let found = (attr.key_lookup)(key.name).expect("generated key lookup");
            assert_eq!(found.name, key.name);
            assert_eq!(found.kind, key.kind);
            assert_eq!(found.required, key.required);
        }
        assert!((attr.key_lookup)("__missing_key__").is_none());
    }
}

#[test]
fn storage_columns_are_sorted_and_typed() {
    for op in OPS {
        let columns = op_storage(op.name).unwrap();
        assert!(
            columns.windows(2).all(|pair| pair[0].name < pair[1].name),
            "{} storage columns are sorted for binary search",
            op.name
        );
    }
    let node = op_storage("diagram.node").unwrap();
    let id = node.iter().find(|c| c.name == "id").unwrap();
    assert_eq!(id.storage, StorageKind::Str);
    let layout_node = op_storage("layout.node").unwrap();
    let x = layout_node.iter().find(|c| c.name == "x").unwrap();
    assert_eq!(x.storage, StorageKind::F64);
    let draw_path = op_storage("draw.path").unwrap();
    let d = draw_path.iter().find(|c| c.name == "d").unwrap();
    assert_eq!(d.storage, StorageKind::Complex);
}

#[test]
fn generated_record_accessors_roundtrip() {
    let columns = record_columns("operation").expect("operation record layout");
    let kind = record_chunk_kind("operation").expect("operation record chunk kind");
    assert_eq!(kind, ChunkKind::Element);
    assert_eq!(columns.iter().filter(|c| c.name == "flat_count").count(), 1);
    assert!(record_columns("not_a_record").is_none());
    assert!(record_chunk_kind("not_a_record").is_none());

    let mut builder = ChunkBuilder::new(kind, columns);
    builder.begin_row().unwrap();
    builder.set_operation_record_name(SymbolId(7)).unwrap();
    builder.set_operation_record_span_file(SymbolId(3)).unwrap();
    builder.set_operation_record_span_line(11).unwrap();
    builder.set_operation_record_span_col(5).unwrap();
    builder.set_operation_record_has_span(true).unwrap();
    builder.set_operation_record_operand_start(1).unwrap();
    builder.set_operation_record_operand_count(2).unwrap();
    builder.set_operation_record_operand_type_count(2).unwrap();
    builder.set_operation_record_result_start(4).unwrap();
    builder.set_operation_record_result_count(1).unwrap();
    builder.set_operation_record_attr_start(6).unwrap();
    builder.set_operation_record_attr_count(3).unwrap();
    builder.set_operation_record_region_start(9).unwrap();
    builder.set_operation_record_region_count(1).unwrap();
    builder.set_operation_record_successor_count(0).unwrap();
    builder.set_operation_record_flat_count(1).unwrap();
    builder.end_row().unwrap();
    let chunk = builder.finish().unwrap();
    let view = chunk.view();
    assert_eq!(view.operation_record_name(0).unwrap(), SymbolId(7));
    assert_eq!(view.operation_record_span_line(0).unwrap(), 11);
    assert!(view.operation_record_has_span(0).unwrap());
    assert_eq!(view.operation_record_attr_count(0).unwrap(), 3);
    assert_eq!(view.operation_record_flat_count(0).unwrap(), 1);
    assert_eq!(
        view.columns()
            .find(|(name, _)| *name == "flat_count")
            .unwrap()
            .1,
        ColumnType::U32
    );
}

#[test]
fn generated_whole_record_accessors_roundtrip() {
    use drawing_ir::schema_gen::{
        OPERATION_RECORD_ATTR_COUNT_COL, OPERATION_RECORD_FLAT_COUNT_COL,
        OPERATION_RECORD_HAS_SPAN_COL, OPERATION_RECORD_NAME_COL, OperationRecord,
        REGION_RECORD_FLAT_COUNT_COL, REGION_RECORD_START_COL, RegionRecord,
    };

    let operation = OperationRecord {
        name: SymbolId(9),
        span_file: SymbolId(4),
        span_line: 17,
        span_col: 3,
        has_span: true,
        operand_start: 1,
        operand_count: 2,
        operand_type_start: 5,
        operand_type_count: 2,
        result_start: 8,
        result_count: 1,
        attr_start: 11,
        attr_count: 6,
        region_start: 13,
        region_count: 1,
        successor_start: 0,
        successor_count: 0,
        flat_count: 4,
    };
    let region = RegionRecord {
        start: 13,
        flat_count: 2,
    };
    assert_eq!(OPERATION_RECORD_NAME_COL, 0);
    assert_eq!(OPERATION_RECORD_HAS_SPAN_COL, 4);
    assert_eq!(OPERATION_RECORD_ATTR_COUNT_COL, 12);
    assert_eq!(OPERATION_RECORD_FLAT_COUNT_COL, 17);
    assert_eq!(REGION_RECORD_START_COL, 0);
    assert_eq!(REGION_RECORD_FLAT_COUNT_COL, 1);

    let mut builder = ChunkBuilder::new(
        ChunkKind::Element,
        drawing_ir::schema_gen::OPERATION_RECORD_COLUMNS,
    );
    builder.begin_row().unwrap();
    builder.set_operation_record(&operation).unwrap();
    builder.end_row().unwrap();
    let chunk = builder.finish().unwrap();
    assert_eq!(chunk.view().operation_record(0).unwrap(), operation);

    let mut builder = ChunkBuilder::new(
        ChunkKind::Element,
        drawing_ir::schema_gen::REGION_RECORD_COLUMNS,
    );
    builder.begin_row().unwrap();
    builder.set_region_record(&region).unwrap();
    builder.end_row().unwrap();
    let chunk = builder.finish().unwrap();
    assert_eq!(chunk.view().region_record(0).unwrap(), region);

    let mut builder = ChunkBuilder::new(
        ChunkKind::Element,
        drawing_ir::schema_gen::VALUE_RECORD_COLUMNS,
    );
    assert!(builder.set_value_record_value(7).is_err());
    builder.begin_row().unwrap();
    assert!(builder.set_u8_col(0, 1).is_err());
    builder.set_value_record_value(7).unwrap();
    builder.end_row().unwrap();
    assert!(builder.set_value_record_value(8).is_err());
}

#[test]
fn generated_key_kinds_cover_every_declared_key_schema() {
    use drawing_ir::schema_gen::{ATTRS, KeyKind, Shape};
    for attr in ATTRS {
        for key in attr.keys {
            let matches_kind = match key.kind_code {
                KeyKind::Str => key.kind == "str",
                KeyKind::Bytes => key.kind == "bytes",
                KeyKind::Bool => key.kind == "bool",
                KeyKind::I64 => key.kind == "i64",
                KeyKind::F64 => key.kind == "f64",
                KeyKind::List => key.kind == "list",
                KeyKind::Dict => key.kind == "dict",
                KeyKind::Any => key.kind == "any",
                KeyKind::ListInner => key.kind.starts_with("list<"),
                KeyKind::EnumAttr => {
                    let resolved = ATTRS
                        .get(usize::from(key.enum_index))
                        .expect("enum index points into ATTRS");
                    resolved.name == key.kind && resolved.shape == Shape::Enum
                }
                KeyKind::Other => true,
            };
            assert!(
                matches_kind,
                "{} key {} kind {} has wrong generated kind code",
                attr.name, key.name, key.kind
            );
            if !matches!(key.kind_code, KeyKind::EnumAttr) {
                assert_eq!(key.enum_index, u16::MAX);
            }
        }
    }
}
