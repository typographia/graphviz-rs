//! Optional text2ir frontends (opt-in Cargo features; never in default/full).

#[cfg(feature = "text-plantuml")]
pub mod plantuml;

#[cfg(feature = "text-d2")]
pub mod d2;
