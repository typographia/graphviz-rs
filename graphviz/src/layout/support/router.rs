//! Shared geometry for the neato-family edge routers (neato, osage, twopi).
use crate::cgraph::model::{Bezier, Graph, Spline};
use crate::common::shape::PolyInfo;
use crate::common::shape::Port;
use crate::common::spline::EndShape;
use crate::layout::neato::adjust::Expand;
use crate::layout::support::attrs::late_double_edge;
use crate::layout::support::pathplan::{self, PEdge, PPoly, RouteScratch};
type Pt = (f64, f64);

pub(crate) fn ellipse_tangent_slope(a: f64, b: f64, p: Pt) -> f64 {
    debug_assert!(
        p.0 != a,
        "cannot handle ellipse tangent slope in horizontal extreme point"
    );
    let sign_y = if p.1 >= 0.0 { 1.0 } else { -1.0 };
    let m = -sign_y * (b * p.0) / (a * (a * a - p.0 * p.0).sqrt());
    debug_assert!(m.is_finite(), "ellipse tangent slope is infinite");
    m
}

pub(crate) fn line_intersection(l0: (Pt, f64), l1: (Pt, f64)) -> Pt {
    let x = (l0.1 * l0.0.0 - l0.0.1 - l1.1 * l1.0.0 + l1.0.1) / (l0.1 - l1.1);
    let y = l0.0.1 + l0.1 * (x - l0.0.0);
    (x, y)
}

pub(crate) fn circumscribed_corner(a: f64, b: f64, i: usize, nsides: usize) -> Pt {
    let angle0 = 2.0 * std::f64::consts::PI * (i as f64 - 0.5) / nsides as f64;
    let angle1 = 2.0 * std::f64::consts::PI * (i as f64 + 0.5) / nsides as f64;
    let p0 = (a * angle0.cos(), b * angle0.sin());
    let p1 = (a * angle1.cos(), b * angle1.sin());
    let m0 = ellipse_tangent_slope(a, b, p0);
    let m1 = ellipse_tangent_slope(a, b, p1);
    line_intersection((p0, m0), (p1, m1))
}

/// Engine-neutral node obstacle description accepted by [`make_obstacle`].
pub(crate) struct ObstacleShape<'a> {
    pub coord: Pt,
    pub lw: f64,
    pub rw: f64,
    pub ht: f64,
    /// Outline box in points (width, height).
    pub outline: (f64, f64),
    pub epsf: bool,
    pub record: Option<((f64, f64), (f64, f64))>,
    pub poly: Option<&'a PolyInfo>,
    pub penwidth: f64,
}

/// Build the polygon obstacle for one node using the shared neato-family
/// formulas.  Engine adapters supply the already-resolved shape fields so the
/// only differences left are attribute/state lookup, not geometry.
pub(crate) fn make_obstacle(
    shape: &ObstacleShape<'_>,
    margin: Expand,
    is_ortho: bool,
) -> Option<PPoly> {
    let coord = shape.coord;
    let gen_pt = |x: f64, y: f64| (coord.0 + x, coord.1 + y);
    let rec_pt = |x: f64, y: f64| {
        if margin.do_add {
            (coord.0 + x + margin.x, coord.1 + y + margin.y)
        } else {
            (coord.0 + x * margin.x, coord.1 + y * margin.y)
        }
    };
    if shape.epsf {
        let ps = if margin.do_add {
            vec![
                gen_pt(-shape.lw - margin.x, -shape.ht - margin.y),
                gen_pt(-shape.lw - margin.x, shape.ht + margin.y),
                gen_pt(shape.rw + margin.x, shape.ht + margin.y),
                gen_pt(shape.rw + margin.x, -shape.ht - margin.y),
            ]
        } else {
            vec![
                rec_pt(-shape.lw, -shape.ht),
                rec_pt(-shape.lw, shape.ht),
                rec_pt(shape.rw, shape.ht),
                rec_pt(shape.rw, -shape.ht),
            ]
        };
        return Some(PPoly { ps });
    }
    if let Some(b) = shape.record {
        let ps = if margin.do_add {
            vec![
                rec_pt(b.0.0 - margin.x, b.0.1 - margin.y),
                rec_pt(b.0.0 - margin.x, b.1.1 + margin.y),
                rec_pt(b.1.0 + margin.x, b.1.1 + margin.y),
                rec_pt(b.1.0 + margin.x, b.0.1 - margin.y),
            ]
        } else {
            vec![
                rec_pt(b.0.0, b.0.1),
                rec_pt(b.0.0, b.1.1),
                rec_pt(b.1.0, b.1.1),
                rec_pt(b.1.0, b.0.1),
            ]
        };
        return Some(PPoly { ps });
    }
    let poly = shape.poly?;
    let mut poly_margin = (0.0f64, 0.0f64);
    let (sides, verts, is_poly): (usize, Vec<Pt>, bool) = if is_ortho {
        if poly.fixedshape {
            let sides = poly.sides.max(1);
            let outp = poly.peripheries.max(1);
            let offset = (outp - 1) * sides;
            let ring = poly.vertices.get(offset..offset + sides)?;
            let ll = ring
                .iter()
                .fold((f64::MAX, f64::MAX), |a, p| (a.0.min(p.0), a.1.min(p.1)));
            let ur = ring
                .iter()
                .fold((f64::MIN, f64::MIN), |a, p| (a.0.max(p.0), a.1.max(p.1)));
            (4, vec![ll, (ur.0, ll.1), ur, (ll.0, ur.1)], true)
        } else {
            let width = shape.lw + shape.rw;
            let outline_lw = if width != 0.0 {
                shape.lw * shape.outline.0 / width
            } else {
                shape.lw
            };
            let outline_ht = shape.outline.1;
            (
                4,
                vec![
                    (-outline_lw, -outline_ht / 2.0),
                    (outline_lw, -outline_ht / 2.0),
                    (outline_lw, outline_ht / 2.0),
                    (-outline_lw, outline_ht / 2.0),
                ],
                true,
            )
        }
    } else if poly.sides >= 3 {
        let extra = usize::from(poly.peripheries >= 1 && shape.penwidth > 0.0);
        let outline_periphery = poly.peripheries + extra;
        let offset = outline_periphery.saturating_sub(1) * poly.sides;
        let verts = poly.vertices.get(offset..offset + poly.sides)?.to_vec();
        poly_margin = (margin.x, margin.y);
        (poly.sides, verts, true)
    } else {
        (8, Vec::new(), false)
    };
    let mut ps: Vec<Pt> = Vec::with_capacity(sides);
    for j in 0..sides {
        let polyp = if is_poly {
            if margin.do_add {
                if sides == 4 {
                    let s = match j {
                        0 => (poly_margin.0, poly_margin.1),
                        1 => (-poly_margin.0, poly_margin.1),
                        2 => (-poly_margin.0, -poly_margin.1),
                        _ => (poly_margin.0, -poly_margin.1),
                    };
                    (verts[j].0 + s.0, verts[j].1 + s.1)
                } else {
                    let h = verts[j].0.hypot(verts[j].1);
                    (
                        verts[j].0 * (1.0 + poly_margin.0 / h),
                        verts[j].1 * (1.0 + poly_margin.1 / h),
                    )
                }
            } else {
                (verts[j].0 * poly_margin.0, verts[j].1 * poly_margin.1)
            }
        } else {
            let m = if margin.do_add {
                (margin.x, margin.y)
            } else {
                (0.0, 0.0)
            };
            let ea = (shape.outline.0 + m.0) / 2.0;
            let eb = (shape.outline.1 + m.1) / 2.0;
            circumscribed_corner(ea, eb, j, sides)
        };
        ps.push((polyp.0 + coord.0, polyp.1 + coord.1));
    }
    ps.reverse();
    Some(PPoly { ps })
}

pub(crate) fn make_barriers<'a>(
    obs: impl IntoIterator<Item = &'a PPoly>,
    pp: i32,
    qp: i32,
) -> Vec<PEdge> {
    let mut bar = Vec::new();
    for (i, o) in obs.into_iter().enumerate() {
        if i as i32 == pp || i as i32 == qp {
            continue;
        }
        for j in 0..o.ps.len() {
            let k = if j + 1 >= o.ps.len() { 0 } else { j + 1 };
            bar.push(PEdge {
                a: o.ps[j],
                b: o.ps[k],
            });
        }
    }
    bar
}

/// Route a polyline around the obstacles using the shared path planner.
/// Returns the raw spline points; each engine performs its own clip/install
/// step with its shape adapter.
pub(crate) fn route_plan<'a>(
    line: &[Pt],
    obs: impl IntoIterator<Item = &'a PPoly>,
    scratch: &mut RouteScratch,
) -> Result<Vec<Pt>, ()> {
    let p = line[0];
    let q = line[line.len() - 1];
    let mut pp = pathplan::POLYID_NONE;
    let mut qp = pathplan::POLYID_NONE;
    let obs_vec: Vec<&PPoly> = obs.into_iter().collect();
    for (i, o) in obs_vec.iter().enumerate() {
        if pp == pathplan::POLYID_NONE && pathplan::in_poly(&o.ps, p) {
            pp = i as i32;
        }
        if qp == pathplan::POLYID_NONE && pathplan::in_poly(&o.ps, q) {
            qp = i as i32;
        }
    }
    let barriers = make_barriers(obs_vec.iter().copied(), pp, qp);
    pathplan::proutespline(&barriers, line, [(0.0, 0.0), (0.0, 0.0)], scratch)
}

/// Endpoint pair `(pe, pf)` used to compute the port-label offset direction
/// for a cubic bezier at its tail or head.
pub(crate) fn port_label_anchor(bez: &Bezier, head_p: bool) -> Option<(Pt, Pt)> {
    if !head_p {
        if bez.sflag != 0 {
            let pf = *bez.list.first()?;
            Some((bez.sp, pf))
        } else if bez.list.len() >= 4 {
            let c = [bez.list[0], bez.list[1], bez.list[2], bez.list[3]];
            Some((c[0], crate::common::shape::bezier::bezier(&c, 0.1).0[3]))
        } else {
            None
        }
    } else if bez.eflag != 0 {
        Some((bez.ep, *bez.list.last()?))
    } else if bez.list.len() >= 4 {
        let n = bez.list.len();
        let c = [
            bez.list[n - 4],
            bez.list[n - 3],
            bez.list[n - 2],
            bez.list[n - 1],
        ];
        Some((c[3], crate::common::shape::bezier::bezier(&c, 0.9).0[3]))
    } else {
        None
    }
}

/// Whether the engine's port-label pass is enabled for this edge: declared
/// `labelangle`/`labeldistance` plus a non-empty edge value (dot, osage and
/// twopi all use the same gate).
pub(crate) fn port_label_enabled(g: &Graph, ei: usize) -> bool {
    let angle_declared = g
        .attr_def(&[], crate::cgraph::model::AttrCat::Edge, "labelangle")
        .is_some();
    let dist_declared = g
        .attr_def(&[], crate::cgraph::model::AttrCat::Edge, "labeldistance")
        .is_some();
    let angle_empty =
        !angle_declared || g.edges[ei].attrs.get("labelangle").unwrap_or("").is_empty();
    let dist_empty = !dist_declared
        || g.edges[ei]
            .attrs
            .get("labeldistance")
            .unwrap_or("")
            .is_empty();
    !(angle_empty && dist_empty)
}

/// Pick the bezier segment a port label attaches to (last for head, first for
/// tail), matching the three router adapters.
pub(crate) fn port_label_bezier(list: &[Bezier], head_p: bool) -> Option<&Bezier> {
    if head_p { list.last() } else { list.first() }
}

/// Shared self-arc member walk with an explicit successor lookup.
pub(crate) fn self_arc_chain_by(
    ei: usize,
    count: Option<i32>,
    concentrate: bool,
    mut next_of: impl FnMut(usize) -> Option<usize>,
) -> Vec<usize> {
    let cap = if concentrate {
        1
    } else {
        count.map(|c| c.max(0) as usize).unwrap_or(usize::MAX)
    };
    let mut out = vec![ei];
    let mut cur = ei;
    while out.len() < cap {
        match next_of(cur) {
            Some(next) if next != cur => {
                out.push(next);
                cur = next;
            }
            _ => break,
        }
    }
    out
}

/// Shared self-arc member walk: follow `to_virt` ignoring a self link, then
/// clamp to one member when concentrating.
pub(crate) fn self_arc_chain(
    ei: usize,
    to_virt: &[Option<usize>],
    count: Option<i32>,
    concentrate: bool,
) -> Vec<usize> {
    self_arc_chain_by(ei, count, concentrate, |cur| {
        to_virt.get(cur).copied().flatten()
    })
}

/// Run the shared self-edge construction and label hook for one self-arc
/// chain.  The clip and label callbacks receive the caller's state through a
/// single mutable handle so engine adapters keep sole ownership.
pub(crate) fn install_self_arc_loop<S>(
    state: &mut S,
    arcs: &mut [crate::common::spline::SelfArc],
    nodesep: f64,
    mut clip: impl FnMut(&mut S, usize, [Pt; 7]) -> Result<(), crate::layout::LayoutFailure>,
    mut on_label: impl FnMut(&mut S, usize, Option<Pt>) -> Result<(), crate::layout::LayoutFailure>,
) -> Result<(), crate::layout::LayoutFailure> {
    let mut failure: Option<crate::layout::LayoutFailure> = None;
    {
        let mut clip_wrapper = |i: usize, pts: [Pt; 7]| {
            if failure.is_none()
                && let Err(err) = clip(state, i, pts)
            {
                failure = Some(err);
            }
        };
        crate::common::spline::make_self_edge(arcs, nodesep, nodesep, &mut clip_wrapper);
    }
    if let Some(err) = failure {
        return Err(err);
    }
    for (k, arc) in arcs.iter().enumerate() {
        on_label(state, k, arc.label_pos)?;
    }
    Ok(())
}

/// Shared port-label placements for one edge's bezier list.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct PortLabelPlacements {
    pub head: Option<Pt>,
    pub tail: Option<Pt>,
}

/// Row adapter for [`install_port_label_placements`]: the engine applies one
/// already-computed placement to its unset head/tail label record and updates
/// its own bounding box.
pub(crate) trait PortLabelHost {
    fn place_port_label(&mut self, head: bool, pos: Pt);
}

/// Install shared head/tail port-label placements into an engine row.
#[allow(dead_code, reason = "shared by the neato-family router engines")]
pub(crate) fn install_port_label_placements(
    placements: PortLabelPlacements,
    host: &mut impl PortLabelHost,
) {
    if let Some(pos) = placements.head {
        host.place_port_label(true, pos);
    }
    if let Some(pos) = placements.tail {
        host.place_port_label(false, pos);
    }
}

/// Compute port-label positions after the caller's enable/graph-attr gate.
pub(crate) fn port_label_placements_any(
    g: &Graph,
    ei: usize,
    list: &[Bezier],
) -> PortLabelPlacements {
    let head = port_label_bezier(list, true).and_then(|bez| port_label_position(g, ei, bez, true));
    let tail =
        port_label_bezier(list, false).and_then(|bez| port_label_position(g, ei, bez, false));
    PortLabelPlacements { head, tail }
}

/// Shared enable gate plus port-label placement computation.
#[allow(dead_code, reason = "used by the dot/neato-family router engines")]
pub(crate) fn port_label_placements(g: &Graph, ei: usize, list: &[Bezier]) -> PortLabelPlacements {
    if !port_label_enabled(g, ei) {
        return PortLabelPlacements::default();
    }
    port_label_placements_any(g, ei, list)
}

/// Shared ortho route installation walk: invoke `install` for every routed
/// polyline with its owning edge index.
pub(crate) fn install_ortho_routes(
    routes: &crate::layout::support::ortho::OrthoRoutes,
    mut install: impl FnMut(usize, &[Pt]),
) {
    for (rte_ix, poly) in routes.poly.iter().enumerate() {
        if let Some(ps) = poly {
            install(routes.edge_of[rte_ix], ps);
        }
    }
}

/// Shape-backed self-arc request used by twopi's `common::selfarc` adapter:
/// the engine resolves the node outline/end shape and passes the member flags
/// and label sizes; geometry and clipping stay in `common::selfarc`.
#[cfg_attr(
    not(feature = "layout-twopi"),
    allow(dead_code, reason = "shape-backed self-arc adapter used by twopi")
)]
pub(crate) struct SelfArcShape<'a> {
    pub coord: Pt,
    pub lw: f64,
    pub rw: f64,
    pub ht: f64,
    pub shape: &'a EndShape<'a>,
    pub tail_port: &'a Port,
    pub head_port: &'a Port,
    pub stepx: f64,
    pub penwidth: f64,
    pub arrowsize: f64,
}

#[cfg_attr(
    not(feature = "layout-twopi"),
    allow(dead_code, reason = "shape-backed self-arc adapter used by twopi")
)]
pub(crate) fn self_arc_shape_edge(
    shape: &SelfArcShape<'_>,
    member_flags: &[(u32, u32)],
    label_sizes: &[Option<Pt>],
    bb: &mut (Pt, Pt),
) -> (Vec<Bezier>, Vec<Option<Pt>>) {
    let params = crate::common::selfarc::SelfArcParams {
        coord: shape.coord,
        lw: shape.lw,
        rw: shape.rw,
        ht: shape.ht,
        shape: shape.shape,
        member_flags,
        cnt: member_flags.len(),
        stepx: shape.stepx,
        penwidth: shape.penwidth,
        arrowsize: shape.arrowsize,
        label_sizes,
    };
    crate::common::selfarc::make_self_edge(&params, shape.tail_port, shape.head_port, bb)
}

/// Build the shared self-arc geometry row from one engine's resolved node and
/// port fields.
pub(crate) fn self_arc(
    coord: Pt,
    tail_port: &Port,
    head_port: &Port,
    lw: f64,
    rw: f64,
    ht: f64,
    label_dimen: Option<Pt>,
) -> crate::common::spline::SelfArc {
    crate::common::spline::SelfArc {
        tp: (coord.0 + tail_port.p.0, coord.1 + tail_port.p.1),
        hp: (coord.0 + head_port.p.0, coord.1 + head_port.p.1),
        np: coord,
        lw,
        rw,
        ht,
        tail_side: tail_port.side,
        head_side: head_port.side,
        flip: false,
        label_dimen,
        label_pos: None,
    }
}

/// Shared port-label position for one routed bezier segment.
pub(crate) fn port_label_position(g: &Graph, ei: usize, bez: &Bezier, head_p: bool) -> Option<Pt> {
    let (pe, pf) = port_label_anchor(bez, head_p)?;
    let angle = (pf.1 - pe.1).atan2(pf.0 - pe.0)
        + late_double_edge(g, ei, "labelangle", -25.0, -180.0).to_radians();
    let dist = 10.0f64 * late_double_edge(g, ei, "labeldistance", 1.0, 0.0);
    Some((pe.0 + dist * angle.cos(), pe.1 + dist * angle.sin()))
}

/// Plan one routed edge path between two resolved node ports.
pub(crate) fn path_between(
    conf: &pathplan::VConfig,
    tail_coord: Pt,
    tail_port: Pt,
    tail_lim: i32,
    head_coord: Pt,
    head_port: Pt,
    head_lim: i32,
) -> Vec<Pt> {
    pathplan::pobspath(
        conf,
        (tail_coord.0 + tail_port.0, tail_coord.1 + tail_port.1),
        tail_lim,
        (head_coord.0 + head_port.0, head_coord.1 + head_port.1),
        head_lim,
    )
}

pub(crate) struct PathEndpoints {
    pub tail_coord: Pt,
    pub tail_port: Pt,
    pub tail_lim: i32,
    pub head_coord: Pt,
    pub head_port: Pt,
    pub head_lim: i32,
}

#[derive(Clone, Copy)]
pub(crate) struct OrthoEdgeSpec {
    pub tail: usize,
    pub head: usize,
    pub tail_point: Pt,
    pub head_point: Pt,
}

pub(crate) fn edge_arrow_flags(g: &Graph, ei: usize, directed: bool) -> (u32, u32) {
    let e = &g.edges[ei];
    let (flags, warn) = crate::common::spline::arrow_flags_warned(
        directed,
        e.attrs.get("dir").filter(|v| !v.is_empty()),
        e.attrs.get("arrowhead").filter(|v| !v.is_empty()),
        e.attrs.get("arrowtail").filter(|v| !v.is_empty()),
    );
    if let Some(w) = warn.as_deref() {
        crate::common::warn_stderr(w);
    }
    flags
}

#[derive(Clone, Copy)]
pub(crate) struct RouteStyle {
    pub sflag: u32,
    pub eflag: u32,
    pub penwidth: f64,
    pub arrowsize: f64,
}

impl RouteStyle {
    pub(crate) fn from_edge(g: &Graph, ei: usize, directed: bool) -> Self {
        let (sflag, eflag) = edge_arrow_flags(g, ei, directed);
        RouteStyle {
            sflag,
            eflag,
            penwidth: late_double_edge(g, ei, "penwidth", 1.0, 0.0),
            arrowsize: late_double_edge(g, ei, "arrowsize", 1.0, 0.0),
        }
    }
}

pub(crate) fn clip_install_routed(
    pts: &[Pt],
    tail_shape: &EndShape<'_>,
    head_shape: &EndShape<'_>,
    tail_coord: Pt,
    head_coord: Pt,
    tail_port: &Port,
    head_port: &Port,
    style: RouteStyle,
    bb: &mut (Pt, Pt),
    ortho: bool,
) -> Bezier {
    crate::common::spline::clip_and_install(
        pts,
        tail_shape,
        head_shape,
        tail_coord,
        head_coord,
        tail_port,
        head_port,
        style.sflag,
        style.eflag,
        style.penwidth,
        style.penwidth,
        style.arrowsize,
        style.arrowsize,
        bb,
        ortho,
    )
}

/// Clip one routed polyline against the shared end shapes and wrap it as the
/// engine spline row (empty bbox, matching every neato-family router).
#[allow(
    clippy::too_many_arguments,
    reason = "shared spline install threads the engine geometry without repacking"
)]
pub(crate) fn clipped_spline(
    pts: &[Pt],
    tail_shape: &EndShape<'_>,
    head_shape: &EndShape<'_>,
    tail_coord: Pt,
    head_coord: Pt,
    tail_port: &Port,
    head_port: &Port,
    style: RouteStyle,
    bb: &mut (Pt, Pt),
    ortho: bool,
) -> Spline {
    Spline {
        list: vec![clip_install_routed(
            pts,
            tail_shape,
            head_shape,
            tail_coord,
            head_coord,
            tail_port,
            head_port,
            style,
            bb,
            ortho,
        )],
        bb: ((0.0, 0.0), (0.0, 0.0)),
    }
}

/// Route a line around obstacles with the shared planner and clip/install it.
#[allow(
    clippy::too_many_arguments,
    reason = "shared obstacle route threads the engine geometry without repacking"
)]
#[allow(dead_code, reason = "shared by the neato-family obstacle spline installs")]
pub(crate) fn routed_clipped_spline<'a>(
    path: &[Pt],
    obs: impl IntoIterator<Item = &'a PPoly>,
    scratch: &mut RouteScratch,
    tail_shape: &EndShape<'_>,
    head_shape: &EndShape<'_>,
    tail_coord: Pt,
    head_coord: Pt,
    tail_port: &Port,
    head_port: &Port,
    style: RouteStyle,
    bb: &mut (Pt, Pt),
    ortho: bool,
) -> Result<Spline, ()> {
    let pts = route_plan(path, obs, scratch)?;
    Ok(clipped_spline(
        &pts,
        tail_shape,
        head_shape,
        tail_coord,
        head_coord,
        tail_port,
        head_port,
        style,
        bb,
        ortho,
    ))
}

#[allow(
    clippy::too_many_arguments,
    reason = "shared chain router threads the engine adapter state without repacking"
)]
pub(crate) fn route_edge_chain(
    g: &Graph,
    ports: &[(Port, Port)],
    nodesep: f64,
    coords: &[Pt],
    ei: usize,
    chain: &[usize],
    path: &[Pt],
    limits: &[i32],
    router: &mut Option<crate::layout::neato::multispline::Router>,
    obstacles: &[PPoly],
    edge_type: u16,
    concentrate: bool,
    warn: &mut dyn FnMut(String),
    finish: &mut dyn FnMut(usize, &[Pt], bool),
) -> bool {
    let boundary_port = ports[ei].0.side != 0 || ports[ei].1.side != 0;
    if path.len() == 2 && !boundary_port {
        crate::layout::neato::multispline::route_straight_chain(
            chain,
            g,
            ports,
            nodesep,
            coords,
            edge_type,
            concentrate,
            finish,
        );
        true
    } else {
        let rtr =
            router.get_or_insert_with(|| crate::layout::neato::multispline::mk_router(obstacles));
        crate::layout::neato::multispline::make_multi_spline(
            g,
            ports,
            nodesep,
            coords,
            ei,
            chain,
            path,
            limits,
            rtr,
            edge_type == crate::common::spline::EDGETYPE_PLINE,
            concentrate,
            warn,
            finish,
        )
    }
}

pub(crate) fn canonical_same_node(tp: Pt, hp: Pt) -> (Pt, Pt) {
    if tp.0 < hp.0 {
        (tp, hp)
    } else if tp.0 > hp.0 {
        (hp, tp)
    } else if tp.1 < hp.1 {
        (tp, hp)
    } else if tp.1 > hp.1 {
        (hp, tp)
    } else {
        (tp, tp)
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct EdgeKey {
    pub n1: usize,
    pub p1: Pt,
    pub n2: usize,
    pub p2: Pt,
}

pub(crate) fn edge_key(tail: usize, head: usize, tp: Pt, hp: Pt) -> EdgeKey {
    if tail < head {
        EdgeKey {
            n1: tail,
            p1: tp,
            n2: head,
            p2: hp,
        }
    } else if tail > head {
        EdgeKey {
            n1: head,
            p1: hp,
            n2: tail,
            p2: tp,
        }
    } else {
        let (p1, p2) = canonical_same_node(tp, hp);
        EdgeKey {
            n1: tail,
            p1,
            n2: tail,
            p2,
        }
    }
}

pub(crate) fn cmp_edge_keys(a: &EdgeKey, b: &EdgeKey) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let f = |x: f64, y: f64| {
        if x > y {
            Ordering::Greater
        } else if x < y {
            Ordering::Less
        } else {
            Ordering::Equal
        }
    };
    if a.n1 != b.n1 {
        return a.n1.cmp(&b.n1);
    }
    if a.n2 != b.n2 {
        return a.n2.cmp(&b.n2);
    }
    f(a.p1.0, b.p1.0)
        .then(f(a.p1.1, b.p1.1))
        .then(f(a.p2.0, b.p2.0))
        .then(f(a.p2.1, b.p2.1))
}

pub(crate) struct EdgeEquivalence {
    pub count: Vec<i32>,
    pub to_virt: Vec<Option<usize>>,
    pub leader_of: Vec<Option<usize>>,
}

pub(crate) fn chain_of(leader: usize, to_virt: &[Option<usize>]) -> Vec<usize> {
    let mut out = vec![leader];
    let mut cur = leader;
    while let Some(next) = to_virt.get(cur).copied().flatten() {
        if next == cur {
            break;
        }
        out.push(next);
        cur = next;
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RouterMode {
    Neato,
    #[cfg_attr(
        not(any(feature = "layout-osage", feature = "layout-twopi")),
        allow(dead_code, reason = "mode selected by optional router engines")
    )]
    Osage,
    #[cfg_attr(
        not(any(feature = "layout-osage", feature = "layout-twopi")),
        allow(dead_code, reason = "mode selected by optional router engines")
    )]
    Twopi,
}

pub(crate) struct ObstaclePlan {
    pub obs: Vec<PPoly>,
    pub limits: Vec<i32>,
    pub legal: bool,
    pub vconfig: Option<pathplan::VConfig>,
    pub warning: Option<String>,
}

pub(crate) struct RouterDriver {
    mode: RouterMode,
}

impl RouterDriver {
    pub(crate) fn new(mode: RouterMode) -> Self {
        Self { mode }
    }

    pub(crate) fn plan_obstacles(
        &self,
        n_nodes: usize,
        node_ids: impl IntoIterator<Item = usize>,
        is_ortho: bool,
        margin: Expand,
        mut make_obstacle: impl FnMut(usize) -> Option<PPoly>,
    ) -> ObstaclePlan {
        let mut obs: Vec<PPoly> = Vec::new();
        let mut limits: Vec<i32> = vec![pathplan::POLYID_NONE; n_nodes];
        for node in node_ids {
            if let Some(poly) = make_obstacle(node) {
                limits[node] = obs.len() as i32;
                obs.push(poly);
            }
        }
        let legal = if obs.is_empty() && self.mode != RouterMode::Neato {
            false
        } else {
            let slices: Vec<&[Pt]> = obs.iter().map(|o| o.ps.as_slice()).collect();
            crate::layout::neato::legal::plegal_arrangement(&slices)
        };
        let vconfig = if legal && !is_ortho {
            let refs: Vec<&PPoly> = obs.iter().collect();
            pathplan::pobsopen(&refs)
        } else {
            None
        };
        let warning = if legal {
            None
        } else if is_ortho {
            Some(
                "the bounding boxes of some nodes touch - falling back to straight line edges\n"
                    .to_string(),
            )
        } else {
            Some(format!(
                "some nodes with margin ({},{}) touch - falling back to straight line edges\n",
                crate::render::fmt::fmt_f(margin.x, 2),
                crate::render::fmt::fmt_f(margin.y, 2)
            ))
        };
        ObstaclePlan {
            obs,
            limits,
            legal,
            vconfig,
            warning,
        }
    }

    pub(crate) fn plan_paths(
        &self,
        conf: &pathplan::VConfig,
        n_edges: usize,
        walk: impl IntoIterator<Item = usize>,
        mut endpoints: impl FnMut(usize) -> PathEndpoints,
    ) -> Vec<Option<Vec<Pt>>> {
        let mut paths: Vec<Option<Vec<Pt>>> = (0..n_edges).map(|_| None).collect();
        for ei in walk {
            let endpoints = endpoints(ei);
            paths[ei] = Some(path_between(
                conf,
                endpoints.tail_coord,
                endpoints.tail_port,
                endpoints.tail_lim,
                endpoints.head_coord,
                endpoints.head_port,
                endpoints.head_lim,
            ));
        }
        paths
    }

    pub(crate) fn ortho_routes(
        &self,
        coords: &[Pt],
        sizes: &[(f64, f64)],
        n_edges: usize,
        walk: &[usize],
        mut edge: impl FnMut(usize) -> OrthoEdgeSpec,
    ) -> Option<crate::layout::support::ortho::OrthoRoutes> {
        let mut tails = vec![0usize; n_edges];
        let mut heads = vec![0usize; n_edges];
        let mut tail_pt = vec![(0.0, 0.0); n_edges];
        let mut head_pt = vec![(0.0, 0.0); n_edges];
        for &ei in walk {
            let spec = edge(ei);
            if ei >= n_edges {
                continue;
            }
            tails[ei] = spec.tail;
            heads[ei] = spec.head;
            tail_pt[ei] = spec.tail_point;
            head_pt[ei] = spec.head_point;
        }
        let input = crate::layout::support::ortho::OrthoInput {
            coords,
            sizes,
            tails: &tails,
            heads: &heads,
            tail_pt: &tail_pt,
            head_pt: &head_pt,
            edges: walk,
        };
        crate::layout::support::ortho::ortho_routes(&input)
    }

    pub(crate) fn equivalent_edges(
        &self,
        n_edges: usize,
        walk: impl IntoIterator<Item = usize>,
        mut key_of: impl FnMut(usize) -> EdgeKey,
    ) -> EdgeEquivalence {
        let mut count = vec![0i32; n_edges];
        let mut to_virt: Vec<Option<usize>> = vec![None; n_edges];
        let mut leader_of: Vec<Option<usize>> = vec![None; n_edges];
        let mut buckets: std::collections::BTreeMap<(usize, usize), Vec<(EdgeKey, usize)>> =
            std::collections::BTreeMap::new();
        for ei in walk {
            let key = key_of(ei);
            let bucket = buckets.entry((key.n1, key.n2)).or_default();
            match bucket
                .iter()
                .find(|(k, _)| cmp_edge_keys(k, &key) == std::cmp::Ordering::Equal)
            {
                Some(&(_, leader)) => {
                    count[leader] += 1;
                    to_virt[ei] = to_virt[leader];
                    to_virt[leader] = Some(ei);
                    leader_of[ei] = Some(leader);
                }
                None => {
                    count[ei] = 1;
                    leader_of[ei] = Some(ei);
                    bucket.push((key, ei));
                }
            }
        }
        EdgeEquivalence {
            count,
            to_virt,
            leader_of,
        }
    }
}

/// Whether neato's port-label pass is active for an edge: the edge attribute
/// was declared and either the edge or graph-level value is non-empty.
pub(crate) fn port_label_requested(g: &Graph, ei: usize) -> bool {
    let la_decl = g
        .attr_def(&[], crate::cgraph::model::AttrCat::Edge, "labelangle")
        .is_some();
    let ld_decl = g
        .attr_def(&[], crate::cgraph::model::AttrCat::Edge, "labeldistance")
        .is_some();
    let eff = |name: &str, decl: bool| -> bool {
        if !decl {
            return false;
        }
        match g.edges[ei].attrs.get(name).filter(|v| !v.is_empty()) {
            Some(_) => true,
            None => g
                .attr(&[], crate::cgraph::model::AttrCat::Graph, name)
                .is_some_and(|v| !v.is_empty()),
        }
    };
    (la_decl && eff("labelangle", true)) || (ld_decl && eff("labeldistance", true))
}

/// Build and place the head/tail port-label records for one routed edge,
/// updating `bb` with each placed label extent.  Shared by the neato router
/// and its parallel single-edge path.
pub(crate) fn make_port_labels(
    g: &Graph,
    ei: usize,
    list: &[Bezier],
    bb: &mut (Pt, Pt),
) -> (Option<Pt>, bool, Option<Pt>, bool) {
    use crate::common::shape::text::{FontInfo, c_atof, make_edge_label_named};
    if !port_label_requested(g, ei) {
        return (None, false, None, false);
    }
    let ge = &g.edges[ei];
    let attr = |name: &str| ge.attrs.get(name).filter(|v| !v.is_empty());
    let fi = FontInfo {
        size: attr("fontsize")
            .and_then(c_atof)
            .map(|v| v.max(1.0))
            .unwrap_or(14.0),
        name: attr("fontname")
            .map(str::to_string)
            .unwrap_or_else(|| "Times-Roman".to_string()),
        color: attr("fontcolor")
            .map(str::to_string)
            .unwrap_or_else(|| "black".to_string()),
    };
    let lfi = FontInfo {
        size: attr("labelfontsize")
            .and_then(c_atof)
            .map(|v| v.max(1.0))
            .unwrap_or(fi.size),
        name: attr("labelfontname")
            .map(str::to_string)
            .unwrap_or_else(|| fi.name.clone()),
        color: attr("labelfontcolor")
            .map(str::to_string)
            .unwrap_or_else(|| fi.color.clone()),
    };
    let main_text = crate::layout::support::nodeinit::common_init_edge_labels(g, ei)
        .0
        .map(|l| l.text);
    let mut quiet = crate::common::shape::html::HtmlDiag::new(false);
    let placements = port_label_placements_any(g, ei, list);
    let mut head_pos = None;
    let mut head_set = false;
    if let Some(raw) = ge.attrs.get("headlabel").filter(|v| !v.is_empty()) {
        let mut label = make_edge_label_named(
            g,
            ge,
            &lfi,
            raw,
            main_text.as_deref(),
            "headlabel",
            &mut quiet,
        );
        if let Some(pos) = placements.head {
            label.pos = pos;
            label.set = true;
            *bb = crate::common::postproc::add_label_bb(*bb, pos, label.dimen, false);
            head_pos = Some(pos);
            head_set = true;
        } else {
            head_pos = Some((0.0, 0.0));
        }
    }
    let mut tail_pos = None;
    let mut tail_set = false;
    if let Some(raw) = ge.attrs.get("taillabel").filter(|v| !v.is_empty()) {
        let mut label = make_edge_label_named(
            g,
            ge,
            &lfi,
            raw,
            main_text.as_deref(),
            "taillabel",
            &mut quiet,
        );
        if let Some(pos) = placements.tail {
            label.pos = pos;
            label.set = true;
            *bb = crate::common::postproc::add_label_bb(*bb, pos, label.dimen, false);
            tail_pos = Some(pos);
            tail_set = true;
        } else {
            tail_pos = Some((0.0, 0.0));
        }
    }
    (head_pos, head_set, tail_pos, tail_set)
}

#[cfg_attr(
    not(all(feature = "datapar", not(target_family = "wasm"))),
    allow(dead_code, reason = "used by the neato parallel single-edge path")
)]
pub(crate) struct RoutedSingleEdge {
    pub bezier: Bezier,
    pub bb: (Pt, Pt),
    pub head_label: Option<Pt>,
    pub head_label_set: bool,
    pub tail_label: Option<Pt>,
    pub tail_label_set: bool,
}

#[allow(
    clippy::too_many_arguments,
    reason = "single-edge route shares the adapter geometry without repacking"
)]
#[cfg_attr(
    not(all(feature = "datapar", not(target_family = "wasm"))),
    allow(dead_code, reason = "used by the neato parallel single-edge path")
)]
pub(crate) fn route_single_edge(
    g: &Graph,
    ei: usize,
    path: &[Pt],
    obs: &[PPoly],
    spline_edge: bool,
    tail_shape: &EndShape<'_>,
    head_shape: &EndShape<'_>,
    tail_coord: Pt,
    head_coord: Pt,
    tail_port: &Port,
    head_port: &Port,
    style: RouteStyle,
    ortho: bool,
    base_bb: (Pt, Pt),
) -> Result<RoutedSingleEdge, ()> {
    let spline_pts = if spline_edge {
        route_plan(path, obs.iter(), &mut RouteScratch::default())?
    } else {
        crate::layout::support::pathplan::make_polyline(path)
    };
    let mut bb = base_bb;
    let bezier = clip_install_routed(
        &spline_pts,
        tail_shape,
        head_shape,
        tail_coord,
        head_coord,
        tail_port,
        head_port,
        style,
        &mut bb,
        ortho,
    );
    let (head_label, head_label_set, tail_label, tail_label_set) =
        make_port_labels(g, ei, std::slice::from_ref(&bezier), &mut bb);
    Ok(RoutedSingleEdge {
        bezier,
        bb,
        head_label,
        head_label_set,
        tail_label,
        tail_label_set,
    })
}

#[cfg_attr(
    not(all(feature = "datapar", not(target_family = "wasm"))),
    allow(dead_code, reason = "used by the neato parallel single-edge path")
)]
pub(crate) struct RoutedSelfArc {
    pub bezier: Bezier,
    pub bb: (Pt, Pt),
    pub label_pos: Option<Pt>,
    pub label_set: bool,
    pub head_label: Option<Pt>,
    pub head_label_set: bool,
    pub tail_label: Option<Pt>,
    pub tail_label_set: bool,
}

#[allow(
    clippy::too_many_arguments,
    reason = "single self-arc route shares the adapter geometry without repacking"
)]
#[cfg_attr(
    not(all(feature = "datapar", not(target_family = "wasm"))),
    allow(dead_code, reason = "used by the neato parallel single-edge path")
)]
pub(crate) fn route_self_arc_single(
    g: &Graph,
    ei: usize,
    arc: crate::common::spline::SelfArc,
    stepx: f64,
    tail_shape: &EndShape<'_>,
    head_shape: &EndShape<'_>,
    tail_coord: Pt,
    head_coord: Pt,
    tail_port: &Port,
    head_port: &Port,
    style: RouteStyle,
    base_bb: (Pt, Pt),
) -> RoutedSelfArc {
    let mut routed_bb = base_bb;
    let mut bezier = None;
    let mut arcs = [arc];
    {
        let mut clip = |_i: usize, points: [Pt; 7]| {
            let bez = clip_install_routed(
                &points,
                tail_shape,
                head_shape,
                tail_coord,
                head_coord,
                tail_port,
                head_port,
                style,
                &mut routed_bb,
                false,
            );
            bezier = Some(bez);
        };
        crate::common::spline::make_self_edge(&mut arcs, stepx, stepx, &mut clip);
    }
    let arc = &arcs[0];
    let bezier = bezier.expect("self edge clip");
    let mut label_pos = None;
    let mut label_set = false;
    if let Some(pos) = arc.label_pos
        && let Some(dimen) = arc.label_dimen
    {
        routed_bb = crate::common::postproc::add_label_bb(routed_bb, pos, dimen, false);
        label_pos = Some(pos);
        label_set = true;
    }
    let (head_label, head_label_set, tail_label, tail_label_set) =
        make_port_labels(g, ei, std::slice::from_ref(&bezier), &mut routed_bb);
    RoutedSelfArc {
        bezier,
        bb: routed_bb,
        label_pos,
        label_set,
        head_label,
        head_label_set,
        tail_label,
        tail_label_set,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cgraph::model::{Bezier, Graph};

    #[test]
    fn barriers_skip_endpoint_polygons_and_close_loops() {
        let a = PPoly {
            ps: vec![(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)],
        };
        let b = PPoly {
            ps: vec![(2.0, 0.0), (3.0, 0.0), (3.0, 1.0)],
        };
        let barriers = make_barriers([&a, &b], 0, -1);
        assert_eq!(barriers.len(), 3);
        assert_eq!(barriers[0].a, (2.0, 0.0));
        assert_eq!(barriers[2].b, (2.0, 0.0));
    }

    #[test]
    fn port_label_anchor_and_position_follow_bezier_flags() {
        let g: Graph = crate::cgraph::parser::parse_dot(
            "digraph G { a -> b [labelangle=0, labeldistance=2]; }",
        )
        .expect("parse dot");
        let mut g = g;
        crate::cgraph::model::Graph::declare_attr(
            &mut g,
            &[],
            crate::cgraph::model::AttrCat::Edge,
            "labelangle",
        );
        crate::cgraph::model::Graph::declare_attr(
            &mut g,
            &[],
            crate::cgraph::model::AttrCat::Edge,
            "labeldistance",
        );
        let bez = Bezier {
            list: vec![(0.0, 0.0), (0.0, 0.0), (10.0, 0.0), (10.0, 0.0)],
            sflag: 0,
            eflag: 0,
            sp: (0.0, 0.0),
            ep: (10.0, 0.0),
        };
        let tail = port_label_anchor(&bez, false).expect("tail anchor");
        assert_eq!(tail.0, (0.0, 0.0));
        assert!(tail.1.0 > 0.0 && tail.1.1 == 0.0);
        let pos = port_label_position(&g, 0, &bez, false).expect("tail label");
        assert_eq!(pos, (20.0, 0.0));
        let head = port_label_anchor(&bez, true).expect("head anchor");
        assert_eq!(head.0, (10.0, 0.0));
    }

    #[test]
    fn circumscribed_corner_is_deterministic() {
        let a = circumscribed_corner(2.0, 1.0, 0, 8);
        let b = circumscribed_corner(2.0, 1.0, 0, 8);
        assert_eq!(a, b);
        assert!(a.0.is_finite() && a.1.is_finite());
    }

    #[test]
    fn edge_keys_canonicalize_direction_and_same_node_ports() {
        let ab = edge_key(1, 2, (1.0, 2.0), (3.0, 4.0));
        let ba = edge_key(2, 1, (3.0, 4.0), (1.0, 2.0));
        assert_eq!(cmp_edge_keys(&ab, &ba), std::cmp::Ordering::Equal);
        let self_a = edge_key(5, 5, (9.0, 0.0), (1.0, 0.0));
        let self_b = edge_key(5, 5, (1.0, 0.0), (9.0, 0.0));
        assert_eq!(cmp_edge_keys(&self_a, &self_b), std::cmp::Ordering::Equal);
        assert_eq!(self_a.p1, (1.0, 0.0));
        assert_eq!(self_a.p2, (9.0, 0.0));
    }

    #[test]
    fn equivalent_edges_chain_duplicates_in_visit_order() {
        let keys = [
            (0usize, 1usize, (0.0, 0.0), (1.0, 1.0)),
            (1, 0, (1.0, 1.0), (0.0, 0.0)),
            (2, 2, (0.0, 0.0), (5.0, 0.0)),
            (0, 1, (0.0, 0.0), (1.0, 1.0)),
            (2, 2, (5.0, 0.0), (0.0, 0.0)),
        ];
        let equiv =
            RouterDriver::new(RouterMode::Neato).equivalent_edges(keys.len(), 0..keys.len(), |i| {
                let (t, h, tp, hp) = keys[i];
                edge_key(t, h, tp, hp)
            });
        assert_eq!(equiv.count, [3, 0, 2, 0, 0]);
        assert_eq!(equiv.to_virt[0], Some(3));
        assert_eq!(equiv.to_virt[3], Some(1));
        assert_eq!(equiv.to_virt[1], None);
        assert_eq!(equiv.to_virt[2], Some(4));
        assert_eq!(equiv.leader_of[1], Some(0));
        assert_eq!(equiv.leader_of[3], Some(0));
        assert_eq!(equiv.leader_of[4], Some(2));
        assert_eq!(chain_of(0, &equiv.to_virt), vec![0, 3, 1]);
        assert_eq!(chain_of(2, &equiv.to_virt), vec![2, 4]);
    }

    #[test]
    fn port_label_gate_and_slot_follow_shared_rules() {
        let mut g =
            crate::cgraph::parser::parse_dot("digraph G { a -> b [labelangle=15]; a -> c; }")
                .expect("parse dot");
        g.declare_attr(&[], crate::cgraph::model::AttrCat::Edge, "labelangle");
        assert!(port_label_enabled(&g, 0));
        assert!(!port_label_enabled(&g, 1));
        let b0 = Bezier {
            list: vec![(0.0, 0.0), (1.0, 1.0), (2.0, 2.0), (3.0, 3.0)],
            sflag: 0,
            eflag: 0,
            sp: (0.0, 0.0),
            ep: (3.0, 3.0),
        };
        let b1 = Bezier {
            list: vec![(4.0, 4.0), (5.0, 5.0), (6.0, 6.0), (7.0, 7.0)],
            sflag: 0,
            eflag: 0,
            sp: (4.0, 4.0),
            ep: (7.0, 7.0),
        };
        let list = [b0, b1];
        assert_eq!(
            port_label_bezier(&list, false).expect("tail").list[0],
            (0.0, 0.0)
        );
        assert_eq!(
            port_label_bezier(&list, true).expect("head").list[0],
            (4.0, 4.0)
        );
    }

    #[test]
    fn self_arc_helpers_clamp_and_build_shared_rows() {
        let to_virt = [Some(1), Some(2), None];
        assert_eq!(self_arc_chain(0, &to_virt, None, false), vec![0, 1, 2]);
        assert_eq!(self_arc_chain(0, &to_virt, None, true), vec![0]);
        assert_eq!(self_arc_chain(0, &to_virt, Some(2), false), vec![0, 1]);
        let mut tp = Port::center();
        tp.p = (1.0, 2.0);
        tp.side = 1;
        let mut hp = Port::center();
        hp.p = (3.0, 4.0);
        hp.side = 2;
        let arc = self_arc((10.0, 20.0), &tp, &hp, 5.0, 6.0, 7.0, Some((8.0, 9.0)));
        assert_eq!(arc.tp, (11.0, 22.0));
        assert_eq!(arc.hp, (13.0, 24.0));
        assert_eq!(arc.np, (10.0, 20.0));
        assert_eq!(arc.label_dimen, Some((8.0, 9.0)));
    }

    #[test]
    fn self_arc_chain_by_and_self_arc_loop_share_the_member_walk() {
        let next = [Some(1usize), Some(2), None];
        assert_eq!(
            self_arc_chain_by(0, None, false, |i| next[i]),
            vec![0, 1, 2]
        );
        assert_eq!(self_arc_chain_by(0, None, true, |i| next[i]), vec![0]);
        assert_eq!(
            self_arc_chain_by(0, Some(2), false, |i| next[i]),
            vec![0, 1]
        );

        let mut arcs = Vec::new();
        for i in 0..2 {
            let mut arc = self_arc(
                (10.0, 10.0),
                &Port::center(),
                &Port::center(),
                2.0,
                3.0,
                4.0,
                Some((5.0, 2.0)),
            );
            arc.label_dimen = Some((5.0 + i as f64, 2.0));
            arcs.push(arc);
        }
        let mut visited = (0usize, Vec::new());
        let result = install_self_arc_loop(
            &mut visited,
            &mut arcs,
            8.0,
            |state, _i, _pts| {
                state.0 += 1;
                Ok(())
            },
            |state, k, pos| {
                if let Some(pos) = pos {
                    state.1.push((k, pos));
                }
                Ok(())
            },
        );
        assert!(result.is_ok());
        assert_eq!(visited.0, 2);
        assert_eq!(visited.1.len(), 2);
        assert!(arcs.iter().all(|a| a.label_pos.is_some()));
    }

    #[test]
    fn port_label_placements_match_single_endpoint_helpers() {
        let mut g = crate::cgraph::parser::parse_dot(
            "digraph G { a -> b [labelangle=15, labeldistance=2]; a -> c; }",
        )
        .expect("parse dot");
        g.declare_attr(&[], crate::cgraph::model::AttrCat::Edge, "labelangle");
        g.declare_attr(&[], crate::cgraph::model::AttrCat::Edge, "labeldistance");
        let bez = Bezier {
            list: vec![(0.0, 0.0), (1.0, 1.0), (2.0, 2.0), (3.0, 3.0)],
            sflag: 0,
            eflag: 0,
            sp: (0.0, 0.0),
            ep: (3.0, 3.0),
        };
        let placements = port_label_placements(&g, 0, std::slice::from_ref(&bez));
        assert_eq!(placements.head, port_label_position(&g, 0, &bez, true));
        assert_eq!(placements.tail, port_label_position(&g, 0, &bez, false));
        let gated = port_label_placements(&g, 1, std::slice::from_ref(&bez));
        assert_eq!(gated, PortLabelPlacements::default());
    }

    #[test]
    fn single_edge_router_installs_shared_port_labels() {
        let mut g = crate::cgraph::parser::parse_dot(
            "digraph G { a -> b [labelangle=15, labeldistance=2, headlabel=\"h\", taillabel=\"t\"]; }",
        )
        .expect("parse dot");
        g.declare_attr(&[], crate::cgraph::model::AttrCat::Edge, "labelangle");
        g.declare_attr(&[], crate::cgraph::model::AttrCat::Edge, "labeldistance");
        assert!(port_label_requested(&g, 0));
        let tail_port = Port::center();
        let head_port = Port::center();
        let route = route_single_edge(
            &g,
            0,
            &[(0.0, 0.0), (10.0, 0.0)],
            &[],
            false,
            &EndShape::None,
            &EndShape::None,
            (0.0, 0.0),
            (10.0, 0.0),
            &tail_port,
            &head_port,
            RouteStyle {
                sflag: 0,
                eflag: 0,
                penwidth: 1.0,
                arrowsize: 1.0,
            },
            false,
            ((0.0, 0.0), (10.0, 0.0)),
        )
        .expect("routed single edge");
        assert!(route.head_label_set && route.head_label.is_some());
        assert!(route.tail_label_set && route.tail_label.is_some());
        assert!(!route.bezier.list.is_empty());
    }

    #[test]
    fn self_arc_shape_adapter_emits_geometry_and_label_position() {
        let mut tail_port = Port::center();
        tail_port.p = (1.0, 2.0);
        tail_port.side = 1;
        let mut head_port = Port::center();
        head_port.p = (3.0, 4.0);
        head_port.side = 1;
        let shape = SelfArcShape {
            coord: (10.0, 20.0),
            lw: 5.0,
            rw: 6.0,
            ht: 7.0,
            shape: &EndShape::None,
            tail_port: &tail_port,
            head_port: &head_port,
            stepx: 8.0,
            penwidth: 1.0,
            arrowsize: 1.0,
        };
        let mut bb = ((0.0, 0.0), (0.0, 0.0));
        let (beziers, positions) =
            self_arc_shape_edge(&shape, &[(0, 0)], &[Some((4.0, 2.0))], &mut bb);
        assert_eq!(beziers.len(), 1);
        assert_eq!(positions.len(), 1);
        assert!(positions[0].is_some());
        assert!(bb.0.0 <= bb.1.0 && bb.0.1 <= bb.1.1);
    }

    #[test]
    fn port_label_requested_accepts_graph_level_default() {
        let mut g = crate::cgraph::parser::parse_dot("digraph G { labelangle=15; a -> b; }")
            .expect("parse dot");
        g.declare_attr(&[], crate::cgraph::model::AttrCat::Edge, "labelangle");
        assert!(port_label_requested(&g, 0));
        let g2 = crate::cgraph::parser::parse_dot("digraph G { a -> b; }").expect("parse dot");
        assert!(!port_label_requested(&g2, 0));
    }

    #[test]
    fn port_label_host_installs_head_and_tail_placements() {
        struct Host {
            head: Option<Pt>,
            tail: Option<Pt>,
        }
        impl PortLabelHost for Host {
            fn place_port_label(&mut self, head: bool, pos: Pt) {
                if head {
                    self.head = Some(pos);
                } else {
                    self.tail = Some(pos);
                }
            }
        }
        let mut host = Host {
            head: None,
            tail: None,
        };
        install_port_label_placements(
            PortLabelPlacements {
                head: Some((1.0, 2.0)),
                tail: Some((3.0, 4.0)),
            },
            &mut host,
        );
        assert_eq!(host.head, Some((1.0, 2.0)));
        assert_eq!(host.tail, Some((3.0, 4.0)));
    }

    #[test]
    fn router_modes_differ_only_on_empty_obstacle_legality() {
        let neato = RouterDriver::new(RouterMode::Neato).plan_obstacles(
            1,
            0..1,
            false,
            Expand::default(),
            |_| None,
        );
        assert!(neato.legal);
        assert!(neato.warning.is_none());
        let osage = RouterDriver::new(RouterMode::Osage).plan_obstacles(
            1,
            0..1,
            false,
            Expand::default(),
            |_| None,
        );
        assert!(!osage.legal);
        assert!(osage.warning.is_some());
        let twopi = RouterDriver::new(RouterMode::Twopi).plan_obstacles(
            1,
            0..1,
            true,
            Expand::default(),
            |_| None,
        );
        assert!(!twopi.legal);
        assert!(
            twopi
                .warning
                .as_deref()
                .is_some_and(|w| w.contains("bounding boxes"))
        );
    }
}
