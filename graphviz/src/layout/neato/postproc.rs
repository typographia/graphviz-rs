//! The neato family's post-layout pass — `lib/common/postproc.c`'s
use crate::cgraph::model::{Bezier, Graph};
use crate::common::postproc::{self, Pt};
use crate::layout::DiagLevel;
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LabelPost {
    pub text: String,
    pub pos: Pt,
    pub dimen: Pt,
    pub set: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GraphPost {
    pub children: Vec<usize>,
    pub bb: (Pt, Pt),
    pub label: Option<LabelPost>,
    pub label_pos: u8,
    pub border: [(f64, f64); 4],
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NodePost {
    pub coord: Pt,
    pub xlabel: Option<LabelPost>,
    pub width_in: f64,
    pub height_in: f64,
    pub lw: f64,
    pub rw: f64,
    pub ht: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EdgePost {
    pub spl: Option<Vec<Bezier>>,
    pub label: Option<LabelPost>,
    pub xlabel: Option<LabelPost>,
    pub head_label: Option<LabelPost>,
    pub tail_label: Option<LabelPost>,
    pub tail_name: String,
    pub head_name: String,
    pub tail_node: usize,
    pub head_node: usize,
    pub ignored: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PostState {
    pub graphs: Vec<GraphPost>,
    pub nodes: Vec<NodePost>,
    pub edges: Vec<EdgePost>,
    pub rankdir: u8,
    pub state_gvsplines: bool,
    pub concentrate: bool,
    pub et: u16,
    pub has_labels: u8,
    pub edge_labels_done: bool,
    pub force: bool,
    pub live: Vec<bool>,
}
impl PostState {
    pub fn flip(&self) -> bool {
        self.rankdir == 1 || self.rankdir == 3
    }
    pub fn rankdir_i32(&self) -> i32 {
        self.rankdir as i32
    }
}
struct PostGraphHost<'a> {
    st: &'a mut PostState,
}

impl crate::layout::support::postproc::GraphLabelHost for PostGraphHost<'_> {
    type Id = usize;

    fn root_graph(&self) -> Self::Id {
        0
    }

    fn is_root(&self, id: Self::Id) -> bool {
        id == 0
    }

    fn children(&self, id: Self::Id) -> Vec<Self::Id> {
        self.st.graphs[id].children.clone()
    }

    fn label_unset(&self, id: Self::Id) -> bool {
        matches!(&self.st.graphs[id].label, Some(l) if !l.set)
    }

    fn label_pos_flag(&self, id: Self::Id) -> u8 {
        self.st.graphs[id].label_pos
    }

    fn graph_bb(&self, id: Self::Id) -> (Pt, Pt) {
        self.st.graphs[id].bb
    }

    fn set_graph_bb(&mut self, id: Self::Id, bb: (Pt, Pt)) {
        self.st.graphs[id].bb = bb;
    }

    fn border(&self, id: Self::Id, index: usize) -> Pt {
        self.st.graphs[id].border[index]
    }

    fn set_label_pos(&mut self, id: Self::Id, pos: Pt) {
        let label = self.st.graphs[id].label.as_mut().expect("checked");
        label.pos = pos;
        label.set = true;
    }

    fn map_label(&mut self, id: Self::Id, rankdir: i32, offset: Pt) {
        if let Some(l) = self.st.graphs[id].label.as_mut() {
            l.pos = postproc::map_point(l.pos, rankdir, offset);
        }
    }
}

pub fn dotneato_postprocess(diag: &mut DiagSink, st: &mut PostState) {
    gv_postprocess(diag, st, true);
}
pub type DiagSink = Vec<(DiagLevel, String)>;

/// Root graph label bootstrap shared by the neato-family postproc drivers.
pub struct RootGraphLabel {
    pub label: Option<LabelPost>,
    pub label_pos: u8,
    pub has_labels_bit: u8,
}

pub fn root_graph_label(g: &Graph) -> (RootGraphLabel, DiagSink) {
    let mut st = PostState {
        graphs: vec![GraphPost::default()],
        ..PostState::default()
    };
    let mut sink = Vec::new();
    do_graph_label(g, &mut st, &mut sink);
    let graph = st.graphs.first();
    (
        RootGraphLabel {
            label: graph.and_then(|g| g.label.clone()),
            label_pos: graph.map(|g| g.label_pos).unwrap_or(0),
            has_labels_bit: st.has_labels,
        },
        sink,
    )
}

/// The `forcelabels` graph attribute default used by every postproc driver.
pub fn force_labels(g: &Graph) -> bool {
    if g.attr_def(&[], crate::cgraph::model::AttrCat::Graph, "forcelabels")
        .is_none()
    {
        true
    } else {
        crate::common::map_bool(
            g.attr(&[], crate::cgraph::model::AttrCat::Graph, "forcelabels")
                .unwrap_or_default(),
        )
    }
}

/// Reset the completed-layout columns before an engine publishes its rows.
pub fn reset_post_layout_rows(g: &mut Graph, n_nodes: usize, n_edges: usize) {
    reset_post_layout_rows_with_splines(g, n_nodes, n_edges, true);
}

/// Reset post-layout rows while preserving splines already routed by the
/// engine before postprocessing (fdp routes splines before `gv_postprocess`).
pub fn reset_post_layout_rows_keep_splines(g: &mut Graph, n_nodes: usize, n_edges: usize) {
    reset_post_layout_rows_with_splines(g, n_nodes, n_edges, false);
}

fn reset_post_layout_rows_with_splines(
    g: &mut Graph,
    n_nodes: usize,
    n_edges: usize,
    reset_splines: bool,
) {
    g.layout.pos.assign_filled(n_nodes, None);
    g.layout.node_geom.assign_filled(n_nodes, None);
    g.layout.polygon.assign_filled(n_nodes, None);
    g.layout.record_rects.assign_filled(n_nodes, None);
    g.layout.node_xlabel_pos.assign_filled(n_nodes, None);
    if reset_splines {
        g.layout.splines.assign_filled(n_edges, None);
    }
    g.layout.edge_label_pos.assign_filled(n_edges, None);
    g.layout.head_label_pos.assign_filled(n_edges, None);
    g.layout.tail_label_pos.assign_filled(n_edges, None);
    g.layout.edge_label_set.assign_filled(n_edges, false);
    g.layout.head_label_set.assign_filled(n_edges, false);
    g.layout.tail_label_set.assign_filled(n_edges, false);
    g.layout.edge_xlabel_pos.assign_filled(n_edges, None);
}

/// Publish the placed edge/label columns; engines handle splines and node rows.
pub fn publish_post_edge_labels(g: &mut Graph, post: &PostState) {
    let n_edges = post.edges.len();
    for i in 0..n_edges {
        g.layout.edge_label_pos[i] = post.edges[i].label.as_ref().map(|l| l.pos);
        g.layout.head_label_pos[i] = post.edges[i].head_label.as_ref().map(|l| l.pos);
        g.layout.tail_label_pos[i] = post.edges[i].tail_label.as_ref().map(|l| l.pos);
        g.layout.edge_label_set[i] = post.edges[i].label.as_ref().is_some_and(|l| l.set);
        g.layout.head_label_set[i] = post.edges[i].head_label.as_ref().is_some_and(|l| l.set);
        g.layout.tail_label_set[i] = post.edges[i].tail_label.as_ref().is_some_and(|l| l.set);
        g.layout.edge_xlabel_pos[i] = post.edges[i]
            .xlabel
            .as_ref()
            .filter(|l| l.set)
            .map(|l| l.pos);
    }
}
/// Shared post-layout row publication options for the neato-family engines.
pub struct PostRowPublish<'a> {
    pub reset_splines: bool,
    pub root_label_requires_text: bool,
    pub root_label_requires_set: bool,
    pub node_dims: &'a dyn Fn(usize) -> (f64, f64, f64),
}

/// Publish the common post-state columns (reset, bb, labels, node rows,
/// edge label rows) into `Graph::layout`.  Engine-specific polygon/record and
/// spline columns are written by the caller afterwards.
pub fn publish_post_rows(g: &mut Graph, post: &PostState, opts: &PostRowPublish<'_>) {
    let n_nodes = post.nodes.len();
    let n_edges = post.edges.len();
    if opts.reset_splines {
        reset_post_layout_rows(g, n_nodes, n_edges);
    } else {
        reset_post_layout_rows_keep_splines(g, n_nodes, n_edges);
    }
    g.layout.bb = post.graphs[0].bb;
    g.layout.has_labels = post.has_labels;
    if let Some(l) = &post.graphs[0].label
        && (!opts.root_label_requires_text || !l.text.is_empty())
        && (!opts.root_label_requires_set || l.set)
    {
        g.layout.root_label_pos = Some(l.pos);
        g.layout.root_label_dimen = Some(l.dimen);
    }
    for id in 0..n_nodes {
        let coord = post.nodes[id].coord;
        g.layout.pos[id] = Some(coord);
        g.layout.node_xlabel_pos[id] = post.nodes[id]
            .xlabel
            .as_ref()
            .filter(|l| l.set)
            .map(|l| l.pos);
        let (lw, rw, ht) = (opts.node_dims)(id);
        g.layout.node_geom[id] = Some(crate::cgraph::model::NodeGeom {
            bb: (
                (coord.0 - lw, coord.1 - ht / 2.0),
                (coord.0 + rw, coord.1 + ht / 2.0),
            ),
            ht,
            lw,
            rw,
        });
    }
    publish_post_edge_labels(g, post);
}

/// Publish the cluster subtree rows from a post state.
pub fn publish_post_clusters(
    g: &mut Graph,
    post: &PostState,
    cluster_paths: &[Vec<usize>],
    label_pos_requires_text: bool,
) {
    let slots: Vec<usize> = (1..post.graphs.len()).collect();
    publish_post_clusters_slots(
        g,
        post,
        cluster_paths,
        &slots,
        label_pos_requires_text,
        false,
    );
}

/// Publish selected cluster rows.  Engines whose cluster rows are mapped
/// through a slot table (neato) select the slots and set-filter here.
pub fn publish_post_clusters_slots(
    g: &mut Graph,
    post: &PostState,
    cluster_paths: &[Vec<usize>],
    slots: &[usize],
    label_pos_requires_text: bool,
    label_pos_requires_set: bool,
) {
    g.layout.cluster_paths.assign_vec(cluster_paths.to_vec());
    g.layout
        .clusters
        .assign_vec(slots.iter().map_collect(|&slot| {
            let gr = &post.graphs[slot];
            crate::cgraph::model::ClusterGeom {
                bb: gr.bb,
                label_pos: gr
                    .label
                    .as_ref()
                    .filter(|l| {
                        (!label_pos_requires_text || !l.text.is_empty())
                            && (!label_pos_requires_set || l.set)
                    })
                    .map(|l| l.pos),
                label_dimen: gr.label.as_ref().map(|l| l.dimen),
            }
        }));
}

/// Flatten a record-shape field tree into its leaf rectangles.
pub fn record_rects(field: &crate::common::shape::Field) -> Vec<crate::cgraph::model::Boxf> {
    fn collect(field: &crate::common::shape::Field, out: &mut Vec<crate::cgraph::model::Boxf>) {
        if field.n_flds == 0 {
            out.push(field.b);
        }
        for i in 0..field.n_flds {
            collect(&field.fld[i], out);
        }
    }
    let mut out = Vec::new();
    collect(field, &mut out);
    out
}

/// Build the published polygon row from a resolved `PolyInfo`.
pub fn poly_emit(
    poly: &crate::common::shape::PolyInfo,
    width: f64,
    height: f64,
) -> crate::cgraph::model::PolyEmit {
    crate::cgraph::model::PolyEmit {
        vertices: poly.vertices.clone(),
        sides: poly.sides,
        width,
        height,
    }
}

/// Publish already-resolved record rectangles and/or a polygon row for one
/// node.  Engines whose geometry lives in precomputed row vectors use this to
/// avoid repeating the layout-row writeback loop.
pub fn publish_node_shape(
    g: &mut Graph,
    id: usize,
    record: Option<Vec<crate::cgraph::model::Boxf>>,
    polygon: Option<crate::cgraph::model::PolyEmit>,
) {
    if let Some(rects) = record {
        g.layout.record_rects[id] = Some(rects);
    }
    if let Some(poly) = polygon {
        g.layout.polygon[id] = Some(poly);
    }
}

/// Publish a resolved field tree or polygon polygon for a node whose shape
/// rows are already computed (fdp/neato/osage/sfdp/twopi).
pub fn publish_resolved_shape(
    g: &mut Graph,
    id: usize,
    record: Option<&crate::common::shape::Field>,
    poly: Option<&crate::common::shape::PolyInfo>,
    width: f64,
    height: f64,
) {
    if let Some(root) = record {
        g.layout.record_rects[id] = Some(record_rects(root));
    } else if let Some(poly) = poly {
        g.layout.polygon[id] = Some(poly_emit(poly, width, height));
    }
}

/// Resolve a node's shape template into its published polygon row (the
/// shared `vertices` attribute pass used by dot and osage).
pub fn shape_polygon_emit(
    g: &Graph,
    id: usize,
    shape_name: &str,
    label: &crate::common::shape::text::TextLabel,
    width_in: f64,
    height_in: f64,
) -> Option<crate::cgraph::model::PolyEmit> {
    use crate::common::shape::text::late_double_node;
    use crate::common::shape::{self, ShapeBind};
    let width = || {
        late_double_node(
            g,
            id,
            "width",
            shape::DEFAULT_NODE_WIDTH,
            shape::MIN_NODE_WIDTH,
        )
    };
    let height = || {
        late_double_node(
            g,
            id,
            "height",
            shape::DEFAULT_NODE_HEIGHT,
            shape::MIN_NODE_HEIGHT,
        )
    };
    match shape::bind_shape(shape_name) {
        Some(ShapeBind::Matched(_b, template)) => {
            let (info, _space) = shape::poly_init(g, id, &template, label, width(), height());
            Some(poly_emit(&info, width_in, height_in))
        }
        Some(ShapeBind::GeometryOnly("star", template, desc))
        | Some(ShapeBind::GeometryOnly("cylinder", template, desc)) => {
            let (info, _space) =
                shape::poly_init_desc(g, id, &template, desc, label, width(), height());
            Some(poly_emit(&info, width_in, height_in))
        }
        Some(ShapeBind::Unknown) => {
            let template = shape::bind_box_template();
            let (info, _space) = shape::poly_init(g, id, &template, label, width(), height());
            Some(poly_emit(&info, width_in, height_in))
        }
        Some(ShapeBind::GeometryOnly(_, _, _)) | Some(ShapeBind::Epsf) | None => None,
    }
}

pub fn gv_postprocess(diag: &mut DiagSink, st: &mut PostState, allow_translation: bool) {
    let rankdir = st.rankdir_i32();
    let flip = st.flip();
    crate::layout::support::postproc::place_graph_labels(&mut PostGraphHost { st }, flip);
    add_xlabels(diag, st);
    let mut dimen = (0.0f64, 0.0f64);
    let label_unset = matches!(&st.graphs[0].label, Some(l) if !l.set);
    if label_unset {
        dimen = st.graphs[0].label.as_ref().expect("checked").dimen;
        dimen.0 += 4.0 * crate::common::shape::GAP;
        dimen.1 += 2.0 * crate::common::shape::GAP;
        let pos_flag = st.graphs[0].label_pos;
        st.graphs[0].bb =
            postproc::grow_root_bb_for_label(st.graphs[0].bb, dimen, pos_flag, flip, st.rankdir);
    }
    if allow_translation {
        let bb = st.graphs[0].bb;
        let offset = postproc::root_label_offset(bb, st.rankdir);
        translate_drawing(diag, st, rankdir, offset);
    }
    if label_unset {
        crate::layout::support::postproc::place_root_graph_label(&mut PostGraphHost { st }, dimen);
    }
}
pub fn place_flip_graph_label(st: &mut PostState, gi: usize) {
    crate::layout::support::postproc::place_graph_label_subtree(
        &mut PostGraphHost { st },
        gi,
        true,
    );
}
pub fn place_graph_label(st: &mut PostState, gi: usize) {
    crate::layout::support::postproc::place_graph_label_subtree(
        &mut PostGraphHost { st },
        gi,
        false,
    );
}
pub fn place_root_label(st: &mut PostState, d: Pt) {
    crate::layout::support::postproc::place_root_graph_label(&mut PostGraphHost { st }, d);
}
pub fn translate_bb(st: &mut PostState, gi: usize, rankdir: i32, offset: Pt) {
    crate::layout::support::postproc::translate_graph_subtree(
        &mut PostGraphHost { st },
        gi,
        rankdir,
        offset,
    );
}
struct PostTranslateHost<'a> {
    st: &'a mut PostState,
}

impl crate::layout::support::postproc::DrawingTranslateHost for PostTranslateHost<'_> {
    fn node_count(&self) -> usize {
        self.st.nodes.len()
    }

    fn adjust_node_dims(&mut self, _id: usize, _rankdir: i32) {}

    fn node_coord(&self, id: usize) -> Pt {
        self.st.nodes[id].coord
    }

    fn set_node_coord(&mut self, id: usize, coord: Pt) {
        self.st.nodes[id].coord = coord;
    }

    fn map_node_xlabel(&mut self, id: usize, rankdir: i32, offset: Pt) {
        if let Some(l) = self.st.nodes[id].xlabel.as_mut() {
            l.pos = postproc::map_point(l.pos, rankdir, offset);
        }
    }

    fn state_gvsplines(&self) -> bool {
        self.st.state_gvsplines
    }

    fn out_edges(&self, node: usize) -> Vec<usize> {
        (0..self.st.edges.len())
            .filter(|&e| self.st.edges[e].tail_node == node)
            .collect()
    }

    fn translate_edge(&mut self, e: usize, rankdir: i32, offset: Pt) -> Option<String> {
        let edge = &mut self.st.edges[e];
        if edge.spl.is_none() {
            if !self.st.concentrate && !edge.ignored {
                return Some(format!("lost {} {} edge\n", edge.tail_name, edge.head_name));
            }
            return None;
        }
        if let Some(spl) = edge.spl.as_mut() {
            postproc::translate_bezier_list(spl, rankdir, offset);
        }
        for l in [
            edge.label.as_mut(),
            edge.xlabel.as_mut(),
            edge.head_label.as_mut(),
            edge.tail_label.as_mut(),
        ]
        .into_iter()
        .flatten()
        {
            l.pos = postproc::map_point(l.pos, rankdir, offset);
        }
        None
    }

    fn translate_graphs(&mut self, rankdir: i32, offset: Pt) {
        crate::layout::support::postproc::translate_graph_tree(
            &mut PostGraphHost { st: self.st },
            rankdir,
            offset,
        );
    }
}

fn translate_drawing(diag: &mut DiagSink, st: &mut PostState, rankdir: i32, offset: Pt) {
    crate::layout::support::postproc::translate_drawing(
        &mut PostTranslateHost { st },
        rankdir,
        offset,
        |message| diag.push((DiagLevel::Err, message)),
    );
}
fn have_edge(st: &PostState, e: usize) -> bool {
    st.et != crate::common::spline::EDGETYPE_NONE && st.edges[e].spl.is_some()
}
fn count_cluster_labels(st: &PostState, gi: usize) -> usize {
    let mut i = 0usize;
    if gi != 0 && matches!(&st.graphs[gi].label, Some(l) if l.set) {
        i += 1;
    }
    for c in st.graphs[gi].children.clone() {
        i += count_cluster_labels(st, c);
    }
    i
}
fn label_view(lp: &LabelPost) -> crate::layout::support::xlabel::LabelView {
    crate::layout::support::xlabel::LabelView {
        pos: lp.pos,
        dimen: lp.dimen,
        set: lp.set,
        text: lp.text.clone(),
    }
}
struct NeatoXLabelHost<'a> {
    diag: &'a mut DiagSink,
    st: &'a mut PostState,
}
impl crate::layout::support::xlabel::XLabelHost for NeatoXLabelHost<'_> {
    fn node_count(&self) -> usize {
        self.st.nodes.len()
    }

    fn node_live(&self, node: usize) -> bool {
        self.st.live.get(node).copied().unwrap_or(true)
    }

    fn node_size_pts(&self, node: usize) -> Pt {
        (
            self.st.nodes[node].width_in * 72.0,
            self.st.nodes[node].height_in * 72.0,
        )
    }

    fn node_coord(&self, node: usize) -> Pt {
        self.st.nodes[node].coord
    }

    fn node_xlabel(&self, node: usize) -> Option<crate::layout::support::xlabel::LabelView> {
        self.st.nodes[node].xlabel.as_ref().map(label_view)
    }

    fn out_edges(&self, node: usize) -> Vec<usize> {
        let mut out: Vec<usize> =
            (0..self.st.edges.len()).filter_collect(|&e| self.st.edges[e].tail_node == node);
        crate::common::sort::sort_by_key(&mut out, &mut |&e| (self.st.edges[e].head_node, e));
        out
    }

    fn have_edge(&self, edge: usize) -> bool {
        have_edge(self.st, edge)
    }

    fn edge_midpoint(&self, edge: usize) -> Pt {
        let spl = self.st.edges[edge].spl.as_ref().expect("HAVE_EDGE checked");
        postproc::edge_midpoint(self.st.et, spl)
    }

    fn edge_tailpoint(&self, edge: usize) -> Pt {
        let spl = self.st.edges[edge].spl.as_ref().expect("HAVE_EDGE checked");
        postproc::edge_tailpoint(spl)
    }

    fn edge_headpoint(&self, edge: usize) -> Pt {
        let spl = self.st.edges[edge].spl.as_ref().expect("HAVE_EDGE checked");
        postproc::edge_headpoint(spl)
    }

    fn edge_label(
        &self,
        edge: usize,
        kind: u8,
    ) -> Option<crate::layout::support::xlabel::LabelView> {
        let lp = match kind {
            0 => &self.st.edges[edge].label,
            1 => &self.st.edges[edge].tail_label,
            2 => &self.st.edges[edge].head_label,
            3 => &self.st.edges[edge].xlabel,
            _ => return None,
        };
        lp.as_ref().map(label_view)
    }

    fn label_bits(&self) -> u8 {
        self.st.has_labels
    }

    fn edge_labels_done(&self) -> bool {
        self.st.edge_labels_done
    }

    fn cluster_label_count(&self) -> usize {
        count_cluster_labels(self.st, 0)
    }

    fn cluster_objects(&self) -> Vec<crate::layout::support::xlabel::LabelView> {
        let mut out = Vec::new();
        collect_cluster_objects(self.st, 0, &mut out);
        out
    }

    fn flip(&self) -> bool {
        self.st.flip()
    }

    fn force_labels(&self) -> bool {
        self.st.force
    }

    fn warn(&mut self, text: String) {
        self.diag.push((DiagLevel::Warn, text));
    }

    fn place_label(&mut self, kind: u8, idx: usize, center: Pt, xl_sz: Pt) {
        let flip = self.st.flip();
        let lp = match kind {
            0 => self.st.edges[idx].label.as_mut(),
            1 => self.st.edges[idx].tail_label.as_mut(),
            2 => self.st.edges[idx].head_label.as_mut(),
            3 => self.st.edges[idx].xlabel.as_mut(),
            _ => self.st.nodes[idx].xlabel.as_mut(),
        }
        .expect("the record the slot came from");
        lp.pos = center;
        lp.set = true;
        update_bb(self.st, center, xl_sz, flip);
    }
}
fn collect_cluster_objects(
    st: &PostState,
    gi: usize,
    out: &mut Vec<crate::layout::support::xlabel::LabelView>,
) {
    for c in st.graphs[gi].children.clone() {
        collect_cluster_objects(st, c, out);
    }
    if gi != 0 {
        if let Some(l) = st.graphs[gi].label.as_ref() {
            if l.set {
                out.push(label_view(l));
            }
        }
    }
}
fn update_bb(st: &mut PostState, pos: Pt, dimen: Pt, flip: bool) {
    let bb = &mut st.graphs[0].bb;
    *bb = postproc::add_label_bb(*bb, pos, dimen, flip);
}
fn add_xlabels(diag: &mut DiagSink, st: &mut PostState) {
    let mut host = NeatoXLabelHost { diag, st };
    if let Err(e) = crate::layout::support::xlabel::place_all_xlabels(&mut host) {
        host.diag.push((DiagLevel::Err, e));
    }
}
pub fn do_graph_label(g: &Graph, st: &mut PostState, diag: &mut DiagSink) {
    let Some(str) = g.attr(&[], crate::cgraph::model::AttrCat::Graph, "label") else {
        return;
    };
    if str.is_empty() {
        return;
    }
    st.has_labels |= crate::cgraph::model::has_labels::GRAPH_LABEL;
    let font = crate::common::shape::text::graph_font_at(g, &[]);
    let mut html_diag = crate::common::shape::html::HtmlDiag::new(true);
    let label =
        crate::common::shape::text::make_graph_label_at(g, &[], &str, &font, &mut html_diag);
    if html_diag.error {
        diag.push((DiagLevel::Err, String::new()));
    }
    let label_pos = {
        let labelloc = g
            .attr(&[], crate::cgraph::model::AttrCat::Graph, "labelloc")
            .unwrap_or("");
        let mut pos_flag = if labelloc.starts_with('t') { 1u8 } else { 0u8 };
        match g
            .attr(&[], crate::cgraph::model::AttrCat::Graph, "labeljust")
            .unwrap_or("")
            .as_bytes()
            .first()
        {
            Some(b'l') => pos_flag |= 2,
            Some(b'r') => pos_flag |= 4,
            _ => {}
        }
        pos_flag
    };
    st.graphs[0].label = Some(LabelPost {
        text: label.text.clone(),
        pos: (0.0, 0.0),
        dimen: label.dimen,
        set: false,
    });
    st.graphs[0].label_pos = label_pos;
}
use crate::common::iter::IteratorExt as _;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publish_post_rows_and_clusters_write_shared_columns() {
        let mut g = crate::cgraph::parser::parse_dot("digraph G { a -> b }").expect("parse dot");
        let post = PostState {
            graphs: vec![
                GraphPost {
                    children: vec![1],
                    bb: ((-5.0, -6.0), (70.0, 60.0)),
                    label: Some(LabelPost {
                        text: "root".into(),
                        pos: (1.0, 2.0),
                        dimen: (10.0, 4.0),
                        set: true,
                    }),
                    label_pos: 1,
                    border: [(0.0, 0.0); 4],
                },
                GraphPost {
                    children: Vec::new(),
                    bb: ((0.0, 0.0), (30.0, 20.0)),
                    label: Some(LabelPost {
                        text: String::new(),
                        pos: (3.0, 4.0),
                        dimen: (8.0, 3.0),
                        set: false,
                    }),
                    label_pos: 0,
                    border: [(0.0, 0.0); 4],
                },
            ],
            nodes: vec![
                NodePost {
                    coord: (10.0, 20.0),
                    xlabel: Some(LabelPost {
                        text: "xl".into(),
                        pos: (11.0, 21.0),
                        dimen: (5.0, 2.0),
                        set: true,
                    }),
                    lw: 4.0,
                    rw: 6.0,
                    ht: 8.0,
                    ..NodePost::default()
                },
                NodePost {
                    coord: (40.0, 50.0),
                    lw: 3.0,
                    rw: 3.0,
                    ht: 6.0,
                    ..NodePost::default()
                },
            ],
            edges: vec![EdgePost {
                spl: Some(vec![Bezier {
                    list: vec![(10.0, 20.0), (20.0, 30.0), (30.0, 40.0), (40.0, 50.0)],
                    sflag: 1,
                    eflag: 1,
                    sp: (10.0, 20.0),
                    ep: (40.0, 50.0),
                }]),
                label: Some(LabelPost {
                    text: "e".into(),
                    pos: (25.0, 35.0),
                    dimen: (6.0, 3.0),
                    set: true,
                }),
                ..EdgePost::default()
            }],
            has_labels: 5,
            ..PostState::default()
        };
        let dims = |id: usize| match id {
            0 => (4.0, 6.0, 8.0),
            _ => (3.0, 3.0, 6.0),
        };
        publish_post_rows(
            &mut g,
            &post,
            &PostRowPublish {
                reset_splines: false,
                root_label_requires_text: true,
                root_label_requires_set: true,
                node_dims: &dims,
            },
        );
        assert_eq!(g.layout.pos[0], Some((10.0, 20.0)));
        assert_eq!(g.layout.pos[1], Some((40.0, 50.0)));
        assert_eq!(g.layout.node_xlabel_pos[0], Some((11.0, 21.0)));
        let geom = g.layout.node_geom[0].expect("geom");
        assert_eq!(geom.bb, ((6.0, 16.0), (16.0, 24.0)));
        assert_eq!((geom.ht, geom.lw, geom.rw), (8.0, 4.0, 6.0));
        assert_eq!(g.layout.root_label_pos, Some((1.0, 2.0)));
        assert_eq!(g.layout.root_label_dimen, Some((10.0, 4.0)));
        assert_eq!(g.layout.edge_label_pos[0], Some((25.0, 35.0)));
        assert!(g.layout.edge_label_set[0]);
        assert_eq!(g.layout.bb, ((-5.0, -6.0), (70.0, 60.0)));

        publish_post_clusters(&mut g, &post, &[vec![0]], true);
        assert_eq!(g.layout.cluster_paths.len(), 1);
        assert_eq!(g.layout.cluster_paths[0], vec![0]);
        assert_eq!(g.layout.clusters[0].bb, ((0.0, 0.0), (30.0, 20.0)));
        assert_eq!(g.layout.clusters[0].label_pos, None);
        assert_eq!(g.layout.clusters[0].label_dimen, Some((8.0, 3.0)));

        publish_post_clusters_slots(&mut g, &post, &[vec![0]], &[1], true, true);
        assert_eq!(g.layout.clusters[0].label_pos, None);
    }

    #[test]
    fn shared_geometry_publishers_emit_records_and_polygons() {
        let g = crate::cgraph::parser::parse_dot(
            "digraph G { vertices=1; a [shape=box, width=1.0, height=0.5]; b [shape=point]; }",
        )
        .expect("parse dot");
        let mut leaf = crate::common::shape::Field::default();
        leaf.b = ((1.0, 2.0), (3.0, 4.0));
        let mut root = crate::common::shape::Field::default();
        root.n_flds = 1;
        root.fld = vec![leaf];
        assert_eq!(record_rects(&root), vec![((1.0, 2.0), (3.0, 4.0))]);

        let poly = crate::common::shape::PolyInfo {
            regular: true,
            peripheries: 1,
            sides: 3,
            orientation: 0.0,
            skew: 0.0,
            distortion: 0.0,
            vertices: vec![(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)],
            fixedshape: false,
            final_width: 1.0,
            final_height: 0.5,
            outline: (1.0, 0.5),
        };
        let emit = poly_emit(&poly, 72.0, 36.0);
        assert_eq!(emit.sides, 3);
        assert_eq!((emit.width, emit.height), (72.0, 36.0));
        assert_eq!(emit.vertices, poly.vertices);

        let label = crate::common::shape::text::TextLabel::default();
        let box_emit =
            shape_polygon_emit(&g, 0, "box", &label, 72.0, 36.0).expect("box polygon emitted");
        assert_eq!((box_emit.width, box_emit.height), (72.0, 36.0));
        assert!(shape_polygon_emit(&g, 1, "point", &label, 1.0, 1.0).is_none());
    }
}
