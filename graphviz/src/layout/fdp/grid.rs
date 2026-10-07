//! grid.c — the tlayout acceleration grid.  A cdt `Dtoset` keyed by
//! (i,j) under `ijcmpf` (:91-107): `walkGrid` (dtwalk) visits cells in
//! ASCENDING (i,j) order — address-independent, deterministic — while
//! each cell's node list is in REVERSE creation order (`newNode`
//! PREPENDS, :203-215).  The port is a BTreeMap keyed by (i,j) with the
//! node list in reverse-insertion order; `mkGrid`'s single GLOBAL `_grid`
//! (:109) is per-call state here.

/// cell (grid.c:23-27's `cell`): the gridpt key plus the node chain.
#[derive(Default)]
pub(crate) struct Cell {
    /// the node list in REVERSE creation order (the prepend).
    pub nodes: Vec<usize>,
}

/// Grid (grid.c:65-72) — the cells plus the per-iteration node arena.
pub(crate) struct Grid {
    /// cells keyed by (i,j) — the Dtoset order is BTreeMap's ascending
    /// (i,j), which dtwalk's in-order walk reproduces.
    cells: std::collections::BTreeMap<(i32, i32), Cell>,
    nodes: Vec<usize>,
}

impl Grid {
    /// `mkGrid(cellHint)` + `adjustGrid(g, nnodes)` (:156-181): the node
    /// arena sized for one iteration's adds.
    pub fn new(nnodes: usize) -> Self {
        Grid {
            cells: std::collections::BTreeMap::new(),
            nodes: Vec::with_capacity(nnodes),
        }
    }

    /// `clearGrid` (:186-192) — per iteration.
    pub fn clear(&mut self) {
        self.cells.clear();
        self.nodes.clear();
    }

    /// `addGrid(g, i, j, n)` (:203-215): dtinsert returns the EXISTING
    /// cell on an equal key; newNode PREPENDS.
    pub fn add(&mut self, i: i32, j: i32, n: usize) {
        let cell = self.cells.entry((i, j)).or_default();
        cell.nodes.insert(0, n);
        self.nodes.push(n);
    }

    /// A dtwalk snapshot: the cells in ascending (i,j) order.
    pub fn snapshot(&self) -> Vec<((i32, i32), Vec<usize>)> {
        self.cells.iter().map(|(k, c)| (*k, c.nodes.clone())).collect()
    }

    /// `findGrid` (:228-235).
    pub fn find(&self, i: i32, j: i32) -> Option<&Cell> {
        self.cells.get(&(i, j))
    }

    /// `delGrid` (:195-200) — memory only.
    pub fn drop_grid(self) {
        drop(self);
    }
}

