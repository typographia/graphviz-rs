//! DOT lexer: a rule-for-rule port of Graphviz 16.1.0 `lib/cgraph/scan.l`
use std::fmt;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeOp {
    Directed,
    Undirected,
    Minus,
}
#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    Id(String),
    Num(f64, String),
    Str(String),
    Html(String),
    EdgeOp(EdgeOp),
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
#[derive(Debug, Clone, PartialEq)]
pub struct LexError {
    pub line: usize,
    pub col: usize,
    pub msg: String,
}
impl fmt::Display for LexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (line {}, column {})", self.msg, self.line, self.col)
    }
}
impl std::error::Error for LexError {}
const BOM: &[u8] = &[0xef, 0xbb, 0xbf];
const BOM_PROJECTED: &[u8] = &[0xc3, 0xaf, 0xc2, 0xbb, 0xc2, 0xbf];
const YY_BUF_SIZE: usize = 16384;
fn string_starting(prefix: char, sbuf: &[u8]) -> Option<String> {
    if sbuf.is_empty() {
        return None;
    }
    let mut end = sbuf.len().min(80);
    while end > 0 && std::str::from_utf8(&sbuf[..end]).is_err() {
        end -= 1;
    }
    Some(format!(
        "\nString starting:{prefix}{}",
        String::from_utf8_lossy(&sbuf[..end])
    ))
}
fn is_letter(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b >= 0x80
}
fn is_id_char(b: u8) -> bool {
    is_letter(b) || b.is_ascii_digit()
}
fn is_c_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GraphType {
    Digraph,
    Graph,
}
pub struct Lexer<'a> {
    src: &'a [u8],
    pos: usize,
    line: usize,
    line_start: usize,
    graph_type: Option<GraphType>,
    html_nest: u32,
    done: bool,
    error: Option<LexError>,
    sbuf: Vec<u8>,
    eof_sentinel: bool,
    eof_detail: Option<String>,
    warnings: Vec<String>,
    file: Option<String>,
    tok_line: usize,
    tok_start: usize,
    tok_line_start: usize,
}
impl<'a> Lexer<'a> {
    pub fn new(src: &'a str) -> Self {
        Lexer {
            src: src.as_bytes(),
            pos: 0,
            line: 1,
            line_start: 0,
            graph_type: None,
            html_nest: 1,
            done: false,
            error: None,
            sbuf: Vec::new(),
            eof_sentinel: false,
            eof_detail: None,
            warnings: Vec::new(),
            file: None,
            tok_line: 1,
            tok_start: 0,
            tok_line_start: 0,
        }
    }
    pub fn next_tok(&mut self) -> Result<Tok, LexError> {
        if self.done {
            return match self.error.clone() {
                Some(e) => Err(e),
                None => Ok(Tok::Eof),
            };
        }
        match self.scan() {
            Ok(tok) => {
                if tok == Tok::Eof {
                    self.done = true;
                }
                Ok(tok)
            }
            Err(e) => {
                self.done = true;
                self.error = Some(e.clone());
                Err(e)
            }
        }
    }
    pub fn eof_detail(&self) -> Option<&str> {
        self.eof_detail.as_deref()
    }
    pub fn eof_sentinel(&self) -> bool {
        self.eof_sentinel
    }
    pub fn line(&self) -> usize {
        self.line
    }
    pub fn column(&self) -> usize {
        self.column_at(self.pos)
    }
    pub fn token_line(&self) -> usize {
        self.tok_line
    }
    pub fn token_column(&self) -> usize {
        self.column_from(self.tok_line_start, self.tok_start)
    }
    pub fn token_start(&self) -> usize {
        self.tok_start
    }
    pub fn token_line_start(&self) -> usize {
        self.tok_line_start
    }
    pub fn take_warnings(&mut self) -> Vec<String> {
        std::mem::take(&mut self.warnings)
    }
    pub fn file_name(&self) -> Option<&str> {
        self.file.as_deref()
    }
    pub fn set_file_name(&mut self, name: &str) {
        self.file = Some(name.to_string());
    }
    fn scan(&mut self) -> Result<Tok, LexError> {
        self.skip_discarded()?;
        if self.src.get(self.pos).is_none() {
            return Ok(Tok::Eof);
        }
        self.tok_line = self.line;
        self.tok_line_start = self.line_start;
        self.tok_start = self.pos;
        self.token()
    }
    fn skip_discarded(&mut self) -> Result<(), LexError> {
        loop {
            let Some(&b) = self.src.get(self.pos) else {
                return Ok(());
            };
            match b {
                b' ' | b'\t' | b'\r' => self.pos += 1,
                b'\n' => self.advance(1),
                b'/' if self.peek(1) == Some(b'*') => self.skip_block_comment()?,
                b'/' if self.peek(1) == Some(b'/') => self.pos = self.line_end(),
                b'#' => {
                    let at_line_start = self.pos == self.line_start;
                    let end = self.line_end();
                    if at_line_start {
                        self.pp_directive(self.pos + 1, end);
                    }
                    self.pos = end;
                }
                b'\xef' | b'\xc3' if self.bom_len_at(self.pos).is_some() => {
                    let len = self.bom_len_at(self.pos).expect("guarded above");
                    let continues_id = self
                        .src
                        .get(self.pos + len)
                        .copied()
                        .is_some_and(is_id_char);
                    if !continues_id {
                        self.pos += len;
                    } else {
                        return Ok(());
                    }
                }
                _ => return Ok(()),
            }
        }
    }
    fn bom_len_at(&self, pos: usize) -> Option<usize> {
        if self.src[pos..].starts_with(BOM) {
            Some(BOM.len())
        } else if self.src[pos..].starts_with(BOM_PROJECTED) {
            Some(BOM_PROJECTED.len())
        } else {
            None
        }
    }
    fn skip_block_comment(&mut self) -> Result<(), LexError> {
        let body = self.pos + 2;
        match find(&self.src[body..], b"*/") {
            Some(off) => {
                self.pos = body;
                self.advance(off + 2);
                Ok(())
            }
            None => {
                let rest = self.src.len() - body;
                self.pos = body;
                self.advance(rest);
                self.eof_detail = Some(format!(
                    "scanning a /*...*/ comment (missing '*/? longer than {YY_BUF_SIZE}?)"
                ));
                Ok(())
            }
        }
    }
    fn pp_directive(&mut self, hash_end: usize, line_end: usize) {
        let mut p = hash_end;
        if self.src[p..line_end].starts_with(b"line") {
            p += "line".len();
        }
        let s = &self.src[p..line_end];
        let mut i = 0;
        while i < s.len() && is_c_space(s[i]) {
            i += 1;
        }
        let (sign, digits_from) = match s.get(i) {
            Some(b'-') => (-1i64, i + 1),
            Some(b'+') => (1, i + 1),
            _ => (1, i),
        };
        let mut digits_end = digits_from;
        while digits_end < s.len() && s[digits_end].is_ascii_digit() {
            digits_end += 1;
        }
        if digits_end == digits_from {
            return;
        }
        let mut lineno: i64 = 0;
        for &d in &s[digits_from..digits_end] {
            lineno = lineno.saturating_mul(10).saturating_add((d - b'0') as i64);
        }
        lineno *= sign;
        if lineno <= 0 || lineno > i32::MAX as i64 {
            return;
        }
        self.line = lineno as usize - 1;
        let mut j = digits_end;
        while j < s.len() && is_c_space(s[j]) {
            j += 1;
        }
        if s.get(j) == Some(&b'"') {
            match find(&s[j + 1..], b"\"") {
                Some(q) if q > 0 => {
                    self.file = Some(String::from_utf8_lossy(&s[j + 1..j + 1 + q]).into_owned());
                }
                _ => {}
            }
        }
    }
    fn token(&mut self) -> Result<Tok, LexError> {
        let b = self.src[self.pos];
        let tok = match b {
            b'{' => {
                self.pos += 1;
                Tok::LBrace
            }
            b'}' => {
                self.pos += 1;
                Tok::RBrace
            }
            b'[' => {
                self.pos += 1;
                Tok::LBracket
            }
            b']' => {
                self.pos += 1;
                Tok::RBracket
            }
            b',' => {
                self.pos += 1;
                Tok::Comma
            }
            b';' => {
                self.pos += 1;
                Tok::Semi
            }
            b':' => {
                self.pos += 1;
                Tok::Colon
            }
            b'=' => {
                self.pos += 1;
                Tok::Eq
            }
            b'+' => {
                self.pos += 1;
                Tok::Plus
            }
            b'@' => {
                self.pos += 1;
                self.eof_sentinel = true;
                Tok::Eof
            }
            b'"' => {
                self.pos += 1;
                self.sbuf.clear();
                self.scan_qstring()?
            }
            b'<' => {
                self.pos += 1;
                self.html_nest = 1;
                self.sbuf.clear();
                self.scan_hstring()?
            }
            b'-' => self.token_minus(),
            b'0'..=b'9' => self.token_number(),
            b'.' if self.peek(1).is_some_and(|b| b.is_ascii_digit()) => self.token_number(),
            b if is_letter(b) => self.token_name(),
            _ => {
                let at = self.pos;
                let c = String::from_utf8_lossy(&self.src[at..at + 1]).into_owned();
                self.pos = at + 1;
                return Err(self.error_at(at, &format!("near '{c}'")));
            }
        };
        Ok(tok)
    }
    fn token_minus(&mut self) -> Tok {
        let next = self.peek(1);
        if next == Some(b'>') {
            self.pos += 2;
            return Tok::EdgeOp(match self.graph_type {
                Some(GraphType::Digraph) => EdgeOp::Directed,
                _ => EdgeOp::Minus,
            });
        }
        if next == Some(b'-') {
            self.pos += 2;
            return Tok::EdgeOp(match self.graph_type {
                Some(GraphType::Graph) => EdgeOp::Undirected,
                _ => EdgeOp::Minus,
            });
        }
        if self.number_starts_at(self.pos + 1) {
            return self.token_number();
        }
        self.pos += 1;
        Tok::EdgeOp(EdgeOp::Minus)
    }
    fn number_starts_at(&self, p: usize) -> bool {
        match self.src.get(p) {
            Some(b) if b.is_ascii_digit() => true,
            Some(b'.') => self.src.get(p + 1).is_some_and(|b| b.is_ascii_digit()),
            _ => false,
        }
    }
    fn token_number(&mut self) -> Tok {
        let start = self.pos;
        if self.src[self.pos] == b'-' {
            self.pos += 1;
        }
        if self.src[self.pos] == b'.' {
            self.pos += 1;
            while self.src.get(self.pos).is_some_and(|b| b.is_ascii_digit()) {
                self.pos += 1;
            }
        } else {
            while self.src.get(self.pos).is_some_and(|b| b.is_ascii_digit()) {
                self.pos += 1;
            }
            if self.src.get(self.pos) == Some(&b'.') {
                self.pos += 1;
                while self.src.get(self.pos).is_some_and(|b| b.is_ascii_digit()) {
                    self.pos += 1;
                }
            }
        }
        match self.src.get(self.pos) {
            Some(&b'.') => self.pos += 1,
            Some(&b) if is_letter(b) => {
                self.pos += 1;
                while !self.char_boundary(self.pos) {
                    self.pos += 1;
                }
            }
            _ => {}
        }
        let mut end = self.pos;
        let last = self.src[end - 1];
        let first_dot = self.src[start..end].iter().position(|&b| b == b'.');
        let two_dots = first_dot.is_some_and(|d| d + 1 < end - start);
        if (!last.is_ascii_digit() && last != b'.') || (last == b'.' && two_dots) {
            let full = self.text(start, end);
            self.warnings.push(format!("syntax ambiguity - badly delimited number '{}' in line {} of {} splits into two tokens\n", full, self.line, self.file.as_deref().unwrap_or("input")));
            let mut cut = end - 1;
            while cut > start && !self.char_boundary(cut) {
                cut -= 1;
            }
            end = cut;
            self.pos = end;
        }
        let raw = self.text(start, end);
        let value = raw.parse::<f64>().unwrap_or(f64::NAN);
        Tok::Num(value, raw)
    }
    fn char_boundary(&self, pos: usize) -> bool {
        match self.src.get(pos) {
            None => true,
            Some(b) => !(*b & 0xC0 == 0x80),
        }
    }
    fn token_name(&mut self) -> Tok {
        let start = self.pos;
        self.pos += 1;
        while self.src.get(self.pos).copied().is_some_and(is_id_char) {
            self.pos += 1;
        }
        let text = self.text(start, self.pos);
        if self.graph_type.is_none() {
            if text.eq_ignore_ascii_case("graph") {
                self.graph_type = Some(GraphType::Graph);
            } else if text.eq_ignore_ascii_case("digraph") {
                self.graph_type = Some(GraphType::Digraph);
            }
        }
        Tok::Id(text)
    }
    fn scan_qstring(&mut self) -> Result<Tok, LexError> {
        loop {
            let run = self.src.get(self.pos..).map_or(0, |rest| {
                rest.iter()
                    .position(|&b| b == b'"' || b == b'\\' || b == b'\n')
                    .unwrap_or(rest.len())
            });
            if run > 0 {
                self.sbuf
                    .extend_from_slice(&self.src[self.pos..self.pos + run]);
                self.advance(run);
            }
            match self.src.get(self.pos).copied() {
                Some(b'"') => {
                    self.pos += 1;
                    return Ok(Tok::Str(
                        String::from_utf8_lossy(&self.take_sbuf()).into_owned(),
                    ));
                }
                Some(b'\\') => match self.src.get(self.pos + 1).copied() {
                    Some(b'"') => {
                        self.sbuf.push(b'"');
                        self.pos += 2;
                    }
                    Some(b'\\') => {
                        self.sbuf.push(b'\\');
                        self.sbuf.push(b'\\');
                        self.pos += 2;
                    }
                    Some(b'\n') => self.advance(2),
                    _ => {
                        self.sbuf.push(b'\\');
                        self.pos += 1;
                    }
                },
                Some(b'\n') => {
                    self.sbuf.push(b'\n');
                    self.advance(1);
                }
                None => {
                    self.eof_detail = Some(eof_string_detail(
                        '"',
                        "quoted string (missing endquote?",
                        &self.sbuf,
                    ));
                    return Ok(Tok::Eof);
                }
                Some(_) => unreachable!("the run above consumes all other bytes"),
            }
        }
    }
    fn scan_hstring(&mut self) -> Result<Tok, LexError> {
        loop {
            let run = self.src.get(self.pos..).map_or(0, |rest| {
                rest.iter()
                    .position(|&b| b == b'<' || b == b'>' || b == b'\n')
                    .unwrap_or(rest.len())
            });
            if run > 0 {
                self.sbuf
                    .extend_from_slice(&self.src[self.pos..self.pos + run]);
                self.advance(run);
            }
            match self.src.get(self.pos).copied() {
                Some(b'>') => {
                    self.html_nest -= 1;
                    if self.html_nest > 0 {
                        self.sbuf.push(b'>');
                        self.pos += 1;
                    } else {
                        self.pos += 1;
                        return Ok(Tok::Html(
                            String::from_utf8_lossy(&self.take_sbuf()).into_owned(),
                        ));
                    }
                }
                Some(b'<') => {
                    self.html_nest += 1;
                    self.sbuf.push(b'<');
                    self.pos += 1;
                }
                Some(b'\n') => {
                    self.sbuf.push(b'\n');
                    self.advance(1);
                }
                None => {
                    self.eof_detail = Some(eof_string_detail(
                        '<',
                        "HTML string (missing '>'? bad nesting?",
                        &self.sbuf,
                    ));
                    return Ok(Tok::Eof);
                }
                Some(_) => unreachable!("the run above consumes all other bytes"),
            }
        }
    }
    fn take_sbuf(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.sbuf)
    }
    fn advance(&mut self, n: usize) {
        let seg = &self.src[self.pos..self.pos + n];
        let newlines = seg.iter().filter(|&&b| b == b'\n').count();
        if newlines > 0 {
            self.line += newlines;
            let last_nl = seg.iter().rposition(|&b| b == b'\n').unwrap();
            self.line_start = self.pos + last_nl + 1;
        }
        self.pos += n;
    }
    fn peek(&self, off: usize) -> Option<u8> {
        self.src.get(self.pos + off).copied()
    }
    fn line_end(&self) -> usize {
        self.src[self.pos..]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(self.src.len(), |i| self.pos + i)
    }
    fn text(&self, start: usize, end: usize) -> String {
        String::from_utf8_lossy(&self.src[start..end]).into_owned()
    }
    fn column_at(&self, pos: usize) -> usize {
        self.column_from(self.line_start, pos)
    }
    fn column_from(&self, line_start: usize, pos: usize) -> usize {
        let from = line_start.min(pos);
        String::from_utf8_lossy(&self.src[from..pos])
            .chars()
            .count()
            + 1
    }
    fn error_at(&self, pos: usize, detail: &str) -> LexError {
        LexError {
            line: self.line,
            col: self.column_at(pos),
            msg: format!("syntax error in line {} {}", self.line, detail),
        }
    }
}
fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}
#[cold]
fn eof_string_detail(quote: char, desc: &str, sbuf: &[u8]) -> String {
    let mut detail = format!("scanning a {desc} longer than {YY_BUF_SIZE}?)");
    if let Some(extra) = string_starting(quote, sbuf) {
        detail.push_str(&extra);
    }
    detail
}
