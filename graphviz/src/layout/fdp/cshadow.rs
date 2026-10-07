//! The C allocator shadow — the bounded glibc model behind layout.c's
//! pointer comparisons (controller ruling (b), 2026-10-07).
//!
//! # What this models
//!
//! `deriveGraph`'s edge-direction swap (`hd > tl`, layout.c:466-469) and
//! genPorts' walk direction (`n < other`, :634) compare **glibc heap
//! addresses** of the derived graph's nodes. The order is
//! deterministic per (binary, input) and byte-observable through the
//! force-accumulation order. The shadow replays the 0x70-class
//! (89..104-byte request) chunk stream — the class the derived nodes'
//! `Agnode_t` allocations land in (the 112-byte requests live in the
//! 0x80 class and never interact) — through glibc's tcache semantics:
//! freed chunks enter the per-size bin LIFO (cap 7), allocations pop it
//! first and carve fresh memory only when empty.
//!
//! # The mirrored stream (proven with an LD_PRELOAD malloc/free trace of
//! the reference build; the event vocabulary)
//!
//! - process boot: 9 fresh allocations (gvc's config graph + the font
//!   dict)
//! - per parsed graph (`agopen` in the parser): 8 (five dicts from
//!   agopen1, three from agmakedatadict)
//! - per subgraph open (parse clusters, `__clusternodes`, findCComp's
//!   components): 8
//! - per node creation (parse `agnode`, clustNode's stand-ins, mapN's
//!   recreated originals): 1
//! - graph_init per layout: none (its chunk is 112)
//! - processClusterEdges: alloc the two dtopen maps + the clg subgraph
//!   (1+1+8), then free them (dtclose, agclose, dtclose)
//! - common_init_node per node: none (make_label's chunk is 112)
//! - layout's `agopen("derived")`: 8
//! - mkDeriveNode per NEW derived node: 1 — **this chunk's address is
//!   the derived node's `Agnode_t`** (the rank source)
//! - fdp_tLayout's mkGrid/adjustGrid/delGrid: alloc, alloc, free, free
//! - putGraphs: alloc, alloc, then (alloc, free) x4, then free x2
//!
//! Everything above is engine/parse-phase code the port transcribes;
//! no whole-heap simulation is involved.  The chunk addresses are a
//! monotone counter (fresh carvings ascend; tcache holes carry the
//! address of their original carving) — the comparisons only ever read
//! the RELATIVE order, which this reproduces exactly (validated against
//! gdb-derived derived-node addresses on Heawood, Petersen, NaN, star
//! and ER).


const TCACHE_CAP: usize = 7;

struct Shadow {
    /// the 0x70-class tcache bin, LIFO (the last freed chunk first).
    bin: Vec<u64>,
    /// the address of the next fresh carving.
    top: u64,
    /// the tcache overflow: chunks freed while the bin was at its cap —
    /// glibc drops them to the fastbin, and the next malloc from that
    /// class DRAINS the fastbin back into the tcache (the _int_malloc
    /// fastbin refill, glibc >= 2.26), preserving push order.
    overflow: Vec<u64>,
    booted: bool,
    /// the grid pair mkGrid carved (delGrid frees them back).
    #[allow(dead_code)]
    grid: [u64; 2],
}

impl Shadow {
    fn new() -> Self {
        Shadow {
            bin: Vec::new(),
            overflow: Vec::new(),
            top: 0x1000,
            booted: false,
            grid: [0; 2],
        }
    }

    /// glibc malloc: drain the fastbin into an empty tcache, then pop.
    fn alloc(&mut self) -> u64 {
        if self.bin.is_empty() && !self.overflow.is_empty() {
            // the fastbin refill: the overflow chunks join the tcache in
            // push order (the last push ends on top)
            self.bin.append(&mut self.overflow);
        }
        if let Some(a) = self.bin.pop() {
            return a;
        }
        self.top += 0x120;
        self.top
    }

    fn free(&mut self, a: u64) {
        if a == 0 {
            return;
        }
        if self.bin.len() < TCACHE_CAP {
            self.bin.push(a);
        } else {
            self.overflow.push(a);
        }
    }
}

thread_local! {
    static SHADOW: std::cell::RefCell<Shadow> = std::cell::RefCell::new(Shadow::new());
    /// per parsed-node identity (NodeId order): the creation chunk.
    static NODE_CHUNKS: std::cell::RefCell<Vec<u64>> = std::cell::RefCell::new(Vec::new());
}

fn with_shadow(f: impl FnOnce(&mut Shadow) -> u64) -> u64 {
    SHADOW.with(|c| {
        let mut s = c.borrow_mut();
        if !s.booted {
            s.booted = true;
            // the process boot: gvc's config graph (1 + 8) + the font dict
            for _ in 0..9 {
                s.alloc();
            }
        }
        f(&mut s)
    })
}

/// The 0x70 class's chunk address for a NEW derived node, in allocation
/// order (the port calls this exactly where mkDeriveNode's agnode runs).
#[allow(dead_code)]
pub fn derive_node_addr() -> u64 {
    derive_node()
}

/// Replay a parsed graph's allocation-order events (the parser's
/// record).  The boot replays lazily on the first call.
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

/// The boot replay + `agopen` of a parsed/main graph: the 112-byte graph
/// record is the 0x80 class (untracked); the dicts are 8 fresh-or-reused
/// 0x70 chunks.
#[allow(dead_code)]
pub fn open_graph() {
    with_shadow(|s| {
        for _ in 0..8 {
            s.alloc();
        }
        0
    });
}

/// `agsubg` — every subgraph open (the parse's clusters,
/// processClusterEdges' `__clusternodes`, findCComp's components).
#[allow(dead_code)]
pub fn open_subgraph() {
    with_shadow(|s| {
        for _ in 0..8 {
            s.alloc();
        }
        0
    });
}

/// `agnode` on a NEW node — one 0x70 chunk.  `id` is the port's parse
/// order (the chunk is remembered for the deletion free).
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

/// `agdelnode` — the node's creation chunk returns to the bin.
pub fn del_node(id: usize) {
    let a = NODE_CHUNKS.with(|c| c.borrow_mut().get(id).copied().unwrap_or(0));
    if a != 0 {
        with_shadow(|s| {
            s.free(a);
            0
        });
    }
}

/// `graph_init` per layout — its 112-byte chunk is untracked.
#[allow(dead_code)]
pub fn graph_init() {}

/// processClusterEdges' scratch: the two dtopen maps + the clg subgraph,
/// then their frees (dtclose, agclose, dtclose — utils.c:952-963).
pub fn process_cluster_edges() {
    with_shadow(|s| {
        let map = s.alloc();
        let cmap = s.alloc();
        let mut clg = Vec::new();
        for _ in 0..8 {
            clg.push(s.alloc());
        }
        s.free(map);
        for a in clg {
            s.free(a);
        }
        s.free(cmap);
        0
    });
}

/// layout's `agopen("derived", Agstrictdirected)` — the 112-byte record
/// untracked, the dicts mirrored.
pub fn open_derived() {
    with_shadow(|s| {
        for _ in 0..8 {
            s.alloc();
        }
        0
    });
}

/// mkDeriveNode's `agnode` on a NEW derived node — the chunk whose
/// address IS the derived node's rank.  (The find arm allocates nothing
/// — the P10 collision's second call returns the existing node.)
pub fn derive_node() -> u64 {
    with_shadow(|s| {
        let a = s.alloc();
        if std::env::var("W7_DEBUG_SHADOW").is_ok() {
            eprintln!("CSHADOW|derive {a:#x}");
        }
        a
    })
}

/// findCComp's component subgraphs.
#[allow(dead_code)]
pub fn open_component() {
    open_subgraph();
}

/// fdp_tLayout's grid: mkGrid's dtopen + adjustGrid's arena (grid.c:
/// 156-181); delGrid frees the pair back.
#[allow(dead_code)]
pub fn grid_open() {
    with_shadow(|s| {
        let a = s.alloc();
        let b = s.alloc();
        s.grid = [a, b];
        0
    });
}

#[allow(dead_code)]
pub fn grid_close() {
    with_shadow(|s| {
        let [a, b] = s.grid;
        s.free(b);
        s.free(a);
        0
    });
}

/// putGraphs' polyomino scratch (pack.c's genPoly cells + the dtopens):
/// alloc x2, then (alloc, free) x4, then free x2 — the traced order.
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
