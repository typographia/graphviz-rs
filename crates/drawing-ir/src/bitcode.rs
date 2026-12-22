//! LLVM-bitstream-style serialization for Drawing IR.
//!
//! Container format: 4-byte magic, bit-packed root block (LLVM-style
//! ENTER_SUBBLOCK / END_BLOCK / UNABBREV_RECORD with VBR6 operands and 32-bit
//! block alignment), followed by deterministic record streams for Header,
//! Operations, Attributes and Regions.  It is not LLVM IR and does not depend
//! on LLVM libraries; syntax/semantics are owned by drawing-ir.
//!
//! Unknown format versions, magic mismatches, unknown record codes and
//! malformed trees are fail-closed errors.  v1 uses unabbreviated records;
//! abbreviation tables are an additive format extension.

use crate::model::{Attr, Module, Operation, Region, Span, Type};
use crate::schema_gen::{SCHEMA_VERSION, SOURCE_HASH};
use std::collections::BTreeMap;

pub const MAGIC: [u8; 4] = [0x44, 0x52, 0xC0, 0xDE]; // "DR" + 0xC0DE (LLVM-bitstream style)
/// v2 adds the `bytes` attr tag (tag 9).  v1 streams remain readable.
pub const FORMAT_VERSION: u32 = 2;
const MIN_READ_FORMAT_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VersionPolicy {
    pub current: u32,
    pub min_read: u32,
}
impl VersionPolicy {
    pub const fn new(current: u32, min_read: u32) -> Self {
        Self { current, min_read }
    }
    pub fn can_read(self, version: u32) -> bool {
        version >= self.min_read && version <= self.current
    }
}
pub const VERSION_POLICY: VersionPolicy =
    VersionPolicy::new(FORMAT_VERSION, MIN_READ_FORMAT_VERSION);

const ROOT_BLOCK: u32 = 8;
const REC_HEADER: u32 = 1;
const REC_OP_BEGIN: u32 = 2;
const REC_ATTR: u32 = 3;
const REC_REGION_BEGIN: u32 = 4;
const REC_REGION_END: u32 = 5;
const REC_OP_END: u32 = 6;

fn encode_string(out: &mut Vec<u32>, s: &str) {
    out.push(s.len() as u32);
    for b in s.as_bytes() {
        out.push(u32::from(*b));
    }
}

struct Cursor<'a> {
    data: &'a [u32],
    pos: usize,
}
impl<'a> Cursor<'a> {
    fn new(data: &'a [u32]) -> Self {
        Self { data, pos: 0 }
    }
    fn next(&mut self) -> Result<u32, String> {
        let v = self
            .data
            .get(self.pos)
            .copied()
            .ok_or_else(|| "bitcode: truncated record".to_string())?;
        self.pos += 1;
        Ok(v)
    }
    fn string(&mut self) -> Result<String, String> {
        let len = self.next()? as usize;
        if self.pos + len > self.data.len() {
            return Err("bitcode: truncated string".to_string());
        }
        let mut bytes = Vec::with_capacity(len);
        for _ in 0..len {
            let v = self.next()?;
            if v > 255 {
                return Err("bitcode: string byte out of range".to_string());
            }
            bytes.push(v as u8);
        }
        String::from_utf8(bytes).map_err(|e| format!("bitcode: invalid UTF-8 string: {e}"))
    }
    fn bytes(&mut self) -> Result<Vec<u8>, String> {
        let len = self.next()? as usize;
        let mut out = Vec::with_capacity(len);
        for _ in 0..len {
            let v = self.next()?;
            if v > 255 {
                return Err("bitcode: byte out of range".to_string());
            }
            out.push(v as u8);
        }
        Ok(out)
    }
    fn finish(&self) -> Result<(), String> {
        if self.pos == self.data.len() {
            Ok(())
        } else {
            Err("bitcode: trailing operands".to_string())
        }
    }
}

fn encode_attr(out: &mut Vec<u32>, attr: &Attr) {
    match attr {
        Attr::Unit => out.push(0),
        Attr::Bool(false) => out.push(1),
        Attr::Bool(true) => out.push(2),
        Attr::Int(v) => {
            out.push(3);
            let bits = *v as u64;
            out.push(bits as u32);
            out.push((bits >> 32) as u32);
        }
        Attr::Float(v) => {
            out.push(4);
            let bits = v.to_bits();
            out.push(bits as u32);
            out.push((bits >> 32) as u32);
        }
        Attr::Str(s) => {
            out.push(5);
            encode_string(out, s);
        }
        Attr::Bytes(b) => {
            out.push(9);
            out.push(b.len() as u32);
            for &byte in b {
                out.push(u32::from(byte));
            }
        }
        Attr::Type(ty) => {
            out.push(6);
            encode_string(out, ty.name());
        }
        Attr::Array(items) => {
            out.push(7);
            out.push(items.len() as u32);
            for item in items {
                encode_attr(out, item);
            }
        }
        Attr::Dict(map) => {
            out.push(8);
            out.push(map.len() as u32);
            for (k, v) in map {
                encode_string(out, k);
                encode_attr(out, v);
            }
        }
    }
}

fn decode_attr(cur: &mut Cursor<'_>) -> Result<Attr, String> {
    match cur.next()? {
        0 => Ok(Attr::Unit),
        1 => Ok(Attr::Bool(false)),
        2 => Ok(Attr::Bool(true)),
        3 => {
            let lo = cur.next()? as u64;
            let hi = cur.next()? as u64;
            Ok(Attr::Int((lo | (hi << 32)) as i64))
        }
        4 => {
            let lo = cur.next()? as u64;
            let hi = cur.next()? as u64;
            Ok(Attr::Float(f64::from_bits(lo | (hi << 32))))
        }
        5 => Ok(Attr::Str(cur.string()?)),
        6 => Ok(Attr::Type(Type::new(cur.string()?))),
        9 => Ok(Attr::Bytes(cur.bytes()?)),
        7 => {
            let n = cur.next()? as usize;
            let mut items = Vec::with_capacity(n);
            for _ in 0..n {
                items.push(decode_attr(cur)?);
            }
            Ok(Attr::Array(items))
        }
        8 => {
            let n = cur.next()? as usize;
            let mut map = BTreeMap::new();
            for _ in 0..n {
                let k = cur.string()?;
                let v = decode_attr(cur)?;
                map.insert(k, v);
            }
            Ok(Attr::Dict(map))
        }
        other => Err(format!("bitcode: unknown attr tag {other}")),
    }
}

struct BitWriter {
    bytes: Vec<u8>,
    bit: usize,
    code_size: u32,
    code_sizes: Vec<u32>,
    block_lengths: Vec<usize>,
}
impl BitWriter {
    fn new() -> Self {
        Self {
            bytes: Vec::new(),
            bit: 0,
            code_size: 2,
            code_sizes: Vec::new(),
            block_lengths: Vec::new(),
        }
    }
    fn write_bits(&mut self, value: u64, width: u32) {
        for i in 0..width {
            let bit = ((value >> i) & 1) as u8;
            let byte = self.bit / 8;
            if byte == self.bytes.len() {
                self.bytes.push(0);
            }
            if bit != 0 {
                self.bytes[byte] |= 1 << (self.bit % 8);
            }
            self.bit += 1;
        }
    }
    fn align32(&mut self) {
        while !self.bit.is_multiple_of(32) {
            self.write_bits(0, 1);
        }
    }
    fn write_vbr(&mut self, width: u32, mut value: u64) {
        let payload = width - 1;
        let mask = (1u64 << payload) - 1;
        loop {
            let chunk = value & mask;
            value >>= payload;
            let cont = value != 0;
            let encoded = if cont { chunk | (1 << payload) } else { chunk };
            self.write_bits(encoded, width);
            if !cont {
                break;
            }
        }
    }
    fn write_record(&mut self, code: u32, operands: &[u32]) {
        self.write_bits(3, self.code_size); // UNABBREV_RECORD
        self.write_vbr(6, u64::from(code));
        self.write_vbr(6, operands.len() as u64);
        for &op in operands {
            self.write_vbr(6, u64::from(op));
        }
    }
    fn enter_block(&mut self, block_id: u32) {
        self.write_bits(1, self.code_size); // ENTER_SUBBLOCK
        self.write_vbr(8, u64::from(block_id));
        self.write_vbr(4, 4);
        self.code_sizes.push(self.code_size);
        self.code_size = 4;
        self.align32();
        let pos = self.bytes.len();
        self.bit += 32;
        self.bytes.resize(self.bit.div_ceil(8), 0);
        self.block_lengths.push(pos);
    }
    fn end_block(&mut self) {
        self.write_bits(0, self.code_size); // END_BLOCK
        self.align32();
        self.code_size = self.code_sizes.pop().unwrap_or(2);
        let pos = self.block_lengths.pop().expect("balanced block");
        let words = ((self.bytes.len() - pos - 4) / 4) as u32;
        self.bytes[pos..pos + 4].copy_from_slice(&words.to_le_bytes());
    }
}

struct BitReader<'a> {
    bytes: &'a [u8],
    bit: usize,
    code_size: u32,
    code_sizes: Vec<u32>,
}
impl<'a> BitReader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            bit: 0,
            code_size: 2,
            code_sizes: Vec::new(),
        }
    }
    fn read_bits(&mut self, width: u32) -> Result<u64, String> {
        let mut value = 0u64;
        for i in 0..width {
            let byte = self.bytes.get(self.bit / 8).copied().unwrap_or(0);
            let bit = (byte >> (self.bit % 8)) & 1;
            value |= u64::from(bit) << i;
            self.bit += 1;
        }
        Ok(value)
    }
    fn align32(&mut self) {
        while !self.bit.is_multiple_of(32) {
            self.bit += 1;
        }
    }
    fn read_vbr(&mut self, width: u32) -> Result<u64, String> {
        let payload = width - 1;
        let mut value = 0u64;
        let mut shift = 0u32;
        loop {
            let chunk = self.read_bits(width)?;
            value |= (chunk & ((1u64 << payload) - 1)) << shift;
            if chunk & (1u64 << payload) == 0 {
                return Ok(value);
            }
            shift += payload;
            if shift > 63 {
                return Err("bitcode: VBR overflow".to_string());
            }
        }
    }
    fn enter_block(&mut self, expected: u32) -> Result<(), String> {
        let tag = self.read_bits(self.code_size)?;
        if tag != 1 {
            return Err(format!("bitcode: expected ENTER_SUBBLOCK, got tag {tag}"));
        }
        let id = self.read_vbr(8)? as u32;
        if id != expected {
            return Err(format!("bitcode: unexpected root block id {id}"));
        }
        let new_size = self.read_vbr(4)? as u32;
        self.code_sizes.push(self.code_size);
        self.code_size = new_size;
        self.align32();
        let words = self.read_bits(32)? as usize;
        let _ = words;
        Ok(())
    }
    fn read_record(&mut self) -> Result<Option<(u32, Vec<u32>)>, String> {
        let tag = self.read_bits(self.code_size)?;
        match tag {
            0 => Ok(None),
            3 => {
                let code = self.read_vbr(6)? as u32;
                let count = self.read_vbr(6)? as usize;
                if count > 1_000_000 {
                    return Err("bitcode: record operand count too large".to_string());
                }
                let mut ops = Vec::with_capacity(count);
                for _ in 0..count {
                    ops.push(self.read_vbr(6)? as u32);
                }
                Ok(Some((code, ops)))
            }
            1 => Err("bitcode: nested block not supported".to_string()),
            2 => Err("bitcode: abbreviation definition not supported in v1".to_string()),
            other => Err(format!("bitcode: unknown record tag {other}")),
        }
    }
    fn finish_block(&mut self) {
        self.align32();
        self.code_size = self.code_sizes.pop().unwrap_or(2);
    }
}

pub fn encode(module: &Module) -> Result<Vec<u8>, String> {
    if let Err(errs) = crate::verify::verify_at_boundary(module) {
        return Err(format!(
            "refusing to encode invalid Drawing IR: {}",
            errs.iter()
                .map(|e| e.to_string())
                .collect::<Vec<_>>()
                .join("; ")
        ));
    }
    let mut w = BitWriter::new();
    for b in MAGIC {
        w.write_bits(u64::from(b), 8);
    }
    w.enter_block(ROOT_BLOCK);
    w.write_record(REC_HEADER, &[FORMAT_VERSION, SCHEMA_VERSION, SOURCE_HASH]);
    for op in &module.ops {
        encode_op(&mut w, op)?;
    }
    w.end_block();
    Ok(w.bytes)
}

fn encode_op(w: &mut BitWriter, op: &Operation) -> Result<(), String> {
    let mut head = Vec::new();
    encode_string(&mut head, &op.name);
    head.push(op.operands.len() as u32);
    head.extend(op.operands.iter().copied());
    head.push(op.operand_types.len() as u32);
    for ty in &op.operand_types {
        encode_string(&mut head, ty.name());
    }
    head.push(op.results.len() as u32);
    for (id, ty) in &op.results {
        head.push(*id);
        encode_string(&mut head, ty.name());
    }
    head.push(op.attrs.len() as u32);
    head.push(op.regions.len() as u32);
    head.push(op.successors.len() as u32);
    head.extend(op.successors.iter().copied());
    match &op.span {
        None => head.push(0),
        Some(span) => {
            head.push(1);
            head.push(span.line);
            head.push(span.column);
            encode_string(&mut head, span.file.as_deref().unwrap_or(""));
        }
    }
    w.write_record(REC_OP_BEGIN, &head);
    for (key, value) in &op.attrs {
        let mut ops = Vec::new();
        encode_string(&mut ops, key);
        encode_attr(&mut ops, value);
        w.write_record(REC_ATTR, &ops);
    }
    for region in &op.regions {
        w.write_record(REC_REGION_BEGIN, &[]);
        for nested in &region.ops {
            encode_op(w, nested)?;
        }
        w.write_record(REC_REGION_END, &[]);
    }
    w.write_record(REC_OP_END, &[]);
    Ok(())
}

pub fn decode(bytes: &[u8]) -> Result<Module, String> {
    if bytes.len() < MAGIC.len() || bytes[..MAGIC.len()] != MAGIC {
        return Err("bitcode: bad magic".to_string());
    }
    let mut reader = BitReader::new(&bytes[MAGIC.len()..]);
    reader.enter_block(ROOT_BLOCK)?;
    let mut records: Vec<(u32, Vec<u32>)> = Vec::new();
    while let Some(rec) = reader.read_record()? {
        records.push(rec);
    }
    reader.finish_block();
    let mut idx = 0usize;
    let Some((code, ops)) = records.get(idx) else {
        return Err("bitcode: missing header".to_string());
    };
    if *code != REC_HEADER {
        return Err(format!("bitcode: first record is not HEADER ({code})"));
    }
    idx += 1;
    let mut cur = Cursor::new(ops);
    let version = cur.next()?;
    if !VERSION_POLICY.can_read(version) {
        return Err(format!("bitcode: unsupported format version {version}"));
    }
    let _schema = cur.next()?;
    let _source_hash = cur.next()?;
    cur.finish()?;
    let mut module_ops = Vec::new();
    while idx < records.len() {
        module_ops.push(decode_op(&records, &mut idx)?);
    }
    Ok(Module { ops: module_ops })
}

fn decode_op(records: &[(u32, Vec<u32>)], idx: &mut usize) -> Result<Operation, String> {
    let Some((code, ops)) = records.get(*idx) else {
        return Err("bitcode: expected op begin".to_string());
    };
    if *code != REC_OP_BEGIN {
        return Err(format!("bitcode: expected OP_BEGIN, got record {code}"));
    }
    *idx += 1;
    let mut cur = Cursor::new(ops);
    let name = cur.string()?;
    let n_operands = cur.next()? as usize;
    let mut operands = Vec::with_capacity(n_operands);
    for _ in 0..n_operands {
        operands.push(cur.next()?);
    }
    let n_op_types = cur.next()? as usize;
    let mut operand_types = Vec::with_capacity(n_op_types);
    for _ in 0..n_op_types {
        operand_types.push(Type::new(cur.string()?));
    }
    let n_results = cur.next()? as usize;
    let mut results = Vec::with_capacity(n_results);
    for _ in 0..n_results {
        let id = cur.next()?;
        let ty = Type::new(cur.string()?);
        results.push((id, ty));
    }
    let n_attrs = cur.next()? as usize;
    let n_regions = cur.next()? as usize;
    let n_succ = cur.next()? as usize;
    let mut successors = Vec::with_capacity(n_succ);
    for _ in 0..n_succ {
        successors.push(cur.next()?);
    }
    let has_span = cur.next()? != 0;
    let span = if has_span {
        let line = cur.next()?;
        let column = cur.next()?;
        let file = cur.string()?;
        Some(Span {
            file: if file.is_empty() { None } else { Some(file) },
            line,
            column,
        })
    } else {
        None
    };
    cur.finish()?;
    let mut attrs = BTreeMap::new();
    for _ in 0..n_attrs {
        let Some((code, ops)) = records.get(*idx) else {
            return Err("bitcode: truncated attr record".to_string());
        };
        if *code != REC_ATTR {
            return Err(format!("bitcode: expected ATTR, got {code}"));
        }
        *idx += 1;
        let mut cur = Cursor::new(ops);
        let key = cur.string()?;
        let value = decode_attr(&mut cur)?;
        cur.finish()?;
        attrs.insert(key, value);
    }
    let mut regions = Vec::with_capacity(n_regions);
    for _ in 0..n_regions {
        let Some((code, _)) = records.get(*idx) else {
            return Err("bitcode: truncated region".to_string());
        };
        if *code != REC_REGION_BEGIN {
            return Err(format!("bitcode: expected REGION_BEGIN, got {code}"));
        }
        *idx += 1;
        let mut ops = Vec::new();
        loop {
            let Some((code, _)) = records.get(*idx) else {
                return Err("bitcode: unterminated region".to_string());
            };
            if *code == REC_REGION_END {
                *idx += 1;
                break;
            }
            ops.push(decode_op(records, idx)?);
        }
        regions.push(Region { ops });
    }
    let Some((code, _)) = records.get(*idx) else {
        return Err("bitcode: missing OP_END".to_string());
    };
    if *code != REC_OP_END {
        return Err(format!("bitcode: expected OP_END, got {code}"));
    }
    *idx += 1;
    Ok(Operation {
        name,
        operands,
        operand_types,
        results,
        attrs,
        regions,
        successors,
        span,
    })
}
