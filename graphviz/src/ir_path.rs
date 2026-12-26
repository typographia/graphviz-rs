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

use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, OnceLock};
use std::thread::ThreadId;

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
    /// Explicit dictionary (`nodes` bucket) walks during diagram chunk export.
    pub diagram_dict_walks: u64,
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
    /// Graph header fields served from a diagram chunk/builder row.
    pub graph_header_reads: u64,
    /// Layout chunks published by the default SVG path.
    pub layout_chunk_publishes: u64,
    /// Layout chunk views constructed for rendering.
    pub layout_chunk_reads: u64,
    /// Whole-table `LayoutStateData` conversions (`layout_to_state`/`layout_from_state`).
    pub layout_state_full_copies: u64,
    /// CLI tool entry points observed (see [`note_tool_invocation`]).
    pub tool_invocations: BTreeMap<String, u64>,
}

#[derive(Default)]
struct ThreadState {
    snapshot: IrPathSnapshot,
    graph_constructions: u64,
    plain_element_copies: u64,
    diagram_chunk_exports: u64,
    diagram_attr_table_walks: u64,
    diagram_dict_walks: u64,
    diagram_chunk_reconstructions: u64,
    graph_to_module_calls: u64,
    module_to_graph_calls: u64,
    chunk_attr_reads: u64,
    diagram_chunk_reads: u64,
    graph_header_reads: u64,
    layout_chunk_publishes: u64,
    layout_chunk_reads: u64,
    layout_state_full_copies: u64,
    trace_chunk_read: bool,
}

fn state_slot() -> &'static Mutex<HashMap<ThreadId, ThreadState>> {
    static STATES: OnceLock<Mutex<HashMap<ThreadId, ThreadState>>> = OnceLock::new();
    STATES.get_or_init(|| Mutex::new(HashMap::new()))
}

fn with_thread<R>(f: impl FnOnce(&mut ThreadState) -> R) -> R {
    let mut states = state_slot()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let state = states.entry(std::thread::current().id()).or_default();
    f(state)
}

fn bump(map: &mut BTreeMap<String, u64>, key: &str) {
    *map.entry(key.to_string()).or_insert(0) += 1;
}

/// Reset all observation counters on the current thread.
pub fn reset() {
    let mut states = state_slot()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    states.insert(std::thread::current().id(), ThreadState::default());
}

/// Snapshot the counters observed on the current thread.
pub fn snapshot() -> IrPathSnapshot {
    with_thread(|state| {
        let mut snap = state.snapshot.clone();
        snap.graph_constructions = state.graph_constructions;
        snap.plain_element_copies = state.plain_element_copies;
        snap.diagram_chunk_exports = state.diagram_chunk_exports;
        snap.diagram_attr_table_walks = state.diagram_attr_table_walks;
        snap.diagram_dict_walks = state.diagram_dict_walks;
        snap.diagram_chunk_reconstructions = state.diagram_chunk_reconstructions;
        snap.graph_to_module_calls = state.graph_to_module_calls;
        snap.module_to_graph_calls = state.module_to_graph_calls;
        snap.chunk_attr_reads = state.chunk_attr_reads;
        snap.diagram_chunk_reads = state.diagram_chunk_reads;
        snap.graph_header_reads = state.graph_header_reads;
        snap.layout_chunk_publishes = state.layout_chunk_publishes;
        snap.layout_chunk_reads = state.layout_chunk_reads;
        snap.layout_state_full_copies = state.layout_state_full_copies;
        snap
    })
}

/// Record that a render entry point read the graph store for `format`.
pub fn note_format_read(format: &str) {
    with_thread(|state| bump(&mut state.snapshot.format_reads, format));
    trace(&format!("read-format:{format}"));
}

/// Record that `format`'s default path projected the graph through IR.
pub fn note_format_ir_projection(format: &str) {
    with_thread(|state| bump(&mut state.snapshot.format_ir_reads, format));
    trace(&format!("ir-projection:{format}"));
}

/// Record a read served by a chunk-backed attribute table.
pub fn note_chunk_attr_read() {
    with_thread(|state| state.chunk_attr_reads += 1);
    trace_first_chunk_read();
}

/// Record a graph header field read served by a chunk/builder row.
pub fn note_graph_header_read() {
    with_thread(|state| state.graph_header_reads += 1);
}

/// Record an explicit diagram-chunk record read by a tool.
pub fn note_diagram_chunk_read() {
    with_thread(|state| state.diagram_chunk_reads += 1);
    trace_first_chunk_read();
    trace("diagram-chunk-read");
}

fn trace_first_chunk_read() {
    let first = with_thread(|state| {
        if state.trace_chunk_read {
            false
        } else {
            state.trace_chunk_read = true;
            true
        }
    });
    if first {
        trace("read-chunk");
    }
}

/// Record a layout-state chunk publish on the default SVG path.
pub fn note_layout_chunk_publish() {
    with_thread(|state| state.layout_chunk_publishes += 1);
    trace("layout-chunk-publish");
}

/// Record a layout-state chunk view constructed for rendering.
pub fn note_layout_chunk_read() {
    with_thread(|state| state.layout_chunk_reads += 1);
    trace("layout-chunk-read");
}

/// Record a full `LayoutStateData` table copy on the legacy conversion path.
pub fn note_layout_state_full_copy() {
    with_thread(|state| state.layout_state_full_copies += 1);
    trace("layout-state-full-copy");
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
    with_thread(|state| state.diagram_chunk_exports += 1);
    trace("diagram-chunk-export");
}

/// Record a walk over a live attribute table while exporting a diagram chunk.
pub fn note_diagram_attr_table_walk() {
    with_thread(|state| state.diagram_attr_table_walks += 1);
}

/// Record a walk over a live `nodes` dictionary while exporting a diagram chunk.
pub fn note_diagram_dict_walk() {
    with_thread(|state| state.diagram_dict_walks += 1);
}

/// Record an explicit diagram-chunk reconstruction.
pub fn note_diagram_chunk_reconstruction() {
    with_thread(|state| state.diagram_chunk_reconstructions += 1);
    trace("diagram-chunk-reconstruct");
}

/// Record an explicit `graph_to_module` projection.
pub fn note_graph_to_module() {
    with_thread(|state| state.graph_to_module_calls += 1);
    trace("graph-to-module");
}

/// Record an explicit `module_to_graph` reconstruction.
pub fn note_module_to_graph() {
    with_thread(|state| state.module_to_graph_calls += 1);
    trace("module-to-graph");
}

/// Record a successful DOT parse (graph-store read).
pub fn note_graph_store_read() {
    with_thread(|state| state.snapshot.graph_store_reads += 1);
    trace("read-graph-store");
}

/// Record a graph-store write (canonical/DOT emitter).
pub fn note_graph_store_write() {
    with_thread(|state| state.snapshot.graph_store_writes += 1);
    trace("write-graph-store");
}

/// Record construction of a `Graph` value.
pub fn note_graph_constructed() {
    with_thread(|state| state.graph_constructions += 1);
}

/// Record `n` owned per-element plain-renderer structures.
pub fn note_plain_element_copies(n: usize) {
    with_thread(|state| state.plain_element_copies += n as u64);
}

/// Record that a CLI tool was entered.
pub fn note_tool_invocation(tool: &str) {
    with_thread(|state| bump(&mut state.snapshot.tool_invocations, tool));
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
