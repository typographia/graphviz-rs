//! T-097 continuity capability wiring across engines.
//!
//! TALA declares `continuity` in `algorithms.td`; the shared layout driver now
//! hands it the previous revision as a layout chunk instead of a string
//! attribute protocol, and the adapter at the TALA driver boundary converts
//! that chunk into the engine's native input.
#![cfg(feature = "layout-tala")]

use drawing_ir::LayoutEngineOptions;
use drawing_ir::continuity::{ContinuityRequest, layout_with_continuity};
use drawing_ir::layout_bridge::{LayoutEdge, LayoutGraph, LayoutNode, LayoutResult};
use drawing_ir::layout_chunk::LayoutChunk;
use drawing_ir::layout_engine::{IncrementalPolicy, LayoutEngine};
use graphviz::gvc::Engine;
use graphviz::layout_adapter::CgraphLayoutEngine;
use std::collections::BTreeMap;

fn node(id: &str) -> LayoutNode {
    LayoutNode {
        id: id.into(),
        parent: None,
        width: 72.0,
        height: 36.0,
        label: Some(id.into()),
        ports: Vec::new(),
    }
}

fn edge(id: &str, source: &str, target: &str) -> LayoutEdge {
    LayoutEdge {
        id: id.into(),
        source: source.into(),
        target: target.into(),
        name: None,
        label: None,
        source_port: None,
        target_port: None,
        routing_kind: None,
    }
}

fn base_graph() -> LayoutGraph {
    LayoutGraph {
        nodes: vec![node("a"), node("b"), node("c")],
        edges: vec![edge("ab", "a", "b"), edge("bc", "b", "c")],
        clusters: Vec::new(),
    }
}

fn grown_graph() -> LayoutGraph {
    let mut graph = base_graph();
    graph.nodes.push(node("d"));
    graph.edges.push(edge("cd", "c", "d"));
    graph
}

fn positions(result: &LayoutResult) -> BTreeMap<String, (f64, f64)> {
    result
        .nodes
        .iter()
        .map(|node| (node.id.clone(), (node.x, node.y)))
        .collect()
}

#[test]
fn tala_declares_continuity_through_the_registry() {
    let engine = CgraphLayoutEngine::new(Engine::Tala);
    assert_eq!(
        engine.incremental_policy(),
        IncrementalPolicy::Continuity,
        "TALA's algorithms.td declaration must be visible through the adapter"
    );
}

#[test]
fn tala_reuses_previous_layout_chunk_for_surviving_nodes() {
    let engine = CgraphLayoutEngine::new(Engine::Tala);
    let options = LayoutEngineOptions::default();

    let first = engine
        .layout(&base_graph(), &options)
        .expect("first layout");
    let previous = LayoutChunk::encode(&first).expect("encode previous chunk");

    let output = layout_with_continuity(
        &engine,
        &grown_graph(),
        &options,
        ContinuityRequest {
            previous: Some(&previous),
            policy: engine.incremental_policy(),
            appended_bytes: 0,
            regenerate_threshold: None,
            reference: None,
        },
    )
    .expect("continuity layout");

    assert!(
        output.used_continuity,
        "TALA must take its native continuity path"
    );
    assert!(!output.regenerated);

    let before = positions(&first);
    let after = positions(&output.layout);
    for id in ["a", "b", "c"] {
        let (bx, by) = before[id];
        let (ax, ay) = after[id];
        assert!(
            (bx - ax).abs() < 1e-6 && (by - ay).abs() < 1e-6,
            "surviving node {id} moved: ({bx}, {by}) -> ({ax}, {ay})"
        );
    }
    assert!(after.contains_key("d"), "new node must be placed");
    assert!(output.chunk.byte_len() > 0);

    // The native path is deterministic for the same previous chunk.
    let again = layout_with_continuity(
        &engine,
        &grown_graph(),
        &options,
        ContinuityRequest {
            previous: Some(&previous),
            policy: engine.incremental_policy(),
            appended_bytes: 0,
            regenerate_threshold: None,
            reference: None,
        },
    )
    .expect("second continuity layout");
    assert!(again.chunk.equivalent(&output.chunk));
    assert_eq!(positions(&again.layout), after);
}

#[test]
fn tala_continuity_reports_added_elements_in_the_delta() {
    let engine = CgraphLayoutEngine::new(Engine::Tala);
    let options = LayoutEngineOptions::default();

    let first = engine
        .layout(&base_graph(), &options)
        .expect("first layout");
    let previous = LayoutChunk::encode(&first).expect("encode previous chunk");

    let output = layout_with_continuity(
        &engine,
        &grown_graph(),
        &options,
        ContinuityRequest {
            previous: Some(&previous),
            policy: engine.incremental_policy(),
            appended_bytes: 0,
            regenerate_threshold: None,
            reference: None,
        },
    )
    .expect("continuity layout");

    let mut added_ids: Vec<&str> = output
        .delta
        .elements
        .iter()
        .filter(|element| element.added)
        .map(|element| element.id.as_str())
        .collect();
    added_ids.sort_unstable();
    assert!(added_ids.contains(&"d"), "delta.added: {added_ids:?}");
    assert!(added_ids.contains(&"cd"), "delta.added: {added_ids:?}");
    let removed_ids: Vec<&str> = output
        .delta
        .elements
        .iter()
        .filter(|element| element.removed)
        .map(|element| element.id.as_str())
        .collect();
    assert!(removed_ids.is_empty(), "delta.removed: {removed_ids:?}");
}

#[cfg(feature = "layout-force")]
mod force_experiment {
    use super::*;
    use drawing_ir::EngineValue;

    fn force_options() -> LayoutEngineOptions {
        let mut options = LayoutEngineOptions::default();
        options
            .engine_specific
            .insert("prevent_overlap".into(), EngineValue::Bool(false));
        options
    }

    #[test]
    fn force_previous_coordinates_are_initial_values_and_survivors_are_pinned() {
        let engine = CgraphLayoutEngine::with_continuity_experiment(Engine::ForceAtlas2);
        let options = force_options();

        let first = engine
            .layout(&base_graph(), &options)
            .expect("first layout");

        let native = engine
            .layout_with_previous(&grown_graph(), &options, &first)
            .expect("force experiment hook")
            .expect("force continuity layout");
        let again = engine
            .layout_with_previous(&grown_graph(), &options, &first)
            .expect("force experiment hook")
            .expect("force continuity layout");

        assert_eq!(native, again, "force continuity must be deterministic");

        let before = positions(&first);
        let after = positions(&native);
        for id in ["a", "b", "c"] {
            let (bx, by) = before[id];
            let (ax, ay) = after[id];
            assert!(
                (bx - ax).abs() < 1e-6 && (by - ay).abs() < 1e-6,
                "pinned survivor {id} moved: ({bx}, {by}) -> ({ax}, {ay})"
            );
        }
        assert!(after.contains_key("d"));

        // The capability stays off in the registry until the experiment is
        // promoted: the adapter reports the declared policy, not the gate.
        assert_eq!(
            engine.incremental_policy(),
            IncrementalPolicy::Fresh,
            "force continuity must not be declared before it is promoted"
        );
    }

    #[test]
    fn force_trace_samples_are_deterministic_and_bounded() {
        use graphviz::cgraph::parser::parse_dot;
        use graphviz::gvc;

        let source = "digraph G { a -> b; b -> c; c -> a; a -> c }";
        let mut first = parse_dot(source).expect("parse");
        let mut second = parse_dot(source).expect("parse");
        let trace_a =
            gvc::layout_with_force_trace(&mut first, Engine::ForceAtlas2).expect("trace layout");
        let trace_b =
            gvc::layout_with_force_trace(&mut second, Engine::ForceAtlas2).expect("trace layout");
        assert_eq!(trace_a, trace_b);
        assert!(trace_a.frames.len() >= 2);
        assert!(trace_a.frames.len() <= 66);
        assert_eq!(trace_a.frames.first().unwrap().iteration, 0);
        assert!(trace_a.frames[0].nodes.iter().any(|sample| sample.x != 0.0));
        assert!(
            trace_a
                .frames
                .last()
                .unwrap()
                .nodes
                .iter()
                .any(|sample| sample.x != 0.0)
        );
    }
}

#[cfg(feature = "layout-dot")]
mod layered_experiment {
    use super::*;

    fn unchained_graph() -> LayoutGraph {
        let mut graph = LayoutGraph {
            nodes: vec![node("a"), node("b"), node("c"), node("d")],
            edges: vec![edge("ab", "a", "b"), edge("cd", "c", "d")],
            clusters: Vec::new(),
        };
        graph.nodes.push(node("x"));
        graph.edges.push(edge("bx", "b", "x"));
        graph.edges.push(edge("xc", "x", "c"));
        graph
    }

    fn unchained_base() -> LayoutGraph {
        LayoutGraph {
            nodes: vec![node("a"), node("b"), node("c"), node("d")],
            edges: vec![edge("ab", "a", "b"), edge("cd", "c", "d")],
            clusters: Vec::new(),
        }
    }

    #[test]
    fn layered_coordinate_seeding_does_not_freeze_ranks_or_order() {
        let engine = CgraphLayoutEngine::with_continuity_experiment(Engine::Dot);
        let options = LayoutEngineOptions::default();

        let first = engine
            .layout(&unchained_base(), &options)
            .expect("first layout");
        let native = engine
            .layout_with_previous(&unchained_graph(), &options, &first)
            .expect("layered experiment hook")
            .expect("layered layout");

        let before = positions(&first);
        let after = positions(&native);
        let moved = ["a", "b", "c", "d"].iter().any(|id| {
            let (bx, by) = before[*id];
            let (ax, ay) = after[*id];
            (bx - ax).abs() > 1e-6 || (by - ay).abs() > 1e-6
        });
        assert!(
            moved,
            "expected the layered experiment to move survivors: {before:?} -> {after:?}"
        );
        assert!(after.contains_key("x"));
    }
}
