//! Dialect scene/layout architecture (A-15).
//!
//! The current `diagram -> layout -> draw` lowering is being migrated to a
//! semantic scene layer plus per-family layout plugins.  `scene` is the
//! migration shim: it represents existing lowering inputs without changing
//! output bytes.

#[cfg(feature = "text-d2")]
pub mod d2;
pub mod scene;
pub mod style;
