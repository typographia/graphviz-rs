//! Deterministic incremental SLO benchmark (T-094).
//!
//! Runs the fixed 1k-node continuous-edit workload and prints the measured
//! report as JSON on stdout.  The gate (`judge/gates/incremental-slo.sh`)
//! parses this JSON and checks it against `incremental-slo-baseline.json`.
//!
//! Usage:
//!   cargo run -q -p drawing-ir --example incremental_slo
//!   INCREMENTAL_SLO_REVISIONS=400 cargo run -q -p drawing-ir --example incremental_slo
//!
//! The workload is deterministic; only the timings are host-dependent.

use drawing_ir::slo::{DEFAULT_NODE_COUNT, DEFAULT_REVISION_COUNT, run, run_with_factor};

fn main() {
    let revisions = std::env::var("INCREMENTAL_SLO_REVISIONS")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(DEFAULT_REVISION_COUNT);
    let nodes = std::env::var("INCREMENTAL_SLO_NODES")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(DEFAULT_NODE_COUNT);
    let factor = std::env::var("INCREMENTAL_SLO_FACTOR")
        .ok()
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value > 0.0);
    let report = match factor {
        Some(factor) => run_with_factor(nodes, revisions, factor),
        None => run(nodes, revisions),
    };
    println!("{}", report.to_json());
}
