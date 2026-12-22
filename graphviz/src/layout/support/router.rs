//! Shared geometry for the neato-family edge routers (neato, osage, twopi).
use crate::cgraph::model::{Bezier, Graph};
use crate::common::shape::PolyInfo;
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

/// Shared port-label position for one routed bezier segment.
pub(crate) fn port_label_position(g: &Graph, ei: usize, bez: &Bezier, head_p: bool) -> Option<Pt> {
    let (pe, pf) = port_label_anchor(bez, head_p)?;
    let angle = (pf.1 - pe.1).atan2(pf.0 - pe.0)
        + late_double_edge(g, ei, "labelangle", -25.0, -180.0).to_radians();
    let dist = 10.0f64 * late_double_edge(g, ei, "labeldistance", 1.0, 0.0);
    Some((pe.0 + dist * angle.cos(), pe.1 + dist * angle.sin()))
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
}
