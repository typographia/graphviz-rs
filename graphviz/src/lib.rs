//! graphviz-rs: pure-Rust port of Graphviz 16.1.3 (spec 2026-09-22).
#![allow(
    clippy::possible_missing_else,
    clippy::needless_ifs,
    clippy::question_mark,
    reason = "compacted source layout joins block ends and follow-up statements on one line"
)]
pub mod cdt;
pub mod cgraph;
#[cfg(not(target_family = "wasm"))]
pub mod cli;
pub mod common;
#[cfg(not(target_family = "wasm"))]
pub mod edgepaint;
mod gts;
pub mod gvc;
#[cfg(not(target_family = "wasm"))]
pub mod gvmap;
pub mod layout;
#[cfg(not(target_family = "wasm"))]
pub(crate) mod plugins;
pub mod render;
pub mod rich;
pub const VERSION: &str = "16.1.3";
pub const BUILD_DATE: &str = "20261206.1658";
#[cfg(not(target_family = "wasm"))]
pub fn run(argv: &[String]) -> i32 {
    cli::run(argv)
}
