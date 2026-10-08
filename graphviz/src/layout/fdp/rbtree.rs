//! The red-black tree from lib/rbtree/red_black_tree.c — transcribed for
//! `get_overlap_graph`'s interval sweep (neatogen/overlap.c:109-208).
//!
//! The C stores keys as `void*` pointers into the `scanpointsy` array
//! with `comp_scan_points` (x, then node) as the comparator; here the
//! key is the `(x, node)` pair itself (the total order over the finite
//! coords is the numeric one — `total_cmp`).
//!
//! The sentinel layout is preserved: `nodes[0]` is the nil (its
//! parent/left/right point to itself), `nodes[1]` is the root sentinel
//! whose left child is the tree root — the C counts on the root
//! sentinel to take care of the root case implicitly, and the deletion
//! fixup depends on the nil's parent surviving the rotations.

//! Module 1/4 of the prism-port cone (ledger 48d): the consumer
//! (get_overlap_graph, overlap.c) is the next transcription module —
//! the landed-ahead state carries the dead-code allowance.
/// A key: (x, node) — `comp_scan_points`' comparison field pair.  The
/// order = x then node (the numeric x order over the finite values —
/// `total_cmp`).
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub(crate) struct Key(f64, usize);

impl PartialEq for Key {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == std::cmp::Ordering::Equal
    }
}
impl Eq for Key {}

#[allow(dead_code)]
impl Key {
    #[allow(dead_code)]
    fn new(x: f64, node: usize) -> Self {
        Key(x, node)
    }
    #[allow(dead_code)]
    fn x(&self) -> f64 {
        self.0
    }
    #[allow(dead_code)]
    fn node(&self) -> usize {
        self.1
    }
}

impl Ord for Key {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&other.0).then(self.1.cmp(&other.1))
    }
}

impl PartialOrd for Key {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

#[allow(dead_code)]
const NIL: usize = 0;
#[allow(dead_code)]
const ROOT: usize = 1;

#[derive(Clone, Copy)]
#[allow(dead_code)]
struct Node {
    parent: usize,
    left: usize,
    right: usize,
    red: bool,
    key: Key,
}

#[allow(dead_code)]
pub(crate) struct RbTree {
    nodes: Vec<Node>,
}

#[allow(dead_code)]
impl RbTree {
    fn set_parent(&mut self, i: usize, p: usize) {
        self.nodes[i].parent = p;
    }

    fn set_left(&mut self, i: usize, child: usize) {
        self.nodes[i].left = child;
    }

    fn set_right(&mut self, i: usize, child: usize) {
        self.nodes[i].right = child;
    }

    /// `RBTreeCreate` — the nil and the root sentinels.
    pub(crate) fn new() -> Self {
        RbTree {
            nodes: vec![
                Node { parent: NIL, left: NIL, right: NIL, red: false, key: Key::new(0.0, 0) },
                Node { parent: NIL, left: NIL, right: NIL, red: false, key: Key::new(0.0, 0) },
            ],
        }
    }

    fn left_rotate(&mut self, x: usize) {
        let y = self.nodes[x].right;
        self.nodes[x].right = self.nodes[y].left;
        if self.nodes[y].left != NIL {
            self.set_parent(self.nodes[y].left, x);
        }
        self.nodes[y].parent = self.nodes[x].parent;
        if x == self.nodes[self.nodes[x].parent].left {
            self.set_left(self.nodes[x].parent, y);
        } else {
            self.set_right(self.nodes[x].parent, y);
        }
        self.nodes[y].left = x;
        self.nodes[x].parent = y;
    }

    fn right_rotate(&mut self, y: usize) {
        let x = self.nodes[y].left;
        self.nodes[y].left = self.nodes[x].right;
        if self.nodes[x].right != NIL {
            self.set_parent(self.nodes[x].right, y);
        }
        self.nodes[x].parent = self.nodes[y].parent;
        if y == self.nodes[self.nodes[y].parent].left {
            self.set_left(self.nodes[y].parent, x);
        } else {
            self.set_right(self.nodes[y].parent, x);
        }
        self.nodes[x].right = y;
        self.nodes[y].parent = x;
    }

    /// `TreeInsertHelp` — the plain binary insert.
    fn tree_insert_help(&mut self, z: usize) {
        self.nodes[z].left = NIL;
        self.nodes[z].right = NIL;
        let mut y = ROOT;
        let mut x = self.nodes[ROOT].left;
        while x != NIL {
            y = x;
            // 1 == Compare(x.key, z.key) — x.key > z.key
            if key_gt(self.nodes[x].key, self.nodes[z].key) {
                x = self.nodes[x].left;
            } else {
                x = self.nodes[x].right;
            }
        }
        self.nodes[z].parent = y;
        if y == ROOT || key_gt(self.nodes[y].key, self.nodes[z].key) {
            self.nodes[y].left = z;
        } else {
            self.nodes[y].right = z;
        }
    }

    /// `RBTreeInsert` — returns the new node's arena index.
    pub(crate) fn insert(&mut self, key: Key) -> usize {
        let z = self.nodes.len();
        self.nodes.push(Node { parent: NIL, left: NIL, right: NIL, red: true, key });
        self.tree_insert_help(z);
        // the fixup: while x->parent->red
        let mut x = z;
        while self.nodes[self.nodes[x].parent].red {
            if self.nodes[x].parent == self.nodes[self.nodes[self.nodes[x].parent].parent].left {
                let y = self.nodes[self.nodes[self.nodes[x].parent].parent].right;
                let p = self.nodes[x].parent;
                let gp = self.nodes[p].parent;
                if self.nodes[y].red {
                    self.nodes[p].red = false;
                    self.nodes[y].red = false;
                    self.nodes[gp].red = true;
                    x = gp;
                } else {
                    if x == self.nodes[p].right {
                        x = p;
                        self.left_rotate(x);
                    }
                    let p2 = self.nodes[x].parent;
                    self.nodes[p2].red = false;
                    let gp2 = self.nodes[p2].parent;
                    self.nodes[gp2].red = true;
                    self.right_rotate(gp2);
                }
            } else {
                let p = self.nodes[x].parent;
                let gp = self.nodes[p].parent;
                let y = self.nodes[gp].left;
                if self.nodes[y].red {
                    self.nodes[p].red = false;
                    self.nodes[y].red = false;
                    self.nodes[gp].red = true;
                    x = gp;
                } else {
                    if x == self.nodes[p].left {
                        x = p;
                        self.right_rotate(x);
                    }
                    let p2 = self.nodes[x].parent;
                    self.nodes[p2].red = false;
                    let gp2 = self.nodes[p2].parent;
                    self.nodes[gp2].red = true;
                    self.left_rotate(gp2);
                }
            }
        }
        let r = self.nodes[ROOT].left;
        self.nodes[r].red = false;
        z
    }

    /// `TreeSuccessor`.
    fn tree_successor(&self, x: usize) -> usize {
        if self.nodes[x].right != NIL {
            let mut y = self.nodes[x].right;
            while self.nodes[y].left != NIL {
                y = self.nodes[y].left;
            }
            y
        } else {
            let mut x = x;
            let mut y = self.nodes[x].parent;
            while x == self.nodes[y].right {
                x = y;
                y = self.nodes[y].parent;
            }
            if y == ROOT {
                NIL
            } else {
                y
            }
        }
    }

    /// `TreePredecessor`.
    pub(crate) fn tree_predecessor(&self, x: usize) -> usize {
        if self.nodes[x].left != NIL {
            let mut y = self.nodes[x].left;
            while self.nodes[y].right != NIL {
                y = self.nodes[y].right;
            }
            y
        } else {
            let mut x = x;
            let mut y = self.nodes[x].parent;
            while x == self.nodes[y].left {
                if y == ROOT {
                    return NIL;
                }
                x = y;
                y = self.nodes[y].parent;
            }
            y
        }
    }

    /// `RBExactQuery` — the node with the equal key (the highest in the
    /// tree among the duplicates).  The C's walk is
    /// `compVal = Compare(x->key, q); while (0 != compVal) { ... }` —
    /// the loop CONTINUES while the keys differ (greater → left, less →
    /// right) and EXITS on equal.
    pub(crate) fn exact_query(&self, key: Key) -> Option<usize> {
        let mut x = self.nodes[ROOT].left;
        if x == NIL {
            return None;
        }
        let mut comp = key_gt(self.nodes[x].key, key);
        let mut less = key_lt(self.nodes[x].key, key);
        while comp || less {
            if comp {
                x = self.nodes[x].left;
            } else {
                x = self.nodes[x].right;
            }
            if x == NIL {
                return None;
            }
            comp = key_gt(self.nodes[x].key, key);
            less = key_lt(self.nodes[x].key, key);
        }
        Some(x)
    }

    /// `RBDelete` — splices out and fixes up.  The node's arena slot is
    /// NOT reclaimed (the consumer never re-queries deleted indices).
    pub(crate) fn delete(&mut self, z: usize) {
        let y = if self.nodes[z].left == NIL || self.nodes[z].right == NIL {
            z
        } else {
            self.tree_successor(z)
        };
        let x = if self.nodes[y].left == NIL { self.nodes[y].right } else { self.nodes[y].left };
        self.nodes[x].parent = self.nodes[y].parent;
        if ROOT == self.nodes[y].parent {
            self.nodes[ROOT].left = x;
        } else if y == self.nodes[self.nodes[y].parent].left {
            self.set_left(self.nodes[y].parent, x);
        } else {
            self.set_right(self.nodes[y].parent, x);
        }
        if y != z {
            if !self.nodes[y].red {
                self.rb_delete_fix_up(x);
            }
            // the content copy: y takes z's place in the tree
            self.nodes[y].left = self.nodes[z].left;
            self.nodes[y].right = self.nodes[z].right;
            self.nodes[y].parent = self.nodes[z].parent;
            self.nodes[y].red = self.nodes[z].red;
            let zl = self.nodes[z].left;
            let zr = self.nodes[z].right;
            self.set_parent(zl, y);
            self.set_parent(zr, y);
            let zp = self.nodes[z].parent;
            if z == self.nodes[zp].left {
                self.set_left(zp, y);
            } else {
                self.set_right(zp, y);
            }
        } else {
            if !self.nodes[y].red {
                self.rb_delete_fix_up(x);
            }
        }
    }

    fn rb_delete_fix_up(&mut self, mut x: usize) {
        let root = self.nodes[ROOT].left;
        while !self.nodes[x].red && root != x {
            if x == self.nodes[self.nodes[x].parent].left {
                let mut w = self.nodes[self.nodes[x].parent].right;
                let px = self.nodes[x].parent;
                if self.nodes[w].red {
                    self.nodes[w].red = false;
                    self.nodes[px].red = true;
                    self.left_rotate(px);
                    w = self.nodes[px].right;
                }
                if !self.nodes[self.nodes[w].right].red && !self.nodes[self.nodes[w].left].red {
                    self.nodes[w].red = true;
                    x = self.nodes[x].parent;
                } else {
                    if !self.nodes[self.nodes[w].right].red {
                        let wr = self.nodes[w].right;
                        self.nodes[wr].red = false;
                        self.nodes[w].red = true;
                        let pw = w;
                        self.right_rotate(pw);
                        w = self.nodes[px].right;
                    }
                    let wp = self.nodes[w].parent;
                    self.nodes[w].red = self.nodes[wp].red;
                    self.nodes[wp].red = false;
                    let wr = self.nodes[w].right;
                    self.nodes[wr].red = false;
                    self.left_rotate(px);
                    x = root;
                }
            } else {
                let mut w = self.nodes[self.nodes[x].parent].left;
                let px = self.nodes[x].parent;
                if self.nodes[w].red {
                    self.nodes[w].red = false;
                    self.nodes[px].red = true;
                    self.right_rotate(px);
                    w = self.nodes[px].left;
                }
                let wr = self.nodes[w].right;
                let wl = self.nodes[w].left;
                if !self.nodes[wr].red && !self.nodes[wl].red {
                    self.nodes[w].red = true;
                    x = self.nodes[x].parent;
                } else {
                    if !self.nodes[wl].red {
                        self.nodes[wr].red = false;
                        self.nodes[w].red = true;
                        let pw = w;
                        self.left_rotate(pw);
                        w = self.nodes[px].left;
                    }
                    self.nodes[w].red = self.nodes[px].red;
                    self.nodes[px].red = false;
                    let wl2 = self.nodes[w].left;
                    self.nodes[wl2].red = false;
                    self.right_rotate(px);
                    x = root;
                }
            }
        }
        self.nodes[x].red = false;
    }
}

/// `comp_scan_points`' order: x, then node.  The coords are finite so
/// `total_cmp` is the numeric order.
#[allow(dead_code)]
fn key_gt(a: Key, b: Key) -> bool {
    a > b
}

#[allow(dead_code)]
fn key_lt(a: Key, b: Key) -> bool {
    a < b
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The model: a sorted Vec — the order/presence invariants over the
    /// random operation streams must match the tree.
    fn model_check(ops: &[(u8, Key)])
    where
        Key: Ord,
    {
        let mut tree = RbTree::new();
        let mut model: Vec<Key> = Vec::new();
        let walk = |nodes: &[Node]| -> Vec<Key> {
            let mut w: Vec<Key> = Vec::new();
            let mut st: Vec<usize> = Vec::new();
            let mut cur = nodes[ROOT].left;
            while cur != NIL || !st.is_empty() {
                while cur != NIL {
                    st.push(cur);
                    cur = nodes[cur].left;
                }
                let n = st.pop().unwrap();
                w.push(nodes[n].key);
                cur = nodes[n].right;
            }
            w
        };
        for (opi, (op, key)) in ops.iter().enumerate() {
            match op {
                0 => {
                    // insert if absent (the C's insert = the no-dup walk;
                    // a duplicate insert would corrupt — the consumer
                    // never duplicates: (x, node) is unique per entry)
                    if model.binary_search(key).is_err() {
                        tree.insert(*key);
                        let pos = model.binary_search(key).unwrap_err();
                        model.insert(pos, *key);
                    }
                }
                1 => {
                    // delete if present
                    if let Ok(pos) = model.binary_search(key) {
                        model.remove(pos);
                    }
                    if let Some(idx) = tree.exact_query(*key) {
                        tree.delete(idx);
                    }
                }
                _ => unreachable!(),
            }
            let walked = walk(&tree.nodes);
            if walked != model {
                panic!(
                    "op #{opi} {op:?} {key:?}: the in-order walk diverges\n  model  {:?}\n  tree   {:?}",
                    model, walked
                );
            }
        }
        assert_eq!(model, walk(&tree.nodes), "the final walk diverges");

        // the red-black invariants: no red root, no red-red edge
        let rootl = tree.nodes[ROOT].left;
        assert!(!tree.nodes[rootl].red, "the root is red");
        let mut stack = vec![(rootl, false)];
        while let Some((n, parent_red)) = stack.pop() {
            if n == NIL {
                continue;
            }
            let red = tree.nodes[n].red;
            assert!(!(red && parent_red), "red-red at {}", n);
            stack.push((tree.nodes[n].left, red));
            stack.push((tree.nodes[n].right, red));
        }
    }

    fn key(i: usize) -> Key {
        let x = ((i as f64 * 0.618_033_988_749_894_9).fract() - 0.5) * 20.0;
        Key::new(x, i)
    }

    #[test]
    fn insert_then_delete_random_stream() {
        // a deterministic pseudo-random op stream over 60 keys
        let mut ops: Vec<(u8, Key)> = Vec::new();
        let mut state = 12345u64;
        let mut next = 0usize;
        for _ in 0..400 {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let op = ((state >> 33) % 2) as u8;
            next = (next + ((state >> 30) % 7 + 1) as usize) % 60;
            ops.push((op, key(next)));
        }
        model_check(&ops);
    }

    #[test]
    fn insert_only_ascending()
    where
        Key: Ord,
    {
        let ops: Vec<(u8, Key)> = (0..50).map(|i| (0u8, Key::new(i as f64, i))).collect();
        model_check(&ops);
    }

    #[test]
    fn delete_everything_inserted() {
        let mut tree = RbTree::new();
        let mut model: Vec<Key> = Vec::new();
        for i in 0..40usize {
            let k = Key::new(i as f64 * 1.5, i);
            tree.insert(k);
            model.push(k);
        }
        for (i, k) in model.iter().enumerate() {
            let idx = tree.exact_query(*k).expect("inserted key queryable");
            tree.delete(idx);
            assert!(tree.exact_query(*k).is_none(), "key {i} still queryable");
        }
        assert_eq!(tree.nodes[ROOT].left, NIL);
    }
}
