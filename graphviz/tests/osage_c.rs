//! Live-oracle pins for the osage engine (M2 W3) — the 8 ratified corners
//! (osage.allium ruling 5) plus the engine-level byte surface.  Every byte
//! expectation comes from the reference build
//! (`cross-validate/ref-root/bin/dot`, 16.1.0), NOT from the port; a pin
//! that fails here is a port defect (or a probe drift — verify against the C
//! first, RULEBOOK §0.4).
//!
//! Oracle contract (RULEBOOK §7.6, the rng_c.rs pattern): the gates are
//! oracle-REQUIRED — an absent reference binary is a panic with
//! instructions, never a silent skip.
//!
//! Flag semantics note (osage.allium DiagnosticsInventory, args.c:92-95):
//! `-v` sets Verbose = 1 and `-v2` sets 2 — REPEATED `-vv` does NOT
//! increment; it parses as `-v` with a non-digit tail.  The osage Verbose>1
//! traces are the documented-unported stderr channel (outside the byte
//! gates), so no pin drives them.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const REF: &[&str] = &["cross-validate", "ref-root", "bin", "dot"];

/// The reference binary, resolved under the repo root; PANICS when absent
/// (oracle-required gate).
fn oracle() -> PathBuf {
    let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    path.push(".."); // cross-validate lives at the repo root, beside graphviz/
    for part in REF {
        path.push(part);
    }
    assert!(
        path.is_file(),
        "the osage pins are oracle-required: reference binary {} not found \
         (build it with `bash cross-validate/build-ref.sh`)",
        path.display()
    );
    path
}

fn run_ref(args: &[&str], stdin: &[u8]) -> std::process::Output {
    run_in(Command::new(oracle()), args, stdin)
}

fn run_mine(args: &[&str], stdin: &[u8]) -> std::process::Output {
    run_in(Command::new(env!("CARGO_BIN_EXE_dot")), args, stdin)
}

fn run_in(mut cmd: Command, args: &[&str], stdin: &[u8]) -> std::process::Output {
    use std::io::Write as _;
    cmd.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().expect("spawn");
    child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(stdin)
        .expect("write stdin");
    child.wait_with_output().expect("wait")
}

fn code(out: &std::process::Output) -> i32 {
    out.status.code().unwrap_or(-1)
}

/// Asserts the port's exit code, stdout AND stderr equal the reference's for
/// one (args, source) pair — the ε = 0 byte gate, stderr included.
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
// pin 1 (osage.allium PutRectsDispatchRule): packmode=aspect turns putRects
// NULL and osageinit.c:143-146 dereferences pts[i] UNCHECKED — the reference
// SIGSEGVs (rc 139, silent).  The port's intentional named abort (rc 101,
// zero stdout, the C anchors on stderr).
// ---------------------------------------------------------------------------

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn packmode_aspect_is_a_loud_defined_abort() {
    let src = "graph { a; b }\n";
    let theirs = run_ref(&["-Kosage", "-Tcanon", "-Gpackmode=aspect"], src.as_bytes());
    assert!(
        theirs.status.code().is_none(),
        "the reference must die on a SIGNAL (SIGSEGV, rc 139) — the missing byte oracle, got {}",
        theirs.status
    );
    assert!(
        theirs.stdout.is_empty(),
        "the reference's crash emits no stdout bytes"
    );
    let ours = run_mine(&["-Kosage", "-Tcanon", "-Gpackmode=aspect"], src.as_bytes());
    assert_eq!(code(&ours), 101, "the port aborts loudly (rc 101)");
    assert!(ours.stdout.is_empty(), "zero stdout on the abort");
    let err = String::from_utf8_lossy(&ours.stderr);
    assert!(
        err.contains("osageinit.c:143-146") && err.contains("pack.c:930-940"),
        "the abort names both C anchors: {err}"
    );
}

// ---------------------------------------------------------------------------
// pin 2 (DiagnosticsInventory / SortvAttrResolution): the sortv warning's
// format string has NO trailing newline (probe-pinned; the canon output
// continues on the same line).
// ---------------------------------------------------------------------------

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn sortv_warning_has_no_trailing_newline() {
    let src = "graph { a; b }";
    let theirs = run_ref(&["-Kosage", "-Tcanon", "-Gpackmode=array_u"], src.as_bytes());
    let ours = run_mine(&["-Kosage", "-Tcanon", "-Gpackmode=array_u"], src.as_bytes());
    assert_eq!(code(&theirs), code(&ours));
    assert_eq!(theirs.stdout, ours.stdout, "canon bytes");
    assert_eq!(theirs.stderr, ours.stderr, "warning bytes");
    let err = String::from_utf8_lossy(&theirs.stderr);
    assert!(
        err.starts_with("Warning: Graph %1 has array packing with user values but no \"sortv\" attributes are defined."),
        "the warning's exact bytes: {err:?}"
    );
    assert!(
        !err.contains("defined.\n"),
        "NO trailing newline — the canon output continues on the same line: {err:?}"
    );
    // and the canon stdout's first byte confirms the glue
    let out = String::from_utf8_lossy(&theirs.stdout);
    assert!(out.starts_with("graph {"), "canon follows on the same line");
}

// ---------------------------------------------------------------------------
// pin 3 (DualClaimCornerRule): a node listed by TWO sibling clusters is
// claimed by the first; the second lays out with an EMPTY gs — putRects'
// NULL is harmless, rootbb stays at the DBL_MAX extremes, the margin is
// absorbed (below the ulp), and the UR-LL subtraction overflows to
// (0,0)-(-inf,-inf).  Transcribed arithmetic only (ruling 3) — the byte
// surface is the canon + the node positions.
// ---------------------------------------------------------------------------

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn dual_claim_corner_is_transcribed_arithmetic() {
    let src = "graph { subgraph cluster_x { a } subgraph cluster_y { a } }\n";
    assert_same(&["-Kosage", "-Tcanon"], src);
    assert_same(&["-Kosage", "-Tsvg"], src);
    assert_same(&["-Kosage", "-Tdot"], src);
    assert_same(&["-Kosage", "-Tplain"], src);
}

// ---------------------------------------------------------------------------
// pin 4 (ElseBranchRule): splines="" resolves EDGETYPE_NONE — the else
// branch routes NOTHING (ED_spl stays NULL for every edge; canon identical
// to the splines-less run).
// ---------------------------------------------------------------------------

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn splines_empty_routes_nothing() {
    let src = "graph { splines=\"\"; a -- b; b -- c }\n";
    assert_same(&["-Kosage", "-Tcanon"], src);
    assert_same(&["-Kosage", "-Tsvg"], src);
    assert_same(&["-Kosage", "-Tdot"], src);
    assert_same(&["-Kosage", "-Tplain"], src);
    // identical to the splines-less run
    let theirs_noroute = run_ref(&["-Kosage", "-Tcanon"], b"graph { a -- b; b -- c }\n");
    let ours_noroute = run_mine(&["-Kosage", "-Tcanon"], b"graph { a -- b; b -- c }\n");
    assert_eq!(theirs_noroute.stdout, ours_noroute.stdout);
}

// ---------------------------------------------------------------------------
// pin 5 (SplineRoutingGate): the obstacle path's ALWAYS-ON margin-touch
// warning (neatosplines.c:625, %.02f of the esep 3.2) on the corpus's
// splines=true files, rc 0, straight-line fallback.
// ---------------------------------------------------------------------------

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn margin_touch_warning_is_always_on() {
    for f in ["cross-validate/corpus/ngk10_4.gv", "cross-validate/corpus/oldarrows.gv"] {
        let src = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(f),
        )
        .expect("corpus file");
        assert!(src.contains("splines=true"), "{f} drives the obstacle path");
        let theirs = run_ref(&["-Kosage", "-Tsvg"], src.as_bytes());
        let ours = run_mine(&["-Kosage", "-Tsvg"], src.as_bytes());
        assert_eq!(code(&theirs), 0);
        assert_eq!(code(&ours), 0);
        let err = String::from_utf8_lossy(&theirs.stderr);
        assert!(
            err.contains(
                "Warning: some nodes with margin (3.20,3.20) touch - falling back to straight line edges\n"
            ),
            "the exact always-on warning: {err:?}"
        );
        assert_eq!(theirs.stderr, ours.stderr, "{f} stderr");
        assert_eq!(theirs.stdout, ours.stdout, "{f} svg");
    }
}

// ---------------------------------------------------------------------------
// pin 6 (RatioBranchRule): ratio=2 scales y by desired/actual
// (_neato_set_aspect's R_VALUE arm) and the PS2INCH/72*72 round-trip is a
// byte-visible float law even when no scaling applies.
// ---------------------------------------------------------------------------

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn ratio_two_scales_y_through_the_round_trip() {
    let src = "graph { ratio=2; a; b }\n";
    assert_same(&["-Kosage", "-Tsvg"], src);
    assert_same(&["-Kosage", "-Tdot"], src);
    assert_same(&["-Kosage", "-Tplain"], src);
    assert_same(&["-Kosage", "-Tcanon"], src);
    // the ratio kinds that fall through (R_AUTO/R_COMPRESS) keep the
    // round-trip ulps
    for ratio in ["auto", "compress", "0.5", "fill"] {
        let src = format!("graph {{ ratio={ratio}; a; b }}\n");
        assert_same(&["-Kosage", "-Tsvg"], &src);
        assert_same(&["-Kosage", "-Tdot"], &src);
    }
}

// ---------------------------------------------------------------------------
// pin 7 (SortvAttrResolution + ArrayRectsContract): packmode=array_u orders
// the array by late_int'd sortv ascending (ucmpf, the unsigned comparator);
// ties keep creation order (the glibc-qsort contract).
// ---------------------------------------------------------------------------

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn sortv_u_orders_the_array() {
    let src = concat!(
        "graph { packmode=array_u;\n",
        " a [sortv=3]; b [sortv=1]; c [sortv=2]; d [sortv=1];\n",
        " a -- b; c -- d }\n"
    );
    assert_same(&["-Kosage", "-Tsvg"], src);
    assert_same(&["-Kosage", "-Tdot"], src);
    assert_same(&["-Kosage", "-Tplain"], src);
    // late_int's grammar: absent/empty/garbage/overflow → 0, negative → 0
    let src = concat!(
        "graph { packmode=array_u;\n",
        " a [sortv=-5]; b [sortv=abc]; c [sortv=99999999999]; d;\n",
        " e [sortv=\" 2\"]; a -- b; c -- d; d -- e }\n"
    );
    assert_same(&["-Kosage", "-Tsvg"], src);
    assert_same(&["-Kosage", "-Tdot"], src);
}

// ---------------------------------------------------------------------------
// pin 8 (EmptyLevelDefaultBox): a node-less, cluster-less, label-less level
// gets the DFLT_SZ 18x18 box (osageinit.c:91-94 — NOT patchwork's 1.0) and
// returns before any packing.
// ---------------------------------------------------------------------------

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn zero_node_cluster_gets_the_18pt_box() {
    let src = "graph { subgraph cluster_e {} z }\n";
    assert_same(&["-Kosage", "-Tcanon"], src);
    assert_same(&["-Kosage", "-Tsvg"], src);
    assert_same(&["-Kosage", "-Tdot"], src);
    assert_same(&["-Kosage", "-Tplain"], src);
    // the cluster's 18pt box: the -Tdot attach prints the cluster bb — the
    // 18x18 box grown by the level's 4pt margin on every side
    // (MarginBorderRule: margin = pinfo.margin / 2.0 = 2 → 14..22? no: the
    // cluster level's margin IS 2, so 18-2*2 = 14... the attach shows
    // 58,9,76,27 = an 18x18 box CENTERED in the root frame — LL=(58,9)
    // = translate(rootbb.LL) with the margin inside)
    let theirs = run_ref(&["-Kosage", "-Tdot"], src.as_bytes());
    let text = String::from_utf8_lossy(&theirs.stdout);
    assert!(
        text.contains("bb=\"58,9,76,27\""),
        "the 18x18 empty-level box in the cluster attach: {text}"
    );
}

// ---------------------------------------------------------------------------
// the rest of the ratified byte surface: the engine-level invariants the
// spec pins beyond the 8 corners — splines=ortho's REAL routes (ruling 1:
// the router is W3's), cluster labels/borders, record shapes, rankdir
// inertness, self-arcs and multiedge fans.
// ---------------------------------------------------------------------------

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn splines_ortho_routes_for_real() {
    let src = "graph { splines=ortho; a; b; c; a -- b; b -- c; a -- c }\n";
    for fmt in ["-Tsvg", "-Tcanon", "-Tdot", "-Tplain"] {
        assert_same(&["-Kosage", fmt], src);
    }
    // a single isolated node under ortho (the maze with one gcell, no edges)
    let src = "graph { splines=ortho; a }\n";
    for fmt in ["-Tsvg", "-Tcanon", "-Tplain"] {
        assert_same(&["-Kosage", fmt], src);
    }
    // CRAFTED self-loop pins: a real `a--a` edge takes addLoop's arm
    // (ortho.c:417-435 — the dn/sn source pair plus the two side edges).
    // The second input is the recorded Oset-corruption repro (the B1 fix
    // round): pre-fix this aborted in chanSearch, the reference routes it.
    let src = "graph { splines=ortho; a -- a }\n";
    for fmt in ["-Tsvg", "-Tcanon", "-Tplain"] {
        assert_same(&["-Kosage", fmt], src);
    }
    let src = "graph { splines=ortho; a; b; c; a -- a; b -- b; a -- b; b -- c; c -- c }\n";
    for fmt in ["-Tsvg", "-Tcanon", "-Tplain"] {
        assert_same(&["-Kosage", fmt], src);
    }
    // the directed tie-order repro (the B2 fix round): equal-length edges
    // whose es order comes from the node-major walk, not creation order
    let src = "digraph { splines=ortho; a -> b; b -> c; c -> a; a -> c; b -> a [taillabel=t] }\n";
    for fmt in ["-Tsvg", "-Tcanon", "-Tplain"] {
        assert_same(&["-Kosage", fmt], src);
    }
    // the curved triangle (the B4 fix round): the a--c bend rides the
    // shortest-cycle centroid
    let src = "graph { splines=curved; a; b; c; a -- b; b -- c; a -- c }\n";
    for fmt in ["-Tsvg", "-Tcanon", "-Tplain"] {
        assert_same(&["-Kosage", fmt], src);
    }
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn cluster_labels_and_borders_byte_match() {
    let src = concat!(
        "graph { label=\"G\";\n",
        " subgraph cluster_c { label=\"C\"; a; b }\n",
        " c -- d }\n"
    );
    for fmt in ["-Tsvg", "-Tcanon", "-Tdot", "-Tplain"] {
        assert_same(&["-Kosage", fmt], src);
    }
    // the cluster arm's labelloc=labeljust bits
    let src = concat!(
        "graph { subgraph cluster_c { label=\"C\"; labelloc=b; labeljust=r; a; b }\n",
        " c -- d }\n"
    );
    assert_same(&["-Kosage", "-Tsvg"], src);
    assert_same(&["-Kosage", "-Tdot"], src);
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn record_shapes_and_multiedge_fans_byte_match() {
    let src = concat!(
        "graph { node [shape=record];\n",
        " a [label=\"<f0>name|<f1>decl\"]; b [label=\"x|y\"]; a -- b }\n"
    );
    for fmt in ["-Tsvg", "-Tcanon", "-Tdot"] {
        assert_same(&["-Kosage", fmt], src);
    }
    // the equivalence-class fan (equivEdge + makeStraightEdges' fan)
    let src = "graph { a -- b; a -- b; a -- b; b -- a }\n";
    for fmt in ["-Tsvg", "-Tdot", "-Tplain"] {
        assert_same(&["-Kosage", fmt], src);
    }
    // engine self-arcs (makeSelfArcs + the shared makeSelfEdge family)
    let src = "graph { a; a }\n";
    for fmt in ["-Tsvg", "-Tdot", "-Tplain"] {
        assert_same(&["-Kosage", fmt], src);
    }
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn rankdir_is_inert_and_no_model_write_happens() {
    // use_rankdir is false (the plugin row's flags are 0): the drawing is
    // NOT rotated, and canon under osage is the input canon + the M0 label
    // default (NoModelAttrWrites)
    for rd in ["LR", "RL", "BT"] {
        let src = format!("graph {{ rankdir={rd}; a -- b; c }}\n");
        assert_same(&["-Kosage", "-Tsvg"], &src);
        assert_same(&["-Kosage", "-Tdot"], &src);
        assert_same(&["-Kosage", "-Tplain"], &src);
    }
    let src = "digraph { a -> b [shape=box]; subgraph cluster_c { c } }\n";
    assert_same(&["-Kosage", "-Tcanon"], src);
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn label_positioning_matches_the_reference() {
    // the addXLabels driver: edge labels positioned around the placed
    // objects (the out_seq walk order + the Hilbert scan)
    let src = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("cross-validate/corpus/states.gv"),
    )
    .expect("corpus file");
    for fmt in ["-Tsvg", "-Tplain"] {
        assert_same(&["-Kosage", fmt], &src);
    }
    let src = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("cross-validate/corpus/arrows.gv"),
    )
    .expect("corpus file");
    assert_same(&["-Kosage", "-Tsvg"], &src);
}

/// `record_inside` grows the root field's box by `penwidth/2` on all four
/// sides (shapes.c:3776-3787) and `shape_clip` binary-searches against it
/// (splines.c:160-210), so the penwidth moves the edge endpoints AND the node
/// spacing.  The osage clip read a hardcoded 1.0 before this pin.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn record_penwidth_grows_the_clip_box() {
    for pw in ["0.5", "1", "1.5", "2", "2.6", "4"] {
        let src = format!(
            "digraph G {{ n1 [shape=record,penwidth={pw}]; n0; n2; n1 -> n0; n1 -> n2 }}\n"
        );
        assert_same(&["-Kosage", "-Tplain"], &src);
        assert_same(&["-Kosage", "-Tdot"], &src);
    }
    // the poly ring table reads the same live attribute
    for pw in ["0", "2.5"] {
        let src = format!("digraph G {{ n1 [shape=octagon,penwidth={pw}]; n0; n1 -> n0 }}\n");
        assert_same(&["-Kosage", "-Tplain"], &src);
    }
}
