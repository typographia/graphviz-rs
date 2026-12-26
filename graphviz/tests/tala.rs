#![cfg(feature = "layout-tala")]
//! TALA engine tests (plain-graph core).  Pixel parity with D2's full TALA
//! optimizer/OVG/labeling stack is out of scope; the fixture checks below
//! assert the structural rank/direction/order relations from
//! /home/nzinfo/gv-rs-work/tala-analysis/fixtures/*.seed1.json for equivalent
//! DOT graphs with \`tala-seeds="1"\`.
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

fn centers(g: &Graph) -> BTreeMap<String, Pt> {
    let mut out = BTreeMap::new();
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

fn assert_same_positions(a: &Graph, b: &Graph) {
    let (ca, cb) = (centers(a), centers(b));
    assert_eq!(ca.len(), cb.len());
    for (name, pa) in &ca {
        let pb = cb.get(name).expect("node present in both");
        assert!(
            (pa.0 - pb.0).abs() < 1e-6 && (pa.1 - pb.1).abs() < 1e-6,
            "node {name}: {pa:?} != {pb:?}"
        );
    }
}

fn assert_diff_positions(a: &Graph, b: &Graph) {
    let (ca, cb) = (centers(a), centers(b));
    let differs = ca.iter().any(|(name, pa)| {
        let pb = cb.get(name).expect("node present in both");
        (pa.0 - pb.0).abs() > 1e-6 || (pa.1 - pb.1).abs() > 1e-6
    });
    assert!(differs, "expected seed candidates to differ");
}

fn node_boxes(g: &Graph) -> Vec<(usize, (Pt, Pt))> {
    (0..g.iter_nodes().count())
        .map(|id| {
            let geom = g.layout.node_geom[id].expect("node geometry");
            (id, geom.bb)
        })
        .collect()
}

fn boxes_overlap(a: (Pt, Pt), b: (Pt, Pt)) -> bool {
    a.0.0 < b.1.0 - 1e-6 && b.0.0 < a.1.0 - 1e-6 && a.0.1 < b.1.1 - 1e-6 && b.0.1 < a.1.1 - 1e-6
}

fn edge_label_records(g: &Graph) -> Vec<graphviz::layout::support::nodeinit::EdgeLabelRecords> {
    let mut diag = graphviz::layout::Diagnostics::default();
    graphviz::layout::support::nodeinit::init_edges(g, &mut diag)
}

fn label_rect(pos: Pt, dimen: Pt) -> (Pt, Pt) {
    (
        (pos.0 - dimen.0 / 2.0, pos.1 - dimen.1 / 2.0),
        (pos.0 + dimen.0 / 2.0, pos.1 + dimen.1 / 2.0),
    )
}

fn node_center(id: usize, boxes: &[(usize, (Pt, Pt))]) -> Pt {
    let bb = boxes
        .iter()
        .find(|(nid, _)| *nid == id)
        .expect("node box")
        .1;
    ((bb.0.0 + bb.1.0) / 2.0, (bb.0.1 + bb.1.1) / 2.0)
}

fn route_midpoint_published(route: &[Pt]) -> Pt {
    if route.is_empty() {
        return (0.0, 0.0);
    }
    if route.len() == 1 {
        return route[0];
    }
    let mut total = 0.0;
    for seg in route.windows(2) {
        total += ((seg[1].0 - seg[0].0).powi(2) + (seg[1].1 - seg[0].1).powi(2)).sqrt();
    }
    let target = total / 2.0;
    let mut acc = 0.0;
    for seg in route.windows(2) {
        let len = ((seg[1].0 - seg[0].0).powi(2) + (seg[1].1 - seg[0].1).powi(2)).sqrt();
        if len <= 1e-9 {
            continue;
        }
        if acc + len >= target - 1e-9 {
            let t = ((target - acc) / len).clamp(0.0, 1.0);
            return (
                seg[0].0 + (seg[1].0 - seg[0].0) * t,
                seg[0].1 + (seg[1].1 - seg[0].1) * t,
            );
        }
        acc += len;
    }
    route[route.len() - 1]
}

fn point_route_distance(pos: Pt, route: &[Pt]) -> f64 {
    if route.is_empty() {
        return f64::INFINITY;
    }
    if route.len() == 1 {
        return ((pos.0 - route[0].0).powi(2) + (pos.1 - route[0].1).powi(2)).sqrt();
    }
    let mut best = f64::INFINITY;
    for seg in route.windows(2) {
        let (a, b) = (seg[0], seg[1]);
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        let denom = dx * dx + dy * dy;
        let t = if denom <= 1e-12 {
            0.0
        } else {
            (((pos.0 - a.0) * dx + (pos.1 - a.1) * dy) / denom).clamp(0.0, 1.0)
        };
        let q = (a.0 + dx * t, a.1 + dy * t);
        let d = ((pos.0 - q.0).powi(2) + (pos.1 - q.1).powi(2)).sqrt();
        if d < best {
            best = d;
        }
    }
    best
}

fn label_overlap_objective(g: &Graph, labels: &[(usize, Pt, Pt)]) -> f64 {
    let boxes = node_boxes(g);
    let routes: Vec<Vec<Pt>> = (0..g.edges.len()).map(|ei| route_vertices(g, ei)).collect();
    let mut cost = 0.0;
    for &(edge_idx, pos, dimen) in labels {
        let rect = label_rect(pos, dimen);
        let padded = (
            (rect.0.0 - 5.0, rect.0.1 - 5.0),
            (rect.1.0 + 5.0, rect.1.1 + 5.0),
        );
        for &(_, bb) in &boxes {
            if boxes_overlap(rect, bb) {
                cost += 1.0;
            } else if boxes_overlap(padded, bb) {
                cost += 0.25;
            }
        }
        for (oi, route) in routes.iter().enumerate() {
            if oi == edge_idx {
                continue;
            }
            let hits = route
                .windows(2)
                .map(|seg| {
                    (
                        segment_enters_box(seg[0], seg[1], padded),
                        segment_enters_box(seg[0], seg[1], rect),
                    )
                })
                .fold((false, false), |acc, x| (acc.0 || x.0, acc.1 || x.1));
            if hits.1 {
                cost += 0.5;
            } else if hits.0 {
                cost += 0.1;
            }
        }
    }
    for i in 0..labels.len() {
        for j in i + 1..labels.len() {
            let a = label_rect(labels[i].1, labels[i].2);
            let b = label_rect(labels[j].1, labels[j].2);
            if boxes_overlap(a, b) {
                cost += 2.0;
            } else {
                let ap = ((a.0.0 - 5.0, a.0.1 - 5.0), (a.1.0 + 5.0, a.1.1 + 5.0));
                let bp = ((b.0.0 - 5.0, b.0.1 - 5.0), (b.1.0 + 5.0, b.1.1 + 5.0));
                if boxes_overlap(ap, b) || boxes_overlap(bp, a) {
                    cost += 0.5;
                }
            }
        }
    }
    cost
}

fn segment_enters_box(a: Pt, b: Pt, bb: (Pt, Pt)) -> bool {
    let eps = 1e-5;
    let (x0, x1) = (bb.0.0 + eps, bb.1.0 - eps);
    let (y0, y1) = (bb.0.1 + eps, bb.1.1 - eps);
    if x0 >= x1 || y0 >= y1 {
        return false;
    }
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let mut tmin = 0.0f64;
    let mut tmax = 1.0f64;
    for (p, q) in [
        (dx, x1 - a.0),
        (-dx, a.0 - x0),
        (dy, y1 - a.1),
        (-dy, a.1 - y0),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return false;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                if t > tmax {
                    return false;
                }
                tmin = tmin.max(t);
            } else {
                if t < tmin {
                    return false;
                }
                tmax = tmax.min(t);
            }
        }
    }
    tmax >= tmin
}

fn orientation(p: Pt, q: Pt, r: Pt) -> f64 {
    (q.1 - p.1) * (r.0 - p.0) - (q.0 - p.0) * (r.1 - p.1)
}

fn equal_signs(a: f64, b: f64) -> bool {
    (a > 0.0 && b > 0.0) || (a == 0.0 && b == 0.0) || (a < 0.0 && b < 0.0)
}

fn crossing(a: Pt, b: Pt, c: Pt, d: Pt) -> bool {
    let abc = orientation(a, b, c);
    let abd = orientation(a, b, d);
    if equal_signs(abc, abd) {
        return false;
    }
    let cda = orientation(c, d, a);
    let cdb = orientation(c, d, b);
    if equal_signs(cda, cdb) {
        return false;
    }
    if abc != 0.0 && abd != 0.0 && cda != 0.0 && cdb != 0.0 {
        return true;
    }
    if (a.0 == b.0 && (a.0 == c.0 || a.0 == d.0)) || (a.1 == b.1 && (a.1 == c.1 || a.1 == d.1)) {
        return false;
    }
    true
}

/// Recompute the TALA soft route penalty from published geometry: 0.5 per
/// extra bend, 3 per diagonal segment, 1 per segment-pair crossing.
fn recompute_penalty(g: &Graph) -> f64 {
    let routes: Vec<Vec<Pt>> = (0..g.edges.len()).map(|ei| route_vertices(g, ei)).collect();
    let mut penalty = 0.0;
    for route in &routes {
        penalty += route.len().saturating_sub(2) as f64 * 0.5;
        for seg in route.windows(2) {
            if seg[0].0 != seg[1].0 && seg[0].1 != seg[1].1 {
                penalty += 3.0;
            }
        }
    }
    for i in 0..routes.len() {
        for j in i + 1..routes.len() {
            let (ra, rb) = (&routes[i], &routes[j]);
            for a in 1..ra.len() {
                for b in 1..rb.len() {
                    if crossing(ra[a - 1], ra[a], rb[b - 1], rb[b]) {
                        penalty += 1.0;
                    }
                }
            }
        }
    }
    penalty
}

#[test]
fn engine_and_registry_declare_tala() {
    assert_eq!(Engine::parse("tala").map(Engine::name), Some("tala"));
    let alg = schema_gen::algorithm("tala").expect("tala registered");
    assert_eq!(alg.provider, "layout-tala");
    assert_eq!(alg.family, "layered");
    assert!(alg.open);
    let seeds = alg
        .options
        .iter()
        .find(|o| o.name == "tala-seeds")
        .expect("tala-seeds option");
    assert_eq!(seeds.kind, "str");
    assert_eq!(seeds.default, "1,2,3");
    let manifest = include_str!("../Cargo.toml");
    assert!(manifest.contains("layout-tala = ["));
    // Like the other opt-in engines, TALA stays out of the reference plugin list.
    assert!(gvc::layout_plugin_list().split(' ').all(|n| n != "tala"));
}

#[test]
fn seeds_defaults_parse_dedupe_and_limits() {
    let plain = "digraph G { a -> b; a -> c; b -> d; c -> d }";
    let default = run(plain);
    let explicit = run("digraph G { \"tala-seeds\"=\"1,2,3\"; a -> b; a -> c; b -> d; c -> d }");
    assert_same_positions(&default, &explicit);

    let spaces =
        run("digraph G { \"tala-seeds\"=\" 1 , 2 , 3 \"; a -> b; a -> c; b -> d; c -> d }");
    assert_same_positions(&default, &spaces);

    let dedup = run("digraph G { \"tala-seeds\"=\"1,1,2,2,3,1\"; a -> b; a -> c; b -> d; c -> d }");
    assert_same_positions(&default, &dedup);

    let negative = run("digraph G { \"tala-seeds\"=\"-1,2\"; a -> b }");
    assert_eq!(negative.layout.pos.len(), 2);

    let raw64 = vec!["1"; 65].join(",");
    let msg = failure_message(&format!("digraph G {{ \"tala-seeds\"=\"{raw64}\"; a }}"));
    assert!(msg.contains("at most 64 seed entries"), "{msg}");
    let unique17 = (1..=17)
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let msg = failure_message(&format!("digraph G {{ \"tala-seeds\"=\"{unique17}\"; a }}"));
    assert!(msg.contains("at most 16 unique seeds"), "{msg}");
    let msg = failure_message("digraph G { \"tala-seeds\"=\"1,bogus\"; a }");
    assert!(msg.contains("invalid tala seed at index 1"), "{msg}");
    let msg = failure_message("digraph G { \"tala-seeds\"=\"\"; a }");
    assert!(msg.contains("invalid tala seed"), "{msg}");

    // 64 raw entries with at most 16 unique seeds is accepted.
    let repeated64 = vec!["1"; 64].join(",");
    let ok = run(&format!(
        "digraph G {{ \"tala-seeds\"=\"{repeated64}\"; a -> b }}"
    ));
    assert_eq!(ok.layout.pos.len(), 2);
}

#[test]
fn tala_layout_is_deterministic() {
    let source = "digraph G { a -> b; a -> c; a -> d; b -> c; c -> e; d -> e; b -> e }";
    let a = run(source);
    let b = run(source);
    assert_same_positions(&a, &b);
    for ei in 0..a.edges.len() {
        let (va, vb) = (route_vertices(&a, ei), route_vertices(&b, ei));
        assert_eq!(va.len(), vb.len());
        for (pa, pb) in va.iter().zip(vb.iter()) {
            assert!((pa.0 - pb.0).abs() < 1e-6 && (pa.1 - pb.1).abs() < 1e-6);
        }
    }
}

#[test]
fn seeds_differ_and_lower_score_selected() {
    // Distinct seed streams still produce distinct placements.  The placement
    // optimizer improves seed 2's candidate to tie seed 1's penalty (was 8
    // bends before the optimizer, now 6); exact ties favour the later seed.
    let template = "digraph G { \"tala-seeds\"=\"SEEDS\"; a -> b; a -> c; a -> d; b [label=\"bbbbbbbb\"]; c -> f; b -> f; d -> g; f -> g }";
    let s1 = run(&template.replace("SEEDS", "1"));
    let s2 = run(&template.replace("SEEDS", "2"));
    assert_diff_positions(&s1, &s2);
    let p1 = recompute_penalty(&s1);
    let p2 = recompute_penalty(&s2);
    assert!(p1 <= p2, "seed1 penalty {p1} should not exceed seed2 {p2}");
    let chosen_tie = run(&template.replace("SEEDS", "2,1"));
    assert_same_positions(&chosen_tie, &s1);
    assert_eq!(recompute_penalty(&chosen_tie), p1);

    // On a graph where optimized candidates still differ, P4 crossing-aware
    // OVG routing lets seed 2 reach the same route penalty as seed 1 (it was
    // 7 vs 6 before P4). The placements differ, and configured order resolves
    // the exact tie deterministically.
    let lower = "digraph G { \"tala-seeds\"=\"SEEDS\"; a -> b; a -> c; a -> d; b -> e; c -> e; d -> f; e -> g; f -> g }";
    let l1 = run(&lower.replace("SEEDS", "1"));
    let l2 = run(&lower.replace("SEEDS", "2"));
    assert_diff_positions(&l1, &l2);
    let pl1 = recompute_penalty(&l1);
    let pl2 = recompute_penalty(&l2);
    assert!(
        pl1 <= pl2,
        "seed1 penalty {pl1} should not exceed seed2 {pl2}"
    );
    let chosen = run(&lower.replace("SEEDS", "2,1"));
    assert_same_positions(&chosen, &l1);
    assert_eq!(recompute_penalty(&chosen), pl1);
}

#[test]
fn tie_selection_favours_later_configured_seed() {
    let template = "digraph G { \"tala-seeds\"=\"SEEDS\"; a -> b; a -> c; b -> d; c -> d }";
    let s1 = run(&template.replace("SEEDS", "1"));
    let s3 = run(&template.replace("SEEDS", "3"));
    assert_diff_positions(&s1, &s3);
    // Both symmetric candidates have equal score; later configured index wins.
    let later_3 = run(&template.replace("SEEDS", "1,3"));
    assert_same_positions(&later_3, &s3);
    let later_1 = run(&template.replace("SEEDS", "3,1"));
    assert_same_positions(&later_1, &s1);
}

#[test]
fn direction_changes_axis_and_boxes_do_not_overlap() {
    let down = run("digraph G { a -> b; a -> c; b -> d; c -> d }");
    let up = run("digraph G { direction=up; \"tala-seeds\"=1; a -> b; a -> c; b -> d; c -> d }");
    let right =
        run("digraph G { direction=right; \"tala-seeds\"=1; a -> b; a -> c; b -> d; c -> d }");
    let left =
        run("digraph G { direction=left; \"tala-seeds\"=1; a -> b; a -> c; b -> d; c -> d }");
    let cd = centers(&down);
    let cu = centers(&up);
    let cr = centers(&right);
    let cl = centers(&left);
    // down: ranks increase as y decreases (y-up); right: ranks increase in x.
    assert!(cd["a"].1 > cd["b"].1 && cd["b"].1 > cd["d"].1);
    assert!((cd["b"].1 - cd["c"].1).abs() < 1e-6);
    assert!(cu["a"].1 < cu["b"].1 && cu["b"].1 < cu["d"].1);
    assert!(cr["a"].0 < cr["b"].0 && cr["b"].0 < cr["d"].0);
    assert!((cr["b"].0 - cr["c"].0).abs() < 1e-6);
    assert!(cl["a"].0 > cl["b"].0 && cl["b"].0 > cl["d"].0);

    // Node boxes from measured dimensions never overlap.
    let g = run(
        "digraph G { a [label=\"long label\"]; b; c; d; e; f; g; a -> b; a -> c; b -> d; c -> d; e -> f }",
    );
    let boxes = node_boxes(&g);
    assert_eq!(boxes.len(), 7);
    for i in 0..boxes.len() {
        let (id_a, bb_a) = boxes[i];
        assert!(
            bb_a.1.0 > bb_a.0.0 && bb_a.1.1 > bb_a.0.1,
            "valid box for node {id_a}"
        );
        for &(id_b, bb_b) in &boxes[i + 1..] {
            assert!(
                !boxes_overlap(bb_a, bb_b),
                "nodes {id_a} and {id_b} overlap: {bb_a:?} {bb_b:?}"
            );
        }
    }
}

fn check_routes_orthogonal_and_clear(g: &Graph) {
    let boxes = node_boxes(g);
    for (ei, edge) in g.edges.iter().enumerate() {
        let pts = route_vertices(g, ei);
        assert!(pts.len() >= 2, "edge {ei} has a route");
        for seg in pts.windows(2) {
            let axis_h = (seg[0].1 - seg[1].1).abs() < 1e-5;
            let axis_v = (seg[0].0 - seg[1].0).abs() < 1e-5;
            assert!(
                axis_h || axis_v,
                "edge {ei} segment not axis aligned: {:?}",
                seg
            );
            for &(id, bb) in &boxes {
                if id == edge.tail || id == edge.head {
                    continue;
                }
                assert!(
                    !segment_enters_box(seg[0], seg[1], bb),
                    "edge {ei} enters non-endpoint node {id}: {:?} vs {bb:?}",
                    seg
                );
            }
        }
    }
}

#[test]
fn routes_are_orthogonal_and_avoid_non_endpoint_nodes() {
    for source in [
        "digraph G { a -> b; a -> c; b -> d; c -> d }",
        "digraph G { \"tala-seeds\"=1; a -> b; a -> c; a -> d; b -> d; c -> d }",
        "digraph G { direction=right; \"tala-seeds\"=1; a -> b; a -> c; b -> d; c -> d }",
        "digraph G { a -> b; b -> c; c -> a; a -> d; d -> c }",
        "digraph G { a [label=\"wide node\"]; a -> b [label=\"edge label\"]; b -> c }",
    ] {
        let g = run(source);
        check_routes_orthogonal_and_clear(&g);
    }
}

#[test]
fn edge_labels_are_placed_and_supplied() {
    let g = run("digraph G { a -> b [label=\"hello\"]; b -> c }");
    assert!(g.layout.edge_label_set[0]);
    let pos = g.layout.edge_label_pos[0].expect("label position");
    assert!(pos.0.is_finite() && pos.1.is_finite());
    assert!(!g.layout.edge_label_set[1]);
    assert!(g.layout.edge_label_pos[1].is_none());
}

#[test]
fn structural_fixture_chain() {
    // fixtures/chain.seed1.json: a -> b -> c, straight vertical chain.
    let g = run("digraph chain { \"tala-seeds\"=\"1\"; a -> b -> c }");
    let c = centers(&g);
    assert!(c["a"].1 > c["b"].1 && c["b"].1 > c["c"].1);
    assert!((c["a"].0 - c["b"].0).abs() < 1e-6);
    assert!((c["b"].0 - c["c"].0).abs() < 1e-6);
    for ei in 0..g.edges.len() {
        let pts = route_vertices(&g, ei);
        assert_eq!(pts.len(), 2, "chain edge {ei} should stay straight");
        assert!((pts[0].0 - pts[1].0).abs() < 1e-6);
    }
    check_routes_orthogonal_and_clear(&g);
}

#[test]
fn structural_fixture_diamond() {
    // fixtures/diamond.seed1.json: a above b/c above d, b left of c, d centered.
    let g = run("digraph diamond { \"tala-seeds\"=\"1\"; a -> b; a -> c; b -> d; c -> d }");
    let c = centers(&g);
    assert!(c["a"].1 > c["b"].1 && c["b"].1 > c["d"].1);
    assert!((c["b"].1 - c["c"].1).abs() < 1e-6);
    assert!(c["b"].0 < c["c"].0, "b left of c for seed 1");
    assert!((c["d"].0 - c["a"].0).abs() < 1e-6, "d aligned under a");
    assert!((c["d"].0 - (c["b"].0 + c["c"].0) / 2.0).abs() < 1e-6);
    check_routes_orthogonal_and_clear(&g);
}

#[test]
fn structural_fixture_right_branch() {
    // fixtures/right_branch.seed1.json: direction right, a -> b/c -> d along x.
    let g = run(
        "digraph right_branch { direction=right; \"tala-seeds\"=\"1\"; a -> b; a -> c; b -> d; c -> d }",
    );
    let c = centers(&g);
    assert!(c["a"].0 < c["b"].0 && c["b"].0 < c["d"].0);
    assert!((c["b"].0 - c["c"].0).abs() < 1e-6);
    assert!(c["b"].1 > c["c"].1, "b above c for seed 1");
    let ymid = (c["b"].1 + c["c"].1) / 2.0;
    assert!((c["d"].1 - ymid).abs() < 1e-6, "d between b and c");
    check_routes_orthogonal_and_clear(&g);
}

#[test]
fn structural_fixture_fork_skip() {
    // fixtures/fork_skip.seed1.json: diamond plus skip a -> d; 3 ranks and the
    // skip route detours around the outside of the node boxes.
    let g =
        run("digraph fork_skip { \"tala-seeds\"=\"1\"; a -> b; a -> c; a -> d; b -> d; c -> d }");
    let c = centers(&g);
    assert!(c["a"].1 > c["b"].1 && c["b"].1 > c["d"].1);
    assert!((c["b"].1 - c["c"].1).abs() < 1e-6);
    assert!(c["b"].0 < c["c"].0);
    let skip = route_vertices(&g, 2); // A -> D is the third input edge.
    assert!(skip.len() >= 4, "skip edge detours: {skip:?}");
    let boxes = node_boxes(&g);
    let min_x = boxes
        .iter()
        .map(|(_, bb)| bb.0.0)
        .fold(f64::INFINITY, f64::min);
    let max_x = boxes
        .iter()
        .map(|(_, bb)| bb.1.0)
        .fold(f64::NEG_INFINITY, f64::max);
    assert!(
        skip.iter()
            .any(|p| p.0 < min_x - 1e-6 || p.0 > max_x + 1e-6),
        "skip route goes around the outside: {skip:?} bounds {min_x}..{max_x}"
    );
    check_routes_orthogonal_and_clear(&g);
}

#[test]
fn cli_renders_tala_svg() {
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
        .write_all(b"digraph G { a -> b; a -> c; b -> d; c -> d }")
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

fn box_gap(a: (Pt, Pt), b: (Pt, Pt)) -> f64 {
    let dx = if a.1.0 < b.0.0 {
        b.0.0 - a.1.0
    } else if b.1.0 < a.0.0 {
        a.0.0 - b.1.0
    } else {
        0.0
    };
    let dy = if a.1.1 < b.0.1 {
        b.0.1 - a.1.1
    } else if b.1.1 < a.0.1 {
        a.0.1 - b.1.1
    } else {
        0.0
    };
    (dx * dx + dy * dy).sqrt()
}

fn proper_cross(a: Pt, b: Pt, c: Pt, d: Pt) -> bool {
    let opp = |x: f64, y: f64| (x > 1e-7 && y < -1e-7) || (x < -1e-7 && y > 1e-7);
    let o1 = orientation(a, b, c);
    let o2 = orientation(a, b, d);
    let o3 = orientation(c, d, a);
    let o4 = orientation(c, d, b);
    opp(o1, o2) && opp(o3, o4)
}

/// Placement-proxy objective used to compare optimized geometry with an
/// analytically reconstructed unoptimized baseline: edge boundary length,
/// one turn-unit per cross-axis-misaligned edge, and straight-line crossings.
fn placement_proxy(boxes: &[(usize, (Pt, Pt))], g: &Graph) -> f64 {
    let mut map = BTreeMap::new();
    for &(id, bb) in boxes {
        map.insert(id, bb);
    }
    let centers: Vec<Pt> = (0..map.len())
        .map(|id| {
            let bb = map[&id];
            ((bb.0.0 + bb.1.0) / 2.0, (bb.0.1 + bb.1.1) / 2.0)
        })
        .collect();
    let mut cost = 0.0;
    for edge in &g.edges {
        let a = map[&edge.tail];
        let b = map[&edge.head];
        if edge.tail != edge.head {
            cost += box_gap(a, b);
        }
        if edge.tail != edge.head && (centers[edge.tail].0 - centers[edge.head].0).abs() > 0.5 {
            cost += 60.0;
        }
    }
    for i in 0..g.edges.len() {
        let ei = &g.edges[i];
        if ei.tail == ei.head {
            continue;
        }
        for j in i + 1..g.edges.len() {
            let ej = &g.edges[j];
            if ej.tail == ej.head
                || ej.tail == ei.tail
                || ej.tail == ei.head
                || ej.head == ei.tail
                || ej.head == ei.head
            {
                continue;
            }
            if proper_cross(
                centers[ei.tail],
                centers[ei.head],
                centers[ej.tail],
                centers[ej.head],
            ) {
                cost += 60.0;
            }
        }
    }
    cost
}

/// Unoptimized baseline placement of `a -> b/c`, `b -> d -> e`: every rank is
/// centred independently at cross 0 with NodeGap=20 and ConnectedNodeGap=60.
fn analytic_baseline_boxes(g: &Graph, names: &[&str]) -> Vec<(usize, (Pt, Pt))> {
    let mut ids = BTreeMap::new();
    let mut dims = BTreeMap::new();
    for (id, _node) in g.iter_nodes() {
        ids.insert(g.node_name(id).to_string(), id);
        let bb = g.layout.node_geom[id].expect("node geometry").bb;
        dims.insert(
            g.node_name(id).to_string(),
            (bb.1.0 - bb.0.0, bb.1.1 - bb.0.1),
        );
    }
    let gap = 20.0;
    let flow_gap = 60.0;
    let rank_of = |name: &str| match name {
        "a" => 0,
        "b" | "c" => 1,
        "d" => 2,
        _ => 3,
    };
    let mut rank_height = [0.0f64; 4];
    for &name in names {
        let r = rank_of(name);
        rank_height[r] = rank_height[r].max(dims[name].1);
    }
    let mut flow_center = [0.0f64; 4];
    let mut cursor = 0.0;
    for r in 0..4 {
        flow_center[r] = cursor + rank_height[r] / 2.0;
        cursor += rank_height[r] + flow_gap;
    }
    let (wb, wc) = (dims["b"].0, dims["c"].0);
    let mut cross = BTreeMap::new();
    cross.insert("a", 0.0);
    cross.insert("b", -(wc + gap) / 2.0);
    cross.insert("c", (wb + gap) / 2.0);
    cross.insert("d", 0.0);
    cross.insert("e", 0.0);
    names
        .iter()
        .map(|&name| {
            let (w, h) = dims[name];
            let r = rank_of(name);
            let cx = cross[name];
            let cy = flow_center[r];
            let id = ids[name];
            (
                id,
                ((cx - w / 2.0, cy - h / 2.0), (cx + w / 2.0, cy + h / 2.0)),
            )
        })
        .collect()
}

#[test]
fn optimizer_improves_multirank_placement_objective() {
    let g = run("digraph G { \"tala-seeds\"=\"1\"; a -> b; a -> c; b -> d; d -> e }");
    let optimized = node_boxes(&g);
    let names = ["a", "b", "c", "d", "e"];
    let baseline = analytic_baseline_boxes(&g, &names);
    let baseline_cost = placement_proxy(&baseline, &g);
    let optimized_cost = placement_proxy(&optimized, &g);
    assert!(
        optimized_cost < baseline_cost - 1e-6,
        "optimizer objective {optimized_cost} should improve baseline {baseline_cost}"
    );
    // The chain branch aligns b -> d -> e into straight orthogonal routes.
    let cf = centers(&g);
    assert!((cf["d"].0 - cf["b"].0).abs() < 1e-6);
    assert!((cf["e"].0 - cf["d"].0).abs() < 1e-6);
    for ei in 2..4 {
        let pts = route_vertices(&g, ei);
        assert_eq!(pts.len(), 2, "aligned chain edge {ei} should be straight");
    }
    check_routes_orthogonal_and_clear(&g);
}

#[test]
fn optimizer_keeps_boxes_clear_and_routes_orthogonal() {
    let sources = [
        "digraph G { \"tala-seeds\"=\"1\"; a -> b; a -> c; b -> d; d -> e; a [label=\"wide node\"] }",
        "digraph G { direction=right; \"tala-seeds\"=\"1\"; a -> b; a -> c; b -> d; d -> e }",
        "digraph G { \"tala-seeds\"=\"1,2,3\"; a -> b; a -> c; a -> d; b [label=\"bbbbbbbb\"]; c -> f; b -> f; d -> g; f -> g }",
    ];
    for source in sources {
        let g = run(source);
        let boxes = node_boxes(&g);
        for i in 0..boxes.len() {
            for &(id_b, bb_b) in &boxes[i + 1..] {
                assert!(
                    !boxes_overlap(boxes[i].1, bb_b),
                    "nodes {} and {} overlap: {:?} {bb_b:?}",
                    boxes[i].0,
                    id_b,
                    boxes[i].1
                );
            }
        }
        check_routes_orthogonal_and_clear(&g);
    }
}

#[test]
fn optimizer_is_deterministic_across_runs() {
    let source = "digraph G { \"tala-seeds\"=\"1,2,3\"; a -> b; a -> c; a -> d; b [label=\"wide label\"]; c -> f; b -> f; d -> g; f -> g; e -> h }";
    let a = run(source);
    let b = run(source);
    assert_same_positions(&a, &b);
    for ei in 0..a.edges.len() {
        let (va, vb) = (route_vertices(&a, ei), route_vertices(&b, ei));
        assert_eq!(va.len(), vb.len());
        for (pa, pb) in va.iter().zip(vb.iter()) {
            assert!((pa.0 - pb.0).abs() < 1e-6 && (pa.1 - pb.1).abs() < 1e-6);
        }
    }
}

#[test]
fn optimizer_seed_streams_can_differ() {
    let template = "digraph G { direction=right; \"tala-seeds\"=\"SEEDS\"; a -> b; a -> c; a -> d; b -> e; c -> e; d -> f; e -> f }";
    let seed1 = run(&template.replace("SEEDS", "1"));
    let seed2 = run(&template.replace("SEEDS", "2"));
    let seed3 = run(&template.replace("SEEDS", "3"));
    assert_diff_positions(&seed1, &seed2);
    assert_diff_positions(&seed1, &seed3);
}

#[test]
fn optimizer_preserves_rank_order_and_alignment() {
    let g =
        run("digraph G { \"tala-seeds\"=\"1\"; a -> b; a -> c; b -> d; c -> d; b -> e; e -> f }");
    let c = centers(&g);
    // Rank rows remain ordered and aligned after optimization/compaction.
    assert!(c["a"].1 > c["b"].1 && c["b"].1 > c["d"].1 && c["d"].1 > c["f"].1);
    assert!((c["b"].1 - c["c"].1).abs() < 1e-6);
    assert!((c["d"].1 - c["e"].1).abs() < 1e-6);
    let boxes = node_boxes(&g);
    for i in 0..boxes.len() {
        for &(_, bb_b) in &boxes[i + 1..] {
            assert!(!boxes_overlap(boxes[i].1, bb_b));
        }
    }
    check_routes_orthogonal_and_clear(&g);
}

#[test]
fn optimizer_bounds_work_on_larger_graph() {
    let mut source = String::from("digraph G { \"tala-seeds\"=\"1\";");
    for i in 0..30 {
        source.push_str(&format!("n{i};"));
    }
    for i in 0..30 {
        if i + 1 < 30 {
            source.push_str(&format!("n{i} -> n{};", i + 1));
        }
        if i + 2 < 30 && i % 3 != 0 {
            source.push_str(&format!("n{i} -> n{};", i + 2));
        }
        if i + 5 < 30 && i % 4 == 0 {
            source.push_str(&format!("n{i} -> n{};", i + 5));
        }
    }
    source.push('}');
    let start = std::time::Instant::now();
    let g = run(&source);
    let elapsed = start.elapsed();
    assert_eq!(g.iter_nodes().count(), 30);
    assert!(
        elapsed < std::time::Duration::from_secs(10),
        "30-node TALA optimization/routing took {elapsed:?}"
    );
    let _ = centers(&g);
    let boxes = node_boxes(&g);
    for i in 0..boxes.len() {
        let bb = boxes[i].1;
        assert!(
            bb.0.0.is_finite() && bb.0.1.is_finite() && bb.1.0.is_finite() && bb.1.1.is_finite()
        );
        for &(_, bb_b) in &boxes[i + 1..] {
            assert!(!boxes_overlap(bb, bb_b));
        }
    }
    check_routes_orthogonal_and_clear(&g);
}

#[test]
fn tala_polish_normalizes_gaps_and_aligns_single_child_chain() {
    let g =
        run("digraph G { \"tala-seeds\"=\"1\"; a [label=\"a very wide label\"]; a -> b; b -> c }");
    let c = centers(&g);
    let (a, b, cc) = (c["a"], c["b"], c["c"]);
    assert!(
        (a.0 - b.0).abs() < 1e-4,
        "a not centred over b: {a:?} {b:?}"
    );
    assert!(
        (b.0 - cc.0).abs() < 1e-4,
        "b not centred over c: {b:?} {cc:?}"
    );
    let mut by_y: Vec<(usize, (Pt, Pt))> = node_boxes(&g);
    by_y.sort_by(|x, y| y.1.0.1.total_cmp(&x.1.0.1));
    for w in by_y.windows(2) {
        let gap = w[0].1.0.1 - w[1].1.1.1;
        assert!(
            (gap - 60.0).abs() < 1e-4,
            "rank gap {gap} not normalized to 60"
        );
    }
    assert!(a.1 > b.1 && b.1 > cc.1);
}

#[test]
fn tala_polish_equidistance_and_symmetry() {
    let g = run(
        "digraph G { \"tala-seeds\"=\"1\"; a -> b; a -> c; a -> d; b [width=1.5]; d [width=2] }",
    );
    let c = centers(&g);
    let mut siblings = [
        ("b", c["b"], 1.5 * 72.0),
        ("c", c["c"], 0.75 * 72.0),
        ("d", c["d"], 2.0 * 72.0),
    ];
    siblings.sort_by(|x, y| x.1.0.total_cmp(&y.1.0));
    let gaps: Vec<f64> = (0..2)
        .map(|i| {
            (siblings[i + 1].1.0 - siblings[i].1.0) - (siblings[i].2 + siblings[i + 1].2) / 2.0
        })
        .collect();
    assert!(
        (gaps[0] - gaps[1]).abs() < 1e-4,
        "sibling gaps not equidistant: {gaps:?} order {:?}",
        siblings.map(|x| x.0)
    );
    assert!(gaps[0] >= 20.0 - 1e-4, "gap below NodeGap: {gaps:?}");
    // Parent aligns to a child centre; with three uneven children the
    // non-worsening gate keeps it on the middle child.
    let median_child_x = siblings[1].1.0;
    assert!(
        (c["a"].0 - median_child_x).abs() < 1e-4,
        "parent a not aligned to middle child: a={:?} median={median_child_x}",
        c["a"]
    );

    let g =
        run("digraph G { \"tala-seeds\"=\"1\"; a -> b; a -> c; b -> p; b -> q; c -> r; c -> s }");
    let c = centers(&g);
    let axis = c["a"].0;
    assert!(
        (c["b"].0 + c["c"].0 - 2.0 * axis).abs() < 1e-4,
        "b/c not mirrored: {:?} {:?}",
        c["b"],
        c["c"]
    );
    assert!(
        (c["p"].0 + c["s"].0 - 2.0 * axis).abs() < 1e-4,
        "p/s not mirrored"
    );
    assert!(
        (c["q"].0 + c["r"].0 - 2.0 * axis).abs() < 1e-4,
        "q/r not mirrored"
    );
    let gap_b = c["q"].0 - c["p"].0 - 0.75 * 72.0;
    let gap_c = c["s"].0 - c["r"].0 - 0.75 * 72.0;
    assert!(
        (gap_b - gap_c).abs() < 1e-4,
        "left/right sibling gaps differ: {gap_b} {gap_c}"
    );
}

#[test]
fn tala_prescale_spreads_multi_edge_ports_on_one_side() {
    let g = run("digraph G { direction=right; \"tala-seeds\"=\"1\"; a -> b; a -> c; a -> d }");
    let boxes: BTreeMap<usize, (Pt, Pt)> = node_boxes(&g).into_iter().collect();
    let a_box = boxes[&0];
    let mut ys: Vec<f64> = Vec::new();
    for ei in 0..3 {
        let verts = route_vertices(&g, ei);
        assert!(verts.len() >= 2, "edge {ei} route too short");
        let start = verts[0];
        let end = verts[verts.len() - 1];
        assert!(
            (start.0 - a_box.1.0).abs() < 1e-4,
            "edge {ei} src port not on a right side: {start:?} {a_box:?}"
        );
        assert!(
            start.1 >= a_box.0.1 - 1e-4 && start.1 <= a_box.1.1 + 1e-4,
            "edge {ei} port outside side: {start:?}"
        );
        ys.push(start.1);
        let tgt = ei + 1;
        let tb = boxes[&tgt];
        assert!(
            (end.0 - tb.0.0).abs() < 1e-4,
            "edge {ei} dst port not on target left side: {end:?} {tb:?}"
        );
    }
    ys.sort_by(|a, b| a.total_cmp(b));
    assert!(
        ys[0] < ys[1] - 1e-4 && ys[1] < ys[2] - 1e-4,
        "ports not distinct: {ys:?}"
    );
    assert!(
        ys[1] - ys[0] <= 40.0 + 1e-4 && ys[2] - ys[1] <= 40.0 + 1e-4,
        "ports exceed SideEdgeSpacing 40: {ys:?}"
    );
    check_routes_orthogonal_and_clear(&g);
}

fn node_bboxes_by_name(g: &Graph) -> BTreeMap<String, (Pt, Pt)> {
    let mut out = BTreeMap::new();
    for (id, _node) in g.iter_nodes() {
        let geom = g.layout.node_geom[id].expect("node geometry");
        out.insert(g.node_name(id).to_string(), geom.bb);
    }
    out
}

fn union_bbox(boxes: &[(Pt, Pt)]) -> (Pt, Pt) {
    assert!(!boxes.is_empty());
    let mut lo = (f64::INFINITY, f64::INFINITY);
    let mut hi = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for &(a, b) in boxes {
        lo.0 = lo.0.min(a.0);
        lo.1 = lo.1.min(a.1);
        hi.0 = hi.0.max(b.0);
        hi.1 = hi.1.max(b.1);
    }
    (lo, hi)
}

fn assert_components_separated(by_name: &BTreeMap<String, (Pt, Pt)>, components: &[&[&str]]) {
    let component_boxes: Vec<(Pt, Pt)> = components
        .iter()
        .map(|names| {
            let boxes: Vec<(Pt, Pt)> = names.iter().map(|name| by_name[*name]).collect();
            union_bbox(&boxes)
        })
        .collect();
    for i in 0..component_boxes.len() {
        for j in i + 1..component_boxes.len() {
            let gap = box_gap(component_boxes[i], component_boxes[j]);
            assert!(
                gap >= 150.0 - 1e-4,
                "components {i}/{j} gap {gap} < IdealGapSize 150"
            );
        }
    }
}

#[test]
fn bin_pack_disconnected_components_compact_near_square() {
    let g = run("digraph G { \"tala-seeds\"=\"1\"; a -> b; c -> d; e -> f }");
    let c = centers(&g);
    for comp in [["a", "b"], ["c", "d"], ["e", "f"]] {
        assert!(
            c[comp[0]].1 > c[comp[1]].1,
            "component chain {} -> {} keeps downward rank direction",
            comp[0],
            comp[1]
        );
    }
    let by_name = node_bboxes_by_name(&g);
    assert_components_separated(&by_name, &[&["a", "b"], &["c", "d"], &["e", "f"]]);
    let all: Vec<(Pt, Pt)> = by_name.values().copied().collect();
    for i in 0..all.len() {
        for j in i + 1..all.len() {
            assert!(!boxes_overlap(all[i], all[j]), "boxes {i}/{j} overlap");
        }
    }
    let (lo, hi) = union_bbox(&all);
    let (w, h) = (hi.0 - lo.0, hi.1 - lo.1);
    let ratio = w.max(h) / w.min(h);
    assert!(
        ratio <= 1.7,
        "packed three-component frame should be near-square, got {w}x{h} ratio {ratio}"
    );
    check_routes_orthogonal_and_clear(&g);
}

#[test]
fn bin_pack_mixes_isolated_nodes_and_connected_chain() {
    let g = run("digraph G { \"tala-seeds\"=\"1\"; i1; i2; a -> b; a -> c; i3; b -> d }");
    let c = centers(&g);
    assert!(c["a"].1 > c["b"].1 && c["b"].1 > c["d"].1);
    assert!(c["a"].1 > c["c"].1);
    assert!(
        (c["b"].1 - c["c"].1).abs() < 1e-6,
        "same-rank siblings keep one band"
    );
    let by_name = node_bboxes_by_name(&g);
    assert_components_separated(
        &by_name,
        &[&["i1"], &["i2"], &["a", "b", "c", "d"], &["i3"]],
    );
    let all: Vec<(Pt, Pt)> = by_name.values().copied().collect();
    for i in 0..all.len() {
        for j in i + 1..all.len() {
            assert!(!boxes_overlap(all[i], all[j]), "boxes {i}/{j} overlap");
        }
    }
    check_routes_orthogonal_and_clear(&g);
}

#[test]
fn bin_pack_is_deterministic_and_seed_selection_is_sound() {
    let template = "digraph G { direction=right; \"tala-seeds\"=\"SEEDS\"; a -> b; a -> c; a -> d; b -> e; c -> e; d -> f; e -> f; x -> y; m }";
    let combined_a = run(&template.replace("SEEDS", "1,2,3"));
    let combined_b = run(&template.replace("SEEDS", "1,2,3"));
    assert_same_positions(&combined_a, &combined_b);
    for ei in 0..combined_a.edges.len() {
        let (va, vb) = (
            route_vertices(&combined_a, ei),
            route_vertices(&combined_b, ei),
        );
        assert_eq!(va.len(), vb.len());
        for (pa, pb) in va.iter().zip(vb.iter()) {
            assert!((pa.0 - pb.0).abs() < 1e-6 && (pa.1 - pb.1).abs() < 1e-6);
        }
    }
    let seed1 = run(&template.replace("SEEDS", "1"));
    let seed2 = run(&template.replace("SEEDS", "2"));
    let seed3 = run(&template.replace("SEEDS", "3"));
    assert_diff_positions(&seed1, &seed2);
    let candidates = [&seed1, &seed2, &seed3];
    let combined_centers = centers(&combined_a);
    assert!(
        candidates.iter().any(|candidate| {
            let c = centers(candidate);
            c.iter().all(|(name, p)| {
                let q = combined_centers[name];
                (p.0 - q.0).abs() < 1e-6 && (p.1 - q.1).abs() < 1e-6
            })
        }),
        "combined seed result should coincide with one of its seed attempts"
    );
    check_routes_orthogonal_and_clear(&combined_a);
}

#[test]
fn swap_transpose_pass_keeps_layout_valid_and_nonworsening() {
    let source = "digraph G { direction=right; \"tala-seeds\"=\"1\"; a -> b; a -> c; a -> d; b -> e; c -> e; d -> e; e -> f; f -> g; g -> h }";
    let g = run(source);
    let boxes = node_boxes(&g);
    for i in 0..boxes.len() {
        for &(_, bb_b) in &boxes[i + 1..] {
            assert!(
                !boxes_overlap(boxes[i].1, bb_b),
                "swap pass introduced overlap {} / {:?}",
                boxes[i].0,
                bb_b
            );
        }
    }
    check_routes_orthogonal_and_clear(&g);
    let again = run(source);
    assert_same_positions(&g, &again);
    // Rank bands are preserved: a, b/c/d, e, f, g, h progress along +x.
    let c = centers(&g);
    assert!(c["a"].0 < c["b"].0 && c["b"].0 < c["e"].0);
    assert!(c["e"].0 < c["f"].0 && c["f"].0 < c["g"].0 && c["g"].0 < c["h"].0);
}

#[test]
fn single_connected_component_keeps_pre_p3_single_frame_contract() {
    let g = run("digraph G { \"tala-seeds\"=\"1\"; a -> b -> c }");
    let c = centers(&g);
    assert!(c["a"].1 > c["b"].1 && c["b"].1 > c["c"].1);
    assert!((c["a"].0 - c["b"].0).abs() < 1e-6);
    assert!((c["b"].0 - c["c"].0).abs() < 1e-6);
    let by_name = node_bboxes_by_name(&g);
    let gap_ab = by_name["a"].0.1 - by_name["b"].1.1;
    let gap_bc = by_name["b"].0.1 - by_name["c"].1.1;
    assert!((gap_ab - 60.0).abs() < 1e-4, "rank gap a-b {gap_ab}");
    assert!((gap_bc - 60.0).abs() < 1e-4, "rank gap b-c {gap_bc}");
    let (lo, hi) = union_bbox(&by_name.values().copied().collect::<Vec<_>>());
    let (w, h) = (hi.0 - lo.0, hi.1 - lo.1);
    let node_w = by_name["a"].1.0 - by_name["a"].0.0;
    let node_h = by_name["a"].1.1 - by_name["a"].0.1;
    assert!(
        (w - node_w).abs() < 1e-4 && (h - (3.0 * node_h + 120.0)).abs() < 1e-4,
        "single-component frame keeps existing tight bounds: {w}x{h}"
    );
    check_routes_orthogonal_and_clear(&g);
}

fn route_proper_crossings(g: &Graph) -> usize {
    let routes: Vec<Vec<Pt>> = (0..g.edges.len()).map(|ei| route_vertices(g, ei)).collect();
    let mut count = 0usize;
    for i in 0..routes.len() {
        for j in i + 1..routes.len() {
            let (ra, rb) = (&routes[i], &routes[j]);
            for a in 1..ra.len() {
                for b in 1..rb.len() {
                    if proper_cross(ra[a - 1], ra[a], rb[b - 1], rb[b]) {
                        count += 1;
                    }
                }
            }
        }
    }
    count
}

#[test]
fn ovg_ports_use_snap_positions_and_corner_clearance() {
    // Three edges leave a's right side: ports are the three snap positions
    // (quarter, midpoint, three-quarter) ordered by target coordinate.
    let g = run("digraph G { direction=right; \"tala-seeds\"=\"1\"; a -> b; a -> c; a -> d }");
    let boxes: BTreeMap<usize, (Pt, Pt)> = node_boxes(&g).into_iter().collect();
    let a_box = boxes[&0];
    let mut ports: Vec<(f64, f64, usize)> = Vec::new();
    for ei in 0..3 {
        let verts = route_vertices(&g, ei);
        assert!(verts.len() >= 2);
        let start = verts[0];
        assert!(
            (start.0 - a_box.1.0).abs() < 1e-4,
            "port not on right side: {start:?}"
        );
        let tb = boxes[&(ei + 1)];
        let target_y = (tb.0.1 + tb.1.1) / 2.0;
        ports.push((start.1, target_y, ei));
    }
    let mut by_target = ports.clone();
    by_target.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.2.cmp(&b.2)));
    for pair in by_target.windows(2) {
        assert!(
            pair[0].0 < pair[1].0 - 1e-4,
            "port order should follow target order: {by_target:?}"
        );
    }
    let mut ys: Vec<f64> = ports.iter().map(|p| p.0).collect();
    ys.sort_by(|a, b| a.total_cmp(b));
    let h = a_box.1.1 - a_box.0.1;
    let expected = [
        a_box.0.1 + h * 0.25,
        a_box.0.1 + h * 0.5,
        a_box.0.1 + h * 0.75,
    ];
    for (y, e) in ys.iter().zip(expected) {
        assert!((y - e).abs() < 1e-3, "port {y} is not snap position {e}");
    }

    // Wide node bottom side: quarter snap positions are used and retain at
    // least MinPortClearance=20 from the corners.
    let g = run(
        "digraph G { \"tala-seeds\"=\"1\"; a [label=\"a very very wide node label\"]; a -> b; a -> c; a -> d }",
    );
    let boxes: BTreeMap<usize, (Pt, Pt)> = node_boxes(&g).into_iter().collect();
    let a_box = boxes[&0];
    let w = a_box.1.0 - a_box.0.0;
    assert!(w >= 80.0, "expected wide node, width {w}");
    let mut xs: Vec<f64> = (0..3).map(|ei| route_vertices(&g, ei)[0].0).collect();
    xs.sort_by(|a, b| a.total_cmp(b));
    let expected = [
        a_box.0.0 + w * 0.25,
        a_box.0.0 + w * 0.5,
        a_box.0.0 + w * 0.75,
    ];
    for (x, e) in xs.iter().zip(expected) {
        assert!((x - e).abs() < 1e-3, "port {x} is not snap position {e}");
    }
    assert!(xs[0] - a_box.0.0 >= 20.0 - 1e-4);
    assert!(a_box.1.0 - xs[2] >= 20.0 - 1e-4);
}

#[test]
fn quick_route_gives_straight_segment_for_aligned_facing_nodes() {
    let g = run("digraph G { \"tala-seeds\"=\"1\"; a -> b }");
    let boxes: BTreeMap<usize, (Pt, Pt)> = node_boxes(&g).into_iter().collect();
    let pts = route_vertices(&g, 0);
    assert_eq!(
        pts.len(),
        2,
        "aligned single edge should be straight: {pts:?}"
    );
    assert!((pts[0].0 - pts[1].0).abs() < 1e-6);
    assert!(pts[0].1 > pts[1].1);
    assert!((pts[0].1 - boxes[&0].0.1).abs() < 1e-4);
    assert!((pts[1].1 - boxes[&1].1.1).abs() < 1e-4);

    let g = run("digraph G { direction=right; \"tala-seeds\"=\"1\"; a -> b }");
    let boxes: BTreeMap<usize, (Pt, Pt)> = node_boxes(&g).into_iter().collect();
    let pts = route_vertices(&g, 0);
    assert_eq!(
        pts.len(),
        2,
        "aligned horizontal edge should be straight: {pts:?}"
    );
    assert!((pts[0].1 - pts[1].1).abs() < 1e-6);
    assert!((pts[0].0 - boxes[&0].1.0).abs() < 1e-4);
    assert!((pts[1].0 - boxes[&1].0.0).abs() < 1e-4);
}

#[test]
fn crossing_cost_avoids_crossing_when_equal_length_detour_exists() {
    // Crossing-aware OVG routing reaches the deterministic minimum of zero
    // proper crossings; a crossing-blind ordering produces one crossing here.
    let g = run("digraph G { \"tala-seeds\"=\"1\"; a -> e; b -> c; b -> e; c -> d; c -> e; }");
    assert_eq!(
        route_proper_crossings(&g),
        0,
        "expected crossing-free routes"
    );
    check_routes_orthogonal_and_clear(&g);
}

#[test]
fn non_center_port_penalty_keeps_centered_edges_at_side_midpoint() {
    let g = run("digraph G { direction=right; \"tala-seeds\"=\"1\"; a -> b; a -> c; a -> d }");
    let boxes: BTreeMap<usize, (Pt, Pt)> = node_boxes(&g).into_iter().collect();
    let a_box = boxes[&0];
    let mid_y = (a_box.0.1 + a_box.1.1) / 2.0;
    let ys: Vec<f64> = (0..3).map(|ei| route_vertices(&g, ei)[0].1).collect();
    let centered = ys.iter().filter(|&&y| (y - mid_y).abs() < 1e-4).count();
    assert_eq!(
        centered, 1,
        "one fan edge should use the side midpoint: {ys:?}"
    );

    let g = run("digraph G { \"tala-seeds\"=\"1\"; a -> b }");
    let boxes: BTreeMap<usize, (Pt, Pt)> = node_boxes(&g).into_iter().collect();
    let pts = route_vertices(&g, 0);
    let mid_a = (boxes[&0].0.0 + boxes[&0].1.0) / 2.0;
    let mid_b = (boxes[&1].0.0 + boxes[&1].1.0) / 2.0;
    assert!((pts[0].0 - mid_a).abs() < 1e-4);
    assert!((pts[1].0 - mid_b).abs() < 1e-4);
}

#[test]
fn route_flavors_and_postprocess_are_deterministic() {
    let source = "digraph G { \"tala-seeds\"=\"1\"; a -> e; b -> c; b -> e; c -> d; c -> e; }";
    let a = run(source);
    let b = run(source);
    for ei in 0..a.edges.len() {
        let (va, vb) = (route_vertices(&a, ei), route_vertices(&b, ei));
        assert_eq!(va.len(), vb.len());
        for (pa, pb) in va.iter().zip(vb.iter()) {
            assert!((pa.0 - pb.0).abs() < 1e-9 && (pa.1 - pb.1).abs() < 1e-9);
        }
    }
}

#[test]
fn postprocess_keeps_ports_ordered_and_parallel_edges_separated() {
    let g = run("digraph G { direction=right; \"tala-seeds\"=\"1\"; a -> b; a -> b; a -> c }");
    assert_eq!(g.edges.len(), 3);
    let boxes: BTreeMap<usize, (Pt, Pt)> = node_boxes(&g).into_iter().collect();
    let a_box = boxes[&0];
    let b_box = boxes[&1];
    let r0 = route_vertices(&g, 0);
    let r1 = route_vertices(&g, 1);
    assert!(r0.len() >= 2 && r1.len() >= 2);
    assert!((r0[0].0 - a_box.1.0).abs() < 1e-4);
    assert!((r1[0].0 - a_box.1.0).abs() < 1e-4);
    assert!(
        (r0[0].1 - r1[0].1).abs() > 1e-3,
        "parallel ports should be distinct"
    );
    let r0_end = r0[r0.len() - 1];
    let r1_end = r1[r1.len() - 1];
    assert!((r0_end.0 - b_box.0.0).abs() < 1e-4);
    assert!((r1_end.0 - b_box.0.0).abs() < 1e-4);
    assert!(
        (r0_end.1 - r1_end.1).abs() > 1e-3,
        "parallel target ports should be distinct"
    );
    assert_ne!(r0, r1, "parallel edge routes should be separated");
    check_routes_orthogonal_and_clear(&g);
}

#[test]
fn dense_graph_routes_avoid_nodes_via_fallback_path() {
    let g = run(
        "digraph G { \"tala-seeds\"=\"1\"; a -> b; a -> c; a -> d; a -> e; b -> c; b -> d; b -> e; c -> d; c -> e; d -> e }",
    );
    assert_eq!(g.edges.len(), 10);
    let boxes = node_boxes(&g);
    for i in 0..boxes.len() {
        for &(_, bb_b) in &boxes[i + 1..] {
            assert!(!boxes_overlap(boxes[i].1, bb_b));
        }
    }
    for ei in 0..g.edges.len() {
        assert!(route_vertices(&g, ei).len() >= 2);
    }
    check_routes_orthogonal_and_clear(&g);
}

#[test]
fn self_loop_stays_orthogonal_and_returns_to_right_side() {
    let g = run("digraph G { \"tala-seeds\"=\"1\"; a -> a; a -> b }");
    let boxes: BTreeMap<usize, (Pt, Pt)> = node_boxes(&g).into_iter().collect();
    let a_box = boxes[&0];
    let pts = route_vertices(&g, 0);
    assert!(
        pts.len() >= 4,
        "self loop should be a rectangular detour: {pts:?}"
    );
    assert!((pts[0].0 - a_box.1.0).abs() < 1e-4);
    let last = pts[pts.len() - 1];
    assert!((last.0 - a_box.1.0).abs() < 1e-4);
    for &y in &pts.iter().map(|p| p.1).collect::<Vec<_>>() {
        assert!(y >= a_box.0.1 - 1e-4 && y <= a_box.1.1 + 1e-4);
    }
    assert!(pts.iter().any(|p| p.0 > a_box.1.0 + 1e-4));
    for seg in pts.windows(2) {
        let h = (seg[0].1 - seg[1].1).abs() < 1e-5;
        let v = (seg[0].0 - seg[1].0).abs() < 1e-5;
        assert!(h || v, "self loop segment not orthogonal: {seg:?}");
    }
    check_routes_orthogonal_and_clear(&g);
}

#[test]
fn dense_labelled_graph_labels_avoid_nodes_and_each_other() {
    let g = run(
        "digraph G { \"tala-seeds\"=\"1\"; a -> b [label=\"ab label\"]; a -> c [label=\"ac label\"]; b -> d [label=\"bd label\"]; c -> d [label=\"cd label\"]; b -> c [label=\"bc label\"]; a -> d [label=\"ad label\"]; d -> e [label=\"de label\"]; e -> f [label=\"ef label\"] }",
    );
    let recs = edge_label_records(&g);
    let boxes = node_boxes(&g);
    let mut rects = Vec::new();
    for (ei, rec) in recs.iter().enumerate() {
        let Some(label) = rec.label.as_ref() else {
            continue;
        };
        assert!(g.layout.edge_label_set[ei]);
        let pos = g.layout.edge_label_pos[ei].expect("label position");
        let rect = label_rect(pos, label.dimen);
        for &(_, bb) in &boxes {
            assert!(
                !boxes_overlap(rect, bb),
                "label {ei} overlaps node box {bb:?}: {rect:?}"
            );
        }
        for (oj, other) in rects.iter().enumerate() {
            assert!(
                !boxes_overlap(rect, *other),
                "label {ei} overlaps label {oj}: {rect:?} vs {other:?}"
            );
        }
        rects.push(rect);
    }
    assert!(rects.len() >= 8);
}

#[test]
fn multi_edge_label_placement_is_deterministic() {
    let source = "digraph G { \"tala-seeds\"=\"1\"; a -> b [label=\"first label\"]; a -> b [label=\"second label\"]; b -> c [label=\"third label\"]; a -> c [headlabel=\"head\", taillabel=\"tail\", xlabel=\"extra\"] }";
    let a = run(source);
    let b = run(source);
    for ei in 0..a.edges.len() {
        assert_eq!(a.layout.edge_label_pos[ei], b.layout.edge_label_pos[ei]);
        assert_eq!(a.layout.edge_label_set[ei], b.layout.edge_label_set[ei]);
        assert_eq!(a.layout.head_label_pos[ei], b.layout.head_label_pos[ei]);
        assert_eq!(a.layout.head_label_set[ei], b.layout.head_label_set[ei]);
        assert_eq!(a.layout.tail_label_pos[ei], b.layout.tail_label_pos[ei]);
        assert_eq!(a.layout.tail_label_set[ei], b.layout.tail_label_set[ei]);
        assert_eq!(a.layout.edge_xlabel_pos[ei], b.layout.edge_xlabel_pos[ei]);
    }
}

#[test]
fn head_tail_xlabel_are_placed_near_correct_ends_and_published() {
    let g = run(
        "digraph G { \"tala-seeds\"=\"1\"; a -> b [headlabel=\"H\", taillabel=\"T\", xlabel=\"X\"] }",
    );
    let recs = edge_label_records(&g);
    let boxes = node_boxes(&g);
    assert!(g.layout.head_label_set[0]);
    assert!(g.layout.tail_label_set[0]);
    let head_pos = g.layout.head_label_pos[0].expect("head label position");
    let tail_pos = g.layout.tail_label_pos[0].expect("tail label position");
    let xlabel_pos = g.layout.edge_xlabel_pos[0].expect("xlabel position");
    assert!(head_pos.0.is_finite() && head_pos.1.is_finite());
    assert!(tail_pos.0.is_finite() && tail_pos.1.is_finite());
    assert!(xlabel_pos.0.is_finite() && xlabel_pos.1.is_finite());
    let source = g.edges[0].tail;
    let target = g.edges[0].head;
    let sc = node_center(source, &boxes);
    let tc = node_center(target, &boxes);
    let dist = |p: Pt, q: Pt| ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt();
    assert!(
        dist(head_pos, tc) < dist(head_pos, sc),
        "head label should dock near target"
    );
    assert!(
        dist(tail_pos, sc) < dist(tail_pos, tc),
        "tail label should dock near source"
    );
    let route = route_vertices(&g, 0);
    assert!(
        point_route_distance(xlabel_pos, &route) <= 120.0,
        "xlabel should stay near its edge route"
    );
    let rec = &recs[0];
    let head_rect = label_rect(head_pos, rec.head.as_ref().expect("head dimen").dimen);
    let tail_rect = label_rect(tail_pos, rec.tail.as_ref().expect("tail dimen").dimen);
    for &(nid, bb) in &boxes {
        assert!(
            !boxes_overlap(head_rect, bb),
            "head label {head_rect:?} overlaps node {nid} {bb:?} pos={head_pos:?}"
        );
        assert!(
            !boxes_overlap(tail_rect, bb),
            "tail label {tail_rect:?} overlaps node {nid} {bb:?} pos={tail_pos:?} route={route:?}"
        );
    }
}

#[test]
fn arrowhead_labels_do_not_overlap_non_endpoint_nodes() {
    let g = run(
        "digraph G { \"tala-seeds\"=\"1\"; a -> b [headlabel=\"h1\", taillabel=\"t1\"]; a -> c [headlabel=\"h2\", taillabel=\"t2\"]; b -> d [headlabel=\"h3\", taillabel=\"t3\"]; c -> d [headlabel=\"h4\", taillabel=\"t4\"]; b -> c [headlabel=\"h5\", taillabel=\"t5\"] }",
    );
    let recs = edge_label_records(&g);
    let boxes = node_boxes(&g);
    for (ei, edge) in g.edges.iter().enumerate() {
        if let Some(hp) = g.layout.head_label_pos[ei] {
            assert!(g.layout.head_label_set[ei]);
            let rec = recs[ei].head.as_ref().expect("head label record");
            let rect = label_rect(hp, rec.dimen);
            for &(nid, bb) in &boxes {
                if nid == edge.head {
                    continue;
                }
                assert!(
                    !boxes_overlap(rect, bb),
                    "head label {ei} overlaps non-endpoint node {nid}: {rect:?} vs {bb:?}"
                );
            }
        }
        if let Some(tp) = g.layout.tail_label_pos[ei] {
            assert!(g.layout.tail_label_set[ei]);
            let rec = recs[ei].tail.as_ref().expect("tail label record");
            let rect = label_rect(tp, rec.dimen);
            for &(nid, bb) in &boxes {
                if nid == edge.tail {
                    continue;
                }
                assert!(
                    !boxes_overlap(rect, bb),
                    "tail label {ei} overlaps non-endpoint node {nid}: {rect:?} vs {bb:?}"
                );
            }
        }
    }
}

#[test]
fn multiple_self_loops_nest_and_avoid_neighbor_nodes() {
    let g = run("digraph G { \"tala-seeds\"=\"1\"; a -> a; a -> a; a -> b }");
    let boxes = node_boxes(&g);
    let a_box = boxes
        .iter()
        .find(|(nid, _)| *nid == g.edges[0].tail)
        .unwrap()
        .1;
    let r0 = route_vertices(&g, 0);
    let r1 = route_vertices(&g, 1);
    let max_x = |r: &[Pt]| r.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
    assert!(max_x(&r0) > a_box.1.0 + 1e-4);
    assert!(
        max_x(&r1) > max_x(&r0) + 30.0,
        "nested self loops should extend outward: {:?} vs {:?}",
        max_x(&r0),
        max_x(&r1),
    );
    assert_ne!(r0[0].1, r1[0].1, "self loops should use distinct ports");
    for route in [&r0, &r1] {
        for seg in route.windows(2) {
            let h = (seg[0].1 - seg[1].1).abs() < 1e-5;
            let v = (seg[0].0 - seg[1].0).abs() < 1e-5;
            assert!(h || v, "self loop segment not orthogonal");
            for &(nid, bb) in &boxes {
                if nid == g.edges[0].tail {
                    continue;
                }
                assert!(!segment_enters_box(seg[0], seg[1], bb));
            }
        }
    }
    check_routes_orthogonal_and_clear(&g);

    // A same-rank neighbor immediately to the right blocks the default side.
    let blocked = run("digraph G { \"tala-seeds\"=\"1\"; a -> c; b -> c; a -> a }");
    let blocked_boxes = node_boxes(&blocked);
    let a_id = blocked.edges[2].tail;
    let b_id = blocked.edges[0].tail.max(blocked.edges[1].tail);
    let a_bb = node_boxes(&blocked)
        .into_iter()
        .find(|(nid, _)| *nid == a_id)
        .unwrap()
        .1;
    let b_bb = node_boxes(&blocked)
        .into_iter()
        .find(|(nid, _)| *nid == b_id)
        .unwrap()
        .1;
    let loop_route = route_vertices(&blocked, 2);
    assert!(
        !loop_route.iter().any(|p| p.0 > a_bb.1.0 + 1e-4),
        "blocked right-side loop should move to the left: {loop_route:?}, a={a_bb:?}, b={b_bb:?}"
    );
    for seg in loop_route.windows(2) {
        for &(nid, bb) in &blocked_boxes {
            if nid == a_id {
                continue;
            }
            assert!(!segment_enters_box(seg[0], seg[1], bb));
        }
    }
}

#[test]
fn self_loop_label_sits_near_loop_and_clears_node() {
    let g = run("digraph G { \"tala-seeds\"=\"1\"; a -> a [label=\"loop label\"]; a -> b }");
    let recs = edge_label_records(&g);
    assert!(g.layout.edge_label_set[0]);
    let pos = g.layout.edge_label_pos[0].expect("loop label position");
    let dimen = recs[0].label.as_ref().expect("loop label dimen").dimen;
    let rect = label_rect(pos, dimen);
    let boxes = node_boxes(&g);
    for &(_, bb) in &boxes {
        assert!(!boxes_overlap(rect, bb), "loop label overlaps node");
    }
    let route = route_vertices(&g, 0);
    assert!(
        point_route_distance(pos, &route) <= 60.0,
        "loop label should sit near the loop route"
    );
    assert!(route.len() >= 4);
}

#[test]
fn label_placement_beats_all_midpoint_naive_placement() {
    let g = run(
        "digraph G { \"tala-seeds\"=\"1\"; a -> b [label=\"first long label\"]; a -> b [label=\"second long label\"]; b -> c [label=\"third long label\"] }",
    );
    let recs = edge_label_records(&g);
    let mut optimized = Vec::new();
    let mut naive = Vec::new();
    for (ei, rec) in recs.iter().enumerate() {
        let Some(label) = rec.label.as_ref() else {
            continue;
        };
        let opt = g.layout.edge_label_pos[ei].expect("optimized label");
        optimized.push((ei, opt, label.dimen));
        let route = route_vertices(&g, ei);
        naive.push((ei, route_midpoint_published(&route), label.dimen));
    }
    let opt_cost = label_overlap_objective(&g, &optimized);
    let naive_cost = label_overlap_objective(&g, &naive);
    assert!(
        opt_cost < naive_cost - 1e-9,
        "optimized label cost {opt_cost} should beat all-midpoint naive cost {naive_cost}"
    );
    assert!(
        optimized
            .iter()
            .zip(naive.iter())
            .any(|(o, n)| (o.1.0 - n.1.0).abs() > 1e-4 || (o.1.1 - n.1.1).abs() > 1e-4),
        "optimizer should move at least one label away from the naive midpoint"
    );
}

#[test]
fn label_placement_is_bounded_and_deterministic_on_many_labels() {
    let mut source = String::from("digraph G { \"tala-seeds\"=\"1\"; ");
    for i in 0..8 {
        source.push_str(&format!("n{i}; "));
    }
    for i in 0..7 {
        source.push_str(&format!(
            "n{i} -> n{} [label=\"edge {i}\", headlabel=\"h{i}\"]; ",
            i + 1
        ));
    }
    for i in 0..6 {
        source.push_str(&format!(
            "n{i} -> n{} [label=\"skip {i}\", xlabel=\"x{i}\"]; ",
            i + 2
        ));
    }
    source.push('}');
    let a = run(&source);
    let b = run(&source);
    assert_eq!(a.layout.edge_label_pos, b.layout.edge_label_pos);
    assert_eq!(a.layout.head_label_pos, b.layout.head_label_pos);
    assert_eq!(a.layout.tail_label_pos, b.layout.tail_label_pos);
    assert_eq!(a.layout.edge_xlabel_pos, b.layout.edge_xlabel_pos);
    for pos in a
        .layout
        .edge_label_pos
        .iter()
        .chain(a.layout.head_label_pos.iter())
        .chain(a.layout.tail_label_pos.iter())
        .chain(a.layout.edge_xlabel_pos.iter())
        .flatten()
    {
        assert!(pos.0.is_finite() && pos.1.is_finite());
    }
    let labelled = a
        .layout
        .edge_label_pos
        .iter()
        .filter(|p| p.is_some())
        .count();
    assert!(labelled >= 13);
}

// ---------------------------------------------------------------------------
// P6 clusters / containers
// ---------------------------------------------------------------------------

#[test]
fn tala_label_anchor_percent_fixed_and_arrowhead_dock() {
    let g = run(
        r##"digraph G { "tala-seeds"="1"; a -> b [label="cap", headlabel="H", taillabel="T", arrowhead=diamond, "label-percent"="0.25"]; }"##,
    );
    let main = g.layout.edge_label_anchor[0].expect("main anchor");
    assert_eq!(main.percent, Some(0.25));
    assert!(main.fixed.is_some());
    let head = g.layout.head_label_anchor[0].expect("head anchor");
    assert_eq!(head.percent, Some(1.0));
    assert!(head.fixed.is_some());
    let tail = g.layout.tail_label_anchor[0].expect("tail anchor");
    assert_eq!(tail.percent, Some(0.0));
    assert!(tail.fixed.is_some());
    let records = edge_label_records(&g);
    let boxes = node_boxes(&g);
    for (idx, label) in [
        (2usize, records[0].head.as_ref()),
        (3usize, records[0].tail.as_ref()),
    ] {
        let Some(label) = label else { continue };
        let pos = if idx == 2 {
            g.layout.head_label_pos[0].expect("head pos")
        } else {
            g.layout.tail_label_pos[0].expect("tail pos")
        };
        let rect = label_rect(pos, (label.dimen.0, label.dimen.1));
        for &(_, bb) in &boxes {
            assert!(
                !boxes_overlap(rect, bb),
                "arrowhead label overlaps endpoint box: {rect:?} {bb:?}"
            );
        }
    }
    let g2 =
        run(r##"digraph G { "tala-seeds"="1"; a -> b [label="cap", "label-fixed"="120,60"]; }"##);
    let anchor = g2.layout.edge_label_anchor[0].expect("fixed anchor");
    assert!(anchor.fixed.is_some());
    assert!(anchor.percent.is_some());
}

#[test]
fn tala_label_grid_detour_and_padding_avoid_obstacles() {
    let g = run(
        r##"digraph G { "tala-seeds"="1"; a -> b [label="alpha label"]; a -> c [label="beta label"]; b -> d [label="gamma"]; c -> d [label="delta"]; a -> d [label="epsilon"]; }"##,
    );
    let records = edge_label_records(&g);
    let boxes = node_boxes(&g);
    let mut placed: Vec<(Pt, Pt)> = Vec::new();
    for (ei, rec) in records.iter().enumerate() {
        if let Some(label) = &rec.label {
            let pos = g.layout.edge_label_pos[ei].expect("main label position");
            let dimen = (label.dimen.0, label.dimen.1);
            let rect = label_rect(pos, dimen);
            for &(_, bb) in &boxes {
                assert!(
                    !boxes_overlap(rect, bb),
                    "label overlaps node: {rect:?} {bb:?}"
                );
            }
            placed.push((pos, dimen));
        }
    }
    for i in 0..placed.len() {
        for j in i + 1..placed.len() {
            let a = label_rect(placed[i].0, placed[i].1);
            let b = label_rect(placed[j].0, placed[j].1);
            assert!(!boxes_overlap(a, b), "labels overlap: {a:?} {b:?}");
        }
    }
}

#[test]
fn tala_parallel_duplicate_routes_stay_ordered() {
    let g =
        run(r##"digraph G { direction=right; "tala-seeds"="1"; a -> b; a -> b; a -> b; a -> c }"##);
    assert_eq!(g.edges.len(), 4);
    let routes: Vec<Vec<Pt>> = (0..g.edges.len())
        .map(|ei| route_vertices(&g, ei))
        .collect();
    let boxes: BTreeMap<usize, (Pt, Pt)> = node_boxes(&g).into_iter().collect();
    let a_box = boxes[&0];
    let b_box = boxes[&1];
    for r in &routes[..3] {
        assert!(r.len() >= 2);
        assert!((r[0].0 - a_box.1.0).abs() < 1e-4);
        assert!((r[r.len() - 1].0 - b_box.0.0).abs() < 1e-4);
    }
    let mut src_y: Vec<f64> = routes[..3].iter().map(|r| r[0].1).collect();
    let mut dst_y: Vec<f64> = routes[..3].iter().map(|r| r[r.len() - 1].1).collect();
    src_y.sort_by(|a, b| a.total_cmp(b));
    dst_y.sort_by(|a, b| a.total_cmp(b));
    for w in src_y.windows(2) {
        assert!(
            w[1] - w[0] > 1e-3,
            "duplicate source ports must be distinct"
        );
    }
    for w in dst_y.windows(2) {
        assert!(
            w[1] - w[0] > 1e-3,
            "duplicate target ports must be distinct"
        );
    }
    check_routes_orthogonal_and_clear(&g);
}

fn cluster_index(g: &Graph, name: &str) -> usize {
    g.layout
        .cluster_paths
        .iter()
        .position(|p| g.subgraph(p).name() == name)
        .unwrap_or_else(|| panic!("cluster {name} not published: {:?}", g.layout.cluster_paths))
}

fn cluster_bb(g: &Graph, name: &str) -> (Pt, Pt) {
    g.layout.clusters[cluster_index(g, name)].bb
}

fn node_bb_named(g: &Graph, name: &str) -> (Pt, Pt) {
    let (id, _) = g
        .iter_nodes()
        .find(|(id, _)| g.node_name(*id) == name)
        .unwrap_or_else(|| panic!("node {name} missing"));
    g.layout.node_geom[id].expect("node geometry").bb
}

fn node_center_named(g: &Graph, name: &str) -> Pt {
    let bb = node_bb_named(g, name);
    ((bb.0.0 + bb.1.0) / 2.0, (bb.0.1 + bb.1.1) / 2.0)
}

fn point_in_box(p: Pt, bb: (Pt, Pt), eps: f64) -> bool {
    p.0 >= bb.0.0 - eps && p.0 <= bb.1.0 + eps && p.1 >= bb.0.1 - eps && p.1 <= bb.1.1 + eps
}

fn route_inside_box(route: &[Pt], bb: (Pt, Pt), eps: f64) -> bool {
    route.iter().all(|&p| point_in_box(p, bb, eps))
}

fn boundary_line(bb: (Pt, Pt), toward: Pt) -> (bool, f64) {
    let cx = (bb.0.0 + bb.1.0) / 2.0;
    let cy = (bb.0.1 + bb.1.1) / 2.0;
    let dx = toward.0 - cx;
    let dy = toward.1 - cy;
    if dx.abs() >= dy.abs() {
        (false, if dx >= 0.0 { bb.1.0 } else { bb.0.0 })
    } else {
        (true, if dy <= 0.0 { bb.0.1 } else { bb.1.1 })
    }
}

fn route_hits_cluster_side(route: &[Pt], bb: (Pt, Pt), toward: Pt) -> bool {
    let (y_line, coord) = boundary_line(bb, toward);
    route.windows(2).any(|seg| {
        let (a, b) = (seg[0], seg[1]);
        if y_line {
            let lo = a.1.min(b.1);
            let hi = a.1.max(b.1);
            if coord < lo - 1e-4 || coord > hi + 1e-4 {
                return false;
            }
            let x = if (a.1 - b.1).abs() < 1e-6 {
                a.0
            } else {
                a.0 + (b.0 - a.0) * (coord - a.1) / (b.1 - a.1)
            };
            x >= bb.0.0 - 1e-4 && x <= bb.1.0 + 1e-4
        } else {
            let lo = a.0.min(b.0);
            let hi = a.0.max(b.0);
            if coord < lo - 1e-4 || coord > hi + 1e-4 {
                return false;
            }
            let y = if (a.0 - b.0).abs() < 1e-6 {
                a.1
            } else {
                a.1 + (b.1 - a.1) * (coord - a.0) / (b.0 - a.0)
            };
            y >= bb.0.1 - 1e-4 && y <= bb.1.1 + 1e-4
        }
    })
}

fn assert_cluster_member_margins(g: &Graph, name: &str, members: &[&str]) {
    let bb = cluster_bb(g, name);
    for m in members {
        let nb = node_bb_named(g, m);
        assert!(
            nb.0.0 >= bb.0.0 + 60.0 - 1e-5,
            "{m} left margin {} < 60",
            nb.0.0 - bb.0.0
        );
        assert!(
            nb.1.0 <= bb.1.0 - 60.0 + 1e-5,
            "{m} right margin {} < 60",
            bb.1.0 - nb.1.0
        );
        assert!(
            nb.0.1 >= bb.0.1 + 60.0 - 1e-5,
            "{m} bottom margin {} < 60",
            nb.0.1 - bb.0.1
        );
        assert!(
            nb.1.1 <= bb.1.1 - 60.0 + 1e-5,
            "{m} top margin {} < 60",
            bb.1.1 - nb.1.1
        );
    }
}

#[test]
fn cluster_single_bbox_margins_and_label_geometry() {
    let g = run(
        "digraph G { \"tala-seeds\"=\"1\"; subgraph cluster_a { label=\"Group A\"; a -> b; b -> c } }",
    );
    assert_eq!(g.layout.cluster_paths.len(), 1);
    let ci = cluster_index(&g, "cluster_a");
    let geom = &g.layout.clusters[ci];
    let bb = geom.bb;
    assert_cluster_member_margins(&g, "cluster_a", &["a", "b", "c"]);
    let pos = geom.label_pos.expect("cluster label position");
    let dim = geom.label_dimen.expect("cluster label dimensions");
    assert!(dim.0 > 0.0 && dim.1 > 0.0, "measured label dims: {dim:?}");
    let lr = label_rect(pos, dim);
    assert!(
        lr.0.0 >= bb.0.0 - 1e-5
            && lr.1.0 <= bb.1.0 + 1e-5
            && lr.0.1 >= bb.0.1 - 1e-5
            && lr.1.1 <= bb.1.1 + 1e-5,
        "cluster label rect {lr:?} inside cluster bb {bb:?}"
    );
    let max_member_top = ["a", "b", "c"]
        .iter()
        .map(|n| node_bb_named(&g, n).1.1)
        .fold(f64::NEG_INFINITY, f64::max);
    assert!(
        lr.0.1 >= max_member_top - 1e-5,
        "label bottom {} should sit above members top {max_member_top}",
        lr.0.1
    );
    let root = g.layout.bb;
    assert!(
        root.0.0 <= bb.0.0 + 1e-5
            && root.0.1 <= bb.0.1 + 1e-5
            && root.1.0 >= bb.1.0 - 1e-5
            && root.1.1 >= bb.1.1 - 1e-5,
        "layout bb {root:?} must include cluster bb {bb:?}"
    );
}

#[test]
fn cluster_nested_bboxes_nested_and_siblings_disjoint() {
    let g = run("digraph G { \"tala-seeds\"=\"1\"; \
         subgraph cluster_outer { label=\"outer\"; \
             subgraph cluster_inner { label=\"inner\"; a -> b } \
             c -> a \
         } \
         subgraph cluster_sibling { d -> e } }");
    let outer = cluster_bb(&g, "cluster_outer");
    let inner = cluster_bb(&g, "cluster_inner");
    let sibling = cluster_bb(&g, "cluster_sibling");
    assert_cluster_member_margins(&g, "cluster_outer", &["c"]);
    assert_cluster_member_margins(&g, "cluster_inner", &["a", "b"]);
    assert_cluster_member_margins(&g, "cluster_sibling", &["d", "e"]);
    assert!(
        inner.0.0 >= outer.0.0 + 60.0 - 1e-5
            && inner.1.0 <= outer.1.0 - 60.0 + 1e-5
            && inner.0.1 >= outer.0.1 + 60.0 - 1e-5
            && inner.1.1 <= outer.1.1 - 60.0 + 1e-5,
        "inner {inner:?} should be nested in outer {outer:?} with >=60 margins"
    );
    assert!(
        !boxes_overlap(outer, sibling),
        "outer {outer:?} vs sibling {sibling:?}"
    );
    assert!(
        !boxes_overlap(inner, sibling),
        "inner {inner:?} vs sibling {sibling:?}"
    );
    let outer_ix = cluster_index(&g, "cluster_outer");
    let inner_ix = cluster_index(&g, "cluster_inner");
    assert!(
        outer_ix < inner_ix,
        "preorder cluster_paths should list parent before child: {:?}",
        g.layout.cluster_paths
    );
    let outer_label = g.layout.clusters[outer_ix].label_pos.expect("outer label");
    let inner_label = g.layout.clusters[inner_ix].label_pos.expect("inner label");
    assert!(
        outer_label.1 > inner_label.1,
        "outer label above inner label"
    );
}

#[test]
fn cluster_siblings_are_non_overlapping() {
    let g = run("digraph G { \"tala-seeds\"=\"1\"; \
         subgraph cluster_a { a1 -> a2 } \
         subgraph cluster_b { b1 -> b2 } \
         a2 -> b1 }");
    let a = cluster_bb(&g, "cluster_a");
    let b = cluster_bb(&g, "cluster_b");
    assert!(
        !boxes_overlap(a, b),
        "sibling clusters overlap: {a:?} {b:?}"
    );
    assert_cluster_member_margins(&g, "cluster_a", &["a1", "a2"]);
    assert_cluster_member_margins(&g, "cluster_b", &["b1", "b2"]);
    check_routes_orthogonal_and_clear(&g);
}

#[test]
fn cluster_intra_routes_stay_inside_cluster_and_clear_nodes() {
    let g = run("digraph G { \"tala-seeds\"=\"1\"; \
         subgraph cluster_a { label=\"A\"; a -> b; b -> c; a -> c } d }");
    let bb = cluster_bb(&g, "cluster_a");
    for ei in 0..3 {
        let route = route_vertices(&g, ei);
        assert!(
            route_inside_box(&route, bb, 1e-4),
            "intra-cluster route {ei} leaves cluster bb {bb:?}: {route:?}"
        );
    }
    check_routes_orthogonal_and_clear(&g);
    let cbb = node_bb_named(&g, "d");
    assert!(
        !boxes_overlap(cbb, bb),
        "isolated node {cbb:?} overlaps cluster {bb:?}"
    );
}

#[test]
fn cluster_cross_routes_exit_enter_sides_and_avoid_nodes() {
    let g = run("digraph G { \"tala-seeds\"=\"1\"; \
         subgraph cluster_a { label=\"A\"; a1 -> a2 } \
         subgraph cluster_b { label=\"B\"; b1 -> b2 } \
         a2 -> b1; b2 -> a1 }");
    check_routes_orthogonal_and_clear(&g);
    let a_bb = cluster_bb(&g, "cluster_a");
    let b_bb = cluster_bb(&g, "cluster_b");
    // Edge a2 -> b1 exits A toward b1 and enters B toward a2.
    let r_ab = route_vertices(&g, 2);
    assert!(
        route_hits_cluster_side(&r_ab, a_bb, node_center_named(&g, "b1")),
        "a2->b1 must exit cluster_a on the side toward b1: {r_ab:?} vs {a_bb:?}"
    );
    assert!(
        route_hits_cluster_side(&r_ab, b_bb, node_center_named(&g, "a2")),
        "a2->b1 must enter cluster_b on the side toward a2: {r_ab:?} vs {b_bb:?}"
    );
    // Edge b2 -> a1 exits B toward a1 and enters A toward b2.
    let r_ba = route_vertices(&g, 3);
    assert!(
        route_hits_cluster_side(&r_ba, b_bb, node_center_named(&g, "a1")),
        "b2->a1 must exit cluster_b on the side toward a1: {r_ba:?} vs {b_bb:?}"
    );
    assert!(
        route_hits_cluster_side(&r_ba, a_bb, node_center_named(&g, "b2")),
        "b2->a1 must enter cluster_a on the side toward b2: {r_ba:?} vs {a_bb:?}"
    );
    // Every route point belongs to source/target clusters or the gap between.
    for ei in 2..4 {
        let route = route_vertices(&g, ei);
        for seg in route.windows(2) {
            for &(id, nb) in &node_boxes(&g) {
                let e = &g.edges[ei];
                if id == e.tail || id == e.head {
                    continue;
                }
                assert!(
                    !segment_enters_box(seg[0], seg[1], nb),
                    "cross-cluster route {ei} enters node {id}"
                );
            }
        }
    }
}

#[test]
fn cluster_isolated_node_beside_cluster() {
    let g = run("digraph G { \"tala-seeds\"=\"1\"; subgraph cluster_a { a -> b } c }");
    let bb = cluster_bb(&g, "cluster_a");
    let cbb = node_bb_named(&g, "c");
    assert!(
        !boxes_overlap(bb, cbb),
        "cluster {bb:?} overlaps isolated c {cbb:?}"
    );
    assert_cluster_member_margins(&g, "cluster_a", &["a", "b"]);
}

#[test]
fn cluster_label_only_box_has_measured_padding() {
    let g = run(
        "digraph G { \"tala-seeds\"=\"1\"; subgraph cluster_note { label=\"note only\" } a -> b }",
    );
    let ci = cluster_index(&g, "cluster_note");
    let geom = &g.layout.clusters[ci];
    let bb = geom.bb;
    let dim = geom.label_dimen.expect("label-only cluster dims");
    let pos = geom.label_pos.expect("label-only cluster pos");
    assert!(dim.0 > 0.0 && dim.1 > 0.0);
    assert!(
        bb.1.0 - bb.0.0 >= dim.0 + 120.0 - 1e-5,
        "label-only width {} < label {} + 120",
        bb.1.0 - bb.0.0,
        dim.0
    );
    assert!(
        bb.1.1 - bb.0.1 >= dim.1 + 120.0 - 1e-5,
        "label-only height {} < label {} + 120",
        bb.1.1 - bb.0.1,
        dim.1
    );
    let lr = label_rect(pos, dim);
    assert!(
        lr.0.0 >= bb.0.0 - 1e-5
            && lr.1.0 <= bb.1.0 + 1e-5
            && lr.0.1 >= bb.0.1 - 1e-5
            && lr.1.1 <= bb.1.1 + 1e-5,
        "label rect {lr:?} inside box {bb:?}"
    );
    // A graph consisting solely of a label-only cluster still publishes it.
    let only = run("digraph G { subgraph cluster_note { label=\"note only\" } }");
    assert_eq!(only.layout.cluster_paths.len(), 1);
    let obb = only.layout.clusters[0].bb;
    let root = only.layout.bb;
    assert!(root.0.0 <= obb.0.0 + 1e-5 && root.1.0 >= obb.1.0 - 1e-5);
}

#[test]
fn cluster_layout_is_deterministic_and_seed_selection_sound() {
    let source = "digraph G { \"tala-seeds\"=\"1\"; \
        subgraph cluster_a { label=\"A\"; a -> b; a -> c; a -> d } \
        subgraph cluster_b { label=\"B\"; e -> f; e -> g } \
        b -> f; c -> g; d -> e }";
    let a = run(source);
    let b = run(source);
    assert_same_positions(&a, &b);
    assert_eq!(a.layout.cluster_paths, b.layout.cluster_paths);
    assert_eq!(a.layout.clusters.len(), b.layout.clusters.len());
    for (ca, cb) in a.layout.clusters.iter().zip(b.layout.clusters.iter()) {
        assert_eq!(ca.bb, cb.bb);
        assert_eq!(ca.label_pos, cb.label_pos);
        assert_eq!(ca.label_dimen, cb.label_dimen);
    }
    for ei in 0..a.edges.len() {
        assert_eq!(route_vertices(&a, ei), route_vertices(&b, ei));
    }

    let template = "digraph G { \"tala-seeds\"=\"SEEDS\"; \
        subgraph cluster_x { a -> b; a -> c; b -> d; c -> d } }";
    let s1 = run(&template.replace("SEEDS", "1"));
    let s3 = run(&template.replace("SEEDS", "3"));
    assert_diff_positions(&s1, &s3);
    let later_3 = run(&template.replace("SEEDS", "1,3"));
    assert_same_positions(&later_3, &s3);
    let later_1 = run(&template.replace("SEEDS", "3,1"));
    assert_same_positions(&later_1, &s1);
    assert_eq!(
        cluster_bb(&s1, "cluster_x"),
        cluster_bb(&later_1, "cluster_x")
    );
}

#[test]
fn cli_renders_tala_svg_with_clusters() {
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
        .write_all(b"digraph G { subgraph cluster_a { label=\"Cluster A\"; a -> b } c -> a }")
        .expect("write dot");
    let out = child.wait_with_output().expect("dot output");
    assert!(
        out.status.success(),
        "dot failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let svg = String::from_utf8_lossy(&out.stdout);
    assert!(svg.contains("<svg"), "expected SVG output");
    assert!(
        svg.contains("class=\"cluster\"") && svg.contains("cluster_a"),
        "expected cluster group in SVG: {svg}"
    );
    assert!(
        svg.contains("Cluster A"),
        "expected cluster label in SVG: {svg}"
    );
    assert!(
        svg.contains("<polygon"),
        "expected cluster box polygon in SVG: {svg}"
    );
}
