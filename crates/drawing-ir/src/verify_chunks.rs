use super::{Scope, VerifyError, VerifyScratch, err, is_engine_private_blob};
use crate::ir::{
    ATTR_ARRAY, ATTR_BOOL, ATTR_BOOL_ARRAY, ATTR_BYTES, ATTR_DICT, ATTR_F64_ARRAY, ATTR_F64_MATRIX,
    ATTR_FLOAT, ATTR_I64_ARRAY, ATTR_INT, ATTR_STR, ATTR_TYPE, ATTR_U32_ARRAY, ATTR_UNIT,
    ChunkError, ChunkId, ChunkKind, ChunkRef, ColumnSpec, ContainerView, StorageModule, SymbolId,
    SymbolTable, manifest_max_id, unpack_range,
};
use crate::schema_gen::{self, AttributeRecord, OpInfo, OperationRecord, PortInfo, Shape};
use std::cell::Cell;
use std::fmt;

pub(crate) enum Symbols<'a> {
    Table(&'a SymbolTable),
    Slices(&'a [&'a str]),
}

impl<'a> Symbols<'a> {
    #[inline(always)]
    fn resolve(&self, id: SymbolId) -> Option<&'a str> {
        match self {
            Symbols::Table(table) => table.resolve(id),
            Symbols::Slices(slices) => slices.get(id.0 as usize).copied(),
        }
    }
}

const fn record_offsets<const N: usize>(columns: &[ColumnSpec]) -> [usize; N] {
    assert!(columns.len() == N);
    let mut offsets = [0usize; N];
    let mut offset = 0usize;
    let mut index = 0usize;
    while index < N {
        offsets[index] = offset;
        offset += columns[index].ty.width();
        index += 1;
    }
    offsets
}

const fn record_row_len<const N: usize>(columns: &[ColumnSpec], offsets: &[usize; N]) -> usize {
    offsets[N - 1] + columns[N - 1].ty.width()
}

const OPS_OFFSETS: [usize; 18] = record_offsets::<18>(schema_gen::OPERATION_RECORD_COLUMNS);
const OPS_ROW_LEN: usize = record_row_len::<18>(schema_gen::OPERATION_RECORD_COLUMNS, &OPS_OFFSETS);
const ATTR_OFFSETS: [usize; 4] = record_offsets::<4>(schema_gen::ATTRIBUTE_RECORD_COLUMNS);
const ATTR_ROW_LEN: usize =
    record_row_len::<4>(schema_gen::ATTRIBUTE_RECORD_COLUMNS, &ATTR_OFFSETS);
const VALUE_OFFSETS: [usize; 1] = record_offsets::<1>(schema_gen::VALUE_RECORD_COLUMNS);
const VALUE_ROW_LEN: usize = record_row_len::<1>(schema_gen::VALUE_RECORD_COLUMNS, &VALUE_OFFSETS);
const TYPE_OFFSETS: [usize; 1] = record_offsets::<1>(schema_gen::TYPE_RECORD_COLUMNS);
const TYPE_ROW_LEN: usize = record_row_len::<1>(schema_gen::TYPE_RECORD_COLUMNS, &TYPE_OFFSETS);
const RESULT_OFFSETS: [usize; 2] = record_offsets::<2>(schema_gen::RESULT_RECORD_COLUMNS);
const RESULT_ROW_LEN: usize =
    record_row_len::<2>(schema_gen::RESULT_RECORD_COLUMNS, &RESULT_OFFSETS);
const REGION_OFFSETS: [usize; 2] = record_offsets::<2>(schema_gen::REGION_RECORD_COLUMNS);
const REGION_ROW_LEN: usize =
    record_row_len::<2>(schema_gen::REGION_RECORD_COLUMNS, &REGION_OFFSETS);
const SUCCESSOR_OFFSETS: [usize; 1] = record_offsets::<1>(schema_gen::SUCCESSOR_RECORD_COLUMNS);
const SUCCESSOR_ROW_LEN: usize =
    record_row_len::<1>(schema_gen::SUCCESSOR_RECORD_COLUMNS, &SUCCESSOR_OFFSETS);

#[derive(Clone, Copy)]
pub(crate) struct RawChunk<'a> {
    payload: &'a [u8],
    records: u32,
}

impl<'a> RawChunk<'a> {
    #[inline(always)]
    fn new(chunk: &ChunkRef<'a>) -> RawChunk<'a> {
        RawChunk {
            payload: chunk.payload(),
            records: chunk.records(),
        }
    }

    #[inline(always)]
    fn records(&self) -> u32 {
        self.records
    }

    #[inline(always)]
    fn payload(&self) -> &'a [u8] {
        self.payload
    }

    fn raw_bytes(&self, start: usize, len: usize) -> Result<&'a [u8], ChunkError> {
        let end = start.checked_add(len).ok_or(ChunkError::LengthMismatch {
            expected: self.payload.len(),
            actual: usize::MAX,
        })?;
        self.payload
            .get(start..end)
            .ok_or(ChunkError::LengthMismatch {
                expected: self.payload.len(),
                actual: end,
            })
    }
}

#[inline(always)]
fn row_bytes<'a>(chunk: &RawChunk<'a>, row: u32, row_len: usize) -> Result<&'a [u8], ChunkError> {
    let records = chunk.records();
    if row >= records {
        return Err(ChunkError::RowOutOfRange { row, records });
    }
    let start = row as usize * row_len;
    let payload = chunk.payload();
    payload
        .get(start..start + row_len)
        .ok_or(ChunkError::LengthMismatch {
            expected: start + row_len,
            actual: payload.len(),
        })
}

#[inline]
fn read_u8(bytes: &[u8], offset: usize) -> u8 {
    bytes[offset]
}

#[inline]
fn read_bool(bytes: &[u8], offset: usize) -> bool {
    bytes[offset] != 0
}

#[inline]
fn read_u32(bytes: &[u8], offset: usize) -> u32 {
    let mut cell = [0u8; 4];
    cell.copy_from_slice(&bytes[offset..offset + 4]);
    u32::from_le_bytes(cell)
}

#[inline]
fn read_u64(bytes: &[u8], offset: usize) -> u64 {
    let mut cell = [0u8; 8];
    cell.copy_from_slice(&bytes[offset..offset + 8]);
    u64::from_le_bytes(cell)
}

fn validate_columns(chunk: &ChunkRef<'_>, expected: &[ColumnSpec]) -> Result<(), ChunkError> {
    let mut actual = chunk.columns();
    for spec in expected {
        let Some((name, ty)) = actual.next() else {
            return Err(ChunkError::ColumnCount);
        };
        if ty != spec.ty {
            return Err(ChunkError::ColumnTypeMismatch {
                column: spec.name.to_string(),
                expected: spec.ty,
            });
        }
        if name != spec.name {
            return Err(ChunkError::ColumnUnknown(name.to_string()));
        }
    }
    if actual.next().is_some() {
        return Err(ChunkError::ColumnCount);
    }
    Ok(())
}

const KEY_CACHE_LEN: usize = 128;

pub(crate) struct ChunkView<'a> {
    ops: RawChunk<'a>,
    operands: RawChunk<'a>,
    operand_types: RawChunk<'a>,
    results: RawChunk<'a>,
    attrs: RawChunk<'a>,
    attr_bytes: RawChunk<'a>,
    regions: RawChunk<'a>,
    symbols: Symbols<'a>,
    key_cache: [Cell<(u64, u16)>; KEY_CACHE_LEN],
}

impl<'a> ChunkView<'a> {
    fn from_storage(module: &'a StorageModule) -> Result<ChunkView<'a>, ChunkError> {
        let dir = &module.dir;
        let manifest = module.manifest;
        let get = |id: ChunkId| -> Result<ChunkRef<'a>, ChunkError> {
            dir.get(id)
                .map(|chunk| chunk.view())
                .ok_or(ChunkError::TooShort)
        };
        let ops = get(manifest.ops)?;
        let operands = get(manifest.operands)?;
        let operand_types = get(manifest.operand_types)?;
        let results = get(manifest.results)?;
        let attrs = get(manifest.attrs)?;
        let attr_bytes = get(manifest.attr_bytes)?;
        let regions = get(manifest.regions)?;
        let successors = get(manifest.successors)?;
        if successors.records() > 0 {
            let raw = RawChunk::new(&successors);
            let bytes = row_bytes(&raw, 0, SUCCESSOR_ROW_LEN)?;
            let _ = read_u32(
                bytes,
                SUCCESSOR_OFFSETS[schema_gen::SUCCESSOR_RECORD_VALUE_COL],
            );
        }
        validate_columns(&ops, schema_gen::OPERATION_RECORD_COLUMNS)?;
        validate_columns(&operands, schema_gen::VALUE_RECORD_COLUMNS)?;
        validate_columns(&operand_types, schema_gen::TYPE_RECORD_COLUMNS)?;
        validate_columns(&results, schema_gen::RESULT_RECORD_COLUMNS)?;
        validate_columns(&attrs, schema_gen::ATTRIBUTE_RECORD_COLUMNS)?;
        validate_columns(&attr_bytes, schema_gen::BYTE_RECORD_COLUMNS)?;
        validate_columns(&regions, schema_gen::REGION_RECORD_COLUMNS)?;
        validate_columns(&successors, schema_gen::SUCCESSOR_RECORD_COLUMNS)?;
        Ok(ChunkView {
            ops: RawChunk::new(&ops),
            operands: RawChunk::new(&operands),
            operand_types: RawChunk::new(&operand_types),
            results: RawChunk::new(&results),
            attrs: RawChunk::new(&attrs),
            attr_bytes: RawChunk::new(&attr_bytes),
            regions: RawChunk::new(&regions),
            symbols: Symbols::Table(module.index.symbols()),
            key_cache: empty_key_cache(),
        })
    }

    fn from_container(container: &'a ContainerView<'_>) -> Result<ChunkView<'a>, ChunkError> {
        let manifest = container.manifest();
        let get = |id: ChunkId| -> Result<ChunkRef<'a>, ChunkError> {
            container.chunk(id).cloned().ok_or(ChunkError::TooShort)
        };
        let ops = get(manifest.ops)?;
        let operands = get(manifest.operands)?;
        let operand_types = get(manifest.operand_types)?;
        let results = get(manifest.results)?;
        let attrs = get(manifest.attrs)?;
        let attr_bytes = get(manifest.attr_bytes)?;
        let regions = get(manifest.regions)?;
        let successors = get(manifest.successors)?;
        if successors.records() > 0 {
            let raw = RawChunk::new(&successors);
            let bytes = row_bytes(&raw, 0, SUCCESSOR_ROW_LEN)?;
            let _ = read_u32(
                bytes,
                SUCCESSOR_OFFSETS[schema_gen::SUCCESSOR_RECORD_VALUE_COL],
            );
        }
        validate_columns(&ops, schema_gen::OPERATION_RECORD_COLUMNS)?;
        validate_columns(&operands, schema_gen::VALUE_RECORD_COLUMNS)?;
        validate_columns(&operand_types, schema_gen::TYPE_RECORD_COLUMNS)?;
        validate_columns(&results, schema_gen::RESULT_RECORD_COLUMNS)?;
        validate_columns(&attrs, schema_gen::ATTRIBUTE_RECORD_COLUMNS)?;
        validate_columns(&attr_bytes, schema_gen::BYTE_RECORD_COLUMNS)?;
        validate_columns(&regions, schema_gen::REGION_RECORD_COLUMNS)?;
        validate_columns(&successors, schema_gen::SUCCESSOR_RECORD_COLUMNS)?;
        Ok(ChunkView {
            ops: RawChunk::new(&ops),
            operands: RawChunk::new(&operands),
            operand_types: RawChunk::new(&operand_types),
            results: RawChunk::new(&results),
            attrs: RawChunk::new(&attrs),
            attr_bytes: RawChunk::new(&attr_bytes),
            regions: RawChunk::new(&regions),
            symbols: Symbols::Slices(container.resolved_symbol_slices()),
            key_cache: empty_key_cache(),
        })
    }

    #[inline(always)]
    pub(crate) fn symbol(&self, id: SymbolId) -> Result<&'a str, ChunkError> {
        self.symbols
            .resolve(id)
            .ok_or(ChunkError::UnknownSymbol(id))
    }

    #[inline(always)]
    fn key_id(&self, symbol: SymbolId) -> Result<u16, ChunkError> {
        let slot = ((symbol.0 as usize).wrapping_mul(0x9e37_79b1) >> 25) & (KEY_CACHE_LEN - 1);
        let cell = &self.key_cache[slot];
        let (stored, id) = cell.get();
        if stored == u64::from(symbol.0) + 1 {
            return Ok(id);
        }
        let name = self.symbol(symbol)?;
        let id = schema_gen::AttrKeyId::from_name(name).map_or(0, |key| key.as_u16());
        cell.set((u64::from(symbol.0) + 1, id));
        Ok(id)
    }

    #[inline(always)]
    fn attr_record(&self, row: u32) -> Result<AttributeRecord, ChunkError> {
        let bytes = row_bytes(&self.attrs, row, ATTR_ROW_LEN)?;
        Ok(AttributeRecord {
            kind: read_u8(bytes, ATTR_OFFSETS[schema_gen::ATTRIBUTE_RECORD_KIND_COL]),
            key: SymbolId(read_u32(
                bytes,
                ATTR_OFFSETS[schema_gen::ATTRIBUTE_RECORD_KEY_COL],
            )),
            bits: read_u64(bytes, ATTR_OFFSETS[schema_gen::ATTRIBUTE_RECORD_BITS_COL]),
            child_count: read_u32(
                bytes,
                ATTR_OFFSETS[schema_gen::ATTRIBUTE_RECORD_CHILD_COUNT_COL],
            ),
        })
    }

    #[inline(always)]
    fn attr(&self, row: u32) -> Result<AttrRef<'_, 'a>, ChunkError> {
        Ok(AttrRef {
            view: self,
            row,
            record: self.attr_record(row)?,
        })
    }

    #[inline(always)]
    pub(crate) fn attr_at(
        &self,
        cursor: &mut u32,
    ) -> Result<(u16, SymbolId, Val<'_, 'a>), ChunkError> {
        let node = self.attr(*cursor)?;
        let key = node.record.key;
        let key_id = self.key_id(key)?;
        *cursor += 1;
        Ok((key_id, key, Val::Node(node)))
    }

    #[inline(always)]
    fn op_record(&self, row: u32) -> Result<OperationRecord, ChunkError> {
        let bytes = row_bytes(&self.ops, row, OPS_ROW_LEN)?;
        Ok(OperationRecord {
            name: SymbolId(read_u32(
                bytes,
                OPS_OFFSETS[schema_gen::OPERATION_RECORD_NAME_COL],
            )),
            span_file: SymbolId(read_u32(
                bytes,
                OPS_OFFSETS[schema_gen::OPERATION_RECORD_SPAN_FILE_COL],
            )),
            span_line: read_u32(
                bytes,
                OPS_OFFSETS[schema_gen::OPERATION_RECORD_SPAN_LINE_COL],
            ),
            span_col: read_u32(
                bytes,
                OPS_OFFSETS[schema_gen::OPERATION_RECORD_SPAN_COL_COL],
            ),
            has_span: read_bool(
                bytes,
                OPS_OFFSETS[schema_gen::OPERATION_RECORD_HAS_SPAN_COL],
            ),
            operand_start: read_u32(
                bytes,
                OPS_OFFSETS[schema_gen::OPERATION_RECORD_OPERAND_START_COL],
            ),
            operand_count: read_u32(
                bytes,
                OPS_OFFSETS[schema_gen::OPERATION_RECORD_OPERAND_COUNT_COL],
            ),
            operand_type_start: read_u32(
                bytes,
                OPS_OFFSETS[schema_gen::OPERATION_RECORD_OPERAND_TYPE_START_COL],
            ),
            operand_type_count: read_u32(
                bytes,
                OPS_OFFSETS[schema_gen::OPERATION_RECORD_OPERAND_TYPE_COUNT_COL],
            ),
            result_start: read_u32(
                bytes,
                OPS_OFFSETS[schema_gen::OPERATION_RECORD_RESULT_START_COL],
            ),
            result_count: read_u32(
                bytes,
                OPS_OFFSETS[schema_gen::OPERATION_RECORD_RESULT_COUNT_COL],
            ),
            attr_start: read_u32(
                bytes,
                OPS_OFFSETS[schema_gen::OPERATION_RECORD_ATTR_START_COL],
            ),
            attr_count: read_u32(
                bytes,
                OPS_OFFSETS[schema_gen::OPERATION_RECORD_ATTR_COUNT_COL],
            ),
            region_start: read_u32(
                bytes,
                OPS_OFFSETS[schema_gen::OPERATION_RECORD_REGION_START_COL],
            ),
            region_count: read_u32(
                bytes,
                OPS_OFFSETS[schema_gen::OPERATION_RECORD_REGION_COUNT_COL],
            ),
            successor_start: read_u32(
                bytes,
                OPS_OFFSETS[schema_gen::OPERATION_RECORD_SUCCESSOR_START_COL],
            ),
            successor_count: read_u32(
                bytes,
                OPS_OFFSETS[schema_gen::OPERATION_RECORD_SUCCESSOR_COUNT_COL],
            ),
            flat_count: read_u32(
                bytes,
                OPS_OFFSETS[schema_gen::OPERATION_RECORD_FLAT_COUNT_COL],
            ),
        })
    }

    #[inline(always)]
    fn operand_value(&self, row: u32) -> Result<u32, ChunkError> {
        let bytes = row_bytes(&self.operands, row, VALUE_ROW_LEN)?;
        Ok(read_u32(
            bytes,
            VALUE_OFFSETS[schema_gen::VALUE_RECORD_VALUE_COL],
        ))
    }

    #[inline(always)]
    fn operand_type_symbol(&self, row: u32) -> Result<SymbolId, ChunkError> {
        let bytes = row_bytes(&self.operand_types, row, TYPE_ROW_LEN)?;
        Ok(SymbolId(read_u32(
            bytes,
            TYPE_OFFSETS[schema_gen::TYPE_RECORD_TYPE_COL],
        )))
    }

    #[inline(always)]
    fn result_at(&self, row: u32) -> Result<(u32, SymbolId), ChunkError> {
        let bytes = row_bytes(&self.results, row, RESULT_ROW_LEN)?;
        Ok((
            read_u32(bytes, RESULT_OFFSETS[schema_gen::RESULT_RECORD_VALUE_COL]),
            SymbolId(read_u32(
                bytes,
                RESULT_OFFSETS[schema_gen::RESULT_RECORD_TYPE_COL],
            )),
        ))
    }

    #[inline(always)]
    fn region_at(&self, row: u32) -> Result<(u32, u32), ChunkError> {
        let bytes = row_bytes(&self.regions, row, REGION_ROW_LEN)?;
        Ok((
            read_u32(bytes, REGION_OFFSETS[schema_gen::REGION_RECORD_START_COL]),
            read_u32(
                bytes,
                REGION_OFFSETS[schema_gen::REGION_RECORD_FLAT_COUNT_COL],
            ),
        ))
    }
}

fn empty_key_cache() -> [Cell<(u64, u16)>; KEY_CACHE_LEN] {
    std::array::from_fn(|_| Cell::new((0, 0)))
}

fn chunk_error(error: ChunkError) -> VerifyError {
    VerifyError {
        op: String::new(),
        message: format!("chunk: {error}"),
    }
}

fn storage_has_patches(module: &StorageModule) -> bool {
    let cutoff = manifest_max_id(module.manifest);
    module
        .dir
        .iter()
        .any(|(id, chunk)| id.0 > cutoff && chunk.kind() == ChunkKind::ElementPatch)
}

fn container_has_patches(container: &ContainerView<'_>) -> bool {
    let cutoff = manifest_max_id(container.manifest());
    (0..container.chunks()).any(|index| {
        index as u32 > cutoff
            && container
                .chunk(ChunkId(index as u32))
                .is_some_and(|chunk| chunk.kind() == ChunkKind::ElementPatch)
    })
}

pub(super) fn verify_storage(
    module: &StorageModule,
    scratch: &mut VerifyScratch,
) -> Result<(), Vec<VerifyError>> {
    if storage_has_patches(module) {
        let model = module
            .to_model()
            .map_err(|error| vec![chunk_error(error)])?;
        return super::verify_with_scratch(&model, scratch);
    }
    let view = ChunkView::from_storage(module).map_err(|error| vec![chunk_error(error)])?;
    verify_view(&view, scratch)
}

pub(super) fn verify_container(
    container: &ContainerView<'_>,
    scratch: &mut VerifyScratch,
) -> Result<(), Vec<VerifyError>> {
    if container_has_patches(container) {
        let model = container
            .to_model()
            .map_err(|error| vec![chunk_error(error)])?;
        return super::verify_with_scratch(&model, scratch);
    }
    let view = ChunkView::from_container(container).map_err(|error| vec![chunk_error(error)])?;
    verify_view(&view, scratch)
}

fn verify_view(view: &ChunkView<'_>, scratch: &mut VerifyScratch) -> Result<(), Vec<VerifyError>> {
    let mut errors = Vec::new();
    scratch.begin();
    verify_block(view, 0, view.ops.records(), scratch, &mut errors)
        .map_err(|error| vec![chunk_error(error)])?;
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn verify_block(
    view: &ChunkView<'_>,
    start: u32,
    flat_count: u32,
    scratch: &mut VerifyScratch,
    errors: &mut Vec<VerifyError>,
) -> Result<(), ChunkError> {
    let introduced_mark = scratch.introduced.len();
    let identity_mark = scratch.identities.len();
    let identity_arena_mark = scratch.identity_arena.len();
    let end = start
        .checked_add(flat_count)
        .ok_or(ChunkError::BadColumnBlock)?;
    let mut cursor = start;
    while cursor < end {
        let record = view.op_record(cursor)?;
        if record.flat_count == 0 {
            return Err(ChunkError::BadColumnBlock);
        }
        let op_name = view.symbol(record.name)?;
        let error_mark = errors.len();
        let verifier = match scratch.last_chunk_verifier {
            Some((name, verifier)) if name == op_name => Some(verifier),
            _ => match schema_gen::chunk_op_schema(op_name) {
                Some((info, verifier)) => {
                    scratch.last_chunk_verifier = Some((info.name, verifier));
                    Some(verifier)
                }
                None => None,
            },
        };
        let own_id = {
            let scope = scratch.scope_view();
            match verifier {
                Some(verifier) => verifier(view, &record, op_name, &scope, errors)?,
                None => {
                    errors.push(VerifyError {
                        op: String::new(),
                        message: "unknown op (not in TableGen schema)".to_string(),
                    });
                    top_level_id(view, &record)?
                }
            }
        };
        if let Some(id) = own_id {
            scratch.push_identity(op_name, id);
        }
        for error in &mut errors[error_mark..] {
            if error.op.is_empty() {
                error.op = op_name.to_string();
            }
        }
        for i in 0..record.result_count {
            let row = record.result_start.saturating_add(i);
            let (value, type_symbol) = view.result_at(row)?;
            let type_name = view.symbol(type_symbol)?;
            if scratch.mark_defined(value) {
                errors.push(VerifyError {
                    op: op_name.to_string(),
                    message: format!("duplicate SSA value %{value}"),
                });
            }
            scratch.scope_insert_named(value, type_name);
        }
        for i in 0..record.region_count {
            let row = record.region_start.saturating_add(i);
            let (start, flat_count) = view.region_at(row)?;
            verify_block(view, start, flat_count, scratch, errors)?;
        }
        cursor = cursor
            .checked_add(record.flat_count)
            .ok_or(ChunkError::BadColumnBlock)?;
    }
    if cursor != end {
        return Err(ChunkError::BadColumnBlock);
    }
    while scratch.introduced.len() > introduced_mark {
        if let Some(id) = scratch.introduced.pop() {
            scratch.scope_remove(id);
        }
    }
    scratch.check_identities(identity_mark, identity_arena_mark, errors);
    Ok(())
}

fn top_level_id<'a>(
    view: &ChunkView<'a>,
    record: &OperationRecord,
) -> Result<Option<&'a str>, ChunkError> {
    let end = record
        .attr_start
        .checked_add(record.attr_count)
        .ok_or(ChunkError::BadColumnBlock)?;
    let mut cursor = record.attr_start;
    let mut own_id = None;
    while cursor < end {
        let node = view.attr(cursor)?;
        let key = view.symbol(node.record.key)?;
        if key == "id"
            && let Some(value) = Val::Node(node).as_str()?
        {
            own_id = Some(value);
        }
        cursor = skip_record(view, cursor, node.record)?;
    }
    Ok(own_id)
}

pub(crate) fn verify_op_structure<'m, 'a>(
    view: &'m ChunkView<'a>,
    record: &OperationRecord,
    info: &'static OpInfo,
    scope: &Scope<'_>,
    errors: &mut Vec<VerifyError>,
) -> Result<(), ChunkError> {
    if record.operand_count != record.operand_type_count {
        errors.push(err("operand/types length mismatch"));
    }
    for i in 0..record.operand_count {
        let operand = view.operand_value(record.operand_start.saturating_add(i))?;
        match scope.type_name_bytes(&operand) {
            None => errors.push(err(&format!(
                "operand %{operand} is not defined (definitions must precede uses and live in this or an enclosing region)"
            ))),
            Some(actual) => {
                if i < record.operand_type_count {
                    let symbol = view
                        .operand_type_symbol(record.operand_type_start.saturating_add(i))?;
                    let ty_name = view.symbol(symbol)?;
                    if ty_name.as_bytes() != actual {
                        errors.push(err(&format!(
                            "operand %{operand} type {ty_name} does not match definition {}",
                            std::str::from_utf8(actual).unwrap_or("<invalid>")
                        )));
                    }
                }
            }
        }
    }
    check_ports_chunk(
        info.operands,
        record.operand_type_count as usize,
        |index| {
            let symbol =
                view.operand_type_symbol(record.operand_type_start.saturating_add(index as u32))?;
            view.symbol(symbol)
        },
        "operand",
        errors,
    )?;
    check_ports_chunk(
        info.results,
        record.result_count as usize,
        |index| {
            let (_, symbol) = view.result_at(record.result_start.saturating_add(index as u32))?;
            view.symbol(symbol)
        },
        "result",
        errors,
    )?;
    let min_regions = info
        .regions
        .iter()
        .filter(|region| !region.kind.contains("Optional"))
        .count();
    if (record.region_count as usize) < min_regions {
        errors.push(err(&format!(
            "expected at least {min_regions} region(s), got {}",
            record.region_count
        )));
    }
    if !info
        .regions
        .iter()
        .any(|region| region.kind.contains("Variadic"))
        && (record.region_count as usize) > info.regions.len()
    {
        errors.push(err(&format!(
            "expected at most {} region(s), got {}",
            info.regions.len(),
            record.region_count
        )));
    }
    if (record.successor_count as usize) > info.successors.len() {
        errors.push(err("too many successors"));
    }
    Ok(())
}

pub(crate) fn check_unknown_id_reference(
    view: &ChunkView<'_>,
    record: &OperationRecord,
    op_name: &str,
    key: &str,
    value: Val<'_, '_>,
    errors: &mut Vec<VerifyError>,
) -> Result<(), ChunkError> {
    if !key.ends_with("_id") || key == "id" {
        return Ok(());
    }
    let Some(reference) = value.as_str()? else {
        return Ok(());
    };
    if let Some(own) = top_level_id(view, record)?
        && reference == own
    {
        super::self_reference_error(op_name, key, own, errors);
    }
    Ok(())
}

fn check_ports_chunk<'a>(
    specs: &[PortInfo],
    actual_count: usize,
    mut type_name: impl FnMut(usize) -> Result<&'a str, ChunkError>,
    what: &str,
    errors: &mut Vec<VerifyError>,
) -> Result<(), ChunkError> {
    let unbounded = specs.iter().any(|port| port.variadic);
    let min = specs
        .iter()
        .filter(|port| !port.optional && !port.variadic)
        .count();
    let max = if unbounded { usize::MAX } else { specs.len() };
    if actual_count < min || actual_count > max {
        errors.push(err(&format!(
            "{what} count {actual_count} outside schema range {min}..={}",
            if max == usize::MAX {
                "inf".to_string()
            } else {
                max.to_string()
            }
        )));
        return Ok(());
    }
    for index in 0..actual_count {
        let ty_name = type_name(index)?;
        if unbounded {
            let allowed_any = specs.iter().any(|port| {
                port.types.contains(&"any")
                    || port.types.contains(&"*")
                    || port.types.contains(&ty_name)
            });
            if allowed_any {
                continue;
            }
            let mut union: Vec<&'static str> = Vec::new();
            for port in specs {
                for allowed in port.types {
                    if !union.contains(allowed) {
                        union.push(allowed);
                    }
                }
            }
            if union.is_empty() {
                continue;
            }
            errors.push(err(&format!(
                "{what} type !{ty_name} not allowed at #{index} (variadic allows: {})",
                union.join(", ")
            )));
            continue;
        }
        let Some(port) = specs.get(index) else {
            continue;
        };
        let allowed = port.types;
        if allowed.is_empty() || allowed.contains(&"any") || allowed.contains(&"*") {
            continue;
        }
        if !allowed.contains(&ty_name) {
            errors.push(err(&format!(
                "{what} type !{ty_name} not allowed at #{index} (port '{}' allows: {})",
                port.name,
                allowed.join(", ")
            )));
        }
    }
    Ok(())
}

pub(crate) type ChunkEnumAccepts = fn(&str) -> bool;
pub(crate) type ChunkStructVerifier = for<'m, 'a> fn(
    &str,
    Val<'m, 'a>,
    &mut u32,
    bool,
    &mut Vec<VerifyError>,
) -> Result<(), ChunkError>;

#[inline]
pub(crate) fn struct_type_error(
    attr: &str,
    type_name: &str,
    declared: &str,
    value: Val<'_, '_>,
    errors: &mut Vec<VerifyError>,
) {
    super::struct_type_error(attr, type_name, declared, &AttrDebug(value), errors);
}

#[inline(always)]
pub(crate) fn expect_attr_i64(
    key: &str,
    value: Val<'_, '_>,
    cursor: &mut u32,
    errors: &mut Vec<VerifyError>,
) -> Result<(), ChunkError> {
    if !value.is_i64()? {
        super::attr_kind_error(key, "i64", &AttrDebug(value), errors);
        skip_children(value, cursor)?;
    }
    Ok(())
}

#[inline(always)]
pub(crate) fn expect_attr_bool(
    key: &str,
    value: Val<'_, '_>,
    cursor: &mut u32,
    errors: &mut Vec<VerifyError>,
) -> Result<(), ChunkError> {
    if !value.is_bool()? {
        super::attr_kind_error(key, "bool", &AttrDebug(value), errors);
        skip_children(value, cursor)?;
    }
    Ok(())
}

#[inline(always)]
pub(crate) fn expect_attr_str(
    key: &str,
    value: Val<'_, '_>,
    cursor: &mut u32,
    errors: &mut Vec<VerifyError>,
) -> Result<(), ChunkError> {
    if !value.is_str()? {
        super::attr_kind_error(key, "str", &AttrDebug(value), errors);
        skip_children(value, cursor)?;
    }
    Ok(())
}

#[inline(always)]
pub(crate) fn expect_attr_bytes(
    key: &str,
    value: Val<'_, '_>,
    cursor: &mut u32,
    errors: &mut Vec<VerifyError>,
) -> Result<(), ChunkError> {
    if !value.is_bytes()? {
        super::attr_kind_error(key, "bytes", &AttrDebug(value), errors);
        skip_children(value, cursor)?;
    }
    Ok(())
}

#[inline(always)]
#[allow(dead_code)]
pub(crate) fn expect_attr_unit(
    key: &str,
    value: Val<'_, '_>,
    cursor: &mut u32,
    errors: &mut Vec<VerifyError>,
) -> Result<(), ChunkError> {
    if !value.is_unit()? {
        super::attr_kind_error(key, "unit", &AttrDebug(value), errors);
        skip_children(value, cursor)?;
    }
    Ok(())
}

#[inline(always)]
#[allow(dead_code)]
pub(crate) fn expect_attr_type(
    key: &str,
    value: Val<'_, '_>,
    cursor: &mut u32,
    errors: &mut Vec<VerifyError>,
) -> Result<(), ChunkError> {
    if !value.is_type()? {
        super::attr_kind_error(key, "type", &AttrDebug(value), errors);
        skip_children(value, cursor)?;
    }
    Ok(())
}

#[inline(always)]
pub(crate) fn expect_attr_f64(
    key: &str,
    value: Val<'_, '_>,
    cursor: &mut u32,
    errors: &mut Vec<VerifyError>,
) -> Result<(), ChunkError> {
    match value.as_float()? {
        Some(number) => {
            if !number.is_finite() {
                super::non_finite_attr_error(key, errors);
            }
        }
        None => {
            super::attr_kind_error(key, "f64", &AttrDebug(value), errors);
            skip_children(value, cursor)?;
        }
    }
    Ok(())
}

#[inline(always)]
pub(crate) fn expect_key_i64(
    attr: &str,
    key: &str,
    value: Val<'_, '_>,
    cursor: &mut u32,
    errors: &mut Vec<VerifyError>,
) -> Result<(), ChunkError> {
    if !value.is_i64()? {
        super::key_kind_error(attr, key, "i64", &AttrDebug(value), errors);
        skip_children(value, cursor)?;
    }
    Ok(())
}

#[inline(always)]
pub(crate) fn expect_key_bool(
    attr: &str,
    key: &str,
    value: Val<'_, '_>,
    cursor: &mut u32,
    errors: &mut Vec<VerifyError>,
) -> Result<(), ChunkError> {
    if !value.is_bool()? {
        super::key_kind_error(attr, key, "bool", &AttrDebug(value), errors);
        skip_children(value, cursor)?;
    }
    Ok(())
}

#[inline(always)]
pub(crate) fn expect_key_str(
    attr: &str,
    key: &str,
    value: Val<'_, '_>,
    cursor: &mut u32,
    errors: &mut Vec<VerifyError>,
) -> Result<(), ChunkError> {
    if !value.is_str()? {
        super::key_kind_error(attr, key, "str", &AttrDebug(value), errors);
        skip_children(value, cursor)?;
    }
    Ok(())
}

#[inline(always)]
#[allow(dead_code)]
pub(crate) fn expect_key_bytes(
    attr: &str,
    key: &str,
    value: Val<'_, '_>,
    cursor: &mut u32,
    errors: &mut Vec<VerifyError>,
) -> Result<(), ChunkError> {
    if !value.is_bytes()? {
        super::key_kind_error(attr, key, "bytes", &AttrDebug(value), errors);
        skip_children(value, cursor)?;
    }
    Ok(())
}

#[inline(always)]
pub(crate) fn expect_key_f64(
    attr: &str,
    key: &str,
    value: Val<'_, '_>,
    cursor: &mut u32,
    errors: &mut Vec<VerifyError>,
) -> Result<(), ChunkError> {
    match value.as_float()? {
        Some(number) => {
            if !number.is_finite() {
                super::non_finite_key_error(key, errors);
            }
        }
        None => {
            super::key_kind_error(attr, key, "f64", &AttrDebug(value), errors);
            skip_children(value, cursor)?;
        }
    }
    Ok(())
}

#[allow(dead_code)]
pub(crate) fn check_opaque_list(
    key: &str,
    value: Val<'_, '_>,
    declared_kind: &str,
    cursor: &mut u32,
    errors: &mut Vec<VerifyError>,
) -> Result<(), ChunkError> {
    if !value.is_array()? {
        super::attr_kind_error(key, declared_kind, &AttrDebug(value), errors);
    }
    check_finite(key, value, cursor, errors)
}

pub(crate) fn check_opaque_other(
    key: &str,
    value: Val<'_, '_>,
    declared_kind: &str,
    cursor: &mut u32,
    errors: &mut Vec<VerifyError>,
) -> Result<(), ChunkError> {
    if !(value.is_dict()? || value.is_str()? || value.is_array()? || value.is_bytes()?) {
        super::attr_kind_error(key, declared_kind, &AttrDebug(value), errors);
    }
    check_finite(key, value, cursor, errors)
}

pub(crate) fn check_enum_value(
    attr: &str,
    type_name: &str,
    declared: &str,
    accepts: ChunkEnumAccepts,
    value: Val<'_, '_>,
    cursor: &mut u32,
    errors: &mut Vec<VerifyError>,
) -> Result<(), ChunkError> {
    if let Some(text) = value.as_str()? {
        if !accepts(text) {
            super::enum_attr_bad_value(attr, type_name, declared, text, errors);
        }
    } else {
        super::enum_attr_bad_type(attr, type_name, &AttrDebug(value), errors);
        skip_children(value, cursor)?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn check_key_enum(
    attr: &str,
    key: &str,
    type_name: &str,
    declared: &str,
    accepts: ChunkEnumAccepts,
    value: Val<'_, '_>,
    cursor: &mut u32,
    errors: &mut Vec<VerifyError>,
) -> Result<(), ChunkError> {
    if let Some(text) = value.as_str()? {
        if !accepts(text) {
            super::key_enum_bad_value(attr, key, type_name, declared, text, errors);
        }
    } else {
        super::key_enum_bad_type(attr, key, type_name, &AttrDebug(value), errors);
        skip_children(value, cursor)?;
    }
    Ok(())
}

#[inline(always)]
pub(crate) fn check_key_list(
    attr: &str,
    key: &str,
    value: Val<'_, '_>,
    cursor: &mut u32,
    errors: &mut Vec<VerifyError>,
) -> Result<(), ChunkError> {
    if !value.is_array()? {
        super::key_kind_error(attr, key, "list", &AttrDebug(value), errors);
        skip_children(value, cursor)?;
    } else if contains_non_finite(value, cursor)? {
        report_non_finite(&format!("{attr}.{key}"), value, errors)?;
    }
    Ok(())
}

#[inline(always)]
pub(crate) fn check_key_dict(
    attr: &str,
    key: &str,
    value: Val<'_, '_>,
    cursor: &mut u32,
    errors: &mut Vec<VerifyError>,
) -> Result<(), ChunkError> {
    if !value.is_dict()? {
        super::key_kind_error(attr, key, "dict", &AttrDebug(value), errors);
        skip_children(value, cursor)?;
    } else if contains_non_finite(value, cursor)? {
        report_non_finite(&format!("{attr}.{key}"), value, errors)?;
    }
    Ok(())
}

#[inline(always)]
pub(crate) fn check_key_any(
    attr: &str,
    key: &str,
    value: Val<'_, '_>,
    cursor: &mut u32,
    errors: &mut Vec<VerifyError>,
) -> Result<(), ChunkError> {
    if contains_non_finite(value, cursor)? {
        report_non_finite(&format!("{attr}.{key}"), value, errors)?;
    }
    Ok(())
}

fn expects_list_error(
    attr: &str,
    key: &str,
    inner: &str,
    value: &AttrDebug<'_, '_>,
    errors: &mut Vec<VerifyError>,
) {
    errors.push(err(&format!(
        "attribute '{attr}' key '{key}' expects list<{inner}>, got {value:?}"
    )));
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn check_key_list_struct(
    attr: &str,
    key: &str,
    inner: &str,
    declared: &str,
    value: Val<'_, '_>,
    cursor: &mut u32,
    errors: &mut Vec<VerifyError>,
    verify: ChunkStructVerifier,
) -> Result<(), ChunkError> {
    if !value.is_array()? {
        expects_list_error(attr, key, inner, &AttrDebug(value), errors);
        skip_children(value, cursor)?;
        return Ok(());
    }
    for_each_array_elem(value, cursor, |index, item, cursor| {
        if item.is_dict()? {
            verify(key, item, cursor, false, errors)?;
        } else {
            errors.push(err(&format!(
                "attribute '{attr}' key '{key}' element {index} expects a dictionary with keys of {inner} ({declared}), got {:?}",
                AttrDebug(item)
            )));
            skip_children(item, cursor)?;
        }
        Ok(())
    })
}

#[allow(dead_code)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn check_key_list_enum(
    attr: &str,
    key: &str,
    inner: &str,
    declared: &str,
    accepts: ChunkEnumAccepts,
    value: Val<'_, '_>,
    cursor: &mut u32,
    errors: &mut Vec<VerifyError>,
) -> Result<(), ChunkError> {
    if !value.is_array()? {
        expects_list_error(attr, key, inner, &AttrDebug(value), errors);
        skip_children(value, cursor)?;
        return Ok(());
    }
    for_each_array_elem(value, cursor, |index, item, cursor| {
        if let Some(text) = item.as_str()? {
            if !accepts(text) {
                errors.push(err(&format!(
                    "attribute '{attr}' key '{key}' element {index} value '{text}' is not a declared {inner} (declared: {declared})"
                )));
            }
        } else {
            errors.push(err(&format!(
                "attribute '{attr}' key '{key}' element {index} expects {inner} (string enum), got {:?}",
                AttrDebug(item)
            )));
            skip_children(item, cursor)?;
        }
        Ok(())
    })
}

#[allow(dead_code)]
pub(crate) fn check_key_list_opaque(
    attr: &str,
    key: &str,
    inner: &str,
    value: Val<'_, '_>,
    cursor: &mut u32,
    errors: &mut Vec<VerifyError>,
) -> Result<(), ChunkError> {
    if !value.is_array()? {
        expects_list_error(attr, key, inner, &AttrDebug(value), errors);
        skip_children(value, cursor)?;
        return Ok(());
    }
    for_each_array_elem(value, cursor, |_, item, cursor| {
        check_finite(key, item, cursor, errors)
    })
}

#[allow(dead_code)]
pub(crate) fn check_key_list_primitive(
    attr: &str,
    key: &str,
    inner: &str,
    value: Val<'_, '_>,
    cursor: &mut u32,
    errors: &mut Vec<VerifyError>,
) -> Result<(), ChunkError> {
    if !value.is_array()? {
        expects_list_error(attr, key, inner, &AttrDebug(value), errors);
        skip_children(value, cursor)?;
        return Ok(());
    }
    for_each_array_elem(value, cursor, |index, item, cursor| {
        if !check_primitive_kind(inner, item)? {
            errors.push(err(&format!(
                "attribute '{attr}' key '{key}' element {index} expects {inner}, got {:?}",
                AttrDebug(item)
            )));
        }
        match inner {
            "str" | "bytes" | "bool" | "i64" | "unit" | "type" => {
                skip_children(item, cursor)?;
            }
            "f64" => {
                if let Some(number) = item.as_float()?
                    && !number.is_finite()
                {
                    super::non_finite_key_error(key, errors);
                }
                skip_children(item, cursor)?;
            }
            _ => check_finite(key, item, cursor, errors)?,
        }
        Ok(())
    })
}

#[allow(dead_code)]
pub(crate) fn check_primitive_kind(kind: &str, value: Val<'_, '_>) -> Result<bool, ChunkError> {
    Ok(match kind {
        "str" => value.is_str()?,
        "bytes" => value.is_bytes()?,
        "bool" => value.is_bool()?,
        "i64" => value.is_i64()?,
        "f64" => value.is_float()?,
        "unit" => value.is_unit()?,
        "type" => value.is_type()?,
        "list" | "dict" | "any" => true,
        kind if kind.starts_with("list<") => value.is_array()?,
        _ => value.is_dict()? || value.is_str()? || value.is_array()? || value.is_bytes()?,
    })
}

#[allow(dead_code)]
pub(crate) fn check_open_extra(
    attr: &str,
    key: &str,
    value: Val<'_, '_>,
    cursor: &mut u32,
    errors: &mut Vec<VerifyError>,
) -> Result<(), ChunkError> {
    if contains_non_finite(value, cursor)? {
        report_non_finite(&format!("{attr}.{attr}.{key}"), value, errors)?;
    }
    Ok(())
}

pub(crate) fn is_private_blob(key: &str) -> bool {
    is_engine_private_blob(key)
}

pub(crate) fn check_algorithm_options_record(
    view: &ChunkView<'_>,
    record: &OperationRecord,
    errors: &mut Vec<VerifyError>,
) -> Result<(), ChunkError> {
    let attr_end = record
        .attr_start
        .checked_add(record.attr_count)
        .ok_or(ChunkError::BadColumnBlock)?;
    let mut cursor = record.attr_start;
    let mut engine = None;
    let mut options = None;
    while cursor < attr_end {
        let (_, key_symbol, value) = view.attr_at(&mut cursor)?;
        let key = view.symbol(key_symbol)?;
        if key == "engine" {
            engine = Some(value);
        }
        if key == "options" {
            options = Some(value);
        }
        skip_children(value, &mut cursor)?;
    }
    if let (Some(engine), Some(options)) = (engine, options) {
        check_algorithm_options(engine, options, errors)?;
    }
    Ok(())
}

fn check_algorithm_options(
    engine: Val<'_, '_>,
    options: Val<'_, '_>,
    errors: &mut Vec<VerifyError>,
) -> Result<(), ChunkError> {
    let Some(engine) = engine.as_str()? else {
        return Ok(());
    };
    let Val::Node(options_node) = options else {
        return Ok(());
    };
    if options_node.record.kind != ATTR_DICT {
        return Ok(());
    }
    let Some(algorithm) = schema_gen::algorithm(engine) else {
        return Ok(());
    };
    let mut cursor = options_node
        .row
        .checked_add(1)
        .ok_or(ChunkError::BadColumnBlock)?;
    for_each_dict(options, &mut cursor, |key, _key_symbol, value, cursor| {
        match algorithm.options.iter().find(|option| option.name == key) {
            Some(option) => {
                if let Some(attr_type) = schema_gen::attr_type(option.kind)
                    && attr_type.shape == Shape::Enum
                {
                    let accepts = |text: &str| attr_type.open || attr_type.values.contains(&text);
                    if let Some(text) = value.as_str()? {
                        if !accepts(text) {
                            let declared = attr_type.values.join(", ");
                            errors.push(err(&format!(
                                "algorithm '{}' option '{key}' value '{text}' is not a declared {} (declared: {declared})",
                                algorithm.name, attr_type.name
                            )));
                        }
                    } else {
                        let declared = attr_type.values.join(", ");
                        errors.push(err(&format!(
                            "algorithm '{}' option '{key}' expects {} (string enum; declared: {declared}), got {:?}",
                            algorithm.name, attr_type.name, AttrDebug(value)
                        )));
                    }
                } else if !option_kind_ok(option.kind, value)? {
                    errors.push(err(&format!(
                        "algorithm '{}' option '{key}' expects {}, got {:?}",
                        algorithm.name,
                        option.kind,
                        AttrDebug(value)
                    )));
                }
            }
            None if algorithm.open => {}
            None => {
                let declared = algorithm
                    .options
                    .iter()
                    .map(|option| option.name)
                    .collect::<Vec<_>>()
                    .join(", ");
                errors.push(err(&format!(
                    "algorithm '{}' has no option '{key}' (declared: {declared})",
                    algorithm.name
                )));
            }
        }
        skip_children(value, cursor)
    })
}

pub(crate) fn option_kind_ok(kind: &str, value: Val<'_, '_>) -> Result<bool, ChunkError> {
    Ok(match kind {
        "str" => value.is_str()?,
        "i64" => value.is_i64()?,
        "f64" => value.is_float()?,
        "bool" => value.is_bool()?,
        "bytes" => value.is_bytes()?,
        "list" => value.is_array()?,
        "dict" => value.is_dict()?,
        _ => true,
    })
}

pub(crate) fn check_metadata_blobs(
    value: Val<'_, '_>,
    errors: &mut Vec<VerifyError>,
) -> Result<(), ChunkError> {
    let Val::Node(node) = value else {
        return Ok(());
    };
    if node.record.kind != ATTR_DICT {
        return Ok(());
    }
    let mut cursor = node.row.checked_add(1).ok_or(ChunkError::BadColumnBlock)?;
    for_each_dict(value, &mut cursor, |key, _key_symbol, item, cursor| {
        if is_engine_private_blob(key) {
            errors.push(err(&format!(
                "layout op metadata must not carry engine-private blob '{key}'"
            )));
        }
        skip_children(item, cursor)
    })
}

#[derive(Clone, Copy)]
pub(crate) struct AttrRef<'m, 'a> {
    view: &'m ChunkView<'a>,
    row: u32,
    record: AttributeRecord,
}

#[derive(Clone, Copy)]
pub(crate) enum Val<'m, 'a> {
    Node(AttrRef<'m, 'a>),
    Float(f64),
    Int(i64),
    Bool(bool),
    FloatSlice(&'a [u8]),
}

impl<'m, 'a> Val<'m, 'a> {
    #[inline(always)]
    fn kind(&self) -> Option<u8> {
        match self {
            Val::Node(node) => Some(node.record.kind),
            _ => None,
        }
    }

    pub(crate) fn as_float(&self) -> Result<Option<f64>, ChunkError> {
        match self {
            Val::Float(number) => Ok(Some(*number)),
            Val::Node(node) => {
                let record = node.record;
                if record.kind == ATTR_FLOAT {
                    Ok(Some(f64::from_bits(record.bits)))
                } else {
                    Ok(None)
                }
            }
            _ => Ok(None),
        }
    }

    pub(crate) fn as_str(&self) -> Result<Option<&'a str>, ChunkError> {
        let Val::Node(node) = self else {
            return Ok(None);
        };
        let record = node.record;
        if record.kind != ATTR_STR {
            return Ok(None);
        }
        let symbol = SymbolId(record.bits as u32);
        node.view.symbol(symbol).map(Some)
    }

    #[inline(always)]
    pub(crate) fn is_unit(&self) -> Result<bool, ChunkError> {
        Ok(self.kind() == Some(ATTR_UNIT))
    }

    #[inline(always)]
    pub(crate) fn is_bool(&self) -> Result<bool, ChunkError> {
        Ok(matches!(self, Val::Bool(_)) || self.kind() == Some(ATTR_BOOL))
    }

    #[inline(always)]
    pub(crate) fn is_i64(&self) -> Result<bool, ChunkError> {
        Ok(matches!(self, Val::Int(_)) || self.kind() == Some(ATTR_INT))
    }

    #[inline(always)]
    pub(crate) fn is_float(&self) -> Result<bool, ChunkError> {
        Ok(matches!(self, Val::Float(_)) || self.kind() == Some(ATTR_FLOAT))
    }

    #[inline(always)]
    pub(crate) fn is_str(&self) -> Result<bool, ChunkError> {
        Ok(self.kind() == Some(ATTR_STR))
    }

    #[inline(always)]
    pub(crate) fn is_bytes(&self) -> Result<bool, ChunkError> {
        Ok(self.kind() == Some(ATTR_BYTES))
    }

    #[inline(always)]
    pub(crate) fn is_type(&self) -> Result<bool, ChunkError> {
        Ok(self.kind() == Some(ATTR_TYPE))
    }

    #[inline(always)]
    pub(crate) fn is_dict(&self) -> Result<bool, ChunkError> {
        Ok(self.kind() == Some(ATTR_DICT))
    }

    #[inline(always)]
    pub(crate) fn is_array(&self) -> Result<bool, ChunkError> {
        Ok(match self {
            Val::FloatSlice(_) => true,
            Val::Node(_) => matches!(
                self.kind(),
                Some(
                    ATTR_ARRAY
                        | ATTR_F64_ARRAY
                        | ATTR_I64_ARRAY
                        | ATTR_U32_ARRAY
                        | ATTR_BOOL_ARRAY
                        | ATTR_F64_MATRIX
                )
            ),
            _ => false,
        })
    }

    #[inline(always)]
    pub(crate) fn dict_len(&self) -> Result<u32, ChunkError> {
        let Val::Node(node) = self else {
            return Ok(0);
        };
        if node.record.kind == ATTR_DICT {
            Ok(node.record.child_count)
        } else {
            Ok(0)
        }
    }

    #[inline(always)]
    pub(crate) fn next_dict_entry(
        &self,
        cursor: &mut u32,
    ) -> Result<(u16, SymbolId, Val<'m, 'a>), ChunkError> {
        let Val::Node(node) = self else {
            return Err(ChunkError::BadColumnBlock);
        };
        let child = node.view.attr(*cursor)?;
        *cursor += 1;
        let key_symbol = child.record.key;
        let key_id = node.view.key_id(key_symbol)?;
        Ok((key_id, key_symbol, Val::Node(child)))
    }

    #[inline(always)]
    pub(crate) fn key_name(&self, symbol: SymbolId) -> Result<&'a str, ChunkError> {
        match self {
            Val::Node(node) => node.view.symbol(symbol),
            _ => Err(ChunkError::BadColumnBlock),
        }
    }
}

fn skip_one(view: &ChunkView<'_>, row: u32) -> Result<u32, ChunkError> {
    let record = view.attr_record(row)?;
    skip_record(view, row, record)
}

fn skip_record(view: &ChunkView<'_>, row: u32, record: AttributeRecord) -> Result<u32, ChunkError> {
    let mut next = row.checked_add(1).ok_or(ChunkError::BadColumnBlock)?;
    if matches!(record.kind, ATTR_ARRAY | ATTR_DICT) {
        for _ in 0..record.child_count {
            next = skip_one(view, next)?;
        }
    }
    Ok(next)
}

#[inline(always)]
pub(crate) fn skip_children(value: Val<'_, '_>, cursor: &mut u32) -> Result<(), ChunkError> {
    if let Val::Node(node) = value
        && matches!(node.record.kind, ATTR_ARRAY | ATTR_DICT)
    {
        for _ in 0..node.record.child_count {
            *cursor = skip_one(node.view, *cursor)?;
        }
    }
    Ok(())
}

#[inline(always)]
fn dense_bytes<'a>(
    view: &ChunkView<'a>,
    record: &AttributeRecord,
    width: usize,
) -> Result<&'a [u8], ChunkError> {
    let (start, len) = unpack_range(record.bits);
    let bytes = view.attr_bytes.raw_bytes(start, len)?;
    let expected =
        (record.child_count as usize)
            .checked_mul(width)
            .ok_or(ChunkError::LengthMismatch {
                expected: usize::MAX,
                actual: len,
            })?;
    if record.kind == ATTR_F64_MATRIX {
        if record.child_count == 0 || expected == 0 || len % expected != 0 {
            return Err(ChunkError::LengthMismatch {
                expected,
                actual: len,
            });
        }
    } else if len != expected {
        return Err(ChunkError::LengthMismatch {
            expected,
            actual: len,
        });
    }
    Ok(bytes)
}

#[inline(always)]
pub(crate) fn for_each_array_elem<'m, 'a>(
    value: Val<'m, 'a>,
    cursor: &mut u32,
    mut f: impl FnMut(usize, Val<'m, 'a>, &mut u32) -> Result<(), ChunkError>,
) -> Result<(), ChunkError> {
    match value {
        Val::FloatSlice(bytes) => {
            if bytes.len() % 8 != 0 {
                return Err(ChunkError::LengthMismatch {
                    expected: bytes.len() / 8 * 8,
                    actual: bytes.len(),
                });
            }
            for (index, chunk) in bytes.as_chunks::<8>().0.iter().enumerate() {
                f(index, Val::Float(f64::from_le_bytes(*chunk)), cursor)?;
            }
        }
        Val::Node(node) => {
            let record = node.record;
            match record.kind {
                ATTR_ARRAY => {
                    for index in 0..record.child_count as usize {
                        let child = node.view.attr(*cursor)?;
                        *cursor += 1;
                        f(index, Val::Node(child), cursor)?;
                    }
                }
                ATTR_F64_ARRAY => {
                    let bytes = dense_bytes(node.view, &record, 8)?;
                    for (index, chunk) in bytes.as_chunks::<8>().0.iter().enumerate() {
                        f(index, Val::Float(f64::from_le_bytes(*chunk)), cursor)?;
                    }
                }
                ATTR_I64_ARRAY => {
                    let bytes = dense_bytes(node.view, &record, 8)?;
                    for (index, chunk) in bytes.as_chunks::<8>().0.iter().enumerate() {
                        f(index, Val::Int(i64::from_le_bytes(*chunk)), cursor)?;
                    }
                }
                ATTR_U32_ARRAY => {
                    let bytes = dense_bytes(node.view, &record, 4)?;
                    for (index, chunk) in bytes.as_chunks::<4>().0.iter().enumerate() {
                        f(
                            index,
                            Val::Int(i64::from(u32::from_le_bytes(*chunk))),
                            cursor,
                        )?;
                    }
                }
                ATTR_BOOL_ARRAY => {
                    let bytes = dense_bytes(node.view, &record, 1)?;
                    for (index, byte) in bytes.iter().enumerate() {
                        f(index, Val::Bool(*byte != 0), cursor)?;
                    }
                }
                ATTR_F64_MATRIX => {
                    let bytes = dense_bytes(node.view, &record, 8)?;
                    let rows = record.child_count as usize;
                    let row_len = bytes.len() / rows;
                    for index in 0..rows {
                        let start = index * row_len;
                        f(
                            index,
                            Val::FloatSlice(&bytes[start..start + row_len]),
                            cursor,
                        )?;
                    }
                }
                _ => {}
            }
        }
        Val::Float(_) | Val::Int(_) | Val::Bool(_) => {}
    }
    Ok(())
}

#[inline(always)]
pub(crate) fn for_each_dict<'m, 'a>(
    value: Val<'m, 'a>,
    cursor: &mut u32,
    mut f: impl FnMut(&'a str, SymbolId, Val<'m, 'a>, &mut u32) -> Result<(), ChunkError>,
) -> Result<(), ChunkError> {
    let Val::Node(node) = value else {
        return Ok(());
    };
    let record = node.record;
    if record.kind != ATTR_DICT {
        return Ok(());
    }
    for _ in 0..record.child_count {
        let child = node.view.attr(*cursor)?;
        *cursor += 1;
        let key = node.view.symbol(child.record.key)?;
        f(key, child.record.key, Val::Node(child), cursor)?;
    }
    Ok(())
}

fn scan_non_finite_children(
    view: &ChunkView<'_>,
    start_row: u32,
    child_count: u32,
    found: &mut bool,
) -> Result<u32, ChunkError> {
    let records = view.attrs.records();
    let start = (start_row as usize)
        .checked_mul(ATTR_ROW_LEN)
        .ok_or(ChunkError::BadColumnBlock)?;
    let rest = view
        .attrs
        .payload()
        .get(start..)
        .ok_or(ChunkError::RowOutOfRange {
            row: start_row,
            records,
        })?;
    let (rows, _) = rest.as_chunks::<ATTR_ROW_LEN>();
    let mut rows = rows.iter();
    let mut stack = [0u32; 64];
    let mut spill: Vec<u32> = Vec::new();
    let mut depth = 0usize;
    let mut pending = child_count;
    let mut consumed = 0u32;
    while pending > 0 {
        let bytes = rows.next().ok_or(ChunkError::LengthMismatch {
            expected: (start_row as usize)
                .saturating_add(consumed as usize)
                .saturating_add(1)
                .saturating_mul(ATTR_ROW_LEN),
            actual: view.attrs.payload().len(),
        })?;
        consumed = consumed.checked_add(1).ok_or(ChunkError::BadColumnBlock)?;
        pending -= 1;
        let kind = read_u8(bytes, ATTR_OFFSETS[schema_gen::ATTRIBUTE_RECORD_KIND_COL]);
        let bits = read_u64(bytes, ATTR_OFFSETS[schema_gen::ATTRIBUTE_RECORD_BITS_COL]);
        let children = read_u32(
            bytes,
            ATTR_OFFSETS[schema_gen::ATTRIBUTE_RECORD_CHILD_COUNT_COL],
        );
        match kind {
            ATTR_FLOAT => {
                if !f64::from_bits(bits).is_finite() {
                    *found = true;
                }
            }
            ATTR_F64_ARRAY | ATTR_F64_MATRIX => {
                let record = AttributeRecord {
                    kind,
                    key: SymbolId::default(),
                    bits,
                    child_count: children,
                };
                let bytes = dense_bytes(view, &record, 8)?;
                if bytes
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .any(|chunk| !f64::from_le_bytes(*chunk).is_finite())
                {
                    *found = true;
                }
            }
            ATTR_ARRAY | ATTR_DICT if children > 0 => {
                if depth < stack.len() {
                    stack[depth] = pending;
                } else {
                    if depth == stack.len() {
                        spill.extend_from_slice(&stack);
                    }
                    spill.push(pending);
                }
                depth += 1;
                pending = children;
            }
            _ => {}
        }
        while pending == 0 && depth > 0 {
            depth -= 1;
            pending = if depth < stack.len() {
                stack[depth]
            } else {
                spill[depth - stack.len()]
            };
        }
    }
    start_row
        .checked_add(consumed)
        .ok_or(ChunkError::BadColumnBlock)
}

fn contains_non_finite(value: Val<'_, '_>, cursor: &mut u32) -> Result<bool, ChunkError> {
    match value {
        Val::Float(number) => Ok(!number.is_finite()),
        Val::Int(_) | Val::Bool(_) => Ok(false),
        Val::FloatSlice(bytes) => {
            if bytes.len() % 8 != 0 {
                return Err(ChunkError::LengthMismatch {
                    expected: bytes.len() / 8 * 8,
                    actual: bytes.len(),
                });
            }
            Ok(bytes
                .as_chunks::<8>()
                .0
                .iter()
                .any(|chunk| !f64::from_le_bytes(*chunk).is_finite()))
        }
        Val::Node(node) => match node.record.kind {
            ATTR_FLOAT => Ok(!f64::from_bits(node.record.bits).is_finite()),
            ATTR_F64_ARRAY | ATTR_F64_MATRIX => {
                let bytes = dense_bytes(node.view, &node.record, 8)?;
                Ok(bytes
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .any(|chunk| !f64::from_le_bytes(*chunk).is_finite()))
            }
            ATTR_I64_ARRAY | ATTR_U32_ARRAY | ATTR_BOOL_ARRAY => Ok(false),
            ATTR_ARRAY | ATTR_DICT => {
                let mut found = false;
                let end = scan_non_finite_children(
                    node.view,
                    *cursor,
                    node.record.child_count,
                    &mut found,
                )?;
                *cursor = end;
                Ok(found)
            }
            _ => Ok(false),
        },
    }
}

#[inline(always)]
fn check_finite(
    key: &str,
    value: Val<'_, '_>,
    cursor: &mut u32,
    errors: &mut Vec<VerifyError>,
) -> Result<(), ChunkError> {
    if let Val::Node(node) = value {
        match node.record.kind {
            ATTR_FLOAT => {
                if !f64::from_bits(node.record.bits).is_finite() {
                    errors.push(err(&format!("attribute '{key}' has non-finite float")));
                }
                return Ok(());
            }
            ATTR_F64_ARRAY | ATTR_F64_MATRIX => {
                let bytes = dense_bytes(node.view, &node.record, 8)?;
                let non_finite = bytes
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .any(|chunk| !f64::from_le_bytes(*chunk).is_finite());
                if non_finite {
                    report_non_finite(key, value, errors)?;
                }
                return Ok(());
            }
            _ => {}
        }
    }
    if contains_non_finite(value, cursor)? {
        report_non_finite(key, value, errors)?;
    }
    Ok(())
}

fn report_non_finite(
    key: &str,
    value: Val<'_, '_>,
    errors: &mut Vec<VerifyError>,
) -> Result<(), ChunkError> {
    match value {
        Val::Float(number) => {
            if !number.is_finite() {
                errors.push(err(&format!("attribute '{key}' has non-finite float")));
            }
        }
        Val::FloatSlice(bytes) => {
            if bytes.len() % 8 != 0 {
                return Err(ChunkError::LengthMismatch {
                    expected: bytes.len() / 8 * 8,
                    actual: bytes.len(),
                });
            }
            for (index, chunk) in bytes.as_chunks::<8>().0.iter().enumerate() {
                if !f64::from_le_bytes(*chunk).is_finite() {
                    errors.push(err(&format!(
                        "attribute '{key}[{index}]' has non-finite float"
                    )));
                }
            }
        }
        Val::Int(_) | Val::Bool(_) => {}
        Val::Node(node) => {
            let record = node.record;
            match record.kind {
                ATTR_FLOAT => {
                    if !f64::from_bits(record.bits).is_finite() {
                        errors.push(err(&format!("attribute '{key}' has non-finite float")));
                    }
                }
                ATTR_F64_ARRAY => {
                    let bytes = dense_bytes(node.view, &record, 8)?;
                    for (index, chunk) in bytes.as_chunks::<8>().0.iter().enumerate() {
                        if !f64::from_le_bytes(*chunk).is_finite() {
                            errors.push(err(&format!(
                                "attribute '{key}[{index}]' has non-finite float"
                            )));
                        }
                    }
                }
                ATTR_F64_MATRIX => {
                    let bytes = dense_bytes(node.view, &record, 8)?;
                    let rows = record.child_count as usize;
                    let row_len = bytes.len() / rows;
                    let cols = row_len / 8;
                    for row in 0..rows {
                        for col in 0..cols {
                            let at = row * row_len + col * 8;
                            let number = f64::from_le_bytes([
                                bytes[at],
                                bytes[at + 1],
                                bytes[at + 2],
                                bytes[at + 3],
                                bytes[at + 4],
                                bytes[at + 5],
                                bytes[at + 6],
                                bytes[at + 7],
                            ]);
                            if !number.is_finite() {
                                errors.push(err(&format!(
                                    "attribute '{key}[{row}][{col}]' has non-finite float"
                                )));
                            }
                        }
                    }
                }
                ATTR_ARRAY => {
                    let mut cursor = node.row.checked_add(1).ok_or(ChunkError::BadColumnBlock)?;
                    for_each_array_elem(value, &mut cursor, |index, item, cursor| {
                        report_non_finite(&format!("{key}[{index}]"), item, errors)?;
                        skip_children(item, cursor)
                    })?;
                }
                ATTR_DICT => {
                    let mut cursor = node.row.checked_add(1).ok_or(ChunkError::BadColumnBlock)?;
                    for_each_dict(
                        value,
                        &mut cursor,
                        |child_key, _key_symbol, item, cursor| {
                            report_non_finite(&format!("{key}.{child_key}"), item, errors)?;
                            skip_children(item, cursor)
                        },
                    )?;
                }
                _ => {}
            }
        }
    }
    Ok(())
}

struct AttrDebug<'m, 'a>(Val<'m, 'a>);

impl fmt::Debug for AttrDebug<'_, '_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match debug_val(self.0) {
            Ok(text) => f.write_str(&text),
            Err(_) => f.write_str("<chunk-error>"),
        }
    }
}

fn debug_val(value: Val<'_, '_>) -> Result<String, ChunkError> {
    let mut out = String::new();
    write_val(&mut out, value)?;
    Ok(out)
}

fn write_val(out: &mut String, value: Val<'_, '_>) -> Result<(), ChunkError> {
    use std::fmt::Write as _;
    match value {
        Val::Float(number) => {
            let _ = write!(out, "Float({number:?})");
        }
        Val::Int(number) => {
            let _ = write!(out, "Int({number})");
        }
        Val::Bool(flag) => {
            let _ = write!(out, "Bool({flag:?})");
        }
        Val::FloatSlice(bytes) => {
            out.push_str("Array([");
            let mut first = true;
            if bytes.len() % 8 != 0 {
                return Err(ChunkError::LengthMismatch {
                    expected: bytes.len() / 8 * 8,
                    actual: bytes.len(),
                });
            }
            for chunk in bytes.as_chunks::<8>().0 {
                if !first {
                    out.push_str(", ");
                }
                first = false;
                let _ = write!(out, "Float({:?})", f64::from_le_bytes(*chunk));
            }
            out.push_str("])");
        }
        Val::Node(node) => {
            let record = node.record;
            match record.kind {
                ATTR_UNIT => out.push_str("Unit"),
                ATTR_BOOL => {
                    let _ = write!(out, "Bool({})", record.bits != 0);
                }
                ATTR_INT => {
                    let _ = write!(out, "Int({})", record.bits as i64);
                }
                ATTR_FLOAT => {
                    let _ = write!(out, "Float({:?})", f64::from_bits(record.bits));
                }
                ATTR_STR => {
                    let text = node.view.symbol(SymbolId(record.bits as u32))?;
                    let _ = write!(out, "Str({text:?})");
                }
                ATTR_BYTES => {
                    let (start, len) = unpack_range(record.bits);
                    let bytes = node.view.attr_bytes.raw_bytes(start, len)?;
                    let _ = write!(out, "Bytes({bytes:?})");
                }
                ATTR_TYPE => {
                    let name = node.view.symbol(SymbolId(record.bits as u32))?;
                    let _ = write!(out, "Type(Named({name:?}))");
                }
                ATTR_ARRAY | ATTR_F64_ARRAY | ATTR_I64_ARRAY | ATTR_U32_ARRAY | ATTR_BOOL_ARRAY
                | ATTR_F64_MATRIX => {
                    out.push_str("Array([");
                    let mut first = true;
                    let mut cursor = node.row.checked_add(1).ok_or(ChunkError::BadColumnBlock)?;
                    for_each_array_elem(value, &mut cursor, |_, item, cursor| {
                        if !first {
                            out.push_str(", ");
                        }
                        first = false;
                        write_val(out, item)?;
                        skip_children(item, cursor)
                    })?;
                    out.push_str("])");
                }
                ATTR_DICT => {
                    out.push_str("Dict({");
                    let mut first = true;
                    let mut cursor = node.row.checked_add(1).ok_or(ChunkError::BadColumnBlock)?;
                    for_each_dict(value, &mut cursor, |key, _key_symbol, item, cursor| {
                        if !first {
                            out.push_str(", ");
                        }
                        first = false;
                        let _ = write!(out, "{key:?}: ");
                        write_val(out, item)?;
                        skip_children(item, cursor)
                    })?;
                    out.push_str("})");
                }
                other => {
                    let _ = write!(out, "<unknown-kind-{other}>");
                }
            }
        }
    }
    Ok(())
}
