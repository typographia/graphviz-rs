//! PlantUML family layout plugins (T-154 migration, first slice).

use crate::dialect::scene::{
    DiagramFamily, DialectLayout, DialectScene, PlacedScene, SceneCapability, SceneLayoutError,
};
use crate::dialect_profile::DialectProfile;
use crate::gvc::Engine;
use crate::layout_algorithm::GraphvizAlgorithm;
use drawing_ir::layout_engine::{layout_diagram_module, layout_diagram_module_verified};
use drawing_ir::{LayoutEngineOptions, LayoutResult, Module, VerifiedModule};

pub const CAPABILITIES: &[SceneCapability] = &[
    SceneCapability {
        dialect: "plantuml",
        family: DiagramFamily::Activity,
        layout_plugin: "PlantUmlFamilyLayout::activity (native activity materializer)",
        layout_status: "native",
        layout_invariant: "sequential action/fork/partition lanes on finite canvas",
        style_resolver: "DialectStyleResolver -> SceneStyle",
        emitter: "render_plantuml_scene_plugin_svg -> shared DrawIR/SVG",
    },
    SceneCapability {
        dialect: "plantuml",
        family: DiagramFamily::Sequence,
        layout_plugin: "PlantUmlFamilyLayout::sequence (native sequence materializer)",
        layout_status: "native",
        layout_invariant: "participant/lifeline/message/note slots on finite canvas",
        style_resolver: "DialectStyleResolver -> SceneStyle",
        emitter: "render_plantuml_scene_plugin_svg -> shared DrawIR/SVG",
    },
    SceneCapability {
        dialect: "plantuml",
        family: DiagramFamily::Class,
        layout_plugin: "PlantUmlFamilyLayout::class (dot)",
        layout_status: "migration_shim",
        layout_invariant: "classifier compartments and relation routing",
        style_resolver: "DialectStyleResolver -> SceneStyle",
        emitter: "render_plantuml_scene_plugin_svg -> shared DrawIR/SVG",
    },
    SceneCapability {
        dialect: "plantuml",
        family: DiagramFamily::State,
        layout_plugin: "PlantUmlFamilyLayout::state (dot)",
        layout_status: "migration_shim",
        layout_invariant: "state nodes and transition routing",
        style_resolver: "DialectStyleResolver -> SceneStyle",
        emitter: "render_plantuml_scene_plugin_svg -> shared DrawIR/SVG",
    },
    SceneCapability {
        dialect: "plantuml",
        family: DiagramFamily::Component,
        layout_plugin: "PlantUmlFamilyLayout::component (dot)",
        layout_status: "migration_shim",
        layout_invariant: "component/object/usecase boundary geometry",
        style_resolver: "DialectStyleResolver -> SceneStyle",
        emitter: "render_plantuml_scene_plugin_svg -> shared DrawIR/SVG",
    },
    SceneCapability {
        dialect: "plantuml",
        family: DiagramFamily::Er,
        layout_plugin: "PlantUmlFamilyLayout::er (dot)",
        layout_status: "migration_shim",
        layout_invariant: "entity nodes with cardinality-labeled relations",
        style_resolver: "DialectStyleResolver -> SceneStyle",
        emitter: "render_plantuml_scene_plugin_svg -> shared DrawIR/SVG",
    },
    SceneCapability {
        dialect: "plantuml",
        family: DiagramFamily::Chart,
        layout_plugin: "PlantUmlFamilyLayout::chart (dot)",
        layout_status: "migration_shim",
        layout_invariant: "chart/diagram-kind scene with finite primitives",
        style_resolver: "DialectStyleResolver -> SceneStyle",
        emitter: "render_plantuml_scene_plugin_svg -> shared DrawIR/SVG",
    },
    SceneCapability {
        dialect: "plantuml",
        family: DiagramFamily::Graph,
        layout_plugin: "PlantUmlFamilyLayout::graph (dot)",
        layout_status: "migration_shim",
        layout_invariant: "generic graph fallback with finite geometry",
        style_resolver: "DialectStyleResolver -> SceneStyle",
        emitter: "render_plantuml_scene_plugin_svg -> shared DrawIR/SVG",
    },
];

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
        if matches!(
            self.family,
            PlantUmlLayoutFamily::Activity | PlantUmlLayoutFamily::Sequence
        ) {
            let placed = PlacedScene::new(scene.clone(), LayoutResult::default());
            placed.validate_finite()?;
            return Ok(placed);
        }
        let source = scene.source.as_ref().ok_or_else(|| {
            SceneLayoutError::InvalidGeometry("PlantUML migration shim needs source module".into())
        })?;
        let layout = layout_module_with_plantuml_core(source, self.engine())?;
        Ok(PlacedScene::new(scene.clone(), layout))
    }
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
