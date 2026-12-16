//! The mode=ipsep (IPSEPCOLA) oracle pins — a live byte-compare against the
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
        "the reference dot is required for the ipsep pins \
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
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn ipsep_mode_matches_the_reference() {
    let cases = [
        "digraph G { mode=ipsep; a->b; b->c; a->c; }",
        "digraph G { mode=ipsep; diredgeconstraints=true; a->b; b->c; a->c; }",
        "digraph G { mode=ipsep; diredgeconstraints=hier; a->b; b->c; a->c; }",
        "digraph G { mode=ipsep; overlap=ipsep; a->b; b->c; a->c; }",
        "digraph G { mode=ipsep; overlap=vpsc; a->b; b->c; a->c; }",
        "digraph G { mode=ipsep; diredgeconstraints=true; overlap=ipsep; a->b; b->c; a->c; }",
        "digraph G { mode=ipsep; diredgeconstraints=hier; overlap=ipsep; levelsgap=1; a->b; b->c; a->c; d; }",
        "graph G { mode=ipsep; a--b; b--c; a--c; }",
        "digraph G { mode=ipsep; subgraph cluster_x { a->b } c->a; }",
        "digraph G { mode=ipsep; overlap=ipsep; a->b; c->d; e; }",
        "digraph G { mode=ipsep; overlap=ipsep; subgraph cluster_x { a->b } c->a; }",
        "digraph G { mode=ipsep; diredgeconstraints=true; a->b->c->a; d->a; e; }",
        "digraph G { mode=ipsep; overlap=ipsep; sep=+4; esep=+6; a->b; b->c; a->c; }",
        "digraph G { mode=ipsep; overlap=ipsep; maxiter=2; a->b; b->c; c->d; a->d; }",
        "digraph G { mode=ipsep; dim=3; a->b; b->c; a->c; }",
        "digraph G { mode=ipsep; a->b [len=0.5]; b->c [len=4,weight=1]; a->c [weight=5]; }",
        "digraph G { mode=ipsep; rankdir=LR; n0; n1; n2; n3; n4; n5; n6; n7; n8; n9; n10; n11; \
         n0->n1 [weight=2]; n1->n2 [len=0.5]; n2->n3 [weight=2]; n0->n4; n0->n5; n2->n6; \
         n5->n7; n7->n8; n5->n9; n0->n10; n9->n11 [len=4]; n2->n9; n4->n11 [len=2]; \
         n5->n9 [weight=2]; n11->n6; n7->n2 [len=4] [weight=5]; n0->n1 [len=1] [weight=5]; \
         n6->n1 [len=2] [weight=1]; n8->n4 [len=1]; n5->n10; }",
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
            let args = ["-Kneato", "-Gmode=ipsep", fmt];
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
#[test]
#[ignore = "oracle crash-shape pin; run in the wave gate (cargo test -- --ignored)"]
fn ipsep_cycle_error_crash_pin() {
    let src = "graph G { mode=ipsep; diredgeconstraints=true; overlap=ipsep; maxiter=1; n2 -- n4; n4 -- n6; n2 -- n7; }";
    let args = ["-Kneato", "-Tplain"];
    let theirs = run(&oracle(), &args, src);
    let ours = run(env!("CARGO_BIN_EXE_dot").as_ref(), &args, src);
    assert!(
        theirs.code.is_none(),
        "the reference must die by signal, got {:?}",
        theirs.code
    );
    assert!(theirs.stdout.is_empty(), "no byte oracle exists");
    let ref_err = String::from_utf8_lossy(&theirs.stderr);
    assert!(
        ref_err.contains("Cycle Error!"),
        "the reference's throw text, got {ref_err:?}"
    );
    assert_eq!(ours.code, Some(101), "the port's named abort");
    assert!(ours.stdout.is_empty(), "zero stdout on the abort");
    let err = String::from_utf8_lossy(&ours.stderr);
    assert!(
        err.contains("Cycle Error!") && err.contains("solve_VPSC.cpp:190"),
        "the abort names the anchor: {err}"
    );
}
#[test]
#[ignore = "oracle crash-shape pin; run in the wave gate (cargo test -- --ignored)"]
fn ipsep_cluster_component_crash_pin() {
    let cases = [
        "digraph G { mode=ipsep; subgraph cluster_x { a; b } a->c; b->d; }",
        "digraph G { mode=ipsep; overlap=ipsep; subgraph cluster_a { a; b } subgraph cluster_b { c; d } a->b; c->d; }",
    ];
    for src in cases {
        let args = ["-Kneato", "-Tcanon"];
        let theirs = run(&oracle(), &args, src);
        let ours = run(env!("CARGO_BIN_EXE_dot").as_ref(), &args, src);
        assert!(
            theirs.code.is_none(),
            "the reference must die by signal for {src:?}, got {:?}",
            theirs.code
        );
        assert!(
            theirs.stdout.is_empty(),
            "no byte oracle exists for {src:?}"
        );
        let ref_err = String::from_utf8_lossy(&theirs.stderr);
        assert!(
            ref_err.contains("bitarray_set") && ref_err.contains("out of bounds access"),
            "the reference's assert text, got {ref_err:?}"
        );
        assert_eq!(ours.code, Some(101), "the port's named abort for {src:?}");
        assert!(
            ours.stdout.is_empty(),
            "zero stdout on the abort for {src:?}"
        );
        let err = String::from_utf8_lossy(&ours.stderr);
        assert!(
            err.contains("bitarray_set")
                && err.contains("neatoinit.c:230")
                && err.contains("util/bitarray.h:81"),
            "the abort names the anchors: {err}"
        );
    }
}
