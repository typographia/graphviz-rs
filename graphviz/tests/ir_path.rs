//! T-113: assert every output format and shipped CLI tool goes through the
//! single graph store, and that the default path does not build a second graph
//! copy for rendering.  Parsed graphs carry chunk-backed attribute tables, so
//! every format and tool observes the diagram chunk façade and reads chunk
//! storage; the plain renderer borrows names/shape/style/color from the graph
//! but still materializes per-element mutable geometry working rows (labels,
//! ports, resolved shapes, clipped splines) documented in
//! docs/ARCHITECTURE-IR.md; its zero-copy assertion stays explicitly ignored.

use graphviz::cgraph::parser::parse_dot;
use graphviz::gvc::{self, Engine, Format, Job};
use graphviz::ir_path;
use std::cell::RefCell;

const SRC: &str = "digraph G { a [URL=\"a.html\", tooltip=\"A\"]; b [URL=\"b.html\"]; a -> b [URL=\"e.html\"]; b -> c; a -> c; }";

fn laid_out() -> graphviz::cgraph::model::Graph {
    let mut graph = parse_dot(SRC).expect("parse fixture");
    gvc::layout(&mut graph, Engine::Dot).expect("layout fixture");
    graph
}

/// Every non-SVG format named by T-113, gated exactly like the build features.
fn format_cases() -> Vec<(Format, &'static str)> {
    let mut cases = vec![
        (Format::Canon, "canon"),
        (Format::Dot, "dot"),
        (Format::Gv, "gv"),
        (Format::Plain, "plain"),
        (Format::PlainExt, "plain-ext"),
        (Format::Json0, "json0"),
        (Format::DotJson, "dot_json"),
        (Format::Json, "json"),
        (Format::XdotJson, "xdot_json"),
        (Format::Xdot, "xdot"),
        (Format::Xdot12, "xdot1.2"),
        (Format::Xdot14, "xdot1.4"),
    ];
    #[cfg(feature = "render-extra")]
    {
        cases.extend([
            (Format::Fig, "fig"),
            (Format::Pic, "pic"),
            (Format::Pov, "pov"),
            (Format::Tk, "tk"),
            (Format::Cmap, "cmap"),
            (Format::Cmapx, "cmapx"),
            (Format::CmapxNp, "cmapx_np"),
            (Format::Imap, "imap"),
            (Format::ImapNp, "imap_np"),
            (Format::Ismap, "ismap"),
        ]);
    }
    cases
}

fn svg_family() -> Vec<(Format, &'static str)> {
    let mut cases = vec![(Format::Svg, "svg"), (Format::SvgInline, "svg_inline")];
    #[cfg(feature = "svgz")]
    cases.push((Format::Svgz, "svgz"));
    cases
}

fn all_format_cases() -> Vec<(Format, &'static str)> {
    let mut cases = format_cases();
    cases.extend(svg_family());
    cases
}

#[test]
fn parsed_graph_publishes_diagram_chunk_without_graph_export() {
    ir_path::reset();
    let graph = parse_dot(SRC).expect("parse fixture");
    assert!(graph.is_chunk_backed());
    let snap = ir_path::snapshot();
    assert_eq!(snap.diagram_chunk_exports, 0, "{snap:?}");
    assert_eq!(
        snap.diagram_attr_table_walks, 0,
        "parser re-walked attribute tables at publish: {snap:?}"
    );
    assert_eq!(snap.diagram_chunk_reconstructions, 0, "{snap:?}");
    assert_eq!(snap.graph_to_module_calls, 0, "{snap:?}");
    assert_eq!(snap.module_to_graph_calls, 0, "{snap:?}");
}

#[test]
fn every_format_observes_a_graph_store_read() {
    for (format, name) in all_format_cases() {
        let mut graph = laid_out();
        ir_path::reset();
        let job = Job {
            engine: Engine::Dot,
            format,
            diagnostics: RefCell::new(Default::default()),
            y_invert: false,
            subgraph_layouts: false,
        };
        let mut out = Vec::new();
        job.render(&mut graph, &mut out)
            .unwrap_or_else(|err| panic!("render {name}: {err}"));
        assert!(!out.is_empty(), "{name}: empty output");
        let snap = ir_path::snapshot();
        assert_eq!(
            snap.format_reads.get(name).copied().unwrap_or(0),
            1,
            "{name}: render entry point did not read the graph store: {snap:?}"
        );
        assert!(
            snap.chunk_attr_reads > 0,
            "{name}: render never read an attribute from the diagram chunk: {snap:?}"
        );
        assert!(
            graph.is_chunk_backed(),
            "{name}: rendering replaced the chunk-backed graph store"
        );
    }
}

#[test]
fn svg_family_projects_through_ir_storage() {
    for (format, name) in svg_family() {
        let mut graph = laid_out();
        ir_path::reset();
        let job = Job {
            engine: Engine::Dot,
            format,
            diagnostics: RefCell::new(Default::default()),
            y_invert: false,
            subgraph_layouts: false,
        };
        let mut out = Vec::new();
        job.render(&mut graph, &mut out)
            .unwrap_or_else(|err| panic!("render {name}: {err}"));
        let snap = ir_path::snapshot();
        assert_eq!(
            snap.format_reads.get(name).copied().unwrap_or(0),
            1,
            "{name}: render entry point did not read the graph store: {snap:?}"
        );
        assert_eq!(
            snap.format_ir_reads.get(name).copied().unwrap_or(0),
            1,
            "{name}: default path did not project through Drawing IR/LayoutIR: {snap:?}"
        );
        assert!(
            graph.is_chunk_backed(),
            "{name}: rendering replaced the chunk-backed graph store"
        );
        assert_eq!(
            snap.layout_chunk_publishes, 1,
            "{name}: default SVG did not publish the layout chunk: {snap:?}"
        );
        assert_eq!(
            snap.layout_chunk_reads, 1,
            "{name}: default SVG did not consume the layout chunk view: {snap:?}"
        );
        assert!(
            snap.chunk_attr_reads > 0,
            "{name}: default SVG never read chunk-backed attributes: {snap:?}"
        );
    }
}

#[test]
fn non_svg_formats_render_without_a_second_graph_copy() {
    for (format, name) in format_cases() {
        if svg_family().iter().any(|(svg, _)| *svg == format) {
            continue;
        }
        let mut graph = laid_out();
        ir_path::reset();
        let job = Job {
            engine: Engine::Dot,
            format,
            diagnostics: RefCell::new(Default::default()),
            y_invert: false,
            subgraph_layouts: false,
        };
        let mut out = Vec::new();
        job.render(&mut graph, &mut out)
            .unwrap_or_else(|err| panic!("render {name}: {err}"));
        let snap = ir_path::snapshot();
        assert_eq!(
            snap.graph_constructions, 0,
            "{name}: rendering built an independent Graph copy: {snap:?}"
        );
    }
}

#[test]
fn render_paths_do_not_use_legacy_graph_bridges() {
    for (format, name) in all_format_cases() {
        let mut graph = laid_out();
        ir_path::reset();
        let job = Job {
            engine: Engine::Dot,
            format,
            diagnostics: RefCell::new(Default::default()),
            y_invert: false,
            subgraph_layouts: false,
        };
        let mut out = Vec::new();
        job.render(&mut graph, &mut out)
            .unwrap_or_else(|err| panic!("render {name}: {err}"));
        let snap = ir_path::snapshot();
        assert_eq!(snap.graph_constructions, 0, "{name}: {snap:?}");
        assert_eq!(snap.diagram_chunk_exports, 0, "{name}: {snap:?}");
        assert_eq!(snap.diagram_chunk_reconstructions, 0, "{name}: {snap:?}");
        assert_eq!(snap.graph_to_module_calls, 0, "{name}: {snap:?}");
        assert_eq!(snap.module_to_graph_calls, 0, "{name}: {snap:?}");
        assert_eq!(snap.layout_state_full_copies, 0, "{name}: {snap:?}");
        if svg_family().iter().any(|(svg, _)| *svg == format) {
            assert_eq!(
                snap.format_ir_reads.get(name).copied().unwrap_or(0),
                1,
                "{name}: SVG must consume the published layout chunk: {snap:?}"
            );
        }
    }
}

#[test]
fn non_svg_formats_read_ir_storage() {
    for (format, name) in format_cases() {
        if svg_family().iter().any(|(svg, _)| *svg == format) {
            continue;
        }
        let mut graph = laid_out();
        ir_path::reset();
        let job = Job {
            engine: Engine::Dot,
            format,
            diagnostics: RefCell::new(Default::default()),
            y_invert: false,
            subgraph_layouts: false,
        };
        let mut out = Vec::new();
        job.render(&mut graph, &mut out)
            .unwrap_or_else(|err| panic!("render {name}: {err}"));
        let snap = ir_path::snapshot();
        assert_eq!(
            snap.format_ir_reads.get(name).copied().unwrap_or(0),
            1,
            "T-003 blocker: {name} still renders the working Graph directly: {snap:?}"
        );
        assert!(
            snap.chunk_attr_reads > 0,
            "T-003 blocker: {name} never read chunk-backed attributes: {snap:?}"
        );
        assert_eq!(
            snap.layout_chunk_publishes, 0,
            "{name}: non-SVG format unexpectedly published a layout chunk: {snap:?}"
        );
        assert_eq!(
            snap.layout_chunk_reads, 0,
            "{name}: non-SVG format unexpectedly read a layout chunk: {snap:?}"
        );
        assert!(
            graph.is_chunk_backed(),
            "{name}: rendering replaced the chunk-backed graph store"
        );
    }
}

#[test]
fn svg_render_does_not_construct_a_second_graph() {
    let mut graph = laid_out();
    ir_path::reset();
    let job = Job {
        engine: Engine::Dot,
        format: Format::Svg,
        diagnostics: RefCell::new(Default::default()),
        y_invert: false,
        subgraph_layouts: false,
    };
    let before = graphviz::ir_pipeline::default_svg_ir_projection_count();
    let mut out = Vec::new();
    job.render(&mut graph, &mut out).expect("render svg");
    let snap = ir_path::snapshot();
    assert_eq!(
        snap.graph_constructions, 0,
        "T-003 blocker: SVG rendering rebuilt a Graph from IR: {snap:?}"
    );
    assert_eq!(
        graphviz::ir_pipeline::default_svg_ir_projection_count(),
        before + 1,
        "default SVG did not publish/consume the layout chunk"
    );
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &byte in bytes {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[test]
fn plain_output_byte_snapshot_is_unchanged() {
    let graph = laid_out();
    let mut out = Vec::new();
    graphviz::render::plain::render_plain(&graph, &mut out, false, false).expect("render plain");
    assert_eq!(out.len(), 531, "plain output length changed");
    assert_eq!(
        fnv1a(&out),
        0x169b_50fa_28ec_5e30,
        "plain output bytes changed"
    );
}

#[test]
fn plain_render_tracks_mutable_geometry_working_rows() {
    let graph = laid_out();
    ir_path::reset();
    let mut out = Vec::new();
    graphviz::render::plain::render_plain(&graph, &mut out, false, false).expect("render plain");
    let snap = ir_path::snapshot();
    let expected = graph.n_nodes() + graph.subgraph(&[]).edges.len();
    assert!(
        expected > 0,
        "fixture must have nodes/edges for the copy tracker"
    );
    assert_eq!(
        snap.plain_element_copies, expected as u64,
        "plain renderer should only materialize one mutable geometry row per node/edge: {snap:?}"
    );
    assert!(
        snap.chunk_attr_reads > 0,
        "plain renderer must read chunk-backed attributes: {snap:?}"
    );
    assert_eq!(snap.diagram_chunk_exports, 0, "{snap:?}");
    assert_eq!(snap.graph_constructions, 0, "{snap:?}");
}

#[test]
#[ignore = "T-110/T-113: the plain renderer still materializes NodeGeom (440 B) /
            EdgeGeom (480 B) geometry working rows per element (labels, ports,
            resolved shapes, clipped splines); node names and shape/style/color
            strings now borrow the graph attribute facade, but turning the
            mutable geometry rows into borrowed views requires rewriting the
            plain adjust/port/spline pipeline (docs/ARCHITECTURE-IR.md)"]
fn plain_render_does_not_copy_elements() {
    let graph = laid_out();
    ir_path::reset();
    let mut out = Vec::new();
    graphviz::render::plain::render_plain(&graph, &mut out, false, false).expect("render plain");
    let snap = ir_path::snapshot();
    assert_eq!(
        snap.plain_element_copies, 0,
        "T-003 blocker: plain renderer copied per-element structures: {snap:?}"
    );
}

#[cfg(feature = "tools")]
mod tools {
    use super::{all_format_cases, svg_family};
    use std::io::Write as _;
    use std::process::{Command, Stdio};

    struct Run {
        stdout: String,
        stderr: String,
        code: i32,
    }

    fn run(bin: &str, tag: &str, args: &[&str], stdin: &str) -> Run {
        let mut child = Command::new(bin)
            .args(args)
            .env("GRAPHVIZ_IR_PATH_TRACE", "1")
            .env("GRAPHVIZ_IR_PATH_TAG", tag)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn tool");
        child
            .stdin
            .as_mut()
            .expect("stdin")
            .write_all(stdin.as_bytes())
            .expect("write stdin");
        let out = child.wait_with_output().expect("wait tool");
        Run {
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
            code: out.status.code().unwrap_or(-1),
        }
    }

    fn assert_events(run: &Run, tag: &str, events: &[&str], tool: &str) {
        assert_eq!(run.code, 0, "{tool}: nonzero exit; stderr={}", run.stderr);
        for event in events {
            let needle = format!("tag={tag} event={event}");
            assert!(
                run.stderr.contains(&needle),
                "{tool}: missing `{needle}` in stderr:\n{}",
                run.stderr
            );
        }
    }

    fn assert_no_legacy_events(run: &Run, tag: &str, tool: &str) {
        for event in [
            "diagram-chunk-export",
            "diagram-chunk-reconstruct",
            "graph-to-module",
            "module-to-graph",
            "layout-state-full-copy",
        ] {
            let needle = format!("tag={tag} event={event}");
            assert!(
                !run.stderr.contains(&needle),
                "{tool}: unexpected legacy event `{needle}`; stderr:\n{}",
                run.stderr
            );
        }
    }

    #[test]
    fn ccomps_reads_and_writes_the_graph_store() {
        let run = run(
            env!("CARGO_BIN_EXE_ccomps"),
            "ccomps",
            &[],
            "digraph G { a -> b; }\n",
        );
        assert_events(
            &run,
            "ccomps",
            &["read-graph-store", "write-graph-store"],
            "ccomps",
        );
        assert!(run.stdout.contains("a -> b;"));
    }

    #[test]
    fn edgepaint_reads_and_writes_the_graph_store() {
        let graph = "digraph {\n graph [bb=\"0,0,54,108\"];\n a [height=0.5, pos=\"27,90\", width=0.75];\n b [height=0.5, pos=\"27,18\", width=0.75];\n a -> b [pos=\"e,27,36.104 27,71.697 27,63.983 27,54.712 27,46.112\"];\n}\n";
        let run = run(
            env!("CARGO_BIN_EXE_edgepaint"),
            "edgepaint",
            &["--color_scheme=gray"],
            graph,
        );
        assert_events(
            &run,
            "edgepaint",
            &["read-graph-store", "write-graph-store"],
            "edgepaint",
        );
    }

    #[test]
    fn gvmap_reads_and_writes_the_graph_store() {
        let run = run(
            env!("CARGO_BIN_EXE_gvmap"),
            "gvmap",
            &[],
            "digraph G { a [pos=\"0,0\"]; b [pos=\"10,10\"]; a -> b; }\n",
        );
        assert_events(
            &run,
            "gvmap",
            &["read-graph-store", "write-graph-store"],
            "gvmap",
        );
    }

    #[test]
    fn gvgen_invocation_is_observed() {
        let run = run(env!("CARGO_BIN_EXE_gvgen"), "gvgen", &["-k3"], "");
        assert_events(&run, "gvgen", &["tool:gvgen"], "gvgen");
        assert!(run.stdout.contains("graph"));
    }

    #[test]
    fn dot_cli_default_svg_reads_chunk_storage() {
        let run = run(
            env!("CARGO_BIN_EXE_dot"),
            "dot",
            &["-Tsvg"],
            "digraph G { a [label=\"A\"]; a -> b; }\n",
        );
        assert_events(
            &run,
            "dot",
            &[
                "read-graph-store",
                "diagram-chunk-direct",
                "read-chunk",
                "read-format:svg",
                "ir-projection:svg",
                "layout-chunk-publish",
                "layout-chunk-read",
            ],
            "dot",
        );
        assert_no_legacy_events(&run, "dot", "dot");
        assert!(run.stdout.contains("<svg"));
    }

    #[test]
    fn dot_cli_every_format_reads_chunk_storage() {
        let svg = svg_family();
        for (_, name) in all_format_cases() {
            let run = run(
                env!("CARGO_BIN_EXE_dot"),
                name,
                &[&format!("-T{name}")],
                super::SRC,
            );
            assert_eq!(run.code, 0, "dot -T{name}: nonzero; stderr={}", run.stderr);
            assert!(!run.stdout.is_empty(), "dot -T{name}: empty output");
            let required = [
                "read-graph-store",
                "diagram-chunk-direct",
                "read-chunk",
                "ir-projection",
            ];
            for event in required {
                let needle = format!("tag={name} event={event}");
                assert!(
                    run.stderr.contains(&needle),
                    "dot -T{name}: missing `{needle}`; stderr:\n{}",
                    run.stderr
                );
            }
            let format_read = format!("tag={name} event=read-format:{name}");
            assert!(
                run.stderr.contains(&format_read),
                "dot -T{name}: missing format read trace; stderr:\n{}",
                run.stderr
            );
            let format_projection = format!("tag={name} event=ir-projection:{name}");
            assert!(
                run.stderr.contains(&format_projection),
                "dot -T{name}: missing format projection trace; stderr:\n{}",
                run.stderr
            );
            assert_no_legacy_events(&run, name, &format!("dot -T{name}"));
            let is_svg = svg.iter().any(|(_, svg_name)| *svg_name == name);
            for event in ["layout-chunk-publish", "layout-chunk-read"] {
                let needle = format!("tag={name} event={event}");
                if is_svg {
                    assert!(
                        run.stderr.contains(&needle),
                        "dot -T{name}: missing `{needle}`; stderr:\n{}",
                        run.stderr
                    );
                } else {
                    assert!(
                        !run.stderr.contains(&needle),
                        "dot -T{name}: unexpected `{needle}`; stderr:\n{}",
                        run.stderr
                    );
                }
            }
        }
    }

    #[test]
    fn cli_tools_read_and_write_ir_storage() {
        // ccomps / edgepaint / gvmap own exactly one parsed Graph (the store);
        // gvgen currently has no store to read.  The trace prefix stays the
        // same, so enabling the façade only needs an `ir-projection` event
        // from the shared render/parse boundary.
        for (bin, tag, args, stdin) in [
            (
                env!("CARGO_BIN_EXE_ccomps"),
                "ccomps",
                &[][..],
                "digraph G { a -> b; }\n",
            ),
            (
                env!("CARGO_BIN_EXE_edgepaint"),
                "edgepaint",
                &["--color_scheme=gray"][..],
                "digraph { a [pos=\"0,0\"]; b [pos=\"10,10\"]; a -> b [pos=\"e,0,0 10,10\"]; }\n",
            ),
            (
                env!("CARGO_BIN_EXE_gvmap"),
                "gvmap",
                &[][..],
                "digraph G { a [pos=\"0,0\"]; b [pos=\"10,10\"]; a -> b; }\n",
            ),
            (env!("CARGO_BIN_EXE_gvgen"), "gvgen", &["-k3"][..], ""),
        ] {
            let run = run(bin, tag, args, stdin);
            let needle = format!("tag={tag} event=ir-projection");
            assert!(
                run.stderr.contains(&needle),
                "T-003 blocker: {tag} never projected through IR; stderr:\n{}",
                run.stderr
            );
            let direct = format!("tag={tag} event=diagram-chunk-direct");
            assert!(
                run.stderr.contains(&direct),
                "T-014 blocker: {tag} did not publish a chunk-backed diagram store; stderr:\n{}",
                run.stderr
            );
            let read_chunk = format!("tag={tag} event=read-chunk");
            assert!(
                run.stderr.contains(&read_chunk),
                "T-113 blocker: {tag} never read diagram chunk storage; stderr:\n{}",
                run.stderr
            );
            assert_no_legacy_events(&run, tag, tag);
            if tag == "gvgen" {
                let row_read = format!("tag={tag} event=diagram-chunk-read");
                assert!(
                    run.stderr.contains(&row_read),
                    "T-113 blocker: {tag} never read diagram chunk rows; stderr:\n{}",
                    run.stderr
                );
            }
        }
    }
}
