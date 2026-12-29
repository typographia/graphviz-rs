//! PlantUML Component family layout module (dot migration shim).

use super::layout_core::shim_layout_component;
use crate::dialect::scene::{
    DiagramFamily, DialectScene, PlacedScene, SceneCapability, SceneLayoutError,
};
use crate::gvc::Engine;

pub(super) const CAPABILITY: SceneCapability = SceneCapability {
    dialect: "plantuml",
    family: DiagramFamily::Component,
    layout_plugin: "PlantUmlFamilyLayout::component (dot)",
    layout_status: "migration_shim",
    layout_invariant: "component/object/usecase boundary geometry",
    style_resolver: "DialectStyleResolver -> SceneStyle",
    emitter: "render_plantuml_scene_plugin_svg -> shared DrawIR/SVG",
};

pub(super) fn engine() -> Engine {
    Engine::parse("dot")
        .or_else(|| Engine::parse("dagre"))
        .unwrap_or(Engine::Nop2)
}

pub(super) fn layout(scene: &DialectScene) -> Result<PlacedScene, SceneLayoutError> {
    shim_layout_component(scene, engine())
}
