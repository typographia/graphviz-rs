//! layout.c — the main bookkeeping: the derived-graph construction
use super::clustmap::is_a_cluster;
use super::{CL_OFFSET, Fdp, GAP, GData, GraphRef, P_FIX, P_PIN, P_SET, Port, ProcessStreams};
use crate::cgraph::model::{AttrCat, EdgeSlot, Graph, GraphKind, NodeId};
use crate::layout::{DiagLevel, LayoutCtx, LayoutFailure};
type Pt = (f64, f64);
type Boxf = (Pt, Pt);
#[inline]
pub(crate) fn ps2inch(v: f64) -> f64 {
    v / crate::common::shape::POINTS_PER_INCH
}
#[inline]
pub(crate) fn inch2ps(v: f64) -> f64 {
    v * crate::common::shape::POINTS_PER_INCH
}
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct XParams {
    pub num_iters: i32,
    pub t0: f64,
    pub k: f64,
    pub c: f64,
    pub loopcnt: i32,
}
#[allow(
    dead_code,
    reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs"
)]
pub(crate) struct LayoutInfo {
    pub rootg: GraphRef,
    pub g_coord: bool,
    pub g_width: bool,
    pub g_height: bool,
    pub gid: u32,
    pub pack: crate::layout::support::pack::PackInfo,
}
#[derive(Clone, Debug, Default)]
pub(crate) struct Dn {
    pub addr: u64,
    pub clust: Option<Vec<usize>>,
    pub anode: Option<NodeId>,
    pub id: i32,
    pub deg: i32,
    pub wdeg: i32,
    pub disp: [f64; 2],
    pub pos: [f64; 2],
    pub pinned: u8,
    pub width: f64,
    pub height: f64,
    pub lw: f64,
    pub rw: f64,
    pub ht: f64,
}
#[derive(Clone, Debug, Default)]
pub(crate) struct Component {
    pub members: Vec<usize>,
    pub edges: Vec<usize>,
}
pub(crate) struct DerivedGraph {
    pub g: Graph,
    pub dn: Vec<Dn>,
    pub de_dist: Vec<f64>,
    pub de_factor: Vec<f64>,
    pub de_count: Vec<i32>,
    pub de_real: Vec<Vec<usize>>,
    pub ports: Vec<Port>,
    pub ports_allocated: bool,
    pub bb: Boxf,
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
            ports_allocated: false,
            bb: ((0.0, 0.0), (0.0, 0.0)),
            cc_bb: Vec::new(),
        }
    }
    pub fn is_port(&self, n: usize) -> bool {
        self.dn[n].anode.is_none() && self.dn[n].clust.is_none()
    }
    pub fn nodes(&self) -> Vec<usize> {
        (0..self.dn.len()).collect()
    }
    pub fn out_edges(&self, n: usize) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.g.edges.len())
            .filter(|&i| self.g.edges[i].tail == n)
            .collect();
        v.sort_by_key(|&i| (self.g.edges[i].head, i));
        v
    }
    pub fn edges_of(&self, n: usize) -> Vec<usize> {
        let mut v = self.out_edges(n);
        let mut ins: Vec<usize> = (0..self.g.edges.len())
            .filter(|&i| self.g.edges[i].head == n && self.g.edges[i].tail != n)
            .collect();
        ins.sort_by_key(|&i| (self.g.edges[i].tail, i));
        v.extend(ins);
        v
    }
    fn mk_derive_node(&mut self, name: &str) -> usize {
        let id = self.g.add_node(&[], name);
        if id == self.dn.len() {
            let addr = super::cshadow::derive_node();
            self.dn.push(Dn {
                addr,
                ..Dn::default()
            });
        } else {
            let old = self.dn[id].addr;
            self.dn[id] = Dn {
                addr: old,
                ..Dn::default()
            };
        }
        id
    }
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
pub(crate) fn fdp_init_graph(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    st: &mut Fdp,
    streams: &mut ProcessStreams,
) -> Result<(), LayoutFailure> {
    st.edge_type =
        crate::layout::neato::state::set_edge_type(g, crate::common::spline::EDGETYPE_LINE);
    let dim = late_int_graph(g, "dim", 2, 2);
    st.ndim = dim.min(10) as usize;
    g.layout.ndim = st.ndim;
    let mut cl: crate::common::fxhash::FxHashMap<Vec<usize>, Vec<Vec<usize>>> =
        crate::common::fxhash::FxHashMap::default();
    let mut gdata: crate::common::fxhash::FxHashMap<Vec<usize>, GData> =
        crate::common::fxhash::FxHashMap::default();
    mk_clusters(g, &[], None, &mut cl, &mut gdata);
    st.clust_list = cl;
    st.clust = gdata;
    super::tlayout::fdp_init_params(g, st, ctx);
    super::init::fdp_init_node_edge(g, ctx, st, streams)?;
    Ok(())
}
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
            let mut list = Vec::new();
            mk_clusters_walk(g, path, &mut list, cl, gdata);
            cl.insert(path.to_vec(), list);
        }
    }
}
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
            mk_clusters(g, &sub, Some(list), cl, gdata);
        }
    }
}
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
fn build_pack_info(g: &Graph) -> crate::layout::support::pack::PackInfo {
    use crate::layout::support::pack::*;
    let mut pinfo = PackInfo::default();
    let pack_attr = g.attr(&[], AttrCat::Graph, "pack").map(str::to_string);
    pinfo.margin = get_pack_from_attr(pack_attr.as_deref(), CL_OFFSET / 2, CL_OFFSET / 2) as u32;
    pinfo.do_splines = false;
    pinfo.fixed = None;
    let mode_attr = g
        .attr(&[], AttrCat::Graph, "packmode")
        .map(str::to_string)
        .or_else(|| pack_attr.clone());
    pinfo.mode = parse_pack_mode_info(mode_attr.as_deref(), PackMode::Node, &mut pinfo);
    pinfo
}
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
    let r = do_layout(
        g,
        &[],
        &GraphRef::Root,
        &mut info,
        st,
        streams,
        ctx,
        &mut counter,
    )?;
    if r != 0 {
        super::post::publish_failed_layout(g, st);
        return Ok(false);
    }
    set_clust_nodes(g, st);
    eval_positions(g, &[], st);
    set_bb(g, st, &[]);
    Ok(true)
}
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
    let prev_epoch = LEVEL_EPOCH.with(|c| {
        let prev = c.get();
        c.set(prev + 1);
        prev
    });
    let _epoch_guard = EpochGuard(prev_epoch);
    for (n, _) in g.iter_local_nodes(path) {
        st.dnode[n] = None;
        st.dnode_gen[n] = None;
    }
    let Some(mut dg) = derive_graph(g, path, gref, info, st, ctx) else {
        return Ok(-1);
    };
    let (mut cc, pinned) = super::comp::find_ccomp(&mut dg, counter);
    let mut deleted_ports: crate::common::fxhash::FxHashSet<usize> =
        crate::common::fxhash::FxHashSet::default();
    for ci in 0..cc.len() {
        let members = cc[ci].members.clone();
        let mut xpms = XParams::default();
        super::cshadow::grid_open(members.len());
        super::tlayout::fdp_t_layout(&mut dg, &members, &mut xpms, st, streams, ci == 0);
        super::cshadow::grid_close();
        let mut delete: Vec<usize> = Vec::new();
        for &n in members.iter() {
            if let Some(sg) = dg.dn[n].clust.clone() {
                let ports = expand_cluster(&dg, st, n);
                *st.ports_mut(&sg) = ports;
                let sgref = GraphRef::Cluster(sg.clone());
                let r = do_layout(g, &sg, &sgref, info, st, streams, ctx, counter)?;
                if r != 0 {
                    return Ok(r);
                }
                let bb = st.bb(&sg);
                dg.dn[n].width = bb.1.0;
                dg.dn[n].height = bb.1.1;
                let pt = (72.0 * bb.1.0, 72.0 * bb.1.1);
                dg.dn[n].rw = pt.0 / 2.0;
                dg.dn[n].lw = pt.0 / 2.0;
                dg.dn[n].ht = pt.1;
            } else if dg.is_port(n) {
                super::cshadow::free_derive_node(dg.dn[n].addr);
                deleted_ports.insert(n);
                delete.push(n);
            }
        }
        if !delete.is_empty() {
            let dead: crate::common::fxhash::FxHashSet<usize> = delete.into_iter().collect();
            let ci_mut = &mut cc[ci];
            ci_mut.members.retain(|m| !dead.contains(m));
            ci_mut.edges.clear();
        }
        if cc[ci].members.len() >= 2 {
            if *gref == GraphRef::Root {
                let nattr =
                    dg.g.attr(&[], AttrCat::Graph, "normalize")
                        .map(str::to_string);
                if let Some(phi) = crate::layout::neato::adjust::angle_set(nattr.as_deref()) {
                    let members = cc[ci].members.clone();
                    let mut positions: Vec<Pt> = members
                        .iter()
                        .map(|&n| (dg.dn[n].pos[0], dg.dn[n].pos[1]))
                        .collect();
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
                    crate::layout::neato::adjust::normalize(&mut positions, first_out_edge, phi);
                    for (i, &n) in members.iter().enumerate() {
                        dg.dn[n].pos = [positions[i].0, positions[i].1];
                    }
                }
            }
            super::xlayout::fdp_x_layout(&mut dg, ci, &cc[ci], &mut xpms, st, streams, ctx)?;
        }
    }
    let pts: Option<Vec<Pt>>;
    if cc.len() > 1 {
        let bp: Option<Vec<bool>> = if pinned {
            let mut v = vec![false; cc.len()];
            v[0] = true;
            Some(v)
        } else {
            None
        };
        info.pack.fixed = bp;
        dg.cc_bb = cc.iter().map(|c| compute_bb_component(&dg, c)).collect();
        super::cshadow::put_graphs();
        pts = put_graphs(&dg, &cc, &info.pack);
        info.pack.fixed = None;
    } else {
        pts = None;
        let bb = cc.first().map(|c| compute_bb_component(&dg, c));
        dg.cc_bb = bb.into_iter().collect();
    }
    final_cc(&mut dg, &cc, pts.as_deref(), gref, info, st, path, g);
    for dn_id in dg.nodes() {
        if let Some(sg) = dg.dn[dn_id].clust.clone() {
            let (pos, w, h) = (dg.dn[dn_id].pos, dg.dn[dn_id].width, dg.dn[dn_id].height);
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
    st.set_bb(path, dg.bb);
    let addrs: Vec<u64> = dg
        .nodes()
        .into_iter()
        .filter(|n| !deleted_ports.contains(n))
        .map(|n| dg.dn[n].addr)
        .collect();
    super::cshadow::free_derive_nodes(&addrs);
    Ok(0)
}
fn derive_graph(
    g: &Graph,
    path: &[usize],
    gref: &GraphRef,
    info: &mut LayoutInfo,
    st: &mut Fdp,
    ctx: &mut LayoutCtx,
) -> Option<DerivedGraph> {
    let n_clusters = st.clust_list.get(path).map(Vec::len).unwrap_or(0);
    super::cshadow::open_derived(n_clusters);
    let mut dg = DerivedGraph::new();
    for name in ["overlap", "sep", "K"] {
        if let Some(v) = g.attr(path, AttrCat::Graph, name) {
            dg.g.set_attr(&[], AttrCat::Graph, name, v);
        }
    }
    for name in [
        "normalize",
        "scale",
        "esep",
        "voro_margin",
        "overlap_scaling",
    ] {
        if let Some(v) = g.proto_graph_attr(name) {
            dg.g.set_attr(&[], AttrCat::Graph, name, v);
        }
    }
    let mut id: i32 = 0;
    let clusters: Vec<Vec<usize>> = st.clust_list.get(path).cloned().unwrap_or_default();
    for sg in clusters {
        let mut fix_bb: Boxf = ((f64::MAX, f64::MAX), (-f64::MAX, -f64::MAX));
        let (label, label_pos, border) = do_graph_label_cluster(g, &sg, ctx);
        if label.is_some() {
            st.has_labels |= crate::cgraph::model::has_labels::GRAPH_LABEL;
        }
        st.clust_label.insert(sg.clone(), (label, label_pos));
        if let Some(b) = border {
            let mut slots = [(0.0, 0.0); 4];
            if label_pos & 1 != 0 {
                slots[2] = b;
            } else {
                slots[0] = b;
            }
            st.border.insert(sg.clone(), slots);
        }
        let name = g.subgraph(&sg).name.clone();
        let dn = dg.mk_derive_node(&name);
        dg.dn[dn].clust = Some(sg.clone());
        dg.dn[dn].id = id;
        id += 1;
        if info.g_coord {
            chk_pos(g, &sg, &mut dg, dn, &mut fix_bb, st, info);
        }
        let ep = level_epoch();
        for (m, _) in g.iter_local_nodes(&sg) {
            st.dnode[m] = Some(dn);
            st.dnode_gen[m] = Some(ep);
        }
        if dg.dn[dn].pinned != 0 {
            dg.dn[dn].pos[0] = (fix_bb.0.0 + fix_bb.1.0) / 2.0;
            dg.dn[dn].pos[1] = (fix_bb.0.1 + fix_bb.1.1) / 2.0;
        }
    }
    let locals: Vec<NodeId> = g.iter_local_nodes(path).map(|(n, _)| n).collect();
    let node_locals: Vec<NodeId> = locals.clone();
    for n in node_locals {
        if st.dnode[n].is_none() {
            if let Some(p) = &st.parent[n] {
                if Some(p) != gref.gparent().as_ref() {
                    let pname = match p {
                        GraphRef::Root => graph_name(g, &[]),
                        GraphRef::Cluster(cp) => g.subgraph(cp).name.clone(),
                    };
                    ctx.diagnostics.record(DiagLevel::Err, format!("node \"{}\" is contained in two non-comparable clusters \"{}\" and \"{}\"\n", g.node(n).name, graph_name(g, path), pname));
                    return None;
                }
            }
            st.parent[n] = Some(gref.clone());
            if st.clust_node.get(n).copied().unwrap_or(false) {
                continue;
            }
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
            if st.pinned[n] != 0 {
                dg.dn[dn].pos[0] = st.pos[n][0];
                dg.dn[dn].pos[1] = st.pos[n][1];
                dg.dn[dn].pinned = st.pinned[n];
            }
            dg.dn[dn].anode = Some(n);
        }
    }
    let edge_locals: Vec<NodeId> = locals.clone();
    for n in edge_locals.iter() {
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
                continue;
            }
            let (ta, ha) = (dg.dn[tl].id as u64, dg.dn[hd].id as u64);
            let (de, _fresh) = dg.agedge_ordered(tl, hd, ta, ha);
            dg.de_dist[de] = st.edge_dist[root_e];
            dg.de_factor[de] = st.edge_factor[root_e];
            dg.dn[hd].wdeg += 1;
            dg.dn[tl].wdeg += 1;
            if dg.de_real[de].is_empty() {
                dg.dn[hd].deg += 1;
                dg.dn[tl].deg += 1;
            }
            dg.de_real[de].push(root_e);
            dg.de_count[de] += 1;
        }
    }
    let ports: Vec<Port> = st.ports(path).to_vec();
    let _ = &locals;
    if !ports.is_empty() {
        // C allocates PORTS(dg) whenever the source graph has a PORTS array,
        // even if no derived port node is created (NPORTS(dg) == 0).  That
        // non-NULL array still creates the empty first component in findCComp.
        dg.ports_allocated = true;
        let mut sz = 0usize;
        for pp in ports.iter() {
            let Some(m) = st.dnode[pp.n] else {
                continue;
            };
            let pname = port_name(&graph_name(g, path), st, pp);
            let dn = dg.mk_derive_node(&pname);
            sz += 1;
            dg.dn[dn].id = id;
            id += 1;
            let (de, _fresh) = dg.agedge_ordered(m, dn, dg.dn[m].id as u64, dg.dn[dn].id as u64);
            dg.de_dist[de] = st.edge_dist[pp.e];
            dg.de_factor[de] = st.edge_factor[pp.e];
            dg.de_real[de].push(pp.e);
            dg.de_count[de] += 1;
            dg.dn[dn].wdeg += 1;
            dg.dn[m].wdeg += 1;
            dg.dn[dn].deg += 1;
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
fn graph_name(g: &Graph, path: &[usize]) -> String {
    if path.is_empty() {
        crate::layout::neato::state::graph_name(g)
    } else {
        g.subgraph(path).name.clone()
    }
}
fn map_local_edge(g: &Graph, path: &[usize], li: usize) -> usize {
    if path.is_empty() {
        return li;
    }
    let e = &g.subgraph(path).edges[li];
    (0..g.edges.len())
        .find(|&i| {
            g.edges[i].tail == e.tail && g.edges[i].head == e.head && g.edges[i].key == e.key
        })
        .expect("every subgraph image has a root edge")
}
fn port_name(gname: &str, st: &Fdp, pp: &Port) -> String {
    let t = REAL_TAIL.with(|c| c.borrow().get(pp.e).copied().unwrap_or(0));
    let h = REAL_HEAD.with(|c| c.borrow().get(pp.e).copied().unwrap_or(0));
    format!(
        "_port_{}_({})_({})_{}",
        gname,
        st.nlist.iter().position(|&n| n == t).unwrap_or(0),
        st.nlist.iter().position(|&n| n == h).unwrap_or(0),
        pp.e + 1
    )
}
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
    if !sg.is_empty() {
        let parent: Vec<usize> = sg[..sg.len() - 1].to_vec();
        if let Some(pp) = g.attr(&parent, AttrCat::Graph, "coords") {
            if p == pp {
                return;
            }
        }
    }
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
        crate::common::warn_stderr(&format!(
            "graph {}, coord {}, expected four doubles\n",
            g.subgraph(sg).name,
            p
        ));
    }
    let _ = info;
}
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
    if !cc.is_empty() {
        bb = dg.cc_bb[0];
        if cc.len() > 1 {
            let pt = pts.expect("putGraphs returned offsets for >1 cc")[0];
            bb = (
                (bb.0.0 + pt.0, bb.0.1 + pt.1),
                (bb.1.0 + pt.0, bb.1.1 + pt.1),
            );
            for i in 1..cc.len() {
                let mut b = dg.cc_bb[i];
                let pt = pts.unwrap()[i];
                b = ((b.0.0 + pt.0, b.0.1 + pt.1), (b.1.0 + pt.0, b.1.1 + pt.1));
                bb.0.0 = bb.0.0.min(b.0.0);
                bb.0.1 = bb.0.1.min(b.0.1);
                bb.1.0 = bb.1.0.max(b.1.0);
                bb.1.1 = bb.1.1.max(b.1.1);
            }
        }
    } else {
        let w = crate::layout::dot::state::late_int_graph_at(g, path, "width", 54, 3);
        let h = crate::layout::dot::state::late_int_graph_at(g, path, "height", 36, 3);
        bb = ((0.0, 0.0), (w as f64, h as f64));
        is_empty = true;
    }
    let level_label: Option<&crate::layout::neato::postproc::LabelPost> = match rg {
        GraphRef::Root => st.root_label.as_ref(),
        GraphRef::Cluster(_) => st.clust_label.get(path).and_then(|(l, _)| l.as_ref()),
    };
    if let Some(l) = level_label {
        is_empty = false;
        let d = l.dimen.0.round() - (bb.1.0 - bb.0.0);
        if d > 0.0 {
            let d = d / 2.0;
            bb.0.0 -= d;
            bb.1.0 += d;
        }
    }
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
    let pt = (-bb.0.0 + margin, -bb.0.1 + margin + bottom_border);
    bb.0.0 = 0.0;
    bb.0.1 = 0.0;
    bb.1.0 += pt.0 + margin;
    bb.1.1 += pt.1 + margin + top_border;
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
    dg.bb = (
        (ps2inch(bb.0.0), ps2inch(bb.0.1)),
        (ps2inch(bb.1.0), ps2inch(bb.1.1)),
    );
    let _ = path;
}
fn eval_positions(g: &Graph, path: &[usize], st: &mut Fdp) {
    let bb = st.bb(path);
    if !path.is_empty() {
        for (n, _) in g.iter_local_nodes(path) {
            if st.parent[n] == Some(GraphRef::Cluster(path.to_vec())) {
                st.pos[n][0] += bb.0.0;
                st.pos[n][1] += bb.0.1;
            }
        }
    }
    let kids: Vec<Vec<usize>> = st.clust_list.get(path).cloned().unwrap_or_default();
    for sub in kids {
        if !path.is_empty() {
            let mut sbb = st.bb(&sub);
            sbb.0.0 += bb.0.0;
            sbb.0.1 += bb.0.1;
            sbb.1.0 += bb.0.0;
            sbb.1.1 += bb.0.1;
            st.set_bb(&sub, sbb);
        }
        eval_positions(g, &sub, st);
    }
}
fn set_bb(g: &mut Graph, st: &mut Fdp, path: &[usize]) {
    let bb = st.bb(path);
    let pts = (
        (72.0 * bb.0.0, 72.0 * bb.0.1),
        (72.0 * bb.1.0, 72.0 * bb.1.1),
    );
    if path.is_empty() {
        g.layout.bb = pts;
    } else {
        set_cluster_bb(g, st, path, pts);
    }
    let kids: Vec<Vec<usize>> = st.clust_list.get(path).cloned().unwrap_or_default();
    for sub in kids {
        set_bb(g, st, &sub);
    }
}
fn set_cluster_bb(g: &mut Graph, st: &Fdp, path: &[usize], pts: Boxf) {
    if let Some(ix) = g.layout.cluster_paths.iter().position(|p| p == path) {
        g.layout.clusters[ix].bb = pts;
    }
    let _ = st;
}
fn set_clust_nodes(g: &mut Graph, st: &mut Fdp) {
    let nodes: Vec<NodeId> = g.iter_nodes().map(|(id, _)| id).collect();
    for n in nodes {
        if !st.clust_node.get(n).copied().unwrap_or(false) {
            continue;
        }
        let Some(GraphRef::Cluster(p)) = st.parent[n].clone() else {
            continue;
        };
        let bb = st.bb(&p);
        let w = bb.1.0 - bb.0.0;
        let h = bb.1.1 - bb.0.1;
        let ctr = (w / 2.0, h / 2.0);
        let w2 = inch2ps(w / 2.0);
        let h2 = inch2ps(h / 2.0);
        let h_pts = inch2ps(h);
        st.pos[n][0] = ctr.0;
        st.pos[n][1] = ctr.1;
        st.width[n] = w;
        st.height[n] = h;
        let penwidth = crate::common::shape::text::late_double_node(
            g,
            n,
            "penwidth",
            crate::common::shape::DEFAULT_NODE_PENWIDTH,
            crate::common::shape::MIN_NODE_WIDTH,
        );
        st.lw[n] = w2;
        st.rw[n] = w2;
        st.ht[n] = h_pts;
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
fn expand_cluster(dg: &DerivedGraph, st: &Fdp, n: usize) -> Vec<Port> {
    let sz = dg.dn[n].wdeg;
    let mut pp: Vec<Port> = Vec::new();
    if sz != 0 {
        super::cshadow::port_array(sz as usize);
        let es = get_edge_list(dg, n);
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
        if idx != sz as usize {
            panic!(
                "fdp: expandCluster's idx == sz assert failed (layout.c:689; idx {idx} != sz {sz})"
            );
        }
    }
    pp
}
const ANG: f64 = std::f64::consts::PI / 90.0;
#[derive(Clone, Copy)]
pub(crate) struct Erec {
    pub e: usize,
    pub alpha: f64,
    pub dist2: f64,
}
fn get_edge_list(dg: &DerivedGraph, n: usize) -> Vec<Erec> {
    let deg = dg.dn[n].deg;
    let mut erecs: Vec<Erec> = Vec::with_capacity(deg as usize + 1);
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
    if erecs.len() as i32 != deg {
        panic!("fdp: getEdgeList's i == deg assert failed (layout.c:572)");
    }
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
fn gen_ports(
    dg: &DerivedGraph,
    st: &Fdp,
    n: usize,
    er: &Erec,
    pp: &mut Vec<Port>,
    idx: usize,
    bnd: f64,
) -> usize {
    let e = er.e;
    let cnt = dg.de_count[e] as usize;
    let other = if dg.g.edges[e].head == n {
        dg.g.edges[e].tail
    } else {
        dg.g.edges[e].head
    };
    let mut delta = ((bnd - er.alpha) / cnt as f64).min(ANG);
    let mut angle = er.alpha;
    let (mut i, inc): (usize, i64) = if dg.dn[n].id < dg.dn[other].id {
        (idx, 1)
    } else {
        let i = idx + cnt - 1;
        angle += delta * (cnt as f64 - 1.0);
        delta = -delta;
        (i, -1)
    };
    if pp.len() < idx + cnt {
        pp.resize(
            idx + cnt,
            Port {
                e: 0,
                n: 0,
                alpha: 0.0,
            },
        );
    }
    for j in 0..cnt {
        let el = dg.de_real[e][j];
        let (et, eh) = (real_tail(el), real_head(el));
        let pn = if dnode_is(st, et, n) { et } else { eh };
        pp[i] = Port {
            e: el,
            n: pn,
            alpha: angle,
        };
        i = (i as i64 + inc) as usize;
        angle += delta;
    }
    idx + cnt
}
fn real_tail(el: usize) -> NodeId {
    REAL_TAIL.with(|c| c.borrow().get(el).copied().unwrap_or(0))
}
fn real_head(el: usize) -> NodeId {
    REAL_HEAD.with(|c| c.borrow().get(el).copied().unwrap_or(0))
}
thread_local! { static REAL_TAIL: std::cell::RefCell<Vec<NodeId>> = const { std::cell::RefCell::new(Vec::new()) };
static REAL_HEAD: std::cell::RefCell<Vec<NodeId>> = const { std::cell::RefCell::new(Vec::new()) }; static LEVEL_EPOCH: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}
struct EpochGuard(u64);
impl Drop for EpochGuard {
    fn drop(&mut self) {
        LEVEL_EPOCH.with(|c| c.set(self.0));
    }
}
fn level_epoch() -> u64 {
    LEVEL_EPOCH.with(|c| c.get())
}
fn dnode_is(st: &Fdp, real: NodeId, dn: usize) -> bool {
    st.dnode.get(real).copied().flatten() == Some(dn)
        && st.dnode_gen.get(real).copied().flatten() == Some(level_epoch())
}
fn put_graphs(
    dg: &DerivedGraph,
    cc: &[Component],
    pinfo: &crate::layout::support::pack::PackInfo,
) -> Option<Vec<Pt>> {
    use crate::layout::support::pack::{NodePackGraph, PackInfo, poly_graphs_nodes};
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
                .map(|&n| (coord(n), dg.dn[n].lw + dg.dn[n].rw, dg.dn[n].ht))
                .collect();
            let mut out: Vec<Vec<(Option<crate::cgraph::model::Spline>, Pt)>> =
                Vec::with_capacity(c.members.len());
            for &n in c.members.iter() {
                let v: Vec<(Option<crate::cgraph::model::Spline>, Pt)> = dg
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
pub(crate) fn compute_bb_component(dg: &DerivedGraph, c: &Component) -> Boxf {
    if c.members.is_empty() {
        return ((0.0, 0.0), (0.0, 0.0));
    }
    let mut bb: Boxf = ((f64::MAX, f64::MAX), (-f64::MAX, -f64::MAX));
    for &n in c.members.iter() {
        let ptf = (72.0 * dg.dn[n].pos[0], 72.0 * dg.dn[n].pos[1]);
        let s2 = ((dg.dn[n].lw + dg.dn[n].rw) / 2.0, dg.dn[n].ht / 2.0);
        bb.0.0 = bb.0.0.min(ptf.0 - s2.0);
        bb.0.1 = bb.0.1.min(ptf.1 - s2.1);
        bb.1.0 = bb.1.0.max(ptf.0 + s2.0);
        bb.1.1 = bb.1.1.max(ptf.1 + s2.1);
    }
    bb
}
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
    let mut pos_flag = 1u8;
    if g.attr(path, AttrCat::Graph, "labelloc")
        .is_some_and(|p| p.as_bytes().first() == Some(&b'b'))
    {
        pos_flag = 0;
    }
    match g
        .attr(path, AttrCat::Graph, "labeljust")
        .unwrap_or("")
        .as_bytes()
        .first()
    {
        Some(b'l') => pos_flag |= 2,
        Some(b'r') => pos_flag |= 4,
        _ => {}
    }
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
            try_splines = super::clusteredges::spline_edges_compound(g, st, ctx, streams)?;
            if try_splines != 0 {
                st.nop = 2;
            }
        }
        if try_splines != 0 || et != crate::common::spline::EDGETYPE_COMPOUND {
            if st.has_clust_edge.is_some() {
                ctx.diagnostics.record(
                    DiagLevel::Warn,
                    "splines and cluster edges not supported - using line segments\n".to_string(),
                );
                et = crate::common::spline::EDGETYPE_LINE;
            } else {
                super::clusteredges::spline_edges1(g, st, ctx, et, streams)?;
            }
        }
        st.nop = 0;
    }
    if !g.layout.state_gvsplines {
        super::clusteredges::spline_edges1(g, st, ctx, et, streams)?;
    }
    Ok(())
}
pub(crate) fn neato_set_aspect_fdp(g: &mut Graph, st: &mut Fdp) -> Result<(), LayoutFailure> {
    use crate::layout::neato::splines::{AspectState, neato_set_aspect_factors};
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
                            crate::common::shape::POINTS_PER_INCH * bb.0.0,
                            crate::common::shape::POINTS_PER_INCH * bb.0.1,
                        ),
                        (
                            crate::common::shape::POINTS_PER_INCH * bb.1.0,
                            crate::common::shape::POINTS_PER_INCH * bb.1.1,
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
        for (i, p) in st_aspect.pos.iter().enumerate() {
            if let Some(row) = st.pos.get_mut(i) {
                row[0] = p.0;
                row[1] = p.1;
            }
        }
        st.set_bb(
            &[],
            (
                (
                    st_aspect.bb.0.0 / crate::common::shape::POINTS_PER_INCH,
                    st_aspect.bb.0.1 / crate::common::shape::POINTS_PER_INCH,
                ),
                (
                    st_aspect.bb.1.0 / crate::common::shape::POINTS_PER_INCH,
                    st_aspect.bb.1.1 / crate::common::shape::POINTS_PER_INCH,
                ),
            ),
        );
        g.layout.bb = st_aspect.bb;
        let top: Vec<Vec<usize>> = st.clust_list.get(&Vec::new()).cloned().unwrap_or_default();
        for (path, cl) in top.iter().zip(st_aspect.clusters.iter()) {
            st.set_bb(
                path,
                (
                    (
                        cl.bb.0.0 / crate::common::shape::POINTS_PER_INCH,
                        cl.bb.0.1 / crate::common::shape::POINTS_PER_INCH,
                    ),
                    (
                        cl.bb.1.0 / crate::common::shape::POINTS_PER_INCH,
                        cl.bb.1.1 / crate::common::shape::POINTS_PER_INCH,
                    ),
                ),
            );
        }
    }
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
