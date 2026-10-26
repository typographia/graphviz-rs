//! The W5 oracle pins — neato.allium's GATES pin map (the 10 sets), each a
//! live byte-compare against the reference build at test time (the
//! ta_fix_c convention: no committed goldens, RULEBOOK §7.6 panic when the
//! oracle is absent).
//!
//! Two surfaces ride the pins, as SEPARATE tests so the passing surface is
//! visible: `-Tcanon` (the model mutations — the -x deletions, the z
//! writeback, the boundary aborts, the diagnostics) and `-Tsvg` (the placed
//! geometry — the solver bytes' public surface).  The svg halves are the
//! W5 svg increment's proof; until that increment lands they fail loudly in
//! the --ignored sweep, which is the honest shape (a pin that cannot pass
//! silently is a fake gate).
//!
//! RNG corners: `start=random` (the clock corner) pins the WARNING/writeback
//! SHAPE only — never bytes (the reference writes time(NULL) into `start`).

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

/// The reference `dot`.  Panics when absent (RULEBOOK §7.6).
fn oracle() -> PathBuf {
    under_cross_validate(&["ref-root", "bin", "dot"]).expect(
        "the reference dot is required for the W5 pins \
         (cross-validate/ref-root/bin/dot absent)",
    )
}

struct Run {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    code: Option<i32>,
}

fn run(exe: &Path, args: &[&str], src: &str) -> Run {
    let mut child = Command::new(exe)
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
    Run { stdout: out.stdout, stderr: out.stderr, code: out.status.code() }
}

/// The pin: our bytes/rc equal the oracle's for `src` under the neato
/// engine + `format`.
fn pin_fmt(format: &str, src: &str) {
    let label = format!("-Kneato {format} {src:?}");
    let expected = run(&oracle(), &["-Kneato", format], src);
    let got = run(env!("CARGO_BIN_EXE_dot").as_ref(), &["-Kneato", format], src);
    assert_eq!(
        got.code, expected.code,
        "exit code diverges from the oracle for {label} (stderr: {} vs {})",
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

fn pin_args(args: &[&str], src: &str) {
    let label = format!("-Kneato -Tcanon {args:?} {src:?}");
    let mut full: Vec<&str> = vec!["-Kneato", "-Tcanon"];
    full.extend_from_slice(args);
    let expected = run(&oracle(), &full, src);
    let got = run(env!("CARGO_BIN_EXE_dot").as_ref(), &full, src);
    assert_eq!(
        got.code, expected.code,
        "exit code diverges from the oracle for {label} (stderr: {} vs {})",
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

/// The canon-surface pin (model mutations + diagnostics + rc).
fn pin(src: &str) {
    pin_fmt("-Tcanon", src);
}

/// The placed-geometry pin (the solver bytes' public surface).
fn pin_svg(src: &str) {
    pin_fmt("-Tsvg", src);
}

// ---------------------------------------------------------------------------
// PIN 1 — maxiter/epsilon plumbing
// ---------------------------------------------------------------------------

/// The canon-visible half: `maxiter=banana` (atoi → 0, legal) and the
/// epsilon plumbing leave no diagnostic trace; the bytes still match.
#[test]
#[ignore = "oracle byte-pin (canon surface)"]
fn pin1_maxiter_epsilon_canon() {
    pin("graph{ a -- b; b -- c; maxiter=0 }");
    pin("graph{ a -- b; b -- c; maxiter=1 }");
    pin("graph{ a -- b; b -- c; maxiter=banana }");
    pin("graph{ a -- b; b -- c; epsilon=0.5 }");
}

/// The solver bytes: maxiter=0 (initLayout values, no CG), maxiter=1, the
/// epsilon override, and the per-mode defaults.
#[test]
#[ignore = "oracle byte-pin (svg surface, svg_pending)"]
fn pin1_maxiter_epsilon_svg() {
    pin_svg("graph{ a -- b; b -- c; maxiter=0 }");
    pin_svg("graph{ a -- b; b -- c; maxiter=1 }");
    pin_svg("graph{ a -- b; b -- c; epsilon=0.5 }");
    pin_svg("graph{ a -- b; b -- c; mode=sgd; maxiter=3 }");
    pin_svg("graph{ a -- b; b -- c; mode=KK; maxiter=2 }");
}

// ---------------------------------------------------------------------------
// PIN 2 — the start corners
// ---------------------------------------------------------------------------

/// default (no start attr); start=self (the once-warning under KK); the
/// pos-ignored warning.  Canon bytes + diagnostics.
#[test]
#[ignore = "oracle byte-pin (canon surface)"]
fn pin2_start_canon() {
    pin("graph{ a -- b; b -- c; }");
    pin("graph{ a -- b; mode=KK; start=self }");
    // the pos-ignored warning: N_pos declared + init != INIT_RANDOM
    pin("graph{ a [pos=\"1,1\"]; b [pos=\"2,2\"]; a -- b; start=self }");
    pin("graph{ a [pos=\"1,1!\"]; b [pos=\"2,2!\"]; a -- b; }");
}

/// start=12345 (deterministic seeded random), start=self (the smart
/// path), start=regular (the circle + P_SET + the KK early return).
#[test]
#[ignore = "oracle byte-pin (svg surface, svg_pending)"]
fn pin2_start_svg() {
    pin_svg("graph{ a -- b; b -- c; }");
    pin_svg("graph{ a -- b; b -- c; start=12345 }");
    pin_svg("graph{ a -- b; b -- c; start=self }");
    pin_svg("graph{ a -- b; b -- c; start=regular }");
    pin_svg("graph{ a -- b; mode=KK; start=self }");
    pin_svg("graph{ a -- b; mode=KK; start=regular }");
}

/// The clock corner's SHAPE: `start=random` writes a decimal back into
/// `start` in both; the port's deterministic writeback (0) is the
/// documented deviation — the digits themselves are never byte-pinned.
#[test]
#[ignore = "oracle shape-pin"]
fn pin2_start_clock_corner_shape() {
    let expected = run(&oracle(), &["-Kneato", "-Tcanon"], "graph{ a -- b; start=random }");
    let got = run(
        env!("CARGO_BIN_EXE_dot").as_ref(),
        &["-Kneato", "-Tcanon"],
        "graph{ a -- b; start=random }",
    );
    assert_eq!(got.code, expected.code);
    let got_s = String::from_utf8_lossy(&got.stdout);
    let exp_s = String::from_utf8_lossy(&expected.stdout);
    // the writeback landed as a start=<digits> graph attr in both (canon
    // prints the numeric value unquoted); both write the epoch-shape
    // decimal (the port reads the real clock per the B5 ruling — the
    // digits themselves are never byte-pinned)
    let seed_of = |s: &str| -> Option<String> {
        s.split("start=").nth(1).map(|rest| {
            rest.chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
        })
    };
    let got_seed = seed_of(&got_s).unwrap_or_default();
    assert!(
        !got_seed.is_empty() && got_seed.bytes().all(|b| b.is_ascii_digit()),
        "port: {got_s}"
    );
    let digits = seed_of(&exp_s).unwrap_or_default();
    assert!(
        !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()),
        "reference writeback is not a decimal: {digits}"
    );
    // the shape around the writeback is identical: every digit run in the
    // tiny outputs is seed digits — collapse them and compare
    let norm = |s: &str| {
        s.split(|c: char| c.is_ascii_digit())
            .collect::<Vec<_>>()
            .join("N")
    };
    assert_eq!(norm(&got_s), norm(&exp_s), "the writeback's shape diverges");
}

// ---------------------------------------------------------------------------
// PIN 3 — the model corners
// ---------------------------------------------------------------------------

/// mds without len (the two-line revert pair), the unknown-model warning,
/// the sgd revert pairs, the KK circuit fallback trio.
#[test]
#[ignore = "oracle byte-pin (canon surface)"]
fn pin3_model_canon() {
    pin("graph{ a -- b; b -- c; model=mds }");
    pin("graph{ a -- b; model=banana }");
    pin("graph{ a -- b; c -- d; model=circuit }");
    pin("graph{ a -- b; b -- c; mode=sgd; model=circuit }");
    pin("graph{ a -- b; b -- c; mode=sgd; model=mds }");
}

/// the model tables' solver bytes.
#[test]
#[ignore = "oracle byte-pin (svg surface, svg_pending)"]
fn pin3_model_svg() {
    pin_svg("graph{ a -- b; b -- c; model=mds; edge [len=2] }");
    pin_svg("graph{ a -- b; b -- c; model=subset }");
    pin_svg("graph{ a -- b; b -- c; model=circuit }");
    pin_svg("graph{ a -- b; c -- d; model=circuit }");
    pin_svg("graph{ a -- b; b -- c; model=shortpath }");
}

// ---------------------------------------------------------------------------
// PIN 4 — the mode corners
// ---------------------------------------------------------------------------

/// the KK multi-CC no-pack corner's canon bytes, the sgd canon, the
/// illegal-mode warning.
#[test]
#[ignore = "oracle byte-pin (canon surface)"]
fn pin4_mode_canon() {
    // the KK multi-CC no-pack corner: two components, no pack attrs —
    // PackModeRule keeps Pack < 0 (MODE_KK == 0 is falsy), one unit
    pin("graph{ a -- b; c -- d; mode=KK }");
    pin("graph{ a -- b; c -- d; }");
    pin("graph{ a -- b; b -- c; mode=sgd }");
    pin("graph{ a -- b; mode=bogus }");
}

/// the solver bytes per mode.
#[test]
#[ignore = "oracle byte-pin (svg surface, svg_pending)"]
fn pin4_mode_svg() {
    pin_svg("graph{ a -- b; c -- d; mode=KK }");
    pin_svg("graph{ a -- b; c -- d; }");
    pin_svg("graph{ a -- b; b -- c; mode=sgd }");
    pin_svg("graph{ a -- b; b -- c; mode=sgd; model=subset }");
    pin_svg("graph{ a -- b; b -- c; mode=major }");
}

// ---------------------------------------------------------------------------
// PIN 5 — stresswt
// ---------------------------------------------------------------------------

/// 0/-3/garbage: the clamp + the always-on warning.
#[test]
#[ignore = "oracle byte-pin (canon surface)"]
fn pin5_stresswt_canon() {
    pin("graph{ a -- b; b -- c; stresswt=banana }");
    pin("graph{ a -- b; b -- c; stresswt=-3 }");
    pin("graph{ a -- b; b -- c; stresswt=0 }");
}

/// stresswt=1 vs 2 (different lap exponents → different bytes).
#[test]
#[ignore = "oracle byte-pin (svg surface, svg_pending)"]
fn pin5_stresswt_svg() {
    pin_svg("graph{ a -- b; b -- c; stresswt=1 }");
    pin_svg("graph{ a -- b; b -- c; stresswt=2 }");
}

// ---------------------------------------------------------------------------
// PIN 6 — the -x deletion canon
// ---------------------------------------------------------------------------

/// -x deletes singletons and trees FROM THE ROOT GRAPH — a canon-visible
/// model mutation.
#[test]
#[ignore = "oracle byte-pin (canon surface)"]
fn pin6_reduce_deletions() {
    pin_args(&["-x"], "graph{ a; b -- c; d -- e; d -- f; }");
    pin_args(&[], "graph{ a; b -- c; d -- e; d -- f; }");
    pin_args(&["-x"], "graph{ a -- b; b -- c; c -- d; }");
    pin_args(&["-x"], "graph{ a -- b; b -- c; c -- d; a -- a }");
}

// ---------------------------------------------------------------------------
// PIN 7 — the dim corners
// ---------------------------------------------------------------------------

/// dim=3 + a declared z (the addZ writeback — canon-visible through the
/// ENGINE), the dimen floor.
#[test]
#[ignore = "oracle byte-pin (canon surface)"]
fn pin7_dim_canon() {
    pin("graph{ a [pos=\"1,1\", z=5]; b [pos=\"2,2\"]; a -- b; dimen=3 }");
    pin("graph{ a -- b; dimen=1 }");
    pin("graph{ a [pos=\"1,1\", z=7]; b [pos=\"2,2\", z=1]; a -- b; dim=3 }");
}

/// dim=3 without z (the jitter draws), the dim/dimen mismatch.
#[test]
#[ignore = "oracle byte-pin (svg surface, svg_pending)"]
fn pin7_dim_svg() {
    pin_svg("graph{ a [pos=\"1,1\", z=5]; b [pos=\"2,2\"]; a -- b; dimen=3 }");
    pin_svg("graph{ a [pos=\"1,1\"]; b [pos=\"2,2\"]; a -- b; dimen=3 }");
    pin_svg("graph{ a [pos=\"1,1\"]; b [pos=\"2,2\"]; a -- b; dim=3 }");
    pin_svg("graph{ a [pos=\"1,1\"]; b [pos=\"2,2\"]; a -- b; dimen=3; dim=2 }");
}

// ---------------------------------------------------------------------------
// PIN 8 — the pack path
// ---------------------------------------------------------------------------

/// the cluster subgraph on the pack path (AddClusterRule's do_graph_label +
/// compute_bb trace) and the canon bytes of the packed runs.
#[test]
#[ignore = "oracle byte-pin (canon surface)"]
fn pin8_pack_canon() {
    pin("graph{ a -- b; c -- d; }");
    pin("graph{ a -- b; c -- d; subgraph cluster_x { a; c } }");
    pin("graph{ a -- b; c -- d; packmode=node }");
    pin("graph{ a -- b; c -- d; pack=t }");
}

/// the pack path's solver bytes (the packing geometry), the pinned node.
#[test]
#[ignore = "oracle byte-pin (svg surface, svg_pending)"]
fn pin8_pack_svg() {
    pin_svg("graph{ a -- b; c -- d; }");
    pin_svg("graph{ a -- b; c -- d; packmode=node }");
    pin_svg("graph{ a -- b; c -- d; pack=true }");
    pin_svg("graph{ a -- b; c -- d; pack=4 }");
    pin_svg("graph{ a -- b; c -- d; pack=t }");
    // the pinned node: bp[0] = true — the pinned component does not move
    pin_svg("graph{ a -- b; c -- d; a [pos=\"1,1!\"] }");
    pin_svg("graph{ a -- b; c -- d; a [pos=\"1,1\", pin=true] }");
    pin_svg("graph{ a -- b; c -- d; subgraph cluster_x { a; c } }");
    pin_svg("graph{ a -- b; c -- d; e -- f }");
}

// ---------------------------------------------------------------------------
// PIN 9 — the boundary pins
// ---------------------------------------------------------------------------

/// mode=hier now RUNS (the HIER-MODE wave: the DIGCOLA chain is ported and
/// byte-identical, see `tests/neato_hier_c.rs`); `mode=ipsep` is still the
/// DEV-009 boundary abort (anchor text, rc 1, zero stdout) while the
/// reference RUNS the W5b solver (rc 0) — the oracle leg asserts the
/// reference's success so the deviation stays loud, never silent.  The W1
/// rulings 6/6b re-pinned through the live engine.
#[test]
#[ignore = "oracle byte-pin (canon surface)"]
fn pin9_boundaries_canon() {
    {
        let src = "graph{ a -- b; b -- c; mode=hier }";
        let expected = run(&oracle(), &["-Kneato", "-Tcanon"], src);
        assert_eq!(expected.code, Some(0), "the reference runs mode=hier");
        let got = run(env!("CARGO_BIN_EXE_dot").as_ref(), &["-Kneato", "-Tcanon"], src);
        assert_eq!(got.code, Some(0), "the port runs mode=hier");
        assert_eq!(
            String::from_utf8_lossy(&got.stdout),
            String::from_utf8_lossy(&expected.stdout),
            "mode=hier canon bytes"
        );
        assert_eq!(
            String::from_utf8_lossy(&got.stderr),
            String::from_utf8_lossy(&expected.stderr),
            "mode=hier stderr"
        );
    }
    {
        // IPSEPCOLA landed with the ipsep wave: mode=ipsep now runs and
        // matches the reference byte-for-byte on the canon surface.
        let src = "graph{ a -- b; b -- c; mode=ipsep }";
        let expected = run(&oracle(), &["-Kneato", "-Tcanon"], src);
        assert_eq!(expected.code, Some(0), "the reference runs mode=ipsep");
        let got = run(env!("CARGO_BIN_EXE_dot").as_ref(), &["-Kneato", "-Tcanon"], src);
        assert_eq!(got.code, Some(0), "the port runs mode=ipsep");
        assert_eq!(
            String::from_utf8_lossy(&got.stdout),
            String::from_utf8_lossy(&expected.stdout),
            "mode=ipsep canon bytes"
        );
        assert_eq!(
            String::from_utf8_lossy(&got.stderr),
            String::from_utf8_lossy(&expected.stderr),
            "mode=ipsep stderr"
        );
    }
    // W1 ruling 6's cAdjust arm landed with W5c's constraint solver:
    // `overlap=ortho` now runs in the port and matches the reference
    // byte-for-byte on the canon surface.
    {
        let src = "graph{ a [pos=\"0,0!\"]; b [pos=\"1,1\"]; a -- b; overlap=ortho }";
        let expected = run(&oracle(), &["-Kneato", "-Tcanon"], src);
        assert_eq!(expected.code, Some(0), "the reference runs cAdjust");
        let got = run(
            env!("CARGO_BIN_EXE_dot").as_ref(),
            &["-Kneato", "-Tcanon"],
            src,
        );
        assert_eq!(got.code, Some(0), "the port runs cAdjust");
        assert_eq!(
            String::from_utf8_lossy(&got.stdout),
            String::from_utf8_lossy(&expected.stdout),
            "overlap=ortho"
        );
    }
    // W1 ruling 6b's `overlap=vpsc` arm landed with the VPSC block solver
    // (`layout/neato/vpsc.rs`): the port runs vpscAdjust and matches the
    // reference byte-for-byte on the canon surface.
    {
        let src = "graph{ a [pos=\"0,0!\"]; b [pos=\"1,1\"]; a -- b; overlap=vpsc }";
        let expected = run(&oracle(), &["-Kneato", "-Tcanon"], src);
        assert_eq!(expected.code, Some(0), "the reference runs vpscAdjust");
        let got = run(
            env!("CARGO_BIN_EXE_dot").as_ref(),
            &["-Kneato", "-Tcanon"],
            src,
        );
        assert_eq!(got.code, Some(0), "the port runs vpscAdjust");
        assert_eq!(
            String::from_utf8_lossy(&got.stdout),
            String::from_utf8_lossy(&expected.stdout),
            "overlap=vpsc"
        );
    }
    // AM_IPSEP alone still renders (the faithful no-solver arm)
    pin("graph{ a [pos=\"0,0!\"]; b [pos=\"1,1\"]; a -- b; overlap=ipsep }");
}

/// the AM_IPSEP no-solver arm's render bytes.
#[test]
#[ignore = "oracle byte-pin (svg surface, svg_pending)"]
fn pin9_boundaries_svg() {
    pin_svg("graph{ a [pos=\"0,0!\"]; b [pos=\"1,1\"]; a -- b; overlap=ipsep }");
}

// ---------------------------------------------------------------------------
// PIN 10 — seps/scale/normalize through the engine
// ---------------------------------------------------------------------------

/// the landed adjust family's diagnostics + canon bytes on a positioned
/// graph; notranslate's canon shape.
#[test]
#[ignore = "oracle byte-pin (canon surface)"]
fn pin10_adjust_canon() {
    pin("graph{ a [pos=\"0,0!\"]; b [pos=\"1,1\"]; a -- b; normalize=0 }");
    pin("graph{ a [pos=\"0,0!\"]; b [pos=\"1,1\"]; a -- b; overlap=false }");
    pin("graph{ a [pos=\"0,0!\"]; b [pos=\"1,1\"]; a -- b; overlap=true }");
    pin("graph{ a [pos=\"0,0!\"]; b [pos=\"1,1\"]; a -- b; overlap=scale }");
    pin("graph{ a [pos=\"0,0!\"]; b [pos=\"1,1\"]; a -- b; overlap=oscale; sep=\"4\" }");
    pin("graph{ a -- b; b -- c; notranslate=true }");
}

/// normalize/scale/sep/overlap's movement bytes.
#[test]
#[ignore = "oracle byte-pin (svg surface, svg_pending)"]
fn pin10_adjust_svg() {
    pin_svg("graph{ a [pos=\"0,0!\"]; b [pos=\"1,1\"]; a -- b; normalize=17 }");
    pin_svg("graph{ a [pos=\"0,0!\"]; b [pos=\"1,1\"]; a -- b; scale=2 }");
    pin_svg("graph{ a [pos=\"0,0!\"]; b [pos=\"1,1\"]; a -- b; sep=\"0.2\" }");
    pin_svg("graph{ a [pos=\"0,0!\"]; b [pos=\"1,1\"]; a -- b; overlap=true }");
    pin_svg("graph{ a [pos=\"0,0!\"]; b [pos=\"1,1\"]; a -- b; overlap=false }");
    pin_svg("graph{ a [pos=\"0,0!\"]; b [pos=\"1,1\"]; a -- b; overlap=oscale; sep=\"4\" }");
    pin_svg("graph{ a -- b; b -- c; notranslate=true }");
}

/// The pccomps pinned-component split (isPinned, macros.h:17 —
/// `ND_pinned == P_PIN`, *not* hasPos): with one `!` node, every plain-`pos`
/// (P_SET) node without an edge path to it forms its own component, so the
/// graph splits into 1-node ccs whose neatoLayout/removeOverlapWith both
/// early-return (normalize NEVER applies) and the pack places them — the
/// seed distance is unobservable.  An edge from the pinned node pulls the
/// P_SET node back into one component (the solver + normalize flow).
#[test]
#[ignore = "oracle byte-pin (svg surface, svg_pending)"]
fn pin11_pinned_split_svg() {
    pin_svg("graph{ a [pos=\"0,0!\"]; b [pos=\"3,1\"]; normalize=17 }");
    pin_svg("graph{ a [pos=\"0,0!\"]; b [pos=\"3,1\"]; normalize=-95.5 }");
    pin_svg("graph{ a [pos=\"0,0\"]; b [pos=\"3,1\"]; normalize=17 }");
    pin_svg("graph{ a [pos=\"0,0\", pin=true]; b [pos=\"3,1\"]; normalize=17 }");
    pin_svg("graph{ a [pos=\"0,0!\"]; b [pos=\"3,1\"]; c [pos=\"-2,4\"]; normalize=17 }");
    pin_svg("graph{ a [pos=\"0,0!\"]; b [pos=\"3,1\"]; c [pos=\"-2,4\"]; d; a -- b; c -- d }");
    pin_svg("graph{ a [pos=\"0,0!\"]; b [pos=\"3,1\"]; a -- b; normalize=17 }");
    pin_svg("graph{ a [pos=\"0,0\", pin=true]; b [pos=\"3,1\"]; a -- b; normalize=17 }");
    pin("graph{ a [pos=\"0,0!\"]; b [pos=\"3,1\"]; normalize=17 }");
    pin("graph{ a [pos=\"0,0!\"]; b [pos=\"3,1\"]; c [pos=\"-2,4\"]; d; a -- b; c -- d }");
}

/// The polyOverlap kind table (poly.c:140/:236 — `(sides < 3) && regular`
/// → CIRCLE, else 0; shapes.c:99-100's `p_ellipse` has no `.regular`,
/// `p_circle` does; shapes.c:1947/:1953 fold in the `regular` attribute).
/// The default ellipse's kind stays 0, so `polyOverlap` (poly.c:408) runs
/// the 20-gon SAT — which SEPARATES a box-overlapping pair at distance
/// 0.752 (diag 0.5794,0.4793) that the CIRCLE distance test
/// (`dx²+dy² ≤ d²/4`, threshold 0.8611) would flag.  Each leg flips the
/// kind on purpose: `shape=circle`/`regular=true` take the distance test
/// and move the pair apart, `shape=box` takes the BOX early-true, and the
/// pair alone (no deep-overlap third node) leaves `countOverlap` at 0 so
/// `vAdjust` returns before `newPos`.  (Cross-wave: W4's twopi red on
/// ngk10_4 is exactly the missing `regular` gate — their Round arm set
/// kind=CIRCLE unconditionally.)
#[test]
#[ignore = "oracle byte-pin (svg surface, svg_pending)"]
fn pin12_poly_kind_svg() {
    pin_svg("graph{ a [pos=\"0,0!\"]; b [pos=\"0.05,0.05!\"]; c [pos=\"0.5794,0.4793!\"]; overlap=voro }");
    pin_svg("graph{ a [pos=\"0,0!\", shape=circle]; b [pos=\"0.05,0.05!\", shape=circle]; c [pos=\"0.5794,0.4793!\", shape=circle]; overlap=voro }");
    pin_svg("graph{ a [pos=\"0,0!\", regular=true]; b [pos=\"0.05,0.05!\", regular=true]; c [pos=\"0.5794,0.4793!\", regular=true]; overlap=voro }");
    pin_svg("graph{ a [pos=\"0,0!\", shape=box]; b [pos=\"0.05,0.05!\", shape=box]; c [pos=\"0.5794,0.4793!\", shape=box]; overlap=voro }");
    pin_svg("graph{ a [pos=\"0,0!\"]; c [pos=\"0.5794,0.4793!\"]; overlap=voro }");
    pin("graph{ a [pos=\"0,0!\"]; b [pos=\"0.05,0.05!\"]; c [pos=\"0.5794,0.4793!\"]; overlap=voro }");
    pin("graph{ a [pos=\"0,0!\", shape=circle]; b [pos=\"0.05,0.05!\", shape=circle]; c [pos=\"0.5794,0.4793!\", shape=circle]; overlap=voro }");
}

// ---------------------------------------------------------------------------
// PIN A5 — mode=sgd with EVERY node fixed (SgdTermsRule / ruling 3)
// ---------------------------------------------------------------------------

/// n_terms == 0 reads terms[0] from a zero-length allocation in C; the
/// probe (ruling 3) shows the reference is byte-stable — the UB value is
/// unobservable (no terms to update) — so the port's 0.0f matches the
/// bytes.
#[test]
#[ignore = "oracle byte-pin (canon surface)"]
fn sgd_all_fixed_matches_the_oracle() {
    pin(
        "graph{ mode=sgd; a [pos=\"0,0!\"]; b [pos=\"1,1!\"]; c [pos=\"2,0.5!\"]; a -- b; b -- c; }",
    );
    pin_svg(
        "graph{ mode=sgd; a [pos=\"0,0!\"]; b [pos=\"1,1!\"]; c [pos=\"2,0.5!\"]; a -- b; b -- c; }",
    );
}

// ---------------------------------------------------------------------------
// the multi-graph stream carry (the process RNG discipline)
// ---------------------------------------------------------------------------

/// Two graphs in one invocation: the SECOND graph's solver draws land on
/// the drand48 state the FIRST graph's checkStart left behind (C's process
/// globals).  The bytes differ from two separate invocations — this pin
/// catches any per-graph stream reset.
#[test]
#[ignore = "oracle byte-pin (svg surface, svg_pending)"]
fn pin11_process_stream_carries_across_graphs() {
    let src = "graph{ a -- b; start=7 }\ngraph{ c -- d; start=7 }\n";
    let expected = run(&oracle(), &["-Kneato", "-Tsvg"], src);
    let got = run(env!("CARGO_BIN_EXE_dot").as_ref(), &["-Kneato", "-Tsvg"], src);
    assert_eq!(got.code, expected.code);
    assert_eq!(
        String::from_utf8_lossy(&got.stdout),
        String::from_utf8_lossy(&expected.stdout),
        "the second graph's bytes prove the stream carry"
    );
}

/// `common_init_edge`'s `chkPort`/`portfn` half (utils.c:556/:564): an
/// unrecognized port name warns at init on every engine - the neato and fdp
/// legs never raised it, because their `common_init_edge` transcription
/// (`common_init_edge_records`) covers only the four label records.  The
/// walk is `agfstout` order (tail, then head, per out-edge), and a record
/// node's own port names stay silent.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn chk_port_warnings_match_the_reference() {
    let cases = [
        // one bad tail port, both ends bad, a compass suffix, a repeat edge
        "digraph{a[pos=\"0,0!\"]; b[pos=\"1,0!\"]; a:foo->b}",
        "digraph{a[pos=\"0,0!\"]; b[pos=\"1,0!\"]; a:foo->b:bar}",
        "digraph{a[pos=\"0,0!\"]; b[pos=\"1,0!\"]; a:foo:n->b}",
        "digraph{a[pos=\"0,0!\"]; b[pos=\"1,0!\"]; a:foo->b; a:bar->b; a->b:baz}",
        // recognized ports and record fields stay silent
        "digraph{a[pos=\"0,0!\"]; b[pos=\"1,0!\"]; a:s->b:n}",
        "digraph{node[shape=record]; a[pos=\"0,0!\"]; b[pos=\"1,0!\"]; a:f0->b}",
        "digraph{node[shape=record]; a[pos=\"0,0!\"]; b[pos=\"1,0!\"]; a:zz->b:yy}",
        // the headport attribute joins the walk, and undirected edges warn too
        "digraph{a[pos=\"0,0!\"]; b[pos=\"1,0!\"]; a:foo->b [headport=\"bar\"]}",
        "graph{a[pos=\"0,0!\"]; b[pos=\"1,0!\"]; a:foo--b}",
    ];
    for src in cases {
        for eng in [&["-Kneato"][..], &["-Kfdp"], &["-Knop1"], &["-Knop2"], &[]] {
            let mut args: Vec<&str> = eng.to_vec();
            args.push("-Tsvg");
            let expected = run(&oracle(), &args, src);
            let got = run(env!("CARGO_BIN_EXE_dot").as_ref(), &args, src);
            let label = format!("{args:?} {src:?}");
            assert_eq!(
                got.code, expected.code,
                "exit code diverges from the oracle for {label} (stderr: {} vs {})",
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
    }
}

/// `-x` (Reduce, input.c:412-414) — `scan_graph_mode`'s deletion loop
/// (stuff.c:216-227): a singleton, a leaf and the whole tree hanging off it
/// leave the root, and C's `agdelete` frees them, so every later `agfstnode`
/// walk — the emit paths, `compute_bb`'s `agnnodes` count, `addXLabels`'
/// object walk — never sees them.  The port keeps the records in the arena
/// (NodeIds must stay dense) and filters them through `Graph::node_live`.
///
/// The shapes pin the four surfaces that used to leak: a fully reduced graph
/// (the page must collapse to 8x8pt / `graph 1 0 0`), a partial reduction
/// (the surviving cycle's bytes), a deleted node carrying a label + xlabel
/// (its box must not grow the page), and a deleted node under a cluster.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn reduce_x_deletes_nodes_match_the_reference() {
    let cases = [
        // everything is a singleton or a tree: the graph empties
        "digraph G { a->b; c; }",
        "digraph G { a->b; c [label=\"C label\", xlabel=\"xx\"]; }",
        "digraph G { subgraph cluster_x { x1->x2 } y; }",
        "digraph G { a->b; c [shape=box, label=\"dead node\"]; }",
        // a cycle survives, its trees and singletons go
        "digraph G { a->b->c->a; d; }",
        "digraph G { a->b->c->a; d->e; }",
        "digraph G { subgraph cluster_x { x1->x2->x3->x1 } y; }",
        // rankdir, edge labels and ports ride the survivors
        "digraph G { rankdir=LR; a->b; c; }",
        "digraph G { a->b [label=\"e1\"]; c->d; e; }",
        "digraph G { node [shape=record]; a->b; c [label=\"<f0> x|<f1> y\"]; }",
        // a pin keeps its component; a `pos` node is not pinned
        "digraph G { a->b; c [pin=true]; }",
        "digraph G { a->b; c [pos=\"100,200\"]; }",
        // the deletion is silent; a bad pos on a deleted node still warns
        "digraph G { a->b; c [pos=\"junk\"]; }",
    ];
    for src in cases {
        for fmt in ["-Tplain", "-Tdot", "-Tsvg", "-Tcanon", "-Tgv"] {
            let args = ["-Kneato", "-x", fmt];
            let label = format!("{args:?} {src:?}");
            let expected = run(&oracle(), &args, src);
            let got = run(env!("CARGO_BIN_EXE_dot").as_ref(), &args, src);
            assert_eq!(
                got.code, expected.code,
                "exit code diverges from the oracle for {label} (stderr: {} vs {})",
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
    }
}
