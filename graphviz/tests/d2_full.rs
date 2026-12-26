//! Full-gap coverage for d2-family engines (grid, near, sequence/sequence2,
//! d2-ports, talapaint).  Every module is feature-gated so the file compiles
//! under any feature subset.
#![cfg(any(
    feature = "layout-structured",
    feature = "layout-near",
    feature = "layout-sequence2",
    feature = "layout-d2-ports"
))]
use graphviz::cgraph::model::Graph;
use graphviz::cgraph::parser::parse_dot;
use graphviz::gvc::{self, Engine};

type Pt = (f64, f64);

#[cfg(any(feature = "layout-structured", feature = "layout-near"))]
fn centers(g: &Graph) -> std::collections::BTreeMap<String, Pt> {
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

#[cfg(feature = "layout-structured")]
mod grid {
    use super::*;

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

    fn node_bb(g: &Graph, name: &str) -> (Pt, Pt) {
        let id = (0..g.iter_nodes().count())
            .find(|&id| g.node_name(id) == name)
            .expect("node");
        g.layout.node_geom[id].expect("node geometry").bb
    }

    #[test]
    fn grid_map_spanning_areas_and_mapped_bar_alignment() {
        let g = run(r#"digraph G {
            "grid-map"="a a b; _ c d";
            a; b; c; d;
            a -> c;
        }"#);
        let c = centers(&g);
        assert!(c["a"].0 < c["b"].0, "a left of b: {:?}", c);
        assert!(c["a"].1 > c["c"].1, "row 0 above row 1: {:?}", c);
        assert!(c["c"].0 < c["d"].0, "c left of d: {:?}", c);
        // a spans two columns and c sits below its right span; mapped bar
        // alignment puts the wire on the natural-box overlap midpoint.
        let verts = spline_vertices(&g, 0);
        assert!(verts.len() >= 2);
        for p in &verts {
            assert!(
                (p.0 - verts[0].0).abs() < 1e-4,
                "vertical mapped bar: {verts:?}"
            );
        }
        let msg = failure(r#"digraph G { "grid-map"="a zz"; a; b }"#);
        assert!(msg.contains("unknown child") && msg.contains("zz"), "{msg}");
        let msg = failure(r#"digraph G { "grid-map"="a a; b a"; a; b }"#);
        assert!(
            msg.contains("rectangle") || msg.contains("no area"),
            "{msg}"
        );
    }

    #[test]
    fn grid_dynamic_auto_cell_label_faces_horizontal_edges() {
        let plain = run(r#"digraph G { "grid-rows"=1; a -> b }"#);
        let auto = run(r#"digraph G {
            "grid-rows"=1;
            a [xlabel="wide label"];
            a -> b;
        }"#);
        let right = run(r#"digraph G {
            "grid-rows"=1;
            a [xlabel="wide label", "cell-label-pos"="right"];
            a -> b;
        }"#);
        let dist = |g: &Graph| {
            let c = centers(g);
            (c["b"].0 - c["a"].0).abs()
        };
        let d_plain = dist(&plain);
        let d_auto = dist(&auto);
        let d_right = dist(&right);
        // Auto facing avoids the neighbor (label on the left), which reserves
        // a left gutter; an explicit right label widens the cell to the right.
        assert!(
            (d_auto - d_plain).abs() < 1e-3,
            "auto left margin keeps relative centers: {d_auto} vs {d_plain}"
        );
        assert!(
            d_right > d_auto + 1.0,
            "explicit right margin increases spacing: {d_right} vs {d_auto}"
        );
    }

    #[test]
    fn grid_detour_scales_beyond_legacy_obstacle_and_line_caps() {
        let mut src = String::from("digraph G { \"grid-rows\"=6; \"grid-columns\"=6;");
        for r in 0..6 {
            for c in 0..6 {
                src.push_str(&format!(" n{r}{c};"));
            }
        }
        src.push_str(" n00 -> n55 }");
        let g = run(&src);
        let verts = spline_vertices(&g, 0);
        assert!(verts.len() > 2, "route should detour: {verts:?}");
        for i in 0..6 {
            for j in 0..6 {
                if (i == 0 && j == 0) || (i == 5 && j == 5) {
                    continue;
                }
                let bb = node_bb(&g, &format!("n{i}{j}"));
                for seg in verts.windows(2) {
                    let (a, b) = (seg[0], seg[1]);
                    let hits = if (a.0 - b.0).abs() < 1e-6 {
                        let x = a.0;
                        let (lo, hi) = (a.1.min(b.1), a.1.max(b.1));
                        x > bb.0.0 + 0.5
                            && x < bb.1.0 - 0.5
                            && hi > bb.0.1 + 0.5
                            && lo < bb.1.1 - 0.5
                    } else {
                        let y = a.1;
                        let (lo, hi) = (a.0.min(b.0), a.0.max(b.0));
                        y > bb.0.1 + 0.5
                            && y < bb.1.1 - 0.5
                            && hi > bb.0.0 + 0.5
                            && lo < bb.1.0 - 0.5
                    };
                    assert!(!hits, "detour crosses n{i}{j}: {verts:?}");
                }
            }
        }
    }

    #[test]
    fn grid_caption_global_avoidance_separates_crossing_captions() {
        let g = run(r#"digraph G {
            "grid-rows"=2; "grid-columns"=2;
            a; b; c; d;
            a -> d [label="long caption one"];
            b -> c [label="long caption two"];
        }"#);
        let p0 = g.layout.edge_label_pos[0].expect("caption 0");
        let p1 = g.layout.edge_label_pos[1].expect("caption 1");
        assert!(p0.0.is_finite() && p1.0.is_finite());
        assert!(
            (p0.0 - p1.0).abs() > 1.0 || (p0.1 - p1.1).abs() > 1.0,
            "crossing captions should not coincide: {p0:?} {p1:?}"
        );
        let g2 = run(r#"digraph G {
            "grid-rows"=2; "grid-columns"=2;
            a; b; c; d;
            a -> d [label="long caption one"];
            b -> c [label="long caption two"];
        }"#);
        assert_eq!(g.layout.edge_label_pos, g2.layout.edge_label_pos);
    }

    #[test]
    fn grid_cluster_boundary_crossings_and_container_endpoint() {
        let src = r#"digraph G {
            "grid-rows"=1; "grid-columns"=2;
            subgraph cluster_left {
                "grid-rows"=1; "grid-columns"=2;
                l1; l2; l1 -> l2;
            }
            subgraph cluster_right {
                "grid-rows"=1; "grid-columns"=2;
                r1; r2; r1 -> r2;
            }
            l1 -> r1 [label="cross"];
        }"#;
        let g = run(src);
        let left = g
            .layout
            .cluster_paths
            .iter()
            .position(|p| p == &vec![0])
            .or_else(|| {
                g.layout
                    .cluster_paths
                    .iter()
                    .position(|p| g.subgraph(p).name() == "cluster_left")
            })
            .expect("left cluster");
        let right = g
            .layout
            .cluster_paths
            .iter()
            .position(|p| g.subgraph(p).name() == "cluster_right")
            .expect("right cluster");
        let lb = g.layout.clusters[left].bb;
        let rb = g.layout.clusters[right].bb;
        let on_boundary = |p: Pt, bb: (Pt, Pt)| {
            let eps = 0.25;
            let in_x = p.0 >= bb.0.0 - eps && p.0 <= bb.1.0 + eps;
            let in_y = p.1 >= bb.0.1 - eps && p.1 <= bb.1.1 + eps;
            let on_x = (p.0 - bb.0.0).abs() < eps || (p.0 - bb.1.0).abs() < eps;
            let on_y = (p.1 - bb.0.1).abs() < eps || (p.1 - bb.1.1).abs() < eps;
            in_x && in_y && (on_x || on_y)
        };
        let verts = spline_vertices(&g, 2);
        assert!(
            verts.iter().any(|&p| on_boundary(p, lb)),
            "route crosses left panel boundary: {verts:?} {lb:?}"
        );
        assert!(
            verts.iter().any(|&p| on_boundary(p, rb)),
            "route crosses right panel boundary: {verts:?} {rb:?}"
        );

        let src2 = r#"digraph G {
            "grid-rows"=1; "grid-columns"=2;
            subgraph cluster_a {
                "grid-rows"=1; "grid-columns"=2;
                a1; a2; a1 -> a2;
            }
            x; y;
            x -> y ["head-cluster"="cluster_a"];
        }"#;
        let g = run(src2);
        let ca = g
            .layout
            .cluster_paths
            .iter()
            .position(|p| g.subgraph(p).name() == "cluster_a")
            .expect("cluster_a");
        let bb = g.layout.clusters[ca].bb;
        let verts = spline_vertices(&g, 1);
        let last = *verts.last().expect("route");
        assert!(
            on_boundary(last, bb),
            "container endpoint on border: {last:?} {bb:?}"
        );
        for seg in verts.windows(2) {
            assert!(
                (seg[0].0 - seg[1].0).abs() < 1e-6 || (seg[0].1 - seg[1].1).abs() < 1e-6,
                "orthogonal: {verts:?}"
            );
        }
        let msg = failure(
            r#"digraph G {
            "grid-rows"=1; "grid-columns"=2; a; b;
            a -> b ["head-cluster"="missing"];
        }"#,
        );
        assert!(
            msg.contains("missing") && msg.to_lowercase().contains("unknown"),
            "{msg}"
        );
    }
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
    fn near_mixed_explicit_positions_and_fallback() {
        let g = run(r#"digraph G {
            a [pos="10,20", width=1, height=0.5];
            c [pos="100,0", width=1, height=0.5];
            b [width=1, height=0.5];
            t [near="top-center", width=1, height=0.5];
        }"#);
        let c = centers(&g);
        assert!((c["c"].0 - c["a"].0 - 90.0).abs() < 1e-6, "{:?}", c);
        assert!((c["c"].1 - c["a"].1 + 20.0).abs() < 1e-6, "{:?}", c);
        assert!(
            c["b"].0 > c["c"].0 + 10.0,
            "unpositioned falls right: {:?}",
            c
        );
        assert!(c["t"].1 > c["a"].1, "top-center near above base: {:?}", c);
        let g2 = run(r#"digraph G {
            a [pos="10,20", width=1, height=0.5];
            c [pos="100,0", width=1, height=0.5];
            b [width=1, height=0.5];
            t [near="top-center", width=1, height=0.5];
        }"#);
        assert_eq!(g.layout.pos, g2.layout.pos);
    }

    #[test]
    fn near_continuity_pin_and_icon_footprints() {
        let g = run(r#"digraph G {
            "near-continuity"="true";
            a ["tala-prev-pos"="0,0", width=1, height=0.5];
            b ["tala-prev-pos"="100,0", width=1, height=0.5];
            p [pos="50,100", near="bottom-center", "near-pin"="true", width=1, height=0.5];
        }"#);
        let c = centers(&g);
        assert!((c["b"].0 - c["a"].0 - 100.0).abs() < 1e-6, "{:?}", c);
        assert!(
            (c["p"].0 - (c["a"].0 + c["b"].0) / 2.0).abs() < 1e-4,
            "pinned near keeps pos: {:?}",
            c
        );
        assert!((c["p"].1 - c["a"].1 - 100.0).abs() < 1e-4, "{:?}", c);

        let plain = run(r#"digraph G {
            a [pos="0,0", width=1, height=0.5];
            b [pos="100,0", width=1, height=0.5];
            t [near="top-left", width=1, height=0.5];
        }"#);
        let icon = run(r#"digraph G {
            a [pos="0,0", width=1, height=0.5];
            b [pos="100,0", width=1, height=0.5];
            t [near="top-left", width=1, height=0.5, icon="x.png", "icon-width"="120", "icon-height"="120"];
        }"#);
        let (cp, ci) = (centers(&plain), centers(&icon));
        let rel_p = (cp["t"].0 - cp["a"].0, cp["t"].1 - cp["a"].1);
        let rel_i = (ci["t"].0 - ci["a"].0, ci["t"].1 - ci["a"].1);
        assert!(
            rel_i.0 < rel_p.0 - 10.0,
            "icon widens near footprint: {rel_p:?} vs {rel_i:?}"
        );
        assert!(
            rel_i.1 > rel_p.1 + 10.0,
            "icon grows near footprint: {rel_p:?} vs {rel_i:?}"
        );
    }

    #[test]
    fn near_cluster_group_moves_members_and_hint_footprint() {
        let plain = run(r#"digraph G {
            a [pos="0,0", width=1, height=0.5];
            b [pos="200,0", width=1, height=0.5];
            subgraph cluster_near {
                near="top-left";
                m1 [pos="0,100", width=1, height=0.5];
                m2 [pos="80,100", width=1, height=0.5];
            }
        }"#);
        let c = centers(&plain);
        // Cluster members are placed as a unit at the top-left, keeping their
        // internal relative offset and not defining the main graph bounds.
        assert!(c["m1"].0 < c["a"].0, "cluster near goes left: {c:?}");
        assert!(c["m1"].1 > c["a"].1, "cluster near goes up: {c:?}");
        assert!(
            (c["m2"].0 - c["m1"].0 - 80.0).abs() < 1.0,
            "cluster members keep relative offset: {c:?}"
        );
        assert!(
            (c["m2"].1 - c["m1"].1).abs() < 1e-6,
            "cluster members share row: {c:?}"
        );

        let hinted = run(r#"digraph G {
            a [pos="0,0", width=1, height=0.5];
            b [pos="200,0", width=1, height=0.5];
            subgraph cluster_near {
                near="top-left";
                "tala-hint-width"=320;
                "tala-hint-height"=140;
                m1 [pos="0,100", width=1, height=0.5];
                m2 [pos="80,100", width=1, height=0.5];
            }
        }"#);
        let h = centers(&hinted);
        let c_sep_x = c["a"].0 - c["m1"].0;
        let h_sep_x = h["a"].0 - h["m1"].0;
        let c_sep_y = c["m1"].1 - c["a"].1;
        let h_sep_y = h["m1"].1 - h["a"].1;
        assert!(
            h_sep_x > c_sep_x + 100.0,
            "hint width expands the near footprint: {h_sep_x} vs {c_sep_x}"
        );
        assert!(
            h_sep_y > c_sep_y + 50.0,
            "hint height expands the near footprint: {h_sep_y} vs {c_sep_y}"
        );
    }

    #[test]
    fn near_container_host_moves_members_as_one_footprint() {
        let alone = run(r#"digraph G {
            a [pos="0,0", width=1, height=0.5];
            b [pos="200,0", width=1, height=0.5];
            c [near="top-right", width=1, height=0.5];
        }"#);
        let with_members = run(r#"digraph G {
            a [pos="0,0", width=1, height=0.5];
            b [pos="200,0", width=1, height=0.5];
            c [near="top-right", width=1, height=0.5];
            m1 [container="c", width=1, height=0.5];
            m2 [container="c", width=1, height=0.5];
        }"#);
        let ca = centers(&alone);
        let cm = centers(&with_members);
        assert!(
            cm["c"].0 > ca["c"].0 + 10.0 || cm["c"].1 > ca["c"].1 + 10.0,
            "container footprint grows the near unit: {:?} vs {:?}",
            ca["c"],
            cm["c"]
        );
        assert!(
            (cm["m1"].0 - cm["c"].0).abs() < 1.0,
            "members stay under host center: {:?}",
            cm
        );
        assert!(cm["m1"].1 < cm["c"].1, "m1 below container host: {cm:?}");
        assert!(cm["m2"].1 < cm["m1"].1, "m2 stacks below m1: {cm:?}");
    }
}

#[cfg(feature = "layout-structured")]
mod sequence {
    use super::*;

    fn run(source: &str) -> Graph {
        let mut g = parse_dot(source).expect("parse");
        gvc::layout(&mut g, Engine::Sequence).expect("sequence layout");
        g
    }

    fn node_attr(g: &Graph, name: &str, attr: &str) -> String {
        let (id, _) = g
            .iter_nodes()
            .find(|(id, _)| g.node_name(*id) == name)
            .expect("node");
        g.node(id).attrs.get(attr).unwrap_or("").to_string()
    }

    fn edge_attr(g: &Graph, ei: usize, attr: &str) -> String {
        g.edges[ei].attrs.get(attr).unwrap_or("").to_string()
    }

    #[test]
    fn sequence_source_line_order_wrap_and_icons() {
        let g = run(r#"digraph S {
            "sequence-wrap-width"="70";
            b ["sequence-role"="actor", "source-line"="2"];
            a ["sequence-role"="actor", "source-line"="1", icon="x.png", "icon-width"="32", "icon-height"="32"];
            b -> a [label="late message label", "source-line"="2"];
            a -> b [label="early message label", "source-line"="1"];
            n ["sequence-role"="note", "sequence-actor"="a", label="a long note text", "wrap"="true", "wrap-width"="70"];
        }"#);
        let c = centers(&g);
        assert!(c["a"].0 < c["b"].0, "source-line orders actors: {:?}", c);
        let y0: f64 = edge_attr(&g, 0, "sequence-dispatch-y")
            .parse()
            .unwrap_or(0.0);
        let y1: f64 = edge_attr(&g, 1, "sequence-dispatch-y")
            .parse()
            .unwrap_or(0.0);
        assert!(y1 > y0, "source-line orders messages: {y0} vs {y1}");
        assert!(edge_attr(&g, 0, "sequence-wrapped-label").contains("\\n"));
        assert!(
            edge_attr(&g, 0, "sequence-label-lines")
                .parse::<usize>()
                .unwrap()
                > 1
        );
        assert_eq!(node_attr(&g, "a", "sequence-icon-reserved"), "true");
        assert!(
            node_attr(&g, "a", "sequence-icon-width")
                .parse::<f64>()
                .unwrap()
                >= 32.0
        );
        assert!(node_attr(&g, "n", "sequence-wrapped-label").contains("\\n"));
        assert!(
            node_attr(&g, "n", "sequence-label-lines")
                .parse::<usize>()
                .unwrap()
                > 1
        );
    }

    #[test]
    fn sequence_caption_nodes_measure_and_synthetic_lifelines() {
        let g = run(r#"digraph S {
            a; b; c;
            a -> b [label="m1", "source-line"="1"];
            b -> c [label="m2", "source-line"="2"];
            cap ["sequence-role"="caption", label="phase one caption", "sequence-lanes"="a,c", "sequence-row"="0"];
        }"#);
        assert_eq!(node_attr(&g, "cap", "sequence-role-resolved"), "caption");
        let cw: f64 = node_attr(&g, "cap", "sequence-caption-width")
            .parse()
            .unwrap();
        let ch: f64 = node_attr(&g, "cap", "sequence-caption-height")
            .parse()
            .unwrap();
        assert!(
            cw >= 80.0 && ch >= 20.0,
            "measured caption metrics: {cw} x {ch}"
        );
        let cap_id = g
            .iter_nodes()
            .find(|(id, _)| g.node_name(*id) == "cap")
            .unwrap()
            .0;
        let cap_pos = g.layout.pos[cap_id].expect("caption placed");
        assert!(cap_pos.0.is_finite() && cap_pos.1.is_finite());
        let a_pos = g.layout.pos[g
            .iter_nodes()
            .find(|(id, _)| g.node_name(*id) == "a")
            .unwrap()
            .0]
            .unwrap();
        let b_pos = g.layout.pos[g
            .iter_nodes()
            .find(|(id, _)| g.node_name(*id) == "b")
            .unwrap()
            .0]
            .unwrap();
        let c_pos = g.layout.pos[g
            .iter_nodes()
            .find(|(id, _)| g.node_name(*id) == "c")
            .unwrap()
            .0]
            .unwrap();
        // Caption spans a..c, so its center aligns with the middle lane.
        let span_mid = (a_pos.0 + c_pos.0) / 2.0;
        assert!(
            (cap_pos.0 - span_mid).abs() < 1.0,
            "caption centered over lane span: {cap_pos:?} vs mid {span_mid}"
        );
        // Caption sits above the first message row in graphviz's y-up frame.
        let first_route = g.layout.splines[0].as_ref().expect("message spline");
        let msg_y = first_route.list[0].list[0].1;
        assert!(
            cap_pos.1 > msg_y,
            "caption above message timeline: {:?} vs {msg_y}",
            cap_pos
        );
        // Synthetic lifeline edges: one per actor, vertical, dir=none.
        let lifelines: Vec<usize> = (0..g.edges.len())
            .filter(|&ei| g.edges[ei].attrs.get("sequence-lifeline") == Some("true"))
            .collect();
        assert_eq!(lifelines.len(), 3, "one synthetic lifeline per actor");
        for &ei in &lifelines {
            let actor = g.edges[ei]
                .attrs
                .get("sequence-lifeline-actor")
                .unwrap_or("");
            assert!(!actor.is_empty());
            assert_eq!(g.edges[ei].attrs.get("dir"), Some("none"));
            let spline = g.layout.splines[ei].as_ref().expect("lifeline spline");
            let list = &spline.list[0].list;
            let first = list[0];
            let last = *list.last().unwrap();
            assert!(
                (first.0 - last.0).abs() < 1e-6,
                "lifeline vertical: {first:?} {last:?}"
            );
            assert!(
                first.1 > last.1,
                "lifeline descends in gv frame: {first:?} {last:?}"
            );
        }
        assert!(b_pos.0 > a_pos.0);
    }

    #[test]
    fn sequence_group_bounds_include_caption_nodes() {
        let g = run(r#"digraph S {
            subgraph cluster_phase {
                label="Phase";
                a; b; c;
                cap ["sequence-role"="caption", label="wide group caption", "sequence-lanes"="a,c"];
                a -> b [label="m1", "source-line"="1"];
                b -> c [label="m2", "source-line"="2"];
            }
        }"#);
        let ix = g
            .layout
            .cluster_paths
            .iter()
            .position(|p| g.subgraph(p).name() == "cluster_phase")
            .expect("cluster_phase");
        let bb = g.layout.clusters[ix].bb;
        let cw: f64 = node_attr(&g, "cap", "sequence-caption-width")
            .parse()
            .unwrap();
        let ch: f64 = node_attr(&g, "cap", "sequence-caption-height")
            .parse()
            .unwrap();
        let cap_id = g
            .iter_nodes()
            .find(|(id, _)| g.node_name(*id) == "cap")
            .unwrap()
            .0;
        let cp = g.layout.pos[cap_id].expect("caption placed");
        let (cx0, cx1) = (cp.0 - cw / 2.0, cp.0 + cw / 2.0);
        let (cy0, cy1) = (cp.1 - ch / 2.0, cp.1 + ch / 2.0);
        assert!(
            bb.0.0 <= cx0 + 1.0 && bb.1.0 >= cx1 - 1.0,
            "group contains caption width: bb={bb:?} cap=[{cx0},{cx1}]"
        );
        assert!(
            bb.0.1 <= cy0 + 1.0 && bb.1.1 >= cy1 - 1.0,
            "group contains caption height: bb={bb:?} cap=[{cy0},{cy1}]"
        );
    }
}

#[cfg(feature = "layout-sequence2")]
mod sequence2 {
    use super::*;

    fn run(source: &str) -> Graph {
        let mut g = parse_dot(source).expect("parse");
        gvc::layout(&mut g, Engine::Sequence2).expect("sequence2 layout");
        g
    }

    fn node_id(g: &Graph, name: &str) -> usize {
        g.iter_nodes()
            .find_map(|(id, _)| (g.node_name(id) == name).then_some(id))
            .expect("node")
    }

    fn node_attr(g: &Graph, name: &str, attr: &str) -> String {
        let id = node_id(g, name);
        g.node(id).attrs.get(attr).unwrap_or("").to_string()
    }

    fn edge_attr(g: &Graph, ei: usize, attr: &str) -> String {
        g.edges[ei].attrs.get(attr).unwrap_or("").to_string()
    }

    #[test]
    fn sequence2_order_wrap_icon_and_style_publish() {
        let g = run(r#"digraph S {
            "sequence-wrap-width"="70";
            b ["sequence-role"="actor", "source-line"="2"];
            a ["sequence-role"="actor", "source-line"="1", icon="x.png", "icon-width"="32", "icon-height"="32", style="filled"];
            b -> a [label="late wrapped message text", "source-line"="2", "z-index"="5", style="dashed"];
            a -> b [label="early wrapped message text", "source-line"="1"];
        }"#);
        let a = g.layout.pos[node_id(&g, "a")].expect("a");
        let b = g.layout.pos[node_id(&g, "b")].expect("b");
        assert!(a.0 < b.0, "source-line orders lanes: {a:?} {b:?}");
        let y0: f64 = edge_attr(&g, 0, "sequence-dispatch-y")
            .parse()
            .unwrap_or(0.0);
        let y1: f64 = edge_attr(&g, 1, "sequence-dispatch-y")
            .parse()
            .unwrap_or(0.0);
        assert!(y1 > y0, "source-line orders messages: {y0} vs {y1}");
        assert!(edge_attr(&g, 0, "sequence-wrapped-label").contains("\\n"));
        assert!(
            edge_attr(&g, 0, "sequence-label-lines")
                .parse::<usize>()
                .unwrap()
                > 1
        );
        assert_eq!(edge_attr(&g, 0, "sequence-z-index"), "5");
        assert_eq!(edge_attr(&g, 0, "sequence-style"), "dashed");
        assert_eq!(node_attr(&g, "a", "sequence-style"), "filled");
        assert_eq!(node_attr(&g, "a", "sequence-icon-reserved"), "true");
    }

    #[test]
    fn sequence2_frames_checkpoints_groups_branch_activation() {
        let g = run(r#"digraph S {
            a ["sequence-role"="actor", "sequence-group"="team"];
            b ["sequence-role"="actor", "sequence-group"="team"];
            c ["sequence-role"="actor", "sequence-branch"="true", "sequence-start-row"="0", "sequence-end-row"="2"];
            cp ["sequence-role"="checkpoint", "sequence-actor"="a", "sequence-row"="0"];
            a -> b [label="frame", "sequence-kind"="frame", "sequence-start-row"="0", "sequence-end-row"="1"];
            a -> b [label="act", "sequence-activation"="true", "sequence-activation-width"="16"];
            b -> c [label="msg"];
            a -> c [label="b1", "sequence-kind"="branch", "sequence-start-row"="0", "sequence-end-row"="1"];
        }"#);
        assert_eq!(edge_attr(&g, 0, "sequence-frame"), "true");
        assert!(
            edge_attr(&g, 0, "sequence-frame-x0")
                .parse::<f64>()
                .unwrap()
                < edge_attr(&g, 0, "sequence-frame-x1")
                    .parse::<f64>()
                    .unwrap()
        );
        assert_eq!(edge_attr(&g, 1, "sequence-activation"), "true");
        let x0: f64 = edge_attr(&g, 1, "sequence-span-x0").parse().unwrap();
        let x1: f64 = edge_attr(&g, 1, "sequence-span-x1").parse().unwrap();
        assert!(
            (x1 - x0 - 16.0).abs() < 1e-3,
            "exact activation width: {x0} {x1}"
        );
        assert_eq!(edge_attr(&g, 3, "sequence-branch"), "true");
        assert_eq!(node_attr(&g, "c", "sequence-branch-lifetime"), "true");
        assert!(
            node_attr(&g, "c", "sequence-branch-life-x")
                .parse::<f64>()
                .is_ok()
        );
        assert_eq!(node_attr(&g, "cp", "sequence-role-resolved"), "checkpoint");
        assert!(
            node_attr(&g, "cp", "sequence-checkpoint-x")
                .parse::<f64>()
                .is_ok()
        );
        assert!(
            g.layout.pos[node_id(&g, "cp")].is_some_and(|p| p.0.is_finite() && p.1.is_finite())
        );
        assert_eq!(node_attr(&g, "a", "sequence-group"), "team");
        assert!(
            node_attr(&g, "a", "sequence-group-x0")
                .parse::<f64>()
                .unwrap()
                < node_attr(&g, "a", "sequence-group-x1")
                    .parse::<f64>()
                    .unwrap()
        );
        let groups = g
            .attr(
                &[],
                graphviz::cgraph::model::AttrCat::Graph,
                "sequence-groups",
            )
            .unwrap_or("");
        assert!(groups.contains("team"), "{groups}");
    }

    #[test]
    fn sequence2_pipeline_caption_packing_separates_labels() {
        let g = run(r#"digraph S {
            a; b;
            a -> b [label="long caption one", "sequence-row"="0"];
            a -> b [label="long caption two", "sequence-row"="0"];
            a -> b [label="long caption three", "sequence-row"="0"];
            a -> b [label="long caption four", "sequence-row"="0"];
        }"#);
        let mut pts: Vec<Pt> = Vec::new();
        for ei in 0..4 {
            assert!(g.layout.edge_label_set[ei]);
            let p = g.layout.edge_label_pos[ei].expect("caption");
            assert!(p.0.is_finite() && p.1.is_finite());
            for q in &pts {
                assert!(
                    (p.0 - q.0).abs() > 0.5 || (p.1 - q.1).abs() > 0.5,
                    "captions packed apart: {pts:?} vs {p:?}"
                );
            }
            pts.push(p);
        }
    }

    #[test]
    fn sequence2_frame_nesting_insets_z_index_and_activation_clearance() {
        let src = r#"digraph S {
            a; b; c;
            a -> b [label="outer frame", "sequence-kind"="frame", "sequence-start-row"="0", "sequence-end-row"="1"];
            a -> b [label="inner frame", "sequence-kind"="frame", "sequence-start-row"="0", "sequence-end-row"="1", "z-index"="9"];
            a -> b [label="act", "sequence-activation"="true", "sequence-activation-width"="12"];
            sp ["sequence-role"="span", "sequence-actor"="a", "sequence-start"="0", "sequence-end"="1", label="bar", labelposition="outside-top"];
            nt ["sequence-role"="note", label="note"];
        }"#;
        let g = run(src);
        let x0 = |ei: usize| {
            edge_attr(&g, ei, "sequence-frame-x0")
                .parse::<f64>()
                .unwrap()
        };
        let x1 = |ei: usize| {
            edge_attr(&g, ei, "sequence-frame-x1")
                .parse::<f64>()
                .unwrap()
        };
        let y0 = |ei: usize| {
            edge_attr(&g, ei, "sequence-frame-y0")
                .parse::<f64>()
                .unwrap()
        };
        let y1 = |ei: usize| {
            edge_attr(&g, ei, "sequence-frame-y1")
                .parse::<f64>()
                .unwrap()
        };
        // Outer frame contains the inner frame and extends on every side.
        assert!(
            x0(0) < x0(1) && x1(0) > x1(1),
            "nested frame x: {} {} vs {} {}",
            x0(0),
            x1(0),
            x0(1),
            x1(1)
        );
        assert!(
            y0(0) < y0(1) && y1(0) > y1(1),
            "nested frame y: {} {} vs {} {}",
            y0(0),
            y1(0),
            y0(1),
            y1(1)
        );
        assert_eq!(edge_attr(&g, 0, "sequence-frame-nesting"), "1");
        assert_eq!(edge_attr(&g, 1, "sequence-frame-nesting"), "0");
        let inset0: f64 = edge_attr(&g, 0, "sequence-frame-inset").parse().unwrap();
        assert!(inset0 > 10.0, "title band inset reserved: {inset0}");
        let lx: f64 = edge_attr(&g, 0, "sequence-frame-label-x").parse().unwrap();
        let ly: f64 = edge_attr(&g, 0, "sequence-frame-label-y").parse().unwrap();
        let ly_inner: f64 = edge_attr(&g, 1, "sequence-frame-label-y").parse().unwrap();
        assert!(lx > x0(0) && lx < x1(0), "frame label inside x: {lx}");
        assert!(ly > y0(0) && ly < y1(0), "frame label inside y: {ly}");
        assert!(
            ly > (y0(0) + y1(0)) / 2.0,
            "title band sits at the top: {ly} in {}..{}",
            y0(0),
            y1(0)
        );
        assert!(
            ly > ly_inner,
            "outer frame title sits above nested frame: {ly} vs {ly_inner}"
        );

        // Default z-index layering with authored override preserved.
        assert_eq!(node_attr(&g, "a", "sequence-z-index"), "3");
        assert_eq!(node_attr(&g, "sp", "sequence-z-index"), "3");
        assert_eq!(node_attr(&g, "nt", "sequence-z-index"), "6");
        assert_eq!(edge_attr(&g, 0, "sequence-z-index"), "2");
        assert_eq!(edge_attr(&g, 1, "sequence-z-index"), "9");
        assert_eq!(edge_attr(&g, 2, "sequence-z-index"), "5");

        // Activation span label insets grow the bar beyond the plain case.
        let plain = run(r#"digraph S {
            a; b;
            a -> b ["sequence-row"="0"];
            sp ["sequence-role"="span", "sequence-actor"="a", "sequence-start"="0", "sequence-end"="1"];
        }"#);
        let span_h = |gr: &Graph| -> f64 {
            let y0: f64 = node_attr(gr, "sp", "sequence-span-y0").parse().unwrap();
            let y1: f64 = node_attr(gr, "sp", "sequence-span-y1").parse().unwrap();
            (y1 - y0).abs()
        };
        assert!(
            span_h(&g) > span_h(&plain) + 10.0,
            "activation label inset adds clearance: {} vs {}",
            span_h(&g),
            span_h(&plain)
        );
    }
}

#[cfg(feature = "layout-d2-ports")]
mod ports {
    use super::*;

    fn run(source: &str) -> Graph {
        let mut g = parse_dot(source).expect("parse");
        gvc::layout(&mut g, Engine::D2Ports).expect("d2-ports layout");
        g
    }

    fn node_id(g: &Graph, name: &str) -> usize {
        g.iter_nodes()
            .find_map(|(id, _)| (g.node_name(id) == name).then_some(id))
            .expect("node")
    }

    fn node_bb(g: &Graph, name: &str) -> (Pt, Pt) {
        let id = node_id(g, name);
        g.layout.node_geom[id].expect("node geometry").bb
    }

    fn node_attr(g: &Graph, name: &str, attr: &str) -> String {
        let id = node_id(g, name);
        g.node(id).attrs.get(attr).unwrap_or("").to_string()
    }

    fn edge_attr(g: &Graph, ei: usize, attr: &str) -> String {
        g.edges[ei].attrs.get(attr).unwrap_or("").to_string()
    }

    fn route_vertices(g: &Graph, ei: usize) -> Vec<Pt> {
        let spline = g.layout.splines[ei].as_ref().expect("supplied spline");
        let mut pts = Vec::new();
        for bez in &spline.list {
            let mut i = 0;
            while i < bez.list.len() {
                let p = bez.list[i];
                if pts.last().is_none_or(|last: &Pt| {
                    (last.0 - p.0).abs() > 1e-6 || (last.1 - p.1).abs() > 1e-6
                }) {
                    pts.push(p);
                }
                i += 3;
            }
            if let Some(&last) = bez.list.last()
                && pts
                    .last()
                    .is_none_or(|p: &Pt| (p.0 - last.0).abs() > 1e-6 || (p.1 - last.1).abs() > 1e-6)
            {
                pts.push(last);
            }
        }
        pts
    }

    #[test]
    fn ports_host_expansion_marker_offset_and_sql_columns() {
        let g = run(r#"digraph G {
            a [ports="p0:left p1:left p2:left p3:left p4:left p5:left", port_marker="square"];
            b;
            a:p0 -> b; a:p1 -> b; a:p2 -> b; a:p3 -> b; a:p4 -> b; a:p5 -> b;
        }"#);
        let bb = node_bb(&g, "a");
        assert!(bb.1.1 - bb.0.1 > 100.0, "host expanded height: {bb:?}");
        assert_eq!(node_attr(&g, "a", "ports-host-expanded"), "true");
        assert!(
            node_attr(&g, "a", "ports-host-width")
                .parse::<f64>()
                .is_ok()
        );
        for ei in 0..6 {
            let pts = route_vertices(&g, ei);
            assert!(pts.len() >= 2);
            assert!(
                pts[0].0 < bb.0.0 - 1.0,
                "square marker offsets route start: {:?} vs {bb:?}",
                pts[0]
            );
        }

        let g = run(r#"digraph G {
            t [shape="sql_table", columns="id:left name:right"];
            a; b;
            t:id -> a;
            t:name -> b;
        }"#);
        let cols = node_attr(&g, "t", "ports-sql-columns");
        assert!(cols.contains("id") && cols.contains("name"), "{cols}");
        let tb = node_bb(&g, "t");
        let r0 = route_vertices(&g, 0);
        let r1 = route_vertices(&g, 1);
        assert!(
            (r0[0].0 - tb.0.0).abs() < 0.2,
            "id on left face {:?} {tb:?}",
            r0[0]
        );
        assert!(
            (r1[0].0 - tb.1.0).abs() < 0.2,
            "name on right face {:?} {tb:?}",
            r1[0]
        );
    }

    #[test]
    fn ports_container_projection_tap_and_paint_visibility() {
        let g = run(r#"digraph G {
            c [shape="container", label="Frame Title"];
            m1 [container="c"];
            m2 [container="c"];
            x;
            m1 -> m2;
            x -> m1;
            c -> x;
        }"#);
        let cb = node_bb(&g, "c");
        assert!(node_attr(&g, "c", "ports-container-members") == "2");
        let inset: f64 = node_attr(&g, "c", "ports-frame-title-inset")
            .parse()
            .unwrap_or(0.0);
        assert!(inset > 0.0, "grid-frame title inset published");
        assert!(
            node_attr(&g, "c", "ports-container-x0")
                .parse::<f64>()
                .is_ok()
        );
        let on_border = |p: Pt, bb: (Pt, Pt)| {
            let eps = 0.5;
            let in_x = p.0 >= bb.0.0 - eps && p.0 <= bb.1.0 + eps;
            let in_y = p.1 >= bb.0.1 - eps && p.1 <= bb.1.1 + eps;
            let on_x = (p.0 - bb.0.0).abs() < eps || (p.0 - bb.1.0).abs() < eps;
            let on_y = (p.1 - bb.0.1).abs() < eps || (p.1 - bb.1.1).abs() < eps;
            in_x && in_y && (on_x || on_y)
        };
        let r1 = route_vertices(&g, 1); // x -> m1 crosses container frame
        assert!(
            r1.iter().any(|&p| on_border(p, cb)),
            "descendant edge crosses container boundary: {r1:?} {cb:?}"
        );
        let r2 = route_vertices(&g, 2); // c -> x starts on container border (or below title inset)
        let inner_top = cb.1.1 - inset;
        let inset_start =
            r2[0].0 >= cb.0.0 - 0.5 && r2[0].0 <= cb.1.0 + 0.5 && (r2[0].1 - inner_top).abs() < 0.5;
        assert!(
            on_border(r2[0], cb) || inset_start,
            "container endpoint starts on frame/title inset: {:?} {cb:?} inset={inset}",
            r2[0]
        );

        let g = run(r#"digraph G {
            a; b; c;
            a -> b;
            b -> c;
            a -> c ["tap-edge"="1"];
        }"#);
        assert_eq!(edge_attr(&g, 2, "ports-tap-parent"), "1");
        let parent = route_vertices(&g, 1);
        let tap = route_vertices(&g, 2);
        let end = *tap.last().expect("tap route");
        let tx: f64 = edge_attr(&g, 2, "ports-tap-x").parse().unwrap();
        let ty: f64 = edge_attr(&g, 2, "ports-tap-y").parse().unwrap();
        assert!((end.0 - tx).abs() < 1e-3 && (end.1 - ty).abs() < 1e-3);
        let on_parent = parent.windows(2).any(|seg| {
            let (a, b) = (seg[0], seg[1]);
            let cross = (b.0 - a.0) * (end.1 - a.1) - (b.1 - a.1) * (end.0 - a.0);
            let dot = (end.0 - a.0) * (b.0 - a.0) + (end.1 - a.1) * (b.1 - a.1);
            let len2 = (b.0 - a.0).powi(2) + (b.1 - a.1).powi(2);
            cross.abs() < 1e-3 && dot >= -1e-3 && dot <= len2 + 1e-3
        });
        assert!(on_parent, "tap ends on parent route: {end:?} {parent:?}");

        let g = run(r#"digraph G {
            paint=visibility;
            a; b; c;
            a -> b;
            a -> c [style="invis", color="transparent"];
            b -> c [label="hidden", fontcolor="transparent"];
        }"#);
        assert!(g.layout.splines[0].is_some());
        assert!(g.layout.splines[1].is_none(), "hidden edge omitted");
        assert!(g.layout.splines[2].is_some(), "visible route kept");
        assert!(
            !g.layout.edge_label_set[2],
            "transparent label hidden: attr={:?} pos={:?}",
            g.edges[2].attrs.get("ports-paint-label-hidden"),
            g.layout.edge_label_pos[2]
        );
    }

    #[test]
    fn ports_direct_wire_snaps_facing_contacts() {
        let g = run(r#"digraph G {
            direction=right;
            a [ports="p0:right p1:right p2:right"];
            b [ports="q0:left q1:left"];
            a:p1 -> b:q0;
        }"#);
        assert_eq!(
            edge_attr(&g, 0, "ports-direct-wire"),
            "true",
            "facing misaligned contacts should snap into a direct wire"
        );
        let pts = route_vertices(&g, 0);
        assert_eq!(pts.len(), 2, "direct wire is one straight segment: {pts:?}");
        assert!(
            (pts[0].1 - pts[1].1).abs() < 1e-6,
            "direct wire is axis-aligned: {pts:?}"
        );
        let abb = node_bb(&g, "a");
        let bbb = node_bb(&g, "b");
        assert!(
            (pts[0].0 - abb.1.0).abs() < 0.6,
            "starts on a right face: {pts:?} {abb:?}"
        );
        assert!(
            (pts[1].0 - bbb.0.0).abs() < 0.6,
            "ends on b left face: {pts:?} {bbb:?}"
        );
        assert!(pts[0].1 > abb.0.1 && pts[0].1 < abb.1.1);
        assert!(pts[1].1 > bbb.0.1 && pts[1].1 < bbb.1.1);
    }

    #[test]
    fn ports_cycle_ring_uses_outer_faces_and_contact_fallback() {
        let g = run(r#"digraph G {
            cycle_radius=110;
            r0 [cycle=ring]; r1 [cycle=ring]; r2 [cycle=ring]; r3 [cycle=ring];
            r0 -> r1; r1 -> r2; r2 -> r3; r3 -> r0;
            x1 -> r0 [cycle=true]; x2 -> r0 [cycle=true];
        }"#);
        // Ring starts at the top (r0) going clockwise: r0 uses its top face
        // and r1 its right face, routing the arc on the rim.
        let r0bb = node_bb(&g, "r0");
        let r1bb = node_bb(&g, "r1");
        let pts = route_vertices(&g, 0);
        let start = pts[0];
        let end = *pts.last().unwrap();
        assert!(
            (start.1 - r0bb.1.1).abs() < 0.6,
            "r0 contacts outer top face: {start:?} vs {r0bb:?}"
        );
        assert!(
            (end.0 - r1bb.1.0).abs() < 0.6,
            "r1 contacts outer right face: {end:?} vs {r1bb:?}"
        );
        for ei in 0..g.edges.len() {
            let pts = route_vertices(&g, ei);
            for seg in pts.windows(2) {
                assert!(
                    (seg[0].0 - seg[1].0).abs() < 1e-6 || (seg[0].1 - seg[1].1).abs() < 1e-6,
                    "route {ei} orthogonal: {pts:?}"
                );
            }
        }
        // External contacts on a crowded ring face spread to free faces.
        let mut starts: Vec<Pt> = Vec::new();
        for ei in 4..g.edges.len() {
            let p = route_vertices(&g, ei);
            let end = *p.last().unwrap();
            assert!(
                starts
                    .iter()
                    .all(|q| (q.0 - end.0).abs() > 1e-3 || (q.1 - end.1).abs() > 1e-3),
                "cycle contacts must not coincide: {:?} vs {:?}",
                starts,
                end
            );
            starts.push(end);
        }
    }

    #[test]
    fn ports_paint_opacity_and_frame_visibility() {
        let g = run(r#"digraph G {
            paint=visibility;
            c [shape="container", style="invis", label="Frame"];
            m [container="c"];
            a; b;
            a -> b [label="ghost", "font-opacity"="0"];
        }"#);
        assert_eq!(node_attr(&g, "c", "ports-frame-paint-hidden"), "true");
        assert_eq!(edge_attr(&g, 0, "ports-paint-label-hidden"), "true");
        assert!(
            !g.layout.edge_label_set[0],
            "zero font-opacity hides the edge label"
        );
        // A fill-opacity=0 body is unpainted, and a leaf camouflage against
        // its enclosing cluster background is a spacer.
        let g2 = run(r#"digraph G {
            paint=visibility;
            bgcolor=white;
            subgraph cluster_bg {
                bgcolor=white;
                a; b; c;
                a -> c;
                b [fillcolor=white, color=white];
            }
        }"#);
        assert!(g2.layout.splines[0].is_some());
        let g3 = run(r#"digraph G {
            paint=visibility;
            bgcolor=white;
            a; b; c;
            a -> b;
            b -> c;
            a -> c;
            b [opacity="0"];
        }"#);
        assert!(g3.layout.splines[2].is_some());
        assert!(
            edge_attr(&g3, 2, "ports-paint-hidden").is_empty(),
            "opacity-zero node is skipped as an obstacle, route stays visible"
        );
    }
}
