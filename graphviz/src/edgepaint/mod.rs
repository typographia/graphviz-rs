//! Edge painting (`cmd/edgepaint`, `lib/edgepaint`).
mod coloring;
mod furtherest;
mod geometry;
mod lab;
mod lab_gamut;
pub(crate) mod palette;
pub(crate) use coloring::{Rng, node_distinct_coloring, parse_one_double, parse_two_doubles_comma};
pub use coloring::{edge_distinct_coloring, known_color_scheme};
