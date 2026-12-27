//! D2 family layout plugins (T-152 migration, first working slice).
//!
//! Graph/grid/sequence share the generic `GraphvizAlgorithm` contract for now;
//! the difference is the engine selected by the semantic family and the scene
//! input boundary.  The plugins are not yet on the default lowering path, so
//! existing D2 bytes and pixel baselines are unchanged.

use crate::dialect::scene::{
    DiagramFamily, DialectLayout, DialectScene, PlacedScene, SceneCapability, SceneLayoutError,
    SceneNode,
};
use crate::dialect_profile::{DialectProfile, DialectTextMetrics};
use crate::gvc::Engine;
use crate::layout_algorithm::GraphvizAlgorithm;
use drawing_ir::TextMetrics;
use drawing_ir::layout_engine::LayoutAlgorithm;
use drawing_ir::text_metrics::{FontSpec, MemoizedMetrics};
use drawing_ir::{
    CsrRange, EngineValue, LayoutEndpoint, LayoutEngineOptions, LayoutLabel, LayoutProblem,
    LayoutResult, LayoutState, Module, ProblemCluster, ProblemEdge, ProblemNode, RankDir,
};

pub const CAPABILITIES: &[SceneCapability] = &[
    SceneCapability {
        dialect: "d2",
        family: DiagramFamily::Graph,
        layout_plugin: "D2FamilyLayout::graph (dagre)",
        layout_status: "migration_shim",
        layout_invariant: "finite PlacedScene; D2 flip height and container bounds",
        style_resolver: "DialectStyleResolver -> SceneStyle",
        emitter: "render_d2_scene_plugin_svg -> shared DrawIR/SVG",
    },
    SceneCapability {
        dialect: "d2",
        family: DiagramFamily::Grid,
        layout_plugin: "D2FamilyLayout::grid (grid)",
        layout_status: "migration_shim",
        layout_invariant: "row/column tracks, gaps and label band inside finite boxes",
        style_resolver: "DialectStyleResolver -> SceneStyle",
        emitter: "render_d2_scene_plugin_svg -> shared DrawIR/SVG",
    },
    SceneCapability {
        dialect: "d2",
        family: DiagramFamily::Sequence,
        layout_plugin: "D2FamilyLayout::sequence (sequence)",
        layout_status: "migration_shim",
        layout_invariant: "actor/lifeline/message/note slots on finite canvas",
        style_resolver: "DialectStyleResolver -> SceneStyle",
        emitter: "render_d2_scene_plugin_svg -> shared DrawIR/SVG",
    },
];

#[derive(Clone, Copy, Debug)]
pub enum D2LayoutFamily {
    Graph,
    Grid,
    Sequence,
}

#[derive(Clone, Copy, Debug)]
pub struct D2FamilyLayout {
    family: D2LayoutFamily,
    engine: Engine,
}

impl D2FamilyLayout {
    pub fn graph() -> Option<Self> {
        Engine::parse("dagre").map(|engine| Self {
            family: D2LayoutFamily::Graph,
            engine,
        })
    }

    pub fn grid() -> Option<Self> {
        Engine::parse("grid").map(|engine| Self {
            family: D2LayoutFamily::Grid,
            engine,
        })
    }

    pub fn sequence() -> Option<Self> {
        Engine::parse("sequence").map(|engine| Self {
            family: D2LayoutFamily::Sequence,
            engine,
        })
    }

    pub fn for_family(family: DiagramFamily) -> Option<Self> {
        match family {
            DiagramFamily::Grid => Self::grid(),
            DiagramFamily::Sequence => Self::sequence(),
            _ => Self::graph(),
        }
    }

    pub fn engine(self) -> Engine {
        self.engine
    }

    pub fn d2_family(self) -> D2LayoutFamily {
        self.family
    }
}

impl DialectLayout for D2FamilyLayout {
    fn family(&self) -> DiagramFamily {
        match self.family {
            D2LayoutFamily::Graph => DiagramFamily::Graph,
            D2LayoutFamily::Grid => DiagramFamily::Grid,
            D2LayoutFamily::Sequence => DiagramFamily::Sequence,
        }
    }

    fn layout(&self, scene: &DialectScene) -> Result<PlacedScene, SceneLayoutError> {
        if let Some(source) = &scene.source {
            let layout = layout_module_with_d2_core(source)?;
            return Ok(PlacedScene::new(scene.clone(), layout));
        }
        let problem = build_problem(scene);
        let mut state = LayoutState::for_problem(&problem);
        GraphvizAlgorithm::new(self.engine)
            .layout(&problem, &LayoutEngineOptions::default(), &mut state, None)
            .map_err(|error| SceneLayoutError::InvalidGeometry(error.to_string()))?;
        let layout = state.to_result(&problem);
        layout
            .validate_finite()
            .map_err(|error| SceneLayoutError::InvalidGeometry(error.to_string()))?;
        Ok(PlacedScene::new(scene.clone(), layout))
    }
}

fn d2_layout_options(module: &Module) -> LayoutEngineOptions {
    let mut options = LayoutEngineOptions::default();
    options.nodesep = 60.0;
    options.edgesep = 20.0;
    options
        .engine_specific
        .insert("tie_keep_first".to_string(), EngineValue::Bool(true));
    options
        .engine_specific
        .insert("fixed_node_sizes".to_string(), EngineValue::Bool(true));
    options
        .engine_specific
        .insert("d2_cluster_order".to_string(), EngineValue::Bool(true));
    for (key, value) in crate::ir_lowering::d2_root_grid_props(module) {
        options.engine_specific.insert(key, EngineValue::Str(value));
    }
    if let Some(rankdir) = crate::ir_lowering::d2_root_rankdir(module) {
        options.rankdir = rankdir;
    }
    let (max_w, max_h) = crate::ir_lowering::max_edge_label_size(module, DialectProfile::D2);
    options.ranksep = if matches!(options.rankdir, RankDir::Lr | RankDir::Rl) {
        100.0f64.max(max_w + 40.0)
    } else {
        100.0f64.max(max_h + 40.0)
    };
    options
}

fn d2_flip_height(layout: &LayoutResult) -> f64 {
    if layout.graph_size.y.is_finite() && layout.graph_size.y > 0.0 {
        return layout.graph_size.y;
    }
    let mut min_top = f64::INFINITY;
    let mut max_bottom = f64::NEG_INFINITY;
    for node in &layout.nodes {
        let half = node.height / 2.0;
        min_top = min_top.min(node.y - half);
        max_bottom = max_bottom.max(node.y + half);
    }
    if !min_top.is_finite() || !max_bottom.is_finite() {
        return 0.0;
    }
    (min_top + max_bottom).round()
}

fn layout_module_with_d2_core(module: &Module) -> Result<LayoutResult, SceneLayoutError> {
    use drawing_ir::VerifiedModule;
    use drawing_ir::layout_engine::layout_diagram_module;
    use drawing_ir::layout_engine::layout_diagram_module_verified;

    let engine = crate::ir_lowering::layout_engine_for_module(module, DialectProfile::D2)
        .ok_or_else(|| SceneLayoutError::InvalidGeometry("no D2 layout engine compiled".into()))?;
    let driver = GraphvizAlgorithm::new(engine);
    let options = d2_layout_options(module);
    let layout_input = crate::ir_lowering::layout_input_module(module, DialectProfile::D2);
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
    let mut result = output.result;
    let d2_flip = (!result.nodes.is_empty()).then(|| d2_flip_height(&result));
    if let Some(flip_height) = d2_flip {
        crate::ir_lowering::d2_adjust_layout_result(
            module,
            DialectProfile::D2,
            &mut result,
            flip_height,
        );
    }
    Ok(result)
}

fn build_problem(scene: &DialectScene) -> LayoutProblem {
    let metrics = MemoizedMetrics::new(DialectProfile::D2.metrics());
    let font = FontSpec::new("Source Sans Pro", 16.0, true, false).ok();

    let mut containers =
        Vec::with_capacity(scene.containers.len() + usize::from(scene.root.is_some()));
    let mut container_index = std::collections::BTreeMap::new();
    if let Some(root) = &scene.root {
        container_index.insert(root.id.clone(), 0u32);
        containers.push(ProblemCluster {
            attrs: root.attrs.clone(),
            id: root.id.clone(),
            parent: None,
            label: root
                .label
                .as_ref()
                .map(|label| layout_label(&label.text, &metrics, font.as_ref())),
        });
    }
    let root_offset = containers.len() as u32;
    for (index, container) in scene.containers.iter().enumerate() {
        container_index.insert(container.id.clone(), root_offset + index as u32);
        containers.push(ProblemCluster {
            attrs: container.attrs.clone(),
            id: container.id.clone(),
            parent: container.parent.map(|parent| root_offset + parent),
            label: container
                .label
                .as_ref()
                .map(|label| layout_label(&label.text, &metrics, font.as_ref())),
        });
    }

    let mut nodes = Vec::with_capacity(scene.nodes.len());
    for node in &scene.nodes {
        let (width, height) = node_size(node, &metrics, font.as_ref());
        nodes.push(ProblemNode {
            id: node.id.clone(),
            parent: node.parent.map(|parent| root_offset + parent),
            parent_node: None,
            width,
            height,
            label: node.label.as_ref().map(|label| LayoutLabel {
                text: label.text.clone(),
                width: label.width.unwrap_or(width),
                height: label.height.unwrap_or(height),
            }),
            ports: CsrRange::EMPTY,
        });
    }

    let node_index: std::collections::BTreeMap<&str, u32> = scene
        .nodes
        .iter()
        .enumerate()
        .map(|(index, node)| (node.id.as_str(), index as u32))
        .collect();
    let edges = scene
        .edges
        .iter()
        .filter_map(|edge| {
            let source = endpoint(&edge.source, &node_index, &container_index)?;
            let target = endpoint(&edge.target, &node_index, &container_index)?;
            Some(ProblemEdge {
                id: edge.id.clone(),
                source,
                target,
                name: None,
                label: edge.label.as_ref().map(|label| LayoutLabel {
                    text: label.text.clone(),
                    width: label.width.unwrap_or(0.0),
                    height: label.height.unwrap_or(0.0),
                }),
                source_port: None,
                target_port: None,
                routing_kind: None,
            })
        })
        .collect();

    let mut problem = LayoutProblem {
        nodes,
        edges,
        clusters: containers,
        ports: Vec::new(),
        constraints: Vec::new(),
        cluster_children: Vec::new(),
        cluster_child_order: Vec::new(),
    };
    problem.rebuild_indexes();
    problem
}

fn endpoint(
    id: &str,
    nodes: &std::collections::BTreeMap<&str, u32>,
    containers: &std::collections::BTreeMap<String, u32>,
) -> Option<LayoutEndpoint> {
    nodes
        .get(id)
        .copied()
        .map(LayoutEndpoint::Node)
        .or_else(|| containers.get(id).copied().map(LayoutEndpoint::Cluster))
}

fn node_size(
    node: &SceneNode,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    font: Option<&FontSpec>,
) -> (f64, f64) {
    if let Some(size) = node.declared_size {
        return (size.width.max(1.0), size.height.max(1.0));
    }
    let Some(label) = &node.label else {
        return (40.0, 20.0);
    };
    let measured = font.map(|font| metrics.measure(&label.text, font));
    let (width, height) = measured
        .map(|measurement| (measurement.width, measurement.height))
        .unwrap_or((label.text.chars().count() as f64 * 8.0, 16.0));
    (width + 20.0, height + 20.0)
}

fn layout_label(
    text: &str,
    metrics: &MemoizedMetrics<DialectTextMetrics>,
    font: Option<&FontSpec>,
) -> LayoutLabel {
    let measured = font.map(|font| metrics.measure(text, font));
    let (width, height) = measured
        .map(|measurement| (measurement.width, measurement.height))
        .unwrap_or((text.chars().count() as f64 * 8.0, 16.0));
    LayoutLabel {
        text: text.to_string(),
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialect::scene::{SceneEdge, SceneLabel, SceneNode, SceneRole};
    use crate::dialect::style::SceneStyle;

    fn scene(family: DiagramFamily) -> DialectScene {
        let style = SceneStyle {
            font_family: "Source Sans Pro".to_string(),
            font_size: 16.0,
            ..SceneStyle::default()
        };
        DialectScene {
            profile: DialectProfile::D2,
            family,
            nodes: vec![
                SceneNode {
                    id: "a".to_string(),
                    role: SceneRole::Node,
                    parent: None,
                    label: Some(SceneLabel::new("A")),
                    declared_size: None,
                    style: style.clone(),
                },
                SceneNode {
                    id: "b".to_string(),
                    role: SceneRole::Node,
                    parent: None,
                    label: Some(SceneLabel::new("B")),
                    declared_size: None,
                    style,
                },
            ],
            edges: vec![SceneEdge {
                id: "e".to_string(),
                role: SceneRole::Dependency,
                source: "a".to_string(),
                target: "b".to_string(),
                label: None,
                style: SceneStyle::default(),
                route_hint: None,
            }],
            containers: Vec::new(),
            root: None,
            source: None,
        }
    }

    #[test]
    fn graph_plugin_produces_finite_placed_scene() {
        let Some(plugin) = D2FamilyLayout::graph() else {
            return;
        };
        let scene = scene(DiagramFamily::Graph);
        let placed = plugin.layout(&scene).expect("d2 graph layout");
        assert_eq!(placed.scene.family, DiagramFamily::Graph);
        assert_eq!(placed.layout.nodes.len(), 2);
        assert!(placed.layout.graph_size.x.is_finite());
        assert!(placed.layout.graph_size.y.is_finite());
    }

    #[test]
    fn family_plugins_select_distinct_engines() {
        if let Some(graph) = D2FamilyLayout::graph() {
            assert_eq!(graph.engine().name(), "dagre");
        }
        if let Some(grid) = D2FamilyLayout::grid() {
            assert_eq!(grid.engine().name(), "grid");
        }
        if let Some(sequence) = D2FamilyLayout::sequence() {
            assert_eq!(sequence.engine().name(), "sequence");
        }
    }
}
