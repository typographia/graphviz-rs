//! The T3 rank-phase oracle pins (design §6.6; controller pre-ruling T2-R4's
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
    let path = under_cross_validate(&["ref-root", "bin", "dot"]).expect("the reference dot is required for the T3 rank pins (cross-validate/ref-root/bin/dot absent)");
    path
}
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
        "{:?} failed: {}",
        bin,
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}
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
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn phase1_canon_attaches_real_ranks() {
    pin("digraph{a->b;c;phase=1}\n");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn phase1_canon_ranksets_and_clusters() {
    pin("digraph{x; subgraph cluster_x{a->b; {b->c; rank=same;}} x->a; phase=1}\n");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn newrank_canon_matches_oracle() {
    pin("digraph{a->b;c;newrank=true}\n");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn newrank_phase1_canon_matches_oracle() {
    pin("digraph{a->b;c;newrank=true;phase=1}\n");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn clusterrank_global_canon_matches_oracle() {
    pin("digraph{subgraph cluster_x{a->b} a->c;clusterrank=global;phase=1}\n");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn clusterrank_none_canon_matches_oracle() {
    pin("digraph{subgraph cluster_x{a->b} a->c;clusterrank=none;phase=1}\n");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn minmax_ranksets_canon_matches_oracle() {
    pin("digraph{{rank=min S8 S24 S1} {rank=max T8 T24} S8->T8; S1->T24; S24->T8; phase=1}\n");
}
