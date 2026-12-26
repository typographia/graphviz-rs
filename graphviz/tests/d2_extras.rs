//! D2/TALA extras: nested cluster hints, stateless board continuity/reuse,
//! and optional talapaint visibility postprocessing.
#![cfg(feature = "layout-tala")]
use graphviz::cgraph::model::{AttrCat, Graph};
use graphviz::cgraph::parser::parse_dot;
use graphviz::gvc::{self, Engine};
use graphviz::layout::neato::tala::{
    apply_nested_graph_info, extract_nested_graph_info, restore_nested_hint_state,
};
use std::collections::BTreeMap;

type Pt = (f64, f64);

fn run(source: &str) -> Graph {
    let mut g = parse_dot(source).expect("parse");
    gvc::layout(&mut g, Engine::Tala).expect("tala layout");
    g
}

fn centers(g: &Graph) -> BTreeMap<String, Pt> {
    let mut out = BTreeMap::new();
    for (id, _node) in g.iter_nodes() {
        out.insert(
            g.node_name(id).to_string(),
            g.layout.pos[id].expect("placed"),
        );
    }
    out
}

fn node_center_points(g: &Graph, name: &str) -> Pt {
    let (id, _) = g
        .iter_nodes()
        .find(|(id, _)| g.node_name(*id) == name)
        .unwrap_or_else(|| panic!("node {name} missing"));
    let geom = g.layout.node_geom[id].expect("node geometry");
    (
        (geom.bb.0.0 + geom.bb.1.0) / 2.0,
        (geom.bb.0.1 + geom.bb.1.1) / 2.0,
    )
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

fn node_bb(g: &Graph, name: &str) -> (Pt, Pt) {
    let id = node_id(g, name);
    g.layout.node_geom[id].expect("node geometry").bb
}

fn node_id(g: &Graph, name: &str) -> usize {
    g.iter_nodes()
        .find(|(id, _)| g.node_name(*id) == name)
        .unwrap_or_else(|| panic!("node {name} missing"))
        .0
}

fn prev_pos(g: &Graph, name: &str) -> String {
    let id = node_id(g, name);
    g.node_attr(id, "pos")
        .unwrap_or_else(|| panic!("node {name} missing exported pos"))
        .to_string()
}

fn prev_route(g: &Graph, ei: usize) -> String {
    g.edges[ei]
        .attrs
        .get("tala-prev-route")
        .unwrap_or_else(|| panic!("edge {ei} missing exported route"))
        .to_string()
}

fn prev_graph_attr(g: &Graph, name: &str) -> String {
    g.attr(&[], AttrCat::Graph, name)
        .unwrap_or_else(|| panic!("missing exported graph attr {name}"))
        .to_string()
}

fn prev_cluster_box(g: &Graph, path: &[usize]) -> String {
    g.subgraph(path)
        .attrs
        .own
        .get("tala-prev-box")
        .unwrap_or_else(|| panic!("cluster {path:?} missing exported box"))
        .to_string()
}

fn assert_center_eq(a: &Graph, b: &Graph, names: &[&str]) {
    let (ca, cb) = (centers(a), centers(b));
    for name in names {
        let pa = ca
            .get(*name)
            .unwrap_or_else(|| panic!("node {name} missing in first"));
        let pb = cb
            .get(*name)
            .unwrap_or_else(|| panic!("node {name} missing in second"));
        assert!(
            (pa.0 - pb.0).abs() < 1e-6 && (pa.1 - pb.1).abs() < 1e-6,
            "node {name}: {pa:?} != {pb:?}"
        );
    }
}

fn assert_route_eq(a: &Graph, b: &Graph, ei: usize) {
    let (ra, rb) = (route_vertices(a, ei), route_vertices(b, ei));
    assert_eq!(ra.len(), rb.len(), "edge {ei} vertex count");
    for (pa, pb) in ra.iter().zip(rb.iter()) {
        assert!(
            (pa.0 - pb.0).abs() < 1e-6 && (pa.1 - pb.1).abs() < 1e-6,
            "edge {ei} route vertex {pa:?} != {pb:?}"
        );
    }
}

fn assert_box_contains(outer: (Pt, Pt), inner: (Pt, Pt)) {
    assert!(
        inner.0.0 >= outer.0.0 - 1e-4
            && inner.1.0 <= outer.1.0 + 1e-4
            && inner.0.1 >= outer.0.1 - 1e-4
            && inner.1.1 <= outer.1.1 + 1e-4,
        "box {inner:?} not inside {outer:?}"
    );
}

fn assert_no_node_overlaps(g: &Graph) {
    let boxes: Vec<(Pt, Pt)> = (0..g.iter_nodes().count())
        .map(|id| g.layout.node_geom[id].expect("geom").bb)
        .collect();
    for i in 0..boxes.len() {
        for j in i + 1..boxes.len() {
            let (a, b) = (boxes[i], boxes[j]);
            let overlap = a.0.0 < b.1.0 - 1e-5
                && b.0.0 < a.1.0 - 1e-5
                && a.0.1 < b.1.1 - 1e-5
                && b.0.1 < a.1.1 - 1e-5;
            assert!(!overlap, "nodes {i} and {j} overlap: {a:?} {b:?}");
        }
    }
}

#[test]
fn nested_hints_rigid_hosts_reuse_anchors_and_inherit() {
    let src = r#"digraph G {
        "tala-seeds"="1";
        "tala-nested-hints"=true;
        "tala-hint-rigid"=true;
        "tala-hint-reuse"=true;
        subgraph cluster_outer {
            label="outer";
            "tala-hint-width"=600;
            "tala-hint-height"=560;
            subgraph cluster_inner {
                label="inner";
                a [pos="0,0"];
                b [pos="2,0"];
                a -> b;
            }
            c -> a;
        }
        d -> c;
    }"#;
    let g = run(src);
    let outer = cluster_bb(&g, "cluster_outer");
    let inner = cluster_bb(&g, "cluster_inner");
    assert!(
        ((outer.1.0 - outer.0.0) - 600.0).abs() < 1e-4,
        "outer rigid width {} != 600",
        outer.1.0 - outer.0.0
    );
    assert!(
        ((outer.1.1 - outer.0.1) - 560.0).abs() < 1e-4,
        "outer rigid height {} != 560",
        outer.1.1 - outer.0.1
    );
    assert_box_contains(outer, inner);
    // Inherited reuse consumed the child anchors: a and b keep their authored
    // 2 inch horizontal separation and share a baseline despite direction=down.
    let ca = node_center_points(&g, "a");
    let cb = node_center_points(&g, "b");
    assert!(
        ((cb.0 - ca.0).abs() - 144.0).abs() < 1e-3 && (ca.1 - cb.1).abs() < 1e-3,
        "child anchors not reused: a={ca:?} b={cb:?}"
    );
    assert!(inner.0.0 >= outer.0.0 + 60.0 - 1e-4);
    assert!(inner.0.1 >= outer.0.1 + 60.0 - 1e-4);
    assert!(inner.1.0 <= outer.1.0 - 60.0 + 1e-4);
    assert!(inner.1.1 <= outer.1.1 - 60.0 + 1e-4);
    // Cross-host proxy edge exits/enters using the nested anchors deterministically.
    let g2 = run(src);
    assert_center_eq(&g, &g2, &["a", "b", "c", "d"]);
    assert_route_eq(&g, &g2, 0);
    assert_route_eq(&g, &g2, 1);
    assert_route_eq(&g, &g2, 2);
}

#[test]
fn continuity_preserves_positions_routes_and_board_add_remove() {
    let first = run(r#"digraph G {
            "tala-seeds"="1";
            "tala-export-previous"=true;
            a -> b -> c;
        }"#);
    let (pa, pb, pc) = (
        prev_pos(&first, "a"),
        prev_pos(&first, "b"),
        prev_pos(&first, "c"),
    );
    let (r0, r1) = (prev_route(&first, 0), prev_route(&first, 1));
    let prev_seeds = prev_graph_attr(&first, "tala-prev-seeds");
    let prev_dir = prev_graph_attr(&first, "tala-prev-direction");
    let preserved = run(&format!(
        r#"digraph G {{
            "tala-seeds"="1"; "tala-continuity"=true;
            "tala-prev-seeds"="{prev_seeds}"; "tala-prev-direction"="{prev_dir}";
            a [pos="{pa}"]; b [pos="{pb}"]; c [pos="{pc}"];
            a -> b ["tala-prev-route"="{r0}"];
            b -> c ["tala-prev-route"="{r1}"];
        }}"#
    ));
    assert_center_eq(&first, &preserved, &["a", "b", "c"]);
    assert_route_eq(&first, &preserved, 0);
    assert_route_eq(&first, &preserved, 1);

    // Add one leaf connected to c: surviving boxes and routes stay put.
    let added = run(&format!(
        r#"digraph G {{
            "tala-seeds"="1"; "tala-continuity"=true;
            "tala-prev-seeds"="{prev_seeds}"; "tala-prev-direction"="{prev_dir}";
            a [pos="{pa}"]; b [pos="{pb}"]; c [pos="{pc}"];
            a -> b ["tala-prev-route"="{r0}"];
            b -> c ["tala-prev-route"="{r1}"];
            c -> d;
        }}"#
    ));
    assert_center_eq(&first, &added, &["a", "b", "c"]);
    assert_route_eq(&first, &added, 0);
    assert_route_eq(&first, &added, 1);
    assert_no_node_overlaps(&added);
    let cd = node_center_points(&added, "c");
    let dd = node_center_points(&added, "d");
    assert!(
        dd.1 < cd.1 - 20.0,
        "new leaf should sit downstream: {dd:?} vs {cd:?}"
    );

    // Remove c: surviving a,b and a->b route remain exactly.
    let removed = run(&format!(
        r#"digraph G {{
            "tala-seeds"="1"; "tala-continuity"=true;
            "tala-prev-seeds"="{prev_seeds}"; "tala-prev-direction"="{prev_dir}";
            a [pos="{pa}"]; b [pos="{pb}"];
            a -> b ["tala-prev-route"="{r0}"];
        }}"#
    ));
    assert_center_eq(&first, &removed, &["a", "b"]);
    assert_route_eq(&first, &removed, 0);

    // Authored pinned nodes stay at their authored position while new nodes are placed.
    let pinned = run(r#"digraph G {
            "tala-seeds"="1"; "tala-continuity"=true;
            a [pos="0,0!"];
            a -> b;
        }"#);
    let ca = centers(&pinned)["a"];
    assert!(
        ca.0.abs() < 1e-6 && ca.1.abs() < 1e-6,
        "pinned a moved: {ca:?}"
    );
    assert_no_node_overlaps(&pinned);
}

#[test]
fn continuity_falls_back_on_direction_seed_changes_and_grid_sequence_markers() {
    let template = "digraph G { \"tala-seeds\"=\"SEEDS\"; \"tala-export-previous\"=true; a -> b; a -> c; b -> d; c -> d }";
    let first = run(&template.replace("SEEDS", "1"));
    let (pa, pb, pc, pd) = (
        prev_pos(&first, "a"),
        prev_pos(&first, "b"),
        prev_pos(&first, "c"),
        prev_pos(&first, "d"),
    );
    let (r0, r1, r2, r3) = (
        prev_route(&first, 0),
        prev_route(&first, 1),
        prev_route(&first, 2),
        prev_route(&first, 3),
    );
    let prev_seeds = prev_graph_attr(&first, "tala-prev-seeds");
    let prev_dir = prev_graph_attr(&first, "tala-prev-direction");
    let geometry = format!(
        r#"a [pos="{pa}"]; b [pos="{pb}"]; c [pos="{pc}"]; d [pos="{pd}"];
            a -> b ["tala-prev-route"="{r0}"];
            a -> c ["tala-prev-route"="{r1}"];
            b -> d ["tala-prev-route"="{r2}"];
            c -> d ["tala-prev-route"="{r3}"];
        "#
    );

    // Direction change declines continuity and runs ordinary seed-1 right layout.
    let changed_dir = run(&format!(
        r#"digraph G {{
            "tala-seeds"="1"; direction=right;
            "tala-continuity"=true;
            "tala-prev-seeds"="{prev_seeds}"; "tala-prev-direction"="{prev_dir}";
            {geometry}
        }}"#
    ));
    let ordinary_right =
        run(r#"digraph G { "tala-seeds"="1"; direction=right; a -> b; a -> c; b -> d; c -> d }"#);
    assert_center_eq(&ordinary_right, &changed_dir, &["a", "b", "c", "d"]);
    assert!(
        centers(&changed_dir)["a"] != centers(&first)["a"],
        "direction change should not reuse old geometry"
    );

    // Seed change declines continuity (prev seeds differ from current seeds).
    let tie1 = run(
        r#"digraph G { "tala-seeds"="1"; "tala-export-previous"=true; a -> b; a -> c; b -> d; c -> d }"#,
    );
    let tie3_ordinary = run(r#"digraph G { "tala-seeds"="3"; a -> b; a -> c; b -> d; c -> d }"#);
    let tie3_prev = prev_graph_attr(&tie1, "tala-prev-seeds");
    let tie3_dir = prev_graph_attr(&tie1, "tala-prev-direction");
    let tie3 = run(&format!(
        r#"digraph G {{
            "tala-seeds"="3"; "tala-continuity"=true;
            "tala-prev-seeds"="{tie3_prev}"; "tala-prev-direction"="{tie3_dir}";
            a [pos="{}"]; b [pos="{}"]; c [pos="{}"]; d [pos="{}"];
            a -> b; a -> c; b -> d; c -> d;
        }}"#,
        prev_pos(&tie1, "a"),
        prev_pos(&tie1, "b"),
        prev_pos(&tie1, "c"),
        prev_pos(&tie1, "d"),
    ));
    assert_center_eq(&tie3_ordinary, &tie3, &["a", "b", "c", "d"]);
    assert!(
        centers(&tie3)["b"] != centers(&tie1)["b"],
        "seed change should not reuse old geometry"
    );

    // Grid/sequence markers also decline continuity and use ordinary layout.
    let marked = run(&format!(
        r#"digraph G {{
            "tala-seeds"="1"; "tala-continuity"=true; "tala-grid"=true;
            "tala-prev-seeds"="{prev_seeds}"; "tala-prev-direction"="{prev_dir}";
            {geometry}
            d -> e;
        }}"#
    ));
    let ordinary_added =
        run(r#"digraph G { "tala-seeds"="1"; a -> b; a -> c; b -> d; c -> d; d -> e }"#);
    assert_center_eq(&ordinary_added, &marked, &["a", "b", "c", "d", "e"]);
}

#[test]
fn talapaint_visibility_postprocess_routes_through_spacers_and_hidden_nodes() {
    let template = r#"digraph G {
        "tala-seeds"="1";
        "tala-continuity"=true;
        "tala-paint"=PAINT;
        bgcolor="white";
        a [pos="0,2"]; b [pos="0,0"];
        s [pos="0,1", label="", style=filled, fillcolor="transparent", color="transparent", penwidth=0];
        a -> b;
        c [pos="2,2"]; d [pos="2,0"];
        s2 [pos="2,1", label="", style=filled, fillcolor="white", color="white"];
        c -> d;
        e [pos="-2,2"]; f [pos="-2,0"];
        h [pos="-2,1", style=invis, label=""];
        e -> f;
    }"#;
    let plain = run(&template.replace("PAINT", "false"));
    let painted = run(&template.replace("PAINT", "true"));
    assert_center_eq(&plain, &painted, &["a", "b", "c", "d", "e", "f"]);
    for (ei, origin_x) in [(0usize, 0.0f64), (1, 144.0), (2, -144.0)] {
        let before = route_vertices(&plain, ei);
        let after = route_vertices(&painted, ei);
        let detour = before
            .iter()
            .map(|p| (p.0 - origin_x).abs())
            .fold(0.0, f64::max);
        let painted_dev = after
            .iter()
            .map(|p| (p.0 - origin_x).abs())
            .fold(0.0, f64::max);
        assert!(
            detour > 15.0,
            "edge {ei} should detour around invisible obstacle without paint: {before:?}"
        );
        assert!(
            after.len() == 2 && painted_dev < 1e-3,
            "edge {ei} should pass straight through ignored obstacle with paint: {after:?}"
        );
    }
}

#[test]
fn nested_container_continuity_retains_geometry_and_expands_for_added_leaf() {
    let first_src = r#"digraph G {
        "tala-seeds"="1";
        "tala-export-previous"=true;
        subgraph cluster_outer {
            label="outer";
            subgraph cluster_inner {
                label="inner";
                a -> b;
            }
            c -> a;
        }
        d -> c;
    }"#;
    let first = run(first_src);
    let pa = prev_pos(&first, "a");
    let pb = prev_pos(&first, "b");
    let pc = prev_pos(&first, "c");
    let pd = prev_pos(&first, "d");
    let r0 = prev_route(&first, 0);
    let r1 = prev_route(&first, 1);
    let r2 = prev_route(&first, 2);
    let prev_seeds = prev_graph_attr(&first, "tala-prev-seeds");
    let prev_dir = prev_graph_attr(&first, "tala-prev-direction");
    let outer_box = prev_cluster_box(&first, &[0]);
    let inner_box = prev_cluster_box(&first, &[0, 0]);
    let geometry_src = format!(
        r#"digraph G {{
            "tala-seeds"="1"; "tala-continuity"=true;
            "tala-prev-seeds"="{prev_seeds}"; "tala-prev-direction"="{prev_dir}";
            subgraph cluster_outer {{
                label="outer"; "tala-prev-box"="{outer_box}";
                subgraph cluster_inner {{
                    label="inner"; "tala-prev-box"="{inner_box}";
                    a [pos="{pa}"]; b [pos="{pb}"];
                    a -> b ["tala-prev-route"="{r0}"];
                }}
                c [pos="{pc}"];
                c -> a ["tala-prev-route"="{r1}"];
            }}
            d [pos="{pd}"];
            d -> c ["tala-prev-route"="{r2}"];
        }}"#
    );
    let preserved = run(&geometry_src);
    assert_center_eq(&first, &preserved, &["a", "b", "c", "d"]);
    assert_route_eq(&first, &preserved, 0);
    assert_route_eq(&first, &preserved, 1);
    assert_route_eq(&first, &preserved, 2);
    let fo = cluster_bb(&first, "cluster_outer");
    let fi = cluster_bb(&first, "cluster_inner");
    let po = cluster_bb(&preserved, "cluster_outer");
    let pi = cluster_bb(&preserved, "cluster_inner");
    for (a, b) in [(&fo, &po), (&fi, &pi)] {
        assert!(
            (a.0.0 - b.0.0).abs() < 1e-5
                && (a.0.1 - b.0.1).abs() < 1e-5
                && (a.1.0 - b.1.0).abs() < 1e-5
                && (a.1.1 - b.1.1).abs() < 1e-5,
            "cluster box changed: {a:?} vs {b:?}"
        );
    }

    let added_src = format!(
        r#"digraph G {{
            "tala-seeds"="1"; "tala-continuity"=true;
            "tala-prev-seeds"="{prev_seeds}"; "tala-prev-direction"="{prev_dir}";
            subgraph cluster_outer {{
                label="outer"; "tala-prev-box"="{outer_box}";
                subgraph cluster_inner {{
                    label="inner"; "tala-prev-box"="{inner_box}";
                    a [pos="{pa}"]; b [pos="{pb}"];
                    a -> b ["tala-prev-route"="{r0}"];
                    e;
                }}
                c [pos="{pc}"];
                c -> a ["tala-prev-route"="{r1}"];
            }}
            d [pos="{pd}"];
            d -> c ["tala-prev-route"="{r2}"];
            b -> e;
        }}"#
    );
    let added = run(&added_src);
    assert_center_eq(&first, &added, &["a", "b", "c", "d"]);
    assert_route_eq(&first, &added, 0);
    assert_route_eq(&first, &added, 1);
    assert_route_eq(&first, &added, 2);
    assert_no_node_overlaps(&added);
    let added_inner = cluster_bb(&added, "cluster_inner");
    let added_outer = cluster_bb(&added, "cluster_outer");
    let e_box = added
        .layout
        .node_geom
        .iter()
        .flatten()
        .map(|geom| geom.bb)
        .zip(added.iter_nodes())
        .find(|(_, (id, _))| added.node_name(*id) == "e")
        .map(|(bb, _)| bb)
        .expect("e geometry");
    assert_box_contains(added_inner, e_box);
    assert_box_contains(added_outer, added_inner);
}

#[test]
fn nested_graph_info_capture_apply_reuses_container_frames_and_anchors() {
    let src = r#"digraph G {
        "tala-seeds"="1";
        "tala-nested-hints"=true;
        "tala-hint-rigid"=true;
        "tala-hint-reuse"=true;
        subgraph cluster_outer {
            label="outer";
            "tala-hint-width"=600;
            "tala-hint-height"=560;
            subgraph cluster_inner {
                label="inner";
                a [pos="0,0"];
                b [pos="2,0"];
                a -> b;
            }
            c -> a;
        }
        d -> c;
    }"#;
    let first = run(src);
    let info = extract_nested_graph_info(&first);
    assert!(!info.is_empty(), "expected captured hosts");
    let outer = info.host("cluster_outer").expect("outer host");
    assert!((outer.width - 600.0).abs() < 1e-3);
    assert!((outer.height - 560.0).abs() < 1e-3);
    let inner = info
        .host("cluster_outer.cluster_inner")
        .expect("inner host");
    let anchor_a = inner
        .anchors
        .iter()
        .find(|a| a.node == "a")
        .expect("a anchor");
    let anchor_b = inner
        .anchors
        .iter()
        .find(|a| a.node == "b")
        .expect("b anchor");
    assert!(((anchor_b.x - anchor_a.x).abs() - 144.0).abs() < 1e-3);
    assert!((anchor_a.y - anchor_b.y).abs() < 1e-3);

    // Re-apply captured state into a fresh graph with the same topology.
    let fresh_src = r#"digraph G {
        "tala-seeds"="1";
        "tala-nested-hints"=true;
        subgraph cluster_outer {
            label="outer";
            subgraph cluster_inner {
                label="inner";
                a; b; a -> b;
            }
            c -> a;
        }
        d -> c;
    }"#;
    let mut fresh = parse_dot(fresh_src).expect("parse fresh");
    let applied = apply_nested_graph_info(&mut fresh, &info);
    assert_eq!(applied, info.hosts.len());
    gvc::layout(&mut fresh, Engine::Tala).expect("relayout fresh");
    let fo = cluster_bb(&fresh, "cluster_outer");
    let fi = cluster_bb(&fresh, "cluster_inner");
    assert!(((fo.1.0 - fo.0.0) - 600.0).abs() < 1e-3);
    assert!(((fo.1.1 - fo.0.1) - 560.0).abs() < 1e-3);
    assert_box_contains(fo, fi);
    let ca = node_center_points(&fresh, "a");
    let cb = node_center_points(&fresh, "b");
    assert!(((cb.0 - ca.0).abs() - 144.0).abs() < 1e-3);
    assert!((ca.1 - cb.1).abs() < 1e-3);

    // Alias entry point and deterministic re-application.
    let mut fresh2 = parse_dot(fresh_src).expect("parse fresh2");
    assert_eq!(
        restore_nested_hint_state(&mut fresh2, &info),
        info.hosts.len()
    );
    gvc::layout(&mut fresh2, Engine::Tala).expect("relayout fresh2");
    assert_center_eq(&fresh, &fresh2, &["a", "b", "c", "d"]);
}

#[test]
fn talapaint_extended_to_cluster_labels_frames_and_reparent_continuity() {
    let g = run(r#"digraph G {
        "tala-seeds"="1";
        "tala-paint"=true;
        label="root";
        "label-opacity"=0.5;
        subgraph cluster_a {
            label="A";
            opacity=0.25;
            a -> b;
        }
        subgraph cluster_b { label="B"; c; }
        b -> c;
    }"#);
    assert_eq!(
        g.layout.root_label_channel.and_then(|c| c.opacity),
        Some(0.5)
    );
    let ca = cluster_index(&g, "cluster_a");
    let ch = g.layout.cluster_label_channels[ca].expect("cluster label channel");
    assert!((ch.opacity.expect("cluster label opacity") - 0.25).abs() < 1e-6);
    let text = {
        let mut g2 = g.clone();
        let job = gvc::Job {
            engine: Engine::Tala,
            format: gvc::Format::Svg,
            diagnostics: std::cell::RefCell::new(graphviz::layout::Diagnostics::default()),
            y_invert: false,
            subgraph_layouts: false,
        };
        let mut out = Vec::new();
        job.render(&mut g2, &mut out).expect("render");
        String::from_utf8(out).expect("utf8")
    };
    assert!(
        text.contains(r#"opacity="0.25""#),
        "cluster label opacity in SVG"
    );

    // Reparent b from cluster_a into cluster_b using exported previous geometry.
    let first = run(r#"digraph G {
        "tala-seeds"="1"; "tala-export-previous"=true;
        subgraph cluster_a { label="A"; a -> b; }
        subgraph cluster_b { label="B"; c; }
        b -> c;
    }"#);
    let pa = prev_pos(&first, "a");
    let pb = prev_pos(&first, "b");
    let pc = prev_pos(&first, "c");
    let r0 = prev_route(&first, 0);
    let r1 = prev_route(&first, 1);
    let prev_seeds = prev_graph_attr(&first, "tala-prev-seeds");
    let prev_dir = prev_graph_attr(&first, "tala-prev-direction");
    let second = run(&format!(
        r#"digraph G {{
            "tala-seeds"="1"; "tala-continuity"=true;
            "tala-prev-seeds"="{prev_seeds}"; "tala-prev-direction"="{prev_dir}";
            subgraph cluster_a {{ label="A"; a [pos="{pa}"]; }}
            subgraph cluster_b {{ label="B"; c [pos="{pc}"]; b [pos="{pb}"]; }}
            a -> b ["tala-prev-route"="{r0}"];
            b -> c ["tala-prev-route"="{r1}"];
        }}"#
    ));
    assert_center_eq(&first, &second, &["a", "b", "c"]);
    assert_no_node_overlaps(&second);
    let ca = cluster_bb(&second, "cluster_a");
    let cb = cluster_bb(&second, "cluster_b");
    assert_box_contains(ca, node_bb(&second, "a"));
    assert_box_contains(cb, node_bb(&second, "b"));
    assert_box_contains(cb, node_bb(&second, "c"));
}
