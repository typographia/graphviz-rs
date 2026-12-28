//! PlantUML Chart family layout module (dot migration shim).

use super::layout_core::shim_layout;
use crate::dialect::scene::{
    DiagramFamily, DialectScene, PlacedScene, SceneCapability, SceneLayoutError,
};
use crate::gvc::Engine;

pub(super) const CAPABILITY: SceneCapability = SceneCapability {
    dialect: "plantuml",
    family: DiagramFamily::Chart,
    layout_plugin: "PlantUmlFamilyLayout::chart (dot)",
    layout_status: "migration_shim",
    layout_invariant: "chart/diagram-kind scene with finite primitives",
    style_resolver: "DialectStyleResolver -> SceneStyle",
    emitter: "render_plantuml_scene_plugin_svg -> shared DrawIR/SVG",
};

pub(super) fn engine() -> Engine {
    Engine::parse("dot")
        .or_else(|| Engine::parse("dagre"))
        .unwrap_or(Engine::Nop2)
}

pub(super) fn layout(scene: &DialectScene) -> Result<PlacedScene, SceneLayoutError> {
    shim_layout(scene, engine())
}
