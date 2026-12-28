//! Mermaid Class family layout module (dagre migration shim).

use super::layout_core::shim_layout;
use crate::dialect::scene::{
    DiagramFamily, DialectScene, PlacedScene, SceneCapability, SceneLayoutError,
};
use crate::gvc::Engine;

pub(super) const CAPABILITY: SceneCapability = SceneCapability {
    dialect: "mermaid",
    family: DiagramFamily::Class,
    layout_plugin: "MermaidFamilyLayout::class (dagre)",
    layout_status: "migration_shim",
    layout_invariant: "classifier nodes with compartment geometry",
    style_resolver: "DialectStyleResolver -> SceneStyle",
    emitter: "render_mermaid_scene_plugin_svg -> shared DrawIR/SVG",
};

pub(super) fn engine() -> Engine {
    Engine::parse("dagre")
        .or_else(|| Engine::parse("dot"))
        .unwrap_or(Engine::Nop2)
}

pub(super) fn layout(scene: &DialectScene) -> Result<PlacedScene, SceneLayoutError> {
    shim_layout(scene, engine())
}
