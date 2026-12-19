//! Recursive pass-pipeline text parser.
//!
//! Grammar (whitespace-insensitive, trailing commas accepted):
//!
//! ```text
//! pipeline := "module(" entries ")"          // optional root wrapper
//!           | entries
//! entries  := entry ("," entry)*
//! entry    := pass | anchor "(" entries ")"
//! pass     := IDENT ("(" options ")")?
//! options  := option ("," option)*
//! option   := IDENT "=" (IDENT | QUOTED)
//! anchor   := "module" | "page" | "cluster" | "component"
//! ```
//!
//! Anchors are scheduling data, never IR.  A `page(...)`, `cluster(...)` or
//! `component(...)` entry becomes `Entry::Nested` and is expanded once per
//! anchor exposed by the execution scope.  The textual anchor carries the
//! wildcard id `"*"`; the concrete id is supplied by the scope when the
//! nested schedule runs.

use drawing_ir::pass::{Anchor, Entry, Pass, PassOptions, Schedule};
use std::fmt;

/// Pipeline parse failure with a byte position for diagnostics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    pub position: usize,
    pub message: String,
}

impl ParseError {
    fn new(position: usize, message: impl Into<String>) -> ParseError {
        ParseError {
            position,
            message: message.into(),
        }
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "at byte {}: {}", self.position, self.message)
    }
}

impl std::error::Error for ParseError {}

/// Parse one pipeline text form into a recursive [`Schedule`].
pub fn parse_pipeline(input: &str) -> Result<Schedule, ParseError> {
    let mut parser = Parser::new(input);
    parser.skip_ws();
    if parser.at_anchor("module") && parser.anchor_has_paren() {
        parser.bump_anchor("module");
        parser.expect(b'(')?;
        let schedule = parser.parse_entries(Some(b')'))?;
        parser.expect(b')')?;
        parser.skip_ws();
        if !parser.at_end() {
            return Err(parser.error("trailing input after module(...) pipeline"));
        }
        if schedule.is_empty() {
            return Err(parser.error("empty pass pipeline"));
        }
        return Ok(schedule);
    }
    let schedule = parser.parse_entries(None)?;
    parser.skip_ws();
    if !parser.at_end() {
        let ch = parser.peek().map(char::from).unwrap_or('\0');
        return Err(parser.error(format!("unexpected character '{ch}'")));
    }
    if schedule.is_empty() {
        return Err(parser.error("empty pass pipeline"));
    }
    Ok(schedule)
}

fn is_anchor(name: &str) -> bool {
    matches!(name, "module" | "page" | "cluster" | "component")
}

fn anchor_for(name: &str) -> Anchor {
    match name {
        "module" => Anchor::Module,
        "page" => Anchor::page("*"),
        "cluster" => Anchor::cluster("*"),
        "component" => Anchor::component("*"),
        other => unreachable!("not an anchor: {other}"),
    }
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(input: &'a str) -> Parser<'a> {
        Parser {
            bytes: input.as_bytes(),
            pos: 0,
        }
    }

    fn error(&self, message: impl Into<String>) -> ParseError {
        ParseError::new(self.pos, message)
    }

    fn at_end(&self) -> bool {
        self.pos >= self.bytes.len()
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn bump(&mut self) {
        if !self.at_end() {
            self.pos += 1;
        }
    }

    fn skip_ws(&mut self) {
        while self.peek().is_some_and(|b| b.is_ascii_whitespace()) {
            self.bump();
        }
    }

    fn at_anchor(&self, name: &str) -> bool {
        let rest = &self.bytes[self.pos..];
        rest.starts_with(name.as_bytes())
            && rest.get(name.len()).is_none_or(|&b| {
                !(b.is_ascii_alphanumeric() || b == b'_' || b == b'.' || b == b'-')
            })
    }

    fn anchor_has_paren(&self) -> bool {
        let mut at = self.pos;
        while self
            .bytes
            .get(at)
            .is_some_and(|&b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
        {
            at += 1;
        }
        while self.bytes.get(at).is_some_and(|b| b.is_ascii_whitespace()) {
            at += 1;
        }
        self.bytes.get(at) == Some(&b'(')
    }

    fn bump_anchor(&mut self, name: &str) {
        for _ in 0..name.len() {
            self.bump();
        }
    }

    fn expect(&mut self, ch: u8) -> Result<(), ParseError> {
        self.skip_ws();
        if self.peek() == Some(ch) {
            self.bump();
            Ok(())
        } else {
            Err(self.error(format!("expected '{}'", ch as char)))
        }
    }

    fn parse_ident(&mut self) -> Result<String, ParseError> {
        self.skip_ws();
        let start = self.pos;
        match self.peek() {
            Some(b) if b.is_ascii_alphabetic() || b == b'_' => self.bump(),
            _ => return Err(self.error("expected pass or option identifier")),
        }
        while self
            .peek()
            .is_some_and(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
        {
            self.bump();
        }
        Ok(String::from_utf8_lossy(&self.bytes[start..self.pos]).into_owned())
    }

    fn parse_entries(&mut self, stop: Option<u8>) -> Result<Schedule, ParseError> {
        let mut entries = Vec::new();
        loop {
            self.skip_ws();
            if let Some(stop) = stop {
                if self.peek() == Some(stop) {
                    break;
                }
            } else if self.at_end() {
                break;
            }
            if self.peek() == Some(b',') {
                return Err(self.error("unexpected ',' before an entry"));
            }
            entries.push(self.parse_entry()?);
            self.skip_ws();
            if self.peek() == Some(b',') {
                self.bump();
                continue;
            }
            break;
        }
        Ok(Schedule { entries })
    }

    fn parse_entry(&mut self) -> Result<Entry, ParseError> {
        let name = self.parse_ident()?;
        self.skip_ws();
        let has_paren = self.peek() == Some(b'(');
        if is_anchor(&name) {
            if !has_paren {
                return Err(self.error(format!("scope anchor '{name}' requires '(' entries ')'")));
            }
            self.bump();
            let schedule = self.parse_entries(Some(b')'))?;
            self.expect(b')')?;
            return Ok(Entry::Nested {
                anchor: anchor_for(&name),
                schedule,
            });
        }
        if !has_paren {
            return Ok(Entry::Pass(Pass::new(name)));
        }
        self.bump();
        let options = self.parse_options()?;
        self.expect(b')')?;
        Ok(Entry::Pass(Pass { name, options }))
    }

    fn parse_options(&mut self) -> Result<PassOptions, ParseError> {
        let mut options = PassOptions::new();
        loop {
            self.skip_ws();
            if self.peek() == Some(b')') {
                break;
            }
            let key = self.parse_ident()?;
            self.skip_ws();
            if self.peek() != Some(b'=') {
                return Err(self.error(format!("expected '=' after option '{key}'")));
            }
            self.bump();
            self.skip_ws();
            let value = self.parse_option_value()?;
            if options.get(&key).is_some() {
                return Err(self.error(format!("duplicate option '{key}'")));
            }
            options.insert(key, value);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.bump(),
                Some(b')') => break,
                _ => return Err(self.error("expected ',' or ')' in option list")),
            }
        }
        Ok(options)
    }

    fn parse_option_value(&mut self) -> Result<String, ParseError> {
        if self.peek() == Some(b'"') {
            return self.parse_quoted();
        }
        let start = self.pos;
        while self
            .peek()
            .is_some_and(|b| !b.is_ascii_whitespace() && b != b',' && b != b')')
        {
            self.bump();
        }
        if self.pos == start {
            return Err(self.error("expected option value"));
        }
        Ok(String::from_utf8_lossy(&self.bytes[start..self.pos]).into_owned())
    }

    fn parse_quoted(&mut self) -> Result<String, ParseError> {
        debug_assert_eq!(self.peek(), Some(b'"'));
        self.bump();
        let mut out = Vec::new();
        loop {
            let Some(b) = self.peek() else {
                return Err(self.error("unterminated quoted option value"));
            };
            self.bump();
            match b {
                b'"' => {
                    return String::from_utf8(out)
                        .map_err(|_| self.error("quoted option value is not valid UTF-8"));
                }
                b'\\' => {
                    let Some(esc) = self.peek() else {
                        return Err(self.error("unterminated option escape"));
                    };
                    self.bump();
                    match esc {
                        b'"' => out.push(b'"'),
                        b'\\' => out.push(b'\\'),
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        other => {
                            return Err(self.error(format!(
                                "unknown escape '\\{}' in option value",
                                other as char
                            )));
                        }
                    }
                }
                other => out.push(other),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_atomic_and_nested_schedule() {
        let schedule =
            parse_pipeline("module(pass(a=1, b=\"x,y\"), page(pass2), cluster(noop))").unwrap();
        assert_eq!(schedule.entries.len(), 3);
        match &schedule.entries[0] {
            Entry::Pass(pass) => {
                assert_eq!(pass.name, "pass");
                assert_eq!(pass.options.get("a"), Some("1"));
                assert_eq!(pass.options.get("b"), Some("x,y"));
            }
            other => panic!("unexpected {other:?}"),
        }
        match &schedule.entries[1] {
            Entry::Nested { anchor, schedule } => {
                assert_eq!(anchor, &Anchor::page("*"));
                assert_eq!(schedule.entries.len(), 1);
            }
            other => panic!("unexpected {other:?}"),
        }
        match &schedule.entries[2] {
            Entry::Nested { anchor, .. } => assert_eq!(anchor, &Anchor::cluster("*")),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn parses_bare_and_component_forms() {
        let schedule = parse_pipeline("count, component(noop, stats)").unwrap();
        assert_eq!(schedule.entries.len(), 2);
        match &schedule.entries[1] {
            Entry::Nested { anchor, schedule } => {
                assert_eq!(anchor, &Anchor::component("*"));
                assert_eq!(schedule.entries.len(), 2);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn option_maps_are_ordered_and_deterministic() {
        let first = parse_pipeline("pass(z=1, a=2)").unwrap();
        let second = parse_pipeline("pass(a=2, z=1)").unwrap();
        assert_eq!(first, second);
        let Entry::Pass(pass) = &first.entries[0] else {
            panic!("expected a pass entry");
        };
        let keys: Vec<&str> = pass.options.iter().map(|(key, _)| key).collect();
        assert_eq!(keys, ["a", "z"]);
    }

    #[test]
    fn rejects_duplicate_options_and_empty_pipeline() {
        assert!(parse_pipeline("pass(a=1, a=2)").is_err());
        assert!(parse_pipeline("   ").is_err());
    }
}
