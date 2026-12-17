//! Optional runtime feature: per-subgraph layout engine selection.
use graphviz::cgraph::parser::parse_stream_named_with_warnings_opts;
use graphviz::gvc::Engine;
use graphviz::{Graphviz, GraphvizOptions};
use std::io::Write;
use std::process::{Command, Stdio};

fn run_dot(args: &[&str], envs: &[(&str, &str)], stdin: &str) -> std::process::Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_dot"));
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn().expect("spawn dot");
    child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(stdin.as_bytes())
        .expect("write stdin");
    child.wait_with_output().expect("wait")
}

fn plain_node_positions(out: &[u8]) -> Vec<(String, f64, f64)> {
    String::from_utf8_lossy(out)
        .lines()
        .filter(|l| l.starts_with("node "))
        .filter_map(|l| {
            let p: Vec<&str> = l.split_whitespace().collect();
            if p.len() >= 4 {
                Some((p[1].to_string(), p[2].parse().ok()?, p[3].parse().ok()?))
            } else {
                None
            }
        })
        .collect()
}

#[test]
fn disabled_by_default_keeps_reference_behaviour() {
    let src = "digraph G { subgraph sg { layout=neato; a; b; a->b; } }\n";
    let out = run_dot(&["-Tplain"], &[], src);
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("layout attribute is invalid except on the root graph"),
        "{err}"
    );
    assert!(err.contains("Layout type: \"\" not recognized"), "{err}");
}

#[test]
fn disabled_root_layout_ignores_subgraph_layout_like_reference() {
    let with_sub = "digraph G { layout=dot; subgraph sg { layout=neato; a; b; a->b; } }\n";
    let without_sub = "digraph G { layout=dot; subgraph sg { a; b; a->b; } }\n";
    let a = run_dot(&["-Tplain"], &[], with_sub);
    let b = run_dot(&["-Tplain"], &[], without_sub);
    assert_eq!(a.status.code(), Some(0));
    assert_eq!(a.stdout, b.stdout);
    assert!(a.stderr.is_empty());
}

#[test]
fn cli_flag_enables_subgraph_layout() {
    let src = "digraph G { layout=dot; subgraph cluster_a { layout=neato; a; b; c; a->b; b->c; } x -> a; }\n";
    let baseline = run_dot(&["-Tplain"], &[], src);
    let enabled = run_dot(&["--subgraph-layouts", "-Tplain"], &[], src);
    assert_eq!(baseline.status.code(), Some(0));
    assert_eq!(
        enabled.status.code(),
        Some(0),
        "{:?}",
        String::from_utf8_lossy(&enabled.stderr)
    );
    assert!(enabled.stderr.is_empty());
    assert!(
        enabled.stdout != baseline.stdout,
        "subgraph layout engine must change positions"
    );
    let pos = plain_node_positions(&enabled.stdout);
    assert_eq!(pos.len(), 4, "all nodes present: {:?}", pos);
    assert!(pos.iter().all(|(_, x, y)| x.is_finite() && y.is_finite()));
    let a = pos.iter().find(|(n, ..)| n == "a").unwrap();
    let b = pos.iter().find(|(n, ..)| n == "b").unwrap();
    assert!((a.1 - b.1).abs() > 1e-9 || (a.2 - b.2).abs() > 1e-9);
}

#[test]
fn env_var_enables_subgraph_layout() {
    let src = "digraph G { subgraph sg { layout=circo; a; b; c; a->b; b->c; c->a; } }\n";
    let out = run_dot(&["-Tplain"], &[("GRAPHVIZ_RS_SUBGRAPH_LAYOUTS", "1")], src);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{:?}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.stderr.is_empty());
    assert_eq!(plain_node_positions(&out.stdout).len(), 3);
}

#[test]
fn nested_subgraph_overrides_work() {
    let src = "digraph G { layout=dot; subgraph cluster_a { layout=neato; a; b; c; a->b; subgraph cluster_b { layout=circo; d; e; f; d->e; e->f; } } x -> a; }\n";
    let out = run_dot(&["--subgraph-layouts", "-Tplain"], &[], src);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{:?}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.stderr.is_empty());
    let pos = plain_node_positions(&out.stdout);
    assert_eq!(pos.len(), 7);
    assert!(pos.iter().all(|(_, x, y)| x.is_finite() && y.is_finite()));
    let svg = run_dot(&["--subgraph-layouts", "-Tsvg"], &[], src);
    assert_eq!(svg.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&svg.stdout).contains("</svg>"));
}

#[test]
fn invalid_subgraph_layout_reports_error_when_enabled() {
    let src = "digraph G { layout=dot; subgraph sg { layout=bogus; a; } x -> a; }\n";
    let out = run_dot(&["--subgraph-layouts", "-Tplain"], &[], src);
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("Error: Layout type: \"bogus\" not recognized"),
        "{err}"
    );
    let disabled = run_dot(&["-Tplain"], &[], src);
    assert_eq!(disabled.status.code(), Some(0));
}

#[test]
fn library_graphviz_instance_requires_explicit_flag() {
    let src = "digraph G { subgraph sg { layout=neato; a; b; c; a->b; b->c; } x->a; }\n";
    let mut warnings = Vec::new();
    let graph = parse_stream_named_with_warnings_opts(src, None, &mut warnings, true)
        .expect("parse")
        .graph
        .expect("graph");
    assert!(
        warnings.is_empty(),
        "subgraph layout is not a warning when enabled: {warnings:?}"
    );
    let mut g = graph;
    let instance = Graphviz::new(true);
    assert!(instance.options().subgraph_layouts);
    instance
        .layout(&mut g, Engine::Dot)
        .expect("enabled layout");
    let positions: Vec<_> = g.layout.pos.iter().flatten().collect();
    assert_eq!(positions.len(), 4);
    assert!(
        positions
            .iter()
            .all(|(x, y)| x.is_finite() && y.is_finite())
    );

    let off = Graphviz::with_options(GraphvizOptions::default());
    assert!(!off.options().subgraph_layouts);
    assert!(!Graphviz::new(false).options().subgraph_layouts);
}
