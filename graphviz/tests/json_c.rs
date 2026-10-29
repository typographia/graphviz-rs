//! Live-oracle pins for `-Tjson0` and `-Tdot_json`
//! (gvrender_core_json.c's object-model dump).  Every byte expectation comes
//! from the reference build, not from the port; a failing pin is a port
//! defect (or a probe drift — verify against the C first, RULEBOOK §0.4).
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
        "the json pins are oracle-required: reference binary {} not found \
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
fn object_model_matches_the_reference() {
    // the header, the empty-graph shape, and the `only_clusters` early close
    for src in [
        "digraph G {}\n",
        "graph G {}\n",
        "strict digraph G {}\n",
        "digraph G { a }\n",
        "digraph G { a -> b }\n",
        "graph G { a -- b }\n",
        "digraph { a }\n",
    ] {
        for f in ["-Tjson0", "-Tdot_json"] {
            for e in ENGINES {
                assert_same(&["-K", e, f], src);
            }
        }
    }
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn gvid_assignment_follows_the_sequence_trees() {
    // ED_gid is node-major (head node, then creation), the output array is
    // AGSEQ order — the two disagree whenever an early-created edge leaves a
    // late node
    for src in [
        "digraph G { a->c; b->c; a->b }\n",
        "graph G { b -- c; a -- c; a -- b }\n",
        "digraph G { a; b; c; a->c; a->b }\n",
        "digraph G { b; a; a->b; b->a }\n",
        "graph G { c; a; a--c; c--a }\n",
        "graph G { c; a; a--b; b--c; a--c }\n",
        "graph G { b; a; a--b; b--a }\n",
    ] {
        assert_same(&["-Kdot", "-Tdot_json"], src);
    }
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn subgraphs_flatten_in_preorder() {
    for src in [
        "digraph G { subgraph cluster_x { a -> b } }\n",
        "digraph G { subgraph cluster_x { subgraph cluster_y { a } b } }\n",
        "digraph G { subgraph cluster_x {} a }\n",
        "digraph G { subgraph s1 { a } }\n",
        "digraph G { subgraph cluster_x { a } a -> b }\n",
        "digraph G { subgraph cluster_x { a } subgraph cluster_y { b } a -> b }\n",
        "digraph G { subgraph cluster_x { graph [label=\"c\"]; a } }\n",
        "digraph G { subgraph cluster_0 { a } subgraph cluster_1 { a } }\n",
        "graph G { subgraph cluster_x { a -- b } }\n",
    ] {
        for f in ["-Tjson0", "-Tdot_json"] {
            for e in ENGINES {
                assert_same(&["-K", e, f], src);
            }
        }
    }
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn attributes_escape_and_sort_like_stoj() {
    // `/` is escaped, `label` survives an empty value, every other empty
    // attribute is dropped, and the dict order is name order
    for src in [
        "digraph G { a [label=\"a/b\\\"c\"]; a -> b [label=\"x/y\"] }\n",
        "digraph G { a [label=\"\"]; b [label=\"\\\\N\"] }\n",
        "digraph G { rankdir=LR; node [shape=box]; a -> b -> c }\n",
        "digraph G { a [width=2, height=1.5]; a -> b }\n",
        "digraph G { a -> b [color=red, penwidth=3] }\n",
        "digraph G { a [tooltip=\"a&amp;b\"] }\n",
        "digraph G { a [color=red]; node [color=blue] }\n",
        "digraph G { a; node [color=red]; b }\n",
    ] {
        for f in ["-Tjson0", "-Tdot_json"] {
            assert_same(&["-Kdot", f], src);
        }
    }
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn latin1_values_convert_before_escaping() {
    // `stoj` runs `latin1ToUTF8` when `GD_charset` is latin1
    let src = "digraph G { graph [charset=latin1]; a [label=\"\\351\"] }\n";
    for f in ["-Tjson0", "-Tdot_json"] {
        assert_same(&["-Kdot", f], src);
    }
}

#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn json0_attaches_the_layout_rows() {
    // json0's begin hook is `attach_attrs` (gvrender_core_json.c:63); the
    // dot_json device is LAYOUT_NOT_REQUIRED (:778) and dumps the parse-time
    // attributes only
    let src = "digraph G { a -> b [label=\"e\"] }\n";
    for e in ENGINES {
        assert_same(&["-K", e, "-Tjson0"], src);
        assert_same(&["-K", e, "-Tdot_json"], src);
    }
}
