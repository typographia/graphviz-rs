//! graphviz-rs: pure-Rust port of Graphviz 16.1.0 (spec 2026-09-22).
#![allow(
    clippy::possible_missing_else,
    clippy::needless_ifs,
    clippy::question_mark,
    reason = "compacted source layout joins block ends and follow-up statements on one line"
)]
pub mod cdt; pub mod cgraph; pub mod cli; pub mod common;
pub mod gvc; pub mod layout; pub(crate) mod plugins; pub mod render;
pub mod rich;
pub const VERSION: &str = "16.1.0";
pub const BUILD_DATE: &str = "20260904.0139";
pub fn run(argv: &[String]) -> i32 { cli::run(argv) }
