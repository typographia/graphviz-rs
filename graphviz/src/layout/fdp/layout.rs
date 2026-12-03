//! layout.c — the main bookkeeping: the derived-graph construction
//! (`deriveGraph` :380-525), the port machinery (`getEdgeList` :549-604 /
//! `genPorts` :613-654 / `expandCluster` :662-696), the per-level pipeline
//! (`layout` :800-923), the box + translation passes (`finalCC` :79-175,
//! `evalPositions` :236-269, `setBB` :926-939, `setClustNodes` :715-770),
//! the cluster discovery (`mkClusters` :960-1000), the graph init
//! (`fdp_init_graph` :1002-1012), `fdpLayout` (:1014-1033) and
//! `fdpSplines` (:1035-1061).

use super::clustmap::is_a_cluster;
use super::{
    Fdp, GData, GraphRef, Port, ProcessStreams, CL_OFFSET, GAP, P_FIX, P_PIN, P_SET,
};
use crate::cgraph::model::{AttrCat, EdgeSlot, Graph, GraphKind, NodeId};
use crate::layout::{DiagLevel, LayoutCtx, LayoutFailure};

type Pt = (f64, f64);
type Boxf = (Pt, Pt);

/// geom.h:58/:64 — `PS2INCH(p)` (points → inches).
#[inline]
pub(crate) fn ps2inch(v: f64) -> f64 {
    v / crate::common::shape::POINTS_PER_INCH
}

/// geom.h:58/:64 — `INCH2PS(p)` (inches → points).
#[inline]
pub(crate) fn inch2ps(v: f64) -> f64 {
    v * crate::common::shape::POINTS_PER_INCH
}

/// layout.h's `xparams` (xlayout.h:15-21) — the phase-2 handoff both
/// force phases share.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct XParams {
    pub num_iters: i32,
    pub t0: f64,
    pub k: f64,
    pub c: f64,
    pub loopcnt: i32,
}

/// layout_info (layout.c:54-61) — `rootg`/`G_width`/`G_height`/`gid` are
/// the record's own fields (the port's reads inline them at init_info /
/// finalCC; they stay for the record's transcription completeness).
#[allow(dead_code, reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs")]
pub(crate) struct LayoutInfo {
    /// `rootg` — the graph passed to fdp_layout.
    pub rootg: GraphRef,
    /// `G_coord` — find-only (layout.c:946).
    pub g_coord: bool,
    /// `G_width`/`G_height` (layout.c:947-948).
    pub g_width: bool,
    pub g_height: bool,
    pub gid: u32,
    pub pack: crate::layout::support::pack::PackInfo,
}

/// dndata (fdp.h:74-80) plus the builtin fields a derived node carries.
#[derive(Clone, Debug, Default)]
pub(crate) struct Dn {
    /// the shadowed `Agnode_t` chunk address — layout.c's pointer
    /// comparisons (`hd > tl` :466-469, `n < other` :634) read THIS, not
    /// the creation order.
    pub addr: u64,
    /// `ND_clust(dn)` — the cluster path when this is a cluster image.
    pub clust: Option<Vec<usize>>,
    /// `ANODE(dn)` — the real node when this is a real-node image; a PORT
    /// has neither (IS_PORT, fdp.h:87).
    pub anode: Option<NodeId>,
    /// `ND_id` — assigned by id++; the NameCollisionCrash double-assigns
    /// it past the bitarray's size (comp.c:70-131).
    pub id: i32,
    /// `DEG` — distinct derived neighbors.
    pub deg: i32,
    /// `WDEG` — the multiedge-inclusive degree.
    pub wdeg: i32,
    /// `DISP`.
    pub disp: [f64; 2],
    /// `ND_pos` (inches).
    pub pos: [f64; 2],
    /// `ND_pinned` — copied from the real node (layout.c:448-452).
    pub pinned: u8,
    pub width: f64,
    pub height: f64,
    pub lw: f64,
    pub rw: f64,
    pub ht: f64,
}

/// One connected component of a derived graph: the members (ascending
/// derived NodeId — the subgraph's n_seq order) and the induced edges.
#[derive(Clone, Debug, Default)]
pub(crate) struct Component {
    pub members: Vec<usize>,
    /// induced edges: derived-edge indices, per tail in member order, each
    /// tail's by (head AGSEQ, edge AGSEQ) — the subgraph dict order.
    pub edges: Vec<usize>,
}

/// The derived graph: `agopen("derived", Agstrictdirected)` (layout.c:394)
/// plus its `Agnodeinfo_t`/`Agedgeinfo_t`/`gdata` side tables.
pub(crate) struct DerivedGraph {
    /// the standalone scratch graph (its own node_table; NodeIds here are
    /// ITS indices).
    pub g: Graph,
    /// dndata rows indexed by the derived NodeId.
    pub dn: Vec<Dn>,
    /// `ED_dist`/`ED_factor`/`ED_count`, derived-edge indexed.
    pub de_dist: Vec<f64>,
    pub de_factor: Vec<f64>,
    pub de_count: Vec<i32>,
    /// `ED_to_virt` — the REAL edge list per derived edge (addEdge).
    pub de_real: Vec<Vec<usize>>,
    /// `PORTS(dg)` — bport_t with DERIVED node ids and DERIVED edge ids.
    pub ports: Vec<Port>,
    /// `BB(dg)` (inches).
    pub bb: Boxf,
    /// per-component `GD_bb` (POINTS — compute_bb's domain), in cc order.
    pub cc_bb: Vec<Boxf>,
}

impl DerivedGraph {
    pub fn new() -> Self {
        DerivedGraph {
            g: Graph::new(GraphKind::Digraph, "derived", true),
            dn: Vec::new(),
            de_dist: Vec::new(),
            de_factor: Vec::new(),
            de_count: Vec::new(),
            de_real: Vec::new(),
            ports: Vec::new(),
            bb: ((0.0, 0.0), (0.0, 0.0)),
            cc_bb: Vec::new(),
        }
    }

    /// `IS_PORT(n)` (fdp.h:87): neither image.
    pub fn is_port(&self, n: usize) -> bool {
        self.dn[n].anode.is_none() && self.dn[n].clust.is_none()
    }

    /// agfstnode walk order (the subgraph's n_seq = creation order).
    pub fn nodes(&self) -> Vec<usize> {
        (0..self.dn.len()).collect()
    }

    /// agfstout order: (head AGSEQ, edge AGSEQ) over this node's out-edges.
    pub fn out_edges(&self, n: usize) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.g.edges.len())
            .filter(|&i| self.g.edges[i].tail == n)
            .collect();
        v.sort_by_key(|&i| (self.g.edges[i].head, i));
        v
    }

    /// agfstedge/agnxtedge order: out-edges then non-loop in-edges
    /// (edge.c:89-116).
    pub fn edges_of(&self, n: usize) -> Vec<usize> {
        let mut v = self.out_edges(n);
        let mut ins: Vec<usize> = (0..self.g.edges.len())
            .filter(|&i| self.g.edges[i].head == n && self.g.edges[i].tail != n)
            .collect();
        ins.sort_by_key(|&i| (self.g.edges[i].tail, i));
        v.extend(ins);
        v
    }

    /// `mkDeriveNode` (layout.c:180-189): find-or-create + the zeroed
    /// dndata/ND_pos — the find arm RESETS the payload (the C leaks a
    /// fresh zeroed record over the first), the NameCollisionCrash shape.
    fn mk_derive_node(&mut self, name: &str) -> usize {
        let id = self.g.add_node(&[], name);
        if id == self.dn.len() {
            // the NEW-node arm: the shadow's agnode chunk IS the
            // Agnode_t address the C's pointer comparisons read
            let addr = super::cshadow::derive_node();
            self.dn.push(Dn {
                addr,
                ..Dn::default()
            });
        } else {
            // the find arm allocates nothing — the Agnode_t POINTER is
            // unchanged (only the dndata/ND_pos re-alloc zeroed)
            let old = self.dn[id].addr;
            self.dn[id] = Dn {
                addr: old,
                ..Dn::default()
            };
        }
        id
    }

    /// `agedge(dg, tl, hd, NULL, 1)` on the strict digraph: find-or-create
    /// with the pointer-ordered tail (layout.c:466-469 — the shadowed
    /// chunk addresses ARE the C's pointer order).
    fn agedge_ordered(&mut self, tl: usize, hd: usize, ta: u64, ha: u64) -> (usize, bool) {
        let (t, h) = if ha > ta { (tl, hd) } else { (hd, tl) };
        match self.g.add_edge(&[], t, h, None) {
            EdgeSlot::New(i) => {
                self.de_dist.push(0.0);
                self.de_factor.push(0.0);
                self.de_count.push(0);
                self.de_real.push(Vec::new());
                (i, true)
            }
            EdgeSlot::Existing(i) => (i, false),
            EdgeSlot::Refused => {
                let i = self
                    .g
                    .find_edge(&[], t, h, None)
                    .expect("the strict refusal names an existing pair");
                (i, false)
            }
        }
    }
}

/// The two DISP rows (Rust's borrow split): returns (a's, b's).
pub(crate) fn disp_pair(
    dg: &mut DerivedGraph,
    a: usize,
    b: usize,
) -> (&mut [f64; 2], &mut [f64; 2]) {
    if a < b {
        let (l, r) = dg.dn.split_at_mut(b);
        (&mut l[a].disp, &mut r[0].disp)
    } else {
        let (l, r) = dg.dn.split_at_mut(a);
        (&mut r[0].disp, &mut l[b].disp)
    }
}

/// `fdp_init_graph` (layout.c:1002-1012), IN ORDER.
pub(crate) fn fdp_init_graph(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    st: &mut Fdp,
    streams: &mut ProcessStreams,
) -> Result<(), LayoutFailure> {
    // :1004 — setEdgeType(g, EDGETYPE_LINE)
    st.edge_type = crate::layout::neato::state::set_edge_type(g, crate::common::spline::EDGETYPE_LINE);
    // :1005 — GD_alg(g) = gv_alloc(sizeof(gdata)) (ZEROED — the root reads
    // as port-less, a fact the NameCollisionCrash depends on)
    // (the port's root gdata is Fdp::root_bb + the empty defaults)
    // :1006-1007 — the dim clamp: GD_ndim = late_int("dim", dflt 2, min 2),
    // then Ndim = MIN(.., MAXDIM)
    let dim = late_int_graph(g, "dim", 2, 2);
    st.ndim = dim.min(10) as usize;
    g.layout.ndim = st.ndim;
    // :1009 — mkClusters
    let mut cl: crate::common::fxhash::FxHashMap<Vec<usize>, Vec<Vec<usize>>> =
        crate::common::fxhash::FxHashMap::default();
    let mut gdata: crate::common::fxhash::FxHashMap<Vec<usize>, GData> =
        crate::common::fxhash::FxHashMap::default();
    mk_clusters(g, &[], None, &mut cl, &mut gdata);
    st.clust_list = cl;
    st.clust = gdata;
    // :1010 — fdp_initParams (BEFORE :1011 fdp_init_node_edge — the K
    // order is load-bearing, fdpinit.c:72)
    super::tlayout::fdp_init_params(g, st, ctx);
    // :1011 — fdp_init_node_edge
    super::init::fdp_init_node_edge(g, ctx, st, streams)?;
    Ok(())
}

/// `late_int(g, attr, dflt, min)` (utils.c:88-96), the GRAPH form.
pub(crate) fn late_int_graph(g: &Graph, name: &str, dflt: i64, min: i64) -> i64 {
    let raw = match g.attr(&[], AttrCat::Graph, name) {
        Some(raw) if !raw.is_empty() => raw,
        _ => return dflt,
    };
    match crate::common::strconv::c_strtol(raw) {
        Some(v) if v <= i32::MAX as i64 => v.max(min),
        _ => dflt,
    }
}

/// `mkClusters` (layout.c:960-1000): ONE scan of agfstsubg in creation
/// order; clusters bind their gdata, plain subgraphs are recursed INTO
/// with the SAME list (the hoisting).
fn mk_clusters(
    g: &Graph,
    path: &[usize],
    pclist: Option<&mut Vec<Vec<usize>>>,
    cl: &mut crate::common::fxhash::FxHashMap<Vec<usize>, Vec<Vec<usize>>>,
    gdata: &mut crate::common::fxhash::FxHashMap<Vec<usize>, GData>,
) {
    match pclist {
        Some(list) => mk_clusters_walk(g, path, list, cl, gdata),
        None => {
            // :967-970 — the fresh list; [0] gets the NULL filler in C
            // (the port's arrays are 1-based by convention, stored here
            // as discovery order)
            let mut list = Vec::new();
            mk_clusters_walk(g, path, &mut list, cl, gdata);
            // :991-998 — GD_n_cluster = LIST_SIZE - 1; detach only when
            // non-empty (the port stores the discovered order directly)
            cl.insert(path.to_vec(), list);
        }
    }
}

/// The scan body (the `pclist`-threaded recursion).
fn mk_clusters_walk(
    g: &Graph,
    path: &[usize],
    list: &mut Vec<Vec<usize>>,
    cl: &mut crate::common::fxhash::FxHashMap<Vec<usize>, Vec<Vec<usize>>>,
    gdata: &mut crate::common::fxhash::FxHashMap<Vec<usize>, GData>,
) {
    for i in 0..g.subgraph(path).subgraphs.len() {
        let mut sub = path.to_vec();
        sub.push(i);
        if is_a_cluster(g, &sub) {
            // :978-982 — the gdata bind: LEVEL = LEVEL(parent) + 1,
            // GPARENT = parent (LEVEL(root) is the zeroed 0)
            let level = path.len() as i32 + 1;
            gdata.insert(
                sub.clone(),
                GData {
                    bb: ((0.0, 0.0), (0.0, 0.0)),
                    ports: Vec::new(),
                    level,
                    parent: if path.is_empty() {
                        None
                    } else {
                        Some(GraphRef::Cluster(path.to_vec()))
                    },
                },
            );
            list.push(sub.clone());
            mk_clusters(g, &sub, None, cl, gdata);
        } else {
            // :986-988 — recursed with the SAME list
            mk_clusters(g, &sub, Some(list), cl, gdata);
        }
    }
}

/// `init_info` (layout.c:944-952).
fn init_info(g: &Graph, st: &Fdp) -> LayoutInfo {
    let _ = st;
    LayoutInfo {
        rootg: GraphRef::Root,
        g_coord: g.attr_def(&[], AttrCat::Graph, "coords").is_some(),
        g_width: g.attr_def(&[], AttrCat::Graph, "width").is_some(),
        g_height: g.attr_def(&[], AttrCat::Graph, "height").is_some(),
        gid: 0,
        pack: build_pack_info(g),
    }
}

/// `getPackInfo(g, l_node, CL_OFFSET / 2, &pack)` (layout.c:951).
fn build_pack_info(g: &Graph) -> crate::layout::support::pack::PackInfo {
    use crate::layout::support::pack::*;
    let mut pinfo = PackInfo::default();
    let pack_attr = g.attr(&[], AttrCat::Graph, "pack").map(str::to_string);
    // getPack(g, dflt_margin, dflt_margin) — pack.c:1269-1282
    pinfo.margin =
        get_pack_from_attr(pack_attr.as_deref(), CL_OFFSET / 2, CL_OFFSET / 2) as u32;
    pinfo.do_splines = false;
    pinfo.fixed = None;
    // getPackModeInfo(g, dflt l_node, pinfo) — the packmode/pack grammar
    let mode_attr = g
        .attr(&[], AttrCat::Graph, "packmode")
        .map(str::to_string)
        .or_else(|| pack_attr.clone());
    pinfo.mode = parse_pack_mode_info(mode_attr.as_deref(), PackMode::Node, &mut pinfo);
    pinfo
}

/// `fdpLayout` (layout.c:1014-1033).  `Ok(false)` is C's non-zero return:
/// the level failed (the two-non-comparable-clusters error is already on the
/// diagnostic channel), so the caller returns WITHOUT setClustNodes,
/// evalPositions or setBB — every coordinate keeps its zero default and the
/// emitted graph carries bb="0,0,0,0", exactly like C's un-postprocessed model.
pub(crate) fn fdp_layout_body(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    st: &mut Fdp,
    streams: &mut ProcessStreams,
) -> Result<bool, LayoutFailure> {
    REAL_TAIL.with(|c| *c.borrow_mut() = g.edges.iter().map(|e| e.tail).collect());
    REAL_HEAD.with(|c| *c.borrow_mut() = g.edges.iter().map(|e| e.head).collect());
    let mut info = init_info(g, st);
    let mut counter: usize = 0;
    // :1019 — layout(g, &info, &counter); nonzero propagates out
    let r = do_layout(g, &[], &GraphRef::Root, &mut info, st, streams, ctx, &mut counter)?;
    if r != 0 {
        // the model is never post-processed: publish the zeroed pre-layout
        // surface so the emitters read what C's still-default records hold
        super::post::publish_failed_layout(g, st);
        return Ok(false);
    }
    // :1023 — setClustNodes(g)
    set_clust_nodes(g, st);
    // :1024 — evalPositions(g, g)
    eval_positions(g, &[], st);
    // :1030 — setBB(g)
    set_bb(g, st, &[]);
    Ok(true)
}

/// `layout` (layout.c:800-923).
fn do_layout(
    g: &mut Graph,
    path: &[usize],
    gref: &GraphRef,
    info: &mut LayoutInfo,
    st: &mut Fdp,
    streams: &mut ProcessStreams,
    ctx: &mut LayoutCtx,
    counter: &mut usize,
) -> Result<i32, LayoutFailure> {
    // the level epoch: `DNODE(n) = 0` (layout.c:819-820) erases the
    // POINTER identity a child level leaves behind only for the CURRENT
    // level's nodes — a stale DNODE from a sibling recursion still
    // compares unequal to every node of THIS level (pointers cannot
    // alias across live levels).  The epoch is that inequality, made
    // explicit for the index-valued table.
    let prev_epoch = LEVEL_EPOCH.with(|c| {
        let prev = c.get();
        c.set(prev + 1);
        prev
    });
    let _epoch_guard = EpochGuard(prev_epoch);
    // :819-820 — initialize derived node pointers (g's own nodes)
    for (n, _) in g.iter_local_nodes(path) {
        st.dnode[n] = None;
        st.dnode_gen[n] = None;
    }

    // :822-825 — dg = deriveGraph(g); NULL → return -1
    let Some(mut dg) = derive_graph(g, path, gref, info, st, ctx) else {
        return Ok(-1);
    };

    // :826 — cc = findCComp(dg, &pinned, counter)
    let (mut cc, pinned) = super::comp::find_ccomp(&mut dg, counter);

    // the ports agdelete removed from the derived graph: C's agclose
    // walk no longer sees them, so freeDerivedGraph must not free them
    // a second time
    let mut deleted_ports: crate::common::fxhash::FxHashSet<usize> = crate::common::fxhash::FxHashSet::default();
    // :828-857 — per component
    for ci in 0..cc.len() {
        let members = cc[ci].members.clone();
        // :831 — fdp_tLayout(cg, &xpms); the grid's two size-scaled
        // allocations are the fdp path's large-bin requests
        let mut xpms = XParams::default();
        super::cshadow::grid_open(members.len());
        super::tlayout::fdp_t_layout(&mut dg, &members, &mut xpms, st, streams, ci == 0);
        super::cshadow::grid_close();

        // :832-849 — the cluster recursion + the port deletions (C walks
        // agfstnode with a saved next; the port snapshots)
        let mut delete: Vec<usize> = Vec::new();
        for &n in members.iter() {
            if let Some(sg) = dg.dn[n].clust.clone() {
                // :836 — sg = expandCluster(n, cg)
                let ports = expand_cluster(&dg, st, n);
                *st.ports_mut(&sg) = ports;
                // :837-840 — layout(sg, infop, counter); nonzero returns
                let sgref = GraphRef::Cluster(sg.clone());
                let r = do_layout(g, &sg, &sgref, info, st, streams, ctx, counter)?;
                if r != 0 {
                    return Ok(r);
                }
                // :841-846 — resize from BB(sg) (INCHES → the POINT pair)
                let bb = st.bb(&sg);
                dg.dn[n].width = bb.1 .0;
                dg.dn[n].height = bb.1 .1;
                let pt = (72.0 * bb.1 .0, 72.0 * bb.1 .1);
                dg.dn[n].rw = pt.0 / 2.0;
                dg.dn[n].lw = pt.0 / 2.0;
                dg.dn[n].ht = pt.1;
            } else if dg.is_port(n) {
                // :847-848 — agdelete(cg, n): the port's chunk returns to
                // the 0x70 bin HERE, between sibling recursions
                super::cshadow::free_derive_node(dg.dn[n].addr);
                deleted_ports.insert(n);
                delete.push(n);
            }
        }
        if !delete.is_empty() {
            let dead: crate::common::fxhash::FxHashSet<usize> = delete.into_iter().collect();
            let ci_mut = &mut cc[ci];
            ci_mut.members.retain(|m| !dead.contains(m));
            // the induced edges die with their endpoints (the port recomputes
            // the component edge set on demand below)
            ci_mut.edges.clear();
        }

        // :852-856 — the overlap phase: `agnnodes(cg) >= 2`
        if cc[ci].members.len() >= 2 {
            // :853-854 — `if (g == infop->rootg) normalize(cg)`.  The
            // attribute IS visible on the derived component (C's dict is
            // shared across the tree, so `angleSet` sees the root's
            // `normalize`), so this translation+rotation is live.
            if *gref == GraphRef::Root {
                let nattr = dg
                    .g
                    .attr(&[], AttrCat::Graph, "normalize")
                    .map(str::to_string);
                if let Some(phi) = crate::layout::neato::adjust::angle_set(nattr.as_deref()) {
                    let members = cc[ci].members.clone();
                    let mut positions: Vec<Pt> = members
                        .iter()
                        .map(|&n| (dg.dn[n].pos[0], dg.dn[n].pos[1]))
                        .collect();
                    // the first member (creation order) with an out-edge,
                    // taking its FIRST out-edge (adjust.c:739-742)
                    let mut first_out_edge = None;
                    'outer: for (i, &n) in members.iter().enumerate() {
                        for &e in cc[ci].edges.iter() {
                            let de = &dg.g.edges[e];
                            if de.tail == n
                                && let Some(j) = members.iter().position(|&m| m == de.head)
                            {
                                first_out_edge = Some((i, j));
                                break 'outer;
                            }
                        }
                    }
                    crate::layout::neato::adjust::normalize(
                        &mut positions,
                        first_out_edge,
                        phi,
                    );
                    for (i, &n) in members.iter().enumerate() {
                        dg.dn[n].pos = [positions[i].0, positions[i].1];
                    }
                }
            }
            // :855 — fdp_xLayout(cg, &xpms)
            super::xlayout::fdp_x_layout(&mut dg, ci, &cc[ci], &mut xpms, st, streams, ctx)?;
        }
    }

    // :869-883 — the pack (putGraphs) or the single-component bb
    let pts: Option<Vec<Pt>>;
    if cc.len() > 1 {
        // :870-876 — bp[0] = true only when any cc held a P_PIN node
        let bp: Option<Vec<bool>> = if pinned {
            let mut v = vec![false; cc.len()];
            v[0] = true;
            Some(v)
        } else {
            None
        };
        info.pack.fixed = bp;
        // pack.c:907 — compute_bb per component (the pack's input)
        dg.cc_bb = cc.iter().map(|c| compute_bb_component(&dg, c)).collect();
        super::cshadow::put_graphs();
        pts = put_graphs(&dg, &cc, &info.pack);
        info.pack.fixed = None;
    } else {
        pts = None;
        // :881-882 — the single-component bb (POINTS)
        let bb = cc.first().map(|c| compute_bb_component(&dg, c));
        dg.cc_bb = bb.into_iter().collect();
    }

    // :886 — finalCC(dg, &cc, pts, g, infop)
    final_cc(&mut dg, &cc, pts.as_deref(), gref, info, st, path, g);
    // :887 — free(pts)

    // :892-903 — the copy-back: the ONLY channel to the input graph's
    // positions
    for dn_id in dg.nodes() {
        if let Some(sg) = dg.dn[dn_id].clust.clone() {
            let (pos, w, h) = (
                dg.dn[dn_id].pos,
                dg.dn[dn_id].width,
                dg.dn[dn_id].height,
            );
            let bb = (
                (pos[0] - w / 2.0, pos[1] - h / 2.0),
                (pos[0] - w / 2.0 + w, pos[1] - h / 2.0 + h),
            );
            st.set_bb(&sg, bb);
        } else if let Some(n) = dg.dn[dn_id].anode {
            st.pos[n][0] = dg.dn[dn_id].pos[0];
            st.pos[n][1] = dg.dn[dn_id].pos[1];
        }
    }
    // :903 — BB(g) = BB(dg)
    st.set_bb(path, dg.bb);

    // :910-911 — freeDerivedGraph: agclose frees the derived nodes'
    // 0x70 chunks in creation order (the NEXT level's derives pop them)
    let addrs: Vec<u64> = dg
        .nodes()
        .into_iter()
        .filter(|n| !deleted_ports.contains(n))
        .map(|n| dg.dn[n].addr)
        .collect();
    super::cshadow::free_derive_nodes(&addrs);
    Ok(0)
}

/// `deriveGraph` (layout.c:380-525).  None = C's NULL (the
/// two-non-comparable-clusters error, PROBE P7).
fn derive_graph(
    g: &Graph,
    path: &[usize],
    gref: &GraphRef,
    info: &mut LayoutInfo,
    st: &mut Fdp,
    ctx: &mut LayoutCtx,
) -> Option<DerivedGraph> {
    // :390-392 — the Verbose>=2 trace: the documented-unported channel
    // :394 — agopen("derived"): the shadow's derived-graph dicts; the
    // derived graph's clist allocation scales with the immediate cluster
    // count and consolidates the fastbin at five clusters (see
    // cshadow::open_derived)
    let n_clusters = st.clust_list.get(path).map(Vec::len).unwrap_or(0);
    super::cshadow::open_derived(n_clusters);
    let mut dg = DerivedGraph::new();
    // :394-400 — agopen + the zeroed gdata + GD_ndim
    // :404-406 — `copyAttr(g, dg, …)` of overlap/sep/K: it reads the CURRENT
    // level's own value (`agxget(g, ov)`) and sets it on the derived graph.
    for name in ["overlap", "sep", "K"] {
        if let Some(v) = g.attr(path, AttrCat::Graph, name) {
            dg.g.set_attr(&[], AttrCat::Graph, name, v);
        }
    }
    // the names `copyAttr` does NOT copy reach the derived graph through its
    // own dict, which `agopen` seeds from the proto-graph defaults — so a
    // command-line `-G` value is visible and a `graph [name=value]`
    // statement is not (adjust.c's `agget(dg, …)` reads).
    for name in ["normalize", "scale", "esep", "voro_margin", "overlap_scaling"] {
        if let Some(v) = g.proto_graph_attr(name) {
            dg.g.set_attr(&[], AttrCat::Graph, name, v);
        }
    }
    let mut id: i32 = 0;

    // :409-426 — THE CLUSTER LOOP (discovery order)
    let clusters: Vec<Vec<usize>> = st
        .clust_list
        .get(path)
        .cloned()
        .unwrap_or_default();
    for sg in clusters {
        // :410 — the sentinel fix_bb
        let mut fix_bb: Boxf = ((f64::MAX, f64::MAX), (-f64::MAX, -f64::MAX));
        // :413 — do_graph_label(subg) — the shared cluster-label pass
        let (label, label_pos, border) = do_graph_label_cluster(g, &sg, ctx);
        // input.c:840 — do_graph_label sets GD_has_labels(SG->root) |=
        // GRAPH_LABEL for a NON-EMPTY label, and gv_postprocess reads that
        // ROOT bit to gate countClusterLabels/addClusterObj (postproc.c:461).
        // A labeled cluster is therefore an obstacle in the exterior-label
        // solver even when the root graph has no label of its own.
        if label.is_some() {
            st.has_labels |= crate::cgraph::model::has_labels::GRAPH_LABEL;
        }
        st.clust_label.insert(sg.clone(), (label, label_pos));
        if let Some(b) = border {
            let mut slots = [(0.0, 0.0); 4];
            if label_pos & 1 != 0 {
                slots[2] = b; // TOP_IX
            } else {
                slots[0] = b; // BOTTOM_IX
            }
            st.border.insert(sg.clone(), slots);
        }
        // :414-416 — mkDeriveNode + ND_clust + ND_id
        let name = g.subgraph(&sg).name.clone();
        let dn = dg.mk_derive_node(&name);
        dg.dn[dn].clust = Some(sg.clone());
        dg.dn[dn].id = id;
        id += 1;
        // :417-418 — chkPos when the `coords` attr is declared
        if info.g_coord {
            chk_pos(g, &sg, &mut dg, dn, &mut fix_bb, st, info);
        }
        // :419-421 — every member's DNODE = dn (the LAST cluster wins)
        let ep = level_epoch();
        for (m, _) in g.iter_local_nodes(&sg) {
            st.dnode[m] = Some(dn);
            st.dnode_gen[m] = Some(ep);
        }
        // :422-425 — the pinned centroid arm
        if dg.dn[dn].pinned != 0 {
            dg.dn[dn].pos[0] = (fix_bb.0 .0 + fix_bb.1 .0) / 2.0;
            dg.dn[dn].pos[1] = (fix_bb.0 .1 + fix_bb.1 .1) / 2.0;
        }
    }

    // :429-455 — THE NODE LOOP
    let locals: Vec<NodeId> = g.iter_local_nodes(path).map(|(n, _)| n).collect();
    let node_locals: Vec<NodeId> = locals.clone();
    for n in node_locals {
        if st.dnode[n].is_none() {
            // :431-434 — the two-non-comparable-clusters error
            if let Some(p) = &st.parent[n] {
                if Some(p) != gref.gparent().as_ref() {
                    let pname = match p {
                        GraphRef::Root => graph_name(g, &[]),
                        GraphRef::Cluster(cp) => g.subgraph(cp).name.clone(),
                    };
                    ctx.diagnostics.record(
                        DiagLevel::Err,
                        format!(
                            "node \"{}\" is contained in two non-comparable clusters \"{}\" and \"{}\"\n",
                            g.node(n).name,
                            graph_name(g, path),
                            pname
                        ),
                    );
                    return None;
                }
            }
            // :435 — PARENT(n) = g
            st.parent[n] = Some(gref.clone());
            // :436-437 — cluster nodes are SKIPPED (no image at THIS level)
            if st.clust_node.get(n).copied().unwrap_or(false) {
                continue;
            }
            // :438-447 — the real image with sizes/shape copied
            let dn = dg.mk_derive_node(&g.node(n).name);
            st.dnode[n] = Some(dn);
            st.dnode_gen[n] = Some(level_epoch());
            dg.dn[dn].id = id;
            id += 1;
            dg.dn[dn].width = st.width[n];
            dg.dn[dn].height = st.height[n];
            dg.dn[dn].lw = st.lw[n];
            dg.dn[dn].rw = st.rw[n];
            dg.dn[dn].ht = st.ht[n];
            // :448-452 — a pinned original's pos/pin copied
            if st.pinned[n] != 0 {
                dg.dn[dn].pos[0] = st.pos[n][0];
                dg.dn[dn].pos[1] = st.pos[n][1];
                dg.dn[dn].pinned = st.pinned[n];
            }
            // :453 — ANODE(dn) = n
            dg.dn[dn].anode = Some(n);
        }
    }

    // :458-482 — THE EDGE LOOP
    let edge_locals: Vec<NodeId> = locals.clone();
    for n in edge_locals.iter() {
        // C reads DNODE(n) here, which IS NULL for the IS_CLUST_NODE
        // stand-ins (layout.c:436-437 continues without setting it) — it
        // is only DEREFERENCED per out-edge, and a synthetic never
        // carries out-edges at a cluster level
        let tl_opt = st.dnode[*n];
        let mut out: Vec<usize> = (0..g.subgraph(path).edges.len())
            .filter(|&i| g.subgraph(path).edges[i].tail == *n)
            .collect();
        out.sort_by_key(|&i| {
            let e = &g.subgraph(path).edges[i];
            (e.head, i)
        });
        for li in out {
            let tl = tl_opt.expect("an out-edge's tail has its derived image");
            let e = &g.subgraph(path).edges[li];
            let root_e = map_local_edge(g, path, li);
            let hd = st.dnode[e.head].expect("both ends live in this level");
            if hd == tl {
                // :464-465 — collapsed to ONE derived node: skip
                continue;
            }
            // :466-469 — the pointer-ordered tail (the shadowed Agnode_t
            // address order)
            let (ta, ha) = (dg.dn[tl].addr, dg.dn[hd].addr);
            let (de, _fresh) = dg.agedge_ordered(tl, hd, ta, ha);
            // :471-472 — ED_dist/ED_factor copied
            dg.de_dist[de] = st.edge_dist[root_e];
            dg.de_factor[de] = st.edge_factor[root_e];
            // :474-479 — WDEG both ends; DEG on the FIRST edge of the pair
            dg.dn[hd].wdeg += 1;
            dg.dn[tl].wdeg += 1;
            if dg.de_real[de].is_empty() {
                dg.dn[hd].deg += 1;
                dg.dn[tl].deg += 1;
            }
            // :480 — addEdge appends the real edge to the virtual list
            // (and bumps ED_count, layout.c:342-352)
            dg.de_real[de].push(root_e);
            dg.de_count[de] += 1;
        }
    }

    // :485-522 — THE PORT LOOP
    let ports: Vec<Port> = st.ports(path).to_vec();
    let _ = &locals;
    if !ports.is_empty() {
        let mut sz = 0usize;
        for pp in ports.iter() {
            let Some(m) = st.dnode[pp.n] else {
                continue;
            };
            // :498 — the port node (the DEBUG-flavored name never emits;
            // %s is agnameof(g) — the CURRENT real graph)
            let pname = port_name(&graph_name(g, path), st, pp);
            let dn = dg.mk_derive_node(&pname);
            sz += 1;
            dg.dn[dn].id = id;
            id += 1;
            // :501-504 — the pointer-ordered agedge
            let (de, _fresh) = dg.agedge_ordered(m, dn, dg.dn[m].addr, dg.dn[dn].addr);
            // :506-512
            dg.de_dist[de] = st.edge_dist[pp.e];
            dg.de_factor[de] = st.edge_factor[pp.e];
            dg.de_real[de].push(pp.e);
            dg.de_count[de] += 1;
            dg.dn[dn].wdeg += 1;
            dg.dn[m].wdeg += 1;
            dg.dn[dn].deg += 1; // ports are unique: the first and only time
            dg.dn[m].deg += 1;
            dg.ports.push(Port {
                e: de,
                n: dn,
                alpha: pp.alpha,
            });
        }
        let _ = sz;
    }

    Some(dg)
}

/// `graph_name(g)` — the anonymous root prints `%1` (agnameof's spelling).
fn graph_name(g: &Graph, path: &[usize]) -> String {
    if path.is_empty() {
        crate::layout::neato::state::graph_name(g)
    } else {
        g.subgraph(path).name.clone()
    }
}

/// The local subgraph edge index → the ROOT edge index (the engine's ED
/// tables are root-indexed).  Images share (tail, head, key).
fn map_local_edge(g: &Graph, path: &[usize], li: usize) -> usize {
    if path.is_empty() {
        return li;
    }
    let e = &g.subgraph(path).edges[li];
    (0..g.edges.len())
        .find(|&i| g.edges[i].tail == e.tail && g.edges[i].head == e.head && g.edges[i].key == e.key)
        .expect("every subgraph image has a root edge")
}

/// `portName` (layout.c:281-291) — `"_port_%s_(%d)_(%d)_%u"` over the
/// port's REAL edge: the REAL ends' ND_id (the nlist index) and the REAL
/// edge's AGSEQ (the creation index); %s is the CURRENT real graph's name.
fn port_name(gname: &str, st: &Fdp, pp: &Port) -> String {
    let t = REAL_TAIL.with(|c| c.borrow().get(pp.e).copied().unwrap_or(0));
    let h = REAL_HEAD.with(|c| c.borrow().get(pp.e).copied().unwrap_or(0));
    format!(
        "_port_{}_({})_({})_{}",
        gname,
        st.nlist.iter().position(|&n| n == t).unwrap_or(0),
        st.nlist.iter().position(|&n| n == h).unwrap_or(0),
        pp.e + 1 // AGSEQ(e) — the per-kind seq counter pre-increments,
                 // so the first root edge is seq 1 (probes: clust2's
                 // x->a0 = 7 at index 6; tiny1's x->a = 2 at index 1)
    )
}

/// `chkPos` (layout.c:300-337) — only when the `coords` attr is declared.
fn chk_pos(
    g: &Graph,
    sg: &[usize],
    dg: &mut DerivedGraph,
    dn: usize,
    fix_bb: &mut Boxf,
    st: &Fdp,
    info: &LayoutInfo,
) {
    let Some(p) = g.attr(sg, AttrCat::Graph, "coords") else {
        return;
    };
    if p.is_empty() {
        return;
    }
    // :311-316 — the PARENT-INHERITANCE guard (string-equal = inherited)
    if !sg.is_empty() {
        let parent: Vec<usize> = sg[..sg.len() - 1].to_vec();
        if let Some(pp) = g.attr(&parent, AttrCat::Graph, "coords") {
            if p == pp {
                return;
            }
        }
    }
    // :318-331 — the four-double box + the pin char
    if let Some((a, b, c, d, cc)) = super::init::sscanf_lf4_c(p) {
        let (mut llx, mut lly, mut urx, mut ury) = (a, b, c, d);
        if st.psinputscale > 0.0 {
            llx /= st.psinputscale;
            lly /= st.psinputscale;
            urx /= st.psinputscale;
            ury /= st.psinputscale;
        }
        dg.dn[dn].pinned = match cc {
            Some('!') => P_PIN,
            Some('?') => P_FIX,
            _ => P_SET,
        };
        *fix_bb = ((llx, lly), (urx, ury));
    } else {
        // :334-335 — agwarningf
        crate::common::warn_stderr(&format!(
            "graph {}, coord {}, expected four doubles\n",
            g.subgraph(sg).name, p
        ));
    }
    let _ = info;
}

/// `finalCC` (layout.c:79-175) — the per-level box + translation.
fn final_cc(
    dg: &mut DerivedGraph,
    cc: &[Component],
    pts: Option<&[Pt]>,
    rg: &GraphRef,
    info: &LayoutInfo,
    st: &Fdp,
    path: &[usize],
    g: &Graph,
) {
    let _ = info;
    let is_root = *rg == GraphRef::Root;
    let mut is_empty = false;
    let mut bb: Boxf;
    // :92-121 — the union of the translated cc boxes, or the empty arm
    if !cc.is_empty() {
        bb = dg.cc_bb[0];
        if cc.len() > 1 {
            let pt = pts.expect("putGraphs returned offsets for >1 cc")[0];
            bb = (
                (bb.0 .0 + pt.0, bb.0 .1 + pt.1),
                (bb.1 .0 + pt.0, bb.1 .1 + pt.1),
            );
            for i in 1..cc.len() {
                let mut b = dg.cc_bb[i];
                let pt = pts.unwrap()[i];
                b = (
                    (b.0 .0 + pt.0, b.0 .1 + pt.1),
                    (b.1 .0 + pt.0, b.1 .1 + pt.1),
                );
                bb.0 .0 = bb.0 .0.min(b.0 .0);
                bb.0 .1 = bb.0 .1.min(b.0 .1);
                bb.1 .0 = bb.1 .0.max(b.1 .0);
                bb.1 .1 = bb.1 .1.max(b.1 .1);
            }
        }
    } else {
        // :115-121 — the EMPTY arm: the width/height attrs through
        // late_int(dflt POINTS(0.75)/POINTS(0.5), min 3) (PROBE P1)
        let w = crate::layout::dot::state::late_int_graph_at(g, path, "width", 54, 3);
        let h = crate::layout::dot::state::late_int_graph_at(g, path, "height", 36, 3);
        bb = ((0.0, 0.0), (w as f64, h as f64));
        is_empty = true;
    }
    // :123-131 — GD_label(rg): the CURRENT level's graph label grows the
    // box in x ONLY (the root's own label at the root level; a cluster's
    // own label at its level — the nested-cluster collapse)
    let level_label: Option<&crate::layout::neato::postproc::LabelPost> = match rg {
        GraphRef::Root => st.root_label.as_ref(),
        GraphRef::Cluster(_) => st.clust_label.get(path).and_then(|(l, _)| l.as_ref()),
    };
    if let Some(l) = level_label {
        is_empty = false;
        let d = l.dimen.0.round() - (bb.1 .0 - bb.0 .0);
        if d > 0.0 {
            let d = d / 2.0;
            bb.0 .0 -= d;
            bb.1 .0 += d;
        }
    }
    // :133-142 — the margin (0 at the root or when empty)
    let margin: f64 = if is_root || is_empty {
        0.0
    } else {
        crate::layout::dot::state::late_int_graph_at(g, path, "margin", CL_OFFSET as i64, 0) as f64
    };
    let bottom_border = match rg {
        GraphRef::Root => 0.0,
        GraphRef::Cluster(p) => st.border.get(p).map(|b| b[0].1).unwrap_or(0.0),
    };
    let top_border = match rg {
        GraphRef::Root => 0.0,
        GraphRef::Cluster(p) => st.border.get(p).map(|b| b[2].1).unwrap_or(0.0),
    };
    let pt = (-bb.0 .0 + margin, -bb.0 .1 + margin + bottom_border);
    bb.0 .0 = 0.0;
    bb.0 .1 = 0.0;
    bb.1 .0 += pt.0 + margin;
    bb.1 .1 += pt.1 + margin + top_border;

    // :145-167 — translate the nodes (INCH-ward PER COMPONENT)
    if !cc.is_empty() {
        for (i, cg) in cc.iter().enumerate() {
            let p = match pts {
                Some(pp) => (pp[i].0 + pt.0, pp[i].1 + pt.1),
                None => pt,
            };
            let del = (ps2inch(p.0), ps2inch(p.1));
            for &n in cg.members.iter() {
                dg.dn[n].pos[0] += del.0;
                dg.dn[n].pos[1] += del.1;
            }
        }
    }
    // :169-173 — BB(g) = PS2INCH of the final box
    dg.bb = (
        (
            ps2inch(bb.0 .0),
            ps2inch(bb.0 .1),
        ),
        (
            ps2inch(bb.1 .0),
            ps2inch(bb.1 .1),
        ),
    );
    let _ = path;
}

/// `evalPositions` (layout.c:236-269).
fn eval_positions(g: &Graph, path: &[usize], st: &mut Fdp) {
    let bb = st.bb(path);
    // :247-254 — translate the nodes whose PARENT is this graph
    if !path.is_empty() {
        for (n, _) in g.iter_local_nodes(path) {
            if st.parent[n] == Some(GraphRef::Cluster(path.to_vec())) {
                st.pos[n][0] += bb.0 .0;
                st.pos[n][1] += bb.0 .1;
            }
        }
    }
    // :257-268 — the top-level clusters and the recursion
    let kids: Vec<Vec<usize>> = st
        .clust_list
        .get(path)
        .cloned()
        .unwrap_or_default();
    for sub in kids {
        if !path.is_empty() {
            let mut sbb = st.bb(&sub);
            sbb.0 .0 += bb.0 .0;
            sbb.0 .1 += bb.0 .1;
            sbb.1 .0 += bb.0 .0;
            sbb.1 .1 += bb.0 .1;
            st.set_bb(&sub, sbb);
        }
        eval_positions(g, &sub, st);
    }
}

/// `setBB` (layout.c:926-939) — GD_bb = 72 * BB(g), recursively.
fn set_bb(g: &mut Graph, st: &mut Fdp, path: &[usize]) {
    let bb = st.bb(path);
    let pts = (
        (72.0 * bb.0 .0, 72.0 * bb.0 .1),
        (72.0 * bb.1 .0, 72.0 * bb.1 .1),
    );
    if path.is_empty() {
        g.layout.bb = pts;
    } else {
        set_cluster_bb(g, st, path, pts);
    }
    let kids: Vec<Vec<usize>> = st
        .clust_list
        .get(path)
        .cloned()
        .unwrap_or_default();
    for sub in kids {
        set_bb(g, st, &sub);
    }
}

fn set_cluster_bb(g: &mut Graph, st: &Fdp, path: &[usize], pts: Boxf) {
    // the cluster's GD_bb lands on the emit surface's cluster rows
    if let Some(ix) = g.layout.cluster_paths.iter().position(|p| p == path) {
        g.layout.clusters[ix].bb = pts;
    }
    let _ = st;
}

/// `setClustNodes` (layout.c:715-770) — the surviving synthetic cluster
/// nodes resize from their parent cluster's bb, and the polygon's 8
/// vertices rewrite in place.
fn set_clust_nodes(g: &mut Graph, st: &mut Fdp) {
    let nodes: Vec<NodeId> = g.iter_nodes().map(|(id, _)| id).collect();
    for n in nodes {
        if !st.clust_node.get(n).copied().unwrap_or(false) {
            continue;
        }
        // :729-730 — p = PARENT(n); bb = BB(p)
        let Some(GraphRef::Cluster(p)) = st.parent[n].clone() else {
            continue;
        };
        let bb = st.bb(&p);
        let w = bb.1 .0 - bb.0 .0;
        let h = bb.1 .1 - bb.0 .1;
        let ctr = (w / 2.0, h / 2.0);
        let w2 = inch2ps(w / 2.0);
        let h2 = inch2ps(h / 2.0);
        let h_pts = inch2ps(h);
        st.pos[n][0] = ctr.0;
        st.pos[n][1] = ctr.1;
        st.width[n] = w;
        st.height[n] = h;
        // :742-745 — the penwidth read
        let penwidth = crate::common::shape::text::late_double_node(
            g,
            n,
            "penwidth",
            crate::common::shape::DEFAULT_NODE_PENWIDTH,
            crate::common::shape::MIN_NODE_WIDTH,
        );
        // ND_outline_* — the emit rows ride lw/rw/ht here
        st.lw[n] = w2;
        st.rw[n] = w2;
        st.ht[n] = h_pts;
        // :750-768 — the polygon's 8 vertices (4 box + 4 penwidth
        // outline) rewrite in place
        if let Some(poly) = &mut st.poly[n] {
            if poly.vertices.len() >= 8 {
                let v = &mut poly.vertices;
                v[0] = (st.rw[n], h2);
                v[1] = (-st.lw[n], h2);
                v[2] = (-st.lw[n], -h2);
                v[3] = (st.rw[n], -h2);
                v[4] = (st.rw[n] + penwidth / 2.0, h2 + penwidth / 2.0);
                v[5] = (-st.lw[n] - penwidth / 2.0, h2 + penwidth / 2.0);
                v[6] = (-st.lw[n] - penwidth / 2.0, -h2 - penwidth / 2.0);
                v[7] = (st.rw[n] + penwidth / 2.0, -h2 - penwidth / 2.0);
            }
        }
    }
}

/// `expandCluster` (layout.c:662-696) — the REAL-node ports for the
/// cluster sg.
fn expand_cluster(dg: &DerivedGraph, st: &Fdp, n: usize) -> Vec<Port> {
    let sz = dg.dn[n].wdeg;
    let mut pp: Vec<Port> = Vec::new();
    if sz != 0 {
        // :676 — `gv_calloc(sz + 1, sizeof(bport_t))`: the request's
        // consolidation fires (before the recursive layout's derives)
        // once the cluster's weighted degree reaches 42
        super::cshadow::port_array(sz as usize);
        // :677 — the sorted erec list
        let es = get_edge_list(dg, n);
        // :680-688 — generate ports from edges
        let mut idx = 0usize;
        for i in 0..es.len() {
            let bnd = if i + 1 < es.len() {
                es[i + 1].alpha
            } else {
                2.0 * std::f64::consts::PI + es[0].alpha
            };
            let er = es[i];
            idx = gen_ports(dg, st, n, &er, &mut pp, idx, bnd);
        }
        // :689 — assert(idx == sz) — LIVE (the ruling-6 class)
        if idx != sz as usize {
            panic!(
                "fdp: expandCluster's idx == sz assert failed (layout.c:689; idx {idx} != sz {sz})"
            );
        }
    }
    pp
}

/// layout.c:543 — `ANG` (2 degrees).
const ANG: f64 = std::f64::consts::PI / 90.0;

/// erec (layout.c:63-67).
#[derive(Clone, Copy)]
pub(crate) struct Erec {
    pub e: usize,
    pub alpha: f64,
    pub dist2: f64,
}

/// `getEdgeList` (layout.c:549-604).
fn get_edge_list(dg: &DerivedGraph, n: usize) -> Vec<Erec> {
    let deg = dg.dn[n].deg;
    let mut erecs: Vec<Erec> = Vec::with_capacity(deg as usize + 1);
    // :560-571 — the agfstedge walk (out then non-loop in)
    for e in dg.edges_of(n) {
        let other = if dg.g.edges[e].head == n {
            dg.g.edges[e].tail
        } else {
            dg.g.edges[e].head
        };
        let dx = dg.dn[other].pos[0] - dg.dn[n].pos[0];
        let dy = dg.dn[other].pos[1] - dg.dn[n].pos[1];
        erecs.push(Erec {
            e,
            alpha: dy.atan2(dx),
            dist2: dx * dx + dy * dy,
        });
    }
    // :572 — assert(i == deg) — LIVE
    if erecs.len() as i32 != deg {
        panic!("fdp: getEdgeList's i == deg assert failed (layout.c:572)");
    }
    // :573 — qsort(erecs, deg, sizeof(erec), ecmp) — the standing
    // glibc_qsort law (ruling R6)
    let mut sorted = std::mem::take(&mut erecs);
    crate::common::glibc_qsort::glibc_qsort(&mut sorted, |a, b| {
        if a.alpha > b.alpha {
            1
        } else if a.alpha < b.alpha {
            -1
        } else if a.dist2 > b.dist2 {
            1
        } else if a.dist2 < b.dist2 {
            -1
        } else {
            0
        }
    });
    // :576-601 — the angle spread
    let deg_i = sorted.len();
    if deg_i >= 2 {
        let mut i = 0usize;
        while i < deg_i - 1 {
            let a = sorted[i].alpha;
            let mut j = i + 1;
            while j < deg_i && sorted[j].alpha == a {
                j += 1;
            }
            if j == i + 1 {
                i = j;
            } else {
                let bnd = if j == deg_i {
                    std::f64::consts::PI
                } else {
                    sorted[j].alpha
                };
                let delta = ((bnd - a) / (j - i) as f64).min(ANG);
                let mut inc = 0.0f64;
                while i < j {
                    sorted[i].alpha += inc;
                    inc += delta;
                    i += 1;
                }
            }
        }
    }
    sorted
}

/// `genPorts` (layout.c:613-654) — REAL-edge ports from one derived edge.
fn gen_ports(dg: &DerivedGraph, st: &Fdp, n: usize, er: &Erec, pp: &mut Vec<Port>, idx: usize, bnd: f64) -> usize {
    let e = er.e;
    let cnt = dg.de_count[e] as usize;
    let other = if dg.g.edges[e].head == n {
        dg.g.edges[e].tail
    } else {
        dg.g.edges[e].head
    };
    let mut delta = ((bnd - er.alpha) / cnt as f64).min(ANG);
    let mut angle = er.alpha;
    // :634-642 — the POINTER order decides the walk direction (the
    // port's NodeId is the address-order stand-in)
    let (mut i, inc): (usize, i64) = if dg.dn[n].addr < dg.dn[other].addr {
        (idx, 1)
    } else {
        let i = idx + cnt - 1;
        angle += delta * (cnt as f64 - 1.0);
        delta = -delta;
        (i, -1)
    };
    if pp.len() < idx + cnt {
        pp.resize(idx + cnt, Port { e: 0, n: 0, alpha: 0.0 });
    }
    for j in 0..cnt {
        let el = dg.de_real[e][j];
        let (et, eh) = (real_tail(el), real_head(el));
        // pp[i].n = DNODE(agtail(el)) == n ? agtail(el) : aghead(el)
        let pn = if dnode_is(st, et, n) { et } else { eh };
        pp[i] = Port { e: el, n: pn, alpha: angle };
        i = (i as i64 + inc) as usize;
        angle += delta;
    }
    idx + cnt
}

/// The REAL graph's edge ends (the Fdp engine tables).
fn real_tail(el: usize) -> NodeId {
    REAL_TAIL.with(|c| c.borrow().get(el).copied().unwrap_or(0))
}

fn real_head(el: usize) -> NodeId {
    REAL_HEAD.with(|c| c.borrow().get(el).copied().unwrap_or(0))
}

thread_local! {
    static REAL_TAIL: std::cell::RefCell<Vec<NodeId>> = const { std::cell::RefCell::new(Vec::new()) };
    static REAL_HEAD: std::cell::RefCell<Vec<NodeId>> = const { std::cell::RefCell::new(Vec::new()) };
    /// the current `layout()` recursion depth tag (the do_layout entry
    /// bumps it; the guard restores it on the way out)
    static LEVEL_EPOCH: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// restores the level epoch when the recursive `layout()` returns.
struct EpochGuard(u64);

impl Drop for EpochGuard {
    fn drop(&mut self) {
        LEVEL_EPOCH.with(|c| c.set(self.0));
    }
}

/// the CURRENT level's epoch (the writer's mark for `dnode`).
fn level_epoch() -> u64 {
    LEVEL_EPOCH.with(|c| c.get())
}

/// the `DNODE(x) == dn` test (layout.c:634 and genPorts' :634): the
/// stored image compares equal ONLY when written by THIS level — the
/// C's pointer identity across recursion levels.
fn dnode_is(st: &Fdp, real: NodeId, dn: usize) -> bool {
    st.dnode.get(real).copied().flatten() == Some(dn)
        && st.dnode_gen.get(real).copied().flatten() == Some(level_epoch())
}

/// `putGraphs` (layout.c:877 / pack.c:891-928) — the neato-family
/// node-mode packing over the components.
fn put_graphs(
    dg: &DerivedGraph,
    cc: &[Component],
    pinfo: &crate::layout::support::pack::PackInfo,
) -> Option<Vec<Pt>> {
    use crate::layout::support::pack::{poly_graphs_nodes, NodePackGraph, PackInfo};
    // the derived node's coords in POINTS (compute_bb's domain)
    let coord = |n: usize| (72.0 * dg.dn[n].pos[0], 72.0 * dg.dn[n].pos[1]);
    let member: crate::common::fxhash::FxHashSet<usize> =
        cc.iter().flat_map(|c| c.members.iter().copied()).collect();
    let mut graphs: Vec<NodePackGraph> = cc
        .iter()
        .map(|c| {
            let bb = compute_bb_component(dg, c);
            let nodes: Vec<((f64, f64), f64, f64)> = c
                .members
                .iter()
                .map(|&n| {
                    (
                        coord(n),
                        dg.dn[n].lw + dg.dn[n].rw,
                        dg.dn[n].ht,
                    )
                })
                .collect();
            // genPoly's per-node out-edge lines (pack.c:386-389): one
            // straight-line fill per out-edge, pt -> the HEAD's coord —
            // doSplines is false (the routing runs after the pack), so
            // every entry carries no spline and the landed fill_edge
            // takes its line arm
            let mut out: Vec<Vec<(Option<crate::cgraph::model::Spline>, Pt)>> =
                    Vec::with_capacity(c.members.len());
            for &n in c.members.iter() {
                let v: Vec<(
                    Option<crate::cgraph::model::Spline>,
                    Pt,
                )> = dg
                    .out_edges(n)
                    .into_iter()
                    .filter(|&e| member.contains(&dg.g.edges[e].head))
                    .map(|e| (None, coord(dg.g.edges[e].head)))
                    .collect();
                out.push(v);
            }
            let n_out = nodes.len();
            NodePackGraph {
                bb,
                nodes,
                out_edges: {
                    let _ = n_out;
                    out
                },
            }
        })
        .collect();
    let mut pinfo = PackInfo {
        aspect: pinfo.aspect,
        sz: pinfo.sz,
        margin: pinfo.margin,
        do_splines: pinfo.do_splines,
        mode: pinfo.mode,
        fixed: pinfo.fixed.clone(),
        vals: pinfo.vals.clone(),
        flags: pinfo.flags,
    };
    poly_graphs_nodes(&mut graphs, &mut pinfo)
}

/// `compute_bb` (utils.c:633-691) over one component: `coord(n)` =
/// 72 * ND_pos (POINTS), the node boxes from ND_xsize/ND_ysize; no
/// splines, no labels on a derived component.
pub(crate) fn compute_bb_component(dg: &DerivedGraph, c: &Component) -> Boxf {
    if c.members.is_empty() {
        return ((0.0, 0.0), (0.0, 0.0));
    }
    let mut bb: Boxf = ((f64::MAX, f64::MAX), (-f64::MAX, -f64::MAX));
    for &n in c.members.iter() {
        let ptf = (72.0 * dg.dn[n].pos[0], 72.0 * dg.dn[n].pos[1]);
        let s2 = (
            (dg.dn[n].lw + dg.dn[n].rw) / 2.0,
            dg.dn[n].ht / 2.0,
        );
        bb.0 .0 = bb.0 .0.min(ptf.0 - s2.0);
        bb.0 .1 = bb.0 .1.min(ptf.1 - s2.1);
        bb.1 .0 = bb.1 .0.max(ptf.0 + s2.0);
        bb.1 .1 = bb.1 .1.max(ptf.1 + s2.1);
    }
    bb
}

/// `do_graph_label`'s CLUSTER slice (input.c:830-905) — deriveGraph's
/// per-cluster call (layout.c:413).  Returns (record, pos_flag, PAD'd
/// border); the border IX follows the pos_flag (flip is always false).
pub(crate) fn do_graph_label_cluster(
    g: &Graph,
    path: &[usize],
    ctx: &mut LayoutCtx,
) -> (
    Option<crate::layout::neato::postproc::LabelPost>,
    u8,
    Option<Pt>,
) {
    use crate::common::shape::{self, text};
    let Some(s) = g.attr(path, AttrCat::Graph, "label") else {
        return (None, 0, None);
    };
    if s.is_empty() {
        return (None, 0, None);
    }
    let font = text::graph_font_at(g, path);
    let mut html_diag = shape::html::HtmlDiag::new(true);
    let label = text::make_graph_label_at(g, path, s, &font, &mut html_diag);
    if html_diag.error {
        ctx.diagnostics.record_count_only(DiagLevel::Err);
    }
    // :870-874 — the CLUSTER arm: 'b' → BOTTOM, else TOP
    let mut pos_flag = 1u8; // LABEL_AT_TOP
    if g
        .attr(path, AttrCat::Graph, "labelloc")
        .is_some_and(|p| p.as_bytes().first() == Some(&b'b'))
    {
        pos_flag = 0;
    }
    match g.attr(path, AttrCat::Graph, "labeljust").unwrap_or("").as_bytes().first() {
        Some(b'l') => pos_flag |= 2,
        Some(b'r') => pos_flag |= 4,
        _ => {}
    }
    // :884-893 — the PAD'd border (flip false → TOP/BOTTOM only)
    let mut d = label.dimen;
    d.0 += 4.0 * GAP;
    d.1 += 2.0 * GAP;
    (
        Some(crate::layout::neato::postproc::LabelPost {
            text: label.text.clone(),
            pos: (0.0, 0.0),
            dimen: label.dimen,
            set: false,
        }),
        pos_flag,
        Some(d),
    )
}

/// `fdpSplines` (layout.c:1035-1061).
pub(crate) fn fdp_splines(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    st: &mut Fdp,
    streams: &mut ProcessStreams,
) -> Result<(), LayoutFailure> {
    let mut try_splines = 0i32;
    let mut et = st.edge_type;
    if et > crate::common::spline::EDGETYPE_ORTHO {
        if et == crate::common::spline::EDGETYPE_COMPOUND {
            // :1043 — trySplines = splineEdges(g, compoundEdges,
            // EDGETYPE_SPLINE)
            try_splines = super::clusteredges::spline_edges_compound(
                g, st, ctx, streams,
            )?;
            // :1044-1046 — a failed compound pass accepts its own edges
            if try_splines != 0 {
                st.nop = 2;
            }
        }
        if try_splines != 0 || et != crate::common::spline::EDGETYPE_COMPOUND {
            if st.has_clust_edge.is_some() {
                // :1050-1052 — the cluster-edge downgrade
                ctx.diagnostics.record(
                    DiagLevel::Warn,
                    "splines and cluster edges not supported - using line segments\n"
                        .to_string(),
                );
                et = crate::common::spline::EDGETYPE_LINE;
            } else {
                // :1054 — spline_edges1(g, et)
                super::clusteredges::spline_edges1(g, st, ctx, et, streams)?;
            }
        }
        // :1057 — Nop = 0 (INSIDE the block — ruling R5)
        st.nop = 0;
    }
    // :1059-1060 — State < GVSPLINES → the remaining types route here
    if !g.layout.state_gvsplines {
        super::clusteredges::spline_edges1(g, st, ctx, et, streams)?;
    }
    Ok(())
}

/// `neato_set_aspect` (neatosplines.c:1101-1124) — the UNCONDITIONAL
/// tail of fdp_layout (:1072): `_neato_set_aspect`'s ratio machinery
/// (R_FILL/R_EXPAND/R_VALUE over the root's `ratio`/`size`, the landed
/// [`crate::layout::neato::splines::neato_set_aspect_factors`] arms),
/// then `ND_coord = 72 * ND_pos` for every node of the ROOT graph.
pub(crate) fn neato_set_aspect_fdp(g: &mut Graph, st: &mut Fdp) -> Result<(), LayoutFailure> {
    use crate::layout::neato::splines::{neato_set_aspect_factors, AspectState};
    // setRatio (input.c:578-598) + getdoubles2ptf (input.c:476-498) —
    // the reading is shared-engine-scope debt (ledger 48's AspectState
    // seam note); the arms run through the landed factors pass
    // setRatio (input.c:578-598): the numeric arm records the target in
    // GD_drawing->ratio as well as the kind — _neato_set_aspect's R_VALUE
    // arm divides by it (neatosplines.c:1062-1070)
    let (ratio_kind, ratio) = match g.attr(&[], AttrCat::Graph, "ratio") {
        Some("fill") => (1, None),
        Some("expand") => (2, None),
        Some(other) => match other
            .strip_prefix(|c: char| c == '=')
            .and_then(|r| crate::common::strconv::c_strtod(r))
            .or_else(|| crate::common::strconv::c_strtod(other))
        {
            Some((r, _)) if r > 0.0 => (3, Some(r)),
            _ => (0, None),
        },
        None => (0, None),
    };
    let size = g.attr(&[], AttrCat::Graph, "size").and_then(|s| {
        let (x, used) = crate::common::strconv::c_strtod(s)?;
        match s[used..].strip_prefix(',') {
            Some(rest) => {
                let (y, _) = crate::common::strconv::c_strtod(rest)?;
                Some((x * 72.0, y * 72.0))
            }
            None => Some((x * 72.0, x * 72.0)),
        }
    });
    // the root's rows in the C's aspect-time state: ND_pos INCHES (the
    // factors scale them in place), GD_bb POINTS (setBB ran), clusters'
    // GD_bb POINTS, no labels yet (routing runs after)
    let n = g.iter_nodes().count();
    let mut st_aspect = AspectState {
        is_root: true,
        ratio_kind,
        ratio,
        size,
        flip: false,
        nop: 0,
        bb: g.layout.bb,
        root_label: None,
        clusters: st
            .clust_list
            .get(&Vec::new())
            .into_iter()
            .flatten()
            .map(|path| {
                let bb = st.bb(path);
                crate::layout::neato::splines::AspectCluster {
                    bb: (
                        (
                            crate::common::shape::POINTS_PER_INCH * bb.0 .0,
                            crate::common::shape::POINTS_PER_INCH * bb.0 .1,
                        ),
                        (
                            crate::common::shape::POINTS_PER_INCH * bb.1 .0,
                            crate::common::shape::POINTS_PER_INCH * bb.1 .1,
                        ),
                    ),
                    label_pos: None,
                    children: Vec::new(),
                }
            })
            .collect(),
        pos: (0..n)
            .map(|i| {
                (
                    st.pos.get(i).map(|p| p[0]).unwrap_or(0.0),
                    st.pos.get(i).map(|p| p[1]).unwrap_or(0.0),
                )
            })
            .collect(),
        xlabels: Vec::new(),
        edges: Vec::new(),
        factors: None,
    };
    let out = neato_set_aspect_factors(&mut st_aspect);
    if let Some((_xf, _yf)) = out.factors {
        // ND_pos *= (xf, yf); scaleBB recursed over the clusters
        for (i, p) in st_aspect.pos.iter().enumerate() {
            if let Some(row) = st.pos.get_mut(i) {
                row[0] = p.0;
                row[1] = p.1;
            }
        }
        st.set_bb(
            &[],
            (
                (st_aspect.bb.0 .0 / crate::common::shape::POINTS_PER_INCH, st_aspect.bb.0 .1 / crate::common::shape::POINTS_PER_INCH),
                (st_aspect.bb.1 .0 / crate::common::shape::POINTS_PER_INCH, st_aspect.bb.1 .1 / crate::common::shape::POINTS_PER_INCH),
            ),
        );
        // GD_bb (points) scales too — the router and the emit read it
        g.layout.bb = st_aspect.bb;
        let top: Vec<Vec<usize>> = st
            .clust_list
            .get(&Vec::new())
            .cloned()
            .unwrap_or_default();
        for (path, cl) in top.iter().zip(st_aspect.clusters.iter()) {
            st.set_bb(
                path,
                (
                    (
                        cl.bb.0 .0 / crate::common::shape::POINTS_PER_INCH,
                        cl.bb.0 .1 / crate::common::shape::POINTS_PER_INCH,
                    ),
                    (
                        cl.bb.1 .0 / crate::common::shape::POINTS_PER_INCH,
                        cl.bb.1 .1 / crate::common::shape::POINTS_PER_INCH,
                    ),
                ),
            );
        }
    }
    // the coord copy: g.layout.pos (points) = 72 * ND_pos (inches)
    let mut pos = vec![None; n];
    for (i, (id, _)) in g.iter_nodes().enumerate() {
        pos[i] = Some((
            crate::common::shape::POINTS_PER_INCH * st.pos[id][0],
            crate::common::shape::POINTS_PER_INCH * st.pos[id][1],
        ));
    }
    g.layout.pos = pos;
    Ok(())
}
