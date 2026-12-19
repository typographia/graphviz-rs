//! Arena-native, wire-format-ready IR storage kernel (T-010, GOAL.md I10).
//!
//! The kernel is deliberately small and dependency-free:
//!
//! - [`Pool`] is a byte arena used while a new chunk is being built;
//! - [`Chunk`] is an immutable byte buffer: a self-describing header
//!   (kind / record count / row length / column descriptors) followed by
//!   fixed-width, little-endian records;
//! - [`ChunkRef`] borrows an arbitrary byte slice and decodes records on
//!   demand.  Reading never reinterprets bytes and never uses `unsafe`;
//! - [`ChunkDir`] is the directory of chunks that make up one module;
//! - [`Index`] maps stable element ids to the chunk+row holding their latest
//!   record and interns symbol strings, so an appended revision is visible
//!   without rewriting earlier chunks.
//!
//! Chunk memory can therefore live in an `Arc<[u8]>`, an mmap, a `Bytes`
//! buffer or wasm linear memory: the read path only borrows.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

const MAGIC: [u8; 4] = *b"DICH";
const VERSION: u16 = 1;
const HEADER_LEN: usize = 20;

/// Stable identity of a chunk inside one module revision.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChunkId(pub u32);

/// Interned string identity.  The numeric value is an implementation detail
/// and must never influence output ordering or hashing (GOAL.md I8).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SymbolId(pub u32);

/// Application-level element identity (node/edge/cluster/...).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ElementId(pub u64);

/// Chunk record family.  The value is part of the wire format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u16)]
pub enum ChunkKind {
    Document = 1,
    Element = 2,
    Attribute = 3,
    Layout = 4,
    Draw = 5,
    Extension = 6,
}

impl ChunkKind {
    pub fn from_u16(value: u16) -> Result<ChunkKind, ChunkError> {
        Ok(match value {
            1 => ChunkKind::Document,
            2 => ChunkKind::Element,
            3 => ChunkKind::Attribute,
            4 => ChunkKind::Layout,
            5 => ChunkKind::Draw,
            6 => ChunkKind::Extension,
            other => return Err(ChunkError::UnknownKind(other)),
        })
    }

    pub fn as_u16(self) -> u16 {
        self as u16
    }
}

/// Column wire type.  Every type has a fixed width, which keeps records
/// fixed-stride and makes `nth` access an offset computation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ColumnType {
    U8 = 1,
    U16 = 2,
    U32 = 3,
    U64 = 4,
    I32 = 5,
    I64 = 6,
    F64 = 7,
    Bool = 8,
    Symbol = 9,
}

impl ColumnType {
    pub fn width(self) -> usize {
        match self {
            ColumnType::U8 | ColumnType::Bool => 1,
            ColumnType::U16 => 2,
            ColumnType::U32 | ColumnType::I32 | ColumnType::Symbol => 4,
            ColumnType::U64 | ColumnType::I64 | ColumnType::F64 => 8,
        }
    }

    fn from_u8(value: u8) -> Result<ColumnType, ChunkError> {
        Ok(match value {
            1 => ColumnType::U8,
            2 => ColumnType::U16,
            3 => ColumnType::U32,
            4 => ColumnType::U64,
            5 => ColumnType::I32,
            6 => ColumnType::I64,
            7 => ColumnType::F64,
            8 => ColumnType::Bool,
            9 => ColumnType::Symbol,
            other => return Err(ChunkError::UnknownColumnType(other)),
        })
    }
}

/// Declarative column layout used when building a chunk.
#[derive(Clone, Copy, Debug)]
pub struct ColumnSpec {
    pub name: &'static str,
    pub ty: ColumnType,
}

impl ColumnSpec {
    pub const fn new(name: &'static str, ty: ColumnType) -> ColumnSpec {
        ColumnSpec { name, ty }
    }
}

/// Value written into a single row cell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cell {
    U8(u8),
    U16(u16),
    U32(u32),
    U64(u64),
    I32(i32),
    I64(i64),
    F64(f64),
    Bool(bool),
    Symbol(SymbolId),
}

impl Cell {
    fn matches(self, ty: ColumnType) -> bool {
        matches!(
            (self, ty),
            (Cell::U8(_), ColumnType::U8)
                | (Cell::U16(_), ColumnType::U16)
                | (Cell::U32(_), ColumnType::U32)
                | (Cell::U64(_), ColumnType::U64)
                | (Cell::I32(_), ColumnType::I32)
                | (Cell::I64(_), ColumnType::I64)
                | (Cell::F64(_), ColumnType::F64)
                | (Cell::Bool(_), ColumnType::Bool)
                | (Cell::Symbol(_), ColumnType::Symbol)
        )
    }

    fn write_into(self, out: &mut [u8]) {
        match self {
            Cell::U8(v) => out[0] = v,
            Cell::U16(v) => out.copy_from_slice(&v.to_le_bytes()),
            Cell::U32(v) => out.copy_from_slice(&v.to_le_bytes()),
            Cell::U64(v) => out.copy_from_slice(&v.to_le_bytes()),
            Cell::I32(v) => out.copy_from_slice(&v.to_le_bytes()),
            Cell::I64(v) => out.copy_from_slice(&v.to_le_bytes()),
            Cell::F64(v) => out.copy_from_slice(&v.to_le_bytes()),
            Cell::Bool(v) => out[0] = u8::from(v),
            Cell::Symbol(v) => out.copy_from_slice(&v.0.to_le_bytes()),
        }
    }
}

/// Errors produced when parsing untrusted chunk bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChunkError {
    TooShort,
    BadMagic,
    UnsupportedVersion(u16),
    UnknownKind(u16),
    UnknownColumnType(u8),
    BadColumnBlock,
    ColumnCount,
    LengthMismatch {
        expected: usize,
        actual: usize,
    },
    RowOutOfRange {
        row: u32,
        records: u32,
    },
    ColumnUnknown(String),
    ColumnTypeMismatch {
        column: String,
        expected: ColumnType,
    },
    NonUtf8ColumnName,
    UnknownSymbol(SymbolId),
}

impl fmt::Display for ChunkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ChunkError::TooShort => write!(f, "chunk is shorter than its header"),
            ChunkError::BadMagic => write!(f, "chunk magic mismatch"),
            ChunkError::UnsupportedVersion(v) => write!(f, "unsupported chunk version {v}"),
            ChunkError::UnknownKind(k) => write!(f, "unknown chunk kind {k}"),
            ChunkError::UnknownColumnType(t) => write!(f, "unknown column type {t}"),
            ChunkError::BadColumnBlock => write!(f, "malformed column descriptor block"),
            ChunkError::ColumnCount => write!(f, "column count mismatch"),
            ChunkError::LengthMismatch { expected, actual } => {
                write!(f, "length mismatch: expected {expected}, got {actual}")
            }
            ChunkError::RowOutOfRange { row, records } => {
                write!(f, "row {row} out of range (chunk has {records} records)")
            }
            ChunkError::ColumnUnknown(name) => write!(f, "unknown column '{name}'"),
            ChunkError::ColumnTypeMismatch { column, expected } => {
                write!(f, "column '{column}' is not {expected:?}")
            }
            ChunkError::NonUtf8ColumnName => write!(f, "column name is not valid UTF-8"),
            ChunkError::UnknownSymbol(id) => write!(f, "unknown symbol {:?}", id.0),
        }
    }
}

impl std::error::Error for ChunkError {}

/// Byte arena used while building a chunk.  Existing bytes are never
/// invalidated; growth only appends.
#[derive(Clone, Debug, Default)]
pub struct Pool {
    bytes: Vec<u8>,
}

impl Pool {
    pub fn new() -> Pool {
        Pool { bytes: Vec::new() }
    }

    pub fn with_capacity(capacity: usize) -> Pool {
        Pool {
            bytes: Vec::with_capacity(capacity),
        }
    }

    /// Append bytes and return the range they occupy.
    pub fn write(&mut self, bytes: &[u8]) -> std::ops::Range<usize> {
        let start = self.bytes.len();
        self.bytes.extend_from_slice(bytes);
        start..self.bytes.len()
    }

    /// Append `len` zeroed bytes and return the range (used to reserve a row
    /// before its cells are filled in).
    pub fn write_zeroes(&mut self, len: usize) -> std::ops::Range<usize> {
        let start = self.bytes.len();
        self.bytes.resize(start + len, 0);
        start..self.bytes.len()
    }

    /// Patch bytes previously obtained from [`Pool::write`] /
    /// [`Pool::write_zeroes`].
    pub fn set(&mut self, range: std::ops::Range<usize>, bytes: &[u8]) {
        debug_assert_eq!(range.len(), bytes.len());
        debug_assert!(range.end <= self.bytes.len());
        self.bytes[range].copy_from_slice(bytes);
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// Freeze a slice of the pool into an immutable chunk.  This is the only
    /// place where chunk bytes are copied out of the arena.
    pub fn freeze(
        &self,
        range: std::ops::Range<usize>,
        kind: ChunkKind,
        spec: &[ColumnSpec],
        record_count: u32,
    ) -> Result<Chunk, ChunkError> {
        let mut out = Vec::with_capacity(HEADER_LEN + descriptor_len(spec) + range.len());
        out.extend_from_slice(&MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.extend_from_slice(&kind.as_u16().to_le_bytes());
        out.extend_from_slice(&record_count.to_le_bytes());
        out.extend_from_slice(&(row_len(spec) as u32).to_le_bytes());
        out.extend_from_slice(&(spec.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        for column in spec {
            out.push(column.ty as u8);
            out.push(column.ty.width() as u8);
            out.push(column.name.len().min(u8::MAX as usize) as u8);
            out.extend_from_slice(&column.name.as_bytes()[..column.name.len().min(255)]);
        }
        out.extend_from_slice(&self.bytes[range]);
        Chunk::from_bytes(out)
    }
}

fn row_len(spec: &[ColumnSpec]) -> usize {
    spec.iter().map(|c| c.ty.width()).sum()
}

fn descriptor_len(spec: &[ColumnSpec]) -> usize {
    spec.iter()
        .map(|c| 3 + c.name.len().min(u8::MAX as usize))
        .sum()
}

#[derive(Clone, Debug)]
struct ColumnMeta {
    name: String,
    ty: ColumnType,
    offset: usize,
}

#[derive(Clone, Debug)]
struct Meta {
    kind: ChunkKind,
    records: u32,
    row_len: usize,
    columns: Vec<ColumnMeta>,
    payload_offset: usize,
    payload_len: usize,
}

impl Meta {
    fn parse(bytes: &[u8]) -> Result<Meta, ChunkError> {
        if bytes.len() < HEADER_LEN {
            return Err(ChunkError::TooShort);
        }
        if bytes[0..4] != MAGIC {
            return Err(ChunkError::BadMagic);
        }
        let version = u16::from_le_bytes([bytes[4], bytes[5]]);
        if version != VERSION {
            return Err(ChunkError::UnsupportedVersion(version));
        }
        let kind = ChunkKind::from_u16(u16::from_le_bytes([bytes[6], bytes[7]]))?;
        let records = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
        let row_len = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
        let column_count = u16::from_le_bytes([bytes[16], bytes[17]]) as usize;
        let mut cursor = HEADER_LEN;
        let mut columns = Vec::with_capacity(column_count);
        let mut offset = 0usize;
        for _ in 0..column_count {
            if cursor + 3 > bytes.len() {
                return Err(ChunkError::BadColumnBlock);
            }
            let ty = ColumnType::from_u8(bytes[cursor])?;
            let width = bytes[cursor + 1] as usize;
            let name_len = bytes[cursor + 2] as usize;
            cursor += 3;
            if width != ty.width() || cursor + name_len > bytes.len() {
                return Err(ChunkError::BadColumnBlock);
            }
            let name = std::str::from_utf8(&bytes[cursor..cursor + name_len])
                .map_err(|_| ChunkError::NonUtf8ColumnName)?
                .to_string();
            cursor += name_len;
            columns.push(ColumnMeta { name, ty, offset });
            offset += width;
        }
        if offset != row_len {
            return Err(ChunkError::LengthMismatch {
                expected: row_len,
                actual: offset,
            });
        }
        let payload_len = records as usize * row_len;
        if cursor + payload_len != bytes.len() {
            return Err(ChunkError::LengthMismatch {
                expected: cursor + payload_len,
                actual: bytes.len(),
            });
        }
        Ok(Meta {
            kind,
            records,
            row_len,
            columns,
            payload_offset: cursor,
            payload_len,
        })
    }

    fn column(&self, name: &str) -> Result<&ColumnMeta, ChunkError> {
        self.columns
            .iter()
            .find(|column| column.name == name)
            .ok_or_else(|| ChunkError::ColumnUnknown(name.to_string()))
    }

    fn cell<'a>(&self, payload: &'a [u8], column: &ColumnMeta, row: u32) -> &'a [u8] {
        let start = column.offset + row as usize * self.row_len;
        &payload[start..start + column.ty.width()]
    }
}

fn expect_type(column: &ColumnMeta, ty: ColumnType) -> Result<(), ChunkError> {
    if column.ty == ty {
        Ok(())
    } else {
        Err(ChunkError::ColumnTypeMismatch {
            column: column.name.clone(),
            expected: ty,
        })
    }
}

/// Borrowed, zero-copy view over chunk bytes.
#[derive(Clone, Debug)]
pub struct ChunkRef<'a> {
    meta: Meta,
    bytes: &'a [u8],
}

impl<'a> ChunkRef<'a> {
    /// Parse (but do not copy) chunk bytes from any buffer.
    pub fn parse(bytes: &'a [u8]) -> Result<ChunkRef<'a>, ChunkError> {
        Ok(ChunkRef {
            meta: Meta::parse(bytes)?,
            bytes,
        })
    }

    pub fn kind(&self) -> ChunkKind {
        self.meta.kind
    }

    pub fn records(&self) -> u32 {
        self.meta.records
    }

    pub fn row_len(&self) -> usize {
        self.meta.row_len
    }

    pub fn columns(&self) -> impl Iterator<Item = (&str, ColumnType)> {
        self.meta.columns.iter().map(|c| (c.name.as_str(), c.ty))
    }

    pub fn payload(&self) -> &'a [u8] {
        &self.bytes[self.meta.payload_offset..self.meta.payload_offset + self.meta.payload_len]
    }

    fn check_row(&self, row: u32) -> Result<(), ChunkError> {
        if row >= self.meta.records {
            Err(ChunkError::RowOutOfRange {
                row,
                records: self.meta.records,
            })
        } else {
            Ok(())
        }
    }

    pub fn u8_at(&self, column: &str, row: u32) -> Result<u8, ChunkError> {
        self.check_row(row)?;
        let meta = self.meta.column(column)?;
        expect_type(meta, ColumnType::U8)?;
        Ok(self.meta.cell(self.payload(), meta, row)[0])
    }

    pub fn u16_at(&self, column: &str, row: u32) -> Result<u16, ChunkError> {
        self.check_row(row)?;
        let meta = self.meta.column(column)?;
        expect_type(meta, ColumnType::U16)?;
        let bytes = self.meta.cell(self.payload(), meta, row);
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    pub fn u32_at(&self, column: &str, row: u32) -> Result<u32, ChunkError> {
        self.check_row(row)?;
        let meta = self.meta.column(column)?;
        expect_type(meta, ColumnType::U32)?;
        let bytes = self.meta.cell(self.payload(), meta, row);
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    pub fn u64_at(&self, column: &str, row: u32) -> Result<u64, ChunkError> {
        self.check_row(row)?;
        let meta = self.meta.column(column)?;
        expect_type(meta, ColumnType::U64)?;
        let bytes = self.meta.cell(self.payload(), meta, row);
        Ok(u64::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]))
    }

    pub fn i32_at(&self, column: &str, row: u32) -> Result<i32, ChunkError> {
        self.check_row(row)?;
        let meta = self.meta.column(column)?;
        expect_type(meta, ColumnType::I32)?;
        let bytes = self.meta.cell(self.payload(), meta, row);
        Ok(i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    pub fn i64_at(&self, column: &str, row: u32) -> Result<i64, ChunkError> {
        self.check_row(row)?;
        let meta = self.meta.column(column)?;
        expect_type(meta, ColumnType::I64)?;
        let bytes = self.meta.cell(self.payload(), meta, row);
        Ok(i64::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]))
    }

    pub fn f64_at(&self, column: &str, row: u32) -> Result<f64, ChunkError> {
        self.check_row(row)?;
        let meta = self.meta.column(column)?;
        expect_type(meta, ColumnType::F64)?;
        let bytes = self.meta.cell(self.payload(), meta, row);
        Ok(f64::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]))
    }

    pub fn bool_at(&self, column: &str, row: u32) -> Result<bool, ChunkError> {
        self.check_row(row)?;
        let meta = self.meta.column(column)?;
        expect_type(meta, ColumnType::Bool)?;
        Ok(self.meta.cell(self.payload(), meta, row)[0] != 0)
    }

    pub fn symbol_at(&self, column: &str, row: u32) -> Result<SymbolId, ChunkError> {
        self.check_row(row)?;
        let meta = self.meta.column(column)?;
        expect_type(meta, ColumnType::Symbol)?;
        let bytes = self.meta.cell(self.payload(), meta, row);
        Ok(SymbolId(u32::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3],
        ])))
    }
}

/// Immutable chunk: bytes plus parsed metadata.  Cloning is cheap (`Arc`).
#[derive(Clone, Debug)]
pub struct Chunk {
    meta: Meta,
    bytes: Arc<[u8]>,
}

impl Chunk {
    /// Wrap owned bytes.  Parsing validates the header before the chunk can
    /// be used, so callers can fail closed on untrusted input.
    pub fn from_bytes(bytes: impl Into<Arc<[u8]>>) -> Result<Chunk, ChunkError> {
        let bytes: Arc<[u8]> = bytes.into();
        let meta = Meta::parse(&bytes)?;
        Ok(Chunk { meta, bytes })
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn view(&self) -> ChunkRef<'_> {
        ChunkRef {
            meta: self.meta.clone(),
            bytes: &self.bytes,
        }
    }

    pub fn kind(&self) -> ChunkKind {
        self.meta.kind
    }

    pub fn records(&self) -> u32 {
        self.meta.records
    }

    pub fn byte_len(&self) -> usize {
        self.bytes.len()
    }

    /// Read accessors delegate to the borrowed view; call them with
    /// `chunk.view()` in hot loops to avoid re-parsing metadata.
    pub fn f64_at(&self, column: &str, row: u32) -> Result<f64, ChunkError> {
        self.view().f64_at(column, row)
    }

    pub fn u32_at(&self, column: &str, row: u32) -> Result<u32, ChunkError> {
        self.view().u32_at(column, row)
    }
}

/// Builds one chunk into a [`Pool`].  Rows are fixed-width and filled cell by
/// cell; `finish` freezes the result.
#[derive(Debug)]
pub struct ChunkBuilder {
    kind: ChunkKind,
    spec: Vec<ColumnSpec>,
    pool: Pool,
    row_start: Option<usize>,
    rows: u32,
}

impl ChunkBuilder {
    pub fn new(kind: ChunkKind, spec: &[ColumnSpec]) -> ChunkBuilder {
        ChunkBuilder {
            kind,
            spec: spec.to_vec(),
            pool: Pool::new(),
            row_start: None,
            rows: 0,
        }
    }

    pub fn with_pool(kind: ChunkKind, spec: &[ColumnSpec], pool: Pool) -> ChunkBuilder {
        ChunkBuilder {
            kind,
            spec: spec.to_vec(),
            pool,
            row_start: None,
            rows: 0,
        }
    }

    pub fn begin_row(&mut self) -> Result<(), ChunkError> {
        if self.row_start.is_some() {
            return Err(ChunkError::BadColumnBlock);
        }
        let range = self.pool.write_zeroes(row_len(&self.spec));
        self.row_start = Some(range.start);
        Ok(())
    }

    fn write(&mut self, column: &str, cell: Cell) -> Result<(), ChunkError> {
        let index = self
            .spec
            .iter()
            .position(|c| c.name == column)
            .ok_or_else(|| ChunkError::ColumnUnknown(column.to_string()))?;
        if !cell.matches(self.spec[index].ty) {
            return Err(ChunkError::ColumnTypeMismatch {
                column: column.to_string(),
                expected: self.spec[index].ty,
            });
        }
        let row = self.row_start.ok_or(ChunkError::BadColumnBlock)?;
        let offset: usize = self.spec[..index].iter().map(|c| c.ty.width()).sum();
        let width = self.spec[index].ty.width();
        let mut bytes = [0u8; 8];
        cell.write_into(&mut bytes[..width]);
        self.pool
            .set(row + offset..row + offset + width, &bytes[..width]);
        Ok(())
    }

    pub fn set_u8(&mut self, column: &str, value: u8) -> Result<(), ChunkError> {
        self.write(column, Cell::U8(value))
    }

    pub fn set_u16(&mut self, column: &str, value: u16) -> Result<(), ChunkError> {
        self.write(column, Cell::U16(value))
    }

    pub fn set_u32(&mut self, column: &str, value: u32) -> Result<(), ChunkError> {
        self.write(column, Cell::U32(value))
    }

    pub fn set_u64(&mut self, column: &str, value: u64) -> Result<(), ChunkError> {
        self.write(column, Cell::U64(value))
    }

    pub fn set_i32(&mut self, column: &str, value: i32) -> Result<(), ChunkError> {
        self.write(column, Cell::I32(value))
    }

    pub fn set_i64(&mut self, column: &str, value: i64) -> Result<(), ChunkError> {
        self.write(column, Cell::I64(value))
    }

    pub fn set_f64(&mut self, column: &str, value: f64) -> Result<(), ChunkError> {
        self.write(column, Cell::F64(value))
    }

    pub fn set_bool(&mut self, column: &str, value: bool) -> Result<(), ChunkError> {
        self.write(column, Cell::Bool(value))
    }

    pub fn set_symbol(&mut self, column: &str, value: SymbolId) -> Result<(), ChunkError> {
        self.write(column, Cell::Symbol(value))
    }

    pub fn end_row(&mut self) -> Result<(), ChunkError> {
        if self.row_start.take().is_none() {
            return Err(ChunkError::BadColumnBlock);
        }
        self.rows += 1;
        Ok(())
    }

    pub fn rows(&self) -> u32 {
        self.rows
    }

    pub fn finish(self) -> Result<Chunk, ChunkError> {
        if self.row_start.is_some() {
            return Err(ChunkError::BadColumnBlock);
        }
        let range = 0..self.pool.len();
        self.pool.freeze(range, self.kind, &self.spec, self.rows)
    }
}

/// Directory of chunks belonging to one module revision.  Chunks are
/// append-only: revisions add chunks and never edit earlier ones.
#[derive(Clone, Debug, Default)]
pub struct ChunkDir {
    chunks: Vec<Chunk>,
}

impl ChunkDir {
    pub fn new() -> ChunkDir {
        ChunkDir { chunks: Vec::new() }
    }

    /// Append a chunk and return its stable id.
    pub fn push(&mut self, chunk: Chunk) -> ChunkId {
        let id = ChunkId(self.chunks.len() as u32);
        self.chunks.push(chunk);
        id
    }

    pub fn get(&self, id: ChunkId) -> Option<&Chunk> {
        self.chunks.get(id.0 as usize)
    }

    pub fn len(&self) -> usize {
        self.chunks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (ChunkId, &Chunk)> {
        self.chunks
            .iter()
            .enumerate()
            .map(|(i, chunk)| (ChunkId(i as u32), chunk))
    }

    pub fn total_bytes(&self) -> usize {
        self.chunks.iter().map(Chunk::byte_len).sum()
    }
}

/// Interned symbol table: `SymbolId <-> str`.  Ids are assigned by first
/// insertion, so comparisons and ordering must go through the string.
#[derive(Clone, Debug, Default)]
pub struct SymbolTable {
    strings: Vec<String>,
    lookup: BTreeMap<String, SymbolId>,
}

impl SymbolTable {
    pub fn new() -> SymbolTable {
        SymbolTable::default()
    }

    pub fn intern(&mut self, value: &str) -> SymbolId {
        if let Some(id) = self.lookup.get(value) {
            return *id;
        }
        let id = SymbolId(self.strings.len() as u32);
        self.strings.push(value.to_string());
        self.lookup.insert(value.to_string(), id);
        id
    }

    pub fn resolve(&self, id: SymbolId) -> Option<&str> {
        self.strings.get(id.0 as usize).map(String::as_str)
    }

    pub fn get(&self, value: &str) -> Option<SymbolId> {
        self.lookup.get(value).copied()
    }

    pub fn len(&self) -> usize {
        self.strings.len()
    }

    pub fn is_empty(&self) -> bool {
        self.strings.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (SymbolId, &str)> {
        self.strings
            .iter()
            .enumerate()
            .map(|(i, s)| (SymbolId(i as u32), s.as_str()))
    }
}

/// Location of an element's latest record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecordPtr {
    pub chunk: ChunkId,
    pub row: u32,
}

/// Index over a module's chunks: symbol residency and `ElementId -> latest
/// record`.  Appending a newer record only rewrites the index entry; the old
/// chunk keeps the previous version, which is exactly the append-only
/// revision log of GOAL.md D-07.
#[derive(Clone, Debug, Default)]
pub struct Index {
    latest: BTreeMap<ElementId, RecordPtr>,
    symbols: SymbolTable,
}

impl Index {
    pub fn new() -> Index {
        Index::default()
    }

    pub fn symbols(&self) -> &SymbolTable {
        &self.symbols
    }

    pub fn symbols_mut(&mut self) -> &mut SymbolTable {
        &mut self.symbols
    }

    /// Point `element` at a newer record.  Returns the previous location, if
    /// any, so callers can reason about the revision log.
    pub fn set_latest(&mut self, element: ElementId, ptr: RecordPtr) -> Option<RecordPtr> {
        self.latest.insert(element, ptr)
    }

    pub fn latest(&self, element: ElementId) -> Option<RecordPtr> {
        self.latest.get(&element).copied()
    }

    pub fn len(&self) -> usize {
        self.latest.len()
    }

    pub fn is_empty(&self) -> bool {
        self.latest.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (ElementId, RecordPtr)> {
        self.latest.iter().map(|(id, ptr)| (*id, *ptr))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPEC: &[ColumnSpec] = &[
        ColumnSpec::new("id", ColumnType::U64),
        ColumnSpec::new("x", ColumnType::F64),
        ColumnSpec::new("kind", ColumnType::U8),
        ColumnSpec::new("flag", ColumnType::Bool),
        ColumnSpec::new("name", ColumnType::Symbol),
        ColumnSpec::new("count", ColumnType::I64),
    ];

    fn build_sample() -> Chunk {
        let mut builder = ChunkBuilder::new(ChunkKind::Element, SPEC);
        for row in 0..3u64 {
            builder.begin_row().unwrap();
            builder.set_u64("id", row + 10).unwrap();
            builder.set_f64("x", row as f64 + 0.5).unwrap();
            builder.set_u8("kind", row as u8 + 1).unwrap();
            builder.set_bool("flag", row % 2 == 0).unwrap();
            builder
                .set_symbol("name", SymbolId(row as u32 + 7))
                .unwrap();
            builder.set_i64("count", -(row as i64)).unwrap();
            builder.end_row().unwrap();
        }
        builder.finish().unwrap()
    }

    #[test]
    fn chunk_roundtrip_typed_reads() {
        let chunk = build_sample();
        assert_eq!(chunk.kind(), ChunkKind::Element);
        assert_eq!(chunk.records(), 3);
        let view = chunk.view();
        for row in 0..3u32 {
            assert_eq!(view.u64_at("id", row).unwrap(), row as u64 + 10);
            assert_eq!(view.f64_at("x", row).unwrap(), row as f64 + 0.5);
            assert_eq!(view.u8_at("kind", row).unwrap(), row as u8 + 1);
            assert_eq!(view.bool_at("flag", row).unwrap(), row % 2 == 0);
            assert_eq!(view.symbol_at("name", row).unwrap(), SymbolId(row + 7));
            assert_eq!(view.i64_at("count", row).unwrap(), -(row as i64));
        }
    }

    #[test]
    fn borrowed_view_reads_external_bytes_without_copy() {
        let bytes = build_sample().as_bytes().to_vec();
        let view = ChunkRef::parse(&bytes).unwrap();
        assert_eq!(view.f64_at("x", 2).unwrap(), 2.5);
        // The view borrows the caller's buffer: the payload slice points into
        // `bytes` rather than into a copied buffer.
        let base = bytes.as_ptr() as usize;
        let payload = view.payload().as_ptr() as usize;
        assert!(payload >= base && payload < base + bytes.len());
    }

    #[test]
    fn bad_headers_fail_closed() {
        assert_eq!(ChunkRef::parse(&[]).unwrap_err(), ChunkError::TooShort);
        let mut bytes = build_sample().as_bytes().to_vec();
        bytes[0] = b'X';
        assert_eq!(ChunkRef::parse(&bytes).unwrap_err(), ChunkError::BadMagic);
        let mut bytes = build_sample().as_bytes().to_vec();
        bytes.pop();
        assert!(matches!(
            ChunkRef::parse(&bytes).unwrap_err(),
            ChunkError::LengthMismatch { .. }
        ));
    }

    #[test]
    fn out_of_range_and_type_mismatch_are_errors() {
        let chunk = build_sample();
        let view = chunk.view();
        assert!(matches!(
            view.f64_at("x", 3).unwrap_err(),
            ChunkError::RowOutOfRange { .. }
        ));
        assert!(matches!(
            view.f64_at("id", 0).unwrap_err(),
            ChunkError::ColumnTypeMismatch { .. }
        ));
        assert!(matches!(
            view.f64_at("missing", 0).unwrap_err(),
            ChunkError::ColumnUnknown(_)
        ));
    }

    #[test]
    fn chunk_builder_rejects_wrong_cell_type() {
        let mut builder = ChunkBuilder::new(ChunkKind::Element, SPEC);
        builder.begin_row().unwrap();
        assert!(builder.set_u32("x", 1).is_err());
        assert!(builder.set_f64("nope", 1.0).is_err());
        builder.set_u64("id", 0).unwrap();
        builder.end_row().unwrap();
        assert!(builder.finish().is_ok());
    }

    #[test]
    fn symbol_table_interns_and_resolves() {
        let mut symbols = SymbolTable::new();
        let a = symbols.intern("alpha");
        let b = symbols.intern("beta");
        assert_eq!(symbols.intern("alpha"), a);
        assert_ne!(a, b);
        assert_eq!(symbols.resolve(a), Some("alpha"));
        assert_eq!(symbols.get("beta"), Some(b));
        assert_eq!(symbols.resolve(SymbolId(99)), None);
    }

    #[test]
    fn append_only_index_points_at_latest_record() {
        let mut dir = ChunkDir::new();
        let first = dir.push(build_sample());
        let second = dir.push(build_sample());
        let mut index = Index::new();
        let element = ElementId(42);
        assert_eq!(
            index.set_latest(
                element,
                RecordPtr {
                    chunk: first,
                    row: 0
                }
            ),
            None
        );
        let previous = index.set_latest(
            element,
            RecordPtr {
                chunk: second,
                row: 2,
            },
        );
        assert_eq!(
            previous,
            Some(RecordPtr {
                chunk: first,
                row: 0
            })
        );
        assert_eq!(
            index.latest(element),
            Some(RecordPtr {
                chunk: second,
                row: 2
            })
        );
        assert_eq!(dir.get(first).unwrap().records(), 3);
        assert_eq!(dir.get(second).unwrap().records(), 3);
        assert_eq!(dir.len(), 2);
        assert!(dir.total_bytes() > 0);
    }

    #[test]
    fn pool_patch_and_freeze() {
        let mut pool = Pool::new();
        let a = pool.write(b"hello");
        let b = pool.write_zeroes(3);
        pool.set(b.clone(), b"xyz");
        assert_eq!(pool.bytes(), b"helloxyz");
        pool.set(a, b"HELLO");
        assert_eq!(pool.bytes(), b"HELLOxyz");
    }
}
