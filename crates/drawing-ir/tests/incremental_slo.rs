//! T-094: the incremental SLO workload is deterministic, correctness-preserving
//! and append-only.  Timing is exercised by the benchmark/gate; these tests
//! pin the deterministic and correctness invariants.

use drawing_ir::incremental::ModuleEditor;
use drawing_ir::ir::ChunkId;
use drawing_ir::session::{DEFAULT_REGENERATE_APPEND_FACTOR, Session};
use drawing_ir::slo::{run, workload};
use drawing_ir::{Attr, text::semantic_hash};

#[test]
fn workload_is_deterministic() {
    let a = workload(1_000);
    let b = workload(1_000);
    assert_eq!(a.ops.len(), 2_000);
    assert_eq!(semantic_hash(&a), semantic_hash(&b));
    assert_eq!(a, b);
}

#[test]
fn slo_run_is_deterministic_in_content_and_bytes() {
    let first = run(128, 24);
    let second = run(128, 24);

    // Fixed-seed workload: identical content, live size, per-revision appended
    // bytes, revision count and regeneration count on every host.
    assert_eq!(first.node_count, second.node_count);
    assert_eq!(first.revisions, second.revisions);
    assert_eq!(first.regenerate_factor, DEFAULT_REGENERATE_APPEND_FACTOR);
    assert_eq!(first.regenerations, second.regenerations);
    assert_eq!(first.live_bytes, second.live_bytes);
    assert_eq!(first.total_appended_bytes, second.total_appended_bytes);
    assert_eq!(
        first.appended_bytes.median_ns,
        second.appended_bytes.median_ns
    );
    assert_eq!(first.appended_bytes.min_ns, second.appended_bytes.min_ns);
    assert_eq!(first.appended_bytes.max_ns, second.appended_bytes.max_ns);
}

#[test]
fn slo_run_preserves_append_only_and_reference_equality() {
    let report = run(128, 24);
    assert!(
        report.old_chunks_never_rewritten,
        "appending a revision must not rewrite earlier chunks"
    );
    assert!(
        report.regeneration_matches_one_shot,
        "the regenerated container must equal a one-shot session"
    );
    assert_eq!(report.no_change_recomputations, 0);
    assert_eq!(report.no_change_invalidations, 0);
}

#[test]
fn same_content_one_shot_equals_incremental_after_regeneration() {
    let base = workload(64);
    let mut editor = ModuleEditor::from_module(base.clone());
    let mut session = Session::from_model(&base).expect("encode baseline");

    for revision in 0..12 {
        let index = (revision * 7) % 64;
        editor
            .set_attr(
                "diagram.node",
                &format!("n{index:05}"),
                "label",
                Attr::str(format!("edited {revision}")),
            )
            .expect("node exists");
        session.apply(editor.module()).expect("append revision");
    }

    let current = session.current_model().clone();
    let one_shot = Session::one_shot(&current).expect("one-shot encode");
    assert_eq!(
        semantic_hash(session.current_model()),
        semantic_hash(one_shot.current_model())
    );

    session.regenerate().expect("regenerate");
    assert_eq!(
        session.to_container(),
        one_shot.to_container(),
        "after regeneration the incremental log equals a one-shot session"
    );
    assert_eq!(session.fingerprint(), one_shot.fingerprint());
}

#[test]
fn appended_bytes_never_rewrite_existing_chunks() {
    let base = workload(32);
    let mut session = Session::from_model(&base).expect("encode baseline");
    let first = session.storage().dir.get(ChunkId(0)).expect("chunk 0");
    let first_ptr = first.as_bytes().as_ptr();
    let first_bytes = first.as_bytes().to_vec();
    let mut editor = ModuleEditor::from_module(base);

    for revision in 0..8 {
        editor
            .set_attr(
                "diagram.node",
                "n00000",
                "label",
                Attr::str(format!("r{revision}")),
            )
            .expect("node exists");
        let info = session.apply(editor.module()).expect("append");
        assert!(info.appended_bytes > 0);
        let chunk = session.storage().dir.get(ChunkId(0)).expect("chunk 0");
        assert_eq!(chunk.as_bytes().as_ptr(), first_ptr);
        assert_eq!(chunk.as_bytes(), first_bytes.as_slice());
    }
}
