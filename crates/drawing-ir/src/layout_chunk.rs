//! Deterministic chunk encoding of a [`LayoutResult`] (T-093, GOAL.md D-07).
//!
//! A layout result is captured as a small, fixed-column chunk directory so it
//! can be stored alongside the release's append-only revision log, compared
//! byte-for-byte, and handed back to the continuity layout driver as the
//! previous revision's geometry.  The encoding is round-trip exact for every
//! field of [`LayoutResult`] (including optional labels, routing, ports and
//! cluster paths/sizes) and deterministic: the same result always encodes to
//! the same bytes.
//!
//! Chunk order is part of the format:
//!
//! 0. string index (`start`, `len`)
//! 1. string bytes (`byte`)
//! 2. graph size (`width`, `height`)
//! 3. nodes
//! 4. node ports
//! 5. edges
//! 6. edge points
//! 7. clusters

use crate::ir::{Chunk, ChunkBuilder, ChunkError, ChunkKind, ChunkRef, ColumnSpec, ColumnType};
use crate::layout_problem::{
    LayoutPort, LayoutResult, LayoutSize, PlacedCluster, PlacedEdge, PlacedNode, Point, SplineKind,
};
use std::collections::BTreeMap;
use std::fmt;

const NO_STRING: u32 = u32::MAX;
const CHUNK_COUNT: usize = 8;

const STRING_INDEX_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("start", ColumnType::U32),
    ColumnSpec::new("len", ColumnType::U32),
];
const BYTE_COLUMNS: &[ColumnSpec] = &[ColumnSpec::new("byte", ColumnType::U8)];
const GRAPH_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("width", ColumnType::F64),
    ColumnSpec::new("height", ColumnType::F64),
];
const NODE_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("id", ColumnType::U32),
    ColumnSpec::new("x", ColumnType::F64),
    ColumnSpec::new("y", ColumnType::F64),
    ColumnSpec::new("width", ColumnType::F64),
    ColumnSpec::new("height", ColumnType::F64),
    ColumnSpec::new("has_xlabel", ColumnType::Bool),
    ColumnSpec::new("xlabel_x", ColumnType::F64),
    ColumnSpec::new("xlabel_y", ColumnType::F64),
    ColumnSpec::new("port_start", ColumnType::U32),
    ColumnSpec::new("port_count", ColumnType::U32),
];
const PORT_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("name", ColumnType::U32),
    ColumnSpec::new("has_compass", ColumnType::Bool),
    ColumnSpec::new("compass", ColumnType::U32),
];
const EDGE_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("id", ColumnType::U32),
    ColumnSpec::new("point_start", ColumnType::U32),
    ColumnSpec::new("point_count", ColumnType::U32),
    ColumnSpec::new("has_label", ColumnType::Bool),
    ColumnSpec::new("label_x", ColumnType::F64),
    ColumnSpec::new("label_y", ColumnType::F64),
    ColumnSpec::new("has_head_label", ColumnType::Bool),
    ColumnSpec::new("head_x", ColumnType::F64),
    ColumnSpec::new("head_y", ColumnType::F64),
    ColumnSpec::new("has_tail_label", ColumnType::Bool),
    ColumnSpec::new("tail_x", ColumnType::F64),
    ColumnSpec::new("tail_y", ColumnType::F64),
    ColumnSpec::new("has_xlabel", ColumnType::Bool),
    ColumnSpec::new("xlabel_x", ColumnType::F64),
    ColumnSpec::new("xlabel_y", ColumnType::F64),
    ColumnSpec::new("routing", ColumnType::U8),
    ColumnSpec::new("source_port", ColumnType::U32),
    ColumnSpec::new("target_port", ColumnType::U32),
];
const POINT_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("x", ColumnType::F64),
    ColumnSpec::new("y", ColumnType::F64),
];
const CLUSTER_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("id", ColumnType::U32),
    ColumnSpec::new("has_path", ColumnType::Bool),
    ColumnSpec::new("path", ColumnType::U32),
    ColumnSpec::new("x", ColumnType::F64),
    ColumnSpec::new("y", ColumnType::F64),
    ColumnSpec::new("width", ColumnType::F64),
    ColumnSpec::new("height", ColumnType::F64),
    ColumnSpec::new("has_label", ColumnType::Bool),
    ColumnSpec::new("label_x", ColumnType::F64),
    ColumnSpec::new("label_y", ColumnType::F64),
    ColumnSpec::new("has_label_size", ColumnType::Bool),
    ColumnSpec::new("label_width", ColumnType::F64),
    ColumnSpec::new("label_height", ColumnType::F64),
];

/// Errors from encoding/decoding a layout chunk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayoutChunkError {
    Chunk(ChunkError),
    MissingChunk,
    UnexpectedChunkCount { expected: usize, actual: usize },
    BadMagic,
    BadString(u32),
    NonUtf8String,
    InvalidSplineKind(u8),
    BadGeometry,
}

impl fmt::Display for LayoutChunkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LayoutChunkError::Chunk(err) => write!(f, "chunk error: {err}"),
            LayoutChunkError::MissingChunk => write!(f, "layout chunk is missing"),
            LayoutChunkError::UnexpectedChunkCount { expected, actual } => {
                write!(f, "expected {expected} layout chunks, got {actual}")
            }
            LayoutChunkError::BadMagic => write!(f, "layout chunk directory magic mismatch"),
            LayoutChunkError::BadString(id) => write!(f, "unknown layout string {id}"),
            LayoutChunkError::NonUtf8String => write!(f, "layout string is not valid UTF-8"),
            LayoutChunkError::InvalidSplineKind(kind) => write!(f, "unknown spline kind {kind}"),
            LayoutChunkError::BadGeometry => write!(f, "layout geometry is malformed"),
        }
    }
}

impl std::error::Error for LayoutChunkError {}

impl From<ChunkError> for LayoutChunkError {
    fn from(value: ChunkError) -> Self {
        LayoutChunkError::Chunk(value)
    }
}

/// A layout result stored as a deterministic chunk directory.
#[derive(Clone, Debug)]
pub struct LayoutChunk {
    chunks: Vec<Chunk>,
}

#[derive(Clone, Copy)]
enum LayoutChunkJob {
    StringIndex,
    StringBytes,
    Graph,
    Nodes,
    Ports,
    Edges,
    Points,
    Clusters,
}

const LAYOUT_CHUNK_JOBS: [LayoutChunkJob; CHUNK_COUNT] = [
    LayoutChunkJob::StringIndex,
    LayoutChunkJob::StringBytes,
    LayoutChunkJob::Graph,
    LayoutChunkJob::Nodes,
    LayoutChunkJob::Ports,
    LayoutChunkJob::Edges,
    LayoutChunkJob::Points,
    LayoutChunkJob::Clusters,
];

fn encode_string_index_chunk(values: &[&str]) -> Result<Chunk, LayoutChunkError> {
    let mut string_index = ChunkBuilder::new(ChunkKind::Extension, STRING_INDEX_COLUMNS);
    let mut byte_offset = 0u32;
    for value in values {
        let len = u32::try_from(value.len()).map_err(|_| LayoutChunkError::BadGeometry)?;
        string_index.begin_row()?;
        string_index.set_u32("start", byte_offset)?;
        string_index.set_u32("len", len)?;
        string_index.end_row()?;
        byte_offset = byte_offset
            .checked_add(len)
            .ok_or(LayoutChunkError::BadGeometry)?;
    }
    Ok(string_index.finish()?)
}

fn encode_string_bytes_chunk(values: &[&str]) -> Result<Chunk, LayoutChunkError> {
    let mut blob = Vec::new();
    for value in values {
        blob.extend_from_slice(value.as_bytes());
    }
    let mut string_bytes = ChunkBuilder::new(ChunkKind::Extension, BYTE_COLUMNS);
    string_bytes.append_u8_rows("byte", &blob)?;
    Ok(string_bytes.finish()?)
}

fn encode_graph_chunk(result: &LayoutResult) -> Result<Chunk, LayoutChunkError> {
    let mut graph = ChunkBuilder::new(ChunkKind::Layout, GRAPH_COLUMNS);
    graph.begin_row()?;
    graph.set_f64("width", result.graph_size.x)?;
    graph.set_f64("height", result.graph_size.y)?;
    graph.end_row()?;
    Ok(graph.finish()?)
}

fn encode_nodes_chunk(result: &LayoutResult, node_ids: &[u32]) -> Result<Chunk, LayoutChunkError> {
    let mut nodes = ChunkBuilder::new(ChunkKind::Layout, NODE_COLUMNS);
    let mut port_rows = 0u32;
    for (index, node) in result.nodes.iter().enumerate() {
        nodes.begin_row()?;
        nodes.set_u32("id", node_ids[index])?;
        nodes.set_f64("x", node.x)?;
        nodes.set_f64("y", node.y)?;
        nodes.set_f64("width", node.width)?;
        nodes.set_f64("height", node.height)?;
        match node.xlabel_pos {
            Some(point) => {
                nodes.set_bool("has_xlabel", true)?;
                nodes.set_f64("xlabel_x", point.x)?;
                nodes.set_f64("xlabel_y", point.y)?;
            }
            None => {
                nodes.set_bool("has_xlabel", false)?;
                nodes.set_f64("xlabel_x", 0.0)?;
                nodes.set_f64("xlabel_y", 0.0)?;
            }
        }
        nodes.set_u32("port_start", port_rows)?;
        nodes.set_u32("port_count", node.ports.len() as u32)?;
        nodes.end_row()?;
        port_rows += node.ports.len() as u32;
    }
    Ok(nodes.finish()?)
}

fn encode_ports_chunk(port_rows: &[(u32, bool, u32)]) -> Result<Chunk, LayoutChunkError> {
    let mut ports = ChunkBuilder::new(ChunkKind::Layout, PORT_COLUMNS);
    for &(name, has_compass, compass) in port_rows {
        ports.begin_row()?;
        ports.set_u32("name", name)?;
        ports.set_bool("has_compass", has_compass)?;
        ports.set_u32("compass", compass)?;
        ports.end_row()?;
    }
    Ok(ports.finish()?)
}

fn encode_edges_chunk(
    result: &LayoutResult,
    edge_ids: &[u32],
    source_ports: &[u32],
    target_ports: &[u32],
) -> Result<Chunk, LayoutChunkError> {
    let mut edges = ChunkBuilder::new(ChunkKind::Layout, EDGE_COLUMNS);
    let mut point_rows = 0usize;
    for (index, edge) in result.edges.iter().enumerate() {
        edges.begin_row()?;
        edges.set_u32("id", edge_ids[index])?;
        edges.set_u32(
            "point_start",
            u32::try_from(point_rows).map_err(|_| LayoutChunkError::BadGeometry)?,
        )?;
        edges.set_u32("point_count", edge.points.len() as u32)?;
        set_optional_point(
            &mut edges,
            "has_label",
            "label_x",
            "label_y",
            edge.label_pos,
        )?;
        set_optional_point(
            &mut edges,
            "has_head_label",
            "head_x",
            "head_y",
            edge.head_label_pos,
        )?;
        set_optional_point(
            &mut edges,
            "has_tail_label",
            "tail_x",
            "tail_y",
            edge.tail_label_pos,
        )?;
        set_optional_point(
            &mut edges,
            "has_xlabel",
            "xlabel_x",
            "xlabel_y",
            edge.xlabel_pos,
        )?;
        edges.set_u8("routing", spline_to_u8(edge.routing_kind))?;
        edges.set_u32("source_port", source_ports[index])?;
        edges.set_u32("target_port", target_ports[index])?;
        edges.end_row()?;
        point_rows += edge.points.len();
    }
    Ok(edges.finish()?)
}

fn encode_points_chunk(result: &LayoutResult) -> Result<Chunk, LayoutChunkError> {
    let total_points: usize = result.edges.iter().map(|edge| edge.points.len()).sum();
    let mut all_points: Vec<(f64, f64)> = Vec::with_capacity(total_points);
    for edge in &result.edges {
        for point in &edge.points {
            all_points.push((point.x, point.y));
        }
    }
    let mut points = ChunkBuilder::new(ChunkKind::Layout, POINT_COLUMNS);
    points.append_f64_row_pairs("x", "y", all_points)?;
    Ok(points.finish()?)
}

fn encode_clusters_chunk(
    result: &LayoutResult,
    cluster_ids: &[u32],
    cluster_paths: &[Option<u32>],
) -> Result<Chunk, LayoutChunkError> {
    let mut clusters = ChunkBuilder::new(ChunkKind::Layout, CLUSTER_COLUMNS);
    for (index, cluster) in result.clusters.iter().enumerate() {
        clusters.begin_row()?;
        clusters.set_u32("id", cluster_ids[index])?;
        match cluster_paths[index] {
            Some(path) => {
                clusters.set_bool("has_path", true)?;
                clusters.set_u32("path", path)?;
            }
            None => {
                clusters.set_bool("has_path", false)?;
                clusters.set_u32("path", 0)?;
            }
        }
        clusters.set_f64("x", cluster.x)?;
        clusters.set_f64("y", cluster.y)?;
        clusters.set_f64("width", cluster.width)?;
        clusters.set_f64("height", cluster.height)?;
        set_optional_point(
            &mut clusters,
            "has_label",
            "label_x",
            "label_y",
            cluster.label_pos,
        )?;
        match cluster.label_size {
            Some(size) => {
                clusters.set_bool("has_label_size", true)?;
                clusters.set_f64("label_width", size.width)?;
                clusters.set_f64("label_height", size.height)?;
            }
            None => {
                clusters.set_bool("has_label_size", false)?;
                clusters.set_f64("label_width", 0.0)?;
                clusters.set_f64("label_height", 0.0)?;
            }
        }
        clusters.end_row()?;
    }
    Ok(clusters.finish()?)
}

impl LayoutChunk {
    /// Encode a completed layout result.
    pub fn encode(result: &LayoutResult) -> Result<LayoutChunk, LayoutChunkError> {
        Self::encode_with_threads(result, None)
    }

    fn encode_with_threads(
        result: &LayoutResult,
        threads: Option<usize>,
    ) -> Result<LayoutChunk, LayoutChunkError> {
        let mut strings = StringTable::default();
        let mut node_ids = Vec::with_capacity(result.nodes.len());
        let mut port_rows: Vec<(u32, bool, u32)> = Vec::new();
        for node in &result.nodes {
            node_ids.push(strings.intern(&node.id));
            for port in &node.ports {
                let name = strings.intern(&port.name);
                let (has_compass, compass) = match &port.compass {
                    Some(compass) => (true, strings.intern(compass)),
                    None => (false, 0),
                };
                port_rows.push((name, has_compass, compass));
            }
        }
        let mut edge_ids = Vec::with_capacity(result.edges.len());
        let mut source_ports = Vec::with_capacity(result.edges.len());
        let mut target_ports = Vec::with_capacity(result.edges.len());
        for edge in &result.edges {
            edge_ids.push(strings.intern(&edge.id));
            source_ports.push(match &edge.source_port {
                Some(port) => strings.intern(port),
                None => NO_STRING,
            });
            target_ports.push(match &edge.target_port {
                Some(port) => strings.intern(port),
                None => NO_STRING,
            });
        }
        let mut cluster_ids = Vec::with_capacity(result.clusters.len());
        let mut cluster_paths = Vec::with_capacity(result.clusters.len());
        for cluster in &result.clusters {
            cluster_ids.push(strings.intern(&cluster.id));
            cluster_paths.push(cluster.path.as_deref().map(|path| strings.intern(path)));
        }
        let run = |job: LayoutChunkJob| -> Result<Chunk, LayoutChunkError> {
            match job {
                LayoutChunkJob::StringIndex => encode_string_index_chunk(&strings.values),
                LayoutChunkJob::StringBytes => encode_string_bytes_chunk(&strings.values),
                LayoutChunkJob::Graph => encode_graph_chunk(result),
                LayoutChunkJob::Nodes => encode_nodes_chunk(result, &node_ids),
                LayoutChunkJob::Ports => encode_ports_chunk(&port_rows),
                LayoutChunkJob::Edges => {
                    encode_edges_chunk(result, &edge_ids, &source_ports, &target_ports)
                }
                LayoutChunkJob::Points => encode_points_chunk(result),
                LayoutChunkJob::Clusters => {
                    encode_clusters_chunk(result, &cluster_ids, &cluster_paths)
                }
            }
        };
        let mut chunks = Vec::with_capacity(CHUNK_COUNT);
        #[cfg(all(feature = "datapar", not(target_family = "wasm")))]
        {
            let results = match threads {
                Some(threads) => crate::datapar::par_map_exact_with_threads(
                    &LAYOUT_CHUNK_JOBS,
                    threads,
                    |_, &job| run(job),
                ),
                None => crate::datapar::par_map_exact(&LAYOUT_CHUNK_JOBS, |_, &job| run(job)),
            };
            for result in results {
                chunks.push(result?);
            }
        }
        #[cfg(not(all(feature = "datapar", not(target_family = "wasm"))))]
        {
            let _ = threads;
            for &job in &LAYOUT_CHUNK_JOBS {
                chunks.push(run(job)?);
            }
        }
        Ok(LayoutChunk { chunks })
    }

    /// Wrap already-encoded layout chunks.
    pub fn from_chunks(chunks: Vec<Chunk>) -> Result<LayoutChunk, LayoutChunkError> {
        if chunks.len() != CHUNK_COUNT {
            return Err(LayoutChunkError::UnexpectedChunkCount {
                expected: CHUNK_COUNT,
                actual: chunks.len(),
            });
        }
        let chunk = LayoutChunk { chunks };
        chunk.decode()?;
        Ok(chunk)
    }

    /// The raw chunks, in format order.
    pub fn chunks(&self) -> &[Chunk] {
        &self.chunks
    }

    /// Total encoded byte length (excluding container framing).
    pub fn byte_len(&self) -> usize {
        self.chunks.iter().map(Chunk::byte_len).sum()
    }

    /// True when both layout chunks encode the same bytes.
    pub fn equivalent(&self, other: &LayoutChunk) -> bool {
        self.chunks.len() == other.chunks.len()
            && self
                .chunks
                .iter()
                .zip(&other.chunks)
                .all(|(a, b)| a.as_bytes() == b.as_bytes())
    }

    /// Decode back into the owned layout result.
    pub fn decode(&self) -> Result<LayoutResult, LayoutChunkError> {
        if self.chunks.len() != CHUNK_COUNT {
            return Err(LayoutChunkError::UnexpectedChunkCount {
                expected: CHUNK_COUNT,
                actual: self.chunks.len(),
            });
        }
        let string_index = self.chunks[0].view();
        let string_bytes = self.chunks[1].view();
        let graph = self.chunks[2].view();
        let nodes = self.chunks[3].view();
        let ports = self.chunks[4].view();
        let edges = self.chunks[5].view();
        let points = self.chunks[6].view();
        let clusters = self.chunks[7].view();
        check_kind("string index", &string_index)?;
        check_kind("string bytes", &string_bytes)?;
        check_kind("graph", &graph)?;
        check_kind("nodes", &nodes)?;
        check_kind("ports", &ports)?;
        check_kind("edges", &edges)?;
        check_kind("points", &points)?;
        check_kind("clusters", &clusters)?;

        let mut strings = Vec::with_capacity(string_index.records() as usize);
        for row in 0..string_index.records() {
            let start = string_index.u32_at("start", row)? as usize;
            let len = string_index.u32_at("len", row)? as usize;
            let mut bytes = Vec::with_capacity(len);
            for offset in start..start + len {
                if offset >= string_bytes.records() as usize {
                    return Err(LayoutChunkError::BadString(row));
                }
                bytes.push(string_bytes.u8_at("byte", offset as u32)?);
            }
            strings.push(String::from_utf8(bytes).map_err(|_| LayoutChunkError::NonUtf8String)?);
        }
        let get = |id: u32| -> Result<String, LayoutChunkError> {
            strings
                .get(id as usize)
                .cloned()
                .ok_or(LayoutChunkError::BadString(id))
        };
        let optional = |id: u32| -> Result<Option<String>, LayoutChunkError> {
            if id == NO_STRING {
                Ok(None)
            } else {
                get(id).map(Some)
            }
        };

        let mut decoded_nodes = Vec::with_capacity(nodes.records() as usize);
        for row in 0..nodes.records() {
            let port_start = nodes.u32_at("port_start", row)?;
            let port_count = nodes.u32_at("port_count", row)?;
            let mut node_ports = Vec::with_capacity(port_count as usize);
            for port_row in port_start..port_start + port_count {
                if port_row >= ports.records() {
                    return Err(LayoutChunkError::BadString(port_row));
                }
                let name = get(ports.u32_at("name", port_row)?)?;
                let compass = if ports.bool_at("has_compass", port_row)? {
                    Some(get(ports.u32_at("compass", port_row)?)?)
                } else {
                    None
                };
                node_ports.push(LayoutPort { name, compass });
            }
            let xlabel_pos = if nodes.bool_at("has_xlabel", row)? {
                Some(Point::new(
                    nodes.f64_at("xlabel_x", row)?,
                    nodes.f64_at("xlabel_y", row)?,
                ))
            } else {
                None
            };
            decoded_nodes.push(PlacedNode {
                id: get(nodes.u32_at("id", row)?)?,
                x: nodes.f64_at("x", row)?,
                y: nodes.f64_at("y", row)?,
                width: nodes.f64_at("width", row)?,
                height: nodes.f64_at("height", row)?,
                xlabel_pos,
                ports: node_ports,
            });
        }

        let mut decoded_edges = Vec::with_capacity(edges.records() as usize);
        for row in 0..edges.records() {
            let point_start = edges.u32_at("point_start", row)?;
            let point_count = edges.u32_at("point_count", row)?;
            let mut edge_points = Vec::with_capacity(point_count as usize);
            for point_row in point_start..point_start + point_count {
                if point_row >= points.records() {
                    return Err(LayoutChunkError::BadString(point_row));
                }
                edge_points.push(Point::new(
                    points.f64_at("x", point_row)?,
                    points.f64_at("y", point_row)?,
                ));
            }
            decoded_edges.push(PlacedEdge {
                id: get(edges.u32_at("id", row)?)?,
                points: edge_points,
                label_pos: optional_point(&edges, "has_label", "label_x", "label_y", row)?,
                head_label_pos: optional_point(&edges, "has_head_label", "head_x", "head_y", row)?,
                tail_label_pos: optional_point(&edges, "has_tail_label", "tail_x", "tail_y", row)?,
                xlabel_pos: optional_point(&edges, "has_xlabel", "xlabel_x", "xlabel_y", row)?,
                routing_kind: spline_from_u8(edges.u8_at("routing", row)?)?,
                source_port: optional(edges.u32_at("source_port", row)?)?,
                target_port: optional(edges.u32_at("target_port", row)?)?,
            });
        }

        let mut decoded_clusters = Vec::with_capacity(clusters.records() as usize);
        for row in 0..clusters.records() {
            let path = if clusters.bool_at("has_path", row)? {
                Some(get(clusters.u32_at("path", row)?)?)
            } else {
                None
            };
            let label_pos = optional_point(&clusters, "has_label", "label_x", "label_y", row)?;
            let label_size = if clusters.bool_at("has_label_size", row)? {
                Some(LayoutSize {
                    width: clusters.f64_at("label_width", row)?,
                    height: clusters.f64_at("label_height", row)?,
                })
            } else {
                None
            };
            decoded_clusters.push(PlacedCluster {
                id: get(clusters.u32_at("id", row)?)?,
                path,
                x: clusters.f64_at("x", row)?,
                y: clusters.f64_at("y", row)?,
                width: clusters.f64_at("width", row)?,
                height: clusters.f64_at("height", row)?,
                label_pos,
                label_size,
            });
        }

        Ok(LayoutResult {
            nodes: decoded_nodes,
            edges: decoded_edges,
            clusters: decoded_clusters,
            graph_size: Point::new(graph.f64_at("width", 0)?, graph.f64_at("height", 0)?),
        })
    }
}

fn check_kind(_name: &str, chunk: &ChunkRef<'_>) -> Result<(), LayoutChunkError> {
    match chunk.kind() {
        ChunkKind::Layout | ChunkKind::Extension => Ok(()),
        _ => Err(LayoutChunkError::BadMagic),
    }
}

fn set_optional_point(
    builder: &mut ChunkBuilder,
    has: &str,
    x: &str,
    y: &str,
    point: Option<Point>,
) -> Result<(), ChunkError> {
    match point {
        Some(point) => {
            builder.set_bool(has, true)?;
            builder.set_f64(x, point.x)?;
            builder.set_f64(y, point.y)?;
        }
        None => {
            builder.set_bool(has, false)?;
            builder.set_f64(x, 0.0)?;
            builder.set_f64(y, 0.0)?;
        }
    }
    Ok(())
}

fn optional_point(
    chunk: &ChunkRef<'_>,
    has: &str,
    x: &str,
    y: &str,
    row: u32,
) -> Result<Option<Point>, ChunkError> {
    if chunk.bool_at(has, row)? {
        Ok(Some(Point::new(
            chunk.f64_at(x, row)?,
            chunk.f64_at(y, row)?,
        )))
    } else {
        Ok(None)
    }
}

fn spline_to_u8(kind: Option<SplineKind>) -> u8 {
    match kind {
        None => 0,
        Some(SplineKind::Line) => 1,
        Some(SplineKind::Polyline) => 2,
        Some(SplineKind::Curved) => 3,
        Some(SplineKind::Ortho) => 4,
        Some(SplineKind::Spline) => 5,
    }
}

fn spline_from_u8(value: u8) -> Result<Option<SplineKind>, LayoutChunkError> {
    Ok(match value {
        0 => None,
        1 => Some(SplineKind::Line),
        2 => Some(SplineKind::Polyline),
        3 => Some(SplineKind::Curved),
        4 => Some(SplineKind::Ortho),
        5 => Some(SplineKind::Spline),
        other => return Err(LayoutChunkError::InvalidSplineKind(other)),
    })
}

#[derive(Default)]
struct StringTable<'a> {
    values: Vec<&'a str>,
    lookup: BTreeMap<&'a str, u32>,
}

impl<'a> StringTable<'a> {
    fn intern(&mut self, value: &'a str) -> u32 {
        if let Some(id) = self.lookup.get(value) {
            return *id;
        }
        let id = self.values.len() as u32;
        self.values.push(value);
        self.lookup.insert(value, id);
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rich_result() -> LayoutResult {
        LayoutResult {
            nodes: vec![
                PlacedNode {
                    id: "a".into(),
                    x: 10.0,
                    y: 20.0,
                    width: 100.0,
                    height: 50.0,
                    xlabel_pos: Some(Point::new(12.5, 35.25)),
                    ports: vec![
                        LayoutPort {
                            name: "in".into(),
                            compass: Some("n".into()),
                        },
                        LayoutPort {
                            name: "out".into(),
                            compass: None,
                        },
                    ],
                },
                PlacedNode {
                    id: "b".into(),
                    x: -5.0,
                    y: 7.5,
                    width: 40.0,
                    height: 20.0,
                    xlabel_pos: None,
                    ports: Vec::new(),
                },
            ],
            edges: vec![
                PlacedEdge {
                    id: "ab".into(),
                    points: vec![
                        Point::new(10.0, 20.0),
                        Point::new(0.0, 0.0),
                        Point::new(-5.0, 7.5),
                    ],
                    label_pos: Some(Point::new(1.0, 2.0)),
                    head_label_pos: Some(Point::new(3.0, 4.0)),
                    tail_label_pos: Some(Point::new(5.0, 6.0)),
                    xlabel_pos: Some(Point::new(7.0, 8.0)),
                    routing_kind: Some(SplineKind::Ortho),
                    source_port: Some("out".into()),
                    target_port: Some("in".into()),
                },
                PlacedEdge {
                    id: "ba".into(),
                    points: vec![Point::new(-5.0, 7.5), Point::new(10.0, 20.0)],
                    label_pos: None,
                    head_label_pos: None,
                    tail_label_pos: None,
                    xlabel_pos: None,
                    routing_kind: None,
                    source_port: None,
                    target_port: None,
                },
            ],
            clusters: vec![
                PlacedCluster {
                    id: "c".into(),
                    path: Some("root/c".into()),
                    x: -20.0,
                    y: -10.0,
                    width: 200.0,
                    height: 100.0,
                    label_pos: Some(Point::new(0.5, -0.5)),
                    label_size: Some(LayoutSize {
                        width: 30.0,
                        height: 12.0,
                    }),
                },
                PlacedCluster {
                    id: "d".into(),
                    path: None,
                    x: 0.0,
                    y: 0.0,
                    width: 1.0,
                    height: 2.0,
                    label_pos: None,
                    label_size: None,
                },
            ],
            graph_size: Point::new(240.0, 130.0),
        }
    }

    #[test]
    fn layout_chunk_round_trips_exactly_and_deterministically() {
        let result = rich_result();
        let first = LayoutChunk::encode(&result).unwrap();
        let second = LayoutChunk::encode(&result).unwrap();
        assert!(first.equivalent(&second));
        assert_eq!(first.byte_len(), second.byte_len());
        assert_eq!(first.chunks().len(), CHUNK_COUNT);
        assert_eq!(first.decode().unwrap(), result);
        let restored = LayoutChunk::from_chunks(first.chunks().to_vec()).unwrap();
        assert_eq!(restored.decode().unwrap(), result);
    }

    #[test]
    fn layout_chunk_encoding_is_identical_at_1_2_4_threads() {
        let result = rich_result();
        let reference = LayoutChunk::encode_with_threads(&result, Some(1)).unwrap();
        assert_eq!(reference.decode().unwrap(), result);
        for threads in [2usize, 4] {
            let parallel = LayoutChunk::encode_with_threads(&result, Some(threads)).unwrap();
            assert!(
                parallel.equivalent(&reference),
                "thread count {threads} changed layout chunk bytes"
            );
        }
    }

    #[test]
    fn empty_layout_chunk_round_trips() {
        let result = LayoutResult::default();
        let chunk = LayoutChunk::encode(&result).unwrap();
        assert_eq!(chunk.decode().unwrap(), result);
    }
}
