//! Dialect scene/layout architecture (A-15).
//!
//! The current `diagram -> layout -> draw` lowering is being migrated to a
//! semantic scene layer plus per-family layout plugins.  `scene` is the
//! migration shim: it represents existing lowering inputs without changing
//! output bytes.

#[cfg(feature = "text-d2")]
pub mod d2;
#[cfg(feature = "text-mermaid")]
pub mod mermaid;
#[cfg(feature = "text-plantuml")]
pub mod plantuml;
pub mod scene;
pub mod style;

/// All scene plugins compiled into this build.  This registry is the source
/// of truth for the conformance capability report and scene/capability gate.
pub fn capabilities() -> Vec<crate::dialect::scene::SceneCapability> {
    let mut out = Vec::new();
    #[cfg(feature = "text-d2")]
    out.extend_from_slice(d2::layout::CAPABILITIES);
    #[cfg(feature = "text-mermaid")]
    out.extend_from_slice(mermaid::layout::CAPABILITIES);
    #[cfg(feature = "text-plantuml")]
    out.extend_from_slice(plantuml::layout::CAPABILITIES);
    out
}
