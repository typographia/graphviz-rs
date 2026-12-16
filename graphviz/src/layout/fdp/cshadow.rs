//! The C allocator shadow — the bounded glibc model behind layout.c's
struct Shadow {
    tcache: Vec<u64>,
    holes: Vec<u64>,
    top: u64,
    booted: bool,
    grid: [u64; 2],
    font_cached: bool,
}
impl Shadow {
    fn new() -> Self {
        Shadow {
            tcache: Vec::new(),
            holes: Vec::new(),
            top: 0x1000,
            booted: false,
            grid: [0; 2],
            font_cached: false,
        }
    }
    fn alloc(&mut self) -> u64 {
        if let Some(a) = self.tcache.pop() {
            return a;
        }
        if let Some(a) = self.holes.pop() {
            return a;
        }
        self.top += 0x120;
        self.top
    }
    fn free(&mut self, a: u64) {
        if a == 0 {
            return;
        }
        if self.tcache.len() < 7 {
            self.tcache.push(a);
        } else {
            self.holes.push(a);
        }
    }
    fn consolidate_if_large(&mut self, request: usize) {
        let nb = ((request + 8 + 15) & !15).max(32);
        if nb >= 1024 {
            self.holes.clear();
        }
    }
}
thread_local! {
static SHADOW: std::cell::RefCell<Shadow> = std::cell::RefCell::new(Shadow::new()); static NODE_CHUNKS: std::cell::RefCell<Vec<u64>> = const { std::cell::RefCell::new(Vec::new()) };
}
fn with_shadow(f: impl FnOnce(&mut Shadow) -> u64) -> u64 {
    SHADOW.with(|c| {
        let mut s = c.borrow_mut();
        if !s.booted {
            s.booted = true;
            for _ in 0..9 {
                s.alloc();
            }
        }
        f(&mut s)
    })
}
pub fn large_alloc(request: usize) {
    with_shadow(|s| {
        s.consolidate_if_large(request);
        0
    });
}
pub fn replay(events: &[crate::cgraph::model::ParseEvent]) {
    with_shadow(|s| {
        for e in events {
            match e {
                crate::cgraph::model::ParseEvent::GraphOpen => {
                    for _ in 0..8 {
                        s.alloc();
                    }
                }
                crate::cgraph::model::ParseEvent::SubgraphOpen => {
                    for _ in 0..8 {
                        s.alloc();
                    }
                }
                crate::cgraph::model::ParseEvent::Node(id) => {
                    let a = s.alloc();
                    NODE_CHUNKS.with(|c| {
                        let mut v = c.borrow_mut();
                        if v.len() <= *id {
                            v.resize(id + 1, 0);
                        }
                        v[*id] = a;
                    });
                }
            }
        }
        0
    });
}
pub fn new_node(id: usize) {
    with_shadow(|s| {
        let a = s.alloc();
        NODE_CHUNKS.with(|c| {
            let mut v = c.borrow_mut();
            if v.len() <= id {
                v.resize(id + 1, 0);
            }
            v[id] = a;
        });
        a
    });
}
pub fn del_node(id: usize) {
    let a = NODE_CHUNKS.with(|c| c.borrow_mut().get(id).copied().unwrap_or(0));
    if a != 0 {
        with_shadow(|s| {
            s.free(a);
            0
        });
    }
}
pub fn empty_label_consolidate(empty_label_nodes: usize) {
    with_shadow(|s| {
        if empty_label_nodes >= 2 {
            s.holes.clear();
        }
        0
    });
}
pub fn nlist_alloc(nn: usize) {
    let req = (nn + 1) * 8;
    with_shadow(|s| {
        s.consolidate_if_large(req);
        let nb = ((req + 8 + 15) & !15).max(32);
        if nb == 0x70 {
            s.alloc();
        }
        0
    });
}
pub fn port_array(sz: usize) {
    large_alloc((sz + 1) * 24);
}
pub fn process_cluster_edges() {
    with_shadow(|s| {
        let a1 = s.alloc();
        let a2 = s.alloc();
        let a3 = s.alloc();
        let a4 = s.alloc();
        let a5 = s.alloc();
        s.free(a5);
        s.free(a2);
        let p = s.alloc();
        s.free(p);
        let q = s.alloc();
        let _ = (a1, a3, a4, q);
        s.alloc();
        let mut bs = Vec::new();
        for _ in 0..8 {
            bs.push(s.alloc());
        }
        s.free(a5);
        for b in bs {
            s.free(b);
        }
        s.free(a2);
        0
    });
}
pub fn open_derived(n_clusters: usize) {
    let _ = n_clusters;
    with_shadow(|s| {
        for _ in 0..8 {
            s.alloc();
        }
        0
    });
}
pub fn init_node_stream(label_len: usize, font_estimate: bool, first: bool) {
    with_shadow(|s| {
        let n = label_len + 1;
        if (89..=104).contains(&n) {
            s.alloc();
        }
        s.consolidate_if_large(n);
        if font_estimate {
            if first && !s.font_cached {
                s.font_cached = true;
                s.alloc();
                let t1 = s.alloc();
                let t2 = s.alloc();
                s.free(t2);
                s.free(t1);
            } else {
                let t = s.alloc();
                s.free(t);
            }
        }
        0
    });
}
pub fn derive_node() -> u64 {
    with_shadow(|s| {
        let a = s.alloc();
        a
    })
}
pub fn free_derive_nodes(addrs: &[u64]) {
    with_shadow(|s| {
        for &a in addrs {
            s.free(a);
        }
        0
    });
}
pub fn free_derive_node(addr: u64) {
    with_shadow(|s| {
        s.free(addr);
        0
    });
}
pub fn grid_open(nnodes: usize) {
    with_shadow(|s| {
        let a = s.alloc();
        let b = s.alloc();
        s.grid = [a, b];
        s.consolidate_if_large(nnodes * 32);
        s.consolidate_if_large(nnodes * 16);
        0
    });
}
pub fn grid_close() {
    with_shadow(|s| {
        let [a, b] = s.grid;
        s.free(b);
        s.free(a);
        0
    });
}
pub fn put_graphs() {
    with_shadow(|s| {
        s.alloc();
        s.alloc();
        for _ in 0..4 {
            let a = s.alloc();
            s.free(a);
        }
        0
    });
}
