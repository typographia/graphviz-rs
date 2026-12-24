#![cfg(all(feature = "datapar", not(target_family = "wasm")))]

use std::io::Write;
use std::process::{Command, Stdio};

const GRAPH: &str = r#"graph routing {
  splines=true;
  overlap=false;
  n0 [pos="0,0"]; n1 [pos="0,90"]; n2 [pos="0,180"]; n3 [pos="0,270"];
  n4 [pos="90,0"]; n5 [pos="90,90"]; n6 [pos="90,180"]; n7 [pos="90,270"];
  n8 [pos="180,0"]; n9 [pos="180,90"]; n10 [pos="180,180"]; n11 [pos="180,270"];
  n12 [pos="270,0"]; n13 [pos="270,90"]; n14 [pos="270,180"]; n15 [pos="270,270"];
  n0 -- n1; n1 -- n2; n2 -- n3;
  n4 -- n5; n5 -- n6; n6 -- n7;
  n8 -- n9; n9 -- n10; n10 -- n11;
  n12 -- n13; n13 -- n14; n14 -- n15;
  n0 -- n4; n4 -- n8; n8 -- n12;
  n1 -- n5; n5 -- n9; n9 -- n13;
  n2 -- n6; n6 -- n10; n10 -- n14;
  n3 -- n7; n7 -- n11; n11 -- n15;
  n0 -- n5; n5 -- n10; n10 -- n15;
  n4 -- n9; n9 -- n14;
  n1 -- n6; n6 -- n11;
  n3 -- n6; n6 -- n9; n9 -- n12;
  n0 -- n9; n9 -- n15;
}
"#;

fn render_with_threads(threads: usize) -> Vec<u8> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_dot"))
        .args(["-Kneato", "-Tplain"])
        .env("DATAPAR_THREADS", threads.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn dot");
    child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(GRAPH.as_bytes())
        .expect("write graph");
    let output = child.wait_with_output().expect("wait dot");
    assert!(
        output.status.success(),
        "dot failed at {threads} threads: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("edge "),
        "graph must route edges"
    );
    output.stdout
}

#[test]
fn neato_spline_routing_output_is_identical_at_1_2_4_threads() {
    let reference = render_with_threads(1);
    for threads in [2, 4] {
        assert_eq!(
            render_with_threads(threads),
            reference,
            "thread count {threads} changed rendered output"
        );
    }
}
