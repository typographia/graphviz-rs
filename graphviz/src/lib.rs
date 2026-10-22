//! graphviz-rs: pure-Rust port of Graphviz 16.1.0 (spec 2026-09-22).
//!
//! Engines and subsystems are ported module by module across the M0 tasks;
//! modules listed below are pre-stubbed so later tasks can fill them in.

pub mod cdt;
pub mod cgraph;
pub mod cli;
pub mod common;
pub mod gvc;
pub mod layout;
pub mod render;
pub(crate) mod plugins;
pub mod rich;

/// Ported upstream Graphviz version.
pub const VERSION: &str = "16.1.0";

/// CLI entry point; returns the process exit code.
pub fn run(argv: Vec<String>) -> i32 {
    cli::run(argv)
}
