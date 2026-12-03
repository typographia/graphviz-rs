//! `lib/vpsc` — Variable Placement with Separation Constraints, the solver
//! `overlap=vpsc` runs (adjust.c:637-692 `vpscAdjust`).
//!
//! The C++ library is a block solver: each variable starts in its own block,
//! blocks merge across the most violated constraint until the constraint
//! graph is feasible, and then split again wherever an active constraint's
//! Lagrange multiplier is negative — the quadratic-programming optimum.
//!
//! The pieces, in the order `removeoverlaps` (quad_prog_vpsc.c:564-579)
//! reaches them:
//!
//! * `generate-constraints.cpp` builds the pairwise separation constraints
//!   with a scanline sweep.  `generateXConstraints` uses the neighbour-list
//!   heuristic (only the nearest overlapping neighbours on each side) and
//!   `generateYConstraints` the first-above/first-below links; both produce
//!   the constraints in event order.
//! * `solve_VPSC.cpp`'s `IncVPSC::solve` alternates `satisfy` (merge across
//!   the most violated inactive constraint) and `splitBlocks` (split a block
//!   on its most negative Lagrange multiplier) until the cost stops moving.
//! * `block.cpp`/`blocks.cpp` hold the block structure.  Only the
//!   incremental half is reachable from `removeoverlaps`: `Block::merge`,
//!   `Block::split`/`splitBetween`, `findMinLM` and the `Blocks` set.  The
//!   non-incremental `VPSC::satisfy`/`refine` (`mergeLeft`/`mergeRight` and
//!   the libstdc++ constraint heaps) serves `satisfyVPSC`, i.e. the
//!   `overlap=ipsep` majorization pass, which this port does not run, so it
//!   is not ported.
//!
//! The blocks are built AFTER the constraint generator has set every
//! variable's desired position: C's `newIncVPSC` runs at the end of
//! `generateNonoverlapConstraints`, so `Block::Block` seeds `posn` from the
//! real coordinate, not from `newVariable`'s placeholder 1.0.
//!
//! One C++ container is ordered by POINTER: the scanline's `NodeSet`
//! tie-break (`CmpNodePos` falls back to `u < v`).  The port uses creation
//! order.  That is a *choice*: the reference's own order is whatever the
//! allocator hands back — `genXConstraints` frees its `Node`s and
//! `genYConstraints` reuses those chunks — so two nodes with exactly equal
//! scan positions can come out in either order.  Measured: the reference
//! flips such a pair when `GLIBC_TUNABLES` is set at all, and the port
//! matches the tunable-set variant.  Ruled REF_NONDET in the RULEBOOK.
//!
//! All positions are C's `float` coordinates: `vpscAdjust` casts `ND_pos` to
//! `float` on the way in and the solver's doubles are cast back on the way
//! out, so both roundings are part of the result.

use crate::layout::neato::adjust::{AdjustNode, Expand};

/// `PS2INCH` — points to inches.
fn ps2inch(v: f64) -> f64 {
    v / 72.0
}

/// C's `DFLT_MARGIN` (adjust.h:24).
const DFLT_MARGIN: f64 = 4.0;

/// The `-0.0000001` tolerance the solver uses for "violated".
const TOL: f64 = 0.0000001;

// ------------------------------------------------------------- the data model

struct Var {
    desired: f64,
    weight: f64,
    offset: f64,
    block: usize,
    /// the constraint lists are never cleared: C's variables outlive the
    /// solver, so pass 1 walks pass 0's constraints too
    ins: Vec<usize>,
    outs: Vec<usize>,
}

struct Con {
    left: usize,
    right: usize,
    gap: f64,
    lm: f64,
    active: bool,
}

struct Blk {
    vars: Vec<usize>,
    posn: f64,
    weight: f64,
    wposn: f64,
    deleted: bool,
}

/// `Rectangle` (generate-constraints.h:22-52).
#[derive(Clone, Copy, Debug, Default)]
pub struct Rect {
    pub min_x: f64,
    pub max_x: f64,
    pub min_y: f64,
    pub max_y: f64,
}

impl Rect {
    fn width(&self) -> f64 {
        self.max_x - self.min_x
    }
    fn height(&self) -> f64 {
        self.max_y - self.min_y
    }
    fn centre_x(&self) -> f64 {
        self.min_x + self.width() / 2.0
    }
    fn centre_y(&self) -> f64 {
        self.min_y + self.height() / 2.0
    }
    fn overlap_x(&self, r: &Rect) -> f64 {
        if self.centre_x() <= r.centre_x() && r.min_x < self.max_x {
            return self.max_x - r.min_x;
        }
        if r.centre_x() <= self.centre_x() && self.min_x < r.max_x {
            return r.max_x - self.min_x;
        }
        0.0
    }
    fn overlap_y(&self, r: &Rect) -> f64 {
        if self.centre_y() <= r.centre_y() && r.min_y < self.max_y {
            return self.max_y - r.min_y;
        }
        if r.centre_y() <= self.centre_y() && self.min_y < r.max_y {
            return r.max_y - self.min_y;
        }
        0.0
    }
}

// --------------------------------------------------- libstdc++ sort/heap bits

/// One scanline event: `Open` (0) or `Close` (1) of rectangle `idx` at `pos`.
#[derive(Clone, Copy)]
struct Event {
    ty: u8,
    idx: usize,
    pos: f64,
}

/// `compare_events` (generate-constraints.cpp:129-143).
fn compare_events(a: &Event, b: &Event) -> bool {
    if a.idx == b.idx {
        // when comparing opening and closing from the same rect
        // open must come first
        return a.ty == 0 && b.ty != 0;
    }
    if a.pos > b.pos {
        return false;
    }
    if a.pos < b.pos {
        return true;
    }
    false
}

/// `std::sort`'s introsort as libstdc++ spells it (stl_algo.h), so the
/// permutation of EQUAL events matches the reference.  The guarded forms
/// below are order-equivalent to the unguarded ones.
fn std_sort(v: &mut [Event], less: &dyn Fn(&Event, &Event) -> bool) {
    let len = v.len();
    if len < 2 {
        return;
    }
    let depth = 2 * (usize::BITS - len.leading_zeros() - 1) as usize;
    introsort_loop(v, depth, less);
    final_insertion_sort(v, less);
}

fn introsort_loop(v: &mut [Event], depth: usize, less: &dyn Fn(&Event, &Event) -> bool) {
    let mut v = v;
    while v.len() > 16 {
        if depth == 0 {
            heap_sort(v, less);
            return;
        }
        let cut = partition_pivot(v, less);
        introsort_loop(&mut v[cut..], depth - 1, less);
        v = &mut v[..cut];
    }
}

fn move_median_to_first(
    v: &mut [Event],
    result: usize,
    a: usize,
    b: usize,
    c: usize,
    less: &dyn Fn(&Event, &Event) -> bool,
) {
    if less(&v[a], &v[b]) {
        if less(&v[b], &v[c]) {
            v.swap(result, b);
        } else if less(&v[a], &v[c]) {
            v.swap(result, c);
        } else {
            v.swap(result, a);
        }
    } else if less(&v[a], &v[c]) {
        v.swap(result, a);
    } else if less(&v[b], &v[c]) {
        v.swap(result, c);
    } else {
        v.swap(result, b);
    }
}

fn partition_pivot(v: &mut [Event], less: &dyn Fn(&Event, &Event) -> bool) -> usize {
    let last = v.len() - 1;
    let mid = v.len() / 2;
    move_median_to_first(v, 0, 1, mid, last, less);
    let mut first = 1;
    let mut last = v.len();
    loop {
        while less(&v[first], &v[0]) {
            first += 1;
        }
        last -= 1;
        while less(&v[0], &v[last]) {
            last -= 1;
        }
        if first >= last {
            return first;
        }
        v.swap(first, last);
        first += 1;
    }
}

fn heap_sort(v: &mut [Event], less: &dyn Fn(&Event, &Event) -> bool) {
    let len = v.len();
    if len < 2 {
        return;
    }
    let mut parent = (len - 2) / 2;
    loop {
        let value = v[parent];
        sift_down_ev(v, parent, len, value, less);
        if parent == 0 {
            break;
        }
        parent -= 1;
    }
    let mut last = len;
    while last > 1 {
        last -= 1;
        let value = v[last];
        v[last] = v[0];
        sift_down_ev(v, 0, last, value, less);
    }
}

fn sift_up_ev(
    v: &mut [Event],
    mut hole: usize,
    top: usize,
    value: Event,
    less: &dyn Fn(&Event, &Event) -> bool,
) {
    while hole > top && less(&v[(hole - 1) / 2], &value) {
        v[hole] = v[(hole - 1) / 2];
        hole = (hole - 1) / 2;
    }
    v[hole] = value;
}

fn sift_down_ev(
    v: &mut [Event],
    mut hole: usize,
    len: usize,
    value: Event,
    less: &dyn Fn(&Event, &Event) -> bool,
) {
    let top = hole;
    let mut second = hole;
    while second < (len - 1) / 2 {
        second = 2 * (second + 1);
        if less(&v[second], &v[second - 1]) {
            second -= 1;
        }
        v[hole] = v[second];
        hole = second;
    }
    if len % 2 == 0 && second == (len - 2) / 2 {
        second = 2 * (second + 1);
        v[hole] = v[second - 1];
        hole = second - 1;
    }
    sift_up_ev(v, hole, top, value, less);
}

fn final_insertion_sort(v: &mut [Event], less: &dyn Fn(&Event, &Event) -> bool) {
    let len = v.len();
    if len > 16 {
        insertion_sort(v, 0, 16, less);
        for i in 16..len {
            unguarded_linear_insert(v, i, less);
        }
    } else {
        insertion_sort(v, 0, len, less);
    }
}

fn insertion_sort(
    v: &mut [Event],
    first: usize,
    last: usize,
    less: &dyn Fn(&Event, &Event) -> bool,
) {
    for i in (first + 1)..last {
        if less(&v[i], &v[first]) {
            let value = v[i];
            v.copy_within(first..i, first + 1);
            v[first] = value;
        } else {
            unguarded_linear_insert(v, i, less);
        }
    }
}

fn unguarded_linear_insert(
    v: &mut [Event],
    mut last: usize,
    less: &dyn Fn(&Event, &Event) -> bool,
) {
    let value = v[last];
    while last > 0 && less(&value, &v[last - 1]) {
        v[last] = v[last - 1];
        last -= 1;
    }
    v[last] = value;
}

// ------------------------------------------------------------------- the solver

pub struct Vpsc {
    vars: Vec<Var>,
    cons: Vec<Con>,
    blocks: Vec<Blk>,
    /// `Blocks` (a `std::set<Block*>`) in creation order.
    order: Vec<usize>,
    block_time: i64,
    /// `IncVPSC::cs` — the constraint set the CURRENT solver instance holds
    /// (global constraints then the pass's overlap constraints).
    cs: Vec<usize>,
    /// `IncVPSC::inactive` — persists across `satisfy()` calls; a satisfied
    /// constraint leaves the list until a split puts it back.
    inactive: Vec<usize>,
}

impl Vpsc {
    /// newVariable(i, 1.0, 1.0) (quad_prog_vpsc.c:214): the variables are
    /// made first, with a placeholder desired position; the blocks are built
    /// later, by init_blocks, once the desired positions are known.
    pub(crate) fn new(n: usize) -> Vpsc {
        Vpsc {
            vars: (0..n)
                .map(|_| Var {
                    desired: 1.0,
                    weight: 1.0,
                    offset: 0.0,
                    block: usize::MAX,
                    ins: Vec::new(),
                    outs: Vec::new(),
                })
                .collect(),
            cons: Vec::new(),
            blocks: Vec::new(),
            order: Vec::new(),
            block_time: 0,
            cs: Vec::new(),
            inactive: Vec::new(),
        }
    }

    /// newIncVPSC over variables whose desired positions have just been set
    /// by the constraint generator: Blocks::Blocks makes one block per
    /// variable and Block::Block seeds its position from desiredPosition.
    /// The in/out lists of the variables are NOT cleared - in C the variables
    /// outlive the solver, so pass 1 still sees pass 0's constraints.
    fn init_blocks(&mut self, rs: &[Rect], k: usize) {
        self.blocks.clear();
        self.order.clear();
        self.block_time = 0;
        for (i, r) in rs.iter().enumerate() {
            self.vars[i].desired = if k == 0 { r.centre_x() } else { r.centre_y() };
            self.vars[i].offset = 0.0;
            let b = self.new_block(Some(i));
            self.order.push(b);
        }
    }

    fn new_block(&mut self, v: Option<usize>) -> usize {
        let id = self.blocks.len();
        self.blocks.push(Blk {
            vars: Vec::new(),
            posn: 0.0,
            weight: 0.0,
            wposn: 0.0,
            deleted: false,
        });
        if let Some(v) = v {
            self.vars[v].offset = 0.0;
            self.add_variable(id, v);
        }
        id
    }

    fn add_variable(&mut self, b: usize, v: usize) {
        self.vars[v].block = b;
        self.blocks[b].vars.push(v);
        let w = self.vars[v].weight;
        self.blocks[b].weight += w;
        self.blocks[b].wposn += w * (self.vars[v].desired - self.vars[v].offset);
        self.blocks[b].posn = self.blocks[b].wposn / self.blocks[b].weight;
    }

    fn position(&self, v: usize) -> f64 {
        self.blocks[self.vars[v].block].posn + self.vars[v].offset
    }

    fn slack(&self, c: usize) -> f64 {
        self.position(self.cons[c].right) - self.cons[c].gap - self.position(self.cons[c].left)
    }

    pub(crate) fn new_constraint(&mut self, left: usize, right: usize, gap: f64) -> usize {
        let id = self.cons.len();
        self.cons.push(Con {
            left,
            right,
            gap,
            lm: 0.0,
            active: false,
        });
        self.vars[left].outs.push(id);
        self.vars[right].ins.push(id);
        id
    }

    /// `Block::desiredWeightedPosition` (block.cpp:95-101).
    fn desired_weighted_position(&self, b: usize) -> f64 {
        let mut wp = 0.0;
        for &v in &self.blocks[b].vars {
            wp += (self.vars[v].desired - self.vars[v].offset) * self.vars[v].weight;
        }
        wp
    }
    /// `Block::merge(Block *b, Constraint *c, double dist)`
    fn merge_into(&mut self, b: usize, other: usize, c: usize, dist: f64) {
        self.cons[c].active = true;
        self.blocks[b].wposn += self.blocks[other].wposn - dist * self.blocks[other].weight;
        self.blocks[b].weight += self.blocks[other].weight;
        self.blocks[b].posn = self.blocks[b].wposn / self.blocks[b].weight;
        let moved = std::mem::take(&mut self.blocks[other].vars);
        for v in moved {
            self.vars[v].block = b;
            self.vars[v].offset += dist;
            self.blocks[b].vars.push(v);
        }
        self.blocks[other].deleted = true;
    }

    /// `Block::merge(Block *b, Constraint *c)` — the dispatcher
    fn merge_across(&mut self, b: usize, other: usize, c: usize) {
        let dist = self.vars[self.cons[c].right].offset
            - self.vars[self.cons[c].left].offset
            - self.cons[c].gap;
        let l = self.vars[self.cons[c].left].block;
        let r = self.vars[self.cons[c].right].block;
        if self.blocks[b].vars.len() < self.blocks[other].vars.len() {
            self.merge_into(r, l, c, dist);
        } else {
            self.merge_into(l, r, c, -dist);
        }
    }

    fn can_follow_left(&self, b: usize, c: usize, last: Option<usize>) -> bool {
        self.vars[self.cons[c].left].block == b
            && self.cons[c].active
            && last != Some(self.cons[c].left)
    }

    fn can_follow_right(&self, b: usize, c: usize, last: Option<usize>) -> bool {
        self.vars[self.cons[c].right].block == b
            && self.cons[c].active
            && last != Some(self.cons[c].right)
    }

    fn reset_active_lm(&mut self, b: usize, v: usize, u: Option<usize>) {
        let outs = self.vars[v].outs.clone();
        for c in outs {
            if self.can_follow_right(b, c, u) {
                self.cons[c].lm = 0.0;
                self.reset_active_lm(b, self.cons[c].right, Some(v));
            }
        }
        let ins = self.vars[v].ins.clone();
        for c in ins {
            if self.can_follow_left(b, c, u) {
                self.cons[c].lm = 0.0;
                self.reset_active_lm(b, self.cons[c].left, Some(v));
            }
        }
    }

    fn compute_dfdv(
        &mut self,
        b: usize,
        v: usize,
        u: Option<usize>,
        min_lm: &mut Option<usize>,
    ) -> f64 {
        let mut dfdv = self.vars[v].weight * (self.position(v) - self.vars[v].desired);
        let outs = self.vars[v].outs.clone();
        for c in outs {
            if self.can_follow_right(b, c, u) {
                let sub = self.compute_dfdv(b, self.cons[c].right, Some(v), min_lm);
                self.cons[c].lm = sub;
                dfdv += sub;
                if min_lm.is_none() || self.cons[c].lm < self.cons[min_lm.unwrap()].lm {
                    *min_lm = Some(c);
                }
            }
        }
        let ins = self.vars[v].ins.clone();
        for c in ins {
            if self.can_follow_left(b, c, u) {
                let sub = self.compute_dfdv(b, self.cons[c].left, Some(v), min_lm);
                self.cons[c].lm = -sub;
                dfdv -= self.cons[c].lm;
                if min_lm.is_none() || self.cons[c].lm < self.cons[min_lm.unwrap()].lm {
                    *min_lm = Some(c);
                }
            }
        }
        dfdv
    }

    fn compute_dfdv_between(
        &mut self,
        b: usize,
        r: Option<usize>,
        v: usize,
        u: Option<usize>,
        dir: u8,
        changed_direction: bool,
    ) -> (f64, Option<usize>) {
        let mut changed = changed_direction;
        let mut r = r;
        let mut dfdv = self.vars[v].weight * (self.position(v) - self.vars[v].desired);
        let mut m: Option<usize> = None;
        let ins = self.vars[v].ins.clone();
        for c in ins {
            if self.can_follow_left(b, c, u) {
                if dir == 2 {
                    changed = true;
                }
                if Some(self.cons[c].left) == r {
                    r = None;
                    m = Some(c);
                }
                let p = self.compute_dfdv_between(b, r, self.cons[c].left, Some(v), 1, changed);
                self.cons[c].lm = -p.0;
                dfdv -= self.cons[c].lm;
                if r.is_some()
                    && let Some(ps) = p.1
                {
                    m = Some(ps);
                }
            }
        }
        let outs = self.vars[v].outs.clone();
        for c in outs {
            if self.can_follow_right(b, c, u) {
                if dir == 1 {
                    changed = true;
                }
                if Some(self.cons[c].right) == r {
                    r = None;
                    m = Some(c);
                }
                let p = self.compute_dfdv_between(b, r, self.cons[c].right, Some(v), 2, changed);
                self.cons[c].lm = p.0;
                dfdv += self.cons[c].lm;
                if r.is_some()
                    && let Some(ps) = p.1
                {
                    m = if changed && self.cons[c].lm < self.cons[ps].lm {
                        Some(c)
                    } else {
                        Some(ps)
                    };
                }
            }
        }
        (dfdv, m)
    }

    fn find_min_lm(&mut self, b: usize) -> Option<usize> {
        let first = self.blocks[b].vars[0];
        self.reset_active_lm(b, first, None);
        let mut min_lm = None;
        self.compute_dfdv(b, first, None, &mut min_lm);
        min_lm
    }

    fn find_min_lm_between(&mut self, b: usize, lv: usize, rv: usize) -> Option<usize> {
        let first = self.blocks[b].vars[0];
        self.reset_active_lm(b, first, None);
        self.compute_dfdv_between(b, Some(rv), lv, None, 0, false).1
    }

    fn populate_split_block(&mut self, old: usize, new: usize, v: usize, u: Option<usize>) {
        self.add_variable(new, v);
        let ins = self.vars[v].ins.clone();
        for c in ins {
            if self.can_follow_left(old, c, u) {
                self.populate_split_block(old, new, self.cons[c].left, Some(v));
            }
        }
        let outs = self.vars[v].outs.clone();
        for c in outs {
            if self.can_follow_right(old, c, u) {
                self.populate_split_block(old, new, self.cons[c].right, Some(v));
            }
        }
    }

    /// `Block::split(Block*&l, Block*&r, Constraint*c)`
    fn block_split(&mut self, b: usize, c: usize) -> (usize, usize) {
        self.cons[c].active = false;
        let l = self.new_block(None);
        let lv = self.cons[c].left;
        let rv = self.cons[c].right;
        self.populate_split_block(b, l, lv, Some(rv));
        let r = self.new_block(None);
        self.populate_split_block(b, r, rv, Some(lv));
        (l, r)
    }

    fn split_between(&mut self, b: usize, vl: usize, vr: usize) -> (usize, usize, usize) {
        let c = self
            .find_min_lm_between(b, vl, vr)
            .expect("a block is spanned by its active constraints");
        let (l, r) = self.block_split(b, c);
        self.blocks[b].deleted = true;
        (c, l, r)
    }

    fn block_cost(&self, b: usize) -> f64 {
        let mut c = 0.0;
        for &v in &self.blocks[b].vars {
            let diff = self.position(v) - self.vars[v].desired;
            c += self.vars[v].weight * diff * diff;
        }
        c
    }

    fn blocks_cost(&self) -> f64 {
        let mut c = 0.0;
        for &b in &self.order {
            c += self.block_cost(b);
        }
        c
    }

    fn cleanup(&mut self) {
        let blocks = &self.blocks;
        let mut i = 0;
        while i < self.order.len() {
            if blocks[self.order[i]].deleted {
                self.order.remove(i);
            } else {
                i += 1;
            }
        }
    }

    // -- IncVPSC -----------------------------------------------------------

    fn move_blocks(&mut self) {
        for i in 0..self.order.len() {
            let b = self.order[i];
            self.blocks[b].wposn = self.desired_weighted_position(b);
            self.blocks[b].posn = self.blocks[b].wposn / self.blocks[b].weight;
        }
    }

    fn most_violated(&self, l: &mut Vec<usize>) -> (f64, Option<usize>) {
        let mut min_slack = f64::MAX;
        let mut v = None;
        let mut delete_point = None;
        for (i, &c) in l.iter().enumerate() {
            let slack = self.slack(c);
            if slack < min_slack {
                min_slack = slack;
                v = Some(c);
                delete_point = Some(i);
            }
        }
        // the constraint list is not order dependent: move the last element
        // over the delete point and shrink
        if let Some(dp) = delete_point
            && min_slack < -TOL
        {
            let last = *l.last().unwrap();
            l[dp] = last;
            l.pop();
        }
        (min_slack, v)
    }

    fn split_blocks(&mut self, inactive: &mut Vec<usize>) {
        self.move_blocks();
        let mut i = 0;
        while i < self.order.len() {
            let b = self.order[i];
            if let Some(v) = self.find_min_lm(b)
                && self.cons[v].lm < -TOL
            {
                let b2 = self.vars[self.cons[v].left].block;
                let pos = self.blocks[b2].posn;
                let (l, r) = self.block_split(b2, v);
                self.blocks[l].posn = pos;
                self.blocks[r].posn = pos;
                self.blocks[l].wposn = self.blocks[l].posn * self.blocks[l].weight;
                self.blocks[r].wposn = self.blocks[r].posn * self.blocks[r].weight;
                self.order.push(l);
                self.order.push(r);
                self.blocks[b2].deleted = true;
                inactive.push(v);
            }
            i += 1;
        }
        self.cleanup();
    }

    fn satisfy(&mut self, inactive: &mut Vec<usize>, cs_all: &[usize]) {
        self.split_blocks(inactive);
        let mut split_ctr = 0;
        loop {
            let (slack, v) = self.most_violated(inactive);
            if !(slack < -TOL) {
                break;
            }
            let v = v.unwrap();
            let lb = self.vars[self.cons[v].left].block;
            let rb = self.vars[self.cons[v].right].block;
            if lb != rb {
                self.merge_across(lb, rb, v);
            } else {
                split_ctr += 1;
                assert!(
                    split_ctr <= 10000,
                    "neato: Cycle Error! (solve_VPSC.cpp:190 throws \
                     std::runtime_error; uncaught, the reference build SIGABRTs \
                     here, rc 134)"
                );
                let (c, l, r) = self.split_between(lb, self.cons[v].left, self.cons[v].right);
                inactive.push(c);
                self.merge_across(l, r, v);
                self.order.push(l);
            }
        }
        self.cleanup();
        for &c in cs_all {
            assert!(
                self.slack(c) >= -TOL,
                "neato: Unsatisfied constraint (solve_VPSC.cpp:208 throws \
                 std::runtime_error; uncaught, the reference build SIGABRTs \
                 here, rc 134)"
            );
        }
    }

    fn solve(&mut self, cs_all: &[usize]) {
        let mut inactive: Vec<usize> = cs_all.to_vec();
        for &c in &inactive {
            self.cons[c].active = false;
        }
        let mut cost = self.blocks_cost();
        loop {
            let lastcost = cost;
            self.satisfy(&mut inactive, cs_all);
            self.split_blocks(&mut inactive);
            cost = self.blocks_cost();
            if !((lastcost - cost).abs() > 0.0001) {
                break;
            }
        }
    }
}

// ------------------------------------------------- constraint generation

/// the scanline's ordering key: `CmpNodePos` — `(pos, pointer)`, with the
/// port's creation index standing in for the address.  The address is the
/// one place the reference's output depends on the heap (see the module
/// doc): creation order matches the reference when `GLIBC_TUNABLES` is set.
fn sl_key(cx: &[f64], i: usize) -> (f64, usize) {
    (cx[i], i)
}

fn sl_lower_bound(scan: &[usize], cx: &[f64], v: usize) -> usize {
    let key = sl_key(cx, v);
    let mut lo = 0;
    let mut hi = scan.len();
    while lo < hi {
        let mid = (lo + hi) / 2;
        if sl_key(cx, scan[mid]) < key {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    lo
}

/// insert into a `NodeSet` (ordered by `sl_key`, no duplicates)
fn ord_insert(set: &mut Vec<usize>, cx: &[f64], v: usize) {
    if let Some(at) = set.iter().position(|&u| sl_key(cx, u) == sl_key(cx, v)) {
        set[at] = v;
        return;
    }
    let at = set
        .iter()
        .position(|&u| sl_key(cx, u) > sl_key(cx, v))
        .unwrap_or(set.len());
    set.insert(at, v);
}

fn ord_remove(set: &mut Vec<usize>, v: usize) {
    if let Some(at) = set.iter().position(|&u| u == v) {
        set.remove(at);
    }
}

/// `getLeftNeighbours` (generate-constraints.cpp:87-102)
fn left_neighbours(scan: &[usize], at: usize, cx: &[f64], rs: &[Rect], v: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let mut i = at;
    while i != 0 {
        i -= 1;
        let u = scan[i];
        if rs[u].overlap_x(&rs[v]) <= 0.0 {
            ord_insert(&mut out, cx, u);
            return out;
        }
        if rs[u].overlap_x(&rs[v]) <= rs[u].overlap_y(&rs[v]) {
            ord_insert(&mut out, cx, u);
        }
    }
    out
}

/// `getRightNeighbours` (generate-constraints.cpp:103-118)
fn right_neighbours(scan: &[usize], at: usize, cx: &[f64], rs: &[Rect], v: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let mut i = at + 1;
    while i < scan.len() {
        let u = scan[i];
        if rs[u].overlap_x(&rs[v]) <= 0.0 {
            ord_insert(&mut out, cx, u);
            return out;
        }
        if rs[u].overlap_x(&rs[v]) <= rs[u].overlap_y(&rs[v]) {
            ord_insert(&mut out, cx, u);
        }
        i += 1;
    }
    out
}

impl Vpsc {
    /// `generateNonoverlapConstraints` (quad_prog_vpsc.c:359-...) for the
    /// no-cluster case `vpscAdjust` reaches.
    fn generate_nonoverlap(
        &mut self,
        nsize: &[(f64, f64)],
        coords: &mut [Vec<f32>; 2],
        k: usize,
        use_neighbour_lists: bool,
        gap: (f64, f64),
    ) -> Vec<usize> {
        let n = nsize.len();
        let mut nsize_scale: f32 = 1.0;
        if k == 0 {
            // grow a bit in the x dimension, so that if overlap is resolved
            // horizontally then it won't be considered overlapping vertically
            nsize_scale *= 1.0001f32;
        }
        let mut bb = Vec::with_capacity(n);
        for i in 0..n {
            let cx = coords[0][i] as f64;
            let cy = coords[1][i] as f64;
            let hw = nsize_scale as f64 * nsize[i].0 / 2.0;
            let hh = nsize_scale as f64 * nsize[i].1 / 2.0;
            bb.push(Rect {
                min_x: cx - hw - gap.0 / 2.0,
                max_x: cx + hw + gap.0 / 2.0,
                min_y: cy - hh - gap.1 / 2.0,
                max_y: cy + hh + gap.1 / 2.0,
            });
        }
        // "remove constraints from previous iteration" (quad_prog_vpsc.c:518-527):
        // C deletes the previous pass's overlap constraints, which leaves the
        // variables' in/out lists holding dangling pointers (deleteConstraint
        // does not unlink them).  The port models the intended removal instead:
        // the lists start each pass empty.  The old ids stay in `cons` unused.
        if !self.cons.is_empty() {
            for v in self.vars.iter_mut() {
                v.ins.clear();
                v.outs.clear();
            }
        }
        self.init_blocks(&bb, k);
        let vars: Vec<usize> = (0..n).collect();
        if k == 0 {
            self.generate_x(&bb, &vars, use_neighbour_lists)
        } else {
            self.generate_y(&bb, &vars)
        }
    }

    /// `generateXConstraints` (generate-constraints.cpp:146-222).  `vars[i]`
    /// is the variable the i-th rectangle drives — the identity for the
    /// overlap pass, a cluster member / dummy for the IPSEPCOLA generator.
    pub(crate) fn generate_x(
        &mut self,
        rs: &[Rect],
        vars: &[usize],
        use_neighbour_lists: bool,
    ) -> Vec<usize> {
        let n = rs.len();
        let mut cx = Vec::with_capacity(n);
        let mut events = Vec::with_capacity(2 * n);
        for i in 0..n {
            // generate-constraints.cpp:152 — the generator sets the desired
            // position itself
            self.vars[vars[i]].desired = rs[i].centre_x();
            cx.push(rs[i].centre_x());
            events.push(Event {
                ty: 0,
                idx: i,
                pos: rs[i].min_y,
            });
            events.push(Event {
                ty: 1,
                idx: i,
                pos: rs[i].max_y,
            });
        }
        std_sort(&mut events, &compare_events);

        let mut scan: Vec<usize> = Vec::new();
        let mut left_neigh: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut right_neigh: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut first_above: Vec<Option<usize>> = vec![None; n];
        let mut first_below: Vec<Option<usize>> = vec![None; n];
        let mut constraints: Vec<usize> = Vec::new();
        for e in events {
            let v = e.idx;
            if e.ty == 0 {
                let at = sl_lower_bound(&scan, &cx, v);
                scan.insert(at, v);
                if use_neighbour_lists {
                    let left = left_neighbours(&scan, at, &cx, rs, v);
                    let right = right_neighbours(&scan, at, &cx, rs, v);
                    left_neigh[v].clone_from(&left);
                    right_neigh[v].clone_from(&right);
                    for &u in &left {
                        ord_insert(&mut right_neigh[u], &cx, v);
                    }
                    for &u in &right {
                        ord_insert(&mut left_neigh[u], &cx, v);
                    }
                } else {
                    if at > 0 {
                        let u = scan[at - 1];
                        first_above[v] = Some(u);
                        first_below[u] = Some(v);
                    }
                    if at + 1 < scan.len() {
                        let u = scan[at + 1];
                        first_below[v] = Some(u);
                        first_above[u] = Some(v);
                    }
                }
            } else {
                // Close event
                if use_neighbour_lists {
                    for u in left_neigh[v].clone() {
                        let sep = (rs[v].width() + rs[u].width()) / 2.0;
                        let c = self.new_constraint(vars[u], vars[v], sep);
                        constraints.push(c);
                        ord_remove(&mut right_neigh[u], v);
                    }
                    for u in right_neigh[v].clone() {
                        let sep = (rs[v].width() + rs[u].width()) / 2.0;
                        let c = self.new_constraint(vars[v], vars[u], sep);
                        constraints.push(c);
                        ord_remove(&mut left_neigh[u], v);
                    }
                } else {
                    let l = first_above[v];
                    let r = first_below[v];
                    if let Some(l) = l {
                        let sep = (rs[v].width() + rs[l].width()) / 2.0;
                        let c = self.new_constraint(vars[l], vars[v], sep);
                        constraints.push(c);
                        first_below[l] = first_below[v];
                    }
                    if let Some(r) = r {
                        let sep = (rs[v].width() + rs[r].width()) / 2.0;
                        let c = self.new_constraint(vars[v], vars[r], sep);
                        constraints.push(c);
                        first_above[r] = first_above[v];
                    }
                }
                if let Some(at) = scan.iter().position(|&u| u == v) {
                    scan.remove(at);
                }
            }
        }
        constraints
    }

    /// `generateYConstraints` (generate-constraints.cpp:228-273).
    pub(crate) fn generate_y(&mut self, rs: &[Rect], vars: &[usize]) -> Vec<usize> {
        let n = rs.len();
        let mut cy = Vec::with_capacity(n);
        let mut events = Vec::with_capacity(2 * n);
        for i in 0..n {
            self.vars[vars[i]].desired = rs[i].centre_y();
            cy.push(rs[i].centre_y());
            events.push(Event {
                ty: 0,
                idx: i,
                pos: rs[i].min_x,
            });
            events.push(Event {
                ty: 1,
                idx: i,
                pos: rs[i].max_x,
            });
        }
        std_sort(&mut events, &compare_events);

        let mut scan: Vec<usize> = Vec::new();
        let mut first_above: Vec<Option<usize>> = vec![None; n];
        let mut first_below: Vec<Option<usize>> = vec![None; n];
        let mut constraints: Vec<usize> = Vec::new();
        for e in events {
            let v = e.idx;
            if e.ty == 0 {
                let at = sl_lower_bound(&scan, &cy, v);
                scan.insert(at, v);
                if at > 0 {
                    let u = scan[at - 1];
                    first_above[v] = Some(u);
                    first_below[u] = Some(v);
                }
                if at + 1 < scan.len() {
                    let u = scan[at + 1];
                    first_below[v] = Some(u);
                    first_above[u] = Some(v);
                }
            } else {
                let l = first_above[v];
                let r = first_below[v];
                if let Some(l) = l {
                    let sep = (rs[v].height() + rs[l].height()) / 2.0;
                    let c = self.new_constraint(vars[l], vars[v], sep);
                    constraints.push(c);
                    first_below[l] = first_below[v];
                }
                if let Some(r) = r {
                    let sep = (rs[v].height() + rs[r].height()) / 2.0;
                    let c = self.new_constraint(vars[v], vars[r], sep);
                    constraints.push(c);
                    first_above[r] = first_above[v];
                }
                if let Some(at) = scan.iter().position(|&u| u == v) {
                    scan.remove(at);
                }
            }
        }
        constraints
    }
}

/// The `IncVPSC` lifecycle the IPSEPCOLA environment drives: a fresh solver
/// instance over the current constraint set (`newIncVPSC`), then repeated
/// `satisfy()` calls from the majorization loop, or `solve()` for the static
/// overlap pass.  Variables persist across instances (C's `Variable*` array
/// outlives every `VPSC`), so the `ins`/`outs` lists survive too.
impl Vpsc {
    /// `newVariable(id, desiredPos, weight)` for a slot the solver's block
    /// set does not cover (the IPSEPCOLA cluster dummies and the temporary
    /// top-level variables the cluster constraints are remapped off).
    pub(crate) fn new_var(&mut self, desired: f64, weight: f64) -> usize {
        let id = self.vars.len();
        self.vars.push(Var {
            desired,
            weight,
            offset: 0.0,
            block: usize::MAX,
            ins: Vec::new(),
            outs: Vec::new(),
        });
        id
    }

    /// `setVariableDesiredPos`.
    pub(crate) fn set_desired(&mut self, i: usize, v: f64) {
        self.vars[i].desired = v;
    }

    /// `getVariablePos` — `block->posn + offset`.
    pub(crate) fn pos(&self, i: usize) -> f64 {
        self.position(i)
    }

    /// `IncVPSC::IncVPSC(n, vs, m, cs)`: one block per solver variable, its
    /// position seeded from the desired position, and every constraint
    /// inactive.
    pub(crate) fn new_inc(&mut self, solver_n: usize, cs: Vec<usize>) {
        self.blocks.clear();
        self.order.clear();
        self.block_time = 0;
        for i in 0..solver_n {
            self.vars[i].offset = 0.0;
            let b = self.new_block(Some(i));
            self.order.push(b);
        }
        for &c in &cs {
            self.cons[c].active = false;
        }
        self.inactive = cs.clone();
        self.cs = cs;
    }

    /// `satisfyVPSC` — `IncVPSC::satisfy()`, the incremental arm.
    pub(crate) fn satisfy_vpsc(&mut self) {
        let mut inactive = std::mem::take(&mut self.inactive);
        let cs_all = self.cs.clone();
        self.satisfy(&mut inactive, &cs_all);
        self.inactive = inactive;
    }

    /// `solveVPSC` — `IncVPSC::solve()`, the cost-descending arm.
    pub(crate) fn solve_vpsc(&mut self) {
        let cs_all = self.cs.clone();
        self.solve(&cs_all);
        self.inactive = cs_all;
    }

    /// `remapInConstraints(u, v, dgap)` (csolve_VPSC.cpp:95-103).
    pub(crate) fn remap_in(&mut self, u: usize, v: usize, dgap: f64) {
        let ins = std::mem::take(&mut self.vars[u].ins);
        for &c in &ins {
            self.cons[c].right = v;
            self.cons[c].gap += dgap;
            self.vars[v].ins.push(c);
        }
    }

    /// `remapOutConstraints(u, v, dgap)` (csolve_VPSC.cpp:104-112).
    pub(crate) fn remap_out(&mut self, u: usize, v: usize, dgap: f64) {
        let outs = std::mem::take(&mut self.vars[u].outs);
        for &c in &outs {
            self.cons[c].left = v;
            self.cons[c].gap += dgap;
            self.vars[v].outs.push(c);
        }
    }

    /// "remove constraints from previous iteration": C deletes the previous
    /// pass's overlap constraints without unlinking them, so the variables'
    /// in/out lists would hold dangling pointers; the port models the
    /// intended removal by dropping the links of every constraint at or
    /// after `from` (the global constraints keep theirs — they are never
    /// deleted).
    pub(crate) fn clear_links_from(&mut self, from: usize) {
        for v in self.vars.iter_mut() {
            v.ins.retain(|&c| c < from);
            v.outs.retain(|&c| c < from);
        }
    }
}

/// `vpscAdjust` (adjust.c:637-692): the `overlap=vpsc` arm of
/// `removeOverlapWith`.  C returns 0, so the caller's `didAdjust` stays 0.
pub fn vpsc_adjust(nodes: &[AdjustNode], positions: &mut [(f64, f64)], margin: &Expand) {
    let n = nodes.len();
    if n == 0 {
        return;
    }
    // `coords` is a float view of ND_pos, read from `positions` (which
    // normalize/simpleScale have already written) and not from the rows'
    // pre-normalize snapshots; the cast in and the cast back out are part
    // of the result
    let mut coords: [Vec<f32>; 2] = [
        positions.iter().map(|p| p.0 as f32).collect(),
        positions.iter().map(|p| p.1 as f32).collect(),
    ];
    let nsize: Vec<(f64, f64)> = nodes.iter().map(|r| (r.width_in, r.height_in)).collect();
    // `opt.gap` is the GAP, not the margin: twice the separation
    let gap = if margin.do_add {
        (2.0 * ps2inch(margin.x), 2.0 * ps2inch(margin.y))
    } else {
        let g = 2.0 * ps2inch(DFLT_MARGIN);
        (g, g)
    };
    // One solver over both passes: removeoverlaps reuses the same
    // CMajEnvVPSC, so the variables (and their in/out constraint lists)
    // survive into pass 1; only the blocks and the constraint set are new.
    let mut s = Vpsc::new(n);
    // pass 0 — x, with the neighbour-list heuristic
    let cs = s.generate_nonoverlap(&nsize, &mut coords, 0, true, gap);
    s.solve(&cs);
    for i in 0..n {
        coords[0][i] = s.position(i) as f32;
    }
    // pass 1 — y
    let cs = s.generate_nonoverlap(&nsize, &mut coords, 1, false, gap);
    s.solve(&cs);
    for i in 0..n {
        coords[1][i] = s.position(i) as f32;
    }
    for i in 0..n {
        positions[i] = (coords[0][i] as f64, coords[1][i] as f64);
    }
}
