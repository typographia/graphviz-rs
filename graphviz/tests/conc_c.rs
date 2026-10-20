//! Pin for the 2026-10-20 production-gate finding: a concentrated cluster
//! with compass ports made \`rebuild_vlists\` (conc.c:163-188) index its
//! aliased rank tail past the end (len 7 / index 7) where C renders.  The
//! fix pads the tail with the NULL sentinel the walk already stops on; this
//! pin fails on the pre-fix binary (rc 101) and asserts the reference shape
//! (rc 0, a full SVG) after it.

use std::io::Write as _;
use std::process::{Command, Stdio};

const INPUT: &str = r#"digraph G28 {
  nodesep=0.58; margin=0.68; concentrate=true;
  subgraph cluster_0 { label="c0"; color=black;
    n0 [label="lbl 96"];
    n1 [label="q\"x"];
    n2 [label="|a|b|c|"];
    n3 [label="\N"];
    n4 [label=<<b>bold</b>>];
    n5 [label="q\"x"];
  }
  n5:w -> n2 [style=dashed];
  n2 -> n1 [label="a\nb", constraint=false];
  n4 -> n2 [label=<<b>bold</b>>, style=bold];
  n3 -> n0 [label="a\nb", weight=2, style=invis, dir=none];
  n5 -> n5:s;
  n4 -> n1 [label=<<b>bold</b>>];
  n1 -> n2 [weight=5];
  n1:ne -> n2:e [label="n9", weight=8, arrowhead=none];
  n1 -> n4 [style=dashed];
  n2:e -> n1 [weight=2];
  n3 -> n5 [constraint=false];
}
"#;

#[test]
fn concentrated_cluster_ports_do_not_index_out_of_bounds() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_dot"))
        .args(["-Kdot", "-Tsvg"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn dot");
    child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(INPUT.as_bytes())
        .expect("write input");
    let out = child.wait_with_output().expect("wait");
    assert_eq!(
        out.status.code(),
        Some(0),
        "the reference renders this graph (rc 0); stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.stdout.starts_with(b"<?xml"), "a full SVG is written");
}
