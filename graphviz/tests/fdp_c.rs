//! Live-oracle pins for the fdp engine (M2 W7) — the spec's pin map
use std::path::PathBuf;
use std::process::{Command, Stdio};
fn oracle() -> PathBuf {
    let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    path.push("..");
    path.push("cross-validate");
    path.push("ref-root");
    path.push("bin");
    path.push("dot");
    assert!(
        path.is_file(),
        "the fdp pins are oracle-required: reference binary {} not found \
         (build it with `bash cross-validate/build-ref.sh`)",
        path.display()
    );
    path
}
fn run_ref(args: &[&str], stdin: &[u8]) -> std::process::Output {
    let mut cmd = Command::new(oracle());
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().expect("spawn reference");
    use std::io::Write as _;
    child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(stdin)
        .expect("write stdin");
    child.wait_with_output().expect("wait")
}
fn run_mine(args: &[&str], stdin: &[u8]) -> std::process::Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_dot"));
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().expect("spawn port");
    use std::io::Write as _;
    child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(stdin)
        .expect("write stdin");
    child.wait_with_output().expect("wait")
}
fn code(out: &std::process::Output) -> i32 {
    match out.status.code() {
        Some(c) => c,
        None => {
            use std::os::unix::process::ExitStatusExt as _;
            out.status
                .signal()
                .map(|s| 128 + s)
                .expect("neither code nor signal")
        }
    }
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
fn p1_empty_graph_box() {
    let src = "graph {}\n";
    assert_same(&["-Kfdp", "-Tcanon"], src);
    assert_same(&["-Kfdp", "-Tplain"], src);
    let plain =
        String::from_utf8_lossy(&run_ref(&["-Kfdp", "-Tplain"], src.as_bytes()).stdout).to_string();
    assert!(
        plain.starts_with("graph 1 0.75 0.5\n"),
        "the empty arm's box, got {plain:?}"
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn p2_default_run_is_deterministic() {
    let src = "graph { a -- b; b -- c; c -- d; }\n";
    let r1 = run_ref(&["-Kfdp", "-Tplain"], src.as_bytes());
    let r2 = run_ref(&["-Kfdp", "-Tplain"], src.as_bytes());
    assert_eq!(r1.stdout, r2.stdout, "the reference diverges across runs");
    assert_same(&["-Kfdp", "-Tplain"], src);
    assert_same(&["-Kfdp", "-Tcanon"], src);
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn p5_start_digit_is_deterministic() {
    let src = "graph { a -- b; a -- c; start=123 }\n";
    let r1 = run_ref(&["-Kfdp", "-Tplain"], src.as_bytes());
    let r2 = run_ref(&["-Kfdp", "-Tplain"], src.as_bytes());
    assert_eq!(r1.stdout, r2.stdout);
    assert_same(&["-Kfdp", "-Tplain"], src);
}
#[test]
#[ignore = "oracle shape-pin; run in the wave gate (cargo test -- --ignored)"]
fn p3_start_self_warns() {
    let src = "graph { a -- b; start=self }\n";
    let theirs = run_ref(&["-Kfdp", "-Tplain"], src.as_bytes());
    let ours = run_mine(&["-Kfdp", "-Tplain"], src.as_bytes());
    assert_eq!(code(&theirs), 0);
    assert_eq!(code(&ours), 0);
    let ref_err = String::from_utf8_lossy(&theirs.stderr);
    let our_err = String::from_utf8_lossy(&ours.stderr);
    assert!(
        ref_err.contains("fdp does not support start=self - ignoring"),
        "ref stderr {ref_err:?}"
    );
    assert_eq!(
        ref_err, our_err,
        "the stderr (the warning) must match byte-for-byte"
    );
}
#[test]
#[ignore = "oracle shape-pin; run in the wave gate (cargo test -- --ignored)"]
fn p4_start_regular_is_silent() {
    let src = "graph { a -- b; start=regular }\n";
    let theirs = run_ref(&["-Kfdp", "-Tplain"], src.as_bytes());
    let ours = run_mine(&["-Kfdp", "-Tplain"], src.as_bytes());
    assert_eq!(code(&theirs), 0);
    assert_eq!(code(&ours), 0);
    assert!(theirs.stderr.is_empty(), "ref stderr {:?}", theirs.stderr);
    assert_eq!(theirs.stderr, ours.stderr);
}
#[test]
#[ignore = "oracle shape-pin; run in the wave gate (cargo test -- --ignored)"]
fn p6_start_random_writeback() {
    let src = "graph { a -- b; start=random }\n";
    let theirs = run_ref(&["-Kfdp", "-Tcanon"], src.as_bytes());
    let ours = run_mine(&["-Kfdp", "-Tcanon"], src.as_bytes());
    assert_eq!(code(&theirs), code(&ours));
    let re = String::from_utf8_lossy(&theirs.stdout);
    let oe = String::from_utf8_lossy(&ours.stdout);
    let re_attr = re
        .lines()
        .find(|l| l.contains("start="))
        .expect("the ref writes start=<n>");
    let oe_attr = oe
        .lines()
        .find(|l| l.contains("start="))
        .expect("the port writes start=<n>");
    let digits = |s: &str| -> String {
        let v = s.split("start=").nth(1).unwrap_or("");
        let end = v.find(|c: char| !c.is_ascii_digit()).unwrap_or(v.len());
        v[..end].to_string()
    };
    let re_val = digits(re_attr);
    let oe_val = digits(oe_attr);
    assert!(!re_val.is_empty(), "ref start value {re_attr:?}");
    assert!(!oe_val.is_empty(), "port start value {oe_attr:?}");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn p7_two_non_comparable_clusters() {
    let src = "digraph { a -> b; subgraph cluster_1 { a } subgraph cluster_2 { a } }\n";
    let theirs = run_ref(&["-Kfdp", "-Tcanon"], src.as_bytes());
    let ours = run_mine(&["-Kfdp", "-Tcanon"], src.as_bytes());
    assert_eq!(code(&theirs), 1, "the agerr counter folds into the exit");
    assert_eq!(code(&ours), 1);
    let ref_err = String::from_utf8_lossy(&theirs.stderr);
    let our_err = String::from_utf8_lossy(&ours.stderr);
    assert!(ref_err.contains("Error: node \"a\" is contained in two non-comparable clusters \"cluster_2\" and \"cluster_1\""), "the exact message, got {ref_err:?}");
    assert_eq!(ref_err, our_err);
    assert_eq!(
        String::from_utf8_lossy(&theirs.stdout),
        String::from_utf8_lossy(&ours.stdout)
    );
    assert!(
        theirs.stdout.is_empty(),
        "16.1.3 aborts before emitting output"
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn p8_pos_parse_warning() {
    let src = "graph { a [pos=\"1,xyz\"] b; a -- b }\n";
    assert_same(&["-Kfdp", "-Tcanon"], src);
    let theirs = run_ref(&["-Kfdp", "-Tcanon"], src.as_bytes());
    let err = String::from_utf8_lossy(&theirs.stderr);
    assert!(
        err.contains("Warning: node a, position 1,xyz, expected two floats"),
        "got {err:?}"
    );
    assert_eq!(code(&theirs), 0);
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn p9_prism_degradation_matches_reference() {
    let src = "graph { a [pos=\"0,0!\"] b [pos=\"0,0!\"] a -- b }\n";
    let theirs = run_ref(&["-Kfdp", "-Tplain"], src.as_bytes());
    let ours = run_mine(&["-Kfdp", "-Tplain"], src.as_bytes());
    assert_eq!(code(&theirs), 0);
    assert_eq!(code(&ours), 0);
    assert_eq!(
        String::from_utf8_lossy(&theirs.stdout),
        String::from_utf8_lossy(&ours.stdout)
    );
    assert_eq!(
        String::from_utf8_lossy(&theirs.stderr),
        String::from_utf8_lossy(&ours.stderr)
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn pin_attr_and_bang_agree() {
    let bang = "graph { a [pos=\"1,1!\"] b [pos=\"2,2\"] a -- b }\n";
    let attr = "graph { a [pos=\"1,1\" pin=true] b [pos=\"2,2\"] a -- b }\n";
    assert_same(&["-Kfdp", "-Tcanon"], bang);
    assert_same(&["-Kfdp", "-Tcanon"], attr);
}
#[test]
#[ignore = "oracle crash-shape pin; run in the wave gate (cargo test -- --ignored)"]
fn p10_name_collision_crash_pin() {
    let src = "graph { subgraph cluster_x { c } cluster_x; }\n";
    let theirs = run_ref(&["-Kfdp", "-Tcanon"], src.as_bytes());
    let ours = run_mine(&["-Kfdp", "-Tcanon"], src.as_bytes());
    assert_eq!(code(&theirs), 134, "the reference's SIGABRT");
    assert!(theirs.stdout.is_empty(), "no byte oracle exists");
    let ref_err = String::from_utf8_lossy(&theirs.stderr);
    assert!(
        ref_err.contains("bitarray_get: Assertion `index < self.size_bits"),
        "the live assert text, got {ref_err:?}"
    );
    assert_eq!(
        code(&ours),
        101,
        "the sanctioned rc-101 abort, got {}",
        code(&ours)
    );
    assert!(ours.stdout.is_empty(), "zero stdout on the abort");
    let our_err = String::from_utf8_lossy(&ours.stderr);
    assert!(
        our_err.contains("comp.c:70-131") && our_err.contains("bitarray.h:66"),
        "both C anchors on stderr, got {our_err:?}"
    );
}
#[test]
#[ignore = "oracle crash-shape pin; run in the wave gate (cargo test -- --ignored)"]
fn p11_compound_ports_crash_pin() {
    let src =
        "graph { cluster_a -- x; cluster_a -- x; subgraph cluster_a { p; } splines=compound }\n";
    let theirs = run_ref(&["-Kfdp", "-Tcanon"], src.as_bytes());
    let ours = run_mine(&["-Kfdp", "-Tcanon"], src.as_bytes());
    assert_eq!(code(&theirs), 134, "the reference's SIGABRT");
    assert!(theirs.stdout.is_empty(), "no byte oracle exists");
    let ref_err = String::from_utf8_lossy(&theirs.stderr);
    assert!(
        ref_err.contains("gv_list_get_: Assertion `index < list.size"),
        "the live assert text, got {ref_err:?}"
    );
    assert_eq!(code(&ours), 101, "the sanctioned rc-101 abort");
    assert!(ours.stdout.is_empty(), "zero stdout on the abort");
    let our_err = String::from_utf8_lossy(&ours.stderr);
    assert!(
        our_err.contains("clusteredges.c:227") && our_err.contains("list.c:211"),
        "both C anchors on stderr, got {our_err:?}"
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn p12_cluster_edge_round_trip() {
    let src = "graph { cluster_a -- cluster_b; cluster_a -- x; subgraph cluster_a { p; q; } subgraph cluster_b { r; } }\n";
    assert_same(&["-Kfdp", "-Tcanon"], src);
    let theirs = run_ref(&["-Kfdp", "-Tcanon"], src.as_bytes());
    assert!(theirs.stderr.is_empty(), "no rejection warnings");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn nested_cluster_recursion() {
    let src = "graph { subgraph cluster_outer { subgraph cluster_inner { p; q; p -- q; } r; r -- p; } b; cluster_outer -- b [len=1]; }\n";
    assert_same(&["-Kfdp", "-Tcanon"], src);
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn coords_box_pins() {
    let src = "graph { coords=\"0,0,4,4!\" subgraph cluster_a { p; q; p -- q; } }\n";
    assert_same(&["-Kfdp", "-Tcanon"], src);
    let src2 = "graph { coords=\"0,0,4,4?\" subgraph cluster_a { p; q; p -- q; } }\n";
    assert_same(&["-Kfdp", "-Tcanon"], src2);
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn l_flag_corners() {
    assert_same(&["-Kfdp", "-Lbad", "-Tcanon"], "graph { a -- b }\n");
    let src = "graph { a -- b }\n";
    let theirs = run_ref(&["-Kfdp", "-Lmabc", "-Tcanon"], src.as_bytes());
    let ours = run_mine(&["-Kfdp", "-Lmabc", "-Tcanon"], src.as_bytes());
    assert_eq!(code(&theirs), 1, "the bad-value error folds into the exit");
    assert_eq!(code(&ours), 1);
    let ref_err = String::from_utf8_lossy(&theirs.stderr);
    let our_err = String::from_utf8_lossy(&ours.stderr);
    let first = |s: &str| s.lines().next().unwrap_or("").to_string();
    assert_eq!(
        first(&ref_err),
        first(&our_err),
        "the error line (the usage's argv0 is per-binary)"
    );
    assert!(our_err.contains("Usage:"), "the usage dump follows");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn l_g_grid_off_differs() {
    let src = "graph { a -- b; b -- c; c -- a; d; }\n";
    let dflt = run_ref(&["-Kfdp", "-Tplain"], src.as_bytes())
        .stdout
        .clone();
    let nogrid = run_ref(&["-Kfdp", "-Lg", "-Tplain"], src.as_bytes())
        .stdout
        .clone();
    assert_ne!(dflt, nogrid, "the grid path's bytes differ from -Lg's");
    assert_same(&["-Kfdp", "-Lg", "-Tplain"], src);
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn l_n_split_at_pass1() {
    let src = "graph { a -- b; b -- c; }\n";
    assert_same(&["-Kfdp", "-Ln100", "-Tplain"], src);
    assert_same(&["-Kfdp", "-Ln300", "-Tplain"], src);
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn k_family_corners() {
    assert_same(&["-Kfdp", "-Tcanon"], "graph { K=1.0 a -- b; b -- c; }\n");
    assert_same(
        &["-Kfdp", "-Tcanon"],
        "graph { a -- b [len=-5]; b -- c; }\n",
    );
    assert_same(
        &["-Kfdp", "-Tcanon"],
        "graph { a -- b [weight=-5]; b -- c; }\n",
    );
    assert_same(&["-Kfdp", "-Tcanon"], "graph { T0=0 a -- b; b -- c; }\n");
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn rankdir_is_inert() {
    let src = "graph { a -- b; b -- c; }\n";
    let plain = run_ref(&["-Kfdp", "-Tplain"], src.as_bytes())
        .stdout
        .clone();
    let lr = run_ref(&["-Kfdp", "-Tplain", "-Grankdir=LR"], src.as_bytes())
        .stdout
        .clone();
    assert_eq!(plain, lr, "rankdir must not move a byte under fdp");
    assert_same(&["-Kfdp", "-Tplain", "-Grankdir=LR"], src);
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn splines_empty_drops_plain_edges() {
    let src = "graph { a -- b; splines=\"\" }\n";
    assert_same(&["-Kfdp", "-Tplain"], src);
    let plain =
        String::from_utf8_lossy(&run_ref(&["-Kfdp", "-Tplain"], src.as_bytes()).stdout).to_string();
    assert!(
        !plain.contains("\nedge "),
        "the unrouted edges drop from plain, got {plain:?}"
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn splines_spelling_warning() {
    let src = "graph { a -- b; splines=xyz }\n";
    let theirs = run_ref(&["-Kfdp", "-Tplain"], src.as_bytes());
    let ours = run_mine(&["-Kfdp", "-Tplain"], src.as_bytes());
    assert_eq!(code(&theirs), code(&ours));
    let ref_err = String::from_utf8_lossy(&theirs.stderr);
    assert!(
        ref_err.contains("Unknown \"splines\" value"),
        "got {ref_err:?}"
    );
    assert_eq!(ref_err, String::from_utf8_lossy(&ours.stderr));
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn overlap_spellings() {
    assert_same(
        &["-Kfdp", "-Tplain"],
        "graph { a -- b; b -- c; overlap=\"0:true\" }\n",
    );
    assert_same(
        &["-Kfdp", "-Tplain"],
        "graph { a -- b; b -- c; overlap=true }\n",
    );
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn multiedge_cluster_ports() {
    let src = "graph { subgraph cluster_a { p; q; } subgraph cluster_b { r; s; } cluster_a -- cluster_b [len=1]; cluster_a -- cluster_b; p -- r; }\n";
    assert_same(&["-Kfdp", "-Tcanon"], src);
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn polygon_ring_zero_is_poly_sides() {
    for shape in ["octagon", "triangle", "hexagon", "diamond", "note"] {
        let src = format!(
            "digraph G {{ graph [overlap=false]; a [shape={}]; b; a->b }}\n",
            shape
        );
        assert_same(&["-Kfdp", "-Tdot"], &src);
        assert_same(&["-Kfdp", "-Tplain"], &src);
    }
}
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn numeric_ratio_scales_the_box() {
    let src = "graph G { graph [ratio=0.5]; a -- b; b -- c }\n";
    assert_same(&["-Kfdp", "-Tplain"], src);
    assert_same(&["-Kfdp", "-Tdot"], src);
    let plain =
        String::from_utf8_lossy(&run_ref(&["-Kfdp", "-Tplain"], src.as_bytes()).stdout).to_string();
    assert!(
        plain.starts_with("graph 1 3.6593 1.8296"),
        "the R_VALUE arm must stretch x to the target aspect, got {plain:?}"
    );
}
