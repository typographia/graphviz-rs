//! Zero-dependency bridge between the shared layout-core v1 interface and the
//! Drawing IR `diagram.*` / `layout.*` dialects.
//!
//! Units and conventions:
//! - All geometry is in logical points (`pt`: 1 unit = 1/72 inch), origin at
//!   the top-left corner of the page, `+x` right, `+y` down.
//! - `PlacedNode.x` / `PlacedNode.y` are **center** coordinates (layout-core
//!   v1 / dagre convention).  The Drawing IR adapter converts them to/from the
//!   top-left `layout.node` `x`/`y` attributes by subtracting/adding half the
//!   node size.  `PlacedCluster` boxes and `LayoutResult::graph_size` are
//!   stored as top-left origin + width/height, matching Drawing IR `box` and
//!   `size` structs.
//! - Graphviz / IR v2 additive fields are carried alongside the layout-core
//!   fields: node ports, edge source/target ports and routing kind, edge
//!   spline points plus all label anchor positions, and cluster boxes/labels.
//!   Where Drawing IR has no first-class attribute, the bridge uses the open
//!   `metadata` struct with documented `ir_*` keys.

use crate::model::{Attr, Module, Operation, Type, ValueId};
use crate::schema_gen::{OpInterfaceId, OpKind, has_interface, op_kind};
use crate::verify::verify_at_boundary;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Human-readable unit/convention note for consumers and docs.
pub const BRIDGE_UNITS: &str = "logical points (1 pt = 1/72 inch), origin top-left, +x right, +y down; PlacedNode x/y are centers";

/// Open metadata keys used to carry additive fields through Drawing IR.
pub const META_PORTS: &str = "ir_ports";
pub const META_LABEL_SIZE: &str = "ir_label_size";
pub const META_ROUTING_KIND: &str = "ir_routing_kind";
pub const META_SOURCE_PORT: &str = "ir_source_port";
pub const META_TARGET_PORT: &str = "ir_target_port";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayoutBridgeError {
    InvalidAttribute {
        op: String,
        attr: String,
        message: String,
    },
    MissingAttribute {
        op: String,
        attr: String,
    },
    DuplicateNode {
        id: String,
    },
    DuplicateEdge {
        id: String,
    },
    DuplicateCluster {
        id: String,
    },
    DanglingEndpoint {
        edge: String,
        endpoint: String,
    },
    DanglingParent {
        node: String,
        parent: String,
    },
    NonFinite {
        context: String,
    },
    InvalidGraph {
        message: String,
    },
    InvalidModule {
        message: String,
    },
}

impl fmt::Display for LayoutBridgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LayoutBridgeError::InvalidAttribute { op, attr, message } => {
                write!(f, "{op}: invalid attribute '{attr}': {message}")
            }
            LayoutBridgeError::MissingAttribute { op, attr } => {
                write!(f, "{op}: missing required attribute '{attr}'")
            }
            LayoutBridgeError::DuplicateNode { id } => write!(f, "duplicate node id '{id}'"),
            LayoutBridgeError::DuplicateEdge { id } => write!(f, "duplicate edge id '{id}'"),
            LayoutBridgeError::DuplicateCluster { id } => {
                write!(f, "duplicate cluster id '{id}'")
            }
            LayoutBridgeError::DanglingEndpoint { edge, endpoint } => {
                write!(f, "edge '{edge}' references unknown endpoint '{endpoint}'")
            }
            LayoutBridgeError::DanglingParent { node, parent } => {
                write!(f, "node '{node}' references unknown parent '{parent}'")
            }
            LayoutBridgeError::NonFinite { context } => {
                write!(f, "non-finite geometry in {context}")
            }
            LayoutBridgeError::InvalidGraph { message } => {
                write!(f, "invalid layout graph: {message}")
            }
            LayoutBridgeError::InvalidModule { message } => {
                write!(f, "invalid Drawing IR module: {message}")
            }
        }
    }
}

impl std::error::Error for LayoutBridgeError {}

/// 2D point in logical points.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub fn new(x: f64, y: f64) -> Self {
        Point { x, y }
    }

    pub fn is_finite(&self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

/// Direction (common denominator of dagre/dot layout options).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RankDir {
    #[default]
    Tb,
    Bt,
    Lr,
    Rl,
}

impl RankDir {
    pub fn as_str(self) -> &'static str {
        match self {
            RankDir::Tb => "TB",
            RankDir::Bt => "BT",
            RankDir::Lr => "LR",
            RankDir::Rl => "RL",
        }
    }

    pub fn parse(s: &str) -> Result<RankDir, LayoutBridgeError> {
        match s.trim() {
            "TB" => Ok(RankDir::Tb),
            "BT" => Ok(RankDir::Bt),
            "LR" => Ok(RankDir::Lr),
            "RL" => Ok(RankDir::Rl),
            other => Err(LayoutBridgeError::InvalidGraph {
                message: format!("unknown rankdir '{other}'"),
            }),
        }
    }
}

/// Escape-hatch option value (same variants as layout-core v1).
#[derive(Clone, Debug, PartialEq)]
pub enum EngineValue {
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
}

impl EngineValue {
    pub fn to_attr(&self) -> Attr {
        match self {
            EngineValue::Bool(v) => Attr::bool(*v),
            EngineValue::Int(v) => Attr::int(*v),
            EngineValue::Float(v) => Attr::float(*v),
            EngineValue::Str(v) => Attr::str(v.clone()),
        }
    }

    pub fn from_attr(attr: &Attr) -> Option<EngineValue> {
        match attr {
            Attr::Bool(v) => Some(EngineValue::Bool(*v)),
            Attr::Int(v) => Some(EngineValue::Int(*v)),
            Attr::Float(v) => Some(EngineValue::Float(*v)),
            Attr::Str(v) => Some(EngineValue::Str(v.clone())),
            _ => None,
        }
    }
}

/// Graph-level layout options (layout-core v1 shape, named
/// `LayoutEngineOptions` in the bridge API).
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutEngineOptions {
    pub rankdir: RankDir,
    pub nodesep: f64,
    pub edgesep: f64,
    pub ranksep: f64,
    pub engine_specific: BTreeMap<String, EngineValue>,
}

impl Default for LayoutEngineOptions {
    fn default() -> Self {
        LayoutEngineOptions {
            rankdir: RankDir::Tb,
            nodesep: 50.0,
            edgesep: 20.0,
            ranksep: 50.0,
            engine_specific: BTreeMap::new(),
        }
    }
}

impl LayoutEngineOptions {
    /// Validate finite numeric options.
    pub fn validate_finite(&self) -> Result<(), LayoutBridgeError> {
        if !self.nodesep.is_finite() || !self.edgesep.is_finite() || !self.ranksep.is_finite() {
            return Err(LayoutBridgeError::NonFinite {
                context: "layout engine options".to_string(),
            });
        }
        for (key, value) in &self.engine_specific {
            if let EngineValue::Float(v) = value
                && !v.is_finite()
            {
                return Err(LayoutBridgeError::NonFinite {
                    context: format!("engine option '{key}'"),
                });
            }
        }
        Ok(())
    }

    /// Encode as a Drawing IR `layout_options` attribute dict.  Reserved keys
    /// (`rankdir`, `nodesep`, `edgesep`, `ranksep`) encode the typed fields;
    /// all other `engine_specific` entries are flattened as open option keys.
    pub fn to_attr(&self) -> Attr {
        let mut map = BTreeMap::new();
        for (key, value) in &self.engine_specific {
            map.insert(key.clone(), value.to_attr());
        }
        map.insert("rankdir".to_string(), Attr::str(self.rankdir.as_str()));
        map.insert("nodesep".to_string(), Attr::float(self.nodesep));
        map.insert("edgesep".to_string(), Attr::float(self.edgesep));
        map.insert("ranksep".to_string(), Attr::float(self.ranksep));
        Attr::Dict(map)
    }

    /// Decode from a Drawing IR `layout_options` attribute dict.
    pub fn from_attr(attr: &Attr) -> Result<LayoutEngineOptions, LayoutBridgeError> {
        let Attr::Dict(map) = attr else {
            return Err(LayoutBridgeError::InvalidAttribute {
                op: "layout_options".to_string(),
                attr: "options".to_string(),
                message: "expected dictionary".to_string(),
            });
        };
        let mut out = LayoutEngineOptions::default();
        for (key, value) in map {
            match key.as_str() {
                "rankdir" => {
                    let Attr::Str(s) = value else {
                        return Err(LayoutBridgeError::InvalidAttribute {
                            op: "layout_options".to_string(),
                            attr: "rankdir".to_string(),
                            message: "expected string".to_string(),
                        });
                    };
                    out.rankdir = RankDir::parse(s)?;
                }
                "nodesep" | "edgesep" | "ranksep" => {
                    let Attr::Float(v) = value else {
                        return Err(LayoutBridgeError::InvalidAttribute {
                            op: "layout_options".to_string(),
                            attr: key.clone(),
                            message: "expected f64".to_string(),
                        });
                    };
                    match key.as_str() {
                        "nodesep" => out.nodesep = *v,
                        "edgesep" => out.edgesep = *v,
                        _ => out.ranksep = *v,
                    }
                }
                _ => {
                    let Some(v) = EngineValue::from_attr(value) else {
                        return Err(LayoutBridgeError::InvalidAttribute {
                            op: "layout_options".to_string(),
                            attr: key.clone(),
                            message: "engine option must be bool/i64/f64/str".to_string(),
                        });
                    };
                    out.engine_specific.insert(key.clone(), v);
                }
            }
        }
        out.validate_finite()?;
        Ok(out)
    }
}

/// Port declaration on a node (Graphviz/IR v2 additive).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LayoutPort {
    pub name: String,
    pub compass: Option<String>,
}

/// Node input (demand size, optional container parent/label/ports).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayoutNode {
    pub id: String,
    pub parent: Option<String>,
    pub width: f64,
    pub height: f64,
    pub label: Option<String>,
    pub ports: Vec<LayoutPort>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayoutEdgeLabel {
    pub text: String,
    pub width: f64,
    pub height: f64,
}

/// Edge routing vocabulary (matches Drawing IR `spline_kind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplineKind {
    Line,
    Polyline,
    Curved,
    Ortho,
    Spline,
}

impl SplineKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SplineKind::Line => "line",
            SplineKind::Polyline => "polyline",
            SplineKind::Curved => "curved",
            SplineKind::Ortho => "ortho",
            SplineKind::Spline => "spline",
        }
    }

    pub fn parse(s: &str) -> Option<SplineKind> {
        match s.trim() {
            "line" => Some(SplineKind::Line),
            "polyline" => Some(SplineKind::Polyline),
            "curved" => Some(SplineKind::Curved),
            "ortho" => Some(SplineKind::Ortho),
            "spline" => Some(SplineKind::Spline),
            _ => None,
        }
    }
}

/// Edge input.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayoutEdge {
    pub id: String,
    pub source: String,
    pub target: String,
    pub name: Option<String>,
    pub label: Option<LayoutEdgeLabel>,
    pub source_port: Option<String>,
    pub target_port: Option<String>,
    pub routing_kind: Option<SplineKind>,
}

/// Container cluster input (flattened parent reference like nodes).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LayoutCluster {
    pub id: String,
    pub parent: Option<String>,
    pub label: Option<String>,
}

/// Layout input graph.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayoutGraph {
    pub nodes: Vec<LayoutNode>,
    pub edges: Vec<LayoutEdge>,
    pub clusters: Vec<LayoutCluster>,
}

/// Size in logical points.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct LayoutSize {
    pub width: f64,
    pub height: f64,
}

/// Placed node: `x`/`y` are center coordinates in logical points.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlacedNode {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub xlabel_pos: Option<Point>,
    pub ports: Vec<LayoutPort>,
}

/// Placed edge: polyline points (including endpoints) and label anchors.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlacedEdge {
    pub id: String,
    pub points: Vec<Point>,
    pub label_pos: Option<Point>,
    pub head_label_pos: Option<Point>,
    pub tail_label_pos: Option<Point>,
    pub xlabel_pos: Option<Point>,
    pub routing_kind: Option<SplineKind>,
    pub source_port: Option<String>,
    pub target_port: Option<String>,
}

/// Placed cluster: box uses top-left origin + width/height.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlacedCluster {
    pub id: String,
    pub path: Option<String>,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub label_pos: Option<Point>,
    pub label_size: Option<LayoutSize>,
}

/// Layout result (value output; post-pass surface).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayoutResult {
    pub nodes: Vec<PlacedNode>,
    pub edges: Vec<PlacedEdge>,
    pub clusters: Vec<PlacedCluster>,
    /// Canvas width/height in logical points.
    pub graph_size: Point,
}

fn attr_dict(entries: Vec<(String, Attr)>) -> Attr {
    let mut map = BTreeMap::new();
    for (k, v) in entries {
        map.insert(k, v);
    }
    Attr::Dict(map)
}

fn required_str(op: &Operation, key: &str) -> Result<String, LayoutBridgeError> {
    match op.attrs.get(key) {
        Some(Attr::Str(s)) => Ok(s.clone()),
        Some(_) => Err(LayoutBridgeError::InvalidAttribute {
            op: op.name.clone(),
            attr: key.to_string(),
            message: "expected string".to_string(),
        }),
        None => Err(LayoutBridgeError::MissingAttribute {
            op: op.name.clone(),
            attr: key.to_string(),
        }),
    }
}

fn optional_str(op: &Operation, key: &str) -> Result<Option<String>, LayoutBridgeError> {
    match op.attrs.get(key) {
        Some(Attr::Str(s)) => Ok(Some(s.clone())),
        Some(_) => Err(LayoutBridgeError::InvalidAttribute {
            op: op.name.clone(),
            attr: key.to_string(),
            message: "expected string".to_string(),
        }),
        None => Ok(None),
    }
}

fn optional_float(
    op: &Operation,
    key: &str,
    context: &str,
) -> Result<Option<f64>, LayoutBridgeError> {
    match op.attrs.get(key) {
        Some(Attr::Float(v)) => {
            if !v.is_finite() {
                return Err(LayoutBridgeError::NonFinite {
                    context: format!("{context}.{key}"),
                });
            }
            Ok(Some(*v))
        }
        Some(_) => Err(LayoutBridgeError::InvalidAttribute {
            op: op.name.clone(),
            attr: key.to_string(),
            message: "expected f64".to_string(),
        }),
        None => Ok(None),
    }
}

fn required_float(op: &Operation, key: &str, context: &str) -> Result<f64, LayoutBridgeError> {
    match optional_float(op, key, context)? {
        Some(v) => Ok(v),
        None => Err(LayoutBridgeError::MissingAttribute {
            op: op.name.clone(),
            attr: key.to_string(),
        }),
    }
}

fn dict_field<'a>(
    op: &'a Operation,
    key: &str,
) -> Result<Option<&'a BTreeMap<String, Attr>>, LayoutBridgeError> {
    match op.attrs.get(key) {
        None => Ok(None),
        Some(Attr::Dict(map)) => Ok(Some(map)),
        Some(_) => Err(LayoutBridgeError::InvalidAttribute {
            op: op.name.clone(),
            attr: key.to_string(),
            message: "expected dictionary".to_string(),
        }),
    }
}

fn parse_size_map(
    op: &Operation,
    attr_name: &str,
    map: &BTreeMap<String, Attr>,
) -> Result<(f64, f64), LayoutBridgeError> {
    let width = match map.get("width") {
        Some(Attr::Float(v)) if v.is_finite() => *v,
        Some(Attr::Float(_)) => {
            return Err(LayoutBridgeError::NonFinite {
                context: format!("{}.{attr_name}.width", op.id_label()),
            });
        }
        Some(_) => {
            return Err(LayoutBridgeError::InvalidAttribute {
                op: op.name.clone(),
                attr: format!("{attr_name}.width"),
                message: "expected f64".to_string(),
            });
        }
        None => {
            return Err(LayoutBridgeError::MissingAttribute {
                op: op.name.clone(),
                attr: format!("{attr_name}.width"),
            });
        }
    };
    let height = match map.get("height") {
        Some(Attr::Float(v)) if v.is_finite() => *v,
        Some(Attr::Float(_)) => {
            return Err(LayoutBridgeError::NonFinite {
                context: format!("{}.{attr_name}.height", op.id_label()),
            });
        }
        Some(_) => {
            return Err(LayoutBridgeError::InvalidAttribute {
                op: op.name.clone(),
                attr: format!("{attr_name}.height"),
                message: "expected f64".to_string(),
            });
        }
        None => {
            return Err(LayoutBridgeError::MissingAttribute {
                op: op.name.clone(),
                attr: format!("{attr_name}.height"),
            });
        }
    };
    Ok((width, height))
}

impl Operation {
    fn id_label(&self) -> String {
        match self.attrs.get("id") {
            Some(Attr::Str(s)) => format!("{} '{s}'", self.name),
            _ => self.name.clone(),
        }
    }
}

fn point_from_attr(attr: &Attr) -> Option<Point> {
    let Attr::Dict(map) = attr else {
        return None;
    };
    match (map.get("x"), map.get("y")) {
        (Some(Attr::Float(x)), Some(Attr::Float(y))) => Some(Point::new(*x, *y)),
        _ => None,
    }
}

fn point_to_attr(point: Point) -> Attr {
    attr_dict(vec![
        ("x".to_string(), Attr::float(point.x)),
        ("y".to_string(), Attr::float(point.y)),
    ])
}

fn box_to_attr(x: f64, y: f64, width: f64, height: f64) -> Attr {
    attr_dict(vec![
        ("x".to_string(), Attr::float(x)),
        ("y".to_string(), Attr::float(y)),
        ("w".to_string(), Attr::float(width)),
        ("h".to_string(), Attr::float(height)),
    ])
}

fn size_to_attr(width: f64, height: f64) -> Attr {
    attr_dict(vec![
        ("width".to_string(), Attr::float(width)),
        ("height".to_string(), Attr::float(height)),
    ])
}

fn ports_to_metadata(ports: &[LayoutPort]) -> Option<Attr> {
    if ports.is_empty() {
        return None;
    }
    let items = ports
        .iter()
        .map(|port| {
            let mut entries = vec![("n".to_string(), Attr::str(port.name.clone()))];
            if let Some(compass) = &port.compass {
                entries.push(("compass".to_string(), Attr::str(compass.clone())));
            }
            attr_dict(entries)
        })
        .collect();
    Some(attr_dict(vec![(
        META_PORTS.to_string(),
        Attr::Array(items),
    )]))
}

fn port_to_attr(port: &LayoutPort) -> Attr {
    let mut entries = vec![("n".to_string(), Attr::str(port.name.clone()))];
    if let Some(compass) = &port.compass {
        entries.push(("compass".to_string(), Attr::str(compass.clone())));
    }
    attr_dict(entries)
}

fn parse_port_dict(
    op: &Operation,
    map: &BTreeMap<String, Attr>,
    context: &str,
) -> Result<LayoutPort, LayoutBridgeError> {
    let name = match map.get("n") {
        Some(Attr::Str(s)) => s.clone(),
        Some(_) => {
            return Err(LayoutBridgeError::InvalidAttribute {
                op: op.name.clone(),
                attr: format!("{context}.n"),
                message: "expected string".to_string(),
            });
        }
        None => {
            return Err(LayoutBridgeError::MissingAttribute {
                op: op.name.clone(),
                attr: format!("{context}.n"),
            });
        }
    };
    let compass = match map.get("compass") {
        None => None,
        Some(Attr::Str(s)) => Some(s.clone()),
        Some(_) => {
            return Err(LayoutBridgeError::InvalidAttribute {
                op: op.name.clone(),
                attr: format!("{context}.compass"),
                message: "expected string".to_string(),
            });
        }
    };
    Ok(LayoutPort { name, compass })
}

fn parse_ports(op: &Operation) -> Result<Vec<LayoutPort>, LayoutBridgeError> {
    if let Some(metadata) = dict_field(op, "metadata")?
        && let Some(value) = metadata.get(META_PORTS)
    {
        let Attr::Array(items) = value else {
            return Err(LayoutBridgeError::InvalidAttribute {
                op: op.name.clone(),
                attr: format!("metadata.{META_PORTS}"),
                message: "expected list".to_string(),
            });
        };
        let mut ports = Vec::with_capacity(items.len());
        for (i, item) in items.iter().enumerate() {
            let Attr::Dict(map) = item else {
                return Err(LayoutBridgeError::InvalidAttribute {
                    op: op.name.clone(),
                    attr: format!("metadata.{META_PORTS}[{i}]"),
                    message: "expected dictionary".to_string(),
                });
            };
            ports.push(parse_port_dict(
                op,
                map,
                &format!("metadata.{META_PORTS}[{i}]"),
            )?);
        }
        if !ports.is_empty() {
            return Ok(ports);
        }
    }
    match dict_field(op, "ports")? {
        Some(map) => Ok(vec![parse_port_dict(op, map, "ports")?]),
        None => Ok(Vec::new()),
    }
}

fn parse_point_attr(op: &Operation, key: &str) -> Result<Option<Point>, LayoutBridgeError> {
    match op.attrs.get(key) {
        None => Ok(None),
        Some(attr) => {
            let Some(point) = point_from_attr(attr) else {
                return Err(LayoutBridgeError::InvalidAttribute {
                    op: op.name.clone(),
                    attr: key.to_string(),
                    message: "expected point {x: f64, y: f64}".to_string(),
                });
            };
            if !point.is_finite() {
                return Err(LayoutBridgeError::NonFinite {
                    context: format!("{}.{key}", op.id_label()),
                });
            }
            Ok(Some(point))
        }
    }
}

fn parse_points_attr(attr: &Attr, op: &Operation) -> Result<Vec<Point>, LayoutBridgeError> {
    let Attr::Array(items) = attr else {
        return Err(LayoutBridgeError::InvalidAttribute {
            op: op.name.clone(),
            attr: "spline.points".to_string(),
            message: "expected list of [x, y] pairs".to_string(),
        });
    };
    let mut points = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let Attr::Array(pair) = item else {
            return Err(LayoutBridgeError::InvalidAttribute {
                op: op.name.clone(),
                attr: format!("spline.points[{i}]"),
                message: "expected [x, y]".to_string(),
            });
        };
        let (Some(Attr::Float(x)), Some(Attr::Float(y))) = (pair.first(), pair.get(1)) else {
            return Err(LayoutBridgeError::InvalidAttribute {
                op: op.name.clone(),
                attr: format!("spline.points[{i}]"),
                message: "expected two f64 values".to_string(),
            });
        };
        let point = Point::new(*x, *y);
        if !point.is_finite() {
            return Err(LayoutBridgeError::NonFinite {
                context: format!("{}.spline.points[{i}]", op.id_label()),
            });
        }
        points.push(point);
    }
    Ok(points)
}

fn collect_ops<'a>(ops: &'a [Operation], out: &mut Vec<&'a Operation>) {
    for op in ops {
        out.push(op);
        for region in &op.regions {
            collect_ops(&region.ops, out);
        }
    }
}

fn verify_generated(module: &Module) -> Result<(), LayoutBridgeError> {
    verify_at_boundary(module).map_err(|errors| LayoutBridgeError::InvalidModule {
        message: errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; "),
    })
}

impl LayoutGraph {
    /// Check only finite geometry (sizes and edge-label dimensions).
    pub fn validate_finite(&self) -> Result<(), LayoutBridgeError> {
        for node in &self.nodes {
            if !node.width.is_finite() || !node.height.is_finite() {
                return Err(LayoutBridgeError::NonFinite {
                    context: format!("node '{}' size", node.id),
                });
            }
            for port in &node.ports {
                if port.name.is_empty() {
                    return Err(LayoutBridgeError::InvalidGraph {
                        message: format!("node '{}' has a port with an empty name", node.id),
                    });
                }
            }
        }
        for edge in &self.edges {
            if let Some(label) = &edge.label
                && (!label.width.is_finite() || !label.height.is_finite())
            {
                return Err(LayoutBridgeError::NonFinite {
                    context: format!("edge '{}' label size", edge.id),
                });
            }
        }
        Ok(())
    }

    /// Check finite values, unique ids, valid endpoints and parent references.
    pub fn validate(&self) -> Result<(), LayoutBridgeError> {
        self.validate_finite()?;
        let mut node_ids = BTreeSet::new();
        for node in &self.nodes {
            if !node_ids.insert(node.id.as_str()) {
                return Err(LayoutBridgeError::DuplicateNode {
                    id: node.id.clone(),
                });
            }
        }
        let mut cluster_ids = BTreeSet::new();
        for cluster in &self.clusters {
            if !cluster_ids.insert(cluster.id.as_str()) {
                return Err(LayoutBridgeError::DuplicateCluster {
                    id: cluster.id.clone(),
                });
            }
        }
        let mut edge_ids = BTreeSet::new();
        for edge in &self.edges {
            if !edge_ids.insert(edge.id.as_str()) {
                return Err(LayoutBridgeError::DuplicateEdge {
                    id: edge.id.clone(),
                });
            }
            for endpoint in [&edge.source, &edge.target] {
                if !node_ids.contains(endpoint.as_str()) && !cluster_ids.contains(endpoint.as_str())
                {
                    return Err(LayoutBridgeError::DanglingEndpoint {
                        edge: edge.id.clone(),
                        endpoint: endpoint.clone(),
                    });
                }
            }
        }
        for node in &self.nodes {
            if let Some(parent) = &node.parent
                && !node_ids.contains(parent.as_str())
                && !cluster_ids.contains(parent.as_str())
            {
                return Err(LayoutBridgeError::DanglingParent {
                    node: node.id.clone(),
                    parent: parent.clone(),
                });
            }
        }
        for cluster in &self.clusters {
            if let Some(parent) = &cluster.parent
                && !node_ids.contains(parent.as_str())
                && !cluster_ids.contains(parent.as_str())
            {
                return Err(LayoutBridgeError::DanglingParent {
                    node: cluster.id.clone(),
                    parent: parent.clone(),
                });
            }
        }
        Ok(())
    }

    /// Build a bridge graph from a Drawing IR module containing `diagram.*`
    /// operations.
    pub fn from_diagram_module(module: &Module) -> Result<LayoutGraph, LayoutBridgeError> {
        let mut ops = Vec::new();
        collect_ops(&module.ops, &mut ops);

        let mut value_ids: BTreeMap<ValueId, String> = BTreeMap::new();
        let mut nodes = Vec::new();
        let mut clusters = Vec::new();

        for op in &ops {
            if !has_interface(&op.name, OpInterfaceId::ElementOp) {
                continue;
            }
            match op_kind(&op.name) {
                Some(OpKind::DiagramNode) => {
                    let id = required_str(op, "id")?;
                    if let Some((value, _)) = op.results.first() {
                        value_ids.insert(*value, id.clone());
                    }
                    let parent = optional_str(op, "parent_id")?;
                    let label = optional_str(op, "label")?.or_else(|| {
                        crate::semantics::dot_node_attribute(op, "label").map(str::to_string)
                    });
                    let (width, height) = if let Some(map) = dict_field(op, "size")? {
                        parse_size_map(op, "size", map)?
                    } else if let Some(map) = dict_field(op, "geometry")? {
                        let width = match map.get("width") {
                            Some(Attr::Float(v)) if v.is_finite() => *v,
                            Some(Attr::Float(_)) => {
                                return Err(LayoutBridgeError::NonFinite {
                                    context: format!("diagram.node '{id}' geometry.width"),
                                });
                            }
                            Some(_) => {
                                return Err(LayoutBridgeError::InvalidAttribute {
                                    op: op.name.clone(),
                                    attr: "geometry.width".to_string(),
                                    message: "expected f64".to_string(),
                                });
                            }
                            None => 0.0,
                        };
                        let height = match map.get("height") {
                            Some(Attr::Float(v)) if v.is_finite() => *v,
                            Some(Attr::Float(_)) => {
                                return Err(LayoutBridgeError::NonFinite {
                                    context: format!("diagram.node '{id}' geometry.height"),
                                });
                            }
                            Some(_) => {
                                return Err(LayoutBridgeError::InvalidAttribute {
                                    op: op.name.clone(),
                                    attr: "geometry.height".to_string(),
                                    message: "expected f64".to_string(),
                                });
                            }
                            None => 0.0,
                        };
                        (width, height)
                    } else if let (Some(width), Some(height)) = (
                        crate::semantics::dot_node_attribute(op, "width")
                            .and_then(|v| v.trim().parse::<f64>().ok())
                            .filter(|v| v.is_finite()),
                        crate::semantics::dot_node_attribute(op, "height")
                            .and_then(|v| v.trim().parse::<f64>().ok())
                            .filter(|v| v.is_finite()),
                    ) {
                        (width, height)
                    } else {
                        (0.0, 0.0)
                    };
                    let ports = parse_ports(op)?;
                    nodes.push(LayoutNode {
                        id,
                        parent,
                        width,
                        height,
                        label,
                        ports,
                    });
                }
                Some(OpKind::DiagramCluster) => {
                    let id = required_str(op, "id")?;
                    if let Some((value, _)) = op.results.first() {
                        value_ids.insert(*value, id.clone());
                    }
                    clusters.push(LayoutCluster {
                        id,
                        parent: optional_str(op, "parent_id")?,
                        label: optional_str(op, "label")?,
                    });
                }
                _ => {}
            }
        }

        let mut edges = Vec::new();
        for op in &ops {
            if !has_interface(&op.name, OpInterfaceId::ElementOp)
                || !matches!(op_kind(&op.name), Some(OpKind::DiagramEdge))
            {
                continue;
            }
            let id = required_str(op, "id")?;
            let source = op
                .operands
                .first()
                .and_then(|value| value_ids.get(value))
                .cloned()
                .ok_or_else(|| LayoutBridgeError::MissingAttribute {
                    op: op.name.clone(),
                    attr: "tail".to_string(),
                })?;
            let target = op
                .operands
                .get(1)
                .and_then(|value| value_ids.get(value))
                .cloned()
                .ok_or_else(|| LayoutBridgeError::MissingAttribute {
                    op: op.name.clone(),
                    attr: "head".to_string(),
                })?;
            let name = optional_str(op, "name")?;
            let source_port = optional_str(op, "source_port")?;
            let target_port = optional_str(op, "target_port")?;
            let label = match optional_str(op, "label")?
                .or_else(|| crate::semantics::dot_edge_attribute(op, "label").map(str::to_string))
            {
                Some(text) => {
                    let (width, height) = dict_field(op, "metadata")?
                        .and_then(|map| map.get(META_LABEL_SIZE))
                        .and_then(|value| match value {
                            Attr::Dict(map) => {
                                parse_size_map(op, "metadata.ir_label_size", map).ok()
                            }
                            _ => None,
                        })
                        .unwrap_or((0.0, 0.0));
                    Some(LayoutEdgeLabel {
                        text,
                        width,
                        height,
                    })
                }
                None => None,
            };
            let routing_kind = dict_field(op, "metadata")?
                .and_then(|map| map.get(META_ROUTING_KIND))
                .and_then(|value| match value {
                    Attr::Str(s) => SplineKind::parse(s),
                    _ => None,
                });
            edges.push(LayoutEdge {
                id,
                source,
                target,
                name,
                label,
                source_port,
                target_port,
                routing_kind,
            });
        }

        let graph = LayoutGraph {
            nodes,
            edges,
            clusters,
        };
        graph.validate()?;
        Ok(graph)
    }

    /// Emit a verified Drawing IR module of `diagram.*` operations.
    pub fn to_diagram_module(&self) -> Result<Module, LayoutBridgeError> {
        self.validate()?;
        let mut next_ssa: ValueId = 0;
        let mut alloc = || {
            let id = next_ssa;
            next_ssa += 1;
            id
        };

        let doc_id = alloc();
        let mut ops = vec![
            Operation::new(OpKind::DiagramDocument.name())
                .with_attr("name", Attr::str("document"))
                .with_attr("kind", Attr::str("generic"))
                .with_attr("source_frontend", Attr::str("layout-bridge"))
                .with_region(vec![])
                .with_result(doc_id, Type::new(OpKind::DiagramDocument.name())),
        ];
        let page_ssa = alloc();
        ops.push(
            Operation::new(OpKind::DiagramPage.name())
                .with_attr("id", Attr::str("page"))
                .with_attr("document_id", Attr::str("document"))
                .with_result(page_ssa, Type::new(OpKind::DiagramPage.name())),
        );

        let mut node_values: BTreeMap<String, ValueId> = BTreeMap::new();
        let mut cluster_values: BTreeMap<String, ValueId> = BTreeMap::new();
        for cluster in &self.clusters {
            let ssa = alloc();
            cluster_values.insert(cluster.id.clone(), ssa);
            let mut op = Operation::new(OpKind::DiagramCluster.name())
                .with_attr("page_id", Attr::str("page"))
                .with_attr("id", Attr::str(cluster.id.clone()));
            if let Some(parent) = &cluster.parent {
                op = op.with_attr("parent_id", Attr::str(parent.clone()));
            }
            if let Some(label) = &cluster.label {
                op = op.with_attr("label", Attr::str(label.clone()));
            }
            ops.push(op.with_result(ssa, Type::new(OpKind::DiagramCluster.name())));
        }
        for node in &self.nodes {
            let ssa = alloc();
            node_values.insert(node.id.clone(), ssa);
            let mut op = Operation::new(OpKind::DiagramNode.name())
                .with_attr("page_id", Attr::str("page"))
                .with_attr("id", Attr::str(node.id.clone()))
                .with_attr("size", size_to_attr(node.width, node.height));
            if let Some(parent) = &node.parent {
                op = op.with_attr("parent_id", Attr::str(parent.clone()));
            }
            if let Some(label) = &node.label {
                op = op.with_attr("label", Attr::str(label.clone()));
            }
            if let Some(first) = node.ports.first() {
                op = op.with_attr("ports", port_to_attr(first));
            }
            if let Some(metadata) = ports_to_metadata(&node.ports) {
                op = op.with_attr("metadata", metadata);
            }
            ops.push(op.with_result(ssa, Type::new(OpKind::DiagramNode.name())));
        }
        for edge in &self.edges {
            let ssa = alloc();
            let endpoint =
                |id: &str, attr: &str| -> Result<(ValueId, &'static str), LayoutBridgeError> {
                    if let Some(value) = node_values.get(id) {
                        return Ok((*value, OpKind::DiagramNode.name()));
                    }
                    if let Some(value) = cluster_values.get(id) {
                        return Ok((*value, OpKind::DiagramCluster.name()));
                    }
                    Err(LayoutBridgeError::DanglingEndpoint {
                        edge: edge.id.clone(),
                        endpoint: format!("{attr}:{id}"),
                    })
                };
            let (tail, tail_ty) = endpoint(&edge.source, "source")?;
            let (head, head_ty) = endpoint(&edge.target, "target")?;
            let mut op = Operation::new(OpKind::DiagramEdge.name())
                .with_attr("page_id", Attr::str("page"))
                .with_attr("id", Attr::str(edge.id.clone()))
                .with_operand(tail, Type::new(tail_ty))
                .with_operand(head, Type::new(head_ty));
            if let Some(name) = &edge.name {
                op = op.with_attr("name", Attr::str(name.clone()));
            }
            if let Some(port) = &edge.source_port {
                op = op.with_attr("source_port", Attr::str(port.clone()));
            }
            if let Some(port) = &edge.target_port {
                op = op.with_attr("target_port", Attr::str(port.clone()));
            }
            if let Some(label) = &edge.label {
                op = op.with_attr("label", Attr::str(label.text.clone()));
                let mut meta = vec![(
                    META_LABEL_SIZE.to_string(),
                    size_to_attr(label.width, label.height),
                )];
                if let Some(kind) = edge.routing_kind {
                    meta.push((META_ROUTING_KIND.to_string(), Attr::str(kind.as_str())));
                }
                op = op.with_attr("metadata", attr_dict(meta));
            } else if let Some(kind) = edge.routing_kind {
                op = op.with_attr(
                    "metadata",
                    attr_dict(vec![(
                        META_ROUTING_KIND.to_string(),
                        Attr::str(kind.as_str()),
                    )]),
                );
            }
            ops.push(op.with_result(ssa, Type::new(OpKind::DiagramEdge.name())));
        }

        let module = Module::new(ops);
        verify_generated(&module)?;
        Ok(module)
    }
}

impl LayoutResult {
    /// Success requires every output coordinate/dimension to be finite.
    pub fn validate_finite(&self) -> Result<(), LayoutBridgeError> {
        if !self.graph_size.is_finite() {
            return Err(LayoutBridgeError::NonFinite {
                context: "graph_size".to_string(),
            });
        }
        for node in &self.nodes {
            if !node.x.is_finite()
                || !node.y.is_finite()
                || !node.width.is_finite()
                || !node.height.is_finite()
            {
                return Err(LayoutBridgeError::NonFinite {
                    context: format!("placed node '{}'", node.id),
                });
            }
            if let Some(point) = node.xlabel_pos
                && !point.is_finite()
            {
                return Err(LayoutBridgeError::NonFinite {
                    context: format!("placed node '{}' xlabel_pos", node.id),
                });
            }
        }
        for edge in &self.edges {
            for (i, point) in edge.points.iter().enumerate() {
                if !point.is_finite() {
                    return Err(LayoutBridgeError::NonFinite {
                        context: format!("placed edge '{}' point[{i}]", edge.id),
                    });
                }
            }
            for (name, point) in [
                ("label_pos", edge.label_pos),
                ("head_label_pos", edge.head_label_pos),
                ("tail_label_pos", edge.tail_label_pos),
                ("xlabel_pos", edge.xlabel_pos),
            ] {
                if let Some(point) = point
                    && !point.is_finite()
                {
                    return Err(LayoutBridgeError::NonFinite {
                        context: format!("placed edge '{}' {name}", edge.id),
                    });
                }
            }
        }
        for cluster in &self.clusters {
            if !cluster.x.is_finite()
                || !cluster.y.is_finite()
                || !cluster.width.is_finite()
                || !cluster.height.is_finite()
            {
                return Err(LayoutBridgeError::NonFinite {
                    context: format!("placed cluster '{}'", cluster.id),
                });
            }
            if let Some(point) = cluster.label_pos
                && !point.is_finite()
            {
                return Err(LayoutBridgeError::NonFinite {
                    context: format!("placed cluster '{}' label_pos", cluster.id),
                });
            }
            if let Some(size) = cluster.label_size
                && (!size.width.is_finite() || !size.height.is_finite())
            {
                return Err(LayoutBridgeError::NonFinite {
                    context: format!("placed cluster '{}' label_size", cluster.id),
                });
            }
        }
        Ok(())
    }

    /// Check finite geometry and unique ids.
    pub fn validate(&self) -> Result<(), LayoutBridgeError> {
        self.validate_finite()?;
        let mut nodes = BTreeSet::new();
        for node in &self.nodes {
            if !nodes.insert(node.id.as_str()) {
                return Err(LayoutBridgeError::DuplicateNode {
                    id: node.id.clone(),
                });
            }
        }
        let mut edges = BTreeSet::new();
        for edge in &self.edges {
            if !edges.insert(edge.id.as_str()) {
                return Err(LayoutBridgeError::DuplicateEdge {
                    id: edge.id.clone(),
                });
            }
        }
        let mut clusters = BTreeSet::new();
        for cluster in &self.clusters {
            if !clusters.insert(cluster.id.as_str()) {
                return Err(LayoutBridgeError::DuplicateCluster {
                    id: cluster.id.clone(),
                });
            }
        }
        Ok(())
    }

    /// Build a layout result from a Drawing IR module containing `layout.*`
    /// operations.  `layout.node` top-left `x`/`y` are converted to center
    /// coordinates for `PlacedNode`.
    pub fn from_layout_module(module: &Module) -> Result<LayoutResult, LayoutBridgeError> {
        let mut ops = Vec::new();
        collect_ops(&module.ops, &mut ops);
        let mut graph_size = Point::default();
        let mut nodes = Vec::new();
        let mut edges = Vec::new();
        let mut clusters = Vec::new();

        for op in &ops {
            if !has_interface(&op.name, OpInterfaceId::GeometricOp) {
                continue;
            }
            match op_kind(&op.name) {
                Some(OpKind::LayoutGraph) => {
                    if let Some(map) = dict_field(op, "graph_size")? {
                        let (width, height) = parse_size_map(op, "graph_size", map)?;
                        graph_size = Point::new(width, height);
                    }
                }
                Some(OpKind::LayoutNode) => {
                    let id = required_str(op, "id")?;
                    let x = required_float(op, "x", &format!("layout.node '{id}'"))?;
                    let y = required_float(op, "y", &format!("layout.node '{id}'"))?;
                    let width = required_float(op, "width", &format!("layout.node '{id}'"))?;
                    let height = required_float(op, "height", &format!("layout.node '{id}'"))?;
                    let xlabel_pos = parse_point_attr(op, "xlabel_pos")?;
                    let ports = parse_ports(op)?;
                    nodes.push(PlacedNode {
                        id,
                        x: x + width / 2.0,
                        y: y + height / 2.0,
                        width,
                        height,
                        xlabel_pos,
                        ports,
                    });
                }
                Some(OpKind::LayoutEdge) => {
                    let id = required_str(op, "id")?;
                    let mut points = Vec::new();
                    let mut routing_kind = match optional_str(op, "routing_kind")? {
                        Some(s) => SplineKind::parse(&s),
                        None => None,
                    };
                    if let Some(map) = dict_field(op, "spline")? {
                        if let Some(value) = map.get("points") {
                            points = parse_points_attr(value, op)?;
                        }
                        if routing_kind.is_none()
                            && let Some(Attr::Str(s)) = map.get("kind")
                        {
                            routing_kind = SplineKind::parse(s);
                        }
                    }
                    let metadata = dict_field(op, "metadata")?;
                    let source_port = match metadata.and_then(|m| m.get(META_SOURCE_PORT)) {
                        Some(Attr::Str(s)) => Some(s.clone()),
                        _ => None,
                    };
                    let target_port = match metadata.and_then(|m| m.get(META_TARGET_PORT)) {
                        Some(Attr::Str(s)) => Some(s.clone()),
                        _ => None,
                    };
                    edges.push(PlacedEdge {
                        id,
                        points,
                        label_pos: parse_point_attr(op, "label_pos")?,
                        head_label_pos: parse_point_attr(op, "head_label_pos")?,
                        tail_label_pos: parse_point_attr(op, "tail_label_pos")?,
                        xlabel_pos: parse_point_attr(op, "xlabel_pos")?,
                        routing_kind,
                        source_port,
                        target_port,
                    });
                }
                Some(OpKind::LayoutCluster) => {
                    let id = required_str(op, "id")?;
                    let path = optional_str(op, "path")?;
                    let bbox = dict_field(op, "bbox")?.ok_or_else(|| {
                        LayoutBridgeError::MissingAttribute {
                            op: op.name.clone(),
                            attr: "bbox".to_string(),
                        }
                    })?;
                    let x = match bbox.get("x") {
                        Some(Attr::Float(v)) => *v,
                        _ => {
                            return Err(LayoutBridgeError::InvalidAttribute {
                                op: op.name.clone(),
                                attr: "bbox.x".to_string(),
                                message: "expected f64".to_string(),
                            });
                        }
                    };
                    let y = match bbox.get("y") {
                        Some(Attr::Float(v)) => *v,
                        _ => {
                            return Err(LayoutBridgeError::InvalidAttribute {
                                op: op.name.clone(),
                                attr: "bbox.y".to_string(),
                                message: "expected f64".to_string(),
                            });
                        }
                    };
                    let width = match bbox.get("w") {
                        Some(Attr::Float(v)) => *v,
                        _ => {
                            return Err(LayoutBridgeError::InvalidAttribute {
                                op: op.name.clone(),
                                attr: "bbox.w".to_string(),
                                message: "expected f64".to_string(),
                            });
                        }
                    };
                    let height = match bbox.get("h") {
                        Some(Attr::Float(v)) => *v,
                        _ => {
                            return Err(LayoutBridgeError::InvalidAttribute {
                                op: op.name.clone(),
                                attr: "bbox.h".to_string(),
                                message: "expected f64".to_string(),
                            });
                        }
                    };
                    let label_pos = parse_point_attr(op, "label_pos")?;
                    let label_size = dict_field(op, "label_dimen")?
                        .map(|map| {
                            parse_size_map(op, "label_dimen", map)
                                .map(|(width, height)| LayoutSize { width, height })
                        })
                        .transpose()?;
                    clusters.push(PlacedCluster {
                        id,
                        path,
                        x,
                        y,
                        width,
                        height,
                        label_pos,
                        label_size,
                    });
                }
                _ => {}
            }
        }

        let result = LayoutResult {
            nodes,
            edges,
            clusters,
            graph_size,
        };
        result.validate()?;
        Ok(result)
    }

    /// Emit a verified Drawing IR module of `layout.*` operations.  Center
    /// coordinates are converted to top-left `layout.node` `x`/`y`.
    pub fn to_layout_module(&self) -> Result<Module, LayoutBridgeError> {
        self.validate()?;
        let mut next_ssa: ValueId = 1;
        let mut alloc = || {
            let id = next_ssa;
            next_ssa += 1;
            id
        };
        let mut children = Vec::new();

        for cluster in &self.clusters {
            let ssa = alloc();
            let mut op = Operation::new(OpKind::LayoutCluster.name())
                .with_attr("id", Attr::str(cluster.id.clone()))
                .with_attr(
                    "bbox",
                    box_to_attr(cluster.x, cluster.y, cluster.width, cluster.height),
                );
            if let Some(path) = &cluster.path {
                op = op.with_attr("path", Attr::str(path.clone()));
            }
            if let Some(point) = cluster.label_pos {
                op = op.with_attr("label_pos", point_to_attr(point));
            }
            if let Some(size) = cluster.label_size {
                op = op.with_attr("label_dimen", size_to_attr(size.width, size.height));
            }
            children.push(op.with_result(ssa, Type::new(OpKind::LayoutCluster.name())));
        }
        for node in &self.nodes {
            let ssa = alloc();
            let mut op = Operation::new(OpKind::LayoutNode.name())
                .with_attr("id", Attr::str(node.id.clone()))
                .with_attr("x", Attr::float(node.x - node.width / 2.0))
                .with_attr("y", Attr::float(node.y - node.height / 2.0))
                .with_attr("width", Attr::float(node.width))
                .with_attr("height", Attr::float(node.height));
            if let Some(point) = node.xlabel_pos {
                op = op.with_attr("xlabel_pos", point_to_attr(point));
            }
            if let Some(metadata) = ports_to_metadata(&node.ports) {
                op = op.with_attr("metadata", metadata);
            }
            children.push(op.with_result(ssa, Type::new(OpKind::LayoutNode.name())));
        }
        for edge in &self.edges {
            let ssa = alloc();
            let mut op = Operation::new(OpKind::LayoutEdge.name())
                .with_attr("id", Attr::str(edge.id.clone()));
            if !edge.points.is_empty() || edge.routing_kind.is_some() {
                let points = Attr::Array(
                    edge.points
                        .iter()
                        .map(|point| Attr::Array(vec![Attr::float(point.x), Attr::float(point.y)]))
                        .collect(),
                );
                let mut spline = vec![("points".to_string(), points)];
                if let Some(kind) = edge.routing_kind {
                    spline.push(("kind".to_string(), Attr::str(kind.as_str())));
                }
                op = op.with_attr("spline", attr_dict(spline));
            }
            if let Some(kind) = edge.routing_kind {
                op = op.with_attr("routing_kind", Attr::str(kind.as_str()));
            }
            for (key, point) in [
                ("label_pos", edge.label_pos),
                ("head_label_pos", edge.head_label_pos),
                ("tail_label_pos", edge.tail_label_pos),
                ("xlabel_pos", edge.xlabel_pos),
            ] {
                if let Some(point) = point {
                    op = op.with_attr(key, point_to_attr(point));
                }
            }
            let mut meta = Vec::new();
            if let Some(port) = &edge.source_port {
                meta.push((META_SOURCE_PORT.to_string(), Attr::str(port.clone())));
            }
            if let Some(port) = &edge.target_port {
                meta.push((META_TARGET_PORT.to_string(), Attr::str(port.clone())));
            }
            if !meta.is_empty() {
                op = op.with_attr("metadata", attr_dict(meta));
            }
            children.push(op.with_result(ssa, Type::new(OpKind::LayoutEdge.name())));
        }

        let graph_ssa = 0;
        let module = Module::new(vec![
            Operation::new(OpKind::LayoutGraph.name())
                .with_attr("engine", Attr::str("nop1"))
                .with_attr("engine_version", Attr::str("1"))
                .with_attr("options", Attr::Dict(BTreeMap::new()))
                .with_attr(
                    "graph_size",
                    size_to_attr(self.graph_size.x, self.graph_size.y),
                )
                .with_region(children)
                .with_result(graph_ssa, Type::new(OpKind::LayoutGraph.name())),
        ]);
        verify_generated(&module)?;
        Ok(module)
    }
}
