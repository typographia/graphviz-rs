//! The mode=hier (DIGCOLA) oracle pins — a live byte-compare against the
//! reference build at test time (the ta_fix_c convention: no committed
//! goldens, panic when the oracle is absent).
//!
//! The DIGCOLA chain is `stress_majorization_with_hierarchy`
//! (constrained_majorization.c:35-445): `compute_hierarchy`'s glibc-qsort
//! levels, `compute_y_coords`'s smart y init, `closest_pairs2graph`'s
//! rand()-tie-broken heap, `IMDS_given_dim`'s PCA draws, the `acyclic`
//! back-edge reversal and the float32 block solver.  Every leg compares
//! stdout + stderr + exit code.
//!
//! `start=random` WITHOUT a numeric suffix is the clock corner (setSeed,
//! neatoinit.c:943-947 writes `time(NULL)` into the graph), so it is
//! deliberately absent — the numeric-suffix spelling exercises the same
//! INIT_RANDOM path deterministically.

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
        "the reference dot is required for the hier pins \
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
        .expect("write source");
    let out = child.wait_with_output().expect("wait dot");
    Run {
        stdout: out.stdout,
        stderr: out.stderr,
        code: out.status.code(),
    }
}

/// `-Kneato -Gmode=hier` across the six emit surfaces.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn hier_mode_matches_the_reference() {
    let cases = [
        // plain chain + a branch: levels, the y-axis block solver
        "digraph G { n0; n1; n2; n3; n0->n1; n1->n2; n2->n3; n0->n2; }",
        // levelsgap moves the level breaks
        "digraph G { levelsgap=1; n0->n1; n1->n2; n0->n2; }",
        "digraph G { levelsgap=0.1; a->b; a->c; b->d; c->d; }",
        // rankdir=LR feeds the y axis from the x axis
        "digraph G { rankdir=LR; a->b->c; a->c; }",
        // the acyclic() arm: back edges are reversed (x=+1 for hier)
        "digraph G { a->b->c->a; d->a; }",
        "digraph G { a->b; b->a; c->a; }",
        // edge weights and len feed the Laplacian
        "digraph G { n0->n1 [len=0.5]; n1->n2 [len=4,weight=1]; n0->n2 [weight=5]; }",
        // dim=3 takes the second-axis sub-call
        "digraph G { dim=3; a->b; b->c; a->c; d; }",
        // start=self is the default smart init; the numeric random suffix is
        // the deterministic INIT_RANDOM spelling
        "digraph G { start=self; n2; n4; n6; n7; n8; n9; n10; n2->n6; n4->n6; n4->n7; n6->n8; n7->n8; n8->n9; n9->n10; }",
        "digraph G { start=random12345; a->b; b->c; c->d; a->d; }",
        // overlap=false runs the post-processing on the hier placement
        "digraph G { overlap=false; a->b; b->c; c->d; a->c; }",
        // an undirected graph (haveDir stays false)
        "graph G { a--b; b--c; a--c; d; }",
        // a slightly larger shape, exercising many PCA/closest-pair draws
        "digraph G { n0->n1; n0->n2; n1->n3; n2->n3; n3->n4; n4->n5; n5->n0; n2->n5; n1->n4; }",
    ];
    for src in cases {
        for fmt in [
            "-Tplain",
            "-Tdot",
            "-Tcanon",
            "-Tgv",
            "-Tplain-ext",
            "-Tsvg",
        ] {
            let args = ["-Kneato", "-Gmode=hier", fmt];
            let label = format!("{args:?} {src:?}");
            let expected = run(&oracle(), &args, src);
            let got = run(env!("CARGO_BIN_EXE_dot").as_ref(), &args, src);
            assert_eq!(
                got.code,
                expected.code,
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

/// The empty-block corner of `constrained_majorization_new_with_gaps`: C reads
/// `LIST_GET(&block, LIST_SIZE(&block) - 1)` (quad_prog_solve.c:365/:395) on an
/// empty list, tripping the LIVE bounds assert (util/list.c:211) and SIGABRTing.
/// The port takes the loud named abort (rc 101) citing both anchors.
///
/// Reached from a real graph: `levelsgap=1` with a len-0.5 edge collapses the
/// blocks.  The reference's rc + assert text is the missing byte oracle, so
/// this is the crash-for-crash class (no golden).
#[test]
#[ignore = "oracle crash-shape pin; run in the wave gate (cargo test -- --ignored)"]
fn hier_mode_empty_block_crash_pin() {
    let src = "digraph G { levelsgap=1; n0; n1; n2; n3; n4; n5; n6; n0 -> n1 [len=0.5]; n1 -> n2; n2 -> n3 [len=4] [weight=1]; n0 -> n4 [len=1]; n0 -> n5 [len=0.5]; n4 -> n6; n2 -> n4 [len=1]; }";
    let args = ["-Kneato", "-Gmode=hier", "-Tplain"];
    let theirs = run(&oracle(), &args, src);
    let ours = run(env!("CARGO_BIN_EXE_dot").as_ref(), &args, src);
    // the reference: SIGABRT (exit code None — killed by the signal), EMPTY
    // stdout, the live assert text
    assert!(
        theirs.code.is_none(),
        "the reference must die by signal, got {:?}",
        theirs.code
    );
    assert!(theirs.stdout.is_empty(), "no byte oracle exists");
    let ref_err = String::from_utf8_lossy(&theirs.stderr);
    assert!(
        ref_err.contains("gv_list_get_: Assertion `index < list.size"),
        "the live assert text, got {ref_err:?}"
    );
    // the port: the loud named abort (rc 101), empty stdout, both anchors
    assert_eq!(ours.code, Some(101), "the sanctioned rc-101 abort");
    assert!(ours.stdout.is_empty(), "zero stdout on the abort");
    let our_err = String::from_utf8_lossy(&ours.stderr);
    assert!(
        our_err.contains("quad_prog_solve.c:365") && our_err.contains("list.c:211"),
        "both C anchors on stderr, got {our_err:?}"
    );
}
