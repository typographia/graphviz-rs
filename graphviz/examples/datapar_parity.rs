//! Fixed deterministic workload for the T-143 parallel-parity gate.
//!
//! Run under `DATAPAR_THREADS=1`, `2` and `4`; the printed line must be
//! byte-identical because [`par_map_exact`] decomposes work by item count
//! only and never reduces across items.
//!
//! ```text
//! cargo run -q -p graphviz-rs --example datapar_parity --features datapar,layout-tala
//! ```

use drawing_ir::layout_problem::{
    LayoutResult, PlacedCluster, PlacedEdge, PlacedNode, Point, SplineKind,
};
use drawing_ir::text_metrics::{FontSpec, TextMetrics};
use drawing_ir::{Attr, LayoutDeltaChunk, Module, Operation, Type, verify_at_boundary};
use graphviz::cgraph::parser::parse_dot;
use graphviz::common::datapar::par_map_exact;
use graphviz::common::text_metrics::{
    DEFAULT_FONT_FAMILY, GraphvizTextMetrics, measure_label_blocks, measure_label_lines,
};
use graphviz::gvc::{self, Engine};
use graphviz::render::plain::render_plain;

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
const ITEMS: usize = 4099;

fn mix(index: usize, value: &u64) -> u64 {
    let mut x = value
        .wrapping_mul(0x9e37_79b9_7f4a_7c15)
        .wrapping_add(index as u64 + 1);
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    x.wrapping_mul(0x94d0_49bb_1331_11eb) ^ (x >> 31)
}

fn main() {
    let items: Vec<u64> = (0..ITEMS as u64)
        .map(|i| i.wrapping_mul(0x2545_f491_4f6c_dd1d ^ 0xa5a5_a5a5))
        .collect();
    let results = par_map_exact(&items, mix);
    let mut hash = FNV_OFFSET;
    for (index, value) in results.iter().enumerate() {
        for byte in (index as u64).to_le_bytes() {
            hash = (hash ^ byte as u64).wrapping_mul(FNV_PRIME);
        }
        for byte in value.to_le_bytes() {
            hash = (hash ^ byte as u64).wrapping_mul(FNV_PRIME);
        }
    }
    println!("items={} hash={hash:016x}", results.len());

    // Renderer-level parity: plain text output must not depend on thread count.
    let mut source = String::from("digraph par {\n");
    for i in 0..300 {
        source.push_str(&format!("  n{i} [label=\"node {i}\"];\n"));
        if i > 0 {
            source.push_str(&format!("  n{} -> n{i};\n", i - 1));
        }
    }
    source.push_str("}\n");
    let mut graph = parse_dot(&source).expect("parse parity graph");
    gvc::layout(&mut graph, Engine::Dot).expect("layout parity graph");
    let mut plain = Vec::new();
    render_plain(&graph, &mut plain, false, false).expect("plain");
    let mut plain_hash = FNV_OFFSET;
    for byte in &plain {
        plain_hash = (plain_hash ^ u64::from(*byte)).wrapping_mul(FNV_PRIME);
    }
    println!("plain bytes={} hash={plain_hash:016x}", plain.len());

    // Text-metrics batch parity: deterministic input order across threads.
    let font = FontSpec::new(DEFAULT_FONT_FAMILY, 12.0, false, false).expect("font");
    let blocks: Vec<Vec<String>> = (0..257)
        .map(|i| vec![format!("node {i}"), format!("label {i} ✓")])
        .collect();
    let batch = measure_label_blocks(&blocks, &font);
    let serial: Vec<_> = blocks
        .iter()
        .map(|lines| measure_label_lines(&GraphvizTextMetrics, &font, lines))
        .collect();
    assert_eq!(batch, serial);
    let mut text_hash = FNV_OFFSET;
    for extent in &batch {
        for byte in extent.width.to_bits().to_le_bytes() {
            text_hash = (text_hash ^ u64::from(byte)).wrapping_mul(FNV_PRIME);
        }
        for byte in extent.height.to_bits().to_le_bytes() {
            text_hash = (text_hash ^ u64::from(byte)).wrapping_mul(FNV_PRIME);
        }
        for byte in (extent.line_count as u64).to_le_bytes() {
            text_hash = (text_hash ^ u64::from(byte)).wrapping_mul(FNV_PRIME);
        }
    }
    let _ = GraphvizTextMetrics.measure("probe", &font);
    println!("text_metrics blocks={} hash={text_hash:016x}", batch.len());

    // Non-orthogonal neato spline routing: obstacle routes are computed per
    // independent edge and merged in edge order, so the geometry bytes are
    // identical at every thread count.
    let mut neato_source = String::from("graph par { splines=true; overlap=false;\n");
    for i in 0..64 {
        let row = i % 8;
        let col = i / 8;
        neato_source.push_str(&format!(
            "  n{i} [pos=\"{},{}\"];\n",
            col as f64 * 90.0,
            row as f64 * 90.0
        ));
    }
    for i in 0..63 {
        if i % 8 != 7 {
            neato_source.push_str(&format!("  n{i} -- n{};\n", i + 1));
        }
        if i % 8 == 3 {
            neato_source.push_str(&format!("  n{i} -- n{};\n", i + 11));
        }
    }
    neato_source.push_str("}\n");
    let mut neato = parse_dot(&neato_source).expect("parse neato parity graph");
    gvc::layout(&mut neato, Engine::Neato).expect("layout neato parity graph");
    let mut spline_count = 0usize;
    let mut neato_hash = FNV_OFFSET;
    for spline in neato.layout.splines.iter().flatten() {
        for bezier in &spline.list {
            spline_count += 1;
            for point in &bezier.list {
                for byte in point.0.to_bits().to_le_bytes() {
                    neato_hash = (neato_hash ^ u64::from(byte)).wrapping_mul(FNV_PRIME);
                }
                for byte in point.1.to_bits().to_le_bytes() {
                    neato_hash = (neato_hash ^ u64::from(byte)).wrapping_mul(FNV_PRIME);
                }
            }
        }
    }
    assert!(spline_count > 0, "neato parity graph must route splines");
    println!(
        "neato_splines beziers={} hash={neato_hash:016x}",
        spline_count
    );

    // Layout-state chunk encoding: every chunk writes its own encoded slot;
    // parallel chunk encoding concatenates in the fixed chunk order.
    let mut svg_source =
        String::from("digraph par_svg {\n  node [style=filled, fillcolor=\"red:blue\"];\n");
    for i in 0..160 {
        svg_source.push_str(&format!("  n{i} [label=\"node {i}\"];\n"));
        if i > 0 {
            svg_source.push_str(&format!("  n{} -> n{i};\n", i - 1));
        }
    }
    svg_source.push_str("}\n");
    let mut svg_graph = parse_dot(&svg_source).expect("parse svg parity graph");
    gvc::layout(&mut svg_graph, Engine::Dot).expect("layout svg parity graph");
    let state = graphviz::layout_storage::layout_to_state(&svg_graph.layout);
    let state_chunk = drawing_ir::LayoutStateChunk::encode(&state).expect("layout state chunk");
    let mut chunk_hash = FNV_OFFSET;
    for chunk in state_chunk.chunks() {
        for byte in chunk.as_bytes() {
            chunk_hash = (chunk_hash ^ u64::from(*byte)).wrapping_mul(FNV_PRIME);
        }
    }
    println!(
        "layout_state chunks={} bytes={} hash={chunk_hash:016x}",
        state_chunk.chunks().len(),
        state_chunk.byte_len()
    );
    let layout_chunk = svg_graph
        .layout
        .publish_layout_chunk(&svg_graph)
        .expect("layout chunk");
    let mut layout_chunk_hash = FNV_OFFSET;
    for chunk in layout_chunk.chunks() {
        for byte in chunk.as_bytes() {
            layout_chunk_hash = (layout_chunk_hash ^ u64::from(*byte)).wrapping_mul(FNV_PRIME);
        }
    }
    println!(
        "layout_chunk chunks={} bytes={} hash={layout_chunk_hash:016x}",
        layout_chunk.chunks().len(),
        layout_chunk.byte_len()
    );

    // SVG emission: per-render gradient ids and parallel prim chunks must not
    // change the rendered bytes.
    let mut svg = Vec::new();
    graphviz::render::svg::render_svg(&svg_graph, &mut svg, false).expect("svg parity render");
    let svg_text = String::from_utf8_lossy(&svg);
    assert!(
        svg_text.contains("<linearGradient"),
        "svg parity graph must emit gradients"
    );
    let mut svg_hash = FNV_OFFSET;
    for byte in &svg {
        svg_hash = (svg_hash ^ u64::from(*byte)).wrapping_mul(FNV_PRIME);
    }
    println!("svg bytes={} hash={svg_hash:016x}", svg.len());

    let mut html_source = String::from("digraph par_html {\n");
    for i in 0..40 {
        html_source.push_str(&format!(
            "  n{i} [style=filled, fillcolor=\"red:blue\", label=<<TABLE HREF=\"u{i}\"><TR><TD>n{i}</TD><TD>v{i}</TD></TR></TABLE>>];\n"
        ));
        if i > 0 {
            html_source.push_str(&format!("  n{} -> n{i};\n", i - 1));
        }
    }
    html_source.push_str("}\n");
    let mut html_graph = parse_dot(&html_source).expect("parse html parity graph");
    gvc::layout(&mut html_graph, Engine::Dot).expect("layout html parity graph");
    let mut html_svg = Vec::new();
    graphviz::render::svg::render_svg(&html_graph, &mut html_svg, false)
        .expect("html svg parity render");
    assert!(
        String::from_utf8_lossy(&html_svg).contains("<a xlink:href"),
        "html parity graph must emit anchors"
    );
    let mut html_hash = FNV_OFFSET;
    for byte in &html_svg {
        html_hash = (html_hash ^ u64::from(*byte)).wrapping_mul(FNV_PRIME);
    }
    println!("rich_html bytes={} hash={html_hash:016x}", html_svg.len());

    let mut nop_source = String::from(
        "digraph par_nop {\n  overlap=false;\n  node [shape=box];\n  edge [label=\"e\", headlabel=\"H\", taillabel=\"T\", labelangle=25, labeldistance=2];\n",
    );
    for row in 0..4 {
        for col in 0..4 {
            let n = row * 4 + col;
            nop_source.push_str(&format!(
                "  n{n} [pos=\"{},{}\", xlabel=\"x{n}\"];\n",
                col * 100,
                row * 100
            ));
        }
    }
    for row in 0..4 {
        for col in 0..4 {
            let n = row * 4 + col;
            if col + 1 < 4 {
                nop_source.push_str(&format!("  n{n} -> n{};\n", n + 1));
            }
            if row + 1 < 4 {
                nop_source.push_str(&format!("  n{n} -> n{};\n", n + 4));
            }
            if row + 1 < 4 && col + 1 < 4 {
                nop_source.push_str(&format!("  n{n} -> n{};\n", (row + 1) * 4 + col + 1));
            }
        }
    }
    nop_source.push_str("}\n");
    let mut nop_graph = parse_dot(&nop_source).expect("parse nop parity graph");
    gvc::layout(&mut nop_graph, Engine::Nop1).expect("layout nop parity graph");
    let mut nop_svg = Vec::new();
    graphviz::render::svg::render_svg(&nop_graph, &mut nop_svg, false)
        .expect("nop svg parity render");
    let mut nop_hash = FNV_OFFSET;
    for byte in &nop_svg {
        nop_hash = (nop_hash ^ u64::from(*byte)).wrapping_mul(FNV_PRIME);
    }
    println!("rich_nop bytes={} hash={nop_hash:016x}", nop_svg.len());

    // IR verification: isolated per-call scratch and parallel op checks must
    // produce the same diagnostics and ordering at every thread count.
    let mut ops = Vec::with_capacity(257);
    for i in 0..256u32 {
        ops.push(
            Operation::new("draw.text")
                .with_attr("id", Attr::str(format!("t{i}")))
                .with_attr(
                    "text_layout",
                    Attr::dict([(
                        "lines",
                        Attr::Array(vec![Attr::dict([(
                            "runs",
                            Attr::Array(vec![Attr::dict([(
                                "text",
                                Attr::str(format!("line {i}")),
                            )])]),
                        )])]),
                    )]),
                )
                .with_result(i, Type::new("draw.text")),
        );
    }
    let valid_module = Module::new(ops.clone());
    let valid_result = verify_at_boundary(&valid_module);
    assert!(valid_result.is_ok(), "parity module verifies");
    let mut invalid_ops = ops;
    invalid_ops.push(
        Operation::new("draw.text")
            .with_attr("id", Attr::str("t0"))
            .with_attr("text_layout", Attr::dict([("lines", Attr::Array(vec![]))]))
            .with_operand(9999, Type::new("draw.text"))
            .with_result(0, Type::new("draw.text")),
    );
    let invalid_module = Module::new(invalid_ops);
    let invalid_errors = verify_at_boundary(&invalid_module).expect_err("invalid module fails");
    let mut verify_hash = FNV_OFFSET;
    for error in &invalid_errors {
        for byte in error.op.as_bytes().iter().chain(error.message.as_bytes()) {
            verify_hash = (verify_hash ^ u64::from(*byte)).wrapping_mul(FNV_PRIME);
        }
    }
    println!(
        "verify valid_ops={} errors={} hash={verify_hash:016x}",
        256,
        invalid_errors.len()
    );

    // Diagram chunk encoding: row construction stays serial, while finalizing
    // the fixed 11 chunks from immutable builders is thread-count invariant.
    let diagram = graphviz::diagram_storage::graph_to_diagram_chunk(&svg_graph)
        .expect("diagram chunk encode");
    let mut diagram_hash = FNV_OFFSET;
    for chunk in diagram.chunks() {
        for byte in chunk.as_bytes() {
            diagram_hash = (diagram_hash ^ u64::from(*byte)).wrapping_mul(FNV_PRIME);
        }
    }
    println!(
        "diagram_chunk chunks={} bytes={} hash={diagram_hash:016x}",
        diagram.chunks().len(),
        diagram.byte_len()
    );

    // Layout delta chunk encoding: deterministic string intern pre-pass,
    // independent element/point/string chunks encoded in parallel.
    let before = LayoutResult {
        nodes: vec![
            PlacedNode {
                id: "a".into(),
                x: 1.0,
                y: 2.0,
                width: 3.0,
                height: 4.0,
                ..PlacedNode::default()
            },
            PlacedNode {
                id: "b".into(),
                x: 5.0,
                y: 6.0,
                width: 7.0,
                height: 8.0,
                ..PlacedNode::default()
            },
        ],
        edges: vec![PlacedEdge {
            id: "e".into(),
            points: vec![Point::new(0.0, 0.0), Point::new(1.5, 2.5)],
            label_pos: Some(Point::new(0.5, 0.5)),
            routing_kind: Some(SplineKind::Spline),
            ..PlacedEdge::default()
        }],
        clusters: vec![PlacedCluster {
            id: "c".into(),
            x: 0.0,
            y: 0.0,
            width: 10.0,
            height: 10.0,
            label_pos: Some(Point::new(1.0, 1.0)),
            ..PlacedCluster::default()
        }],
        graph_size: Point::new(10.0, 10.0),
    };
    let after = LayoutResult {
        nodes: vec![
            PlacedNode {
                id: "a".into(),
                x: 1.0,
                y: 2.0,
                width: 3.0,
                height: 4.0,
                ..PlacedNode::default()
            },
            PlacedNode {
                id: "b".into(),
                x: 15.0,
                y: 16.0,
                width: 17.0,
                height: 18.0,
                ..PlacedNode::default()
            },
        ],
        edges: vec![PlacedEdge {
            id: "e".into(),
            points: vec![
                Point::new(0.0, 0.0),
                Point::new(2.0, 3.0),
                Point::new(4.0, 5.0),
            ],
            label_pos: None,
            routing_kind: Some(SplineKind::Spline),
            ..PlacedEdge::default()
        }],
        clusters: Vec::new(),
        graph_size: Point::new(20.0, 20.0),
    };
    let delta = drawing_ir::LayoutDelta::compute(&before, &after);
    let delta_chunk = LayoutDeltaChunk::encode(&delta).expect("layout delta chunk");
    let mut delta_hash = FNV_OFFSET;
    for chunk in delta_chunk.chunks() {
        for byte in chunk.as_bytes() {
            delta_hash = (delta_hash ^ u64::from(*byte)).wrapping_mul(FNV_PRIME);
        }
    }
    println!(
        "layout_delta chunks={} bytes={} hash={delta_hash:016x}",
        delta_chunk.chunks().len(),
        delta_chunk.byte_len()
    );

    #[cfg(feature = "layout-tala")]
    {
        let mut tala_source = String::from("digraph par_tala {\n");
        for c in 0..8 {
            for i in 0..4 {
                let n = c * 4 + i;
                tala_source.push_str(&format!("  n{n} [label=\"c{c}-{i}\"];\n"));
            }
            for i in 0..3 {
                let n = c * 4 + i;
                tala_source.push_str(&format!("  n{n} -> n{};\n", n + 1));
            }
        }
        tala_source.push_str("}\n");
        let mut tala_graph = parse_dot(&tala_source).expect("parse tala parity graph");
        gvc::layout(&mut tala_graph, Engine::Tala).expect("layout tala parity graph");
        let mut tala_plain = Vec::new();
        render_plain(&tala_graph, &mut tala_plain, false, false).expect("tala plain");
        let mut tala_hash = FNV_OFFSET;
        for byte in &tala_plain {
            tala_hash = (tala_hash ^ u64::from(*byte)).wrapping_mul(FNV_PRIME);
        }
        println!(
            "tala_components bytes={} hash={tala_hash:016x}",
            tala_plain.len()
        );
    }
}
