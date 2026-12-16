//! gvmap map generation (`cmd/gvmap`).
pub(crate) mod clustering;
pub(crate) mod country;
pub(crate) mod dotio;
pub(crate) mod make_map;
pub(crate) mod stress;

pub use make_map::{GvMapParams, make_map};
