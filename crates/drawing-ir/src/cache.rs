//! Chunk-log driven analysis cache invalidation (T-092, GOAL.md D-07 / I6).
//!
//! Incremental revisions are an append-only log of chunks: a [`StorageModule`]
//! never rewrites an existing chunk and only pushes new ones (T-017).  This
//! module turns that log into the invalidation signal for derived analyses:
//!
//! - [`ChunkChangeLog`] is an immutable snapshot of a storage revision.  It
//!   records a deterministic [`RevisionToken`] and the FNV-1a content hash of
//!   every chunk in id order.
//! - [`ChunkChangeLog::since`] reports the chunks appended after a previous
//!   snapshot.  An unchanged log yields no appended chunks, so dependent
//!   analyses are preserved (zero invalidation).
//! - [`ChunkDependency`] lets one analysis declare which chunk-level inputs it
//!   reads (`Any`, a set of [`ChunkKind`]s, a set of content hashes, or a set
//!   of chunk ids).  Appending an unrelated chunk therefore only invalidates
//!   the analyses that actually depend on it.
//! - [`ChunkAnalysisCache`] stores analyses together with their dependency and
//!   removes them only when an appended chunk affects that dependency.  A
//!   recomputation always runs the same pure closure a fresh run would, so the
//!   cached value is bit-identical to a from-scratch computation.
//!
//! The cache is per session: it owns its entries and its last snapshot, and it
//! never installs a process-global cache.  Two instances over the same storage
//! are fully independent.
//!
//! ```text
//! let mut cache = ChunkAnalysisCache::from_storage(&storage);
//! let sizes = cache.label_sizes(&storage, &metrics, &labels, &font);
//! // append a revision ...
//! let report = cache.sync(&storage);
//! // report.invalidated names only the analyses whose chunks changed.
//! ```

use crate::diff::chunk_content_hash;
use crate::ir::{ChunkId, ChunkKind, StorageModule};
use crate::text_metrics::{FontSpec, TextMeasurement, TextMetrics};
use std::any::Any;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// Deterministic identity of one storage revision, derived from the ordered
/// chunk content hashes.  Equal tokens mean the same append log.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RevisionToken(pub u64);

/// One chunk's contribution to the append log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChunkFingerprint {
    pub id: ChunkId,
    pub kind: ChunkKind,
    /// FNV-1a hash of the chunk bytes ([`chunk_content_hash`]).
    pub hash: u64,
    pub bytes: usize,
}

/// Immutable snapshot of a [`StorageModule`]'s appended chunk sequence.
///
/// The snapshot borrows nothing: later appends to the storage do not mutate it,
/// which is what makes [`ChunkChangeLog::since`] meaningful.  It does retain
/// the directory's append-lineage token so [`ChunkChangeLog::update`] can
/// reuse an unchanged prefix without re-hashing it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChunkChangeLog {
    chunks: Vec<ChunkFingerprint>,
    revision: RevisionToken,
    origin: Option<Arc<()>>,
}

fn fingerprint(id: ChunkId, chunk: &crate::ir::Chunk) -> ChunkFingerprint {
    ChunkFingerprint {
        id,
        kind: chunk.kind(),
        hash: chunk_content_hash(chunk.as_bytes()),
        bytes: chunk.byte_len(),
    }
}

impl ChunkChangeLog {
    /// Snapshot the current chunk directory of `storage`, in chunk id order.
    pub fn from_storage(storage: &StorageModule) -> ChunkChangeLog {
        let mut chunks = Vec::with_capacity(storage.dir.len());
        let mut revision = FNV_OFFSET;
        for (id, chunk) in storage.dir.iter() {
            let chunk = fingerprint(id, chunk);
            fold_revision(&mut revision, &chunk);
            chunks.push(chunk);
        }
        ChunkChangeLog {
            chunks,
            revision: RevisionToken(revision),
            origin: Some(storage.dir.origin().clone()),
        }
    }

    /// Advance this snapshot to `storage` and report what changed.
    ///
    /// When `storage` shares the directory lineage stored in this log, the
    /// existing chunk prefix is appended-only by construction (chunks are
    /// private and never rewritten), so only the newly appended chunks are
    /// hashed.  Any other transition (regeneration, a foreign storage) falls
    /// back to a full snapshot and the existing fail-closed prefix check.
    pub fn update(&mut self, storage: &StorageModule) -> ChunkChanges {
        let same_lineage = self
            .origin
            .as_ref()
            .is_some_and(|origin| Arc::ptr_eq(origin, storage.dir.origin()));
        if same_lineage && self.chunks.len() <= storage.dir.len() {
            let start = self.chunks.len();
            let mut revision = self.revision.0;
            let mut appended = Vec::with_capacity(storage.dir.len() - start);
            for (id, chunk) in storage.dir.iter().skip(start) {
                let chunk = fingerprint(id, chunk);
                fold_revision(&mut revision, &chunk);
                appended.push(chunk);
            }
            self.chunks.extend_from_slice(&appended);
            self.revision = RevisionToken(revision);
            return ChunkChanges {
                appended,
                rewritten: false,
            };
        }
        let next = ChunkChangeLog::from_storage(storage);
        let changes = next.since(self);
        *self = next;
        changes
    }

    pub fn revision(&self) -> RevisionToken {
        self.revision
    }

    pub fn chunks(&self) -> &[ChunkFingerprint] {
        &self.chunks
    }

    pub fn len(&self) -> usize {
        self.chunks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    /// Content hashes of every chunk, in id order.
    pub fn content_hashes(&self) -> impl Iterator<Item = u64> + '_ {
        self.chunks.iter().map(|chunk| chunk.hash)
    }

    /// Detect changes since `previous`.
    ///
    /// Because the log is append-only, `previous` is expected to be a prefix of
    /// `self`.  When it is not (a regeneration or a foreign snapshot), the log
    /// is treated as rewritten and every dependency is considered affected.
    pub fn since(&self, previous: &ChunkChangeLog) -> ChunkChanges {
        let prefix = previous.chunks.len() <= self.chunks.len()
            && previous
                .chunks
                .iter()
                .zip(self.chunks.iter())
                .all(|(old, new)| old == new);
        if prefix {
            ChunkChanges {
                appended: self.chunks[previous.chunks.len()..].to_vec(),
                rewritten: false,
            }
        } else {
            ChunkChanges {
                appended: self.chunks.clone(),
                rewritten: true,
            }
        }
    }
}

fn fold_revision(revision: &mut u64, chunk: &ChunkFingerprint) {
    let mut write = |bytes: &[u8]| {
        for &byte in bytes {
            *revision ^= u64::from(byte);
            *revision = revision.wrapping_mul(FNV_PRIME);
        }
    };
    write(&chunk.id.0.to_le_bytes());
    write(&chunk.kind.as_u16().to_le_bytes());
    write(&chunk.hash.to_le_bytes());
    write(&(chunk.bytes as u64).to_le_bytes());
}

/// Chunks appended between two snapshots (or a flagged rewrite).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChunkChanges {
    /// Chunks that exist in `self` but not in the previous snapshot, in id
    /// order.  Empty means the revision did not grow.
    pub appended: Vec<ChunkFingerprint>,
    /// `true` when `previous` was not an append-only prefix of `self`, so the
    /// change cannot be expressed as "these chunks were appended".
    pub rewritten: bool,
}

impl ChunkChanges {
    pub fn is_empty(&self) -> bool {
        !self.rewritten && self.appended.is_empty()
    }

    pub fn revision_changed(&self) -> bool {
        self.rewritten || !self.appended.is_empty()
    }

    pub fn appended_chunks(&self) -> usize {
        self.appended.len()
    }

    /// Whether these changes invalidate an analysis that declared `dependency`.
    pub fn affects(&self, dependency: &ChunkDependency) -> bool {
        if self.rewritten {
            // A non append-only transition cannot be reasoned about at chunk
            // granularity; fail closed and invalidate every dependency.
            return true;
        }
        match dependency {
            ChunkDependency::Any => !self.appended.is_empty(),
            ChunkDependency::Kinds(kinds) => self
                .appended
                .iter()
                .any(|chunk| kinds.contains(&chunk.kind)),
            ChunkDependency::ContentHashes(hashes) => self
                .appended
                .iter()
                .any(|chunk| hashes.contains(&chunk.hash)),
            ChunkDependency::Ids(ids) => self.appended.iter().any(|chunk| ids.contains(&chunk.id)),
        }
    }
}

/// The chunk-level inputs an analysis reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChunkDependency {
    /// Depends on the whole revision: any append invalidates it.
    Any,
    /// Depends on chunks of these kinds (for example `Element`/`Attribute` for
    /// text-derived analyses, `Layout` for layout results).
    Kinds(BTreeSet<ChunkKind>),
    /// Depends on chunk content identified by hash, regardless of kind.
    ContentHashes(BTreeSet<u64>),
    /// Depends on specific chunk ids (stable across appends).
    Ids(BTreeSet<ChunkId>),
}

impl ChunkDependency {
    pub fn any() -> ChunkDependency {
        ChunkDependency::Any
    }

    pub fn kinds(kinds: impl IntoIterator<Item = ChunkKind>) -> ChunkDependency {
        ChunkDependency::Kinds(kinds.into_iter().collect())
    }

    pub fn content_hashes(hashes: impl IntoIterator<Item = u64>) -> ChunkDependency {
        ChunkDependency::ContentHashes(hashes.into_iter().collect())
    }

    pub fn ids(ids: impl IntoIterator<Item = ChunkId>) -> ChunkDependency {
        ChunkDependency::Ids(ids.into_iter().collect())
    }
}

/// Outcome of one [`ChunkAnalysisCache::sync`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InvalidationReport {
    pub revision: RevisionToken,
    /// Number of chunks appended since the previous snapshot.
    pub appended_chunks: usize,
    /// Names of analyses removed because an appended chunk affected them.
    pub invalidated: Vec<String>,
    /// Whether the log was rewritten rather than appended to.
    pub rewritten: bool,
}

impl InvalidationReport {
    pub fn is_empty(&self) -> bool {
        self.appended_chunks == 0 && !self.rewritten && self.invalidated.is_empty()
    }

    pub fn invalidated_len(&self) -> usize {
        self.invalidated.len()
    }
}

struct CachedEntry {
    dependency: ChunkDependency,
    value: Box<dyn Any>,
}

/// Per-session, chunk-log driven cache around derived analyses.
///
/// Call [`ChunkAnalysisCache::sync`] (or the typed entry points, which sync
/// first) before reading.  An analysis is removed only when the newly appended
/// chunks affect its declared [`ChunkDependency`]; a revision with no appends
/// never invalidates anything.
#[derive(Default)]
pub struct ChunkAnalysisCache {
    log: ChunkChangeLog,
    entries: BTreeMap<String, CachedEntry>,
    computations: u64,
    invalidations: u64,
}

impl ChunkAnalysisCache {
    pub fn new() -> ChunkAnalysisCache {
        ChunkAnalysisCache::default()
    }

    /// Create an empty cache whose baseline is `storage`'s current revision.
    pub fn from_storage(storage: &StorageModule) -> ChunkAnalysisCache {
        ChunkAnalysisCache {
            log: ChunkChangeLog::from_storage(storage),
            ..ChunkAnalysisCache::default()
        }
    }

    /// The revision the cache is currently consistent with.
    pub fn revision(&self) -> RevisionToken {
        self.log.revision()
    }

    pub fn change_log(&self) -> &ChunkChangeLog {
        &self.log
    }

    /// Advance the baseline to `storage` and invalidate affected analyses.
    pub fn sync(&mut self, storage: &StorageModule) -> InvalidationReport {
        let changes = self.log.update(storage);
        if changes.is_empty() {
            return InvalidationReport {
                revision: self.log.revision(),
                ..InvalidationReport::default()
            };
        }
        let names: Vec<String> = self.entries.keys().cloned().collect();
        let mut invalidated = Vec::new();
        for name in names {
            let affected = self
                .entries
                .get(&name)
                .map(|entry| changes.affects(&entry.dependency))
                .unwrap_or(false);
            if affected {
                self.entries.remove(&name);
                invalidated.push(name);
                self.invalidations += 1;
            }
        }
        InvalidationReport {
            revision: self.log.revision(),
            appended_chunks: changes.appended.len(),
            invalidated,
            rewritten: changes.rewritten,
        }
    }

    pub fn contains(&self, name: &str) -> bool {
        self.entries.contains_key(name)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Number of times a compute closure actually ran.
    pub fn computations(&self) -> u64 {
        self.computations
    }

    /// Number of entries removed by invalidation.
    pub fn invalidations(&self) -> u64 {
        self.invalidations
    }

    pub fn invalidate(&mut self, name: &str) -> bool {
        let removed = self.entries.remove(name).is_some();
        if removed {
            self.invalidations += 1;
        }
        removed
    }

    /// Return the analysis `name` for `storage`, syncing first and computing it
    /// only when it is absent (fresh, invalidated, or declared a different
    /// dependency).  The compute closure is pure: its result is exactly what a
    /// from-scratch run would produce.
    pub fn get_or_compute<T: Any>(
        &mut self,
        storage: &StorageModule,
        name: &str,
        dependency: ChunkDependency,
        compute: impl FnOnce() -> T,
    ) -> &T {
        self.sync(storage);
        let valid = matches!(
            self.entries.get(name),
            Some(entry) if entry.dependency == dependency && entry.value.is::<T>()
        );
        if !valid {
            self.entries.insert(
                name.to_string(),
                CachedEntry {
                    dependency,
                    value: Box::new(compute()),
                },
            );
            self.computations += 1;
        }
        self.entries
            .get(name)
            .and_then(|entry| entry.value.downcast_ref::<T>())
            .expect("entry was just inserted with the requested type")
    }

    /// Read an already-computed analysis only if it is still valid for
    /// `storage`.  This syncs and therefore never returns a stale value.
    pub fn get<T: Any>(&mut self, storage: &StorageModule, name: &str) -> Option<&T> {
        self.sync(storage);
        self.entries
            .get(name)
            .and_then(|entry| entry.value.downcast_ref::<T>())
    }

    /// Label-size analysis backed by a real [`TextMetrics`] backend.
    ///
    /// Labels live in element/attribute chunks, so the analysis declares a
    /// `Kinds({Element, Attribute})` dependency: appending a layout or draw
    /// chunk preserves it, while appending a diagram revision invalidates it.
    pub fn label_sizes<M: TextMetrics>(
        &mut self,
        storage: &StorageModule,
        metrics: &M,
        labels: &[String],
        font: &FontSpec,
    ) -> &LabelSizes {
        self.get_or_compute(
            storage,
            LABEL_SIZES_ANALYSIS,
            ChunkDependency::kinds([ChunkKind::Element, ChunkKind::Attribute]),
            || LabelSizes::compute(metrics, labels, font),
        )
    }
}

/// Name of the built-in label-size analysis.
pub const LABEL_SIZES_ANALYSIS: &str = "label-sizes";

/// Measured sizes of a label set, computed by a [`TextMetrics`] backend.
///
/// `TextMeasurement` compares by value (IEEE-754 bit pattern via `f64`), so
/// [`LabelSizes::compute`] is a deterministic, bit-identical recomputation of
/// any cached instance.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LabelSizes {
    pub sizes: Vec<TextMeasurement>,
}

impl LabelSizes {
    pub fn compute<M: TextMetrics>(metrics: &M, labels: &[String], font: &FontSpec) -> LabelSizes {
        LabelSizes {
            sizes: labels
                .iter()
                .map(|label| metrics.measure(label, font))
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{ChunkBuilder, ColumnSpec, ColumnType};
    use crate::model::{Attr, Module as ModelModule, Operation};
    use std::cell::Cell;

    #[derive(Default)]
    struct CountingMetrics {
        calls: Cell<u64>,
    }

    impl TextMetrics for CountingMetrics {
        fn measure(&self, text: &str, font: &FontSpec) -> TextMeasurement {
            self.calls.set(self.calls.get() + 1);
            let size = font.normalized_size();
            let mut width = text.chars().count() as f64 * size;
            if font.bold {
                width += 1.0;
            }
            TextMeasurement {
                width,
                height: size,
                ascent: size,
                baseline_offset: 0.0,
            }
        }
    }

    fn node(id: &str, label: &str) -> Operation {
        Operation::new("diagram.node")
            .with_attr("id", Attr::str(id))
            .with_attr("label", Attr::str(label))
    }

    fn module(ops: Vec<Operation>) -> ModelModule {
        ModelModule::new(ops)
    }

    fn labels() -> Vec<String> {
        vec!["alpha".to_string(), "béta".to_string(), "".to_string()]
    }

    fn font() -> FontSpec {
        FontSpec::new("Test Sans", 12.0, false, false).expect("valid font")
    }

    fn push_layout_chunk(storage: &mut StorageModule) {
        let mut builder = ChunkBuilder::new(
            ChunkKind::Layout,
            &[ColumnSpec::new("seed", ColumnType::U64)],
        );
        builder.begin_row().unwrap();
        builder.set_u64("seed", 7).unwrap();
        builder.end_row().unwrap();
        storage.dir.push(builder.finish().unwrap());
    }

    #[test]
    fn no_append_is_zero_invalidation() {
        let storage = StorageModule::from_model(&module(vec![node("a", "A")])).expect("encode");
        let metrics = CountingMetrics::default();
        let mut cache = ChunkAnalysisCache::from_storage(&storage);
        let first = cache
            .label_sizes(&storage, &metrics, &labels(), &font())
            .clone();
        assert_eq!(cache.computations(), 1);

        let report = cache.sync(&storage);
        assert!(report.is_empty());
        assert_eq!(report.invalidated_len(), 0);
        assert_eq!(report.appended_chunks, 0);
        assert_eq!(cache.invalidations(), 0);

        let second = cache
            .label_sizes(&storage, &metrics, &labels(), &font())
            .clone();
        assert_eq!(cache.computations(), 1, "no recompute without an append");
        assert_eq!(first, second);
    }

    #[test]
    fn unrelated_chunk_preserves_dependent_cache() {
        let mut storage = StorageModule::from_model(&module(vec![node("a", "A")])).expect("encode");
        let metrics = CountingMetrics::default();
        let mut cache = ChunkAnalysisCache::from_storage(&storage);
        let sizes = cache
            .label_sizes(&storage, &metrics, &labels(), &font())
            .clone();

        push_layout_chunk(&mut storage);
        let report = cache.sync(&storage);
        assert_eq!(report.appended_chunks, 1);
        assert_eq!(report.invalidated_len(), 0, "layout chunk is unrelated");
        assert!(cache.contains(LABEL_SIZES_ANALYSIS));

        let cached = cache
            .label_sizes(&storage, &metrics, &labels(), &font())
            .clone();
        assert_eq!(cache.computations(), 1, "dependent cache was preserved");
        assert_eq!(cached, sizes);
    }

    #[test]
    fn matching_chunk_invalidates_and_recomputes() {
        let mut storage = StorageModule::from_model(&module(vec![node("a", "A")])).expect("encode");
        let metrics = CountingMetrics::default();
        let mut cache = ChunkAnalysisCache::from_storage(&storage);
        cache.label_sizes(&storage, &metrics, &labels(), &font());
        assert_eq!(cache.computations(), 1);

        storage
            .append_model(&module(vec![node("a", "A"), node("b", "B")]))
            .expect("append");
        let report = cache.sync(&storage);
        assert!(report.appended_chunks > 0);
        assert_eq!(report.invalidated, vec![LABEL_SIZES_ANALYSIS.to_string()]);
        assert!(!cache.contains(LABEL_SIZES_ANALYSIS));
        assert_eq!(cache.invalidations(), 1);

        let recomputed = cache
            .label_sizes(&storage, &metrics, &labels(), &font())
            .clone();
        assert_eq!(cache.computations(), 2, "matching chunk forces recompute");
        assert_eq!(
            recomputed,
            LabelSizes::compute(&metrics, &labels(), &font()),
            "cached result is bit-identical to a fresh computation"
        );
    }

    #[test]
    fn cached_value_equals_recompute_exactly() {
        let storage = StorageModule::from_model(&module(vec![node("a", "A")])).expect("encode");
        let metrics = CountingMetrics::default();
        let mut cache = ChunkAnalysisCache::from_storage(&storage);
        let cached = cache
            .label_sizes(&storage, &metrics, &labels(), &font())
            .clone();
        let fresh = LabelSizes::compute(&metrics, &labels(), &font());
        assert_eq!(cached, fresh);
        assert!(cached.sizes[0].is_finite());
    }

    #[test]
    fn dependency_on_kind_lists_only_matching_chunks() {
        let mut storage = StorageModule::from_model(&module(vec![node("a", "A")])).expect("encode");
        let mut cache = ChunkAnalysisCache::from_storage(&storage);
        let _ = cache.get_or_compute(
            &storage,
            "layout-result",
            ChunkDependency::kinds([ChunkKind::Layout]),
            || 1u64,
        );
        assert_eq!(cache.computations(), 1);

        // Append an element revision: does not affect a layout-kind analysis.
        storage
            .append_model(&module(vec![node("a", "A"), node("b", "B")]))
            .expect("append");
        let report = cache.sync(&storage);
        assert_eq!(report.invalidated_len(), 0);
        assert!(cache.contains("layout-result"));

        // Append a layout chunk: invalidates the layout-kind analysis.
        push_layout_chunk(&mut storage);
        let report = cache.sync(&storage);
        assert_eq!(report.invalidated, vec!["layout-result".to_string()]);
        assert!(!cache.contains("layout-result"));
    }
    #[test]
    fn content_hash_dependency_ignores_unrelated_appends() {
        let mut storage = StorageModule::from_model(&module(vec![node("a", "A")])).expect("encode");
        let log = ChunkChangeLog::from_storage(&storage);
        let target = log.chunks()[0];
        let mut cache = ChunkAnalysisCache::from_storage(&storage);
        cache.get_or_compute(
            &storage,
            "exact",
            ChunkDependency::content_hashes([target.hash]),
            || 7u64,
        );
        // A layout chunk has a different content hash, so the dependency is
        // untouched even though the revision grew.
        push_layout_chunk(&mut storage);
        let report = cache.sync(&storage);
        assert_eq!(report.invalidated_len(), 0);
        assert!(cache.contains("exact"));
    }

    #[test]
    fn revision_token_is_deterministic() {
        let storage = StorageModule::from_model(&module(vec![node("a", "A"), node("b", "B")]))
            .expect("encode");
        let a = ChunkChangeLog::from_storage(&storage);
        let b = ChunkChangeLog::from_storage(&storage);
        assert_eq!(a.revision(), b.revision());
        assert_eq!(
            a.content_hashes().collect::<Vec<_>>(),
            b.content_hashes().collect::<Vec<_>>()
        );
        assert!(a.since(&b).is_empty());
        assert_eq!(a.since(&b).appended_chunks(), 0);
    }

    #[test]
    fn appended_chunks_report_content_hashes() {
        let mut storage = StorageModule::from_model(&module(vec![node("a", "A")])).expect("encode");
        let before = ChunkChangeLog::from_storage(&storage);
        storage
            .append_model(&module(vec![node("a", "A"), node("b", "B")]))
            .expect("append");
        let after = ChunkChangeLog::from_storage(&storage);
        assert_ne!(before.revision(), after.revision());
        let changes = after.since(&before);
        assert!(!changes.rewritten);
        assert!(changes.appended_chunks() > 0);
        assert_eq!(
            changes
                .appended
                .iter()
                .map(|chunk| chunk.hash)
                .collect::<Vec<_>>(),
            after
                .content_hashes()
                .skip(before.len())
                .collect::<Vec<_>>()
        );
        assert!(changes.affects(&ChunkDependency::Any));
    }

    #[test]
    fn two_sessions_are_isolated() {
        let mut storage = StorageModule::from_model(&module(vec![node("a", "A")])).expect("encode");
        let metrics_a = CountingMetrics::default();
        let metrics_b = CountingMetrics::default();
        let mut session_a = ChunkAnalysisCache::from_storage(&storage);
        let mut session_b = ChunkAnalysisCache::from_storage(&storage);
        session_a.label_sizes(&storage, &metrics_a, &labels(), &font());
        session_b.label_sizes(&storage, &metrics_b, &labels(), &font());
        assert_eq!(session_a.computations(), 1);
        assert_eq!(session_b.computations(), 1);

        storage
            .append_model(&module(vec![node("a", "A"), node("b", "B")]))
            .expect("append");
        let report_a = session_a.sync(&storage);
        assert_eq!(report_a.invalidated_len(), 1);
        // Session B has not synced and is untouched by A's invalidation.
        assert!(session_b.contains(LABEL_SIZES_ANALYSIS));
        assert_eq!(session_b.invalidations(), 0);

        let report_b = session_b.sync(&storage);
        assert_eq!(report_b.invalidated_len(), 1);
        assert_eq!(session_b.invalidations(), 1);
    }

    #[test]
    fn incremental_update_matches_full_snapshot() {
        let mut storage = StorageModule::from_model(&module(vec![node("a", "A")])).expect("encode");
        let mut log = ChunkChangeLog::from_storage(&storage);
        for round in 0..4 {
            storage
                .append_model(&module(vec![
                    node("a", "A"),
                    node("b", &format!("B{round}")),
                ]))
                .expect("append");
            let before_len = log.len();
            let changes = log.update(&storage);
            assert!(!changes.rewritten);
            assert!(!changes.is_empty());
            let full = ChunkChangeLog::from_storage(&storage);
            assert_eq!(log.revision(), full.revision());
            assert_eq!(log.chunks(), full.chunks());
            assert_eq!(changes.appended, full.chunks()[before_len..]);
        }
    }

    #[test]
    fn incremental_update_detects_foreign_storage() {
        let storage_a = StorageModule::from_model(&module(vec![node("a", "A")])).expect("encode a");
        let storage_b = StorageModule::from_model(&module(vec![node("a", "A"), node("b", "B")]))
            .expect("encode b");
        let mut log = ChunkChangeLog::from_storage(&storage_a);
        let changes = log.update(&storage_b);
        assert_eq!(
            log.revision(),
            ChunkChangeLog::from_storage(&storage_b).revision()
        );
        assert!(!changes.is_empty());
    }

    #[test]
    fn rewrite_fails_closed() {
        let module_a = module(vec![node("a", "A")]);
        let module_b = module(vec![node("b", "B"), node("c", "C")]);
        let storage_a = StorageModule::from_model(&module_a).expect("encode a");
        let storage_b = StorageModule::from_model(&module_b).expect("encode b");
        let mut cache = ChunkAnalysisCache::from_storage(&storage_a);
        cache.get_or_compute(
            &storage_a,
            "dep",
            ChunkDependency::kinds([ChunkKind::Draw]),
            || 3u64,
        );
        let report = cache.sync(&storage_b);
        assert!(report.rewritten);
        assert_eq!(report.invalidated, vec!["dep".to_string()]);
    }
}
