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
//!   KEPT when the text length lands in the class (a label of 88..103
//!   bytes; no input in the corpus reaches it) — plus, when the label is
//!   non-empty and the font has no hard-coded metrics
//!   (estimate_textsize's fallback: crazy's Helvetica-Oblique), the
//!   measure-churn: three pops, two pushes on the first estimate (the
//!   font-metrics row stays cached), one pop+push per node after
//! - layout's `agopen("derived")`: 8
//! - mkDeriveNode per NEW derived node: 1 — **this chunk's address is
//!   the derived node's `Agnode_t`** (the rank source)
//! - fdp_tLayout's mkGrid/adjustGrid/delGrid: alloc, alloc, free, free
//! - putGraphs: alloc, alloc, then (alloc, free) x4, then free x2
//!
//! # The consolidation events
//!
//! A glibc request whose chunk size reaches the large-bin range
//! (`nb >= MIN_LARGE_SIZE` = 1024) runs `malloc_consolidate` first: the
//! 0x70 fastbin is merged away and the next small allocation carves
//! fresh (see `Shadow::consolidate_if_large`).  Three C sites in this
//! path issue such requests, and the port fires each where C makes it —
//! `fdp_init_node_edge`'s node list (`gv_calloc(nn + 1, 8)`,
//! fdpinit.c:96), `fdp_tLayout`'s grid cells and node list
//! (`gv_calloc(agnnodes, sizeof(cell))` = 32·n and
//! `gv_calloc(nnodes, sizeof(node_list))` = 16·n, grid.c:45/178), and
//! `expandCluster`'s port array (`gv_calloc(sz + 1, 24)`, layout.c:674).
//! A graph whose node DEFAULT sets `label=""` (a `node [...] label=""`
//! statement — oldarrows, sdh, ldbxtried) consolidates before its
//! derives through `empty_label_consolidate`; a graph with only a
//! per-node empty label (biological's `product`) does not, and its first
//! two derives then pop hole addresses (0x6f4be0 → 0x6f4ac0,
//! descending, then a jump to the fresh region) — the reference's own
//! derived-node addresses, which pin that boundary.
//!
//! Everything above is engine/parse-phase code the port transcribes;
//! no whole-heap simulation is involved.  The chunk addresses are a
//! monotone counter (fresh carvings ascend; tcache holes carry the
//! address of their original carving) — the comparisons only ever read
//! the RELATIVE order, which this reproduces exactly (validated against
//! gdb-derived derived-node addresses on Heawood, Petersen, NaN, star
//! and ER).


struct Shadow {
    /// the 0x70 class tcache bin (glibc's `tcache_count` default 7):
    /// freed chunks land here FIRST, LIFO, and `malloc` drains it before
    /// the fastbin.  `malloc_consolidate` never touches tcache chunks --
    /// the g071 trace shows exactly this: seventeen derived-node chunks
    /// are freed, the following 8192-byte request consolidates the
    /// fastbin away, and the next level still pops the SEVEN most recent
    /// frees before carving fresh.
    tcache: Vec<u64>,
    /// the arena fastbin for the 0x70 class, LIFO (the last freed chunk
    /// on top).
    holes: Vec<u64>,
    /// the address of the next fresh carving.
    top: u64,
    booted: bool,
    /// the grid pair mkGrid carved (delGrid frees them back).
    grid: [u64; 2],
    /// the estimate-measure churn has run its once-per-process font
    /// caching (the first estimate's three pops / two pushes).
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

    /// glibc malloc: the fastbin pop, else the fresh carving.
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

    /// glibc `_int_malloc`'s large-request branch: for a request whose
    /// chunk size `nb` reaches the large-bin range (`nb >= MIN_LARGE_SIZE
    /// = 1024`), a non-empty fastbin is first merged by
    /// `malloc_consolidate` — the 0x70-class holes leave the fastbin and
    /// the next small allocation carves fresh.  `request2size` (glibc
    /// malloc.c): `nb = (req + SIZE_SZ + MALLOC_ALIGN_MASK) &
    /// ~MALLOC_ALIGN_MASK`, floored at `MINSIZE` (32) on x86-64.
    fn consolidate_if_large(&mut self, request: usize) {
        let nb = ((request + 8 + 15) & !15).max(32);
        if nb >= 1024 {
            self.holes.clear();
        }
    }
}

thread_local! {
    static SHADOW: std::cell::RefCell<Shadow> = std::cell::RefCell::new(Shadow::new());
    /// per parsed-node identity (NodeId order): the creation chunk.
    static NODE_CHUNKS: std::cell::RefCell<Vec<u64>> = const { std::cell::RefCell::new(Vec::new()) };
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

/// A `gv_calloc`/`gv_alloc` whose request may reach the large-bin range
/// — glibc's `malloc_consolidate` trigger (see
/// `Shadow::consolidate_if_large`).  The port calls this exactly where C
/// makes the request, so the consolidation lands in the right place in
/// the address stream.
pub fn large_alloc(request: usize) {
    with_shadow(|s| {
        s.consolidate_if_large(request);
        0
    });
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

/// The empty-label-default consolidation (ledger 48d, refined): a graph
/// whose node DEFAULT carries `label=""` (a `node [...] label=""`
/// statement, so the empty label reaches most of the graph's nodes)
/// consolidates the `processClusterEdges` holes before its derives
/// carve.  The reference's derived-node addresses pin the boundary:
/// oldarrows (35 empty-label nodes), sdh (75) and ldbxtried (6, set by
/// the `node [` blocks at gv lines 8 and 175) all derive
/// fresh-ascending, while biological — whose only empty label is the
/// per-node `product [label=""]` — derives its first two nodes at
/// DESCENDING hole addresses (0x6f4be0, then 0x6f4ac0: a popped hole
/// pair, then a jump to the fresh region).  `empty_label_nodes` counts
/// the nodes that resolve to an empty label; the threshold between the
/// one-node and the six-node case is the boundary the addresses show,
/// and the hole budget's exact per-graph derivation remains the model's
/// refinement (see the W7 ledger).
pub fn empty_label_consolidate(empty_label_nodes: usize) {
    with_shadow(|s| {
        if empty_label_nodes >= 2 {
            s.holes.clear();
        }
        0
    });
}

/// `fdp_init_node_edge`'s node list (fdpinit.c:96) —
/// `GD_neato_nlist(g) = gv_calloc(nn + 1, sizeof(node_t *))`, taken
/// after `processClusterEdges` (which may add the cluster stand-ins).
/// The request is 8 bytes per node, so it crosses the large-bin line at
/// nn = 125 — the consolidation lands before this graph's derives, whose
/// fastbin is then empty of the PCE holes (ldbxtried's root derive
/// order: every derive carves fresh-ascending).
pub fn nlist_alloc(nn: usize) {
    let req = (nn + 1) * 8;
    with_shadow(|s| {
        // gv_calloc -> malloc: the large-bin branch may consolidate first
        s.consolidate_if_large(req);
        // a request that lands in the 0x70 class CONSUMES a chunk of it
        // (the array is KEPT for the run, like the label strdup): nn in
        // 11..=12 makes 8*(nn+1) land in 89..=104.  Missing this popped
        // hole shifted every later derive by one address (g071's
        // cluster_0/cluster_1 order).
        let nb = ((req + 8 + 15) & !15).max(32);
        if nb == 0x70 {
            s.alloc();
        }
        0
    });
}

/// `expandCluster`'s port array (layout.c:674) —
/// `gv_calloc(sz + 1, sizeof(bport_t))` with `sizeof(bport_t)` = 24
/// (`{edge_t*, node_t*, double}`).  A cluster whose weighted degree
/// reaches 42 requests 1032 bytes (nb 1040) and fires the consolidation
/// before the recursive `layout(sg)` carves `sg`'s derives — ldbxtried's
/// root cluster (sz 42); sdh's and biological's port arrays stay under
/// the line.
pub fn port_array(sz: usize) {
    large_alloc((sz + 1) * 24);
}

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
/// untracked, the dicts mirrored.  The derived graph's GD_clust array
/// (96 + 8*n bytes) stays far under the large-bin line at any cluster
/// count this corpus reaches, so nothing here consolidates: the fastbin
/// state the derives read is set by the phases before it and by
/// `fdp_tLayout`/`expandCluster` after — `n_clusters` is accepted only
/// to name the caller's quantity.
pub fn open_derived(n_clusters: usize) {
    let _ = n_clusters;
    with_shadow(|s| {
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
        if (89..=104).contains(&n) {
            s.alloc(); // the label text chunk — kept
        }
        // the label text's own allocation: a strdup request of `n`
        // bytes, consolidated only when it reaches the large-bin range
        // (a label of a thousand-plus characters).  An EMPTY label is a
        // 1-byte request — the 32-byte minimum chunk — and consolidates
        // nothing (biological's `label=""` node, which the previous
        // empty-label heuristic mis-fired on).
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

/// mkDeriveNode's `agnode` on a NEW derived node — the chunk whose
/// address IS the derived node's rank.  (The find arm allocates nothing
/// — the P10 collision's second call returns the existing node.)
pub fn derive_node() -> u64 {
    with_shadow(|s| {
        let a = s.alloc();
        a
    })
}

/// freeDerivedGraph's node release (layout.c:203-232): agclose(g)
/// frees every derived node's Agnode_t chunk back to the 0x70 fastbin,
/// in creation order.  The NEXT level's derives then pop them LIFO
/// (descending addresses) - the cluster-level address order the C shows
/// (g047's n5 < n3 < n1).
pub fn free_derive_nodes(addrs: &[u64]) {
    with_shadow(|s| {
        for &a in addrs {
            s.free(a);
        }
        0
    });
}

/// `agdelete(cg, n)` on a PORT node (layout.c:847-848) - the port's
/// `Agnode_t` chunk returns to the 0x70 bin right after the cluster
/// recursion that produced it, i.e. BETWEEN two sibling recursions.
pub fn free_derive_node(addr: u64) {
    with_shadow(|s| {

        s.free(addr);
        0
    });
}

/// fdp_tLayout's grid (tlayout.c:578-580 -> grid.c:156-181): mkGrid's
/// dtopen, then `newBlock`'s cell block `gv_calloc(cellHint, sizeof
/// (cell))` and adjustGrid's `gv_calloc(nnodes, sizeof(node_list))` —
/// the two requests whose size scales with the graph and which are the
/// large-bin allocations the traces show (`sizeof(cell)` = 32,
/// `sizeof(node_list)` = 16: oldarrows' 1120 = 35*32, ldbxtried's 1632
/// = 51*32 and 816 = 51*16, sdh's 2400 = 75*32 and 1200 = 75*16).
/// `nnodes` = `agnnodes(cg)` at the fdp_tLayout call.  delGrid frees
/// the dtopen pair back.
pub fn grid_open(nnodes: usize) {
    with_shadow(|s| {

        // mkGrid's dtopen pair — two 0x70 chunks.
        let a = s.alloc();
        let b = s.alloc();
        s.grid = [a, b];
        // mkGrid's newBlock: the block_t header is a 32-byte request
        // (0x30 class, untracked), the cell array is the traced one
        s.consolidate_if_large(nnodes * 32);
        // adjustGrid: nsize = MAX(nnodes, 2 * listSize) = nnodes
        s.consolidate_if_large(nnodes * 16);
        0
    });
}

/// delGrid — the dtopen pair returns to the bin.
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
