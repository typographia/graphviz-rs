//! DOT lexer: a rule-for-rule port of Graphviz 16.1.0 `lib/cgraph/scan.l`
//! (the `aag` flex scanner feeding `lib/cgraph/grammar.y`).
//!
//! The upstream rules are ported one to one, including their flex matching
//! semantics (longest match, ties broken by rule order):
//!
//! | scan.l rule                               | here                                   |
//! |-------------------------------------------|----------------------------------------|
//! | `[@]` `GRAPH_EOF_TOKEN`                    | `Tok::Eof`                             |
//! | `<INITIAL,comment>\n`                      | `line` bookkeeping                     |
//! | `"/*"` … `<comment>` rules                 | block comment, non-nesting             |
//! | `"//".*`                                   | line comment                           |
//! | `^"#".*` / `"#".*`                         | `pp_directive` / discarded             |
//! | `[ \t\r]`, BOM                             | skipped                                |
//! | `"node"` … `"subgraph"`                    | keyword, returned as `Tok::Id` (case-insensitive) |
//! | `"->"` / `"--"`                            | `Tok::EdgeOp` (graph-type dependent)   |
//! | `{NAME}`                                   | `Tok::Id`                              |
//! | `{NUMBER}` + `chkNum`                      | `Tok::Num` (+ warning)                 |
//! | `["]` … `<qstring>` …                      | `Tok::Str`                             |
//! | `[<]` … `<hstring>` …                      | `Tok::Html`                            |
//! | `.`                                        | punctuation, or an error               |
//!
//! Behaviour that is *not* what one might guess, verified against the upstream
//! rules:
//!
//! * Keywords are **case-insensitive**: the reference build generates scan.c
//!   with flex `--case-insensitive` (`lib/cgraph/Makefile.am:34`), and
//!   write.c:196-202's `strcasecmp` TOKENLIST check ("must agree with
//!   scan.l") says the same. Probed: `Graph {a}` parses and canon prints
//!   `graph {`. The token still carries its exact scanned text — the parser
//!   matches it case-insensitively ([`is_keyword`'s twin in `parser.rs`]).
//! * `NUMBER` has no exponent form: `1e-3` lexes as `1`, `e`, `-3`, and
//!   `123abc` / `12.34.56` are split by `chkNum` (with a warning).
//! * Quoted strings are **not** joined across adjacency: `"a" "b"` is two
//!   `Str` tokens (a syntax error for upstream's parser). grammar.y only
//!   concatenates with an explicit `+` (`qatom '+' T_qatom`), so `+` is handed
//!   to the parser as `Tok::Plus`.
//! * `Html` carries the text *between* the outer `<` and `>`; the canonical
//!   writer re-adds the brackets (`agcanonhtmlstr`, `write.c`).
//! * `--`/`->` in the wrong graph type consume both characters but yield
//!   [`EdgeOp::Minus`], the bare `'-'` C hands to its parser.
//! * A literal `@` is upstream's end-of-input sentinel and yields `Tok::Eof`.

use std::fmt;

/// Payload of [`Tok::EdgeOp`] (scan.l's `"->"` and `"--"` rules).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeOp {
    /// `->` scanned in a `digraph` (C returns `T_edgeop`).
    Directed,
    /// `--` scanned in a `graph` (C returns `T_edgeop`).
    Undirected,
    /// The bare `'-'` C returns to its parser — for a lone `-`, for `->` in a
    /// non-digraph, or for `--` in a non-graph. Upstream's parser rejects it
    /// with `syntax error in line N near '-'`; this port keeps it a token so
    /// the parser can produce that same error.
    Minus,
}

/// A DOT token.
#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    /// `{NAME}`, or a keyword. Keywords (`node`, `edge`, `graph`,
    /// `digraph`, `strict`, `subgraph`) come back with their exact scanned
    /// text — any case: the reference build scans them case-insensitively —
    /// and the parser matches that text case-insensitively.
    Id(String),
    /// `{NUMBER}`: the parsed value plus the raw source text. DOT keeps numbers
    /// as strings, so the raw text is what the graph model and the canonical
    /// writer see.
    Num(f64, String),
    /// `T_qatom` from the `qstring` state.
    Str(String),
    /// `T_qatom` from the `hstring` state: the text between the outer `<` and
    /// the matching `>` (brackets excluded; `agcanonhtmlstr` re-adds them).
    Html(String),
    /// `T_edgeop`, or the bare `'-'` (see [`EdgeOp::Minus`]).
    EdgeOp(EdgeOp),
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Semi,
    Colon,
    Eq,
    /// The `+` of `"a" + "b"`; see the module docs for why it exists here.
    Plus,
    /// End of input. Also produced by a literal `@` (upstream's
    /// `GRAPH_EOF_TOKEN`). Once reported, later calls keep returning `Eof`.
    Eof,
}

/// Lexical error, carrying the 1-based line/column where it was detected.
///
/// `msg` mirrors upstream `aagerror` (`"%s in line %d"` in
/// `lib/cgraph/scan.l`), so it already mentions the line; the structured
/// fields are authoritative.
#[derive(Debug, Clone, PartialEq)]
pub struct LexError {
    /// 1-based line number (C `yyextra->line_num`).
    pub line: usize,
    /// 1-based column, counted in characters.
    pub col: usize,
    /// Human-readable description, `aagerror`-style.
    pub msg: String,
}

impl fmt::Display for LexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (line {}, column {})", self.msg, self.line, self.col)
    }
}

impl std::error::Error for LexError {}

/// Byte classes of scan.l (`LETTER`, `DIGIT`, `NAME`).
///
/// `LETTER` is `[A-Za-z_\200-\377]`: every non-ASCII byte is an ID character.
/// Input here is UTF-8, and every byte of a multi-byte character is `>= 0x80`,
/// so byte-wise scanning yields exactly the token boundaries upstream gets.
const BOM: &[u8] = &[0xef, 0xbb, 0xbf];

/// The same BOM as the CLI path spells it. P13 projects the input bytes one
/// char per byte, so the file's `EF BB BF` reaches this scanner as the three
/// chars U+00EF U+00BB U+00BF — whose UTF-8 encoding is `C3 AF C2 BB C2 BF`.
/// Both spellings are recognized; skipping must also advance by the right
/// length (probed: the reference discards a BOM before a non-ID byte —
/// scan.l lists the BOM rule before `{NAME}`, so it wins the 3-byte tie —
/// and lexes it into the `{NAME}` token when an ID char follows, which the
/// `continues_id` check below mirrors).
const BOM_PROJECTED: &[u8] = &[0xc3, 0xaf, 0xc2, 0xbb, 0xc2, 0xbf];

/// flex's buffer size, which `aagerror` quotes in its unterminated-string and
/// unterminated-comment messages (`scan.l`: `YY_BUF_SIZE`).
const YY_BUF_SIZE: usize = 16384;

/// `aagerror`'s "String starting:" line: the buffer accumulated so far, cut to
/// a `%.80s` prefix (C prints raw bytes; here the cut backs up to a character
/// boundary so the message never carries a replacement character).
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

/// scan.l `LETTER`: `[A-Za-z_\200-\377]`.
fn is_letter(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b >= 0x80
}

/// scan.l `{LETTER}|{DIGIT}`: characters an ID may continue with.
fn is_id_char(b: u8) -> bool {
    is_letter(b) || b.is_ascii_digit()
}

/// `isspace`, for `sscanf("%d ...")` semantics in `ppDirective`.
fn is_c_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// Which graph header has been seen (C `yyextra->graphType`, `T_graph` /
/// `T_digraph` in `grammar.y`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GraphType {
    Digraph,
    Graph,
}

/// The DOT lexer over a source string.
///
/// Construct with [`Lexer::new`] and pull tokens with [`Lexer::next_tok`].
pub struct Lexer<'a> {
    src: &'a [u8],
    pos: usize,
    /// C `yyextra->line_num`, 1-based.
    line: usize,
    /// Byte offset of the current line's first character (for columns).
    line_start: usize,
    /// C `yyextra->graphType`: set by the *first* `graph`/`digraph` keyword.
    graph_type: Option<GraphType>,
    /// C `yyextra->html_nest`.
    html_nest: u32,
    /// Whether end-of-input (or a fatal error) has been reported: `next_tok`
    /// then repeats `Tok::Eof` (or the error) instead of scanning on.
    done: bool,
    /// The error that stopped lexing, repeated by later `next_tok` calls.
    error: Option<LexError>,
    /// C `yyextra->Sbuf`: the accumulating `qstring`/`hstring` text.
    sbuf: Vec<u8>,
    /// True when the current Tok::Eof came from the literal at-sign sentinel
    /// (GRAPH_EOF_TOKEN), which is a real consumed character with a position
    /// of its own - unlike a true end of input.
    eof_sentinel: bool,
    /// C's end-of-input behaviour inside a start condition: flex ends the
    /// scan (token 0) instead of reporting a scanner error, and `aagerror`
    /// only learns the state's note later, when the *parser* rejects the
    /// lookahead.  Holds that note (`scanning a quoted string …`) once an
    /// unterminated string or comment has hit end of input.
    eof_detail: Option<String>,
    /// `chkNum` warnings; upstream prints them to stderr via `agwarningf`.
    /// Drained with [`Lexer::take_warnings`].
    warnings: Vec<String>,
    /// C `yyextra->InputFile`, set only by a `#line` directive.
    file: Option<String>,
    /// 1-based line of the most recently returned token's first character
    /// (for the parser's error positions) — C `yyextra->line_num`, which a
    /// `#line` directive renumbers. The column is no longer stored beside it:
    /// it is the token's byte offset (`tok_start`) counted in characters
    /// from its line start (`tok_line_start`) on demand
    /// ([`Lexer::token_column`]), because re-walking the line per token was
    /// the one O(line-length) pass per token (T9 F2).
    tok_line: usize,
    /// Byte offset where the most recently returned token starts (its
    /// `yytext` start in C), recorded at scan time.
    tok_start: usize,
    /// Byte offset of the line the most recently returned token starts on
    /// (the physical line start, i.e. what [`Lexer::column_at`] counts from).
    tok_line_start: usize,
}

impl<'a> Lexer<'a> {
    /// Creates a lexer over `src`.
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

    /// Returns the next token, or the error that stopped lexing. Once an error
    /// (or end of input) has been reported it repeats on every later call.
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

    /// `aagerror`'s start-condition note for an end of input reached inside a
    /// string or comment (see [`Lexer::eof_detail`]); `None` otherwise.
    pub fn eof_detail(&self) -> Option<&str> {
        self.eof_detail.as_deref()
    }

    /// Whether the current Tok::Eof came from the at-sign sentinel (see
    /// [Lexer::eof_sentinel]).
    pub fn eof_sentinel(&self) -> bool {
        self.eof_sentinel
    }

    /// 1-based line of the scanner's current position.
    pub fn line(&self) -> usize {
        self.line
    }

    /// 1-based character column of the scanner's current position.
    pub fn column(&self) -> usize {
        self.column_at(self.pos)
    }

    /// 1-based line of the most recently returned token's first character.
    pub fn token_line(&self) -> usize {
        self.tok_line
    }

    /// 1-based character column of the most recently returned token's first
    /// character, counted from the line the token starts on (never the
    /// scanner's current line, which may already have moved past it).
    pub fn token_column(&self) -> usize {
        self.column_from(self.tok_line_start, self.tok_start)
    }

    /// Byte offset where the most recently returned token starts (`yytext`'s
    /// start in C), recorded by [`Lexer::scan`] at scan time. Before the first
    /// token this is 0, and after the end-of-input `Eof` it stays on the last
    /// real token — `Lexer::scan` records a position only when a token is
    /// produced, which is exactly the stale-position behavior C's empty
    /// `yytext` at end of input rests on.
    pub fn token_start(&self) -> usize {
        self.tok_start
    }

    /// Byte offset of the line [`Lexer::token_start`] sits on: the physical
    /// line start at scan time, independent of any `#line` renumbering (which
    /// moves [`Lexer::token_line`] but never this).
    pub fn token_line_start(&self) -> usize {
        self.tok_line_start
    }

    /// Takes the `chkNum` "badly delimited number" warnings collected so far
    /// (upstream prints them to stderr as they happen).
    pub fn take_warnings(&mut self) -> Vec<String> {
        std::mem::take(&mut self.warnings)
    }

    /// File name recorded by a `#line` directive, if any
    /// (C `yyextra->InputFile`).
    pub fn file_name(&self) -> Option<&str> {
        self.file.as_deref()
    }

    /// Names the input, the way `agconcat(g, filename, …)` does
    /// (grammar.c:2038: `.InputFile = filename` — the CLI passes `<stdin>` or
    /// the command-line spelling). C raises the `chkNum` warning through
    /// `agwarningf` with this name in the message, so it must be settable by
    /// the caller; a later `#line "file"` directive still overwrites it, as
    /// upstream's `storeFileName` does.
    pub fn set_file_name(&mut self, name: &str) {
        self.file = Some(name.to_string());
    }

    // ------------------------------------------------------------- internals

    /// Skips everything the INITIAL rules discard, then produces one token.
    fn scan(&mut self) -> Result<Tok, LexError> {
        self.skip_discarded()?;
        if self.src.get(self.pos).is_none() {
            return Ok(Tok::Eof);
        }
        // The token's position, recorded O(1) at scan time the way flex
        // maintains `yylloc`: the byte offset (consumed by the parser
        // directly) plus the line start the character column is counted from
        // on demand (`token_column`, error paths only). Computing the column
        // here made every token O(line length) — quadratic on long lines.
        self.tok_line = self.line;
        self.tok_line_start = self.line_start;
        self.tok_start = self.pos;
        self.token()
    }

    /// The INITIAL rules that consume input without producing a token:
    /// whitespace, newlines, both comment forms, `#` lines, and the BOM.
    fn skip_discarded(&mut self) -> Result<(), LexError> {
        loop {
            let Some(&b) = self.src.get(self.pos) else {
                return Ok(());
            };
            match b {
                // [ \t\r]
                b' ' | b'\t' | b'\r' => self.pos += 1,
                // <INITIAL,comment>\n
                b'\n' => self.advance(1),
                // "/*" ... <comment> rules (non-nesting)
                b'/' if self.peek(1) == Some(b'*') => self.skip_block_comment()?,
                // "//".*  -- to end of line (the newline itself is separate)
                b'/' if self.peek(1) == Some(b'/') => self.pos = self.line_end(),
                // ^"#".*  vs  "#".*
                b'#' => {
                    let at_line_start = self.pos == self.line_start;
                    let end = self.line_end();
                    if at_line_start {
                        self.pp_directive(self.pos + 1, end);
                    }
                    self.pos = end;
                }
                // "\xEF\xBB\xBF", unless {NAME} wins by longest match (see
                // `BOM_PROJECTED` for the two byte spellings the check takes)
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

    /// The length of a BOM at byte offset `pos`, in either spelling (see
    /// [`BOM_PROJECTED`]), or `None`.
    fn bom_len_at(&self, pos: usize) -> Option<usize> {
        if self.src[pos..].starts_with(BOM) {
            Some(BOM.len())
        } else if self.src[pos..].starts_with(BOM_PROJECTED) {
            Some(BOM_PROJECTED.len())
        } else {
            None
        }
    }

    /// `<comment>` state: eat everything up to the first `*/`.
    fn skip_block_comment(&mut self) -> Result<(), LexError> {
        let body = self.pos + 2;
        match find(&self.src[body..], b"*/") {
            Some(off) => {
                self.pos = body;
                self.advance(off + 2);
                Ok(())
            }
            None => {
                // End of input inside the comment: the scan ends (token 0) and
                // aagerror's comment note surfaces only if the parser rejects
                // the EOF lookahead.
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

    /// `ppDirective`: `#line N "file"` renumbers the input, other `#` lines
    /// are discarded (scan.l lines 243-271).
    fn pp_directive(&mut self, hash_end: usize, line_end: usize) {
        let mut p = hash_end;
        // if (startswith(s, "line")) s += strlen("line");
        if self.src[p..line_end].starts_with(b"line") {
            p += "line".len();
        }
        // sscanf(s, "%d %1[\"]%n", &lineno, buf, &cnt)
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
            return; // sscanf found no number
        }
        let mut lineno: i64 = 0;
        for &d in &s[digits_from..digits_end] {
            lineno = lineno.saturating_mul(10).saturating_add((d - b'0') as i64);
        }
        lineno *= sign;
        if lineno <= 0 || lineno > i32::MAX as i64 {
            return; // "ignore if line number was out of range"
        }
        self.line = lineno as usize - 1; // the directive's own newline adds 1
        // r > 1: a quoted file name followed the number
        let mut j = digits_end;
        while j < s.len() && is_c_space(s[j]) {
            j += 1;
        }
        if s.get(j) == Some(&b'"') {
            // C: `if (e != p && *e == '"')` -- an empty name is not stored
            match find(&s[j + 1..], b"\"") {
                Some(q) if q > 0 => {
                    self.file = Some(String::from_utf8_lossy(&s[j + 1..j + 1 + q]).into_owned());
                }
                _ => {}
            }
        }
    }

    /// Dispatches the rules that produce a token.
    fn token(&mut self) -> Result<Tok, LexError> {
        let b = self.src[self.pos];
        let tok = match b {
            // punctuation: the `.` rule returns the character to the parser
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
            // GRAPH_EOF_TOKEN [@]
            b'@' => {
                self.pos += 1;
                self.eof_sentinel = true;
                Tok::Eof
            }
            // ["]  =>  <qstring>
            b'"' => {
                self.pos += 1;
                self.sbuf.clear();
                self.scan_qstring()?
            }
            // [<]  =>  <hstring>
            b'<' => {
                self.pos += 1;
                self.html_nest = 1;
                self.sbuf.clear();
                self.scan_hstring()?
            }
            b'-' => self.token_minus(),
            b'0'..=b'9' => self.token_number(),
            // {NUMBER} starting with `.`: (\.{DIGIT}+)
            b'.' if self.peek(1).is_some_and(|b| b.is_ascii_digit()) => self.token_number(),
            // {NAME} (and, when it wins longest match, the keyword rules)
            b if is_letter(b) => self.token_name(),
            // `.`: a character the C scanner passes to its parser, which then
            // reports `syntax error in line N near '<c>'`.
            _ => {
                let at = self.pos;
                let c = String::from_utf8_lossy(&self.src[at..at + 1]).into_owned();
                self.pos = at + 1;
                return Err(self.error_at(at, &format!("near '{c}'")));
            }
        };
        Ok(tok)
    }

    /// The `"->"` and `"--"` rules plus the `-`-prefixed `{NUMBER}` forms.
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
        // [-]? prefix of NUMBER: either {DIGIT}+... or \.{DIGIT}+
        if self.number_starts_at(self.pos + 1) {
            return self.token_number();
        }
        // the `.` rule: a lone '-' for the parser to choke on
        self.pos += 1;
        Tok::EdgeOp(EdgeOp::Minus)
    }

    /// Does a `{NUMBER}` start at byte offset `p`?
    fn number_starts_at(&self, p: usize) -> bool {
        match self.src.get(p) {
            Some(b) if b.is_ascii_digit() => true,
            Some(b'.') => self.src.get(p + 1).is_some_and(|b| b.is_ascii_digit()),
            _ => false,
        }
    }

    /// The `{NUMBER}` rule followed by `chkNum` (scan.l lines 109, 135,
    /// 273-305): a number whose last matched character is a letter, or that
    /// carries a second dot, is cut back by one character (C `yyless`) and
    /// re-scanned, with a "syntax ambiguity" warning.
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
            // (\.{DIGIT}*)?
            if self.src.get(self.pos) == Some(&b'.') {
                self.pos += 1;
                while self.src.get(self.pos).is_some_and(|b| b.is_ascii_digit()) {
                    self.pos += 1;
                }
            }
        }
        // (\.|{LETTER})?  -- flex takes it: it makes the match longer
        match self.src.get(self.pos) {
            Some(&b'.') => self.pos += 1,
            Some(&b) if is_letter(b) => {
                self.pos += 1;
                // C's rule takes one raw *byte*; under the P13 projection
                // that byte is one *character*, whose encoding here is two
                // letter bytes — finish the character
                while !self.char_boundary(self.pos) {
                    self.pos += 1;
                }
            }
            _ => {}
        }

        // chkNum: is the last character a letter, or a second '.'?
        let mut end = self.pos;
        let last = self.src[end - 1];
        let first_dot = self.src[start..end].iter().position(|&b| b == b'.');
        let two_dots = first_dot.is_some_and(|d| d + 1 < end - start);
        if (!last.is_ascii_digit() && last != b'.') || (last == b'.' && two_dots) {
            let full = self.text(start, end);
            self.warnings.push(format!(
                "syntax ambiguity - badly delimited number '{}' in line {} of {} splits into two tokens\n",
                full,
                self.line,
                self.file.as_deref().unwrap_or("input")
            ));
            // C: `yyless(aagget_leng(yyscanner) - 1)` puts back one *byte* of
            // the raw input. Under the P13 projection one raw input byte is
            // one *character* of this scanner's input — whose UTF-8 encoding
            // is two bytes whenever the raw byte was >= 0x80 — so the cut
            // backs up a whole character. Cutting a raw byte here would
            // leave half of an encoding behind, and the replacement
            // character that `text` would then decode it into is exactly
            // what the CLI's stderr projection refuses.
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

    /// `str::is_char_boundary` over this scanner's byte view of the input:
    /// a position is a boundary unless the byte there continues a multi-byte
    /// encoding.
    fn char_boundary(&self, pos: usize) -> bool {
        match self.src.get(pos) {
            None => true,
            Some(b) => !(*b & 0xC0 == 0x80),
        }
    }

    /// The `{NAME}` rule; where a keyword rule wins the longest match, its
    /// action runs (only `graph`/`digraph` have one: they fix the graph
    /// type). Either way the token is `Tok::Id` with the scanned text — its
    /// case included, exactly as C's `yytext` carries it (`Graph` is a
    /// `T_graph`, and the writer prints its own literal).
    fn token_name(&mut self) -> Tok {
        let start = self.pos;
        self.pos += 1;
        while self.src.get(self.pos).copied().is_some_and(is_id_char) {
            self.pos += 1;
        }
        let text = self.text(start, self.pos);
        // scan.l: `if (!yyextra->graphType) yyextra->graphType = T_graph/T_digraph;`
        // -- the first of the two keywords fixes the graph type.  Compared
        // case-insensitively in place (flex's `--case-insensitive` is ASCII
        // letter folding, exactly `eq_ignore_ascii_case`): a lowercased copy
        // of every identifier was one heap block per `{NAME}` token.
        if self.graph_type.is_none() {
            if text.eq_ignore_ascii_case("graph") {
                self.graph_type = Some(GraphType::Graph);
            } else if text.eq_ignore_ascii_case("digraph") {
                self.graph_type = Some(GraphType::Digraph);
            }
        }
        Tok::Id(text)
    }

    /// The `<qstring>` state (scan.l lines 136-142): `\"` becomes `"`,
    /// `\\` keeps **both** backslashes, `\<newline>` is dropped (line
    /// continuation), a raw newline is kept, and every other byte is literal.
    fn scan_qstring(&mut self) -> Result<Tok, LexError> {
        loop {
            // ([^"\\\n]*) -- flex's longest run of ordinary characters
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
                // <qstring>["]  =>  back to INITIAL, return the string
                Some(b'"') => {
                    self.pos += 1;
                    return Ok(Tok::Str(
                        String::from_utf8_lossy(&self.take_sbuf()).into_owned(),
                    ));
                }
                // <qstring>[\\]["]
                Some(b'\\') => match self.src.get(self.pos + 1).copied() {
                    Some(b'"') => {
                        self.sbuf.push(b'"');
                        self.pos += 2;
                    }
                    // <qstring>[\\][\\] -- addstr("\\\\") keeps both characters
                    Some(b'\\') => {
                        self.sbuf.push(b'\\');
                        self.sbuf.push(b'\\');
                        self.pos += 2;
                    }
                    // <qstring>[\\][\n] -- ignore escaped newlines
                    Some(b'\n') => self.advance(2),
                    // <qstring>[\\] -- a backslash before anything else is literal
                    _ => {
                        self.sbuf.push(b'\\');
                        self.pos += 1;
                    }
                },
                // <qstring>[\n]
                Some(b'\n') => {
                    self.sbuf.push(b'\n');
                    self.advance(1);
                }
                // End of input inside the string.  flex ends the scan (token
                // 0) rather than raising a scanner error: the parser then
                // rejects the EOF lookahead and `aagerror` adds the note for
                // the start condition it is still in (scan.l:164-171).
                None => {
                    let mut detail = format!(
                        "scanning a quoted string (missing endquote? longer than {YY_BUF_SIZE}?)"
                    );
                    if let Some(extra) = string_starting('"', &self.sbuf) {
                        detail.push_str(&extra);
                    }
                    self.eof_detail = Some(detail);
                    return Ok(Tok::Eof);
                }
                Some(_) => unreachable!("the run above consumes all other bytes"),
            }
        }
    }

    /// The `<hstring>` state (scan.l lines 143-147): `<`/`>` nest, quotes and
    /// newlines are ordinary characters, and the token ends at the `>` that
    /// closes the outer angle.
    fn scan_hstring(&mut self) -> Result<Tok, LexError> {
        loop {
            // ([^><\n]*)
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
                // <hstring>[>]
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
                // <hstring>[<]
                Some(b'<') => {
                    self.html_nest += 1;
                    self.sbuf.push(b'<');
                    self.pos += 1;
                }
                // <hstring>[\n]
                Some(b'\n') => {
                    self.sbuf.push(b'\n');
                    self.advance(1);
                }
                // End of input inside the HTML string — same end-of-scan
                // behaviour as the qstring case above.
                None => {
                    let mut detail = format!(
                        "scanning a HTML string (missing '>'? bad nesting? longer than {YY_BUF_SIZE}?)"
                    );
                    if let Some(extra) = string_starting('<', &self.sbuf) {
                        detail.push_str(&extra);
                    }
                    self.eof_detail = Some(detail);
                    return Ok(Tok::Eof);
                }
                Some(_) => unreachable!("the run above consumes all other bytes"),
            }
        }
    }

    fn take_sbuf(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.sbuf)
    }

    /// Advances `pos` by `n` bytes, maintaining `line` and `line_start`.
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

    /// Byte offset of the end of the current line (the `\n`, exclusive).
    fn line_end(&self) -> usize {
        self.src[self.pos..]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(self.src.len(), |i| self.pos + i)
    }

    fn text(&self, start: usize, end: usize) -> String {
        String::from_utf8_lossy(&self.src[start..end]).into_owned()
    }

    /// 1-based character column of a byte offset within its line.
    fn column_at(&self, pos: usize) -> usize {
        self.column_from(self.line_start, pos)
    }

    /// [`Lexer::column_at`] counted from an explicit line start (the
    /// scanner's current one for `column_at`, a token's own recorded one for
    /// [`Lexer::token_column`]). `src` is a `&str` and both offsets are
    /// character boundaries, so the lossy decode is the identity and the
    /// count is exact.
    fn column_from(&self, line_start: usize, pos: usize) -> usize {
        let from = line_start.min(pos);
        String::from_utf8_lossy(&self.src[from..pos])
            .chars()
            .count()
            + 1
    }

    /// Builds a `LexError` at byte offset `pos` (same line as `self.pos`);
    /// `detail` completes the `aagerror` message `"%s in line %d"`.
    fn error_at(&self, pos: usize, detail: &str) -> LexError {
        LexError {
            line: self.line,
            col: self.column_at(pos),
            msg: format!("syntax error in line {} {}", self.line, detail),
        }
    }
}

/// Finds the first occurrence of `needle` in `haystack`.
fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}
