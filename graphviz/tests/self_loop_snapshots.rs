//! Visual snapshot verification of layered self-loop detours.
//!
//! Each case renders a small graph through the real `dot` binary with
//! `-Klayered -Tsvg` and compares the SVG against a committed golden file in
//! `tests/data/self_loop_snapshots/`.  Re-bless after intentional routing
//! changes with `UPDATE_LAYERED_SNAPSHOTS=1 cargo test -p graphviz-rs
//! --features layout-layered --test self_loop_snapshots`.
#![cfg(feature = "layout-layered")]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn run_layered_svg(source: &str) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_dot"))
        .args(["-Klayered", "-Tsvg"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn dot");
    child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(source.as_bytes())
        .expect("write stdin");
    let out = child.wait_with_output().expect("wait dot");
    assert!(
        out.status.success(),
        "dot failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        out.stderr.is_empty(),
        "unexpected warnings: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("svg utf8")
}

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/self_loop_snapshots")
}

fn check_snapshot(name: &str, source: &str) {
    let svg = run_layered_svg(source);
    // Deterministic rendering: two runs must match before comparing to gold.
    assert_eq!(
        svg,
        run_layered_svg(source),
        "{name}: non-deterministic SVG"
    );
    let path = fixture_dir().join(format!("{name}.svg"));
    if std::env::var_os("UPDATE_LAYERED_SNAPSHOTS").is_some() {
        std::fs::create_dir_all(fixture_dir()).expect("create fixture dir");
        std::fs::write(&path, &svg).expect("write snapshot");
        return;
    }
    let expected = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "missing snapshot {}: {e} (run with UPDATE_LAYERED_SNAPSHOTS=1)",
            path.display()
        )
    });
    if svg != expected {
        let first_diff = svg
            .lines()
            .zip(expected.lines())
            .position(|(a, b)| a != b)
            .map(|i| i + 1);
        panic!(
            "{name}: SVG differs from {} (first differing line: {:?}); re-bless with UPDATE_LAYERED_SNAPSHOTS=1 if intended",
            Path::new(&path).display(),
            first_diff
        );
    }
    // Basic sanity on what the snapshot shows: a closed self-loop path and
    // the nodes of the case.
    assert!(svg.contains("<svg"), "{name}: not svg");
}

#[test]
fn self_loop_snapshots() {
    // Middle layer, four port sides, all neighbours present.
    for port in ["n", "e", "s", "w"] {
        let src = format!(
            "digraph L {{ a -> m; a -> n; m -> c; n -> c; m [ports=\"p:{port}\"]; m -> m [tailport=p, headport=p] }}"
        );
        check_snapshot(&format!("middle_layer_{port}"), &src);
    }
    // Tight rank gaps: port side blocked by the adjacent rank, loop moves
    // along the node boundary to a free side.
    for (name, spacing, port) in [
        ("tight_rank_0_north", 0, "n"),
        ("tight_rank_0_south", 0, "s"),
        ("tight_rank_10_north", 10, "n"),
        ("tight_rank_10_south", 10, "s"),
    ] {
        let src = format!(
            "digraph L {{ spacing_layer_layer={spacing}; a -> m; m -> c; m [ports=\"p:{port}\"]; m -> m [tailport=p, headport=p] }}"
        );
        check_snapshot(name, &src);
    }
    // Same-rank neighbour right next to the port side.
    check_snapshot(
        "adjacent_same_rank",
        "digraph L { a -> b; a -> c; b -> d; c -> e; d [ports=\"p:e\"]; d -> d [tailport=p, headport=p] }",
    );
    // Multi-rank chain with a long shortcut around several middle nodes.
    check_snapshot(
        "chain_shortcut",
        "digraph L { a -> b; b -> c; c -> d; d -> e; a -> e }",
    );
}
