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

use drawing_ir::{FrontendError, Module};

/// Canonical ids of the external frontends compiled into this build, sorted.
pub fn compiled_external_frontend_ids() -> Vec<&'static str> {
    let mut ids: Vec<&'static str> = Vec::new();
    #[cfg(feature = "text-d2")]
    ids.extend(std::iter::once(d2::FRONTEND_ID));
    #[cfg(feature = "text-mermaid")]
    ids.extend(std::iter::once(mermaid::FRONTEND_ID));
    #[cfg(feature = "text-paperdraw")]
    ids.extend(std::iter::once(paperdraw::FRONTEND_ID));
    #[cfg(feature = "text-penrose")]
    ids.extend(std::iter::once(penrose::FRONTEND_ID));
    #[cfg(feature = "text-plantuml")]
    ids.extend(std::iter::once(plantuml::FRONTEND_ID));
    #[cfg(feature = "text-textusm")]
    ids.extend(std::iter::once(textusm::FRONTEND_ID));
    ids.sort_unstable();
    ids
}

fn apply_inline_svg(svg: String, inline_svg: bool) -> String {
    if inline_svg
        && let Some(rest) = svg.strip_prefix("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n")
    {
        return rest.to_string();
    }
    svg
}

/// Render a parsed, verified external-frontend `Module` to SVG through that
/// frontend's shared DrawIR materializer/renderer.
///
/// Returns `None` when `frontend_id` is not a compiled external frontend so
/// the facade can fall back to the generic `draw.*` module renderer for
/// caller-provided (custom registry) frontends.
pub fn render_module_svg(
    frontend_id: &str,
    module: &Module,
    inline_svg: bool,
) -> Option<Result<String, FrontendError>> {
    let rendered = match frontend_id {
        #[cfg(feature = "text-d2")]
        "d2" => d2::render_diagram_module_svg(module),
        #[cfg(feature = "text-mermaid")]
        "mermaid" => mermaid::render_preview_svg(module),
        #[cfg(feature = "text-paperdraw")]
        "paperdraw" => paperdraw::render_paperdraw_svg(module),
        #[cfg(feature = "text-penrose")]
        "penrose" => penrose::render_penrose_module_svg(module),
        #[cfg(feature = "text-plantuml")]
        "plantuml" => plantuml::render_diagram_module_svg(module),
        #[cfg(feature = "text-textusm")]
        "textusm" => textusm::render_preview_svg(module),
        _ => return None,
    };
    Some(rendered.map(|svg| apply_inline_svg(svg, inline_svg)))
}
