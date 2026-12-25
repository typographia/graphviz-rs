//! Chunk encoding of a [`LayoutDelta`] (T-095).
//!
//! The delta is stored as a fixed-column chunk directory so it can sit beside
//! layout chunks in a revision log and be compared byte-for-byte.  Elements
//! are already in deterministic `(kind, id)` order; geometry is flattened into
//! the element row and edge points live in a shared point chunk.

use crate::delta::{ElementDelta, ElementGeometry, ElementKind, LayoutDelta};
use crate::ir::{Chunk, ChunkBuilder, ChunkKind, ChunkRef, ColumnSpec, ColumnType};
use crate::layout_chunk::{LayoutChunk, LayoutChunkError};
use crate::layout_problem::Point;
use std::collections::HashMap;

const CHUNK_COUNT: usize = 5;
const FLAG_ADDED: u8 = 1;
const FLAG_REMOVED: u8 = 2;
const FLAG_MOVED: u8 = 4;
const FLAG_RESIZED: u8 = 8;
const FLAG_REROUTED: u8 = 16;

const STRING_INDEX_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("start", ColumnType::U32),
    ColumnSpec::new("len", ColumnType::U32),
];
const BYTE_COLUMNS: &[ColumnSpec] = &[ColumnSpec::new("byte", ColumnType::U8)];
const GRAPH_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("b_w", ColumnType::F64),
    ColumnSpec::new("b_h", ColumnType::F64),
    ColumnSpec::new("a_w", ColumnType::F64),
    ColumnSpec::new("a_h", ColumnType::F64),
];
const POINT_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("x", ColumnType::F64),
    ColumnSpec::new("y", ColumnType::F64),
];
const ELEMENT_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("kind", ColumnType::U8),
    ColumnSpec::new("id", ColumnType::U32),
    ColumnSpec::new("flags", ColumnType::U8),
    ColumnSpec::new("bp", ColumnType::Bool),
    ColumnSpec::new("ap", ColumnType::Bool),
    ColumnSpec::new("b_x", ColumnType::F64),
    ColumnSpec::new("b_y", ColumnType::F64),
    ColumnSpec::new("b_w", ColumnType::F64),
    ColumnSpec::new("b_h", ColumnType::F64),
    ColumnSpec::new("b_hl", ColumnType::Bool),
    ColumnSpec::new("b_lx", ColumnType::F64),
    ColumnSpec::new("b_ly", ColumnType::F64),
    ColumnSpec::new("b_hhl", ColumnType::Bool),
    ColumnSpec::new("b_hx", ColumnType::F64),
    ColumnSpec::new("b_hy", ColumnType::F64),
    ColumnSpec::new("b_thl", ColumnType::Bool),
    ColumnSpec::new("b_tx", ColumnType::F64),
    ColumnSpec::new("b_ty", ColumnType::F64),
    ColumnSpec::new("b_xhl", ColumnType::Bool),
    ColumnSpec::new("b_xx", ColumnType::F64),
    ColumnSpec::new("b_xy", ColumnType::F64),
    ColumnSpec::new("b_ps", ColumnType::U32),
    ColumnSpec::new("b_pc", ColumnType::U32),
    ColumnSpec::new("a_x", ColumnType::F64),
    ColumnSpec::new("a_y", ColumnType::F64),
    ColumnSpec::new("a_w", ColumnType::F64),
    ColumnSpec::new("a_h", ColumnType::F64),
    ColumnSpec::new("a_hl", ColumnType::Bool),
    ColumnSpec::new("a_lx", ColumnType::F64),
    ColumnSpec::new("a_ly", ColumnType::F64),
    ColumnSpec::new("a_hhl", ColumnType::Bool),
    ColumnSpec::new("a_hx", ColumnType::F64),
    ColumnSpec::new("a_hy", ColumnType::F64),
    ColumnSpec::new("a_thl", ColumnType::Bool),
    ColumnSpec::new("a_tx", ColumnType::F64),
    ColumnSpec::new("a_ty", ColumnType::F64),
    ColumnSpec::new("a_xhl", ColumnType::Bool),
    ColumnSpec::new("a_xx", ColumnType::F64),
    ColumnSpec::new("a_xy", ColumnType::F64),
    ColumnSpec::new("a_ps", ColumnType::U32),
    ColumnSpec::new("a_pc", ColumnType::U32),
];

#[derive(Default)]
struct StringTable {
    values: Vec<String>,
    lookup: HashMap<String, u32>,
}

impl StringTable {
    fn intern(&mut self, value: &str) -> u32 {
        if let Some(id) = self.lookup.get(value) {
            return *id;
        }
        let id = self.values.len() as u32;
        self.values.push(value.to_string());
        self.lookup.insert(value.to_string(), id);
        id
    }
    fn with_capacity(capacity: usize) -> Self {
        StringTable {
            values: Vec::with_capacity(capacity),
            lookup: HashMap::with_capacity(capacity),
        }
    }
}

fn kind_to_u8(kind: ElementKind) -> u8 {
    match kind {
        ElementKind::Cluster => 0,
        ElementKind::Edge => 1,
        ElementKind::Node => 2,
    }
}

fn kind_from_u8(value: u8) -> Result<ElementKind, LayoutChunkError> {
    match value {
        0 => Ok(ElementKind::Cluster),
        1 => Ok(ElementKind::Edge),
        2 => Ok(ElementKind::Node),
        _ => Err(LayoutChunkError::BadGeometry),
    }
}

fn set_bool(
    builder: &mut ChunkBuilder,
    prefix: &str,
    name: &str,
    value: bool,
) -> Result<(), LayoutChunkError> {
    builder.set_bool(&format!("{prefix}_{name}"), value)?;
    Ok(())
}

fn set_f64(
    builder: &mut ChunkBuilder,
    prefix: &str,
    name: &str,
    value: f64,
) -> Result<(), LayoutChunkError> {
    builder.set_f64(&format!("{prefix}_{name}"), value)?;
    Ok(())
}

fn set_u32(
    builder: &mut ChunkBuilder,
    prefix: &str,
    name: &str,
    value: u32,
) -> Result<(), LayoutChunkError> {
    builder.set_u32(&format!("{prefix}_{name}"), value)?;
    Ok(())
}

fn geometry_point_count(geometry: Option<&ElementGeometry>) -> u32 {
    match geometry {
        Some(ElementGeometry::Edge { points, .. }) => points.len() as u32,
        _ => 0,
    }
}

fn write_geometry(
    elements: &mut ChunkBuilder,
    prefix: &str,
    point_start: u32,
    point_count: u32,
    geometry: Option<&ElementGeometry>,
) -> Result<(), LayoutChunkError> {
    let mut x = 0.0;
    let mut y = 0.0;
    let mut width = 0.0;
    let mut height = 0.0;
    let mut has_label = false;
    let mut label = (0.0, 0.0);
    let mut has_head = false;
    let mut head = (0.0, 0.0);
    let mut has_tail = false;
    let mut tail = (0.0, 0.0);
    let mut has_xlabel = false;
    let mut xlabel = (0.0, 0.0);
    match geometry {
        Some(ElementGeometry::Node {
            x: gx,
            y: gy,
            width: gw,
            height: gh,
        }) => {
            x = *gx;
            y = *gy;
            width = *gw;
            height = *gh;
        }
        Some(ElementGeometry::Cluster {
            x: gx,
            y: gy,
            width: gw,
            height: gh,
            label_pos,
        }) => {
            x = *gx;
            y = *gy;
            width = *gw;
            height = *gh;
            if let Some(p) = label_pos {
                has_label = true;
                label = (p.x, p.y);
            }
        }
        Some(ElementGeometry::Edge {
            points: _,
            label_pos,
            head_label_pos,
            tail_label_pos,
            xlabel_pos,
        }) => {
            if let Some(p) = label_pos {
                has_label = true;
                label = (p.x, p.y);
            }
            if let Some(p) = head_label_pos {
                has_head = true;
                head = (p.x, p.y);
            }
            if let Some(p) = tail_label_pos {
                has_tail = true;
                tail = (p.x, p.y);
            }
            if let Some(p) = xlabel_pos {
                has_xlabel = true;
                xlabel = (p.x, p.y);
            }
        }
        None => {}
    }
    set_f64(elements, prefix, "x", x)?;
    set_f64(elements, prefix, "y", y)?;
    set_f64(elements, prefix, "w", width)?;
    set_f64(elements, prefix, "h", height)?;
    set_bool(elements, prefix, "hl", has_label)?;
    set_f64(elements, prefix, "lx", label.0)?;
    set_f64(elements, prefix, "ly", label.1)?;
    set_bool(elements, prefix, "hhl", has_head)?;
    set_f64(elements, prefix, "hx", head.0)?;
    set_f64(elements, prefix, "hy", head.1)?;
    set_bool(elements, prefix, "thl", has_tail)?;
    set_f64(elements, prefix, "tx", tail.0)?;
    set_f64(elements, prefix, "ty", tail.1)?;
    set_bool(elements, prefix, "xhl", has_xlabel)?;
    set_f64(elements, prefix, "xx", xlabel.0)?;
    set_f64(elements, prefix, "xy", xlabel.1)?;
    set_u32(elements, prefix, "ps", point_start)?;
    set_u32(elements, prefix, "pc", point_count)?;
    Ok(())
}

fn read_geometry(
    row: &ChunkRef<'_>,
    index: u32,
    kind: ElementKind,
    prefix: &str,
    points: &ChunkRef<'_>,
    present: bool,
) -> Result<Option<ElementGeometry>, LayoutChunkError> {
    if !present {
        return Ok(None);
    }
    let get_f64 = |name: &str| -> Result<f64, LayoutChunkError> {
        Ok(row.f64_at(&format!("{prefix}_{name}"), index)?)
    };
    let get_bool = |name: &str| -> Result<bool, LayoutChunkError> {
        Ok(row.bool_at(&format!("{prefix}_{name}"), index)?)
    };
    let get_u32 = |name: &str| -> Result<u32, LayoutChunkError> {
        Ok(row.u32_at(&format!("{prefix}_{name}"), index)?)
    };
    let x = get_f64("x")?;
    let y = get_f64("y")?;
    let width = get_f64("w")?;
    let height = get_f64("h")?;
    let label_pos = if get_bool("hl")? {
        Some(Point::new(get_f64("lx")?, get_f64("ly")?))
    } else {
        None
    };
    Ok(Some(match kind {
        ElementKind::Node => ElementGeometry::Node {
            x,
            y,
            width,
            height,
        },
        ElementKind::Cluster => ElementGeometry::Cluster {
            x,
            y,
            width,
            height,
            label_pos,
        },
        ElementKind::Edge => {
            let head_label_pos = if get_bool("hhl")? {
                Some(Point::new(get_f64("hx")?, get_f64("hy")?))
            } else {
                None
            };
            let tail_label_pos = if get_bool("thl")? {
                Some(Point::new(get_f64("tx")?, get_f64("ty")?))
            } else {
                None
            };
            let xlabel_pos = if get_bool("xhl")? {
                Some(Point::new(get_f64("xx")?, get_f64("xy")?))
            } else {
                None
            };
            let start = get_u32("ps")? as usize;
            let count = get_u32("pc")? as usize;
            if start.saturating_add(count) > points.records() as usize {
                return Err(LayoutChunkError::BadGeometry);
            }
            let mut route = Vec::with_capacity(count);
            for offset in 0..count {
                let point_index = (start + offset) as u32;
                route.push(Point::new(
                    points.f64_at("x", point_index)?,
                    points.f64_at("y", point_index)?,
                ));
            }
            ElementGeometry::Edge {
                points: route,
                label_pos,
                head_label_pos,
                tail_label_pos,
                xlabel_pos,
            }
        }
    }))
}

fn decode_strings(
    index: &ChunkRef<'_>,
    bytes: &ChunkRef<'_>,
) -> Result<Vec<String>, LayoutChunkError> {
    let mut values = Vec::with_capacity(index.records() as usize);
    for row in 0..index.records() {
        let start = index.u32_at("start", row)? as usize;
        let len = index.u32_at("len", row)? as usize;
        if start.saturating_add(len) > bytes.records() as usize {
            return Err(LayoutChunkError::BadString(row));
        }
        let mut raw = Vec::with_capacity(len);
        for offset in 0..len {
            raw.push(bytes.u8_at("byte", (start + offset) as u32)?);
        }
        values.push(String::from_utf8(raw).map_err(|_| LayoutChunkError::NonUtf8String)?);
    }
    Ok(values)
}

/// A layout delta stored as a deterministic chunk directory.
#[derive(Clone, Debug)]
pub struct LayoutDeltaChunk {
    chunks: Vec<Chunk>,
}

#[derive(Clone, Copy)]
enum DeltaChunkJob {
    StringIndex,
    StringBytes,
    Graph,
    Elements,
    Points,
}

const DELTA_CHUNK_JOBS: [DeltaChunkJob; CHUNK_COUNT] = [
    DeltaChunkJob::StringIndex,
    DeltaChunkJob::StringBytes,
    DeltaChunkJob::Graph,
    DeltaChunkJob::Elements,
    DeltaChunkJob::Points,
];

fn encode_string_index_chunk(values: &[String]) -> Result<Chunk, LayoutChunkError> {
    let mut string_index = ChunkBuilder::new(ChunkKind::LayoutDelta, STRING_INDEX_COLUMNS);
    let mut offset = 0u32;
    for value in values {
        string_index.begin_row()?;
        string_index.set_u32("start", offset)?;
        string_index.set_u32("len", value.len() as u32)?;
        string_index.end_row()?;
        offset += value.len() as u32;
    }
    Ok(string_index.finish()?)
}

fn encode_string_bytes_chunk(values: &[String]) -> Result<Chunk, LayoutChunkError> {
    let total: usize = values.iter().map(String::len).sum();
    let mut blob = Vec::with_capacity(total);
    for value in values {
        blob.extend_from_slice(value.as_bytes());
    }
    let mut string_bytes = ChunkBuilder::new(ChunkKind::LayoutDelta, BYTE_COLUMNS);
    string_bytes.append_u8_rows("byte", &blob)?;
    Ok(string_bytes.finish()?)
}

fn encode_graph_chunk(delta: &LayoutDelta) -> Result<Chunk, LayoutChunkError> {
    let mut graph = ChunkBuilder::new(ChunkKind::LayoutDelta, GRAPH_COLUMNS);
    graph.begin_row()?;
    graph.set_f64("b_w", delta.before_size.x)?;
    graph.set_f64("b_h", delta.before_size.y)?;
    graph.set_f64("a_w", delta.after_size.x)?;
    graph.set_f64("a_h", delta.after_size.y)?;
    graph.end_row()?;
    Ok(graph.finish()?)
}

fn encode_elements_chunk(
    delta: &LayoutDelta,
    element_ids: &[u32],
) -> Result<Chunk, LayoutChunkError> {
    let mut elements = ChunkBuilder::new(ChunkKind::LayoutDelta, ELEMENT_COLUMNS);
    let mut point_rows = 0u32;
    for (element, &id) in delta.elements.iter().zip(element_ids) {
        elements.begin_row()?;
        elements.set_u8("kind", kind_to_u8(element.kind))?;
        elements.set_u32("id", id)?;
        let mut flags = 0u8;
        if element.added {
            flags |= FLAG_ADDED;
        }
        if element.removed {
            flags |= FLAG_REMOVED;
        }
        if element.moved {
            flags |= FLAG_MOVED;
        }
        if element.resized {
            flags |= FLAG_RESIZED;
        }
        if element.rerouted {
            flags |= FLAG_REROUTED;
        }
        elements.set_u8("flags", flags)?;
        elements.set_bool("bp", element.before.is_some())?;
        elements.set_bool("ap", element.after.is_some())?;
        let before_points = geometry_point_count(element.before.as_ref());
        write_geometry(
            &mut elements,
            "b",
            point_rows,
            before_points,
            element.before.as_ref(),
        )?;
        point_rows += before_points;
        let after_points = geometry_point_count(element.after.as_ref());
        write_geometry(
            &mut elements,
            "a",
            point_rows,
            after_points,
            element.after.as_ref(),
        )?;
        point_rows += after_points;
        elements.end_row()?;
    }
    Ok(elements.finish()?)
}

fn encode_points_chunk(delta: &LayoutDelta) -> Result<Chunk, LayoutChunkError> {
    let mut points = ChunkBuilder::new(ChunkKind::LayoutDelta, POINT_COLUMNS);
    for element in &delta.elements {
        for geometry in [element.before.as_ref(), element.after.as_ref()] {
            if let Some(ElementGeometry::Edge {
                points: edge_points,
                ..
            }) = geometry
            {
                for p in edge_points {
                    points.begin_row()?;
                    points.set_f64("x", p.x)?;
                    points.set_f64("y", p.y)?;
                    points.end_row()?;
                }
            }
        }
    }
    Ok(points.finish()?)
}

impl LayoutDeltaChunk {
    /// Encode a layout delta.
    pub fn encode(delta: &LayoutDelta) -> Result<LayoutDeltaChunk, LayoutChunkError> {
        Self::encode_with_threads(delta, None)
    }

    fn encode_with_threads(
        delta: &LayoutDelta,
        threads: Option<usize>,
    ) -> Result<LayoutDeltaChunk, LayoutChunkError> {
        let mut strings = StringTable::with_capacity(delta.elements.len());
        let mut element_ids = Vec::with_capacity(delta.elements.len());
        for element in &delta.elements {
            element_ids.push(strings.intern(&element.id));
        }
        let run = |job: DeltaChunkJob| -> Result<Chunk, LayoutChunkError> {
            match job {
                DeltaChunkJob::StringIndex => encode_string_index_chunk(&strings.values),
                DeltaChunkJob::StringBytes => encode_string_bytes_chunk(&strings.values),
                DeltaChunkJob::Graph => encode_graph_chunk(delta),
                DeltaChunkJob::Elements => encode_elements_chunk(delta, &element_ids),
                DeltaChunkJob::Points => encode_points_chunk(delta),
            }
        };
        let mut chunks = Vec::with_capacity(CHUNK_COUNT);
        #[cfg(all(feature = "datapar", not(target_family = "wasm")))]
        {
            let results = match threads {
                Some(threads) => crate::datapar::par_map_exact_with_threads(
                    &DELTA_CHUNK_JOBS,
                    threads,
                    |_, &job| run(job),
                ),
                None => crate::datapar::par_map_exact(&DELTA_CHUNK_JOBS, |_, &job| run(job)),
            };
            for result in results {
                chunks.push(result?);
            }
        }
        #[cfg(not(all(feature = "datapar", not(target_family = "wasm"))))]
        {
            let _ = threads;
            for &job in &DELTA_CHUNK_JOBS {
                chunks.push(run(job)?);
            }
        }
        let chunk = LayoutDeltaChunk { chunks };
        chunk.decode()?;
        Ok(chunk)
    }

    /// Rebuild from already-framed chunks (validates by decoding).
    pub fn from_chunks(chunks: Vec<Chunk>) -> Result<LayoutDeltaChunk, LayoutChunkError> {
        let chunk = LayoutDeltaChunk { chunks };
        chunk.decode()?;
        Ok(chunk)
    }

    pub fn chunks(&self) -> &[Chunk] {
        &self.chunks
    }

    pub fn byte_len(&self) -> usize {
        self.chunks.iter().map(Chunk::byte_len).sum()
    }

    pub fn equivalent(&self, other: &LayoutDeltaChunk) -> bool {
        self.chunks.len() == other.chunks.len()
            && self
                .chunks
                .iter()
                .zip(&other.chunks)
                .all(|(a, b)| a.as_bytes() == b.as_bytes())
    }

    /// Decode back into the owned delta.
    pub fn decode(&self) -> Result<LayoutDelta, LayoutChunkError> {
        if self.chunks.len() != CHUNK_COUNT {
            return Err(LayoutChunkError::UnexpectedChunkCount {
                expected: CHUNK_COUNT,
                actual: self.chunks.len(),
            });
        }
        let string_index = self.chunks[0].view();
        let string_bytes = self.chunks[1].view();
        let graph = self.chunks[2].view();
        let elements = self.chunks[3].view();
        let points = self.chunks[4].view();
        for chunk in [&string_index, &string_bytes, &graph, &elements, &points] {
            if chunk.kind() != ChunkKind::LayoutDelta {
                return Err(LayoutChunkError::BadMagic);
            }
        }
        if graph.records() != 1 {
            return Err(LayoutChunkError::BadGeometry);
        }
        let strings = decode_strings(&string_index, &string_bytes)?;
        let before_size = Point::new(graph.f64_at("b_w", 0)?, graph.f64_at("b_h", 0)?);
        let after_size = Point::new(graph.f64_at("a_w", 0)?, graph.f64_at("a_h", 0)?);
        let mut deltas = Vec::with_capacity(elements.records() as usize);
        for row in 0..elements.records() {
            let kind = kind_from_u8(elements.u8_at("kind", row)?)?;
            let id_index = elements.u32_at("id", row)?;
            let id = strings
                .get(id_index as usize)
                .cloned()
                .ok_or(LayoutChunkError::BadString(id_index))?;
            let flags = elements.u8_at("flags", row)?;
            let before = read_geometry(
                &elements,
                row,
                kind,
                "b",
                &points,
                elements.bool_at("bp", row)?,
            )?;
            let after = read_geometry(
                &elements,
                row,
                kind,
                "a",
                &points,
                elements.bool_at("ap", row)?,
            )?;
            deltas.push(ElementDelta {
                kind,
                id,
                added: flags & FLAG_ADDED != 0,
                removed: flags & FLAG_REMOVED != 0,
                moved: flags & FLAG_MOVED != 0,
                resized: flags & FLAG_RESIZED != 0,
                rerouted: flags & FLAG_REROUTED != 0,
                before,
                after,
            });
        }
        Ok(LayoutDelta {
            before_size,
            after_size,
            elements: deltas,
        })
    }
}

impl LayoutChunk {
    /// Compute the delta from this layout chunk to `after` without rebuilding
    /// an owned layout when both chunks are byte-equivalent.
    pub fn delta(&self, after: &LayoutChunk) -> Result<LayoutDelta, LayoutChunkError> {
        if self.equivalent(after) {
            let result = self.decode()?;
            return Ok(LayoutDelta::compute(&result, &result));
        }
        let before = self.decode()?;
        let after = after.decode()?;
        Ok(LayoutDelta::compute(&before, &after))
    }
}

impl LayoutDelta {
    /// Encode this delta into a chunk directory.
    pub fn to_chunk(&self) -> Result<LayoutDeltaChunk, LayoutChunkError> {
        LayoutDeltaChunk::encode(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout_problem::{LayoutResult, PlacedCluster, PlacedEdge, PlacedNode};

    fn sample() -> (LayoutChunk, LayoutChunk) {
        let before = LayoutResult {
            nodes: vec![PlacedNode {
                id: "a".into(),
                x: 1.0,
                y: 2.0,
                width: 3.0,
                height: 4.0,
                ..PlacedNode::default()
            }],
            edges: vec![PlacedEdge {
                id: "e".into(),
                points: vec![Point::new(0.0, 0.0), Point::new(1.0, 1.0)],
                label_pos: Some(Point::new(0.5, 0.5)),
                ..PlacedEdge::default()
            }],
            clusters: vec![PlacedCluster {
                id: "c".into(),
                x: 0.0,
                y: 0.0,
                width: 10.0,
                height: 10.0,
                label_pos: Some(Point::new(1.0, 1.0)),
                ..PlacedCluster::default()
            }],
            graph_size: Point::new(10.0, 10.0),
        };
        let after = LayoutResult {
            nodes: vec![
                PlacedNode {
                    id: "a".into(),
                    x: 1.0,
                    y: 2.0,
                    width: 3.0,
                    height: 4.0,
                    ..PlacedNode::default()
                },
                PlacedNode {
                    id: "b".into(),
                    x: 5.0,
                    y: 6.0,
                    width: 7.0,
                    height: 8.0,
                    ..PlacedNode::default()
                },
            ],
            edges: vec![PlacedEdge {
                id: "e".into(),
                points: vec![Point::new(0.0, 0.0), Point::new(2.0, 2.0)],
                label_pos: None,
                ..PlacedEdge::default()
            }],
            clusters: Vec::new(),
            graph_size: Point::new(20.0, 20.0),
        };
        (
            LayoutChunk::encode(&before).unwrap(),
            LayoutChunk::encode(&after).unwrap(),
        )
    }

    #[test]
    fn delta_chunk_round_trips_and_matches_direct_delta() {
        let (before, after) = sample();
        let delta = before.delta(&after).unwrap();
        let chunk = LayoutDeltaChunk::encode(&delta).unwrap();
        let decoded = chunk.decode().unwrap();
        assert_eq!(decoded, delta);
        assert_eq!(
            LayoutDeltaChunk::encode(&decoded).unwrap().byte_len(),
            chunk.byte_len()
        );
        assert!(chunk.equivalent(&LayoutDeltaChunk::encode(&delta).unwrap()));
    }

    #[test]
    fn delta_chunk_encoding_is_identical_at_1_2_4_threads() {
        let (before, after) = sample();
        let delta = before.delta(&after).unwrap();
        let reference = LayoutDeltaChunk::encode_with_threads(&delta, Some(1)).unwrap();
        assert_eq!(reference.decode().unwrap(), delta);
        for threads in [2usize, 4] {
            let parallel = LayoutDeltaChunk::encode_with_threads(&delta, Some(threads)).unwrap();
            assert!(
                parallel.equivalent(&reference),
                "thread count {threads} changed layout delta chunk bytes"
            );
        }
    }

    #[test]
    fn identical_layout_chunks_skip_full_delta() {
        let (before, _) = sample();
        let delta = before.delta(&before).unwrap();
        assert!(delta.is_empty());
        assert_eq!(delta.elements.len(), 3);
    }
}
