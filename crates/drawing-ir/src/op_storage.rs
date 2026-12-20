//! Generated typed-storage accessors for operation attributes (T-021/T-023).
//!
//! Every op's storage columns come from `schema_gen::op_storage(name)`; this
//! module turns them into a chunk record.  Scalar kinds (`i64`, `f64`,
//! `bool`) are stored in native fixed-width columns; string/enum/struct/list
//! values use the symbol table with their canonical textual form, which the
//! canonical parser reads back exactly.  A presence bitmask distinguishes an
//! absent optional attribute from its zero value.

use crate::ir::{
    Chunk, ChunkBuilder, ChunkError, ChunkKind, ChunkRef, ColumnSpec, ColumnType, SymbolTable,
};
use crate::model::{Attr, Operation};
use crate::schema_gen;
use crate::text::{parse_attr_canonical, print_attr_canonical};
use std::collections::BTreeMap;

const PRESENT: &str = "present";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StorageError {
    Chunk(ChunkError),
    UnknownOp(String),
    BadAttribute(String),
    TooManyColumns,
}

impl From<ChunkError> for StorageError {
    fn from(error: ChunkError) -> Self {
        StorageError::Chunk(error)
    }
}

impl std::fmt::Display for StorageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StorageError::Chunk(error) => write!(f, "chunk error: {error}"),
            StorageError::UnknownOp(op) => write!(f, "no generated storage for op '{op}'"),
            StorageError::BadAttribute(message) => write!(f, "{message}"),
            StorageError::TooManyColumns => write!(f, "op has more than 64 storage columns"),
        }
    }
}

impl std::error::Error for StorageError {}

fn column_type(kind: &str) -> ColumnType {
    match kind {
        "i64" => ColumnType::I64,
        "f64" => ColumnType::F64,
        "bool" => ColumnType::Bool,
        _ => ColumnType::Symbol,
    }
}

/// Build the chunk column spec for one op kind (presence mask first).
pub fn op_column_spec(op_name: &str) -> Result<Vec<ColumnSpec>, StorageError> {
    let columns = schema_gen::op_storage(op_name)
        .ok_or_else(|| StorageError::UnknownOp(op_name.to_string()))?;
    if columns.len() > 63 {
        return Err(StorageError::TooManyColumns);
    }
    let mut spec = Vec::with_capacity(columns.len() + 1);
    spec.push(ColumnSpec::new(PRESENT, ColumnType::U64));
    for column in columns {
        // `ColumnSpec::name` is `&'static str`; generated names are static.
        let name: &'static str = schema_gen::op_storage(op_name)
            .and_then(|cols| cols.iter().find(|c| c.name == column.name))
            .map(|c| c.name)
            .ok_or_else(|| StorageError::BadAttribute(column.name.to_string()))?;
        spec.push(ColumnSpec::new(name, column_type(column.kind)));
    }
    Ok(spec)
}

/// Encode one operation's attributes as a single-row chunk of its op kind.
pub fn encode_operation(op: &Operation, symbols: &mut SymbolTable) -> Result<Chunk, StorageError> {
    encode_operations(&op.name, std::slice::from_ref(op), symbols)
}

/// Encode many operations of one kind into one multi-row chunk.
pub fn encode_operations(
    op_name: &str,
    ops: &[Operation],
    symbols: &mut SymbolTable,
) -> Result<Chunk, StorageError> {
    let columns = schema_gen::op_storage(op_name)
        .ok_or_else(|| StorageError::UnknownOp(op_name.to_string()))?;
    let spec = op_column_spec(op_name)?;
    let mut builder = ChunkBuilder::new(ChunkKind::Attribute, &spec);
    for op in ops {
        if op.name != op_name {
            return Err(StorageError::BadAttribute(format!(
                "expected op '{op_name}', got '{}'",
                op.name
            )));
        }
        write_row(&mut builder, op, columns, symbols)?;
    }
    Ok(builder.finish()?)
}

fn write_row(
    builder: &mut ChunkBuilder,
    op: &Operation,
    columns: &[schema_gen::StorageColumnInfo],
    symbols: &mut SymbolTable,
) -> Result<(), StorageError> {
    builder.begin_row()?;
    let mut present = 0u64;
    for (index, column) in columns.iter().enumerate() {
        let Some(value) = op.attrs.get(column.name) else {
            continue;
        };
        present |= 1u64 << index;
        match column.kind {
            "i64" => match value {
                Attr::Int(v) => builder.set_i64(column.name, *v)?,
                other => {
                    return Err(StorageError::BadAttribute(format!(
                        "{}: column '{}' expects i64, got {other:?}",
                        op.name, column.name
                    )));
                }
            },
            "f64" => match value {
                Attr::Float(v) => builder.set_f64(column.name, *v)?,
                other => {
                    return Err(StorageError::BadAttribute(format!(
                        "{}: column '{}' expects f64, got {other:?}",
                        op.name, column.name
                    )));
                }
            },
            "bool" => match value {
                Attr::Bool(v) => builder.set_bool(column.name, *v)?,
                other => {
                    return Err(StorageError::BadAttribute(format!(
                        "{}: column '{}' expects bool, got {other:?}",
                        op.name, column.name
                    )));
                }
            },
            _ => {
                let text = print_attr_canonical(value);
                builder.set_symbol(column.name, symbols.intern(&text))?;
            }
        }
    }
    for key in op.attrs.keys() {
        if !columns.iter().any(|column| column.name == key.as_str()) {
            return Err(StorageError::BadAttribute(format!(
                "{}: attribute '{}' has no generated storage column",
                op.name, key
            )));
        }
    }
    builder.set_u64(PRESENT, present)?;
    builder.end_row()?;
    Ok(())
}

/// Decode a single-row chunk produced by [`encode_operation`].
pub fn decode_operation(
    op_name: &str,
    chunk: &ChunkRef<'_>,
    symbols: &SymbolTable,
) -> Result<Operation, StorageError> {
    let mut ops = decode_operations(op_name, chunk, symbols)?;
    if ops.len() != 1 {
        return Err(StorageError::BadAttribute(format!(
            "{op_name}: expected 1 record, got {}",
            ops.len()
        )));
    }
    Ok(ops.remove(0))
}

/// Decode a multi-row operation chunk.
pub fn decode_operations(
    op_name: &str,
    chunk: &ChunkRef<'_>,
    symbols: &SymbolTable,
) -> Result<Vec<Operation>, StorageError> {
    let columns = schema_gen::op_storage(op_name)
        .ok_or_else(|| StorageError::UnknownOp(op_name.to_string()))?;
    let mut ops = Vec::with_capacity(chunk.records() as usize);
    for row in 0..chunk.records() {
        ops.push(read_row(op_name, columns, chunk, row, symbols)?);
    }
    Ok(ops)
}

fn read_row(
    op_name: &str,
    columns: &[schema_gen::StorageColumnInfo],
    chunk: &ChunkRef<'_>,
    row: u32,
    symbols: &SymbolTable,
) -> Result<Operation, StorageError> {
    let present = chunk.u64_at(PRESENT, row)?;
    let mut op = Operation::new(op_name);
    let mut attrs = BTreeMap::new();
    for (index, column) in columns.iter().enumerate() {
        if present & (1u64 << index) == 0 {
            continue;
        }
        let value = match column.kind {
            "i64" => Attr::Int(chunk.i64_at(column.name, row)?),
            "f64" => Attr::Float(chunk.f64_at(column.name, row)?),
            "bool" => Attr::Bool(chunk.bool_at(column.name, row)?),
            _ => {
                let symbol = chunk.symbol_at(column.name, row)?;
                let text = symbols.resolve(symbol).ok_or_else(|| {
                    StorageError::BadAttribute(format!("unknown symbol {symbol:?}"))
                })?;
                parse_attr_canonical(text).map_err(|error| {
                    StorageError::BadAttribute(format!("{}: {error}", column.name))
                })?
            }
        };
        attrs.insert(column.name.to_string(), value);
    }
    op.attrs = attrs;
    Ok(op)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::print_attr_canonical;

    fn node_operation() -> Operation {
        let mut op = Operation::new("diagram.node");
        op.attrs.insert("id".into(), Attr::str("n1"));
        op.attrs.insert("label".into(), Attr::str("hello"));
        op.attrs.insert(
            "size".into(),
            Attr::Dict(BTreeMap::from([
                ("width".to_string(), Attr::Float(10.0)),
                ("height".to_string(), Attr::Float(20.0)),
            ])),
        );
        op.attrs.insert(
            "geometry".into(),
            Attr::Dict(BTreeMap::from([
                ("shape".to_string(), Attr::str("box")),
                ("x".to_string(), Attr::Float(1.5)),
            ])),
        );
        op
    }

    #[test]
    fn diagram_node_attributes_roundtrip_through_generated_columns() {
        let mut symbols = SymbolTable::new();
        let op = node_operation();
        let chunk = encode_operation(&op, &mut symbols).expect("encode");
        let decoded = decode_operation("diagram.node", &chunk.view(), &symbols).expect("decode");
        assert_eq!(decoded.attrs, op.attrs);
        assert_eq!(
            print_attr_canonical(&Attr::Dict(decoded.attrs.clone())),
            print_attr_canonical(&Attr::Dict(op.attrs.clone()))
        );
    }

    #[test]
    fn optional_absent_attributes_stay_absent() {
        let mut symbols = SymbolTable::new();
        let mut op = Operation::new("diagram.node");
        op.attrs.insert("id".into(), Attr::str("n1"));
        let chunk = encode_operation(&op, &mut symbols).expect("encode");
        let decoded = decode_operation("diagram.node", &chunk.view(), &symbols).expect("decode");
        assert_eq!(decoded.attrs.len(), 1);
        assert!(decoded.attrs.contains_key("id"));
    }

    #[test]
    fn scalar_columns_are_native_and_lists_are_canonical() {
        let mut symbols = SymbolTable::new();
        let mut op = Operation::new("diagram.node");
        op.attrs.insert("id".into(), Attr::str("n1"));
        op.attrs.insert(
            "ports".into(),
            Attr::Array(vec![Attr::Float(1.0), Attr::Float(2.0)]),
        );
        let chunk = encode_operation(&op, &mut symbols).expect("encode");
        let view = chunk.view();
        assert_eq!(
            view.columns().find(|(name, _)| *name == "id").unwrap().1,
            ColumnType::Symbol
        );
        let decoded = decode_operation("diagram.node", &view, &symbols).expect("decode");
        assert_eq!(
            decoded.attrs.get("record_rects"),
            op.attrs.get("record_rects")
        );
    }

    #[test]
    fn unknown_op_fails_closed() {
        let mut symbols = SymbolTable::new();
        let op = Operation::new("vendor.unknown");
        assert!(matches!(
            encode_operation(&op, &mut symbols),
            Err(StorageError::UnknownOp(_))
        ));
    }
    #[test]
    fn multi_record_chunk_roundtrips_and_keeps_optional_presence_per_row() {
        let mut symbols = SymbolTable::new();
        let mut ops = Vec::new();
        for i in 0..3 {
            let mut op = Operation::new("diagram.node");
            op.attrs.insert("id".into(), Attr::str(format!("n{i}")));
            if i != 1 {
                op.attrs.insert("label".into(), Attr::str(format!("L{i}")));
            }
            ops.push(op);
        }
        let chunk = encode_operations("diagram.node", &ops, &mut symbols).expect("encode");
        assert_eq!(chunk.records(), 3);
        let decoded = decode_operations("diagram.node", &chunk.view(), &symbols).expect("decode");
        assert_eq!(decoded, ops);
        assert!(!decoded[1].attrs.contains_key("label"));
    }
}
