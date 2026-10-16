//! Live-oracle pins for the sfdp engine (M2 W8) — every byte expectation
//! comes from the reference build (`cross-validate/ref-root/bin/dot`,
//! 16.1.0), NOT from the port; an absent reference is a panic with
//! instructions, never a skip (the fdp_c.rs pattern).

use std::path::PathBuf;
use std::process::{Command, Stdio};

/// The reference binary, resolved under the repo root; PANICS when absent.
fn oracle() -> PathBuf {
    let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    path.push("..");
    path.push("cross-validate");
    path.push("ref-root");
    path.push("bin");
    path.push("dot");
    assert!(
        path.is_file(),
        "the sfdp pins are oracle-required: reference binary {} not found \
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

/// The ε = 0 byte gate: exit code, stdout AND stderr against the reference.
fn assert_same(args: &[&str], src: &str) {
    let theirs = run_ref(args, src.as_bytes());
    let ours = run_mine(args, src.as_bytes());
    assert_eq!(theirs.status.code(), ours.status.code(), "exit code differs for {args:?}");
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

/// Heawood's transitive 6-net (corpus/Heawood.gv, embedded verbatim): the
/// wheel + the seven len=2.5 internal edges.
const HEAWOOD: &str = r#"
graph "Heawood" {
	node [
		fontname = "Arial"
		label = "\N"
		shape = "circle"
		width = "0.50000"
		height = "0.500000"
		color = "black"
	]
	edge [
		color = "black"
	]
	"0" -- "1" -- "2" -- "3" -- "4" -- "5" -- "6" -- "7" -- "8" -- "9" -- "10" -- "11" -- "12" -- "13" -- "0";
	"0" -- "5" [len = 2.5];
	"2" -- "7" [len = 2.5];
	"4" -- "9" [len = 2.5];
	"6" -- "11" [len = 2.5];
	"8" -- "13" [len = 2.5];
	"10" -- "1" [len = 2.5];
	"12" -- "3" [len = 2.5];
}
"#;

/// The FAST-kernel regression pin: `-Gquadtree=fast` drives
/// QuadTree_get_repulsive_force's interact ladder (QuadTree.c:158-243),
/// whose final `!l2` arm the port had polarity-inverted as
/// `debug_assert!(!n2_empty)` — the assert fired on a C-reachable,
/// C-handled state (q1 leaf, q2 internal, equal widths) and panicked the
/// port (rc 101, empty output) where the reference exits rc 1 with
/// complete output.  Byte-compares live against the reference; on the
/// pre-fix binary this pin FAILS ON BASE with the panic (the pin-fails-
/// on-BASE law — the panic IS the BASE failure).
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn quadtree_fast_heawood_interact_ladder() {
    assert_same(&["-Ksfdp", "-Tdot", "-Gquadtree=fast"], HEAWOOD);
}

/// The HYBRID ladder rides the same interact code above the 10000-node
/// gate only in the fast arm — pin the default scheme on Heawood too so
/// the plain NORMAL path stays anchored.
#[test]
#[ignore = "oracle byte-pin; run in the wave gate (cargo test -- --ignored)"]
fn quadtree_default_heawood() {
    assert_same(&["-Ksfdp", "-Tdot"], HEAWOOD);
}
