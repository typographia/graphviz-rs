//! PlantUML family layout plugins (T-154).
//!
//! Sequence owns native materializer geometry; the remaining graph families
//! preserve the existing dot layout core through explicit migration shims.

use crate::dialect::scene::{
    DiagramFamily, DialectLayout, DialectScene, PlacedScene, SceneCapability, SceneLayoutError,
};
use crate::gvc::Engine;

mod activity;
mod chart;
mod class;
mod component;
mod er;
mod graph;
mod layout_core;
mod sequence;
mod state;

pub const CAPABILITIES: &[SceneCapability] = &[
    activity::CAPABILITY,
    sequence::CAPABILITY,
    class::CAPABILITY,
    state::CAPABILITY,
    component::CAPABILITY,
    er::CAPABILITY,
    chart::CAPABILITY,
    graph::CAPABILITY,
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
            Self::Activity => activity::engine(),
            Self::Sequence => sequence::engine(),
            Self::Class => class::engine(),
            Self::State => state::engine(),
            Self::Component => component::engine(),
            Self::Er => er::engine(),
            Self::Chart => chart::engine(),
            Self::Graph => graph::engine(),
        }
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
        match self.family {
            PlantUmlLayoutFamily::Activity => activity::layout(scene),
            PlantUmlLayoutFamily::Sequence => sequence::layout(scene),
            PlantUmlLayoutFamily::Class => class::layout(scene),
            PlantUmlLayoutFamily::State => state::layout(scene),
            PlantUmlLayoutFamily::Component => component::layout(scene),
            PlantUmlLayoutFamily::Er => er::layout(scene),
            PlantUmlLayoutFamily::Chart => chart::layout(scene),
            PlantUmlLayoutFamily::Graph => graph::layout(scene),
        }
    }
}
