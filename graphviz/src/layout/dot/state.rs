//! The dot engine's private working tables — the port's `ND_`/`ED_`/`GD_`
use crate::cgraph::model::{AttrCat, Graph};
use crate::common::iter::IteratorExt as _;
use crate::common::shape::Port;
use crate::common::shape::text::TextLabel;
use crate::layout::{DiagLevel, LayoutCtx};
use std::cell::RefCell;
pub const NORMAL: u8 = 0;
pub const VIRTUAL: u8 = 1;
pub const SLACKNODE: u8 = 2;
pub const FLATORDER: u8 = 4;
pub const CLUSTER_EDGE: u8 = 5;
pub const IGNORED: u8 = 6;
pub const NOCMD: u8 = 0;
pub const SAMERANK: u8 = 1;
pub const MINRANK: u8 = 2;
pub const SOURCERANK: u8 = 3;
pub const MAXRANK: u8 = 4;
pub const SINKRANK: u8 = 5;
pub const LEAFSET: u8 = 6;
pub const CLUSTER: u8 = 7;
pub const LOCAL: u8 = 100;
pub const GLOBAL: u8 = 101;
pub const NOCLUST: u8 = 102;
pub const CL_BACK: i32 = 10;
pub const CL_CROSS: i32 = 1000;
pub use crate::common::spline::{
    EDGETYPE_COMPOUND, EDGETYPE_CURVED, EDGETYPE_LINE, EDGETYPE_NONE, EDGETYPE_ORTHO,
    EDGETYPE_PLINE, EDGETYPE_SPLINE,
};
pub const NEW_RANK: u16 = 1 << 4;
pub const DOT_ROOT: GraphIx = 0;
pub type VNodeId = usize;
pub type EdgeIx = usize;
pub type GraphIx = usize;
pub type Label = TextLabel;
pub fn label_ptr_eq(a: &Option<Box<Label>>, b: &Option<Box<Label>>) -> bool {
    a.is_none() && b.is_none()
}
pub type Pt = (f64, f64);
pub type EdgePort = Port;
#[derive(Clone, Default)]
pub struct AdjMatrix {
    pub nrows: usize,
    pub ncols: usize,
    pub data: Vec<u8>,
}
impl AdjMatrix {
    pub fn get(&self, row: usize, col: usize) -> bool {
        if row >= self.nrows || col >= self.ncols {
            return false;
        }
        let index = row * self.ncols + col;
        (self.data[index / 8] >> (index % 8)) & 1 != 0
    }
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
#[derive(Clone, Default)]
pub struct RankInfo {
    pub n: i32,
    pub v: Vec<VNodeId>,
    pub an: i32,
    pub ht1: f64,
    pub ht2: f64,
    pub pht1: f64,
    pub pht2: f64,
    pub candidate: bool,
    pub valid: bool,
    pub cache_nc: i64,
    pub flat: Option<AdjMatrix>,
    pub flat_allocated: bool,
}
#[derive(Clone, Default)]
pub struct RankVec {
    rows: Vec<RankInfo>,
    base: i32,
}
impl RankVec {
    pub fn from_rows(rows: Vec<RankInfo>) -> Self {
        RankVec { rows, base: 0 }
    }
    pub fn n_rows(&self) -> usize {
        self.rows.len()
    }
    pub fn base(&self) -> i32 {
        self.base
    }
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
#[derive(Clone, Copy, Debug, Default)]
pub struct Drawing {
    pub quantum: f64,
    pub dpi: f64,
    pub size: Pt,
    pub filled: bool,
    pub page: Pt,
    pub margin: Pt,
    pub ratio: f64,
    pub ratio_kind: Ratio,
    pub centered: bool,
    pub landscape: bool,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ratio {
    #[default]
    None = 0,
    Fill,
    Compress,
    Auto,
    Expand,
    Value,
}
#[derive(Clone, Default)]
pub struct GraphInfo {
    pub path: Vec<usize>,
    pub parent: Option<GraphIx>,
    pub children: Vec<GraphIx>,
    pub minrank: i32,
    pub maxrank: i32,
    pub rank: RankVec,
    pub nlist: Option<VNodeId>,
    pub comp: Vec<Option<VNodeId>>,
    pub comp_head: Option<VNodeId>,
    pub dot_parent: Option<GraphIx>,
    pub level: i32,
    pub minrep: Option<VNodeId>,
    pub maxrep: Option<VNodeId>,
    pub minset: Option<VNodeId>,
    pub maxset: Option<VNodeId>,
    pub set_type: u8,
    pub cl_type: u8,
    pub n_cluster: usize,
    pub clusters: Vec<GraphIx>,
    pub rankleader: Vec<Option<VNodeId>>,
    pub leader: Option<VNodeId>,
    pub expanded: bool,
    pub installed: u8,
    pub has_flat_edges: bool,
    pub has_labels: u8,
    pub label_pos: u8,
    pub flags: u16,
    pub nodesep: i32,
    pub ranksep: i32,
    pub exact_ranksep: bool,
    pub showboxes: u8,
    pub rankdir: u8,
    pub drawing: Drawing,
    pub bb: crate::cgraph::model::Boxf,
    pub label: Option<Box<Label>>,
    pub border: [Pt; 4],
}
impl GraphInfo {
    pub fn flip(&self) -> bool {
        self.rankdir & 1 != 0
    }
}
#[derive(Clone, Default)]
pub struct NodeInfo {
    pub rank: i32,
    pub order: i32,
    pub mark: usize,
    pub onstack: bool,
    pub node_type: u8,
    pub ranktype: u8,
    pub weight_class: i32,
    pub clust: Option<GraphIx>,
    pub set: Option<VNodeId>,
    pub rep: Option<VNodeId>,
    pub hops: i32,
    pub uf_parent: Option<VNodeId>,
    pub uf_size: i32,
    pub next: Option<VNodeId>,
    pub prev: Option<VNodeId>,
    pub lw: f64,
    pub rw: f64,
    pub ht: f64,
    pub label: Option<Box<Label>>,
    pub xlabel: Option<Box<Label>>,
    pub out: Vec<EdgeIx>,
    pub inn: Vec<EdgeIx>,
    pub subtree: Option<usize>,
    pub low: i32,
    pub priority: i32,
    pub flat_out: Vec<EdgeIx>,
    pub flat_in: Vec<EdgeIx>,
    pub other: Vec<EdgeIx>,
    pub flat_out_list: bool,
    pub coord: Pt,
    pub pos: Option<Pt>,
    pub mval: f64,
    pub alg: Option<EdgeIx>,
    pub label_alias: Option<EdgeIx>,
    pub showboxes: u8,
    pub has_port: bool,
    pub other_list: bool,
    pub shape_field: Option<crate::common::shape::Field>,
    pub width_in: f64,
    pub height_in: f64,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BoxF {
    pub ll: Pt,
    pub ur: Pt,
}
#[derive(Clone, Default)]
pub struct Splines {
    pub list: Vec<crate::cgraph::model::Bezier>,
    pub bb: (Pt, Pt),
}
#[derive(Clone)]
pub struct EdgeInfo {
    pub tail: VNodeId,
    pub head: VNodeId,
    pub weight: i32,
    pub xpenalty: i32,
    pub count: i32,
    pub minlen: i32,
    pub cutvalue: i32,
    pub tree_index: i32,
    pub showboxes: u8,
    pub label: Option<Box<Label>>,
    pub label_alias: Option<EdgeIx>,
    pub xlabel: Option<Box<Label>>,
    pub head_label: Option<Box<Label>>,
    pub tail_label: Option<Box<Label>>,
    pub label_ontop: bool,
    pub edge_type: u8,
    pub conc_opp_flag: bool,
    pub to_virt: Option<EdgeIx>,
    pub adjacent: bool,
    pub dist: f64,
    pub to_orig: Option<EdgeIx>,
    pub tail_port: EdgePort,
    pub head_port: EdgePort,
    pub spl: Option<Splines>,
}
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
#[derive(Default)]
pub struct DotState {
    pub node: Vec<NodeInfo>,
    pub edge: Vec<EdgeInfo>,
    pub graphs: Vec<GraphInfo>,
    pub n_real_nodes: usize,
    pub n_real_edges: usize,
    pub comp_mark: usize,
    pub last_node: Option<VNodeId>,
    pub weak_id: i32,
    pub flat_record_warned: bool,
    pub routeinit: i32,
    pub route_nedges: i32,
    pub route_nboxes: usize,
    pub route_scratch: crate::layout::support::pathplan::RouteScratch,
    pub edge_labels_done: bool,
    pub root_has_labels: u8,
    pub main_root_bb: (Pt, Pt),
    model_epoch: u64,
    model_gens: Vec<u64>,
    edge_index: RefCell<EdgeIndex>,
}
impl DotState {
    pub fn new() -> DotState {
        DotState::default()
    }
    pub fn touch_model(&mut self, gi: GraphIx) {
        if self.model_gens.len() <= gi {
            self.model_gens.resize(gi + 1, 0);
        }
        self.model_gens[gi] += 1;
    }
    pub fn touch_model_all(&mut self) {
        self.model_epoch += 1;
    }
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
    pub fn dot_root(&self) -> GraphIx {
        DOT_ROOT
    }
    pub fn is_main_root(&self, gi: GraphIx) -> bool {
        self.graphs[gi].path.is_empty()
    }
    pub fn label_owner(&self, e: EdgeIx) -> EdgeIx {
        let mut cur = e;
        while let Some(a) = self.edge[cur].label_alias {
            cur = a;
        }
        cur
    }
    pub fn node_label_owner(&self, n: VNodeId) -> Option<EdgeIx> {
        self.node[n].label_alias
    }
}
pub fn late_int_graph(g: &Graph, name: &str, dflt: i64, min: i64) -> i64 {
    late_int_graph_at(g, &[], name, dflt, min)
}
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
fn getdoubles2ptf_at(g: &Graph, path: &[usize], name: &str) -> (Pt, bool) {
    let Some(p) = g.attr(path, AttrCat::Graph, name) else {
        return ((0.0, 0.0), false);
    };
    let points = |x: f64| c_round(x * crate::common::shape::POINTS_PER_INCH) as f64;
    if let Some((x, n1)) = crate::common::strconv::c_strtod(p)
        && let Some(rest) = p[n1..].strip_prefix(',')
        && let Some((y, n2)) = crate::common::strconv::c_strtod(rest)
    {
        let c = rest[n2..].bytes().next();
        if x > 0.0 && y > 0.0 {
            return ((points(x), points(y)), c == Some(b'!'));
        }
    }
    if let Some((x, n1)) = crate::common::strconv::c_strtod(p)
        && x > 0.0
    {
        let c = p[n1..].bytes().next();
        return ((points(x), points(x)), c == Some(b'!'));
    }
    ((0.0, 0.0), false)
}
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
                drawing.ratio_kind = Ratio::Value;
                drawing.ratio = ratio;
            }
        }
    }
}
fn maptoken_clusterrank(p: Option<&str>) -> u8 {
    match p {
        Some("local") => LOCAL,
        Some("global") => GLOBAL,
        Some("none") => NOCLUST,
        _ => LOCAL,
    }
}
pub fn graph_init(g: &Graph, st: &mut DotState, ctx: &mut LayoutCtx) {
    graph_init_at(g, st, ctx, &[], true);
}
pub fn component_init(g: &Graph, st: &mut DotState, path: &[usize]) {
    graph_init_at(g, st, &mut LayoutCtx::default(), path, false);
}
fn graph_init_at(g: &Graph, st: &mut DotState, ctx: &mut LayoutCtx, path: &[usize], is_root: bool) {
    let points = |x: f64| c_round(x * crate::common::shape::POINTS_PER_INCH);
    let quantum = late_double_graph_at(g, path, "quantum", 0.0, 0.0);
    let dpi = {
        let resolution = late_double_graph_at(g, path, "resolution", 0.0, 0.0);
        late_double_graph_at(g, path, "dpi", resolution, 0.0)
    };
    let rankdir = match g.attr(path, AttrCat::Graph, "rankdir") {
        Some("LR") => 1u8,
        Some("BT") => 2,
        Some("RL") => 3,
        _ => 0,
    };
    let nodesep = points(late_double_graph_at(g, path, "nodesep", 0.25, 0.02));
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
    drawing.centered =
        super::dotinit::mapbool(g.attr(path, AttrCat::Graph, "center").unwrap_or(""));
    drawing.landscape = match g.attr(path, AttrCat::Graph, "rotate") {
        Some(p) => crate::common::shape::text::c_atoi(p) == 90,
        None => match g.attr(path, AttrCat::Graph, "orientation") {
            Some(p) => matches!(p.as_bytes().first(), Some(b'l') | Some(b'L')),
            None => {
                super::dotinit::mapbool(g.attr(path, AttrCat::Graph, "landscape").unwrap_or(""))
            }
        },
    };
    if !is_root {
        drawing = Drawing {
            quantum,
            dpi,
            ..Drawing::default()
        };
    }
    let root = st.graph_mut(DOT_ROOT);
    root.cl_type = maptoken_clusterrank(g.attr(path, AttrCat::Graph, "clusterrank"));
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
    if is_root {
        do_graph_label(g, st, DOT_ROOT, &mut ctx.diagnostics);
    }
}
pub fn do_graph_label(
    g: &Graph,
    st: &mut DotState,
    gi: GraphIx,
    diag: &mut crate::layout::Diagnostics,
) {
    let Some(str) = g.attr(&st.graph(gi).path, AttrCat::Graph, "label") else {
        return;
    };
    if str.is_empty() {
        return;
    }
    st.note_labels(crate::cgraph::model::has_labels::GRAPH_LABEL);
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
    st.graph_mut(gi).label = Some(Box::new(label));
    let labelloc = g
        .attr(&st.graph(gi).path, AttrCat::Graph, "labelloc")
        .unwrap_or("");
    let pos_flag = if gi != DOT_ROOT {
        if labelloc.starts_with('b') { 0u8 } else { 1 }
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
    let dimen = st.graph(gi).label.as_ref().expect("just set").dimen;
    let dimen = (
        dimen.0 + 4.0 * crate::common::shape::GAP,
        dimen.1 + 2.0 * crate::common::shape::GAP,
    );
    let flip = st.graph(DOT_ROOT).flip();
    let border = &mut st.graph_mut(gi).border;
    if !flip {
        let ix = if pos_flag & 1 != 0 { 2 } else { 0 };
        border[ix] = dimen;
    } else {
        let ix = if pos_flag & 1 != 0 { 1 } else { 3 };
        border[ix] = (dimen.1, dimen.0);
    }
}
pub fn uf_find(st: &mut DotState, n: VNodeId) -> VNodeId {
    let mut n = n;
    loop {
        match st.node[n].uf_parent {
            Some(p) if p != n => {
                if let Some(gp) = st.node[p].uf_parent {
                    st.node[n].uf_parent = Some(gp);
                }
                n = st.node[n].uf_parent.unwrap_or(n);
            }
            _ => return n,
        }
    }
}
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
    st.node[v].uf_parent = Some(u);
    st.node[u].uf_size += st.node[v].uf_size;
    u
}
pub fn uf_singleton(st: &mut DotState, u: VNodeId) {
    st.node[u].uf_size = 1;
    st.node[u].uf_parent = None;
    st.node[u].ranktype = NORMAL;
}
pub fn uf_setname(st: &mut DotState, u: VNodeId, v: VNodeId) {
    debug_assert_eq!(uf_find(st, u), u, "UF_setname: u must be its own root");
    st.node[u].uf_parent = Some(v);
    st.node[v].uf_size += st.node[u].uf_size;
}
fn fast_edge(st: &mut DotState, e: EdgeIx) {
    let (tail, head) = (st.edge[e].tail, st.edge[e].head);
    st.node[tail].out.push(e);
    st.node[head].inn.push(e);
}
fn zapinlist(list: &mut Vec<EdgeIx>, e: EdgeIx) {
    if let Some(i) = list.iter().position(|&x| x == e) {
        let last = list.len() - 1;
        list[i] = list[last];
        list.pop();
    }
}
pub fn delete_fast_edge(st: &mut DotState, e: EdgeIx) {
    let (tail, head) = (st.edge[e].tail, st.edge[e].head);
    zapinlist(&mut st.node[tail].out, e);
    zapinlist(&mut st.node[head].inn, e);
}
pub fn find_fast_edge(st: &DotState, u: VNodeId, v: VNodeId) -> Option<EdgeIx> {
    ffe(st, &st.node[u].out, &st.node[v].inn, u, v)
}
pub fn find_flat_edge(st: &DotState, u: VNodeId, v: VNodeId) -> Option<EdgeIx> {
    ffe(st, &st.node[u].flat_out, &st.node[v].flat_in, u, v)
}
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
fn safe_list_append(list: &mut Vec<EdgeIx>, e: EdgeIx) {
    if !list.contains(&e) {
        list.push(e);
    }
}
pub fn other_edge(st: &mut DotState, e: EdgeIx) {
    let tail = st.edge[e].tail;
    st.node[tail].other_list = true;
    st.node[tail].other.push(e);
}
pub fn safe_other_edge(st: &mut DotState, e: EdgeIx) {
    let tail = st.edge[e].tail;
    st.node[tail].other_list = true;
    safe_list_append(&mut st.node[tail].other, e);
}
pub fn agseq(st: &DotState, e: EdgeIx) -> u32 {
    let mut e = e;
    while e >= st.n_real_edges {
        match st.edge[e].to_orig {
            Some(o) => e = o,
            None => return u32::MAX,
        }
    }
    e as u32
}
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
pub fn delete_fast_node(st: &mut DotState, g: GraphIx, n: VNodeId) {
    if let Some(next) = st.node[n].next {
        st.node[next].prev = st.node[n].prev;
    }
    match st.node[n].prev {
        Some(prev) => st.node[prev].next = st.node[n].next,
        None => st.graph_mut(g).nlist = st.node[n].next,
    }
}
pub fn flat_edge(st: &mut DotState, g: GraphIx, e: EdgeIx) {
    let (tail, head) = (st.edge[e].tail, st.edge[e].head);
    st.node[tail].flat_out_list = true;
    st.node[tail].flat_out.push(e);
    st.node[head].flat_in.push(e);
    let root = st.dot_root();
    st.graph_mut(root).has_flat_edges = true;
    st.graph_mut(g).has_flat_edges = true;
}
fn new_virtual_edge(st: &mut DotState, u: VNodeId, v: VNodeId, orig: Option<EdgeIx>) -> EdgeIx {
    let e = st.edge.len();
    let (count, xpenalty, weight, minlen, tail_port, head_port, to_orig, set_to_virt) = match orig {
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
pub fn virtual_edge(st: &mut DotState, u: VNodeId, v: VNodeId, orig: Option<EdgeIx>) -> EdgeIx {
    let e = new_virtual_edge(st, u, v, orig);
    fast_edge(st, e);
    e
}
fn basic_merge(st: &mut DotState, e: EdgeIx, rep: EdgeIx) {
    if st.edge[rep].minlen < st.edge[e].minlen {
        st.edge[rep].minlen = st.edge[e].minlen;
    }
    let mut rep = Some(rep);
    while let Some(r) = rep {
        st.edge[r].count += st.edge[e].count;
        st.edge[r].xpenalty += st.edge[e].xpenalty;
        st.edge[r].weight = st.edge[r].weight.saturating_add(st.edge[e].weight);
        rep = st.edge[r].to_virt;
    }
}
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
pub(crate) fn c_round(f: f64) -> i32 {
    if f >= 0.0 {
        (f + 0.5) as i32
    } else {
        (f - 0.5) as i32
    }
}
fn large_minlen(ctx: &mut LayoutCtx, l: f64) -> f64 {
    ctx.diagnostics.record(
        DiagLevel::Err,
        format!(
            "Edge length {} larger than maximum {} allowed.\nCheck for overwide node(s).\n",
            crate::render::fmt::fmt_f(l, 6),
            i32::MAX
        ),
    );
    i32::MAX as f64
}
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
pub fn ports_eq(st: &DotState, e: EdgeIx, f: EdgeIx) -> bool {
    let (e_head, f_head) = (&st.edge[e].head_port, &st.edge[f].head_port);
    let (e_tail, f_tail) = (&st.edge[e].tail_port, &st.edge[f].tail_port);
    e_head.defined == f_head.defined
        && ((e_head.p == f_head.p) || !e_head.defined)
        && ((e_tail.p == f_tail.p) || !e_tail.defined)
}
pub fn agnnodes(g: &Graph) -> usize {
    g.iter_nodes().count()
}
#[derive(Default)]
struct EdgeLists {
    starts: Vec<u32>,
    flat: Vec<u32>,
}
impl EdgeLists {
    fn list(&self, k: usize) -> &[u32] {
        if k + 1 >= self.starts.len() {
            return &[];
        }
        let (lo, hi) = (self.starts[k] as usize, self.starts[k + 1] as usize);
        &self.flat[lo..hi]
    }
}
struct SubIndex {
    out: EdgeLists,
    inn: EdgeLists,
    members: Vec<u32>,
}
struct PairIndex {
    entries: Vec<(u32, u32, u32)>,
}
impl PairIndex {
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
#[derive(Default)]
struct EdgeIndex {
    epoch: u64,
    gens: Vec<u64>,
    subs: Vec<Option<SubIndex>>,
    pairs: Option<(u64, PairIndex)>,
}
impl EdgeIndex {
    fn refresh(&mut self, st: &DotState) {
        if self.epoch != st.model_epoch {
            self.epoch = st.model_epoch;
            self.gens.clear();
            self.subs.clear();
            self.pairs = None;
        }
    }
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
fn build_pair_index(g: &Graph) -> PairIndex {
    let mut entries: Vec<(u32, u32, u32)> = g
        .edges
        .iter()
        .enumerate()
        .map_collect(|(i, e)| (e.tail as u32, e.head as u32, i as u32));
    crate::common::sort::sort(&mut entries);
    PairIndex { entries }
}
type GroupRows = Vec<(u32, u32, u32, u32)>;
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
fn build_sub_index(st: &DotState, g: &Graph, gi: GraphIx, pairs: &PairIndex) -> SubIndex {
    let path = st.graph(gi).path.clone();
    let sub = g.subgraph(&path);
    let mut members: Vec<u32> = sub.nodes.iter().map_collect(|(_, &id)| id as u32);
    crate::common::sort::sort(&mut members);
    let mut out: GroupRows = Vec::with_capacity(sub.edges.len());
    let mut inn: GroupRows = Vec::with_capacity(sub.edges.len());
    for (j, e) in sub.edges.iter().enumerate() {
        let j = j as u32;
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
    crate::common::sort::sort(&mut out);
    crate::common::sort::sort(&mut inn);
    SubIndex {
        out: group_by_tail(&out),
        inn: group_by_tail(&inn),
        members,
    }
}
pub fn members_of(st: &DotState, g: &Graph, gi: GraphIx) -> Vec<VNodeId> {
    let mut idx = st.edge_index.borrow_mut();
    idx.refresh(st);
    idx.sub(st, g, gi)
        .members
        .iter()
        .map_collect(|&id| id as VNodeId)
}
pub fn root_out_edges(st: &DotState, g: &Graph, n: VNodeId) -> Vec<EdgeIx> {
    graph_out_edges(st, g, DOT_ROOT, n)
}
pub fn graph_out_edges(st: &DotState, g: &Graph, gi: GraphIx, n: VNodeId) -> Vec<EdgeIx> {
    let mut idx = st.edge_index.borrow_mut();
    idx.refresh(st);
    idx.sub(st, g, gi)
        .out
        .list(n)
        .iter()
        .map_collect(|&e| e as EdgeIx)
}
pub fn graph_in_edges(st: &DotState, g: &Graph, gi: GraphIx, n: VNodeId) -> Vec<EdgeIx> {
    let mut idx = st.edge_index.borrow_mut();
    idx.refresh(st);
    idx.sub(st, g, gi)
        .inn
        .list(n)
        .iter()
        .map_collect(|&e| e as EdgeIx)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::cgraph::parser::parse_dot;
    mod naive {
        use super::*;
        pub fn members(st: &DotState, g: &Graph, gi: GraphIx) -> Vec<VNodeId> {
            let sub = g.subgraph(&st.graph(gi).path);
            (0..g.n_nodes()).filter_collect(|id| sub.nodes.contains_key(&g.node_key(*id)))
        }
        fn identity(g: &Graph) -> Vec<(VNodeId, VNodeId, &str, EdgeIx)> {
            g.edges
                .iter()
                .enumerate()
                .map_collect(|(i, e)| (e.tail, e.head, e.key.as_str(), i))
        }
        pub fn out(st: &DotState, g: &Graph, gi: GraphIx, n: VNodeId) -> Vec<EdgeIx> {
            let sub = g.subgraph(&st.graph(gi).path);
            let identity = identity(g);
            let mut list: Vec<EdgeIx> = sub
                .edges
                .iter()
                .filter(|e| e.tail == n)
                .filter_map_collect(|e| {
                    identity
                        .iter()
                        .find(|(t, h, k, _)| *t == e.tail && *h == e.head && *k == e.key)
                        .map(|(_, _, _, i)| *i)
                });
            crate::common::sort::sort_by_key(&mut list, &mut |&i| (g.edges[i].head, i));
            list
        }
        pub fn inn(st: &DotState, g: &Graph, gi: GraphIx, n: VNodeId) -> Vec<EdgeIx> {
            let sub = g.subgraph(&st.graph(gi).path);
            let identity = identity(g);
            let mut list: Vec<EdgeIx> = sub
                .edges
                .iter()
                .filter(|e| e.head == n)
                .filter_map_collect(|e| {
                    identity
                        .iter()
                        .find(|(t, h, k, _)| *t == e.tail && *h == e.head && *k == e.key)
                        .map(|(_, _, _, i)| *i)
                });
            crate::common::sort::sort_by_key(&mut list, &mut |&i| (g.edges[i].tail, i));
            list
        }
    }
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
        let cl = (0..st.graphs.len())
            .find(|&gi| g.subgraph(&st.graph(gi).path).name == "cluster_C")
            .expect("cluster_C");
        let (d, _) = g.iter_nodes().find(|(_, n)| n.name == "d").expect("node d");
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
        st.touch_model_all();
        check(&st, &g);
    }
}
