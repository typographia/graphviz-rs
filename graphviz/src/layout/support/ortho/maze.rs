//! `lib/ortho/maze.c` + its three support files (`sgraph.c`, `rawgraph.c`,
use super::partition::{self, Pt};
use crate::common::iter::IteratorExt as _;
use crate::common::rng::Lcg48;
pub(crate) trait OsetKey {
    type Key: Clone;
    fn oset_key(&self) -> Self::Key;
    fn arena_ix(&self) -> usize;
}
pub(crate) struct Oset<T: OsetKey> {
    pub(crate) nodes: Vec<Onode<T>>,
    pub(crate) root: usize,
    l_last: usize,
    r_last: usize,
    found: usize,
}
pub(crate) const NIL: usize = usize::MAX;
pub(crate) struct Onode<T> {
    pub(crate) left: usize,
    pub(crate) right: usize,
    pub(crate) item: Option<T>,
}
impl<T: OsetKey> Default for Oset<T> {
    fn default() -> Self {
        Oset {
            nodes: vec![
                Onode {
                    left: NIL,
                    right: NIL,
                    item: None,
                },
                Onode {
                    left: NIL,
                    right: NIL,
                    item: None,
                },
            ],
            root: NIL,
            l_last: 0,
            r_last: 0,
            found: NIL,
        }
    }
}
impl<T: OsetKey> Oset<T> {
    pub(crate) fn insert(
        &mut self,
        item: T,
        cmp: &dyn Fn(&T::Key, &T::Key) -> i32,
    ) -> Result<(), T> {
        let new_ix = self.alloc(item);
        let key = self.nodes[new_ix].item.as_ref().expect("fresh").oset_key();
        if self.search(&key, cmp).is_some() {
            let found = self.found;
            self.reassemble(found);
            return Err(self.take(new_ix).expect("just allocated"));
        }
        self.reassemble(new_ix);
        Ok(())
    }
    pub(crate) fn match_(
        &mut self,
        key: &T::Key,
        cmp: &dyn Fn(&T::Key, &T::Key) -> i32,
    ) -> Option<usize> {
        if self.search(key, cmp).is_none() {
            self.nodes[self.r_last].left = NIL;
            self.nodes[self.l_last].right = NIL;
            let mut r = self.r_last;
            while self.nodes[r].left != NIL {
                r = self.nodes[r].left;
            }
            self.nodes[r].left = self.nodes[0].right;
            self.root = self.nodes[0].left;
            return None;
        }
        let found = self.found;
        self.reassemble(found);
        Some(self.nodes[found].item.as_ref().expect("set").arena_ix())
    }
    pub(crate) fn flatten(&mut self) {
        if self.root == NIL {
            return;
        }
        let mut order = Vec::new();
        let mut stack: Vec<usize> = Vec::new();
        let mut cur = self.root;
        while cur != NIL || !stack.is_empty() {
            while cur != NIL {
                stack.push(cur);
                cur = self.nodes[cur].left;
            }
            let ix = stack.pop().expect("non-empty");
            order.push(ix);
            cur = self.nodes[ix].right;
        }
        for w in order.windows(2) {
            self.nodes[w[0]].left = NIL;
            self.nodes[w[0]].right = w[1];
        }
        let last = *order.last().expect("non-empty");
        self.nodes[last].left = NIL;
        self.nodes[last].right = NIL;
        self.root = order[0];
    }
    pub(crate) fn spine(&self) -> Vec<usize> {
        let mut out = Vec::new();
        let mut cur = self.root;
        while cur != NIL {
            out.push(self.nodes[cur].item.as_ref().expect("set").arena_ix());
            cur = self.nodes[cur].right;
        }
        out
    }
    fn alloc(&mut self, item: T) -> usize {
        self.nodes.push(Onode {
            left: NIL,
            right: NIL,
            item: Some(item),
        });
        self.nodes.len() - 1
    }
    fn take(&mut self, ix: usize) -> Option<T> {
        self.nodes[ix].item.take()
    }
    fn search(&mut self, key: &T::Key, cmp: &dyn Fn(&T::Key, &T::Key) -> i32) -> Option<usize> {
        let mut root = self.root;
        if root == NIL {
            self.l_last = 0;
            self.r_last = 0;
            self.found = NIL;
            return None;
        }
        let (mut l, mut r) = (0usize, 0usize);
        let mut found = None;
        loop {
            let c = {
                let node_key = self.nodes[root].item.as_ref().expect("set").oset_key();
                cmp(key, &node_key)
            };
            if c == 0 {
                found = Some(root);
                break;
            } else if c < 0 {
                let t = self.nodes[root].left;
                if t == NIL {
                    self.nodes[r].left = root;
                    r = root;
                    break;
                }
                let c2 = {
                    let node_key = self.nodes[t].item.as_ref().expect("set").oset_key();
                    cmp(key, &node_key)
                };
                if c2 < 0 {
                    let tr = self.nodes[t].right;
                    self.nodes[root].left = tr;
                    self.nodes[t].right = root;
                    self.nodes[r].left = t;
                    r = t;
                    root = self.nodes[t].left;
                    if root == NIL {
                        break;
                    }
                } else if c2 == 0 {
                    self.nodes[r].left = root;
                    r = root;
                    found = Some(t);
                    break;
                } else {
                    self.nodes[l].right = t;
                    l = t;
                    self.nodes[r].left = root;
                    r = root;
                    root = self.nodes[t].right;
                    if root == NIL {
                        break;
                    }
                }
            } else {
                let t = self.nodes[root].right;
                if t == NIL {
                    self.nodes[l].right = root;
                    l = root;
                    break;
                }
                let c2 = {
                    let node_key = self.nodes[t].item.as_ref().expect("set").oset_key();
                    cmp(key, &node_key)
                };
                if c2 > 0 {
                    let tl = self.nodes[t].left;
                    self.nodes[root].right = tl;
                    self.nodes[t].left = root;
                    self.nodes[l].right = t;
                    l = t;
                    root = self.nodes[t].right;
                    if root == NIL {
                        break;
                    }
                } else if c2 == 0 {
                    self.nodes[l].right = root;
                    l = root;
                    found = Some(t);
                    break;
                } else {
                    self.nodes[r].left = t;
                    r = t;
                    self.nodes[l].right = root;
                    l = root;
                    root = self.nodes[t].left;
                    if root == NIL {
                        break;
                    }
                }
            }
        }
        self.l_last = l;
        self.r_last = r;
        self.found = found.unwrap_or(NIL);
        found
    }
    fn reassemble(&mut self, root: usize) {
        let (l, r) = (self.l_last, self.r_last);
        let rl = self.nodes[root].left;
        let rr = self.nodes[root].right;
        self.nodes[l].right = rl;
        self.nodes[r].left = rr;
        let left_head = self.nodes[0].right;
        let right_head = self.nodes[0].left;
        self.nodes[root].left = left_head;
        self.nodes[root].right = right_head;
        self.root = root;
    }
}
#[derive(Clone, Debug, Default)]
pub(crate) struct Snode {
    pub n_val: i32,
    pub n_idx: usize,
    pub n_dad: Option<usize>,
    pub n_edge: Option<usize>,
    pub n_adj: usize,
    pub save_n_adj: usize,
    pub cells: [Option<usize>; 2],
    pub adj_edge_list: Vec<usize>,
    pub index: usize,
    pub is_vert: bool,
}
#[derive(Clone, Debug, Default)]
pub(crate) struct Sedge {
    pub weight: f64,
    pub cnt: i32,
    pub v1: usize,
    pub v2: usize,
}
#[derive(Debug, Default)]
pub(crate) struct Sgraph {
    pub nodes: Vec<Snode>,
    pub edges: Vec<Sedge>,
    pub(crate) live_nodes: usize,
    pub(crate) nedges: usize,
    save_nnodes: usize,
    save_nedges: usize,
}
impl Sgraph {
    pub(crate) fn nnodes(&self) -> usize {
        self.live_nodes
    }
    pub(crate) fn nodes_mut(&mut self) -> &mut [Snode] {
        &mut self.nodes
    }
}
pub(crate) fn create_sgraph(nnodes: usize) -> Sgraph {
    Sgraph {
        nodes: vec![Snode::default(); nnodes],
        edges: Vec::new(),
        live_nodes: 0,
        nedges: 0,
        save_nnodes: 0,
        save_nedges: 0,
    }
}
pub(crate) fn create_snode(g: &mut Sgraph) -> usize {
    let ix = g.live_nodes;
    g.nodes[ix].index = ix;
    g.live_nodes += 1;
    ix
}
fn add_edge_to_node(g: &mut Sgraph, v: usize, idx: usize) {
    let y = g.nodes[v].n_adj;
    adj_set(g, v, y, idx);
    g.nodes[v].n_adj += 1;
}
pub(crate) fn adj_set(g: &mut Sgraph, v: usize, y: usize, val: usize) {
    let cap = g.nodes[v].adj_edge_list.len();
    if y < cap {
        g.nodes[v].adj_edge_list[y] = val;
    } else if let Some(next) = g.nodes.get_mut(v + 1) {
        let off = y - cap;
        if off < next.adj_edge_list.len() {
            next.adj_edge_list[off] = val;
        }
    }
}
pub(crate) fn adj_get(g: &Sgraph, v: usize, y: usize) -> usize {
    let cap = g.nodes[v].adj_edge_list.len();
    if y < cap {
        g.nodes[v].adj_edge_list[y]
    } else {
        g.nodes
            .get(v + 1)
            .and_then(|n| n.adj_edge_list.get(y - cap))
            .copied()
            .unwrap_or(0)
    }
}
pub(crate) fn create_sedge(g: &mut Sgraph, v1: usize, v2: usize, wt: f64) -> usize {
    let idx = g.nedges;
    g.nedges += 1;
    if idx >= g.edges.len() {
        g.edges.resize(idx + 1, Sedge::default());
    }
    let (i1, i2) = (g.nodes[v1].index, g.nodes[v2].index);
    g.edges[idx] = Sedge {
        v1: i1,
        v2: i2,
        weight: wt,
        cnt: 0,
    };
    add_edge_to_node(g, v1, idx);
    add_edge_to_node(g, v2, idx);
    idx
}
pub(crate) fn gsave(g: &mut Sgraph) {
    g.save_nnodes = g.live_nodes;
    g.save_nedges = g.nedges;
    for np in g.nodes.iter_mut().take(g.save_nnodes) {
        np.save_n_adj = np.n_adj;
    }
}
pub(crate) fn reset(g: &mut Sgraph) {
    let (nn, ne) = (g.save_nnodes, g.save_nedges);
    g.live_nodes = nn;
    g.nedges = ne;
    for (i, np) in g.nodes.iter_mut().enumerate() {
        if i < nn {
            np.n_adj = np.save_n_adj;
        } else if i < nn + 2 {
            np.n_adj = 0;
        }
    }
}
pub(crate) fn init_sedges(g: &mut Sgraph, maxdeg: usize) {
    let nn = g.live_nodes;
    g.edges = vec![Sedge::default(); 3 * nn + maxdeg];
    g.nedges = 0;
    for (i, np) in g.nodes.iter_mut().enumerate() {
        let cap = if i < nn { 6 } else { maxdeg };
        np.adj_edge_list = vec![0; cap];
        np.n_adj = 0;
    }
}
pub(crate) struct Pq {
    pq: Vec<usize>,
    cnt: usize,
    size: usize,
}
pub(crate) fn pq_gen(sz: usize) -> Pq {
    Pq {
        pq: vec![NIL; sz + 1],
        cnt: 0,
        size: sz,
    }
}
impl Pq {
    pub(crate) fn init(&mut self) {
        self.cnt = 0;
    }
    pub(crate) fn insert(&mut self, np: usize, nodes: &mut [Snode]) -> Result<(), ()> {
        if self.cnt == self.size {
            crate::common::err_stderr("Heap overflow\n");
            return Err(());
        }
        self.cnt += 1;
        self.pq[self.cnt] = np;
        self.upheap(self.cnt, nodes);
        Ok(())
    }
    fn upheap(&mut self, mut k: usize, nodes: &mut [Snode]) {
        let x = self.pq[k];
        let v = nodes[x].n_val;
        let mut next = k / 2;
        while next > 0 && nodes[self.pq[next]].n_val < v {
            self.pq[k] = self.pq[next];
            nodes[self.pq[k]].n_idx = k;
            k = next;
            next /= 2;
        }
        self.pq[k] = x;
        nodes[x].n_idx = k;
    }
    fn downheap(&mut self, mut k: usize, nodes: &mut [Snode]) {
        let x = self.pq[k];
        let v = nodes[x].n_val;
        let lim = self.cnt / 2;
        while k <= lim {
            let mut j = k + k;
            if j < self.cnt && nodes[self.pq[j]].n_val < nodes[self.pq[j + 1]].n_val {
                j += 1;
            }
            if v >= nodes[self.pq[j]].n_val {
                break;
            }
            self.pq[k] = self.pq[j];
            nodes[self.pq[k]].n_idx = k;
            k = j;
        }
        self.pq[k] = x;
        nodes[x].n_idx = k;
    }
    pub(crate) fn remove(&mut self, nodes: &mut [Snode]) -> Option<usize> {
        if self.cnt != 0 {
            let n = self.pq[1];
            self.pq[1] = self.pq[self.cnt];
            self.cnt -= 1;
            if self.cnt != 0 {
                self.downheap(1, nodes);
            }
            return Some(n);
        }
        None
    }
    pub(crate) fn pq_update(&mut self, n: usize, d: i32, nodes: &mut [Snode]) {
        nodes[n].n_val = d;
        let k = nodes[n].n_idx;
        self.upheap(k, nodes);
    }
}
const UNSCANNED: i32 = 0;
const SCANNING: i32 = 1;
const SCANNED: i32 = 2;
pub(crate) struct RawGraph {
    colors: Vec<i32>,
    topsort_order: Vec<usize>,
    adj_list: Vec<Vec<usize>>,
}
pub(crate) fn make_graph(n: usize) -> RawGraph {
    RawGraph {
        colors: vec![UNSCANNED; n],
        topsort_order: vec![0; n],
        adj_list: vec![Vec::new(); n],
    }
}
impl RawGraph {
    pub(crate) fn insert_edge(&mut self, v1: usize, v2: usize) {
        if !self.edge_exists(v1, v2) {
            self.adj_list[v1].push(v2);
        }
    }
    pub(crate) fn remove_redge(&mut self, v1: usize, v2: usize) {
        self.adj_list[v1].retain(|&x| x != v2);
        self.adj_list[v2].retain(|&x| x != v1);
    }
    pub(crate) fn edge_exists(&self, v1: usize, v2: usize) -> bool {
        self.adj_list[v1].contains(&v2)
    }
    pub(crate) fn top_sort(&mut self) {
        let n = self.colors.len();
        if n == 0 {
            return;
        }
        if n == 1 {
            self.topsort_order[0] = 0;
            return;
        }
        let mut sp: Vec<usize> = Vec::with_capacity(n);
        for i in 0..n {
            if self.colors[i] == UNSCANNED {
                self.dfs_visit(i, &mut sp);
            }
        }
        let mut count = 0usize;
        while let Some(v) = sp.pop() {
            self.topsort_order[v] = count;
            count += 1;
        }
    }
    fn dfs_visit(&mut self, v: usize, sp: &mut Vec<usize>) {
        self.colors[v] = SCANNING;
        let adj = self.adj_list[v].clone();
        for id in adj {
            if self.colors[id] == UNSCANNED {
                self.dfs_visit(id, sp);
            }
        }
        self.colors[v] = SCANNED;
        sp.push(v);
    }
    pub(crate) fn order(&self, v: usize) -> usize {
        self.topsort_order[v]
    }
}
pub(crate) const M_RIGHT: usize = 0;
pub(crate) const M_TOP: usize = 1;
pub(crate) const M_LEFT: usize = 2;
pub(crate) const M_BOTTOM: usize = 3;
pub(crate) const MZ_ISNODE: i32 = 1;
const MZ_VSCAN: i32 = 2;
const MZ_HSCAN: i32 = 4;
const MZ_SMALLV: i32 = 8;
const MZ_SMALLH: i32 = 16;
#[derive(Clone, Debug, Default)]
pub(crate) struct Cell {
    pub flags: i32,
    pub nedges: usize,
    pub edges: Vec<usize>,
    pub sides: Vec<Option<usize>>,
    pub bb: ((f64, f64), (f64, f64)),
}
pub(crate) struct Channel {
    pub cp: usize,
    pub p: (f64, f64),
    pub seg_list: Vec<usize>,
    pub g: Option<RawGraph>,
}
pub(crate) struct ChanItem {
    #[allow(
        dead_code,
        reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs"
    )]
    pub v: f64,
    pub chans: ChanSet,
}
pub(crate) struct ChanSet {
    pub arena: Vec<Channel>,
    tree: Oset<ChanLeaf>,
}
#[derive(Clone)]
struct ChanLeaf {
    key: (f64, f64),
    ix: usize,
}
impl OsetKey for ChanLeaf {
    type Key = (f64, f64);
    fn oset_key(&self) -> Self::Key {
        self.key
    }
    fn arena_ix(&self) -> usize {
        self.ix
    }
}
pub(crate) fn chancmpid(a: (f64, f64), b: (f64, f64)) -> i32 {
    if a.0 > b.0 {
        if a.1 <= b.1 {
            return 0;
        }
        return 1;
    }
    if a.0 < b.0 {
        if a.1 >= b.1 {
            return 0;
        }
        return -1;
    }
    0
}
impl ChanSet {
    fn new() -> Self {
        ChanSet {
            arena: Vec::new(),
            tree: Oset::default(),
        }
    }
    pub(crate) fn insert(&mut self, chan: Channel) {
        let key = chan.p;
        let ix = self.arena.len();
        self.arena.push(chan);
        let cmp = |a: &(f64, f64), b: &(f64, f64)| chancmpid(*a, *b);
        if self.tree.insert(ChanLeaf { key, ix }, &cmp).is_err() {
            self.arena.pop();
        }
    }
    pub(crate) fn match_(&mut self, key: (f64, f64)) -> Option<usize> {
        let cmp = |a: &(f64, f64), b: &(f64, f64)| chancmpid(*a, *b);
        self.tree.match_(&key, &cmp)
    }
}
pub(crate) struct ChanDict {
    pub arena: Vec<ChanItem>,
    tree: Oset<ItemLeaf>,
}
#[derive(Clone)]
struct ItemLeaf {
    key: f64,
    ix: usize,
}
impl OsetKey for ItemLeaf {
    type Key = f64;
    fn oset_key(&self) -> Self::Key {
        self.key
    }
    fn arena_ix(&self) -> usize {
        self.ix
    }
}
fn dcmpid(a: f64, b: f64) -> i32 {
    if a < b {
        -1
    } else if a > b {
        1
    } else {
        0
    }
}
impl ChanDict {
    pub(crate) fn new() -> Self {
        ChanDict {
            arena: Vec::new(),
            tree: Oset::default(),
        }
    }
    pub(crate) fn add_chan(&mut self, chan: Channel, j: f64) {
        let cmp = |a: &f64, b: &f64| dcmpid(*a, *b);
        let item_ix = match self.tree.match_(&j, &cmp) {
            Some(item_ix) => item_ix,
            None => {
                let ix = self.arena.len();
                self.arena.push(ChanItem {
                    v: j,
                    chans: ChanSet::new(),
                });
                let _ = self.tree.insert(ItemLeaf { key: j, ix }, &cmp);
                ix
            }
        };
        self.arena[item_ix].chans.insert(chan);
    }
    pub(crate) fn flatten(&mut self) -> Vec<usize> {
        self.tree.flatten();
        self.tree.spine()
    }
    pub(crate) fn search(
        &mut self,
        coord: f64,
        p: (f64, f64),
    ) -> Result<(usize, usize), &'static str> {
        let cmp = |a: &f64, b: &f64| dcmpid(*a, *b);
        let Some(item_ix) = self.tree.match_(&coord, &cmp) else {
            return Err("chani");
        };
        match self.arena[item_ix].chans.match_(p) {
            Some(ci) => Ok((item_ix, ci)),
            None => Err("cp"),
        }
    }
    pub(crate) fn tree_root(&self) -> usize {
        self.tree.root
    }
    pub(crate) fn tree_next(&self, node: usize) -> usize {
        self.tree.nodes[node].right
    }
    pub(crate) fn tree_item_of(&self, node: usize) -> usize {
        self.tree.nodes[node].item.as_ref().expect("set").arena_ix()
    }
    pub(crate) fn flatten_item(&mut self, item_ix: usize) {
        self.arena[item_ix].chans.tree.flatten();
    }
    pub(crate) fn item_tree_root(&self, item_ix: usize) -> usize {
        self.arena[item_ix].chans.tree.root
    }
    pub(crate) fn item_tree_next(&self, item_ix: usize, node: usize) -> usize {
        self.arena[item_ix].chans.tree.nodes[node].right
    }
    pub(crate) fn item_channel_of(&self, item_ix: usize, node: usize) -> usize {
        self.arena[item_ix].chans.tree.nodes[node]
            .item
            .as_ref()
            .expect("set")
            .arena_ix()
    }
}
pub(crate) struct Maze {
    pub cells: Vec<Cell>,
    pub gcells: Vec<Cell>,
    pub sg: Sgraph,
    pub hchans: ChanDict,
    pub vchans: ChanDict,
}
impl Maze {
    pub(crate) fn cell(&self, ix: usize) -> &Cell {
        if ix < self.cells.len() {
            &self.cells[ix]
        } else {
            &self.gcells[ix - self.cells.len()]
        }
    }
    pub(crate) fn cell_mut(&mut self, ix: usize) -> &mut Cell {
        let n = self.cells.len();
        if ix < n {
            &mut self.cells[ix]
        } else {
            &mut self.gcells[ix - n]
        }
    }
    pub(crate) fn is_node(&self, ix: usize) -> bool {
        self.cell(ix).flags & MZ_ISNODE != 0
    }
    pub(crate) fn is_hscan(&self, ix: usize) -> bool {
        self.cell(ix).flags & MZ_HSCAN != 0
    }
    pub(crate) fn is_vscan(&self, ix: usize) -> bool {
        self.cell(ix).flags & MZ_VSCAN != 0
    }
    pub(crate) fn set_hscan(&mut self, ix: usize) {
        self.cell_mut(ix).flags |= MZ_HSCAN;
    }
    pub(crate) fn set_vscan(&mut self, ix: usize) {
        self.cell_mut(ix).flags |= MZ_VSCAN;
    }
}
pub(crate) fn update_wts_ref(sg: &mut Sgraph, cp: &Cell, ep: Option<usize>) {
    let chan = |w: f64| (w - 3.0) / 2.0;
    let cp_bb = cp.bb;
    let is_bend =
        |g: &Sgraph, e: usize| g.nodes[g.edges[e].v1].is_vert != g.nodes[g.edges[e].v2].is_vert;
    let horz = |g: &Sgraph, e: usize| g.nodes[g.edges[e].v1].is_vert;
    let hsz = chan(cp_bb.1.1 - cp_bb.0.1);
    let vsz = chan(cp_bb.1.0 - cp_bb.0.0);
    let minsz = hsz.min(vsz);
    let ep_is_bend = ep.is_some_and(|e| is_bend(sg, e));
    let (nedges, edges) = (cp.nedges, cp.edges.clone());
    let mut i = 0usize;
    while i < nedges {
        let e = edges[i];
        if !is_bend(sg, e) {
            break;
        }
        update_wt(sg, e, minsz);
        i += 1;
    }
    while i < nedges {
        let e = edges[i];
        if ep_is_bend || Some(e) == ep {
            let w = if horz(sg, e) { hsz } else { vsz };
            update_wt(sg, e, w);
        }
        i += 1;
    }
}
fn update_wt(g: &mut Sgraph, e: usize, sz: f64) {
    const BIG: f64 = 16384.0;
    g.edges[e].cnt += 1;
    if g.edges[e].cnt as f64 > sz {
        g.edges[e].cnt = 0;
        g.edges[e].weight += BIG;
    }
}
fn mark_small(mz: &mut Maze, sg: &Sgraph, cp_ix: usize) {
    let chan = |w: f64| (w - 3.0) / 2.0;
    let is_small = |v: f64| chan(v) < 2.0;
    let (cp_bb, cp_sides0) = {
        let cp = mz.cell(cp_ix);
        (cp.bb, cp.sides.clone())
    };
    if is_small(cp_bb.1.1 - cp_bb.0.1) {
        for onp_ix in cp_sides0.clone().into_iter().flatten() {
            if !sg.nodes[onp_ix].is_vert {
                continue;
            }
            let onp_cells = sg.nodes[onp_ix].cells;
            if onp_cells[0] == Some(cp_ix) {
                if let Some(mut ocp) = onp_cells[1] {
                    mz.cell_mut(ocp).flags |= MZ_SMALLV;
                    let mut onp = mz.cell(ocp).sides.get(M_RIGHT).copied().flatten();
                    while let Some(on) = onp {
                        if mz.is_node_cell_of_snode(&sg.nodes[on], 1) {
                            break;
                        }
                        ocp = sg.nodes[on].cells[1].expect("cells[1]");
                        mz.cell_mut(ocp).flags |= MZ_SMALLV;
                        onp = mz.cell(ocp).sides.get(M_RIGHT).copied().flatten();
                    }
                }
            } else {
                if let Some(mut ocp) = onp_cells[0] {
                    mz.cell_mut(ocp).flags |= MZ_SMALLV;
                    let mut onp = mz.cell(ocp).sides.get(M_LEFT).copied().flatten();
                    while let Some(on) = onp {
                        if mz.is_node_cell_of_snode(&sg.nodes[on], 0) {
                            break;
                        }
                        ocp = sg.nodes[on].cells[0].expect("cells[0]");
                        mz.cell_mut(ocp).flags |= MZ_SMALLV;
                        onp = mz.cell(ocp).sides.get(M_LEFT).copied().flatten();
                    }
                }
            }
        }
    }
    if is_small(cp_bb.1.0 - cp_bb.0.0) {
        for onp_ix in cp_sides0.into_iter().flatten() {
            if sg.nodes[onp_ix].is_vert {
                continue;
            }
            let onp_cells = sg.nodes[onp_ix].cells;
            if onp_cells[0] == Some(cp_ix) {
                if let Some(mut ocp) = onp_cells[1] {
                    mz.cell_mut(ocp).flags |= MZ_SMALLH;
                    let mut onp = mz.cell(ocp).sides.get(M_TOP).copied().flatten();
                    while let Some(on) = onp {
                        if mz.is_node_cell_of_snode(&sg.nodes[on], 1) {
                            break;
                        }
                        ocp = sg.nodes[on].cells[1].expect("cells[1]");
                        mz.cell_mut(ocp).flags |= MZ_SMALLH;
                        onp = mz.cell(ocp).sides.get(M_TOP).copied().flatten();
                    }
                }
            } else {
                if let Some(mut ocp) = onp_cells[0] {
                    mz.cell_mut(ocp).flags |= MZ_SMALLH;
                    let mut onp = mz.cell(ocp).sides.get(M_BOTTOM).copied().flatten();
                    while let Some(on) = onp {
                        if mz.is_node_cell_of_snode(&sg.nodes[on], 0) {
                            break;
                        }
                        ocp = sg.nodes[on].cells[0].expect("cells[0]");
                        mz.cell_mut(ocp).flags |= MZ_SMALLH;
                        onp = mz.cell(ocp).sides.get(M_BOTTOM).copied().flatten();
                    }
                }
            }
        }
    }
}
impl Maze {
    fn is_node_cell_of_snode(&self, node: &Snode, k: usize) -> bool {
        match node.cells[k] {
            Some(ix) => self.is_node(ix),
            None => false,
        }
    }
}
struct PointDict {
    vert: bool,
    entries: Vec<(Pt, usize)>,
}
impl PointDict {
    fn new(vert: bool) -> Self {
        PointDict {
            vert,
            entries: Vec::new(),
        }
    }
    fn cmp(&self, a: Pt, b: Pt) -> std::cmp::Ordering {
        let dfp = |f1: f64, f2: f64| -> std::cmp::Ordering {
            let d = f1 - f2;
            if d < -partition::C_EPS {
                std::cmp::Ordering::Less
            } else if d > partition::C_EPS {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        };
        let ((first, second), (bfirst, bsecond)) = if self.vert {
            ((a.0, a.1), (b.0, b.1))
        } else {
            ((a.1, a.0), (b.1, b.0))
        };
        let d = dfp(first, bfirst);
        if d != std::cmp::Ordering::Equal {
            return d;
        }
        dfp(second, bsecond)
    }
    fn get(&self, p: Pt) -> Option<usize> {
        self.entries
            .binary_search_by(|(q, _)| self.cmp(*q, p))
            .ok()
            .map(|at| self.entries[at].1)
    }
    fn insert(&mut self, p: Pt, np: usize) {
        match self.entries.binary_search_by(|(q, _)| self.cmp(*q, p)) {
            Ok(_) => {}
            Err(at) => self.entries.insert(at, (p, np)),
        }
    }
    fn scan(&self, from: Pt, limit: impl Fn(&Pt) -> bool) -> Vec<usize> {
        let mut out = Vec::new();
        let Ok(mut at) = self.entries.binary_search_by(|(q, _)| self.cmp(*q, from)) else {
            return out;
        };
        while at < self.entries.len() {
            let (p, np) = self.entries[at];
            if !limit(&p) {
                break;
            }
            out.push(np);
            at += 1;
        }
        out
    }
}
fn find_svert(g: &mut Sgraph, dict: &mut PointDict, p: Pt, is_vert: bool) -> usize {
    if let Some(np) = dict.get(p) {
        return np;
    }
    let np = create_snode(g);
    g.nodes[np].is_vert = is_vert;
    dict.insert(p, np);
    np
}
fn mk_maze_graph(mp: &mut Maze, bb: ((f64, f64), (f64, f64))) {
    let ncells = mp.cells.len();
    let ngcells = mp.gcells.len();
    let bound = 4 * ncells;
    let mut sg = create_sgraph(bound + 2);
    let mut vdict = PointDict::new(true);
    let mut hdict = PointDict::new(false);
    for i in 0..ncells {
        let cp_bb = mp.cells[i].bb;
        let mut sides: [Option<usize>; 4] = [None, None, None, None];
        if cp_bb.1.0 < bb.1.0 {
            let pt = (cp_bb.1.0, cp_bb.0.1);
            let np = find_svert(&mut sg, &mut vdict, pt, true);
            sg.nodes[np].cells[0] = Some(i);
            sides[M_RIGHT] = Some(np);
        }
        if cp_bb.1.1 < bb.1.1 {
            let pt = (cp_bb.0.0, cp_bb.1.1);
            let np = find_svert(&mut sg, &mut hdict, pt, false);
            sg.nodes[np].cells[0] = Some(i);
            sides[M_TOP] = Some(np);
        }
        if cp_bb.0.0 > bb.0.0 {
            let np = find_svert(&mut sg, &mut vdict, cp_bb.0, true);
            sg.nodes[np].cells[1] = Some(i);
            sides[M_LEFT] = Some(np);
        }
        if cp_bb.0.1 > bb.0.1 {
            let np = find_svert(&mut sg, &mut hdict, cp_bb.0, false);
            sg.nodes[np].cells[1] = Some(i);
            sides[M_BOTTOM] = Some(np);
        }
        mp.cells[i].sides = sides.into_iter().collect_vec();
    }
    let mut maxdeg = 0usize;
    for i in 0..ngcells {
        let gix = ncells + i;
        let cp_bb = mp.gcells[i].bb;
        let mut cp_sides: Vec<Option<usize>> = Vec::new();
        let pt = cp_bb.0;
        for np in hdict.scan(pt, |p| p.0 < cp_bb.1.0) {
            cp_sides.push(Some(np));
            sg.nodes[np].cells[1] = Some(gix);
        }
        for np in vdict.scan(pt, |p| p.1 < cp_bb.1.1) {
            cp_sides.push(Some(np));
            sg.nodes[np].cells[1] = Some(gix);
        }
        let pt = (cp_bb.0.0, cp_bb.1.1);
        for np in hdict.scan(pt, |p| p.0 < cp_bb.1.0) {
            cp_sides.push(Some(np));
            sg.nodes[np].cells[0] = Some(gix);
        }
        let pt = (cp_bb.1.0, cp_bb.0.1);
        for np in vdict.scan(pt, |p| p.1 < cp_bb.1.1) {
            cp_sides.push(Some(np));
            sg.nodes[np].cells[0] = Some(gix);
        }
        if cp_sides.len() > maxdeg {
            maxdeg = cp_sides.len();
        }
        mp.gcells[i].sides = cp_sides;
    }
    for i in 0..ngcells {
        let sg_ref = &sg;
        mark_small(mp, sg_ref, ncells + i);
    }
    let d0 = sg.live_nodes;
    sg.nodes[d0].index = d0;
    sg.nodes[d0 + 1].index = d0 + 1;
    init_sedges(&mut sg, maxdeg);
    for i in 0..ncells {
        create_sedges(&mut sg, mp, i);
    }
    gsave(&mut sg);
    mp.sg = sg;
}
fn create_sedges(g: &mut Sgraph, mp: &mut Maze, cp_ix: usize) {
    const DELTA: f64 = 1.0;
    const MU: f64 = 500.0;
    const BIG: f64 = 16384.0;
    let chan = |w: f64| (w - 3.0) / 2.0;
    let bb = mp.cells[cp_ix].bb;
    let mut hwt = DELTA * (bb.1.0 - bb.0.0);
    let mut vwt = DELTA * (bb.1.1 - bb.0.1);
    let mut wt = (hwt + vwt) / 2.0 + MU;
    if chan(bb.1.1 - bb.0.1) < 2.0 && mp.cells[cp_ix].flags & MZ_SMALLV == 0 {
        hwt = BIG;
        wt = BIG;
    }
    if chan(bb.1.0 - bb.0.0) < 2.0 && mp.cells[cp_ix].flags & MZ_SMALLH == 0 {
        vwt = BIG;
        wt = BIG;
    }
    let s = mp.cells[cp_ix].sides.clone();
    let push = |g: &mut Sgraph, mp: &mut Maze, a: usize, b: usize, w: f64| {
        let ix = create_sedge(g, a, b, w);
        mp.cells[cp_ix].edges.push(ix);
        mp.cells[cp_ix].nedges += 1;
    };
    let (m_r, m_t, m_l, m_b) = (s[M_RIGHT], s[M_TOP], s[M_LEFT], s[M_BOTTOM]);
    if let (Some(l), Some(t)) = (m_l, m_t) {
        push(g, mp, l, t, wt);
    }
    if let (Some(t), Some(r)) = (m_t, m_r) {
        push(g, mp, t, r, wt);
    }
    if let (Some(l), Some(b)) = (m_l, m_b) {
        push(g, mp, l, b, wt);
    }
    if let (Some(b), Some(r)) = (m_b, m_r) {
        push(g, mp, b, r, wt);
    }
    if let (Some(t), Some(b)) = (m_t, m_b) {
        push(g, mp, t, b, vwt);
    }
    if let (Some(l), Some(r)) = (m_l, m_r) {
        push(g, mp, l, r, hwt);
    }
}
pub(crate) fn mk_maze(coords: &[Pt], sizes: &[(f64, f64)], rng: &mut Lcg48) -> Option<Maze> {
    let ngcells = coords.len();
    let mut mp = Maze {
        cells: Vec::new(),
        gcells: Vec::with_capacity(ngcells),
        sg: create_sgraph(0),
        hchans: ChanDict::new(),
        vchans: ChanDict::new(),
    };
    let mut bb: ((f64, f64), (f64, f64)) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    for (i, np) in coords.iter().enumerate() {
        let w2 = (sizes[i].0 / 2.0).max(1.0);
        let h2 = (sizes[i].1 / 2.0).max(1.0);
        let cell_bb = ((np.0 - w2, np.1 - h2), (np.0 + w2, np.1 + h2));
        bb.0.0 = bb.0.0.min(cell_bb.0.0);
        bb.0.1 = bb.0.1.min(cell_bb.0.1);
        bb.1.0 = bb.1.0.max(cell_bb.1.0);
        bb.1.1 = bb.1.1.max(cell_bb.1.1);
        mp.gcells.push(Cell {
            flags: MZ_ISNODE,
            bb: cell_bb,
            ..Cell::default()
        });
    }
    const MARGIN: f64 = 36.0;
    let bb = (
        (bb.0.0 - MARGIN, bb.0.1 - MARGIN),
        (bb.1.0 + MARGIN, bb.1.1 + MARGIN),
    );
    let gcell_bbs: Vec<((f64, f64), (f64, f64))> = mp.gcells.iter().map_collect(|c| c.bb);
    let rects = partition::partition(&gcell_bbs, bb, rng)?;
    mp.cells = rects.into_iter().map_collect(|r| Cell {
        flags: 0,
        bb: r,
        ..Cell::default()
    });
    mk_maze_graph(&mut mp, bb);
    Some(mp)
}
#[cfg(test)]
mod oset_diff {
    use super::*;
    fn g(v: f64) -> String {
        if v == v.trunc() && v.abs() < 1e15 {
            format!("{}", v as i64)
        } else {
            format!("{}", v)
        }
    }
    #[derive(Clone)]
    struct DLeaf(f64, usize);
    impl OsetKey for DLeaf {
        type Key = f64;
        fn oset_key(&self) -> f64 {
            self.0
        }
        fn arena_ix(&self) -> usize {
            self.1
        }
    }
    #[derive(Clone)]
    struct PLeaf((f64, f64), usize);
    impl OsetKey for PLeaf {
        type Key = (f64, f64);
        fn oset_key(&self) -> (f64, f64) {
            self.0
        }
        fn arena_ix(&self) -> usize {
            self.1
        }
    }
    trait GKey {
        fn fmt_g(&self) -> String;
    }
    impl GKey for f64 {
        fn fmt_g(&self) -> String {
            g(*self)
        }
    }
    impl GKey for (f64, f64) {
        fn fmt_g(&self) -> String {
            format!("{}:{}", g(self.0), g(self.1))
        }
    }
    fn dump<T: OsetKey>(t: &Oset<T>) -> String
    where
        T::Key: GKey,
    {
        if t.root == NIL {
            return "empty\n".to_string();
        }
        fn walk<T: OsetKey>(t: &Oset<T>, n: usize, out: &mut String)
        where
            T::Key: GKey,
        {
            let item = t.nodes[n].item.as_ref().expect("set");
            out.push('(');
            out.push_str(&item.oset_key().fmt_g());
            if t.nodes[n].left != NIL {
                walk::<T>(t, t.nodes[n].left, out);
            } else {
                out.push('-');
            }
            if t.nodes[n].right != NIL {
                walk::<T>(t, t.nodes[n].right, out);
            } else {
                out.push('-');
            }
            out.push(')');
        }
        let mut out = String::new();
        walk::<T>(t, t.root, &mut out);
        out.push('\n');
        out
    }
    fn replay(ops: &str, pair: bool) -> String {
        let mut out = String::new();
        if !pair {
            let mut t = Oset::<DLeaf>::default();
            let mut keys: Vec<f64> = Vec::new();
            for line in ops.lines() {
                if line.starts_with('f') {
                    t.flatten();
                    out.push_str("flat");
                    for ix in t.spine() {
                        out.push_str(&format!(" {}", g(keys[ix])));
                    }
                    out.push('\n');
                } else {
                    let v: f64 = line[2..].parse().expect("key");
                    if line.starts_with('i') {
                        let new = t
                            .insert(DLeaf(v, keys.len()), &|a, b| dcmpid(*a, *b))
                            .is_ok();
                        if new {
                            keys.push(v);
                        }
                        out.push_str(if new { "insert new\n" } else { "insert dup\n" });
                    } else {
                        out.push_str(if t.match_(&v, &|a, b| dcmpid(*a, *b)).is_some() {
                            "match hit\n"
                        } else {
                            "match miss\n"
                        });
                    }
                }
                out.push_str(&dump(&t));
            }
        } else {
            let mut t = Oset::<PLeaf>::default();
            let mut keys: Vec<(f64, f64)> = Vec::new();
            for line in ops.lines() {
                if line.starts_with('f') {
                    t.flatten();
                    out.push_str("flat");
                    for ix in t.spine() {
                        out.push_str(&format!(" {}:{}", g(keys[ix].0), g(keys[ix].1)));
                    }
                    out.push('\n');
                } else {
                    let mut it = line[2..].split(':');
                    let v = (
                        it.next().expect("p1").parse::<f64>().expect("p1"),
                        it.next().expect("p2").parse::<f64>().expect("p2"),
                    );
                    if line.starts_with('i') {
                        let new = t
                            .insert(PLeaf(v, keys.len()), &|a, b| chancmpid(*a, *b))
                            .is_ok();
                        if new {
                            keys.push(v);
                        }
                        out.push_str(if new { "insert new\n" } else { "insert dup\n" });
                    } else {
                        out.push_str(if t.match_(&v, &|a, b| chancmpid(*a, *b)).is_some() {
                            "match hit\n"
                        } else {
                            "match miss\n"
                        });
                    }
                }
                out.push_str(&dump(&t));
            }
        }
        out
    }
    fn fixture(name: &str, ext: &str) -> String {
        std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join(format!("../cross-validate/c_harness/oset/{}{}", name, ext)),
        )
        .expect("oset differential fixture (see cross-validate/c_harness/oset_probe.c)")
    }
    #[test]
    fn oset_shape_bit_matches_libcdt() {
        for (name, pair) in [
            ("b1_outer", false),
            ("battery_d", false),
            ("battery_p", true),
        ] {
            let got = replay(&fixture(name, ".ops"), pair);
            let want = fixture(name, ".cdump");
            if got != want {
                let i = got
                    .lines()
                    .zip(want.lines())
                    .position(|(a, b)| a != b)
                    .expect("lengths equal in the fixture pairing");
                let g: Vec<&str> = got.lines().collect_vec();
                let w: Vec<&str> = want.lines().collect_vec();
                panic!(
                    "Oset shape diverged from lib/cdt dttree.o ({}): dump line {}\n  got  {}\n  want {}\n  last op: {}",
                    name,
                    i,
                    g.get(i).unwrap_or(&"?"),
                    w.get(i).unwrap_or(&"?"),
                    fixture(name, ".ops").lines().nth(i / 2).unwrap_or("?"),
                );
            }
        }
    }
    #[test]
    fn oset_flatten_reshape_bit_matches_libcdt() {
        for (name, pair) in [
            ("b1_outer", false),
            ("battery_d", false),
            ("battery_p", true),
        ] {
            let got = replay(&fixture(name, ".fops"), pair);
            let want = fixture(name, ".fdump");
            assert_eq!(got, want, "Oset flatten leg diverged ({})", name);
        }
    }
}
