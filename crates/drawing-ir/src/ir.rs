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

use crate::pages::{PageError, PageSize, PagedContainer};
use std::collections::{BTreeMap, HashMap};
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u16)]
pub enum ChunkKind {
    Document = 1,
    Element = 2,
    Attribute = 3,
    Layout = 4,
    Draw = 5,
    Extension = 6,
    LayoutDelta = 7,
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
            7 => ChunkKind::LayoutDelta,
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
    ContainerTooShort,
    BadContainerMagic,
    UnsupportedContainerVersion(u16),
    SchemaMismatch {
        expected: u32,
        actual: u32,
    },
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
            ChunkError::ContainerTooShort => write!(f, "container is shorter than its header"),
            ChunkError::BadContainerMagic => write!(f, "container magic mismatch"),
            ChunkError::UnsupportedContainerVersion(v) => {
                write!(f, "unsupported container version {v}")
            }
            ChunkError::SchemaMismatch { expected, actual } => {
                write!(
                    f,
                    "schema hash mismatch: expected {expected:#x}, got {actual:#x}"
                )
            }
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
    meta: Arc<Meta>,
    bytes: &'a [u8],
}

impl<'a> ChunkRef<'a> {
    /// Parse (but do not copy) chunk bytes from any buffer.
    pub fn parse(bytes: &'a [u8]) -> Result<ChunkRef<'a>, ChunkError> {
        Ok(ChunkRef {
            meta: Arc::new(Meta::parse(bytes)?),
            bytes,
        })
    }

    pub fn kind(&self) -> ChunkKind {
        self.meta.kind
    }

    pub fn columns(&self) -> impl Iterator<Item = (&str, ColumnType)> {
        self.meta.columns.iter().map(|c| (c.name.as_str(), c.ty))
    }

    pub fn records(&self) -> u32 {
        self.meta.records
    }

    pub fn row_len(&self) -> usize {
        self.meta.row_len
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
    meta: Arc<Meta>,
    bytes: Arc<[u8]>,
}

impl Chunk {
    /// Wrap owned bytes.  Parsing validates the header before the chunk can
    /// be used, so callers can fail closed on untrusted input.
    pub fn from_bytes(bytes: impl Into<Arc<[u8]>>) -> Result<Chunk, ChunkError> {
        let bytes: Arc<[u8]> = bytes.into();
        let meta = Arc::new(Meta::parse(&bytes)?);
        Ok(Chunk { meta, bytes })
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn view(&self) -> ChunkRef<'_> {
        ChunkRef {
            meta: Arc::clone(&self.meta),
            bytes: &self.bytes,
        }
    }

    pub fn kind(&self) -> ChunkKind {
        self.meta.kind
    }

    pub fn columns(&self) -> impl Iterator<Item = (&str, ColumnType)> {
        self.meta.columns.iter().map(|c| (c.name.as_str(), c.ty))
    }

    pub fn records(&self) -> u32 {
        self.meta.records
    }

    pub fn byte_len(&self) -> usize {
        self.bytes.len()
    }

    pub fn payload(&self) -> &[u8] {
        &self.bytes[self.meta.payload_offset..self.meta.payload_offset + self.meta.payload_len]
    }

    pub fn row(&self, row: u32) -> Result<&[u8], ChunkError> {
        if row >= self.meta.records {
            return Err(ChunkError::RowOutOfRange {
                row,
                records: self.meta.records,
            });
        }
        let start = row as usize * self.meta.row_len;
        Ok(&self.payload()[start..start + self.meta.row_len])
    }

    fn typed_cell(&self, column: &str, row: u32, ty: ColumnType) -> Result<&[u8], ChunkError> {
        if row >= self.meta.records {
            return Err(ChunkError::RowOutOfRange {
                row,
                records: self.meta.records,
            });
        }
        let meta = self.meta.column(column)?;
        expect_type(meta, ty)?;
        let start = meta.offset + row as usize * self.meta.row_len;
        let payload = self.payload();
        Ok(&payload[start..start + meta.ty.width()])
    }

    pub fn u8_at(&self, column: &str, row: u32) -> Result<u8, ChunkError> {
        Ok(self.typed_cell(column, row, ColumnType::U8)?[0])
    }

    pub fn u16_at(&self, column: &str, row: u32) -> Result<u16, ChunkError> {
        let bytes = self.typed_cell(column, row, ColumnType::U16)?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    pub fn u32_at(&self, column: &str, row: u32) -> Result<u32, ChunkError> {
        let bytes = self.typed_cell(column, row, ColumnType::U32)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    pub fn u64_at(&self, column: &str, row: u32) -> Result<u64, ChunkError> {
        let bytes = self.typed_cell(column, row, ColumnType::U64)?;
        Ok(u64::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]))
    }

    pub fn i32_at(&self, column: &str, row: u32) -> Result<i32, ChunkError> {
        let bytes = self.typed_cell(column, row, ColumnType::I32)?;
        Ok(i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    pub fn i64_at(&self, column: &str, row: u32) -> Result<i64, ChunkError> {
        let bytes = self.typed_cell(column, row, ColumnType::I64)?;
        Ok(i64::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]))
    }

    pub fn f64_at(&self, column: &str, row: u32) -> Result<f64, ChunkError> {
        let bytes = self.typed_cell(column, row, ColumnType::F64)?;
        Ok(f64::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]))
    }

    pub fn bool_at(&self, column: &str, row: u32) -> Result<bool, ChunkError> {
        Ok(self.typed_cell(column, row, ColumnType::Bool)?[0] != 0)
    }

    pub fn symbol_at(&self, column: &str, row: u32) -> Result<SymbolId, ChunkError> {
        let bytes = self.typed_cell(column, row, ColumnType::Symbol)?;
        Ok(SymbolId(u32::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3],
        ])))
    }

    fn typed_col(&self, column: usize, row: u32, ty: ColumnType) -> Result<&[u8], ChunkError> {
        if row >= self.meta.records {
            return Err(ChunkError::RowOutOfRange {
                row,
                records: self.meta.records,
            });
        }
        let Some(meta) = self.meta.columns.get(column) else {
            return Err(ChunkError::ColumnUnknown(column.to_string()));
        };
        if meta.ty != ty {
            return Err(ChunkError::ColumnTypeMismatch {
                column: meta.name.clone(),
                expected: ty,
            });
        }
        let start = meta.offset + row as usize * self.meta.row_len;
        let payload = self.payload();
        Ok(&payload[start..start + meta.ty.width()])
    }

    pub fn u8_col(&self, column: usize, row: u32) -> Result<u8, ChunkError> {
        Ok(self.typed_col(column, row, ColumnType::U8)?[0])
    }

    pub fn u32_col(&self, column: usize, row: u32) -> Result<u32, ChunkError> {
        let bytes = self.typed_col(column, row, ColumnType::U32)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    pub fn u64_col(&self, column: usize, row: u32) -> Result<u64, ChunkError> {
        let bytes = self.typed_col(column, row, ColumnType::U64)?;
        Ok(u64::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]))
    }

    pub fn i32_col(&self, column: usize, row: u32) -> Result<i32, ChunkError> {
        let bytes = self.typed_col(column, row, ColumnType::I32)?;
        Ok(i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    pub fn f64_col(&self, column: usize, row: u32) -> Result<f64, ChunkError> {
        let bytes = self.typed_col(column, row, ColumnType::F64)?;
        Ok(f64::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]))
    }

    pub fn bool_col(&self, column: usize, row: u32) -> Result<bool, ChunkError> {
        Ok(self.typed_col(column, row, ColumnType::Bool)?[0] != 0)
    }

    pub fn symbol_col(&self, column: usize, row: u32) -> Result<SymbolId, ChunkError> {
        let bytes = self.typed_col(column, row, ColumnType::Symbol)?;
        Ok(SymbolId(u32::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3],
        ])))
    }
}

/// Builds one chunk into a [`Pool`].  Rows are fixed-width and filled cell by
/// cell; `finish` freezes the result.
#[derive(Debug)]
pub struct ChunkBuilder {
    kind: ChunkKind,
    spec: Vec<ColumnSpec>,
    offsets: Vec<usize>,
    pool: Pool,
    row_start: Option<usize>,
    rows: u32,
}

fn column_offsets(spec: &[ColumnSpec]) -> Vec<usize> {
    let mut offsets = Vec::with_capacity(spec.len());
    let mut offset = 0usize;
    for column in spec {
        offsets.push(offset);
        offset += column.ty.width();
    }
    offsets
}

impl ChunkBuilder {
    pub fn new(kind: ChunkKind, spec: &[ColumnSpec]) -> ChunkBuilder {
        ChunkBuilder {
            kind,
            spec: spec.to_vec(),
            offsets: column_offsets(spec),
            pool: Pool::new(),
            row_start: None,
            rows: 0,
        }
    }

    pub fn with_pool(kind: ChunkKind, spec: &[ColumnSpec], pool: Pool) -> ChunkBuilder {
        ChunkBuilder {
            kind,
            spec: spec.to_vec(),
            offsets: column_offsets(spec),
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
        let offset = self.offsets[index];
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

    pub fn append_u8_rows(&mut self, column: &str, values: &[u8]) -> Result<(), ChunkError> {
        if self.row_start.is_some() {
            return Err(ChunkError::BadColumnBlock);
        }
        if self.spec.len() != 1 || self.spec[0].name != column {
            return Err(ChunkError::ColumnUnknown(column.to_string()));
        }
        if self.spec[0].ty != ColumnType::U8 {
            return Err(ChunkError::ColumnTypeMismatch {
                column: column.to_string(),
                expected: self.spec[0].ty,
            });
        }
        if values.is_empty() {
            return Ok(());
        }
        self.pool.write(values);
        self.rows =
            self.rows
                .checked_add(values.len() as u32)
                .ok_or(ChunkError::LengthMismatch {
                    expected: u32::MAX as usize,
                    actual: self.rows as usize + values.len(),
                })?;
        Ok(())
    }

    pub fn append_f64_row_pairs(
        &mut self,
        first: &str,
        second: &str,
        values: impl IntoIterator<Item = (f64, f64)>,
    ) -> Result<(), ChunkError> {
        if self.row_start.is_some() {
            return Err(ChunkError::BadColumnBlock);
        }
        if self.spec.len() != 2 || self.spec[0].name != first || self.spec[1].name != second {
            return Err(ChunkError::ColumnUnknown(first.to_string()));
        }
        if self.spec[0].ty != ColumnType::F64 {
            return Err(ChunkError::ColumnTypeMismatch {
                column: first.to_string(),
                expected: ColumnType::F64,
            });
        }
        if self.spec[1].ty != ColumnType::F64 {
            return Err(ChunkError::ColumnTypeMismatch {
                column: second.to_string(),
                expected: ColumnType::F64,
            });
        }
        let iter = values.into_iter();
        let (lower, _) = iter.size_hint();
        let mut bytes = Vec::with_capacity(lower.saturating_mul(16));
        let mut count = 0u32;
        for (x, y) in iter {
            bytes.extend_from_slice(&x.to_le_bytes());
            bytes.extend_from_slice(&y.to_le_bytes());
            count = count.checked_add(1).ok_or(ChunkError::LengthMismatch {
                expected: u32::MAX as usize,
                actual: self.rows as usize + 1,
            })?;
        }
        if bytes.is_empty() {
            return Ok(());
        }
        self.pool.write(&bytes);
        self.rows = self
            .rows
            .checked_add(count)
            .ok_or(ChunkError::LengthMismatch {
                expected: u32::MAX as usize,
                actual: self.rows as usize + count as usize,
            })?;
        Ok(())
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
///
/// `origin` identifies the append lineage: cloning a directory shares it,
/// while a fresh directory (for example after regeneration) gets a new one.
/// The field is private and only exposed to the crate so incremental caches
/// can prove that a chunk prefix is unchanged without re-hashing it.
#[derive(Clone, Debug)]
pub struct ChunkDir {
    chunks: Vec<Chunk>,
    origin: Arc<()>,
}

impl Default for ChunkDir {
    fn default() -> ChunkDir {
        ChunkDir::new()
    }
}

impl ChunkDir {
    pub fn new() -> ChunkDir {
        ChunkDir {
            chunks: Vec::new(),
            origin: Arc::new(()),
        }
    }

    /// Append lineage token.  Two directories that share it have an identical
    /// prefix (chunks are only ever pushed, never rewritten).
    pub(crate) fn origin(&self) -> &Arc<()> {
        &self.origin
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
    /// Built lazily: decoded containers only need `resolve` by id, so they
    /// skip the reverse map entirely until someone interns/appends.
    /// Hashed lookup is not iterated, so its order cannot affect output.
    lookup: Option<HashMap<String, SymbolId>>,
}

impl SymbolTable {
    pub fn new() -> SymbolTable {
        SymbolTable::default()
    }

    pub fn intern(&mut self, value: &str) -> SymbolId {
        let lookup = self.lookup.get_or_insert_with(HashMap::new);
        if let Some(id) = lookup.get(value) {
            return *id;
        }
        let id = SymbolId(self.strings.len() as u32);
        self.strings.push(value.to_string());
        lookup.insert(value.to_string(), id);
        id
    }

    /// Build a table from an already ordered symbol list (container decode).
    /// The reverse lookup stays unbuilt until the table is used as a writer.
    pub fn from_ordered(strings: Vec<String>) -> SymbolTable {
        SymbolTable {
            strings,
            lookup: None,
        }
    }

    pub fn resolve(&self, id: SymbolId) -> Option<&str> {
        self.strings.get(id.0 as usize).map(String::as_str)
    }

    pub fn get(&self, value: &str) -> Option<SymbolId> {
        match &self.lookup {
            Some(lookup) => lookup.get(value).copied(),
            None => self
                .strings
                .iter()
                .position(|existing| existing == value)
                .map(|index| SymbolId(index as u32)),
        }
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

// ---------------------------------------------------------------------------
// Transitional model::Module <-> ir::Module adapter (T-011)
// ---------------------------------------------------------------------------
//
// Until the facade migration, the owned `model::Module` remains the working
// representation for consumers.  This adapter encodes it structurally into
// chunks at a serialization/tool boundary and decodes it back without going
// through canonical text, so the round-trip is lossless and does not depend
// on the printer.

use crate::model::{Attr, Module as ModelModule, Operation, Region, Span, Type, ValueId};

/// Pointers to the chunks that make up one encoded module revision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub ops: ChunkId,
    pub operands: ChunkId,
    pub operand_types: ChunkId,
    pub results: ChunkId,
    pub attrs: ChunkId,
    pub attr_bytes: ChunkId,
    pub regions: ChunkId,
    pub successors: ChunkId,
}

fn manifest_bytes(dir: &ChunkDir, manifest: &Manifest) -> usize {
    let ids = [
        manifest.ops,
        manifest.operands,
        manifest.operand_types,
        manifest.results,
        manifest.attrs,
        manifest.attr_bytes,
        manifest.regions,
        manifest.successors,
    ];
    ids.iter()
        .filter_map(|id| dir.get(*id))
        .map(Chunk::byte_len)
        .sum()
}

/// Chunk-backed module revision.  `base` is the first chunk index that belongs
/// to the current revision log (chunks before it are shared with the previous
/// regeneration); T-017 uses it for append-only edits.
#[derive(Clone, Debug)]
pub struct StorageModule {
    pub dir: ChunkDir,
    pub index: Index,
    pub manifest: Manifest,
    pub base: usize,
    /// Bytes appended after the last full regeneration (D-07 revision log).
    pub appended_bytes: usize,
    /// Bytes of the chunks referenced by the current manifest.
    pub live_bytes: usize,
}

const ATTR_UNIT: u8 = 1;
const ATTR_BOOL: u8 = 2;
const ATTR_INT: u8 = 3;
const ATTR_FLOAT: u8 = 4;
const ATTR_STR: u8 = 5;
const ATTR_BYTES: u8 = 6;
const ATTR_TYPE: u8 = 7;
const ATTR_ARRAY: u8 = 8;
const ATTR_DICT: u8 = 9;

const OP_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("name", ColumnType::Symbol),
    ColumnSpec::new("span_file", ColumnType::Symbol),
    ColumnSpec::new("span_line", ColumnType::U32),
    ColumnSpec::new("span_col", ColumnType::U32),
    ColumnSpec::new("has_span", ColumnType::Bool),
    ColumnSpec::new("operand_start", ColumnType::U32),
    ColumnSpec::new("operand_count", ColumnType::U32),
    ColumnSpec::new("operand_type_start", ColumnType::U32),
    ColumnSpec::new("operand_type_count", ColumnType::U32),
    ColumnSpec::new("result_start", ColumnType::U32),
    ColumnSpec::new("result_count", ColumnType::U32),
    ColumnSpec::new("attr_start", ColumnType::U32),
    ColumnSpec::new("attr_count", ColumnType::U32),
    ColumnSpec::new("region_start", ColumnType::U32),
    ColumnSpec::new("region_count", ColumnType::U32),
    ColumnSpec::new("successor_start", ColumnType::U32),
    ColumnSpec::new("successor_count", ColumnType::U32),
    ColumnSpec::new("flat_count", ColumnType::U32),
];

const VALUE_COLUMNS: &[ColumnSpec] = &[ColumnSpec::new("value", ColumnType::U32)];
const TYPE_COLUMNS: &[ColumnSpec] = &[ColumnSpec::new("type", ColumnType::Symbol)];
const RESULT_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("value", ColumnType::U32),
    ColumnSpec::new("type", ColumnType::Symbol),
];
const ATTR_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("kind", ColumnType::U8),
    ColumnSpec::new("key", ColumnType::Symbol),
    ColumnSpec::new("bits", ColumnType::U64),
    ColumnSpec::new("child_count", ColumnType::U32),
    ColumnSpec::new("byte_start", ColumnType::U32),
    ColumnSpec::new("byte_len", ColumnType::U32),
];
const BYTE_COLUMNS: &[ColumnSpec] = &[ColumnSpec::new("byte", ColumnType::U8)];
const REGION_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("start", ColumnType::U32),
    ColumnSpec::new("flat_count", ColumnType::U32),
];
const SUCCESSOR_COLUMNS: &[ColumnSpec] = &[ColumnSpec::new("value", ColumnType::U32)];

#[derive(Clone, Debug, Default)]
struct OpRec {
    name: SymbolId,
    span_file: SymbolId,
    span_line: u32,
    span_col: u32,
    has_span: bool,
    operand_start: u32,
    operand_count: u32,
    operand_type_start: u32,
    operand_type_count: u32,
    result_start: u32,
    result_count: u32,
    attr_start: u32,
    attr_count: u32,
    region_start: u32,
    region_count: u32,
    successor_start: u32,
    successor_count: u32,
    flat_count: u32,
}

#[derive(Clone, Debug, Default)]
struct AttrRec {
    kind: u8,
    key: SymbolId,
    bits: u64,
    child_count: u32,
    byte_start: u32,
    byte_len: u32,
}

#[derive(Clone, Copy, Debug, Default)]
struct RegionRec {
    start: u32,
    flat_count: u32,
}

struct Encoder {
    symbols: SymbolTable,
    ops: Vec<OpRec>,
    operands: Vec<u32>,
    operand_types: Vec<SymbolId>,
    results: Vec<(u32, SymbolId)>,
    attrs: Vec<AttrRec>,
    attr_bytes: Vec<u8>,
    regions: Vec<RegionRec>,
    successors: Vec<u32>,
}

impl Encoder {
    fn with_symbols(symbols: SymbolTable) -> Encoder {
        Encoder {
            symbols,
            ops: Vec::new(),
            operands: Vec::new(),
            operand_types: Vec::new(),
            results: Vec::new(),
            attrs: Vec::new(),
            attr_bytes: Vec::new(),
            regions: Vec::new(),
            successors: Vec::new(),
        }
    }

    fn encode_ops(&mut self, ops: &[Operation]) {
        for op in ops {
            self.encode_op(op);
        }
    }

    fn encode_op(&mut self, op: &Operation) {
        let index = self.ops.len();
        self.ops.push(OpRec::default());
        let name = self.symbols.intern(&op.name);
        let (span_file, span_line, span_col, has_span) = match &op.span {
            Some(span) => (
                span.file
                    .as_deref()
                    .map(|file| self.symbols.intern(file))
                    .unwrap_or_default(),
                span.line,
                span.column,
                true,
            ),
            None => (SymbolId::default(), 0, 0, false),
        };

        let operand_start = self.operands.len() as u32;
        for &operand in &op.operands {
            self.operands.push(operand);
        }
        let operand_type_start = self.operand_types.len() as u32;
        for ty in &op.operand_types {
            let symbol = self.symbols.intern(ty.name());
            self.operand_types.push(symbol);
        }
        let result_start = self.results.len() as u32;
        for (id, ty) in &op.results {
            let symbol = self.symbols.intern(ty.name());
            self.results.push((*id, symbol));
        }
        let attr_start = self.attrs.len() as u32;
        for (key, value) in &op.attrs {
            let key = self.symbols.intern(key);
            self.encode_attr(key, value);
        }
        let attr_count = self.attrs.len() as u32 - attr_start;
        let successor_start = self.successors.len() as u32;
        self.successors.extend_from_slice(&op.successors);
        // Child regions are encoded recursively, which appends their region
        // records first.  Buffer this op's own records so its slice in the
        // region table stays contiguous.
        let mut pending_regions = Vec::with_capacity(op.regions.len());
        for region in &op.regions {
            let start = self.ops.len() as u32;
            self.encode_ops(&region.ops);
            let flat_count = self.ops.len() as u32 - start;
            pending_regions.push(RegionRec { start, flat_count });
        }
        let region_start = self.regions.len() as u32;
        self.regions.extend_from_slice(&pending_regions);
        let region_count = pending_regions.len() as u32;
        let flat_count = 1 + pending_regions
            .iter()
            .map(|region| region.flat_count)
            .sum::<u32>();

        self.ops[index] = OpRec {
            name,
            span_file,
            span_line,
            span_col,
            has_span,
            operand_start,
            operand_count: op.operands.len() as u32,
            operand_type_start,
            operand_type_count: op.operand_types.len() as u32,
            result_start,
            result_count: op.results.len() as u32,
            attr_start,
            attr_count,
            region_start,
            region_count,
            successor_start,
            successor_count: op.successors.len() as u32,
            flat_count,
        };
    }

    fn encode_attr(&mut self, key: SymbolId, attr: &Attr) -> usize {
        let index = self.attrs.len();
        self.attrs.push(AttrRec {
            key,
            ..AttrRec::default()
        });
        match attr {
            Attr::Unit => self.attrs[index].kind = ATTR_UNIT,
            Attr::Bool(value) => {
                self.attrs[index].kind = ATTR_BOOL;
                self.attrs[index].bits = u64::from(*value);
            }
            Attr::Int(value) => {
                self.attrs[index].kind = ATTR_INT;
                self.attrs[index].bits = *value as u64;
            }
            Attr::Float(value) => {
                self.attrs[index].kind = ATTR_FLOAT;
                self.attrs[index].bits = value.to_bits();
            }
            Attr::Str(value) => {
                self.attrs[index].kind = ATTR_STR;
                self.attrs[index].bits = u64::from(self.symbols.intern(value).0);
            }
            Attr::Bytes(bytes) => {
                self.attrs[index].kind = ATTR_BYTES;
                self.attrs[index].byte_start = self.attr_bytes.len() as u32;
                self.attrs[index].byte_len = bytes.len() as u32;
                self.attr_bytes.extend_from_slice(bytes);
            }
            Attr::Type(ty) => {
                self.attrs[index].kind = ATTR_TYPE;
                self.attrs[index].bits = u64::from(self.symbols.intern(ty.name()).0);
            }
            Attr::Array(items) => {
                self.attrs[index].kind = ATTR_ARRAY;
                self.attrs[index].child_count = items.len() as u32;
                for item in items {
                    self.encode_attr(SymbolId::default(), item);
                }
            }
            Attr::Dict(map) => {
                self.attrs[index].kind = ATTR_DICT;
                self.attrs[index].child_count = map.len() as u32;
                for (child_key, value) in map {
                    let key = self.symbols.intern(child_key);
                    self.encode_attr(key, value);
                }
            }
        }
        index
    }

    fn finish(self) -> Result<(ChunkDir, Manifest, SymbolTable), ChunkError> {
        let mut dir = ChunkDir::new();
        let mut build_ops = ChunkBuilder::new(ChunkKind::Element, OP_COLUMNS);
        for op in &self.ops {
            build_ops.begin_row()?;
            build_ops.set_symbol("name", op.name)?;
            build_ops.set_symbol("span_file", op.span_file)?;
            build_ops.set_u32("span_line", op.span_line)?;
            build_ops.set_u32("span_col", op.span_col)?;
            build_ops.set_bool("has_span", op.has_span)?;
            build_ops.set_u32("operand_start", op.operand_start)?;
            build_ops.set_u32("operand_count", op.operand_count)?;
            build_ops.set_u32("operand_type_start", op.operand_type_start)?;
            build_ops.set_u32("operand_type_count", op.operand_type_count)?;
            build_ops.set_u32("result_start", op.result_start)?;
            build_ops.set_u32("result_count", op.result_count)?;
            build_ops.set_u32("attr_start", op.attr_start)?;
            build_ops.set_u32("attr_count", op.attr_count)?;
            build_ops.set_u32("region_start", op.region_start)?;
            build_ops.set_u32("region_count", op.region_count)?;
            build_ops.set_u32("successor_start", op.successor_start)?;
            build_ops.set_u32("successor_count", op.successor_count)?;
            build_ops.set_u32("flat_count", op.flat_count)?;
            build_ops.end_row()?;
        }
        let ops = dir.push(build_ops.finish()?);

        let mut build_operands = ChunkBuilder::new(ChunkKind::Element, VALUE_COLUMNS);
        for &value in &self.operands {
            build_operands.begin_row()?;
            build_operands.set_u32("value", value)?;
            build_operands.end_row()?;
        }
        let operands = dir.push(build_operands.finish()?);

        let mut build_types = ChunkBuilder::new(ChunkKind::Element, TYPE_COLUMNS);
        for &ty in &self.operand_types {
            build_types.begin_row()?;
            build_types.set_symbol("type", ty)?;
            build_types.end_row()?;
        }
        let operand_types = dir.push(build_types.finish()?);

        let mut build_results = ChunkBuilder::new(ChunkKind::Element, RESULT_COLUMNS);
        for &(value, ty) in &self.results {
            build_results.begin_row()?;
            build_results.set_u32("value", value)?;
            build_results.set_symbol("type", ty)?;
            build_results.end_row()?;
        }
        let results = dir.push(build_results.finish()?);

        let mut build_attrs = ChunkBuilder::new(ChunkKind::Attribute, ATTR_COLUMNS);
        for attr in &self.attrs {
            build_attrs.begin_row()?;
            build_attrs.set_u8("kind", attr.kind)?;
            build_attrs.set_symbol("key", attr.key)?;
            build_attrs.set_u64("bits", attr.bits)?;
            build_attrs.set_u32("child_count", attr.child_count)?;
            build_attrs.set_u32("byte_start", attr.byte_start)?;
            build_attrs.set_u32("byte_len", attr.byte_len)?;
            build_attrs.end_row()?;
        }
        let attrs = dir.push(build_attrs.finish()?);

        let mut build_bytes = ChunkBuilder::new(ChunkKind::Extension, BYTE_COLUMNS);
        for &byte in &self.attr_bytes {
            build_bytes.begin_row()?;
            build_bytes.set_u8("byte", byte)?;
            build_bytes.end_row()?;
        }
        let attr_bytes = dir.push(build_bytes.finish()?);

        let mut build_regions = ChunkBuilder::new(ChunkKind::Element, REGION_COLUMNS);
        for region in &self.regions {
            build_regions.begin_row()?;
            build_regions.set_u32("start", region.start)?;
            build_regions.set_u32("flat_count", region.flat_count)?;
            build_regions.end_row()?;
        }
        let regions = dir.push(build_regions.finish()?);

        let mut build_successors = ChunkBuilder::new(ChunkKind::Element, SUCCESSOR_COLUMNS);
        for &value in &self.successors {
            build_successors.begin_row()?;
            build_successors.set_u32("value", value)?;
            build_successors.end_row()?;
        }
        let successors = dir.push(build_successors.finish()?);

        let manifest = Manifest {
            ops,
            operands,
            operand_types,
            results,
            attrs,
            attr_bytes,
            regions,
            successors,
        };
        Ok((dir, manifest, self.symbols))
    }
}

impl StorageModule {
    /// Encode an owned `model::Module` into chunks.
    pub fn from_model(module: &ModelModule) -> Result<StorageModule, ChunkError> {
        let (dir, manifest, symbols) = Self::encode(module, SymbolTable::new())?;
        let mut index = Index::new();
        *index.symbols_mut() = symbols;
        let live_bytes = manifest_bytes(&dir, &manifest);
        Ok(StorageModule {
            dir,
            index,
            manifest,
            base: 0,
            appended_bytes: 0,
            live_bytes,
        })
    }

    fn encode(
        module: &ModelModule,
        symbols: SymbolTable,
    ) -> Result<(ChunkDir, Manifest, SymbolTable), ChunkError> {
        let mut encoder = Encoder::with_symbols(symbols);
        encoder.encode_ops(&module.ops);
        encoder.finish()
    }

    /// Append a new revision of `model` without rewriting existing chunks
    /// (T-017, GOAL.md D-07).
    ///
    /// The new revision is encoded against the module's symbol table, so its
    /// records refer to the same `SymbolId`s as earlier chunks.  Chunks are
    /// appended to the directory; `manifest` and the symbol index move to the
    /// new revision.  Earlier chunks remain readable and unchanged.
    pub fn append_model(&mut self, model: &ModelModule) -> Result<(), ChunkError> {
        let (new_dir, new_manifest, symbols) = Self::encode(model, self.index.symbols.clone())?;
        let offset = self.dir.len() as u32;
        let mut appended = 0usize;
        for (_, chunk) in new_dir.iter() {
            appended += chunk.byte_len();
            self.dir.push(chunk.clone());
        }
        self.manifest = Manifest {
            ops: ChunkId(new_manifest.ops.0 + offset),
            operands: ChunkId(new_manifest.operands.0 + offset),
            operand_types: ChunkId(new_manifest.operand_types.0 + offset),
            results: ChunkId(new_manifest.results.0 + offset),
            attrs: ChunkId(new_manifest.attrs.0 + offset),
            attr_bytes: ChunkId(new_manifest.attr_bytes.0 + offset),
            regions: ChunkId(new_manifest.regions.0 + offset),
            successors: ChunkId(new_manifest.successors.0 + offset),
        };
        *self.index.symbols_mut() = symbols;
        self.appended_bytes += appended;
        self.live_bytes = manifest_bytes(&self.dir, &self.manifest);
        Ok(())
    }

    /// True when the append-only log has grown past `factor` times the live
    /// revision size and should be regenerated as a fresh module.  The exact
    /// policy/threshold is established by T-094; callers pass the factor.
    pub fn should_regenerate(&self, factor: f64) -> bool {
        self.live_bytes > 0 && (self.appended_bytes as f64) > self.live_bytes as f64 * factor
    }

    /// Drop the revision log and re-encode `model` from scratch.  The result
    /// is byte-identical to [`StorageModule::from_model`].
    pub fn regenerate(&mut self, model: &ModelModule) -> Result<(), ChunkError> {
        *self = StorageModule::from_model(model)?;
        Ok(())
    }

    /// Decode the chunks back into an owned `model::Module`.
    pub fn to_model(&self) -> Result<ModelModule, ChunkError> {
        let ops_chunk = self
            .dir
            .get(self.manifest.ops)
            .ok_or(ChunkError::TooShort)?
            .view();
        let operands = self
            .dir
            .get(self.manifest.operands)
            .ok_or(ChunkError::TooShort)?
            .view();
        let operand_types = self
            .dir
            .get(self.manifest.operand_types)
            .ok_or(ChunkError::TooShort)?
            .view();
        let results = self
            .dir
            .get(self.manifest.results)
            .ok_or(ChunkError::TooShort)?
            .view();
        let attrs = self
            .dir
            .get(self.manifest.attrs)
            .ok_or(ChunkError::TooShort)?
            .view();
        let attr_bytes = self
            .dir
            .get(self.manifest.attr_bytes)
            .ok_or(ChunkError::TooShort)?
            .view();
        let regions = self
            .dir
            .get(self.manifest.regions)
            .ok_or(ChunkError::TooShort)?
            .view();
        let successors = self
            .dir
            .get(self.manifest.successors)
            .ok_or(ChunkError::TooShort)?
            .view();

        let symbols = self.index.symbols();
        let total = ops_chunk.records();
        let mut decoder = Decoder {
            ops_chunk,
            operands,
            operand_types,
            results,
            attrs,
            attr_bytes,
            regions,
            successors,
            symbols,
        };
        let ops = decoder.build_region(0, total)?;
        Ok(ModelModule::new(ops))
    }
}

struct Decoder<'a> {
    ops_chunk: ChunkRef<'a>,
    operands: ChunkRef<'a>,
    operand_types: ChunkRef<'a>,
    results: ChunkRef<'a>,
    attrs: ChunkRef<'a>,
    attr_bytes: ChunkRef<'a>,
    regions: ChunkRef<'a>,
    successors: ChunkRef<'a>,
    symbols: &'a SymbolTable,
}

impl<'a> Decoder<'a> {
    fn symbol(&self, id: SymbolId) -> Result<String, ChunkError> {
        self.symbols
            .resolve(id)
            .map(str::to_string)
            .ok_or(ChunkError::UnknownSymbol(id))
    }

    /// Decode the direct operations of one region.  `flat_count` is the
    /// number of rows occupied by the subtree, so descendants are skipped
    /// while flattening direct siblings into the result.
    fn build_region(&mut self, start: u32, flat_count: u32) -> Result<Vec<Operation>, ChunkError> {
        let end = start + flat_count;
        let mut cursor = start;
        let mut out = Vec::new();
        while cursor < end {
            let op = self.build_op(cursor)?;
            let size = self.ops_chunk.u32_at("flat_count", cursor)?;
            if size == 0 {
                return Err(ChunkError::BadColumnBlock);
            }
            out.push(op);
            cursor += size;
        }
        if cursor != end {
            return Err(ChunkError::BadColumnBlock);
        }
        Ok(out)
    }

    fn build_op(&mut self, row: u32) -> Result<Operation, ChunkError> {
        let mut op = Operation::new(self.symbol(self.ops_chunk.symbol_at("name", row)?)?);
        if self.ops_chunk.bool_at("has_span", row)? {
            let file_symbol = self.ops_chunk.symbol_at("span_file", row)?;
            let file = if file_symbol == SymbolId::default() {
                None
            } else {
                Some(self.symbol(file_symbol)?)
            };
            op.span = Some(Span {
                file,
                line: self.ops_chunk.u32_at("span_line", row)?,
                column: self.ops_chunk.u32_at("span_col", row)?,
            });
        }
        let operand_start = self.ops_chunk.u32_at("operand_start", row)?;
        let operand_count = self.ops_chunk.u32_at("operand_count", row)?;
        for i in 0..operand_count {
            op.operands
                .push(self.operands.u32_at("value", operand_start + i)?);
        }
        let type_start = self.ops_chunk.u32_at("operand_type_start", row)?;
        let type_count = self.ops_chunk.u32_at("operand_type_count", row)?;
        for i in 0..type_count {
            let symbol = self.operand_types.symbol_at("type", type_start + i)?;
            op.operand_types.push(Type::new(self.symbol(symbol)?));
        }
        let result_start = self.ops_chunk.u32_at("result_start", row)?;
        let result_count = self.ops_chunk.u32_at("result_count", row)?;
        for i in 0..result_count {
            let value: ValueId = self.results.u32_at("value", result_start + i)?;
            let symbol = self.results.symbol_at("type", result_start + i)?;
            op.results.push((value, Type::new(self.symbol(symbol)?)));
        }
        let attr_start = self.ops_chunk.u32_at("attr_start", row)?;
        let attr_count = self.ops_chunk.u32_at("attr_count", row)?;
        let mut cursor = attr_start;
        let attr_end = attr_start + attr_count;
        while cursor < attr_end {
            let key = self.symbol(self.attrs.symbol_at("key", cursor)?)?;
            let (value, next) = self.decode_attr(cursor)?;
            op.attrs.insert(key, value);
            cursor = next;
        }
        let successor_start = self.ops_chunk.u32_at("successor_start", row)?;
        let successor_count = self.ops_chunk.u32_at("successor_count", row)?;
        for i in 0..successor_count {
            op.successors
                .push(self.successors.u32_at("value", successor_start + i)?);
        }
        let region_start = self.ops_chunk.u32_at("region_start", row)?;
        let region_count = self.ops_chunk.u32_at("region_count", row)?;
        for i in 0..region_count {
            let index = region_start + i;
            let start = self.regions.u32_at("start", index)?;
            let flat_count = self.regions.u32_at("flat_count", index)?;
            op.regions.push(Region {
                ops: self.build_region(start, flat_count)?,
            });
        }
        Ok(op)
    }

    fn decode_attr(&mut self, row: u32) -> Result<(Attr, u32), ChunkError> {
        let kind = self.attrs.u8_at("kind", row)?;
        let child_count = self.attrs.u32_at("child_count", row)?;
        let mut next = row + 1;
        let attr = match kind {
            ATTR_UNIT => Attr::Unit,
            ATTR_BOOL => Attr::Bool(self.attrs.u64_at("bits", row)? != 0),
            ATTR_INT => Attr::Int(self.attrs.u64_at("bits", row)? as i64),
            ATTR_FLOAT => Attr::Float(f64::from_bits(self.attrs.u64_at("bits", row)?)),
            ATTR_STR => {
                let symbol = SymbolId(self.attrs.u64_at("bits", row)? as u32);
                Attr::Str(self.symbol(symbol)?)
            }
            ATTR_BYTES => {
                let start = self.attrs.u32_at("byte_start", row)?;
                let len = self.attrs.u32_at("byte_len", row)?;
                let mut bytes = Vec::with_capacity(len as usize);
                for i in 0..len {
                    bytes.push(self.attr_bytes.u8_at("byte", start + i)?);
                }
                Attr::Bytes(bytes)
            }
            ATTR_TYPE => {
                let symbol = SymbolId(self.attrs.u64_at("bits", row)? as u32);
                Attr::Type(Type::new(self.symbol(symbol)?))
            }
            ATTR_ARRAY => {
                let mut items = Vec::with_capacity(child_count as usize);
                for _ in 0..child_count {
                    let (item, after) = self.decode_attr(next)?;
                    items.push(item);
                    next = after;
                }
                Attr::Array(items)
            }
            ATTR_DICT => {
                let mut map = std::collections::BTreeMap::new();
                for _ in 0..child_count {
                    let key = self.symbol(self.attrs.symbol_at("key", next)?)?;
                    let (value, after) = self.decode_attr(next)?;
                    map.insert(key, value);
                    next = after;
                }
                Attr::Dict(map)
            }
            other => return Err(ChunkError::UnknownColumnType(other)),
        };
        Ok((attr, next))
    }
}

// ---------------------------------------------------------------------------
// Chunk container format (T-016)
// ---------------------------------------------------------------------------

const CONTAINER_MAGIC: [u8; 4] = *b"DRCN";
const CONTAINER_VERSION: u16 = 1;
const CONTAINER_HEADER_LEN: usize = 64;
const DIRECTORY_ENTRY_LEN: usize = 20;
const MANIFEST_FIELDS: usize = 8;

fn put_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn get_u16(bytes: &[u8], at: usize) -> Result<u16, ChunkError> {
    let slice = bytes.get(at..at + 2).ok_or(ChunkError::ContainerTooShort)?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn get_u32(bytes: &[u8], at: usize) -> Result<u32, ChunkError> {
    let slice = bytes.get(at..at + 4).ok_or(ChunkError::ContainerTooShort)?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// Encode a chunk-backed module into the container format: header, chunk
/// directory, interned symbol blob and the raw chunk bytes.
///
/// Chunks are written in directory order.  A module built by appending
/// revisions is exported in the same order it was appended; T-017 adds the
/// canonical re-generation step that makes an incrementally reached state
/// byte-identical to a from-scratch build.
pub fn encode_container(module: &StorageModule) -> Vec<u8> {
    let chunks: Vec<&Chunk> = module.dir.iter().map(|(_, chunk)| chunk).collect();
    let symbols: Vec<&str> = module
        .index
        .symbols()
        .iter()
        .map(|(_, value)| value)
        .collect();
    let blob_len: usize = symbols.iter().map(|s| s.len()).sum();
    let strings_offset = CONTAINER_HEADER_LEN + chunks.len() * DIRECTORY_ENTRY_LEN;
    let chunks_offset = strings_offset + symbols.len() * 4 + blob_len;

    let mut offsets = Vec::with_capacity(symbols.len());
    let mut cursor = 0usize;
    for symbol in &symbols {
        offsets.push(cursor as u32);
        cursor += symbol.len();
    }

    let total_len = chunks_offset
        + chunks
            .iter()
            .map(|chunk| chunk.as_bytes().len())
            .sum::<usize>();
    let mut out = Vec::with_capacity(total_len);
    out.extend_from_slice(&CONTAINER_MAGIC);
    put_u16(&mut out, CONTAINER_VERSION);
    out.push(1); // little endian
    out.push(8); // 64-bit word marker
    put_u32(&mut out, crate::schema_gen::SOURCE_HASH);
    put_u32(&mut out, chunks.len() as u32);
    put_u32(&mut out, symbols.len() as u32);
    put_u32(&mut out, strings_offset as u32);
    put_u32(&mut out, chunks_offset as u32);
    put_u32(&mut out, total_len as u32);
    let manifest = module.manifest;
    for id in [
        manifest.ops,
        manifest.operands,
        manifest.operand_types,
        manifest.results,
        manifest.attrs,
        manifest.attr_bytes,
        manifest.regions,
        manifest.successors,
    ] {
        put_u32(&mut out, id.0);
    }
    debug_assert_eq!(out.len(), CONTAINER_HEADER_LEN);

    let mut payload_offset = chunks_offset as u32;
    for chunk in &chunks {
        put_u16(&mut out, chunk.kind().as_u16());
        put_u16(&mut out, 0);
        put_u32(&mut out, chunk.records());
        put_u32(&mut out, payload_offset);
        put_u32(&mut out, chunk.as_bytes().len() as u32);
        put_u32(&mut out, 0);
        payload_offset += chunk.as_bytes().len() as u32;
    }
    debug_assert_eq!(out.len(), strings_offset);
    for offset in &offsets {
        put_u32(&mut out, *offset);
    }
    for symbol in &symbols {
        out.extend_from_slice(symbol.as_bytes());
    }
    debug_assert_eq!(out.len(), chunks_offset);
    for chunk in &chunks {
        out.extend_from_slice(chunk.as_bytes());
    }
    out
}

/// Borrowed container view: chunk bytes stay in the caller's buffer; only the
/// symbol index is materialized.
#[derive(Clone, Debug)]
pub struct ContainerView<'a> {
    chunks: Vec<ChunkRef<'a>>,
    symbols: SymbolTable,
    manifest: Manifest,
    base: usize,
}

impl<'a> ContainerView<'a> {
    /// Wrap container bytes after validating the header, schema hash, chunk
    /// directory and every chunk header.  No chunk bytes are copied.
    pub fn parse(bytes: &'a [u8]) -> Result<ContainerView<'a>, ChunkError> {
        if bytes.len() < CONTAINER_HEADER_LEN {
            return Err(ChunkError::ContainerTooShort);
        }
        if bytes[0..4] != CONTAINER_MAGIC {
            return Err(ChunkError::BadContainerMagic);
        }
        let version = get_u16(bytes, 4)?;
        if version != CONTAINER_VERSION {
            return Err(ChunkError::UnsupportedContainerVersion(version));
        }
        let schema = get_u32(bytes, 8)?;
        if schema != crate::schema_gen::SOURCE_HASH {
            return Err(ChunkError::SchemaMismatch {
                expected: crate::schema_gen::SOURCE_HASH,
                actual: schema,
            });
        }
        let chunk_count = get_u32(bytes, 12)? as usize;
        let symbol_count = get_u32(bytes, 16)? as usize;
        let strings_offset = get_u32(bytes, 20)? as usize;
        let chunks_offset = get_u32(bytes, 24)? as usize;
        let total_len = get_u32(bytes, 28)? as usize;
        if total_len != bytes.len() || strings_offset < CONTAINER_HEADER_LEN {
            return Err(ChunkError::LengthMismatch {
                expected: total_len,
                actual: bytes.len(),
            });
        }
        let mut manifest_ids = [0u32; MANIFEST_FIELDS];
        for (i, slot) in manifest_ids.iter_mut().enumerate() {
            *slot = get_u32(bytes, 32 + i * 4)?;
        }
        let directory_end = CONTAINER_HEADER_LEN + chunk_count * DIRECTORY_ENTRY_LEN;
        if directory_end > strings_offset {
            return Err(ChunkError::ContainerTooShort);
        }
        let mut chunks = Vec::with_capacity(chunk_count);
        for i in 0..chunk_count {
            let entry = CONTAINER_HEADER_LEN + i * DIRECTORY_ENTRY_LEN;
            let offset = get_u32(bytes, entry + 8)? as usize;
            let len = get_u32(bytes, entry + 12)? as usize;
            let end = offset
                .checked_add(len)
                .ok_or(ChunkError::ContainerTooShort)?;
            let slice = bytes
                .get(offset..end)
                .ok_or(ChunkError::ContainerTooShort)?;
            chunks.push(ChunkRef::parse(slice)?);
        }
        let offsets_end = strings_offset + symbol_count * 4;
        let blob = bytes
            .get(offsets_end..chunks_offset)
            .ok_or(ChunkError::ContainerTooShort)?;
        let mut offsets = Vec::with_capacity(symbol_count);
        for i in 0..symbol_count {
            offsets.push(get_u32(bytes, strings_offset + i * 4)? as usize);
        }
        let mut strings = Vec::with_capacity(symbol_count);
        for (i, &start) in offsets.iter().enumerate() {
            let end = offsets.get(i + 1).copied().unwrap_or(blob.len());
            let slice = blob.get(start..end).ok_or(ChunkError::ContainerTooShort)?;
            let value = std::str::from_utf8(slice).map_err(|_| ChunkError::NonUtf8ColumnName)?;
            strings.push(value.to_string());
        }
        let symbols = SymbolTable::from_ordered(strings);
        let manifest = Manifest {
            ops: ChunkId(manifest_ids[0]),
            operands: ChunkId(manifest_ids[1]),
            operand_types: ChunkId(manifest_ids[2]),
            results: ChunkId(manifest_ids[3]),
            attrs: ChunkId(manifest_ids[4]),
            attr_bytes: ChunkId(manifest_ids[5]),
            regions: ChunkId(manifest_ids[6]),
            successors: ChunkId(manifest_ids[7]),
        };
        Ok(ContainerView {
            chunks,
            symbols,
            manifest,
            base: 0,
        })
    }

    pub fn chunk(&self, id: ChunkId) -> Option<&ChunkRef<'a>> {
        self.chunks.get(id.0 as usize)
    }

    pub fn chunks(&self) -> usize {
        self.chunks.len()
    }

    pub fn symbols(&self) -> &SymbolTable {
        &self.symbols
    }

    pub fn manifest(&self) -> Manifest {
        self.manifest
    }

    /// First chunk index of the current revision log (container decoding
    /// starts a fresh revision at 0).
    pub fn base(&self) -> usize {
        self.base
    }

    /// Decode back to the owned model.  Mirrors [`StorageModule::to_model`].
    pub fn to_model(&self) -> Result<ModelModule, ChunkError> {
        let get = |id: ChunkId| -> Result<ChunkRef<'a>, ChunkError> {
            self.chunk(id).cloned().ok_or(ChunkError::ContainerTooShort)
        };
        let mut decoder = Decoder {
            ops_chunk: get(self.manifest.ops)?,
            operands: get(self.manifest.operands)?,
            operand_types: get(self.manifest.operand_types)?,
            results: get(self.manifest.results)?,
            attrs: get(self.manifest.attrs)?,
            attr_bytes: get(self.manifest.attr_bytes)?,
            regions: get(self.manifest.regions)?,
            successors: get(self.manifest.successors)?,
            symbols: &self.symbols,
        };
        let total = decoder.ops_chunk.records();
        Ok(ModelModule::new(decoder.build_region(0, total)?))
    }
}

impl StorageModule {
    /// Serialize to the chunk container format (T-016).
    pub fn to_container(&self) -> Vec<u8> {
        encode_container(self)
    }

    /// Export in canonical order: decode the live revision, then encode it
    /// from scratch so an incrementally reached state writes the same bytes
    /// as a one-shot build (T-016/T-017).
    pub fn to_canonical_container(&self) -> Result<Vec<u8>, ChunkError> {
        let model = self.to_model()?;
        Ok(StorageModule::from_model(&model)?.to_container())
    }

    /// Serialize to the paged container (code pages + resource/symbol pages
    /// behind a page table).  Default page size is 16 KiB (Apple Silicon VM
    /// page size); 32/64 KiB are evaluated in `examples/paged_sizes.rs`.
    pub fn to_paged_container(&self, page_size: PageSize) -> Result<PagedContainer, PageError> {
        crate::pages::encode_paged(&self.to_container(), page_size)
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

    fn sample_model() -> crate::model::Module {
        use crate::model::{Attr, Operation, Region, Span, Type};
        let mut attrs = std::collections::BTreeMap::new();
        attrs.insert("label".to_string(), Attr::str("a -> b"));
        attrs.insert("n".to_string(), Attr::Int(-7));
        attrs.insert("x".to_string(), Attr::Float(1.25));
        attrs.insert("flag".to_string(), Attr::Bool(true));
        attrs.insert("unit".to_string(), Attr::Unit);
        attrs.insert("ty".to_string(), Attr::Type(Type::new("diagram.node")));
        attrs.insert("bytes".to_string(), Attr::Bytes(vec![0, 159, 146, 150]));
        attrs.insert(
            "arr".to_string(),
            Attr::Array(vec![Attr::Int(1), Attr::str("two"), Attr::Bool(false)]),
        );
        attrs.insert(
            "dict".to_string(),
            Attr::Dict(
                [
                    ("k1".to_string(), Attr::str("v1")),
                    (
                        "k2".to_string(),
                        Attr::Array(vec![Attr::Float(-0.5), Attr::Unit]),
                    ),
                ]
                .into_iter()
                .collect(),
            ),
        );
        let inner = Operation::new("diagram.node")
            .with_attr("id", Attr::str("inner"))
            .with_region(vec![Operation::new("diagram.leaf")]);
        let nested = Operation::new("diagram.cluster")
            .with_region(vec![inner])
            .with_result(9, Type::new("diagram.cluster"))
            .with_operand(3, Type::new("diagram.node"));
        let mut doc = Operation::new("diagram.document");
        doc.attrs = attrs;
        doc.span = Some(Span {
            file: Some("input.dot".to_string()),
            line: 4,
            column: 12,
        });
        doc.successors = vec![1, 2];
        doc.regions.push(Region { ops: vec![nested] });
        crate::model::Module::new(vec![doc])
    }

    #[test]
    fn model_module_roundtrips_through_chunks() {
        let model = sample_model();
        let stored = StorageModule::from_model(&model).unwrap();
        assert!(stored.dir.len() >= 8);
        let decoded = stored.to_model().unwrap();
        assert_eq!(decoded, model);
        assert_eq!(
            crate::text::print_generic(&decoded),
            crate::text::print_generic(&model)
        );
    }

    #[test]
    fn storage_module_keeps_identity_through_index() {
        let stored = StorageModule::from_model(&sample_model()).unwrap();
        let name = stored.index.symbols().get("diagram.document");
        assert!(name.is_some());
        assert_eq!(
            stored.index.symbols().resolve(name.unwrap()),
            Some("diagram.document")
        );
        assert_eq!(stored.dir.get(stored.manifest.ops).unwrap().records(), 4);
    }

    #[test]
    fn append_only_revision_keeps_old_chunks_and_regenerates() {
        let first = sample_model();
        let mut second = first.clone();
        second.ops.push(
            crate::model::Operation::new("diagram.document").with_attr("id", Attr::str("second")),
        );
        let mut stored = StorageModule::from_model(&first).unwrap();
        let original_chunks = stored.dir.len();
        let first_ptr = stored.dir.get(ChunkId(0)).unwrap().as_bytes().as_ptr();
        stored.append_model(&second).unwrap();
        assert_eq!(stored.dir.len(), original_chunks * 2);
        assert_eq!(
            stored.dir.get(ChunkId(0)).unwrap().as_bytes().as_ptr(),
            first_ptr,
            "existing chunk bytes must not be rewritten"
        );
        assert_eq!(stored.to_model().unwrap(), second);
        assert!(stored.appended_bytes > 0);
        assert!(stored.should_regenerate(0.01));
        let live = stored.live_bytes;
        stored.regenerate(&second).unwrap();
        assert_eq!(stored.dir.len(), original_chunks);
        assert_eq!(stored.appended_bytes, 0);
        assert_eq!(stored.live_bytes, live);
        assert_eq!(stored.to_model().unwrap(), second);
        assert_eq!(
            stored.to_container(),
            StorageModule::from_model(&second).unwrap().to_container()
        );
    }

    #[test]
    fn canonical_export_matches_from_scratch_before_regeneration() {
        let first = sample_model();
        let mut second = first.clone();
        second.ops.push(
            crate::model::Operation::new("diagram.document").with_attr("id", Attr::str("second")),
        );
        let mut stored = StorageModule::from_model(&first).unwrap();
        stored.append_model(&second).unwrap();
        assert_ne!(stored.appended_bytes, 0);
        assert_eq!(
            stored.to_canonical_container().unwrap(),
            StorageModule::from_model(&second).unwrap().to_container(),
            "canonical export must match a one-shot build without mutating storage"
        );
        assert_ne!(stored.appended_bytes, 0);
    }

    #[test]
    fn container_roundtrips_and_borrows_chunk_bytes() {
        let model = sample_model();
        let stored = StorageModule::from_model(&model).unwrap();
        let bytes = stored.to_container();
        let view = ContainerView::parse(&bytes).expect("parse container");
        assert_eq!(view.chunks(), stored.dir.len());
        assert_eq!(view.base(), 0);
        assert_eq!(view.to_model().expect("decode"), model);
        let chunk = view.chunk(view.manifest().ops).expect("ops chunk");
        let base = bytes.as_ptr() as usize;
        let payload = chunk.payload().as_ptr() as usize;
        assert!(payload >= base && payload < base + bytes.len());

        let mut bad_schema = bytes.clone();
        bad_schema[8] ^= 0xff;
        assert!(matches!(
            ContainerView::parse(&bad_schema).unwrap_err(),
            ChunkError::SchemaMismatch { .. }
        ));
        let mut truncated = bytes.clone();
        truncated.truncate(bytes.len() - 1);
        assert!(matches!(
            ContainerView::parse(&truncated).unwrap_err(),
            ChunkError::LengthMismatch { .. }
        ));
        let corrupted = b"XXXX".to_vec();
        assert!(matches!(
            ContainerView::parse(&corrupted).unwrap_err(),
            ChunkError::ContainerTooShort
        ));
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
