//! Live-oracle pins for the twopi engine (M2 W4) — the spec's pin sets:
use std::path::PathBuf;
use std::process::{Command, Stdio};
fn oracle() -> PathBuf {
    let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    path.push("..");
    path.push("cross-validate");
    path.push("ref-root");
    path.push("bin");
    path.push("dot");
    assert!(
        path.is_file(),
        "the twopi pins are oracle-required: reference binary {} not found \
         (build it with `bash cross-validate/build-ref.sh`)",
        path.display()
    );
    path
}
fn run_ref(args: &[&str], stdin: &[u8]) -> std::process::Output {
    let mut cmd = Command::new(oracle());
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().expect("spawn reference");
    use std::io::Write as _;
    child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(stdin)
        .expect("write stdin");
    child.wait_with_output().expect("wait")
}
fn run_mine(args: &[&str], stdin: &[u8]) -> std::process::Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_dot"));
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().expect("spawn port");
    use std::io::Write as _;
    child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(stdin)
        .expect("write stdin");
    child.wait_with_output().expect("wait")
}
fn code(out: &std::process::Output) -> i32 {
    match out.status.code() {
        Some(c) => c,
        None => {
            use std::os::unix::process::ExitStatusExt as _;
            out.status
                .signal()
                .map(|s| 128 + s)
                .expect("neither code nor signal")
        }
    }
}
fn assert_same(args: &[&str], src: &str) {
    let theirs = run_ref(args, src.as_bytes());
    let ours = run_mine(args, src.as_bytes());
    assert_eq!(code(&theirs), code(&ours), "exit code differs for {args:?}");
    assert_eq!(
        String::from_utf8_lossy(&theirs.stdout),
        String::from_utf8_lossy(&ours.stdout),
        "stdout differs for {args:?}"
    );
    assert_eq!(
        String::from_utf8_lossy(&theirs.stderr),
        String::from_utf8_lossy(&ours.stderr),
        "stderr differs for {args:?}"
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn root_writeback_empty_graph_attr() {
    assert_same(
        &["-Ktwopi", "-Tcanon"],
        "digraph twopi_root { graph [root=\"\"]; a -> b; a -> c; }\n",
    );
    let theirs = run_ref(
        &["-Ktwopi", "-Tcanon"],
        b"digraph twopi_root { graph [root=\"\"]; a -> b; a -> c; }\n",
    );
    let text = String::from_utf8_lossy(&theirs.stdout);
    assert!(text.contains("graph [root="), "{text}");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn named_root_canon() {
    assert_same(
        &["-Ktwopi", "-Tcanon"],
        "graph { root=\"x\"; a -- b; x -- a; }\n",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn root_node_attr_marks_the_center() {
    assert_same(
        &["-Ktwopi", "-Tcanon"],
        "graph { node [root=false]; a -- b }\n",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn empty_graph_canon() {
    assert_same(&["-Ktwopi", "-Tcanon"], "digraph {}\n");
    assert_same(&["-Ktwopi", "-Tcanon"], "digraph { }\n");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn single_node_root_crash_pin() {
    let src = "graph { root=\"x\"; a; }\n";
    let theirs = run_ref(&["-Ktwopi", "-Tcanon"], src.as_bytes());
    assert_eq!(
        code(&theirs),
        139,
        "the reference stopped segfaulting on the single-node root; \
         the crash-for-crash pin needs re-triaging"
    );
    assert!(String::from_utf8_lossy(&theirs.stdout).is_empty());
    let ours = run_mine(&["-Ktwopi", "-Tcanon"], src.as_bytes());
    assert_eq!(code(&ours), 101, "the port must abort loudly (rc 101)");
    let err = String::from_utf8_lossy(&ours.stderr);
    assert!(
        err.contains("twopiinit.c:151") && err.contains("id.c:145"),
        "the abort must cite both anchors: {err}"
    );
    assert!(
        String::from_utf8_lossy(&ours.stdout).is_empty(),
        "zero stdout on the abort"
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn single_node_component_agxset_crash_pin() {
    let src = "graph { node [root=x]; a; }\n";
    let theirs = run_ref(&["-Ktwopi", "-Tcanon"], src.as_bytes());
    assert_eq!(code(&theirs), 139);
    let ours = run_mine(&["-Ktwopi", "-Tcanon"], src.as_bytes());
    assert_eq!(code(&ours), 101);
    let err = String::from_utf8_lossy(&ours.stderr);
    assert!(err.contains("twopiinit.c:112"), "{err}");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn weight0_disconnect_canon() {
    assert_same(
        &["-Ktwopi", "-Tcanon"],
        "digraph { a -> b [weight=\"0\"] }\n",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn weight_gate_is_the_exact_string() {
    assert_same(&["-Ktwopi", "-Tcanon"], "digraph { a -> b [weight=0.0] }\n");
    assert_same(&["-Ktwopi", "-Tcanon"], "digraph { a -> b [weight=00] }\n");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn ranksep_colon_list_and_degenerate_forms() {
    assert_same(
        &["-Ktwopi", "-Tplain"],
        "digraph { ranksep=\"0.5:1\"; a -> b -> c }\n",
    );
    assert_same(
        &["-Ktwopi", "-Tplain"],
        "digraph { ranksep=\"\"; a -> b -> c }\n",
    );
    assert_same(&["-Ktwopi", "-Tplain"], "digraph { a -> b -> c }\n");
    assert_same(
        &["-Ktwopi", "-Tplain"],
        "digraph { ranksep=\"0\"; a -> b -> c }\n",
    );
    assert_same(
        &["-Ktwopi", "-Tplain"],
        "digraph { ranksep=\"x\"; a -> b -> c }\n",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn span_and_radius_anchors() {
    assert_same(
        &["-Ktwopi", "-Tplain"],
        "digraph { a -> b; a -> c; b -> d; b -> e; c -> f; }\n",
    );
    assert_same(
        &["-Ktwopi", "-Tsvg"],
        "digraph { a -> b; a -> c; a -> d; a -> e; }\n",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn multi_component_root_writeback() {
    assert_same(
        &["-Ktwopi", "-Tcanon"],
        "graph { root=\"\"; a -- b; c -- d; e; }\n",
    );
    assert_same(
        &["-Ktwopi", "-Tcanon"],
        "graph { root=\"\"; node [root=false]; a -- b; c -- d; }\n",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn weight0_multi_component_seed() {
    assert_same(
        &["-Ktwopi", "-Tcanon"],
        concat!(
            "digraph twopi_weight0 {\n",
            "\ta -> b [weight=\"0\"];\n",
            "\tc -> d [weight=0.0];\n",
            "\te -> f [weight=00];\n",
            "}\n"
        ),
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn poly_kind_regular_gate() {
    assert_same(
        &["-Ktwopi", "-Tsvg"],
        "digraph { node [shape=ellipse regular=true]; a -> a; a -> b; }\n",
    );
    assert_same(
        &["-Ktwopi", "-Tsvg"],
        "digraph { node [shape=ellipse]; a -> a; a -> b; }\n",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn find_root_node_hits_on_multi_cc() {
    assert_same(
        &["-Ktwopi", "-Tcanon"],
        "graph { node [root=true]; a; b -- c; }\n",
    );
    assert_same(
        &["-Ktwopi", "-Tcanon"],
        "graph { root=\"\"; node [root=true]; a; b -- c; }\n",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn concentrate_collapses_self_arc_chains() {
    assert_same(
        &["-Ktwopi", "-Tsvg"],
        "digraph { concentrate=true; a -> a; a -> a; a -> b; }\n",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nodesep_is_points_rounded() {
    assert_same(
        &["-Ktwopi", "-Tsvg"],
        "digraph { nodesep=0.3; node [shape=point]; a -> a; a -> b; }\n",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn ranksep_nan_collapses_the_rings() {
    assert_same(
        &["-Ktwopi", "-Tsvg"],
        "digraph { ranksep=\"nan\"; a -> b -> c }\n",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn size_comma_match_semantics() {
    assert_same(
        &["-Ktwopi", "-Tsvg"],
        "digraph { ratio=fill; size=\"1 , 2\"; a -> b }\n",
    );
    assert_same(
        &["-Ktwopi", "-Tsvg"],
        "digraph { ratio=fill; size=\"1x,2\"; a -> b }\n",
    );
    assert_same(
        &["-Ktwopi", "-Tsvg"],
        "digraph { ratio=fill; size=\"6,9\"; a -> b }\n",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn root_not_found_warning_pair() {
    assert_same(&["-Ktwopi", "-Tcanon"], "graph { root=\"zz\"; a -- b }\n");
}
