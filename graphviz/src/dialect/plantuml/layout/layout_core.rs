//! Shared migration-shim helpers for PlantUML family layout modules.

use crate::dialect::scene::{DialectScene, PlacedScene, SceneLayoutError};
use crate::dialect_profile::DialectProfile;
use crate::gvc::Engine;
use crate::layout_algorithm::GraphvizAlgorithm;
use drawing_ir::layout_engine::{layout_diagram_module, layout_diagram_module_verified};
use drawing_ir::{LayoutEngineOptions, LayoutResult, Module, VerifiedModule};

pub(super) fn empty_layout(scene: &DialectScene) -> Result<PlacedScene, SceneLayoutError> {
    let placed = PlacedScene::new(scene.clone(), LayoutResult::default());
    placed.validate_finite()?;
    Ok(placed)
}

pub(super) fn shim_layout(
    scene: &DialectScene,
    engine: Engine,
) -> Result<PlacedScene, SceneLayoutError> {
    let source = scene.source.as_ref().ok_or_else(|| {
        SceneLayoutError::InvalidGeometry("PlantUML migration shim needs source module".into())
    })?;
    let layout = layout_module_with_plantuml_core(source, engine)?;
    Ok(PlacedScene::new(scene.clone(), layout))
}

fn layout_module_with_plantuml_core(
    module: &Module,
    engine: Engine,
) -> Result<LayoutResult, SceneLayoutError> {
    let driver = GraphvizAlgorithm::new(engine);
    let options = crate::dialect::profile_layout_options(
        module,
        DialectProfile::PlantUml,
        &LayoutEngineOptions::default(),
    );
    let layout_input = crate::dialect::layout_input_module(module, DialectProfile::PlantUml);
    let output = match layout_input.as_ref() {
        Some(input) => layout_diagram_module(&driver, input, &options, None)
            .map_err(|error| SceneLayoutError::InvalidGeometry(error.to_string()))?,
        None => {
            let verified = VerifiedModule::verify_ref(module).map_err(|errors| {
                SceneLayoutError::InvalidGeometry(
                    errors
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join("; "),
                )
            })?;
            layout_diagram_module_verified(&driver, &verified, &options, None)
                .map_err(|error| SceneLayoutError::InvalidGeometry(error.to_string()))?
        }
    };
    Ok(output.result)
}
