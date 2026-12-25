//! `lib/common/routespl.c` (1042 lines) — the box-path router: `routesplines`
use crate::cgraph::model::{Graph, Pt};
use crate::common::iter::IteratorExt as _;
use crate::common::shape::Port;
use crate::layout::dot::state::{BoxF, DotState, EdgeIx, VNodeId};
use crate::layout::support::pathplan::{self, PEdge};
use crate::layout::{DiagLevel, LayoutCtx};
const INIT_DELTA: f64 = 10.0;
const LOOP_TRIES: i32 = 15;
const FUDGE: f64 = 0.0001;
const INITIAL_LLX: f64 = f64::MAX;
const INITIAL_URX: f64 = -f64::MAX;
pub fn routesplinesinit(st: &mut DotState) {
    st.routeinit += 1;
    if st.routeinit > 1 {
        return;
    }
    st.route_nedges = 0;
    st.route_nboxes = 0;
}
pub fn routesplinesterm(st: &mut DotState) {
    st.routeinit -= 1;
    if st.routeinit > 0 {
        return;
    }
}
pub fn routesplines(
    ctx: &mut LayoutCtx,
    st: &mut DotState,
    g: &Graph,
    pp_start: &mut Port,
    pp_end: &mut Port,
    boxes: &mut [BoxF],
    data: Option<EdgeIx>,
) -> Vec<Pt> {
    routesplines_(ctx, st, g, pp_start, pp_end, boxes, data, false)
}
pub fn routepolylines(
    ctx: &mut LayoutCtx,
    st: &mut DotState,
    g: &Graph,
    pp_start: &mut Port,
    pp_end: &mut Port,
    boxes: &mut [BoxF],
    data: Option<EdgeIx>,
) -> Vec<Pt> {
    routesplines_(ctx, st, g, pp_start, pp_end, boxes, data, true)
}
fn edge_node_name(st: &DotState, g: &Graph, v: VNodeId) -> String {
    if v < st.n_real_nodes {
        g.node_name(v).to_string()
    } else {
        "(null)".to_string()
    }
}
fn routesplines_(
    ctx: &mut LayoutCtx,
    st: &mut DotState,
    g: &Graph,
    pp_start: &mut Port,
    pp_end: &mut Port,
    boxes: &mut [BoxF],
    data: Option<EdgeIx>,
    polyline: bool,
) -> Vec<Pt> {
    st.route_nedges += 1;
    st.route_nboxes += boxes.len();
    let mut realedge = data;
    while let Some(e) = realedge {
        if st.edge[e].edge_type == crate::layout::dot::state::NORMAL {
            break;
        }
        realedge = st.edge[e].to_orig;
    }
    let Some(realedge) = realedge else {
        ctx.diagnostics
            .record(DiagLevel::Err, "in routesplines, cannot find NORMAL edge\n");
        return Vec::new();
    };
    let boxn = boxes.len();
    if checkpath(boxn, boxes, pp_start, pp_end, ctx) {
        return Vec::new();
    }
    let mut polypoints: Vec<Pt> = vec![(0.0, 0.0); boxn * 8];
    let flip = boxn > 1 && boxes[0].ll.1 > boxes[1].ll.1;
    if flip {
        for b in boxes.iter_mut().take(boxn) {
            let v = b.ur.1;
            b.ur.1 = -1.0 * b.ll.1;
            b.ll.1 = -v;
        }
    }
    let mut pi = 0usize;
    if st.edge[realedge].tail != st.edge[realedge].head {
        for bi in 0..boxn {
            let mut prev = 0i32;
            let mut next = 0i32;
            if bi > 0 {
                prev = if boxes[bi].ll.1 > boxes[bi - 1].ll.1 {
                    -1
                } else {
                    1
                };
            }
            if bi + 1 < boxn {
                next = if boxes[bi + 1].ll.1 > boxes[bi].ll.1 {
                    1
                } else {
                    -1
                };
            }
            if prev != next {
                if next == -1 || prev == 1 {
                    polypoints[pi] = (boxes[bi].ll.0, boxes[bi].ur.1);
                    pi += 1;
                    polypoints[pi] = (boxes[bi].ll.0, boxes[bi].ll.1);
                    pi += 1;
                } else {
                    polypoints[pi] = (boxes[bi].ur.0, boxes[bi].ll.1);
                    pi += 1;
                    polypoints[pi] = (boxes[bi].ur.0, boxes[bi].ur.1);
                    pi += 1;
                }
            } else if prev == 0 {
                polypoints[pi] = (boxes[bi].ll.0, boxes[bi].ur.1);
                pi += 1;
                polypoints[pi] = (boxes[bi].ll.0, boxes[bi].ll.1);
                pi += 1;
            } else if !(prev == -1 && next == -1) {
                ctx.diagnostics.record(
                    DiagLevel::Err,
                    format!(
                        "in routesplines, illegal values of prev {} and next {}, line {}\n",
                        prev, next, 378
                    ),
                );
                return Vec::new();
            }
        }
        let mut bi = boxn;
        while bi > 0 {
            bi -= 1;
            let mut prev = 0i32;
            let mut next = 0i32;
            if bi + 1 < boxn {
                prev = if boxes[bi].ll.1 > boxes[bi + 1].ll.1 {
                    -1
                } else {
                    1
                };
            }
            if bi > 0 {
                next = if boxes[bi - 1].ll.1 > boxes[bi].ll.1 {
                    1
                } else {
                    -1
                };
            }
            if prev != next {
                if next == -1 || prev == 1 {
                    polypoints[pi] = (boxes[bi].ll.0, boxes[bi].ur.1);
                    pi += 1;
                    polypoints[pi] = (boxes[bi].ll.0, boxes[bi].ll.1);
                    pi += 1;
                } else {
                    polypoints[pi] = (boxes[bi].ur.0, boxes[bi].ll.1);
                    pi += 1;
                    polypoints[pi] = (boxes[bi].ur.0, boxes[bi].ur.1);
                    pi += 1;
                }
            } else if prev == 0 {
                polypoints[pi] = (boxes[bi].ur.0, boxes[bi].ll.1);
                pi += 1;
                polypoints[pi] = (boxes[bi].ur.0, boxes[bi].ur.1);
                pi += 1;
            } else if prev == -1 && next == -1 {
                polypoints[pi] = (boxes[bi].ur.0, boxes[bi].ll.1);
                pi += 1;
                polypoints[pi] = (boxes[bi].ur.0, boxes[bi].ur.1);
                pi += 1;
                polypoints[pi] = (boxes[bi].ll.0, boxes[bi].ur.1);
                pi += 1;
                polypoints[pi] = (boxes[bi].ll.0, boxes[bi].ll.1);
                pi += 1;
            } else {
                ctx.diagnostics.record(
                    DiagLevel::Err,
                    format!(
                        "in routesplines, illegal values of prev {} and next {}, line {}\n",
                        prev, next, 412
                    ),
                );
                return Vec::new();
            }
        }
    } else {
        let text = format!(
            "in routesplines, edge is a loop at {}\n",
            edge_node_name(st, g, st.edge[realedge].head)
        );
        ctx.diagnostics.record(DiagLevel::Err, text);
        return Vec::new();
    }
    if flip {
        for b in boxes.iter_mut().take(boxn) {
            let v = b.ur.1;
            b.ur.1 = -1.0 * b.ll.1;
            b.ll.1 = -v;
        }
        for p in polypoints.iter_mut().take(pi) {
            p.1 *= -1.0;
        }
    }
    for b in boxes.iter_mut().take(boxn) {
        b.ll.0 = INITIAL_LLX;
        b.ur.0 = INITIAL_URX;
    }
    let box_order = make_box_order(boxes, boxn);
    let poly: Vec<Pt> = polypoints[..pi].to_vec();
    let eps = [pp_start.p, pp_end.p];
    let pl = match pathplan::pshortestpath(&mut ctx.diagnostics, &poly, eps) {
        Ok(pl) => pl,
        Err(()) => {
            ctx.diagnostics
                .record(DiagLevel::Err, "in routesplines, Pshortestpath failed\n");
            return Vec::new();
        }
    };
    let spl: Vec<Pt> = if polyline {
        pathplan::make_polyline(&pl)
    } else {
        let edges: Vec<PEdge> = (0..poly.len()).map_collect(|i| PEdge {
            a: poly[i],
            b: poly[(i + 1) % poly.len()],
        });
        let mut evs = [(0.0f64, 0.0f64); 2];
        if pp_start.constrained {
            evs[0] = (pp_start.theta.cos(), pp_start.theta.sin());
        }
        if pp_end.constrained {
            evs[1] = (-pp_end.theta.cos(), -pp_end.theta.sin());
        }
        match pathplan::proutespline(&edges, &pl, evs, &mut st.route_scratch) {
            Ok(spl) => spl,
            Err(()) => {
                ctx.diagnostics
                    .record(DiagLevel::Err, "in routesplines, Proutespline failed\n");
                return Vec::new();
            }
        }
    };
    let pn = spl.len();
    let ps = spl;
    let mut unbounded = true;
    {
        let mut is_horizontal = pn > 0;
        for p in ps.iter().take(pn) {
            if (ps[0].1 - p.1).abs() > FUDGE {
                is_horizontal = false;
                break;
            }
        }
        let mut is_vertical = pn > 0;
        for p in ps.iter().take(pn) {
            if (ps[0].0 - p.0).abs() > FUDGE {
                is_vertical = false;
                break;
            }
        }
        if is_horizontal || is_vertical {
            for b in boxes.iter_mut().take(boxn) {
                b.ll.0 = ps[0].0;
                b.ur.0 = ps[0].0;
            }
            unbounded = false;
        }
    }
    let mut delta = INIT_DELTA;
    let mut loopcnt = 0;
    while unbounded && loopcnt < LOOP_TRIES {
        limit_boxes_ord(boxes, boxn, &ps, delta, Some(&box_order));
        let mut bi = 0usize;
        while bi < boxn {
            if boxes[bi].ll.0 == INITIAL_LLX || boxes[bi].ur.0 == INITIAL_URX {
                delta *= 2.0;
                break;
            }
            bi += 1;
        }
        if bi == boxn {
            unbounded = false;
        }
        loopcnt += 1;
    }
    if unbounded {
        let name = |v: VNodeId| edge_node_name(st, g, v);
        ctx.diagnostics.record(DiagLevel::Warn, format!("Unable to reclaim box space in spline routing for edge \"{}\" -> \"{}\". Something is probably seriously wrong.\n", name(st.edge[realedge].tail), name(st.edge[realedge].head)));
        let polyspl = pathplan::make_polyline(&pl);
        limit_boxes_ord(boxes, boxn, &polyspl, INIT_DELTA, Some(&box_order));
    }
    ps
}
// Dot edge paths stack boxes vertically, so their y intervals are monotonic in
// the common case. A sorted index turns each sample's box scan into two binary
// searches using the original floating predicates, keeping output bit-exact.
struct BoxOrder {
    order: Vec<u32>,
    monotonic: bool,
}
fn make_box_order(boxes: &[BoxF], boxn: usize) -> BoxOrder {
    let mut order: Vec<u32> = (0..boxn as u32).collect_vec();
    let mut monotonic = boxn >= 8;
    if monotonic {
        for b in boxes.iter().take(boxn) {
            if !b.ll.1.is_finite() || !b.ur.1.is_finite() {
                monotonic = false;
                break;
            }
        }
    }
    if monotonic {
        crate::common::sort::sort_by(&mut order, &mut |&a, &b| {
            boxes[a as usize].ll.1.total_cmp(&boxes[b as usize].ll.1)
        });
        let mut prev = f64::NEG_INFINITY;
        for &bi in &order {
            let ur = boxes[bi as usize].ur.1;
            if ur < prev {
                monotonic = false;
                break;
            }
            prev = ur;
        }
    }
    BoxOrder { order, monotonic }
}
#[cfg(test)]
fn limit_boxes(boxes: &mut [BoxF], boxn: usize, pps: &[Pt], delta: f64) {
    let ord = make_box_order(boxes, boxn);
    limit_boxes_ord(boxes, boxn, pps, delta, Some(&ord));
}
fn limit_boxes_ord(
    boxes: &mut [BoxF],
    boxn: usize,
    pps: &[Pt],
    delta: f64,
    ord: Option<&BoxOrder>,
) {
    let num_div = delta * boxn as f64;
    let mut splinepi = 0usize;
    let order = ord.filter(|o| o.monotonic).map(|o| o.order.as_slice());
    while splinepi + 3 < pps.len() {
        let mut si = 0.0f64;
        while si <= num_div {
            let t = si / num_div;
            let mut sp = [
                pps[splinepi],
                pps[splinepi + 1],
                pps[splinepi + 2],
                pps[splinepi + 3],
            ];
            sp[0].0 += t * (sp[1].0 - sp[0].0);
            sp[0].1 += t * (sp[1].1 - sp[0].1);
            sp[1].0 += t * (sp[2].0 - sp[1].0);
            sp[1].1 += t * (sp[2].1 - sp[1].1);
            sp[2].0 += t * (sp[3].0 - sp[2].0);
            sp[2].1 += t * (sp[3].1 - sp[2].1);
            sp[0].0 += t * (sp[1].0 - sp[0].0);
            sp[0].1 += t * (sp[1].1 - sp[0].1);
            sp[1].0 += t * (sp[2].0 - sp[1].0);
            sp[1].1 += t * (sp[2].1 - sp[1].1);
            sp[0].0 += t * (sp[1].0 - sp[0].0);
            sp[0].1 += t * (sp[1].1 - sp[0].1);
            if let Some(order) = order {
                let y = sp[0].1;
                let x = sp[0].0;
                let lo = order.partition_point(|&bi| !(y <= boxes[bi as usize].ur.1 + FUDGE));
                let hi = order.partition_point(|&bi| y >= boxes[bi as usize].ll.1 - FUDGE);
                if lo < hi {
                    for &bi in &order[lo..hi] {
                        let b = &mut boxes[bi as usize];
                        b.ll.0 = b.ll.0.min(x);
                        b.ur.0 = b.ur.0.max(x);
                    }
                }
            } else {
                for bi in 0..boxn {
                    if sp[0].1 <= boxes[bi].ur.1 + FUDGE && sp[0].1 >= boxes[bi].ll.1 - FUDGE {
                        boxes[bi].ll.0 = boxes[bi].ll.0.min(sp[0].0);
                        boxes[bi].ur.0 = boxes[bi].ur.0.max(sp[0].0);
                    }
                }
            }
            si += 1.0;
        }
        splinepi += 3;
    }
}
fn overlap(i0: f64, i1: f64, j0: f64, j1: f64) -> f64 {
    if i1 <= j0 {
        return 0.0;
    }
    if i0 >= j1 {
        return 0.0;
    }
    if i0 <= j0 && i1 >= j1 {
        return i1 - i0;
    }
    if j0 <= i0 && j1 >= i1 {
        return j1 - j0;
    }
    if j0 <= i0 && i0 <= j1 {
        return j1 - i0;
    }
    debug_assert!(
        j0 <= i1 && i1 <= j1,
        "routespl.c:621 assert(j0 <= i1 && i1 <= j1)"
    );
    i1 - j0
}
fn checkpath(
    boxn: usize,
    boxes: &mut [BoxF],
    pp_start: &mut Port,
    pp_end: &mut Port,
    ctx: &mut LayoutCtx,
) -> bool {
    let mut i = 0usize;
    for bi in 0..boxn {
        if (boxes[bi].ll.1 - boxes[bi].ur.1).abs() < 0.01 {
            continue;
        }
        if (boxes[bi].ll.0 - boxes[bi].ur.0).abs() < 0.01 {
            continue;
        }
        let b = boxes[bi];
        boxes[i] = b;
        i += 1;
    }
    let boxn = i;
    if boxn == 0 {
        ctx.diagnostics.record(
            DiagLevel::Err,
            "in checkpath, all bounding boxes are below threshold\n",
        );
        return true;
    }
    if boxes[0].ll.0 > boxes[0].ur.0 || boxes[0].ll.1 > boxes[0].ur.1 {
        ctx.diagnostics.record(
            DiagLevel::Err,
            "in checkpath, box 0 has LL coord > UR coord\n",
        );
        return true;
    }
    for bi in 0..boxn.saturating_sub(1) {
        {
            let (ba, bb) = (boxes[bi], boxes[bi + 1]);
            if bb.ll.0 > bb.ur.0 || bb.ll.1 > bb.ur.1 {
                ctx.diagnostics.record(
                    DiagLevel::Err,
                    format!("in checkpath, box {} has LL coord > UR coord\n", bi + 1),
                );
                return true;
            }
            let mut l = i32::from(ba.ur.0 < bb.ll.0);
            let mut r = i32::from(ba.ll.0 > bb.ur.0);
            let mut d = i32::from(ba.ur.1 < bb.ll.1);
            let mut u = i32::from(ba.ll.1 > bb.ur.1);
            let errs = l + r + d + u;
            if errs > 0 {
                let mut ba = ba;
                let mut bb = bb;
                let mut xy;
                if l == 1 {
                    xy = ba.ur.0;
                    ba.ur.0 = bb.ll.0;
                    bb.ll.0 = xy;
                    l = 0;
                } else if r == 1 {
                    xy = ba.ll.0;
                    ba.ll.0 = bb.ur.0;
                    bb.ur.0 = xy;
                    r = 0;
                } else if d == 1 {
                    xy = ba.ur.1;
                    ba.ur.1 = bb.ll.1;
                    bb.ll.1 = xy;
                    d = 0;
                } else if u == 1 {
                    xy = ba.ll.1;
                    ba.ll.1 = bb.ur.1;
                    bb.ur.1 = xy;
                    u = 0;
                }
                for _ in 0..(errs - 1) {
                    if l == 1 {
                        xy = (ba.ur.0 + bb.ll.0) / 2.0 + 0.5;
                        ba.ur.0 = xy;
                        bb.ll.0 = xy;
                        l = 0;
                    } else if r == 1 {
                        xy = (ba.ll.0 + bb.ur.0) / 2.0 + 0.5;
                        ba.ll.0 = xy;
                        bb.ur.0 = xy;
                        r = 0;
                    } else if d == 1 {
                        xy = (ba.ur.1 + bb.ll.1) / 2.0 + 0.5;
                        ba.ur.1 = xy;
                        bb.ll.1 = xy;
                        d = 0;
                    } else if u == 1 {
                        xy = (ba.ll.1 + bb.ur.1) / 2.0 + 0.5;
                        ba.ll.1 = xy;
                        bb.ur.1 = xy;
                        u = 0;
                    }
                }
                boxes[bi] = ba;
                boxes[bi + 1] = bb;
            }
            let (ba, bb) = (boxes[bi], boxes[bi + 1]);
            let xoverlap = overlap(ba.ll.0, ba.ur.0, bb.ll.0, bb.ur.0);
            let yoverlap = overlap(ba.ll.1, ba.ur.1, bb.ll.1, bb.ur.1);
            if xoverlap > 0.0 && yoverlap > 0.0 {
                let mut ba = ba;
                let mut bb = bb;
                if xoverlap < yoverlap {
                    if ba.ur.0 - ba.ll.0 > bb.ur.0 - bb.ll.0 {
                        if ba.ur.0 < bb.ur.0 {
                            ba.ur.0 = bb.ll.0;
                        } else {
                            ba.ll.0 = bb.ur.0;
                        }
                    } else {
                        if ba.ur.0 < bb.ur.0 {
                            bb.ll.0 = ba.ur.0;
                        } else {
                            bb.ur.0 = ba.ll.0;
                        }
                    }
                } else {
                    if ba.ur.1 - ba.ll.1 > bb.ur.1 - bb.ll.1 {
                        if ba.ur.1 < bb.ur.1 {
                            ba.ur.1 = bb.ll.1;
                        } else {
                            ba.ll.1 = bb.ur.1;
                        }
                    } else if ba.ur.1 < bb.ur.1 {
                        bb.ll.1 = ba.ur.1;
                    } else {
                        bb.ur.1 = ba.ll.1;
                    }
                }
                boxes[bi] = ba;
                boxes[bi + 1] = bb;
            }
        }
    }
    if pp_start.p.0 < boxes[0].ll.0
        || pp_start.p.0 > boxes[0].ur.0
        || pp_start.p.1 < boxes[0].ll.1
        || pp_start.p.1 > boxes[0].ur.1
    {
        pp_start.p.0 = pp_start.p.0.max(boxes[0].ll.0);
        pp_start.p.0 = pp_start.p.0.min(boxes[0].ur.0);
        pp_start.p.1 = pp_start.p.1.max(boxes[0].ll.1);
        pp_start.p.1 = pp_start.p.1.min(boxes[0].ur.1);
    }
    if pp_end.p.0 < boxes[boxn - 1].ll.0
        || pp_end.p.0 > boxes[boxn - 1].ur.0
        || pp_end.p.1 < boxes[boxn - 1].ll.1
        || pp_end.p.1 > boxes[boxn - 1].ur.1
    {
        pp_end.p.0 = pp_end.p.0.max(boxes[boxn - 1].ll.0);
        pp_end.p.0 = pp_end.p.0.min(boxes[boxn - 1].ur.0);
        pp_end.p.1 = pp_end.p.1.max(boxes[boxn - 1].ll.1);
        pp_end.p.1 = pp_end.p.1.min(boxes[boxn - 1].ur.1);
    }
    false
}
pub fn simple_spline_route(
    ctx: &mut LayoutCtx,
    tp: Pt,
    hp: Pt,
    poly: &[Pt],
    polyline: bool,
) -> Vec<Pt> {
    let eps = [tp, hp];
    let pl = match pathplan::pshortestpath(&mut ctx.diagnostics, poly, eps) {
        Ok(pl) => pl,
        Err(()) => return Vec::new(),
    };
    let spl = if polyline {
        pathplan::make_polyline(&pl)
    } else {
        let edges: Vec<PEdge> = (0..poly.len()).map_collect(|i| PEdge {
            a: poly[i],
            b: poly[(i + 1) % poly.len()],
        });
        let mut scratch = pathplan::RouteScratch::default();
        match pathplan::proutespline(&edges, &pl, [(0.0, 0.0); 2], &mut scratch) {
            Ok(spl) => spl,
            Err(()) => return Vec::new(),
        }
    };
    let _ = ctx;
    spl
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overlap_intervals() {
        assert_eq!(overlap(0.0, 10.0, 20.0, 30.0), 0.0);
        assert_eq!(overlap(20.0, 30.0, 0.0, 10.0), 0.0);
        assert_eq!(overlap(0.0, 30.0, 10.0, 20.0), 30.0);
        assert_eq!(overlap(10.0, 20.0, 0.0, 30.0), 30.0);
        assert_eq!(overlap(5.0, 15.0, 0.0, 10.0), 10.0 - 5.0);
        assert_eq!(overlap(0.0, 10.0, 5.0, 15.0), 10.0 - 5.0);
    }
    #[test]
    fn limit_boxes_grows_x() {
        let mut boxes = [
            BoxF {
                ll: (0.0, 0.0),
                ur: (10.0, 10.0),
            },
            BoxF {
                ll: (0.0, 10.0),
                ur: (10.0, 20.0),
            },
        ];
        let spl = [(-5.0, 15.0), (0.0, 15.0), (5.0, 15.0), (25.0, 15.0)];
        limit_boxes(&mut boxes, 2, &spl, 10.0);
        assert_eq!(boxes[0].ll.0, 0.0);
        assert_eq!(boxes[0].ur.0, 10.0);
        assert_eq!(boxes[1].ll.0, -5.0);
        assert_eq!(boxes[1].ur.0, 25.0);
    }
    #[test]
    fn routesplines_straight_two_box_path() {
        let mut st = DotState::new();
        st.routeinit = 1;
        st.node.push(Default::default());
        st.node.push(Default::default());
        st.n_real_nodes = 2;
        st.edge.push(crate::layout::dot::state::EdgeInfo {
            tail: 0,
            head: 1,
            edge_type: crate::layout::dot::state::NORMAL,
            ..Default::default()
        });
        st.n_real_edges = 1;
        let g = crate::cgraph::parser::parse_dot("digraph{a->b}").expect("parse");
        let mut boxes = vec![
            BoxF {
                ll: (-30.0, -30.0),
                ur: (10.0, -10.0),
            },
            BoxF {
                ll: (-10.0, 10.0),
                ur: (30.0, 30.0),
            },
        ];
        let mut start = Port::center();
        start.p = (0.0, -11.0);
        start.constrained = true;
        start.theta = -std::f64::consts::FRAC_PI_2;
        let mut end = Port::center();
        end.p = (0.0, 11.0);
        end.constrained = true;
        end.theta = std::f64::consts::FRAC_PI_2;
        let mut ctx = LayoutCtx::default();
        let ps = routesplines(
            &mut ctx,
            &mut st,
            &g,
            &mut start,
            &mut end,
            &mut boxes,
            Some(0),
        );
        assert_eq!(ps.len(), 4, "one spline segment: {ps:?}");
        assert_eq!(ps[0], (0.0, -11.0));
        assert_eq!(ps[3], (0.0, 11.0));
        for b in &boxes {
            assert_eq!(b.ll.0, 0.0);
            assert_eq!(b.ur.0, 0.0);
        }
        assert!(ctx.diagnostics.is_empty());
    }
    #[test]
    fn checkpath_reports_inverted_box() {
        let mut boxes = vec![BoxF {
            ll: (10.0, 0.0),
            ur: (0.0, 10.0),
        }];
        let mut start = Port::center();
        let mut end = Port::center();
        let mut ctx = LayoutCtx::default();
        assert!(checkpath(1, &mut boxes, &mut start, &mut end, &mut ctx));
        let recorded: Vec<String> = ctx.diagnostics.iter().map_collect(|d| d.text.clone());
        assert_eq!(
            recorded,
            vec!["in checkpath, box 0 has LL coord > UR coord\n".to_string()]
        );
    }
    #[test]
    fn routesplinesinit_nests() {
        let mut st = DotState::new();
        routesplinesinit(&mut st);
        assert_eq!(st.routeinit, 1);
        routesplinesinit(&mut st);
        assert_eq!(st.routeinit, 2);
        routesplinesterm(&mut st);
        assert_eq!(st.routeinit, 1);
        routesplinesterm(&mut st);
        assert_eq!(st.routeinit, 0);
    }
}
