//! Optional text2ir frontends (opt-in Cargo features; never in default/full).
//!
//! Each frontend implements `drawing_ir::TextFrontend` and produces verified
//! Drawing IR.  Features stay opt-in so default Graphviz/wasm builds and
//! engine lists remain byte-identical to the reference baseline.

#[cfg(feature = "text-plantuml")]
pub mod plantuml;

#[cfg(feature = "text-mermaid")]
pub mod mermaid;

#[cfg(feature = "text-mermaid")]
pub use mermaid::{
    MermaidFrontend, parse_mermaid_to_module, register_mermaid_frontend, render_preview_svg,
};

#[cfg(feature = "text-d2")]
pub mod d2;

#[cfg(feature = "text-paperdraw")]
pub mod paperdraw;

#[cfg(feature = "text-paperdraw")]
pub use paperdraw::{
    PaperDrawFrontend, lower_paperdraw_to_diagram, lower_paperdraw_to_draw,
    parse_paperdraw_to_module, register_paperdraw, render_paperdraw_svg,
};

#[cfg(feature = "text-penrose")]
pub mod penrose;

#[cfg(feature = "text-penrose")]
pub use penrose::{
    PenroseFrontend, lower_penrose_to_draw, parse_and_render_penrose_svg,
    parse_penrose_bundle_to_module, parse_penrose_to_draw_module, register_penrose,
    register_penrose_frontend, render_penrose_module_svg,
};

#[cfg(feature = "text-textusm")]
pub mod textusm;

#[cfg(feature = "text-textusm")]
pub use textusm::{
    TextUsmFrontend, materialize_draw_module as materialize_textusm_draw_module,
    parse_and_render_svg as parse_and_render_textusm_svg, parse_textusm_to_module,
    register_textusm_frontend, render_diagram_module_svg as render_textusm_module_svg,
    render_preview_svg as render_textusm_preview_svg,
};
