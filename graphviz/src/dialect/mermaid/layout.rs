//! Mermaid family layout plugins (T-153 migration, first slice).
//!
//! The plugin owns family/engine selection and the scene→layout boundary.  It
//! currently preserves the existing shared layout core through a source-module
//! migration shim, so Mermaid bytes/pixel baselines stay unchanged.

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
        dialect: "mermaid",
        family: DiagramFamily::Flowchart,
        layout_plugin: "MermaidFamilyLayout::flowchart (dagre)",
        layout_status: "migration_shim",
        layout_invariant: "finite flowchart scene with ranked nodes and routed edges",
        style_resolver: "DialectStyleResolver -> SceneStyle",
        emitter: "render_mermaid_scene_plugin_svg -> shared DrawIR/SVG",
    },
    SceneCapability {
        dialect: "mermaid",
        family: DiagramFamily::Graph,
        layout_plugin: "MermaidFamilyLayout::graph (dagre fallback)",
        layout_status: "migration_shim",
        layout_invariant: "finite generic graph scene fallback",
        style_resolver: "DialectStyleResolver -> SceneStyle",
        emitter: "render_mermaid_scene_plugin_svg -> shared DrawIR/SVG",
    },
    SceneCapability {
        dialect: "mermaid",
        family: DiagramFamily::Sequence,
        layout_plugin: "MermaidFamilyLayout::sequence (sequence)",
        layout_status: "migration_shim",
        layout_invariant: "actor/lifeline/message/note slots on finite canvas",
        style_resolver: "DialectStyleResolver -> SceneStyle",
        emitter: "render_mermaid_scene_plugin_svg -> shared DrawIR/SVG",
    },
    SceneCapability {
        dialect: "mermaid",
        family: DiagramFamily::Class,
        layout_plugin: "MermaidFamilyLayout::class (dagre)",
        layout_status: "migration_shim",
        layout_invariant: "classifier nodes with compartment geometry",
        style_resolver: "DialectStyleResolver -> SceneStyle",
        emitter: "render_mermaid_scene_plugin_svg -> shared DrawIR/SVG",
    },
    SceneCapability {
        dialect: "mermaid",
        family: DiagramFamily::State,
        layout_plugin: "MermaidFamilyLayout::state (dagre)",
        layout_status: "migration_shim",
        layout_invariant: "state nodes with transition routing",
        style_resolver: "DialectStyleResolver -> SceneStyle",
        emitter: "render_mermaid_scene_plugin_svg -> shared DrawIR/SVG",
    },
    SceneCapability {
        dialect: "mermaid",
        family: DiagramFamily::Er,
        layout_plugin: "MermaidFamilyLayout::er (dagre)",
        layout_status: "migration_shim",
        layout_invariant: "entity nodes with cardinality-labeled relations",
        style_resolver: "DialectStyleResolver -> SceneStyle",
        emitter: "render_mermaid_scene_plugin_svg -> shared DrawIR/SVG",
    },
    SceneCapability {
        dialect: "mermaid",
        family: DiagramFamily::Mindmap,
        layout_plugin: "MermaidFamilyLayout::mindmap (tree)",
        layout_status: "migration_shim",
        layout_invariant: "tree node placement with finite branch bounds",
        style_resolver: "DialectStyleResolver -> SceneStyle",
        emitter: "render_mermaid_scene_plugin_svg -> shared DrawIR/SVG",
    },
    SceneCapability {
        dialect: "mermaid",
        family: DiagramFamily::Architecture,
        layout_plugin: "MermaidFamilyLayout::architecture (dagre)",
        layout_status: "migration_shim",
        layout_invariant: "service/group nodes with attachment routing",
        style_resolver: "DialectStyleResolver -> SceneStyle",
        emitter: "render_mermaid_scene_plugin_svg -> shared DrawIR/SVG",
    },
    SceneCapability {
        dialect: "mermaid",
        family: DiagramFamily::Requirement,
        layout_plugin: "MermaidFamilyLayout::requirement (dagre)",
        layout_status: "migration_shim",
        layout_invariant: "requirement/risk nodes with traceability edges",
        style_resolver: "DialectStyleResolver -> SceneStyle",
        emitter: "render_mermaid_scene_plugin_svg -> shared DrawIR/SVG",
    },
    SceneCapability {
        dialect: "mermaid",
        family: DiagramFamily::Chart,
        layout_plugin: "MermaidFamilyLayout::chart (dagre fallback)",
        layout_status: "migration_shim",
        layout_invariant: "chart scene with finite emitted primitives",
        style_resolver: "DialectStyleResolver -> SceneStyle",
        emitter: "render_mermaid_scene_plugin_svg -> shared DrawIR/SVG",
    },
];

#[derive(Clone, Copy, Debug)]
pub enum MermaidLayoutFamily {
    Flowchart,
    Sequence,
    Class,
    State,
    Er,
    Mindmap,
    Architecture,
    Requirement,
    Chart,
    Graph,
}

impl MermaidLayoutFamily {
    fn engine(self) -> Engine {
        match self {
            Self::Sequence => Engine::parse("sequence"),
            Self::Mindmap => Engine::parse("tree"),
            _ => Engine::parse("dagre"),
        }
        .or_else(|| Engine::parse("dot"))
        .unwrap_or(Engine::Nop2)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct MermaidFamilyLayout {
    family: MermaidLayoutFamily,
}

impl MermaidFamilyLayout {
    pub fn for_family(family: DiagramFamily) -> Self {
        let family = match family {
            DiagramFamily::Flowchart => MermaidLayoutFamily::Flowchart,
            DiagramFamily::Sequence => MermaidLayoutFamily::Sequence,
            DiagramFamily::Class => MermaidLayoutFamily::Class,
            DiagramFamily::State => MermaidLayoutFamily::State,
            DiagramFamily::Er => MermaidLayoutFamily::Er,
            DiagramFamily::Mindmap => MermaidLayoutFamily::Mindmap,
            DiagramFamily::Architecture => MermaidLayoutFamily::Architecture,
            DiagramFamily::Requirement => MermaidLayoutFamily::Requirement,
            DiagramFamily::Chart => MermaidLayoutFamily::Chart,
            _ => MermaidLayoutFamily::Graph,
        };
        Self { family }
    }

    pub fn engine(self) -> Engine {
        self.family.engine()
    }

    pub fn layout_family(self) -> MermaidLayoutFamily {
        self.family
    }
}

impl DialectLayout for MermaidFamilyLayout {
    fn family(&self) -> DiagramFamily {
        match self.family {
            MermaidLayoutFamily::Flowchart => DiagramFamily::Flowchart,
            MermaidLayoutFamily::Graph => DiagramFamily::Graph,
            MermaidLayoutFamily::Sequence => DiagramFamily::Sequence,
            MermaidLayoutFamily::Class => DiagramFamily::Class,
            MermaidLayoutFamily::State => DiagramFamily::State,
            MermaidLayoutFamily::Er => DiagramFamily::Er,
            MermaidLayoutFamily::Mindmap => DiagramFamily::Mindmap,
            MermaidLayoutFamily::Architecture => DiagramFamily::Architecture,
            MermaidLayoutFamily::Requirement => DiagramFamily::Requirement,
            MermaidLayoutFamily::Chart => DiagramFamily::Chart,
        }
    }

    fn layout(&self, scene: &DialectScene) -> Result<PlacedScene, SceneLayoutError> {
        let source = scene.source.as_ref().ok_or_else(|| {
            SceneLayoutError::InvalidGeometry("Mermaid migration shim needs source module".into())
        })?;
        let layout = layout_module_with_mermaid_core(source)?;
        Ok(PlacedScene::new(scene.clone(), layout))
    }
}

fn layout_module_with_mermaid_core(module: &Module) -> Result<LayoutResult, SceneLayoutError> {
    let engine = crate::ir_lowering::layout_engine_for_module(module, DialectProfile::Mermaid)
        .ok_or_else(|| {
            SceneLayoutError::InvalidGeometry("no Mermaid layout engine compiled".into())
        })?;
    let driver = GraphvizAlgorithm::new(engine);
    let options = mermaid_layout_options(module);
    let layout_input = crate::ir_lowering::layout_input_module(module, DialectProfile::Mermaid);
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

fn mermaid_layout_options(module: &Module) -> LayoutEngineOptions {
    let mut options = LayoutEngineOptions::default();
    options.nodesep = 50.0;
    options.edgesep = 20.0;
    options.ranksep = 50.0;
    if let Some(rankdir) = crate::ir_lowering::mermaid_root_rankdir(module) {
        options.rankdir = rankdir;
    }
    options
}
