//! The T4 mincross-phase oracle pins: inputs whose first activation is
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
    under_cross_validate(&["ref-root", "bin", "dot"]).expect("the reference dot is required for the T4 mincross pins (cross-validate/ref-root/bin/dot absent)")
}
fn run_canon(bin: &Path, src: &str) -> Vec<u8> {
    let mut child = Command::new(bin)
        .arg("-Tcanon")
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
    assert!(
        out.status.success(),
        "{:?} failed: {}",
        bin,
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}
fn pin(src: &str) {
    let expected = run_canon(&oracle(), src);
    let mut child = Command::new(env!("CARGO_BIN_EXE_dot"))
        .arg("-Tcanon")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn our dot");
    child
        .stdin
        .as_mut()
        .expect("stdin piped")
        .write_all(src.as_bytes())
        .expect("write stdin");
    let out = child.wait_with_output().expect("wait our dot");
    let got = out.stdout;
    assert!(
        out.status.success(),
        "our dot failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&got),
        String::from_utf8_lossy(&expected),
        "canon bytes diverge from the oracle for {src:?}"
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn label_cycle_rank_same_canon_matches_oracle() {
    pin(
        "digraph{{rank=same; b; d} {rank=same; c; e} b -> c [label=\"1\"]; d -> e [label=\"2\"]; c -> b [label=\"3\"];}\n",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn labeled_cycle_with_rank_same_member_canon_matches_oracle() {
    pin(
        "digraph{a -> b [label=\"x\"]; b -> c [label=\"y\"]; c -> a [label=\"z\"]; {rank=same; a; c}}\n",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn parallel_labeled_edges_rank_sets_canon_matches_oracle() {
    pin(
        "digraph{{rank=same; a; d} {rank=same; b; e} a -> b [label=\"L\"]; d -> e [label=\"R\"]; b -> a; e -> d;}\n",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn class2_shadow_backward_edge_regression() {
    pin(concat!(
        "strict digraph {\n",
        "{ subgraph \"s 1\" { { e []; e -> b; d c; d -> c; c -> e; } { e -> d; b d; graph [minlen=1, label=\"\\N\"]; rank=same; } e -> d; } b -> d; d -> b; }\n",
        "}\n",
    ));
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn interclust_cycle_canon_matches_oracle() {
    pin(concat!(
        "digraph G {\n",
        "\tsubgraph cluster_c0 {a0 -> a1 -> a2 -> a3;}\n",
        "\tsubgraph cluster_c1 {b0 -> b1 -> b2 -> b3;}\n",
        "\tx -> a0;\n",
        "\tx -> b0;\n",
        "\ta1 -> b3;\n",
        "\tb3 -> a1;\n",
        "}\n",
    ));
}
fn ad3_pin(src: &str) {
    for fmt in ["canon", "svg", "plain"] {
        let run = |bin: &Path| {
            let mut child = Command::new(bin)
                .arg("-Kdot")
                .arg(format!("-T{fmt}"))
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
            child.wait_with_output().expect("wait dot")
        };
        let expected = run(&oracle());
        assert!(
            expected.status.success(),
            "oracle rc != 0 for {fmt}: {}",
            String::from_utf8_lossy(&expected.stderr)
        );
        let got = run(&Path::new(env!("CARGO_BIN_EXE_dot")));
        assert!(
            got.status.success(),
            "our dot rc != 0 for {fmt}: {}",
            String::from_utf8_lossy(&got.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&got.stdout),
            String::from_utf8_lossy(&expected.stdout),
            "{fmt} bytes diverge from the oracle"
        );
    }
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn ad3_multicomponent_random_reproducer() {
    ad3_pin(concat!(
        "graph G {\n",
        "  nodesep=1;\n",
        "  n1 [shape=box];\n",
        "  n0 -- n4;\n",
        "  n4 -- n1 [weight=7];\n",
        "  n2 -- n1;\n",
        "  n3 -- n2;\n",
        "  n7 [shape=box];\n",
        "  n8 [shape=ellipse, regular=true];\n",
        "  n8 -- n6;\n",
        "  n8 -- n11;\n",
        "  n11 -- n7;\n",
        "  n11 -- n8;\n",
        "  n16 -- n17;\n",
        "  n15 -- n12;\n",
        "  n17 -- n12;\n",
        "  n15 -- n14;\n",
        "  n17 -- n15 [weight=0];\n",
        "  n14 -- n17;\n",
        "  n17 -- n13;\n",
        "  n12 -- n15;\n",
        "  n13 -- n16;\n",
        "  n16 -- n14;\n",
        "  n14 -- n12;\n",
        "  n13 -- n15;\n",
        "}\n",
    ));
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn ad3_multicomponent_no_weight0() {
    ad3_pin(concat!(
        "graph G {\n",
        "  nodesep=1;\n",
        "  n1 [shape=box];\n",
        "  n0 -- n4;\n",
        "  n4 -- n1 [weight=7];\n",
        "  n2 -- n1;\n",
        "  n3 -- n2;\n",
        "  n16 -- n17;\n",
        "  n15 -- n12;\n",
        "  n17 -- n12;\n",
        "  n15 -- n14;\n",
        "  n14 -- n17;\n",
        "  n17 -- n13;\n",
        "  n12 -- n15;\n",
        "  n13 -- n16;\n",
        "  n16 -- n14;\n",
        "  n14 -- n12;\n",
        "  n13 -- n15;\n",
        "}\n",
    ));
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn ad3_multicomponent_four_components() {
    ad3_pin(concat!(
        "graph G {\n",
        "  n1 [shape=box];\n",
        "  n0 -- n4;\n",
        "  n4 -- n1 [weight=7];\n",
        "  n2 -- n1;\n",
        "  n3 -- n2;\n",
        "  n16 -- n17;\n",
        "  n15 -- n12;\n",
        "  n17 -- n12;\n",
        "  n15 -- n14;\n",
        "  n17 -- n15 [weight=0];\n",
        "  n14 -- n17;\n",
        "  n17 -- n13;\n",
        "  n12 -- n15;\n",
        "  n13 -- n16;\n",
        "  n16 -- n14;\n",
        "  n14 -- n12;\n",
        "  n13 -- n15;\n",
        "  n11 -- n11;\n",
        "  z1;\n",
        "}\n",
    ));
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn ad3_multicomponent_directed() {
    ad3_pin(concat!(
        "digraph G {\n",
        "  nodesep=1;\n",
        "  n1 [shape=box];\n",
        "  n0 -> n4;\n",
        "  n4 -> n1 [weight=7];\n",
        "  n2 -> n1;\n",
        "  n3 -> n2;\n",
        "  n16 -> n17;\n",
        "  n15 -> n12;\n",
        "  n17 -> n12;\n",
        "  n15 -> n14;\n",
        "  n17 -> n15 [weight=0];\n",
        "  n14 -> n17;\n",
        "  n17 -> n13;\n",
        "  n12 -> n15;\n",
        "  n13 -> n16;\n",
        "  n16 -> n14;\n",
        "  n14 -> n12;\n",
        "  n13 -> n15;\n",
        "}\n",
    ));
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn ad5_cross_cluster_flat_edge_fixtures() {
    let dir = under_cross_validate(&["c_harness"]).expect("c_harness fixtures");
    for base in ["g038.gv", "g132.gv", "g143.gv", "g154.gv"] {
        let src = std::fs::read_to_string(dir.join(base)).expect("fixture read");
        for fmt in ["svg", "plain"] {
            let run = |bin: &Path| {
                let mut child = Command::new(bin)
                    .arg("-Kdot")
                    .arg(format!("-T{fmt}"))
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
                child.wait_with_output().expect("wait dot")
            };
            let expected = run(&oracle());
            assert!(
                expected.status.success(),
                "oracle rc != 0 for {base} {fmt}: {}",
                String::from_utf8_lossy(&expected.stderr)
            );
            let got = run(&Path::new(env!("CARGO_BIN_EXE_dot")));
            assert!(
                got.status.success(),
                "our dot rc != 0 for {base} {fmt}: {}",
                String::from_utf8_lossy(&got.stderr)
            );
            assert_eq!(
                String::from_utf8_lossy(&got.stdout),
                String::from_utf8_lossy(&expected.stdout),
                "{fmt} bytes diverge from the oracle for {base}"
            );
        }
    }
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn ad6_tailport_pair_fixtures() {
    let cases = [
        "digraph r{\nn2 -> n1 [tailport=w];\nn1 -> n2;\n}",
        "digraph r{\nn2 -> n1;\nn1 -> n2;\n}",
        "digraph r{\nn2 -> n1 [headport=e];\nn1 -> n2;\n}",
        "digraph r{\nn2 -> n1 [tailport=w];\nn1 -> n2;\nn0 -> n1;\n}",
    ];
    for src in cases {
        for fmt in ["svg", "plain"] {
            let run = |bin: &Path| {
                let mut child = Command::new(bin)
                    .arg("-Kdot")
                    .arg(format!("-T{fmt}"))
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
                child.wait_with_output().expect("wait dot")
            };
            let expected = run(&oracle());
            assert!(
                expected.status.success(),
                "oracle rc != 0: {}",
                String::from_utf8_lossy(&expected.stderr)
            );
            let got = run(&Path::new(env!("CARGO_BIN_EXE_dot")));
            assert!(
                got.status.success(),
                "our dot rc != 0: {}",
                String::from_utf8_lossy(&got.stderr)
            );
            assert_eq!(
                String::from_utf8_lossy(&got.stdout),
                String::from_utf8_lossy(&expected.stdout),
                "{fmt} bytes diverge from the oracle for {src:?}"
            );
        }
    }
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn newrank_filler_nodes_canon_matches_oracle() {
    pin("digraph G { newrank=true; subgraph cluster_a { a; b; } a -> x; x -> b; }\n");
    pin(
        "digraph G { newrank=true; subgraph cluster_a { a; b; } subgraph cluster_c { c; d; } \
         a -> x; x -> b; c -> x; x -> d; }\n",
    );
    pin(
        "digraph G { newrank=true; subgraph cluster_a { a; subgraph cluster_b { b; } } a -> x; x -> b; }\n",
    );
    pin(
        "digraph G { newrank=true; subgraph cluster_a { a; b; c; } a -> x; x -> b; b -> z; z -> c; }\n",
    );
    pin(
        "digraph G { newrank=true; rankdir=LR; subgraph cluster_a { a; b; } \
         a -> x [label=\"e1\"]; x -> b [label=\"e2\"]; }\n",
    );
}
fn run_plain(bin: &Path, src: &str) -> (Option<i32>, Vec<u8>, Vec<u8>) {
    let mut child = Command::new(bin)
        .arg("-Tplain")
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
    (out.status.code(), out.stdout, out.stderr)
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn newrank_filler_pathplan_errors_match_oracle() {
    let src = "digraph G { newrank=true; subgraph cluster_1 { c1_0; c1_1; c1_2; c1_3 } \
               x1 -> x2; c0_0 -> x0; c1_0 -> x0; x2 -> c1_3; \
               { rank=same; c0_0; x0; } }\n";
    let (rc, out, err) = run_plain(&oracle(), src);
    let (mrc, mout, merr) = run_plain(Path::new(env!("CARGO_BIN_EXE_dot")), src);
    assert_eq!(mrc, rc, "exit code");
    assert_eq!(
        String::from_utf8_lossy(&mout),
        String::from_utf8_lossy(&out),
        "plain page"
    );
    assert_eq!(
        String::from_utf8_lossy(&merr),
        String::from_utf8_lossy(&err),
        "pathplan prerror lines"
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn user_new_rank_subgraph_deletion_matches_oracle() {
    let cases = [
        "digraph { newrank=true; subgraph cluster_a { a1; a2 } subgraph _new_rank { u } a1->a2 }\n",
        "digraph { newrank=true; subgraph cluster_a { a1; a2; subgraph cluster_b { b1 } } \
         subgraph _new_rank { u1; u2 } a1->a2; a2->b1 }\n",
        "digraph { newrank=true; subgraph _new_rank { u } a->b; c->d }\n",
        "digraph { newrank=true; rankdir=LR; subgraph cluster_a { label=\"A\"; a1->a2 } \
         subgraph _new_rank { u [label=\"dead\"] } }\n",
        "digraph { newrank=true; subgraph cluster_c { subgraph _new_rank { u } c1 } a->b }\n",
        "digraph { newrank=true; subgraph _new_rank { u } subgraph _new_rank2 { w } a->b }\n",
        "digraph { newrank=true; phase=1; subgraph cluster_a { a1 } subgraph _new_rank { u } a->b }\n",
        "digraph { newrank=true; rank=same; subgraph _new_rank { u } a->b; {rank=same; a; b} }\n",
    ];
    for src in cases {
        pin(src);
    }
}
fn run_fmt(bin: &Path, fmt: &str, src: &str) -> (Option<i32>, Vec<u8>, Vec<u8>) {
    let mut child = Command::new(bin)
        .args([fmt])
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
    (out.status.code(), out.stdout, out.stderr)
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn pack_gate_matches_the_reference() {
    let cases = [
        "digraph { pack=8; a->b; b->c }\n",
        "digraph { pack=0; a->b }\n",
        "digraph { pack=t; subgraph cluster_a { label=\"A\"; a1 } a1->b }\n",
        "digraph { pack=true; subgraph cluster_a { a1->a2 } }\n",
        "digraph { packmode=node; subgraph cluster_a { a1->a2 } a2->b }\n",
        "digraph { packmode=graph; rankdir=LR; a->b->c }\n",
        "digraph { packmode=cluster; subgraph cluster_a { a1 } }\n",
        "digraph { packmode=array_c4; a->b }\n",
        "digraph { pack=true; ratio=fill; a->b; c->d }\n",
        "digraph { pack=true; ratio=0.5; a->b; c->d }\n",
        "digraph { packmode=array; ratio=expand; a->b; c->d; e }\n",
        "digraph { pack=true; }\n",
    ];
    for src in cases {
        for fmt in ["-Tplain", "-Tdot", "-Tsvg", "-Tcanon", "-Tgv"] {
            let label = format!("{fmt} {src:?}");
            let expected = run_fmt(&oracle(), fmt, src);
            let got = run_fmt(env!("CARGO_BIN_EXE_dot").as_ref(), fmt, src);
            assert_eq!(got.0, expected.0, "exit code diverges for {label}");
            assert_eq!(
                String::from_utf8_lossy(&got.1),
                String::from_utf8_lossy(&expected.1),
                "stdout diverges for {label}"
            );
            assert_eq!(
                String::from_utf8_lossy(&got.2),
                String::from_utf8_lossy(&expected.2),
                "stderr diverges for {label}"
            );
        }
    }
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn pack_multi_components_match_the_reference() {
    let cases = [
        "digraph { pack=true; a->b; c->d; }\n",
        "digraph { pack=true; a->b; c->d; e->f; }\n",
        "digraph { pack=true; a->b->c; x->y; }\n",
        "digraph { pack=true; a; b; c->d; }\n",
        "digraph { pack=true; a; b; c; }\n",
        "digraph { pack=true; a->b [label=\"x\"]; c->d [label=\"y\"]; }\n",
        "digraph { pack=true; subgraph cluster_a { u; v; u->v; } a->b->c; }\n",
        "digraph { pack=true; subgraph cluster_a { u; v; u->v; } subgraph cluster_b { x; y; x->y; } }\n",
        "digraph { pack=true; subgraph cluster_o { subgraph cluster_i { m; n; } m->n; } a->b->c->d; }\n",
        "digraph { pack=true; subgraph cluster_a { label=\"AA\"; u; v; u->v; } a->b->c; }\n",
        "digraph { pack=true; subgraph cluster_a { x; } subgraph cluster_b { x; y; } x->y; }\n",
        "digraph { pack=true; {rank=same; a; b;} a->c; b->c; x->y->z; }\n",
        "digraph { rankdir=LR; pack=true; a->b; c->d; }\n",
        "digraph { pack=true; splines=ortho; a->b; c->d; }\n",
        "digraph { pack=true; packmode=node; a->b; c->d; }\n",
        "digraph { pack=true; packmode=graph; a->b; c->d; }\n",
        "digraph { pack=true; packmode=cluster; a->b; c->d; }\n",
        "digraph { pack=true; packmode=\"array\"; a->b; c->d; e->f; g->h; }\n",
        "digraph { pack=true; packmode=\"aspect\"; a->b; c->d; e->f; }\n",
        "digraph { pack=true; phase=1; a->b; c->d; }\n",
        "digraph { newrank=true; pack=true; a->b; c->d; }\n",
        "digraph { compound=true; pack=true; a->b; c->d; }\n",
        "digraph { concentrate=true; pack=true; a->b; c->d; }\n",
        "digraph { pack=true; a->a; c->d; }\n",
        "digraph { pack=true; a->b; a->b; c->d; }\n",
    ];
    for src in cases {
        for fmt in ["-Tplain", "-Tdot", "-Tsvg", "-Tcanon", "-Tgv"] {
            let label = format!("{fmt} {src:?}");
            let expected = run_fmt(&oracle(), fmt, src);
            let got = run_fmt(env!("CARGO_BIN_EXE_dot").as_ref(), fmt, src);
            assert_eq!(got.0, expected.0, "exit code diverges for {label}");
            assert_eq!(
                String::from_utf8_lossy(&got.1),
                String::from_utf8_lossy(&expected.1),
                "stdout diverges for {label}"
            );
            assert_eq!(
                String::from_utf8_lossy(&got.2),
                String::from_utf8_lossy(&expected.2),
                "stderr diverges for {label}"
            );
        }
    }
}
