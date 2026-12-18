use std::path::Path;

#[test]
fn generation_is_deterministic_and_matches_committed_artifact() {
    let grammar = parser_gen::default_grammar_path();
    let first = parser_gen::generate_file(&grammar).expect("generate");
    let second = parser_gen::generate_file(&grammar).expect("generate again");
    assert_eq!(first, second, "generation must be byte-deterministic");
    let committed = std::fs::read_to_string(parser_gen::default_out_path()).expect("committed");
    assert_eq!(
        first, committed,
        "committed graphviz/src/dot_syntax_gen.rs is stale"
    );
}

#[test]
fn check_mode_accepts_committed_output() {
    parser_gen::check(
        &parser_gen::default_grammar_path(),
        &parser_gen::default_out_path(),
    )
    .expect("check");
}

#[test]
fn check_mode_rejects_stale_output() {
    let tmp = std::env::temp_dir().join(format!("parser-gen-check-{}", std::process::id()));
    std::fs::write(&tmp, "// stale\n").expect("write tmp");
    let err = parser_gen::check(&parser_gen::default_grammar_path(), &tmp).unwrap_err();
    assert!(err.contains("stale"), "unexpected error: {err}");
    std::fs::remove_file(&tmp).ok();
}

#[test]
fn rejects_unknown_references_regex_and_bad_literals() {
    let unknown = parser_gen::generate("Document <- Missing").unwrap_err();
    assert!(unknown.contains("unknown rule or terminal"), "{unknown}");
    let regex = parser_gen::generate("Document <- [a-z]").unwrap_err();
    assert!(regex.contains("regex terminal"), "{regex}");
    let literal = parser_gen::generate("Document <- '???'").unwrap_err();
    assert!(literal.contains("no DOT token mapping"), "{literal}");
    let root = parser_gen::generate("Other <- 'graph'").unwrap_err();
    assert!(root.contains("Document"), "{root}");
}

#[test]
fn generated_grammar_has_dot_keywords_and_literals() {
    let text = parser_gen::generate_file(&parser_gen::default_grammar_path()).unwrap();
    for kw in ["strict", "graph", "digraph", "subgraph", "node", "edge"] {
        assert!(text.contains(&format!("\"{kw}\",")), "missing keyword {kw}");
    }
    assert!(text.contains("RuleSpec { name: \"Document\""));
    assert!(text.contains("DOCUMENT_RULE"));
    assert!(text.contains("Sequence(") && text.contains("Choice("));
    assert!(Path::new(&parser_gen::default_out_path()).exists());
}
