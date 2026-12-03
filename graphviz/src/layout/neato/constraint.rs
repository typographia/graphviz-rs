//! `constraint.c` — `cAdjust`, the orthogonal / pseudo-orthogonal overlap
//! solver behind `overlap=ortho*|portho*` (adjust.c:923-932).
//!
//! C builds a constraint graph on the nodes' integer point boxes (scaled by
//! [`SCALE`] for precision), adds a minimum-length edge for every pair that
//! may not overlap, and reuses the dot network simplex (`rank(cg, 2,
//! INT_MAX)`, ns.c:1029 -> `rank2`) to push the boxes apart along one axis.
//! Two graph shapes exist:
//!
//! * `mkConstraintG` (the `ortho*` modes, `ortho=1`) — one node per distinct
//!   current coordinate, chained left-to-right with `minlen = SCALE`; the
//!   visibility graph then raises a chain edge's minlen to the pair's
//!   separation.  This is what enforces a strict left-to-right ORDER.
//! * `mkNConstraintG` (the `portho*` modes, `ortho=0`) — one node per item,
//!   an edge per intersecting pair (weight 100 when the original graph has
//!   an edge between them, which keeps the shift short).
//!
//! The iteration order is the cdt `Dtobag` flatten order: ascending `val`
//! (the coordinate), and *reverse* insertion order inside one key (the bag
//! pushes duplicates onto the head of the key's chain) — see
//! [`flattened`].  Edge creation order is C's, because the network simplex's
//! tie-breaking walks `ND_out` in insertion order.

use crate::cgraph::model::{EdgeSlot, Graph, GraphKind};
use crate::layout::dot::state::{DotState, EdgeInfo, GraphInfo, NodeInfo};
use crate::layout::neato::adjust::{AdjustNode, Expand};

/// `#define SCALE 10` (constraint.c:26) — positions are scaled to integer
/// points before the solver and divided back after.
const SCALE: i32 = 10;
/// `#define SCALE2 (SCALE/2)` (constraint.c:27) — the multiplicative-margin
/// half used by `initItem`'s non-`doAdd` arm.
const SCALE2: i32 = SCALE / 2;

/// The eight solver arms of `cAdjust`'s switch (constraint.c:555-589).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Ortho,
    OrthoYx,
    Orthoxy,
    Orthoyx,
    POrtho,
    POrthoYx,
    POrthoxy,
    POrthoyx,
}

/// C `box` (geom.h) with integer coordinates: (LL.x, LL.y, UR.x, UR.y).
type Box4 = (i32, i32, i32, i32);

/// C `nitem` (constraint.c:28-37) without the cgraph pointers: `node` is the
/// caller's row index (C's `np`), `cnode` lives in the per-build map.
struct Item {
    val: i32,
    pos: (i32, i32),
    bb: Box4,
    node: usize,
}

/// `ROUND` (arith.h:48): round-half-away-from-zero, truncating.
fn round(f: f64) -> i32 {
    if f >= 0.0 {
        (f + 0.5) as i32
    } else {
        (f - 0.5) as i32
    }
}

/// `POINTS(a)` (geom.h:62): inches -> rounded points.
fn points(inches: f64) -> i32 {
    round(inches * 72.0)
}

/// `d2i` (gv_math.h:159): truncate toward zero, clamped to the int range.
fn d2i(v: f64) -> i32 {
    if v > i32::MAX as f64 {
        i32::MAX
    } else if v < i32::MIN as f64 {
        i32::MIN
    } else {
        v as i32
    }
}

/// `distX`/`distY` (constraint.c:69-77): the average box extent, C integer
/// division.
fn dist_x(a: Box4, b: Box4) -> i32 {
    ((a.2 - a.0) + (b.2 - b.0)) / 2
}
fn dist_y(a: Box4, b: Box4) -> i32 {
    ((a.3 - a.1) + (b.3 - b.1)) / 2
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Intersect {
    X0,
    Y0,
    X,
    Y,
}

/// `intersectX0` (constraint.c:80-97).
fn intersect_x0(p: &Item, q: &Item) -> bool {
    if !(p.bb.0 <= q.bb.2 && q.bb.0 <= p.bb.2) {
        return false; // no x overlap
    }
    if p.bb.3 < q.bb.1 {
        return true; // but the boxes don't really overlap
    }
    let ydelta = dist_y(p.bb, q.bb) - (q.pos.1 - p.pos.1);
    let xdelta = if q.pos.0 >= p.pos.0 {
        dist_x(p.bb, q.bb) - (q.pos.0 - p.pos.0)
    } else {
        dist_x(p.bb, q.bb) - (p.pos.0 - q.pos.0)
    };
    ydelta <= xdelta
}

/// `intersectY0` (constraint.c:104-121).
fn intersect_y0(p: &Item, q: &Item) -> bool {
    if !(p.bb.1 <= q.bb.3 && q.bb.1 <= p.bb.3) {
        return false; // no y overlap
    }
    if p.bb.2 < q.bb.0 {
        return true; // but the boxes don't really overlap
    }
    let xdelta = dist_x(p.bb, q.bb) - (q.pos.0 - p.pos.0);
    let ydelta = if q.pos.1 >= p.pos.1 {
        dist_y(p.bb, q.bb) - (q.pos.1 - p.pos.1)
    } else {
        dist_y(p.bb, q.bb) - (p.pos.1 - q.pos.1)
    };
    xdelta <= ydelta
}

/// `intersectY` / `intersectX` (constraint.c:123-131): plain interval tests.
fn intersect_y(p: &Item, q: &Item) -> bool {
    p.bb.1 <= q.bb.3 && q.bb.1 <= p.bb.3
}
fn intersect_x(p: &Item, q: &Item) -> bool {
    p.bb.0 <= q.bb.2 && q.bb.0 <= p.bb.2
}

fn intersects(kind: Intersect, p: &Item, q: &Item) -> bool {
    match kind {
        Intersect::X0 => intersect_x0(p, q),
        Intersect::Y0 => intersect_y0(p, q),
        Intersect::X => intersect_x(p, q),
        Intersect::Y => intersect_y(p, q),
    }
}

/// `OVERLAP` (geom.h:48): the inclusive box test.
fn overlaps_pair(a: Box4, b: Box4) -> bool {
    a.2 >= b.0 && b.2 >= a.0 && a.3 >= b.1 && b.3 >= a.1
}

/// `overlaps` (constraint.c:470-486).
fn any_overlap(items: &[Item]) -> bool {
    for i in 0..items.len().saturating_sub(1) {
        for j in i + 1..items.len() {
            if overlaps_pair(items[i].bb, items[j].bb) {
                return true;
            }
        }
    }
    false
}

/// `initItem` (constraint.c:488-511).
/// `pos` is the current ND_pos (normalize/simpleScale have already written
/// it); the row's own `pos` is the pre-adjust snapshot and is stale here.
fn init_item(row: &AdjustNode, pos: (f64, f64), margin: &Expand) -> Item {
    let x = points(SCALE as f64 * pos.0);
    let y = points(SCALE as f64 * pos.1);
    let (w2, h2) = if margin.do_add {
        (
            d2i(SCALE as f64 * (points(row.width_in / 2.0) as f64 + margin.x)),
            d2i(SCALE as f64 * (points(row.height_in / 2.0) as f64 + margin.y)),
        )
    } else {
        (
            points(margin.x * SCALE2 as f64 * row.width_in),
            points(margin.y * SCALE2 as f64 * row.height_in),
        )
    };
    Item {
        val: 0,
        pos: (x, y),
        bb: (x - w2, y - h2, x + w2, y + h2),
        node: 0,
    }
}

/// The cdt `Dtobag` the constraint code keys by coordinate (constraint.c:384,
/// :419) — a faithful transcription of `lib/cdt/dttree.c`'s splay tree with
/// duplicate chains, because the FLATTEN ORDER is observable: it decides
/// which member of a tied coordinate becomes the chain anchor, and therefore
/// which side of its neighbours a node lands on.  A plain stable sort is NOT
/// equivalent (a tie group of five inserts as 5,9,8,7,3 — not reverse
/// insertion order — because the duplicate chain rides the tree shape).
///
/// Only `DT_INSERT` + `dtflatten` are implemented; both are verbatim.
const NULL: usize = usize::MAX;

struct Bag {
    key: Vec<i32>,
    right: Vec<usize>,
    left: Vec<usize>,
    here: usize,
    /// the `Dtlink_t link` local `dttree` splays through (dttree.c:64)
    link: usize,
    /// `DT_FLATTEN`: `dtflatten` is idempotent once it has run (dtflatten.c:19)
    flat: Option<Vec<usize>>,
}

impl Bag {
    fn new(n: usize) -> Bag {
        Bag {
            key: vec![0; n],
            right: vec![NULL; n + 1],
            left: vec![NULL; n + 1],
            here: NULL,
            link: n,
            flat: None,
        }
    }

    fn rrotate(&mut self, x: usize, y: usize) {
        self.left[x] = self.right[y];
        self.right[y] = x;
    }
    fn lrotate(&mut self, x: usize, y: usize) {
        self.right[x] = self.left[y];
        self.left[y] = x;
    }

    /// `dtinsert(dt, obj)` with `DT_INSERT` on a `Dtobag` (dttree.c:73-300).
    /// `rlink(r, x)` is `r->left = x; r = x` and `llink(l, x)` is
    /// `l->right = x; l = x` (dthdr.h:32-33) — the left/right trees are
    /// accumulated on the sentinel's opposite arms.
    fn insert(&mut self, id: usize, key: i32) {
        self.key[id] = key;
        self.right[id] = NULL;
        self.left[id] = NULL;
        let link = self.link;
        self.right[link] = NULL;
        self.left[link] = NULL;
        let (mut l, mut r) = (link, link);
        let mut root = self.here;
        if root != NULL {
            loop {
                let cmp = key.cmp(&self.key[root]);
                if cmp == std::cmp::Ordering::Equal {
                    break;
                }
                if cmp == std::cmp::Ordering::Less {
                    let t = self.left[root];
                    if t == NULL {
                        self.left[r] = root; // rlink(r, root)
                        r = root;
                        root = NULL;
                        break;
                    }
                    let cmp2 = key.cmp(&self.key[t]);
                    if cmp2 == std::cmp::Ordering::Less {
                        self.rrotate(root, t);
                        self.left[r] = t; // rlink(r, t)
                        r = t;
                        root = self.left[t];
                        if root == NULL {
                            break;
                        }
                    } else if cmp2 == std::cmp::Ordering::Equal {
                        self.left[r] = root; // rlink(r, root)
                        r = root;
                        root = t;
                        break;
                    } else {
                        self.right[l] = t; // llink(l, t)
                        l = t;
                        self.left[r] = root; // rlink(r, root)
                        r = root;
                        root = self.right[t];
                        if root == NULL {
                            break;
                        }
                    }
                } else {
                    let t = self.right[root];
                    if t == NULL {
                        self.right[l] = root; // llink(l, root)
                        l = root;
                        root = NULL;
                        break;
                    }
                    let cmp2 = key.cmp(&self.key[t]);
                    if cmp2 == std::cmp::Ordering::Greater {
                        self.lrotate(root, t);
                        self.right[l] = t; // llink(l, t)
                        l = t;
                        root = self.right[t];
                        if root == NULL {
                            break;
                        }
                    } else if cmp2 == std::cmp::Ordering::Equal {
                        self.right[l] = root; // llink(l, root)
                        l = root;
                        root = t;
                        break;
                    } else {
                        self.left[r] = t; // rlink(r, t)
                        r = t;
                        self.right[l] = root; // llink(l, root)
                        l = root;
                        root = self.left[t];
                        if root == NULL {
                            break;
                        }
                    }
                }
            }
        }
        if root != NULL {
            // found the key: isolate it, push it onto the duplicate chain
            // (the bag arm), and make the new object the tree root
            self.right[l] = self.left[root];
            self.left[r] = self.right[root];
            self.left[root] = NULL;
            self.right[root] = self.left[link];
            self.left[link] = root;
        } else {
            // not found: finish the left/right trees
            self.left[r] = NULL;
            self.right[l] = NULL;
        }
        // has_root: the new object's children are the two accumulated trees
        self.left[id] = self.right[link];
        self.right[id] = self.left[link];
        self.here = id;
    }
    /// `dtflatten` + `dtlink` (dtflatten.c:14-60): in-order, with each tree
    /// node's duplicate chain rotated out onto the right spine.  The tree is
    /// MUTATED, so the result is cached (`DT_FLATTEN`).
    fn flatten(&mut self) -> Vec<usize> {
        if let Some(f) = &self.flat {
            return f.clone();
        }
        let mut head = NULL;
        let mut r = self.here;
        if r != NULL {
            while self.left[r] != NULL {
                let t = self.left[r];
                self.rrotate(r, t);
                r = t;
            }
            head = r;
            let mut last = r;
            r = self.right[r];
            while r != NULL {
                if self.left[r] != NULL {
                    loop {
                        let t = self.left[r];
                        self.rrotate(r, t);
                        r = t;
                        if self.left[r] == NULL {
                            break;
                        }
                    }
                    self.right[last] = r;
                }
                last = r;
                r = self.right[r];
            }
        }
        let mut order = Vec::with_capacity(self.key.len());
        let mut cur = head;
        while cur != NULL {
            order.push(cur);
            cur = self.right[cur];
        }
        self.flat = Some(order.clone());
        order
    }}

// ---------------------------------------------------------------------------
// the constraint graph (an agopen'd strict digraph + its DotState)
// ---------------------------------------------------------------------------

struct CGraph {
    g: Graph,
    st: DotState,
}

impl CGraph {
    /// `agopen("cg", Agstrictdirected, NULL)` + the Agraphinfo binding.
    fn new() -> CGraph {
        let mut st = DotState::new();
        st.graphs.push(GraphInfo::default());
        st.last_node = None;
        CGraph { g: Graph::new(GraphKind::Digraph, "cg", true), st }
    }

    /// `agnode(cg, name, 1)` + `agbindrec` — the `make_xnode` idiom
    /// (rank.rs:940): the node arena mirrors the model, and the new node is
    /// appended to `GD_nlist`'s chain.
    fn node(&mut self, name: &str) -> usize {
        let n = self.g.add_node(&[], name);
        if self.st.node.len() <= n {
            debug_assert_eq!(self.st.node.len(), n, "cg arena mirrors cg's node table");
            self.st.node.push(NodeInfo::default());
        }
        match self.st.last_node {
            Some(last) => {
                self.st.node[n].prev = Some(last);
                self.st.node[last].next = Some(n);
            }
            None => self.st.graph_mut(0).nlist = Some(n),
        }
        self.st.last_node = Some(n);
        self.st.node[n].next = None;
        n
    }

    /// `agedge(cg, t, h, NULL, 1)` + `agbindrec`: a strict digraph merges a
    /// repeated pair, and the fast lists keep C's `elist_append` order (the
    /// network simplex walks them, so creation order is load-bearing).
    fn edge(&mut self, t: usize, h: usize) -> usize {
        match self.g.add_edge(&[], t, h, None) {
            EdgeSlot::Existing(i) => i,
            EdgeSlot::New(i) => {
                debug_assert_eq!(i, self.st.edge.len(), "cg arena mirrors cg's edge list");
                self.st.edge.push(EdgeInfo { tail: t, head: h, ..EdgeInfo::default() });
                self.st.node[t].out.push(i);
                self.st.node[h].inn.push(i);
                i
            }
            EdgeSlot::Refused => unreachable!("cg is strict and acyclic by construction"),
        }
    }
}

/// `mkConstraintG` (constraint.c:267-378): the `ortho*` graph — one node
/// per distinct coordinate, chained, then the visibility edges raise the
/// chain minlens.  Returns the cnode of every item (indexed like `items`).
fn mk_constraint_g(
    items: &[Item],
    order: &[usize],
    kind: Intersect,
    dist: fn(Box4, Box4) -> i32,
) -> (CGraph, Vec<usize>) {
    let mut cg = CGraph::new();
    let mut cnode = vec![0usize; items.len()];
    let mut prev: Option<usize> = None;
    let mut oldval: Option<i32> = None;
    let mut n = 0usize;
    let mut name_buf = String::new();
    for &i in order {
        if oldval != Some(items[i].val) {
            oldval = Some(items[i].val);
            // `agnode(cg, agnameof(p->np), 1)` — only the name's
            // uniqueness is observable (a strict graph merges equal names),
            // so the item index serves
            name_buf.clear();
            let _ = std::fmt::Write::write_fmt(&mut name_buf, format_args!("c{i}"));
            n = cg.node(&name_buf);
            if let Some(p) = prev {
                let e = cg.edge(p, n);
                cg.st.edge[e].minlen = SCALE;
                cg.st.edge[e].weight = 1;
            }
            prev = Some(n);
        }
        cnode[i] = n;
    }

    // the visibility graph: every later item (a strictly greater val) that
    // could overlap contributes an edge to cg; C's `agedge` merges repeats
    // and only raises the minlen
    let mut deltas: Vec<(usize, usize, i32)> = Vec::new();
    for (pos, &i) in order.iter().enumerate() {
        for &j in &order[pos + 1..] {
            if items[j].val == items[i].val {
                continue;
            }
            if intersects(kind, &items[i], &items[j]) {
                deltas.push((i, j, dist(items[i].bb, items[j].bb)));
            }
        }
    }
    for (i, j, delta) in deltas {
        let e = cg.edge(cnode[i], cnode[j]);
        cg.st.edge[e].weight = 1;
        if cg.st.edge[e].minlen < delta {
            cg.st.edge[e].minlen = delta;
        }
    }
    (cg, cnode)
}

/// `mkNConstraintG` (constraint.c:210-265): the `portho*` graph — one node
/// per item, an edge per intersecting later pair.
fn mk_nconstraint_g(
    items: &[Item],
    order: &[usize],
    kind: Intersect,
    dist: fn(Box4, Box4) -> i32,
    has_edge: &dyn Fn(usize, usize) -> bool,
) -> (CGraph, Vec<usize>) {
    let mut cg = CGraph::new();
    let mut cnode = vec![0usize; items.len()];
    let mut name_buf = String::new();
    for &i in order {
        name_buf.clear();
        let _ = std::fmt::Write::write_fmt(&mut name_buf, format_args!("c{i}"));
        cnode[i] = cg.node(&name_buf);
    }
    for (pos, &i) in order.iter().enumerate() {
        for &j in &order[pos + 1..] {
            if intersects(kind, &items[i], &items[j]) {
                let delta = dist(items[i].bb, items[j].bb);
                let e = cg.edge(cnode[i], cnode[j]);
                cg.st.edge[e].minlen = delta;
                cg.st.edge[e].weight = 1;
                if has_edge(items[i].node, items[j].node) {
                    cg.st.edge[e].weight = 100;
                }
            }
        }
    }
    (cg, cnode)
}

/// `constrainX` (constraint.c:381-413) / `constrainY` (:416-452): solve one
/// axis.  `rank(cg, 2, INT_MAX)` is `rank2` with balance 2 and no iteration
/// cap (ns.c:1029-1040).
fn constrain(
    items: &mut [Item],
    order: &[usize],
    kind: Intersect,
    dist: fn(Box4, Box4) -> i32,
    ortho: bool,
    axis: u8, // 0 = x, 1 = y
    has_edge: &dyn Fn(usize, usize) -> bool,
    ctx: &mut crate::layout::LayoutCtx,
) {
    let (cg, cnode) = if ortho {
        mk_constraint_g(items, order, kind, dist)
    } else {
        mk_nconstraint_g(items, order, kind, dist, has_edge)
    };
    let mut cst = cg.st;
    // `rank(cg, 2, INT_MAX)` — the return value is ignored by C
    let _ = crate::layout::dot::ns::rank2(ctx, &cg.g, &mut cst, 0, 2, i32::MAX, -1);
    for &i in order {
        let newpos = cst.node[cnode[i]].rank;
        let oldpos = if axis == 0 { items[i].pos.0 } else { items[i].pos.1 };
        let delta = newpos - oldpos;
        if axis == 0 {
            items[i].pos.0 = newpos;
            items[i].bb.0 += delta;
            items[i].bb.2 += delta;
        } else {
            items[i].pos.1 = newpos;
            items[i].bb.1 += delta;
            items[i].bb.3 += delta;
        }
    }
}

/// One `constrainX`/`constrainY` call: `constrainX` re-inserts the items
/// into a fresh `Dtobag` keyed by the axis coordinate, so the order is
/// rebuilt from the axis's CURRENT positions.
fn run_axis(
    items: &mut [Item],
    axis: u8,
    kind: Intersect,
    ortho: bool,
    has_edge: &dyn Fn(usize, usize) -> bool,
    ctx: &mut crate::layout::LayoutCtx,
) {
    // `p->val = p->pos.<axis>; dtinsert(list, p)` in `nlist` order
    let mut bag = Bag::new(items.len());
    for (i, it) in items.iter_mut().enumerate() {
        it.val = if axis == 0 { it.pos.0 } else { it.pos.1 };
        bag.insert(i, it.val);
    }
    let order = bag.flatten();
    constrain(
        items,
        &order,
        kind,
        if axis == 0 { dist_x } else { dist_y },
        ortho,
        axis,
        has_edge,
        ctx,
    );
}

/// `cAdjust` (constraint.c:536-616): solve the requested mode on the row
/// view and write the moved positions back (`PS2INCH(pt)/SCALE`).  C's
/// function returns void and its caller hard-sets `ret = 0`
/// (adjust.c:923-932), so there is no "moved" result to report.
pub fn c_adjust(
    rows: &[AdjustNode],
    positions: &mut [(f64, f64)],
    margin: &Expand,
    mode: Mode,
    has_edge: &dyn Fn(usize, usize) -> bool,
    ctx: &mut crate::layout::LayoutCtx,
) {
    let mut items: Vec<Item> = rows
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let mut it = init_item(row, positions[i], margin);
            it.node = i;
            it
        })
        .collect();
    if !any_overlap(&items) {
        return;
    }
    match mode {
        Mode::Orthoxy => {
            run_axis(&mut items, 0, Intersect::Y, true, has_edge, ctx);
            run_axis(&mut items, 1, Intersect::X, true, has_edge, ctx);
        }
        Mode::Orthoyx => {
            run_axis(&mut items, 1, Intersect::X, true, has_edge, ctx);
            run_axis(&mut items, 0, Intersect::Y, true, has_edge, ctx);
        }
        Mode::Ortho => {
            run_axis(&mut items, 0, Intersect::Y0, true, has_edge, ctx);
            run_axis(&mut items, 1, Intersect::X, true, has_edge, ctx);
        }
        Mode::OrthoYx => {
            run_axis(&mut items, 1, Intersect::X0, true, has_edge, ctx);
            run_axis(&mut items, 0, Intersect::Y, true, has_edge, ctx);
        }
        Mode::POrthoxy => {
            run_axis(&mut items, 0, Intersect::Y, false, has_edge, ctx);
            run_axis(&mut items, 1, Intersect::X, false, has_edge, ctx);
        }
        Mode::POrthoyx => {
            run_axis(&mut items, 1, Intersect::X, false, has_edge, ctx);
            run_axis(&mut items, 0, Intersect::Y, false, has_edge, ctx);
        }
        Mode::POrthoYx => {
            run_axis(&mut items, 1, Intersect::X0, false, has_edge, ctx);
            run_axis(&mut items, 0, Intersect::Y, false, has_edge, ctx);
        }
        Mode::POrtho => {
            run_axis(&mut items, 0, Intersect::Y0, false, has_edge, ctx);
            run_axis(&mut items, 1, Intersect::X, false, has_edge, ctx);
        }
    }
    for it in &items {
        // `ND_pos(n)[0] = PS2INCH(pt.x) / SCALE` — the two divisions are
        // C's spelling, not one by 720
        positions[it.node] = (
            (it.pos.0 as f64 / 72.0) / SCALE as f64,
            (it.pos.1 as f64 / 72.0) / SCALE as f64,
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    /// the cdt bag's flatten order for the exact insert sequence of the
    /// twopi `r12graph3` leg (probed against the reference libcdt)
    #[test]
    fn bag_matches_the_reference_flatten_order() {
        let vals = [-685, 846, 1370, 0, 685, 0, 2054, 0, 0, 0, -423, -1370];
        let mut bag = Bag::new(vals.len());
        for (i, &v) in vals.iter().enumerate() {
            bag.insert(i, v);
        }
        assert_eq!(bag.flatten(), vec![11, 0, 10, 5, 9, 8, 7, 3, 4, 1, 2, 6]);
    }

    /// the interleaved small case: keys 1,2,1,1,3,2 flatten as 1:3 1:2 1:0
    /// 2:5 2:1 3:4
    #[test]
    fn bag_duplicates_follow_the_tree_shape() {
        let vals = [1, 2, 1, 1, 3, 2];
        let mut bag = Bag::new(vals.len());
        for (i, &v) in vals.iter().enumerate() {
            bag.insert(i, v);
        }
        assert_eq!(bag.flatten(), vec![3, 2, 0, 5, 1, 4]);
    }
}