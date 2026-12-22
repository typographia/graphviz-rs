//! T-097 continuity capability wiring across engines.
//!
//! TALA declares `continuity` in `algorithms.td`; the shared layout driver now
//! hands it the previous revision as a layout chunk instead of a string
//! attribute protocol, and the adapter at the TALA driver boundary converts
//! that chunk into the engine's native input.
#![cfg(feature = "layout-tala")]

use drawing_ir::LayoutEngineOptions;
use drawing_ir::continuity::{ContinuityRequest, layout_with_continuity};
use drawing_ir::layout_chunk::LayoutChunk;
use drawing_ir::layout_engine::{IncrementalPolicy, LayoutAlgorithm, LayoutError};
use drawing_ir::layout_problem::{
    LayoutEndpoint, LayoutProblem, LayoutResult, LayoutState, ProblemEdge, ProblemNode,
};
use graphviz::gvc::Engine;
use graphviz::layout_algorithm::GraphvizAlgorithm;
use std::collections::BTreeMap;

fn node(id: &str) -> ProblemNode {
    ProblemNode {
        id: id.into(),
        width: 72.0,
        height: 36.0,
        label: Some(id.into()),
        ..ProblemNode::default()
    }
}

fn graph_with(ids: &[&str], edges: &[(&str, &str, &str)]) -> LayoutProblem {
    let nodes: Vec<ProblemNode> = ids.iter().map(|id| node(id)).collect();
    let index: BTreeMap<&str, u32> = ids
        .iter()
        .enumerate()
        .map(|(i, id)| (*id, i as u32))
        .collect();
    LayoutProblem {
        nodes,
        edges: edges
            .iter()
            .map(|(id, source, target)| ProblemEdge {
                id: (*id).into(),
                source: LayoutEndpoint::Node(index[source]),
                target: LayoutEndpoint::Node(index[target]),
                ..ProblemEdge::default()
            })
            .collect(),
        ..LayoutProblem::default()
    }
}

fn base_graph() -> LayoutProblem {
    graph_with(&["a", "b", "c"], &[("ab", "a", "b"), ("bc", "b", "c")])
}

fn grown_graph() -> LayoutProblem {
    graph_with(
        &["a", "b", "c", "d"],
        &[("ab", "a", "b"), ("bc", "b", "c"), ("cd", "c", "d")],
    )
}

fn run_layout(
    engine: &GraphvizAlgorithm,
    problem: &LayoutProblem,
    options: &LayoutEngineOptions,
    previous: Option<&LayoutResult>,
) -> Result<LayoutResult, LayoutError> {
    let mut state = LayoutState::for_problem(problem);
    engine.layout(problem, options, &mut state, previous)?;
    Ok(state.to_result(problem))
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
    let engine = GraphvizAlgorithm::new(Engine::Tala);
    assert_eq!(
        engine.incremental_policy(),
        IncrementalPolicy::Continuity,
        "TALA's algorithms.td declaration must be visible through the adapter"
    );
}

#[test]
fn tala_reuses_previous_layout_chunk_for_surviving_nodes() {
    let engine = GraphvizAlgorithm::new(Engine::Tala);
    let options = LayoutEngineOptions::default();

    let first = run_layout(&engine, &base_graph(), &options, None).expect("first layout");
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
    let engine = GraphvizAlgorithm::new(Engine::Tala);
    let options = LayoutEngineOptions::default();

    let first = run_layout(&engine, &base_graph(), &options, None).expect("first layout");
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
        let engine = GraphvizAlgorithm::with_continuity_experiment(Engine::ForceAtlas2);
        let options = force_options();

        let first = run_layout(&engine, &base_graph(), &options, None).expect("first layout");

        let native = run_layout(&engine, &grown_graph(), &options, Some(&first))
            .expect("force continuity layout");
        let again = run_layout(&engine, &grown_graph(), &options, Some(&first))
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

    fn unchained_graph() -> LayoutProblem {
        graph_with(
            &["a", "b", "c", "d", "x"],
            &[
                ("ab", "a", "b"),
                ("cd", "c", "d"),
                ("bx", "b", "x"),
                ("xc", "x", "c"),
            ],
        )
    }

    fn unchained_base() -> LayoutProblem {
        graph_with(
            &["a", "b", "c", "d"],
            &[("ab", "a", "b"), ("cd", "c", "d")],
        )
    }

    #[test]
    fn layered_coordinate_seeding_does_not_freeze_ranks_or_order() {
        let engine = GraphvizAlgorithm::with_continuity_experiment(Engine::Dot);
        let options = LayoutEngineOptions::default();

        let first = run_layout(&engine, &unchained_base(), &options, None).expect("first layout");
        let native = run_layout(&engine, &unchained_graph(), &options, Some(&first))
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
