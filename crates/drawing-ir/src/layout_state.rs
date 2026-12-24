//! Typed column storage for the full layout working state (T-030).
//!
//! The neutral [`crate::layout_bridge::LayoutResult`] carries the portable
//! geometry shared by every engine; Graphviz-compatible layouts additionally
//! publish render channels, label anchors, record rectangles, polygons and
//! working coordinates.  Those fields are stored here as first-class
//! fixed-column chunks (one column per layout field) so the pipeline can
//! reconstruct an exact layout without an encoded metadata blob.

use crate::ir::{Cell, Chunk, ChunkBuilder, ChunkError, ChunkKind, ColumnSpec, ColumnType};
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
        let (has, x, y) = match value {
            Some(p) => (true, p.x, p.y),
            None => (false, 0.0, 0.0),
        };
        b.push_row(&[Cell::Bool(has), Cell::F64(x), Cell::F64(y)])?;
    }
    b.finish()
}

fn row_point(chunk: &Chunk, row: u32) -> Result<Option<StatePoint>, LayoutChunkError> {
    if row >= chunk.records() {
        return Err(LayoutChunkError::BadGeometry);
    }
    if !chunk.bool_at("has", row)? {
        return Ok(None);
    }
    Ok(Some(StatePoint::new(
        chunk.f64_at("x", row)?,
        chunk.f64_at("y", row)?,
    )))
}

fn decode_points(chunk: &Chunk) -> Result<Vec<Option<StatePoint>>, LayoutChunkError> {
    (0..chunk.records())
        .map(|row| row_point(chunk, row))
        .collect()
}

fn encode_bools(values: &[bool]) -> Result<Chunk, ChunkError> {
    let mut b = ChunkBuilder::new(ChunkKind::Layout, BOOL_COLUMNS);
    for value in values {
        b.push_row(&[Cell::Bool(*value)])?;
    }
    b.finish()
}

fn row_bool(chunk: &Chunk, row: u32) -> Result<bool, LayoutChunkError> {
    if row >= chunk.records() {
        return Err(LayoutChunkError::BadGeometry);
    }
    Ok(chunk.bool_at("value", row)?)
}

fn decode_bools(chunk: &Chunk) -> Result<Vec<bool>, LayoutChunkError> {
    (0..chunk.records())
        .map(|row| row_bool(chunk, row))
        .collect()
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
                    beziers.push_row(&[
                        Cell::U32(point_rows),
                        Cell::U32(bezier.points.len() as u32),
                        Cell::U32(bezier.sflag),
                        Cell::U32(bezier.eflag),
                        Cell::F64(bezier.sp.x),
                        Cell::F64(bezier.sp.y),
                        Cell::F64(bezier.ep.x),
                        Cell::F64(bezier.ep.y),
                    ])?;
                    bezier_rows += 1;
                    for point in &bezier.points {
                        points.push_row(&[Cell::F64(point.x), Cell::F64(point.y)])?;
                        point_rows += 1;
                    }
                }
                meta.push_row(&[
                    Cell::Bool(true),
                    Cell::U32(start),
                    Cell::U32(bezier_rows - start),
                    Cell::F64(spline.bb.x0),
                    Cell::F64(spline.bb.y0),
                    Cell::F64(spline.bb.x1),
                    Cell::F64(spline.bb.y1),
                ])?;
            }
            None => {
                meta.push_row(&[
                    Cell::Bool(false),
                    Cell::U32(bezier_rows),
                    Cell::U32(0),
                    Cell::F64(0.0),
                    Cell::F64(0.0),
                    Cell::F64(0.0),
                    Cell::F64(0.0),
                ])?;
            }
        }
    }
    Ok((meta.finish()?, beziers.finish()?, points.finish()?))
}

fn row_spline(
    meta: &Chunk,
    beziers: &Chunk,
    points: &Chunk,
    row: u32,
) -> Result<Option<StateSpline>, LayoutChunkError> {
    if row >= meta.records() {
        return Err(LayoutChunkError::BadGeometry);
    }
    if !meta.bool_at("has", row)? {
        return Ok(None);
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
    Ok(Some(StateSpline {
        bezier: list,
        bb: StateBox::new(
            meta.f64_at("bb_x0", row)?,
            meta.f64_at("bb_y0", row)?,
            meta.f64_at("bb_x1", row)?,
            meta.f64_at("bb_y1", row)?,
        ),
    }))
}

fn decode_splines(
    meta: &Chunk,
    beziers: &Chunk,
    points: &Chunk,
) -> Result<Vec<Option<StateSpline>>, LayoutChunkError> {
    (0..meta.records())
        .map(|row| row_spline(meta, beziers, points, row))
        .collect()
}

fn channel_cells(value: Option<StateChannel>) -> [Cell; 5] {
    match value {
        Some(channel) => [
            Cell::Bool(true),
            Cell::Bool(channel.opacity.is_some()),
            Cell::F64(channel.opacity.unwrap_or(0.0)),
            Cell::Bool(channel.visible.is_some()),
            Cell::Bool(channel.visible.unwrap_or(false)),
        ],
        None => [
            Cell::Bool(false),
            Cell::Bool(false),
            Cell::F64(0.0),
            Cell::Bool(false),
            Cell::Bool(false),
        ],
    }
}

fn encode_channels(values: &[Option<StateChannel>]) -> Result<Chunk, ChunkError> {
    let mut b = ChunkBuilder::new(ChunkKind::Layout, CHANNEL_COLUMNS);
    for value in values {
        b.push_row(&channel_cells(*value))?;
    }
    b.finish()
}

fn row_channel(chunk: &Chunk, row: u32) -> Result<Option<StateChannel>, LayoutChunkError> {
    if row >= chunk.records() {
        return Err(LayoutChunkError::BadGeometry);
    }
    if !chunk.bool_at("has", row)? {
        return Ok(None);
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
    Ok(Some(StateChannel { opacity, visible }))
}

fn decode_channels(chunk: &Chunk) -> Result<Vec<Option<StateChannel>>, LayoutChunkError> {
    (0..chunk.records())
        .map(|row| row_channel(chunk, row))
        .collect()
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

fn anchor_cells(value: Option<StateAnchor>) -> [Cell; 6] {
    match value {
        Some(anchor) => [
            Cell::Bool(true),
            Cell::Bool(anchor.percent.is_some()),
            Cell::F64(anchor.percent.unwrap_or(0.0)),
            Cell::Bool(anchor.fixed.is_some()),
            Cell::F64(anchor.fixed.map(|p| p.x).unwrap_or(0.0)),
            Cell::F64(anchor.fixed.map(|p| p.y).unwrap_or(0.0)),
        ],
        None => [
            Cell::Bool(false),
            Cell::Bool(false),
            Cell::F64(0.0),
            Cell::Bool(false),
            Cell::F64(0.0),
            Cell::F64(0.0),
        ],
    }
}

fn encode_anchors(values: &[Option<StateAnchor>]) -> Result<Chunk, ChunkError> {
    let mut b = ChunkBuilder::new(ChunkKind::Layout, ANCHOR_COLUMNS);
    for value in values {
        b.push_row(&anchor_cells(*value))?;
    }
    b.finish()
}

fn row_anchor(chunk: &Chunk, row: u32) -> Result<Option<StateAnchor>, LayoutChunkError> {
    if row >= chunk.records() {
        return Err(LayoutChunkError::BadGeometry);
    }
    if !chunk.bool_at("has", row)? {
        return Ok(None);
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
    Ok(Some(StateAnchor { percent, fixed }))
}

fn decode_anchors(chunk: &Chunk) -> Result<Vec<Option<StateAnchor>>, LayoutChunkError> {
    (0..chunk.records())
        .map(|row| row_anchor(chunk, row))
        .collect()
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

#[inline(never)]
fn encode_meta(state: &LayoutStateData) -> Result<Chunk, ChunkError> {
    let mut meta = ChunkBuilder::new(ChunkKind::Layout, META_COLUMNS);
    let mut cells = Vec::with_capacity(META_COLUMNS.len());
    let (has_root_pos, root_pos_x, root_pos_y) = match state.root_label_pos {
        Some(p) => (true, p.x, p.y),
        None => (false, 0.0, 0.0),
    };
    let (has_root_dimen, root_dimen_w, root_dimen_h) = match state.root_label_dimen {
        Some(p) => (true, p.x, p.y),
        None => (false, 0.0, 0.0),
    };
    cells.extend_from_slice(&[
        Cell::U32(state.ndim as u32),
        Cell::U8(state.nop_level),
        Cell::Bool(state.geometry_published),
        Cell::U8(state.cluster_label_side),
        Cell::U8(state.has_labels),
        Cell::U8(state.charset),
        Cell::Bool(state.state_gvsplines),
        Cell::Bool(state.has_clust_edge),
        Cell::F64(state.bb.x0),
        Cell::F64(state.bb.y0),
        Cell::F64(state.bb.x1),
        Cell::F64(state.bb.y1),
        Cell::Bool(has_root_pos),
        Cell::F64(root_pos_x),
        Cell::F64(root_pos_y),
        Cell::Bool(has_root_dimen),
        Cell::F64(root_dimen_w),
        Cell::F64(root_dimen_h),
    ]);
    cells.extend_from_slice(&channel_cells(state.root_label_channel));
    cells.extend_from_slice(&anchor_cells(state.root_label_anchor));
    meta.push_row(&cells)?;
    meta.finish()
}

#[inline(never)]
fn encode_pos_attr(state: &LayoutStateData) -> Result<Chunk, ChunkError> {
    let mut pos_attr = ChunkBuilder::new(ChunkKind::Layout, POS_ATTR_COLUMNS);
    for value in &state.pos_attr {
        let (has, x, y) = match value {
            Some(p) => (true, p[0], p[1]),
            None => (false, 0.0, 0.0),
        };
        pos_attr.push_row(&[Cell::Bool(has), Cell::F64(x), Cell::F64(y)])?;
    }
    pos_attr.finish()
}

#[inline(never)]
fn encode_clusters(state: &LayoutStateData) -> Result<Chunk, ChunkError> {
    let mut clusters = ChunkBuilder::new(ChunkKind::Layout, CLUSTER_COLUMNS);
    for cluster in &state.clusters {
        let (has_pos, lx, ly) = match cluster.label_pos {
            Some(p) => (true, p.x, p.y),
            None => (false, 0.0, 0.0),
        };
        let (has_dimen, lw, lh) = match cluster.label_dimen {
            Some(p) => (true, p.x, p.y),
            None => (false, 0.0, 0.0),
        };
        clusters.push_row(&[
            Cell::F64(cluster.bb.x0),
            Cell::F64(cluster.bb.y0),
            Cell::F64(cluster.bb.x1),
            Cell::F64(cluster.bb.y1),
            Cell::Bool(has_pos),
            Cell::F64(lx),
            Cell::F64(ly),
            Cell::Bool(has_dimen),
            Cell::F64(lw),
            Cell::F64(lh),
        ])?;
    }
    clusters.finish()
}

#[inline(never)]
fn encode_node_geom(state: &LayoutStateData) -> Result<Chunk, ChunkError> {
    let mut node_geom = ChunkBuilder::new(ChunkKind::Layout, NODE_GEOM_COLUMNS);
    for geom in &state.node_geom {
        let (has, x0, y0, x1, y1, ht, lw, rw) = match geom {
            Some(geom) => (
                true, geom.bb.x0, geom.bb.y0, geom.bb.x1, geom.bb.y1, geom.ht, geom.lw, geom.rw,
            ),
            None => (false, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
        };
        node_geom.push_row(&[
            Cell::Bool(has),
            Cell::F64(x0),
            Cell::F64(y0),
            Cell::F64(x1),
            Cell::F64(y1),
            Cell::F64(ht),
            Cell::F64(lw),
            Cell::F64(rw),
        ])?;
    }
    node_geom.finish()
}

#[inline(never)]
fn encode_record_rects(state: &LayoutStateData) -> Result<(Chunk, Chunk), ChunkError> {
    let mut meta = ChunkBuilder::new(ChunkKind::Layout, RECORD_RECT_META_COLUMNS);
    let mut boxes = ChunkBuilder::new(ChunkKind::Layout, BOX_COLUMNS);
    let mut box_rows = 0u32;
    for rects in &state.record_rects {
        match rects {
            Some(list) => {
                meta.push_row(&[
                    Cell::Bool(true),
                    Cell::U32(box_rows),
                    Cell::U32(list.len() as u32),
                ])?;
                for bb in list {
                    boxes.push_row(&[
                        Cell::F64(bb.x0),
                        Cell::F64(bb.y0),
                        Cell::F64(bb.x1),
                        Cell::F64(bb.y1),
                    ])?;
                    box_rows += 1;
                }
            }
            None => {
                meta.push_row(&[Cell::Bool(false), Cell::U32(box_rows), Cell::U32(0)])?;
            }
        }
    }
    Ok((meta.finish()?, boxes.finish()?))
}

#[inline(never)]
fn encode_polygons(state: &LayoutStateData) -> Result<(Chunk, Chunk), ChunkError> {
    let mut meta = ChunkBuilder::new(ChunkKind::Layout, POLYGON_META_COLUMNS);
    let mut verts = ChunkBuilder::new(ChunkKind::Layout, STATE_POINT_COLUMNS);
    let mut vertex_rows = 0u32;
    for polygon in &state.polygon {
        match polygon {
            Some(poly) => {
                meta.push_row(&[
                    Cell::Bool(true),
                    Cell::U32(vertex_rows),
                    Cell::U32(poly.vertices.len() as u32),
                    Cell::U32(poly.sides as u32),
                    Cell::F64(poly.width),
                    Cell::F64(poly.height),
                ])?;
                for p in &poly.vertices {
                    verts.push_row(&[Cell::F64(p.x), Cell::F64(p.y)])?;
                    vertex_rows += 1;
                }
            }
            None => {
                meta.push_row(&[
                    Cell::Bool(false),
                    Cell::U32(vertex_rows),
                    Cell::U32(0),
                    Cell::U32(0),
                    Cell::F64(0.0),
                    Cell::F64(0.0),
                ])?;
            }
        }
    }
    Ok((meta.finish()?, verts.finish()?))
}

#[inline(never)]
fn encode_cluster_paths(state: &LayoutStateData) -> Result<(Chunk, Chunk), ChunkError> {
    let mut meta = ChunkBuilder::new(ChunkKind::Layout, CLUSTER_PATH_META_COLUMNS);
    let mut indices = ChunkBuilder::new(ChunkKind::Layout, INDEX_COLUMNS);
    let mut index_rows = 0u32;
    for path in &state.cluster_paths {
        meta.push_row(&[Cell::U32(index_rows), Cell::U32(path.len() as u32)])?;
        for value in path {
            indices.push_row(&[Cell::U32(*value as u32)])?;
            index_rows += 1;
        }
    }
    Ok((meta.finish()?, indices.finish()?))
}


#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LayoutStateMeta {
    pub ndim: usize,
    pub nop_level: u8,
    pub geometry_published: bool,
    pub cluster_label_side: u8,
    pub has_labels: u8,
    pub charset: u8,
    pub state_gvsplines: bool,
    pub has_clust_edge: bool,
    pub bb: StateBox,
    pub root_label_pos: Option<StatePoint>,
    pub root_label_dimen: Option<StatePoint>,
    pub root_label_channel: Option<StateChannel>,
    pub root_label_anchor: Option<StateAnchor>,
}

pub struct LayoutSplineSink<'a> {
    beziers: &'a mut ChunkBuilder,
    points: &'a mut ChunkBuilder,
    bezier_rows: &'a mut u32,
    point_rows: &'a mut u32,
}

impl LayoutSplineSink<'_> {
    pub fn bezier(
        &mut self,
        points: &[(f64, f64)],
        sflag: u32,
        eflag: u32,
        sp: (f64, f64),
        ep: (f64, f64),
    ) -> Result<(), LayoutChunkError> {
        self.beziers.push_row(&[
            Cell::U32(*self.point_rows),
            Cell::U32(points.len() as u32),
            Cell::U32(sflag),
            Cell::U32(eflag),
            Cell::F64(sp.0),
            Cell::F64(sp.1),
            Cell::F64(ep.0),
            Cell::F64(ep.1),
        ])?;
        *self.bezier_rows += 1;
        for &(x, y) in points {
            self.points.push_row(&[Cell::F64(x), Cell::F64(y)])?;
            *self.point_rows += 1;
        }
        Ok(())
    }
}

pub struct LayoutBoxSink<'a> {
    boxes: &'a mut ChunkBuilder,
    rows: &'a mut u32,
}

impl LayoutBoxSink<'_> {
    pub fn rect(
        &mut self,
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
    ) -> Result<(), LayoutChunkError> {
        self.boxes.push_row(&[
            Cell::F64(x0),
            Cell::F64(y0),
            Cell::F64(x1),
            Cell::F64(y1),
        ])?;
        *self.rows += 1;
        Ok(())
    }
}

pub struct LayoutPolygonSink<'a> {
    vertices: &'a mut ChunkBuilder,
    rows: &'a mut u32,
}

impl LayoutPolygonSink<'_> {
    pub fn vertex(&mut self, x: f64, y: f64) -> Result<(), LayoutChunkError> {
        self.vertices
            .push_row(&[Cell::F64(x), Cell::F64(y)])?;
        *self.rows += 1;
        Ok(())
    }
}

pub struct LayoutStateBuilder {
    meta: ChunkBuilder,
    meta_set: bool,
    pos_attr: ChunkBuilder,
    pos: ChunkBuilder,
    splines_meta: ChunkBuilder,
    splines_bezier: ChunkBuilder,
    splines_points: ChunkBuilder,
    user_splines_meta: ChunkBuilder,
    user_splines_bezier: ChunkBuilder,
    user_splines_points: ChunkBuilder,
    edge_label_pos: ChunkBuilder,
    edge_label_set: ChunkBuilder,
    head_label_set: ChunkBuilder,
    tail_label_set: ChunkBuilder,
    head_label_pos: ChunkBuilder,
    tail_label_pos: ChunkBuilder,
    node_xlabel_pos: ChunkBuilder,
    edge_xlabel_pos: ChunkBuilder,
    clusters: ChunkBuilder,
    node_geom: ChunkBuilder,
    record_rect_meta: ChunkBuilder,
    record_boxes: ChunkBuilder,
    polygon_meta: ChunkBuilder,
    polygon_vertices: ChunkBuilder,
    cluster_path_meta: ChunkBuilder,
    cluster_path_indices: ChunkBuilder,
    clust_node: ChunkBuilder,
    clust_compound: ChunkBuilder,
    node_channel: ChunkBuilder,
    edge_channel: ChunkBuilder,
    node_label_channel: ChunkBuilder,
    edge_label_channel: ChunkBuilder,
    cluster_label_channels: ChunkBuilder,
    node_label_anchor: ChunkBuilder,
    node_xlabel_anchor: ChunkBuilder,
    edge_label_anchor: ChunkBuilder,
    edge_xlabel_anchor: ChunkBuilder,
    head_label_anchor: ChunkBuilder,
    tail_label_anchor: ChunkBuilder,
    cluster_label_anchor: ChunkBuilder,
    spline_bezier_rows: u32,
    spline_point_rows: u32,
    user_bezier_rows: u32,
    user_point_rows: u32,
    box_rows: u32,
    vertex_rows: u32,
    index_rows: u32,
}

impl Default for LayoutStateBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl LayoutStateBuilder {
    pub fn new() -> LayoutStateBuilder {
        let layout = || ChunkBuilder::new(ChunkKind::Layout, POINT_COLUMNS);
        LayoutStateBuilder {
            meta: ChunkBuilder::new(ChunkKind::Layout, META_COLUMNS),
            meta_set: false,
            pos_attr: ChunkBuilder::new(ChunkKind::Layout, POS_ATTR_COLUMNS),
            pos: layout(),
            splines_meta: ChunkBuilder::new(ChunkKind::Layout, SPLINE_META_COLUMNS),
            splines_bezier: ChunkBuilder::new(ChunkKind::Layout, BEZIER_COLUMNS),
            splines_points: ChunkBuilder::new(ChunkKind::Layout, STATE_POINT_COLUMNS),
            user_splines_meta: ChunkBuilder::new(ChunkKind::Layout, SPLINE_META_COLUMNS),
            user_splines_bezier: ChunkBuilder::new(ChunkKind::Layout, BEZIER_COLUMNS),
            user_splines_points: ChunkBuilder::new(ChunkKind::Layout, STATE_POINT_COLUMNS),
            edge_label_pos: layout(),
            edge_label_set: ChunkBuilder::new(ChunkKind::Layout, BOOL_COLUMNS),
            head_label_set: ChunkBuilder::new(ChunkKind::Layout, BOOL_COLUMNS),
            tail_label_set: ChunkBuilder::new(ChunkKind::Layout, BOOL_COLUMNS),
            head_label_pos: layout(),
            tail_label_pos: layout(),
            node_xlabel_pos: layout(),
            edge_xlabel_pos: layout(),
            clusters: ChunkBuilder::new(ChunkKind::Layout, CLUSTER_COLUMNS),
            node_geom: ChunkBuilder::new(ChunkKind::Layout, NODE_GEOM_COLUMNS),
            record_rect_meta: ChunkBuilder::new(ChunkKind::Layout, RECORD_RECT_META_COLUMNS),
            record_boxes: ChunkBuilder::new(ChunkKind::Layout, BOX_COLUMNS),
            polygon_meta: ChunkBuilder::new(ChunkKind::Layout, POLYGON_META_COLUMNS),
            polygon_vertices: ChunkBuilder::new(ChunkKind::Layout, STATE_POINT_COLUMNS),
            cluster_path_meta: ChunkBuilder::new(ChunkKind::Layout, CLUSTER_PATH_META_COLUMNS),
            cluster_path_indices: ChunkBuilder::new(ChunkKind::Layout, INDEX_COLUMNS),
            clust_node: ChunkBuilder::new(ChunkKind::Layout, BOOL_COLUMNS),
            clust_compound: ChunkBuilder::new(ChunkKind::Layout, BOOL_COLUMNS),
            node_channel: ChunkBuilder::new(ChunkKind::Layout, CHANNEL_COLUMNS),
            edge_channel: ChunkBuilder::new(ChunkKind::Layout, CHANNEL_COLUMNS),
            node_label_channel: ChunkBuilder::new(ChunkKind::Layout, CHANNEL_COLUMNS),
            edge_label_channel: ChunkBuilder::new(ChunkKind::Layout, CHANNEL_COLUMNS),
            cluster_label_channels: ChunkBuilder::new(ChunkKind::Layout, CHANNEL_COLUMNS),
            node_label_anchor: ChunkBuilder::new(ChunkKind::Layout, ANCHOR_COLUMNS),
            node_xlabel_anchor: ChunkBuilder::new(ChunkKind::Layout, ANCHOR_COLUMNS),
            edge_label_anchor: ChunkBuilder::new(ChunkKind::Layout, ANCHOR_COLUMNS),
            edge_xlabel_anchor: ChunkBuilder::new(ChunkKind::Layout, ANCHOR_COLUMNS),
            head_label_anchor: ChunkBuilder::new(ChunkKind::Layout, ANCHOR_COLUMNS),
            tail_label_anchor: ChunkBuilder::new(ChunkKind::Layout, ANCHOR_COLUMNS),
            cluster_label_anchor: ChunkBuilder::new(ChunkKind::Layout, ANCHOR_COLUMNS),
            spline_bezier_rows: 0,
            spline_point_rows: 0,
            user_bezier_rows: 0,
            user_point_rows: 0,
            box_rows: 0,
            vertex_rows: 0,
            index_rows: 0,
        }
    }

    pub fn set_meta(&mut self, meta: &LayoutStateMeta) -> Result<(), LayoutChunkError> {
        let (has_root_pos, root_pos_x, root_pos_y) = match meta.root_label_pos {
            Some(p) => (true, p.x, p.y),
            None => (false, 0.0, 0.0),
        };
        let (has_root_dimen, root_dimen_w, root_dimen_h) = match meta.root_label_dimen {
            Some(p) => (true, p.x, p.y),
            None => (false, 0.0, 0.0),
        };
        let mut cells = Vec::with_capacity(META_COLUMNS.len());
        cells.extend_from_slice(&[
            Cell::U32(meta.ndim as u32),
            Cell::U8(meta.nop_level),
            Cell::Bool(meta.geometry_published),
            Cell::U8(meta.cluster_label_side),
            Cell::U8(meta.has_labels),
            Cell::U8(meta.charset),
            Cell::Bool(meta.state_gvsplines),
            Cell::Bool(meta.has_clust_edge),
            Cell::F64(meta.bb.x0),
            Cell::F64(meta.bb.y0),
            Cell::F64(meta.bb.x1),
            Cell::F64(meta.bb.y1),
            Cell::Bool(has_root_pos),
            Cell::F64(root_pos_x),
            Cell::F64(root_pos_y),
            Cell::Bool(has_root_dimen),
            Cell::F64(root_dimen_w),
            Cell::F64(root_dimen_h),
        ]);
        cells.extend_from_slice(&channel_cells(meta.root_label_channel));
        cells.extend_from_slice(&anchor_cells(meta.root_label_anchor));
        self.meta.push_row(&cells)?;
        self.meta_set = true;
        Ok(())
    }

    pub fn push_pos_attr(&mut self, value: Option<[f64; 2]>) -> Result<(), LayoutChunkError> {
        let (has, x, y) = match value {
            Some(p) => (true, p[0], p[1]),
            None => (false, 0.0, 0.0),
        };
        self.pos_attr
            .push_row(&[Cell::Bool(has), Cell::F64(x), Cell::F64(y)])?;
        Ok(())
    }

    pub fn push_pos(&mut self, value: Option<StatePoint>) -> Result<(), LayoutChunkError> {
        push_optional_state_point(&mut self.pos, value)
    }

    pub fn push_spline<F>(
        &mut self,
        present: bool,
        bb: StateBox,
        fill: F,
    ) -> Result<(), LayoutChunkError>
    where
        F: FnOnce(&mut LayoutSplineSink<'_>) -> Result<(), LayoutChunkError>,
    {
        let start = self.spline_bezier_rows;
        if present {
            let mut sink = LayoutSplineSink {
                beziers: &mut self.splines_bezier,
                points: &mut self.splines_points,
                bezier_rows: &mut self.spline_bezier_rows,
                point_rows: &mut self.spline_point_rows,
            };
            fill(&mut sink)?;
        }
        if present {
            let count = self.spline_bezier_rows - start;
            self.splines_meta.push_row(&[
                Cell::Bool(true),
                Cell::U32(start),
                Cell::U32(count),
                Cell::F64(bb.x0),
                Cell::F64(bb.y0),
                Cell::F64(bb.x1),
                Cell::F64(bb.y1),
            ])?;
        } else {
            self.splines_meta.push_row(&[
                Cell::Bool(false),
                Cell::U32(start),
                Cell::U32(0),
                Cell::F64(0.0),
                Cell::F64(0.0),
                Cell::F64(0.0),
                Cell::F64(0.0),
            ])?;
        }
        Ok(())
    }

    pub fn push_user_spline<F>(
        &mut self,
        present: bool,
        bb: StateBox,
        fill: F,
    ) -> Result<(), LayoutChunkError>
    where
        F: FnOnce(&mut LayoutSplineSink<'_>) -> Result<(), LayoutChunkError>,
    {
        let start = self.user_bezier_rows;
        if present {
            let mut sink = LayoutSplineSink {
                beziers: &mut self.user_splines_bezier,
                points: &mut self.user_splines_points,
                bezier_rows: &mut self.user_bezier_rows,
                point_rows: &mut self.user_point_rows,
            };
            fill(&mut sink)?;
        }
        if present {
            let count = self.user_bezier_rows - start;
            self.user_splines_meta.push_row(&[
                Cell::Bool(true),
                Cell::U32(start),
                Cell::U32(count),
                Cell::F64(bb.x0),
                Cell::F64(bb.y0),
                Cell::F64(bb.x1),
                Cell::F64(bb.y1),
            ])?;
        } else {
            self.user_splines_meta.push_row(&[
                Cell::Bool(false),
                Cell::U32(start),
                Cell::U32(0),
                Cell::F64(0.0),
                Cell::F64(0.0),
                Cell::F64(0.0),
                Cell::F64(0.0),
            ])?;
        }
        Ok(())
    }

    pub fn push_edge_label_pos(&mut self, value: Option<StatePoint>) -> Result<(), LayoutChunkError> {
        push_optional_state_point(&mut self.edge_label_pos, value)
    }
    pub fn push_edge_label_set(&mut self, value: bool) -> Result<(), LayoutChunkError> {
        self.edge_label_set.push_row(&[Cell::Bool(value)])?;
        Ok(())
    }
    pub fn push_head_label_set(&mut self, value: bool) -> Result<(), LayoutChunkError> {
        self.head_label_set.push_row(&[Cell::Bool(value)])?;
        Ok(())
    }
    pub fn push_tail_label_set(&mut self, value: bool) -> Result<(), LayoutChunkError> {
        self.tail_label_set.push_row(&[Cell::Bool(value)])?;
        Ok(())
    }
    pub fn push_head_label_pos(&mut self, value: Option<StatePoint>) -> Result<(), LayoutChunkError> {
        push_optional_state_point(&mut self.head_label_pos, value)
    }
    pub fn push_tail_label_pos(&mut self, value: Option<StatePoint>) -> Result<(), LayoutChunkError> {
        push_optional_state_point(&mut self.tail_label_pos, value)
    }
    pub fn push_node_xlabel_pos(&mut self, value: Option<StatePoint>) -> Result<(), LayoutChunkError> {
        push_optional_state_point(&mut self.node_xlabel_pos, value)
    }
    pub fn push_edge_xlabel_pos(&mut self, value: Option<StatePoint>) -> Result<(), LayoutChunkError> {
        push_optional_state_point(&mut self.edge_xlabel_pos, value)
    }

    pub fn push_cluster(&mut self, cluster: &StateCluster) -> Result<(), LayoutChunkError> {
        let (has_pos, lx, ly) = match cluster.label_pos {
            Some(p) => (true, p.x, p.y),
            None => (false, 0.0, 0.0),
        };
        let (has_dimen, lw, lh) = match cluster.label_dimen {
            Some(p) => (true, p.x, p.y),
            None => (false, 0.0, 0.0),
        };
        self.clusters.push_row(&[
            Cell::F64(cluster.bb.x0),
            Cell::F64(cluster.bb.y0),
            Cell::F64(cluster.bb.x1),
            Cell::F64(cluster.bb.y1),
            Cell::Bool(has_pos),
            Cell::F64(lx),
            Cell::F64(ly),
            Cell::Bool(has_dimen),
            Cell::F64(lw),
            Cell::F64(lh),
        ])?;
        Ok(())
    }

    pub fn push_node_geom(&mut self, geom: Option<StateNodeGeom>) -> Result<(), LayoutChunkError> {
        let (has, x0, y0, x1, y1, ht, lw, rw) = match geom {
            Some(geom) => (
                true, geom.bb.x0, geom.bb.y0, geom.bb.x1, geom.bb.y1, geom.ht, geom.lw, geom.rw,
            ),
            None => (false, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
        };
        self.node_geom.push_row(&[
            Cell::Bool(has),
            Cell::F64(x0),
            Cell::F64(y0),
            Cell::F64(x1),
            Cell::F64(y1),
            Cell::F64(ht),
            Cell::F64(lw),
            Cell::F64(rw),
        ])?;
        Ok(())
    }

    pub fn push_record_rects<F>(
        &mut self,
        present: bool,
        fill: F,
    ) -> Result<(), LayoutChunkError>
    where
        F: FnOnce(&mut LayoutBoxSink<'_>) -> Result<(), LayoutChunkError>,
    {
        let start = self.box_rows;
        if present {
            let mut sink = LayoutBoxSink {
                boxes: &mut self.record_boxes,
                rows: &mut self.box_rows,
            };
            fill(&mut sink)?;
        }
        let count = self.box_rows - start;
        self.record_rect_meta.push_row(&[
            Cell::Bool(present),
            Cell::U32(start),
            Cell::U32(count),
        ])?;
        Ok(())
    }

    pub fn push_polygon<F>(
        &mut self,
        present: bool,
        sides: u32,
        width: f64,
        height: f64,
        fill: F,
    ) -> Result<(), LayoutChunkError>
    where
        F: FnOnce(&mut LayoutPolygonSink<'_>) -> Result<(), LayoutChunkError>,
    {
        let start = self.vertex_rows;
        if present {
            let mut sink = LayoutPolygonSink {
                vertices: &mut self.polygon_vertices,
                rows: &mut self.vertex_rows,
            };
            fill(&mut sink)?;
        }
        let count = self.vertex_rows - start;
        if present {
            self.polygon_meta.push_row(&[
                Cell::Bool(true),
                Cell::U32(start),
                Cell::U32(count),
                Cell::U32(sides),
                Cell::F64(width),
                Cell::F64(height),
            ])?;
        } else {
            self.polygon_meta.push_row(&[
                Cell::Bool(false),
                Cell::U32(start),
                Cell::U32(0),
                Cell::U32(0),
                Cell::F64(0.0),
                Cell::F64(0.0),
            ])?;
        }
        Ok(())
    }

    pub fn push_cluster_path(&mut self, path: &[usize]) -> Result<(), LayoutChunkError> {
        let start = self.index_rows;
        for value in path {
            self.cluster_path_indices
                .push_row(&[Cell::U32(*value as u32)])?;
            self.index_rows += 1;
        }
        self.cluster_path_meta.push_row(&[
            Cell::U32(start),
            Cell::U32(path.len() as u32),
        ])?;
        Ok(())
    }

    pub fn push_clust_node(&mut self, value: bool) -> Result<(), LayoutChunkError> {
        self.clust_node.push_row(&[Cell::Bool(value)])?;
        Ok(())
    }
    pub fn push_clust_compound(&mut self, value: bool) -> Result<(), LayoutChunkError> {
        self.clust_compound.push_row(&[Cell::Bool(value)])?;
        Ok(())
    }

    pub fn push_node_channel(&mut self, value: Option<StateChannel>) -> Result<(), LayoutChunkError> {
        self.node_channel.push_row(&channel_cells(value))?;
        Ok(())
    }
    pub fn push_edge_channel(&mut self, value: Option<StateChannel>) -> Result<(), LayoutChunkError> {
        self.edge_channel.push_row(&channel_cells(value))?;
        Ok(())
    }
    pub fn push_node_label_channel(
        &mut self,
        value: Option<StateChannel>,
    ) -> Result<(), LayoutChunkError> {
        self.node_label_channel
            .push_row(&channel_cells(value))?;
        Ok(())
    }
    pub fn push_edge_label_channel(
        &mut self,
        value: Option<StateChannel>,
    ) -> Result<(), LayoutChunkError> {
        self.edge_label_channel
            .push_row(&channel_cells(value))?;
        Ok(())
    }
    pub fn push_cluster_label_channel(
        &mut self,
        value: Option<StateChannel>,
    ) -> Result<(), LayoutChunkError> {
        self.cluster_label_channels
            .push_row(&channel_cells(value))?;
        Ok(())
    }

    pub fn push_node_label_anchor(
        &mut self,
        value: Option<StateAnchor>,
    ) -> Result<(), LayoutChunkError> {
        self.node_label_anchor.push_row(&anchor_cells(value))?;
        Ok(())
    }
    pub fn push_node_xlabel_anchor(
        &mut self,
        value: Option<StateAnchor>,
    ) -> Result<(), LayoutChunkError> {
        self.node_xlabel_anchor.push_row(&anchor_cells(value))?;
        Ok(())
    }
    pub fn push_edge_label_anchor(
        &mut self,
        value: Option<StateAnchor>,
    ) -> Result<(), LayoutChunkError> {
        self.edge_label_anchor.push_row(&anchor_cells(value))?;
        Ok(())
    }
    pub fn push_edge_xlabel_anchor(
        &mut self,
        value: Option<StateAnchor>,
    ) -> Result<(), LayoutChunkError> {
        self.edge_xlabel_anchor.push_row(&anchor_cells(value))?;
        Ok(())
    }
    pub fn push_head_label_anchor(
        &mut self,
        value: Option<StateAnchor>,
    ) -> Result<(), LayoutChunkError> {
        self.head_label_anchor.push_row(&anchor_cells(value))?;
        Ok(())
    }
    pub fn push_tail_label_anchor(
        &mut self,
        value: Option<StateAnchor>,
    ) -> Result<(), LayoutChunkError> {
        self.tail_label_anchor.push_row(&anchor_cells(value))?;
        Ok(())
    }
    pub fn push_cluster_label_anchor(
        &mut self,
        value: Option<StateAnchor>,
    ) -> Result<(), LayoutChunkError> {
        self.cluster_label_anchor.push_row(&anchor_cells(value))?;
        Ok(())
    }

    pub fn finish(self) -> Result<LayoutStateChunk, LayoutChunkError> {
        if !self.meta_set {
            return Err(LayoutChunkError::BadGeometry);
        }
        let chunks = vec![
            self.meta.finish()?,
            self.pos_attr.finish()?,
            self.pos.finish()?,
            self.splines_meta.finish()?,
            self.splines_bezier.finish()?,
            self.splines_points.finish()?,
            self.user_splines_meta.finish()?,
            self.user_splines_bezier.finish()?,
            self.user_splines_points.finish()?,
            self.edge_label_pos.finish()?,
            self.edge_label_set.finish()?,
            self.head_label_set.finish()?,
            self.tail_label_set.finish()?,
            self.head_label_pos.finish()?,
            self.tail_label_pos.finish()?,
            self.node_xlabel_pos.finish()?,
            self.edge_xlabel_pos.finish()?,
            self.clusters.finish()?,
            self.node_geom.finish()?,
            self.record_rect_meta.finish()?,
            self.record_boxes.finish()?,
            self.polygon_meta.finish()?,
            self.polygon_vertices.finish()?,
            self.cluster_path_meta.finish()?,
            self.cluster_path_indices.finish()?,
            self.clust_node.finish()?,
            self.clust_compound.finish()?,
            self.node_channel.finish()?,
            self.edge_channel.finish()?,
            self.node_label_channel.finish()?,
            self.edge_label_channel.finish()?,
            self.cluster_label_channels.finish()?,
            self.node_label_anchor.finish()?,
            self.node_xlabel_anchor.finish()?,
            self.edge_label_anchor.finish()?,
            self.edge_xlabel_anchor.finish()?,
            self.head_label_anchor.finish()?,
            self.tail_label_anchor.finish()?,
            self.cluster_label_anchor.finish()?,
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
}

fn push_optional_state_point(
    builder: &mut ChunkBuilder,
    value: Option<StatePoint>,
) -> Result<(), LayoutChunkError> {
    let (has, x, y) = match value {
        Some(p) => (true, p.x, p.y),
        None => (false, 0.0, 0.0),
    };
    builder.push_row(&[Cell::Bool(has), Cell::F64(x), Cell::F64(y)])?;
    Ok(())
}


enum EncodedChunks {
    One(Chunk),
    Two(Chunk, Chunk),
    Three(Chunk, Chunk, Chunk),
}

impl EncodedChunks {
    fn push_into(self, out: &mut Vec<Chunk>) {
        match self {
            EncodedChunks::One(a) => out.push(a),
            EncodedChunks::Two(a, b) => {
                out.push(a);
                out.push(b);
            }
            EncodedChunks::Three(a, b, c) => {
                out.push(a);
                out.push(b);
                out.push(c);
            }
        }
    }
}

impl LayoutStateChunk {
    pub fn encode(state: &LayoutStateData) -> Result<LayoutStateChunk, LayoutChunkError> {
        Self::encode_with_threads(state, None)
    }

    fn encode_with_threads(
        state: &LayoutStateData,
        threads: Option<usize>,
    ) -> Result<LayoutStateChunk, LayoutChunkError> {
        type Job = fn(&LayoutStateData) -> Result<EncodedChunks, ChunkError>;
        let jobs: [Job; 32] = [
            |s| Ok(EncodedChunks::One(encode_meta(s)?)),
            |s| Ok(EncodedChunks::One(encode_pos_attr(s)?)),
            |s| Ok(EncodedChunks::One(encode_points(&s.pos)?)),
            |s| {
                let (a, b, c) = encode_splines(&s.splines)?;
                Ok(EncodedChunks::Three(a, b, c))
            },
            |s| {
                let (a, b, c) = encode_splines(&s.user_splines)?;
                Ok(EncodedChunks::Three(a, b, c))
            },
            |s| Ok(EncodedChunks::One(encode_points(&s.edge_label_pos)?)),
            |s| Ok(EncodedChunks::One(encode_bools(&s.edge_label_set)?)),
            |s| Ok(EncodedChunks::One(encode_bools(&s.head_label_set)?)),
            |s| Ok(EncodedChunks::One(encode_bools(&s.tail_label_set)?)),
            |s| Ok(EncodedChunks::One(encode_points(&s.head_label_pos)?)),
            |s| Ok(EncodedChunks::One(encode_points(&s.tail_label_pos)?)),
            |s| Ok(EncodedChunks::One(encode_points(&s.node_xlabel_pos)?)),
            |s| Ok(EncodedChunks::One(encode_points(&s.edge_xlabel_pos)?)),
            |s| Ok(EncodedChunks::One(encode_clusters(s)?)),
            |s| Ok(EncodedChunks::One(encode_node_geom(s)?)),
            |s| {
                let (a, b) = encode_record_rects(s)?;
                Ok(EncodedChunks::Two(a, b))
            },
            |s| {
                let (a, b) = encode_polygons(s)?;
                Ok(EncodedChunks::Two(a, b))
            },
            |s| {
                let (a, b) = encode_cluster_paths(s)?;
                Ok(EncodedChunks::Two(a, b))
            },
            |s| Ok(EncodedChunks::One(encode_bools(&s.clust_node)?)),
            |s| Ok(EncodedChunks::One(encode_bools(&s.clust_compound)?)),
            |s| Ok(EncodedChunks::One(encode_channels(&s.node_channel)?)),
            |s| Ok(EncodedChunks::One(encode_channels(&s.edge_channel)?)),
            |s| Ok(EncodedChunks::One(encode_channels(&s.node_label_channel)?)),
            |s| Ok(EncodedChunks::One(encode_channels(&s.edge_label_channel)?)),
            |s| {
                Ok(EncodedChunks::One(encode_channels(
                    &s.cluster_label_channels,
                )?))
            },
            |s| Ok(EncodedChunks::One(encode_anchors(&s.node_label_anchor)?)),
            |s| Ok(EncodedChunks::One(encode_anchors(&s.node_xlabel_anchor)?)),
            |s| Ok(EncodedChunks::One(encode_anchors(&s.edge_label_anchor)?)),
            |s| Ok(EncodedChunks::One(encode_anchors(&s.edge_xlabel_anchor)?)),
            |s| Ok(EncodedChunks::One(encode_anchors(&s.head_label_anchor)?)),
            |s| Ok(EncodedChunks::One(encode_anchors(&s.tail_label_anchor)?)),
            |s| {
                Ok(EncodedChunks::One(encode_anchors(
                    &s.cluster_label_anchors,
                )?))
            },
        ];
        let mut chunks = Vec::with_capacity(CHUNK_COUNT);
        #[cfg(all(feature = "datapar", not(target_family = "wasm")))]
        {
            let results = match threads {
                Some(threads) => {
                    crate::datapar::par_map_exact_with_threads(&jobs, threads, |_, job| job(state))
                }
                None => crate::datapar::par_map_exact(&jobs, |_, job| job(state)),
            };
            for result in results {
                result?.push_into(&mut chunks);
            }
        }
        #[cfg(not(all(feature = "datapar", not(target_family = "wasm"))))]
        {
            let _ = threads;
            for job in jobs {
                job(state)?.push_into(&mut chunks);
            }
        }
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
        LayoutStateView {
            chunks: &self.chunks,
        }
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
        let pos_attr = (0..self.chunks[1].records())
            .map(|row| row_pos_attr(&self.chunks[1], row))
            .collect::<Result<Vec<_>, _>>()?;
        let splines = decode_splines(&self.chunks[3], &self.chunks[4], &self.chunks[5])?;
        let user_splines = decode_splines(&self.chunks[6], &self.chunks[7], &self.chunks[8])?;

        let clusters = (0..self.chunks[17].records())
            .map(|row| row_cluster(&self.chunks[17], row))
            .collect::<Result<Vec<_>, _>>()?;

        let node_geom = (0..self.chunks[18].records())
            .map(|row| row_node_geom(&self.chunks[18], row))
            .collect::<Result<Vec<_>, _>>()?;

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
        let cluster_paths = (0..path_meta.records())
            .map(|row| row_cluster_path(path_meta, path_indices, row))
            .collect::<Result<Vec<_>, _>>()?;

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

fn row_pos_attr(chunk: &Chunk, row: u32) -> Result<Option<[f64; 2]>, LayoutChunkError> {
    if row >= chunk.records() {
        return Err(LayoutChunkError::BadGeometry);
    }
    if !chunk.bool_at("has", row)? {
        return Ok(None);
    }
    Ok(Some([chunk.f64_at("x", row)?, chunk.f64_at("y", row)?]))
}

fn row_cluster(chunk: &Chunk, row: u32) -> Result<StateCluster, LayoutChunkError> {
    if row >= chunk.records() {
        return Err(LayoutChunkError::BadGeometry);
    }
    let label_pos = if chunk.bool_at("has_label_pos", row)? {
        Some(StatePoint::new(
            chunk.f64_at("label_x", row)?,
            chunk.f64_at("label_y", row)?,
        ))
    } else {
        None
    };
    let label_dimen = if chunk.bool_at("has_label_dimen", row)? {
        Some(StatePoint::new(
            chunk.f64_at("label_w", row)?,
            chunk.f64_at("label_h", row)?,
        ))
    } else {
        None
    };
    Ok(StateCluster {
        bb: StateBox::new(
            chunk.f64_at("x0", row)?,
            chunk.f64_at("y0", row)?,
            chunk.f64_at("x1", row)?,
            chunk.f64_at("y1", row)?,
        ),
        label_pos,
        label_dimen,
    })
}

fn row_node_geom(chunk: &Chunk, row: u32) -> Result<Option<StateNodeGeom>, LayoutChunkError> {
    if row >= chunk.records() {
        return Err(LayoutChunkError::BadGeometry);
    }
    if !chunk.bool_at("has", row)? {
        return Ok(None);
    }
    Ok(Some(StateNodeGeom {
        bb: StateBox::new(
            chunk.f64_at("x0", row)?,
            chunk.f64_at("y0", row)?,
            chunk.f64_at("x1", row)?,
            chunk.f64_at("y1", row)?,
        ),
        ht: chunk.f64_at("ht", row)?,
        lw: chunk.f64_at("lw", row)?,
        rw: chunk.f64_at("rw", row)?,
    }))
}

fn row_cluster_path(
    meta: &Chunk,
    indices: &Chunk,
    row: u32,
) -> Result<Vec<usize>, LayoutChunkError> {
    if row >= meta.records() {
        return Err(LayoutChunkError::BadGeometry);
    }
    let start = meta.u32_at("start", row)?;
    let count = meta.u32_at("count", row)?;
    if start as usize + count as usize > indices.records() as usize {
        return Err(LayoutChunkError::BadGeometry);
    }
    let mut path = Vec::with_capacity(count as usize);
    for irow in start..start + count {
        path.push(indices.u32_at("value", irow)? as usize);
    }
    Ok(path)
}

#[inline(never)]
fn view_point(chunk: &Chunk, row: u32) -> Option<StatePoint> {
    row_point(chunk, row).ok().flatten()
}

#[inline(never)]
fn view_bool(chunk: &Chunk, row: u32) -> bool {
    row_bool(chunk, row).unwrap_or(false)
}

#[inline(never)]
fn view_channel(chunk: &Chunk, row: u32) -> Option<StateChannel> {
    row_channel(chunk, row).ok().flatten()
}

#[inline(never)]
fn view_anchor(chunk: &Chunk, row: u32) -> Option<StateAnchor> {
    row_anchor(chunk, row).ok().flatten()
}

#[inline(never)]
fn view_spline(meta: &Chunk, beziers: &Chunk, points: &Chunk, row: u32) -> Option<StateSpline> {
    row_spline(meta, beziers, points, row).ok().flatten()
}

impl<'a> LayoutStateView<'a> {
    #[inline(never)]
    fn chunk(&self, index: usize) -> &'a Chunk {
        &self.chunks[index]
    }
    #[inline(never)]
    fn meta(&self) -> &'a Chunk {
        self.chunk(0)
    }
    pub fn nop_level(&self) -> u8 {
        self.meta().u8_at("nop_level", 0).unwrap_or(0)
    }
    pub fn geometry_published(&self) -> bool {
        self.meta()
            .bool_at("geometry_published", 0)
            .unwrap_or(false)
    }
    pub fn ndim(&self) -> usize {
        self.meta().u32_at("ndim", 0).unwrap_or(0) as usize
    }
    pub fn charset(&self) -> u8 {
        self.meta().u8_at("charset", 0).unwrap_or(0)
    }
    pub fn cluster_label_side(&self) -> u8 {
        self.meta().u8_at("cluster_label_side", 0).unwrap_or(0)
    }
    pub fn has_labels(&self) -> u8 {
        self.meta().u8_at("has_labels", 0).unwrap_or(0)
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
    pub fn pos_attr(&self, row: u32) -> Option<[f64; 2]> {
        row_pos_attr(self.chunk(1), row).ok().flatten()
    }
    pub fn pos(&self, row: u32) -> Option<StatePoint> {
        view_point(self.chunk(2), row)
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
    pub fn edge_label_pos(&self, row: u32) -> Option<StatePoint> {
        view_point(self.chunk(9), row)
    }
    pub fn edge_label_set(&self, row: u32) -> bool {
        view_bool(self.chunk(10), row)
    }
    pub fn head_label_set(&self, row: u32) -> bool {
        view_bool(self.chunk(11), row)
    }
    pub fn tail_label_set(&self, row: u32) -> bool {
        view_bool(self.chunk(12), row)
    }
    pub fn head_label_pos(&self, row: u32) -> Option<StatePoint> {
        view_point(self.chunk(13), row)
    }
    pub fn tail_label_pos(&self, row: u32) -> Option<StatePoint> {
        view_point(self.chunk(14), row)
    }
    pub fn node_xlabel_pos(&self, row: u32) -> Option<StatePoint> {
        view_point(self.chunk(15), row)
    }
    pub fn edge_xlabel_pos(&self, row: u32) -> Option<StatePoint> {
        view_point(self.chunk(16), row)
    }
    pub fn clusters_len(&self) -> usize {
        self.chunk(17).records() as usize
    }
    pub fn cluster(&self, row: u32) -> Option<StateCluster> {
        row_cluster(self.chunk(17), row).ok()
    }
    pub fn node_geom(&self, row: u32) -> Option<StateNodeGeom> {
        row_node_geom(self.chunk(18), row).ok().flatten()
    }
    pub fn record_rects(&self, row: u32) -> Option<Vec<StateBox>> {
        let meta = self.chunk(19);
        let boxes = self.chunk(20);
        if row >= meta.records() || !meta.bool_at("has", row).ok()? {
            return None;
        }
        let start = meta.u32_at("box_start", row).ok()?;
        let count = meta.u32_at("box_count", row).ok()?;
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
    pub fn polygon(&self, row: u32) -> Option<StatePolygon> {
        let meta = self.chunk(21);
        let verts = self.chunk(22);
        if row >= meta.records() || !meta.bool_at("has", row).ok()? {
            return None;
        }
        let start = meta.u32_at("vertex_start", row).ok()?;
        let count = meta.u32_at("vertex_count", row).ok()?;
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
    pub fn clust_node(&self, row: u32) -> bool {
        view_bool(self.chunk(25), row)
    }
    pub fn clust_compound(&self, row: u32) -> bool {
        view_bool(self.chunk(26), row)
    }
    pub fn cluster_paths_len(&self) -> usize {
        self.chunk(23).records() as usize
    }
    pub fn cluster_path(&self, row: u32) -> Vec<usize> {
        row_cluster_path(self.chunk(23), self.chunk(24), row).unwrap_or_default()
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
    fn layout_state_chunk_encoding_is_identical_at_1_2_4_threads() {
        let state = sample();
        let reference = LayoutStateChunk::encode_with_threads(&state, Some(1)).unwrap();
        assert_eq!(reference.decode().unwrap(), state);
        for threads in [2usize, 4] {
            let parallel = LayoutStateChunk::encode_with_threads(&state, Some(threads)).unwrap();
            assert!(
                parallel.equivalent(&reference),
                "thread count {threads} changed layout state chunk bytes"
            );
        }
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
