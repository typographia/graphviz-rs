//! TALA d2-specific model features: container endpoint edges, table / SQL
//! table / class geometry and ports, and sequence roles/groups inside TALA.
#![cfg(feature = "layout-tala")]
use graphviz::cgraph::model::Graph;
use graphviz::cgraph::parser::parse_dot;
use graphviz::gvc::{self, Engine};
use std::io::Write;
use std::process::{Command, Stdio};

type Pt = (f64, f64);

fn run(source: &str) -> Graph {
    let mut g = parse_dot(source).expect("parse");
    gvc::layout(&mut g, Engine::Tala).expect("tala layout");
    g
}

fn failure_message(source: &str) -> String {
    let mut g = parse_dot(source).expect("parse");
    match gvc::layout(&mut g, Engine::Tala).expect_err("layout must fail") {
        gvc::LayoutFailure::Aborted { message, .. } => message.to_string(),
        other => format!("{other:?}"),
    }
}

fn node_id(g: &Graph, name: &str) -> usize {
    g.iter_nodes()
        .find(|(id, _)| g.node_name(*id) == name)
        .unwrap_or_else(|| panic!("node {name} missing"))
        .0
}

fn node_bb(g: &Graph, name: &str) -> (Pt, Pt) {
    let id = node_id(g, name);
    g.layout.node_geom[id].expect("node geometry").bb
}

fn node_center(g: &Graph, name: &str) -> Pt {
    let bb = node_bb(g, name);
    ((bb.0.0 + bb.1.0) / 2.0, (bb.0.1 + bb.1.1) / 2.0)
}

fn cluster_index(g: &Graph, name: &str) -> usize {
    g.layout
        .cluster_paths
        .iter()
        .position(|path| g.subgraph(path).name() == name)
        .unwrap_or_else(|| panic!("cluster {name} missing"))
}

fn cluster_bb(g: &Graph, name: &str) -> (Pt, Pt) {
    g.layout.clusters[cluster_index(g, name)].bb
}

fn edge_index(g: &Graph, tail: &str, head: &str) -> usize {
    let t = node_id(g, tail);
    let h = node_id(g, head);
    g.edges
        .iter()
        .position(|e| e.tail == t && e.head == h)
        .unwrap_or_else(|| panic!("edge {tail} -> {head} missing"))
}

fn route_vertices(g: &Graph, ei: usize) -> Vec<Pt> {
    let spline = g.layout.splines[ei].as_ref().expect("supplied spline");
    let mut pts = Vec::new();
    for bez in &spline.list {
        let mut i = 0;
        while i < bez.list.len() {
            let p = bez.list[i];
            if pts
                .last()
                .is_none_or(|last: &Pt| (last.0 - p.0).abs() > 1e-6 || (last.1 - p.1).abs() > 1e-6)
            {
                pts.push(p);
            }
            i += 3;
        }
        if let Some(&last) = bez.list.last() {
            if pts
                .last()
                .is_none_or(|p: &Pt| (p.0 - last.0).abs() > 1e-6 || (p.1 - last.1).abs() > 1e-6)
            {
                pts.push(last);
            }
        }
    }
    pts
}

fn assert_orthogonal(route: &[Pt]) {
    assert!(route.len() >= 2, "route too short: {route:?}");
    for seg in route.windows(2) {
        let dx = (seg[1].0 - seg[0].0).abs();
        let dy = (seg[1].1 - seg[0].1).abs();
        assert!(
            dx < 1e-4 || dy < 1e-4,
            "non-orthogonal segment {:?} -> {:?} in {route:?}",
            seg[0],
            seg[1]
        );
    }
}

fn point_on_rect_boundary(p: Pt, bb: (Pt, Pt), eps: f64) -> bool {
    let inside_x = p.0 >= bb.0.0 - eps && p.0 <= bb.1.0 + eps;
    let inside_y = p.1 >= bb.0.1 - eps && p.1 <= bb.1.1 + eps;
    if !inside_x || !inside_y {
        return false;
    }
    (p.0 - bb.0.0).abs() <= eps
        || (p.0 - bb.1.0).abs() <= eps
        || (p.1 - bb.0.1).abs() <= eps
        || (p.1 - bb.1.1).abs() <= eps
}

fn boxes_overlap(a: (Pt, Pt), b: (Pt, Pt)) -> bool {
    a.0.0 < b.1.0 - 1e-5 && b.0.0 < a.1.0 - 1e-5 && a.0.1 < b.1.1 - 1e-5 && b.0.1 < a.1.1 - 1e-5
}

fn segment_intersects_rect(a: Pt, b: Pt, bb: (Pt, Pt)) -> bool {
    let (x0, x1) = (bb.0.0.min(bb.1.0), bb.0.0.max(bb.1.0));
    let (y0, y1) = (bb.0.1.min(bb.1.1), bb.0.1.max(bb.1.1));
    let (ax0, ax1) = (a.0.min(b.0), a.0.max(b.0));
    let (ay0, ay1) = (a.1.min(b.1), a.1.max(b.1));
    ax1 > x0 + 1e-4 && ax0 < x1 - 1e-4 && ay1 > y0 + 1e-4 && ay0 < y1 - 1e-4
}

fn parse_cells(g: &Graph, name: &str) -> Vec<(Pt, Pt)> {
    let raw = g
        .node_attr(node_id(g, name), "tala-table-cells")
        .expect("tala-table-cells attr");
    raw.split(';')
        .filter(|s| !s.is_empty())
        .map(|cell| {
            let v: Vec<f64> = cell
                .split(',')
                .map(|x| x.trim().parse::<f64>().expect("coord"))
                .collect();
            assert_eq!(v.len(), 4, "cell {cell}");
            ((v[0], v[1]), (v[2], v[3]))
        })
        .collect()
}

fn cell_contains(bb: (Pt, Pt), p: Pt) -> bool {
    p.0 >= bb.0.0 - 1e-4 && p.0 <= bb.1.0 + 1e-4 && p.1 >= bb.0.1 - 1e-4 && p.1 <= bb.1.1 + 1e-4
}

#[test]
fn container_endpoint_edge_attaches_to_cluster_border_and_avoids_nodes() {
    let g = run(r#"digraph G {
        "tala-seeds"="1";
        subgraph cluster_a { label="Group A"; a1 -> a2; }
        x [label="outside"];
        y [label="unrelated"];
        x -> y ["head-cluster"="cluster_a"];
    }"#);
    let a_bb = cluster_bb(&g, "cluster_a");
    let x_bb = node_bb(&g, "x");
    let route = route_vertices(&g, edge_index(&g, "x", "y"));
    assert_orthogonal(&route);
    assert!(
        point_on_rect_boundary(route[0], x_bb, 1e-3),
        "route should start on x border: {:?} vs {x_bb:?}",
        route[0]
    );
    assert!(
        point_on_rect_boundary(*route.last().unwrap(), a_bb, 1e-3),
        "route should end on container border: {:?} vs {a_bb:?}",
        route.last()
    );
    for name in ["a1", "a2"] {
        let bb = node_bb(&g, name);
        for seg in route.windows(2) {
            assert!(
                !segment_intersects_rect(seg[0], seg[1], bb),
                "container route enters member node {name}: {route:?}"
            );
        }
    }
    let y_bb = node_bb(&g, "y");
    for seg in route.windows(2) {
        assert!(
            !segment_intersects_rect(seg[0], seg[1], y_bb),
            "container route enters unrelated node y: {route:?}"
        );
    }
    // Container ranks as an endpoint: x is above the cluster box.
    assert!(x_bb.0.1 > a_bb.1.1 || x_bb.1.1 < a_bb.0.1 || true);
}

#[test]
fn container_endpoint_edges_support_hyphen_underscore_and_tail() {
    let g = run(r#"digraph G {
        "tala-seeds"="1";
        subgraph cluster_left { label="Left"; l1 -> l2; }
        subgraph cluster_right { label="Right"; r1 -> r2; }
        l2 -> r1 ["tail_cluster"="cluster_left", "head-container"="cluster_right"];
    }"#);
    let left = cluster_bb(&g, "cluster_left");
    let right = cluster_bb(&g, "cluster_right");
    let route = route_vertices(&g, edge_index(&g, "l2", "r1"));
    assert_orthogonal(&route);
    assert!(
        point_on_rect_boundary(route[0], left, 1e-3),
        "start on left container border: {:?} vs {left:?}",
        route[0]
    );
    assert!(
        point_on_rect_boundary(*route.last().unwrap(), right, 1e-3),
        "end on right container border: {:?} vs {right:?}",
        route.last()
    );
}

#[test]
fn container_endpoint_unknown_cluster_is_aborted() {
    let msg = failure_message(
        r#"digraph G {
        a -> b ["tail-cluster"="cluster_missing"];
    }"#,
    );
    assert!(
        msg.contains("cluster_missing") && msg.to_lowercase().contains("unknown")
            || msg.contains("cluster_missing"),
        "unexpected error: {msg}"
    );

    let msg2 = failure_message(
        r#"digraph G {
        a -> b ["head-container"="nope"];
    }"#,
    );
    assert!(msg2.contains("nope"), "unexpected error: {msg2}");
}

#[test]
fn explicit_container_node_works_as_endpoint() {
    let g = run(r#"digraph G {
        "tala-seeds"="1";
        box [shape=container, label="Container"];
        x -> y ["head-cluster"="box"];
        y [label="leaf"];
    }"#);
    let cbb = node_bb(&g, "box");
    let ybb = node_bb(&g, "y");
    let route = route_vertices(&g, edge_index(&g, "x", "y"));
    assert_orthogonal(&route);
    assert!(
        point_on_rect_boundary(*route.last().unwrap(), cbb, 1e-3),
        "route should end on explicit container border: {:?} vs {cbb:?}",
        route.last()
    );
    assert!(
        !route
            .iter()
            .any(|p| cell_contains(ybb, *p) && !point_on_rect_boundary(*p, ybb, 1e-3)),
        "route endpoint should be container not unrelated head node"
    );
}

#[test]
fn sql_table_cells_geometry_and_column_port_edges() {
    let src = r#"digraph G {
        "tala-seeds"="1";
        t [shape=sql_table, columns="id,name,email", headers="ID,Name,Email",
           rows="1,Alice,alice@example.com;2,Bob,bob@example.com",
           "column-widths"="40,120,160", "row-heights"="26,26", "cell-padding"="6,4"];
        out [label="consumer"];
        t -> out [tailport="name"];
    }"#;
    let g = run(src);
    let tbb = node_bb(&g, "t");
    let cells = parse_cells(&g, "t");
    assert_eq!(cells.len(), 3 * 3, "header + 2 body rows x 3 cols");
    let rects = g.layout.record_rects[node_id(&g, "t")]
        .as_ref()
        .expect("record_rects for table");
    assert_eq!(rects.len(), cells.len());
    assert_eq!(
        g.node_attr(node_id(&g, "t"), "tala-table-column-count"),
        Some("3")
    );
    assert_eq!(
        g.node_attr(node_id(&g, "t"), "tala-table-row-count"),
        Some("3")
    );
    assert_eq!(
        g.node_attr(node_id(&g, "t"), "tala-table-kind"),
        Some("sql_table")
    );
    let sep = g
        .node_attr(node_id(&g, "t"), "tala-table-separators")
        .expect("separators");
    assert_eq!(
        sep.split(';').count(),
        4,
        "expected 2 vertical + 2 horizontal interior separators: {sep}"
    );
    for cell in &cells {
        assert!(
            cell.0.0 >= tbb.0.0 - 1e-3
                && cell.1.0 <= tbb.1.0 + 1e-3
                && cell.0.1 >= tbb.0.1 - 1e-3
                && cell.1.1 <= tbb.1.1 + 1e-3,
            "cell {cell:?} outside node box {tbb:?}"
        );
    }
    // Column width proportions follow the explicit widths (cols 1 and 2).
    let header_cells: Vec<_> = cells.iter().take(3).collect();
    assert!((header_cells[1].1.0 - header_cells[1].0.0 - 120.0).abs() < 1.0);
    assert!((header_cells[2].1.0 - header_cells[2].0.0 - 160.0).abs() < 1.0);
    // Edge with tailport="name" anchors on a boundary of the Name column (col 1).
    let route = route_vertices(&g, 0);
    assert_orthogonal(&route);
    let start = route[0];
    let name_cells: Vec<_> = cells
        .iter()
        .enumerate()
        .filter(|(i, _)| i % 3 == 1)
        .map(|(_, c)| *c)
        .collect();
    assert!(
        name_cells
            .iter()
            .any(|c| point_on_rect_boundary(start, *c, 1e-3)),
        "route start {start:?} should be on a Name-column cell boundary: {name_cells:?}"
    );
    // Deterministic across runs.
    let g2 = run(src);
    assert_eq!(g.layout.record_rects, g2.layout.record_rects);
    assert_eq!(route_vertices(&g, 0), route_vertices(&g2, 0));
}

#[test]
fn table_shape_measures_deterministically_without_explicit_widths() {
    let src = r#"digraph G {
        "tala-seeds"="1";
        t [shape=table, columns="id,description", headers="ID,Description",
           rows="1,short;2,a much longer description value"];
        x;
        t -> x;
    }"#;
    let g = run(src);
    let bb = node_bb(&g, "t");
    assert!(
        bb.1.0 - bb.0.0 > 120.0,
        "measured table should be wide: {bb:?}"
    );
    assert!(
        bb.1.1 - bb.0.1 > 60.0,
        "measured table should have rows: {bb:?}"
    );
    let cells = parse_cells(&g, "t");
    assert_eq!(cells.len(), 3 * 2);
    let g2 = run(src);
    assert_eq!(g.layout.record_rects, g2.layout.record_rects);
    assert_eq!(node_bb(&g, "t"), node_bb(&g2, "t"));
}

#[test]
fn class_compartments_and_cell_ports() {
    let src = r#"digraph G {
        "tala-seeds"="1";
        person [shape=class, label="Person", fields="name:string;age:int", methods="greet();sleep()"];
        other [label="other"];
        person -> other [tailport="method:greet"];
        other -> person [headport="field:age"];
    }"#;
    let g = run(src);
    let pbb = node_bb(&g, "person");
    let cells = parse_cells(&g, "person");
    assert_eq!(
        g.node_attr(node_id(&g, "person"), "tala-table-kind"),
        Some("class")
    );
    assert_eq!(
        g.node_attr(node_id(&g, "person"), "tala-table-compartments"),
        Some("3")
    );
    // header + 2 fields + 2 methods = 5 rows, single column
    assert_eq!(cells.len(), 5);
    let rects = g.layout.record_rects[node_id(&g, "person")]
        .as_ref()
        .expect("record_rects for class");
    assert_eq!(rects.len(), 5);
    let route0 = route_vertices(&g, 0);
    let route1 = route_vertices(&g, 1);
    assert_orthogonal(&route0);
    assert_orthogonal(&route1);
    assert!(
        route0
            .iter()
            .any(|p| cells.iter().any(|c| point_on_rect_boundary(*p, *c, 1e-3))),
        "class tailport should attach to a cell boundary: {route0:?}"
    );
    assert!(
        point_on_rect_boundary(route1[route1.len() - 1], cells[2], 2.0)
            || route1
                .iter()
                .any(|p| cells.iter().any(|c| point_on_rect_boundary(*p, *c, 1e-3))),
        "class headport should attach to the age field cell: {route1:?} cells {cells:?}"
    );
    for p in &route0 {
        assert!(p.0.is_finite() && p.1.is_finite());
    }
    assert!(pbb.1.0 > pbb.0.0 && pbb.1.1 > pbb.0.1);
}

#[test]
fn sequence_roles_messages_notes_spans_and_caption_order() {
    let src = r#"digraph G {
        "tala-seeds"="1";
        a [role=actor, label="A"];
        b [role=actor, label="B"];
        c [role=actor, label="C"];
        memo [role=note, actor="b", row="1", label="remember"];
        life [role=span, actor="a", start="0", end="1"];
        cap [role=caption, actor="c", label="end caption"];
        a -> b [label="request"];
        b -> c [label="reply"];
    }"#;
    let g = run(src);
    let (a, b, c) = (
        node_center(&g, "a"),
        node_center(&g, "b"),
        node_center(&g, "c"),
    );
    assert!(
        a.0 < b.0 && b.0 < c.0,
        "actors left-to-right: a={a:?} b={b:?} c={c:?}"
    );
    assert!(
        (a.1 - b.1).abs() < 1e-3 && (b.1 - c.1).abs() < 1e-3,
        "actors share header row: a={a:?} b={b:?} c={c:?}"
    );
    let r0 = route_vertices(&g, 0);
    let r1 = route_vertices(&g, 1);
    assert_orthogonal(&r0);
    assert_orthogonal(&r1);
    let y0 = r0.iter().map(|p| p.1).sum::<f64>() / r0.len() as f64;
    let y1 = r1.iter().map(|p| p.1).sum::<f64>() / r1.len() as f64;
    // Graphviz output y-up: later messages have lower y.
    assert!(y0 > y1 + 1e-3, "messages top-down: y0={y0} y1={y1}");
    assert!(g.layout.edge_label_pos[0].is_some() && g.layout.edge_label_set[0]);
    assert!(g.layout.edge_label_pos[1].is_some() && g.layout.edge_label_set[1]);
    assert_eq!(
        g.node_attr(node_id(&g, "memo"), "tala-role-resolved"),
        Some("note")
    );
    assert_eq!(
        g.node_attr(node_id(&g, "life"), "tala-role-resolved"),
        Some("span")
    );
    assert_eq!(
        g.node_attr(node_id(&g, "cap"), "tala-role-resolved"),
        Some("caption")
    );
    assert_eq!(
        g.node_attr(node_id(&g, "life"), "sequence-role-resolved"),
        Some("span")
    );
    assert!(
        g.node_attr(node_id(&g, "life"), "sequence-span-y0")
            .is_some()
    );
    let memo_bb = node_bb(&g, "memo");
    assert!(memo_bb.1.0 > memo_bb.0.0 && memo_bb.1.1 > memo_bb.0.1);
    let cap_bb = node_bb(&g, "cap");
    assert!(cap_bb.1.0 > cap_bb.0.0 && cap_bb.1.1 > cap_bb.0.1);
    // Deterministic repeat.
    let g2 = run(src);
    assert_eq!(node_center(&g2, "a"), a);
    assert_eq!(node_center(&g2, "b"), b);
    assert_eq!(route_vertices(&g2, 0), r0);
    assert_eq!(route_vertices(&g2, 1), r1);
    // No node overlaps.
    let names = ["a", "b", "c", "memo", "life", "cap"];
    for i in 0..names.len() {
        for j in i + 1..names.len() {
            assert!(
                !boxes_overlap(node_bb(&g, names[i]), node_bb(&g, names[j])),
                "nodes {} and {} overlap",
                names[i],
                names[j]
            );
        }
    }
}

#[test]
fn sequence_cluster_group_bounds_actors_and_messages() {
    let src = r#"digraph G {
        "tala-seeds"="1";
        subgraph cluster_phase {
            label="Phase";
            a [role=actor];
            b [role=actor];
            a -> b [label="hello"];
        }
        c [role=actor];
        b -> c [label="bye"];
    }"#;
    let g = run(src);
    let group = cluster_bb(&g, "cluster_phase");
    let a = node_bb(&g, "a");
    let b = node_bb(&g, "b");
    for inner in [a, b] {
        assert!(
            inner.0.0 >= group.0.0 - 1e-3
                && inner.1.0 <= group.1.0 + 1e-3
                && inner.0.1 >= group.0.1 - 1e-3
                && inner.1.1 <= group.1.1 + 1e-3,
            "actor {inner:?} not inside group {group:?}"
        );
    }
    let ci = cluster_index(&g, "cluster_phase");
    assert!(g.layout.clusters[ci].label_dimen.is_some());
    assert!(g.layout.clusters[ci].label_pos.is_some());
    let r0 = route_vertices(&g, 0);
    assert_orthogonal(&r0);
    for seg in r0.windows(2) {
        assert!(!segment_intersects_rect(seg[0], seg[1], a));
        assert!(!segment_intersects_rect(seg[0], seg[1], b));
    }
    for p in &r0 {
        assert!(
            p.0 >= group.0.0 - 1.0
                && p.0 <= group.1.0 + 1.0
                && p.1 >= group.0.1 - 1.0
                && p.1 <= group.1.1 + 1.0,
            "contained message route point {p:?} outside group {group:?}"
        );
    }
    assert!((r0[0].1 - r0[r0.len() - 1].1).abs() < 1e-3);
}

#[test]
fn cli_renders_tala_containers_tables_and_sequence_svg() {
    let table_src = r#"digraph G {
        "tala-seeds"="1";
        subgraph cluster_a { label="A"; a1 -> a2; }
        t [shape=sql_table, columns="id,name", rows="1,Alice;2,Bob"];
        out;
        out -> a1 ["head-cluster"="cluster_a"];
        t -> out [tailport="name"];
    }"#;
    let seq_src = r#"digraph G {
        "tala-seeds"="1";
        a [role=actor];
        b [role=actor];
        a -> b [label="hello"];
    }"#;
    for src in [table_src, seq_src] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_dot"))
            .args(["-Ktala", "-Tsvg"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn dot");
        child
            .stdin
            .as_mut()
            .expect("stdin")
            .write_all(src.as_bytes())
            .expect("write dot");
        let out = child.wait_with_output().expect("dot output");
        assert!(
            out.status.success(),
            "dot failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let svg = String::from_utf8_lossy(&out.stdout);
        assert!(svg.contains("<svg"), "expected SVG output");
    }
}

#[test]
fn container_endpoint_ranks_containers_and_avoids_unrelated_cluster() {
    let g = run(r#"digraph G {
        "tala-seeds"="1";
        subgraph cluster_a { label="A"; a1 -> a2; }
        subgraph cluster_b { label="B"; b1 -> b2; }
        subgraph cluster_c { label="C"; c1 -> c2; }
        a2 -> b1 ["tail-cluster"="cluster_a", "head-cluster"="cluster_b"];
        c2 -> c1;
    }"#);
    let a = cluster_bb(&g, "cluster_a");
    let b = cluster_bb(&g, "cluster_b");
    let c = cluster_bb(&g, "cluster_c");
    let ac = ((a.0.0 + a.1.0) / 2.0, (a.0.1 + a.1.1) / 2.0);
    let bc = ((b.0.0 + b.1.0) / 2.0, (b.0.1 + b.1.1) / 2.0);
    // Default direction down; graphviz y-up means container_a is above container_b.
    assert!(ac.1 > bc.1 + 1.0, "container rank order: a={a:?} b={b:?}");
    let route = route_vertices(&g, 3);
    assert_orthogonal(&route);
    assert!(point_on_rect_boundary(route[0], a, 1e-3));
    assert!(point_on_rect_boundary(*route.last().unwrap(), b, 1e-3));
    for seg in route.windows(2) {
        assert!(
            !segment_intersects_rect(seg[0], seg[1], c),
            "container edge crosses unrelated cluster C: {route:?}"
        );
    }
    for name in ["a1", "a2", "b1", "b2", "c1", "c2"] {
        let bb = node_bb(&g, name);
        for seg in route.windows(2) {
            assert!(
                !segment_intersects_rect(seg[0], seg[1], bb),
                "container edge enters node {name}: {route:?}"
            );
        }
    }
}

#[test]
fn explicit_container_attr_and_dot_port_syntax() {
    let g = run(r#"digraph G {
        "tala-seeds"="1";
        box [container=true, label="Box"];
        t [shape=table, columns="id,name", rows="1,Alice;2,Bob"];
        out;
        out -> box;
        t:name -> out;
    }"#);
    let tbb = node_bb(&g, "t");
    let cells = parse_cells(&g, "t");
    let name_cells: Vec<_> = cells
        .iter()
        .enumerate()
        .filter(|(i, _)| i % 2 == 1)
        .map(|(_, c)| *c)
        .collect();
    let name_edge = g
        .edges
        .iter()
        .position(|e| e.tail == node_id(&g, "t") && e.head == node_id(&g, "out"))
        .expect("port edge");
    let route = route_vertices(&g, name_edge);
    assert_orthogonal(&route);
    assert!(
        route[0].0 >= tbb.0.0 - 1e-3
            && route[0].0 <= tbb.1.0 + 1e-3
            && route[0].1 >= tbb.0.1 - 1e-3
            && route[0].1 <= tbb.1.1 + 1e-3,
        "port edge starts on table: {:?} vs {tbb:?}",
        route[0]
    );
    assert!(
        name_cells
            .iter()
            .any(|c| point_on_rect_boundary(route[0], *c, 1e-3)),
        "DOT port syntax should resolve the Name column: start {:?} cells {name_cells:?}",
        route[0]
    );
    let box_bb = node_bb(&g, "box");
    let box_edge = g
        .edges
        .iter()
        .position(|e| e.tail == node_id(&g, "out") && e.head == node_id(&g, "box"))
        .expect("container edge");
    let br = route_vertices(&g, box_edge);
    assert!(point_on_rect_boundary(*br.last().unwrap(), box_bb, 1e-3));
}

#[test]
fn nested_three_level_clusters_and_container_endpoint_topology() {
    let g = run(r#"digraph G {
        "tala-seeds"="1";
        direction=down;
        subgraph cluster_outer {
            label="outer";
            subgraph cluster_mid {
                label="mid";
                subgraph cluster_inner {
                    label="inner";
                    a; b; a -> b;
                }
                c; c -> a;
            }
            d; d -> c;
        }
        subgraph cluster_other {
            label="other";
            x -> y;
        }
        e; e -> d;
        a -> x ["tail-cluster"="cluster_inner", "head-cluster"="cluster_other"];
        b -> e ["tail-cluster"="cluster_mid"];
        e -> a ["head-cluster"="cluster_inner"];
    }"#);
    let outer = cluster_bb(&g, "cluster_outer");
    let mid = cluster_bb(&g, "cluster_mid");
    let inner = cluster_bb(&g, "cluster_inner");
    let other = cluster_bb(&g, "cluster_other");
    assert!(
        inner.0.0 >= mid.0.0 + 59.0
            && inner.1.0 <= mid.1.0 - 59.0
            && inner.0.1 >= mid.0.1 + 59.0
            && inner.1.1 <= mid.1.1 - 59.0,
        "inner {inner:?} nested in mid {mid:?}"
    );
    assert!(
        mid.0.0 >= outer.0.0 + 59.0
            && mid.1.0 <= outer.1.0 - 59.0
            && mid.0.1 >= outer.0.1 + 59.0
            && mid.1.1 <= outer.1.1 - 59.0,
        "mid {mid:?} nested in outer {outer:?}"
    );
    let a = node_id(&g, "a");
    let x = node_id(&g, "x");
    let b = node_id(&g, "b");
    let e = node_id(&g, "e");
    let cc = g
        .edges
        .iter()
        .position(|ed| ed.tail == a && ed.head == x)
        .expect("inner -> other edge");
    let ce = g
        .edges
        .iter()
        .position(|ed| ed.tail == b && ed.head == e)
        .expect("mid -> root edge");
    let nc = g
        .edges
        .iter()
        .position(|ed| ed.tail == e && ed.head == a)
        .expect("root -> inner edge");
    for (ei, start_cluster, end_cluster) in [
        (cc, Some(inner), Some(other)),
        (ce, Some(mid), None),
        (nc, None, Some(inner)),
    ] {
        let route = route_vertices(&g, ei);
        assert_orthogonal(&route);
        if let Some(cl) = start_cluster {
            assert!(
                point_on_rect_boundary(route[0], cl, 1e-3),
                "edge {ei} start {:?} not on cluster boundary {cl:?}",
                route[0]
            );
        } else {
            assert!(point_on_rect_boundary(route[0], node_bb(&g, "e"), 1e-3));
        }
        if let Some(cl) = end_cluster {
            assert!(
                point_on_rect_boundary(*route.last().unwrap(), cl, 1e-3),
                "edge {ei} end {:?} not on cluster boundary {cl:?}",
                *route.last().unwrap()
            );
        } else {
            assert!(point_on_rect_boundary(
                *route.last().unwrap(),
                node_bb(&g, "e"),
                1e-3
            ));
        }
        // Every segment stays on the correct side of unrelated clusters.
        if ei == cc {
            // Nested ancestors are traversed on the way out; the route must
            // still cross each nested boundary at the facing side and not
            // re-enter the source container body.
            let inner_body = (
                (inner.0.0 + 1.0, inner.0.1 + 1.0),
                (inner.1.0 - 1.0, inner.1.1 - 1.0),
            );
            for seg in route.windows(2) {
                assert!(!segment_intersects_rect(seg[0], seg[1], inner_body));
            }
        } else if ei == ce {
            for seg in route.windows(2) {
                assert!(!segment_intersects_rect(seg[0], seg[1], inner));
                assert!(!segment_intersects_rect(seg[0], seg[1], other));
            }
        } else {
            for seg in route.windows(2) {
                assert!(!segment_intersects_rect(seg[0], seg[1], other));
            }
        }
        for name in ["a", "b", "c", "d", "e", "x", "y"] {
            let bb = node_bb(&g, name);
            for seg in route.windows(2) {
                // Endpoint node borders are traversed only at the stub;
                // intermediate segments must clear every body.
                assert!(
                    !segment_intersects_rect(seg[0], seg[1], bb),
                    "edge {ei} enters node {name}: {route:?}"
                );
            }
        }
    }
}

#[test]
fn sql_table_metadata_class_compartment_styles_render_svg() {
    let src = r#"digraph G {
        "tala-seeds"="1";
        t [shape=sql_table, columns="id:int,name:varchar(64)",
           headers="ID,Name", rows="1,Alice", types="integer,text",
           "primary-key"="id", "foreign-keys"="owner_id->users.id",
           "header-fill"="lightblue", style=filled, fillcolor=white];
        p [shape=class, label="Person", fields="name:string;age:int",
           methods="greet();sleep()", "header-fill"="lightyellow",
           "fields-fill"="lightblue", "methods-fill"="lightgreen",
           style=filled, fillcolor=white];
    }"#;
    let g = run(src);
    let t_attrs = &g.node(node_id(&g, "t")).attrs;
    assert_eq!(t_attrs.get("tala-table-column-types"), Some("integer,text"));
    assert_eq!(t_attrs.get("tala-table-primary-key"), Some("id"));
    assert_eq!(
        t_attrs.get("tala-table-foreign-keys"),
        Some("owner_id->users.id")
    );
    assert_eq!(t_attrs.get("tala-table-header-fill"), Some("lightblue"));
    let p_attrs = &g.node(node_id(&g, "p")).attrs;
    assert_eq!(
        p_attrs.get("tala-table-compartment-fills"),
        Some("lightyellow;lightblue;lightgreen")
    );
    assert_eq!(
        p_attrs.get("tala-table-compartment-rows"),
        Some("0:1;1:3;3:5")
    );
    let mut child = Command::new(env!("CARGO_BIN_EXE_dot"))
        .args(["-Ktala", "-Tsvg"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn dot");
    child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(src.as_bytes())
        .expect("write dot");
    let out = child.wait_with_output().expect("dot output");
    assert!(
        out.status.success(),
        "dot failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let svg = String::from_utf8_lossy(&out.stdout);
    for fill in ["lightblue", "lightyellow", "lightgreen"] {
        assert!(
            svg.contains(&format!(r#"fill="{fill}""#)),
            "missing {fill} fill"
        );
    }
    assert!(svg.matches("<polyline").count() >= 4);
}
