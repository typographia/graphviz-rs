//! TALA shape registry, port anchoring, host expansion, icons and table/class
//! render geometry tests (G-TALA-05/06).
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

fn node_attr<'a>(g: &'a Graph, name: &str, attr: &str) -> Option<&'a str> {
    g.node_attr(node_id(g, name), attr)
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

fn dist_segment(p: Pt, a: Pt, b: Pt) -> f64 {
    let vx = b.0 - a.0;
    let vy = b.1 - a.1;
    let wx = p.0 - a.0;
    let wy = p.1 - a.1;
    let len2 = vx * vx + vy * vy;
    let t = if len2 > 1e-12 {
        ((wx * vx + wy * vy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let qx = a.0 + vx * t;
    let qy = a.1 + vy * t;
    ((p.0 - qx).powi(2) + (p.1 - qy).powi(2)).sqrt()
}

fn poly_dist(p: Pt, poly: &[(f64, f64)], bb: (Pt, Pt)) -> f64 {
    let w = bb.1.0 - bb.0.0;
    let h = bb.1.1 - bb.0.1;
    let pts: Vec<Pt> = poly
        .iter()
        .map(|&(fx, fy)| (bb.0.0 + fx * w, bb.1.1 - fy * h))
        .collect();
    let mut best = f64::INFINITY;
    for i in 0..pts.len() {
        let d = dist_segment(p, pts[i], pts[(i + 1) % pts.len()]);
        if d < best {
            best = d;
        }
    }
    best
}

const PERSON_POLY: &[(f64, f64)] = &[
    (0.5, 0.0),
    (0.79, 0.122),
    (0.865, 0.35),
    (0.92, 0.75),
    (0.75, 0.985),
    (0.5, 1.0),
    (0.25, 0.985),
    (0.08, 0.75),
    (0.135, 0.35),
    (0.21, 0.122),
];
const HEX_POLY: &[(f64, f64)] = &[
    (0.25, 0.0),
    (0.75, 0.0),
    (1.0, 0.5),
    (0.75, 1.0),
    (0.25, 1.0),
    (0.0, 0.5),
];
const DIAMOND_POLY: &[(f64, f64)] = &[(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)];

fn boundary_tolerance(bb: (Pt, Pt)) -> f64 {
    let w = bb.1.0 - bb.0.0;
    let h = bb.1.1 - bb.0.1;
    (0.04 * w.min(h)).max(0.75)
}

fn on_shape_boundary(kind: &str, bb: (Pt, Pt), p: Pt) -> bool {
    let tol = boundary_tolerance(bb);
    let (cx, cy) = ((bb.0.0 + bb.1.0) / 2.0, (bb.0.1 + bb.1.1) / 2.0);
    let rx = ((bb.1.0 - bb.0.0) / 2.0).max(1e-9);
    let ry = ((bb.1.1 - bb.0.1) / 2.0).max(1e-9);
    match kind {
        "rect" | "record" | "table" | "sql_table" | "class" | "image" => {
            let inside = p.0 >= bb.0.0 - tol
                && p.0 <= bb.1.0 + tol
                && p.1 >= bb.0.1 - tol
                && p.1 <= bb.1.1 + tol;
            inside
                && ((p.0 - bb.0.0).abs() <= tol
                    || (p.0 - bb.1.0).abs() <= tol
                    || (p.1 - bb.0.1).abs() <= tol
                    || (p.1 - bb.1.1).abs() <= tol)
        }
        "ellipse" | "circle" => {
            let q = ((p.0 - cx) / rx).powi(2) + ((p.1 - cy) / ry).powi(2);
            (q - 1.0).abs() <= 0.06 || poly_dist(p, HEX_POLY, bb) <= tol && (q - 1.0).abs() <= 0.10
        }
        "diamond" => poly_dist(p, DIAMOND_POLY, bb) <= tol,
        "hexagon" => poly_dist(p, HEX_POLY, bb) <= tol,
        "person" => poly_dist(p, PERSON_POLY, bb) <= tol * 1.6,
        _ => false,
    }
}

fn parse_snap_attr(raw: &str) -> Vec<(String, Vec<Pt>)> {
    raw.split('|')
        .filter_map(|part| {
            let (name, coords) = part.split_once(':')?;
            let pts = coords
                .split(';')
                .filter(|s| !s.trim().is_empty())
                .map(|pair| {
                    let (x, y) = pair.split_once(',').expect("x,y");
                    (
                        x.trim().parse::<f64>().expect("x"),
                        y.trim().parse::<f64>().expect("y"),
                    )
                })
                .collect();
            Some((name.to_string(), pts))
        })
        .collect()
}

fn parse_boxes(raw: &str) -> Vec<(Pt, Pt)> {
    raw.split(';')
        .filter(|s| !s.trim().is_empty())
        .map(|part| {
            let v: Vec<f64> = part
                .split(',')
                .map(|x| x.trim().parse::<f64>().expect("coord"))
                .collect();
            assert_eq!(v.len(), 4, "box {part}");
            ((v[0], v[1]), (v[2], v[3]))
        })
        .collect()
}

fn point_on_rect_boundary(p: Pt, bb: (Pt, Pt), eps: f64) -> bool {
    let inside =
        p.0 >= bb.0.0 - eps && p.0 <= bb.1.0 + eps && p.1 >= bb.0.1 - eps && p.1 <= bb.1.1 + eps;
    inside
        && ((p.0 - bb.0.0).abs() <= eps
            || (p.0 - bb.1.0).abs() <= eps
            || (p.1 - bb.0.1).abs() <= eps
            || (p.1 - bb.1.1).abs() <= eps)
}

#[test]
fn shape_registry_boundaries_and_snap_percentages() {
    let cases = [
        ("rect", "rect", 3),
        ("box", "rect", 3),
        ("ellipse", "ellipse", 3),
        ("oval", "ellipse", 3),
        ("circle", "circle", 3),
        ("diamond", "diamond", 1),
        ("hexagon", "hexagon", 3),
        ("record", "record", 3),
        ("actor", "person", 2),
        ("person", "person", 2),
        ("image", "image", 3),
    ];
    for (shape, canonical, min_side) in cases {
        let src = format!(
            "digraph G {{ \"tala-seeds\"=\"1\"; rankdir=LR; a [shape={shape}, label=\"A\"]; b; c; a -> b; a -> c; }}"
        );
        let g = run(&src);
        assert_eq!(
            node_attr(&g, "a", "tala-shape-kind"),
            Some(canonical),
            "shape {shape} canonical kind"
        );
        let bb = node_bb(&g, "a");
        let snap_raw = node_attr(&g, "a", "tala-port-snap-points").expect("snap points");
        let snaps = parse_snap_attr(snap_raw);
        assert_eq!(snaps.len(), 4, "four sides for {shape}");
        for (side, pts) in &snaps {
            assert!(
                pts.len() >= min_side,
                "shape {shape} side {side} has {} snap points, expected >= {min_side}",
                pts.len()
            );
            for &p in pts {
                assert!(
                    on_shape_boundary(canonical, bb, p),
                    "shape {shape} snap point {p:?} not on {canonical} boundary {bb:?}"
                );
            }
        }
        let mut starts = Vec::new();
        for (tail, head) in [("a", "b"), ("a", "c")] {
            let route = route_vertices(&g, edge_index(&g, tail, head));
            assert!(route.len() >= 2);
            let start = route[0];
            assert!(
                on_shape_boundary(canonical, bb, start),
                "shape {shape} route start {start:?} not on boundary {bb:?}"
            );
            starts.push(start);
        }
        assert_ne!(
            starts[0], starts[1],
            "shape {shape} ports should be distinct"
        );
    }
}

#[test]
fn diamond_fans_three_ports_along_boundary_sorted() {
    let g = run(r#"digraph G {
        "tala-seeds"="1"; rankdir=LR;
        a [shape=diamond, label="D"];
        x; y; z;
        a -> x; a -> y; a -> z;
    }"#);
    let bb = node_bb(&g, "a");
    let starts: Vec<Pt> = ["x", "y", "z"]
        .iter()
        .map(|n| route_vertices(&g, edge_index(&g, "a", n))[0])
        .collect();
    for &p in &starts {
        assert!(
            on_shape_boundary("diamond", bb, p),
            "diamond fan endpoint {p:?} outside boundary {bb:?}"
        );
    }
    assert!(starts[0] != starts[1] && starts[1] != starts[2] && starts[0] != starts[2]);
}

#[test]
fn host_node_expands_for_icon_ports_border_and_font() {
    let base = run(r#"digraph G { "tala-seeds"="1"; a [label="Node"]; b; a -> b; }"#);
    let base_bb = node_bb(&base, "a");

    let icon = run(r#"digraph G {
        "tala-seeds"="1";
        a [label="Node", icon="missing.png", "icon-width"="40", "icon-height"="24"];
        b; a -> b;
    }"#);
    let icon_bb = node_bb(&icon, "a");
    assert!(
        icon_bb.1.1 - icon_bb.0.1 > base_bb.1.1 - base_bb.0.1 + 15.0,
        "icon node should grow vertically: base {base_bb:?} icon {icon_bb:?}"
    );
    assert_eq!(node_attr(&icon, "a", "tala-icon-width"), Some("40"));
    assert_eq!(node_attr(&icon, "a", "tala-icon-height"), Some("24"));
    assert!(node_attr(&icon, "a", "tala-icon-position").is_some());
    let icon_box = parse_boxes(node_attr(&icon, "a", "tala-icon-box").expect("icon box"));
    assert_eq!(icon_box.len(), 1);
    let (lo, hi) = icon_box[0];
    assert!(
        (hi.0 - lo.0 - 40.0).abs() < 0.2,
        "icon box width {:?}",
        (lo, hi)
    );
    assert!(
        (hi.1 - lo.1 - 24.0).abs() < 0.2,
        "icon box height {:?}",
        (lo, hi)
    );
    let label_box = parse_boxes(node_attr(&icon, "a", "tala-label-box").expect("label box"));
    let lb = label_box[0];
    let node_cy = (icon_bb.0.1 + icon_bb.1.1) / 2.0;
    let label_cy = (lb.0.1 + lb.1.1) / 2.0;
    assert!(
        label_cy < node_cy,
        "top icon should reserve space above label: node_cy={node_cy} label_cy={label_cy}"
    );

    let ports = run(r#"digraph G {
        "tala-seeds"="1";
        a [label="A", ports="p0:right p1:right p2:right p3:right"];
        b; a -> b;
    }"#);
    let base_small = run(r#"digraph G { "tala-seeds"="1"; a [label="A"]; b; a -> b; }"#);
    let ports_bb = node_bb(&ports, "a");
    let small_bb = node_bb(&base_small, "a");
    assert!(
        ports_bb.1.1 - ports_bb.0.1 >= 159.9,
        "four right-side ports need a 160pt bank: {ports_bb:?}"
    );
    assert!(
        ports_bb.1.1 - ports_bb.0.1 > small_bb.1.1 - small_bb.0.1 + 80.0,
        "port bank should expand host: {ports_bb:?} vs {small_bb:?}"
    );

    let border = run(r#"digraph G {
        "tala-seeds"="1";
        a [label="A", "border-spacing"="12,8"];
        b; a -> b;
    }"#);
    let border_bb = node_bb(&border, "a");
    assert!(border_bb.1.0 - border_bb.0.0 >= small_bb.1.0 - small_bb.0.0 + 23.9);
    assert!(border_bb.1.1 - border_bb.0.1 >= small_bb.1.1 - small_bb.0.1 + 15.9);

    let plain_font = run(r#"digraph G { "tala-seeds"="1"; a [label="Hello World"]; b; a -> b; }"#);
    let big_font =
        run(r#"digraph G { "tala-seeds"="1"; a [label="Hello World", fontsize=28]; b; a -> b; }"#);
    let pf = node_bb(&plain_font, "a");
    let bf = node_bb(&big_font, "a");
    assert!(
        (bf.1.0 - bf.0.0) > (pf.1.0 - pf.0.0) + 20.0,
        "font attr should expand deterministic text metrics: plain {pf:?} big {bf:?}"
    );
}

#[test]
fn table_and_class_geometry_align_and_render_separators_svg() {
    let g = run(r#"digraph G {
        "tala-seeds"="1";
        t [shape=sql_table, columns="id,name,email", headers="ID,Name,Email",
           rows="1,Alice,a@example.com;2,Bob,b@example.com",
           "column-widths"="40,120,160", "row-heights"="26,26", "cell-padding"="6,4"];
        out; out -> t [headport="col:name"];
    }"#);
    let tbb = node_bb(&g, "t");
    assert_eq!(node_attr(&g, "t", "tala-shape-kind"), Some("sql_table"));
    let cells = parse_boxes(node_attr(&g, "t", "tala-table-cells").expect("cells"));
    assert_eq!(cells.len(), 9);
    for c in &cells {
        for p in [c.0, c.1, (c.0.0, c.1.1), (c.1.0, c.0.1)] {
            assert!(
                p.0 >= tbb.0.0 - 1e-3
                    && p.0 <= tbb.1.0 + 1e-3
                    && p.1 >= tbb.0.1 - 1e-3
                    && p.1 <= tbb.1.1 + 1e-3,
                "cell {c:?} outside table {tbb:?}"
            );
        }
    }
    let route = route_vertices(&g, edge_index(&g, "out", "t"));
    let end = *route.last().expect("route end");
    assert!(
        cells.iter().any(|c| point_on_rect_boundary(end, *c, 1e-2)),
        "column port should land on a cell boundary: {end:?}"
    );
    let snaps = parse_snap_attr(node_attr(&g, "t", "tala-port-snap-points").unwrap());
    for (side, pts) in &snaps {
        let min = if side == "left" || side == "right" {
            2
        } else {
            3
        };
        assert!(pts.len() >= min, "table side {side} ports {pts:?}");
    }

    let class = run(r#"digraph G {
        "tala-seeds"="1";
        person [shape=class, label="Person", fields="name:string;age:int", methods="greet();sleep()"];
    }"#);
    assert_eq!(
        node_attr(&class, "person", "tala-table-kind"),
        Some("class")
    );
    assert_eq!(
        node_attr(&class, "person", "tala-shape-kind"),
        Some("class")
    );
    let pbb = node_bb(&class, "person");
    let comp = parse_boxes(
        node_attr(&class, "person", "tala-table-compartment-separators").expect("comp"),
    );
    assert_eq!(comp.len(), 2, "header/fields and fields/methods dividers");
    for line in &comp {
        assert!(
            (line.0.1 - line.1.1).abs() < 1e-6,
            "class divider horizontal {line:?}"
        );
        assert!(line.0.0 >= pbb.0.0 - 1e-3 && line.1.0 <= pbb.1.0 + 1e-3);
    }

    let src = r#"digraph G {
        "tala-seeds"="1";
        t [shape=sql_table, columns="id,name", rows="1,Alice;2,Bob"];
        person [shape=class, label="Person", fields="name:string;age:int", methods="greet();sleep()"];
    }"#;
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
    let lines = svg.matches("<polyline").count();
    assert!(
        lines >= 5,
        "expected table grid (3) + class dividers (2) rendered as polylines, got {lines}"
    );
}

#[test]
fn pure_rectangles_unchanged_and_enabled_shapes_deterministic() {
    let plain = run(r#"digraph G { "tala-seeds"="1"; a; b; c; a -> b; b -> c; }"#);
    let boxed =
        run(r#"digraph G { "tala-seeds"="1"; a [shape=box]; b [shape=rect]; c; a -> b; b -> c; }"#);
    for name in ["a", "b", "c"] {
        let id1 = node_id(&plain, name);
        let id2 = node_id(&boxed, name);
        assert_eq!(plain.layout.pos[id1], boxed.layout.pos[id2]);
        assert_eq!(node_bb(&plain, name), node_bb(&boxed, name));
    }
    for ei in 0..plain.edges.len() {
        assert_eq!(route_vertices(&plain, ei), route_vertices(&boxed, ei));
    }

    let src = r#"digraph G {
        "tala-seeds"="1"; rankdir=LR;
        a [shape=ellipse, icon="x.png", "icon-width"="24", "icon-height"="24"];
        t [shape=table, columns="id,name", rows="1,Alice;2,Bob"];
        b; a -> b; a -> t;
    }"#;
    let g1 = run(src);
    let g2 = run(src);
    assert_eq!(g1.layout.pos, g2.layout.pos);
    assert_eq!(g1.layout.node_geom, g2.layout.node_geom);
    assert_eq!(g1.layout.record_rects, g2.layout.record_rects);
    for ei in 0..g1.edges.len() {
        assert_eq!(route_vertices(&g1, ei), route_vertices(&g2, ei));
    }
    for name in ["a", "t", "b"] {
        assert_eq!(
            node_attr(&g1, name, "tala-shape-kind"),
            node_attr(&g2, name, "tala-shape-kind")
        );
    }
}

#[test]
fn icon_label_and_port_bank_mixed_fixture_renders_placeholders() {
    let src = r#"digraph G {
        "tala-seeds"="1";
        a [label="Line one\nLine two", icon="badge.png",
           "icon-position"="outside-top", "icon-width"="48", "icon-height"="20",
           ports="p0:right p1:right p2:right", "border-spacing"="6,4"];
        b; c; a -> b; a -> c;
    }"#;
    let g = run(src);
    let bb = node_bb(&g, "a");
    assert!(
        bb.1.1 - bb.0.1 > 60.0,
        "multiline label + port bank height: {bb:?}"
    );
    let icon_boxes = parse_boxes(node_attr(&g, "a", "tala-icon-box").expect("icon box"));
    let (lo, hi) = icon_boxes[0];
    assert!((hi.0 - lo.0 - 48.0).abs() < 0.2);
    assert!((hi.1 - lo.1 - 20.0).abs() < 0.2);
    assert!(
        lo.1 >= bb.0.1 - 1e-3 && hi.1 <= bb.1.1 + 1e-3,
        "outside-top icon remains inside allocated node box {bb:?}"
    );
    let label_boxes = parse_boxes(node_attr(&g, "a", "tala-label-box").expect("label box"));
    assert!(label_boxes[0].1.1 <= lo.1 + 1e-3, "label box below icon");
    for head in ["b", "c"] {
        let route = route_vertices(&g, edge_index(&g, "a", head));
        assert!(route.len() >= 2);
        assert!(point_on_rect_boundary(route[0], bb, 1e-3));
    }
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_dot"))
        .args(["-Ktala", "-Tsvg"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn dot");
    use std::io::Write;
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(src.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let svg = String::from_utf8_lossy(&out.stdout);
    assert!(svg.contains("<!-- tala icon badge.png -->"));
    assert!(!svg.contains("NaN"));
}
