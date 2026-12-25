use drawing_ir::layout_problem::{
    LayoutPort, LayoutResult, PlacedCluster, PlacedEdge, PlacedNode, Point, SplineKind,
};
use drawing_ir::layout_state::{
    LayoutStateData, StateAnchor, StateBezier, StateBox, StateChannel, StateCluster, StateNodeGeom,
    StatePoint, StatePolygon, StateSpline,
};
use drawing_ir::{Attr, LayoutStateChunk, Module, Operation, Type, verify_at_boundary};
use graphviz::cgraph::parser::parse_dot;
use graphviz::gvc::{self, Engine};
use graphviz::rich::{self, ImageTarget};
use std::hint::black_box;
use std::time::Instant;

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

fn fnv_bytes(mut hash: u64, bytes: &[u8]) -> u64 {
    for byte in bytes {
        hash = (hash ^ u64::from(*byte)).wrapping_mul(FNV_PRIME);
    }
    hash
}

fn hash_chunks(chunks: &[drawing_ir::Chunk]) -> u64 {
    let mut hash = FNV_OFFSET;
    for chunk in chunks {
        hash = fnv_bytes(hash, chunk.as_bytes());
    }
    hash
}

fn hash_f64(hash: u64, value: f64) -> u64 {
    fnv_bytes(hash, &value.to_bits().to_le_bytes())
}

fn loadavg() -> (f64, f64, f64) {
    let Ok(text) = std::fs::read_to_string("/proc/loadavg") else {
        return (0.0, 0.0, 0.0);
    };
    let mut fields = text.split_whitespace();
    let parse = |field: Option<&str>| field.and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
    (
        parse(fields.next()),
        parse(fields.next()),
        parse(fields.next()),
    )
}

fn case_verify() {
    const OPS: u32 = 80_000;
    let mut ops = Vec::with_capacity(OPS as usize + 8);
    for i in 0..OPS {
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
    for i in 0..8u32 {
        ops.push(
            Operation::new("draw.text")
                .with_attr("id", Attr::str(format!("t{i}")))
                .with_attr("text_layout", Attr::dict([("lines", Attr::Array(vec![]))]))
                .with_operand(99_999 + i, Type::new("draw.text"))
                .with_result(i, Type::new("draw.text")),
        );
    }
    let module = Module::new(ops);
    let mut best = f64::INFINITY;
    let mut hash = FNV_OFFSET;
    for _ in 0..2 {
        let started = Instant::now();
        let result = black_box(verify_at_boundary(&module));
        let elapsed = started.elapsed().as_secs_f64() * 1000.0;
        best = best.min(elapsed);
        let errors = result.expect_err("benchmark module must fail verification");
        hash = FNV_OFFSET;
        hash = fnv_bytes(hash, &(errors.len() as u64).to_le_bytes());
        for error in &errors {
            hash = fnv_bytes(hash, error.op.as_bytes());
            hash = fnv_bytes(hash, error.message.as_bytes());
        }
    }
    println!("case=verify ms={best:.3} hash={hash:016x} ops={OPS}");
}

fn state_spline(index: usize) -> StateSpline {
    let points = |base: f64| {
        (0..4)
            .map(|p| StatePoint::new(base + p as f64 * 1.5, base * 0.5 + p as f64))
            .collect()
    };
    StateSpline {
        bezier: (0..4)
            .map(|b| StateBezier {
                points: points(index as f64 + b as f64 * 3.0),
                sflag: b as u32,
                eflag: b as u32,
                sp: StatePoint::new(index as f64, b as f64),
                ep: StatePoint::new(index as f64 + 9.0, b as f64 + 1.0),
            })
            .collect(),
        bb: StateBox::new(index as f64, 0.0, index as f64 + 20.0, 10.0),
    }
}

fn build_layout_state(n: usize) -> LayoutStateData {
    let mut state = LayoutStateData::default();
    state.ndim = 2;
    state.nop_level = 2;
    state.charset = 0;
    state.bb = StateBox::new(0.0, 0.0, n as f64 * 10.0, n as f64 * 5.0);
    state.pos_attr = (0..n)
        .map(|i| Some([i as f64 * 10.0, i as f64 * 5.0]))
        .collect();
    state.pos = (0..n)
        .map(|i| Some(StatePoint::new(i as f64 * 10.0, i as f64 * 5.0)))
        .collect();
    state.splines = (0..n)
        .map(|i| (i % 2 == 0).then(|| state_spline(i)))
        .collect();
    state.user_splines = (0..n)
        .map(|i| (i % 3 == 0).then(|| state_spline(i + n)))
        .collect();
    state.edge_label_pos = (0..n)
        .map(|i| Some(StatePoint::new(i as f64, i as f64 * 2.0)))
        .collect();
    state.edge_label_set = (0..n).map(|i| i % 2 == 0).collect();
    state.head_label_set = (0..n).map(|i| i % 3 == 0).collect();
    state.tail_label_set = (0..n).map(|i| i % 5 == 0).collect();
    state.head_label_pos = (0..n)
        .map(|i| Some(StatePoint::new(i as f64, 1.0)))
        .collect();
    state.tail_label_pos = (0..n)
        .map(|i| Some(StatePoint::new(i as f64, 2.0)))
        .collect();
    state.node_xlabel_pos = (0..n)
        .map(|i| Some(StatePoint::new(i as f64, 3.0)))
        .collect();
    state.edge_xlabel_pos = (0..n)
        .map(|i| Some(StatePoint::new(i as f64, 4.0)))
        .collect();
    state.clusters = (0..n / 4)
        .map(|i| StateCluster {
            bb: StateBox::new(i as f64, 0.0, i as f64 + 10.0, 10.0),
            label_pos: Some(StatePoint::new(i as f64, 1.0)),
            label_dimen: Some(StatePoint::new(12.0, 4.0)),
        })
        .collect();
    state.node_geom = (0..n)
        .map(|i| {
            Some(StateNodeGeom {
                bb: StateBox::new(i as f64, 0.0, i as f64 + 8.0, 8.0),
                ht: 8.0,
                lw: 4.0,
                rw: 4.0,
            })
        })
        .collect();
    state.record_rects = (0..n)
        .map(|i| {
            (i % 4 == 0).then(|| {
                (0..4)
                    .map(|b| StateBox::new(b as f64, i as f64, b as f64 + 3.0, i as f64 + 3.0))
                    .collect()
            })
        })
        .collect();
    state.polygon = (0..n)
        .map(|i| {
            (i % 4 == 1).then(|| StatePolygon {
                vertices: (0..16)
                    .map(|v| StatePoint::new(v as f64, i as f64))
                    .collect(),
                sides: 16,
                width: 16.0,
                height: 16.0,
            })
        })
        .collect();
    state.cluster_paths = (0..n / 8).map(|i| vec![i % 4, i % 8, i]).collect();
    state.clust_node = (0..n).map(|i| i % 8 == 0).collect();
    state.clust_compound = (0..n).map(|i| i % 16 == 0).collect();
    state.node_channel = (0..n)
        .map(|i| {
            Some(StateChannel {
                opacity: Some((i % 5) as f64 / 5.0),
                visible: Some(i % 7 != 0),
            })
        })
        .collect();
    state.edge_channel = (0..n)
        .map(|i| {
            Some(StateChannel {
                opacity: Some((i % 3) as f64 / 3.0),
                visible: Some(true),
            })
        })
        .collect();
    state.node_label_channel = (0..n)
        .map(|i| {
            Some(StateChannel {
                opacity: None,
                visible: Some(i % 2 == 0),
            })
        })
        .collect();
    state.edge_label_channel = (0..n)
        .map(|_| {
            Some(StateChannel {
                opacity: Some(0.5),
                visible: None,
            })
        })
        .collect();
    state.cluster_label_channels = (0..n / 4)
        .map(|i| {
            Some(StateChannel {
                opacity: Some(i as f64 / 100.0),
                visible: Some(true),
            })
        })
        .collect();
    state.node_label_anchor = (0..n)
        .map(|i| {
            Some(StateAnchor {
                percent: Some((i % 10) as f64 / 10.0),
                fixed: Some(StatePoint::new(i as f64, 1.0)),
            })
        })
        .collect();
    state.node_xlabel_anchor = (0..n)
        .map(|_| {
            Some(StateAnchor {
                percent: Some(0.5),
                fixed: None,
            })
        })
        .collect();
    state.edge_label_anchor = (0..n)
        .map(|i| {
            Some(StateAnchor {
                percent: Some((i % 7) as f64 / 7.0),
                fixed: Some(StatePoint::new(i as f64, 2.0)),
            })
        })
        .collect();
    state.edge_xlabel_anchor = (0..n)
        .map(|i| {
            Some(StateAnchor {
                percent: None,
                fixed: Some(StatePoint::new(i as f64, 3.0)),
            })
        })
        .collect();
    state.head_label_anchor = (0..n)
        .map(|_| {
            Some(StateAnchor {
                percent: Some(0.25),
                fixed: None,
            })
        })
        .collect();
    state.tail_label_anchor = (0..n)
        .map(|_| {
            Some(StateAnchor {
                percent: Some(0.75),
                fixed: None,
            })
        })
        .collect();
    state.cluster_label_anchors = (0..n / 4)
        .map(|i| {
            Some(StateAnchor {
                percent: Some(0.5),
                fixed: Some(StatePoint::new(i as f64, 1.0)),
            })
        })
        .collect();
    state
}

fn case_layout_state() {
    const NODES: usize = 24_000;
    let state = build_layout_state(NODES);
    let mut best = f64::INFINITY;
    let mut hash = FNV_OFFSET;
    for _ in 0..2 {
        let started = Instant::now();
        let chunk = black_box(LayoutStateChunk::encode(&state).expect("layout state encode"));
        let elapsed = started.elapsed().as_secs_f64() * 1000.0;
        best = best.min(elapsed);
        hash = hash_chunks(chunk.chunks());
    }
    println!("case=layout_state ms={best:.3} hash={hash:016x} nodes={NODES}");
}

fn layout_result(nodes: usize, edges: usize) -> LayoutResult {
    LayoutResult {
        nodes: (0..nodes)
            .map(|i| PlacedNode {
                id: format!("node_{i:06}"),
                x: i as f64 * 7.0,
                y: (i % 97) as f64 * 3.0,
                width: 40.0,
                height: 20.0,
                xlabel_pos: (i % 5 == 0).then_some(Point::new(i as f64, 2.0)),
                ports: (0..2)
                    .map(|p| LayoutPort {
                        name: format!("port_{p}_{}", i % 13),
                        compass: Some(if p == 0 { "n" } else { "s" }.to_string()),
                    })
                    .collect(),
            })
            .collect(),
        edges: (0..edges)
            .map(|i| PlacedEdge {
                id: format!("edge_{i:06}"),
                points: (0..16)
                    .map(|p| Point::new(i as f64 + p as f64 * 0.5, (i % 31) as f64 + p as f64))
                    .collect(),
                label_pos: (i % 3 == 0).then_some(Point::new(i as f64, 4.0)),
                head_label_pos: (i % 4 == 0).then_some(Point::new(i as f64, 5.0)),
                tail_label_pos: (i % 5 == 0).then_some(Point::new(i as f64, 6.0)),
                xlabel_pos: (i % 6 == 0).then_some(Point::new(i as f64, 7.0)),
                routing_kind: Some(SplineKind::Spline),
                source_port: Some(format!("port_0_{}", i % 13)),
                target_port: Some(format!("port_1_{}", i % 13)),
            })
            .collect(),
        clusters: (0..nodes / 8)
            .map(|i| PlacedCluster {
                id: format!("cluster_{i:05}"),
                path: Some(format!("path_{}_{}", i % 7, i)),
                x: i as f64 * 10.0,
                y: i as f64 * 2.0,
                width: 100.0,
                height: 50.0,
                label_pos: Some(Point::new(i as f64, 9.0)),
                label_size: Some(drawing_ir::LayoutSize {
                    width: 20.0,
                    height: 8.0,
                }),
            })
            .collect(),
        graph_size: Point::new(nodes as f64 * 7.0, 1000.0),
    }
}

fn case_layout_chunk() {
    const NODES: usize = 20_000;
    const EDGES: usize = 20_000;
    let result = layout_result(NODES, EDGES);
    let mut best = f64::INFINITY;
    let mut hash = FNV_OFFSET;
    for _ in 0..2 {
        let started = Instant::now();
        let chunk = black_box(drawing_ir::LayoutChunk::encode(&result).expect("layout chunk"));
        let elapsed = started.elapsed().as_secs_f64() * 1000.0;
        best = best.min(elapsed);
        hash = hash_chunks(chunk.chunks());
    }
    println!("case=layout_chunk ms={best:.3} hash={hash:016x} nodes={NODES} edges={EDGES}");
}

fn case_layout_delta() {
    let before = layout_result(3000, 3000);
    let mut after = before.clone();
    for node in &mut after.nodes {
        node.x += 1.5;
        node.y -= 0.5;
    }
    for edge in &mut after.edges {
        if let Some(point) = edge.points.get_mut(3) {
            point.x += 2.0;
        }
    }
    after.nodes.truncate(2990);
    after.nodes.push(PlacedNode {
        id: "node_added".to_string(),
        x: 10.0,
        y: 20.0,
        width: 30.0,
        height: 15.0,
        ..PlacedNode::default()
    });
    let delta = drawing_ir::LayoutDelta::compute(&before, &after);
    let mut best = f64::INFINITY;
    let mut hash = FNV_OFFSET;
    for _ in 0..2 {
        let started = Instant::now();
        let chunk =
            black_box(drawing_ir::LayoutDeltaChunk::encode(&delta).expect("layout delta chunk"));
        let elapsed = started.elapsed().as_secs_f64() * 1000.0;
        best = best.min(elapsed);
        hash = hash_chunks(chunk.chunks());
    }
    println!("case=layout_delta ms={best:.3} hash={hash:016x}");
}

fn svg_source(nodes: usize) -> String {
    let mut source =
        String::from("digraph par_bench {\n  node [style=filled, fillcolor=\"red:blue\"];\n");
    for i in 0..nodes {
        source.push_str(&format!("  n{i} [label=\"node {i} %{}\"];\n", i % 17));
        if i > 0 {
            source.push_str(&format!("  n{} -> n{i};\n", i - 1));
        }
    }
    source.push_str("}\n");
    source
}

fn case_svg(nodes: usize) {
    let source = svg_source(nodes);
    let mut graph = parse_dot(&source).expect("parse svg benchmark graph");
    gvc::layout(&mut graph, Engine::Dot).expect("layout svg benchmark graph");
    let rich = rich::from_graph_post_dot(&graph, ImageTarget::Svg);
    let expected = {
        let mut bytes = Vec::new();
        rich.to_svg_compat(&mut bytes, false).expect("svg compat");
        bytes
    };
    const REPEATS: usize = 4;
    let mut best = f64::INFINITY;
    let mut hash = FNV_OFFSET;
    for _ in 0..2 {
        let mut bytes = Vec::with_capacity(expected.len());
        let started = Instant::now();
        for _ in 0..REPEATS {
            bytes.clear();
            rich.to_svg_compat(&mut bytes, false).expect("svg compat");
        }
        let elapsed = started.elapsed().as_secs_f64() * 1000.0 / REPEATS as f64;
        best = best.min(elapsed);
        assert_eq!(bytes.len(), expected.len());
        hash = FNV_OFFSET;
        hash = fnv_bytes(hash, &bytes);
        black_box(bytes);
    }
    println!(
        "case=svg_emit ms={best:.3} hash={hash:016x} nodes={nodes} bytes={}",
        expected.len()
    );
}

fn case_rich_build(nodes: usize) {
    let source = svg_source(nodes);
    let mut graph = parse_dot(&source).expect("parse rich benchmark graph");
    gvc::layout(&mut graph, Engine::Dot).expect("layout rich benchmark graph");
    const REPEATS: usize = 3;
    let mut best = f64::INFINITY;
    let mut hash = FNV_OFFSET;
    for _ in 0..2 {
        let started = Instant::now();
        let mut rich = None;
        for _ in 0..REPEATS {
            rich = Some(black_box(rich::from_graph_post_dot(
                &graph,
                ImageTarget::Svg,
            )));
        }
        let elapsed = started.elapsed().as_secs_f64() * 1000.0 / REPEATS as f64;
        best = best.min(elapsed);
        let mut bytes = Vec::new();
        rich.expect("rich result")
            .to_svg_compat(&mut bytes, false)
            .expect("rich svg");
        hash = FNV_OFFSET;
        hash = fnv_bytes(hash, &bytes);
    }
    println!("case=rich_build ms={best:.3} hash={hash:016x} nodes={nodes}");
}

fn nop_geometry_source(side: usize) -> String {
    let mut source = String::from(
        "digraph par_nop_bench {\n  overlap=false;\n  node [shape=box];\n  edge [label=\"e\", headlabel=\"H\", taillabel=\"T\", labelangle=25, labeldistance=2];\n",
    );
    for row in 0..side {
        for col in 0..side {
            let n = row * side + col;
            source.push_str(&format!(
                "  n{n} [pos=\"{},{}\", xlabel=\"x{n}\"];\n",
                col * 100,
                row * 100
            ));
        }
    }
    for row in 0..side {
        for col in 0..side {
            let n = row * side + col;
            if col + 1 < side {
                source.push_str(&format!("  n{n} -> n{};\n", n + 1));
            }
            if row + 1 < side {
                source.push_str(&format!("  n{n} -> n{};\n", n + side));
            }
            if row + 1 < side && col + 1 < side {
                source.push_str(&format!("  n{n} -> n{};\n", (row + 1) * side + col + 1));
            }
        }
    }
    source.push_str("}\n");
    source
}

fn case_rich_nop(side: usize) {
    let source = nop_geometry_source(side);
    let mut graph = parse_dot(&source).expect("parse rich nop benchmark graph");
    gvc::layout(&mut graph, Engine::Nop1).expect("layout rich nop benchmark graph");
    const REPEATS: usize = 2;
    let mut best = f64::INFINITY;
    let mut hash = FNV_OFFSET;
    for _ in 0..2 {
        let started = Instant::now();
        let mut rich = None;
        for _ in 0..REPEATS {
            rich = Some(black_box(rich::from_graph_post_nop(
                &graph,
                ImageTarget::Svg,
                true,
            )));
        }
        let elapsed = started.elapsed().as_secs_f64() * 1000.0 / REPEATS as f64;
        best = best.min(elapsed);
        let mut bytes = Vec::new();
        rich.expect("rich nop result")
            .to_svg_compat(&mut bytes, false)
            .expect("rich nop svg");
        hash = FNV_OFFSET;
        hash = fnv_bytes(hash, &bytes);
    }
    println!(
        "case=rich_nop ms={best:.3} hash={hash:016x} nodes={}",
        side * side
    );
}

#[cfg(feature = "layout-tala")]
fn tala_source(components: usize, per_component: usize) -> String {
    let mut source = String::from("digraph par_tala_bench {\n");
    for c in 0..components {
        for i in 0..per_component {
            let n = c * per_component + i;
            source.push_str(&format!("  n{n} [label=\"c{c}-{i}\"];\n"));
            if i > 0 {
                source.push_str(&format!("  n{} -> n{n};\n", n - 1));
            }
            if i >= 3 && i % 3 == 0 {
                source.push_str(&format!("  n{} -> n{n};\n", n - 3));
            }
        }
    }
    source.push_str("}\n");
    source
}

#[cfg(feature = "layout-tala")]
fn case_tala() {
    use graphviz::render::plain::render_plain;
    const COMPONENTS: usize = 64;
    const PER_COMPONENT: usize = 4;
    let source = tala_source(COMPONENTS, PER_COMPONENT);
    let base = parse_dot(&source).expect("parse tala benchmark graph");
    let mut best = f64::INFINITY;
    let mut hash = FNV_OFFSET;
    let mut last = None;
    for _ in 0..2 {
        let mut graph = base.clone();
        let started = Instant::now();
        gvc::layout(&mut graph, Engine::Tala).expect("layout tala benchmark graph");
        let elapsed = started.elapsed().as_secs_f64() * 1000.0;
        best = best.min(elapsed);
        let mut plain = Vec::new();
        render_plain(&graph, &mut plain, false, false).expect("plain tala benchmark");
        hash = FNV_OFFSET;
        hash = fnv_bytes(hash, &plain);
        last = Some(graph);
    }
    let mut coordinate_hash = FNV_OFFSET;
    if let Some(graph) = last {
        for id in 0..graph.iter_nodes().count() {
            let (x, y) = graph
                .layout
                .pos
                .get(id)
                .copied()
                .flatten()
                .unwrap_or((0.0, 0.0));
            coordinate_hash = hash_f64(coordinate_hash, x);
            coordinate_hash = hash_f64(coordinate_hash, y);
        }
    }
    println!(
        "case=tala ms={best:.3} hash={hash:016x} coords={coordinate_hash:016x} nodes={}",
        COMPONENTS * PER_COMPONENT
    );
}

#[cfg(feature = "layout-tala")]
fn case_tala_seeds() {
    use graphviz::render::plain::render_plain;
    const NODES: usize = 16;
    let mut source =
        String::from("digraph par_tala_seeds_bench {\n  \"tala-seeds\"=\"1,2,3,4\";\n");
    for i in 0..NODES {
        source.push_str(&format!("  n{i} [label=\"s{i}\"];\n"));
        if i > 0 {
            source.push_str(&format!("  n{} -> n{i};\n", i - 1));
        }
        if i >= 4 && i % 4 == 0 {
            source.push_str(&format!("  n{} -> n{i};\n", i - 3));
        }
    }
    source.push_str("}\n");
    let base = parse_dot(&source).expect("parse tala seeds benchmark graph");
    let mut best = f64::INFINITY;
    let mut hash = FNV_OFFSET;
    for _ in 0..2 {
        let mut graph = base.clone();
        let started = Instant::now();
        gvc::layout(&mut graph, Engine::Tala).expect("layout tala seeds benchmark graph");
        let elapsed = started.elapsed().as_secs_f64() * 1000.0;
        best = best.min(elapsed);
        let mut plain = Vec::new();
        render_plain(&graph, &mut plain, false, false).expect("plain tala seeds benchmark");
        hash = FNV_OFFSET;
        hash = fnv_bytes(hash, &plain);
    }
    println!("case=tala_seeds ms={best:.3} hash={hash:016x} nodes={NODES}");
}

fn main() {
    let (load1, load5, load15) = loadavg();
    let cores = std::thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(1);
    let threads = std::env::var("DATAPAR_THREADS").unwrap_or_else(|_| "default".to_string());
    println!(
        "host cores={cores} load1={load1:.2} load5={load5:.2} load15={load15:.2} threads={threads}"
    );
    case_verify();
    case_layout_state();
    case_layout_chunk();
    case_layout_delta();
    case_svg(1200);
    case_rich_build(1200);
    case_rich_nop(16);
    #[cfg(feature = "layout-tala")]
    case_tala();
    #[cfg(feature = "layout-tala")]
    case_tala_seeds();
    let (load1, load5, load15) = loadavg();
    println!("host_end load1={load1:.2} load5={load5:.2} load15={load15:.2}");
}
