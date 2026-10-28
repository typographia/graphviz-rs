//! Live-oracle pins for the neato family's EXTERIOR port labels — the
//! `headlabel`/`taillabel` records `common_init_edge` builds at graph init
//! (utils.c:531-545), placed by `addXLabels` when `makePortLabels` did not run
//! (splines.c:1203-1219's `labelangle`/`labeldistance` gate is closed).
//!
//! The corpus cannot reach this: no corpus file carries a port label.  The
//! pins cover the three surfaces the gap showed up on —
//!
//! * the record's existence (`-Tdot`'s `head_lp`/`tail_lp`, output.c:387-396,
//!   emitted for an EXISTING record whether or not it is set);
//! * the placement (`addXLabels`' endpoint seed, postproc.c:531-556) across
//!   dot/gv/svg/plain and self-loops, undirected edges, clusters, ports and
//!   rankdir;
//! * `makePortLabels`' own arm (`labelangle`/`labeldistance`), which sets
//!   the record before `addXLabels` runs and must not be re-placed.
//!
//! The diagnostic pins are the same init walk's other half: C raises the
//! four label arms' html errors and that edge's `chkPort` warnings per edge,
//! in `agfstout` order (utils.c:509-568), so the two interleave on stderr;
//! the records are built ONCE, so an html error prints once (a self-loop used
//! to print it from every re-derivation site).

use std::path::PathBuf;
use std::process::{Command, Stdio};

/// The reference binary, resolved under the repo root; PANICS when absent
/// (oracle-required gate, the RULEBOOK §7.6 pattern).
fn oracle() -> PathBuf {
    let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    path.push("..");
    path.push("cross-validate");
    path.push("ref-root");
    path.push("bin");
    path.push("dot");
    assert!(
        path.is_file(),
        "the port-label pins are oracle-required: reference binary {} not found \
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

fn run_ref(args: &[&str], stdin: &[u8]) -> std::process::Output {
    run_in(Command::new(oracle()), args, stdin)
}

fn run_mine(args: &[&str], stdin: &[u8]) -> std::process::Output {
    run_in(Command::new(env!("CARGO_BIN_EXE_dot")), args, stdin)
}

fn code(out: &std::process::Output) -> i32 {
    out.status.code().unwrap_or(-1)
}

/// Asserts the port's exit code, stdout AND stderr equal the reference's
/// for one (args, source) pair — the ε = 0 byte gate.
fn assert_same(args: &[&str], src: &str) {
    let theirs = run_ref(args, src.as_bytes());
    let ours = run_mine(args, src.as_bytes());
    assert_eq!(
        code(&theirs),
        code(&ours),
        "exit code differs for {args:?} {src:?} (stderr: {} vs {})",
        String::from_utf8_lossy(&ours.stderr),
        String::from_utf8_lossy(&theirs.stderr),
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

/// `head_lp`/`tail_lp` exist and are placed for the whole neato family: the
/// init walk builds the records (whether or not `makePortLabels` placed
/// them) and `addXLabels` puts an unset one at the edge's head/tail point.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn head_and_tail_labels_are_placed_for_the_neato_family() {
    let cases = [
        "digraph { a -> b [headlabel=\"h\"] }\n",
        "digraph { a -> b [taillabel=\"t\"] }\n",
        "digraph { a -> b [headlabel=\"h\", taillabel=\"t\"] }\n",
        "digraph { a -> a [headlabel=\"h\", taillabel=\"t\"] }\n",
        "graph { a -- b [headlabel=\"h\"] }\n",
        "digraph { subgraph cluster_x { a -> b [headlabel=\"h\"] } }\n",
        "digraph { a -> b [headlabel=\"h\", headport=\"n\"] }\n",
        "digraph { a -> b [taillabel=\"t\", tailport=\"s\"] }\n",
        "digraph { rankdir=LR; a -> b [headlabel=\"h\"] }\n",
        "digraph { a -> b [headlabel=\"h\", labelfontsize=8, fontsize=20] }\n",
        "digraph { a -> b [headlabel=<<B>h</B>>] }\n",
        "digraph { concentrate=true; a -> b [headlabel=\"h\"]; a -> b [taillabel=\"t\"] }\n",
        "digraph { a -> b [label=\"L\", headlabel=\"h\", taillabel=\"t\", xlabel=\"x\"] }\n",
        "digraph { a -> b [headlabel=\"a very long head label\", taillabel=\"t\"] }\n",
    ];
    for src in cases {
        for eng in ["neato", "fdp", "sfdp"] {
            let k = format!("-K{eng}");
            for fmt in ["-Tdot", "-Tgv", "-Tsvg", "-Tplain"] {
                assert_same(&[k.as_str(), fmt], src);
            }
        }
    }
    // the record's existence is the attribute gate: `-Tdot` must carry
    // `head_lp` for an existing record even though `makePortLabels` never ran
    let theirs = run_ref(
        &["-Kneato", "-Tdot"],
        b"digraph { a -> b [headlabel=\"h\"] }\n",
    );
    let text = String::from_utf8_lossy(&theirs.stdout);
    assert!(text.contains("head_lp="), "{text}");
    assert!(text.contains("headlabel=h"), "{text}");
}

/// `makePortLabels` (splines.c:1203-1219 + place_portlabel :1314-1355): a
/// declared, non-empty `labelangle`/`labeldistance` sets the record during
/// routing, so `addXLabels` treats it as a fixed obstacle instead.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn labelangle_and_labeldistance_place_port_labels() {
    let cases = [
        "digraph { a -> b [headlabel=\"h\", labelangle=45] }\n",
        "digraph { a -> b [headlabel=\"h\", labeldistance=2] }\n",
        "digraph { a -> b [headlabel=\"h\", labelangle=0, labeldistance=1.5] }\n",
        "digraph { a -> b [taillabel=\"t\", labelangle=-30] }\n",
        "digraph { a -> b [headlabel=\"h\", labelangle=45]; b -> a [headlabel=\"g\", labelangle=45] }\n",
        "digraph { a -> a [headlabel=\"h\", taillabel=\"t\", labelangle=30, labeldistance=1.2] }\n",
    ];
    for src in cases {
        for eng in ["neato", "fdp", "sfdp"] {
            let k = format!("-K{eng}");
            for fmt in ["-Tdot", "-Tsvg", "-Tplain"] {
                assert_same(&[k.as_str(), fmt], src);
            }
        }
    }
}

/// `common_init_edge`'s diagnostics run at graph init, per edge: that edge's
/// four label arms (html errors, printed at raise time) and then its two
/// `chkPort` warnings, in `agfstout` order.  The records are built once, so
/// an html error prints exactly once (the self-loop case printed it from
/// every re-derivation site before this wave).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn init_edge_diagnostics_interleave_per_edge() {
    let cases = [
        // a port warning on the first edge, an html error on the second
        "digraph { a -> b [tailport=\"nosuch\"]; b -> c [headlabel=<<b>>] }\n",
        // the reverse: the error first, then the warning
        "digraph { a -> b [headlabel=<<b>>]; b -> c [tailport=\"nosuch\"] }\n",
        // the head label's html error must reach stderr at all
        "digraph { a -> b [headlabel=<<b>>] }\n",
        "digraph { a -> b [taillabel=<<i>>] }\n",
        // once, not once per re-derivation
        "digraph { a -> a [label=<<b>>] }\n",
        "digraph { a -> b [headlabel=<<b>>, taillabel=<<i>>] }\n",
    ];
    for src in cases {
        for eng in ["neato", "fdp", "sfdp"] {
            let k = format!("-K{eng}");
            assert_same(&[k.as_str(), "-Tdot"], src);
            assert_same(&[k.as_str(), "-Tplain"], src);
        }
    }
}
