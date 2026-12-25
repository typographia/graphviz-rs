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
pub(crate) struct Scratch {
    shadow: Shadow,
    node_chunks: Vec<u64>,
}
impl Scratch {
    pub(crate) fn new() -> Self {
        Scratch {
            shadow: Shadow::new(),
            node_chunks: Vec::new(),
        }
    }
    fn with_shadow<R>(&mut self, f: impl FnOnce(&mut Shadow, &mut Vec<u64>) -> R) -> R {
        if !self.shadow.booted {
            self.shadow.booted = true;
            for _ in 0..9 {
                self.shadow.alloc();
            }
        }
        f(&mut self.shadow, &mut self.node_chunks)
    }
    pub(crate) fn large_alloc(&mut self, request: usize) {
        self.with_shadow(|s, _| {
            s.consolidate_if_large(request);
            0
        });
    }
    pub(crate) fn replay(&mut self, events: &[crate::cgraph::model::ParseEvent]) {
        self.with_shadow(|s, chunks| {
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
                        if chunks.len() <= *id {
                            chunks.resize(id + 1, 0);
                        }
                        chunks[*id] = a;
                    }
                }
            }
            0
        });
    }
    pub(crate) fn new_node(&mut self, id: usize) {
        self.with_shadow(|s, chunks| {
            let a = s.alloc();
            if chunks.len() <= id {
                chunks.resize(id + 1, 0);
            }
            chunks[id] = a;
            a
        });
    }
    pub(crate) fn del_node(&mut self, id: usize) {
        let a = self.node_chunks.get(id).copied().unwrap_or(0);
        if a != 0 {
            self.with_shadow(|s, _| {
                s.free(a);
                0
            });
        }
    }
    pub(crate) fn empty_label_consolidate(&mut self, empty_label_nodes: usize) {
        self.with_shadow(|s, _| {
            if empty_label_nodes >= 2 {
                s.holes.clear();
            }
            0
        });
    }
    pub(crate) fn nlist_alloc(&mut self, nn: usize) {
        let req = (nn + 1) * 8;
        self.with_shadow(|s, _| {
            s.consolidate_if_large(req);
            let nb = ((req + 8 + 15) & !15).max(32);
            if nb == 0x70 {
                s.alloc();
            }
            0
        });
    }
    pub(crate) fn port_array(&mut self, sz: usize) {
        self.large_alloc((sz + 1) * 24);
    }
    pub(crate) fn process_cluster_edges(&mut self) {
        self.with_shadow(|s, _| {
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
    pub(crate) fn open_derived(&mut self, n_clusters: usize) {
        let _ = n_clusters;
        self.with_shadow(|s, _| {
            for _ in 0..8 {
                s.alloc();
            }
            0
        });
    }
    pub(crate) fn init_node_stream(&mut self, label_len: usize, font_estimate: bool, first: bool) {
        self.with_shadow(|s, _| {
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
    pub(crate) fn derive_node(&mut self) -> u64 {
        self.with_shadow(|s, _| s.alloc())
    }
    pub(crate) fn free_derive_nodes(&mut self, addrs: &[u64]) {
        self.with_shadow(|s, _| {
            for &a in addrs {
                s.free(a);
            }
            0
        });
    }
    pub(crate) fn free_derive_node(&mut self, addr: u64) {
        self.with_shadow(|s, _| {
            s.free(addr);
            0
        });
    }
    pub(crate) fn grid_open(&mut self, nnodes: usize) {
        self.with_shadow(|s, _| {
            let a = s.alloc();
            let b = s.alloc();
            s.grid = [a, b];
            s.consolidate_if_large(nnodes * 32);
            s.consolidate_if_large(nnodes * 16);
            0
        });
    }
    pub(crate) fn grid_close(&mut self) {
        self.with_shadow(|s, _| {
            let [a, b] = s.grid;
            s.free(b);
            s.free(a);
            0
        });
    }
    pub(crate) fn put_graphs(&mut self) {
        self.with_shadow(|s, _| {
            s.alloc();
            s.alloc();
            for _ in 0..4 {
                let a = s.alloc();
                s.free(a);
            }
            0
        });
    }
}
