//! Shared graph/cluster label and translation driver (T-063).
//!
//! Dot and the neato family store their graph records in different cgraph
//! working structures (`DotState` vs `PostState`).  The recursion over the
//! graph/cluster tree and the arithmetic are identical once exposed through
//! this small host trait; engine adapters only translate field access.
use crate::common::postproc;
type Pt = (f64, f64);
type Bb = (Pt, Pt);

pub(crate) trait GraphLabelHost {
    type Id: Copy;

    fn root_graph(&self) -> Self::Id;
    fn is_root(&self, id: Self::Id) -> bool;
    fn children(&self, id: Self::Id) -> Vec<Self::Id>;
    fn label_unset(&self, id: Self::Id) -> bool;
    fn label_pos_flag(&self, id: Self::Id) -> u8;
    fn graph_bb(&self, id: Self::Id) -> Bb;
    fn set_graph_bb(&mut self, id: Self::Id, bb: Bb);
    fn border(&self, id: Self::Id, index: usize) -> Pt;
    fn set_label_pos(&mut self, id: Self::Id, pos: Pt);
    fn map_label(&mut self, id: Self::Id, rankdir: i32, offset: Pt);
}

pub(crate) fn place_graph_label_subtree<H: GraphLabelHost>(host: &mut H, id: H::Id, flip: bool) {
    let children = host.children(id);
    if !host.is_root(id) && host.label_unset(id) {
        let pos_flag = host.label_pos_flag(id);
        let bb = host.graph_bb(id);
        let p = if flip {
            postproc::place_flip_graph_label_pos(
                pos_flag,
                bb,
                host.border(id, postproc::RIGHT_IX),
                host.border(id, postproc::LEFT_IX),
            )
        } else {
            postproc::place_graph_label_pos(
                pos_flag,
                bb,
                host.border(id, postproc::TOP_IX),
                host.border(id, postproc::BOTTOM_IX),
            )
        };
        host.set_label_pos(id, p);
    }
    for child in children {
        place_graph_label_subtree(host, child, flip);
    }
}

pub(crate) fn place_graph_labels<H: GraphLabelHost>(host: &mut H, flip: bool) {
    let root = host.root_graph();
    place_graph_label_subtree(host, root, flip);
}

pub(crate) fn place_root_graph_label<H: GraphLabelHost>(host: &mut H, dimen: Pt) {
    let root = host.root_graph();
    let pos_flag = host.label_pos_flag(root);
    let bb = host.graph_bb(root);
    let p = postproc::place_root_label_pos(pos_flag, bb, dimen);
    host.set_label_pos(root, p);
}

pub(crate) fn translate_graph_subtree<H: GraphLabelHost>(
    host: &mut H,
    id: H::Id,
    rankdir: i32,
    offset: Pt,
) {
    let bb = host.graph_bb(id);
    host.set_graph_bb(id, postproc::translate_bbox(bb, rankdir, offset));
    host.map_label(id, rankdir, offset);
    for child in host.children(id) {
        translate_graph_subtree(host, child, rankdir, offset);
    }
}

pub(crate) fn translate_graph_tree<H: GraphLabelHost>(host: &mut H, rankdir: i32, offset: Pt) {
    let root = host.root_graph();
    translate_graph_subtree(host, root, rankdir, offset);
}

/// Engine adapter for the shared node/edge/graph translation pass.
pub(crate) trait DrawingTranslateHost {
    fn node_count(&self) -> usize;
    fn adjust_node_dims(&mut self, id: usize, rankdir: i32);
    fn node_coord(&self, id: usize) -> Pt;
    fn set_node_coord(&mut self, id: usize, coord: Pt);
    fn map_node_xlabel(&mut self, id: usize, rankdir: i32, offset: Pt);
    fn state_gvsplines(&self) -> bool;
    fn out_edges(&self, node: usize) -> Vec<usize>;
    /// Translate one edge's spline and labels; returns the lost-edge warning
    /// when the edge has no spline and the engine wants to diagnose it.
    fn translate_edge(&mut self, edge: usize, rankdir: i32, offset: Pt) -> Option<String>;
    fn translate_graphs(&mut self, rankdir: i32, offset: Pt);
}

pub(crate) fn translate_drawing<H: DrawingTranslateHost>(
    host: &mut H,
    rankdir: i32,
    offset: Pt,
    mut on_lost: impl FnMut(String),
) {
    let shift = offset != (0.0, 0.0);
    if !shift && rankdir == 0 {
        return;
    }
    let node_count = host.node_count();
    for id in 0..node_count {
        if rankdir != 0 {
            host.adjust_node_dims(id, rankdir);
        }
        let coord = host.node_coord(id);
        host.set_node_coord(id, postproc::map_point(coord, rankdir, offset));
        host.map_node_xlabel(id, rankdir, offset);
        if host.state_gvsplines() {
            for edge in host.out_edges(id) {
                if let Some(message) = host.translate_edge(edge, rankdir, offset) {
                    on_lost(message);
                }
            }
        }
    }
    host.translate_graphs(rankdir, offset);
}
