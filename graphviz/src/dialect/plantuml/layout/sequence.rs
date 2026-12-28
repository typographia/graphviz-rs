//! PlantUML Sequence family layout module (native materializer geometry).

use super::layout_core::empty_layout;
use crate::dialect::scene::{
    DiagramFamily, DialectScene, PlacedScene, SceneCapability, SceneLayoutError,
};
use crate::gvc::Engine;

pub(super) const CAPABILITY: SceneCapability = SceneCapability {
    dialect: "plantuml",
    family: DiagramFamily::Sequence,
    layout_plugin: "PlantUmlFamilyLayout::sequence (native sequence materializer)",
    layout_status: "native",
    layout_invariant: "participant/lifeline/message/note slots on finite canvas",
    style_resolver: "DialectStyleResolver -> SceneStyle",
    emitter: "render_plantuml_scene_plugin_svg -> shared DrawIR/SVG",
};

pub(super) fn engine() -> Engine {
    Engine::parse("sequence")
        .or_else(|| Engine::parse("dot"))
        .unwrap_or(Engine::Nop2)
}

pub(super) fn layout(scene: &DialectScene) -> Result<PlacedScene, SceneLayoutError> {
    empty_layout(scene)
}
