//! Live-oracle pins for the twopi engine (M2 W4) — the spec's pin sets:
//! the root writeback canon probes, the empty-graph canon probes, the rc-139
//! crash pin (the sanctioned crash-for-crash abort), the weight-0 exact-string
//! gate, and the ranksep battery.  Every byte expectation comes from the
//! reference build (`cross-validate/ref-root/bin/dot`, 16.1.0), NOT from the
//! port; an absent reference is a panic with instructions, never a skip.

use std::path::PathBuf;
use std::process::{Command, Stdio};

/// The reference binary, resolved under the repo root; PANICS when absent
/// (oracle-required gate, the RULEBOOK §7.6 rng_c.rs pattern).
fn oracle() -> PathBuf {
    let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    path.push(".."); // cross-validate lives at the repo root, beside graphviz/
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

/// C's shell-visible exit status: the code, or 128+signal for a
/// signal-terminated child (SIGSEGV → 139, the crash pin's oracle).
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

/// The ε = 0 byte gate: exit code, stdout AND stderr against the reference.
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

/// The root writeback: a declared EMPTY `root` graph attr is written back
/// with the chosen center's name (`agset(g, "root", agnameof(ctr))`,
/// twopiinit.c:150-151) — canon-visible.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn root_writeback_empty_graph_attr() {
    assert_same(
        &["-Ktwopi", "-Tcanon"],
        "digraph twopi_root { graph [root=\"\"]; a -> b; a -> c; }\n",
    );
    // the exact bytes, so a both-sides-agree-but-drifted pair still trips
    let theirs = run_ref(
        &["-Ktwopi", "-Tcanon"],
        b"digraph twopi_root { graph [root=\"\"]; a -> b; a -> c; }\n",
    );
    let text = String::from_utf8_lossy(&theirs.stdout);
    assert!(text.contains("graph [root="), "{text}");
}

/// The root writeback: a named root is honored (no warning) and written
/// back verbatim.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn named_root_canon() {
    assert_same(
        &["-Ktwopi", "-Tcanon"],
        "graph { root=\"x\"; a -- b; x -- a; }\n",
    );
}

/// The root writeback: a declared `root` NODE attr marks the auto-chosen
/// center (`agxset(c, rootattr, "1")`, twopiinit.c:111-112) with the node
/// default round-tripped.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn root_node_attr_marks_the_center() {
    assert_same(
        &["-Ktwopi", "-Tcanon"],
        "graph { node [root=false]; a -- b }\n",
    );
}

/// The empty-graph canon probe: the guard (`agnnodes(g) == 0`, twopiinit.c
/// :78-79) returns BEFORE init — the only effect is the shared `label="\N"`
/// default; no root attrs are created.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn empty_graph_canon() {
    assert_same(&["-Ktwopi", "-Tcanon"], "digraph {}\n");
    assert_same(&["-Ktwopi", "-Tcanon"], "digraph { }\n");
}

/// The rc-139 crash pin (W4 ruling 4): `graph { root="x"; a; }` — setRoot
/// with every component single-node and no resolvable root — segfaults the
/// reference (rc 139) after the warning pair.  The port's sanctioned
/// crash-for-crash abort is rc 101 with the C anchors on stderr; the pin
/// asserts the REFERENCE's rc 139 as the missing byte oracle and the port's
/// named-abort shape (rc 101, the anchors, zero stdout).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn single_node_root_crash_pin() {
    let src = "graph { root=\"x\"; a; }\n";
    let theirs = run_ref(&["-Ktwopi", "-Tcanon"], src.as_bytes());
    // the reference's rc 139 — the missing byte oracle this pin asserts
    assert_eq!(
        code(&theirs),
        139,
        "the reference stopped segfaulting on the single-node root; \
         the crash-for-crash pin needs re-triaging"
    );
    assert!(String::from_utf8_lossy(&theirs.stdout).is_empty());

    let ours = run_mine(&["-Ktwopi", "-Tcanon"], src.as_bytes());
    // the port's loud named abort: rc 101 (the A6 ruling's shape)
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

/// The twin crash site: `graph { node [root=x]; a; }` — setLocalRoot with a
/// single-node component and no resolvable local root — NULL through
/// `agxset` (twopiinit.c:112).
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

/// The weight-0 exact-string gate: `weight="0"` skips the BFS edge and the
/// component disconnects (`agerrorf("twopi: use of weight=0 …\n")`,
/// circle.c:331) — CONTINUE: rc 1 WITH the canon output.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn weight0_disconnect_canon() {
    assert_same(
        &["-Ktwopi", "-Tcanon"],
        "digraph { a -> b [weight=\"0\"] }\n",
    );
}

/// The weight gate is the EXACT STRING "0": "0.0" and "00" PASS the gate
/// (the BFS crosses them) — no error, a real layout.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn weight_gate_is_the_exact_string() {
    assert_same(&["-Ktwopi", "-Tcanon"], "digraph { a -> b [weight=0.0] }\n");
    assert_same(&["-Ktwopi", "-Tcanon"], "digraph { a -> b [weight=00] }\n");
}

/// The ranksep battery: the colon-list grammar (`0.5:1` → rings 0.5, 1.5 —
/// getRankseps, circle.c:258-287), declared-empty (every ring 0), and the
/// absent default (DEF_RANKSEP 1.0 per ring) — through -Tplain's radii.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn ranksep_colon_list_and_degenerate_forms() {
    assert_same(&["-Ktwopi", "-Tplain"], "digraph { ranksep=\"0.5:1\"; a -> b -> c }\n");
    assert_same(&["-Ktwopi", "-Tplain"], "digraph { ranksep=\"\"; a -> b -> c }\n");
    assert_same(&["-Ktwopi", "-Tplain"], "digraph { a -> b -> c }\n");
    assert_same(&["-Ktwopi", "-Tplain"], "digraph { ranksep=\"0\"; a -> b -> c }\n");
    assert_same(&["-Ktwopi", "-Tplain"], "digraph { ranksep=\"x\"; a -> b -> c }\n");
}

/// Ring theta/span + radius anchors: the span arithmetic (ratio × subtree
/// size, the precomputed-ratio order) pinned through -Tplain's polar
/// coordinates on a two-rank tree with asymmetric subtree sizes.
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

/// The root writeback on a multi-component graph: each component's local
/// root honored; the auto-chosen center of the FIRST component without a
/// root becomes THE root for the agcontains probes.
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

/// The weight-0 multi-component shape (the corpus seed's bytes): exactly
/// one of the three weight spellings disconnects its component — one error,
/// rc 1, the other two components laid out.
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

/// The polyOverlap kind gate (poly.c:140/:236, the W4 review follow-up):
/// `regular=true` on an ellipse flips the adjust poly to CIRCLE (the kind-2
/// distance test), while the default ellipse (kind 0) walks the 20-gon SAT
/// — the pair discriminates the two overlap predicates.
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

/// B1 (the W4 review):/// B1 (the W4 review): findRootNode HITTING on a multi-component graph —
/// the returned node must be a NodeId, not a member position (the ncc==1
/// gate never caught the confusion because position == NodeId there).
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

/// B3 (the W4 review): the makeSelfArcs CONCENTRATE arm collapses the chain
/// to its leader — one self arc, not three (neatosplines.c:209-214).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn concentrate_collapses_self_arc_chains() {
    assert_same(
        &["-Ktwopi", "-Tsvg"],
        "digraph { concentrate=true; a -> a; a -> a; a -> b; }\n",
    );
}

/// B4 (the W4 review): nodesep is POINTS-rounded — `ROUND(a*72)` =
/// `(int)(a*72 + 0.5)` (geom.h:62, arith.h:48), consumed as `int xstep`.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nodesep_is_points_rounded() {
    assert_same(
        &["-Ktwopi", "-Tsvg"],
        "digraph { nodesep=0.3; node [shape=point]; a -> a; a -> b; }\n",
    );
}

/// B5 (the W4 review): ranksep="nan" — C's `(d = strtod(...)) > 0` is FALSE
/// for NaN, so the loop stops and delx keeps 0 → every ring radius 0
/// (all nodes at the origin).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn ranksep_nan_collapses_the_rings() {
    assert_same(&["-Ktwopi", "-Tsvg"], "digraph { ranksep=\"nan\"; a -> b -> c }\n");
}

/// B6 (the W4 review): `size="1 , 2"` — sscanf's literal comma must match
/// the byte right after the first number's consumption (ledger #32a's
/// class); "1 , 2" fails the comma match → count 1 → BOTH axes pad with 1.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn size_comma_match_semantics() {
    assert_same(&["-Ktwopi", "-Tsvg"], "digraph { ratio=fill; size=\"1 , 2\"; a -> b }\n");
    assert_same(&["-Ktwopi", "-Tsvg"], "digraph { ratio=fill; size=\"1x,2\"; a -> b }\n");
    assert_same(&["-Ktwopi", "-Tsvg"], "digraph { ratio=fill; size=\"6,9\"; a -> b }\n");
}

/// The not-found root warning pair/// The not-found root warning pair: the newline-less
/// `specified root node "zz" was not found.` + the AGPREV continuation
/// `Using default calculation for root node\n` — one stderr line, and the
/// default calculation still writes the chosen center back.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn root_not_found_warning_pair() {
    assert_same(&["-Ktwopi", "-Tcanon"], "graph { root=\"zz\"; a -- b }\n");
}
