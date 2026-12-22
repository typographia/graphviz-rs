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
    /// CLI tool entry points observed (see [`note_tool_invocation`]).
    pub tool_invocations: BTreeMap<String, u64>,
}

thread_local! {
    static STATE: RefCell<IrPathSnapshot> = RefCell::new(IrPathSnapshot::default());
    static GRAPH_CONSTRUCTIONS: Cell<u64> = const { Cell::new(0) };
    static PLAIN_ELEMENT_COPIES: Cell<u64> = const { Cell::new(0) };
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
}

/// Snapshot the counters observed on the current thread.
pub fn snapshot() -> IrPathSnapshot {
    let mut snap = with_state(|state| state.clone());
    snap.graph_constructions = GRAPH_CONSTRUCTIONS.with(Cell::get);
    snap.plain_element_copies = PLAIN_ELEMENT_COPIES.with(Cell::get);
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

/// Record that an operation read an IR-backed diagram chunk (used by the
/// parser and CLI tools whose graph store lives in chunks).
pub fn note_graph_ir_projection() {
    trace("ir-projection");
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
