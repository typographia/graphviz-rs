//! Real D2 TextFrontend (feature text-d2).
//!
//! Parses D2 source text into a verified Drawing IR module
//! (diagram.* dialect). The frontend is pure, zero-dependency and
//! deterministic: identical source always yields identical operation order,
//! ids and attributes.
//!
//! # Encoded D2 constructs
//!
//! - root properties: direction, layout, shape, width/height canvas
//! - containers: id: label { ... } and dotted x.y declarations become
//!   diagram.cluster (cluster_kind=container/group, body d2_key/d2_props/
//!   d2_shape), nested clusters carry parent_id
//! - nodes: key / key: label / key: label { shape, icon, style.*, class,
//!   width, height, tooltip, link, ... } become diagram.node with typed
//!   attrs shape/icon/size/style/body/sequence/metadata
//! - sql_table: shape=sql_table columns become node body d2_columns plus a
//!   typed d2.sql_table op (target node operand, columns/constraints)
//! - class shape: members become body d2_class_members plus a
//!   typed d2.class op (target node operand, members/name/key)
//! - images/icons: node.icon plus optional typed d2.image op
//! - connections: ->, <-, <->, --, <--, ->*, --* etc, chains a -> b -> c,
//!   labels after colon and modifier blocks (style/source-arrowhead/
//!   target-arrowhead/...): diagram.edge with edge_kind/relation_kind,
//!   label, body d2_arrow/d2_props, operands for node endpoints and
//!   operand endpoints for every edge (container endpoints use diagram.cluster
//!   operand because diagram.edge operands are element types only)
//! - sequence diagrams: root or nested shape=sequence_diagram; actors become
//!   diagram.node element_kind=actor, messages become diagram.edge
//!   edge_kind=message with sequence {kind: message, arrow, number, reply},
//!   and a typed d2.sequence op references participants/messages/cluster operands
//!   and messages
//! - vars and classes: top-level vars/classes maps with dollar-brace name
//!   substitution in labels, property values, class values and edge labels;
//!   class properties are applied to objects before explicit overrides and
//!   original class names are kept in body d2_classes
//! - strings/comments: # line comments, triple-quote block comments,
//!   double/single quoted strings, |md / |tag block strings (markdown
//!   emitted as diagram.text text_kind=markdown), arrays, unicode
//! - root metadata: vars/classes/direction/layout/shape/root props emitted
//!   as a typed d2.metadata op
//!
//! # Layout/render bridge
//!
//! materialize_draw_module lowers any parsed module through the shared
//! diagram -> layout -> draw pipeline with the D2 profile and renders through
//! drawing_ir::render_svg_str. d2_module_to_graph
//! lowers the verified DiagramIR to a cgraph Graph with profile=d2 and
//! layout_d2_module_with_engine dispatches it through the existing gvc layout
//! registry/profile (TALA, Grid, Sequence2, D2Ports, ... depending on the
//! compiled opt-in layout features); render_d2_module_with_engine renders
//! that laid-out graph through the existing rich SVG backend.
//!
//! # Known limitations
//!
//! - CSS/theme expansion, glob patterns, imports, spread (...), board
//!   layers/scenarios/steps, edge groups (a -> b)[0], and full expression
//!   substitution are rejected with structured FrontendError spans (edge
//!   groups/spread) or preserved only as metadata/body props rather than
//!   evaluated.
//! - sql_table/class members are represented by extension payloads and node
//!   body metadata, not as child diagram.node fields; nested children inside
//!   sql_table/class shapes are treated as columns/members (matching D2's
//!   restriction).
//! - The cgraph bridge skips edges whose endpoint is a container cluster
//!   because cgraph edges require node endpoints; such edges remain fully
//!   preserved in the Drawing IR (cluster endpoints carry cluster operands).
//! - D2 layout semantics beyond direction/grid/layout props are not fully
//!   replicated by the shared DrawIR materializer; use the cgraph bridge
//!   with a compiled layout engine for engine-backed layout.

#![allow(
    clippy::result_large_err,
    reason = "structured D2 IR frontend errors carry spans/context and only occur on the cold error path"
)]

use crate::cgraph::model::{AttrList, Edge, Graph, GraphKind};
use crate::gvc::{self, Engine};
use crate::render::svg::render_svg as render_cgraph_svg;
use drawing_ir::pass::{IrModulePass, IrPassManager, Pass, PassContext, PassError, Schedule};
use drawing_ir::{
    Attr, FrontendError, FrontendOptions, FrontendRegistry, Module, Operation, Span, TextFrontend,
    Type, ValueId, VerifiedModule, verify_at_boundary,
};
use std::collections::BTreeMap;

/// Canonical frontend id.
pub const FRONTEND_ID: &str = "d2";
/// Frontend aliases (fence/spelling variants).
pub const FRONTEND_ALIASES: &[&str] = &["d2lang", "d2-lang"];
/// IR dialect family.
pub const FRONTEND_DIALECT: &str = "diagram";
/// Layout compatibility profile emitted by the cgraph bridge.
pub const LAYOUT_PROFILE: &str = "d2";

/// D2 text -> Drawing IR frontend.
#[derive(Debug, Default, Clone, Copy)]
pub struct D2Frontend;

impl TextFrontend for D2Frontend {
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
        self.parse_verified(source, options)
            .map(VerifiedModule::into_module)
    }

    fn parse_verified(
        &self,
        source: &str,
        options: &FrontendOptions,
    ) -> Result<VerifiedModule<'static>, FrontendError> {
        parse_source(source, options)
    }
}

/// Register the D2 frontend in an existing registry (atomic; duplicate ids
/// or aliases return a structured error).
pub fn register_d2(registry: &mut FrontendRegistry) -> Result<(), FrontendError> {
    registry.register(Box::new(D2Frontend))
}

/// Convenience: a fresh registry containing only the D2 frontend.
pub fn d2_registry() -> FrontendRegistry {
    let mut reg = FrontendRegistry::new();
    let _ = reg.register(Box::new(D2Frontend));
    reg
}

/// Parse D2 source with default options into a verified Drawing IR module.
pub fn parse_d2_to_module(source: &str) -> Result<Module, FrontendError> {
    parse_source(source, &FrontendOptions::default()).map(VerifiedModule::into_module)
}

/// Parse D2 source with explicit options into a verified Drawing IR module.
pub fn parse_d2_to_module_with_options(
    source: &str,
    options: &FrontendOptions,
) -> Result<Module, FrontendError> {
    parse_source(source, options).map(VerifiedModule::into_module)
}

// ===========================================================================
// Parser
// ===========================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
enum ValueKind {
    Plain,
    DoubleQuoted,
    SingleQuoted,
    Block(String),
    Array,
}

#[derive(Clone, Debug)]
struct LabelValue {
    text: String,
    kind: ValueKind,
}

#[derive(Clone, Debug)]
struct AstSpread {
    target: String,
    line: u32,
    col: u32,
}

#[derive(Clone, Debug)]
struct AstEdgeGroup {
    segments: Vec<AstEdgeSegment>,
    edge_index: Option<String>,
    edge_key: Option<PathKey>,
    label: Option<LabelValue>,
    block: Option<AstBlock>,
}

#[derive(Clone, Debug)]
struct PathKey {
    segments: Vec<String>,
    quoted: bool,
}

impl PathKey {
    fn raw(&self) -> String {
        self.segments.join(".")
    }
}

#[derive(Clone, Debug)]
struct AstEntry {
    key: PathKey,
    label: Option<LabelValue>,
    block: Option<AstBlock>,
    line: u32,
    col: u32,
}

#[derive(Clone, Debug)]
struct AstEdgeSegment {
    from: PathKey,
    to: PathKey,
    arrow: String,
}

#[derive(Clone, Debug)]
struct AstEdge {
    segments: Vec<AstEdgeSegment>,
    label: Option<LabelValue>,
    block: Option<AstBlock>,
    line: u32,
    col: u32,
}

#[derive(Clone, Debug)]
enum Stmt {
    Entry(AstEntry),
    Edge(AstEdge),
    EdgeGroup(AstEdgeGroup),
    Spread(AstSpread),
}

#[derive(Clone, Debug, Default)]
struct AstBlock {
    stmts: Vec<Stmt>,
}

impl AstBlock {
    fn entries(&self) -> impl Iterator<Item = &AstEntry> {
        self.stmts.iter().filter_map(|stmt| match stmt {
            Stmt::Entry(entry) => Some(entry),
            Stmt::Edge(_) | Stmt::EdgeGroup(_) | Stmt::Spread(_) => None,
        })
    }

    fn has_structural_entries(&self) -> bool {
        self.stmts.iter().any(|stmt| match stmt {
            Stmt::Entry(entry) => {
                let raw = entry.key.raw();
                let is_local_map = !entry.key.quoted && (raw == "vars" || raw == "classes");
                if is_local_map {
                    return false;
                }
                !is_property_entry(entry)
            }
            Stmt::Edge(_) | Stmt::EdgeGroup(_) | Stmt::Spread(_) => true,
        })
    }
}

struct Parser<'a> {
    src: &'a str,
    pos: usize,
    line: u32,
    col: u32,
    depth: usize,
    in_edge_group: bool,
}

const MAX_NESTING: usize = 64;

impl<'a> Parser<'a> {
    fn new(src: &'a str) -> Self {
        Parser {
            src,
            pos: 0,
            line: 1,
            col: 1,
            depth: 0,
            in_edge_group: false,
        }
    }

    fn loc(&self) -> (u32, u32) {
        (self.line, self.col)
    }

    fn err_at(&self, line: u32, col: u32, msg: impl Into<String>) -> FrontendError {
        FrontendError::at(
            FRONTEND_ID,
            msg,
            Span {
                file: None,
                line,
                column: col,
            },
        )
    }

    fn err_here(&self, msg: impl Into<String>) -> FrontendError {
        self.err_at(self.line, self.col, msg)
    }

    fn at_eof(&self) -> bool {
        self.pos >= self.src.len()
    }

    fn peek(&self) -> Option<char> {
        self.src[self.pos..].chars().next()
    }

    fn starts_with(&self, s: &str) -> bool {
        self.src[self.pos..].starts_with(s)
    }

    fn bump(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.pos += ch.len_utf8();
        if ch == '\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(ch)
    }

    fn skip_hspace(&mut self) {
        while matches!(self.peek(), Some(' ' | '\t' | '\r')) {
            self.bump();
        }
    }

    fn skip_trivia(&mut self) -> Result<(), FrontendError> {
        loop {
            while matches!(self.peek(), Some(ch) if ch.is_whitespace()) {
                self.bump();
            }
            if self.peek() == Some('#') {
                while let Some(ch) = self.peek() {
                    if ch == '\n' {
                        break;
                    }
                    self.bump();
                }
                continue;
            }
            if self.starts_with("\"\"\"") {
                let (line, col) = self.loc();
                self.bump();
                self.bump();
                self.bump();
                let mut closed = false;
                while !self.at_eof() {
                    if self.starts_with("\"\"\"") {
                        self.bump();
                        self.bump();
                        self.bump();
                        closed = true;
                        break;
                    }
                    self.bump();
                }
                if !closed {
                    return Err(self.err_at(
                        line,
                        col,
                        "block comments must be terminated with triple double quote",
                    ));
                }
                continue;
            }
            break;
        }
        Ok(())
    }

    fn parse_file(&mut self) -> Result<AstBlock, FrontendError> {
        self.parse_block_contents(false, 1, 1)
    }

    fn parse_braced_block(&mut self) -> Result<AstBlock, FrontendError> {
        let (line, col) = self.loc();
        if self.depth >= MAX_NESTING {
            return Err(self.err_at(line, col, "nesting depth exceeds D2 frontend limit"));
        }
        if self.peek() != Some('{') {
            return Err(self.err_here("expected block opening brace"));
        }
        self.bump();
        self.depth += 1;
        let result = self.parse_block_contents(true, line, col);
        self.depth -= 1;
        result
    }

    fn parse_block_contents(
        &mut self,
        terminated: bool,
        open_line: u32,
        open_col: u32,
    ) -> Result<AstBlock, FrontendError> {
        let mut block = AstBlock::default();
        loop {
            self.skip_trivia()?;
            let Some(ch) = self.peek() else {
                if terminated {
                    return Err(self.err_at(
                        open_line,
                        open_col,
                        "unterminated block: expected closing brace",
                    ));
                }
                break;
            };
            match ch {
                ';' => {
                    self.bump();
                    continue;
                }
                '}' => {
                    if terminated {
                        self.bump();
                        break;
                    }
                    return Err(self.err_here("unexpected unmatched closing brace"));
                }
                '(' => {
                    let stmt = self.parse_edge_group_statement()?;
                    block.stmts.push(stmt);
                }
                '.' if self.starts_with("...") => {
                    let stmt = self.parse_spread_statement()?;
                    block.stmts.push(stmt);
                }
                _ => {
                    let stmt = self.parse_statement()?;
                    block.stmts.push(stmt);
                }
            }
        }
        Ok(block)
    }

    fn parse_statement(&mut self) -> Result<Stmt, FrontendError> {
        let (line, col) = self.loc();
        if self.peek() == Some('(') {
            return self.parse_edge_group_statement();
        }
        if self.starts_with("...") {
            return self.parse_spread_statement();
        }
        let key = self.parse_path_key()?;
        self.skip_hspace();
        if let Some(arrow) = self.try_parse_arrow() {
            return self.parse_edge_after_arrow(key, arrow, line, col);
        }
        match self.peek() {
            Some(':') => {
                self.bump();
                let (label, block) = self.parse_colon_value()?;
                Ok(Stmt::Entry(AstEntry {
                    key,
                    label,
                    block,
                    line,
                    col,
                }))
            }
            Some('{') => {
                let block = self.parse_braced_block()?;
                Ok(Stmt::Entry(AstEntry {
                    key,
                    label: None,
                    block: Some(block),
                    line,
                    col,
                }))
            }
            Some('\n' | ';' | '}' | '#' | '\r') | None => Ok(Stmt::Entry(AstEntry {
                key,
                label: None,
                block: None,
                line,
                col,
            })),
            Some(other) => {
                Err(self.err_here(format!("unexpected character '{other}' after D2 key")))
            }
        }
    }

    fn parse_spread_statement(&mut self) -> Result<Stmt, FrontendError> {
        let (line, col) = self.loc();
        self.bump();
        self.bump();
        self.bump();
        self.skip_hspace();
        let target = if self.starts_with("${") {
            self.bump();
            self.bump();
            let mut name = String::new();
            let mut closed = false;
            while let Some(ch) = self.peek() {
                if ch == '}' {
                    self.bump();
                    closed = true;
                    break;
                }
                if ch == '\n' || ch == '\r' {
                    break;
                }
                name.push(ch);
                self.bump();
            }
            if !closed {
                return Err(self.err_here("unterminated D2 spread substitution"));
            }
            let mut formatted = String::from("$");
            formatted.push('{');
            formatted.push_str(name.trim());
            formatted.push('}');
            formatted
        } else if self.peek() == Some('@') {
            self.bump();
            let mut path = String::new();
            while let Some(ch) = self.peek() {
                if ch == '\n' || ch == '\r' || ch == ';' || ch == '}' || ch == '#' {
                    break;
                }
                path.push(ch);
                self.bump();
            }
            format!("@{}", path.trim())
        } else {
            let key = self.parse_path_key()?;
            key.raw()
        };
        Ok(Stmt::Spread(AstSpread { target, line, col }))
    }

    fn parse_edge_group_statement(&mut self) -> Result<Stmt, FrontendError> {
        if self.peek() != Some('(') {
            return Err(self.err_here("expected '(' to start D2 edge group"));
        }
        self.bump();
        let old = self.in_edge_group;
        self.in_edge_group = true;
        let result = (|| -> Result<AstEdgeGroup, FrontendError> {
            self.skip_hspace();
            let mut segments = Vec::new();
            let mut src_key = self.parse_path_key()?;
            self.skip_hspace();
            let mut arrow = self
                .try_parse_arrow()
                .ok_or_else(|| self.err_here("expected arrow in D2 edge group"))?;
            loop {
                self.skip_hspace();
                if self.peek() == Some(')') || self.at_eof() {
                    break;
                }
                let dst_key = self.parse_path_key()?;
                segments.push(AstEdgeSegment {
                    from: src_key.clone(),
                    to: dst_key.clone(),
                    arrow: arrow.clone(),
                });
                src_key = dst_key;
                self.skip_hspace();
                if self.peek() == Some(')') {
                    break;
                }
                if let Some(next) = self.try_parse_arrow() {
                    arrow = next;
                    continue;
                }
                break;
            }
            if segments.is_empty() {
                return Err(self.err_here("D2 edge group requires at least one edge"));
            }
            self.skip_hspace();
            if self.peek() != Some(')') {
                return Err(self.err_here("expected ')' to close D2 edge group"));
            }
            self.bump();
            self.skip_hspace();
            let edge_index = if self.peek() == Some('[') {
                self.bump();
                let mut raw = String::new();
                let mut closed = false;
                while let Some(ch) = self.peek() {
                    if ch == ']' {
                        self.bump();
                        closed = true;
                        break;
                    }
                    if ch == '\n' || ch == '\r' {
                        break;
                    }
                    raw.push(ch);
                    self.bump();
                }
                if !closed {
                    return Err(self.err_here("unterminated D2 edge group index"));
                }
                Some(raw.trim().to_string())
            } else {
                None
            };
            self.skip_hspace();
            let edge_key = if self.peek() == Some('.') {
                self.bump();
                Some(self.parse_path_key()?)
            } else {
                None
            };
            self.skip_hspace();
            let (label, block) = match self.peek() {
                Some(':') => {
                    self.bump();
                    let (label, block) = self.parse_colon_value()?;
                    (label, block)
                }
                Some('{') => (None, Some(self.parse_braced_block()?)),
                _ => (None, None),
            };
            Ok(AstEdgeGroup {
                segments,
                edge_index,
                edge_key,
                label,
                block,
            })
        })();
        self.in_edge_group = old;
        result.map(Stmt::EdgeGroup)
    }

    fn parse_path_key(&mut self) -> Result<PathKey, FrontendError> {
        let mut segments = Vec::new();
        let mut quoted = false;
        loop {
            let (sl, sc) = self.loc();
            match self.peek() {
                Some('"') => {
                    self.bump();
                    let text = self.parse_double_quoted_body(sl, sc)?;
                    segments.push(text);
                    quoted = true;
                }
                Some('\'') => {
                    self.bump();
                    let text = self.parse_single_quoted_body(sl, sc)?;
                    segments.push(text);
                    quoted = true;
                }
                Some(_) => {
                    let mut raw = String::new();
                    while let Some(ch) = self.peek() {
                        if self.in_edge_group && ch == ')' {
                            break;
                        }
                        if matches!(
                            ch,
                            '\n' | '\r' | ';' | '#' | '{' | '}' | '[' | ']' | ':' | '.' | '<' | '>'
                        ) {
                            break;
                        }
                        if ch == '\\' {
                            self.bump();
                            if let Some(next) = self.peek() {
                                raw.push(decode_escape(next));
                                self.bump();
                            }
                            continue;
                        }
                        if ch == '-' {
                            let rest = &self.src[self.pos..];
                            if rest.starts_with("->")
                                || rest.starts_with("--")
                                || rest.starts_with("-*")
                            {
                                break;
                            }
                        }
                        raw.push(ch);
                        self.bump();
                    }
                    let trimmed = raw.trim().to_string();
                    if trimmed.is_empty() {
                        return Err(self.err_at(sl, sc, "expected D2 key or object name"));
                    }
                    segments.push(trimmed);
                }
                None => {
                    return Err(self.err_at(sl, sc, "expected D2 key or object name"));
                }
            }
            if self.peek() == Some('.') {
                self.bump();
                continue;
            }
            break;
        }
        if segments.is_empty() {
            let (line, col) = self.loc();
            return Err(self.err_at(line, col, "expected D2 key or object name"));
        }
        Ok(PathKey { segments, quoted })
    }

    fn try_parse_arrow(&mut self) -> Option<String> {
        let rest = &self.src[self.pos..];
        let bytes = rest.as_bytes();
        let mut i = 0usize;
        let mut has_tail = false;
        if matches!(bytes.get(i), Some(b'<') | Some(b'*')) {
            has_tail = true;
            i += 1;
        }
        let dash_start = i;
        while bytes.get(i) == Some(&b'-') {
            i += 1;
        }
        if i == dash_start {
            return None;
        }
        if !has_tail && i - dash_start == 1 && !matches!(bytes.get(i), Some(b'>') | Some(b'*')) {
            return None;
        }
        if matches!(bytes.get(i), Some(b'>') | Some(b'*')) {
            i += 1;
        }
        while bytes.get(i) == Some(&b'-') {
            i += 1;
        }
        let raw = rest[..i].to_string();
        for _ in 0..raw.chars().count() {
            self.bump();
        }
        Some(raw)
    }

    fn parse_edge_after_arrow(
        &mut self,
        first: PathKey,
        first_arrow: String,
        line: u32,
        col: u32,
    ) -> Result<Stmt, FrontendError> {
        let mut segments = Vec::new();
        let mut src_key = first;
        let mut arrow = first_arrow;
        loop {
            self.skip_hspace();
            if matches!(self.peek(), None | Some('\n' | '\r' | ';' | '}' | '#')) {
                return Err(self.err_here("D2 connection missing destination"));
            }
            if self.peek() == Some('(') {
                return Err(self.err_here("unsupported D2 edge group syntax in connection"));
            }
            let dst_key = self.parse_path_key()?;
            segments.push(AstEdgeSegment {
                from: src_key.clone(),
                to: dst_key.clone(),
                arrow: arrow.clone(),
            });
            src_key = dst_key;
            self.skip_hspace();
            if let Some(next) = self.try_parse_arrow() {
                arrow = next;
                continue;
            }
            break;
        }
        let mut label = None;
        let mut block = None;
        self.skip_hspace();
        if self.peek() == Some(':') {
            self.bump();
            self.skip_hspace();
            if self.peek() == Some('{') {
                block = Some(self.parse_braced_block()?);
            } else if matches!(self.peek(), None | Some('\n' | '\r' | ';' | '}' | '#')) {
                return Err(self.err_here("D2 connection missing label after colon"));
            } else {
                let value = self.parse_scalar_value()?;
                self.skip_hspace();
                if self.peek() == Some('{') {
                    block = Some(self.parse_braced_block()?);
                }
                label = Some(value);
            }
        } else if self.peek() == Some('{') {
            block = Some(self.parse_braced_block()?);
        }
        Ok(Stmt::Edge(AstEdge {
            segments,
            label,
            block,
            line,
            col,
        }))
    }

    fn parse_colon_value(
        &mut self,
    ) -> Result<(Option<LabelValue>, Option<AstBlock>), FrontendError> {
        let (cl, cc) = self.loc();
        self.skip_hspace();
        if matches!(self.peek(), None | Some('\n' | '\r' | ';' | '}' | '#')) {
            return Err(self.err_at(cl, cc, "missing value after colon"));
        }
        if self.peek() == Some('{') {
            let block = self.parse_braced_block()?;
            return Ok((None, Some(block)));
        }
        let value = self.parse_scalar_value()?;
        self.skip_hspace();
        let block = if self.peek() == Some('{') {
            Some(self.parse_braced_block()?)
        } else {
            None
        };
        Ok((Some(value), block))
    }

    fn parse_scalar_value(&mut self) -> Result<LabelValue, FrontendError> {
        let (vl, vc) = self.loc();
        match self.peek() {
            Some('"') => {
                self.bump();
                let text = self.parse_double_quoted_body(vl, vc)?;
                Ok(LabelValue {
                    text,
                    kind: ValueKind::DoubleQuoted,
                })
            }
            Some('\'') => {
                self.bump();
                let text = self.parse_single_quoted_body(vl, vc)?;
                Ok(LabelValue {
                    text,
                    kind: ValueKind::SingleQuoted,
                })
            }
            Some('|') => self.parse_block_string(vl, vc),
            Some('[') => self.parse_array_value(vl, vc),
            Some(_) => {
                let mut raw = String::new();
                while let Some(ch) = self.peek() {
                    if ch == '$' && self.src[self.pos..].starts_with("${") {
                        raw.push(ch);
                        self.bump();
                        if let Some(open) = self.peek() {
                            raw.push(open);
                            self.bump();
                        }
                        while let Some(inner) = self.peek() {
                            raw.push(inner);
                            self.bump();
                            if inner == '}' {
                                break;
                            }
                        }
                        continue;
                    }
                    if ch == '\\' {
                        self.bump();
                        match self.peek() {
                            Some('\n') => {
                                self.bump();
                                while matches!(self.peek(), Some(' ' | '\t' | '\r')) {
                                    self.bump();
                                }
                                if matches!(self.peek(), None | Some('\n')) {
                                    break;
                                }
                                continue;
                            }
                            Some(esc) => {
                                raw.push(decode_escape(esc));
                                self.bump();
                                continue;
                            }
                            None => {
                                raw.push('\\');
                                break;
                            }
                        }
                    }
                    if matches!(ch, '\n' | '\r' | ';' | '#' | '{' | '}' | '[' | ']') {
                        break;
                    }
                    raw.push(ch);
                    self.bump();
                }
                let text = raw.trim().to_string();
                if text.is_empty() {
                    return Err(self.err_at(vl, vc, "missing value after colon"));
                }
                Ok(LabelValue {
                    text,
                    kind: ValueKind::Plain,
                })
            }
            None => Err(self.err_at(vl, vc, "missing value after colon")),
        }
    }

    fn parse_double_quoted_body(
        &mut self,
        start_line: u32,
        start_col: u32,
    ) -> Result<String, FrontendError> {
        let mut out = String::new();
        loop {
            let Some(ch) = self.peek() else {
                return Err(self.err_at(
                    start_line,
                    start_col,
                    "double quoted string must be terminated with a quote",
                ));
            };
            if ch == '\n' || ch == '\r' {
                return Err(self.err_at(
                    start_line,
                    start_col,
                    "double quoted string must be terminated with a quote",
                ));
            }
            self.bump();
            if ch == '"' {
                return Ok(out);
            }
            if ch == '\\' {
                let Some(esc) = self.bump() else {
                    return Err(self.err_at(
                        start_line,
                        start_col,
                        "unfinished escape sequence in double quoted string",
                    ));
                };
                if esc == '\n' {
                    continue;
                }
                out.push(decode_escape(esc));
                continue;
            }
            out.push(ch);
        }
    }

    fn parse_single_quoted_body(
        &mut self,
        start_line: u32,
        start_col: u32,
    ) -> Result<String, FrontendError> {
        let mut out = String::new();
        loop {
            let Some(ch) = self.peek() else {
                return Err(self.err_at(
                    start_line,
                    start_col,
                    "single quoted string must be terminated with a quote",
                ));
            };
            if ch == '\n' || ch == '\r' {
                return Err(self.err_at(
                    start_line,
                    start_col,
                    "single quoted string must be terminated with a quote",
                ));
            }
            self.bump();
            if ch == '\'' {
                if self.peek() == Some('\'') {
                    self.bump();
                    out.push('\'');
                    continue;
                }
                return Ok(out);
            }
            if ch == '\\' && self.peek() == Some('\n') {
                self.bump();
                continue;
            }
            out.push(ch);
        }
    }

    fn parse_array_value(
        &mut self,
        start_line: u32,
        start_col: u32,
    ) -> Result<LabelValue, FrontendError> {
        self.bump();
        let mut depth = 1usize;
        let mut out = String::new();
        let mut in_quote: Option<char> = None;
        while let Some(ch) = self.peek() {
            self.bump();
            if let Some(q) = in_quote {
                out.push(ch);
                if ch == '\\' {
                    if let Some(next) = self.bump() {
                        out.push(next);
                    }
                } else if ch == q {
                    in_quote = None;
                }
                continue;
            }
            match ch {
                '"' | '\'' => {
                    in_quote = Some(ch);
                    out.push(ch);
                }
                '[' => {
                    depth += 1;
                    out.push(ch);
                }
                ']' => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(LabelValue {
                            text: out.trim().to_string(),
                            kind: ValueKind::Array,
                        });
                    }
                    out.push(ch);
                }
                _ => out.push(ch),
            }
        }
        Err(self.err_at(start_line, start_col, "unterminated D2 array value"))
    }

    fn parse_block_string(
        &mut self,
        start_line: u32,
        start_col: u32,
    ) -> Result<LabelValue, FrontendError> {
        let mut quote_count = 0usize;
        while self.peek() == Some('|') {
            self.bump();
            quote_count += 1;
        }
        let mut tag = String::new();
        while let Some(ch) = self.peek() {
            if ch.is_whitespace() {
                break;
            }
            tag.push(ch);
            self.bump();
        }
        if tag.is_empty() {
            tag = "md".to_string();
        }
        while let Some(ch) = self.peek() {
            if !ch.is_whitespace() {
                break;
            }
            self.bump();
            if ch == '\n' {
                break;
            }
        }
        let marker = "|".repeat(quote_count.max(1));
        let mut content = String::new();
        let mut closed = false;
        while !self.at_eof() {
            if self.starts_with(&marker) {
                for _ in 0..quote_count.max(1) {
                    self.bump();
                }
                closed = true;
                break;
            }
            if let Some(ch) = self.bump() {
                content.push(ch);
            }
        }
        if !closed {
            return Err(self.err_at(
                start_line,
                start_col,
                "block string must be terminated with pipe",
            ));
        }
        let value = trim_common_indent(&trim_space_after_last_newline(&content));
        Ok(LabelValue {
            text: value,
            kind: ValueKind::Block(tag),
        })
    }
}

fn decode_escape(ch: char) -> char {
    match ch {
        'n' => '\n',
        't' => '\t',
        'r' => '\r',
        '0' => '\0',
        '"' => '"',
        '\'' => '\'',
        '\\' => '\\',
        other => other,
    }
}

fn trim_space_after_last_newline(s: &str) -> String {
    if let Some(last_nl) = s.rfind('\n') {
        let last_line = &s[last_nl + 1..];
        let trimmed = last_line.trim_end();
        if trimmed.is_empty() {
            s[..last_nl].to_string()
        } else {
            format!("{}{}", &s[..last_nl + 1], trimmed)
        }
    } else {
        s.trim_end().to_string()
    }
}

fn leading_indent_cols(line: &str) -> (usize, usize) {
    let mut cols = 0usize;
    let mut bytes = 0usize;
    for ch in line.chars() {
        if !ch.is_whitespace() {
            break;
        }
        bytes += ch.len_utf8();
        cols += if ch == '\t' { 2 } else { 1 };
    }
    (cols, bytes)
}

fn trim_common_indent(s: &str) -> String {
    let lines: Vec<&str> = s.split('\n').collect();
    let mut common: Option<usize> = None;
    for line in &lines {
        if line.is_empty() {
            continue;
        }
        let (cols, bytes) = leading_indent_cols(line);
        if line[bytes..].is_empty() {
            continue;
        }
        if cols == 0 {
            return s.to_string();
        }
        common = Some(match common {
            Some(prev) => prev.min(cols),
            None => cols,
        });
    }
    let Some(strip) = common.filter(|v| *v > 0) else {
        return s.to_string();
    };
    lines
        .iter()
        .map(|line| {
            if line.is_empty() {
                return String::new();
            }
            let mut cols = 0usize;
            let mut bytes = 0usize;
            for ch in line.chars() {
                if !ch.is_whitespace() || cols >= strip {
                    break;
                }
                cols += if ch == '\t' { 2 } else { 1 };
                bytes += ch.len_utf8();
            }
            line[bytes..].to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

// ===========================================================================
// Property classification and lowering
// ===========================================================================

const PROPERTY_KEYWORDS: &[&str] = &[
    "label",
    "shape",
    "icon",
    "constraint",
    "tooltip",
    "link",
    "near",
    "width",
    "height",
    "direction",
    "top",
    "left",
    "grid-rows",
    "grid-columns",
    "grid-gap",
    "vertical-gap",
    "horizontal-gap",
    "class",
    "vars",
    "classes",
    "style",
    "source-arrowhead",
    "target-arrowhead",
    "layout",
    "theme",
    "layers",
    "scenarios",
    "steps",
    "mirrored",
    "numbered",
    "animate-interval",
    "animate-duration",
    "pad",
    "opacity",
    "stroke",
    "fill",
    "fill-pattern",
    "stroke-width",
    "stroke-dash",
    "border-radius",
    "font",
    "font-size",
    "font-color",
    "bold",
    "italic",
    "underline",
    "text-transform",
    "shadow",
    "multiple",
    "double-border",
    "3d",
    "animated",
    "filled",
];

fn is_property_entry(entry: &AstEntry) -> bool {
    if entry.key.quoted {
        return false;
    }
    if entry.label.is_none() && entry.block.is_none() {
        return false;
    }
    let first = entry.key.segments.first().map(String::as_str).unwrap_or("");
    PROPERTY_KEYWORDS.contains(&first)
}

fn canonical_shape(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    match lower.as_str() {
        "sql-table" => "sql_table".to_string(),
        "sequence-diagram" => "sequence_diagram".to_string(),
        other => other.to_string(),
    }
}

fn attr_map_from_strings(props: &BTreeMap<String, String>) -> Attr {
    let mut map = BTreeMap::new();
    for (k, v) in props {
        map.insert(k.clone(), Attr::str(v.clone()));
    }
    Attr::Dict(map)
}

#[derive(Clone, Debug)]
struct ColumnRec {
    name: String,
    ty: String,
    constraints: Vec<String>,
}

#[derive(Clone, Debug)]
struct NodeRec {
    id: String,
    key: String,
    parent: Option<String>,
    label: String,
    shape: Option<String>,
    icon: Option<String>,
    width: Option<f64>,
    height: Option<f64>,
    style: BTreeMap<String, Attr>,
    props: BTreeMap<String, String>,
    columns: Vec<ColumnRec>,
    class_members: Vec<ColumnRec>,
    classes: Vec<String>,
    element_kind: Option<String>,
    sequence: BTreeMap<String, Attr>,
    label_kind: String,
    line: u32,
    col: u32,
    encounter: usize,
}

#[derive(Clone, Debug)]
struct ClusterRec {
    id: String,
    key: String,
    parent: Option<String>,
    label: String,
    cluster_kind: String,
    style: BTreeMap<String, Attr>,
    props: BTreeMap<String, String>,
    shape: Option<String>,
    line: u32,
    col: u32,
    encounter: usize,
}

#[derive(Clone, Debug)]
struct EdgeRec {
    id: String,
    from_id: String,
    to_id: String,
    from_node: Option<usize>,
    to_node: Option<usize>,
    from_name: String,
    to_name: String,
    scope: Vec<String>,
    label: Option<String>,
    label_kind: String,
    arrow: String,
    props: BTreeMap<String, String>,
    edge_kind: String,
    relation_kind: String,
    sequence_number: Option<i64>,
    seq_group: Option<usize>,
    line: u32,
    col: u32,
}

#[derive(Clone, Debug)]
struct PendingEdgeGroup {
    segments: Vec<AstEdgeSegment>,
    edge_index: Option<String>,
    props: BTreeMap<String, String>,
    scope: Vec<String>,
}

#[derive(Clone, Debug)]
struct PendingEdge {
    from_ref: PathKey,
    to_ref: PathKey,
    arrow: String,
    label: Option<String>,
    label_kind: String,
    props: BTreeMap<String, String>,
    scope: Vec<String>,
    seq_group: Option<usize>,
    line: u32,
    col: u32,
}

#[derive(Clone, Debug, Default)]
struct SeqGroup {
    cluster_id: Option<String>,
    key: Option<String>,
    participants: Vec<usize>,
    messages: Vec<usize>,
    next_number: i64,
    line: u32,
    col: u32,
}

#[derive(Clone, Debug)]
struct TextRec {
    id: String,
    text_kind: String,
    content: String,
    language: Option<String>,
    line: u32,
    col: u32,
}

#[derive(Clone, Debug)]
enum ObjBinding {
    Node(usize),
    Cluster(usize),
}

struct Lowerer<'a> {
    vars: BTreeMap<String, String>,
    var_attrs: BTreeMap<String, Attr>,
    classes: BTreeMap<String, BTreeMap<String, String>>,
    root_props: BTreeMap<String, String>,
    root_sequence: bool,
    width: f64,
    height: f64,
    clusters: Vec<ClusterRec>,
    nodes: Vec<NodeRec>,
    edges: Vec<EdgeRec>,
    texts: Vec<TextRec>,
    seq_groups: Vec<SeqGroup>,
    objects: BTreeMap<Vec<String>, ObjBinding>,
    pending_edges: Vec<PendingEdge>,
    pending_edge_groups: Vec<PendingEdgeGroup>,
    encounters: Vec<(Vec<String>, Vec<String>)>,
    options: &'a FrontendOptions,
}

impl<'a> Lowerer<'a> {
    fn new(ast: &AstBlock, options: &'a FrontendOptions) -> Result<Self, FrontendError> {
        let mut lowerer = Lowerer {
            vars: BTreeMap::new(),
            var_attrs: BTreeMap::new(),
            classes: BTreeMap::new(),
            root_props: BTreeMap::new(),
            root_sequence: false,
            width: 800.0,
            height: 600.0,
            clusters: Vec::new(),
            nodes: Vec::new(),
            edges: Vec::new(),
            texts: Vec::new(),
            seq_groups: Vec::new(),
            objects: BTreeMap::new(),
            pending_edges: Vec::new(),
            pending_edge_groups: Vec::new(),
            encounters: Vec::new(),
            options,
        };
        let _ = lowerer.options;
        lowerer.extract_root_maps(ast)?;
        Ok(lowerer)
    }

    fn substitute(&self, text: &str) -> String {
        let mut out = String::new();
        let chars: Vec<char> = text.chars().collect();
        let mut i = 0usize;
        while i < chars.len() {
            if chars[i] == '$' && chars.get(i + 1) == Some(&'{') {
                let mut j = i + 2;
                let mut name = String::new();
                while j < chars.len() && chars[j] != '}' {
                    name.push(chars[j]);
                    j += 1;
                }
                if j < chars.len() && chars[j] == '}' {
                    let key = name.trim();
                    if let Some(value) = self.vars.get(key) {
                        out.push_str(value);
                    } else {
                        for ch in &chars[i..=j] {
                            out.push(*ch);
                        }
                    }
                    i = j + 1;
                    continue;
                }
            }
            out.push(chars[i]);
            i += 1;
        }
        out
    }

    fn extract_root_maps(&mut self, ast: &AstBlock) -> Result<(), FrontendError> {
        for entry in ast.entries() {
            let raw = entry.key.raw();
            if entry.key.quoted {
                continue;
            }
            if raw == "vars" {
                if let Some(block) = &entry.block {
                    self.var_attrs = parse_literal_block(block)?;
                    for (k, v) in &self.var_attrs {
                        self.vars.insert(k.clone(), attr_to_string(v));
                    }
                }
            }
        }
        for entry in ast.entries() {
            let raw = entry.key.raw();
            if entry.key.quoted {
                continue;
            }
            if raw == "classes" {
                if let Some(block) = &entry.block {
                    for class_entry in block.entries() {
                        let class_raw = class_entry.key.raw();
                        if let Some(class_block) = &class_entry.block {
                            let mut props = BTreeMap::new();
                            if let Some((class_name, prop_prefix)) = class_raw.split_once('.') {
                                flatten_into(class_block, prop_prefix, &mut props, &|s| {
                                    self.substitute(s)
                                });
                                self.classes
                                    .entry(class_name.to_string())
                                    .or_default()
                                    .extend(props);
                            } else {
                                flatten_into(class_block, "", &mut props, &|s| self.substitute(s));
                                self.classes.insert(class_raw, props);
                            }
                        } else if let Some(label) = &class_entry.label
                            && let Some((class_name, prop)) = class_raw.split_once('.')
                            && !class_name.is_empty()
                            && !prop.is_empty()
                        {
                            let value = self.substitute(&label.text);
                            self.classes
                                .entry(class_name.to_string())
                                .or_default()
                                .insert(prop.to_string(), value);
                        }
                    }
                }
            } else if let Some(class_raw) = raw.strip_prefix("classes.")
                && !class_raw.is_empty()
            {
                if let Some(class_block) = &entry.block {
                    let mut props = BTreeMap::new();
                    if let Some((class_name, prop_prefix)) = class_raw.split_once('.') {
                        flatten_into(class_block, prop_prefix, &mut props, &|s| {
                            self.substitute(s)
                        });
                        self.classes
                            .entry(class_name.to_string())
                            .or_default()
                            .extend(props);
                    } else {
                        flatten_into(class_block, "", &mut props, &|s| self.substitute(s));
                        self.classes.insert(class_raw.to_string(), props);
                    }
                } else if let Some((class_name, prop)) = class_raw.split_once('.')
                    && !prop.is_empty()
                    && let Some(label) = &entry.label
                {
                    let value = self.substitute(&label.text);
                    self.classes
                        .entry(class_name.to_string())
                        .or_default()
                        .insert(prop.to_string(), value);
                }
            }
        }
        self.root_props = self.extract_props(ast);
        if let Some(shape) = self.root_props.get("shape") {
            let shape = canonical_shape(shape);
            if shape == "sequence_diagram" || shape == "sequence" {
                self.root_sequence = true;
            }
        }
        if let Some(w) = self
            .root_props
            .get("width")
            .and_then(|s| parse_positive_f64(s))
        {
            self.width = w;
        }
        if let Some(h) = self
            .root_props
            .get("height")
            .and_then(|s| parse_positive_f64(s))
        {
            self.height = h;
        }
        Ok(())
    }

    fn extract_props(&self, block: &AstBlock) -> BTreeMap<String, String> {
        let mut props = BTreeMap::new();
        for entry in block.entries() {
            if !is_property_entry(entry) {
                continue;
            }
            let raw = entry.key.raw();
            if raw == "vars" || raw == "classes" {
                continue;
            }
            if let Some(block) = &entry.block {
                if let Some(label) = &entry.label {
                    props.insert(raw.clone(), self.substitute(&label.text));
                }
                flatten_into(block, &raw, &mut props, &|s| self.substitute(s));
            } else if let Some(label) = &entry.label {
                props.insert(raw, self.substitute(&label.text));
            }
        }
        props
    }

    fn merge_classes(
        &self,
        explicit: &BTreeMap<String, String>,
    ) -> (BTreeMap<String, String>, Vec<String>) {
        let mut class_names = Vec::new();
        if let Some(raw_class) = explicit.get("class") {
            let trimmed = raw_class.trim();
            let inner = trimmed
                .strip_prefix('[')
                .and_then(|s| s.strip_suffix(']'))
                .unwrap_or(trimmed);
            for part in inner.split([';', ',']) {
                let name = part.trim().trim_matches('"').trim();
                if !name.is_empty() {
                    class_names.push(name.to_string());
                }
            }
        }
        let mut merged = BTreeMap::new();
        for name in &class_names {
            if let Some(class_props) = self.classes.get(name) {
                for (k, v) in class_props {
                    merged.insert(k.clone(), v.clone());
                }
            }
        }
        for (k, v) in explicit {
            merged.insert(k.clone(), v.clone());
        }
        (merged, class_names)
    }

    fn extract_style(&self, props: &BTreeMap<String, String>) -> BTreeMap<String, Attr> {
        let mut style = BTreeMap::new();
        for (key, value) in props {
            let Some(suffix) = key.strip_prefix("style.") else {
                continue;
            };
            match suffix {
                "opacity" => {
                    if let Some(v) = parse_finite_f64(value) {
                        style.insert("opacity".to_string(), Attr::float(v));
                    }
                }
                _ => {
                    style.insert(suffix.to_string(), Attr::str(value.clone()));
                }
            }
        }
        style
    }

    fn row_props(&self, block: &AstBlock) -> BTreeMap<String, String> {
        let mut props = BTreeMap::new();
        flatten_into(block, "", &mut props, &|s| self.substitute(s));
        props
    }

    fn create_cluster(
        &mut self,
        path: Vec<String>,
        label: String,
        parent: Option<String>,
        props: BTreeMap<String, String>,
        shape: Option<String>,
        cluster_kind: &str,
        line: u32,
        col: u32,
    ) -> usize {
        let id = format!("cluster:{}", self.clusters.len());
        let style = self.extract_style(&props);
        let key = path.join(".");
        self.clusters.push(ClusterRec {
            id: id.clone(),
            key,
            parent,
            label,
            cluster_kind: cluster_kind.to_string(),
            style,
            props,
            shape,
            line,
            col,
            encounter: usize::MAX,
        });
        let idx = self.clusters.len() - 1;
        self.objects.insert(path, ObjBinding::Cluster(idx));
        idx
    }

    fn create_node(
        &mut self,
        path: Vec<String>,
        label: String,
        parent: Option<String>,
        props_in: BTreeMap<String, String>,
        explicit_label_kind: Option<String>,
        seq_group: Option<usize>,
        line: u32,
        col: u32,
    ) -> usize {
        let (props, classes) = self.merge_classes(&props_in);
        let style = self.extract_style(&props);
        let shape = props.get("shape").map(|s| canonical_shape(s));
        let icon = props.get("icon").cloned();
        let width = props.get("width").and_then(|s| parse_positive_f64(s));
        let height = props.get("height").and_then(|s| parse_positive_f64(s));
        let mut element_kind = None;
        let mut sequence = BTreeMap::new();
        if seq_group.is_some() {
            element_kind = Some("actor".to_string());
            if let Attr::Dict(map) =
                drawing_ir::features::sequence_participant_named("participant", label.clone())
            {
                sequence = map;
            }
        }
        let label_kind = explicit_label_kind.unwrap_or_else(|| "plain".to_string());
        let label_bar = label.clone();
        let id = format!("node:{}", self.nodes.len());
        if label_kind == "markdown" {
            let text_id = format!("text:{}", self.texts.len());
            self.texts.push(TextRec {
                id: text_id,
                text_kind: "markdown".to_string(),
                content: label_bar.clone(),
                language: Some("md".to_string()),
                line,
                col,
            });
        } else if let Some(tag) = label_kind.strip_prefix("block:")
            && !tag.is_empty()
        {
            let text_id = format!("text:{}", self.texts.len());
            self.texts.push(TextRec {
                id: text_id,
                text_kind: "code".to_string(),
                content: label_bar.clone(),
                language: Some(tag.to_string()),
                line,
                col,
            });
        }
        let key = path.join(".");
        self.nodes.push(NodeRec {
            id: id.clone(),
            key,
            parent,
            label,
            shape,
            icon,
            width,
            height,
            style,
            props,
            columns: Vec::new(),
            class_members: Vec::new(),
            classes,
            element_kind,
            sequence,
            label_kind,
            line,
            col,
            encounter: usize::MAX,
        });
        let idx = self.nodes.len() - 1;
        self.objects.insert(path, ObjBinding::Node(idx));
        if let Some(group) = seq_group {
            if let Some(g) = self.seq_groups.get_mut(group) {
                g.participants.push(idx);
            }
        }
        idx
    }

    fn ensure_prefix_clusters(
        &mut self,
        base_scope: &[String],
        parent_cluster: Option<String>,
        segments: &[String],
        _seq_group: Option<usize>,
        line: u32,
        col: u32,
    ) -> (Vec<String>, Option<String>) {
        let mut cur_path = base_scope.to_vec();
        let mut cur_parent = parent_cluster;
        for seg in segments {
            cur_path.push(seg.clone());
            if let Some(ObjBinding::Cluster(idx)) = self.objects.get(&cur_path).cloned() {
                cur_parent = Some(self.clusters[idx].id.clone());
                continue;
            }
            if self.objects.contains_key(&cur_path) {
                continue;
            }
            let cluster_idx = self.create_cluster(
                cur_path.clone(),
                seg.clone(),
                cur_parent.clone(),
                BTreeMap::new(),
                None,
                "container",
                line,
                col,
            );
            cur_parent = Some(self.clusters[cluster_idx].id.clone());
        }
        (cur_path, cur_parent)
    }

    fn walk_block(
        &mut self,
        block: &AstBlock,
        scope: &[String],
        parent_cluster: Option<String>,
        seq_group: Option<usize>,
    ) -> Result<(), FrontendError> {
        for stmt in &block.stmts {
            match stmt {
                Stmt::Entry(entry) => {
                    let raw = entry.key.raw();
                    if !entry.key.quoted && (raw == "vars" || raw == "classes") {
                        continue;
                    }
                    if is_property_entry(entry) {
                        continue;
                    }
                    if self.try_apply_property_reference(
                        entry,
                        scope,
                        parent_cluster.clone(),
                        seq_group,
                    ) {
                        continue;
                    }
                    self.handle_object_entry(entry, scope, parent_cluster.clone(), seq_group)?;
                }
                Stmt::Edge(edge) => {
                    self.handle_edge(edge, scope, seq_group);
                }
                Stmt::EdgeGroup(group) => {
                    self.handle_edge_group(group, scope);
                }
                Stmt::Spread(spread) => {
                    return Err(FrontendError::at(
                        FRONTEND_ID,
                        format!("unresolved D2 spread '{}'", spread.target),
                        Span {
                            file: None,
                            line: spread.line,
                            column: spread.col,
                        },
                    ));
                }
            }
        }
        Ok(())
    }

    fn handle_edge_group(&mut self, group: &AstEdgeGroup, scope: &[String]) {
        let mut props = BTreeMap::new();
        let prefix = group
            .edge_key
            .as_ref()
            .map(|k| {
                k.segments
                    .iter()
                    .map(|s| self.substitute(s))
                    .collect::<Vec<_>>()
                    .join(".")
            })
            .unwrap_or_default();
        if let Some(label) = &group.label {
            props.insert(prefix.clone(), self.substitute(&label.text));
        }
        if let Some(block) = &group.block {
            flatten_into(block, &prefix, &mut props, &|s| self.substitute(s));
        }
        let (props, _) = self.merge_classes(&props);
        self.pending_edge_groups.push(PendingEdgeGroup {
            segments: group.segments.clone(),
            edge_index: group.edge_index.clone(),
            props,
            scope: scope.to_vec(),
        });
    }

    fn try_apply_property_reference(
        &mut self,
        entry: &AstEntry,
        scope: &[String],
        parent_cluster: Option<String>,
        seq_group: Option<usize>,
    ) -> bool {
        if entry.key.quoted || entry.key.segments.len() < 2 {
            return false;
        }
        let segs: Vec<String> = entry
            .key
            .segments
            .iter()
            .map(|s| self.substitute(s))
            .collect();
        let Some(prop_idx) = segs
            .iter()
            .enumerate()
            .skip(1)
            .find_map(|(i, seg)| PROPERTY_KEYWORDS.contains(&seg.as_str()).then_some(i))
        else {
            return false;
        };
        let prefix = &segs[..prop_idx];
        self.encounters.push((scope.to_vec(), prefix.to_vec()));
        let mut found: Option<ObjBinding> = None;
        for prefix_len in (0..=scope.len()).rev() {
            let mut candidate = scope[..prefix_len].to_vec();
            candidate.extend(prefix.iter().cloned());
            if let Some(binding) = self.objects.get(&candidate).cloned() {
                // A key that repeats the enclosing container's own name inside
                // that container is a child of it, not the container itself:
                // skip the self match so the child can be created in scope.
                if candidate == scope && prefix.len() == 1 {
                    continue;
                }
                found = Some(binding);
                break;
            }
        }
        let binding = match found {
            Some(binding) => binding,
            None => {
                let prefix = &segs[..prop_idx];
                if prefix.len() != 1 {
                    return false;
                }
                let mut node_path = scope.to_vec();
                node_path.push(prefix[0].clone());
                if self.objects.contains_key(&node_path) {
                    return false;
                }
                let label = prefix[0].clone();
                let idx = self.create_node(
                    node_path.clone(),
                    label,
                    parent_cluster,
                    BTreeMap::new(),
                    None,
                    seq_group,
                    entry.line,
                    entry.col,
                );
                let _ = idx;
                match self.objects.get(&node_path).cloned() {
                    Some(binding) => binding,
                    None => return false,
                }
            }
        };
        let prop_key = segs[prop_idx..].join(".");
        let mut new_props = BTreeMap::new();
        if let Some(block) = &entry.block {
            if let Some(label) = &entry.label {
                new_props.insert(prop_key.clone(), self.substitute(&label.text));
            }
            flatten_into(block, &prop_key, &mut new_props, &|s| self.substitute(s));
        } else if let Some(label) = &entry.label {
            new_props.insert(prop_key.clone(), self.substitute(&label.text));
        } else {
            return true;
        }
        let (new_props, new_classes) = self.merge_classes(&new_props);
        match binding {
            ObjBinding::Node(idx) => {
                for (k, v) in &new_props {
                    self.nodes[idx].props.insert(k.clone(), v.clone());
                }
                if !new_classes.is_empty() {
                    self.nodes[idx].classes = new_classes;
                }
                if let Some(label) = new_props.get("label") {
                    self.nodes[idx].label = label.clone();
                    if prop_key == "label"
                        && let Some(value) = &entry.label
                    {
                        self.nodes[idx].label_kind = label_kind_of(&value.kind);
                    }
                }
                let props = self.nodes[idx].props.clone();
                self.nodes[idx].style = self.extract_style(&props);
                if let Some(shape) = props.get("shape") {
                    self.nodes[idx].shape = Some(canonical_shape(shape));
                }
                self.nodes[idx].icon = props.get("icon").cloned();
                self.nodes[idx].width = props.get("width").and_then(|s| parse_positive_f64(s));
                self.nodes[idx].height = props.get("height").and_then(|s| parse_positive_f64(s));
            }
            ObjBinding::Cluster(idx) => {
                for (k, v) in &new_props {
                    self.clusters[idx].props.insert(k.clone(), v.clone());
                }
                if let Some(label) = new_props.get("label") {
                    self.clusters[idx].label = label.clone();
                }
                let props = self.clusters[idx].props.clone();
                self.clusters[idx].style = self.extract_style(&props);
                if let Some(shape) = props.get("shape") {
                    self.clusters[idx].shape = Some(canonical_shape(shape));
                }
            }
        }
        true
    }

    fn handle_object_entry(
        &mut self,
        entry: &AstEntry,
        scope: &[String],
        parent_cluster: Option<String>,
        seq_group: Option<usize>,
    ) -> Result<(), FrontendError> {
        self.record_ref(scope, &entry.key);
        let segments: Vec<String> = entry
            .key
            .segments
            .iter()
            .map(|s| self.substitute(s))
            .collect();
        if segments.is_empty() {
            return Ok(());
        }
        let (full_path, effective_parent) = if segments.len() > 1 {
            let (prefix_path, parent) = self.ensure_prefix_clusters(
                scope,
                parent_cluster.clone(),
                &segments[..segments.len() - 1],
                seq_group,
                entry.line,
                entry.col,
            );
            let mut path = prefix_path;
            path.push(segments[segments.len() - 1].clone());
            (path, parent)
        } else {
            let mut path = scope.to_vec();
            path.push(segments[0].clone());
            (path, parent_cluster.clone())
        };
        let explicit_label = entry.label.as_ref().map(|v| self.substitute(&v.text));
        let prop_label_kind = block_label_prop_kind(entry.block.as_ref());
        let entry_label_kind = entry
            .label
            .as_ref()
            .map(|v| label_kind_of(&v.kind))
            .or_else(|| prop_label_kind.clone());
        let default_label = segments
            .last()
            .cloned()
            .unwrap_or_else(|| "unnamed".to_string());
        let buffer_props = entry
            .block
            .as_ref()
            .map(|b| self.extract_props(b))
            .unwrap_or_default();
        let (merged_props, _) = self.merge_classes(&buffer_props);
        let label = explicit_label
            .clone()
            .or_else(|| merged_props.get("label").cloned())
            .unwrap_or(default_label);

        if let Some(existing) = self.objects.get(&full_path).cloned() {
            match existing {
                ObjBinding::Node(idx) => {
                    if let Some(explicit) = &explicit_label {
                        let node = &mut self.nodes[idx];
                        node.label = explicit.clone();
                        if let Some(value) = &entry.label {
                            node.label_kind = label_kind_of(&value.kind);
                        } else if let Some(kind) = &prop_label_kind {
                            node.label_kind = kind.clone();
                        }
                        if seq_group.is_some() {
                            node.sequence
                                .insert("participant".to_string(), Attr::str(explicit.clone()));
                        }
                    } else if let Some(kind) = &prop_label_kind {
                        self.nodes[idx].label_kind = kind.clone();
                    }
                    let (props, classes) = self.merge_classes(&buffer_props);
                    {
                        let node = &mut self.nodes[idx];
                        for (k, v) in props {
                            node.props.insert(k, v);
                        }
                        if !classes.is_empty() {
                            node.classes = classes;
                        }
                    }
                    let cloned_props = self.nodes[idx].props.clone();
                    self.nodes[idx].style = self.extract_style(&cloned_props);
                    if let Some(shape) = self.nodes[idx].props.get("shape") {
                        self.nodes[idx].shape = Some(canonical_shape(shape));
                    }
                }
                ObjBinding::Cluster(idx) => {
                    let cluster_id = self.clusters[idx].id.clone();
                    let (props, _) = self.merge_classes(&buffer_props);
                    if let Some(lbl) = &explicit_label {
                        self.clusters[idx].label = lbl.clone();
                    }
                    for (k, v) in props {
                        self.clusters[idx].props.insert(k, v);
                    }
                    let cloned_props = self.clusters[idx].props.clone();
                    self.clusters[idx].style = self.extract_style(&cloned_props);
                    if let Some(block) = &entry.block {
                        let shape = self.clusters[idx]
                            .props
                            .get("shape")
                            .map(|s| canonical_shape(s));
                        let is_seq =
                            matches!(shape.as_deref(), Some("sequence_diagram" | "sequence"));
                        let child_seq = if is_seq {
                            self.start_sequence_group(
                                Some(cluster_id.clone()),
                                Some(self.clusters[idx].key.clone()),
                                entry.line,
                                entry.col,
                            );
                            Some(self.seq_groups.len() - 1)
                        } else {
                            seq_group
                        };
                        self.walk_block(block, &full_path, Some(cluster_id), child_seq)?;
                    }
                }
            }
            return Ok(());
        }

        let shape = merged_props.get("shape").map(|s| canonical_shape(s));
        let has_structural = entry
            .block
            .as_ref()
            .is_some_and(|b| b.has_structural_entries());
        if shape.as_deref() == Some("sql_table") {
            let idx = self.create_node(
                full_path,
                label,
                effective_parent,
                buffer_props,
                entry_label_kind.clone(),
                seq_group,
                entry.line,
                entry.col,
            );
            let mut columns = Vec::new();
            if let Some(block) = &entry.block {
                for col_entry in block.entries() {
                    if is_property_entry(col_entry) {
                        continue;
                    }
                    let name = self.substitute(&col_entry.key.raw());
                    let ty = col_entry
                        .label
                        .as_ref()
                        .map(|v| self.substitute(&v.text))
                        .unwrap_or_default();
                    let col_props = col_entry
                        .block
                        .as_ref()
                        .map(|b| self.extract_props(b))
                        .unwrap_or_default();
                    let constraints = col_props
                        .get("constraint")
                        .map(|raw| split_constraints(&self.substitute(raw)))
                        .unwrap_or_default();
                    columns.push(ColumnRec {
                        name,
                        ty,
                        constraints,
                    });
                }
            }
            self.nodes[idx].columns = columns;
            return Ok(());
        }

        if shape.as_deref() == Some("class") {
            let idx = self.create_node(
                full_path,
                label,
                effective_parent,
                buffer_props,
                entry_label_kind.clone(),
                seq_group,
                entry.line,
                entry.col,
            );
            let mut members = Vec::new();
            if let Some(block) = &entry.block {
                for member_entry in block.entries() {
                    if is_property_entry(member_entry) {
                        continue;
                    }
                    let name = self.substitute(&member_entry.key.raw());
                    let ty = member_entry
                        .label
                        .as_ref()
                        .map(|v| self.substitute(&v.text))
                        .unwrap_or_default();
                    let member_props = member_entry
                        .block
                        .as_ref()
                        .map(|b| self.extract_props(b))
                        .unwrap_or_default();
                    let constraints = member_props
                        .get("constraint")
                        .map(|raw| split_constraints(&self.substitute(raw)))
                        .unwrap_or_default();
                    members.push(ColumnRec {
                        name,
                        ty,
                        constraints,
                    });
                }
            }
            self.nodes[idx].class_members = members;
            return Ok(());
        }

        if has_structural {
            let is_sequence = matches!(shape.as_deref(), Some("sequence_diagram" | "sequence"));
            let cluster_kind = if is_sequence { "group" } else { "container" };
            let cluster_props = merged_props;
            let cluster_idx = self.create_cluster(
                full_path.clone(),
                label,
                effective_parent,
                cluster_props,
                shape,
                cluster_kind,
                entry.line,
                entry.col,
            );
            let cluster_id = self.clusters[cluster_idx].id.clone();
            let cluster_key = self.clusters[cluster_idx].key.clone();
            let child_seq = if is_sequence {
                self.start_sequence_group(
                    Some(cluster_id.clone()),
                    Some(cluster_key),
                    entry.line,
                    entry.col,
                );
                Some(self.seq_groups.len() - 1)
            } else {
                seq_group
            };
            if let Some(block) = &entry.block {
                self.walk_block(block, &full_path, Some(cluster_id), child_seq)?;
            }
            return Ok(());
        }

        self.create_node(
            full_path,
            label,
            effective_parent,
            buffer_props,
            entry_label_kind.clone(),
            seq_group,
            entry.line,
            entry.col,
        );
        Ok(())
    }

    fn start_sequence_group(
        &mut self,
        cluster_id: Option<String>,
        key: Option<String>,
        line: u32,
        col: u32,
    ) -> usize {
        self.seq_groups.push(SeqGroup {
            cluster_id,
            key,
            participants: Vec::new(),
            messages: Vec::new(),
            next_number: 1,
            line,
            col,
        });
        self.seq_groups.len() - 1
    }

    fn handle_edge(&mut self, edge: &AstEdge, scope: &[String], seq_group: Option<usize>) {
        for segment in &edge.segments {
            self.record_ref(scope, &segment.from);
            self.record_ref(scope, &segment.to);
        }
        let props = edge
            .block
            .as_ref()
            .map(|b| self.row_props(b))
            .unwrap_or_default();
        let (props, _) = self.merge_classes(&props);
        let label = edge
            .label
            .as_ref()
            .map(|v| self.substitute(&v.text))
            .or_else(|| props.get("label").cloned())
            .filter(|s| !s.is_empty());
        let label_kind = edge
            .label
            .as_ref()
            .map(|v| label_kind_of(&v.kind))
            .unwrap_or_else(|| "plain".to_string());
        for segment in &edge.segments {
            self.pending_edges.push(PendingEdge {
                from_ref: segment.from.clone(),
                to_ref: segment.to.clone(),
                arrow: segment.arrow.clone(),
                label: label.clone(),
                label_kind: label_kind.clone(),
                props: props.clone(),
                scope: scope.to_vec(),
                seq_group,
                line: edge.line,
                col: edge.col,
            });
        }
    }

    fn record_ref(&mut self, scope: &[String], key: &PathKey) {
        let segs: Vec<String> = key.segments.iter().map(|s| self.substitute(s)).collect();
        if !segs.is_empty() {
            self.encounters.push((scope.to_vec(), segs));
        }
    }

    fn lookup_binding(&self, scope: &[String], segs: &[String]) -> Option<ObjBinding> {
        for prefix_len in (0..=scope.len()).rev() {
            let mut candidate = scope[..prefix_len].to_vec();
            candidate.extend(segs.iter().cloned());
            if let Some(binding) = self.objects.get(&candidate) {
                return Some(binding.clone());
            }
        }
        None
    }

    fn assign_encounter_order(&mut self) {
        let encounters = std::mem::take(&mut self.encounters);
        let mut next = 0usize;
        for (scope, segs) in encounters {
            if segs.len() > 1 {
                for k in 1..segs.len() {
                    let prefix = &segs[..k];
                    if let Some(ObjBinding::Cluster(idx)) = self.lookup_binding(&scope, prefix) {
                        if self.clusters[idx].encounter == usize::MAX {
                            self.clusters[idx].encounter = next;
                            next += 1;
                        }
                    }
                }
            }
            match self.lookup_binding(&scope, &segs) {
                Some(ObjBinding::Node(idx)) if self.nodes[idx].encounter == usize::MAX => {
                    self.nodes[idx].encounter = next;
                    next += 1;
                }
                Some(ObjBinding::Cluster(idx)) if self.clusters[idx].encounter == usize::MAX => {
                    self.clusters[idx].encounter = next;
                    next += 1;
                }
                _ => {}
            }
        }
        for node in &mut self.nodes {
            if node.encounter == usize::MAX {
                node.encounter = next;
                next += 1;
            }
        }
        for cluster in &mut self.clusters {
            if cluster.encounter == usize::MAX {
                cluster.encounter = next;
                next += 1;
            }
        }
    }

    fn resolve_ref(
        &mut self,
        scope: &[String],
        key: &PathKey,
        seq_group: Option<usize>,
        line: u32,
        col: u32,
    ) -> (ObjBinding, String) {
        let segs: Vec<String> = key.segments.iter().map(|s| self.substitute(s)).collect();
        for prefix_len in (0..=scope.len()).rev() {
            let mut candidate = scope[..prefix_len].to_vec();
            candidate.extend(segs.iter().cloned());
            if let Some(binding) = self.objects.get(&candidate).cloned() {
                return (binding, candidate.join("."));
            }
        }
        let parent_cluster = None;
        let base = scope.to_vec();
        let (full_path, parent) = if segs.len() > 1 {
            self.ensure_prefix_clusters(
                &base,
                parent_cluster,
                &segs[..segs.len() - 1],
                seq_group,
                line,
                col,
            )
        } else {
            (base, None)
        };
        let mut final_path = full_path;
        final_path.push(segs[segs.len() - 1].clone());
        let parent_cluster_id = parent.or_else(|| {
            let mut prefix = final_path[..final_path.len() - 1].to_vec();
            loop {
                if let Some(ObjBinding::Cluster(idx)) = self.objects.get(&prefix).cloned() {
                    return Some(self.clusters[idx].id.clone());
                }
                if prefix.is_empty() {
                    return None;
                }
                prefix.pop();
            }
        });
        if let Some(binding) = self.objects.get(&final_path).cloned() {
            return (binding, final_path.join("."));
        }
        let label = segs
            .last()
            .cloned()
            .unwrap_or_else(|| "unnamed".to_string());
        let idx = self.create_node(
            final_path.clone(),
            label,
            parent_cluster_id,
            BTreeMap::new(),
            None,
            seq_group,
            line,
            col,
        );
        (ObjBinding::Node(idx), final_path.join("."))
    }

    fn resolve_pending_edges(&mut self) {
        let pending = std::mem::take(&mut self.pending_edges);
        for edge in pending {
            let (from_binding, from_name) = self.resolve_ref(
                &edge.scope,
                &edge.from_ref,
                edge.seq_group,
                edge.line,
                edge.col,
            );
            let (to_binding, to_name) = self.resolve_ref(
                &edge.scope,
                &edge.to_ref,
                edge.seq_group,
                edge.line,
                edge.col,
            );
            let (from_id, from_node) = match from_binding {
                ObjBinding::Node(idx) => (self.nodes[idx].id.clone(), Some(idx)),
                ObjBinding::Cluster(idx) => (self.clusters[idx].id.clone(), None),
            };
            let (to_id, to_node) = match to_binding {
                ObjBinding::Node(idx) => (self.nodes[idx].id.clone(), Some(idx)),
                ObjBinding::Cluster(idx) => (self.clusters[idx].id.clone(), None),
            };
            let arrow = edge.arrow.clone();
            let (edge_kind, relation_kind) = classify_arrow(&arrow);
            let mut sequence_number = None;
            if let Some(group) = edge.seq_group {
                if let Some(g) = self.seq_groups.get_mut(group) {
                    sequence_number = Some(g.next_number);
                    g.next_number += 1;
                }
            }
            let edge_idx = self.edges.len();
            let id = format!("edge:{edge_idx}");
            self.edges.push(EdgeRec {
                id,
                from_id,
                to_id,
                from_node,
                to_node,
                from_name,
                to_name,
                scope: edge.scope.clone(),
                label: edge.label,
                label_kind: edge.label_kind,
                arrow,
                props: edge.props,
                edge_kind,
                relation_kind,
                sequence_number,
                seq_group: edge.seq_group,
                line: edge.line,
                col: edge.col,
            });
            if let Some(group) = edge.seq_group {
                if let Some(g) = self.seq_groups.get_mut(group) {
                    g.messages.push(edge_idx);
                }
            }
        }
    }

    fn apply_edge_groups(&mut self) {
        let groups = std::mem::take(&mut self.pending_edge_groups);
        for group in groups {
            for segment in &group.segments {
                let from_pattern = segment.from.raw();
                let to_pattern = segment.to.raw();
                let matching: Vec<usize> = self
                    .edges
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| {
                        e.scope.starts_with(&group.scope)
                            && d2_glob_matches(&from_pattern, &e.from_name)
                            && d2_glob_matches(&to_pattern, &e.to_name)
                    })
                    .map(|(idx, _)| idx)
                    .collect();
                let selected: Vec<usize> = match group.edge_index.as_deref() {
                    None => matching,
                    Some("*") => matching,
                    Some(raw) => raw
                        .trim()
                        .parse::<usize>()
                        .ok()
                        .and_then(|idx| matching.get(idx).copied())
                        .into_iter()
                        .collect(),
                };
                for idx in selected {
                    for (k, v) in &group.props {
                        self.edges[idx].props.insert(k.clone(), v.clone());
                    }
                }
            }
        }
    }

    fn lower_root(&mut self, ast: &AstBlock) -> Result<(), FrontendError> {
        let root_seq = if self.root_sequence {
            Some(self.start_sequence_group(None, Some("root".to_string()), 1, 1))
        } else {
            None
        };
        self.walk_block(ast, &[], None, root_seq)?;
        self.resolve_pending_edges();
        self.apply_edge_groups();
        self.assign_encounter_order();
        Ok(())
    }
}

fn parse_literal_block(block: &AstBlock) -> Result<BTreeMap<String, Attr>, FrontendError> {
    let mut map = BTreeMap::new();
    for entry in block.entries() {
        let key = entry.key.raw();
        if let Some(nested) = &entry.block {
            map.insert(key, Attr::Dict(parse_literal_block(nested)?));
        } else if let Some(label) = &entry.label {
            map.insert(key, literal_to_attr(label));
        } else {
            map.insert(key, Attr::str(""));
        }
    }
    Ok(map)
}

fn literal_to_attr(value: &LabelValue) -> Attr {
    match value.kind {
        ValueKind::Array => Attr::Array(
            value
                .text
                .split([';', ','])
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(Attr::str)
                .collect(),
        ),
        _ => {
            let text = value.text.trim();
            if text == "true" {
                Attr::bool(true)
            } else if text == "false" {
                Attr::bool(false)
            } else if let Ok(v) = text.parse::<i64>() {
                Attr::int(v)
            } else if let Ok(v) = text.parse::<f64>() {
                if v.is_finite() {
                    Attr::float(v)
                } else {
                    Attr::str(text)
                }
            } else {
                Attr::str(text)
            }
        }
    }
}

fn attr_to_string(attr: &Attr) -> String {
    match attr {
        Attr::Str(s) => s.clone(),
        Attr::Int(i) => i.to_string(),
        Attr::Float(f) => f.to_string(),
        Attr::Bool(b) => b.to_string(),
        Attr::Array(items) => items
            .iter()
            .map(attr_to_string)
            .collect::<Vec<_>>()
            .join("; "),
        Attr::Dict(map) => map
            .iter()
            .map(|(k, v)| format!("{k}: {}", attr_to_string(v)))
            .collect::<Vec<_>>()
            .join("; "),
        Attr::Unit => String::new(),
        Attr::Bytes(bytes) => String::from_utf8_lossy(bytes).into_owned(),
        Attr::Type(ty) => ty.name().to_string(),
    }
}

fn flatten_into(
    block: &AstBlock,
    prefix: &str,
    out: &mut BTreeMap<String, String>,
    subst: &dyn Fn(&str) -> String,
) {
    for entry in block.entries() {
        let raw = entry.key.raw();
        let key = if prefix.is_empty() {
            raw
        } else {
            format!("{prefix}.{raw}")
        };
        if let Some(label) = &entry.label {
            out.insert(key.clone(), subst(&label.text));
        }
        if let Some(nested) = &entry.block {
            flatten_into(nested, &key, out, subst);
        }
        if entry.label.is_none() && entry.block.is_none() {
            out.insert(key, String::new());
        }
    }
}

fn split_constraints(raw: &str) -> Vec<String> {
    raw.trim()
        .trim_matches(|c| c == '[' || c == ']')
        .split([';', ','])
        .map(|s| s.trim().trim_matches('"').to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn parse_finite_f64(raw: &str) -> Option<f64> {
    let value = raw.trim().parse::<f64>().ok()?;
    value.is_finite().then_some(value)
}

fn parse_positive_f64(raw: &str) -> Option<f64> {
    parse_finite_f64(raw).filter(|v| *v > 0.0)
}

fn label_kind_of(kind: &ValueKind) -> String {
    match kind {
        ValueKind::Block(tag) => block_label_kind(tag),
        ValueKind::DoubleQuoted | ValueKind::SingleQuoted => "quoted".to_string(),
        ValueKind::Array => "array".to_string(),
        ValueKind::Plain => "plain".to_string(),
    }
}

fn block_label_prop_kind(block: Option<&AstBlock>) -> Option<String> {
    let block = block?;
    for entry in block.entries() {
        if !is_property_entry(entry) || entry.key.quoted {
            continue;
        }
        if entry.key.raw() == "label"
            && let Some(value) = &entry.label
        {
            return Some(label_kind_of(&value.kind));
        }
    }
    None
}

fn block_label_kind(tag: &str) -> String {
    match tag {
        "md" | "markdown" => "markdown".to_string(),
        "" => "block".to_string(),
        other => format!("block:{other}"),
    }
}

fn classify_arrow(arrow: &str) -> (String, String) {
    let has_src = arrow.starts_with('<') || arrow.starts_with('*');
    let has_dst = arrow.ends_with('>') || arrow.ends_with('*');
    match (has_src, has_dst) {
        (false, false) => ("undirected".to_string(), "association".to_string()),
        (true, true) => ("bidirected".to_string(), "association".to_string()),
        _ => ("directed".to_string(), "dependency".to_string()),
    }
}

use crate::frontends::common::{ModuleBuilder, attr_str, provenance as shared_provenance};

fn provenance(line: u32, col: u32) -> Attr {
    shared_provenance(FRONTEND_ID, line, col)
}

fn default_canvas(width: f64, height: f64) -> Attr {
    Attr::dict([
        ("width", Attr::float(width)),
        ("height", Attr::float(height)),
        ("unit", Attr::str("px")),
        ("viewBox", Attr::str(format!("0 0 {width} {height}"))),
    ])
}

fn with_span(mut op: Operation, line: u32, col: u32) -> Operation {
    op.span = Some(Span {
        file: None,
        line,
        column: col,
    });
    op
}

fn columns_payload(columns: &[ColumnRec]) -> Attr {
    Attr::Array(
        columns
            .iter()
            .map(|col| {
                let constraints = col
                    .constraints
                    .iter()
                    .map(|c| Attr::str(c.clone()))
                    .collect::<Vec<_>>();
                let mut map = BTreeMap::new();
                map.insert("name".to_string(), Attr::str(col.name.clone()));
                map.insert("type".to_string(), Attr::str(col.ty.clone()));
                map.insert("constraints".to_string(), Attr::Array(constraints));
                Attr::Dict(map)
            })
            .collect(),
    )
}

fn style_to_attr(style: &BTreeMap<String, Attr>) -> Option<Attr> {
    if style.is_empty() {
        None
    } else {
        Some(Attr::Dict(style.clone()))
    }
}

fn edge_style_string(props: &BTreeMap<String, String>) -> Option<String> {
    let mut parts = Vec::new();
    for (k, v) in props {
        if let Some(suffix) = k.strip_prefix("style.") {
            parts.push(format!("{suffix}={v}"));
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(";"))
    }
}

fn d2_link_is_remote(raw: &str) -> bool {
    if raw.starts_with('/') {
        return true;
    }
    let bytes = raw.as_bytes();
    if bytes.is_empty() || !bytes[0].is_ascii_alphabetic() {
        return false;
    }
    let mut i = 1;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b':' {
            return true;
        }
        if !(b.is_ascii_alphanumeric() || b == b'+' || b == b'-' || b == b'.') {
            break;
        }
        i += 1;
    }
    false
}

fn normalize_and_validate_d2_link(raw: &str) -> Option<String> {
    let val = raw.trim();
    if val.is_empty() {
        return None;
    }
    let normalized = if d2_link_is_remote(val) {
        val.to_string()
    } else {
        let first = val.split('.').next().unwrap_or("");
        if matches!(first, "layers" | "scenarios" | "steps") {
            format!("root.{val}")
        } else {
            val.to_string()
        }
    };
    if d2_link_is_remote(&normalized) {
        return Some(normalized);
    }
    let first = normalized.split('.').next().unwrap_or("");
    (first == "root").then_some(normalized)
}

fn build_module(lower: &Lowerer<'_>) -> Module {
    let page_id = "page:0";
    let canvas = default_canvas(lower.width, lower.height);
    let mut em = ModuleBuilder::new(1);

    let page = with_span(
        Operation::new("diagram.page")
            .with_attr("id", Attr::str(page_id))
            .with_attr("canvas", canvas.clone())
            .with_attr("provenance", provenance(1, 1)),
        1,
        1,
    );
    em.push(page, "diagram.page");

    let mut cluster_ssa: BTreeMap<String, ValueId> = BTreeMap::new();
    let mut cluster_order: Vec<usize> = (0..lower.clusters.len()).collect();
    cluster_order.sort_by_key(|&i| {
        (
            lower.clusters[i].encounter,
            lower.clusters[i].line,
            lower.clusters[i].col,
        )
    });
    for ci in cluster_order {
        let cluster = &lower.clusters[ci];
        let mut d2 = BTreeMap::new();
        d2.insert("key".to_string(), Attr::str(cluster.key.clone()));
        d2.insert("props".to_string(), attr_map_from_strings(&cluster.props));
        if let Some(shape) = &cluster.shape {
            d2.insert("shape".to_string(), Attr::str(shape.clone()));
        }
        let mut op = Operation::new("diagram.cluster")
            .with_attr("page_id", Attr::str(page_id))
            .with_attr("id", Attr::str(cluster.id.clone()))
            .with_attr("cluster_kind", Attr::str(cluster.cluster_kind.clone()))
            .with_attr("label", Attr::str(cluster.label.clone()))
            .with_attr("d2_cluster", Attr::Dict(d2))
            .with_attr("provenance", provenance(cluster.line, cluster.col));
        if let Some(parent) = &cluster.parent {
            op = op.with_attr("parent_id", Attr::str(parent.clone()));
        }
        if let Some(style) = style_to_attr(&cluster.style) {
            op = op.with_attr("style", style);
        }
        if let Some(lo) = layout_options_from_props(&cluster.props) {
            op = op.with_attr("layout_options", lo);
        }
        let op = with_span(op, cluster.line, cluster.col);
        let ssa = em.push(op, "diagram.cluster");
        cluster_ssa.insert(cluster.id.clone(), ssa);
    }

    let mut node_ssa: Vec<ValueId> = vec![0; lower.nodes.len()];
    let mut node_order: Vec<usize> = (0..lower.nodes.len()).collect();
    node_order.sort_by_key(|&i| {
        (
            lower.nodes[i].encounter,
            lower.nodes[i].line,
            lower.nodes[i].col,
        )
    });
    for ni in node_order {
        let node = &lower.nodes[ni];
        let mut d2 = BTreeMap::new();
        d2.insert("key".to_string(), Attr::str(node.key.clone()));
        d2.insert("props".to_string(), attr_map_from_strings(&node.props));
        if !node.classes.is_empty() {
            d2.insert(
                "classes".to_string(),
                Attr::Array(node.classes.iter().cloned().map(Attr::str).collect()),
            );
        }
        if !node.columns.is_empty() {
            d2.insert("columns".to_string(), columns_payload(&node.columns));
        }
        if !node.class_members.is_empty() {
            d2.insert(
                "class_members".to_string(),
                columns_payload(&node.class_members),
            );
        }
        if node.label_kind != "plain" {
            d2.insert("label_kind".to_string(), Attr::str(node.label_kind.clone()));
        }
        let mut op = Operation::new("diagram.node")
            .with_attr("page_id", Attr::str(page_id))
            .with_attr("id", Attr::str(node.id.clone()))
            .with_attr("label", Attr::str(node.label.clone()))
            .with_attr("d2_node", Attr::Dict(d2))
            .with_attr("provenance", provenance(node.line, node.col));
        if let Some(parent) = &node.parent {
            op = op.with_attr("parent_id", Attr::str(parent.clone()));
        }
        if let Some(shape) = &node.shape {
            op = op.with_attr("shape", Attr::str(shape.clone()));
        }
        if let Some(icon) = &node.icon {
            op = op.with_attr("icon", Attr::str(icon.clone()));
        }
        if let Some(kind) = &node.element_kind {
            op = op.with_attr("element_kind", Attr::str(kind.clone()));
        }
        if let (Some(w), Some(h)) = (node.width, node.height) {
            op = op.with_attr(
                "size",
                Attr::dict([("width", Attr::float(w)), ("height", Attr::float(h))]),
            );
        }
        if !node.class_members.is_empty() {
            if let Attr::Array(items) = columns_payload(&node.class_members) {
                op = op.with_attr("member", drawing_ir::features::members(items));
            }
        }
        if !node.columns.is_empty() {
            op = op.with_attr(
                "entity",
                drawing_ir::features::entity(node.label.clone(), columns_payload(&node.columns)),
            );
        }
        if let Some(style) = style_to_attr(&node.style) {
            op = op.with_attr("style", style);
        }
        if !node.sequence.is_empty() {
            op = op.with_attr("sequence", Attr::Dict(node.sequence.clone()));
        }
        let mut metadata = BTreeMap::new();
        if let Some(tooltip) = node.props.get("tooltip") {
            metadata.insert("tooltip".to_string(), Attr::str(tooltip.clone()));
        }
        if let Some(link) = node.props.get("link")
            && let Some(link) = normalize_and_validate_d2_link(link)
        {
            metadata.insert("URL".to_string(), Attr::str(link));
        }
        if !metadata.is_empty() {
            op = op.with_attr("metadata", Attr::Dict(metadata));
        }
        let op = with_span(op, node.line, node.col);
        let ssa = em.push(op, "diagram.node");
        node_ssa[ni] = ssa;
    }

    let mut edge_ssa: Vec<ValueId> = Vec::with_capacity(lower.edges.len());
    for edge in &lower.edges {
        let mut d2 = BTreeMap::new();
        d2.insert("arrow".to_string(), Attr::str(edge.arrow.clone()));
        d2.insert(
            "from".to_string(),
            Attr::str(
                edge.from_node
                    .map(|i| lower.nodes[i].key.clone())
                    .unwrap_or_else(|| edge.from_id.clone()),
            ),
        );
        d2.insert(
            "to".to_string(),
            Attr::str(
                edge.to_node
                    .map(|i| lower.nodes[i].key.clone())
                    .unwrap_or_else(|| edge.to_id.clone()),
            ),
        );
        let mut d2_props = edge.props.clone();
        if edge.label_kind != "plain" {
            d2_props.insert("label_kind".to_string(), edge.label_kind.clone());
        }
        d2.insert("props".to_string(), attr_map_from_strings(&d2_props));
        let (tail, tail_ty) = match edge.from_node {
            Some(index) => (node_ssa[index], "diagram.node"),
            None => (
                *cluster_ssa
                    .get(&edge.from_id)
                    .expect("d2 edge source cluster has an emitted op"),
                "diagram.cluster",
            ),
        };
        let (head, head_ty) = match edge.to_node {
            Some(index) => (node_ssa[index], "diagram.node"),
            None => (
                *cluster_ssa
                    .get(&edge.to_id)
                    .expect("d2 edge target cluster has an emitted op"),
                "diagram.cluster",
            ),
        };
        let mut op = Operation::new("diagram.edge")
            .with_attr("page_id", Attr::str(page_id))
            .with_attr("id", Attr::str(edge.id.clone()))
            .with_operand(tail, Type::new(tail_ty))
            .with_operand(head, Type::new(head_ty))
            .with_attr("edge_kind", Attr::str(edge.edge_kind.clone()))
            .with_attr("relation_kind", Attr::str(edge.relation_kind.clone()))
            .with_attr("d2_edge", Attr::Dict(d2))
            .with_attr("provenance", provenance(edge.line, edge.col));
        if let Some(label) = &edge.label {
            op = op.with_attr("label", Attr::str(label.clone()));
        }
        if let Some(style) = edge_style_string(&edge.props) {
            op = op.with_attr("style", Attr::str(style));
        }
        if edge.seq_group.is_some() {
            let seq = drawing_ir::features::sequence_message(
                "message",
                Some(edge.arrow.as_str()),
                edge.arrow.starts_with('<'),
                edge.sequence_number,
                None,
                None,
            );
            op = op.with_attr("sequence", seq);
            if edge.edge_kind == "directed" {
                op = op.with_attr("edge_kind", Attr::str("message"));
            }
        }
        let op = with_span(op, edge.line, edge.col);
        edge_ssa.push(em.push(op, "diagram.edge"));
    }

    for text in &lower.texts {
        let mut op = Operation::new("diagram.text")
            .with_attr("page_id", Attr::str(page_id))
            .with_attr("id", Attr::str(text.id.clone()))
            .with_attr("text_kind", Attr::str(text.text_kind.clone()))
            .with_attr("content", Attr::str(text.content.clone()))
            .with_attr("provenance", provenance(text.line, text.col));
        if let Some(language) = &text.language {
            op = op.with_attr("language", Attr::str(language.clone()));
        }
        let op = with_span(op, text.line, text.col);
        em.push(op, "diagram.text");
    }

    // Root metadata: semantic values live on a typed d2.metadata op.
    let mut meta_attrs = BTreeMap::new();
    if let Some(direction) = lower.root_props.get("direction") {
        meta_attrs.insert("direction".to_string(), Attr::str(direction.clone()));
    }
    if let Some(layout) = lower.root_props.get("layout") {
        meta_attrs.insert("layout".to_string(), Attr::str(layout.clone()));
    }
    if let Some(shape) = lower.root_props.get("shape") {
        meta_attrs.insert("shape".to_string(), Attr::str(shape.clone()));
    }
    if let Some(width) = lower.root_props.get("width") {
        meta_attrs.insert("width".to_string(), Attr::str(width.clone()));
    }
    if let Some(height) = lower.root_props.get("height") {
        meta_attrs.insert("height".to_string(), Attr::str(height.clone()));
    }
    if !lower.var_attrs.is_empty() {
        meta_attrs.insert("vars".to_string(), Attr::Dict(lower.var_attrs.clone()));
    }
    if !lower.classes.is_empty() {
        let mut classes = BTreeMap::new();
        for (name, props) in &lower.classes {
            classes.insert(name.clone(), attr_map_from_strings(props));
        }
        meta_attrs.insert("classes".to_string(), Attr::Dict(classes));
    }
    if !lower.root_props.is_empty() {
        meta_attrs.insert(
            "root_props".to_string(),
            attr_map_from_strings(&lower.root_props),
        );
    }
    if !meta_attrs.is_empty() {
        let op = with_span(
            Operation::new("d2.metadata")
                .with_attr("metadata", Attr::Dict(meta_attrs))
                .with_attr("provenance", provenance(1, 1)),
            1,
            1,
        );
        em.push(op, "d2.metadata");
    }

    for (node_idx, node) in lower.nodes.iter().enumerate() {
        let shape = node.shape.as_deref().unwrap_or("");
        let target_ssa = node_ssa[node_idx];
        if shape == "sql_table" {
            let mut table = BTreeMap::new();
            table.insert("name".to_string(), Attr::str(node.label.clone()));
            table.insert("key".to_string(), Attr::str(node.key.clone()));
            table.insert("columns".to_string(), columns_payload(&node.columns));
            let op = with_span(
                Operation::new("d2.sql_table")
                    .with_operand(target_ssa, Type::new("diagram.node"))
                    .with_attr("table", Attr::Dict(table))
                    .with_attr("provenance", provenance(node.line, node.col)),
                node.line,
                node.col,
            );
            em.push(op, "d2.sql_table");
        } else if shape == "class" {
            let mut class = BTreeMap::new();
            class.insert("name".to_string(), Attr::str(node.label.clone()));
            class.insert("key".to_string(), Attr::str(node.key.clone()));
            class.insert("members".to_string(), columns_payload(&node.class_members));
            let op = with_span(
                Operation::new("d2.class")
                    .with_operand(target_ssa, Type::new("diagram.node"))
                    .with_attr("class", Attr::Dict(class))
                    .with_attr("provenance", provenance(node.line, node.col)),
                node.line,
                node.col,
            );
            em.push(op, "d2.class");
        }
        if node.icon.is_some() || shape == "image" {
            let mut image = BTreeMap::new();
            image.insert("key".to_string(), Attr::str(node.key.clone()));
            let href = node.icon.clone().unwrap_or_else(|| node.label.clone());
            image.insert("href".to_string(), Attr::str(href));
            if let Some(icon) = &node.icon {
                image.insert("icon".to_string(), Attr::str(icon.clone()));
            }
            if let Some(w) = node.width {
                image.insert("width".to_string(), Attr::float(w));
            }
            if let Some(h) = node.height {
                image.insert("height".to_string(), Attr::float(h));
            }
            let op = with_span(
                Operation::new("d2.image")
                    .with_operand(target_ssa, Type::new("diagram.node"))
                    .with_attr("image", Attr::Dict(image))
                    .with_attr("provenance", provenance(node.line, node.col)),
                node.line,
                node.col,
            );
            em.push(op, "d2.image");
        }
    }

    for group in &lower.seq_groups {
        let mut sequence = BTreeMap::new();
        sequence.insert("shape".to_string(), Attr::str("sequence_diagram"));
        if let Some(key) = &group.key {
            sequence.insert("key".to_string(), Attr::str(key.clone()));
        }
        let mut op = Operation::new("d2.sequence")
            .with_attr("sequence", Attr::Dict(sequence))
            .with_attr("provenance", provenance(group.line, group.col));
        for idx in &group.participants {
            if let Some(ssa) = node_ssa.get(*idx) {
                op = op.with_operand(*ssa, Type::new("diagram.node"));
            }
        }
        for idx in &group.messages {
            if let Some(ssa) = edge_ssa.get(*idx) {
                op = op.with_operand(*ssa, Type::new("diagram.edge"));
            }
        }
        if let Some(cluster_id) = &group.cluster_id
            && let Some(ssa) = cluster_ssa.get(cluster_id)
        {
            op = op.with_operand(*ssa, Type::new("diagram.cluster"));
        }
        let op = with_span(op, group.line, group.col);
        em.push(op, "d2.sequence");
    }

    let doc_result = em.next;
    let document = Operation::new("diagram.document")
        .with_attr("kind", Attr::str(FRONTEND_ID))
        .with_attr("name", Attr::str("d2-root"))
        .with_attr("source_frontend", Attr::str(FRONTEND_ID))
        .with_attr("canvas", canvas)
        .with_attr("provenance", provenance(1, 1))
        .with_region(em.ops)
        .with_result(doc_result, Type::new("diagram.document"));
    Module::new(vec![document])
}

fn layout_options_from_props(props: &BTreeMap<String, String>) -> Option<Attr> {
    let mut map = BTreeMap::new();
    if let Some(direction) = props.get("direction") {
        let rankdir = match direction.trim().to_ascii_lowercase().as_str() {
            "right" | "lr" => "LR",
            "left" | "rl" => "RL",
            "up" | "bt" => "BT",
            "down" | "tb" => "TB",
            _ => "TB",
        };
        map.insert("rankdir".to_string(), Attr::str(rankdir));
        map.insert("d2_direction".to_string(), Attr::str(direction.clone()));
    }
    if let Some(layout) = props.get("layout") {
        map.insert("d2_layout".to_string(), Attr::str(layout.clone()));
    }
    for key in [
        "grid-rows",
        "grid-columns",
        "grid-gap",
        "vertical-gap",
        "horizontal-gap",
    ] {
        if let Some(value) = props.get(key) {
            if let Some(v) = parse_finite_f64(value) {
                map.insert(key.replace('-', "_"), Attr::float(v));
            }
        }
    }
    if map.is_empty() {
        None
    } else {
        map.insert("profile".to_string(), Attr::str(LAYOUT_PROFILE));
        Some(Attr::Dict(map))
    }
}

fn collect_var_entries(ast: &AstBlock) -> BTreeMap<String, AstEntry> {
    let mut vars = BTreeMap::new();
    for entry in ast.entries() {
        if entry.key.quoted || entry.key.raw() != "vars" {
            continue;
        }
        if let Some(block) = &entry.block {
            for var_entry in block.entries() {
                vars.insert(var_entry.key.raw(), var_entry.clone());
            }
        }
    }
    vars
}

fn expand_spread_target(target: &str) -> Option<&str> {
    let inner = target.strip_prefix("${")?.strip_suffix('}')?;
    let trimmed = inner.trim();
    (!trimmed.is_empty()).then_some(trimmed)
}

fn expand_array_label(label: &mut LabelValue, vars: &BTreeMap<String, AstEntry>, depth: usize) {
    if depth > 16 || label.kind != ValueKind::Array {
        return;
    }
    let mut out = String::new();
    let chars: Vec<char> = label.text.chars().collect();
    let mut i = 0usize;
    let mut in_quote: Option<char> = None;
    while i < chars.len() {
        let ch = chars[i];
        if let Some(q) = in_quote {
            out.push(ch);
            if ch == '\\' && i + 1 < chars.len() {
                out.push(chars[i + 1]);
                i += 2;
                continue;
            }
            if ch == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        if ch == '"' || ch == '\'' {
            in_quote = Some(ch);
            out.push(ch);
            i += 1;
            continue;
        }
        if ch == '.'
            && i + 3 < chars.len()
            && chars[i + 1] == '.'
            && chars[i + 2] == '.'
            && chars[i + 3] == '$'
            && i + 4 < chars.len()
            && chars[i + 4] == '{'
        {
            let mut j = i + 5;
            let mut name = String::new();
            while j < chars.len() && chars[j] != '}' {
                name.push(chars[j]);
                j += 1;
            }
            if j < chars.len() && chars[j] == '}' {
                let key = name.trim();
                if let Some(var_entry) = vars.get(key)
                    && let Some(label_value) = &var_entry.label
                {
                    let mut replacement = label_value.text.clone();
                    if label_value.kind == ValueKind::Array {
                        let t = replacement.trim();
                        if let Some(inner) = t.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                            replacement = inner.trim().to_string();
                        }
                    }
                    if replacement.trim().is_empty() {
                        // Drop any trailing separator before the spread.
                        let trimmed = out.trim_end();
                        out = trimmed.strip_suffix(';').unwrap_or(trimmed).to_string();
                    } else {
                        let trimmed = out.trim_end();
                        if !trimmed.is_empty() && !trimmed.ends_with([';', ',']) {
                            out.push(';');
                        }
                        out.push_str(&replacement);
                    }
                    i = j + 1;
                    continue;
                }
            }
        }
        out.push(ch);
        i += 1;
    }
    label.text = out.trim().to_string();
}

fn expand_block(
    block: &AstBlock,
    vars: &BTreeMap<String, AstEntry>,
    depth: usize,
) -> Result<AstBlock, FrontendError> {
    let mut out = AstBlock::default();
    for stmt in &block.stmts {
        match stmt {
            Stmt::Entry(entry) => {
                let mut entry = entry.clone();
                if let Some(label) = entry.label.as_mut() {
                    expand_array_label(label, vars, depth);
                }
                if let Some(nested) = &entry.block {
                    entry.block = Some(expand_block(nested, vars, depth)?);
                }
                out.stmts.push(Stmt::Entry(entry));
            }
            Stmt::Edge(edge) => {
                let mut edge = edge.clone();
                if let Some(label) = edge.label.as_mut() {
                    expand_array_label(label, vars, depth);
                }
                if let Some(nested) = &edge.block {
                    edge.block = Some(expand_block(nested, vars, depth)?);
                }
                out.stmts.push(Stmt::Edge(edge));
            }
            Stmt::EdgeGroup(group) => {
                let mut group = group.clone();
                if let Some(label) = group.label.as_mut() {
                    expand_array_label(label, vars, depth);
                }
                if let Some(nested) = &group.block {
                    group.block = Some(expand_block(nested, vars, depth)?);
                }
                out.stmts.push(Stmt::EdgeGroup(group));
            }
            Stmt::Spread(spread) => {
                if depth >= 16 {
                    return Err(FrontendError::new(
                        FRONTEND_ID,
                        "D2 spread recursion depth exceeded",
                    ));
                }
                let Some(name) = expand_spread_target(&spread.target) else {
                    out.stmts.push(Stmt::Spread(spread.clone()));
                    continue;
                };
                let Some(var_entry) = vars.get(name) else {
                    out.stmts.push(Stmt::Spread(spread.clone()));
                    continue;
                };
                if let Some(var_block) = &var_entry.block {
                    let expanded = expand_block(var_block, vars, depth + 1)?;
                    out.stmts.extend(expanded.stmts);
                } else if let Some(label) = &var_entry.label {
                    out.stmts.push(Stmt::Entry(AstEntry {
                        key: var_entry.key.clone(),
                        label: Some(label.clone()),
                        block: None,
                        line: var_entry.line,
                        col: var_entry.col,
                    }));
                }
            }
        }
    }
    Ok(out)
}

fn d2_glob_segment(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let mut dp = vec![vec![false; t.len() + 1]; p.len() + 1];
    dp[0][0] = true;
    for i in 0..=p.len() {
        for j in 0..=t.len() {
            if !dp[i][j] {
                continue;
            }
            if i < p.len() && p[i] == '*' {
                dp[i + 1][j] = true;
                if j < t.len() {
                    dp[i][j + 1] = true;
                }
            } else if i < p.len() && j < t.len() && p[i] == t[j] {
                dp[i + 1][j + 1] = true;
            }
        }
    }
    dp[p.len()][t.len()]
}

fn d2_glob_matches(pattern: &str, name: &str) -> bool {
    let p = pattern.trim();
    if p == "**" || p == "*" {
        return true;
    }
    if p.contains("**") {
        return true;
    }
    d2_glob_segment(p, name)
}

fn parse_source(
    source: &str,
    options: &FrontendOptions,
) -> Result<VerifiedModule<'static>, FrontendError> {
    let mut parser = Parser::new(source);
    let ast = parser.parse_file()?;
    let vars = collect_var_entries(&ast);
    let ast = expand_block(&ast, &vars, 0)?;
    let mut lowerer = Lowerer::new(&ast, options)?;
    lowerer.lower_root(&ast)?;
    let module = build_module(&lowerer);
    VerifiedModule::verify(module).map_err(|errors| {
        let details = errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ");
        FrontendError::new(
            FRONTEND_ID,
            format!("d2 frontend produced invalid Drawing IR: {details}"),
        )
    })
}

// ===========================================================================
// Shared DrawIR materializer + SVG smoke path
// ===========================================================================

fn body_dict<'a>(op: &'a Operation) -> Option<&'a BTreeMap<String, Attr>> {
    let attr = match op.name.as_str() {
        "diagram.cluster" => "d2_cluster",
        "diagram.node" => "d2_node",
        "diagram.edge" => "d2_edge",
        _ => "body",
    };
    match op.attrs.get(attr) {
        Some(Attr::Dict(map)) => Some(map),
        _ => None,
    }
}

/// Lower an already verified D2 (diagram.*) module into a verified DrawIR
/// token through the shared diagram -> layout -> draw lowering (T-080).
pub fn materialize_draw_module_verified(
    module: &VerifiedModule<'_>,
) -> Result<VerifiedModule<'static>, FrontendError> {
    let module_ref = module.as_module();
    let doc = module_ref
        .ops
        .iter()
        .find(|op| op.name == "diagram.document")
        .ok_or_else(|| FrontendError::new(FRONTEND_ID, "module has no diagram.document root"))?;
    if let Some(kind) = attr_str(doc.attrs.get("kind"))
        && kind != FRONTEND_ID
    {
        return Err(FrontendError::new(
            FRONTEND_ID,
            format!("diagram.document kind '{kind}' is not d2"),
        ));
    }
    let engine = crate::ir_lowering::layout_engine_for_module(
        module_ref,
        crate::dialect_profile::DialectProfile::D2,
    )
    .ok_or_else(|| {
        FrontendError::new(
            FRONTEND_ID,
            "no layout engine compiled into this build for D2 lowering",
        )
    })?;
    crate::ir_lowering::lower_verified_diagram_module(
        module,
        engine,
        &drawing_ir::layout_bridge::LayoutEngineOptions::default(),
    )
    .map(|lowered| lowered.draw_module)
    .map_err(|err| err.into_frontend_error(FRONTEND_ID))
}

/// Lower a verified D2 (diagram.*) module into a verified DrawIR draw.scene
/// through the shared diagram -> layout -> draw lowering (T-080).
pub fn materialize_draw_module(module: &Module) -> Result<Module, FrontendError> {
    let verified = VerifiedModule::verify_ref(module).map_err(|errors| {
        let details = errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ");
        FrontendError::new(
            FRONTEND_ID,
            format!("cannot materialize invalid Drawing IR: {details}"),
        )
    })?;
    materialize_draw_module_verified(&verified).map(VerifiedModule::into_module)
}

/// Parse D2 source and return its DrawIR smoke materialization.
pub fn parse_d2_to_draw_module(source: &str) -> Result<Module, FrontendError> {
    let diagram = parse_source(source, &FrontendOptions::default())?;
    materialize_draw_module_verified(&diagram).map(VerifiedModule::into_module)
}

/// D2's frontend lowering sequence as a local pass schedule (T-074b).
///
/// `verify-diagram` checks the parsed `diagram.*` module at the trust
/// boundary, then `diagram-to-draw` materializes the shared DrawIR/SceneIR.
/// The same functions are used by the non-scheduled helpers below; this
/// schedule is the executable form consumed by the PassManager.
pub fn d2_lowering_schedule() -> Schedule {
    Schedule::new()
        .with_pass(Pass::new("d2.verify-diagram"))
        .with_pass(Pass::new("diagram.to-draw"))
}

struct D2VerifyDiagramPass;

impl IrModulePass for D2VerifyDiagramPass {
    fn name(&self) -> &str {
        "d2.verify-diagram"
    }

    fn run(&mut self, module: &mut Module, _ctx: &mut PassContext<'_>) -> Result<(), PassError> {
        verify_at_boundary(module).map_err(|errors| PassError::Verification {
            pass: self.name().to_string(),
            errors: errors.iter().map(ToString::to_string).collect(),
        })
    }
}

struct D2MaterializePass;

impl IrModulePass for D2MaterializePass {
    fn name(&self) -> &str {
        "diagram.to-draw"
    }

    fn run(&mut self, module: &mut Module, _ctx: &mut PassContext<'_>) -> Result<(), PassError> {
        let draw = materialize_draw_module(module).map_err(|err| PassError::Failed {
            pass: self.name().to_string(),
            message: err.to_string(),
        })?;
        *module = draw;
        Ok(())
    }
}

/// Run D2's local lowering schedule over a parsed module.
pub fn lower_d2_module_scheduled(module: &Module) -> Result<Module, FrontendError> {
    let mut manager = IrPassManager::new();
    manager.register_ir(D2VerifyDiagramPass);
    manager.register_ir(D2MaterializePass);
    let mut working = module.clone();
    manager
        .run(&mut working, &d2_lowering_schedule())
        .map_err(|err| {
            FrontendError::new(FRONTEND_ID, format!("D2 lowering schedule failed: {err}"))
        })?;
    Ok(working)
}

pub(crate) fn wrap_d2_viewport(svg: String) -> String {
    let Some(svg_start) = svg.find("<svg") else {
        return svg;
    };
    let Some(open_end) = svg[svg_start..].find('>').map(|i| svg_start + i) else {
        return svg;
    };
    let open = &svg[svg_start..=open_end];
    let attr = |name: &str| -> Option<String> {
        let needle = format!("{name}=\"");
        let start = open.find(&needle)? + needle.len();
        let end = open[start..].find('"')? + start;
        Some(open[start..end].to_string())
    };
    let Some(width) = attr("width") else {
        return svg;
    };
    let Some(height) = attr("height") else {
        return svg;
    };
    if attr("viewBox").is_none() {
        return svg;
    }
    let body_end = svg.rfind("</svg>").unwrap_or(svg.len());
    let body = &svg[open_end + 1..body_end];
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" preserveAspectRatio=\"xMinYMin meet\" viewBox=\"0 0 {width} {height}\">{open}{body}</svg></svg>"
    )
}

/// Lower a parsed D2 module to DrawIR and render SVG through the default
/// scene-plugin path after one boundary verification.
pub fn render_diagram_module_svg(module: &Module) -> Result<String, FrontendError> {
    let verified = VerifiedModule::verify_ref(module).map_err(|errors| {
        let details = errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ");
        FrontendError::new(
            FRONTEND_ID,
            format!("cannot materialize invalid Drawing IR: {details}"),
        )
    })?;
    render_diagram_module_svg_verified(&verified)
}

/// Verified-module render without repeating boundary verification.
pub fn render_diagram_module_svg_verified(
    module: &VerifiedModule<'_>,
) -> Result<String, FrontendError> {
    crate::ir_lowering::render_d2_scene_plugin_svg(module.as_module())
        .map_err(|err| FrontendError::new(FRONTEND_ID, err.to_string()))
}

/// Parse D2 source and render SVG via the shared DrawIR/SVG path.
pub fn parse_and_render_svg(source: &str) -> Result<String, FrontendError> {
    let module = parse_source(source, &FrontendOptions::default())?;
    render_diagram_module_svg_verified(&module)
}

// ===========================================================================
// cgraph / layout registry bridge (profile=d2)
// ===========================================================================

fn sanitize_name(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        out.push_str("unnamed");
    }
    out
}

fn map_shape(shape: Option<&str>) -> Option<&'static str> {
    let raw = shape?.trim().to_ascii_lowercase();
    let mapped = match raw.as_str() {
        "sql_table" | "sql-table" => "sql_table",
        "rectangle" | "rect" | "square" => "box",
        "circle" => "circle",
        "oval" | "ellipse" => "ellipse",
        "diamond" => "diamond",
        "hexagon" => "hexagon",
        "cylinder" | "stored_data" | "stored-data" | "database" => "cylinder",
        "cloud" => "cloud",
        "triangle" => "triangle",
        "parallelgram" | "parallelogram" => "parallelogram",
        "class" => "record",
        "package" | "container" => "box",
        "plaintext" | "text" => "plaintext",
        _ => return None,
    };
    Some(mapped)
}

/// Project a verified D2 Drawing IR module into a cgraph Graph suitable for
/// the existing shared layout engine registry. The graph carries the
/// profile=d2 compatibility profile and materializes clusters as subgraphs,
/// nodes as cgraph nodes, and node-to-node edges (container-ended edges stay
/// in the IR but are skipped here because cgraph edges require node endpoints).
pub fn d2_module_to_graph(module: &Module) -> Result<Graph, FrontendError> {
    verify_at_boundary(module).map_err(|errors| {
        let details = errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ");
        FrontendError::new(
            FRONTEND_ID,
            format!("cannot convert invalid D2 Drawing IR: {details}"),
        )
    })?;
    let view = crate::graph_view::DiagramGraphView::new(module, FRONTEND_ID)?;
    if let Some(kind) = attr_str(view.document.attrs.get("kind"))
        && kind != FRONTEND_ID
    {
        return Err(FrontendError::new(
            FRONTEND_ID,
            format!("diagram.document kind '{kind}' is not d2"),
        ));
    }
    let body = view.body;
    let mut facade = crate::graph_view::GraphFacade::new(GraphKind::Digraph, "d2", false);
    facade
        .graph_mut()
        .set_local_graph_attr(&[], "profile", LAYOUT_PROFILE, false);
    facade.declare_node_edge_attrs(&[
        "label",
        "shape",
        "image",
        "style",
        "fillcolor",
        "color",
        "penwidth",
        "fontcolor",
        "fontsize",
        "opacity",
        "fontweight",
        "columns",
        "sequence-role",
        "sequence-kind",
        "sequence-type",
        "dir",
        "width",
        "height",
        "pos",
    ]);

    if let Some(meta) = body.iter().find(|op| op.name == "d2.metadata") {
        if let Some(Attr::Dict(payload)) = meta.attrs.get("metadata") {
            if let Some(direction) = attr_str(payload.get("direction")) {
                let rankdir = match direction.trim().to_ascii_lowercase().as_str() {
                    "right" | "lr" => "LR",
                    "left" | "rl" => "RL",
                    "up" | "bt" => "BT",
                    _ => "TB",
                };
                facade
                    .graph_mut()
                    .set_local_graph_attr(&[], "rankdir", rankdir, false);
                facade
                    .graph_mut()
                    .set_local_graph_attr(&[], "direction", direction, false);
            }
            if let Some(layout) = attr_str(payload.get("layout")) {
                facade
                    .graph_mut()
                    .set_local_graph_attr(&[], "layout", layout, false);
            }
            if let Some(Attr::Dict(root_props)) = payload.get("root_props") {
                for key in ["grid-rows", "grid-columns", "grid-gap"] {
                    if let Some(value) = attr_str(root_props.get(key)) {
                        facade.graph_mut().set_local_graph_attr(
                            &[],
                            &key.replace('-', "_"),
                            value,
                            false,
                        );
                    }
                }
            }
        }
    }

    for cluster in &view.clusters {
        let id = cluster.id.clone();
        let parent_path = cluster
            .parent_id
            .as_deref()
            .and_then(|pid| facade.cluster_path(pid))
            .cloned()
            .unwrap_or_default();
        let body_map = body_dict(cluster.op);
        let key = body_map.and_then(|m| attr_str(m.get("key"))).unwrap_or(&id);
        let mut name = format!("cluster_{}", sanitize_name(key));
        if facade
            .graph()
            .subgraph(&parent_path)
            .subgraphs
            .iter()
            .any(|g| g.name() == name)
        {
            name = format!("cluster_{}_{}", sanitize_name(key), sanitize_name(&id));
        }
        let path = facade.open_cluster_at(&id, &parent_path, &name, false);
        if let Some(label) = attr_str(cluster.op.attrs.get("label")) {
            facade
                .graph_mut()
                .set_local_graph_attr(&path, "label", label, false);
        }
        if let Some(Attr::Dict(style)) = cluster.op.attrs.get("style") {
            for (k, v) in style {
                if let Some(s) = attr_str(Some(v)) {
                    match k.as_str() {
                        "fill" => {
                            facade
                                .graph_mut()
                                .set_local_graph_attr(&path, "fillcolor", s, false)
                        }
                        "stroke" => facade
                            .graph_mut()
                            .set_local_graph_attr(&path, "color", s, false),
                        _ => {}
                    }
                }
            }
        }
    }

    for node_view in &view.nodes {
        let op = node_view.op;
        let id = node_view.id.clone();
        let body_map = body_dict(op);
        let key = body_map
            .and_then(|m| attr_str(m.get("key")))
            .unwrap_or(&id)
            .to_string();
        let name = if key.is_empty() { id.clone() } else { key };
        let node_idx =
            facade.add_node_in_cluster(&id, node_view.parent_id.as_deref(), &name, false);
        let mut props = BTreeMap::new();
        let mut columns_attr = None;
        if let Some(map) = body_map {
            if let Some(Attr::Dict(prop_map)) = map.get("props") {
                for (k, v) in prop_map {
                    if let Some(s) = attr_str(Some(v)) {
                        props.insert(k.clone(), s.to_string());
                    }
                }
            }
            if let Some(Attr::Array(columns)) = map.get("columns") {
                let cols: Vec<String> = columns
                    .iter()
                    .filter_map(|col| {
                        if let Attr::Dict(m) = col {
                            let name = attr_str(m.get("name"))?;
                            let ty = attr_str(m.get("type")).unwrap_or("");
                            Some(if ty.is_empty() {
                                name.to_string()
                            } else {
                                format!("{name}:{ty}")
                            })
                        } else {
                            None
                        }
                    })
                    .collect();
                if !cols.is_empty() {
                    columns_attr = Some(cols.join(","));
                }
            }
        }
        let node = facade.node_mut(node_idx);
        if let Some(label) = attr_str(op.attrs.get("label")) {
            node.attrs.set("label", label);
        }
        if let Some(shape) = map_shape(attr_str(op.attrs.get("shape"))) {
            node.attrs.set("shape", shape);
        }
        if let Some(icon) = attr_str(op.attrs.get("icon")) {
            node.attrs.set("image", icon);
        }
        if let Some(kind) = attr_str(op.attrs.get("element_kind")) {
            if kind == "actor" {
                node.attrs.set("sequence-role", "actor");
            }
        }
        if let Some(columns) = columns_attr {
            node.attrs.set("shape", "sql_table");
            node.attrs.set("columns", &columns);
        }
        crate::graph_view::apply_style_props(&mut node.attrs, &props);
    }

    let value_ids = view.value_ids(module);
    for (idx, edge_view) in view.edges.iter().enumerate() {
        let op = edge_view.op;
        let source = view.edge_endpoint_id(op, 0, &value_ids).unwrap_or_default();
        let target = view.edge_endpoint_id(op, 1, &value_ids).unwrap_or_default();
        let (Some(tail), Some(head)) = (facade.node_id(&source), facade.node_id(&target)) else {
            continue;
        };
        let mut attrs = AttrList::default();
        if let Some(label) = attr_str(op.attrs.get("label")) {
            attrs.set("label", label);
        }
        let edge_kind = attr_str(op.attrs.get("edge_kind")).unwrap_or("directed");
        let arrow = body_dict(op)
            .and_then(|m| attr_str(m.get("arrow")))
            .unwrap_or("");
        match edge_kind {
            "undirected" => {
                attrs.set("dir", "none");
            }
            "bidirected" => {
                attrs.set("dir", "both");
            }
            _ => {
                if arrow.starts_with('<') && !arrow.ends_with('>') {
                    attrs.set("dir", "back");
                }
            }
        }
        if op.attrs.contains_key("sequence") {
            attrs.set("sequence-kind", "message");
            attrs.set("sequence-type", "message");
        }
        if let Some(map) = body_dict(op) {
            if let Some(Attr::Dict(props)) = map.get("props") {
                let mut prop_map = BTreeMap::new();
                for (k, v) in props {
                    if let Some(s) = attr_str(Some(v)) {
                        prop_map.insert(k.clone(), s.to_string());
                    }
                }
                crate::graph_view::apply_style_props(&mut attrs, &prop_map);
                if let Some(color) = prop_map.get("style.stroke") {
                    attrs.set("color", color);
                }
            }
        }
        facade.push_edge_root(Edge {
            tail,
            head,
            key: format!("e{idx}"),
            attrs,
        });
    }
    Ok(facade.finish())
}

/// Convert verified D2 IR to its cgraph bridge Graph and dispatch through the
/// existing gvc layout/profile registry. Fails closed for engines or profiles
/// that are not compiled/available.
pub fn layout_d2_module_with_engine(
    module: &Module,
    engine: Engine,
) -> Result<Graph, FrontendError> {
    let mut graph = d2_module_to_graph(module)?;
    gvc::layout(&mut graph, engine).map_err(|err| {
        FrontendError::new(
            FRONTEND_ID,
            format!(
                "layout engine '{}' failed for D2 IR: {err:?}",
                engine.name()
            ),
        )
    })?;
    Ok(graph)
}

/// Lay out a D2 IR module through the shared cgraph layout registry and
/// render the result through the existing rich SVG backend.
pub fn render_d2_module_with_engine(
    module: &Module,
    engine: Engine,
) -> Result<String, FrontendError> {
    let graph = layout_d2_module_with_engine(module, engine)?;
    let mut out = Vec::new();
    render_cgraph_svg(&graph, &mut out, true)
        .map_err(|err| FrontendError::new(FRONTEND_ID, format!("SVG render failed: {err}")))?;
    String::from_utf8(out)
        .map_err(|err| FrontendError::new(FRONTEND_ID, format!("SVG output is not UTF-8: {err}")))
}

#[cfg(test)]
mod label_metrics_tests {
    use super::*;
    use crate::common::text_metrics::{
        DEFAULT_FONT_FAMILY, GraphvizTextMetrics, measure_label_lines,
    };
    use drawing_ir::text_metrics::{FontSpec, MemoizedMetrics};

    #[test]
    fn preview_labels_measure_and_reuse_the_shared_memo() {
        let metrics = MemoizedMetrics::new(GraphvizTextMetrics);
        let font = FontSpec::new(DEFAULT_FONT_FAMILY, 12.0, false, false).expect("valid font");
        let short = vec!["ab".to_string()];
        let long = vec!["a much longer preview label".to_string()];
        let short_extent = measure_label_lines(&metrics, &font, &short);
        let long_extent = measure_label_lines(&metrics, &font, &long);
        assert!(long_extent.width > short_extent.width);
        let big = FontSpec::new(DEFAULT_FONT_FAMILY, 18.0, false, false).expect("valid font");
        let big_extent = measure_label_lines(&metrics, &big, &short);
        assert_ne!(short_extent, big_extent);
        let bold = FontSpec::new(DEFAULT_FONT_FAMILY, 12.0, true, false).expect("valid font");
        let bold_extent = measure_label_lines(&metrics, &bold, &short);
        assert_ne!(short_extent, bold_extent);
        let misses_before = metrics.misses();
        let again = measure_label_lines(&metrics, &font, &short);
        assert_eq!(short_extent, again);
        assert_eq!(metrics.misses(), misses_before);
        assert!(metrics.hits() >= 1);
    }

    fn d2_box_width(module: &Module) -> f64 {
        let scene = &module.ops[0];
        for op in &scene.regions[0].ops {
            if op.name != "draw.shape" {
                continue;
            }
            if let (Some(Attr::Str(id)), Some(Attr::Dict(geom))) =
                (op.attrs.get("id"), op.attrs.get("geometry"))
                && id.starts_with("node-shape")
                && let Some(Attr::Float(width)) = geom.get("width")
            {
                return *width;
            }
        }
        panic!("no node shape");
    }

    #[test]
    fn materializer_sizes_boxes_from_measured_labels() {
        let short = parse_d2_to_draw_module("a: A").expect("short d2");
        let long_label = "W".repeat(80);
        let long = parse_d2_to_draw_module(&format!("a: {long_label}")).expect("long d2");
        let short_w = d2_box_width(&short);
        let long_w = d2_box_width(&long);
        assert!(long_w > short_w, "{long_w} <= {short_w}");
        assert!(long_w > 200.0, "long label box should grow: {long_w}");
    }
    #[test]
    fn local_lowering_schedule_matches_direct_materializer() {
        let module = parse_d2_to_module("a -> b: label").expect("parse d2");
        let direct = materialize_draw_module(&module).expect("direct draw");
        let scheduled = lower_d2_module_scheduled(&module).expect("scheduled draw");
        assert_eq!(
            drawing_ir::print_generic(&scheduled),
            drawing_ir::print_generic(&direct)
        );
        assert_eq!(d2_lowering_schedule().entries.len(), 2);
    }
}

#[cfg(test)]
mod scene_route_tests {
    use super::*;

    fn legacy_render(module: &Module) -> String {
        let verified = VerifiedModule::verify_ref(module).expect("verify");
        let draw = materialize_draw_module_verified(&verified).expect("legacy materialize");
        let svg = drawing_ir::render_svg_str_verified(&draw).expect("legacy render");
        wrap_d2_viewport(svg)
    }

    #[test]
    fn default_render_matches_legacy_materializer_for_graph_grid_and_sequence() {
        for (name, source) in [
            ("graph", "a -> b\n"),
            (
                "grid",
                "direction: down\ngrid-rows: 1\ngrid-columns: 2\na\nb\n",
            ),
            ("sequence", "shape: sequence_diagram\na -> b: hello\n"),
        ] {
            let module = parse_d2_to_module(source).expect("d2 parse");
            let legacy = legacy_render(&module);
            let rendered = render_diagram_module_svg(&module).expect("default render");
            assert_eq!(rendered, legacy, "D2 {name} legacy parity");
        }
    }
}
