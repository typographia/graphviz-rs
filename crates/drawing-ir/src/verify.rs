//! Structural + TableGen-schema verifier for Drawing IR.

use crate::ir::{ChunkError, ContainerView, StorageModule};
use crate::model::{Attr, Module, Operation, Type, ValueId};
use crate::schema_gen::{self, OpInfo, PortInfo, Shape};
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifyError {
    pub op: String,
    pub message: String,
}

impl std::fmt::Display for VerifyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.op, self.message)
    }
}
impl std::error::Error for VerifyError {}

const MAX_POOLED_SCRATCH: usize = 4;

fn scratch_pool() -> &'static std::sync::Mutex<Vec<VerifyScratch>> {
    static POOL: std::sync::OnceLock<std::sync::Mutex<Vec<VerifyScratch>>> =
        std::sync::OnceLock::new();
    POOL.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

fn with_pooled_scratch<R>(verify: impl FnOnce(&mut VerifyScratch) -> R) -> R {
    let mut scratch = scratch_pool()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .pop()
        .unwrap_or_default();
    let result = verify(&mut scratch);
    let mut pool = scratch_pool()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if pool.len() < MAX_POOLED_SCRATCH {
        pool.push(scratch);
    }
    result
}

/// Verify a module at a trust boundary: parse output, decoded artifact, or
/// external input.  Hot internal paths use [`debug_assert_valid`] instead so
/// release builds do not pay repeated full validation.  Each call checks out
/// an isolated scratch, so concurrent or nested calls cannot share verifier
/// state; steady-state serial boundary calls reuse pooled buffers and allocate
/// nothing on the happy path.
pub fn verify_at_boundary(module: &Module) -> Result<(), Vec<VerifyError>> {
    #[cfg(all(feature = "datapar", not(target_family = "wasm")))]
    {
        verify_parallel_with_threads(module, None)
    }
    #[cfg(not(all(feature = "datapar", not(target_family = "wasm"))))]
    {
        with_pooled_scratch(|scratch| verify_with_scratch(module, scratch))
    }
}

/// Verify using caller-owned reusable scratch.  Scratch capacity is retained
/// across calls, so repeated verification allocates nothing on the happy path.
pub fn verify_with_scratch(
    module: &Module,
    scratch: &mut VerifyScratch,
) -> Result<(), Vec<VerifyError>> {
    let mut errors = Vec::new();
    scratch.begin();
    verify_block(&module.ops, scratch, &mut errors);
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Verify chunk-backed storage at a trust boundary without decoding the
/// owned `Module` (and its `BTreeMap<String, Attr>` tree).  Revision logs with
/// element patches fall back to the decoded model verifier so patched state is
/// checked identically.
pub fn verify_storage_at_boundary(module: &StorageModule) -> Result<(), Vec<VerifyError>> {
    with_pooled_scratch(|scratch| verify_storage_with_scratch(module, scratch))
}

/// Verify chunk-backed storage with caller-owned reusable scratch.
pub fn verify_storage_with_scratch(
    module: &StorageModule,
    scratch: &mut VerifyScratch,
) -> Result<(), Vec<VerifyError>> {
    chunks::verify_storage(module, scratch)
}

/// Verify a borrowed chunk container directly at a trust boundary.
pub fn verify_container_at_boundary(container: &ContainerView<'_>) -> Result<(), Vec<VerifyError>> {
    with_pooled_scratch(|scratch| verify_container_with_scratch(container, scratch))
}

/// Verify a borrowed chunk container with caller-owned reusable scratch.
pub fn verify_container_with_scratch(
    container: &ContainerView<'_>,
    scratch: &mut VerifyScratch,
) -> Result<(), Vec<VerifyError>> {
    chunks::verify_container(container, scratch)
}

/// Backwards-compatible name for [`verify_at_boundary`].
pub fn verify_module(module: &Module) -> Result<(), Vec<VerifyError>> {
    verify_at_boundary(module)
}

/// Error from a chunk-backed verified-module constructor.
///
/// Verification failures keep the same [`VerifyError`] list as the owned
/// boundary verifier; a failure while decoding an already valid chunk
/// revision stays distinguishable so callers keep their original error text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VerifiedModuleError {
    Invalid(Vec<VerifyError>),
    Decode(ChunkError),
}

impl VerifiedModuleError {
    /// Borrow the verifier errors when verification itself failed.
    pub fn verify_errors(&self) -> Option<&[VerifyError]> {
        match self {
            VerifiedModuleError::Invalid(errors) => Some(errors),
            VerifiedModuleError::Decode(_) => None,
        }
    }

    /// Normalize into verifier errors (decode failures are reported with the
    /// same `chunk: ...` prefix used by the chunk verifier).
    pub fn into_verify_errors(self) -> Vec<VerifyError> {
        match self {
            VerifiedModuleError::Invalid(errors) => errors,
            VerifiedModuleError::Decode(error) => vec![VerifyError {
                op: String::new(),
                message: format!("chunk: {error}"),
            }],
        }
    }
}

impl fmt::Display for VerifiedModuleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VerifiedModuleError::Invalid(errors) => {
                for (index, error) in errors.iter().enumerate() {
                    if index > 0 {
                        f.write_str("; ")?;
                    }
                    write!(f, "{error}")?;
                }
                Ok(())
            }
            VerifiedModuleError::Decode(error) => write!(f, "chunk: {error}"),
        }
    }
}

impl std::error::Error for VerifiedModuleError {}

/// A module that has passed boundary verification.
///
/// This is the verified-module path/facade for consumers that must not repeat
/// boundary checks at every stage handoff.  It can be constructed from an
/// owned [`Module`] (owned verifier), from a shared [`Module`] reference
/// without cloning, or directly from chunk-backed [`StorageModule`] /
/// [`ContainerView`] values using the generated chunk verifier so boundary
/// verification never walks an owned `BTreeMap<String, Attr>` tree.
///
/// Constructors are the only way to create the type (`verify`,
/// `verify_ref`, `from_storage`, `from_storage_with_scratch`,
/// `from_container`, `from_container_with_scratch`), so holding one is proof
/// that the module passed the trust-boundary verifier.
#[derive(Clone, Debug, PartialEq)]
pub struct VerifiedModule<'a> {
    module: std::borrow::Cow<'a, Module>,
}

impl<'a> VerifiedModule<'a> {
    /// Verify an owned module at a trust boundary using the owned verifier.
    pub fn verify(module: Module) -> Result<VerifiedModule<'static>, Vec<VerifyError>> {
        verify_at_boundary(&module)?;
        Ok(VerifiedModule {
            module: std::borrow::Cow::Owned(module),
        })
    }

    /// Verify a borrowed module at a trust boundary without cloning it.
    pub fn verify_ref(module: &'a Module) -> Result<VerifiedModule<'a>, Vec<VerifyError>> {
        verify_at_boundary(module)?;
        Ok(VerifiedModule {
            module: std::borrow::Cow::Borrowed(module),
        })
    }

    /// Verify chunk-backed storage at a trust boundary with the generated
    /// chunk verifier, then decode it into an owned module without re-running
    /// the owned attribute-tree verifier.
    pub fn from_storage(
        storage: &StorageModule,
    ) -> Result<VerifiedModule<'static>, VerifiedModuleError> {
        verify_storage_at_boundary(storage).map_err(VerifiedModuleError::Invalid)?;
        Self::decode_storage(storage)
    }

    /// Verify chunk-backed storage using caller-owned reusable scratch
    /// (zero allocations during verification after warm-up), then decode it
    /// without re-running the owned verifier.
    pub fn from_storage_with_scratch(
        storage: &StorageModule,
        scratch: &mut VerifyScratch,
    ) -> Result<VerifiedModule<'static>, VerifiedModuleError> {
        verify_storage_with_scratch(storage, scratch).map_err(VerifiedModuleError::Invalid)?;
        Self::decode_storage(storage)
    }

    /// Verify a borrowed chunk container at a trust boundary with the
    /// generated chunk verifier, then decode it into an owned module without
    /// re-running the owned attribute-tree verifier.
    pub fn from_container(
        container: &ContainerView<'_>,
    ) -> Result<VerifiedModule<'static>, VerifiedModuleError> {
        verify_container_at_boundary(container).map_err(VerifiedModuleError::Invalid)?;
        Self::decode_container(container)
    }

    /// Verify a borrowed chunk container using caller-owned reusable scratch
    /// (zero allocations during verification after warm-up), then decode it
    /// without re-running the owned verifier.
    pub fn from_container_with_scratch(
        container: &ContainerView<'_>,
        scratch: &mut VerifyScratch,
    ) -> Result<VerifiedModule<'static>, VerifiedModuleError> {
        verify_container_with_scratch(container, scratch).map_err(VerifiedModuleError::Invalid)?;
        Self::decode_container(container)
    }

    fn decode_storage(
        storage: &StorageModule,
    ) -> Result<VerifiedModule<'static>, VerifiedModuleError> {
        let module = storage.to_model().map_err(VerifiedModuleError::Decode)?;
        Ok(VerifiedModule {
            module: std::borrow::Cow::Owned(module),
        })
    }

    fn decode_container(
        container: &ContainerView<'_>,
    ) -> Result<VerifiedModule<'static>, VerifiedModuleError> {
        let module = container.to_model().map_err(VerifiedModuleError::Decode)?;
        Ok(VerifiedModule {
            module: std::borrow::Cow::Owned(module),
        })
    }

    /// The verified module.
    pub fn as_module(&self) -> &Module {
        self.module.as_ref()
    }

    /// Consume the proof wrapper and return the verified module.
    pub fn into_module(self) -> Module {
        self.module.into_owned()
    }
}

/// Debug-only invariant check for already-validated modules.  No-op in
/// release builds; panics with the verifier diagnostics in debug builds.
#[inline]
pub fn debug_assert_valid(module: &Module) {
    #[cfg(debug_assertions)]
    if let Err(errors) = verify_at_boundary(module) {
        panic!("drawing-ir: module failed verification: {errors:?}");
    }
    #[cfg(not(debug_assertions))]
    let _ = module;
}

const DENSE_ID_LIMIT: usize = 1 << 20;

const EMPTY_SCOPE_SLOT: ScopeSlot = ScopeSlot {
    offset: 0,
    len: 0,
    active: false,
};

#[derive(Clone, Copy, Default)]
struct ScopeSlot {
    offset: u32,
    len: u32,
    active: bool,
}

#[derive(Clone, Copy)]
struct IdentityRecord {
    hash: u64,
    op_start: u32,
    op_len: u32,
    id_start: u32,
    id_len: u32,
}

/// Reusable verifier scratch: dense SSA tables, borrowed-name arena, block
/// scope rollback stack and identity hash records.  Owned across calls so the
/// happy path performs no allocations after warm-up.
#[derive(Default)]
pub struct VerifyScratch {
    defined_epoch: u32,
    defined_dense: Vec<u32>,
    defined_sparse: BTreeMap<ValueId, ()>,
    scope_dense: Vec<ScopeSlot>,
    scope_sparse: BTreeMap<ValueId, (u32, u32)>,
    scope_arena: Vec<u8>,
    introduced: Vec<ValueId>,
    identity_arena: Vec<u8>,
    identities: Vec<IdentityRecord>,
    identity_table: Vec<u32>,
    last_op_start: u32,
    last_op_len: u32,
    last_op_hash: u64,
    has_last_op: bool,
    last_op_verifier: Option<(&'static str, schema_gen::OpVerifier)>,
    last_chunk_verifier: Option<(&'static str, schema_gen::ChunkOpVerifier)>,
}

impl VerifyScratch {
    fn begin(&mut self) {
        let next = self.defined_epoch.wrapping_add(1);
        if next == 0 {
            self.defined_dense.fill(0);
            self.defined_epoch = 1;
        } else {
            self.defined_epoch = next;
        }
        self.defined_sparse.clear();
        self.scope_dense.clear();
        self.scope_sparse.clear();
        self.scope_arena.clear();
        self.introduced.clear();
        self.identity_arena.clear();
        self.identities.clear();
        self.has_last_op = false;
    }

    #[inline(always)]
    fn mark_defined(&mut self, id: ValueId) -> bool {
        let index = id as usize;
        if index < DENSE_ID_LIMIT {
            if self.defined_dense.len() <= index {
                self.defined_dense.resize(index + 1, 0);
            }
            let epoch = self.defined_epoch;
            let slot = &mut self.defined_dense[index];
            if *slot == epoch {
                true
            } else {
                *slot = epoch;
                false
            }
        } else {
            self.defined_sparse.insert(id, ()).is_some()
        }
    }

    #[inline]
    fn scope_insert(&mut self, id: ValueId, ty: &Type) {
        self.scope_insert_named(id, ty.name());
    }

    #[inline(always)]
    fn scope_insert_named(&mut self, id: ValueId, name: &str) {
        let bytes = name.as_bytes();
        let offset = self.scope_arena.len() as u32;
        self.scope_arena.extend_from_slice(bytes);
        let len = bytes.len() as u32;
        let index = id as usize;
        if index < DENSE_ID_LIMIT {
            if self.scope_dense.len() <= index {
                self.scope_dense.resize(index + 1, EMPTY_SCOPE_SLOT);
            }
            self.scope_dense[index] = ScopeSlot {
                offset,
                len,
                active: true,
            };
        } else {
            self.scope_sparse.insert(id, (offset, len));
        }
        self.introduced.push(id);
    }

    #[inline(always)]
    fn scope_remove(&mut self, id: ValueId) {
        let index = id as usize;
        if index < DENSE_ID_LIMIT {
            if let Some(slot) = self.scope_dense.get_mut(index) {
                slot.active = false;
            }
        } else {
            self.scope_sparse.remove(&id);
        }
    }

    #[inline]
    fn scope_view(&self) -> Scope<'_> {
        Scope {
            dense: &self.scope_dense,
            sparse: Some(&self.scope_sparse),
            arena: &self.scope_arena,
            frozen: None,
        }
    }

    #[inline]
    fn push_identity(&mut self, op_name: &str, id: &str) {
        let op_bytes = op_name.as_bytes();
        let (op_start, op_len, op_hash) = if self.has_last_op
            && &self.identity_arena
                [self.last_op_start as usize..(self.last_op_start + self.last_op_len) as usize]
                == op_bytes
        {
            (self.last_op_start, self.last_op_len, self.last_op_hash)
        } else {
            let start = self.identity_arena.len() as u32;
            self.identity_arena.extend_from_slice(op_bytes);
            let len = self.identity_arena.len() - start as usize;
            let hash = hash_bytes(0xcbf2_9ce4_8422_2325u64, op_bytes);
            self.last_op_start = start;
            self.last_op_len = len as u32;
            self.last_op_hash = hash;
            self.has_last_op = true;
            (start, len as u32, hash)
        };
        let id_start = self.identity_arena.len();
        self.identity_arena.extend_from_slice(id.as_bytes());
        let id_len = self.identity_arena.len() - id_start;
        let hash = hash_bytes(op_hash ^ 0xff, id.as_bytes());
        self.identities.push(IdentityRecord {
            hash,
            op_start,
            op_len,
            id_start: id_start as u32,
            id_len: id_len as u32,
        });
    }

    fn check_identities(&mut self, mark: usize, arena_mark: usize, errors: &mut Vec<VerifyError>) {
        let count = self.identities.len() - mark;
        if count < 2 {
            self.identities.truncate(mark);
            self.identity_arena.truncate(arena_mark);
            self.has_last_op = false;
            return;
        }
        let needed = (count * 2).next_power_of_two().max(4);
        if self.identity_table.len() < needed {
            self.identity_table.resize(needed, 0);
        }
        let identities = &self.identities;
        let table = &mut self.identity_table[..needed];
        table.fill(0);
        let mut hash_collision = false;
        for offset in 0..count {
            let hash = identities[mark + offset].hash;
            let mut slot = (hash as usize) & (needed - 1);
            loop {
                let entry = table[slot];
                if entry == 0 {
                    table[slot] = (offset as u32) + 1;
                    break;
                }
                if identities[mark + (entry as usize - 1)].hash == hash {
                    hash_collision = true;
                    break;
                }
                slot = (slot + 1) & (needed - 1);
            }
            if hash_collision {
                break;
            }
        }
        if !hash_collision {
            self.identities.truncate(mark);
            self.identity_arena.truncate(arena_mark);
            self.has_last_op = false;
            return;
        }
        let arena = &self.identity_arena;
        let slice = &mut self.identities[mark..];
        slice.sort_unstable_by_key(|record| record.hash);
        let mut start = 0usize;
        while start < slice.len() {
            let mut end = start + 1;
            while end < slice.len() && slice[end].hash == slice[start].hash {
                end += 1;
            }
            if end - start > 1 {
                let group = &mut slice[start..end];
                group.sort_unstable_by(|left, right| compare_identity(arena, left, right));
                for pair in group.windows(2) {
                    if same_identity(arena, &pair[0], &pair[1]) {
                        let op_name =
                            std::str::from_utf8(identity_op(arena, &pair[0])).unwrap_or("");
                        let id = std::str::from_utf8(identity_id(arena, &pair[0])).unwrap_or("");
                        errors.push(VerifyError {
                            op: op_name.to_string(),
                            message: format!("duplicate identity id '{id}' in the same scope"),
                        });
                    }
                }
            }
            start = end;
        }
        self.identities.truncate(mark);
        self.identity_arena.truncate(arena_mark);
        self.has_last_op = false;
    }
}

#[inline]
fn hash_bytes(mut hash: u64, bytes: &[u8]) -> u64 {
    const PRIME: u64 = 0x9e37_79b9_7f4a_7c15;
    let (chunks, remainder) = bytes.as_chunks::<8>();
    for chunk in chunks {
        let word = u64::from_le_bytes(*chunk);
        hash ^= word.wrapping_mul(PRIME);
        hash = hash.rotate_left(27).wrapping_mul(0x0000_0100_0000_01b3);
    }
    if !remainder.is_empty() {
        let mut tail = [0u8; 8];
        tail[..remainder.len()].copy_from_slice(remainder);
        hash ^= u64::from_le_bytes(tail).wrapping_mul(PRIME);
        hash = hash.rotate_left(27).wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash ^ (bytes.len() as u64).wrapping_mul(PRIME)
}

#[inline]
fn identity_op<'a>(arena: &'a [u8], record: &IdentityRecord) -> &'a [u8] {
    let start = record.op_start as usize;
    &arena[start..start + record.op_len as usize]
}

#[inline]
fn identity_id<'a>(arena: &'a [u8], record: &IdentityRecord) -> &'a [u8] {
    let start = record.id_start as usize;
    &arena[start..start + record.id_len as usize]
}

fn compare_identity(arena: &[u8], left: &IdentityRecord, right: &IdentityRecord) -> Ordering {
    identity_op(arena, left)
        .cmp(identity_op(arena, right))
        .then_with(|| identity_id(arena, left).cmp(identity_id(arena, right)))
}

fn same_identity(arena: &[u8], left: &IdentityRecord, right: &IdentityRecord) -> bool {
    identity_op(arena, left) == identity_op(arena, right)
        && identity_id(arena, left) == identity_id(arena, right)
}

/// Values visible in a block: their type.  Borrowed from the scratch arena so
/// verification clones no types and keeps no per-call heap tables.
pub struct Scope<'a> {
    dense: &'a [ScopeSlot],
    sparse: Option<&'a BTreeMap<ValueId, (u32, u32)>>,
    arena: &'a [u8],
    frozen: Option<&'a [FrozenEntry]>,
}

impl Scope<'_> {
    #[inline]
    fn type_name_bytes(&self, id: &ValueId) -> Option<&[u8]> {
        if let Some(entries) = self.frozen {
            let index = entries.binary_search_by_key(id, |entry| entry.id).ok()?;
            let entry = &entries[index];
            if !entry.present {
                return None;
            }
            let start = entry.offset as usize;
            return self.arena.get(start..start + entry.len as usize);
        }
        let index = *id as usize;
        if index < DENSE_ID_LIMIT {
            let slot = self.dense.get(index)?;
            if !slot.active {
                return None;
            }
            let start = slot.offset as usize;
            self.arena.get(start..start + slot.len as usize)
        } else {
            let (offset, len) = *self.sparse?.get(id)?;
            let start = offset as usize;
            self.arena.get(start..start + len as usize)
        }
    }
}

#[derive(Clone, Copy)]
struct FrozenEntry {
    id: ValueId,
    offset: u32,
    len: u32,
    present: bool,
}

fn verify_block(ops: &[Operation], scratch: &mut VerifyScratch, errors: &mut Vec<VerifyError>) {
    let introduced_mark = scratch.introduced.len();
    let identity_mark = scratch.identities.len();
    let identity_arena_mark = scratch.identity_arena.len();
    for op in ops {
        let error_mark = errors.len();
        let verifier = match scratch.last_op_verifier {
            Some((name, verifier)) if name == op.name.as_str() => Some(verifier),
            _ => match schema_gen::op_schema(&op.name) {
                Some((info, verifier)) => {
                    scratch.last_op_verifier = Some((info.name, verifier));
                    Some(verifier)
                }
                None => None,
            },
        };
        let own_id = {
            let scope = scratch.scope_view();
            if let Some(verifier) = verifier {
                verifier(op, &scope, errors)
            } else {
                errors.push(VerifyError {
                    op: op.name.clone(),
                    message: "unknown op (not in TableGen schema)".to_string(),
                });
                match op.attrs.get("id") {
                    Some(Attr::Str(value)) => Some(value.as_str()),
                    _ => None,
                }
            }
        };
        if let Some(id) = own_id {
            scratch.push_identity(&op.name, id);
        }
        for error in &mut errors[error_mark..] {
            if error.op.is_empty() {
                error.op = op.name.clone();
            }
        }
        for (id, ty) in &op.results {
            if scratch.mark_defined(*id) {
                errors.push(VerifyError {
                    op: op.name.clone(),
                    message: format!("duplicate SSA value %{id}"),
                });
            }
            scratch.scope_insert(*id, ty);
        }
        for region in &op.regions {
            verify_block(&region.ops, scratch, errors);
        }
    }
    while scratch.introduced.len() > introduced_mark {
        if let Some(id) = scratch.introduced.pop() {
            scratch.scope_remove(id);
        }
    }
    scratch.check_identities(identity_mark, identity_arena_mark, errors);
}

#[cfg(all(feature = "datapar", not(target_family = "wasm")))]
struct VerifyPlan<'a> {
    ops: Vec<&'a Operation>,
    entries: Vec<FrozenEntry>,
    arena: Vec<u8>,
    duplicate_results: Vec<bool>,
    tasks: Vec<VerifyTask>,
}

#[cfg(all(feature = "datapar", not(target_family = "wasm")))]
enum VerifyTask {
    Op(OpTask),
    Identity(Vec<VerifyError>),
}

#[cfg(all(feature = "datapar", not(target_family = "wasm")))]
struct OpTask {
    op_index: usize,
    entry_start: u32,
    entry_len: u32,
    dup_start: u32,
}

#[cfg(all(feature = "datapar", not(target_family = "wasm")))]
fn verify_parallel_with_threads(
    module: &Module,
    threads: Option<usize>,
) -> Result<(), Vec<VerifyError>> {
    let mut scratch = VerifyScratch::default();
    scratch.begin();
    let mut plan = VerifyPlan {
        ops: Vec::new(),
        entries: Vec::new(),
        arena: Vec::new(),
        duplicate_results: Vec::new(),
        tasks: Vec::new(),
    };
    plan_block(&module.ops, &mut scratch, &mut plan);
    let results = match threads {
        Some(threads) => {
            crate::datapar::par_map_exact_with_threads(&plan.tasks, threads, |_, task| {
                evaluate_task(&plan, task)
            })
        }
        None => crate::datapar::par_map_exact(&plan.tasks, |_, task| evaluate_task(&plan, task)),
    };
    let mut errors = Vec::new();
    for mut local in results {
        errors.append(&mut local);
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

#[cfg(all(feature = "datapar", not(target_family = "wasm")))]
fn plan_block<'a>(ops: &'a [Operation], scratch: &mut VerifyScratch, plan: &mut VerifyPlan<'a>) {
    let introduced_mark = scratch.introduced.len();
    let identity_mark = scratch.identities.len();
    let identity_arena_mark = scratch.identity_arena.len();
    for op in ops {
        let scope = scratch.scope_view();
        let mut entries = Vec::with_capacity(op.operands.len());
        for &id in &op.operands {
            if let Some(bytes) = scope.type_name_bytes(&id) {
                let offset = plan.arena.len() as u32;
                plan.arena.extend_from_slice(bytes);
                let len = bytes.len() as u32;
                entries.push(FrozenEntry {
                    id,
                    offset,
                    len,
                    present: true,
                });
            } else {
                entries.push(FrozenEntry {
                    id,
                    offset: 0,
                    len: 0,
                    present: false,
                });
            }
        }
        entries.sort_unstable_by_key(|entry| entry.id);
        entries.dedup_by_key(|entry| entry.id);
        let entry_start = plan.entries.len() as u32;
        plan.entries.extend_from_slice(&entries);
        let entry_len = plan.entries.len() as u32 - entry_start;
        let op_index = plan.ops.len();
        plan.ops.push(op);
        let dup_start = plan.duplicate_results.len() as u32;
        for (id, ty) in &op.results {
            let duplicate = scratch.mark_defined(*id);
            plan.duplicate_results.push(duplicate);
            scratch.scope_insert(*id, ty);
        }
        if let Some(Attr::Str(id)) = op.attrs.get("id") {
            scratch.push_identity(&op.name, id);
        }
        plan.tasks.push(VerifyTask::Op(OpTask {
            op_index,
            entry_start,
            entry_len,
            dup_start,
        }));
        for region in &op.regions {
            plan_block(&region.ops, scratch, plan);
        }
    }
    while scratch.introduced.len() > introduced_mark {
        if let Some(id) = scratch.introduced.pop() {
            scratch.scope_remove(id);
        }
    }
    let mut block_errors = Vec::new();
    scratch.check_identities(identity_mark, identity_arena_mark, &mut block_errors);
    if !block_errors.is_empty() {
        plan.tasks.push(VerifyTask::Identity(block_errors));
    }
}

#[cfg(all(feature = "datapar", not(target_family = "wasm")))]
fn evaluate_task(plan: &VerifyPlan<'_>, task: &VerifyTask) -> Vec<VerifyError> {
    match task {
        VerifyTask::Identity(errors) => errors.clone(),
        VerifyTask::Op(task) => {
            let op = plan.ops[task.op_index];
            let start = task.entry_start as usize;
            let entries = &plan.entries[start..start + task.entry_len as usize];
            let scope = Scope {
                dense: &[],
                sparse: None,
                arena: &plan.arena,
                frozen: Some(entries),
            };
            let mut errors = Vec::new();
            if let Some((_, verifier)) = schema_gen::op_schema(&op.name) {
                let _ = verifier(op, &scope, &mut errors);
            } else {
                errors.push(VerifyError {
                    op: op.name.clone(),
                    message: "unknown op (not in TableGen schema)".to_string(),
                });
            }
            for error in &mut errors {
                if error.op.is_empty() {
                    error.op = op.name.clone();
                }
            }
            for (index, (id, _)) in op.results.iter().enumerate() {
                if plan.duplicate_results[task.dup_start as usize + index] {
                    errors.push(VerifyError {
                        op: op.name.clone(),
                        message: format!("duplicate SSA value %{id}"),
                    });
                }
            }
            errors
        }
    }
}

pub(crate) fn verify_op_structure(
    op: &Operation,
    scope: &Scope<'_>,
    info: &'static OpInfo,
    errors: &mut Vec<VerifyError>,
) {
    if op.operands.len() != op.operand_types.len() {
        errors.push(err("operand/types length mismatch"));
    }
    for (i, &id) in op.operands.iter().enumerate() {
        match scope.type_name_bytes(&id) {
            None => errors.push(err(&format!(
                "operand %{id} is not defined (definitions must precede uses and live in this or an enclosing region)"
            ))),
            Some(actual) => {
                if let Some(ty) = op.operand_types.get(i)
                    && ty.name().as_bytes() != actual
                {
                    errors.push(err(&format!(
                        "operand %{id} type {} does not match definition {}",
                        ty.name(),
                        std::str::from_utf8(actual).unwrap_or("<invalid>")
                    )));
                }
            }
        }
    }
    check_ports(
        info.operands,
        op.operand_types.iter(),
        op.operand_types.len(),
        "operand",
        errors,
    );
    check_ports(
        info.results,
        op.results.iter().map(|(_, ty)| ty),
        op.results.len(),
        "result",
        errors,
    );
    let min_regions = info
        .regions
        .iter()
        .filter(|r| !r.kind.contains("Optional"))
        .count();
    if op.regions.len() < min_regions {
        errors.push(err(&format!(
            "expected at least {min_regions} region(s), got {}",
            op.regions.len()
        )));
    }
    if !info.regions.iter().any(|r| r.kind.contains("Variadic"))
        && op.regions.len() > info.regions.len()
    {
        errors.push(err(&format!(
            "expected at most {} region(s), got {}",
            info.regions.len(),
            op.regions.len()
        )));
    }
    if op.successors.len() > info.successors.len() {
        errors.push(err("too many successors"));
    }
}

#[inline]
pub(crate) fn attr_kind_error<T: std::fmt::Debug + ?Sized>(
    key: &str,
    kind: &str,
    value: &T,
    errors: &mut Vec<VerifyError>,
) {
    errors.push(err(&format!(
        "attribute '{key}' expects {kind}, got {value:?}"
    )));
}

#[inline]
pub(crate) fn non_finite_attr_error(key: &str, errors: &mut Vec<VerifyError>) {
    errors.push(err(&format!("attribute '{key}' has non-finite float")));
}

#[inline]
pub(crate) fn key_kind_error<T: std::fmt::Debug + ?Sized>(
    attr: &str,
    key: &str,
    kind: &str,
    value: &T,
    errors: &mut Vec<VerifyError>,
) {
    errors.push(err(&format!(
        "attribute '{attr}' key '{key}' expects {kind}, got {value:?}"
    )));
}

#[inline]
pub(crate) fn non_finite_key_error(key: &str, errors: &mut Vec<VerifyError>) {
    errors.push(err(&format!("attribute '{key}' has non-finite float")));
}

#[inline]
pub(crate) fn enum_attr_bad_value(
    attr: &str,
    type_name: &str,
    declared: &str,
    value: &str,
    errors: &mut Vec<VerifyError>,
) {
    errors.push(err(&format!(
        "attribute '{attr}' value '{value}' is not a declared {type_name} (declared: {declared})"
    )));
}

#[inline]
pub(crate) fn enum_attr_bad_type<T: std::fmt::Debug + ?Sized>(
    attr: &str,
    type_name: &str,
    value: &T,
    errors: &mut Vec<VerifyError>,
) {
    errors.push(err(&format!(
        "attribute '{attr}' expects {type_name} (string enum), got {value:?}"
    )));
}

#[inline]
pub(crate) fn key_enum_bad_value(
    attr: &str,
    key: &str,
    type_name: &str,
    declared: &str,
    value: &str,
    errors: &mut Vec<VerifyError>,
) {
    errors.push(err(&format!(
        "attribute '{attr}' key '{key}' value '{value}' is not a declared {type_name} (declared: {declared})"
    )));
}

#[inline]
pub(crate) fn key_enum_bad_type<T: std::fmt::Debug + ?Sized>(
    attr: &str,
    key: &str,
    type_name: &str,
    value: &T,
    errors: &mut Vec<VerifyError>,
) {
    errors.push(err(&format!(
        "attribute '{attr}' key '{key}' expects {type_name} (string enum), got {value:?}"
    )));
}

#[inline]
pub(crate) fn struct_type_error<T: std::fmt::Debug + ?Sized>(
    attr: &str,
    type_name: &str,
    declared: &str,
    value: &T,
    errors: &mut Vec<VerifyError>,
) {
    errors.push(err(&format!(
        "attribute '{attr}' expects a dictionary with keys of {type_name} ({declared}), got {value:?}"
    )));
}

#[inline]
pub(crate) fn undeclared_key_error(
    attr: &str,
    key: &str,
    type_name: &str,
    declared: &str,
    errors: &mut Vec<VerifyError>,
) {
    errors.push(err(&format!(
        "attribute '{attr}' has undeclared key '{key}' (declared keys of {type_name}: {declared})"
    )));
}

#[inline]
pub(crate) fn missing_required_key(
    attr: &str,
    key: &str,
    type_name: &str,
    errors: &mut Vec<VerifyError>,
) {
    errors.push(err(&format!(
        "attribute '{attr}' is missing required key '{key}' of {type_name}"
    )));
}

#[inline]
pub(crate) fn missing_required_attribute(name: &str, errors: &mut Vec<VerifyError>) {
    errors.push(err(&format!("missing required attribute '{name}'")));
}

#[inline]
pub(crate) fn unknown_attribute(key: &str, errors: &mut Vec<VerifyError>) {
    errors.push(err(&format!("unknown attribute '{key}'")));
}

#[inline]
pub(crate) fn self_reference_error(op: &str, attr: &str, own: &str, errors: &mut Vec<VerifyError>) {
    errors.push(VerifyError {
        op: op.to_string(),
        message: format!("attribute '{attr}' references the op's own id '{own}'"),
    });
}

#[allow(dead_code)]
pub(crate) fn check_opaque_list(
    key: &str,
    value: &Attr,
    kind: &str,
    errors: &mut Vec<VerifyError>,
) {
    if !matches!(value, Attr::Array(_)) {
        attr_kind_error(key, kind, value, errors);
    }
    check_finite(key, value, errors);
}

pub(crate) fn check_opaque_other(
    key: &str,
    value: &Attr,
    kind: &str,
    errors: &mut Vec<VerifyError>,
) {
    if !matches!(
        value,
        Attr::Dict(_) | Attr::Str(_) | Attr::Array(_) | Attr::Bytes(_)
    ) {
        attr_kind_error(key, kind, value, errors);
    }
    check_finite(key, value, errors);
}

pub(crate) fn check_key_list(attr: &str, key: &str, value: &Attr, errors: &mut Vec<VerifyError>) {
    if !matches!(value, Attr::Array(_)) {
        key_kind_error(attr, key, "list", value, errors);
    } else if contains_non_finite(value) {
        report_non_finite(&format!("{attr}.{key}"), value, errors);
    }
}

pub(crate) fn check_key_dict(attr: &str, key: &str, value: &Attr, errors: &mut Vec<VerifyError>) {
    if !matches!(value, Attr::Dict(_)) {
        key_kind_error(attr, key, "dict", value, errors);
    } else if contains_non_finite(value) {
        report_non_finite(&format!("{attr}.{key}"), value, errors);
    }
}

pub(crate) fn check_key_any(attr: &str, key: &str, value: &Attr, errors: &mut Vec<VerifyError>) {
    if contains_non_finite(value) {
        report_non_finite(&format!("{attr}.{key}"), value, errors);
    }
}

pub(crate) fn check_key_list_struct(
    attr: &str,
    key: &str,
    value: &Attr,
    inner: &str,
    declared: &str,
    check: fn(&str, &Attr, &mut Vec<VerifyError>),
    errors: &mut Vec<VerifyError>,
) {
    match value {
        Attr::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                if matches!(item, Attr::Dict(_)) {
                    check(key, item, errors);
                } else {
                    errors.push(err(&format!(
                        "attribute '{attr}' key '{key}' element {index} expects a dictionary with keys of {inner} ({declared}), got {item:?}"
                    )));
                }
            }
        }
        other => errors.push(err(&format!(
            "attribute '{attr}' key '{key}' expects list<{inner}>, got {other:?}"
        ))),
    }
}

#[allow(dead_code)]
pub(crate) fn check_key_list_enum(
    attr: &str,
    key: &str,
    value: &Attr,
    inner: &str,
    declared: &str,
    accepts: fn(&str) -> bool,
    errors: &mut Vec<VerifyError>,
) {
    match value {
        Attr::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                match item {
                    Attr::Str(value) if accepts(value) => {}
                    Attr::Str(value) => errors.push(err(&format!(
                        "attribute '{attr}' key '{key}' element {index} value '{value}' is not a declared {inner} (declared: {declared})"
                    ))),
                    other => errors.push(err(&format!(
                        "attribute '{attr}' key '{key}' element {index} expects {inner} (string enum), got {other:?}"
                    ))),
                }
            }
        }
        other => errors.push(err(&format!(
            "attribute '{attr}' key '{key}' expects list<{inner}>, got {other:?}"
        ))),
    }
}

#[allow(dead_code)]
pub(crate) fn check_key_list_opaque(
    attr: &str,
    key: &str,
    value: &Attr,
    inner: &str,
    errors: &mut Vec<VerifyError>,
) {
    match value {
        Attr::Array(items) => {
            for item in items {
                check_finite(key, item, errors);
            }
        }
        other => errors.push(err(&format!(
            "attribute '{attr}' key '{key}' expects list<{inner}>, got {other:?}"
        ))),
    }
}

#[allow(dead_code)]
pub(crate) fn check_key_list_primitive(
    attr: &str,
    key: &str,
    value: &Attr,
    inner: &str,
    errors: &mut Vec<VerifyError>,
) {
    let Attr::Array(items) = value else {
        errors.push(err(&format!(
            "attribute '{attr}' key '{key}' expects list<{inner}>, got {value:?}"
        )));
        return;
    };
    for (index, item) in items.iter().enumerate() {
        if !check_primitive_kind(inner, item) {
            errors.push(err(&format!(
                "attribute '{attr}' key '{key}' element {index} expects {inner}, got {item:?}"
            )));
        }
        match inner {
            "str" | "bytes" | "bool" | "i64" | "unit" | "type" => {}
            "f64" => {
                if let Attr::Float(number) = item
                    && !number.is_finite()
                {
                    non_finite_key_error(key, errors);
                }
            }
            _ => check_finite(key, item, errors),
        }
    }
}

#[allow(dead_code)]
fn check_primitive_kind(kind: &str, value: &Attr) -> bool {
    match kind {
        "str" => matches!(value, Attr::Str(_)),
        "bytes" => matches!(value, Attr::Bytes(_)),
        "bool" => matches!(value, Attr::Bool(_)),
        "i64" => matches!(value, Attr::Int(_)),
        "f64" => matches!(value, Attr::Float(_)),
        "unit" => matches!(value, Attr::Unit),
        "type" => matches!(value, Attr::Type(_)),
        "list" | "dict" | "any" => true,
        k if k.starts_with("list<") => matches!(value, Attr::Array(_)),
        _ => matches!(
            value,
            Attr::Dict(_) | Attr::Str(_) | Attr::Array(_) | Attr::Bytes(_)
        ),
    }
}

#[allow(dead_code)]
pub(crate) fn check_unknown_id_reference(
    op: &Operation,
    key: &str,
    value: &Attr,
    errors: &mut Vec<VerifyError>,
) {
    if key.ends_with("_id")
        && key != "id"
        && let Attr::Str(s) = value
        && let Some(Attr::Str(own)) = op.attrs.get("id")
        && s == own
    {
        self_reference_error(&op.name, key, own, errors);
    }
}

#[allow(dead_code)]
pub(crate) fn check_open_extra(attr: &str, key: &str, value: &Attr, errors: &mut Vec<VerifyError>) {
    if contains_non_finite(value) {
        report_non_finite(&format!("{attr}.{attr}.{key}"), value, errors);
    }
}

pub(crate) fn check_metadata_blobs(meta: &BTreeMap<String, Attr>, errors: &mut Vec<VerifyError>) {
    for key in meta.keys() {
        if is_engine_private_blob(key) {
            errors.push(err(&format!(
                "layout op metadata must not carry engine-private blob '{key}'"
            )));
        }
    }
}

fn is_engine_private_blob(key: &str) -> bool {
    matches!(key, "graphviz_layout_state" | "graphviz_attrs_state")
        || key.contains("blob")
        || (key.ends_with("_state") && (key.starts_with("graphviz_") || key.starts_with("engine_")))
}

fn err(message: &str) -> VerifyError {
    VerifyError {
        op: String::new(),
        message: message.to_string(),
    }
}

fn check_ports<'a>(
    specs: &[PortInfo],
    actual_types: impl Iterator<Item = &'a Type>,
    actual_count: usize,
    what: &str,
    errors: &mut Vec<VerifyError>,
) {
    let unbounded = specs.iter().any(|p| p.variadic);
    let min = specs.iter().filter(|p| !p.optional && !p.variadic).count();
    let max = if unbounded { usize::MAX } else { specs.len() };
    if actual_count < min || actual_count > max {
        errors.push(err(&format!(
            "{what} count {actual_count} outside schema range {min}..={}",
            if max == usize::MAX {
                "inf".to_string()
            } else {
                max.to_string()
            }
        )));
        return;
    }
    for (i, ty) in actual_types.enumerate() {
        if unbounded {
            let allowed_any = specs.iter().any(|p| {
                p.types.contains(&"any") || p.types.contains(&"*") || p.types.contains(&ty.name())
            });
            if allowed_any {
                continue;
            }
            let mut union: Vec<&'static str> = Vec::new();
            for p in specs {
                for t in p.types {
                    if !union.contains(t) {
                        union.push(t);
                    }
                }
            }
            if union.is_empty() {
                continue;
            }
            errors.push(err(&format!(
                "{what} type !{} not allowed at #{i} (variadic allows: {})",
                ty.name(),
                union.join(", ")
            )));
            continue;
        }
        let Some(port) = specs.get(i) else {
            continue;
        };
        let allowed = port.types;
        if allowed.is_empty() || allowed.contains(&"any") || allowed.contains(&"*") {
            continue;
        }
        if !allowed.contains(&ty.name()) {
            errors.push(err(&format!(
                "{what} type !{} not allowed at #{i} (port '{}' allows: {})",
                ty.name(),
                port.name,
                allowed.join(", ")
            )));
        }
    }
}

pub(crate) fn check_algorithm_options(
    op: &Operation,
    info: &OpInfo,
    errors: &mut Vec<VerifyError>,
) {
    if !info.has_algorithm_options {
        return;
    }
    let (Some(Attr::Str(engine)), Some(Attr::Dict(map))) =
        (op.attrs.get("engine"), op.attrs.get("options"))
    else {
        return;
    };
    let Some(alg) = schema_gen::algorithm(engine) else {
        return;
    };
    for (k, v) in map {
        match alg.options.iter().find(|o| o.name == k.as_str()) {
            Some(o) => {
                if let Some(t) = schema_gen::attr_type(o.kind)
                    && t.shape == Shape::Enum
                {
                    match v {
                        Attr::Str(s) if t.open || t.values.contains(&s.as_str()) => {}
                        Attr::Str(s) => errors.push(err(&format!(
                            "algorithm '{}' option '{k}' value '{s}' is not a declared {} (declared: {})",
                            alg.name,
                            t.name,
                            t.values.join(", ")
                        ))),
                        _ => errors.push(err(&format!(
                            "algorithm '{}' option '{k}' expects {} (string enum; declared: {}), got {v:?}",
                            alg.name,
                            t.name,
                            t.values.join(", ")
                        ))),
                    }
                } else if !option_kind_ok(o.kind, v) {
                    errors.push(err(&format!(
                        "algorithm '{}' option '{k}' expects {}, got {v:?}",
                        alg.name, o.kind
                    )));
                }
            }
            None if alg.open => {}
            None => {
                let declared = alg
                    .options
                    .iter()
                    .map(|o| o.name)
                    .collect::<Vec<_>>()
                    .join(", ");
                errors.push(err(&format!(
                    "algorithm '{}' has no option '{k}' (declared: {declared})",
                    alg.name
                )));
            }
        }
    }
}

fn option_kind_ok(kind: &str, value: &Attr) -> bool {
    match kind {
        "str" => matches!(value, Attr::Str(_)),
        "i64" => matches!(value, Attr::Int(_)),
        "f64" => matches!(value, Attr::Float(_)),
        "bool" => matches!(value, Attr::Bool(_)),
        "bytes" => matches!(value, Attr::Bytes(_)),
        "list" => matches!(value, Attr::Array(_)),
        "dict" => matches!(value, Attr::Dict(_)),
        _ => true,
    }
}

fn check_finite(key: &str, value: &Attr, errors: &mut Vec<VerifyError>) {
    if !contains_non_finite(value) {
        return;
    }
    report_non_finite(key, value, errors);
}

pub(crate) fn contains_non_finite(value: &Attr) -> bool {
    match value {
        Attr::Float(v) => !v.is_finite(),
        Attr::Array(items) => array_contains_non_finite(items),
        Attr::Dict(map) => dict_contains_non_finite(map),
        _ => false,
    }
}

fn array_contains_non_finite(items: &[Attr]) -> bool {
    for item in items {
        if let Attr::Float(v) = item {
            if !v.is_finite() {
                return true;
            }
        } else if matches!(item, Attr::Array(_) | Attr::Dict(_)) && contains_non_finite(item) {
            return true;
        }
    }
    false
}

fn dict_contains_non_finite(map: &BTreeMap<String, Attr>) -> bool {
    for value in map.values() {
        if value_contains_non_finite(value) {
            return true;
        }
    }
    false
}

#[inline]
fn value_contains_non_finite(value: &Attr) -> bool {
    match value {
        Attr::Float(v) => !v.is_finite(),
        Attr::Array(items) => {
            for item in items {
                if value_contains_non_finite(item) {
                    return true;
                }
            }
            false
        }
        Attr::Dict(map) => {
            for value in map.values() {
                if value_contains_non_finite(value) {
                    return true;
                }
            }
            false
        }
        _ => false,
    }
}

pub(crate) fn report_non_finite(key: &str, value: &Attr, errors: &mut Vec<VerifyError>) {
    match value {
        Attr::Float(v) if !v.is_finite() => {
            errors.push(err(&format!("attribute '{key}' has non-finite float")));
        }
        Attr::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                report_non_finite(&format!("{key}[{i}]"), item, errors);
            }
        }
        Attr::Dict(map) => {
            for (k, v) in map {
                report_non_finite(&format!("{key}.{k}"), v, errors);
            }
        }
        _ => {}
    }
}

#[path = "verify_chunks.rs"]
pub(crate) mod chunks;

#[cfg(all(test, feature = "datapar", not(target_family = "wasm")))]
mod parallel_tests {
    use super::*;

    fn text_op(id: &str, result: ValueId) -> Operation {
        Operation::new("draw.text")
            .with_attr("id", Attr::str(id))
            .with_attr(
                "text_layout",
                Attr::dict([(
                    "lines",
                    Attr::Array(vec![Attr::dict([(
                        "runs",
                        Attr::Array(vec![Attr::dict([("text", Attr::str("x"))])]),
                    )])]),
                )]),
            )
            .with_result(result, Type::new("draw.text"))
    }

    fn sample_module() -> Module {
        let region_op = Operation::new("draw.text")
            .with_attr("id", Attr::str("inner"))
            .with_attr("text_layout", Attr::dict([("lines", Attr::Array(vec![]))]))
            .with_operand(0, Type::new("draw.text"))
            .with_result(7, Type::new("draw.text"))
            .with_region(vec![text_op("inner", 8), text_op("region-dup", 7)]);
        Module::new(vec![
            text_op("a", 0),
            text_op("a", 1),
            Operation::new("x.unknown")
                .with_attr("id", Attr::str("u"))
                .with_result(2, Type::new("draw.text")),
            Operation::new("draw.text")
                .with_attr("id", Attr::str("undef"))
                .with_attr("text_layout", Attr::dict([("lines", Attr::Array(vec![]))]))
                .with_operand(99, Type::new("draw.text"))
                .with_result(0, Type::new("draw.text")),
            region_op,
            text_op("a", 1),
        ])
    }

    #[test]
    fn parallel_verification_matches_serial_errors_at_1_2_4_threads() {
        let module = sample_module();
        let mut scratch = VerifyScratch::default();
        let expected = verify_with_scratch(&module, &mut scratch);
        assert!(expected.is_err());
        for threads in [1usize, 2, 4] {
            let got = verify_parallel_with_threads(&module, Some(threads));
            assert_eq!(
                got, expected,
                "thread count {threads} changed verifier output"
            );
        }
        for _ in 0..3 {
            assert_eq!(
                verify_parallel_with_threads(&module, Some(4)),
                expected,
                "repeated parallel verification drifted"
            );
        }
    }

    #[test]
    fn valid_module_parallel_verification_matches_serial() {
        let module = Module::new(vec![text_op("first", 0), text_op("second", 1)]);
        let mut scratch = VerifyScratch::default();
        verify_with_scratch(&module, &mut scratch).expect("valid serial");
        for threads in [1usize, 2, 4] {
            verify_parallel_with_threads(&module, Some(threads)).expect("valid parallel");
        }
    }
}
