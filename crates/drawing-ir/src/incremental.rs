//! Incremental construction and editing for Drawing IR modules.
//!
//! Drawing IR is designed for incremental producers (live editors,
//! incremental layout/continuity, dialect frontends that emit entities as
//! they are parsed) as well as whole-module rebuilds:
//!
//! - operations keep stable identity through their `id` (or `name`) string
//!   attribute; unchanged operations keep their SSA result ids and order;
//! - new operations allocate fresh SSA values above the current maximum and
//!   are appended deterministically;
//! - upserts replace an existing operation in place (preserving its result
//!   SSA ids when the replacement declares none), so consumers that cache
//!   values by id (layout, draw, layers) do not see gratuitous renumbering;
//! - edits can target root ops or a named region such as the document body
//!   (`diagram.document` + region 0), plus attribute-level edits and removals.
//!
//! Addressing is backed by an internal identity index built once when the
//! editor is created from a module and maintained on every structural edit.
//! A lookup resolves `(op name, id/name)` to a path of child indices, so it is
//! `O(log n + depth)` instead of a full recursive scan of the operation tree.

use crate::model::{Attr, Module, Operation, Region, ValueId};
use std::collections::BTreeMap;
use std::fmt;

/// Stable identity key for an operation: its `id` string attribute, falling
/// back to `name`.  Operations without either are appended-only.
pub fn operation_identity(op: &Operation) -> Option<(String, String)> {
    for key in ["id", "name"] {
        if let Some(Attr::Str(value)) = op.attrs.get(key) {
            return Some((op.name.clone(), value.clone()));
        }
    }
    None
}

/// Incremental edit failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IncrementalError {
    /// No operation with this name and identity exists.
    OpNotFound { name: String, id: String },
    /// Parent operation exists but has no region at the requested index.
    RegionNotFound {
        name: String,
        id: String,
        region: usize,
    },
    /// Operation has no stable identity for upsert/edit addressing.
    MissingIdentity { name: String },
}

impl fmt::Display for IncrementalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IncrementalError::OpNotFound { name, id } => {
                write!(f, "operation '{name}' with id '{id}' not found")
            }
            IncrementalError::RegionNotFound { name, id, region } => {
                write!(
                    f,
                    "operation '{name}' with id '{id}' has no region {region}"
                )
            }
            IncrementalError::MissingIdentity { name } => {
                write!(f, "operation '{name}' has no id/name identity")
            }
        }
    }
}

impl std::error::Error for IncrementalError {}

/// One navigation step into the operation tree: the child index within the
/// current `ops` vector, and — for every step except the last — the region
/// index to descend into from that operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Step {
    op: usize,
    region: usize,
}

/// Path from the module root to an operation.  Always non-empty.
type Address = Vec<Step>;

/// `op name -> (identity -> address)`.  The two-level map keeps lookups
/// allocation-free (`get(&str)`) while still being `O(log n + depth)`.
type IdentityIndex = BTreeMap<String, BTreeMap<String, Address>>;

fn resolve<'a>(ops: &'a [Operation], addr: &[Step]) -> Option<&'a Operation> {
    let mut ops = ops;
    for (depth, step) in addr.iter().enumerate() {
        let op = ops.get(step.op)?;
        if depth + 1 == addr.len() {
            return Some(op);
        }
        ops = &op.regions.get(step.region)?.ops;
    }
    None
}

fn resolve_mut<'a>(ops: &'a mut [Operation], addr: &[Step]) -> Option<&'a mut Operation> {
    let (first, rest) = addr.split_first()?;
    let op = ops.get_mut(first.op)?;
    if rest.is_empty() {
        return Some(op);
    }
    let region = op.regions.get_mut(first.region)?;
    resolve_mut(&mut region.ops, rest)
}

fn resolve_region_mut<'a>(
    ops: &'a mut [Operation],
    addr: &[Step],
    region_index: usize,
) -> Option<&'a mut Vec<Operation>> {
    resolve_mut(ops, addr)?
        .regions
        .get_mut(region_index)
        .map(|region| &mut region.ops)
}

fn container_mut<'a>(
    ops: &'a mut Vec<Operation>,
    prefix: &[Step],
) -> Option<&'a mut Vec<Operation>> {
    let Some((first, rest)) = prefix.split_first() else {
        return Some(ops);
    };
    let region = ops.get_mut(first.op)?.regions.get_mut(first.region)?;
    container_mut(&mut region.ops, rest)
}

fn remove_at(ops: &mut Vec<Operation>, addr: &[Step]) -> Option<Operation> {
    let (last, prefix) = addr.split_last()?;
    let container = container_mut(ops, prefix)?;
    if last.op < container.len() {
        Some(container.remove(last.op))
    } else {
        None
    }
}

fn ensure_result(op: &mut Operation, next_value: &mut ValueId) -> ValueId {
    if op.results.is_empty() {
        let value = *next_value;
        *next_value = next_value.saturating_add(1);
        op.results
            .push((value, crate::model::Type::new(op.name.clone())));
    } else {
        for &(value, _) in &op.results {
            *next_value = (*next_value).max(value.saturating_add(1));
        }
    }
    op.results[0].0
}

fn insert_identity(index: &mut IdentityIndex, op: &Operation, steps: &[Step]) {
    if let Some((name, id)) = operation_identity(op) {
        // First occurrence in traversal order wins, matching the old
        // depth-first `find_op` semantics and keeping duplicates deterministic.
        index
            .entry(name)
            .or_default()
            .entry(id)
            .or_insert_with(|| steps.to_vec());
    }
}

fn walk_ops_index(
    ops: &[Operation],
    steps: &mut Vec<Step>,
    index: &mut IdentityIndex,
    max_value: &mut ValueId,
) {
    for (child, op) in ops.iter().enumerate() {
        steps.push(Step {
            op: child,
            region: 0,
        });
        for &value in &op.operands {
            *max_value = (*max_value).max(value);
        }
        for &(value, _) in &op.results {
            *max_value = (*max_value).max(value);
        }
        insert_identity(index, op, steps);
        for (region_index, region) in op.regions.iter().enumerate() {
            steps.last_mut().expect("non-empty").region = region_index;
            walk_ops_index(&region.ops, steps, index, max_value);
        }
        steps.pop();
    }
}

fn reindex_subtree(index: &mut IdentityIndex, ops: &[Operation], addr: &[Step]) {
    let Some(op) = resolve(ops, addr) else {
        return;
    };
    let mut steps = addr.to_vec();
    reindex_op(op, &mut steps, index);
}

fn reindex_op(op: &Operation, steps: &mut Vec<Step>, index: &mut IdentityIndex) {
    insert_identity(index, op, steps);
    for (region_index, region) in op.regions.iter().enumerate() {
        steps.last_mut().expect("non-empty").region = region_index;
        for (child, child_op) in region.ops.iter().enumerate() {
            steps.push(Step {
                op: child,
                region: 0,
            });
            reindex_op(child_op, steps, index);
            steps.pop();
        }
    }
}

fn walk_entries_inclusive(
    op: &Operation,
    steps: &mut Vec<Step>,
    out: &mut Vec<(String, String, Address)>,
) {
    if let Some((name, id)) = operation_identity(op) {
        out.push((name, id, steps.clone()));
    }
    for (region_index, region) in op.regions.iter().enumerate() {
        steps.last_mut().expect("non-empty").region = region_index;
        for (child, child_op) in region.ops.iter().enumerate() {
            steps.push(Step {
                op: child,
                region: 0,
            });
            walk_entries_inclusive(child_op, steps, out);
            steps.pop();
        }
    }
}

fn collect_entries(ops: &[Operation], addr: &[Step]) -> Vec<(String, String, Address)> {
    let mut out = Vec::new();
    if let Some(op) = resolve(ops, addr) {
        let mut steps = addr.to_vec();
        walk_entries_inclusive(op, &mut steps, &mut out);
    }
    out
}

fn remove_index_entry(index: &mut IdentityIndex, name: &str, id: &str, addr: &[Step]) {
    let mut drop_name = false;
    if let Some(by_id) = index.get_mut(name) {
        if by_id
            .get(id)
            .is_some_and(|current| current.as_slice() == addr)
        {
            by_id.remove(id);
        }
        drop_name = by_id.is_empty();
    }
    if drop_name {
        index.remove(name);
    }
}

fn addr_starts_with(addr: &[Step], prefix: &[Step]) -> bool {
    addr.len() >= prefix.len() && addr[..prefix.len()] == *prefix
}

fn region_prefix(parent_addr: &[Step], region_index: usize) -> Address {
    let mut prefix = parent_addr.to_vec();
    prefix.last_mut().expect("non-empty").region = region_index;
    prefix
}

/// Incremental builder/editor over a Drawing IR `Module`.
#[derive(Clone, Debug)]
pub struct ModuleEditor {
    module: Module,
    next_value: ValueId,
    index: IdentityIndex,
}

impl PartialEq for ModuleEditor {
    fn eq(&self, other: &Self) -> bool {
        self.module == other.module && self.next_value == other.next_value
    }
}

impl ModuleEditor {
    /// Start from an empty module.
    pub fn new() -> Self {
        ModuleEditor {
            module: Module::default(),
            next_value: 0,
            index: IdentityIndex::new(),
        }
    }

    /// Continue editing an existing module, seeding SSA allocation above all
    /// existing result/operand values and building the identity index in the
    /// same single traversal.
    pub fn from_module(module: Module) -> Self {
        let mut index = IdentityIndex::new();
        let mut max_value = 0u32;
        let mut steps = Vec::new();
        walk_ops_index(&module.ops, &mut steps, &mut index, &mut max_value);
        ModuleEditor {
            module,
            next_value: max_value.saturating_add(1),
            index,
        }
    }

    /// Consume the editor and return the edited module.  Callers should run
    /// `verify_module` after edits.
    pub fn into_module(self) -> Module {
        self.module
    }

    /// Borrow the current module (useful for diagnostics during a build).
    pub fn module(&self) -> &Module {
        &self.module
    }

    /// Allocate the next deterministic SSA value id.
    pub fn alloc_value(&mut self) -> ValueId {
        let value = self.next_value;
        self.next_value = self.next_value.saturating_add(1);
        value
    }

    fn lookup(&self, name: &str, id: &str) -> Option<Address> {
        self.index
            .get(name)
            .and_then(|by_id| by_id.get(id))
            .cloned()
    }

    /// Look up an operation by `(op name, id/name identity)` anywhere in the
    /// module (root or nested regions) via the identity index.
    pub fn find(&self, name: &str, id: &str) -> Option<&Operation> {
        let addr = self.index.get(name)?.get(id)?;
        resolve(&self.module.ops, addr)
    }

    /// Insert or replace an operation in the module root.
    ///
    /// Replacement matches by operation name and identity (`id`/`name`
    /// attribute), keeps position and inherits the old result SSA ids when
    /// the new operation declares none.  Insertions allocate one fresh result
    /// id if no result is declared and append at the deterministic end.
    pub fn upsert_root(&mut self, op: Operation) -> ValueId {
        if let Some((name, id)) = operation_identity(&op)
            && let Some(addr) = self.lookup(&name, &id)
        {
            return self.replace_at(&addr, op);
        }
        self.push_root(op)
    }

    /// Insert or replace an operation inside `parent_name` / `parent_id`
    /// region `region_index`.
    pub fn upsert_in_region(
        &mut self,
        parent_name: &str,
        parent_id: &str,
        region_index: usize,
        op: Operation,
    ) -> Result<ValueId, IncrementalError> {
        let parent_addr =
            self.lookup(parent_name, parent_id)
                .ok_or_else(|| IncrementalError::OpNotFound {
                    name: parent_name.to_string(),
                    id: parent_id.to_string(),
                })?;
        let region_missing = resolve(&self.module.ops, &parent_addr)
            .and_then(|parent| parent.regions.get(region_index))
            .is_none();
        if region_missing {
            return Err(IncrementalError::RegionNotFound {
                name: parent_name.to_string(),
                id: parent_id.to_string(),
                region: region_index,
            });
        }

        let prefix = region_prefix(&parent_addr, region_index);
        if let Some((name, id)) = operation_identity(&op)
            && let Some(child_addr) = self.lookup(&name, &id)
            && addr_starts_with(&child_addr, &prefix)
        {
            return Ok(self.replace_at(&child_addr, op));
        }
        Ok(self.push_in_region(&parent_addr, region_index, op))
    }

    /// Edit an existing operation (any nesting level) in place with a closure.
    pub fn edit<F>(&mut self, name: &str, id: &str, f: F) -> Result<(), IncrementalError>
    where
        F: FnOnce(&mut Operation),
    {
        let addr = self
            .lookup(name, id)
            .ok_or_else(|| IncrementalError::OpNotFound {
                name: name.to_string(),
                id: id.to_string(),
            })?;
        self.edit_at(&addr, f);
        Ok(())
    }

    /// Set/replace one attribute on an existing operation.  Non-identity
    /// attribute edits address the op directly and leave the identity index
    /// untouched, so they stay O(log n) even on an op with a huge subtree.
    pub fn set_attr(
        &mut self,
        name: &str,
        id: &str,
        key: impl Into<String>,
        value: Attr,
    ) -> Result<(), IncrementalError> {
        let key = key.into();
        if key == "id" || key == "name" {
            return self.edit(name, id, |op| {
                op.attrs.insert(key, value);
            });
        }
        let addr = self
            .lookup(name, id)
            .ok_or_else(|| IncrementalError::OpNotFound {
                name: name.to_string(),
                id: id.to_string(),
            })?;
        let op = resolve_mut(&mut self.module.ops, &addr).expect("indexed address resolves");
        op.attrs.insert(key, value);
        Ok(())
    }

    /// Remove one attribute from an existing operation; absent keys are a
    /// deterministic no-op.
    pub fn remove_attr(&mut self, name: &str, id: &str, key: &str) -> Result<(), IncrementalError> {
        if key == "id" || key == "name" {
            return self.edit(name, id, |op| {
                op.attrs.remove(key);
            });
        }
        let addr = self
            .lookup(name, id)
            .ok_or_else(|| IncrementalError::OpNotFound {
                name: name.to_string(),
                id: id.to_string(),
            })?;
        let op = resolve_mut(&mut self.module.ops, &addr).expect("indexed address resolves");
        op.attrs.remove(key);
        Ok(())
    }

    /// Append the editor's current model to an append-only storage log.
    /// Attribute-only changes become one typed element patch chunk per
    /// changed element; structural edits append a new revision (T-017/T-090).
    pub fn append_to_storage(
        &self,
        storage: &mut crate::ir::StorageModule,
    ) -> Result<(), crate::ir::ChunkError> {
        storage.append_model(&self.module)
    }

    /// Remove an operation by `(op name, id/name identity)` anywhere in the
    /// module, returning the removed operation.  Sibling SSA ids and order are
    /// unchanged.
    pub fn remove(&mut self, name: &str, id: &str) -> Result<Operation, IncrementalError> {
        let addr = self
            .lookup(name, id)
            .ok_or_else(|| IncrementalError::OpNotFound {
                name: name.to_string(),
                id: id.to_string(),
            })?;
        let removed =
            remove_at(&mut self.module.ops, &addr).ok_or_else(|| IncrementalError::OpNotFound {
                name: name.to_string(),
                id: id.to_string(),
            })?;
        // Sibling indices after the removed op shift, so re-derive the index
        // from the mutated tree.  This keeps subsequent lookups correct while
        // dropping every stale entry for the removed subtree.
        self.rebuild_index();
        Ok(removed)
    }

    fn rebuild_index(&mut self) {
        let mut index = IdentityIndex::new();
        let mut max_value = 0u32;
        let mut steps = Vec::new();
        walk_ops_index(&self.module.ops, &mut steps, &mut index, &mut max_value);
        self.index = index;
    }

    fn drop_subtree_entries(&mut self, addr: &[Step]) {
        for (name, id, old_addr) in collect_entries(&self.module.ops, addr) {
            remove_index_entry(&mut self.index, &name, &id, &old_addr);
        }
    }

    fn replace_at(&mut self, addr: &[Step], op: Operation) -> ValueId {
        self.drop_subtree_entries(addr);
        let ModuleEditor {
            module,
            next_value,
            index,
        } = self;
        let slot = resolve_mut(&mut module.ops, addr).expect("indexed address resolves");
        let old_results = std::mem::take(&mut slot.results);
        *slot = op;
        if slot.results.is_empty() {
            slot.results = old_results;
        }
        let value = ensure_result(slot, next_value);
        reindex_subtree(index, &module.ops, addr);
        value
    }

    fn push_root(&mut self, mut op: Operation) -> ValueId {
        let ModuleEditor {
            module,
            next_value,
            index,
        } = self;
        let value = ensure_result(&mut op, next_value);
        let child = module.ops.len();
        module.ops.push(op);
        let addr = [Step {
            op: child,
            region: 0,
        }];
        reindex_subtree(index, &module.ops, &addr);
        value
    }

    fn push_in_region(
        &mut self,
        parent_addr: &[Step],
        region_index: usize,
        mut op: Operation,
    ) -> ValueId {
        let ModuleEditor {
            module,
            next_value,
            index,
        } = self;
        let region = resolve_region_mut(&mut module.ops, parent_addr, region_index)
            .expect("region verified before insert");
        let value = ensure_result(&mut op, next_value);
        let child = region.len();
        region.push(op);
        let mut addr = region_prefix(parent_addr, region_index);
        addr.push(Step {
            op: child,
            region: 0,
        });
        reindex_subtree(index, &module.ops, &addr);
        value
    }

    fn edit_at<F>(&mut self, addr: &[Step], f: F)
    where
        F: FnOnce(&mut Operation),
    {
        self.drop_subtree_entries(addr);
        let ModuleEditor {
            module,
            next_value,
            index,
        } = self;
        let op = resolve_mut(&mut module.ops, addr).expect("indexed address resolves");
        f(op);
        for &(value, _) in &op.results {
            *next_value = (*next_value).max(value.saturating_add(1));
        }
        reindex_subtree(index, &module.ops, addr);
    }
}

impl Default for ModuleEditor {
    fn default() -> Self {
        ModuleEditor::new()
    }
}

impl From<Module> for ModuleEditor {
    fn from(module: Module) -> Self {
        ModuleEditor::from_module(module)
    }
}

/// Append a fresh region to an operation builder (used by incremental
/// builders that nest sub-regions as they parse/emit).
pub fn append_region(op: &mut Operation, ops: Vec<Operation>) -> usize {
    op.regions.push(Region { ops });
    op.regions.len() - 1
}
