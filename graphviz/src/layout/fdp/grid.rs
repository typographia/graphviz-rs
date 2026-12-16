//! grid.c — the tlayout acceleration grid.  A cdt `Dtoset` keyed by
#[derive(Default)]
pub(crate) struct Cell {
    pub nodes: Vec<usize>,
}
pub(crate) struct Grid {
    cells: std::collections::BTreeMap<(i32, i32), Cell>,
    nodes: Vec<usize>,
}
impl Grid {
    pub fn new(nnodes: usize) -> Self {
        Grid {
            cells: std::collections::BTreeMap::new(),
            nodes: Vec::with_capacity(nnodes),
        }
    }
    pub fn clear(&mut self) {
        self.cells.clear();
        self.nodes.clear();
    }
    pub fn add(&mut self, i: i32, j: i32, n: usize) {
        let cell = self.cells.entry((i, j)).or_default();
        cell.nodes.insert(0, n);
        self.nodes.push(n);
    }
    pub fn snapshot(&self) -> Vec<((i32, i32), Vec<usize>)> {
        self.cells
            .iter()
            .map(|(k, c)| (*k, c.nodes.clone()))
            .collect()
    }
    pub fn find(&self, i: i32, j: i32) -> Option<&Cell> {
        self.cells.get(&(i, j))
    }
    pub fn drop_grid(self) {
        drop(self);
    }
}
