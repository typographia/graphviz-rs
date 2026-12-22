//! Dense typed array columns (T-021): `DenseF64`/`DenseU32`/`DenseI64`/`Bytes`.
//!
//! Each array is a chunk with one fixed-width column and one row per element,
//! so the payload is exactly `width * len` bytes and decoding is a per-element
//! safe little-endian read (no per-element dictionaries).

use crate::ir::{Chunk, ChunkBuilder, ChunkError, ChunkKind, ChunkRef, ColumnSpec, ColumnType};

const DENSE_F64: &[ColumnSpec] = &[ColumnSpec::new("value", ColumnType::F64)];
const DENSE_U32: &[ColumnSpec] = &[ColumnSpec::new("value", ColumnType::U32)];
const DENSE_I64: &[ColumnSpec] = &[ColumnSpec::new("value", ColumnType::I64)];
const DENSE_BYTES: &[ColumnSpec] = &[ColumnSpec::new("value", ColumnType::U8)];

fn single_column(chunk: &ChunkRef<'_>, expected: ColumnType) -> Result<(), ChunkError> {
    let mut columns = chunk.columns();
    let first = columns.next();
    if first != Some(("value", expected)) || columns.next().is_some() {
        return Err(ChunkError::ColumnTypeMismatch {
            column: "value".to_string(),
            expected,
        });
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub struct DenseF64 {
    values: Vec<f64>,
}

impl DenseF64 {
    pub fn new(values: Vec<f64>) -> DenseF64 {
        DenseF64 { values }
    }

    pub fn encode(&self) -> Result<Chunk, ChunkError> {
        let mut builder = ChunkBuilder::new(ChunkKind::Extension, DENSE_F64);
        builder.append_f64_column(&self.values)?;
        builder.finish()
    }

    pub fn decode(chunk: &ChunkRef<'_>) -> Result<DenseF64, ChunkError> {
        single_column(chunk, ColumnType::F64)?;
        let mut values = Vec::with_capacity(chunk.records() as usize);
        for bytes in chunk.payload().as_chunks::<8>().0 {
            values.push(f64::from_le_bytes(*bytes));
        }
        Ok(DenseF64 { values })
    }

    pub fn from_column(chunk: &ChunkRef<'_>, column: &str) -> Result<DenseF64, ChunkError> {
        let mut values = Vec::with_capacity(chunk.records() as usize);
        for row in 0..chunk.records() {
            values.push(chunk.f64_at(column, row)?);
        }
        Ok(DenseF64 { values })
    }

    pub fn as_slice(&self) -> &[f64] {
        &self.values
    }

    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }
}

#[derive(Clone, Debug)]
pub struct DenseU32 {
    values: Vec<u32>,
}

impl DenseU32 {
    pub fn new(values: Vec<u32>) -> DenseU32 {
        DenseU32 { values }
    }

    pub fn encode(&self) -> Result<Chunk, ChunkError> {
        let mut builder = ChunkBuilder::new(ChunkKind::Extension, DENSE_U32);
        builder.append_u32_column(&self.values)?;
        builder.finish()
    }

    pub fn decode(chunk: &ChunkRef<'_>) -> Result<DenseU32, ChunkError> {
        single_column(chunk, ColumnType::U32)?;
        let mut values = Vec::with_capacity(chunk.records() as usize);
        for bytes in chunk.payload().as_chunks::<4>().0 {
            values.push(u32::from_le_bytes(*bytes));
        }
        Ok(DenseU32 { values })
    }

    pub fn from_column(chunk: &ChunkRef<'_>, column: &str) -> Result<DenseU32, ChunkError> {
        let mut values = Vec::with_capacity(chunk.records() as usize);
        for row in 0..chunk.records() {
            values.push(chunk.u32_at(column, row)?);
        }
        Ok(DenseU32 { values })
    }

    pub fn as_slice(&self) -> &[u32] {
        &self.values
    }

    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }
}

#[derive(Clone, Debug)]
pub struct DenseI64 {
    values: Vec<i64>,
}

impl DenseI64 {
    pub fn new(values: Vec<i64>) -> DenseI64 {
        DenseI64 { values }
    }

    pub fn encode(&self) -> Result<Chunk, ChunkError> {
        let mut builder = ChunkBuilder::new(ChunkKind::Extension, DENSE_I64);
        builder.append_i64_column(&self.values)?;
        builder.finish()
    }

    pub fn decode(chunk: &ChunkRef<'_>) -> Result<DenseI64, ChunkError> {
        single_column(chunk, ColumnType::I64)?;
        let mut values = Vec::with_capacity(chunk.records() as usize);
        for bytes in chunk.payload().as_chunks::<8>().0 {
            values.push(i64::from_le_bytes(*bytes));
        }
        Ok(DenseI64 { values })
    }

    pub fn from_column(chunk: &ChunkRef<'_>, column: &str) -> Result<DenseI64, ChunkError> {
        let mut values = Vec::with_capacity(chunk.records() as usize);
        for row in 0..chunk.records() {
            values.push(chunk.i64_at(column, row)?);
        }
        Ok(DenseI64 { values })
    }

    pub fn as_slice(&self) -> &[i64] {
        &self.values
    }

    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }
}

#[derive(Clone, Debug)]
pub struct DenseBytes {
    values: Vec<u8>,
}

impl DenseBytes {
    pub fn new(values: Vec<u8>) -> DenseBytes {
        DenseBytes { values }
    }

    pub fn encode(&self) -> Result<Chunk, ChunkError> {
        let mut builder = ChunkBuilder::new(ChunkKind::Extension, DENSE_BYTES);
        builder.append_u8_column(&self.values)?;
        builder.finish()
    }

    pub fn decode(chunk: &ChunkRef<'_>) -> Result<DenseBytes, ChunkError> {
        single_column(chunk, ColumnType::U8)?;
        Ok(DenseBytes {
            values: chunk.payload().to_vec(),
        })
    }

    pub fn from_column(chunk: &ChunkRef<'_>, column: &str) -> Result<DenseBytes, ChunkError> {
        let mut values = Vec::with_capacity(chunk.records() as usize);
        for row in 0..chunk.records() {
            values.push(chunk.u8_at(column, row)?);
        }
        Ok(DenseBytes { values })
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.values
    }

    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dense_arrays_roundtrip_with_minimal_payload() {
        let f = DenseF64::new(vec![1.0, -2.5, 0.0]).encode().unwrap();
        assert_eq!(f.view().payload().len(), 3 * 8);
        assert_eq!(
            DenseF64::decode(&f.view()).unwrap().as_slice(),
            &[1.0, -2.5, 0.0]
        );

        let u = DenseU32::new(vec![1, u32::MAX]).encode().unwrap();
        assert_eq!(u.view().payload().len(), 2 * 4);
        assert_eq!(
            DenseU32::decode(&u.view()).unwrap().as_slice(),
            &[1, u32::MAX]
        );

        let i = DenseI64::new(vec![-1, 9]).encode().unwrap();
        assert_eq!(i.view().payload().len(), 2 * 8);
        assert_eq!(DenseI64::decode(&i.view()).unwrap().as_slice(), &[-1, 9]);

        let b = DenseBytes::new(vec![0, 159, 146, 255]).encode().unwrap();
        assert_eq!(b.view().payload().len(), 4);
        assert_eq!(
            DenseBytes::decode(&b.view()).unwrap().as_slice(),
            &[0, 159, 146, 255]
        );
    }

    #[test]
    fn dense_columns_extract_from_general_chunk_columns() {
        let spec = &[
            ColumnSpec::new("label", ColumnType::Symbol),
            ColumnSpec::new("x", ColumnType::F64),
            ColumnSpec::new("count", ColumnType::I64),
            ColumnSpec::new("index", ColumnType::U32),
            ColumnSpec::new("flag", ColumnType::U8),
        ];
        let mut builder = ChunkBuilder::new(ChunkKind::Element, spec);
        for row in 0..3u32 {
            builder.begin_row().unwrap();
            builder
                .set_symbol("label", crate::ir::SymbolId(row))
                .unwrap();
            builder.set_f64("x", row as f64 * 1.5).unwrap();
            builder.set_i64("count", -(row as i64)).unwrap();
            builder.set_u32("index", row + 10).unwrap();
            builder.set_u8("flag", row as u8).unwrap();
            builder.end_row().unwrap();
        }
        let chunk = builder.finish().unwrap();
        let view = chunk.view();
        assert_eq!(
            DenseF64::from_column(&view, "x").unwrap().as_slice(),
            &[0.0, 1.5, 3.0]
        );
        assert_eq!(
            DenseI64::from_column(&view, "count").unwrap().as_slice(),
            &[0, -1, -2]
        );
        assert_eq!(
            DenseU32::from_column(&view, "index").unwrap().as_slice(),
            &[10, 11, 12]
        );
        assert_eq!(
            DenseBytes::from_column(&view, "flag").unwrap().as_slice(),
            &[0, 1, 2]
        );
    }

    #[test]
    fn dense_decode_rejects_wrong_shape() {
        let spec = &[ColumnSpec::new("other", ColumnType::F64)];
        let mut builder = ChunkBuilder::new(ChunkKind::Extension, spec);
        builder.begin_row().unwrap();
        builder.set_f64("other", 1.0).unwrap();
        builder.end_row().unwrap();
        let chunk = builder.finish().unwrap();
        assert!(DenseF64::decode(&chunk.view()).is_err());
        assert!(DenseU32::decode(&chunk.view()).is_err());
    }
}
