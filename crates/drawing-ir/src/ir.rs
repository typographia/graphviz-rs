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
use crate::schema_gen;
use std::cell::OnceCell;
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
    ElementPatch = 8,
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
            8 => ChunkKind::ElementPatch,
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
    pub const fn width(self) -> usize {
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
    BadPatch(String),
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
            ChunkError::BadPatch(message) => write!(f, "malformed element patch: {message}"),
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

    pub fn from_vec(bytes: Vec<u8>) -> Pool {
        Pool { bytes }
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

    fn typed_col(&self, column: usize, row: u32, ty: ColumnType) -> Result<&'a [u8], ChunkError> {
        self.check_row(row)?;
        let Some(meta) = self.meta.columns.get(column) else {
            return Err(ChunkError::ColumnUnknown(column.to_string()));
        };
        if meta.ty != ty {
            return Err(ChunkError::ColumnTypeMismatch {
                column: meta.name.clone(),
                expected: ty,
            });
        }
        Ok(self.meta.cell(self.payload(), meta, row))
    }

    pub fn u8_col(&self, column: usize, row: u32) -> Result<u8, ChunkError> {
        Ok(self.typed_col(column, row, ColumnType::U8)?[0])
    }

    pub fn u16_col(&self, column: usize, row: u32) -> Result<u16, ChunkError> {
        let bytes = self.typed_col(column, row, ColumnType::U16)?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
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

    pub fn i64_col(&self, column: usize, row: u32) -> Result<i64, ChunkError> {
        let bytes = self.typed_col(column, row, ColumnType::I64)?;
        Ok(i64::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]))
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

    /// Borrow a raw byte range from the payload of a byte-valued chunk.
    pub fn raw_bytes(&self, start: usize, len: usize) -> Result<&'a [u8], ChunkError> {
        let end = start.checked_add(len).ok_or(ChunkError::LengthMismatch {
            expected: self.meta.payload_len,
            actual: usize::MAX,
        })?;
        self.payload()
            .get(start..end)
            .ok_or(ChunkError::LengthMismatch {
                expected: self.meta.payload_len,
                actual: end,
            })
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

    /// Build a chunk directly from pre-encoded fixed-width rows.
    pub fn from_record_rows(
        kind: ChunkKind,
        spec: &[ColumnSpec],
        rows: &[u8],
        record_count: u32,
    ) -> Result<Chunk, ChunkError> {
        let expected = record_count as usize * row_len(spec);
        if rows.len() != expected {
            return Err(ChunkError::LengthMismatch {
                expected,
                actual: rows.len(),
            });
        }
        let mut out = Vec::with_capacity(HEADER_LEN + descriptor_len(spec) + rows.len());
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
        out.extend_from_slice(rows);
        Chunk::from_bytes(out)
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

impl ChunkBuilder {
    pub fn new(kind: ChunkKind, spec: &[ColumnSpec]) -> ChunkBuilder {
        ChunkBuilder::with_pool(kind, spec, Pool::new())
    }

    pub fn with_pool(kind: ChunkKind, spec: &[ColumnSpec], pool: Pool) -> ChunkBuilder {
        let mut offsets = Vec::with_capacity(spec.len());
        let mut offset = 0usize;
        for column in spec {
            offsets.push(offset);
            offset += column.ty.width();
        }
        ChunkBuilder {
            kind,
            spec: spec.to_vec(),
            offsets,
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
            .position(|spec| spec.name == column)
            .ok_or_else(|| ChunkError::ColumnUnknown(column.to_string()))?;
        self.write_col(index, cell)
    }

    fn write_col(&mut self, index: usize, cell: Cell) -> Result<(), ChunkError> {
        let Some(spec) = self.spec.get(index) else {
            return Err(ChunkError::ColumnUnknown(index.to_string()));
        };
        if !cell.matches(spec.ty) {
            return Err(ChunkError::ColumnTypeMismatch {
                column: spec.name.to_string(),
                expected: spec.ty,
            });
        }
        let row = self.row_start.ok_or(ChunkError::BadColumnBlock)?;
        let offset = self.offsets[index];
        let width = spec.ty.width();
        let mut bytes = [0u8; 8];
        cell.write_into(&mut bytes[..width]);
        self.pool
            .set(row + offset..row + offset + width, &bytes[..width]);
        Ok(())
    }

    pub fn set_u8(&mut self, column: &str, value: u8) -> Result<(), ChunkError> {
        self.write(column, Cell::U8(value))
    }

    pub fn set_u8_col(&mut self, column: usize, value: u8) -> Result<(), ChunkError> {
        self.write_col(column, Cell::U8(value))
    }

    pub fn set_u16(&mut self, column: &str, value: u16) -> Result<(), ChunkError> {
        self.write(column, Cell::U16(value))
    }

    pub fn set_u16_col(&mut self, column: usize, value: u16) -> Result<(), ChunkError> {
        self.write_col(column, Cell::U16(value))
    }

    pub fn set_u32(&mut self, column: &str, value: u32) -> Result<(), ChunkError> {
        self.write(column, Cell::U32(value))
    }

    pub fn set_u32_col(&mut self, column: usize, value: u32) -> Result<(), ChunkError> {
        self.write_col(column, Cell::U32(value))
    }

    pub fn set_u64(&mut self, column: &str, value: u64) -> Result<(), ChunkError> {
        self.write(column, Cell::U64(value))
    }

    pub fn set_u64_col(&mut self, column: usize, value: u64) -> Result<(), ChunkError> {
        self.write_col(column, Cell::U64(value))
    }

    pub fn set_i32(&mut self, column: &str, value: i32) -> Result<(), ChunkError> {
        self.write(column, Cell::I32(value))
    }

    pub fn set_i32_col(&mut self, column: usize, value: i32) -> Result<(), ChunkError> {
        self.write_col(column, Cell::I32(value))
    }

    pub fn set_i64(&mut self, column: &str, value: i64) -> Result<(), ChunkError> {
        self.write(column, Cell::I64(value))
    }

    pub fn set_i64_col(&mut self, column: usize, value: i64) -> Result<(), ChunkError> {
        self.write_col(column, Cell::I64(value))
    }

    pub fn set_f64(&mut self, column: &str, value: f64) -> Result<(), ChunkError> {
        self.write(column, Cell::F64(value))
    }

    pub fn set_f64_col(&mut self, column: usize, value: f64) -> Result<(), ChunkError> {
        self.write_col(column, Cell::F64(value))
    }

    pub fn set_bool(&mut self, column: &str, value: bool) -> Result<(), ChunkError> {
        self.write(column, Cell::Bool(value))
    }

    pub fn set_bool_col(&mut self, column: usize, value: bool) -> Result<(), ChunkError> {
        self.write_col(column, Cell::Bool(value))
    }

    pub fn set_symbol(&mut self, column: &str, value: SymbolId) -> Result<(), ChunkError> {
        self.write(column, Cell::Symbol(value))
    }

    pub fn set_symbol_col(&mut self, column: usize, value: SymbolId) -> Result<(), ChunkError> {
        self.write_col(column, Cell::Symbol(value))
    }

    fn append_single_column(
        &mut self,
        expected: ColumnType,
        rows: usize,
    ) -> Result<(), ChunkError> {
        if self.row_start.is_some() || self.spec.len() != 1 || self.spec[0].ty != expected {
            return Err(ChunkError::BadColumnBlock);
        }
        let total = self
            .rows
            .checked_add(u32::try_from(rows).map_err(|_| ChunkError::LengthMismatch {
                expected: u32::MAX as usize,
                actual: rows,
            })?)
            .ok_or(ChunkError::LengthMismatch {
                expected: u32::MAX as usize,
                actual: rows,
            })?;
        self.rows = total;
        Ok(())
    }

    /// Append a dense run of rows to a single-column U8 chunk without
    /// building one row at a time (T-021/T-023).
    pub fn append_u8_column(&mut self, bytes: &[u8]) -> Result<(), ChunkError> {
        self.append_single_column(ColumnType::U8, bytes.len())?;
        self.pool.write(bytes);
        Ok(())
    }

    pub fn append_u32_column(&mut self, values: &[u32]) -> Result<(), ChunkError> {
        self.append_single_column(ColumnType::U32, values.len())?;
        for &value in values {
            self.pool.write(&value.to_le_bytes());
        }
        Ok(())
    }

    pub fn append_i64_column(&mut self, values: &[i64]) -> Result<(), ChunkError> {
        self.append_single_column(ColumnType::I64, values.len())?;
        for &value in values {
            self.pool.write(&value.to_le_bytes());
        }
        Ok(())
    }

    pub fn append_f64_column(&mut self, values: &[f64]) -> Result<(), ChunkError> {
        self.append_single_column(ColumnType::F64, values.len())?;
        for &value in values {
            self.pool.write(&value.to_le_bytes());
        }
        Ok(())
    }

    pub fn push_row(&mut self, cells: &[Cell]) -> Result<(), ChunkError> {
        if self.row_start.is_some() {
            return Err(ChunkError::BadColumnBlock);
        }
        if cells.len() != self.spec.len() {
            return Err(ChunkError::ColumnCount);
        }
        for (cell, column) in cells.iter().zip(&self.spec) {
            if !cell.matches(column.ty) {
                return Err(ChunkError::ColumnTypeMismatch {
                    column: column.name.to_string(),
                    expected: column.ty,
                });
            }
        }
        let start = self.pool.write_zeroes(row_len(&self.spec)).start;
        for ((cell, column), &offset) in cells.iter().zip(&self.spec).zip(&self.offsets) {
            let width = column.ty.width();
            let mut bytes = [0u8; 8];
            cell.write_into(&mut bytes[..width]);
            self.pool
                .set(start + offset..start + offset + width, &bytes[..width]);
        }
        self.rows = self.rows.checked_add(1).ok_or(ChunkError::LengthMismatch {
            expected: u32::MAX as usize,
            actual: self.rows as usize + 1,
        })?;
        Ok(())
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

    fn cell_range(&self, column: &str, row: u32) -> Result<(usize, ColumnType), ChunkError> {
        if self.row_start.is_some() {
            return Err(ChunkError::BadColumnBlock);
        }
        if row >= self.rows {
            return Err(ChunkError::RowOutOfRange {
                row,
                records: self.rows,
            });
        }
        let index = self
            .spec
            .iter()
            .position(|spec| spec.name == column)
            .ok_or_else(|| ChunkError::ColumnUnknown(column.to_string()))?;
        let start = row as usize * row_len(&self.spec) + self.offsets[index];
        Ok((start, self.spec[index].ty))
    }

    /// Patch one cell in an already-written row (used by chunk builders that
    /// wire linked records and update header counts as rows are appended).
    pub fn set_cell_at(&mut self, column: &str, row: u32, cell: Cell) -> Result<(), ChunkError> {
        let (start, ty) = self.cell_range(column, row)?;
        if !cell.matches(ty) {
            return Err(ChunkError::ColumnTypeMismatch {
                column: column.to_string(),
                expected: ty,
            });
        }
        let width = ty.width();
        let mut bytes = [0u8; 8];
        cell.write_into(&mut bytes[..width]);
        self.pool.set(start..start + width, &bytes[..width]);
        Ok(())
    }

    pub fn set_u32_at(&mut self, column: &str, row: u32, value: u32) -> Result<(), ChunkError> {
        self.set_cell_at(column, row, Cell::U32(value))
    }

    pub fn set_u64_at(&mut self, column: &str, row: u32, value: u64) -> Result<(), ChunkError> {
        self.set_cell_at(column, row, Cell::U64(value))
    }

    pub fn set_bool_at(&mut self, column: &str, row: u32, value: bool) -> Result<(), ChunkError> {
        self.set_cell_at(column, row, Cell::Bool(value))
    }

    fn read_cell(&self, column: &str, row: u32, expected: ColumnType) -> Result<&[u8], ChunkError> {
        let (start, ty) = self.cell_range(column, row)?;
        if ty != expected {
            return Err(ChunkError::ColumnTypeMismatch {
                column: column.to_string(),
                expected,
            });
        }
        let width = ty.width();
        Ok(&self.pool.bytes()[start..start + width])
    }

    pub fn u8_at(&self, column: &str, row: u32) -> Result<u8, ChunkError> {
        let bytes = self.read_cell(column, row, ColumnType::U8)?;
        Ok(bytes[0])
    }

    pub fn u32_at(&self, column: &str, row: u32) -> Result<u32, ChunkError> {
        let bytes = self.read_cell(column, row, ColumnType::U32)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    pub fn u64_at(&self, column: &str, row: u32) -> Result<u64, ChunkError> {
        let bytes = self.read_cell(column, row, ColumnType::U64)?;
        Ok(u64::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]))
    }

    pub fn bool_at(&self, column: &str, row: u32) -> Result<bool, ChunkError> {
        let bytes = self.read_cell(column, row, ColumnType::Bool)?;
        Ok(bytes[0] != 0)
    }

    pub fn symbol_at(&self, column: &str, row: u32) -> Result<SymbolId, ChunkError> {
        let bytes = self.read_cell(column, row, ColumnType::Symbol)?;
        Ok(SymbolId(u32::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3],
        ])))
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

    pub(crate) fn finish_ref(&self) -> Result<Chunk, ChunkError> {
        if self.row_start.is_some() {
            return Err(ChunkError::BadColumnBlock);
        }
        let range = 0..self.pool.len();
        self.pool.freeze(range, self.kind, &self.spec, self.rows)
    }

    pub fn from_u8_column(
        kind: ChunkKind,
        column: &'static str,
        bytes: Vec<u8>,
    ) -> Result<Chunk, ChunkError> {
        let rows = u32::try_from(bytes.len()).map_err(|_| ChunkError::LengthMismatch {
            expected: u32::MAX as usize,
            actual: bytes.len(),
        })?;
        let spec = [ColumnSpec::new(column, ColumnType::U8)];
        ChunkBuilder {
            kind,
            spec: spec.to_vec(),
            offsets: vec![0],
            pool: Pool::from_vec(bytes),
            row_start: None,
            rows,
        }
        .finish()
    }

    pub fn finish(self) -> Result<Chunk, ChunkError> {
        self.finish_ref()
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
    arena: String,
    ends: Vec<u32>,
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
        let id = SymbolId(self.ends.len() as u32);
        self.arena.push_str(value);
        self.ends.push(self.arena.len() as u32);
        lookup.insert(value.to_string(), id);
        id
    }

    /// Build a table from an already ordered symbol list (container decode).
    /// The reverse lookup stays unbuilt until the table is used as a writer.
    pub fn from_ordered(strings: Vec<String>) -> SymbolTable {
        let total: usize = strings.iter().map(String::len).sum();
        let mut arena = String::with_capacity(total);
        let mut ends = Vec::with_capacity(strings.len());
        for value in strings {
            arena.push_str(&value);
            ends.push(arena.len() as u32);
        }
        SymbolTable {
            arena,
            ends,
            lookup: None,
        }
    }

    pub fn resolve(&self, id: SymbolId) -> Option<&str> {
        let index = id.0 as usize;
        if index >= self.ends.len() {
            return None;
        }
        let start = if index == 0 {
            0
        } else {
            self.ends[index - 1] as usize
        };
        let end = self.ends[index] as usize;
        self.arena.get(start..end)
    }

    pub fn get(&self, value: &str) -> Option<SymbolId> {
        match &self.lookup {
            Some(lookup) => lookup.get(value).copied(),
            None => (0..self.ends.len())
                .find(|&index| self.resolve(SymbolId(index as u32)) == Some(value))
                .map(|index| SymbolId(index as u32)),
        }
    }

    pub fn len(&self) -> usize {
        self.ends.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (SymbolId, &str)> {
        (0..self.ends.len()).map(|index| {
            (
                SymbolId(index as u32),
                self.resolve(SymbolId(index as u32)).unwrap_or(""),
            )
        })
    }
}

pub(crate) trait SymbolResolver {
    fn resolve(&self, id: SymbolId) -> Option<&str>;
}

impl SymbolResolver for SymbolTable {
    fn resolve(&self, id: SymbolId) -> Option<&str> {
        SymbolTable::resolve(self, id)
    }
}

#[derive(Clone, Debug)]
struct BorrowedSymbols<'a> {
    offsets: &'a [u8],
    blob: &'a [u8],
}

impl<'a> BorrowedSymbols<'a> {
    fn len(&self) -> usize {
        self.offsets.len() / 4
    }

    fn offset(&self, index: usize) -> Option<usize> {
        let at = index * 4;
        let bytes = self.offsets.get(at..at + 4)?;
        Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize)
    }

    fn slice(&self, index: usize) -> Option<&'a [u8]> {
        if index >= self.len() {
            return None;
        }
        let start = self.offset(index)?;
        let end = self.offset(index + 1).unwrap_or(self.blob.len());
        let blob: &'a [u8] = self.blob;
        blob.get(start..end)
    }

    fn resolve_str(&self, id: SymbolId) -> Option<&'a str> {
        let slice = self.slice(id.0 as usize)?;
        std::str::from_utf8(slice).ok()
    }

    fn to_symbol_table(&self) -> SymbolTable {
        let mut strings = Vec::with_capacity(self.len());
        for index in 0..self.len() {
            let slice = self.slice(index).unwrap_or_default();
            strings.push(std::str::from_utf8(slice).unwrap_or("").to_string());
        }
        SymbolTable::from_ordered(strings)
    }
}

impl SymbolResolver for BorrowedSymbols<'_> {
    fn resolve(&self, id: SymbolId) -> Option<&str> {
        self.resolve_str(id)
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

    pub fn clear_latest(&mut self) {
        self.latest.clear();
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

use crate::model::{Attr, Module as ModelModule, Operation, Region, Span, Type};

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

pub(crate) const ATTR_UNIT: u8 = 1;
pub(crate) const ATTR_BOOL: u8 = 2;
pub(crate) const ATTR_INT: u8 = 3;
pub(crate) const ATTR_FLOAT: u8 = 4;
pub(crate) const ATTR_STR: u8 = 5;
pub(crate) const ATTR_BYTES: u8 = 6;
pub(crate) const ATTR_TYPE: u8 = 7;
pub(crate) const ATTR_ARRAY: u8 = 8;
pub(crate) const ATTR_DICT: u8 = 9;
pub(crate) const ATTR_F64_ARRAY: u8 = 10;
pub(crate) const ATTR_I64_ARRAY: u8 = 11;
pub(crate) const ATTR_U32_ARRAY: u8 = 12;
pub(crate) const ATTR_BOOL_ARRAY: u8 = 13;
pub(crate) const ATTR_F64_MATRIX: u8 = 14;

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
}

#[derive(Clone, Copy, Debug, Default)]
struct RegionRec {
    start: u32,
    flat_count: u32,
}

fn pack_range(start: usize, len: usize) -> u64 {
    u64::from(start as u32) | (u64::from(len as u32) << 32)
}

pub(crate) fn unpack_range(bits: u64) -> (usize, usize) {
    ((bits & 0xffff_ffff) as usize, (bits >> 32) as usize)
}

fn dense_array_kind(items: &[Attr]) -> Option<u8> {
    if items.is_empty() {
        return None;
    }
    if items
        .iter()
        .all(|item| matches!(item, Attr::Array(inner) if !inner.is_empty()))
    {
        let mut cols = None;
        let mut all_float = true;
        for item in items {
            let Attr::Array(inner) = item else {
                return None;
            };
            match cols {
                None => cols = Some(inner.len()),
                Some(cols) if cols == inner.len() => {}
                Some(_) => return None,
            }
            if !inner.iter().all(|value| matches!(value, Attr::Float(_))) {
                all_float = false;
                break;
            }
        }
        if all_float {
            let _ = cols;
            return Some(ATTR_F64_MATRIX);
        }
    }
    if items.iter().all(|item| matches!(item, Attr::Float(_))) {
        return Some(ATTR_F64_ARRAY);
    }
    if items.iter().all(|item| matches!(item, Attr::Int(_))) {
        let fits_u32 = items.iter().all(
            |item| matches!(item, Attr::Int(value) if *value >= 0 && *value <= i64::from(u32::MAX)),
        );
        return Some(if fits_u32 {
            ATTR_U32_ARRAY
        } else {
            ATTR_I64_ARRAY
        });
    }
    if items.iter().all(|item| matches!(item, Attr::Bool(_))) {
        return Some(ATTR_BOOL_ARRAY);
    }
    None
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
                let start = self.attr_bytes.len();
                self.attr_bytes.extend_from_slice(bytes);
                self.attrs[index].bits = pack_range(start, bytes.len());
            }
            Attr::Type(ty) => {
                self.attrs[index].kind = ATTR_TYPE;
                self.attrs[index].bits = u64::from(self.symbols.intern(ty.name()).0);
            }
            Attr::Array(items) => {
                if let Some(kind) = dense_array_kind(items) {
                    let start = self.attr_bytes.len();
                    match kind {
                        ATTR_F64_ARRAY => {
                            for item in items {
                                if let Attr::Float(value) = item {
                                    self.attr_bytes.extend_from_slice(&value.to_le_bytes());
                                }
                            }
                        }
                        ATTR_I64_ARRAY => {
                            for item in items {
                                if let Attr::Int(value) = item {
                                    self.attr_bytes.extend_from_slice(&value.to_le_bytes());
                                }
                            }
                        }
                        ATTR_U32_ARRAY => {
                            for item in items {
                                if let Attr::Int(value) = item {
                                    self.attr_bytes
                                        .extend_from_slice(&(*value as u32).to_le_bytes());
                                }
                            }
                        }
                        ATTR_BOOL_ARRAY => {
                            for item in items {
                                if let Attr::Bool(value) = item {
                                    self.attr_bytes.push(u8::from(*value));
                                }
                            }
                        }
                        ATTR_F64_MATRIX => {
                            for item in items {
                                if let Attr::Array(inner) = item {
                                    for value in inner {
                                        if let Attr::Float(value) = value {
                                            self.attr_bytes.extend_from_slice(&value.to_le_bytes());
                                        }
                                    }
                                }
                            }
                        }
                        _ => unreachable!("dense_array_kind returns a dense attr kind"),
                    }
                    self.attrs[index].kind = kind;
                    self.attrs[index].child_count = items.len() as u32;
                    self.attrs[index].bits = pack_range(start, self.attr_bytes.len() - start);
                } else {
                    self.attrs[index].kind = ATTR_ARRAY;
                    self.attrs[index].child_count = items.len() as u32;
                    for item in items {
                        self.encode_attr(SymbolId::default(), item);
                    }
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
        let mut build_ops =
            ChunkBuilder::new(ChunkKind::Element, schema_gen::OPERATION_RECORD_COLUMNS);
        for op in &self.ops {
            build_ops.begin_row()?;
            build_ops.set_operation_record(&schema_gen::OperationRecord {
                name: op.name,
                span_file: op.span_file,
                span_line: op.span_line,
                span_col: op.span_col,
                has_span: op.has_span,
                operand_start: op.operand_start,
                operand_count: op.operand_count,
                operand_type_start: op.operand_type_start,
                operand_type_count: op.operand_type_count,
                result_start: op.result_start,
                result_count: op.result_count,
                attr_start: op.attr_start,
                attr_count: op.attr_count,
                region_start: op.region_start,
                region_count: op.region_count,
                successor_start: op.successor_start,
                successor_count: op.successor_count,
                flat_count: op.flat_count,
            })?;
            build_ops.end_row()?;
        }
        let ops = dir.push(build_ops.finish()?);

        let mut build_operands =
            ChunkBuilder::new(ChunkKind::Element, schema_gen::VALUE_RECORD_COLUMNS);
        for &value in &self.operands {
            build_operands.begin_row()?;
            build_operands.set_value_record(&schema_gen::ValueRecord { value })?;
            build_operands.end_row()?;
        }
        let operands = dir.push(build_operands.finish()?);

        let mut build_types =
            ChunkBuilder::new(ChunkKind::Element, schema_gen::TYPE_RECORD_COLUMNS);
        for &ty in &self.operand_types {
            build_types.begin_row()?;
            build_types.set_type_record(&schema_gen::TypeRecord { r#type: ty })?;
            build_types.end_row()?;
        }
        let operand_types = dir.push(build_types.finish()?);

        let mut build_results =
            ChunkBuilder::new(ChunkKind::Element, schema_gen::RESULT_RECORD_COLUMNS);
        for &(value, ty) in &self.results {
            build_results.begin_row()?;
            build_results.set_result_record(&schema_gen::ResultRecord { value, r#type: ty })?;
            build_results.end_row()?;
        }
        let results = dir.push(build_results.finish()?);

        let mut build_attrs =
            ChunkBuilder::new(ChunkKind::Attribute, schema_gen::ATTRIBUTE_RECORD_COLUMNS);
        for attr in &self.attrs {
            build_attrs.begin_row()?;
            build_attrs.set_attribute_record(&schema_gen::AttributeRecord {
                kind: attr.kind,
                key: attr.key,
                bits: attr.bits,
                child_count: attr.child_count,
            })?;
            build_attrs.end_row()?;
        }
        let attrs = dir.push(build_attrs.finish()?);

        let mut build_bytes =
            ChunkBuilder::new(ChunkKind::Extension, schema_gen::BYTE_RECORD_COLUMNS);
        build_bytes.append_u8_column(&self.attr_bytes)?;
        let attr_bytes = dir.push(build_bytes.finish()?);

        let mut build_regions =
            ChunkBuilder::new(ChunkKind::Element, schema_gen::REGION_RECORD_COLUMNS);
        for region in &self.regions {
            build_regions.begin_row()?;
            build_regions.set_region_record(&schema_gen::RegionRecord {
                start: region.start,
                flat_count: region.flat_count,
            })?;
            build_regions.end_row()?;
        }
        let regions = dir.push(build_regions.finish()?);

        let mut build_successors =
            ChunkBuilder::new(ChunkKind::Element, schema_gen::SUCCESSOR_RECORD_COLUMNS);
        for &value in &self.successors {
            build_successors.begin_row()?;
            build_successors.set_successor_record(&schema_gen::SuccessorRecord { value })?;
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
        let rows = dir
            .get(manifest.ops)
            .map(Chunk::records)
            .unwrap_or_default();
        for row in 0..rows {
            index.set_latest(
                ElementId(u64::from(row)),
                RecordPtr {
                    chunk: manifest.ops,
                    row,
                },
            );
        }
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
        let before = self.to_model()?;
        self.append_model_with_previous(&before, model)
    }

    /// Append revision `model` when the caller already owns the previous
    /// model (used by [`crate::Session`]).  This avoids decoding or cloning the
    /// full previous model just to diff attribute changes.
    pub(crate) fn append_model_with_previous(
        &mut self,
        before: &ModelModule,
        model: &ModelModule,
    ) -> Result<(), ChunkError> {
        let mut changes = Vec::new();
        let mut flat = 0u64;
        let attr_only =
            collect_attr_changes(&before.ops, &model.ops, &mut flat, &mut changes).is_some();
        if attr_only {
            if changes.is_empty() {
                return Ok(());
            }
            let mut symbols = self.index.symbols.clone();
            let mut patches = Vec::with_capacity(changes.len());
            let mut encoded = true;
            for (element, op) in changes {
                match crate::op_storage::encode_patch(element, op, &mut symbols) {
                    Ok(chunk) => patches.push((element, chunk)),
                    Err(_) => {
                        encoded = false;
                        break;
                    }
                }
            }
            if encoded {
                for (element, chunk) in patches {
                    let bytes = chunk.byte_len();
                    let id = self.dir.push(chunk);
                    self.index
                        .set_latest(ElementId(element), RecordPtr { chunk: id, row: 0 });
                    self.appended_bytes += bytes;
                }
                *self.index.symbols_mut() = symbols;
                return Ok(());
            }
        }
        let (new_dir, new_manifest, symbols) = Self::encode(model, self.index.symbols.clone())?;
        let offset = self.dir.len() as u32;
        let mut appended = 0usize;
        for (_, chunk) in new_dir.iter() {
            appended += chunk.byte_len();
            self.dir.push(chunk.clone());
        }
        let manifest = Manifest {
            ops: ChunkId(new_manifest.ops.0 + offset),
            operands: ChunkId(new_manifest.operands.0 + offset),
            operand_types: ChunkId(new_manifest.operand_types.0 + offset),
            results: ChunkId(new_manifest.results.0 + offset),
            attrs: ChunkId(new_manifest.attrs.0 + offset),
            attr_bytes: ChunkId(new_manifest.attr_bytes.0 + offset),
            regions: ChunkId(new_manifest.regions.0 + offset),
            successors: ChunkId(new_manifest.successors.0 + offset),
        };
        let rows = self
            .dir
            .get(manifest.ops)
            .map(Chunk::records)
            .unwrap_or_default();
        self.index.clear_latest();
        for row in 0..rows {
            self.index.set_latest(
                ElementId(u64::from(row)),
                RecordPtr {
                    chunk: manifest.ops,
                    row,
                },
            );
        }
        self.manifest = manifest;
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
        let mut model = decode_model(
            |id| {
                self.dir
                    .get(id)
                    .ok_or(ChunkError::TooShort)
                    .map(Chunk::view)
            },
            self.manifest,
            self.index.symbols(),
        )?;
        let cutoff = manifest_max_id(self.manifest);
        for (id, chunk) in self.dir.iter() {
            if id.0 > cutoff && chunk.kind() == ChunkKind::ElementPatch {
                apply_patch_chunk(&mut model, &chunk.view(), self.index.symbols())?;
            }
        }
        Ok(model)
    }

    /// Verify the live chunk revision directly at a trust boundary without
    /// materializing the owned `Module` attribute tree.
    pub fn verify_at_boundary(&self) -> Result<(), Vec<crate::verify::VerifyError>> {
        crate::verify::verify_storage_at_boundary(self)
    }

    /// Verify the live chunk revision with caller-owned reusable scratch.
    pub fn verify_with_scratch(
        &self,
        scratch: &mut crate::verify::VerifyScratch,
    ) -> Result<(), Vec<crate::verify::VerifyError>> {
        crate::verify::verify_storage_with_scratch(self, scratch)
    }
}

fn patch_storage_error(error: crate::op_storage::StorageError) -> ChunkError {
    match error {
        crate::op_storage::StorageError::Chunk(error) => error,
        other => ChunkError::BadPatch(other.to_string()),
    }
}

pub(crate) fn manifest_max_id(manifest: Manifest) -> u32 {
    [
        manifest.ops,
        manifest.operands,
        manifest.operand_types,
        manifest.results,
        manifest.attrs,
        manifest.attr_bytes,
        manifest.regions,
        manifest.successors,
    ]
    .iter()
    .map(|id| id.0)
    .max()
    .unwrap_or(0)
}

fn decode_model<'a, S: SymbolResolver + ?Sized>(
    get: impl Fn(ChunkId) -> Result<ChunkRef<'a>, ChunkError>,
    manifest: Manifest,
    symbols: &S,
) -> Result<ModelModule, ChunkError> {
    let mut decoder = Decoder {
        ops_chunk: get(manifest.ops)?,
        operands: get(manifest.operands)?,
        operand_types: get(manifest.operand_types)?,
        results: get(manifest.results)?,
        attrs: get(manifest.attrs)?,
        attr_bytes: get(manifest.attr_bytes)?,
        regions: get(manifest.regions)?,
        successors: get(manifest.successors)?,
        symbols,
    };
    let total = decoder.ops_chunk.records();
    let ops = decoder.build_region(0, total)?;
    Ok(ModelModule::new(ops))
}

fn structural_same(a: &Operation, b: &Operation) -> bool {
    a.name == b.name
        && a.operands == b.operands
        && a.operand_types == b.operand_types
        && a.results == b.results
        && a.successors == b.successors
        && a.span == b.span
        && a.regions.len() == b.regions.len()
}

fn collect_attr_changes<'a>(
    before: &[Operation],
    after: &'a [Operation],
    flat: &mut u64,
    changes: &mut Vec<(u64, &'a Operation)>,
) -> Option<()> {
    if before.len() != after.len() {
        return None;
    }
    for (old, new) in before.iter().zip(after.iter()) {
        if !structural_same(old, new) {
            return None;
        }
        let index = *flat;
        *flat = flat.checked_add(1)?;
        if old.attrs != new.attrs {
            changes.push((index, new));
        }
        for (old_region, new_region) in old.regions.iter().zip(new.regions.iter()) {
            collect_attr_changes(&old_region.ops, &new_region.ops, flat, changes)?;
        }
    }
    Some(())
}

fn apply_patch_ops(
    ops: &mut [Operation],
    cursor: &mut u64,
    element: u64,
    op_name: &str,
    attrs: &std::collections::BTreeMap<String, Attr>,
) -> Result<bool, ChunkError> {
    for op in ops {
        let index = *cursor;
        *cursor += 1;
        if index == element {
            if op.name != op_name {
                return Err(ChunkError::BadPatch(format!(
                    "element {element} is '{}', patch is for '{op_name}'",
                    op.name
                )));
            }
            op.attrs = attrs.clone();
            return Ok(true);
        }
        for region in &mut op.regions {
            if apply_patch_ops(&mut region.ops, cursor, element, op_name, attrs)? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn apply_patch(
    model: &mut ModelModule,
    element: u64,
    op_name: &str,
    attrs: &std::collections::BTreeMap<String, Attr>,
) -> Result<(), ChunkError> {
    let mut cursor = 0u64;
    if apply_patch_ops(&mut model.ops, &mut cursor, element, op_name, attrs)? {
        Ok(())
    } else {
        Err(ChunkError::BadPatch(format!(
            "element {element} is out of range"
        )))
    }
}

fn apply_patch_chunk(
    model: &mut ModelModule,
    chunk: &ChunkRef<'_>,
    symbols: &SymbolTable,
) -> Result<(), ChunkError> {
    for row in 0..chunk.records() {
        let (element, op_name, attrs) =
            crate::op_storage::decode_patch(chunk, row, symbols).map_err(patch_storage_error)?;
        apply_patch(model, element, &op_name, &attrs)?;
    }
    Ok(())
}

struct Decoder<'a, 's, S: SymbolResolver + ?Sized> {
    ops_chunk: ChunkRef<'a>,
    operands: ChunkRef<'a>,
    operand_types: ChunkRef<'a>,
    results: ChunkRef<'a>,
    attrs: ChunkRef<'a>,
    attr_bytes: ChunkRef<'a>,
    regions: ChunkRef<'a>,
    successors: ChunkRef<'a>,
    symbols: &'s S,
}

impl<'a, 's, S: SymbolResolver + ?Sized> Decoder<'a, 's, S> {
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
            let size = self.ops_chunk.operation_record_flat_count(cursor)?;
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
        let record = self.ops_chunk.operation_record(row)?;
        let mut op = Operation::new(self.symbol(record.name)?);
        if record.has_span {
            let file = if record.span_file == SymbolId::default() {
                None
            } else {
                Some(self.symbol(record.span_file)?)
            };
            op.span = Some(Span {
                file,
                line: record.span_line,
                column: record.span_col,
            });
        }
        for i in 0..record.operand_count {
            op.operands
                .push(self.operands.value_record_value(record.operand_start + i)?);
        }
        for i in 0..record.operand_type_count {
            let symbol = self
                .operand_types
                .type_record_type(record.operand_type_start + i)?;
            op.operand_types.push(Type::new(self.symbol(symbol)?));
        }
        for i in 0..record.result_count {
            let result = self.results.result_record(record.result_start + i)?;
            op.results
                .push((result.value, Type::new(self.symbol(result.r#type)?)));
        }
        let mut cursor = record.attr_start;
        let attr_end = record.attr_start + record.attr_count;
        while cursor < attr_end {
            let key = self.symbol(self.attrs.attribute_record_key(cursor)?)?;
            let (value, next) = self.decode_attr(cursor)?;
            op.attrs.insert(key, value);
            cursor = next;
        }
        for i in 0..record.successor_count {
            op.successors.push(
                self.successors
                    .successor_record_value(record.successor_start + i)?,
            );
        }
        for i in 0..record.region_count {
            let region = self.regions.region_record(record.region_start + i)?;
            op.regions.push(Region {
                ops: self.build_region(region.start, region.flat_count)?,
            });
        }
        Ok(op)
    }

    fn decode_attr(&mut self, row: u32) -> Result<(Attr, u32), ChunkError> {
        let kind = self.attrs.attribute_record_kind(row)?;
        let child_count = self.attrs.attribute_record_child_count(row)?;
        let mut next = row + 1;
        let attr = match kind {
            ATTR_UNIT => Attr::Unit,
            ATTR_BOOL => Attr::Bool(self.attrs.attribute_record_bits(row)? != 0),
            ATTR_INT => Attr::Int(self.attrs.attribute_record_bits(row)? as i64),
            ATTR_FLOAT => Attr::Float(f64::from_bits(self.attrs.attribute_record_bits(row)?)),
            ATTR_STR => {
                let symbol = SymbolId(self.attrs.attribute_record_bits(row)? as u32);
                Attr::Str(self.symbol(symbol)?)
            }
            ATTR_BYTES => {
                let (start, len) = unpack_range(self.attrs.attribute_record_bits(row)?);
                Attr::Bytes(self.attr_bytes.raw_bytes(start, len)?.to_vec())
            }
            ATTR_TYPE => {
                let symbol = SymbolId(self.attrs.attribute_record_bits(row)? as u32);
                Attr::Type(Type::new(self.symbol(symbol)?))
            }
            ATTR_F64_ARRAY => {
                let (start, len) = unpack_range(self.attrs.attribute_record_bits(row)?);
                let bytes = self.attr_bytes.raw_bytes(start, len)?;
                if len != child_count as usize * 8 {
                    return Err(ChunkError::LengthMismatch {
                        expected: child_count as usize * 8,
                        actual: len,
                    });
                }
                let mut items = Vec::with_capacity(child_count as usize);
                for chunk in bytes.as_chunks::<8>().0 {
                    items.push(Attr::Float(f64::from_le_bytes(*chunk)));
                }
                Attr::Array(items)
            }
            ATTR_I64_ARRAY => {
                let (start, len) = unpack_range(self.attrs.attribute_record_bits(row)?);
                let bytes = self.attr_bytes.raw_bytes(start, len)?;
                if len != child_count as usize * 8 {
                    return Err(ChunkError::LengthMismatch {
                        expected: child_count as usize * 8,
                        actual: len,
                    });
                }
                let mut items = Vec::with_capacity(child_count as usize);
                for chunk in bytes.as_chunks::<8>().0 {
                    items.push(Attr::Int(i64::from_le_bytes(*chunk)));
                }
                Attr::Array(items)
            }
            ATTR_U32_ARRAY => {
                let (start, len) = unpack_range(self.attrs.attribute_record_bits(row)?);
                let bytes = self.attr_bytes.raw_bytes(start, len)?;
                if len != child_count as usize * 4 {
                    return Err(ChunkError::LengthMismatch {
                        expected: child_count as usize * 4,
                        actual: len,
                    });
                }
                let mut items = Vec::with_capacity(child_count as usize);
                for chunk in bytes.as_chunks::<4>().0 {
                    items.push(Attr::Int(i64::from(u32::from_le_bytes(*chunk))));
                }
                Attr::Array(items)
            }
            ATTR_BOOL_ARRAY => {
                let (start, len) = unpack_range(self.attrs.attribute_record_bits(row)?);
                let bytes = self.attr_bytes.raw_bytes(start, len)?;
                if len != child_count as usize {
                    return Err(ChunkError::LengthMismatch {
                        expected: child_count as usize,
                        actual: len,
                    });
                }
                Attr::Array(bytes.iter().map(|&value| Attr::Bool(value != 0)).collect())
            }
            ATTR_F64_MATRIX => {
                let (start, len) = unpack_range(self.attrs.attribute_record_bits(row)?);
                let bytes = self.attr_bytes.raw_bytes(start, len)?;
                if child_count == 0 || len % (child_count as usize * 8) != 0 {
                    return Err(ChunkError::LengthMismatch {
                        expected: child_count as usize * 8,
                        actual: len,
                    });
                }
                let cols = len / (child_count as usize * 8);
                let mut rows = Vec::with_capacity(child_count as usize);
                let mut cursor = 0usize;
                for _ in 0..child_count {
                    let mut inner = Vec::with_capacity(cols);
                    for _ in 0..cols {
                        let chunk = &bytes[cursor..cursor + 8];
                        inner.push(Attr::Float(f64::from_le_bytes([
                            chunk[0], chunk[1], chunk[2], chunk[3], chunk[4], chunk[5], chunk[6],
                            chunk[7],
                        ])));
                        cursor += 8;
                    }
                    rows.push(Attr::Array(inner));
                }
                Attr::Array(rows)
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
                    let key = self.symbol(self.attrs.attribute_record_key(next)?)?;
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
/// symbol index and validated symbol slices are materialized.
#[derive(Clone, Debug)]
pub struct ContainerView<'a> {
    chunks: Vec<ChunkRef<'a>>,
    symbols: BorrowedSymbols<'a>,
    resolved_symbols: Vec<&'a str>,
    owned_symbols: OnceCell<SymbolTable>,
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
        let offsets_end = strings_offset
            .checked_add(symbol_count * 4)
            .ok_or(ChunkError::ContainerTooShort)?;
        if offsets_end > chunks_offset || chunks_offset > bytes.len() {
            return Err(ChunkError::ContainerTooShort);
        }
        let offsets = bytes
            .get(strings_offset..offsets_end)
            .ok_or(ChunkError::ContainerTooShort)?;
        let blob = bytes
            .get(offsets_end..chunks_offset)
            .ok_or(ChunkError::ContainerTooShort)?;
        let borrowed = BorrowedSymbols { offsets, blob };
        let mut previous = 0usize;
        let mut resolved_symbols = Vec::with_capacity(symbol_count);
        for index in 0..symbol_count {
            let start = borrowed
                .offset(index)
                .ok_or(ChunkError::ContainerTooShort)?;
            if start < previous || start > blob.len() {
                return Err(ChunkError::ContainerTooShort);
            }
            previous = start;
            let end = borrowed.offset(index + 1).unwrap_or(blob.len());
            if end < start || end > blob.len() {
                return Err(ChunkError::ContainerTooShort);
            }
            let text = std::str::from_utf8(&blob[start..end])
                .map_err(|_| ChunkError::NonUtf8ColumnName)?;
            resolved_symbols.push(text);
        }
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
            symbols: borrowed,
            resolved_symbols,
            owned_symbols: OnceCell::new(),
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
        self.owned_symbols
            .get_or_init(|| self.symbols.to_symbol_table())
    }

    pub fn symbol_count(&self) -> usize {
        self.symbols.len()
    }

    /// Zero-copy symbol lookup into the borrowed container bytes.
    pub fn resolve_symbol(&self, id: SymbolId) -> Option<&'a str> {
        self.resolved_symbols.get(id.0 as usize).copied()
    }

    pub(crate) fn resolved_symbol_slices(&self) -> &[&'a str] {
        &self.resolved_symbols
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
        let mut model = decode_model(get, self.manifest, &self.symbols)?;
        let cutoff = manifest_max_id(self.manifest);
        if self
            .chunks
            .iter()
            .enumerate()
            .any(|(id, chunk)| id as u32 > cutoff && chunk.kind() == ChunkKind::ElementPatch)
        {
            let symbols = self.symbols();
            for (id, chunk) in self.chunks.iter().enumerate() {
                if id as u32 > cutoff && chunk.kind() == ChunkKind::ElementPatch {
                    apply_patch_chunk(&mut model, chunk, symbols)?;
                }
            }
        }
        Ok(model)
    }

    /// Verify this borrowed chunk container directly at a trust boundary.
    pub fn verify_at_boundary(&self) -> Result<(), Vec<crate::verify::VerifyError>> {
        crate::verify::verify_container_at_boundary(self)
    }

    /// Verify this borrowed chunk container with caller-owned reusable scratch.
    pub fn verify_with_scratch(
        &self,
        scratch: &mut crate::verify::VerifyScratch,
    ) -> Result<(), Vec<crate::verify::VerifyError>> {
        crate::verify::verify_container_with_scratch(self, scratch)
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
    fn dense_numeric_attr_arrays_roundtrip_with_minimal_records() {
        let mut doc = Operation::new("draw.scene");
        doc.attrs.insert(
            "points".into(),
            Attr::Array(vec![
                Attr::Array(vec![Attr::Float(1.0), Attr::Float(2.0)]),
                Attr::Array(vec![Attr::Float(3.5), Attr::Float(-4.25)]),
            ]),
        );
        doc.attrs.insert(
            "coords".into(),
            Attr::Array(vec![Attr::Float(1.25), Attr::Float(-0.5)]),
        );
        doc.attrs.insert(
            "counts".into(),
            Attr::Array(vec![Attr::Int(0), Attr::Int(7), Attr::Int(u32::MAX as i64)]),
        );
        doc.attrs.insert(
            "signed".into(),
            Attr::Array(vec![Attr::Int(-1), Attr::Int(9)]),
        );
        doc.attrs.insert(
            "flags".into(),
            Attr::Array(vec![Attr::Bool(true), Attr::Bool(false), Attr::Bool(true)]),
        );
        let module = ModelModule::new(vec![doc]);
        let stored = StorageModule::from_model(&module).unwrap();
        let attrs = stored.dir.get(stored.manifest.attrs).unwrap();
        assert!(attrs.records() < 20, "numeric arrays should use dense rows");
        assert_eq!(stored.to_model().unwrap(), module);
        let bytes = stored.to_container();
        let view = ContainerView::parse(&bytes).unwrap();
        assert_eq!(view.to_model().unwrap(), module);
    }

    #[test]
    fn container_symbol_lookup_borrows_zero_copy() {
        let module = sample_model();
        let stored = StorageModule::from_model(&module).unwrap();
        let bytes = stored.to_container();
        let view = ContainerView::parse(&bytes).unwrap();
        assert_eq!(view.symbol_count(), stored.index.symbols().len());
        let base = bytes.as_ptr() as usize;
        for (id, text) in stored.index.symbols().iter() {
            let resolved = view.resolve_symbol(id).expect("borrowed symbol");
            assert_eq!(resolved, text);
            let ptr = resolved.as_ptr() as usize;
            assert!(ptr >= base && ptr < base + bytes.len());
        }
        assert_eq!(view.symbols().len(), stored.index.symbols().len());
    }

    #[test]
    fn attribute_only_append_uses_one_element_patch_and_index_latest() {
        let base = ModelModule::new(vec![
            Operation::new("diagram.node").with_attr("id", Attr::str("a")),
            Operation::new("diagram.node").with_attr("id", Attr::str("b")),
            Operation::new("diagram.node").with_attr("id", Attr::str("c")),
        ]);
        let mut changed = base.clone();
        changed.ops[1]
            .attrs
            .insert("label".into(), Attr::str("updated"));
        let mut stored = StorageModule::from_model(&base).unwrap();
        let before_chunks = stored.dir.len();
        let before_bytes = stored.dir.get(ChunkId(0)).unwrap().as_bytes().to_vec();
        let before_live = stored.live_bytes;

        stored.append_model(&changed).unwrap();
        assert_eq!(stored.dir.len(), before_chunks + 1);
        let patch_id = ChunkId(before_chunks as u32);
        let patch = stored.dir.get(patch_id).unwrap();
        assert_eq!(patch.kind(), ChunkKind::ElementPatch);
        assert!(stored.appended_bytes < before_live);
        assert_eq!(stored.live_bytes, before_live);
        assert_eq!(stored.dir.get(ChunkId(0)).unwrap().as_bytes(), before_bytes);
        assert_eq!(
            stored.index.latest(ElementId(1)),
            Some(RecordPtr {
                chunk: patch_id,
                row: 0
            })
        );
        assert_eq!(
            stored.index.latest(ElementId(0)).unwrap().chunk,
            stored.manifest.ops
        );
        assert_eq!(stored.to_model().unwrap(), changed);

        let bytes = stored.to_container();
        let view = ContainerView::parse(&bytes).unwrap();
        assert_eq!(view.to_model().unwrap(), changed);
        assert_eq!(
            stored.to_canonical_container().unwrap(),
            StorageModule::from_model(&changed).unwrap().to_container()
        );
    }

    #[test]
    fn structural_append_after_patch_ignores_stale_patches() {
        let base = ModelModule::new(vec![
            Operation::new("diagram.node").with_attr("id", Attr::str("a")),
        ]);
        let mut edited = base.clone();
        edited.ops[0].attrs.insert("label".into(), Attr::str("v1"));
        let mut structural = edited.clone();
        structural
            .ops
            .push(Operation::new("diagram.node").with_attr("id", Attr::str("b")));
        let mut stored = StorageModule::from_model(&base).unwrap();
        stored.append_model(&edited).unwrap();
        let patch_id = ChunkId(stored.dir.len() as u32 - 1);
        assert_eq!(
            stored.dir.get(patch_id).unwrap().kind(),
            ChunkKind::ElementPatch
        );
        stored.append_model(&structural).unwrap();
        assert_eq!(stored.dir.len(), 8 + 1 + 8);
        assert_eq!(stored.to_model().unwrap(), structural);
        let bytes = stored.to_container();
        let view = ContainerView::parse(&bytes).unwrap();
        assert_eq!(view.to_model().unwrap(), structural);
    }

    #[test]
    fn attr_only_append_falls_back_for_non_schema_ops_without_partial_patches() {
        let base = ModelModule::new(vec![
            Operation::new("diagram.node").with_attr("id", Attr::str("a")),
            Operation::new("vendor.custom").with_attr("id", Attr::str("b")),
        ]);
        let mut changed = base.clone();
        changed.ops[0]
            .attrs
            .insert("label".into(), Attr::str("edit"));
        changed.ops[1]
            .attrs
            .insert("label".into(), Attr::str("edit"));
        let mut stored = StorageModule::from_model(&base).unwrap();
        let chunks = stored.dir.len();
        stored.append_model(&changed).unwrap();
        assert_eq!(
            stored.dir.len(),
            chunks * 2,
            "a failed element patch must fall back to one structural revision"
        );
        assert_eq!(stored.to_model().unwrap(), changed);
    }

    #[test]
    fn nested_attribute_patch_addresses_preorder_element() {
        let inner = Operation::new("diagram.node")
            .with_attr("id", Attr::str("inner"))
            .with_attr("label", Attr::str("old"));
        let mut doc = Operation::new("diagram.document");
        doc.attrs.insert("kind".into(), Attr::str("dot"));
        doc.regions.push(Region { ops: vec![inner] });
        let base = ModelModule::new(vec![doc.clone()]);
        let mut changed = base.clone();
        changed.ops[0].regions[0].ops[0]
            .attrs
            .insert("label".into(), Attr::str("new"));
        let mut stored = StorageModule::from_model(&base).unwrap();
        stored.append_model(&changed).unwrap();
        assert_eq!(stored.to_model().unwrap(), changed);
        assert_eq!(
            stored.dir.get(ChunkId(8)).unwrap().kind(),
            ChunkKind::ElementPatch
        );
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
