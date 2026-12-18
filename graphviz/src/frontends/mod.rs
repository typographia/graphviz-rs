//! Opt-in text2ir frontends (feature-gated; never part of default/full).
//!
//! Each frontend implements `drawing_ir::TextFrontend` and produces verified
//! Drawing IR.  Features stay opt-in so default Graphviz/wasm builds and
//! engine lists remain byte-identical to the reference baseline.

#[cfg(feature = "text-mermaid")]
pub mod mermaid;

#[cfg(feature = "text-mermaid")]
pub use mermaid::{
    MermaidFrontend, parse_mermaid_to_module, register_mermaid_frontend, render_preview_svg,
};
