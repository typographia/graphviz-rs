//! Behavioural tests for the DOT lexer (port of `$GV_C/lib/cgraph/scan.l`).
use graphviz::cgraph::lexer::{EdgeOp, LexError, Lexer, Tok};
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
fn warnings(src: &str) -> Vec<String> {
    let mut lx = Lexer::new(src);
    while lx.next_tok().expect("unexpected lex error") != Tok::Eof {}
    lx.take_warnings()
}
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
fn eof_state(src: &str) -> (usize, usize, Option<String>) {
    let mut lx = Lexer::new(src);
    while lx.next_tok().expect("unexpected lex error") != Tok::Eof {}
    (lx.line(), lx.column(), lx.eof_detail().map(str::to_string))
}
use Tok::{Colon, Comma, Eq, Id, LBrace, LBracket, Num, RBrace, RBracket, Semi, Str};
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
    assert_eq!(
        lex("ünïcodé_名称"),
        vec![Id("ünïcodé_名称".into()), Tok::Eof]
    );
    assert_eq!(lex("aé1"), vec![Id("aé1".into()), Tok::Eof]);
}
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
#[test]
fn numbers_follow_the_number_rule() {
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
    assert!(w[0].contains("syntax ambiguity - badly delimited number '1e' in line 1 of input splits into two tokens"), "{w:?}");
}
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
    assert!(warnings("1. 0.5").is_empty());
    let w = warnings("123abc");
    assert!(
        w[0].contains("badly delimited number '123a' in line 1 of input"),
        "{w:?}"
    );
}
#[test]
fn number_before_utf8_letter_splits_bytewise() {
    assert_eq!(
        lex("1ü"),
        vec![Num(1.0, "1".into()), Id("ü".into()), Tok::Eof]
    );
}
#[test]
fn quoted_strings_unescape_quotes_only() {
    assert_eq!(lex(r#""q\"uote""#), vec![Str("q\"uote".into()), Tok::Eof]);
    assert_eq!(lex(r#""""#), vec![Str("".into()), Tok::Eof]);
    assert_eq!(lex(r#""a\\b""#), vec![Str("a\\\\b".into()), Tok::Eof]);
    assert_eq!(lex(r#""a\q\b""#), vec![Str("a\\q\\b".into()), Tok::Eof]);
}
#[test]
fn string_newlines() {
    assert_eq!(lex("\"a\nb\""), vec![Str("a\nb".into()), Tok::Eof]);
    assert_eq!(lex("\"a\\\nb\""), vec![Str("ab".into()), Tok::Eof]);
    let mut lx = Lexer::new("\"a\nb\" x");
    assert_eq!(lx.next_tok().unwrap(), Str("a\nb".into()));
    assert_eq!(lx.next_tok().unwrap(), Id("x".into()));
    assert_eq!(lx.line(), 2);
}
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
    let (line, _, detail) = eof_state("\"abc");
    assert_eq!(line, 1);
    let detail = detail.expect("qstring note");
    assert!(detail.contains("quoted string"), "{detail}");
    assert!(detail.contains("String starting:\"abc"), "{detail}");
    let (line, _, detail) = eof_state("x\n\"abc");
    assert_eq!(line, 2);
    assert!(detail.expect("qstring note").contains("quoted string"));
}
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
    assert_eq!(lex("<a\nb>"), vec![Tok::Html("a\nb".into()), Tok::Eof]);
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
#[test]
fn comments_are_skipped() {
    assert_eq!(lex("//c\nx"), vec![Id("x".into()), Tok::Eof]);
    assert_eq!(lex("/*b*/x"), vec![Id("x".into()), Tok::Eof]);
    assert_eq!(
        lex("a// trailing\nb"),
        vec![Id("a".into()), Id("b".into()), Tok::Eof]
    );
    assert_eq!(lex("/* a * / b **/ z"), vec![Id("z".into()), Tok::Eof]);
    assert_eq!(
        lex("a/*x*/b"),
        vec![Id("a".into()), Id("b".into()), Tok::Eof]
    );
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
    let mut lx = Lexer::new("a #line 99\nb");
    assert_eq!(lx.next_tok().unwrap(), Id("a".into()));
    assert_eq!(lx.next_tok().unwrap(), Id("b".into()));
    assert_eq!(lx.line(), 2);
}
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
    let e = err("digraph{a - > b}");
    assert!(e.msg.contains("'>'"), "{}", e.msg);
    assert_eq!(e.line, 1);
}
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
    let mut lx = Lexer::new("  x\ncol");
    lx.next_tok().unwrap();
    assert_eq!(lx.token_start(), 2);
    assert_eq!(lx.token_line_start(), 0);
    assert_eq!(lx.token_column(), 3);
    let mut lx = Lexer::new("a\nb");
    while lx.next_tok().unwrap() != Tok::Eof {}
    assert_eq!(lx.token_start(), 2);
    assert_eq!(lx.token_line_start(), 2);
    assert_eq!(lx.token_column(), 1);
    let lx = Lexer::new("");
    assert_eq!(lx.token_start(), 0);
    assert_eq!(lx.token_column(), 1);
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
    let rendered = e.to_string();
    assert!(
        rendered.contains("2") && rendered.to_lowercase().contains("line"),
        "{rendered}"
    );
}
#[test]
fn unterminated_comment_counts_its_newlines() {
    let (line, col, _) = eof_state("a\n/* one\ntwo");
    assert_eq!((line, col), (3, 4));
}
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
