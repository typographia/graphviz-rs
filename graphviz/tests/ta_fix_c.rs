//! The TA fix-wave oracle pins (docs/specs/2026-10-02-ta-weed-a.md): the
//! probe inputs of every ruled fix, byte-compared against the reference
//! build at test time — no committed goldens (the suites' live-oracle form).
//!
//! RULEBOOK §7.6: an oracle-required test must **panic when the oracle is
//! absent** — a skip that can pass silently is a fake gate.  Run with the
//! deep sweep: `cargo test -- --ignored`.
//!
//! Each case pins stdout bytes, stderr bytes and the exit code (the A2/A6
//! class is invisible to stdout alone).  The one deliberate exception is
//! A6's `m9` shape, where the *reference* has no byte surface at all (it
//! segfaults — C UB): there the pin asserts the port's own defined
//! behavior, per the weed-A ruling and RULEBOOK §7.5.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Resolves a path under `cross-validate/`, which lives in the repository
/// root (three levels up from the crate; worktrees symlink it).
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
        "the reference dot is required for the TA fix-wave pins \
         (cross-validate/ref-root/bin/dot absent)",
    )
}

struct Run {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    code: Option<i32>,
}

fn run(bin: &Path, args: &[&str], src: &str) -> Run {
    let mut child = Command::new(bin)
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
    Run {
        stdout: out.stdout,
        stderr: out.stderr,
        code: out.status.code(),
    }
}

/// The pin: our bytes/rc equal the oracle's for `src` under `format`.
fn pin_fmt(format: &str, src: &str) {
    let label = format!("{format} {src:?}");
    let expected = run(&oracle(), &[format], src);
    let got = run(env!("CARGO_BIN_EXE_dot").as_ref(), &[format], src);
    assert_eq!(
        got.code, expected.code,
        "exit code diverges from the oracle for {label} \
         (stderr: {} vs {})",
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

fn pin(src: &str) {
    pin_fmt("-Tplain", src);
}

// ---------------------------------------------------------------------------
// A1 — `concentrate` (input.c:700-701) reaches the Concentrate family
// ---------------------------------------------------------------------------

/// `concentrate=true` merges parallel edges into ONE shared spline
/// (`dot_concentrate`, conc.c) — the weed-A ruling's A1 pin set.  Before the
/// fix the port never wrote `Concentrate`, so every one of these took C's
/// non-concentrate path (conc1 rendered two independent splines where the
/// reference renders one straight shared spline plus its empty partner).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn concentrate_merges_parallel_edges() {
    pin("digraph{ concentrate=true; a->b; a->b }");
}

/// Concentrate shapes that agree even without the wiring — regression
/// guards: the merged path must keep matching on them.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn concentrate_chain_and_flat_shapes() {
    pin("digraph{ concentrate=true; a->b; b->c; a->c }");
    pin("digraph{ concentrate=true; a->b [label=\"L\"]; a->b }");
    pin("digraph{ concentrate=true; {rank=same; b; c}; a->b; a->c; b->d; c->d }");
}

/// `dot_concentrate` moves node positions too (position.c:132-137): node `a`
/// sits at x 0.83333 in the reference (0.66667 before the fix).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn concentrate_shifts_positions() {
    pin(
        "digraph {\n  concentrate=true\n  a -> b; a -> b; a -> b [label=\"L\"]\n  b -> c; c -> a\n  {rank=same; b; c}\n}\n",
    );
}

// ---------------------------------------------------------------------------
// A2 — `splines=""` returns before `State = GVSPLINES` (dotsplines.c:239-240,
// :477), so postproc's `lost %s %s edge` (postproc.c:104) is unreachable
// ---------------------------------------------------------------------------

/// `splines=""` (EDGETYPE_NONE) renders rc 0 with the edges carrying no
/// splines — no `Error: lost a b edge`, no exit 1.  Before the fix the
/// port's translate_drawing ran the edge map unconditionally (no State
/// gate), so every unrouted edge raised `lost … edge` per edge.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn splines_empty_renders_without_lost_edge() {
    pin_fmt("-Tsvg", "digraph{ splines=\"\"; a->b [label=\"x\"]; b->c }");
    pin_fmt("-Tplain", "digraph{ splines=\"\"; a->b [label=\"x\"]; b->c }");
    pin_fmt("-Tcanon", "graph{ splines=\"\"; a--b; b--c }");
}

