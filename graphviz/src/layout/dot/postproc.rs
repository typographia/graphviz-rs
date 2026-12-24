//! `lib/common/postproc.c` — the dot engine's post-layout pass, 1:1 with the
use crate::cgraph::model::{AttrCat, Graph};
use crate::common::postproc;
use crate::common::shape::POINTS_PER_INCH;
use crate::layout::dot::state::{
    self, DOT_ROOT, DotState, EDGETYPE_NONE, EdgeIx, GraphIx, IGNORED,
};
use crate::layout::{DiagLevel, LayoutCtx};
type Pt = (f64, f64);
const BOTTOM_IX: usize = 0;
const RIGHT_IX: usize = 1;
const TOP_IX: usize = 2;
const LEFT_IX: usize = 3;
pub fn dotneato_postprocess(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
) -> Result<(), LayoutFailureAlias> {
    gv_postprocess(ctx, g, st, true)
}
pub type LayoutFailureAlias = crate::layout::LayoutFailure;
pub fn gv_postprocess(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    allow_translation: bool,
) -> Result<(), LayoutFailureAlias> {
    let rankdir = st.graph(DOT_ROOT).rankdir;
    let flip = st.graph(DOT_ROOT).flip();
    if flip {
        place_flip_graph_label(st, DOT_ROOT);
    } else {
        place_graph_label(st, DOT_ROOT);
    }
    add_x_labels(ctx, g, st)?;
    let mut dimen = (0.0f64, 0.0f64);
    let label_unset = matches!(&st.graph(DOT_ROOT).label, Some(l) if !l.set);
    if label_unset {
        dimen = st.graph(DOT_ROOT).label.as_ref().expect("checked").dimen;
        dimen.0 += 4.0 * crate::common::shape::GAP;
        dimen.1 += 2.0 * crate::common::shape::GAP;
        let pos_flag = st.graph(DOT_ROOT).label_pos;
        let bb =
            postproc::grow_root_bb_for_label(st.graph(DOT_ROOT).bb, dimen, pos_flag, flip, rankdir);
        st.graph_mut(DOT_ROOT).bb = bb;
    }
    if allow_translation {
        let bb = st.graph(DOT_ROOT).bb;
        let offset = postproc::root_label_offset(bb, rankdir);
        translate_drawing(ctx, g, st, rankdir as i32, offset);
    }
    if label_unset {
        place_root_label(st, dimen);
    }
    Ok(())
}
fn place_flip_graph_label(st: &mut DotState, gi: GraphIx) {
    let children = st.graph(gi).children.clone();
    let label_unset = matches!(&st.graph(gi).label, Some(l) if !l.set);
    if gi != DOT_ROOT && label_unset {
        let pos_flag = st.graph(gi).label_pos;
        let bb = st.graph(gi).bb;
        let p = postproc::place_flip_graph_label_pos(
            pos_flag,
            bb,
            st.graph(gi).border[RIGHT_IX],
            st.graph(gi).border[LEFT_IX],
        );
        let label = st.graph_mut(gi).label.as_mut().expect("checked");
        label.pos = p;
        label.set = true;
    }
    for c in children {
        place_flip_graph_label(st, c);
    }
}
fn place_graph_label(st: &mut DotState, gi: GraphIx) {
    let children = st.graph(gi).children.clone();
    let label_unset = matches!(&st.graph(gi).label, Some(l) if !l.set);
    if gi != DOT_ROOT && label_unset {
        let pos_flag = st.graph(gi).label_pos;
        let bb = st.graph(gi).bb;
        let p = postproc::place_graph_label_pos(
            pos_flag,
            bb,
            st.graph(gi).border[TOP_IX],
            st.graph(gi).border[BOTTOM_IX],
        );
        let label = st.graph_mut(gi).label.as_mut().expect("checked");
        label.pos = p;
        label.set = true;
    }
    for c in children {
        place_graph_label(st, c);
    }
}
fn place_root_label(st: &mut DotState, d: Pt) {
    let pos_flag = st.graph(DOT_ROOT).label_pos;
    let bb = st.graph(DOT_ROOT).bb;
    let p = postproc::place_root_label_pos(pos_flag, bb, d);
    let label = st.graph_mut(DOT_ROOT).label.as_mut().expect("label set");
    label.pos = p;
    label.set = true;
}
pub fn add_label_bb(bb: (Pt, Pt), lp: &state::Label, flipxy: bool) -> (Pt, Pt) {
    postproc::add_label_bb(bb, lp.pos, lp.dimen, flipxy)
}
fn map_point(p: Pt, rankdir: i32, offset: Pt) -> Pt {
    postproc::map_point(p, rankdir, offset)
}
fn map_edge(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    e: EdgeIx,
    rankdir: i32,
    offset: Pt,
) {
    let Some(spl) = st.edge[e].spl.as_mut() else {
        if !ctx.concentrate && st.edge[e].edge_type != IGNORED {
            ctx.diagnostics.record(
                DiagLevel::Err,
                format!(
                    "lost {} {} edge\n",
                    g.node(st.edge[e].tail).name,
                    g.node(st.edge[e].head).name
                ),
            );
        }
        return;
    };
    for bz in spl.list.iter_mut() {
        for p in bz.list.iter_mut() {
            *p = map_point(*p, rankdir, offset);
        }
        if bz.sflag != 0 {
            bz.sp = map_point(bz.sp, rankdir, offset);
        }
        if bz.eflag != 0 {
            bz.ep = map_point(bz.ep, rankdir, offset);
        }
    }
    if let Some(l) = st.edge[e].label.as_mut() {
        l.pos = map_point(l.pos, rankdir, offset);
    }
    if let Some(l) = st.edge[e].xlabel.as_mut() {
        l.pos = map_point(l.pos, rankdir, offset);
    }
    if let Some(l) = st.edge[e].head_label.as_mut() {
        l.pos = map_point(l.pos, rankdir, offset);
    }
    if let Some(l) = st.edge[e].tail_label.as_mut() {
        l.pos = map_point(l.pos, rankdir, offset);
    }
}
fn translate_bb(st: &mut DotState, gi: GraphIx, rankdir: i32, offset: Pt) {
    let bb = st.graph(gi).bb;
    let new_bb = postproc::translate_bbox(bb, rankdir, offset);
    st.graph_mut(gi).bb = new_bb;
    if let Some(l) = st.graph_mut(gi).label.as_mut() {
        l.pos = map_point(l.pos, rankdir, offset);
    }
    let clusters = st.graph(gi).clusters.clone();
    for c in clusters {
        translate_bb(st, c, rankdir, offset);
    }
}
fn translate_drawing(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
    rankdir: i32,
    offset: Pt,
) {
    let shift = offset != (0.0, 0.0);
    if !shift && rankdir == 0 {
        return;
    }
    let n_real = st.n_real_nodes;
    for id in 0..n_real {
        if rankdir != 0 {
            let (w, h) = (st.node[id].width_in, st.node[id].height_in);
            let (lw, rw, ht) = crate::common::shape::gv_nodesize(w, h);
            st.node[id].lw = lw;
            st.node[id].rw = rw;
            st.node[id].ht = ht;
        }
        st.node[id].coord = map_point(st.node[id].coord, rankdir, offset);
        if let Some(l) = st.node[id].xlabel.as_mut() {
            l.pos = map_point(l.pos, rankdir, offset);
        }
        if g.layout.state_gvsplines {
            for e in state::root_out_edges(st, g, id) {
                map_edge(ctx, g, st, e, rankdir, offset);
            }
        }
    }
    translate_bb(st, DOT_ROOT, rankdir as i32, offset);
}
fn have_edge(st: &DotState, et: u16, e: EdgeIx) -> bool {
    et != EDGETYPE_NONE && st.edge[e].spl.is_some()
}
fn edge_midpoint(st: &DotState, et: u16, e: EdgeIx) -> Pt {
    let spl = st.edge[e].spl.as_ref().expect("HAVE_EDGE checked");
    postproc::edge_midpoint(et, &spl.list)
}
fn edge_tailpoint(st: &DotState, e: EdgeIx) -> Pt {
    let Some(spl) = st.edge[e].spl.as_ref() else {
        return (0.0, 0.0);
    };
    postproc::edge_tailpoint(&spl.list)
}
fn edge_headpoint(st: &DotState, e: EdgeIx) -> Pt {
    let Some(spl) = st.edge[e].spl.as_ref() else {
        return (0.0, 0.0);
    };
    postproc::edge_headpoint(&spl.list)
}
fn getsplinepoints(st: &DotState, e: EdgeIx) -> bool {
    st.edge[e].spl.is_some()
}
struct DotXLabelHost<'a> {
    ctx: &'a mut LayoutCtx,
    g: &'a Graph,
    st: &'a mut DotState,
    et: u16,
    flip: bool,
}

fn label_view(lp: &state::Label) -> crate::layout::support::xlabel::LabelView {
    crate::layout::support::xlabel::LabelView {
        pos: lp.pos,
        dimen: lp.dimen,
        set: lp.set,
        text: lp.text.clone(),
    }
}

impl crate::layout::support::xlabel::XLabelHost for DotXLabelHost<'_> {
    fn node_count(&self) -> usize {
        self.st.n_real_nodes
    }

    fn node_size_pts(&self, node: usize) -> Pt {
        let (w, h) = node_dims(self.st, node, self.flip);
        (w * POINTS_PER_INCH, h * POINTS_PER_INCH)
    }

    fn node_coord(&self, node: usize) -> Pt {
        self.st.node[node].coord
    }

    fn node_xlabel(&self, node: usize) -> Option<crate::layout::support::xlabel::LabelView> {
        self.st.node[node].xlabel.as_deref().map(label_view)
    }

    fn out_edges(&self, node: usize) -> Vec<usize> {
        state::root_out_edges(self.st, self.g, node)
    }

    fn have_edge(&self, edge: usize) -> bool {
        have_edge(self.st, self.et, edge)
    }

    fn edge_midpoint(&self, edge: usize) -> Pt {
        edge_midpoint(self.st, self.et, edge)
    }

    fn edge_tailpoint(&self, edge: usize) -> Pt {
        edge_tailpoint(self.st, edge)
    }

    fn edge_headpoint(&self, edge: usize) -> Pt {
        edge_headpoint(self.st, edge)
    }

    fn edge_label(
        &self,
        edge: usize,
        kind: u8,
    ) -> Option<crate::layout::support::xlabel::LabelView> {
        let lp = match kind {
            0 => &self.st.edge[edge].label,
            1 => &self.st.edge[edge].tail_label,
            2 => &self.st.edge[edge].head_label,
            3 => &self.st.edge[edge].xlabel,
            _ => return None,
        };
        lp.as_deref().map(label_view)
    }

    fn label_bits(&self) -> u8 {
        self.st.root_has_labels
    }

    fn edge_labels_done(&self) -> bool {
        self.st.edge_labels_done
    }

    fn cluster_label_count(&self) -> usize {
        count_cluster_labels(self.st, DOT_ROOT)
    }

    fn cluster_objects(&self) -> Vec<crate::layout::support::xlabel::LabelView> {
        let mut out = Vec::new();
        collect_cluster_objects(self.st, DOT_ROOT, &mut out);
        out
    }

    fn flip(&self) -> bool {
        self.flip
    }

    fn force_labels(&self) -> bool {
        if self
            .g
            .attr_def(&[], AttrCat::Graph, "forcelabels")
            .is_none()
        {
            true
        } else {
            let value = self
                .g
                .attr(&[], AttrCat::Graph, "forcelabels")
                .unwrap_or_default();
            crate::layout::dot::dotinit::mapbool(&value)
        }
    }

    fn warn(&mut self, text: String) {
        self.ctx.diagnostics.record(DiagLevel::Warn, text);
    }

    fn place_label(&mut self, kind: u8, idx: usize, center: Pt, _xl_sz: Pt) {
        let lp = match kind {
            0 => self.st.edge[idx].label.as_mut(),
            1 => self.st.edge[idx].tail_label.as_mut(),
            2 => self.st.edge[idx].head_label.as_mut(),
            3 => self.st.edge[idx].xlabel.as_mut(),
            _ => self.st.node[idx].xlabel.as_mut(),
        }
        .expect("the record the slot came from");
        lp.pos = center;
        lp.set = true;
        let dimen = lp.dimen;
        let bb = &mut self.st.graph_mut(DOT_ROOT).bb;
        *bb = crate::common::postproc::add_label_bb(*bb, center, dimen, self.flip);
    }
}

fn add_x_labels(
    ctx: &mut LayoutCtx,
    g: &mut Graph,
    st: &mut DotState,
) -> Result<(), LayoutFailureAlias> {
    let et = st.graph(DOT_ROOT).flags & (7 << 1);
    let flip = st.graph(DOT_ROOT).flip();
    let mut host = DotXLabelHost {
        ctx,
        g,
        st,
        et,
        flip,
    };
    crate::layout::support::xlabel::place_all_xlabels(&mut host).map_err(|e| {
        crate::layout::LayoutFailure::Aborted {
            message: std::borrow::Cow::Owned(e),
            anchor: "postproc.c:573 placeLabels",
        }
    })
}
fn collect_cluster_objects(
    st: &DotState,
    gi: GraphIx,
    out: &mut Vec<crate::layout::support::xlabel::LabelView>,
) {
    for c in st.graph(gi).children.clone() {
        collect_cluster_objects(st, c, out);
    }
    if gi != DOT_ROOT {
        if let Some(l) = st.graph(gi).label.as_ref() {
            if l.set {
                out.push(label_view(l));
            }
        }
    }
}
fn count_cluster_labels(st: &DotState, gi: GraphIx) -> usize {
    let mut i = 0usize;
    if gi != DOT_ROOT && matches!(&st.graph(gi).label, Some(l) if l.set) {
        i += 1;
    }
    for c in st.graph(gi).children.clone() {
        i += count_cluster_labels(st, c);
    }
    i
}
fn node_dims(st: &DotState, id: usize, flip: bool) -> (f64, f64) {
    let (w, h) = (st.node[id].width_in, st.node[id].height_in);
    if flip { (h, w) } else { (w, h) }
}
pub fn node_width_height(st: &DotState, id: usize) -> (f64, f64) {
    if st.graph(DOT_ROOT).flip() {
        (st.node[id].height_in, st.node[id].width_in)
    } else {
        (st.node[id].width_in, st.node[id].height_in)
    }
}
pub fn edge_midpoint_of(st: &DotState, et: u16, e: EdgeIx) -> Pt {
    edge_midpoint(st, et, e)
}
pub fn edge_type_bits(st: &DotState) -> u16 {
    st.graph(DOT_ROOT).flags & (7 << 1)
}
pub fn place_portlabel(
    ctx: &mut LayoutCtx,
    g: &Graph,
    st: &mut DotState,
    e: EdgeIx,
    head_p: bool,
) -> bool {
    if st.edge[e].edge_type == IGNORED {
        return false;
    }
    let angle_declared = g.attr_def(&[], AttrCat::Edge, "labelangle").is_some();
    let dist_declared = g.attr_def(&[], AttrCat::Edge, "labeldistance").is_some();
    let angle_empty =
        !angle_declared || g.edges[e].attrs.get("labelangle").unwrap_or("").is_empty();
    let dist_empty = !dist_declared
        || g.edges[e]
            .attrs
            .get("labeldistance")
            .unwrap_or("")
            .is_empty();
    if angle_empty && dist_empty {
        return false;
    }
    if !getsplinepoints(st, e) {
        return false;
    }
    let spl = st.edge[e].spl.as_ref().expect("checked");
    if spl.list.is_empty() {
        return false;
    }
    let bez = if head_p {
        spl.list.last().expect("non-empty")
    } else {
        &spl.list[0]
    };
    let Some(pos) = crate::layout::support::router::port_label_position(g, e, bez, head_p) else {
        return false;
    };
    let l = if head_p {
        st.edge[e].head_label.as_mut().expect("ED_head_label")
    } else {
        st.edge[e].tail_label.as_mut().expect("ED_tail_label")
    };
    l.pos = pos;
    l.set = true;
    let _ = ctx;
    true
}
