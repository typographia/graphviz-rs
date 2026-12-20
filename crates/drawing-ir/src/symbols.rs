//! Region-scoped symbol table analysis (T-041).
//!
//! Element identity is the `(op name, id/name string)` pair used by the
//! incremental editor.  This analysis records the operation path for every
//! identity in each region scope, reports duplicate identities *without*
//! rejecting them (real IR currently reuses ids across mirrored layout ops and
//! Mermaid lifelines), and gives O(log n) lookup for editor/lowering use.

use crate::incremental::operation_identity;
use crate::model::{Module, Operation};
use std::collections::BTreeMap;

/// Stable operation path: root index, then region index / op index pairs.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct OpPath(pub Vec<usize>);

/// One duplicate identity in a scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DuplicateIdentity {
    pub scope: OpPath,
    pub name: String,
    pub id: String,
    pub paths: Vec<OpPath>,
}

/// Region-scoped identity index.
#[derive(Clone, Debug, Default)]
pub struct ScopeSymbols {
    scopes: BTreeMap<OpPath, BTreeMap<(String, String), Vec<OpPath>>>,
    duplicates: Vec<DuplicateIdentity>,
}

impl ScopeSymbols {
    pub fn build(module: &Module) -> ScopeSymbols {
        let mut symbols = ScopeSymbols::default();
        symbols.walk(&module.ops, &OpPath::default());
        symbols
    }

    fn walk(&mut self, ops: &[Operation], scope: &OpPath) {
        for (index, op) in ops.iter().enumerate() {
            let mut path = scope.0.clone();
            path.push(index);
            let path = OpPath(path);
            if let Some((name, id)) = operation_identity(op) {
                let entries = self.scopes.entry(scope.clone()).or_default();
                entries.entry((name, id)).or_default().push(path.clone());
            }
            for region in &op.regions {
                self.walk(&region.ops, &path);
            }
        }
        if let Some(entries) = self.scopes.get(scope) {
            for ((name, id), paths) in entries {
                if paths.len() > 1 {
                    self.duplicates.push(DuplicateIdentity {
                        scope: scope.clone(),
                        name: name.clone(),
                        id: id.clone(),
                        paths: paths.clone(),
                    });
                }
            }
        }
    }

    /// Look up an identity in one scope (paths are relative to that scope).
    pub fn lookup(&self, scope: &OpPath, name: &str, id: &str) -> Option<&[OpPath]> {
        self.scopes
            .get(scope)
            .and_then(|entries| entries.get(&(name.to_string(), id.to_string())))
            .map(Vec::as_slice)
    }

    pub fn duplicates(&self) -> &[DuplicateIdentity] {
        &self.duplicates
    }

    pub fn has_duplicates(&self) -> bool {
        !self.duplicates.is_empty()
    }

    pub fn scopes(&self) -> impl Iterator<Item = (&OpPath, usize)> {
        self.scopes
            .iter()
            .map(|(scope, entries)| (scope, entries.len()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Attr, Operation};

    fn node(id: &str) -> Operation {
        Operation::new("diagram.node").with_attr("id", Attr::str(id))
    }

    #[test]
    fn records_duplicates_without_rejecting_them() {
        let module = Module::new(vec![node("a"), node("a")]);
        let symbols = ScopeSymbols::build(&module);
        assert!(symbols.has_duplicates());
        let found = symbols
            .lookup(&OpPath::default(), "diagram.node", "a")
            .unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(symbols.duplicates()[0].id, "a");
    }

    #[test]
    fn disjoint_scopes_are_independent() {
        let doc = |id: &str| Operation::new("diagram.document").with_region(vec![node(id)]);
        let module = Module::new(vec![doc("a"), doc("a")]);
        let symbols = ScopeSymbols::build(&module);
        assert!(!symbols.has_duplicates());
        let scope0 = OpPath(vec![0]);
        let scope1 = OpPath(vec![1]);
        assert_eq!(
            symbols.lookup(&scope0, "diagram.node", "a").unwrap().len(),
            1
        );
        assert_eq!(
            symbols.lookup(&scope1, "diagram.node", "a").unwrap().len(),
            1
        );
    }

    #[test]
    fn paths_address_the_operation() {
        let module = Module::new(vec![
            Operation::new("diagram.document").with_region(vec![node("n")]),
        ]);
        let symbols = ScopeSymbols::build(&module);
        let path = &symbols
            .lookup(&OpPath(vec![0]), "diagram.node", "n")
            .unwrap()[0];
        assert_eq!(path.0, vec![0, 0]);
    }
}
