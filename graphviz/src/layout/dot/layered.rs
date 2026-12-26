//! Layered engine post-layout: port constraints and orthogonal routing.
//!
//! The 'layered' engine runs the dot pipeline (layout, routing, labels) and
//! then rewrites the published geometry according to its options:
//!
//! - port_constraints: free | fixed_side | fixed_order | fixed_pos.
//!   Nodes may declare ordered ports with ports="name:side" or
//!   "name:side:x,y" (x,y normalised 0..1 from the node box bottom-left).
//!   Edges attach via tailport/headport.  fixed_side accepts compass sides
//!   or declared ports; fixed_order requires every endpoint to name a
//!   declared port that has a side and spaces the ports on each side in
//!   declaration order; fixed_pos requires explicit coordinates on every
//!   port.  Spline endpoints move to the resolved anchor points.
//! - edge_routing: spline keeps dot splines (with port endpoints applied)
//!   or orthogonal rewrites each edge into an axis-aligned channel route.
use crate::cgraph::model::{Bezier, Graph};
use crate::layout::LayoutFailure;
use crate::layout::dot::state::{DOT_ROOT, DotState, Splines};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PortMode {
    Free,
    FixedSide,
    FixedOrder,
    FixedPos,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Routing {
    Spline,
    Orthogonal,
}
impl PortMode {
    pub(crate) fn parse(s: &str) -> Option<PortMode> {
        Some(match s {
            "free" => PortMode::Free,
            "fixed_side" => PortMode::FixedSide,
            "fixed_order" => PortMode::FixedOrder,
            "fixed_pos" => PortMode::FixedPos,
            _ => return None,
        })
    }
}
impl Routing {
    pub(crate) fn parse(s: &str) -> Option<Routing> {
        Some(match s {
            "spline" => Routing::Spline,
            "orthogonal" => Routing::Orthogonal,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    N,
    Ne,
    E,
    Se,
    S,
    Sw,
    W,
    Nw,
}
impl Side {
    fn parse(s: &str) -> Option<Side> {
        Some(match s.to_ascii_lowercase().as_str() {
            "n" => Side::N,
            "ne" => Side::Ne,
            "e" => Side::E,
            "se" => Side::Se,
            "s" => Side::S,
            "sw" => Side::Sw,
            "w" => Side::W,
            "nw" => Side::Nw,
            _ => return None,
        })
    }
    fn normal(self) -> (f64, f64) {
        match self {
            Side::N => (0.0, 1.0),
            // Corner sides leave horizontally so every stub stays
            // axis-aligned (orthogonal routes need that).
            Side::Ne => (1.0, 0.0),
            Side::E => (1.0, 0.0),
            Side::Se => (1.0, 0.0),
            Side::S => (0.0, -1.0),
            Side::Sw => (-1.0, 0.0),
            Side::W => (-1.0, 0.0),
            Side::Nw => (-1.0, 0.0),
        }
    }
    fn is_corner(self) -> bool {
        matches!(self, Side::Ne | Side::Se | Side::Sw | Side::Nw)
    }
}

#[derive(Clone)]
struct PortDef {
    name: String,
    side: Option<Side>,
    fixed: Option<(f64, f64)>,
    anchor: (f64, f64),
}
struct NodePorts {
    ports: Vec<PortDef>,
}
#[derive(Clone, Copy)]
struct Anchor {
    p: (f64, f64),
    side: Side,
}

fn mode_name(mode: PortMode) -> &'static str {
    match mode {
        PortMode::Free => "free",
        PortMode::FixedSide => "fixed_side",
        PortMode::FixedOrder => "fixed_order",
        PortMode::FixedPos => "fixed_pos",
    }
}

fn fail(msg: String) -> LayoutFailure {
    LayoutFailure::Aborted {
        message: msg.into(),
        anchor: "layout/layered",
    }
}

fn parse_ports(g: &Graph) -> Result<Vec<NodePorts>, LayoutFailure> {
    let n = g.iter_nodes().count();
    let mut out = Vec::with_capacity(n);
    for id in 0..n {
        let mut ports: Vec<PortDef> = Vec::new();
        let raw = g.node_attr(id, "ports").unwrap_or("");
        for item in raw.split(|c: char| c.is_whitespace() || c == ';') {
            if item.is_empty() {
                continue;
            }
            let parts: Vec<&str> = item.split(':').collect();
            let name = parts[0].to_string();
            if name.is_empty() {
                return Err(fail(format!(
                    "layered: node '{}' has an unnamed port in ports='{raw}'",
                    g.node_name(id)
                )));
            }
            if ports.iter().any(|p| p.name == name) {
                return Err(fail(format!(
                    "layered: node '{}' declares port '{name}' twice",
                    g.node_name(id)
                )));
            }
            let mut side = None;
            let mut fixed = None;
            for part in &parts[1..] {
                if let Some(s) = Side::parse(part) {
                    side = Some(s);
                } else if let Some((xs, ys)) = part.split_once(',') {
                    let px = crate::common::strconv::c_strtod(xs).map(|(v, _)| v);
                    let py = crate::common::strconv::c_strtod(ys).map(|(v, _)| v);
                    match (px, py) {
                        (Some(px), Some(py))
                            if (0.0..=1.0).contains(&px) && (0.0..=1.0).contains(&py) =>
                        {
                            fixed = Some((px, py));
                        }
                        _ => {
                            return Err(fail(format!(
                                "layered: node '{}' port '{name}' has invalid position '{part}' (expected x,y in 0..1)",
                                g.node_name(id)
                            )));
                        }
                    }
                } else {
                    return Err(fail(format!(
                        "layered: node '{}' port '{name}' has invalid part '{part}'",
                        g.node_name(id)
                    )));
                }
            }
            ports.push(PortDef {
                name,
                side,
                fixed,
                anchor: (0.0, 0.0),
            });
        }
        out.push(NodePorts { ports });
    }
    Ok(out)
}

struct EndSpec {
    name: Option<String>,
    side: Option<Side>,
}
fn parse_end(raw: &str) -> Result<EndSpec, LayoutFailure> {
    if raw.is_empty() {
        return Ok(EndSpec {
            name: None,
            side: None,
        });
    }
    let mut name = None;
    let mut side = None;
    for part in raw.split(':') {
        if part.is_empty() {
            continue;
        }
        if let Some(s) = Side::parse(part) {
            if side.is_some() {
                return Err(fail(format!("layered: invalid port '{raw}'")));
            }
            side = Some(s);
        } else {
            if name.is_some() {
                return Err(fail(format!("layered: invalid port '{raw}'")));
            }
            name = Some(part.to_string());
        }
    }
    Ok(EndSpec { name, side })
}

fn validate(
    g: &Graph,
    ports: &[NodePorts],
    mode: PortMode,
    ends: &[(String, String)],
) -> Result<(), LayoutFailure> {
    if mode == PortMode::Free {
        return Ok(());
    }
    for id in 0..ports.len() {
        for p in &ports[id].ports {
            match mode {
                PortMode::FixedOrder if p.side.is_none() => {
                    return Err(fail(format!(
                        "layered fixed_order: node '{}' port '{}' needs a side",
                        g.node_name(id),
                        p.name
                    )));
                }
                PortMode::FixedPos if p.fixed.is_none() => {
                    return Err(fail(format!(
                        "layered fixed_pos: node '{}' port '{}' needs a fixed x,y position",
                        g.node_name(id),
                        p.name
                    )));
                }
                _ => {}
            }
        }
    }
    for (ei, e) in g.edges.iter().enumerate() {
        for (attr, node) in [("tailport", e.tail), ("headport", e.head)] {
            let pair = ends.get(ei).map(|(a, b)| (a.as_str(), b.as_str()));
            let raw = match (attr, pair) {
                ("tailport", Some((t, _))) => t,
                ("headport", Some((_, h))) => h,
                _ => "",
            };
            let end = parse_end(raw)?;
            let who = format!(
                "edge {ei} ({} -> {})",
                g.node_name(e.tail),
                g.node_name(e.head)
            );
            let node_ports = &ports[node].ports;
            match &end.name {
                Some(name) => {
                    let Some(p) = node_ports.iter().find(|p| &p.name == name) else {
                        return Err(fail(format!(
                            "layered {}: {who} {attr} names undeclared port '{name}'",
                            mode_name(mode)
                        )));
                    };
                    if mode == PortMode::FixedOrder && p.side.is_none() && end.side.is_none() {
                        return Err(fail(format!(
                            "layered fixed_order: {who} port '{name}' has no side"
                        )));
                    }
                    if let (Some(decl), Some(used)) = (p.side, end.side)
                        && decl != used
                    {
                        return Err(fail(format!(
                            "layered: {who} {attr}='{raw}' side conflicts with declared side of port '{name}'"
                        )));
                    }
                }
                None => {
                    if raw.is_empty() && mode != PortMode::FixedSide {
                        continue;
                    }
                    if end.side.is_none() {
                        return Err(fail(format!(
                            "layered {}: {who} needs a {attr} (port name or compass side)",
                            mode_name(mode)
                        )));
                    }
                    if mode != PortMode::FixedSide {
                        return Err(fail(format!(
                            "layered {}: {who} {attr}='{raw}' must name a declared port",
                            mode_name(mode)
                        )));
                    }
                }
            }
        }
    }
    Ok(())
}

fn side_point(bb: ((f64, f64), (f64, f64)), side: Side, frac: f64) -> (f64, f64) {
    let ((x0, y0), (x1, y1)) = bb;
    let w = x1 - x0;
    let h = y1 - y0;
    match side {
        Side::N => (x0 + frac * w, y1),
        Side::S => (x0 + frac * w, y0),
        Side::E => (x1, y0 + frac * h),
        Side::W => (x0, y0 + frac * h),
        Side::Ne => (x1, y1),
        Side::Se => (x1, y0),
        Side::Sw => (x0, y0),
        Side::Nw => (x0, y1),
    }
}

fn box_of(st: &DotState, id: usize) -> ((f64, f64), (f64, f64)) {
    let n = &st.node[id];
    (
        (n.coord.0 - n.lw, n.coord.1 - n.ht / 2.0),
        (n.coord.0 + n.rw, n.coord.1 + n.ht / 2.0),
    )
}

fn resolve(
    nodes: &[NodePorts],
    boxes: &[((f64, f64), (f64, f64))],
    node: usize,
    raw: &str,
) -> Result<Anchor, LayoutFailure> {
    let end = parse_end(raw)?;
    let bb = boxes[node];
    if let Some(name) = &end.name {
        let p = nodes[node]
            .ports
            .iter()
            .find(|p| &p.name == name)
            .ok_or_else(|| fail(format!("layered: undeclared port '{name}'")))?;
        let side = end
            .side
            .or(p.side)
            .ok_or_else(|| fail(format!("layered: port '{name}' has no side")))?;
        return Ok(Anchor { p: p.anchor, side });
    }
    if let Some(side) = end.side {
        return Ok(Anchor {
            p: side_point(bb, side, 0.5),
            side,
        });
    }
    Err(fail("layered: edge endpoint without port".to_string()))
}

fn facing_side(from: ((f64, f64), (f64, f64)), to: ((f64, f64), (f64, f64))) -> Side {
    let c0 = ((from.0.0 + from.1.0) / 2.0, (from.0.1 + from.1.1) / 2.0);
    let c1 = ((to.0.0 + to.1.0) / 2.0, (to.0.1 + to.1.1) / 2.0);
    let (dx, dy) = (c1.0 - c0.0, c1.1 - c0.1);
    if dx.abs() >= dy.abs() {
        if dx >= 0.0 { Side::E } else { Side::W }
    } else if dy >= 0.0 {
        Side::N
    } else {
        Side::S
    }
}

fn assign_anchors(nodes: &mut [NodePorts], boxes: &[((f64, f64), (f64, f64))]) {
    for (id, np) in nodes.iter_mut().enumerate() {
        let bb = boxes[id];
        for p in np.ports.iter_mut() {
            if let Some((px, py)) = p.fixed {
                let ((x0, y0), (x1, y1)) = bb;
                p.anchor = (x0 + px * (x1 - x0), y0 + py * (y1 - y0));
            }
        }
        let mut by_side: HashMap<u8, Vec<usize>> = HashMap::new();
        for (i, p) in np.ports.iter().enumerate() {
            if p.fixed.is_none()
                && let Some(s) = p.side
            {
                by_side.entry(s as u8).or_default().push(i);
            }
        }
        for list in by_side.into_values() {
            let side = np.ports[list[0]].side.unwrap_or(Side::E);
            let k = list.len();
            for (slot, &i) in list.iter().enumerate() {
                if side.is_corner() {
                    np.ports[i].anchor = side_point(bb, side, 0.5);
                } else {
                    let frac = (slot + 1) as f64 / (k + 1) as f64;
                    np.ports[i].anchor = side_point(bb, side, frac);
                }
            }
        }
    }
}

fn cubic(pts: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut out = Vec::with_capacity(1 + 3 * pts.len().saturating_sub(1));
    if pts.is_empty() {
        return out;
    }
    out.push(pts[0]);
    for seg in pts.windows(2) {
        let (a, b) = (seg[0], seg[1]);
        out.push((a.0 + (b.0 - a.0) / 3.0, a.1 + (b.1 - a.1) / 3.0));
        out.push((a.0 + 2.0 * (b.0 - a.0) / 3.0, a.1 + 2.0 * (b.1 - a.1) / 3.0));
        out.push(b);
    }
    out
}
fn dedupe(mut pts: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = Vec::with_capacity(pts.len());
    for p in pts.drain(..) {
        if out
            .last()
            .is_none_or(|l| (l.0 - p.0).abs() > 1e-9 || (l.1 - p.1).abs() > 1e-9)
        {
            out.push(p);
        }
    }
    out
}
const OBSTACLE_MARGIN: f64 = 6.0;

fn simplify(mut pts: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    pts = dedupe(pts);
    let mut out: Vec<(f64, f64)> = Vec::with_capacity(pts.len());
    for p in pts {
        while out.len() >= 2 {
            let a = out[out.len() - 2];
            let b = out[out.len() - 1];
            let collinear = ((a.0 - b.0).abs() < 1e-9 && (b.0 - p.0).abs() < 1e-9)
                || ((a.1 - b.1).abs() < 1e-9 && (b.1 - p.1).abs() < 1e-9);
            if collinear {
                out.pop();
            } else {
                break;
            }
        }
        out.push(p);
    }
    out
}

fn point_blocked(p: (f64, f64), boxes: &[((f64, f64), (f64, f64))]) -> bool {
    let m = OBSTACLE_MARGIN;
    boxes.iter().any(|&((x0, y0), (x1, y1))| {
        p.0 > x0 - m + 1e-9 && p.0 < x1 + m - 1e-9 && p.1 > y0 - m + 1e-9 && p.1 < y1 + m - 1e-9
    })
}

fn side_index(p: (f64, f64), bb: ((f64, f64), (f64, f64))) -> usize {
    let ((x0, y0), (x1, y1)) = bb;
    if (p.1 - y1).abs() < 1e-6 && p.0 < x1 - 1e-6 {
        0
    } else if (p.0 - x1).abs() < 1e-6 && p.1 > y0 + 1e-6 {
        1
    } else if (p.1 - y0).abs() < 1e-6 && p.0 > x0 + 1e-6 {
        2
    } else if (p.0 - x0).abs() < 1e-6 && p.1 < y1 - 1e-6 {
        3
    } else if (p.1 - y1).abs() < 1e-6 {
        0
    } else if (p.0 - x1).abs() < 1e-6 {
        1
    } else if (p.1 - y0).abs() < 1e-6 {
        2
    } else {
        3
    }
}

fn corner_of(bb: ((f64, f64), (f64, f64)), idx: usize) -> (f64, f64) {
    let ((x0, y0), (x1, y1)) = bb;
    match idx % 4 {
        0 => (x1, y1),
        1 => (x1, y0),
        2 => (x0, y0),
        _ => (x0, y1),
    }
}

/// Clockwise boundary path along the node box between two boundary points.
fn boundary_path(a: (f64, f64), b: (f64, f64), bb: ((f64, f64), (f64, f64))) -> Vec<(f64, f64)> {
    let sa = side_index(a, bb);
    let sb = side_index(b, bb);
    if sa == sb {
        return vec![a, b];
    }
    let mut pts = vec![a, corner_of(bb, sa)];
    let mut cur = (sa + 1) % 4;
    while cur != sb {
        pts.push(corner_of(bb, cur));
        cur = (cur + 1) % 4;
    }
    pts.push(b);
    simplify(pts)
}

fn loop_from(
    anchor: (f64, f64),
    side: Side,
    own: ((f64, f64), (f64, f64)),
    boxes: &[((f64, f64), (f64, f64))],
) -> Option<Vec<(f64, f64)>> {
    let stub = 10.0;
    let n = side.normal();
    let perp = (-n.1, n.0);
    let half = if perp.0 == 0.0 {
        (own.1.0 - own.0.0) / 2.0
    } else {
        (own.1.1 - own.0.1) / 2.0
    };
    let delta = 12.0f64.min(half - 2.0);
    if delta <= 0.0 {
        return None;
    }
    let s1 = (anchor.0 + n.0 * stub, anchor.1 + n.1 * stub);
    if point_blocked(s1, boxes) {
        return None;
    }
    for sign in [1.0f64, -1.0] {
        let q0 = (
            anchor.0 + perp.0 * sign * delta,
            anchor.1 + perp.1 * sign * delta,
        );
        let q1 = (q0.0 + n.0 * stub, q0.1 + n.1 * stub);
        if point_blocked(q1, boxes) {
            continue;
        }
        if let Some(mid) = ortho_bfs(s1, q1, boxes) {
            let mut pts = vec![anchor, s1];
            pts.extend(mid.into_iter().skip(1));
            pts.push(q0);
            pts.push(anchor);
            return Some(simplify(pts));
        }
    }
    None
}

/// Breadth-first search over the Hanan grid of inflated node boxes: the
/// shortest orthogonal path from s1 to e1 that never enters any obstacle
/// interior.  Deterministic neighbour order and first-found parents.
fn ortho_bfs(
    s1: (f64, f64),
    e1: (f64, f64),
    boxes: &[((f64, f64), (f64, f64))],
) -> Option<Vec<(f64, f64)>> {
    if point_blocked(s1, boxes) || point_blocked(e1, boxes) {
        return None;
    }
    let m = OBSTACLE_MARGIN;
    let obstacles: Vec<((f64, f64), (f64, f64))> = boxes
        .iter()
        .map(|&((x0, y0), (x1, y1))| ((x0 - m, y0 - m), (x1 + m, y1 + m)))
        .collect();
    let inside = |p: (f64, f64)| -> bool {
        obstacles.iter().any(|&((x0, y0), (x1, y1))| {
            p.0 > x0 + 1e-9 && p.0 < x1 - 1e-9 && p.1 > y0 + 1e-9 && p.1 < y1 - 1e-9
        })
    };
    let mut xs: Vec<f64> = vec![s1.0, e1.0];
    let mut ys: Vec<f64> = vec![s1.1, e1.1];
    for &((x0, y0), (x1, y1)) in &obstacles {
        xs.push(x0);
        xs.push(x1);
        ys.push(y0);
        ys.push(y1);
    }
    xs.sort_by(|a, b| a.total_cmp(b));
    ys.sort_by(|a, b| a.total_cmp(b));
    xs.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    ys.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    let nx = xs.len();
    let ny = ys.len();
    let find = |v: &[f64], t: f64| -> Option<usize> { v.iter().position(|x| (x - t).abs() < 1e-7) };
    let (sx, sy) = (find(&xs, s1.0)?, find(&ys, s1.1)?);
    let (ex, ey) = (find(&xs, e1.0)?, find(&ys, e1.1)?);
    let idx = |ix: usize, iy: usize| iy * nx + ix;
    let mut prev: Vec<Option<usize>> = vec![None; nx * ny];
    let mut seen = vec![false; nx * ny];
    let mut queue: std::collections::VecDeque<usize> = std::collections::VecDeque::new();
    let start = idx(sx, sy);
    let goal = idx(ex, ey);
    seen[start] = true;
    queue.push_back(start);
    // Deterministic order: east, north, west, south.
    let dirs: [(isize, isize); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];
    while let Some(cur) = queue.pop_front() {
        if cur == goal {
            break;
        }
        let cx = (cur % nx) as isize;
        let cy = (cur / nx) as isize;
        for &(dx, dy) in &dirs {
            let (tx, ty) = (cx + dx, cy + dy);
            if tx < 0 || ty < 0 || tx >= nx as isize || ty >= ny as isize {
                continue;
            }
            let (tx, ty) = (tx as usize, ty as usize);
            let t = idx(tx, ty);
            if seen[t] {
                continue;
            }
            // The open segment must not cross an obstacle interior: sample
            // its midpoint (adjacent grid coordinates share no box edge).
            let mid = (
                (xs[tx] + xs[cx as usize]) / 2.0,
                (ys[ty] + ys[cy as usize]) / 2.0,
            );
            if inside(mid) || (t != goal && inside((xs[tx], ys[ty]))) {
                continue;
            }
            seen[t] = true;
            prev[t] = Some(cur);
            queue.push_back(t);
        }
    }
    if !seen[goal] {
        return None;
    }
    let mut path = Vec::new();
    let mut cur = goal;
    loop {
        path.push((xs[cur % nx], ys[cur / nx]));
        if cur == start {
            break;
        }
        cur = prev[cur]?;
    }
    path.reverse();
    Some(simplify(path))
}

fn ortho_route(
    s: Anchor,
    t: Anchor,
    same_node: bool,
    tail_id: usize,
    boxes: &[((f64, f64), (f64, f64))],
) -> Vec<(f64, f64)> {
    let stub = 10.0;
    let sn = s.side.normal();
    let tn = t.side.normal();
    let s1 = (s.p.0 + sn.0 * stub, s.p.1 + sn.1 * stub);
    let e1 = (t.p.0 + tn.0 * stub, t.p.1 + tn.1 * stub);
    let mut pts = vec![s.p, s1];
    if same_node {
        let own = boxes[tail_id];
        // Try the port side first, then other sides; a blocked side (tight
        // rank gap or adjacent node) is reached along the node box boundary
        // and the loop is drawn on a free side.
        if let Some(lp) = loop_from(s.p, s.side, own, boxes) {
            return lp;
        }
        for cand in [Side::E, Side::W, Side::N, Side::S] {
            if cand == s.side {
                continue;
            }
            let a2 = side_point(own, cand, 0.5);
            if let Some(lp) = loop_from(a2, cand, own, boxes) {
                let conn = boundary_path(s.p, a2, own);
                let mut path = conn.clone();
                path.extend(lp.iter().skip(1));
                path.extend(conn.iter().rev().skip(1));
                return simplify(path);
            }
        }
        // Fallback rectangle loop when no side has a free BFS loop.
        let (px, py) = (-sn.1, sn.0);
        let p1 = (s1.0 + sn.0 * 20.0, s1.1 + sn.1 * 20.0);
        let p2 = (p1.0 + px * 20.0, p1.1 + py * 20.0);
        let p3 = (s1.0 + px * 20.0, s1.1 + py * 20.0);
        pts.push(p1);
        pts.push(p2);
        pts.push(p3);
        pts.push(e1);
    } else if let Some(mid) = ortho_bfs(s1, e1, boxes) {
        // Breadth-first obstacle-avoiding path on the Hanan grid.
        pts.extend(mid.into_iter().skip(1));
    } else if (s1.0 - e1.0).abs() < 1e-9 || (s1.1 - e1.1).abs() < 1e-9 {
        pts.push(e1);
    } else if sn.1.abs() > sn.0.abs() {
        let ym = (s1.1 + e1.1) / 2.0;
        pts.push((s1.0, ym));
        pts.push((e1.0, ym));
        pts.push(e1);
    } else {
        let xm = (s1.0 + e1.0) / 2.0;
        pts.push((xm, s1.1));
        pts.push((xm, e1.1));
        pts.push(e1);
    }
    pts.push(t.p);
    simplify(pts)
}

fn set_endpoints(beziers: &mut [Bezier], tail: &Anchor, head: &Anchor) {
    if let Some(b) = beziers.first_mut()
        && b.list.len() >= 4
    {
        let d0 = (tail.p.0 - b.list[0].0, tail.p.1 - b.list[0].1);
        b.list[0] = tail.p;
        b.list[1] = (b.list[1].0 + d0.0, b.list[1].1 + d0.1);
    }
    if let Some(b) = beziers.last_mut()
        && b.list.len() >= 4
    {
        let n = b.list.len();
        let d0 = (head.p.0 - b.list[n - 1].0, head.p.1 - b.list[n - 1].1);
        b.list[n - 1] = head.p;
        b.list[n - 2] = (b.list[n - 2].0 + d0.0, b.list[n - 2].1 + d0.1);
    }
}

fn spline_bb(beziers: &[Bezier]) -> ((f64, f64), (f64, f64)) {
    let mut lo = (f64::MAX, f64::MAX);
    let mut hi = (f64::MIN, f64::MIN);
    for b in beziers {
        for &(x, y) in &b.list {
            lo = (lo.0.min(x), lo.1.min(y));
            hi = (hi.0.max(x), hi.1.max(y));
        }
    }
    (lo, hi)
}

pub(crate) fn apply(
    g: &Graph,
    st: &mut DotState,
    mode: PortMode,
    routing: Routing,
    ends: &[(String, String)],
) -> Result<(), LayoutFailure> {
    let mut nodes = parse_ports(g)?;
    validate(g, &nodes, mode, ends)?;
    let n_edges = g.edges.len();
    let boxes: Vec<((f64, f64), (f64, f64))> = (0..g.iter_nodes().count())
        .map(|id| box_of(st, id))
        .collect();
    assign_anchors(&mut nodes, &boxes);
    let mut resolved: Vec<((f64, f64), Side, (f64, f64), Side, bool, usize)> =
        Vec::with_capacity(n_edges);
    for (ei, e) in g.edges.iter().enumerate() {
        let tp = ends.get(ei).map(|x| x.0.as_str()).unwrap_or("");
        let hp = ends.get(ei).map(|x| x.1.as_str()).unwrap_or("");
        let tb = boxes[e.tail];
        let hb = boxes[e.head];
        let tail = if tp.is_empty() {
            let side = facing_side(tb, hb);
            Anchor {
                p: side_point(tb, side, 0.5),
                side,
            }
        } else {
            resolve(&nodes, &boxes, e.tail, tp)?
        };
        let head = if hp.is_empty() {
            let side = facing_side(hb, tb);
            Anchor {
                p: side_point(hb, side, 0.5),
                side,
            }
        } else {
            resolve(&nodes, &boxes, e.head, hp)?
        };
        resolved.push((
            tail.p,
            tail.side,
            head.p,
            head.side,
            e.tail == e.head,
            e.tail,
        ));
    }
    for (ei, &(tp, ts, hp, hs, same, tail_id)) in resolved.iter().enumerate() {
        if ei >= st.n_real_edges || ei >= st.edge.len() {
            break;
        }
        let tail = Anchor { p: tp, side: ts };
        let head = Anchor { p: hp, side: hs };
        if routing == Routing::Orthogonal {
            let pts = ortho_route(tail, head, same, tail_id, &boxes);
            let list = cubic(&pts);
            let mut spl = Splines {
                list: vec![Bezier {
                    list,
                    sflag: 0,
                    eflag: 0,
                    sp: (0.0, 0.0),
                    ep: (0.0, 0.0),
                }],
                bb: ((0.0, 0.0), (0.0, 0.0)),
            };
            if let Some(old) = &st.edge[ei].spl
                && let Some(b) = old.list.first()
            {
                spl.list[0].sflag = b.sflag;
                spl.list[0].eflag = b.eflag;
                spl.list[0].sp = b.sp;
                spl.list[0].ep = b.ep;
            }
            spl.bb = spline_bb(&spl.list);
            st.edge[ei].spl = Some(spl);
        } else if let Some(spl) = st.edge[ei].spl.as_mut() {
            let untouched = mode == PortMode::Free
                && ends
                    .get(ei)
                    .is_none_or(|(t, h)| t.is_empty() && h.is_empty());
            if !untouched {
                set_endpoints(&mut spl.list, &tail, &head);
                spl.bb = spline_bb(&spl.list);
            }
        }
    }
    let mut bb = st.graph(DOT_ROOT).bb;
    for edge in &st.edge[..st.n_real_edges.min(st.edge.len())] {
        if let Some(spl) = &edge.spl {
            bb.0.0 = bb.0.0.min(spl.bb.0.0);
            bb.0.1 = bb.0.1.min(spl.bb.0.1);
            bb.1.0 = bb.1.0.max(spl.bb.1.0);
            bb.1.1 = bb.1.1.max(spl.bb.1.1);
        }
    }
    st.graph_mut(DOT_ROOT).bb = bb;
    Ok(())
}
