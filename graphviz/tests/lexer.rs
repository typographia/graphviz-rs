//! Behavioural tests for the DOT lexer (port of `$GV_C/lib/cgraph/scan.l`).
//!
//! Every expectation below was cross-checked against upstream by running the
//! exact scan.l rule patterns/actions through a scratch flex scanner, so the
//! quirks asserted here (number splitting, `@` as EOF, BOM absorption, ...)
//! are upstream behaviour and not accidents of this port.

use graphviz::cgraph::lexer::{EdgeOp, LexError, Lexer, Tok};

/// Lex `src` fully, returning every token including the final `Tok::Eof`.
fn lex(src: &str) -> Vec<Tok> {
    let mut lx = Lexer::new(src);
    let mut out = Vec::new();
    loop {
        match lx.next_tok().expect("unexpected lex error") {
            Tok::Eof => {
                out.push(Tok::Eof);
                break;
            }
            t => out.push(t),
        }
    }
    out
}

/// Lex `src` fully, returning the accumulated `chkNum` warnings.
fn warnings(src: &str) -> Vec<String> {
    let mut lx = Lexer::new(src);
    while lx.next_tok().expect("unexpected lex error") != Tok::Eof {}
    lx.take_warnings()
}

/// Lex `src` and return the first error.
fn err(src: &str) -> LexError {
    let mut lx = Lexer::new(src);
    loop {
        match lx.next_tok() {
            Ok(Tok::Eof) => panic!("expected a lex error, got clean EOF"),
            Ok(_) => {}
            Err(e) => return e,
        }
    }
}

/// Lex `src` to the end and return the end-of-input state: the scanner's line
/// and column plus `aagerror`'s start-condition note (`None` when the input
/// ended in `INITIAL`).  C's flex scanner ends the scan at EOF inside a
/// string or comment instead of raising a scanner error; only the parser's
/// rejection of the EOF lookahead makes `aagerror` print the note.
fn eof_state(src: &str) -> (usize, usize, Option<String>) {
    let mut lx = Lexer::new(src);
    while lx.next_tok().expect("unexpected lex error") != Tok::Eof {}
    (lx.line(), lx.column(), lx.eof_detail().map(str::to_string))
}

use Tok::{Colon, Comma, Eq, Id, LBrace, LBracket, Num, RBrace, RBracket, Semi, Str};

// ---------------------------------------------------------------- identifiers

#[test]
fn identifiers() {
    assert_eq!(
        lex("a b_1"),
        vec![Id("a".into()), Id("b_1".into()), Tok::Eof]
    );
    assert_eq!(
        lex("_a1 b-c"),
        vec![
            Id("_a1".into()),
            Id("b".into()),
            Tok::EdgeOp(EdgeOp::Minus),
            Id("c".into()),
            Tok::Eof
        ]
    );
}

#[test]
fn utf8_identifiers() {
    // scan.l's LETTER class is [A-Za-z_\200-\377]: every non-ASCII byte is an
    // ID character, so whole UTF-8 identifiers lex as one NAME.
    assert_eq!(
        lex("ünïcodé_名称"),
        vec![Id("ünïcodé_名称".into()), Tok::Eof]
    );
    assert_eq!(lex("aé1"), vec![Id("aé1".into()), Tok::Eof]);
}

/// The keyword rules match their literals **case-insensitively** — the
/// reference build generates scan.c with flex `--case-insensitive`
/// (`lib/cgraph/Makefile.am:34`, corroborated by write.c:196-202's
/// `strcasecmp` TOKENLIST check), so `Graph` lexes as the `graph` keyword
/// exactly as `graph` does (oracle-probed: `Graph {a}` parses to `graph {`).
/// The token is `Id` carrying the *scanned* text — case preserved, which is
/// what the writer would echo for the one place a keyword lexeme could
/// surface — and the parser matches it case-insensitively. A keyword
/// extended by ID characters (`graph1`, `NODES`) is longer than the keyword
/// rule, so `{NAME}` wins and it stays an ordinary identifier.
#[test]
fn keywords_match_case_insensitively_and_come_back_as_id_carrying_their_case() {
    assert_eq!(
        lex("node edge graph digraph strict subgraph"),
        vec![
            Id("node".into()),
            Id("edge".into()),
            Id("graph".into()),
            Id("digraph".into()),
            Id("strict".into()),
            Id("subgraph".into()),
            Tok::Eof
        ]
    );
    assert_eq!(
        lex("Node EDGE Graph DIGRAPH Strict SUBGRAPH"),
        vec![
            Id("Node".into()),
            Id("EDGE".into()),
            Id("Graph".into()),
            Id("DIGRAPH".into()),
            Id("Strict".into()),
            Id("SUBGRAPH".into()),
            Tok::Eof
        ]
    );
    // longest match: a keyword extended by ID characters is just a NAME
    assert_eq!(
        lex("graphs graph_ node1 digraph2"),
        vec![
            Id("graphs".into()),
            Id("graph_".into()),
            Id("node1".into()),
            Id("digraph2".into()),
            Tok::Eof
        ]
    );
}

// -------------------------------------------------------------------- numbers

#[test]
fn numbers_follow_the_number_rule() {
    // NUMBER: [-]?(({DIGIT}+(\.{DIGIT}*)?)|(\.{DIGIT}+))(\.|{LETTER})?
    assert_eq!(
        lex("1.5 -.5 1. 42 .5"),
        vec![
            Num(1.5, "1.5".into()),
            Num(-0.5, "-.5".into()),
            Num(1.0, "1.".into()),
            Num(42.0, "42".into()),
            Num(0.5, ".5".into()),
            Tok::Eof
        ]
    );
}

/// NUMBER has no exponent part: upstream lexes `1e-3` as three atoms (`1`,
/// `e`, `-3`) and warns. The raw source text is preserved on every `Num`.
#[test]
fn numbers_have_no_exponent_form() {
    assert_eq!(
        lex("1e-3"),
        vec![
            Num(1.0, "1".into()),
            Id("e".into()),
            Num(-3.0, "-3".into()),
            Tok::Eof
        ]
    );
    let w = warnings("1e-3");
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(
        w[0].contains("syntax ambiguity - badly delimited number '1e' in line 1 of input splits into two tokens"),
        "{w:?}"
    );
}

/// chkNum: a number whose last matched character is a letter, or a number with
/// two dots, is cut back by one character and re-scanned.
#[test]
fn badly_delimited_numbers_split() {
    assert_eq!(
        lex("123abc"),
        vec![Num(123.0, "123".into()), Id("abc".into()), Tok::Eof]
    );
    assert_eq!(
        lex("12.34.56"),
        vec![
            Num(12.34, "12.34".into()),
            Num(0.56, ".56".into()),
            Tok::Eof
        ]
    );
    assert_eq!(
        lex("1..2"),
        vec![Num(1.0, "1.".into()), Num(0.2, ".2".into()), Tok::Eof]
    );
    // a single trailing dot is *not* split: `1.` is one atom
    assert!(warnings("1. 0.5").is_empty());
    let w = warnings("123abc");
    assert!(
        w[0].contains("badly delimited number '123a' in line 1 of input"),
        "{w:?}"
    );
}

/// yyless(leng-1) drops a single *byte*; with a multi-byte trailing letter the
/// continuation byte is re-scanned as (part of) the next ID.
#[test]
fn number_before_utf8_letter_splits_bytewise() {
    assert_eq!(
        lex("1ü"),
        vec![Num(1.0, "1".into()), Id("ü".into()), Tok::Eof]
    );
}

// -------------------------------------------------------------------- strings

#[test]
fn quoted_strings_unescape_quotes_only() {
    assert_eq!(lex(r#""q\"uote""#), vec![Str("q\"uote".into()), Tok::Eof]);
    assert_eq!(lex(r#""""#), vec![Str("".into()), Tok::Eof]);
    // scan.l keeps *both* characters of `\\`
    assert_eq!(lex(r#""a\\b""#), vec![Str("a\\\\b".into()), Tok::Eof]);
    // any other backslash sequence passes through verbatim (no \n handling)
    assert_eq!(lex(r#""a\q\b""#), vec![Str("a\\q\\b".into()), Tok::Eof]);
}

#[test]
fn string_newlines() {
    // a raw newline is kept and counts towards the line number
    assert_eq!(lex("\"a\nb\""), vec![Str("a\nb".into()), Tok::Eof]);
    // `\<newline>` is dropped (line continuation) and also counts
    assert_eq!(lex("\"a\\\nb\""), vec![Str("ab".into()), Tok::Eof]);
    let mut lx = Lexer::new("\"a\nb\" x");
    assert_eq!(lx.next_tok().unwrap(), Str("a\nb".into()));
    assert_eq!(lx.next_tok().unwrap(), Id("x".into()));
    assert_eq!(lx.line(), 2);
}

/// scan.l emits one T_qatom per quoted string; nothing joins `"a" "b"` (the C
/// parser rejects the second atom). grammar.y concatenates only with an
/// explicit `+` (`qatom '+' T_qatom`), which scan.l hands over as a plain `+`.
#[test]
fn adjacent_strings_are_not_joined() {
    assert_eq!(
        lex(r#""a" "b""#),
        vec![Str("a".into()), Str("b".into()), Tok::Eof]
    );
    assert_eq!(
        lex(r#""a""b""#),
        vec![Str("a".into()), Str("b".into()), Tok::Eof]
    );
    assert_eq!(
        lex(r#""a" + "b""#),
        vec![Str("a".into()), Tok::Plus, Str("b".into()), Tok::Eof]
    );
}

#[test]
fn unterminated_string_ends_the_scan_with_the_qstring_note() {
    // flex ends the scan at EOF in `qstring` (token 0); the note is what
    // `aagerror` adds when the parser rejects that EOF lookahead.
    let (line, _, detail) = eof_state("\"abc");
    assert_eq!(line, 1);
    let detail = detail.expect("qstring note");
    assert!(detail.contains("quoted string"), "{detail}");
    assert!(detail.contains("String starting:\"abc"), "{detail}");
    let (line, _, detail) = eof_state("x\n\"abc");
    assert_eq!(line, 2);
    assert!(detail.expect("qstring note").contains("quoted string"));
}

// ----------------------------------------------------------------- html labels

#[test]
fn html_labels_strip_only_the_outer_brackets() {
    assert_eq!(
        lex("<<b>hi</b>>"),
        vec![Tok::Html("<b>hi</b>".into()), Tok::Eof]
    );
    assert_eq!(lex("<a<b>c>"), vec![Tok::Html("a<b>c".into()), Tok::Eof]);
    assert_eq!(
        lex(r#"<<a href="x">y</a>>"#),
        vec![Tok::Html(r#"<a href="x">y</a>"#.into()), Tok::Eof]
    );
    // raw newlines are kept and counted
    assert_eq!(lex("<a\nb>"), vec![Tok::Html("a\nb".into()), Tok::Eof]);
    // the closing `>` leaves the scanner; a stray second one is not a token
    assert_eq!(lex("<a>"), vec![Tok::Html("a".into()), Tok::Eof]);
    let e = err("<a>>");
    assert!(e.to_string().contains("line 1"), "{}", e);
}

#[test]
fn unterminated_html_ends_the_scan_with_the_hstring_note() {
    let (line, _, detail) = eof_state("x\n<abc");
    assert_eq!(line, 2);
    let detail = detail.expect("hstring note");
    assert!(detail.contains("HTML"), "{detail}");
    assert!(detail.contains("String starting:<abc"), "{detail}");
}

// ------------------------------------------------------------------- comments

#[test]
fn comments_are_skipped() {
    assert_eq!(lex("//c\nx"), vec![Id("x".into()), Tok::Eof]);
    assert_eq!(lex("/*b*/x"), vec![Id("x".into()), Tok::Eof]);
    assert_eq!(
        lex("a// trailing\nb"),
        vec![Id("a".into()), Id("b".into()), Tok::Eof]
    );
    // block comments do not nest, and a `*` not followed by `/` does not end them
    assert_eq!(lex("/* a * / b **/ z"), vec![Id("z".into()), Tok::Eof]);
    assert_eq!(
        lex("a/*x*/b"),
        vec![Id("a".into()), Id("b".into()), Tok::Eof]
    );
    // newlines inside comments still count
    let mut lx = Lexer::new("a\n/* c1\nc2\n*/ b");
    assert_eq!(lx.next_tok().unwrap(), Id("a".into()));
    assert_eq!(lx.next_tok().unwrap(), Id("b".into()));
    assert_eq!(lx.line(), 4);
}

#[test]
fn unterminated_comment_ends_the_scan_with_the_comment_note() {
    let (line, _, detail) = eof_state("x\n/* still open");
    assert_eq!(line, 2);
    assert!(detail.expect("comment note").contains("comment"));
}

// ----------------------------------------------------------- `#` / cpp lines

#[test]
fn line_directives_renumber_lines_and_name_the_file() {
    let mut lx = Lexer::new("# 100\nq");
    assert_eq!(lx.next_tok().unwrap(), Id("q".into()));
    assert_eq!(lx.line(), 100);
    assert_eq!(lx.file_name(), None);

    let mut lx = Lexer::new("#line 42 \"f.gv\"\nq");
    assert_eq!(lx.next_tok().unwrap(), Id("q".into()));
    assert_eq!(lx.line(), 42);
    assert_eq!(lx.file_name(), Some("f.gv"));
}

#[test]
fn hash_lines_without_a_number_are_discarded() {
    assert_eq!(lex("#foo\nnode"), vec![Id("node".into()), Tok::Eof]);
    assert_eq!(lex("#-5\nq"), vec![Id("q".into()), Tok::Eof]);
    let mut lx = Lexer::new("#nolinenumber\nq");
    assert_eq!(lx.next_tok().unwrap(), Id("q".into()));
    assert_eq!(lx.line(), 2);
}

#[test]
fn hash_only_starts_a_directive_at_line_start() {
    // mid-line `#` is the shell-comment rule: discarded, no renumbering
    let mut lx = Lexer::new("a #line 99\nb");
    assert_eq!(lx.next_tok().unwrap(), Id("a".into()));
    assert_eq!(lx.next_tok().unwrap(), Id("b".into()));
    assert_eq!(lx.line(), 2);
}

// ------------------------------------------------------------------- edge ops

#[test]
fn edge_ops_depend_on_the_graph_type() {
    assert_eq!(
        lex("digraph{a->b}"),
        vec![
            Id("digraph".into()),
            LBrace,
            Id("a".into()),
            Tok::EdgeOp(EdgeOp::Directed),
            Id("b".into()),
            RBrace,
            Tok::Eof
        ]
    );
    assert_eq!(
        lex("graph{a--b}"),
        vec![
            Id("graph".into()),
            LBrace,
            Id("a".into()),
            Tok::EdgeOp(EdgeOp::Undirected),
            Id("b".into()),
            RBrace,
            Tok::Eof
        ]
    );
    // wrong graph type: both characters are consumed but C returns a bare '-'
    assert_eq!(
        lex("digraph{a--b}"),
        vec![
            Id("digraph".into()),
            LBrace,
            Id("a".into()),
            Tok::EdgeOp(EdgeOp::Minus),
            Id("b".into()),
            RBrace,
            Tok::Eof
        ]
    );
    assert_eq!(
        lex("graph{a->b}"),
        vec![
            Id("graph".into()),
            LBrace,
            Id("a".into()),
            Tok::EdgeOp(EdgeOp::Minus),
            Id("b".into()),
            RBrace,
            Tok::Eof
        ]
    );
}

#[test]
fn bare_edge_ops_before_any_graph_header() {
    // graphType is still unset at the top level, so both ops are bare '-'
    assert_eq!(lex("--"), vec![Tok::EdgeOp(EdgeOp::Minus), Tok::Eof]);
    assert_eq!(lex("->"), vec![Tok::EdgeOp(EdgeOp::Minus), Tok::Eof]);
    assert_eq!(
        lex("a--b"),
        vec![
            Id("a".into()),
            Tok::EdgeOp(EdgeOp::Minus),
            Id("b".into()),
            Tok::Eof
        ]
    );
    assert_eq!(
        lex("a->b"),
        vec![
            Id("a".into()),
            Tok::EdgeOp(EdgeOp::Minus),
            Id("b".into()),
            Tok::Eof
        ]
    );
}

#[test]
fn first_graph_keyword_fixes_the_graph_type() {
    assert_eq!(
        lex("digraph{a->b}graph{c--d}"),
        vec![
            Id("digraph".into()),
            LBrace,
            Id("a".into()),
            Tok::EdgeOp(EdgeOp::Directed),
            Id("b".into()),
            RBrace,
            Id("graph".into()),
            LBrace,
            Id("c".into()),
            Tok::EdgeOp(EdgeOp::Minus),
            Id("d".into()),
            RBrace,
            Tok::Eof
        ]
    );
}

#[test]
fn minus_and_gt_are_separate_things() {
    // a lone '-' is the same bare '-' token C hands its parser ...
    assert_eq!(
        lex("digraph{a - b}"),
        vec![
            Id("digraph".into()),
            LBrace,
            Id("a".into()),
            Tok::EdgeOp(EdgeOp::Minus),
            Id("b".into()),
            RBrace,
            Tok::Eof
        ]
    );
    // ... and a space-separated `- >` never forms an edgeop (the stray `>` is
    // not a DOT token upstream either; C's parser rejects it near '>')
    let e = err("digraph{a - > b}");
    assert!(e.msg.contains("'>'"), "{}", e.msg);
    assert_eq!(e.line, 1);
}

// -------------------------------------------------------------- punctuation

#[test]
fn punctuation_tokens() {
    assert_eq!(
        lex("{[]},;:="),
        vec![
            LBrace,
            LBracket,
            RBracket,
            RBrace,
            Comma,
            Semi,
            Colon,
            Eq,
            Tok::Eof
        ]
    );
    // ports: `a:ne:"x"`
    assert_eq!(
        lex(r#"a:ne:"x""#),
        vec![
            Id("a".into()),
            Colon,
            Id("ne".into()),
            Colon,
            Str("x".into()),
            Tok::Eof
        ]
    );
}

// ------------------------------------------------------------------ quirks

/// `@` is scan.l's GRAPH_EOF_TOKEN; upstream's own parser stops there.
#[test]
fn at_sign_is_the_eof_sentinel() {
    assert_eq!(lex("@"), vec![Tok::Eof]);
    assert_eq!(lex("1@2"), vec![Num(1.0, "1".into()), Tok::Eof]);
}

#[test]
fn eof_is_sticky() {
    let mut lx = Lexer::new("");
    assert_eq!(lx.next_tok().unwrap(), Tok::Eof);
    assert_eq!(lx.next_tok().unwrap(), Tok::Eof);
}

/// A lex error stops the scanner for good: later calls repeat it rather than
/// scan on from a half-consumed position.
#[test]
fn error_is_sticky() {
    let mut lx = Lexer::new("a ! b");
    assert_eq!(lx.next_tok().unwrap(), Id("a".into()));
    let first = lx.next_tok().unwrap_err();
    assert_eq!(first.line, 1);
    assert_eq!(lx.next_tok().unwrap_err(), first);
    assert_eq!(lx.next_tok().unwrap_err(), first);
}

#[test]
fn whitespace_is_skipped_and_lines_counted() {
    assert_eq!(
        lex("x\r\ny\tz"),
        vec![Id("x".into()), Id("y".into()), Id("z".into()), Tok::Eof]
    );
    let mut lx = Lexer::new("x\r\ny\tz");
    assert_eq!(lx.next_tok().unwrap(), Id("x".into()));
    assert_eq!(lx.next_tok().unwrap(), Id("y".into()));
    assert_eq!(lx.line(), 2);
}

/// The BOM rule loses to {NAME} under flex's longest-match: a BOM followed
/// directly by ID characters becomes part of the identifier upstream.
#[test]
fn bom_handling_matches_flex_longest_match() {
    assert_eq!(
        lex("\u{feff} digraph{}"),
        vec![Id("digraph".into()), LBrace, RBrace, Tok::Eof]
    );
    assert_eq!(
        lex("\u{feff}digraph{}"),
        vec![Id("\u{feff}digraph".into()), LBrace, RBrace, Tok::Eof]
    );
}

// ---------------------------------------------------------------- positions

/// The byte offsets behind [`Lexer::token_column`]: the parser consumes the
/// token's start offset directly (T9 F2 — recovering it from the
/// (line, column) pair cost one O(line-length) walk per token), so the pair
/// it relies on is pinned here, including the column's own line and the
/// stale-position rule at end of input (`Lexer::scan` records a position
/// only when a token is produced, which is what keeps C's empty `yytext`).
#[test]
fn token_byte_offsets_are_recorded() {
    let mut lx = Lexer::new("ab\ncd");
    lx.next_tok().unwrap();
    assert_eq!(lx.token_start(), 0);
    assert_eq!(lx.token_line_start(), 0);
    assert_eq!((lx.token_line(), lx.token_column()), (1, 1));
    lx.next_tok().unwrap();
    assert_eq!(lx.token_start(), 3);
    assert_eq!(lx.token_line_start(), 3);
    assert_eq!((lx.token_line(), lx.token_column()), (2, 1));

    // the column is counted from the token's own line, not the scanner's
    // current one
    let mut lx = Lexer::new("  x\ncol");
    lx.next_tok().unwrap();
    assert_eq!(lx.token_start(), 2);
    assert_eq!(lx.token_line_start(), 0);
    assert_eq!(lx.token_column(), 3);

    // end of input keeps the last token's offsets (no token was produced)
    let mut lx = Lexer::new("a\nb");
    while lx.next_tok().unwrap() != Tok::Eof {}
    assert_eq!(lx.token_start(), 2);
    assert_eq!(lx.token_line_start(), 2);
    assert_eq!(lx.token_column(), 1);

    // ... and before the first token both offsets sit at the start
    let lx = Lexer::new("");
    assert_eq!(lx.token_start(), 0);
    assert_eq!(lx.token_column(), 1);

    // a multi-byte character counts as one column but two bytes: the `é`
    // token starts at byte 8, character 9
    let mut lx = Lexer::new("digraph{é}");
    assert_eq!(lx.next_tok().unwrap(), Id("digraph".into()));
    assert_eq!(lx.next_tok().unwrap(), LBrace);
    assert_eq!(lx.next_tok().unwrap(), Id("é".into()));
    assert_eq!(lx.token_start(), 8);
    assert_eq!(lx.token_line_start(), 0);
    assert_eq!(lx.token_column(), 9);
    assert_eq!(lx.next_tok().unwrap(), RBrace);
    assert_eq!(lx.token_start(), 10);
    assert_eq!(lx.token_column(), 10);
}

#[test]
fn token_positions_are_reported() {
    let mut lx = Lexer::new("ab\ncd");
    lx.next_tok().unwrap();
    assert_eq!((lx.token_line(), lx.token_column()), (1, 1));
    lx.next_tok().unwrap();
    assert_eq!((lx.token_line(), lx.token_column()), (2, 1));

    let mut lx = Lexer::new("  x\ncol");
    lx.next_tok().unwrap();
    assert_eq!((lx.token_line(), lx.token_column()), (1, 3));
}

#[test]
fn illegal_char_error_has_line_and_col() {
    let e = err("!");
    assert_eq!((e.line, e.col), (1, 1));
    assert!(e.msg.contains("line 1"), "{}", e.msg);
    assert!(e.msg.contains("'!'"), "{}", e.msg);

    let e = err("a\nb!");
    assert_eq!((e.line, e.col), (2, 2));
    assert!(e.msg.contains("line 2"), "{}", e.msg);
    // the rendered message carries the position too
    let rendered = e.to_string();
    assert!(
        rendered.contains("2") && rendered.to_lowercase().contains("line"),
        "{rendered}"
    );
}

/// Found by differential fuzzing against the upstream flex rules: the error for
/// an unterminated `/*...*/` must count the newlines inside the comment.
#[test]
fn unterminated_comment_counts_its_newlines() {
    let (line, col, _) = eof_state("a\n/* one\ntwo");
    assert_eq!((line, col), (3, 4));
}

/// Found by differential fuzzing: scan.l stores a `#line` file name only when
/// it is non-empty (`if (e != p && *e == '"')`), so an empty name leaves the
/// `chkNum` warnings reporting `of input`.
#[test]
fn empty_line_directive_filename_is_not_recorded() {
    let mut lx = Lexer::new("#line 5\"\"\n1.5s");
    assert_eq!(lx.next_tok().unwrap(), Num(1.5, "1.5".into()));
    assert_eq!(lx.next_tok().unwrap(), Id("s".into()));
    let w = lx.take_warnings();
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(w[0].contains("in line 5 of input splits"), "{w:?}");
    assert!(!w[0].contains("of  "), "{w:?}");
}
