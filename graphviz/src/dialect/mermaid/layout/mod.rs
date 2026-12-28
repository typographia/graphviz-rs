//! Mermaid family layout plugins (T-153).
//!
//! Each diagram family has its own layout module.  Chart and sequence own
//! native materializer geometry; the remaining graph families preserve the
//! existing dagre layout core through an explicit migration shim until their
//! native layout ports land.

use crate::dialect::scene::{
    DiagramFamily, DialectLayout, DialectScene, PlacedScene, SceneCapability, SceneLayoutError,
};
use crate::gvc::Engine;

mod architecture;
mod chart;
mod class;
mod er;
mod flowchart;
mod graph;
mod layout_core;
mod mindmap;
mod requirement;
mod sequence;
mod state;

pub const CAPABILITIES: &[SceneCapability] = &[
    flowchart::CAPABILITY,
    graph::CAPABILITY,
    sequence::CAPABILITY,
    class::CAPABILITY,
    state::CAPABILITY,
    er::CAPABILITY,
    mindmap::CAPABILITY,
    architecture::CAPABILITY,
    requirement::CAPABILITY,
    chart::CAPABILITY,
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
            Self::Flowchart => flowchart::engine(),
            Self::Graph => graph::engine(),
            Self::Sequence => sequence::engine(),
            Self::Class => class::engine(),
            Self::State => state::engine(),
            Self::Er => er::engine(),
            Self::Mindmap => mindmap::engine(),
            Self::Architecture => architecture::engine(),
            Self::Requirement => requirement::engine(),
            Self::Chart => chart::engine(),
        }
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
        match self.family {
            MermaidLayoutFamily::Flowchart => flowchart::layout(scene),
            MermaidLayoutFamily::Graph => graph::layout(scene),
            MermaidLayoutFamily::Sequence => sequence::layout(scene),
            MermaidLayoutFamily::Class => class::layout(scene),
            MermaidLayoutFamily::State => state::layout(scene),
            MermaidLayoutFamily::Er => er::layout(scene),
            MermaidLayoutFamily::Mindmap => mindmap::layout(scene),
            MermaidLayoutFamily::Architecture => architecture::layout(scene),
            MermaidLayoutFamily::Requirement => requirement::layout(scene),
            MermaidLayoutFamily::Chart => chart::layout(scene),
        }
    }
}
