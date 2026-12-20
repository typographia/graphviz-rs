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
        for &value in &self.values {
            builder.begin_row()?;
            builder.set_f64("value", value)?;
            builder.end_row()?;
        }
        builder.finish()
    }

    pub fn decode(chunk: &ChunkRef<'_>) -> Result<DenseF64, ChunkError> {
        let mut values = Vec::with_capacity(chunk.records() as usize);
        for row in 0..chunk.records() {
            values.push(chunk.f64_at("value", row)?);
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
        for &value in &self.values {
            builder.begin_row()?;
            builder.set_u32("value", value)?;
            builder.end_row()?;
        }
        builder.finish()
    }

    pub fn decode(chunk: &ChunkRef<'_>) -> Result<DenseU32, ChunkError> {
        let mut values = Vec::with_capacity(chunk.records() as usize);
        for row in 0..chunk.records() {
            values.push(chunk.u32_at("value", row)?);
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
        for &value in &self.values {
            builder.begin_row()?;
            builder.set_i64("value", value)?;
            builder.end_row()?;
        }
        builder.finish()
    }

    pub fn decode(chunk: &ChunkRef<'_>) -> Result<DenseI64, ChunkError> {
        let mut values = Vec::with_capacity(chunk.records() as usize);
        for row in 0..chunk.records() {
            values.push(chunk.i64_at("value", row)?);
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
        for &value in &self.values {
            builder.begin_row()?;
            builder.set_u8("value", value)?;
            builder.end_row()?;
        }
        builder.finish()
    }

    pub fn decode(chunk: &ChunkRef<'_>) -> Result<DenseBytes, ChunkError> {
        let mut values = Vec::with_capacity(chunk.records() as usize);
        for row in 0..chunk.records() {
            values.push(chunk.u8_at("value", row)?);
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
}
