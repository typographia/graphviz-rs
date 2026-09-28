//! The T3 rank-phase oracle pins (design §6.6; controller pre-ruling T2-R4's
//! deferral ends here): inputs that the M0 envelope could not reproduce —
//! `phase=1` canon (real `ND_rank` attached via `attach_phase_attrs`,
//! dotinit.c:279-293), `newrank=true` (dot2_rank, rank.c:529-531) and
//! non-default `clusterrank` (`CL_type`, input.c:699, honored by
//! `collapse_sets` at rank.c:361) — byte-compared against the reference
//! binary.
//!
//! RULEBOOK §7.6: an oracle-required test must **panic when the oracle is
//! absent** — a skip that can pass silently is a fake gate.  These run with
//! the deep sweep: `cargo test -- --ignored`.
//!
//! Every expected byte below was produced by the reference binary
//! (`cross-validate/ref-root/bin/dot -Tcanon`, 16.1.0); the test still
//! re-runs the oracle so a drift is caught on both sides.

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
    let path = under_cross_validate(&["ref-root", "bin", "dot"])
        .expect("the reference dot is required for the T3 rank pins (cross-validate/ref-root/bin/dot absent)");
    path
}

/// Runs `dot` (either binary) with `-Tcanon`, feeding `src` on stdin;
/// returns stdout.
fn run_canon(bin: &Path, src: &str) -> Vec<u8> {
    let mut child = Command::new(bin)
        .arg("-Tcanon")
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
    assert!(
        out.status.success(),
        "{:?} failed: {}", bin, String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

/// The pin: our `-Tcanon` bytes equal the oracle's for `src`.
fn pin(src: &str) {
    let expected = run_canon(&oracle(), src);
    let mut child = Command::new(env!("CARGO_BIN_EXE_dot"))
        .arg("-Tcanon")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn our dot");
    child
        .stdin
        .as_mut()
        .expect("stdin piped")
        .write_all(src.as_bytes())
        .expect("write stdin");
    let out = child.wait_with_output().expect("wait our dot");
    let got = out.stdout;
    assert!(
        out.status.success(),
        "our dot failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&got),
        String::from_utf8_lossy(&expected),
        "canon bytes diverge from the oracle for {src:?}"
    );
}

/// `phase=1` — `dot_rank` runs the whole pipeline (network simplex of ns.c
/// included) and `attach_phase_attrs` attaches the real `ND_rank` per node
/// (dotinit.c:297-299).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn phase1_canon_attaches_real_ranks() {
    pin("digraph{a->b;c;phase=1}\n");
}

/// `phase=1` with rank sets and a cluster — the KW91 shape: nested
/// rank=same sets inside a cluster, ranked locally, offset by `set_minmax`.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn phase1_canon_ranksets_and_clusters() {
    pin("digraph{x; subgraph cluster_x{a->b; {b->c; rank=same;}} x->a; phase=1}\n");
}

/// `newrank=true` (phase-less) — byte-stability guard for the attribute's
/// canon emission.  Canon carries no `rank=` bytes without the phase=1
/// attach (dotinit.c:279-293), so this pin says nothing about ranks by
/// design — the rank-bearing `dot2_rank` twin is `newrank_phase1_…` below.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn newrank_canon_matches_oracle() {
    pin("digraph{a->b;c;newrank=true}\n");
}

/// `newrank=true` with `phase=1` — the dot2 ranks are the attached ones.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn newrank_phase1_canon_matches_oracle() {
    pin("digraph{a->b;c;newrank=true;phase=1}\n");
}

/// `clusterrank=global` — `collapse_sets` takes the `collapse_rankset`
/// branch for a CLUSTER-classified subgraph (rank.c:361-364); no cluster
/// registration, no local ranking.  `phase=1` makes the pin bite (canon
/// carries no `rank=` bytes otherwise): the oracle emits the cluster's
/// a [rank=0], b [rank=1] and the outside c [rank=1].
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn clusterrank_global_canon_matches_oracle() {
    pin("digraph{subgraph cluster_x{a->b} a->c;clusterrank=global;phase=1}\n");
}

/// `clusterrank=none` — the other non-LOCAL `CL_type`.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn clusterrank_none_canon_matches_oracle() {
    pin("digraph{subgraph cluster_x{a->b} a->c;clusterrank=none;phase=1}\n");
}

/// `rank=min`/`rank=max` rank sets — `minmax_edges`/`minmax_edges2`'s
/// reversing and pinning edges over the fast graph.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn minmax_ranksets_canon_matches_oracle() {
    pin("digraph{{rank=min S8 S24 S1} {rank=max T8 T24} S8->T8; S1->T24; S24->T8; phase=1}\n");
}
