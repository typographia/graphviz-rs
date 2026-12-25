//! The fdp layout engine (M2 W7) — `lib/fdpgen` behind the P25
pub(crate) mod clusteredges;
pub(crate) mod clustmap;
pub(crate) mod comp;
pub(crate) mod cshadow;
pub(crate) mod grid;
pub(crate) mod init;
pub(crate) mod layout;
pub(crate) mod post;
#[cfg(not(target_arch = "wasm32"))]
pub mod schedule;
pub(crate) mod tlayout;
pub(crate) mod xlayout;
use crate::cgraph::model::{Graph, NodeId};
use crate::layout::{DiagLevel, LayoutCtx, LayoutFailure};
pub(crate) const CL_OFFSET: i32 = 8;
pub(crate) const GAP: f64 = 4.0;
#[inline]
pub(crate) fn has_pos(pinned: u8) -> bool {
    pinned > 0
}
pub(crate) use crate::layout::neato::state::{P_FIX, P_PIN, P_SET};
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum GraphRef {
    Root,
    Cluster(Vec<usize>),
}
impl GraphRef {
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
#[derive(Clone, Copy, Debug)]
pub(crate) struct Port {
    pub e: usize,
    pub n: usize,
    pub alpha: f64,
}
#[derive(Clone, Debug, Default)]
#[allow(
    dead_code,
    reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs"
)]
pub(crate) struct GData {
    pub bb: ((f64, f64), (f64, f64)),
    pub ports: Vec<Port>,
    pub level: i32,
    pub parent: Option<GraphRef>,
}
pub(crate) struct Fdp {
    pub nlist: Vec<NodeId>,
    pub pos: Vec<[f64; 2]>,
    pub pinned: Vec<u8>,
    pub width: Vec<f64>,
    pub height: Vec<f64>,
    pub lw: Vec<f64>,
    pub rw: Vec<f64>,
    pub ht: Vec<f64>,
    pub poly: Vec<Option<crate::common::shape::PolyInfo>>,
    pub record: Vec<Option<crate::common::shape::Field>>,
    pub xlabel: Vec<Option<crate::common::shape::text::TextLabel>>,
    pub node_shape: Vec<crate::layout::neato::poly::NodeShape>,
    pub outline: Vec<(f64, f64)>,
    pub label: Vec<crate::common::shape::text::TextLabel>,
    pub shape_name: Vec<String>,
    pub edge_label: Vec<Option<crate::common::shape::text::TextLabel>>,
    pub edge_xlabel: Vec<Option<crate::common::shape::text::TextLabel>>,
    pub edge_head_label: Vec<Option<crate::common::shape::text::TextLabel>>,
    pub edge_tail_label: Vec<Option<crate::common::shape::text::TextLabel>>,
    pub edge_label_ontop: Vec<bool>,
    pub cl_edge_count: i32,
    pub pending_compound: crate::common::fxhash::FxHashSet<(usize, usize, String)>,
    pub clust_node: Vec<bool>,
    pub parent: Vec<Option<GraphRef>>,
    pub dnode: Vec<Option<usize>>,
    pub dnode_gen: Vec<Option<u64>>,
    pub edge_dist: Vec<f64>,
    pub edge_factor: Vec<f64>,
    pub edge_compound: Vec<bool>,
    pub has_clust_edge: Option<i32>,
    pub root_bb: ((f64, f64), (f64, f64)),
    pub clust: crate::common::fxhash::FxHashMap<Vec<usize>, GData>,
    pub clust_list: crate::common::fxhash::FxHashMap<Vec<usize>, Vec<Vec<usize>>>,
    pub root_label: Option<crate::layout::neato::postproc::LabelPost>,
    pub root_label_pos: u8,
    pub has_labels: u8,
    pub clust_label: crate::common::fxhash::FxHashMap<
        Vec<usize>,
        (Option<crate::layout::neato::postproc::LabelPost>, u8),
    >,
    pub border: crate::common::fxhash::FxHashMap<Vec<usize>, [(f64, f64); 4]>,
    pub edge_type: u16,
    pub ndim: usize,
    pub k_spring: f64,
    pub t: tlayout::TParm,
    pub time_seeded: bool,
    pub parms: crate::cli::FdpParams,
    pub psinputscale: f64,
    pub nop: u8,
    pub(crate) cshadow: cshadow::Scratch,
    pub(crate) real_tail: Vec<NodeId>,
    pub(crate) real_head: Vec<NodeId>,
    pub(crate) level_epoch: u64,
    pub(crate) x_params: layout::XParams,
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
            cshadow: cshadow::Scratch::new(),
            real_tail: Vec::new(),
            real_head: Vec::new(),
            level_epoch: 0,
            x_params: layout::XParams {
                num_iters: 60,
                t0: 0.0,
                k: 0.3,
                c: 1.5,
                loopcnt: 0,
            },
        }
    }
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
    pub fn ports(&self, path: &[usize]) -> &[Port] {
        self.clust
            .get(path)
            .map(|d| d.ports.as_slice())
            .unwrap_or(&[])
    }
    pub fn ports_mut(&mut self, path: &[usize]) -> &mut Vec<Port> {
        &mut self.clust.entry(path.to_vec()).or_default().ports
    }
    #[allow(
        dead_code,
        reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs"
    )]
    pub fn level(&self, path: &[usize]) -> i32 {
        if path.is_empty() {
            0
        } else {
            self.clust.get(path).map(|d| d.level).unwrap_or(0)
        }
    }
    #[allow(
        dead_code,
        reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs"
    )]
    pub fn gparent(&self, path: &[usize]) -> Option<GraphRef> {
        if path.is_empty() {
            None
        } else {
            GraphRef::Cluster(path.to_vec()).gparent()
        }
    }
}
pub(crate) use crate::common::rng::ProcessStreams;
pub(crate) struct FdpPrep {
    pub st: Fdp,
    pub streams: ProcessStreams,
    pub body_ok: bool,
}
pub(crate) fn fdp_prepare(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<FdpPrep, LayoutFailure> {
    let mut st = Fdp::new(ctx.fdp_parms.clone());
    let mut streams = ProcessStreams::take_from(&mut ctx.process_streams);
    st.cshadow.replay(&g.parse_events);
    let (root_label, root_label_pos, has_labels, sink) = root_graph_label(g);
    st.root_label = root_label;
    st.root_label_pos = root_label_pos;
    st.has_labels = has_labels | g.layout.has_labels;
    drain(sink, ctx);
    let _psi = crate::layout::neato::state::get_inputscale(g, ctx.psinputscale);
    if let Err(err) = layout::fdp_init_graph(g, ctx, &mut st, &mut streams) {
        streams.store_to(&mut ctx.process_streams);
        return Err(err);
    }
    Ok(FdpPrep {
        st,
        streams,
        body_ok: true,
    })
}
pub(crate) fn fdp_layout_phase(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    prep: &mut FdpPrep,
) -> Result<(), LayoutFailure> {
    if !layout::fdp_layout_body(g, ctx, &mut prep.st, &mut prep.streams)? {
        prep.body_ok = false;
        return Ok(());
    }
    layout::neato_set_aspect_fdp(g, &mut prep.st)?;
    if prep.st.edge_type != crate::common::spline::EDGETYPE_NONE {
        layout::fdp_splines(g, ctx, &mut prep.st, &mut prep.streams)?;
    }
    Ok(())
}
pub(crate) fn fdp_postprocess_phase(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    prep: &mut FdpPrep,
) -> Result<Option<crate::layout::neato::postproc::PostState>, LayoutFailure> {
    if !prep.body_ok {
        return Ok(None);
    }
    post::gv_postprocess_phase(g, ctx, &mut prep.st).map(Some)
}
pub(crate) fn fdp_publish_phase(
    g: &mut Graph,
    prep: &FdpPrep,
    post: Option<&crate::layout::neato::postproc::PostState>,
) {
    if let Some(post) = post {
        post::fdp_attach(g, &prep.st, post);
    }
    g.layout.has_clust_edge = prep.st.has_clust_edge.is_some();
    let edges: Vec<(usize, usize, String)> = g
        .subgraph(&[])
        .edges
        .iter()
        .map_collect(|e| (e.tail, e.head, e.key.clone()));
    g.layout.clust_compound.assign_vec(
        edges
            .iter()
            .map_collect(|k| prep.st.pending_compound.contains(k)),
    );
    let n = g.iter_nodes().map(|(id, _)| id).max().unwrap_or(0) + 1;
    if g.layout.clust_node.len() < n {
        g.layout.clust_node.resize(n, false);
    }
    for (i, cn) in prep.st.clust_node.iter().enumerate() {
        if let Some(slot) = g.layout.clust_node.get_mut(i) {
            *slot = *cn;
        }
    }
}
#[cfg(any(test, target_arch = "wasm32"))]
pub(crate) fn fdp_layout_direct(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    let mut prep = fdp_prepare(g, ctx)?;
    let result = (|| {
        fdp_layout_phase(g, ctx, &mut prep)?;
        let post = fdp_postprocess_phase(g, ctx, &mut prep)?;
        fdp_publish_phase(g, &prep, post.as_ref());
        Ok(())
    })();
    prep.streams.store_to(&mut ctx.process_streams);
    if result.is_err() {
        fdp_publish_phase(g, &prep, None);
    }
    result
}
pub fn fdp_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        return schedule::fdp_layout_via_schedule(g, ctx);
    }
    #[cfg(target_arch = "wasm32")]
    {
        fdp_layout_direct(g, ctx)
    }
}
pub(crate) fn root_graph_label(
    g: &Graph,
) -> (
    Option<crate::layout::neato::postproc::LabelPost>,
    u8,
    u8,
    Vec<(DiagLevel, String)>,
) {
    let (root, sink) = crate::layout::neato::postproc::root_graph_label(g);
    (root.label, root.label_pos, root.has_labels_bit, sink)
}
pub(crate) fn drain(sink: Vec<(DiagLevel, String)>, ctx: &mut LayoutCtx) {
    for (level, text) in sink {
        if text.is_empty() {
            ctx.diagnostics.record_count_only(level);
        } else {
            ctx.diagnostics.record(level, text);
        }
    }
}
use crate::common::iter::IteratorExt as _;
