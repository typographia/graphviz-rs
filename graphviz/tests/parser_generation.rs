//! Tests for the generated DOT syntax tables/parser pilot (G-T2I-13).
//! Generation determinism/`--check` lives in tools/parser-gen/tests; here we
//! exercise the generated token/literal/rule tables through the runtime.
use drawing_ir::{FrontendOptions, FrontendRegistry, verify_module};
use graphviz::dot_syntax::{
    DotSyntaxErrorKind, DotTokenKind, keyword_table, literal_table, parse_dot_syntax,
};
use graphviz::ir_frontend::register_dot_frontend;
use std::rc::Rc;

fn flatten(node: &Rc<graphviz::dot_syntax::DotParseNode>, out: &mut Vec<(String, usize, usize)>) {
    out.push((
        node.rule_name().to_string(),
        node.start_token,
        node.end_token,
    ));
    for child in &node.children {
        flatten(child, out);
    }
}

fn spans(parse: &graphviz::dot_syntax::DotParse) -> Vec<(String, usize, usize)> {
    let mut out = Vec::new();
    flatten(&parse.tree, &mut out);
    out
}

#[test]
fn generated_tables_are_derived_from_grammar_and_cover_dot_skeleton() {
    assert_eq!(
        keyword_table(),
        &["digraph", "edge", "graph", "node", "strict", "subgraph"]
    );
    let literals = literal_table();
    for expected in [
        "->", "--", "{", "}", "[", "]", ":", "=", ",", ";", "+", "graph", "node", "edge", "strict",
        "digraph", "subgraph",
    ] {
        assert!(literals.contains(&expected), "missing literal {expected:?}");
    }
    let mut sorted = literals.to_vec();
    sorted.sort_unstable();
    assert_eq!(
        literals,
        sorted.as_slice(),
        "literal table must be sorted/deterministic"
    );
}

#[test]
fn legal_dot_token_stream_parse_tree_and_spans() {
    let source = r#"strict digraph "G" {
  graph [rankdir=LR, bgcolor="white"];
  node [shape=box];
  edge [color=red];
  subgraph cluster_0 {
    label = "cluster";
    a:port:sw -> b [label=<<b>x</b>>, weight=2];
  }
  a -> b -> c;
  n1 [label="hello" + " world"];
}"#;
    let parse = parse_dot_syntax(source).expect("legal DOT must parse");
    assert_eq!(parse.tree.rule_name(), "Document");
    assert_eq!(parse.tree.start_token, 0);
    assert_eq!(parse.tree.end_token, parse.tokens.len());
    assert_eq!(parse.tokens.last().unwrap().kind, DotTokenKind::Eof);

    // Token stream/span coverage: keywords, IDs, numbers, quoted strings,
    // HTML placeholder, punctuation, edge operators, ports and assignments.
    let kinds: Vec<DotTokenKind> = parse.tokens.iter().map(|t| t.kind).collect();
    for expected in [
        DotTokenKind::Id,
        DotTokenKind::Num,
        DotTokenKind::Str,
        DotTokenKind::Html,
        DotTokenKind::DirectedEdge,
        DotTokenKind::LBrace,
        DotTokenKind::RBrace,
        DotTokenKind::LBracket,
        DotTokenKind::RBracket,
        DotTokenKind::Colon,
        DotTokenKind::Eq,
        DotTokenKind::Plus,
        DotTokenKind::Semi,
        DotTokenKind::Comma,
    ] {
        assert!(kinds.contains(&expected), "token kind {expected:?} missing");
    }
    let html = parse
        .tokens
        .iter()
        .find(|t| t.kind == DotTokenKind::Html)
        .expect("HTML token");
    assert_eq!(html.text, "<b>x</b>");
    assert!(html.line >= 6);
    assert!(html.column >= 1);
    assert!(parse.tokens.windows(2).all(|w| w[0].offset <= w[1].offset));

    // Parse tree carries rule names and token spans; children stay in bounds.
    let node_spans = spans(&parse);
    assert!(node_spans.iter().any(|(name, _, _)| name == "Body"));
    assert!(node_spans.iter().any(|(name, _, _)| name == "SubgraphStmt"));
    assert!(node_spans.iter().any(|(name, _, _)| name == "NodeOrEdge"));
    assert!(node_spans.iter().any(|(name, _, _)| name == "AttrList"));
    assert!(node_spans.iter().any(|(name, _, _)| name == "Port"));
    assert!(node_spans.iter().any(|(name, _, _)| name == "Concat"));
    for (_, start, end) in &node_spans {
        assert!(start <= end && *end <= parse.tokens.len());
    }
    let vertex_a = parse
        .tokens
        .iter()
        .position(|t| t.kind == DotTokenKind::Id && t.text == "a")
        .unwrap();
    assert!(
        node_spans
            .iter()
            .any(|(name, start, end)| name == "Node" && *start <= vertex_a && vertex_a < *end)
    );

    // Deterministic on repeat.
    let again = parse_dot_syntax(source).expect("repeat parse");
    assert_eq!(parse.tokens, again.tokens);
    assert_eq!(spans(&parse), spans(&again));

    // Undirected graph and edge operator acceptance.
    let undirected = parse_dot_syntax("graph { a -- b -- c }").expect("undirected");
    assert!(
        undirected
            .tokens
            .iter()
            .any(|t| t.kind == DotTokenKind::UndirectedEdge)
    );
}

#[test]
fn legal_variants_accept_id_number_keyword_positions_and_empty_attrs() {
    for source in [
        "digraph {}",
        "graph G {}",
        "strict graph {}",
        "DIGRAPH { A -> B }",
        "digraph { 1 -> 2.5; \"q\" -> <x> }",
        "digraph { a []; b [x=1; y=2, z=3] }",
        "digraph { a [label=<<b>x</b>>] }",
        "digraph { a -> { b c } -> d }",
        "digraph { subgraph s { a } }",
        "digraph { graph [k=v]; node [k=v]; edge [k=v] }",
        "digraph { x = y }",
        "digraph { a:port -> b:sw [w=3] }",
    ] {
        parse_dot_syntax(source).unwrap_or_else(|e| panic!("valid DOT failed: {source:?}: {e}"));
    }
}

#[test]
fn invalid_dot_reports_lexical_and_syntax_errors_with_spans() {
    let syntax = parse_dot_syntax("digraph {\n  a ->\n}").expect_err("missing edge operand");
    assert_eq!(syntax.kind, DotSyntaxErrorKind::Syntax);
    assert_eq!(syntax.line, 3);
    assert_eq!(syntax.column, 1);
    assert!(
        syntax.message.contains("DOT syntax error"),
        "{}",
        syntax.message
    );
    assert!(
        syntax.message.contains("line 3, column 1"),
        "{}",
        syntax.message
    );
    assert!(syntax.message.contains("unexpected"), "{}", syntax.message);
    assert!(syntax.offset > 0);

    let cases = [
        ("digraph { a -> }", 1),
        ("digraph {", 1),
        ("not a graph", 1),
        ("digraph { graph }", 1),
        ("digraph { a = }", 1),
        ("digraph { a [label=1] } trailing", 1),
    ];
    for (source, line) in cases {
        let err = parse_dot_syntax(source).expect_err(source);
        assert_eq!(err.kind, DotSyntaxErrorKind::Syntax, "{source:?}");
        assert_eq!(err.line, line, "{source:?}: {}", err.message);
        assert!(err.column >= 1, "{source:?}");
        assert!(!err.message.is_empty(), "{source:?}");
        // Same diagnostic on repeat (deterministic).
        assert_eq!(err, parse_dot_syntax(source).unwrap_err());
    }

    let lexical = parse_dot_syntax("digraph {\n  !\n}").expect_err("lex");
    assert_eq!(lexical.kind, DotSyntaxErrorKind::Lexical);
    assert_eq!(lexical.line, 2);
    assert!(lexical.column >= 1);
    assert!(
        lexical.message.contains("DOT lexical error"),
        "{}",
        lexical.message
    );
}

#[test]
fn dot_frontend_registry_still_parses_and_returns_generated_spans() {
    let mut registry = FrontendRegistry::new();
    register_dot_frontend(&mut registry).expect("register dot");
    let legal = r#"strict digraph "rank" {
        graph [rankdir=LR];
        node [shape=box];
        subgraph cluster_a {
            label = "cluster";
            a:port -> b [label=<<b>x</b>>, weight=2];
        }
        b -> c;
    }"#;
    let module = registry
        .parse("dot", legal, &FrontendOptions::default())
        .expect("registry parse legal DOT");
    verify_module(&module).expect("verified module");
    let via_helper = registry
        .parse("graphviz", legal, &FrontendOptions::default())
        .expect("alias parse");
    assert_eq!(module, via_helper);

    let malformed = "digraph {\n  a ->\n}";
    let err = registry
        .parse("dot", malformed, &FrontendOptions::default())
        .expect_err("malformed DOT must fail");
    assert_eq!(err.frontend, "dot");
    let span = err.span.expect("span");
    assert_eq!(span.line, 3);
    assert_eq!(span.column, 1);
    assert!(err.message.contains("DOT syntax error"), "{}", err.message);

    let lexical = registry
        .parse("dot", "digraph {\n  !\n}", &FrontendOptions::default())
        .expect_err("unterminated string must fail");
    let span = lexical.span.expect("lex span");
    assert!(span.line >= 1 && span.column >= 1);
    assert!(!lexical.message.is_empty());
}

#[cfg(feature = "text-mermaid")]
fn flatten_mermaid(
    parse: &graphviz::mermaid_syntax::MermaidHeaderParse,
    index: u32,
    out: &mut Vec<(String, usize, usize)>,
) {
    let node = &parse.nodes[index as usize];
    out.push((
        node.rule_name().to_string(),
        node.start_token,
        node.end_token,
    ));
    for &child in &node.children {
        flatten_mermaid(parse, child, out);
    }
}

#[cfg(feature = "text-mermaid")]
#[test]
fn generated_mermaid_header_tables_parse_tree_and_spans() {
    use graphviz::mermaid_syntax::{
        MermaidTokenKind, header_keywords, header_literals, parse_header,
    };

    let keywords = header_keywords();
    assert_eq!(keywords.len(), 31);
    let mut sorted = keywords.to_vec();
    sorted.sort_unstable();
    assert_eq!(
        keywords,
        sorted.as_slice(),
        "header keyword table must be sorted/deterministic"
    );
    assert_eq!(header_literals(), keywords);
    for expected in [
        "flowchart",
        "graph",
        "sequencediagram",
        "statediagram",
        "classdiagram",
        "erdiagram",
        "pie",
        "requirementdiagram",
        "c4context",
        "c4container",
        "c4component",
        "c4dynamic",
        "c4deployment",
        "c4",
        "architecture",
        "xychart",
        "treemap",
        "gitgraph",
        "sankey",
        "mindmap",
        "timeline",
        "journey",
        "zenuml",
        "packet",
        "kanban",
        "radar",
        "gantt",
        "block",
        "class",
        "state",
        "quadrantchart",
    ] {
        assert!(
            keywords.contains(&expected),
            "missing header keyword {expected}"
        );
    }

    let parse = parse_header("FLOWCHART LR").expect("generated header parse");
    assert_eq!(parse.keyword_rule, "Flowchart");
    assert_eq!(parse.rest, "LR");
    assert_eq!(parse.root().rule_name(), "Document");
    assert_eq!(parse.root().start_token, 0);
    assert_eq!(parse.root().end_token, parse.tokens.len());
    let kinds: Vec<MermaidTokenKind> = parse.tokens.iter().map(|t| t.kind).collect();
    assert_eq!(
        kinds,
        vec![
            MermaidTokenKind::Word,
            MermaidTokenKind::Tail,
            MermaidTokenKind::Eof
        ]
    );
    assert_eq!(parse.tokens[0].text, "FLOWCHART");
    assert_eq!(parse.tokens[1].text, "LR");
    assert_eq!(parse.tokens[1].offset, 10);
    assert_eq!(parse.tokens[1].column, 11);
    assert!(parse.tokens.windows(2).all(|w| w[0].offset <= w[1].offset));

    let mut spans = Vec::new();
    flatten_mermaid(&parse, parse.root, &mut spans);
    assert!(
        spans.iter().any(|(name, start, end)| name == "Header"
            && *start == 0
            && *end <= parse.tokens.len())
    );
    assert!(
        spans
            .iter()
            .any(|(name, start, end)| name == "Flowchart" && *start == 0 && *end == 1)
    );
    for (_, start, end) in &spans {
        assert!(start <= end && *end <= parse.tokens.len());
    }

    for (header, rule) in [
        ("flowchart", "Flowchart"),
        ("graph", "Flowchart"),
        ("classDiagram", "Class"),
        ("class", "Class"),
        ("stateDiagram", "State"),
        ("state", "State"),
        ("sequenceDiagram", "Sequence"),
        ("erDiagram", "Er"),
        ("pie", "Pie"),
        ("mindmap", "Mindmap"),
        ("journey", "Journey"),
        ("timeline", "Timeline"),
        ("gantt", "Gantt"),
        ("requirementDiagram", "Requirement"),
        ("gitGraph", "GitGraph"),
        ("C4Context", "C4"),
        ("c4", "C4"),
        ("sankey-beta", "Sankey"),
        ("quadrantChart", "Quadrant"),
        ("zenuml", "ZenUml"),
        ("block-beta", "Block"),
        ("packet-beta", "Packet"),
        ("kanban", "Kanban"),
        ("architecture-beta", "Architecture"),
        ("radar-beta", "Radar"),
        ("treemap-beta", "Treemap"),
        ("xychart-beta", "XYChart"),
    ] {
        let parsed = parse_header(header)
            .unwrap_or_else(|err| panic!("header {header:?} must parse: {err}"));
        assert_eq!(parsed.keyword_rule, rule, "header {header:?}");
    }

    let parsed = parse_header("  C4Container extra stuff  ").expect("c4 alias");
    assert_eq!(parsed.keyword_rule, "C4");
    assert_eq!(parsed.rest, "extra stuff");
    let mut parsed_spans = Vec::new();
    flatten_mermaid(&parsed, parsed.root, &mut parsed_spans);
    let again = parse_header("  C4Container extra stuff  ").expect("repeat");
    assert_eq!(parsed.tokens, again.tokens);
    let mut again_spans = Vec::new();
    flatten_mermaid(&again, again.root, &mut again_spans);
    assert_eq!(parsed_spans, again_spans);
    assert!(
        parsed_spans
            .iter()
            .any(|(name, start, end)| name == "C4" && *start == 0 && *end == 1)
    );

    for bad in ["bogus", "", "flowchartX", "graph1", "_flowchart"] {
        let err = parse_header(bad).expect_err("unsupported header must fail");
        assert_eq!(err.column, 1, "{bad:?}: {}", err.message);
        assert_eq!(err.offset, 0, "{bad:?}");
        assert!(!err.expected.is_empty(), "{bad:?}");
        assert!(
            err.message.contains("Mermaid header syntax error"),
            "{bad:?}: {}",
            err.message
        );
        assert_eq!(
            parse_header(bad).expect_err("deterministic error"),
            err,
            "{bad:?}"
        );
    }
}
