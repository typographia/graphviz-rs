//! Typed dialect scene: the semantic layer between `diagram.*` and a
//! dialect-family layout plugin.  This is the T-150 migration shim: existing
//! lowering results can be represented here without changing the output path.

use crate::dialect::style::{DialectStyleResolver, SceneStyle};
use crate::dialect_profile::DialectProfile;
use drawing_ir::semantics::{edge_endpoint_id, value_id_map};
use drawing_ir::{Attr, LayoutResult, Module, Operation};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Semantic family used to choose a layout plugin.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DiagramFamily {
    #[default]
    Graph,
    Flowchart,
    Grid,
    Sequence,
    Activity,
    Class,
    State,
    Er,
    Mindmap,
    Architecture,
    Requirement,
    Component,
    Chart,
    Table,
    Text,
}

impl DiagramFamily {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Graph => "graph",
            Self::Flowchart => "flowchart",
            Self::Grid => "grid",
            Self::Sequence => "sequence",
            Self::Activity => "activity",
            Self::Class => "class",
            Self::State => "state",
            Self::Er => "er",
            Self::Mindmap => "mindmap",
            Self::Architecture => "architecture",
            Self::Requirement => "requirement",
            Self::Component => "component",
            Self::Chart => "chart",
            Self::Table => "table",
            Self::Text => "text",
        }
    }

    pub fn detect(profile: DialectProfile, ops: &[&Operation]) -> Self {
        let _ = profile;
        if ops.iter().any(|op| op.name == "diagram.table") {
            return Self::Table;
        }
        if ops.iter().any(|op| op.name == "diagram.chart") {
            return Self::Chart;
        }
        if ops.iter().any(|op| op.name == "diagram.text")
            && !ops.iter().any(|op| op.name == "diagram.node")
        {
            return Self::Text;
        }
        if ops.iter().any(|op| {
            op.name == "diagram.node"
                && attr_str(op, "element_kind").is_some_and(|kind| kind == "actor")
        }) || ops
            .iter()
            .any(|op| op.name == "diagram.edge" && op.attrs.contains_key("sequence"))
        {
            return Self::Sequence;
        }
        Self::Graph
    }
}

/// Semantic role of a scene element.  Roles are intentionally independent of
/// a concrete Graphviz engine or DrawIR op name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SceneRole {
    #[default]
    Node,
    Container,
    GridCell,
    Actor,
    Action,
    State,
    ClassNode,
    Note,
    Lane,
    Message,
    Transition,
    Dependency,
    Signal,
    Label,
}

/// A label carried by a scene element.  Measurement is optional at scene
/// construction time and is supplied by the shared metrics service later.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SceneLabel {
    pub text: String,
    pub width: Option<f64>,
    pub height: Option<f64>,
}

impl SceneLabel {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            width: None,
            height: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneSize {
    pub width: f64,
    pub height: f64,
}

/// Typed grid-track configuration carried by a scene container.  Track sizing
/// and placement belong to the D2 grid layout plugin; the scene layer only
/// preserves the semantic constraints.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SceneGridTracks {
    pub rows: Option<u32>,
    pub columns: Option<u32>,
    pub row_gap: Option<f64>,
    pub column_gap: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteHint {
    Line,
    Polyline,
    Curved,
    Ortho,
    Spline,
    SelfLoop,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SceneNode {
    pub id: String,
    pub role: SceneRole,
    /// Index into [`DialectScene::containers`], not a plugin-specific path.
    pub parent: Option<u32>,
    pub label: Option<SceneLabel>,
    pub declared_size: Option<SceneSize>,
    pub style: SceneStyle,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SceneEdge {
    pub id: String,
    pub role: SceneRole,
    pub source: String,
    pub target: String,
    pub label: Option<SceneLabel>,
    pub style: SceneStyle,
    pub route_hint: Option<RouteHint>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SceneContainer {
    pub id: String,
    pub role: SceneRole,
    pub parent: Option<u32>,
    pub label: Option<SceneLabel>,
    pub style: SceneStyle,
    /// Typed grid tracks when this container declares a grid family.
    pub tracks: Option<SceneGridTracks>,
    /// Raw container attributes forwarded to family layout (for example grid
    /// tracks or lane configuration); typed fields arrive in T-152.
    pub attrs: BTreeMap<String, String>,
}

/// Complete semantic input to a dialect-family layout plugin.
#[derive(Clone, Debug, PartialEq)]
pub struct DialectScene {
    pub profile: DialectProfile,
    pub family: DiagramFamily,
    pub nodes: Vec<SceneNode>,
    pub edges: Vec<SceneEdge>,
    pub containers: Vec<SceneContainer>,
    /// Optional synthetic document/root container (D2 grid/sequence roots).
    pub root: Option<SceneContainer>,
    /// Source module retained for the migration shim.  Family plugins may use
    /// it while an existing layout core is being wrapped; it is not a semantic
    /// input and will be removed once plugins are self-contained.
    pub source: Option<Arc<Module>>,
}

impl DialectScene {
    /// Build a scene from the current `diagram.*` module.  This is a lossless
    /// semantic extraction: it does not create geometry or change rendering.
    pub fn from_module(profile: DialectProfile, module: &Module) -> Self {
        let mut ops = Vec::new();
        collect_ops(&module.ops, &mut ops);
        let values = value_id_map(module);
        let resolver = DialectStyleResolver::new(profile);
        let family = DiagramFamily::detect(profile, &ops);

        let mut containers = Vec::new();
        let mut container_index = BTreeMap::new();
        for op in &ops {
            if op.name != "diagram.cluster" {
                continue;
            }
            let Some(id) = attr_str(op, "id") else {
                continue;
            };
            let index = containers.len() as u32;
            container_index.insert(id.to_string(), index);
            containers.push(SceneContainer {
                id: id.to_string(),
                role: match attr_str(op, "cluster_kind") {
                    Some("grid") => SceneRole::GridCell,
                    Some("lane") | Some("swimlane") => SceneRole::Lane,
                    _ => SceneRole::Container,
                },
                parent: None,
                label: attr_str(op, "label").map(SceneLabel::new),
                style: resolver.container_style(op),
                tracks: None,
                attrs: container_attrs(op),
            });
        }
        for container in &mut containers {
            container.parent = attr_str(
                ops.iter()
                    .find(|op| {
                        op.name == "diagram.cluster" && attr_str(op, "id") == Some(&container.id)
                    })
                    .copied()
                    .expect("container has a source op"),
                "parent_id",
            )
            .and_then(|parent| container_index.get(parent).copied());
        }

        let mut nodes = Vec::new();
        for op in &ops {
            if op.name != "diagram.node" {
                continue;
            }
            let Some(id) = attr_str(op, "id") else {
                continue;
            };
            nodes.push(SceneNode {
                id: id.to_string(),
                role: node_role(op),
                parent: attr_str(op, "parent_id")
                    .and_then(|parent| container_index.get(parent).copied()),
                label: attr_str(op, "label").map(SceneLabel::new),
                declared_size: attr_size(op),
                style: resolver.node_style(op),
            });
        }

        let mut edges = Vec::new();
        for op in &ops {
            if op.name != "diagram.edge" {
                continue;
            }
            let Some(id) = attr_str(op, "id") else {
                continue;
            };
            let source = edge_endpoint_id(op, 0, &values).unwrap_or("").to_string();
            let target = edge_endpoint_id(op, 1, &values).unwrap_or("").to_string();
            let role = if op.attrs.contains_key("sequence")
                || attr_str(op, "edge_kind") == Some("message")
            {
                SceneRole::Message
            } else if attr_str(op, "edge_kind") == Some("transition") {
                SceneRole::Transition
            } else {
                SceneRole::Dependency
            };
            edges.push(SceneEdge {
                id: id.to_string(),
                role,
                source,
                target,
                label: attr_str(op, "label").map(SceneLabel::new),
                style: resolver.edge_style(op),
                route_hint: attr_str(op, "routing_kind").and_then(route_hint),
            });
        }

        Self {
            profile,
            family,
            nodes,
            edges,
            containers,
            root: None,
            source: Some(Arc::new(module.clone())),
        }
    }
}

/// Result of a family layout plugin: semantic scene plus shared geometry.
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedScene {
    pub scene: DialectScene,
    pub layout: LayoutResult,
}

impl PlacedScene {
    pub fn new(scene: DialectScene, layout: LayoutResult) -> Self {
        Self { scene, layout }
    }

    pub fn validate_finite(&self) -> Result<(), SceneLayoutError> {
        self.layout
            .validate_finite()
            .map_err(|error| SceneLayoutError::InvalidGeometry(error.to_string()))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SceneLayoutError {
    InvalidGeometry(String),
}

impl std::fmt::Display for SceneLayoutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidGeometry(message) => write!(f, "invalid scene geometry: {message}"),
        }
    }
}

impl std::error::Error for SceneLayoutError {}

/// Declarative capability advertised by a dialect scene plugin.  The
/// conformance harness joins these rows with measured fixture families so a
/// silent fallback to an unregistered family is visible in the report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneCapability {
    pub dialect: &'static str,
    pub family: DiagramFamily,
    pub layout_plugin: &'static str,
    pub layout_status: &'static str,
    pub layout_invariant: &'static str,
    pub style_resolver: &'static str,
    pub emitter: &'static str,
}

/// Contract implemented by each dialect-family layout plugin.
pub trait DialectLayout {
    fn family(&self) -> DiagramFamily;

    fn layout(&self, scene: &DialectScene) -> Result<PlacedScene, SceneLayoutError>;
}

fn collect_ops<'a>(ops: &'a [Operation], out: &mut Vec<&'a Operation>) {
    for op in ops {
        out.push(op);
        for region in &op.regions {
            collect_ops(&region.ops, out);
        }
    }
}

fn attr_str<'a>(op: &'a Operation, key: &str) -> Option<&'a str> {
    match op.attrs.get(key) {
        Some(Attr::Str(value)) => Some(value),
        _ => None,
    }
}

fn attr_size(op: &Operation) -> Option<SceneSize> {
    let Some(Attr::Dict(size)) = op.attrs.get("size") else {
        return None;
    };
    let width = match size.get("width") {
        Some(Attr::Float(value)) => *value,
        _ => return None,
    };
    let height = match size.get("height") {
        Some(Attr::Float(value)) => *value,
        _ => return None,
    };
    Some(SceneSize { width, height })
}

fn container_attrs(op: &Operation) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for key in ["layout_options", "cluster_kind", "d2_cluster", "style"] {
        if let Some(value) = attr_str(op, key) {
            out.insert(key.to_string(), value.to_string());
        }
    }
    out
}

fn node_role(op: &Operation) -> SceneRole {
    match attr_str(op, "element_kind") {
        Some("actor") => SceneRole::Actor,
        Some("action") => SceneRole::Action,
        Some("state") => SceneRole::State,
        Some("class") | Some("classifier") => SceneRole::ClassNode,
        Some("note") => SceneRole::Note,
        _ => SceneRole::Node,
    }
}

fn route_hint(raw: &str) -> Option<RouteHint> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "line" => Some(RouteHint::Line),
        "polyline" => Some(RouteHint::Polyline),
        "curved" => Some(RouteHint::Curved),
        "ortho" | "orthogonal" => Some(RouteHint::Ortho),
        "spline" => Some(RouteHint::Spline),
        "self_loop" | "self-loop" => Some(RouteHint::SelfLoop),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use drawing_ir::layout_problem::{PlacedEdge, PlacedNode};
    use drawing_ir::{Point, Type};

    fn module() -> Module {
        let a = Operation::new("diagram.node")
            .with_attr("id", Attr::str("a"))
            .with_attr("label", Attr::str("A"))
            .with_attr(
                "size",
                Attr::dict([("width", Attr::float(10.0)), ("height", Attr::float(20.0))]),
            )
            .with_result(0, Type::new("diagram.node"));
        let b = Operation::new("diagram.node")
            .with_attr("id", Attr::str("b"))
            .with_attr("label", Attr::str("B"))
            .with_result(1, Type::new("diagram.node"));
        let e = Operation::new("diagram.edge")
            .with_attr("id", Attr::str("e"))
            .with_operand(0, Type::new("diagram.node"))
            .with_operand(1, Type::new("diagram.node"))
            .with_attr("label", Attr::str("edge"))
            .with_result(2, Type::new("diagram.edge"));
        Module::new(vec![a, b, e])
    }

    fn layout() -> LayoutResult {
        LayoutResult {
            nodes: vec![
                PlacedNode {
                    id: "a".to_string(),
                    x: 5.0,
                    y: 10.0,
                    width: 10.0,
                    height: 20.0,
                    xlabel_pos: None,
                    ports: Vec::new(),
                },
                PlacedNode {
                    id: "b".to_string(),
                    x: 50.0,
                    y: 10.0,
                    width: 10.0,
                    height: 20.0,
                    xlabel_pos: None,
                    ports: Vec::new(),
                },
            ],
            edges: vec![PlacedEdge {
                id: "e".to_string(),
                points: vec![Point::new(10.0, 20.0), Point::new(50.0, 20.0)],
                ..PlacedEdge::default()
            }],
            clusters: Vec::new(),
            graph_size: Point::new(80.0, 40.0),
        }
    }

    #[test]
    fn scene_extracts_roles_labels_and_endpoints_without_geometry() {
        let scene = DialectScene::from_module(DialectProfile::D2, &module());
        assert_eq!(scene.family, DiagramFamily::Graph);
        assert_eq!(scene.nodes.len(), 2);
        assert_eq!(scene.nodes[0].role, SceneRole::Node);
        assert_eq!(scene.nodes[0].label.as_ref().unwrap().text, "A");
        assert_eq!(
            scene.nodes[0].declared_size,
            Some(SceneSize {
                width: 10.0,
                height: 20.0
            })
        );
        assert_eq!(scene.edges.len(), 1);
        assert_eq!(scene.edges[0].source, "a");
        assert_eq!(scene.edges[0].target, "b");
        assert_eq!(scene.edges[0].label.as_ref().unwrap().text, "edge");
    }

    #[test]
    fn placed_scene_wraps_layout_and_validates_finite_geometry() {
        let scene = DialectScene::from_module(DialectProfile::D2, &module());
        let placed = PlacedScene::new(scene, layout());
        assert_eq!(placed.scene.nodes.len(), 2);
        assert_eq!(placed.layout.nodes.len(), 2);
        placed.validate_finite().expect("finite shim geometry");
    }

    #[test]
    fn sequence_family_detects_actor_or_sequence_message() {
        let actor = Operation::new("diagram.node")
            .with_attr("id", Attr::str("a"))
            .with_attr("element_kind", Attr::str("actor"))
            .with_result(0, Type::new("diagram.node"));
        let scene = DialectScene::from_module(DialectProfile::Mermaid, &Module::new(vec![actor]));
        assert_eq!(scene.family, DiagramFamily::Sequence);
        assert_eq!(scene.nodes[0].role, SceneRole::Actor);
    }
}
