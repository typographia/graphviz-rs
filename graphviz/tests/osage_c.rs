//! Live-oracle pins for the osage engine (M2 W3) — the 8 ratified corners
use std::path::{Path, PathBuf};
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
        "the osage pins are oracle-required: reference binary {} not found \
         (build it with `bash cross-validate/build-ref.sh`)",
        path.display()
    );
    path
}
fn run_ref(args: &[&str], stdin: &[u8]) -> std::process::Output {
    run_in(Command::new(oracle()), args, stdin)
}
fn run_mine(args: &[&str], stdin: &[u8]) -> std::process::Output {
    run_in(Command::new(env!("CARGO_BIN_EXE_dot")), args, stdin)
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
fn code(out: &std::process::Output) -> i32 {
    out.status.code().unwrap_or(-1)
}
fn assert_same(args: &[&str], src: &str) {
    let theirs = run_ref(args, src.as_bytes());
    let ours = run_mine(args, src.as_bytes());
    assert_eq!(code(&theirs), code(&ours), "exit code differs for {args:?}");
    assert_eq!(
        String::from_utf8_lossy(&theirs.stdout),
        String::from_utf8_lossy(&ours.stdout),
        "stdout differs for {args:?}"
    );
    assert_eq!(
        String::from_utf8_lossy(&theirs.stderr),
        String::from_utf8_lossy(&ours.stderr),
        "stderr differs for {args:?}"
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn packmode_aspect_is_a_loud_defined_abort() {
    let src = "graph { a; b }\n";
    let theirs = run_ref(&["-Kosage", "-Tcanon", "-Gpackmode=aspect"], src.as_bytes());
    assert!(
        theirs.status.code().is_none(),
        "the reference must die on a SIGNAL (SIGSEGV, rc 139) — the missing byte oracle, got {}",
        theirs.status
    );
    assert!(
        theirs.stdout.is_empty(),
        "the reference's crash emits no stdout bytes"
    );
    let ours = run_mine(&["-Kosage", "-Tcanon", "-Gpackmode=aspect"], src.as_bytes());
    assert_eq!(code(&ours), 101, "the port aborts loudly (rc 101)");
    assert!(ours.stdout.is_empty(), "zero stdout on the abort");
    let err = String::from_utf8_lossy(&ours.stderr);
    assert!(
        err.contains("osageinit.c:143-146") && err.contains("pack.c:930-940"),
        "the abort names both C anchors: {err}"
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn sortv_warning_has_no_trailing_newline() {
    let src = "graph { a; b }";
    let theirs = run_ref(
        &["-Kosage", "-Tcanon", "-Gpackmode=array_u"],
        src.as_bytes(),
    );
    let ours = run_mine(
        &["-Kosage", "-Tcanon", "-Gpackmode=array_u"],
        src.as_bytes(),
    );
    assert_eq!(code(&theirs), code(&ours));
    assert_eq!(theirs.stdout, ours.stdout, "canon bytes");
    assert_eq!(theirs.stderr, ours.stderr, "warning bytes");
    let err = String::from_utf8_lossy(&theirs.stderr);
    assert!(err.starts_with("Warning: Graph %1 has array packing with user values but no \"sortv\" attributes are defined."), "the warning's exact bytes: {err:?}");
    assert!(
        !err.contains("defined.\n"),
        "NO trailing newline — the canon output continues on the same line: {err:?}"
    );
    let out = String::from_utf8_lossy(&theirs.stdout);
    assert!(out.starts_with("graph {"), "canon follows on the same line");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn dual_claim_corner_is_transcribed_arithmetic() {
    let src = "graph { subgraph cluster_x { a } subgraph cluster_y { a } }\n";
    assert_same(&["-Kosage", "-Tcanon"], src);
    assert_same(&["-Kosage", "-Tsvg"], src);
    assert_same(&["-Kosage", "-Tdot"], src);
    assert_same(&["-Kosage", "-Tplain"], src);
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn splines_empty_routes_nothing() {
    let src = "graph { splines=\"\"; a -- b; b -- c }\n";
    assert_same(&["-Kosage", "-Tcanon"], src);
    assert_same(&["-Kosage", "-Tsvg"], src);
    assert_same(&["-Kosage", "-Tdot"], src);
    assert_same(&["-Kosage", "-Tplain"], src);
    let theirs_noroute = run_ref(&["-Kosage", "-Tcanon"], b"graph { a -- b; b -- c }\n");
    let ours_noroute = run_mine(&["-Kosage", "-Tcanon"], b"graph { a -- b; b -- c }\n");
    assert_eq!(theirs_noroute.stdout, ours_noroute.stdout);
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn margin_touch_warning_is_always_on() {
    for f in [
        "cross-validate/corpus/ngk10_4.gv",
        "cross-validate/corpus/oldarrows.gv",
    ] {
        let src = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(f))
            .expect("corpus file");
        assert!(src.contains("splines=true"), "{f} drives the obstacle path");
        let theirs = run_ref(&["-Kosage", "-Tsvg"], src.as_bytes());
        let ours = run_mine(&["-Kosage", "-Tsvg"], src.as_bytes());
        assert_eq!(code(&theirs), 0);
        assert_eq!(code(&ours), 0);
        let err = String::from_utf8_lossy(&theirs.stderr);
        assert!(err.contains("Warning: some nodes with margin (3.20,3.20) touch - falling back to straight line edges\n"), "the exact always-on warning: {err:?}");
        assert_eq!(theirs.stderr, ours.stderr, "{f} stderr");
        assert_eq!(theirs.stdout, ours.stdout, "{f} svg");
    }
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn ratio_two_scales_y_through_the_round_trip() {
    let src = "graph { ratio=2; a; b }\n";
    assert_same(&["-Kosage", "-Tsvg"], src);
    assert_same(&["-Kosage", "-Tdot"], src);
    assert_same(&["-Kosage", "-Tplain"], src);
    assert_same(&["-Kosage", "-Tcanon"], src);
    for ratio in ["auto", "compress", "0.5", "fill"] {
        let src = format!("graph {{ ratio={ratio}; a; b }}\n");
        assert_same(&["-Kosage", "-Tsvg"], &src);
        assert_same(&["-Kosage", "-Tdot"], &src);
    }
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn sortv_u_orders_the_array() {
    let src = concat!(
        "graph { packmode=array_u;\n",
        " a [sortv=3]; b [sortv=1]; c [sortv=2]; d [sortv=1];\n",
        " a -- b; c -- d }\n"
    );
    assert_same(&["-Kosage", "-Tsvg"], src);
    assert_same(&["-Kosage", "-Tdot"], src);
    assert_same(&["-Kosage", "-Tplain"], src);
    let src = concat!(
        "graph { packmode=array_u;\n",
        " a [sortv=-5]; b [sortv=abc]; c [sortv=99999999999]; d;\n",
        " e [sortv=\" 2\"]; a -- b; c -- d; d -- e }\n"
    );
    assert_same(&["-Kosage", "-Tsvg"], src);
    assert_same(&["-Kosage", "-Tdot"], src);
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn zero_node_cluster_gets_the_18pt_box() {
    let src = "graph { subgraph cluster_e {} z }\n";
    assert_same(&["-Kosage", "-Tcanon"], src);
    assert_same(&["-Kosage", "-Tsvg"], src);
    assert_same(&["-Kosage", "-Tdot"], src);
    assert_same(&["-Kosage", "-Tplain"], src);
    let theirs = run_ref(&["-Kosage", "-Tdot"], src.as_bytes());
    let text = String::from_utf8_lossy(&theirs.stdout);
    assert!(
        text.contains("bb=\"58,9,76,27\""),
        "the 18x18 empty-level box in the cluster attach: {text}"
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn splines_ortho_routes_for_real() {
    let src = "graph { splines=ortho; a; b; c; a -- b; b -- c; a -- c }\n";
    for fmt in ["-Tsvg", "-Tcanon", "-Tdot", "-Tplain"] {
        assert_same(&["-Kosage", fmt], src);
    }
    let src = "graph { splines=ortho; a }\n";
    for fmt in ["-Tsvg", "-Tcanon", "-Tplain"] {
        assert_same(&["-Kosage", fmt], src);
    }
    let src = "graph { splines=ortho; a -- a }\n";
    for fmt in ["-Tsvg", "-Tcanon", "-Tplain"] {
        assert_same(&["-Kosage", fmt], src);
    }
    let src = "graph { splines=ortho; a; b; c; a -- a; b -- b; a -- b; b -- c; c -- c }\n";
    for fmt in ["-Tsvg", "-Tcanon", "-Tplain"] {
        assert_same(&["-Kosage", fmt], src);
    }
    let src = "digraph { splines=ortho; a -> b; b -> c; c -> a; a -> c; b -> a [taillabel=t] }\n";
    for fmt in ["-Tsvg", "-Tcanon", "-Tplain"] {
        assert_same(&["-Kosage", fmt], src);
    }
    let src = "graph { splines=curved; a; b; c; a -- b; b -- c; a -- c }\n";
    for fmt in ["-Tsvg", "-Tcanon", "-Tplain"] {
        assert_same(&["-Kosage", fmt], src);
    }
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn cluster_labels_and_borders_byte_match() {
    let src = concat!(
        "graph { label=\"G\";\n",
        " subgraph cluster_c { label=\"C\"; a; b }\n",
        " c -- d }\n"
    );
    for fmt in ["-Tsvg", "-Tcanon", "-Tdot", "-Tplain"] {
        assert_same(&["-Kosage", fmt], src);
    }
    let src = concat!(
        "graph { subgraph cluster_c { label=\"C\"; labelloc=b; labeljust=r; a; b }\n",
        " c -- d }\n"
    );
    assert_same(&["-Kosage", "-Tsvg"], src);
    assert_same(&["-Kosage", "-Tdot"], src);
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn record_shapes_and_multiedge_fans_byte_match() {
    let src = concat!(
        "graph { node [shape=record];\n",
        " a [label=\"<f0>name|<f1>decl\"]; b [label=\"x|y\"]; a -- b }\n"
    );
    for fmt in ["-Tsvg", "-Tcanon", "-Tdot"] {
        assert_same(&["-Kosage", fmt], src);
    }
    let src = "graph { a -- b; a -- b; a -- b; b -- a }\n";
    for fmt in ["-Tsvg", "-Tdot", "-Tplain"] {
        assert_same(&["-Kosage", fmt], src);
    }
    let src = "graph { a; a }\n";
    for fmt in ["-Tsvg", "-Tdot", "-Tplain"] {
        assert_same(&["-Kosage", fmt], src);
    }
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn rankdir_is_inert_and_no_model_write_happens() {
    for rd in ["LR", "RL", "BT"] {
        let src = format!("graph {{ rankdir={rd}; a -- b; c }}\n");
        assert_same(&["-Kosage", "-Tsvg"], &src);
        assert_same(&["-Kosage", "-Tdot"], &src);
        assert_same(&["-Kosage", "-Tplain"], &src);
    }
    let src = "digraph { a -> b [shape=box]; subgraph cluster_c { c } }\n";
    assert_same(&["-Kosage", "-Tcanon"], src);
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn label_positioning_matches_the_reference() {
    let src = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("cross-validate/corpus/states.gv"),
    )
    .expect("corpus file");
    for fmt in ["-Tsvg", "-Tplain"] {
        assert_same(&["-Kosage", fmt], &src);
    }
    let src = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("cross-validate/corpus/arrows.gv"),
    )
    .expect("corpus file");
    assert_same(&["-Kosage", "-Tsvg"], &src);
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn record_penwidth_grows_the_clip_box() {
    for pw in ["0.5", "1", "1.5", "2", "2.6", "4"] {
        let src = format!(
            "digraph G {{ n1 [shape=record,penwidth={pw}]; n0; n2; n1 -> n0; n1 -> n2 }}\n"
        );
        assert_same(&["-Kosage", "-Tplain"], &src);
        assert_same(&["-Kosage", "-Tdot"], &src);
    }
    for pw in ["0", "2.5"] {
        let src = format!("digraph G {{ n1 [shape=octagon,penwidth={pw}]; n0; n1 -> n0 }}\n");
        assert_same(&["-Kosage", "-Tplain"], &src);
    }
}
