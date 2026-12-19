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

use crate::model::{Attr, Module, Operation, Region, Type, ValueId};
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

fn matches_identity(op: &Operation, name: &str, id: &str) -> bool {
    if op.name != name {
        return false;
    }
    for key in ["id", "name"] {
        if let Some(Attr::Str(value)) = op.attrs.get(key)
            && value == id
        {
            return true;
        }
    }
    false
}

fn find_op<'a>(ops: &'a [Operation], name: &str, id: &str) -> Option<&'a Operation> {
    for op in ops {
        if matches_identity(op, name, id) {
            return Some(op);
        }
        for region in &op.regions {
            if let Some(found) = find_op(&region.ops, name, id) {
                return Some(found);
            }
        }
    }
    None
}

fn find_op_mut<'a>(ops: &'a mut [Operation], name: &str, id: &str) -> Option<&'a mut Operation> {
    for op in ops {
        if matches_identity(op, name, id) {
            return Some(op);
        }
        for region in &mut op.regions {
            if let Some(found) = find_op_mut(&mut region.ops, name, id) {
                return Some(found);
            }
        }
    }
    None
}

fn region_ops_mut<'a>(
    ops: &'a mut [Operation],
    name: &str,
    id: &str,
    region_index: usize,
) -> Result<&'a mut Vec<Operation>, IncrementalError> {
    let parent = find_op_mut(ops, name, id).ok_or_else(|| IncrementalError::OpNotFound {
        name: name.to_string(),
        id: id.to_string(),
    })?;
    parent
        .regions
        .get_mut(region_index)
        .map(|region| &mut region.ops)
        .ok_or_else(|| IncrementalError::RegionNotFound {
            name: name.to_string(),
            id: id.to_string(),
            region: region_index,
        })
}

fn remove_in_ops(ops: &mut Vec<Operation>, name: &str, id: &str) -> Option<Operation> {
    let mut index = 0usize;
    while index < ops.len() {
        if matches_identity(&ops[index], name, id) {
            return Some(ops.remove(index));
        }
        for region in &mut ops[index].regions {
            if let Some(removed) = remove_in_ops(&mut region.ops, name, id) {
                return Some(removed);
            }
        }
        index += 1;
    }
    None
}

fn max_value_in(ops: &[Operation]) -> ValueId {
    let mut max_id = 0u32;
    fn walk(ops: &[Operation], max_id: &mut ValueId) {
        for op in ops {
            for &value in &op.operands {
                *max_id = (*max_id).max(value);
            }
            for &(value, _) in &op.results {
                *max_id = (*max_id).max(value);
            }
            for region in &op.regions {
                walk(&region.ops, max_id);
            }
        }
    }
    walk(ops, &mut max_id);
    max_id
}

fn ensure_result(op: &mut Operation, next_value: &mut ValueId) -> ValueId {
    if op.results.is_empty() {
        let value = *next_value;
        *next_value = next_value.saturating_add(1);
        op.results.push((value, Type::new(op.name.clone())));
    } else {
        for &(value, _) in &op.results {
            *next_value = (*next_value).max(value.saturating_add(1));
        }
    }
    op.results[0].0
}

/// Incremental builder/editor over a Drawing IR `Module`.
#[derive(Clone, Debug, PartialEq)]
pub struct ModuleEditor {
    module: Module,
    next_value: ValueId,
}

impl ModuleEditor {
    /// Start from an empty module.
    pub fn new() -> Self {
        ModuleEditor {
            module: Module::default(),
            next_value: 0,
        }
    }

    /// Continue editing an existing module, seeding SSA allocation above all
    /// existing result/operand values.
    pub fn from_module(module: Module) -> Self {
        let next_value = max_value_in(&module.ops).saturating_add(1);
        ModuleEditor { module, next_value }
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

    /// Look up an operation by `(op name, id/name identity)` anywhere in the
    /// module (root or nested regions).
    pub fn find(&self, name: &str, id: &str) -> Option<&Operation> {
        find_op(&self.module.ops, name, id)
    }

    /// Insert or replace an operation in the module root.
    ///
    /// Replacement matches by operation name and identity (`id`/`name`
    /// attribute), keeps position and inherits the old result SSA ids when
    /// the new operation declares none.  Insertions allocate one fresh result
    /// id if no result is declared and append at the deterministic end.
    pub fn upsert_root(&mut self, op: Operation) -> ValueId {
        let ModuleEditor {
            module, next_value, ..
        } = self;
        let identity = operation_identity(&op);
        if let Some((name, id)) = identity
            && let Some(slot) = find_op_mut(&mut module.ops, &name, &id)
        {
            let old_results = std::mem::take(&mut slot.results);
            *slot = op;
            if slot.results.is_empty() {
                slot.results = old_results;
            }
            return ensure_result(slot, next_value);
        }
        let mut op = op;
        let value = ensure_result(&mut op, next_value);
        module.ops.push(op);
        value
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
        let ModuleEditor {
            module, next_value, ..
        } = self;
        let region = region_ops_mut(&mut module.ops, parent_name, parent_id, region_index)?;
        let identity = operation_identity(&op);
        if let Some((name, id)) = identity
            && let Some(slot) = find_op_mut(region, &name, &id)
        {
            let old_results = std::mem::take(&mut slot.results);
            *slot = op;
            if slot.results.is_empty() {
                slot.results = old_results;
            }
            return Ok(ensure_result(slot, next_value));
        }
        let mut op = op;
        let value = ensure_result(&mut op, next_value);
        region.push(op);
        Ok(value)
    }

    /// Edit an existing operation (any nesting level) in place with a closure.
    pub fn edit<F>(&mut self, name: &str, id: &str, f: F) -> Result<(), IncrementalError>
    where
        F: FnOnce(&mut Operation),
    {
        let ModuleEditor {
            module, next_value, ..
        } = self;
        let op =
            find_op_mut(&mut module.ops, name, id).ok_or_else(|| IncrementalError::OpNotFound {
                name: name.to_string(),
                id: id.to_string(),
            })?;
        f(op);
        for &(value, _) in &op.results {
            *next_value = (*next_value).max(value.saturating_add(1));
        }
        Ok(())
    }

    /// Set/replace one attribute on an existing operation.
    pub fn set_attr(
        &mut self,
        name: &str,
        id: &str,
        key: impl Into<String>,
        value: Attr,
    ) -> Result<(), IncrementalError> {
        let key = key.into();
        self.edit(name, id, |op| {
            op.attrs.insert(key, value);
        })
    }

    /// Remove one attribute from an existing operation; absent keys are a
    /// deterministic no-op.
    pub fn remove_attr(&mut self, name: &str, id: &str, key: &str) -> Result<(), IncrementalError> {
        self.edit(name, id, |op| {
            op.attrs.remove(key);
        })
    }

    /// Remove an operation by `(op name, id/name identity)` anywhere in the
    /// module, returning the removed operation.  Sibling SSA ids and order are
    /// unchanged.
    pub fn remove(&mut self, name: &str, id: &str) -> Result<Operation, IncrementalError> {
        remove_in_ops(&mut self.module.ops, name, id).ok_or_else(|| IncrementalError::OpNotFound {
            name: name.to_string(),
            id: id.to_string(),
        })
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
