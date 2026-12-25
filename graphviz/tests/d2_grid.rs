//! d2 grid-family engines: `near` (d2near) and grid extensions (d2grid).
#![cfg(any(feature = "layout-near", feature = "layout-structured"))]
use graphviz::cgraph::model::Graph;
#[cfg(any(feature = "layout-near", feature = "layout-structured"))]
use graphviz::cgraph::parser::parse_dot;
#[cfg(any(feature = "layout-near", feature = "layout-structured"))]
use graphviz::gvc;
#[cfg(any(feature = "layout-near", feature = "layout-structured"))]
use graphviz::gvc::Engine;

#[cfg(any(feature = "layout-near", feature = "layout-structured"))]
fn centers(g: &Graph) -> std::collections::BTreeMap<String, (f64, f64)> {
    let mut out = std::collections::BTreeMap::new();
    for (id, _node) in g.iter_nodes() {
        let p = g.layout.pos[id].expect("placed");
        assert!(
            p.0.is_finite() && p.1.is_finite(),
            "{}: {p:?}",
            g.node_name(id)
        );
        out.insert(g.node_name(id).to_string(), p);
    }
    out
}

#[cfg(feature = "layout-near")]
mod near {
    use super::*;

    fn run(source: &str) -> Graph {
        let mut g = parse_dot(source).expect("parse");
        gvc::layout(&mut g, Engine::Near).expect("near layout");
        g
    }

    #[test]
    fn near_registry_and_engine_names() {
        use drawing_ir::schema_gen;
        let alg = schema_gen::algorithm("near").expect("near registered");
        assert_eq!(alg.name, "near");
        assert_eq!(alg.family, "near");
        assert_eq!(alg.provider, "layout-near");
        assert!(alg.open, "near declares open options");
        assert_eq!(Engine::parse("near").map(|e| e.name()), Some("near"));
        assert!(
            gvc::layout_plugin_list().split(' ').all(|n| n != "near"),
            "non-reference engines stay out of the reference plugin list"
        );
    }

    #[test]
    fn near_places_constant_keywords_with_pad_and_center() {
        let src = r#"digraph G {
            a [pos="0,0", width=1, height=0.5];
            b [pos="100,0", width=1, height=0.5];
            tc [near="top-center", width=1, height=0.5];
            cl [near="center-left", width=1, height=0.5];
            br [near="bottom-right", width=1, height=0.5];
        }"#;
        let g = run(src);
        let c = centers(&g);
        // Base nodes are 100pt apart horizontally, same row.
        assert!((c["b"].0 - c["a"].0 - 100.0).abs() < 1e-6);
        assert!((c["b"].1 - c["a"].1).abs() < 1e-6);
        // top-center is centered over the pair and 20pt above the base box.
        let mid_x = (c["a"].0 + c["b"].0) / 2.0;
        assert!((c["tc"].0 - mid_x).abs() < 1e-6, "{:?}", c);
        let base_top = c["a"].1 + 36.0 / 2.0;
        let tc_bottom = c["tc"].1 - 36.0 / 2.0;
        assert!((tc_bottom - base_top - 20.0).abs() < 1e-6, "{:?}", c);
        // center-left is left of the base box by 20pt, vertically centered.
        let base_left = c["a"].0 - 72.0 / 2.0;
        let cl_right = c["cl"].0 + 72.0 / 2.0;
        assert!((base_left - cl_right - 20.0).abs() < 1e-6, "{:?}", c);
        assert!((c["cl"].1 - c["a"].1).abs() < 1e-6, "{:?}", c);
        // bottom-right is below and right of the base box by 20pt.
        let base_right = c["b"].0 + 72.0 / 2.0;
        let base_bottom = c["a"].1 - 36.0 / 2.0;
        assert!((c["br"].0 - 72.0 / 2.0 - base_right - 20.0).abs() < 1e-6);
        assert!((base_bottom - (c["br"].1 + 36.0 / 2.0) - 20.0).abs() < 1e-6);
    }

    #[test]
    fn near_group_order_and_corner_bbox_rules() {
        // top-center and top-left share the same top edge because top-center
        // defines the bbox; corner nears do not contribute to the bbox.
        let src = r#"digraph G {
            a [pos="0,0", width=1, height=0.5];
            b [pos="100,0", width=1, height=0.5];
            tc [near="top-center", width=1, height=0.5];
            tl [near="top-left", width=1, height=0.5];
            tr [near="top-right", width=1, height=0.5];
        }"#;
        let c = centers(&run(src));
        assert!((c["tl"].1 - c["tc"].1).abs() < 1e-6, "{:?}", c);
        assert!((c["tr"].1 - c["tc"].1).abs() < 1e-6, "{:?}", c);
        assert!(c["tl"].0 < c["tc"].0 && c["tc"].0 < c["tr"].0);
    }

    #[test]
    fn near_outside_label_shifts_placement() {
        let plain = run(r#"digraph G {
            a [pos="0,0", width=1, height=0.5];
            b [pos="100,0", width=1, height=0.5];
            t [near="top-center", width=1, height=0.5];
        }"#);
        let labeled = run(r#"digraph G {
            a [pos="0,0", width=1, height=0.5];
            b [pos="100,0", width=1, height=0.5];
            t [near="top-center", width=1, height=0.5, xlabel="wide label", labelposition="outside-bottom-center"];
        }"#);
        let (cp, cl) = (centers(&plain), centers(&labeled));
        // Label on the bottom of a top-placed near shifts it up by label height.
        assert!(cl["t"].1 > cp["t"].1 + 1.0, "{:?} {:?}", cp, cl);
    }

    #[test]
    fn near_default_base_grid_is_finite_and_deterministic() {
        let src =
            r#"digraph G { a; b; c; d; e; n1 [near="bottom-center"]; n2 [near="center-right"] }"#;
        let g1 = run(src);
        let g2 = run(src);
        assert_eq!(g1.layout.pos, g2.layout.pos);
        let c = centers(&g1);
        for name in ["a", "b", "c", "d", "e", "n1", "n2"] {
            assert!(c.contains_key(name), "missing {name}");
        }
        assert!(c["n1"].1 < c["a"].1, "bottom-center is below the base grid");
        assert!(
            c["n2"].0 > c["a"].0,
            "center-right is right of the base grid"
        );
    }

    #[test]
    fn near_renders_with_routed_edges() {
        let src = r#"digraph G {
            a [pos="0,0"]; b [pos="100,0"]; a -> b;
            t [near="top-center"]; b -> t;
        }"#;
        let mut g = parse_dot(src).expect("parse");
        let job = gvc::Job {
            engine: Engine::Near,
            format: gvc::Format::Svg,
            diagnostics: std::cell::RefCell::new(graphviz::layout::Diagnostics::default()),
            y_invert: false,
            subgraph_layouts: false,
        };
        job.layout(&mut g).expect("near layout via job");
        assert!(g.layout.splines.iter().all(|s| s.is_some()));
        let mut out = Vec::new();
        job.render(&mut g, &mut out).expect("render svg");
        let svg = String::from_utf8_lossy(&out);
        assert!(svg.contains("<svg"), "svg output expected");
    }

    #[test]
    fn near_rejects_invalid_keyword() {
        let mut g = parse_dot("digraph G { a; b [near=sideways] }").unwrap();
        let err = gvc::layout(&mut g, Engine::Near).expect_err("invalid near");
        let msg = match err {
            gvc::LayoutFailure::Aborted { message, .. } => message.to_string(),
            other => format!("{other:?}"),
        };
        assert!(msg.contains("invalid near value \"sideways\""), "{msg}");
    }
}

#[cfg(feature = "layout-structured")]
mod grid {
    use super::*;

    type Pt = (f64, f64);

    fn run(source: &str) -> Graph {
        let mut g = parse_dot(source).expect("parse");
        gvc::layout(&mut g, Engine::Grid).expect("grid layout");
        g
    }

    fn failure(source: &str) -> String {
        let mut g = parse_dot(source).expect("parse");
        match gvc::layout(&mut g, Engine::Grid).expect_err("grid must fail") {
            gvc::LayoutFailure::Aborted { message, .. } => message.to_string(),
            other => format!("{other:?}"),
        }
    }

    fn spline_vertices(g: &Graph, ei: usize) -> Vec<Pt> {
        let spline = g.layout.splines[ei].as_ref().expect("supplied spline");
        let mut pts = Vec::new();
        for bez in &spline.list {
            let mut i = 0;
            while i < bez.list.len() {
                pts.push(bez.list[i]);
                i += 3;
            }
        }
        pts
    }

    fn node_bb(g: &Graph, name: &str) -> ((f64, f64), (f64, f64)) {
        let id = (0..g.iter_nodes().count())
            .find(|&id| g.node_name(id) == name)
            .expect("node");
        g.layout.node_geom[id].expect("node geometry").bb
    }

    fn seg_hits_rect(a: Pt, b: Pt, r: (f64, f64, f64, f64)) -> bool {
        let (x0, y0, x1, y1) = r;
        if x1 <= x0 || y1 <= y0 {
            return false;
        }
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        let mut t0 = 0.0f64;
        let mut t1 = 1.0f64;
        let clip = |p: f64, q: f64, t0: &mut f64, t1: &mut f64| -> bool {
            if p == 0.0 {
                return q >= 0.0;
            }
            let t = q / p;
            if p < 0.0 {
                if t > *t1 {
                    return false;
                }
                if t > *t0 {
                    *t0 = t;
                }
            } else {
                if t < *t0 {
                    return false;
                }
                if t < *t1 {
                    *t1 = t;
                }
            }
            true
        };
        clip(-dx, a.0 - x0, &mut t0, &mut t1)
            && clip(dx, x1 - a.0, &mut t0, &mut t1)
            && clip(-dy, a.1 - y0, &mut t0, &mut t1)
            && clip(dy, y1 - a.1, &mut t0, &mut t1)
            && t0 <= t1
    }

    fn seg_hits_box(a: Pt, b: Pt, bb: ((f64, f64), (f64, f64))) -> bool {
        seg_hits_rect(
            a,
            b,
            (bb.0.0 + 1.0, bb.0.1 + 1.0, bb.1.0 - 1.0, bb.1.1 - 1.0),
        )
    }

    fn route_hits_box(pts: &[Pt], bb: ((f64, f64), (f64, f64))) -> bool {
        pts.windows(2).any(|w| seg_hits_box(w[0], w[1], bb))
    }

    #[test]
    fn grid_registry_and_options() {
        use drawing_ir::schema_gen;
        let alg = schema_gen::algorithm("grid").expect("grid registered");
        assert_eq!(alg.provider, "layout-structured");
        assert_eq!(alg.family, "grid");
        assert!(alg.provides.contains(&"grid"));
        assert_eq!(Engine::parse("grid").map(|e| e.name()), Some("grid"));
        let _ = failure("digraph G { a; b }");
    }

    #[test]
    fn grid_captions_reserve_clearance_and_place_labels() {
        let plain = run("digraph G { \"grid-rows\"=1; \"grid-columns\"=2; a; b }");
        let with_label = run(
            "digraph G { \"grid-rows\"=1; \"grid-columns\"=2; a; b; a -> b [label=\"a long caption\"] }",
        );
        let ca = centers(&plain);
        let cb = centers(&with_label);
        let plain_sep = ca["b"].0 - ca["a"].0;
        let cap_sep = cb["b"].0 - cb["a"].0;
        assert!(
            cap_sep > plain_sep + 1.0,
            "caption clearance should widen the gap: {plain_sep} vs {cap_sep}"
        );
        assert!(with_label.layout.edge_label_set[0]);
        let lp = with_label.layout.edge_label_pos[0].expect("label pos");
        assert!(lp.0.is_finite() && lp.1.is_finite());
        let bb_a = node_bb(&with_label, "a");
        let bb_b = node_bb(&with_label, "b");
        assert!(
            lp.0 > bb_a.1.0 && lp.0 < bb_b.0.0,
            "label sits between cells"
        );
        assert!(lp.1 > bb_a.0.1 && lp.1 < bb_a.1.1);
        let verts = spline_vertices(&with_label, 0);
        assert!(verts.len() >= 2);
        assert!(!route_hits_box(&verts, bb_a));
        assert!(!route_hits_box(&verts, bb_b));
        // Disabling captions keeps the base gap while still placing the label
        // at the route midpoint.
        let off = run(
            "digraph G { \"grid-rows\"=1; \"grid-columns\"=2; \"grid-captions\"=false; a; b; a -> b [label=\"a long caption\"] }",
        );
        let co = centers(&off);
        assert!((co["b"].0 - co["a"].0 - plain_sep).abs() < 1e-6);
        assert!(off.layout.edge_label_set[0]);
        let lo = off.layout.edge_label_pos[0].expect("label pos");
        assert!((lo.0 - (co["a"].0 + co["b"].0) / 2.0).abs() < 1e-4);
    }

    #[test]
    fn grid_cell_labels_reserve_margins_and_facing_gutters() {
        let base = run("digraph G { \"grid-rows\"=2; \"grid-columns\"=1; a; b; a -> b }");
        let with_bottom = run(
            "digraph G { \"grid-rows\"=2; \"grid-columns\"=1; a [xlabel=\"cell note\", \"cell-label-pos\"=\"bottom\"]; b }",
        );
        let c0 = centers(&base);
        let c1 = centers(&with_bottom);
        let pitch0 = c0["a"].1 - c0["b"].1;
        let pitch1 = c1["a"].1 - c1["b"].1;
        assert!(
            pitch1 > pitch0 + 5.0,
            "bottom cell label must reserve row height: {pitch0} vs {pitch1}"
        );
        // Auto face planning picks a face away from the edge: a's edge goes
        // downward so its label goes on top; b's edge arrives from above so
        // its label goes on the bottom.  The result equals explicit faces.
        let auto = run(
            "digraph G { \"grid-rows\"=2; \"grid-columns\"=1; a [xlabel=\"note\"]; b [xlabel=\"note\"]; a -> b }",
        );
        let explicit = run(
            "digraph G { \"grid-rows\"=2; \"grid-columns\"=1; a [xlabel=\"note\", \"cell-label-pos\"=\"top\"]; b [xlabel=\"note\", \"cell-label-pos\"=\"bottom\"]; a -> b }",
        );
        assert_eq!(centers(&auto), centers(&explicit));
        // Two facing side labels open the shared gutter.
        let one_side = run(
            "digraph G { \"grid-rows\"=1; \"grid-columns\"=2; a [xlabel=\"tag\", \"cell-label-pos\"=\"right\"]; b }",
        );
        let two_sides = run(
            "digraph G { \"grid-rows\"=1; \"grid-columns\"=2; a [xlabel=\"tag\", \"cell-label-pos\"=\"right\"]; b [xlabel=\"tag\", \"cell-label-pos\"=\"left\"] }",
        );
        let sep_one = centers(&one_side)["b"].0 - centers(&one_side)["a"].0;
        let sep_two = centers(&two_sides)["b"].0 - centers(&two_sides)["a"].0;
        assert!(sep_two > sep_one + 1.0, "{sep_one} vs {sep_two}");
        let bad = failure(
            "digraph G { \"grid-rows\"=1; a [xlabel=\"x\", \"cell-label-pos\"=\"diagonal\"] }",
        );
        assert!(bad.contains("invalid cell-label-pos"), "{bad}");
    }

    #[test]
    fn grid_cell_labels_disable_switch() {
        let on = run(
            "digraph G { \"grid-rows\"=2; \"grid-columns\"=1; a [xlabel=\"cell note\", \"cell-label-pos\"=\"bottom\"]; b }",
        );
        let off = run(
            "digraph G { \"grid-rows\"=2; \"grid-columns\"=1; \"grid-cell-labels\"=false; a [xlabel=\"cell note\", \"cell-label-pos\"=\"bottom\"]; b }",
        );
        let p_on = centers(&on)["a"].1 - centers(&on)["b"].1;
        let p_off = centers(&off)["a"].1 - centers(&off)["b"].1;
        assert!(p_on > p_off + 5.0);
    }

    #[test]
    fn grid_bar_routes_align_horizontal_to_single_column_bar() {
        let src = r#"digraph G {
            "grid-columns"=3;
            a; b; c; bar [height=2.8]; x; y; z;
            a -> bar -> x;
            b -> bar -> y;
            c -> bar -> z;
        }"#;
        let g = run(src);
        let c = centers(&g);
        assert!(c["bar"].0 > c["a"].0 && c["bar"].0 < c["x"].0, "{c:?}");
        for ei in 0..g.edges.len() {
            let verts = spline_vertices(&g, ei);
            assert!(verts.len() >= 2);
            let e = &g.edges[ei];
            let cell = if g.node_name(e.tail) == "bar" {
                g.node_name(e.head).to_string()
            } else {
                g.node_name(e.tail).to_string()
            };
            let cell_y = c[&cell].1;
            for p in &verts {
                assert!(
                    (p.1 - cell_y).abs() < 1e-4,
                    "edge {ei} should be horizontal at {cell} centre y={cell_y}: {verts:?}"
                );
            }
        }
    }

    #[test]
    fn grid_bar_routes_align_vertical_to_single_row_bar() {
        let src = r#"digraph G {
            "grid-rows"=2;
            bar [width=2.6];
            a; b;
            a -> bar;
            bar -> b;
        }"#;
        let g = run(src);
        let c = centers(&g);
        // Row-directed: bar is alone in row 0, a and b share row 1.
        assert!((c["a"].1 - c["b"].1).abs() < 1e-6);
        assert!(c["bar"].1 > c["a"].1);
        for ei in 0..g.edges.len() {
            let verts = spline_vertices(&g, ei);
            assert!(verts.len() >= 2);
            let e = &g.edges[ei];
            let cell = if g.node_name(e.tail) == "bar" {
                g.node_name(e.head).to_string()
            } else {
                g.node_name(e.tail).to_string()
            };
            let cell_x = c[&cell].0;
            for p in &verts {
                assert!(
                    (p.0 - cell_x).abs() < 1e-4,
                    "edge {ei} should be vertical at {cell} centre x={cell_x}: {verts:?}"
                );
            }
        }
    }

    #[test]
    fn grid_blocked_routes_avoid_intermediate_cells() {
        let src = r#"digraph G {
            "grid-rows"=3; "grid-columns"=3;
            a; b; c; d; e; f; g; h; i;
            a -> i;
        }"#;
        let g = run(src);
        let e_bb = node_bb(&g, "e");
        let verts = spline_vertices(&g, 0);
        assert!(
            verts.len() > 2,
            "blocked route should bend around e: {verts:?}"
        );
        assert!(!route_hits_box(&verts, e_bb), "route crosses e: {verts:?}");
        let straight = run(r#"digraph G {
            "grid-rows"=3; "grid-columns"=3;
            a; b; c; d; e; f; g; h; i;
            a -> i ["grid-route"=straight];
        }"#);
        let sv = spline_vertices(&straight, 0);
        assert_eq!(sv.len(), 2, "straight route keeps one segment");
        assert!(
            route_hits_box(&sv, node_bb(&straight, "e")),
            "straight route passes through the centre cell"
        );
        let off = run(r#"digraph G {
            "grid-rows"=3; "grid-columns"=3;
            "grid-blocked-routes"=false;
            a; b; c; d; e; f; g; h; i;
            a -> i;
        }"#);
        assert!(route_hits_box(
            &spline_vertices(&off, 0),
            node_bb(&off, "e")
        ));
        // grid-clearance widens the detour lanes around the blocking cell.
        let wide = run(r#"digraph G {
            "grid-rows"=3; "grid-columns"=3;
            "grid-clearance"=12;
            a; b; c; d; e; f; g; h; i;
            a -> i;
        }"#);
        let wv = spline_vertices(&wide, 0);
        let ebb = node_bb(&wide, "e");
        let (x0, y0) = (ebb.0.0 + 10.0, ebb.0.1 + 10.0);
        let (x1, y1) = (ebb.1.0 - 10.0, ebb.1.1 - 10.0);
        assert!(
            !wv.windows(2)
                .any(|w| seg_hits_rect(w[0], w[1], (x0, y0, x1, y1))),
            "clearance lanes should stay 12pt from e: {wv:?}"
        );
    }

    #[test]
    fn grid_parallel_edges_use_gridspacing_face() {
        let single = run(r#"digraph G {
            "grid-rows"=2; "grid-columns"=2;
            a; b; c; d;
            a -> c;
        }"#);
        let mut parallel =
            String::from("digraph G { \"grid-rows\"=2; \"grid-columns\"=2; a; b; c; d;");
        for _ in 0..5 {
            parallel.push_str(" a -> c;");
        }
        parallel.push('}');
        let g = run(&parallel);
        let sep_single = centers(&single)["b"].0 - centers(&single)["a"].0;
        let sep_parallel = centers(&g)["b"].0 - centers(&g)["a"].0;
        // Face(false, 5, 16, 0) = 80pt grows column 0 from 54pt to 80pt.
        assert!(
            (sep_parallel - sep_single - 13.0).abs() < 1e-3,
            "parallel face spacing: {sep_single} -> {sep_parallel}"
        );
        // Parallel lanes are distinct and attached to different positions.
        let mut ys = Vec::new();
        for ei in 0..5 {
            let verts = spline_vertices(&g, ei);
            ys.push((verts[0].0 * 1000.0).round() as i64);
        }
        ys.sort_unstable();
        ys.dedup();
        assert!(ys.len() >= 4, "parallel edges need distinct lanes: {ys:?}");
        // Horizontal parallel edges grow the row face: Face(true, 5, 16, 0) = 80.
        let base_h = run(r#"digraph G {
            "grid-rows"=2; "grid-columns"=2;
            a; b; c; d;
            a -> b;
        }"#);
        let mut hpar = String::from("digraph G { \"grid-rows\"=2; \"grid-columns\"=2; a; b; c; d;");
        for _ in 0..5 {
            hpar.push_str(" a -> b;");
        }
        hpar.push('}');
        let gh = run(&hpar);
        let sep_v0 = centers(&base_h)["a"].1 - centers(&base_h)["c"].1;
        let sep_v1 = centers(&gh)["a"].1 - centers(&gh)["c"].1;
        assert!(
            (sep_v1 - sep_v0 - 22.0).abs() < 1e-3,
            "horizontal face spacing: {sep_v0} -> {sep_v1}"
        );
    }

    #[test]
    fn grid_self_loop_and_touching_faces() {
        let g = run(r#"digraph G {
            "grid-rows"=1; "grid-columns"=2;
            a; b;
            a -> a [label="loop"];
            a -> b;
        }"#);
        let loop_v = spline_vertices(&g, 0);
        assert!(loop_v.len() >= 4);
        let bb_a = node_bb(&g, "a");
        assert!(loop_v.iter().any(|p| p.0 > bb_a.1.0 + 20.0));
        assert!(g.layout.edge_label_set[0]);
        let touch = run(r#"digraph G {
            "grid-rows"=1; "grid-columns"=2; gap=0;
            a; b;
            a -> b;
        }"#);
        let tv = spline_vertices(&touch, 0);
        assert!(tv.len() >= 2);
    }

    #[test]
    fn grid_nested_panel_clusters_and_hints() {
        let src = r#"digraph G {
            "grid-rows"=1; "grid-columns"=2;
            subgraph cluster_left {
                "grid-rows"=1; "grid-columns"=2;
                a1; a2; a1 -> a2;
            }
            subgraph cluster_right {
                "grid-rows"=1; "grid-columns"=2;
                b1; b2; b1 -> b2;
            }
            a1 -> b1 [label="cross"];
        }"#;
        let g = run(src);
        let c = centers(&g);
        assert!(c["a1"].0 < c["a2"].0);
        assert!(c["b1"].0 < c["b2"].0);
        assert!(c["a1"].0 < c["b1"].0);
        assert_eq!(g.layout.clusters.len(), 2, "cluster bboxes supplied");
        for cl in &g.layout.clusters {
            assert!(cl.bb.0.0.is_finite() && cl.bb.1.0.is_finite());
            assert!(cl.bb.1.0 > cl.bb.0.0 && cl.bb.1.1 > cl.bb.0.1);
        }
        // Cluster left bbox encloses a1 and a2.
        let left_ix = g
            .layout
            .cluster_paths
            .iter()
            .position(|p| p == &vec![0])
            .expect("left cluster path");
        let left = &g.layout.clusters[left_ix];
        for name in ["a1", "a2"] {
            let bb = node_bb(&g, name);
            assert!(left.bb.0.0 <= bb.0.0 + 1e-6 && left.bb.1.0 >= bb.1.0 - 1e-6);
            assert!(left.bb.0.1 <= bb.0.1 + 1e-6 && left.bb.1.1 >= bb.1.1 - 1e-6);
        }
        // Cross-panel edge routed and captioned.
        assert!(g.layout.splines[2].is_some());
        assert!(g.layout.edge_label_set[2]);
        // Proxy edge hint widens the root gap between the two panels.
        let no_hint = run(&src.replace(
            "\"grid-rows\"=1; \"grid-columns\"=2;",
            "\"grid-rows\"=1; \"grid-columns\"=2; \"grid-hints\"=false;",
        ));
        let sep_hint = centers(&g)["b1"].0 - centers(&g)["a2"].0;
        let sep_no = centers(&no_hint)["b1"].0 - centers(&no_hint)["a2"].0;
        assert!(
            sep_hint > sep_no + 1.0,
            "proxy edge caption clearance should widen panels: {sep_no} vs {sep_hint}"
        );
        // Rendering smoke test with supplied cluster geometry.
        let mut g2 = parse_dot(src).expect("parse");
        let job = gvc::Job {
            engine: Engine::Grid,
            format: gvc::Format::Svg,
            diagnostics: std::cell::RefCell::new(graphviz::layout::Diagnostics::default()),
            y_invert: false,
            subgraph_layouts: false,
        };
        job.layout(&mut g2).expect("layout via job");
        let mut out = Vec::new();
        job.render(&mut g2, &mut out).expect("render svg");
        let svg = String::from_utf8_lossy(&out);
        assert!(svg.contains("<svg"), "svg output expected");
    }

    #[test]
    fn grid_loop_gutters_and_mapped_track_refit() {
        let g = run(r#"digraph G {
            "grid-rows"=1; gap=10;
            a; b;
            a -> a [label="loop"];
        }"#);
        let abb = node_bb(&g, "a");
        let bbb = node_bb(&g, "b");
        assert!(
            bbb.0.0 - abb.1.0 >= 24.0 + 5.0 - 1e-6,
            "loop gutter widened the column gap: a={abb:?} b={bbb:?}"
        );
        let loop_pts = spline_vertices(&g, 0);
        assert!(!loop_pts.is_empty());
        assert!(
            loop_pts.iter().all(|p| p.0 <= bbb.0.0 - 4.0),
            "loop route stays outside neighbor: {loop_pts:?} b={bbb:?}"
        );
        assert!(
            !route_hits_box(&loop_pts, bbb),
            "loop route does not enter neighbor cell: {loop_pts:?}"
        );

        // Mapped grid: a self-loop in column 0 widens the tracked gap and the
        // spanning area in the next row refits against it.
        let mapped = run(r#"digraph G {
            "grid-map"="a b; c c";
            gap=10;
            a; b; c;
            a -> a;
        }"#);
        let mabb = node_bb(&mapped, "a");
        let mbbb = node_bb(&mapped, "b");
        assert!(
            mbbb.0.0 - mabb.1.0 >= 24.0 + 5.0 - 1e-6,
            "mapped loop gutter widens track gap: a={mabb:?} b={mbbb:?}"
        );
        let loop2 = spline_vertices(&mapped, 0);
        assert!(
            !route_hits_box(&loop2, mbbb),
            "mapped loop route clears neighbor: {loop2:?}"
        );
        let cbb = node_bb(&mapped, "c");
        for bb in [mabb, mbbb, cbb] {
            assert!(
                bb.0.0.is_finite()
                    && bb.0.1.is_finite()
                    && bb.1.0.is_finite()
                    && bb.1.1.is_finite(),
                "finite mapped geometry"
            );
        }
    }

    #[test]
    fn grid_is_deterministic_with_routes_and_captions() {
        let src = r#"digraph G {
            "grid-rows"=2; "grid-columns"=2;
            a; b; c; d;
            a -> d [label="diag"];
            b -> c;
            a -> b [label="top"];
            a -> a;
        }"#;
        let g1 = run(src);
        let g2 = run(src);
        assert_eq!(g1.layout.pos, g2.layout.pos);
        assert_eq!(g1.layout.edge_label_pos, g2.layout.edge_label_pos);
        assert_eq!(g1.layout.splines.len(), g2.layout.splines.len());
        for (a, b) in g1.layout.splines.iter().zip(&g2.layout.splines) {
            match (a, b) {
                (Some(sa), Some(sb)) => assert_eq!(sa.list[0].list, sb.list[0].list),
                (None, None) => {}
                _ => panic!("spline presence differs"),
            }
        }
    }
}
