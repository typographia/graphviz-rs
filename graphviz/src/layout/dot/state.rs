//! The dot engine's private working tables — the port's `ND_`/`ED_`/`GD_`
//! records (`Agnodeinfo_t` types.h:410-481, `Agedgeinfo_t` types.h:543-576,
//! `Agraphinfo_t` types.h:278-349), held engine-internally (design §3.1:
//! engine state never enters the model or the emit surface).
//!
//! Anchor convention: `ND_`/`ED_`/`GD_` citations point at the
//! macro-accessor `#define` line in types.h; a `struct` field line is cited
//! only where no accessor macro exists.
//!
//! # Keying (RULEBOOK §1 / P16)
//!
//! No hash containers: every arena is a `Vec` keyed by a stable creation
//! index.
//!
//! * `node: Vec<NodeInfo>` — `[0..n_real_nodes)` are the model's nodes in
//!   creation order (index == `NodeId`, exactly like `Layout::pos`); the
//!   *virtual* nodes (`virtual_node`, fastgr.c:251-267) append beyond that,
//!   with DotState-local indices (controller pre-ruling T2-R2: they never
//!   enter the cgraph model).  C's `ND_next`/`ND_prev` intrusive list becomes
//!   `Option<VNodeId>` links over the same arena, so a `GD_nlist` walk sees
//!   C's order exactly.
//! * `edge: Vec<EdgeInfo>` — `[0..n_real_edges)` are the root graph's edges
//!   in creation order (index == the model's edge index); the fast graph's
//!   own edges (`new_virtual_edge` fastgr.c:155-200, `make_aux_edge`
//!   position.c:183-199) append beyond.  C has one `edge_t*` pool too —
//!   `ND_out` holds only fresh pair-edges while `ND_flat_*`/`ND_other` hold
//!   real edges — so one arena mirrors it.
//! * `graphs: Vec<GraphInfo>` — the graph tree in depth-first **preorder**
//!   (root first, children in creation order), `graphs[0]` the root.  C's
//!   `GD_` record is per graph, and cluster.c addresses `GD_rank(subg)`,
//!   `GD_rankleader(subg)`, `GD_expanded(subg)` … on subgraphs, so the
//!   per-graph record needs an index (`GraphIx`) of its own; preorder number
//!   is the creation sequence (P16).  Each entry carries its model `path`
//!   for attribute reads.
//!
//! # What is *not* here (T2 scope)
//!
//! Fields the phase files do not touch are left out deliberately, each for
//! its owner task to add when it lands: `GD_bb`/`GD_label`/`GD_ln`/`GD_rn`
//! (T5–T7; T6 added `GraphInfo::bb` — see that field).  The T3 rank wave
//! added the network-simplex and dot2 fields
//! (`ND_tree_in/out`/`ND_par`/`ND_low`/`ND_lim`/`ND_priority`, `ND_set`/
//! `ND_rep`/`ND_hops`, `ED_cutvalue`/`ED_tree_index`, `GD_parent`/`GD_level`/
//! `GD_minrep`/`GD_maxrep`/`GD_minset`/`GD_maxset`/`GD_set_type`/`CL_type`,
//! `rank_t::flat`), the T5 wave landed `ND_coord`/`ND_pos` (T5-R1) and
//! `ND_mval` (T5-R16), and the T6 wave landed the spline-router fields
//! (`ND_showboxes`/`ND_has_port`/`ND_other`'s pointer bit, `ED_spl`,
//! `GraphInfo::bb`).  The `Label` record is the shared [`TextLabel`];
//! HTML-like labels carry their parsed geometry here, sized by the same
//! `common::shape::html` calls the render path uses.
//!
//! TODO(T6): `delete_flat_edge` (fastgr.c:222-229 — zap `ED_to_virt` of the
//! original, then the `ND_flat_out`/`ND_flat_in` slots) already HAS its
//! canonical transcription: mincross.rs's `delete_flat_edge` + `zapinlist`
//! (landed for mincross.c:858/:1078/:1388).  The T6 splines wave consumes
//! that one, not a re-port.

use crate::cgraph::model::{AttrCat, Graph};
use crate::common::shape::text::TextLabel;
use crate::common::shape::Port;
use crate::layout::{DiagLevel, LayoutCtx};
use std::cell::RefCell;

// -- the const.h vocabulary dotgen walks around -------------------------------

/// const.h:24 — an original input node (`ND_node_type`).
pub const NORMAL: u8 = 0;
/// const.h:25 — virtual nodes in long edge chains.
pub const VIRTUAL: u8 = 1;
/// const.h:26 — encode edges in the node position phase.
pub const SLACKNODE: u8 = 2;
/// const.h:28 — `ED_edge_type` of a reversed flat edge (`flat_rev`).
pub const FLATORDER: u8 = 4;
/// const.h:29 — for ranking clusters (`ED_edge_type`).
pub const CLUSTER_EDGE: u8 = 5;
/// const.h:38 — concentrated multi-edges (`ED_edge_type`).
pub const IGNORED: u8 = 6;
/// const.h:31 — the collapsed-node classifications (`ND_ranktype`): `NOCMD`.
pub const NOCMD: u8 = 0;
/// const.h:32
pub const SAMERANK: u8 = 1;
/// const.h:33
pub const MINRANK: u8 = 2;
/// const.h:34 — strict version of MINRANK.
pub const SOURCERANK: u8 = 3;
/// const.h:35
pub const MAXRANK: u8 = 4;
/// const.h:36 — strict version of MAXRANK.
pub const SINKRANK: u8 = 5;
/// const.h:37 — set of collapsed leaf nodes (`ND_ranktype`).
pub const LEAFSET: u8 = 6;
/// const.h:38 — set of clustered nodes (`ND_ranktype`).
pub const CLUSTER: u8 = 7;
/// const.h:43-45 — type of cluster rank assignment (`CL_type`); `LOCAL` is
/// the default (input.c:698-701 `maptoken(p, {"local","global","none"},
/// {LOCAL,GLOBAL,NOCLUST,LOCAL})`).  The T2 envelope ignored the value; as
/// of T3 `rank::collapse_sets` honors it (see the `LOCAL`/`GLOBAL`/
/// `NOCLUST` consts below).
pub const LOCAL: u8 = 100;
pub const GLOBAL: u8 = 101;
pub const NOCLUST: u8 = 102;
/// const.h:141 — cost of backward-pointing cluster edges.
pub const CL_BACK: i32 = 10;
/// const.h:144 (non-Windows) — cost of a cluster skeleton edge crossing
/// (`ED_xpenalty` unit).
pub const CL_CROSS: i32 = 1000;
/// const.h:234-240 — `GD_flags` edge-type bits; `EDGETYPE_SPLINE` is
/// `setEdgeType`'s dot default (dotinit.c:299).
// const.h:234-240 — defined once in `common::spline` (the W1 once-rule
// extraction; the values and the `state::EDGETYPE_*` paths are unchanged).
pub use crate::common::spline::{
    EDGETYPE_COMPOUND, EDGETYPE_CURVED, EDGETYPE_LINE, EDGETYPE_NONE, EDGETYPE_ORTHO,
    EDGETYPE_PLINE, EDGETYPE_SPLINE,
};
/// const.h:243 — `GD_flags` bit set by `dot_rank`'s `newrank` branch (T3).
pub const NEW_RANK: u16 = 1 << 4;

/// The root graph of the [`DotState::graphs`] arena (`dot_root`, dotinit.c:520-523,
/// reduced: C resolves `GD_dotroot(agroot(p))`, which the pack components of
/// doDot would point at a component graph — T7; without packing the dot root
/// is the model root).
pub const DOT_ROOT: GraphIx = 0;

pub type VNodeId = usize;
pub type EdgeIx = usize;
pub type GraphIx = usize;

/// C `textlabel_t` as the shared [`TextLabel`] carries it.  One label record
/// per object (`ED_label(e) == ED_label(f)` in C is a *pointer* comparison,
/// and `make_label` allocates fresh records per object (labels.c:110), so it
/// is true exactly when both are `NULL` — the port's `label_ptr_eq`).
pub type Label = TextLabel;

/// C: the label-pointer identity of `ED_label(e) == ED_label(f)` — both
/// `NULL`, since `make_label` (labels.c:112 `gv_alloc`) never shares records
/// and nothing on the dot path re-assigns one edge's label onto another.
pub fn label_ptr_eq(a: &Option<Label>, b: &Option<Label>) -> bool {
    a.is_none() && b.is_none()
}

/// C `pointf`.
pub type Pt = (f64, f64);

/// C `port` (types.h:60-83) reduced to the fields the phase modules read:
/// `ports_eq` (position.c:1004-1013) compares `defined` and `p`, and
/// `new_virtual_edge` copies the record.  The port *resolution*
/// (`chkPort` → the shape's `portfn`) stays with the render-side shape stack
/// until T6's spline router consumes it engine-side; until then both fields
/// hold the `Center` default on real edges.
pub type EdgePort = Port;

/// C `adjmatrix_t` as mincross.c:38-42 defines it (`struct adjmatrix_t` —
/// despite types.h:198's forward declaration the record has no common
/// definition; it lives in its only consumer).  Bit-packed like C: cell
/// `(row, col)` is bit `col % 8` of byte `(row * ncols + col) / 8`.
#[derive(Clone, Default)]
pub struct AdjMatrix {
    /// adjmatrix_t.nrows — how many rows have been allocated?
    pub nrows: usize,
    /// adjmatrix_t.ncols — how many columns have been allocated?
    pub ncols: usize,
    /// adjmatrix_t.data — bit-packed backing memory.
    pub data: Vec<u8>,
}

impl AdjMatrix {
    /// `matrix_get` (mincross.c:50-68): out-of-range cells read as unset.
    pub fn get(&self, row: usize, col: usize) -> bool {
        if row >= self.nrows || col >= self.ncols {
            return false;
        }
        let index = row * self.ncols + col;
        (self.data[index / 8] >> (index % 8)) & 1 != 0
    }

    /// `matrix_set` (mincross.c:75-101+): growing past the allocation
    /// re-packs into a larger buffer.  TODO(T4): port `matrix_free`/
    /// `new_matrix` with mincross's callers.
    pub fn set(&mut self, row: usize, col: usize) {
        if row >= self.nrows || col >= self.ncols {
            let nrows = self.nrows.max(row + 1);
            let ncols = self.ncols.max(col + 1);
            let bits = nrows * ncols;
            let mut data = vec![0u8; bits / 8 + usize::from(bits % 8 != 0)];
            for r in 0..self.nrows {
                for c in 0..self.ncols {
                    if !self.get(r, c) {
                        continue;
                    }
                    let index = r * ncols + c;
                    data[index / 8] |= 1 << (index % 8);
                }
            }
            self.nrows = nrows;
            self.ncols = ncols;
            self.data = data;
        }
        let index = row * self.ncols + col;
        self.data[index / 8] |= 1 << (index % 8);
    }
}

/// C `rank_t` (types.h:200-213) including `flat` (types.h:212, the
/// adjmatrix — [`AdjMatrix`], the mincross.c record the brief's schema freeze
/// carries).
#[derive(Clone, Default)]
pub struct RankInfo {
    /// rank_t.n (types.h:202) — number of nodes in this rank.
    pub n: i32,
    /// rank_t.v (types.h:204) — ordered list of nodes in the rank.
    pub v: Vec<VNodeId>,
    /// rank_t.an (types.h:206) — globally allocated number of nodes.
    pub an: i32,
    /// rank_t.av (types.h:208) — allocated list (`GD_rank(g)[i].av`).
    pub av: Vec<VNodeId>,
    /// rank_t.ht1/ht2 (types.h:209-210) — height below/above centerline.
    pub ht1: f64,
    pub ht2: f64,
    /// rank_t.pht1/pht2 (types.h:211-212) — primitive nodes only.
    pub pht1: f64,
    pub pht2: f64,
    /// rank_t.candidate (types.h:213) — for `transpose` (T4).
    pub candidate: bool,
    /// rank_t.valid (types.h:214) — ordering internally consistent.
    pub valid: bool,
    /// rank_t.cache_nc (types.h:215) — cached number of crossings.
    pub cache_nc: i64,
    /// rank_t.flat (types.h:212) — the flat-edge adjacency matrix
    /// ([`AdjMatrix`], mincross.c:38; allocated by mincross's `new_matrix`,
    /// TODO(T4)).
    pub flat: Option<AdjMatrix>,
    /// C's dangling-non-NULL lifecycle for the field above: cleanup2 frees
    /// the matrix *by value* (mincross.c:865, `free_matrix` — mincross.c:
    /// 416-421 — does not NULL the caller's slot), so flat.c:279's
    /// `GD_rank(g)[0].flat` test reads "a flat matrix was allocated here at
    /// `flat_breakcycles`" forever after.  The port frees `flat` to `None`;
    /// this bit preserves the dangling pointer's truth (§10 item 13).
    pub flat_allocated: bool,
}

/// `GD_rank(g)` (types.h:314 `rank_t *`), the rank-row container, addressed
/// by **rank value**: `rows` is the allocation and `base` is the rank value
/// naming `rows[0]`.  C expresses the same shape with a raw pointer —
/// `abomination` (flat.c:186-204) reallocates one slot larger and reassigns
/// `GD_rank(g) = rptr + 1`, so `GD_rank(g)[-1]` addresses a fresh empty
/// rank while every existing row keeps its index — and the port's
/// `Index<i32>` performs the identical translation, so each `GD_rank(g)[r]`
/// in the C text ports to `st.graph(gi).rank[r]` verbatim, −1 included.
#[derive(Clone, Default)]
pub struct RankVec {
    rows: Vec<RankInfo>,
    base: i32,
}

impl RankVec {
    /// Wrap freshly allocated rows — `allocate_ranks` (mincross.c:1141)
    /// calloc'd the array with `GD_rank(g)` at `rptr`, i.e. base 0.
    pub fn from_rows(rows: Vec<RankInfo>) -> Self {
        RankVec { rows, base: 0 }
    }

    /// Allocation length (the window table in mincross.rs is sized from it;
    /// not a rank bound — iterate `minrank..=maxrank` for live rows).
    pub fn n_rows(&self) -> usize {
        self.rows.len()
    }

    /// The rank value addressing `rows[0]` (C: the `GD_rank(g)` pointer).
    pub fn base(&self) -> i32 {
        self.base
    }

    /// `abomination`'s fresh row (flat.c:196-201): calloc'd slot — n=an=0,
    /// empty v/av lists, `flat` NULL (so the port's `flat_allocated` is
    /// false) — with `ht1=ht2=pht1=pht2=1`; shifts no existing row.  The
    /// caller decrements `GD_minrank` (flat.c:203).
    pub fn prepend_fresh_row(&mut self) {
        let mut row = RankInfo::default();
        row.ht1 = 1.0;
        row.ht2 = 1.0;
        row.pht1 = 1.0;
        row.pht2 = 1.0;
        self.rows.insert(0, row);
        self.base -= 1;
    }
}

impl std::ops::Index<i32> for RankVec {
    type Output = RankInfo;
    fn index(&self, r: i32) -> &RankInfo {
        &self.rows[(r - self.base) as usize]
    }
}

impl std::ops::IndexMut<i32> for RankVec {
    fn index_mut(&mut self, r: i32) -> &mut RankInfo {
        &mut self.rows[(r - self.base) as usize]
    }
}

/// C `layout_t` (types.h:218-232), the `GD_drawing` facts `graph_init`
/// parses (input.c:600-711).  Design §2: these hang off the graph in C too —
/// `DotState::graph` fields, never ctx.
#[derive(Clone, Copy, Debug, Default)]
pub struct Drawing {
    /// layout_t.quantum — `late_double(g, "quantum", 0.0, 0.0)`
    /// (input.c:630).
    pub quantum: f64,
    /// layout_t.dpi (types.h:221) — `dpi` falling back to `resolution`
    /// (input.c:706-711).
    pub dpi: f64,
    /// layout_t.size (types.h:225) in points, from `getdoubles2ptf(g, "size",
    /// …)` (input.c:686); `.1` is `layout_t.filled`, the trailing `!`.
    pub size: Pt,
    pub filled: bool,
    /// layout_t.page (types.h:224) in points (input.c:687).
    pub page: Pt,
    /// layout_t.margin (types.h:223) — never written by `graph_init`; read
    /// zeroed at position.c:1113 (T5).  Carried for the schema.
    pub margin: Pt,
    /// layout_t.ratio / ratio_kind (types.h:221/229, `setRatio`
    /// input.c:584-608).
    pub ratio: f64,
    pub ratio_kind: Ratio,
    /// layout_t.centered / landscape (types.h:227-228) — `mapbool("center")`
    /// (input.c:689) and the `rotate`/`orientation`/`landscape` chain
    /// (input.c:690-696).  Consumed from T5 on.
    pub centered: bool,
    pub landscape: bool,
}

/// C `ratio_t` (types.h:216).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ratio {
    #[default]
    None = 0,
    Fill,
    Compress,
    Auto,
    Expand,
    /// `R_VALUE` — `ratio` holds the number.
    Value,
}

/// The per-graph `GD_` record (C `Agraphinfo_t`, types.h:278-349), reduced to
/// what the six T2 phase files (and their immediate T3/T4 consumers) touch.
/// Every field names its C anchor; the not-carried rest is listed in the
/// module docs.
#[derive(Clone, Default)]
pub struct GraphInfo {
    /// The model path of this graph (`root.subgraph(&path)` addresses it).
    pub path: Vec<usize>,
    /// The arena parent (`None` for the root) — the structural parent, i.e.
    /// the graph this one is a direct subgraph of, which is what
    /// `installedge`'s upward walk (edge.c:160-175) follows.
    pub parent: Option<GraphIx>,
    /// Creation-order children (preorder arena; P16).
    pub children: Vec<GraphIx>,
    /// `GD_minrank` (types.h:332 int) / `GD_maxrank` (types.h:330) —
    /// zero-initialized like C's `agbindrec` records.
    pub minrank: i32,
    pub maxrank: i32,
    /// `GD_rank(g)` (types.h:314 `rank_t *`), addressed by rank value —
    /// [`RankVec`] carries the base that C keeps in the raw pointer
    /// (`abomination`'s one-slot-down rebase, flat.c:186; dotinit.c:170-171
    /// frees `GD_rank(g)-1` when `GD_minrank(g) == -1` on the same shape).
    pub rank: RankVec,
    /// `GD_nlist(g)` (types.h:312) — the fast node list head.
    pub nlist: Option<VNodeId>,
    /// `GD_comp(g)` (types.h:341 `nlist_t`) — the connected-component heads
    /// (`decompose`, decomp.c:53-59).  C's slots are `node_t *` and CAN be
    /// NULL (cleanup1's slack-node excision writes one, rank.c:100), so the
    /// entries are optional.  The Vec is the `size`-honored prefix of C's
    /// list; see [`comp_head`](Self::comp_head) for the slot C keeps
    /// *beyond* `size`.
    pub comp: Vec<Option<VNodeId>>,
    /// `GD_comp(g).list[0]` as class2 seeds it (class2.c:288-292): C swaps
    /// in a fresh one-slot list holding `GD_nlist(g)` but leaves
    /// `GD_comp(g).size` at 0, so the size-driven comp loops (acyclic.c:62,
    /// rank.c:87/:460) see ZERO components there — only `expand_cluster`'s
    /// `GD_comp(subg).size = 1` (cluster.c:283) promotes the seed.  `None`
    /// while the seed is unset.
    pub comp_head: Option<VNodeId>,
    /// `GD_parent(g)` (types.h:351 macro, field :315) — the containing *cluster* in C's
    /// collapse sense, NOT the structural subgraph parent (that is `parent`
    /// above).  Set by `collapse_cluster` (rank.c:336-339) and dot2's
    /// `set_parent` (rank.c:557-562); the root stays `None`.
    pub dot_parent: Option<GraphIx>,
    /// `GD_level(g)` (types.h:352 macro, field :316) — cluster nesting depth, set by dot2's
    /// `compile_samerank` (rank.c:645-651).
    pub level: i32,
    /// `GD_minrep(g)` / `GD_maxrep(g)` (types.h:386-387 macros, fields
    /// :317-318) — dot2's rank-set leaders (`compile_samerank`,
    /// rank.c:675-685).
    pub minrep: Option<VNodeId>,
    pub maxrep: Option<VNodeId>,
    /// `GD_minset(g)` / `GD_maxset(g)` (types.h:385/:383 macros, fields
    /// :323-324) — the min/max rank-set representatives
    /// (`collapse_rankset` rank.c:200-211, `minmax_edges` rank.c:396-425).
    pub minset: Option<VNodeId>,
    pub maxset: Option<VNodeId>,
    /// `GD_set_type(g)` (types.h:399 macro, field :344 char) — the `rank` classification
    /// `rank_set_class` records (rank.c:235) and `find_clusters` reads
    /// (rank.c:376).
    pub set_type: u8,
    /// C's process global `CL_type` (globals.h:61) — the `clusterrank`
    /// classification `graph_init` parses (input.c:699, `maptoken` over
    /// `{local, global, none}` → `{LOCAL, GLOBAL, NOCLUST}` with the
    /// undeclared/unknown default LOCAL).  C hangs it off the process; the
    /// port carries it on the root's record ([`DOT_ROOT`]), set in
    /// [`graph_init`], and reads it via `st.graph(DOT_ROOT).cl_type`.
    pub cl_type: u8,
    /// `GD_n_cluster(g)` (types.h:308 int).
    pub n_cluster: usize,
    /// `GD_clust(g)[1..=n_cluster]` (types.h:309-311 — one-indexed in C):
    /// entry `i` here is C's `clust[i+1]`, in registration order
    /// (`make_new_cluster`, rank.c:239).
    pub clusters: Vec<GraphIx>,
    /// `GD_rankleader(g)` (types.h:314-315) — per-rank virtual leader of a
    /// cluster, indexed by rank value.
    pub rankleader: Vec<Option<VNodeId>>,
    /// `GD_leader(g)` (types.h:346) — the cluster's UF representative, set by
    /// `cluster_leader` (rank.c, T3).
    pub leader: Option<VNodeId>,
    /// `GD_expanded(g)` (types.h:347).
    pub expanded: bool,
    /// `GD_installed(g)` (types.h:348 char).
    pub installed: u8,
    /// `GD_has_flat_edges(g)` (types.h:344).
    pub has_flat_edges: bool,
    /// `GD_has_labels(g)` (types.h:286) — the const.h:167-172 bitmask; the
    /// `common_init_node`/`common_init_edge` sites set it on `agraphof(n)`,
    /// i.e. the root.
    pub has_labels: u8,
    /// `GD_label_pos(g)` (types.h:345 char) — `LABEL_AT_*` (const.h:175-178);
    /// copied per cluster at dotinit.c:395 (the pack branch, T7).
    pub label_pos: u8,
    /// `GD_flags(g)` (types.h:284 unsigned short) — the `EDGETYPE_*` bits
    /// (`setEdgeType`, utils.c:1423-1438) and `NEW_RANK` (const.h:243).
    pub flags: u16,
    /// `GD_nodesep(g)` (types.h:316 int, points) — `POINTS(late_double(g,
    /// "nodesep", DEFAULT_NODESEP, MIN_NODESEP))` (input.c:653-655,
    /// const.h:85-86: 0.25in default, 0.02in minimum).
    pub nodesep: i32,
    /// `GD_ranksep(g)` (types.h:317 int) with `GD_exact_ranksep(g)`
    /// (types.h:351) — input.c:657-668 (`"equally"` sets exact).
    pub ranksep: i32,
    pub exact_ranksep: bool,
    /// `GD_showboxes(g)` (types.h:346) — `late_int(g, "showboxes", 0, 0)`
    /// clamped to `UCHAR_MAX` (input.c:670-678).
    pub showboxes: u8,
    /// `GD_rankdir2(g)`'s low bits (types.h:377-378) — the effective rankdir
    /// (input.c:635-651: `LR`/`BT`/`RL`, else `TB`); `GD_flip` is
    /// `rankdir & 1`, i.e. `RANKDIR_LR` only.  The "real rankdir" high bits
    /// of `rankdir2` matter only to neato (`-n` record shapes) and are not
    /// carried.
    pub rankdir: u8,
    /// `GD_drawing(g)` (types.h:280 `layout_t *`).
    pub drawing: Drawing,
    /// `GD_bb(g)` (types.h:283 `boxf`, accessor macro types.h:354) — the
    /// graph's bounding box in points, `(0, 0)`-initialized like C's
    /// `agbindrec` record.  T7 additive landing (the state.rs schema rule):
    /// `super::compound` reads it per cluster (compound.c:308/:368
    /// `GD_bb(lh)`/`GD_bb(lt)`) and `super::support::pack`'s graph half reads
    /// and writes it (pack.c:801-824/:1000-1007/:1116-1124).  Producers:
    /// `compute_bb` (utils.c:633) / `dot_compute_bb`+`set_aspect`
    /// (position.c:150, whose port keeps the box in position.rs's
    /// phase-local `GraphFacts`/`PosTables::facts` — persisting it here is
    /// integration-owned, position.rs being T5-frozen) and the spline
    /// phase's `updateBB`/`update_bb_bz` expansions.  Until a producer lands
    /// the field stays zero, exactly like C's record before its first write
    /// — which is what `cl_vninside`'s `BETWEEN` tests (dotsplines.c:
    /// 2122-2124) see in C before the box is filled.
    pub bb: crate::cgraph::model::Boxf,
    /// `GD_label(g)` (types.h:282 `textlabel_t *`, accessor macro types.h:374)
    /// — the graph/cluster label record, `None` = C's NULL.  T7 additive
    /// landing next to `bb`: `super::support::pack`'s `shiftGraph` moves its
    /// pos when set (pack.c:1009-1010).  T7a: written by `do_graph_label`
    /// (input.c:826-903) — the root's in [`graph_init`], every cluster's in
    /// `rank::make_new_cluster` (rank.c:246).
    pub label: Option<Label>,
    /// `GD_border(g)` (types.h:357 macro, `Agraphinfo_t.border` types.h:313
    /// `pointf[4]`) — the cluster-label border allowance, indexed
    /// `BOTTOM_IX`/`RIGHT_IX`/`TOP_IX`/`LEFT_IX` (const.h:111-114).  Written
    /// by `do_graph_label`'s cluster tail (input.c:882-901); read by
    /// `place_graph_label`/`place_flip_graph_label` (postproc.c:699-762).
    /// Zero-initialized like C's `agbindrec` record.
    pub border: [Pt; 4],
}

impl GraphInfo {
    /// `GD_flip(g)` (types.h:378): `GD_rankdir(g) & 1`.
    pub fn flip(&self) -> bool {
        self.rankdir & 1 != 0
    }
}

/// The per-node record (C `Agnodeinfo_t` types.h:410-481, `ND_` accessor
/// lines 485-535), reduced to the fields the six T2 files touch.  A virtual
/// node is the same record (`virtual_node` fills a subset).
#[derive(Clone, Default)]
pub struct NodeInfo {
    /// `ND_rank(n)` (types.h:523 int).
    pub rank: i32,
    /// `ND_order(n)` (types.h:513 int).
    pub order: i32,
    /// `ND_mark(n)` (types.h:507 size_t) — `decompose`'s generation mark.
    pub mark: usize,
    /// `ND_onstack(n)` (types.h:512) — `acyclic`'s dfs stack bit.
    pub onstack: bool,
    /// `ND_node_type(n)` (types.h:511 char) — `NORMAL`/`VIRTUAL`/`SLACKNODE`.
    pub node_type: u8,
    /// `ND_ranktype(n)` (types.h:524 char) — the collapsed-node class.
    pub ranktype: u8,
    /// `ND_weight_class(n)` (types.h:535 char) — C's `char`; the port widens
    /// to i32 (values stay ≤ 3 on every path, class2.c:166-172).
    pub weight_class: i32,
    /// `ND_clust(n)` (types.h:489) — the node's cluster.
    pub clust: Option<GraphIx>,
    /// `ND_set(n)` (types.h:486) — dot2's rank-set union-find parent
    /// (`find`/`union_one`, rank.c:604-634).  `None` = C's NULL.
    pub set: Option<VNodeId>,
    /// `ND_rep(n)` (types.h:496) — dot2's Xg representative node
    /// (`compile_nodes`, rank.c:751-765).
    pub rep: Option<VNodeId>,
    /// `ND_hops(n)` (types.h:499) — dot2 overloads it as `ND_comp`
    /// (rank.c:555, the connected-component index).
    pub hops: i32,
    /// `ND_UF_parent(n)` (types.h:485) — union-find parent (`None` = C's
    /// NULL, meaning "own root").
    pub uf_parent: Option<VNodeId>,
    /// `ND_UF_size(n)` (types.h:487 int).
    pub uf_size: i32,
    /// `ND_next(n)` (types.h:510) / `ND_prev(n)` (types.h:521) — the fast
    /// node list links.
    pub next: Option<VNodeId>,
    pub prev: Option<VNodeId>,
    /// `ND_lw(n)` (types.h:506) / `ND_rw(n)` (types.h:525) / `ND_ht(n)`
    /// (types.h:500) — points.
    pub lw: f64,
    pub rw: f64,
    pub ht: f64,
    /// `ND_label(n)` (types.h:502).
    pub label: Option<Label>,
    /// `ND_xlabel(n)` (types.h:503 macro, `Agnodeinfo_t.xlabel` types.h:424
    /// `textlabel_t *`) — the exterior node label, `None` = C's NULL.
    /// Written by `common_init_node` (utils.c:443-447) with the record
    /// `make_label` made; position established by postproc's `addXLabels`
    /// (postproc.c:405).  T7a additive landing (the [`Self::label`]
    /// precedent).
    pub xlabel: Option<Label>,
    /// `ND_out(n)` (types.h:515) / `ND_in(n)` (types.h:501) — the fast edge
    /// lists (`alloc_elist(4/…)`, dotinit.c:50-54: capacity hints only).
    pub out: Vec<EdgeIx>,
    pub inn: Vec<EdgeIx>,
    /// `ND_tree_in(n)` / `ND_tree_out(n)` (types.h:533-534) — the network
    /// simplex's tree-edge lists (ns.c; `init_graph` allocates, `rank`'s
    /// cleanups free).  C's NULL-terminated elist slots become the Vec's
    /// length.
    pub tree_in: Vec<EdgeIx>,
    pub tree_out: Vec<EdgeIx>,
    /// C's `ND_subtree(n)` slot (ns.c:306-308) — the feasible_tree subtree
    /// arena index.  C *overloads* `ND_par` with the cast `subtree_t*` for
    /// the duration of `feasible_tree`; the port keeps a dedicated field
    /// (see `super::ns`'s module docs for the observability argument).
    /// `None` = C's NULL.
    pub subtree: Option<usize>,
    /// `ND_par(n)` (types.h:518) — the network-simplex parent tree edge.
    /// (C's `ND_subtree` macro, ns.c:306-308, *overloads* this field with a
    /// `subtree_t*` during `feasible_tree`; the port keeps that state in
    /// rank.rs's local subtree arena instead — representation only, nothing
    /// reads `ND_par` between the overload and `init_cutvalues`' rewrite.)
    pub par: Option<EdgeIx>,
    /// `ND_low(n)` / `ND_lim(n)` (types.h:504-505) — the DFS range bounds.
    pub low: i32,
    pub lim: i32,
    /// `ND_priority(n)` (types.h:522) — `init_rank`'s in-degree counter.
    pub priority: i32,
    /// `ND_flat_out(n)` (types.h:493) / `ND_flat_in(n)` (types.h:492).
    pub flat_out: Vec<EdgeIx>,
    pub flat_in: Vec<EdgeIx>,
    /// `ND_other(n)` (types.h:514).
    pub other: Vec<EdgeIx>,
    /// `ND_flat_out(n).list != NULL` — the elist *pointer's* lifecycle,
    /// which the Vec above cannot express.  Real nodes get it eagerly
    /// (dot_init_node, dotinit.c:53 `alloc_elist(2, ND_flat_out(n))`);
    /// virtual nodes get it on the first `flat_edge` append (fastgr.c:217
    /// `elist_append` recallocs NULL = malloc).  Never cleared: zapinlist
    /// (fastgr.c:96-106) shrinks the size but keeps the buffer, so C's
    /// flat.c `if (ND_flat_out(n).list)` gates are this bit, not an
    /// emptiness test (§10 item 14).
    pub flat_out_list: bool,
    /// `ND_coord(n)` (types.h:490 macro, `Agnodeinfo_t.coord` types.h:414
    /// `pointf`) — the placed x/y in points.  Zero-initialized like C's
    /// `agbindrec` record; the position phase writes it (`set_xcoords`,
    /// position.c:571-584, the y adjustments :596-822, and `set_aspect`'s
    /// rescale :904-972).  T5-R1 landing — the module docs' "its owner task
    /// to add when it lands".
    pub coord: Pt,
    /// `ND_pos(n)` (types.h:520 macro, `Agnodeinfo_t.pos` types.h:435
    /// `double *`) — C's pack-branch scratch pair in inches
    /// (dotinit.c:367-369 allocates it, :380-383 consumes and frees it —
    /// T7's pack closure); `None` is C's NULL.  No dotgen reader before
    /// that branch; carried for schema parity per T5-R1.
    pub pos: Option<Pt>,
    /// `ND_mval(n)` (types.h:508 macro, `Agnodeinfo_t.mval` types.h:466
    /// `double`) — mincross's median scratch and position's "keep it
    /// somewhere safe" save slot (`ND_mval(u) = ND_rw(u)`, position.c:244);
    /// its post-phase readers are dotsplines' `resetRW` swap
    /// (dotsplines.c:186-192, :313-320) and its label-position read (:2190)
    /// — T6 — which is why it lives in [`DotState`] and not a phase-local
    /// table (T5-R16).  Zero-initialized like C's `agbindrec` record.
    pub mval: f64,
    /// `ND_alg(n)` (types.h:484) — the labeled-flat-edge marker: `flat_node`
    /// (flat.c:183) points it at the labeled edge the vnode was created for;
    /// `checkLabelOrder` (mincross.c:298) gates on it.  `None` = C's NULL.
    pub alg: Option<EdgeIx>,
    /// The edge whose label RECORD this node's `label` shares — C's
    /// `ND_label(vn) = ED_label(e)` pointer copy (flat.c:170, and class2's
    /// `label_vnode` for regular edge vnodes): a write through `ND_label(vn)`
    /// lands on that edge's record.  `None` = the record is the node's own.
    pub label_alias: Option<EdgeIx>,
    /// `ND_showboxes(n)` (types.h:530 macro, `Agnodeinfo_t.showboxes`
    /// types.h:468 `unsigned char`) — `common_init_node`'s
    /// `late_int(n, N_showboxes, 0, 0)` (utils.c:449-451).  Nothing in dotgen
    /// reads it; the readers are routespl.c's begin/endpath box arithmetic
    /// (unported).  Written by [`super::dotinit`]'s `common_init_node`
    /// (wired at the T6 integration), like the eager `other_list` init in
    /// `dot_init_node`.
    pub showboxes: u8,
    /// `ND_has_port(n)` (types.h:495 `boolean`) — written by
    /// `common_init_edge`'s tailport/headport parsing (utils.c:555/:563,
    /// wired at the T6 integration) and re-set by sameport.c:188;
    /// mincross's port-aware crossing evaluation reads it live (rcross,
    /// mincross.c:1532-1538 — the mincross module docs carry the chkPort
    /// value-half debt).
    pub has_port: bool,
    /// `ND_other(n).list != NULL` — the elist *pointer's* lifecycle, which
    /// the `other: Vec<EdgeIx>` above cannot express (the
    /// [`Self::flat_out_list`] precedent, RULEBOOK §10 item 14).  Real nodes
    /// get the buffer eagerly (dot_init_node, dotinit.c:53
    /// `alloc_elist(2, ND_other(n))` — wired at the T6 integration); virtual
    /// nodes get it on their first
    /// `other_edge`/`safe_other_edge` append (fastgr.c:118/:130
    /// `elist_append` recallocs NULL = malloc — set in [`other_edge`]/
    /// [`safe_other_edge`] here).  zapinlist never frees the buffer, and
    /// dotsplines gates on the pointer three times: resetRW
    /// (dotsplines.c:189), the collector (:312), and the in-loop rw/mval
    /// swap (:318).
    pub other_list: bool,
    /// `ND_shape_info(n)` (types.h:411 `void *`, the `polygon_t`/`field_t`
    /// the shape `initfn` allocates) — the record shape's parsed `field_t`
    /// tree, the reader `record_path` (shapes.c:3793-3823, beginpath/
    /// endpath's pboxfn) walks for the port's field box.  `None` = C's NULL
    /// (`ND_shape(n) == NULL` on virtual nodes, or a non-record shape).
    /// Written by `dot_init_node`'s `record_init` call — the same place C
    /// allocates it — so the router reads the parse the sizing already
    /// produced (T6b additive landing).
    pub shape_field: Option<crate::common::shape::Field>,
    /// `ND_width(n)` / `ND_height(n)` (types.h:498/:509, inches) — the
    /// values `common_init_node` read from the attributes and the shape
    /// `initfn` (`poly_init`'s tail, shapes.c:2367-2377; `record_init`'s
    /// own) stored back.  C keeps them as live node-record fields for the
    /// whole run: `gv_nodesize` derives `ND_lw/rw/ht` from them twice
    /// (dotinit.c:49, postproc.c:163), and postproc's `addNodeObj` and
    /// output.c's `vertices` row read them directly.  T7a-2: carried so the
    /// postproc reads are the inches themselves instead of a
    /// `(lw+rw)/72`-then-`*72` reconstruction, which is not 1-ulp exact
    /// ((`w*72)/72` ≠ `w` in IEEE754).
    pub width_in: f64,
    pub height_in: f64,
}

/// C `boxf` (geom.h:38-41) — the dot spline router's box arithmetic
/// (`makeregularend`, `maximal_bbox`, `rank_box`, `adjustregularpath`,
/// `splines.bb`).  position.rs keeps a private twin for its phase-local
/// `GD_` facts table; this is the schema carrier (the dedup is
/// integration-owned, position.rs being T5-frozen).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BoxF {
    /// boxf.LL.
    pub ll: Pt,
    /// boxf.UR.
    pub ur: Pt,
}

/// C `splines` (types.h:98-102) — `ED_spl(e)`'s record: the Bézier list plus
/// the box the installed splines grew into (`update_bb_bz`, emit.c:754).
#[derive(Clone, Default)]
pub struct Splines {
    /// splines.list (types.h:99) — `size` is the Vec length.
    pub list: Vec<crate::cgraph::model::Bezier>,
    /// splines.bb (types.h:101).
    pub bb: (Pt, Pt),
}

/// The per-edge record (C `Agedgeinfo_t` types.h:543-576, `ED_` accessor
/// lines 579-603).  Entries `[0..n_real_edges)` mirror the root model edges;
/// fast edges append.
#[derive(Clone)]
pub struct EdgeInfo {
    /// `agtail(e)`/`aghead(e)` — node-arena indices.
    pub tail: VNodeId,
    pub head: VNodeId,
    /// `ED_weight(e)` (types.h:574 int).
    pub weight: i32,
    /// `ED_xpenalty(e)` (types.h:573 short) — C's short; the port widens to
    /// i32 (values are CL_CROSS-scaled sums, far below 32 bits on every
    /// corpus path).
    pub xpenalty: i32,
    /// `ED_count(e)` (types.h:580 short) — same widening note.
    pub count: i32,
    /// `ED_minlen(e)` (types.h:592 int).
    pub minlen: i32,
    /// `ED_cutvalue(e)` (types.h:575 int) — the network simplex cut value.
    pub cutvalue: i32,
    /// `ED_tree_index(e)` (types.h:593 int) — the tree-edge slot in
    /// `Tree_edge`, `-1` while a non-tree edge (ns.c:45 `TREE_EDGE`).
    ///
    /// AD-6: C's records are calloc-zeroed (agbindrec), so a MODEL edge's
    /// `ED_tree_index` stays **0** through the whole pipeline — ns's -1
    /// sweep (ns.c:905-913) walks only the fast `ND_in` lists (chain
    /// images), never the model edge.  The default here must therefore be
    /// 0, not -1: dotsplines' `edge_cmp_ports` reads
    /// `ED_tree_index(main) & BWDEDGE` on the uncollected main edge, and a
    /// -1 there (`-1 & 32` = 32) spuriously swaps its port view (g197).
    pub tree_index: i32,
    /// `ED_showboxes(e)` (types.h:594 unsigned char).
    pub showboxes: u8,
    /// `ED_label(e)` (types.h:589).
    pub label: Option<Label>,
    /// The edge whose label RECORD this edge's `label` shares — C's
    /// `ED_label(rev) = ED_label(e)` pointer copy (mincross.c:1055,
    /// `flat_rev`'s reversal arm): a write through either `ED_label` is
    /// visible in both.  `None` = the record is this edge's own.  Reads and
    /// writes of an aliased label go through [`DotState::label_owner`].
    pub label_alias: Option<EdgeIx>,
    /// `ED_xlabel(e)` (types.h:590 macro, `Agedgeinfo_t.xlabel` types.h:551)
    /// — the exterior edge label record, `None` = C's NULL.  Written by
    /// `common_init_edge` (utils.c:524-530); placed by `addXLabels`
    /// (postproc.c:495-506).  T7a additive landing.
    pub xlabel: Option<Label>,
    /// `ED_head_label(e)` (types.h:586 macro, field :553) — the `headlabel`
    /// record `common_init_edge` makes (utils.c:532-537), `None` = C's NULL.
    /// Placed by `place_portlabel` (splines.c:1314) under the
    /// labelangle/labeldistance gate or by `addXLabels` as an exterior label.
    pub head_label: Option<Label>,
    /// `ED_tail_label(e)` (types.h:596 macro, field :561) — the `taillabel`
    /// record (utils.c:538-543).
    pub tail_label: Option<Label>,
    /// `ED_label_ontop(e)` (types.h:591).
    pub label_ontop: bool,
    /// `ED_edge_type(e)` (types.h:582 char) — `VIRTUAL` on fast edges
    /// (`new_virtual_edge`, fastgr.c:163), else the class1/class2 marks.
    pub edge_type: u8,
    /// `ED_conc_opp_flag(e)` (types.h:579).
    pub conc_opp_flag: bool,
    /// `ED_to_virt(e)` (types.h:571) — the edge's first virtual
    /// representative.
    pub to_virt: Option<EdgeIx>,
    /// `ED_adjacent(e)` (types.h:584) — a flat edge whose endpoints are
    /// adjacent (only unlabeled virtuals between them); set by
    /// `checkFlatAdjacent` (flat.c:211-240) at position time.
    pub adjacent: bool,
    /// `ED_dist(e)` (types.h:602) — flat-edge label width (flat.c:301/:321).
    pub dist: f64,
    /// `ED_to_orig(e)` (types.h:598) — a fast edge's original edge.
    pub to_orig: Option<EdgeIx>,
    /// `ED_tail_port(e)` (types.h:597) / `ED_head_port(e)` (types.h:588).
    /// `chkPort`'s resolution (utils.c:556-564) needs the shape's portfn,
    /// which stays render-side until T6; the fields carry the `Center`
    /// default so `ports_eq`/`new_virtual_edge` see C's unset shape.
    pub tail_port: EdgePort,
    pub head_port: EdgePort,
    /// `ED_spl(e)` (types.h:595 macro, `Agedgeinfo_t.spl` types.h:567
    /// `splines *`) — the installed spline.  `None` is C's NULL: the router
    /// (`clip_and_install`, splines.c:230) is the only writer (T6b), so
    /// readers before it runs (`top_bound`/`bot_bound`'s `ED_spl(f) ==
    /// NULL` guards, dotsplines.c:2095/:2111; `getsplinepoints`;
    /// `edge_normalize`'s `ED_spl(e)` test) see exactly C's pre-routing
    /// state.  The emit-surface attach (`cgraph::model::Layout::splines`)
    /// remains T7a's.
    pub spl: Option<Splines>,
}

/// C zero-fills the record (`agbindrec`); the ports become `Center` — C's
/// `static port Center = {.theta = -1, .clip = true}` is what the zeroed
/// `port` most closely reads as here (`ED_tail_port(e).clip` defaulting to
/// true).
impl Default for EdgeInfo {
    fn default() -> EdgeInfo {
        EdgeInfo {
            tail: 0,
            head: 0,
            weight: 0,
            xpenalty: 0,
            count: 0,
            minlen: 0,
            cutvalue: 0,
            tree_index: 0,
            showboxes: 0,
            label: None,
            label_alias: None,
            xlabel: None,
            head_label: None,
            tail_label: None,
            label_ontop: false,
            edge_type: 0,
            conc_opp_flag: false,
            to_virt: None,
            adjacent: false,
            dist: 0.0,
            to_orig: None,
            tail_port: Port::center(),
            head_port: Port::center(),
            spl: None,
        }
    }
}

/// The dot engine's working tables (design §3.1).  Built by the
/// `dot_init_*` family in [`super::dotinit`] (which the sequencer owns),
/// held for the duration of the `layout()` call, dropped with it.
#[derive(Default)]
pub struct DotState {
    /// `[0..n_real_nodes)` = `NodeId` creation order; virtual nodes append.
    pub node: Vec<NodeInfo>,
    /// `[0..n_real_edges)` = root edge index; fast edges append.
    pub edge: Vec<EdgeInfo>,
    /// The graph tree, preorder (root = `DOT_ROOT`).
    pub graphs: Vec<GraphInfo>,
    pub n_real_nodes: usize,
    pub n_real_edges: usize,
    /// C `static size_t Cmark` (decomp.c:29) — `decompose`'s mark
    /// generation, per state instead of a process global.
    pub comp_mark: usize,
    /// C `static node_t *Last_node` (decomp.c:28) — the component builder's
    /// list cursor.  dot2's `makeXnode` (rank.c:733-749) keeps a *separate*
    /// C static of the same name; the two never interleave (`dot2_rank`'s
    /// Xg arena is a distinct [`DotState`]), so the one field carries both.
    pub last_node: Option<VNodeId>,
    /// C `static int id` inside `weak` (rank.c:788) — the `_weak_%d` node
    /// counter of dot2's constraint graph.  A process static in C; per state
    /// here (one dot layout per state, and `weak` runs only on Xg's arena).
    pub weak_id: i32,
    /// C `static atomic_flag warned` inside `make_flat_adj_edges`
    /// (dotsplines.c:1141) — the one-shot record-shape warning gate.  A
    /// process static in C; per state here (one dot layout per state, and
    /// the aux-graph recursion that would re-enter is the unported
    /// dotsplines.c:1175 region).
    pub flat_record_warned: bool,
    /// C `static int routeinit` (routespl.c:35) — the `routesplinesinit`/
    /// `routesplinesterm` nesting counter (`++routeinit > 1` /
    /// `--routeinit > 0`, routespl.c:220/:233): the aux-graph recursion
    /// re-enters dot_splines and must not reset the counters mid-run.  A
    /// process static in C; per state here (T5-R16).
    pub routeinit: i32,
    /// C `static int nedges` (routespl.c:32) — the routesplinesterm GV_DEBUG
    /// counter (the T2-R1 unported trace channel; carried for the schema).
    pub route_nedges: i32,
    /// C `static size_t nboxes` (routespl.c:33) — the same trace's box
    /// counter.
    pub route_nboxes: usize,
    /// `Proutespline`'s working buffers (route.c's file statics `ops`/
    /// `opn`/`opl` plus `reallyroutespline`'s `tnas` array): grown once and
    /// reused for every edge of the layout, exactly C's static-hosting
    /// discipline, per state instead of `static mut` (P15).  Both buffers
    /// are fully rewritten before any read within a call, so reuse is
    /// output-identical — pinned by the debug NaN fill in
    /// [`crate::layout::support::pathplan::proutespline`].
    pub route_scratch: crate::layout::support::pathplan::RouteScratch,
    /// C `static int EdgeLabelsDone` (input.c:709, zeroed at `graph_init`,
    /// set to 1 at the end of `dot_splines_` — dotsplines.c:469).  The
    /// `addXLabels` gate reads it (postproc.c:426): with plain edge labels
    /// already placed by the spline phase, the exterior-label pass skips
    /// them.  A process static in C — one dot layout per state here, and
    /// graph_init resets it exactly where C does.
    pub edge_labels_done: bool,
    /// `GD_has_labels(agroot(g))` — the ROOT graph's label bitmask.  C's
    /// writers spell it `GD_has_labels(agraphof(n))` (utils.c:446),
    /// `GD_has_labels(sg)` with `sg = agraphof(agtail(e))` (:521-544) and
    /// `GD_has_labels(sg->root)` (input.c:840) — always the MAIN graph's
    /// record, even when the layout runs on a component subgraph.  The
    /// per-graph `GraphInfo::has_labels` stays the layout graph's own field
    /// (`GD_has_labels(g)`, read only by `rank.c:176`), which is 0 for a
    /// pack component — the C quirk that keeps `class2` from building
    /// edge-label virtual nodes in the multi-component pack branch.  In the
    /// unscoped run the two are the same value (see
    /// [`DotState::note_labels`]).
    pub root_has_labels: u8,
    /// `GD_bb(agroot(g))` — the MAIN graph's bounding box as seen from a
    /// component run.  `clip_and_install` grows `GD_bb(agraphof(agtail(e)))`
    /// (splines.c:243/:310), and `agraphof` is the node's ROOT graph
    /// (obj.c:187-196), never the layout graph: under `dotLayout(sg)` every
    /// routed spline expands the MAIN root's box in the component's local
    /// coordinates.  C shares that one record across components, so the
    /// port accumulates here and [`super::dotinit::pack_layout`] folds the
    /// result onto the merged root before packing — `packSubgraphs`'
    /// `compute_bb` overwrites it when the pack succeeds, which is why only
    /// the failed-pack paths (packmode=aspect) ever see these values.
    /// Zero-initialized like C's `agbindrec` record.
    pub main_root_bb: (Pt, Pt),
    /// The model-mutation bookkeeping the [`EdgeIndex`] frame reads:
    /// `model_epoch` is the wholesale bump (paths shifted), `model_gens` the
    /// per-`GraphIx` generation of each graph's own node dict/edge list.
    model_epoch: u64,
    model_gens: Vec<u64>,
    /// T9-C F1: the lazily built model enumeration index (the section docs
    /// at the shared walks carry the invariant list).  A `RefCell` because
    /// the walks take `&DotState` — the [`crate::gvc::Job::diagnostics`]
    /// precedent (RULEBOOK §6 T1 ledger item 4) — and every walk clones its
    /// answer out, so no borrow ever escapes a call.
    edge_index: RefCell<EdgeIndex>,
}

impl DotState {
    /// The empty tables; [`super::dotinit::dot_init_subg`] fills `graphs`,
    /// [`super::dotinit::dot_init_node_edge`] the node/edge arenas.
    pub fn new() -> DotState {
        DotState::default()
    }

    /// A graph's own node dict or edge list changed: `gi`'s sub-index (and,
    /// when `gi` is the root, the pair table) is rebuilt on the next query.
    /// EVERY such mutation must call this first, or the index serves stale
    /// lists.  The complete site set (T9-C audit, all main-model):
    /// - `rank.rs::delete_node` (node_induce's eviction — `nodes.remove` +
    ///   `edges.retain` over `gi` and each descendant),
    /// - `cluster.rs::agdelete` (mark_clusters' eviction — same shape),
    /// - `rank.rs::install_edge_up` (node_induce's `agsubedge` walk —
    ///   `edges.push` at each ancestor that lacked the edge).
    /// dot2's Xg and dotsplines' auxg are separate `Graph`s (see the pairing
    /// note at the shared walks); Xg's one index-shaped walk is
    /// `rank.rs::add_fast_edges`, a local bucket.
    pub fn touch_model(&mut self, gi: GraphIx) {
        if self.model_gens.len() <= gi {
            self.model_gens.resize(gi + 1, 0);
        }
        self.model_gens[gi] += 1;
    }

    /// The model changed wholesale — `dotinit.rs::remove_fill`'s
    /// `nodes.remove` + `edges.retain` + `subgraphs.remove`: the subgraph
    /// removal reshuffles every `GraphInfo::path`, so the whole frame is
    /// dropped rather than per graph dirtied.
    pub fn touch_model_all(&mut self) {
        self.model_epoch += 1;
    }

    /// `GD_has_labels(agraphof(x)) |= bits` — the ROOT graph's label record,
    /// which every init writer targets (see [`DotState::root_has_labels`]).
    /// When the layout graph IS the root (`DOT_ROOT`'s path empty) the
    /// per-graph field is kept in step, so `rank.c:176`'s `GD_has_labels(g)`
    /// reads the same value there; a component run leaves its own field 0.
    pub fn note_labels(&mut self, bits: u8) {
        self.root_has_labels |= bits;
        if self.graphs[DOT_ROOT].path.is_empty() {
            self.graphs[DOT_ROOT].has_labels = self.root_has_labels;
        }
    }

    pub fn graph(&self, g: GraphIx) -> &GraphInfo {
        &self.graphs[g]
    }

    pub fn graph_mut(&mut self, g: GraphIx) -> &mut GraphInfo {
        &mut self.graphs[g]
    }

    /// `dot_root(p)` (dotinit.c:520-523).
    pub fn dot_root(&self) -> GraphIx {
        DOT_ROOT
    }

    /// `g == agroot(g)` — the graph IS the main graph, not one of its
    /// subgraphs.  Distinct from `gi == DOT_ROOT` (`g == dot_root(g)`, the
    /// LAYOUT root), which a pack component also satisfies: C's
    /// `build_ranks` walks `GD_nlist` backward exactly for a graph that is
    /// not the main root (mincross.c:1223-1225), so a component takes the
    /// backward walk while the plain run does not.
    pub fn is_main_root(&self, gi: GraphIx) -> bool {
        self.graphs[gi].path.is_empty()
    }

    /// The edge whose label record C's pointer aliasing shares with `e`'s.
    /// C copies the RECORD POINTER (`ED_label(rev) = ED_label(e)`,
    /// mincross.c:1055), so a write through either spelling is one write;
    /// the port keeps per-edge values and follows this chain to the owner
    /// at every aliased read/write (see [`EdgeInfo::label_alias`]).
    pub fn label_owner(&self, e: EdgeIx) -> EdgeIx {
        let mut cur = e;
        while let Some(a) = self.edge[cur].label_alias {
            cur = a;
        }
        cur
    }

    /// [`DotState::label_owner`] for a node-side alias (`ND_label(vn) =
    /// ED_label(e)`, flat.c:170) — `None` when the node's label record is
    /// its own.
    pub fn node_label_owner(&self, n: VNodeId) -> Option<EdgeIx> {
        self.node[n].label_alias
    }
}

// ---------------------------------------------------------------------------
// graph_init's drawing slice (input.c:600-711)
// ---------------------------------------------------------------------------

/// C `late_int(g, attr, dflt, min)` (utils.c:40-53) over a *graph* attribute:
/// `agfindgraphattr` NULL (never declared at the root) → default; empty value
/// → default; `strtol`, `> INT_MAX` → default, `< min` → min.
pub fn late_int_graph(g: &Graph, name: &str, dflt: i64, min: i64) -> i64 {
    late_int_graph_at(g, &[], name, dflt, min)
}

/// [`late_int_graph`] at a subgraph path (`late_int(subg, agfindgraphattr(subg,
/// …), …)`, dotinit.c:297) — the pack component's own record inherits the
/// main graph's declarations through the subgraph chain.
pub fn late_int_graph_at(g: &Graph, path: &[usize], name: &str, dflt: i64, min: i64) -> i64 {
    if g.attr_def(path, AttrCat::Graph, name).is_none() {
        return dflt;
    }
    let raw = match g.attr(path, AttrCat::Graph, name) {
        Some(raw) if !raw.is_empty() => raw,
        _ => return dflt,
    };
    match crate::common::strconv::c_strtol(raw) {
        Some(v) if v <= i32::MAX as i64 => v.max(min),
        _ => dflt,
    }
}

/// C `late_double(g, attr, dflt, min)` (utils.c:56-70) over a graph
/// attribute.
fn late_double_graph_at(g: &Graph, path: &[usize], name: &str, dflt: f64, min: f64) -> f64 {
    if g.attr_def(path, AttrCat::Graph, name).is_none() {
        return dflt;
    }
    let raw = match g.attr(path, AttrCat::Graph, name) {
        Some(raw) if !raw.is_empty() => raw,
        _ => return dflt,
    };
    match crate::common::strconv::c_strtod(raw) {
        Some((v, _)) if v < min => min,
        Some((v, _)) => v,
        None => dflt,
    }
}

/// C `getdoubles2ptf` (input.c:476-502): a graph attribute in inches → a
/// pointf in points (`POINTS(x) = ROUND(x * POINTS_PER_INCH)`, geom.h:62 —
/// the rounded int lands in the double fields); one number fills both axes;
/// a trailing `!` returns `filled`.  `sscanf("%lf,%lf%c")` first, then —
/// whenever the first form did not produce two positive values —
/// `sscanf("%lf%c")` from the start.
fn getdoubles2ptf_at(g: &Graph, path: &[usize], name: &str) -> (Pt, bool) {
    let Some(p) = g.attr(path, AttrCat::Graph, name) else {
        return ((0.0, 0.0), false);
    };
    let points = |x: f64| c_round(x * crate::common::shape::POINTS_PER_INCH) as f64;
    // first form: "%lf,%lf%c"
    if let Some((x, n1)) = crate::common::strconv::c_strtod(p)
        && let Some(rest) = p[n1..].strip_prefix(',')
        && let Some((y, n2)) = crate::common::strconv::c_strtod(rest)
    {
        // the format's trailing %c matched iff a byte follows the number;
        // C initializes `c = '\0'`, so an unmatched %c is not `!`
        let c = rest[n2..].bytes().next();
        if x > 0.0 && y > 0.0 {
            return ((points(x), points(y)), c == Some(b'!'));
        }
        // i > 1 with a non-positive value: C falls through to the retry
    }
    // retry: "%lf%c" from the start (a non-`,` byte becomes c)
    if let Some((x, n1)) = crate::common::strconv::c_strtod(p)
        && x > 0.0
    {
        let c = p[n1..].bytes().next();
        return ((points(x), points(x)), c == Some(b'!'));
    }
    ((0.0, 0.0), false)
}

/// `setRatio` (input.c:584-608): the `ratio` attribute's kind.
fn set_ratio_at(g: &Graph, path: &[usize], drawing: &mut Drawing) {
    let Some(p) = g.attr(path, AttrCat::Graph, "ratio") else {
        return;
    };
    match p {
        "auto" => drawing.ratio_kind = Ratio::Auto,
        "compress" => drawing.ratio_kind = Ratio::Compress,
        "expand" => drawing.ratio_kind = Ratio::Expand,
        "fill" => drawing.ratio_kind = Ratio::Fill,
        _ => {
            if let Some((ratio, _)) = crate::common::strconv::c_strtod(p)
                && ratio > 0.0
            {
                // C: `atof(p) > 0.0`
                drawing.ratio_kind = Ratio::Value;
                drawing.ratio = ratio;
            }
        }
    }
}

/// C `maptoken` (utils.c:315-323) over graph_init's `clusterrank` table
/// (input.c:604-605, :699): `streq`-exact names, with `p == NULL`
/// (undeclared) and unknown values both taking the table's trailing LOCAL.
fn maptoken_clusterrank(p: Option<&str>) -> u8 {
    match p {
        Some("local") => LOCAL,
        Some("global") => GLOBAL,
        Some("none") => NOCLUST,
        _ => LOCAL,
    }
}

/// `graph_init`'s `GD_drawing`/`GD_` slice (input.c:600-711) — the facts the
/// dot phases read off the root graph record.  C runs this inside
/// `gvLayoutJobs` before the engine plugin call; the port folds it into
/// `dot_init_subg`'s record allocation.  The fontpath/imagepath halves and
/// the per-attribute sym caches (`N_*`/`E_*`) are the Job's/model's already;
/// the charset slice (`GD_charset = findCharset`, input.c:624) runs in
/// `gvc::Job::layout` — it precedes the plugin call there, i.e. before any
/// label parse, for every engine (T8: once per graph, unlike the per-label
/// warning this used to print); `CL_type` is parsed here onto the root
/// record (input.c:699, see [`maptoken_clusterrank`]); `Concentrate` is
/// written to [`crate::layout::LayoutCtx::concentrate`] at C's exact spot in
/// this function (input.c:700-701 — `p = agget(g, "concentrate");
/// Concentrate = mapbool(p);`, between the `clusterrank` and `State`
/// writes), through the exact [`super::dotinit::mapbool`] transcription.
///
/// Deferred: `do_graph_label` (input.c:711) — the graph label that sets
/// `GD_has_labels = GRAPH_LABEL`, `GD_label` and `GD_label_pos`
/// (input.c:840/:843/:866-880) — is T7a's (labels).
pub fn graph_init(g: &Graph, st: &mut DotState, ctx: &mut LayoutCtx) {
    graph_init_at(g, st, ctx, &[], true);
}

/// `initSubg` (dotinit.c:343-360) — the record a pack COMPONENT's
/// `dotLayout(sg)` starts from: a fresh `Agraphinfo_t` with only
/// quantum/dpi copied into its `GD_drawing`, and `GD_rankdir2`,
/// `GD_nodesep`, `GD_ranksep` (plus charset/fontnames, unused here) taken
/// from the main graph.  No `do_graph_label`, no `Concentrate` re-read, no
/// `CL_type`/`showboxes`/`exact_ranksep`/`has_labels` — the C quirk the
/// multi-component pack branch inherits (rank.c:176's `GD_has_labels(g)`
/// therefore reads 0 and `class2` builds no edge-label virtual nodes).
pub fn component_init(g: &Graph, st: &mut DotState, path: &[usize]) {
    graph_init_at(g, st, &mut LayoutCtx::default(), path, false);
}

fn graph_init_at(
    g: &Graph,
    st: &mut DotState,
    ctx: &mut LayoutCtx,
    path: &[usize],
    is_root: bool,
) {
    let points = |x: f64| c_round(x * crate::common::shape::POINTS_PER_INCH);
    // -- pure reads first (the model borrows end before the writes) --------
    let quantum = late_double_graph_at(g, path, "quantum", 0.0, 0.0);
    let dpi = {
        let resolution = late_double_graph_at(g, path, "resolution", 0.0, 0.0);
        late_double_graph_at(g, path, "dpi", resolution, 0.0)
    };
    // rankdir (input.c:635-651): LR/BT/RL, else TB.  use_rankdir's doubled
    // encoding (`(rankdir << 2) | rankdir`) matters only to the neato family;
    // dot's effective rankdir is the low bits.
    let rankdir = match g.attr(path, AttrCat::Graph, "rankdir") {
        Some("LR") => 1u8,
        Some("BT") => 2,
        Some("RL") => 3,
        _ => 0,
    };
    let nodesep = points(late_double_graph_at(g, path, "nodesep", 0.25, 0.02));
    // ranksep (input.c:657-668): `sscanf(p, "%lf", &xf) == 0` → default;
    // a *declared but empty* value makes sscanf return EOF (≠ 0), which in C
    // leaves `xf` indeterminate (uninitialized stack read — outside the ε=0
    // domain, like the Verbose traces); the port uses the default there too.
    let ranksep_xf = match g.attr(path, AttrCat::Graph, "ranksep") {
        Some(p) if !p.is_empty() => {
            let mut xf = match crate::common::strconv::c_strtod(p) {
                Some((v, _)) => v,
                None => 0.5,
            };
            if xf < 0.02 {
                xf = 0.02;
            }
            xf
        }
        _ => 0.5,
    };
    let exact_ranksep = g
        .attr(path, AttrCat::Graph, "ranksep")
        .is_some_and(|p| p.contains("equally"));
    let showboxes = late_int_graph_at(g, path, "showboxes", 0, 0).clamp(0, u8::MAX as i64) as u8;
    let mut drawing = Drawing {
        quantum,
        dpi,
        ..Drawing::default()
    };
    set_ratio_at(g, path, &mut drawing);
    let (size, filled) = getdoubles2ptf_at(g, path, "size");
    drawing.size = size;
    drawing.filled = filled;
    let (page, _) = getdoubles2ptf_at(g, path, "page");
    drawing.page = page;
    // C's `center`/`landscape` reads go through mapbool (utils.c:341-344,
    // `mapBool(p, false)`); the exact transcription lives in
    // [`crate::layout::dot::dotinit::mapbool`] — NOT
    // [`crate::common::shape::mapbool`], whose unknown-value fallthrough is
    // `true` (a T5-flag for that transcription's own M0 callers; the two
    // transcriptions differ deliberately).
    drawing.centered = super::dotinit::mapbool(g.attr(path, AttrCat::Graph, "center").unwrap_or(""));
    // rotate/orientation/landscape (input.c:690-696)
    drawing.landscape = match g.attr(path, AttrCat::Graph, "rotate") {
        Some(p) => crate::common::shape::text::c_atoi(p) == 90,
        None => match g.attr(path, AttrCat::Graph, "orientation") {
            Some(p) => matches!(p.as_bytes().first(), Some(b'l') | Some(b'L')),
            None => super::dotinit::mapbool(
                g.attr(path, AttrCat::Graph, "landscape").unwrap_or(""),
            ),
        },
    };
    if !is_root {
        // initSubg (dotinit.c:343-360): a pack component's fresh
        // `Agraphinfo_t` takes ONLY quantum/dpi from the main drawing, plus
        // the copied rankdir/nodesep/ranksep below.  Everything else is the
        // zeroed record — so `ratio`/`size`/`page`/`rotate`/`center`
        // are default (R_NONE, no size, upright, uncentered), `showboxes`
        // 0, `exact_ranksep` false, `CL_type` LOCAL and `GD_label` NULL
        // (no `do_graph_label` for a component: `graph_init` already ran
        // for the main graph before `doDot`).
        drawing = Drawing {
            quantum,
            dpi,
            ..Drawing::default()
        };
    }

    // -- writes -------------------------------------------------------------
    let root = st.graph_mut(DOT_ROOT);
    // CL_type (input.c:604-605, 699): `maptoken(agget(g, "clusterrank"),
    // {"local","global","none"}, {LOCAL,GLOBAL,NOCLUST,LOCAL})` — an
    // undeclared or unknown value takes the table's trailing LOCAL.
    // CL_type is a PROCESS global in C (globals.h:61), set once by the main
    // graph's graph_init; a component's fresh record does not reset it, so
    // the component run re-derives the same value here (the attribute is
    // inherited, so the read is the main graph's).
    root.cl_type = maptoken_clusterrank(g.attr(path, AttrCat::Graph, "clusterrank"));
    // Concentrate (input.c:700-701): `p = agget(g, "concentrate");
    // Concentrate = mapbool(p);` — the process global the dot phases read
    // (class2.c:214/:269-271, position.c:132, postproc.c:104), here on ctx.
    // A component run keeps the main graph's value: the global is set once,
    // by the root's `graph_init`.
    if is_root {
        ctx.concentrate =
            super::dotinit::mapbool(g.attr(path, AttrCat::Graph, "concentrate").unwrap_or(""));
    }
    root.rankdir = rankdir;
    root.nodesep = nodesep;
    root.ranksep = points(ranksep_xf);
    if is_root {
        root.exact_ranksep = exact_ranksep;
        root.showboxes = showboxes;
    }
    root.drawing = drawing;
    st.edge_labels_done = false;
    // input.c:711 — `do_graph_label(g)`: the root graph's label record
    // (`GD_has_labels |= GRAPH_LABEL`, `GD_label`, `GD_label_pos`); the
    // border half is the cluster tail, which the root skips.  A component
    // never gets one: initSubg leaves `GD_label` NULL.
    if is_root {
        do_graph_label(g, st, DOT_ROOT, &mut ctx.diagnostics);
    }
}

/// `do_graph_label` (input.c:826-903) — the graph/cluster label record: the
/// `label` attribute through `make_label`, `GD_has_labels |= GRAPH_LABEL`,
/// `GD_label_pos` (bottom at the root unless `labelloc=t`; top in a cluster
/// unless `labelloc=b`; `labeljust` l/r bits) and — clusters only — the
/// `GD_border` allowance the label's padded dimen occupies (swapped when the
/// drawing is flipped).
pub fn do_graph_label(g: &Graph, st: &mut DotState, gi: GraphIx, diag: &mut crate::layout::Diagnostics) {
    let Some(str) = g.attr(&st.graph(gi).path, AttrCat::Graph, "label") else {
        return;
    };
    if str.is_empty() {
        return;
    }
    // `agget` found a non-empty label
    st.note_labels(crate::cgraph::model::has_labels::GRAPH_LABEL);
    // input.c:852-857 — the font triple reads `sg`'s own attributes, not the
    // root's (a cluster [fontsize=8] label overrides the root default)
    let font = crate::common::shape::text::graph_font_at(g, &st.graph(gi).path);
    let mut html_diag = crate::common::shape::html::HtmlDiag::new(true);
    let label = crate::common::shape::text::make_graph_label_at(
        g,
        &st.graph(gi).path,
        &str,
        &font,
        &mut html_diag,
    );
    if html_diag.error {
        diag.record_count_only(crate::layout::DiagLevel::Err);
    }
    st.graph_mut(gi).label = Some(label);
    let labelloc = g
        .attr(&st.graph(gi).path, AttrCat::Graph, "labelloc")
        .unwrap_or("");
    // pos_flag: LABEL_AT_BOTTOM = 0 / AT_TOP = 1 / AT_LEFT = 2 / AT_RIGHT = 4
    let pos_flag = if gi != DOT_ROOT {
        if labelloc.starts_with('b') {
            0u8
        } else {
            1
        }
    } else if labelloc.starts_with('t') {
        1
    } else {
        0
    };
    let mut pos_flag = pos_flag;
    match g
        .attr(&st.graph(gi).path, AttrCat::Graph, "labeljust")
        .unwrap_or("")
        .as_bytes()
        .first()
    {
        Some(b'l') => pos_flag |= 2,
        Some(b'r') => pos_flag |= 4,
        _ => {}
    }
    st.graph_mut(gi).label_pos = pos_flag;
    if gi == DOT_ROOT {
        return;
    }
    // the cluster border allowance (input.c:880-901)
    let dimen = st.graph(gi).label.as_ref().expect("just set").dimen;
    let dimen = (
        dimen.0 + 4.0 * crate::common::shape::GAP, // XPAD
        dimen.1 + 2.0 * crate::common::shape::GAP, // YPAD
    );
    let flip = st.graph(DOT_ROOT).flip();
    let border = &mut st.graph_mut(gi).border;
    if !flip {
        let ix = if pos_flag & 1 != 0 { 2 } else { 0 }; // TOP_IX / BOTTOM_IX
        border[ix] = dimen;
    } else {
        // when rotated, the labels will be restored to TOP or BOTTOM
        let ix = if pos_flag & 1 != 0 { 1 } else { 3 }; // RIGHT_IX / LEFT_IX
        border[ix] = (dimen.1, dimen.0);
    }
}

// ---------------------------------------------------------------------------
// the fast-graph primitives (fastgr.c + utils.c + rank.c callers' needs)
// ---------------------------------------------------------------------------

/// `UF_find` (utils.c:105-114): union-find root with C's path halving.
pub fn uf_find(st: &mut DotState, n: VNodeId) -> VNodeId {
    let mut n = n;
    loop {
        match st.node[n].uf_parent {
            Some(p) if p != n => {
                // ND_UF_parent(n) = ND_UF_parent(ND_UF_parent(n))
                if let Some(gp) = st.node[p].uf_parent {
                    st.node[n].uf_parent = Some(gp);
                }
                n = st.node[n].uf_parent.unwrap_or(n);
            }
            _ => return n,
        }
    }
}

/// `UF_union` (utils.c:116-141): wire `u`'s and `v`'s sets together and
/// return the new root.  Returns the new root.
pub fn uf_union(st: &mut DotState, u: VNodeId, v: VNodeId) -> VNodeId {
    if u == v {
        return u;
    }
    let mut u = u;
    let mut v = v;
    if st.node[u].uf_parent.is_none() {
        st.node[u].uf_parent = Some(u);
        st.node[u].uf_size = 1;
    } else {
        u = uf_find(st, u);
    }
    if st.node[v].uf_parent.is_none() {
        st.node[v].uf_parent = Some(v);
        st.node[v].uf_size = 1;
    } else {
        v = uf_find(st, v);
    }
    if u == v {
        return u;
    }
    // C's tie-break reads ND_id (utils.c:132) — but the dot engine NEVER
    // assigns ND_id: its only writers live in the other engines' files
    // (fdpgen/fdpinit.c:101, neatogen/stuff.c:243/253/260, adjust.c:551,
    // sgd.c:42), and agbindrec zero-fills the record.  `ND_id(u) > ND_id(v)`
    // is therefore `0 > 0` — false — so C always takes the else branch and
    // the FIRST argument `u` becomes the root.
    st.node[v].uf_parent = Some(u);
    st.node[u].uf_size += st.node[v].uf_size;
    u
}

/// `UF_singleton` (utils.c:143-148).
pub fn uf_singleton(st: &mut DotState, u: VNodeId) {
    st.node[u].uf_size = 1;
    st.node[u].uf_parent = None;
    st.node[u].ranktype = NORMAL;
}

/// `UF_setname` (utils.c:150-155): `u` joins `v`'s set.  C asserts
/// `u == UF_find(u)`.
pub fn uf_setname(st: &mut DotState, u: VNodeId, v: VNodeId) {
    debug_assert_eq!(uf_find(st, u), u, "UF_setname: u must be its own root");
    st.node[u].uf_parent = Some(v);
    st.node[v].uf_size += st.node[u].uf_size;
}

/// `fast_edge` (fastgr.c:79-99): append `e` to `ND_out(tail)`/`ND_in(head)`.
fn fast_edge(st: &mut DotState, e: EdgeIx) {
    let (tail, head) = (st.edge[e].tail, st.edge[e].head);
    st.node[tail].out.push(e);
    st.node[head].inn.push(e);
}

/// `zapinlist` (fastgr.c:103-114): remove `e`, filling the hole with the
/// last member (order after removal matches C's swap).
fn zapinlist(list: &mut Vec<EdgeIx>, e: EdgeIx) {
    if let Some(i) = list.iter().position(|&x| x == e) {
        let last = list.len() - 1;
        list[i] = list[last];
        list.pop();
    }
}

/// `delete_fast_edge` (fastgr.c:117-121).
pub fn delete_fast_edge(st: &mut DotState, e: EdgeIx) {
    let (tail, head) = (st.edge[e].tail, st.edge[e].head);
    zapinlist(&mut st.node[tail].out, e);
    zapinlist(&mut st.node[head].inn, e);
}

/// `find_fast_edge` (fastgr.c:56-59 via `ffe` :32-54): scan the shorter
/// list first, exactly like C.
pub fn find_fast_edge(st: &DotState, u: VNodeId, v: VNodeId) -> Option<EdgeIx> {
    ffe(st, &st.node[u].out, &st.node[v].inn, u, v)
}

/// `find_flat_edge` (fastgr.c:66-68).
pub fn find_flat_edge(st: &DotState, u: VNodeId, v: VNodeId) -> Option<EdgeIx> {
    ffe(st, &st.node[u].flat_out, &st.node[v].flat_in, u, v)
}

/// `ffe` (fastgr.c:32-54).
fn ffe(
    st: &DotState,
    u_list: &[EdgeIx],
    v_list: &[EdgeIx],
    u: VNodeId,
    v: VNodeId,
) -> Option<EdgeIx> {
    if u_list.is_empty() || v_list.is_empty() {
        return None;
    }
    if u_list.len() < v_list.len() {
        for &e in u_list {
            if st.edge[e].head == v {
                return Some(e);
            }
        }
    } else {
        for &e in v_list {
            if st.edge[e].tail == u {
                return Some(e);
            }
        }
    }
    None
}

/// `safe_list_append` (fastgr.c:71-77).
fn safe_list_append(list: &mut Vec<EdgeIx>, e: EdgeIx) {
    if !list.contains(&e) {
        list.push(e);
    }
}

/// `other_edge` (fastgr.c:124-127) — `elist_append` over `ND_other(agtail)`
/// allocates the buffer when it was NULL (virtual nodes), so the pointer
/// bit goes with it (the [`NodeInfo::flat_out_list`] precedent).
pub fn other_edge(st: &mut DotState, e: EdgeIx) {
    let tail = st.edge[e].tail;
    st.node[tail].other_list = true;
    st.node[tail].other.push(e);
}

/// `safe_other_edge` (fastgr.c:130-133) — same buffer lifecycle through
/// `safe_list_append`'s `elist_append`.
pub fn safe_other_edge(st: &mut DotState, e: EdgeIx) {
    let tail = st.edge[e].tail;
    st.node[tail].other_list = true;
    safe_list_append(&mut st.node[tail].other, e);
}

/// `AGSEQ(e)` (types.h:591 macro on `Agedge_t.base.tag.seq`) for a fast
/// edge.  C assigns AGSEQ at model creation — the port's arena index for
/// the `[0..n_real_edges)` real edges — and `new_virtual_edge` copies
/// `AGSEQ(orig)` onto every virtual edge (fastgr.c:171, and again onto the
/// stack `fwdedge` copies of dotsplines.c:54), so a fast edge's sequence is
/// its original root's: walk `ED_to_orig` to the real edge.  The edgecmp
/// tiebreak (dotsplines.c:592/:634) is the reader.
pub fn agseq(st: &DotState, e: EdgeIx) -> u32 {
    let mut e = e;
    while e >= st.n_real_edges {
        match st.edge[e].to_orig {
            Some(o) => e = o,
            None => return u32::MAX, // no original: C's uninitialized AGSEQ
        }
    }
    e as u32
}

/// `virtual_node` (fastgr.c:251-267): a new arena node, `ND_node_type =
/// VIRTUAL`, `lw = rw = ht = 1`, `UF_size = 1`, prepended to `GD_nlist(g)`.
pub fn virtual_node(st: &mut DotState, g: GraphIx) -> VNodeId {
    let v = st.node.len();
    st.node.push(NodeInfo {
        node_type: VIRTUAL,
        lw: 1.0,
        rw: 1.0,
        ht: 1.0,
        uf_size: 1,
        ..NodeInfo::default()
    });
    fast_node(st, g, v);
    v
}

/// `fast_node` (fastgr.c:202-216): prepend to `GD_nlist(g)`.
pub fn fast_node(st: &mut DotState, g: GraphIx, n: VNodeId) {
    let old = st.graph(g).nlist;
    st.node[n].next = old;
    if let Some(old) = old {
        st.node[old].prev = Some(n);
    }
    let gi = st.graph_mut(g);
    gi.nlist = Some(n);
    st.node[n].prev = None;
}

/// `delete_fast_node` (fastgr.c:219-228): unlink from `GD_nlist(g)`.
pub fn delete_fast_node(st: &mut DotState, g: GraphIx, n: VNodeId) {
    if let Some(next) = st.node[n].next {
        st.node[next].prev = st.node[n].prev;
    }
    match st.node[n].prev {
        Some(prev) => st.node[prev].next = st.node[n].next,
        None => st.graph_mut(g).nlist = st.node[n].next,
    }
}

/// `flat_edge` (fastgr.c:270-275).
pub fn flat_edge(st: &mut DotState, g: GraphIx, e: EdgeIx) {
    let (tail, head) = (st.edge[e].tail, st.edge[e].head);
    // fastgr.c:217 — elist_append over the eagerly-allocated (real node) or
    // NULL (virtual node) list: the append makes the pointer non-NULL for
    // virtual nodes too.
    st.node[tail].flat_out_list = true;
    st.node[tail].flat_out.push(e);
    st.node[head].flat_in.push(e);
    let root = st.dot_root();
    st.graph_mut(root).has_flat_edges = true;
    st.graph_mut(g).has_flat_edges = true;
}

/// `new_virtual_edge` (fastgr.c:155-200): a fresh arena edge `u → v`, copying
/// `orig`'s counts/penalties/weight/minlen and the matching endpoint ports,
/// and wiring `ED_to_virt(orig)`/`ED_to_orig(e)` when `orig` is given.
fn new_virtual_edge(st: &mut DotState, u: VNodeId, v: VNodeId, orig: Option<EdgeIx>) -> EdgeIx {
    let e = st.edge.len();
    let (count, xpenalty, weight, minlen, tail_port, head_port, to_orig, set_to_virt) =
        match orig {
            Some(o) => {
                let (otail, ohead) = (st.edge[o].tail, st.edge[o].head);
                let tail_port = if u == otail {
                    st.edge[o].tail_port.clone()
                } else if u == ohead {
                    st.edge[o].head_port.clone()
                } else {
                    Port::center()
                };
                let head_port = if v == ohead {
                    st.edge[o].head_port.clone()
                } else if v == otail {
                    st.edge[o].tail_port.clone()
                } else {
                    Port::center()
                };
                (
                    st.edge[o].count,
                    st.edge[o].xpenalty,
                    st.edge[o].weight,
                    st.edge[o].minlen,
                    tail_port,
                    head_port,
                    Some(o),
                    st.edge[o].to_virt.is_none(),
                )
            }
            None => (1, 1, 1, 1, Port::center(), Port::center(), None, false),
        };
    st.edge.push(EdgeInfo {
        tail: u,
        head: v,
        edge_type: VIRTUAL,
        count,
        xpenalty,
        weight,
        minlen,
        tail_port,
        head_port,
        to_orig,
        ..EdgeInfo::default()
    });
    if let Some(o) = orig {
        if set_to_virt {
            st.edge[o].to_virt = Some(e);
        }
    }
    e
}

/// `virtual_edge` (fastgr.c:203-205).
pub fn virtual_edge(st: &mut DotState, u: VNodeId, v: VNodeId, orig: Option<EdgeIx>) -> EdgeIx {
    let e = new_virtual_edge(st, u, v, orig);
    fast_edge(st, e);
    e
}

/// `basic_merge` (fastgr.c:236-249): fold `e`'s numbers into `rep` and its
/// `ED_to_virt` chain.
fn basic_merge(st: &mut DotState, e: EdgeIx, rep: EdgeIx) {
    if st.edge[rep].minlen < st.edge[e].minlen {
        st.edge[rep].minlen = st.edge[e].minlen;
    }
    let mut rep = Some(rep);
    while let Some(r) = rep {
        st.edge[r].count += st.edge[e].count;
        st.edge[r].xpenalty += st.edge[e].xpenalty;
        st.edge[r].weight += st.edge[e].weight;
        rep = st.edge[r].to_virt;
    }
}

/// `merge_oneway` (fastgr.c:252-267).  C's glitch branch
/// (`rep == ED_to_virt(e) || e == ED_to_virt(rep)`) prints
/// `merge_oneway glitch` through `agwarningf` and returns without merging —
/// a corrupted-state diagnostic the callers' asserts preclude (DEV-009 class
/// 1 on an unreachable path); the port records it and returns, keeping the
/// same skip.
pub fn merge_oneway(ctx: &mut LayoutCtx, st: &mut DotState, e: EdgeIx, rep: EdgeIx) {
    let e_to_virt = st.edge[e].to_virt;
    let rep_to_virt = st.edge[rep].to_virt;
    if rep_to_virt == Some(e) || e_to_virt == Some(rep) {
        ctx.diagnostics
            .record(DiagLevel::Warn, "merge_oneway glitch\n");
        return;
    }
    debug_assert!(st.edge[e].to_virt.is_none(), "ED_to_virt(e) == NULL");
    st.edge[e].to_virt = Some(rep);
    basic_merge(st, e, rep);
}

/// C `ROUND(f)` (arith.h:48).  `pub(crate)` since T7: `super::support::pack`'s
/// `fillLine` (pack.c:123-126) rounds with the same macro.
pub(crate) fn c_round(f: f64) -> i32 {
    if f >= 0.0 {
        (f + 0.5) as i32
    } else {
        (f - 0.5) as i32
    }
}

/// `largeMinlen` (position.c:63-72) — the position phase's CONTINUE-class
/// diagnostic (design §6.4: `Edge length %f larger than maximum %d allowed.`
/// + `Check for overwide node(s).`), recorded here so the layout continues
/// with the clamped length.  T5 owns the wired caller.
fn large_minlen(ctx: &mut LayoutCtx, l: f64) -> f64 {
    ctx.diagnostics.record(
        DiagLevel::Err,
        format!(
            "Edge length {:.6} larger than maximum {} allowed.\nCheck for overwide node(s).\n",
            l,
            i32::MAX
        ),
    );
    i32::MAX as f64
}

/// `make_aux_edge` (position.c:183-199) — home module position.rs at T5;
/// hosted here because `interclust1` (class1.c:55-61) creates auxiliary
/// edges in the rank phase.  `ED_minlen(e) = ROUND(len)` after the
/// `largeMinlen` clamp.
pub fn make_aux_edge(
    ctx: &mut LayoutCtx,
    st: &mut DotState,
    u: VNodeId,
    v: VNodeId,
    len: f64,
    wt: i32,
) -> EdgeIx {
    let e = st.edge.len();
    let len = if len > i32::MAX as f64 {
        large_minlen(ctx, len)
    } else {
        len
    };
    st.edge.push(EdgeInfo {
        tail: u,
        head: v,
        minlen: c_round(len),
        weight: wt,
        ..EdgeInfo::default()
    });
    fast_edge(st, e);
    e
}

/// `ports_eq` (position.c:1004-1013).
pub fn ports_eq(st: &DotState, e: EdgeIx, f: EdgeIx) -> bool {
    let (e_head, f_head) = (&st.edge[e].head_port, &st.edge[f].head_port);
    let (e_tail, f_tail) = (&st.edge[e].tail_port, &st.edge[f].tail_port);
    e_head.defined == f_head.defined
        && ((e_head.p == f_head.p) || !e_head.defined)
        && ((e_tail.p == f_tail.p) || !e_tail.defined)
}

/// `agnnodes` (utils.c): the model node count.
pub fn agnnodes(g: &Graph) -> usize {
    g.iter_nodes().count()
}

// ---------------------------------------------------------------------------
// the shared model walks (agfstnode/agfstout slices used by rank.c and its
// phase callers)
//
// T9-C F1: the walks below read a lazily built per-graph index instead of
// re-filtering the whole root edge list per call.  Byte-exactness rests on
// two invariants, both checked against the pre-T9 filters they replace:
//
// 1. ORDER — every list is the same `(head AGSEQ, edge AGSEQ)` /
//    `(tail AGSEQ, edge AGSEQ)` sort the filters produced (`agedgeseqcmpf`,
//    edge.c:381-396; the arena index IS the AGSEQ).  The index is built by
//    one total sort over the same key, so the lists are identical.
// 2. FRESHNESS — the index frame carries the model-mutation bookkeeping
//    ([`DotState::model_epoch`]/[`DotState::model_gens`]): every mutation
//    of a model node dict or edge list dirties the graph it touched
//    ([`DotState::touch_model`], the complete site list is on that method)
//    or, when the whole model reshapes, the frame
//    ([`DotState::touch_model_all`]), and the next query rebuilds from the
//    model.
//
// RULEBOOK §1 record: the index is a LOOKUP-ONLY side table.  Nothing ever
// iterates it (no consumer sees anything but one keyed list), and the lists
// it hands out are ordered by the sort key above, so no enumeration order
// depends on the index's own layout — it is a `Vec` keyed by arena index
// (`GraphIx`), not a hash container.
//
// Pairing note: an index frame belongs to the (`DotState`, `Graph`) pair the
// helpers were called with.  The dot engine drives one model per state — the
// main model here, dot2's Xg (`rank.rs`) and dotsplines' auxg with their own
// fresh states — and the only Xg walk routed through a state's index is
// `add_fast_edges`' (see there); auxg never asks.
// ---------------------------------------------------------------------------

/// Compressed per-key lists: key `k`'s entries are
/// `flat[starts[k]..starts[k + 1]]` (a counting-sort grouping, so a key's
/// entries keep the order they had in the sorted slice).
#[derive(Default)]
struct EdgeLists {
    starts: Vec<u32>,
    flat: Vec<u32>,
}

impl EdgeLists {
    /// The list for key `k`; empty when `k` is past the built range (C's
    /// `ND_out(n)` of a node with no out-edges — including a virtual node,
    /// which the model has no edges for).
    fn list(&self, k: usize) -> &[u32] {
        if k + 1 >= self.starts.len() {
            return &[];
        }
        let (lo, hi) = (self.starts[k] as usize, self.starts[k + 1] as usize);
        &self.flat[lo..hi]
    }
}

/// One graph's slice of the index: `agfstout`/`agnxtout` and `agfstin`/
/// `agnxtin` per endpoint plus `agfstnode`/`agnxtnode`'s members.
struct SubIndex {
    /// Out-edges per tail, each list in `(head AGSEQ, edge AGSEQ)` order.
    out: EdgeLists,
    /// In-edges per head, each list in `(tail AGSEQ, edge AGSEQ)` order.
    inn: EdgeLists,
    /// The graph's members in creation order (`AGSEQ`).
    members: Vec<u32>,
}

/// Root edges grouped by endpoint pair, ascending by root index inside a
/// group — the `(tail, head, key)` → root-index resolution the pre-T9
/// `graph_out_edges` performed with a linear `find` over the whole root list.
/// Lookup-only: never iterated (RULEBOOK §1 record above).
struct PairIndex {
    /// `(tail, head, root index)`, sorted lexicographically.
    entries: Vec<(u32, u32, u32)>,
}

impl PairIndex {
    /// The first root edge with the triple, i.e. exactly the pre-T9
    /// `identity.iter().find(...)` — entries ascend by root index inside the
    /// `(tail, head)` group, and a triple absent from the root (`None`)
    /// drops the image, as the `filter_map` did.
    fn find(&self, g: &Graph, tail: usize, head: usize, key: &str) -> Option<u32> {
        let pair = (tail as u32, head as u32);
        let lo = self.entries.partition_point(|&(t, h, _)| (t, h) < pair);
        let hi = self.entries.partition_point(|&(t, h, _)| (t, h) <= pair);
        self.entries[lo..hi]
            .iter()
            .find(|&&(_, _, i)| g.edges[i as usize].key == key)
            .map(|&(_, _, i)| i)
    }
}

/// The lazily built enumeration index over the model graph the shared walks
/// address (see the section docs for the invariants and the pairing note).
#[derive(Default)]
struct EdgeIndex {
    /// The wholesale-model epoch ([`DotState::touch_model_all`]) this frame
    /// is valid for.
    epoch: u64,
    /// Per-`GraphIx` sub-indices, filled on first query — an arena-indexed
    /// `Vec`, not a hash container — with the [`DotState::model_gens`]
    /// generation each was built at.
    gens: Vec<u64>,
    subs: Vec<Option<SubIndex>>,
    /// The root-edge pair table with the root generation it was built at —
    /// the root's images resolve by position, so only a subgraph (non-root)
    /// query ever needs it.
    pairs: Option<(u64, PairIndex)>,
}

impl EdgeIndex {
    /// Drop the frame when the model moved wholesale since it was built.
    fn refresh(&mut self, st: &DotState) {
        if self.epoch != st.model_epoch {
            self.epoch = st.model_epoch;
            self.gens.clear();
            self.subs.clear();
            self.pairs = None;
        }
    }

    /// `gi`'s sub-index, built on first query and whenever `gi`'s own
    /// generation moved (the rank phase's cluster evictions and
    /// `agsubedge` installs touch single graphs; the frame keeps every
    /// other graph's slice — the root's out-lists survive a cluster's
    /// `node_induce` untouched, which is the walk that loops per member).
    fn sub(&mut self, st: &DotState, g: &Graph, gi: GraphIx) -> &SubIndex {
        let generation = st.model_gens.get(gi).copied().unwrap_or(0);
        if self.subs.len() <= gi {
            self.subs.resize_with(gi + 1, || None);
            self.gens.resize(gi + 1, u64::MAX);
        }
        if self.subs[gi].is_none() || self.gens[gi] != generation {
            let root_gen = st.model_gens.first().copied().unwrap_or(0);
            let pairs = match self.pairs {
                Some((at, ref pairs)) if at == root_gen => pairs,
                _ => {
                    self.pairs = Some((root_gen, build_pair_index(g)));
                    match self.pairs.as_ref() {
                        Some((_, pairs)) => pairs,
                        None => unreachable!("just stored"),
                    }
                }
            };
            let sub = build_sub_index(st, g, gi, pairs);
            self.subs[gi] = Some(sub);
            self.gens[gi] = generation;
        }
        self.subs[gi].as_ref().expect("just built")
    }
}

/// [`PairIndex`] over all root edges (`build_pair_index` is lazy: the root
/// graph's own walks never resolve by identity, so a root-only run — most of
/// the corpus — never pays for it).
fn build_pair_index(g: &Graph) -> PairIndex {
    let mut entries: Vec<(u32, u32, u32)> = g
        .edges
        .iter()
        .enumerate()
        .map(|(i, e)| (e.tail as u32, e.head as u32, i as u32))
        .collect();
    entries.sort_unstable();
    PairIndex { entries }
}

/// `(group key, root index)` rows, already ordered the way the lists must
/// read inside a group.
type GroupRows = Vec<(u32, u32, u32, u32)>;

/// Group `rows` by their first field into [`EdgeLists`] holding the third
/// (the root index).  A counting sort keeps the rows' order inside a group.
fn group_by_tail(rows: &[(u32, u32, u32, u32)]) -> EdgeLists {
    let mut maxk = 0u32;
    for row in rows {
        maxk = maxk.max(row.0);
    }
    let mut starts = vec![0u32; maxk as usize + 2];
    for row in rows {
        starts[row.0 as usize + 1] += 1;
    }
    for k in 1..starts.len() {
        starts[k] += starts[k - 1];
    }
    let mut flat = vec![0u32; rows.len()];
    let mut cursor = starts.clone();
    for row in rows {
        flat[cursor[row.0 as usize] as usize] = row.2;
        cursor[row.0 as usize] += 1;
    }
    EdgeLists { starts, flat }
}

/// Build `gi`'s sub-index: members from the graph's own node dict (the same
/// membership the per-root-node `contains_key` probe tested — node names are
/// unique in the root table, so dict entry ↔ member is a bijection), edge
/// lists from the graph's own images resolved to root indices.
///
/// The member bound is the node table's length (`Graph::n_nodes`), i.e.
/// `agfstnode`'s `n_seq` count, NOT `n_real_nodes`: dot's `realFillRanks`
/// fillers (mincross.c:988-999) are model nodes created after the input and
/// removed again by `removeFill` (dotinit.c:258-274), and every `agfstnode`
/// walk between those two points sees them.  Virtual nodes never enter a
/// dict, so they stay out either way.
fn build_sub_index(st: &DotState, g: &Graph, gi: GraphIx, pairs: &PairIndex) -> SubIndex {
    let path = st.graph(gi).path.clone();
    let sub = g.subgraph(&path);
    let mut members: Vec<u32> = sub.nodes.iter().map(|(_, &id)| id as u32).collect();
    members.sort_unstable();

    // out rows keyed (tail, root head, root index, image position), in rows
    // keyed (head, root tail, root index, image position) — one total sort
    // per direction, which is the pre-T9 filter's "collect in image order,
    // stable-sort by (root head, root index)" (the trailing image position
    // carries that stability; root indices are unique per graph, so it only
    // decides a duplicate image's order, which the port never creates).
    let mut out: GroupRows = Vec::with_capacity(sub.edges.len());
    let mut inn: GroupRows = Vec::with_capacity(sub.edges.len());
    for (j, e) in sub.edges.iter().enumerate() {
        let j = j as u32;
        // the root graph's images ARE the root edges
        let root = if path.is_empty() {
            Some(j)
        } else {
            pairs.find(g, e.tail, e.head, &e.key)
        };
        let Some(i) = root else { continue };
        let (root_tail, root_head) = {
            let re = &g.edges[i as usize];
            (re.tail as u32, re.head as u32)
        };
        out.push((e.tail as u32, root_head, i, j));
        inn.push((e.head as u32, root_tail, i, j));
    }
    out.sort_unstable();
    inn.sort_unstable();
    SubIndex {
        out: group_by_tail(&out),
        inn: group_by_tail(&inn),
        members,
    }
}

/// `agfstnode(g)`/`agnxtnode(g, n)` over the graph at `gi`: its live
/// members in creation order.  Reads the index ([`SubIndex::members`]);
/// the membership semantics are the model dict's — see
/// [`build_sub_index`].
pub fn members_of(st: &DotState, g: &Graph, gi: GraphIx) -> Vec<VNodeId> {
    let mut idx = st.edge_index.borrow_mut();
    idx.refresh(st);
    idx.sub(st, g, gi)
        .members
        .iter()
        .map(|&id| id as VNodeId)
        .collect()
}

/// `agfstout(root, n)` over the ROOT graph's own edge list: root arena
/// indices per tail, in `(head AGSEQ, edge AGSEQ)` order (edge.c:381-396's
/// `agedgeseqcmpf`; the arena index is the edge AGSEQ).
pub fn root_out_edges(st: &DotState, g: &Graph, n: VNodeId) -> Vec<EdgeIx> {
    graph_out_edges(st, g, DOT_ROOT, n)
}

/// `agfstout(g, n)` for the graph at `gi`: the root arena indices of `gi`'s
/// installed out-edge images for tail `n`, in `(head AGSEQ, edge AGSEQ)`
/// order.  An image maps to its root edge by the identity triple
/// (tail, head, key) — the one logical edge shared by every installing
/// graph (`installedge`, model.rs).
pub fn graph_out_edges(st: &DotState, g: &Graph, gi: GraphIx, n: VNodeId) -> Vec<EdgeIx> {
    let mut idx = st.edge_index.borrow_mut();
    idx.refresh(st);
    idx.sub(st, g, gi)
        .out
        .list(n)
        .iter()
        .map(|&e| e as EdgeIx)
        .collect()
}

/// `agfstin(g, n)` over the ROOT graph: the installed in-edge images for
/// head `n`, ordered by **(tail AGSEQ, edge AGSEQ)** — the mirror of
/// [`graph_out_edges`] under `in_seq`'s `agedgeseqcmpf` (edge.c:381-396).
pub fn graph_in_edges(st: &DotState, g: &Graph, gi: GraphIx, n: VNodeId) -> Vec<EdgeIx> {
    let mut idx = st.edge_index.borrow_mut();
    idx.refresh(st);
    idx.sub(st, g, gi)
        .inn
        .list(n)
        .iter()
        .map(|&e| e as EdgeIx)
        .collect()
}

// ---------------------------------------------------------------------------
// unit pins — the enumeration index against the filters it replaced
// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;
    use crate::cgraph::parser::parse_dot;

    /// The pre-T9 transcriptions, verbatim (`members_of`'s per-root-node
    /// probe and the two all-edge filters with their stable sorts) — the
    /// index must return exactly these lists, order included.
    mod naive {
        use super::*;

        pub fn members(st: &DotState, g: &Graph, gi: GraphIx) -> Vec<VNodeId> {
            let sub = g.subgraph(&st.graph(gi).path);
            (0..g.n_nodes())
                .filter(|id| sub.nodes.contains_key(&g.node_key(*id)))
                .collect()
        }

        fn identity(g: &Graph) -> Vec<(VNodeId, VNodeId, &str, EdgeIx)> {
            g.edges
                .iter()
                .enumerate()
                .map(|(i, e)| (e.tail, e.head, e.key.as_str(), i))
                .collect()
        }

        pub fn out(st: &DotState, g: &Graph, gi: GraphIx, n: VNodeId) -> Vec<EdgeIx> {
            let sub = g.subgraph(&st.graph(gi).path);
            let identity = identity(g);
            let mut list: Vec<EdgeIx> = sub
                .edges
                .iter()
                .filter(|e| e.tail == n)
                .filter_map(|e| {
                    identity
                        .iter()
                        .find(|(t, h, k, _)| *t == e.tail && *h == e.head && *k == e.key)
                        .map(|(_, _, _, i)| *i)
                })
                .collect();
            list.sort_by_key(|&i| (g.edges[i].head, i));
            list
        }

        pub fn inn(st: &DotState, g: &Graph, gi: GraphIx, n: VNodeId) -> Vec<EdgeIx> {
            let sub = g.subgraph(&st.graph(gi).path);
            let identity = identity(g);
            let mut list: Vec<EdgeIx> = sub
                .edges
                .iter()
                .filter(|e| e.head == n)
                .filter_map(|e| {
                    identity
                        .iter()
                        .find(|(t, h, k, _)| *t == e.tail && *h == e.head && *k == e.key)
                        .map(|(_, _, _, i)| *i)
                })
                .collect();
            list.sort_by_key(|&i| (g.edges[i].tail, i));
            list
        }
    }

    /// Every graph × every node: the index equals the filters.  Run before
    /// and after each mutation below — a `touch_model` the mutation sites
    /// forget would show up here as a stale (shorter/longer/reordered) list.
    #[test]
    fn enumeration_index_matches_the_filters_and_tracks_mutations() {
        let src = "\
digraph G {
  a -> b; a -> b; a -> c [key=\"k1\"]; b -> a; a -> a;
  subgraph cluster_C {
    c -> a; a -> c;
    subgraph {
      rank=same; a; b;
    }
    d -> e; e -> d; d -> d; c -> d;
  }
  c -> d; e -> c;
}";
        let mut g = parse_dot(src).expect("parse");
        let mut st = DotState::new();
        let mut ctx = crate::layout::LayoutCtx::default();
        crate::layout::dot::dotinit::dot_init_subg(&g, &mut st, &mut ctx);
        crate::layout::dot::dotinit::dot_init_node_edge(&mut g, &mut st, &mut Default::default());
        assert!(st.graphs.len() >= 3, "root + cluster + anonymous subgraph");

        fn check(st: &DotState, g: &Graph) {
            for gi in 0..st.graphs.len() {
                assert_eq!(
                    members_of(st, g, gi),
                    naive::members(st, g, gi),
                    "members of graph {gi}"
                );
                for n in 0..st.n_real_nodes {
                    assert_eq!(
                        graph_out_edges(st, g, gi, n),
                        naive::out(st, g, gi, n),
                        "out-edges of graph {gi} tail {n}"
                    );
                    assert_eq!(
                        graph_in_edges(st, g, gi, n),
                        naive::inn(st, g, gi, n),
                        "in-edges of graph {gi} head {n}"
                    );
                }
            }
        }
        check(&st, &g);

        // the rank eviction shape (`delete_node`/`agdelete`): drop a node
        // image and its incident edges from the cluster, dirty that graph,
        // and every query must reflect it
        let cl = (0..st.graphs.len())
            .find(|&gi| g.subgraph(&st.graph(gi).path).name == "cluster_C")
            .expect("cluster_C");
        let (d, _) = g
            .iter_nodes()
            .find(|(_, n)| n.name == "d")
            .expect("node d");
        let path = st.graph(cl).path.clone();
        let name = g.node(d).name.clone();
        g.subgraph_mut(&path).nodes.remove(&name);
        g.subgraph_mut(&path)
            .edges
            .retain(|e| e.tail != d && e.head != d);
        st.touch_model(cl);
        check(&st, &g);
        assert!(
            !members_of(&st, &g, cl).contains(&d),
            "the evicted node left the cluster's members"
        );

        // the `agsubedge` shape (`install_edge_up`): push a root edge image
        // into a graph that lacked it — the index must serve the new image
        let img = g.edges[g.edges.len() - 1].clone();
        let target = (0..st.graphs.len())
            .find(|&gi| {
                !g.subgraph(&st.graph(gi).path)
                    .edges
                    .iter()
                    .any(|e| e.tail == img.tail && e.head == img.head && e.key == img.key)
            })
            .expect("a graph lacking the last root edge");
        let tpath = st.graph(target).path.clone();
        g.subgraph_mut(&tpath).push_edge(img);
        st.touch_model(target);
        check(&st, &g);

        // the wholesale shape (`remove_fill`): paths shift, the frame drops
        st.touch_model_all();
        check(&st, &g);
    }
}
