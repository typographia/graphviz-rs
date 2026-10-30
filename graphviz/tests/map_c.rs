//! Live-oracle pins for the map devices — `-Tcmap`, `-Tcmapx`, `-Timap`,
//! `-Tismap` and the `_np` variants (plugin/core/gvrender_core_map.c).
//!
//! Every byte expectation comes from the reference build, not from the port;
//! a failing pin is a port defect (or a probe drift — verify against the C
//! first, RULEBOOK §0.4).
//!
//! Oracle contract (RULEBOOK §7.6): the gates are oracle-REQUIRED — an
//! absent reference binary is a panic with instructions, never a silent skip.

use std::path::PathBuf;
use std::process::{Command, Stdio};

const REF: &[&str] = &["cross-validate", "ref-root", "bin", "dot"];

fn oracle() -> PathBuf {
    let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    path.push("..");
    for part in REF {
        path.push(part);
    }
    assert!(
        path.is_file(),
        "the map pins are oracle-required: reference binary {} not found \
         (build it with `bash cross-validate/build-ref.sh`)",
        path.display()
    );
    path
}

fn run_in(mut cmd: Command, args: &[&str], stdin: &[u8]) -> std::process::Output {
    use std::io::Write as _;
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().expect("spawn");
    child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(stdin)
        .expect("write stdin");
    child.wait_with_output().expect("wait")
}

/// Asserts stdout, stderr and the exit code all match the reference.
fn assert_same(args: &[&str], src: &str) {
    let theirs = run_in(Command::new(oracle()), args, src.as_bytes());
    let ours = run_in(
        Command::new(env!("CARGO_BIN_EXE_dot")),
        args,
        src.as_bytes(),
    );
    assert_eq!(
        theirs.status.code(),
        ours.status.code(),
        "exit code differs for {args:?} {src:?}"
    );
    assert_eq!(
        String::from_utf8_lossy(&theirs.stdout),
        String::from_utf8_lossy(&ours.stdout),
        "stdout differs for {args:?} {src:?}"
    );
    assert_eq!(
        String::from_utf8_lossy(&theirs.stderr),
        String::from_utf8_lossy(&ours.stderr),
        "stderr differs for {args:?} {src:?}"
    );
}

const FORMATS: &[&str] = &["cmap", "cmapx", "cmapx_np", "imap", "imap_np", "ismap"];

/// Every map device on every engine, for one graph.
fn check(src: &str) {
    for f in FORMATS {
        for e in ["dot", "neato", "fdp", "nop2"] {
            assert_same(&["-K", e, &format!("-T{f}")], src);
        }
    }
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn node_shapes_map_like_emit_begin_node() {
    // emit.c:1668-1779: an ellipse is a sampled polygon (DFLT_SAMPLE 20), a
    // regular ellipse a circle, a filled box its bounding rectangle, and a
    // node without peripheries the label's own box
    for src in [
        "digraph G { a [URL=\"u\"] }\n",
        "digraph G { a [shape=circle, URL=\"u\"] }\n",
        "digraph G { a [shape=box, URL=\"u\"] }\n",
        "digraph G { a [shape=box, style=filled, URL=\"u\"] }\n",
        "digraph G { a [shape=box, peripheries=0, URL=\"u\"] }\n",
        "digraph G { a [shape=plaintext, URL=\"u\"] }\n",
        "digraph G { a [shape=point, URL=\"u\"] }\n",
        "digraph G { a [shape=diamond, URL=\"u\"] }\n",
        "digraph G { a [shape=polygon, sides=5, URL=\"u\"] }\n",
        "digraph G { a [shape=ellipse, skew=0.4, URL=\"u\"] }\n",
        "digraph G { a [shape=ellipse, samplepoints=8, URL=\"u\"] }\n",
        "digraph G { a [shape=ellipse, samplepoints=100, URL=\"u\"] }\n",
        "digraph G { a [shape=record, label=\"<f>a|b\", URL=\"u\"] }\n",
    ] {
        check(src);
    }
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn edges_map_their_spline_polygon() {
    // emit.c:2849-2873: the polygon is `fmax(penwidth/2, 2)` wide, and a
    // device without polygon support gets no edge region at all
    for src in [
        "digraph G { a -> b [URL=\"e\"] }\n",
        "digraph G { a -> b [URL=\"e\", penwidth=6] }\n",
        "digraph G { a -> b -> c -> d [URL=\"e\"] }\n",
        "graph G { a -- b [URL=\"e\"] }\n",
        "digraph G { rankdir=LR; a -> b -> c -> d -> e [URL=\"e\"] }\n",
        "digraph G { a -> b [URL=\"e\", label=\"x\"] }\n",
        "digraph G { a -> b [URL=\"e\", headlabel=\"h\", taillabel=\"t\"] }\n",
    ] {
        check(src);
    }
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn clusters_print_last_in_post_order() {
    // EMIT_CLUSTERS_LAST (gvrender_core_map.c:255) makes emit_clusters recurse
    // into the sub-clusters before painting the cluster (emit.c:3789-3791)
    for src in [
        "digraph G { subgraph cluster_x { URL=\"c\"; a } }\n",
        "digraph G { subgraph cluster_a { URL=\"ca\"; subgraph cluster_b { URL=\"cb\"; x } y } z }\n",
        "digraph G { subgraph cluster_a { URL=\"ca\"; subgraph cluster_b { subgraph cluster_c { URL=\"cc\"; w } x } y } z }\n",
    ] {
        check(src);
    }
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn html_anchors_map_their_boxes() {
    // htmltable.c:381-417: initAnchor emits the box and then opens the anchor,
    // so the cell region precedes the node's own; under EMIT_CLUSTERS_LAST the
    // node's and the label's own anchors open last (shapes.c:2935-2940,
    // emit.c:2916-2923)
    for src in [
        "digraph G { a [label=<<TABLE><TR><TD HREF=\"c\">x</TD></TR></TABLE>>, URL=\"u\"] }\n",
        "digraph G { a -> b [label=<<TABLE><TR><TD HREF=\"c\">x</TD></TR></TABLE>>, URL=\"e\"] }\n",
        "digraph G { a [label=<<TABLE><TR><TD HREF=\"c\" STYLE=\"INVISIBLE\">x</TD></TR></TABLE>>, URL=\"u\"] }\n",
        "digraph G { a [label=<<TABLE STYLE=\"INVISIBLE\"><TR><TD HREF=\"c\">x</TD></TR></TABLE>>, URL=\"u\"] }\n",
    ] {
        check(src);
    }
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn the_page_region_uses_the_96dpi_transform() {
    // the map device declares default_dpi {96, 96} (gvrender_core_map.c:270-276)
    // and GVRENDER_Y_GOES_DOWN flips devscale.y (emit.c:3683-3686), so the
    // page region's UR.y prints as `-0`
    for src in [
        "digraph G { graph [URL=\"g\"]; a }\n",
        "digraph G { graph [tooltip=\"tt\"]; a }\n",
        "digraph G { graph [URL=\"g\", size=\"1,1\"]; a [URL=\"u\"] -> b }\n",
        "digraph G { graph [URL=\"g\", dpi=150]; a [URL=\"u\"] -> b }\n",
        "digraph G { graph [URL=\"g\", margin=\"1,1\"]; a [URL=\"u\"] }\n",
        "digraph G { graph [URL=\"g\", rotate=90]; a [URL=\"u\"] -> b }\n",
        "digraph G { graph [URL=\"g\"]; subgraph cluster_x { URL=\"c\"; a } }\n",
    ] {
        check(src);
    }
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn attributes_escape_like_the_map_core() {
    // gvrender_core_map.c:35-39 escapes href/id with no flags and target/title
    // through gvputs_xml (dash/nbsp), and prints `(null)` for a missing ismap
    // tooltip
    for src in [
        "digraph G { a [URL=\"u?x=1&y=2<z>\"] }\n",
        "digraph G { a [URL=\"u\", target=\"_blank\", tooltip=\"t\"] }\n",
        "digraph G { a [URL=\"u\", tooltip=\"x  y\"] }\n",
        "digraph G { a [URL=\"u\", target=\"t t\"] }\n",
        "digraph G { a [URL=\"u\", label=\"a&#38;b\"] }\n",
    ] {
        check(src);
    }
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn routing_notices_print_once_per_device() {
    // the map devices run the emit walk for its geometry after the plain
    // build already routed the nop family (publish_nop_geometry), so the
    // routing-time arrow-name notice (splines.c:79) must not repeat; the
    // -Tdot/-Tgv writers share that publish and the same rule
    for src in [
        "digraph G { a [pos=\"0,0!\"]; b [pos=\"216,0!\"]; a -> b [arrowhead=\"zzz\"]; }\n",
        "digraph G { a [pos=\"0,0!\"]; b [pos=\"216,0!\"]; a -> b [arrowtail=\"qqq\"]; }\n",
        "graph G { a [pos=\"0,0!\"]; b [pos=\"100,0!\"]; a -- b [arrowhead=\"bad\"]; }\n",
    ] {
        check(src);
        for f in ["dot", "gv"] {
            for e in ["nop1", "nop2"] {
                assert_same(&["-K", e, &format!("-T{f}")], src);
            }
        }
    }
}
