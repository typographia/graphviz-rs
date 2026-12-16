//! Pins for the `gvgen` compatibility binary (cmd/tools/gvgen.c).
use std::process::Command;

fn run(args: &[&str]) -> (String, String, i32) {
    let out = Command::new(env!("CARGO_BIN_EXE_gvgen"))
        .args(args)
        .output()
        .expect("run gvgen");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        out.status.code().unwrap_or(-1),
    )
}

#[test]
fn generators_match_c_gvgen_basic_outputs() {
    let (out, err, code) = run(&["-p", "4", "-d"]);
    assert_eq!(code, 0);
    assert_eq!(err, "");
    assert_eq!(out, "digraph {\n  1 -> 2\n  2 -> 3\n  3 -> 4\n}\n");
    let (out, _, _) = run(&["-k", "3"]);
    assert_eq!(out, "graph {\n  1 -- 2\n  1 -- 3\n  2 -- 3\n}\n");
    let (out, _, _) = run(&["-g", "2,3", "-n", "n", "-N", "G"]);
    assert_eq!(
        out,
        "graph G{\n  n1 -- n2\n  n1 -- n4\n  n2 -- n3\n  n2 -- n5\n  n3 -- n6\n  n4 -- n5\n  n5 -- n6\n}\n"
    );
}

#[test]
fn random_tree_is_seed_deterministic() {
    let (a, _, ca) = run(&["-R", "20", "-u", "42"]);
    let (b, _, cb) = run(&["-R", "20", "-u", "42"]);
    assert_eq!((ca, cb), (0, 0));
    assert_eq!(a, b);
    assert!(a.starts_with("graph {\n"));
    assert!(a.ends_with("}\n"));
    // dense random graph exercised by upstream test_2640
    let (_, err, c) = run(&["-R", "20", "-u", "1967"]);
    assert_eq!((c, err.as_str()), (0, ""));
}

#[test]
fn help_and_bad_option_statuses() {
    let (out, _, code) = run(&["-?"]);
    assert_eq!(code, 0);
    assert!(out.starts_with("Usage:"));
    let (_, _, code) = run(&["-$"]);
    assert_eq!(code, 1);
    let (_, _, code) = run(&[]);
    assert_eq!(code, 1);
}
