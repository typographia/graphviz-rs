//! The fdp layout engine (M2 W7) — `lib/fdpgen` behind the P25
//! [`LayoutEngine`] trait.  One Rust file per C file (the AD-4 law):
//! [`layout`] = layout.c, [`init`] = fdpinit.c, [`tlayout`] = tlayout.c,
//! [`xlayout`] = xlayout.c, [`grid`] = grid.c, [`comp`] = comp.c,
//! [`clusteredges`] = clusteredges.c; [`clustmap`] transcribes the
//! cluster-edge round trip fdp alone reaches (utils.c:703-1074 — fdp is
//! the only processClusterEdges caller in 16.1.0).  The router, overlap,
//! pack and postproc stages consume the LANDED W5 stack
//! (`layout::neato::*`, `layout::support::*`, `common::*`) at fdp's call
//! shape — never a fork.
//!
//! # The per-run record image
//!
//! C hangs fdpgen's state off the cgraph records (`Agnodeinfo_t` /
//! `Agedgeinfo_t` / `gdata`): `ND_pos`, `ND_pinned`, `ND_id`, the
//! `DNODE`/`PARENT` pair (two of the dot fields, fdp.h:65-66), `PORTS`,
//! `BB`, `LEVEL`, `GPARENT`.  Rust models every one of those as an
//! engine-owned side table keyed by the root's [`NodeId`] (design §3.1 —
//! the Osage exemplar), so the values die with the run exactly like C's
//! `fdp_cleanup`.  The scratch `derived` graph (layout.c:394,
//! `agopen("derived", Agstrictdirected)`) is a standalone
//! [`Graph::new`] value — the dot rank precedent — with its own side
//! tables; its `NodeId`s are its own node_table indices, and the C
//! **pointer-order** comparisons (`hd > tl` at layout.c:466-469, `n <
//! other` at :634) run on those indices (creation order is the port's
//! stand-in for malloc address order — fresh-node allocations ascend;
//! probed byte-identical on the multiedge-port corpus shape).
//!
//! # RNG
//!
//! The same three-stream contract as neato (rng-contract.allium): the
//! engine takes LOCAL copies of the process `drand48`/`rand()` streams at
//! entry and stores them back at the exit ([`ProcessStreams`], the neato
//! `engine.rs` pattern).  `drand48` is reseeded per `fdp_tLayout` call
//! (initPositions, tlayout.c:487); `rand()` is never reseeded by fdp and
//! only feeds the coincidence jitter loops.
//!
//! # Crash corners (rulings R1/R2)
//!
//! Two reference SIGABRTs (rc 134) are transcribed verbatim with their
//! LIVE asserts as loud named aborts (rc 101): the cluster-name collision
//! (`mkDeriveNode`'s find-or-create double-assigns `ND_id`;
//! comp.c:70-131 + util/bitarray.h:66 trip the bounds assert) and the
//! splines=compound cluster edge (compoundEdges' `LIST_FRONT` on an empty
//! obstacle list, clusteredges.c:227 + util/list.c:211).  Never a silent
//! fallback; the test-only pins carry the reference's rc 134 as the
//! missing byte oracle.

pub(crate) mod clusteredges;
pub(crate) mod cshadow;
pub(crate) mod clustmap;
pub(crate) mod comp;
pub(crate) mod grid;
pub(crate) mod init;
pub(crate) mod layout;
pub(crate) mod post;
pub(crate) mod tlayout;
pub(crate) mod xlayout;

use crate::cgraph::model::{Graph, NodeId};
use crate::common::rng::{GlibcRand, Lcg48};
use crate::layout::{DiagLevel, LayoutCtx, LayoutFailure};

/// const.h:142 — `CL_OFFSET` (the pack margin default is half of it,
/// layout.c:951; the cluster margin default is the whole, layout.c:136).
pub(crate) const CL_OFFSET: i32 = 8;

/// macros.h:27-28 — `XPAD`/`YPAD` ride `GAP` (4): `PAD(d)` adds `4*GAP`
/// to x and `2*GAP` to y (input.c:893).
pub(crate) const GAP: f64 = 4.0;

/// macros.h:18 — `hasPos(n)`: `ND_pinned > 0`.
#[inline]
pub(crate) fn has_pos(pinned: u8) -> bool {
    pinned > 0
}

/// P_SET/P_FIX/P_PIN (const.h:247-249) — the same ints the neato family
/// pins; re-exported so the fdp readers use one spelling.
pub(crate) use crate::layout::neato::state::{P_FIX, P_PIN, P_SET};

/// `fdp_parms` (globals.c:22-35): C's process static, written by the CLI's
/// `-L` parse (args.c:150-198) and read by the engine.  The port carries
/// it in a thread-local the CLI fills before `Job::layout` (the
/// `set_reduce` precedent, cli.rs's `-x` arm); the default is the static
/// initializer, so an engine called without a CLI run sees C's defaults.
pub fn set_fdp_parms(p: crate::cli::FdpParams) {
    FDP_PARMS.with(|c| *c.borrow_mut() = p);
}

/// The current `fdp_parms` copy (C's process static read).
pub fn fdp_parms() -> crate::cli::FdpParams {
    FDP_PARMS.with(|c| c.borrow().clone())
}

thread_local! {
    static FDP_PARMS: std::cell::RefCell<crate::cli::FdpParams> =
        std::cell::RefCell::new(crate::cli::FdpParams::default());
}

/// A graph identity for the `PARENT`/`GPARENT` comparisons
/// (layout.c:431): the root, or the cluster at that subgraph path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum GraphRef {
    Root,
    Cluster(Vec<usize>),
}

impl GraphRef {
    /// `GPARENT(g)` (fdp.h:47) for the graph this ref names: the
    /// enclosing cluster, or None at the root (the zeroed gdata).
    pub fn gparent(&self) -> Option<GraphRef> {
        match self {
            GraphRef::Root => None,
            GraphRef::Cluster(p) => match p.len() {
                1 => Some(GraphRef::Root),
                _ => Some(GraphRef::Cluster(p[..p.len() - 1].to_vec())),
            },
        }
    }
}

/// bport_t (fdp.h:19-23): the boundary hooks a laid-out cluster hands its
/// recursion level.  `e` is the REAL edge index; `n` is a node of the
/// graph the ports attach to — a DERIVED node while the ports hang off a
/// derived graph (findCComp / initPositions / updatePos read them there),
/// a REAL node once expandCluster installs them on the cluster subgraph
/// (the recursion's deriveGraph reads them there).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Port {
    pub e: usize,
    /// a NodeId of the graph the ports hang off (see the type doc).
    pub n: usize,
    pub alpha: f64,
}

/// gdata (fdp.h:30-40) — the per-graph record the engine hangs off every
/// cluster graph (the root's row keeps only `BB`; its ports/level/parent
/// are the zeroed defaults the NameCollisionCrash depends on).
/// `level`/`parent` are the record's own fields (fdp.h:45-47) — the
/// port's reads go through the subgraph path, the fields stay for the
/// record's transcription completeness.
#[derive(Clone, Debug, Default)]
#[allow(dead_code, reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs")]
pub(crate) struct GData {
    /// `BB(g)` — the bounding box IN INCHES (GD_bb is its POINTS image,
    /// written by setBB).
    pub bb: ((f64, f64), (f64, f64)),
    /// `PORTS(g)` 0-e list (`while (pp->e)` walks).
    pub ports: Vec<Port>,
    /// `LEVEL(g)`.
    pub level: i32,
    /// `GPARENT(g)`.
    pub parent: Option<GraphRef>,
}

/// The engine's run record: every `Agnodeinfo_t`/`Agedgeinfo_t`/`gdata`
/// field fdp touches, as side tables over the ROOT graph's arenas.
pub(crate) struct Fdp {
    /// `GD_neato_nlist(g)` — the live nodes in creation order;
    /// `ND_id(n) ==` index here (fdpinit.c:98-102).
    pub nlist: Vec<NodeId>,
    /// `ND_pos` (inches; the math touches slots 0 and 1 only).
    pub pos: Vec<[f64; 2]>,
    /// `ND_pinned` (const.h:247-249).
    pub pinned: Vec<u8>,
    /// `ND_width`/`ND_height` (inches).
    pub width: Vec<f64>,
    pub height: Vec<f64>,
    /// `ND_lw`/`ND_rw`/`ND_ht` (points).
    pub lw: Vec<f64>,
    pub rw: Vec<f64>,
    pub ht: Vec<f64>,
    /// `ND_shape_info`'s poly rows — setClustNodes REWRITES the synthetic
    /// cluster node's vertices in place (layout.c:750-768).
    pub poly: Vec<Option<crate::common::shape::PolyInfo>>,
    /// `ND_shape_info`'s record rows (record_init's field tree).
    pub record: Vec<Option<crate::common::shape::Field>>,
    /// `ND_xlabel(n)` per node (nlist order).
    pub xlabel: Vec<Option<crate::common::shape::text::TextLabel>>,
    /// the AdjustNode shape rows (poly::NodeShape, built at init).
    pub node_shape: Vec<crate::layout::neato::poly::NodeShape>,
    /// the shape's outline pair (points) — `poly_inside`'s box test.
    pub outline: Vec<(f64, f64)>,
    /// `ND_label(n)` per node (nlist order) — the emit rows read it.
    pub label: Vec<crate::common::shape::text::TextLabel>,
    /// `ND_shape(n)->name` per node (nlist order).
    pub shape_name: Vec<String>,
    /// `ED_label`/`ED_xlabel`/`ED_head_label`/`ED_tail_label` records
    /// (common_init_edge, utils.c:509-543), root-edge indexed.
    pub edge_label: Vec<Option<crate::common::shape::text::TextLabel>>,
    pub edge_xlabel: Vec<Option<crate::common::shape::text::TextLabel>>,
    pub edge_head_label: Vec<Option<crate::common::shape::text::TextLabel>>,
    pub edge_tail_label: Vec<Option<crate::common::shape::text::TextLabel>>,
    /// `ED_label_ontop` (utils.c:517).
    pub edge_label_ontop: Vec<bool>,
    /// the cl_edge_t count processClusterEdges accumulated
    /// (utils.c:1043/:1060).
    pub cl_edge_count: i32,
    /// the `ED_compound` clone keys (tail, head, key) — the port's stand-in
    /// for the per-edge mark while the ED rows do not exist yet (applied in
    /// fdp_init_node_edge; read back by the emit-side undo).
    pub pending_compound: crate::common::fxhash::FxHashSet<(usize, usize, String)>,
    /// `IS_CLUST_NODE(n)` (macros.h:23).
    pub clust_node: Vec<bool>,
    /// `PARENT(n)` (fdp.h:66 — ND_clust): the smallest containing
    /// cluster, set only by deriveGraph's node loop (layout.c:435).
    pub parent: Vec<Option<GraphRef>>,
    /// `DNODE(n)` (fdp.h:65 — ND_next): the CURRENT level's derived
    /// image; reset per layout() call (layout.c:819-820).
    pub dnode: Vec<Option<usize>>,
    /// The WRITE EPOCH of each `dnode` slot — the level that set it.  The
    /// C compares `DNODE(x) == dn` by Agnode_t POINTER, which cannot
    /// alias across recursion levels; my per-level indices can (the
    /// clust2 level-1 collapse: a stale internal image index equalled the
    /// parent's cluster-image index).  The epoch restores the pointer
    /// semantics: only same-level writes ever compare equal.
    pub dnode_gen: Vec<Option<u64>>,
    /// `ED_dist`/`ED_factor` (fdpinit.c:71-72), root-edge indexed.
    pub edge_dist: Vec<f64>,
    pub edge_factor: Vec<f64>,
    /// `ED_compound` (utils.c:809's cloneEdge mark).
    pub edge_compound: Vec<bool>,
    /// `HAS_CLUST_EDGE(g)` (macros.h:24-25): the cl_edge_t record —
    /// `Some(count)`.
    pub has_clust_edge: Option<i32>,
    /// `BB(root)` — the root gdata's box (inches).
    pub root_bb: ((f64, f64), (f64, f64)),
    /// per-cluster `gdata` rows keyed by the cluster's subgraph path.
    pub clust: crate::common::fxhash::FxHashMap<Vec<usize>, GData>,
    /// `GD_n_cluster`/`GD_clust` per graph path: the child cluster paths
    /// in discovery order (C's array index 0 is the NULL filler).
    pub clust_list: crate::common::fxhash::FxHashMap<Vec<usize>, Vec<Vec<usize>>>,
    /// `GD_label(root)` — the pre-engine graph_init slice's record
    /// (input.c:709); clusters' records ride [`GData`-adjacent rows below].
    pub root_label: Option<crate::layout::neato::postproc::LabelPost>,
    /// `GD_label_pos(root)` — input.c:864-874's pos_flag byte.
    pub root_label_pos: u8,
    /// `GD_has_labels(root)` — the bit the label passes fold into.
    pub has_labels: u8,
    /// `GD_label(sg)`/`GD_label_pos(sg)` per cluster path — deriveGraph's
    /// do_graph_label (layout.c:413).
    pub clust_label: crate::common::fxhash::FxHashMap<Vec<usize>, (Option<crate::layout::neato::postproc::LabelPost>, u8)>,
    /// `GD_border(sg)` per cluster path — do_graph_label's cluster arm
    /// (input.c:877-893).  Index order BOTTOM/RIGHT/TOP/LEFT.
    pub border: crate::common::fxhash::FxHashMap<Vec<usize>, [(f64, f64); 4]>,
    /// the `edgeType` resolution (layout.c:1004's setEdgeType).
    pub edge_type: u16,
    /// `Ndim` (layout.c:1007 — MIN(GD_ndim, MAXDIM)).
    pub ndim: usize,
    /// the resolved spring constant `K` (fdp_parms->K after fdp_initParams
    /// — the default edge len of init_edge, fdpinit.c:72).
    pub k_spring: f64,
    /// tlayout.c's `parms` FILE static (parms_t :58-75).
    pub t: tlayout::TParm,
    /// the clock corner fired (P3/P4 — the DeterministicGivenSeed
    /// invariant's escape hatch).
    pub time_seeded: bool,
    /// the CLI `-L` parms copy (fdp_parms).
    pub parms: crate::cli::FdpParams,
    /// the `PSinputscale` value the run saved (layout.c:1065-1067).
    pub psinputscale: f64,
    /// fdp's `Nop` view — the CLI's value enters it and fdpSplines resets
    /// it inside the `et > EDGETYPE_ORTHO` block (layout.c:1057, ruling R5).
    pub nop: u8,
}

impl Fdp {
    pub fn new(parms: crate::cli::FdpParams) -> Self {
        Fdp {
            nlist: Vec::new(),
            pos: Vec::new(),
            pinned: Vec::new(),
            width: Vec::new(),
            height: Vec::new(),
            lw: Vec::new(),
            rw: Vec::new(),
            ht: Vec::new(),
            poly: Vec::new(),
            record: Vec::new(),
            xlabel: Vec::new(),
            node_shape: Vec::new(),
            outline: Vec::new(),
            label: Vec::new(),
            shape_name: Vec::new(),
            edge_label: Vec::new(),
            edge_xlabel: Vec::new(),
            edge_head_label: Vec::new(),
            edge_tail_label: Vec::new(),
            edge_label_ontop: Vec::new(),
            cl_edge_count: 0,
            pending_compound: crate::common::fxhash::FxHashSet::default(),
            clust_node: Vec::new(),
            parent: Vec::new(),
            dnode: Vec::new(),
            dnode_gen: Vec::new(),
            edge_dist: Vec::new(),
            edge_factor: Vec::new(),
            edge_compound: Vec::new(),
            has_clust_edge: None,
            root_bb: ((0.0, 0.0), (0.0, 0.0)),
            clust: crate::common::fxhash::FxHashMap::default(),
            clust_list: crate::common::fxhash::FxHashMap::default(),
            root_label: None,
            root_label_pos: 0,
            has_labels: 0,
            clust_label: crate::common::fxhash::FxHashMap::default(),
            border: crate::common::fxhash::FxHashMap::default(),
            edge_type: crate::common::spline::EDGETYPE_NONE,
            ndim: 2,
            k_spring: 0.3,
            t: tlayout::TParm::default(),
            time_seeded: false,
            psinputscale: 0.0,
            parms,
            nop: 0,
        }
    }

    /// `BB(g)` for the real graph this path names (inches).
    pub fn bb(&self, path: &[usize]) -> ((f64, f64), (f64, f64)) {
        if path.is_empty() {
            self.root_bb
        } else {
            self.clust.get(path).map(|d| d.bb).unwrap_or_default()
        }
    }

    pub fn set_bb(&mut self, path: &[usize], bb: ((f64, f64), (f64, f64))) {
        if path.is_empty() {
            self.root_bb = bb;
        } else if let Some(d) = self.clust.get_mut(path) {
            d.bb = bb;
        }
    }

    /// `PORTS(g)` for a real graph path.
    pub fn ports(&self, path: &[usize]) -> &[Port] {
        self.clust.get(path).map(|d| d.ports.as_slice()).unwrap_or(&[])
    }

    pub fn ports_mut(&mut self, path: &[usize]) -> &mut Vec<Port> {
        &mut self.clust.entry(path.to_vec()).or_default().ports
    }

    /// `LEVEL(g)` (the accessor parity note above).
    #[allow(dead_code, reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs")]
    pub fn level(&self, path: &[usize]) -> i32 {
        if path.is_empty() {
            0
        } else {
            self.clust.get(path).map(|d| d.level).unwrap_or(0)
        }
    }

    /// `GPARENT(g)` (kept for the record's accessor parity with fdp.h:47;
    /// the readers use [`GraphRef::gparent`] on the stored PARENT rows).
    #[allow(dead_code, reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs")]
    pub fn gparent(&self, path: &[usize]) -> Option<GraphRef> {
        if path.is_empty() {
            None
        } else {
            GraphRef::Cluster(path.to_vec()).gparent()
        }
    }
}

/// The two process streams as local copies, written back at the exit —
/// the engine's C-globals discipline (the neato engine.rs pattern).
pub(crate) struct ProcessStreams {
    pub drand48: Lcg48,
    pub rand: GlibcRand,
}

impl ProcessStreams {
    pub fn take() -> Self {
        let (drand48, rand) = crate::common::rng::take_process_streams();
        ProcessStreams { drand48, rand }
    }

    pub fn store(&self) {
        crate::common::rng::store_process_streams(&self.drand48, &self.rand);
    }
}

/// `fdp_layout` (layout.c:1063-1078) — the engine entry behind
/// [`LayoutEngine`].
pub fn fdp_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    let mut st = Fdp::new(fdp_parms());
    let mut streams = ProcessStreams::take();
    let r = fdp_layout_inner(g, ctx, &mut st, &mut streams);
    streams.store();
    // the emit surface reads these even on the failed run (C's gvLayout
    // returns void; the graph emits whatever state it holds)
    g.layout.has_clust_edge = st.has_clust_edge.is_some();
    let edges: Vec<(usize, usize, String)> = g
        .subgraph(&[])
        .edges
        .iter()
        .map(|e| (e.tail, e.head, e.key.clone()))
        .collect();
    g.layout.clust_compound = edges
        .iter()
        .map(|k| st.pending_compound.contains(k))
        .collect();
    let n = g.iter_nodes().map(|(id, _)| id).max().unwrap_or(0) + 1;
    if g.layout.clust_node.len() < n {
        g.layout.clust_node.resize(n, false);
    }
    for (i, cn) in st.clust_node.iter().enumerate() {
        if let Some(slot) = g.layout.clust_node.get_mut(i) {
            *slot = *cn;
        }
    }
    r
}

fn fdp_layout_inner(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    st: &mut Fdp,
    streams: &mut ProcessStreams,
) -> Result<(), LayoutFailure> {
    // the allocator shadow replays the parse's 0x70-class chunk stream
    // (the derived-node address order's determinant — see cshadow's doc)
    cshadow::replay(&g.parse_events);
    // graph_init's do_graph_label slice (input.c:709) ran BEFORE the
    // engine in C: the ROOT record (input.c:830-876 — the root arm sets
    // the record and pos_flag, then returns before any border write).
    let (root_label, root_label_pos, has_labels, sink) = root_graph_label(g);
    st.root_label = root_label;
    st.root_label_pos = root_label_pos;
    // GD_has_labels accumulates; the init pass already set the node/edge
    // bits (common_init_node's NODE_XLABEL, common_init_edge's four) — the
    // root-label probe must OR, not replace (2026-10-20 gate finding: the
    // replacement dropped every node xlabel from fdp's postproc).
    st.has_labels = has_labels | g.layout.has_labels;
    drain(sink, ctx);

    // :1065-1067 — save PSinputscale and set it to get_inputscale(g)
    let save_scale = crate::layout::neato::state::psinputscale();
    let psi = crate::layout::neato::state::get_inputscale(g);
    crate::layout::neato::state::set_psinputscale(psi);

    // :1068 — fdp_init_graph(g)
    layout::fdp_init_graph(g, ctx, st, streams)?;

    // :1069-1071 — `if (fdpLayout(g) != 0) return;` — THE EARLY RETURN:
    // no aspect, no splines, no post pass, and the saved PSinputscale
    // stays overwritten (PROBE P7: rc 1 via the agerr counter, canon
    // still emitted because gvLayout cannot see the failure).
    if !layout::fdp_layout_body(g, ctx, st, streams)? {
        return Ok(());
    }

    // :1072 — neato_set_aspect(g) — UNCONDITIONAL (the coord copy always
    // runs; the ratio machinery reads the root's attrs)
    layout::neato_set_aspect_fdp(g, st)?;

    // :1074 — `if (EDGE_TYPE(g) != EDGETYPE_NONE) fdpSplines(g)`
    if st.edge_type != crate::common::spline::EDGETYPE_NONE {
        layout::fdp_splines(g, ctx, st, streams)?;
    }

    // :1076 — gv_postprocess(g, 0): allowTranslation ZERO — no
    // translate_drawing, no Offset (finalCC already left the root bb LL
    // at the origin); rankdir is INERT end to end (PROBE P13).
    post::gv_postprocess_fdp(g, ctx, st)?;

    // :1077 — PSinputscale restored
    crate::layout::neato::state::set_psinputscale(save_scale);
    Ok(())
}

/// The root graph label — `graph_init`'s do_graph_label slice (input.c:
/// 709 → :830-876, the ROOT arm: the record plus the pos_flag; no border).
/// Mirrors twopi's `root_graph_label` (the landed slice re-run).
pub(crate) fn root_graph_label(
    g: &Graph,
) -> (
    Option<crate::layout::neato::postproc::LabelPost>,
    u8,
    u8,
    Vec<(DiagLevel, String)>,
) {
    let mut post_st = crate::layout::neato::postproc::PostState {
        graphs: vec![crate::layout::neato::postproc::GraphPost::default()],
        ..crate::layout::neato::postproc::PostState::default()
    };
    let mut sink: Vec<(DiagLevel, String)> = Vec::new();
    crate::layout::neato::postproc::do_graph_label(g, &mut post_st, &mut sink);
    let gr = post_st.graphs.first();
    (
        gr.and_then(|g| g.label.clone()),
        gr.map(|g| g.label_pos).unwrap_or(0),
        post_st.has_labels,
        sink,
    )
}

/// Drain a local DiagSink into the ctx in raise order (the twopi pattern).
pub(crate) fn drain(sink: Vec<(DiagLevel, String)>, ctx: &mut LayoutCtx) {
    for (level, text) in sink {
        if text.is_empty() {
            ctx.diagnostics.record_count_only(level);
        } else {
            ctx.diagnostics.record(level, text);
        }
    }
}
