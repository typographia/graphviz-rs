//! Generated typed-storage accessors for operation attributes (T-021/T-023).
//!
//! Every op's storage columns come from `schema_gen::op_storage(name)`; this
//! module turns them into a chunk record.  Scalar kinds (`i64`, `f64`,
//! `bool`) are stored in native fixed-width columns; string/enum/struct/list
//! values use the symbol table with their canonical textual form, which the
//! canonical parser reads back exactly.  A presence bitmask distinguishes an
//! absent optional attribute from its zero value.

use crate::dense::{DenseBytes, DenseF64, DenseI64, DenseU32};
use crate::ir::{
    Chunk, ChunkBuilder, ChunkError, ChunkKind, ChunkRef, ColumnSpec, ColumnType, SymbolTable,
};
use crate::model::{Attr, Operation};
use crate::schema_gen::{self, StorageColumnInfo, StorageKind};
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
            StorageError::TooManyColumns => write!(f, "op has more than 63 storage columns"),
        }
    }
}

impl std::error::Error for StorageError {}

fn column_type(storage: StorageKind) -> ColumnType {
    match storage {
        StorageKind::I64 => ColumnType::I64,
        StorageKind::F64 => ColumnType::F64,
        StorageKind::Bool => ColumnType::Bool,
        _ => ColumnType::Symbol,
    }
}

/// Column spec for one per-element append patch row (T-017): element id,
/// op name, presence mask, then the generated op storage columns.
pub fn patch_column_spec(op_name: &str) -> Result<Vec<ColumnSpec>, StorageError> {
    let columns = schema_gen::op_storage(op_name)
        .ok_or_else(|| StorageError::UnknownOp(op_name.to_string()))?;
    if columns.len() > 63 {
        return Err(StorageError::TooManyColumns);
    }
    let mut spec = Vec::with_capacity(columns.len() + 4);
    spec.push(ColumnSpec::new("element", ColumnType::U64));
    spec.push(ColumnSpec::new("op", ColumnType::Symbol));
    spec.push(ColumnSpec::new(PRESENT, ColumnType::U64));
    for column in columns {
        spec.push(ColumnSpec::new(column.name, column_type(column.storage)));
    }
    spec.push(ColumnSpec::new("extra", ColumnType::Symbol));
    Ok(spec)
}

/// Encode one element's operation attributes as an append-only patch chunk
/// (T-017).  The transformed op name is stored alongside its typed columns.
pub fn encode_patch(
    element: u64,
    op: &Operation,
    symbols: &mut SymbolTable,
) -> Result<Chunk, StorageError> {
    let columns =
        schema_gen::op_storage(&op.name).ok_or_else(|| StorageError::UnknownOp(op.name.clone()))?;
    if columns.len() > 63 {
        return Err(StorageError::TooManyColumns);
    }
    let mut spec = Vec::with_capacity(columns.len() + 4);
    spec.push(ColumnSpec::new("element", ColumnType::U64));
    spec.push(ColumnSpec::new("op", ColumnType::Symbol));
    spec.push(ColumnSpec::new(PRESENT, ColumnType::U64));
    for column in columns {
        if op.attrs.contains_key(column.name) {
            spec.push(ColumnSpec::new(column.name, column_type(column.storage)));
        }
    }
    spec.push(ColumnSpec::new("extra", ColumnType::Symbol));
    let mut builder = ChunkBuilder::new(ChunkKind::ElementPatch, &spec);
    builder.begin_row()?;
    builder.set_u64("element", element)?;
    builder.set_symbol("op", symbols.intern(&op.name))?;
    let mut present = 0u64;
    let mut extra = BTreeMap::new();
    for (index, column) in columns.iter().enumerate() {
        let Some(value) = op.attrs.get(column.name) else {
            continue;
        };
        present |= 1u64 << index;
        write_cell(&mut builder, op, column, value, symbols)?;
    }
    for (key, value) in &op.attrs {
        if !columns.iter().any(|column| column.name == key.as_str()) {
            extra.insert(key.clone(), value.clone());
        }
    }
    let extra_text = print_attr_canonical(&Attr::Dict(extra));
    builder.set_symbol("extra", symbols.intern(&extra_text))?;
    builder.set_u64(PRESENT, present)?;
    builder.end_row()?;
    Ok(builder.finish()?)
}

/// Decode one row of an append-only patch chunk.
pub fn decode_patch(
    chunk: &ChunkRef<'_>,
    row: u32,
    symbols: &SymbolTable,
) -> Result<(u64, String, BTreeMap<String, Attr>), StorageError> {
    let element = chunk.u64_at("element", row)?;
    let op_symbol = chunk.symbol_at("op", row)?;
    let op_name = symbols
        .resolve(op_symbol)
        .ok_or_else(|| StorageError::BadAttribute(format!("unknown symbol {op_symbol:?}")))?
        .to_string();
    let columns =
        schema_gen::op_storage(&op_name).ok_or_else(|| StorageError::UnknownOp(op_name.clone()))?;
    let present = chunk.u64_at(PRESENT, row)?;
    let mut attrs = BTreeMap::new();
    for (index, column) in columns.iter().enumerate() {
        if present & (1u64 << index) == 0 {
            continue;
        }
        attrs.insert(
            column.name.to_string(),
            read_cell(&op_name, column, chunk, row, symbols)?,
        );
    }
    let extra_symbol = chunk.symbol_at("extra", row)?;
    let extra_text = symbols
        .resolve(extra_symbol)
        .ok_or_else(|| StorageError::BadAttribute(format!("unknown symbol {extra_symbol:?}")))?;
    let Attr::Dict(extra) = parse_attr_canonical(extra_text)
        .map_err(|error| StorageError::BadAttribute(format!("extra: {error}")))?
    else {
        return Err(StorageError::BadAttribute(
            "patch extra payload must be a dict".into(),
        ));
    };
    attrs.extend(extra);
    Ok((element, op_name, attrs))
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
        spec.push(ColumnSpec::new(column.name, column_type(column.storage)));
    }
    Ok(spec)
}

fn field_error(op_name: &str, column: &StorageColumnInfo, value: &Attr) -> StorageError {
    StorageError::BadAttribute(format!(
        "{op_name}: column '{}' expects {}, got {value:?}",
        column.name, column.kind
    ))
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
    columns: &[StorageColumnInfo],
    symbols: &mut SymbolTable,
) -> Result<(), StorageError> {
    builder.begin_row()?;
    let mut present = 0u64;
    for (index, column) in columns.iter().enumerate() {
        let Some(value) = op.attrs.get(column.name) else {
            continue;
        };
        present |= 1u64 << index;
        write_cell(builder, op, column, value, symbols)?;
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

fn write_cell(
    builder: &mut ChunkBuilder,
    op: &Operation,
    column: &StorageColumnInfo,
    value: &Attr,
    symbols: &mut SymbolTable,
) -> Result<(), StorageError> {
    match column.storage {
        StorageKind::I64 => match value {
            Attr::Int(v) => builder.set_i64(column.name, *v)?,
            other => return Err(field_error(&op.name, column, other)),
        },
        StorageKind::F64 => match value {
            Attr::Float(v) => builder.set_f64(column.name, *v)?,
            other => return Err(field_error(&op.name, column, other)),
        },
        StorageKind::Bool => match value {
            Attr::Bool(v) => builder.set_bool(column.name, *v)?,
            other => return Err(field_error(&op.name, column, other)),
        },
        _ => {
            let text = print_attr_canonical(value);
            builder.set_symbol(column.name, symbols.intern(&text))?;
        }
    }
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
    columns: &[StorageColumnInfo],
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
        let value = read_cell(op_name, column, chunk, row, symbols)?;
        attrs.insert(column.name.to_string(), value);
    }
    op.attrs = attrs;
    Ok(op)
}

fn read_cell(
    op_name: &str,
    column: &StorageColumnInfo,
    chunk: &ChunkRef<'_>,
    row: u32,
    symbols: &SymbolTable,
) -> Result<Attr, StorageError> {
    let _ = op_name;
    Ok(match column.storage {
        StorageKind::I64 => Attr::Int(chunk.i64_at(column.name, row)?),
        StorageKind::F64 => Attr::Float(chunk.f64_at(column.name, row)?),
        StorageKind::Bool => Attr::Bool(chunk.bool_at(column.name, row)?),
        _ => {
            let symbol = chunk.symbol_at(column.name, row)?;
            let text = symbols
                .resolve(symbol)
                .ok_or_else(|| StorageError::BadAttribute(format!("unknown symbol {symbol:?}")))?;
            parse_attr_canonical(text)
                .map_err(|error| StorageError::BadAttribute(format!("{}: {error}", column.name)))?
        }
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DenseArrayPlan {
    F64,
    I64,
    U32,
    Bool,
}

#[derive(Clone, Debug)]
pub enum DenseArrayValues {
    F64(DenseF64),
    I64(DenseI64),
    U32(DenseU32),
    Bool(DenseBytes),
}

impl DenseArrayValues {
    pub fn len(&self) -> usize {
        match self {
            DenseArrayValues::F64(values) => values.len(),
            DenseArrayValues::I64(values) => values.len(),
            DenseArrayValues::U32(values) => values.len(),
            DenseArrayValues::Bool(values) => values.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn slice_attr(&self, start: usize, end: usize) -> Result<Attr, StorageError> {
        let items = match self {
            DenseArrayValues::F64(values) => values
                .as_slice()
                .get(start..end)
                .ok_or_else(|| StorageError::BadAttribute("dense f64 offsets out of range".into()))?
                .iter()
                .map(|&v| Attr::Float(v))
                .collect(),
            DenseArrayValues::I64(values) => values
                .as_slice()
                .get(start..end)
                .ok_or_else(|| StorageError::BadAttribute("dense i64 offsets out of range".into()))?
                .iter()
                .map(|&v| Attr::Int(v))
                .collect(),
            DenseArrayValues::U32(values) => values
                .as_slice()
                .get(start..end)
                .ok_or_else(|| StorageError::BadAttribute("dense u32 offsets out of range".into()))?
                .iter()
                .map(|&v| Attr::Int(i64::from(v)))
                .collect(),
            DenseArrayValues::Bool(values) => values
                .as_slice()
                .get(start..end)
                .ok_or_else(|| {
                    StorageError::BadAttribute("dense bool offsets out of range".into())
                })?
                .iter()
                .map(|&v| Attr::Bool(v != 0))
                .collect(),
        };
        Ok(Attr::Array(items))
    }
}

/// One numeric array column encoded with a dense typed value array and a
/// dense `u32` offset table (one offset per operation row plus the end).
#[derive(Clone, Debug)]
pub struct DenseArrayColumn {
    pub column: &'static str,
    pub offsets: DenseU32,
    pub values: DenseArrayValues,
}

/// Typed operation storage: the fixed main row chunk plus side dense array
/// columns for homogeneous numeric list attributes (T-021).
#[derive(Clone, Debug)]
pub struct OperationStorage {
    pub rows: Chunk,
    pub dense: Vec<DenseArrayColumn>,
}

impl OperationStorage {
    pub fn rows(&self) -> u32 {
        self.rows.records()
    }

    pub fn dense_column(&self, column: &str) -> Option<&DenseArrayColumn> {
        self.dense.iter().find(|entry| entry.column == column)
    }
}

fn dense_eligible(storage: StorageKind) -> bool {
    matches!(
        storage,
        StorageKind::Array | StorageKind::Any | StorageKind::Dict | StorageKind::Complex
    )
}

fn plan_dense_column(ops: &[Operation], column: &str) -> Option<DenseArrayPlan> {
    let mut present = false;
    let mut all_float = true;
    let mut all_int = true;
    let mut all_bool = true;
    let mut all_nonnegative_u32 = true;
    for op in ops {
        let Some(value) = op.attrs.get(column) else {
            continue;
        };
        present = true;
        let Attr::Array(items) = value else {
            return None;
        };
        for item in items {
            match item {
                Attr::Float(_) => {
                    all_int = false;
                    all_bool = false;
                }
                Attr::Int(value) => {
                    all_float = false;
                    all_bool = false;
                    if *value < 0 || *value > i64::from(u32::MAX) {
                        all_nonnegative_u32 = false;
                    }
                }
                Attr::Bool(_) => {
                    all_float = false;
                    all_int = false;
                }
                _ => return None,
            }
        }
    }
    if !present {
        return None;
    }
    if all_float {
        Some(DenseArrayPlan::F64)
    } else if all_int {
        Some(if all_nonnegative_u32 {
            DenseArrayPlan::U32
        } else {
            DenseArrayPlan::I64
        })
    } else if all_bool {
        Some(DenseArrayPlan::Bool)
    } else {
        None
    }
}

fn build_dense_column(
    column: &StorageColumnInfo,
    plan: DenseArrayPlan,
    ops: &[Operation],
) -> Result<DenseArrayColumn, StorageError> {
    let mut offsets = Vec::with_capacity(ops.len() + 1);
    offsets.push(0u32);
    let mut values = match plan {
        DenseArrayPlan::F64 => DenseArrayValues::F64(DenseF64::new(Vec::new())),
        DenseArrayPlan::I64 => DenseArrayValues::I64(DenseI64::new(Vec::new())),
        DenseArrayPlan::U32 => DenseArrayValues::U32(DenseU32::new(Vec::new())),
        DenseArrayPlan::Bool => DenseArrayValues::Bool(DenseBytes::new(Vec::new())),
    };
    match &mut values {
        DenseArrayValues::F64(dense) => {
            let mut out = Vec::new();
            for op in ops {
                if let Some(Attr::Array(items)) = op.attrs.get(column.name) {
                    for item in items {
                        let Attr::Float(v) = item else {
                            return Err(field_error("op", column, item));
                        };
                        out.push(*v);
                    }
                }
                offsets.push(out.len() as u32);
            }
            *dense = DenseF64::new(out);
        }
        DenseArrayValues::I64(dense) => {
            let mut out = Vec::new();
            for op in ops {
                if let Some(Attr::Array(items)) = op.attrs.get(column.name) {
                    for item in items {
                        let Attr::Int(v) = item else {
                            return Err(field_error("op", column, item));
                        };
                        out.push(*v);
                    }
                }
                offsets.push(out.len() as u32);
            }
            *dense = DenseI64::new(out);
        }
        DenseArrayValues::U32(dense) => {
            let mut out = Vec::new();
            for op in ops {
                if let Some(Attr::Array(items)) = op.attrs.get(column.name) {
                    for item in items {
                        let Attr::Int(v) = item else {
                            return Err(field_error("op", column, item));
                        };
                        out.push(*v as u32);
                    }
                }
                offsets.push(out.len() as u32);
            }
            *dense = DenseU32::new(out);
        }
        DenseArrayValues::Bool(dense) => {
            let mut out = Vec::new();
            for op in ops {
                if let Some(Attr::Array(items)) = op.attrs.get(column.name) {
                    for item in items {
                        let Attr::Bool(v) = item else {
                            return Err(field_error("op", column, item));
                        };
                        out.push(u8::from(*v));
                    }
                }
                offsets.push(out.len() as u32);
            }
            *dense = DenseBytes::new(out);
        }
    }
    Ok(DenseArrayColumn {
        column: column.name,
        offsets: DenseU32::new(offsets),
        values,
    })
}

/// Encode one operation with generated columns plus dense numeric-array side
/// columns (T-021).
pub fn encode_operation_storage(
    op: &Operation,
    symbols: &mut SymbolTable,
) -> Result<OperationStorage, StorageError> {
    encode_operations_storage(&op.name, std::slice::from_ref(op), symbols)
}

/// Encode many operations of one kind, using dense typed columns for
/// homogeneous numeric array attributes.
pub fn encode_operations_storage(
    op_name: &str,
    ops: &[Operation],
    symbols: &mut SymbolTable,
) -> Result<OperationStorage, StorageError> {
    let columns = schema_gen::op_storage(op_name)
        .ok_or_else(|| StorageError::UnknownOp(op_name.to_string()))?;
    if columns.len() > 63 {
        return Err(StorageError::TooManyColumns);
    }
    let mut plans = Vec::with_capacity(columns.len());
    for column in columns {
        let plan = if dense_eligible(column.storage) {
            plan_dense_column(ops, column.name)
        } else {
            None
        };
        plans.push(plan);
    }
    let mut dense = Vec::new();
    for (column, plan) in columns.iter().zip(plans.iter()) {
        if let Some(plan) = plan {
            dense.push(build_dense_column(column, *plan, ops)?);
        }
    }
    let mut spec = Vec::with_capacity(columns.len() + 1);
    spec.push(ColumnSpec::new(PRESENT, ColumnType::U64));
    for (column, plan) in columns.iter().zip(plans.iter()) {
        if plan.is_none() {
            spec.push(ColumnSpec::new(column.name, column_type(column.storage)));
        }
    }
    let mut builder = ChunkBuilder::new(ChunkKind::Attribute, &spec);
    for op in ops {
        if op.name != op_name {
            return Err(StorageError::BadAttribute(format!(
                "expected op '{op_name}', got '{}'",
                op.name
            )));
        }
        builder.begin_row()?;
        let mut present = 0u64;
        for (index, (column, plan)) in columns.iter().zip(plans.iter()).enumerate() {
            let Some(value) = op.attrs.get(column.name) else {
                continue;
            };
            present |= 1u64 << index;
            if plan.is_some() {
                continue;
            }
            write_cell(&mut builder, op, column, value, symbols)?;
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
    }
    Ok(OperationStorage {
        rows: builder.finish()?,
        dense,
    })
}

pub fn decode_operation_storage(
    op_name: &str,
    storage: &OperationStorage,
    symbols: &SymbolTable,
) -> Result<Operation, StorageError> {
    let mut ops = decode_operations_storage(op_name, storage, symbols)?;
    if ops.len() != 1 {
        return Err(StorageError::BadAttribute(format!(
            "{op_name}: expected 1 record, got {}",
            ops.len()
        )));
    }
    Ok(ops.remove(0))
}

pub fn decode_operations_storage(
    op_name: &str,
    storage: &OperationStorage,
    symbols: &SymbolTable,
) -> Result<Vec<Operation>, StorageError> {
    let columns = schema_gen::op_storage(op_name)
        .ok_or_else(|| StorageError::UnknownOp(op_name.to_string()))?;
    let chunk = storage.rows.view();
    let rows = chunk.records();
    for dense in &storage.dense {
        if dense.offsets.len() != rows as usize + 1 {
            return Err(StorageError::BadAttribute(format!(
                "dense column '{}' has {} offsets for {rows} rows",
                dense.column,
                dense.offsets.len()
            )));
        }
    }
    let mut ops = Vec::with_capacity(rows as usize);
    for row in 0..rows {
        let present = chunk.u64_at(PRESENT, row)?;
        let mut op = Operation::new(op_name);
        let mut attrs = BTreeMap::new();
        for (index, column) in columns.iter().enumerate() {
            if present & (1u64 << index) == 0 {
                continue;
            }
            let value = if let Some(dense) = storage.dense_column(column.name) {
                let start = dense.offsets.as_slice()[row as usize] as usize;
                let end = dense.offsets.as_slice()[row as usize + 1] as usize;
                dense.values.slice_attr(start, end)?
            } else {
                read_cell(op_name, column, &chunk, row, symbols)?
            };
            attrs.insert(column.name.to_string(), value);
        }
        op.attrs = attrs;
        ops.push(op);
    }
    Ok(ops)
}

/// Typed, schema-checked view over a generated operation row chunk.
pub struct OperationView<'a> {
    op_name: &'static str,
    columns: &'static [StorageColumnInfo],
    chunk: ChunkRef<'a>,
}

impl<'a> OperationView<'a> {
    pub fn new(op_name: &str, chunk: ChunkRef<'a>) -> Result<OperationView<'a>, StorageError> {
        let columns = schema_gen::op_storage(op_name)
            .ok_or_else(|| StorageError::UnknownOp(op_name.to_string()))?;
        let static_name = schema_gen::lookup(op_name)
            .map(|info| info.name)
            .ok_or_else(|| StorageError::UnknownOp(op_name.to_string()))?;
        Ok(OperationView {
            op_name: static_name,
            columns,
            chunk,
        })
    }

    pub fn op_name(&self) -> &'static str {
        self.op_name
    }

    pub fn rows(&self) -> u32 {
        self.chunk.records()
    }

    pub fn column(&self, name: &str) -> Result<&'static StorageColumnInfo, StorageError> {
        self.columns
            .iter()
            .find(|column| column.name == name)
            .ok_or_else(|| {
                StorageError::BadAttribute(format!(
                    "{}: no generated storage column '{name}'",
                    self.op_name
                ))
            })
    }

    pub fn is_present(&self, column: &str, row: u32) -> Result<bool, StorageError> {
        let index = self
            .columns
            .iter()
            .position(|candidate| candidate.name == column)
            .ok_or_else(|| {
                StorageError::BadAttribute(format!(
                    "{}: no generated storage column '{column}'",
                    self.op_name
                ))
            })?;
        let present = self.chunk.u64_at(PRESENT, row)?;
        Ok(present & (1u64 << index) != 0)
    }

    pub fn i64(&self, column: &str, row: u32) -> Result<Option<i64>, StorageError> {
        let info = self.column(column)?;
        if info.storage != StorageKind::I64 {
            return Err(StorageError::BadAttribute(format!(
                "{}: column '{column}' is not i64",
                self.op_name
            )));
        }
        if !self.is_present(column, row)? {
            return Ok(None);
        }
        Ok(Some(self.chunk.i64_at(column, row)?))
    }

    pub fn f64(&self, column: &str, row: u32) -> Result<Option<f64>, StorageError> {
        let info = self.column(column)?;
        if info.storage != StorageKind::F64 {
            return Err(StorageError::BadAttribute(format!(
                "{}: column '{column}' is not f64",
                self.op_name
            )));
        }
        if !self.is_present(column, row)? {
            return Ok(None);
        }
        Ok(Some(self.chunk.f64_at(column, row)?))
    }

    pub fn bool(&self, column: &str, row: u32) -> Result<Option<bool>, StorageError> {
        let info = self.column(column)?;
        if info.storage != StorageKind::Bool {
            return Err(StorageError::BadAttribute(format!(
                "{}: column '{column}' is not bool",
                self.op_name
            )));
        }
        if !self.is_present(column, row)? {
            return Ok(None);
        }
        Ok(Some(self.chunk.bool_at(column, row)?))
    }

    pub fn symbol(
        &self,
        column: &str,
        row: u32,
    ) -> Result<Option<crate::ir::SymbolId>, StorageError> {
        let _ = self.column(column)?;
        if !self.is_present(column, row)? {
            return Ok(None);
        }
        Ok(Some(self.chunk.symbol_at(column, row)?))
    }

    pub fn dense_f64_column(&self, column: &str) -> Result<DenseF64, StorageError> {
        let info = self.column(column)?;
        if info.storage != StorageKind::F64 {
            return Err(StorageError::BadAttribute(format!(
                "{}: column '{column}' is not f64",
                self.op_name
            )));
        }
        Ok(DenseF64::from_column(&self.chunk, column)?)
    }

    pub fn dense_i64_column(&self, column: &str) -> Result<DenseI64, StorageError> {
        let info = self.column(column)?;
        if info.storage != StorageKind::I64 {
            return Err(StorageError::BadAttribute(format!(
                "{}: column '{column}' is not i64",
                self.op_name
            )));
        }
        Ok(DenseI64::from_column(&self.chunk, column)?)
    }

    pub fn dense_bool_column(&self, column: &str) -> Result<DenseBytes, StorageError> {
        let info = self.column(column)?;
        if info.storage != StorageKind::Bool {
            return Err(StorageError::BadAttribute(format!(
                "{}: column '{column}' is not bool",
                self.op_name
            )));
        }
        let mut values = Vec::with_capacity(self.rows() as usize);
        for row in 0..self.rows() {
            values.push(u8::from(self.chunk.bool_at(column, row)?));
        }
        Ok(DenseBytes::new(values))
    }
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
        assert_eq!(decoded.attrs.get("ports"), op.attrs.get("ports"));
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

    #[test]
    fn numeric_array_columns_use_dense_typed_storage() {
        let mut symbols = SymbolTable::new();
        let mut ops = Vec::new();
        for i in 0..3 {
            let mut op = Operation::new("diagram.node");
            op.attrs.insert("id".into(), Attr::str(format!("n{i}")));
            let values = match i {
                0 => vec![Attr::Float(1.0), Attr::Float(2.0)],
                1 => Vec::new(),
                _ => vec![Attr::Float(3.0), Attr::Float(4.0), Attr::Float(5.0)],
            };
            op.attrs.insert("ports".into(), Attr::Array(values));
            ops.push(op);
        }
        let storage =
            encode_operations_storage("diagram.node", &ops, &mut symbols).expect("encode");
        let dense = storage.dense_column("ports").expect("dense column");
        assert_eq!(dense.offsets.as_slice(), &[0, 2, 2, 5]);
        let DenseArrayValues::F64(values) = &dense.values else {
            panic!("expected dense f64");
        };
        assert_eq!(values.as_slice(), &[1.0, 2.0, 3.0, 4.0, 5.0]);
        let decoded =
            decode_operations_storage("diagram.node", &storage, &symbols).expect("decode");
        assert_eq!(decoded, ops);

        let view = OperationView::new("diagram.node", storage.rows.view()).expect("view");
        assert_eq!(view.rows(), 3);
        assert!(view.is_present("ports", 1).unwrap());
        assert!(!view.is_present("label", 0).unwrap());
        assert_eq!(
            symbols.resolve(view.symbol("id", 0).unwrap().unwrap()),
            Some("\"n0\"")
        );
    }

    #[test]
    fn dense_integer_and_bool_arrays_roundtrip() {
        let mut symbols = SymbolTable::new();
        let mut op = Operation::new("diagram.node");
        op.attrs.insert("id".into(), Attr::str("n"));
        op.attrs.insert(
            "ports".into(),
            Attr::Array(vec![Attr::Int(1), Attr::Int(2)]),
        );
        let storage = encode_operation_storage(&op, &mut symbols).expect("encode");
        let dense = storage.dense_column("ports").expect("dense column");
        assert!(matches!(dense.values, DenseArrayValues::U32(_)));
        assert_eq!(
            decode_operation_storage("diagram.node", &storage, &symbols)
                .expect("decode")
                .attrs
                .get("ports"),
            op.attrs.get("ports")
        );

        let mut negative = Operation::new("diagram.node");
        negative.attrs.insert("id".into(), Attr::str("n"));
        negative.attrs.insert(
            "ports".into(),
            Attr::Array(vec![Attr::Int(-1), Attr::Int(2)]),
        );
        let storage = encode_operation_storage(&negative, &mut symbols).expect("encode");
        let dense = storage.dense_column("ports").expect("dense column");
        assert!(matches!(dense.values, DenseArrayValues::I64(_)));
        assert_eq!(
            decode_operation_storage("diagram.node", &storage, &symbols)
                .expect("decode")
                .attrs
                .get("ports"),
            negative.attrs.get("ports")
        );

        let mut flags = Operation::new("diagram.node");
        flags.attrs.insert("id".into(), Attr::str("n"));
        flags.attrs.insert(
            "ports".into(),
            Attr::Array(vec![Attr::Bool(true), Attr::Bool(false)]),
        );
        let storage = encode_operation_storage(&flags, &mut symbols).expect("encode");
        let dense = storage.dense_column("ports").expect("dense column");
        assert!(matches!(dense.values, DenseArrayValues::Bool(_)));
        assert_eq!(
            decode_operation_storage("diagram.node", &storage, &symbols)
                .expect("decode")
                .attrs
                .get("ports"),
            flags.attrs.get("ports")
        );
    }

    #[test]
    fn mixed_arrays_fall_back_to_canonical_symbol_storage() {
        let mut symbols = SymbolTable::new();
        let mut op = Operation::new("diagram.node");
        op.attrs.insert("id".into(), Attr::str("n"));
        op.attrs.insert(
            "ports".into(),
            Attr::Array(vec![Attr::Float(1.0), Attr::str("x")]),
        );
        let storage = encode_operation_storage(&op, &mut symbols).expect("encode");
        assert!(storage.dense_column("ports").is_none());
        assert_eq!(
            decode_operation_storage("diagram.node", &storage, &symbols)
                .expect("decode")
                .attrs,
            op.attrs
        );
    }
}
