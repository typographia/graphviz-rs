//! Optional text2ir frontends (opt-in Cargo features; never in default/full).
//!
//! Each frontend implements `drawing_ir::TextFrontend` and produces verified
//! Drawing IR.  Features stay opt-in so default Graphviz/wasm builds and
//! engine lists remain byte-identical to the reference baseline.
//!
//! The built-in facade dispatch lives in [`BUILTIN_FRONTENDS`]: one entry per
//! compiled frontend with its canonical id, aliases, dialect, constructor and
//! render route.  Registration and SVG rendering walk this table instead of
//! matching on frontend names.

pub(crate) mod common;
mod json;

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

use crate::ir_frontend::DotFrontend;
use drawing_ir::{FrontendError, FrontendRegistry, Module, TextFrontend, VerifiedModule};

/// How the facade renders a built-in frontend's verified module.
#[derive(Clone, Copy)]
pub enum BuiltinRender {
    /// DOT's rich-parity IR pipeline (layout + byte-compatible SVG), with the
    /// `dot`-specific options carried by the facade.
    RichParityDot,
    /// Parse/verify through the registry, then render the module through the
    /// frontend's shared DrawIR/SVG materializer.  `legacy` accepts a plain
    /// module reference (verifying at the boundary); `verified` consumes a
    /// verified-module token without repeating the verifier.
    ModuleSvg {
        legacy: fn(&Module) -> Result<String, FrontendError>,
        verified: fn(&VerifiedModule<'_>) -> Result<String, FrontendError>,
    },
}

/// A compiled built-in text2ir frontend.
pub struct BuiltinFrontend {
    /// Canonical frontend id (also the registry key).
    pub id: &'static str,
    /// Additional fence/spelling aliases.
    pub aliases: &'static [&'static str],
    /// Target Drawing IR dialect family.
    pub dialect: &'static str,
    /// Constructor for the [`TextFrontend`] registered in the facade registry.
    pub make: fn() -> Box<dyn TextFrontend>,
    /// Render route used after the module is parsed and verified.
    pub render: BuiltinRender,
}

/// Table of every built-in frontend compiled into this build.
///
/// Feature-gated entries are present only when their Cargo feature is enabled;
/// registration, canonical-id listing and SVG dispatch all derive from this
/// table, so a compiled-out feature is simply absent (and therefore reported
/// as unsupported by the facade's reserved-name table).
pub static BUILTIN_FRONTENDS: &[BuiltinFrontend] = &[
    BuiltinFrontend {
        id: crate::ir_frontend::FRONTEND_ID,
        aliases: crate::ir_frontend::FRONTEND_ALIASES,
        dialect: crate::ir_frontend::FRONTEND_DIALECT,
        make: || Box::new(DotFrontend),
        render: BuiltinRender::RichParityDot,
    },
    #[cfg(feature = "text-d2")]
    BuiltinFrontend {
        id: d2::FRONTEND_ID,
        aliases: d2::FRONTEND_ALIASES,
        dialect: d2::FRONTEND_DIALECT,
        make: || Box::new(d2::D2Frontend),
        render: BuiltinRender::ModuleSvg {
            legacy: d2::render_diagram_module_svg,
            verified: d2::render_diagram_module_svg_verified,
        },
    },
    #[cfg(feature = "text-mermaid")]
    BuiltinFrontend {
        id: mermaid::FRONTEND_ID,
        aliases: mermaid::FRONTEND_ALIASES,
        dialect: mermaid::FRONTEND_DIALECT,
        make: || Box::new(mermaid::MermaidFrontend),
        render: BuiltinRender::ModuleSvg {
            legacy: mermaid::render_preview_svg,
            verified: mermaid::render_preview_svg_verified,
        },
    },
    #[cfg(feature = "text-paperdraw")]
    BuiltinFrontend {
        id: paperdraw::FRONTEND_ID,
        aliases: paperdraw::FRONTEND_ALIASES,
        dialect: paperdraw::FRONTEND_DIALECT,
        make: || Box::new(paperdraw::PaperDrawFrontend),
        render: BuiltinRender::ModuleSvg {
            legacy: paperdraw::render_paperdraw_svg,
            verified: paperdraw::render_paperdraw_svg_verified,
        },
    },
    #[cfg(feature = "text-penrose")]
    BuiltinFrontend {
        id: penrose::FRONTEND_ID,
        aliases: penrose::FRONTEND_ALIASES,
        dialect: penrose::FRONTEND_DIALECT,
        make: || Box::new(penrose::PenroseFrontend),
        render: BuiltinRender::ModuleSvg {
            legacy: penrose::render_penrose_module_svg,
            verified: penrose::render_penrose_module_svg_verified,
        },
    },
    #[cfg(feature = "text-plantuml")]
    BuiltinFrontend {
        id: plantuml::FRONTEND_ID,
        aliases: plantuml::FRONTEND_ALIASES,
        dialect: plantuml::FRONTEND_DIALECT,
        make: || Box::new(plantuml::PlantUmlFrontend),
        render: BuiltinRender::ModuleSvg {
            legacy: plantuml::render_diagram_module_svg,
            verified: plantuml::render_diagram_module_svg_verified,
        },
    },
    #[cfg(feature = "text-textusm")]
    BuiltinFrontend {
        id: textusm::FRONTEND_ID,
        aliases: textusm::FRONTEND_ALIASES,
        dialect: textusm::FRONTEND_DIALECT,
        make: || Box::new(textusm::TextUsmFrontend),
        render: BuiltinRender::ModuleSvg {
            legacy: textusm::render_preview_svg,
            verified: textusm::render_preview_svg_verified,
        },
    },
];

/// Look up a compiled built-in frontend by its exact canonical id.
pub fn builtin_frontend(id: &str) -> Option<&'static BuiltinFrontend> {
    BUILTIN_FRONTENDS.iter().find(|entry| entry.id == id)
}

/// Register every built-in frontend in `registry`, in table order.
pub fn register_builtin_frontends(registry: &mut FrontendRegistry) -> Result<(), FrontendError> {
    for entry in BUILTIN_FRONTENDS {
        registry.register((entry.make)())?;
    }
    Ok(())
}

/// Canonical ids of the external frontends compiled into this build, sorted.
pub fn compiled_external_frontend_ids() -> Vec<&'static str> {
    let mut ids: Vec<&'static str> = BUILTIN_FRONTENDS
        .iter()
        .filter(|entry| matches!(entry.render, BuiltinRender::ModuleSvg { .. }))
        .map(|entry| entry.id)
        .collect();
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
/// caller-provided (custom registry) frontends.  DOT's rich-parity route is
/// encoded as [`BuiltinRender::RichParityDot`] and is handled by the facade.
pub fn render_module_svg(
    frontend_id: &str,
    module: &Module,
    inline_svg: bool,
) -> Option<Result<String, FrontendError>> {
    match builtin_frontend(frontend_id)?.render {
        BuiltinRender::ModuleSvg { legacy, .. } => {
            Some(legacy(module).map(|svg| apply_inline_svg(svg, inline_svg)))
        }
        BuiltinRender::RichParityDot => None,
    }
}

/// Render an already verified module through the compiled frontend's shared
/// DrawIR/SVG materializer without repeating boundary verification.
pub fn render_verified_module_svg(
    frontend_id: &str,
    module: &VerifiedModule<'_>,
    inline_svg: bool,
) -> Option<Result<String, FrontendError>> {
    match builtin_frontend(frontend_id)?.render {
        BuiltinRender::ModuleSvg { verified, .. } => {
            Some(verified(module).map(|svg| apply_inline_svg(svg, inline_svg)))
        }
        BuiltinRender::RichParityDot => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use drawing_ir::{FrontendOptions, Module};

    struct EmptyIdFrontend;

    impl TextFrontend for EmptyIdFrontend {
        fn id(&self) -> &'static str {
            ""
        }

        fn dialect(&self) -> &'static str {
            "diagram"
        }

        fn parse(
            &self,
            _source: &str,
            _options: &FrontendOptions,
        ) -> Result<Module, FrontendError> {
            unreachable!("empty-id frontend is never parsed")
        }
    }

    #[test]
    fn builtin_table_ids_aliases_and_dialects_resolve() {
        let mut registry = FrontendRegistry::new();
        register_builtin_frontends(&mut registry).expect("register builtins");

        for entry in BUILTIN_FRONTENDS {
            assert!(!entry.id.trim().is_empty());
            let frontend = (entry.make)();
            assert_eq!(frontend.id(), entry.id);
            assert_eq!(frontend.aliases(), entry.aliases);
            assert_eq!(frontend.dialect(), entry.dialect);

            assert_eq!(
                registry.resolve(entry.id).map(|f| f.id()),
                Some(entry.id),
                "canonical id {}",
                entry.id
            );
            for alias in entry.aliases {
                assert_eq!(
                    registry.resolve(alias).map(|f| f.id()),
                    Some(entry.id),
                    "alias {alias} of {}",
                    entry.id
                );
            }
        }

        let mut expected: Vec<&'static str> = BUILTIN_FRONTENDS.iter().map(|e| e.id).collect();
        expected.sort_unstable();
        assert_eq!(registry.canonical_ids(), expected);

        let mut external: Vec<&'static str> = BUILTIN_FRONTENDS
            .iter()
            .filter(|e| matches!(e.render, BuiltinRender::ModuleSvg { .. }))
            .map(|e| e.id)
            .collect();
        external.sort_unstable();
        assert_eq!(compiled_external_frontend_ids(), external);
    }

    #[test]
    fn registry_rejects_empty_and_duplicate_builtin_registration() {
        let mut registry = FrontendRegistry::new();
        let err = registry
            .register(Box::new(EmptyIdFrontend))
            .expect_err("empty id");
        assert!(err.message.contains("id must not be empty"), "{err}");

        for entry in BUILTIN_FRONTENDS {
            registry
                .register((entry.make)())
                .unwrap_or_else(|err| panic!("register {}: {err}", entry.id));
        }
        for entry in BUILTIN_FRONTENDS {
            let err = registry
                .register((entry.make)())
                .expect_err("duplicate builtin");
            assert!(err.message.contains("already registered"), "{err}");
        }
    }

    #[test]
    fn dot_is_the_only_rich_parity_route() {
        let rich: Vec<&str> = BUILTIN_FRONTENDS
            .iter()
            .filter(|e| matches!(e.render, BuiltinRender::RichParityDot))
            .map(|e| e.id)
            .collect();
        assert_eq!(rich, vec![crate::ir_frontend::FRONTEND_ID]);
        assert_eq!(builtin_frontend("dot").map(|e| e.id), Some("dot"));
    }
}
