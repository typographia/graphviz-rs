//! Behavioural tests for the canonical writer (`graphviz/src/cgraph/write.rs`),
//! a port of `$GV_C/lib/cgraph/write.c` — the byte-exact `-Tcanon` output.
//!
//! The exact-string expectations below were pinned against the reference
//! binary (`cross-validate/ref-root/bin/dot -Tcanon`), with the probe input
//! quoted in each test. The corpus gate at the bottom is the M0 acceptance
//! check: `parse_dot(corpus) -> layout(Dot) -> agwrite` must reproduce
//! `golden/canon/<name>.canon` byte for byte for every corpus.list file.

use graphviz::cgraph::parser::parse_dot;
use graphviz::cgraph::write::{Mode, agwrite, agwrite_mode};
use graphviz::gvc::{Engine, layout};

// ---------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------

/// Parses `input` (Latin-1 projected, i.e. one char per input byte), runs the
/// dot engine, and returns the canonical bytes the writer emits. `-Tcanon` is
/// not a pure parse→write: dot's layout mutates the model (the ranking phase's
/// cluster structure work) before the writer reads it (dot.c:63-72,
/// rank.c:186-368; RULEBOOK section 2), so the helper reproduces the full
/// `dot -Tcanon` pipeline. Gate-discipline rewire (RULEBOOK section 7,
/// item 5): until T2 the write side carried the `Prefix::DotRank` prefix
/// instead.
fn canon(input: &str) -> Vec<u8> {
    canon_with(Engine::Dot, input)
}

/// The engine-parameterized twin (design 2026-10-03-m2-all-engines-design.md
/// §5 item 7): `-K<E> -Tcanon` is the same parse → layout → write pipeline
/// under another engine.  W1 ships the seam with only dot wired — an engine
/// wave's corpus gate calls this with its own [`Engine`] once its goldens
/// exist.  Dot's bytes are untouched (the no-narrowing rule: the two
/// spellings below are the same call today).
fn canon_with(engine: Engine, input: &str) -> Vec<u8> {
    let mut g = parse_dot(input).expect("input should parse");
    layout(&mut g, engine).expect("layout should succeed");
    let mut out = Vec::new();
    agwrite(&g, &mut out).expect("write should succeed");
    out
}

fn canon_str(input: &str) -> String {
    String::from_utf8(canon(input)).expect("canon output is valid UTF-8 for ASCII inputs")
}

/// Asserts the exact canonical output of `input`.
fn assert_canon(input: &str, expected: &str) {
    assert_eq!(canon_str(input), expected, "input: {input:?}");
}

/// Resolves a path under `cross-validate/`, which lives in the repository
/// root. In a `.superpowers/wt/<task>` worktree the checkout root is three
/// levels up from the crate; the worktree's own `cross-validate` may carry
/// symlinks to the main checkout's reference assets.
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

/// Every line of `corpus.list`, relative to `cross-validate/`.
fn corpus_list() -> Option<Vec<String>> {
    let list = under_cross_validate(&["corpus.list"])?;
    let text = std::fs::read_to_string(list).ok()?;
    Some(
        text.lines()
            .filter(|l| !l.trim().is_empty())
            .map(str::to_string)
            .collect(),
    )
}

// ---------------------------------------------------------------------------
// the exact form of the simplest graphs (golden excerpts)
// ---------------------------------------------------------------------------

#[test]
fn empty_graph_prints_the_seeded_default_only() {
    // probe: `digraph {}` — the gvContext-seeded node default prints because
    // its value is non-empty, even though `print` is unset; the anonymous
    // root prints no name (write.c write_hdr).
    assert_canon("digraph {}", "digraph {\n\tnode [label=\"\\N\"];\n}\n");
}

#[test]
fn single_edge_graph() {
    // probe: `digraph{a->b}` — the head node is swallowed into the edge line
    assert_canon(
        "digraph{a->b}",
        "digraph {\n\tnode [label=\"\\N\"];\n\ta -> b;\n}\n",
    );
}

#[test]
fn named_and_strict_roots() {
    // probe: `digraph G {}` / `strict digraph {a->b a->b}`
    assert_canon("digraph G {}", "digraph G {\n\tnode [label=\"\\N\"];\n}\n");
    assert_canon(
        "strict digraph{a->b a->b}",
        "strict digraph {\n\tnode [label=\"\\N\"];\n\ta -> b;\n}\n",
    );
    // undirected edges print with ` -- `
    assert_canon(
        "graph{a--b}",
        "graph {\n\tnode [label=\"\\N\"];\n\ta -- b;\n}\n",
    );
}

// ---------------------------------------------------------------------------
// print flags (attrstmt at the root vs bindattrs declarations)
// ---------------------------------------------------------------------------

#[test]
fn node_statement_does_not_create_a_default_section() {
    // probe: `digraph{a [color=red]}` — bindattrs declares `color` with an
    // empty default and no print flag, so the node section stays empty
    assert_canon(
        "digraph{a [color=red]}",
        "digraph {\n\tnode [label=\"\\N\"];\n\ta\t[color=red];\n}\n",
    );
}

#[test]
fn root_attr_statement_prints_defaults_and_evicts_seeded_values() {
    // probe: `digraph{a node [color=red]}` — the attrstmt prints the default
    // section, and a node created under it shows its (seeded, then changed)
    // own value as non-default
    assert_canon(
        "digraph{a node [color=red]}",
        concat!(
            "digraph {\n",
            "\tnode [color=red,\n",
            "\t\tlabel=\"\\N\"\n",
            "\t];\n",
            "\ta\t[color=\"\"];\n",
            "}\n",
        ),
    );
}

// ---------------------------------------------------------------------------
// string canonicalization (write.c _agstrcanon)
// ---------------------------------------------------------------------------

#[test]
fn quoting_rules_table() {
    // each case: input statement -> the node line of the canon output
    // (probed with `dot -Tcanon`)
    let cases: &[(&str, &str)] = &[
        ("digraph{\"node\"}", "\t\"node\";\n"),     // token protection
        ("digraph{123}", "\t123;\n"),               // numeric prefix stays bare
        ("digraph{-1.5}", "\t-1.5;\n"),             // negative number
        ("digraph{\"123\"}", "\t123;\n"),           // quoted input, bare output
        ("digraph{a_b}", "\ta_b;\n"),               // identifier chars
        ("digraph{\"a b\"}", "\t\"a b\";\n"),       // space forces quotes
        ("digraph{\"a\\\"b\"}", "\t\"a\\\"b\";\n"), // quote escaped
        ("digraph{\"a\\\\N\"}", "\t\"a\\\\N\";\n"), // escape start forces quotes
        ("digraph{\"-\"}", "\t\"-\";\n"),           // lone minus is quoted
        ("digraph{\"\"}", "\t\"\";\n"),             // empty name prints as ""
        // a dot outside a numeric prefix is an ordinary punctuation char and
        // forces quotes (write.c:161: only alnum/_/non-ASCII are exempt)
        ("digraph{\"a.b\"}", "\t\"a.b\";\n"),
    ];
    for (input, line) in cases {
        let out = canon_str(input);
        let expected = format!("digraph {{\n\tnode [label=\"\\N\"];\n{line}}}\n");
        assert_eq!(out, expected, "input: {input:?}");
    }
}

#[test]
fn graph_names_are_canonicalized_too() {
    // probe: `digraph "" {}` / `digraph "my graph" { a }` /
    // `digraph{subgraph "s 1" {a}}`
    assert_canon(
        "digraph \"\" {}",
        "digraph \"\" {\n\tnode [label=\"\\N\"];\n}\n",
    );
    assert_canon(
        "digraph \"my graph\" { a }",
        "digraph \"my graph\" {\n\tnode [label=\"\\N\"];\n\ta;\n}\n",
    );
    assert_canon(
        "digraph{subgraph \"s 1\" {a}}",
        concat!(
            "digraph {\n",
            "\tnode [label=\"\\N\"];\n",
            "\tsubgraph \"s 1\" {\n",
            "\t\ta;\n",
            "\t}\n",
            "}\n",
        ),
    );
}

#[test]
fn deep_anonymous_nesting_splices_flat() {
    // irrelevant anonymous subgraphs splice recursively (the parser itself is
    // bounded at 3331 open bodies; the writer must survive the same depth)
    for depth in [50usize, 500] {
        let input = format!("digraph{{{}a{}}}", "{".repeat(depth), "}".repeat(depth));
        assert_canon(&input, "digraph {\n\tnode [label=\"\\N\"];\n\ta;\n}\n");
    }
}

#[test]
fn html_like_values_print_angle_quoted() {
    // probe: `digraph{a[label=<>]}` / custom-html-label.gv
    assert_canon(
        "digraph{a[label=<>]}",
        "digraph {\n\tnode [label=\"\\N\"];\n\ta\t[label=<>];\n}\n",
    );
}

#[test]
fn long_strings_fold_at_non_id_boundaries() {
    // probe: a 199-char label of "word " groups folds after 130 chars
    let words = "word ".repeat(39) + "word";
    let out = canon_str(&format!("digraph{{n[label=\"{words}\"]}}"));
    // the exact fold position: 130 chars, then `\<newline>`
    let first = &words[..130];
    let rest = &words[130..];
    let expected_label = format!("\"{first}\\\n{rest}\"");
    assert!(
        out.contains(&format!("\tn\t[label={expected_label}];\n")),
        "no fold in:\n{out}"
    );
}

#[test]
fn strings_without_boundaries_never_fold() {
    // probe: 200 `a`s stay on one line (no non-id char to fold after)
    let long = "a".repeat(200);
    let out = canon_str(&format!("digraph{{n[label=\"{long}\"]}}"));
    assert!(out.contains(&format!("\tn\t[label={long}];\n")), "{out}");
}

#[test]
fn linelength_attribute_overrides_the_fold_limit() {
    // probe: `graph[linelength=60]` folds a 145-char label at 60-char
    // boundaries (60/60/25)
    let words = "word ".repeat(29) + "wor";
    let out = canon_str(&format!(
        "digraph{{graph[linelength=60] n[label=\"{words}\"]}}"
    ));
    let expected_label = format!(
        "\"{}\\\n{}\\\n{}\"",
        &words[..60],
        &words[60..120],
        &words[120..]
    );
    assert!(
        out.contains(&format!("\tn\t[label={expected_label}];\n")),
        "unexpected folding:\n{out}"
    );
}

// ---------------------------------------------------------------------------
// attribute sections and merging
// ---------------------------------------------------------------------------

#[test]
fn subgraph_defaults_print_inside_the_subgraph() {
    // probe: `digraph{node[color=red] subgraph C{node[color=blue] a}}`
    assert_canon(
        "digraph{node[color=red] subgraph C{node[color=blue] a}}",
        concat!(
            "digraph {\n",
            "\tnode [color=red,\n",
            "\t\tlabel=\"\\N\"\n",
            "\t];\n",
            "\tsubgraph C {\n",
            "\t\tnode [color=blue];\n",
            "\t\ta;\n",
            "\t}\n",
            "}\n",
        ),
    );
}

#[test]
fn anonymous_but_relevant_subgraphs_print_a_bare_block() {
    // probe: `digraph{{rank=same a b}}` — the own `rank` value differs from
    // the parent's, so the anonymous subgraph is relevant; it has no name,
    // so write_hdr prints no "subgraph" keyword
    assert_canon(
        "digraph{{rank=same a b}}",
        concat!(
            "digraph {\n",
            "\tnode [label=\"\\N\"];\n",
            "\t{\n",
            "\t\tgraph [rank=same];\n",
            "\t\ta;\n",
            "\t\tb;\n",
            "\t}\n",
            "}\n",
        ),
    );
}

#[test]
fn anonymous_irrelevant_subgraphs_are_spliced_into_the_parent() {
    // probe: `digraph{{a} b}` — no own values, no local defaults
    assert_canon(
        "digraph{{a} b}",
        "digraph {\n\tnode [label=\"\\N\"];\n\ta;\n\tb;\n}\n",
    );
    // probe: `digraph{ {graph[rankdir=LR] a} }` — a local graph attribute
    // makes the subgraph relevant again
    assert_canon(
        "digraph{ {graph[rankdir=LR] a} }",
        concat!(
            "digraph {\n",
            "\tnode [label=\"\\N\"];\n",
            "\t{\n",
            "\t\tgraph [rankdir=LR];\n",
            "\t\ta;\n",
            "\t}\n",
            "}\n",
        ),
    );
}

// ---------------------------------------------------------------------------
// edge lines: keys, ports, order
// ---------------------------------------------------------------------------

#[test]
fn edge_key_prints_first_and_folds_with_the_attrs() {
    // probe: `digraph{a->b[key=x]}` and `digraph{a->b[key=x;label=y]}`
    assert_canon(
        "digraph{a->b[key=x]}",
        "digraph {\n\tnode [label=\"\\N\"];\n\ta -> b\t[key=x];\n}\n",
    );
    assert_canon(
        "digraph{a->b[key=x;label=y]}",
        concat!(
            "digraph {\n",
            "\tnode [label=\"\\N\"];\n",
            "\ta -> b\t[key=x,\n",
            "\t\tlabel=y];\n",
            "}\n",
        ),
    );
    // an empty key is not a name (write.c EMPTY(p))
    assert_canon(
        "digraph{a->b[key=\"\"]}",
        "digraph {\n\tnode [label=\"\\N\"];\n\ta -> b;\n}\n",
    );
}

#[test]
fn ports_move_from_attributes_to_colon_syntax() {
    // probe: `digraph{a:ne->b}` / `digraph{a->b[tailport=ne]}` /
    // `digraph{a->b:por:t1}`
    assert_canon(
        "digraph{a:ne->b}",
        "digraph {\n\tnode [label=\"\\N\"];\n\ta:ne -> b;\n}\n",
    );
    assert_canon(
        "digraph{a->b[tailport=ne]}",
        "digraph {\n\tnode [label=\"\\N\"];\n\ta:ne -> b;\n}\n",
    );
    assert_canon(
        "digraph{a->b:por:t1}",
        "digraph {\n\tnode [label=\"\\N\"];\n\ta -> b:por:t1;\n}\n",
    );
    // an edge-default tailport prints as a default *and* as port syntax
    assert_canon(
        "digraph{edge[tailport=x] a->b}",
        concat!(
            "digraph {\n",
            "\tnode [label=\"\\N\"];\n",
            "\tedge [tailport=x];\n",
            "\ta:x -> b;\n",
            "}\n",
        ),
    );
}

#[test]
fn out_edges_are_sorted_by_head_creation_order() {
    // probe: `digraph{a->c;a->b;a->a}` prints `a -> a; a -> c; a -> b;`
    // (the head AGSEQ order: a=0, c=1, b=2)
    assert_canon(
        "digraph{a->c;a->b;a->a}",
        concat!(
            "digraph {\n",
            "\tnode [label=\"\\N\"];\n",
            "\ta -> a;\n",
            "\ta -> c;\n",
            "\ta -> b;\n",
            "}\n",
        ),
    );
}

#[test]
fn default_section_skip_rules() {
    // probe: `digraph{ node [color=""] }` — a root declaration prints even
    // with an empty value (the print flag is set)
    assert_canon(
        "digraph{ node [color=\"\"] }",
        concat!(
            "digraph {\n",
            "\tnode [color=\"\",\n",
            "\t\tlabel=\"\\N\"\n",
            "\t];\n",
            "}\n",
        ),
    );
    // probe: a subgraph's empty unprinted shadow of a root entry that is
    // empty *and* printed is skipped (write.c:273-279)
    assert_canon(
        "digraph{ edge [tailport=\"\"] subgraph s { edge [tailport=\"\"] a->b } }",
        concat!(
            "digraph {\n",
            "\tnode [label=\"\\N\"];\n",
            "\tedge [tailport=\"\"];\n",
            "\tsubgraph s {\n",
            "\t\ta -> b;\n",
            "\t}\n",
            "}\n",
        ),
    );
    // probe: a subgraph's empty unprinted shadow of a root entry that is
    // empty and *unprinted* is printed (the parent check does not skip it)
    assert_canon(
        "digraph{ subgraph s { node [color=\"\"] a } }",
        concat!(
            "digraph {\n",
            "\tnode [label=\"\\N\"];\n",
            "\tsubgraph s {\n",
            "\t\tnode [color=\"\"];\n",
            "\t\ta;\n",
            "\t}\n",
            "}\n",
        ),
    );
}

#[test]
fn node_written_before_its_edge_when_it_has_own_attributes() {
    // probe: `digraph{a->b b[color=red]}` — b qualifies for a standalone
    // write (non-default attrs) and is written inline before the edge
    assert_canon(
        "digraph{a->b b[color=red]}",
        concat!(
            "digraph {\n",
            "\tnode [label=\"\\N\"];\n",
            "\tb\t[color=red];\n",
            "\ta -> b;\n",
            "}\n",
        ),
    );
}

#[test]
fn node_rewritten_in_a_sibling_subgraph_prints_bare() {
    // probe: `digraph{subgraph A { x [color=red] } subgraph B { x } }` —
    // the second write finds AGATTRWF set and prints the name only
    assert_canon(
        "digraph{subgraph A { x [color=red] } subgraph B { x } }",
        concat!(
            "digraph {\n",
            "\tnode [label=\"\\N\"];\n",
            "\tsubgraph A {\n",
            "\t\tx\t[color=red];\n",
            "\t}\n",
            "\tsubgraph B {\n",
            "\t\tx;\n",
            "\t}\n",
            "}\n",
        ),
    );
}

// ---------------------------------------------------------------------------
// the ranking-phase structure mutations the reference -Tcanon applies
// ---------------------------------------------------------------------------

#[test]
fn root_edges_between_cluster_members_print_inside_the_cluster() {
    // probe: `digraph{subgraph cluster_outer {a b subgraph cluster_inner {b c}} a->c b->d}`
    // — dot's node_induce installs a->c into cluster_outer (head c is a
    // member), so it prints there and is suppressed at the root; b->d has a
    // root-only head and stays at the root.
    assert_canon(
        "digraph{subgraph cluster_outer {a b subgraph cluster_inner {b c}} a->c b->d}",
        concat!(
            "digraph {\n",
            "\tnode [label=\"\\N\"];\n",
            "\tsubgraph cluster_outer {\n",
            "\t\tsubgraph cluster_inner {\n",
            "\t\t\tb;\n",
            "\t\t\tc;\n",
            "\t\t}\n",
            "\t\ta -> c;\n",
            "\t}\n",
            "\tb -> d;\n",
            "}\n",
        ),
    );
}

#[test]
fn cluster_edges_only_induce_when_the_head_is_a_member() {
    // probe: `digraph{subgraph cluster_outer {x subgraph cluster_inner {x} y} x->y}`
    assert_canon(
        "digraph{subgraph cluster_outer {x subgraph cluster_inner {x} y} x->y}",
        concat!(
            "digraph {\n",
            "\tnode [label=\"\\N\"];\n",
            "\tsubgraph cluster_outer {\n",
            "\t\tsubgraph cluster_inner {\n",
            "\t\t\tx;\n",
            "\t\t}\n",
            "\t\tx -> y;\n",
            "\t}\n",
            "}\n",
        ),
    );
}

#[test]
fn a_node_in_two_sibling_clusters_is_evicted_from_the_later_one() {
    // probe: `digraph{subgraph cluster_x {a b} subgraph cluster_y {a c}}` —
    // node_induce's "at most one cluster per level" evicts `a` from
    // cluster_y, which also keeps a->c out of it
    assert_canon(
        "digraph{subgraph cluster_x {a b} subgraph cluster_y {a c}}",
        concat!(
            "digraph {\n",
            "\tnode [label=\"\\N\"];\n",
            "\tsubgraph cluster_x {\n",
            "\t\ta;\n",
            "\t\tb;\n",
            "\t}\n",
            "\tsubgraph cluster_y {\n",
            "\t\tc;\n",
            "\t}\n",
            "}\n",
        ),
    );
    assert_canon(
        "digraph{subgraph cluster_x {a b} subgraph cluster_y {a c} a->c}",
        concat!(
            "digraph {\n",
            "\tnode [label=\"\\N\"];\n",
            "\tsubgraph cluster_x {\n",
            "\t\ta;\n",
            "\t\tb;\n",
            "\t}\n",
            "\tsubgraph cluster_y {\n",
            "\t\tc;\n",
            "\t}\n",
            "\ta -> c;\n",
            "}\n",
        ),
    );
}

#[test]
fn evicting_a_node_deletes_its_incident_edge_images() {
    // probe: `digraph{subgraph cluster_x {a b} subgraph cluster_y {c->b}}` —
    // `b` is evicted from cluster_y (a member of the earlier cluster_x), and
    // agdelnodeimage removes c->b from cluster_y with it, so the edge only
    // prints at the root
    assert_canon(
        "digraph{subgraph cluster_x {a b} subgraph cluster_y {c->b}}",
        concat!(
            "digraph {\n",
            "\tnode [label=\"\\N\"];\n",
            "\tsubgraph cluster_x {\n",
            "\t\ta;\n",
            "\t\tb;\n",
            "\t}\n",
            "\tsubgraph cluster_y {\n",
            "\t\tc;\n",
            "\t}\n",
            "\tc -> b;\n",
            "}\n",
        ),
    );
}

#[test]
fn html_default_versus_plain_same_text_still_prints() {
    // fix-round 1 repro (oracle-pinned): C compares interned refstr pointers
    // (write.c:494), which differ whenever (content, html-bit) differs in
    // either direction — a plain `label="<i>b</i>"` under an html default
    // `label=<<i>b</i>>` is non-default and prints quoted.
    assert_canon(
        "digraph{ node[label=<<i>b</i>>] a[label=\"<i>b</i>\"] }",
        concat!(
            "digraph {\n",
            "\tnode [label=<<i>b</i>>];\n",
            "\ta\t[label=\"<i>b</i>\"];\n",
            "}\n",
        ),
    );
}

#[test]
fn graph_attr_in_a_subgraph_pins_its_children_dicts() {
    // fix-round 1 repro (oracle-pinned): setattr's tail agxset_ (attr.c:507-
    // 521) inserts the new default into the declaring subgraph's local dict,
    // so the value assignment becomes an update-local whose
    // unviewsubgraphsattr pins cluster_b with its own value — printed here as
    // `graph [rank=""]`.
    assert_canon(
        "digraph{ subgraph { subgraph cluster_b {a} rank=same; } }",
        concat!(
            "digraph {\n",
            "\tnode [label=\"\\N\"];\n",
            "\t{\n",
            "\t\tgraph [rank=same];\n",
            "\t\tsubgraph cluster_b {\n",
            "\t\t\tgraph [rank=\"\"];\n",
            "\t\t\ta;\n",
            "\t\t}\n",
            "\t}\n",
            "}\n",
        ),
    );
}

#[test]
fn edge_seeded_from_an_html_default_prints_angle_quoted() {
    // fix-round 1 repro (oracle-pinned): agmakeattrs/addattr seed an object's
    // own value with agstrdup_html when the default is html (attr.c:215-220),
    // so `a -> c` owns the html-interned label and prints `<...>` at a graph
    // whose shadowing default differs.
    assert_canon(
        "digraph{ edge [label=<<i>x</i>>]; subgraph cluster_b { a->c; edge [label=\"\"] } }",
        concat!(
            "digraph {\n",
            "\tnode [label=\"\\N\"];\n",
            "\tedge [label=<<i>x</i>>];\n",
            "\tsubgraph cluster_b {\n",
            "\t\tedge [label=\"\"];\n",
            "\t\ta -> c\t[label=<<i>x</i>>];\n",
            "\t}\n",
            "}\n",
        ),
    );
}

#[test]
fn cluster_graph_attribute_makes_a_subgraph_a_cluster() {
    // fix-round 1 (oracle-pinned): is_a_cluster also consults the `cluster`
    // graph attribute via mapBool (utils.c:325-340) — `true`/`1` make s a
    // cluster (the root edge is induced into it), while `-1`, `0` and
    // `" 1"` do not (atoi applies only when the first char is a digit).
    let truthy: &[(&str, &str)] = &[
        (
            "digraph{subgraph s {cluster=true a b} a->b}",
            "cluster=true",
        ),
        ("digraph{subgraph s {cluster=1 a b} a->b}", "cluster=1"),
    ];
    for (input, attr) in truthy {
        assert_canon(
            input,
            &format!(
                concat!(
                    "digraph {{\n",
                    "\tnode [label=\"\\N\"];\n",
                    "\tsubgraph s {{\n",
                    "\t\tgraph [{}];\n",
                    "\t\ta -> b;\n",
                    "\t}}\n",
                    "}}\n"
                ),
                attr
            ),
        );
    }
    let falsy: &[(&str, &str)] = &[
        ("digraph{subgraph s {cluster=-1 a b} a->b}", "cluster=-1"),
        ("digraph{subgraph s {cluster=0 a b} a->b}", "cluster=0"),
        (
            "digraph{subgraph s {cluster=\" 1\" a b} a->b}",
            "cluster=\" 1\"",
        ),
    ];
    for (input, attr) in falsy {
        assert_canon(
            input,
            &format!(
                concat!(
                    "digraph {{\n",
                    "\tnode [label=\"\\N\"];\n",
                    "\tsubgraph s {{\n",
                    "\t\tgraph [{}];\n",
                    "\t\ta;\n",
                    "\t\tb;\n",
                    "\t}}\n",
                    "\ta -> b;\n",
                    "}}\n"
                ),
                attr
            ),
        );
    }
}

#[test]
fn rankset_members_are_evicted_from_later_clusters() {
    // probe: `digraph{{rank=same a b} subgraph cluster_c {a d}}` — the rank
    // set marks `a` before cluster_c collapses, and node_induce evicts it
    assert_canon(
        "digraph{{rank=same a b} subgraph cluster_c {a d}}",
        concat!(
            "digraph {\n",
            "\tnode [label=\"\\N\"];\n",
            "\t{\n",
            "\t\tgraph [rank=same];\n",
            "\t\ta;\n",
            "\t\tb;\n",
            "\t}\n",
            "\tsubgraph cluster_c {\n",
            "\t\td;\n",
            "\t}\n",
            "}\n",
        ),
    );
    // the reverse order evicts through mark_clusters (cluster.c:317-321)
    assert_canon(
        "digraph{subgraph cluster_c {a d} {rank=same a b}}",
        concat!(
            "digraph {\n",
            "\tnode [label=\"\\N\"];\n",
            "\tsubgraph cluster_c {\n",
            "\t\td;\n",
            "\t}\n",
            "\t{\n",
            "\t\tgraph [rank=same];\n",
            "\t\ta;\n",
            "\t\tb;\n",
            "\t}\n",
            "}\n",
        ),
    );
}

// ---------------------------------------------------------------------------
// the corpus gate (M0 acceptance)
// ---------------------------------------------------------------------------

/// The corpus files the REFERENCE cannot produce a `-Tcanon` golden for
/// (the gen contract keeps rc-0 runs only).  Evidence: probed 2026-10-05 —
/// `dot -Tcanon custom-twopi-single-node-root.gv` exits SIGSEGV (rc 139)
/// after the root-not-found warning pair (twopiinit.c:151's
/// `agnameof(NULL)`, W4 ruling 4), and `dot -Tcanon
/// custom-twopi-weight0.gv` exits rc 1 (circle.c:331's weight-0 disconnect,
/// the canon bytes still printed — pinned byte-exact in twopi_c.rs).
#[allow(dead_code)]
const REFERENCE_CANON_FAILURES: &[&str] = &[
    "custom-twopi-single-node-root.gv",
    "custom-twopi-weight0.gv",
];

#[test]
fn corpus_canon_matches_the_reference_goldens_byte_for_byte() {
    corpus_gate(Engine::Dot);
}

/// The engine-parameterized corpus gate (design §5 item 7): `golden/canon/`
/// for dot (this test, byte-identical since M0), `golden/<E>-canon/` for an
/// M2 engine wave (absent until that wave generates them).  Kept as one
/// function so a wave cannot fork the gate logic.
fn corpus_gate(engine: Engine) {
    let spelling = engine.name();
    let golden_dir = if engine == Engine::Dot {
        "canon".to_string()
    } else {
        format!("{spelling}-canon")
    };
    let Some(list) = corpus_list() else {
        println!("skipping corpus gate: cross-validate/corpus.list not found");
        return;
    };
    let corpus_root = under_cross_validate(&["corpus"]).expect("corpus.list implies corpus/");
    let cross_root = corpus_root.parent().expect("cross-validate/").to_path_buf();
    let Some(golden_root) = under_cross_validate(&["golden", &golden_dir]) else {
        println!(
            "skipping corpus gate: cross-validate/golden/{golden_dir} not found (regenerate with cross-validate/generate_corpus.sh)"
        );
        return;
    };

    let mut checked = 0usize;
    let mut failures: Vec<String> = Vec::new();
    for entry in &list {
        let src_path = cross_root.join(entry);
        let file_name = src_path.file_name().expect("corpus file").to_string_lossy();
        // W4: files whose REFERENCE run produces no canon golden — the gen
        // contract keeps only rc-0 runs, and the reference segfaults (rc
        // 139, the twopiinit.c:151 crash, oracle-pinned in twopi_c.rs's
        // single_node_root_crash_pin) or errors (rc 1, the weight-0
        // disconnect, oracle-pinned in twopi_c.rs's
        // weight0_disconnect_canon) on these.  Their oracle lives in the
        // pins, not in golden/canon/.
        if engine == Engine::Dot && REFERENCE_CANON_FAILURES.contains(&&*file_name) {
            continue;
        }
        let golden_path = golden_root.join(format!("{file_name}.canon"));
        let Ok(golden) = std::fs::read(&golden_path) else {
            failures.push(format!("{entry}: golden {} missing", golden_path.display()));
            continue;
        };
        let bytes = std::fs::read(&src_path).expect("read corpus file");
        // the CLI's Latin-1 projection of raw bytes (P13)
        let src: String = bytes.iter().map(|&b| b as char).collect();
        let mut g = match parse_dot(&src) {
            Ok(g) => g,
            Err(e) => {
                failures.push(format!("{entry}: parse failed: {e}"));
                continue;
            }
        };
        // the goldens are `dot -Tcanon` output: the layout's model mutation is
        // part of the pipeline being compared (see `canon` above)
        if let Err(e) = layout(&mut g, engine) {
            failures.push(format!("{entry}: layout failed: {e:?}"));
            continue;
        }
        let mut out = Vec::new();
        if let Err(e) = agwrite(&g, &mut out) {
            failures.push(format!("{entry}: write failed: {e}"));
            continue;
        }
        if out == golden {
            checked += 1;
        } else {
            failures.push(format!(
                "{entry}: {} bytes, golden {} bytes (first diff at byte {})",
                out.len(),
                golden.len(),
                out.iter()
                    .zip(golden.iter())
                    .position(|(a, b)| a != b)
                    .map(|i| i + 1)
                    .unwrap_or(out.len().min(golden.len()) + 1),
            ));
        }
    }
    println!("corpus gate: {checked}/{} byte-exact", list.len());
    assert!(
        failures.is_empty(),
        "corpus gate failures ({}):\n{}",
        failures.len(),
        failures.join("\n")
    );
    // the two twopi seeds the reference cannot produce a canon golden for
    // (REFERENCE_CANON_FAILURES above) ride their oracle pins instead
    assert_eq!(
        checked,
        list.len() - REFERENCE_CANON_FAILURES.len(),
        "every corpus file but the reference's own failures must be checked"
    );
}

#[test]
fn mode_dot_shares_the_canon_source_in_m0() {
    // -Tdot differs from -Tcanon only by layout-injected attribute values
    // (bb/pos/width, added by the render core in M1); the writer mode is a
    // no-op for now.
    let g = parse_dot("digraph{a->b}").expect("parse");
    let mut a = Vec::new();
    let mut b = Vec::new();
    agwrite_mode(&g, &mut a, Mode::Canon).expect("write");
    agwrite_mode(&g, &mut b, Mode::Dot).expect("write");
    assert_eq!(a, b);
}
