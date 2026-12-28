//! Mermaid Chart family layout module (native materializer geometry).

use super::layout_core::empty_layout;
use crate::dialect::scene::{
    DiagramFamily, DialectScene, PlacedScene, SceneCapability, SceneLayoutError,
};
use crate::gvc::Engine;

pub(super) const CAPABILITY: SceneCapability = SceneCapability {
    dialect: "mermaid",
    family: DiagramFamily::Chart,
    layout_plugin: "MermaidFamilyLayout::chart (native chart materializer)",
    layout_status: "native",
    layout_invariant: "chart scene self-laid primitives without graph layout",
    style_resolver: "DialectStyleResolver -> SceneStyle",
    emitter: "render_mermaid_scene_plugin_svg -> shared DrawIR/SVG",
};

pub(super) fn engine() -> Engine {
    Engine::parse("dagre")
        .or_else(|| Engine::parse("dot"))
        .unwrap_or(Engine::Nop2)
}

pub(super) fn layout(scene: &DialectScene) -> Result<PlacedScene, SceneLayoutError> {
    empty_layout(scene)
}
