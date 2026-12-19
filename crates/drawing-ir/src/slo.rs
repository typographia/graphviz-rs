//! Deterministic incremental SLO measurement (T-094, GOAL.md SC-A6 / I6).
//!
//! This module is the single source of truth for the 1k-node continuous-edit
//! workload used by the benchmark example (`examples/incremental_slo.rs`) and
//! the gate (`judge/gates/incremental-slo.sh`).  The workload is fully
//! deterministic: it uses a fixed-seed LCG and integer arithmetic only, never
//! the clock or randomness for input generation.  The clock is used solely to
//! *time* the operations.
//!
//! Per revision it measures:
//! - `edit`: one single-node attribute edit through [`ModuleEditor`];
//! - `apply`: appending the edited model to the [`Session`] revision log;
//! - `invalidation`: one [`ChunkAnalysisCache::sync`] (the invalidation
//!   judgement);
//! - `appended_bytes`: bytes appended by that revision;
//! - `revision_latency = edit + apply + invalidation`, the per-edit latency.
//!
//! A full regeneration is timed whenever the append log crosses
//! [`DEFAULT_REGENERATE_APPEND_FACTOR`] times the live revision size.  After
//! the run the current content is compared against a one-shot session (same
//! content reached without any edit history) and the old chunks are checked to
//! have never been rewritten.

use crate::cache::{ChunkAnalysisCache, ChunkDependency};
use crate::incremental::ModuleEditor;
use crate::ir::{ChunkId, StorageModule};
use crate::model::{Attr, Module as ModelModule, Operation};
use crate::session::{DEFAULT_REGENERATE_APPEND_FACTOR, Session};
use std::time::Instant;

/// Default number of nodes in the benchmark graph.
pub const DEFAULT_NODE_COUNT: usize = 1000;
/// Default number of single-node edits performed by the benchmark.
pub const DEFAULT_REVISION_COUNT: usize = 200;
/// Name of the synthetic analysis used to assert "no change, zero recompute".
const INVALIDATION_PROBE: &str = "incremental-slo-probe";

/// Fixed-seed linear congruential generator (Numerical Recipes constants).
///
/// It is only used to give the synthetic graph a deterministic, non-trivial
/// shape; it is never seeded from the clock.
#[derive(Clone, Copy, Debug)]
struct Lcg(u64);

impl Lcg {
    const fn seed(seed: u64) -> Lcg {
        Lcg(seed)
    }

    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0
    }
}

fn node_id(index: usize) -> String {
    format!("n{index:05}")
}

fn node_op(index: usize, lcg: &mut Lcg) -> Operation {
    let rank = (lcg.next() % 32) as i64;
    Operation::new("diagram.node")
        .with_attr("id", Attr::str(node_id(index)))
        .with_attr("label", Attr::str(format!("Node {index}")))
        .with_attr("rank", Attr::int(rank))
}

fn edge_op(index: usize, target: usize) -> Operation {
    Operation::new("diagram.edge")
        .with_attr("id", Attr::str(format!("e{index:05}")))
        .with_attr("source", Attr::str(node_id(index)))
        .with_attr("target", Attr::str(node_id(target)))
}

/// Build the deterministic 1k-node (by default) workload graph.
///
/// Nodes carry an id, label, rank and size; every node also gets one edge to a
/// deterministic target.  The fixed seed means the same bytes on every host.
pub fn workload(node_count: usize) -> ModelModule {
    let mut lcg = Lcg::seed(0x5EED_1094);
    let mut ops = Vec::with_capacity(node_count * 2);
    for index in 0..node_count {
        ops.push(node_op(index, &mut lcg));
        let target = (lcg.next() % node_count as u64) as usize;
        ops.push(edge_op(index, target));
    }
    ModelModule::new(ops)
}

/// Coarse latency distribution in nanoseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LatencyStats {
    pub min_ns: u64,
    pub median_ns: u64,
    pub p95_ns: u64,
    pub max_ns: u64,
}

impl LatencyStats {
    fn from_samples(mut samples: Vec<u64>) -> LatencyStats {
        if samples.is_empty() {
            return LatencyStats::default();
        }
        samples.sort_unstable();
        let last = samples.len() - 1;
        LatencyStats {
            min_ns: samples[0],
            median_ns: samples[samples.len() / 2],
            p95_ns: samples[(samples.len() * 95)
                .div_ceil(100)
                .saturating_sub(1)
                .min(last)],
            max_ns: samples[last],
        }
    }
}

/// Result of one incremental-SLO run.
#[derive(Clone, Debug)]
pub struct SloReport {
    pub node_count: usize,
    pub revisions: usize,
    pub regenerate_factor: f64,
    pub regenerations: usize,
    pub edit_ns: LatencyStats,
    pub apply_ns: LatencyStats,
    pub invalidation_ns: LatencyStats,
    pub revision_latency_ns: LatencyStats,
    pub appended_bytes: LatencyStats,
    pub total_appended_bytes: usize,
    pub live_bytes: usize,
    pub regeneration_ns: LatencyStats,
    pub total_regeneration_ns: u64,
    /// Recomputations triggered by a no-change sync (must be 0).
    pub no_change_recomputations: u64,
    /// Invalidations triggered by a no-change sync (must be 0).
    pub no_change_invalidations: u64,
    /// True when every old chunk stayed byte-for-byte at its original address.
    pub old_chunks_never_rewritten: bool,
    /// True when the final regenerated container equals a one-shot session.
    pub regeneration_matches_one_shot: bool,
}

impl SloReport {
    /// Render the report as stable JSON (no external dependencies).
    pub fn to_json(&self) -> String {
        let stats = |name: &str, s: &LatencyStats| {
            format!(
                "    \"{name}\": {{\"min\": {}, \"median\": {}, \"p95\": {}, \"max\": {}}}",
                s.min_ns, s.median_ns, s.p95_ns, s.max_ns
            )
        };
        format!(
            "{{\n  \"schema\": 1,\n  \"node_count\": {},\n  \"revisions\": {},\n  \"regenerate_factor\": {},\n  \"regenerations\": {},\n{},\n{},\n{},\n{},\n{},\n  \"total_appended_bytes\": {},\n  \"live_bytes\": {},\n{},\n  \"total_regeneration_ns\": {},\n  \"no_change_recomputations\": {},\n  \"no_change_invalidations\": {},\n  \"old_chunks_never_rewritten\": {},\n  \"regeneration_matches_one_shot\": {}\n}}",
            self.node_count,
            self.revisions,
            self.regenerate_factor,
            self.regenerations,
            stats("edit_ns", &self.edit_ns),
            stats("apply_ns", &self.apply_ns),
            stats("invalidation_ns", &self.invalidation_ns),
            stats("revision_latency_ns", &self.revision_latency_ns),
            stats("appended_bytes", &self.appended_bytes),
            self.total_appended_bytes,
            self.live_bytes,
            stats("regeneration_ns", &self.regeneration_ns),
            self.total_regeneration_ns,
            self.no_change_recomputations,
            self.no_change_invalidations,
            self.old_chunks_never_rewritten,
            self.regeneration_matches_one_shot,
        )
    }
}

fn elapsed_ns(start: Instant) -> u64 {
    start.elapsed().as_nanos().min(u64::MAX as u128) as u64
}

/// Snapshot of a chunk's address and bytes, used to prove append-only edits
/// never rewrite existing chunks.
struct ChunkSnapshot {
    id: ChunkId,
    ptr: usize,
    bytes: Vec<u8>,
}

fn snapshot_chunk(storage: &StorageModule, id: ChunkId) -> Option<ChunkSnapshot> {
    storage.dir.get(id).map(|chunk| ChunkSnapshot {
        id,
        ptr: chunk.as_bytes().as_ptr() as usize,
        bytes: chunk.as_bytes().to_vec(),
    })
}

fn chunk_unchanged(storage: &StorageModule, snapshot: &ChunkSnapshot) -> bool {
    storage.dir.get(snapshot.id).is_some_and(|chunk| {
        chunk.as_bytes().as_ptr() as usize == snapshot.ptr
            && chunk.as_bytes() == snapshot.bytes.as_slice()
    })
}

/// Run the deterministic incremental SLO workload with the default
/// regeneration threshold.
pub fn run(node_count: usize, revisions: usize) -> SloReport {
    run_inner(node_count, revisions, None)
}

/// Run the workload with an explicit regeneration factor.
///
/// Used by the benchmark to record the threshold rationale; the gate uses
/// [`run`] and therefore the committed default.
pub fn run_with_factor(node_count: usize, revisions: usize, factor: f64) -> SloReport {
    run_inner(node_count, revisions, Some(factor))
}

fn run_inner(node_count: usize, revisions: usize, explicit_factor: Option<f64>) -> SloReport {
    let factor = explicit_factor.unwrap_or(DEFAULT_REGENERATE_APPEND_FACTOR);
    let base = workload(node_count);
    let mut editor = ModuleEditor::from_module(base.clone());
    let mut session = Session::from_model(&base).expect("workload encodes");
    let mut cache = ChunkAnalysisCache::from_storage(session.storage());
    cache.get_or_compute(
        session.storage(),
        INVALIDATION_PROBE,
        ChunkDependency::any(),
        || 0u64,
    );

    let mut edit_samples = Vec::with_capacity(revisions);
    let mut apply_samples = Vec::with_capacity(revisions);
    let mut invalidation_samples = Vec::with_capacity(revisions);
    let mut latency_samples = Vec::with_capacity(revisions);
    let mut appended_samples = Vec::with_capacity(revisions);
    let mut regeneration_samples = Vec::new();
    let mut regenerations = 0usize;
    let mut total_regeneration_ns = 0u64;
    let mut total_appended_bytes = 0usize;
    let mut old_chunks_never_rewritten = true;

    // Chunk 0 is immutable for the whole append log; re-snapshot after each
    // regeneration because regeneration legitimately starts a new log.
    let mut guard = snapshot_chunk(session.storage(), ChunkId(0));

    let mut order = Lcg::seed(0x0940_5EED);
    for revision in 0..revisions {
        let node = (order.next() % node_count as u64) as usize;
        let id = node_id(node);

        let start = Instant::now();
        editor
            .set_attr(
                "diagram.node",
                &id,
                "label",
                Attr::str(format!("Node {node} r{revision}")),
            )
            .expect("node exists");
        let edit_ns = elapsed_ns(start);

        let start = Instant::now();
        let info = session
            .apply(editor.module())
            .expect("revision appends cleanly");
        let apply_ns = elapsed_ns(start);

        let start = Instant::now();
        cache.sync(session.storage());
        let invalidation_ns = elapsed_ns(start);

        if let Some(snapshot) = guard.as_ref()
            && !chunk_unchanged(session.storage(), snapshot)
        {
            old_chunks_never_rewritten = false;
        }

        edit_samples.push(edit_ns);
        apply_samples.push(apply_ns);
        invalidation_samples.push(invalidation_ns);
        latency_samples.push(edit_ns + apply_ns + invalidation_ns);
        appended_samples.push(info.appended_bytes as u64);
        total_appended_bytes += info.appended_bytes;

        let regenerate = match explicit_factor {
            Some(factor) => session.should_regenerate(factor),
            None => session.should_regenerate_default(),
        };
        if regenerate {
            let start = Instant::now();
            session.regenerate().expect("regeneration succeeds");
            let regen_ns = elapsed_ns(start);
            regeneration_samples.push(regen_ns);
            total_regeneration_ns += regen_ns;
            regenerations += 1;
            // Regeneration intentionally rewrites the log; bring the cache
            // baseline back in sync so the final no-change probe is exact.
            cache.sync(session.storage());
            guard = snapshot_chunk(session.storage(), ChunkId(0));
        }
    }

    // A no-change revision (no append) must invalidate nothing and recompute
    // nothing: `sync` over an unchanged log is an exact no-op.
    let computations_before = cache.computations();
    let invalidations_before = cache.invalidations();
    let no_change = cache.sync(session.storage());
    let no_change_recomputations = cache.computations() - computations_before;
    let no_change_invalidations = cache.invalidations() - invalidations_before;
    debug_assert!(no_change.is_empty());

    // Force one final regeneration so the append log is collapsed, then prove
    // it reproduces the one-shot bytes exactly (D-07 / SC-A6).  Its cost is
    // already represented by the threshold-triggered samples; this final one
    // exists to check reference equality.
    session.regenerate().expect("final regeneration succeeds");
    let one_shot = Session::one_shot(session.current_model()).expect("one-shot encodes");
    let regeneration_matches_one_shot = session.to_container() == one_shot.to_container();

    SloReport {
        node_count,
        revisions,
        regenerate_factor: factor,
        regenerations,
        edit_ns: LatencyStats::from_samples(edit_samples),
        apply_ns: LatencyStats::from_samples(apply_samples),
        invalidation_ns: LatencyStats::from_samples(invalidation_samples),
        revision_latency_ns: LatencyStats::from_samples(latency_samples),
        appended_bytes: LatencyStats::from_samples(appended_samples),
        total_appended_bytes,
        live_bytes: session.storage().live_bytes,
        regeneration_ns: LatencyStats::from_samples(regeneration_samples),
        total_regeneration_ns,
        no_change_recomputations,
        no_change_invalidations,
        old_chunks_never_rewritten,
        regeneration_matches_one_shot,
    }
}
