//! Structural diff and chunk sharing (T-091, GOAL.md D-07 / I6).
//!
//! [`StructuralDiff`] aligns two owned [`Module`] revisions by operation
//! identity (`operation_identity`: `name` plus the `id`/`name` attribute) and
//! reports added, removed, modified and moved operations together with their
//! deterministic position in the operation tree.
//!
//! An operation is **modified** when its identity is unchanged but its direct
//! content differs: operands, operand types, results, attributes, successors,
//! or the shape of its nested regions (region count and the number of direct
//! operations in each region).  Changes inside a nested region are reported at
//! the nested operation's own path, so a changed child does not also mark every
//! ancestor modified.
//!
//! An operation is **moved** when its identity and content are unchanged but
//! its structural location differs: a different parent region path or a
//! different sibling index.  Because locations are structural, reordering or
//! moving an ancestor also relocates its unchanged descendants.
//!
//! Operations without identity are aligned by `(name, deterministic path)` and
//! can therefore only be reported as added or removed (a no-identity operation
//! that changes location shows up as one removal and one addition).  Duplicate
//! identities are deterministic: the first occurrence in depth-first order is
//! keyed by identity, later duplicates fall back to the path key.
//!
//! [`ChunkDiff`] is the chunk-level companion for the append-only revision log.
//! It compares two [`StorageModule`] chunk directories by FNV-1a content hash
//! and reports shared versus changed chunk content and byte counts.  It never
//! rewrites a chunk; it is the "shared unchanged chunk" primitive that lets a
//! one-shot revision (a fresh session / reparse) align with an incrementally
//! appended revision.

use crate::incremental::operation_identity;
use crate::ir::StorageModule;
use crate::model::{Attr, Module, Operation, Type, ValueId};
use std::collections::{BTreeMap, BTreeSet};

/// One step into the operation tree: the child index within the current
/// operation list and, for every step except the last, the region index to
/// descend into from that operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PathStep {
    pub index: usize,
    pub region: usize,
}

/// Position of one operation in a module revision.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct OpLocation {
    /// Full path from the module root to this operation.
    pub path: Vec<PathStep>,
    /// Path to the region that directly contains this operation (empty for
    /// root-level operations).
    pub parent: Vec<PathStep>,
    /// Index among the operation's siblings.
    pub sibling: usize,
}

/// One added, removed, modified or moved operation.
///
/// `modified` and `moved` are mutually exclusive: `moved` requires identical
/// content, matching the definition in the module documentation.
#[derive(Clone, Debug, PartialEq)]
pub struct StructuralChange {
    pub name: String,
    /// The `id`/`name` identity value, if this operation had one on either
    /// side of the diff.
    pub identity: Option<String>,
    pub added: bool,
    pub removed: bool,
    pub modified: bool,
    pub moved: bool,
    pub before: Option<OpLocation>,
    pub after: Option<OpLocation>,
}

/// Deterministic structural diff between two module revisions.
///
/// Unchanged operations are omitted.  Changes are ordered by alignment key
/// (identity keys first, then path keys), which is stable across runs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StructuralDiff {
    pub changes: Vec<StructuralChange>,
}

impl StructuralDiff {
    pub fn compute(before: &Module, after: &Module) -> StructuralDiff {
        let before = index(revision_entries(before));
        let after = index(revision_entries(after));
        let keys: BTreeSet<DiffKey> = before.keys().chain(after.keys()).cloned().collect();

        let mut changes = Vec::new();
        for key in keys {
            let old = before.get(&key);
            let new = after.get(&key);
            let change = match (old, new) {
                (Some(old), Some(new)) => {
                    let content_same = old.content == new.content;
                    let location_same = old.location == new.location;
                    StructuralChange {
                        name: new.name.clone(),
                        identity: new.identity.as_ref().map(|(_, id)| id.clone()),
                        added: false,
                        removed: false,
                        modified: !content_same,
                        moved: content_same && !location_same,
                        before: Some(old.location.clone()),
                        after: Some(new.location.clone()),
                    }
                }
                (Some(old), None) => StructuralChange {
                    name: old.name.clone(),
                    identity: old.identity.as_ref().map(|(_, id)| id.clone()),
                    added: false,
                    removed: true,
                    modified: false,
                    moved: false,
                    before: Some(old.location.clone()),
                    after: None,
                },
                (None, Some(new)) => StructuralChange {
                    name: new.name.clone(),
                    identity: new.identity.as_ref().map(|(_, id)| id.clone()),
                    added: true,
                    removed: false,
                    modified: false,
                    moved: false,
                    before: None,
                    after: Some(new.location.clone()),
                },
                (None, None) => unreachable!("key comes from one of the revisions"),
            };
            if change.added || change.removed || change.modified || change.moved {
                changes.push(change);
            }
        }
        StructuralDiff { changes }
    }

    pub fn added(&self) -> impl Iterator<Item = &StructuralChange> {
        self.changes.iter().filter(|change| change.added)
    }

    pub fn removed(&self) -> impl Iterator<Item = &StructuralChange> {
        self.changes.iter().filter(|change| change.removed)
    }

    pub fn modified(&self) -> impl Iterator<Item = &StructuralChange> {
        self.changes.iter().filter(|change| change.modified)
    }

    pub fn moved(&self) -> impl Iterator<Item = &StructuralChange> {
        self.changes.iter().filter(|change| change.moved)
    }

    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Content {
    operands: Vec<ValueId>,
    operand_types: Vec<Type>,
    results: Vec<(ValueId, Type)>,
    attrs: BTreeMap<String, Attr>,
    successors: Vec<u32>,
    region_shape: Vec<usize>,
}

impl Content {
    fn of(op: &Operation) -> Content {
        Content {
            operands: op.operands.clone(),
            operand_types: op.operand_types.clone(),
            results: op.results.clone(),
            attrs: op.attrs.clone(),
            successors: op.successors.clone(),
            region_shape: op.regions.iter().map(|region| region.ops.len()).collect(),
        }
    }
}

#[derive(Clone, Debug)]
struct Entry {
    name: String,
    identity: Option<(String, String)>,
    location: OpLocation,
    content: Content,
}

/// Alignment key.  `Identity` wins when present; `Path` is the deterministic
/// fallback for anonymous operations and duplicate identities.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum DiffKey {
    Identity { name: String, id: String },
    Path { name: String, path: Vec<PathStep> },
}

fn revision_entries(module: &Module) -> Vec<Entry> {
    let mut out = Vec::new();
    flatten_ops(&module.ops, &[], &mut out);
    out
}

fn flatten_ops(ops: &[Operation], parent: &[PathStep], out: &mut Vec<Entry>) {
    for (sibling, op) in ops.iter().enumerate() {
        let mut path = parent.to_vec();
        path.push(PathStep {
            index: sibling,
            region: 0,
        });
        out.push(Entry {
            name: op.name.clone(),
            identity: operation_identity(op),
            location: OpLocation {
                path: path.clone(),
                parent: parent.to_vec(),
                sibling,
            },
            content: Content::of(op),
        });
        for (region, nested) in op.regions.iter().enumerate() {
            let mut child_parent = path.clone();
            if let Some(last) = child_parent.last_mut() {
                last.region = region;
            }
            flatten_ops(&nested.ops, &child_parent, out);
        }
    }
}

fn path_key(entry: &Entry) -> DiffKey {
    DiffKey::Path {
        name: entry.name.clone(),
        path: entry.location.path.clone(),
    }
}

fn index(entries: Vec<Entry>) -> BTreeMap<DiffKey, Entry> {
    let mut index = BTreeMap::new();
    for entry in entries {
        let mut key = match &entry.identity {
            Some((name, id)) => DiffKey::Identity {
                name: name.clone(),
                id: id.clone(),
            },
            None => path_key(&entry),
        };
        if index.contains_key(&key) {
            key = path_key(&entry);
        }
        index.entry(key).or_insert(entry);
    }
    index
}

/// FNV-1a 64-bit content hash, used for chunk sharing without dependencies.
pub fn chunk_content_hash(bytes: &[u8]) -> u64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash = OFFSET;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(PRIME);
    }
    hash
}

/// Chunk-level alignment of two revisions.
///
/// Chunks are matched as a multiset by `(content hash, byte length)`; shared
/// content is counted once per matching pair, and the remaining bytes on each
/// side are reported as changed.  Chunks are never rewritten.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChunkDiff {
    pub before_chunks: usize,
    pub before_bytes: usize,
    pub after_chunks: usize,
    pub after_bytes: usize,
    pub shared_chunks: usize,
    pub shared_bytes: usize,
    pub changed_before_chunks: usize,
    pub changed_before_bytes: usize,
    pub changed_after_chunks: usize,
    pub changed_after_bytes: usize,
}

impl ChunkDiff {
    /// Compare the chunk directories of two storage revisions.
    pub fn compute(before: &StorageModule, after: &StorageModule) -> ChunkDiff {
        let before: Vec<&[u8]> = before
            .dir
            .iter()
            .map(|(_, chunk)| chunk.as_bytes())
            .collect();
        let after: Vec<&[u8]> = after
            .dir
            .iter()
            .map(|(_, chunk)| chunk.as_bytes())
            .collect();
        ChunkDiff::from_slices(&before, &after)
    }

    /// Compare arbitrary chunk byte sequences (for example a stream of
    /// appended chunks against a freshly encoded revision).
    pub fn from_slices(before: &[&[u8]], after: &[&[u8]]) -> ChunkDiff {
        let before_counts = fingerprint_counts(before);
        let after_counts = fingerprint_counts(after);

        let mut shared_chunks = 0usize;
        let mut shared_bytes = 0usize;
        for (fingerprint, &before_count) in &before_counts {
            if let Some(&after_count) = after_counts.get(fingerprint) {
                let matches = before_count.min(after_count);
                shared_chunks += matches;
                shared_bytes += matches * fingerprint.1;
            }
        }

        let before_chunks = before.len();
        let after_chunks = after.len();
        let before_bytes: usize = before.iter().map(|bytes| bytes.len()).sum();
        let after_bytes: usize = after.iter().map(|bytes| bytes.len()).sum();

        ChunkDiff {
            before_chunks,
            before_bytes,
            after_chunks,
            after_bytes,
            shared_chunks,
            shared_bytes,
            changed_before_chunks: before_chunks - shared_chunks,
            changed_before_bytes: before_bytes - shared_bytes,
            changed_after_chunks: after_chunks - shared_chunks,
            changed_after_bytes: after_bytes - shared_bytes,
        }
    }

    /// True when both revisions contain exactly the same chunk content.
    pub fn is_identical(&self) -> bool {
        self.changed_before_chunks == 0 && self.changed_after_chunks == 0
    }
}

fn fingerprint_counts(slices: &[&[u8]]) -> BTreeMap<(u64, usize), usize> {
    let mut counts = BTreeMap::new();
    for bytes in slices {
        *counts
            .entry((chunk_content_hash(bytes), bytes.len()))
            .or_insert(0) += 1;
    }
    counts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::StorageModule;

    fn node(id: &str, label: &str) -> Operation {
        Operation::new("diagram.node")
            .with_attr("id", Attr::str(id))
            .with_attr("label", Attr::str(label))
    }

    fn group(id: &str, children: Vec<Operation>) -> Operation {
        Operation::new("diagram.group")
            .with_attr("id", Attr::str(id))
            .with_region(children)
    }

    fn module(ops: Vec<Operation>) -> Module {
        Module::new(ops)
    }

    fn diff(before: &Module, after: &Module) -> StructuralDiff {
        StructuralDiff::compute(before, after)
    }

    #[test]
    fn identical_modules_have_no_changes() {
        let module = module(vec![node("a", "A"), node("b", "B")]);
        let result = diff(&module, &module.clone());
        assert!(result.is_empty());
        assert!(result.changes.is_empty());
    }

    #[test]
    fn added_operation_is_reported() {
        let before = module(vec![node("a", "A"), node("b", "B")]);
        let after = module(vec![node("a", "A"), node("b", "B"), node("c", "C")]);
        let result = diff(&before, &after);
        let added: Vec<_> = result.added().collect();
        assert_eq!(added.len(), 1);
        assert_eq!(added[0].name, "diagram.node");
        assert_eq!(added[0].identity.as_deref(), Some("c"));
        assert_eq!(result.changes.len(), 1, "existing ops are unchanged");
    }

    #[test]
    fn removed_operation_is_reported() {
        let before = module(vec![node("a", "A"), node("b", "B")]);
        let after = module(vec![node("a", "A")]);
        let result = diff(&before, &after);
        let removed: Vec<_> = result.removed().collect();
        assert_eq!(removed.len(), 1);
        assert_eq!(removed[0].identity.as_deref(), Some("b"));
        assert_eq!(removed[0].before.as_ref().unwrap().sibling, 1);
        assert_eq!(result.changes.len(), 1);
    }

    #[test]
    fn modified_operation_is_reported() {
        let before = module(vec![node("a", "A"), node("b", "B")]);
        let after = module(vec![node("a", "A changed"), node("b", "B")]);
        let result = diff(&before, &after);
        let modified: Vec<_> = result.modified().collect();
        assert_eq!(modified.len(), 1);
        assert_eq!(modified[0].identity.as_deref(), Some("a"));
        assert!(!modified[0].moved);
        assert_eq!(result.changes.len(), 1);
    }

    #[test]
    fn operation_moved_between_parents() {
        let before = module(vec![group("g1", vec![node("a", "A")]), group("g2", vec![])]);
        let after = module(vec![group("g1", vec![]), group("g2", vec![node("a", "A")])]);
        let result = diff(&before, &after);
        let moved: Vec<_> = result.moved().collect();
        assert_eq!(moved.len(), 1);
        assert_eq!(moved[0].identity.as_deref(), Some("a"));
        let old_parent = &moved[0].before.as_ref().unwrap().parent;
        let new_parent = &moved[0].after.as_ref().unwrap().parent;
        assert_ne!(old_parent, new_parent);
        // The groups' region shape changes are reported as modifications.
        let modified: Vec<_> = result.modified().collect();
        assert_eq!(modified.len(), 2);
    }

    #[test]
    fn reordered_siblings_are_moved() {
        let before = module(vec![node("a", "A"), node("b", "B")]);
        let after = module(vec![node("b", "B"), node("a", "A")]);
        let result = diff(&before, &after);
        let moved: Vec<_> = result.moved().collect();
        assert_eq!(moved.len(), 2);
        assert!(result.modified().next().is_none());
    }

    #[test]
    fn nested_region_changes_are_flattened() {
        let before = module(vec![group("g1", vec![node("a", "A")])]);
        let after = module(vec![group("g1", vec![node("a", "A"), node("b", "B")])]);
        let result = diff(&before, &after);
        let added: Vec<_> = result.added().collect();
        assert_eq!(added.len(), 1);
        assert_eq!(added[0].identity.as_deref(), Some("b"));
        let location = added[0].after.as_ref().unwrap();
        assert_eq!(location.path.len(), 2);
        assert_eq!(
            location.parent,
            vec![PathStep {
                index: 0,
                region: 0
            }]
        );
        let modified: Vec<_> = result.modified().collect();
        assert_eq!(modified.len(), 1);
        assert_eq!(modified[0].identity.as_deref(), Some("g1"));
    }

    #[test]
    fn identity_rename_is_remove_plus_add() {
        let before = module(vec![node("a", "A")]);
        let after = module(vec![node("b", "A")]);
        let result = diff(&before, &after);
        assert_eq!(result.removed().count(), 1);
        assert_eq!(result.added().count(), 1);
        assert_eq!(result.modified().count(), 0);
        assert_eq!(result.moved().count(), 0);
    }

    #[test]
    fn output_ordering_is_deterministic() {
        let before = module(vec![node("b", "B"), node("a", "A"), node("c", "C")]);
        let after = module(vec![node("c", "C2"), node("a", "A2"), node("d", "D")]);
        let first = diff(&before, &after);
        let second = diff(&before, &after);
        assert_eq!(first, second);
        let identity_keys: Vec<&str> = first
            .changes
            .iter()
            .filter_map(|change| change.identity.as_deref())
            .collect();
        assert_eq!(identity_keys, vec!["a", "b", "c", "d"]);
    }

    #[test]
    fn anonymous_operations_align_by_path() {
        let before = module(vec![Operation::new("diagram.label")]);
        let after = module(vec![Operation::new("diagram.label")]);
        assert!(diff(&before, &after).is_empty());

        let changed = module(vec![
            Operation::new("diagram.label").with_attr("text", Attr::str("hi")),
        ]);
        let result = diff(&before, &changed);
        assert_eq!(result.modified().count(), 1);
    }

    #[test]
    fn chunk_sharing_detects_common_content() {
        let m1 = module(vec![node("a", "A")]);
        let m2 = module(vec![node("a", "A"), node("b", "B")]);
        let s1 = StorageModule::from_model(&m1).expect("encode");
        let s2 = StorageModule::from_model(&m2).expect("encode");
        let diff = ChunkDiff::compute(&s1, &s2);
        assert_eq!(diff.before_bytes, s1.dir.total_bytes());
        assert_eq!(diff.after_bytes, s2.dir.total_bytes());
        assert!(diff.shared_chunks > 0, "identical structural chunks share");
        assert!(diff.shared_bytes > 0);
        assert_eq!(
            diff.shared_bytes + diff.changed_before_bytes,
            diff.before_bytes
        );
        assert_eq!(
            diff.shared_bytes + diff.changed_after_bytes,
            diff.after_bytes
        );
        assert!(!diff.is_identical());

        let same = ChunkDiff::compute(&s1, &s1);
        assert!(same.is_identical());
        assert_eq!(same.changed_before_bytes, 0);
        assert_eq!(same.changed_after_bytes, 0);
    }

    #[test]
    fn one_shot_and_append_only_share_all_new_content() {
        let m1 = module(vec![node("a", "A"), node("b", "B")]);
        let m2 = module(vec![node("a", "A"), node("b", "B"), node("c", "C")]);

        let mut incremental = StorageModule::from_model(&m1).expect("encode base");
        incremental.append_model(&m2).expect("append revision");
        let one_shot = StorageModule::from_model(&m2).expect("encode one-shot");

        assert!(incremental.dir.len() > one_shot.dir.len());
        assert!(incremental.appended_bytes > 0);

        let diff = ChunkDiff::compute(&incremental, &one_shot);
        assert_eq!(
            diff.changed_after_bytes, 0,
            "every one-shot chunk is present in the append-only log"
        );
        assert_eq!(diff.shared_bytes, one_shot.dir.total_bytes());
        assert_eq!(diff.changed_after_chunks, 0);
    }
}
