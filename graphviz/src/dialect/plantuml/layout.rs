//! PlantUML family layout plugins (T-154 migration, first slice).

use crate::dialect::scene::{
    DiagramFamily, DialectLayout, DialectScene, PlacedScene, SceneLayoutError,
};
use crate::dialect_profile::DialectProfile;
use crate::gvc::Engine;
use crate::layout_algorithm::GraphvizAlgorithm;
use drawing_ir::layout_engine::{layout_diagram_module, layout_diagram_module_verified};
use drawing_ir::{LayoutEngineOptions, LayoutResult, Module, VerifiedModule};

#[derive(Clone, Copy, Debug)]
pub enum PlantUmlLayoutFamily {
    Activity,
    Sequence,
    Class,
    State,
    Component,
    Er,
    Chart,
    Graph,
}

impl PlantUmlLayoutFamily {
    fn engine(self) -> Engine {
        match self {
            Self::Sequence => Engine::parse("sequence"),
            _ => Engine::parse("dot"),
        }
        .or_else(|| Engine::parse("dagre"))
        .unwrap_or(Engine::Nop2)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PlantUmlFamilyLayout {
    family: PlantUmlLayoutFamily,
}

impl PlantUmlFamilyLayout {
    pub fn for_family(family: DiagramFamily) -> Self {
        let family = match family {
            DiagramFamily::Activity => PlantUmlLayoutFamily::Activity,
            DiagramFamily::Sequence => PlantUmlLayoutFamily::Sequence,
            DiagramFamily::Class => PlantUmlLayoutFamily::Class,
            DiagramFamily::State => PlantUmlLayoutFamily::State,
            DiagramFamily::Component => PlantUmlLayoutFamily::Component,
            DiagramFamily::Er => PlantUmlLayoutFamily::Er,
            DiagramFamily::Chart => PlantUmlLayoutFamily::Chart,
            _ => PlantUmlLayoutFamily::Graph,
        };
        Self { family }
    }

    pub fn engine(self) -> Engine {
        self.family.engine()
    }
}

impl DialectLayout for PlantUmlFamilyLayout {
    fn family(&self) -> DiagramFamily {
        match self.family {
            PlantUmlLayoutFamily::Activity => DiagramFamily::Activity,
            PlantUmlLayoutFamily::Sequence => DiagramFamily::Sequence,
            PlantUmlLayoutFamily::Class => DiagramFamily::Class,
            PlantUmlLayoutFamily::State => DiagramFamily::State,
            PlantUmlLayoutFamily::Component => DiagramFamily::Component,
            PlantUmlLayoutFamily::Er => DiagramFamily::Er,
            PlantUmlLayoutFamily::Chart => DiagramFamily::Chart,
            PlantUmlLayoutFamily::Graph => DiagramFamily::Graph,
        }
    }

    fn layout(&self, scene: &DialectScene) -> Result<PlacedScene, SceneLayoutError> {
        let source = scene.source.as_ref().ok_or_else(|| {
            SceneLayoutError::InvalidGeometry("PlantUML migration shim needs source module".into())
        })?;
        let layout = layout_module_with_plantuml_core(source)?;
        Ok(PlacedScene::new(scene.clone(), layout))
    }
}

fn layout_module_with_plantuml_core(module: &Module) -> Result<LayoutResult, SceneLayoutError> {
    let engine = crate::ir_lowering::layout_engine_for_module(module, DialectProfile::PlantUml)
        .ok_or_else(|| {
            SceneLayoutError::InvalidGeometry("no PlantUML layout engine compiled".into())
        })?;
    let driver = GraphvizAlgorithm::new(engine);
    let options = crate::ir_lowering::profile_layout_options(
        module,
        DialectProfile::PlantUml,
        &LayoutEngineOptions::default(),
    );
    let layout_input = crate::ir_lowering::layout_input_module(module, DialectProfile::PlantUml);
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
