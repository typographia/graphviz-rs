#![cfg(any(
    feature = "layout-d2-ports",
    feature = "layout-elk-layered",
    feature = "layout-fdp"
))]
//! T-141 re-entrancy checks for the port-endpoint hand-off.
//!
//! The awk-style endpoint snapshot that used to live in a `thread_local!`
//! now travels through `LayoutCtx`, so two layout runs with distinct inputs
//! must produce the same bytes when executed concurrently as when executed
//! serially.

use graphviz::cgraph::model::Graph;
use graphviz::cgraph::parser::parse_dot;
use graphviz::gvc::{self, Engine};

fn snapshot(source: &str, engine: Engine) -> String {
    let mut g = parse_dot(source).expect("parse");
    gvc::layout(&mut g, engine).expect("layout");
    frame(&g)
}

fn frame(g: &Graph) -> String {
    let mut out = String::new();
    for (id, node) in g.iter_nodes() {
        let p = g.layout.pos[id].expect("placed");
        out.push_str(&format!("{}:{:.6},{:.6}\n", node.name, p.0, p.1));
    }
    for (ei, spline) in g.layout.splines.iter().enumerate() {
        let Some(spline) = spline else { continue };
        out.push_str(&format!("e{ei}:"));
        for bez in &spline.list {
            for p in &bez.list {
                out.push_str(&format!("{:.6},{:.6};", p.0, p.1));
            }
        }
        out.push('\n');
    }
    out
}

fn concurrent_pair(engine: Engine, first: &'static str, second: &'static str) -> (String, String) {
    let expected_first = snapshot(first, engine);
    let expected_second = snapshot(second, engine);
    let (got_first, got_second) = std::thread::scope(|scope| {
        let a = scope.spawn(move || snapshot(first, engine));
        let b = scope.spawn(move || snapshot(second, engine));
        (
            a.join().expect("first thread"),
            b.join().expect("second thread"),
        )
    });
    assert_eq!(got_first, expected_first, "first input changed");
    assert_eq!(got_second, expected_second, "second input changed");
    assert_ne!(expected_first, expected_second, "inputs must be distinct");
    (got_first, got_second)
}

#[cfg(feature = "layout-d2-ports")]
#[test]
fn d2_ports_endpoint_snapshot_is_reentrant() {
    const FIRST: &str = r#"digraph G {
        a [ports="p:right"];
        b [ports="q:left"];
        a -> b [tailport=p, headport=q];
        b -> a [tailport=q, headport=p];
    }"#;
    const SECOND: &str = r#"digraph G {
        x [ports="out:bottom in:top"];
        y [ports="sink:left"];
        x -> y [tailport=out, headport=sink];
        y -> x [tailport=sink, headport=in];
    }"#;
    concurrent_pair(Engine::D2Ports, FIRST, SECOND);
}

#[cfg(feature = "layout-elk-layered")]
#[test]
fn elk_layered_endpoint_snapshot_is_reentrant() {
    const FIRST: &str = r#"digraph G {
        a [ports="p:s"];
        b [ports="q:n"];
        a -> b [tailport=p, headport=q];
    }"#;
    const SECOND: &str = r#"digraph G {
        left [ports="l:e"];
        right [ports="r:w"];
        left -> right [tailport=l, headport=r];
        right -> left [tailport=r, headport=l];
    }"#;
    concurrent_pair(Engine::ElkLayered, FIRST, SECOND);
}

#[cfg(feature = "layout-fdp")]
#[test]
fn fdp_parameters_are_explicit_per_run_contexts() {
    use graphviz::cli::FdpParams;
    use graphviz::layout::LayoutCtx;

    let graph = r#"digraph G { a -> b; b -> c; c -> a; a -> d }"#;
    let snapshot_with = |num_iters: i32| -> String {
        let mut g = parse_dot(graph).expect("parse");
        let mut ctx = LayoutCtx::default();
        ctx.fdp_parms = FdpParams {
            num_iters,
            ..FdpParams::default()
        };
        gvc::layout_with_ctx(&mut g, Engine::Fdp, &mut ctx).expect("layout");
        frame(&g)
    };
    let expected_first = snapshot_with(4);
    let expected_second = snapshot_with(12);
    let (got_first, got_second) = std::thread::scope(|scope| {
        let a = scope.spawn(|| snapshot_with(4));
        let b = scope.spawn(|| snapshot_with(12));
        (
            a.join().expect("first thread"),
            b.join().expect("second thread"),
        )
    });
    assert_eq!(got_first, expected_first);
    assert_eq!(got_second, expected_second);
}
