//! Typed column storage for the full layout working state (T-030).
//!
//! The neutral [`crate::layout_bridge::LayoutResult`] carries the portable
//! geometry shared by every engine; Graphviz-compatible layouts additionally
//! publish render channels, label anchors, record rectangles, polygons and
//! working coordinates.  Those fields are stored here as first-class
//! fixed-column chunks (one column per layout field) so the pipeline can
//! reconstruct an exact layout without an encoded metadata blob.

use crate::ir::{Chunk, ChunkBuilder, ChunkError, ChunkKind, ColumnSpec, ColumnType};
use crate::layout_chunk::LayoutChunkError;

const CHUNK_COUNT: usize = 39;

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct StatePoint {
    pub x: f64,
    pub y: f64,
}

impl StatePoint {
    pub fn new(x: f64, y: f64) -> StatePoint {
        StatePoint { x, y }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct StateBox {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

impl StateBox {
    pub fn new(x0: f64, y0: f64, x1: f64, y1: f64) -> StateBox {
        StateBox { x0, y0, x1, y1 }
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct StateBezier {
    pub points: Vec<StatePoint>,
    pub sflag: u32,
    pub eflag: u32,
    pub sp: StatePoint,
    pub ep: StatePoint,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct StateSpline {
    pub bezier: Vec<StateBezier>,
    pub bb: StateBox,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct StateCluster {
    pub bb: StateBox,
    pub label_pos: Option<StatePoint>,
    pub label_dimen: Option<StatePoint>,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct StateNodeGeom {
    pub bb: StateBox,
    pub ht: f64,
    pub lw: f64,
    pub rw: f64,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct StatePolygon {
    pub vertices: Vec<StatePoint>,
    pub sides: usize,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct StateChannel {
    pub opacity: Option<f64>,
    pub visible: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct StateAnchor {
    pub percent: Option<f64>,
    pub fixed: Option<StatePoint>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct LayoutStateData {
    pub pos_attr: Vec<Option<[f64; 2]>>,
    pub pos: Vec<Option<StatePoint>>,
    pub ndim: usize,
    pub nop_level: u8,
    pub splines: Vec<Option<StateSpline>>,
    pub user_splines: Vec<Option<StateSpline>>,
    pub geometry_published: bool,
    pub edge_label_pos: Vec<Option<StatePoint>>,
    pub edge_label_set: Vec<bool>,
    pub head_label_set: Vec<bool>,
    pub tail_label_set: Vec<bool>,
    pub head_label_pos: Vec<Option<StatePoint>>,
    pub tail_label_pos: Vec<Option<StatePoint>>,
    pub node_xlabel_pos: Vec<Option<StatePoint>>,
    pub edge_xlabel_pos: Vec<Option<StatePoint>>,
    pub bb: StateBox,
    pub clusters: Vec<StateCluster>,
    pub root_label_pos: Option<StatePoint>,
    pub root_label_dimen: Option<StatePoint>,
    pub cluster_label_side: u8,
    pub has_labels: u8,
    pub node_geom: Vec<Option<StateNodeGeom>>,
    pub record_rects: Vec<Option<Vec<StateBox>>>,
    pub polygon: Vec<Option<StatePolygon>>,
    pub cluster_paths: Vec<Vec<usize>>,
    pub charset: u8,
    pub state_gvsplines: bool,
    pub clust_node: Vec<bool>,
    pub has_clust_edge: bool,
    pub clust_compound: Vec<bool>,
    pub node_channel: Vec<Option<StateChannel>>,
    pub edge_channel: Vec<Option<StateChannel>>,
    pub node_label_channel: Vec<Option<StateChannel>>,
    pub edge_label_channel: Vec<Option<StateChannel>>,
    pub root_label_channel: Option<StateChannel>,
    pub cluster_label_channels: Vec<Option<StateChannel>>,
    pub node_label_anchor: Vec<Option<StateAnchor>>,
    pub node_xlabel_anchor: Vec<Option<StateAnchor>>,
    pub edge_label_anchor: Vec<Option<StateAnchor>>,
    pub edge_xlabel_anchor: Vec<Option<StateAnchor>>,
    pub head_label_anchor: Vec<Option<StateAnchor>>,
    pub tail_label_anchor: Vec<Option<StateAnchor>>,
    pub root_label_anchor: Option<StateAnchor>,
    pub cluster_label_anchors: Vec<Option<StateAnchor>>,
}

const META_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("ndim", ColumnType::U32),
    ColumnSpec::new("nop_level", ColumnType::U8),
    ColumnSpec::new("geometry_published", ColumnType::Bool),
    ColumnSpec::new("cluster_label_side", ColumnType::U8),
    ColumnSpec::new("has_labels", ColumnType::U8),
    ColumnSpec::new("charset", ColumnType::U8),
    ColumnSpec::new("state_gvsplines", ColumnType::Bool),
    ColumnSpec::new("has_clust_edge", ColumnType::Bool),
    ColumnSpec::new("bb_x0", ColumnType::F64),
    ColumnSpec::new("bb_y0", ColumnType::F64),
    ColumnSpec::new("bb_x1", ColumnType::F64),
    ColumnSpec::new("bb_y1", ColumnType::F64),
    ColumnSpec::new("has_root_label_pos", ColumnType::Bool),
    ColumnSpec::new("root_label_x", ColumnType::F64),
    ColumnSpec::new("root_label_y", ColumnType::F64),
    ColumnSpec::new("has_root_label_dimen", ColumnType::Bool),
    ColumnSpec::new("root_dimen_w", ColumnType::F64),
    ColumnSpec::new("root_dimen_h", ColumnType::F64),
    ColumnSpec::new("has_root_channel", ColumnType::Bool),
    ColumnSpec::new("root_channel_has_opacity", ColumnType::Bool),
    ColumnSpec::new("root_channel_opacity", ColumnType::F64),
    ColumnSpec::new("root_channel_has_visible", ColumnType::Bool),
    ColumnSpec::new("root_channel_visible", ColumnType::Bool),
    ColumnSpec::new("has_root_anchor", ColumnType::Bool),
    ColumnSpec::new("root_anchor_has_percent", ColumnType::Bool),
    ColumnSpec::new("root_anchor_percent", ColumnType::F64),
    ColumnSpec::new("root_anchor_has_fixed", ColumnType::Bool),
    ColumnSpec::new("root_anchor_x", ColumnType::F64),
    ColumnSpec::new("root_anchor_y", ColumnType::F64),
];
const POINT_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("has", ColumnType::Bool),
    ColumnSpec::new("x", ColumnType::F64),
    ColumnSpec::new("y", ColumnType::F64),
];
const POS_ATTR_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("has", ColumnType::Bool),
    ColumnSpec::new("x", ColumnType::F64),
    ColumnSpec::new("y", ColumnType::F64),
];
const BOOL_COLUMNS: &[ColumnSpec] = &[ColumnSpec::new("value", ColumnType::Bool)];
const SPLINE_META_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("has", ColumnType::Bool),
    ColumnSpec::new("bezier_start", ColumnType::U32),
    ColumnSpec::new("bezier_count", ColumnType::U32),
    ColumnSpec::new("bb_x0", ColumnType::F64),
    ColumnSpec::new("bb_y0", ColumnType::F64),
    ColumnSpec::new("bb_x1", ColumnType::F64),
    ColumnSpec::new("bb_y1", ColumnType::F64),
];
const BEZIER_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("point_start", ColumnType::U32),
    ColumnSpec::new("point_count", ColumnType::U32),
    ColumnSpec::new("sflag", ColumnType::U32),
    ColumnSpec::new("eflag", ColumnType::U32),
    ColumnSpec::new("sp_x", ColumnType::F64),
    ColumnSpec::new("sp_y", ColumnType::F64),
    ColumnSpec::new("ep_x", ColumnType::F64),
    ColumnSpec::new("ep_y", ColumnType::F64),
];
const STATE_POINT_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("x", ColumnType::F64),
    ColumnSpec::new("y", ColumnType::F64),
];
const CLUSTER_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("x0", ColumnType::F64),
    ColumnSpec::new("y0", ColumnType::F64),
    ColumnSpec::new("x1", ColumnType::F64),
    ColumnSpec::new("y1", ColumnType::F64),
    ColumnSpec::new("has_label_pos", ColumnType::Bool),
    ColumnSpec::new("label_x", ColumnType::F64),
    ColumnSpec::new("label_y", ColumnType::F64),
    ColumnSpec::new("has_label_dimen", ColumnType::Bool),
    ColumnSpec::new("label_w", ColumnType::F64),
    ColumnSpec::new("label_h", ColumnType::F64),
];
const NODE_GEOM_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("has", ColumnType::Bool),
    ColumnSpec::new("x0", ColumnType::F64),
    ColumnSpec::new("y0", ColumnType::F64),
    ColumnSpec::new("x1", ColumnType::F64),
    ColumnSpec::new("y1", ColumnType::F64),
    ColumnSpec::new("ht", ColumnType::F64),
    ColumnSpec::new("lw", ColumnType::F64),
    ColumnSpec::new("rw", ColumnType::F64),
];
const RECORD_RECT_META_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("has", ColumnType::Bool),
    ColumnSpec::new("box_start", ColumnType::U32),
    ColumnSpec::new("box_count", ColumnType::U32),
];
const BOX_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("x0", ColumnType::F64),
    ColumnSpec::new("y0", ColumnType::F64),
    ColumnSpec::new("x1", ColumnType::F64),
    ColumnSpec::new("y1", ColumnType::F64),
];
const POLYGON_META_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("has", ColumnType::Bool),
    ColumnSpec::new("vertex_start", ColumnType::U32),
    ColumnSpec::new("vertex_count", ColumnType::U32),
    ColumnSpec::new("sides", ColumnType::U32),
    ColumnSpec::new("width", ColumnType::F64),
    ColumnSpec::new("height", ColumnType::F64),
];
const CLUSTER_PATH_META_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("start", ColumnType::U32),
    ColumnSpec::new("count", ColumnType::U32),
];
const INDEX_COLUMNS: &[ColumnSpec] = &[ColumnSpec::new("value", ColumnType::U32)];
const CHANNEL_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("has", ColumnType::Bool),
    ColumnSpec::new("has_opacity", ColumnType::Bool),
    ColumnSpec::new("opacity", ColumnType::F64),
    ColumnSpec::new("has_visible", ColumnType::Bool),
    ColumnSpec::new("visible", ColumnType::Bool),
];
const ANCHOR_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("has", ColumnType::Bool),
    ColumnSpec::new("has_percent", ColumnType::Bool),
    ColumnSpec::new("percent", ColumnType::F64),
    ColumnSpec::new("has_fixed", ColumnType::Bool),
    ColumnSpec::new("fixed_x", ColumnType::F64),
    ColumnSpec::new("fixed_y", ColumnType::F64),
];

fn encode_points(values: &[Option<StatePoint>]) -> Result<Chunk, ChunkError> {
    let mut b = ChunkBuilder::new(ChunkKind::Layout, POINT_COLUMNS);
    for value in values {
        b.begin_row()?;
        match value {
            Some(p) => {
                b.set_bool("has", true)?;
                b.set_f64("x", p.x)?;
                b.set_f64("y", p.y)?;
            }
            None => {
                b.set_bool("has", false)?;
                b.set_f64("x", 0.0)?;
                b.set_f64("y", 0.0)?;
            }
        }
        b.end_row()?;
    }
    b.finish()
}

fn decode_points(chunk: &Chunk) -> Result<Vec<Option<StatePoint>>, LayoutChunkError> {
    let mut out = Vec::with_capacity(chunk.records() as usize);
    for row in 0..chunk.records() {
        if chunk.bool_at("has", row)? {
            out.push(Some(StatePoint::new(
                chunk.f64_at("x", row)?,
                chunk.f64_at("y", row)?,
            )));
        } else {
            out.push(None);
        }
    }
    Ok(out)
}

fn encode_bools(values: &[bool]) -> Result<Chunk, ChunkError> {
    let mut b = ChunkBuilder::new(ChunkKind::Layout, BOOL_COLUMNS);
    for value in values {
        b.begin_row()?;
        b.set_bool("value", *value)?;
        b.end_row()?;
    }
    b.finish()
}

fn decode_bools(chunk: &Chunk) -> Result<Vec<bool>, LayoutChunkError> {
    let mut out = Vec::with_capacity(chunk.records() as usize);
    for row in 0..chunk.records() {
        out.push(chunk.bool_at("value", row)?);
    }
    Ok(out)
}

fn encode_splines(values: &[Option<StateSpline>]) -> Result<(Chunk, Chunk, Chunk), ChunkError> {
    let mut meta = ChunkBuilder::new(ChunkKind::Layout, SPLINE_META_COLUMNS);
    let mut beziers = ChunkBuilder::new(ChunkKind::Layout, BEZIER_COLUMNS);
    let mut points = ChunkBuilder::new(ChunkKind::Layout, STATE_POINT_COLUMNS);
    let mut bezier_rows = 0u32;
    let mut point_rows = 0u32;
    for value in values {
        match value {
            Some(spline) => {
                let start = bezier_rows;
                for bezier in &spline.bezier {
                    beziers.begin_row()?;
                    beziers.set_u32("point_start", point_rows)?;
                    beziers.set_u32("point_count", bezier.points.len() as u32)?;
                    beziers.set_u32("sflag", bezier.sflag)?;
                    beziers.set_u32("eflag", bezier.eflag)?;
                    beziers.set_f64("sp_x", bezier.sp.x)?;
                    beziers.set_f64("sp_y", bezier.sp.y)?;
                    beziers.set_f64("ep_x", bezier.ep.x)?;
                    beziers.set_f64("ep_y", bezier.ep.y)?;
                    beziers.end_row()?;
                    bezier_rows += 1;
                    for point in &bezier.points {
                        points.begin_row()?;
                        points.set_f64("x", point.x)?;
                        points.set_f64("y", point.y)?;
                        points.end_row()?;
                        point_rows += 1;
                    }
                }
                meta.begin_row()?;
                meta.set_bool("has", true)?;
                meta.set_u32("bezier_start", start)?;
                meta.set_u32("bezier_count", bezier_rows - start)?;
                meta.set_f64("bb_x0", spline.bb.x0)?;
                meta.set_f64("bb_y0", spline.bb.y0)?;
                meta.set_f64("bb_x1", spline.bb.x1)?;
                meta.set_f64("bb_y1", spline.bb.y1)?;
                meta.end_row()?;
            }
            None => {
                meta.begin_row()?;
                meta.set_bool("has", false)?;
                meta.set_u32("bezier_start", bezier_rows)?;
                meta.set_u32("bezier_count", 0)?;
                meta.set_f64("bb_x0", 0.0)?;
                meta.set_f64("bb_y0", 0.0)?;
                meta.set_f64("bb_x1", 0.0)?;
                meta.set_f64("bb_y1", 0.0)?;
                meta.end_row()?;
            }
        }
    }
    Ok((meta.finish()?, beziers.finish()?, points.finish()?))
}

fn decode_splines(
    meta: &Chunk,
    beziers: &Chunk,
    points: &Chunk,
) -> Result<Vec<Option<StateSpline>>, LayoutChunkError> {
    let mut out = Vec::with_capacity(meta.records() as usize);
    for row in 0..meta.records() {
        if !meta.bool_at("has", row)? {
            out.push(None);
            continue;
        }
        let start = meta.u32_at("bezier_start", row)?;
        let count = meta.u32_at("bezier_count", row)?;
        if start as usize + count as usize > beziers.records() as usize {
            return Err(LayoutChunkError::BadGeometry);
        }
        let mut list = Vec::with_capacity(count as usize);
        for brow in start..start + count {
            let pstart = beziers.u32_at("point_start", brow)?;
            let pcount = beziers.u32_at("point_count", brow)?;
            if pstart as usize + pcount as usize > points.records() as usize {
                return Err(LayoutChunkError::BadGeometry);
            }
            let mut pts = Vec::with_capacity(pcount as usize);
            for prow in pstart..pstart + pcount {
                pts.push(StatePoint::new(
                    points.f64_at("x", prow)?,
                    points.f64_at("y", prow)?,
                ));
            }
            list.push(StateBezier {
                points: pts,
                sflag: beziers.u32_at("sflag", brow)?,
                eflag: beziers.u32_at("eflag", brow)?,
                sp: StatePoint::new(beziers.f64_at("sp_x", brow)?, beziers.f64_at("sp_y", brow)?),
                ep: StatePoint::new(beziers.f64_at("ep_x", brow)?, beziers.f64_at("ep_y", brow)?),
            });
        }
        out.push(Some(StateSpline {
            bezier: list,
            bb: StateBox::new(
                meta.f64_at("bb_x0", row)?,
                meta.f64_at("bb_y0", row)?,
                meta.f64_at("bb_x1", row)?,
                meta.f64_at("bb_y1", row)?,
            ),
        }));
    }
    Ok(out)
}

fn encode_channels(values: &[Option<StateChannel>]) -> Result<Chunk, ChunkError> {
    let mut b = ChunkBuilder::new(ChunkKind::Layout, CHANNEL_COLUMNS);
    for value in values {
        b.begin_row()?;
        set_channel_columns(&mut b, *value)?;
        b.end_row()?;
    }
    b.finish()
}

fn set_channel_columns(
    b: &mut ChunkBuilder,
    value: Option<StateChannel>,
) -> Result<(), ChunkError> {
    match value {
        Some(channel) => {
            b.set_bool("has", true)?;
            match channel.opacity {
                Some(v) => {
                    b.set_bool("has_opacity", true)?;
                    b.set_f64("opacity", v)?;
                }
                None => {
                    b.set_bool("has_opacity", false)?;
                    b.set_f64("opacity", 0.0)?;
                }
            }
            match channel.visible {
                Some(v) => {
                    b.set_bool("has_visible", true)?;
                    b.set_bool("visible", v)?;
                }
                None => {
                    b.set_bool("has_visible", false)?;
                    b.set_bool("visible", false)?;
                }
            }
        }
        None => {
            b.set_bool("has", false)?;
            b.set_bool("has_opacity", false)?;
            b.set_f64("opacity", 0.0)?;
            b.set_bool("has_visible", false)?;
            b.set_bool("visible", false)?;
        }
    }
    Ok(())
}

fn decode_channels(chunk: &Chunk) -> Result<Vec<Option<StateChannel>>, LayoutChunkError> {
    let mut out = Vec::with_capacity(chunk.records() as usize);
    for row in 0..chunk.records() {
        if !chunk.bool_at("has", row)? {
            out.push(None);
            continue;
        }
        let opacity = if chunk.bool_at("has_opacity", row)? {
            Some(chunk.f64_at("opacity", row)?)
        } else {
            None
        };
        let visible = if chunk.bool_at("has_visible", row)? {
            Some(chunk.bool_at("visible", row)?)
        } else {
            None
        };
        out.push(Some(StateChannel { opacity, visible }));
    }
    Ok(out)
}

fn encode_channel(value: Option<StateChannel>) -> (bool, bool, f64, bool, bool) {
    match value {
        Some(channel) => (
            true,
            channel.opacity.is_some(),
            channel.opacity.unwrap_or(0.0),
            channel.visible.is_some(),
            channel.visible.unwrap_or(false),
        ),
        None => (false, false, 0.0, false, false),
    }
}

fn decode_channel(
    has: bool,
    has_opacity: bool,
    opacity: f64,
    has_visible: bool,
    visible: bool,
) -> Option<StateChannel> {
    has.then_some(StateChannel {
        opacity: has_opacity.then_some(opacity),
        visible: has_visible.then_some(visible),
    })
}

fn encode_anchors(values: &[Option<StateAnchor>]) -> Result<Chunk, ChunkError> {
    let mut b = ChunkBuilder::new(ChunkKind::Layout, ANCHOR_COLUMNS);
    for value in values {
        b.begin_row()?;
        set_anchor_columns(&mut b, *value)?;
        b.end_row()?;
    }
    b.finish()
}

fn set_anchor_columns(b: &mut ChunkBuilder, value: Option<StateAnchor>) -> Result<(), ChunkError> {
    match value {
        Some(anchor) => {
            b.set_bool("has", true)?;
            match anchor.percent {
                Some(v) => {
                    b.set_bool("has_percent", true)?;
                    b.set_f64("percent", v)?;
                }
                None => {
                    b.set_bool("has_percent", false)?;
                    b.set_f64("percent", 0.0)?;
                }
            }
            match anchor.fixed {
                Some(p) => {
                    b.set_bool("has_fixed", true)?;
                    b.set_f64("fixed_x", p.x)?;
                    b.set_f64("fixed_y", p.y)?;
                }
                None => {
                    b.set_bool("has_fixed", false)?;
                    b.set_f64("fixed_x", 0.0)?;
                    b.set_f64("fixed_y", 0.0)?;
                }
            }
        }
        None => {
            b.set_bool("has", false)?;
            b.set_bool("has_percent", false)?;
            b.set_f64("percent", 0.0)?;
            b.set_bool("has_fixed", false)?;
            b.set_f64("fixed_x", 0.0)?;
            b.set_f64("fixed_y", 0.0)?;
        }
    }
    Ok(())
}

fn decode_anchors(chunk: &Chunk) -> Result<Vec<Option<StateAnchor>>, LayoutChunkError> {
    let mut out = Vec::with_capacity(chunk.records() as usize);
    for row in 0..chunk.records() {
        if !chunk.bool_at("has", row)? {
            out.push(None);
            continue;
        }
        let percent = if chunk.bool_at("has_percent", row)? {
            Some(chunk.f64_at("percent", row)?)
        } else {
            None
        };
        let fixed = if chunk.bool_at("has_fixed", row)? {
            Some(StatePoint::new(
                chunk.f64_at("fixed_x", row)?,
                chunk.f64_at("fixed_y", row)?,
            ))
        } else {
            None
        };
        out.push(Some(StateAnchor { percent, fixed }));
    }
    Ok(out)
}

fn encode_anchor(value: Option<StateAnchor>) -> (bool, bool, f64, bool, f64, f64) {
    match value {
        Some(anchor) => (
            true,
            anchor.percent.is_some(),
            anchor.percent.unwrap_or(0.0),
            anchor.fixed.is_some(),
            anchor.fixed.map(|p| p.x).unwrap_or(0.0),
            anchor.fixed.map(|p| p.y).unwrap_or(0.0),
        ),
        None => (false, false, 0.0, false, 0.0, 0.0),
    }
}

fn decode_anchor(
    has: bool,
    has_percent: bool,
    percent: f64,
    has_fixed: bool,
    x: f64,
    y: f64,
) -> Option<StateAnchor> {
    has.then_some(StateAnchor {
        percent: has_percent.then_some(percent),
        fixed: has_fixed.then_some(StatePoint::new(x, y)),
    })
}

#[derive(Clone, Debug)]
pub struct LayoutStateChunk {
    chunks: Vec<Chunk>,
}

impl PartialEq for LayoutStateChunk {
    fn eq(&self, other: &LayoutStateChunk) -> bool {
        self.equivalent(other)
    }
}

impl Eq for LayoutStateChunk {}

impl LayoutStateChunk {
    pub fn encode(state: &LayoutStateData) -> Result<LayoutStateChunk, LayoutChunkError> {
        let mut meta = ChunkBuilder::new(ChunkKind::Layout, META_COLUMNS);
        meta.begin_row()?;
        meta.set_u32("ndim", state.ndim as u32)?;
        meta.set_u8("nop_level", state.nop_level)?;
        meta.set_bool("geometry_published", state.geometry_published)?;
        meta.set_u8("cluster_label_side", state.cluster_label_side)?;
        meta.set_u8("has_labels", state.has_labels)?;
        meta.set_u8("charset", state.charset)?;
        meta.set_bool("state_gvsplines", state.state_gvsplines)?;
        meta.set_bool("has_clust_edge", state.has_clust_edge)?;
        meta.set_f64("bb_x0", state.bb.x0)?;
        meta.set_f64("bb_y0", state.bb.y0)?;
        meta.set_f64("bb_x1", state.bb.x1)?;
        meta.set_f64("bb_y1", state.bb.y1)?;
        match state.root_label_pos {
            Some(p) => {
                meta.set_bool("has_root_label_pos", true)?;
                meta.set_f64("root_label_x", p.x)?;
                meta.set_f64("root_label_y", p.y)?;
            }
            None => {
                meta.set_bool("has_root_label_pos", false)?;
                meta.set_f64("root_label_x", 0.0)?;
                meta.set_f64("root_label_y", 0.0)?;
            }
        }
        match state.root_label_dimen {
            Some(p) => {
                meta.set_bool("has_root_label_dimen", true)?;
                meta.set_f64("root_dimen_w", p.x)?;
                meta.set_f64("root_dimen_h", p.y)?;
            }
            None => {
                meta.set_bool("has_root_label_dimen", false)?;
                meta.set_f64("root_dimen_w", 0.0)?;
                meta.set_f64("root_dimen_h", 0.0)?;
            }
        }
        let (has, has_opacity, opacity, has_visible, visible) =
            encode_channel(state.root_label_channel);
        meta.set_bool("has_root_channel", has)?;
        meta.set_bool("root_channel_has_opacity", has_opacity)?;
        meta.set_f64("root_channel_opacity", opacity)?;
        meta.set_bool("root_channel_has_visible", has_visible)?;
        meta.set_bool("root_channel_visible", visible)?;
        let (has, has_percent, percent, has_fixed, x, y) = encode_anchor(state.root_label_anchor);
        meta.set_bool("has_root_anchor", has)?;
        meta.set_bool("root_anchor_has_percent", has_percent)?;
        meta.set_f64("root_anchor_percent", percent)?;
        meta.set_bool("root_anchor_has_fixed", has_fixed)?;
        meta.set_f64("root_anchor_x", x)?;
        meta.set_f64("root_anchor_y", y)?;
        meta.end_row()?;

        let mut pos_attr = ChunkBuilder::new(ChunkKind::Layout, POS_ATTR_COLUMNS);
        for value in &state.pos_attr {
            match value {
                Some(p) => {
                    pos_attr.begin_row()?;
                    pos_attr.set_bool("has", true)?;
                    pos_attr.set_f64("x", p[0])?;
                    pos_attr.set_f64("y", p[1])?;
                    pos_attr.end_row()?;
                }
                None => {
                    pos_attr.begin_row()?;
                    pos_attr.set_bool("has", false)?;
                    pos_attr.set_f64("x", 0.0)?;
                    pos_attr.set_f64("y", 0.0)?;
                    pos_attr.end_row()?;
                }
            }
        }

        let (splines_meta, splines_bezier, splines_points) = encode_splines(&state.splines)?;
        let (user_meta, user_bezier, user_points) = encode_splines(&state.user_splines)?;

        let mut clusters = ChunkBuilder::new(ChunkKind::Layout, CLUSTER_COLUMNS);
        for cluster in &state.clusters {
            clusters.begin_row()?;
            clusters.set_f64("x0", cluster.bb.x0)?;
            clusters.set_f64("y0", cluster.bb.y0)?;
            clusters.set_f64("x1", cluster.bb.x1)?;
            clusters.set_f64("y1", cluster.bb.y1)?;
            match cluster.label_pos {
                Some(p) => {
                    clusters.set_bool("has_label_pos", true)?;
                    clusters.set_f64("label_x", p.x)?;
                    clusters.set_f64("label_y", p.y)?;
                }
                None => {
                    clusters.set_bool("has_label_pos", false)?;
                    clusters.set_f64("label_x", 0.0)?;
                    clusters.set_f64("label_y", 0.0)?;
                }
            }
            match cluster.label_dimen {
                Some(p) => {
                    clusters.set_bool("has_label_dimen", true)?;
                    clusters.set_f64("label_w", p.x)?;
                    clusters.set_f64("label_h", p.y)?;
                }
                None => {
                    clusters.set_bool("has_label_dimen", false)?;
                    clusters.set_f64("label_w", 0.0)?;
                    clusters.set_f64("label_h", 0.0)?;
                }
            }
            clusters.end_row()?;
        }

        let mut node_geom = ChunkBuilder::new(ChunkKind::Layout, NODE_GEOM_COLUMNS);
        for geom in &state.node_geom {
            node_geom.begin_row()?;
            match geom {
                Some(geom) => {
                    node_geom.set_bool("has", true)?;
                    node_geom.set_f64("x0", geom.bb.x0)?;
                    node_geom.set_f64("y0", geom.bb.y0)?;
                    node_geom.set_f64("x1", geom.bb.x1)?;
                    node_geom.set_f64("y1", geom.bb.y1)?;
                    node_geom.set_f64("ht", geom.ht)?;
                    node_geom.set_f64("lw", geom.lw)?;
                    node_geom.set_f64("rw", geom.rw)?;
                }
                None => {
                    node_geom.set_bool("has", false)?;
                    node_geom.set_f64("x0", 0.0)?;
                    node_geom.set_f64("y0", 0.0)?;
                    node_geom.set_f64("x1", 0.0)?;
                    node_geom.set_f64("y1", 0.0)?;
                    node_geom.set_f64("ht", 0.0)?;
                    node_geom.set_f64("lw", 0.0)?;
                    node_geom.set_f64("rw", 0.0)?;
                }
            }
            node_geom.end_row()?;
        }

        let mut rect_meta = ChunkBuilder::new(ChunkKind::Layout, RECORD_RECT_META_COLUMNS);
        let mut rect_boxes = ChunkBuilder::new(ChunkKind::Layout, BOX_COLUMNS);
        let mut box_rows = 0u32;
        for rects in &state.record_rects {
            rect_meta.begin_row()?;
            match rects {
                Some(list) => {
                    rect_meta.set_bool("has", true)?;
                    rect_meta.set_u32("box_start", box_rows)?;
                    rect_meta.set_u32("box_count", list.len() as u32)?;
                    rect_meta.end_row()?;
                    for bb in list {
                        rect_boxes.begin_row()?;
                        rect_boxes.set_f64("x0", bb.x0)?;
                        rect_boxes.set_f64("y0", bb.y0)?;
                        rect_boxes.set_f64("x1", bb.x1)?;
                        rect_boxes.set_f64("y1", bb.y1)?;
                        rect_boxes.end_row()?;
                        box_rows += 1;
                    }
                }
                None => {
                    rect_meta.set_bool("has", false)?;
                    rect_meta.set_u32("box_start", box_rows)?;
                    rect_meta.set_u32("box_count", 0)?;
                    rect_meta.end_row()?;
                }
            }
        }

        let mut polygon_meta = ChunkBuilder::new(ChunkKind::Layout, POLYGON_META_COLUMNS);
        let mut polygon_verts = ChunkBuilder::new(ChunkKind::Layout, STATE_POINT_COLUMNS);
        let mut vertex_rows = 0u32;
        for polygon in &state.polygon {
            polygon_meta.begin_row()?;
            match polygon {
                Some(poly) => {
                    polygon_meta.set_bool("has", true)?;
                    polygon_meta.set_u32("vertex_start", vertex_rows)?;
                    polygon_meta.set_u32("vertex_count", poly.vertices.len() as u32)?;
                    polygon_meta.set_u32("sides", poly.sides as u32)?;
                    polygon_meta.set_f64("width", poly.width)?;
                    polygon_meta.set_f64("height", poly.height)?;
                    polygon_meta.end_row()?;
                    for p in &poly.vertices {
                        polygon_verts.begin_row()?;
                        polygon_verts.set_f64("x", p.x)?;
                        polygon_verts.set_f64("y", p.y)?;
                        polygon_verts.end_row()?;
                        vertex_rows += 1;
                    }
                }
                None => {
                    polygon_meta.set_bool("has", false)?;
                    polygon_meta.set_u32("vertex_start", vertex_rows)?;
                    polygon_meta.set_u32("vertex_count", 0)?;
                    polygon_meta.set_u32("sides", 0)?;
                    polygon_meta.set_f64("width", 0.0)?;
                    polygon_meta.set_f64("height", 0.0)?;
                    polygon_meta.end_row()?;
                }
            }
        }

        let mut path_meta = ChunkBuilder::new(ChunkKind::Layout, CLUSTER_PATH_META_COLUMNS);
        let mut path_indices = ChunkBuilder::new(ChunkKind::Layout, INDEX_COLUMNS);
        let mut index_rows = 0u32;
        for path in &state.cluster_paths {
            path_meta.begin_row()?;
            path_meta.set_u32("start", index_rows)?;
            path_meta.set_u32("count", path.len() as u32)?;
            path_meta.end_row()?;
            for value in path {
                path_indices.begin_row()?;
                path_indices.set_u32("value", *value as u32)?;
                path_indices.end_row()?;
                index_rows += 1;
            }
        }

        let chunks = vec![
            meta.finish()?,
            pos_attr.finish()?,
            encode_points(&state.pos)?,
            splines_meta,
            splines_bezier,
            splines_points,
            user_meta,
            user_bezier,
            user_points,
            encode_points(&state.edge_label_pos)?,
            encode_bools(&state.edge_label_set)?,
            encode_bools(&state.head_label_set)?,
            encode_bools(&state.tail_label_set)?,
            encode_points(&state.head_label_pos)?,
            encode_points(&state.tail_label_pos)?,
            encode_points(&state.node_xlabel_pos)?,
            encode_points(&state.edge_xlabel_pos)?,
            clusters.finish()?,
            node_geom.finish()?,
            rect_meta.finish()?,
            rect_boxes.finish()?,
            polygon_meta.finish()?,
            polygon_verts.finish()?,
            path_meta.finish()?,
            path_indices.finish()?,
            encode_bools(&state.clust_node)?,
            encode_bools(&state.clust_compound)?,
            encode_channels(&state.node_channel)?,
            encode_channels(&state.edge_channel)?,
            encode_channels(&state.node_label_channel)?,
            encode_channels(&state.edge_label_channel)?,
            encode_channels(&state.cluster_label_channels)?,
            encode_anchors(&state.node_label_anchor)?,
            encode_anchors(&state.node_xlabel_anchor)?,
            encode_anchors(&state.edge_label_anchor)?,
            encode_anchors(&state.edge_xlabel_anchor)?,
            encode_anchors(&state.head_label_anchor)?,
            encode_anchors(&state.tail_label_anchor)?,
            encode_anchors(&state.cluster_label_anchors)?,
        ];
        if chunks.len() != CHUNK_COUNT {
            return Err(LayoutChunkError::UnexpectedChunkCount {
                expected: CHUNK_COUNT,
                actual: chunks.len(),
            });
        }
        for chunk in &chunks {
            if chunk.kind() != ChunkKind::Layout {
                return Err(LayoutChunkError::BadMagic);
            }
        }
        Ok(LayoutStateChunk { chunks })
    }

    pub fn from_chunks(chunks: Vec<Chunk>) -> Result<LayoutStateChunk, LayoutChunkError> {
        if chunks.len() != CHUNK_COUNT {
            return Err(LayoutChunkError::UnexpectedChunkCount {
                expected: CHUNK_COUNT,
                actual: chunks.len(),
            });
        }
        for chunk in &chunks {
            if chunk.kind() != ChunkKind::Layout {
                return Err(LayoutChunkError::BadMagic);
            }
        }
        let state = LayoutStateChunk { chunks };
        state.decode()?;
        Ok(state)
    }

    pub fn chunks(&self) -> &[Chunk] {
        &self.chunks
    }

    pub fn byte_len(&self) -> usize {
        self.chunks.iter().map(Chunk::byte_len).sum()
    }

    pub fn equivalent(&self, other: &LayoutStateChunk) -> bool {
        self.chunks.len() == other.chunks.len()
            && self
                .chunks
                .iter()
                .zip(&other.chunks)
                .all(|(a, b)| a.as_bytes() == b.as_bytes())
    }

    /// Borrow a row-oriented view over this validated chunk without decoding
    /// the whole layout state into owned vectors.
    pub fn view(&self) -> LayoutStateView<'_> {
        LayoutStateView { chunks: &self.chunks }
    }

    pub fn decode(&self) -> Result<LayoutStateData, LayoutChunkError> {
        if self.chunks.len() != CHUNK_COUNT {
            return Err(LayoutChunkError::UnexpectedChunkCount {
                expected: CHUNK_COUNT,
                actual: self.chunks.len(),
            });
        }
        let meta = &self.chunks[0];
        if meta.records() != 1 {
            return Err(LayoutChunkError::BadGeometry);
        }
        let mut pos_attr = Vec::with_capacity(self.chunks[1].records() as usize);
        for row in 0..self.chunks[1].records() {
            if self.chunks[1].bool_at("has", row)? {
                pos_attr.push(Some([
                    self.chunks[1].f64_at("x", row)?,
                    self.chunks[1].f64_at("y", row)?,
                ]));
            } else {
                pos_attr.push(None);
            }
        }
        let splines = decode_splines(&self.chunks[3], &self.chunks[4], &self.chunks[5])?;
        let user_splines = decode_splines(&self.chunks[6], &self.chunks[7], &self.chunks[8])?;

        let mut clusters = Vec::with_capacity(self.chunks[17].records() as usize);
        for row in 0..self.chunks[17].records() {
            let c = &self.chunks[17];
            let label_pos = if c.bool_at("has_label_pos", row)? {
                Some(StatePoint::new(
                    c.f64_at("label_x", row)?,
                    c.f64_at("label_y", row)?,
                ))
            } else {
                None
            };
            let label_dimen = if c.bool_at("has_label_dimen", row)? {
                Some(StatePoint::new(
                    c.f64_at("label_w", row)?,
                    c.f64_at("label_h", row)?,
                ))
            } else {
                None
            };
            clusters.push(StateCluster {
                bb: StateBox::new(
                    c.f64_at("x0", row)?,
                    c.f64_at("y0", row)?,
                    c.f64_at("x1", row)?,
                    c.f64_at("y1", row)?,
                ),
                label_pos,
                label_dimen,
            });
        }

        let mut node_geom = Vec::with_capacity(self.chunks[18].records() as usize);
        for row in 0..self.chunks[18].records() {
            let c = &self.chunks[18];
            node_geom.push(if c.bool_at("has", row)? {
                Some(StateNodeGeom {
                    bb: StateBox::new(
                        c.f64_at("x0", row)?,
                        c.f64_at("y0", row)?,
                        c.f64_at("x1", row)?,
                        c.f64_at("y1", row)?,
                    ),
                    ht: c.f64_at("ht", row)?,
                    lw: c.f64_at("lw", row)?,
                    rw: c.f64_at("rw", row)?,
                })
            } else {
                None
            });
        }

        let rect_meta = &self.chunks[19];
        let rect_boxes = &self.chunks[20];
        let mut record_rects = Vec::with_capacity(rect_meta.records() as usize);
        for row in 0..rect_meta.records() {
            if !rect_meta.bool_at("has", row)? {
                record_rects.push(None);
                continue;
            }
            let start = rect_meta.u32_at("box_start", row)?;
            let count = rect_meta.u32_at("box_count", row)?;
            if start as usize + count as usize > rect_boxes.records() as usize {
                return Err(LayoutChunkError::BadGeometry);
            }
            let mut list = Vec::with_capacity(count as usize);
            for brow in start..start + count {
                list.push(StateBox::new(
                    rect_boxes.f64_at("x0", brow)?,
                    rect_boxes.f64_at("y0", brow)?,
                    rect_boxes.f64_at("x1", brow)?,
                    rect_boxes.f64_at("y1", brow)?,
                ));
            }
            record_rects.push(Some(list));
        }

        let poly_meta = &self.chunks[21];
        let poly_verts = &self.chunks[22];
        let mut polygon = Vec::with_capacity(poly_meta.records() as usize);
        for row in 0..poly_meta.records() {
            if !poly_meta.bool_at("has", row)? {
                polygon.push(None);
                continue;
            }
            let start = poly_meta.u32_at("vertex_start", row)?;
            let count = poly_meta.u32_at("vertex_count", row)?;
            if start as usize + count as usize > poly_verts.records() as usize {
                return Err(LayoutChunkError::BadGeometry);
            }
            let mut vertices = Vec::with_capacity(count as usize);
            for prow in start..start + count {
                vertices.push(StatePoint::new(
                    poly_verts.f64_at("x", prow)?,
                    poly_verts.f64_at("y", prow)?,
                ));
            }
            polygon.push(Some(StatePolygon {
                vertices,
                sides: poly_meta.u32_at("sides", row)? as usize,
                width: poly_meta.f64_at("width", row)?,
                height: poly_meta.f64_at("height", row)?,
            }));
        }

        let path_meta = &self.chunks[23];
        let path_indices = &self.chunks[24];
        let mut cluster_paths = Vec::with_capacity(path_meta.records() as usize);
        for row in 0..path_meta.records() {
            let start = path_meta.u32_at("start", row)?;
            let count = path_meta.u32_at("count", row)?;
            if start as usize + count as usize > path_indices.records() as usize {
                return Err(LayoutChunkError::BadGeometry);
            }
            let mut path = Vec::with_capacity(count as usize);
            for irow in start..start + count {
                path.push(path_indices.u32_at("value", irow)? as usize);
            }
            cluster_paths.push(path);
        }

        Ok(LayoutStateData {
            pos_attr,
            pos: decode_points(&self.chunks[2])?,
            ndim: meta.u32_at("ndim", 0)? as usize,
            nop_level: meta.u8_at("nop_level", 0)?,
            splines,
            user_splines,
            geometry_published: meta.bool_at("geometry_published", 0)?,
            edge_label_pos: decode_points(&self.chunks[9])?,
            edge_label_set: decode_bools(&self.chunks[10])?,
            head_label_set: decode_bools(&self.chunks[11])?,
            tail_label_set: decode_bools(&self.chunks[12])?,
            head_label_pos: decode_points(&self.chunks[13])?,
            tail_label_pos: decode_points(&self.chunks[14])?,
            node_xlabel_pos: decode_points(&self.chunks[15])?,
            edge_xlabel_pos: decode_points(&self.chunks[16])?,
            bb: StateBox::new(
                meta.f64_at("bb_x0", 0)?,
                meta.f64_at("bb_y0", 0)?,
                meta.f64_at("bb_x1", 0)?,
                meta.f64_at("bb_y1", 0)?,
            ),
            clusters,
            root_label_pos: if meta.bool_at("has_root_label_pos", 0)? {
                Some(StatePoint::new(
                    meta.f64_at("root_label_x", 0)?,
                    meta.f64_at("root_label_y", 0)?,
                ))
            } else {
                None
            },
            root_label_dimen: if meta.bool_at("has_root_label_dimen", 0)? {
                Some(StatePoint::new(
                    meta.f64_at("root_dimen_w", 0)?,
                    meta.f64_at("root_dimen_h", 0)?,
                ))
            } else {
                None
            },
            cluster_label_side: meta.u8_at("cluster_label_side", 0)?,
            has_labels: meta.u8_at("has_labels", 0)?,
            node_geom,
            record_rects,
            polygon,
            cluster_paths,
            charset: meta.u8_at("charset", 0)?,
            state_gvsplines: meta.bool_at("state_gvsplines", 0)?,
            clust_node: decode_bools(&self.chunks[25])?,
            has_clust_edge: meta.bool_at("has_clust_edge", 0)?,
            clust_compound: decode_bools(&self.chunks[26])?,
            node_channel: decode_channels(&self.chunks[27])?,
            edge_channel: decode_channels(&self.chunks[28])?,
            node_label_channel: decode_channels(&self.chunks[29])?,
            edge_label_channel: decode_channels(&self.chunks[30])?,
            root_label_channel: decode_channel(
                meta.bool_at("has_root_channel", 0)?,
                meta.bool_at("root_channel_has_opacity", 0)?,
                meta.f64_at("root_channel_opacity", 0)?,
                meta.bool_at("root_channel_has_visible", 0)?,
                meta.bool_at("root_channel_visible", 0)?,
            ),
            cluster_label_channels: decode_channels(&self.chunks[31])?,
            node_label_anchor: decode_anchors(&self.chunks[32])?,
            node_xlabel_anchor: decode_anchors(&self.chunks[33])?,
            edge_label_anchor: decode_anchors(&self.chunks[34])?,
            edge_xlabel_anchor: decode_anchors(&self.chunks[35])?,
            head_label_anchor: decode_anchors(&self.chunks[36])?,
            tail_label_anchor: decode_anchors(&self.chunks[37])?,
            root_label_anchor: decode_anchor(
                meta.bool_at("has_root_anchor", 0)?,
                meta.bool_at("root_anchor_has_percent", 0)?,
                meta.f64_at("root_anchor_percent", 0)?,
                meta.bool_at("root_anchor_has_fixed", 0)?,
                meta.f64_at("root_anchor_x", 0)?,
                meta.f64_at("root_anchor_y", 0)?,
            ),
            cluster_label_anchors: decode_anchors(&self.chunks[38])?,
        })
    }
}

/// Row-at-a-time borrowed view over a validated [`LayoutStateChunk`].
#[derive(Clone, Copy)]
pub struct LayoutStateView<'a> {
    chunks: &'a [Chunk],
}

fn view_point(chunk: &Chunk, row: u32) -> Option<StatePoint> {
    if row >= chunk.records() || !chunk.bool_at("has", row).ok()? {
        return None;
    }
    Some(StatePoint::new(
        chunk.f64_at("x", row).ok()?,
        chunk.f64_at("y", row).ok()?,
    ))
}

fn view_bool(chunk: &Chunk, row: u32) -> bool {
    row < chunk.records() && chunk.bool_at("value", row).unwrap_or(false)
}

fn view_channel(chunk: &Chunk, row: u32) -> Option<StateChannel> {
    if row >= chunk.records() || !chunk.bool_at("has", row).ok()? {
        return None;
    }
    let opacity = if chunk.bool_at("has_opacity", row).ok()? {
        Some(chunk.f64_at("opacity", row).ok()?)
    } else {
        None
    };
    let visible = if chunk.bool_at("has_visible", row).ok()? {
        Some(chunk.bool_at("visible", row).ok()?)
    } else {
        None
    };
    Some(StateChannel { opacity, visible })
}

fn view_anchor(chunk: &Chunk, row: u32) -> Option<StateAnchor> {
    if row >= chunk.records() || !chunk.bool_at("has", row).ok()? {
        return None;
    }
    let percent = if chunk.bool_at("has_percent", row).ok()? {
        Some(chunk.f64_at("percent", row).ok()?)
    } else {
        None
    };
    let fixed = if chunk.bool_at("has_fixed", row).ok()? {
        Some(StatePoint::new(
            chunk.f64_at("fixed_x", row).ok()?,
            chunk.f64_at("fixed_y", row).ok()?,
        ))
    } else {
        None
    };
    Some(StateAnchor { percent, fixed })
}

fn view_spline(meta: &Chunk, beziers: &Chunk, points: &Chunk, row: u32) -> Option<StateSpline> {
    if row >= meta.records() || !meta.bool_at("has", row).ok()? {
        return None;
    }
    let start = meta.u32_at("bezier_start", row).ok()?;
    let count = meta.u32_at("bezier_count", row).ok()?;
    if start as usize + count as usize > beziers.records() as usize {
        return None;
    }
    let mut list = Vec::with_capacity(count as usize);
    for brow in start..start + count {
        let pstart = beziers.u32_at("point_start", brow).ok()?;
        let pcount = beziers.u32_at("point_count", brow).ok()?;
        if pstart as usize + pcount as usize > points.records() as usize {
            return None;
        }
        let mut pts = Vec::with_capacity(pcount as usize);
        for prow in pstart..pstart + pcount {
            pts.push(StatePoint::new(
                points.f64_at("x", prow).ok()?,
                points.f64_at("y", prow).ok()?,
            ));
        }
        list.push(StateBezier {
            points: pts,
            sflag: beziers.u32_at("sflag", brow).ok()?,
            eflag: beziers.u32_at("eflag", brow).ok()?,
            sp: StatePoint::new(
                beziers.f64_at("sp_x", brow).ok()?,
                beziers.f64_at("sp_y", brow).ok()?,
            ),
            ep: StatePoint::new(
                beziers.f64_at("ep_x", brow).ok()?,
                beziers.f64_at("ep_y", brow).ok()?,
            ),
        });
    }
    Some(StateSpline {
        bezier: list,
        bb: StateBox::new(
            meta.f64_at("bb_x0", row).ok()?,
            meta.f64_at("bb_y0", row).ok()?,
            meta.f64_at("bb_x1", row).ok()?,
            meta.f64_at("bb_y1", row).ok()?,
        ),
    })
}

impl<'a> LayoutStateView<'a> {
    fn chunk(&self, index: usize) -> &'a Chunk {
        &self.chunks[index]
    }
    fn meta(&self) -> &'a Chunk {
        self.chunk(0)
    }
    pub fn ndim(&self) -> usize {
        self.meta().u32_at("ndim", 0).unwrap_or(0) as usize
    }
    pub fn nop_level(&self) -> u8 {
        self.meta().u8_at("nop_level", 0).unwrap_or(0)
    }
    pub fn geometry_published(&self) -> bool {
        self.meta().bool_at("geometry_published", 0).unwrap_or(false)
    }
    pub fn cluster_label_side(&self) -> u8 {
        self.meta().u8_at("cluster_label_side", 0).unwrap_or(0)
    }
    pub fn has_labels(&self) -> u8 {
        self.meta().u8_at("has_labels", 0).unwrap_or(0)
    }
    pub fn charset(&self) -> u8 {
        self.meta().u8_at("charset", 0).unwrap_or(0)
    }
    pub fn state_gvsplines(&self) -> bool {
        self.meta().bool_at("state_gvsplines", 0).unwrap_or(false)
    }
    pub fn has_clust_edge(&self) -> bool {
        self.meta().bool_at("has_clust_edge", 0).unwrap_or(false)
    }
    pub fn bb(&self) -> StateBox {
        StateBox::new(
            self.meta().f64_at("bb_x0", 0).unwrap_or(0.0),
            self.meta().f64_at("bb_y0", 0).unwrap_or(0.0),
            self.meta().f64_at("bb_x1", 0).unwrap_or(0.0),
            self.meta().f64_at("bb_y1", 0).unwrap_or(0.0),
        )
    }
    pub fn root_label_pos(&self) -> Option<StatePoint> {
        if !self.meta().bool_at("has_root_label_pos", 0).ok()? {
            return None;
        }
        Some(StatePoint::new(
            self.meta().f64_at("root_label_x", 0).ok()?,
            self.meta().f64_at("root_label_y", 0).ok()?,
        ))
    }
    pub fn root_label_dimen(&self) -> Option<StatePoint> {
        if !self.meta().bool_at("has_root_label_dimen", 0).ok()? {
            return None;
        }
        Some(StatePoint::new(
            self.meta().f64_at("root_dimen_w", 0).ok()?,
            self.meta().f64_at("root_dimen_h", 0).ok()?,
        ))
    }
    pub fn root_label_channel(&self) -> Option<StateChannel> {
        let m = self.meta();
        if !m.bool_at("has_root_channel", 0).ok()? {
            return None;
        }
        let opacity = if m.bool_at("root_channel_has_opacity", 0).ok()? {
            Some(m.f64_at("root_channel_opacity", 0).ok()?)
        } else {
            None
        };
        let visible = if m.bool_at("root_channel_has_visible", 0).ok()? {
            Some(m.bool_at("root_channel_visible", 0).ok()?)
        } else {
            None
        };
        Some(StateChannel { opacity, visible })
    }
    pub fn root_label_anchor(&self) -> Option<StateAnchor> {
        let m = self.meta();
        if !m.bool_at("has_root_anchor", 0).ok()? {
            return None;
        }
        let percent = if m.bool_at("root_anchor_has_percent", 0).ok()? {
            Some(m.f64_at("root_anchor_percent", 0).ok()?)
        } else {
            None
        };
        let fixed = if m.bool_at("root_anchor_has_fixed", 0).ok()? {
            Some(StatePoint::new(
                m.f64_at("root_anchor_x", 0).ok()?,
                m.f64_at("root_anchor_y", 0).ok()?,
            ))
        } else {
            None
        };
        Some(StateAnchor { percent, fixed })
    }
    pub fn pos_attr_len(&self) -> usize {
        self.chunk(1).records() as usize
    }
    pub fn pos_attr(&self, row: u32) -> Option<[f64; 2]> {
        let c = self.chunk(1);
        if row >= c.records() || !c.bool_at("has", row).ok()? {
            return None;
        }
        Some([c.f64_at("x", row).ok()?, c.f64_at("y", row).ok()?])
    }
    pub fn pos_len(&self) -> usize {
        self.chunk(2).records() as usize
    }
    pub fn pos(&self, row: u32) -> Option<StatePoint> {
        view_point(self.chunk(2), row)
    }
    pub fn splines_len(&self) -> usize {
        self.chunk(3).records() as usize
    }
    pub fn spline_has(&self, row: u32) -> bool {
        let c = self.chunk(3);
        row < c.records() && c.bool_at("has", row).unwrap_or(false)
    }
    pub fn spline(&self, row: u32) -> Option<StateSpline> {
        view_spline(self.chunk(3), self.chunk(4), self.chunk(5), row)
    }
    pub fn user_splines_len(&self) -> usize {
        self.chunk(6).records() as usize
    }
    pub fn user_spline(&self, row: u32) -> Option<StateSpline> {
        view_spline(self.chunk(6), self.chunk(7), self.chunk(8), row)
    }
    pub fn edge_label_pos_len(&self) -> usize {
        self.chunk(9).records() as usize
    }
    pub fn edge_label_pos(&self, row: u32) -> Option<StatePoint> {
        view_point(self.chunk(9), row)
    }
    pub fn edge_label_set_len(&self) -> usize {
        self.chunk(10).records() as usize
    }
    pub fn edge_label_set(&self, row: u32) -> bool {
        view_bool(self.chunk(10), row)
    }
    pub fn head_label_set_len(&self) -> usize {
        self.chunk(11).records() as usize
    }
    pub fn head_label_set(&self, row: u32) -> bool {
        view_bool(self.chunk(11), row)
    }
    pub fn tail_label_set_len(&self) -> usize {
        self.chunk(12).records() as usize
    }
    pub fn tail_label_set(&self, row: u32) -> bool {
        view_bool(self.chunk(12), row)
    }
    pub fn head_label_pos_len(&self) -> usize {
        self.chunk(13).records() as usize
    }
    pub fn head_label_pos(&self, row: u32) -> Option<StatePoint> {
        view_point(self.chunk(13), row)
    }
    pub fn tail_label_pos_len(&self) -> usize {
        self.chunk(14).records() as usize
    }
    pub fn tail_label_pos(&self, row: u32) -> Option<StatePoint> {
        view_point(self.chunk(14), row)
    }
    pub fn node_xlabel_pos_len(&self) -> usize {
        self.chunk(15).records() as usize
    }
    pub fn node_xlabel_pos(&self, row: u32) -> Option<StatePoint> {
        view_point(self.chunk(15), row)
    }
    pub fn edge_xlabel_pos_len(&self) -> usize {
        self.chunk(16).records() as usize
    }
    pub fn edge_xlabel_pos(&self, row: u32) -> Option<StatePoint> {
        view_point(self.chunk(16), row)
    }
    pub fn clusters_len(&self) -> usize {
        self.chunk(17).records() as usize
    }
    pub fn cluster(&self, row: u32) -> Option<StateCluster> {
        let c = self.chunk(17);
        if row >= c.records() {
            return None;
        }
        let label_pos = if c.bool_at("has_label_pos", row).ok()? {
            Some(StatePoint::new(
                c.f64_at("label_x", row).ok()?,
                c.f64_at("label_y", row).ok()?,
            ))
        } else {
            None
        };
        let label_dimen = if c.bool_at("has_label_dimen", row).ok()? {
            Some(StatePoint::new(
                c.f64_at("label_w", row).ok()?,
                c.f64_at("label_h", row).ok()?,
            ))
        } else {
            None
        };
        Some(StateCluster {
            bb: StateBox::new(
                c.f64_at("x0", row).ok()?,
                c.f64_at("y0", row).ok()?,
                c.f64_at("x1", row).ok()?,
                c.f64_at("y1", row).ok()?,
            ),
            label_pos,
            label_dimen,
        })
    }
    pub fn node_geom_len(&self) -> usize {
        self.chunk(18).records() as usize
    }
    pub fn node_geom(&self, row: u32) -> Option<StateNodeGeom> {
        let c = self.chunk(18);
        if row >= c.records() || !c.bool_at("has", row).ok()? {
            return None;
        }
        Some(StateNodeGeom {
            bb: StateBox::new(
                c.f64_at("x0", row).ok()?,
                c.f64_at("y0", row).ok()?,
                c.f64_at("x1", row).ok()?,
                c.f64_at("y1", row).ok()?,
            ),
            ht: c.f64_at("ht", row).ok()?,
            lw: c.f64_at("lw", row).ok()?,
            rw: c.f64_at("rw", row).ok()?,
        })
    }
    pub fn record_rects_len(&self) -> usize {
        self.chunk(19).records() as usize
    }
    pub fn record_rects(&self, row: u32) -> Option<Vec<StateBox>> {
        let meta = self.chunk(19);
        if row >= meta.records() || !meta.bool_at("has", row).ok()? {
            return None;
        }
        let start = meta.u32_at("box_start", row).ok()?;
        let count = meta.u32_at("box_count", row).ok()?;
        let boxes = self.chunk(20);
        if start as usize + count as usize > boxes.records() as usize {
            return None;
        }
        let mut out = Vec::with_capacity(count as usize);
        for brow in start..start + count {
            out.push(StateBox::new(
                boxes.f64_at("x0", brow).ok()?,
                boxes.f64_at("y0", brow).ok()?,
                boxes.f64_at("x1", brow).ok()?,
                boxes.f64_at("y1", brow).ok()?,
            ));
        }
        Some(out)
    }
    pub fn polygon_len(&self) -> usize {
        self.chunk(21).records() as usize
    }
    pub fn polygon(&self, row: u32) -> Option<StatePolygon> {
        let meta = self.chunk(21);
        if row >= meta.records() || !meta.bool_at("has", row).ok()? {
            return None;
        }
        let start = meta.u32_at("vertex_start", row).ok()?;
        let count = meta.u32_at("vertex_count", row).ok()?;
        let verts = self.chunk(22);
        if start as usize + count as usize > verts.records() as usize {
            return None;
        }
        let mut vertices = Vec::with_capacity(count as usize);
        for prow in start..start + count {
            vertices.push(StatePoint::new(
                verts.f64_at("x", prow).ok()?,
                verts.f64_at("y", prow).ok()?,
            ));
        }
        Some(StatePolygon {
            vertices,
            sides: meta.u32_at("sides", row).ok()? as usize,
            width: meta.f64_at("width", row).ok()?,
            height: meta.f64_at("height", row).ok()?,
        })
    }
    pub fn cluster_paths_len(&self) -> usize {
        self.chunk(23).records() as usize
    }
    pub fn cluster_path(&self, row: u32) -> Vec<usize> {
        let meta = self.chunk(23);
        if row >= meta.records() {
            return Vec::new();
        }
        let (Ok(start), Ok(count)) = (
            meta.u32_at("start", row),
            meta.u32_at("count", row),
        ) else {
            return Vec::new();
        };
        let indices = self.chunk(24);
        if start as usize + count as usize > indices.records() as usize {
            return Vec::new();
        }
        let mut path = Vec::with_capacity(count as usize);
        for irow in start..start + count {
            path.push(indices.u32_at("value", irow).unwrap_or(0) as usize);
        }
        path
    }
    pub fn clust_node_len(&self) -> usize {
        self.chunk(25).records() as usize
    }
    pub fn clust_node(&self, row: u32) -> bool {
        view_bool(self.chunk(25), row)
    }
    pub fn clust_compound_len(&self) -> usize {
        self.chunk(26).records() as usize
    }
    pub fn clust_compound(&self, row: u32) -> bool {
        view_bool(self.chunk(26), row)
    }
    pub fn node_channel(&self, row: u32) -> Option<StateChannel> {
        view_channel(self.chunk(27), row)
    }
    pub fn edge_channel(&self, row: u32) -> Option<StateChannel> {
        view_channel(self.chunk(28), row)
    }
    pub fn node_label_channel(&self, row: u32) -> Option<StateChannel> {
        view_channel(self.chunk(29), row)
    }
    pub fn edge_label_channel(&self, row: u32) -> Option<StateChannel> {
        view_channel(self.chunk(30), row)
    }
    pub fn cluster_label_channels(&self, row: u32) -> Option<StateChannel> {
        view_channel(self.chunk(31), row)
    }
    pub fn node_label_anchor(&self, row: u32) -> Option<StateAnchor> {
        view_anchor(self.chunk(32), row)
    }
    pub fn node_xlabel_anchor(&self, row: u32) -> Option<StateAnchor> {
        view_anchor(self.chunk(33), row)
    }
    pub fn edge_label_anchor(&self, row: u32) -> Option<StateAnchor> {
        view_anchor(self.chunk(34), row)
    }
    pub fn edge_xlabel_anchor(&self, row: u32) -> Option<StateAnchor> {
        view_anchor(self.chunk(35), row)
    }
    pub fn head_label_anchor(&self, row: u32) -> Option<StateAnchor> {
        view_anchor(self.chunk(36), row)
    }
    pub fn tail_label_anchor(&self, row: u32) -> Option<StateAnchor> {
        view_anchor(self.chunk(37), row)
    }
    pub fn cluster_label_anchors(&self, row: u32) -> Option<StateAnchor> {
        view_anchor(self.chunk(38), row)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> LayoutStateData {
        LayoutStateData {
            pos_attr: vec![Some([1.0, 2.0]), None],
            pos: vec![Some(StatePoint::new(3.0, 4.0)), None],
            ndim: 2,
            nop_level: 1,
            splines: vec![
                Some(StateSpline {
                    bezier: vec![StateBezier {
                        points: vec![StatePoint::new(0.0, 0.0), StatePoint::new(5.0, 5.0)],
                        sflag: 1,
                        eflag: 2,
                        sp: StatePoint::new(0.0, 0.0),
                        ep: StatePoint::new(5.0, 5.0),
                    }],
                    bb: StateBox::new(0.0, 0.0, 5.0, 5.0),
                }),
                None,
            ],
            user_splines: vec![None, Some(StateSpline::default())],
            geometry_published: true,
            edge_label_pos: vec![Some(StatePoint::new(1.5, 2.5))],
            edge_label_set: vec![true],
            head_label_set: vec![false],
            tail_label_set: vec![true, false],
            head_label_pos: vec![None],
            tail_label_pos: vec![Some(StatePoint::new(7.0, 8.0))],
            node_xlabel_pos: vec![Some(StatePoint::new(9.0, 10.0))],
            edge_xlabel_pos: vec![None],
            bb: StateBox::new(-1.0, -2.0, 3.0, 4.0),
            clusters: vec![StateCluster {
                bb: StateBox::new(1.0, 2.0, 3.0, 4.0),
                label_pos: Some(StatePoint::new(2.0, 3.0)),
                label_dimen: None,
            }],
            root_label_pos: Some(StatePoint::new(1.0, 1.0)),
            root_label_dimen: None,
            cluster_label_side: 2,
            has_labels: 3,
            node_geom: vec![
                Some(StateNodeGeom {
                    bb: StateBox::new(0.0, 0.0, 10.0, 20.0),
                    ht: 10.0,
                    lw: 5.0,
                    rw: 5.0,
                }),
                None,
            ],
            record_rects: vec![Some(vec![StateBox::new(0.0, 0.0, 1.0, 1.0)]), None],
            polygon: vec![
                Some(StatePolygon {
                    vertices: vec![StatePoint::new(0.0, 0.0), StatePoint::new(1.0, 0.0)],
                    sides: 4,
                    width: 2.0,
                    height: 3.0,
                }),
                None,
            ],
            cluster_paths: vec![vec![], vec![0, 1]],
            charset: 1,
            state_gvsplines: true,
            clust_node: vec![true, false],
            has_clust_edge: true,
            clust_compound: vec![false, true],
            node_channel: vec![
                Some(StateChannel {
                    opacity: Some(0.5),
                    visible: Some(false),
                }),
                None,
            ],
            edge_channel: vec![Some(StateChannel {
                opacity: None,
                visible: Some(true),
            })],
            node_label_channel: vec![None],
            edge_label_channel: vec![Some(StateChannel {
                opacity: Some(1.0),
                visible: None,
            })],
            root_label_channel: Some(StateChannel {
                opacity: Some(0.25),
                visible: Some(true),
            }),
            cluster_label_channels: vec![None, Some(StateChannel::default())],
            node_label_anchor: vec![Some(StateAnchor {
                percent: Some(0.5),
                fixed: None,
            })],
            node_xlabel_anchor: vec![None],
            edge_label_anchor: vec![Some(StateAnchor {
                percent: Some(0.25),
                fixed: Some(StatePoint::new(11.0, 12.0)),
            })],
            edge_xlabel_anchor: vec![None],
            head_label_anchor: vec![None],
            tail_label_anchor: vec![Some(StateAnchor {
                percent: None,
                fixed: Some(StatePoint::new(13.0, 14.0)),
            })],
            root_label_anchor: Some(StateAnchor {
                percent: Some(0.75),
                fixed: None,
            }),
            cluster_label_anchors: vec![None],
        }
    }

    #[test]
    fn layout_state_chunks_round_trip_exact_fields() {
        let state = sample();
        let chunk = LayoutStateChunk::encode(&state).unwrap();
        assert_eq!(chunk.chunks().len(), CHUNK_COUNT);
        let decoded = chunk.decode().unwrap();
        assert_eq!(decoded, state);
        let rebuilt = LayoutStateChunk::from_chunks(chunk.chunks().to_vec()).unwrap();
        assert!(rebuilt.equivalent(&chunk));
        let again = LayoutStateChunk::encode(&decoded).unwrap();
        assert!(again.equivalent(&chunk));
        assert!(chunk.byte_len() > 0);
    }

    #[test]
    fn layout_state_chunks_reject_malformed_shapes() {
        assert!(matches!(
            LayoutStateChunk::from_chunks(vec![]),
            Err(LayoutChunkError::UnexpectedChunkCount { .. })
        ));
        let chunk = LayoutStateChunk::encode(&LayoutStateData::default()).unwrap();
        let mut chunks = chunk.chunks().to_vec();
        chunks.pop();
        assert!(matches!(
            LayoutStateChunk::from_chunks(chunks),
            Err(LayoutChunkError::UnexpectedChunkCount { .. })
        ));
        let mut chunks = chunk.chunks().to_vec();
        chunks[3] = Chunk::from_bytes(
            ChunkBuilder::new(ChunkKind::Document, BOOL_COLUMNS)
                .finish()
                .unwrap()
                .as_bytes()
                .to_vec(),
        )
        .unwrap();
        assert!(matches!(
            LayoutStateChunk::from_chunks(chunks),
            Err(LayoutChunkError::BadMagic)
        ));
    }
}
