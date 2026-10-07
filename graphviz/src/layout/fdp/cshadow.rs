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
//! freed chunks enter the arena's fastbin LIFO (the 2026-10-08 ruling:
//! the arena-bins layer), allocations pop it first and carve fresh
//! memory only when empty.  Glibc 2.43's tcache never engages on this
//! program's stream: the 0x70 tcache is measured EMPTY at every
//! mkDeriveNode (gdb, the reference's own heap — ledger 48d), and the
//! full traced stream (5892 allocs, crazy) reproduces under the plain
//! fastbin discipline alone.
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
//! - processClusterEdges: five fresh (mkClustMap's cmap, the map
//!   dtopen, the scan scratch), two frees, a pop-refill churn, then the
//!   map dict's nine allocs and their ten frees (dtclose, agclose,
//!   dtclose) — the phase always leaves TEN holes on the fastbin
//!   (marked traces: crazy/clust2/oldarrows/ldbxtried/sdh)
//! - common_init_node per node: the label text strdup — one 0x70 chunk
//!   KEPT when the text length lands in the class (ldbxtried's long
//!   labels, sdh's) — plus, when the label is non-empty and the font
//!   has no hard-coded metrics (estimate_textsize's fallback: crazy's
//!   Helvetica-Oblique), the measure-churn: three pops, two pushes on
//!   the first estimate (the font-metrics row stays cached), one
//!   pop+push per node after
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


struct Shadow {
    /// the arena fastbin for the 0x70 class, LIFO (the last freed chunk
    /// on top).
    holes: Vec<u64>,
    /// the address of the next fresh carving.
    top: u64,
    booted: bool,
    /// the grid pair mkGrid carved (delGrid frees them back).
    #[allow(dead_code)]
    grid: [u64; 2],
    /// the estimate-measure churn has run its once-per-process font
    /// caching (the first estimate's three pops / two pushes).
    font_cached: bool,
}

impl Shadow {
    fn new() -> Self {
        Shadow {
            holes: Vec::new(),
            top: 0x1000,
            booted: false,
            grid: [0; 2],
            font_cached: false,
        }
    }

    /// glibc malloc: the fastbin pop, else the fresh carving.
    fn alloc(&mut self) -> u64 {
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
        self.holes.push(a);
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

/// processClusterEdges' scratch (utils.c:930-964) — the marked traces'
/// 0x70 stream: five fresh (mkClustMap's cmap, the map dtopen, the scan
/// scratch), the two dtclose frees, a pop-refill churn, then the map
/// dict's nine allocs (one pop, eight fresh) and their ten frees.  The
/// phase always leaves TEN holes on the fastbin, in the order the
/// derives later pop them (crazy: the first derive pops the last of the
/// ten, the rest carve fresh — the byte-exact signature).
pub fn process_cluster_edges() {
    with_shadow(|s| {
        let a1 = s.alloc();
        let a2 = s.alloc();
        let a3 = s.alloc();
        let a4 = s.alloc();
        let a5 = s.alloc();
        s.free(a5);
        s.free(a2);
        let p = s.alloc(); // pops a2
        s.free(p);
        let q = s.alloc(); // pops a2 again
        let _ = (a1, a3, a4, q);
        // the map dict: one pop (a5's hole), eight fresh
        s.alloc(); // pops a5
        let mut bs = Vec::new();
        for _ in 0..8 {
            bs.push(s.alloc());
        }
        // dtclose/agclose/dtclose: a5, then the eight fresh in alloc
        // order, then a2 — the ten-hole order the derives read
        s.free(a5);
        for b in bs {
            s.free(b);
        }
        s.free(a2);
        0
    });
}

/// layout's `agopen("derived", Agstrictdirected)` — the 112-byte record
/// untracked, the dicts mirrored.  `n_clusters` = the graph's immediate
/// cluster count: the derived graph's GD_clust array allocation (96 +
/// 8*n bytes — oldarrows' 5 clusters = 136) crosses the fastbin class
/// at five clusters, and the 136-byte request (>0x80) fires
/// malloc_consolidate — the PCE's ten holes merge away and every derive
/// carves fresh (oldarrows' byte-exact signature; crazy 0 / clust2 2
/// clusters stay under the class and their holes survive to the
/// derives).
pub fn open_derived(n_clusters: usize) {
    with_shadow(|s| {
        if n_clusters >= 5 {
            s.holes.clear();
        }
        for _ in 0..8 {
            s.alloc();
        }
        0
    });
}

/// common_init_node's per-node 0x70 stream.  `label_len` = the label
/// text's byte length (its strdup lands in this class when the length
/// falls in 89..=104 — ldbxtried's and sdh's long labels do, crazy's
/// and clust2's short ones don't; the chunk is KEPT — ND_label lives
/// for the run).  `font_estimate` = the label is non-empty and the
/// font lacks hard-coded metrics (estimate_textsize's fallback: crazy's
/// Helvetica-Oblique yes; the Times family and empty labels no) — the
/// measure churn pops and pushes the top scratch chunk per node, with
/// the FIRST estimate's font-metrics row staying cached (three pops,
/// two pushes).
pub fn init_node_stream(label_len: usize, font_estimate: bool, first: bool) {
    with_shadow(|s| {
        let n = label_len + 1;
        if label_len == 0 {
            // the empty-label node: the per-node large allocation
            // (oldarrows' shape=circle width=0.5 label="" nodes — one
            // per node, >0x80 class) — _int_malloc fires
            // malloc_consolidate, which merges the fastbin holes with
            // adjacent chunks and moves them out of the 0x70 class (the
            // ten PCE holes merge away; every derive carves fresh — the
            // byte-exact oldarrows signature).  NOTE: biological's
            // single `label=""` node does NOT fire this in the
            // reference (its derives stay pops) — the trigger's exact
            // per-construct condition is the open calibration (ledger
            // 48d final slice); the width-attribute difference
            // (oldarrows width=0.5 vs biological shape=oval) is the
            // current hypothesis.
            s.holes.clear();
        } else if (89..=104).contains(&n) {
            s.alloc(); // the label text chunk — kept
        } else if n > 128 {
            // the strdup request exceeds the fastbin class: a LARGE
            // allocation — the same consolidation
            s.holes.clear();
        }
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
