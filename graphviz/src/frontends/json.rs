//! Shared zero-dependency strict JSON subset parser with line/column spans
//! (T-082).  PaperDraw uses the span tree; TextUSM converts values to Attr.

use drawing_ir::Attr;
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub(crate) struct Node {
    pub(crate) val: JVal,
    pub(crate) line: u32,
    pub(crate) col: u32,
}

#[derive(Clone, Debug)]
pub(crate) enum JVal {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Arr(Vec<Node>),
    Obj(Vec<(String, Node)>),
}

#[derive(Clone, Debug)]
pub(crate) struct JsonError {
    pub(crate) line: u32,
    pub(crate) col: u32,
    pub(crate) message: String,
}

impl std::fmt::Display for JsonError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "line {}, column {}: {}",
            self.line, self.col, self.message
        )
    }
}

impl JsonError {
    pub(crate) fn into_frontend_error(self, frontend: &str) -> drawing_ir::FrontendError {
        drawing_ir::FrontendError::at(
            frontend,
            self.message,
            drawing_ir::Span {
                file: None,
                line: self.line,
                column: self.col,
            },
        )
    }
}

pub(crate) fn json_to_attr(node: &Node) -> Attr {
    match &node.val {
        JVal::Null => Attr::Unit,
        JVal::Bool(value) => Attr::bool(*value),
        JVal::Int(value) => Attr::int(*value),
        JVal::Float(value) => Attr::float(*value),
        JVal::Str(value) => Attr::str(value.clone()),
        JVal::Arr(items) => Attr::Array(items.iter().map(json_to_attr).collect()),
        JVal::Obj(entries) => {
            let mut map = BTreeMap::new();
            for (key, value) in entries {
                map.insert(key.clone(), json_to_attr(value));
            }
            Attr::Dict(map)
        }
    }
}

pub(crate) struct JsonParser<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
    line_starts: Vec<usize>,
    depth: usize,
}

impl<'a> JsonParser<'a> {
    pub(crate) fn new(src: &'a str) -> Self {
        let mut line_starts = vec![0usize];
        for (idx, b) in src.bytes().enumerate() {
            if b == b'\n' {
                line_starts.push(idx + 1);
            }
        }
        JsonParser {
            src,
            bytes: src.as_bytes(),
            pos: 0,
            line_starts,
            depth: 0,
        }
    }

    fn line_col(&self, pos: usize) -> (u32, u32) {
        let pos = pos.min(self.src.len());
        let idx = match self.line_starts.binary_search(&pos) {
            Ok(i) => i,
            Err(i) => i.saturating_sub(1),
        };
        let start = self.line_starts.get(idx).copied().unwrap_or(0);
        let col = self
            .src
            .get(start..pos)
            .map_or(1, |s| s.chars().count() + 1);
        (idx as u32 + 1, col as u32)
    }

    fn error(&self, pos: usize, message: impl Into<String>) -> JsonError {
        let (line, col) = self.line_col(pos);
        JsonError {
            line,
            col,
            message: message.into(),
        }
    }

    fn skip_ws(&mut self) {
        while let Some(&b) = self.bytes.get(self.pos) {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    pub(crate) fn parse_document(&self) -> Result<Node, JsonError> {
        let mut parser = JsonParser {
            src: self.src,
            bytes: self.bytes,
            pos: 0,
            line_starts: self.line_starts.clone(),
            depth: 0,
        };
        parser.skip_ws();
        if parser.pos != 0 {
            return Err(parser.error(parser.pos, "unexpected leading whitespace before JSON root"));
        }
        let node = parser.parse_value()?;
        parser.skip_ws();
        if parser.pos < parser.bytes.len() {
            return Err(parser.error(parser.pos, "unexpected trailing content after JSON value"));
        }
        Ok(node)
    }

    fn parse_value(&mut self) -> Result<Node, JsonError> {
        self.skip_ws();
        let start = self.pos;
        let (line, col) = self.line_col(start);
        let Some(&b) = self.bytes.get(start) else {
            return Err(self.error(start, "unexpected end of JSON input"));
        };
        let val = match b {
            b'{' => self.parse_object()?,
            b'[' => self.parse_array()?,
            b'"' => JVal::Str(self.parse_string()?),
            b't' => {
                self.expect_literal("true", start)?;
                JVal::Bool(true)
            }
            b'f' => {
                self.expect_literal("false", start)?;
                JVal::Bool(false)
            }
            b'n' => {
                self.expect_literal("null", start)?;
                JVal::Null
            }
            b'-' | b'0'..=b'9' => self.parse_number()?,
            _ => {
                return Err(self.error(
                    start,
                    format!("unexpected character '{}' in JSON value", b as char),
                ));
            }
        };
        Ok(Node { val, line, col })
    }

    fn expect_literal(&mut self, literal: &str, start: usize) -> Result<(), JsonError> {
        if self.src[start..].starts_with(literal) {
            self.pos = start + literal.len();
            Ok(())
        } else {
            Err(self.error(start, format!("invalid JSON literal, expected '{literal}'")))
        }
    }

    fn parse_object(&mut self) -> Result<JVal, JsonError> {
        self.depth += 1;
        if self.depth > 64 {
            return Err(self.error(self.pos, "JSON nesting exceeds 64 levels"));
        }
        self.pos += 1;
        self.skip_ws();
        let mut entries: Vec<(String, Node)> = Vec::new();
        if self.bytes.get(self.pos) == Some(&b'}') {
            self.pos += 1;
            self.depth -= 1;
            return Ok(JVal::Obj(entries));
        }
        loop {
            self.skip_ws();
            let key_pos = self.pos;
            if self.bytes.get(self.pos) != Some(&b'"') {
                return Err(self.error(self.pos, "expected object key string"));
            }
            let key = self.parse_string()?;
            if entries.iter().any(|(k, _)| k == &key) {
                return Err(self.error(key_pos, format!("duplicate JSON key '{key}'")));
            }
            self.skip_ws();
            if self.bytes.get(self.pos) != Some(&b':') {
                return Err(self.error(self.pos, "expected ':' after object key"));
            }
            self.pos += 1;
            let value = self.parse_value()?;
            entries.push((key, value));
            self.skip_ws();
            match self.bytes.get(self.pos) {
                Some(&b',') => {
                    self.pos += 1;
                    self.skip_ws();
                    if self.bytes.get(self.pos) == Some(&b'}') {
                        return Err(self.error(self.pos, "trailing comma in JSON object"));
                    }
                }
                Some(&b'}') => {
                    self.pos += 1;
                    break;
                }
                _ => return Err(self.error(self.pos, "expected ',' or '}' in JSON object")),
            }
        }
        self.depth -= 1;
        Ok(JVal::Obj(entries))
    }

    fn parse_array(&mut self) -> Result<JVal, JsonError> {
        self.depth += 1;
        if self.depth > 64 {
            return Err(self.error(self.pos, "JSON nesting exceeds 64 levels"));
        }
        self.pos += 1;
        self.skip_ws();
        let mut items = Vec::new();
        if self.bytes.get(self.pos) == Some(&b']') {
            self.pos += 1;
            self.depth -= 1;
            return Ok(JVal::Arr(items));
        }
        loop {
            let value = self.parse_value()?;
            items.push(value);
            self.skip_ws();
            match self.bytes.get(self.pos) {
                Some(&b',') => {
                    self.pos += 1;
                    self.skip_ws();
                    if self.bytes.get(self.pos) == Some(&b']') {
                        return Err(self.error(self.pos, "trailing comma in JSON array"));
                    }
                }
                Some(&b']') => {
                    self.pos += 1;
                    break;
                }
                _ => return Err(self.error(self.pos, "expected ',' or ']' in JSON array")),
            }
        }
        self.depth -= 1;
        Ok(JVal::Arr(items))
    }

    fn parse_string(&mut self) -> Result<String, JsonError> {
        self.pos += 1;
        let mut out = String::new();
        loop {
            let Some(&b) = self.bytes.get(self.pos) else {
                return Err(self.error(self.pos, "unterminated JSON string"));
            };
            match b {
                b'"' => {
                    self.pos += 1;
                    return Ok(out);
                }
                b'\\' => {
                    self.pos += 1;
                    let Some(&esc) = self.bytes.get(self.pos) else {
                        return Err(self.error(self.pos, "unterminated JSON escape"));
                    };
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let hi = self.parse_hex4()?;
                            let code = if (0xD800..=0xDBFF).contains(&hi) {
                                if self.bytes.get(self.pos) != Some(&b'\\')
                                    || self.bytes.get(self.pos + 1) != Some(&b'u')
                                {
                                    return Err(self.error(
                                        self.pos,
                                        "high surrogate must be followed by \\u low surrogate",
                                    ));
                                }
                                self.pos += 2;
                                let lo = self.parse_hex4()?;
                                if !(0xDC00..=0xDFFF).contains(&lo) {
                                    return Err(self.error(self.pos, "invalid low surrogate"));
                                }
                                let cp = 0x10000
                                    + (((hi as u32) - 0xD800) << 10)
                                    + ((lo as u32) - 0xDC00);
                                char::from_u32(cp)
                                    .ok_or_else(|| self.error(self.pos, "invalid unicode escape"))?
                            } else if (0xDC00..=0xDFFF).contains(&hi) {
                                return Err(self.error(self.pos, "unexpected low surrogate"));
                            } else {
                                char::from_u32(hi as u32)
                                    .ok_or_else(|| self.error(self.pos, "invalid unicode escape"))?
                            };
                            out.push(code);
                        }
                        _ => {
                            return Err(self.error(
                                self.pos - 1,
                                format!("invalid JSON escape '\\{}'", esc as char),
                            ));
                        }
                    }
                }
                0..=0x1f => {
                    return Err(self.error(self.pos, "control character in JSON string"));
                }
                _ => {
                    let rest = &self.src[self.pos..];
                    let Some(ch) = rest.chars().next() else {
                        return Err(self.error(self.pos, "invalid UTF-8 in JSON string"));
                    };
                    out.push(ch);
                    self.pos += ch.len_utf8();
                }
            }
        }
    }

    fn parse_hex4(&mut self) -> Result<u16, JsonError> {
        if self.pos + 4 > self.bytes.len() {
            return Err(self.error(self.pos, "truncated \\u escape"));
        }
        let mut value: u16 = 0;
        for _ in 0..4 {
            let b = self.bytes[self.pos];
            let digit = match b {
                b'0'..=b'9' => (b - b'0') as u16,
                b'a'..=b'f' => (b - b'a' + 10) as u16,
                b'A'..=b'F' => (b - b'A' + 10) as u16,
                _ => return Err(self.error(self.pos, "invalid hex digit in \\u escape")),
            };
            value = (value << 4) | digit;
            self.pos += 1;
        }
        Ok(value)
    }

    fn parse_number(&mut self) -> Result<JVal, JsonError> {
        let start = self.pos;
        if self.bytes.get(self.pos) == Some(&b'-') {
            self.pos += 1;
        }
        match self.bytes.get(self.pos) {
            Some(b'0') => {
                self.pos += 1;
                if matches!(self.bytes.get(self.pos), Some(b'0'..=b'9')) {
                    return Err(
                        self.error(self.pos, "leading zeros are not allowed in JSON numbers")
                    );
                }
            }
            Some(b'1'..=b'9') => {
                while matches!(self.bytes.get(self.pos), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return Err(self.error(self.pos, "expected digit in JSON number")),
        }
        let mut is_float = false;
        if self.bytes.get(self.pos) == Some(&b'.') {
            is_float = true;
            self.pos += 1;
            if !matches!(self.bytes.get(self.pos), Some(b'0'..=b'9')) {
                return Err(self.error(self.pos, "expected digit after decimal point"));
            }
            while matches!(self.bytes.get(self.pos), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.bytes.get(self.pos), Some(b'e' | b'E')) {
            is_float = true;
            self.pos += 1;
            if matches!(self.bytes.get(self.pos), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !matches!(self.bytes.get(self.pos), Some(b'0'..=b'9')) {
                return Err(self.error(self.pos, "expected digit in JSON exponent"));
            }
            while matches!(self.bytes.get(self.pos), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        let raw = &self.src[start..self.pos];
        if is_float {
            let value: f64 = raw
                .parse()
                .map_err(|_| self.error(start, format!("invalid JSON number '{raw}'")))?;
            if !value.is_finite() {
                return Err(self.error(start, "JSON number is not finite"));
            }
            Ok(JVal::Float(value))
        } else {
            match raw.parse::<i64>() {
                Ok(value) => Ok(JVal::Int(value)),
                Err(_) => Err(self.error(start, "JSON integer is out of range")),
            }
        }
    }
}
