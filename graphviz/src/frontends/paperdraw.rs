//! PaperDraw TextFrontend (feature text-paperdraw) — G-T2I-08.
//!
//! Parses a zero-dependency, deterministic structured subset of PaperDraw
//! harness inputs into verified paperdraw.* Drawing IR and bridges plans,
//! figures and tables to shared DiagramIR / DrawIR / SVG.
//!
//! Two concrete inputs are accepted (never filesystem/network):
//!
//! 1. JSON manifest (starts with '{'): id, kind, schema (optional
//!    "paperdraw/v1" or "paperdraw/plan-v1"), metadata, plan (plan fields),
//!    latex_source/latex_sources, preferences, reference, figure/figures,
//!    table/tables, artist/artists, proofread/proofreads, install/installs.
//!    Figure items accept figure_plan/reference/preferences/content/caption
//!    plus bridge arrays nodes/edges preserved in content. Table items accept
//!    required table_plan, preferences, content and optional bridge cells.
//!    Artist/proofread/install items accept figure_id/table_id operands.
//! 2. Markdown plan format: optional '---' front matter of key: value lines,
//!    then '## plan [id]', '## preference [id]', '## reference [id]',
//!    '## latex_source [id]', '## figure <id> [kind]', '## table <id> [kind]',
//!    '## artist <id>', '## proofread <id>', '## install <id>'. Dotted keys
//!    address nested schema fields. Figure sections also accept
//!    'node <id>: <label>' and 'edge <from> -> <to>: <label>' lines.
//!
//! Malformed syntax, unknown kinds/fields, duplicate ids/keys return
//! FrontendError with line/column spans; no input may panic.
//! FrontendOptions::strict == false ignores unknown fields but still checks
//! syntax and required schema fields.
//!
//! Lowering: lower_paperdraw_to_diagram projects plans to diagram.text,
//! figures to diagram.node/diagram.edge and tables to diagram.table inside a
//! diagram.document (kind="paperdraw"). lower_paperdraw_to_draw materializes
//! a verified draw.scene (plan card, figure rect/text/connectors, table cell
//! grid), rendered by render_paperdraw_svg via drawing_ir::render_svg.

use crate::common::text_metrics::{DEFAULT_FONT_FAMILY, GraphvizTextMetrics};
use drawing_ir::text_metrics::{FontSpec, MemoizedMetrics, TextMetrics};
use drawing_ir::{
    Attr, FrontendError, FrontendOptions, FrontendRegistry, Module, Operation, Span, TextFrontend,
    Type, ValueId, render_svg, verify_at_boundary,
};
use std::collections::{BTreeMap, BTreeSet};

/// Canonical frontend id.
pub const FRONTEND_ID: &str = "paperdraw";
/// Sensible fence/spelling aliases.
pub const FRONTEND_ALIASES: &[&str] = &["pdraw", "paper-draw"];
/// Target IR dialect family.
pub const FRONTEND_DIALECT: &str = "paperdraw";
/// PaperDraw display kinds supported by this frontend.
pub const PAPERDRAW_KINDS: &[&str] = &["first-figure", "experiment", "table", "appendix"];

/// The PaperDraw text2ir frontend.
#[derive(Clone, Copy, Debug, Default)]
pub struct PaperDrawFrontend;

impl TextFrontend for PaperDrawFrontend {
    fn id(&self) -> &'static str {
        FRONTEND_ID
    }

    fn aliases(&self) -> &'static [&'static str] {
        FRONTEND_ALIASES
    }

    fn dialect(&self) -> &'static str {
        FRONTEND_DIALECT
    }

    fn parse(&self, source: &str, options: &FrontendOptions) -> Result<Module, FrontendError> {
        let (root, format) = parse_input(source)?;
        build_module(&root, format, source, options)
    }
}

/// Register the PaperDraw frontend (canonical id paperdraw).
pub fn register_paperdraw(registry: &mut FrontendRegistry) -> Result<(), FrontendError> {
    registry.register(Box::new(PaperDrawFrontend))
}

/// Build a registry holding only the PaperDraw frontend.
pub fn paperdraw_registry() -> FrontendRegistry {
    let mut registry = FrontendRegistry::new();
    let _ = registry.register(Box::new(PaperDrawFrontend));
    registry
}

/// Parse PaperDraw source and return a verified Drawing IR module.
pub fn parse_paperdraw_to_module(source: &str) -> Result<Module, FrontendError> {
    PaperDrawFrontend.parse(source, &FrontendOptions::default())
}

/// Parse PaperDraw source with explicit options and return verified IR.
pub fn parse_paperdraw_to_module_with_options(
    source: &str,
    options: &FrontendOptions,
) -> Result<Module, FrontendError> {
    PaperDrawFrontend.parse(source, options)
}

// ---------------------------------------------------------------------------
// Source tree shared by JSON and markdown plan parsers
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct Node {
    val: JVal,
    line: u32,
    col: u32,
}

#[derive(Clone, Debug)]
enum JVal {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Arr(Vec<Node>),
    Obj(Vec<(String, Node)>),
}

fn node_err(node: &Node, message: impl Into<String>) -> FrontendError {
    FrontendError::at(
        FRONTEND_ID,
        message,
        Span {
            file: None,
            line: node.line,
            column: node.col,
        },
    )
}

fn pos_err(line: u32, col: u32, message: impl Into<String>) -> FrontendError {
    FrontendError::at(
        FRONTEND_ID,
        message,
        Span {
            file: None,
            line,
            column: col,
        },
    )
}

fn obj_node(entries: Vec<(String, Node)>, line: u32, col: u32) -> Node {
    Node {
        val: JVal::Obj(entries),
        line,
        col,
    }
}

fn str_node(value: impl Into<String>, line: u32, col: u32) -> Node {
    Node {
        val: JVal::Str(value.into()),
        line,
        col,
    }
}

fn field<'a>(node: &'a Node, key: &str) -> Option<&'a Node> {
    match &node.val {
        JVal::Obj(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
        _ => None,
    }
}

fn obj_entries<'a>(node: &'a Node, what: &str) -> Result<&'a [(String, Node)], FrontendError> {
    match &node.val {
        JVal::Obj(entries) => Ok(entries.as_slice()),
        _ => Err(node_err(node, format!("{what} expects an object"))),
    }
}

fn opt_str_field<'a>(node: &'a Node, key: &str) -> Result<Option<&'a str>, FrontendError> {
    match field(node, key) {
        None => Ok(None),
        Some(value) => match &value.val {
            JVal::Str(s) => Ok(Some(s.as_str())),
            _ => Err(node_err(value, format!("field '{key}' expects a string"))),
        },
    }
}

fn req_field<'a>(node: &'a Node, key: &str, what: &str) -> Result<&'a Node, FrontendError> {
    field(node, key)
        .ok_or_else(|| node_err(node, format!("{what} is missing required field '{key}'")))
}

fn check_allowed(
    node: &Node,
    what: &str,
    allowed: &[&str],
    strict: bool,
) -> Result<(), FrontendError> {
    let entries = obj_entries(node, what)?;
    for (key, value) in entries {
        if !allowed.contains(&key.as_str()) && strict {
            return Err(node_err(value, format!("unknown field '{key}' in {what}")));
        }
    }
    Ok(())
}

fn parse_input(source: &str) -> Result<(Node, &'static str), FrontendError> {
    let trimmed = source.trim_start();
    if trimmed.is_empty() {
        return Err(pos_err(1, 1, "empty PaperDraw input"));
    }
    if trimmed.starts_with('{') {
        let parser = JsonParser::new(source);
        let node = parser.parse_document()?;
        Ok((node, "json"))
    } else if trimmed.starts_with("---") || trimmed.starts_with('#') {
        let node = parse_markdown(source)?;
        Ok((node, "markdown"))
    } else {
        Err(pos_err(
            1,
            1,
            "unsupported PaperDraw input: expected a JSON manifest ('{...}') or markdown plan ('---' front matter or '## section')",
        ))
    }
}

// ---------------------------------------------------------------------------
// Zero-dependency strict JSON subset parser with line/column spans
// ---------------------------------------------------------------------------

struct JsonParser<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
    line_starts: Vec<usize>,
    depth: usize,
}

impl<'a> JsonParser<'a> {
    fn new(src: &'a str) -> Self {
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

    fn error(&self, pos: usize, message: impl Into<String>) -> FrontendError {
        let (line, col) = self.line_col(pos);
        pos_err(line, col, message)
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

    fn parse_document(&self) -> Result<Node, FrontendError> {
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

    fn parse_value(&mut self) -> Result<Node, FrontendError> {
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

    fn expect_literal(&mut self, literal: &str, start: usize) -> Result<(), FrontendError> {
        if self.src[start..].starts_with(literal) {
            self.pos = start + literal.len();
            Ok(())
        } else {
            Err(self.error(start, format!("invalid JSON literal, expected '{literal}'")))
        }
    }

    fn parse_object(&mut self) -> Result<JVal, FrontendError> {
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

    fn parse_array(&mut self) -> Result<JVal, FrontendError> {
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

    fn parse_string(&mut self) -> Result<String, FrontendError> {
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

    fn parse_hex4(&mut self) -> Result<u16, FrontendError> {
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

    fn parse_number(&mut self) -> Result<JVal, FrontendError> {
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

// ---------------------------------------------------------------------------
// Markdown / front-matter plan format parser
// ---------------------------------------------------------------------------

fn leading_col(line: &str) -> u32 {
    line.chars().take_while(|c| c.is_whitespace()).count() as u32 + 1
}

fn insert_path(
    node: &mut Node,
    path: &[&str],
    value: Node,
    line: u32,
    col: u32,
) -> Result<(), FrontendError> {
    let key = path.first().copied().unwrap_or("");
    if key.is_empty() {
        return Err(pos_err(line, col, "empty field path"));
    }
    let entries = match &mut node.val {
        JVal::Obj(entries) => entries,
        _ => {
            return Err(pos_err(
                line,
                col,
                format!("field '{key}' cannot be nested here"),
            ));
        }
    };
    if path.len() == 1 {
        if entries.iter().any(|(k, _)| k == key) {
            return Err(pos_err(line, col, format!("duplicate field '{key}'")));
        }
        entries.push((key.to_string(), value));
        return Ok(());
    }
    if let Some(idx) = entries.iter().position(|(k, _)| k == key) {
        if !matches!(entries[idx].1.val, JVal::Obj(_)) {
            return Err(pos_err(
                line,
                col,
                format!("field '{key}' is not an object before '.{}'", path[1]),
            ));
        }
        return insert_path(&mut entries[idx].1, &path[1..], value, line, col);
    }
    let mut child = obj_node(Vec::new(), line, col);
    insert_path(&mut child, &path[1..], value, line, col)?;
    entries.push((key.to_string(), child));
    Ok(())
}

fn push_array_field(
    node: &mut Node,
    key: &str,
    value: Node,
    line: u32,
    col: u32,
) -> Result<(), FrontendError> {
    let entries = match &mut node.val {
        JVal::Obj(entries) => entries,
        _ => return Err(pos_err(line, col, "section is not an object")),
    };
    if let Some(idx) = entries.iter().position(|(k, _)| k == key) {
        match &mut entries[idx].1.val {
            JVal::Arr(items) => {
                items.push(value);
                Ok(())
            }
            _ => Err(pos_err(line, col, format!("field '{key}' is not a list"))),
        }
    } else {
        entries.push((
            key.to_string(),
            Node {
                val: JVal::Arr(vec![value]),
                line,
                col,
            },
        ));
        Ok(())
    }
}

fn is_bool_key(key: &str) -> bool {
    matches!(key, "avoid_ai_habits" | "installed" | "selected")
}

fn is_list_key(key: &str) -> bool {
    matches!(
        key,
        "paths"
            | "colors"
            | "typefaces"
            | "labels"
            | "columns"
            | "rows"
            | "fact_errors"
            | "technical_errors"
    )
}

fn split_md_list(raw: &str, line: u32, col: u32) -> Result<Vec<String>, FrontendError> {
    let sep = if raw.contains(';') { ';' } else { ',' };
    let items: Vec<String> = raw
        .split(sep)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if items.is_empty() {
        return Err(pos_err(line, col, "list value has no items"));
    }
    Ok(items)
}

fn decode_quoted(raw: &str, line: u32, col: u32) -> Result<String, FrontendError> {
    let parser = JsonParser::new(raw);
    match parser.parse_document() {
        Ok(Node {
            val: JVal::Str(s), ..
        }) => Ok(s),
        Ok(_) => Err(pos_err(line, col, "quoted markdown value must be a string")),
        Err(e) => Err(pos_err(
            line,
            col,
            format!("invalid quoted string: {}", e.message),
        )),
    }
}

fn parse_md_value(key: &str, raw: &str, line: u32, col: u32) -> Result<Node, FrontendError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(pos_err(line, col, format!("missing value for '{key}'")));
    }
    let last = key.rsplit('.').next().unwrap_or(key);
    if last == "cells" {
        let mut rows = Vec::new();
        for row_text in trimmed.split(';') {
            let cells_nodes = row_text
                .split('|')
                .map(|s| str_node(s.trim(), line, col))
                .collect::<Vec<_>>();
            rows.push(Node {
                val: JVal::Arr(cells_nodes),
                line,
                col,
            });
        }
        return Ok(Node {
            val: JVal::Arr(rows),
            line,
            col,
        });
    }
    if is_bool_key(last) {
        return match trimmed.to_ascii_lowercase().as_str() {
            "true" => Ok(Node {
                val: JVal::Bool(true),
                line,
                col,
            }),
            "false" => Ok(Node {
                val: JVal::Bool(false),
                line,
                col,
            }),
            _ => Err(pos_err(
                line,
                col,
                format!("field '{key}' expects true or false"),
            )),
        };
    }
    let list_field = is_list_key(last) && key != "figure_plan.colors";
    if list_field {
        let items = split_md_list(trimmed, line, col)?;
        let nodes = items
            .into_iter()
            .map(|s| str_node(s, line, col))
            .collect::<Vec<_>>();
        return Ok(Node {
            val: JVal::Arr(nodes),
            line,
            col,
        });
    }
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        return Ok(str_node(decode_quoted(trimmed, line, col)?, line, col));
    }
    Ok(str_node(trimmed, line, col))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SectionKind {
    Plan,
    Preference,
    Reference,
    LatexSource,
    Figures,
    Tables,
    Artists,
    Proofreads,
    Installs,
}

struct Section {
    kind: SectionKind,
    node: Node,
    id: Option<String>,
    line: u32,
    col: u32,
}

fn validate_kind_token(kind: &str, line: u32, col: u32) -> Result<(), FrontendError> {
    if PAPERDRAW_KINDS.contains(&kind) {
        Ok(())
    } else {
        Err(pos_err(
            line,
            col,
            format!(
                "unsupported PaperDraw kind '{kind}' (expected one of: {})",
                PAPERDRAW_KINDS.join(", ")
            ),
        ))
    }
}

fn parse_section_header(
    line: u32,
    col: u32,
    rest: &str,
) -> Result<(SectionKind, Option<String>, Option<String>, Node), FrontendError> {
    let tokens: Vec<&str> = rest.split_whitespace().collect();
    let Some(&name) = tokens.first() else {
        return Err(pos_err(line, col, "empty section header"));
    };
    let args = &tokens[1..];
    let lower = name.to_ascii_lowercase();
    match lower.as_str() {
        "plan" => {
            if args.len() > 1 {
                return Err(pos_err(line, col, "plan section accepts at most one id"));
            }
            Ok((
                SectionKind::Plan,
                args.first().map(|s| (*s).to_string()),
                None,
                obj_node(Vec::new(), line, col),
            ))
        }
        "preference" | "preferences" => {
            if args.len() > 1 {
                return Err(pos_err(
                    line,
                    col,
                    "preference section accepts at most one id",
                ));
            }
            Ok((
                SectionKind::Preference,
                args.first().map(|s| (*s).to_string()),
                None,
                obj_node(Vec::new(), line, col),
            ))
        }
        "reference" | "references" => {
            if args.len() > 1 {
                return Err(pos_err(
                    line,
                    col,
                    "reference section accepts at most one id",
                ));
            }
            Ok((
                SectionKind::Reference,
                args.first().map(|s| (*s).to_string()),
                None,
                obj_node(Vec::new(), line, col),
            ))
        }
        "latex_source" | "latex-sources" | "latex_sources" => {
            if args.len() > 1 {
                return Err(pos_err(
                    line,
                    col,
                    "latex_source section accepts at most one id",
                ));
            }
            Ok((
                SectionKind::LatexSource,
                args.first().map(|s| (*s).to_string()),
                None,
                obj_node(Vec::new(), line, col),
            ))
        }
        "figure" | "figures" | "table" | "tables" => {
            let is_figure = lower.starts_with("figure");
            if args.len() > 2 {
                return Err(pos_err(
                    line,
                    col,
                    "figure/table section accepts at most an id and a kind",
                ));
            }
            let (id, kind) = match args {
                [] => (None, None),
                [one] => {
                    if PAPERDRAW_KINDS.contains(one) {
                        (None, Some((*one).to_string()))
                    } else {
                        (Some((*one).to_string()), None)
                    }
                }
                [id, kind] => (Some((*id).to_string()), Some((*kind).to_string())),
                _ => return Err(pos_err(line, col, "invalid figure/table header")),
            };
            if let Some(k) = &kind {
                validate_kind_token(k, line, col)?;
            }
            let mut entries = Vec::new();
            if let Some(id) = &id {
                entries.push(("id".to_string(), str_node(id.clone(), line, col)));
            }
            if let Some(kind) = &kind {
                entries.push(("kind".to_string(), str_node(kind.clone(), line, col)));
            }
            Ok((
                if is_figure {
                    SectionKind::Figures
                } else {
                    SectionKind::Tables
                },
                id,
                kind,
                obj_node(entries, line, col),
            ))
        }
        "artist" | "artists" => {
            if args.len() > 1 {
                return Err(pos_err(line, col, "artist section accepts at most one id"));
            }
            Ok((
                SectionKind::Artists,
                args.first().map(|s| (*s).to_string()),
                None,
                obj_node(Vec::new(), line, col),
            ))
        }
        "proofread" | "proofreads" => {
            if args.len() > 1 {
                return Err(pos_err(
                    line,
                    col,
                    "proofread section accepts at most one id",
                ));
            }
            Ok((
                SectionKind::Proofreads,
                args.first().map(|s| (*s).to_string()),
                None,
                obj_node(Vec::new(), line, col),
            ))
        }
        "install" | "installs" => {
            if args.len() > 1 {
                return Err(pos_err(line, col, "install section accepts at most one id"));
            }
            Ok((
                SectionKind::Installs,
                args.first().map(|s| (*s).to_string()),
                None,
                obj_node(Vec::new(), line, col),
            ))
        }
        other => Err(pos_err(
            line,
            col,
            format!(
                "unsupported PaperDraw section '{other}' (expected plan, preference, reference, latex_source, figure, table, artist, proofread or install)"
            ),
        )),
    }
}

fn finish_section(root: &mut Node, section: Section) -> Result<(), FrontendError> {
    let Section {
        kind,
        node,
        id,
        line,
        col,
    } = section;
    match kind {
        SectionKind::Plan => {
            if let Some(id) = id {
                insert_path(root, &["id"], str_node(id, line, col), line, col)?;
            }
            let entries = match &mut root.val {
                JVal::Obj(entries) => entries,
                _ => return Err(pos_err(line, col, "root is not an object")),
            };
            if entries.iter().any(|(k, _)| k == "plan") {
                return Err(pos_err(line, col, "duplicate plan section"));
            }
            entries.push(("plan".to_string(), node));
            Ok(())
        }
        SectionKind::Preference => {
            let mut wrapper = Vec::new();
            if let Some(id) = id {
                wrapper.push(("id".to_string(), str_node(id, line, col)));
            }
            wrapper.push(("preferences".to_string(), node));
            push_array_field(root, "preferences", obj_node(wrapper, line, col), line, col)
        }
        SectionKind::Reference => {
            let mut ref_entries = Vec::new();
            let mut pref_entries = Vec::new();
            if let JVal::Obj(entries) = node.val {
                for (key, value) in entries {
                    if key == "preferences" {
                        pref_entries.push((key, value));
                    } else {
                        ref_entries.push((key, value));
                    }
                }
            }
            let mut wrapper = Vec::new();
            if let Some(id) = id {
                wrapper.push(("id".to_string(), str_node(id, line, col)));
            }
            wrapper.push(("reference".to_string(), obj_node(ref_entries, line, col)));
            if !pref_entries.is_empty() {
                wrapper.push(("preferences".to_string(), obj_node(pref_entries, line, col)));
            }
            push_array_field(root, "reference", obj_node(wrapper, line, col), line, col)
        }
        SectionKind::LatexSource => {
            let mut latex_entries = Vec::new();
            let mut content = None;
            if let JVal::Obj(entries) = node.val {
                for (key, value) in entries {
                    if key == "content" {
                        content = Some(value);
                    } else {
                        latex_entries.push((key, value));
                    }
                }
            }
            let mut wrapper = Vec::new();
            if let Some(id) = id {
                wrapper.push(("id".to_string(), str_node(id, line, col)));
            }
            wrapper.push((
                "latex_source".to_string(),
                obj_node(latex_entries, line, col),
            ));
            if let Some(content) = content {
                wrapper.push(("content".to_string(), content));
            }
            push_array_field(
                root,
                "latex_source",
                obj_node(wrapper, line, col),
                line,
                col,
            )
        }
        SectionKind::Figures => push_array_field(root, "figures", node, line, col),
        SectionKind::Tables => push_array_field(root, "tables", node, line, col),
        SectionKind::Artists => {
            let mut node = node;
            if let Some(id) = id
                && let JVal::Obj(entries) = &mut node.val
            {
                entries.insert(0, ("id".to_string(), str_node(id, line, col)));
            }
            push_array_field(root, "artists", node, line, col)
        }
        SectionKind::Proofreads => {
            let mut node = node;
            if let Some(id) = id
                && let JVal::Obj(entries) = &mut node.val
            {
                entries.insert(0, ("id".to_string(), str_node(id, line, col)));
            }
            push_array_field(root, "proofreads", node, line, col)
        }
        SectionKind::Installs => {
            let mut node = node;
            if let Some(id) = id
                && let JVal::Obj(entries) = &mut node.val
            {
                entries.insert(0, ("id".to_string(), str_node(id, line, col)));
            }
            push_array_field(root, "installs", node, line, col)
        }
    }
}

fn parse_markdown(source: &str) -> Result<Node, FrontendError> {
    let mut root = obj_node(Vec::new(), 1, 1);
    let lines: Vec<(u32, &str)> = source
        .lines()
        .enumerate()
        .map(|(i, l)| (i as u32 + 1, l))
        .collect();
    let mut idx = 0usize;
    while idx < lines.len() && lines[idx].1.trim().is_empty() {
        idx += 1;
    }
    if idx < lines.len() && lines[idx].1.trim() == "---" {
        let fm_start = lines[idx].0;
        idx += 1;
        let mut closed = false;
        while idx < lines.len() {
            let (line_no, text) = lines[idx];
            let trimmed = text.trim();
            if trimmed == "---" {
                closed = true;
                idx += 1;
                break;
            }
            if trimmed.is_empty() || trimmed.starts_with('#') {
                idx += 1;
                continue;
            }
            let col = leading_col(text);
            let Some((key, value)) = trimmed.split_once(':') else {
                return Err(pos_err(
                    line_no,
                    col,
                    "front matter line must be 'key: value'",
                ));
            };
            let key = key.trim();
            if key.is_empty() {
                return Err(pos_err(line_no, col, "empty front matter key"));
            }
            let value_node = parse_md_value(key, value, line_no, col)?;
            let path: Vec<&str> = key.split('.').map(str::trim).collect();
            insert_path(&mut root, &path, value_node, line_no, col)?;
            idx += 1;
        }
        if !closed {
            return Err(pos_err(
                fm_start,
                1,
                "unterminated front matter: expected closing '---'",
            ));
        }
    }
    let mut current: Option<Section> = None;
    while idx < lines.len() {
        let (line_no, text) = lines[idx];
        let trimmed = text.trim();
        let col = leading_col(text);
        idx += 1;
        if trimmed.is_empty() || (trimmed.starts_with('#') && !trimmed.starts_with("##")) {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("##") {
            if !rest.starts_with(char::is_whitespace) {
                return Err(pos_err(
                    line_no,
                    col,
                    "malformed section header: expected '## section'",
                ));
            }
            if let Some(section) = current.take() {
                finish_section(&mut root, section)?;
            }
            let (kind, id, _kind_token, node) = parse_section_header(line_no, col, rest.trim())?;
            current = Some(Section {
                kind,
                node,
                id,
                line: line_no,
                col,
            });
            continue;
        }
        if trimmed.starts_with('#') {
            continue;
        }
        let Some(section) = current.as_mut() else {
            return Err(pos_err(
                line_no,
                col,
                "content outside a '## section' (use front matter or a section header)",
            ));
        };
        if section.kind == SectionKind::Figures && trimmed.starts_with("node ") {
            let rest = trimmed["node ".len()..].trim();
            let Some((id, label)) = rest.split_once(':') else {
                return Err(pos_err(
                    line_no,
                    col,
                    "node line expects 'node <id>: <label>'",
                ));
            };
            let id = id.trim();
            if id.is_empty() {
                return Err(pos_err(line_no, col, "node id must not be empty"));
            }
            let label = label.trim();
            let node = obj_node(
                vec![
                    ("id".to_string(), str_node(id, line_no, col)),
                    ("label".to_string(), str_node(label, line_no, col)),
                ],
                line_no,
                col,
            );
            push_array_field(&mut section.node, "nodes", node, line_no, col)?;
            continue;
        }
        if section.kind == SectionKind::Figures && trimmed.starts_with("edge ") {
            let rest = trimmed["edge ".len()..].trim();
            let (arrows, label) = match rest.split_once(':') {
                Some((a, l)) => (a.trim(), Some(l.trim())),
                None => (rest, None),
            };
            let Some((from, to)) = arrows.split_once("->") else {
                return Err(pos_err(
                    line_no,
                    col,
                    "edge line expects 'edge <from> -> <to>[: <label>]'",
                ));
            };
            let from = from.trim();
            let to = to.trim();
            if from.is_empty() || to.is_empty() {
                return Err(pos_err(line_no, col, "edge endpoints must not be empty"));
            }
            let mut entries = vec![
                ("from".to_string(), str_node(from, line_no, col)),
                ("to".to_string(), str_node(to, line_no, col)),
            ];
            if let Some(label) = label
                && !label.is_empty()
            {
                entries.push(("label".to_string(), str_node(label, line_no, col)));
            }
            push_array_field(
                &mut section.node,
                "edges",
                obj_node(entries, line_no, col),
                line_no,
                col,
            )?;
            continue;
        }
        let Some((key, value)) = trimmed.split_once(':') else {
            return Err(pos_err(
                line_no,
                col,
                "expected 'key: value', 'node', 'edge' or a '## section' header",
            ));
        };
        let key = key.trim();
        if key.is_empty() {
            return Err(pos_err(line_no, col, "empty field key"));
        }
        let value_node = parse_md_value(key, value, line_no, col)?;
        let path: Vec<&str> = key.split('.').map(str::trim).collect();
        insert_path(&mut section.node, &path, value_node, line_no, col)?;
    }
    if let Some(section) = current.take() {
        finish_section(&mut root, section)?;
    }
    Ok(root)
}

// ---------------------------------------------------------------------------
// Manifest -> verified paperdraw.* Module
// ---------------------------------------------------------------------------

const TOP_KEYS: &[&str] = &[
    "schema",
    "id",
    "kind",
    "metadata",
    "plan",
    "preferences",
    "reference",
    "latex_source",
    "latex_sources",
    "figure",
    "figures",
    "table",
    "tables",
    "artist",
    "artists",
    "proofread",
    "proofreads",
    "install",
    "installs",
];

const FIGURE_KEYS: &[&str] = &[
    "id",
    "kind",
    "plan_id",
    "figure_plan",
    "reference",
    "preferences",
    "content",
    "nodes",
    "edges",
    "caption",
];
const TABLE_KEYS: &[&str] = &[
    "id",
    "kind",
    "plan_id",
    "table_plan",
    "preferences",
    "content",
    "cells",
];
const ARTIST_KEYS: &[&str] = &[
    "id",
    "figure_id",
    "table_id",
    "variant",
    "preferences",
    "reference",
];
const PROOFREAD_KEYS: &[&str] = &["id", "figure_id", "table_id", "proofread"];
const INSTALL_KEYS: &[&str] = &["id", "figure_id", "table_id", "install", "latex_source"];

#[derive(Clone, Copy, Debug)]
enum FieldKind {
    Str,
    Bool,
    List,
}

const PLAN_FIELDS: &[(&str, FieldKind)] = &[
    ("conclusion", FieldKind::Str),
    ("figure_type", FieldKind::Str),
    ("layout_width", FieldKind::Str),
    ("palette", FieldKind::Str),
];
const FIGURE_PLAN_FIELDS: &[(&str, FieldKind)] = &[
    ("colors", FieldKind::Str),
    ("composition", FieldKind::Str),
    ("content", FieldKind::Str),
    ("labels", FieldKind::List),
];
const TABLE_PLAN_FIELDS: &[(&str, FieldKind)] = &[
    ("caption", FieldKind::Str),
    ("columns", FieldKind::List),
    ("notes", FieldKind::Str),
    ("rows", FieldKind::List),
];
const REFERENCE_FIELDS: &[(&str, FieldKind)] =
    &[("paths", FieldKind::List), ("standard", FieldKind::Str)];
const PREFERENCE_FIELDS: &[(&str, FieldKind)] = &[
    ("avoid_ai_habits", FieldKind::Bool),
    ("colors", FieldKind::List),
    ("density", FieldKind::Str),
    ("icons", FieldKind::Str),
    ("palette", FieldKind::Str),
    ("typefaces", FieldKind::List),
];
const VARIANT_FIELDS: &[(&str, FieldKind)] = &[
    ("model", FieldKind::Str),
    ("selected", FieldKind::Bool),
    ("variant", FieldKind::Str),
];
const PROOFREAD_FIELDS: &[(&str, FieldKind)] = &[
    ("fact_errors", FieldKind::List),
    ("technical_errors", FieldKind::List),
];
const INSTALL_FIELDS: &[(&str, FieldKind)] = &[
    ("figure_env", FieldKind::Str),
    ("installed", FieldKind::Bool),
    ("target", FieldKind::Str),
];
const LATEX_FIELDS: &[(&str, FieldKind)] = &[
    ("figure_env", FieldKind::Str),
    ("file", FieldKind::Str),
    ("section", FieldKind::Str),
];

fn attr_from_node(node: &Node) -> Attr {
    match &node.val {
        JVal::Null => Attr::Unit,
        JVal::Bool(b) => Attr::bool(*b),
        JVal::Int(i) => Attr::int(*i),
        JVal::Float(f) => Attr::float(*f),
        JVal::Str(s) => Attr::str(s.clone()),
        JVal::Arr(items) => Attr::Array(items.iter().map(attr_from_node).collect()),
        JVal::Obj(entries) => {
            let mut map = BTreeMap::new();
            for (key, value) in entries {
                map.insert(key.clone(), attr_from_node(value));
            }
            Attr::Dict(map)
        }
    }
}

fn typed_struct(
    node: &Node,
    what: &str,
    spec: &[(&str, FieldKind)],
    strict: bool,
) -> Result<Attr, FrontendError> {
    let entries = obj_entries(node, what)?;
    let mut map = BTreeMap::new();
    for (key, value) in entries {
        let Some((_, kind)) = spec.iter().find(|(name, _)| name == key) else {
            if strict {
                return Err(node_err(value, format!("unknown field '{key}' in {what}")));
            }
            continue;
        };
        let attr = match kind {
            FieldKind::Str => match &value.val {
                JVal::Str(s) => Attr::str(s.clone()),
                _ => {
                    return Err(node_err(
                        value,
                        format!("{what} field '{key}' expects a string"),
                    ));
                }
            },
            FieldKind::Bool => match &value.val {
                JVal::Bool(b) => Attr::bool(*b),
                _ => {
                    return Err(node_err(
                        value,
                        format!("{what} field '{key}' expects a boolean"),
                    ));
                }
            },
            FieldKind::List => match &value.val {
                JVal::Arr(items) => Attr::Array(items.iter().map(attr_from_node).collect()),
                _ => {
                    return Err(node_err(
                        value,
                        format!("{what} field '{key}' expects a list"),
                    ));
                }
            },
        };
        map.insert(key.clone(), attr);
    }
    Ok(Attr::Dict(map))
}

fn validate_kind(kind: &str, node: &Node) -> Result<(), FrontendError> {
    if PAPERDRAW_KINDS.contains(&kind) {
        Ok(())
    } else {
        Err(node_err(
            node,
            format!(
                "unsupported PaperDraw kind '{kind}' (expected one of: {})",
                PAPERDRAW_KINDS.join(", ")
            ),
        ))
    }
}

fn collect_single_or_plural<'a>(
    root: &'a Node,
    singular: &str,
    plural: &str,
) -> Result<Vec<&'a Node>, FrontendError> {
    let single = field(root, singular);
    let multi = field(root, plural);
    if single.is_some() && multi.is_some() {
        return Err(node_err(
            root,
            format!("use either '{singular}' or '{plural}', not both"),
        ));
    }
    if let Some(node) = multi {
        return match &node.val {
            JVal::Arr(items) => Ok(items.iter().collect()),
            _ => Err(node_err(node, format!("'{plural}' expects an array"))),
        };
    }
    if let Some(node) = single {
        return match &node.val {
            JVal::Arr(items) => Ok(items.iter().collect()),
            JVal::Obj(_) => Ok(vec![node]),
            _ => Err(node_err(
                node,
                format!("'{singular}' expects an object or array"),
            )),
        };
    }
    Ok(Vec::new())
}

fn object_or_array_items<'a>(node: &'a Node, what: &str) -> Result<Vec<&'a Node>, FrontendError> {
    match &node.val {
        JVal::Arr(items) => Ok(items.iter().collect()),
        JVal::Obj(_) => Ok(vec![node]),
        _ => Err(node_err(node, format!("{what} expects an object or array"))),
    }
}

#[derive(Clone)]
struct PlanRef {
    id: String,
    value: ValueId,
}

struct Builder<'a> {
    source: &'a str,
    format: &'static str,
    ops: Vec<Operation>,
    next: ValueId,
    used_ids: BTreeSet<String>,
    raw_emitted: bool,
    metadata: Option<Attr>,
    plan: Option<PlanRef>,
    figure_order: Vec<(String, ValueId)>,
    table_order: Vec<(String, ValueId)>,
}

impl<'a> Builder<'a> {
    fn new(source: &'a str, format: &'static str, metadata: Option<Attr>) -> Self {
        Builder {
            source,
            format,
            ops: Vec::new(),
            next: 0,
            used_ids: BTreeSet::new(),
            raw_emitted: false,
            metadata,
            plan: None,
            figure_order: Vec::new(),
            table_order: Vec::new(),
        }
    }

    fn emit(
        &mut self,
        mut op: Operation,
        result_ty: &str,
        node: &Node,
        provenance_ok: bool,
    ) -> Result<ValueId, FrontendError> {
        let id = match op.attrs.get("id") {
            Some(Attr::Str(s)) => s.clone(),
            _ => String::new(),
        };
        if id.is_empty() {
            return Err(node_err(node, "PaperDraw operation id must not be empty"));
        }
        if !self.used_ids.insert(id.clone()) {
            return Err(node_err(node, format!("duplicate PaperDraw id '{id}'")));
        }
        if provenance_ok {
            let mut prov = BTreeMap::new();
            prov.insert("frontend".to_string(), Attr::str(FRONTEND_ID));
            prov.insert("line".to_string(), Attr::int(node.line as i64));
            prov.insert("col".to_string(), Attr::int(node.col as i64));
            prov.insert("format".to_string(), Attr::str(self.format));
            if !self.raw_emitted {
                prov.insert("raw_source".to_string(), Attr::str(self.source));
                if let Some(meta) = &self.metadata {
                    prov.insert("metadata".to_string(), meta.clone());
                }
                self.raw_emitted = true;
            }
            op.attrs.insert("provenance".to_string(), Attr::Dict(prov));
        }
        let vid = self.next;
        self.next += 1;
        op.results.push((vid, Type::new(result_ty)));
        op.span = Some(Span {
            file: None,
            line: node.line,
            column: node.col,
        });
        self.ops.push(op);
        Ok(vid)
    }
}

fn build_module(
    root: &Node,
    format: &'static str,
    source: &str,
    options: &FrontendOptions,
) -> Result<Module, FrontendError> {
    let strict = options.strict;
    let entries = obj_entries(root, "PaperDraw root")?;
    for (key, value) in entries {
        if !TOP_KEYS.contains(&key.as_str()) && strict {
            return Err(node_err(
                value,
                format!("unknown top-level PaperDraw field '{key}'"),
            ));
        }
    }
    if let Some(schema) = field(root, "schema") {
        match &schema.val {
            JVal::Str(s) if s == "paperdraw/v1" || s == "paperdraw/plan-v1" => {}
            _ => {
                return Err(node_err(
                    schema,
                    "unsupported PaperDraw schema (expected 'paperdraw/v1' or 'paperdraw/plan-v1')",
                ));
            }
        }
    }
    let top_id = opt_str_field(root, "id")?.map(str::to_string);
    let top_kind = opt_str_field(root, "kind")?.map(str::to_string);
    if let Some(kind) = &top_kind {
        validate_kind(kind, field(root, "kind").unwrap_or(root))?;
    }
    let metadata = field(root, "metadata").map(attr_from_node);
    let mut builder = Builder::new(source, format, metadata);

    // 1. LaTeX sources (emitted first so the plan can consume one as operand).
    let mut first_latex: Option<(ValueId, Attr)> = None;
    for (idx, item) in collect_single_or_plural(root, "latex_source", "latex_sources")?
        .into_iter()
        .enumerate()
    {
        let item_entries = obj_entries(item, "latex_source")?;
        let is_wrapper = item_entries.iter().any(|(k, _)| k == "latex_source");
        let (id, attrs, content) = if is_wrapper {
            check_allowed(
                item,
                "latex_source wrapper",
                &["id", "latex_source", "content"],
                strict,
            )?;
            let id = opt_str_field(item, "id")?
                .map(str::to_string)
                .unwrap_or_else(|| format!("latex_source:{idx}"));
            let struct_node = req_field(item, "latex_source", "latex_source wrapper")?;
            let attrs = typed_struct(struct_node, "paperdraw_latex_source", LATEX_FIELDS, strict)?;
            let content = match field(item, "content") {
                Some(c) => match &c.val {
                    JVal::Str(s) => Some(s.clone()),
                    _ => {
                        return Err(node_err(
                            c,
                            "paperdraw.latex_source field 'content' expects a string",
                        ));
                    }
                },
                None => None,
            };
            (id, attrs, content)
        } else {
            check_allowed(
                item,
                "latex_source",
                &["id", "file", "figure_env", "section", "content"],
                strict,
            )?;
            let id = opt_str_field(item, "id")?
                .map(str::to_string)
                .unwrap_or_else(|| format!("latex_source:{idx}"));
            let filtered = item_entries
                .iter()
                .filter(|(k, _)| matches!(k.as_str(), "file" | "figure_env" | "section"))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            let struct_node = Node {
                val: JVal::Obj(filtered),
                line: item.line,
                col: item.col,
            };
            let attrs = typed_struct(&struct_node, "paperdraw_latex_source", LATEX_FIELDS, strict)?;
            let content = match field(item, "content") {
                Some(c) => match &c.val {
                    JVal::Str(s) => Some(s.clone()),
                    _ => {
                        return Err(node_err(
                            c,
                            "paperdraw.latex_source field 'content' expects a string",
                        ));
                    }
                },
                None => None,
            };
            (id, attrs, content)
        };
        let mut op = Operation::new("paperdraw.latex_source")
            .with_attr("id", Attr::str(id))
            .with_attr("latex_source", attrs.clone());
        if let Some(content) = content {
            op = op.with_attr("content", Attr::str(content));
        }
        let vid = builder.emit(op, "paperdraw.latex_source", item, false)?;
        if first_latex.is_none() {
            first_latex = Some((vid, attrs));
        }
    }

    // 2. Aesthetic preferences (first declaration is the default).
    let mut default_prefs: Option<Attr> = None;
    if let Some(prefs_node) = field(root, "preferences") {
        for (idx, item) in object_or_array_items(prefs_node, "preferences")?
            .into_iter()
            .enumerate()
        {
            let item_entries = obj_entries(item, "preference")?;
            let is_wrapper = item_entries.iter().any(|(k, _)| k == "preferences");
            let (id, attrs_node) = if is_wrapper {
                check_allowed(item, "preference wrapper", &["id", "preferences"], strict)?;
                let id = opt_str_field(item, "id")?
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("preference:{idx}"));
                let attrs_node = req_field(item, "preferences", "preference wrapper")?;
                (id, attrs_node)
            } else {
                (format!("preference:{idx}"), item)
            };
            let attrs = typed_struct(
                attrs_node,
                "paperdraw_preference",
                PREFERENCE_FIELDS,
                strict,
            )?;
            if default_prefs.is_none() {
                default_prefs = Some(attrs.clone());
            }
            let op = Operation::new("paperdraw.preference")
                .with_attr("id", Attr::str(id))
                .with_attr("preferences", attrs);
            builder.emit(op, "paperdraw.preference", item, false)?;
        }
    }

    // 3. Reference figures and aesthetic standard (first is the default).
    let mut default_reference: Option<Attr> = None;
    if let Some(ref_node) = field(root, "reference") {
        for (idx, item) in object_or_array_items(ref_node, "reference")?
            .into_iter()
            .enumerate()
        {
            let item_entries = obj_entries(item, "reference")?;
            let is_wrapper = item_entries.iter().any(|(k, _)| k == "reference");
            let (id, reference_node, prefs_node) = if is_wrapper {
                check_allowed(
                    item,
                    "reference wrapper",
                    &["id", "reference", "preferences"],
                    strict,
                )?;
                let id = opt_str_field(item, "id")?
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("reference:{idx}"));
                let ref_n = req_field(item, "reference", "reference wrapper")?;
                (id, ref_n, field(item, "preferences"))
            } else {
                (format!("reference:{idx}"), item, None)
            };
            let ref_attr = typed_struct(
                reference_node,
                "paperdraw_reference",
                REFERENCE_FIELDS,
                strict,
            )?;
            if default_reference.is_none() {
                default_reference = Some(ref_attr.clone());
            }
            let mut op = Operation::new("paperdraw.reference")
                .with_attr("id", Attr::str(id))
                .with_attr("reference", ref_attr);
            if let Some(prefs) = prefs_node {
                let pref_attr =
                    typed_struct(prefs, "paperdraw_preference", PREFERENCE_FIELDS, strict)?;
                op = op.with_attr("preferences", pref_attr);
            }
            builder.emit(op, "paperdraw.reference", item, false)?;
        }
    }

    // 4. Plan.
    if let Some(plan_node) = field(root, "plan") {
        let plan_attr = typed_struct(plan_node, "paperdraw_plan", PLAN_FIELDS, strict)?;
        let id = top_id.clone().unwrap_or_else(|| "plan:0".to_string());
        let mut op = Operation::new("paperdraw.plan")
            .with_attr("id", Attr::str(id.clone()))
            .with_attr("plan", plan_attr);
        if let Some(prefs) = &default_prefs {
            op = op.with_attr("preferences", prefs.clone());
        }
        if let Some((latex_vid, _)) = &first_latex {
            op = op.with_operand(*latex_vid, Type::new("paperdraw.latex_source"));
        }
        op = op.with_region(Vec::new());
        let vid = builder.emit(op, "paperdraw.plan", plan_node, true)?;
        builder.plan = Some(PlanRef { id, value: vid });
    }

    // 5. Figures.
    for (idx, item) in collect_single_or_plural(root, "figure", "figures")?
        .into_iter()
        .enumerate()
    {
        check_allowed(item, "figure", FIGURE_KEYS, strict)?;
        let id = opt_str_field(item, "id")?
            .map(str::to_string)
            .unwrap_or_else(|| format!("figure:{idx}"));
        let kind = match opt_str_field(item, "kind")? {
            Some(kind) => kind.to_string(),
            None => top_kind.clone().ok_or_else(|| {
                node_err(item, "paperdraw.figure is missing required field 'kind'")
            })?,
        };
        validate_kind(&kind, item)?;
        if let Some(plan_id) = opt_str_field(item, "plan_id")?
            && builder.plan.as_ref().map(|p| p.id.as_str()) != Some(plan_id)
        {
            return Err(node_err(
                item,
                format!("unknown PaperDraw plan_id '{plan_id}'"),
            ));
        }
        let mut op = Operation::new("paperdraw.figure")
            .with_attr("id", Attr::str(id.clone()))
            .with_attr("kind", Attr::str(kind));
        if let Some(plan) = &builder.plan {
            op = op.with_operand(plan.value, Type::new("paperdraw.plan"));
        }
        if let Some(node) = field(item, "figure_plan") {
            let attr = typed_struct(node, "paperdraw_figure_plan", FIGURE_PLAN_FIELDS, strict)?;
            op = op.with_attr("figure_plan", attr);
        }
        let reference_attr = match field(item, "reference") {
            Some(node) => Some(typed_struct(
                node,
                "paperdraw_reference",
                REFERENCE_FIELDS,
                strict,
            )?),
            None => default_reference.clone(),
        };
        if let Some(attr) = reference_attr {
            op = op.with_attr("reference", attr);
        }
        let prefs_attr = match field(item, "preferences") {
            Some(node) => Some(typed_struct(
                node,
                "paperdraw_preference",
                PREFERENCE_FIELDS,
                strict,
            )?),
            None => default_prefs.clone(),
        };
        if let Some(attr) = prefs_attr {
            op = op.with_attr("preferences", attr);
        }
        let mut payload = BTreeMap::new();
        if let Some(content) = field(item, "content") {
            let entries = obj_entries(content, "figure content")?;
            for (key, value) in entries {
                payload.insert(key.clone(), attr_from_node(value));
            }
        }
        if let Some(caption) = opt_str_field(item, "caption")? {
            payload.insert("caption".to_string(), Attr::str(caption));
        }
        for key in ["nodes", "edges"] {
            if let Some(value) = field(item, key) {
                if !matches!(value.val, JVal::Arr(_)) {
                    return Err(node_err(
                        value,
                        format!("figure field '{key}' expects an array"),
                    ));
                }
                payload.insert(key.to_string(), attr_from_node(value));
            }
        }
        if !payload.is_empty() {
            op = op.with_attr("content", Attr::Dict(payload));
        }
        let vid = builder.emit(op, "paperdraw.figure", item, true)?;
        builder.figure_order.push((id, vid));
    }

    // 6. Tables.
    for (idx, item) in collect_single_or_plural(root, "table", "tables")?
        .into_iter()
        .enumerate()
    {
        check_allowed(item, "table", TABLE_KEYS, strict)?;
        let id = opt_str_field(item, "id")?
            .map(str::to_string)
            .unwrap_or_else(|| format!("table:{idx}"));
        let kind = match opt_str_field(item, "kind")? {
            Some(kind) => kind.to_string(),
            None => top_kind.clone().ok_or_else(|| {
                node_err(item, "paperdraw.table is missing required field 'kind'")
            })?,
        };
        validate_kind(&kind, item)?;
        if let Some(plan_id) = opt_str_field(item, "plan_id")?
            && builder.plan.as_ref().map(|p| p.id.as_str()) != Some(plan_id)
        {
            return Err(node_err(
                item,
                format!("unknown PaperDraw plan_id '{plan_id}'"),
            ));
        }
        let table_plan_node = req_field(item, "table_plan", "paperdraw.table")?;
        let table_plan = typed_struct(
            table_plan_node,
            "paperdraw_table_plan",
            TABLE_PLAN_FIELDS,
            strict,
        )?;
        let mut op = Operation::new("paperdraw.table")
            .with_attr("id", Attr::str(id.clone()))
            .with_attr("kind", Attr::str(kind))
            .with_attr("table_plan", table_plan);
        if let Some(plan) = &builder.plan {
            op = op.with_operand(plan.value, Type::new("paperdraw.plan"));
        }
        let prefs_attr = match field(item, "preferences") {
            Some(node) => Some(typed_struct(
                node,
                "paperdraw_preference",
                PREFERENCE_FIELDS,
                strict,
            )?),
            None => default_prefs.clone(),
        };
        if let Some(attr) = prefs_attr {
            op = op.with_attr("preferences", attr);
        }
        let mut payload = BTreeMap::new();
        if let Some(content) = field(item, "content") {
            let entries = obj_entries(content, "table content")?;
            for (key, value) in entries {
                payload.insert(key.clone(), attr_from_node(value));
            }
        }
        if let Some(cells) = field(item, "cells") {
            if !matches!(cells.val, JVal::Arr(_)) {
                return Err(node_err(
                    cells,
                    "table field 'cells' expects an array of rows",
                ));
            }
            payload.insert("cells".to_string(), attr_from_node(cells));
        }
        if !payload.is_empty() {
            op = op.with_attr("content", Attr::Dict(payload));
        }
        let vid = builder.emit(op, "paperdraw.table", item, true)?;
        builder.table_order.push((id, vid));
    }

    // 7. Artists.
    for (idx, item) in collect_single_or_plural(root, "artist", "artists")?
        .into_iter()
        .enumerate()
    {
        check_allowed(item, "artist", ARTIST_KEYS, strict)?;
        let id = opt_str_field(item, "id")?
            .map(str::to_string)
            .unwrap_or_else(|| format!("artist:{idx}"));
        let variant_node = req_field(item, "variant", "paperdraw.artist")?;
        let variant = typed_struct(
            variant_node,
            "paperdraw_artist_variant",
            VARIANT_FIELDS,
            strict,
        )?;
        let (figure_vid, table_vid) = resolve_targets(&builder, item, "paperdraw.artist")?;
        let mut op = Operation::new("paperdraw.artist")
            .with_attr("id", Attr::str(id))
            .with_attr("variant", variant);
        if let Some(fig) = figure_vid {
            op = op.with_operand(fig, Type::new("paperdraw.figure"));
        }
        if let Some(table) = table_vid {
            op = op.with_operand(table, Type::new("paperdraw.table"));
        }
        let prefs_attr = match field(item, "preferences") {
            Some(node) => Some(typed_struct(
                node,
                "paperdraw_preference",
                PREFERENCE_FIELDS,
                strict,
            )?),
            None => default_prefs.clone(),
        };
        if let Some(attr) = prefs_attr {
            op = op.with_attr("preferences", attr);
        }
        let ref_attr = match field(item, "reference") {
            Some(node) => Some(typed_struct(
                node,
                "paperdraw_reference",
                REFERENCE_FIELDS,
                strict,
            )?),
            None => default_reference.clone(),
        };
        if let Some(attr) = ref_attr {
            op = op.with_attr("reference", attr);
        }
        builder.emit(op, "paperdraw.artist", item, false)?;
    }

    // 8. Proofreading.
    for (idx, item) in collect_single_or_plural(root, "proofread", "proofreads")?
        .into_iter()
        .enumerate()
    {
        check_allowed(item, "proofread", PROOFREAD_KEYS, strict)?;
        let id = opt_str_field(item, "id")?
            .map(str::to_string)
            .unwrap_or_else(|| format!("proofread:{idx}"));
        let proof_node = req_field(item, "proofread", "paperdraw.proofread")?;
        let proof = typed_struct(proof_node, "paperdraw_proofread", PROOFREAD_FIELDS, strict)?;
        let (figure_vid, table_vid) = resolve_targets(&builder, item, "paperdraw.proofread")?;
        let mut op = Operation::new("paperdraw.proofread")
            .with_attr("id", Attr::str(id))
            .with_attr("proofread", proof);
        if let Some(fig) = figure_vid {
            op = op.with_operand(fig, Type::new("paperdraw.figure"));
        }
        if let Some(table) = table_vid {
            op = op.with_operand(table, Type::new("paperdraw.table"));
        }
        builder.emit(op, "paperdraw.proofread", item, false)?;
    }

    // 9. Installation.
    for (idx, item) in collect_single_or_plural(root, "install", "installs")?
        .into_iter()
        .enumerate()
    {
        check_allowed(item, "install", INSTALL_KEYS, strict)?;
        let id = opt_str_field(item, "id")?
            .map(str::to_string)
            .unwrap_or_else(|| format!("install:{idx}"));
        let install_node = req_field(item, "install", "paperdraw.install")?;
        let install = typed_struct(install_node, "paperdraw_install", INSTALL_FIELDS, strict)?;
        let (figure_vid, table_vid) = resolve_targets(&builder, item, "paperdraw.install")?;
        let mut op = Operation::new("paperdraw.install")
            .with_attr("id", Attr::str(id))
            .with_attr("install", install);
        if let Some(fig) = figure_vid {
            op = op.with_operand(fig, Type::new("paperdraw.figure"));
        }
        if let Some(table) = table_vid {
            op = op.with_operand(table, Type::new("paperdraw.table"));
        }
        if let Some(latex) = field(item, "latex_source") {
            let attr = typed_struct(latex, "paperdraw_latex_source", LATEX_FIELDS, strict)?;
            op = op.with_attr("latex_source", attr);
        }
        builder.emit(op, "paperdraw.install", item, false)?;
    }

    if builder.ops.is_empty() {
        return Err(node_err(
            root,
            "PaperDraw input contains no plan/figure/table/preference/reference operations",
        ));
    }
    let module = Module::new(builder.ops);
    verify_at_boundary(&module).map_err(|errors| {
        let details = errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ");
        FrontendError::new(
            FRONTEND_ID,
            format!("paperdraw frontend produced invalid Drawing IR: {details}"),
        )
    })?;
    Ok(module)
}

fn resolve_targets(
    builder: &Builder<'_>,
    item: &Node,
    what: &str,
) -> Result<(Option<ValueId>, Option<ValueId>), FrontendError> {
    let figure_id = opt_str_field(item, "figure_id")?;
    let table_id = opt_str_field(item, "table_id")?;
    let figure_vid = match figure_id {
        Some(id) => match builder.figure_order.iter().find(|(k, _)| k == id) {
            Some((_, vid)) => Some(*vid),
            None => {
                return Err(node_err(
                    item,
                    format!("{what} references unknown figure_id '{id}'"),
                ));
            }
        },
        None => None,
    };
    let table_vid = match table_id {
        Some(id) => match builder.table_order.iter().find(|(k, _)| k == id) {
            Some((_, vid)) => Some(*vid),
            None => {
                return Err(node_err(
                    item,
                    format!("{what} references unknown table_id '{id}'"),
                ));
            }
        },
        None => None,
    };
    let (figure_vid, table_vid) = if figure_id.is_none() && table_id.is_none() {
        (builder.figure_order.first().map(|(_, vid)| *vid), None)
    } else {
        (figure_vid, table_vid)
    };
    if table_vid.is_some() && figure_vid.is_none() {
        return Err(node_err(
            item,
            format!(
                "{what} with table_id requires a matching figure_id (schema ports order figure before table)"
            ),
        ));
    }
    Ok((figure_vid, table_vid))
}

// ---------------------------------------------------------------------------
// Lowering: paperdraw.* -> DiagramIR
// ---------------------------------------------------------------------------

fn attr_str<'a>(attrs: &'a BTreeMap<String, Attr>, key: &str) -> Option<&'a str> {
    match attrs.get(key) {
        Some(Attr::Str(s)) => Some(s.as_str()),
        _ => None,
    }
}

fn attr_dict<'a>(
    attrs: &'a BTreeMap<String, Attr>,
    key: &str,
) -> Option<&'a BTreeMap<String, Attr>> {
    match attrs.get(key) {
        Some(Attr::Dict(map)) => Some(map),
        _ => None,
    }
}

fn verify_paperdraw_module(module: &Module) -> Result<(), FrontendError> {
    verify_at_boundary(module).map_err(|errors| {
        let details = errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ");
        FrontendError::new(
            FRONTEND_ID,
            format!("invalid PaperDraw Drawing IR: {details}"),
        )
    })
}

fn attr_to_text(attr: &Attr) -> String {
    match attr {
        Attr::Unit => String::new(),
        Attr::Bool(b) => b.to_string(),
        Attr::Int(i) => i.to_string(),
        Attr::Float(f) => format_num(*f),
        Attr::Str(s) => s.clone(),
        Attr::Bytes(b) => String::from_utf8_lossy(b).into_owned(),
        Attr::Type(t) => t.name().to_string(),
        Attr::Array(items) => items
            .iter()
            .map(attr_to_text)
            .collect::<Vec<_>>()
            .join(" | "),
        Attr::Dict(map) => map
            .iter()
            .map(|(k, v)| format!("{k}={}", attr_to_text(v)))
            .collect::<Vec<_>>()
            .join(", "),
    }
}

fn attr_array_strings(attrs: &BTreeMap<String, Attr>, key: &str) -> Vec<String> {
    match attrs.get(key) {
        Some(Attr::Array(items)) => items.iter().map(attr_to_text).collect(),
        _ => Vec::new(),
    }
}

fn format_num(value: f64) -> String {
    if !value.is_finite() {
        return "0".to_string();
    }
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        let s = format!("{value:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

struct PlanCard {
    id: String,
    lines: Vec<String>,
}

struct FigureNodeSpec {
    id: String,
    label: String,
    shape: Option<String>,
}

struct FigureEdgeSpec {
    from: String,
    to: String,
    label: Option<String>,
}

struct FigureSpec {
    id: String,
    kind: String,
    nodes: Vec<FigureNodeSpec>,
    edges: Vec<FigureEdgeSpec>,
}

struct TableSpec {
    id: String,
    columns: Vec<String>,
    rows: Vec<Vec<String>>,
    caption: Option<String>,
    notes: Option<String>,
}

fn collect_plan_card(op: &Operation) -> Result<PlanCard, FrontendError> {
    let plan_id = attr_str(&op.attrs, "id")
        .ok_or_else(|| FrontendError::new(FRONTEND_ID, "paperdraw.plan missing id"))?
        .to_string();
    let plan = attr_dict(&op.attrs, "plan")
        .ok_or_else(|| FrontendError::new(FRONTEND_ID, "paperdraw.plan missing plan attribute"))?;
    let mut lines = vec![format!("PaperDraw plan: {plan_id}")];
    for key in ["conclusion", "figure_type", "layout_width", "palette"] {
        if let Some(value) = attr_str(plan, key) {
            lines.push(format!("{key}: {value}"));
        }
    }
    Ok(PlanCard { id: plan_id, lines })
}

fn collect_figure_spec(op: &Operation) -> Result<FigureSpec, FrontendError> {
    let id = attr_str(&op.attrs, "id")
        .ok_or_else(|| FrontendError::new(FRONTEND_ID, "paperdraw.figure missing id"))?
        .to_string();
    let kind = attr_str(&op.attrs, "kind")
        .unwrap_or("experiment")
        .to_string();
    let figure_plan = attr_dict(&op.attrs, "figure_plan");
    let content = attr_dict(&op.attrs, "content");
    let mut nodes = Vec::new();
    if let Some(content) = content
        && let Some(Attr::Array(items)) = content.get("nodes")
    {
        for (idx, item) in items.iter().enumerate() {
            match item {
                Attr::Dict(map) => {
                    let node_id = attr_str(map, "id")
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("n{idx}"));
                    let label = attr_str(map, "label")
                        .map(str::to_string)
                        .unwrap_or_else(|| node_id.clone());
                    let shape = attr_str(map, "shape").map(str::to_string);
                    nodes.push(FigureNodeSpec {
                        id: node_id,
                        label,
                        shape,
                    });
                }
                other => {
                    let label = attr_to_text(other);
                    nodes.push(FigureNodeSpec {
                        id: format!("n{idx}"),
                        label,
                        shape: None,
                    });
                }
            }
        }
    }
    if nodes.is_empty()
        && let Some(plan) = figure_plan
    {
        for (idx, label) in attr_array_strings(plan, "labels").into_iter().enumerate() {
            nodes.push(FigureNodeSpec {
                id: format!("n{idx}"),
                label,
                shape: None,
            });
        }
    }
    if nodes.is_empty() {
        let label = figure_plan
            .and_then(|plan| attr_str(plan, "content"))
            .or_else(|| content.and_then(|c| attr_str(c, "caption")))
            .unwrap_or(&id)
            .to_string();
        nodes.push(FigureNodeSpec {
            id: "n0".to_string(),
            label,
            shape: None,
        });
    }
    let node_lookup = |name: &str| -> Option<String> {
        nodes
            .iter()
            .find(|n| n.id == name)
            .or_else(|| nodes.iter().find(|n| n.label == name))
            .map(|n| n.id.clone())
    };
    let mut edges = Vec::new();
    if let Some(content) = content
        && let Some(Attr::Array(items)) = content.get("edges")
    {
        for item in items {
            let (from_raw, to_raw, label) = match item {
                Attr::Dict(map) => (
                    attr_str(map, "from")
                        .or_else(|| attr_str(map, "source"))
                        .unwrap_or("")
                        .to_string(),
                    attr_str(map, "to")
                        .or_else(|| attr_str(map, "target"))
                        .unwrap_or("")
                        .to_string(),
                    attr_str(map, "label").map(str::to_string),
                ),
                other => {
                    let text = attr_to_text(other);
                    let (arrow, label) = match text.split_once(':') {
                        Some((a, l)) => (a.trim().to_string(), Some(l.trim().to_string())),
                        None => (text.trim().to_string(), None),
                    };
                    let Some((from, to)) = arrow.split_once("->") else {
                        return Err(FrontendError::new(
                            FRONTEND_ID,
                            format!("figure '{id}' edge '{text}' is not '<from> -> <to>'"),
                        ));
                    };
                    (
                        from.trim().to_string(),
                        to.trim().to_string(),
                        label.filter(|l| !l.is_empty()),
                    )
                }
            };
            let Some(from) = node_lookup(&from_raw) else {
                return Err(FrontendError::new(
                    FRONTEND_ID,
                    format!("figure '{id}' edge references unknown node '{from_raw}'"),
                ));
            };
            let Some(to) = node_lookup(&to_raw) else {
                return Err(FrontendError::new(
                    FRONTEND_ID,
                    format!("figure '{id}' edge references unknown node '{to_raw}'"),
                ));
            };
            edges.push(FigureEdgeSpec { from, to, label });
        }
    }
    if edges.is_empty() && nodes.len() > 1 {
        for pair in nodes.windows(2) {
            edges.push(FigureEdgeSpec {
                from: pair[0].id.clone(),
                to: pair[1].id.clone(),
                label: None,
            });
        }
    }
    Ok(FigureSpec {
        id,
        kind,
        nodes,
        edges,
    })
}

fn cells_from_rows(rows: &[Attr]) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    for row in rows {
        match row {
            Attr::Array(cells) => out.push(cells.iter().map(attr_to_text).collect()),
            Attr::Str(s) => out.push(s.split('|').map(|c| c.trim().to_string()).collect()),
            other => out.push(vec![attr_to_text(other)]),
        }
    }
    out
}

fn collect_table_spec(op: &Operation) -> Result<TableSpec, FrontendError> {
    let id = attr_str(&op.attrs, "id")
        .ok_or_else(|| FrontendError::new(FRONTEND_ID, "paperdraw.table missing id"))?
        .to_string();
    let table_plan = attr_dict(&op.attrs, "table_plan")
        .ok_or_else(|| FrontendError::new(FRONTEND_ID, "paperdraw.table missing table_plan"))?;
    let columns = attr_array_strings(table_plan, "columns");
    let caption = attr_str(table_plan, "caption").map(str::to_string);
    let notes = attr_str(table_plan, "notes").map(str::to_string);
    let content = attr_dict(&op.attrs, "content");
    let rows = if let Some(cells) = content.and_then(|c| c.get("cells")).and_then(|v| match v {
        Attr::Array(items) => Some(items.as_slice()),
        _ => None,
    }) {
        cells_from_rows(cells)
    } else if let Some(rows_attr) = table_plan.get("rows") {
        match rows_attr {
            Attr::Array(items) => cells_from_rows(items),
            _ => Vec::new(),
        }
    } else {
        Vec::new()
    };
    let col_count = columns
        .len()
        .max(rows.iter().map(Vec::len).max().unwrap_or(0));
    let columns = if columns.is_empty() {
        (0..col_count).map(|i| format!("c{}", i + 1)).collect()
    } else {
        columns
    };
    let mut normalized_rows = Vec::with_capacity(rows.len());
    for mut row in rows {
        row.resize(columns.len().max(col_count), String::new());
        normalized_rows.push(row);
    }
    Ok(TableSpec {
        id,
        columns,
        rows: normalized_rows,
        caption,
        notes,
    })
}

fn plan_summary_text(card: &PlanCard) -> String {
    card.lines.join("\n")
}

/// Lower a verified paperdraw.* module into shared DiagramIR
/// (diagram.document kind paperdraw with diagram.text plan summaries,
/// diagram.node/diagram.edge figure graphs and diagram.table tables).
pub fn lower_paperdraw_to_diagram(module: &Module) -> Result<Module, FrontendError> {
    verify_paperdraw_module(module)?;
    let mut inner_ops: Vec<Operation> = Vec::new();
    let mut next: ValueId = 1;
    {
        let mut push_inner = |op: Operation, ty: &str, next: &mut ValueId| -> ValueId {
            let vid = *next;
            *next += 1;
            let mut op = op;
            op.results.push((vid, Type::new(ty)));
            inner_ops.push(op);
            vid
        };

        let page_op = Operation::new("diagram.page")
            .with_attr("id", Attr::str("page:0"))
            .with_attr("document_id", Attr::str("paperdraw-document"))
            .with_attr(
                "canvas",
                Attr::dict([
                    ("width", Attr::float(960.0)),
                    ("height", Attr::float(640.0)),
                    ("unit", Attr::str("px")),
                    ("viewBox", Attr::str("0 0 960 640")),
                ]),
            );
        let _ = push_inner(page_op, "diagram.page", &mut next);

        for op in &module.ops {
            match op.name.as_str() {
                "paperdraw.plan" => {
                    let card = collect_plan_card(op)?;
                    let text = Operation::new("diagram.text")
                        .with_attr("page_id", Attr::str("page:0"))
                        .with_attr("id", Attr::str(format!("{}:summary", card.id)))
                        .with_attr("text_kind", Attr::str("plain"))
                        .with_attr("content", Attr::str(plan_summary_text(&card)));
                    let _ = push_inner(text, "diagram.text", &mut next);
                }
                "paperdraw.figure" => {
                    let fig = collect_figure_spec(op)?;
                    let mut node_vids: BTreeMap<String, (ValueId, String)> = BTreeMap::new();
                    for node in &fig.nodes {
                        let full_id = format!("{}:node:{}", fig.id, node.id);
                        let mut body = BTreeMap::new();
                        body.insert("paperdraw_figure".to_string(), Attr::str(fig.id.clone()));
                        body.insert("paperdraw_kind".to_string(), Attr::str(fig.kind.clone()));
                        body.insert("paperdraw_node".to_string(), Attr::str(node.id.clone()));
                        let mut node_op = Operation::new("diagram.node")
                            .with_attr("page_id", Attr::str("page:0"))
                            .with_attr("id", Attr::str(full_id.clone()))
                            .with_attr("label", Attr::str(node.label.clone()))
                            .with_attr("body", Attr::Dict(body));
                        if let Some(shape) = &node.shape {
                            node_op = node_op.with_attr("shape", Attr::str(shape.clone()));
                        }
                        let vid = push_inner(node_op, "diagram.node", &mut next);
                        node_vids.insert(node.id.clone(), (vid, full_id));
                    }
                    for (idx, edge) in fig.edges.iter().enumerate() {
                        let Some((from_vid, _)) = node_vids.get(&edge.from) else {
                            continue;
                        };
                        let Some((to_vid, _)) = node_vids.get(&edge.to) else {
                            continue;
                        };
                        let mut body = BTreeMap::new();
                        body.insert("paperdraw_figure".to_string(), Attr::str(fig.id.clone()));
                        body.insert("paperdraw_kind".to_string(), Attr::str(fig.kind.clone()));
                        let mut edge_op = Operation::new("diagram.edge")
                            .with_attr("page_id", Attr::str("page:0"))
                            .with_attr("id", Attr::str(format!("{}:edge:{idx}", fig.id)))
                            .with_attr("body", Attr::Dict(body))
                            .with_operand(*from_vid, Type::new("diagram.node"))
                            .with_operand(*to_vid, Type::new("diagram.node"));
                        if let Some(label) = &edge.label {
                            edge_op = edge_op.with_attr("label", Attr::str(label.clone()));
                        }
                        let _ = push_inner(edge_op, "diagram.edge", &mut next);
                    }
                }
                "paperdraw.table" => {
                    let table = collect_table_spec(op)?;
                    let mut table_attr = BTreeMap::new();
                    table_attr.insert(
                        "columns".to_string(),
                        Attr::Array(table.columns.iter().map(|c| Attr::str(c.clone())).collect()),
                    );
                    table_attr.insert(
                        "rows".to_string(),
                        Attr::Array(
                            table
                                .rows
                                .iter()
                                .map(|row| {
                                    Attr::Array(row.iter().map(|c| Attr::str(c.clone())).collect())
                                })
                                .collect(),
                        ),
                    );
                    table_attr.insert("header".to_string(), Attr::bool(!table.columns.is_empty()));
                    if let Some(caption) = &table.caption {
                        table_attr.insert("caption".to_string(), Attr::str(caption.clone()));
                    }
                    if let Some(notes) = &table.notes {
                        table_attr.insert("notes".to_string(), Attr::str(notes.clone()));
                    }
                    let table_op = Operation::new("diagram.table")
                        .with_attr("page_id", Attr::str("page:0"))
                        .with_attr("id", Attr::str(table.id.clone()))
                        .with_attr("table", Attr::Dict(table_attr));
                    let _ = push_inner(table_op, "diagram.table", &mut next);
                }
                _ => {}
            }
        }
    }
    if inner_ops.len() <= 1 {
        return Err(FrontendError::new(
            FRONTEND_ID,
            "PaperDraw module has no plan, figure or table to lower to DiagramIR",
        ));
    }
    let mut document = Operation::new("diagram.document")
        .with_attr("kind", Attr::str("paperdraw"))
        .with_attr("name", Attr::str("paperdraw"))
        .with_attr("source_frontend", Attr::str("paperdraw"))
        .with_region(inner_ops);
    document.results.push((0, Type::new("diagram.document")));
    let diagram = Module::new(vec![document]);
    verify_at_boundary(&diagram).map_err(|errors| {
        let details = errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ");
        FrontendError::new(
            FRONTEND_ID,
            format!("lower_paperdraw_to_diagram produced invalid IR: {details}"),
        )
    })?;
    Ok(diagram)
}

// ---------------------------------------------------------------------------
// Lowering: paperdraw.* -> DrawIR -> SVG
// ---------------------------------------------------------------------------

struct DrawBuilder {
    next: ValueId,
    children: Vec<Operation>,
}

impl DrawBuilder {
    fn new() -> Self {
        DrawBuilder {
            next: 0,
            children: Vec::new(),
        }
    }

    fn push(&mut self, mut op: Operation, ty: &str) -> ValueId {
        let vid = self.next;
        self.next += 1;
        op.results.push((vid, Type::new(ty)));
        self.children.push(op);
        vid
    }

    fn shape(&mut self, id: String, x: f64, y: f64, w: f64, h: f64, fill: &str) {
        let op = Operation::new("draw.shape")
            .with_attr("id", Attr::str(id))
            .with_attr(
                "geometry",
                Attr::dict([
                    ("shape", Attr::str("rect")),
                    ("x", Attr::float(x)),
                    ("y", Attr::float(y)),
                    ("width", Attr::float(w)),
                    ("height", Attr::float(h)),
                ]),
            )
            .with_attr(
                "fill",
                Attr::dict([("kind", Attr::str("solid")), ("color", Attr::str(fill))]),
            )
            .with_attr(
                "stroke",
                Attr::dict([("color", Attr::str("#333333")), ("width", Attr::float(1.0))]),
            );
        let _ = self.push(op, "draw.shape");
    }

    fn text(
        &mut self,
        id: String,
        x: f64,
        y: f64,
        lines: &[String],
        anchor: &str,
        size: f64,
        color: &str,
    ) {
        if lines.is_empty() {
            return;
        }
        let op = Operation::new("draw.text")
            .with_attr("id", Attr::str(id))
            .with_attr(
                "text_layout",
                Attr::dict([
                    (
                        "lines",
                        Attr::Array(
                            lines
                                .iter()
                                .map(|l| Attr::dict([("text", Attr::str(l.clone()))]))
                                .collect(),
                        ),
                    ),
                    ("x", Attr::float(x)),
                    ("y", Attr::float(y)),
                    ("size", Attr::float(size)),
                    ("anchor", Attr::str(anchor)),
                    ("color", Attr::str(color)),
                ]),
            );
        let _ = self.push(op, "draw.text");
    }

    fn connector(&mut self, id: String, x1: f64, y1: f64, x2: f64, y2: f64) {
        let op = Operation::new("draw.connector")
            .with_attr("id", Attr::str(id))
            .with_attr(
                "source_anchor",
                Attr::dict([("x", Attr::float(x1)), ("y", Attr::float(y1))]),
            )
            .with_attr(
                "target_anchor",
                Attr::dict([("x", Attr::float(x2)), ("y", Attr::float(y2))]),
            )
            .with_attr(
                "stroke",
                Attr::dict([("color", Attr::str("#333333")), ("width", Attr::float(1.0))]),
            );
        let _ = self.push(op, "draw.connector");
    }
}

/// Lower a verified paperdraw.* module into a verified DrawIR draw.scene.
pub fn lower_paperdraw_to_draw(module: &Module) -> Result<Module, FrontendError> {
    verify_paperdraw_module(module)?;
    let mut plans = Vec::new();
    let mut figures = Vec::new();
    let mut tables = Vec::new();
    for op in &module.ops {
        match op.name.as_str() {
            "paperdraw.plan" => plans.push(collect_plan_card(op)?),
            "paperdraw.figure" => figures.push(collect_figure_spec(op)?),
            "paperdraw.table" => tables.push(collect_table_spec(op)?),
            _ => {}
        }
    }
    if plans.is_empty() && figures.is_empty() && tables.is_empty() {
        return Err(FrontendError::new(
            FRONTEND_ID,
            "PaperDraw module has no plan, figure or table to lower to DrawIR",
        ));
    }
    let margin = 24.0;
    let gap = 28.0;
    let mut cursor_y = margin;
    let mut max_right = 640.0f64;
    let mut draw = DrawBuilder::new();
    let mut seq = 0usize;
    let next_id = |prefix: &str, seq: &mut usize| -> String {
        let id = format!("{prefix}-{}", *seq);
        *seq += 1;
        id
    };

    for card in &plans {
        let width = 520.0f64;
        let line_h = 18.0f64;
        let height = 24.0 + card.lines.len() as f64 * line_h;
        let x = margin;
        let y = cursor_y;
        let shape_id = next_id("pd-plan-shape", &mut seq);
        draw.shape(shape_id, x, y, width, height, "#f7f7f7");
        let text_id = next_id("pd-plan-text", &mut seq);
        draw.text(
            text_id,
            x + 12.0,
            y + 22.0,
            &card.lines,
            "start",
            12.0,
            "#111111",
        );
        max_right = max_right.max(x + width);
        cursor_y += height + gap;
    }

    for fig in &figures {
        let n = fig.nodes.len().max(1);
        let cols = if n <= 4 {
            n
        } else {
            (n as f64).sqrt().ceil() as usize
        };
        let rows = n.div_ceil(cols.max(1));
        let node_w = 150.0f64;
        let node_h = 48.0f64;
        let gap_x = 50.0f64;
        let gap_y = 50.0f64;
        let base_x = margin;
        let base_y = cursor_y;
        let mut centers: BTreeMap<String, (f64, f64)> = BTreeMap::new();
        for (index, node) in fig.nodes.iter().enumerate() {
            let col = index % cols.max(1);
            let row = index / cols.max(1);
            let x = base_x + col as f64 * (node_w + gap_x);
            let y = base_y + row as f64 * (node_h + gap_y);
            let shape_id = next_id("pd-fig-shape", &mut seq);
            draw.shape(shape_id, x, y, node_w, node_h, "#ffffff");
            let label_lines: Vec<String> = node.label.lines().map(str::to_string).collect();
            let text_id = next_id("pd-fig-text", &mut seq);
            draw.text(
                text_id,
                x + node_w / 2.0,
                y + node_h / 2.0 + 4.0,
                &label_lines,
                "middle",
                12.0,
                "#111111",
            );
            centers.insert(node.id.clone(), (x + node_w / 2.0, y + node_h / 2.0));
        }
        let fig_w = cols as f64 * node_w + (cols.saturating_sub(1)) as f64 * gap_x;
        let fig_h = rows as f64 * node_h + (rows.saturating_sub(1)) as f64 * gap_y;
        for edge in &fig.edges {
            let (Some(&(x1, y1)), Some(&(x2, y2))) =
                (centers.get(&edge.from), centers.get(&edge.to))
            else {
                continue;
            };
            let (x2, y2) = if edge.from == edge.to {
                (x2, y2 - 6.0)
            } else {
                (x2, y2)
            };
            let conn_id = next_id("pd-fig-conn", &mut seq);
            draw.connector(conn_id, x1, y1, x2, y2);
            if let Some(label) = &edge.label
                && !label.is_empty()
            {
                let text_id = next_id("pd-fig-edge-text", &mut seq);
                draw.text(
                    text_id,
                    (x1 + x2) / 2.0,
                    (y1 + y2) / 2.0 - 4.0,
                    std::slice::from_ref(label),
                    "middle",
                    10.0,
                    "#444444",
                );
            }
        }
        max_right = max_right.max(base_x + fig_w);
        cursor_y += fig_h + gap;
    }

    let table_metrics = MemoizedMetrics::new(GraphvizTextMetrics);
    let table_font = FontSpec::new(DEFAULT_FONT_FAMILY, 12.0, false, false)
        .expect("paperdraw table font spec is valid");
    let table_cell_width = |cell: &str| -> f64 {
        (table_metrics.measure(cell, &table_font).width + 24.0).clamp(80.0, 240.0)
    };

    for table in &tables {
        let ncols = table
            .columns
            .len()
            .max(table.rows.iter().map(Vec::len).max().unwrap_or(0))
            .max(1);
        let mut col_w = vec![120.0f64; ncols];
        for (idx, cell) in table.columns.iter().enumerate() {
            if idx < ncols {
                let needed = table_cell_width(cell);
                if needed > col_w[idx] {
                    col_w[idx] = needed;
                }
            }
        }
        for row in &table.rows {
            for (idx, cell) in row.iter().enumerate() {
                if idx < ncols {
                    let needed = table_cell_width(cell);
                    if needed > col_w[idx] {
                        col_w[idx] = needed;
                    }
                }
            }
        }
        let total_w: f64 = col_w.iter().sum();
        let row_h = 30.0f64;
        if let Some(caption) = &table.caption {
            let text_id = next_id("pd-table-caption", &mut seq);
            draw.text(
                text_id,
                margin,
                cursor_y + 14.0,
                std::slice::from_ref(caption),
                "start",
                12.0,
                "#111111",
            );
            cursor_y += 22.0;
        }
        let table_top = cursor_y;
        let mut visual_rows: Vec<(Vec<String>, bool)> = Vec::new();
        if !table.columns.is_empty() {
            visual_rows.push((table.columns.clone(), true));
        }
        for row in &table.rows {
            let mut padded = row.clone();
            padded.resize(ncols, String::new());
            visual_rows.push((padded, false));
        }
        for (r, (cells, header)) in visual_rows.iter().enumerate() {
            let y = table_top + r as f64 * row_h;
            let mut x = margin;
            for c in 0..ncols {
                let w = col_w[c];
                let shape_id = next_id("pd-table-cell", &mut seq);
                let fill = if *header { "#eef2f7" } else { "#ffffff" };
                draw.shape(shape_id, x, y, w, row_h, fill);
                let cell = cells.get(c).cloned().unwrap_or_default();
                if !cell.is_empty() {
                    let text_id = next_id("pd-table-text", &mut seq);
                    draw.text(
                        text_id,
                        x + w / 2.0,
                        y + row_h / 2.0 + 4.0,
                        &[cell],
                        "middle",
                        12.0,
                        "#111111",
                    );
                }
                x += w;
            }
        }
        let table_h = visual_rows.len() as f64 * row_h;
        if let Some(notes) = &table.notes {
            let text_id = next_id("pd-table-notes", &mut seq);
            draw.text(
                text_id,
                margin,
                table_top + table_h + 16.0,
                std::slice::from_ref(notes),
                "start",
                10.0,
                "#444444",
            );
            cursor_y = table_top + table_h + 22.0;
        } else {
            cursor_y = table_top + table_h;
        }
        max_right = max_right.max(margin + total_w);
        cursor_y += gap;
    }

    if draw.children.is_empty() {
        return Err(FrontendError::new(
            FRONTEND_ID,
            "PaperDraw module produced no DrawIR primitives",
        ));
    }
    let width = (max_right + margin).max(640.0);
    let height = (cursor_y - gap + margin).max(240.0);
    let scene_id = draw.next;
    let mut scene = Operation::new("draw.scene")
        .with_attr("id", Attr::str("paperdraw-scene"))
        .with_attr(
            "canvas",
            Attr::dict([
                ("width", Attr::float(width)),
                ("height", Attr::float(height)),
                ("unit", Attr::str("px")),
                (
                    "viewBox",
                    Attr::str(format!("0 0 {} {}", format_num(width), format_num(height))),
                ),
            ]),
        )
        .with_region(draw.children);
    scene.results.push((scene_id, Type::new("draw.scene")));
    let scene_module = Module::new(vec![scene]);
    verify_at_boundary(&scene_module).map_err(|errors| {
        let details = errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ");
        FrontendError::new(
            FRONTEND_ID,
            format!("lower_paperdraw_to_draw produced invalid DrawIR: {details}"),
        )
    })?;
    Ok(scene_module)
}

/// Alias matching the PlantUML materializer naming.
pub fn materialize_draw_module(module: &Module) -> Result<Module, FrontendError> {
    lower_paperdraw_to_draw(module)
}

/// Render a verified DrawIR scene to SVG through drawing_ir::render_svg.
pub fn render_draw_svg(draw: &Module) -> Result<String, FrontendError> {
    let bytes = render_svg(draw)
        .map_err(|err| FrontendError::new(FRONTEND_ID, format!("SVG render failed: {err}")))?;
    String::from_utf8(bytes)
        .map_err(|err| FrontendError::new(FRONTEND_ID, format!("SVG is not UTF-8: {err}")))
}

/// Lower a verified paperdraw.* module to DrawIR and render SVG via the
/// shared drawing_ir::render_svg backend.
pub fn render_paperdraw_svg(module: &Module) -> Result<String, FrontendError> {
    let draw = lower_paperdraw_to_draw(module)?;
    render_draw_svg(&draw)
}

/// Parse PaperDraw source, lower to verified DrawIR and render SVG.
pub fn parse_paperdraw_and_render_svg(source: &str) -> Result<String, FrontendError> {
    let module = parse_paperdraw_to_module(source)?;
    render_paperdraw_svg(&module)
}

/// Parse PaperDraw source directly into a verified DiagramIR module.
pub fn parse_paperdraw_to_diagram_module(source: &str) -> Result<Module, FrontendError> {
    let module = parse_paperdraw_to_module(source)?;
    lower_paperdraw_to_diagram(&module)
}

/// Parse PaperDraw source directly into a verified DrawIR scene module.
pub fn parse_paperdraw_to_draw_module(source: &str) -> Result<Module, FrontendError> {
    let module = parse_paperdraw_to_module(source)?;
    lower_paperdraw_to_draw(&module)
}
