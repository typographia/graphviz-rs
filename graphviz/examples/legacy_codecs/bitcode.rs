//! Independent copy of the pre-container bitstream encoder (T-016 baseline).
//! Kept only for measuring the legacy wire size in the ir-overhead gate.

use drawing_ir::model::{Attr, Module, Operation};

const MAGIC: [u8; 4] = [0x44, 0x52, 0xC0, 0xDE];
const FORMAT_VERSION: u32 = 2;
const ROOT_BLOCK: u32 = 8;
const REC_HEADER: u32 = 1;
const REC_OP_BEGIN: u32 = 2;
const REC_ATTR: u32 = 3;
const REC_REGION_BEGIN: u32 = 4;
const REC_REGION_END: u32 = 5;
const REC_OP_END: u32 = 6;

fn encode_string(out: &mut Vec<u32>, text: &str) {
    out.push(text.len() as u32);
    for byte in text.as_bytes() {
        out.push(u32::from(*byte));
    }
}

fn encode_attr(out: &mut Vec<u32>, attr: &Attr) {
    match attr {
        Attr::Unit => out.push(0),
        Attr::Bool(false) => out.push(1),
        Attr::Bool(true) => out.push(2),
        Attr::Int(value) => {
            out.push(3);
            let bits = *value as u64;
            out.push(bits as u32);
            out.push((bits >> 32) as u32);
        }
        Attr::Float(value) => {
            out.push(4);
            let bits = value.to_bits();
            out.push(bits as u32);
            out.push((bits >> 32) as u32);
        }
        Attr::Str(text) => {
            out.push(5);
            encode_string(out, text);
        }
        Attr::Bytes(bytes) => {
            out.push(9);
            out.push(bytes.len() as u32);
            for byte in bytes {
                out.push(u32::from(*byte));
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
            for (key, value) in map {
                encode_string(out, key);
                encode_attr(out, value);
            }
        }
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
        for index in 0..width {
            let bit = ((value >> index) & 1) as u8;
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
        while self.bit % 32 != 0 {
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
        self.write_bits(3, self.code_size);
        self.write_vbr(6, u64::from(code));
        self.write_vbr(6, operands.len() as u64);
        for &operand in operands {
            self.write_vbr(6, u64::from(operand));
        }
    }

    fn enter_block(&mut self, block_id: u32) {
        self.write_bits(1, self.code_size);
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
        self.write_bits(0, self.code_size);
        self.align32();
        self.code_size = self.code_sizes.pop().unwrap_or(2);
        let pos = self.block_lengths.pop().expect("balanced block");
        let words = ((self.bytes.len() - pos - 4) / 4) as u32;
        self.bytes[pos..pos + 4].copy_from_slice(&words.to_le_bytes());
    }
}

pub fn encoded_len(module: &Module) -> usize {
    let mut writer = BitWriter::new();
    for byte in MAGIC {
        writer.write_bits(u64::from(byte), 8);
    }
    writer.enter_block(ROOT_BLOCK);
    writer.write_record(
        REC_HEADER,
        &[
            FORMAT_VERSION,
            drawing_ir::schema_gen::SCHEMA_VERSION,
            drawing_ir::schema_gen::SOURCE_HASH,
        ],
    );
    for op in &module.ops {
        encode_op(&mut writer, op);
    }
    writer.end_block();
    writer.bytes.len()
}

fn encode_op(writer: &mut BitWriter, op: &Operation) {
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
    writer.write_record(REC_OP_BEGIN, &head);
    for (key, value) in &op.attrs {
        let mut ops = Vec::new();
        encode_string(&mut ops, key);
        encode_attr(&mut ops, value);
        writer.write_record(REC_ATTR, &ops);
    }
    for region in &op.regions {
        writer.write_record(REC_REGION_BEGIN, &[]);
        for nested in &region.ops {
            encode_op(writer, nested);
        }
        writer.write_record(REC_REGION_END, &[]);
    }
    writer.write_record(REC_OP_END, &[]);
}
