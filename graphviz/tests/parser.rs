//! Behavioural tests for the DOT parser (`graphviz/src/cgraph/parser.rs`), a
use graphviz::cgraph::model::{AttrCat, EdgeSlot, Graph, GraphKind};
use graphviz::cgraph::parser::{ErrorKind, parse_dot, parse_dot_opt, parse_dot_with_warnings};
use std::process::{Command, Stdio};
fn parse(input: &str) -> Graph {
    parse_dot(input).expect("input should parse")
}
fn err(input: &str) -> graphviz::cgraph::parser::ParseError {
    match parse_dot(input) {
        Ok(_) => panic!("{input:?}: expected a parse error"),
        Err(e) => e,
    }
}
fn parse_opt(input: &str) -> Option<Graph> {
    parse_dot_opt(input).expect("input should not error")
}
fn parse_with_warnings(input: &str) -> (Option<Graph>, Vec<String>) {
    let mut warnings = Vec::new();
    let g = parse_dot_with_warnings(input, &mut warnings).expect("input should parse");
    (g, warnings)
}
fn under_cross_validate(rel: &[&str]) -> Option<std::path::PathBuf> {
    let manifest = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for root in [manifest.join(".."), manifest.join("../../../..")] {
        let mut p = root.join("cross-validate");
        for part in rel {
            p.push(part);
        }
        if p.exists() {
            return Some(p);
        }
    }
    None
}
fn corpus_files() -> Option<Vec<std::path::PathBuf>> {
    let dir = under_cross_validate(&["corpus"])?;
    let mut out: Vec<_> = walk(&dir);
    out.sort();
    Some(out)
}
fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return out,
    };
    for entry in entries.filter_map(|e| e.ok()) {
        let path = entry.path();
        if path.is_dir() {
            out.extend(walk(&path));
        } else if path.extension().is_some_and(|x| x == "gv") {
            out.push(path);
        }
    }
    out
}
fn names(g: &Graph) -> Vec<&str> {
    g.iter_nodes().map(|(id, _)| g.node_name(id)).collect()
}
fn node_id(g: &Graph, name: &str) -> graphviz::cgraph::model::NodeId {
    g.nodes
        .get(name)
        .copied()
        .unwrap_or_else(|| panic!("no node {name}"))
}
fn edge_keys(g: &Graph) -> Vec<&str> {
    g.edges.iter().map(|e| e.key.as_str()).collect()
}
#[test]
fn empty_graph_seeds_the_node_label_default() {
    let g = parse("digraph {}");
    let def = g
        .attr_def(&[], AttrCat::Node, "label")
        .expect("label default seeded");
    assert_eq!(def.defval, "\\N");
    assert!(!def.print);
    assert_eq!(g.iter_nodes().count(), 0);
}
#[test]
fn named_and_strict_headers_keep_their_kind_and_name() {
    let g = parse("strict digraph G {}");
    assert!(g.strict());
    assert_eq!(g.kind(), GraphKind::Digraph);
    assert_eq!(g.name(), "G");
    let g = parse("graph {}");
    assert_eq!(g.kind(), GraphKind::Graph);
    assert!(g.is_anonymous());
    assert_eq!(g.name(), "%1");
}
#[test]
fn header_keywords_are_case_insensitive() {
    for (src, kind) in [
        ("GRAPH { a -- b }", GraphKind::Graph),
        ("Graph { a -- b }", GraphKind::Graph),
        ("DIGRAPH { a -> b }", GraphKind::Digraph),
        ("Digraph { a -> b }", GraphKind::Digraph),
    ] {
        let g = parse(src);
        assert_eq!(g.kind(), kind, "{src}");
        assert_eq!(g.iter_nodes().count(), 2, "{src}");
    }
}
#[test]
fn user_label_default_replaces_the_seed_and_prints() {
    let g = parse("digraph {node [label=x] a}");
    let def = g.attr_def(&[], AttrCat::Node, "label").unwrap();
    assert_eq!(def.defval, "x");
    assert!(def.print);
    let a = node_id(&g, "a");
    assert_eq!(g.node_attr(a, "label"), Some("x"));
}
#[test]
fn nodes_created_before_a_default_are_pinned_to_the_old_value() {
    let g = parse("digraph {a node [color=red]}");
    let a = node_id(&g, "a");
    assert_eq!(g.node_attr(a, "color"), Some(""));
    assert_eq!(
        g.attr_def(&[], AttrCat::Node, "color").unwrap().defval,
        "red"
    );
    assert!(g.attr_def(&[], AttrCat::Node, "color").unwrap().print);
    let g = parse("digraph {a->b edge [color=blue]}");
    assert_eq!(g.edge_attr(&[], 0, "color"), Some(""));
    assert_eq!(
        g.attr_def(&[], AttrCat::Edge, "color").unwrap().defval,
        "blue"
    );
}
#[test]
fn a_declaration_from_a_node_statement_is_not_printed_as_a_default() {
    let g = parse("digraph {a [color=red] b}");
    let def = g.attr_def(&[], AttrCat::Node, "color").unwrap();
    assert_eq!(def.defval, "");
    assert!(!def.print);
    assert_eq!(g.node_attr(node_id(&g, "a"), "color"), Some("red"));
    assert_eq!(g.node_attr(node_id(&g, "b"), "color"), Some(""));
}
#[test]
fn graph_kind_defaults_shadow_and_pin_like_c() {
    let g = parse("digraph {graph [rankdir=LR] subgraph x {}}");
    assert_eq!(g.attr(&[], AttrCat::Graph, "rankdir"), Some("LR"));
    assert_eq!(g.attr(&[0], AttrCat::Graph, "rankdir"), Some("LR"));
    assert!(g.attr_def(&[], AttrCat::Graph, "rankdir").unwrap().print);
    assert!(
        g.subgraph(&[0]).attrs.graph.def("rankdir").is_none(),
        "no local declaration"
    );
    let g = parse("digraph {subgraph x {} graph [rankdir=LR]}");
    assert_eq!(g.attr(&[], AttrCat::Graph, "rankdir"), Some("LR"));
    assert_eq!(g.attr(&[0], AttrCat::Graph, "rankdir"), Some(""));
    let g = parse("digraph {subgraph {graph [rankdir=LR]}}");
    assert_eq!(
        g.attr_def(&[], AttrCat::Graph, "rankdir").unwrap().defval,
        ""
    );
    assert_eq!(g.attr(&[0], AttrCat::Graph, "rankdir"), Some("LR"));
}
#[test]
fn edge_chains_are_left_associative_pairs() {
    let g = parse("digraph {a -> b -> c}");
    assert_eq!(names(&g), ["a", "b", "c"]);
    let pairs: Vec<(usize, usize)> = g.edges.iter().map(|e| (e.tail, e.head)).collect();
    assert_eq!(pairs, [(0, 1), (1, 2)]);
}
#[test]
fn a_comma_nodelist_and_a_subgraph_expand_over_the_next_element() {
    let g = parse("digraph {a,b -> {c d} -> e}");
    let pairs: Vec<(usize, usize)> = g.edges.iter().map(|e| (e.tail, e.head)).collect();
    assert_eq!(pairs, [(0, 2), (0, 3), (1, 2), (1, 3), (2, 4), (3, 4)]);
}
#[test]
fn an_empty_subgraph_makes_no_edges_but_still_creates_the_other_side() {
    let g = parse("digraph {{} -> b}");
    assert_eq!(names(&g), ["b"]);
    assert!(g.edges.is_empty());
}
#[test]
fn node_statements_create_nodes_in_source_order() {
    let g = parse("digraph {z -> {a b}}");
    assert_eq!(names(&g), ["z", "a", "b"]);
}
#[test]
fn attributes_apply_to_every_node_of_the_statement() {
    let g = parse("digraph {a,b,c [color=red]}");
    for n in ["a", "b", "c"] {
        assert_eq!(g.node_attr(node_id(&g, n), "color"), Some("red"), "{n}");
    }
}
#[test]
fn chained_bracket_groups_are_one_attrlist() {
    let g = parse("digraph {a[color=red][style=bold]}");
    let a = node_id(&g, "a");
    assert_eq!(g.node_attr(a, "color"), Some("red"));
    assert_eq!(g.node_attr(a, "style"), Some("bold"));
}
#[test]
fn graph_kind_defaults_come_from_id_equals_id() {
    let g = parse("digraph {a=1 b=2}");
    assert_eq!(g.attr_def(&[], AttrCat::Graph, "a").unwrap().defval, "1");
    assert!(g.attr_def(&[], AttrCat::Graph, "a").unwrap().print);
    assert_eq!(g.attr_def(&[], AttrCat::Graph, "b").unwrap().defval, "2");
    assert_eq!(g.attr(&[], AttrCat::Graph, "a"), Some("1"));
}
#[test]
fn graph_attr_statement_and_the_bare_assignment_agree() {
    let g = parse("digraph G {graph [charset=latin1] }");
    assert_eq!(g.attr(&[], AttrCat::Graph, "charset"), Some("latin1"));
}
#[test]
fn attrstmt_scope_is_the_current_subgraph() {
    let g = parse("digraph {subgraph {node [color=red]}}");
    assert_eq!(g.attr_def(&[], AttrCat::Node, "color").unwrap().defval, "");
    assert_eq!(
        g.attr_def(&[0], AttrCat::Node, "color").unwrap().defval,
        "red"
    );
    assert!(!g.attr_def(&[0], AttrCat::Node, "color").unwrap().print);
}
#[test]
fn subgraph_cluster_nesting_and_reopening_merge() {
    let g = parse("digraph {subgraph cluster_x {a} subgraph cluster_x {b}}");
    assert_eq!(g.subgraphs.len(), 1);
    assert_eq!(g.subgraphs[0].name(), "cluster_x");
    assert_eq!(names(&g), ["a", "b"]);
    let inner: Vec<_> = g
        .iter_local_nodes(&[0])
        .map(|(id, _)| g.node_name(id))
        .collect();
    assert_eq!(inner, ["a", "b"]);
}
#[test]
fn anonymous_subgraphs_are_kept_as_objects() {
    let g = parse("digraph {{a}}");
    assert_eq!(g.subgraphs.len(), 1);
    assert!(g.subgraphs[0].is_anonymous());
    assert_eq!(g.subgraphs[0].name(), "%3");
}
#[test]
fn ports_become_tailport_and_headport_edge_attributes() {
    let g = parse("digraph {a -> b:se:c}");
    assert_eq!(g.edge_attr(&[], 0, "headport"), Some("se:c"));
    assert_eq!(g.edge_attr(&[], 0, "tailport"), None);
    let g = parse("digraph {a:ne -> b}");
    assert_eq!(g.edge_attr(&[], 0, "tailport"), Some("ne"));
    assert_eq!(g.edge_attr(&[], 0, "headport"), None);
    let g = parse("digraph {a:\"p\":ne -> b}");
    assert_eq!(g.edge_attr(&[], 0, "tailport"), Some("p:ne"));
}
#[test]
fn ports_on_a_node_statement_are_dropped() {
    let g = parse("digraph {a:ne}");
    assert_eq!(names(&g), ["a"]);
    assert!(g.node_attr(0, "port").is_none());
}
#[test]
fn html_values_land_in_their_attribute_with_the_html_bit() {
    let g = parse("digraph {a [label=<x>]}");
    let a = node_id(&g, "a");
    assert_eq!(g.node_attr(a, "label"), Some("x"));
    assert!(g.node(a).attrs.is_html("label"));
    let g = parse("digraph {a [label=\"<x>\"]}");
    assert_eq!(g.node_attr(node_id(&g, "a"), "label"), Some("<x>"));
    assert!(!g.node(node_id(&g, "a")).attrs.is_html("label"));
    let g = parse("digraph {node [label=<>]}");
    let def = g.attr_def(&[], AttrCat::Node, "label").unwrap();
    assert_eq!(def.defval, "");
    assert!(def.html);
}
#[test]
fn plus_concatenates_quoted_atoms_only() {
    let g = parse("digraph {\"a\"+\"b\" -> c}");
    assert_eq!(names(&g), ["ab", "c"]);
    let g = parse("digraph {a [label=\"x\"+\"y\"]}");
    assert_eq!(g.node_attr(0, "label"), Some("xy"));
    let e = err("digraph {a + b}");
    assert_eq!(e.msg, "syntax error in line 1 near '+'");
}
#[test]
fn numbers_keep_their_raw_text_as_the_id() {
    let g = parse("digraph {1 -> 2}");
    assert_eq!(names(&g), ["1", "2"]);
}
#[test]
fn strict_graphs_merge_and_merge_attributes() {
    let g = parse("strict digraph {a->b a->b [color=red]}");
    assert_eq!(g.edges.len(), 1);
    assert_eq!(g.edge_attr(&[], 0, "color"), Some("red"));
    let g = parse("strict graph {a--b; b--a [color=red]}");
    assert_eq!(g.edges.len(), 1);
    assert_eq!(g.edge_attr(&[], 0, "color"), Some("red"));
}
#[test]
fn non_strict_parallel_edges_stay_separate() {
    let g = parse("digraph {a->b a->b}");
    assert_eq!(g.edges.len(), 2);
    assert_ne!(g.edges[0].key, g.edges[1].key);
}
#[test]
fn key_pseudo_attribute_names_the_edge_and_is_not_stored() {
    let g = parse("digraph {a->b [key=k]}");
    assert_eq!(g.edges[0].key, "k");
    assert_eq!(g.edge_attr(&[], 0, "key"), None);
    assert!(g.edges[0].is_named());
    let g = parse("digraph {1 -> 2 [key=\"k\"]; 1 -> 2 [key=\"k\"]}");
    assert_eq!(g.edges.len(), 1);
    let g = parse("graph {a--b [key=\"k1\"] a--b [key=\"k2\"]}");
    assert_eq!(edge_keys(&g), ["k1", "k2"]);
}
#[test]
fn key_is_an_ordinary_attribute_for_nodes_and_graphs() {
    let g = parse("digraph {a [key=x]}");
    assert_eq!(g.node_attr(0, "key"), Some("x"));
}
#[test]
fn edge_key_on_the_edge_kind_declares_nothing() {
    let g = parse("digraph {edge [key=x]}");
    assert!(g.attr_def(&[], AttrCat::Edge, "key").is_none());
}
#[test]
fn anonymous_edges_get_unique_percent_identities() {
    let g = parse("digraph {a->b a->b}");
    assert_eq!(edge_keys(&g), ["%3", "%5"]);
    assert!(!g.edges[0].is_named());
    let g = parse("digraph {{a} c->d}");
    assert_eq!(g.subgraphs[0].name(), "%3");
    assert_eq!(g.edges[0].key, "%5");
}
#[test]
fn a_literal_percent_key_never_collides_with_an_anonymous_edge() {
    let g = parse("digraph {a->b [key=\"%1\"] a->b}");
    assert_eq!(g.edges.len(), 2);
    assert_eq!(edge_keys(&g), ["%3", "%5"]);
    let g = parse("digraph {a->b a->b [key=\"%1\"]}");
    assert_eq!(g.edges.len(), 2);
    assert_eq!(edge_keys(&g), ["%3", "%5"]);
    let g = parse("digraph {a->b [key=\"%1\"] a->b [key=\"%1\"]}");
    assert_eq!(g.edges.len(), 1, "the same literal maps to the same id");
    assert!(!g.edges[0].is_named());
}
#[test]
fn strict_graph_refusals_consume_no_identity() {
    let g = parse("strict digraph {a->b a->b [key=\"%1\"]}");
    assert_eq!(g.edges.len(), 1);
    assert_eq!(g.edge_attr(&[], 0, "color"), None);
    let g = parse("strict digraph {a->b a->b}");
    assert_eq!(g.edges.len(), 1);
    assert_eq!(edge_keys(&g), ["%3"]);
}
#[test]
fn an_edge_in_a_subgraph_installs_up_to_the_root() {
    let g = parse("digraph {subgraph x {a->b}}");
    assert_eq!(g.subgraphs.len(), 1);
    assert_eq!(g.subgraphs[0].edges.len(), 1);
    assert_eq!(g.edges.len(), 1);
    assert_eq!(g.subgraph(&[0]).edges[0].key, g.edges[0].key);
}
#[test]
fn undirected_port_swap_follows_the_stored_orientation() {
    let g = parse("strict graph {a--b; b--a:ne [color=red]}");
    assert_eq!(g.edges.len(), 1);
    assert_eq!(g.edge_attr(&[], 0, "tailport"), Some("ne"));
    assert_eq!(g.edge_attr(&[], 0, "headport"), None);
}
#[test]
fn parsing_stops_at_the_root_closing_brace() {
    assert_eq!(names(&parse("digraph{a->b}}")), ["a", "b"]);
    assert_eq!(names(&parse("digraph{a->b} junk")), ["a", "b"]);
    assert_eq!(names(&parse("digraph{a} digraph{b}")), ["a"]);
}
#[test]
fn empty_input_produces_no_graph_and_no_error() {
    assert!(parse_opt("").is_none());
    assert!(parse_opt("\n# a comment\n").is_none());
    assert!(
        parse_opt("@@@ digraph{a}").is_none(),
        "@ is the EOF sentinel"
    );
    let e = err("");
    assert_eq!(e.kind, ErrorKind::NoGraph);
}
#[test]
fn scanner_errors_carry_the_exact_aagerror_text() {
    let e = err("digraph{\"abc}");
    assert_eq!(
        e.msg,
        "syntax error in line 1 scanning a quoted string (missing endquote? longer than 16384?)\nString starting:\"abc}"
    );
    assert_eq!(e.line, 1);
    let e = err("digraph{\"");
    assert_eq!(
        e.msg,
        "syntax error in line 1 scanning a quoted string (missing endquote? longer than 16384?)"
    );
    let e = err("digraph{a<b}");
    assert_eq!(
        e.msg,
        "syntax error in line 1 scanning a HTML string (missing '>'? bad nesting? longer than 16384?)\nString starting:<b}"
    );
    let e = err("digraph{/*abc");
    assert_eq!(
        e.msg,
        "syntax error in line 1 scanning a /*...*/ comment (missing '*/? longer than 16384?)"
    );
}
const SYNTAX_ERRORS: &[(&str, &str, usize)] = &[
    ("digraph {", "syntax error in line 1", 1),
    ("digraph", "syntax error in line 1", 1),
    ("strict", "syntax error in line 1", 1),
    ("digraph{subgraph", "syntax error in line 1", 1),
    ("digraph{subgraph {a}", "syntax error in line 1", 1),
    ("digraph{a->}", "syntax error in line 1 near '}'", 1),
    ("digraph{a->b->}", "syntax error in line 1 near '}'", 1),
    ("digraph{a--b}", "syntax error in line 1 near '--'", 1),
    ("digraph{a->b--c}", "syntax error in line 1 near '--'", 1),
    ("graph{a->b}", "syntax error in line 1 near '->'", 1),
    ("digraph{a[b}", "syntax error in line 1 near '}'", 1),
    ("digraph{a=[}", "syntax error in line 1 near '['", 1),
    ("digraph{;}", "syntax error in line 1 near ';'", 1),
    ("digraph{%}", "syntax error in line 1 near '%'", 1),
    ("{a}", "syntax error in line 1 near '{'", 1),
    ("digraph{strict}", "syntax error in line 1 near 'strict'", 1),
    ("graph strict {}", "syntax error in line 1 near 'strict'", 1),
    (
        "digraph{graph \"x\" }",
        "syntax error in line 1 near '}'",
        1,
    ),
    ("digraph{a + b}", "syntax error in line 1 near '+'", 1),
    ("digraph{a->b [a]}", "syntax error in line 1 near ']'", 1),
    ("digraph{a->b [a=]}", "syntax error in line 1 near ']'", 1),
    ("digraph{a->b [,]}", "syntax error in line 1 near ','", 1),
    (
        "digraph{a->b [a=1;;b=2]}",
        "syntax error in line 1 near ';'",
        1,
    ),
    ("digraph{a,b,}", "syntax error in line 1 near '}'", 1),
    ("digraph{x=1, y=2}", "syntax error in line 1 near ','", 1),
    ("digraph{subgraph=}", "syntax error in line 1 near '='", 1),
    (
        "digraph{node x [a=1]}",
        "syntax error in line 1 near '['",
        1,
    ),
    ("digraph{node n=5}", "syntax error in line 1 near '5'", 1),
    (
        "digraph{a[graph=1]}",
        "syntax error in line 1 near 'graph'",
        1,
    ),
    ("digraph{a@b}", "syntax error in line 1 near '@'", 1),
    ("digraph {\n  a ->\n}", "syntax error in line 3 near '}'", 3),
    (
        "digraph{graph \"x\ny\" }",
        "syntax error in line 2 near '}'",
        2,
    ),
];
#[test]
fn syntax_error_table_matches_the_reference_messages() {
    for (input, msg, line) in SYNTAX_ERRORS {
        let e = err(input);
        assert_eq!(e.msg, *msg, "input {input:?}");
        assert_eq!(e.line, *line, "input {input:?}");
        assert_eq!(e.kind, ErrorKind::Syntax, "input {input:?}");
    }
}
#[test]
#[ignore = "slow (~35s): deep nesting is quadratic in the model's path walk"]
fn bison_stack_exhaustion_is_reproduced() {
    let nest = |n: usize| format!("digraph{{{}a{}}}", "{".repeat(n), "}".repeat(n));
    assert!(parse_dot_opt(&nest(3331)).is_ok(), "3331 still parses");
    let e = err(&nest(3332));
    assert_eq!(e.msg, "memory exhausted in line 1 near 'a'");
}
#[test]
fn chknum_warnings_are_drained_in_order_and_parsing_continues() {
    let (g, warnings) = parse_with_warnings("digraph{a 12abc b}");
    let g = g.unwrap();
    assert_eq!(names(&g), ["a", "12", "abc", "b"]);
    assert_eq!(
        warnings,
        [
            "syntax ambiguity - badly delimited number '12a' in line 1 of input splits into two tokens\n"
        ]
    );
}
#[test]
fn attribute_macros_warn_without_a_trailing_newline() {
    let (g, warnings) = parse_with_warnings("digraph{node n=[color=red]}");
    let g = g.unwrap();
    assert_eq!(warnings, ["attribute macros not implemented"]);
    let def = g.attr_def(&[], AttrCat::Node, "color").unwrap();
    assert_eq!(def.defval, "red");
    assert!(def.print);
}
#[test]
fn every_corpus_file_parses() {
    let Some(paths) = corpus_files() else {
        println!("skipping corpus sweep: cross-validate/corpus not found");
        return;
    };
    let mut checked = 0;
    for path in paths {
        let bytes = std::fs::read(&path).expect("read corpus file");
        let src: String = bytes.iter().map(|&b| b as char).collect();
        match parse_dot_opt(&src) {
            Ok(Some(_)) => checked += 1,
            Ok(None) => panic!("{}: no graph parsed", path.display()),
            Err(e) => panic!("{}: {}", path.display(), e),
        }
    }
    println!("corpus sweep: {checked} files parsed");
    assert!(
        checked >= 85,
        "expected the full corpus (85 files), got {checked}"
    );
}
fn oracle() -> Option<std::path::PathBuf> {
    let p = under_cross_validate(&["ref-root", "bin", "dot"]);
    match p {
        Some(p) => Some(p),
        None => {
            println!(
                "skipping oracle check: cross-validate/ref-root/bin/dot not found (see cross-validate/build-ref.sh)"
            );
            None
        }
    }
}
fn run_oracle(dot: &std::path::Path, input: &str) -> (String, String) {
    use std::io::Write;
    let mut child = Command::new(dot)
        .arg("-Tcanon")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn reference dot");
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(input.as_bytes())
        .ok();
    let out = child.wait_with_output().expect("wait for reference dot");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}
#[test]
fn oracle_error_and_warning_probes_agree() {
    let Some(dot) = oracle() else { return };
    let mut cases: Vec<&str> = SYNTAX_ERRORS.iter().map(|(i, _, _)| *i).collect();
    cases.extend([
        "digraph{\"abc}",
        "digraph{\"",
        "digraph{a<b}",
        "digraph{/*abc",
        "digraph{a node [color=red]}",
        "digraph{a 12abc b}",
        "digraph{a->b [key=\"%1\"] a->b}",
        "digraph{a->b a->b [key=\"%1\"]}",
        "strict digraph {a->b a->b [color=red]}",
        "digraph{{} -> b}",
        "digraph{a:ne}",
        "digraph{a->b:se:c}",
        "digraph{\"a\"+\"b\" -> c}",
        "digraph{a[color=red][style=bold]}",
        "digraph{a=1 b=2}",
        "digraph graph {}",
        "digraph{a {b}}",
        "digraph{a->b {c}}",
        "digraph{subgraph {a}->b}",
        "digraph{{a}->b}",
        "digraph{a->subgraph {b}}",
        "digraph{\"a\"=5}",
        "digraph{a[1=2]}",
        "digraph{graph [rankdir=LR] subgraph x {}}",
        "digraph{subgraph {graph [rankdir=LR]}}",
        "digraph{subgraph cluster_x {a} subgraph cluster_x {b}}",
        "digraph{a->b}}",
        "digraph{a} digraph{b}",
        "@@@",
        "",
    ]);
    for input in cases {
        let (stdout, stderr) = run_oracle(&dot, input);
        let mut warnings = Vec::new();
        let result = parse_dot_with_warnings(input, &mut warnings);
        match &result {
            Ok(Some(_)) => {
                assert!(
                    !stderr.contains("Error:"),
                    "{input:?}: C reported an error, the port parsed it: {stderr:?}"
                );
                assert!(!stdout.is_empty(), "{input:?}: C produced no output");
            }
            Ok(None) => {
                assert!(
                    stdout.is_empty() && stderr.is_empty(),
                    "{input:?}: C printed {stdout:?} / {stderr:?}"
                );
            }
            Err(e) => {
                assert_eq!(e.kind, ErrorKind::Syntax, "{input:?}");
                let expected = format!("Error: <stdin>: {}\n", e.msg);
                assert_eq!(stderr, expected, "{input:?}: error text differs");
                assert!(
                    stdout.is_empty(),
                    "{input:?}: C discarded the graph, expected no output"
                );
            }
        }
        let expected: Vec<String> = stderr
            .lines()
            .filter(|l| l.starts_with("Warning: "))
            .map(|l| format!("{}\n", l.strip_prefix("Warning: ").unwrap()))
            .map(|l| l.replace(" of <stdin> splits", " of input splits"))
            .collect();
        assert_eq!(warnings, expected, "{input:?}: warnings differ");
    }
}
#[test]
fn oracle_accepts_the_whole_corpus() {
    let Some(dot) = oracle() else { return };
    let Some(paths) = corpus_files() else {
        println!("skipping oracle corpus check: cross-validate/corpus not found");
        return;
    };
    for path in paths {
        let bytes = std::fs::read(&path).expect("read corpus file");
        let src: String = bytes.iter().map(|&b| b as char).collect();
        let (stdout, stderr) = run_oracle(&dot, &src);
        let result = parse_dot_opt(&src);
        assert!(
            result.is_ok(),
            "{}: port failed but C exited 0 ({} bytes out)",
            path.display(),
            stdout.len()
        );
        assert!(
            !stderr.contains("Error:"),
            "{}: C reported {}",
            path.display(),
            stderr
        );
    }
}
#[test]
#[ignore = "slow (~35s): deep nesting is quadratic in the model's path walk"]
fn deep_nesting_agrees_with_the_oracle() {
    let Some(dot) = oracle() else {
        panic!("deep-nesting pin is oracle-required: build cross-validate/ref-root (RULEBOOK §7.6)")
    };
    let nest = |n: usize| format!("digraph{{{}a{}}}", "{".repeat(n), "}".repeat(n));
    for n in [10usize, 100, 3331, 3332] {
        let input = nest(n);
        let (stdout, stderr) = run_oracle(&dot, &input);
        let result = parse_dot_with_warnings(&input, &mut Vec::new());
        match result {
            Ok(Some(_)) => {
                assert!(!stderr.contains("Error:"), "depth {n}: C said {stderr:?}");
                assert!(!stdout.is_empty());
            }
            Err(e) => {
                assert_eq!(stderr, format!("Error: <stdin>: {}\n", e.msg), "depth {n}");
            }
            Ok(None) => panic!("depth {n}: unexpected empty parse"),
        }
    }
}
#[test]
fn refused_edges_report_refused() {
    let mut g = Graph::new(GraphKind::Digraph, "", true);
    let a = g.add_node(&[], "a");
    let b = g.add_node(&[], "b");
    assert_eq!(g.add_edge(&[], a, b, Some("k")), EdgeSlot::New(0));
    assert_eq!(g.add_edge(&[], a, b, Some("k2")), EdgeSlot::Refused);
    assert_eq!(g.edges.len(), 1);
}
#[test]
fn parse_error_columns_point_at_the_offending_token() {
    let e = err("digraph { a -> }");
    assert_eq!(e.line, 1);
    assert_eq!(e.col, 16);
    let e = err("digraph {\n  a\n  a -> }\n}");
    assert_eq!(e.line, 3);
    assert_eq!(e.col, 8);
    let e = err("digraph { a [label=\"open");
    assert_eq!(e.line, 1);
    assert_eq!(e.col, 25);
    assert!(e.msg.contains("scanning a quoted string"), "{}", e.msg);
    let text = e.to_string();
    assert!(text.contains("(line 1, column 25)"), "{text}");
}
#[test]
fn line_directive_renumbering_keeps_the_best_effort_lexeme() {
    let e = err("digraph{a@b}");
    assert_eq!(e.line, 1);
    assert_eq!(e.col, 10);
    assert_eq!(e.msg, "syntax error in line 1 near '@'");
    let e = err("#line 6 \"a.gv\"\ndigraph{@}\n");
    assert_eq!(e.line, 6);
    assert_eq!(e.col, 9);
    assert_eq!(e.msg, "syntax error in line 6");
    let e = err("digraph {\n  a\n#line 1 \"r.gv\"\n  b\n  c\n  d ]\n}\n");
    assert_eq!(e.line, 3);
    assert_eq!(e.col, 5);
    assert_eq!(e.msg, "syntax error in line 3 near 'e'");
    let e = err("#line 2 \"s.gv\"\ndigraph{a !}");
    assert_eq!(e.line, 2);
    assert_eq!(e.col, 11);
    assert_eq!(e.msg, "syntax error in line 2 near '!'");
    let e = err("#line 3 \"f.gv\"\ndigraph { a -> }\n");
    assert_eq!(e.line, 3);
    assert_eq!(e.col, 16);
    assert_eq!(e.msg, "syntax error in line 3");
    let e = err("digraph {\n#line 400 \"y.gv\"\n a -> }\n");
    assert_eq!(e.line, 400);
    assert_eq!(e.col, 7);
    assert_eq!(e.msg, "syntax error in line 400");
}
