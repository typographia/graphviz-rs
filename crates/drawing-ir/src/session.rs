//! Document-scoped incremental session (T-098, GOAL.md D-07 / D-08 / I6).
//!
//! A [`Session`] owns one document's append-only revision log: a
//! [`StorageModule`] plus the document-level incremental state (the current
//! model, the current revision number and the last full-regeneration
//! baseline).  Each [`Session::apply`] appends a new revision; existing chunks
//! are never rewritten.  When the append log grows past a caller-chosen
//! factor, [`Session::regenerate`] re-encodes the current model from scratch,
//! producing exactly the bytes a fresh [`Session::from_model`] would.
//!
//! Incremental state is **session-scoped and never process-global**.  The
//! one-shot entry points (the CLI, `render(source)`, wasm `convert`) must build
//! a new session per call via [`Session::one_shot`]; their output is therefore
//! independent of any earlier call or of another live session.
//!
//! Determinism is defined over the revision sequence: the *current model* is
//! equal at every revision, and after a full regeneration the container bytes
//! are identical to a one-shot session over the same model.  Between
//! regenerations only content-addressed caches whose results are identical to
//! recomputation may be shared across sessions (D-08); this module deliberately
//! keeps no such cross-session cache.
//!
//! [`RenderFingerprint`] bundles the structural model hash and the container
//! bytes hash so tests can compare "same content reached differently" without
//! depending on the revision log itself.

use crate::delta::LayoutDelta;
use crate::diff::chunk_content_hash;
use crate::ir::{ChunkError, StorageModule};
use crate::layout_chunk::{LayoutChunk, LayoutChunkError};
use crate::model::Module as ModelModule;
use crate::text::semantic_hash;

/// Default regeneration threshold (T-094): regenerate once the append log has
/// grown past this multiple of the live revision size.
///
/// Each revision currently appends one full encoded revision, so `8` bounds
/// the append log at roughly nine revisions (~2.6 MB for the 1k-node
/// workload).  On that workload it amortizes a 1k-node full regeneration to
/// under 1 ms per edit while keeping the append-only memory bounded; larger
/// factors only grow memory, smaller factors pay more regeneration.  The
/// measured baseline and rationale live in `incremental-slo-baseline.json`.
pub const DEFAULT_REGENERATE_APPEND_FACTOR: f64 = 8.0;

/// Result of appending one revision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RevisionInfo {
    /// Revision number of the newly appended revision (starts at 1).
    pub revision: u64,
    /// Revision number of the last full regeneration (baseline).
    pub base_revision: u64,
    /// Bytes appended by this revision.
    pub appended_bytes: usize,
    /// Bytes appended since the last full regeneration.
    pub total_appended_bytes: usize,
    /// Bytes of the chunks referenced by the current manifest.
    pub live_bytes: usize,
    /// Number of chunks currently in the revision log.
    pub chunks: usize,
}

/// Deterministic content fingerprint for tests and equivalence gates.
///
/// `semantic_hash` hashes the current model structurally; `container_hash` /
/// `container_len` cover the current container bytes.  Two sessions with the
/// same content have the same `semantic_hash` at every revision, and the same
/// full fingerprint after a full regeneration.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RenderFingerprint {
    pub semantic_hash: u64,
    pub container_hash: u64,
    pub container_len: usize,
}

/// One document's append-only incremental state.
#[derive(Clone, Debug)]
pub struct Session {
    storage: StorageModule,
    model: ModelModule,
    revision: u64,
    base_revision: u64,
    /// Layout chunk retained for the next continuity revision.  It is
    /// deliberately not part of the container; threshold regeneration drops
    /// it so the next layout is recomputed from scratch (T-093).
    layout: Option<LayoutChunk>,
}

impl Session {
    /// Create an empty document at revision 0.
    ///
    /// The first revision is the empty baseline; the first [`Session::apply`]
    /// appends revision 1.
    pub fn new() -> Session {
        let model = ModelModule::default();
        let storage = StorageModule::from_model(&model).expect("an empty module always encodes");
        Session {
            storage,
            model,
            revision: 0,
            base_revision: 0,
            layout: None,
        }
    }

    /// Build a session whose revision 0 (the baseline) already holds `model`.
    ///
    /// This is the constructor behind the one-shot APIs; see
    /// [`Session::one_shot`].
    pub fn from_model(model: &ModelModule) -> Result<Session, ChunkError> {
        let storage = StorageModule::from_model(model)?;
        Ok(Session {
            storage,
            model: model.clone(),
            revision: 0,
            base_revision: 0,
            layout: None,
        })
    }

    /// One-shot helper for the CLI, `render(source)` and wasm `convert`: every
    /// call creates a fresh session, so the result depends only on `model` and
    /// never on earlier calls or other live sessions.
    pub fn one_shot(model: &ModelModule) -> Result<Session, ChunkError> {
        Session::from_model(model)
    }

    /// Append `model` as the next revision.
    ///
    /// New chunks are appended to the log; chunks from earlier revisions are
    /// left byte-for-byte unchanged and remain readable.
    pub fn apply(&mut self, model: &ModelModule) -> Result<RevisionInfo, ChunkError> {
        let before = self.storage.appended_bytes;
        self.storage
            .append_model_with_previous(&self.model, model)?;
        self.model = model.clone();
        self.revision += 1;
        Ok(RevisionInfo {
            revision: self.revision,
            base_revision: self.base_revision,
            appended_bytes: self.storage.appended_bytes - before,
            total_appended_bytes: self.storage.appended_bytes,
            live_bytes: self.storage.live_bytes,
            chunks: self.storage.dir.len(),
        })
    }

    /// Apply an editor's current model as the next revision (T-090).
    pub fn apply_editor(
        &mut self,
        editor: &crate::incremental::ModuleEditor,
    ) -> Result<RevisionInfo, ChunkError> {
        self.apply(editor.module())
    }

    /// Append `model` and retain the supplied layout chunk for the next
    /// continuity revision.  Passing `None` keeps whatever chunk the session
    /// already holds; use [`Session::set_layout_chunk`] to clear it explicitly.
    ///
    /// The chunk is not encoded into the revision log: it is session-scoped
    /// continuity state and is dropped by [`Session::regenerate`].
    pub fn apply_with_layout(
        &mut self,
        model: &ModelModule,
        layout: Option<&LayoutChunk>,
    ) -> Result<RevisionInfo, ChunkError> {
        let info = self.apply(model)?;
        if let Some(layout) = layout {
            self.layout = Some(layout.clone());
        }
        Ok(info)
    }

    /// Layout chunk retained from the previous revision, if any.
    pub fn layout_chunk(&self) -> Option<&LayoutChunk> {
        self.layout.as_ref()
    }

    /// Replace or clear the retained continuity layout chunk.
    pub fn set_layout_chunk(&mut self, layout: Option<LayoutChunk>) {
        self.layout = layout;
    }

    /// Compute the delta from the retained layout chunk to `after`.
    ///
    /// Returns `None` when the session has no retained layout yet; otherwise
    /// the delta is computed directly from the chunk pair (identical chunks
    /// skip decoding the second layout).
    pub fn layout_delta(
        &self,
        after: &LayoutChunk,
    ) -> Result<Option<LayoutDelta>, LayoutChunkError> {
        self.layout
            .as_ref()
            .map(|before| before.delta(after))
            .transpose()
    }

    /// The current document model.
    pub fn current_model(&self) -> &ModelModule {
        &self.model
    }

    /// Current revision number (0 for a fresh session, then one per `apply`).
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Number of revisions in the document, including the baseline revision 0.
    pub fn revisions(&self) -> u64 {
        self.revision + 1
    }

    /// Revision number of the last full regeneration (the current baseline).
    pub fn base_revision(&self) -> u64 {
        self.base_revision
    }

    /// Access the underlying append-only storage (read-only).
    pub fn storage(&self) -> &StorageModule {
        &self.storage
    }

    /// Serialize the current state to the chunk container format.
    pub fn to_container(&self) -> Vec<u8> {
        self.storage.to_container()
    }

    /// Export the current revision in canonical order (T-016): the bytes match
    /// a fresh one-shot build even while the append-only log still holds old
    /// revisions and element patches.  The log itself is not rewritten.
    pub fn to_canonical_container(&self) -> Result<Vec<u8>, ChunkError> {
        self.storage.to_canonical_container()
    }

    /// True when the append log has grown past `factor` times the live
    /// revision size (callers may pass an explicit policy).
    pub fn should_regenerate(&self, factor: f64) -> bool {
        self.storage.should_regenerate(factor)
    }

    /// True when the append log has grown past the default threshold
    /// ([`DEFAULT_REGENERATE_APPEND_FACTOR`], established by T-094).  This is
    /// the policy callers should use when they do not have a custom one.
    pub fn should_regenerate_default(&self) -> bool {
        self.should_regenerate(DEFAULT_REGENERATE_APPEND_FACTOR)
    }

    /// Drop the append log and re-encode the current model from scratch.
    ///
    /// The storage afterwards is byte-identical to a fresh
    /// `StorageModule::from_model(current_model)`.  The document revision
    /// number keeps advancing (the edit history is not rewritten); the new
    /// baseline is recorded in [`Session::base_revision`].
    pub fn regenerate(&mut self) -> Result<(), ChunkError> {
        self.storage.regenerate(&self.model)?;
        self.base_revision = self.revision;
        // Continuity state is derived from the previous layout; regeneration
        // must make the next layout identical to a fresh one (D-07).
        self.layout = None;
        Ok(())
    }

    /// Verify the current chunk-backed revision at a trust boundary without
    /// decoding the owned model.  Revision logs with element patches fall back
    /// to the decoded verifier so the reported errors match
    /// [`crate::verify_at_boundary`] exactly.
    pub fn verify_at_boundary(&self) -> Result<(), Vec<crate::verify::VerifyError>> {
        self.storage.verify_at_boundary()
    }

    /// Verify the current chunk-backed revision with caller-owned scratch
    /// (zero allocations after warm-up on the happy path).
    pub fn verify_with_scratch(
        &self,
        scratch: &mut crate::verify::VerifyScratch,
    ) -> Result<(), Vec<crate::verify::VerifyError>> {
        crate::verify::verify_storage_with_scratch(&self.storage, scratch)
    }

    /// Deterministic fingerprint of the current model and container bytes.
    pub fn fingerprint(&self) -> RenderFingerprint {
        let container = self.to_container();
        RenderFingerprint {
            semantic_hash: semantic_hash(&self.model),
            container_hash: chunk_content_hash(&container),
            container_len: container.len(),
        }
    }
}

impl Default for Session {
    fn default() -> Session {
        Session::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Attr, Operation};
    use crate::text::print_generic;

    fn node(id: &str, rank: i64) -> Operation {
        Operation::new("diagram.node")
            .with_attr("id", Attr::str(id))
            .with_attr("rank", Attr::int(rank))
    }

    fn model(nodes: &[(&str, i64)]) -> ModelModule {
        ModelModule::new(
            nodes
                .iter()
                .map(|(id, rank)| node(id, *rank))
                .collect::<Vec<_>>(),
        )
    }

    fn assert_current(session: &Session, expected: &ModelModule) {
        assert_eq!(session.current_model(), expected);
        assert_eq!(
            &session
                .storage()
                .to_model()
                .expect("decode current storage"),
            expected
        );
        assert_eq!(
            print_generic(session.current_model()),
            print_generic(expected)
        );
    }

    fn one_shot_fingerprint(model: &ModelModule) -> RenderFingerprint {
        Session::one_shot(model)
            .expect("one-shot session")
            .fingerprint()
    }

    #[test]
    fn empty_session_starts_at_first_revision() {
        let session = Session::new();
        assert_eq!(session.revision(), 0);
        assert_eq!(session.revisions(), 1);
        assert_eq!(session.base_revision(), 0);
        assert!(session.current_model().ops.is_empty());
        assert_eq!(
            session.to_container(),
            StorageModule::from_model(&ModelModule::default())
                .unwrap()
                .to_container()
        );
        assert_eq!(
            session.fingerprint(),
            one_shot_fingerprint(&ModelModule::default())
        );
    }

    #[test]
    fn append_sequence_add_modify_remove_keeps_history() {
        let base = model(&[("a", 1)]);
        let mut session = Session::from_model(&base).unwrap();
        let baseline_chunks = session.storage().dir.len();
        let old_ptr = session
            .storage()
            .dir
            .get(crate::ir::ChunkId(0))
            .unwrap()
            .as_bytes()
            .as_ptr();
        let old_bytes = session
            .storage()
            .dir
            .get(crate::ir::ChunkId(0))
            .unwrap()
            .as_bytes()
            .to_vec();

        let added = model(&[("a", 1), ("b", 2)]);
        let info_add = session.apply(&added).unwrap();
        assert_eq!(info_add.revision, 1);
        assert_eq!(info_add.base_revision, 0);
        assert_eq!(info_add.total_appended_bytes, info_add.appended_bytes);
        assert!(info_add.appended_bytes > 0);
        assert_eq!(session.revisions(), 2);
        assert_eq!(session.storage().dir.len(), baseline_chunks * 2);
        assert_current(&session, &added);

        let modified = model(&[("a", 9), ("b", 2)]);
        let info_modify = session.apply(&modified).unwrap();
        assert_eq!(info_modify.revision, 2);
        assert!(info_modify.total_appended_bytes > info_add.total_appended_bytes);
        assert!(
            info_modify.appended_bytes < info_add.appended_bytes,
            "attribute-only edits append one element patch, not a full revision"
        );
        assert_eq!(session.storage().dir.len(), baseline_chunks * 2 + 1);
        let latest = session
            .storage()
            .index
            .latest(crate::ir::ElementId(0))
            .expect("element 0 is indexed");
        assert_eq!(
            session.storage().dir.get(latest.chunk).unwrap().kind(),
            crate::ir::ChunkKind::ElementPatch
        );
        assert_current(&session, &modified);

        let removed = model(&[("a", 9)]);
        let info_remove = session.apply(&removed).unwrap();
        assert_eq!(info_remove.revision, 3);
        assert_eq!(session.revisions(), 4);
        assert_eq!(session.storage().dir.len(), baseline_chunks * 3 + 1);
        assert_current(&session, &removed);

        let kept = session.storage().dir.get(crate::ir::ChunkId(0)).unwrap();
        assert_eq!(
            kept.as_bytes().as_ptr(),
            old_ptr,
            "old chunk must not be rewritten"
        );
        assert_eq!(
            kept.as_bytes(),
            old_bytes.as_slice(),
            "old chunk bytes must not change"
        );
        assert_eq!(session.storage().base, 0);
    }

    #[test]
    fn threshold_regeneration_matches_fresh_from_model() {
        let base = model(&[("a", 1)]);
        let mut session = Session::from_model(&base).unwrap();
        let mut current = base.clone();
        for round in 0..8 {
            current = model(&[("a", round + 1), ("b", round)]);
            session.apply(&current).unwrap();
        }
        assert!(session.should_regenerate(0.5));
        let revision_before = session.revision();
        let live = session.storage().live_bytes;

        session.regenerate().unwrap();

        assert_eq!(
            session.revision(),
            revision_before,
            "history is not rewritten"
        );
        assert_eq!(session.base_revision(), revision_before);
        assert_eq!(session.storage().appended_bytes, 0);
        assert_eq!(session.storage().live_bytes, live);
        assert_eq!(session.storage().dir.len(), {
            StorageModule::from_model(&current).unwrap().dir.len()
        });
        let fresh = Session::from_model(&current).unwrap();
        assert_eq!(session.to_container(), fresh.to_container());
        assert_eq!(session.fingerprint(), fresh.fingerprint());
        assert_current(&session, &current);
    }

    #[test]
    fn canonical_export_matches_one_shot_with_append_log_and_patches() {
        let base = model(&[("a", 1), ("b", 2), ("c", 3)]);
        let mut session = Session::from_model(&base).unwrap();
        let patched = model(&[("a", 7), ("b", 2), ("c", 3)]);
        session.apply(&patched).unwrap();
        let added = model(&[("a", 7), ("b", 2), ("c", 3), ("d", 4)]);
        session.apply(&added).unwrap();
        let edited = model(&[("a", 7), ("b", 2), ("c", 3), ("d", 9)]);
        session.apply(&edited).unwrap();
        let before = session.to_container();
        let fresh = Session::one_shot(&edited).unwrap().to_container();
        assert_ne!(before, fresh, "append log is expected to differ");
        let canonical = session.to_canonical_container().unwrap();
        assert_eq!(canonical, fresh);
        assert_eq!(
            session.to_container(),
            before,
            "export must not rewrite the log"
        );
        assert!(session.storage().appended_bytes > 0);
    }

    #[test]
    fn one_shot_and_incremental_converge_after_regenerate() {
        let target = model(&[("a", 2), ("b", 0), ("d", 4)]);
        let one_shot = Session::one_shot(&target).unwrap();

        let mut incremental = Session::new();
        incremental.apply(&model(&[("a", 1)])).unwrap();
        incremental
            .apply(&model(&[("a", 1), ("b", 2), ("c", 3)]))
            .unwrap();
        incremental
            .apply(&model(&[("a", 2), ("b", 2), ("c", 3)]))
            .unwrap();
        incremental.apply(&model(&[("a", 2), ("b", 0)])).unwrap();
        incremental.apply(&target).unwrap();

        assert_eq!(
            incremental.current_model(),
            one_shot.current_model(),
            "non-continuity semantics hold at every revision"
        );
        assert_eq!(
            incremental.fingerprint().semantic_hash,
            one_shot.fingerprint().semantic_hash
        );
        assert_ne!(
            incremental.fingerprint().container_hash,
            one_shot.fingerprint().container_hash,
            "the append log is expected to differ before regeneration"
        );

        incremental.regenerate().unwrap();
        assert_eq!(incremental.to_container(), one_shot.to_container());
        assert_eq!(incremental.fingerprint(), one_shot.fingerprint());
    }

    #[test]
    fn independent_sessions_interleave_without_shared_state() {
        let target_a = model(&[("a", 1)]);
        let target_b = model(&[("x", 7), ("y", 8)]);

        let mut a = Session::from_model(&model(&[("a", 0)])).unwrap();
        let mut b = Session::new();

        a.apply(&model(&[("a", 0), ("a2", 2)])).unwrap();
        b.apply(&model(&[("x", 7)])).unwrap();
        a.apply(&target_a).unwrap();
        b.apply(&target_b).unwrap();

        assert_eq!(a.current_model(), &target_a);
        assert_eq!(b.current_model(), &target_b);
        assert_eq!(a.revision(), 2);
        assert_eq!(b.revision(), 2);

        a.regenerate().unwrap();
        assert_eq!(a.fingerprint(), one_shot_fingerprint(&target_a));
        assert_eq!(
            b.fingerprint().semantic_hash,
            one_shot_fingerprint(&target_b).semantic_hash
        );
        assert_ne!(a.fingerprint(), b.fingerprint());
    }

    #[test]
    fn layout_delta_uses_retained_layout_chunk() {
        use crate::layout_problem::LayoutResult;
        let before = LayoutChunk::encode(&LayoutResult::default()).unwrap();
        let mut session = Session::new();
        assert!(session.layout_delta(&before).unwrap().is_none());
        session.set_layout_chunk(Some(before.clone()));
        let delta = session.layout_delta(&before).unwrap().expect("delta");
        assert!(delta.is_empty());
        let chunk = delta.to_chunk().unwrap();
        assert_eq!(chunk.decode().unwrap(), delta);
    }

    #[test]
    fn one_shot_is_repeatable_and_has_no_global_state() {
        let model = model(&[("a", 1), ("b", 2)]);
        let first = Session::one_shot(&model).unwrap();
        let first_container = first.to_container();
        let first_fingerprint = first.fingerprint();

        let mut live = Session::new();
        live.apply(&model).unwrap();
        live.apply(&model).unwrap();

        let second = Session::one_shot(&model).unwrap();
        assert_eq!(second.to_container(), first_container);
        assert_eq!(second.fingerprint(), first_fingerprint);
        assert_eq!(second.revision(), 0);
        assert_eq!(second.revisions(), 1);
        assert_eq!(live.current_model(), &model);
    }
}
