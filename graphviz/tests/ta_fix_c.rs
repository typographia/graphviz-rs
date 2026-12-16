//! The TA fix-wave oracle pins (docs/specs/2026-10-02-ta-weed-a.md): the
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
fn under_cross_validate(rel: &[&str]) -> Option<PathBuf> {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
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
fn oracle() -> PathBuf {
    under_cross_validate(&["ref-root", "bin", "dot"]).expect(
        "the reference dot is required for the TA fix-wave pins \
         (cross-validate/ref-root/bin/dot absent)",
    )
}
struct Run {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    code: Option<i32>,
    signaled: bool,
}
fn run(bin: &Path, args: &[&str], src: &str) -> Run {
    let mut child = Command::new(bin)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn dot");
    child
        .stdin
        .as_mut()
        .expect("stdin piped")
        .write_all(src.as_bytes())
        .expect("write stdin");
    let out = child.wait_with_output().expect("wait dot");
    Run {
        stdout: out.stdout,
        stderr: out.stderr,
        code: out.status.code(),
        signaled: out.status.code().is_none(),
    }
}
fn pin_fmt(format: &str, src: &str) {
    let label = format!("{format} {src:?}");
    let expected = run(&oracle(), &[format], src);
    let got = run(env!("CARGO_BIN_EXE_dot").as_ref(), &[format], src);
    assert_eq!(
        got.code,
        expected.code,
        "exit code diverges from the oracle for {label} \
         (stderr: {} vs {})",
        String::from_utf8_lossy(&got.stderr),
        String::from_utf8_lossy(&expected.stderr),
    );
    assert_eq!(
        String::from_utf8_lossy(&got.stdout),
        String::from_utf8_lossy(&expected.stdout),
        "stdout bytes diverge from the oracle for {label}"
    );
    assert_eq!(
        String::from_utf8_lossy(&got.stderr),
        String::from_utf8_lossy(&expected.stderr),
        "stderr bytes diverge from the oracle for {label}"
    );
}
fn pin(src: &str) {
    pin_fmt("-Tplain", src);
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn concentrate_merges_parallel_edges() {
    pin("digraph{ concentrate=true; a->b; a->b }");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn concentrate_chain_and_flat_shapes() {
    pin("digraph{ concentrate=true; a->b; b->c; a->c }");
    pin("digraph{ concentrate=true; a->b [label=\"L\"]; a->b }");
    pin("digraph{ concentrate=true; {rank=same; b; c}; a->b; a->c; b->d; c->d }");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn concentrate_shifts_positions() {
    pin(
        "digraph {\n  concentrate=true\n  a -> b; a -> b; a -> b [label=\"L\"]\n  b -> c; c -> a\n  {rank=same; b; c}\n}\n",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn splines_empty_renders_without_lost_edge() {
    pin_fmt("-Tsvg", "digraph{ splines=\"\"; a->b [label=\"x\"]; b->c }");
    pin_fmt(
        "-Tplain",
        "digraph{ splines=\"\"; a->b [label=\"x\"]; b->c }",
    );
    pin_fmt("-Tcanon", "graph{ splines=\"\"; a--b; b--c }");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn percent_spelled_names_print_internal_map_ids() {
    pin_fmt("-Tcanon", "digraph{ \"%1\" }");
    pin_fmt("-Tcanon", "digraph{ \"%1\" -> \"%2\"; \"%1\" }");
    pin_fmt("-Tcanon", "digraph{ \"%1\" \"%1\" }");
    pin_fmt("-Tcanon", "digraph{ \"%1\" \"%2\" \"%1\" }");
    pin_fmt("-Tcanon", "digraph{ a->b[key=\"%7\"] a->b[key=\"%7\"] }");
    pin_fmt("-Tcanon", "digraph{ \"%1\" -> \"%\" }");
    pin_fmt("-Tcanon", "graph \"%g1\" { a }");
    pin_fmt(
        "-Tcanon",
        "digraph{ subgraph \"%s1\" { a } subgraph \"%s1\" { b } }",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn percent_names_and_the_shared_fallback_buffer() {
    pin_fmt("-Tsvg", "digraph{ \"%1\" -> \"%2\" }");
    pin_fmt("-Tplain", "digraph{ \"%1\" -> \"%2\" [label=\"\\E\"] }");
    pin_fmt(
        "-Tplain",
        "digraph \"%g\" { \"%1\" -> \"%2\" [label=\"\\G|\\T|\\H\"] }",
    );
    pin_fmt("-Tplain", "digraph{ \"%1\" -> \"%2\" [xlabel=\"\\T\"] }");
    pin_fmt("-Tsvg", "digraph{ \"%1\" [xlabel=\"\\G\\N\"] \"%2\"; }");
    pin_fmt("-Tsvg", "digraph { a -> \"%1\" [xlabel=\"\\T|\\G\"] }");
    pin_fmt("-Tsvg", "digraph \"%x\" { a [xlabel=\"\\G\"] }");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn flat_edge_label_vnode_geometry() {
    pin(
        "strict digraph {\n  d -> b [label=\"tail\",constraint=false];\n  e -> d;\n  {rank=max; b; d; e}\n}\n",
    );
    pin(
        "strict digraph {\n  d -> b [label=\"tail\",constraint=false,color=green];\n  e -> d [color=blue,style=bold];\n  {rank=max; b; d; e}\n}\n",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn flat_edge_label_position_normal_rank() {
    pin_fmt(
        "-Tplain",
        "graph {\n  nodesep=0.37\n  ranksep=1.10\n  a [label=\"a\\nb\"];\n  d -- c;\n  b -- a [label=\"x\"];\n  a -- b;\n  b -- c [label=\"x\",constraint=false];\n  b -- b [color=green];\n  a -- b [label=\"tail\"];\n  a -- c [label=\"x\",headlabel=\"h\"];\n}\n",
    );
    pin_fmt(
        "-Tsvg",
        "graph {\n  nodesep=0.37\n  ranksep=1.10\n  a [label=\"a\\nb\"];\n  d -- c;\n  b -- a [label=\"x\"];\n  a -- b;\n  b -- c [label=\"x\",constraint=false];\n  b -- b [color=green];\n  a -- b [label=\"tail\"];\n  a -- c [label=\"x\",headlabel=\"h\"];\n}\n",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn vspace_rank_underflow_is_a_loud_defined_abort() {
    const SRC: &str = "digraph {\n  e -> b [constraint=false,style=dashed,headlabel=\"h\"];\n  e -> d [constraint=false];\n  a -> g [label=\"x\",constraint=false];\n  {rank=source; f; c; a}\n}\n";
    let r = run(&oracle(), &["-Tplain"], SRC);
    assert!(
        r.signaled && r.stdout.is_empty() && r.stderr.is_empty(),
        "the reference is expected to segfault silently on the m9 shape \
         (signaled={}, stdout={} bytes, stderr={:?})",
        r.signaled,
        r.stdout.len(),
        String::from_utf8_lossy(&r.stderr),
    );
    let p = run(env!("CARGO_BIN_EXE_dot").as_ref(), &["-Tplain"], SRC);
    assert_eq!(
        p.code,
        Some(101),
        "the port must abort at the named site (stderr: {:?})",
        String::from_utf8_lossy(&p.stderr),
    );
    assert!(p.stdout.is_empty(), "an abort writes no stdout");
    let err = String::from_utf8_lossy(&p.stderr);
    assert!(
        err.contains("dotsplines.c:1559-1562"),
        "the abort must name the C UB anchor (stderr: {err:?})"
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn flat_limits_rank_underflow_is_a_loud_defined_abort() {
    const SEEDS: [&str; 2] = [
        "strict digraph {\n  rankdir=BT\n  b [label=\"L\"];\n  d -> c;\n  b -> b [color=red];\n  c -> b [headlabel=\"h\"];\n  d -> c [label=\"x\",constraint=false,color=red];\n  c -> e [color=red,style=dotted];\n  e -> e;\n  c -> d [constraint=false,style=dashed];\n  d -> c;\n  b -> b;\n  {rank=same; c; e}\n}\n",
        "digraph {\n  rankdir=TB\n  ranksep=0.72\n  c -> b;\n  b -> b;\n  c -> a [label=\"tail\",headlabel=\"h\"];\n  b -> b [style=dashed,taillabel=\"t\"];\n  b -> c [label=\"x\"];\n  a -> c [style=bold];\n  {rank=min; a; b; c}\n}\n",
    ];
    for src in SEEDS {
        let r = run(&oracle(), &["-Tplain"], src);
        assert!(
            r.signaled && r.stdout.is_empty() && r.stderr.is_empty(),
            "the reference is expected to segfault silently on the flat_limits shape \
             (signaled={}, stdout={} bytes, stderr={:?})",
            r.signaled,
            r.stdout.len(),
            String::from_utf8_lossy(&r.stderr),
        );
        let p = run(env!("CARGO_BIN_EXE_dot").as_ref(), &["-Tplain"], src);
        assert_eq!(
            p.code,
            Some(101),
            "the port must abort at the named site (stderr: {:?})",
            String::from_utf8_lossy(&p.stderr),
        );
        assert!(p.stdout.is_empty(), "an abort writes no stdout");
        let err = String::from_utf8_lossy(&p.stderr);
        assert!(
            err.contains("flat.c:110"),
            "the abort must name the C UB anchor (stderr: {err:?})"
        );
    }
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn portlabel_exterior_placement_under_flip() {
    pin_fmt(
        "-Tsvg",
        "graph {\n  rankdir=LR\n  nodesep=1.14\n  ranksep=1.05\n  a [style=dashed];\n  c [shape=plaintext,label=\"long label\",style=dashed];\n  d [shape=plaintext,label=\"\"];\n  c -- c [label=\"mid\"];\n  c -- c [label=\"tail\"];\n  a -- d [color=red,headlabel=\"h\"];\n  b -- a;\n  {rank=min; d; b; f}\n}\n",
    );
    pin_fmt(
        "-Tsvg",
        "digraph {\n  rankdir=RL\n  nodesep=0.21\n  d -> a [color=blue];\n  a -> d;\n  e -> b [label=\"mid\"];\n  c -> e [style=dashed];\n  c -> e;\n  d -> a [taillabel=\"t\"];\n  b -> c [constraint=false,headlabel=\"h\"];\n}\n",
    );
    pin_fmt(
        "-Tsvg",
        "digraph {\n  rankdir=RL\n  a [shape=box,style=bold];\n  b -> c [label=\"mid\"];\n  a -> c [constraint=false,taillabel=\"t\"];\n  {rank=max; c}\n}\n",
    );
    pin_fmt(
        "-Tdot",
        "digraph {\n  rankdir=RL\n  a [shape=box,style=bold];\n  b -> c [label=\"mid\"];\n  a -> c [constraint=false,taillabel=\"t\"];\n  {rank=max; c}\n}\n",
    );
    pin_fmt(
        "-Tsvg",
        "digraph {\n  rankdir=RL\n  a -> b;\n  b -> c;\n  c -> a;\n  d -> e;\n  e -> e [label=\"x\"];\n  b -> b;\n  a -> a [label=\"mid\",constraint=false];\n  {rank=sink; a; b; d}\n  subgraph cluster_8 { c }\n}\n",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn unplaced_edge_label_prints_but_does_not_draw() {
    pin_fmt(
        "-Tsvg",
        "graph { b -- c [label=\"tail\"]; {rank=sink; b} subgraph cluster_8 { c } }",
    );
    pin_fmt(
        "-Tdot",
        "graph { b -- c [label=\"tail\"]; {rank=sink; b} subgraph cluster_8 { c } }",
    );
    pin_fmt(
        "-Tplain",
        "graph { b -- c [label=\"tail\"]; {rank=sink; b} subgraph cluster_8 { c } }",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn cluster_under_noncluster_subgraph_is_emitted() {
    pin_fmt(
        "-Tsvg",
        "graph {\n  subgraph clus {\n    subgraph inner1 { a }\n    subgraph cluster_c1 { b; subgraph deep { c } }\n  }\n  subgraph cluster_c2 { d }\n  { e; f }\n  subgraph cluster_c3 { g }\n}\n",
    );
    pin_fmt(
        "-Tsvg",
        "digraph {\n  subgraph outer {\n    subgraph cluster_a { label=\"CA\"; style=filled; fillcolor=lightgrey; a1 -> a2 }\n    subgraph mid { subgraph cluster_b { label=\"CB\"; b1 } }\n  }\n  subgraph cluster_c { label=\"CC\"; c1; subgraph inner { subgraph cluster_d { label=\"CD\"; d1 } } }\n  x -> y\n}\n",
    );
    pin_fmt(
        "-Tplain",
        "digraph {\n  subgraph outer {\n    subgraph cluster_a { label=\"CA\"; style=filled; fillcolor=lightgrey; a1 -> a2 }\n    subgraph mid { subgraph cluster_b { label=\"CB\"; b1 } }\n  }\n  subgraph cluster_c { label=\"CC\"; c1; subgraph inner { subgraph cluster_d { label=\"CD\"; d1 } } }\n  x -> y\n}\n",
    );
    pin_fmt(
        "-Tsvg",
        "digraph {\n  subgraph cluster_top { subgraph cluster_inner { subgraph cluster_leaf { l1 } } }\n  z\n}\n",
    );
    pin_fmt(
        "-Tsvg",
        "graph { subgraph clus { subgraph cluster_x { a } } subgraph cluster_y { b } }\n",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn cluster_emit_id_is_creation_agseq() {
    pin_fmt(
        "-Tsvg",
        "graph {\n  {rank=same; d}\n  subgraph cluster_7 { b }\n}\n",
    );
    pin_fmt(
        "-Tplain",
        "graph {\n  {rank=same; d}\n  subgraph cluster_7 { b }\n}\n",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn cluster_emit_id_fuzz_seeds() {
    pin_fmt(
        "-Tsvg",
        concat!(
            "graph {\n",
            "  rankdir=RL\n",
            "  c -- c [taillabel=\"t\"];\n",
            "  a -- a [constraint=false,style=dotted];\n",
            "  d -- b;\n",
            "  {rank=same; d}\n",
            "  subgraph cluster_7 { b }\n",
            "}\n",
        ),
    );
    pin_fmt(
        "-Tsvg",
        concat!(
            "digraph {\n",
            "  rankdir=LR\n",
            "  c -> a [constraint=false];\n",
            "  c -> c [constraint=false,taillabel=\"t\"];\n",
            "  a -> c [color=blue];\n",
            "  b -> a [constraint=false,color=red,headlabel=\"h\"];\n",
            "  b -> a [color=blue,taillabel=\"t\"];\n",
            "  b -> b [label=\"x\"];\n",
            "  c -> b;\n",
            "  {rank=same; c; b}\n",
            "  subgraph cluster_8 { a }\n",
            "}\n",
        ),
    );
    pin_fmt(
        "-Tsvg",
        concat!(
            "digraph {\n",
            "  b -> b [constraint=false,style=bold];\n",
            "  b -> b [taillabel=\"t\"];\n",
            "  a -> a [label=\"tail\"];\n",
            "  b -> b [label=\"x\",taillabel=\"t\"];\n",
            "  b -> a [constraint=false];\n",
            "  b -> b [constraint=false,headlabel=\"h\",taillabel=\"t\"];\n",
            "  b -> a [headlabel=\"h\"];\n",
            "  b -> b [color=green];\n",
            "  a -> a [label=\"mid\",headlabel=\"h\"];\n",
            "  b -> a [label=\"x\"];\n",
            "  a -> a [label=\"mid\"];\n",
            "  b -> a [color=blue,style=bold,taillabel=\"t\"];\n",
            "  { a }\n",
            "  subgraph cluster_7 { b; a }\n",
            "}\n",
        ),
    );
    pin_fmt(
        "-Tsvg",
        concat!(
            "strict graph {\n",
            "  ranksep=0.95\n",
            "  a -- d;\n",
            "  f -- e;\n",
            "  e -- d [taillabel=\"t\"];\n",
            "  c -- g [color=blue,style=dashed];\n",
            "  { e; b }\n",
            "  subgraph cluster_5 { f; b }\n",
            "}\n",
        ),
    );
    pin_fmt(
        "-Tsvg",
        concat!(
            "graph {\n",
            "  b -- c [label=\"tail\"];\n",
            "  a -- b [color=blue,style=bold];\n",
            "  a -- c;\n",
            "  d -- e;\n",
            "  e -- e [label=\"x\"];\n",
            "  b -- b;\n",
            "  a -- a [label=\"mid\",constraint=false];\n",
            "  {rank=sink; a; b; d}\n",
            "  subgraph cluster_8 { c }\n",
            "}\n",
        ),
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn node_xlabel_renders_on_svg() {
    pin_fmt("-Tsvg", "digraph{ a [xlabel=\"x\"]; a -> b }");
    pin_fmt(
        "-Tsvg",
        "digraph{ a [xlabel=\"x\"]; b [xlabel=\"y\"]; a -> b; b -> c; c -> a }",
    );
    pin_fmt(
        "-Tsvg",
        "graph{ a [xlabel=\"x\"] b [xlabel=\"y\"]; a -- b }",
    );
    pin_fmt(
        "-Tsvg",
        "digraph{ a [xlabel=\"x\"]; b [xlabel=\"x\"]; c [xlabel=\"x\"]; a->b; b->c; c->a; a->c }",
    );
    pin_fmt(
        "-Tsvg",
        "digraph{ a [shape=record,label=\"r1|x1|r2\",xlabel=\"x\"]; a->b }",
    );
    pin_fmt(
        "-Tsvg",
        "digraph{ a [xlabel=\"x\",forcelabels=false]; a -> b }",
    );
    pin_fmt("-Tsvg", "digraph{ a [style=invis,xlabel=\"x\"]; a->b }");
}
