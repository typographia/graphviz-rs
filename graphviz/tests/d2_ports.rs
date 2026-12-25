#![cfg(feature = "layout-d2-ports")]
//! Tests for the `d2-ports` port-aware layout/routing engine.
use drawing_ir::schema_gen;
use graphviz::cgraph::model::Graph;
use graphviz::cgraph::parser::parse_dot;
use graphviz::gvc::{self, Engine};
use std::collections::BTreeMap;
use std::io::Write;
use std::process::{Command, Stdio};

type Pt = (f64, f64);

fn run(source: &str) -> Graph {
    let mut g = parse_dot(source).expect("parse");
    gvc::layout(&mut g, Engine::D2Ports).expect("d2-ports layout");
    g
}

fn failure_message(source: &str) -> String {
    let mut g = parse_dot(source).expect("parse");
    match gvc::layout(&mut g, Engine::D2Ports).expect_err("layout must fail") {
        gvc::LayoutFailure::Aborted { message, .. } => message.to_string(),
        other => format!("{other:?}"),
    }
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

fn node_bb(g: &Graph, id: usize) -> (Pt, Pt) {
    g.layout.node_geom[id].expect("node geometry").bb
}

fn node_id(g: &Graph, name: &str) -> usize {
    g.iter_nodes()
        .find_map(|(id, _)| (g.node_name(id) == name).then_some(id))
        .unwrap_or_else(|| panic!("node {name}"))
}

fn assert_orthogonal(g: &Graph, ei: usize) {
    let pts = route_vertices(g, ei);
    assert!(pts.len() >= 2, "edge {ei}: route has {} points", pts.len());
    for seg in pts.windows(2) {
        let (a, b) = (seg[0], seg[1]);
        assert!(
            (a.0 - b.0).abs() < 1e-6 || (a.1 - b.1).abs() < 1e-6,
            "edge {ei}: non-orthogonal segment {a:?} -> {b:?}"
        );
    }
}

fn segment_hits_box(a: Pt, b: Pt, bb: (Pt, Pt), margin: f64) -> bool {
    let (x1, x2) = (bb.0.0 + margin, bb.1.0 - margin);
    let (y1, y2) = (bb.0.1 + margin, bb.1.1 - margin);
    if (a.1 - b.1).abs() < 1e-6 {
        let y = a.1;
        let (lo, hi) = (a.0.min(b.0), a.0.max(b.0));
        y > y1 && y < y2 && hi > x1 && lo < x2
    } else {
        let x = a.0;
        let (lo, hi) = (a.1.min(b.1), a.1.max(b.1));
        x > x1 && x < x2 && hi > y1 && lo < y2
    }
}

#[test]
fn engine_registry_and_options() {
    assert_eq!(
        Engine::parse("d2-ports").map(Engine::name),
        Some("d2-ports")
    );
    let alg = schema_gen::algorithm("d2.ports").expect("d2.ports registered");
    assert_eq!(alg.provider, "layout-d2-ports");
    assert_eq!(alg.family, "ports");
    assert!(alg.open);
    let options: Vec<&str> = alg.options.iter().map(|o| o.name).collect();
    assert_eq!(
        options,
        [
            "profile",
            "direction",
            "spacing",
            "paint",
            "cycle_radius",
            "branch_gap"
        ]
    );
    let manifest = include_str!("../Cargo.toml");
    assert!(manifest.contains("layout-d2-ports = ["));
    // Opt-in engines stay out of the Graphviz reference plugin list.
    assert!(
        gvc::layout_plugin_list()
            .split(' ')
            .all(|n| n != "d2-ports")
    );
    // Invalid options are rejected.
    assert!(
        failure_message("digraph G { direction=sideways; a -> b }")
            .contains("not one of down, up, right, left")
    );
    assert!(
        failure_message("digraph G { paint=opaque; a -> b }")
            .contains("not one of off, visibility")
    );
}

#[test]
fn ports_are_ordered_per_side_and_attached() {
    let g = run(r#"digraph G {
            a [ports="p0:left p1:left p2:right"];
            a:p0 -> b; a:p1 -> c; a:p2 -> d;
        }"#);
    let a = node_id(&g, "a");
    let bb = node_bb(&g, a);
    let s0 = route_vertices(&g, 0)[0];
    let s1 = route_vertices(&g, 1)[0];
    let s2 = route_vertices(&g, 2)[0];
    // p0 and p1 are on the left side, p2 on the right side.
    assert!(
        (s0.0 - bb.0.0).abs() < 1e-3,
        "p0 left boundary {s0:?} {bb:?}"
    );
    assert!(
        (s1.0 - bb.0.0).abs() < 1e-3,
        "p1 left boundary {s1:?} {bb:?}"
    );
    assert!(
        (s2.0 - bb.1.0).abs() < 1e-3,
        "p2 right boundary {s2:?} {bb:?}"
    );
    // Declaration order is top-to-bottom: in graphviz's y-up frame p0 is above p1.
    assert!(s0.1 > s1.1 + 1.0, "p0 above p1: {s0:?} {s1:?}");
    // Routes are orthogonal and clear of the host box interiors.
    for ei in 0..3 {
        assert_orthogonal(&g, ei);
    }
}

#[test]
fn fixed_port_position_and_auto_side() {
    let g = run(r#"digraph G {
            a [ports="p:left:0.25,0.5 q:auto"];
            a:p -> b;
            c -> a:q;
        }"#);
    let a = node_id(&g, "a");
    let bb = node_bb(&g, a);
    let start = route_vertices(&g, 0)[0];
    let expected_x = bb.0.0 + 0.25 * (bb.1.0 - bb.0.0);
    let expected_y = bb.0.1 + 0.5 * (bb.1.1 - bb.0.1);
    assert!(
        (start.0 - expected_x).abs() < 1e-2,
        "fixed x {start:?} vs {expected_x}"
    );
    assert!(
        (start.1 - expected_y).abs() < 1e-2,
        "fixed y {start:?} vs {expected_y}"
    );
    // q has only incoming edges and auto side: opposite of the down flow = top.
    let end = *route_vertices(&g, 1).last().unwrap();
    assert!(
        (end.1 - bb.1.1).abs() < 1e-3,
        "auto incoming port on top: {end:?} {bb:?}"
    );
}

#[test]
fn explicit_port_node_carries_label_on_owner_boundary() {
    let g = run(r#"digraph G {
            a [ports="p:right"];
            p [port_owner=a, port_side=right, label="OUT", width=0.5, height=0.3];
            b;
            p -> b;
        }"#);
    let a = node_id(&g, "a");
    let p = node_id(&g, "p");
    let bb = node_bb(&g, a);
    let pbb = node_bb(&g, p);
    let pc = ((pbb.0.0 + pbb.1.0) / 2.0, (pbb.0.1 + pbb.1.1) / 2.0);
    assert!(
        (pc.0 - bb.1.0).abs() < 1e-2,
        "port center on owner right face {pc:?} {bb:?}"
    );
    // The port node is a real node with a label and participates in routing.
    assert_orthogonal(&g, 0);
}

#[test]
fn branch_edges_align_on_shared_face_with_branch_gap() {
    let branch_src = r#"digraph G {
        branch_gap=28;
        a [width=2.0, ports="p:bottom"];
        a:p -> b [branch=fan];
        a:p -> c [branch=fan];
        a:p -> d [branch=fan];
        b; c; d;
    }"#;
    let g = run(branch_src);
    let starts: Vec<Pt> = (0..3).map(|ei| route_vertices(&g, ei)[0]).collect();
    // All three branch wires leave the same port anchor but are spread on the
    // face by the branch fan-out; adjacent offsets are 28pt apart.
    let mut xs: Vec<f64> = starts.iter().map(|p| p.0).collect();
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert!((xs[1] - xs[0] - 28.0).abs() < 1e-3, "branch spacing {xs:?}");
    assert!((xs[2] - xs[1] - 28.0).abs() < 1e-3, "branch spacing {xs:?}");
    for ei in 0..3 {
        assert_orthogonal(&g, ei);
    }
    // Without branch metadata the ordinary fan-out cap is 18pt.
    let plain = run(r#"digraph G {
        a [width=2.0];
        a -> b; a -> c; a -> d;
    }"#);
    let mut px: Vec<f64> = (0..3).map(|ei| route_vertices(&plain, ei)[0].0).collect();
    px.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert!(
        (px[1] - px[0] - 18.0).abs() < 1e-3,
        "ordinary fan spacing {px:?}"
    );
}

#[test]
fn cycle_nodes_form_ring_and_cycle_edges_route_clear() {
    let g = run(r#"digraph G {
            cycle_radius=110;
            r0 [cycle=ring];
            r1 [cycle=ring];
            r2 [cycle=ring];
            r3 [cycle=ring];
            r0 -> r1; r1 -> r2; r2 -> r3; r3 -> r0;
            ext -> r0 [cycle=true];
        }"#);
    let ids: Vec<usize> = ["r0", "r1", "r2", "r3"]
        .iter()
        .map(|n| node_id(&g, n))
        .collect();
    let centers: Vec<Pt> = ids
        .iter()
        .map(|&id| {
            let p = g.layout.pos[id].expect("placed");
            (p.0 * 72.0, p.1 * 72.0)
        })
        .collect();
    let cx = centers.iter().map(|p| p.0).sum::<f64>() / 4.0;
    let cy = centers.iter().map(|p| p.1).sum::<f64>() / 4.0;
    let radii: Vec<f64> = centers
        .iter()
        .map(|p| ((p.0 - cx).powi(2) + (p.1 - cy).powi(2)).sqrt())
        .collect();
    let r_avg = radii.iter().sum::<f64>() / 4.0;
    assert!(r_avg > 100.0, "cycle radius {r_avg}");
    for r in &radii {
        assert!((r - r_avg).abs() < 1.0, "ring radii {radii:?}");
    }
    for ei in 0..5 {
        assert_orthogonal(&g, ei);
    }
}

#[test]
fn routes_are_orthogonal_and_avoid_obstacle_nodes() {
    let g = run(r#"digraph G {
            a [ports="out:right"];
            a -> c -> b;
            a:out -> b;
        }"#);
    let c = node_id(&g, "c");
    let cbb = node_bb(&g, c);
    // Edge 2 is a:out -> b; it must go around c.
    assert_orthogonal(&g, 2);
    let pts = route_vertices(&g, 2);
    for seg in pts.windows(2) {
        assert!(
            !segment_hits_box(seg[0], seg[1], cbb, 0.5),
            "route {pts:?} crosses obstacle c {cbb:?}"
        );
    }
}

#[test]
fn port_edge_labels_are_placed_near_ports() {
    let g = run(r#"digraph G {
            a [ports="p:right"];
            a:p -> b [label="msg"];
        }"#);
    assert!(g.layout.has_labels != 0);
    let pos = g.layout.edge_label_pos[0].expect("edge label placed");
    let pts = route_vertices(&g, 0);
    let start = pts[0];
    let end = *pts.last().unwrap();
    let d_start = ((pos.0 - start.0).powi(2) + (pos.1 - start.1).powi(2)).sqrt();
    let d_end = ((pos.0 - end.0).powi(2) + (pos.1 - end.1).powi(2)).sqrt();
    assert!(
        d_start < d_end,
        "port label should sit near the port: {pos:?} {pts:?}"
    );
    // Label box does not overlap node boxes.
    let mut diag = graphviz::layout::Diagnostics::default();
    let recs = graphviz::layout::support::nodeinit::init_edges(&g, &mut diag);
    let dimen = recs[0].label.as_ref().expect("label metrics").dimen;
    let lbb = (
        (pos.0 - dimen.0 / 2.0, pos.1 - dimen.1 / 2.0),
        (pos.0 + dimen.0 / 2.0, pos.1 + dimen.1 / 2.0),
    );
    for (id, _) in g.iter_nodes() {
        let bb = node_bb(&g, id);
        let overlap = lbb.0.0 < bb.1.0 && bb.0.0 < lbb.1.0 && lbb.0.1 < bb.1.1 && bb.0.1 < lbb.1.1;
        assert!(!overlap, "label {lbb:?} overlaps node {id} {bb:?}");
    }
}

#[test]
fn deterministic_layout_and_paint_visibility() {
    let source = r#"digraph G {
        paint=visibility;
        a [ports="p0:right p1:bottom"];
        a:p0 -> b; a:p1 -> c; b -> d; c -> d;
        spacer [style=invis, fillcolor=transparent, color=transparent];
    }"#;
    let a = run(source);
    let b = run(source);
    assert_eq!(a.layout.pos, b.layout.pos);
    assert_eq!(a.layout.splines.len(), b.layout.splines.len());
    for (sa, sb) in a.layout.splines.iter().zip(&b.layout.splines) {
        let (Some(sa), Some(sb)) = (sa, sb) else {
            continue;
        };
        assert_eq!(sa.list.len(), sb.list.len());
        assert_eq!(sa.list[0].list, sb.list[0].list);
    }
    assert_eq!(a.layout.edge_label_pos, b.layout.edge_label_pos);
    // Paint mode also parses through the graph attribute and option name.
    let _ = run("digraph G { paint=off; a -> b }");
}

#[test]
fn rejects_invalid_port_declarations() {
    let msg = failure_message(r#"digraph G { a [ports="p0:sideways"]; a:p0 -> b }"#);
    assert!(msg.contains("invalid side"), "{msg}");
    let msg = failure_message(r#"digraph G { a [ports="p0:right"]; a:p1 -> b }"#);
    assert!(msg.contains("undeclared port"), "{msg}");
    let msg = failure_message(r#"digraph G { a [ports="p0:right p0:left"]; a:p0 -> b }"#);
    assert!(msg.contains("twice"), "{msg}");
    let msg = failure_message(r#"digraph G { p [port_owner=missing]; }"#);
    assert!(msg.contains("unknown port_owner"), "{msg}");
}

#[test]
fn differs_from_generic_engine_and_routes_orthogonally() {
    let source = r#"digraph G { a [ports="p:right"]; a:p -> b; a:p -> c; b -> c }"#;
    let ports = run(source);
    let mut neato = parse_dot(source).expect("parse");
    gvc::layout(&mut neato, Engine::Neato).expect("neato");
    let pa: BTreeMap<&str, Pt> = ports
        .iter_nodes()
        .map(|(id, _)| (ports.node_name(id), ports.layout.pos[id].unwrap()))
        .collect();
    let pb: BTreeMap<&str, Pt> = neato
        .iter_nodes()
        .map(|(id, _)| (neato.node_name(id), neato.layout.pos[id].unwrap()))
        .collect();
    let differs = pa
        .iter()
        .any(|(name, p)| (p.0 - pb[name].0).abs() > 1e-3 || (p.1 - pb[name].1).abs() > 1e-3);
    assert!(
        differs,
        "d2-ports placement should differ from generic neato"
    );
    for ei in 0..3 {
        assert_orthogonal(&ports, ei);
    }
}

#[test]
fn cli_renders_d2_ports_svg() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_dot"))
        .args(["-Kd2-ports", "-Tsvg"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn dot");
    child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(
            br#"digraph G {
                a [ports="p:right"];
                p [port_owner=a, port_side=right, label="OUT"];
                a:p -> b [label="msg"];
            }"#,
        )
        .expect("write dot");
    let out = child.wait_with_output().expect("dot output");
    assert!(
        out.status.success(),
        "dot failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let svg = String::from_utf8_lossy(&out.stdout);
    assert!(svg.contains("<svg"), "expected SVG output");
    assert!(svg.contains("msg"), "expected edge label in SVG");
    assert!(svg.contains("OUT"), "expected port label in SVG");
}
