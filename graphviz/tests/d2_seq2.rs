//! d2 sequence engine tests: sequence2 feature passes (layout-sequence2) and
//! the extended legacy sequence engine (layout-structured: notes, spans,
//! groups, lifelines).
#![cfg_attr(
    not(any(feature = "layout-sequence2", feature = "layout-structured")),
    allow(dead_code, unused_imports)
)]
use drawing_ir::schema_gen;
#[cfg(feature = "layout-sequence2")]
use graphviz::cgraph::model::AttrCat;
use graphviz::cgraph::model::Graph;
use graphviz::cgraph::parser::parse_dot;
use graphviz::gvc::{self, Engine};

type Pt = (f64, f64);

fn node_id(g: &Graph, name: &str) -> usize {
    g.iter_nodes()
        .find(|(id, _)| g.node_name(*id) == name)
        .map(|(id, _)| id)
        .unwrap_or_else(|| panic!("node {name} missing"))
}

fn centered_pos(g: &Graph, name: &str) -> Pt {
    g.layout.pos[node_id(g, name)].unwrap_or_else(|| panic!("node {name} placed"))
}

fn route_pts(g: &Graph, ei: usize) -> Vec<Pt> {
    let s = g
        .layout
        .splines
        .get(ei)
        .and_then(|s| s.as_ref())
        .unwrap_or_else(|| panic!("edge {ei} has no supplied route"));
    let list = &s.list[0].list;
    assert!(list.len() % 3 == 1, "cubic control count");
    list.iter().step_by(3).copied().collect()
}

fn assert_finite(v: f64, what: &str) {
    assert!(v.is_finite(), "{what} not finite: {v}");
}

fn edge_attr(g: &Graph, ei: usize, name: &str) -> String {
    g.edges[ei]
        .attrs
        .get(name)
        .unwrap_or_else(|| panic!("edge {ei} missing attr {name}"))
        .to_string()
}

fn node_attr(g: &Graph, name: &str, attr: &str) -> String {
    g.node(node_id(g, name))
        .attrs
        .get(attr)
        .unwrap_or_else(|| panic!("node {name} missing attr {attr}"))
        .to_string()
}

fn assert_deterministic(source: &str, engine: Engine) {
    let mut a = parse_dot(source).expect("parse");
    gvc::layout(&mut a, engine).expect("layout a");
    let mut b = parse_dot(source).expect("parse");
    gvc::layout(&mut b, engine).expect("layout b");
    assert_eq!(a.layout.pos, b.layout.pos, "positions deterministic");
    assert_eq!(a.layout.splines, b.layout.splines, "routes deterministic");
    assert_eq!(
        a.layout.edge_label_pos, b.layout.edge_label_pos,
        "labels deterministic"
    );
}

#[cfg(feature = "layout-sequence2")]
mod sequence2 {
    use super::*;

    fn run(source: &str) -> Graph {
        let mut g = parse_dot(source).expect("parse");
        gvc::layout(&mut g, Engine::Sequence2).expect("sequence2 layout");
        g
    }

    #[test]
    fn core_actor_and_message_layout() {
        let source = "digraph S { a; b; c; a -> b [label=\"m1\"]; b -> c [label=\"m2\"]; a -> a [label=\"self\"] }";
        let g = run(source);
        let (a, b, c) = (
            centered_pos(&g, "a"),
            centered_pos(&g, "b"),
            centered_pos(&g, "c"),
        );
        for (name, p) in [("a", a), ("b", b), ("c", c)] {
            assert_finite(p.0, name);
            assert_finite(p.1, name);
        }
        assert_eq!(a.1, b.1);
        assert_eq!(b.1, c.1);
        assert!(a.0 < b.0 && b.0 < c.0);
        assert!(b.0 - a.0 >= 100.0, "lanes non-overlapping");
        assert!(c.0 - b.0 >= 100.0, "lanes non-overlapping");
        let e0 = route_pts(&g, 0);
        let e1 = route_pts(&g, 1);
        let e2 = route_pts(&g, 2);
        assert_eq!(e0.len(), 2);
        assert_eq!(e0[0].1, e0[1].1, "normal message horizontal");
        assert!(e0[0].1 < a.1, "messages below actor headers");
        assert!(e1[0].1 < e0[0].1, "messages stacked downward in order");
        assert!(e1[1].0 > e1[0].0, "b->c runs left to right");
        assert!(
            e2.iter().any(|p| p.0 > a.0 + 79.0),
            "self loop travels right"
        );
        assert_eq!(e2[0].0, e2[3].0);
        for ei in 0..3 {
            assert!(g.layout.edge_label_set[ei]);
            let lp = g.layout.edge_label_pos[ei].expect("label placed");
            assert_finite(lp.0, "label x");
            assert_finite(lp.1, "label y");
            assert_eq!(
                edge_attr(&g, ei, "sequence-route-kind"),
                if ei == 2 { "self" } else { "horizontal" }
            );
        }
        assert_deterministic(source, Engine::Sequence2);
    }

    #[test]
    fn concurrent_async_and_inflight_messages() {
        let source = "digraph S { a; b; c; \
            a -> b [label=\"async\", \"sequence-kind\"=\"async\", \"sequence-drop\"=\"90\"]; \
            a -> c [label=\"send\", \"sequence-inflight\"=\"true\", \"sequence-concurrent\"=\"true\"]; \
            b -> c [label=\"resp\", \"sequence-inflight\"=\"true\", \"sequence-drop\"=\"70\"] }";
        let g = run(source);
        let e0 = route_pts(&g, 0);
        assert_eq!(e0.len(), 2);
        assert_ne!(e0[0].1, e0[1].1, "async message is slanted");
        assert!((e0[0].1 - e0[1].1).abs() > 1.0);
        assert_eq!(edge_attr(&g, 0, "sequence-route-kind"), "slanted");
        assert_eq!(edge_attr(&g, 0, "sequence-async"), "true");
        assert_eq!(edge_attr(&g, 1, "sequence-inflight"), "true");
        assert_eq!(edge_attr(&g, 2, "sequence-inflight"), "true");
        let e1 = route_pts(&g, 1);
        let e2 = route_pts(&g, 2);
        assert!(e1[0].1 > e1[1].1, "descent lowers y in gv frame");
        assert!(e2[0].1 > e2[1].1, "in-flight descent");
        // Concurrent second send shares the previous dispatch row.
        assert_eq!(e1[0].1, e0[0].1);
        for ei in 0..3 {
            assert_eq!(
                edge_attr(&g, ei, "sequence-row-index"),
                if ei < 2 { "0" } else { "1" }
            );
        }
        assert_deterministic(source, Engine::Sequence2);
    }

    #[test]
    fn overtaking_messages_cross_and_are_marked() {
        let source = "digraph S { a; b; \
            a -> b [label=\"early\", \"sequence-kind\"=\"async\", \"sequence-drop\"=\"160\"]; \
            a -> b [label=\"late\", \"sequence-kind\"=\"async\", \"sequence-drop\"=\"40\"] }";
        let g = run(source);
        assert_eq!(edge_attr(&g, 0, "sequence-overtaking"), "true");
        assert_eq!(edge_attr(&g, 1, "sequence-overtaking"), "true");
        let r0 = route_pts(&g, 0);
        let r1 = route_pts(&g, 1);
        assert!(r0[0].1 > r1[0].1, "second dispatch lower");
        assert!(
            r0[1].1 < r1[1].1,
            "earlier message arrives lower: routes cross"
        );
        assert!(
            (r0[0].1 - r1[0].1) * (r0[1].1 - r1[1].1) < 0.0,
            "overtaking routes cross in gv y-up frame"
        );
        let l0 = g.layout.edge_label_pos[0].expect("label 0");
        let l1 = g.layout.edge_label_pos[1].expect("label 1");
        assert!((l0.0 - l1.0).abs() > 1e-6 || (l0.1 - l1.1).abs() > 1e-6);
        assert_deterministic(source, Engine::Sequence2);
    }

    #[test]
    fn intervals_and_brackets_are_routed() {
        let source = "digraph S { a; b; \
            a -> b [label=\"m1\"]; b -> a [label=\"m2\"]; \
            a -> b [label=\"interval\", \"sequence-kind\"=\"interval\", \"sequence-start-row\"=\"0\", \"sequence-end-row\"=\"1\"] }";
        let g = run(source);
        let r = route_pts(&g, 2);
        assert_eq!(r.len(), 4, "bracket polyline");
        assert_eq!(edge_attr(&g, 2, "sequence-route-kind"), "bracket");
        assert!(r[0].0 != r[1].0 || r[0].1 != r[1].1);
        assert!(
            r[1].0 == r[2].0 && r[1].1 != r[2].1,
            "vertical bracket spine"
        );
        let y0: f64 = edge_attr(&g, 2, "sequence-interval-y0").parse().unwrap();
        let y1: f64 = edge_attr(&g, 2, "sequence-interval-y1").parse().unwrap();
        assert!(y0 > y1, "interval spans downward from row 0 to row 1");
        assert!(g.layout.edge_label_set[2]);
        assert_deterministic(source, Engine::Sequence2);
    }

    #[test]
    fn inward_loops_face_left() {
        let base = "digraph S { a; b; a -> b [label=\"m\"]; b -> b [label=\"loop\"] }";
        let right = run(base);
        let r_right = route_pts(&right, 1);
        let bx = centered_pos(&right, "b").0;
        assert!(
            r_right.iter().any(|p| p.0 > bx + 79.0),
            "default loop right"
        );
        let inward = run(
            "digraph S { a; b; a -> b [label=\"m\"]; b -> b [label=\"loop\", \"sequence-inward\"=\"true\"] }",
        );
        let r_left = route_pts(&inward, 1);
        let bx2 = centered_pos(&inward, "b").0;
        assert!(r_left.iter().any(|p| p.0 < bx2 - 79.0), "inward loop left");
        assert_deterministic(
            "digraph S { a; b; a -> b [label=\"m\"]; b -> b [label=\"loop\", \"sequence-inward\"=\"true\"] }",
            Engine::Sequence2,
        );
    }

    #[test]
    fn lifetimes_create_and_delete_actor_headers() {
        let source = "digraph S { a; b; \
            a -> b [\"sequence-kind\"=\"create\"]; \
            b -> a [label=\"work\"]; \
            a -> b [\"sequence-kind\"=\"delete\"] }";
        let g = run(source);
        let a = centered_pos(&g, "a");
        let b = centered_pos(&g, "b");
        assert!(b.1 < a.1, "created actor header moved to creation row");
        assert_eq!(node_attr(&g, "b", "sequence-created"), "true");
        assert_eq!(node_attr(&g, "b", "sequence-deleted"), "true");
        let top: f64 = node_attr(&g, "b", "sequence-lifeline-y0").parse().unwrap();
        let bottom: f64 = node_attr(&g, "b", "sequence-lifeline-y1").parse().unwrap();
        assert!(top > bottom, "y-up lifeline runs from header bottom down");
        assert_eq!(edge_attr(&g, 0, "sequence-route-kind"), "create");
        assert_eq!(edge_attr(&g, 2, "sequence-route-kind"), "delete");
        assert!(!edge_attr(&g, 2, "sequence-delete-x").is_empty());
        assert_deterministic(source, Engine::Sequence2);
    }

    #[test]
    fn captions_place_above_below_and_center() {
        let source = "digraph S { a; b; \
            a -> b [label=\"above\", \"sequence-caption-position\"=\"above\"]; \
            b -> a [label=\"below\", \"sequence-caption-position\"=\"below\"]; \
            a -> b [label=\"middle\", \"sequence-caption-position\"=\"center\"] }";
        let g = run(source);
        let r0 = route_pts(&g, 0);
        let r1 = route_pts(&g, 1);
        let r2 = route_pts(&g, 2);
        let l0 = g.layout.edge_label_pos[0].unwrap();
        let l1 = g.layout.edge_label_pos[1].unwrap();
        let l2 = g.layout.edge_label_pos[2].unwrap();
        assert!(l0.1 > r0[0].1, "above caption is higher in y-up frame");
        assert!(l1.1 < r1[0].1, "below caption is lower in y-up frame");
        assert!((l2.1 - r2[0].1).abs() < 1e-6, "center caption on wire");
        assert_deterministic(source, Engine::Sequence2);
    }

    #[test]
    fn slanted_edges_are_routed_and_shared_rows_align() {
        let source = "digraph S { a; b; c; \
            a -> b [label=\"slant\", \"sequence-slanted\"=\"true\", \"sequence-drop\"=\"80\"]; \
            a -> b [label=\"shared1\", \"sequence-row\"=\"4\"]; \
            a -> c [label=\"shared2\", \"sequence-row\"=\"4\"] }";
        let g = run(source);
        let r0 = route_pts(&g, 0);
        assert_eq!(r0.len(), 2);
        assert!(r0[0].1 > r0[1].1);
        assert_eq!(edge_attr(&g, 0, "sequence-route-kind"), "slanted");
        assert_eq!(edge_attr(&g, 0, "sequence-slanted"), "true");
        let r1 = route_pts(&g, 1);
        let r2 = route_pts(&g, 2);
        assert_eq!(r1[0].1, r2[0].1, "shared row dispatch y equal");
        assert_eq!(edge_attr(&g, 1, "sequence-row-index"), "4");
        assert_eq!(edge_attr(&g, 2, "sequence-row-index"), "4");
        assert_deterministic(source, Engine::Sequence2);
    }

    #[test]
    fn target_width_compresses_and_can_turn_last_loop_inward() {
        let natural_src = "digraph S { a; b; \
            a -> b [label=\"m\"]; \
            b -> b [label=\"a long self call label\"] }";
        let natural = run(natural_src);
        let natural_w: f64 = natural
            .attr(&[], AttrCat::Graph, "sequence-layout-width")
            .expect("width")
            .parse()
            .unwrap();
        let limited = run("digraph S { a; b; \
            a -> b [label=\"m\"]; \
            b -> b [label=\"a long self call label\"]; \
            \"sequence-width\"=\"220\" }");
        assert_eq!(
            limited
                .attr(&[], AttrCat::Graph, "sequence-width-limited")
                .unwrap(),
            "true"
        );
        assert!(
            limited
                .attr(&[], AttrCat::Graph, "sequence-width-exceeded")
                .is_some()
        );
        let limited_w: f64 = limited
            .attr(&[], AttrCat::Graph, "sequence-layout-width")
            .expect("width")
            .parse()
            .unwrap();
        assert!(
            limited_w <= natural_w + 1e-6,
            "width target must not enlarge layout ({limited_w} vs {natural_w})"
        );
        assert_deterministic(
            "digraph S { a; b; a -> b [label=\"m\"]; b -> b [label=\"a long self call label\"]; \"sequence-width\"=\"220\" }",
            Engine::Sequence2,
        );
    }

    #[test]
    fn interval_role_node_and_underscore_attributes() {
        let source = "digraph S { a; b; \
            a -> b [label=\"m1\", \"sequence_kind\"=\"async\", \"sequence_drop\"=\"70\"]; \
            b -> a [label=\"m2\"]; \
            iv [\"sequence_role\"=\"interval\", \"sequence_actor\"=\"a\", \"sequence_start_row\"=\"0\", \"sequence_end_row\"=\"1\"] }";
        let g = run(source);
        assert_eq!(node_attr(&g, "iv", "sequence-role-resolved"), "interval");
        let x0: f64 = node_attr(&g, "iv", "sequence-bracket-x0").parse().unwrap();
        let x1: f64 = node_attr(&g, "iv", "sequence-bracket-x1").parse().unwrap();
        let y0: f64 = node_attr(&g, "iv", "sequence-bracket-y0").parse().unwrap();
        let y1: f64 = node_attr(&g, "iv", "sequence-bracket-y1").parse().unwrap();
        assert!(x0 < x1 && y0 < y1, "interval node bracket geometry");
        let r = route_pts(&g, 0);
        assert_ne!(r[0].1, r[1].1, "underscore kind async is slanted");
        assert_deterministic(source, Engine::Sequence2);
    }

    #[test]
    fn cli_renders_sequence2_svg() {
        use std::io::Write;
        use std::process::{Command, Stdio};
        let mut child = Command::new(env!("CARGO_BIN_EXE_dot"))
            .args(["-Ksequence2", "-Tsvg"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn dot");
        child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(
                b"digraph S { a; b; a -> b [label=\"m\", \"sequence-kind\"=\"async\"]; b -> b [label=\"self\"] }",
            )
            .unwrap();
        let out = child.wait_with_output().expect("dot output");
        assert!(
            out.status.success(),
            "dot failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let svg = String::from_utf8_lossy(&out.stdout);
        assert!(svg.contains("<svg"), "expected svg: {svg}");
    }
}

#[cfg(feature = "layout-structured")]
mod legacy_sequence {
    use super::*;

    #[test]
    fn notes_spans_and_lifelines_are_placed() {
        let source = "digraph S { \
            a; b; \
            note1 [\"sequence-role\"=\"note\", \"sequence-actor\"=\"a\", \"sequence-row\"=\"1\", \"sequence-side\"=\"right\", shape=\"note\", label=\"memo\"]; \
            span1 [\"sequence-role\"=\"span\", \"sequence-actor\"=\"a\", \"sequence-start\"=\"0\", \"sequence-end\"=\"1\"]; \
            a -> b [label=\"m1\"]; \
            b -> a [label=\"m2\", \"sequence-activation\"=\"true\"] }";
        let mut g = parse_dot(source).expect("parse");
        gvc::layout(&mut g, Engine::Sequence).expect("sequence layout");
        let a = centered_pos(&g, "a");
        let b = centered_pos(&g, "b");
        let note = centered_pos(&g, "note1");
        let span = centered_pos(&g, "span1");
        assert_eq!(a.1, b.1);
        assert!(a.0 < b.0, "actors remain one row");
        for (name, p) in [("note", note), ("span", span)] {
            assert_finite(p.0, name);
            assert_finite(p.1, name);
        }
        assert!(note.0 > a.0, "right-side note beside actor a");
        assert!(note.1 < a.1, "note scheduled at row 1 below headers");
        assert_eq!(node_attr(&g, "note1", "sequence-role-resolved"), "note");
        assert_eq!(node_attr(&g, "span1", "sequence-role-resolved"), "span");
        let sw: f64 = node_attr(&g, "span1", "sequence-span-width")
            .parse()
            .unwrap();
        assert!(sw >= 12.0);
        let sy0: f64 = node_attr(&g, "span1", "sequence-span-y0").parse().unwrap();
        let sy1: f64 = node_attr(&g, "span1", "sequence-span-y1").parse().unwrap();
        assert!(sy1 > sy0, "span box has positive height in y-up frame");
        assert!(!node_attr(&g, "a", "sequence-lifeline-x").is_empty());
        assert!(
            edge_attr(&g, 1, "sequence-span-x1").parse::<f64>().unwrap()
                > edge_attr(&g, 1, "sequence-span-x0").parse::<f64>().unwrap()
        );
        assert_deterministic(source, Engine::Sequence);
    }

    #[test]
    fn cluster_groups_wrap_members() {
        let source = "digraph S { \
            c; \
            subgraph cluster_session { label=\"Session\"; a; b; a -> b [label=\"in group\"] } \
            a -> c [label=\"out\"] }";
        let mut g = parse_dot(source).expect("parse");
        gvc::layout(&mut g, Engine::Sequence).expect("sequence layout");
        assert_eq!(g.layout.cluster_paths.len(), 1);
        assert_eq!(g.layout.cluster_paths[0], vec![0]);
        let geom = &g.layout.clusters[0];
        let (lo, hi) = geom.bb;
        assert!(lo.0 < hi.0 && lo.1 < hi.1);
        let a = centered_pos(&g, "a");
        let b = centered_pos(&g, "b");
        for p in [a, b] {
            assert!(p.0 > lo.0 && p.0 < hi.0, "member x inside cluster");
            assert!(p.1 > lo.1 && p.1 < hi.1, "member y inside cluster");
        }
        assert!(geom.label_pos.is_some(), "group label placed");
        assert!(geom.label_dimen.is_some(), "group label measured");
        assert_deterministic(source, Engine::Sequence);
    }

    #[test]
    fn legacy_core_layout_is_unchanged() {
        let source = "digraph S { a; b; c; a -> b [label=\"m1\"]; b -> c [label=\"m2\"]; a -> a [label=\"self\"] }";
        let mut g = parse_dot(source).expect("parse");
        gvc::layout(&mut g, Engine::Sequence).expect("sequence layout");
        let (a, b, c) = (
            centered_pos(&g, "a"),
            centered_pos(&g, "b"),
            centered_pos(&g, "c"),
        );
        assert_eq!(a.1, b.1);
        assert_eq!(b.1, c.1);
        assert!(a.0 < b.0 && b.0 < c.0);
        assert!(b.0 - a.0 >= 150.0 - 1e-6);
        assert!(c.0 - b.0 >= 150.0 - 1e-6);
        let e0 = route_pts(&g, 0);
        assert!(e0[0].1 < a.1);
        assert_eq!(e0[0].1, e0[1].1);
        assert!(g.layout.edge_label_set[1]);
        assert_deterministic(source, Engine::Sequence);
    }
}

#[test]
fn sequence2_registry_and_provider_metadata() {
    let alg = schema_gen::algorithm("sequence2").expect("sequence2 registered");
    assert_eq!(alg.family, "sequence");
    assert_eq!(alg.provider, "layout-sequence2");
    assert!(alg.open, "sequence2 accepts open options");
    assert!(schema_gen::ALGORITHM_NAMES.contains(&"sequence2"));
    let manifest = include_str!("../Cargo.toml");
    assert!(manifest.contains("layout-sequence2 = ["));
    #[cfg(feature = "layout-sequence2")]
    {
        assert_eq!(
            Engine::parse("sequence2").map(|e| e.name()),
            Some("sequence2")
        );
        assert!(
            gvc::layout_plugin_list()
                .split(' ')
                .all(|name| name != "sequence2")
        );
    }
    #[cfg(not(feature = "layout-sequence2"))]
    {
        assert!(Engine::parse("sequence2").is_none());
    }
}
