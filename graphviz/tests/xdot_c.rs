//! Live-oracle pins for the xdot draw-event engine (`-Txdot`, `-Txdot1.2`,
//! `-Txdot1.4`) and the `-Tjson` projection of its six attributes.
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
        "the xdot pins are oracle-required: reference binary {} not found \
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

const ENGINES: &[&str] = &["dot", "neato", "nop1", "nop2", "fdp", "osage"];

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn draw_events_match_the_reference() {
    // the graph, node, edge and label buffers on the plain paths
    for src in [
        "digraph G {}\n",
        "digraph G { a }\n",
        "digraph G { a -> b }\n",
        "graph G { a -- b }\n",
        "digraph G { a [label=\"hello\"]; a -> b [label=\"e\"] }\n",
        "digraph G { a -> b [headlabel=\"h\", taillabel=\"t\"] }\n",
        "digraph G { graph [label=\"G\"]; a -> b }\n",
        "digraph G { rankdir=LR; a -> b -> c }\n",
    ] {
        for f in ["-Txdot", "-Txdot1.2", "-Txdot1.4", "-Tjson"] {
            for e in ENGINES {
                assert_same(&["-K", e, f], src);
            }
        }
    }
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn style_words_follow_check_style() {
    // checkStyle (shapes.c:465-523): rounded/diagonals/radial are always
    // consumed; striped only on a box, wedged only on an ellipse.  The
    // leftovers reach `rawstyle` and warn through gvrender_set_style.
    for src in [
        "digraph G { a [shape=box, style=rounded] }\n",
        "digraph G { a [shape=box, style=diagonals] }\n",
        "digraph G { a [shape=box, style=striped] }\n",
        "digraph G { a [shape=ellipse, style=striped] }\n",
        "digraph G { a [shape=ellipse, style=wedged] }\n",
        "digraph G { a [shape=box, style=wedged] }\n",
        "digraph G { a [style=dashed, penwidth=3] }\n",
        "digraph G { a [style=\"filled,bold\"] }\n",
        "digraph G { a [style=setlinewidth(5)] }\n",
        "digraph G { a [shape=point] }\n",
        "digraph G { a [shape=point, style=dashed] }\n",
        "digraph G { a [shape=record, label=\"<f0> a|b\"] }\n",
    ] {
        for f in ["-Txdot", "-Tjson"] {
            assert_same(&["-Kdot", f], src);
        }
    }
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn record_separators_land_in_draw() {
    // record_gencode runs gen_fields with obj->emit_state == EMIT_NDRAW
    // (emit.c:1657), so the field separators are `_draw_` ops while each
    // field label switches to EMIT_NLABEL for its text (labels.c:223-224)
    for src in [
        "digraph G { a [shape=record, label=\"a|b|c\"] }\n",
        "digraph G { a [shape=record, label=\"{a|b}|c\"] }\n",
        "digraph G { a [shape=record, label=\"<p> a|<q> b\"] }\n",
        "digraph G { a [shape=Mrecord, label=\"a|b\"] }\n",
        "digraph G { a [shape=record, label=\"\"] }\n",
        "digraph G { a [shape=record, label=\"a||b\"] }\n",
    ] {
        for f in ["-Txdot", "-Tjson"] {
            assert_same(&["-Kdot", f], src);
        }
    }
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn clusters_keep_their_own_buffers() {
    // checkClusterStyle (emit.c:3735-3776) filters radial/striped/rounded
    // before the renderer sees them; a cluster's box is drawn unfilled
    for src in [
        "digraph G { subgraph cluster_x { label=\"c\"; a } }\n",
        "digraph G { subgraph cluster_x { style=dashed; label=\"c\"; a } }\n",
        "digraph G { subgraph cluster_x { style=filled; fillcolor=lightgrey; label=\"c\"; a } }\n",
        "digraph G { subgraph cluster_x { style=rounded; label=\"c\"; a } }\n",
        "digraph G { subgraph cluster_x { subgraph cluster_y { label=\"y\"; a } } }\n",
        "digraph G { subgraph cluster_x { color=hotpink; a -> b } }\n",
    ] {
        for f in ["-Txdot", "-Tjson"] {
            for e in ["dot", "fdp"] {
                assert_same(&["-K", e, f], src);
            }
        }
    }
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn gradients_use_the_rhs_point_variant() {
    // xdot_gradient_fillcolor (:538-595) calls get_gradient_points with
    // flags 2/3, the RHS variant (the svg core's is 0)
    for src in [
        "digraph G { a [style=filled, fillcolor=\"red:blue\"] }\n",
        "digraph G { a [style=filled, fillcolor=\"red;0.3:blue\"] }\n",
        "digraph G { a [style=\"filled,radial\", fillcolor=\"red:blue\"] }\n",
        "digraph G { a [style=filled, fillcolor=\"red:green:blue\", gradientangle=45] }\n",
    ] {
        for f in ["-Txdot", "-Tjson"] {
            assert_same(&["-Kdot", f], src);
        }
    }
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn html_labels_emit_text_runs() {
    for src in [
        "digraph G { a [label=<<B>bold</B>>] }\n",
        "digraph G { a [label=<<TABLE><TR><TD>x</TD></TR></TABLE>>] }\n",
        "digraph G { a -> b [label=<<I>e</I>>] }\n",
    ] {
        for f in ["-Txdot", "-Tjson"] {
            assert_same(&["-Kdot", f], src);
        }
    }
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn xdotversion_and_textflags() {
    // xdot_begin_graph (:333-357): an explicit xdotversion attribute pins the
    // protocol when it parses above 10; `textflags` only prints at >= 1.5
    for src in [
        "digraph G { xdotversion=1.2; a }\n",
        "digraph G { xdotversion=1.4; a }\n",
        "digraph G { xdotversion=1.5; a }\n",
        "digraph G { xdotversion=1.7; a [label=<<B>x</B>>] }\n",
        "digraph G { a [peripheries=0] }\n",
        "digraph G { a [width=2, height=1.5] }\n",
    ] {
        for f in ["-Txdot", "-Txdot1.2", "-Tjson"] {
            assert_same(&["-Kdot", f], src);
        }
    }
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn json_structures_the_draw_attributes() {
    // write_xdots (:309-340) parses each attribute into `ops`; an empty
    // value prints nothing, an unparseable one warns and prints nothing
    for src in [
        "digraph G { a -> b [label=\"e\"] }\n",
        "digraph G { subgraph cluster_x { label=\"c\"; a } }\n",
        "digraph G { a [shape=record, label=\"a|b\"] }\n",
        "digraph G { a [style=filled, fillcolor=\"red:blue\"] }\n",
        "digraph G { a [label=<<B>x</B>>] }\n",
        "digraph G { a -> b [dir=both, arrowhead=vee, arrowtail=inv] }\n",
    ] {
        for f in ["-Tjson", "-Tjson0"] {
            for e in ["dot", "neato", "nop2"] {
                assert_same(&["-K", e, f], src);
            }
        }
    }
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn non_ascii_text_spans_count_model_characters() {
    // The model holds one `char` per input byte, so C's `strlen` on a UTF-8
    // label counts bytes.  `parseString` (xdot.c:112-143) reads that many
    // *characters*, and `stoj` re-emits them; walking a Rust `&str` by byte
    // instead truncates the text to a third of its length.
    for src in [
        "digraph G { a [label=\"\u{4e0b}\u{99c4}\u{914d}\u{5217}\"] }\n",
        "digraph G { a -> b [label=\"\u{65b0}\u{4e0b}\u{99c4}\u{914d}\u{5217}\"] }\n",
        "digraph G { label=\"\u{4e0b}\u{99c4}\u{914d}\u{5217}\u{306e}\u{6d3e}\u{751f}\u{56f3}\" }\n",
        "digraph G { a [label=\"caf\u{e9}\"] }\n",
    ] {
        for f in ["-Txdot", "-Txdot1.4", "-Tjson", "-Tjson0"] {
            assert_same(&["-Kdot", f], src);
        }
    }
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn a_degenerate_drawing_takes_the_user_size_as_its_page() {
    // init_job_viewport (emit.c:3378-3382): when a job box axis is 0 the
    // user's `size` replaces it *before* the view is scaled.  The dot core's
    // pad is 0, so a nop run with no layout measures 0x0 and the background
    // polygon reaches the page box (+-252 for size="7,7") instead of
    // collapsing to the origin.
    for src in [
        "digraph G { size=\"7,7\"; }\n",
        "digraph G { size=\"7,7\"; a -> b; }\n",
        "digraph G { size=\"2,3\"; a [pos=\"0,0\"] }\n",
    ] {
        for e in ["nop", "nop1", "nop2"] {
            assert_same(&["-K", e, "-Txdot"], src);
            assert_same(&["-K", e, "-Tjson"], src);
        }
    }
}
