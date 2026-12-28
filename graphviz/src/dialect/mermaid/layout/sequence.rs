//! Mermaid Sequence family layout module (dagre migration shim).

use super::layout_core::shim_layout;
use crate::dialect::scene::{
    DiagramFamily, DialectScene, PlacedScene, SceneCapability, SceneLayoutError,
};
use crate::gvc::Engine;

pub(super) const CAPABILITY: SceneCapability = SceneCapability {
    dialect: "mermaid",
    family: DiagramFamily::Sequence,
    layout_plugin: "MermaidFamilyLayout::sequence (native sequence materializer)",
    layout_status: "native",
    layout_invariant: "actor/lifeline/message/note slots self-laid on finite canvas",
    style_resolver: "DialectStyleResolver -> SceneStyle",
    emitter: "render_mermaid_scene_plugin_svg -> shared DrawIR/SVG",
};

pub(super) fn engine() -> Engine {
    Engine::parse("sequence")
        .or_else(|| Engine::parse("dot"))
        .unwrap_or(Engine::Nop2)
}

pub(super) fn layout(scene: &DialectScene) -> Result<PlacedScene, SceneLayoutError> {
    shim_layout(scene, engine())
}
