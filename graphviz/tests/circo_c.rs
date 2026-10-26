//! Live-oracle pins for the circo engine (M2 W6) — the behaviors the corpus
//! cannot reach, pinned against the reference build
//! (`cross-validate/ref-root/bin/dot`, 16.1.0), never against the port; an
//! absent reference is a panic with instructions, never a skip.  The
//! engine's own diagnostics inventory is EMPTY (joint spec
//! `DiagnosticsInventory`) and its multi-CC adjust is a proven no-op (the
//! derived graph carries no attributes), so these pins cover the attribute
//! surfaces and the structure arms the corpus misses:
//!
//! * the empty-graph early return (circularinit.c:229 BEFORE init) — canon
//!   prints the shared `node [label="\N"]` default alone;
//! * the single-node component arm (circular.c:70-75 — pos (0,0), no
//!   blocks, blockCount untouched);
//! * `oneblock=true` (circular.c:39-58 — the DFS never runs);
//! * the dfs ROOT SELECTION (blocktree.c:113-132): a declared-empty graph
//!   `root` fails the name lookup and the flagged node wins;
//! * `mindist` in the radius rule (circular.c:34, blockpath.c:594);
//! * `overlap=false` on a MULTI-CC graph (circularinit.c:213): the derived
//!   components' adjust is the no-op (proven in the circo module docs), the
//!   pack runs inside the derived graph;
//! * determinism given input (spec `NoRngNoSolverNoSortv`): two consecutive
//!   port runs byte-identical.
//!
//! Latin1 -Kcirco -Tplain is DEV-004 (five consecutive reference runs,
//! five md5s — the freed-label-buffer class; probed 2026-10-07): its
//! NONDETERMINISTIC row lands controller-side at close, and no pin asserts
//! that leg here.

use std::path::PathBuf;
use std::process::{Command, Stdio};

/// The reference binary, resolved under the repo root; PANICS when absent
/// (oracle-required gate, the RULEBOOK §7.6 pattern).
fn oracle() -> PathBuf {
    let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    path.push(".."); // cross-validate lives at the repo root, beside graphviz/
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

/// Asserts the port's exit code, stdout AND stderr equal the reference's
/// for one (args, source) pair — the ε = 0 byte gate.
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

/// The empty guard fires BEFORE circo_init_graph: no setEdgeType, no
/// Ndim write, no node/edge init, no derived graph, no post pass — canon
/// prints the shared label default alone (the twopi twin).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn empty_graph_canon_is_the_label_default_alone() {
    let src = "graph {}\n";
    assert_same(&["-Kcirco", "-Tcanon"], src);
    let theirs = run_ref(&["-Kcirco", "-Tcanon"], src.as_bytes());
    let text = String::from_utf8_lossy(&theirs.stdout);
    assert_eq!(text, "graph {\n\tnode [label=\"\\N\"];\n}\n", "{text}");
}

/// The single-node component arm: pos (0,0), no state, no blocks, and the
/// blockCount threads past it untouched.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn single_component_node_sits_at_origin() {
    assert_same(&["-Kcirco", "-Tplain"], "graph { solo }\n");
    assert_same(
        &["-Kcirco", "-Tplain"],
        "graph { solo; a -- b -- c -- a }\n",
    );
}

/// oneblock=true: ONE block holding every component node in creation
/// order; the block-cut DFS never runs (circular.c:39-58).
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

/// The dfs root selection: the declared-empty graph `root` fails the name
/// lookup (agfindnode on ""), the declared node attr's flagged member wins
/// (blocktree.c:119-129), and the root block lands FIRST in the blocklist.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn root_selection_flag_beats_first_node() {
    assert_same(
        &["-Kcirco", "-Tplain"],
        "graph { node [root=false]; graph [root=\"\"]; a -- b -- c; d [root=true]; d -- c }\n",
    );
    // a named root that IS in the component takes the name arm
    assert_same(
        &["-Kcirco", "-Tplain"],
        "graph { graph [root=b]; a -- b -- c -- a }\n",
    );
}

/// mindist rides the circumference rule: radius = N*(min_dist+largest)/2π
/// (circular.c:34, blockpath.c:594) — a non-default min_dist moves every
/// ring.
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

/// overlap=false on a MULTI-CC graph: the derived components' adjustNodes
/// is the proven no-op (dg carries no attributes, so the mode resolves
/// AM_NONE), the pack runs inside the derived graph, and copyPosns mirrors
/// the packed positions (circularinit.c:206-221).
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

/// The spec's determinism law (`NoRngNoSolverNoSortv`): two consecutive
/// port runs over the same input are byte-identical — the only
/// entropy-shaped behaviors are the glibc-qsort tie permutation (a
/// transcription contract, pinned in patchwork_c's degree battery) and the
/// count-once pair guard (ruling 3: order-independent).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn two_consecutive_runs_are_byte_identical() {
    let src = "graph { a -- b -- c -- d -- e -- a; b -- e; c -- d; f -- g -- h; f -- i }\n";
    let args = ["-Kcirco", "-Tplain"];
    let first = run_mine(&args, src.as_bytes());
    let second = run_mine(&args, src.as_bytes());
    assert_eq!(first.stdout, second.stdout);
    // and the whole run still equals the reference's
    assert_same(&args, src);
}

/// The articulation-heavy shape: single-edge child blocks (the pop loop's
/// blockSize == 1 arm keeps the articulation out of them), the coalesce
/// arm, and the CROSS_ITER crossing reduction all in one graph.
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

// ---------------------------------------------------------------------------
// the xlabel int-range gate (xlabels.c:513-514) — the circo officials
// precondition's catch: engines whose coordinates run past ±2^31 abort in
// the reference at xlhdxload's int-range assert; the port takes the same
// site as a named abort (rc 101, the crash-for-crash convention: ref rc
// 134 = SIGABRT).  The fixture is the perf-corpus graph that trips it
// (3601 lines, 3599 objects); embedded via include_str! so the pin stays
// file-faithful.
// ---------------------------------------------------------------------------

const PERF_MIXED_M: &str = include_str!("../../cross-validate/corpus-perf/perf-mixed-m.gv");

/// The gate pin: the reference SIGABRTs (rc 134, the glibc assert text on
/// stderr); the port names the same site and condition (rc 101).  Fails
/// on the pre-fix binary — its panic text is the downstream Hilbert-key
/// shift overflow, not this site, so the message assert is what makes it
/// fail-on-BASE.
#[test]
#[ignore = "oracle crash pin; run in the wave gate (cargo test -- --ignored)"]
fn xlabel_center_int_range_gate_perf_mixed_m() {
    let theirs = run_ref(&["-Kcirco", "-Tsvg"], PERF_MIXED_M.as_bytes());
    // SIGABRT: no exit code, signal 6 — the shell's 128+6 = 134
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

/// HTML and plain spellings of one name are DISTINCT cgraph objects
/// (refstr.c keys on (text, is_html)) but the DERIVED graph is keyed by
/// `agnameof` alone: `agnode(dg, name, 1)` re-dups the raw text as a PLAIN
/// string (id.c:52-53), so `<b>` and `b` collapse into one derived node.
/// The collision re-runs `makeDerivedNode` (circularinit.c:76-83) —
/// `agbindrec` no-ops, `ND_pos` is re-allocated and `ORIGN` is overwritten
/// — so the derived node represents the LAST original of that name and
/// `copyPosns` (:179-189) leaves the earlier aliases at their init (0,0).
/// The component's edge set is then rebuilt from `ORIGN`'s out-edges only
/// (:129-147), so a shadowed tail drops the edge and the block falls apart
/// (both nodes at the origin).  `-Tplain` is excluded: its label column is
/// the DEV-004 freed-buffer class.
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

/// DEV-named no-oracle class (heap-corruption divergence): on
/// perf-wideflat-m the REFERENCE dies deterministically (3/3 runs) by
/// glibc `malloc_printerr: double free or corruption (!prev)` — SIGABRT
/// (signal 6) inside `agclose(g)` at remove_pair_edges (blockpath.c:219 →
/// graph.c:146 `free(g)`, a 128-byte chunk = the standalone clone graph
/// struct).  The corrupting write happens earlier in remove_pair_edges'
/// clone-mutation churn (agdelete/agedge/LIST ops); the freed chunk is a
/// victim, not the defect — diffuse UB downstream of circo's
/// clone_graph/remove_pair_edges bookkeeping, glibc-detection-dependent
/// (not algorithmically guaranteed).  The memory-safe port therefore
/// COMPLETES (rc 0, full SVG in release); no byte oracle can exist.  This
/// pin documents the class: the reference must keep SIGABRTing, and the
/// port must never emit the glibc corruption text (memory safety).
#[test]
#[ignore = "oracle documentation pin; run in the wave gate (cargo test -- --ignored)"]
fn wideflat_heap_corruption_is_reference_only() {
    let theirs = run_ref(&["-Kcirco", "-Tsvg"],
                         include_str!("../../cross-validate/corpus-perf/perf-wideflat-m.gv")
                             .as_bytes());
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
