//! ELK Layered layout engine aligned with elkjs 0.12.0 semantics.
//!
//! Independent five-phase layered implementation (cycle breaking, layering,
//! crossing minimization, node placement, orthogonal/polyline/spline routing)
//! with ELK option names and port constraints. Opt-in via layout-elk-layered;
//! never delegates to the Graphviz dot/layered pipeline.
use crate::cgraph::model::{AttrCat, Bezier, Graph, Spline};
use crate::common::shape::POINTS_PER_INCH;
use crate::layout::neato::router::RouterTables;
use crate::layout::{LayoutFailure, SuppliedCluster, SuppliedRoutes};
use std::cell::RefCell;
use std::collections::{BTreeMap, BinaryHeap, HashMap, VecDeque};

type Pt = (f64, f64);

#[derive(Clone, Copy, Debug)]
struct Rect {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}
impl Rect {
    fn from_center(c: Pt, w: f64, h: f64) -> Rect {
        Rect {
            x0: c.0 - w / 2.0,
            y0: c.1 - h / 2.0,
            x1: c.0 + w / 2.0,
            y1: c.1 + h / 2.0,
        }
    }
    fn width(self) -> f64 {
        self.x1 - self.x0
    }
    fn height(self) -> f64 {
        self.y1 - self.y0
    }
    fn expand(self, m: f64) -> Rect {
        Rect {
            x0: self.x0 - m,
            y0: self.y0 - m,
            x1: self.x1 + m,
            y1: self.y1 + m,
        }
    }
}

thread_local! {
    static PORT_ENDS: RefCell<Option<Vec<(String, String)>>> = const { RefCell::new(None) };
}
pub(crate) fn set_port_ends(ends: Vec<(String, String)>) {
    PORT_ENDS.with(|slot| *slot.borrow_mut() = Some(ends));
}
fn take_port_ends() -> Option<Vec<(String, String)>> {
    PORT_ENDS.with(|slot| slot.borrow_mut().take())
}
fn fail(msg: String) -> LayoutFailure {
    LayoutFailure::Aborted {
        message: msg.into(),
        anchor: "layout/elk-layered",
    }
}
fn opt_invalid(name: &str, raw: &str, allowed: &str) -> LayoutFailure {
    fail(format!(
        "elk-layered: {name} '{raw}' is not one of {allowed}"
    ))
}
fn opt_number(name: &str, raw: &str) -> Result<f64, LayoutFailure> {
    let t = raw.trim();
    match crate::common::strconv::c_strtod(t) {
        Some((v, used)) if used == t.len() && v.is_finite() && v >= 0.0 => Ok(v),
        _ => Err(fail(format!(
            "elk-layered: {name} '{raw}' is not a non-negative finite number"
        ))),
    }
}
fn opt_int(name: &str, raw: &str) -> Result<i64, LayoutFailure> {
    let t = raw.trim();
    crate::common::strconv::c_strtol(t)
        .ok_or_else(|| fail(format!("elk-layered: {name} '{raw}' is not an integer")))
}
fn opt_bool(raw: &str) -> bool {
    crate::common::map_bool(raw.trim())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Direction {
    Down,
    Up,
    Right,
    Left,
}
impl Direction {
    fn parse(raw: &str) -> Option<Direction> {
        Some(match raw.trim().to_ascii_uppercase().as_str() {
            "DOWN" | "TB" => Direction::Down,
            "UP" | "BT" => Direction::Up,
            "RIGHT" | "LR" => Direction::Right,
            "LEFT" | "RL" => Direction::Left,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EdgeRouting {
    Orthogonal,
    Polyline,
    Splines,
}
impl EdgeRouting {
    fn parse(raw: &str) -> Option<EdgeRouting> {
        Some(match raw.trim().to_ascii_uppercase().as_str() {
            "ORTHOGONAL" => EdgeRouting::Orthogonal,
            "POLYLINE" => EdgeRouting::Polyline,
            "SPLINES" | "SPLINE" => EdgeRouting::Splines,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum PortMode {
    #[default]
    Free,
    FixedSide,
    FixedOrder,
    FixedPos,
    FixedRatio,
}
impl PortMode {
    fn parse(raw: &str) -> Option<PortMode> {
        Some(match raw.trim().to_ascii_uppercase().as_str() {
            "FREE" => PortMode::Free,
            "FIXED_SIDE" => PortMode::FixedSide,
            "FIXED_ORDER" => PortMode::FixedOrder,
            "FIXED_POS" => PortMode::FixedPos,
            "FIXED_RATIO" => PortMode::FixedRatio,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CycleStrategy {
    Greedy,
    DepthFirst,
    SccConnectivity,
    BfsNodeOrder,
    ModelOrder,
    GreedyModelOrder,
}
impl CycleStrategy {
    fn parse(raw: &str) -> Option<CycleStrategy> {
        Some(match raw.trim().to_ascii_uppercase().as_str() {
            "GREEDY" => CycleStrategy::Greedy,
            "DEPTH_FIRST" | "DFS_NODE_ORDER" => CycleStrategy::DepthFirst,
            "SCC_CONNECTIVITY" | "SCC_NODE_TYPE" => CycleStrategy::SccConnectivity,
            "BFS_NODE_ORDER" => CycleStrategy::BfsNodeOrder,
            "MODEL_ORDER" => CycleStrategy::ModelOrder,
            "GREEDY_MODEL_ORDER" => CycleStrategy::GreedyModelOrder,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LayerStrategy {
    NetworkSimplex,
    LongestPath,
    LongestPathSource,
    CoffmanGraham,
    BfModelOrder,
    DfModelOrder,
}
impl LayerStrategy {
    fn parse(raw: &str) -> Option<LayerStrategy> {
        Some(match raw.trim().to_ascii_uppercase().as_str() {
            "NETWORK_SIMPLEX" => LayerStrategy::NetworkSimplex,
            "LONGEST_PATH" | "LONGEST_PATH_SINK" => LayerStrategy::LongestPath,
            "LONGEST_PATH_SOURCE" => LayerStrategy::LongestPathSource,
            "COFFMAN_GRAHAM" => LayerStrategy::CoffmanGraham,
            "BF_MODEL_ORDER" => LayerStrategy::BfModelOrder,
            "DF_MODEL_ORDER" => LayerStrategy::DfModelOrder,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CrossingStrategy {
    LayerSweep,
    MedianLayerSweep,
    None,
}
impl CrossingStrategy {
    fn parse(raw: &str) -> Option<CrossingStrategy> {
        Some(match raw.trim().to_ascii_uppercase().as_str() {
            "LAYER_SWEEP" => CrossingStrategy::LayerSweep,
            "MEDIAN_LAYER_SWEEP" => CrossingStrategy::MedianLayerSweep,
            "NONE" => CrossingStrategy::None,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlacementStrategy {
    BrandesKoepf,
    LinearSegments,
    Simple,
}
impl PlacementStrategy {
    fn parse(raw: &str) -> Option<PlacementStrategy> {
        Some(match raw.trim().to_ascii_uppercase().as_str() {
            "BRANDES_KOEPF" => PlacementStrategy::BrandesKoepf,
            "LINEAR_SEGMENTS" => PlacementStrategy::LinearSegments,
            "SIMPLE" => PlacementStrategy::Simple,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BkAlignment {
    None,
    LeftUp,
    RightUp,
    LeftDown,
    RightDown,
    Balanced,
}
impl BkAlignment {
    fn parse(raw: &str) -> Option<BkAlignment> {
        Some(match raw.trim().to_ascii_uppercase().as_str() {
            "NONE" => BkAlignment::None,
            "LEFTUP" => BkAlignment::LeftUp,
            "RIGHTUP" => BkAlignment::RightUp,
            "LEFTDOWN" => BkAlignment::LeftDown,
            "RIGHTDOWN" => BkAlignment::RightDown,
            "BALANCED" => BkAlignment::Balanced,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ModelOrderMode {
    None,
    NodesAndEdges,
    PreferEdges,
    PreferNodes,
}
impl ModelOrderMode {
    fn parse(raw: &str) -> Option<ModelOrderMode> {
        Some(match raw.trim().to_ascii_uppercase().as_str() {
            "NONE" => ModelOrderMode::None,
            "NODES_AND_EDGES" | "MODEL_ORDER" | "GROUP_MODEL_ORDER" => {
                ModelOrderMode::NodesAndEdges
            }
            "PREFER_EDGES" => ModelOrderMode::PreferEdges,
            "PREFER_NODES" | "INSIDE_PORT_SIDE_GROUPS" => ModelOrderMode::PreferNodes,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum PortSide {
    North,
    East,
    South,
    West,
    NorthEast,
    SouthEast,
    SouthWest,
    NorthWest,
}
impl PortSide {
    fn parse(raw: &str) -> Option<PortSide> {
        Some(match raw.trim().to_ascii_lowercase().as_str() {
            "n" | "north" | "top" => PortSide::North,
            "e" | "east" | "right" => PortSide::East,
            "s" | "south" | "bottom" => PortSide::South,
            "w" | "west" | "left" => PortSide::West,
            "ne" => PortSide::NorthEast,
            "se" => PortSide::SouthEast,
            "sw" => PortSide::SouthWest,
            "nw" => PortSide::NorthWest,
            _ => return None,
        })
    }
    fn is_corner(self) -> bool {
        matches!(
            self,
            PortSide::NorthEast | PortSide::SouthEast | PortSide::SouthWest | PortSide::NorthWest
        )
    }
    fn normal_kl(self) -> Pt {
        // Internal ELK coordinates are y-down: North is -y, South +y.
        match self {
            PortSide::North => (0.0, -1.0),
            PortSide::East => (1.0, 0.0),
            PortSide::South => (0.0, 1.0),
            PortSide::West => (-1.0, 0.0),
            PortSide::NorthEast | PortSide::SouthEast => (1.0, 0.0),
            PortSide::NorthWest | PortSide::SouthWest => (-1.0, 0.0),
        }
    }
    fn side_point_kl(self, r: Rect, frac: f64) -> Pt {
        let f = frac.clamp(0.0, 1.0);
        match self {
            PortSide::North => (r.x0 + f * r.width(), r.y0),
            PortSide::South => (r.x0 + f * r.width(), r.y1),
            PortSide::West => (r.x0, r.y0 + f * r.height()),
            PortSide::East => (r.x1, r.y0 + f * r.height()),
            PortSide::NorthEast => (r.x1, r.y0),
            PortSide::SouthEast => (r.x1, r.y1),
            PortSide::SouthWest => (r.x0, r.y1),
            PortSide::NorthWest => (r.x0, r.y0),
        }
    }
    fn axis_side(self) -> PortSide {
        match self {
            PortSide::NorthEast => PortSide::East,
            PortSide::SouthEast => PortSide::East,
            PortSide::SouthWest => PortSide::West,
            PortSide::NorthWest => PortSide::West,
            other => other,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Padding {
    top: f64,
    right: f64,
    bottom: f64,
    left: f64,
}
impl Padding {
    fn default_padding() -> Padding {
        Padding {
            top: 12.0,
            right: 12.0,
            bottom: 12.0,
            left: 12.0,
        }
    }
    fn parse(raw: &str) -> Option<Padding> {
        let s = raw.trim();
        if s.is_empty() {
            return None;
        }
        if let Ok(v) = s.parse::<f64>() {
            if v.is_finite() && v >= 0.0 {
                return Some(Padding {
                    top: v,
                    right: v,
                    bottom: v,
                    left: v,
                });
            }
        }
        let inner = s
            .strip_prefix('[')
            .and_then(|x| x.strip_suffix(']'))
            .unwrap_or(s);
        let mut p = Padding::default_padding();
        for item in inner.split(',') {
            let item = item.trim();
            if item.is_empty() {
                continue;
            }
            let (k, v) = item.split_once('=')?;
            let val = v.trim().parse::<f64>().ok()?;
            if !val.is_finite() || val < 0.0 {
                return None;
            }
            match k.trim() {
                "top" => p.top = val,
                "right" => p.right = val,
                "bottom" => p.bottom = val,
                "left" => p.left = val,
                _ => return None,
            }
        }
        Some(p)
    }
}

#[derive(Clone)]
struct Options {
    direction: Direction,
    edge_routing: EdgeRouting,
    port_constraints: PortMode,
    cycle_breaking: CycleStrategy,
    layering: LayerStrategy,
    crossing: CrossingStrategy,
    placement: PlacementStrategy,
    space_node_node: f64,
    space_node_layer: f64,
    space_edge_node: f64,
    space_edge_edge: f64,
    space_edge_node_layer: f64,
    space_edge_edge_layer: f64,
    space_port_port: f64,
    space_self_loop: f64,
    padding: Padding,
    model_order: ModelOrderMode,
    force_model_order: bool,
    bk_alignment: BkAlignment,
    layer_bound: Option<usize>,
}
impl Options {
    fn defaults() -> Options {
        Options {
            direction: Direction::Down,
            edge_routing: EdgeRouting::Orthogonal,
            port_constraints: PortMode::Free,
            cycle_breaking: CycleStrategy::Greedy,
            layering: LayerStrategy::NetworkSimplex,
            crossing: CrossingStrategy::LayerSweep,
            placement: PlacementStrategy::BrandesKoepf,
            space_node_node: 20.0,
            space_node_layer: 20.0,
            space_edge_node: 10.0,
            space_edge_edge: 10.0,
            space_edge_node_layer: 10.0,
            space_edge_edge_layer: 10.0,
            space_port_port: 10.0,
            space_self_loop: 50.0,
            padding: Padding::default_padding(),
            model_order: ModelOrderMode::None,
            force_model_order: false,
            bk_alignment: BkAlignment::None,
            layer_bound: None,
        }
    }
}

fn parse_options(g: &Graph, path: &[usize], base: &Options) -> Result<Options, LayoutFailure> {
    let mut o = base.clone();
    let get = |n: &str| g.attr(path, AttrCat::Graph, n);
    if let Some(raw) = get("elk.direction") {
        if !raw.trim().is_empty() {
            o.direction = Direction::parse(raw)
                .ok_or_else(|| opt_invalid("elk.direction", raw, "DOWN, UP, RIGHT, LEFT"))?;
        }
    }
    // Legacy direct target attribute wins when explicitly present.
    if let Some(raw) = g.attr(path, AttrCat::Graph, "direction") {
        if !raw.trim().is_empty() {
            o.direction = Direction::parse(raw)
                .ok_or_else(|| opt_invalid("direction", raw, "TB, BT, LR, RL"))?;
        }
    }
    if let Some(raw) = get("elk.edgeRouting") {
        if !raw.trim().is_empty() {
            o.edge_routing = EdgeRouting::parse(raw).ok_or_else(|| {
                opt_invalid("elk.edgeRouting", raw, "ORTHOGONAL, POLYLINE, SPLINES")
            })?;
        }
    }
    if let Some(raw) = get("elk.portConstraints") {
        if !raw.trim().is_empty() {
            o.port_constraints = PortMode::parse(raw).ok_or_else(|| {
                opt_invalid(
                    "elk.portConstraints",
                    raw,
                    "FREE, FIXED_SIDE, FIXED_ORDER, FIXED_POS, FIXED_RATIO",
                )
            })?;
        }
    }
    if let Some(raw) = get("elk.layered.cycleBreaking.strategy") {
        if !raw.trim().is_empty() {
            o.cycle_breaking = CycleStrategy::parse(raw).ok_or_else(|| opt_invalid("elk.layered.cycleBreaking.strategy", raw, "GREEDY, DEPTH_FIRST, SCC_CONNECTIVITY, BFS_NODE_ORDER, MODEL_ORDER, GREEDY_MODEL_ORDER, DFS_NODE_ORDER, SCC_NODE_TYPE"))?;
        }
    }
    if let Some(raw) = get("elk.layered.layering.strategy") {
        if !raw.trim().is_empty() {
            o.layering = LayerStrategy::parse(raw).ok_or_else(|| opt_invalid("elk.layered.layering.strategy", raw, "NETWORK_SIMPLEX, LONGEST_PATH, LONGEST_PATH_SOURCE, LONGEST_PATH_SINK, COFFMAN_GRAHAM, BF_MODEL_ORDER, DF_MODEL_ORDER"))?;
        }
    }
    if let Some(raw) = get("elk.layered.crossingMinimization.strategy") {
        if !raw.trim().is_empty() {
            o.crossing = CrossingStrategy::parse(raw).ok_or_else(|| {
                opt_invalid(
                    "elk.layered.crossingMinimization.strategy",
                    raw,
                    "LAYER_SWEEP, MEDIAN_LAYER_SWEEP, NONE",
                )
            })?;
        }
    }
    if let Some(raw) = get("elk.layered.nodePlacement.strategy") {
        if !raw.trim().is_empty() {
            o.placement = PlacementStrategy::parse(raw).ok_or_else(|| {
                opt_invalid(
                    "elk.layered.nodePlacement.strategy",
                    raw,
                    "BRANDES_KOEPF, LINEAR_SEGMENTS, SIMPLE",
                )
            })?;
        }
    }
    if let Some(raw) = get("elk.layered.considerModelOrder.strategy") {
        if !raw.trim().is_empty() {
            o.model_order = ModelOrderMode::parse(raw).ok_or_else(|| {
                opt_invalid(
                    "elk.layered.considerModelOrder.strategy",
                    raw,
                    "NONE, NODES_AND_EDGES, PREFER_EDGES, PREFER_NODES",
                )
            })?;
        }
    }
    if let Some(raw) = get("elk.layered.crossingMinimization.forceNodeModelOrder") {
        if !raw.trim().is_empty() {
            o.force_model_order = opt_bool(raw);
        }
    }
    if let Some(raw) = get("elk.layered.nodePlacement.bk.fixedAlignment") {
        if !raw.trim().is_empty() {
            o.bk_alignment = BkAlignment::parse(raw).ok_or_else(|| {
                opt_invalid(
                    "elk.layered.nodePlacement.bk.fixedAlignment",
                    raw,
                    "NONE, LEFTUP, RIGHTUP, LEFTDOWN, RIGHTDOWN, BALANCED",
                )
            })?;
        }
    }
    if let Some(raw) = get("elk.padding") {
        if !raw.trim().is_empty() {
            o.padding = Padding::parse(raw).ok_or_else(|| fail(format!("elk-layered: elk.padding '{raw}' is not a valid padding (expected [top=..,left=..,bottom=..,right=..])")))?;
        }
    }
    macro_rules! num_opt {
        ($name:expr, $field:ident) => {
            if let Some(raw) = get($name) {
                if !raw.trim().is_empty() {
                    o.$field = opt_number($name, raw)?;
                }
            }
        };
    }
    num_opt!("elk.spacing.nodeNode", space_node_node);
    num_opt!(
        "elk.layered.spacing.nodeNodeBetweenLayers",
        space_node_layer
    );
    num_opt!("elk.spacing.edgeNode", space_edge_node);
    num_opt!("elk.spacing.edgeEdge", space_edge_edge);
    num_opt!(
        "elk.layered.spacing.edgeNodeBetweenLayers",
        space_edge_node_layer
    );
    num_opt!(
        "elk.layered.spacing.edgeEdgeBetweenLayers",
        space_edge_edge_layer
    );
    num_opt!("elk.spacing.portPort", space_port_port);
    num_opt!("elk.spacing.nodeSelfLoop", space_self_loop);
    if let Some(raw) = get("elk.layered.layering.coffmanGraham.layerBound") {
        if !raw.trim().is_empty() {
            let v = opt_int("elk.layered.layering.coffmanGraham.layerBound", raw)?;
            if v < 0 {
                return Err(fail(format!(
                    "elk-layered: elk.layered.layering.coffmanGraham.layerBound '{raw}' must be >= 0"
                )));
            }
            if v > 0 {
                o.layer_bound = Some(v as usize);
            } else {
                o.layer_bound = None;
            }
        }
    }
    Ok(o)
}

#[derive(Clone, Debug)]
struct PortDef {
    name: String,
    side: Option<PortSide>,
    order: Option<i64>,
    fixed: Option<(f64, f64)>,
    ratio: Option<f64>,
    decl: usize,
    mode: PortMode,
}
#[derive(Clone, Default)]
struct NodePorts {
    ports: Vec<PortDef>,
}

fn parse_ports_attr(raw: &str) -> Result<Vec<PortDef>, LayoutFailure> {
    let mut out: Vec<PortDef> = Vec::new();
    for item in raw.split(|c: char| c.is_whitespace() || c == ';') {
        if item.is_empty() {
            continue;
        }
        let parts: Vec<&str> = item.split(':').collect();
        let name = parts[0].trim().to_string();
        if name.is_empty() {
            return Err(fail(format!(
                "elk-layered: node port list '{raw}' has an unnamed port"
            )));
        }
        if out.iter().any(|p| p.name == name) {
            return Err(fail(format!(
                "elk-layered: port '{name}' declared twice in ports='{raw}'"
            )));
        }
        let mut side = None;
        let mut fixed = None;
        let mut ratio = None;
        for part in &parts[1..] {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            if let Some(s) = PortSide::parse(part) {
                side = Some(s);
            } else if let Some((xs, ys)) = part.split_once(',') {
                let px = crate::common::strconv::c_strtod(xs.trim()).and_then(|(v, u)| {
                    (u == xs.trim().len() && v.is_finite() && (0.0..=1.0).contains(&v)).then_some(v)
                });
                let py = crate::common::strconv::c_strtod(ys.trim()).and_then(|(v, u)| {
                    (u == ys.trim().len() && v.is_finite() && (0.0..=1.0).contains(&v)).then_some(v)
                });
                match (px, py) {
                    (Some(x), Some(y)) => fixed = Some((x, y)),
                    _ => {
                        return Err(fail(format!(
                            "elk-layered: port '{name}' has invalid position '{part}' (expected x,y in 0..1)"
                        )));
                    }
                }
            } else if let Some((v, u)) = crate::common::strconv::c_strtod(part) {
                if u == part.len() && v.is_finite() && (0.0..=1.0).contains(&v) {
                    ratio = Some(v);
                } else {
                    return Err(fail(format!(
                        "elk-layered: port '{name}' has invalid part '{part}'"
                    )));
                }
            } else {
                return Err(fail(format!(
                    "elk-layered: port '{name}' has invalid part '{part}'"
                )));
            }
        }
        out.push(PortDef {
            name,
            side,
            order: None,
            fixed,
            ratio,
            decl: out.len(),
            mode: PortMode::Free,
        });
    }
    Ok(out)
}

fn parse_node_ports(
    g: &Graph,
    nlist: &[usize],
    base: &Options,
) -> Result<Vec<NodePorts>, LayoutFailure> {
    let mut result = Vec::with_capacity(nlist.len());
    for &gid in nlist.iter() {
        let name = g.node(gid).name.clone();
        let mut mode = base.port_constraints;
        for attr in ["elk.portConstraints", "port_constraints", "portConstraints"] {
            if let Some(raw) = g.node_attr(gid, attr) {
                if !raw.trim().is_empty() {
                    mode = PortMode::parse(raw).ok_or_else(|| fail(format!(
                        "elk-layered: node '{name}' {attr} '{raw}' is not one of FREE, FIXED_SIDE, FIXED_ORDER, FIXED_POS, FIXED_RATIO"
                    )))?;
                    break;
                }
            }
        }
        let mut ports =
            parse_ports_attr(g.node_attr(gid, "ports").unwrap_or("")).map_err(|e| match e {
                LayoutFailure::Aborted { message, .. } => {
                    fail(format!("{message} (node '{name}')"))
                }
                other => other,
            })?;
        // Per-port attrs: port.<name>.side|order|pos|ratio.
        let mut attr_ports: Vec<(
            String,
            Option<PortSide>,
            Option<i64>,
            Option<(f64, f64)>,
            Option<f64>,
        )> = Vec::new();
        for d in g.node(gid).attrs.iter() {
            let key = d.name.as_str();
            let Some(rest) = key.strip_prefix("port.") else {
                continue;
            };
            let Some((pname, field)) = rest.rsplit_once('.') else {
                continue;
            };
            if pname.is_empty() {
                continue;
            }
            let raw = d.defval.as_str();
            if raw.trim().is_empty() {
                continue;
            }
            let idx = attr_ports
                .iter()
                .position(|e| e.0 == pname)
                .unwrap_or_else(|| {
                    attr_ports.push((pname.to_string(), None, None, None, None));
                    attr_ports.len() - 1
                });
            match field {
                "side" if !raw.trim().is_empty() => {
                    attr_ports[idx].1 = Some(PortSide::parse(raw).ok_or_else(|| {
                        fail(format!(
                            "elk-layered: node '{name}' port '{pname}' has invalid side '{raw}'"
                        ))
                    })?);
                }
                "order" if !raw.trim().is_empty() => {
                    attr_ports[idx].2 = Some(opt_int(&format!("port.{pname}.order"), raw)?);
                }
                "pos" | "position" if !raw.trim().is_empty() => {
                    let Some((xs, ys)) = raw.trim().split_once(',') else {
                        return Err(fail(format!(
                            "elk-layered: node '{name}' port '{pname}' has invalid position '{raw}'"
                        )));
                    };
                    let px = xs.trim().parse::<f64>().ok();
                    let py = ys.trim().parse::<f64>().ok();
                    match (px, py) {
                        (Some(x), Some(y))
                            if x.is_finite()
                                && y.is_finite()
                                && (0.0..=1.0).contains(&x)
                                && (0.0..=1.0).contains(&y) =>
                        {
                            attr_ports[idx].3 = Some((x, y))
                        }
                        _ => {
                            return Err(fail(format!(
                                "elk-layered: node '{name}' port '{pname}' has invalid position '{raw}'"
                            )));
                        }
                    }
                }
                "ratio" if !raw.trim().is_empty() => {
                    let v = raw.trim().parse::<f64>().map_err(|_| {
                        fail(format!(
                            "elk-layered: node '{name}' port '{pname}' has invalid ratio '{raw}'"
                        ))
                    })?;
                    if !v.is_finite() || !(0.0..=1.0).contains(&v) {
                        return Err(fail(format!(
                            "elk-layered: node '{name}' port '{pname}' has invalid ratio '{raw}'"
                        )));
                    }
                    attr_ports[idx].4 = Some(v);
                }
                _ => {}
            }
        }
        attr_ports.sort_by(|a, b| a.0.cmp(&b.0));
        for (pname, side, order, fixed, ratio) in attr_ports {
            if let Some(p) = ports.iter_mut().find(|p| p.name == pname) {
                if side.is_some() {
                    p.side = side;
                }
                if order.is_some() {
                    p.order = order;
                }
                if fixed.is_some() {
                    p.fixed = fixed;
                }
                if ratio.is_some() {
                    p.ratio = ratio;
                }
            } else {
                ports.push(PortDef {
                    name: pname,
                    side,
                    order,
                    fixed,
                    ratio,
                    decl: ports.len(),
                    mode,
                });
            }
        }
        for p in ports.iter_mut() {
            p.mode = mode;
        }
        for p in &ports {
            match mode {
                PortMode::FixedSide if p.side.is_none() => {
                    return Err(fail(format!(
                        "elk-layered: node '{name}' port '{}' needs a side under FIXED_SIDE",
                        p.name
                    )));
                }
                PortMode::FixedOrder if p.side.is_none() => {
                    return Err(fail(format!(
                        "elk-layered: node '{name}' port '{}' needs a side under FIXED_ORDER",
                        p.name
                    )));
                }
                PortMode::FixedPos if p.fixed.is_none() => {
                    return Err(fail(format!(
                        "elk-layered: node '{name}' port '{}' needs a position under FIXED_POS",
                        p.name
                    )));
                }
                PortMode::FixedRatio if p.ratio.is_none() && p.fixed.is_none() => {
                    return Err(fail(format!(
                        "elk-layered: node '{name}' port '{}' needs a ratio under FIXED_RATIO",
                        p.name
                    )));
                }
                _ => {}
            }
        }
        result.push(NodePorts { ports });
    }
    Ok(result)
}

#[derive(Clone, Debug, Default)]
struct EndSpec {
    name: Option<String>,
    side: Option<PortSide>,
}
fn parse_end(raw: &str) -> Result<EndSpec, LayoutFailure> {
    if raw.trim().is_empty() {
        return Ok(EndSpec::default());
    }
    let mut name = None;
    let mut side = None;
    for part in raw.split(':') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if let Some(s) = PortSide::parse(part) {
            if side.is_some() {
                return Err(fail(format!(
                    "elk-layered: edge port '{raw}' specifies two sides"
                )));
            }
            side = Some(s);
        } else {
            if name.is_some() {
                return Err(fail(format!(
                    "elk-layered: edge port '{raw}' specifies two names"
                )));
            }
            name = Some(part.to_string());
        }
    }
    Ok(EndSpec { name, side })
}

fn validate_edge_ends(
    g: &Graph,
    nlist: &[usize],
    local_of: &[usize],
    node_ports: &[NodePorts],
    ends: &[(String, String)],
) -> Result<(), LayoutFailure> {
    for (ei, e) in g.edges.iter().enumerate() {
        let (traw, hraw) = ends.get(ei).cloned().unwrap_or_default();
        for (is_tail, raw, gid) in [
            (true, traw.as_str(), e.tail),
            (false, hraw.as_str(), e.head),
        ] {
            let li = *local_of.get(gid).unwrap_or(&usize::MAX);
            if li == usize::MAX || li >= nlist.len() {
                continue;
            }
            let end = parse_end(raw)?;
            if let Some(pname) = &end.name {
                let Some(pdef) = node_ports[li].ports.iter().find(|p| &p.name == pname) else {
                    return Err(fail(format!(
                        "elk-layered: edge {ei} ({} -> {}) {} names undeclared port '{pname}'",
                        g.node(e.tail).name,
                        g.node(e.head).name,
                        if is_tail { "tailport" } else { "headport" }
                    )));
                };
                if let (Some(decl), Some(used)) = (pdef.side, end.side) {
                    if decl.axis_side() != used.axis_side() {
                        return Err(fail(format!(
                            "elk-layered: edge {ei} {} port '{pname}' side conflicts with declared side",
                            if is_tail { "tailport" } else { "headport" }
                        )));
                    }
                }
            }
        }
    }
    Ok(())
}

#[derive(Clone)]
struct ClusterInfo {
    path: Vec<usize>,
    parent: Option<usize>,
    children: Vec<usize>,
    label_text: Option<String>,
    label_dimen: Option<Pt>,
    all_nodes: Vec<usize>,
    direct_nodes: Vec<usize>,
}

fn is_cluster_path(g: &Graph, path: &[usize]) -> bool {
    let name = g.subgraph(path).name.as_bytes();
    (name.len() >= 7 && name[..7].eq_ignore_ascii_case(b"cluster"))
        || g.attr(path, AttrCat::Graph, "cluster")
            .is_some_and(crate::common::map_bool)
}

fn discover_clusters(g: &Graph, nlist: &[usize], local_of: &[usize]) -> Vec<ClusterInfo> {
    fn walk(g: &Graph, path: &[usize], parent: Option<usize>, out: &mut Vec<ClusterInfo>) {
        for i in 0..g.subgraph(path).subgraphs.len() {
            let mut child = path.to_vec();
            child.push(i);
            if is_cluster_path(g, &child) {
                let idx = out.len();
                out.push(ClusterInfo {
                    path: child.clone(),
                    parent,
                    children: Vec::new(),
                    label_text: None,
                    label_dimen: None,
                    all_nodes: Vec::new(),
                    direct_nodes: Vec::new(),
                });
                if let Some(p) = parent {
                    out[p].children.push(idx);
                }
                walk(g, &child, Some(idx), out);
            } else {
                walk(g, &child, parent, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(g, &[], None, &mut out);
    let n = nlist.len();
    for c in out.iter_mut() {
        let mut raw = Vec::new();
        for (id, _) in g.iter_local_nodes(&c.path) {
            let li = *local_of.get(id).unwrap_or(&usize::MAX);
            if li < n {
                raw.push(li);
            }
        }
        raw.sort_unstable();
        raw.dedup();
        c.all_nodes = raw;
        let raw_label = g
            .subgraph(&c.path)
            .attrs
            .own
            .get("label")
            .unwrap_or("")
            .to_string();
        if !raw_label.is_empty() {
            let font = crate::common::shape::text::graph_font_at(g, &c.path);
            let mut quiet = crate::common::shape::html::HtmlDiag::new(false);
            let label = crate::common::shape::text::make_graph_label_at(
                g, &c.path, &raw_label, &font, &mut quiet,
            );
            c.label_dimen = Some(label.dimen);
            c.label_text = Some(raw_label);
        }
    }
    for ci in 0..out.len() {
        let mut excluded = vec![false; n];
        for &ch in &out[ci].children {
            for &m in &out[ch].all_nodes {
                if m < n {
                    excluded[m] = true;
                }
            }
        }
        let direct: Vec<usize> = out[ci]
            .all_nodes
            .iter()
            .copied()
            .filter(|&m| !excluded[m])
            .collect();
        out[ci].direct_nodes = direct;
    }
    out
}

#[derive(Clone)]
enum ItemRef {
    Leaf(usize),
    Cluster(usize),
}
#[derive(Clone, Copy, Debug)]
struct LayeredEdge {
    orig: usize,
    u: usize,
    v: usize,
}

fn topo_order(m: usize, edges: &[(usize, usize)], model: &[usize]) -> Vec<usize> {
    let mut indeg = vec![0usize; m];
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); m];
    for &(u, v) in edges {
        if u == v || u >= m || v >= m {
            continue;
        }
        out[u].push(v);
        indeg[v] += 1;
    }
    let mut ready: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for i in 0..m {
        if indeg[i] == 0 {
            ready.insert((model.get(i).copied().unwrap_or(i), i), i);
        }
    }
    let mut order = Vec::with_capacity(m);
    while let Some((_, u)) = ready.pop_first() {
        order.push(u);
        for &v in &out[u] {
            indeg[v] -= 1;
            if indeg[v] == 0 {
                ready.insert((model.get(v).copied().unwrap_or(v), v), v);
            }
        }
    }
    if order.len() < m {
        let seen: Vec<bool> = order
            .iter()
            .map(|&x| {
                let mut s = vec![false; m];
                s[x] = true;
                s
            })
            .fold(vec![false; m], |mut a, s| {
                for (i, b) in s.into_iter().enumerate() {
                    a[i] |= b;
                }
                a
            });
        for i in 0..m {
            if !seen[i] {
                order.push(i);
            }
        }
    }
    order
}

fn break_cycles(
    m: usize,
    edges: &[LayeredEdge],
    model: &[usize],
    strat: CycleStrategy,
) -> Vec<bool> {
    let e_n = edges.len();
    let mut rev = vec![false; e_n];
    if m == 0 {
        return rev;
    }
    match strat {
        CycleStrategy::ModelOrder => {
            for (ei, e) in edges.iter().enumerate() {
                if e.u == e.v {
                    continue;
                }
                let a = (model[e.u], e.u);
                let b = (model[e.v], e.v);
                if a > b {
                    rev[ei] = true;
                }
            }
            return rev;
        }
        CycleStrategy::Greedy | CycleStrategy::GreedyModelOrder => {
            let mut indeg = vec![0usize; m];
            let mut outdeg = vec![0usize; m];
            let mut out: Vec<Vec<usize>> = vec![Vec::new(); m];
            let mut inc: Vec<Vec<usize>> = vec![Vec::new(); m];
            for (ei, e) in edges.iter().enumerate() {
                if e.u == e.v {
                    continue;
                }
                out[e.u].push(ei);
                inc[e.v].push(ei);
                outdeg[e.u] += 1;
                indeg[e.v] += 1;
            }
            let mut active = vec![true; m];
            let mut left = Vec::with_capacity(m);
            let mut right = Vec::new();
            let mut unprocessed = m;
            let prefs_model = matches!(strat, CycleStrategy::GreedyModelOrder);
            let mut sinks: VecDeque<usize> = (0..m).filter(|&i| outdeg[i] == 0).collect();
            let mut sources: VecDeque<usize> =
                (0..m).filter(|&i| outdeg[i] > 0 && indeg[i] == 0).collect();
            while unprocessed > 0 {
                let mut did = false;
                while let Some(u) = sinks.pop_front() {
                    if !active[u] {
                        continue;
                    }
                    active[u] = false;
                    right.push(u);
                    unprocessed -= 1;
                    did = true;
                    for &ei in &inc[u] {
                        let e = &edges[ei];
                        let p = e.u;
                        if !active[p] || p == u {
                            continue;
                        }
                        outdeg[p] = outdeg[p].saturating_sub(1);
                        indeg[u] = indeg[u].saturating_sub(1);
                        if outdeg[p] == 0 {
                            sinks.push_back(p);
                        }
                    }
                }
                while let Some(u) = sources.pop_front() {
                    if !active[u] {
                        continue;
                    }
                    active[u] = false;
                    left.push(u);
                    unprocessed -= 1;
                    did = true;
                    for &ei in &out[u] {
                        let e = &edges[ei];
                        let s = e.v;
                        if !active[s] || s == u {
                            continue;
                        }
                        indeg[s] = indeg[s].saturating_sub(1);
                        outdeg[u] = outdeg[u].saturating_sub(1);
                        if indeg[s] == 0 && outdeg[s] > 0 {
                            sources.push_back(s);
                        }
                    }
                }
                if unprocessed == 0 {
                    break;
                }
                let mut best: Option<(isize, usize, usize)> = None;
                for i in 0..m {
                    if !active[i] {
                        continue;
                    }
                    let score = outdeg[i] as isize - indeg[i] as isize;
                    let tie = if prefs_model { model[i] } else { i };
                    let cand = (score, tie, i);
                    if best.is_none_or(|b| (score > b.0) || (score == b.0 && tie < b.1)) {
                        best = Some(cand);
                    }
                }
                if let Some((_, _, u)) = best {
                    active[u] = false;
                    left.push(u);
                    unprocessed -= 1;
                    for &ei in &out[u].clone() {
                        let s = edges[ei].v;
                        if active[s] && s != u {
                            indeg[s] = indeg[s].saturating_sub(1);
                            outdeg[u] = outdeg[u].saturating_sub(1);
                            if outdeg[s] == 0 {
                                sinks.push_back(s);
                            }
                            if indeg[s] == 0 && outdeg[s] > 0 {
                                sources.push_back(s);
                            }
                        }
                    }
                    for &ei in &inc[u].clone() {
                        let p = edges[ei].u;
                        if active[p] && p != u {
                            outdeg[p] = outdeg[p].saturating_sub(1);
                            indeg[u] = indeg[u].saturating_sub(1);
                            if outdeg[p] == 0 {
                                sinks.push_back(p);
                            }
                            if indeg[p] == 0 && outdeg[p] > 0 {
                                sources.push_back(p);
                            }
                        }
                    }
                } else if !did {
                    break;
                }
            }
            right.reverse();
            let mut order = left;
            order.extend(right);
            if order.len() < m {
                let mut seen = vec![false; m];
                for &x in &order {
                    if x < m {
                        seen[x] = true;
                    }
                }
                for i in 0..m {
                    if !seen[i] {
                        order.push(i);
                    }
                }
            }
            let mut pos = vec![0usize; m];
            for (i, &u) in order.iter().enumerate() {
                if u < m {
                    pos[u] = i;
                }
            }
            for (ei, e) in edges.iter().enumerate() {
                if e.u != e.v && pos[e.u] > pos[e.v] {
                    rev[ei] = true;
                }
            }
            return rev;
        }
        CycleStrategy::DepthFirst => {
            let mut out: Vec<Vec<(usize, usize)>> = vec![Vec::new(); m];
            let mut has_in = vec![false; m];
            for (ei, e) in edges.iter().enumerate() {
                if e.u == e.v {
                    continue;
                }
                out[e.u].push((e.v, ei));
                has_in[e.v] = true;
            }
            let mut vis = vec![false; m];
            let mut active = vec![false; m];
            fn visit(
                u: usize,
                out: &[Vec<(usize, usize)>],
                vis: &mut [bool],
                active: &mut [bool],
                rev: &mut [bool],
            ) {
                vis[u] = true;
                active[u] = true;
                for &(v, ei) in &out[u] {
                    if active[v] {
                        rev[ei] = true;
                    } else if !vis[v] {
                        visit(v, out, vis, active, rev);
                    }
                }
                active[u] = false;
            }
            for i in 0..m {
                if !has_in[i] && !vis[i] {
                    visit(i, &out, &mut vis, &mut active, &mut rev);
                }
            }
            for i in 0..m {
                if !vis[i] {
                    visit(i, &out, &mut vis, &mut active, &mut rev);
                }
            }
            return rev;
        }
        CycleStrategy::BfsNodeOrder => {
            let mut out: Vec<Vec<usize>> = vec![Vec::new(); m];
            let mut indeg = vec![0usize; m];
            for (ei, e) in edges.iter().enumerate() {
                if e.u == e.v {
                    continue;
                }
                let _ = ei;
                out[e.u].push(e.v);
                indeg[e.v] += 1;
            }
            let mut seen = vec![false; m];
            let mut q: VecDeque<usize> = VecDeque::new();
            for i in 0..m {
                if indeg[i] == 0 {
                    q.push_back(i);
                    seen[i] = true;
                }
            }
            for i in 0..m {
                if !seen[i] {
                    seen[i] = true;
                    q.push_back(i);
                }
            }
            let mut bfs_pos = vec![usize::MAX; m];
            let mut ctr = 0usize;
            while let Some(u) = q.pop_front() {
                bfs_pos[u] = ctr;
                ctr += 1;
                for &v in &out[u] {
                    if !seen[v] {
                        seen[v] = true;
                        q.push_back(v);
                    }
                }
            }
            for (ei, e) in edges.iter().enumerate() {
                if e.u == e.v {
                    continue;
                }
                if bfs_pos[e.u] > bfs_pos[e.v] {
                    rev[ei] = true;
                }
            }
            return rev;
        }
        CycleStrategy::SccConnectivity => {
            let mut adj: Vec<Vec<(usize, usize)>> = vec![Vec::new(); m];
            for (ei, e) in edges.iter().enumerate() {
                if e.u != e.v {
                    adj[e.u].push((e.v, ei));
                }
            }
            let mut index = 0usize;
            let mut indices = vec![usize::MAX; m];
            let mut low = vec![0usize; m];
            let mut on_stack = vec![false; m];
            let mut stack: Vec<usize> = Vec::new();
            let mut comps: Vec<Vec<usize>> = Vec::new();
            fn strong(
                v: usize,
                adj: &[Vec<(usize, usize)>],
                index: &mut usize,
                indices: &mut [usize],
                low: &mut [usize],
                on_stack: &mut [bool],
                stack: &mut Vec<usize>,
                comps: &mut Vec<Vec<usize>>,
            ) {
                indices[v] = *index;
                low[v] = *index;
                *index += 1;
                stack.push(v);
                on_stack[v] = true;
                for &(w, _) in &adj[v] {
                    if indices[w] == usize::MAX {
                        strong(w, adj, index, indices, low, on_stack, stack, comps);
                        low[v] = low[v].min(low[w]);
                    } else if on_stack[w] {
                        low[v] = low[v].min(indices[w]);
                    }
                }
                if low[v] == indices[v] {
                    let mut comp = Vec::new();
                    while let Some(w) = stack.pop() {
                        on_stack[w] = false;
                        comp.push(w);
                        if w == v {
                            break;
                        }
                    }
                    comps.push(comp);
                }
            }
            for i in 0..m {
                if indices[i] == usize::MAX {
                    strong(
                        i,
                        &adj,
                        &mut index,
                        &mut indices,
                        &mut low,
                        &mut on_stack,
                        &mut stack,
                        &mut comps,
                    );
                }
            }
            let mut comp_of = vec![usize::MAX; m];
            for (ci, comp) in comps.iter().enumerate() {
                for &v in comp {
                    comp_of[v] = ci;
                }
            }
            let mut cedges: Vec<(usize, usize)> = Vec::new();
            for e in edges.iter() {
                if e.u != e.v && comp_of[e.u] != comp_of[e.v] {
                    cedges.push((comp_of[e.u], comp_of[e.v]));
                }
            }
            let cm: Vec<usize> = (0..comps.len()).collect();
            let ctopo = topo_order(comps.len(), &cedges, &cm);
            let mut corder = vec![0usize; comps.len()];
            for (i, &c) in ctopo.iter().enumerate() {
                corder[c] = i;
            }
            let mut key = vec![0usize; m];
            let big = m + 2;
            for (ci, comp) in comps.iter().enumerate() {
                let mut local_edges = Vec::new();
                let mut local_of = vec![usize::MAX; m];
                for (li, &v) in comp.iter().enumerate() {
                    local_of[v] = li;
                }
                for e in edges.iter() {
                    if local_of[e.u] != usize::MAX && local_of[e.v] != usize::MAX && e.u != e.v {
                        local_edges.push(LayeredEdge {
                            orig: 0,
                            u: local_of[e.u],
                            v: local_of[e.v],
                        });
                    }
                }
                let lm: Vec<usize> = comp.iter().map(|&v| model[v]).collect();
                let g_rev = break_cycles(
                    comp.len(),
                    &local_edges,
                    &lm,
                    CycleStrategy::GreedyModelOrder,
                );
                let mut lorder: Vec<usize> = (0..comp.len()).collect();
                for (li, e) in local_edges.iter().enumerate() {
                    if g_rev[li] { /* reverse edge direction for ordering */ }
                    let (a, b) = (e.u, e.v);
                    if lorder[a] > lorder[b] {
                        lorder.swap(a, b);
                    }
                    let _ = (a, b);
                }
                let mut live: Vec<(usize, usize)> = comp
                    .iter()
                    .enumerate()
                    .map(|(li, &v)| (model[v], li))
                    .collect();
                live.sort_unstable();
                for (pos, (_, li)) in live.iter().enumerate() {
                    lorder[*li] = pos;
                }
                let _ = &lorder;
                for (li, &v) in comp.iter().enumerate() {
                    key[v] = corder[ci].saturating_mul(big) + lorder[li];
                }
            }
            for (ei, e) in edges.iter().enumerate() {
                if e.u != e.v && key[e.u] > key[e.v] {
                    rev[ei] = true;
                }
            }
            return rev;
        }
    }
    #[allow(unreachable_code)]
    {
        rev
    }
}

fn longest_path_source(m: usize, wedges: &[(usize, usize)], model: &[usize]) -> Vec<i64> {
    let topo = topo_order(m, wedges, model);
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); m];
    let mut inc: Vec<Vec<usize>> = vec![Vec::new(); m];
    for &(u, v) in wedges {
        if u != v && u < m && v < m {
            out[u].push(v);
            inc[v].push(u);
        }
    }
    let mut rank = vec![0i64; m];
    for &v in &topo {
        for &p in &inc[v] {
            rank[v] = rank[v].max(rank[p] + 1);
        }
    }
    rank
}

fn longest_path_sink(m: usize, wedges: &[(usize, usize)], model: &[usize]) -> Vec<i64> {
    let topo = topo_order(m, wedges, model);
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); m];
    for &(u, v) in wedges {
        if u != v && u < m && v < m {
            out[u].push(v);
        }
    }
    let mut height = vec![1i64; m];
    for &v in topo.iter().rev() {
        let mut h = 1i64;
        for &w in &out[v] {
            h = h.max(height[w] + 1);
        }
        height[v] = h;
    }
    let maxh = height.iter().copied().max().unwrap_or(1);
    height.iter().map(|&h| (maxh - h).max(0)).collect()
}

fn layer_assign(
    m: usize,
    wedges: &[(usize, usize)],
    model: &[usize],
    strat: LayerStrategy,
    opts: &Options,
) -> Vec<i64> {
    match strat {
        LayerStrategy::LongestPath => longest_path_sink(m, wedges, model),
        LayerStrategy::LongestPathSource => longest_path_source(m, wedges, model),
        LayerStrategy::CoffmanGraham => {
            let topo = topo_order(m, wedges, model);
            let mut topo_idx = vec![0usize; m];
            for (i, &v) in topo.iter().enumerate() {
                topo_idx[v] = i;
            }
            let mut out: Vec<Vec<usize>> = vec![Vec::new(); m];
            let mut preds: Vec<Vec<usize>> = vec![Vec::new(); m];
            let mut outdeg = vec![0usize; m];
            for &(u, v) in wedges {
                if u != v && u < m && v < m {
                    out[u].push(v);
                    preds[v].push(u);
                    outdeg[u] += 1;
                }
            }
            let bound = opts.layer_bound.unwrap_or(usize::MAX).max(1);
            let mut avail: Vec<usize> = (0..m).filter(|&v| outdeg[v] == 0).collect();
            let mut layer_of = vec![usize::MAX; m];
            let mut temp_rank = vec![usize::MAX; m];
            let mut current_layer = 0usize;
            let mut layer_sizes: Vec<usize> = vec![0];
            while !avail.is_empty() {
                let best_i = avail
                    .iter()
                    .enumerate()
                    .max_by(|(_, a), (_, b)| {
                        topo_idx[**a].cmp(&topo_idx[**b]).then_with(|| b.cmp(a))
                    })
                    .map(|(i, _)| i)
                    .unwrap();
                let v = avail.swap_remove(best_i);
                let blocked = layer_sizes[current_layer] >= bound
                    || out[v].iter().any(|&w| layer_of[w] == current_layer);
                if blocked {
                    current_layer += 1;
                    layer_sizes.push(0);
                }
                layer_of[v] = current_layer;
                layer_sizes[current_layer] += 1;
                temp_rank[v] = current_layer;
                for &p in &preds[v] {
                    outdeg[p] = outdeg[p].saturating_sub(1);
                    if outdeg[p] == 0 {
                        avail.push(p);
                    }
                }
            }
            let maxl = temp_rank
                .iter()
                .copied()
                .filter(|&r| r != usize::MAX)
                .max()
                .unwrap_or(0);
            temp_rank
                .into_iter()
                .map(|r| {
                    if r == usize::MAX {
                        0
                    } else {
                        (maxl - r) as i64
                    }
                })
                .collect()
        }
        LayerStrategy::BfModelOrder => {
            let mut out: Vec<Vec<usize>> = vec![Vec::new(); m];
            let mut indeg = vec![0usize; m];
            for &(u, v) in wedges {
                if u != v && u < m && v < m {
                    out[u].push(v);
                    indeg[v] += 1;
                }
            }
            let mut rank = vec![0i64; m];
            let mut seen = vec![false; m];
            let mut q = VecDeque::new();
            for i in 0..m {
                if indeg[i] == 0 {
                    q.push_back(i);
                    seen[i] = true;
                }
            }
            while let Some(u) = q.pop_front() {
                for &v in &out[u] {
                    if !seen[v] {
                        seen[v] = true;
                        rank[v] = rank[u] + 1;
                        q.push_back(v);
                    }
                }
            }
            let topo = topo_order(m, wedges, model);
            let mut inc: Vec<Vec<usize>> = vec![Vec::new(); m];
            for &(u, v) in wedges {
                if u != v {
                    inc[v].push(u);
                }
            }
            for &v in &topo {
                for &p in &inc[v] {
                    rank[v] = rank[v].max(rank[p] + 1);
                }
            }
            rank
        }
        LayerStrategy::DfModelOrder => {
            let mut out: Vec<Vec<usize>> = vec![Vec::new(); m];
            let mut indeg = vec![0usize; m];
            for &(u, v) in wedges {
                if u != v && u < m && v < m {
                    out[u].push(v);
                    indeg[v] += 1;
                }
            }
            let mut rank = vec![0i64; m];
            let mut vis = vec![false; m];
            fn dfs(u: usize, out: &[Vec<usize>], vis: &mut [bool], rank: &mut [i64]) {
                vis[u] = true;
                for &v in &out[u] {
                    if !vis[v] {
                        rank[v] = rank[u].max(rank[v]) + 1;
                        dfs(v, out, vis, rank);
                    }
                }
            }
            for i in 0..m {
                if indeg[i] == 0 && !vis[i] {
                    dfs(i, &out, &mut vis, &mut rank);
                }
            }
            for i in 0..m {
                if !vis[i] {
                    dfs(i, &out, &mut vis, &mut rank);
                }
            }
            let topo = topo_order(m, wedges, model);
            let mut inc: Vec<Vec<usize>> = vec![Vec::new(); m];
            for &(u, v) in wedges {
                if u != v {
                    inc[v].push(u);
                }
            }
            for &v in &topo {
                for &p in &inc[v] {
                    rank[v] = rank[v].max(rank[p] + 1);
                }
            }
            rank
        }
        LayerStrategy::NetworkSimplex => {
            let mut rank = longest_path_source(m, wedges, model);
            let topo = topo_order(m, wedges, model);
            let mut inc: Vec<Vec<usize>> = vec![Vec::new(); m];
            let mut out: Vec<Vec<usize>> = vec![Vec::new(); m];
            for &(u, v) in wedges {
                if u != v && u < m && v < m {
                    inc[v].push(u);
                    out[u].push(v);
                }
            }
            for _ in 0..200 {
                let mut changed = false;
                for &v in &topo {
                    let lb = inc[v].iter().map(|&p| rank[p] + 1).max();
                    let ub = out[v].iter().map(|&s| rank[s] - 1).min();
                    if let (Some(lb), Some(ub)) = (lb, ub) {
                        if lb > ub {
                            continue;
                        }
                    }
                    let nin = inc[v].len() as i64;
                    let nout = out[v].len() as i64;
                    let target = if nout > nin {
                        ub.unwrap_or(rank[v])
                    } else if nin > nout {
                        lb.unwrap_or(rank[v])
                    } else {
                        rank[v]
                    };
                    if target != rank[v] && target != i64::MIN && target != i64::MAX {
                        let mut ok = true;
                        if let Some(lb) = lb {
                            if target < lb {
                                ok = false;
                            }
                        }
                        if let Some(ub) = ub {
                            if target > ub {
                                ok = false;
                            }
                        }
                        if ok {
                            rank[v] = target;
                            changed = true;
                        }
                    }
                }
                if !changed {
                    break;
                }
            }
            let minr = rank.iter().copied().min().unwrap_or(0);
            for r in &mut rank {
                *r -= minr;
            }
            rank
        }
    }
}

#[derive(Clone, Copy)]
struct SegInfo {
    a: usize,
    b: usize,
    bias_a: f64,
    bias_b: f64,
}
#[derive(Clone, Default)]
struct LayerAdj {
    preds: Vec<Vec<(usize, f64)>>,
    succs: Vec<Vec<(usize, f64)>>,
}
struct Proper {
    layers: Vec<Vec<usize>>,
    adj: LayerAdj,
    between: Vec<Vec<SegInfo>>,
    morder: Vec<f64>,
    p_cross: Vec<f64>,
    p_real: Vec<bool>,
}

fn build_proper(
    m: usize,
    item_cross: &[f64],
    model: &[usize],
    layer_edges: &[LayeredEdge],
    port_bias: &[(f64, f64)],
    ranks: &[usize],
    opts: &Options,
) -> Proper {
    let n_layers = ranks.iter().copied().max().unwrap_or(0) + 1;
    let mut p_cross = item_cross.to_vec();
    let mut p_real = vec![true; m];
    let mut morder: Vec<f64> = (0..m)
        .map(|i| model.get(i).copied().unwrap_or(i) as f64)
        .collect();
    let mut layers: Vec<Vec<usize>> = vec![Vec::new(); n_layers];
    for i in 0..m {
        if i < ranks.len() && ranks[i] < n_layers {
            layers[ranks[i]].push(i);
        }
    }
    let mut between: Vec<Vec<SegInfo>> = vec![Vec::new(); n_layers.saturating_sub(1)];
    for e in layer_edges {
        if e.u == e.v || e.u >= m || e.v >= m {
            continue;
        }
        let orig = e.orig;
        let (b_tail, b_head) = port_bias.get(orig).copied().unwrap_or((0.5, 0.5));
        let model_u = model.get(e.u).copied().unwrap_or(e.u) as f64;
        let model_v = model.get(e.v).copied().unwrap_or(e.v) as f64;
        let mut r_u = ranks.get(e.u).copied().unwrap_or(0);
        let mut r_v = ranks.get(e.v).copied().unwrap_or(0);
        let mut u_work = e.u;
        let mut v_work = e.v;
        let mut bias_u = b_tail;
        let mut bias_v = b_head;
        if r_u > r_v {
            std::mem::swap(&mut r_u, &mut r_v);
            std::mem::swap(&mut u_work, &mut v_work);
            std::mem::swap(&mut bias_u, &mut bias_v);
        }
        if r_u == r_v {
            // Same-layer edge: treat as between rank and rank+1 with dummy? extend layers by 1.
            continue;
        }
        let mut prev = u_work;
        let mut prev_bias_at_prev = bias_u;
        let mut prev_rank = r_u;
        for l in (r_u + 1)..r_v {
            let d = p_cross.len();
            p_cross.push(0.0);
            p_real.push(false);
            morder.push((model_u + model_v) / 2.0 + (d as f64) * 1e-6);
            layers[l].push(d);
            if prev_rank < between.len() {
                between[prev_rank].push(SegInfo {
                    a: prev,
                    b: d,
                    bias_a: prev_bias_at_prev,
                    bias_b: 0.5,
                });
            }
            prev = d;
            prev_rank = l;
            prev_bias_at_prev = 0.5;
        }
        if prev_rank < between.len() {
            between[prev_rank].push(SegInfo {
                a: prev,
                b: v_work,
                bias_a: prev_bias_at_prev,
                bias_b: bias_v,
            });
        }
    }
    let mut adj = LayerAdj {
        preds: vec![Vec::new(); p_cross.len()],
        succs: vec![Vec::new(); p_cross.len()],
    };
    for segs in &between {
        for s in segs {
            adj.succs[s.a].push((s.b, s.bias_b));
            adj.preds[s.b].push((s.a, s.bias_a));
        }
    }
    for layer in layers.iter_mut() {
        layer.sort_by(|&a, &b| {
            morder[a]
                .partial_cmp(&morder[b])
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.cmp(&b))
        });
    }
    if opts.force_model_order {
        // model order fixed; leave sorted
    }
    Proper {
        layers,
        adj,
        between,
        morder,
        p_cross,
        p_real,
    }
}

fn count_crossings(proper: &Proper, layers: &[Vec<usize>]) -> usize {
    let mut pos = vec![0usize; proper.p_cross.len()];
    for layer in layers {
        for (i, &v) in layer.iter().enumerate() {
            if v < pos.len() {
                pos[v] = i;
            }
        }
    }
    let mut total = 0usize;
    for segs in &proper.between {
        for i in 0..segs.len() {
            let si = &segs[i];
            let ua = pos[si.a] as f64 + (si.bias_a - 0.5) * 0.8;
            let va = pos[si.b] as f64 + (si.bias_b - 0.5) * 0.8;
            for j in (i + 1)..segs.len() {
                let sj = &segs[j];
                let ub = pos[sj.a] as f64 + (sj.bias_a - 0.5) * 0.8;
                let vb = pos[sj.b] as f64 + (sj.bias_b - 0.5) * 0.8;
                if (ua - ub) * (va - vb) < -1e-9 {
                    total += 1;
                }
            }
        }
    }
    total
}

fn crossing_minimize(proper: &mut Proper, opts: &Options) {
    if proper.layers.is_empty() {
        return;
    }
    if opts.force_model_order {
        for layer in proper.layers.iter_mut() {
            layer.sort_by(|&a, &b| {
                proper.morder[a]
                    .partial_cmp(&proper.morder[b])
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then(a.cmp(&b))
            });
        }
        return;
    }
    let strategy = opts.crossing;
    if strategy == CrossingStrategy::None {
        return;
    }
    let mut best = proper.layers.clone();
    let mut best_cross = count_crossings(proper, &best);
    let mut cur = best.clone();
    let mut pos = vec![0usize; proper.p_cross.len()];
    let model_pref = opts.model_order != ModelOrderMode::None;
    let k = cur.len();
    let mut stale = 0usize;
    for iter in 0..8 {
        let down = iter % 2 == 0;
        if down {
            for l in 1..k {
                let mut keys: Vec<(f64, usize, usize)> = Vec::with_capacity(cur[l].len());
                for (idx, &v) in cur[l].iter().enumerate() {
                    let vals: Vec<f64> = proper.adj.preds[v]
                        .iter()
                        .filter_map(|&(u, b)| {
                            if pos.get(u).copied().unwrap_or(usize::MAX) != usize::MAX {
                                Some(pos[u] as f64 + (b - 0.5) * 0.9)
                            } else {
                                None
                            }
                        })
                        .collect();
                    let key = heuristic_key(&vals, idx as f64, strategy);
                    keys.push((key, idx, v));
                }
                keys.sort_by(|a, b| {
                    let t = if model_pref {
                        proper.morder[a.2]
                            .partial_cmp(&proper.morder[b.2])
                            .unwrap_or(std::cmp::Ordering::Equal)
                            .then(a.1.cmp(&b.1))
                    } else {
                        a.1.cmp(&b.1).then(
                            proper.morder[a.2]
                                .partial_cmp(&proper.morder[b.2])
                                .unwrap_or(std::cmp::Ordering::Equal),
                        )
                    };
                    a.0.partial_cmp(&b.0)
                        .unwrap_or(std::cmp::Ordering::Equal)
                        .then(t)
                });
                cur[l] = keys.into_iter().map(|x| x.2).collect();
                for (i, &v) in cur[l].iter().enumerate() {
                    pos[v] = i;
                }
            }
        } else {
            for l in (0..k.saturating_sub(1)).rev() {
                let mut keys: Vec<(f64, usize, usize)> = Vec::with_capacity(cur[l].len());
                for (idx, &v) in cur[l].iter().enumerate() {
                    let vals: Vec<f64> = proper.adj.succs[v]
                        .iter()
                        .filter_map(|&(w, b)| {
                            if pos.get(w).copied().unwrap_or(usize::MAX) != usize::MAX {
                                Some(pos[w] as f64 + (b - 0.5) * 0.9)
                            } else {
                                None
                            }
                        })
                        .collect();
                    let key = heuristic_key(&vals, idx as f64, strategy);
                    keys.push((key, idx, v));
                }
                keys.sort_by(|a, b| {
                    let t = if model_pref {
                        proper.morder[a.2]
                            .partial_cmp(&proper.morder[b.2])
                            .unwrap_or(std::cmp::Ordering::Equal)
                            .then(a.1.cmp(&b.1))
                    } else {
                        a.1.cmp(&b.1).then(
                            proper.morder[a.2]
                                .partial_cmp(&proper.morder[b.2])
                                .unwrap_or(std::cmp::Ordering::Equal),
                        )
                    };
                    a.0.partial_cmp(&b.0)
                        .unwrap_or(std::cmp::Ordering::Equal)
                        .then(t)
                });
                cur[l] = keys.into_iter().map(|x| x.2).collect();
                for (i, &v) in cur[l].iter().enumerate() {
                    pos[v] = i;
                }
            }
        }
        let c = count_crossings(proper, &cur);
        if c < best_cross {
            best_cross = c;
            best = cur.clone();
            stale = 0;
        } else {
            stale += 1;
            if stale >= 2 {
                break;
            }
        }
        if best_cross == 0 && iter >= 1 {
            break;
        }
    }
    proper.layers = best;
}

fn heuristic_key(vals: &[f64], old: f64, strategy: CrossingStrategy) -> f64 {
    if vals.is_empty() {
        return old;
    }
    if strategy == CrossingStrategy::MedianLayerSweep {
        let mut v = vals.to_vec();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let n = v.len();
        if n % 2 == 1 {
            v[n / 2]
        } else {
            (v[n / 2 - 1] + v[n / 2]) / 2.0
        }
    } else {
        vals.iter().sum::<f64>() / vals.len() as f64
    }
}

fn pair_gap(proper: &Proper, opts: &Options, a: usize, b: usize, item_ov: &[Option<f64>]) -> f64 {
    let both_real = proper.p_real.get(a).copied().unwrap_or(false)
        && proper.p_real.get(b).copied().unwrap_or(false);
    let both_dummy = !proper.p_real.get(a).copied().unwrap_or(false)
        && !proper.p_real.get(b).copied().unwrap_or(false);
    let mut g = if both_dummy {
        opts.space_edge_edge
    } else if both_real {
        opts.space_node_node
    } else {
        opts.space_node_node.max(0.0)
    };
    if both_real {
        if let Some(Some(v)) = item_ov.get(a) {
            g = g.max(*v);
        }
        if let Some(Some(v)) = item_ov.get(b) {
            g = g.max(*v);
        }
    }
    g.max(0.0)
}
fn pair_sep(proper: &Proper, opts: &Options, a: usize, b: usize, item_ov: &[Option<f64>]) -> f64 {
    proper.p_cross[a] / 2.0 + proper.p_cross[b] / 2.0 + pair_gap(proper, opts, a, b, item_ov)
}

fn center_layer_layers(proper: &Proper, ys: &mut [f64]) {
    let mut minl = f64::INFINITY;
    let mut maxr = f64::NEG_INFINITY;
    for (i, &y) in ys.iter().enumerate() {
        let w = proper.p_cross.get(i).copied().unwrap_or(0.0) / 2.0;
        minl = minl.min(y - w);
        maxr = maxr.max(y + w);
    }
    if minl.is_finite() && maxr.is_finite() {
        let mid = (minl + maxr) / 2.0;
        for y in ys.iter_mut() {
            *y -= mid;
        }
    }
}

fn pack_desired(
    layer: &[usize],
    desired: &HashMap<usize, f64>,
    proper: &Proper,
    opts: &Options,
    item_ov: &[Option<f64>],
) -> Vec<f64> {
    let len = layer.len();
    let mut x = vec![0.0; len];
    for i in 0..len {
        let v = layer[i];
        let minpos = if i == 0 {
            f64::NEG_INFINITY
        } else {
            x[i - 1] + pair_sep(proper, opts, layer[i - 1], v, item_ov)
        };
        let raw = desired
            .get(&v)
            .copied()
            .unwrap_or(if i == 0 { 0.0 } else { minpos });
        x[i] = if i == 0 { raw } else { raw.max(minpos) };
    }
    let mut sum_delta = 0.0;
    let mut cnt = 0usize;
    for (i, &v) in layer.iter().enumerate() {
        if let Some(&d) = desired.get(&v) {
            sum_delta += d - x[i];
            cnt += 1;
        }
    }
    if cnt > 0 && sum_delta.is_finite() {
        let delta = sum_delta / cnt as f64;
        for z in x.iter_mut() {
            *z += delta;
        }
    } else if len > 0 {
        let mid = (x[0] + x[len - 1]) / 2.0;
        for z in x.iter_mut() {
            *z -= mid;
        }
    }
    x
}

fn placement_simple(proper: &Proper, opts: &Options, item_ov: &[Option<f64>]) -> Vec<f64> {
    let n = proper.p_cross.len();
    let mut y = vec![0.0; n];
    for (l, layer) in proper.layers.iter().enumerate() {
        if l == 0 {
            let empty = HashMap::new();
            let xs = pack_desired(layer, &empty, proper, opts, item_ov);
            for (i, &v) in layer.iter().enumerate() {
                y[v] = xs[i];
            }
        } else {
            let mut desired = HashMap::new();
            for &v in layer {
                let mut vals = Vec::new();
                for &(u, b) in &proper.adj.preds[v] {
                    vals.push(y[u] + (b - 0.5) * 4.0);
                }
                if !vals.is_empty() {
                    desired.insert(v, vals.iter().sum::<f64>() / vals.len() as f64);
                }
            }
            let xs = pack_desired(layer, &desired, proper, opts, item_ov);
            for (i, &v) in layer.iter().enumerate() {
                y[v] = xs[i];
            }
        }
    }
    center_layer_layers(proper, &mut y);
    y
}

fn placement_linear_segments(proper: &Proper, opts: &Options, item_ov: &[Option<f64>]) -> Vec<f64> {
    let n = proper.p_cross.len();
    let mut seg = vec![usize::MAX; n];
    let mut segs: Vec<Vec<usize>> = Vec::new();
    for (l, layer) in proper.layers.iter().enumerate() {
        let mut used_here = vec![false; segs.len().max(1)];
        if l > 0 {
            // used_here sized after possible new segs; we maintain HashSet
        }
        let mut used_set: std::collections::HashSet<usize> = std::collections::HashSet::new();
        for &v in layer {
            let mut chosen = None;
            for &(p, _) in &proper.adj.preds[v] {
                let ps = seg[p];
                if ps != usize::MAX && !used_set.contains(&ps) {
                    chosen = Some(ps);
                    break;
                }
            }
            let s = match chosen {
                Some(s) => s,
                None => {
                    segs.push(Vec::new());
                    segs.len() - 1
                }
            };
            seg[v] = s;
            segs[s].push(v);
            used_set.insert(s);
        }
        let _ = &mut used_here;
    }
    let ns = segs.len();
    if ns == 0 {
        return placement_simple(proper, opts, item_ov);
    }
    let mut edges: Vec<BTreeMap<usize, f64>> = vec![BTreeMap::new(); ns];
    for layer in &proper.layers {
        for i in 1..layer.len() {
            let a = layer[i - 1];
            let b = layer[i];
            let sa = seg[a];
            let sb = seg[b];
            if sa == sb {
                continue;
            }
            let w = pair_sep(proper, opts, a, b, item_ov);
            let ent = edges[sa].entry(sb).or_insert(0.0);
            if w > *ent {
                *ent = w;
            }
        }
    }
    let mut indeg = vec![0usize; ns];
    for s in 0..ns {
        for &t in edges[s].keys() {
            indeg[t] += 1;
        }
    }
    let mut ready: BTreeMap<usize, usize> = BTreeMap::new();
    for s in 0..ns {
        if indeg[s] == 0 {
            ready.insert(s, s);
        }
    }
    let mut topo = Vec::with_capacity(ns);
    while let Some((_, s)) = ready.pop_first() {
        topo.push(s);
        for &t in edges[s].keys() {
            indeg[t] -= 1;
            if indeg[t] == 0 {
                ready.insert(t, t);
            }
        }
    }
    if topo.len() != ns {
        return placement_simple(proper, opts, item_ov);
    }
    let mut coord = vec![0.0f64; ns];
    for &s in &topo {
        for (&t, &w) in &edges[s] {
            coord[t] = coord[t].max(coord[s] + w);
        }
    }
    let mut y = vec![0.0; n];
    for v in 0..n {
        if seg[v] != usize::MAX {
            y[v] = coord[seg[v]];
        }
    }
    // Center longest-path-separated blocks so they share a common axis.
    let mut minl = f64::INFINITY;
    let mut maxr = f64::NEG_INFINITY;
    for i in 0..n {
        let w = proper.p_cross[i] / 2.0;
        minl = minl.min(y[i] - w);
        maxr = maxr.max(y[i] + w);
    }
    if minl.is_finite() && maxr.is_finite() {
        let mid = (minl + maxr) / 2.0;
        for v in y.iter_mut() {
            *v -= mid;
        }
    }
    y
}

fn bk_variant(
    proper: &Proper,
    opts: &Options,
    item_ov: &[Option<f64>],
    reverse_vert: bool,
    reverse_horiz: bool,
) -> Option<Vec<f64>> {
    let n = proper.p_cross.len();
    let mut adj_layers: Vec<Vec<usize>> = if reverse_vert {
        proper.layers.iter().rev().cloned().collect()
    } else {
        proper.layers.clone()
    };
    if reverse_horiz {
        for l in adj_layers.iter_mut() {
            l.reverse();
        }
    }
    let mut pos = vec![usize::MAX; n];
    for l in &adj_layers {
        for (i, &v) in l.iter().enumerate() {
            pos[v] = i;
        }
    }
    let mut root: Vec<usize> = (0..n).collect();
    for layer in &adj_layers {
        let mut prev_idx: i64 = -1;
        for &v in layer {
            let mut ws: Vec<usize> = if reverse_vert {
                proper.adj.succs[v]
                    .iter()
                    .map(|&(w, _)| w)
                    .filter(|&w| pos[w] != usize::MAX)
                    .collect()
            } else {
                proper.adj.preds[v]
                    .iter()
                    .map(|&(w, _)| w)
                    .filter(|&w| pos[w] != usize::MAX)
                    .collect()
            };
            if ws.is_empty() {
                continue;
            }
            ws.sort_by_key(|&w| (pos[w], w));
            let mp = (ws.len() as f64 - 1.0) / 2.0;
            let lo = mp.floor() as usize;
            let hi = mp.ceil() as usize;
            for i in lo..=hi {
                if i >= ws.len() {
                    continue;
                }
                let w = ws[i];
                if root[v] == v && (pos[w] as i64) > prev_idx {
                    root[v] = root[w];
                    prev_idx = pos[w] as i64;
                    break;
                }
            }
        }
    }
    // Block graph constraints between adjacent blocks in every layer.
    let mut edges: BTreeMap<usize, BTreeMap<usize, f64>> = BTreeMap::new();
    for layer in &adj_layers {
        let mut prev_node: Option<usize> = None;
        for &v in layer {
            if let Some(u) = prev_node {
                let ru = root[u];
                let rv = root[v];
                if ru != rv {
                    let w = pair_sep(proper, opts, u, v, item_ov);
                    let ent = edges.entry(ru).or_default().entry(rv).or_insert(0.0);
                    if w > *ent {
                        *ent = w;
                    }
                }
            }
            prev_node = Some(v);
        }
    }
    let mut blocks: std::collections::BTreeSet<usize> = (0..n).map(|v| root[v]).collect();
    for (u, m) in &edges {
        blocks.insert(*u);
        for &v in m.keys() {
            blocks.insert(v);
        }
    }
    let mut indeg: HashMap<usize, usize> = blocks.iter().map(|&b| (b, 0)).collect();
    for m in edges.values() {
        for &v in m.keys() {
            *indeg.entry(v).or_insert(0) += 1;
        }
    }
    let mut ready: BTreeMap<usize, usize> = indeg
        .iter()
        .filter(|&(_, d)| *d == 0)
        .map(|(&b, _)| (b, b))
        .collect();
    let mut topo = Vec::with_capacity(blocks.len());
    while let Some((_, b)) = ready.pop_first() {
        topo.push(b);
        if let Some(m) = edges.get(&b) {
            for &v in m.keys() {
                let e = indeg.get_mut(&v).unwrap();
                *e -= 1;
                if *e == 0 {
                    ready.insert(v, v);
                }
            }
        }
    }
    if topo.len() != blocks.len() {
        return None;
    }
    let mut coord: HashMap<usize, f64> = blocks.iter().map(|&b| (b, 0.0)).collect();
    for &b in &topo {
        let cb = coord[&b];
        if let Some(m) = edges.get(&b) {
            for (&v, &w) in m {
                let ent = coord.get_mut(&v).unwrap();
                if cb + w > *ent {
                    *ent = cb + w;
                }
            }
        }
    }
    // Second sweep: compact blocks toward the right boundary.
    for &b in topo.iter().rev() {
        if let Some(m) = edges.get(&b) {
            let mut limit = f64::INFINITY;
            for (&v, &w) in m {
                limit = limit.min(coord[&v] - w);
            }
            if limit.is_finite() {
                let cur = coord[&b];
                if limit > cur {
                    coord.insert(b, limit);
                }
            }
        }
    }
    let mut out = vec![0.0; n];
    for v in 0..n {
        let c = coord.get(&root[v]).copied().unwrap_or(0.0);
        out[v] = if reverse_horiz { -c } else { c };
    }
    Some(out)
}

fn placement_bk(proper: &Proper, opts: &Options, item_ov: &[Option<f64>]) -> Vec<f64> {
    let n = proper.p_cross.len();
    let variants_spec: Vec<(bool, bool)> = match opts.bk_alignment {
        BkAlignment::LeftUp => vec![(false, false)],
        BkAlignment::RightUp => vec![(false, true)],
        BkAlignment::LeftDown => vec![(true, false)],
        BkAlignment::RightDown => vec![(true, true)],
        BkAlignment::None | BkAlignment::Balanced => {
            vec![(false, false), (false, true), (true, false), (true, true)]
        }
    };
    let mut acc = vec![0.0f64; n];
    let mut got = 0usize;
    for (rv, rh) in variants_spec {
        if let Some(mut xs) = bk_variant(proper, opts, item_ov, rv, rh) {
            let mut minl = f64::INFINITY;
            let mut maxr = f64::NEG_INFINITY;
            for i in 0..n {
                let w = proper.p_cross[i] / 2.0;
                minl = minl.min(xs[i] - w);
                maxr = maxr.max(xs[i] + w);
            }
            if minl.is_finite() && maxr.is_finite() {
                let mid = (minl + maxr) / 2.0;
                for x in xs.iter_mut() {
                    *x -= mid;
                }
            }
            for i in 0..n {
                acc[i] += xs[i];
            }
            got += 1;
        }
    }
    if got == 0 {
        return placement_simple(proper, opts, item_ov);
    }
    let mut y: Vec<f64> = acc.into_iter().map(|v| v / got as f64).collect();
    // Enforce the fixed within-layer order exactly.
    for layer in &proper.layers {
        for i in 1..layer.len() {
            let a = layer[i - 1];
            let b = layer[i];
            let minv = y[a] + pair_sep(proper, opts, a, b, item_ov);
            if y[b] < minv {
                y[b] = minv;
            }
        }
    }
    center_layer_layers(proper, &mut y);
    y
}

fn layout_level(
    dims: &[(f64, f64)],
    edges: &[LayeredEdge],
    model: &[usize],
    port_bias: &[(f64, f64)],
    opts: &Options,
    item_ov_nn: &[Option<f64>],
    item_ov_layer: &[Option<f64>],
) -> Result<Vec<Pt>, LayoutFailure> {
    let m = dims.len();
    if m == 0 {
        return Ok(Vec::new());
    }
    if m == 1 {
        return Ok(vec![(0.0, 0.0)]);
    }
    let rank_dim = |i: usize| match opts.direction {
        Direction::Down | Direction::Up => dims[i].1,
        Direction::Right | Direction::Left => dims[i].0,
    };
    let cross_dim = |i: usize| match opts.direction {
        Direction::Down | Direction::Up => dims[i].0,
        Direction::Right | Direction::Left => dims[i].1,
    };
    // 1. Cycle breaking.
    let rev = break_cycles(m, edges, model, opts.cycle_breaking);
    let mut wedges: Vec<(usize, usize)> = Vec::new();
    for (i, e) in edges.iter().enumerate() {
        if e.u == e.v {
            continue;
        }
        if rev[i] {
            wedges.push((e.v, e.u));
        } else {
            wedges.push((e.u, e.v));
        }
    }
    // 2. Layering (normalize to 0..).
    let raw_ranks = layer_assign(m, &wedges, model, opts.layering, opts);
    let minr = raw_ranks.iter().copied().min().unwrap_or(0);
    let ranks: Vec<usize> = raw_ranks
        .iter()
        .map(|&r| (r - minr).max(0) as usize)
        .collect();
    // 3. Proper layered graph and crossing minimization.
    let item_cross: Vec<f64> = (0..m).map(cross_dim).collect();
    let mut proper = build_proper(m, &item_cross, model, edges, port_bias, &ranks, opts);
    crossing_minimize(&mut proper, opts);
    // 4. Cross-axis placement.
    let cross_y = match opts.placement {
        PlacementStrategy::Simple => placement_simple(&proper, opts, item_ov_nn),
        PlacementStrategy::LinearSegments => placement_linear_segments(&proper, opts, item_ov_nn),
        PlacementStrategy::BrandesKoepf => placement_bk(&proper, opts, item_ov_nn),
    };
    // 5. Rank-axis coordinates.
    let k = proper.layers.len();
    let mut thick = vec![0.0f64; k];
    for (l, layer) in proper.layers.iter().enumerate() {
        for &v in layer {
            if v < m {
                thick[l] = thick[l].max(rank_dim(v));
            }
        }
    }
    let mut layer_center = vec![0.0f64; k];
    let mut cursor = 0.0f64;
    for l in 0..k {
        if l > 0 {
            let mut gap = opts.space_node_layer;
            for &v in &proper.layers[l - 1] {
                if v < m {
                    if let Some(Some(x)) = item_ov_layer.get(v) {
                        gap = gap.max(*x);
                    }
                }
            }
            for &v in &proper.layers[l] {
                if v < m {
                    if let Some(Some(x)) = item_ov_layer.get(v) {
                        gap = gap.max(*x);
                    }
                }
            }
            gap = gap.max(opts.space_edge_node_layer);
            cursor += gap;
        }
        layer_center[l] = cursor + thick[l] / 2.0;
        cursor += thick[l];
    }
    let mut centers = vec![(0.0, 0.0); m];
    for i in 0..m {
        let r = ranks[i].min(k.saturating_sub(1));
        let rc = layer_center.get(r).copied().unwrap_or(0.0);
        let cc = cross_y.get(i).copied().unwrap_or(0.0);
        centers[i] = match opts.direction {
            Direction::Down => (cc, rc),
            Direction::Up => (cc, -rc),
            Direction::Right => (rc, cc),
            Direction::Left => (-rc, cc),
        };
    }
    Ok(centers)
}

fn compute_port_biases(
    g: &Graph,
    nlist: &[usize],
    local_of: &[usize],
    node_ports: &[NodePorts],
    ends: &[(String, String)],
) -> Vec<(f64, f64)> {
    let mut fracs: Vec<Vec<(String, f64)>> = Vec::with_capacity(nlist.len());
    for li in 0..nlist.len() {
        let ports = &node_ports[li].ports;
        let mut map: Vec<(String, f64)> = Vec::new();
        for p in ports {
            let mut group: Vec<&PortDef> = ports
                .iter()
                .filter(|q| q.side == p.side && q.side.is_some())
                .collect();
            let frac = if p.side.is_some() {
                group.sort_by(|a, b| {
                    (a.order.unwrap_or(i64::MAX / 2), a.decl)
                        .cmp(&(b.order.unwrap_or(i64::MAX / 2), b.decl))
                });
                let pos = group.iter().position(|q| q.name == p.name).unwrap_or(0);
                let k = group.len();
                if let Some(r) = p.ratio {
                    r
                } else if let Some((x, y)) = p.fixed {
                    match p.side.unwrap() {
                        PortSide::North | PortSide::South => x,
                        _ => y,
                    }
                } else {
                    (pos + 1) as f64 / (k + 1) as f64
                }
            } else if let Some(r) = p.ratio {
                r
            } else if let Some((x, _)) = p.fixed {
                x
            } else {
                let group: Vec<&PortDef> = ports.iter().filter(|q| q.side.is_none()).collect();
                let mut g2 = group;
                g2.sort_by_key(|q| q.decl);
                let pos = g2.iter().position(|q| q.name == p.name).unwrap_or(0);
                (pos + 1) as f64 / (g2.len() + 1) as f64
            };
            map.push((p.name.clone(), frac.clamp(0.0, 1.0)));
        }
        fracs.push(map);
    }
    let mut out = Vec::with_capacity(g.edges.len());
    for (ei, e) in g.edges.iter().enumerate() {
        let (traw, hraw) = ends.get(ei).cloned().unwrap_or_default();
        let tb = local_of
            .get(e.tail)
            .copied()
            .filter(|&li| li < nlist.len())
            .and_then(|_| parse_end(&traw).ok())
            .and_then(|end| end.name)
            .and_then(|name| {
                fracs
                    .get(local_of[e.tail])
                    .and_then(|v| v.iter().find(|(n, _)| *n == name).map(|(_, f)| *f))
            })
            .unwrap_or(0.5);
        let hb = local_of
            .get(e.head)
            .copied()
            .filter(|&li| li < nlist.len())
            .and_then(|_| parse_end(&hraw).ok())
            .and_then(|end| end.name)
            .and_then(|name| {
                fracs
                    .get(local_of[e.head])
                    .and_then(|v| v.iter().find(|(n, _)| *n == name).map(|(_, f)| *f))
            })
            .unwrap_or(0.5);
        out.push((tb, hb));
    }
    out
}

#[derive(Clone, Default)]
struct CLayout {
    size: (f64, f64),
    nodes: BTreeMap<usize, Pt>,
    boxes: BTreeMap<usize, Rect>,
}

struct BuildCtx<'a> {
    g: &'a Graph,
    nlist: &'a [usize],
    local_of: &'a [usize],
    clusters: &'a [ClusterInfo],
    base_opts: &'a Options,
    port_bias: &'a [(f64, f64)],
    node_w: &'a [f64],
    node_h: &'a [f64],
    layouts: Vec<Option<CLayout>>,
}

impl<'a> BuildCtx<'a> {
    fn node_override(&self, li: usize, attr: &str) -> Result<Option<f64>, LayoutFailure> {
        let gid = self.nlist[li];
        if let Some(raw) = self.g.node_attr(gid, attr) {
            if !raw.trim().is_empty() {
                return opt_number(attr, raw).map(Some);
            }
        }
        Ok(None)
    }

    fn build(&mut self, container: Option<usize>) -> Result<CLayout, LayoutFailure> {
        let n = self.nlist.len();
        let mut items: Vec<ItemRef> = Vec::new();
        let opts;
        if let Some(ci) = container {
            let c = &self.clusters[ci];
            for &l in &c.direct_nodes {
                items.push(ItemRef::Leaf(l));
            }
            for &ch in &c.children {
                items.push(ItemRef::Cluster(ch));
            }
            opts = parse_options(self.g, &c.path, self.base_opts)?;
        } else {
            let mut in_top = vec![false; n];
            for c in self.clusters.iter() {
                if c.parent.is_none() {
                    for &l in &c.all_nodes {
                        if l < n {
                            in_top[l] = true;
                        }
                    }
                }
            }
            for l in 0..n {
                if !in_top[l] {
                    items.push(ItemRef::Leaf(l));
                }
            }
            for (ci, c) in self.clusters.iter().enumerate() {
                if c.parent.is_none() {
                    items.push(ItemRef::Cluster(ci));
                }
            }
            opts = self.base_opts.clone();
        }
        let m = items.len();
        if container.is_none() && m == 0 {
            return Ok(CLayout::default());
        }
        // Recursively lay out child clusters.
        for it in &items {
            if let ItemRef::Cluster(ch) = *it {
                if self.layouts[ch].is_none() {
                    let cl = self.build(Some(ch))?;
                    self.layouts[ch] = Some(cl);
                }
            }
        }
        let mut dims: Vec<(f64, f64)> = Vec::with_capacity(m);
        let mut model: Vec<usize> = Vec::with_capacity(m);
        let mut ov_nn: Vec<Option<f64>> = Vec::with_capacity(m);
        let mut ov_layer: Vec<Option<f64>> = Vec::with_capacity(m);
        for it in &items {
            match *it {
                ItemRef::Leaf(l) => {
                    dims.push((self.node_w[l], self.node_h[l]));
                    model.push(l);
                    ov_nn.push(self.node_override(l, "elk.spacing.nodeNode")?);
                    ov_layer
                        .push(self.node_override(l, "elk.layered.spacing.nodeNodeBetweenLayers")?);
                }
                ItemRef::Cluster(ch) => {
                    let sz = self.layouts[ch]
                        .as_ref()
                        .map(|x| x.size)
                        .unwrap_or((0.0, 0.0));
                    dims.push(sz);
                    model.push(
                        self.clusters[ch]
                            .all_nodes
                            .first()
                            .copied()
                            .unwrap_or(n + ch),
                    );
                    ov_nn.push(None);
                    ov_layer.push(None);
                }
            }
        }
        if item_is_empty(container, &items) {
            let pt = (0.0, 0.0);
            let _ = pt;
        }
        // Map local nodes to their top-level item in this container.
        let mut node_item = vec![usize::MAX; n];
        for (idx, it) in items.iter().enumerate() {
            match *it {
                ItemRef::Leaf(l) => {
                    if l < n {
                        node_item[l] = idx;
                    }
                }
                ItemRef::Cluster(ch) => {
                    for &l in &self.clusters[ch].all_nodes {
                        if l < n {
                            node_item[l] = idx;
                        }
                    }
                }
            }
        }
        let mut edges: Vec<LayeredEdge> = Vec::new();
        for (ei, e) in self.g.edges.iter().enumerate() {
            let u = *self.local_of.get(e.tail).unwrap_or(&usize::MAX);
            let v = *self.local_of.get(e.head).unwrap_or(&usize::MAX);
            if u >= n || v >= n {
                continue;
            }
            let iu = node_item[u];
            let iv = node_item[v];
            if iu == usize::MAX || iv == usize::MAX || iu == iv {
                continue;
            }
            edges.push(LayeredEdge {
                orig: ei,
                u: iu,
                v: iv,
            });
        }
        let centers = if m == 0 {
            Vec::new()
        } else {
            layout_level(
                &dims,
                &edges,
                &model,
                self.port_bias,
                &opts,
                &ov_nn,
                &ov_layer,
            )?
        };
        let mut nodes_map: BTreeMap<usize, Pt> = BTreeMap::new();
        let mut boxes_map: BTreeMap<usize, Rect> = BTreeMap::new();
        let mut cminx = f64::INFINITY;
        let mut cminy = f64::INFINITY;
        let mut cmaxx = f64::NEG_INFINITY;
        let mut cmaxy = f64::NEG_INFINITY;
        for (idx, it) in items.iter().enumerate() {
            if idx >= centers.len() {
                break;
            }
            let c = centers[idx];
            match *it {
                ItemRef::Leaf(l) => {
                    nodes_map.insert(l, c);
                    let r = Rect::from_center(c, dims[idx].0, dims[idx].1);
                    cminx = cminx.min(r.x0);
                    cminy = cminy.min(r.y0);
                    cmaxx = cmaxx.max(r.x1);
                    cmaxy = cmaxy.max(r.y1);
                }
                ItemRef::Cluster(ch) => {
                    let Some(cl) = self.layouts[ch].as_ref() else {
                        continue;
                    };
                    let tl = (c.0 - cl.size.0 / 2.0, c.1 - cl.size.1 / 2.0);
                    for (&ln, &p) in &cl.nodes {
                        nodes_map.insert(ln, (p.0 + tl.0, p.1 + tl.1));
                    }
                    for (&cci, &r) in &cl.boxes {
                        let rr = Rect {
                            x0: r.x0 + tl.0,
                            y0: r.y0 + tl.1,
                            x1: r.x1 + tl.0,
                            y1: r.y1 + tl.1,
                        };
                        boxes_map.insert(cci, rr);
                    }
                    let own = Rect {
                        x0: tl.0,
                        y0: tl.1,
                        x1: tl.0 + cl.size.0,
                        y1: tl.1 + cl.size.1,
                    };
                    boxes_map.insert(ch, own);
                    cminx = cminx.min(own.x0);
                    cminy = cminy.min(own.y0);
                    cmaxx = cmaxx.max(own.x1);
                    cmaxy = cmaxy.max(own.y1);
                }
            }
        }
        if let Some(ci) = container {
            if !cminx.is_finite() {
                cminx = 0.0;
                cminy = 0.0;
                cmaxx = 0.0;
                cmaxy = 0.0;
            }
            let pad = opts.padding;
            let cw = (cmaxx - cminx).max(0.0);
            let ch = (cmaxy - cminy).max(0.0);
            let outer_w = cw + pad.left + pad.right;
            let outer_h = ch + pad.top + pad.bottom;
            let sx = pad.left - cminx;
            let sy = pad.top - cminy;
            for p in nodes_map.values_mut() {
                p.0 += sx;
                p.1 += sy;
            }
            for r in boxes_map.values_mut() {
                r.x0 += sx;
                r.x1 += sx;
                r.y0 += sy;
                r.y1 += sy;
            }
            boxes_map.insert(
                ci,
                Rect {
                    x0: 0.0,
                    y0: 0.0,
                    x1: outer_w,
                    y1: outer_h,
                },
            );
            Ok(CLayout {
                size: (outer_w, outer_h),
                nodes: nodes_map,
                boxes: boxes_map,
            })
        } else {
            Ok(CLayout {
                size: ((cmaxx - cminx).max(0.0), (cmaxy - cminy).max(0.0)),
                nodes: nodes_map,
                boxes: boxes_map,
            })
        }
    }
}

fn item_is_empty(container: Option<usize>, items: &[ItemRef]) -> bool {
    container.is_some() && items.is_empty()
}

#[derive(Clone, Copy)]
struct ResolvedPort {
    side: PortSide,
    point: Pt,
}
#[derive(Clone, Copy)]
struct EdgeEnd {
    anchor: Pt,
    normal: Pt,
}

fn resolve_ports_and_edges(
    g: &Graph,
    nlist: &[usize],
    local_of: &[usize],
    node_ports: &[NodePorts],
    centers: &[Pt],
    dims: &[(f64, f64)],
    ends: &[(String, String)],
    opts: &Options,
) -> (Vec<Vec<(String, ResolvedPort)>>, Vec<(EdgeEnd, EdgeEnd)>) {
    let n = nlist.len();
    let rects: Vec<Rect> = (0..n)
        .map(|i| Rect::from_center(centers[i], dims[i].0, dims[i].1))
        .collect();
    // Collect endpoint-declared sides and neighbor coordinates per named port.
    let mut end_sides: HashMap<(usize, String), PortSide> = HashMap::new();
    let mut port_neighbors: HashMap<(usize, String), Vec<Pt>> = HashMap::new();
    for (ei, e) in g.edges.iter().enumerate() {
        let u = *local_of.get(e.tail).unwrap_or(&usize::MAX);
        let v = *local_of.get(e.head).unwrap_or(&usize::MAX);
        if u >= n || v >= n {
            continue;
        }
        let (traw, hraw) = ends.get(ei).cloned().unwrap_or_default();
        for (is_tail, raw, own, other) in
            [(true, traw.as_str(), u, v), (false, hraw.as_str(), u, v)]
        {
            let (own, other) = if is_tail { (own, other) } else { (other, own) };
            let Ok(end) = parse_end(raw) else { continue };
            if let Some(name) = end.name {
                if let Some(s) = end.side {
                    end_sides.entry((own, name.clone())).or_insert(s);
                }
                port_neighbors
                    .entry((own, name))
                    .or_default()
                    .push(centers[other]);
            }
        }
    }
    let mut resolved: Vec<Vec<(String, ResolvedPort)>> = vec![Vec::new(); n];
    for li in 0..n {
        let boxr = rects[li];
        let mut sides: Vec<(usize, PortSide)> = Vec::new();
        for (pi, p) in node_ports[li].ports.iter().enumerate() {
            let side = if let Some(s) = p.side {
                s
            } else if let Some(&s) = end_sides.get(&(li, p.name.clone())) {
                s
            } else if let Some(ns) = port_neighbors.get(&(li, p.name.clone())) {
                let cx = centers[li].0;
                let cy = centers[li].1;
                let mut sx = 0.0;
                let mut sy = 0.0;
                for &q in ns {
                    sx += q.0 - cx;
                    sy += q.1 - cy;
                }
                if sx.abs() >= sy.abs() && sx.abs() > 1e-9 {
                    if sx > 0.0 {
                        PortSide::East
                    } else {
                        PortSide::West
                    }
                } else if sy.abs() > 1e-9 {
                    if sy > 0.0 {
                        PortSide::South
                    } else {
                        PortSide::North
                    }
                } else {
                    default_side(opts.direction, true)
                }
            } else {
                PortSide::South
            };
            sides.push((pi, side));
        }
        // Group by axis side for ordering.
        let axis_sides = [
            PortSide::North,
            PortSide::East,
            PortSide::South,
            PortSide::West,
        ];
        let mut anchors: Vec<Option<ResolvedPort>> = vec![None; node_ports[li].ports.len()];
        for side in axis_sides {
            let mut group: Vec<(usize, PortSide)> = sides
                .iter()
                .copied()
                .filter(|&(_pi, s)| !s.is_corner() && s == side)
                .collect();
            if group.is_empty() {
                continue;
            }
            let free_auto = group
                .iter()
                .any(|&(pi, _)| node_ports[li].ports[pi].side.is_none());
            if free_auto {
                group.sort_by(|&(a, _), &(b, _)| {
                    let pa = &node_ports[li].ports[a];
                    let pb = &node_ports[li].ports[b];
                    let ka = neighbor_coord(&port_neighbors, li, &pa.name, side, centers[li]);
                    let kb = neighbor_coord(&port_neighbors, li, &pb.name, side, centers[li]);
                    ka.partial_cmp(&kb)
                        .unwrap_or(std::cmp::Ordering::Equal)
                        .then(pa.decl.cmp(&pb.decl))
                });
            } else {
                group.sort_by(|&(a, _), &(b, _)| {
                    let pa = &node_ports[li].ports[a];
                    let pb = &node_ports[li].ports[b];
                    (pa.order.unwrap_or(i64::MAX / 2), pa.decl)
                        .cmp(&(pb.order.unwrap_or(i64::MAX / 2), pb.decl))
                });
            }
            let k = group.len();
            let side_len = match side {
                PortSide::North | PortSide::South => boxr.width(),
                _ => boxr.height(),
            };
            let step = if k <= 1 {
                f64::INFINITY
            } else {
                let even = side_len / (k + 1) as f64;
                let wanted = opts.space_port_port.max(even);
                wanted.min(side_len / (k - 1) as f64)
            };
            for (slot, (pi, _)) in group.iter().enumerate() {
                let p = &node_ports[li].ports[*pi];
                let frac_default = if k <= 1 || !step.is_finite() || side_len <= 1e-9 {
                    0.5
                } else {
                    (0.5 + ((slot as f64) - (k as f64 - 1.0) / 2.0) * step / side_len)
                        .clamp(0.0, 1.0)
                };
                let point = if let Some((px, py)) = p.fixed {
                    if p.mode == PortMode::FixedPos
                        || p.mode == PortMode::Free
                        || p.mode == PortMode::FixedRatio
                    {
                        (boxr.x0 + px * boxr.width(), boxr.y0 + py * boxr.height())
                    } else {
                        side.side_point_kl(boxr, frac_default)
                    }
                } else if let Some(r) = p.ratio {
                    side.side_point_kl(boxr, r)
                } else {
                    side.side_point_kl(boxr, frac_default)
                };
                anchors[*pi] = Some(ResolvedPort { side, point });
            }
        }
        // Corner-side ports are fixed points.
        for (pi, s) in &sides {
            if anchors[*pi].is_some() {
                continue;
            }
            let p = &node_ports[li].ports[*pi];
            let side = if s.is_corner() { *s } else { s.axis_side() };
            let point = if let Some((px, py)) = p.fixed {
                (boxr.x0 + px * boxr.width(), boxr.y0 + py * boxr.height())
            } else if let Some(r) = p.ratio {
                side.side_point_kl(boxr, r)
            } else {
                side.side_point_kl(boxr, 0.5)
            };
            anchors[*pi] = Some(ResolvedPort { side, point });
        }
        for (pi, p) in node_ports[li].ports.iter().enumerate() {
            if let Some(rp) = anchors[pi] {
                resolved[li].push((p.name.clone(), rp));
            }
        }
    }
    // Resolve each edge endpoint.
    let mut edge_ends: Vec<(EdgeEnd, EdgeEnd)> = Vec::with_capacity(g.edges.len());
    for (ei, e) in g.edges.iter().enumerate() {
        let u = *local_of.get(e.tail).unwrap_or(&usize::MAX);
        let v = *local_of.get(e.head).unwrap_or(&usize::MAX);
        if u >= n || v >= n {
            edge_ends.push((
                EdgeEnd {
                    anchor: (0.0, 0.0),
                    normal: (0.0, 1.0),
                },
                EdgeEnd {
                    anchor: (0.0, 0.0),
                    normal: (0.0, -1.0),
                },
            ));
            continue;
        }
        let (traw, hraw) = ends.get(ei).cloned().unwrap_or_default();
        let te = resolve_end(
            true,
            u,
            v,
            &traw,
            &resolved,
            &rects,
            centers,
            opts.direction,
        );
        let he = resolve_end(
            false,
            v,
            u,
            &hraw,
            &resolved,
            &rects,
            centers,
            opts.direction,
        );
        edge_ends.push((te, he));
    }
    (resolved, edge_ends)
}

fn default_side(dir: Direction, is_tail: bool) -> PortSide {
    match (dir, is_tail) {
        (Direction::Down, true) => PortSide::South,
        (Direction::Down, false) => PortSide::North,
        (Direction::Up, true) => PortSide::North,
        (Direction::Up, false) => PortSide::South,
        (Direction::Right, true) => PortSide::East,
        (Direction::Right, false) => PortSide::West,
        (Direction::Left, true) => PortSide::West,
        (Direction::Left, false) => PortSide::East,
    }
}

fn neighbor_coord(
    map: &HashMap<(usize, String), Vec<Pt>>,
    li: usize,
    name: &str,
    side: PortSide,
    own: Pt,
) -> f64 {
    let Some(v) = map.get(&(li, name.to_string())) else {
        return 0.0;
    };
    if v.is_empty() {
        return 0.0;
    }
    let _ = own;
    match side {
        PortSide::North | PortSide::South => v.iter().map(|p| p.0).sum::<f64>() / v.len() as f64,
        _ => v.iter().map(|p| p.1).sum::<f64>() / v.len() as f64,
    }
}

fn resolve_end(
    is_tail: bool,
    own: usize,
    other: usize,
    raw: &str,
    resolved: &[Vec<(String, ResolvedPort)>],
    rects: &[Rect],
    centers: &[Pt],
    dir: Direction,
) -> EdgeEnd {
    let Ok(end) = parse_end(raw) else {
        return EdgeEnd {
            anchor: centers[own],
            normal: default_side(dir, is_tail).normal_kl(),
        };
    };
    if let Some(name) = &end.name {
        if let Some((_, rp)) = resolved[own].iter().find(|(n, _)| n == name) {
            let side = end.side.map(|s| s.axis_side()).unwrap_or(rp.side);
            return EdgeEnd {
                anchor: rp.point,
                normal: side.normal_kl(),
            };
        }
    }
    if let Some(s) = end.side {
        let side = s.axis_side_or_corner();
        let p = side.side_point_kl(rects[own], 0.5);
        return EdgeEnd {
            anchor: p,
            normal: side.normal_kl(),
        };
    }
    let (dx, dy) = (
        centers[other].0 - centers[own].0,
        centers[other].1 - centers[own].1,
    );
    let side = if dx.abs() > 1e-9 || dy.abs() > 1e-9 {
        if dx.abs() >= dy.abs() {
            if dx > 0.0 {
                PortSide::East
            } else {
                PortSide::West
            }
        } else if dy > 0.0 {
            PortSide::South
        } else {
            PortSide::North
        }
    } else {
        default_side(dir, is_tail)
    };
    let r = rects[own];
    let frac = match side {
        PortSide::North | PortSide::South => {
            if r.width() > 1e-9 {
                ((centers[other].0 - r.x0) / r.width()).clamp(0.0, 1.0)
            } else {
                0.5
            }
        }
        _ => {
            if r.height() > 1e-9 {
                ((centers[other].1 - r.y0) / r.height()).clamp(0.0, 1.0)
            } else {
                0.5
            }
        }
    };
    let p = side.side_point_kl(r, frac);
    EdgeEnd {
        anchor: p,
        normal: side.normal_kl(),
    }
}

impl PortSide {
    fn axis_side_or_corner(self) -> PortSide {
        self
    }
}

fn dedupe_points(pts: Vec<Pt>) -> Vec<Pt> {
    let mut out: Vec<Pt> = Vec::with_capacity(pts.len());
    for p in pts {
        if !p.0.is_finite() || !p.1.is_finite() {
            continue;
        }
        if out
            .last()
            .is_none_or(|l| (l.0 - p.0).abs() > 1e-7 || (l.1 - p.1).abs() > 1e-7)
        {
            out.push(p);
        }
    }
    out
}

fn simplify_ortho(pts: Vec<Pt>) -> Vec<Pt> {
    let mut out: Vec<Pt> = Vec::with_capacity(pts.len());
    for p in dedupe_points(pts) {
        while out.len() >= 2 {
            let a = out[out.len() - 2];
            let b = out[out.len() - 1];
            let same_x = (a.0 - b.0).abs() < 1e-6 && (b.0 - p.0).abs() < 1e-6;
            let same_y = (a.1 - b.1).abs() < 1e-6 && (b.1 - p.1).abs() < 1e-6;
            if same_x || same_y {
                out.pop();
            } else {
                break;
            }
        }
        out.push(p);
    }
    out
}

fn orthogonalize(pts: Vec<Pt>) -> Vec<Pt> {
    let d = dedupe_points(pts);
    if d.len() <= 1 {
        return d;
    }
    let mut out = vec![d[0]];
    for i in 1..d.len() {
        let a = *out.last().unwrap();
        let b = d[i];
        let dx = (a.0 - b.0).abs() > 1e-6;
        let dy = (a.1 - b.1).abs() > 1e-6;
        if dx && dy {
            out.push((b.0, a.1));
        }
        out.push(b);
    }
    simplify_ortho(out)
}

fn segment_hits_rect(a: Pt, b: Pt, r: Rect) -> bool {
    let eps = 1e-6;
    let mut t0 = 0.0f64;
    let mut t1 = 1.0f64;
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    for (p, d, lo, hi) in [
        (a.0, dx, r.x0 + eps, r.x1 - eps),
        (a.1, dy, r.y0 + eps, r.y1 - eps),
    ] {
        if lo >= hi {
            return false;
        }
        if d.abs() < 1e-9 {
            if p <= lo || p >= hi {
                return false;
            }
        } else {
            let ta = (lo - p) / d;
            let tb = (hi - p) / d;
            let (lo_t, hi_t) = if ta <= tb { (ta, tb) } else { (tb, ta) };
            t0 = t0.max(lo_t);
            t1 = t1.min(hi_t);
            if t0 >= t1 - 1e-9 {
                return false;
            }
        }
    }
    t1 > t0 + 1e-9 && t1 > 0.0 && t0 < 1.0
}

fn self_loop_route(a: &EdgeEnd, b: &EdgeEnd, rect: Rect, clear: f64) -> Vec<Pt> {
    let c = clear.clamp(8.0, 60.0);
    let p1 = (a.anchor.0 + a.normal.0 * c, a.anchor.1 + a.normal.1 * c);
    let p2 = (b.anchor.0 + b.normal.0 * c, b.anchor.1 + b.normal.1 * c);
    let mut pts = vec![a.anchor, p1];
    if (p1.0 - p2.0).abs() < 1e-6 && (p1.1 - p2.1).abs() < 1e-6 {
        let perp = (-a.normal.1, a.normal.0);
        let q = (p1.0 + perp.0 * c, p1.1 + perp.1 * c);
        pts.push(q);
        pts.push(p2);
    } else if (p1.0 - p2.0).abs() > 1e-6 && (p1.1 - p2.1).abs() > 1e-6 {
        let c1 = (p2.0, p1.1);
        let c2 = (p1.0, p2.1);
        let outside = |p: Pt| {
            !(p.0 > rect.x0 - 0.1
                && p.0 < rect.x1 + 0.1
                && p.1 > rect.y0 - 0.1
                && p.1 < rect.y1 + 0.1)
        };
        let corner = if outside(c1) || !outside(c2) { c1 } else { c2 };
        pts.push(corner);
        pts.push(p2);
    } else {
        pts.push(p2);
    }
    pts.push(b.anchor);
    orthogonalize(pts)
}

fn seg_penalty_points(a: Pt, b: Pt, existing: &[(Pt, Pt)], edge_edge: f64) -> u64 {
    let mut pen = 0.0f64;
    let horiz = (a.1 - b.1).abs() < 1e-6;
    let gap = edge_edge.max(0.5);
    for &(s, t) in existing {
        let sh = (s.1 - t.1).abs() < 1e-6;
        if horiz && sh {
            if (a.1 - s.1).abs() < gap {
                let (ax0, ax1) = (a.0.min(b.0), a.0.max(b.0));
                let (sx0, sx1) = (s.0.min(t.0), s.0.max(t.0));
                if ax0 < sx1 - 1e-6 && ax1 > sx0 + 1e-6 {
                    pen += 5000.0;
                }
            }
        } else if !horiz && !sh {
            if (a.0 - s.0).abs() < gap {
                let (ay0, ay1) = (a.1.min(b.1), a.1.max(b.1));
                let (sy0, sy1) = (s.1.min(t.1), s.1.max(t.1));
                if ay0 < sy1 - 1e-6 && ay1 > sy0 + 1e-6 {
                    pen += 5000.0;
                }
            }
        } else if horiz && !sh {
            let (sx0, sx1) = (s.0.min(t.0), s.0.max(t.0));
            let (ay0, ay1) = (a.1.min(b.1), a.1.max(b.1));
            let (sy0, sy1) = (s.1.min(t.1), s.1.max(t.1));
            let (ax0, ax1) = (a.0.min(b.0), a.0.max(b.0));
            if a.1 > sy0 + 1e-6 && a.1 < sy1 - 1e-6 && s.0 > ax0 + 1e-6 && s.0 < ax1 - 1e-6 {
                pen += 80.0;
            }
            let _ = (sx0, sx1, ay0, ay1);
        } else {
            let (sy0, sy1) = (s.1.min(t.1), s.1.max(t.1));
            let (ax0, ax1) = (a.0.min(b.0), a.0.max(b.0));
            let (sx0, sx1) = (s.0.min(t.0), s.0.max(t.0));
            let (ay0, ay1) = (a.1.min(b.1), a.1.max(b.1));
            if a.0 > sx0 + 1e-6 && a.0 < sx1 - 1e-6 && s.1 > ay0 + 1e-6 && s.1 < ay1 - 1e-6 {
                pen += 80.0;
            }
            let _ = (sy0, sy1, ax0, ax1);
        }
    }
    pen.round().max(0.0) as u64
}

fn unique_sorted(mut v: Vec<f64>, with_mid: bool) -> Vec<f64> {
    v.retain(|x| x.is_finite());
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mut out: Vec<f64> = Vec::with_capacity(v.len() * 2);
    for x in v {
        if out.last().is_none_or(|l| (x - *l).abs() > 1e-6) {
            out.push(x);
        }
    }
    if with_mid && out.len() >= 2 && out.len() <= 180 {
        let mut with = Vec::with_capacity(out.len() * 2);
        for i in 0..out.len() {
            with.push(out[i]);
            if i + 1 < out.len() {
                let mid = (out[i] + out[i + 1]) / 2.0;
                if (mid - out[i]).abs() > 1e-6 && (out[i + 1] - mid).abs() > 1e-6 {
                    with.push(mid);
                }
            }
        }
        out = with;
    }
    out
}

fn find_coord(v: &[f64], x: f64) -> usize {
    let mut best = 0usize;
    let mut bd = f64::INFINITY;
    for (i, &c) in v.iter().enumerate() {
        let d = (c - x).abs();
        if d < bd {
            bd = d;
            best = i;
        }
    }
    best
}

fn route_orthogonal(
    tail: &EdgeEnd,
    head: &EdgeEnd,
    own_u: usize,
    own_v: usize,
    rects: &[Rect],
    opts: &Options,
    existing: &[(Pt, Pt)],
) -> Vec<Pt> {
    if own_u == own_v {
        let clear = opts.space_self_loop;
        return self_loop_route(tail, head, rects[own_u], clear);
    }
    let stub_len = opts.space_edge_node.min(4.0).max(1.0);
    let t_stub = (
        tail.anchor.0 + tail.normal.0 * stub_len,
        tail.anchor.1 + tail.normal.1 * stub_len,
    );
    let h_stub = (
        head.anchor.0 + head.normal.0 * stub_len,
        head.anchor.1 + head.normal.1 * stub_len,
    );
    let obs: Vec<Rect> = rects
        .iter()
        .enumerate()
        .map(|(i, &r)| {
            let m = if i == own_u || i == own_v {
                0.0
            } else {
                opts.space_edge_node.max(0.0)
            };
            r.expand(m)
        })
        .collect();
    let mut xs_raw = Vec::new();
    let mut ys_raw = Vec::new();
    for r in &obs {
        xs_raw.push(r.x0);
        xs_raw.push(r.x1);
        ys_raw.push(r.y0);
        ys_raw.push(r.y1);
    }
    for p in [tail.anchor, head.anchor, t_stub, h_stub] {
        xs_raw.push(p.0);
        ys_raw.push(p.1);
    }
    let xs = unique_sorted(xs_raw, true);
    let ys = unique_sorted(ys_raw, true);
    let nx = xs.len();
    let ny = ys.len();
    if nx < 2 || ny < 2 {
        return orthogonalize(vec![tail.anchor, t_stub, h_stub, head.anchor]);
    }
    let sx = find_coord(&xs, t_stub.0);
    let sy = find_coord(&ys, t_stub.1);
    let gx = find_coord(&xs, h_stub.0);
    let gy = find_coord(&ys, h_stub.1);
    const Q: f64 = 64.0;
    let eps = 1e-6;
    let point_ok = |xi: usize, yi: usize| -> bool {
        let p = (xs[xi], ys[yi]);
        !obs.iter()
            .any(|r| p.0 > r.x0 + eps && p.0 < r.x1 - eps && p.1 > r.y0 + eps && p.1 < r.y1 - eps)
    };
    let h_ok = |xi: usize, yi: usize| -> bool {
        let (xa, xb) = (xs[xi], xs[xi + 1]);
        let y = ys[yi];
        !obs.iter()
            .any(|r| y > r.y0 + eps && y < r.y1 - eps && xa < r.x1 - eps && xb > r.x0 + eps)
    };
    let v_ok = |xi: usize, yi: usize| -> bool {
        let (ya, yb) = (ys[yi], ys[yi + 1]);
        let x = xs[xi];
        !obs.iter()
            .any(|r| x > r.x0 + eps && x < r.x1 - eps && ya < r.y1 - eps && yb > r.y0 + eps)
    };
    let states = nx * ny * 3;
    let mut dist = vec![u64::MAX; states];
    let mut parent = vec![usize::MAX; states];
    let idx_of = |xi: usize, yi: usize, dir: usize| -> usize { ((yi * nx + xi) * 3) + dir };
    let mut heap: BinaryHeap<std::cmp::Reverse<(u64, usize)>> = BinaryHeap::new();
    if !point_ok(sx, sy) || !point_ok(gx, gy) {
        return fallback_ortho(tail, head, t_stub, h_stub);
    }
    let start = idx_of(sx, sy, 0);
    dist[start] = 0;
    heap.push(std::cmp::Reverse((0, start)));
    let mut found: Option<usize> = None;
    while let Some(std::cmp::Reverse((cost, st))) = heap.pop() {
        if cost != dist[st] {
            continue;
        }
        let dir = st % 3;
        let cell = st / 3;
        let xi = cell % nx;
        let yi = cell / nx;
        if xi == gx && yi == gy {
            found = Some(st);
            break;
        }
        let p = (xs[xi], ys[yi]);
        for (dx, dy, ndir) in [(-1i32, 0i32, 1usize), (1, 0, 1), (0, -1, 2), (0, 1, 2)] {
            let nxi_i = xi as i32 + dx;
            let nyi_i = yi as i32 + dy;
            if nxi_i < 0 || nyi_i < 0 || nxi_i >= nx as i32 || nyi_i >= ny as i32 {
                continue;
            }
            let nxi = nxi_i as usize;
            let nyi = nyi_i as usize;
            if !point_ok(nxi, nyi) {
                continue;
            }
            if dx != 0 {
                let left = xi.min(nxi);
                if !h_ok(left, yi) {
                    continue;
                }
            } else {
                let top = yi.min(nyi);
                if !v_ok(xi, top) {
                    continue;
                }
            }
            let q = (xs[nxi], ys[nyi]);
            let length = (q.0 - p.0).abs() + (q.1 - p.1).abs();
            let mut extra = (length * Q).round() as u64;
            if dir != 0 && dir != ndir {
                extra = extra.saturating_add((20.0 * Q) as u64);
            }
            let pen = seg_penalty_points(
                p,
                q,
                existing,
                opts.space_edge_edge.max(opts.space_edge_edge_layer),
            );
            extra = extra.saturating_add((pen as f64 * Q) as u64);
            let nst = idx_of(nxi, nyi, ndir);
            let nc = cost.saturating_add(extra);
            if nc < dist[nst] {
                dist[nst] = nc;
                parent[nst] = st;
                heap.push(std::cmp::Reverse((nc, nst)));
            }
        }
    }
    let Some(mut cur) = found else {
        return fallback_ortho(tail, head, t_stub, h_stub);
    };
    let mut grid_pts: Vec<Pt> = Vec::new();
    loop {
        let cell = cur / 3;
        let xi = cell % nx;
        let yi = cell / nx;
        grid_pts.push((xs[xi], ys[yi]));
        let par = parent[cur];
        if par == usize::MAX {
            break;
        }
        cur = par;
    }
    grid_pts.reverse();
    let mut pts = Vec::with_capacity(grid_pts.len() + 4);
    pts.push(tail.anchor);
    pts.extend(grid_pts);
    pts.push(head.anchor);
    simplify_ortho(pts)
}

fn fallback_ortho(tail: &EdgeEnd, head: &EdgeEnd, t_stub: Pt, h_stub: Pt) -> Vec<Pt> {
    let mut pts = vec![tail.anchor, t_stub];
    if (t_stub.0 - h_stub.0).abs() > 1e-6 && (t_stub.1 - h_stub.1).abs() > 1e-6 {
        pts.push((h_stub.0, t_stub.1));
    }
    pts.push(h_stub);
    pts.push(head.anchor);
    simplify_ortho(pts)
}

fn route_polyline(
    tail: &EdgeEnd,
    head: &EdgeEnd,
    own_u: usize,
    own_v: usize,
    rects: &[Rect],
    opts: &Options,
    existing: &[(Pt, Pt)],
) -> Vec<Pt> {
    if own_u == own_v {
        return self_loop_route(tail, head, rects[own_u], opts.space_self_loop);
    }
    let mut blocked = false;
    for (i, &r) in rects.iter().enumerate() {
        if i == own_u || i == own_v {
            continue;
        }
        if segment_hits_rect(
            tail.anchor,
            head.anchor,
            r.expand(opts.space_edge_node.max(0.0)),
        ) {
            blocked = true;
            break;
        }
    }
    if blocked {
        return route_orthogonal(tail, head, own_u, own_v, rects, opts, existing);
    }
    dedupe_points(vec![tail.anchor, head.anchor])
}

fn cubic_chain_from_polyline(pts: &[Pt], smooth: bool) -> Vec<Pt> {
    let p = dedupe_points(pts.to_vec());
    if p.is_empty() {
        return vec![];
    }
    if p.len() == 1 {
        return vec![p[0], p[0], p[0], p[0]];
    }
    let mut out = Vec::with_capacity(1 + 3 * (p.len() - 1));
    out.push(p[0]);
    for i in 0..p.len() - 1 {
        let p1 = p[i];
        let p2 = p[i + 1];
        let (c1, c2) = if smooth {
            let p0 = if i > 0 { p[i - 1] } else { p1 };
            let p3 = if i + 2 < p.len() { p[i + 2] } else { p2 };
            let c1 = (p1.0 + (p2.0 - p0.0) / 6.0, p1.1 + (p2.1 - p0.1) / 6.0);
            let c2 = (p2.0 - (p3.0 - p1.0) / 6.0, p2.1 - (p3.1 - p1.1) / 6.0);
            (c1, c2)
        } else {
            (
                (p1.0 + (p2.0 - p1.0) / 3.0, p1.1 + (p2.1 - p1.1) / 3.0),
                (
                    p1.0 + 2.0 * (p2.0 - p1.0) / 3.0,
                    p1.1 + 2.0 * (p2.1 - p1.1) / 3.0,
                ),
            )
        };
        out.push(c1);
        out.push(c2);
        out.push(p2);
    }
    out
}

fn point_at_fraction(pts: &[Pt], frac: f64) -> Pt {
    if pts.is_empty() {
        return (0.0, 0.0);
    }
    if pts.len() == 1 {
        return pts[0];
    }
    let mut total = 0.0;
    for w in pts.windows(2) {
        total += (w[1].0 - w[0].0).abs() + (w[1].1 - w[0].1).abs();
    }
    if total <= 1e-9 {
        return pts[0];
    }
    let target = total * frac.clamp(0.0, 1.0);
    let mut acc = 0.0;
    for w in pts.windows(2) {
        let seg = (w[1].0 - w[0].0).abs() + (w[1].1 - w[0].1).abs();
        if acc + seg >= target - 1e-9 {
            let t = if seg > 1e-9 {
                ((target - acc) / seg).clamp(0.0, 1.0)
            } else {
                0.0
            };
            return (
                w[0].0 + (w[1].0 - w[0].0) * t,
                w[0].1 + (w[1].1 - w[0].1) * t,
            );
        }
        acc += seg;
    }
    *pts.last().unwrap()
}

pub(crate) fn solve(
    g: &Graph,
    tables: &RouterTables,
    nlist: &[usize],
    pos_by_id: &mut [Vec<f64>],
) -> Result<(), LayoutFailure> {
    let n = nlist.len();
    let n_all = g.iter_nodes().count();
    let mut local_of = vec![usize::MAX; n_all];
    for (i, &gid) in nlist.iter().enumerate() {
        if gid < n_all {
            local_of[gid] = i;
        }
    }
    let ends = take_port_ends().unwrap_or_else(|| {
        (0..g.edges.len())
            .map(|ei| {
                (
                    g.edge_attr(&[], ei, "tailport").unwrap_or("").to_string(),
                    g.edge_attr(&[], ei, "headport").unwrap_or("").to_string(),
                )
            })
            .collect()
    });
    let base_opts = parse_options(g, &[], &Options::defaults())?;
    if base_opts.port_constraints == PortMode::FixedRatio {
        let any_ports = nlist.iter().any(|&gid| {
            g.node_attr(gid, "ports")
                .is_some_and(|r| !r.trim().is_empty())
                || g.node(gid)
                    .attrs
                    .iter()
                    .any(|d| d.name.starts_with("port."))
        });
        if !any_ports {
            return Err(opt_invalid(
                "elk.portConstraints",
                "FIXED_RATIO",
                "FREE, FIXED_SIDE, FIXED_ORDER, FIXED_POS",
            ));
        }
    }
    let node_ports = parse_node_ports(g, nlist, &base_opts)?;
    validate_edge_ends(g, nlist, &local_of, &node_ports, &ends)?;
    if n == 0 {
        return Ok(());
    }
    let clusters = discover_clusters(g, nlist, &local_of);
    let mut node_w = vec![0.0; n];
    let mut node_h = vec![0.0; n];
    for (li, &gid) in nlist.iter().enumerate() {
        if let Some(info) = tables.nodes.get(gid) {
            node_w[li] = (info.dims.width * POINTS_PER_INCH).max(0.0);
            node_h[li] = (info.dims.height * POINTS_PER_INCH).max(0.0);
        }
    }
    let port_bias = compute_port_biases(g, nlist, &local_of, &node_ports, &ends);
    let mut ctx = BuildCtx {
        g,
        nlist,
        local_of: &local_of,
        clusters: &clusters,
        base_opts: &base_opts,
        port_bias: &port_bias,
        node_w: &node_w,
        node_h: &node_h,
        layouts: vec![None; clusters.len()],
    };
    let root_layout = ctx.build(None)?;
    let mut centers = vec![(0.0, 0.0); n];
    for i in 0..n {
        if let Some(&p) = root_layout.nodes.get(&i) {
            centers[i] = p;
        }
    }
    let dims: Vec<(f64, f64)> = (0..n).map(|i| (node_w[i], node_h[i])).collect();
    let (_resolved_ports, edge_ends) = resolve_ports_and_edges(
        g,
        nlist,
        &local_of,
        &node_ports,
        &centers,
        &dims,
        &ends,
        &base_opts,
    );
    let rects: Vec<Rect> = (0..n)
        .map(|i| Rect::from_center(centers[i], node_w[i], node_h[i]))
        .collect();

    let n_edges = g.edges.len();
    let mut splines: Vec<Option<Spline>> = (0..n_edges).map(|_| None).collect();
    let mut edge_label_pos: Vec<Option<Pt>> = (0..n_edges).map(|_| None).collect();
    let mut edge_label_set: Vec<bool> = vec![false; n_edges];
    let mut edge_xlabel_pos: Vec<Option<Pt>> = (0..n_edges).map(|_| None).collect();
    let mut edge_xlabel_set: Vec<bool> = vec![false; n_edges];
    let mut head_label_pos: Vec<Option<Pt>> = (0..n_edges).map(|_| None).collect();
    let mut head_label_set: Vec<bool> = vec![false; n_edges];
    let mut tail_label_pos: Vec<Option<Pt>> = (0..n_edges).map(|_| None).collect();
    let mut tail_label_set: Vec<bool> = vec![false; n_edges];
    let mut existing: Vec<(Pt, Pt)> = Vec::new();
    let conv = |p: Pt| -> Pt { (p.0, -p.1) };

    for (ei, e) in g.edges.iter().enumerate() {
        let u = *local_of.get(e.tail).unwrap_or(&usize::MAX);
        let v = *local_of.get(e.head).unwrap_or(&usize::MAX);
        if u >= n || v >= n {
            continue;
        }
        let Some((tail, head)) = edge_ends.get(ei).copied() else {
            continue;
        };
        let route = match base_opts.edge_routing {
            EdgeRouting::Orthogonal => {
                let r = route_orthogonal(&tail, &head, u, v, &rects, &base_opts, &existing);
                if r.len() >= 2 {
                    for w in r.windows(2) {
                        let (a, b) = (w[0], w[1]);
                        if (a.0 - b.0).abs() < 1e-6 || (a.1 - b.1).abs() < 1e-6 {
                            existing.push((a, b));
                        }
                    }
                }
                r
            }
            EdgeRouting::Polyline => {
                route_polyline(&tail, &head, u, v, &rects, &base_opts, &existing)
            }
            EdgeRouting::Splines => {
                route_polyline(&tail, &head, u, v, &rects, &base_opts, &existing)
            }
        };
        let smooth = base_opts.edge_routing == EdgeRouting::Splines;
        let cubic_internal = cubic_chain_from_polyline(&route, smooth);
        let cubic: Vec<Pt> = cubic_internal.into_iter().map(conv).collect();
        let mut lo = (f64::INFINITY, f64::INFINITY);
        let mut hi = (f64::NEG_INFINITY, f64::NEG_INFINITY);
        for p in route.iter().map(|&p| conv(p)) {
            lo.0 = lo.0.min(p.0);
            lo.1 = lo.1.min(p.1);
            hi.0 = hi.0.max(p.0);
            hi.1 = hi.1.max(p.1);
        }
        if !lo.0.is_finite() || !hi.0.is_finite() {
            lo = (0.0, 0.0);
            hi = (0.0, 0.0);
        }
        splines[ei] = Some(Spline {
            list: vec![Bezier {
                list: cubic,
                sflag: 0,
                eflag: 0,
                sp: (0.0, 0.0),
                ep: (0.0, 0.0),
            }],
            bb: (lo, hi),
        });
        if let Some(rec) = tables.edge_labels.get(ei) {
            if let Some(l) = &rec.label {
                if !l.text.is_empty() && !route.is_empty() {
                    edge_label_pos[ei] = Some(conv(point_at_fraction(&route, 0.5)));
                    edge_label_set[ei] = true;
                }
            }
            if let Some(l) = &rec.xlabel {
                if !l.text.is_empty() && !route.is_empty() {
                    edge_xlabel_pos[ei] = Some(conv(point_at_fraction(&route, 0.55)));
                    edge_xlabel_set[ei] = true;
                }
            }
            if let Some(l) = &rec.head {
                if !l.text.is_empty() && !route.is_empty() {
                    head_label_pos[ei] = Some(conv(point_at_fraction(&route, 0.85)));
                    head_label_set[ei] = true;
                }
            }
            if let Some(l) = &rec.tail {
                if !l.text.is_empty() && !route.is_empty() {
                    tail_label_pos[ei] = Some(conv(point_at_fraction(&route, 0.15)));
                    tail_label_set[ei] = true;
                }
            }
        }
    }

    for (i, &gid) in nlist.iter().enumerate() {
        let c = conv(centers[i]);
        if i < pos_by_id.len() {
            if pos_by_id[i].len() < 2 {
                pos_by_id[i] = vec![0.0; 2];
            }
            pos_by_id[i][0] = c.0 / POINTS_PER_INCH;
            pos_by_id[i][1] = c.1 / POINTS_PER_INCH;
        }
        let _ = gid;
    }

    let mut supplied_clusters: Vec<SuppliedCluster> = Vec::new();
    for (ci, c) in clusters.iter().enumerate() {
        let r = root_layout.boxes.get(&ci).copied().unwrap_or(Rect {
            x0: 0.0,
            y0: 0.0,
            x1: 0.0,
            y1: 0.0,
        });
        let bb = ((r.x0, -r.y1), (r.x1, -r.y0));
        let label_pos = c.label_dimen.map(|d| {
            let p = (r.x0 + r.width() / 2.0, r.y0 + d.1 / 2.0);
            conv(p)
        });
        supplied_clusters.push(SuppliedCluster {
            path: c.path.clone(),
            bb,
            label_pos,
            label_dimen: c.label_dimen,
        });
    }
    crate::layout::supply_routes(SuppliedRoutes {
        splines,
        edge_label_pos,
        edge_label_set,
        edge_xlabel_pos: Some(edge_xlabel_pos),
        edge_xlabel_set: Some(edge_xlabel_set),
        head_label_pos: Some(head_label_pos),
        head_label_set: Some(head_label_set),
        tail_label_pos: Some(tail_label_pos),
        tail_label_set: Some(tail_label_set),
        clusters: if supplied_clusters.is_empty() {
            None
        } else {
            Some(supplied_clusters)
        },
        ..Default::default()
    });
    Ok(())
}
