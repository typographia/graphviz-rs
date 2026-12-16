//! Behavioural tests for the canonical writer (`graphviz/src/cgraph/write.rs`),
#![allow(
    clippy::possible_missing_else,
    reason = "compacted layout joins block ends and follow-up statements on one line"
)]
use graphviz::cgraph::parser::parse_dot;
use graphviz::cgraph::write::{Mode, agwrite, agwrite_mode};
use graphviz::gvc::{Engine, layout};
fn canon(input: &str) -> Vec<u8> {
    canon_with(Engine::Dot, input)
}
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
fn assert_canon(input: &str, expected: &str) {
    assert_eq!(canon_str(input), expected, "input: {input:?}");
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
#[test]
fn empty_graph_prints_the_seeded_default_only() {
    assert_canon("digraph {}", "digraph {\n\tnode [label=\"\\N\"];\n}\n");
}
#[test]
fn single_edge_graph() {
    assert_canon(
        "digraph{a->b}",
        "digraph {\n\tnode [label=\"\\N\"];\n\ta -> b;\n}\n",
    );
}
#[test]
fn named_and_strict_roots() {
    assert_canon("digraph G {}", "digraph G {\n\tnode [label=\"\\N\"];\n}\n");
    assert_canon(
        "strict digraph{a->b a->b}",
        "strict digraph {\n\tnode [label=\"\\N\"];\n\ta -> b;\n}\n",
    );
    assert_canon(
        "graph{a--b}",
        "graph {\n\tnode [label=\"\\N\"];\n\ta -- b;\n}\n",
    );
}
#[test]
fn node_statement_does_not_create_a_default_section() {
    assert_canon(
        "digraph{a [color=red]}",
        "digraph {\n\tnode [label=\"\\N\"];\n\ta\t[color=red];\n}\n",
    );
}
#[test]
fn root_attr_statement_prints_defaults_and_evicts_seeded_values() {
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
#[test]
fn quoting_rules_table() {
    let cases: &[(&str, &str)] = &[
        ("digraph{\"node\"}", "\t\"node\";\n"),
        ("digraph{123}", "\t123;\n"),
        ("digraph{-1.5}", "\t-1.5;\n"),
        ("digraph{\"123\"}", "\t123;\n"),
        ("digraph{a_b}", "\ta_b;\n"),
        ("digraph{\"a b\"}", "\t\"a b\";\n"),
        ("digraph{\"a\\\"b\"}", "\t\"a\\\"b\";\n"),
        ("digraph{\"a\\\\N\"}", "\t\"a\\\\N\";\n"),
        ("digraph{\"-\"}", "\t\"-\";\n"),
        ("digraph{\"\"}", "\t\"\";\n"),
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
    for depth in [50usize, 500] {
        let input = format!("digraph{{{}a{}}}", "{".repeat(depth), "}".repeat(depth));
        assert_canon(&input, "digraph {\n\tnode [label=\"\\N\"];\n\ta;\n}\n");
    }
}
#[test]
fn html_like_values_print_angle_quoted() {
    assert_canon(
        "digraph{a[label=<>]}",
        "digraph {\n\tnode [label=\"\\N\"];\n\ta\t[label=<>];\n}\n",
    );
}
#[test]
fn long_strings_fold_at_non_id_boundaries() {
    let words = "word ".repeat(39) + "word";
    let out = canon_str(&format!("digraph{{n[label=\"{words}\"]}}"));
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
    let long = "a".repeat(200);
    let out = canon_str(&format!("digraph{{n[label=\"{long}\"]}}"));
    assert!(out.contains(&format!("\tn\t[label={long}];\n")), "{out}");
}
#[test]
fn linelength_attribute_overrides_the_fold_limit() {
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
#[test]
fn subgraph_defaults_print_inside_the_subgraph() {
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
    assert_canon(
        "digraph{{a} b}",
        "digraph {\n\tnode [label=\"\\N\"];\n\ta;\n\tb;\n}\n",
    );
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
#[test]
fn edge_key_prints_first_and_folds_with_the_attrs() {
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
    assert_canon(
        "digraph{a->b[key=\"\"]}",
        "digraph {\n\tnode [label=\"\\N\"];\n\ta -> b;\n}\n",
    );
}
#[test]
fn ports_move_from_attributes_to_colon_syntax() {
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
    assert_canon(
        "digraph{a->c;a->b;a->a}",
        concat!(
            "digraph {\n",
            "\tnode [label=\"\\N\"];\n",
            "\ta -> c;\n",
            "\ta -> b;\n",
            "\ta -> a;\n",
            "}\n",
        ),
    );
}
#[test]
fn default_section_skip_rules() {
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
#[test]
fn root_edges_between_cluster_members_print_inside_the_cluster() {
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
#[test]
fn corpus_canon_matches_the_reference_goldens_byte_for_byte() {
    corpus_gate(Engine::Dot);
}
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
        let golden_path = golden_root.join(format!("{file_name}.canon"));
        let Ok(golden) = std::fs::read(&golden_path) else {
            failures.push(format!("{entry}: golden {} missing", golden_path.display()));
            continue;
        };
        let bytes = std::fs::read(&src_path).expect("read corpus file");
        let src: String = bytes.iter().map(|&b| b as char).collect();
        let mut g = match parse_dot(&src) {
            Ok(g) => g,
            Err(e) => {
                failures.push(format!("{entry}: parse failed: {e}"));
                continue;
            }
        };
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
    assert_eq!(checked, list.len(), "every corpus file must be checked");
}
#[test]
fn mode_dot_shares_the_canon_source_in_m0() {
    let g = parse_dot("digraph{a->b}").expect("parse");
    let mut a = Vec::new();
    let mut b = Vec::new();
    agwrite_mode(&g, &mut a, Mode::Canon).expect("write");
    agwrite_mode(&g, &mut b, Mode::Dot).expect("write");
    assert_eq!(a, b);
}
