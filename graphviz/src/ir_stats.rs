//! Opt-in IR phase accounting for the default SVG path (T-120).
//!
//! Enabled only by the `ir-stats` feature (never default/full), so released
//! library and wasm artifacts are untouched.  The measurement binary
//! (`examples/ir_overhead.rs`) resets the counters, renders the default path
//! and reads the accumulated nanoseconds of the phases that exist only because
//! the render goes through Drawing IR:
//!
//! - `diagram_chunk` (graph -> diagram chunk write + façade attach),
//! - `verify_text` (Drawing IR verification),
//! - `build_layout_module` (LayoutIR materialization),
//! - `verify_layout` (LayoutIR verification),
//! - `reconstruct` (IR -> cgraph reconstruction, including layout/attr state
//!   extraction).
//!
//! The rich SVG render itself is deliberately not counted: it is shared with
//! the direct-rich baseline.  Per-thread counters keep the instrumentation
//! allocation-free; the default path is single-threaded.

use std::sync::atomic::{AtomicU64, Ordering};

/// IR-only phases recorded on the default SVG path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// cgraph semantic graph -> diagram chunk write.
    GraphToModule,
    /// Drawing IR verification.
    VerifyText,
    /// Post-layout state -> LayoutIR module.
    BuildLayout,
    /// LayoutIR verification.
    VerifyLayout,
    /// IR -> cgraph reconstruction (extract layout/attrs + rebuild graph).
    Reconstruct,
}

/// Number of phases tracked (one slot per [`Phase`]).
pub const PHASE_COUNT: usize = 5;

/// Stable phase names, index-aligned with [`Phase`].
pub const PHASE_NAMES: [&str; PHASE_COUNT] = [
    "diagram_chunk",
    "verify_text",
    "build_layout_module",
    "verify_layout",
    "reconstruct",
];

static PHASES_NS: [AtomicU64; PHASE_COUNT] = [const { AtomicU64::new(0) }; PHASE_COUNT];

#[inline]
fn index(phase: Phase) -> usize {
    match phase {
        Phase::GraphToModule => 0,
        Phase::VerifyText => 1,
        Phase::BuildLayout => 2,
        Phase::VerifyLayout => 3,
        Phase::Reconstruct => 4,
    }
}

pub fn reset() {
    for slot in &PHASES_NS {
        slot.store(0, Ordering::Relaxed);
    }
}

/// Add elapsed nanoseconds to one phase.
#[inline]
pub fn add(phase: Phase, elapsed_ns: u64) {
    PHASES_NS[index(phase)].fetch_add(elapsed_ns, Ordering::Relaxed);
}

/// Current per-phase nanoseconds, index-aligned with [`PHASE_NAMES`].
pub fn snapshot_ns() -> [u64; PHASE_COUNT] {
    let mut out = [0; PHASE_COUNT];
    for (slot, value) in PHASES_NS.iter().zip(out.iter_mut()) {
        *value = slot.load(Ordering::Relaxed);
    }
    out
}

/// Total IR-only nanoseconds across all phases.
pub fn total_ns() -> u64 {
    snapshot_ns().iter().copied().sum()
}
