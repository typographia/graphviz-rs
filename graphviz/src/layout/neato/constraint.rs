//! `constraint.c` — `cAdjust`, the orthogonal / pseudo-orthogonal overlap
use crate::cgraph::model::{EdgeSlot, Graph, GraphKind};
use crate::layout::dot::state::{DotState, EdgeInfo, GraphInfo, NodeInfo};
use crate::layout::neato::adjust::{AdjustNode, Expand};
const SCALE: i32 = 10;
const SCALE2: i32 = SCALE / 2;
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
type Box4 = (i32, i32, i32, i32);
struct Item {
    val: i32,
    pos: (i32, i32),
    bb: Box4,
    node: usize,
}
fn round(f: f64) -> i32 {
    if f >= 0.0 {
        (f + 0.5) as i32
    } else {
        (f - 0.5) as i32
    }
}
fn points(inches: f64) -> i32 {
    round(inches * 72.0)
}
fn d2i(v: f64) -> i32 {
    if v > i32::MAX as f64 {
        i32::MAX
    } else if v < i32::MIN as f64 {
        i32::MIN
    } else {
        v as i32
    }
}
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
fn intersect_x0(p: &Item, q: &Item) -> bool {
    if !(p.bb.0 <= q.bb.2 && q.bb.0 <= p.bb.2) {
        return false;
    }
    if p.bb.3 < q.bb.1 {
        return true;
    }
    let ydelta = dist_y(p.bb, q.bb) - (q.pos.1 - p.pos.1);
    let xdelta = if q.pos.0 >= p.pos.0 {
        dist_x(p.bb, q.bb) - (q.pos.0 - p.pos.0)
    } else {
        dist_x(p.bb, q.bb) - (p.pos.0 - q.pos.0)
    };
    ydelta <= xdelta
}
fn intersect_y0(p: &Item, q: &Item) -> bool {
    if !(p.bb.1 <= q.bb.3 && q.bb.1 <= p.bb.3) {
        return false;
    }
    if p.bb.2 < q.bb.0 {
        return true;
    }
    let xdelta = dist_x(p.bb, q.bb) - (q.pos.0 - p.pos.0);
    let ydelta = if q.pos.1 >= p.pos.1 {
        dist_y(p.bb, q.bb) - (q.pos.1 - p.pos.1)
    } else {
        dist_y(p.bb, q.bb) - (p.pos.1 - q.pos.1)
    };
    xdelta <= ydelta
}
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
fn overlaps_pair(a: Box4, b: Box4) -> bool {
    a.2 >= b.0 && b.2 >= a.0 && a.3 >= b.1 && b.3 >= a.1
}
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
const NULL: usize = usize::MAX;
struct Bag {
    key: Vec<i32>,
    right: Vec<usize>,
    left: Vec<usize>,
    here: usize,
    link: usize,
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
                        self.left[r] = root;
                        r = root;
                        root = NULL;
                        break;
                    }
                    let cmp2 = key.cmp(&self.key[t]);
                    if cmp2 == std::cmp::Ordering::Less {
                        self.rrotate(root, t);
                        self.left[r] = t;
                        r = t;
                        root = self.left[t];
                        if root == NULL {
                            break;
                        }
                    } else if cmp2 == std::cmp::Ordering::Equal {
                        self.left[r] = root;
                        r = root;
                        root = t;
                        break;
                    } else {
                        self.right[l] = t;
                        l = t;
                        self.left[r] = root;
                        r = root;
                        root = self.right[t];
                        if root == NULL {
                            break;
                        }
                    }
                } else {
                    let t = self.right[root];
                    if t == NULL {
                        self.right[l] = root;
                        l = root;
                        root = NULL;
                        break;
                    }
                    let cmp2 = key.cmp(&self.key[t]);
                    if cmp2 == std::cmp::Ordering::Greater {
                        self.lrotate(root, t);
                        self.right[l] = t;
                        l = t;
                        root = self.right[t];
                        if root == NULL {
                            break;
                        }
                    } else if cmp2 == std::cmp::Ordering::Equal {
                        self.right[l] = root;
                        l = root;
                        root = t;
                        break;
                    } else {
                        self.left[r] = t;
                        r = t;
                        self.right[l] = root;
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
            self.right[l] = self.left[root];
            self.left[r] = self.right[root];
            self.left[root] = NULL;
            self.right[root] = self.left[link];
            self.left[link] = root;
        } else {
            self.left[r] = NULL;
            self.right[l] = NULL;
        }
        self.left[id] = self.right[link];
        self.right[id] = self.left[link];
        self.here = id;
    }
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
    }
}
struct CGraph {
    g: Graph,
    st: DotState,
}
impl CGraph {
    fn new() -> CGraph {
        let mut st = DotState::new();
        st.graphs.push(GraphInfo::default());
        st.last_node = None;
        CGraph {
            g: Graph::new(GraphKind::Digraph, "cg", true),
            st,
        }
    }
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
    fn edge(&mut self, t: usize, h: usize) -> usize {
        match self.g.add_edge(&[], t, h, None) {
            EdgeSlot::Existing(i) => i,
            EdgeSlot::New(i) => {
                debug_assert_eq!(i, self.st.edge.len(), "cg arena mirrors cg's edge list");
                self.st.edge.push(EdgeInfo {
                    tail: t,
                    head: h,
                    ..EdgeInfo::default()
                });
                self.st.node[t].out.push(i);
                self.st.node[h].inn.push(i);
                i
            }
            EdgeSlot::Refused => unreachable!("cg is strict and acyclic by construction"),
        }
    }
}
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
fn constrain(
    items: &mut [Item],
    order: &[usize],
    kind: Intersect,
    dist: fn(Box4, Box4) -> i32,
    ortho: bool,
    axis: u8,
    has_edge: &dyn Fn(usize, usize) -> bool,
    ctx: &mut crate::layout::LayoutCtx,
) {
    let (cg, cnode) = if ortho {
        mk_constraint_g(items, order, kind, dist)
    } else {
        mk_nconstraint_g(items, order, kind, dist, has_edge)
    };
    let mut cst = cg.st;
    let _ = crate::layout::dot::ns::rank2(ctx, &cg.g, &mut cst, 0, 2, i32::MAX, -1);
    for &i in order {
        let newpos = cst.node[cnode[i]].rank;
        let oldpos = if axis == 0 {
            items[i].pos.0
        } else {
            items[i].pos.1
        };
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
fn run_axis(
    items: &mut [Item],
    axis: u8,
    kind: Intersect,
    ortho: bool,
    has_edge: &dyn Fn(usize, usize) -> bool,
    ctx: &mut crate::layout::LayoutCtx,
) {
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
        positions[it.node] = (
            (it.pos.0 as f64 / 72.0) / SCALE as f64,
            (it.pos.1 as f64 / 72.0) / SCALE as f64,
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bag_matches_the_reference_flatten_order() {
        let vals = [-685, 846, 1370, 0, 685, 0, 2054, 0, 0, 0, -423, -1370];
        let mut bag = Bag::new(vals.len());
        for (i, &v) in vals.iter().enumerate() {
            bag.insert(i, v);
        }
        assert_eq!(bag.flatten(), vec![11, 0, 10, 5, 9, 8, 7, 3, 4, 1, 2, 6]);
    }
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
