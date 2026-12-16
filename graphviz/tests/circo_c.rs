//! Live-oracle pins for the circo engine (M2 W6) — the behaviors the corpus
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
        "the circo pins are oracle-required: reference binary {} not found \
         (build it with `bash cross-validate/build-ref.sh`)",
        path.display()
    );
    path
}
fn run_in(mut cmd: Command, args: &[&str], stdin: &[u8]) -> std::process::Output {
    use std::io::Write as _;
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().expect("spawn");
    child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(stdin)
        .expect("write stdin");
    child.wait_with_output().expect("wait")
}
fn run_ref(args: &[&str], stdin: &[u8]) -> std::process::Output {
    run_in(Command::new(oracle()), args, stdin)
}
fn run_mine(args: &[&str], stdin: &[u8]) -> std::process::Output {
    run_in(Command::new(env!("CARGO_BIN_EXE_dot")), args, stdin)
}
fn code(out: &std::process::Output) -> i32 {
    out.status.code().unwrap_or(-1)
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
fn empty_graph_canon_is_the_label_default_alone() {
    let src = "graph {}\n";
    assert_same(&["-Kcirco", "-Tcanon"], src);
    let theirs = run_ref(&["-Kcirco", "-Tcanon"], src.as_bytes());
    let text = String::from_utf8_lossy(&theirs.stdout);
    assert_eq!(text, "graph {\n\tnode [label=\"\\N\"];\n}\n", "{text}");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn single_component_node_sits_at_origin() {
    assert_same(&["-Kcirco", "-Tplain"], "graph { solo }\n");
    assert_same(
        &["-Kcirco", "-Tplain"],
        "graph { solo; a -- b -- c -- a }\n",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn oneblock_lays_the_whole_component_on_one_circle() {
    assert_same(
        &["-Kcirco", "-Tplain"],
        "graph { graph [oneblock=true]; a -- b -- c -- d -- a; a -- c; e -- f -- g }\n",
    );
    assert_same(
        &["-Kcirco", "-Tsvg"],
        "graph { graph [oneblock=true]; a -- b; c -- d; b -- c }\n",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn root_selection_flag_beats_first_node() {
    assert_same(
        &["-Kcirco", "-Tplain"],
        "graph { node [root=false]; graph [root=\"\"]; a -- b -- c; d [root=true]; d -- c }\n",
    );
    assert_same(
        &["-Kcirco", "-Tplain"],
        "graph { graph [root=b]; a -- b -- c -- a }\n",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn mindist_scales_the_block_radii() {
    assert_same(
        &["-Kcirco", "-Tplain"],
        "graph { graph [mindist=2.5]; a -- b -- c -- a; b -- d -- e -- b }\n",
    );
    assert_same(
        &["-Kcirco", "-Tplain"],
        "graph { graph [mindist=0]; a -- b -- c; d -- e }\n",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn overlap_false_multi_cc_adjusts_nothing_and_packs() {
    assert_same(
        &["-Kcirco", "-Tplain"],
        "graph { graph [overlap=false]; a -- b -- c; d -- e; f }\n",
    );
    assert_same(
        &["-Kcirco", "-Tdot"],
        "graph { graph [overlap=false]; a -- b; c -- d; e -- f; g -- h }\n",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn two_consecutive_runs_are_byte_identical() {
    let src = "graph { a -- b -- c -- d -- e -- a; b -- e; c -- d; f -- g -- h; f -- i }\n";
    let args = ["-Kcirco", "-Tplain"];
    let first = run_mine(&args, src.as_bytes());
    let second = run_mine(&args, src.as_bytes());
    assert_eq!(first.stdout, second.stdout);
    assert_same(&args, src);
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn articulation_chain_and_single_edge_blocks() {
    assert_same(
        &["-Kcirco", "-Tplain"],
        "graph { a -- b; b -- c; b -- d; d -- e; e -- f; e -- g; g -- a }\n",
    );
    assert_same(
        &["-Kcirco", "-Tsvg"],
        "graph { r -- s; s -- t; s -- u; t -- v; u -- v; v -- w; w -- r }\n",
    );
}
const PERF_MIXED_M: &str = include_str!("../../cross-validate/corpus-perf/perf-mixed-m.gv");
#[test]
#[ignore = "oracle crash pin; run in the wave gate (cargo test -- --ignored)"]
fn xlabel_center_int_range_gate_perf_mixed_m() {
    let theirs = run_ref(&["-Kcirco", "-Tsvg"], PERF_MIXED_M.as_bytes());
    assert_eq!(
        theirs.status.code(),
        None,
        "the reference is expected to die by signal (SIGABRT) in xlhdxload"
    );
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt as _;
        assert_eq!(
            theirs.status.signal(),
            Some(6),
            "the reference is expected to SIGABRT in xlhdxload on this fixture",
        );
    }
    let ours = run_in(
        Command::new(env!("CARGO_BIN_EXE_dot")),
        &["-Kcirco", "-Tsvg"],
        PERF_MIXED_M.as_bytes(),
    );
    assert_eq!(
        ours.status.code(),
        Some(101),
        "the port names the abort instead of reaching the layout"
    );
    let err = String::from_utf8_lossy(&ours.stderr);
    assert!(
        err.contains("xlabels.c:514"),
        "the abort must name the C site, got {err:?}"
    );
    assert!(
        err.contains("y >= INT_MIN && y <= INT_MAX"),
        "the abort must carry the C assert condition, got {err:?}"
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn html_and_plain_names_collapse_in_the_derived_graph() {
    for src in [
        "digraph { b; <b> }\n",
        "digraph { <b>; b }\n",
        "digraph { b; <b>; c; b -> c }\n",
        "digraph { <b>; b; c; b -> c }\n",
        "digraph { b; <b>; c }\n",
        "digraph { <b> -> b }\n",
        "digraph { <b> -> b -> c }\n",
        "digraph { <b>; b; <i>; i; <b> -> <i> }\n",
    ] {
        for fmt in ["-Tcanon", "-Tdot", "-Tgv", "-Tsvg"] {
            assert_same(&["-Kcirco", fmt], src);
        }
    }
}
#[test]
#[ignore = "oracle documentation pin; run in the wave gate (cargo test -- --ignored)"]
fn wideflat_heap_corruption_is_reference_only() {
    let theirs = run_ref(
        &["-Kcirco", "-Tsvg"],
        include_str!("../../cross-validate/corpus-perf/perf-wideflat-m.gv").as_bytes(),
    );
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt as _;
        assert_eq!(
            theirs.status.code(),
            None,
            "the reference is expected to die by signal on this fixture"
        );
        assert_eq!(
            theirs.status.signal(),
            Some(6),
            "the reference is expected to SIGABRT via glibc heap-corruption detection"
        );
    }
    let ours = run_in(
        Command::new(env!("CARGO_BIN_EXE_dot")),
        &["-Kcirco", "-Tsvg"],
        include_str!("../../cross-validate/corpus-perf/perf-wideflat-m.gv").as_bytes(),
    );
    let err = String::from_utf8_lossy(&ours.stderr);
    assert!(
        !err.contains("double free or corruption"),
        "the port must stay memory-safe where C corrupts the heap"
    );
}
