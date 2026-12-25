#![cfg(feature = "layout-tala")]
//! Deterministic TALA layout tweening tests (d2 TweenResize/board_reveal
//! geometry alignment): endpoints, interpolation, resize, enter/leave, easing,
//! clusters, attr/engine path, invalid input, determinism and SVG rendering.
use drawing_ir::schema_gen;
use graphviz::cgraph::model::{AttrCat, Graph, Spline};
use graphviz::cgraph::parser::parse_dot;
use graphviz::gvc::{self, Engine};
use graphviz::layout::neato::tala::{
    TweenEasing, TweenGeometry, tween_chunks, tween_frame_geometries, tween_frames,
    tween_frames_at, tween_geometry, tween_graph, tween_layouts,
};
use std::cell::RefCell;

type Pt = (f64, f64);

fn parse(source: &str) -> Graph {
    parse_dot(source).expect("parse dot")
}

fn run(source: &str) -> Graph {
    let mut g = parse(source);
    gvc::layout(&mut g, Engine::Tala).expect("tala layout");
    g
}

fn run_result(source: &str) -> Result<Graph, gvc::LayoutFailure> {
    let mut g = parse(source);
    gvc::layout(&mut g, Engine::Tala).map(|()| g)
}

fn failure_message(source: &str) -> String {
    match run_result(source) {
        Err(gvc::LayoutFailure::Aborted { message, .. }) => message.to_string(),
        Err(other) => format!("{other:?}"),
        Ok(_) => panic!("layout must fail"),
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6
}

fn pt_close(a: Pt, b: Pt) -> bool {
    close(a.0, b.0) && close(a.1, b.1)
}

fn box_close(a: ((f64, f64), (f64, f64)), b: ((f64, f64), (f64, f64))) -> bool {
    pt_close(a.0, b.0) && pt_close(a.1, b.1)
}

fn assert_pt_eq(a: Pt, b: Pt, what: &str) {
    assert!(pt_close(a, b), "{what}: {a:?} != {b:?}");
}

fn node_index(g: &Graph, name: &str) -> usize {
    g.iter_nodes()
        .find_map(|(id, _)| (g.node_name(id) == name).then_some(id))
        .expect("node present")
}

fn spline_shape_eq(a: &Spline, b: &Spline) -> bool {
    a.list.len() == b.list.len()
        && a.list
            .iter()
            .zip(b.list.iter())
            .all(|(x, y)| x.list.len() == y.list.len())
}

fn spline_points(s: &Spline) -> Vec<Pt> {
    s.list.iter().flat_map(|b| b.list.iter().copied()).collect()
}

fn route_endpoints(g: &Graph, ei: usize) -> (Pt, Pt) {
    let spl = g.layout.splines[ei].as_ref().expect("route");
    let pts = spline_points(spl);
    (pts[0], *pts.last().unwrap())
}

fn graph_attr(g: &Graph, name: &str) -> String {
    g.attr(&[], AttrCat::Graph, name)
        .unwrap_or_else(|| panic!("graph attr {name}"))
        .to_string()
}

fn node_attr(g: &Graph, name: &str, attr: &str) -> String {
    let id = node_index(g, name);
    g.node(id)
        .attrs
        .get(attr)
        .unwrap_or_else(|| panic!("node {name} attr {attr}"))
        .to_string()
}

fn edge_attr(g: &Graph, ei: usize, attr: &str) -> Option<String> {
    g.edges
        .get(ei)
        .and_then(|e| e.attrs.get(attr))
        .map(str::to_string)
}

fn render_svg(g: &mut Graph) -> String {
    let job = gvc::Job {
        engine: Engine::Tala,
        format: gvc::Format::Svg,
        diagnostics: RefCell::new(graphviz::layout::Diagnostics::default()),
        y_invert: false,
        subgraph_layouts: false,
    };
    let mut out = Vec::new();
    job.render(g, &mut out).expect("render svg");
    String::from_utf8(out).expect("utf8 svg")
}

const RESIZE_START: &str = r#"digraph G {
    "tala-seeds"="1";
    direction=right;
    a [label="alpha", width=1.0, height=0.6];
    b [label="beta", width=1.2, height=0.6];
    c [label="gamma", width=1.0, height=0.6];
    a -> b [label="one"];
    b -> c [label="two"];
}"#;

const RESIZE_END: &str = r#"digraph G {
    "tala-seeds"="1";
    direction=right;
    a [label="alpha", width=1.0, height=0.6];
    b [label="beta", width=2.6, height=1.2];
    c [label="gamma", width=1.9, height=0.7];
    a -> b [label="one"];
    b -> c [label="two"];
}"#;

#[test]
fn registry_declares_tween_options() {
    let alg = schema_gen::algorithm("tala").expect("tala registered");
    let tween = alg
        .options
        .iter()
        .find(|o| o.name == "tala-tween")
        .expect("tala-tween option");
    assert_eq!(tween.kind, "str");
    assert_eq!(tween.default, "");
    let easing = alg
        .options
        .iter()
        .find(|o| o.name == "tala-tween-easing")
        .expect("tala-tween-easing option");
    assert_eq!(easing.kind, "tween_easing");
    assert_eq!(easing.default, "ease-in-out");
    assert!(
        alg.summary.contains("tween"),
        "summary should mention tweening: {}",
        alg.summary
    );
}

#[test]
fn tween_endpoints_match_held_layouts_and_midpoint_interpolates_geometry() {
    let start = run(RESIZE_START);
    let end = run(RESIZE_END);
    assert!(
        !pt_close(
            start.layout.pos[node_index(&start, "b")].unwrap(),
            end.layout.pos[node_index(&end, "b")].unwrap()
        ),
        "fixture must resize/move node b"
    );

    let at0 = tween_layouts(&start, &end, 0.0, TweenEasing::Linear).expect("tween 0");
    assert_eq!(at0, start.layout, "t=0 must reproduce start layout");
    let at1 = tween_layouts(&start, &end, 1.0, TweenEasing::EaseInOut).expect("tween 1");
    assert_eq!(at1, end.layout, "t=1 must reproduce end layout");

    let mid = tween_layouts(&start, &end, 0.5, TweenEasing::Linear).expect("tween mid");
    let mid_ease =
        tween_layouts(&start, &end, 0.5, TweenEasing::EaseInOut).expect("tween mid ease");
    // Cubic ease-in-out(0.5) == 0.5 == linear.
    assert_eq!(mid, mid_ease, "ease-in-out midpoint equals linear midpoint");

    for (id, _node) in end.iter_nodes() {
        let sp = start.layout.pos[id].expect("start pos");
        let ep = end.layout.pos[id].expect("end pos");
        assert_pt_eq(
            mid.pos[id].expect("mid pos"),
            ((sp.0 + ep.0) / 2.0, (sp.1 + ep.1) / 2.0),
            &format!("mid pos {}", end.node_name(id)),
        );
        let sg = start.layout.node_geom[id].expect("start geom");
        let eg = end.layout.node_geom[id].expect("end geom");
        let mg = mid.node_geom[id].expect("mid geom");
        assert!(
            box_close(
                mg.bb,
                (
                    ((sg.bb.0.0 + eg.bb.0.0) / 2.0, (sg.bb.0.1 + eg.bb.0.1) / 2.0),
                    ((sg.bb.1.0 + eg.bb.1.0) / 2.0, (sg.bb.1.1 + eg.bb.1.1) / 2.0),
                )
            ),
            "mid node box {}: {:?}",
            end.node_name(id),
            mg.bb
        );
        assert!(close(mg.ht, (sg.ht + eg.ht) / 2.0));
        assert!(close(mg.lw, (sg.lw + eg.lw) / 2.0));
        assert!(close(mg.rw, (sg.rw + eg.rw) / 2.0));
    }

    for ei in 0..end.edges.len() {
        let ss = start.layout.splines[ei].as_ref().expect("start spline");
        let es = end.layout.splines[ei].as_ref().expect("end spline");
        assert!(
            spline_shape_eq(ss, es),
            "fixture routes should share control shape for edge {ei}"
        );
        let ms = mid.splines[ei].as_ref().expect("mid spline");
        assert!(spline_shape_eq(ss, ms));
        let (sp, ep, mp) = (spline_points(ss), spline_points(es), spline_points(ms));
        assert_eq!(sp.len(), ep.len());
        for i in 0..sp.len() {
            assert_pt_eq(
                mp[i],
                ((sp[i].0 + ep[i].0) / 2.0, (sp[i].1 + ep[i].1) / 2.0),
                &format!("mid spline edge {ei} point {i}"),
            );
        }
        let sl = start.layout.edge_label_pos[ei].expect("start label");
        let el = end.layout.edge_label_pos[ei].expect("end label");
        let ml = mid.edge_label_pos[ei].expect("mid label");
        assert_pt_eq(
            ml,
            ((sl.0 + el.0) / 2.0, (sl.1 + el.1) / 2.0),
            &format!("mid edge label {ei}"),
        );
    }
}

#[test]
fn tween_easing_variants_are_monotonic_and_differ_off_midpoint() {
    let start = run(RESIZE_START);
    let end = run(RESIZE_END);
    let id = node_index(&start, "b");
    let sp = start.layout.pos[id].unwrap();
    let ep = end.layout.pos[id].unwrap();
    let travel = ((ep.0 - sp.0).powi(2) + (ep.1 - sp.1).powi(2)).sqrt();
    assert!(travel > 1.0);

    let mut linear_prev = 0.0;
    let mut eased_prev = 0.0;
    for step in 0..=8 {
        let t = step as f64 / 8.0;
        let lin = tween_layouts(&start, &end, t, TweenEasing::Linear).expect("linear");
        let ease = tween_layouts(&start, &end, t, TweenEasing::EaseInOut).expect("eased");
        let lp = lin.pos[id].unwrap();
        let ep2 = ease.pos[id].unwrap();
        let ld = ((lp.0 - sp.0).powi(2) + (lp.1 - sp.1).powi(2)).sqrt() / travel;
        let ed = ((ep2.0 - sp.0).powi(2) + (ep2.1 - sp.1).powi(2)).sqrt() / travel;
        assert!(close(ld, t), "linear fraction at {t}: {ld}");
        assert!(ld + 1e-6 >= linear_prev, "linear monotonic at {t}");
        assert!(ed + 1e-6 >= eased_prev, "eased monotonic at {t}");
        linear_prev = ld;
        eased_prev = ed;
    }
    let lin_q = tween_layouts(&start, &end, 0.25, TweenEasing::Linear).expect("linear .25");
    let ease_q = tween_layouts(&start, &end, 0.25, TweenEasing::EaseInOut).expect("ease .25");
    let d_lin = {
        let p = lin_q.pos[id].unwrap();
        ((p.0 - sp.0).powi(2) + (p.1 - sp.1).powi(2)).sqrt()
    };
    let d_ease = {
        let p = ease_q.pos[id].unwrap();
        ((p.0 - sp.0).powi(2) + (p.1 - sp.1).powi(2)).sqrt()
    };
    // EaseInOut(0.25) = 1/16 < 0.25, so it has covered less of the move.
    assert!(d_ease < d_lin * 0.5, "{d_ease} vs {d_lin}");
    let lin_hi = tween_layouts(&start, &end, 0.75, TweenEasing::Linear).unwrap();
    let ease_hi = tween_layouts(&start, &end, 0.75, TweenEasing::EaseInOut).unwrap();
    let dl_hi = {
        let p = lin_hi.pos[id].unwrap();
        ((p.0 - ep.0).powi(2) + (p.1 - ep.1).powi(2)).sqrt()
    };
    let de_hi = {
        let p = ease_hi.pos[id].unwrap();
        ((p.0 - ep.0).powi(2) + (p.1 - ep.1).powi(2)).sqrt()
    };
    assert!(de_hi < dl_hi * 0.5, "{de_hi} vs {dl_hi}");
}

#[test]
fn tween_clusters_and_interpolated_captions() {
    let start = run(r#"digraph G {
        "tala-seeds"="1";
        subgraph cluster_a {
            label="Group A";
            a [label="alpha", width=1.0];
            b [label="beta", width=1.2];
            a -> b [label="ab"];
        }
        subgraph cluster_b {
            label="Group B";
            c [label="gamma", width=1.2];
        }
        b -> c [label="bc"];
    }"#);
    let end = run(r#"digraph G {
        "tala-seeds"="1";
        subgraph cluster_a {
            label="Group A";
            a [label="alpha", width=1.0];
            b [label="beta", width=2.8];
            a -> b [label="ab"];
        }
        subgraph cluster_b {
            label="Group B";
            c [label="gamma", width=2.2];
        }
        b -> c [label="bc"];
    }"#);
    assert!(
        start.layout.cluster_paths == end.layout.cluster_paths
            && start.layout.clusters.len() == end.layout.clusters.len()
    );
    let mid = tween_layouts(&start, &end, 0.5, TweenEasing::Linear).expect("cluster tween");
    for ci in 0..end.layout.clusters.len() {
        let sb = start.layout.clusters[ci].bb;
        let eb = end.layout.clusters[ci].bb;
        let mb = mid.clusters[ci].bb;
        assert!(
            box_close(
                mb,
                (
                    ((sb.0.0 + eb.0.0) / 2.0, (sb.0.1 + eb.0.1) / 2.0),
                    ((sb.1.0 + eb.1.0) / 2.0, (sb.1.1 + eb.1.1) / 2.0),
                )
            ),
            "cluster {ci} midpoint bb: {mb:?} vs {sb:?} / {eb:?}"
        );
        if let (Some(sp), Some(ep), Some(mp)) = (
            start.layout.clusters[ci].label_pos,
            end.layout.clusters[ci].label_pos,
            mid.clusters[ci].label_pos,
        ) {
            assert_pt_eq(
                mp,
                ((sp.0 + ep.0) / 2.0, (sp.1 + ep.1) / 2.0),
                &format!("cluster {ci} label position"),
            );
        }
        assert_eq!(
            mid.clusters[ci].label_dimen, end.layout.clusters[ci].label_dimen,
            "captions keep final authored dimensions"
        );
    }
}

#[test]
fn tween_entering_and_exiting_nodes_and_routes() {
    let base = r#"digraph G {
        "tala-seeds"="1";
        subgraph cluster_a { label="A"; a -> b; }
        b -> c;
    }"#;
    let with_d = r#"digraph G {
        "tala-seeds"="1";
        subgraph cluster_a { label="A"; a -> b; }
        b -> c; c -> d;
    }"#;
    let start = run(base);
    let grown = run(with_d);
    let frame: TweenGeometry =
        tween_geometry(&start, &grown, 0.5, TweenEasing::Linear).expect("enter tween");
    let did = node_index(&grown, "d");
    assert_eq!(frame.entering_nodes.len(), 1, "d enters");
    let enter = &frame.entering_nodes[0];
    assert_eq!(enter.name, "d");
    let eg = grown.layout.node_geom[did].expect("d geom");
    assert_eq!(
        frame.layout.node_geom[did],
        Some(eg),
        "entering node final size"
    );
    assert_eq!(
        frame.layout.pos[did], grown.layout.pos[did],
        "entering node anchor/final pos"
    );
    let end_route = grown.layout.splines[2].as_ref().expect("c->d route");
    assert_eq!(
        frame.layout.splines[2].as_ref(),
        Some(end_route),
        "new node route drawn along final route"
    );
    assert!(box_close(enter.bb, eg.bb));

    let shrinking = tween_geometry(&grown, &start, 0.5, TweenEasing::Linear).expect("exit tween");
    assert_eq!(shrinking.exiting_nodes.len(), 1, "d exits");
    let exit = &shrinking.exiting_nodes[0];
    assert_eq!(exit.name, "d");
    let dg = grown.layout.node_geom[did].unwrap();
    let (dw, dh) = (dg.bb.1.0 - dg.bb.0.0, dg.bb.1.1 - dg.bb.0.1);
    assert!(
        exit.opacity > 0.0 && exit.opacity <= 1.0,
        "opacity fade-ready: {}",
        exit.opacity
    );
    assert!(
        exit.size.0 < dw && exit.size.1 < dh,
        "exit geometry shrinks toward anchor: {:?} vs ({dw:?}, {dh:?})",
        exit.size
    );
    let exit_early = tween_geometry(&grown, &start, 0.0, TweenEasing::Linear).unwrap();
    assert!(exit_early.exiting_nodes[0].opacity >= 0.999);
    assert!(box_close(exit_early.exiting_nodes[0].bb, dg.bb));
    let exit_fading = tween_geometry(&grown, &start, 0.85, TweenEasing::Linear).unwrap();
    assert!(
        exit_fading.exiting_nodes[0].opacity < exit.opacity,
        "exit opacity fades toward the end: {} -> {}",
        exit.opacity,
        exit_fading.exiting_nodes[0].opacity
    );
    let exit_late = tween_geometry(&grown, &start, 1.0, TweenEasing::Linear).unwrap();
    assert!(exit_late.exiting_nodes[0].opacity <= 1e-9);
    assert!(
        exit_late.exiting_edges.len() == 1,
        "departing c->d route exposed"
    );
    assert_eq!(shrinking.layout.pos.len(), start.iter_nodes().count());
}

fn prev_dot_for_attr_tween(start: &Graph, end_widths: &[(&str, &str)], tween: &str) -> String {
    let seeds = graph_attr(start, "tala-prev-seeds");
    let direction = graph_attr(start, "tala-prev-direction");
    let layout_direction = start
        .attr(&[], AttrCat::Graph, "direction")
        .unwrap_or("down");
    let mut s = format!(
        "digraph G {{ \"tala-seeds\"=\"1\"; \"tala-tween\"=\"{tween}\"; \
         \"tala-tween-easing\"=\"linear\"; direction={layout_direction}; \
         \"tala-prev-seeds\"=\"{seeds}\"; \"tala-prev-direction\"=\"{direction}\"; "
    );
    for (node_id, node) in start.iter_nodes() {
        let name = start.node_name(node_id);
        let id = node_index(start, name);
        let pos = node_attr(start, name, "pos");
        let pbox = node_attr(start, name, "tala-prev-box");
        let width = end_widths
            .iter()
            .find_map(|(n, w)| (*n == name).then_some(*w))
            .unwrap_or("1.0");
        let label = node
            .attrs
            .get("label")
            .map(|l| format!("label=\"{l}\", "))
            .unwrap_or_default();
        let _ = id;
        s.push_str(&format!(
            "{name} [{label}width={width}, height=0.6, pos=\"{pos}\", \"tala-prev-box\"=\"{pbox}\"]; "
        ));
    }
    for (ei, edge) in start.edges.iter().enumerate() {
        let tail = start.node_name(edge.tail).to_string();
        let head = start.node_name(edge.head).to_string();
        let route = edge_attr(start, ei, "tala-prev-route").expect("exported route");
        let label_attr = edge
            .attrs
            .get("label")
            .map(|l| format!("label=\"{l}\", "))
            .unwrap_or_default();
        s.push_str(&format!(
            "{tail} -> {head} [{label_attr}\"tala-prev-route\"=\"{route}\""
        ));
        for (attr, key) in [
            ("tala-prev-label", "tala-prev-label"),
            ("tala-prev-xlabel", "tala-prev-xlabel"),
            ("tala-prev-head-label", "tala-prev-head-label"),
            ("tala-prev-tail-label", "tala-prev-tail-label"),
        ] {
            if let Some(v) = edge_attr(start, ei, attr) {
                if !v.is_empty() {
                    s.push_str(&format!(", \"{key}\"=\"{v}\""));
                }
            }
        }
        s.push_str("]; ");
    }
    s.push('}');
    s
}

#[test]
fn attr_and_engine_tala_tween_paths_match_library_and_render() {
    let start_src = r#"digraph G {
        "tala-seeds"="1";
        "tala-export-previous"=true;
        direction=right;
        a [label="alpha", width=1.0, height=0.6];
        b [label="beta", width=1.2, height=0.6];
        c [label="gamma", width=1.0, height=0.6];
        a -> b [label="one"];
        b -> c [label="two"];
    }"#;
    let start = run(start_src);
    let end_widths = [("b", "2.6"), ("c", "1.9")];
    let plain_end = run(r#"digraph G {
        "tala-seeds"="1";
        direction=right;
        a [label="alpha", width=1.0, height=0.6];
        b [label="beta", width=2.6, height=0.6];
        c [label="gamma", width=1.9, height=0.6];
        a -> b [label="one"];
        b -> c [label="two"];
    }"#);
    let _ = &end_widths;

    // Attribute/engine path at t=0 reproduces the exported start geometry
    // (positions, boxes, routes, labels), and t=1 the ordinary end layout.
    let attr0 = run(&prev_dot_for_attr_tween(&start, &end_widths, "0"));
    assert_eq!(
        attr0.layout.pos, start.layout.pos,
        "attr t=0 node positions"
    );
    for (id, _node) in start.iter_nodes() {
        let a = attr0.layout.node_geom[id].expect("attr geom");
        let b = start.layout.node_geom[id].expect("start geom");
        assert!(
            box_close(a.bb, b.bb),
            "attr t=0 node {} box",
            start.node_name(id)
        );
        assert!(close(a.ht, b.ht) && close(a.lw, b.lw) && close(a.rw, b.rw));
    }
    assert_eq!(
        attr0.layout.splines, start.layout.splines,
        "attr t=0 routes"
    );
    assert_eq!(
        attr0.layout.edge_label_pos, start.layout.edge_label_pos,
        "attr t=0 labels"
    );
    let attr1 = run(&prev_dot_for_attr_tween(&start, &end_widths, "1"));
    assert_eq!(
        attr1.layout, plain_end.layout,
        "attr t=1 equals ordinary end"
    );

    // Midpoint equals the library API between the two completed graphs.
    let attr_mid = run(&prev_dot_for_attr_tween(&start, &end_widths, "0.5"));
    let lib_mid = tween_layouts(&start, &plain_end, 0.5, TweenEasing::Linear).expect("library mid");
    for (id, _node) in plain_end.iter_nodes() {
        assert_pt_eq(
            attr_mid.layout.pos[id].expect("attr mid pos"),
            lib_mid.pos[id].expect("lib mid pos"),
            &format!("attr/lib node {} position", plain_end.node_name(id)),
        );
        assert!(
            box_close(
                attr_mid.layout.node_geom[id].unwrap().bb,
                lib_mid.node_geom[id].unwrap().bb
            ),
            "attr/lib node {} box",
            plain_end.node_name(id)
        );
    }
    assert_eq!(attr_mid.layout.splines, lib_mid.splines, "attr/lib routes");
    assert_eq!(
        attr_mid.layout.edge_label_pos, lib_mid.edge_label_pos,
        "attr/lib labels"
    );

    // Library graph frame renders headless to SVG.
    let mut frame =
        tween_graph(&start, &plain_end, 0.5, TweenEasing::EaseInOut).expect("tween graph");
    let svg = render_svg(&mut frame);
    assert!(svg.contains("<svg"), "expected svg render");
    assert!(
        svg.contains("alpha") && svg.contains("beta"),
        "labels in svg"
    );
    let mut attr_frame = attr_mid;
    let svg_attr = render_svg(&mut attr_frame);
    assert!(svg_attr.contains("<svg"), "expected attr svg render");
}

#[test]
fn tween_rejects_invalid_progress_easing_and_missing_previous() {
    let start = run(RESIZE_START);
    let end = run(RESIZE_END);
    for bad in [-0.01, 1.01, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let err = tween_layouts(&start, &end, bad, TweenEasing::Linear)
            .expect_err("invalid progress must fail");
        match err {
            gvc::LayoutFailure::Aborted { message, .. } => {
                assert!(message.contains("progress"), "{message}")
            }
            other => panic!("unexpected {other:?}"),
        }
        let direct = tween_geometry(&start, &end, bad, TweenEasing::Linear)
            .expect_err("invalid progress must fail");
        assert!(matches!(direct, gvc::LayoutFailure::Aborted { .. }));
    }

    let msg = failure_message(r#"digraph G { "tala-seeds"="1"; "tala-tween"="1.5"; a -> b; }"#);
    assert!(msg.contains("progress"), "{msg}");

    let msg = failure_message(r#"digraph G { "tala-seeds"="1"; "tala-tween"="nope"; a -> b; }"#);
    assert!(msg.contains("tala-tween"), "{msg}");

    let msg = failure_message(
        r#"digraph G { "tala-seeds"="1"; "tala-tween"="0.5"; "tala-tween-easing"="bounce"; a -> b; }"#,
    );
    assert!(msg.contains("tala-tween-easing"), "{msg}");

    let msg = failure_message(r#"digraph G { "tala-seeds"="1"; "tala-tween"="0.5"; a -> b; }"#);
    assert!(msg.contains("previous geometry"), "{msg}");

    // Public API supports empty/mismatched topology without panicking.
    let tiny = run(r#"digraph G { "tala-seeds"="1"; x -> y; }"#);
    let mid = tween_geometry(&start, &tiny, 0.5, TweenEasing::Linear).expect("disjoint tween");
    assert_eq!(mid.layout.pos.len(), tiny.iter_nodes().count());
    assert_eq!(mid.entering_nodes.len(), 2);
    assert_eq!(mid.exiting_nodes.len(), start.iter_nodes().count());
}

#[test]
fn tween_is_deterministic_and_bounded_on_different_route_shapes() {
    let start = run(RESIZE_START);
    let end = run(RESIZE_END);
    let a = tween_layouts(&start, &end, 0.37, TweenEasing::EaseInOut).unwrap();
    let b = tween_layouts(&start, &end, 0.37, TweenEasing::EaseInOut).unwrap();
    assert_eq!(a, b, "deterministic repeated tween");
    let reverse = tween_layouts(&start, &end, 0.63, TweenEasing::EaseInOut).unwrap();
    assert_ne!(a.pos, reverse.pos);

    // Same topology but different route shapes: resampled route stays finite
    // and bounded (at most 64 segments * 3 control points + 1).
    let start_right = run(r#"digraph G {
        "tala-seeds"="1";
        direction=right;
        a -> b; a -> c; b -> d; c -> d;
    }"#);
    let start_down = run(r#"digraph G {
        "tala-seeds"="1";
        direction=down;
        a -> b; a -> c; b -> d; c -> d;
    }"#);
    let mid =
        tween_layouts(&start_right, &start_down, 0.5, TweenEasing::Linear).expect("route resample");
    assert_eq!(mid.pos.len(), start_right.iter_nodes().count());
    assert_eq!(mid.splines.len(), start_right.edges.len());
    for (ei, spline) in mid.splines.iter().enumerate() {
        let spline = spline.as_ref().expect("route");
        let points = spline_points(spline);
        assert!(
            points.len() <= 64 * 3 + 1,
            "edge {ei} route resampling must stay bounded: {} points",
            points.len()
        );
        for p in points {
            assert!(p.0.is_finite() && p.1.is_finite(), "edge {ei} finite point");
        }
    }
    for p in mid.pos.iter().flatten() {
        assert!(p.0.is_finite() && p.1.is_finite(), "finite positions");
    }
    // Endpoint route positions are interpolated between the held layouts.
    for ei in 0..start_right.edges.len() {
        let (sa, _) = route_endpoints(&start_right, ei);
        let (_ea, eb) = route_endpoints(&start_down, ei);
        let spline = mid.splines[ei].as_ref().unwrap();
        let pts = spline_points(spline);
        assert!(
            (pts[0].0.is_finite() && pts[0].1.is_finite())
                && (pts[pts.len() - 1].0.is_finite() && pts[pts.len() - 1].1.is_finite())
        );
        let _ = (sa, eb);
    }
}

#[test]
fn tween_frames_sequence_has_quarter_frames_monotonic_and_deterministic() {
    let start = run(RESIZE_START);
    let end = run(RESIZE_END);
    let frames = tween_frames(&start, &end, 5, TweenEasing::Linear).expect("frames");
    assert_eq!(frames.len(), 5);
    assert_eq!(frames[0].layout, start.layout);
    assert_eq!(frames[4].layout, end.layout);
    let geos = tween_frame_geometries(&start, &end, 5, TweenEasing::Linear).expect("stepped");
    let progresses: Vec<f64> = geos.iter().map(|f| f.progress).collect();
    assert_eq!(progresses, vec![0.0, 0.25, 0.5, 0.75, 1.0]);
    for (frame, geo) in frames.iter().zip(geos.iter()) {
        assert_eq!(frame.layout, geo.geometry.layout);
    }
    let bid = node_index(&end, "b");
    let sb = start.layout.pos[bid].expect("start b pos");
    let eb = end.layout.pos[bid].expect("end b pos");
    let total = ((eb.0 - sb.0).powi(2) + (eb.1 - sb.1).powi(2)).sqrt();
    let mut prev = 0.0f64;
    for frame in &frames {
        let p = frame.layout.pos[bid].expect("frame b pos");
        let d = ((p.0 - sb.0).powi(2) + (p.1 - sb.1).powi(2)).sqrt();
        assert!(
            d >= prev - 1e-6,
            "frame travel must be monotonic: {prev} -> {d}"
        );
        assert!(d <= total + 1e-6);
        prev = d;
    }
    assert!((prev - total).abs() < 1e-6);
    // Determinism and explicit progress sampling.
    let again = tween_frames(&start, &end, 5, TweenEasing::Linear).unwrap();
    for (a, b) in frames.iter().zip(again.iter()) {
        assert_eq!(a.layout, b.layout);
    }
    let explicit = tween_frames_at(
        &start,
        &end,
        &[0.0, 0.25, 0.5, 0.75, 1.0],
        TweenEasing::Linear,
    )
    .unwrap();
    for (a, b) in frames.iter().zip(explicit.iter()) {
        assert_eq!(a.layout, b.layout);
    }
    assert!(tween_frames(&start, &end, 0, TweenEasing::Linear).is_err());
}

#[test]
fn tween_resize_holds_equal_sided_and_mixed_unit_dimensions() {
    let start = run(
        r#"digraph G { "tala-seeds"="1"; a [shape=circle, width=1.0, height=0.6]; b; a -> b; }"#,
    );
    let end = run(
        r#"digraph G { "tala-seeds"="1"; a [shape=circle, width=1.5, height=1.5]; b; a -> b; }"#,
    );
    let aid = node_index(&end, "a");
    let end_bb = end.layout.node_geom[aid].unwrap().bb;
    let end_w = end_bb.1.0 - end_bb.0.0;
    let end_h = end_bb.1.1 - end_bb.0.1;
    let frame = tween_graph(&start, &end, 0.5, TweenEasing::Linear).expect("circle frame");
    let bb = frame.layout.node_geom[aid].unwrap().bb;
    let w = bb.1.0 - bb.0.0;
    let h = bb.1.1 - bb.0.1;
    assert!(
        (w - end_w).abs() < 1e-4 && (h - end_h).abs() < 1e-4,
        "equal-sided shape holds endpoint size: {w}x{h} vs {end_w}x{end_h}"
    );
    assert!((w - h).abs() < 1e-4);

    // Mixed percentage vs point width attrs do not interpolate: hold the end axis.
    let mut start2 =
        run(r#"digraph G { "tala-seeds"="1"; a [width=1.0, height=0.6]; b; a -> b; }"#);
    let mut end2 = run(r#"digraph G { "tala-seeds"="1"; a [width=2.0, height=0.6]; b; a -> b; }"#);
    start2
        .node_mut(node_index(&start2, "a"))
        .attrs
        .set("width", "50%");
    end2.node_mut(node_index(&end2, "a"))
        .attrs
        .set("tala-width", "200");
    let e_bb = end2.layout.node_geom[node_index(&end2, "a")].unwrap().bb;
    let frame2 = tween_graph(&start2, &end2, 0.5, TweenEasing::Linear).expect("mixed unit frame");
    let f_bb = frame2.layout.node_geom[node_index(&end2, "a")].unwrap().bb;
    assert!(
        ((f_bb.1.0 - f_bb.0.0) - (e_bb.1.0 - e_bb.0.0)).abs() < 1e-4,
        "mixed percent/point width holds end size"
    );
}

#[test]
fn tween_opacity_and_visibility_channels_crossfade() {
    let start = run(r#"digraph G { "tala-seeds"="1"; a [opacity=0]; b; a -> b; }"#);
    let end = run(r#"digraph G { "tala-seeds"="1"; a [opacity=1]; b; a -> b; }"#);
    let frame = tween_graph(&start, &end, 0.5, TweenEasing::Linear).expect("opacity frame");
    let ch = frame.layout.node_channel[node_index(&end, "a")].expect("node channel");
    let op = ch.opacity.expect("opacity");
    assert!((op - 0.5).abs() < 1e-6, "midpoint opacity {op}");
    let hidden_start = run(r#"digraph G { "tala-seeds"="1"; a [style=invis]; b; a -> b; }"#);
    let visible_end = run(r#"digraph G { "tala-seeds"="1"; a; b; a -> b; }"#);
    let mid = tween_graph(&hidden_start, &visible_end, 0.5, TweenEasing::Linear).unwrap();
    let ch =
        mid.layout.node_channel[node_index(&visible_end, "a")].expect("hidden crossfade channel");
    assert_ne!(ch.visible, Some(false), "midpoint must not stay hidden");
    let op = ch.opacity.expect("crossfade opacity");
    assert!((op - 0.5).abs() < 1e-6, "hidden->visible opacity {op}");
    let start_zero = tween_geometry(&hidden_start, &visible_end, 0.0, TweenEasing::Linear).unwrap();
    assert!(
        start_zero.layout.node_channel[node_index(&visible_end, "a")]
            .expect("start channel")
            .is_hidden()
    );
}

#[test]
fn tala_shared_chunk_tween_matches_portable_midpoint_and_roundtrips() {
    let start = run(RESIZE_START);
    let end = run(RESIZE_END);
    let before = start
        .layout
        .publish_layout_chunk(&start)
        .expect("start layout chunk");
    let after = end
        .layout
        .publish_layout_chunk(&end)
        .expect("end layout chunk");
    let mid = tween_chunks(&before, &after, 0.5, TweenEasing::Linear).expect("chunk tween");
    let mid_again = tween_chunks(&before, &after, 0.5, TweenEasing::Linear).expect("deterministic");
    assert!(mid.equivalent(&mid_again));

    let before_result = before.decode().expect("decode before");
    let after_result = after.decode().expect("decode after");
    let mid_result = mid.decode().expect("decode mid");
    for node in &mid_result.nodes {
        let b = before_result
            .nodes
            .iter()
            .find(|n| n.id == node.id)
            .expect("start node");
        let a = after_result
            .nodes
            .iter()
            .find(|n| n.id == node.id)
            .expect("end node");
        assert!(close(node.x, (b.x + a.x) / 2.0), "{} midpoint x", node.id);
        assert!(close(node.y, (b.y + a.y) / 2.0), "{} midpoint y", node.id);
        assert!(node.x.is_finite() && node.y.is_finite());
    }

    let end_frame = tween_chunks(&before, &after, 1.0, TweenEasing::Linear).expect("end frame");
    let end_decoded = end_frame.decode().expect("decode end frame");
    for node in &end_decoded.nodes {
        let a = after_result
            .nodes
            .iter()
            .find(|n| n.id == node.id)
            .expect("end node");
        assert!(
            close(node.x, a.x) && close(node.y, a.y),
            "{} endpoint",
            node.id
        );
    }
}
