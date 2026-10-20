//! Behavioural tests for the DOT parser (`graphviz/src/cgraph/parser.rs`), a
//! port of `$GV_C/lib/cgraph/grammar.y` plus its reader actions.
//!
//! Model-state expectations were derived from grammar.y/`edge.c`/`attr.c`/
//! `id.c` and cross-checked against the reference binary
//! (`cross-validate/ref-root/bin/dot -Tcanon`); the probe input is quoted in
//! each test. The `oracle_*` tests at the bottom re-run those probes live and
//! compare stderr/exit-status, skipping with a hint when the binary is not
//! installed.

use std::process::{Command, Stdio};

use graphviz::cgraph::model::{AttrCat, EdgeSlot, Graph, GraphKind};
use graphviz::cgraph::parser::{ErrorKind, parse_dot, parse_dot_opt, parse_dot_with_warnings};

// ---------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------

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

/// Parses and returns the warnings C would have printed on stderr.
fn parse_with_warnings(input: &str) -> (Option<Graph>, Vec<String>) {
    let mut warnings = Vec::new();
    let g = parse_dot_with_warnings(input, &mut warnings).expect("input should parse");
    (g, warnings)
}

/// Resolves a path under `cross-validate/`, which lives in the repository root.
/// In a `.superpowers/wt/<task>` worktree the checkout root is three levels up
/// from the crate, and the worktree's own `cross-validate` copy does not carry
/// the reference tree.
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

/// Every `.gv` file of the corpus, sorted (the top level plus `custom/`).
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
    g.iter_nodes().map(|(_, n)| n.name.as_str()).collect()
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

// ---------------------------------------------------------------------------
// the seeded `node [label="\N"]` default
// ---------------------------------------------------------------------------

#[test]
fn empty_graph_seeds_the_node_label_default() {
    // `digraph {}` -> canon emits `node [label="\N"];` even with no nodes:
    // gvContext() declares it on the proto graph and agmakedatadict copies it
    // into every main graph (attr.c:118-126).
    let g = parse("digraph {}");
    let def = g
        .attr_def(&[], AttrCat::Node, "label")
        .expect("label default seeded");
    assert_eq!(def.defval, "\\N");
    // print is NOT set: write_dict prints it only because the value is
    // non-empty, and a user declaration still controls it.
    assert!(!def.print);
    assert_eq!(g.iter_nodes().count(), 0);
}

#[test]
fn named_and_strict_headers_keep_their_kind_and_name() {
    // `strict digraph G {}`, `graph {}`
    let g = parse("strict digraph G {}");
    assert!(g.strict);
    assert_eq!(g.kind, GraphKind::Digraph);
    assert_eq!(g.name, "G");

    let g = parse("graph {}"); // an unnamed root reserves an anonymous id
    assert_eq!(g.kind, GraphKind::Graph);
    assert!(g.is_anonymous());
    assert_eq!(g.name, "%1");
}

#[test]
fn header_keywords_are_case_insensitive() {
    // scan.l is built with --case-insensitive: GRAPH/DIGRAPH are the same
    // keyword rules as graph/digraph, and the action that fixes the graph
    // type (scan.l:100-104) is the only observable effect - the token stays
    // an Id carrying its scanned case either way. A case-sensitive
    // comparison leaves graphType unset, so GRAPH { a -- b } would parse as
    // a *directed* graph (and reject the -- edge).
    for (src, kind) in [
        ("GRAPH { a -- b }", GraphKind::Graph),
        ("Graph { a -- b }", GraphKind::Graph),
        ("DIGRAPH { a -> b }", GraphKind::Digraph),
        ("Digraph { a -> b }", GraphKind::Digraph),
    ] {
        let g = parse(src);
        assert_eq!(g.kind, kind, "{src}");
        assert_eq!(g.iter_nodes().count(), 2, "{src}");
    }
}

#[test]
fn user_label_default_replaces_the_seed_and_prints() {
    // `digraph {node [label=x] a}` -> `node [label=x];` + `a;` (the node was
    // created after the declaration, so its own value is the default).
    let g = parse("digraph {node [label=x] a}");
    let def = g.attr_def(&[], AttrCat::Node, "label").unwrap();
    assert_eq!(def.defval, "x");
    assert!(def.print);
    let a = node_id(&g, "a");
    assert_eq!(g.node_attr(a, "label"), Some("x"));
}

#[test]
fn nodes_created_before_a_default_are_pinned_to_the_old_value() {
    // `digraph {a node [color=red]}` -> canon prints `a [color=""]`: bindattrs
    // declares color with an empty default first (seeding the existing node),
    // then the default is updated without touching existing objects.
    let g = parse("digraph {a node [color=red]}");
    let a = node_id(&g, "a");
    assert_eq!(g.node_attr(a, "color"), Some(""));
    assert_eq!(
        g.attr_def(&[], AttrCat::Node, "color").unwrap().defval,
        "red"
    );
    assert!(g.attr_def(&[], AttrCat::Node, "color").unwrap().print);

    // the same for edges: `digraph {a->b edge [color=blue]}` -> `a -> b [color=""]`
    let g = parse("digraph {a->b edge [color=blue]}");
    assert_eq!(g.edge_attr(&[], 0, "color"), Some(""));
    assert_eq!(
        g.attr_def(&[], AttrCat::Edge, "color").unwrap().defval,
        "blue"
    );
}

#[test]
fn a_declaration_from_a_node_statement_is_not_printed_as_a_default() {
    // `digraph {a [color=red] b}` -> canon has NO `node [color=""]` line,
    // because bindattrs (unlike attrstmt) leaves `print` unset.
    let g = parse("digraph {a [color=red] b}");
    let def = g.attr_def(&[], AttrCat::Node, "color").unwrap();
    assert_eq!(def.defval, "");
    assert!(!def.print);
    assert_eq!(g.node_attr(node_id(&g, "a"), "color"), Some("red"));
    assert_eq!(g.node_attr(node_id(&g, "b"), "color"), Some(""));
}

#[test]
fn graph_kind_defaults_shadow_and_pin_like_c() {
    // `digraph {graph [rankdir=LR] subgraph x {}}` -> the subgraph keeps its
    // own value at "LR" (it did not exist when the default was declared, so it
    // inherited the snapshot)
    let g = parse("digraph {graph [rankdir=LR] subgraph x {}}");
    assert_eq!(g.attr(&[], AttrCat::Graph, "rankdir"), Some("LR"));
    assert_eq!(g.attr(&[0], AttrCat::Graph, "rankdir"), Some("LR"));
    assert!(g.attr_def(&[], AttrCat::Graph, "rankdir").unwrap().print);
    assert!(
        g.subgraph(&[0]).attrs.graph.def("rankdir").is_none(),
        "no local declaration"
    );

    // `digraph {subgraph x {} graph [rankdir=LR]}` -> unviewsubgraphsattr pins
    // the existing subgraph to its own value, so a later read there stays ""
    let g = parse("digraph {subgraph x {} graph [rankdir=LR]}");
    assert_eq!(g.attr(&[], AttrCat::Graph, "rankdir"), Some("LR"));
    assert_eq!(g.attr(&[0], AttrCat::Graph, "rankdir"), Some(""));

    // `digraph {subgraph {graph [rankdir=LR]}}` -> a local definition shadows
    // the (empty) root default, and is not printed as a root default
    let g = parse("digraph {subgraph {graph [rankdir=LR]}}");
    assert_eq!(
        g.attr_def(&[], AttrCat::Graph, "rankdir").unwrap().defval,
        ""
    );
    assert_eq!(g.attr(&[0], AttrCat::Graph, "rankdir"), Some("LR"));
}

// ---------------------------------------------------------------------------
// statements, nodes, edges
// ---------------------------------------------------------------------------

#[test]
fn edge_chains_are_left_associative_pairs() {
    // `digraph {a -> b -> c}` -> a->b and b->c, in that order
    let g = parse("digraph {a -> b -> c}");
    assert_eq!(names(&g), ["a", "b", "c"]);
    let pairs: Vec<(usize, usize)> = g.edges.iter().map(|e| (e.tail, e.head)).collect();
    assert_eq!(pairs, [(0, 1), (1, 2)]);
}

#[test]
fn a_comma_nodelist_and_a_subgraph_expand_over_the_next_element() {
    // `digraph {a,b -> {c d} -> e}` ->
    // a->c, a->d, b->c, b->d, c->e, d->e (grammar.y walks the edge list
    // pairwise; subgraph members come out in creation order)
    let g = parse("digraph {a,b -> {c d} -> e}");
    let pairs: Vec<(usize, usize)> = g.edges.iter().map(|e| (e.tail, e.head)).collect();
    assert_eq!(pairs, [(0, 2), (0, 3), (1, 2), (1, 3), (2, 4), (3, 4)]);
}

#[test]
fn an_empty_subgraph_makes_no_edges_but_still_creates_the_other_side() {
    // `digraph {{} -> b}` -> `b;` and no edge (endedge iterates nothing)
    let g = parse("digraph {{} -> b}");
    assert_eq!(names(&g), ["b"]);
    assert!(g.edges.is_empty());
}

#[test]
fn node_statements_create_nodes_in_source_order() {
    // `digraph {z -> {a b}}` -> creation order z, a, b (appendnode runs when
    // each atom reduces, which is the canon node order)
    let g = parse("digraph {z -> {a b}}");
    assert_eq!(names(&g), ["z", "a", "b"]);
}

#[test]
fn attributes_apply_to_every_node_of_the_statement() {
    // `digraph {a,b,c [color=red]}` -> all three get color
    let g = parse("digraph {a,b,c [color=red]}");
    for n in ["a", "b", "c"] {
        assert_eq!(g.node_attr(node_id(&g, n), "color"), Some("red"), "{n}");
    }
}

#[test]
fn chained_bracket_groups_are_one_attrlist() {
    // `digraph {a[color=red][style=bold]}` -> both land on a
    let g = parse("digraph {a[color=red][style=bold]}");
    let a = node_id(&g, "a");
    assert_eq!(g.node_attr(a, "color"), Some("red"));
    assert_eq!(g.node_attr(a, "style"), Some("bold"));
}

#[test]
fn graph_kind_defaults_come_from_id_equals_id() {
    // `digraph {a=1 b=2}` -> graph defaults a=1, b=2 (attrstmt T_graph), each
    // statement carrying one assignment
    let g = parse("digraph {a=1 b=2}");
    assert_eq!(g.attr_def(&[], AttrCat::Graph, "a").unwrap().defval, "1");
    assert!(g.attr_def(&[], AttrCat::Graph, "a").unwrap().print);
    assert_eq!(g.attr_def(&[], AttrCat::Graph, "b").unwrap().defval, "2");
    assert_eq!(g.attr(&[], AttrCat::Graph, "a"), Some("1"));
}

#[test]
fn graph_attr_statement_and_the_bare_assignment_agree() {
    // `digraph {graph [charset=latin1]}` (corpus/Latin1.gv) is the same
    // attrstmt path as `charset=latin1`
    let g = parse("digraph G {graph [charset=latin1] }");
    assert_eq!(g.attr(&[], AttrCat::Graph, "charset"), Some("latin1"));
}

#[test]
fn attrstmt_scope_is_the_current_subgraph() {
    // `digraph {subgraph {node [color=red]}}` -> the default is declared at
    // the root (bindattrs) with an empty value and shadowed inside the
    // subgraph; the canon output keeps the subgraph because its dict differs.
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
    // `digraph {subgraph cluster_x {a}; subgraph cluster_x {b}}` -> one
    // subgraph holding a and b
    let g = parse("digraph {subgraph cluster_x {a} subgraph cluster_x {b}}");
    assert_eq!(g.subgraphs.len(), 1);
    assert_eq!(g.subgraphs[0].name, "cluster_x");
    assert_eq!(names(&g), ["a", "b"]);
    let inner: Vec<_> = g
        .iter_local_nodes(&[0])
        .map(|(_, n)| n.name.as_str())
        .collect();
    assert_eq!(inner, ["a", "b"]);
}

#[test]
fn anonymous_subgraphs_are_kept_as_objects() {
    // `digraph {{a}}` -> an anonymous subgraph object: the unnamed root
    // reserves id 1 and the subgraph draws the next odd id (id.c's shared
    // counter), so its printed name is `%3`
    let g = parse("digraph {{a}}");
    assert_eq!(g.subgraphs.len(), 1);
    assert!(g.subgraphs[0].is_anonymous());
    assert_eq!(g.subgraphs[0].name, "%3");
}

#[test]
fn ports_become_tailport_and_headport_edge_attributes() {
    // `digraph {a -> b:se:c}` -> headport = "se:c" (concatPort), no tailport
    let g = parse("digraph {a -> b:se:c}");
    assert_eq!(g.edge_attr(&[], 0, "headport"), Some("se:c"));
    assert_eq!(g.edge_attr(&[], 0, "tailport"), None);

    // `digraph {a:ne -> b}` -> tailport = "ne"
    let g = parse("digraph {a:ne -> b}");
    assert_eq!(g.edge_attr(&[], 0, "tailport"), Some("ne"));
    assert_eq!(g.edge_attr(&[], 0, "headport"), None);

    // `digraph {a:"p":ne -> b}` -> tailport = "p:ne" (id : compass)
    let g = parse("digraph {a:\"p\":ne -> b}");
    assert_eq!(g.edge_attr(&[], 0, "tailport"), Some("p:ne"));
}

#[test]
fn ports_on_a_node_statement_are_dropped() {
    // `digraph {a:ne}` -> `a;`: endnode applies attributes only
    let g = parse("digraph {a:ne}");
    assert_eq!(names(&g), ["a"]);
    assert!(g.node_attr(0, "port").is_none());
}

#[test]
fn html_values_land_in_their_attribute_with_the_html_bit() {
    // `digraph {a [label=<x>]}` -> label "x", HTML-like (canon prints <x>);
    // `digraph {a [label="<x>"]}` -> label "<x>", quoted (canon prints "<x>")
    let g = parse("digraph {a [label=<x>]}");
    let a = node_id(&g, "a");
    assert_eq!(g.node_attr(a, "label"), Some("x"));
    assert!(g.node(a).attrs.is_html("label"));

    let g = parse("digraph {a [label=\"<x>\"]}");
    assert_eq!(g.node_attr(node_id(&g, "a"), "label"), Some("<x>"));
    assert!(!g.node(node_id(&g, "a")).attrs.is_html("label"));

    // an HTML default prints as HTML too: `digraph {node [label=<>]}`
    let g = parse("digraph {node [label=<>]}");
    let def = g.attr_def(&[], AttrCat::Node, "label").unwrap();
    assert_eq!(def.defval, "");
    assert!(def.html);
}

#[test]
fn plus_concatenates_quoted_atoms_only() {
    // `digraph {"a"+"b" -> c}` -> node ab
    let g = parse("digraph {\"a\"+\"b\" -> c}");
    assert_eq!(names(&g), ["ab", "c"]);

    // `digraph {a [label="x"+"y"]}` -> label=xy
    let g = parse("digraph {a [label=\"x\"+\"y\"]}");
    assert_eq!(g.node_attr(0, "label"), Some("xy"));

    // `digraph {a + b}` -> syntax error near '+'
    let e = err("digraph {a + b}");
    assert_eq!(e.msg, "syntax error in line 1 near '+'");
}

#[test]
fn numbers_keep_their_raw_text_as_the_id() {
    // `digraph {1 -> 2}` -> nodes "1" and "2"
    let g = parse("digraph {1 -> 2}");
    assert_eq!(names(&g), ["1", "2"]);
}

// ---------------------------------------------------------------------------
// strict graphs, edge keys, anonymous identities
// ---------------------------------------------------------------------------

#[test]
fn strict_graphs_merge_and_merge_attributes() {
    // `strict digraph {a->b a->b [color=red]}` -> one edge carrying color
    let g = parse("strict digraph {a->b a->b [color=red]}");
    assert_eq!(g.edges.len(), 1);
    assert_eq!(g.edge_attr(&[], 0, "color"), Some("red"));

    // `strict graph {a--b; b--a [color=red]}` -> one edge, stored a->b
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
    // `digraph {a->b [key=k]}` -> canon prints [key=k]; the edge's identity is
    // k and no edge *attribute* named key exists
    let g = parse("digraph {a->b [key=k]}");
    assert_eq!(g.edges[0].key, "k");
    assert_eq!(g.edge_attr(&[], 0, "key"), None);
    assert!(g.edges[0].is_named());

    // equal keys merge: `1 -> 2 [key="k"]; 1 -> 2 [key="k"]` -> one edge
    let g = parse("digraph {1 -> 2 [key=\"k\"]; 1 -> 2 [key=\"k\"]}");
    assert_eq!(g.edges.len(), 1);

    // different keys stay apart
    let g = parse("graph {a--b [key=\"k1\"] a--b [key=\"k2\"]}");
    assert_eq!(edge_keys(&g), ["k1", "k2"]);
}

#[test]
fn key_is_an_ordinary_attribute_for_nodes_and_graphs() {
    // `digraph {a [key=x]}` -> `a [key=x]` as a real attribute
    let g = parse("digraph {a [key=x]}");
    assert_eq!(g.node_attr(0, "key"), Some("x"));
}

#[test]
fn edge_key_on_the_edge_kind_declares_nothing() {
    // `digraph {edge [key=x]}` -> skipped by bindattrs; nothing declared
    let g = parse("digraph {edge [key=x]}");
    assert!(g.attr_def(&[], AttrCat::Edge, "key").is_none());
}

#[test]
fn anonymous_edges_get_unique_percent_identities() {
    // `digraph {a->b a->b}` -> two edges with distinct anonymous keys drawn
    // from id.c's ONE odd counter (id.c:53-55, shared with anonymous
    // subgraphs and %-spelled names): the unnamed root reserves id 1, then
    // the edges draw 3 and 5
    let g = parse("digraph {a->b a->b}");
    assert_eq!(edge_keys(&g), ["%3", "%5"]);
    assert!(!g.edges[0].is_named());

    // `digraph {{a} c->d}` -> the subgraph takes %3, the edge %5
    let g = parse("digraph {{a} c->d}");
    assert_eq!(g.subgraphs[0].name, "%3");
    assert_eq!(g.edges[0].key, "%5");
}

#[test]
fn a_literal_percent_key_never_collides_with_an_anonymous_edge() {
    // probed: `digraph {a->b[key="%1"] a->b}` -> TWO edges (a fresh anonymous
    // id is reserved for the literal), while `a->b a->b [key="%1"]` also keeps
    // two, and repeating the literal merges
    // (the unnamed root reserves id 1, so the literal draws id 3 and the
    // anonymous edge id 5 — C's shared odd counter in the same order)
    let g = parse("digraph {a->b [key=\"%1\"] a->b}");
    assert_eq!(g.edges.len(), 2);
    assert_eq!(edge_keys(&g), ["%3", "%5"]);

    let g = parse("digraph {a->b a->b [key=\"%1\"]}");
    assert_eq!(g.edges.len(), 2);
    assert_eq!(edge_keys(&g), ["%3", "%5"]);

    let g = parse("digraph {a->b [key=\"%1\"] a->b [key=\"%1\"]}");
    assert_eq!(g.edges.len(), 1, "the same literal maps to the same id");

    // the literal prints unnamed, like C after aginternalmapclearlocalnames
    assert!(!g.edges[0].is_named());
}

#[test]
fn strict_graph_refusals_consume_no_identity() {
    // `strict digraph {a->b a->b [key="%1"]}` -> one edge; the refused
    // statement must not have reserved the id (probed: one edge, no attrs)
    let g = parse("strict digraph {a->b a->b [key=\"%1\"]}");
    assert_eq!(g.edges.len(), 1);
    assert_eq!(g.edge_attr(&[], 0, "color"), None);

    // an anonymous statement in a strict graph adopts the existing edge
    let g = parse("strict digraph {a->b a->b}");
    assert_eq!(g.edges.len(), 1);
    assert_eq!(edge_keys(&g), ["%3"]);
}

#[test]
fn an_edge_in_a_subgraph_installs_up_to_the_root() {
    // `digraph {subgraph x {a->b}}` -> the edge lives in x and in the root
    let g = parse("digraph {subgraph x {a->b}}");
    assert_eq!(g.subgraphs.len(), 1);
    assert_eq!(g.subgraphs[0].edges.len(), 1);
    assert_eq!(g.edges.len(), 1);
    assert_eq!(g.subgraph(&[0]).edges[0].key, g.edges[0].key);
}

#[test]
fn undirected_port_swap_follows_the_stored_orientation() {
    // `strict graph {a--b; b--a:ne [color=red]}` -> the second statement finds
    // the a->b edge, so the port belongs to *headport* after the swap
    // (grammar.y newedge: `if (agtail(e) != aghead(e) && aghead(e) == t) SWAP`)
    let g = parse("strict graph {a--b; b--a:ne [color=red]}");
    assert_eq!(g.edges.len(), 1);
    // probed: canon prints `a:ne -- b` -- the port follows the statement's
    // head position, which is the *stored tail* here, so it is tailport
    assert_eq!(g.edge_attr(&[], 0, "tailport"), Some("ne"));
    assert_eq!(g.edge_attr(&[], 0, "headport"), None);
}

// ---------------------------------------------------------------------------
// lexing hand-offs: where the parse stops, and what the scanner reports
// ---------------------------------------------------------------------------

#[test]
fn parsing_stops_at_the_root_closing_brace() {
    // `digraph{a->b}}` and `digraph{a->b} junk` are fine: endgraph calls
    // aglexeof, and `digraph{a} digraph{b}` yields only the first graph
    assert_eq!(names(&parse("digraph{a->b}}")), ["a", "b"]);
    assert_eq!(names(&parse("digraph{a->b} junk")), ["a", "b"]);
    assert_eq!(names(&parse("digraph{a} digraph{b}")), ["a"]);
}

#[test]
fn empty_input_produces_no_graph_and_no_error() {
    // C: `graph : /* empty */` -> agconcat returns NULL, dot exits 0 silently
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
    // `digraph{"abc}` ->
    //   Error: <stdin>: syntax error in line 1 scanning a quoted string
    //   (missing endquote? longer than 16384?)
    //   String starting:"abc}
    let e = err("digraph{\"abc}");
    assert_eq!(
        e.msg,
        "syntax error in line 1 scanning a quoted string (missing endquote? longer than 16384?)\nString starting:\"abc}"
    );
    assert_eq!(e.line, 1);

    // nothing accumulated -> no "String starting" line
    let e = err("digraph{\"");
    assert_eq!(
        e.msg,
        "syntax error in line 1 scanning a quoted string (missing endquote? longer than 16384?)"
    );

    // `digraph{a<b}` -> HTML variant
    let e = err("digraph{a<b}");
    assert_eq!(
        e.msg,
        "syntax error in line 1 scanning a HTML string (missing '>'? bad nesting? longer than 16384?)\nString starting:<b}"
    );

    // `digraph{/*abc` -> the comment variant (upstream's unbalanced quote)
    let e = err("digraph{/*abc");
    assert_eq!(
        e.msg,
        "syntax error in line 1 scanning a /*...*/ comment (missing '*/? longer than 16384?)"
    );
}

/// (input, expected `ParseError::msg`, expected `ParseError::line`)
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
    // probed: C reports the closing brace, not the string it just read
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

/// Opt-in because a 3331-deep parse costs ~35s: the model installs every node
/// at every level of the path, so deep nesting is quadratic
/// (`cargo test -- --ignored` runs it).
#[test]
#[ignore = "slow (~35s): deep nesting is quadratic in the model's path walk"]
fn bison_stack_exhaustion_is_reproduced() {
    // probed (balanced braces): 3331 nested subgraphs parse, 3332 reports
    // "Error: <file>: memory exhausted in line 1 near 'a'" and exits 1
    let nest = |n: usize| format!("digraph{{{}a{}}}", "{".repeat(n), "}".repeat(n));
    assert!(parse_dot_opt(&nest(3331)).is_ok(), "3331 still parses");
    let e = err(&nest(3332));
    assert_eq!(e.msg, "memory exhausted in line 1 near 'a'");
}

// ---------------------------------------------------------------------------
// warnings
// ---------------------------------------------------------------------------

#[test]
fn chknum_warnings_are_drained_in_order_and_parsing_continues() {
    // `digraph{a 12abc b}` -> warning + nodes a, 12, abc, b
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
    // `digraph{node n=[color=red]}` ->
    //   Warning: attribute macros not implementeddigraph {...   (no newline!)
    let (g, warnings) = parse_with_warnings("digraph{node n=[color=red]}");
    let g = g.unwrap();
    assert_eq!(warnings, ["attribute macros not implemented"]);
    // and the declaration still takes effect
    let def = g.attr_def(&[], AttrCat::Node, "color").unwrap();
    assert_eq!(def.defval, "red");
    assert!(def.print);
}

// ---------------------------------------------------------------------------
// corpus sweep
// ---------------------------------------------------------------------------

#[test]
fn every_corpus_file_parses() {
    let Some(paths) = corpus_files() else {
        println!("skipping corpus sweep: cross-validate/corpus not found");
        return;
    };
    let mut checked = 0;
    for path in paths {
        // P13 everywhere: the CLI projects raw bytes to one Latin-1 char per
        // byte before parsing, and that projection is what parse_dot sees —
        // the same decode every other corpus-reading suite applies (a lossy
        // UTF-8 decode would turn Latin1.gv's 0xE1..0xFE bytes into U+FFFD).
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

// ---------------------------------------------------------------------------
// live oracle cross-checks (skipped without the reference binary)
// ---------------------------------------------------------------------------

/// Locates `cross-validate/ref-root/bin/dot`, or returns None (the test then
/// prints a skip hint, as the plan requires).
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

/// Runs the reference binary on `input` (stdin) and returns (stdout, stderr).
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

/// C's stderr for a fatal parse error is `Error: <stdin>: <msg>\n`; this is
/// what `ParseError::msg` must reproduce once the CLI adds its own prefix.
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
        // warnings C printed must be the ones the port collected, in order
        // (the scanner names the input file "input" unless a `#line` set one)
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
        // the CLI's Latin-1 projection of raw bytes (P13)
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
    // oracle-required pin (RULEBOOK §7.6): never pass by silently skipping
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

/// The model must expose the edges a strict graph refused as `Refused`, which
/// is what keeps the parser from applying their attributes (grammar.y `newedge`).
#[test]
fn refused_edges_report_refused() {
    let mut g = Graph::new(GraphKind::Digraph, "", true);
    let a = g.add_node(&[], "a");
    let b = g.add_node(&[], "b");
    assert_eq!(g.add_edge(&[], a, b, Some("k")), EdgeSlot::New(0));
    assert_eq!(g.add_edge(&[], a, b, Some("k2")), EdgeSlot::Refused);
    assert_eq!(g.edges.len(), 1);
}

/// `ParseError::col` — the 1-based character column of the offending token's
/// first byte, which C does not report (its messages carry the line only) but
/// the port's `Display` prints. Counted in characters on the projected input,
/// exactly like `Lexer::token_column`.
#[test]
fn parse_error_columns_point_at_the_offending_token() {
    let e = err("digraph { a -> }");
    assert_eq!(e.line, 1);
    // `}` is the 16th character on the line
    assert_eq!(e.col, 16);

    // a multi-line input: the column is relative to the error's own line
    // (`  a -> }`: the `}` is its 8th character)
    let e = err("digraph {\n  a\n  a -> }\n}");
    assert_eq!(e.line, 3);
    assert_eq!(e.col, 8);

    // the scanner's own errors carry the position where they were detected —
    // end of input for an unterminated string (column 25 = one past the last
    // character), not the string's opening quote
    let e = err("digraph { a [label=\"open");
    assert_eq!(e.line, 1);
    assert_eq!(e.col, 25);
    assert!(e.msg.contains("scanning a quoted string"), "{}", e.msg);

    // Display renders the column for diagnostics
    let text = e.to_string();
    assert!(text.contains("(line 1, column 25)"), "{text}");
}

/// The `#line` saturation path (T9 F2's preserved best-effort behavior): a
/// directive renumbers the lexer's lines without moving the physical line
/// starts, so the recorded token offset is *not* what the old
/// (line, column) recovery produced and the parser keeps that recovery
/// verbatim -- `near '...'` quotes whatever bytes the renumbered line points
/// at, while the column stays the token's own physical one. When the
/// renumbered line happens to be the physical one the recovery lands on the
/// recorded offset anyway, so a consistent renumbering takes the direct
/// path and stays byte-exact. (Every value here is also covered by the
/// old/new differential run that landed F2; the pin keeps it that way.)
#[test]
fn line_directive_renumbering_keeps_the_best_effort_lexeme() {
    // the literal `@` sentinel keeps quoting `@` when the mapping is sound
    // (the EOF lexeme reads the byte at the recorded token start)
    let e = err("digraph{a@b}");
    assert_eq!(e.line, 1);
    assert_eq!(e.col, 10);
    assert_eq!(e.msg, "syntax error in line 1 near '@'");

    // a renumbering that saturates past the input recovers nothing (the
    // scanner error's own position never goes through the recovery)
    let e = err("#line 6 \"a.gv\"\ndigraph{@}\n");
    assert_eq!(e.line, 6);
    assert_eq!(e.col, 9);
    assert_eq!(e.msg, "syntax error in line 6");

    // renumbered line 3 EXISTS: the recovery reads there -- physical line
    // 6's `]` (column 5, still the token's own physical column) is reported
    // on renumbered line 3, and the recovered span lands inside the
    // directive's own text (`#lin|e|`), so the quote is `near 'e'`
    let e = err("digraph {\n  a\n#line 1 \"r.gv\"\n  b\n  c\n  d ]\n}\n");
    assert_eq!(e.line, 3);
    assert_eq!(e.col, 5);
    assert_eq!(e.msg, "syntax error in line 3 near 'e'");

    // a consistent renumbering (`#line 2` on physical line 1) recovers the
    // real token: the two paths agree here
    let e = err("#line 2 \"s.gv\"\ndigraph{a !}");
    assert_eq!(e.line, 2);
    assert_eq!(e.col, 11);
    assert_eq!(e.msg, "syntax error in line 2 near '!'");

    // past-the-input renumberings saturate to an empty lexeme, exactly as
    // before (C's own message carries no `near` for these either)
    let e = err("#line 3 \"f.gv\"\ndigraph { a -> }\n");
    assert_eq!(e.line, 3);
    assert_eq!(e.col, 16);
    assert_eq!(e.msg, "syntax error in line 3");
    let e = err("digraph {\n#line 400 \"y.gv\"\n a -> }\n");
    assert_eq!(e.line, 400);
    assert_eq!(e.col, 7);
    assert_eq!(e.msg, "syntax error in line 400");
}
