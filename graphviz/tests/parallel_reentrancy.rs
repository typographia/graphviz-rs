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
    for (id, _node) in g.iter_nodes() {
        let p = g.layout.pos[id].expect("placed");
        out.push_str(&format!("{}:{:.6},{:.6}\n", g.node_name(id), p.0, p.1));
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

#[cfg(feature = "layout-dot")]
fn render_job(source: &str, format: gvc::Format) -> Vec<u8> {
    let mut graph = parse_dot(source).expect("parse");
    gvc::layout(&mut graph, Engine::Dot).expect("layout");
    let job = gvc::Job {
        engine: Engine::Dot,
        format,
        diagnostics: std::cell::RefCell::new(graphviz::layout::Diagnostics::default()),
        y_invert: false,
        subgraph_layouts: false,
    };
    let mut out = Vec::new();
    job.render(&mut graph, &mut out).expect("render");
    out
}

#[cfg(feature = "layout-dot")]
#[test]
fn rich_svg_context_is_reentrant_and_anchor_ids_reset_per_render() {
    const HTML: &str = r#"digraph G {
        a [label=<<TABLE HREF="u"><TR><TD>x</TD><TD>y</TD></TR></TABLE>>];
        b [style=filled, fillcolor="red:blue"];
        a -> b;
    }"#;
    let first = render_job(HTML, gvc::Format::Svg);
    let second = render_job(HTML, gvc::Format::Svg);
    assert_eq!(first, second, "render context leaked across constructions");
    let text = String::from_utf8_lossy(&first);
    assert!(
        text.contains("a_node1_0"),
        "HTML table anchor id missing: {text}"
    );
    const OTHER: &str =
        r#"digraph H { x [label="other"]; y [style=filled, fillcolor="green:yellow"]; x -> y; }"#;
    let expected_html = render_job(HTML, gvc::Format::Svg);
    let expected_other = render_job(OTHER, gvc::Format::Svg);
    let (got_html, got_other) = std::thread::scope(|scope| {
        let a = scope.spawn(|| render_job(HTML, gvc::Format::Svg));
        let b = scope.spawn(|| render_job(OTHER, gvc::Format::Svg));
        (
            a.join().expect("html thread"),
            b.join().expect("other thread"),
        )
    });
    assert_eq!(got_html, expected_html);
    assert_eq!(got_other, expected_other);
}

#[cfg(feature = "layout-dot")]
fn large_rich_source(seed: usize) -> String {
    let mut source = format!("digraph Large{seed} {{\n");
    for c in 0..8 {
        source.push_str(&format!(
            "  subgraph cluster_{c} {{\n    label=\"cluster {c}-{seed}\";\n"
        ));
        for i in 0..4 {
            let n = c * 4 + i;
            source.push_str(&format!(
                "    n{n} [style=filled, fillcolor=\"red:blue\", label=<<TABLE HREF=\"u{n}\"><TR><TD>n{n}-{seed}</TD><TD>x</TD></TR></TABLE>>];\n"
            ));
            if i > 0 {
                source.push_str(&format!("    n{} -> n{n};\n", n - 1));
            }
        }
        source.push_str("  }\n");
    }
    source.push_str("}\n");
    source
}

#[cfg(feature = "layout-dot")]
#[test]
fn rich_parallel_construction_is_reentrant_across_threads() {
    let first_source = large_rich_source(1);
    let second_source = large_rich_source(2);
    let expected_first = render_job(&first_source, gvc::Format::Svg);
    let expected_second = render_job(&second_source, gvc::Format::Svg);
    assert_ne!(expected_first, expected_second);
    let (got_first, got_second) = std::thread::scope(|scope| {
        let a = scope.spawn(|| render_job(&first_source, gvc::Format::Svg));
        let b = scope.spawn(|| render_job(&second_source, gvc::Format::Svg));
        (
            a.join().expect("first rich thread"),
            b.join().expect("second rich thread"),
        )
    });
    assert_eq!(got_first, expected_first);
    assert_eq!(got_second, expected_second);
}

#[cfg(all(feature = "render-extra", feature = "layout-dot"))]
#[test]
fn rich_device_context_does_not_leak_between_formats() {
    const SOURCE: &str = r#"digraph G { a [label="x", style=filled, fillcolor="red:blue"]; }"#;
    let svg = render_job(SOURCE, gvc::Format::Svg);
    let fig = render_job(SOURCE, gvc::Format::Fig);
    let svg_again = render_job(SOURCE, gvc::Format::Svg);
    let fig_again = render_job(SOURCE, gvc::Format::Fig);
    assert_eq!(svg, svg_again);
    assert_eq!(fig, fig_again);
    assert_ne!(svg, fig);
}
