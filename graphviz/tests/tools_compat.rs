//! Smoke pins for the ccomps / edgepaint / gvmap compatibility binaries.
use std::io::Write;
use std::process::{Command, Stdio};

fn run(bin: &str, args: &[&str], stdin: &str) -> (String, String, i32) {
    let mut child = Command::new(bin)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn tool");
    if let Err(err) = child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(stdin.as_bytes())
        && err.kind() != std::io::ErrorKind::BrokenPipe
    {
        panic!("write stdin: {err}");
    }
    let out = child.wait_with_output().expect("wait tool");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        out.status.code().unwrap_or(-1),
    )
}

#[test]
fn ccomps_usage_components_and_extract() {
    let ccomps = env!("CARGO_BIN_EXE_ccomps");
    let (out, err, code) = run(ccomps, &["-?"], "");
    assert_eq!(code, 0);
    assert!(format!("{out}{err}").starts_with("Usage:"));
    let (_, _, code) = run(ccomps, &["-$"], "");
    assert_eq!(code, 1);

    let graph = "digraph G { a -> b; c -> d; }\n";
    let (out, _, code) = run(ccomps, &[], graph);
    assert_eq!(code, 1);
    assert!(out.contains("subgraph G_cc_0"));
    assert!(out.contains("subgraph G_cc_1"));
    assert!(out.contains("a -> b;"));
    assert!(out.contains("c -> d;"));

    let (out, _, code) = run(ccomps, &["-X#1"], graph);
    assert_eq!(code, 0);
    assert!(out.contains("digraph G_cc_1"));
    assert!(out.contains("c -> d;"));

    let (_, _, code) = run(ccomps, &["-o", "/dev/null"], graph);
    assert_eq!(code, 1);
    let (out, _, code) = run(ccomps, &[], "digraph G { a -> b; b -> c; }\n");
    assert_eq!(code, 0);
    assert!(out.contains("subgraph G_cc_0"));
}

#[test]
fn edgepaint_options_validation_and_coloring() {
    let edgepaint = env!("CARGO_BIN_EXE_edgepaint");
    let (out, err, code) = run(edgepaint, &["-?"], "");
    assert_eq!(code, 0);
    assert!(format!("{out}{err}").to_lowercase().starts_with("usage:"));
    let (_, _, code) = run(edgepaint, &["-$"], "");
    assert_eq!(code, 1);
    let (_, _, code) = run(edgepaint, &["-rabbit"], "");
    assert_eq!(code, 1);

    let graph = "digraph {\n graph [bb=\"0,0,54,108\"];\n node [label=\"\\N\"];\n a [height=0.5, pos=\"27,90\", width=0.75];\n b [height=0.5, pos=\"27,18\", width=0.75];\n a -> b [pos=\"e,27,36.104 27,71.697 27,63.983 27,54.712 27,46.112\"];\n}\n";
    let (out, _, code) = run(edgepaint, &["--color_scheme=gray"], graph);
    assert_eq!(code, 0);
    assert!(out.contains("color=\"#000000\""));
    let (out2, _, code) = run(
        edgepaint,
        &["--angle=89.999", "--color_scheme=#00ff00,#0000ff"],
        graph,
    );
    assert_eq!(code, 0);
    assert_ne!(out, out2);
    let (_, _, code) = run(edgepaint, &["--lightness=80,10"], graph);
    assert_eq!(code, 1);
    let (_, _, code) = run(edgepaint, &["--color_scheme=bogus"], graph);
    assert_eq!(code, 1);
    let (_, err, code) = run(edgepaint, &["-o", "/a/nonexistent/path"], "");
    assert_eq!(code, 1);
    assert!(err.contains("edgepaint"));
    let (_, _, code) = run(edgepaint, &[], "digraph G { a -> b; }\n");
    assert_eq!(code, 1);
}

#[test]
fn gvmap_usage_and_position_validation() {
    let gvmap = env!("CARGO_BIN_EXE_gvmap");
    let (out, err, code) = run(gvmap, &["-?"], "");
    assert_eq!(code, 0);
    assert!(format!("{out}{err}").to_lowercase().starts_with("usage:"));
    let (_, _, code) = run(gvmap, &["-$"], "");
    assert_eq!(code, 1);
    let (out, _, code) = run(
        gvmap,
        &[],
        "digraph G { a [pos=\"0,0\"]; b [pos=\"10,10\"]; a -> b; }\n",
    );
    assert_eq!(code, 0);
    assert!(out.contains("pos=\"0,0\""));
    assert!(out.contains("_background="));
    assert!(out.contains("shape=plaintext"));
    let (_, _, code) = run(gvmap, &[], "digraph G { a; b; a -> b; }\n");
    assert_eq!(code, 1);
}
