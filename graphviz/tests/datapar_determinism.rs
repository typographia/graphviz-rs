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

fn run_dot_with_threads(args: &[&str], graph: &str, threads: usize) -> Vec<u8> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_dot"))
        .args(args)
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
        .write_all(graph.as_bytes())
        .expect("write graph");
    let output = child.wait_with_output().expect("wait dot");
    assert!(
        output.status.success(),
        "dot failed at {threads} threads: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

fn svg_graph() -> String {
    let mut source =
        String::from("digraph svg_parity {\n  node [style=filled, fillcolor=\"red:blue\"];\n");
    for i in 0..120 {
        source.push_str(&format!("  n{i} [label=\"node {i}\"];\n"));
        if i > 0 {
            source.push_str(&format!("  n{} -> n{i};\n", i - 1));
        }
    }
    source.push_str("}\n");
    source
}

#[cfg(feature = "layout-tala")]
fn tala_component_graph() -> String {
    let mut source = String::from("digraph tala_components {\n");
    for c in 0..8 {
        for i in 0..4 {
            let n = c * 4 + i;
            source.push_str(&format!("  n{n} [label=\"c{c}-{i}\"];\n"));
        }
        for i in 0..3 {
            let n = c * 4 + i;
            source.push_str(&format!("  n{n} -> n{};\n", n + 1));
        }
    }
    source.push_str("}\n");
    source
}

#[test]
fn neato_spline_routing_output_is_identical_at_1_2_4_threads() {
    let reference = run_dot_with_threads(&["-Kneato", "-Tplain"], GRAPH, 1);
    assert!(
        String::from_utf8_lossy(&reference).contains("edge "),
        "graph must route edges"
    );
    for threads in [2, 4] {
        assert_eq!(
            run_dot_with_threads(&["-Kneato", "-Tplain"], GRAPH, threads),
            reference,
            "thread count {threads} changed rendered output"
        );
    }
}

#[test]
fn neato_self_arc_and_port_label_routing_is_identical_at_1_2_4_threads() {
    let graph = r#"digraph routing_labels {
  splines=true;
  overlap=false;
  edge [labelangle=25, labeldistance=2];
  a [pos="0,0"]; b [pos="120,0"]; c [pos="240,0"];
  a -> a [headlabel="h", taillabel="t"];
  a -> b [label="edge", headlabel="H", taillabel="T"];
  b -> b;
  b -> c;
}
"#;
    let reference = run_dot_with_threads(&["-Kneato", "-Tplain"], graph, 1);
    let text = String::from_utf8_lossy(&reference);
    assert!(text.contains("edge "), "graph must route edges");
    for threads in [2, 4] {
        assert_eq!(
            run_dot_with_threads(&["-Kneato", "-Tplain"], graph, threads),
            reference,
            "thread count {threads} changed labeled/self-arc output"
        );
    }
}

#[test]
fn svg_emission_and_layout_chunk_output_is_identical_at_1_2_4_threads() {
    let graph = svg_graph();
    let reference = run_dot_with_threads(&["-Kdot", "-Tsvg"], &graph, 1);
    assert!(
        String::from_utf8_lossy(&reference).contains("<linearGradient"),
        "graph must emit gradients"
    );
    for threads in [2, 4] {
        assert_eq!(
            run_dot_with_threads(&["-Kdot", "-Tsvg"], &graph, threads),
            reference,
            "thread count {threads} changed SVG output"
        );
    }
}

fn rich_parallel_graph() -> String {
    let mut source = String::from("digraph rich_parallel {\n");
    for c in 0..10 {
        source.push_str(&format!(
            "  subgraph cluster_{c} {{\n    label=\"cluster {c}\";\n"
        ));
        for i in 0..4 {
            let n = c * 4 + i;
            source.push_str(&format!(
                "    n{n} [style=filled, fillcolor=\"red:blue\", label=<<TABLE HREF=\"u{n}\"><TR><TD>n{n}</TD><TD>v{c}-{i}</TD></TR></TABLE>>];\n"
            ));
            if i > 0 {
                source.push_str(&format!("    n{} -> n{n};\n", n - 1));
            }
        }
        source.push_str("  }\n");
    }
    for i in 0..9 {
        source.push_str(&format!("  n{} -> n{};\n", i * 4 + 3, (i + 1) * 4));
    }
    source.push_str("}\n");
    source
}

#[test]
fn rich_parallel_construction_output_is_identical_at_1_2_4_threads() {
    let graph = rich_parallel_graph();
    let reference = run_dot_with_threads(&["-Kdot", "-Tsvg"], &graph, 1);
    let text = String::from_utf8_lossy(&reference);
    assert!(
        text.contains("<linearGradient"),
        "graph must emit gradients"
    );
    assert!(text.contains("cluster_0"), "graph must emit clusters");
    assert!(text.contains("node"), "graph must emit nodes");
    for threads in [2, 4] {
        assert_eq!(
            run_dot_with_threads(&["-Kdot", "-Tsvg"], &graph, threads),
            reference,
            "thread count {threads} changed rich SVG output"
        );
    }
}

fn nop_geometry_graph() -> String {
    const SIDE: usize = 9;
    let mut source = String::from(
        "digraph nop_geometry {\n  overlap=false;\n  node [shape=box];\n  edge [label=\"e\", headlabel=\"H\", taillabel=\"T\", labelangle=25, labeldistance=2];\n",
    );
    for row in 0..SIDE {
        for col in 0..SIDE {
            let n = row * SIDE + col;
            source.push_str(&format!(
                "  n{n} [pos=\"{},{}\", xlabel=\"x{n}\"];\n",
                col * 100,
                row * 100
            ));
        }
    }
    for row in 0..SIDE {
        for col in 0..SIDE {
            let n = row * SIDE + col;
            if col + 1 < SIDE {
                source.push_str(&format!("  n{n} -> n{};\n", n + 1));
            }
            if row + 1 < SIDE {
                source.push_str(&format!("  n{n} -> n{};\n", n + SIDE));
            }
            if row + 1 < SIDE && col + 1 < SIDE {
                source.push_str(&format!("  n{n} -> n{};\n", (row + 1) * SIDE + col + 1));
            }
        }
    }
    source.push_str("}\n");
    source
}

fn nop2_geometry_graph() -> String {
    const SIDE: usize = 8;
    let mut source = String::from(
        "digraph nop2_geometry {\n  overlap=true;\n  node [shape=box];\n  edge [label=\"e\", headlabel=\"H\", taillabel=\"T\", xlabel=\"x\"];\n",
    );
    for row in 0..SIDE {
        for col in 0..SIDE {
            let n = row * SIDE + col;
            source.push_str(&format!(
                "  n{n} [pos=\"{},{}\", xlabel=\"x{n}\"];\n",
                col * 100,
                row * 100
            ));
        }
    }
    let push_edge = |source: &mut String,
                     a: usize,
                     b: usize,
                     (x1, y1): (usize, usize),
                     (x2, y2): (usize, usize)| {
        let mx = (x1 + x2) / 2;
        let my = (y1 + y2) / 2;
        source.push_str(&format!(
            "  n{a} -> n{b} [pos=\"{x1},{y1} {mx},{y1} {x2},{my} {x2},{y2}\", lp=\"{mx},{my}\", head_lp=\"{x2},{y2}\", tail_lp=\"{x1},{y1}\"];\n"
        ));
    };
    for row in 0..SIDE {
        for col in 0..SIDE {
            let n = row * SIDE + col;
            let here = (col * 100, row * 100);
            if col + 1 < SIDE {
                push_edge(&mut source, n, n + 1, here, ((col + 1) * 100, row * 100));
            }
            if row + 1 < SIDE {
                push_edge(&mut source, n, n + SIDE, here, (col * 100, (row + 1) * 100));
            }
            if row + 1 < SIDE && col + 1 < SIDE {
                push_edge(
                    &mut source,
                    n,
                    (row + 1) * SIDE + col + 1,
                    here,
                    ((col + 1) * 100, (row + 1) * 100),
                );
            }
        }
    }
    source.push_str("}\n");
    source
}

fn nop_cluster_graph() -> String {
    let mut source = String::from("digraph nop_clusters {\n  node [shape=box];\n");
    for c in 0..10usize {
        let x0 = (c % 5) * 200;
        let y0 = (c / 5) * 160;
        source.push_str(&format!(
            "  subgraph cluster_{c} {{\n    bb=\"{x0},{y0},{},{}\";\n    label=\"cluster {c}\";\n    n{c} [pos=\"{},{}\", label=\"n{c}\"];\n  }}\n",
            x0 + 160,
            y0 + 120,
            x0 + 80,
            y0 + 60
        ));
    }
    for c in 0..9usize {
        if c % 5 != 4 {
            source.push_str(&format!("  n{c} -> n{};\n", c + 1));
        }
    }
    source.push_str("}\n");
    source
}

#[test]
fn rich_nop_geometry_and_emission_output_is_identical_at_1_2_4_threads() {
    let graph = nop_geometry_graph();
    let reference = run_dot_with_threads(&["-Knop1", "-Tsvg"], &graph, 1);
    let text = String::from_utf8_lossy(&reference);
    assert!(text.contains("node"), "graph must emit nodes");
    assert!(text.contains("polygon"), "graph must emit edge arrows");
    for threads in [2, 4] {
        assert_eq!(
            run_dot_with_threads(&["-Knop1", "-Tsvg"], &graph, threads),
            reference,
            "thread count {threads} changed rich nop SVG output"
        );
    }
}

#[test]
fn rich_nop2_user_spline_geometry_output_is_identical_at_1_2_4_threads() {
    let graph = nop2_geometry_graph();
    let reference = run_dot_with_threads(&["-Knop2", "-Tsvg"], &graph, 1);
    let text = String::from_utf8_lossy(&reference);
    assert!(text.contains("node"), "graph must emit nodes");
    assert!(text.contains("polygon"), "graph must emit edge arrows");
    for threads in [2, 4] {
        assert_eq!(
            run_dot_with_threads(&["-Knop2", "-Tsvg"], &graph, threads),
            reference,
            "thread count {threads} changed rich nop2 SVG output"
        );
    }
}

#[test]
fn rich_nop_cluster_geometry_output_is_identical_at_1_2_4_threads() {
    let graph = nop_cluster_graph();
    let reference = run_dot_with_threads(&["-Knop1", "-Tsvg"], &graph, 1);
    let text = String::from_utf8_lossy(&reference);
    assert!(text.contains("cluster"), "graph must emit cluster labels");
    assert!(text.contains("polygon"), "graph must emit cluster shapes");
    for threads in [2, 4] {
        assert_eq!(
            run_dot_with_threads(&["-Knop1", "-Tsvg"], &graph, threads),
            reference,
            "thread count {threads} changed rich nop cluster SVG output"
        );
    }
}

#[cfg(feature = "layout-tala")]
#[test]
fn tala_component_layout_output_is_identical_at_1_2_4_threads() {
    let graph = tala_component_graph();
    let reference = run_dot_with_threads(&["-Ktala", "-Tplain"], &graph, 1);
    assert!(
        String::from_utf8_lossy(&reference).contains("node "),
        "graph must lay out nodes"
    );
    for threads in [2, 4] {
        assert_eq!(
            run_dot_with_threads(&["-Ktala", "-Tplain"], &graph, threads),
            reference,
            "thread count {threads} changed TALA component layout output"
        );
    }
}

#[cfg(feature = "layout-tala")]
fn tala_seed_graph() -> String {
    let mut source = String::from("digraph tala_seeds {\n  \"tala-seeds\"=\"1,2,3,4\";\n");
    for i in 0..16 {
        source.push_str(&format!("  n{i} [label=\"s{i}\"];\n"));
        if i > 0 {
            source.push_str(&format!("  n{} -> n{i};\n", i - 1));
        }
        if i >= 4 && i % 4 == 0 {
            source.push_str(&format!("  n{} -> n{i};\n", i - 3));
        }
    }
    source.push_str("}\n");
    source
}

#[cfg(feature = "layout-tala")]
fn tala_cluster_graph() -> String {
    let mut source = String::from("digraph tala_clusters {\n  \"tala-seeds\"=\"1,2,3\";\n");
    for c in 0..3 {
        source.push_str(&format!("  subgraph cluster_{c} {{\n    label=\"c{c}\";\n"));
        for i in 0..2 {
            let n = c * 2 + i;
            source.push_str(&format!("    n{n} [label=\"n{n}\"];\n"));
        }
        source.push_str(&format!("    n{} -> n{};\n  }}\n", c * 2, c * 2 + 1));
    }
    source.push_str("  n1 -> n2;\n  n3 -> n4;\n  n5 -> n0;\n}\n");
    source
}

#[cfg(feature = "layout-tala")]
#[test]
fn tala_single_component_seed_parallel_output_is_identical_at_1_2_4_threads() {
    let graph = tala_seed_graph();
    let reference = run_dot_with_threads(&["-Ktala", "-Tplain"], &graph, 1);
    assert!(
        String::from_utf8_lossy(&reference).contains("node "),
        "graph must lay out nodes"
    );
    for threads in [2, 4] {
        assert_eq!(
            run_dot_with_threads(&["-Ktala", "-Tplain"], &graph, threads),
            reference,
            "thread count {threads} changed TALA seed layout output"
        );
    }
}

#[cfg(feature = "layout-tala")]
#[test]
fn tala_clustered_seed_parallel_output_is_identical_at_1_2_4_threads() {
    let graph = tala_cluster_graph();
    let reference = run_dot_with_threads(&["-Ktala", "-Tplain"], &graph, 1);
    assert!(
        String::from_utf8_lossy(&reference).contains("node "),
        "clustered graph must lay out nodes"
    );
    for threads in [2, 4] {
        assert_eq!(
            run_dot_with_threads(&["-Ktala", "-Tplain"], &graph, threads),
            reference,
            "thread count {threads} changed TALA clustered layout output"
        );
    }
}
