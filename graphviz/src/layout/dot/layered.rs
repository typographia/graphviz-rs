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
use crate::cgraph::model::{Bezier, Graph, Spline};
use crate::layout::LayoutFailure;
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
            Side::Ne => (0.7, 0.7),
            Side::E => (1.0, 0.0),
            Side::Se => (0.7, -0.7),
            Side::S => (0.0, -1.0),
            Side::Sw => (-0.7, -0.7),
            Side::W => (-1.0, 0.0),
            Side::Nw => (-0.7, 0.7),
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
                    g.node(id).name
                )));
            }
            if ports.iter().any(|p| p.name == name) {
                return Err(fail(format!(
                    "layered: node '{}' declares port '{name}' twice",
                    g.node(id).name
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
                                g.node(id).name
                            )));
                        }
                    }
                } else {
                    return Err(fail(format!(
                        "layered: node '{}' port '{name}' has invalid part '{part}'",
                        g.node(id).name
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
                        g.node(id).name,
                        p.name
                    )));
                }
                PortMode::FixedPos if p.fixed.is_none() => {
                    return Err(fail(format!(
                        "layered fixed_pos: node '{}' port '{}' needs a fixed x,y position",
                        g.node(id).name,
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
                g.node(e.tail).name,
                g.node(e.head).name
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

fn box_of(g: &Graph, id: usize) -> ((f64, f64), (f64, f64)) {
    if let Some(ng) = g.layout.node_geom.get(id).and_then(|x| x.as_ref()) {
        return ng.bb;
    }
    let p = g.layout.pos.get(id).and_then(|p| *p).unwrap_or((0.0, 0.0));
    let (w, h) = (54.0, 36.0);
    (
        (p.0 - w / 2.0, p.1 - h / 2.0),
        (p.0 + w / 2.0, p.1 + h / 2.0),
    )
}

fn resolve(
    g: &Graph,
    nodes: &[NodePorts],
    node: usize,
    raw: &str,
) -> Result<Anchor, LayoutFailure> {
    let end = parse_end(raw)?;
    let bb = box_of(g, node);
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

fn assign_anchors(g: &Graph, nodes: &mut [NodePorts]) {
    for (id, np) in nodes.iter_mut().enumerate() {
        let bb = box_of(g, id);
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
fn ortho_route(s: Anchor, t: Anchor, same_node: bool) -> Vec<(f64, f64)> {
    let stub = 10.0;
    let sn = s.side.normal();
    let tn = t.side.normal();
    let s1 = (s.p.0 + sn.0 * stub, s.p.1 + sn.1 * stub);
    let e1 = (t.p.0 + tn.0 * stub, t.p.1 + tn.1 * stub);
    let mut pts = vec![s.p, s1];
    if same_node {
        let ox = if sn.0 != 0.0 { sn.0 * 20.0 } else { 20.0 };
        pts.push((s1.0 + ox, s1.1));
        pts.push((s1.0 + ox, e1.1));
        pts.push(e1);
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
    dedupe(pts)
}

fn set_endpoints(spl: &mut Spline, tail: &Anchor, head: &Anchor) {
    if let Some(b) = spl.list.first_mut()
        && b.list.len() >= 4
    {
        let d0 = (tail.p.0 - b.list[0].0, tail.p.1 - b.list[0].1);
        b.list[0] = tail.p;
        b.list[1] = (b.list[1].0 + d0.0, b.list[1].1 + d0.1);
    }
    if let Some(b) = spl.list.last_mut()
        && b.list.len() >= 4
    {
        let n = b.list.len();
        let d0 = (head.p.0 - b.list[n - 1].0, head.p.1 - b.list[n - 1].1);
        b.list[n - 1] = head.p;
        b.list[n - 2] = (b.list[n - 2].0 + d0.0, b.list[n - 2].1 + d0.1);
    }
}

fn spline_bb(spl: &Spline) -> ((f64, f64), (f64, f64)) {
    let mut lo = (f64::MAX, f64::MAX);
    let mut hi = (f64::MIN, f64::MIN);
    for b in &spl.list {
        for &(x, y) in &b.list {
            lo = (lo.0.min(x), lo.1.min(y));
            hi = (hi.0.max(x), hi.1.max(y));
        }
    }
    (lo, hi)
}

pub(crate) fn apply(
    g: &mut Graph,
    mode: PortMode,
    routing: Routing,
    ends: &[(String, String)],
) -> Result<(), LayoutFailure> {
    let mut nodes = parse_ports(g)?;
    validate(g, &nodes, mode, ends)?;
    assign_anchors(g, &mut nodes);
    let n_edges = g.edges.len();
    let mut resolved: Vec<((f64, f64), Side, (f64, f64), Side, bool)> = Vec::with_capacity(n_edges);
    for (ei, e) in g.edges.iter().enumerate() {
        let tp = ends.get(ei).map(|x| x.0.as_str()).unwrap_or("");
        let hp = ends.get(ei).map(|x| x.1.as_str()).unwrap_or("");
        let tb = box_of(g, e.tail);
        let hb = box_of(g, e.head);
        let tail = if tp.is_empty() {
            let side = facing_side(tb, hb);
            Anchor {
                p: side_point(tb, side, 0.5),
                side,
            }
        } else {
            resolve(g, &nodes, e.tail, tp)?
        };
        let head = if hp.is_empty() {
            let side = facing_side(hb, tb);
            Anchor {
                p: side_point(hb, side, 0.5),
                side,
            }
        } else {
            resolve(g, &nodes, e.head, hp)?
        };
        resolved.push((tail.p, tail.side, head.p, head.side, e.tail == e.head));
    }
    for (ei, &(tp, ts, hp, hs, same)) in resolved.iter().enumerate() {
        if ei >= g.layout.splines.len() {
            break;
        }
        let tail = Anchor { p: tp, side: ts };
        let head = Anchor { p: hp, side: hs };
        if routing == Routing::Orthogonal {
            let pts = ortho_route(tail, head, same);
            let list = cubic(&pts);
            let mut spl = Spline {
                list: vec![Bezier {
                    list,
                    sflag: 0,
                    eflag: 0,
                    sp: (0.0, 0.0),
                    ep: (0.0, 0.0),
                }],
                bb: ((0.0, 0.0), (0.0, 0.0)),
            };
            if let Some(old) = &g.layout.splines[ei]
                && let Some(b) = old.list.first()
            {
                spl.list[0].sflag = b.sflag;
                spl.list[0].eflag = b.eflag;
                spl.list[0].sp = b.sp;
                spl.list[0].ep = b.ep;
            }
            spl.bb = spline_bb(&spl);
            g.layout.splines[ei] = Some(spl);
        } else if let Some(spl) = g.layout.splines[ei].as_mut() {
            let untouched = mode == PortMode::Free
                && ends
                    .get(ei)
                    .is_none_or(|(t, h)| t.is_empty() && h.is_empty());
            if !untouched {
                set_endpoints(spl, &tail, &head);
                spl.bb = spline_bb(spl);
            }
        }
    }
    let mut bb = g.layout.bb;
    for spl in g.layout.splines.iter().flatten() {
        bb.0.0 = bb.0.0.min(spl.bb.0.0);
        bb.0.1 = bb.0.1.min(spl.bb.0.1);
        bb.1.0 = bb.1.0.max(spl.bb.1.0);
        bb.1.1 = bb.1.1.max(spl.bb.1.1);
    }
    g.layout.bb = bb;
    Ok(())
}
