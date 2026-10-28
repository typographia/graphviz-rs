//! Live-oracle pins for the fdp engine (M2 W7) — the spec's pin map
//! (fdp.allium's Gates section): the empty-graph box (P1), the default
//! determinism (P2/P5), the clock corners as CANONIC/warning pins (P3/P4/P6,
//! never byte pins), the two-non-comparable-clusters error (P7), the pos
//! parse warning (P8), the prism degradation (P9), the two crash-for-crash
//! aborts (P10/P11, ref rc 134 vs port rc 101 per rulings R1/R2), the
//! cluster-edge round trip (P12), rankdir inertness (P13), the splines=""
//! drop (P14), the -L flag corners (P15), the K family, and the cluster
//! recursion.  Every byte expectation comes from the reference build
//! (`cross-validate/ref-root/bin/dot`, 16.1.0), NOT from the port; an
//! absent reference is a panic with instructions, never a skip.

use std::path::PathBuf;
use std::process::{Command, Stdio};

/// The reference binary, resolved under the repo root; PANICS when absent
/// (oracle-required gate, the twopi_c.rs pattern).
fn oracle() -> PathBuf {
    let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    path.push(".."); // cross-validate lives at the repo root, beside graphviz/
    path.push("cross-validate");
    path.push("ref-root");
    path.push("bin");
    path.push("dot");
    assert!(
        path.is_file(),
        "the fdp pins are oracle-required: reference binary {} not found \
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
/// signal-terminated child (SIGABRT → 134, the crash pins' oracle).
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

// ---------------------------------------------------------------------------
// 1. determinism + the empty-graph box (P1/P2/P5)
// ---------------------------------------------------------------------------

/// P1: `graph {}` — NO early return (the osage shape, not the circo
/// shape): the engine init runs and the finalCC empty arm produces the
/// 0.75x0.5 box (`-Tplain` → `graph 1 0.75 0.5`).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn p1_empty_graph_box() {
    let src = "graph {}\n";
    assert_same(&["-Kfdp", "-Tcanon"], src);
    assert_same(&["-Kfdp", "-Tplain"], src);
    let plain = String::from_utf8_lossy(&run_ref(&["-Kfdp", "-Tplain"], src.as_bytes()).stdout)
        .to_string();
    assert!(
        plain.starts_with("graph 1 0.75 0.5\n"),
        "the empty arm's box, got {plain:?}"
    );
}

/// P2: the default 4-node run is byte-identical across two reference runs
/// (srand48(1) is the only entropy) and against the port.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn p2_default_run_is_deterministic() {
    let src = "graph { a -- b; b -- c; c -- d; }\n";
    let r1 = run_ref(&["-Kfdp", "-Tplain"], src.as_bytes());
    let r2 = run_ref(&["-Kfdp", "-Tplain"], src.as_bytes());
    assert_eq!(r1.stdout, r2.stdout, "the reference diverges across runs");
    assert_same(&["-Kfdp", "-Tplain"], src);
    assert_same(&["-Kfdp", "-Tcanon"], src);
}

/// P5: start=123 is deterministic on both sides.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn p5_start_digit_is_deterministic() {
    let src = "graph { a -- b; a -- c; start=123 }\n";
    let r1 = run_ref(&["-Kfdp", "-Tplain"], src.as_bytes());
    let r2 = run_ref(&["-Kfdp", "-Tplain"], src.as_bytes());
    assert_eq!(r1.stdout, r2.stdout);
    assert_same(&["-Kfdp", "-Tplain"], src);
}

// ---------------------------------------------------------------------------
// 2. the clock corners (P3/P4/P6) — warning/canonical pins, NEVER bytes
// ---------------------------------------------------------------------------

/// P3: start=self warns and rc stays 0; the bytes are the CLOCK's (the run
/// diverges across seconds) — pin the warning + the exit code only.
#[test]
#[ignore = "oracle shape-pin; run in the wave gate (cargo test -- --ignored)"]
fn p3_start_self_warns() {
    let src = "graph { a -- b; start=self }\n";
    let theirs = run_ref(&["-Kfdp", "-Tplain"], src.as_bytes());
    let ours = run_mine(&["-Kfdp", "-Tplain"], src.as_bytes());
    assert_eq!(code(&theirs), 0);
    assert_eq!(code(&ours), 0);
    let ref_err = String::from_utf8_lossy(&theirs.stderr);
    let our_err = String::from_utf8_lossy(&ours.stderr);
    assert!(
        ref_err.contains("fdp does not support start=self - ignoring"),
        "ref stderr {ref_err:?}"
    );
    assert_eq!(
        ref_err, our_err,
        "the stderr (the warning) must match byte-for-byte"
    );
}

/// P4: start=regular is SILENT (no warning), rc 0.
#[test]
#[ignore = "oracle shape-pin; run in the wave gate (cargo test -- --ignored)"]
fn p4_start_regular_is_silent() {
    let src = "graph { a -- b; start=regular }\n";
    let theirs = run_ref(&["-Kfdp", "-Tplain"], src.as_bytes());
    let ours = run_mine(&["-Kfdp", "-Tplain"], src.as_bytes());
    assert_eq!(code(&theirs), 0);
    assert_eq!(code(&ours), 0);
    assert!(theirs.stderr.is_empty(), "ref stderr {:?}", theirs.stderr);
    assert_eq!(theirs.stderr, ours.stderr);
}

/// P6: start=random writes the ITOS'd seed back into the canon (the
/// rng-contract deviation shape); both sides write SOME integer and the
/// attribute spellings agree.
#[test]
#[ignore = "oracle shape-pin; run in the wave gate (cargo test -- --ignored)"]
fn p6_start_random_writeback() {
    let src = "graph { a -- b; start=random }\n";
    let theirs = run_ref(&["-Kfdp", "-Tcanon"], src.as_bytes());
    let ours = run_mine(&["-Kfdp", "-Tcanon"], src.as_bytes());
    assert_eq!(code(&theirs), code(&ours));
    let re = String::from_utf8_lossy(&theirs.stdout);
    let oe = String::from_utf8_lossy(&ours.stdout);
    let re_attr = re
        .lines()
        .find(|l| l.contains("start="))
        .expect("the ref writes start=<n>");
    let oe_attr = oe
        .lines()
        .find(|l| l.contains("start="))
        .expect("the port writes start=<n>");
    let digits = |s: &str| -> String {
        let v = s.split("start=").nth(1).unwrap_or("");
        let end = v.find(|c: char| !c.is_ascii_digit()).unwrap_or(v.len());
        v[..end].to_string()
    };
    let re_val = digits(re_attr);
    let oe_val = digits(oe_attr);
    assert!(
        !re_val.is_empty(),
        "ref start value {re_attr:?}"
    );
    assert!(
        !oe_val.is_empty(),
        "port start value {oe_attr:?}"
    );
}

// ---------------------------------------------------------------------------
// 3. the two-non-comparable-clusters error (P7)
// ---------------------------------------------------------------------------

/// P7: rc 1, the exact message, the canon STILL emitted, and no position
/// writes (the failed run's plain output is absent — the plain emitter
/// runs on the unplaced graph the same way the reference does).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn p7_two_non_comparable_clusters() {
    // the `subgraph` keyword is LOAD-BEARING: `cluster_1 { a }` declares a
    // NODE named cluster_1, not a cluster
    let src = "digraph { a -> b; subgraph cluster_1 { a } subgraph cluster_2 { a } }\n";
    let theirs = run_ref(&["-Kfdp", "-Tcanon"], src.as_bytes());
    let ours = run_mine(&["-Kfdp", "-Tcanon"], src.as_bytes());
    assert_eq!(code(&theirs), 1, "the agerr counter folds into the exit");
    assert_eq!(code(&ours), 1);
    let ref_err = String::from_utf8_lossy(&theirs.stderr);
    let our_err = String::from_utf8_lossy(&ours.stderr);
    assert!(
        ref_err.contains(
            "Error: node \"a\" is contained in two non-comparable clusters \"cluster_2\" and \"cluster_1\""
        ),
        "the exact message, got {ref_err:?}"
    );
    assert_eq!(ref_err, our_err);
    // P7: the canon STILL emits (the graph prints unchanged on both sides)
    assert_eq!(
        String::from_utf8_lossy(&theirs.stdout),
        String::from_utf8_lossy(&ours.stdout)
    );
    assert!(!String::from_utf8_lossy(&theirs.stdout).is_empty());
}

// ---------------------------------------------------------------------------
// 4. the pos/pin corners (P8, P9, the pin family)
// ---------------------------------------------------------------------------

/// P8: pos="1,xyz" — the RAW fprintf warning ("Warning: " prefix, not the
/// agerr machinery) and rc 0; the canon keeps the attr.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn p8_pos_parse_warning() {
    let src = "graph { a [pos=\"1,xyz\"] b; a -- b }\n";
    assert_same(&["-Kfdp", "-Tcanon"], src);
    let theirs = run_ref(&["-Kfdp", "-Tcanon"], src.as_bytes());
    let err = String::from_utf8_lossy(&theirs.stderr);
    assert!(
        err.contains("Warning: node a, position 1,xyz, expected two floats"),
        "got {err:?}"
    );
    assert_eq!(code(&theirs), 0);
}

/// P9: two coincident P_PIN nodes — the prism degradation warning
/// (adjust.c:826-829) and rc 0.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn p9_prism_degradation_warning() {
    let src = "graph { a [pos=\"0,0!\"] b [pos=\"0,0!\"] a -- b }\n";
    let theirs = run_ref(&["-Kfdp", "-Tplain"], src.as_bytes());
    let ours = run_mine(&["-Kfdp", "-Tplain"], src.as_bytes());
    assert_eq!(code(&theirs), 0);
    assert_eq!(code(&ours), 0);
    let ref_err = String::from_utf8_lossy(&theirs.stderr);
    assert!(
        ref_err.contains("Overlap value \"prism\" unsupported - ignored"),
        "got {ref_err:?}"
    );
    assert_eq!(ref_err, String::from_utf8_lossy(&ours.stderr));
}

/// pin= versus the trailing '!' — the same P_PIN on both sides (pin 7's
/// equivalence).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn pin_attr_and_bang_agree() {
    let bang = "graph { a [pos=\"1,1!\"] b [pos=\"2,2\"] a -- b }\n";
    let attr = "graph { a [pos=\"1,1\" pin=true] b [pos=\"2,2\"] a -- b }\n";
    assert_same(&["-Kfdp", "-Tcanon"], bang);
    assert_same(&["-Kfdp", "-Tcanon"], attr);
}

// ---------------------------------------------------------------------------
// 5. the crash-for-crash corners (P10/P11, rulings R1/R2)
// ---------------------------------------------------------------------------

/// P10 (ruling R1): the cluster-name collision — the reference LIVE
/// assert aborts (rc 134, `bitarray_get: Assertion 'index < self.size_bits'`,
/// comp.c:70-131 + util/bitarray.h:66); the port takes the loud named
/// abort (rc 101) citing both anchors.  TEST-ONLY: the reference's rc 134
/// + assert text is the missing byte oracle.  No golden.
#[test]
#[ignore = "oracle crash-shape pin; run in the wave gate (cargo test -- --ignored)"]
fn p10_name_collision_crash_pin() {
    let src = "graph { subgraph cluster_x { c } cluster_x; }\n";
    let theirs = run_ref(&["-Kfdp", "-Tcanon"], src.as_bytes());
    let ours = run_mine(&["-Kfdp", "-Tcanon"], src.as_bytes());
    // the reference: SIGABRT (rc 134), EMPTY stdout, the assert text
    assert_eq!(code(&theirs), 134, "the reference's SIGABRT");
    assert!(theirs.stdout.is_empty(), "no byte oracle exists");
    let ref_err = String::from_utf8_lossy(&theirs.stderr);
    assert!(
        ref_err.contains("bitarray_get: Assertion `index < self.size_bits"),
        "the live assert text, got {ref_err:?}"
    );
    // the port: the loud named abort (rc 101), empty stdout, both anchors
    assert_eq!(code(&ours), 101, "the sanctioned rc-101 abort, got {}", code(&ours));
    assert!(ours.stdout.is_empty(), "zero stdout on the abort");
    let our_err = String::from_utf8_lossy(&ours.stderr);
    assert!(
        our_err.contains("comp.c:70-131") && our_err.contains("bitarray.h:66"),
        "both C anchors on stderr, got {our_err:?}"
    );
}

/// P11 (ruling R2): the legit cluster edge under splines=compound — the
/// reference aborts on LIST_FRONT's bounds assert (rc 134, clusteredges.c:227
/// + util/list.c:211); the port takes the loud named abort (rc 101).
#[test]
#[ignore = "oracle crash-shape pin; run in the wave gate (cargo test -- --ignored)"]
fn p11_compound_ports_crash_pin() {
    // the multiedge shape: the equivalence class makes ED_count > 0, so
    // both sides take compoundEdges' routing arm and reach the empty
    // objectList (the single-edge spelling's ED_count stays 0 in the port
    // while the reference reads 1 — see the wave report's P11 note)
    let src = "graph { cluster_a -- x; cluster_a -- x; subgraph cluster_a { p; } splines=compound }\n";
    let theirs = run_ref(&["-Kfdp", "-Tcanon"], src.as_bytes());
    let ours = run_mine(&["-Kfdp", "-Tcanon"], src.as_bytes());
    assert_eq!(code(&theirs), 134, "the reference's SIGABRT");
    assert!(theirs.stdout.is_empty(), "no byte oracle exists");
    let ref_err = String::from_utf8_lossy(&theirs.stderr);
    assert!(
        ref_err.contains("gv_list_get_: Assertion `index < list.size"),
        "the live assert text, got {ref_err:?}"
    );
    assert_eq!(code(&ours), 101, "the sanctioned rc-101 abort");
    assert!(ours.stdout.is_empty(), "zero stdout on the abort");
    let our_err = String::from_utf8_lossy(&ours.stderr);
    assert!(
        our_err.contains("clusteredges.c:227") && our_err.contains("list.c:211"),
        "both C anchors on stderr, got {our_err:?}"
    );
}

// ---------------------------------------------------------------------------
// 6. the cluster recursion (P12, the coords attr, nesting)
// ---------------------------------------------------------------------------

/// P12: legit cluster edges — the canon is IDENTICAL to the input (the
/// `__%d:%s` stand-ins are undone at emit) and the engine's stderr is
/// clean.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn p12_cluster_edge_round_trip() {
    let src = "graph { cluster_a -- cluster_b; cluster_a -- x; subgraph cluster_a { p; q; } subgraph cluster_b { r; } }\n";
    // CANON only: the -Tdot bytes ride the position layer (the wave
    // report's malloc-order class)
    assert_same(&["-Kfdp", "-Tcanon"], src);
    let theirs = run_ref(&["-Kfdp", "-Tcanon"], src.as_bytes());
    assert!(theirs.stderr.is_empty(), "no rejection warnings");
}

/// the nested-cluster recursion (the expandCluster + ports path).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nested_cluster_recursion() {
    let src = "graph { subgraph cluster_outer { subgraph cluster_inner { p; q; p -- q; } r; r -- p; } b; cluster_outer -- b [len=1]; }\n";
    // CANON only (see multiedge_cluster_ports' note)
    assert_same(&["-Kfdp", "-Tcanon"], src);
}

/// the coords attr with '!' and '?' — chkPos's box pins (ChkPosRule).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn coords_box_pins() {
    let src = "graph { coords=\"0,0,4,4!\" subgraph cluster_a { p; q; p -- q; } }\n";
    assert_same(&["-Kfdp", "-Tcanon"], src);
    let src2 = "graph { coords=\"0,0,4,4?\" subgraph cluster_a { p; q; p -- q; } }\n";
    assert_same(&["-Kfdp", "-Tcanon"], src2);
}

// ---------------------------------------------------------------------------
// 7. the -L flag corners (P15 + pin 6)
// ---------------------------------------------------------------------------

/// P15: -Lbad is an unknown flag (warning, rc 0); -Lmabc is a bad value
/// (error + usage, rc 1).  The usage dump interpolates each binary's own
/// argv0, so the byte gate covers everything BEFORE it and the pin
/// asserts the message line + the exit code for the error arm.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn l_flag_corners() {
    assert_same(&["-Kfdp", "-Lbad", "-Tcanon"], "graph { a -- b }\n");
    let src = "graph { a -- b }\n";
    let theirs = run_ref(&["-Kfdp", "-Lmabc", "-Tcanon"], src.as_bytes());
    let ours = run_mine(&["-Kfdp", "-Lmabc", "-Tcanon"], src.as_bytes());
    assert_eq!(code(&theirs), 1, "the bad-value error folds into the exit");
    assert_eq!(code(&ours), 1);
    let ref_err = String::from_utf8_lossy(&theirs.stderr);
    let our_err = String::from_utf8_lossy(&ours.stderr);
    let first = |s: &str| s.lines().next().unwrap_or("").to_string();
    assert_eq!(
        first(&ref_err),
        first(&our_err),
        "the error line (the usage's argv0 is per-binary)"
    );
    assert!(our_err.contains("Usage:"), "the usage dump follows");
}

/// -Lg vs default: the pair enumeration differs — a distinct byte stream
/// (pin 6's byte gate).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn l_g_grid_off_differs() {
    let src = "graph { a -- b; b -- c; c -- a; d; }\n";
    let dflt = run_ref(&["-Kfdp", "-Tplain"], src.as_bytes()).stdout.clone();
    let nogrid = run_ref(&["-Kfdp", "-Lg", "-Tplain"], src.as_bytes()).stdout.clone();
    assert_ne!(dflt, nogrid, "the grid path's bytes differ from -Lg's");
    assert_same(&["-Kfdp", "-Lg", "-Tplain"], src);
}

/// -Ln100: the split at pass1 (tLayout 50, xLayout 50).  R3 rules NO pin
/// for -Ln > maxiters (the neither-arm garbage-in corner reads the
/// reference's UNINITIALIZED xparams->loopcnt stack slot — the port's
/// zero is the documented stand-in and the bytes cannot match).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn l_n_split_at_pass1() {
    let src = "graph { a -- b; b -- c; }\n";
    assert_same(&["-Kfdp", "-Ln100", "-Tplain"], src);
    assert_same(&["-Kfdp", "-Ln300", "-Tplain"], src);
}

// ---------------------------------------------------------------------------
// 8. the K family (pin 8)
// ---------------------------------------------------------------------------

/// K=1.0 with no len — every edge resolves to 1.0; len=-5 clamps to 0;
/// weight=-5 clamps to 0 (the inert edge).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn k_family_corners() {
    assert_same(
        &["-Kfdp", "-Tcanon"],
        "graph { K=1.0 a -- b; b -- c; }\n",
    );
    assert_same(
        &["-Kfdp", "-Tcanon"],
        "graph { a -- b [len=-5]; b -- c; }\n",
    );
    assert_same(
        &["-Kfdp", "-Tcanon"],
        "graph { a -- b [weight=-5]; b -- c; }\n",
    );
    assert_same(
        &["-Kfdp", "-Tcanon"],
        "graph { T0=0 a -- b; b -- c; }\n",
    );
}

// ---------------------------------------------------------------------------
// 9. rankdir inertness (P13) and splines="" (P14)
// ---------------------------------------------------------------------------

/// P13: rankdir=LR vs unset — IDENTICAL bytes (the plugin's flags 0 +
/// gv_postprocess(g, 0)).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn rankdir_is_inert() {
    let src = "graph { a -- b; b -- c; }\n";
    let plain = run_ref(&["-Kfdp", "-Tplain"], src.as_bytes()).stdout.clone();
    let lr = run_ref(&["-Kfdp", "-Tplain", "-Grankdir=LR"], src.as_bytes())
        .stdout
        .clone();
    assert_eq!(plain, lr, "rankdir must not move a byte under fdp");
    assert_same(&["-Kfdp", "-Tplain", "-Grankdir=LR"], src);
}

/// P14: splines="" — the plain emitter drops the edges (EDGE_TYPE_NONE
/// routes nothing and no ED_spl exists).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn splines_empty_drops_plain_edges() {
    let src = "graph { a -- b; splines=\"\" }\n";
    assert_same(&["-Kfdp", "-Tplain"], src);
    let plain = String::from_utf8_lossy(&run_ref(&["-Kfdp", "-Tplain"], src.as_bytes()).stdout)
        .to_string();
    assert!(
        !plain.contains("\nedge "),
        "the unrouted edges drop from plain, got {plain:?}"
    );
}

/// the splines spelling warning (the shared setEdgeType surface).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn splines_spelling_warning() {
    let src = "graph { a -- b; splines=xyz }\n";
    let theirs = run_ref(&["-Kfdp", "-Tplain"], src.as_bytes());
    let ours = run_mine(&["-Kfdp", "-Tplain"], src.as_bytes());
    assert_eq!(code(&theirs), code(&ours));
    let ref_err = String::from_utf8_lossy(&theirs.stderr);
    assert!(
        ref_err.contains("Unknown \"splines\" value"),
        "got {ref_err:?}"
    );
    assert_eq!(ref_err, String::from_utf8_lossy(&ours.stderr));
}

// ---------------------------------------------------------------------------
// 10. the overlap surface (the split parse; pin set 5)
// ---------------------------------------------------------------------------

/// overlap="0:true" — no overlap removal at all; overlap="true" — the
/// same (the mode-only spelling); the XLayoutGate's early return.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn overlap_spellings() {
    assert_same(
        &["-Kfdp", "-Tplain"],
        "graph { a -- b; b -- c; overlap=\"0:true\" }\n",
    );
    assert_same(
        &["-Kfdp", "-Tplain"],
        "graph { a -- b; b -- c; overlap=true }\n",
    );
}

/// the multiedge cluster ports (the genPorts pointer-order walk — the
/// port's NodeId stand-in for the C's address order on this shape).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn multiedge_cluster_ports() {
    let src = "graph { subgraph cluster_a { p; q; } subgraph cluster_b { r; s; } cluster_a -- cluster_b [len=1]; cluster_a -- cluster_b; p -- r; }\n";
    // CANON only: the plain bytes ride the position layer, whose
    // malloc-order dependence is the wave report's documented class
    assert_same(&["-Kfdp", "-Tcanon"], src);
}

/// The overlap surface's POLYGON ring: `makeAddPoly` reads
/// `poly->vertices[0..poly->sides]` (poly.c:153/:225) — ring 0 of the
/// periphery-major table, which carries an extra outline ring at
/// `sides * peripheries` whenever `penwidth > 0` (shapes.c:2168-2175).
/// Taking the whole vector turns the outline into 8 extra polygon sides
/// and inflates the voronoi bbox, moving every site.  Note the legacy
/// mapping `overlap=false` -> `adjustMode[1]` (adjust.c:775-790): in a
/// build without GTS+SFDP that is AM_VOR, so the voronoi adjust still
/// runs and this pin exercises it without an `overlap=voronoi` spelling.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn polygon_ring_zero_is_poly_sides() {
    for shape in ["octagon", "triangle", "hexagon", "diamond", "note"] {
        let src = format!("digraph G {{ graph [overlap=false]; a [shape={}]; b; a->b }}\n", shape);
        assert_same(&["-Kfdp", "-Tdot"], &src);
        assert_same(&["-Kfdp", "-Tplain"], &src);
    }
}

/// `ratio=<number>`: `setRatio` records the target in
/// `GD_drawing->ratio` (input.c:586-590) and `_neato_set_aspect`'s R_VALUE
/// arm divides the box by it (neatosplines.c:1062-1070).  Without the
/// value the arm bails and the layout keeps its natural aspect.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn numeric_ratio_scales_the_box() {
    let src = "graph G { graph [ratio=0.5]; a -- b; b -- c }\n";
    assert_same(&["-Kfdp", "-Tplain"], src);
    assert_same(&["-Kfdp", "-Tdot"], src);
    let plain = String::from_utf8_lossy(
        &run_ref(&["-Kfdp", "-Tplain"], src.as_bytes()).stdout,
    )
    .to_string();
    assert!(
        plain.starts_with("graph 1 3.6593 1.8296"),
        "the R_VALUE arm must stretch x to the target aspect, got {plain:?}"
    );
}
