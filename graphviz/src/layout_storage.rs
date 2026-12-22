//! Conversion between cgraph `Layout` working columns and the shared
//! fixed-column layout-state chunk (T-030).

use crate::cgraph::model::{
    Bezier, Boxf, Charset, ClusterGeom, LabelAnchor, Layout, NodeGeom, PolyEmit, Pt, RenderChannel,
    Spline,
};
use drawing_ir::layout_state::{
    LayoutStateData, StateAnchor, StateBezier, StateBox, StateChannel, StateCluster, StateNodeGeom,
    StatePoint, StatePolygon, StateSpline,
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
