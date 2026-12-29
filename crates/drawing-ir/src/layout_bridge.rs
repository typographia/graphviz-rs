//! Bridge between the canonical layout problem/result types and the Drawing
//! IR `diagram.*` / `layout.*` dialects.
//!
//! Units and conventions:
//! - All geometry is in logical points (`pt`: 1 unit = 1/72 inch), origin at
//!   the top-left corner of the page, `+x` right, `+y` down.
//! - `PlacedNode.x` / `PlacedNode.y` are **center** coordinates.  The Drawing
//!   IR bridge converts them to/from the top-left `layout.node` `x`/`y`
//!   attributes by subtracting/adding half the node size.  `PlacedCluster`
//!   boxes and `LayoutResult::graph_size` are stored as top-left origin +
//!   width/height, matching Drawing IR `box` and `size` structs.
//! - Graphviz / IR v2 additive fields are carried alongside the core fields:
//!   node ports, edge source/target ports and routing kind, edge spline points
//!   plus all label anchor positions, and cluster boxes/labels.  Where Drawing
//!   IR has no first-class attribute, the bridge uses the open `metadata`
//!   struct with documented `ir_*` keys.
//!
//! The concrete layout types live in [`crate::layout_problem`]; this module
//! only holds the IR translation helpers, engine options and error vocabulary.

use crate::ir::{ContainerView, StorageModule};
use crate::layout_problem::{
    ConstraintTarget, ConstraintValue, CsrRange, LayoutConstraint, LayoutEndpoint, LayoutLabel,
    LayoutPort, LayoutProblem, LayoutResult, LayoutSize, PlacedCluster, PlacedEdge, PlacedNode,
    Point, ProblemCluster, ProblemEdge, ProblemNode, SplineKind,
};
use crate::model::{Attr, Module, Operation, Type, ValueId};
use crate::schema_gen::{OpInterfaceId, OpKind, has_interface, op_kind};
use crate::verify::{VerifiedModule, VerifyError};
use std::collections::BTreeMap;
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

fn invalid_module(errors: &[VerifyError]) -> LayoutBridgeError {
    LayoutBridgeError::InvalidModule {
        message: errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; "),
    }
}

fn verify_generated_owned(module: Module) -> Result<VerifiedModule<'static>, LayoutBridgeError> {
    VerifiedModule::verify(module).map_err(|errors| invalid_module(&errors))
}

/// Grid-family layout options carried by a D2 cluster's typed props.
///
/// D2 stores a container's `grid-rows`/`grid-columns`/gap properties in
/// `d2_cluster.props`; the grid engine reads them from the cluster's DOT graph
/// attributes, so the bridge forwards the grid-related subset to the problem.
fn cluster_layout_attrs(op: &Operation) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let Some(Attr::Dict(d2)) = op.attrs.get("d2_cluster") else {
        return out;
    };
    let Some(Attr::Dict(props)) = d2.get("props") else {
        return out;
    };
    for (key, value) in props {
        let grid = key.starts_with("grid-")
            || matches!(
                key.as_str(),
                "gap" | "horizontal-gap" | "vertical-gap" | "cell-label-pos" | "width" | "height"
                    | "label-width" | "label-height" | "icon"
            );
        if !grid {
            continue;
        }
        let rendered = match value {
            Attr::Str(text) if !text.trim().is_empty() => text.trim().to_string(),
            Attr::Int(n) => n.to_string(),
            Attr::Float(n) if n.is_finite() => n.to_string(),
            _ => continue,
        };
        out.insert(key.clone(), rendered);
    }
    out
}

impl LayoutProblem {
    /// Build a layout problem from chunk-backed diagram storage, verifying the
    /// chunks at the trust boundary with the generated chunk verifier instead
    /// of walking an owned attribute tree.
    pub fn from_diagram_storage(
        storage: &StorageModule,
    ) -> Result<LayoutProblem, LayoutBridgeError> {
        let verified = VerifiedModule::from_storage(storage)
            .map_err(|e| invalid_module(&e.into_verify_errors()))?;
        Self::from_diagram_module(verified.as_module())
    }

    /// Build a layout problem from a borrowed chunk container after chunk
    /// boundary verification.
    pub fn from_diagram_container(
        container: &ContainerView<'_>,
    ) -> Result<LayoutProblem, LayoutBridgeError> {
        let verified = VerifiedModule::from_container(container)
            .map_err(|e| invalid_module(&e.into_verify_errors()))?;
        Self::from_diagram_module(verified.as_module())
    }

    /// Build a layout problem directly from a Drawing IR module containing
    /// `diagram.*` operations.
    pub fn from_diagram_module(module: &Module) -> Result<LayoutProblem, LayoutBridgeError> {
        let mut ops = Vec::new();
        collect_ops(&module.ops, &mut ops);

        let mut value_ids: BTreeMap<ValueId, String> = BTreeMap::new();
        let mut nodes = Vec::new();
        let mut clusters = Vec::new();
        let mut cluster_ops: Vec<&Operation> = Vec::new();
        let mut ports = Vec::new();
        let mut raw_node_parents: Vec<Option<String>> = Vec::new();
        let mut raw_cluster_parents: Vec<Option<String>> = Vec::new();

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
                    let (width, height) = node_size_from_op(op, &id)?;
                    let parsed_ports = parse_ports(op)?;
                    let start = ports.len();
                    ports.extend(parsed_ports.iter().cloned());
                    nodes.push(ProblemNode {
                        id,
                        parent: None,
                        parent_node: None,
                        width,
                        height,
                        label: label.map(LayoutLabel::text),
                        ports: CsrRange::new(start, parsed_ports.len()),
                    });
                    raw_node_parents.push(parent);
                }
                Some(OpKind::DiagramCluster) => {
                    let id = required_str(op, "id")?;
                    if let Some((value, _)) = op.results.first() {
                        value_ids.insert(*value, id.clone());
                    }
                    let parent = optional_str(op, "parent_id")?;
                    clusters.push(ProblemCluster {
                        attrs: cluster_layout_attrs(op),
                        id,
                        parent: None,
                        label: optional_str(op, "label")?.map(LayoutLabel::text),
                    });
                    cluster_ops.push(op);
                    raw_cluster_parents.push(parent);
                }
                _ => {}
            }
        }

        let node_index: BTreeMap<String, u32> = nodes
            .iter()
            .enumerate()
            .map(|(i, node)| (node.id.clone(), i as u32))
            .collect();
        let cluster_index: BTreeMap<String, u32> = clusters
            .iter()
            .enumerate()
            .map(|(i, cluster)| (cluster.id.clone(), i as u32))
            .collect();
        for (i, parent) in raw_node_parents.into_iter().enumerate() {
            let Some(parent) = parent else { continue };
            if let Some(&ci) = cluster_index.get(parent.as_str()) {
                nodes[i].parent = Some(ci);
            } else if let Some(&ni) = node_index.get(parent.as_str()) {
                nodes[i].parent_node = Some(ni);
            } else {
                return Err(LayoutBridgeError::DanglingParent {
                    node: nodes[i].id.clone(),
                    parent,
                });
            }
        }
        for (i, parent) in raw_cluster_parents.into_iter().enumerate() {
            let Some(parent) = parent else { continue };
            if let Some(&ci) = cluster_index.get(parent.as_str()) {
                clusters[i].parent = Some(ci);
            } else {
                return Err(LayoutBridgeError::DanglingParent {
                    node: clusters[i].id.clone(),
                    parent,
                });
            }
        }
        // D2 container labels use a nesting-level font size; the grid engine
        // measures container labels from the cluster graph font, so publish
        // the effective size on D2 clusters.
        for (i, op) in cluster_ops.iter().enumerate() {
            if !op.attrs.contains_key("d2_cluster") {
                continue;
            }
            let mut depth = 1u32;
            let mut current = clusters[i].parent;
            while let Some(parent) = current {
                depth += 1;
                current = clusters[parent as usize].parent;
            }
            let size = op
                .attrs
                .get("style")
                .and_then(|style| match style {
                    Attr::Dict(map) => map.get("font-size"),
                    _ => None,
                })
                .and_then(|value| match value {
                    Attr::Float(v) if v.is_finite() && *v > 0.0 => Some(*v),
                    Attr::Int(v) if *v > 0 => Some(*v as f64),
                    Attr::Str(text) => text.trim().parse::<f64>().ok().filter(|v| *v > 0.0),
                    _ => None,
                })
                .unwrap_or(match depth {
                    1 => 28.0,
                    2 => 24.0,
                    3 => 20.0,
                    _ => 16.0,
                });
            clusters[i]
                .attrs
                .insert("fontsize".to_string(), size.to_string());
            clusters[i]
                .attrs
                .insert("fontname".to_string(), "Source Sans Pro".to_string());
        }
        let node_ref_index: BTreeMap<&str, u32> =
            node_index.iter().map(|(k, v)| (k.as_str(), *v)).collect();
        let cluster_ref_index: BTreeMap<&str, u32> = cluster_index
            .iter()
            .map(|(k, v)| (k.as_str(), *v))
            .collect();

        let mut edges = Vec::new();
        let mut constraints = Vec::new();
        for op in &ops {
            if !has_interface(&op.name, OpInterfaceId::ElementOp)
                || !matches!(op_kind(&op.name), Some(OpKind::DiagramEdge))
            {
                continue;
            }
            let id = required_str(op, "id")?;
            let source = endpoint_from_operand(
                op.operands.first().copied(),
                &value_ids,
                &node_ref_index,
                &cluster_ref_index,
                &id,
            )?;
            let target = endpoint_from_operand(
                op.operands.get(1).copied(),
                &value_ids,
                &node_ref_index,
                &cluster_ref_index,
                &id,
            )?;
            let name = optional_str(op, "name")?;
            let source_port = optional_str(op, "source_port")?;
            let target_port = optional_str(op, "target_port")?;
            let label_text = optional_str(op, "label")?
                .or_else(|| crate::semantics::dot_edge_attribute(op, "label").map(str::to_string));
            let label_size = dict_field(op, "metadata")?
                .and_then(|map| map.get(META_LABEL_SIZE))
                .and_then(|value| match value {
                    Attr::Dict(map) => parse_size_map(op, "metadata.ir_label_size", map).ok(),
                    _ => None,
                });
            let label = match (label_text, label_size) {
                (Some(text), size) => {
                    let (width, height) = size.unwrap_or((0.0, 0.0));
                    Some(LayoutLabel {
                        text,
                        width,
                        height,
                    })
                }
                (None, Some((width, height)))
                    if width != 0.0 || height != 0.0 =>
                {
                    Some(LayoutLabel {
                        text: String::new(),
                        width,
                        height,
                    })
                }
                (None, _) => None,
            };
            let routing_kind = dict_field(op, "metadata")?
                .and_then(|map| map.get(META_ROUTING_KIND))
                .and_then(|value| match value {
                    Attr::Str(s) => SplineKind::parse(s),
                    _ => None,
                });
            let edge_idx = edges.len() as u32;
            if let Some(map) = dict_field(op, "constraints")? {
                parse_constraints(op, map, ConstraintTarget::Edge(edge_idx), &mut constraints)?;
            }
            edges.push(ProblemEdge {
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

        let mut problem = LayoutProblem {
            nodes,
            edges,
            clusters,
            ports,
            constraints,
            ..LayoutProblem::default()
        };
        problem.validate()?;
        problem.rebuild_indexes();
        Ok(problem)
    }

    /// Emit a Drawing IR module of `diagram.*` operations as a verified token.
    pub fn to_verified_diagram_module(&self) -> Result<VerifiedModule<'static>, LayoutBridgeError> {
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

        let mut cluster_values: Vec<ValueId> = Vec::with_capacity(self.clusters.len());
        for cluster in &self.clusters {
            let ssa = alloc();
            cluster_values.push(ssa);
            let mut op = Operation::new(OpKind::DiagramCluster.name())
                .with_attr("page_id", Attr::str("page"))
                .with_attr("id", Attr::str(cluster.id.clone()));
            if let Some(parent) = cluster.parent {
                let parent_id = self
                    .clusters
                    .get(parent as usize)
                    .map(|c| c.id.clone())
                    .ok_or_else(|| LayoutBridgeError::DanglingParent {
                        node: cluster.id.clone(),
                        parent: format!("cluster#{parent}"),
                    })?;
                op = op.with_attr("parent_id", Attr::str(parent_id));
            }
            if let Some(label) = &cluster.label {
                op = op.with_attr("label", Attr::str(label.text.clone()));
            }
            ops.push(op.with_result(ssa, Type::new(OpKind::DiagramCluster.name())));
        }
        let mut node_values: Vec<ValueId> = Vec::with_capacity(self.nodes.len());
        for (i, node) in self.nodes.iter().enumerate() {
            let ssa = alloc();
            node_values.push(ssa);
            let mut op = Operation::new(OpKind::DiagramNode.name())
                .with_attr("page_id", Attr::str("page"))
                .with_attr("id", Attr::str(node.id.clone()))
                .with_attr("size", size_to_attr(node.width, node.height));
            if let Some(parent) = node.parent {
                let parent_id = self
                    .clusters
                    .get(parent as usize)
                    .map(|c| c.id.clone())
                    .ok_or_else(|| LayoutBridgeError::DanglingParent {
                        node: node.id.clone(),
                        parent: format!("cluster#{parent}"),
                    })?;
                op = op.with_attr("parent_id", Attr::str(parent_id));
            } else if let Some(parent) = node.parent_node {
                let parent_id = self
                    .nodes
                    .get(parent as usize)
                    .map(|n| n.id.clone())
                    .ok_or_else(|| LayoutBridgeError::DanglingParent {
                        node: node.id.clone(),
                        parent: format!("node#{parent}"),
                    })?;
                op = op.with_attr("parent_id", Attr::str(parent_id));
            }
            if let Some(label) = &node.label {
                op = op.with_attr("label", Attr::str(label.text.clone()));
            }
            let ports = self.node_ports(i);
            if let Some(first) = ports.first() {
                op = op.with_attr("ports", port_to_attr(first));
            }
            if let Some(metadata) = ports_to_metadata(ports) {
                op = op.with_attr("metadata", metadata);
            }
            ops.push(op.with_result(ssa, Type::new(OpKind::DiagramNode.name())));
        }
        for (edge_index, edge) in self.edges.iter().enumerate() {
            let ssa = alloc();
            let endpoint = |endpoint: LayoutEndpoint,
                            attr: &str|
             -> Result<(ValueId, &'static str), LayoutBridgeError> {
                match endpoint {
                    LayoutEndpoint::Node(i) => {
                        let value = node_values.get(i as usize).copied().ok_or_else(|| {
                            LayoutBridgeError::DanglingEndpoint {
                                edge: edge.id.clone(),
                                endpoint: format!("{attr}:node#{i}"),
                            }
                        })?;
                        Ok((value, OpKind::DiagramNode.name()))
                    }
                    LayoutEndpoint::Cluster(i) => {
                        let value = cluster_values.get(i as usize).copied().ok_or_else(|| {
                            LayoutBridgeError::DanglingEndpoint {
                                edge: edge.id.clone(),
                                endpoint: format!("{attr}:cluster#{i}"),
                            }
                        })?;
                        Ok((value, OpKind::DiagramCluster.name()))
                    }
                }
            };
            let (tail, tail_ty) = endpoint(edge.source, "source")?;
            let (head, head_ty) = endpoint(edge.target, "target")?;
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
            let mut constraint_map = BTreeMap::new();
            for constraint in self.edge_constraints(edge_index) {
                let value = match &constraint.value {
                    ConstraintValue::Str(v) => Attr::str(v.clone()),
                    ConstraintValue::Int(v) => Attr::int(*v),
                    ConstraintValue::Float(v) => Attr::float(*v),
                    ConstraintValue::Point(x, y) => point_to_attr(Point::new(*x, *y)),
                };
                constraint_map.insert(constraint.name.clone(), value);
            }
            if !constraint_map.is_empty() {
                op = op.with_attr("constraints", Attr::Dict(constraint_map));
            }
            ops.push(op.with_result(ssa, Type::new(OpKind::DiagramEdge.name())));
        }

        let module = Module::new(ops);
        verify_generated_owned(module)
    }

    /// Emit a verified Drawing IR module of `diagram.*` operations.
    pub fn to_diagram_module(&self) -> Result<Module, LayoutBridgeError> {
        self.to_verified_diagram_module()
            .map(VerifiedModule::into_module)
    }
}

fn node_size_from_op(op: &Operation, id: &str) -> Result<(f64, f64), LayoutBridgeError> {
    if let Some(map) = dict_field(op, "size")? {
        return parse_size_map(op, "size", map);
    }
    if let Some(map) = dict_field(op, "geometry")? {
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
        return Ok((width, height));
    }
    if let (Some(width), Some(height)) = (
        crate::semantics::dot_node_attribute(op, "width")
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite()),
        crate::semantics::dot_node_attribute(op, "height")
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite()),
    ) {
        return Ok((width, height));
    }
    Ok((0.0, 0.0))
}

fn endpoint_from_operand(
    operand: Option<ValueId>,
    value_ids: &BTreeMap<ValueId, String>,
    node_index: &BTreeMap<&str, u32>,
    cluster_index: &BTreeMap<&str, u32>,
    edge: &str,
) -> Result<LayoutEndpoint, LayoutBridgeError> {
    let endpoint = operand
        .and_then(|value| value_ids.get(&value))
        .cloned()
        .ok_or_else(|| LayoutBridgeError::MissingAttribute {
            op: "diagram.edge".to_string(),
            attr: "tail".to_string(),
        })?;
    if let Some(&i) = node_index.get(endpoint.as_str()) {
        return Ok(LayoutEndpoint::Node(i));
    }
    if let Some(&i) = cluster_index.get(endpoint.as_str()) {
        return Ok(LayoutEndpoint::Cluster(i));
    }
    Err(LayoutBridgeError::DanglingEndpoint {
        edge: edge.to_string(),
        endpoint,
    })
}

fn parse_constraints(
    op: &Operation,
    map: &BTreeMap<String, Attr>,
    target: ConstraintTarget,
    out: &mut Vec<LayoutConstraint>,
) -> Result<(), LayoutBridgeError> {
    for (key, attr) in map {
        let value = match attr {
            Attr::Str(s) => ConstraintValue::Str(s.clone()),
            Attr::Int(v) => ConstraintValue::Int(*v),
            Attr::Float(v) if v.is_finite() => ConstraintValue::Float(*v),
            Attr::Float(_) => {
                return Err(LayoutBridgeError::NonFinite {
                    context: format!("{} constraints.{key}", op.id_label()),
                });
            }
            _ => {
                return Err(LayoutBridgeError::InvalidAttribute {
                    op: op.name.clone(),
                    attr: format!("constraints.{key}"),
                    message: "expected str/i64/f64".to_string(),
                });
            }
        };
        out.push(LayoutConstraint {
            target,
            name: key.clone(),
            value,
        });
    }
    Ok(())
}

impl LayoutResult {
    /// Build a layout result from chunk-backed layout storage, verifying the
    /// chunks at the trust boundary with the generated chunk verifier.
    pub fn from_layout_storage(storage: &StorageModule) -> Result<LayoutResult, LayoutBridgeError> {
        let verified = VerifiedModule::from_storage(storage)
            .map_err(|e| invalid_module(&e.into_verify_errors()))?;
        Self::from_layout_module(verified.as_module())
    }

    /// Build a layout result from a borrowed chunk container after chunk
    /// boundary verification.
    pub fn from_layout_container(
        container: &ContainerView<'_>,
    ) -> Result<LayoutResult, LayoutBridgeError> {
        let verified = VerifiedModule::from_container(container)
            .map_err(|e| invalid_module(&e.into_verify_errors()))?;
        Self::from_layout_module(verified.as_module())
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

    /// Emit a Drawing IR module of `layout.*` operations as a verified token.
    /// Center coordinates are converted to top-left `layout.node` `x`/`y`.
    pub fn to_verified_layout_module(&self) -> Result<VerifiedModule<'static>, LayoutBridgeError> {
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
        verify_generated_owned(module)
    }

    /// Emit a verified Drawing IR module of `layout.*` operations.  Center
    /// coordinates are converted to top-left `layout.node` `x`/`y`.
    pub fn to_layout_module(&self) -> Result<Module, LayoutBridgeError> {
        self.to_verified_layout_module()
            .map(VerifiedModule::into_module)
    }
}
