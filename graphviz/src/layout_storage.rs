//! Conversion between cgraph `Layout` working columns and the shared
//! fixed-column layout-state chunk (T-030).

use crate::cgraph::model::{
    Bezier, Boxf, Charset, ClusterGeom, LabelAnchor, Layout, NodeGeom, PolyEmit, Pt, RenderChannel,
    Spline,
};
use drawing_ir::layout_state::{
    LayoutSplineSink, LayoutStateBuilder, LayoutStateData, LayoutStateMeta, LayoutStateView,
    StateAnchor, StateBezier, StateBox, StateChannel, StateCluster, StateNodeGeom, StatePoint,
    StatePolygon, StateSpline,
};

fn point(p: Pt) -> StatePoint {
    StatePoint::new(p.0, p.1)
}

fn state_point(p: StatePoint) -> Pt {
    (p.x, p.y)
}

fn boxf(bb: Boxf) -> StateBox {
    StateBox::new(bb.0.0, bb.0.1, bb.1.0, bb.1.1)
}

fn state_box(bb: StateBox) -> Boxf {
    ((bb.x0, bb.y0), (bb.x1, bb.y1))
}

fn spline_to_state(spline: &Spline) -> StateSpline {
    StateSpline {
        bezier: spline
            .list
            .iter()
            .map(|bezier| StateBezier {
                points: bezier.list.iter().map(|&p| point(p)).collect(),
                sflag: bezier.sflag,
                eflag: bezier.eflag,
                sp: point(bezier.sp),
                ep: point(bezier.ep),
            })
            .collect(),
        bb: boxf(spline.bb),
    }
}

fn state_to_spline(spline: &StateSpline) -> Spline {
    Spline {
        list: spline
            .bezier
            .iter()
            .map(|bezier| Bezier {
                list: bezier.points.iter().map(|&p| state_point(p)).collect(),
                sflag: bezier.sflag,
                eflag: bezier.eflag,
                sp: state_point(bezier.sp),
                ep: state_point(bezier.ep),
            })
            .collect(),
        bb: state_box(spline.bb),
    }
}

fn channel_to_state(channel: RenderChannel) -> StateChannel {
    StateChannel {
        opacity: channel.opacity,
        visible: channel.visible,
    }
}

fn state_to_channel(channel: StateChannel) -> RenderChannel {
    RenderChannel {
        opacity: channel.opacity,
        visible: channel.visible,
    }
}

fn anchor_to_state(anchor: LabelAnchor) -> StateAnchor {
    StateAnchor {
        percent: anchor.percent,
        fixed: anchor.fixed.map(point),
    }
}

fn state_to_anchor(anchor: StateAnchor) -> LabelAnchor {
    LabelAnchor {
        percent: anchor.percent,
        fixed: anchor.fixed.map(state_point),
    }
}

fn charset_to_u8(charset: Charset) -> u8 {
    match charset {
        Charset::Utf8 => 0,
        Charset::Latin1 => 1,
        Charset::Big5 => 2,
    }
}

fn charset_from_u8(value: u8) -> Result<Charset, String> {
    match value {
        0 => Ok(Charset::Utf8),
        1 => Ok(Charset::Latin1),
        2 => Ok(Charset::Big5),
        other => Err(format!("unknown layout charset {other}")),
    }
}

fn opt_points(values: &[Option<Pt>]) -> Vec<Option<StatePoint>> {
    values.iter().map(|p| p.map(point)).collect()
}

fn state_opt_points(values: &[Option<StatePoint>]) -> Vec<Option<Pt>> {
    values.iter().map(|p| p.map(state_point)).collect()
}

fn opt_splines(values: &[Option<Spline>]) -> Vec<Option<StateSpline>> {
    values
        .iter()
        .map(|s| s.as_ref().map(spline_to_state))
        .collect()
}

fn state_opt_splines(values: &[Option<StateSpline>]) -> Vec<Option<Spline>> {
    values
        .iter()
        .map(|s| s.as_ref().map(state_to_spline))
        .collect()
}

fn opt_channels(values: &[Option<RenderChannel>]) -> Vec<Option<StateChannel>> {
    values.iter().map(|c| c.map(channel_to_state)).collect()
}

fn state_opt_channels(values: &[Option<StateChannel>]) -> Vec<Option<RenderChannel>> {
    values.iter().map(|c| c.map(state_to_channel)).collect()
}

fn opt_anchors(values: &[Option<LabelAnchor>]) -> Vec<Option<StateAnchor>> {
    values.iter().map(|a| a.map(anchor_to_state)).collect()
}

fn state_opt_anchors(values: &[Option<StateAnchor>]) -> Vec<Option<LabelAnchor>> {
    values.iter().map(|a| a.map(state_to_anchor)).collect()
}

pub fn layout_to_state(layout: &Layout) -> LayoutStateData {
    crate::ir_path::note_layout_state_full_copy();
    LayoutStateData {
        pos_attr: layout.pos_attr.as_ref().to_vec(),
        pos: opt_points(layout.pos.as_ref()),
        ndim: layout.ndim,
        nop_level: layout.nop_level,
        splines: opt_splines(layout.splines.as_ref()),
        user_splines: opt_splines(layout.user_splines.as_ref()),
        geometry_published: layout.geometry_published,
        edge_label_pos: opt_points(layout.edge_label_pos.as_ref()),
        edge_label_set: layout.edge_label_set.as_ref().to_vec(),
        head_label_set: layout.head_label_set.as_ref().to_vec(),
        tail_label_set: layout.tail_label_set.as_ref().to_vec(),
        head_label_pos: opt_points(layout.head_label_pos.as_ref()),
        tail_label_pos: opt_points(layout.tail_label_pos.as_ref()),
        node_xlabel_pos: opt_points(layout.node_xlabel_pos.as_ref()),
        edge_xlabel_pos: opt_points(layout.edge_xlabel_pos.as_ref()),
        bb: boxf(layout.bb),
        clusters: layout
            .clusters
            .iter()
            .map(|cluster| StateCluster {
                bb: boxf(cluster.bb),
                label_pos: cluster.label_pos.map(point),
                label_dimen: cluster.label_dimen.map(point),
            })
            .collect(),
        root_label_pos: layout.root_label_pos.map(point),
        root_label_dimen: layout.root_label_dimen.map(point),
        cluster_label_side: layout.cluster_label_side,
        has_labels: layout.has_labels,
        node_geom: layout
            .node_geom
            .iter()
            .map(|geom| {
                geom.as_ref().map(|geom| StateNodeGeom {
                    bb: boxf(geom.bb),
                    ht: geom.ht,
                    lw: geom.lw,
                    rw: geom.rw,
                })
            })
            .collect(),
        record_rects: layout
            .record_rects
            .iter()
            .map(|rects| {
                rects
                    .as_ref()
                    .map(|list| list.iter().map(|&bb| boxf(bb)).collect())
            })
            .collect(),
        polygon: layout
            .polygon
            .iter()
            .map(|polygon| {
                polygon.as_ref().map(|polygon| StatePolygon {
                    vertices: polygon.vertices.iter().map(|&p| point(p)).collect(),
                    sides: polygon.sides,
                    width: polygon.width,
                    height: polygon.height,
                })
            })
            .collect(),
        cluster_paths: layout.cluster_paths.as_ref().to_vec(),
        charset: charset_to_u8(layout.charset),
        state_gvsplines: layout.state_gvsplines,
        clust_node: layout.clust_node.as_ref().to_vec(),
        has_clust_edge: layout.has_clust_edge,
        clust_compound: layout.clust_compound.as_ref().to_vec(),
        node_channel: opt_channels(layout.node_channel.as_ref()),
        edge_channel: opt_channels(layout.edge_channel.as_ref()),
        node_label_channel: opt_channels(layout.node_label_channel.as_ref()),
        edge_label_channel: opt_channels(layout.edge_label_channel.as_ref()),
        root_label_channel: layout.root_label_channel.map(channel_to_state),
        cluster_label_channels: opt_channels(layout.cluster_label_channels.as_ref()),
        node_label_anchor: opt_anchors(layout.node_label_anchor.as_ref()),
        node_xlabel_anchor: opt_anchors(layout.node_xlabel_anchor.as_ref()),
        edge_label_anchor: opt_anchors(layout.edge_label_anchor.as_ref()),
        edge_xlabel_anchor: opt_anchors(layout.edge_xlabel_anchor.as_ref()),
        head_label_anchor: opt_anchors(layout.head_label_anchor.as_ref()),
        tail_label_anchor: opt_anchors(layout.tail_label_anchor.as_ref()),
        root_label_anchor: layout.root_label_anchor.map(anchor_to_state),
        cluster_label_anchors: opt_anchors(layout.cluster_label_anchors.as_ref()),
    }
}

pub fn layout_from_state(state: &LayoutStateData) -> Result<Layout, String> {
    crate::ir_path::note_layout_state_full_copy();
    let clusters: Vec<ClusterGeom> = state
        .clusters
        .iter()
        .map(|cluster| ClusterGeom {
            bb: state_box(cluster.bb),
            label_pos: cluster.label_pos.map(state_point),
            label_dimen: cluster.label_dimen.map(state_point),
        })
        .collect();
    let node_geom: Vec<Option<NodeGeom>> = state
        .node_geom
        .iter()
        .map(|geom| {
            geom.map(|geom| NodeGeom {
                bb: state_box(geom.bb),
                ht: geom.ht,
                lw: geom.lw,
                rw: geom.rw,
            })
        })
        .collect();
    let record_rects: Vec<Option<Vec<Boxf>>> = state
        .record_rects
        .iter()
        .map(|rects| {
            rects
                .as_ref()
                .map(|list| list.iter().map(|&bb| state_box(bb)).collect())
        })
        .collect();
    let polygon: Vec<Option<PolyEmit>> = state
        .polygon
        .iter()
        .map(|polygon| {
            polygon.as_ref().map(|polygon| PolyEmit {
                vertices: polygon.vertices.iter().map(|&p| state_point(p)).collect(),
                sides: polygon.sides,
                width: polygon.width,
                height: polygon.height,
            })
        })
        .collect();
    Ok(Layout {
        pos_attr: state.pos_attr.clone().into_iter().collect(),
        pos: state_opt_points(&state.pos).into_iter().collect(),
        ndim: state.ndim,
        nop_level: state.nop_level,
        splines: state_opt_splines(&state.splines).into_iter().collect(),
        user_splines: state_opt_splines(&state.user_splines).into_iter().collect(),
        geometry_published: state.geometry_published,
        edge_label_pos: state_opt_points(&state.edge_label_pos)
            .into_iter()
            .collect(),
        edge_label_set: state.edge_label_set.iter().copied().collect(),
        head_label_set: state.head_label_set.iter().copied().collect(),
        tail_label_set: state.tail_label_set.iter().copied().collect(),
        head_label_pos: state_opt_points(&state.head_label_pos)
            .into_iter()
            .collect(),
        tail_label_pos: state_opt_points(&state.tail_label_pos)
            .into_iter()
            .collect(),
        node_xlabel_pos: state_opt_points(&state.node_xlabel_pos)
            .into_iter()
            .collect(),
        edge_xlabel_pos: state_opt_points(&state.edge_xlabel_pos)
            .into_iter()
            .collect(),
        bb: state_box(state.bb),
        dagre_height: None,
        clusters: clusters.into_iter().collect(),
        root_label_pos: state.root_label_pos.map(state_point),
        root_label_dimen: state.root_label_dimen.map(state_point),
        cluster_label_side: state.cluster_label_side,
        has_labels: state.has_labels,
        node_geom: node_geom.into_iter().collect(),
        record_rects: record_rects.into_iter().collect(),
        polygon: polygon.into_iter().collect(),
        cluster_paths: state.cluster_paths.iter().cloned().collect(),
        charset: charset_from_u8(state.charset)?,
        state_gvsplines: state.state_gvsplines,
        clust_node: state.clust_node.iter().copied().collect(),
        has_clust_edge: state.has_clust_edge,
        clust_compound: state.clust_compound.iter().copied().collect(),
        node_channel: state_opt_channels(&state.node_channel)
            .into_iter()
            .collect(),
        edge_channel: state_opt_channels(&state.edge_channel)
            .into_iter()
            .collect(),
        node_label_channel: state_opt_channels(&state.node_label_channel)
            .into_iter()
            .collect(),
        edge_label_channel: state_opt_channels(&state.edge_label_channel)
            .into_iter()
            .collect(),
        root_label_channel: state.root_label_channel.map(state_to_channel),
        cluster_label_channels: state_opt_channels(&state.cluster_label_channels)
            .into_iter()
            .collect(),
        node_label_anchor: state_opt_anchors(&state.node_label_anchor)
            .into_iter()
            .collect(),
        node_xlabel_anchor: state_opt_anchors(&state.node_xlabel_anchor)
            .into_iter()
            .collect(),
        edge_label_anchor: state_opt_anchors(&state.edge_label_anchor)
            .into_iter()
            .collect(),
        edge_xlabel_anchor: state_opt_anchors(&state.edge_xlabel_anchor)
            .into_iter()
            .collect(),
        head_label_anchor: state_opt_anchors(&state.head_label_anchor)
            .into_iter()
            .collect(),
        tail_label_anchor: state_opt_anchors(&state.tail_label_anchor)
            .into_iter()
            .collect(),
        root_label_anchor: state.root_label_anchor.map(state_to_anchor),
        cluster_label_anchors: state_opt_anchors(&state.cluster_label_anchors)
            .into_iter()
            .collect(),
    })
}

/// Borrowed layout geometry for renderers: either the live working columns
/// or a validated layout-state chunk view.
#[derive(Clone, Copy)]
pub enum LayoutView<'a> {
    Columns(&'a Layout),
    Chunk(LayoutStateView<'a>),
}

/// A spline that is either borrowed from the working columns or decoded from
/// a layout-state chunk row.
pub enum SplineBorrow<'a> {
    Borrowed(&'a Spline),
    Owned(Spline),
}

impl SplineBorrow<'_> {
    pub fn as_spline(&self) -> &Spline {
        match self {
            SplineBorrow::Borrowed(s) => s,
            SplineBorrow::Owned(s) => s,
        }
    }
}

fn state_point_to_pt(p: StatePoint) -> Pt {
    (p.x, p.y)
}

fn state_box_to_boxf(bb: StateBox) -> Boxf {
    ((bb.x0, bb.y0), (bb.x1, bb.y1))
}

fn state_spline_to_spline(spline: &StateSpline) -> Spline {
    Spline {
        list: spline
            .bezier
            .iter()
            .map(|bezier| Bezier {
                list: bezier.points.iter().map(|&p| (p.x, p.y)).collect(),
                sflag: bezier.sflag,
                eflag: bezier.eflag,
                sp: (bezier.sp.x, bezier.sp.y),
                ep: (bezier.ep.x, bezier.ep.y),
            })
            .collect(),
        bb: state_box_to_boxf(spline.bb),
    }
}

fn state_channel_to_channel(channel: StateChannel) -> RenderChannel {
    RenderChannel {
        opacity: channel.opacity,
        visible: channel.visible,
    }
}

fn state_anchor_to_anchor(anchor: StateAnchor) -> LabelAnchor {
    LabelAnchor {
        percent: anchor.percent,
        fixed: anchor.fixed.map(|p| (p.x, p.y)),
    }
}

fn state_cluster_to_geom(cluster: StateCluster) -> ClusterGeom {
    ClusterGeom {
        bb: state_box_to_boxf(cluster.bb),
        label_pos: cluster.label_pos.map(state_point_to_pt),
        label_dimen: cluster.label_dimen.map(state_point_to_pt),
    }
}

impl<'a> LayoutView<'a> {
    pub fn from_columns(layout: &'a Layout) -> LayoutView<'a> {
        LayoutView::Columns(layout)
    }
    pub fn from_chunk(view: LayoutStateView<'a>) -> LayoutView<'a> {
        crate::ir_path::note_layout_chunk_read();
        LayoutView::Chunk(view)
    }
    pub fn nop_level(&self) -> u8 {
        match self {
            LayoutView::Columns(l) => l.nop_level,
            LayoutView::Chunk(c) => c.nop_level(),
        }
    }
    pub fn geometry_published(&self) -> bool {
        match self {
            LayoutView::Columns(l) => l.geometry_published,
            LayoutView::Chunk(c) => c.geometry_published(),
        }
    }
    pub fn bb(&self) -> Boxf {
        match self {
            LayoutView::Columns(l) => l.bb,
            LayoutView::Chunk(c) => state_box_to_boxf(c.bb()),
        }
    }
    pub fn pos_attr(&self, index: usize) -> Option<[f64; 2]> {
        match self {
            LayoutView::Columns(l) => l.pos_attr.get(index).copied().flatten(),
            LayoutView::Chunk(c) => c.pos_attr(index as u32),
        }
    }
    pub fn pos(&self, index: usize) -> Option<Pt> {
        match self {
            LayoutView::Columns(l) => l.pos.get(index).copied().flatten(),
            LayoutView::Chunk(c) => c.pos(index as u32).map(state_point_to_pt),
        }
    }
    pub fn spline_has(&self, index: usize) -> bool {
        match self {
            LayoutView::Columns(l) => l.splines.get(index).is_some_and(|s| s.is_some()),
            LayoutView::Chunk(c) => c.spline_has(index as u32),
        }
    }
    pub fn spline(&self, index: usize) -> Option<SplineBorrow<'_>> {
        match self {
            LayoutView::Columns(l) => l
                .splines
                .get(index)
                .and_then(|s| s.as_ref())
                .map(SplineBorrow::Borrowed),
            LayoutView::Chunk(c) => c
                .spline(index as u32)
                .map(|s| SplineBorrow::Owned(state_spline_to_spline(&s))),
        }
    }
    pub fn spline_into(&self, index: usize, out: &mut Vec<Bezier>) -> bool {
        match self {
            LayoutView::Columns(l) => match l.splines.get(index).and_then(|s| s.as_ref()) {
                Some(spline) => {
                    *out = spline.list.clone();
                    true
                }
                None => false,
            },
            LayoutView::Chunk(c) => match c.spline(index as u32) {
                Some(spline) => {
                    *out = state_spline_to_spline(&spline).list;
                    true
                }
                None => false,
            },
        }
    }
    pub fn user_splines_len(&self) -> usize {
        match self {
            LayoutView::Columns(l) => l.user_splines.len(),
            LayoutView::Chunk(c) => c.user_splines_len(),
        }
    }
    pub fn user_spline(&self, index: usize) -> Option<SplineBorrow<'_>> {
        match self {
            LayoutView::Columns(l) => l
                .user_splines
                .get(index)
                .and_then(|s| s.as_ref())
                .map(SplineBorrow::Borrowed),
            LayoutView::Chunk(c) => c
                .user_spline(index as u32)
                .map(|s| SplineBorrow::Owned(state_spline_to_spline(&s))),
        }
    }
    pub fn edge_label_pos(&self, index: usize) -> Option<Pt> {
        match self {
            LayoutView::Columns(l) => l.edge_label_pos.get(index).copied().flatten(),
            LayoutView::Chunk(c) => c.edge_label_pos(index as u32).map(state_point_to_pt),
        }
    }
    pub fn edge_label_set(&self, index: usize) -> bool {
        match self {
            LayoutView::Columns(l) => l.edge_label_set.get(index).copied().unwrap_or(false),
            LayoutView::Chunk(c) => c.edge_label_set(index as u32),
        }
    }
    pub fn head_label_set(&self, index: usize) -> bool {
        match self {
            LayoutView::Columns(l) => l.head_label_set.get(index).copied().unwrap_or(false),
            LayoutView::Chunk(c) => c.head_label_set(index as u32),
        }
    }
    pub fn tail_label_set(&self, index: usize) -> bool {
        match self {
            LayoutView::Columns(l) => l.tail_label_set.get(index).copied().unwrap_or(false),
            LayoutView::Chunk(c) => c.tail_label_set(index as u32),
        }
    }
    pub fn head_label_pos(&self, index: usize) -> Option<Pt> {
        match self {
            LayoutView::Columns(l) => l.head_label_pos.get(index).copied().flatten(),
            LayoutView::Chunk(c) => c.head_label_pos(index as u32).map(state_point_to_pt),
        }
    }
    pub fn tail_label_pos(&self, index: usize) -> Option<Pt> {
        match self {
            LayoutView::Columns(l) => l.tail_label_pos.get(index).copied().flatten(),
            LayoutView::Chunk(c) => c.tail_label_pos(index as u32).map(state_point_to_pt),
        }
    }
    pub fn node_xlabel_pos(&self, index: usize) -> Option<Pt> {
        match self {
            LayoutView::Columns(l) => l.node_xlabel_pos.get(index).copied().flatten(),
            LayoutView::Chunk(c) => c.node_xlabel_pos(index as u32).map(state_point_to_pt),
        }
    }
    pub fn edge_xlabel_pos(&self, index: usize) -> Option<Pt> {
        match self {
            LayoutView::Columns(l) => l.edge_xlabel_pos.get(index).copied().flatten(),
            LayoutView::Chunk(c) => c.edge_xlabel_pos(index as u32).map(state_point_to_pt),
        }
    }
    pub fn clusters_len(&self) -> usize {
        match self {
            LayoutView::Columns(l) => l.clusters.len(),
            LayoutView::Chunk(c) => c.clusters_len(),
        }
    }
    pub fn cluster(&self, index: usize) -> Option<ClusterGeom> {
        match self {
            LayoutView::Columns(l) => l.clusters.get(index).cloned(),
            LayoutView::Chunk(c) => c.cluster(index as u32).map(state_cluster_to_geom),
        }
    }
    pub fn node_geom(&self, index: usize) -> Option<NodeGeom> {
        match self {
            LayoutView::Columns(l) => l.node_geom.get(index).copied().flatten(),
            LayoutView::Chunk(c) => c.node_geom(index as u32).map(|geom| NodeGeom {
                bb: state_box_to_boxf(geom.bb),
                ht: geom.ht,
                lw: geom.lw,
                rw: geom.rw,
            }),
        }
    }
    pub fn root_label_pos(&self) -> Option<Pt> {
        match self {
            LayoutView::Columns(l) => l.root_label_pos,
            LayoutView::Chunk(c) => c.root_label_pos().map(state_point_to_pt),
        }
    }
    pub fn root_label_dimen(&self) -> Option<Pt> {
        match self {
            LayoutView::Columns(l) => l.root_label_dimen,
            LayoutView::Chunk(c) => c.root_label_dimen().map(state_point_to_pt),
        }
    }
    pub fn root_label_channel(&self) -> Option<RenderChannel> {
        match self {
            LayoutView::Columns(l) => l.root_label_channel,
            LayoutView::Chunk(c) => c.root_label_channel().map(state_channel_to_channel),
        }
    }
    pub fn root_label_anchor(&self) -> Option<LabelAnchor> {
        match self {
            LayoutView::Columns(l) => l.root_label_anchor,
            LayoutView::Chunk(c) => c.root_label_anchor().map(state_anchor_to_anchor),
        }
    }
    pub fn cluster_paths(&self) -> Vec<Vec<usize>> {
        match self {
            LayoutView::Columns(l) => l.cluster_paths.iter().cloned().collect(),
            LayoutView::Chunk(c) => (0..c.cluster_paths_len() as u32)
                .map(|row| c.cluster_path(row))
                .collect(),
        }
    }
    pub fn node_channel(&self, index: usize) -> Option<RenderChannel> {
        match self {
            LayoutView::Columns(l) => l.node_channel.get(index).copied().flatten(),
            LayoutView::Chunk(c) => c.node_channel(index as u32).map(state_channel_to_channel),
        }
    }
    pub fn edge_channel(&self, index: usize) -> Option<RenderChannel> {
        match self {
            LayoutView::Columns(l) => l.edge_channel.get(index).copied().flatten(),
            LayoutView::Chunk(c) => c.edge_channel(index as u32).map(state_channel_to_channel),
        }
    }
    pub fn node_label_channel(&self, index: usize) -> Option<RenderChannel> {
        match self {
            LayoutView::Columns(l) => l.node_label_channel.get(index).copied().flatten(),
            LayoutView::Chunk(c) => c
                .node_label_channel(index as u32)
                .map(state_channel_to_channel),
        }
    }
    pub fn edge_label_channel(&self, index: usize) -> Option<RenderChannel> {
        match self {
            LayoutView::Columns(l) => l.edge_label_channel.get(index).copied().flatten(),
            LayoutView::Chunk(c) => c
                .edge_label_channel(index as u32)
                .map(state_channel_to_channel),
        }
    }
    pub fn cluster_label_channels(&self, index: usize) -> Option<RenderChannel> {
        match self {
            LayoutView::Columns(l) => l.cluster_label_channels.get(index).copied().flatten(),
            LayoutView::Chunk(c) => c
                .cluster_label_channels(index as u32)
                .map(state_channel_to_channel),
        }
    }
    pub fn node_label_anchor(&self, index: usize) -> Option<LabelAnchor> {
        match self {
            LayoutView::Columns(l) => l.node_label_anchor.get(index).copied().flatten(),
            LayoutView::Chunk(c) => c
                .node_label_anchor(index as u32)
                .map(state_anchor_to_anchor),
        }
    }
    pub fn node_xlabel_anchor(&self, index: usize) -> Option<LabelAnchor> {
        match self {
            LayoutView::Columns(l) => l.node_xlabel_anchor.get(index).copied().flatten(),
            LayoutView::Chunk(c) => c
                .node_xlabel_anchor(index as u32)
                .map(state_anchor_to_anchor),
        }
    }
    pub fn edge_label_anchor(&self, index: usize) -> Option<LabelAnchor> {
        match self {
            LayoutView::Columns(l) => l.edge_label_anchor.get(index).copied().flatten(),
            LayoutView::Chunk(c) => c
                .edge_label_anchor(index as u32)
                .map(state_anchor_to_anchor),
        }
    }
    pub fn edge_xlabel_anchor(&self, index: usize) -> Option<LabelAnchor> {
        match self {
            LayoutView::Columns(l) => l.edge_xlabel_anchor.get(index).copied().flatten(),
            LayoutView::Chunk(c) => c
                .edge_xlabel_anchor(index as u32)
                .map(state_anchor_to_anchor),
        }
    }
    pub fn head_label_anchor(&self, index: usize) -> Option<LabelAnchor> {
        match self {
            LayoutView::Columns(l) => l.head_label_anchor.get(index).copied().flatten(),
            LayoutView::Chunk(c) => c
                .head_label_anchor(index as u32)
                .map(state_anchor_to_anchor),
        }
    }
    pub fn tail_label_anchor(&self, index: usize) -> Option<LabelAnchor> {
        match self {
            LayoutView::Columns(l) => l.tail_label_anchor.get(index).copied().flatten(),
            LayoutView::Chunk(c) => c
                .tail_label_anchor(index as u32)
                .map(state_anchor_to_anchor),
        }
    }
    pub fn cluster_label_anchors(&self, index: usize) -> Option<LabelAnchor> {
        match self {
            LayoutView::Columns(l) => l.cluster_label_anchors.get(index).copied().flatten(),
            LayoutView::Chunk(c) => c
                .cluster_label_anchors(index as u32)
                .map(state_anchor_to_anchor),
        }
    }
    pub fn ndim(&self) -> usize {
        match self {
            LayoutView::Columns(l) => l.ndim,
            LayoutView::Chunk(c) => c.ndim(),
        }
    }
    pub fn charset(&self) -> Charset {
        match self {
            LayoutView::Columns(l) => l.charset,
            LayoutView::Chunk(c) => match c.charset() {
                1 => Charset::Latin1,
                2 => Charset::Big5,
                _ => Charset::Utf8,
            },
        }
    }
    pub fn cluster_label_side(&self) -> u8 {
        match self {
            LayoutView::Columns(l) => l.cluster_label_side,
            LayoutView::Chunk(c) => c.cluster_label_side(),
        }
    }
    pub fn has_labels(&self) -> u8 {
        match self {
            LayoutView::Columns(l) => l.has_labels,
            LayoutView::Chunk(c) => c.has_labels(),
        }
    }
    pub fn state_gvsplines(&self) -> bool {
        match self {
            LayoutView::Columns(l) => l.state_gvsplines,
            LayoutView::Chunk(c) => c.state_gvsplines(),
        }
    }
    pub fn has_clust_edge(&self) -> bool {
        match self {
            LayoutView::Columns(l) => l.has_clust_edge,
            LayoutView::Chunk(c) => c.has_clust_edge(),
        }
    }
    pub fn record_rects(&self, index: usize) -> Option<Vec<Boxf>> {
        match self {
            LayoutView::Columns(l) => l
                .record_rects
                .get(index)
                .and_then(|rects| rects.as_ref())
                .map(|list| list.iter().map(|&bb| state_box_to_boxf(boxf(bb))).collect()),
            LayoutView::Chunk(c) => c
                .record_rects(index as u32)
                .map(|list| list.into_iter().map(state_box_to_boxf).collect()),
        }
    }
    pub fn polygon(&self, index: usize) -> Option<PolyEmit> {
        match self {
            LayoutView::Columns(l) => l.polygon.get(index).cloned().flatten(),
            LayoutView::Chunk(c) => c.polygon(index as u32).map(|poly| PolyEmit {
                vertices: poly.vertices.into_iter().map(state_point_to_pt).collect(),
                sides: poly.sides,
                width: poly.width,
                height: poly.height,
            }),
        }
    }
    pub fn clust_node(&self, index: usize) -> bool {
        match self {
            LayoutView::Columns(l) => l.clust_node.get(index).copied().unwrap_or(false),
            LayoutView::Chunk(c) => c.clust_node(index as u32),
        }
    }
    pub fn clust_compound(&self, index: usize) -> bool {
        match self {
            LayoutView::Columns(l) => l.clust_compound.get(index).copied().unwrap_or(false),
            LayoutView::Chunk(c) => c.clust_compound(index as u32),
        }
    }
}

fn opt_channel(value: Option<RenderChannel>) -> Option<StateChannel> {
    value.map(channel_to_state)
}

fn opt_anchor(value: Option<LabelAnchor>) -> Option<StateAnchor> {
    value.map(anchor_to_state)
}

fn charset_value(charset: Charset) -> u8 {
    charset_to_u8(charset)
}

fn push_spline_column(
    builder: &mut LayoutStateBuilder,
    splines: &[Option<Spline>],
    user: bool,
) -> Result<(), drawing_ir::layout_chunk::LayoutChunkError> {
    fn fill(
        sink: &mut LayoutSplineSink<'_>,
        list: &[Bezier],
    ) -> Result<(), drawing_ir::layout_chunk::LayoutChunkError> {
        for bezier in list {
            sink.bezier(
                &bezier.list,
                bezier.sflag,
                bezier.eflag,
                bezier.sp,
                bezier.ep,
            )?;
        }
        Ok(())
    }
    let mut index = 0usize;
    while index < splines.len() {
        match &splines[index] {
            Some(spline) => {
                let bb = boxf(spline.bb);
                if user {
                    builder.push_user_spline(true, bb, |sink| fill(sink, &spline.list))?;
                } else {
                    builder.push_spline(true, bb, |sink| fill(sink, &spline.list))?;
                }
            }
            None => {
                if user {
                    builder.push_user_spline(false, StateBox::default(), |_| Ok(()))?;
                } else {
                    builder.push_spline(false, StateBox::default(), |_| Ok(()))?;
                }
            }
        }
        index += 1;
    }
    Ok(())
}

fn encode_layout_state_chunk(
    layout: &Layout,
) -> Result<drawing_ir::layout_state::LayoutStateChunk, drawing_ir::layout_chunk::LayoutChunkError>
{
    let mut builder = LayoutStateBuilder::new();
    builder.set_meta(&LayoutStateMeta {
        ndim: layout.ndim,
        nop_level: layout.nop_level,
        geometry_published: layout.geometry_published,
        cluster_label_side: layout.cluster_label_side,
        has_labels: layout.has_labels,
        charset: charset_value(layout.charset),
        state_gvsplines: layout.state_gvsplines,
        has_clust_edge: layout.has_clust_edge,
        bb: boxf(layout.bb),
        root_label_pos: layout.root_label_pos.map(point),
        root_label_dimen: layout.root_label_dimen.map(point),
        root_label_channel: opt_channel(layout.root_label_channel),
        root_label_anchor: opt_anchor(layout.root_label_anchor),
    })?;
    for value in layout.pos_attr.iter() {
        builder.push_pos_attr(*value)?;
    }
    for value in layout.pos.iter() {
        builder.push_pos(value.map(point))?;
    }
    push_spline_column(&mut builder, &layout.splines, false)?;
    push_spline_column(&mut builder, &layout.user_splines, true)?;
    for value in layout.edge_label_pos.iter() {
        builder.push_edge_label_pos(value.map(point))?;
    }
    for &value in layout.edge_label_set.iter() {
        builder.push_edge_label_set(value)?;
    }
    for &value in layout.head_label_set.iter() {
        builder.push_head_label_set(value)?;
    }
    for &value in layout.tail_label_set.iter() {
        builder.push_tail_label_set(value)?;
    }
    for value in layout.head_label_pos.iter() {
        builder.push_head_label_pos(value.map(point))?;
    }
    for value in layout.tail_label_pos.iter() {
        builder.push_tail_label_pos(value.map(point))?;
    }
    for value in layout.node_xlabel_pos.iter() {
        builder.push_node_xlabel_pos(value.map(point))?;
    }
    for value in layout.edge_xlabel_pos.iter() {
        builder.push_edge_xlabel_pos(value.map(point))?;
    }
    for cluster in layout.clusters.iter() {
        builder.push_cluster(&StateCluster {
            bb: boxf(cluster.bb),
            label_pos: cluster.label_pos.map(point),
            label_dimen: cluster.label_dimen.map(point),
        })?;
    }
    for geom in layout.node_geom.iter() {
        builder.push_node_geom(geom.map(|geom| StateNodeGeom {
            bb: boxf(geom.bb),
            ht: geom.ht,
            lw: geom.lw,
            rw: geom.rw,
        }))?;
    }
    for rects in layout.record_rects.iter() {
        match rects {
            Some(list) => builder.push_record_rects(true, |sink| {
                for &((x0, y0), (x1, y1)) in list {
                    sink.rect(x0, y0, x1, y1)?;
                }
                Ok(())
            })?,
            None => builder.push_record_rects(false, |_| Ok(()))?,
        }
    }
    for polygon in layout.polygon.iter() {
        match polygon {
            Some(poly) => {
                builder.push_polygon(true, poly.sides as u32, poly.width, poly.height, |sink| {
                    for &(x, y) in &poly.vertices {
                        sink.vertex(x, y)?;
                    }
                    Ok(())
                })?
            }
            None => builder.push_polygon(false, 0, 0.0, 0.0, |_| Ok(()))?,
        }
    }
    for path in layout.cluster_paths.iter() {
        builder.push_cluster_path(path)?;
    }
    for &value in layout.clust_node.iter() {
        builder.push_clust_node(value)?;
    }
    for &value in layout.clust_compound.iter() {
        builder.push_clust_compound(value)?;
    }
    for value in layout.node_channel.iter() {
        builder.push_node_channel(opt_channel(*value))?;
    }
    for value in layout.edge_channel.iter() {
        builder.push_edge_channel(opt_channel(*value))?;
    }
    for value in layout.node_label_channel.iter() {
        builder.push_node_label_channel(opt_channel(*value))?;
    }
    for value in layout.edge_label_channel.iter() {
        builder.push_edge_label_channel(opt_channel(*value))?;
    }
    for value in layout.cluster_label_channels.iter() {
        builder.push_cluster_label_channel(opt_channel(*value))?;
    }
    for value in layout.node_label_anchor.iter() {
        builder.push_node_label_anchor(opt_anchor(*value))?;
    }
    for value in layout.node_xlabel_anchor.iter() {
        builder.push_node_xlabel_anchor(opt_anchor(*value))?;
    }
    for value in layout.edge_label_anchor.iter() {
        builder.push_edge_label_anchor(opt_anchor(*value))?;
    }
    for value in layout.edge_xlabel_anchor.iter() {
        builder.push_edge_xlabel_anchor(opt_anchor(*value))?;
    }
    for value in layout.head_label_anchor.iter() {
        builder.push_head_label_anchor(opt_anchor(*value))?;
    }
    for value in layout.tail_label_anchor.iter() {
        builder.push_tail_label_anchor(opt_anchor(*value))?;
    }
    for value in layout.cluster_label_anchors.iter() {
        builder.push_cluster_label_anchor(opt_anchor(*value))?;
    }
    builder.finish()
}

/// Publish the full layout working state as the fixed-column layout chunk
/// consumed by the default render path (T-003/T-013).
pub fn publish_layout_state_chunk(
    layout: &Layout,
) -> Result<drawing_ir::layout_state::LayoutStateChunk, drawing_ir::layout_chunk::LayoutChunkError>
{
    encode_layout_state_chunk(layout)
}
