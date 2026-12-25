//! Chunk-backed diagram structure and attribute storage (T-014, T-031).
//!
//! A parsed diagram is stored as deterministic fixed-column chunks: graph
//! headers/tree, node table, edge table, membership dictionaries, parse
//! events, command attributes and attribute tables.  Attribute keys are
//! interned as [`SymbolId`]s; attribute values and names live in one byte
//! blob shared by all chunks.  Reads borrow the chunk bytes directly and the
//! only owned state built by a read is the requested record.
//!
//! `AttrTable` rows keep the cgraph ordering (sorted by attribute name) and
//! the `print`/`html` flags, so a façade can answer lookups from the chunk
//! and route writes to an overlay without copying the base table.

use crate::ir::{
    Cell, Chunk, ChunkBuilder, ChunkError, ChunkKind, ColumnSpec, ColumnType, SymbolId,
};
use std::collections::BTreeMap;
use std::fmt;

pub const HEADER_MAGIC: u32 = u32::from_le_bytes(*b"DIAG");
pub const FORMAT_VERSION: u32 = 1;
const CHUNK_COUNT: usize = 11;

const HEADER_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("magic", ColumnType::U32),
    ColumnSpec::new("version", ColumnType::U32),
    ColumnSpec::new("graphs", ColumnType::U32),
    ColumnSpec::new("nodes", ColumnType::U32),
    ColumnSpec::new("edges", ColumnType::U32),
    ColumnSpec::new("symbols", ColumnType::U32),
    ColumnSpec::new("tables", ColumnType::U32),
    ColumnSpec::new("attrs", ColumnType::U32),
];
const SYMBOL_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("start", ColumnType::U32),
    ColumnSpec::new("len", ColumnType::U32),
];
const BYTE_COLUMNS: &[ColumnSpec] = &[ColumnSpec::new("byte", ColumnType::U8)];
const GRAPH_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("parent", ColumnType::I32),
    ColumnSpec::new("kind", ColumnType::U8),
    ColumnSpec::new("name_start", ColumnType::U32),
    ColumnSpec::new("name_len", ColumnType::U32),
    ColumnSpec::new("name_html", ColumnType::Bool),
    ColumnSpec::new("strict", ColumnType::Bool),
    ColumnSpec::new("seq", ColumnType::U64),
    ColumnSpec::new("anon_seq", ColumnType::U64),
    ColumnSpec::new("graph_seq", ColumnType::U64),
    ColumnSpec::new("graph_attrs", ColumnType::U32),
    ColumnSpec::new("node_attrs", ColumnType::U32),
    ColumnSpec::new("edge_attrs", ColumnType::U32),
    ColumnSpec::new("own_attrs", ColumnType::U32),
    ColumnSpec::new("event_start", ColumnType::U32),
    ColumnSpec::new("event_count", ColumnType::U32),
    ColumnSpec::new("cmd_start", ColumnType::U32),
    ColumnSpec::new("cmd_count", ColumnType::U32),
    ColumnSpec::new("dict_start", ColumnType::U32),
    ColumnSpec::new("dict_count", ColumnType::U32),
    ColumnSpec::new("edge_start", ColumnType::U32),
    ColumnSpec::new("edge_count", ColumnType::U32),
];
const NODE_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("name_start", ColumnType::U32),
    ColumnSpec::new("name_len", ColumnType::U32),
    ColumnSpec::new("html", ColumnType::Bool),
    ColumnSpec::new("attrs", ColumnType::U32),
];
const EDGE_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("tail", ColumnType::U32),
    ColumnSpec::new("head", ColumnType::U32),
    ColumnSpec::new("key_start", ColumnType::U32),
    ColumnSpec::new("key_len", ColumnType::U32),
    ColumnSpec::new("attrs", ColumnType::U32),
];
const DICT_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("key_start", ColumnType::U32),
    ColumnSpec::new("key_len", ColumnType::U32),
    ColumnSpec::new("node", ColumnType::U32),
];
const TABLE_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("start", ColumnType::U32),
    ColumnSpec::new("count", ColumnType::U32),
];
const ATTR_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("key", ColumnType::Symbol),
    ColumnSpec::new("value_start", ColumnType::U32),
    ColumnSpec::new("value_len", ColumnType::U32),
    ColumnSpec::new("print", ColumnType::Bool),
    ColumnSpec::new("html", ColumnType::Bool),
];
const EVENT_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("kind", ColumnType::U8),
    ColumnSpec::new("node", ColumnType::U32),
];
const CMD_COLUMNS: &[ColumnSpec] = &[
    ColumnSpec::new("name_start", ColumnType::U32),
    ColumnSpec::new("name_len", ColumnType::U32),
    ColumnSpec::new("value_start", ColumnType::U32),
    ColumnSpec::new("value_len", ColumnType::U32),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiagramChunkError {
    Chunk(ChunkError),
    UnexpectedChunkCount {
        expected: usize,
        actual: usize,
    },
    BadMagic,
    BadVersion(u32),
    BadChunkKind {
        index: usize,
    },
    BadColumns {
        index: usize,
    },
    InvalidUtf8,
    RowOutOfRange {
        what: &'static str,
        row: u32,
        count: u32,
    },
    InvalidParent(i32),
    InvalidAttrOrder,
    TableOutOfRange(u32),
    MissingRoot,
    ParseStateMissing,
    InvalidGraphKind(u8),
    CountMismatch {
        what: &'static str,
        expected: u32,
        actual: u32,
    },
}

impl fmt::Display for DiagramChunkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DiagramChunkError::Chunk(err) => write!(f, "chunk error: {err}"),
            DiagramChunkError::UnexpectedChunkCount { expected, actual } => {
                write!(f, "expected {expected} diagram chunks, got {actual}")
            }
            DiagramChunkError::BadMagic => write!(f, "diagram chunk magic mismatch"),
            DiagramChunkError::BadVersion(version) => {
                write!(f, "unsupported diagram chunk version {version}")
            }
            DiagramChunkError::BadChunkKind { index } => {
                write!(f, "diagram chunk {index} has an unexpected kind")
            }
            DiagramChunkError::BadColumns { index } => {
                write!(f, "diagram chunk {index} has unexpected columns")
            }
            DiagramChunkError::InvalidUtf8 => write!(f, "diagram string is not valid UTF-8"),
            DiagramChunkError::RowOutOfRange { what, row, count } => {
                write!(f, "{what} row {row} out of range (count {count})")
            }
            DiagramChunkError::InvalidParent(parent) => {
                write!(f, "graph parent {parent} is invalid")
            }
            DiagramChunkError::InvalidAttrOrder => {
                write!(f, "attribute table keys are not strictly sorted")
            }
            DiagramChunkError::TableOutOfRange(id) => {
                write!(f, "attribute table {id} does not exist")
            }
            DiagramChunkError::MissingRoot => write!(f, "diagram has no root graph"),
            DiagramChunkError::ParseStateMissing => {
                write!(f, "parser diagram chunk state is missing")
            }
            DiagramChunkError::InvalidGraphKind(kind) => {
                write!(f, "diagram graph kind {kind} is invalid")
            }
            DiagramChunkError::CountMismatch {
                what,
                expected,
                actual,
            } => write!(
                f,
                "{what} count mismatch: expected {expected}, got {actual}"
            ),
        }
    }
}

impl std::error::Error for DiagramChunkError {}

impl From<ChunkError> for DiagramChunkError {
    fn from(value: ChunkError) -> Self {
        DiagramChunkError::Chunk(value)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiagramHeader {
    pub graphs: u32,
    pub nodes: u32,
    pub edges: u32,
    pub symbols: u32,
    pub tables: u32,
    pub attrs: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiagramEvent {
    GraphOpen,
    SubgraphOpen,
    Node(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttrRow<'a> {
    pub key: &'a str,
    pub value: &'a str,
    pub print: bool,
    pub html: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttrValue<'a> {
    pub key: &'a str,
    pub value: &'a str,
    pub print: bool,
    pub html: bool,
}

impl<'a> From<AttrValue<'a>> for AttrRow<'a> {
    fn from(value: AttrValue<'a>) -> Self {
        AttrRow {
            key: value.key,
            value: value.value,
            print: value.print,
            html: value.html,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GraphRecord<'a> {
    pub parent: Option<u32>,
    pub kind: u8,
    pub name: &'a str,
    pub name_html: bool,
    pub strict: bool,
    pub seq: u64,
    pub anon_seq: u64,
    pub graph_seq: u64,
    pub graph_attrs: u32,
    pub node_attrs: u32,
    pub edge_attrs: u32,
    pub own_attrs: u32,
    pub event_start: u32,
    pub event_count: u32,
    pub cmd_start: u32,
    pub cmd_count: u32,
    pub dict_start: u32,
    pub dict_count: u32,
    pub edge_start: u32,
    pub edge_count: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiagramGraph<'a> {
    pub parent: Option<u32>,
    pub kind: u8,
    pub name: &'a str,
    pub name_html: bool,
    pub strict: bool,
    pub seq: u64,
    pub anon_seq: u64,
    pub graph_seq: u64,
    pub graph_attrs: u32,
    pub node_attrs: u32,
    pub edge_attrs: u32,
    pub own_attrs: u32,
    pub event_start: u32,
    pub event_count: u32,
    pub cmd_start: u32,
    pub cmd_count: u32,
    pub dict_start: u32,
    pub dict_count: u32,
    pub edge_start: u32,
    pub edge_count: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiagramNode<'a> {
    pub name: &'a str,
    pub html: bool,
    pub attrs: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiagramEdge<'a> {
    pub tail: u32,
    pub head: u32,
    pub key: &'a str,
    pub attrs: u32,
}

#[derive(Clone, Debug)]
pub struct DiagramChunk {
    chunks: Vec<Chunk>,
    header: DiagramHeader,
}

impl PartialEq for DiagramChunk {
    fn eq(&self, other: &DiagramChunk) -> bool {
        self.equivalent(other)
    }
}

impl Eq for DiagramChunk {}

impl DiagramChunk {
    pub fn chunks(&self) -> &[Chunk] {
        &self.chunks
    }

    pub fn byte_len(&self) -> usize {
        self.chunks.iter().map(Chunk::byte_len).sum()
    }

    pub fn equivalent(&self, other: &DiagramChunk) -> bool {
        self.chunks.len() == other.chunks.len()
            && self
                .chunks
                .iter()
                .zip(&other.chunks)
                .all(|(a, b)| a.as_bytes() == b.as_bytes())
    }

    pub fn from_chunks(chunks: Vec<Chunk>) -> Result<DiagramChunk, DiagramChunkError> {
        if chunks.len() != CHUNK_COUNT {
            return Err(DiagramChunkError::UnexpectedChunkCount {
                expected: CHUNK_COUNT,
                actual: chunks.len(),
            });
        }
        const KINDS: [ChunkKind; CHUNK_COUNT] = [
            ChunkKind::Document,
            ChunkKind::Extension,
            ChunkKind::Extension,
            ChunkKind::Element,
            ChunkKind::Element,
            ChunkKind::Element,
            ChunkKind::Element,
            ChunkKind::Element,
            ChunkKind::Attribute,
            ChunkKind::Element,
            ChunkKind::Attribute,
        ];
        for (index, kind) in KINDS.iter().enumerate() {
            if chunks[index].kind() != *kind {
                return Err(DiagramChunkError::BadChunkKind { index });
            }
        }
        const SPECS: [&[ColumnSpec]; CHUNK_COUNT] = [
            HEADER_COLUMNS,
            SYMBOL_COLUMNS,
            BYTE_COLUMNS,
            GRAPH_COLUMNS,
            NODE_COLUMNS,
            EDGE_COLUMNS,
            DICT_COLUMNS,
            TABLE_COLUMNS,
            ATTR_COLUMNS,
            EVENT_COLUMNS,
            CMD_COLUMNS,
        ];
        for (index, spec) in SPECS.iter().enumerate() {
            let mut actual = chunks[index].columns();
            for expected in spec.iter() {
                let Some((name, ty)) = actual.next() else {
                    return Err(DiagramChunkError::BadColumns { index });
                };
                if name != expected.name || ty != expected.ty {
                    return Err(DiagramChunkError::BadColumns { index });
                }
            }
            if actual.next().is_some() {
                return Err(DiagramChunkError::BadColumns { index });
            }
        }
        let chunk = DiagramChunk {
            chunks,
            header: DiagramHeader {
                graphs: 0,
                nodes: 0,
                edges: 0,
                symbols: 0,
                tables: 0,
                attrs: 0,
            },
        };
        let header = chunk.read_header()?;
        let chunk = DiagramChunk {
            chunks: chunk.chunks,
            header,
        };
        chunk.validate()?;
        Ok(chunk)
    }

    fn chunk(&self, index: usize) -> &Chunk {
        &self.chunks[index]
    }

    fn symbol_bytes(&self, id: SymbolId) -> Result<&[u8], DiagramChunkError> {
        let row = id.0;
        if row >= self.header.symbols {
            return Err(DiagramChunkError::RowOutOfRange {
                what: "symbol",
                row,
                count: self.header.symbols,
            });
        }
        let bytes = self.chunk(1).row(row)?;
        let start = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
        let len = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
        let blob = self.chunk(2).payload();
        blob.get(start..start + len)
            .ok_or(DiagramChunkError::InvalidUtf8)
    }

    fn row_u32(&self, what: &'static str, row: u32, count: u32) -> Result<(), DiagramChunkError> {
        if row >= count {
            Err(DiagramChunkError::RowOutOfRange { what, row, count })
        } else {
            Ok(())
        }
    }

    fn read_header(&self) -> Result<DiagramHeader, DiagramChunkError> {
        let header = self.chunk(0);
        if header.records() != 1 {
            return Err(DiagramChunkError::RowOutOfRange {
                what: "header",
                row: 1,
                count: header.records(),
            });
        }
        let magic = header.u32_at("magic", 0)?;
        if magic != HEADER_MAGIC {
            return Err(DiagramChunkError::BadMagic);
        }
        let version = header.u32_at("version", 0)?;
        if version != FORMAT_VERSION {
            return Err(DiagramChunkError::BadVersion(version));
        }
        Ok(DiagramHeader {
            graphs: header.u32_at("graphs", 0)?,
            nodes: header.u32_at("nodes", 0)?,
            edges: header.u32_at("edges", 0)?,
            symbols: header.u32_at("symbols", 0)?,
            tables: header.u32_at("tables", 0)?,
            attrs: header.u32_at("attrs", 0)?,
        })
    }

    pub fn header(&self) -> Result<DiagramHeader, DiagramChunkError> {
        Ok(self.header)
    }

    fn validate(&self) -> Result<(), DiagramChunkError> {
        let header = self.header;
        let counts = [
            (1usize, "symbols", header.symbols),
            (3usize, "graphs", header.graphs),
            (4usize, "nodes", header.nodes),
            (5usize, "edges", header.edges),
            (7usize, "tables", header.tables),
            (8usize, "attrs", header.attrs),
        ];
        for (index, what, expected) in counts {
            let actual = self.chunk(index).records();
            if actual != expected {
                return Err(DiagramChunkError::RowOutOfRange {
                    what,
                    row: expected,
                    count: actual,
                });
            }
        }
        for row in 0..header.symbols {
            let bytes = self.symbol_bytes(SymbolId(row))?;
            std::str::from_utf8(bytes).map_err(|_| DiagramChunkError::InvalidUtf8)?;
        }
        for table in 0..header.tables {
            let (start, count) = self.attr_rows(table)?;
            if start as usize + count as usize > header.attrs as usize {
                return Err(DiagramChunkError::TableOutOfRange(table));
            }
            let mut previous: Option<&[u8]> = None;
            for index in 0..count {
                let row = self.attr_at_range(start, count, index)?;
                let key = row.key.as_bytes();
                if let Some(previous) = previous
                    && previous >= key
                {
                    return Err(DiagramChunkError::InvalidAttrOrder);
                }
                previous = Some(key);
            }
        }
        for row in 0..header.nodes {
            let node = self.node(row)?;
            self.require_table(node.attrs)?;
        }
        for row in 0..header.edges {
            let edge = self.edge(row)?;
            if edge.tail >= header.nodes || edge.head >= header.nodes {
                return Err(DiagramChunkError::RowOutOfRange {
                    what: "edge endpoint",
                    row: edge.tail.max(edge.head),
                    count: header.nodes,
                });
            }
            self.require_table(edge.attrs)?;
        }
        let events = self.chunk(9).records();
        let cmds = self.chunk(10).records();
        let dicts = self.chunk(6).records();
        let edges = self.chunk(5).records();
        for index in 0..header.graphs {
            let graph = self.graph(index)?;
            match (index, graph.parent) {
                (0, Some(parent)) => {
                    return Err(DiagramChunkError::InvalidParent(parent as i32));
                }
                (_, Some(parent)) if parent >= index => {
                    return Err(DiagramChunkError::InvalidParent(parent as i32));
                }
                (_, None) if index != 0 => return Err(DiagramChunkError::MissingRoot),
                _ => {}
            }
            if graph.kind > 1 {
                return Err(DiagramChunkError::InvalidGraphKind(graph.kind));
            }
            for table in [
                graph.graph_attrs,
                graph.node_attrs,
                graph.edge_attrs,
                graph.own_attrs,
            ] {
                self.require_table(table)?;
            }
            let ranges = [
                ("event", graph.event_start, graph.event_count, events),
                ("cmd", graph.cmd_start, graph.cmd_count, cmds),
                ("dict", graph.dict_start, graph.dict_count, dicts),
                ("edge", graph.edge_start, graph.edge_count, edges),
            ];
            for (what, start, count, limit) in ranges {
                if start as usize + count as usize > limit as usize {
                    return Err(DiagramChunkError::RowOutOfRange {
                        what,
                        row: start,
                        count: limit,
                    });
                }
            }
            for row in graph.event_start..graph.event_start + graph.event_count {
                match self.event(row)? {
                    DiagramEvent::Node(node) if node >= header.nodes => {
                        return Err(DiagramChunkError::RowOutOfRange {
                            what: "event node",
                            row: node,
                            count: header.nodes,
                        });
                    }
                    _ => {}
                }
            }
            for row in graph.dict_start..graph.dict_start + graph.dict_count {
                let (_, node) = self.dict_entry(row)?;
                if node >= header.nodes {
                    return Err(DiagramChunkError::RowOutOfRange {
                        what: "dict node",
                        row: node,
                        count: header.nodes,
                    });
                }
            }
            for row in graph.cmd_start..graph.cmd_start + graph.cmd_count {
                self.cmd_attr(row)?;
            }
        }
        Ok(())
    }

    fn require_table(&self, table: u32) -> Result<(), DiagramChunkError> {
        if table >= self.header.tables {
            Err(DiagramChunkError::TableOutOfRange(table))
        } else {
            Ok(())
        }
    }

    pub fn string(&self, start: u32, len: u32) -> Result<&str, DiagramChunkError> {
        let bytes = self.chunk(2).payload();
        let start = start as usize;
        let end = start
            .checked_add(len as usize)
            .ok_or(DiagramChunkError::InvalidUtf8)?;
        let slice = bytes
            .get(start..end)
            .ok_or(DiagramChunkError::InvalidUtf8)?;
        std::str::from_utf8(slice).map_err(|_| DiagramChunkError::InvalidUtf8)
    }

    pub fn symbol(&self, id: SymbolId) -> Result<&str, DiagramChunkError> {
        let bytes = self.symbol_bytes(id)?;
        std::str::from_utf8(bytes).map_err(|_| DiagramChunkError::InvalidUtf8)
    }

    pub fn graph_count(&self) -> Result<u32, DiagramChunkError> {
        Ok(self.header.graphs)
    }

    pub fn node_count(&self) -> Result<u32, DiagramChunkError> {
        Ok(self.header.nodes)
    }

    pub fn edge_count(&self) -> Result<u32, DiagramChunkError> {
        Ok(self.header.edges)
    }

    pub fn graph(&self, index: u32) -> Result<DiagramGraph<'_>, DiagramChunkError> {
        let count = self.graph_count()?;
        self.row_u32("graph", index, count)?;
        let chunk = self.chunk(3);
        let parent = chunk.i32_at("parent", index)?;
        let parent = if parent < 0 {
            None
        } else if parent as u32 >= count {
            return Err(DiagramChunkError::InvalidParent(parent));
        } else {
            Some(parent as u32)
        };
        let name_start = chunk.u32_at("name_start", index)?;
        let name_len = chunk.u32_at("name_len", index)?;
        Ok(DiagramGraph {
            parent,
            kind: chunk.u8_at("kind", index)?,
            name: self.string(name_start, name_len)?,
            name_html: chunk.bool_at("name_html", index)?,
            strict: chunk.bool_at("strict", index)?,
            seq: chunk.u64_at("seq", index)?,
            anon_seq: chunk.u64_at("anon_seq", index)?,
            graph_seq: chunk.u64_at("graph_seq", index)?,
            graph_attrs: chunk.u32_at("graph_attrs", index)?,
            node_attrs: chunk.u32_at("node_attrs", index)?,
            edge_attrs: chunk.u32_at("edge_attrs", index)?,
            own_attrs: chunk.u32_at("own_attrs", index)?,
            event_start: chunk.u32_at("event_start", index)?,
            event_count: chunk.u32_at("event_count", index)?,
            cmd_start: chunk.u32_at("cmd_start", index)?,
            cmd_count: chunk.u32_at("cmd_count", index)?,
            dict_start: chunk.u32_at("dict_start", index)?,
            dict_count: chunk.u32_at("dict_count", index)?,
            edge_start: chunk.u32_at("edge_start", index)?,
            edge_count: chunk.u32_at("edge_count", index)?,
        })
    }

    pub fn node(&self, index: u32) -> Result<DiagramNode<'_>, DiagramChunkError> {
        let count = self.node_count()?;
        self.row_u32("node", index, count)?;
        let chunk = self.chunk(4);
        let start = chunk.u32_at("name_start", index)?;
        let len = chunk.u32_at("name_len", index)?;
        Ok(DiagramNode {
            name: self.string(start, len)?,
            html: chunk.bool_at("html", index)?,
            attrs: chunk.u32_at("attrs", index)?,
        })
    }

    pub fn edge(&self, index: u32) -> Result<DiagramEdge<'_>, DiagramChunkError> {
        let count = self.edge_count()?;
        self.row_u32("edge", index, count)?;
        let chunk = self.chunk(5);
        let start = chunk.u32_at("key_start", index)?;
        let len = chunk.u32_at("key_len", index)?;
        Ok(DiagramEdge {
            tail: chunk.u32_at("tail", index)?,
            head: chunk.u32_at("head", index)?,
            key: self.string(start, len)?,
            attrs: chunk.u32_at("attrs", index)?,
        })
    }

    pub fn dict_entry(&self, row: u32) -> Result<(&str, u32), DiagramChunkError> {
        let chunk = self.chunk(6);
        self.row_u32("dict", row, chunk.records())?;
        let start = chunk.u32_at("key_start", row)?;
        let len = chunk.u32_at("key_len", row)?;
        Ok((self.string(start, len)?, chunk.u32_at("node", row)?))
    }

    pub fn event(&self, row: u32) -> Result<DiagramEvent, DiagramChunkError> {
        let chunk = self.chunk(9);
        self.row_u32("event", row, chunk.records())?;
        let kind = chunk.u8_at("kind", row)?;
        let node = chunk.u32_at("node", row)?;
        match kind {
            0 => Ok(DiagramEvent::GraphOpen),
            1 => Ok(DiagramEvent::SubgraphOpen),
            2 => Ok(DiagramEvent::Node(node)),
            _ => Err(DiagramChunkError::BadChunkKind { index: 9 }),
        }
    }

    pub fn cmd_attr(&self, row: u32) -> Result<(&str, &str), DiagramChunkError> {
        let chunk = self.chunk(10);
        self.row_u32("cmd_attr", row, chunk.records())?;
        let name = self.string(
            chunk.u32_at("name_start", row)?,
            chunk.u32_at("name_len", row)?,
        )?;
        let value = self.string(
            chunk.u32_at("value_start", row)?,
            chunk.u32_at("value_len", row)?,
        )?;
        Ok((name, value))
    }

    pub fn attr_table_count(&self) -> Result<u32, DiagramChunkError> {
        Ok(self.header.tables)
    }

    pub fn attr_table_range(&self, table: u32) -> Result<(u32, u32), DiagramChunkError> {
        self.attr_rows(table)
    }

    pub fn attr_at_range(
        &self,
        start: u32,
        count: u32,
        index: u32,
    ) -> Result<AttrValue<'_>, DiagramChunkError> {
        if index >= count {
            return Err(DiagramChunkError::RowOutOfRange {
                what: "attr",
                row: start + index,
                count,
            });
        }
        let row = start + index;
        let attrs = self.chunk(8);
        let bytes = attrs.row(row)?;
        let symbol = SymbolId(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]));
        let value_start = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
        let value_len = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
        let print = bytes[12] != 0;
        let html = bytes[13] != 0;
        Ok(AttrValue {
            key: self.symbol(symbol)?,
            value: self.string(value_start, value_len)?,
            print,
            html,
        })
    }

    pub fn attr_get_range(
        &self,
        start: u32,
        count: u32,
        key: &str,
    ) -> Result<Option<AttrValue<'_>>, DiagramChunkError> {
        let attrs = self.chunk(8);
        if start as usize + count as usize > attrs.records() as usize {
            return Err(DiagramChunkError::TableOutOfRange(0));
        }
        let target = key.as_bytes();
        let mut lo = start;
        let mut hi = start + count;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let row = attrs.row(mid)?;
            let symbol = SymbolId(u32::from_le_bytes([row[0], row[1], row[2], row[3]]));
            let mid_key = self.symbol_bytes(symbol)?;
            match mid_key.cmp(target) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => {
                    return self.attr_at_range(start, count, mid - start).map(Some);
                }
            }
        }
        Ok(None)
    }

    fn attr_rows(&self, table: u32) -> Result<(u32, u32), DiagramChunkError> {
        let tables = self.chunk(7);
        if table >= tables.records() {
            return Err(DiagramChunkError::TableOutOfRange(table));
        }
        let bytes = tables.row(table)?;
        let start = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        let count = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
        Ok((start, count))
    }

    pub fn attr_len(&self, table: u32) -> Result<u32, DiagramChunkError> {
        let (_, count) = self.attr_rows(table)?;
        let attrs = self.chunk(8);
        if count as usize > attrs.records() as usize {
            return Err(DiagramChunkError::TableOutOfRange(table));
        }
        Ok(count)
    }

    pub fn attr_at(&self, table: u32, index: u32) -> Result<AttrValue<'_>, DiagramChunkError> {
        let (start, count) = self.attr_rows(table)?;
        self.attr_at_range(start, count, index)
    }

    pub fn attr_get(
        &self,
        table: u32,
        key: &str,
    ) -> Result<Option<AttrValue<'_>>, DiagramChunkError> {
        let (start, count) = self.attr_rows(table)?;
        self.attr_get_range(start, count, key)
    }

    pub fn attr_rows_iter(
        &self,
        table: u32,
    ) -> Result<
        impl Iterator<Item = Result<AttrValue<'_>, DiagramChunkError>> + '_,
        DiagramChunkError,
    > {
        let count = self.attr_len(table)?;
        Ok((0..count).map(move |index| self.attr_at(table, index)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttrTableRange {
    pub table: u32,
    pub start: u32,
    pub count: u32,
}

pub struct DiagramChunkBuilder {
    symbols: ChunkBuilder,
    graphs: ChunkBuilder,
    nodes: ChunkBuilder,
    edges: ChunkBuilder,
    dict: ChunkBuilder,
    events: ChunkBuilder,
    cmd_attrs: ChunkBuilder,
    attr_tables: Vec<MutableAttrTable>,
    attr_rows_total: u32,
    blob: Vec<u8>,
    symbol_ids: BTreeMap<String, SymbolId>,
    symbol_offsets: Vec<(u32, u32)>,
    symbol_rows: u32,
}

const ATTR_ROW_LEN: usize = 14;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RowWire {
    symbol: SymbolId,
    value_start: u32,
    value_len: u32,
    print: bool,
    html: bool,
}

impl RowWire {
    fn encode(self) -> [u8; ATTR_ROW_LEN] {
        let mut out = [0u8; ATTR_ROW_LEN];
        out[0..4].copy_from_slice(&self.symbol.0.to_le_bytes());
        out[4..8].copy_from_slice(&self.value_start.to_le_bytes());
        out[8..12].copy_from_slice(&self.value_len.to_le_bytes());
        out[12] = u8::from(self.print);
        out[13] = u8::from(self.html);
        out
    }

    fn decode(bytes: &[u8]) -> RowWire {
        RowWire {
            symbol: SymbolId(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])),
            value_start: u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]),
            value_len: u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]),
            print: bytes[12] != 0,
            html: bytes[13] != 0,
        }
    }
}

struct MutableAttrTable {
    rows: Vec<u8>,
}

impl MutableAttrTable {
    fn new() -> MutableAttrTable {
        MutableAttrTable { rows: Vec::new() }
    }

    fn len(&self) -> u32 {
        (self.rows.len() / ATTR_ROW_LEN) as u32
    }

    fn row(&self, index: usize) -> RowWire {
        let at = index * ATTR_ROW_LEN;
        RowWire::decode(&self.rows[at..at + ATTR_ROW_LEN])
    }

    fn row_mut_ptr(&mut self, index: usize) -> &mut [u8] {
        let at = index * ATTR_ROW_LEN;
        &mut self.rows[at..at + ATTR_ROW_LEN]
    }

    fn push(&mut self, row: RowWire) {
        self.rows.extend_from_slice(&row.encode());
    }

    fn insert(&mut self, index: usize, row: RowWire) {
        let at = index * ATTR_ROW_LEN;
        self.rows.splice(at..at, row.encode());
    }

    fn replace_rows(&mut self, rows: Vec<u8>) {
        debug_assert_eq!(rows.len() % ATTR_ROW_LEN, 0);
        self.rows = rows;
    }
}

/// Span/flag copy of an attribute row inside a mutable parse table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttrRowSpan {
    pub start: u32,
    pub len: u32,
    pub print: bool,
    pub html: bool,
}

pub struct AttrTableWriter<'a> {
    builder: &'a mut DiagramChunkBuilder,
    table: u32,
    previous: Option<SymbolId>,
}

impl AttrTableWriter<'_> {
    pub fn row(
        &mut self,
        key: &str,
        value: &str,
        print: bool,
        html: bool,
    ) -> Result<(), DiagramChunkError> {
        if let Some(previous) = self.previous {
            let (start, len) = self.builder.symbol_offsets[previous.0 as usize];
            let prev = &self.builder.blob[start as usize..(start + len) as usize];
            if prev >= key.as_bytes() {
                return Err(DiagramChunkError::InvalidAttrOrder);
            }
        }
        let symbol = self.builder.intern(key)?;
        let (value_start, value_len) = self.builder.push_string(value)?;
        let row = RowWire {
            symbol,
            value_start,
            value_len,
            print,
            html,
        };
        self.builder.push_table_row(self.table, row)?;
        self.previous = Some(symbol);
        Ok(())
    }
}

impl Default for DiagramChunkBuilder {
    fn default() -> Self {
        DiagramChunkBuilder::new()
    }
}

impl DiagramChunkBuilder {
    pub fn new() -> DiagramChunkBuilder {
        DiagramChunkBuilder {
            symbols: ChunkBuilder::new(ChunkKind::Extension, SYMBOL_COLUMNS),
            graphs: ChunkBuilder::new(ChunkKind::Element, GRAPH_COLUMNS),
            nodes: ChunkBuilder::new(ChunkKind::Element, NODE_COLUMNS),
            edges: ChunkBuilder::new(ChunkKind::Element, EDGE_COLUMNS),
            dict: ChunkBuilder::new(ChunkKind::Element, DICT_COLUMNS),
            events: ChunkBuilder::new(ChunkKind::Element, EVENT_COLUMNS),
            cmd_attrs: ChunkBuilder::new(ChunkKind::Attribute, CMD_COLUMNS),
            attr_tables: Vec::new(),
            attr_rows_total: 0,
            blob: Vec::new(),
            symbol_ids: BTreeMap::new(),
            symbol_offsets: Vec::new(),
            symbol_rows: 0,
        }
    }

    fn push_string(&mut self, value: &str) -> Result<(u32, u32), DiagramChunkError> {
        let start = u32::try_from(self.blob.len()).map_err(|_| {
            DiagramChunkError::Chunk(ChunkError::LengthMismatch {
                expected: u32::MAX as usize,
                actual: self.blob.len(),
            })
        })?;
        let len = u32::try_from(value.len()).map_err(|_| {
            DiagramChunkError::Chunk(ChunkError::LengthMismatch {
                expected: u32::MAX as usize,
                actual: value.len(),
            })
        })?;
        self.blob.extend_from_slice(value.as_bytes());
        Ok((start, len))
    }

    fn intern(&mut self, key: &str) -> Result<SymbolId, DiagramChunkError> {
        if let Some(id) = self.symbol_ids.get(key) {
            return Ok(*id);
        }
        let (start, len) = self.push_string(key)?;
        let id = SymbolId(self.symbol_rows);
        self.symbol_ids.insert(key.to_string(), id);
        self.symbols.push_row(&[Cell::U32(start), Cell::U32(len)])?;
        self.symbol_offsets.push((start, len));
        self.symbol_rows += 1;
        Ok(id)
    }

    /// Intern an attribute value in the shared byte blob, returning its span.
    pub fn intern_value(&mut self, value: &str) -> Result<(u32, u32), DiagramChunkError> {
        self.push_string(value)
    }

    fn symbol_key(&self, id: SymbolId) -> Option<&str> {
        let (start, len) = *self.symbol_offsets.get(id.0 as usize)?;
        std::str::from_utf8(self.blob.get(start as usize..(start + len) as usize)?).ok()
    }

    fn table_ref(&self, table: u32) -> Result<&MutableAttrTable, DiagramChunkError> {
        self.attr_tables
            .get(table as usize)
            .ok_or(DiagramChunkError::TableOutOfRange(table))
    }

    fn find_key_row(&self, table: &MutableAttrTable, key: &str) -> Result<usize, usize> {
        let mut lo = 0usize;
        let mut hi = table.len() as usize;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let row = table.row(mid);
            let mid_key = self.symbol_key(row.symbol).unwrap_or("");
            match mid_key.as_bytes().cmp(key.as_bytes()) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => return Ok(mid),
            }
        }
        Err(lo)
    }

    fn push_table_row(&mut self, table: u32, row: RowWire) -> Result<(), DiagramChunkError> {
        if table as usize >= self.attr_tables.len() {
            return Err(DiagramChunkError::TableOutOfRange(table));
        }
        self.attr_tables[table as usize].push(row);
        self.attr_rows_total =
            self.attr_rows_total
                .checked_add(1)
                .ok_or(DiagramChunkError::Chunk(ChunkError::LengthMismatch {
                    expected: u32::MAX as usize,
                    actual: u32::MAX as usize,
                }))?;
        Ok(())
    }

    /// Create an empty mutable attribute table owned by the builder.
    pub fn create_attr_table(&mut self) -> u32 {
        let id = self.attr_tables.len() as u32;
        self.attr_tables.push(MutableAttrTable::new());
        id
    }

    pub fn table_len(&self, table: u32) -> usize {
        self.table_ref(table).map(|t| t.len() as usize).unwrap_or(0)
    }

    pub fn table_get(&self, table: u32, key: &str) -> Option<AttrValue<'_>> {
        let table = self.table_ref(table).ok()?;
        let index = self.find_key_row(table, key).ok()?;
        let row = table.row(index);
        let key = self.symbol_key(row.symbol)?;
        let value = std::str::from_utf8(
            self.blob
                .get(row.value_start as usize..(row.value_start + row.value_len) as usize)?,
        )
        .ok()?;
        Some(AttrValue {
            key,
            value,
            print: row.print,
            html: row.html,
        })
    }

    pub fn table_at(&self, table: u32, index: usize) -> Option<AttrValue<'_>> {
        let table = self.table_ref(table).ok()?;
        if index >= table.len() as usize {
            return None;
        }
        let row = table.row(index);
        let key = self.symbol_key(row.symbol)?;
        let value = std::str::from_utf8(
            self.blob
                .get(row.value_start as usize..(row.value_start + row.value_len) as usize)?,
        )
        .ok()?;
        Some(AttrValue {
            key,
            value,
            print: row.print,
            html: row.html,
        })
    }

    pub fn table_row_span(&self, table: u32, key: &str) -> Option<AttrRowSpan> {
        let table = self.table_ref(table).ok()?;
        let index = self.find_key_row(table, key).ok()?;
        let row = table.row(index);
        Some(AttrRowSpan {
            start: row.value_start,
            len: row.value_len,
            print: row.print,
            html: row.html,
        })
    }

    /// Set one attribute row using an already interned value span.
    ///
    /// Updating an existing row preserves its `print` flag; inserting a new
    /// row starts with `print = false`, matching `AttrList::set_with_html`.
    pub fn table_set_span(
        &mut self,
        table: u32,
        key: &str,
        start: u32,
        len: u32,
        html: bool,
    ) -> Result<(), DiagramChunkError> {
        let symbol = self.intern(key)?;
        let existing = {
            let table_ref = self.table_ref(table)?;
            self.find_key_row(table_ref, key).ok()
        };
        if let Some(index) = existing {
            let row = self.attr_tables[table as usize].row_mut_ptr(index);
            row[4..8].copy_from_slice(&start.to_le_bytes());
            row[8..12].copy_from_slice(&len.to_le_bytes());
            row[13] = u8::from(html);
            return Ok(());
        }
        let table_ref = self.table_ref(table)?;
        let index = self.find_key_row(table_ref, key).unwrap_err();
        let row = RowWire {
            symbol,
            value_start: start,
            value_len: len,
            print: false,
            html,
        };
        self.attr_tables[table as usize].insert(index, row);
        self.attr_rows_total =
            self.attr_rows_total
                .checked_add(1)
                .ok_or(DiagramChunkError::Chunk(ChunkError::LengthMismatch {
                    expected: u32::MAX as usize,
                    actual: u32::MAX as usize,
                }))?;
        Ok(())
    }

    pub fn table_set(
        &mut self,
        table: u32,
        key: &str,
        value: &str,
        html: bool,
    ) -> Result<(), DiagramChunkError> {
        let (start, len) = self.push_string(value)?;
        self.table_set_span(table, key, start, len, html)
    }

    /// Replace only the value of an existing row, preserving its flags.
    pub fn table_set_value_span(
        &mut self,
        table: u32,
        key: &str,
        start: u32,
        len: u32,
    ) -> Result<(), DiagramChunkError> {
        let table_ref = self.table_ref(table)?;
        let index = self
            .find_key_row(table_ref, key)
            .map_err(|_| DiagramChunkError::InvalidAttrOrder)?;
        let row = self.attr_tables[table as usize].row_mut_ptr(index);
        row[4..8].copy_from_slice(&start.to_le_bytes());
        row[8..12].copy_from_slice(&len.to_le_bytes());
        Ok(())
    }

    pub fn table_mark_print(
        &mut self,
        table: u32,
        key: &str,
        print: bool,
    ) -> Result<(), DiagramChunkError> {
        let table_ref = self.table_ref(table)?;
        let Ok(index) = self.find_key_row(table_ref, key) else {
            return Ok(());
        };
        self.attr_tables[table as usize].row_mut_ptr(index)[12] = u8::from(print);
        Ok(())
    }

    /// Clone a table's pre-encoded rows, sharing value spans in the blob.
    pub fn table_clone(&mut self, src: u32) -> Result<u32, DiagramChunkError> {
        let rows = self.table_ref(src)?.rows.clone();
        let count = (rows.len() / ATTR_ROW_LEN) as u32;
        let id = self.attr_tables.len() as u32;
        self.attr_tables.push(MutableAttrTable { rows });
        self.attr_rows_total =
            self.attr_rows_total
                .checked_add(count)
                .ok_or(DiagramChunkError::Chunk(ChunkError::LengthMismatch {
                    expected: u32::MAX as usize,
                    actual: u32::MAX as usize,
                }))?;
        Ok(id)
    }

    /// Reset `dst` to the merged default rows of `chain` (root-first).
    ///
    /// Row bytes and value spans are copied directly; `print` starts false
    /// exactly like copying inherited defaults through `set_with_html`.
    pub fn table_inherit(&mut self, dst: u32, chain: &[u32]) -> Result<(), DiagramChunkError> {
        if dst as usize >= self.attr_tables.len() {
            return Err(DiagramChunkError::TableOutOfRange(dst));
        }
        let mut merged: Vec<RowWire> = Vec::new();
        for &src in chain {
            let table = self.table_ref(src)?;
            for index in 0..table.len() as usize {
                let row = table.row(index);
                if let Some(slot) = merged.iter_mut().find(|slot| slot.symbol == row.symbol) {
                    slot.value_start = row.value_start;
                    slot.value_len = row.value_len;
                    slot.html = row.html;
                    slot.print = false;
                } else {
                    merged.push(RowWire {
                        symbol: row.symbol,
                        value_start: row.value_start,
                        value_len: row.value_len,
                        print: false,
                        html: row.html,
                    });
                }
            }
        }
        merged.sort_by(|a, b| {
            self.symbol_key(a.symbol)
                .unwrap_or("")
                .as_bytes()
                .cmp(self.symbol_key(b.symbol).unwrap_or("").as_bytes())
        });
        let mut rows = Vec::with_capacity(merged.len() * ATTR_ROW_LEN);
        for row in merged {
            rows.extend_from_slice(&row.encode());
        }
        let old = self.attr_tables[dst as usize].len();
        let new = (rows.len() / ATTR_ROW_LEN) as u32;
        self.attr_tables[dst as usize].replace_rows(rows);
        self.attr_rows_total = self
            .attr_rows_total
            .saturating_sub(old)
            .checked_add(new)
            .ok_or(DiagramChunkError::Chunk(ChunkError::LengthMismatch {
                expected: u32::MAX as usize,
                actual: u32::MAX as usize,
            }))?;
        Ok(())
    }

    pub fn add_attr_table_with<F>(&mut self, fill: F) -> Result<u32, DiagramChunkError>
    where
        F: FnOnce(&mut AttrTableWriter<'_>) -> Result<(), DiagramChunkError>,
    {
        self.add_attr_table_ranged_with(fill)
            .map(|range| range.table)
    }

    pub fn add_attr_table_ranged_with<F>(
        &mut self,
        fill: F,
    ) -> Result<AttrTableRange, DiagramChunkError>
    where
        F: FnOnce(&mut AttrTableWriter<'_>) -> Result<(), DiagramChunkError>,
    {
        let table = self.create_attr_table();
        let start = self.attr_rows_total;
        {
            let mut writer = AttrTableWriter {
                builder: self,
                table,
                previous: None,
            };
            fill(&mut writer)?;
        }
        let count = self.attr_tables[table as usize].len();
        Ok(AttrTableRange {
            table,
            start,
            count,
        })
    }

    pub fn add_attr_table<'a, I>(&mut self, rows: I) -> Result<u32, DiagramChunkError>
    where
        I: IntoIterator<Item = AttrRow<'a>>,
    {
        self.add_attr_table_with(|writer| {
            for row in rows {
                writer.row(row.key, row.value, row.print, row.html)?;
            }
            Ok(())
        })
    }

    pub fn push_node_with<F>(
        &mut self,
        name: &str,
        html: bool,
        attrs: F,
    ) -> Result<u32, DiagramChunkError>
    where
        F: FnOnce(&mut AttrTableWriter<'_>) -> Result<(), DiagramChunkError>,
    {
        let table = self.add_attr_table_with(attrs)?;
        let (start, len) = self.push_string(name)?;
        let index = self.nodes.rows();
        self.nodes.push_row(&[
            Cell::U32(start),
            Cell::U32(len),
            Cell::Bool(html),
            Cell::U32(table),
        ])?;
        Ok(index)
    }

    pub fn push_node_with_table(
        &mut self,
        name: &str,
        html: bool,
        attrs: u32,
    ) -> Result<u32, DiagramChunkError> {
        let (start, len) = self.push_string(name)?;
        let index = self.nodes.rows();
        self.nodes.push_row(&[
            Cell::U32(start),
            Cell::U32(len),
            Cell::Bool(html),
            Cell::U32(attrs),
        ])?;
        Ok(index)
    }

    pub fn push_node<'a, I>(
        &mut self,
        name: &str,
        html: bool,
        attrs: I,
    ) -> Result<u32, DiagramChunkError>
    where
        I: IntoIterator<Item = AttrRow<'a>>,
    {
        self.push_node_with(name, html, |writer| {
            for row in attrs {
                writer.row(row.key, row.value, row.print, row.html)?;
            }
            Ok(())
        })
    }

    pub fn push_edge_with<F>(
        &mut self,
        tail: u32,
        head: u32,
        key: &str,
        attrs: F,
    ) -> Result<u32, DiagramChunkError>
    where
        F: FnOnce(&mut AttrTableWriter<'_>) -> Result<(), DiagramChunkError>,
    {
        let table = self.add_attr_table_with(attrs)?;
        let (start, len) = self.push_string(key)?;
        let index = self.edges.rows();
        self.edges.push_row(&[
            Cell::U32(tail),
            Cell::U32(head),
            Cell::U32(start),
            Cell::U32(len),
            Cell::U32(table),
        ])?;
        Ok(index)
    }

    pub fn push_edge_with_table(
        &mut self,
        tail: u32,
        head: u32,
        key: &str,
        attrs: u32,
    ) -> Result<u32, DiagramChunkError> {
        let (start, len) = self.push_string(key)?;
        let index = self.edges.rows();
        self.edges.push_row(&[
            Cell::U32(tail),
            Cell::U32(head),
            Cell::U32(start),
            Cell::U32(len),
            Cell::U32(attrs),
        ])?;
        Ok(index)
    }

    pub fn push_edge<'a, I>(
        &mut self,
        tail: u32,
        head: u32,
        key: &str,
        attrs: I,
    ) -> Result<u32, DiagramChunkError>
    where
        I: IntoIterator<Item = AttrRow<'a>>,
    {
        self.push_edge_with(tail, head, key, |writer| {
            for row in attrs {
                writer.row(row.key, row.value, row.print, row.html)?;
            }
            Ok(())
        })
    }

    pub fn push_dict_entry(&mut self, key: &str, node: u32) -> Result<u32, DiagramChunkError> {
        let (start, len) = self.push_string(key)?;
        let row = self.dict.rows();
        self.dict
            .push_row(&[Cell::U32(start), Cell::U32(len), Cell::U32(node)])?;
        Ok(row)
    }

    pub fn push_event(&mut self, event: DiagramEvent) -> Result<u32, DiagramChunkError> {
        let row = self.events.rows();
        let (kind, node) = match event {
            DiagramEvent::GraphOpen => (0, 0),
            DiagramEvent::SubgraphOpen => (1, 0),
            DiagramEvent::Node(node) => (2, node),
        };
        self.events.push_row(&[Cell::U8(kind), Cell::U32(node)])?;
        Ok(row)
    }

    pub fn push_cmd_attr(&mut self, name: &str, value: &str) -> Result<u32, DiagramChunkError> {
        let (name_start, name_len) = self.push_string(name)?;
        let (value_start, value_len) = self.push_string(value)?;
        let row = self.cmd_attrs.rows();
        self.cmd_attrs.push_row(&[
            Cell::U32(name_start),
            Cell::U32(name_len),
            Cell::U32(value_start),
            Cell::U32(value_len),
        ])?;
        Ok(row)
    }

    pub fn push_graph(&mut self, record: &GraphRecord<'_>) -> Result<u32, DiagramChunkError> {
        let (name_start, name_len) = self.push_string(record.name)?;
        let index = self.graphs.rows();
        let parent = record.parent.map(|p| p as i32).unwrap_or(-1);
        if record.parent.is_some_and(|p| p >= index) {
            return Err(DiagramChunkError::InvalidParent(parent));
        }
        self.graphs.push_row(&[
            Cell::I32(parent),
            Cell::U8(record.kind),
            Cell::U32(name_start),
            Cell::U32(name_len),
            Cell::Bool(record.name_html),
            Cell::Bool(record.strict),
            Cell::U64(record.seq),
            Cell::U64(record.anon_seq),
            Cell::U64(record.graph_seq),
            Cell::U32(record.graph_attrs),
            Cell::U32(record.node_attrs),
            Cell::U32(record.edge_attrs),
            Cell::U32(record.own_attrs),
            Cell::U32(record.event_start),
            Cell::U32(record.event_count),
            Cell::U32(record.cmd_start),
            Cell::U32(record.cmd_count),
            Cell::U32(record.dict_start),
            Cell::U32(record.dict_count),
            Cell::U32(record.edge_start),
            Cell::U32(record.edge_count),
        ])?;
        Ok(index)
    }

    pub fn node_rows(&self) -> u32 {
        self.nodes.rows()
    }

    pub fn edge_rows(&self) -> u32 {
        self.edges.rows()
    }

    pub fn dict_rows(&self) -> u32 {
        self.dict.rows()
    }

    pub fn event_rows(&self) -> u32 {
        self.events.rows()
    }

    pub fn cmd_rows(&self) -> u32 {
        self.cmd_attrs.rows()
    }

    pub fn graph_rows(&self) -> u32 {
        self.graphs.rows()
    }

    pub fn finish(self) -> Result<DiagramChunk, DiagramChunkError> {
        self.finish_with_threads(None)
    }

    fn finish_with_threads(
        self,
        threads: Option<usize>,
    ) -> Result<DiagramChunk, DiagramChunkError> {
        let DiagramChunkBuilder {
            symbols,
            graphs,
            nodes,
            edges,
            dict,
            events,
            cmd_attrs,
            attr_tables,
            attr_rows_total,
            blob,
            symbol_ids: _,
            symbol_offsets: _,
            symbol_rows,
        } = self;
        let bytes = ChunkBuilder::from_u8_column(ChunkKind::Extension, "byte", blob)?;
        let mut tables_builder = ChunkBuilder::new(ChunkKind::Element, TABLE_COLUMNS);
        let mut attr_rows = Vec::with_capacity(attr_rows_total as usize * ATTR_ROW_LEN);
        let mut start = 0u32;
        for table in &attr_tables {
            let count = table.len();
            tables_builder.push_row(&[Cell::U32(start), Cell::U32(count)])?;
            attr_rows.extend_from_slice(&table.rows);
            start = start.checked_add(count).ok_or(DiagramChunkError::Chunk(
                ChunkError::LengthMismatch {
                    expected: u32::MAX as usize,
                    actual: u32::MAX as usize,
                },
            ))?;
        }
        if start != attr_rows_total {
            return Err(DiagramChunkError::CountMismatch {
                what: "attribute rows",
                expected: attr_rows_total,
                actual: start,
            });
        }
        let attrs_chunk = Chunk::from_record_rows(
            ChunkKind::Attribute,
            ATTR_COLUMNS,
            &attr_rows,
            attr_rows_total,
        )?;
        let tables_chunk = tables_builder.finish()?;
        let table_count = attr_tables.len() as u32;
        let mut header = ChunkBuilder::new(ChunkKind::Document, HEADER_COLUMNS);
        header.push_row(&[
            Cell::U32(HEADER_MAGIC),
            Cell::U32(FORMAT_VERSION),
            Cell::U32(graphs.rows()),
            Cell::U32(nodes.rows()),
            Cell::U32(edges.rows()),
            Cell::U32(symbol_rows),
            Cell::U32(table_count),
            Cell::U32(attr_rows_total),
        ])?;
        let builders: [&ChunkBuilder; 7] = [
            &symbols, &graphs, &nodes, &edges, &dict, &events, &cmd_attrs,
        ];
        #[cfg(all(feature = "datapar", not(target_family = "wasm")))]
        let results = match threads {
            Some(threads) => {
                crate::datapar::par_map_exact_with_threads(&builders, threads, |_, builder| {
                    builder.finish_ref().map_err(DiagramChunkError::from)
                })
            }
            None => crate::datapar::par_map_exact(&builders, |_, builder| {
                builder.finish_ref().map_err(DiagramChunkError::from)
            }),
        };
        #[cfg(not(all(feature = "datapar", not(target_family = "wasm"))))]
        let results: Vec<Result<Chunk, DiagramChunkError>> = {
            let _ = threads;
            builders
                .iter()
                .map(|builder| builder.finish_ref().map_err(DiagramChunkError::from))
                .collect()
        };
        let mut tail = Vec::with_capacity(builders.len());
        for result in results {
            tail.push(result?);
        }
        let mut tail = tail.into_iter();
        let mut chunks = Vec::with_capacity(CHUNK_COUNT);
        chunks.push(header.finish()?);
        let next = |tail: &mut std::vec::IntoIter<Chunk>| {
            tail.next().ok_or(DiagramChunkError::UnexpectedChunkCount {
                expected: CHUNK_COUNT,
                actual: 0,
            })
        };
        chunks.push(next(&mut tail)?);
        chunks.push(bytes);
        chunks.push(next(&mut tail)?);
        chunks.push(next(&mut tail)?);
        chunks.push(next(&mut tail)?);
        chunks.push(next(&mut tail)?);
        chunks.push(tables_chunk);
        chunks.push(attrs_chunk);
        chunks.push(next(&mut tail)?);
        chunks.push(next(&mut tail)?);
        DiagramChunk::from_chunks(chunks)
    }
}

pub fn encode_diagram_chunk_bytes(chunk: &DiagramChunk) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(chunk.chunks.len() as u32).to_le_bytes());
    for part in &chunk.chunks {
        let bytes = part.as_bytes();
        out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(bytes);
    }
    out
}

pub fn decode_diagram_chunk_bytes(bytes: &[u8]) -> Result<DiagramChunk, DiagramChunkError> {
    if bytes.len() < 4 {
        return Err(DiagramChunkError::Chunk(ChunkError::ContainerTooShort));
    }
    let count = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    if count != CHUNK_COUNT {
        return Err(DiagramChunkError::UnexpectedChunkCount {
            expected: CHUNK_COUNT,
            actual: count,
        });
    }
    let mut cursor = 4usize;
    let mut chunks = Vec::with_capacity(count);
    for _ in 0..count {
        let len_bytes = bytes
            .get(cursor..cursor + 4)
            .ok_or(DiagramChunkError::Chunk(ChunkError::ContainerTooShort))?;
        let len =
            u32::from_le_bytes([len_bytes[0], len_bytes[1], len_bytes[2], len_bytes[3]]) as usize;
        cursor += 4;
        let slice = bytes
            .get(cursor..cursor + len)
            .ok_or(DiagramChunkError::Chunk(ChunkError::ContainerTooShort))?;
        chunks.push(Chunk::from_bytes(slice.to_vec())?);
        cursor += len;
    }
    if cursor != bytes.len() {
        return Err(DiagramChunkError::Chunk(ChunkError::LengthMismatch {
            expected: cursor,
            actual: bytes.len(),
        }));
    }
    DiagramChunk::from_chunks(chunks)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_builder() -> DiagramChunkBuilder {
        let mut b = DiagramChunkBuilder::new();
        let n0 = b
            .push_node(
                "a",
                false,
                [
                    AttrRow {
                        key: "label",
                        value: "A",
                        print: true,
                        html: false,
                    },
                    AttrRow {
                        key: "shape",
                        value: "box",
                        print: false,
                        html: true,
                    },
                ],
            )
            .unwrap();
        let n1 = b.push_node("b", true, std::iter::empty()).unwrap();
        let e0 = b
            .push_edge(
                n0,
                n1,
                "e1",
                [AttrRow {
                    key: "label",
                    value: "edge",
                    print: false,
                    html: false,
                }],
            )
            .unwrap();
        let d0 = b.push_dict_entry("a", n0).unwrap();
        let d1 = b.push_dict_entry("b", n1).unwrap();
        let ev = b.push_event(DiagramEvent::GraphOpen).unwrap();
        let ev2 = b.push_event(DiagramEvent::Node(n0)).unwrap();
        let cmd = b.push_cmd_attr("rankdir", "LR").unwrap();
        let ga = b
            .add_attr_table([AttrRow {
                key: "bgcolor",
                value: "white",
                print: true,
                html: false,
            }])
            .unwrap();
        let na = b.add_attr_table(std::iter::empty::<AttrRow<'_>>()).unwrap();
        let ea = b.add_attr_table(std::iter::empty::<AttrRow<'_>>()).unwrap();
        let oa = b.add_attr_table(std::iter::empty::<AttrRow<'_>>()).unwrap();
        b.push_graph(&GraphRecord {
            parent: None,
            kind: 0,
            name: "G",
            name_html: false,
            strict: true,
            seq: 7,
            anon_seq: 2,
            graph_seq: 3,
            graph_attrs: ga,
            node_attrs: na,
            edge_attrs: ea,
            own_attrs: oa,
            event_start: ev,
            event_count: 2,
            cmd_start: cmd,
            cmd_count: 1,
            dict_start: d0,
            dict_count: 2,
            edge_start: e0,
            edge_count: 1,
        })
        .unwrap();
        assert_eq!(ev2, ev + 1);
        assert_eq!(d1, d0 + 1);
        b
    }

    fn sample() -> DiagramChunk {
        sample_builder().finish().unwrap()
    }

    #[test]
    fn diagram_chunk_round_trips_records_and_attributes() {
        let chunk = sample();
        let header = chunk.header().unwrap();
        assert_eq!(header.graphs, 1);
        assert_eq!(header.nodes, 2);
        assert_eq!(header.edges, 1);
        let graph = chunk.graph(0).unwrap();
        assert_eq!(graph.name, "G");
        assert_eq!(graph.kind, 0);
        assert!(graph.strict);
        assert_eq!(graph.seq, 7);
        assert_eq!(graph.anon_seq, 2);
        assert_eq!(graph.graph_seq, 3);
        assert_eq!(graph.parent, None);
        let node = chunk.node(0).unwrap();
        assert_eq!(node.name, "a");
        assert!(!node.html);
        assert_eq!(
            chunk.attr_get(node.attrs, "label").unwrap().unwrap().value,
            "A"
        );
        let shape = chunk.attr_get(node.attrs, "shape").unwrap().unwrap();
        assert!(shape.html);
        assert!(!shape.print);
        let edge = chunk.edge(0).unwrap();
        assert_eq!(edge.tail, 0);
        assert_eq!(edge.head, 1);
        assert_eq!(edge.key, "e1");
        assert_eq!(
            chunk.attr_get(edge.attrs, "label").unwrap().unwrap().value,
            "edge"
        );
        let (key, node_id) = chunk.dict_entry(1).unwrap();
        assert_eq!((key, node_id), ("b", 1));
        assert_eq!(chunk.string(0, 0).unwrap(), "");
        let node1 = chunk.node(1).unwrap();
        assert_eq!(node1.name, "b");
        assert!(node1.html);
        let bg = chunk
            .attr_get(graph.graph_attrs, "bgcolor")
            .unwrap()
            .unwrap();
        assert_eq!(bg.value, "white");
        assert!(bg.print);
        assert!(
            chunk
                .attr_get(graph.graph_attrs, "missing")
                .unwrap()
                .is_none()
        );
        assert_eq!(chunk.event(0).unwrap(), DiagramEvent::GraphOpen);
        assert_eq!(chunk.event(1).unwrap(), DiagramEvent::Node(0));
        assert_eq!(chunk.cmd_attr(0).unwrap(), ("rankdir", "LR"));
    }

    #[test]
    fn diagram_chunk_bytes_round_trip_and_determinism() {
        let first = sample();
        let second = sample();
        assert!(first.equivalent(&second));
        let bytes = encode_diagram_chunk_bytes(&first);
        assert_eq!(bytes, encode_diagram_chunk_bytes(&second));
        let decoded = decode_diagram_chunk_bytes(&bytes).unwrap();
        assert!(decoded.equivalent(&first));
        assert_eq!(decoded.byte_len(), first.byte_len());
        assert!(decoded.byte_len() > 0);
    }

    #[test]
    fn diagram_chunk_rejects_malformed_inputs() {
        assert!(matches!(
            DiagramChunk::from_chunks(vec![]),
            Err(DiagramChunkError::UnexpectedChunkCount { .. })
        ));
        let chunk = sample();
        let mut bad = chunk.chunks().to_vec();
        bad[0] = Chunk::from_bytes(
            ChunkBuilder::new(ChunkKind::Document, HEADER_COLUMNS)
                .finish()
                .unwrap()
                .as_bytes()
                .to_vec(),
        )
        .unwrap();
        assert!(matches!(
            DiagramChunk::from_chunks(bad),
            Err(DiagramChunkError::RowOutOfRange { .. })
        ));
        assert!(matches!(
            decode_diagram_chunk_bytes(&[0, 0, 0, 0]),
            Err(DiagramChunkError::UnexpectedChunkCount { .. })
        ));
        let mut bytes = encode_diagram_chunk_bytes(&chunk);
        let last = bytes.len() - 1;
        bytes[last] ^= 0xff;
        assert!(
            decode_diagram_chunk_bytes(&bytes).is_err() || {
                let decoded = decode_diagram_chunk_bytes(&bytes).unwrap();
                !decoded.equivalent(&chunk)
            }
        );
        let short = &encode_diagram_chunk_bytes(&chunk)[..8];
        assert!(decode_diagram_chunk_bytes(short).is_err());
    }

    #[test]
    fn builder_finish_rejects_out_of_range_rows() {
        let mut b = DiagramChunkBuilder::new();
        b.push_edge_with(0, 1, "bad", |_| Ok(())).unwrap();
        let err = b.finish().unwrap_err();
        assert!(matches!(
            err,
            DiagramChunkError::RowOutOfRange {
                what: "edge endpoint",
                ..
            }
        ));
        let mut b = DiagramChunkBuilder::new();
        let table = b
            .add_attr_table([AttrRow {
                key: "k",
                value: "v",
                print: false,
                html: false,
            }])
            .unwrap();
        assert_eq!(table, 0);
        let chunk = b.finish().unwrap();
        let err = chunk.attr_get(7, "k").unwrap_err();
        assert!(matches!(err, DiagramChunkError::TableOutOfRange(7)));
    }

    #[test]
    fn diagram_chunk_encoding_is_identical_at_1_2_4_threads() {
        let reference = sample_builder().finish_with_threads(Some(1)).unwrap();
        assert!(reference.equivalent(&sample()));
        for threads in [2usize, 4] {
            let parallel = sample_builder().finish_with_threads(Some(threads)).unwrap();
            assert!(
                parallel.equivalent(&reference),
                "thread count {threads} changed diagram chunk bytes"
            );
        }
    }

    #[test]
    fn attr_table_requires_sorted_unique_keys() {
        let mut b = DiagramChunkBuilder::new();
        let err = b
            .add_attr_table([
                AttrRow {
                    key: "b",
                    value: "1",
                    print: false,
                    html: false,
                },
                AttrRow {
                    key: "a",
                    value: "2",
                    print: false,
                    html: false,
                },
            ])
            .unwrap_err();
        assert_eq!(err, DiagramChunkError::InvalidAttrOrder);
    }
}
