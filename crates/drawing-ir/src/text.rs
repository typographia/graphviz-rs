//! MLIR-generic-style canonical text format for Drawing IR.
//!
//! Canonical form is deterministic: sorted attribute/dict keys, stable float
//! spelling, explicit types, optional module wrapper.  This is a
//! Drawing-IR-specific generic form in the spirit of MLIR generic syntax; it
//! is not a claim of full MLIR compatibility.

use crate::model::{Attr, Module, Operation, Region, Span, Type};
use std::collections::BTreeMap;

pub const HEADER_PREFIX: &str = "// drawing-ir ";

pub fn print_generic(module: &Module) -> String {
    let mut out = String::from("// drawing-ir 0.1\nmodule {\n");
    for op in &module.ops {
        print_op(&mut out, op, 1);
    }
    out.push_str("}\n");
    out
}

/// Parse canonical text and validate every op/attribute against the generated
/// storage schema (T-023).  Unknown ops or attributes fail closed; the
/// permissive [`parse_generic`] is kept for custom/extension producers.
pub fn parse_generic_checked(input: &str) -> Result<Module, String> {
    let module = parse_generic(input)?;
    validate_generic_module(&module)?;
    Ok(module)
}

/// Validate an already parsed module against the generated op storage schema.
pub fn validate_generic_module(module: &Module) -> Result<(), String> {
    fn check_primitive(
        key: &str,
        value: &Attr,
        storage: crate::schema_gen::StorageKind,
    ) -> Result<(), String> {
        use crate::schema_gen::StorageKind;
        let ok = match storage {
            StorageKind::I64 => matches!(value, Attr::Int(_)),
            StorageKind::F64 => matches!(value, Attr::Float(_)),
            StorageKind::Bool => matches!(value, Attr::Bool(_)),
            StorageKind::Str => matches!(value, Attr::Str(_)),
            StorageKind::Bytes => matches!(value, Attr::Bytes(_)),
            StorageKind::Unit => matches!(value, Attr::Unit),
            StorageKind::Type => matches!(value, Attr::Type(_)),
            _ => return Ok(()),
        };
        if ok {
            Ok(())
        } else {
            Err(format!(
                "attribute '{key}' has the wrong primitive kind for the generated storage column"
            ))
        }
    }
    fn walk(ops: &[Operation]) -> Result<(), String> {
        for op in ops {
            let columns = crate::schema_gen::op_storage(&op.name)
                .ok_or_else(|| format!("unknown op '{}' (not in generated schema)", op.name))?;
            for column in columns {
                if !column.optional && !op.attrs.contains_key(column.name) {
                    return Err(format!(
                        "op '{}' is missing required attribute '{}'",
                        op.name, column.name
                    ));
                }
            }
            for (key, value) in &op.attrs {
                if key.starts_with("discardable.") {
                    continue;
                }
                let index = columns
                    .binary_search_by(|column| column.name.cmp(key.as_str()))
                    .map_err(|_| {
                        format!(
                            "op '{}' has attribute '{}' with no generated storage column",
                            op.name, key
                        )
                    })?;
                check_primitive(key, value, columns[index].storage)?;
            }
            for region in &op.regions {
                walk(&region.ops)?;
            }
        }
        Ok(())
    }
    walk(&module.ops)
}

pub fn parse_generic(input: &str) -> Result<Module, String> {
    let mut p = Parser::new(input);
    p.parse_module()
}

/// Structural content hash of a module (T-012).
///
/// This hashes the same semantic fields that canonical text prints — op name,
/// operands and their types, result ids/types, attributes and nested regions
/// — directly over the in-memory structure, without formatting the module.
/// Attribute maps are `BTreeMap`s, so iteration order is already canonical.
pub fn semantic_hash(module: &Module) -> u64 {
    let mut hasher = StructuralHasher::new();
    hasher.write_bytes(b"module");
    hasher.write_u64(module.ops.len() as u64);
    for op in &module.ops {
        hasher.hash_op(op);
    }
    hasher.finish()
}

struct StructuralHasher {
    state: u64,
}

impl StructuralHasher {
    fn new() -> StructuralHasher {
        StructuralHasher {
            state: 0xcbf29ce484222325,
        }
    }

    fn write_bytes(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.state ^= u64::from(b);
            self.state = self.state.wrapping_mul(0x100000001b3);
        }
    }

    fn write_u64(&mut self, value: u64) {
        self.write_bytes(&value.to_le_bytes());
    }

    fn write_len(&mut self, len: usize) {
        self.write_u64(len as u64);
    }

    fn finish(self) -> u64 {
        self.state
    }

    fn hash_op(&mut self, op: &Operation) {
        self.write_bytes(b"op");
        self.write_len(op.name.len());
        self.write_bytes(op.name.as_bytes());
        self.write_len(op.operands.len());
        for &operand in &op.operands {
            self.write_u64(u64::from(operand));
        }
        self.write_len(op.operand_types.len());
        for ty in &op.operand_types {
            self.hash_type(ty);
        }
        self.write_len(op.results.len());
        for (id, ty) in &op.results {
            self.write_u64(u64::from(*id));
            self.hash_type(ty);
        }
        self.write_len(op.attrs.len());
        for (key, value) in &op.attrs {
            self.write_len(key.len());
            self.write_bytes(key.as_bytes());
            self.hash_attr(value);
        }
        self.write_len(op.regions.len());
        for region in &op.regions {
            self.write_len(region.ops.len());
            for nested in &region.ops {
                self.hash_op(nested);
            }
        }
    }

    fn hash_type(&mut self, ty: &Type) {
        self.write_bytes(b"type");
        self.write_len(ty.name().len());
        self.write_bytes(ty.name().as_bytes());
    }

    fn hash_attr(&mut self, attr: &Attr) {
        match attr {
            Attr::Unit => self.write_bytes(b"unit"),
            Attr::Bool(value) => {
                self.write_bytes(b"bool");
                self.write_u64(u64::from(*value));
            }
            Attr::Int(value) => {
                self.write_bytes(b"int");
                self.write_u64(*value as u64);
            }
            Attr::Float(value) => {
                self.write_bytes(b"float");
                self.write_u64(value.to_bits());
            }
            Attr::Str(value) => {
                self.write_bytes(b"str");
                self.write_len(value.len());
                self.write_bytes(value.as_bytes());
            }
            Attr::Bytes(value) => {
                self.write_bytes(b"bytes");
                self.write_len(value.len());
                self.write_bytes(value);
            }
            Attr::Type(ty) => {
                self.write_bytes(b"typeattr");
                self.hash_type(ty);
            }
            Attr::Array(items) => {
                self.write_bytes(b"array");
                self.write_len(items.len());
                for item in items {
                    self.hash_attr(item);
                }
            }
            Attr::Dict(map) => {
                self.write_bytes(b"dict");
                self.write_len(map.len());
                for (key, value) in map {
                    self.write_len(key.len());
                    self.write_bytes(key.as_bytes());
                    self.hash_attr(value);
                }
            }
        }
    }
}

fn print_op(out: &mut String, op: &Operation, indent: usize) {
    let pad = "  ".repeat(indent);
    out.push_str(&pad);
    if !op.results.is_empty() {
        let ids: Vec<String> = op.results.iter().map(|(id, _)| format!("%{id}")).collect();
        out.push_str(&ids.join(", "));
        out.push_str(" = ");
    }
    out.push('"');
    // Canonical spelling comes from the generated op-name table; unknown
    // names (custom/extension producers) are preserved verbatim (T-023).
    let canonical = crate::schema_gen::op_kind(&op.name)
        .map(|kind| kind.name())
        .unwrap_or(op.name.as_str());
    out.push_str(&escape_string(canonical));
    out.push('"');
    out.push('(');
    for (i, &id) in op.operands.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push('%');
        out.push_str(&id.to_string());
    }
    out.push(')');
    for region in &op.regions {
        out.push_str(" ({");
        if region.ops.is_empty() {
            out.push('}');
        } else {
            out.push('\n');
            for nested in &region.ops {
                print_op(out, nested, indent + 1);
            }
            out.push_str(&pad);
            out.push_str("  }");
        }
        out.push(')');
    }
    if !op.attrs.is_empty() {
        out.push_str(" {");
        for (i, (key, value)) in op.attrs.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            out.push_str(&print_key(key));
            out.push_str(" = ");
            out.push_str(&print_attr(value));
        }
        out.push('}');
    }
    out.push_str(" : (");
    for (i, ty) in op.operand_types.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str(&print_type(ty));
    }
    out.push_str(") -> ");
    match op.results.len() {
        0 => out.push_str("()"),
        1 => out.push_str(&print_type(&op.results[0].1)),
        _ => {
            out.push('(');
            for (i, (_, ty)) in op.results.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push_str(&print_type(ty));
            }
            out.push(')');
        }
    }
    out.push('\n');
}

/// Canonical spelling of one attribute value (debug/exchange storage).
pub fn print_attr_canonical(attr: &Attr) -> String {
    print_attr(attr)
}

/// Parse one canonical attribute value produced by
/// [`print_attr_canonical`].  Fails closed on trailing input.
pub fn parse_attr_canonical(input: &str) -> Result<Attr, String> {
    let mut parser = Parser::new(input);
    let attr = parser.parse_attr()?;
    parser.skip_ws();
    if parser.peek().is_some() {
        return Err(parser.err("trailing input after attribute value"));
    }
    Ok(attr)
}

fn print_key(key: &str) -> String {
    if key
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '-')
        && !key.is_empty()
        && !key.as_bytes()[0].is_ascii_digit()
    {
        key.to_string()
    } else {
        format!("\"{}\"", escape_string(key))
    }
}

fn print_type(ty: &Type) -> String {
    format!("!{}", ty.name())
}

fn print_attr(attr: &Attr) -> String {
    match attr {
        Attr::Unit => "unit".to_string(),
        Attr::Bool(v) => v.to_string(),
        Attr::Int(v) => format!("{v} : i64"),
        Attr::Float(v) => format!("{:?} : f64", v),
        Attr::Str(s) => format!("\"{}\"", escape_string(s)),
        Attr::Bytes(b) => print_bytes(b),
        Attr::Type(ty) => print_type(ty),
        Attr::Array(items) => {
            let inner: Vec<String> = items.iter().map(print_attr).collect();
            format!("[{}]", inner.join(", "))
        }
        Attr::Dict(map) => {
            let inner: Vec<String> = map
                .iter()
                .map(|(k, v)| format!("{} = {}", print_key(k), print_attr(v)))
                .collect();
            format!("{{{}}}", inner.join(", "))
        }
    }
}

/// Canonical bytes literal: lowercase hex between `bytes"…"`; empty bytes
/// print as `bytes""`.
fn print_bytes(bytes: &[u8]) -> String {
    let mut out = String::from("bytes\"");
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out.push('"');
    out
}

fn escape_string(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{{{:x}}}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

struct Parser<'a> {
    src: &'a [u8],
    pos: usize,
    line: u32,
    col: u32,
}

impl<'a> Parser<'a> {
    fn new(src: &'a str) -> Parser<'a> {
        Parser {
            src: src.as_bytes(),
            pos: 0,
            line: 1,
            col: 1,
        }
    }

    fn err(&self, msg: impl Into<String>) -> String {
        format!("line {} col {}: {}", self.line, self.col, msg.into())
    }

    fn skip_ws(&mut self) {
        loop {
            while self.pos < self.src.len() && self.src[self.pos].is_ascii_whitespace() {
                self.bump();
            }
            if self.at_literal("//") {
                while self.pos < self.src.len() && self.src[self.pos] != b'\n' {
                    self.bump();
                }
                continue;
            }
            break;
        }
    }

    fn bump(&mut self) {
        if self.pos < self.src.len() {
            if self.src[self.pos] == b'\n' {
                self.line += 1;
                self.col = 1;
            } else {
                self.col += 1;
            }
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.src.get(self.pos).copied()
    }

    fn at_literal(&self, lit: &str) -> bool {
        self.src[self.pos..].starts_with(lit.as_bytes())
    }

    fn consume_literal(&mut self, lit: &str) -> bool {
        if self.at_literal(lit) {
            for _ in lit.bytes() {
                self.bump();
            }
            true
        } else {
            false
        }
    }

    fn keyword(&mut self, word: &str) -> bool {
        if !self.at_literal(word) {
            return false;
        }
        let after = self.src.get(self.pos + word.len()).copied();
        if after.is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.') {
            return false;
        }
        for _ in word.bytes() {
            self.bump();
        }
        true
    }

    fn expect_char(&mut self, ch: u8) -> Result<(), String> {
        self.skip_ws();
        if self.peek() == Some(ch) {
            self.bump();
            Ok(())
        } else {
            Err(self.err(format!("expected '{}'", ch as char)))
        }
    }

    fn parse_ident(&mut self) -> Result<String, String> {
        self.skip_ws();
        let start = self.pos;
        while let Some(b) = self.peek() {
            if b.is_ascii_alphanumeric() || b == b'_' || b == b'.' || b == b'-' {
                self.bump();
            } else {
                break;
            }
        }
        if self.pos == start {
            return Err(self.err("expected identifier"));
        }
        Ok(String::from_utf8_lossy(&self.src[start..self.pos]).into_owned())
    }

    fn parse_module(&mut self) -> Result<Module, String> {
        self.skip_ws();
        if self.keyword("module") {
            self.expect_char(b'{')?;
            let mut ops = Vec::new();
            loop {
                self.skip_ws();
                match self.peek() {
                    None => return Err(self.err("unterminated module")),
                    Some(b'}') => {
                        self.bump();
                        break;
                    }
                    Some(_) => ops.push(self.parse_op()?),
                }
            }
            self.skip_ws();
            if self.pos != self.src.len() {
                return Err(self.err("trailing tokens after module"));
            }
            Ok(Module { ops })
        } else {
            let mut ops = Vec::new();
            loop {
                self.skip_ws();
                if self.peek().is_none() {
                    break;
                }
                ops.push(self.parse_op()?);
            }
            Ok(Module { ops })
        }
    }

    fn parse_op(&mut self) -> Result<Operation, String> {
        self.skip_ws();
        let line = self.line;
        let column = self.col;
        let mut result_ids: Vec<u32> = Vec::new();
        if self.peek() == Some(b'%') {
            loop {
                result_ids.push(self.parse_value_id()?);
                self.skip_ws();
                if self.peek() == Some(b',') {
                    self.bump();
                    self.skip_ws();
                } else {
                    break;
                }
            }
            self.expect_char(b'=')?;
        }
        self.skip_ws();
        let name = self.parse_string()?;
        self.expect_char(b'(')?;
        let mut operands = Vec::new();
        loop {
            self.skip_ws();
            if self.peek() == Some(b')') {
                self.bump();
                break;
            }
            operands.push(self.parse_value_id()?);
            self.skip_ws();
            if self.peek() == Some(b',') {
                self.bump();
            } else if self.peek() == Some(b')') {
                self.bump();
                break;
            } else {
                return Err(self.err("expected ',' or ')' in operand list"));
            }
        }
        let mut regions = Vec::new();
        loop {
            self.skip_ws();
            if self.peek() == Some(b'(') {
                self.bump();
                self.expect_char(b'{')?;
                let mut ops = Vec::new();
                loop {
                    self.skip_ws();
                    match self.peek() {
                        None => return Err(self.err("unterminated region")),
                        Some(b'}') => {
                            self.bump();
                            break;
                        }
                        Some(_) => ops.push(self.parse_op()?),
                    }
                }
                self.expect_char(b')')?;
                regions.push(Region { ops });
            } else {
                break;
            }
        }
        self.skip_ws();
        let mut attrs = BTreeMap::new();
        if self.peek() == Some(b'{') {
            self.bump();
            loop {
                self.skip_ws();
                if self.peek() == Some(b'}') {
                    self.bump();
                    break;
                }
                let key = if self.peek() == Some(b'"') {
                    self.parse_string()?
                } else {
                    self.parse_ident()?
                };
                self.expect_char(b'=')?;
                let value = self.parse_attr()?;
                attrs.insert(key, value);
                self.skip_ws();
                if self.peek() == Some(b',') {
                    self.bump();
                } else if self.peek() == Some(b'}') {
                    self.bump();
                    break;
                } else {
                    return Err(self.err("expected ',' or '}' in attr dict"));
                }
            }
        }
        self.expect_char(b':')?;
        self.expect_char(b'(')?;
        let operand_types = self.parse_type_list(b')')?;
        self.expect_char(b')')?;
        self.skip_ws();
        if !self.consume_literal("->") {
            return Err(self.err("expected '->'"));
        }
        self.skip_ws();
        let result_types = if self.peek() == Some(b'(') {
            self.bump();
            let types = self.parse_type_list(b')')?;
            self.expect_char(b')')?;
            types
        } else {
            vec![self.parse_type()?]
        };
        if result_ids.len() != result_types.len() {
            return Err(self.err(format!(
                "result prefix ids {} != result types {}",
                result_ids.len(),
                result_types.len()
            )));
        }
        let results = result_ids.into_iter().zip(result_types).collect();
        Ok(Operation {
            name,
            operands,
            operand_types,
            results,
            attrs,
            regions,
            successors: Vec::new(),
            span: Some(Span {
                file: None,
                line,
                column,
            }),
        })
    }

    fn parse_type_list(&mut self, end: u8) -> Result<Vec<Type>, String> {
        let mut types = Vec::new();
        loop {
            self.skip_ws();
            if self.peek() == Some(end) {
                break;
            }
            types.push(self.parse_type()?);
            self.skip_ws();
            if self.peek() == Some(b',') {
                self.bump();
            } else if self.peek() != Some(end) {
                return Err(self.err("expected ',' in type list"));
            }
        }
        Ok(types)
    }

    fn parse_type(&mut self) -> Result<Type, String> {
        self.skip_ws();
        if self.peek() != Some(b'!') {
            return Err(self.err("expected type starting with '!'"));
        }
        self.bump();
        let name = self.parse_ident()?;
        Ok(Type::Named(name))
    }

    fn parse_value_id(&mut self) -> Result<u32, String> {
        self.skip_ws();
        if self.peek() != Some(b'%') {
            return Err(self.err("expected SSA value id '%N'"));
        }
        self.bump();
        let start = self.pos;
        while let Some(b) = self.peek() {
            if b.is_ascii_digit() {
                self.bump();
            } else {
                break;
            }
        }
        if self.pos == start {
            return Err(self.err("expected digits after '%'"));
        }
        let text = String::from_utf8_lossy(&self.src[start..self.pos]);
        text.parse::<u32>()
            .map_err(|_| self.err("SSA value id out of range"))
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.skip_ws();
        if self.peek() != Some(b'"') {
            return Err(self.err("expected string literal"));
        }
        self.bump();
        let mut out: Vec<u8> = Vec::new();
        loop {
            let Some(b) = self.peek() else {
                return Err(self.err("unterminated string literal"));
            };
            self.bump();
            match b {
                b'"' => {
                    // Fail closed: a string literal must be valid UTF-8.
                    // Raw bytes belong in a `bytes"…"` literal instead.
                    return String::from_utf8(out)
                        .map_err(|_| self.err("invalid UTF-8 in string literal"));
                }
                b'\\' => {
                    let Some(esc) = self.peek() else {
                        return Err(self.err("unterminated string escape"));
                    };
                    self.bump();
                    match esc {
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'"' => out.push(b'"'),
                        b'\\' => out.push(b'\\'),
                        b'u' => {
                            if self.peek() != Some(b'{') {
                                return Err(self.err("expected '{' after \\u"));
                            }
                            self.bump();
                            let start = self.pos;
                            while let Some(c) = self.peek() {
                                if c == b'}' {
                                    break;
                                }
                                self.bump();
                            }
                            let hex =
                                String::from_utf8_lossy(&self.src[start..self.pos]).into_owned();
                            self.expect_char(b'}')?;
                            let code = u32::from_str_radix(&hex, 16)
                                .map_err(|_| self.err("invalid unicode escape"))?;
                            let ch = char::from_u32(code)
                                .ok_or_else(|| self.err("invalid unicode scalar"))?;
                            let mut buf = [0u8; 4];
                            out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                        }
                        other => {
                            return Err(self.err(format!("unknown escape \\{}", other as char)));
                        }
                    }
                }
                _ => out.push(b),
            }
        }
    }

    /// `bytes"…"`: even number of hex digits, decoded to raw bytes.
    fn parse_bytes(&mut self) -> Result<Attr, String> {
        self.skip_ws();
        if self.peek() != Some(b'"') {
            return Err(self.err("expected '\"' after bytes"));
        }
        self.bump();
        let mut out = Vec::new();
        loop {
            let Some(b) = self.peek() else {
                return Err(self.err("unterminated bytes literal"));
            };
            self.bump();
            if b == b'"' {
                break;
            }
            let digit = |c: u8| match c {
                b'0'..=b'9' => Some(c - b'0'),
                b'a'..=b'f' => Some(c - b'a' + 10),
                _ => None,
            };
            let hi = digit(b).ok_or_else(|| self.err("non-hex digit in bytes literal"))?;
            let lo_byte = self
                .peek()
                .ok_or_else(|| self.err("odd number of hex digits"))?;
            self.bump();
            let lo = digit(lo_byte).ok_or_else(|| self.err("non-hex digit in bytes literal"))?;
            out.push((hi << 4) | lo);
        }
        Ok(Attr::Bytes(out))
    }

    fn parse_attr(&mut self) -> Result<Attr, String> {
        self.skip_ws();
        match self.peek() {
            Some(b'"') => Ok(Attr::Str(self.parse_string()?)),
            Some(b'b') if self.keyword("bytes") => self.parse_bytes(),
            Some(b'[') => {
                self.bump();
                let mut items = Vec::new();
                loop {
                    self.skip_ws();
                    if self.peek() == Some(b']') {
                        self.bump();
                        break;
                    }
                    items.push(self.parse_attr()?);
                    self.skip_ws();
                    if self.peek() == Some(b',') {
                        self.bump();
                    } else if self.peek() == Some(b']') {
                        self.bump();
                        break;
                    } else {
                        return Err(self.err("expected ',' or ']' in array attr"));
                    }
                }
                Ok(Attr::Array(items))
            }
            Some(b'{') => {
                self.bump();
                let mut map = BTreeMap::new();
                loop {
                    self.skip_ws();
                    if self.peek() == Some(b'}') {
                        self.bump();
                        break;
                    }
                    let key = if self.peek() == Some(b'"') {
                        self.parse_string()?
                    } else {
                        self.parse_ident()?
                    };
                    self.expect_char(b'=')?;
                    let value = self.parse_attr()?;
                    map.insert(key, value);
                    self.skip_ws();
                    if self.peek() == Some(b',') {
                        self.bump();
                    } else if self.peek() == Some(b'}') {
                        self.bump();
                        break;
                    } else {
                        return Err(self.err("expected ',' or '}' in dict attr"));
                    }
                }
                Ok(Attr::Dict(map))
            }
            Some(b'!') => Ok(Attr::Type(self.parse_type()?)),
            Some(b'u') if self.keyword("unit") => Ok(Attr::Unit),
            Some(b't') if self.keyword("true") => Ok(Attr::Bool(true)),
            Some(b'f') if self.keyword("false") => Ok(Attr::Bool(false)),
            Some(b) if b.is_ascii_digit() || b == b'-' || b == b'+' => self.parse_number_attr(),
            _ => Err(self.err("expected attribute value")),
        }
    }

    fn parse_number_attr(&mut self) -> Result<Attr, String> {
        let start = self.pos;
        while let Some(b) = self.peek() {
            if b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+' | b'_') {
                self.bump();
            } else {
                break;
            }
        }
        let token = String::from_utf8_lossy(&self.src[start..self.pos]).into_owned();
        self.skip_ws();
        if self.peek() == Some(b':') {
            self.bump();
            let suffix = self.parse_ident()?;
            match suffix.as_str() {
                "i64" => {
                    let v = token
                        .parse::<i64>()
                        .map_err(|_| self.err(format!("invalid i64 literal {token}")))?;
                    return Ok(Attr::Int(v));
                }
                "f64" => {
                    let v = token
                        .parse::<f64>()
                        .map_err(|_| self.err(format!("invalid f64 literal {token}")))?;
                    return Ok(Attr::Float(v));
                }
                other => return Err(self.err(format!("unknown numeric suffix : {other}"))),
            }
        }
        if token.contains('.') || token.contains('e') || token.contains('E') {
            let v = token
                .parse::<f64>()
                .map_err(|_| self.err(format!("invalid float literal {token}")))?;
            Ok(Attr::Float(v))
        } else {
            let v = token
                .parse::<i64>()
                .map_err(|_| self.err(format!("invalid integer literal {token}")))?;
            Ok(Attr::Int(v))
        }
    }
}
