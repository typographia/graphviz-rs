//! The neato family's post-layout pass — `lib/common/postproc.c`'s
use crate::cgraph::model::{Bezier, Graph};
use crate::common::postproc::{
    self, Pt, place_flip_graph_label_pos, place_graph_label_pos, place_root_label_pos,
};
use crate::common::xlabel::{Obj, XLabel};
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
pub fn gv_postprocess(diag: &mut DiagSink, st: &mut PostState, allow_translation: bool) {
    let rankdir = st.rankdir_i32();
    let flip = st.flip();
    if flip {
        place_flip_graph_label(st, 0);
    } else {
        place_graph_label(st, 0);
    }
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
        place_root_label(st, dimen);
    }
}
pub fn place_flip_graph_label(st: &mut PostState, gi: usize) {
    let children = st.graphs[gi].children.clone();
    let label_unset = matches!(&st.graphs[gi].label, Some(l) if !l.set);
    if gi != 0 && label_unset {
        let pos_flag = st.graphs[gi].label_pos;
        let bb = st.graphs[gi].bb;
        let p = place_flip_graph_label_pos(
            pos_flag,
            bb,
            st.graphs[gi].border[postproc::RIGHT_IX],
            st.graphs[gi].border[postproc::LEFT_IX],
        );
        let label = st.graphs[gi].label.as_mut().expect("checked");
        label.pos = p;
        label.set = true;
    }
    for c in children {
        place_flip_graph_label(st, c);
    }
}
pub fn place_graph_label(st: &mut PostState, gi: usize) {
    let children = st.graphs[gi].children.clone();
    let label_unset = matches!(&st.graphs[gi].label, Some(l) if !l.set);
    if gi != 0 && label_unset {
        let pos_flag = st.graphs[gi].label_pos;
        let bb = st.graphs[gi].bb;
        let p = place_graph_label_pos(
            pos_flag,
            bb,
            st.graphs[gi].border[postproc::TOP_IX],
            st.graphs[gi].border[postproc::BOTTOM_IX],
        );
        let label = st.graphs[gi].label.as_mut().expect("checked");
        label.pos = p;
        label.set = true;
    }
    for c in children {
        place_graph_label(st, c);
    }
}
pub fn place_root_label(st: &mut PostState, d: Pt) {
    let pos_flag = st.graphs[0].label_pos;
    let bb = st.graphs[0].bb;
    let p = place_root_label_pos(pos_flag, bb, d);
    let label = st.graphs[0].label.as_mut().expect("label set");
    label.pos = p;
    label.set = true;
}
pub fn translate_bb(st: &mut PostState, gi: usize, rankdir: i32, offset: Pt) {
    let bb = st.graphs[gi].bb;
    st.graphs[gi].bb = postproc::translate_bbox(bb, rankdir, offset);
    if let Some(l) = st.graphs[gi].label.as_mut() {
        l.pos = postproc::map_point(l.pos, rankdir, offset);
    }
    let children = st.graphs[gi].children.clone();
    for c in children {
        translate_bb(st, c, rankdir, offset);
    }
}
fn map_edge(diag: &mut DiagSink, st: &mut PostState, e: usize, rankdir: i32, offset: Pt) {
    let Some(spl) = st.edges[e].spl.as_mut() else {
        if !st.concentrate && !st.edges[e].ignored {
            diag.push((
                DiagLevel::Err,
                format!(
                    "lost {} {} edge\n",
                    st.edges[e].tail_name, st.edges[e].head_name
                ),
            ));
        }
        return;
    };
    for bz in spl.iter_mut() {
        for p in bz.list.iter_mut() {
            *p = postproc::map_point(*p, rankdir, offset);
        }
        if bz.sflag != 0 {
            bz.sp = postproc::map_point(bz.sp, rankdir, offset);
        }
        if bz.eflag != 0 {
            bz.ep = postproc::map_point(bz.ep, rankdir, offset);
        }
    }
    let edge = &mut st.edges[e];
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
}
pub fn translate_drawing(diag: &mut DiagSink, st: &mut PostState, rankdir: i32, offset: Pt) {
    let shift = offset != (0.0, 0.0);
    if !shift && rankdir == 0 {
        return;
    }
    let n_real = st.nodes.len();
    let mut out_by_tail: Vec<Vec<usize>> = vec![Vec::new(); n_real];
    if st.state_gvsplines {
        for (e, ed) in st.edges.iter().enumerate() {
            if ed.tail_node < n_real {
                out_by_tail[ed.tail_node].push(e);
            }
        }
    }
    for id in 0..n_real {
        if rankdir != 0 {
            let (w, h) = (st.nodes[id].width_in, st.nodes[id].height_in);
            let (lw, rw, ht) = crate::common::shape::gv_nodesize(w, h);
            let _ = (lw, rw, ht);
        }
        st.nodes[id].coord = postproc::map_point(st.nodes[id].coord, rankdir, offset);
        if let Some(l) = st.nodes[id].xlabel.as_mut() {
            l.pos = postproc::map_point(l.pos, rankdir, offset);
        }
        if st.state_gvsplines {
            for &e in &out_by_tail[id] {
                map_edge(diag, st, e, rankdir, offset);
            }
        }
    }
    translate_bb(st, 0, rankdir, offset);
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
fn add_cluster_obj(st: &PostState, gi: usize, mut bb: (Pt, Pt), objs: &mut Vec<Obj>) -> (Pt, Pt) {
    for c in st.graphs[gi].children.clone() {
        bb = add_cluster_obj(st, c, bb, objs);
    }
    if gi != 0 {
        if let Some(l) = st.graphs[gi].label.as_ref() {
            if l.set {
                let mut o = Obj {
                    pos: (0.0, 0.0),
                    sz: (0.0, 0.0),
                    lbl: None,
                };
                bb = postproc::add_label_obj(l.pos, l.dimen, &mut o, bb, false);
                objs.push(o);
            }
        }
    }
    bb
}
fn update_bb(st: &mut PostState, pos: Pt, dimen: Pt, flip: bool) {
    let bb = &mut st.graphs[0].bb;
    *bb = postproc::add_label_bb(*bb, pos, dimen, flip);
}
fn add_xlabels(diag: &mut DiagSink, st: &mut PostState) {
    let has = st.has_labels;
    let et = st.et;
    let mut n_nlbls = 0usize;
    let mut n_elbls = 0usize;
    let mut n_set_lbls = 0usize;
    let mut n_clbls = 0usize;
    if has & crate::cgraph::model::has_labels::NODE_XLABEL == 0
        && has & crate::cgraph::model::has_labels::EDGE_XLABEL == 0
        && has & crate::cgraph::model::has_labels::TAIL_LABEL == 0
        && has & crate::cgraph::model::has_labels::HEAD_LABEL == 0
        && (has & crate::cgraph::model::has_labels::EDGE_LABEL == 0 || st.edge_labels_done)
    {
        return;
    }
    let n_nodes = st.nodes.len();
    for id in 0..n_nodes {
        if !st.live.get(id).copied().unwrap_or(true) {
            continue;
        }
        if let Some(l) = &st.nodes[id].xlabel {
            if l.set {
                n_set_lbls += 1;
            } else {
                n_nlbls += 1;
            }
        }
        let mut out: Vec<usize> =
            (0..st.edges.len()).filter_collect(|&e| st.edges[e].tail_node == id);
        crate::common::sort::sort_by_key(&mut out, &mut |&e| (st.edges[e].head_node, e));
        for e in out {
            if let Some(l) = &st.edges[e].xlabel {
                if l.set {
                    n_set_lbls += 1;
                } else if have_edge(st, e) {
                    n_elbls += 1;
                }
            }
            if let Some(l) = &st.edges[e].head_label {
                if l.set {
                    n_set_lbls += 1;
                } else if have_edge(st, e) {
                    n_elbls += 1;
                }
            }
            if let Some(l) = &st.edges[e].tail_label {
                if l.set {
                    n_set_lbls += 1;
                } else if have_edge(st, e) {
                    n_elbls += 1;
                }
            }
            if let Some(l) = &st.edges[e].label {
                if l.set {
                    n_set_lbls += 1;
                } else if have_edge(st, e) {
                    n_elbls += 1;
                }
            }
        }
    }
    if has & crate::cgraph::model::has_labels::GRAPH_LABEL != 0 {
        n_clbls = count_cluster_labels(st, 0);
    }
    let n_lbls = n_nlbls + n_elbls;
    if n_lbls == 0 {
        return;
    }
    let flip = st.flip();
    let mut objs: Vec<Obj> = Vec::with_capacity(n_nodes + n_set_lbls + n_clbls + n_elbls);
    let mut lbls: Vec<XLabel> = Vec::new();
    let mut placer_bb: (Pt, Pt) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    let mut slot_owner: Vec<(u8, usize)> = Vec::new();
    for id in 0..n_nodes {
        if !st.live.get(id).copied().unwrap_or(true) {
            continue;
        }
        let sz = (st.nodes[id].width_in * 72.0, st.nodes[id].height_in * 72.0);
        let pos = (
            st.nodes[id].coord.0 - sz.0 / 2.0,
            st.nodes[id].coord.1 - sz.1 / 2.0,
        );
        objs.push(Obj { pos, sz, lbl: None });
        postproc::adjust_bb(&mut placer_bb, objs.last().expect("pushed"));
        if let Some(l) = st.nodes[id].xlabel.as_ref() {
            if l.set {
                objs.push(Obj {
                    pos: (0.0, 0.0),
                    sz: (0.0, 0.0),
                    lbl: None,
                });
                let o = objs.last_mut().expect("pushed");
                placer_bb = postproc::add_label_obj(l.pos, l.dimen, o, placer_bb, flip);
            } else {
                postproc::add_x_label(l.dimen, &mut objs, &mut lbls, false, (0.0, 0.0), flip);
                slot_owner.push((4, id));
            }
        }
        let mut out: Vec<usize> =
            (0..st.edges.len()).filter_collect(|&e| st.edges[e].tail_node == id);
        crate::common::sort::sort_by_key(&mut out, &mut |&e| (st.edges[e].head_node, e));
        for e in out {
            if let Some(l) = st.edges[e].label.clone() {
                if l.set {
                    objs.push(Obj {
                        pos: (0.0, 0.0),
                        sz: (0.0, 0.0),
                        lbl: None,
                    });
                    let o = objs.last_mut().expect("pushed");
                    placer_bb = postproc::add_label_obj(l.pos, l.dimen, o, placer_bb, flip);
                } else if have_edge(st, e) {
                    let seed = {
                        let spl = st.edges[e].spl.as_ref().expect("HAVE_EDGE checked");
                        postproc::edge_midpoint(et, spl)
                    };
                    postproc::add_x_label(l.dimen, &mut objs, &mut lbls, true, seed, flip);
                    slot_owner.push((0, e));
                } else {
                    push_no_pos_warn(diag, "label", &l.text);
                    continue;
                }
            }
            if let Some(l) = st.edges[e].tail_label.clone() {
                if l.set {
                    objs.push(Obj {
                        pos: (0.0, 0.0),
                        sz: (0.0, 0.0),
                        lbl: None,
                    });
                    let o = objs.last_mut().expect("pushed");
                    placer_bb = postproc::add_label_obj(l.pos, l.dimen, o, placer_bb, flip);
                } else if have_edge(st, e) {
                    let seed = {
                        let spl = st.edges[e].spl.as_ref().expect("HAVE_EDGE checked");
                        postproc::edge_tailpoint(spl)
                    };
                    postproc::add_x_label(l.dimen, &mut objs, &mut lbls, true, seed, flip);
                    slot_owner.push((1, e));
                } else {
                    push_no_pos_warn(diag, "tail label", &l.text);
                    continue;
                }
            }
            if let Some(l) = st.edges[e].head_label.clone() {
                if l.set {
                    objs.push(Obj {
                        pos: (0.0, 0.0),
                        sz: (0.0, 0.0),
                        lbl: None,
                    });
                    let o = objs.last_mut().expect("pushed");
                    placer_bb = postproc::add_label_obj(l.pos, l.dimen, o, placer_bb, flip);
                } else if have_edge(st, e) {
                    let seed = {
                        let spl = st.edges[e].spl.as_ref().expect("HAVE_EDGE checked");
                        postproc::edge_headpoint(spl)
                    };
                    postproc::add_x_label(l.dimen, &mut objs, &mut lbls, true, seed, flip);
                    slot_owner.push((2, e));
                } else {
                    push_no_pos_warn(diag, "head label", &l.text);
                    continue;
                }
            }
            if let Some(l) = st.edges[e].xlabel.clone() {
                if l.set {
                    objs.push(Obj {
                        pos: (0.0, 0.0),
                        sz: (0.0, 0.0),
                        lbl: None,
                    });
                    let o = objs.last_mut().expect("pushed");
                    placer_bb = postproc::add_label_obj(l.pos, l.dimen, o, placer_bb, flip);
                } else if have_edge(st, e) {
                    let seed = {
                        let spl = st.edges[e].spl.as_ref().expect("HAVE_EDGE checked");
                        postproc::edge_midpoint(et, spl)
                    };
                    postproc::add_x_label(l.dimen, &mut objs, &mut lbls, true, seed, flip);
                    slot_owner.push((3, e));
                } else {
                    push_no_pos_warn(diag, "xlabel", &l.text);
                    continue;
                }
            }
        }
    }
    if n_clbls != 0 {
        placer_bb = add_cluster_obj(st, 0, placer_bb, &mut objs);
    }
    let force = st.force;
    if let Err(e) = postproc::place_xlabels(&mut objs, &mut lbls, placer_bb, force) {
        diag.push((DiagLevel::Err, e));
        return;
    }
    let mut cnt = 0usize;
    for (slot, (kind, idx)) in slot_owner.iter().enumerate() {
        let xl = &lbls[slot];
        if !xl.set {
            continue;
        }
        cnt += 1;
        let pos = postproc::center_pt(xl);
        let dimen = xl.sz;
        let lp = match *kind {
            0 => st.edges[*idx].label.as_mut(),
            1 => st.edges[*idx].tail_label.as_mut(),
            2 => st.edges[*idx].head_label.as_mut(),
            3 => st.edges[*idx].xlabel.as_mut(),
            _ => st.nodes[*idx].xlabel.as_mut(),
        }
        .expect("the record the slot came from");
        lp.pos = pos;
        lp.set = true;
        update_bb(st, pos, dimen, flip);
    }
    if cnt != n_lbls {
        diag.push((
            DiagLevel::Warn,
            format!("{cnt} out of {n_lbls} exterior labels positioned.\n"),
        ));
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
#[cold]
fn push_no_pos_warn(diag: &mut DiagSink, kind: &str, text: &str) {
    diag.push((
        DiagLevel::Warn,
        format!("no position for edge with {kind} {text}\n"),
    ));
}
use crate::common::iter::IteratorExt as _;
