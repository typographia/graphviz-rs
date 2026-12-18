//! Port-aware layout/routing engine, aligned with d2's `internal/d2layouts/d2ports`.
//!
//! The engine is a deterministic plain-graph port of the d2ports stages:
//!
//! - port collection/placement (`placement.go`): host nodes declare named
//!   ports with `ports="name:side[:x,y] ..."` (side: left/right/top/bottom or
//!   w/e/n/s; optional x,y is normalised from the node's bottom-left, matching
//!   the layered engine); edges attach with `tailport`/`headport`.  Ports on
//!   a side are ordered by declaration order (or node input order for explicit
//!   port nodes) and positioned with the same pool-adjacent-violators (PAVA)
//!   monotonic solver, per-side footprints, socket-avoiding attachments and
//!   diamond boundary projection as d2ports.  Explicit port nodes are ordinary
//!   DOT nodes with `port_owner="<host>"` and `port_side=<side>` (their own
//!   label/box is the pin marker and is placed on the host boundary).
//!   `port_marker`/`port_markers` accept default|none|tab|square, and
//!   `port_labels="name=text;..."` reserves caption footprints.
//! - placement (`layout.go`, `cycle.go`, `branches.go`): deterministic
//!   layered placement in `direction` (down/up/right/left; TB/BT/LR/RL
//!   aliases).  Nodes sharing `cycle=<group>` (or `cycle=true` /
//!   `cycle_group=<name>`) are placed on a deterministic ring; cycle edges
//!   use outward-facing contacts and clearance slots.  Edges carrying
//!   `branch=<group>` are aligned as branch fans on their shared faces with
//!   `branch_gap` spacing and parallel lanes.
//! - routing (`route.go`, `edges.go`, `tala_contacts.go`, `tala_lanes.go`):
//!   port-aware orthogonal visibility-grid A* routing with d2ports's
//!   `shapeGap=12`, `wireGap=12`, turn cost 36, obstacle/wire crossing prices,
//!   `routeLead`/`routeTracks` grid construction, straight-track shortcut,
//!   parallel/bidirectional lane routing and cycle contact clearance.  Branch
//!   lanes use the same parallel lane machinery (edge-group branches; mid-edge
//!   taps are not modelled).
//! - labels (`labels.go`): edge captions (label/xlabel/headlabel/taillabel)
//!   are placed after routing against node/edge/label obstacles; captions on
//!   port-attached edges prefer the port-adjacent end of their route.
//! - paint/visibility (`talapaint/paint.go`, `visibility.go`): option
//!   `paint=visibility` (graph attribute or registry option) uses
//!   `talapaint::Visibility` to skip invisible/camouflaged spacer nodes as
//!   obstacles and occupied label areas.
//!
//! Published geometry uses `supply_routes` (node positions in inches, splines
//! and label centers in points), matching the neato scaffold contract.
//!
//! Deviations from d2 (documented): host nodes are not resized to reserve port
//! banks (DOT width/height/label dimensions are authoritative); container
//! projection/descendant edges, grid-frame title insets, SQL table columns,
//! direct-wire/bent-wire contact refinement and mid-edge branch taps are not
//! modelled; branch edges are grouped edge fans instead.  TALA's existing
//! default geometry is untouched; `talapaint` is exposed as a shared helper
//! module for TALA and used by `d2-ports`'s `paint=visibility` option.
use crate::cgraph::model::{AttrCat, Bezier, Graph, Spline};
use crate::layout::neato::router::RouterTables;
use crate::layout::neato::talapaint;
use crate::layout::{LayoutFailure, SuppliedRoutes};
use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BinaryHeap, HashMap, VecDeque};

type Pt = (f64, f64);

thread_local! {
    static PENDING_ENDS: RefCell<Option<Vec<(String, String)>>> = const { RefCell::new(None) };
}

pub(crate) fn set_pending_ends(ends: Vec<(String, String)>) {
    PENDING_ENDS.with(|slot| *slot.borrow_mut() = Some(ends));
}

pub(crate) fn clear_pending_ends() {
    PENDING_ENDS.with(|slot| *slot.borrow_mut() = None);
}

fn take_pending_ends() -> Option<Vec<(String, String)>> {
    PENDING_ENDS.with(|slot| slot.borrow_mut().take())
}

const SHAPE_GAP: f64 = 12.0;
const WIRE_GAP: f64 = 12.0;
const TERMINAL_GAP: f64 = 28.0;
const DEFAULT_SPACING: f64 = 60.0;
const DEFAULT_CYCLE_RADIUS: f64 = 120.0;
const DEFAULT_BRANCH_GAP: f64 = 28.0;
const TURN_COST: f64 = 36.0;

fn fail(message: impl Into<String>) -> LayoutFailure {
    LayoutFailure::Aborted {
        message: message.into().into(),
        anchor: "layout/d2-ports",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

impl Side {
    const ALL: [Side; 4] = [Side::Left, Side::Right, Side::Top, Side::Bottom];

    fn parse(raw: &str) -> Option<Side> {
        Some(match raw.trim().to_ascii_lowercase().as_str() {
            "left" | "l" | "w" | "west" => Side::Left,
            "right" | "r" | "e" | "east" => Side::Right,
            "top" | "t" | "n" | "north" => Side::Top,
            "bottom" | "b" | "s" | "south" => Side::Bottom,
            _ => return None,
        })
    }

    fn opposite(self) -> Side {
        match self {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
            Side::Top => Side::Bottom,
            Side::Bottom => Side::Top,
        }
    }

    fn lateral(self) -> bool {
        matches!(self, Side::Left | Side::Right)
    }

    fn index(self) -> usize {
        match self {
            Side::Left => 0,
            Side::Right => 1,
            Side::Top => 2,
            Side::Bottom => 3,
        }
    }

    fn route_direction(self) -> usize {
        match self {
            Side::Right => 0,
            Side::Left => 1,
            Side::Bottom => 2,
            Side::Top => 3,
        }
    }
}

fn parse_compass_side(raw: &str) -> Option<Side> {
    Some(match raw.trim().to_ascii_lowercase().as_str() {
        "n" | "ne" | "nw" | "top" => Side::Top,
        "s" | "se" | "sw" | "bottom" => Side::Bottom,
        "e" | "east" => Side::Right,
        "w" | "west" => Side::Left,
        _ => return None,
    })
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
        Some(match raw.trim().to_ascii_lowercase().as_str() {
            "down" | "tb" => Direction::Down,
            "up" | "bt" => Direction::Up,
            "right" | "lr" => Direction::Right,
            "left" | "rl" => Direction::Left,
            _ => return None,
        })
    }

    fn vertical(self) -> bool {
        matches!(self, Direction::Down | Direction::Up)
    }

    fn flow_side(self) -> Side {
        match self {
            Direction::Down => Side::Bottom,
            Direction::Up => Side::Top,
            Direction::Right => Side::Right,
            Direction::Left => Side::Left,
        }
    }
}

struct Options {
    direction: Direction,
    spacing: f64,
    paint_visibility: bool,
    cycle_radius: f64,
    branch_gap: f64,
}

fn parse_options(g: &Graph) -> Result<Options, LayoutFailure> {
    let direction = match g.attr(&[], AttrCat::Graph, "direction") {
        Some(raw) if !raw.trim().is_empty() => Direction::parse(raw).ok_or_else(|| {
            fail(format!(
                "d2-ports direction '{raw}' is not one of down, up, right, left (TB, BT, LR, RL)"
            ))
        })?,
        _ => Direction::Down,
    };
    let num = |name: &str, dflt: f64| -> Result<f64, LayoutFailure> {
        match g.attr(&[], AttrCat::Graph, name) {
            Some(raw) if !raw.trim().is_empty() => match raw.trim().parse::<f64>() {
                Ok(v) if v.is_finite() && v > 0.0 => Ok(v),
                _ => Err(fail(format!(
                    "d2-ports {name} '{raw}' must be a positive number"
                ))),
            },
            _ => Ok(dflt),
        }
    };
    let spacing = num("spacing", DEFAULT_SPACING)?;
    let cycle_radius = num("cycle_radius", DEFAULT_CYCLE_RADIUS)?;
    let branch_gap = num("branch_gap", DEFAULT_BRANCH_GAP)?;
    let paint = g
        .attr(&[], AttrCat::Graph, "paint")
        .unwrap_or("off")
        .trim()
        .to_ascii_lowercase();
    let paint_visibility = match paint.as_str() {
        "" | "off" | "none" | "false" | "0" => false,
        "visibility" | "talapaint" | "on" | "true" | "1" => true,
        _ => {
            return Err(fail(format!(
                "d2-ports paint '{paint}' is not one of off, visibility"
            )));
        }
    };
    Ok(Options {
        direction,
        spacing,
        paint_visibility,
        cycle_radius,
        branch_gap,
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Box2 {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Box2 {
    fn new(cx: f64, cy: f64, w: f64, h: f64) -> Box2 {
        Box2 {
            x: cx - w / 2.0,
            y: cy - h / 2.0,
            w,
            h,
        }
    }
    fn right(self) -> f64 {
        self.x + self.w
    }
    fn bottom(self) -> f64 {
        self.y + self.h
    }
    fn cx(self) -> f64 {
        self.x + self.w / 2.0
    }
    fn cy(self) -> f64 {
        self.y + self.h / 2.0
    }
    fn center(self) -> Pt {
        (self.cx(), self.cy())
    }
    fn boundary(self, side: Side) -> Pt {
        match side {
            Side::Left => (self.x, self.cy()),
            Side::Right => (self.right(), self.cy()),
            Side::Top => (self.cx(), self.y),
            Side::Bottom => (self.cx(), self.bottom()),
        }
    }
    fn overlaps(self, other: &Box2) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Marker {
    Default,
    None,
    Tab,
    Square,
}

impl Marker {
    fn parse(raw: &str) -> Option<Marker> {
        Some(match raw.trim().to_ascii_lowercase().as_str() {
            "default" | "circle" | "dot" => Marker::Default,
            "none" => Marker::None,
            "tab" => Marker::Tab,
            "square" => Marker::Square,
            _ => return None,
        })
    }
}

#[derive(Clone)]
struct NodeInfo {
    global: usize,
    local: usize,
    name: String,
    w: f64,
    h: f64,
    shape: String,
    cycle_group: Option<String>,
    port_owner: Option<usize>,
    port_side: Option<Side>,
    port_marker: Marker,
    is_port_node: bool,
}

#[derive(Clone)]
struct Pin {
    host: usize,
    node: Option<usize>,
    side_opt: Option<Side>,
    side: Side,
    fixed: Option<(f64, f64)>,
    marker: Marker,
    label: Option<(String, (f64, f64))>,
    box_: Box2,
    anchor: Pt,
    route_anchor: Pt,
    index: usize,
    balance: i32,
    outside_peers: Vec<usize>,
    label_w: f64,
    label_h: f64,
}

#[derive(Clone)]
struct EdgeInfo {
    u: usize,
    v: usize,
    tail_pin: Option<usize>,
    head_pin: Option<usize>,
    tail_forced_side: Option<Side>,
    head_forced_side: Option<Side>,
    branch: Option<String>,
    cycle: bool,
}

fn truthy(raw: &str) -> bool {
    let v = raw.trim();
    !v.is_empty()
        && !matches!(
            v.to_ascii_lowercase().as_str(),
            "false" | "no" | "0" | "off"
        )
}

fn split_items(raw: &str) -> Vec<&str> {
    raw.split(|c: char| c.is_whitespace() || c == ';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect()
}

fn parse_kv_map(raw: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for item in raw.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        if let Some((k, v)) = item.split_once('=') {
            out.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    out
}

fn estimate_text_dims(text: &str) -> (f64, f64) {
    if text.is_empty() {
        return (0.0, 0.0);
    }
    let lines = text.matches("\\n").count() + 1;
    let max_len = text
        .split("\\n")
        .map(|l| l.chars().count())
        .max()
        .unwrap_or(0);
    (max_len as f64 * 7.0, lines as f64 * 16.0 + 2.0)
}

fn bool_attr_value(raw: &str) -> bool {
    matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

fn sql_table_columns(g: &Graph, global: usize) -> Vec<(String, Side, f64)> {
    let shape = g
        .node_attr(global, "shape")
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if !(shape.contains("sql") || shape.contains("table")) {
        return Vec::new();
    }
    let raw = g
        .node_attr(global, "columns")
        .or_else(|| g.node_attr(global, "sql-columns"))
        .or_else(|| g.node_attr(global, "table-columns"))
        .unwrap_or("")
        .trim();
    if raw.is_empty() {
        return Vec::new();
    }
    let items: Vec<(String, Side)> = raw
        .split([',', ';', '\n'])
        .flat_map(|part| part.split_whitespace())
        .filter(|t| !t.trim().is_empty())
        .map(|tok| {
            let mut parts = tok.split(':');
            let name = parts.next().unwrap_or(tok).to_string();
            let side = parts.next().and_then(Side::parse).unwrap_or(Side::Left);
            (name, side)
        })
        .collect();
    let n = items.len().max(1);
    items
        .into_iter()
        .enumerate()
        .map(|(i, (name, side))| {
            let frac = (i as f64 + 0.5) / n as f64;
            (name, side, frac)
        })
        .collect()
}

fn seg_hits_box2(a: Pt, b: Pt, r: &Box2) -> bool {
    // Axis-aligned segment vs open box interior.
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    if dx.abs() < 1e-9 {
        let x = a.0;
        let (lo, hi) = (a.1.min(b.1), a.1.max(b.1));
        x > r.x + 1e-6 && x < r.right() - 1e-6 && hi > r.y + 1e-6 && lo < r.bottom() - 1e-6
    } else if dy.abs() < 1e-9 {
        let y = a.1;
        let (lo, hi) = (a.0.min(b.0), a.0.max(b.0));
        y > r.y + 1e-6 && y < r.bottom() - 1e-6 && hi > r.x + 1e-6 && lo < r.right() - 1e-6
    } else {
        true
    }
}

fn path_clear2(pts: &[Pt], obstacles: &[Box2], sockets: &[Box2], existing: &[Vec<Pt>]) -> bool {
    for seg in pts.windows(2) {
        let (a, b) = (seg[0], seg[1]);
        if obstacles.iter().any(|r| seg_hits_box2(a, b, r)) {
            return false;
        }
        if sockets.iter().any(|r| seg_hits_box2(a, b, r)) {
            return false;
        }
        for line in existing {
            for es in line.windows(2) {
                if seg_hits_box2(a, b, &Box2::new(es[0].0, es[0].1, 1.0, 1.0))
                    && seg_hits_box2(es[0], es[1], &Box2::new(a.0, a.1, 1.0, 1.0))
                {
                    // Coarse existing-wire overlap check only for parallel runs.
                    let overlap_h = (a.1 - b.1).abs() < 1e-6
                        && (es[0].1 - es[1].1).abs() < 1e-6
                        && (a.1 - es[0].1).abs() < 6.0
                        && (a.0 - b.0).abs().min(1.0) > 0.0;
                    if overlap_h {
                        return false;
                    }
                }
            }
        }
    }
    true
}

fn refine_bent_route(
    pts: &[Pt],
    start: Pt,
    end: Pt,
    from: Side,
    to: Side,
    obstacles: &[Box2],
    sockets: &[Box2],
    existing: &[Vec<Pt>],
) -> Option<Vec<Pt>> {
    if pts.len() <= 2 {
        return None;
    }
    let from_lateral = from.lateral();
    let to_lateral = to.lateral();
    let mut cands: Vec<Vec<Pt>> = Vec::new();
    if from_lateral && !to_lateral {
        cands.push(vec![start, (end.0, start.1), end]);
    } else if !from_lateral && to_lateral {
        cands.push(vec![start, (start.0, end.1), end]);
    } else if from_lateral && to_lateral {
        let midx = (start.0 + end.0) / 2.0;
        cands.push(vec![start, (midx, start.1), (midx, end.1), end]);
    } else {
        let midy = (start.1 + end.1) / 2.0;
        cands.push(vec![start, (start.0, midy), (end.0, midy), end]);
    }
    for cand in cands {
        let simplified: Vec<Pt> = cand
            .iter()
            .enumerate()
            .filter(|(i, p)| {
                if *i == 0 || *i == cand.len() - 1 {
                    return true;
                }
                let prev = cand[*i - 1];
                let next = cand[*i + 1];
                (prev.0 == p.0 && p.0 == next.0) || (prev.1 == p.1 && p.1 == next.1)
            })
            .map(|(_, p)| *p)
            .collect();
        if simplified.len() >= pts.len() {
            continue;
        }
        if path_clear2(&simplified, obstacles, sockets, existing) {
            return Some(simplified);
        }
    }
    None
}

fn box_same(a: &Box2, b: &Box2) -> bool {
    (a.x - b.x).abs() < 1e-9
        && (a.y - b.y).abs() < 1e-9
        && (a.w - b.w).abs() < 1e-9
        && (a.h - b.h).abs() < 1e-9
}

fn node_has_unplaced_icon(g: &Graph, global: usize) -> bool {
    let has_icon = ["icon", "image", "avatar"].iter().any(|name| {
        g.node_attr(global, name)
            .is_some_and(|v| !v.trim().is_empty())
    });
    if !has_icon {
        return false;
    }
    !["icon-position", "iconposition", "icon_pos"]
        .iter()
        .any(|name| {
            g.node_attr(global, name)
                .is_some_and(|v| !v.trim().is_empty())
        })
}

/// d2 `directWire` contact refinement: slide facing contacts minimally to a
/// shared orthogonal track and return a straight route when markers stay
/// clear of host corners, sibling pins and existing wires.
#[allow(clippy::too_many_arguments)]
fn direct_wire_candidate(
    g: &Graph,
    nodes: &[NodeInfo],
    node_boxes: &[Box2],
    pins: &[Pin],
    u: usize,
    v: usize,
    start: Pt,
    end: Pt,
    from: Side,
    to: Side,
    tail_pin: Option<usize>,
    head_pin: Option<usize>,
    obstacles: &[Box2],
    sockets: &[Box2],
    existing: &[Vec<Pt>],
) -> Option<(Vec<Pt>, Vec<(usize, Pt)>)> {
    if tail_pin.is_none() && head_pin.is_none() {
        return None;
    }
    let dir_from = route_direction(from);
    let dir_to = route_direction(to) ^ 1;
    if dir_from != dir_to || from == to {
        return None;
    }
    if u == v {
        return None;
    }
    let lateral = from.lateral();
    let along = |p: Pt| if lateral { p.1 } else { p.0 };
    let set_along = |mut p: Pt, val: f64| -> Pt {
        if lateral {
            p.1 = val;
        } else {
            p.0 = val;
        }
        p
    };
    let x = along(start);
    let y = along(end);
    if (x - y).abs() < 1e-9 {
        return None;
    }
    struct Contact {
        pin: Option<usize>,
        host: usize,
        lo: f64,
        hi: f64,
        exact: bool,
    }
    let cont = |node: usize, pin: Option<usize>, cur: f64| -> Option<Contact> {
        let host = pin.map(|pi| pins[pi].host).unwrap_or(node);
        if pin.is_none() {
            if nodes[pin.unwrap_or(host)].is_port_node {
                return None;
            }
        }
        let nd = &nodes[host];
        if nd.shape.contains("sql") || nd.shape.contains("table") {
            return None;
        }
        let nb = node_boxes[host];
        let (face_lo, face_hi) = if lateral {
            (nb.y, nb.bottom())
        } else {
            (nb.x, nb.right())
        };
        let len = (face_hi - face_lo).max(0.0);
        if let Some(pi) = pin {
            let p = &pins[pi];
            let marker_span = if lateral { p.box_.h } else { p.box_.w };
            let half = marker_span / 2.0 + 2.0;
            let movable = p.fixed.is_none()
                && p.node.is_none()
                && p.outside_peers.len() == 1
                && !nd.shape.contains("diamond")
                && !node_has_unplaced_icon(g, nd.global);
            if !movable {
                return Some(Contact {
                    pin: Some(pi),
                    host,
                    lo: cur,
                    hi: cur,
                    exact: true,
                });
            }
            let room = (len * 0.25).clamp(12.0, 96.0);
            let lo = (cur - room).max(face_lo + half);
            let hi = (cur + room).min(face_hi - half);
            Some(Contact {
                pin: Some(pi),
                host,
                lo: lo.min(cur),
                hi: hi.max(cur),
                exact: false,
            })
        } else {
            let room = (len / 3.0).min(len / 2.0 - 12.0).max(0.0);
            let lo = (cur - room).max(face_lo + 8.0);
            let hi = (cur + room).min(face_hi - 8.0);
            Some(Contact {
                pin: None,
                host,
                lo: lo.min(cur),
                hi: hi.max(cur),
                exact: false,
            })
        }
    };
    let a = cont(u, tail_pin, x)?;
    let b = cont(v, head_pin, y)?;
    let lo = a.lo.max(b.lo);
    let hi = a.hi.min(b.hi);
    if lo > hi + 0.5 {
        return None;
    }
    let mut track = ((x + y) / 2.0).round();
    if a.exact && b.exact && (x - y).abs() > 0.5 {
        return None;
    }
    if a.exact {
        track = x;
    } else if b.exact {
        track = y;
    }
    let track = track.clamp(lo, hi);
    let mut new_pins: Vec<(usize, Pt)> = Vec::new();
    let mut new_boxes: Vec<(usize, Box2)> = Vec::new();
    for (contact, cur) in [(&a, x), (&b, y)] {
        if let Some(pi) = contact.pin {
            let delta = track - cur;
            if delta.abs() > 1e-9 {
                let p = &pins[pi];
                let mut box_ = p.box_;
                let anchor = set_along(p.anchor, along(p.anchor) + delta);
                if lateral {
                    box_.y += delta;
                } else {
                    box_.x += delta;
                }
                let marker_box = Box2 {
                    x: box_.x,
                    y: box_.y,
                    w: box_.w,
                    h: box_.h,
                };
                // Clear the marker against obstacles (except its own host),
                // sockets and sibling pins.
                let host_box = node_boxes[contact.host];
                for list in [obstacles, sockets] {
                    for ob in list {
                        if box_same(ob, &host_box) {
                            continue;
                        }
                        if marker_box.overlaps(ob) {
                            return None;
                        }
                    }
                }
                for (pi2, p2) in pins.iter().enumerate() {
                    if pi2 == pi {
                        continue;
                    }
                    if marker_box.overlaps(&p2.box_) {
                        return None;
                    }
                }
                for line in existing {
                    for seg in line.windows(2) {
                        if seg_hits_box2(seg[0], seg[1], &marker_box) {
                            return None;
                        }
                    }
                }
                let offset_marker =
                    p.node.is_some() || matches!(p.marker, Marker::Square | Marker::Tab);
                let route_anchor = if offset_marker {
                    marker_box.boundary(p.side)
                } else {
                    anchor
                };
                new_pins.push((pi, anchor));
                new_boxes.push((pi, marker_box));
                let _ = route_anchor;
            }
        }
    }
    let s = set_along(start, track);
    let t = set_along(end, track);
    let route = straight_route(s, t, dir_from, dir_to, 0.0, obstacles, sockets, existing)?;
    // Ensure moved pins do not collide with each other's new marker boxes.
    for (i, (pi, b1)) in new_boxes.iter().enumerate() {
        for (pj, b2) in new_boxes.iter().skip(i + 1) {
            if pi != pj && b1.overlaps(b2) {
                return None;
            }
        }
    }
    Some((route, new_pins))
}

fn route_point_at(pts: &[Pt], frac: f64) -> Pt {
    if pts.is_empty() {
        return (0.0, 0.0);
    }
    let mut total = 0.0;
    for seg in pts.windows(2) {
        total += (seg[1].0 - seg[0].0).abs() + (seg[1].1 - seg[0].1).abs();
    }
    if total <= 1e-9 {
        return pts[0];
    }
    let mut want = total * frac.clamp(0.0, 1.0);
    for seg in pts.windows(2) {
        let len = (seg[1].0 - seg[0].0).abs() + (seg[1].1 - seg[0].1).abs();
        if want <= len {
            let t = if len > 1e-9 { want / len } else { 0.0 };
            return (
                seg[0].0 + (seg[1].0 - seg[0].0) * t,
                seg[0].1 + (seg[1].1 - seg[0].1) * t,
            );
        }
        want -= len;
    }
    *pts.last().unwrap()
}

fn insert_box_crossings(pts: &mut Vec<Pt>, box_: Box2) {
    if pts.len() < 2 {
        return;
    }
    let mut out = Vec::with_capacity(pts.len());
    out.push(pts[0]);
    let edges = [
        ((box_.x, box_.y), (box_.right(), box_.y)),
        ((box_.right(), box_.y), (box_.right(), box_.bottom())),
        ((box_.right(), box_.bottom()), (box_.x, box_.bottom())),
        ((box_.x, box_.bottom()), (box_.x, box_.y)),
    ];
    for seg in pts.windows(2) {
        let (a, b) = (seg[0], seg[1]);
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        let len = dx.abs() + dy.abs();
        if len > 1e-9 {
            let mut hits: Vec<(f64, f64, f64)> = Vec::new();
            for (p, q) in edges {
                let ex = q.0 - p.0;
                let ey = q.1 - p.1;
                let denom = dx * ey - dy * ex;
                if denom.abs() <= 1e-9 {
                    continue;
                }
                let t = ((p.0 - a.0) * ey - (p.1 - a.1) * ex) / denom;
                let u = ((p.0 - a.0) * dy - (p.1 - a.1) * dx) / denom;
                if t > 1e-6 && t < 1.0 - 1e-6 && u >= -1e-6 && u <= 1.0 + 1e-6 {
                    let pt = (a.0 + t * dx, a.1 + t * dy);
                    if hits
                        .iter()
                        .all(|h| (h.0 - pt.0).abs() > 1e-6 || (h.1 - pt.1).abs() > 1e-6)
                    {
                        hits.push((pt.0, pt.1, t));
                    }
                }
            }
            hits.sort_by(|x, y| x.2.total_cmp(&y.2));
            for (x, y, _) in hits {
                out.push((x, y));
            }
        }
        out.push(b);
    }
    *pts = out;
}

/// Final pass for `paint=visibility`: drop hidden wire splines and labels
/// from the published layout after postprocess has assembled them.
pub(crate) fn clear_paint_hidden_layout(g: &mut Graph) {
    let flags: Vec<(bool, bool)> = g
        .edges
        .iter()
        .map(|e| {
            let route = e
                .attrs
                .get("ports-paint-hidden")
                .is_some_and(crate::common::map_bool);
            let label = route
                || e.attrs
                    .get("ports-paint-label-hidden")
                    .is_some_and(crate::common::map_bool);
            (route, label)
        })
        .collect();
    for (ei, (route, label)) in flags.into_iter().enumerate() {
        if route && ei < g.layout.splines.len() {
            g.layout.splines[ei] = None;
        }
        if label {
            if ei < g.layout.edge_label_pos.len() {
                g.layout.edge_label_pos[ei] = None;
            }
            if ei < g.layout.edge_label_set.len() {
                g.layout.edge_label_set[ei] = false;
            }
            if ei < g.layout.edge_xlabel_pos.len() {
                g.layout.edge_xlabel_pos[ei] = None;
            }
            if ei < g.layout.head_label_pos.len() {
                g.layout.head_label_pos[ei] = None;
            }
            if ei < g.layout.head_label_set.len() {
                g.layout.head_label_set[ei] = false;
            }
            if ei < g.layout.tail_label_pos.len() {
                g.layout.tail_label_pos[ei] = None;
            }
            if ei < g.layout.tail_label_set.len() {
                g.layout.tail_label_set[ei] = false;
            }
        }
    }
}

/// Apply the neato scaffold translation to published ports coordinates so
/// `ports-container-*`, frame title and tap attrs match the final spline frame.
pub(crate) fn translate_published_geometry(g: &mut Graph, dx: f64, dy: f64) {
    let mut node_updates: Vec<(usize, Vec<(&'static str, String)>)> = Vec::new();
    for (id, node) in g.iter_nodes() {
        let mut updates = Vec::new();
        for (key, is_y) in [
            ("ports-container-x0", false),
            ("ports-container-x1", false),
            ("ports-container-y0", true),
            ("ports-container-y1", true),
            ("ports-frame-title-x0", false),
            ("ports-frame-title-x1", false),
            ("ports-frame-title-y0", true),
            ("ports-frame-title-y1", true),
        ] {
            if let Some(v) = node
                .attrs
                .get(key)
                .and_then(|v| v.trim().parse::<f64>().ok())
            {
                let nv = v - if is_y { dy } else { dx };
                updates.push((key, format!("{nv}")));
            }
        }
        if !updates.is_empty() {
            node_updates.push((id, updates));
        }
    }
    for (id, updates) in node_updates {
        let node = g.node_mut(id);
        for (key, val) in updates {
            node.attrs.set(key, &val);
        }
    }
    let mut edge_updates: Vec<(usize, Vec<(&'static str, String)>)> = Vec::new();
    for (ei, e) in g.edges.iter().enumerate() {
        let mut updates = Vec::new();
        for (key, is_y) in [("ports-tap-x", false), ("ports-tap-y", true)] {
            if let Some(v) = e.attrs.get(key).and_then(|v| v.trim().parse::<f64>().ok()) {
                let nv = v - if is_y { dy } else { dx };
                updates.push((key, format!("{nv}")));
            }
        }
        if !updates.is_empty() {
            edge_updates.push((ei, updates));
        }
    }
    for (ei, updates) in edge_updates {
        if let Some(edge) = g.edges.get_mut(ei) {
            for (key, val) in updates {
                edge.attrs.set(key, &val);
            }
        }
    }
}

/// Apply published `ports-host-width/height` expansion to node geometry.
pub(crate) fn apply_host_geometry(g: &mut Graph) {
    let mut updates: Vec<(usize, f64, f64, f64, f64)> = Vec::new();
    for (id, node) in g.iter_nodes() {
        let Some(w) = node
            .attrs
            .get("ports-host-width")
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v > 0.0)
        else {
            continue;
        };
        let Some(h) = node
            .attrs
            .get("ports-host-height")
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v > 0.0)
        else {
            continue;
        };
        let Some(Some(geom)) = g.layout.node_geom.get(id).copied() else {
            continue;
        };
        let cx = (geom.bb.0.0 + geom.bb.1.0) / 2.0;
        let cy = (geom.bb.0.1 + geom.bb.1.1) / 2.0;
        updates.push((id, w, h, cx, cy));
    }
    for (id, w, h, cx, cy) in updates {
        if let Some(slot) = g.layout.node_geom.get_mut(id) {
            *slot = Some(crate::cgraph::model::NodeGeom {
                bb: ((cx - w / 2.0, cy - h / 2.0), (cx + w / 2.0, cy + h / 2.0)),
                ht: h,
                lw: w / 2.0,
                rw: w / 2.0,
            });
        }
    }
}

fn pin_marker_size(pin: &Pin, nodes: &[NodeInfo]) -> (f64, f64) {
    if let Some(ni) = pin.node {
        return (nodes[ni].w, nodes[ni].h);
    }
    match pin.marker {
        Marker::None => (0.0, 0.0),
        Marker::Tab => {
            let (lw, lh) = pin.label.as_ref().map(|(_, d)| *d).unwrap_or((0.0, 0.0));
            (lw + 24.0, lh + 10.0)
        }
        Marker::Default | Marker::Square => (10.0, 10.0),
    }
}

fn pin_footprint(pin: &Pin, nodes: &[NodeInfo]) -> (f64, f64) {
    if pin.node.is_some() {
        let (w, h) = pin_marker_size(pin, nodes);
        let (w, ht) = if pin.side.lateral() { (w, h) } else { (h, w) };
        return (w / 2.0, ht);
    }
    let (w, ht) = pin_marker_size(pin, nodes);
    let (mut w, mut ht) = if pin.side.lateral() { (w, ht) } else { (ht, w) };
    let (lw, lh) = pin.label.as_ref().map(|(_, d)| *d).unwrap_or((0.0, 0.0));
    let (label_w, label_h) = if pin.side.lateral() {
        (lw, lh)
    } else {
        (lh, lw)
    };
    let mut depth = w / 2.0;
    if pin.marker != Marker::Tab && pin.label.is_some() {
        depth += label_w + 6.0;
        ht = ht.max(label_h);
    }
    let _ = &mut w;
    (depth, ht)
}

fn pool_adjacent(desired: &mut [f64]) {
    if desired.len() < 2 {
        return;
    }
    let mut blocks: Vec<(f64, usize)> = Vec::with_capacity(desired.len());
    for &u in desired.iter() {
        blocks.push((u, 1));
        while blocks.len() >= 2 {
            let b1 = blocks[blocks.len() - 2];
            let b2 = blocks[blocks.len() - 1];
            if b1.0 / b1.1 as f64 <= b2.0 / b2.1 as f64 {
                break;
            }
            let merged = (b1.0 + b2.0, b1.1 + b2.1);
            blocks.pop();
            *blocks.last_mut().unwrap() = merged;
        }
    }
    let mut idx = 0;
    for (sum, count) in blocks {
        let avg = sum / count as f64;
        for _ in 0..count {
            desired[idx] = avg;
            idx += 1;
        }
    }
}

fn is_diamond(nodes: &[NodeInfo], local: usize) -> bool {
    nodes[local].shape.contains("diamond")
}

fn measure_side(
    host: usize,
    side: Side,
    side_lists: &[Vec<Vec<usize>>],
    pins: &[Pin],
    nodes: &[NodeInfo],
) -> (f64, f64) {
    let ports = &side_lists[host][side.index()];
    let mut pitch = 0.0f64;
    let mut inset = 0.0f64;
    for &pi in ports {
        let pin = &pins[pi];
        let (depth, ht) = pin_footprint(pin, nodes);
        inset = inset.max(depth + 16.0);
        pitch = pitch.max(ht + 20.0);
        if ports.len() >= 3 {
            if side.lateral() {
                pitch = pitch.max(84.0f64.min(pin.label_h + 20.0));
            } else {
                pitch = pitch.max(160.0f64.min(pin.label_w + 20.0));
            }
        }
        for &peer in &pin.outside_peers {
            if nodes[peer].is_port_node {
                continue;
            }
            let peer_size = if side.lateral() {
                nodes[peer].h + TERMINAL_GAP
            } else {
                nodes[peer].w + TERMINAL_GAP
            };
            let cap: f64 = if side.lateral() { 84.0 } else { 160.0 };
            pitch = pitch.max(cap.min(peer_size));
        }
    }
    if ports.is_empty() {
        return (0.0, 20.0);
    }
    (ports.len() as f64 * pitch.max(46.0), inset)
}

fn place_ports(
    n_nodes: usize,
    side_lists: &mut [Vec<Vec<usize>>],
    pins: &mut [Pin],
    nodes: &[NodeInfo],
    node_boxes: &[Box2],
) {
    for host in 0..n_nodes {
        if nodes[host].is_port_node {
            continue;
        }
        let box_ = node_boxes[host];
        let diamond = is_diamond(nodes, host);
        for side in Side::ALL {
            let list = side_lists[host][side.index()].clone();
            if list.is_empty() {
                continue;
            }
            let (base0, length0) = if side.lateral() {
                (box_.y, box_.h)
            } else {
                (box_.x, box_.w)
            };
            let (base, length) = if diamond {
                (base0 + length0 / 4.0, length0 / 2.0)
            } else {
                (base0, length0)
            };
            let n = list.len();
            let (span, _) = measure_side(host, side, side_lists, pins, nodes);
            let mut gap = length.min(span) / n as f64;
            if n == 1 && side.lateral() && pins[list[0]].label_w > 0.0 {
                let (_, on_face) = pin_footprint(&pins[list[0]], nodes);
                gap = gap.min(on_face + 2.0);
            }
            let mut desired = vec![0.0f64; n];
            for (i, &pi) in list.iter().enumerate() {
                let mut v = base + length * (i as f64 + 0.5) / n as f64;
                let pin = &pins[pi];
                if pin.fixed.is_none() && pin.outside_peers.len() == 1 {
                    let peer = pin.outside_peers[0];
                    if !nodes[peer].is_port_node {
                        let c = node_boxes[peer].center();
                        v = if side.lateral() { c.1 } else { c.0 };
                    }
                }
                desired[i] = v - i as f64 * gap;
            }
            pool_adjacent(&mut desired);
            let lo_bound = base + gap / 2.0;
            let hi_bound = base + length - gap * (n as f64 - 0.5);
            for i in 0..n {
                desired[i] = desired[i].clamp(lo_bound, hi_bound) + i as f64 * gap;
            }
            for (i, &pi) in list.iter().enumerate() {
                let mut coord = desired[i];
                let (mut x, mut y) = match side {
                    Side::Left => (box_.x, coord),
                    Side::Right => (box_.right(), coord),
                    Side::Top => (coord, box_.y),
                    Side::Bottom => (coord, box_.bottom()),
                };
                let pin = &pins[pi];
                if let Some((fx, fy)) = pin.fixed {
                    x = box_.x + fx * box_.w;
                    y = box_.y + (1.0 - fy) * box_.h;
                    coord = if side.lateral() { y } else { x };
                } else if diamond {
                    let c = box_.center();
                    if side.lateral() {
                        x += (c.0 - x) * (y - c.1).abs() * 2.0 / box_.h;
                    } else {
                        y += (c.1 - y) * (x - c.0).abs() * 2.0 / box_.w;
                    }
                }
                let _ = coord;
                let (sw, sh) = pin_marker_size(pin, nodes);
                let marker_box = Box2::new(x, y, sw, sh);
                let offset_marker =
                    pin.node.is_some() || matches!(pin.marker, Marker::Square | Marker::Tab);
                let route_anchor = if offset_marker {
                    marker_box.boundary(side)
                } else {
                    (x, y)
                };
                let pin = &mut pins[pi];
                pin.anchor = (x, y);
                pin.box_ = marker_box;
                pin.route_anchor = route_anchor;
            }
        }
    }
}

// ---- geometry / routing helpers (port of route.go, edges.go) -------------

fn route_direction(side: Side) -> usize {
    side.route_direction()
}

fn search_float64s(a: &[f64], v: f64) -> usize {
    a.partition_point(|&x| x < v)
}

fn straight_route(
    start: Pt,
    end: Pt,
    from: usize,
    to: usize,
    inset: f64,
    obstacles: &[Box2],
    sockets: &[Box2],
    existing: &[Vec<Pt>],
) -> Option<Vec<Pt>> {
    if from != to {
        return None;
    }
    let (mut a, mut b, mut u, mut v) = (start.0, end.0, start.1, end.1);
    if from >= 2 {
        std::mem::swap(&mut a, &mut u);
        std::mem::swap(&mut b, &mut v);
    }
    if from % 2 == 1 {
        std::mem::swap(&mut a, &mut b);
    }
    if a + inset >= b - inset || u != v {
        return None;
    }
    if !clear_track(
        a + inset,
        b - inset,
        u,
        from >= 2,
        obstacles,
        sockets,
        existing,
    ) {
        return None;
    }
    Some(vec![start, end])
}

fn clear_track(
    a: f64,
    b: f64,
    at: f64,
    vertical: bool,
    boxes: &[Box2],
    sockets: &[Box2],
    existing: &[Vec<Pt>],
) -> bool {
    let mut penalty = [0.0f64; 2];
    let xs = [a.min(b), a.max(b)];
    let ys = [at];
    route_costs(&mut penalty, &xs, &ys, vertical, boxes, sockets, existing);
    penalty[0] == 0.0
}

fn route_lead(p: Pt, dir: usize, boxes: &[Box2]) -> Pt {
    let mut lead = 20.0f64;
    for b in boxes {
        let (x, y) = (b.x, b.y);
        let mut q = f64::INFINITY;
        if dir < 2 && y <= p.1 && p.1 <= y + b.h {
            q = x - p.0;
            if dir == 1 {
                q = p.0 - (x + b.w);
            }
        } else if dir >= 2 && x <= p.0 && p.0 <= x + b.w {
            q = y - p.1;
            if dir == 3 {
                q = p.1 - (y + b.h);
            }
        }
        if q > 0.0 {
            lead = lead.min(q / 2.0);
        }
    }
    let off = match dir {
        0 => (lead, 0.0),
        1 => (-lead, 0.0),
        2 => (0.0, lead),
        _ => (0.0, -lead),
    };
    (p.0 + off.0, p.1 + off.1)
}

fn route_tracks(tracks: &mut Vec<f64>, a: f64, b: f64, source: f64, target: f64) {
    tracks.sort_by(|x, y| x.partial_cmp(y).unwrap_or(Ordering::Equal));
    tracks.dedup_by(|x, y| *x == *y);
    const LIMIT: usize = 48;
    if tracks.len() > LIMIT {
        let mut keep: Vec<f64> = Vec::with_capacity(LIMIT + 11);
        const BATCH: usize = LIMIT / 3;
        for v in [a, b] {
            let start = (search_float64s(tracks, v) as isize - (BATCH / 2) as isize)
                .max(0)
                .min(tracks.len().saturating_sub(BATCH) as isize) as usize;
            keep.extend_from_slice(&tracks[start..start + BATCH]);
        }
        for i in 0..BATCH {
            let idx = i * (tracks.len() - 1) / (BATCH - 1);
            keep.push(tracks[idx]);
        }
        *tracks = keep;
    }
    tracks.extend_from_slice(&[
        a,
        b,
        (a + b) / 2.0,
        a - 20.0,
        a + 20.0,
        b - 20.0,
        b + 20.0,
        source,
        target,
    ]);
    if a == b {
        tracks.extend_from_slice(&[a - 40.0, a + 40.0]);
    }
    tracks.sort_by(|x, y| x.partial_cmp(y).unwrap_or(Ordering::Equal));
    tracks.dedup_by(|x, y| *x == *y);
}

fn route_costs(
    costs: &mut [f64],
    xs: &[f64],
    ys: &[f64],
    vertical: bool,
    boxes: &[Box2],
    sockets: &[Box2],
    existing: &[Vec<Pt>],
) {
    let project = |p: Pt| -> (f64, f64) { if vertical { (p.1, p.0) } else { (p.0, p.1) } };
    let charge = |costs: &mut [f64],
                  left: f64,
                  right: f64,
                  top: f64,
                  bottom: f64,
                  margin: f64,
                  solid: bool| {
        let lo = search_float64s(xs, left).saturating_sub(1);
        let mut j = search_float64s(ys, top - margin);
        while j < ys.len() && ys[j] < bottom + margin {
            let gap = (top - ys[j]).max(ys[j] - bottom);
            let mut rate = margin - gap;
            if !solid {
                if gap < 1.0 {
                    rate = 1e4;
                } else {
                    rate *= 2.0;
                }
            } else if gap <= 0.0 {
                rate = 1e7;
            }
            let mut i = lo;
            while i + 1 < xs.len() && xs[i] < right {
                let overlap = xs[i + 1].min(right) - xs[i].max(left);
                if overlap > 1e-7 {
                    costs[j * xs.len() + i] += rate * overlap;
                }
                i += 1;
            }
            j += 1;
        }
    };
    for b in boxes {
        let (x, y) = project((b.x, b.y));
        let (mut w, mut h) = (b.w, b.h);
        if vertical {
            std::mem::swap(&mut w, &mut h);
        }
        charge(costs, x, x + w, y, y + h, SHAPE_GAP, true);
    }
    for b in sockets {
        let (x, y) = project((b.x, b.y));
        charge(costs, x, x + b.w, y, y + b.h, b.w, true);
    }
    for line in existing {
        for i in 1..line.len() {
            let (x1, y1) = project(line[i - 1]);
            let (x2, y2) = project(line[i]);
            if y1 == y2 {
                charge(costs, x1.min(x2), x1.max(x2), y1, y1, WIRE_GAP, false);
                continue;
            }
            let mut j = search_float64s(ys, y1.min(y2));
            while j < ys.len() && ys[j] <= y1.max(y2) {
                let x = x1 + (x2 - x1) * (ys[j] - y1) / (y2 - y1);
                let k = search_float64s(xs, x);
                if k < xs.len() && xs[k] == x {
                    if k > 0 {
                        costs[j * xs.len() + k - 1] += 44.0;
                    }
                    if k + 1 < xs.len() {
                        costs[j * xs.len() + k] += 44.0;
                    }
                } else if k > 0 && k < xs.len() {
                    costs[j * xs.len() + k - 1] += 88.0;
                }
                j += 1;
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct RouteItem {
    state: usize,
    cost: f64,
    estimate: f64,
}

impl Eq for RouteItem {}

impl Ord for RouteItem {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .estimate
            .partial_cmp(&self.estimate)
            .unwrap_or(Ordering::Equal)
            .then_with(|| {
                self.cost
                    .partial_cmp(&other.cost)
                    .unwrap_or(Ordering::Equal)
            })
    }
}

impl PartialOrd for RouteItem {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn route(
    start: Pt,
    end: Pt,
    start_side: Side,
    end_side: Side,
    obstacles: &[Box2],
    sockets: &[Box2],
    existing: &[Vec<Pt>],
) -> Vec<Pt> {
    let from = route_direction(start_side);
    let to = route_direction(end_side) ^ 1;
    if let Some(direct) = straight_route(start, end, from, to, 0.0, obstacles, sockets, existing) {
        return direct;
    }
    let mut xs: Vec<f64> = Vec::with_capacity(obstacles.len() * 2);
    let mut ys: Vec<f64> = Vec::with_capacity(obstacles.len() * 2);
    for b in obstacles {
        xs.push(b.x - SHAPE_GAP);
        xs.push(b.x + b.w + SHAPE_GAP);
        ys.push(b.y - SHAPE_GAP);
        ys.push(b.y + b.h + SHAPE_GAP);
    }
    for line in existing {
        for i in 1..line.len() {
            let (a, b) = (line[i - 1], line[i]);
            if a.0 == b.0 {
                xs.push(a.0 - WIRE_GAP);
                xs.push(a.0 + WIRE_GAP);
            }
            if a.1 == b.1 {
                ys.push(a.1 - WIRE_GAP);
                ys.push(a.1 + WIRE_GAP);
            }
        }
    }
    let source = route_lead(start, from, obstacles);
    let target = route_lead(end, to ^ 1, obstacles);
    route_tracks(&mut xs, start.0, end.0, source.0, target.0);
    route_tracks(&mut ys, start.1, end.1, source.1, target.1);
    let (w, h) = (xs.len(), ys.len());
    let index = |p: Pt| -> usize { search_float64s(&ys, p.1) * w + search_float64s(&xs, p.0) };
    let point = |i: usize| -> Pt { (xs[i % w], ys[i / w]) };
    let origin = index(start);
    let goal = index(end);
    let deltas: [isize; 4] = [1, -1, w as isize, -(w as isize)];
    let total = 4 * w * h + 1;
    let mut dist = vec![f64::INFINITY; total];
    let mut prev = vec![usize::MAX; total];
    let mut prices = vec![0.0f64; 2 * w * h];
    let (prices_h, prices_v) = prices.split_at_mut(w * h);
    route_costs(prices_h, &xs, &ys, false, obstacles, sockets, existing);
    route_costs(prices_v, &ys, &xs, true, obstacles, sockets, existing);
    let first = total - 1;
    dist[first] = 0.0;
    let mut q: BinaryHeap<RouteItem> = BinaryHeap::new();
    q.push(RouteItem {
        state: first,
        cost: 0.0,
        estimate: 0.0,
    });
    while let Some(item) = q.pop() {
        if dist[item.state] != item.cost {
            continue;
        }
        let (mut cur, mut dir) = (item.state / 4, item.state % 4);
        if item.state == first {
            cur = origin;
            dir = from;
        }
        if cur == goal && item.state != first {
            let mut path: Vec<Pt> = vec![end];
            let mut s = item.state;
            while prev[s] != first {
                if s % 4 != prev[s] % 4 {
                    path.push(point(prev[s] / 4));
                }
                s = prev[s];
            }
            path.push(start);
            path.reverse();
            return path;
        }
        let a = point(cur);
        for (d, step) in deltas.iter().enumerate() {
            if d == (dir ^ 1) || (item.state == first && d != from) {
                continue;
            }
            let next_i = cur as isize + *step;
            if next_i < 0 || next_i as usize >= w * h {
                continue;
            }
            let next = next_i as usize;
            if d < 2 && cur / w != next / w {
                continue;
            }
            if (next == goal && d != to) || (next == origin && origin != goal) {
                continue;
            }
            let b = point(next);
            let k = if d >= 2 {
                let k0 = cur.min(next);
                w * h + (k0 % w) * h + k0 / w
            } else {
                cur.min(next)
            };
            let mut cost = item.cost + (b.0 - a.0).abs() + (b.1 - a.1).abs() + prices[k];
            if d != dir {
                cost += TURN_COST;
                for p in [start, end] {
                    cost += (16.0 - (a.0 - p.0).abs() - (a.1 - p.1).abs()).max(0.0) * 6.0;
                }
                cost += 0.001
                    * ((a.0 - (start.0 + end.0) / 2.0).abs()
                        + (a.1 - (start.1 + end.1) / 2.0).abs());
            }
            let state = 4 * next + d;
            if dist[state] != f64::INFINITY && dist[state] <= cost {
                continue;
            }
            dist[state] = cost;
            prev[state] = item.state;
            let estimate = cost + (b.0 - end.0).abs() + (b.1 - end.1).abs();
            q.push(RouteItem {
                state,
                cost,
                estimate,
            });
        }
    }
    if start.0 != end.0 && start.1 != end.1 {
        vec![start, (start.0, end.1), end]
    } else {
        vec![start, end]
    }
}

fn parallel_lane_route(
    start: Pt,
    end: Pt,
    from: Side,
    idx: usize,
    count: usize,
) -> Option<Vec<Pt>> {
    let lane_idx = idx as f64 - (count as f64 - 1.0) / 2.0;
    const LANE_GAP: f64 = 28.0;
    if from.lateral() {
        let dx = end.0 - start.0;
        if (from == Side::Right && dx <= 16.0) || (from == Side::Left && dx >= -16.0) {
            return None;
        }
        if lane_idx == 0.0 {
            if start.1 == end.1 {
                return Some(vec![start, end]);
            }
            let mid_x = (start.0 + end.0) / 2.0;
            return Some(vec![start, (mid_x, start.1), (mid_x, end.1), end]);
        }
        let mut lead = 22.0f64.min(dx.abs() / 4.0);
        if from == Side::Left {
            lead = -lead;
        }
        let y_lane = start.1 + lane_idx * LANE_GAP;
        Some(vec![
            start,
            (start.0 + lead, start.1),
            (start.0 + lead, y_lane),
            (end.0 - lead, y_lane),
            (end.0 - lead, end.1),
            end,
        ])
    } else {
        let dy = end.1 - start.1;
        if (from == Side::Bottom && dy <= 16.0) || (from == Side::Top && dy >= -16.0) {
            return None;
        }
        if lane_idx == 0.0 {
            if start.0 == end.0 {
                return Some(vec![start, end]);
            }
            let mid_y = (start.1 + end.1) / 2.0;
            return Some(vec![start, (start.0, mid_y), (end.0, mid_y), end]);
        }
        let mut lead = 22.0f64.min(dy.abs() / 4.0);
        if from == Side::Top {
            lead = -lead;
        }
        let x_lane = start.0 + lane_idx * LANE_GAP;
        Some(vec![
            start,
            (start.0, start.1 + lead),
            (x_lane, start.1 + lead),
            (x_lane, end.1 - lead),
            (end.0, end.1 - lead),
            end,
        ])
    }
}

fn parallel_lane_clear(
    pts: &[Pt],
    obstacles: &[Box2],
    sockets: &[Box2],
    existing: &[Vec<Pt>],
) -> bool {
    let check_boxes = |a: Pt, b: Pt, boxes: &[Box2], margin: f64| -> bool {
        let (min_x, max_x) = (a.0.min(b.0), a.0.max(b.0));
        let (min_y, max_y) = (a.1.min(b.1), a.1.max(b.1));
        for b_ in boxes {
            let (bx1, bx2) = (b_.x - margin, b_.right() + margin);
            let (by1, by2) = (b_.y - margin, b_.bottom() + margin);
            if a.1 == b.1 {
                if a.1 > by1 && a.1 < by2 && max_x > bx1 && min_x < bx2 {
                    return false;
                }
            } else if a.0 == b.0 && a.0 > bx1 && a.0 < bx2 && max_y > by1 && min_y < by2 {
                return false;
            }
        }
        true
    };
    for i in 1..pts.len() {
        let (a, b) = (pts[i - 1], pts[i]);
        let interior = i > 1 && i < pts.len() - 1;
        let margin = if interior { 6.0 } else { 0.0 };
        if !check_boxes(a, b, obstacles, margin) || !check_boxes(a, b, sockets, margin) {
            return false;
        }
        if !interior && pts.len() > 2 {
            continue;
        }
        let (min_x, max_x) = (a.0.min(b.0), a.0.max(b.0));
        let (min_y, max_y) = (a.1.min(b.1), a.1.max(b.1));
        for line in existing {
            for j in 1..line.len() {
                let (p1, p2) = (line[j - 1], line[j]);
                if a.1 == b.1 && p1.1 == p2.1 && (a.1 - p1.1).abs() < 1.0 {
                    if max_x.min(p1.0.max(p2.0)) - min_x.max(p1.0.min(p2.0)) > 1.0 {
                        return false;
                    }
                } else if a.0 == b.0 && p1.0 == p2.0 && (a.0 - p1.0).abs() < 1.0 {
                    if max_y.min(p1.1.max(p2.1)) - min_y.max(p1.1.min(p2.1)) > 1.0 {
                        return false;
                    }
                }
            }
        }
    }
    true
}

// ---- engine entry --------------------------------------------------------

pub(crate) fn d2_ports_solve(
    g: &mut Graph,
    tables: &RouterTables,
    nlist: &[usize],
    pos_by_id: &mut [Vec<f64>],
) -> Result<(), LayoutFailure> {
    let opts = parse_options(g)?;
    let n = nlist.len();
    if n == 0 {
        return Ok(());
    }
    let n_all = g.iter_nodes().count();
    let pt = crate::common::shape::POINTS_PER_INCH;
    let mut local_of = vec![usize::MAX; n_all];
    for (local, &global) in nlist.iter().enumerate() {
        if global < n_all {
            local_of[global] = local;
        }
    }
    let mut name_to_local: HashMap<String, usize> = HashMap::new();
    let mut nodes: Vec<NodeInfo> = Vec::with_capacity(n);
    for (local, &global) in nlist.iter().enumerate() {
        let name = g
            .iter_nodes()
            .find_map(|(id, node)| (id == global).then(|| node.name.clone()))
            .unwrap_or_default();
        name_to_local.insert(name.clone(), local);
        let dims = &tables.nodes[global].dims;
        let w = (dims.width * pt).max(1.0);
        let h = (dims.height * pt).max(1.0);
        let shape = g
            .node_attr(global, "shape")
            .unwrap_or("ellipse")
            .to_ascii_lowercase();
        let cycle_group = {
            let cg = g.node_attr(global, "cycle_group").unwrap_or("").trim();
            let cyc = g.node_attr(global, "cycle").unwrap_or("").trim();
            if !cg.is_empty() {
                Some(cg.to_string())
            } else if !cyc.is_empty() && truthy(cyc) {
                let lower = cyc.to_ascii_lowercase();
                if lower == "true" || lower == "1" || lower == "yes" {
                    Some("default".to_string())
                } else {
                    Some(cyc.to_string())
                }
            } else {
                None
            }
        };
        let port_marker = g
            .node_attr(global, "port_marker")
            .and_then(Marker::parse)
            .unwrap_or(Marker::Default);
        nodes.push(NodeInfo {
            global,
            local,
            name,
            w,
            h,
            shape,
            cycle_group,
            port_owner: None,
            port_side: None,
            port_marker,
            is_port_node: false,
        });
    }
    // Resolve explicit port nodes (port_owner/port_of + port_side/port).
    for local in 0..n {
        let global = nodes[local].global;
        let owner_name = g
            .node_attr(global, "port_owner")
            .or_else(|| g.node_attr(global, "port_of"))
            .unwrap_or("")
            .trim()
            .to_string();
        if owner_name.is_empty() {
            continue;
        }
        let owner = *name_to_local.get(&owner_name).ok_or_else(|| {
            fail(format!(
                "d2-ports: port node '{}' names unknown port_owner '{}'",
                nodes[local].name, owner_name
            ))
        })?;
        if owner == local {
            return Err(fail(format!(
                "d2-ports: port node '{}' cannot own itself",
                nodes[local].name
            )));
        }
        let side_raw = g
            .node_attr(global, "port_side")
            .or_else(|| g.node_attr(global, "port"))
            .unwrap_or("");
        let side_opt = if side_raw.trim().is_empty() || side_raw.eq_ignore_ascii_case("auto") {
            None
        } else {
            Some(Side::parse(side_raw).ok_or_else(|| {
                fail(format!(
                    "d2-ports: port node '{}' has invalid port_side '{}'",
                    nodes[local].name, side_raw
                ))
            })?)
        };
        nodes[local].port_owner = Some(owner);
        nodes[local].port_side = side_opt;
        nodes[local].is_port_node = true;
    }

    let mut pins: Vec<Pin> = Vec::new();
    let mut port_map: HashMap<(usize, String), usize> = HashMap::new();
    let mut node_pin: Vec<Option<usize>> = vec![None; n];
    let mut pending_node_attrs: Vec<(usize, Vec<(&'static str, String)>)> = Vec::new();
    for local in 0..n {
        let global = nodes[local].global;
        if nodes[local].is_port_node {
            let owner = nodes[local].port_owner.unwrap();
            let pin = Pin {
                host: owner,
                node: Some(local),
                side_opt: nodes[local].port_side,
                side: Side::Left,
                fixed: None,
                marker: nodes[local].port_marker,
                label: None,
                box_: Box2 {
                    x: 0.0,
                    y: 0.0,
                    w: nodes[local].w,
                    h: nodes[local].h,
                },
                anchor: (0.0, 0.0),
                route_anchor: (0.0, 0.0),
                index: 0,
                balance: 0,
                outside_peers: Vec::new(),
                label_w: 0.0,
                label_h: 0.0,
            };
            node_pin[local] = Some(pins.len());
            pins.push(pin);
            continue;
        }
        let raw_ports = g.node_attr(global, "ports").unwrap_or("").trim();
        let sql_cols = sql_table_columns(g, global);
        if raw_ports.is_empty() && sql_cols.is_empty() {
            continue;
        }
        let markers = parse_kv_map(g.node_attr(global, "port_markers").unwrap_or(""));
        let labels = parse_kv_map(g.node_attr(global, "port_labels").unwrap_or(""));
        let default_marker = g
            .node_attr(global, "port_marker")
            .and_then(Marker::parse)
            .unwrap_or(Marker::Default);
        for item in split_items(raw_ports) {
            let parts: Vec<&str> = item.split(':').map(str::trim).collect();
            let name = parts[0];
            if name.is_empty() {
                return Err(fail(format!(
                    "d2-ports: node '{}' has an unnamed port in ports='{raw_ports}'",
                    nodes[local].name
                )));
            }
            if parts.len() > 3 {
                return Err(fail(format!(
                    "d2-ports: node '{}' port '{name}' has invalid part '{}'",
                    nodes[local].name, parts[3]
                )));
            }
            if port_map.contains_key(&(local, name.to_string())) {
                return Err(fail(format!(
                    "d2-ports: node '{}' declares port '{name}' twice",
                    nodes[local].name
                )));
            }
            let side_opt = match parts.get(1).map(|s| s.trim()).unwrap_or("") {
                "" | "auto" => None,
                s => Some(Side::parse(s).ok_or_else(|| {
                    fail(format!(
                        "d2-ports: node '{}' port '{name}' has invalid side '{s}'",
                        nodes[local].name
                    ))
                })?),
            };
            let fixed = match parts.get(2).map(|s| s.trim()) {
                None | Some("") => None,
                Some(pos) => {
                    let xy: Vec<&str> = pos.split(',').map(str::trim).collect();
                    if xy.len() != 2 {
                        return Err(fail(format!(
                            "d2-ports: node '{}' port '{name}' has invalid position '{pos}' (expected x,y in 0..1)",
                            nodes[local].name
                        )));
                    }
                    let parse = |s: &str| -> Result<f64, LayoutFailure> {
                        match s.parse::<f64>() {
                            Ok(v) if (0.0..=1.0).contains(&v) => Ok(v),
                            _ => Err(fail(format!(
                                "d2-ports: node '{}' port '{name}' has invalid position '{pos}' (expected x,y in 0..1)",
                                nodes[local].name
                            ))),
                        }
                    };
                    Some((parse(xy[0])?, parse(xy[1])?))
                }
            };
            let marker = markers
                .get(name)
                .and_then(|m| Marker::parse(m))
                .unwrap_or(default_marker);
            let label = labels.get(name).map(|text| {
                let dims = estimate_text_dims(text);
                (text.clone(), dims)
            });
            let idx = pins.len();
            port_map.insert((local, name.to_string()), idx);
            pins.push(Pin {
                host: local,
                node: None,
                side_opt,
                side: Side::Left,
                fixed,
                marker,
                label,
                box_: Box2 {
                    x: 0.0,
                    y: 0.0,
                    w: 0.0,
                    h: 0.0,
                },
                anchor: (0.0, 0.0),
                route_anchor: (0.0, 0.0),
                index: 0,
                balance: 0,
                outside_peers: Vec::new(),
                label_w: 0.0,
                label_h: 0.0,
            });
        }
        if !sql_cols.is_empty() {
            let mut names = Vec::new();
            for (name, side, frac) in sql_cols {
                if port_map.contains_key(&(local, name.clone())) {
                    return Err(fail(format!(
                        "d2-ports: node '{}' declares SQL column port '{name}' twice",
                        nodes[local].name
                    )));
                }
                let fixed = if side.lateral() {
                    Some((if side == Side::Left { 0.0 } else { 1.0 }, 1.0 - frac))
                } else {
                    Some((frac, if side == Side::Top { 1.0 } else { 0.0 }))
                };
                let idx = pins.len();
                port_map.insert((local, name.clone()), idx);
                names.push(format!("{name}:{frac:.4}"));
                pins.push(Pin {
                    host: local,
                    node: None,
                    side_opt: Some(side),
                    side,
                    fixed,
                    marker: Marker::None,
                    label: None,
                    box_: Box2 {
                        x: 0.0,
                        y: 0.0,
                        w: 0.0,
                        h: 0.0,
                    },
                    anchor: (0.0, 0.0),
                    route_anchor: (0.0, 0.0),
                    index: 0,
                    balance: 0,
                    outside_peers: Vec::new(),
                    label_w: 0.0,
                    label_h: 0.0,
                });
            }
            pending_node_attrs.push((global, vec![("ports-sql-columns", names.join(";"))]));
        }
    }

    // Resolve edge endpoints and collect balance / label metadata.
    let pending_ends = take_pending_ends();
    let mut edge_infos: Vec<Option<EdgeInfo>> = vec![None; g.edges.len()];
    for (ei, e) in g.edges.iter().enumerate() {
        let Some(u) = local_of.get(e.tail).copied().filter(|&v| v != usize::MAX) else {
            continue;
        };
        let Some(v) = local_of.get(e.head).copied().filter(|&w| w != usize::MAX) else {
            continue;
        };
        let resolve =
            |endpoint: usize, attr: &str| -> Result<(Option<usize>, Option<Side>), LayoutFailure> {
                if let Some(pi) = node_pin[endpoint] {
                    return Ok((Some(pi), None));
                }
                let raw = pending_ends
                    .as_ref()
                    .and_then(|ends| ends.get(ei))
                    .map(|(t, h)| {
                        if attr == "tailport" {
                            t.as_str()
                        } else {
                            h.as_str()
                        }
                    })
                    .unwrap_or_else(|| e.attrs.get(attr).unwrap_or(""))
                    .trim();
                if raw.is_empty() {
                    return Ok((None, None));
                }
                if let Some(&pi) = port_map.get(&(endpoint, raw.to_string())) {
                    return Ok((Some(pi), None));
                }
                if let Some(side) = parse_compass_side(raw) {
                    return Ok((None, Some(side)));
                }
                Err(fail(format!(
                    "d2-ports: edge {ei} {attr}='{raw}' names undeclared port on node '{}'",
                    nodes[endpoint].name
                )))
            };
        let (tail_pin, tail_forced_side) = resolve(u, "tailport")?;
        let (head_pin, head_forced_side) = resolve(v, "headport")?;
        let dir = e.attrs.get("dir").unwrap_or("").trim().to_ascii_lowercase();
        let mut tail_out = true;
        let mut head_out = false;
        if dir == "back" {
            tail_out = false;
            head_out = true;
        }
        let label_dims = tables
            .edge_labels
            .get(ei)
            .and_then(|r| r.label.as_ref())
            .filter(|l| !l.text.is_empty())
            .map(|l| l.dimen);
        for (pin_opt, out, peer) in [(tail_pin, tail_out, v), (head_pin, head_out, u)] {
            if let Some(pi) = pin_opt {
                pins[pi].balance += if out { 1 } else { -1 };
                pins[pi].outside_peers.push(peer);
                if let Some((lw, lh)) = label_dims {
                    pins[pi].label_w = pins[pi].label_w.max(lw);
                    pins[pi].label_h = pins[pi].label_h.max(lh);
                }
            }
        }
        let branch = e.attrs.get("branch").and_then(|raw| {
            let raw = raw.trim();
            (!raw.is_empty() && truthy(raw)).then(|| raw.to_string())
        });
        let cycle = e.attrs.get("cycle").is_some_and(truthy);
        edge_infos[ei] = Some(EdgeInfo {
            u,
            v,
            tail_pin,
            head_pin,
            tail_forced_side,
            head_forced_side,
            branch,
            cycle,
        });
    }

    // Resolve auto sides and build per-host side lists.
    let flow = opts.direction.flow_side();
    for pin in pins.iter_mut() {
        pin.side = match pin.side_opt {
            Some(s) => s,
            None => {
                if pin.balance < 0 {
                    flow.opposite()
                } else {
                    flow
                }
            }
        };
    }
    let mut side_lists: Vec<Vec<Vec<usize>>> = vec![vec![Vec::new(); 4]; n];
    for pi in 0..pins.len() {
        let host = pins[pi].host;
        let side = pins[pi].side.index();
        let idx = side_lists[host][side].len();
        pins[pi].index = idx;
        side_lists[host][side].push(pi);
    }

    // Host expansion for port banks (d2ports `host.measure`): reserve enough
    // length on each side for its pins, labels, markers and title header.
    let mut container_flags: Vec<bool> = vec![false; n];
    for local in 0..n {
        let global = nodes[local].global;
        if nodes[local].is_port_node {
            continue;
        }
        let shape = nodes[local].shape.clone();
        let is_container = shape.contains("container")
            || shape.contains("tab")
            || g.node_attr(global, "container")
                .is_some_and(bool_attr_value)
            || g.node_attr(global, "grid-frame")
                .is_some_and(bool_attr_value)
            || g.node_attr(global, "frame").is_some_and(bool_attr_value);
        container_flags[local] = is_container;
        if side_lists[local].iter().all(|s| s.is_empty()) {
            continue;
        }
        let (l, left) = measure_side(local, Side::Left, &side_lists, &pins, &nodes);
        let (r, right) = measure_side(local, Side::Right, &side_lists, &pins, &nodes);
        let (t, top) = measure_side(local, Side::Top, &side_lists, &pins, &nodes);
        let (b, bottom) = measure_side(local, Side::Bottom, &side_lists, &pins, &nodes);
        let diamond = is_diamond(&nodes, local);
        let raw_label = g.node_attr(global, "label").unwrap_or("");
        let has_label = !raw_label.trim().is_empty() && raw_label.trim() != "\\N";
        let (lw, lh) = if has_label {
            estimate_text_dims(raw_label)
        } else {
            (0.0, 0.0)
        };
        let mut header = 0.0;
        if has_label && ((l + r > 0.0 && t == 0.0 && !diamond) || is_container) {
            header = lh + 16.0;
        }
        let mut new_w = nodes[local]
            .w
            .max(lw + 48.0)
            .max(t)
            .max(b)
            .max(left + right + 40.0)
            .max(144.0);
        let mut new_h = nodes[local]
            .h
            .max((l.max(r) + header + 12.0).max(top + bottom + header));
        if is_container && has_label {
            new_h = new_h.max(lh + 16.0 + 12.0);
        }
        let has_icon = ["icon", "image", "avatar"].iter().any(|name| {
            g.node_attr(global, name)
                .is_some_and(|v| !v.trim().is_empty())
        });
        if has_icon {
            new_w = new_w.max(left + right + 48.0 + 24.0);
            new_h = new_h.max(top + bottom + header + 48.0 + 24.0);
        }
        if new_w > nodes[local].w + 1e-6 || new_h > nodes[local].h + 1e-6 {
            pending_node_attrs.push((
                global,
                vec![
                    ("ports-host-width", format!("{new_w}")),
                    ("ports-host-height", format!("{new_h}")),
                    ("ports-host-original-width", format!("{}", nodes[local].w)),
                    ("ports-host-original-height", format!("{}", nodes[local].h)),
                    ("ports-host-expanded", "true".to_string()),
                ],
            ));
            nodes[local].w = new_w;
            nodes[local].h = new_h;
        }
    }

    // ---- placement of normal and cycle nodes -----------------------------
    let mut centers: Vec<Pt> = vec![(0.0, 0.0); n];
    let active: Vec<usize> = (0..n).filter(|&i| !nodes[i].is_port_node).collect();
    let mut cycle_groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for &i in &active {
        if let Some(group) = &nodes[i].cycle_group {
            cycle_groups.entry(group.clone()).or_default().push(i);
        }
    }
    let cycle_members: Vec<bool> = nodes
        .iter()
        .map(|nd| !nd.is_port_node && nd.cycle_group.is_some())
        .collect();
    let normal: Vec<usize> = active
        .iter()
        .copied()
        .filter(|&i| !cycle_members[i])
        .collect();
    // Rank normal nodes by longest path on a DFS/topological order.
    let mut rank = vec![0usize; n];
    if !normal.is_empty() {
        let mut normal_set = vec![false; n];
        for &i in &normal {
            normal_set[i] = true;
        }
        let mut succ: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut indeg = vec![0usize; n];
        let mut seen_pairs: Vec<(usize, usize)> = Vec::new();
        for info in edge_infos.iter().flatten() {
            if info.u == info.v || !normal_set[info.u] || !normal_set[info.v] {
                continue;
            }
            if seen_pairs.contains(&(info.u, info.v)) {
                continue;
            }
            seen_pairs.push((info.u, info.v));
            succ[info.u].push(info.v);
            indeg[info.v] += 1;
        }
        let mut q: VecDeque<usize> = normal.iter().copied().filter(|&i| indeg[i] == 0).collect();
        let mut topo: Vec<usize> = Vec::with_capacity(normal.len());
        let mut placed = vec![false; n];
        while topo.len() < normal.len() {
            let u = if let Some(u) = q.pop_front() {
                u
            } else {
                match normal.iter().copied().find(|&i| !placed[i]) {
                    Some(u) => u,
                    None => break,
                }
            };
            if placed[u] {
                continue;
            }
            placed[u] = true;
            topo.push(u);
            for &v in &succ[u] {
                if !placed[v] {
                    indeg[v] = indeg[v].saturating_sub(1);
                    if indeg[v] == 0 {
                        q.push_back(v);
                    }
                }
            }
        }
        for &u in &topo {
            for &v in &succ[u] {
                if rank[v] < rank[u] + 1 {
                    rank[v] = rank[u] + 1;
                }
            }
        }
        let max_rank = normal.iter().map(|&i| rank[i]).max().unwrap_or(0);
        let mut levels: Vec<Vec<usize>> = vec![Vec::new(); max_rank + 1];
        for &i in &normal {
            levels[rank[i]].push(i);
        }
        for level in levels.iter_mut() {
            level.sort_unstable();
        }
        // Two deterministic barycenter sweeps.
        for _ in 0..2 {
            let mut pos_in_level = vec![0usize; n];
            for level in &levels {
                for (pos, &u) in level.iter().enumerate() {
                    pos_in_level[u] = pos;
                }
            }
            let mut new_levels = levels.clone();
            for r in 1..new_levels.len() {
                let mut keyed: Vec<(f64, usize)> = new_levels[r]
                    .iter()
                    .map(|&u| {
                        let mut sum = 0.0;
                        let mut cnt = 0usize;
                        for info in edge_infos.iter().flatten() {
                            if info.v == u && rank[info.u] + 1 == r {
                                sum += pos_in_level[info.u] as f64;
                                cnt += 1;
                            }
                        }
                        let bary = if cnt == 0 {
                            pos_in_level[u] as f64
                        } else {
                            sum / cnt as f64
                        };
                        (bary, u)
                    })
                    .collect();
                keyed.sort_by(|a, b| {
                    a.0.partial_cmp(&b.0)
                        .unwrap_or(Ordering::Equal)
                        .then_with(|| a.1.cmp(&b.1))
                });
                new_levels[r] = keyed.into_iter().map(|(_, u)| u).collect();
            }
            levels = new_levels;
        }
        let vertical = opts.direction.vertical();
        let rank_gap = opts.spacing + 20.0;
        let mut flow_cursor = 0.0f64;
        let mut flow_center = vec![0.0f64; n];
        let mut cross_center = vec![0.0f64; n];
        for level in &levels {
            let mut cursor = 0.0f64;
            for &u in level {
                let extent = if vertical { nodes[u].w } else { nodes[u].h };
                cross_center[u] = cursor + extent / 2.0;
                cursor += extent + opts.spacing;
            }
            let total = cursor - opts.spacing;
            for &u in level {
                cross_center[u] -= total / 2.0;
            }
            let band = level
                .iter()
                .map(|&u| if vertical { nodes[u].h } else { nodes[u].w })
                .fold(0.0f64, f64::max);
            let fc = flow_cursor + band / 2.0;
            for &u in level {
                flow_center[u] = fc;
            }
            flow_cursor += band + rank_gap;
        }
        for &u in &normal {
            centers[u] = match opts.direction {
                Direction::Down => (cross_center[u], flow_center[u]),
                Direction::Up => (cross_center[u], -flow_center[u]),
                Direction::Right => (flow_center[u], cross_center[u]),
                Direction::Left => (-flow_center[u], cross_center[u]),
            };
        }
    }
    let mut node_boxes: Vec<Box2> = nodes
        .iter()
        .map(|nd| Box2::new(centers[nd.local].0, centers[nd.local].1, nd.w, nd.h))
        .collect();
    // Cycle groups: deterministic ring placement below the normal layout.
    let mut cycle_centers: Vec<Option<Pt>> = vec![None; n];
    if !cycle_groups.is_empty() {
        let normal_bbox = if normal.is_empty() {
            None
        } else {
            let mut min_x = f64::INFINITY;
            let mut max_x = f64::NEG_INFINITY;
            let mut min_y = f64::INFINITY;
            let mut max_y = f64::NEG_INFINITY;
            for &i in &normal {
                let b = node_boxes[i];
                min_x = min_x.min(b.x);
                max_x = max_x.max(b.right());
                min_y = min_y.min(b.y);
                max_y = max_y.max(b.bottom());
            }
            Some((min_x, max_x, min_y, max_y))
        };
        let mut cursor_bottom = normal_bbox.map(|b| b.3).unwrap_or(0.0);
        for members in cycle_groups.values() {
            let m = members.len();
            let max_size = members
                .iter()
                .map(|&i| nodes[i].w.max(nodes[i].h))
                .fold(0.0f64, f64::max);
            let radius = if m <= 1 {
                0.0
            } else {
                let needed = (max_size + opts.spacing) * m as f64 / (2.0 * std::f64::consts::PI);
                opts.cycle_radius.max(needed)
            };
            let cx = normal_bbox.map(|b| (b.0 + b.1) / 2.0).unwrap_or(0.0);
            let max_half_h = members
                .iter()
                .map(|&i| nodes[i].h / 2.0)
                .fold(0.0f64, f64::max);
            let cy = if normal_bbox.is_none() && cursor_bottom == 0.0 {
                0.0
            } else {
                cursor_bottom + opts.spacing + radius + max_half_h
            };
            for (i, &u) in members.iter().enumerate() {
                let angle = if m <= 1 {
                    0.0
                } else {
                    -std::f64::consts::FRAC_PI_2 + 2.0 * std::f64::consts::PI * i as f64 / m as f64
                };
                let c = (cx + radius * angle.cos(), cy + radius * angle.sin());
                centers[u] = c;
                node_boxes[u] = Box2::new(c.0, c.1, nodes[u].w, nodes[u].h);
                cycle_centers[u] = Some((cx, cy));
            }
            cursor_bottom = cy + radius + max_half_h;
        }
    }

    // Container projection: a container box encloses its descendant nodes;
    // frame title insets reserve the title strip inside the top edge.
    let mut container_boxes_vec: Vec<Option<Box2>> = vec![None; n];
    let mut container_members: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut frame_title_insets: Vec<f64> = vec![0.0; n];
    for host in 0..n {
        if !container_flags[host] || nodes[host].is_port_node {
            continue;
        }
        let host_name = nodes[host].name.clone();
        let global = nodes[host].global;
        let mut members = Vec::new();
        for j in 0..n {
            if j == host || nodes[j].is_port_node {
                continue;
            }
            let gid = nodes[j].global;
            let parent = [
                "container",
                "ports-container",
                "parent",
                "container-of",
                "frame-parent",
            ]
            .iter()
            .find_map(|name| {
                g.node_attr(gid, name)
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
            });
            if let Some(parent) = parent {
                if parent == host_name || parent == global.to_string() {
                    members.push(j);
                }
            }
        }
        if members.is_empty() {
            continue;
        }
        let mut x0 = f64::INFINITY;
        let mut y0 = f64::INFINITY;
        let mut x1 = f64::NEG_INFINITY;
        let mut y1 = f64::NEG_INFINITY;
        for &j in &members {
            let b = node_boxes[j];
            x0 = x0.min(b.x);
            y0 = y0.min(b.y);
            x1 = x1.max(b.right());
            y1 = y1.max(b.bottom());
        }
        let pad = 12.0;
        let cbox = Box2 {
            x: x0 - pad,
            y: y0 - pad,
            w: (x1 - x0) + 2.0 * pad,
            h: (y1 - y0) + 2.0 * pad,
        };
        node_boxes[host] = cbox;
        centers[host] = cbox.center();
        nodes[host].w = cbox.w;
        nodes[host].h = cbox.h;
        container_boxes_vec[host] = Some(cbox);
        let title_raw = ["frame-title", "grid-title"]
            .iter()
            .find_map(|name| {
                g.node_attr(global, name)
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
            })
            .or_else(|| {
                let label = g.node_attr(global, "label").unwrap_or("");
                (!label.trim().is_empty() && label.trim() != "\\N").then_some(label)
            });
        if let Some(title) = title_raw {
            let (_, th) = estimate_text_dims(title);
            frame_title_insets[host] = th + 8.0;
        }
        container_members[host] = members;
    }

    // ---- place ports on host boxes --------------------------------------
    place_ports(n, &mut side_lists, &mut pins, &nodes, &node_boxes);
    for pi in 0..pins.len() {
        if let Some(node_local) = pins[pi].node {
            centers[node_local] = pins[pi].anchor;
            node_boxes[node_local] = Box2::new(
                pins[pi].anchor.0,
                pins[pi].anchor.1,
                nodes[node_local].w,
                nodes[node_local].h,
            );
            pins[pi].box_ = node_boxes[node_local];
            pins[pi].route_anchor = pins[pi].box_.boundary(pins[pi].side);
        }
    }

    // ---- edge routing ----------------------------------------------------
    let visibility = talapaint::Visibility::new(g);
    let mut routes: Vec<Option<Vec<Pt>>> = vec![None; g.edges.len()];
    let mut routed_edges: Vec<usize> = Vec::new();
    let mut used_contacts: HashMap<(usize, usize), Vec<(f64, f64)>> = HashMap::new();
    let mut pair_count: HashMap<(usize, usize), usize> = HashMap::new();
    for info in edge_infos.iter().flatten() {
        let key = (info.u.min(info.v), info.u.max(info.v));
        *pair_count.entry(key).or_insert(0) += 1;
    }
    let mut pair_seen: HashMap<(usize, usize), usize> = HashMap::new();

    // Face helper (needs boxes, pins, cycle info).
    let face_of = |node: usize,
                   peer: usize,
                   peer_pin: Option<usize>,
                   node_boxes: &[Box2],
                   nodes: &[NodeInfo],
                   pins: &[Pin],
                   node_pin: &[Option<usize>],
                   cycle_centers: &[Option<Pt>]|
     -> Side {
        if let Some(pi) = node_pin[node] {
            let pin = &pins[pi];
            if let Some(host) = pin.node.map(|_| pin.host) {
                if peer == host {
                    return pin.side.opposite();
                }
            }
            return pin.side;
        }
        if nodes[node].cycle_group.is_some() {
            // Ring members prefer their outward face for every incident edge
            // (both external callers and same-ring arcs), so cycle wiring
            // travels along the rim instead of cutting through the ring.
            if let Some((cx, cy)) = cycle_centers[node] {
                let c = node_boxes[node].center();
                let dx = c.0 - cx;
                let dy = c.1 - cy;
                return if dx.abs() >= dy.abs() {
                    if dx >= 0.0 { Side::Right } else { Side::Left }
                } else if dy >= 0.0 {
                    Side::Bottom
                } else {
                    Side::Top
                };
            }
        }
        let a = node_boxes[node].center();
        let b = node_boxes[peer].center();
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        if let Some(ppi) = peer_pin {
            let side = pins[ppi].side.opposite();
            let nb = node_boxes[node];
            let prefer = match side {
                Side::Left => dx < -nb.w / 2.0,
                Side::Right => dx > nb.w / 2.0,
                Side::Top => dy < -nb.h / 2.0,
                Side::Bottom => dy > nb.h / 2.0,
            };
            if prefer {
                return side;
            }
        }
        let nb = node_boxes[node];
        if dx.abs() - nb.w / 2.0 > dy.abs() - nb.h / 2.0 {
            if dx < 0.0 { Side::Left } else { Side::Right }
        } else if dy < 0.0 {
            Side::Top
        } else {
            Side::Bottom
        }
    };

    // Precompute non-port fanout groups (node, side) -> list of (edge, role).
    let mut fanout_groups: HashMap<(usize, Side), Vec<(usize, usize)>> = HashMap::new();
    for (ei, info_opt) in edge_infos.iter().enumerate() {
        let Some(info) = info_opt else { continue };
        for role in 0..2usize {
            let (node, peer, pin, peer_pin) = if role == 0 {
                (info.u, info.v, info.tail_pin, info.head_pin)
            } else {
                (info.v, info.u, info.head_pin, info.tail_pin)
            };
            if nodes[node].is_port_node {
                continue;
            }
            if pin.is_some() && info.branch.is_none() {
                continue;
            }
            let side = if let Some(pi) = pin {
                pins[pi].side
            } else {
                face_of(
                    node,
                    peer,
                    peer_pin,
                    &node_boxes,
                    &nodes,
                    &pins,
                    &node_pin,
                    &cycle_centers,
                )
            };
            fanout_groups
                .entry((node, side))
                .or_default()
                .push((ei, role));
        }
    }
    let attach = |node: usize,
                  side: Side,
                  node_boxes: &[Box2],
                  side_lists: &[Vec<Vec<usize>>],
                  pins: &[Pin]|
     -> Pt {
        let nb = node_boxes[node];
        let mut p = nb.boundary(side);
        let list = &side_lists[node][side.index()];
        if !list.is_empty() {
            let (coord, lo, hi) = if side.lateral() {
                (&mut p.1, nb.y, nb.bottom())
            } else {
                (&mut p.0, nb.x, nb.right())
            };
            let orig = *coord;
            let mut lo = lo + 8.0;
            let hi = hi - 8.0;
            let mut best = orig;
            let mut distance = f64::INFINITY;
            let consider = |a: f64, b: f64, best: &mut f64, distance: &mut f64| {
                if a > b {
                    return;
                }
                let v = a.max(orig.min(b));
                let d = (v - orig).abs();
                if d < *distance {
                    *best = v;
                    *distance = d;
                }
            };
            for &pi in list {
                let pb = pins[pi].box_;
                let (start, size) = if side.lateral() {
                    (pb.y, pb.h)
                } else {
                    (pb.x, pb.w)
                };
                consider(lo, start - 10.0, &mut best, &mut distance);
                lo = start + size + 10.0;
            }
            consider(lo, hi, &mut best, &mut distance);
            *coord = best;
        }
        p
    };
    let apply_fanout = |p: &mut Pt, side: Side, nb: Box2, off: f64| {
        if off == 0.0 {
            return;
        }
        if side.lateral() {
            let pad = 8.0f64.min(nb.h / 4.0);
            p.1 = (p.1 + off).clamp(nb.y + pad, nb.bottom() - pad);
        } else {
            let pad = 8.0f64.min(nb.w / 4.0);
            p.0 = (p.0 + off).clamp(nb.x + pad, nb.right() - pad);
        }
    };
    let adjust_cycle_contact = |p: &mut Pt, side: Side, nb: Box2, used: &[(f64, f64)]| -> bool {
        if used.is_empty() {
            return true;
        }
        let (coord, lo, hi, size) = if side.lateral() {
            (&mut p.1, nb.y, nb.bottom(), nb.h)
        } else {
            (&mut p.0, nb.x, nb.right(), nb.w)
        };
        let inset = 6.0f64.min(size / 4.0);
        let lo = lo + inset;
        let hi = hi - inset;
        if lo > hi {
            return false;
        }
        let mut slots: Vec<(f64, f64)> = used.to_vec();
        slots.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(Ordering::Equal));
        let orig = *coord;
        let mut best = orig.clamp(lo, hi);
        let mut best_d = (best - orig).abs();
        let mut cur = lo;
        let consider = |a: f64, b: f64, best: &mut f64, best_d: &mut f64| {
            if a > b {
                return;
            }
            let v = orig.clamp(a, b);
            let d = (v - orig).abs();
            if d + 1e-9 < *best_d {
                *best = v;
                *best_d = d;
            }
        };
        for &(s0, s1) in &slots {
            consider(cur, s0, &mut best, &mut best_d);
            cur = cur.max(s1);
        }
        consider(cur, hi, &mut best, &mut best_d);
        *coord = best;
        !slots
            .iter()
            .any(|&(a, b)| best >= a - 1e-9 && best <= b + 1e-9)
    };
    let cycle_faces_order = |node: usize, cur_side: Side| -> [Side; 3] {
        let c = node_boxes[node].center();
        let (mut a, mut b) = if cur_side.lateral() {
            (Side::Top, Side::Bottom)
        } else {
            (Side::Left, Side::Right)
        };
        if let Some((cx, cy)) = cycle_centers[node] {
            let (dx, dy) = (c.0 - cx, c.1 - cy);
            if cur_side.lateral() && dy < 0.0 {
                std::mem::swap(&mut a, &mut b);
            } else if !cur_side.lateral() && dx > 0.0 {
                std::mem::swap(&mut a, &mut b);
            }
        }
        [a, b, cur_side.opposite()]
    };

    let mut hidden_edges: Vec<usize> = Vec::new();
    let mut hidden_labels: Vec<usize> = Vec::new();
    let mut direct_wire_edges: Vec<usize> = Vec::new();
    if opts.paint_visibility {
        for ei in 0..g.edges.len() {
            if !talapaint::edge_label_visible(g, ei) {
                hidden_labels.push(ei);
            }
        }
    }
    let mut tap_info: HashMap<usize, (usize, f64)> = HashMap::new();
    for (ei, e) in g.edges.iter().enumerate() {
        let raw = ["tap-edge", "branch-parent", "branch-tap", "tap"]
            .iter()
            .find_map(|name| e.attrs.get(name).map(str::trim).filter(|v| !v.is_empty()));
        let Some(raw) = raw else { continue };
        let parent = if let Ok(idx) = raw.parse::<usize>() {
            Some(idx)
        } else if let Some((tail, head)) = raw.split_once("->") {
            let tail = tail.trim();
            let head = head.trim();
            (0..g.edges.len()).find(|&j| {
                let ej = &g.edges[j];
                g.node(ej.tail).name == tail && g.node(ej.head).name == head
            })
        } else {
            None
        };
        let frac = ["tap-fraction", "tap-at"]
            .iter()
            .find_map(|name| e.attrs.get(name).and_then(|v| v.trim().parse::<f64>().ok()))
            .unwrap_or(0.5)
            .clamp(0.0, 1.0);
        if let Some(parent) = parent
            && parent != ei
            && parent < g.edges.len()
        {
            tap_info.insert(ei, (parent, frac));
        }
    }

    for ei in 0..g.edges.len() {
        let Some(info) = edge_infos[ei].clone() else {
            continue;
        };
        if tap_info.contains_key(&ei) {
            continue;
        }
        if opts.paint_visibility && !talapaint::edge_visible(g, ei) {
            hidden_edges.push(ei);
            continue;
        }
        let mut obstacles: Vec<Box2> = Vec::new();
        let mut sockets: Vec<Box2> = Vec::new();
        for local in 0..n {
            if container_flags[local]
                && (container_members[local].contains(&info.u)
                    || container_members[local].contains(&info.v)
                    || info.u == local
                    || info.v == local)
            {
                continue;
            }
            let nd = &nodes[local];
            if nd.is_port_node {
                match nd.port_marker {
                    Marker::Tab => obstacles.push(node_boxes[local]),
                    Marker::Square => sockets.push(node_boxes[local]),
                    _ => {}
                }
                continue;
            }
            if opts.paint_visibility && visibility.spacer(nd.global) {
                continue;
            }
            obstacles.push(node_boxes[local]);
            for &pi in side_lists[local].iter().flatten() {
                let pin = &pins[pi];
                match pin.marker {
                    Marker::Tab if pin.node.is_none() => obstacles.push(pin.box_),
                    Marker::Square if pin.node.is_none() => sockets.push(pin.box_),
                    _ => {}
                }
            }
        }
        let same_style = |a: usize, b: usize| -> bool {
            let ea = &g.edges[a];
            let eb = &g.edges[b];
            let val = |e: &crate::cgraph::model::Edge, name: &str| {
                e.attrs.get(name).unwrap_or("").to_string()
            };
            val(ea, "color") == val(eb, "color")
                && val(ea, "style") == val(eb, "style")
                && val(ea, "penwidth") == val(eb, "penwidth")
        };
        let mut existing: Vec<Vec<Pt>> = Vec::new();
        for &other in &routed_edges {
            let oi = edge_infos[other].as_ref().unwrap();
            let same_pair =
                (info.u == oi.u && info.v == oi.v) || (info.u == oi.v && info.v == oi.u);
            if !same_pair {
                let shared_port = (info.u == oi.u
                    && (info.tail_pin.is_some() || oi.tail_pin.is_some()))
                    || (info.v == oi.v && (info.head_pin.is_some() || oi.head_pin.is_some()))
                    || (info.u == oi.v && (info.tail_pin.is_some() || oi.head_pin.is_some()))
                    || (info.v == oi.u && (info.head_pin.is_some() || oi.tail_pin.is_some()));
                if shared_port && same_style(ei, other) {
                    continue;
                }
            }
            if let Some(r) = &routes[other] {
                existing.push(r.clone());
            }
        }
        let (from, mut start, tail_pin_used) = if let Some(pi) = info.tail_pin {
            (pins[pi].side, pins[pi].route_anchor, true)
        } else if let Some(side) = info.tail_forced_side {
            (
                side,
                attach(info.u, side, &node_boxes, &side_lists, &pins),
                true,
            )
        } else {
            let side = face_of(
                info.u,
                info.v,
                info.head_pin,
                &node_boxes,
                &nodes,
                &pins,
                &node_pin,
                &cycle_centers,
            );
            (
                side,
                attach(info.u, side, &node_boxes, &side_lists, &pins),
                false,
            )
        };
        let (to, mut end, head_pin_used) = if let Some(pi) = info.head_pin {
            (pins[pi].side, pins[pi].route_anchor, true)
        } else if let Some(side) = info.head_forced_side {
            (
                side,
                attach(info.v, side, &node_boxes, &side_lists, &pins),
                true,
            )
        } else {
            let side = face_of(
                info.v,
                info.u,
                info.tail_pin,
                &node_boxes,
                &nodes,
                &pins,
                &node_pin,
                &cycle_centers,
            );
            (
                side,
                attach(info.v, side, &node_boxes, &side_lists, &pins),
                false,
            )
        };
        if container_flags[info.u]
            && from == Side::Top
            && info.tail_pin.is_none()
            && frame_title_insets[info.u] > 0.0
        {
            start.1 += frame_title_insets[info.u];
        }
        if container_flags[info.v]
            && to == Side::Top
            && info.head_pin.is_none()
            && frame_title_insets[info.v] > 0.0
        {
            end.1 += frame_title_insets[info.v];
        }
        // Fanout offsets for ordinary (non-port) endpoints.
        for (role, node, side, pin_used, pt) in [
            (0usize, info.u, from, tail_pin_used, &mut start),
            (1usize, info.v, to, head_pin_used, &mut end),
        ] {
            if nodes[node].is_port_node || (pin_used && info.branch.is_none()) {
                continue;
            }
            if let Some(group) = fanout_groups.get(&(node, side)) {
                if group.len() > 1 {
                    if let Some(idx) = group.iter().position(|&(ge, gr)| ge == ei && gr == role) {
                        let nb = node_boxes[node];
                        let span = if side.lateral() { nb.h } else { nb.w };
                        let count = group.len() as f64;
                        let cap = if info.branch.is_some() {
                            opts.branch_gap
                        } else {
                            18.0
                        };
                        let step = cap.min(10.0f64.max((span - 16.0) / count));
                        let off = (idx as f64 - (group.len() as f64 - 1.0) / 2.0) * step;
                        apply_fanout(pt, side, nb, off);
                    }
                }
            }
        }
        let cycle_mode = info.cycle
            || nodes[info.u].cycle_group.is_some()
            || nodes[info.v].cycle_group.is_some();
        let mut from = from;
        let mut to = to;
        if cycle_mode {
            if !tail_pin_used && !nodes[info.u].is_port_node {
                if let Some(used) = used_contacts.get(&(info.u, from.index())) {
                    let ok = adjust_cycle_contact(&mut start, from, node_boxes[info.u], used);
                    if !ok {
                        for alt in cycle_faces_order(info.u, from) {
                            let mut cand = attach(info.u, alt, &node_boxes, &side_lists, &pins);
                            match used_contacts.get(&(info.u, alt.index())) {
                                Some(u)
                                    if !adjust_cycle_contact(
                                        &mut cand,
                                        alt,
                                        node_boxes[info.u],
                                        u,
                                    ) =>
                                {
                                    continue;
                                }
                                _ => {}
                            }
                            from = alt;
                            start = cand;
                            break;
                        }
                    }
                }
            }
            if !head_pin_used && !nodes[info.v].is_port_node {
                if let Some(used) = used_contacts.get(&(info.v, to.index())) {
                    let ok = adjust_cycle_contact(&mut end, to, node_boxes[info.v], used);
                    if !ok {
                        for alt in cycle_faces_order(info.v, to) {
                            let mut cand = attach(info.v, alt, &node_boxes, &side_lists, &pins);
                            match used_contacts.get(&(info.v, alt.index())) {
                                Some(u)
                                    if !adjust_cycle_contact(
                                        &mut cand,
                                        alt,
                                        node_boxes[info.v],
                                        u,
                                    ) =>
                                {
                                    continue;
                                }
                                _ => {}
                            }
                            to = alt;
                            end = cand;
                            break;
                        }
                    }
                }
            }
        }
        let pk = (info.u.min(info.v), info.u.max(info.v));
        let p_count = pair_count.get(&pk).copied().unwrap_or(1);
        let p_idx = pair_seen.get(&pk).copied().unwrap_or(0);
        pair_seen.insert(pk, p_idx + 1);
        let aligned = if from.lateral() {
            (start.1 - end.1).abs() <= 1.0
        } else {
            (start.0 - end.0).abs() <= 1.0
        };
        let mut route_pts: Option<Vec<Pt>> = None;
        let mut direct_wire = false;
        if p_count == 1
            && info.branch.is_none()
            && let Some((cand, moved)) = direct_wire_candidate(
                g,
                &nodes,
                &node_boxes,
                &pins,
                info.u,
                info.v,
                start,
                end,
                from,
                to,
                info.tail_pin,
                info.head_pin,
                &obstacles,
                &sockets,
                &existing,
            )
        {
            for (pi, anchor) in moved {
                let p = &mut pins[pi];
                p.box_ = Box2::new(anchor.0, anchor.1, p.box_.w, p.box_.h);
                let offset_marker =
                    p.node.is_some() || matches!(p.marker, Marker::Square | Marker::Tab);
                p.anchor = anchor;
                p.route_anchor = if offset_marker {
                    p.box_.boundary(p.side)
                } else {
                    anchor
                };
            }
            route_pts = Some(cand);
            direct_wire = true;
        }
        if !direct_wire && p_count > 1 && from == to.opposite() && aligned {
            if let Some(cand) = parallel_lane_route(start, end, from, p_idx, p_count) {
                if parallel_lane_clear(&cand, &obstacles, &sockets, &existing) {
                    route_pts = Some(cand);
                }
            }
        }
        let mut pts = match route_pts {
            Some(cand) => cand,
            None => route(start, end, from, to, &obstacles, &sockets, &existing),
        };
        if direct_wire {
            direct_wire_edges.push(ei);
        }
        if let Some(refined) =
            refine_bent_route(&pts, start, end, from, to, &obstacles, &sockets, &existing)
        {
            pts = refined;
        }
        for host in 0..n {
            if let Some(cbox) = container_boxes_vec[host]
                && info.u != host
                && info.v != host
            {
                insert_box_crossings(&mut pts, cbox);
            }
        }
        // Record contact intervals for later cycle-contact clearance.
        for (node, side, pt, pin_used) in [
            (info.u, from, pts[0], tail_pin_used),
            (info.v, to, *pts.last().unwrap(), head_pin_used),
        ] {
            if pin_used || nodes[node].is_port_node {
                continue;
            }
            let coord = if side.lateral() { pt.1 } else { pt.0 };
            let pin_opt = if node == info.u {
                info.tail_pin
            } else {
                info.head_pin
            };
            let half = pin_opt
                .map(|pi| pin_footprint(&pins[pi], &nodes).1 / 2.0 + 4.0)
                .unwrap_or(8.0)
                .max(8.0);
            used_contacts
                .entry((node, side.index()))
                .or_default()
                .push((coord - half, coord + half));
        }
        routes[ei] = Some(pts);
        routed_edges.push(ei);
    }

    // Mid-edge branch taps: deferred until parent routes are known, then the
    // tap edge is rerouted to a point along the parent wire.
    let mut tap_results: Vec<(usize, usize, f64, Pt)> = Vec::new();
    let mut deferred_taps: Vec<(usize, usize, f64)> = tap_info
        .iter()
        .map(|(&ei, &(parent, frac))| (ei, parent, frac))
        .collect();
    deferred_taps.sort_by_key(|&(ei, ..)| ei);
    for (ei, parent, frac) in deferred_taps {
        let Some(info) = edge_infos[ei].clone() else {
            continue;
        };
        let Some(parent_pts) = routes.get(parent).cloned().flatten() else {
            continue;
        };
        if parent_pts.is_empty() {
            continue;
        }
        let target = route_point_at(&parent_pts, frac);
        let mut obstacles: Vec<Box2> = Vec::new();
        let mut sockets: Vec<Box2> = Vec::new();
        for local in 0..n {
            if container_flags[local]
                && (container_members[local].contains(&info.u)
                    || container_members[local].contains(&info.v)
                    || info.u == local
                    || info.v == local)
            {
                continue;
            }
            let nd = &nodes[local];
            if nd.is_port_node {
                match nd.port_marker {
                    Marker::Tab => obstacles.push(node_boxes[local]),
                    Marker::Square => sockets.push(node_boxes[local]),
                    _ => {}
                }
                continue;
            }
            if opts.paint_visibility && visibility.spacer(nd.global) {
                continue;
            }
            obstacles.push(node_boxes[local]);
        }
        let mut existing: Vec<Vec<Pt>> = Vec::new();
        for (j, r) in routes.iter().enumerate() {
            if j == parent || j == ei {
                continue;
            }
            if let Some(line) = r {
                existing.push(line.clone());
            }
        }
        let (from_side, start) = if let Some(pi) = info.tail_pin {
            (pins[pi].side, pins[pi].route_anchor)
        } else if let Some(side) = info.tail_forced_side {
            (side, attach(info.u, side, &node_boxes, &side_lists, &pins))
        } else {
            let side = face_of(
                info.u,
                info.v,
                info.head_pin,
                &node_boxes,
                &nodes,
                &pins,
                &node_pin,
                &cycle_centers,
            );
            (side, attach(info.u, side, &node_boxes, &side_lists, &pins))
        };
        let to_side = if (target.0 - start.0).abs() >= (target.1 - start.1).abs() {
            if target.0 >= start.0 {
                Side::Right
            } else {
                Side::Left
            }
        } else if target.1 >= start.1 {
            Side::Bottom
        } else {
            Side::Top
        };
        let pts = route(
            start, target, from_side, to_side, &obstacles, &sockets, &existing,
        );
        routes[ei] = Some(pts);
        routed_edges.push(ei);
        tap_results.push((ei, parent, frac, target));
    }

    // ---- label placement -------------------------------------------------
    let mut occupied: Vec<Box2> = Vec::new();
    for local in 0..n {
        if opts.paint_visibility && visibility.spacer(nodes[local].global) {
            continue;
        }
        occupied.push(node_boxes[local]);
    }
    let mut edge_segments: Vec<Vec<Box2>> = vec![Vec::new(); g.edges.len()];
    for ei in 0..g.edges.len() {
        if let Some(pts) = &routes[ei] {
            let r = 0.5;
            for seg in pts.windows(2) {
                let (a, b) = (seg[0], seg[1]);
                let bx = Box2 {
                    x: a.0.min(b.0) - r,
                    y: a.1.min(b.1) - r,
                    w: (a.0 - b.0).abs() + 2.0 * r,
                    h: (a.1 - b.1).abs() + 2.0 * r,
                };
                edge_segments[ei].push(bx);
            }
        }
    }
    let label_dims = |ei: usize, which: u8| -> Option<(f64, f64)> {
        if opts.paint_visibility && !talapaint::edge_label_visible(g, ei) {
            return None;
        }
        let rec = tables.edge_labels.get(ei)?;
        let lab = match which {
            0 => rec.label.as_ref(),
            1 => rec.xlabel.as_ref(),
            2 => rec.head.as_ref(),
            _ => rec.tail.as_ref(),
        }?;
        if lab.text.is_empty() || lab.dimen.0 <= 0.0 || lab.dimen.1 <= 0.0 {
            None
        } else {
            Some(lab.dimen)
        }
    };
    let place_one_label = |pts: &[Pt],
                           dims: (f64, f64),
                           fractions: &[f64],
                           occupied: &[Box2],
                           skip_segments: &[Box2]|
     -> Option<Pt> {
        let (w, h) = dims;
        let mut best: Option<(usize, f64, Pt)> = None;
        for i in 0..pts.len().saturating_sub(1) {
            let a = pts[i];
            let b = pts[i + 1];
            let length = (a.0 - b.0).abs() + (a.1 - b.1).abs();
            if length <= 0.0 {
                continue;
            }
            let horizontal = (a.1 - b.1).abs() <= 1e-9;
            let vertical = (a.0 - b.0).abs() <= 1e-9;
            if !horizontal && !vertical {
                continue;
            }
            let span = if horizontal { w } else { h };
            for &f in fractions {
                let room = length * f.min(1.0 - f) - span / 2.0;
                let fx = a.0 + (b.0 - a.0) * f;
                let fy = a.1 + (b.1 - a.1) * f;
                let sides: [(f64, f64); 2] = if horizontal {
                    [(fx, fy - (h / 2.0 + 6.0)), (fx, fy + (h / 2.0 + 6.0))]
                } else {
                    [(fx - (w / 2.0 + 6.0), fy), (fx + (w / 2.0 + 6.0), fy)]
                };
                for c in sides {
                    let area = Box2::new(c.0, c.1, w, h);
                    let hits = occupied.iter().filter(|o| o.overlaps(&area)).count()
                        + skip_segments.iter().filter(|o| o.overlaps(&area)).count();
                    let better = match &best {
                        None => true,
                        Some((bh, br, _)) => hits < *bh || (hits == *bh && room > *br),
                    };
                    if better {
                        best = Some((hits, room, c));
                    }
                }
            }
        }
        best.map(|(_, _, c)| c)
    };
    let n_edges = g.edges.len();
    let mut edge_label_pos: Vec<Option<Pt>> = vec![None; n_edges];
    let mut edge_label_set: Vec<bool> = vec![false; n_edges];
    let mut xlabel_pos: Vec<Option<Pt>> = vec![None; n_edges];
    let mut xlabel_set: Vec<bool> = vec![false; n_edges];
    let mut head_pos: Vec<Option<Pt>> = vec![None; n_edges];
    let mut head_set: Vec<bool> = vec![false; n_edges];
    let mut tail_pos: Vec<Option<Pt>> = vec![None; n_edges];
    let mut tail_set: Vec<bool> = vec![false; n_edges];
    for ei in 0..n_edges {
        let Some(pts) = routes[ei].clone() else {
            continue;
        };
        let info = edge_infos[ei].as_ref();
        let has_tail_port = info.is_some_and(|i| i.tail_pin.is_some());
        let has_head_port = info.is_some_and(|i| i.head_pin.is_some());
        let near_port = has_tail_port || has_head_port;
        let fracs: &[f64] = if has_head_port && !has_tail_port {
            &[0.75, 0.85, 0.6, 0.5, 0.33, 0.67, 0.15]
        } else if near_port {
            &[0.25, 0.15, 0.35, 0.5, 0.67, 0.85, 0.75]
        } else {
            &[0.5, 0.33, 0.67, 0.15, 0.85]
        };
        let other_segments: Vec<Box2> = (0..n_edges)
            .filter(|&j| j != ei)
            .flat_map(|j| edge_segments[j].iter().copied())
            .collect();
        if let Some(dims) = label_dims(ei, 0) {
            if let Some(center) = place_one_label(&pts, dims, fracs, &occupied, &other_segments) {
                edge_label_pos[ei] = Some(center);
                edge_label_set[ei] = true;
                occupied.push(Box2::new(center.0, center.1, dims.0 + 4.0, dims.1 + 4.0));
            }
        }
        if let Some(dims) = label_dims(ei, 1) {
            let f: &[f64] = &[0.5, 0.33, 0.67, 0.15, 0.85];
            if let Some(center) = place_one_label(&pts, dims, f, &occupied, &other_segments) {
                xlabel_pos[ei] = Some(center);
                xlabel_set[ei] = true;
                occupied.push(Box2::new(center.0, center.1, dims.0 + 4.0, dims.1 + 4.0));
            }
        }
        if let Some(dims) = label_dims(ei, 2) {
            let f: &[f64] = &[0.88, 0.8, 0.7];
            if let Some(center) = place_one_label(&pts, dims, f, &occupied, &other_segments) {
                head_pos[ei] = Some(center);
                head_set[ei] = true;
                occupied.push(Box2::new(center.0, center.1, dims.0 + 4.0, dims.1 + 4.0));
            }
        }
        if let Some(dims) = label_dims(ei, 3) {
            let f: &[f64] = &[0.12, 0.2, 0.3];
            if let Some(center) = place_one_label(&pts, dims, f, &occupied, &other_segments) {
                tail_pos[ei] = Some(center);
                tail_set[ei] = true;
                occupied.push(Box2::new(center.0, center.1, dims.0 + 4.0, dims.1 + 4.0));
            }
        }
    }

    // ---- convert to graphviz coordinates and publish ---------------------
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for b in &node_boxes {
        min_x = min_x.min(b.x);
        max_x = max_x.max(b.right());
        min_y = min_y.min(b.y);
        max_y = max_y.max(b.bottom());
    }
    if !min_x.is_finite() {
        min_x = 0.0;
        max_x = 0.0;
        min_y = 0.0;
        max_y = 0.0;
    }
    let shift_x = (min_x + max_x) / 2.0;
    let shift_y = (min_y + max_y) / 2.0;
    let to_gv = |p: Pt| -> Pt { (p.0 - shift_x, shift_y - p.1) };
    for local in 0..n {
        let c = node_boxes[local].center();
        let p = to_gv(c);
        pos_by_id[local][0] = p.0 / pt;
        pos_by_id[local][1] = p.1 / pt;
    }
    let mut splines: Vec<Option<Spline>> = vec![None; n_edges];
    for ei in 0..n_edges {
        let Some(pts) = &routes[ei] else { continue };
        let gv_pts: Vec<Pt> = pts.iter().map(|&p| to_gv(p)).collect();
        if gv_pts.is_empty() {
            continue;
        }
        let mut lo = (f64::MAX, f64::MAX);
        let mut hi = (f64::MIN, f64::MIN);
        for &p in &gv_pts {
            lo = (lo.0.min(p.0), lo.1.min(p.1));
            hi = (hi.0.max(p.0), hi.1.max(p.1));
        }
        let mut cubic: Vec<Pt> = vec![gv_pts[0]];
        for seg in gv_pts.windows(2) {
            let (a, b) = (seg[0], seg[1]);
            cubic.push((a.0 + (b.0 - a.0) / 3.0, a.1 + (b.1 - a.1) / 3.0));
            cubic.push((a.0 + 2.0 * (b.0 - a.0) / 3.0, a.1 + 2.0 * (b.1 - a.1) / 3.0));
            cubic.push(b);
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
    }
    let map_pos = |p: Option<Pt>| p.map(|p| to_gv(p));
    let edge_label_pos: Vec<Option<Pt>> = edge_label_pos.into_iter().map(map_pos).collect();
    let xlabel_pos: Vec<Option<Pt>> = xlabel_pos.into_iter().map(map_pos).collect();
    let head_pos: Vec<Option<Pt>> = head_pos.into_iter().map(map_pos).collect();
    let tail_pos: Vec<Option<Pt>> = tail_pos.into_iter().map(map_pos).collect();
    for host in 0..n {
        if let Some(b) = container_boxes_vec[host] {
            let a = to_gv((b.x, b.y));
            let c = to_gv((b.right(), b.bottom()));
            let x0 = a.0.min(c.0);
            let x1 = a.0.max(c.0);
            let y0 = a.1.min(c.1);
            let y1 = a.1.max(c.1);
            let inset = frame_title_insets[host];
            let mut attrs: Vec<(&'static str, String)> = vec![
                ("ports-container-x0", format!("{x0}")),
                ("ports-container-y0", format!("{y0}")),
                ("ports-container-x1", format!("{x1}")),
                ("ports-container-y1", format!("{y1}")),
                (
                    "ports-container-members",
                    container_members[host].len().to_string(),
                ),
                ("ports-host-width", format!("{}", b.w)),
                ("ports-host-height", format!("{}", b.h)),
                ("ports-host-expanded", "true".to_string()),
            ];
            if opts.paint_visibility && !talapaint::frame_visible_node(g, nodes[host].global) {
                attrs.push(("ports-frame-paint-hidden", "true".to_string()));
            }
            if inset > 0.0 {
                attrs.push(("ports-frame-title-inset", format!("{inset}")));
                attrs.push(("ports-frame-title-x0", format!("{x0}")));
                attrs.push(("ports-frame-title-x1", format!("{x1}")));
                attrs.push(("ports-frame-title-y0", format!("{}", y1 - inset)));
                attrs.push(("ports-frame-title-y1", format!("{y1}")));
            }
            pending_node_attrs.push((nodes[host].global, attrs));
        }
    }
    for (ei, parent, frac, target) in &tap_results {
        let gv = to_gv(*target);
        if let Some(edge) = g.edges.get_mut(*ei) {
            edge.attrs.set("ports-tap-parent", &parent.to_string());
            edge.attrs.set("ports-tap-fraction", &format!("{frac}"));
            edge.attrs.set("ports-tap-x", &format!("{}", gv.0));
            edge.attrs.set("ports-tap-y", &format!("{}", gv.1));
        }
    }
    for &ei in &direct_wire_edges {
        if let Some(edge) = g.edges.get_mut(ei) {
            edge.attrs.set("ports-direct-wire", "true");
        }
    }
    for &ei in &hidden_edges {
        if let Some(edge) = g.edges.get_mut(ei) {
            edge.attrs.set("ports-paint-hidden", "true");
        }
    }
    for &ei in &hidden_labels {
        if let Some(edge) = g.edges.get_mut(ei) {
            edge.attrs.set("ports-paint-label-hidden", "true");
        }
    }
    let n_nodes_all = g.iter_nodes().count();
    for (global, attrs) in pending_node_attrs {
        if global < n_nodes_all {
            let node = g.node_mut(global);
            for (name, val) in attrs {
                node.attrs.set(name, &val);
            }
        }
    }
    crate::layout::supply_routes(SuppliedRoutes {
        splines,
        edge_label_pos,
        edge_label_set,
        edge_xlabel_pos: Some(xlabel_pos),
        edge_xlabel_set: Some(xlabel_set),
        head_label_pos: Some(head_pos),
        head_label_set: Some(head_set),
        tail_label_pos: Some(tail_pos),
        tail_label_set: Some(tail_set),
        clusters: None,
        ..crate::layout::SuppliedRoutes::default()
    });
    Ok(())
}
