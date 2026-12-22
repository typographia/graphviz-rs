//! DOT Text -> Drawing IR -> LayoutIR -> DrawIR/SceneIR -> SVG pipeline tests.

use drawing_ir::{
    Attr, Module, Operation, decode_bitcode, encode_bitcode, parse_generic, print_generic,
    semantic_hash, verify_module,
};
use graphviz::cgraph::model::Graph;
use graphviz::cgraph::parser::parse_dot;
use graphviz::gvc::{self, Engine, Format, Job};
use graphviz::ir_pipeline::{
    DOT_FRONTEND, DotIrOptions, IrPipelineError, SvgRenderBackend, default_svg_ir_projection_count,
    layout_dot_via_ir, project_layered_graph_through_ir, reconstruct_graph, render_dot_via_ir,
    render_dot_via_ir_with_artifacts, render_dot_via_ir_with_options, render_from_artifacts,
    render_from_artifacts_with_backend, run_dot_pipeline, run_dot_pipeline_with_callback,
    run_dot_pipeline_with_options,
};
use graphviz::render::svg::render_svg;
use std::cell::RefCell;
use std::io::Write;
use std::process::{Command, Stdio};
use std::rc::Rc;

const MINIMAL: &str = r#"digraph G { a -> b }"#;

const DIAMOND: &str = r#"digraph G {
  a -> b;
  a -> c;
  b -> d;
  c -> d;
}"#;

const LABELS: &str = r#"digraph labels {
  node [shape=box, style="rounded,filled", fillcolor=lightyellow];
  a [label="{a|b|c}"];
  b [label=<<b>bold</b> <i>html</i>>, shape=plaintext];
  a -> b [label="edge label", taillabel="tail", headlabel="head", xlabel="xl"];
}"#;

const PORTS: &str = r#"digraph ports {
  node [shape=record];
  a [label="{<p1>one|<p2>two}"];
  b [label="{<q1>three|<q2>four}"];
  a:p1 -> b:q2;
  a:p2 -> a:p2;
}"#;

const CLUSTERS: &str = r#"digraph clusters {
  compound=true;
  subgraph cluster_a {
    label="A";
    a1 -> a2;
    subgraph cluster_inner {
      label="Inner";
      i1 -> i2;
    }
  }
  b -> a1;
  subgraph cluster_b { label="B"; b1; }
  a2 -> b1;
}"#;

const RANKS: &str = r#"digraph ranks {
  rankdir=LR;
  a -> b;
  { rank=same; b; c; }
  b -> d;
  c -> d;
}"#;

const ATTRS: &str = r#"graph G {
  graph [bgcolor=lightblue, fontname="Helvetica", label="Attr Graph"];
  node [shape=diamond, color=red, fontsize=10];
  edge [color=blue, style=dashed];
  "x y" -- b [label="q"];
  b -- c;
  c -- c [label="loop"];
}"#;

fn source_fixtures() -> Vec<(&'static str, &'static str)> {
    vec![
        ("minimal", MINIMAL),
        ("diamond", DIAMOND),
        ("labels", LABELS),
        ("ports", PORTS),
        ("clusters", CLUSTERS),
        ("ranks", RANKS),
        ("attrs", ATTRS),
    ]
}

fn existing_render(source: &str, engine: Engine, subgraph_layouts: bool, inline: bool) -> String {
    let mut graph = parse_dot(source).expect("parse dot");
    if subgraph_layouts {
        gvc::layout_with_options(&mut graph, engine, true).expect("layout");
    } else {
        gvc::layout(&mut graph, engine).expect("layout");
    }
    let mut out = Vec::new();
    render_svg(&graph, &mut out, inline).expect("render svg");
    String::from_utf8(out).expect("utf8 svg")
}

fn existing_layout(source: &str, engine: Engine) -> Graph {
    let mut graph = parse_dot(source).expect("parse dot");
    gvc::layout(&mut graph, engine).expect("layout");
    graph
}

fn collect_ops<'a>(ops: &'a [Operation], name: &str, out: &mut Vec<&'a Operation>) {
    for op in ops {
        if op.name == name {
            out.push(op);
        }
        for region in &op.regions {
            collect_ops(&region.ops, name, out);
        }
    }
}

fn ops_named<'a>(module: &'a Module, name: &str) -> Vec<&'a Operation> {
    let mut out = Vec::new();
    collect_ops(&module.ops, name, &mut out);
    out
}

fn attr_str<'a>(op: &'a Operation, key: &str) -> Option<&'a str> {
    match op.attrs.get(key) {
        Some(Attr::Str(s)) => Some(s),
        _ => None,
    }
}

fn attr_f64(op: &Operation, key: &str) -> f64 {
    match op.attrs.get(key) {
        Some(Attr::Float(v)) => *v,
        other => panic!("{} missing float {key}: {other:?}", op.name),
    }
}

fn assert_approx(a: f64, b: f64, what: &str) {
    assert!(
        (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0),
        "{what}: {a} != {b}"
    );
}

fn assert_ir_roundtrip(module: &Module, label: &str) {
    verify_module(module).unwrap_or_else(|errors| panic!("{label}: verify failed: {errors:?}"));
    let text = print_generic(module);
    let parsed =
        parse_generic(&text).unwrap_or_else(|err| panic!("{label}: parse_generic failed: {err}"));
    verify_module(&parsed)
        .unwrap_or_else(|errors| panic!("{label}: parsed verify failed: {errors:?}"));
    assert_eq!(
        print_generic(&parsed),
        text,
        "{label}: canonical text roundtrip"
    );
    let bytes = encode_bitcode(module).unwrap_or_else(|err| panic!("{label}: encode: {err}"));
    let decoded = decode_bitcode(&bytes).unwrap_or_else(|err| panic!("{label}: decode: {err}"));
    assert_eq!(&decoded, module, "{label}: bitcode roundtrip");
    assert_eq!(
        semantic_hash(&parsed),
        semantic_hash(&decoded),
        "{label}: semantic hash roundtrip"
    );
}

fn flatten_graph_spline(graph: &Graph, edge_index: usize) -> Vec<(f64, f64)> {
    let Some(spline) = graph
        .layout
        .splines
        .get(edge_index)
        .and_then(|s| s.as_ref())
    else {
        return Vec::new();
    };
    let mut points: Vec<(f64, f64)> = Vec::new();
    for bezier in &spline.list {
        for &point in &bezier.list {
            if points.last() != Some(&point) {
                points.push(point);
            }
        }
    }
    points
}

#[test]
fn ir_pipeline_svg_parity_on_fixtures() {
    for (name, source) in source_fixtures() {
        let existing = existing_render(source, Engine::Dot, false, false);
        let via_ir = render_dot_via_ir(source, "dot").unwrap_or_else(|err| panic!("{name}: {err}"));
        assert_eq!(
            via_ir, existing,
            "{name}: SVG bytes via IR differ from baseline"
        );
        assert!(via_ir.contains("<svg"), "{name}: missing svg root");

        let inline_existing = existing_render(source, Engine::Dot, false, true);
        let inline_ir =
            render_dot_via_ir_with_options(source, &DotIrOptions::new("dot").with_inline_svg(true))
                .unwrap_or_else(|err| panic!("{name} inline: {err}"));
        assert_eq!(
            inline_ir.svg, inline_existing,
            "{name}: inline SVG bytes via IR differ from baseline"
        );
    }
}

#[test]
fn ir_pipeline_svg_parity_with_subgraph_layouts() {
    let source = "digraph G { subgraph { layout=neato; a -> b; } c -> d; }";
    let engine = Engine::Dot;
    let existing = existing_render(source, engine, true, false);
    let options = DotIrOptions::new("dot").with_subgraph_layouts(true);
    let via_ir = render_dot_via_ir_with_options(source, &options)
        .unwrap_or_else(|err| panic!("subgraph layouts: {err}"));
    assert_eq!(via_ir.svg, existing);
}

#[test]
fn pipeline_artifacts_verify_and_roundtrip() {
    let artifacts = run_dot_pipeline(ATTRS, "dot").expect("pipeline");
    assert_eq!(artifacts.engine, "dot");
    assert_eq!(artifacts.engine_version, graphviz::VERSION);
    assert_ir_roundtrip(&artifacts.text_module, "text");
    assert_ir_roundtrip(&artifacts.layout_module, "layout");
    assert_ir_roundtrip(&artifacts.draw_module, "draw");

    // Text module is the registered DOT frontend output.
    let doc = artifacts
        .text_module
        .ops
        .iter()
        .find(|op| op.name == "diagram.document")
        .expect("diagram.document");
    assert_eq!(attr_str(doc, "source_frontend"), Some(DOT_FRONTEND));

    // The executed pipeline is a schedule + provenance trace, not IR.
    assert_eq!(
        artifacts
            .trace
            .nodes
            .iter()
            .map(|n| n.name.as_str())
            .collect::<Vec<_>>(),
        vec!["normalize", "lower", "layout", "materialize", "render"]
    );
    let layout_pass = artifacts
        .trace
        .nodes
        .iter()
        .find(|n| n.name == "layout")
        .expect("layout trace node");
    assert_eq!(layout_pass.options.get("engine"), Some("dot"));
    assert_eq!(layout_pass.kind, drawing_ir::TraceKind::Pass);
    for node in &artifacts.trace.nodes {
        assert!(node.before_hash != 0 || node.name == "normalize");
        assert!(node.after_hash != 0);
    }
    assert_eq!(
        artifacts
            .stages
            .iter()
            .map(|s| s.kind.as_str())
            .collect::<Vec<_>>(),
        vec!["normalize", "lower", "layout", "materialize", "render"]
    );
    assert!(render_dot_via_ir(ATTRS, "dot").unwrap().contains("<svg"));
}

#[test]
fn layout_ir_matches_graph_layout() {
    for (name, source) in [
        ("diamond", DIAMOND),
        ("labels", LABELS),
        ("ports", PORTS),
        ("clusters", CLUSTERS),
        ("attrs", ATTRS),
    ] {
        let graph = existing_layout(source, Engine::Dot);
        let artifacts = layout_dot_via_ir(source, "dot").expect("layout pipeline");
        verify_module(&artifacts.layout_module).expect("layout verifies");
        verify_module(&artifacts.draw_module).expect("draw verifies");

        // LayoutIR semantic node ops match NodeGeom boxes.
        for (id, _node) in graph.iter_nodes() {
            let id_str = format!("node:{id}");
            let op = ops_named(&artifacts.layout_module, "layout.node")
                .into_iter()
                .find(|op| attr_str(op, "id") == Some(id_str.as_str()))
                .unwrap_or_else(|| panic!("{name}: layout.node {id_str} missing"));
            if let Some(geom) = graph.layout.node_geom.get(id).copied().flatten() {
                assert_approx(
                    attr_f64(op, "x"),
                    geom.bb.0.0,
                    &format!("{name} {id_str} x"),
                );
                assert_approx(
                    attr_f64(op, "y"),
                    geom.bb.0.1,
                    &format!("{name} {id_str} y"),
                );
                assert_approx(
                    attr_f64(op, "width"),
                    geom.bb.1.0 - geom.bb.0.0,
                    &format!("{name} {id_str} width"),
                );
                assert_approx(
                    attr_f64(op, "height"),
                    geom.bb.1.1 - geom.bb.0.1,
                    &format!("{name} {id_str} height"),
                );
            }
            let placed = artifacts
                .layout
                .nodes
                .iter()
                .find(|n| n.id == id_str)
                .unwrap_or_else(|| panic!("{name}: bridge node {id_str} missing"));
            if let Some(geom) = graph.layout.node_geom.get(id).copied().flatten() {
                assert_approx(
                    placed.x,
                    (geom.bb.0.0 + geom.bb.1.0) / 2.0,
                    &format!("{name} {id_str} center x"),
                );
                assert_approx(
                    placed.y,
                    (geom.bb.0.1 + geom.bb.1.1) / 2.0,
                    &format!("{name} {id_str} center y"),
                );
            }
        }

        // LayoutIR edge splines match Graph.layout splines.
        for (index, _edge) in graph.edges.iter().enumerate() {
            let id_str = format!("edge:graph:root:{index}");
            let op = ops_named(&artifacts.layout_module, "layout.edge")
                .into_iter()
                .find(|op| attr_str(op, "id") == Some(id_str.as_str()))
                .unwrap_or_else(|| panic!("{name}: layout.edge {id_str} missing"));
            let expected = flatten_graph_spline(&graph, index);
            let placed = artifacts
                .layout
                .edges
                .iter()
                .find(|e| e.id == id_str)
                .unwrap_or_else(|| panic!("{name}: bridge edge {id_str} missing"));
            assert_eq!(
                placed.points.len(),
                expected.len(),
                "{name}: {id_str} spline point count"
            );
            for (i, (got, want)) in placed.points.iter().zip(expected.iter()).enumerate() {
                assert_approx(got.x, want.0, &format!("{name} {id_str} p{i}.x"));
                assert_approx(got.y, want.1, &format!("{name} {id_str} p{i}.y"));
            }
            if let Some(spline) = graph.layout.splines.get(index).and_then(|s| s.as_ref()) {
                let spline_attr = match op.attrs.get("spline") {
                    Some(Attr::Dict(map)) => map,
                    other => panic!("{name}: {id_str} spline attr: {other:?}"),
                };
                let beziers = match spline_attr.get("beziers") {
                    Some(Attr::Array(items)) => items,
                    other => panic!("{name}: {id_str} beziers: {other:?}"),
                };
                assert_eq!(beziers.len(), spline.list.len(), "{name}: {id_str} beziers");
            }
        }

        // Clusters and page box.
        assert_eq!(
            ops_named(&artifacts.layout_module, "layout.cluster").len(),
            graph.layout.clusters.len(),
            "{name}: cluster count"
        );
        let page = ops_named(&artifacts.layout_module, "layout.page")[0];
        let meta = match page.attrs.get("metadata") {
            Some(Attr::Dict(map)) => map,
            other => panic!("{name}: page metadata: {other:?}"),
        };
        assert!(
            meta.contains_key("graphviz_engine"),
            "{name}: engine metadata key"
        );
        assert!(
            !meta.contains_key("graphviz_layout_state")
                && !meta.contains_key("graphviz_attrs_state"),
            "{name}: layout/attr state must not be encoded as IR metadata blobs"
        );
        let bbox = match page.attrs.get("bbox") {
            Some(Attr::Dict(map)) => map,
            other => panic!("{name}: page bbox: {other:?}"),
        };
        let bx = match bbox.get("x") {
            Some(Attr::Float(v)) => *v,
            other => panic!("{name}: bbox.x: {other:?}"),
        };
        assert_approx(bx, graph.layout.bb.0.0, &format!("{name}: page bbox x"));
        let graph_size = match ops_named(&artifacts.layout_module, "layout.graph")[0]
            .attrs
            .get("graph_size")
        {
            Some(Attr::Dict(map)) => map,
            other => panic!("{name}: graph_size: {other:?}"),
        };
        let gw = match graph_size.get("width") {
            Some(Attr::Float(v)) => *v,
            other => panic!("{name}: graph_size.width: {other:?}"),
        };
        assert_approx(
            gw,
            graph.layout.bb.1.0 - graph.layout.bb.0.0,
            &format!("{name}: graph_size width"),
        );

        // Reconstructing the graph from the chunk storage restores the exact layout.
        let reconstructed =
            reconstruct_graph(&artifacts.diagram_chunk, &artifacts.layout_state).expect("graph");
        assert_eq!(
            reconstructed.layout, graph.layout,
            "{name}: reconstructed layout differs"
        );
    }
}

#[test]
fn draw_ir_scene_contains_expected_primitives() {
    let source = CLUSTERS;
    let graph = existing_layout(source, Engine::Dot);
    let artifacts = render_dot_via_ir_with_artifacts(source, "dot").expect("render");
    verify_module(&artifacts.artifacts.draw_module).expect("draw verifies");
    let draw = &artifacts.artifacts.draw_module;

    assert_eq!(ops_named(draw, "draw.scene").len(), 1);
    assert_eq!(ops_named(draw, "draw.page").len(), 1);
    let shapes = ops_named(draw, "draw.shape");
    let paths = ops_named(draw, "draw.path");
    let texts = ops_named(draw, "draw.text");
    assert!(shapes.len() >= graph.iter_nodes().count() + graph.layout.clusters.len());
    assert_eq!(paths.len(), graph.edges.len());
    assert!(texts.len() >= graph.iter_nodes().count());
    assert!(paths.iter().any(|p| {
        p.attrs
            .get("d")
            .and_then(|attr| drawing_ir::path::decode(attr).ok())
            .and_then(|segments| drawing_ir::path::to_svg_d(&segments).ok())
            .is_some_and(|d| d.starts_with('M') && d.contains('C'))
    }));
    assert!(texts.iter().any(|t| {
        let Attr::Dict(layout) = t.attrs.get("text_layout").expect("text_layout") else {
            panic!("text_layout not dict");
        };
        matches!(layout.get("lines"), Some(Attr::Array(lines)) if lines.iter().any(|l| matches!(l, Attr::Dict(d) if matches!(d.get("text"), Some(Attr::Str(s)) if s == "Inner"))))
    }));
    assert!(shapes.iter().any(|s| {
        matches!(s.attrs.get("geometry"), Some(Attr::Dict(g)) if matches!(g.get("width"), Some(Attr::Float(w)) if *w > 0.0))
    }));
    // Edge path/paths carry source metadata.
    assert!(paths.iter().all(|p| {
        matches!(p.attrs.get("metadata"), Some(Attr::Dict(m)) if m.contains_key("element_id"))
    }));
    assert!(artifacts.svg.contains("Inner"));
}

#[test]
fn pipeline_is_deterministic_and_callbacks_fire() {
    let a = run_dot_pipeline(CLUSTERS, "dot").expect("pipeline a");
    let b = run_dot_pipeline(CLUSTERS, "dot").expect("pipeline b");
    assert_eq!(a, b, "artifact structs must be deterministic");
    assert_eq!(
        print_generic(&a.layout_module),
        print_generic(&b.layout_module)
    );
    assert_eq!(print_generic(&a.draw_module), print_generic(&b.draw_module));
    let svg_a = render_dot_via_ir(CLUSTERS, "dot").unwrap();
    let svg_b = render_dot_via_ir(CLUSTERS, "dot").unwrap();
    assert_eq!(svg_a, svg_b, "SVG must be deterministic");

    let seen = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&seen);
    let artifacts = run_dot_pipeline_with_callback(
        DIAMOND,
        &DotIrOptions::new("dot"),
        move |stage: drawing_ir::pipeline::PipelineStage,
              artifact: &drawing_ir::pipeline::ArtifactMetadata|
              -> Result<(), drawing_ir::pipeline::PipelineError> {
            sink.borrow_mut()
                .push((stage.as_str().to_string(), artifact.id.clone()));
            Ok(())
        },
    )
    .expect("callback pipeline");
    let captured = seen.borrow();
    assert_eq!(
        captured
            .iter()
            .map(|(stage, _)| stage.as_str())
            .collect::<Vec<_>>(),
        vec!["normalize", "lower", "layout", "materialize", "render"]
    );
    assert_eq!(captured.len(), artifacts.stages.len());
}

#[test]
fn supported_engines_smoke_and_parity() {
    let mut engines: Vec<&str> = Vec::new();
    #[cfg(feature = "layout-dot")]
    engines.push("dot");
    #[cfg(feature = "layout-neato")]
    engines.push("neato");
    #[cfg(feature = "layout-fdp")]
    engines.push("fdp");
    #[cfg(feature = "layout-sfdp")]
    engines.push("sfdp");
    #[cfg(feature = "layout-twopi")]
    engines.push("twopi");
    #[cfg(feature = "layout-circo")]
    engines.push("circo");
    #[cfg(feature = "layout-osage")]
    engines.push("osage");
    #[cfg(feature = "layout-patchwork")]
    engines.push("patchwork");

    for engine_name in engines {
        let engine = Engine::parse(engine_name).expect("engine parses");
        let source = if engine_name == "patchwork" || engine_name == "osage" {
            r#"graph { a -- b; a -- c; }"#
        } else if engine_name == "circo" || engine_name == "twopi" {
            r#"digraph { a -> b; b -> c; c -> a; d -> a; }"#
        } else {
            DIAMOND
        };
        let existing = existing_render(source, engine, false, false);
        let rendered = render_dot_via_ir_with_artifacts(source, engine_name)
            .unwrap_or_else(|err| panic!("{engine_name}: {err}"));
        assert_eq!(
            rendered.svg, existing,
            "{engine_name}: SVG bytes via IR differ from baseline"
        );
        verify_module(&rendered.artifacts.layout_module).expect("layout verifies");
        verify_module(&rendered.artifacts.draw_module).expect("draw verifies");
        let artifacts =
            run_dot_pipeline_with_options(source, &DotIrOptions::new(engine_name)).expect("run");
        assert_eq!(artifacts.engine, engine_name);
    }
}

#[test]
fn malformed_dot_reports_frontend_error_with_span() {
    let err = render_dot_via_ir("digraph { a -> }", "dot").expect_err("must fail");
    match err {
        IrPipelineError::Frontend(frontend) => {
            assert_eq!(frontend.frontend, "dot");
            let span = frontend.span.expect("parse error carries span");
            assert!(span.line >= 1 && span.column >= 1, "span: {span:?}");
            assert!(!frontend.message.is_empty());
        }
        other => panic!("expected Frontend error, got {other:?}"),
    }
}

#[test]
fn invalid_engine_and_options_fail_closed() {
    let err = render_dot_via_ir(MINIMAL, "no-such-engine").expect_err("unknown engine");
    assert!(
        matches!(err, IrPipelineError::InvalidEngine { .. }),
        "{err:?}"
    );
    let err = render_dot_via_ir(MINIMAL, "").expect_err("empty engine");
    assert!(
        matches!(err, IrPipelineError::InvalidEngine { .. }),
        "{err:?}"
    );
    let err = render_dot_via_ir(MINIMAL, "dot ").expect("trimmed engine works");
    assert!(err.contains("<svg"));

    // Invalid option name fails in pipeline option validation.
    let bad_name = DotIrOptions::new("dot")
        .with_layout_options(drawing_ir::pipeline::LayoutOptions::new().set("", Attr::str("x")));
    let err = render_dot_via_ir_with_options(MINIMAL, &bad_name).expect_err("empty option");
    assert!(matches!(err, IrPipelineError::Pipeline(_)), "{err:?}");

    // Non-finite option values fail closed.
    let bad_float = DotIrOptions::new("dot").with_layout_options(
        drawing_ir::pipeline::LayoutOptions::new().set("nodesep", Attr::float(f64::NAN)),
    );
    let err = render_dot_via_ir_with_options(MINIMAL, &bad_float).expect_err("nan option");
    assert!(matches!(err, IrPipelineError::Pipeline(_)), "{err:?}");
}

#[test]
fn post_layout_attributes_survive_chunk_artifacts() {
    use graphviz::cgraph::model::AttrCat;
    use graphviz::cgraph::write::{Mode, agwrite_mode};
    let mut graph = existing_layout(ATTRS, Engine::Dot);
    graph.set_attr(&[], AttrCat::Graph, "bgcolor", "tomato");
    graph.set_attr_html(&[], AttrCat::Graph, "label", "<b>Attr Graph</b>", true);
    graph.set_node_attr(0, "label", "changed");
    let projection = project_layered_graph_through_ir(&graph, "dot", &DotIrOptions::new("dot"))
        .expect("project");
    let reconstructed = projection.reconstruct_graph().expect("reconstruct");
    assert_eq!(
        reconstructed.attr(&[], AttrCat::Graph, "bgcolor"),
        Some("tomato")
    );
    assert_eq!(
        reconstructed.attr(&[], AttrCat::Graph, "label"),
        Some("<b>Attr Graph</b>")
    );
    assert!(reconstructed.attrs.graph.is_html("label"));
    assert_eq!(reconstructed.node_attr(0, "label"), Some("changed"));
    let mut expected = Vec::new();
    agwrite_mode(&graph, &mut expected, Mode::Canon).expect("write expected");
    let mut actual = Vec::new();
    agwrite_mode(&reconstructed, &mut actual, Mode::Canon).expect("write actual");
    assert_eq!(actual, expected);
    assert_eq!(reconstructed.layout, graph.layout);
}

#[test]
fn malformed_chunk_state_is_rejected() {
    let artifacts = layout_dot_via_ir(MINIMAL, "dot").expect("layout");
    let mut state = artifacts.layout_state.decode().expect("layout state");
    state.charset = 99;
    let bad = drawing_ir::layout_state::LayoutStateChunk::encode(&state).expect("encode");
    let err = match reconstruct_graph(&artifacts.diagram_chunk, &bad) {
        Ok(_) => panic!("malformed layout state must fail"),
        Err(err) => err,
    };
    assert!(matches!(err, IrPipelineError::InvalidIr { .. }), "{err:?}");
    let bad_diagram =
        drawing_ir::diagram_chunk::DiagramChunk::from_chunks(vec![]).expect_err("empty chunks");
    assert!(matches!(
        bad_diagram,
        drawing_ir::diagram_chunk::DiagramChunkError::UnexpectedChunkCount { .. }
    ));
}

#[test]
fn default_render_backend_is_rich_parity_and_byte_identical() {
    let options = DotIrOptions::new("dot");
    assert_eq!(options.render_backend, SvgRenderBackend::RichParity);
    assert_eq!(SvgRenderBackend::default(), SvgRenderBackend::RichParity);
    assert_eq!(SvgRenderBackend::RichParity.as_str(), "rich-parity");
    assert_eq!(SvgRenderBackend::DrawIr.as_str(), "draw-ir");
    assert_eq!(
        SvgRenderBackend::RichParity.render_stage(),
        "graphviz-rich-svg"
    );
    assert_eq!(SvgRenderBackend::DrawIr.render_stage(), "drawing-ir-svg");

    let baseline = existing_render(MINIMAL, Engine::Dot, false, false);
    let via_default = render_dot_via_ir_with_options(MINIMAL, &options).expect("default backend");
    assert_eq!(via_default.svg, baseline);
    assert_eq!(via_default.svg, render_dot_via_ir(MINIMAL, "dot").unwrap());
    let explicit_rich = render_dot_via_ir_with_options(
        MINIMAL,
        &DotIrOptions::new("dot").with_render_backend(SvgRenderBackend::RichParity),
    )
    .expect("explicit rich");
    assert_eq!(explicit_rich.svg, baseline);
    assert_eq!(
        render_from_artifacts(&via_default.artifacts, false).unwrap(),
        baseline
    );
    assert_eq!(
        render_from_artifacts_with_backend(
            &via_default.artifacts,
            false,
            SvgRenderBackend::RichParity
        )
        .unwrap(),
        baseline
    );
    // Rich pipeline trace keeps the historical render stage name.
    let render = via_default
        .artifacts
        .trace
        .nodes
        .iter()
        .find(|node| node.name == "render")
        .expect("render trace node");
    assert_eq!(render.options.get("renderer"), Some("graphviz-rich-svg"));
    assert_eq!(render.options.get("format"), Some("svg"));
}

#[test]
fn drawir_backend_renders_valid_svg_for_dot_flows() {
    let options = DotIrOptions::new("dot").with_render_backend(SvgRenderBackend::DrawIr);
    for (name, source) in [
        ("minimal", MINIMAL),
        ("diamond", DIAMOND),
        ("labels", LABELS),
        ("ports", PORTS),
        ("clusters", CLUSTERS),
        ("ranks", RANKS),
        ("attrs", ATTRS),
    ] {
        let rich = render_dot_via_ir_with_options(source, &DotIrOptions::new("dot"))
            .unwrap_or_else(|err| panic!("{name} rich: {err}"));
        let draw = render_dot_via_ir_with_options(source, &options)
            .unwrap_or_else(|err| panic!("{name} drawir: {err}"));
        verify_module(&draw.artifacts.draw_module).expect("draw verifies");
        assert!(
            draw.svg
                .starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg "),
            "{name}: unexpected svg prologue: {}",
            &draw.svg[..draw.svg.len().min(120)]
        );
        assert!(draw.svg.contains("class=\"draw-scene\""), "{name}");
        assert!(draw.svg.contains("class=\"draw-page\""), "{name}");
        assert!(draw.svg.contains("class=\"draw-shape\""), "{name}");
        assert!(draw.svg.contains("class=\"draw-path\""), "{name}");
        assert!(
            !draw.svg.contains("NaN") && !draw.svg.contains("inf"),
            "{name}"
        );
        assert!(draw.svg.trim_end().ends_with("</svg>"), "{name}");
        assert_ne!(
            draw.svg, rich.svg,
            "{name}: backends are not byte-identical"
        );
        assert_eq!(
            print_generic(&draw.artifacts.draw_module),
            print_generic(&rich.artifacts.draw_module),
            "{name}: DrawIR artifacts are shared"
        );
        assert_eq!(
            render_from_artifacts_with_backend(&rich.artifacts, false, SvgRenderBackend::DrawIr)
                .expect("render artifacts"),
            draw.svg,
            "{name}: artifact render matches pipeline"
        );
        assert_eq!(
            render_dot_via_ir_with_options(source, &options)
                .expect("repeat")
                .svg,
            draw.svg,
            "{name}: deterministic"
        );
    }

    let draw_pipeline = render_dot_via_ir_with_options(MINIMAL, &options)
        .expect("drawir")
        .artifacts
        .trace;
    let draw_render = draw_pipeline
        .nodes
        .iter()
        .find(|node| node.name == "render")
        .expect("render trace node");
    assert_eq!(
        draw_render.options.get("renderer"),
        Some("drawing-ir-svg"),
        "DrawIR render stage metadata"
    );
    assert_ne!(
        draw_render.options.get("renderer"),
        Some("graphviz-rich-svg"),
        "DrawIR render stage must not be labeled rich parity"
    );

    // Inline mode strips the XML declaration for the DrawIR backend too.
    let inline = render_dot_via_ir_with_options(MINIMAL, &options.clone().with_inline_svg(true))
        .expect("inline drawir");
    assert!(
        inline.svg.starts_with("<svg "),
        "{}",
        &inline.svg[..40.min(inline.svg.len())]
    );
}

fn svg_ellipse_attr(svg: &str, attr: &str) -> Vec<f64> {
    let needle = format!("{attr}=\"");
    let mut values = Vec::new();
    for chunk in svg.split("<ellipse").skip(1) {
        let tag = chunk.split("/>").next().unwrap_or(chunk);
        if let Some(pos) = tag.find(&needle) {
            let rest = &tag[pos + needle.len()..];
            let raw = rest.split('"').next().unwrap_or("");
            if let Ok(value) = raw.trim().parse::<f64>() {
                values.push(value);
            }
        }
    }
    values
}

#[test]
fn drawir_backend_geometry_and_text_diff_diagnostics() {
    let rich = render_dot_via_ir_with_options(MINIMAL, &DotIrOptions::new("dot")).expect("rich");
    let draw = render_dot_via_ir_with_options(
        MINIMAL,
        &DotIrOptions::new("dot").with_render_backend(SvgRenderBackend::DrawIr),
    )
    .expect("drawir");

    // Geometry content parity: the materialized DrawIR emits the same ellipse
    // centers/radii in layout coordinates that the rich page transforms with
    // its y-flip/margin transform (rich cy is the negated layout y).
    let rich_cx = svg_ellipse_attr(&rich.svg, "cx");
    let rich_cy = svg_ellipse_attr(&rich.svg, "cy");
    let rich_rx = svg_ellipse_attr(&rich.svg, "rx");
    let rich_ry = svg_ellipse_attr(&rich.svg, "ry");
    let draw_cx = svg_ellipse_attr(&draw.svg, "cx");
    let draw_cy = svg_ellipse_attr(&draw.svg, "cy");
    let draw_rx = svg_ellipse_attr(&draw.svg, "rx");
    let draw_ry = svg_ellipse_attr(&draw.svg, "ry");
    assert_eq!(rich_cx.len(), 2, "rich ellipses: {}", rich.svg);
    assert_eq!(draw_cx.len(), rich_cx.len(), "draw ellipses: {}", draw.svg);
    for i in 0..rich_cx.len() {
        assert!((rich_cx[i] - draw_cx[i]).abs() < 1e-9, "cx[{i}]");
        assert!(
            (rich_cy[i] + draw_cy[i]).abs() < 1e-9,
            "cy[{i}] rich {} draw {}",
            rich_cy[i],
            draw_cy[i]
        );
        assert!((rich_rx[i] - draw_rx[i]).abs() < 1e-9, "rx[{i}]");
        assert!((rich_ry[i] - draw_ry[i]).abs() < 1e-9, "ry[{i}]");
    }
    assert!(
        draw.svg.contains("edge-path"),
        "draw backend emits edge path"
    );
    // Text content differences are explicit known gaps of the shared
    // renderer/materialization:
    // - rich expands attribute escapes (\N -> node name), sets anchor=middle
    //   and baseline offsets; DrawIR keeps raw materialized label text.
    assert!(rich.svg.contains("text-anchor=\"middle\""));
    assert!(rich.svg.contains(">a</text>") && rich.svg.contains(">b</text>"));
    assert!(!draw.svg.contains("text-anchor="));
    assert!(draw.svg.contains(">\\N</text>"));
    assert!(draw.svg.contains("class=\"draw-text\""));
    // Formatting/id differences: rich emits DOCTYPE/comment/page transform
    // and plain Graphviz ids; DrawIR emits namespaced DrawIR markup.
    assert!(rich.svg.contains("<!DOCTYPE svg"));
    assert!(rich.svg.contains("transform=\"scale(1 1)"));
    assert!(!draw.svg.contains("<!DOCTYPE svg"));
    assert!(!draw.svg.contains("transform=\"scale(1 1)"));
    assert!(draw.svg.contains("id=\"node-shape_u3A_node_u3A_0\""));
}

fn rich_baseline_from_graph(graph: &Graph, inline: bool) -> String {
    let rich = if graph.layout.nop_level == 0 {
        graphviz::rich::from_graph_post_dot(graph, graphviz::rich::ImageTarget::Svg)
    } else {
        graphviz::rich::from_graph_post_nop(graph, graphviz::rich::ImageTarget::Svg, true)
    };
    let mut bytes = Vec::new();
    rich.to_svg_compat(&mut bytes, inline)
        .expect("rich to_svg_compat");
    String::from_utf8(bytes).expect("utf8 svg")
}

#[allow(
    clippy::vec_init_then_push,
    reason = "engine list is assembled from feature-gated entries"
)]
fn feature_engines() -> Vec<&'static str> {
    let mut engines = Vec::new();
    #[cfg(feature = "layout-dot")]
    engines.push("dot");
    #[cfg(feature = "layout-neato")]
    engines.push("neato");
    #[cfg(feature = "layout-fdp")]
    engines.push("fdp");
    #[cfg(feature = "layout-sfdp")]
    engines.push("sfdp");
    #[cfg(feature = "layout-twopi")]
    engines.push("twopi");
    #[cfg(feature = "layout-circo")]
    engines.push("circo");
    #[cfg(feature = "layout-osage")]
    engines.push("osage");
    #[cfg(feature = "layout-patchwork")]
    engines.push("patchwork");
    engines
}

fn engine_source(engine_name: &str) -> &'static str {
    if engine_name == "patchwork" || engine_name == "osage" {
        r#"graph { a -- b; a -- c; }"#
    } else if engine_name == "circo" || engine_name == "twopi" {
        r#"digraph { a -> b; b -> c; c -> a; d -> a; }"#
    } else {
        DIAMOND
    }
}

#[test]
fn default_svg_render_projects_layered_graph_through_verified_ir() {
    for engine_name in feature_engines() {
        let engine = Engine::parse(engine_name).expect("engine parses");
        let source = engine_source(engine_name);
        let mut graph = parse_dot(source).expect("parse dot");
        gvc::layout(&mut graph, engine).expect("layout");
        let baseline = rich_baseline_from_graph(&graph, false);

        let projection =
            project_layered_graph_through_ir(&graph, engine_name, &DotIrOptions::new(engine_name))
                .expect("project graph through IR");
        assert_eq!(projection.engine, engine_name);
        verify_module(&projection.text_module).expect("text module verifies");
        verify_module(&projection.layout_module).expect("layout module verifies");
        verify_module(&projection.draw_module).expect("draw module verifies");
        assert_eq!(
            projection
                .trace
                .nodes
                .iter()
                .map(|node| node.name.as_str())
                .collect::<Vec<_>>(),
            vec!["normalize", "lower", "layout", "materialize"]
        );
        assert_eq!(
            projection
                .stages
                .iter()
                .map(|s| s.kind.as_str())
                .collect::<Vec<_>>(),
            vec!["normalize", "lower", "layout", "materialize"]
        );
        let reconstructed = projection.reconstruct_graph().expect("reconstruct");
        assert_eq!(reconstructed.layout, graph.layout);
        assert_eq!(rich_baseline_from_graph(&reconstructed, false), baseline);

        // Public render_svg routes through the verified IR projection.
        let before = default_svg_ir_projection_count();
        let mut out = Vec::new();
        render_svg(&graph, &mut out, false).expect("render_svg");
        assert_eq!(out, baseline.as_bytes(), "{engine_name}: render_svg bytes");
        assert_eq!(
            default_svg_ir_projection_count(),
            before + 1,
            "{engine_name}: render_svg must project through IR"
        );

        // Default Job::render(SVG) routes through the verified IR projection.
        let mut job_graph = parse_dot(source).expect("parse dot");
        gvc::layout(&mut job_graph, engine).expect("layout");
        let job = Job {
            engine,
            format: Format::Svg,
            diagnostics: Default::default(),
            y_invert: false,
            subgraph_layouts: false,
        };
        let before = default_svg_ir_projection_count();
        let mut job_out = Vec::new();
        job.render(&mut job_graph, &mut job_out)
            .expect("job render");
        assert_eq!(
            job_out,
            baseline.as_bytes(),
            "{engine_name}: Job::render bytes"
        );
        assert_eq!(
            default_svg_ir_projection_count(),
            before + 1,
            "{engine_name}: Job::render must project through IR"
        );
    }
}

#[test]
fn default_library_svg_parity_across_fixtures() {
    for (name, source) in source_fixtures() {
        for engine_name in feature_engines() {
            let engine = Engine::parse(engine_name).expect("engine parses");
            let mut graph = parse_dot(source).expect("parse dot");
            gvc::layout(&mut graph, engine).expect("layout");
            let baseline = rich_baseline_from_graph(&graph, false);
            let before = default_svg_ir_projection_count();
            let mut job_out = Vec::new();
            let job = Job {
                engine,
                format: Format::Svg,
                diagnostics: Default::default(),
                y_invert: false,
                subgraph_layouts: false,
            };
            job.render(&mut graph, &mut job_out).expect("job render");
            assert_eq!(
                job_out,
                baseline.as_bytes(),
                "{name}/{engine_name}: default SVG bytes differ"
            );
            assert_eq!(
                default_svg_ir_projection_count(),
                before + 1,
                "{name}/{engine_name}: default render bypassed IR"
            );
        }
    }
}

#[test]
fn default_cli_svg_matches_rich_baseline_and_invalid_input_errors_unchanged() {
    let fixtures = [
        ("minimal", MINIMAL),
        ("diamond", DIAMOND),
        ("labels", LABELS),
    ];
    for (name, source) in fixtures {
        let mut child = Command::new(env!("CARGO_BIN_EXE_dot"))
            .args(["-Tsvg"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn dot");
        child
            .stdin
            .take()
            .expect("piped stdin")
            .write_all(source.as_bytes())
            .expect("write stdin");
        let out = child.wait_with_output().expect("wait dot");
        assert_eq!(out.status.code(), Some(0), "{name}: exit code");
        assert!(out.stderr.is_empty(), "{name}: stderr: {:?}", out.stderr);
        let graph = existing_layout(source, Engine::Dot);
        let baseline = rich_baseline_from_graph(&graph, false);
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            baseline,
            "{name}: CLI dot -Tsvg bytes differ from rich baseline"
        );
    }

    let mut child = Command::new(env!("CARGO_BIN_EXE_dot"))
        .args(["-Tsvg"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn dot");
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(b"digraph { a -> }")
        .expect("write stdin");
    let out = child.wait_with_output().expect("wait dot");
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "Error: <stdin>: syntax error in line 1 near '}'\n"
    );
}

fn scalar_attributes(svg: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let bytes = svg.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'=' && i + 1 < bytes.len() && bytes[i + 1] == b'"' {
            let start = i + 2;
            let mut end = start;
            while end < bytes.len() && bytes[end] != b'"' {
                end += 1;
            }
            let value = &svg[start..end];
            if value.parse::<f64>().is_ok() {
                let mut name_start = i;
                while name_start > 0 {
                    let c = bytes[name_start - 1];
                    if c.is_ascii_alphanumeric() || c == b'-' || c == b':' {
                        name_start -= 1;
                    } else {
                        break;
                    }
                }
                out.push((svg[name_start..i].to_string(), value.to_string()));
            }
            i = end;
        }
        i += 1;
    }
    out
}

fn anchor_attributes(svg: &str) -> Vec<String> {
    let needle = "text-anchor=\"";
    let mut out = Vec::new();
    let mut rest = svg;
    while let Some(pos) = rest.find(needle) {
        let start = pos + needle.len();
        let end = rest[start..].find('"').map(|e| start + e).unwrap_or(start);
        out.push(rest[start..end].to_string());
        rest = &rest[end..];
    }
    out
}

#[test]
fn drawir_and_rich_share_emission_primitives_on_same_geometry() {
    let source = r##"digraph shared {
      node [shape=box, penwidth=1.5];
      a [label="hi & bye", fillcolor="#ff8000", style=filled];
      a -> b [label="edge", penwidth=2.25];
    }"##;
    let rich =
        render_dot_via_ir_with_options(source, &DotIrOptions::new("dot")).expect("rich backend");
    let draw = render_dot_via_ir_with_options(
        source,
        &DotIrOptions::new("dot").with_render_backend(SvgRenderBackend::DrawIr),
    )
    .expect("drawir backend");

    let mut checked = 0;
    for (backend, svg) in [("rich", &rich.svg), ("drawir", &draw.svg)] {
        for (name, value) in scalar_attributes(svg) {
            if !matches!(
                name.as_str(),
                "x" | "y"
                    | "cx"
                    | "cy"
                    | "rx"
                    | "ry"
                    | "r"
                    | "x1"
                    | "y1"
                    | "x2"
                    | "y2"
                    | "stroke-width"
            ) {
                continue;
            }
            let parsed: f64 = value.parse().expect("numeric attribute");
            assert_eq!(
                value,
                drawing_ir::emit::format_double(parsed),
                "{backend} attribute {name} is not emitted through the shared number primitive"
            );
            checked += 1;
        }
        for anchor in anchor_attributes(svg) {
            assert_eq!(
                anchor,
                drawing_ir::emit::text_anchor_value(&anchor),
                "{backend} anchor is not a shared canonical token"
            );
            checked += 1;
        }
    }
    assert!(checked > 0, "no shared primitives were emitted");
    assert!(
        !anchor_attributes(&rich.svg).is_empty(),
        "rich backend emitted no text-anchor primitive"
    );
}
