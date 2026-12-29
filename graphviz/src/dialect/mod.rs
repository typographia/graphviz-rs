//! Dialect scene/layout architecture (A-15).
//!
//! The current `diagram -> layout -> draw` lowering is being migrated to a
//! semantic scene layer plus per-family layout plugins.  `scene` is the
//! migration shim: it represents existing lowering inputs without changing
//! output bytes.

pub mod d2;
pub(crate) mod emit;
pub(crate) mod non_graph;
#[cfg(feature = "text-mermaid")]
pub mod mermaid;
#[cfg(feature = "text-plantuml")]
pub mod plantuml;
pub mod scene;
pub mod style;

use crate::dialect_profile::DialectProfile;
use crate::dialect_profile::DialectTextMetrics;
use crate::dialect_profile::DialectTheme;
use crate::gvc::Engine;
use drawing_ir::{Attr, LayoutEngineOptions, LayoutResult, Module, Operation};

fn sanitize_attr(attr: &Attr) -> (Attr, bool) {
    match attr {
        Attr::Str(value) => {
            if value.chars().all(|ch| ch as u32 <= 0xFF) {
                (attr.clone(), false)
            } else {
                let sanitized: String = value
                    .chars()
                    .map(|ch| if ch as u32 <= 0xFF { ch } else { '?' })
                    .collect();
                (Attr::Str(sanitized), true)
            }
        }
        Attr::Array(items) => {
            let mut changed = false;
            let out = items
                .iter()
                .map(|item| {
                    let (value, did) = sanitize_attr(item);
                    changed |= did;
                    value
                })
                .collect();
            (Attr::Array(out), changed)
        }
        Attr::Dict(map) => {
            let mut changed = false;
            let out = map
                .iter()
                .map(|(key, value)| {
                    let (value, did) = sanitize_attr(value);
                    changed |= did;
                    (key.clone(), value)
                })
                .collect();
            (Attr::Dict(out), changed)
        }
        other => (other.clone(), false),
    }
}

pub(crate) fn dialect_non_graph_content(
    profile: DialectProfile,
    ops: &[&Operation],
    metrics: &drawing_ir::text_metrics::MemoizedMetrics<DialectTextMetrics>,
    builder: &mut crate::frontends::common::DrawBuilder,
) -> Option<crate::dialect::emit::ContentLayout> {
    #[cfg(feature = "text-mermaid")]
    if let Some(layout) =
        crate::dialect::mermaid::materialize_non_graph_chart(profile, ops, builder)
    {
        return Some(layout);
    }
    #[cfg(feature = "text-plantuml")]
    if let Some(layout) =
        crate::dialect::plantuml::profile::materialize_non_graph_content(
            profile, ops, metrics, builder,
        )
    {
        return Some(layout);
    }
    let _ = (profile, ops, metrics, builder);
    None
}

pub(crate) fn dialect_text_profile_content(
    profile: DialectProfile,
    op: &Operation,
    builder: &mut crate::frontends::common::DrawBuilder,
) -> Option<(f64, f64)> {
    #[cfg(feature = "text-plantuml")]
    if let Some(size) =
        crate::dialect::plantuml::profile::materialize_text_profile_content(profile, op, builder)
    {
        return Some(size);
    }
    let _ = (profile, op, builder);
    None
}

pub(crate) fn dialect_skips_non_graph_text(profile: DialectProfile, op_name: &str) -> bool {
    crate::dialect::d2::render::d2_skips_non_graph_text(profile, op_name)
}

pub(crate) fn sanitize_ops(ops: &[Operation]) -> (Vec<Operation>, bool) {
    let mut changed = false;
    let out = ops
        .iter()
        .map(|op| {
            let mut next = op.clone();
            let mut op_changed = false;
            next.attrs = next
                .attrs
                .iter()
                .map(|(key, value)| {
                    let (value, did) = sanitize_attr(value);
                    op_changed |= did;
                    (key.clone(), value)
                })
                .collect();
            changed |= op_changed;
            next.regions = next
                .regions
                .iter()
                .map(|region| {
                    let (ops, did) = sanitize_ops(&region.ops);
                    changed |= did;
                    drawing_ir::Region { ops }
                })
                .collect();
            next
        })
        .collect();
    (out, changed)
}

pub fn profile_for_module(module: &Module) -> DialectProfile {
    let Some(document) = module.ops.iter().find(|op| op.name == "diagram.document") else {
        return DialectProfile::Graphviz;
    };
    let id = crate::dialect::emit::attr_str_opt(document, "source_frontend")
        .or_else(|| crate::dialect::emit::attr_str_opt(document, "kind"))
        .unwrap_or("");
    DialectProfile::for_frontend(id)
}

pub(crate) fn layout_input_module(module: &Module, profile: DialectProfile) -> Option<Module> {
    if profile == DialectProfile::D2 {
        return d2::render::layout_input_module(module);
    }
    #[cfg(feature = "text-plantuml")]
    if profile == DialectProfile::PlantUml {
        return plantuml::profile::layout_input_module(module);
    }
    let (ops, changed) = sanitize_ops(&module.ops);
    changed.then(|| Module::new(ops))
}

pub(crate) fn profile_layout_options(
    module: &Module,
    profile: DialectProfile,
    base: &LayoutEngineOptions,
) -> LayoutEngineOptions {
    match profile {
        DialectProfile::D2 => d2::render::layout_options(module, base),
        #[cfg(feature = "text-mermaid")]
        DialectProfile::Mermaid => mermaid::layout_options(module, base),
        #[cfg(feature = "text-plantuml")]
        DialectProfile::PlantUml => plantuml::layout_options(base),
        _ => base.clone(),
    }
}

pub fn layout_engine_for_module(module: &Module, profile: DialectProfile) -> Option<Engine> {
    if profile == DialectProfile::D2 {
        if d2::render::d2_root_is_sequence(module)
            && let Some(engine) = Engine::parse("sequence")
        {
            return Some(engine);
        }
        if !d2::render::d2_root_grid_props(module).is_empty()
            && let Some(engine) = Engine::parse("grid")
        {
            return Some(engine);
        }
    }
    crate::ir_lowering::layout_engine_for(profile)
}

pub(crate) fn layout_flip(profile: DialectProfile, layout: &LayoutResult) -> Option<f64> {
    if profile == DialectProfile::D2 {
        d2::render::layout_flip(layout)
    } else {
        None
    }
}

pub(crate) fn adjust_layout(
    module: &Module,
    profile: DialectProfile,
    result: &mut LayoutResult,
    flip_height: Option<f64>,
) {
    if profile == DialectProfile::D2 {
        d2::render::adjust_layout(module, result, flip_height);
    }
}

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
pub(crate) fn node_text_style<'a>(
    profile: DialectProfile,
    op: Option<&'a Operation>,
    shape: &str,
    level: u32,
    theme: &'a DialectTheme,
    d2_palette: &'a crate::dialect::d2::render::D2Palette,
) -> (f64, &'a str, bool, bool, std::borrow::Cow<'a, str>) {
    if profile == DialectProfile::D2 {
        return crate::dialect::d2::render::d2_node_text_props(
            op,
            shape,
            level,
            theme.font_family,
            theme.font_size,
            d2_palette.n1.as_str(),
            d2_palette,
        );
    }
    let style_font_size = op.and_then(|op| crate::dialect::emit::style_f64(op, "font-size"));
    let size = style_font_size
        .filter(|v| *v > 0.0)
        .unwrap_or(theme.font_size);
    let style_family = op
        .and_then(|op| crate::dialect::emit::style_str(op, "font-family"))
        .or_else(|| {
            op.and_then(|op| crate::dialect::emit::style_str(op, "font")).and_then(|f| {
                if f.eq_ignore_ascii_case("mono") {
                    Some("Source Code Pro")
                } else {
                    None
                }
            })
        });
    let family = style_family.unwrap_or(theme.font_family);
    let bold = op.map_or(theme.text_bold, |op| {
        crate::dialect::emit::style_bold(op, theme.text_bold)
    });
    let italic = op.is_some_and(|op| {
        matches!(crate::dialect::emit::op_style(op, "italic"), Some(Attr::Str(v)) if v.eq_ignore_ascii_case("true"))
    });
    let color = op
        .and_then(|op| {
            crate::dialect::emit::style_color_cow(op, "font-color")
                .or_else(|| crate::dialect::emit::style_color_cow(op, "color"))
        })
        .unwrap_or(std::borrow::Cow::Borrowed(theme.text_color));
    (size, family, bold, italic, color)
}

