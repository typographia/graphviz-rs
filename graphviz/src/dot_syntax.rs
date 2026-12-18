//! Generated DOT syntax pre-scan: tokens/spans over the cgraph lexer and a PEG
//! matcher driven by the committed `dot_syntax_gen` tables.
//!
//! The declarative grammar (`tools/parser-gen/grammars/dot.gram`) is compiled
//! by `tools/parser-gen` into `dot_syntax_gen.rs`; this module contains only
//! the generic PEG interpreter and token/span bridge.  It does not read grammar
//! files at runtime and does not replace the cgraph parser: `DotFrontend` runs
//! this pre-scan first and keeps cgraph as the byte-parity/semantic authority.

use crate::cgraph::lexer::{EdgeOp, LexError, Lexer, Tok};
use crate::dot_syntax_gen::{self, Expr, Terminal};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::rc::Rc;

/// Bounded recursion for the pre-scan PEG matcher; the cgraph parser remains
/// authoritative for valid inputs deeper than this (compatibility fallback).
const MAX_DEPTH: u32 = 512;

/// Token classes produced by the cgraph lexer (spellings live in `DotToken`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DotTokenKind {
    Id,
    Num,
    Str,
    Html,
    DirectedEdge,
    UndirectedEdge,
    Minus,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Semi,
    Colon,
    Eq,
    Plus,
    Eof,
}

impl DotTokenKind {
    /// Short diagnostic name for this token class.
    pub fn name(self) -> &'static str {
        match self {
            DotTokenKind::Id => "identifier",
            DotTokenKind::Num => "number",
            DotTokenKind::Str => "quoted string",
            DotTokenKind::Html => "HTML string",
            DotTokenKind::DirectedEdge => "directed edge operator",
            DotTokenKind::UndirectedEdge => "undirected edge operator",
            DotTokenKind::Minus => "minus",
            DotTokenKind::LBrace => "{",
            DotTokenKind::RBrace => "}",
            DotTokenKind::LBracket => "[",
            DotTokenKind::RBracket => "]",
            DotTokenKind::Comma => ",",
            DotTokenKind::Semi => ";",
            DotTokenKind::Colon => ":",
            DotTokenKind::Eq => "=",
            DotTokenKind::Plus => "+",
            DotTokenKind::Eof => "end of input",
        }
    }
}

/// One DOT token with its decoded/raw text and source span.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DotToken {
    pub kind: DotTokenKind,
    pub text: String,
    pub line: u32,
    pub column: u32,
    pub offset: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DotSyntaxErrorKind {
    Lexical,
    Syntax,
}

/// Deterministic lexical/syntax diagnostic with a 1-based line/column span.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DotSyntaxError {
    pub kind: DotSyntaxErrorKind,
    pub message: String,
    pub line: u32,
    pub column: u32,
    pub offset: u32,
}

impl fmt::Display for DotSyntaxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} (line {}, column {})",
            self.message, self.line, self.column
        )
    }
}

impl std::error::Error for DotSyntaxError {}

/// One matched grammar rule with its token span and child rule nodes.
#[derive(Debug)]
pub struct DotParseNode {
    pub rule: u16,
    pub start_token: usize,
    pub end_token: usize,
    pub children: Vec<Rc<DotParseNode>>,
}

impl DotParseNode {
    /// Grammar rule name (from the generated rule table).
    pub fn rule_name(&self) -> &'static str {
        dot_syntax_gen::RULES[self.rule as usize].name
    }
}

/// Successful generated tokenization + syntax parse tree.
#[derive(Debug)]
pub struct DotParse {
    pub tokens: Vec<DotToken>,
    pub tree: Rc<DotParseNode>,
}

/// Generated DOT keyword table (derived from the declarative grammar).
pub fn keyword_table() -> &'static [&'static str] {
    dot_syntax_gen::KEYWORDS
}

/// Generated DOT literal table (derived from the declarative grammar).
pub fn literal_table() -> &'static [&'static str] {
    dot_syntax_gen::LITERALS
}

fn saturating_u32(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

fn lexical_error(err: &LexError) -> DotSyntaxError {
    let message = if err.msg.is_empty() {
        "DOT lexical error".to_string()
    } else {
        format!("DOT lexical error: {}", err.msg)
    };
    DotSyntaxError {
        kind: DotSyntaxErrorKind::Lexical,
        message,
        line: saturating_u32(err.line).max(1),
        column: saturating_u32(err.col).max(1),
        offset: 0,
    }
}

fn tokenize(source: &str) -> Result<Vec<DotToken>, DotSyntaxError> {
    let mut lexer = Lexer::new(source);
    let mut tokens = Vec::new();
    loop {
        let tok = lexer.next_tok().map_err(|e| lexical_error(&e))?;
        let is_eof = tok == Tok::Eof;
        let line = saturating_u32(lexer.token_line()).max(1);
        let column = saturating_u32(lexer.token_column()).max(1);
        let offset = saturating_u32(lexer.token_start());
        let (kind, text) = match tok {
            Tok::Id(text) => (DotTokenKind::Id, text),
            Tok::Num(_, raw) => (DotTokenKind::Num, raw),
            Tok::Str(text) => (DotTokenKind::Str, text),
            Tok::Html(text) => (DotTokenKind::Html, text),
            Tok::EdgeOp(EdgeOp::Directed) => (DotTokenKind::DirectedEdge, "->".to_string()),
            Tok::EdgeOp(EdgeOp::Undirected) => (DotTokenKind::UndirectedEdge, "--".to_string()),
            Tok::EdgeOp(EdgeOp::Minus) => (DotTokenKind::Minus, "-".to_string()),
            Tok::LBrace => (DotTokenKind::LBrace, "{".to_string()),
            Tok::RBrace => (DotTokenKind::RBrace, "}".to_string()),
            Tok::LBracket => (DotTokenKind::LBracket, "[".to_string()),
            Tok::RBracket => (DotTokenKind::RBracket, "]".to_string()),
            Tok::Comma => (DotTokenKind::Comma, ",".to_string()),
            Tok::Semi => (DotTokenKind::Semi, ";".to_string()),
            Tok::Colon => (DotTokenKind::Colon, ":".to_string()),
            Tok::Eq => (DotTokenKind::Eq, "=".to_string()),
            Tok::Plus => (DotTokenKind::Plus, "+".to_string()),
            Tok::Eof => (DotTokenKind::Eof, String::new()),
        };
        tokens.push(DotToken {
            kind,
            text,
            line,
            column,
            offset,
        });
        if is_eof {
            break;
        }
    }
    Ok(tokens)
}

fn terminal_expected(terminal: Terminal) -> &'static str {
    match terminal {
        Terminal::Id => "identifier",
        Terminal::Num => "number",
        Terminal::Str => "string",
        Terminal::Html => "HTML string",
        Terminal::EndOfInput => "end of input",
    }
}

struct Matched {
    end: usize,
    nodes: Vec<Rc<DotParseNode>>,
}

type MemoValue = Option<(usize, Rc<DotParseNode>)>;

struct ParseState<'a> {
    tokens: &'a [DotToken],
    memo: BTreeMap<(u16, usize), MemoValue>,
    furthest: usize,
    expected: BTreeSet<String>,
    depth_exceeded: bool,
}

impl<'a> ParseState<'a> {
    fn record_failure(&mut self, pos: usize, expected: &str) {
        let clamped = pos.min(self.tokens.len().saturating_sub(1));
        if clamped > self.furthest || self.expected.is_empty() {
            if clamped > self.furthest {
                self.furthest = clamped;
                self.expected.clear();
            }
            self.expected.insert(expected.to_string());
        } else if clamped == self.furthest {
            self.expected.insert(expected.to_string());
        }
    }

    fn is_keyword(&self, text: &str) -> bool {
        dot_syntax_gen::KEYWORDS
            .iter()
            .any(|keyword| text.eq_ignore_ascii_case(keyword))
    }

    fn match_literal(&mut self, id: u16, pos: usize) -> Option<usize> {
        let tok = self.tokens.get(pos)?;
        if dot_syntax_gen::match_literal(id, tok.kind, &tok.text) {
            Some(pos + 1)
        } else {
            let expected = format!("{:?}", dot_syntax_gen::LITERALS[id as usize]);
            self.record_failure(pos, &expected);
            None
        }
    }

    fn match_terminal(&mut self, terminal: Terminal, pos: usize) -> Option<usize> {
        let tok = self.tokens.get(pos)?;
        let matched = match terminal {
            Terminal::Id => tok.kind == DotTokenKind::Id && !self.is_keyword(&tok.text),
            Terminal::Num => tok.kind == DotTokenKind::Num,
            Terminal::Str => tok.kind == DotTokenKind::Str,
            Terminal::Html => tok.kind == DotTokenKind::Html,
            Terminal::EndOfInput => tok.kind == DotTokenKind::Eof,
        };
        if matched {
            Some(pos + 1)
        } else {
            self.record_failure(pos, terminal_expected(terminal));
            None
        }
    }

    fn match_rule(&mut self, rule: u16, pos: usize, depth: u32) -> MemoValue {
        if let Some(cached) = self.memo.get(&(rule, pos)) {
            return cached.clone();
        }
        if depth > MAX_DEPTH {
            self.depth_exceeded = true;
            self.record_failure(pos, "bounded nesting");
            return None;
        }
        let root = dot_syntax_gen::RULES[rule as usize].root;
        let result = self.match_expr(root, pos, depth + 1).map(|matched| {
            let node = Rc::new(DotParseNode {
                rule,
                start_token: pos,
                end_token: matched.end,
                children: matched.nodes,
            });
            (matched.end, node)
        });
        self.memo.insert((rule, pos), result.clone());
        result
    }

    fn match_expr(&mut self, expr_idx: u16, pos: usize, depth: u32) -> Option<Matched> {
        if depth > MAX_DEPTH {
            self.depth_exceeded = true;
            self.record_failure(pos, "bounded nesting");
            return None;
        }
        match dot_syntax_gen::EXPRS[expr_idx as usize] {
            Expr::Literal(id) => self.match_literal(id, pos).map(|end| Matched {
                end,
                nodes: Vec::new(),
            }),
            Expr::Terminal(terminal) => self.match_terminal(terminal, pos).map(|end| Matched {
                end,
                nodes: Vec::new(),
            }),
            Expr::Rule(rule) => self
                .match_rule(rule, pos, depth + 1)
                .map(|(end, node)| Matched {
                    end,
                    nodes: vec![node],
                }),
            Expr::Sequence(start, count) => {
                let mut cur = pos;
                let mut nodes = Vec::new();
                for offset in 0..count {
                    let child = dot_syntax_gen::CHILDREN[(start + offset as u32) as usize];
                    let matched = self.match_expr(child, cur, depth + 1)?;
                    cur = matched.end;
                    nodes.extend(matched.nodes);
                }
                Some(Matched { end: cur, nodes })
            }
            Expr::Choice(start, count) => {
                for offset in 0..count {
                    let child = dot_syntax_gen::CHILDREN[(start + offset as u32) as usize];
                    if let Some(matched) = self.match_expr(child, pos, depth + 1) {
                        return Some(matched);
                    }
                }
                None
            }
            Expr::Optional(child) => {
                Some(self.match_expr(child, pos, depth + 1).unwrap_or(Matched {
                    end: pos,
                    nodes: Vec::new(),
                }))
            }
            Expr::Repeat(child) => {
                let first = self.match_expr(child, pos, depth + 1)?;
                let mut end = first.end;
                let mut nodes = first.nodes;
                loop {
                    match self.match_expr(child, end, depth + 1) {
                        Some(matched) if matched.end > end => {
                            end = matched.end;
                            nodes.extend(matched.nodes);
                        }
                        _ => break,
                    }
                }
                Some(Matched { end, nodes })
            }
            Expr::OptionalRepeat(child) => {
                let mut end = pos;
                let mut nodes = Vec::new();
                loop {
                    match self.match_expr(child, end, depth + 1) {
                        Some(matched) if matched.end > end => {
                            end = matched.end;
                            nodes.extend(matched.nodes);
                        }
                        _ => break,
                    }
                }
                Some(Matched { end, nodes })
            }
        }
    }

    fn syntax_error(&self) -> DotSyntaxError {
        let index = self.furthest.min(self.tokens.len().saturating_sub(1));
        let token = &self.tokens[index];
        let found = if token.kind == DotTokenKind::Eof {
            "end of input".to_string()
        } else {
            format!("{} {:?}", token.kind.name(), token.text)
        };
        let expected = if self.expected.is_empty() {
            String::new()
        } else {
            format!(
                "; expected {}",
                self.expected.iter().cloned().collect::<Vec<_>>().join(", ")
            )
        };
        let prefix = if self.depth_exceeded {
            "DOT syntax error (nesting limit exceeded)"
        } else {
            "DOT syntax error"
        };
        DotSyntaxError {
            kind: DotSyntaxErrorKind::Syntax,
            message: format!(
                "{prefix} at line {}, column {}: unexpected {found}{expected}",
                token.line, token.column
            ),
            line: token.line,
            column: token.column,
            offset: token.offset,
        }
    }
}

/// Tokenize and parse DOT source with the generated grammar tables.  Returns a
/// deterministic token stream, parse tree and spans, or a lexical/syntax error
/// carrying the offending 1-based line/column.
pub fn parse_dot_syntax(source: &str) -> Result<DotParse, DotSyntaxError> {
    let tokens = tokenize(source)?;
    let mut state = ParseState {
        tokens: &tokens,
        memo: BTreeMap::new(),
        furthest: 0,
        expected: BTreeSet::new(),
        depth_exceeded: false,
    };
    let result = state.match_rule(dot_syntax_gen::DOCUMENT_RULE, 0, 0);
    match result {
        Some((end, tree)) if end == tokens.len() => Ok(DotParse { tokens, tree }),
        Some((end, _)) => {
            state.record_failure(end, "end of input");
            Err(state.syntax_error())
        }
        None => Err(state.syntax_error()),
    }
}
