//! DOT parser: a structural port of Graphviz 16.1.0 `lib/cgraph/grammar.y`
//! (the bison grammar) plus its reader actions, sitting between the [`Lexer`]
//! (`scan.l`) and the object [`Graph`] model (cgraph).
//!
//! The productions are ported one to one and in source order, so the
//! observable side effects happen exactly where bison's reductions fire them:
//!
//! | grammar.y                        | here                                  |
//! |----------------------------------|---------------------------------------|
//! | `graph : hdr body`               | [`Parser::parse`]                     |
//! | `hdr` → `startgraph`             | [`Parser::startgraph`]                |
//! | `subgraph` → `opensubg`/`closesubg` | [`Parser::subgraph`]               |
//! | `node` → `appendnode`            | [`Parser::node_tail`]                 |
//! | `compound` → `endnode`/`endedge` | [`Parser::endnode`]/[`Parser::endedge`] |
//! | `attrstmt`/`bindattrs`/`applyattrs` | [`Parser::attrstmt_action`] et al. |
//! | `newedge`/`mkport`               | [`Parser::newedge`]/[`Parser::mkport`] |
//!
//! Behaviour pinned against the reference binary (each case probed with
//! `cross-validate/ref-root/bin/dot -Tcanon`, see `tests/parser.rs`):
//!
//! * **`node [label="\N"]` is not a parser rule.** C seeds it in
//!   `gvContext()` (`lib/gvc/gvc.c`: `agattr_text(NULL, AGNODE, "label",
//!   NODENAME_ESC)`) as a *proto-graph* default that `agmakedatadict`
//!   (`attr.c`) copies into every main graph it opens — with `print` still
//!   unset, so `write_dict` prints it only because the value is non-empty.
//!   [`Parser::startgraph`] does the same seed, once, before any statement.
//! * **Any syntax error discards the whole graph** (grammar.y's only `error`
//!   production is `graph : error` → `graph_error` → `agclose`), so the port
//!   stops at the first error and returns it: no partial graph is produced.
//! * **Parsing stops at the root `}`**: `endgraph` calls `aglexeof`, so
//!   everything after the graph body is swallowed (`digraph{a}} junk` is fine).
//! * **Edge identity is the C id, not the name** (see [`Parser::edge_identity`]):
//!   anonymous edges are unique objects, `key="x"` shares the identity of `x`,
//!   and a literal `%1` key reserves a *fresh* anonymous id — it never merges
//!   with a compiler-generated anonymous edge.
//! * **A `%`-prefixed key never reaches the output**: `endgraph` runs
//!   `aginternalmapclearlocalnames` before the writer starts, so such an edge
//!   prints unnamed (`digraph{a->b[key="%1"]}` → `a -> b;`).  A
//!   `%`-prefixed *node* name is the one observable case: it prints the
//!   drawn id (`digraph{"%1"}` → `"%3";` — the shared counter's second draw,
//!   after the anonymous graph itself), which is why every draw above rides
//!   id.c's odd stride.

use std::fmt;

use crate::cgraph::lexer::{EdgeOp, LexError, Lexer, Tok};
use crate::cgraph::model::{AttrCat, EdgeSlot, Graph, GraphKind, LOCAL_NAME_PREFIX, NodeId};

/// bison's stack limit (`YYMAXDEPTH`, 10000 parser states): each nested `{`
/// costs three states, so the reference binary reports `memory exhausted`
/// from 3332 nested subgraphs on (probed: 3331 balanced braces parse, 3332
/// error, near the first token inside the innermost body). Reproduced
/// verbatim because it fires long before grammar.y's own `SubgraphDepth`
/// guard (5000), which is therefore unreachable through `{`-nesting.
const MAX_OPEN_BODIES: usize = 3333;

/// Which outcome a [`ParseError`] stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// A scanner or parser diagnostic. C prints `Error: <file>: <msg>` and
    /// exits 1 without producing output.
    Syntax,
    /// The input contains no graph at all (grammar.y's `graph : /* empty */`):
    /// C prints nothing and exits 0. [`parse_dot`] reports this case as an
    /// error only because its signature has no third outcome —
    /// [`parse_dot_opt`] is the precise form.
    NoGraph,
}

/// A parse (or "no graph") failure, carrying the pieces of C's message.
///
/// C builds it in `aagerror` (`scan.l`) as
/// `[%s: ]<detail> in line %d[ near '%s']` — the optional prefix is the input
/// file name, which only the CLI knows, so it is **not** part of `msg`:
/// T11 prints `Error: {file}: {msg}\n`, adding the trailing newline itself
/// (C's `agxbputc('\n')` is folded into the caller for the same reason).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    /// 1-based line the parser was reading (C `yyextra->line_num`, i.e. the
    /// line *after* the offending token was scanned).
    pub line: usize,
    /// 1-based character column of the offending token's first byte (C does
    /// not report a column; this is extra information for diagnostics).
    pub col: usize,
    /// The message body after the file prefix, newline stripped —
    /// `syntax error in line 3 near '}'`, `memory exhausted in line 1 near
    /// 'a'`, or a scanner message such as `syntax error in line 1 scanning a
    /// quoted string (missing endquote? longer than 16384?)`.
    pub msg: String,
    /// What the error means for the CLI (see [`ErrorKind`]).
    pub kind: ErrorKind,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (line {}, column {})", self.msg, self.line, self.col)
    }
}

impl std::error::Error for ParseError {}

/// `parse_dot(input) -> Result<Graph, ParseError>` as the plan pins it. Note
/// that empty input is *not* an error in C (`agconcat` returns NULL, dot
/// exits 0 silently): this wrapper reports that case as
/// `ErrorKind::NoGraph`. Use [`parse_dot_opt`] to distinguish it, and
/// [`parse_dot_with_warnings`] to also collect the warnings C prints to
/// stderr.
pub fn parse_dot(input: &str) -> Result<Graph, ParseError> {
    match parse_dot_with_warnings(input, &mut Vec::new())? {
        Some(g) => Ok(g),
        None => Err(ParseError {
            line: 1,
            col: 1,
            msg: String::new(),
            kind: ErrorKind::NoGraph,
        }),
    }
}

/// Like [`parse_dot`], but keeps C's three outcomes: `Ok(None)` is the empty
/// input (`graph : /* empty */`), which produces no graph, no message and
/// exit 0.
pub fn parse_dot_opt(input: &str) -> Result<Option<Graph>, ParseError> {
    parse_dot_with_warnings(input, &mut Vec::new())
}

/// Parses `input`, appending the warnings C prints as they happen (each
/// *verbatim*, i.e. exactly the text C hands to `agwarningf`, trailing
/// newline included where C's format string has one — see
/// [`Lexer::take_warnings`] and `nomacros`).
///
/// Warnings survive a failed parse, like C's (`agwarningf` writes immediately,
/// before the error that later aborts the graph).
pub fn parse_dot_with_warnings(
    input: &str,
    warnings: &mut Vec<String>,
) -> Result<Option<Graph>, ParseError> {
    parse_dot_named_with_warnings(input, None, warnings)
}

/// [`parse_dot_with_warnings`] with the input named, as C's
/// `agconcat(g, filename, chan, disc)` names it (grammar.c:2038:
/// `.InputFile = filename`; the CLI passes `<stdin>` or the command-line
/// spelling). The name is what the `chkNum` warning prints
/// (`… in line N of <name> splits …`); a `#line "file"` directive inside the
/// input still overrides it, as upstream's `storeFileName` does.
pub fn parse_dot_named_with_warnings(
    input: &str,
    file_name: Option<&str>,
    warnings: &mut Vec<String>,
) -> Result<Option<Graph>, ParseError> {
    Ok(parse_stream_named_with_warnings(input, file_name, warnings)?.graph)
}

/// One graph parsed out of a longer stream — what C's `agconcat` yields per
/// call over an `fgets` channel.
pub struct StreamGraph {
    /// The graph, or `None` for "nothing here" (C returns NULL for both an
    /// empty channel and — as the first outcome — an input that never starts
    /// a graph; see [`ErrorKind::NoGraph`]).
    pub graph: Option<Graph>,
    /// The byte offset where C's channel resumes after this parse: the start
    /// of the line following the one holding the graph's closing `}` (see
    /// [`Parser::resume_after`], which documents the mechanism and its
    /// one deviation). Feed `&input[resume..]` to the next call to read the
    /// graph after this one, exactly like `gvNextInputGraph` re-entering
    /// `agconcat` on the same `FILE*`.
    pub resume: usize,
}

/// [`parse_dot_named_with_warnings`] keeping the resume offset, for inputs
/// that hold several graphs (C renders every graph of a file; the port's CLI
/// loops over [`StreamGraph::resume`]).
pub fn parse_stream_named_with_warnings(
    input: &str,
    file_name: Option<&str>,
    warnings: &mut Vec<String>,
) -> Result<StreamGraph, ParseError> {
    // The grammar recurses per open brace and C's bison stack still holds
    // 3331 nested subgraphs, so run on a thread with a generous stack rather
    // than risk overflowing the caller's.
    //
    // wasm32-unknown-unknown has no thread spawn (std's Thread::new returns
    // UNSUPPORTED_PLATFORM), and the previous unconditional spawn made every
    // wasm `convert` call panic at `.expect`.  Parse inline there: the
    // recursion depth is bounded by MAX_OPEN_BODIES and the wasm stack is
    // the caller's (a deep-nesting input traps rather than panicking; the
    // native path keeps the 64 MiB trampoline).
    #[cfg(not(target_family = "wasm"))]
    {
        std::thread::scope(|s| {
            std::thread::Builder::new()
                .stack_size(64 * 1024 * 1024)
                .spawn_scoped(s, move || {
                    let mut parser = Parser::new(input, warnings);
                    if let Some(name) = file_name {
                        parser.lex.set_file_name(name);
                    }
                    let (graph, resume) = parser.parse()?;
                    Ok(StreamGraph { graph, resume })
                })
                .expect("spawn parse thread")
                .join()
                .unwrap_or_else(|e| std::panic::resume_unwind(e))
        })
    }
    #[cfg(target_family = "wasm")]
    {
        let mut parser = Parser::new(input, warnings);
        if let Some(name) = file_name {
            parser.lex.set_file_name(name);
        }
        let (graph, resume) = parser.parse()?;
        Ok(StreamGraph { graph, resume })
    }
}

// ---------------------------------------------------------------------------
// grammar.y's item/list machinery
// ---------------------------------------------------------------------------

/// `item` with `tag == T_node` (`cons_node`): a node of the current graph plus
/// its optional `port[:compass]` text.
#[derive(Clone, Debug)]
struct NodeItem {
    id: NodeId,
    port: Option<String>,
}

/// An `edgelist` element: `cons_list` wraps a whole nodelist, `cons_subg`
/// carries the subgraph that was just closed.
#[derive(Clone, Debug)]
enum EdgeItem {
    Nodes(Vec<NodeItem>),
    Subg(Vec<usize>),
}

/// `item` with `tag == T_atom` (unbound) or `T_attr` (bound by `bindattrs`).
#[derive(Clone, Debug)]
struct AttrItem {
    name: String,
    value: String,
    /// `aghtmlstr(aptr->str)`: the value came from an HTML-like token.
    html: bool,
    /// `tag == T_attr`: the name has been declared (`bindattrs`).
    bound: bool,
}

/// `gstack_t`: one open graph body, with the lists its productions fill.
struct Frame {
    /// path of the graph this body belongs to (`gstack_t::g`).
    path: Vec<usize>,
    nodelist: Vec<NodeItem>,
    edgelist: Vec<EdgeItem>,
    attrlist: Vec<AttrItem>,
    /// `gstack_t::subg`: the subgraph closed last in this body.
    subg: Option<Vec<usize>>,
}

/// The parser state: grammar.y's `aagextra_t` (`G`, `S`, `SubgraphDepth`) plus
/// the pieces of `id.c`/`imap.c` the parser drives through `agopen`/`agedge`.
struct Parser<'a> {
    src: &'a str,
    /// Byte offset of each line's first character, for lexeme recovery.
    line_starts: Vec<usize>,
    lex: Lexer<'a>,
    /// The lookahead token (`yychar`).
    cur: Tok,
    /// Byte offset where the lookahead starts (`yytext`).
    cur_start: usize,
    /// `ctx->G`: `None` until `startgraph` opens the main graph.
    root: Option<Graph>,
    /// `ctx->S`: the stack of open bodies, root body first.
    stack: Vec<Frame>,
    /// id.c's anonymous-id counter (`state_t::counter`, id.c:43-66): one per
    /// main graph, shared by EVERY anonymous object creation — graph, node,
    /// edge and subgraph alike — each draw taking `counter * 2 + 1`.
    counter: u64,
    /// imap.c's internal maps (`clos->lookup_by_name[objtype]`, one dict per
    /// object kind, AGINEDGE folded into AGEDGE at imap.c:91-93): literal
    /// `%`-prefixed name → the drawn identity.
    internal: Vec<(IdKind, String, String)>,
    /// Warnings drained from the lexer plus the parser's own (`nomacros`).
    warnings: &'a mut Vec<String>,
}

/// Which of `clos->lookup_by_name`'s dicts a `%`-spelled name lives in
/// (`Agobjkind_t`'s AGRAPH/AGNODE/AGEDGE; imap.c folds AGINEDGE into AGEDGE).
#[derive(Clone, Copy, PartialEq, Eq)]
enum IdKind {
    Graph,
    Node,
    Edge,
}

impl<'a> Parser<'a> {
    fn new(input: &'a str, warnings: &'a mut Vec<String>) -> Self {
        let mut line_starts = vec![0usize];
        for (i, b) in input.bytes().enumerate() {
            if b == b'\n' {
                line_starts.push(i + 1);
            }
        }
        Parser {
            src: input,
            line_starts,
            lex: Lexer::new(input),
            cur: Tok::Eof,
            cur_start: 0,
            root: None,
            stack: Vec::new(),
            counter: 0,
            internal: Vec::new(),
            warnings,
        }
    }

    // -- token plumbing ------------------------------------------------------

    /// Shifts the next token into `self.cur` (the lexer's one-token lookahead,
    /// like bison's). Warnings the scanner produced on the way are collected
    /// in order, as C prints them.
    fn advance(&mut self) -> Result<(), ParseError> {
        for w in self.lex.take_warnings() {
            self.warnings.push(w);
        }
        let tok = self.lex.next_tok();
        // Warnings raised *while scanning* this token (`chkNum`) print before
        // anything the parser says about it: C's `agwarningf` writes during
        // the scan, so they precede the syntax error even when the error is
        // raised on the token just read.
        for w in self.lex.take_warnings() {
            self.warnings.push(w);
        }
        match tok {
            Ok(tok) => {
                self.cur = tok;
                self.cur_start = self.lookahead_start();
                Ok(())
            }
            Err(e) => Err(self.lex_error(e)),
        }
    }

    /// Byte offset where the lookahead starts. The lexer records it at scan
    /// time (T9 F2: recovering it from the (line, column) pair cost one
    /// O(line-length) walk per token — quadratic on long lines), and the two
    /// agree whenever the lexer's line numbering is still the physical one:
    /// `offset` then starts from the token's own recorded line start and
    /// walks exactly the characters the column was counted over, landing on
    /// the recorded offset.
    ///
    /// A `#line` directive can renumber the lexer's lines arbitrarily (C
    /// `ppDirective`) without moving the physical line starts, and only then
    /// do the two disagree — so the old recovery runs verbatim there, keeping
    /// the same best-effort offset (and with it the same `near '…'` quote,
    /// error column and resume point the old code produced).
    fn lookahead_start(&self) -> usize {
        let line = self.lex.token_line();
        if self.line_starts.get(line.saturating_sub(1)) == Some(&self.lex.token_line_start()) {
            self.lex.token_start()
        } else {
            let col = self.lex.token_column();
            self.offset(line, col)
        }
    }

    /// The lookahead's own column (C does not report one; this feeds
    /// `ParseError::col`). Counted from the token's recorded line start, the
    /// same count `Lexer::token_column` has always made — read at error time
    /// instead of per token, because every error is raised on the current
    /// lookahead and the lexer has not moved past it.
    fn cur_col(&self) -> usize {
        // At end of input the lookahead has no text and the scanner records
        // no position for it, so the column is the scanner's own (one past
        // the last character) — except for the at-sign sentinel, which is a
        // real character with a recorded position of its own.
        if matches!(self.cur, Tok::Eof) {
            return if self.lex.eof_sentinel() {
                self.lex.token_column()
            } else {
                self.lex.column()
            };
        }
        self.lex.token_column()
    }

    /// The lookahead's `yytext`: the exact source text of the token, which
    /// `aagerror` quotes in `near '%s'`. Empty at end of input, and `"@"` for
    /// the literal `@` sentinel — exactly the distinction C's `*yytext` test
    /// makes.
    fn lexeme(&self) -> &str {
        // `yytext` is the text of the LAST flex pattern that matched, not the
        // whole token: a quoted atom's closing `"` (and an HTML string's
        // closing `>`) is its own rule, so C quotes just that character —
        // `""` reports `near '"'`.
        match self.cur {
            Tok::Str(_) => return "\"",
            Tok::Html(_) => return ">",
            _ => {}
        }
        // At end of input the scanner keeps the *previous* token's position
        // (`Lexer::scan` only records it when a token is produced), so recover
        // C's empty `yytext` by checking what the byte at that position is.
        if matches!(self.cur, Tok::Eof) {
            return match self.src.as_bytes().get(self.cur_start) {
                Some(b'@') => "@",
                _ => "",
            };
        }
        let end = self.offset(self.lex.line(), self.lex.column());
        let end = end.max(self.cur_start).min(self.src.len());
        &self.src[self.cur_start..end]
    }

    /// Byte offset of a lexer (line, column) pair. A `#line` directive can
    /// renumber the lexer's lines arbitrarily (C `ppDirective`), in which case
    /// the mapping saturates and the recovered lexeme is best effort — the
    /// same information C's message would carry. Only reachable through
    /// [`Parser::lookahead_start`]'s fallback and [`Parser::lexeme`] now.
    fn offset(&self, line: usize, col: usize) -> usize {
        let base = self
            .line_starts
            .get(line.saturating_sub(1))
            .copied()
            .unwrap_or(self.src.len());
        let mut off = base;
        for c in self.src[base..].chars().take(col.saturating_sub(1)) {
            off += c.len_utf8();
        }
        off.min(self.src.len())
    }

    fn lex_error(&self, e: LexError) -> ParseError {
        ParseError {
            line: e.line,
            col: e.col,
            msg: e.msg,
            kind: ErrorKind::Syntax,
        }
    }

    /// `aagerror("syntax error")`: the message quotes the lookahead's text.
    fn syntax_error(&self) -> ParseError {
        // At end of input there is no text, and C's `aagerror` falls back to
        // the note for the start condition the scanner is still in — an
        // unterminated quoted string, HTML string or block comment.
        if matches!(self.cur, Tok::Eof) {
            if let Some(detail) = self.lex.eof_detail() {
                return ParseError {
                    line: self.lex.line(),
                    col: self.cur_col(),
                    msg: format!("syntax error in line {} {}", self.lex.line(), detail),
                    kind: ErrorKind::Syntax,
                };
            }
        }
        let near = self.lexeme();
        let msg = if near.is_empty() {
            format!("syntax error in line {}", self.lex.line())
        } else {
            format!("syntax error in line {} near '{}'", self.lex.line(), near)
        };
        ParseError {
            line: self.lex.line(),
            col: self.cur_col(),
            msg,
            kind: ErrorKind::Syntax,
        }
    }

    fn warn(&mut self, msg: &str) {
        self.warnings.push(msg.to_string());
    }

    // -- scope helpers -------------------------------------------------------

    fn g(&mut self) -> &mut Graph {
        self.root.as_mut().expect("no graph open")
    }

    /// Path of the graph of the innermost open body (`ctx->S->g`).
    fn path(&self) -> Vec<usize> {
        self.stack.last().expect("no open body").path.clone()
    }

    /// id.c:53-55 — `*id = st->counter * 2 + 1; ++st->counter`.  The id IS
    /// observable: after `aginternalmapclearlocalnames` (grammar.y:583) a
    /// `%`-spelled *node* prints this number through agnameof's fallback
    /// (`%<id>`, id.c:155-167), so the odd stride and the shared draw order
    /// are byte contract, not an implementation choice (weed A A3).  The
    /// model keys identity on the string, and `%` marks it anonymous for the
    /// writer — which is what C's odd ids amount to for the kinds whose
    /// names never print.
    fn fresh_identity(&mut self) -> String {
        let id = self.counter * 2 + 1;
        self.counter += 1;
        format!("{LOCAL_NAME_PREFIX}{id}")
    }

    /// `agmapnametoid` (id.c:104-131) for a name: one that does not start
    /// with `%` takes the disc map (the interned string's address) and never
    /// enters the internal map, so it comes back unchanged; a `%`-spelled
    /// name is looked up in its kind's dict and — on a miss, which is the
    /// only time the port consults this — draws the next shared odd id and
    /// inserts it (imap.c:120-133).  The identity token is the id's spelling,
    /// which is what survives `aginternalmapclearlocalnames` as the printed
    /// name.
    fn internal_name(&mut self, kind: IdKind, raw: &str) -> String {
        if !raw.starts_with(LOCAL_NAME_PREFIX) {
            return raw.to_string();
        }
        if let Some((_, _, id)) = self.internal.iter().find(|(k, n, _)| *k == kind && n == raw) {
            return id.clone();
        }
        let id = self.fresh_identity();
        self.internal.push((kind, raw.to_string(), id.clone()));
        id
    }

    // -- graph : hdr body | error | empty ------------------------------------

    fn parse(&mut self) -> Result<(Option<Graph>, usize), ParseError> {
        self.advance()?;
        match self.cur {
            // `graph : /* empty */`: C returns NULL and dot exits 0 silently.
            Tok::Eof => Ok((None, self.src.len())),
            Tok::Id(ref s) if kw_eq(s, "strict") || kw_eq(s, "graph") || kw_eq(s, "digraph") => {
                self.hdr()?;
                // `graph : hdr body {freestack; endgraph;}`: endgraph calls
                // `aglexeof`, which unputs the `@` sentinel right after the
                // root `}` — the parser then reads EOF and never scans the
                // text that follows.  Reading ahead here would raise that
                // text's warnings (`chkNum`) inside THIS graph's parse.
                let close = self.body(true)?;
                Ok((self.root.take(), self.resume_after(close)))
            }
            // `graph : error {graph_error;}`: the graph is discarded.
            _ => Err(self.syntax_error()),
        }
    }

    /// The byte offset C's `fgets` channel sits at after this parse. The
    /// default IO discipline delivers one line per `afread` (`io.c`'s
    /// `iofread` → `fgets`), and the parse ends at the root `}` — `endgraph`'s
    /// `aglexeof` unputs the EOF sentinel right there, so the scanner never
    /// reads past that line. C therefore resumes at the *start of the next
    /// line*, dropping everything after the `}` on its own line; both facts
    /// are observable through `dot` (probed: `digraph{a} digraph{b}` renders
    /// one graph, `digraph{a}\ndigraph{b}` renders two, and the second
    /// `agconcat`'s diagnostics restart at line 1).
    ///
    /// A line longer than flex's 16384-byte buffer splits mid-line in C, so
    /// its resume point can differ; the port always resumes at the line
    /// boundary (documented deviation, unreachable below the buffer size).
    fn resume_after(&self, close: usize) -> usize {
        match self.src[close..].find('\n') {
            Some(at) => close + at + 1,
            None => self.src.len(),
        }
    }

    /// `hdr : optstrict graphtype optgraphname {startgraph(...)}`.
    fn hdr(&mut self) -> Result<(), ParseError> {
        let strict = if self.is_kw("strict") {
            self.advance()?;
            true
        } else {
            false
        };
        let kind = match self.cur {
            Tok::Id(ref s) if kw_eq(s, "graph") => {
                self.advance()?;
                GraphKind::Graph
            }
            Tok::Id(ref s) if kw_eq(s, "digraph") => {
                self.advance()?;
                GraphKind::Digraph
            }
            _ => return Err(self.syntax_error()),
        };
        let name = if self.at_atom() {
            Some(self.atom_html()?)
        } else {
            None
        };
        self.startgraph(name, kind, strict);
        Ok(())
    }

    /// `startgraph`: `agopen` for the main graph and the root body push.
    fn startgraph(&mut self, name: Option<(String, bool)>, kind: GraphKind, strict: bool) {
        // agopen maps the (possibly absent) name: an absent one reserves an
        // anonymous id (inserted nowhere — id.c:125-129's `rv && str` guard),
        // a `%`-spelled one goes through the AGRAPH internal map; either way
        // the writer treats it as "no name" (write.c `is_anonymous`).
        let (name, html) = match name {
            Some((nm, html)) => (self.internal_name(IdKind::Graph, &nm), html),
            None => (self.fresh_identity(), false),
        };
        let mut g = Graph::new_with_html(kind, &name, html, strict);
        g.parse_events.push(crate::cgraph::model::ParseEvent::GraphOpen);
        // gvContext() declares a *proto-graph* node default `label = "\N"`
        // (gvc.c: `agattr_text(NULL, AGNODE, "label", NODENAME_ESC)`), and
        // agmakedatadict copies the proto dict into every main graph it opens
        // (attr.c:118-126, `agcopydict` — `print` is *not* copied as set).
        // The parser sees none of that, so the seed lands here, before the
        // first statement, exactly where agopen runs.
        g.attrs.node.set("label", "\\N");
        self.root = Some(g);
        self.stack.push(Frame {
            path: Vec::new(),
            nodelist: Vec::new(),
            edgelist: Vec::new(),
            attrlist: Vec::new(),
            subg: None,
        });
    }

    /// `body : '{' optstmtlist '}'`. Returns the byte offset of the closing
    /// `}` — the lookahead that ends the graph (see `resume_after`).
    ///
    /// `root` tells whether this is the main graph's body: `endgraph`'s
    /// `aglexeof` stops the scanner at the root `}`, while a subgraph body
    /// continues with the enclosing statement (so its caller needs the
    /// lookahead shifted past the `}`).
    fn body(&mut self, root: bool) -> Result<usize, ParseError> {
        if self.cur != Tok::LBrace {
            return Err(self.syntax_error());
        }
        self.advance()?;
        while self.cur != Tok::RBrace {
            if self.cur == Tok::Eof {
                // an unclosed body reports at end of input, without `near`
                return Err(self.syntax_error());
            }
            self.stmt()?;
        }
        let close = self.cur_start;
        if !root {
            self.advance()?;
        }
        Ok(close)
    }

    // -- stmt ---------------------------------------------------------------

    /// `stmt : attrstmt optsemi | compound optsemi`.
    fn stmt(&mut self) -> Result<(), ParseError> {
        match self.cur {
            Tok::Id(ref s) if kw_eq(s, "graph") || kw_eq(s, "node") || kw_eq(s, "edge") => {
                self.attrstmt()?
            }
            Tok::Id(ref s) if kw_eq(s, "subgraph") => self.compound(None)?,
            Tok::LBrace => self.compound(None)?,
            Tok::Id(ref s) if !is_keyword(s) => {
                let (name, html) = self.atom_html()?;
                self.compound(Some((name, html)))?;
            }
            Tok::Num(..) | Tok::Str(_) | Tok::Html(_) => {
                let (name, html) = self.atom_html()?;
                self.compound(Some((name, html)))?;
            }
            _ => return Err(self.syntax_error()),
        }
        if self.cur == Tok::Semi {
            self.advance()?;
        }
        Ok(())
    }

    /// `compound : simple rcompound optattr {if ($2) endedge else endnode}` —
    /// reached with the statement's first atom already shifted when the
    /// statement started with one (`graphattrdefs` and `nodelist` share that
    /// shift, and the `=` lookahead tells them apart).
    fn compound(&mut self, first_atom: Option<(String, bool)>) -> Result<(), ParseError> {
        if self.cur == Tok::Eq {
            // `attrstmt : graphattrdefs`: `id = id` sets a graph-kind default
            // at the current scope.
            let name = match first_atom {
                Some((name, _)) => name,
                None => return Err(self.syntax_error()),
            };
            self.advance()?;
            let (value, html) = self.atom_html()?;
            self.appendattr(name, value, html);
            self.attrstmt_action(AttrCat::Graph, None);
            return Ok(());
        }
        let first = match first_atom {
            Some((name, html)) => Some(self.node_tail(&name, html)?),
            None => None,
        };
        self.simple(first)?;
        let has_edge = self.rcompound()?;
        self.optattr()?;
        if has_edge {
            self.endedge();
        } else {
            self.endnode();
        }
        Ok(())
    }

    /// `simple : nodelist | subgraph`. An already-shifted atom means the
    /// nodelist arm was chosen (bison reduced `node : atom`), so a following
    /// `{` starts a *new* statement rather than a subgraph of this one.
    fn simple(&mut self, first: Option<NodeItem>) -> Result<(), ParseError> {
        let first = match first {
            Some(item) => item,
            None => match self.cur {
                Tok::LBrace => return self.subgraph(),
                Tok::Id(ref s) if kw_eq(s, "subgraph") => return self.subgraph(),
                _ => self.node()?,
            },
        };
        self.stack.last_mut().unwrap().nodelist.push(first);
        // nodelist : node | nodelist ',' node
        while self.cur == Tok::Comma {
            self.advance()?;
            let item = self.node()?;
            self.stack.last_mut().unwrap().nodelist.push(item);
        }
        Ok(())
    }

    /// `rcompound : T_edgeop {getedgeitems} simple {getedgeitems} rcompound |
    /// empty`. A bare `-` (`EdgeOp::Minus` — the wrong edge operator for this
    /// graph kind, or a stray dash) is *not* `T_edgeop`, so it ends the
    /// `rcompound` here exactly as bison's reduce does; the statement loop
    /// then reports it.
    fn rcompound(&mut self) -> Result<bool, ParseError> {
        let mut has_edge = false;
        while matches!(
            self.cur,
            Tok::EdgeOp(EdgeOp::Directed) | Tok::EdgeOp(EdgeOp::Undirected)
        ) {
            self.advance()?;
            self.getedgeitems();
            self.simple(None)?;
            self.getedgeitems();
            has_edge = true;
        }
        Ok(has_edge)
    }

    /// `getedgeitems`: move the finished nodelist — or the last closed
    /// subgraph — onto the edge list, keeping C's "else nil append" behaviour.
    fn getedgeitems(&mut self) {
        let f = self.stack.last_mut().unwrap();
        if !f.nodelist.is_empty() {
            let nodes = std::mem::take(&mut f.nodelist);
            f.edgelist.push(EdgeItem::Nodes(nodes));
        } else if let Some(subg) = f.subg.take() {
            f.edgelist.push(EdgeItem::Subg(subg));
        }
    }

    /// `node : atom [':' atom [':' atom]] {appendnode}`.
    fn node(&mut self) -> Result<NodeItem, ParseError> {
        let (name, html) = self.atom_html()?;
        self.node_tail(&name, html)
    }

    fn node_tail(&mut self, name: &str, html: bool) -> Result<NodeItem, ParseError> {
        let mut port = None;
        let mut sport = None;
        if self.cur == Tok::Colon {
            self.advance()?;
            port = Some(self.atom()?);
            if self.cur == Tok::Colon {
                self.advance()?;
                sport = Some(self.atom()?);
            }
        }
        // appendnode(): agnode(S->g, name, 1) — the node is created when the
        // production reduces, i.e. in source order of first appearance.  The
        // name is `agmapnametoid`'s output: a `%`-spelled one becomes the
        // drawn odd id (which is what agnameof prints after the
        // end-of-parse clear).
        let id = {
            let name = self.internal_name(IdKind::Node, name);
            let path = self.path();
            let before = self.g().iter_nodes().count();
            let id = self.g().add_node_html(&path, &name, html);
            if self.g().iter_nodes().count() > before {
                self.g().parse_events.push(crate::cgraph::model::ParseEvent::Node(id));
            }
            id
        };
        let port = match (port, sport) {
            (Some(p), Some(s)) => Some(format!("{p}:{s}")), // concatPort
            (p, None) => p,
            (None, Some(_)) => unreachable!("grammar requires a port before a compass"),
        };
        Ok(NodeItem { id, port })
    }

    // -- subgraph ------------------------------------------------------------

    /// `subgraph : optsubghdr {opensubg} body {closesubg}`.
    fn subgraph(&mut self) -> Result<(), ParseError> {
        let name = if self.is_kw("subgraph") {
            self.advance()?;
            if self.at_atom() {
                Some(self.atom_html()?)
            } else {
                None
            }
        } else {
            None
        };
        // bison's stack (YYMAXDEPTH states) gives out first — see
        // [`MAX_OPEN_BODIES`] — so grammar.y's own SubgraphDepth guard is never
        // reached. C reports `memory exhausted` with the lookahead on show: at
        // the smallest failing depth that is the token *inside* the body, so
        // consume the `{` before reporting.
        if self.stack.len() + 1 >= MAX_OPEN_BODIES {
            self.advance()?;
            return Err(self.syntax_error_with("memory exhausted"));
        }
        self.opensubg(name)?;
        self.body(false)?;
        // closesubg(): pop, and hand the subgraph to the enclosing body for
        // the pending edge statement.
        let frame = self.stack.pop().expect("subgraph frame");
        self.stack.last_mut().unwrap().subg = Some(frame.path);
        Ok(())
    }

    /// `opensubg`: `agsubg(ctx->S->g, name, 1)` and the push.
    fn opensubg(&mut self, name: Option<(String, bool)>) -> Result<(), ParseError> {
        let parent = self.path();
        // An anonymous subgraph reserves its own id (agmapnametoid with a NULL
        // name); a `%`-spelled name goes through the AGRAPH internal map (a
        // second `subgraph "%n"` under any parent resolves to the same id,
        // hence to the same object under the same parent); a named one reuses
        // the object an earlier `subgraph name` opened, which the model does
        // by name.
        let (name, html) = match name {
            Some((nm, html)) => (self.internal_name(IdKind::Graph, &nm), html),
            None => (self.fresh_identity(), false),
        };
        let idx = self.g().open_subgraph_html(&parent, Some(&name), html);
        self.g().parse_events.push(crate::cgraph::model::ParseEvent::SubgraphOpen);
        let mut path = parent;
        path.push(idx);
        self.stack.push(Frame {
            path,
            nodelist: Vec::new(),
            edgelist: Vec::new(),
            attrlist: Vec::new(),
            subg: None,
        });
        Ok(())
    }

    // -- atoms ---------------------------------------------------------------

    fn is_kw(&self, kw: &str) -> bool {
        matches!(&self.cur, Tok::Id(s) if kw_eq(s, kw))
    }

    /// Can the lookahead start an `atom`? Keywords lex as their own tokens
    /// (`scan.l` matches them before `{NAME}`), so `node`, `graph`, ... can
    /// never be an atom — `digraph graph {}` is a syntax error near 'graph'.
    fn at_atom(&self) -> bool {
        match &self.cur {
            Tok::Id(s) => !is_keyword(s),
            Tok::Num(..) | Tok::Str(_) | Tok::Html(_) => true,
            _ => false,
        }
    }

    /// `atom : T_atom | qatom` — the plain form (names, keys, port text).
    fn atom(&mut self) -> Result<String, ParseError> {
        Ok(self.atom_html()?.0)
    }

    /// `atom` keeping the HTML-like bit of the value, which C tracks on the
    /// string itself (`agstrdup_html`) and the writer tests with `aghtmlstr`.
    fn atom_html(&mut self) -> Result<(String, bool), ParseError> {
        let (value, html) = match self.cur {
            Tok::Id(ref s) if !is_keyword(s) => (s.clone(), false),
            // scan.l hands numbers to the parser as T_atom carrying the raw
            // text; DOT keeps them as strings.
            Tok::Num(_, ref raw) => (raw.clone(), false),
            Tok::Str(ref s) => (s.clone(), false),
            Tok::Html(ref s) => (s.clone(), true),
            _ => return Err(self.syntax_error()),
        };
        let qatom = matches!(self.cur, Tok::Str(_) | Tok::Html(_));
        self.advance()?;
        // qatom : qatom '+' T_qatom — only quoted atoms concatenate, so a `+`
        // after a plain name ends the atom (and is a syntax error where it
        // surfaces, as bison reporting the lookahead shows: near '+').
        let mut value = value;
        let mut html = html;
        while qatom && self.cur == Tok::Plus {
            self.advance()?;
            let next = match self.cur {
                Tok::Str(ref s) => s.clone(),
                Tok::Html(ref s) => s.clone(),
                _ => return Err(self.syntax_error()),
            };
            value.push_str(&next);
            // concat() stores with agstrdup, which does not set the HTML bit.
            html = false;
            self.advance()?;
        }
        Ok((value, html))
    }

    // -- attributes ----------------------------------------------------------

    /// `attrstmt : attrtype optmacroname attrlist {attrstmt(...)}`.
    fn attrstmt(&mut self) -> Result<(), ParseError> {
        let cat = if self.is_kw("graph") {
            AttrCat::Graph
        } else if self.is_kw("node") {
            AttrCat::Node
        } else if self.is_kw("edge") {
            AttrCat::Edge
        } else {
            return Err(self.syntax_error());
        };
        self.advance()?;

        // optmacroname : atom '=' | empty. Once an atom is shifted only the
        // '=' can follow, so `node x [...]` is a syntax error at '['.
        let mut macroname = None;
        if self.at_atom() {
            let name = self.atom()?;
            if self.cur != Tok::Eq {
                return Err(self.syntax_error());
            }
            self.advance()?;
            macroname = Some(name);
        }
        self.attrlist_required()?;
        self.attrstmt_action(cat, macroname.as_deref());
        Ok(())
    }

    /// `attrstmt`'s action: warn about macros, declare the names, then publish
    /// each value as the default of the current (sub)graph.
    fn attrstmt_action(&mut self, cat: AttrCat, macroname: Option<&str>) {
        if macroname.is_some() {
            // nomacros(): agwarningf("attribute macros not implemented") — no
            // trailing newline in the C format string.
            self.warn("attribute macros not implemented");
        }
        self.bindattrs(cat);
        let attrs: Vec<(String, String, bool)> = self
            .stack
            .last()
            .unwrap()
            .attrlist
            .iter()
            .filter(|a| a.bound)
            .map(|a| (a.name.clone(), a.value.clone(), a.html))
            .collect();
        for (name, value, html) in attrs {
            self.set_default(cat, &name, &value, html);
        }
        self.stack.last_mut().unwrap().attrlist.clear();
    }

    /// `bindattrs`: make every attribute name a declared attribute of the
    /// current graph, so that the values can be attached to objects. The
    /// `key` pseudo-attribute is skipped for edges (it names the edge and is
    /// never stored on it).
    fn bindattrs(&mut self, cat: AttrCat) {
        let names: Vec<String> = self
            .stack
            .last()
            .unwrap()
            .attrlist
            .iter()
            .filter(|a| !(matches!(cat, AttrCat::Edge) && a.name == "key"))
            .map(|a| a.name.clone())
            .collect();
        for name in &names {
            self.declare_attr(cat, name);
        }
        for a in self.stack.last_mut().unwrap().attrlist.iter_mut() {
            if matches!(cat, AttrCat::Edge) && a.name == "key" {
                continue;
            }
            a.bound = true;
        }
    }

    /// `agattr_text(S->g, kind, name, NULL)` with the `""` fallback: a name
    /// unknown on the path to the root becomes a root-level declaration with
    /// an empty default and `print` unset (`setattr` never sets it — only
    /// `attrstmt`'s loop does), and `addattr` seeds every *existing* object of
    /// that kind with the default. The model's `declare_attr` is exactly that
    /// `setattr` call, including its tail `agxset_` (attr.c:507-521), which
    /// for graph-kind attributes also inserts the empty default into the
    /// declaring subgraph's own dict.
    fn declare_attr(&mut self, cat: AttrCat, name: &str) {
        let path = self.path();
        self.g().declare_attr(&path, cat, name);
    }

    /// `attrstmt`'s value assignment: `agattr_html`/`agattr_text(S->g, kind,
    /// name, value)` — the default of the current graph, and for graph-kind
    /// attributes the graph's own value too. `set_attr_html` keeps the
    /// HTML-like bit on every slot it touches and sets `print` when this is
    /// the root, as `attrstmt` does.
    ///
    /// `setattr`'s update-local branch also carries the one `layout` special
    /// case (attr.c:265-267): a non-root graph *re*declaring `layout` warns —
    /// `agwarningf` prints it here, at parse time, ahead of everything the
    /// layout phase reports.
    fn set_default(&mut self, cat: AttrCat, name: &str, value: &str, html: bool) {
        let path = self.path();
        let update_local = self.g().set_attr_html(&path, cat, name, value, html);
        if update_local && matches!(cat, AttrCat::Graph) && name == "layout" && !path.is_empty() {
            // the trailing newline is in C's format string
            self.warn("layout attribute is invalid except on the root graph\n");
        }
    }

    fn appendattr(&mut self, name: String, value: String, html: bool) {
        self.stack.last_mut().unwrap().attrlist.push(AttrItem {
            name,
            value,
            html,
            bound: false,
        });
    }

    /// `attrlist : optattr '[' optattrdefs ']'` — `optattr` recurses into
    /// another `attrlist`, so `a[x=1][y=2]` is one attrlist whose groups all
    /// append to the same list.
    fn optattr(&mut self) -> Result<(), ParseError> {
        while self.cur == Tok::LBracket {
            self.advance()?;
            self.optattrdefs()?;
            if self.cur != Tok::RBracket {
                return Err(self.syntax_error());
            }
            self.advance()?;
        }
        Ok(())
    }

    /// `attrstmt`'s `attrlist`, which is not optional.
    fn attrlist_required(&mut self) -> Result<(), ParseError> {
        if self.cur != Tok::LBracket {
            return Err(self.syntax_error());
        }
        self.optattr()
    }

    /// `optattrdefs : {attrassignment optseparator}*`.
    fn optattrdefs(&mut self) -> Result<(), ParseError> {
        while self.at_atom() {
            let (name, _) = self.atom_html()?;
            if self.cur != Tok::Eq {
                return Err(self.syntax_error());
            }
            self.advance()?;
            let (value, html) = self.atom_html()?;
            self.appendattr(name, value, html);
            // optseparator : ';' | ',' | empty
            if matches!(self.cur, Tok::Semi | Tok::Comma) {
                self.advance()?;
            }
        }
        Ok(())
    }

    // -- endnode / endedge ---------------------------------------------------

    /// `endnode`: bind the pending attributes and apply them to every node of
    /// the statement's nodelist.
    fn endnode(&mut self) {
        self.bindattrs(AttrCat::Node);
        let attrs: Vec<(String, String, bool)> = self
            .stack
            .last()
            .unwrap()
            .attrlist
            .iter()
            .filter(|a| a.bound)
            .map(|a| (a.name.clone(), a.value.clone(), a.html))
            .collect();
        let nodes = std::mem::take(&mut self.stack.last_mut().unwrap().nodelist);
        for item in &nodes {
            for (name, value, html) in &attrs {
                self.g().set_node_attr_html(item.id, name, value, *html);
            }
        }
        let f = self.stack.last_mut().unwrap();
        f.attrlist.clear();
        f.edgelist.clear();
        f.subg = None;
    }

    /// `endedge`: bind (and pick up `key`), then walk the edge list pairwise,
    /// creating the edges in C's order.
    fn endedge(&mut self) {
        self.bindattrs(AttrCat::Edge);

        // the "key" pseudo-attribute: still unbound, last one wins
        let key = self
            .stack
            .last()
            .unwrap()
            .attrlist
            .iter()
            .filter(|a| !a.bound && a.name == "key")
            .map(|a| a.value.clone())
            .next_back();

        let edgelist = std::mem::take(&mut self.stack.last_mut().unwrap().edgelist);
        // for (p = edgelist.first; p->next; p = p->next)
        for i in 0..edgelist.len().saturating_sub(1) {
            match &edgelist[i] {
                EdgeItem::Subg(spath) => {
                    // agfstnode/agnxtnode walk the subgraph's members in
                    // creation order; the set cannot change while edges are
                    // made, so snapshot it.
                    let tails: Vec<NodeId> =
                        self.g().iter_local_nodes(spath).map(|(id, _)| id).collect();
                    for t in tails {
                        self.edgerhs(t, None, &edgelist[i + 1], key.as_deref());
                    }
                }
                EdgeItem::Nodes(list) => {
                    for item in list {
                        self.edgerhs(
                            item.id,
                            item.port.as_deref(),
                            &edgelist[i + 1],
                            key.as_deref(),
                        );
                    }
                }
            }
        }
        let f = self.stack.last_mut().unwrap();
        f.nodelist.clear();
        f.attrlist.clear();
        f.subg = None;
    }

    /// `edgerhs`: one tail against every head of the next edge-list element.
    fn edgerhs(&mut self, t: NodeId, tport: Option<&str>, hlist: &EdgeItem, key: Option<&str>) {
        match hlist {
            EdgeItem::Subg(spath) => {
                let heads: Vec<NodeId> =
                    self.g().iter_local_nodes(spath).map(|(id, _)| id).collect();
                for h in heads {
                    self.newedge(t, tport, h, None, key);
                }
            }
            EdgeItem::Nodes(list) => {
                for item in list {
                    self.newedge(t, tport, item.id, item.port.as_deref(), key);
                }
            }
        }
    }

    /// grammar.y's `newedge`: create the edge (or find the one the statement
    /// denotes), then store the ports and the statement's attributes on it.
    /// Nothing happens at all when the graph refused the edge (strict).
    fn newedge(
        &mut self,
        t: NodeId,
        tport: Option<&str>,
        h: NodeId,
        hport: Option<&str>,
        key: Option<&str>,
    ) {
        let path = self.path();
        let Some(identity) = self.edge_identity(&path, t, h, key) else {
            return;
        };
        let slot = self.g().add_edge(&path, t, h, Some(&identity));
        let idx = match slot {
            EdgeSlot::New(i) | EdgeSlot::Existing(i) => i,
            EdgeSlot::Refused => return,
        };
        // could happen with an undirected edge: the stored orientation may be
        // the reverse of the statement's, and the ports follow the statement.
        let (stored_tail, stored_head) = {
            let e = &self.g().subgraph(&path).edges[idx];
            (e.tail, e.head)
        };
        let (tp, hp) = if stored_tail != stored_head && stored_head == t {
            (hport, tport)
        } else {
            (tport, hport)
        };
        self.mkport(idx, "tailport", tp);
        self.mkport(idx, "headport", hp);
        let attrs: Vec<(String, String, bool)> = self
            .stack
            .last()
            .unwrap()
            .attrlist
            .iter()
            .filter(|a| a.bound)
            .map(|a| (a.name.clone(), a.value.clone(), a.html))
            .collect();
        for (name, value, html) in attrs {
            self.g().set_edge_attr_html(&path, idx, &name, &value, html);
        }
    }

    /// `mkport`: `tailport`/`headport` are ordinary edge attributes, declared
    /// on demand with an empty default and never printed as defaults (empty
    /// and unprinted).
    fn mkport(&mut self, idx: usize, name: &str, value: Option<&str>) {
        let Some(value) = value else { return };
        let path = self.path();
        self.declare_attr(AttrCat::Edge, name);
        self.g().set_edge_attr(&path, idx, name, value);
    }

    /// Edge identity, porting `agedge`'s id handling (`edge.c`) plus
    /// `id.c`/`imap.c`:
    ///
    /// * an explicit key that is not `%`-prefixed *is* the identity — equal
    ///   names share one edge (`a->b[key=k] a->b[key=k]` merges);
    /// * a literal `%`-prefixed key is looked up in the internal map and, on a
    ///   miss, reserves a *fresh* anonymous id — so it never collides with a
    ///   compiler-generated anonymous edge (`a->b a->b[key="%1"]` keeps two
    ///   edges);
    /// * an unnamed edge in a **strict** graph probes with the wildcard key
    ///   first (local, reversed for undirected, then the root), adopting the
    ///   edge it finds; in a non-strict graph C skips the probe entirely and
    ///   always creates;
    /// * the id is only reserved once `ok_to_make_edge` allows creation, so a
    ///   refused statement consumes no counter value.
    ///
    /// Returns `None` when C would refuse to make the edge.
    fn edge_identity(
        &mut self,
        path: &[usize],
        t: NodeId,
        h: NodeId,
        key: Option<&str>,
    ) -> Option<String> {
        let undirected = matches!(self.g().kind, GraphKind::Graph);
        if let Some(lit) = key {
            if !lit.starts_with(LOCAL_NAME_PREFIX) {
                return Some(lit.to_string());
            }
            if let Some((_, _, id)) =
                self.internal.iter().find(|(k, n, _)| *k == IdKind::Edge && n == lit)
            {
                return Some(id.clone());
            }
        } else if self.g().strict {
            for (p, a, b) in probe_order(path, t, h, undirected) {
                if let Some(i) = self.g().find_edge(&p, a, b, None) {
                    return Some(self.g().subgraph(&p).edges[i].key.clone());
                }
            }
        }
        // ok_to_make_edge(): no second edge over the same pair in a strict graph
        if self.g().strict && self.g().find_edge(path, t, h, None).is_some() {
            return None;
        }
        let id = self.fresh_identity();
        if let Some(lit) = key
            && lit.starts_with(LOCAL_NAME_PREFIX)
        {
            self.internal.push((IdKind::Edge, lit.to_string(), id.clone()));
        }
        Some(id)
    }

    /// `syntax_error` with a different bison message (`memory exhausted`).
    fn syntax_error_with(&self, msg: &str) -> ParseError {
        let near = self.lexeme();
        let msg = if near.is_empty() {
            format!("{msg} in line {}", self.lex.line())
        } else {
            format!("{msg} in line {} near '{}'", self.lex.line(), near)
        };
        ParseError {
            line: self.lex.line(),
            col: self.cur_col(),
            msg,
            kind: ErrorKind::Syntax,
        }
    }
}

/// The `(graph, tail, head)` probes of `agedge`'s wildcard search: local
/// first, reversed for an undirected graph, then the root.
fn probe_order(
    path: &[usize],
    t: NodeId,
    h: NodeId,
    undirected: bool,
) -> Vec<(Vec<usize>, NodeId, NodeId)> {
    let mut out = vec![(path.to_vec(), t, h)];
    if undirected {
        out.push((path.to_vec(), h, t));
    }
    out.push((Vec::new(), t, h));
    if undirected {
        out.push((Vec::new(), h, t));
    }
    out
}

/// scan.l matches these literals before `{NAME}`, so their texts can never be
/// an `atom` (a quoted `"node"` is a `T_qatom` and is fine). The match is
/// case-insensitive: the reference build generates scan.c with flex
/// `--case-insensitive` (lib/cgraph/Makefile.am:34, and write.c:196-202's
/// `strcasecmp` TOKENLIST check "must agree with scan.l"), so `Graph` and
/// `GRAPH` are the `T_graph` keyword exactly as `graph` is — probed on the
/// reference binary (`Graph {a}` parses, canon prints `graph {`). The
/// scanned text keeps its case; only the keyword *type* is what matters.
fn is_keyword(s: &str) -> bool {
    KEYWORDS.iter().any(|kw| s.eq_ignore_ascii_case(kw))
}

/// The keyword literals, in scan.l order; [`is_keyword`] and `kw_eq` match
/// them ASCII-case-insensitively.
const KEYWORDS: [&str; 6] = ["graph", "digraph", "node", "edge", "strict", "subgraph"];

/// [`is_keyword`] for one spelling, at the direct token guards.
fn kw_eq(text: &str, kw: &str) -> bool {
    text.eq_ignore_ascii_case(kw)
}
