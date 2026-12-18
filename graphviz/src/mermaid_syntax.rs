//! Generated Mermaid header syntax pre-scan: header tokenizer and a generic
//! PEG interpreter driven by the committed `mermaid_syntax_gen` tables.
//!
//! The declarative grammar (`tools/parser-gen/grammars/mermaid.gram`) is
//! compiled by `tools/parser-gen` into `mermaid_syntax_gen.rs`; this module
//! contains only the token/span bridge and PEG interpreter.  It does not read
//! grammar files at runtime and does not replace the hand-written diagram
//! semantics: `frontends::mermaid` maps the matched generated header rule to
//! its `MermaidKind` and lowers the rest of the diagram as before.

use crate::mermaid_syntax_gen::{self, Expr, Terminal};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Bounded recursion for the header PEG matcher (the generated grammar is
/// non-recursive; this guards against malformed generator output).
const MAX_DEPTH: u32 = 64;

/// Token classes produced by the Mermaid header tokenizer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MermaidTokenKind {
    /// Leading ASCII-alphanumeric header word (matched against generated keywords).
    Word,
    /// Remaining header text after the leading word (trimmed; preserved verbatim).
    Tail,
    /// End-of-input sentinel.
    Eof,
}

impl MermaidTokenKind {
    /// Short diagnostic name for this token class.
    pub fn name(self) -> &'static str {
        match self {
            MermaidTokenKind::Word => "header word",
            MermaidTokenKind::Tail => "header text",
            MermaidTokenKind::Eof => "end of input",
        }
    }
}

/// One Mermaid header token with its text and position in the trimmed line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MermaidToken {
    pub kind: MermaidTokenKind,
    pub text: String,
    /// Byte offset within the trimmed header line.
    pub offset: u32,
    /// 1-based character column within the trimmed header line.
    pub column: u32,
}

/// One matched grammar rule with its token span and child node indices into
/// the parse arena.
#[derive(Debug)]
pub struct MermaidParseNode {
    pub rule: u16,
    pub start_token: usize,
    pub end_token: usize,
    pub children: Vec<u32>,
}

impl MermaidParseNode {
    /// Grammar rule name (from the generated rule table).
    pub fn rule_name(&self) -> &'static str {
        mermaid_syntax_gen::RULES[self.rule as usize].name
    }
}

/// Deterministic generated-parser diagnostic with a header column span.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MermaidHeaderError {
    pub message: String,
    /// Byte offset within the trimmed header line.
    pub offset: u32,
    /// 1-based character column within the trimmed header line.
    pub column: u32,
    /// Token index where the furthest parse failure occurred.
    pub token_index: usize,
    /// Sorted expected literal spellings/terminals at that point.
    pub expected: Vec<&'static str>,
}

impl fmt::Display for MermaidHeaderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (column {})", self.message, self.column)
    }
}

impl std::error::Error for MermaidHeaderError {}

/// Successful generated header parse: token stream, node arena, parse-tree
/// root index, matched keyword rule name and trimmed header remainder.
#[derive(Debug)]
pub struct MermaidHeaderParse {
    pub tokens: Vec<MermaidToken>,
    pub nodes: Vec<MermaidParseNode>,
    pub root: u32,
    pub keyword_rule: &'static str,
    pub rest: String,
}

impl MermaidHeaderParse {
    /// Parse-tree root node (the generated `Document` rule).
    pub fn root(&self) -> &MermaidParseNode {
        &self.nodes[self.root as usize]
    }
}

/// Generated Mermaid header keyword table (derived from the grammar).
pub fn header_keywords() -> &'static [&'static str] {
    mermaid_syntax_gen::KEYWORDS
}

/// Generated Mermaid header literal table (derived from the grammar).
pub fn header_literals() -> &'static [&'static str] {
    mermaid_syntax_gen::LITERALS
}

fn saturating_u32(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

fn tokenize_header(text: &str) -> Vec<MermaidToken> {
    let trimmed = text.trim();
    let word_len = trimmed
        .bytes()
        .take_while(|byte| byte.is_ascii_alphanumeric())
        .count();
    let mut tokens = Vec::with_capacity(3);
    if word_len > 0 {
        tokens.push(MermaidToken {
            kind: MermaidTokenKind::Word,
            text: trimmed.get(..word_len).unwrap_or("").to_string(),
            offset: 0,
            column: 1,
        });
        let tail_raw = trimmed.get(word_len..).unwrap_or("");
        let rest = tail_raw.trim();
        if !rest.is_empty() {
            let offset = word_len + (tail_raw.len() - tail_raw.trim_start().len());
            let column = saturating_u32(trimmed.get(..offset).unwrap_or("").chars().count()) + 1;
            tokens.push(MermaidToken {
                kind: MermaidTokenKind::Tail,
                text: rest.to_string(),
                offset: saturating_u32(offset),
                column,
            });
        }
    } else if !trimmed.is_empty() {
        // Leading punctuation/non-ASCII cannot start a header keyword; emit
        // the text as a tail token so the parser reports it in place.
        tokens.push(MermaidToken {
            kind: MermaidTokenKind::Tail,
            text: trimmed.to_string(),
            offset: 0,
            column: 1,
        });
    }
    tokens.push(MermaidToken {
        kind: MermaidTokenKind::Eof,
        text: String::new(),
        offset: saturating_u32(trimmed.len()),
        column: saturating_u32(trimmed.chars().count()) + 1,
    });
    tokens
}

fn terminal_expected(terminal: Terminal) -> &'static str {
    match terminal {
        Terminal::TailText => "header remainder",
        Terminal::EndOfInput => "end of input",
    }
}

struct Matched {
    end: usize,
    nodes: Vec<u32>,
}

struct ParseState<'a> {
    tokens: &'a [MermaidToken],
    nodes: Vec<MermaidParseNode>,
    memo: BTreeMap<(u16, usize), Option<(usize, u32)>>,
    furthest: usize,
    expected: BTreeSet<&'static str>,
    depth_exceeded: bool,
}

impl<'a> ParseState<'a> {
    fn record_failure(&mut self, pos: usize, expected: &'static str) {
        let clamped = pos.min(self.tokens.len().saturating_sub(1));
        if clamped > self.furthest || self.expected.is_empty() {
            if clamped > self.furthest {
                self.furthest = clamped;
                self.expected.clear();
            }
            self.expected.insert(expected);
        } else if clamped == self.furthest {
            self.expected.insert(expected);
        }
    }

    fn match_literal(&mut self, id: u16, pos: usize) -> Option<usize> {
        let tok = self.tokens.get(pos)?;
        if mermaid_syntax_gen::match_literal(id, tok.kind, &tok.text) {
            Some(pos + 1)
        } else {
            let expected = mermaid_syntax_gen::LITERALS[id as usize];
            self.record_failure(pos, expected);
            None
        }
    }

    fn match_terminal(&mut self, terminal: Terminal, pos: usize) -> Option<usize> {
        let tok = self.tokens.get(pos)?;
        let matched = match terminal {
            Terminal::TailText => tok.kind == MermaidTokenKind::Tail,
            Terminal::EndOfInput => tok.kind == MermaidTokenKind::Eof,
        };
        if matched {
            Some(pos + 1)
        } else {
            self.record_failure(pos, terminal_expected(terminal));
            None
        }
    }

    fn match_rule(&mut self, rule: u16, pos: usize, depth: u32) -> Option<(usize, u32)> {
        if let Some(cached) = self.memo.get(&(rule, pos)) {
            return *cached;
        }
        if depth > MAX_DEPTH {
            self.depth_exceeded = true;
            self.record_failure(pos, "bounded nesting");
            return None;
        }
        let root = mermaid_syntax_gen::RULES[rule as usize].root;
        let result = match self.match_expr(root, pos, depth + 1) {
            Some(matched) => {
                let Ok(node_index) = u32::try_from(self.nodes.len()) else {
                    self.record_failure(pos, "bounded parse tree");
                    self.memo.insert((rule, pos), None);
                    return None;
                };
                self.nodes.push(MermaidParseNode {
                    rule,
                    start_token: pos,
                    end_token: matched.end,
                    children: matched.nodes,
                });
                Some((matched.end, node_index))
            }
            None => None,
        };
        self.memo.insert((rule, pos), result);
        result
    }

    fn match_expr(&mut self, expr_idx: u16, pos: usize, depth: u32) -> Option<Matched> {
        if depth > MAX_DEPTH {
            self.depth_exceeded = true;
            self.record_failure(pos, "bounded nesting");
            return None;
        }
        match mermaid_syntax_gen::EXPRS[expr_idx as usize] {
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
                    let child = mermaid_syntax_gen::CHILDREN[(start + offset as u32) as usize];
                    let matched = self.match_expr(child, cur, depth + 1)?;
                    cur = matched.end;
                    nodes.extend(matched.nodes);
                }
                Some(Matched { end: cur, nodes })
            }
            Expr::Choice(start, count) => {
                for offset in 0..count {
                    let child = mermaid_syntax_gen::CHILDREN[(start + offset as u32) as usize];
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

    fn syntax_error(&self) -> MermaidHeaderError {
        let index = self.furthest.min(self.tokens.len().saturating_sub(1));
        let token = &self.tokens[index];
        let found = if token.kind == MermaidTokenKind::Eof {
            "end of input".to_string()
        } else {
            format!("{} {:?}", token.kind.name(), token.text)
        };
        let expected: Vec<&'static str> = self.expected.iter().copied().collect();
        let expected_text = if expected.is_empty() {
            String::new()
        } else {
            format!("; expected {}", expected.join(", "))
        };
        let prefix = if self.depth_exceeded {
            "Mermaid header syntax error (nesting limit exceeded)"
        } else {
            "Mermaid header syntax error"
        };
        MermaidHeaderError {
            message: format!(
                "{prefix} at column {}: unexpected {found}{expected_text}",
                token.column
            ),
            offset: token.offset,
            column: token.column,
            token_index: index,
            expected,
        }
    }
}

fn keyword_rule(nodes: &[MermaidParseNode], root: u32) -> Option<&'static str> {
    let root_node = nodes.get(root as usize)?;
    let header = root_node
        .children
        .first()
        .and_then(|index| nodes.get(*index as usize))?;
    if header.rule_name() != "Header" {
        return None;
    }
    header
        .children
        .first()
        .and_then(|index| nodes.get(*index as usize))
        .map(|node| node.rule_name())
}

/// Tokenize and parse a Mermaid header line with the generated grammar tables.
/// Returns a deterministic token stream, parse tree, matched keyword rule and
/// trimmed header remainder, or a column-spanned diagnostic.
pub fn parse_header(text: &str) -> Result<MermaidHeaderParse, MermaidHeaderError> {
    let tokens = tokenize_header(text);
    let mut state = ParseState {
        tokens: &tokens,
        nodes: Vec::new(),
        memo: BTreeMap::new(),
        furthest: 0,
        expected: BTreeSet::new(),
        depth_exceeded: false,
    };
    let result = state.match_rule(mermaid_syntax_gen::DOCUMENT_RULE, 0, 0);
    match result {
        Some((end, root)) if end == tokens.len() => {
            let Some(rule) = keyword_rule(&state.nodes, root) else {
                return Err(MermaidHeaderError {
                    message: "Mermaid header syntax error: generated grammar did not match a header keyword".to_string(),
                    offset: 0,
                    column: 1,
                    token_index: 0,
                    expected: Vec::new(),
                });
            };
            let rest = tokens
                .iter()
                .find(|tok| tok.kind == MermaidTokenKind::Tail)
                .map(|tok| tok.text.clone())
                .unwrap_or_default();
            let nodes = std::mem::take(&mut state.nodes);
            drop(state);
            Ok(MermaidHeaderParse {
                tokens,
                nodes,
                root,
                keyword_rule: rule,
                rest,
            })
        }
        Some((end, _)) => {
            state.record_failure(end, "end of input");
            Err(state.syntax_error())
        }
        None => Err(state.syntax_error()),
    }
}
