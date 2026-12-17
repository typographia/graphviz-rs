//! The label-placement R-tree — `lib/label/{index.c,node.c,split.q.c,
pub const NUMDIMS: usize = 2;
pub const NODECARD: usize = 64;
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LRect {
    pub b: [f64; 2 * NUMDIMS],
}
impl LRect {
    fn zeroed() -> LRect {
        LRect {
            b: [0.0; 2 * NUMDIMS],
        }
    }
    fn null() -> LRect {
        let mut r = LRect {
            b: [0.0; 2 * NUMDIMS],
        };
        r.b[0] = 1.0;
        r.b[NUMDIMS] = -1.0;
        r
    }
    fn undefined(&self) -> bool {
        self.b[0] > self.b[NUMDIMS]
    }
}
fn rect_area(r: &LRect) -> u64 {
    if r.undefined() {
        return 0;
    }
    let mut area: u64 = 1;
    for i in 0..NUMDIMS {
        let dim = (r.b[i + NUMDIMS] - r.b[i]) as u64;
        if dim == 0 {
            return 0;
        }
        if u64::MAX / dim < area {
            panic!("label: area too large for rtree (rectangle.c:88)");
        }
        area *= dim;
    }
    area
}
fn combine_rect(r: &LRect, rr: &LRect) -> LRect {
    let mut new = LRect::zeroed();
    if r.undefined() {
        return *rr;
    }
    if rr.undefined() {
        return *r;
    }
    for i in 0..NUMDIMS {
        new.b[i] = r.b[i].min(rr.b[i]);
        let j = i + NUMDIMS;
        new.b[j] = r.b[j].min(rr.b[j]);
    }
    new
}
fn overlap(r: &LRect, s: &LRect) -> bool {
    for i in 0..NUMDIMS {
        if r.b[i] > s.b[i + NUMDIMS] || s.b[i] > r.b[i + NUMDIMS] {
            return false;
        }
    }
    true
}
#[derive(Clone)]
struct Branch {
    rect: LRect,
    child: Option<Box<Node>>,
    data: Option<usize>,
}
impl Branch {
    fn init() -> Branch {
        Branch {
            rect: LRect::zeroed(),
            child: None,
            data: None,
        }
    }
}
#[derive(Clone)]
struct Node {
    count: usize,
    level: i32,
    branch: Vec<Branch>,
}
impl Branch {
    fn occupied(&self) -> bool {
        self.child.is_some() || self.data.is_some()
    }
}
impl Node {
    fn new() -> Node {
        Node {
            count: 0,
            level: -1,
            branch: (0..NODECARD).map_collect(|_| Branch::init()),
        }
    }
    fn cover(&self) -> LRect {
        let mut r = LRect::zeroed();
        let mut flag = true;
        for b in &self.branch {
            if b.occupied() {
                if flag {
                    r = b.rect;
                    flag = false;
                } else {
                    r = combine_rect(&r, &b.rect);
                }
            }
        }
        r
    }
    fn pick_branch(&self, r: &LRect) -> usize {
        let mut best = 0usize;
        let mut best_incr: u64 = 0;
        let mut best_area: u64 = 0;
        let mut best_set = false;
        for i in 0..NODECARD {
            if self.branch[i].occupied() {
                let rr = &self.branch[i].rect;
                let area = rect_area(rr);
                let rect = combine_rect(r, rr);
                let increase = rect_area(&rect).wrapping_sub(area);
                if !best_set || increase < best_incr {
                    best = i;
                    best_area = area;
                    best_incr = increase;
                    best_set = true;
                } else if increase == best_incr && area < best_area {
                    best = i;
                    best_area = area;
                    best_incr = increase;
                }
            }
        }
        best
    }
}
struct RtSplit {
    branch_buf: Vec<Branch>,
    cover_split: Option<LRect>,
    cover_split_area: u64,
    count: [usize; 2],
    cover: [LRect; 2],
    area: [u64; 2],
    taken: Vec<bool>,
    partition: Vec<i32>,
}
impl Default for RtSplit {
    fn default() -> Self {
        RtSplit {
            branch_buf: Vec::new(),
            cover_split: None,
            cover_split_area: 0,
            count: [0, 0],
            cover: [LRect::zeroed(), LRect::zeroed()],
            area: [0, 0],
            taken: Vec::new(),
            partition: Vec::new(),
        }
    }
}
impl RtSplit {
    fn get_branches(&mut self, n: &mut Node, b: Branch) {
        self.branch_buf.clone_from(&n.branch);
        self.branch_buf.push(b);
        let mut cover = self.branch_buf[0].rect;
        for i in 1..=NODECARD {
            cover = combine_rect(&cover, &self.branch_buf[i].rect);
        }
        self.cover_split_area = rect_area(&cover);
        self.cover_split = Some(cover);
        *n = Node::new();
    }
    fn classify(&mut self, i: usize, group: usize) {
        assert!(!self.taken[i]);
        self.partition[i] = group as i32;
        self.taken[i] = true;
        if self.count[group] == 0 {
            self.cover[group] = self.branch_buf[i].rect;
        } else {
            self.cover[group] = combine_rect(&self.branch_buf[i].rect, &self.cover[group]);
        }
        self.area[group] = rect_area(&self.cover[group]);
        self.count[group] += 1;
    }
    fn pick_seeds(&mut self) {
        let mut seed0 = 0usize;
        let mut seed1 = 0usize;
        let mut area = [0u64; NODECARD + 1];
        for i in 0..=NODECARD {
            area[i] = rect_area(&self.branch_buf[i].rect);
        }
        let mut worst: u64 = 0;
        for i in 0..NODECARD {
            for j in (i + 1)..=NODECARD {
                let rect = combine_rect(&self.branch_buf[i].rect, &self.branch_buf[j].rect);
                let waste = rect_area(&rect).wrapping_sub(area[i]).wrapping_sub(area[j]);
                if waste > worst {
                    worst = waste;
                    seed0 = i;
                    seed1 = j;
                }
            }
        }
        self.classify(seed0, 0);
        self.classify(seed1, 1);
    }
    fn method_zero(&mut self) {
        self.count = [0, 0];
        self.cover = [LRect::null(), LRect::null()];
        self.area = [0, 0];
        self.taken = vec![false; NODECARD + 1];
        self.partition = vec![-1; NODECARD + 1];
        self.pick_seeds();
        while self.count[0] + self.count[1] < NODECARD + 1
            && self.count[0] < NODECARD + 1
            && self.count[1] < NODECARD + 1
        {
            let mut biggest_diff_set = false;
            let mut biggest_diff: u64 = 0;
            let mut chosen = 0usize;
            let mut better_group = 0usize;
            for i in 0..=NODECARD {
                if !self.taken[i] {
                    let r = self.branch_buf[i].rect;
                    let rect = combine_rect(&r, &self.cover[0]);
                    let growth0 = rect_area(&rect).wrapping_sub(self.area[0]);
                    let rect = combine_rect(&r, &self.cover[1]);
                    let growth1 = rect_area(&rect).wrapping_sub(self.area[1]);
                    let diff;
                    let group;
                    if growth1 >= growth0 {
                        diff = growth1.wrapping_sub(growth0);
                        group = 0usize;
                    } else {
                        diff = growth0.wrapping_sub(growth1);
                        group = 1usize;
                    }
                    if !biggest_diff_set || diff > biggest_diff {
                        biggest_diff = diff;
                        biggest_diff_set = true;
                        chosen = i;
                        better_group = group;
                    } else if diff == biggest_diff && self.count[group] < self.count[better_group] {
                        chosen = i;
                        better_group = group;
                    }
                }
            }
            self.classify(chosen, better_group);
        }
        if self.count[0] + self.count[1] < NODECARD + 1 {
            let mut group = 0usize;
            if self.count[0] > NODECARD {
                group = 1;
            }
            for i in 0..=NODECARD {
                if !self.taken[i] {
                    self.classify(i, group);
                }
            }
        }
    }
    fn load_nodes(&self) -> (Vec<Branch>, Vec<Branch>) {
        let mut n = Vec::new();
        let mut q = Vec::new();
        for i in 0..=NODECARD {
            match self.partition[i] {
                0 => n.push(self.branch_buf[i].clone()),
                1 => q.push(self.branch_buf[i].clone()),
                _ => {}
            }
        }
        (n, q)
    }
}
fn add_branch(rtp: &mut RtSplit, n: &mut Node, b: Branch) -> Option<Box<Node>> {
    if n.count < NODECARD {
        for slot in n.branch.iter_mut() {
            if !slot.occupied() {
                *slot = b;
                n.count += 1;
                break;
            }
        }
        None
    } else {
        let level = n.level;
        rtp.get_branches(n, b);
        rtp.method_zero();
        let (nb, nq) = rtp.load_nodes();
        let mut nn = Box::new(Node::new());
        nn.level = level;
        n.level = level;
        for br in nb {
            let slot = n.branch.iter_mut().find(|s| !s.occupied()).expect("room");
            *slot = br;
            n.count += 1;
        }
        for br in nq {
            let slot = nn.branch.iter_mut().find(|s| !s.occupied()).expect("room");
            *slot = br;
            nn.count += 1;
        }
        debug_assert_eq!(n.count + nn.count, NODECARD + 1);
        Some(nn)
    }
}
pub struct LabelIndex {
    root: Box<Node>,
    split: RtSplit,
}
impl Default for LabelIndex {
    fn default() -> Self {
        Self::new()
    }
}
impl LabelIndex {
    pub fn new() -> LabelIndex {
        let mut root = Box::new(Node::new());
        root.level = 0;
        LabelIndex {
            root,
            split: RtSplit::default(),
        }
    }
    pub fn insert(&mut self, rect: LRect, data: usize) {
        let mut root = std::mem::replace(&mut self.root, Box::new(Node::new()));
        let newnode = self.insert2(rect, data, &mut root, 0);
        self.root = root;
        if let Some(n2) = newnode {
            let old = std::mem::replace(&mut self.root, Box::new(Node::new()));
            let mut newroot = Box::new(Node::new());
            newroot.level = old.level + 1;
            let b0 = Branch {
                rect: old.cover(),
                child: Some(old),
                data: None,
            };
            add_branch(&mut self.split, &mut newroot, b0);
            let b1 = Branch {
                rect: n2.cover(),
                child: Some(n2),
                data: None,
            };
            add_branch(&mut self.split, &mut newroot, b1);
            self.root = newroot;
        }
    }
    fn insert2(&mut self, rect: LRect, data: usize, n: &mut Node, level: i32) -> Option<Box<Node>> {
        if n.level > level {
            let i = n.pick_branch(&rect);
            let child = n.branch[i].child.as_mut().expect("branch child");
            let n2 = self.insert2(rect, data, child, level);
            if let Some(n2) = n2 {
                n.branch[i].rect = child.cover();
                let b = Branch {
                    rect: n2.cover(),
                    child: Some(n2),
                    data: None,
                };
                let mut split = std::mem::take(&mut self.split);
                let extra = add_branch(&mut split, n, b);
                self.split = split;
                return extra;
            }
            n.branch[i].rect = combine_rect(&rect, &n.branch[i].rect);
            None
        } else if n.level == level {
            let b = Branch {
                rect,
                child: None,
                data: Some(data),
            };
            let mut split = std::mem::take(&mut self.split);
            let extra = add_branch(&mut split, n, b);
            self.split = split;
            extra
        } else {
            unreachable!("rtree insert below the leaf level")
        }
    }
    pub fn search(&self, rect: &LRect) -> Vec<usize> {
        let mut out = Vec::new();
        search_node(&self.root, rect, &mut out);
        out
    }
}
fn search_node(n: &Node, rect: &LRect, out: &mut Vec<usize>) {
    if n.level > 0 {
        for b in &n.branch {
            if b.child.is_some() && overlap(rect, &b.rect) {
                search_node(b.child.as_ref().expect("branch child"), rect, out);
            }
        }
    } else {
        let mut matches = Vec::new();
        for b in &n.branch {
            if b.occupied() && overlap(rect, &b.rect) {
                matches.push(b.data.expect("leaf data"));
            }
        }
        for m in matches.into_iter().rev() {
            out.push(m);
        }
    }
}
use crate::common::iter::IteratorExt as _;
