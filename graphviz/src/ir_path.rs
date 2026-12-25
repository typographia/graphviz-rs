//! Lightweight, always-on instrumentation for the "all paths go through IR"
//! contract (GOAL.md I9 / SC-A11, TODO T-113).
//!
//! The counters below are diagnostics only: they never influence rendering.
//! Library tests inspect [`snapshot`]; the CLI tools additionally emit a
//! stable trace line on stderr when `GRAPHVIZ_IR_PATH_TRACE` is set so the
//! integration tests can prove each shipped binary touched the graph store.
//!
//! Parsed graphs are backed by the chunk diagram store (`T-014`): attribute
//! reads go through the chunk façade and runtime writes go to the overlay.
//! [`IrPathSnapshot::format_ir_reads`] records every format whose default
//! render path reads that IR-backed graph, and the SVG family additionally
//! publishes the layout chunk through the IR pipeline.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IrPathSnapshot {
    /// Formats whose render entry point read the graph store.
    pub format_reads: BTreeMap<String, u64>,
    /// Formats whose default path projected the graph through IR artifacts.
    pub format_ir_reads: BTreeMap<String, u64>,
    /// Successful DOT parses (a read of the graph store).
    pub graph_store_reads: u64,
    /// Canonical/DOT writer invocations (a write of the graph store).
    pub graph_store_writes: u64,
    /// `Graph` values constructed (including copies rebuilt from IR).
    pub graph_constructions: u64,
    /// Per-element owned plain-renderer structs materialized.
    pub plain_element_copies: u64,
    /// Explicit graph -> diagram chunk exports (`graph_to_diagram_chunk`).
    pub diagram_chunk_exports: u64,
    /// Explicit attribute-table walks during diagram chunk export.
    pub diagram_attr_table_walks: u64,
    /// Explicit diagram chunk -> graph reconstructions.
    pub diagram_chunk_reconstructions: u64,
    /// Explicit graph -> Drawing IR module projections.
    pub graph_to_module_calls: u64,
    /// Explicit Drawing IR module -> graph reconstructions.
    pub module_to_graph_calls: u64,
    /// Attribute reads served by a diagram chunk base table.
    pub chunk_attr_reads: u64,
    /// Explicit diagram chunk record rows read by a tool.
    pub diagram_chunk_reads: u64,
    /// Layout chunks published by the default SVG path.
    pub layout_chunk_publishes: u64,
    /// Layout chunk views constructed for rendering.
    pub layout_chunk_reads: u64,
    /// Whole-table `LayoutStateData` conversions (`layout_to_state`/`layout_from_state`).
    pub layout_state_full_copies: u64,
    /// CLI tool entry points observed (see [`note_tool_invocation`]).
    pub tool_invocations: BTreeMap<String, u64>,
}

thread_local! {
    static STATE: RefCell<IrPathSnapshot> = RefCell::new(IrPathSnapshot::default());
    static GRAPH_CONSTRUCTIONS: Cell<u64> = const { Cell::new(0) };
    static PLAIN_ELEMENT_COPIES: Cell<u64> = const { Cell::new(0) };
    static DIAGRAM_CHUNK_EXPORTS: Cell<u64> = const { Cell::new(0) };
    static DIAGRAM_ATTR_TABLE_WALKS: Cell<u64> = const { Cell::new(0) };
    static DIAGRAM_CHUNK_RECONSTRUCTIONS: Cell<u64> = const { Cell::new(0) };
    static GRAPH_TO_MODULE_CALLS: Cell<u64> = const { Cell::new(0) };
    static MODULE_TO_GRAPH_CALLS: Cell<u64> = const { Cell::new(0) };
    static CHUNK_ATTR_READS: Cell<u64> = const { Cell::new(0) };
    static DIAGRAM_CHUNK_READS: Cell<u64> = const { Cell::new(0) };
    static LAYOUT_CHUNK_PUBLISHES: Cell<u64> = const { Cell::new(0) };
    static LAYOUT_CHUNK_READS: Cell<u64> = const { Cell::new(0) };
    static LAYOUT_STATE_FULL_COPIES: Cell<u64> = const { Cell::new(0) };
    static TRACE_CHUNK_READ: Cell<bool> = const { Cell::new(false) };
}

fn with_state<R>(f: impl FnOnce(&mut IrPathSnapshot) -> R) -> R {
    STATE.with(|state| f(&mut state.borrow_mut()))
}

fn bump(map: &mut BTreeMap<String, u64>, key: &str) {
    *map.entry(key.to_string()).or_insert(0) += 1;
}

/// Reset all observation counters on the current thread.
pub fn reset() {
    with_state(|state| *state = IrPathSnapshot::default());
    GRAPH_CONSTRUCTIONS.with(|count| count.set(0));
    PLAIN_ELEMENT_COPIES.with(|count| count.set(0));
    DIAGRAM_CHUNK_EXPORTS.with(|count| count.set(0));
    DIAGRAM_ATTR_TABLE_WALKS.with(|count| count.set(0));
    DIAGRAM_CHUNK_RECONSTRUCTIONS.with(|count| count.set(0));
    GRAPH_TO_MODULE_CALLS.with(|count| count.set(0));
    MODULE_TO_GRAPH_CALLS.with(|count| count.set(0));
    CHUNK_ATTR_READS.with(|count| count.set(0));
    DIAGRAM_CHUNK_READS.with(|count| count.set(0));
    LAYOUT_CHUNK_PUBLISHES.with(|count| count.set(0));
    LAYOUT_CHUNK_READS.with(|count| count.set(0));
    LAYOUT_STATE_FULL_COPIES.with(|count| count.set(0));
    TRACE_CHUNK_READ.with(|flag| flag.set(false));
}

/// Snapshot the counters observed on the current thread.
pub fn snapshot() -> IrPathSnapshot {
    let mut snap = with_state(|state| state.clone());
    snap.graph_constructions = GRAPH_CONSTRUCTIONS.with(Cell::get);
    snap.plain_element_copies = PLAIN_ELEMENT_COPIES.with(Cell::get);
    snap.diagram_chunk_exports = DIAGRAM_CHUNK_EXPORTS.with(Cell::get);
    snap.diagram_attr_table_walks = DIAGRAM_ATTR_TABLE_WALKS.with(Cell::get);
    snap.diagram_chunk_reconstructions = DIAGRAM_CHUNK_RECONSTRUCTIONS.with(Cell::get);
    snap.graph_to_module_calls = GRAPH_TO_MODULE_CALLS.with(Cell::get);
    snap.module_to_graph_calls = MODULE_TO_GRAPH_CALLS.with(Cell::get);
    snap.chunk_attr_reads = CHUNK_ATTR_READS.with(Cell::get);
    snap.diagram_chunk_reads = DIAGRAM_CHUNK_READS.with(Cell::get);
    snap.layout_chunk_publishes = LAYOUT_CHUNK_PUBLISHES.with(Cell::get);
    snap.layout_chunk_reads = LAYOUT_CHUNK_READS.with(Cell::get);
    snap.layout_state_full_copies = LAYOUT_STATE_FULL_COPIES.with(Cell::get);
    snap
}

/// Record that a render entry point read the graph store for `format`.
pub fn note_format_read(format: &str) {
    with_state(|state| bump(&mut state.format_reads, format));
    trace(&format!("read-format:{format}"));
}

/// Record that `format`'s default path projected the graph through IR.
pub fn note_format_ir_projection(format: &str) {
    with_state(|state| bump(&mut state.format_ir_reads, format));
    trace(&format!("ir-projection:{format}"));
}

/// Record a read served by a chunk-backed attribute table.
pub fn note_chunk_attr_read() {
    CHUNK_ATTR_READS.with(|count| count.set(count.get() + 1));
    trace_first_chunk_read();
}

/// Record an explicit diagram-chunk record read by a tool.
pub fn note_diagram_chunk_read() {
    DIAGRAM_CHUNK_READS.with(|count| count.set(count.get() + 1));
    trace_first_chunk_read();
    trace("diagram-chunk-read");
}

fn trace_first_chunk_read() {
    TRACE_CHUNK_READ.with(|traced| {
        if !traced.get() {
            traced.set(true);
            trace("read-chunk");
        }
    });
}

/// Record a layout-state chunk publish on the default SVG path.
pub fn note_layout_chunk_publish() {
    LAYOUT_CHUNK_PUBLISHES.with(|count| count.set(count.get() + 1));
    trace("layout-chunk-publish");
}

/// Record a layout-state chunk view constructed for rendering.
pub fn note_layout_chunk_read() {
    LAYOUT_CHUNK_READS.with(|count| count.set(count.get() + 1));
    trace("layout-chunk-read");
}

/// Record a full `LayoutStateData` table copy on the legacy conversion path.
pub fn note_layout_state_full_copy() {
    LAYOUT_STATE_FULL_COPIES.with(|count| count.set(count.get() + 1));
}

/// Record that an operation read an IR-backed diagram chunk (used by the
/// parser and CLI tools whose graph store lives in chunks).
pub fn note_graph_ir_projection() {
    trace("ir-projection");
}

/// Record that a parser/tool published its diagram chunk directly.
pub fn note_diagram_chunk_direct() {
    trace("diagram-chunk-direct");
}

/// Record an explicit `graph_to_diagram_chunk` export (not the parse path).
pub fn note_diagram_chunk_export() {
    DIAGRAM_CHUNK_EXPORTS.with(|count| count.set(count.get() + 1));
}

/// Record a walk over a live attribute table while exporting a diagram chunk.
pub fn note_diagram_attr_table_walk() {
    DIAGRAM_ATTR_TABLE_WALKS.with(|count| count.set(count.get() + 1));
}

/// Record an explicit diagram-chunk reconstruction.
pub fn note_diagram_chunk_reconstruction() {
    DIAGRAM_CHUNK_RECONSTRUCTIONS.with(|count| count.set(count.get() + 1));
}

/// Record an explicit `graph_to_module` projection.
pub fn note_graph_to_module() {
    GRAPH_TO_MODULE_CALLS.with(|count| count.set(count.get() + 1));
}

/// Record an explicit `module_to_graph` reconstruction.
pub fn note_module_to_graph() {
    MODULE_TO_GRAPH_CALLS.with(|count| count.set(count.get() + 1));
}

/// Record a successful DOT parse (graph-store read).
pub fn note_graph_store_read() {
    with_state(|state| state.graph_store_reads += 1);
    trace("read-graph-store");
}

/// Record a graph-store write (canonical/DOT emitter).
pub fn note_graph_store_write() {
    with_state(|state| state.graph_store_writes += 1);
    trace("write-graph-store");
}

/// Record construction of a `Graph` value.
pub fn note_graph_constructed() {
    GRAPH_CONSTRUCTIONS.with(|count| count.set(count.get() + 1));
}

/// Record `n` owned per-element plain-renderer structures.
pub fn note_plain_element_copies(n: usize) {
    PLAIN_ELEMENT_COPIES.with(|count| count.set(count.get() + n as u64));
}

/// Record that a CLI tool was entered.
pub fn note_tool_invocation(tool: &str) {
    with_state(|state| bump(&mut state.tool_invocations, tool));
    trace(&format!("tool:{tool}"));
}

/// Emit a trace line on stderr when `GRAPHVIZ_IR_PATH_TRACE` is set.
///
/// The optional `GRAPHVIZ_IR_PATH_TAG` value identifies the CLI tool.  This
/// keeps the per-tool integration tests independent of binary internals while
/// leaving normal output byte-identical.
fn trace(event: &str) {
    if std::env::var_os("GRAPHVIZ_IR_PATH_TRACE").is_none() {
        return;
    }
    let tag = std::env::var("GRAPHVIZ_IR_PATH_TAG").unwrap_or_default();
    eprintln!("[ir-path] tag={tag} event={event}");
}
