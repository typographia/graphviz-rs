//! The cgraph object model: graphs, subgraphs, nodes, edges and attributes.
use crate::cdt::Dict;
use std::sync::{Arc, Mutex, OnceLock};
pub const LOCAL_NAME_PREFIX: char = '%';
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphKind {
    Digraph,
    Graph,
}
pub type NodeId = usize;
#[derive(Clone)]
enum NodeMeta {
    Owned { name: Box<str>, html: bool },
    Row { row: u32 },
}
#[derive(Clone)]
pub struct Node {
    meta: NodeMeta,
    pub attrs: AttrList,
}
impl Node {
    fn owned(name: &str, html: bool, attrs: AttrList) -> Self {
        Node {
            meta: NodeMeta::Owned {
                name: name.into(),
                html,
            },
            attrs,
        }
    }
    pub(crate) fn chunk_row(row: u32, attrs: AttrList) -> Self {
        Node {
            meta: NodeMeta::Row { row },
            attrs,
        }
    }
    fn is_chunk_row(&self) -> bool {
        matches!(self.meta, NodeMeta::Row { .. })
    }
}
#[derive(Clone)]
pub struct Edge {
    pub tail: NodeId,
    pub head: NodeId,
    pub key: String,
    pub attrs: AttrList,
}
impl Edge {
    pub fn is_named(&self) -> bool {
        !self.key.starts_with(LOCAL_NAME_PREFIX)
    }
    pub fn name(&self) -> Option<&str> {
        if self.is_named() {
            Some(&self.key)
        } else {
            None
        }
    }
}
#[derive(Clone)]
pub struct AttrDef {
    pub name: String,
    pub defval: String,
    pub print: bool,
    pub html: bool,
}
/// Borrowed view of one attribute definition row.
///
/// Reads decode a single row from the chunk (or borrow the overlay) without
/// materializing the whole attribute table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttrDefRef<'a> {
    pub name: &'a str,
    pub defval: &'a str,
    pub print: bool,
    pub html: bool,
}
#[derive(Clone)]
struct ChunkedAttrs {
    chunk: Arc<drawing_ir::diagram_chunk::DiagramChunk>,
    base_start: u32,
    base_len: u32,
    overlay: Vec<AttrDef>,
    added: usize,
}

impl ChunkedAttrs {
    fn overlay_pos(&self, name: &str) -> Result<usize, usize> {
        self.overlay.binary_search_by(|d| d.name.as_str().cmp(name))
    }
    fn base_at(&self, index: u32) -> Option<drawing_ir::diagram_chunk::AttrValue<'_>> {
        let value = self
            .chunk
            .attr_at_range(self.base_start, self.base_len, index)
            .ok()?;
        crate::ir_path::note_chunk_attr_read();
        Some(value)
    }
    fn base_value(&self, name: &str) -> Option<drawing_ir::diagram_chunk::AttrValue<'_>> {
        let value = self
            .chunk
            .attr_get_range(self.base_start, self.base_len, name)
            .ok()??;
        crate::ir_path::note_chunk_attr_read();
        Some(value)
    }
    fn base_print(&self, name: &str) -> Option<bool> {
        self.base_value(name).map(|value| value.print)
    }
    fn base_def(&self, name: &str) -> Option<AttrDef> {
        let value = self.base_value(name)?;
        Some(AttrDef {
            name: value.key.to_string(),
            defval: value.value.to_string(),
            print: value.print,
            html: value.html,
        })
    }
}

#[derive(Default)]
pub(crate) struct ParseChunkCell {
    chunk: OnceLock<Arc<drawing_ir::diagram_chunk::DiagramChunk>>,
}

impl ParseChunkCell {
    pub(crate) fn new() -> Self {
        ParseChunkCell {
            chunk: OnceLock::new(),
        }
    }

    pub(crate) fn set(&self, chunk: Arc<drawing_ir::diagram_chunk::DiagramChunk>) -> bool {
        self.chunk.set(chunk).is_ok()
    }

    pub(crate) fn get(&self) -> Option<&Arc<drawing_ir::diagram_chunk::DiagramChunk>> {
        self.chunk.get()
    }
}

#[derive(Clone)]
enum AttrBacking {
    Owned(Vec<AttrDef>),
    Chunked(ChunkedAttrs),
    Parsed {
        table: u32,
        chunk: Arc<ParseChunkCell>,
    },
}

#[derive(Clone)]
pub struct AttrList {
    backing: Arc<AttrBacking>,
}

impl Default for AttrList {
    fn default() -> Self {
        AttrList {
            backing: Arc::new(AttrBacking::Owned(Vec::new())),
        }
    }
}

pub struct AttrIter<'a> {
    inner: AttrIterInner<'a>,
}

enum AttrIterInner<'a> {
    Owned(std::slice::Iter<'a, AttrDef>),
    Chunked {
        attrs: &'a ChunkedAttrs,
        base: u32,
        over: usize,
    },
    Resolved {
        chunk: &'a Arc<drawing_ir::diagram_chunk::DiagramChunk>,
        row: Option<u32>,
        remaining: u32,
    },
}

impl<'a> Iterator for AttrIter<'a> {
    type Item = AttrDefRef<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        match &mut self.inner {
            AttrIterInner::Owned(iter) => iter.next().map(|d| AttrDefRef {
                name: &d.name,
                defval: &d.defval,
                print: d.print,
                html: d.html,
            }),
            AttrIterInner::Chunked { attrs, base, over } => {
                let attrs: &'a ChunkedAttrs = attrs;
                let base_value = if *base < attrs.base_len {
                    attrs.base_at(*base)
                } else {
                    None
                };
                match (base_value, attrs.overlay.get(*over)) {
                    (Some(b), Some(o)) => match b.key.cmp(o.name.as_str()) {
                        std::cmp::Ordering::Less => {
                            *base += 1;
                            Some(AttrDefRef {
                                name: b.key,
                                defval: b.value,
                                print: b.print,
                                html: b.html,
                            })
                        }
                        std::cmp::Ordering::Equal => {
                            *base += 1;
                            *over += 1;
                            Some(AttrDefRef {
                                name: &o.name,
                                defval: &o.defval,
                                print: o.print,
                                html: o.html,
                            })
                        }
                        std::cmp::Ordering::Greater => {
                            *over += 1;
                            Some(AttrDefRef {
                                name: &o.name,
                                defval: &o.defval,
                                print: o.print,
                                html: o.html,
                            })
                        }
                    },
                    (Some(b), None) => {
                        *base += 1;
                        Some(AttrDefRef {
                            name: b.key,
                            defval: b.value,
                            print: b.print,
                            html: b.html,
                        })
                    }
                    (None, Some(o)) => {
                        *over += 1;
                        Some(AttrDefRef {
                            name: &o.name,
                            defval: &o.defval,
                            print: o.print,
                            html: o.html,
                        })
                    }
                    (None, None) => None,
                }
            }
            AttrIterInner::Resolved {
                chunk,
                row,
                remaining,
            } => {
                let chunk: &'a Arc<drawing_ir::diagram_chunk::DiagramChunk> = chunk;
                if *remaining == 0 {
                    return None;
                }
                let current = (*row)?;
                let value = chunk.attr_row(current).ok()?;
                crate::ir_path::note_chunk_attr_read();
                *remaining -= 1;
                *row = if *remaining == 0 {
                    None
                } else {
                    chunk.attr_follow_row(current).ok()?
                };
                Some(AttrDefRef {
                    name: value.key,
                    defval: value.value,
                    print: value.print,
                    html: value.html,
                })
            }
        }
    }
}

impl AttrList {
    /// Rebuild an attribute list from serialized definitions (used by the
    /// Drawing IR adapter to restore the cgraph attribute tables verbatim).
    pub(crate) fn from_defs(defs: Vec<AttrDef>) -> Self {
        AttrList {
            backing: Arc::new(AttrBacking::Owned(defs)),
        }
    }
    pub(crate) fn from_chunk(
        chunk: Arc<drawing_ir::diagram_chunk::DiagramChunk>,
        table: u32,
    ) -> Result<Self, drawing_ir::diagram_chunk::DiagramChunkError> {
        let (base_start, base_len) = chunk.attr_table_range(table)?;
        Ok(AttrList {
            backing: Arc::new(AttrBacking::Chunked(ChunkedAttrs {
                chunk,
                base_start,
                base_len,
                overlay: Vec::new(),
                added: 0,
            })),
        })
    }
    pub(crate) fn from_parsed(table: u32, chunk: Arc<ParseChunkCell>) -> Self {
        AttrList {
            backing: Arc::new(AttrBacking::Parsed { table, chunk }),
        }
    }
    pub(crate) fn parsed_table(&self) -> Option<u32> {
        match self.backing.as_ref() {
            AttrBacking::Parsed { table, chunk } if chunk.get().is_none() => Some(*table),
            AttrBacking::Parsed { .. } | AttrBacking::Owned(_) | AttrBacking::Chunked(_) => None,
        }
    }
    pub(crate) fn parse_cell(&self) -> Option<Arc<ParseChunkCell>> {
        match self.backing.as_ref() {
            AttrBacking::Parsed { chunk, .. } => Some(chunk.clone()),
            AttrBacking::Owned(_) | AttrBacking::Chunked(_) => None,
        }
    }
    pub(crate) fn replace_with_chunk(
        &mut self,
        chunk: Arc<drawing_ir::diagram_chunk::DiagramChunk>,
        base_start: u32,
        base_len: u32,
    ) {
        if let Some(slot) = Arc::get_mut(&mut self.backing) {
            let mut overlay = match slot {
                AttrBacking::Owned(defs) => std::mem::take(defs),
                AttrBacking::Chunked(attrs) => std::mem::take(&mut attrs.overlay),
                AttrBacking::Parsed { .. } => Vec::new(),
            };
            overlay.clear();
            *slot = AttrBacking::Chunked(ChunkedAttrs {
                chunk,
                base_start,
                base_len,
                overlay,
                added: 0,
            });
            return;
        }
        self.backing = Arc::new(AttrBacking::Chunked(ChunkedAttrs {
            chunk,
            base_start,
            base_len,
            overlay: Vec::new(),
            added: 0,
        }));
    }
    pub(crate) fn chunk(&self) -> Option<&Arc<drawing_ir::diagram_chunk::DiagramChunk>> {
        match self.backing.as_ref() {
            AttrBacking::Owned(_) => None,
            AttrBacking::Chunked(c) => Some(&c.chunk),
            AttrBacking::Parsed { chunk, .. } => chunk.get(),
        }
    }
    pub fn is_chunk_backed(&self) -> bool {
        self.chunk().is_some()
    }
    pub fn is_owned_backed(&self) -> bool {
        matches!(self.backing.as_ref(), AttrBacking::Owned(_))
    }
    pub fn is_parser_backed(&self) -> bool {
        matches!(
            self.backing.as_ref(),
            AttrBacking::Parsed { chunk, .. } if chunk.get().is_none()
        )
    }
    fn prepare_write(&mut self) {
        let (table, resolved) = match self.backing.as_ref() {
            AttrBacking::Parsed { table, chunk } => (*table, chunk.get().cloned()),
            AttrBacking::Owned(_) | AttrBacking::Chunked(_) => return,
        };
        let Some(resolved) = resolved else {
            panic!("parse attribute list mutated through AttrList");
        };
        let (base_start, base_len) = resolved.attr_table_range(table).unwrap_or((0, 0));
        let slot = Arc::make_mut(&mut self.backing);
        *slot = AttrBacking::Chunked(ChunkedAttrs {
            chunk: resolved,
            base_start,
            base_len,
            overlay: Vec::new(),
            added: 0,
        });
    }
    pub fn get(&self, name: &str) -> Option<&str> {
        match self.backing.as_ref() {
            AttrBacking::Owned(defs) => {
                let i = defs.binary_search_by(|d| d.name.as_str().cmp(name)).ok()?;
                Some(defs[i].defval.as_str())
            }
            AttrBacking::Chunked(c) => {
                if let Ok(i) = c.overlay_pos(name) {
                    return Some(c.overlay[i].defval.as_str());
                }
                c.base_value(name).map(|value| value.value)
            }
            AttrBacking::Parsed { table, chunk } => {
                let chunk = chunk
                    .get()
                    .expect("parse attribute list read through AttrList");
                let value = chunk.attr_get(*table, name).ok().flatten()?;
                crate::ir_path::note_chunk_attr_read();
                Some(value.value)
            }
        }
    }
    pub fn contains(&self, name: &str) -> bool {
        match self.backing.as_ref() {
            AttrBacking::Owned(defs) => {
                defs.binary_search_by(|d| d.name.as_str().cmp(name)).is_ok()
            }
            AttrBacking::Chunked(c) => c.overlay_pos(name).is_ok() || c.base_value(name).is_some(),
            AttrBacking::Parsed { table, chunk } => {
                let chunk = chunk
                    .get()
                    .expect("parse attribute list read through AttrList");
                let found = chunk.attr_get(*table, name).ok().flatten().is_some();
                crate::ir_path::note_chunk_attr_read();
                found
            }
        }
    }
    pub fn def(&self, name: &str) -> Option<AttrDefRef<'_>> {
        match self.backing.as_ref() {
            AttrBacking::Owned(defs) => {
                let i = defs.binary_search_by(|d| d.name.as_str().cmp(name)).ok()?;
                let d = &defs[i];
                Some(AttrDefRef {
                    name: &d.name,
                    defval: &d.defval,
                    print: d.print,
                    html: d.html,
                })
            }
            AttrBacking::Chunked(c) => {
                if let Ok(i) = c.overlay_pos(name) {
                    let d = &c.overlay[i];
                    return Some(AttrDefRef {
                        name: &d.name,
                        defval: &d.defval,
                        print: d.print,
                        html: d.html,
                    });
                }
                let value = c.base_value(name)?;
                Some(AttrDefRef {
                    name: value.key,
                    defval: value.value,
                    print: value.print,
                    html: value.html,
                })
            }
            AttrBacking::Parsed { table, chunk } => {
                let chunk = chunk
                    .get()
                    .expect("parse attribute list read through AttrList");
                let value = chunk.attr_get(*table, name).ok().flatten()?;
                crate::ir_path::note_chunk_attr_read();
                Some(AttrDefRef {
                    name: value.key,
                    defval: value.value,
                    print: value.print,
                    html: value.html,
                })
            }
        }
    }
    pub fn set(&mut self, name: &str, val: &str) {
        self.set_with_html(name, val, false);
    }
    pub fn set_html(&mut self, name: &str, val: &str) {
        self.set_with_html(name, val, true);
    }
    fn def_mut(&mut self, name: &str) -> Option<&mut AttrDef> {
        self.prepare_write();
        match Arc::make_mut(&mut self.backing) {
            AttrBacking::Owned(defs) => {
                let i = defs.binary_search_by(|d| d.name.as_str().cmp(name)).ok()?;
                Some(&mut defs[i])
            }
            AttrBacking::Chunked(c) => match c.overlay_pos(name) {
                Ok(i) => Some(&mut c.overlay[i]),
                Err(i) => {
                    let base = c.base_def(name)?;
                    c.overlay.insert(i, base);
                    Some(&mut c.overlay[i])
                }
            },
            AttrBacking::Parsed { .. } => panic!("parse attribute list mutated through AttrList"),
        }
    }
    fn set_with_html(&mut self, name: &str, val: &str, html: bool) {
        self.prepare_write();
        match Arc::make_mut(&mut self.backing) {
            AttrBacking::Owned(defs) => {
                match defs.binary_search_by(|d| d.name.as_str().cmp(name)) {
                    Ok(i) => {
                        defs[i].defval = val.to_string();
                        defs[i].html = html;
                    }
                    Err(i) => defs.insert(
                        i,
                        AttrDef {
                            name: name.to_string(),
                            defval: val.to_string(),
                            print: false,
                            html,
                        },
                    ),
                }
            }
            AttrBacking::Chunked(c) => match c.overlay_pos(name) {
                Ok(i) => {
                    c.overlay[i].defval = val.to_string();
                    c.overlay[i].html = html;
                }
                Err(i) => {
                    let base_print = c.base_print(name);
                    c.overlay.insert(
                        i,
                        AttrDef {
                            name: name.to_string(),
                            defval: val.to_string(),
                            print: base_print.unwrap_or(false),
                            html,
                        },
                    );
                    if base_print.is_none() {
                        c.added += 1;
                    }
                }
            },
            AttrBacking::Parsed { .. } => panic!("parse attribute list mutated through AttrList"),
        }
    }
    pub fn is_html(&self, name: &str) -> bool {
        self.def(name).is_some_and(|d| d.html)
    }
    fn mark_print(&mut self, name: &str, print: bool) {
        self.prepare_write();
        match Arc::make_mut(&mut self.backing) {
            AttrBacking::Owned(defs) => {
                if let Ok(i) = defs.binary_search_by(|d| d.name.as_str().cmp(name)) {
                    defs[i].print = print;
                }
            }
            AttrBacking::Chunked(c) => match c.overlay_pos(name) {
                Ok(i) => c.overlay[i].print = print,
                Err(i) => {
                    if let Some(mut def) = c.base_def(name) {
                        def.print = print;
                        c.overlay.insert(i, def);
                    }
                }
            },
            AttrBacking::Parsed { .. } => panic!("parse attribute list mutated through AttrList"),
        }
    }
    pub fn len(&self) -> usize {
        match self.backing.as_ref() {
            AttrBacking::Owned(defs) => defs.len(),
            AttrBacking::Chunked(c) => c.base_len as usize + c.added,
            AttrBacking::Parsed { table, chunk } => {
                let chunk = chunk
                    .get()
                    .expect("parse attribute list read through AttrList");
                chunk.attr_len(*table).unwrap_or(0) as usize
            }
        }
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn iter(&self) -> AttrIter<'_> {
        AttrIter {
            inner: match self.backing.as_ref() {
                AttrBacking::Owned(defs) => AttrIterInner::Owned(defs.iter()),
                AttrBacking::Chunked(c) => AttrIterInner::Chunked {
                    attrs: c,
                    base: 0,
                    over: 0,
                },
                AttrBacking::Parsed { table, chunk } => {
                    let resolved = chunk
                        .get()
                        .expect("parse attribute list read through AttrList");
                    let (start, len) = resolved.attr_table_range(*table).unwrap_or((0, 0));
                    AttrIterInner::Resolved {
                        chunk: resolved,
                        row: (len > 0).then_some(start),
                        remaining: len,
                    }
                }
            },
        }
    }
    pub fn try_for_each<E>(
        &self,
        mut f: impl FnMut(&str, &str, bool, bool) -> Result<(), E>,
    ) -> Result<(), E> {
        for d in self.iter() {
            f(d.name, d.defval, d.print, d.html)?;
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttrCat {
    Graph,
    Node,
    Edge,
}
#[derive(Clone, Default)]
struct EdgeProbe {
    by_pair: Dict<Vec<u32>>,
    valid: bool,
}
fn edge_pair_key_into(buf: &mut [u8; 44], tail: NodeId, head: NodeId) -> &str {
    let mut at = 0;
    for value in [tail, head] {
        let mut tmp = [0u8; 20];
        let mut len = 0;
        let mut n = value;
        loop {
            tmp[len] = b'0' + (n % 10) as u8;
            len += 1;
            n /= 10;
            if n == 0 {
                break;
            }
        }
        for i in (0..len).rev() {
            buf[at] = tmp[i];
            at += 1;
        }
        buf[at] = 1;
        at += 1;
    }
    at -= 1;
    debug_assert!(buf[..at].iter().all(|&b| b.is_ascii_digit() || b == 1));
    std::str::from_utf8(&buf[..at]).expect("probe key is ASCII")
}
#[derive(Clone, Default)]
pub struct AttrLists {
    pub graph: AttrList,
    pub node: AttrList,
    pub edge: AttrList,
    pub own: AttrList,
}
impl AttrLists {
    fn table(&self, cat: AttrCat) -> &AttrList {
        match cat {
            AttrCat::Graph => &self.graph,
            AttrCat::Node => &self.node,
            AttrCat::Edge => &self.edge,
        }
    }
    fn table_mut(&mut self, cat: AttrCat) -> &mut AttrList {
        match cat {
            AttrCat::Graph => &mut self.graph,
            AttrCat::Node => &mut self.node,
            AttrCat::Edge => &mut self.edge,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeSlot {
    Existing(usize),
    New(usize),
    Refused,
}
pub struct ExtractedGraph {
    pub graph: Graph,
    pub node_map: Vec<NodeId>,
    pub edge_map: Vec<usize>,
}
#[derive(Clone)]
struct HeaderFields {
    kind: GraphKind,
    name: Box<str>,
    name_html: bool,
    strict: bool,
    seq: u64,
    anon_seq: u64,
    graph_seq: u64,
}

/// Graph header storage: owned for freshly built graphs, or a row reference
/// into the diagram chunk (with an overlay for post-freeze mutations).  A
/// chunked header reads its fields from the graph header row selected by
/// [`Graph::parse_graph`]; the owned `String` is never retained for parsed or
/// reconstructed graphs.
#[derive(Clone)]
enum HeaderBacking {
    Owned(Box<HeaderFields>),
    Chunked { overlay: Option<Box<HeaderFields>> },
}

impl HeaderBacking {
    fn is_chunked(&self) -> bool {
        matches!(self, HeaderBacking::Chunked { .. })
    }
}

pub struct Graph {
    header: HeaderBacking,
    pub nodes: Dict<NodeId>,
    pub edges: Vec<Edge>,
    pub subgraphs: Vec<Graph>,
    pub attrs: AttrLists,
    edge_probe: Mutex<EdgeProbe>,
    node_table: Vec<Node>,
    pub layout: Layout,
    parse_events_owned: Vec<ParseEvent>,
    parse_events_replaced: bool,
    cmd_graph_attrs_owned: Vec<(String, String)>,
    cmd_graph_attrs_overlay: Vec<(String, String)>,
    cmd_graph_attrs_replaced: bool,
    pub(crate) parse_graph: Option<u32>,
    pub(crate) epsf: crate::common::epsf::Registry,
    parse_state: Option<Box<drawing_ir::diagram_chunk::DiagramChunkBuilder>>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseEvent {
    GraphOpen,
    SubgraphOpen,
    Node(NodeId),
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Charset {
    #[default]
    Utf8 = 0,
    Latin1 = 1,
    Big5 = 2,
}
impl Charset {
    pub fn to_str(self) -> &'static str {
        match self {
            Charset::Utf8 => "UTF-8",
            Charset::Latin1 => "ISO-8859-1",
            Charset::Big5 => "BIG-5",
        }
    }
}
/// Optional rendering channel published by a layout engine (G-INF-02).
/// None keeps the renderer's existing default (fully opaque, visible) and
/// preserves byte-identical SVG output for graphs that do not set channels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderChannel {
    /// Group opacity multiplier in [0, 1].
    pub opacity: Option<f64>,
    /// Visibility flag; Some(false) hides the object/label.
    pub visible: Option<bool>,
}
impl RenderChannel {
    pub fn opacity(value: f64) -> Self {
        RenderChannel {
            opacity: Some(value),
            visible: None,
        }
    }
    pub fn hidden() -> Self {
        RenderChannel {
            opacity: None,
            visible: Some(false),
        }
    }
    pub fn is_hidden(&self) -> bool {
        self.visible == Some(false)
    }
    pub fn opacity_or(&self, default: f64) -> f64 {
        self.opacity.unwrap_or(default).clamp(0.0, 1.0)
    }
    pub fn is_default(&self) -> bool {
        self.opacity.is_none() && self.visible.is_none()
    }
}

/// Optional label placement channel published by a layout engine (G-INF-02):
/// a fraction along the owning edge route and/or an explicit fixed anchor.
/// When both are present, fixed wins for placement while percent keeps the
/// semantic route fraction for downstream animation/continuity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LabelAnchor {
    pub percent: Option<f64>,
    pub fixed: Option<Pt>,
}
impl LabelAnchor {
    pub fn percent(value: f64) -> Self {
        LabelAnchor {
            percent: Some(value),
            fixed: None,
        }
    }
    pub fn fixed(point: Pt) -> Self {
        LabelAnchor {
            percent: None,
            fixed: Some(point),
        }
    }
    pub fn both(percent: f64, point: Pt) -> Self {
        LabelAnchor {
            percent: Some(percent),
            fixed: Some(point),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub pos_attr: Column<Option<[f64; 2]>>,
    pub pos: Column<Option<Pt>>,
    pub ndim: usize,
    pub nop_level: u8,
    pub splines: Column<Option<Spline>>,
    pub user_splines: Column<Option<Spline>>,
    pub geometry_published: bool,
    pub edge_label_pos: Column<Option<Pt>>,
    pub edge_label_set: Column<bool>,
    pub head_label_set: Column<bool>,
    pub tail_label_set: Column<bool>,
    pub head_label_pos: Column<Option<Pt>>,
    pub tail_label_pos: Column<Option<Pt>>,
    pub node_xlabel_pos: Column<Option<Pt>>,
    pub edge_xlabel_pos: Column<Option<Pt>>,
    pub bb: Boxf,
    /// Height of the dagre working graph after `translate_graph`, exposed
    /// for callers (the D2 profile) that reconstruct dagre's y-down frame.
    pub dagre_height: Option<f64>,
    pub clusters: Column<ClusterGeom>,
    pub root_label_pos: Option<Pt>,
    pub root_label_dimen: Option<Pt>,
    pub cluster_label_side: u8,
    pub has_labels: u8,
    pub node_geom: Column<Option<NodeGeom>>,
    pub record_rects: Column<Option<Vec<Boxf>>>,
    pub polygon: Column<Option<PolyEmit>>,
    pub cluster_paths: Column<Vec<usize>>,
    pub charset: Charset,
    pub state_gvsplines: bool,
    pub clust_node: Column<bool>,
    pub has_clust_edge: bool,
    pub clust_compound: Column<bool>,
    // Rendering/publishing channels (G-INF-02); empty/None by default so
    // existing renderers and byte baselines are untouched.
    pub node_channel: Column<Option<RenderChannel>>,
    pub edge_channel: Column<Option<RenderChannel>>,
    pub node_label_channel: Column<Option<RenderChannel>>,
    pub edge_label_channel: Column<Option<RenderChannel>>,
    pub root_label_channel: Option<RenderChannel>,
    pub cluster_label_channels: Column<Option<RenderChannel>>,
    pub node_label_anchor: Column<Option<LabelAnchor>>,
    pub node_xlabel_anchor: Column<Option<LabelAnchor>>,
    pub edge_label_anchor: Column<Option<LabelAnchor>>,
    pub edge_xlabel_anchor: Column<Option<LabelAnchor>>,
    pub head_label_anchor: Column<Option<LabelAnchor>>,
    pub tail_label_anchor: Column<Option<LabelAnchor>>,
    pub root_label_anchor: Option<LabelAnchor>,
    pub cluster_label_anchors: Column<Option<LabelAnchor>>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PolyEmit {
    pub vertices: Vec<Pt>,
    pub sides: usize,
    pub width: f64,
    pub height: f64,
}
pub type Pt = (f64, f64);
pub type Boxf = (Pt, Pt);
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spline {
    pub list: Vec<Bezier>,
    pub bb: Boxf,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bezier {
    pub list: Vec<Pt>,
    pub sflag: u32,
    pub eflag: u32,
    pub sp: Pt,
    pub ep: Pt,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClusterGeom {
    pub bb: Boxf,
    pub label_pos: Option<Pt>,
    pub label_dimen: Option<Pt>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NodeGeom {
    pub bb: Boxf,
    pub ht: f64,
    pub lw: f64,
    pub rw: f64,
}
pub mod has_labels {
    pub const EDGE_LABEL: u8 = 1 << 0;
    pub const HEAD_LABEL: u8 = 1 << 1;
    pub const TAIL_LABEL: u8 = 1 << 2;
    pub const GRAPH_LABEL: u8 = 1 << 3;
    pub const NODE_XLABEL: u8 = 1 << 4;
    pub const EDGE_XLABEL: u8 = 1 << 5;
}
fn kind_from_header(code: u8) -> GraphKind {
    match code {
        0 => GraphKind::Digraph,
        1 => GraphKind::Graph,
        _ => panic!("invalid graph header kind {code}"),
    }
}
fn kind_code(kind: GraphKind) -> u8 {
    match kind {
        GraphKind::Digraph => 0,
        GraphKind::Graph => 1,
    }
}
fn id_key(name: &str, html: bool) -> std::borrow::Cow<'_, str> {
    if html {
        std::borrow::Cow::Owned(format!("\u{E000}{name}"))
    } else {
        std::borrow::Cow::Borrowed(name)
    }
}
impl Clone for Graph {
    fn clone(&self) -> Self {
        crate::ir_path::note_graph_constructed();
        Graph {
            header: self.header.clone(),
            nodes: self.nodes.clone(),
            edges: self.edges.clone(),
            subgraphs: self.subgraphs.clone(),
            attrs: self.attrs.clone(),
            edge_probe: Mutex::new(EdgeProbe::default()),
            node_table: self.node_table.clone(),
            layout: self.layout.clone(),
            parse_events_owned: self.parse_events_owned.clone(),
            parse_events_replaced: self.parse_events_replaced,
            cmd_graph_attrs_owned: self.cmd_graph_attrs_owned.clone(),
            cmd_graph_attrs_overlay: self.cmd_graph_attrs_overlay.clone(),
            cmd_graph_attrs_replaced: self.cmd_graph_attrs_replaced,
            parse_graph: self.parse_graph,
            epsf: self.epsf.clone(),
            parse_state: None,
        }
    }
}

/// Inline table-id chain built while walking a graph path during parsing.
/// Parsed graphs are usually shallow, so keep the common case on the stack
/// instead of allocating one `Vec` per node/edge/subgraph creation.
enum TableChain {
    Inline { buf: [u32; 16], len: usize },
    Spilled(Vec<u32>),
}

impl Default for TableChain {
    fn default() -> Self {
        TableChain::Inline {
            buf: [0; 16],
            len: 0,
        }
    }
}

impl TableChain {
    fn push(&mut self, id: u32) {
        match self {
            TableChain::Inline { buf, len } => {
                if *len < buf.len() {
                    buf[*len] = id;
                    *len += 1;
                } else {
                    let mut spilled = Vec::with_capacity(buf.len() * 2);
                    spilled.extend_from_slice(&buf[..*len]);
                    spilled.push(id);
                    *self = TableChain::Spilled(spilled);
                }
            }
            TableChain::Spilled(ids) => ids.push(id),
        }
    }

    fn as_slice(&self) -> &[u32] {
        match self {
            TableChain::Inline { buf, len } => &buf[..*len],
            TableChain::Spilled(ids) => ids.as_slice(),
        }
    }
}

impl Graph {
    pub fn diagram_chunk(&self) -> Option<&Arc<drawing_ir::diagram_chunk::DiagramChunk>> {
        self.attrs.graph.chunk()
    }
    pub fn has_diagram_chunk(&self) -> bool {
        self.diagram_chunk().is_some()
    }
    /// True when every attribute table (graph defaults, node/edge tables,
    /// nodes, edges and nested subgraphs) reads through a diagram chunk.
    pub fn is_chunk_backed(&self) -> bool {
        self.header.is_chunked()
            && self.attrs.graph.is_chunk_backed()
            && self.attrs.node.is_chunk_backed()
            && self.attrs.edge.is_chunk_backed()
            && self.attrs.own.is_chunk_backed()
            && self
                .node_table
                .iter()
                .all(|n| n.is_chunk_row() && n.attrs.is_chunk_backed())
            && self.edges.iter().all(|e| e.attrs.is_chunk_backed())
            && self.subgraphs.iter().all(Graph::is_chunk_backed)
    }
    pub fn new(kind: GraphKind, name: &str, strict: bool) -> Self {
        Graph::new_with_html(kind, name, false, strict)
    }
    pub fn new_with_html(kind: GraphKind, name: &str, name_html: bool, strict: bool) -> Self {
        crate::ir_path::note_graph_constructed();
        Graph::blank(
            HeaderBacking::Owned(Box::new(HeaderFields {
                kind,
                name: name.into(),
                name_html,
                strict,
                seq: 0,
                anon_seq: 0,
                graph_seq: 0,
            })),
            None,
        )
    }

    fn blank(header: HeaderBacking, parse_graph: Option<u32>) -> Self {
        Graph {
            header,
            nodes: Dict::new(),
            edges: Vec::new(),
            subgraphs: Vec::new(),
            attrs: AttrLists::default(),
            edge_probe: Mutex::new(EdgeProbe::default()),
            node_table: Vec::new(),
            layout: Layout::default(),
            parse_events_owned: Vec::new(),
            parse_events_replaced: false,
            cmd_graph_attrs_owned: Vec::new(),
            cmd_graph_attrs_overlay: Vec::new(),
            cmd_graph_attrs_replaced: false,
            parse_graph,
            epsf: crate::common::epsf::Registry::default(),
            parse_state: None,
        }
    }
    pub(crate) fn new_parsed_with_html(
        kind: GraphKind,
        name: &str,
        name_html: bool,
        strict: bool,
    ) -> Self {
        let mut graph = Graph::blank(HeaderBacking::Chunked { overlay: None }, Some(0));
        let mut builder = Box::new(drawing_ir::diagram_chunk::DiagramChunkBuilder::new());
        let graph_attrs = builder.create_attr_table();
        let node_attrs = builder.create_attr_table();
        let edge_attrs = builder.create_attr_table();
        let own_attrs = builder.create_attr_table();
        let _ = builder.table_set(node_attrs, "label", "\\N", false);
        let kind_code = match kind {
            GraphKind::Digraph => 0u8,
            GraphKind::Graph => 1u8,
        };
        let graph_index = builder
            .push_graph_header(
                None,
                kind_code,
                name,
                name_html,
                strict,
                0,
                0,
                0,
                graph_attrs,
                node_attrs,
                edge_attrs,
                own_attrs,
            )
            .expect("push parsed root graph header");
        debug_assert_eq!(graph_index, 0);
        let cell = Arc::new(ParseChunkCell::new());
        graph.attrs = AttrLists {
            graph: AttrList::from_parsed(graph_attrs, cell.clone()),
            node: AttrList::from_parsed(node_attrs, cell.clone()),
            edge: AttrList::from_parsed(edge_attrs, cell.clone()),
            own: AttrList::from_parsed(own_attrs, cell.clone()),
        };
        graph.parse_state = Some(builder);
        graph.parse_graph = Some(graph_index);
        graph
    }

    pub(crate) fn take_parse_builder(
        &mut self,
    ) -> Option<Box<drawing_ir::diagram_chunk::DiagramChunkBuilder>> {
        self.parse_state.take()
    }
    fn parser_builder(&self) -> Option<&drawing_ir::diagram_chunk::DiagramChunkBuilder> {
        self.parse_state.as_deref()
    }
    fn parser_builder_mut(
        &mut self,
    ) -> Option<&mut drawing_ir::diagram_chunk::DiagramChunkBuilder> {
        self.parse_state.as_deref_mut()
    }
    fn header_owned(&self) -> Option<&HeaderFields> {
        match &self.header {
            HeaderBacking::Owned(fields) => Some(fields),
            HeaderBacking::Chunked {
                overlay: Some(fields),
            } => Some(fields),
            HeaderBacking::Chunked { overlay: None } => None,
        }
    }
    /// Materialize a header overlay for a chunked graph, seeded from the row.
    fn header_overlay_mut(&mut self) -> &mut HeaderFields {
        let seed = self
            .header_owned()
            .cloned()
            .unwrap_or_else(|| HeaderFields {
                kind: self.read_header_kind(),
                name: self.read_header_name().into(),
                name_html: self.read_header_name_html(),
                strict: self.read_header_strict(),
                seq: self.read_header_seq(),
                anon_seq: self.read_header_anon_seq(),
                graph_seq: self.read_header_graph_seq(),
            });
        match &mut self.header {
            HeaderBacking::Owned(fields) => fields,
            HeaderBacking::Chunked { overlay } => overlay.get_or_insert_with(|| Box::new(seed)),
        }
    }
    fn header_row_index(&self) -> u32 {
        self.parse_graph.expect("chunked graph header row")
    }
    fn read_header_kind(&self) -> GraphKind {
        crate::ir_path::note_graph_header_read();
        let index = self.header_row_index();
        if let Some(builder) = self.parse_state.as_deref() {
            return kind_from_header(builder.graph_kind(index).expect("parsed graph header"));
        }
        let chunk = self
            .attrs
            .graph
            .chunk()
            .expect("chunked graph header storage");
        kind_from_header(chunk.graph(index).expect("chunk graph header").kind)
    }
    fn read_header_name(&self) -> &str {
        crate::ir_path::note_graph_header_read();
        let index = self.header_row_index();
        if let Some(builder) = self.parse_state.as_deref() {
            return builder.graph_name(index).expect("parsed graph header");
        }
        let chunk = self
            .attrs
            .graph
            .chunk()
            .expect("chunked graph header storage");
        chunk.graph(index).expect("chunk graph header").name
    }
    fn read_header_name_html(&self) -> bool {
        crate::ir_path::note_graph_header_read();
        let index = self.header_row_index();
        if let Some(builder) = self.parse_state.as_deref() {
            return builder.graph_name_html(index).expect("parsed graph header");
        }
        let chunk = self
            .attrs
            .graph
            .chunk()
            .expect("chunked graph header storage");
        chunk.graph(index).expect("chunk graph header").name_html
    }
    fn read_header_strict(&self) -> bool {
        crate::ir_path::note_graph_header_read();
        let index = self.header_row_index();
        if let Some(builder) = self.parse_state.as_deref() {
            return builder.graph_strict(index).expect("parsed graph header");
        }
        let chunk = self
            .attrs
            .graph
            .chunk()
            .expect("chunked graph header storage");
        chunk.graph(index).expect("chunk graph header").strict
    }
    fn read_header_seq(&self) -> u64 {
        crate::ir_path::note_graph_header_read();
        let index = self.header_row_index();
        if let Some(builder) = self.parse_state.as_deref() {
            return builder.graph_seq(index).expect("parsed graph header");
        }
        let chunk = self
            .attrs
            .graph
            .chunk()
            .expect("chunked graph header storage");
        chunk.graph(index).expect("chunk graph header").seq
    }
    fn read_header_anon_seq(&self) -> u64 {
        crate::ir_path::note_graph_header_read();
        let index = self.header_row_index();
        if let Some(builder) = self.parse_state.as_deref() {
            return builder.graph_anon_seq(index).expect("parsed graph header");
        }
        let chunk = self
            .attrs
            .graph
            .chunk()
            .expect("chunked graph header storage");
        chunk.graph(index).expect("chunk graph header").anon_seq
    }
    fn read_header_graph_seq(&self) -> u64 {
        crate::ir_path::note_graph_header_read();
        let index = self.header_row_index();
        if let Some(builder) = self.parse_state.as_deref() {
            return builder.graph_graph_seq(index).expect("parsed graph header");
        }
        let chunk = self
            .attrs
            .graph
            .chunk()
            .expect("chunked graph header storage");
        chunk.graph(index).expect("chunk graph header").graph_seq
    }

    pub fn kind(&self) -> GraphKind {
        match self.header_owned() {
            Some(fields) => fields.kind,
            None => self.read_header_kind(),
        }
    }
    pub fn name(&self) -> &str {
        match self.header_owned() {
            Some(fields) => &fields.name,
            None => self.read_header_name(),
        }
    }
    pub fn name_html(&self) -> bool {
        match self.header_owned() {
            Some(fields) => fields.name_html,
            None => self.read_header_name_html(),
        }
    }
    pub fn strict(&self) -> bool {
        match self.header_owned() {
            Some(fields) => fields.strict,
            None => self.read_header_strict(),
        }
    }
    pub fn seq(&self) -> u64 {
        match self.header_owned() {
            Some(fields) => fields.seq,
            None => self.read_header_seq(),
        }
    }
    pub fn anon_seq(&self) -> u64 {
        match self.header_owned() {
            Some(fields) => fields.anon_seq,
            None => self.read_header_anon_seq(),
        }
    }
    pub fn graph_seq(&self) -> u64 {
        match self.header_owned() {
            Some(fields) => fields.graph_seq,
            None => self.read_header_graph_seq(),
        }
    }
    pub(crate) fn set_header_kind(&mut self, kind: GraphKind) {
        self.header_overlay_mut().kind = kind;
    }
    pub(crate) fn set_header_strict(&mut self, strict: bool) {
        self.header_overlay_mut().strict = strict;
    }
    pub(crate) fn set_header_seq(&mut self, seq: u64) {
        self.header_overlay_mut().seq = seq;
    }
    pub(crate) fn set_header_name(&mut self, name: &str, name_html: bool) {
        let fields = self.header_overlay_mut();
        fields.name = name.into();
        fields.name_html = name_html;
    }
    pub(crate) fn set_header_row(&mut self, index: u32) {
        self.header = HeaderBacking::Chunked { overlay: None };
        self.parse_graph = Some(index);
    }
    pub(crate) fn bump_anon_seq(&mut self) -> u64 {
        if let HeaderBacking::Owned(fields) = &mut self.header {
            fields.anon_seq += 1;
            return fields.anon_seq;
        }
        let next = self.anon_seq() + 1;
        if self.parse_state.is_some() {
            let index = self.header_row_index();
            self.parser_builder_mut()
                .expect("parse builder")
                .set_graph_anon_seq(index, next)
                .expect("patch parsed graph anon_seq");
        } else {
            self.header_overlay_mut().anon_seq = next;
        }
        next
    }
    pub(crate) fn bump_graph_seq(&mut self) -> u64 {
        if let HeaderBacking::Owned(fields) = &mut self.header {
            fields.graph_seq += 1;
            return fields.graph_seq;
        }
        let next = self.graph_seq() + 1;
        if self.parse_state.is_some() {
            let index = self.header_row_index();
            self.parser_builder_mut()
                .expect("parse builder")
                .set_graph_graph_seq(index, next)
                .expect("patch parsed graph graph_seq");
        } else {
            self.header_overlay_mut().graph_seq = next;
        }
        next
    }
    /// Read a subgraph's inherited kind/strict from the root's builder or
    /// chunk.  Needed during parsing, when child graphs do not own the mutable
    /// builder that holds their header row.
    fn header_kind_strict_at(&self, path: &[usize]) -> (GraphKind, bool) {
        let graph = self.subgraph(path);
        if let Some(fields) = graph.header_owned() {
            return (fields.kind, fields.strict);
        }
        crate::ir_path::note_graph_header_read();
        let index = graph.parse_graph.expect("chunked graph header row");
        if let Some(builder) = self.parse_state.as_deref() {
            let kind = kind_from_header(builder.graph_kind(index).expect("parsed graph header"));
            let strict = builder.graph_strict(index).expect("parsed graph header");
            return (kind, strict);
        }
        let chunk = self
            .attrs
            .graph
            .chunk()
            .expect("chunked graph header storage");
        let record = chunk.graph(index).expect("chunk graph header");
        (kind_from_header(record.kind), record.strict)
    }
    fn graph_name_at(&self, path: &[usize]) -> &str {
        let graph = self.subgraph(path);
        if let Some(fields) = graph.header_owned() {
            return &fields.name;
        }
        crate::ir_path::note_graph_header_read();
        let index = graph.parse_graph.expect("chunked graph header row");
        if let Some(builder) = self.parse_state.as_deref() {
            return builder.graph_name(index).expect("parsed graph header");
        }
        self.attrs
            .graph
            .chunk()
            .expect("chunked graph header storage")
            .graph(index)
            .expect("chunk graph header")
            .name
    }
    fn graph_name_html_at(&self, path: &[usize]) -> bool {
        let graph = self.subgraph(path);
        if let Some(fields) = graph.header_owned() {
            return fields.name_html;
        }
        crate::ir_path::note_graph_header_read();
        let index = graph.parse_graph.expect("chunked graph header row");
        if let Some(builder) = self.parse_state.as_deref() {
            return builder.graph_name_html(index).expect("parsed graph header");
        }
        self.attrs
            .graph
            .chunk()
            .expect("chunked graph header storage")
            .graph(index)
            .expect("chunk graph header")
            .name_html
    }
    pub fn is_anonymous(&self) -> bool {
        self.name().starts_with(LOCAL_NAME_PREFIX)
    }
    pub fn proto_graph_attr(&self, name: &str) -> Option<&str> {
        if let Some(chunk) = self.attrs.graph.chunk()
            && let Some(index) = self.parse_graph
        {
            if let Some((_, value)) = self
                .cmd_graph_attrs_overlay
                .iter()
                .rev()
                .find(|(n, _)| n == name)
            {
                return Some(value.as_str());
            }
            if !self.cmd_graph_attrs_replaced
                && let Ok(attrs) = chunk.graph_cmd_attrs(index)
                && let Some((_, value)) = attrs.iter().rev().find(|(n, _)| *n == name)
            {
                return Some(*value);
            }
            return None;
        }
        self.cmd_graph_attrs_overlay
            .iter()
            .rev()
            .find(|(n, _)| n == name)
            .or_else(|| {
                self.cmd_graph_attrs_owned
                    .iter()
                    .rev()
                    .find(|(n, _)| n == name)
            })
            .map(|(_, value)| value.as_str())
    }
    pub fn parse_events_are_chunk_backed(&self) -> bool {
        self.attrs.graph.chunk().is_some()
            && self.parse_graph.is_some()
            && self.parse_events_owned.is_empty()
    }
    pub fn cmd_graph_attrs_are_chunk_backed(&self) -> bool {
        self.attrs.graph.chunk().is_some()
            && self.parse_graph.is_some()
            && self.cmd_graph_attrs_owned.is_empty()
    }
    pub fn parse_events(&self) -> Vec<ParseEvent> {
        let mut out = if self.parse_events_replaced {
            Vec::new()
        } else if let (Some(chunk), Some(index)) = (self.attrs.graph.chunk(), self.parse_graph)
            && let Ok(events) = chunk.graph_events(index)
        {
            events
                .into_iter()
                .map(|event| match event {
                    drawing_ir::diagram_chunk::DiagramEvent::GraphOpen => ParseEvent::GraphOpen,
                    drawing_ir::diagram_chunk::DiagramEvent::SubgraphOpen => {
                        ParseEvent::SubgraphOpen
                    }
                    drawing_ir::diagram_chunk::DiagramEvent::Node(id) => {
                        ParseEvent::Node(id as NodeId)
                    }
                })
                .collect()
        } else {
            Vec::new()
        };
        out.extend_from_slice(&self.parse_events_owned);
        out
    }
    pub fn set_parse_events(&mut self, events: Vec<ParseEvent>) {
        if self.attrs.graph.chunk().is_some() && self.parse_graph.is_some() {
            self.parse_events_owned = events;
            self.parse_events_replaced = true;
        } else {
            self.parse_events_owned = events;
            self.parse_events_replaced = false;
        }
    }
    pub(crate) fn push_parse_event(&mut self, event: ParseEvent) {
        if self.parse_state.is_some() {
            let index = self.parse_graph.unwrap_or(0);
            let diagram = match event {
                ParseEvent::GraphOpen => drawing_ir::diagram_chunk::DiagramEvent::GraphOpen,
                ParseEvent::SubgraphOpen => drawing_ir::diagram_chunk::DiagramEvent::SubgraphOpen,
                ParseEvent::Node(id) => drawing_ir::diagram_chunk::DiagramEvent::Node(id as u32),
            };
            let builder = self.parser_builder_mut().expect("parse builder");
            builder
                .push_event_for_graph(index, diagram)
                .expect("push parsed event");
        } else {
            self.parse_events_owned.push(event);
        }
    }
    pub fn cmd_graph_attrs(&self) -> Vec<(String, String)> {
        let mut out = if self.cmd_graph_attrs_replaced {
            Vec::new()
        } else if let (Some(chunk), Some(index)) = (self.attrs.graph.chunk(), self.parse_graph)
            && let Ok(attrs) = chunk.graph_cmd_attrs(index)
        {
            attrs
                .into_iter()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect()
        } else {
            self.cmd_graph_attrs_owned.clone()
        };
        out.extend(self.cmd_graph_attrs_overlay.iter().cloned());
        out
    }
    pub fn push_cmd_graph_attr(&mut self, name: &str, value: &str) {
        if self.parse_state.is_some() {
            let index = self.parse_graph.unwrap_or(0);
            let builder = self.parser_builder_mut().expect("parse builder");
            builder
                .push_cmd_attr_for_graph(index, name, value)
                .expect("push parsed cmd attr");
        } else if self.attrs.graph.chunk().is_some() {
            self.cmd_graph_attrs_overlay
                .push((name.to_string(), value.to_string()));
        } else {
            self.cmd_graph_attrs_owned
                .push((name.to_string(), value.to_string()));
        }
    }
    pub fn set_cmd_graph_attrs(&mut self, attrs: Vec<(String, String)>) {
        if self.attrs.graph.chunk().is_some() && self.parse_graph.is_some() {
            self.cmd_graph_attrs_owned.clear();
            self.cmd_graph_attrs_overlay = attrs;
            self.cmd_graph_attrs_replaced = true;
        } else {
            self.cmd_graph_attrs_owned = attrs;
            self.cmd_graph_attrs_overlay.clear();
            self.cmd_graph_attrs_replaced = false;
        }
    }
    pub fn subgraph(&self, path: &[usize]) -> &Graph {
        let mut g = self;
        for i in path {
            g = g.subgraphs.get(*i).unwrap_or_else(|| {
                panic!("no subgraph at index {i} of path {path:?}");
            });
        }
        g
    }
    pub fn subgraph_mut(&mut self, path: &[usize]) -> &mut Graph {
        let mut g = self;
        for i in path {
            g = g.subgraphs.get_mut(*i).unwrap_or_else(|| {
                panic!("no subgraph at index {i} of path {path:?}");
            });
        }
        g
    }
    pub fn open_subgraph(&mut self, parent: &[usize], name: Option<&str>) -> usize {
        self.open_subgraph_html(parent, name, false)
    }
    pub fn open_subgraph_html(
        &mut self,
        parent: &[usize],
        name: Option<&str>,
        name_html: bool,
    ) -> usize {
        if let Some(nm) = name {
            let count = self.subgraph(parent).subgraphs.len();
            for i in 0..count {
                let mut path = parent.to_vec();
                path.push(i);
                if self.graph_name_at(&path) == nm && self.graph_name_html_at(&path) == name_html {
                    return i;
                }
            }
        }
        self.create_subgraph(parent, name, name_html)
    }

    /// Append a named subgraph without scanning existing siblings for a
    /// duplicate name.  Callers that know the name is fresh (for example
    /// ccomps' generated `_cc_N` subgraphs) use this to stay linear in the
    /// number of components.
    pub fn append_subgraph(&mut self, parent: &[usize], name: &str) -> usize {
        self.create_subgraph(parent, Some(name), false)
    }

    /// Append a named subgraph without reusing an existing sibling of the
    /// same name.  Storage reconstruction uses this to restore exact recorded
    /// subgraph trees.
    pub fn append_subgraph_html(&mut self, parent: &[usize], name: &str, name_html: bool) -> usize {
        self.create_subgraph(parent, Some(name), name_html)
    }

    fn parsed_table_chain(&self, path: &[usize], cat: AttrCat) -> TableChain {
        let mut chain = TableChain::default();
        for depth in 0..=path.len() {
            let graph = self.subgraph(&path[..depth]);
            let table = match cat {
                AttrCat::Graph => &graph.attrs.graph,
                AttrCat::Node => &graph.attrs.node,
                AttrCat::Edge => &graph.attrs.edge,
            };
            if let Some(id) = table.parsed_table() {
                chain.push(id);
            }
        }
        chain
    }
    fn create_subgraph(&mut self, parent: &[usize], name: Option<&str>, name_html: bool) -> usize {
        let name = match name {
            Some(nm) => nm.to_string(),
            None => self.fresh_anon_name(),
        };
        let parsing = self.parse_state.is_some();
        let seq = self.bump_graph_seq();
        let parse_cell = if parsing {
            self.attrs.graph.parse_cell()
        } else {
            None
        };
        let (attrs, graph_index) = if let Some(cell) = parse_cell {
            let chain = self.parsed_table_chain(parent, AttrCat::Graph);
            let (kind, strict) = self.header_kind_strict_at(parent);
            let parent_index = self.subgraph(parent).parse_graph.expect("parent graph row");
            let builder = self.parser_builder_mut().expect("parse builder");
            let graph_attrs = builder.create_attr_table();
            let node_attrs = builder.create_attr_table();
            let edge_attrs = builder.create_attr_table();
            let own_attrs = builder.create_attr_table();
            let _ = builder.table_inherit(own_attrs, chain.as_slice());
            let index = builder
                .push_graph_header(
                    Some(parent_index),
                    kind_code(kind),
                    &name,
                    name_html,
                    strict,
                    seq,
                    0,
                    0,
                    graph_attrs,
                    node_attrs,
                    edge_attrs,
                    own_attrs,
                )
                .expect("push parsed subgraph header");
            (
                AttrLists {
                    graph: AttrList::from_parsed(graph_attrs, cell.clone()),
                    node: AttrList::from_parsed(node_attrs, cell.clone()),
                    edge: AttrList::from_parsed(edge_attrs, cell.clone()),
                    own: AttrList::from_parsed(own_attrs, cell.clone()),
                },
                Some(index),
            )
        } else {
            let snapshot = self.default_attrs_html(parent, AttrCat::Graph);
            let mut attrs = AttrLists::default();
            for (n, v, html) in snapshot {
                attrs.own.set_with_html(n, v, html);
            }
            (attrs, None)
        };
        let (kind, strict) = self.header_kind_strict_at(parent);
        let header = match graph_index {
            Some(index) => {
                let _ = index;
                HeaderBacking::Chunked { overlay: None }
            }
            None => HeaderBacking::Owned(Box::new(HeaderFields {
                kind,
                name: name.into(),
                name_html,
                strict,
                seq,
                anon_seq: 0,
                graph_seq: 0,
            })),
        };
        let child = Graph {
            header,
            nodes: Dict::new(),
            edges: Vec::new(),
            parse_events_owned: Vec::new(),
            parse_events_replaced: false,
            subgraphs: Vec::new(),
            attrs,
            edge_probe: Mutex::new(EdgeProbe::default()),
            node_table: Vec::new(),
            layout: Layout::default(),
            cmd_graph_attrs_owned: Vec::new(),
            cmd_graph_attrs_overlay: Vec::new(),
            cmd_graph_attrs_replaced: false,
            parse_graph: graph_index,
            epsf: crate::common::epsf::Registry::default(),
            parse_state: None,
        };
        let parent_graph = self.subgraph_mut(parent);
        parent_graph.subgraphs.push(child);
        parent_graph.subgraphs.len() - 1
    }
    pub fn node(&self, id: NodeId) -> &Node {
        &self.node_table[id]
    }
    pub fn node_mut(&mut self, id: NodeId) -> &mut Node {
        &mut self.node_table[id]
    }
    fn node_meta(&self, id: NodeId) -> (&str, bool) {
        match &self.node_table[id].meta {
            NodeMeta::Owned { name, html } => (name.as_ref(), *html),
            NodeMeta::Row { row } => {
                if let Some(builder) = self.parse_state.as_deref() {
                    let name = builder.node_name(*row).expect("parsed node row");
                    let html = builder.node_html(*row).expect("parsed node row");
                    return (name, html);
                }
                if let Some(chunk) = self.attrs.graph.chunk() {
                    let record = chunk.node(*row).expect("chunk node row");
                    return (record.name, record.html);
                }
                panic!("node row {row} has no graph storage")
            }
        }
    }
    pub fn node_name(&self, id: NodeId) -> &str {
        self.node_meta(id).0
    }
    pub fn node_html(&self, id: NodeId) -> bool {
        self.node_meta(id).1
    }
    pub(crate) fn set_node_chunk_row(&mut self, id: NodeId, row: u32) {
        self.node_table[id].meta = NodeMeta::Row { row };
    }
    pub(crate) fn push_chunk_node(&mut self, row: u32, attrs: AttrList) {
        debug_assert_eq!(row as usize, self.node_table.len());
        self.node_table.push(Node::chunk_row(row, attrs));
    }
    pub fn iter_nodes(&self) -> impl Iterator<Item = (NodeId, &Node)> {
        self.node_table.iter().enumerate()
    }
    pub fn iter_live_nodes(&self) -> impl Iterator<Item = (NodeId, &Node)> {
        self.node_table.iter().enumerate().filter(|(id, _)| {
            self.nodes
                .contains_key(&id_key(self.node_name(*id), self.node_html(*id)))
        })
    }
    pub fn node_live(&self) -> Vec<bool> {
        let mut live = vec![false; self.node_table.len()];
        for (id, _) in self.iter_live_nodes() {
            live[id] = true;
        }
        live
    }
    pub fn n_nodes(&self) -> usize {
        self.node_table.len()
    }
    pub fn truncate_nodes(&mut self, n: usize) {
        debug_assert!(n <= self.node_table.len());
        self.node_table.truncate(n);
    }
    pub fn delete_node_everywhere(&mut self, id: NodeId) {
        let name = self.node_name(id).to_string();
        self.del_node_rec(&mut Vec::new(), &name, id);
    }
    fn del_node_rec(&mut self, path: &mut Vec<usize>, name: &str, id: NodeId) {
        {
            let level = self.subgraph_mut(path);
            level.nodes.remove(name);
            level.edges.retain(|e| e.tail != id && e.head != id);
            self.edge_probe
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .valid = false;
        }
        for i in 0..self.subgraph(path).subgraphs.len() {
            path.push(i);
            self.del_node_rec(path, name, id);
            path.pop();
        }
    }
    pub fn delete_subgraph_at(&mut self, path: &[usize]) {
        debug_assert!(!path.is_empty(), "the root is not deletable");
        let (parent, last) = path.split_at(path.len() - 1);
        self.subgraph_mut(parent).subgraphs.remove(last[0]);
    }
    pub fn iter_local_nodes(&self, path: &[usize]) -> impl Iterator<Item = (NodeId, &Node)> + '_ {
        let scope = self.subgraph(path);
        self.node_table.iter().enumerate().filter(move |(id, _)| {
            scope
                .nodes
                .contains_key(&id_key(self.node_name(*id), self.node_html(*id)))
        })
    }
    pub fn node_key(&self, id: NodeId) -> std::borrow::Cow<'_, str> {
        id_key(self.node_name(id), self.node_html(id))
    }
    /// Link a node's membership row into the parse builder so freezing the
    /// diagram chunk no longer has to walk the owned `nodes` dictionary.
    fn record_parse_dict_membership(
        &mut self,
        depth: usize,
        path: &[usize],
        key: &str,
        id: NodeId,
    ) {
        if self.parse_state.is_none() {
            return;
        }
        let Some(graph_index) = self.subgraph(&path[..depth]).parse_graph else {
            return;
        };
        let builder = self.parser_builder_mut().expect("parse builder");
        builder
            .push_dict_entry_for_graph(graph_index, key, id as u32)
            .expect("push parsed dict row");
    }
    pub fn install_node(&mut self, path: &[usize], id: NodeId) {
        let key = self.node_key(id).into_owned();
        let existed = self.subgraph(path).nodes.contains_key(&key);
        self.subgraph_mut(path).nodes.insert(&key, id);
        if !existed {
            let depth = path.len();
            self.record_parse_dict_membership(depth, path, key.as_str(), id);
        }
    }
    pub fn lookup_node(&mut self, path: &[usize], name: &str) -> Option<NodeId> {
        self.lookup_node_html(path, name, false)
    }
    pub fn lookup_node_html(&mut self, path: &[usize], name: &str, html: bool) -> Option<NodeId> {
        let key = id_key(name, html);
        if let Some(id) = self.subgraph_mut(path).nodes.get_mtf(&key) {
            return Some(*id);
        }
        for depth in (0..path.len()).rev() {
            if let Some(id) = self.subgraph_mut(&path[..depth]).nodes.get_mtf(&key) {
                let id = *id;
                for d in (depth + 1..=path.len()).rev() {
                    let existed = self.subgraph(&path[..d]).nodes.contains_key(&key);
                    self.subgraph_mut(&path[..d]).nodes.insert(&key, id);
                    if !existed {
                        self.record_parse_dict_membership(d, path, key.as_ref(), id);
                    }
                }
                return Some(id);
            }
        }
        None
    }
    pub fn add_node(&mut self, path: &[usize], name: &str) -> NodeId {
        self.add_node_html(path, name, false)
    }
    pub fn add_node_html(&mut self, path: &[usize], name: &str, html: bool) -> NodeId {
        if let Some(id) = self.lookup_node_html(path, name, html) {
            return id;
        }
        let key = id_key(name, html);
        let id = self.node_table.len();
        let node = if self.parse_state.is_some() {
            let cell = self
                .attrs
                .graph
                .parse_cell()
                .expect("root parse chunk cell");
            let chain = self.parsed_table_chain(path, AttrCat::Node);
            let builder = self.parser_builder_mut().expect("parse builder");
            let table = builder.create_attr_table();
            let _ = builder.table_inherit(table, chain.as_slice());
            let index = builder
                .push_node_with_table(name, html, table)
                .expect("push parsed node record");
            debug_assert_eq!(index as usize, id);
            Node::chunk_row(index, AttrList::from_parsed(table, cell))
        } else {
            let mut attrs = AttrList::default();
            for (n, v, html) in self.default_attrs_html(path, AttrCat::Node) {
                attrs.set_with_html(n, v, html);
            }
            Node::owned(name, html, attrs)
        };
        self.node_table.push(node);
        for depth in (0..=path.len()).rev() {
            self.subgraph_mut(&path[..depth]).nodes.insert(&key, id);
            self.record_parse_dict_membership(depth, path, key.as_ref(), id);
        }
        id
    }
    pub fn find_edge(
        &self,
        path: &[usize],
        tail: NodeId,
        head: NodeId,
        key: Option<&str>,
    ) -> Option<usize> {
        self.subgraph(path).edge_position(tail, head, key)
    }
    fn edge_position(&self, tail: NodeId, head: NodeId, key: Option<&str>) -> Option<usize> {
        let mut kbuf = [0u8; 44];
        let k = edge_pair_key_into(&mut kbuf, tail, head);
        let mut probe = self
            .edge_probe
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !probe.valid {
            probe.by_pair = Dict::new();
            let mut pkbuf = [0u8; 44];
            for (i, e) in self.edges.iter().enumerate() {
                let pk = edge_pair_key_into(&mut pkbuf, e.tail, e.head);
                match probe.by_pair.get_mtf(&pk) {
                    Some(g) => g.push(i as u32),
                    None => {
                        probe.by_pair.insert(&pk, vec![i as u32]);
                    }
                }
            }
            probe.valid = true;
        }
        let group = probe.by_pair.get(&k)?;
        match key {
            Some(key) => group
                .iter()
                .find(|&&p| self.edges[p as usize].key == key)
                .map(|&p| p as usize),
            None => group.first().map(|&p| p as usize),
        }
    }
    pub fn push_edge(&mut self, edge: Edge) {
        self.edges.push(edge);
        let pos = self.edges.len() - 1;
        let (tail, head) = (self.edges[pos].tail, self.edges[pos].head);
        let mut probe = self
            .edge_probe
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !probe.valid {
            return;
        }
        let mut kbuf = [0u8; 44];
        let k = edge_pair_key_into(&mut kbuf, tail, head);
        match probe.by_pair.get_mtf(&k) {
            Some(g) => g.push(pos as u32),
            None => {
                probe.by_pair.insert(&k, vec![pos as u32]);
            }
        }
    }
    pub fn retain_edges(&mut self, mut f: impl FnMut(&Edge) -> bool) {
        self.edges.retain(|e| f(e));
        let mut probe = self
            .edge_probe
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        probe.valid = false;
        probe.by_pair = Dict::new();
    }
    pub fn add_edge(
        &mut self,
        path: &[usize],
        tail: NodeId,
        head: NodeId,
        key: Option<&str>,
    ) -> EdgeSlot {
        let strict = self.strict();
        let undirected = matches!(self.kind(), GraphKind::Graph);
        if key.is_some() || strict {
            if let Some(i) = self.find_edge(path, tail, head, key) {
                return EdgeSlot::Existing(i);
            }
            if undirected && let Some(i) = self.find_edge(path, head, tail, key) {
                return EdgeSlot::Existing(i);
            }
            if let Some(i) = self.find_edge(&[], tail, head, key) {
                let edge = self.clone_edge_at(&[], i);
                return EdgeSlot::Existing(self.install_edge_up(path, edge));
            }
            if undirected && let Some(i) = self.find_edge(&[], head, tail, key) {
                let edge = self.clone_edge_at(&[], i);
                return EdgeSlot::Existing(self.install_edge_up(path, edge));
            }
        }
        if strict && self.find_edge(path, tail, head, None).is_some() {
            return EdgeSlot::Refused;
        }
        let key_owned = match key {
            Some(k) => k.to_string(),
            None => self.fresh_anon_name(),
        };
        let attrs = if self.parse_state.is_some() {
            let cell = self
                .attrs
                .graph
                .parse_cell()
                .expect("root parse chunk cell");
            let chain = self.parsed_table_chain(path, AttrCat::Edge);
            let builder = self.parser_builder_mut().expect("parse builder");
            let table = builder.create_attr_table();
            let _ = builder.table_inherit(table, chain.as_slice());
            AttrList::from_parsed(table, cell)
        } else {
            let mut attrs = AttrList::default();
            for (n, v, html) in self.default_attrs_html(path, AttrCat::Edge) {
                attrs.set_with_html(n, v, html);
            }
            attrs
        };
        let edge = Edge {
            tail,
            head,
            key: key_owned,
            attrs,
        };
        EdgeSlot::New(self.install_edge_up(path, edge))
    }
    fn clone_edge_at(&mut self, path: &[usize], index: usize) -> Edge {
        let mut edge = self.subgraph(path).edges[index].clone();
        if let Some(table) = edge.attrs.parsed_table() {
            let cell = self
                .attrs
                .graph
                .parse_cell()
                .expect("root parse chunk cell");
            let builder = self.parser_builder_mut().expect("parse builder");
            let cloned = builder.table_clone(table).expect("clone parse attr table");
            edge.attrs = AttrList::from_parsed(cloned, cell);
        }
        edge
    }
    fn install_edge_up(&mut self, path: &[usize], edge: Edge) -> usize {
        let depth = path.len();
        let parse = self.parse_state.is_some();
        let (tail, head, key) = (edge.tail, edge.head, edge.key.clone());
        let target_graph = self.subgraph(path).parse_graph;
        if self
            .subgraph(path)
            .edge_position(tail, head, Some(&key))
            .is_some()
        {
            let index = self
                .subgraph(path)
                .edge_position(tail, head, Some(&key))
                .expect("existing edge");
            return index;
        }
        if parse && let Some(graph_index) = target_graph {
            let table = edge.attrs.parsed_table().expect("parsed edge table");
            let builder = self.parser_builder_mut().expect("parse builder");
            builder
                .push_edge_with_table_for_graph(graph_index, tail as u32, head as u32, &key, table)
                .expect("push parsed edge record");
        }
        let g = self.subgraph_mut(path);
        g.push_edge(edge);
        let installed = self.subgraph(path).edges.len() - 1;
        for d in (0..depth).rev() {
            let image = self.clone_edge_at(path, installed);
            let ancestor_index = if parse {
                self.subgraph(&path[..d]).parse_graph
            } else {
                None
            };
            if self
                .subgraph(&path[..d])
                .edge_position(tail, head, Some(&key))
                .is_some()
            {
                break;
            }
            if let Some(index) = ancestor_index {
                let table = image
                    .attrs
                    .parsed_table()
                    .expect("parsed cloned edge table");
                let builder = self.parser_builder_mut().expect("parse builder");
                builder
                    .push_edge_with_table_for_graph(index, tail as u32, head as u32, &key, table)
                    .expect("push parsed ancestor edge record");
            }
            let g = self.subgraph_mut(&path[..d]);
            g.push_edge(image);
        }
        self.subgraph(path)
            .edge_position(tail, head, Some(&key))
            .expect("edge was just installed at the target graph")
    }
    pub fn set_attr(&mut self, path: &[usize], cat: AttrCat, name: &str, val: &str) {
        self.set_attr_html(path, cat, name, val, false);
    }
    pub fn set_attr_html(
        &mut self,
        path: &[usize],
        cat: AttrCat,
        name: &str,
        val: &str,
        html: bool,
    ) -> bool {
        self.set_attr_inner(path, cat, name, val, html, true)
    }
    fn parsed_table_at(&self, path: &[usize], cat: AttrCat) -> Option<u32> {
        let graph = self.subgraph(path);
        match cat {
            AttrCat::Graph => graph.attrs.graph.parsed_table(),
            AttrCat::Node => graph.attrs.node.parsed_table(),
            AttrCat::Edge => graph.attrs.edge.parsed_table(),
        }
    }
    fn parsed_own_table(&self, path: &[usize]) -> Option<u32> {
        self.subgraph(path).attrs.own.parsed_table()
    }
    fn graph_attr_span(&self, path: &[usize], name: &str) -> Option<(u32, u32, bool)> {
        let store = self.parser_builder()?;
        let own_span = self
            .parsed_own_table(path)
            .and_then(|table| store.table_row_span(table, name));
        let mut value = own_span;
        if value.is_none() {
            for depth in (0..=path.len()).rev() {
                if let Some(table) = self.parsed_table_at(&path[..depth], AttrCat::Graph)
                    && let Some(span) = store.table_row_span(table, name)
                {
                    value = Some(span);
                    break;
                }
            }
        }
        let value = value?;
        Some((
            value.start,
            value.len,
            own_span.is_some_and(|span| span.html),
        ))
    }
    pub fn xset_attr(&mut self, path: &[usize], cat: AttrCat, name: &str, val: &str) {
        if self.parse_state.is_some() {
            let (start, len) = {
                let builder = self.parser_builder_mut().expect("parse builder");
                builder.intern_value(val).expect("intern value")
            };
            if let Some(table) = self.parsed_own_table(path) {
                let builder = self.parser_builder_mut().expect("parse builder");
                let _ = builder.table_set_span(table, name, start, len, false);
            }
            if matches!(cat, AttrCat::Graph) {
                if let Some(table) = self.parsed_table_at(path, AttrCat::Graph) {
                    let has = self
                        .parser_builder()
                        .is_some_and(|b| b.table_row_span(table, name).is_some());
                    let builder = self.parser_builder_mut().expect("parse builder");
                    if has {
                        let _ = builder.table_set_value_span(table, name, start, len);
                    } else {
                        let _ = builder.table_set_span(table, name, start, len, false);
                    }
                }
            }
            return;
        }
        self.subgraph_mut(path)
            .attrs
            .own
            .set_with_html(name, val, false);
        if matches!(cat, AttrCat::Graph) {
            let dict = &mut self.subgraph_mut(path).attrs.graph;
            match dict.def_mut(name) {
                Some(d) => d.defval = val.to_string(),
                None => dict.set_with_html(name, val, false),
            }
        }
        let _ = cat;
    }
    pub fn declare_attr(&mut self, path: &[usize], cat: AttrCat, name: &str) {
        if self.attr_def(path, cat, name).is_some() {
            return;
        }
        self.set_attr_inner(path, cat, name, "", false, false);
    }
    fn set_attr_inner(
        &mut self,
        path: &[usize],
        cat: AttrCat,
        name: &str,
        val: &str,
        html: bool,
        mark_print: bool,
    ) -> bool {
        if self.parse_state.is_some() {
            return self.set_attr_inner_parsed(path, cat, name, val, html, mark_print);
        }
        let at_root = path.is_empty();
        let mut update_local = false;
        if self.subgraph(path).attrs.table(cat).def(name).is_some() {
            update_local = true;
            self.subgraph_mut(path)
                .attrs
                .table_mut(cat)
                .set_with_html(name, val, html);
            if matches!(cat, AttrCat::Graph) {
                let n_subs = self.subgraph(path).subgraphs.len();
                for i in 0..n_subs {
                    let mut child = path.to_vec();
                    child.push(i);
                    let pinned = self
                        .attr(&child, AttrCat::Graph, name)
                        .unwrap_or_default()
                        .to_string();
                    let pinned_html = self.subgraph(&child).attrs.own.is_html(name);
                    let c = self.subgraph_mut(&child);
                    if c.attrs.graph.def(name).is_none() {
                        c.attrs.graph.set_with_html(name, &pinned, pinned_html);
                    }
                }
            }
        } else if self.attr_def(path, cat, name).is_some() {
            self.subgraph_mut(path)
                .attrs
                .table_mut(cat)
                .set_with_html(name, val, html);
        } else {
            self.attrs.table_mut(cat).set_with_html(name, val, html);
            match cat {
                AttrCat::Graph => {
                    for sub in self.all_graph_paths() {
                        self.subgraph_mut(&sub)
                            .attrs
                            .own
                            .set_with_html(name, val, html);
                    }
                }
                AttrCat::Node => {
                    for i in 0..self.node_table.len() {
                        self.node_table[i].attrs.set_with_html(name, val, html);
                    }
                }
                AttrCat::Edge => {
                    for sub in self.all_graph_paths() {
                        for i in 0..self.subgraph(&sub).edges.len() {
                            self.subgraph_mut(&sub).edges[i]
                                .attrs
                                .set_with_html(name, val, html);
                        }
                    }
                }
            }
            if matches!(cat, AttrCat::Graph) && !path.is_empty() {
                self.subgraph_mut(path)
                    .attrs
                    .graph
                    .set_with_html(name, val, html);
            }
        }
        if matches!(cat, AttrCat::Graph) {
            self.subgraph_mut(path)
                .attrs
                .own
                .set_with_html(name, val, html);
        }
        if mark_print && at_root {
            self.attrs.table_mut(cat).mark_print(name, true);
        }
        update_local
    }
    fn set_attr_inner_parsed(
        &mut self,
        path: &[usize],
        cat: AttrCat,
        name: &str,
        val: &str,
        html: bool,
        mark_print: bool,
    ) -> bool {
        let at_root = path.is_empty();
        let mut update_local = false;
        let local_table = self.parsed_table_at(path, cat);
        let local_has = local_table
            .and_then(|table| {
                self.parser_builder()
                    .and_then(|b| b.table_row_span(table, name))
            })
            .is_some();
        let (start, len) = {
            let builder = self.parser_builder_mut().expect("parse builder");
            builder.intern_value(val).expect("intern value")
        };
        if local_has {
            update_local = true;
            if let Some(table) = local_table {
                let builder = self.parser_builder_mut().expect("parse builder");
                let _ = builder.table_set_span(table, name, start, len, html);
            }
            if matches!(cat, AttrCat::Graph) {
                let n_subs = self.subgraph(path).subgraphs.len();
                for i in 0..n_subs {
                    let mut child = path.to_vec();
                    child.push(i);
                    let pinned = self.graph_attr_span(&child, name);
                    let child_graph = self.parsed_table_at(&child, AttrCat::Graph);
                    let has_def = child_graph
                        .and_then(|table| {
                            self.parser_builder()
                                .and_then(|b| b.table_row_span(table, name))
                        })
                        .is_some();
                    if !has_def && let Some(table) = child_graph {
                        let (p_start, p_len, p_html) = match pinned {
                            Some((start, len, html)) => (start, len, html),
                            None => {
                                let builder = self.parser_builder_mut().expect("parse builder");
                                let (start, len) = builder.intern_value("").expect("intern value");
                                (start, len, false)
                            }
                        };
                        let builder = self.parser_builder_mut().expect("parse builder");
                        let _ = builder.table_set_span(table, name, p_start, p_len, p_html);
                    }
                }
            }
        } else if self.attr_def(path, cat, name).is_some() {
            if let Some(table) = local_table {
                let builder = self.parser_builder_mut().expect("parse builder");
                let _ = builder.table_set_span(table, name, start, len, html);
            }
        } else {
            if let Some(table) = self.parsed_table_at(&[], cat) {
                let builder = self.parser_builder_mut().expect("parse builder");
                let _ = builder.table_set_span(table, name, start, len, html);
            }
            match cat {
                AttrCat::Graph => {
                    for sub in self.all_graph_paths() {
                        if let Some(table) = self.parsed_own_table(&sub) {
                            let builder = self.parser_builder_mut().expect("parse builder");
                            let _ = builder.table_set_span(table, name, start, len, html);
                        }
                    }
                }
                AttrCat::Node => {
                    for i in 0..self.node_table.len() {
                        if let Some(table) = self.node_table[i].attrs.parsed_table() {
                            let builder = self.parser_builder_mut().expect("parse builder");
                            let _ = builder.table_set_span(table, name, start, len, html);
                        }
                    }
                }
                AttrCat::Edge => {
                    for sub in self.all_graph_paths() {
                        let count = self.subgraph(&sub).edges.len();
                        for i in 0..count {
                            if let Some(table) = self.subgraph(&sub).edges[i].attrs.parsed_table() {
                                let builder = self.parser_builder_mut().expect("parse builder");
                                let _ = builder.table_set_span(table, name, start, len, html);
                            }
                        }
                    }
                }
            }
            if matches!(cat, AttrCat::Graph) && !path.is_empty() {
                if let Some(table) = self.parsed_table_at(path, AttrCat::Graph) {
                    let builder = self.parser_builder_mut().expect("parse builder");
                    let _ = builder.table_set_span(table, name, start, len, html);
                }
            }
        }
        if matches!(cat, AttrCat::Graph) {
            if let Some(table) = self.parsed_own_table(path) {
                let builder = self.parser_builder_mut().expect("parse builder");
                let _ = builder.table_set_span(table, name, start, len, html);
            }
        }
        if mark_print && at_root {
            if let Some(table) = self.parsed_table_at(&[], cat) {
                let builder = self.parser_builder_mut().expect("parse builder");
                let _ = builder.table_mark_print(table, name, true);
            }
        }
        update_local
    }
    pub fn attr_def(&self, path: &[usize], cat: AttrCat, name: &str) -> Option<AttrDefRef<'_>> {
        if self.parse_state.is_some() {
            let store = self.parser_builder()?;
            for depth in (0..=path.len()).rev() {
                let Some(table) = self.parsed_table_at(&path[..depth], cat) else {
                    continue;
                };
                if let Some(value) = store.table_get(table, name) {
                    return Some(AttrDefRef {
                        name: value.key,
                        defval: value.value,
                        print: value.print,
                        html: value.html,
                    });
                }
            }
            return None;
        }
        for depth in (0..=path.len()).rev() {
            if let Some(d) = self.subgraph(&path[..depth]).attrs.table(cat).def(name) {
                return Some(d);
            }
        }
        None
    }
    pub fn default_attrs(&self, path: &[usize], cat: AttrCat) -> Vec<(&str, &str)> {
        self.default_attrs_html(path, cat)
            .into_iter()
            .map_collect(|(n, v, _)| (n, v))
    }
    fn default_attrs_html(&self, path: &[usize], cat: AttrCat) -> Vec<(&str, &str, bool)> {
        let mut merged: Vec<(&str, &str, bool)> = Vec::new();
        if self.parse_state.is_some() {
            let store = self.parser_builder().expect("parse builder");
            for depth in 0..=path.len() {
                let Some(table) = self.parsed_table_at(&path[..depth], cat) else {
                    continue;
                };
                let mut index = 0;
                while let Some(d) = store.table_at(table, index) {
                    match merged.iter_mut().find(|(n, _, _)| *n == d.key) {
                        Some(slot) => {
                            slot.1 = d.value;
                            slot.2 = d.html;
                        }
                        None => merged.push((d.key, d.value, d.html)),
                    }
                    index += 1;
                }
            }
            crate::common::sort::sort_by(&mut merged, &mut |a, b| a.0.cmp(b.0));
            return merged;
        }
        for depth in 0..=path.len() {
            for d in self.subgraph(&path[..depth]).attrs.table(cat).iter() {
                match merged.iter_mut().find(|(n, _, _)| *n == d.name) {
                    Some(slot) => {
                        slot.1 = d.defval;
                        slot.2 = d.html;
                    }
                    None => merged.push((d.name, d.defval, d.html)),
                }
            }
        }
        crate::common::sort::sort_by(&mut merged, &mut |a, b| a.0.cmp(b.0));
        merged
    }
    pub fn attr(&self, path: &[usize], cat: AttrCat, name: &str) -> Option<&str> {
        if self.parse_state.is_some() {
            if matches!(cat, AttrCat::Graph)
                && let Some(table) = self.parsed_own_table(path)
                && let Some(value) = self.parser_builder().and_then(|b| b.table_get(table, name))
            {
                return Some(value.value);
            }
            return self.attr_def(path, cat, name).map(|d| d.defval);
        }
        match cat {
            AttrCat::Graph => {
                if let Some(v) = self.subgraph(path).attrs.own.get(name) {
                    return Some(v);
                }
                self.attr_def(path, cat, name).map(|d| d.defval)
            }
            AttrCat::Node | AttrCat::Edge => self.attr_def(path, cat, name).map(|d| d.defval),
        }
    }
    pub fn copy_own_attrs(&mut self, from: &[usize], to: &[usize]) {
        let defs: Vec<(String, String, bool)> = self
            .subgraph(from)
            .attrs
            .own
            .iter()
            .map_collect(|d| (d.name.to_string(), d.defval.to_string(), d.html));
        let target = self.subgraph_mut(to);
        for (name, val, html) in defs {
            if html {
                target.attrs.own.set_html(&name, &val);
            } else {
                target.attrs.own.set(&name, &val);
            }
        }
    }
    pub fn node_attr(&self, id: NodeId, name: &str) -> Option<&str> {
        if self.parse_state.is_some() {
            let table = self.node_table[id].attrs.parsed_table()?;
            return self
                .parser_builder()?
                .table_get(table, name)
                .map(|value| value.value);
        }
        self.node_table[id].attrs.get(name)
    }
    pub fn set_node_attr(&mut self, id: NodeId, name: &str, val: &str) -> bool {
        self.set_node_attr_html(id, name, val, false)
    }
    pub fn set_node_attr_html(&mut self, id: NodeId, name: &str, val: &str, html: bool) -> bool {
        if self.parse_state.is_some() {
            let has_def = self
                .parsed_table_at(&[], AttrCat::Node)
                .and_then(|table| self.parser_builder()?.table_row_span(table, name))
                .is_some();
            if !has_def {
                return false;
            }
            let Some(table) = self.node_table[id].attrs.parsed_table() else {
                return false;
            };
            let builder = self.parser_builder_mut().expect("parse builder");
            let _ = builder.table_set(table, name, val, html);
            return true;
        }
        if self.attrs.node.def(name).is_none() {
            return false;
        }
        let node = &mut self.node_table[id];
        if html {
            node.attrs.set_html(name, val);
        } else {
            node.attrs.set(name, val);
        }
        true
    }
    pub fn edge_attr(&self, path: &[usize], idx: usize, name: &str) -> Option<&str> {
        if self.parse_state.is_some() {
            let table = self.subgraph(path).edges[idx].attrs.parsed_table()?;
            return self
                .parser_builder()?
                .table_get(table, name)
                .map(|value| value.value);
        }
        self.subgraph(path).edges[idx].attrs.get(name)
    }
    pub fn set_edge_attr(&mut self, path: &[usize], idx: usize, name: &str, val: &str) -> bool {
        self.set_edge_attr_html(path, idx, name, val, false)
    }
    pub fn set_edge_attr_html(
        &mut self,
        path: &[usize],
        idx: usize,
        name: &str,
        val: &str,
        html: bool,
    ) -> bool {
        if self.parse_state.is_some() {
            let has_def = self
                .parsed_table_at(&[], AttrCat::Edge)
                .and_then(|table| self.parser_builder()?.table_row_span(table, name))
                .is_some();
            if !has_def {
                return false;
            }
            let (tail, head, key) = {
                let e = &self.subgraph(path).edges[idx];
                (e.tail, e.head, e.key.clone())
            };
            let mut tables = Vec::new();
            self.collect_edge_tables_parsed(tail, head, &key, &mut tables);
            let builder = self.parser_builder_mut().expect("parse builder");
            for table in tables {
                let _ = builder.table_set(table, name, val, html);
            }
            return true;
        }
        if self.attrs.edge.def(name).is_none() {
            return false;
        }
        let (tail, head, key) = {
            let e = &self.subgraph(path).edges[idx];
            (e.tail, e.head, e.key.clone())
        };
        self.set_edge_attr_rec(tail, head, &key, name, val, html);
        true
    }
    fn collect_edge_tables_parsed(
        &self,
        tail: NodeId,
        head: NodeId,
        key: &str,
        out: &mut Vec<u32>,
    ) {
        if let Some(i) = self.edge_position(tail, head, Some(key))
            && let Some(table) = self.edges[i].attrs.parsed_table()
        {
            out.push(table);
        }
        for subgraph in &self.subgraphs {
            subgraph.collect_edge_tables_parsed(tail, head, key, out);
        }
    }
    fn set_edge_attr_rec(
        &mut self,
        tail: NodeId,
        head: NodeId,
        key: &str,
        name: &str,
        val: &str,
        html: bool,
    ) {
        if let Some(i) = self.edge_position(tail, head, Some(key)) {
            if html {
                self.edges[i].attrs.set_html(name, val);
            } else {
                self.edges[i].attrs.set(name, val);
            }
        }
        for i in 0..self.subgraphs.len() {
            self.subgraphs[i].set_edge_attr_rec(tail, head, key, name, val, html);
        }
    }
    fn fresh_anon_name(&mut self) -> String {
        let next = self.bump_anon_seq();
        format!("{LOCAL_NAME_PREFIX}{next}")
    }
    pub fn set_local_graph_attr(&mut self, path: &[usize], name: &str, val: &str, html: bool) {
        if self.parse_state.is_some() {
            let (start, len) = {
                let builder = self.parser_builder_mut().expect("parse builder");
                builder.intern_value(val).expect("intern value")
            };
            if let Some(table) = self.parsed_table_at(path, AttrCat::Graph) {
                let builder = self.parser_builder_mut().expect("parse builder");
                let _ = builder.table_set_span(table, name, start, len, html);
            }
            if let Some(table) = self.parsed_own_table(path) {
                let builder = self.parser_builder_mut().expect("parse builder");
                let _ = builder.table_set_span(table, name, start, len, html);
            }
            return;
        }
        let g = self.subgraph_mut(path);
        g.attrs.graph.set_with_html(name, val, html);
        g.attrs.own.set_with_html(name, val, html);
    }
    pub fn extract_subgraph(&self, path: &[usize]) -> ExtractedGraph {
        let src = self.subgraph(path);
        let members: Vec<NodeId> = self.iter_local_nodes(path).map(|(id, _)| id).collect();
        let mut orig_to_local: Vec<Option<NodeId>> = vec![None; self.node_table.len()];
        for (li, &oid) in members.iter().enumerate() {
            orig_to_local[oid] = Some(li);
        }
        let mut out = Graph::new_with_html(self.kind(), src.name(), src.name_html(), self.strict());
        out.attrs = src.attrs.clone();
        out.set_header_seq(src.seq());
        out.cmd_graph_attrs_owned = src.cmd_graph_attrs();
        out.node_table = members
            .iter()
            .map(|&oid| self.node_table[oid].clone())
            .collect();
        for (li, &oid) in members.iter().enumerate() {
            let key = self.node_key(oid).into_owned();
            out.nodes.insert(&key, li);
        }
        let mut edge_map: Vec<usize> = Vec::new();
        for (ei, e) in self.edges.iter().enumerate() {
            let (Some(lt), Some(lh)) = (orig_to_local[e.tail], orig_to_local[e.head]) else {
                continue;
            };
            let mut ne = e.clone();
            ne.tail = lt;
            ne.head = lh;
            out.edges.push(ne);
            edge_map.push(ei);
        }
        fn copy_children(
            src_parent: &Graph,
            dst_parent: &mut Graph,
            orig_root: &Graph,
            orig_to_local: &[Option<NodeId>],
            out_edges: &[(NodeId, NodeId, String, usize)],
        ) {
            for src_sub in &src_parent.subgraphs {
                let mut dst = Graph::new_with_html(
                    src_sub.kind(),
                    src_sub.name(),
                    src_sub.name_html(),
                    src_sub.strict(),
                );
                dst.attrs = src_sub.attrs.clone();
                dst.set_header_seq(src_sub.seq());
                dst.cmd_graph_attrs_owned = src_sub.cmd_graph_attrs();
                for (key, &oid) in src_sub.nodes.iter() {
                    if let Some(Some(local)) = orig_to_local.get(oid) {
                        dst.nodes.insert(key, *local);
                    }
                }
                for e in &src_sub.edges {
                    let (Some(lt), Some(lh)) = (
                        orig_to_local.get(e.tail).copied().flatten(),
                        orig_to_local.get(e.head).copied().flatten(),
                    ) else {
                        continue;
                    };
                    if let Some(&(_, _, _, local_ei)) = out_edges
                        .iter()
                        .find(|(t, h, k, _)| *t == e.tail && *h == e.head && *k == e.key)
                    {
                        let _ = orig_root;
                        let src_e = &orig_root.edges[local_ei];
                        let mut ne = src_e.clone();
                        ne.tail = lt;
                        ne.head = lh;
                        dst.edges.push(ne);
                    }
                }
                copy_children(src_sub, &mut dst, orig_root, orig_to_local, out_edges);
                dst_parent.subgraphs.push(dst);
            }
        }
        let out_edge_meta: Vec<(NodeId, NodeId, String, usize)> = self
            .edges
            .iter()
            .enumerate()
            .filter_map(|(ei, e)| {
                let lt = orig_to_local[e.tail]?;
                let lh = orig_to_local[e.head]?;
                let _ = (lt, lh);
                Some((e.tail, e.head, e.key.clone(), ei))
            })
            .collect();
        copy_children(src, &mut out, self, &orig_to_local, &out_edge_meta);
        ExtractedGraph {
            graph: out,
            node_map: members,
            edge_map,
        }
    }
    pub fn all_graph_paths(&self) -> Vec<Vec<usize>> {
        fn walk(g: &Graph, prefix: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
            out.push(prefix.clone());
            for (i, s) in g.subgraphs.iter().enumerate() {
                prefix.push(i);
                walk(s, prefix, out);
                prefix.pop();
            }
        }
        let mut out = Vec::new();
        walk(self, &mut Vec::new(), &mut out);
        out
    }
}
use crate::cgraph::column::Column;
use crate::common::iter::IteratorExt as _;

impl Layout {
    /// Publish this completed layout as the shared bridge result / layout
    /// chunk (T-013).  This is the boundary where engines hand geometry to
    /// the incremental layer; it does not run on the default render path.
    pub fn to_layout_result(&self, g: &Graph) -> drawing_ir::LayoutResult {
        use drawing_ir::{LayoutResult, PlacedCluster, PlacedEdge, PlacedNode, Point};
        let nodes = g
            .iter_nodes()
            .map(|(id, _node)| {
                let i = id;
                let pos = self.pos.get(i).copied().flatten().unwrap_or((0.0, 0.0));
                let geom = self.node_geom.get(i).copied().flatten();
                let (width, height) = match geom {
                    Some(geom) => (geom.bb.1.0 - geom.bb.0.0, geom.bb.1.1 - geom.bb.0.1),
                    None => (0.0, 0.0),
                };
                PlacedNode {
                    id: g.node_name(id).to_string(),
                    x: pos.0,
                    y: pos.1,
                    width,
                    height,
                    xlabel_pos: self
                        .node_xlabel_pos
                        .get(i)
                        .copied()
                        .flatten()
                        .map(|(x, y)| Point::new(x, y)),
                    ports: Vec::new(),
                }
            })
            .collect();
        let edges = g
            .edges
            .iter()
            .enumerate()
            .map(|(i, edge)| {
                let id = if edge.key.is_empty() {
                    format!(
                        "{}->{}#{}",
                        g.node_name(edge.tail),
                        g.node_name(edge.head),
                        i
                    )
                } else {
                    edge.key.clone()
                };
                let mut points = Vec::new();
                if let Some(spline) = self.splines.get(i).and_then(|s| s.as_ref()) {
                    let total: usize = spline.list.iter().map(|b| b.list.len()).sum();
                    points.reserve(total);
                    for bezier in &spline.list {
                        points.extend(bezier.list.iter().map(|&(x, y)| Point::new(x, y)));
                    }
                }
                PlacedEdge {
                    id,
                    points,
                    label_pos: self
                        .edge_label_pos
                        .get(i)
                        .copied()
                        .flatten()
                        .map(|(x, y)| Point::new(x, y)),
                    head_label_pos: self
                        .head_label_pos
                        .get(i)
                        .copied()
                        .flatten()
                        .map(|(x, y)| Point::new(x, y)),
                    tail_label_pos: self
                        .tail_label_pos
                        .get(i)
                        .copied()
                        .flatten()
                        .map(|(x, y)| Point::new(x, y)),
                    xlabel_pos: self
                        .edge_xlabel_pos
                        .get(i)
                        .copied()
                        .flatten()
                        .map(|(x, y)| Point::new(x, y)),
                    routing_kind: None,
                    source_port: None,
                    target_port: None,
                }
            })
            .collect();
        let clusters = self
            .clusters
            .iter()
            .enumerate()
            .map(|(i, cluster)| {
                let path = self.cluster_paths.get(i);
                let id = path
                    .map(|p| p.iter().map(usize::to_string).collect::<Vec<_>>().join("/"))
                    .filter(|p| !p.is_empty())
                    .unwrap_or_else(|| format!("cluster#{i}"));
                PlacedCluster {
                    id,
                    path: None,
                    x: cluster.bb.0.0,
                    y: cluster.bb.0.1,
                    width: cluster.bb.1.0 - cluster.bb.0.0,
                    height: cluster.bb.1.1 - cluster.bb.0.1,
                    label_pos: cluster.label_pos.map(|(x, y)| Point::new(x, y)),
                    label_size: cluster.label_dimen.map(|(w, h)| drawing_ir::LayoutSize {
                        width: w,
                        height: h,
                    }),
                }
            })
            .collect();
        LayoutResult {
            nodes,
            edges,
            clusters,
            graph_size: Point::new(self.bb.1.0 - self.bb.0.0, self.bb.1.1 - self.bb.0.1),
        }
    }

    /// Encode the completed layout into the chunk-backed format (T-013).
    pub fn publish_layout_chunk(
        &self,
        g: &Graph,
    ) -> Result<drawing_ir::layout_chunk::LayoutChunk, drawing_ir::layout_chunk::LayoutChunkError>
    {
        self.to_layout_result(g).to_layout_chunk()
    }
}
