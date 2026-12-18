//! Optional text2ir frontends (opt-in Cargo features; never in default/full).

#[cfg(feature = "text-plantuml")]
pub mod plantuml;
