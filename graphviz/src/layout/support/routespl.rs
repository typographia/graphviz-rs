//! `lib/common/routespl.c` (1042 lines) — the box-path router: `routesplines`
//! (routespl.c:598) / `routepolylines` (:602) turn a `path`'s box list into
//! a control-point list by (1) welding the boxes into a polygon
//! (`checkpath` :635 first repairs it), (2) `Pshortestpath` across the
//! polygon, (3) `Proutespline` (or `make_polyline`) and (4) the
//! `limitBoxes` (:238) box-space reclamation the callers' `recover_slack`
//! then reads.  `simpleSplineRoute` (:174) is the flat-label detour twin.
//!
//! # NULL contract (the brief's bridge constraint v)
//!
//! Every C `return NULL` here sets `*npoints = 0`; the port returns
//! `vec![]` — an empty route is a *skip* at the callers
//! (`dotsplines.c:1415-1418` frees and returns), never a failure.  The
//! `agerrorf` sites record on [`LayoutCtx::diagnostics`] first (DEV-009
//! class 1 — C falls out of the function, the caller carries on).
//!
//! # C statics and process globals
//!
//! * `nedges`/`nboxes`/`routeinit` (routespl.c:32-35) feed only the
//!   `routesplinesterm` GV_DEBUG print (:234-235, the T2-R1 unported trace
//!   channel); they ride [`crate::layout::dot::state::DotState`] fields per
//!   the T5-R16 no-statics ruling, so the aux-graph recursion's
//!   `++routeinit` re-entry (routespl.c:220) keeps its nesting semantics.
//! * `printpath` (:758-771) and the `errs > 0 && Verbose` fprintf (:670-674)
//!   are raw stderr dumps on repair paths, not `agerr` records — not
//!   carried (the accepted corpus never reaches them; the box repair
//!   itself IS transcribed).
//! * `#ifdef DEBUG` printboxes/psprint* (:39-171) and the `debugleveln`
//!   gates (:324-330, :456-461, :489-494, :585-591) are not compiled into
//!   the reference build — nothing to port.  This is also why
//!   `ND_showboxes`/`ED_showboxes`/`GD_showboxes` have **no** reader on
//!   the routing path in 16.1.0 (the brief's constraint vi reads an older
//!   tree: every showboxes reader in routespl.c/splines.c/dotsplines.c
//!   sits inside `#ifdef DEBUG`).

use crate::cgraph::model::{Graph, Pt};
use crate::common::shape::Port;
use crate::layout::dot::state::{BoxF, DotState, EdgeIx, VNodeId};
use crate::layout::support::pathplan::{self, PEdge};
use crate::layout::{DiagLevel, LayoutCtx};

/// routespl.c:276.
const INIT_DELTA: f64 = 10.0;
/// routespl.c:277 — number of times to try to limit the boxes again.
const LOOP_TRIES: i32 = 15;
/// routespl.c:266 — the sampling fudge (`#define FUDGE .0001`, file-scope
/// from its definition point, so the horizontal/vertical tests at :512/:526
/// read the same constant).
const FUDGE: f64 = 0.0001;
/// routespl.c:442-443 — the "uninitialized" box-x sentinels.
const INITIAL_LLX: f64 = f64::MAX;
const INITIAL_URX: f64 = -f64::MAX;

/// `routesplinesinit` (routespl.c:218-229) — data initialized once until
/// the matching `routesplinesterm`, so the aux-graph recursion nests.
/// C returns 0 always (the `if (routesplinesinit()) return 0;` at
/// dotsplines.c:272-273 is dead as-built — `start_timer` cannot fail).
pub fn routesplinesinit(st: &mut DotState) {
    st.routeinit += 1;
    if st.routeinit > 1 {
        return;
    }
    st.route_nedges = 0;
    st.route_nboxes = 0;
    // if (Verbose) start_timer(); — the elapsed time feeds only the
    // routesplinesterm GV_DEBUG trace
}

/// `routesplinesterm` (routespl.c:231-236) — the matching decrement; the
/// GV_DEBUG print is the unported trace channel.
pub fn routesplinesterm(st: &mut DotState) {
    st.routeinit -= 1;
    if st.routeinit > 0 {
        return;
    }
    // GV_DEBUG("routesplines: %d edges, %zu boxes %.2f sec", …)
}

/// `routesplines` (routespl.c:598-600).
#[allow(clippy::too_many_arguments)]
pub fn routesplines(
    ctx: &mut LayoutCtx,
    st: &mut DotState,
    g: &Graph,
    pp_start: &mut Port,
    pp_end: &mut Port,
    boxes: &mut Vec<BoxF>,
    data: Option<EdgeIx>,
) -> Vec<Pt> {
    routesplines_(ctx, st, g, pp_start, pp_end, boxes, data, false)
}

/// `routepolylines` (routespl.c:602-604).
#[allow(clippy::too_many_arguments)]
pub fn routepolylines(
    ctx: &mut LayoutCtx,
    st: &mut DotState,
    g: &Graph,
    pp_start: &mut Port,
    pp_end: &mut Port,
    boxes: &mut Vec<BoxF>,
    data: Option<EdgeIx>,
) -> Vec<Pt> {
    routesplines_(ctx, st, g, pp_start, pp_end, boxes, data, true)
}

/// `agnameof(agtail(realedge))`/`agnameof(aghead(realedge))` — real nodes
/// print the model name, virtual nodes glibc's `(null)`
/// (conc.rs's `arena_node_name` precedent).
fn edge_node_name(st: &DotState, g: &Graph, v: VNodeId) -> String {
    if v < st.n_real_nodes {
        g.node(v).name.clone()
    } else {
        "(null)".to_string()
    }
}

/// `routesplines_` (routespl.c:294-596).
#[allow(clippy::too_many_arguments)]
fn routesplines_(
    ctx: &mut LayoutCtx,
    st: &mut DotState,
    g: &Graph,
    pp_start: &mut Port,
    pp_end: &mut Port,
    boxes: &mut Vec<BoxF>,
    data: Option<EdgeIx>,
    polyline: bool,
) -> Vec<Pt> {
    // nedges++; nboxes += pp->nbox; (routespl.c:306-307 — the term-print
    // counters)
    st.route_nedges += 1;
    st.route_nboxes += boxes.len();

    // for (realedge = pp->data; realedge && ED_edge_type(realedge) != NORMAL;
    //      realedge = ED_to_orig(realedge));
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

    // vertices of polygon defined by boxes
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
        // I assume that the path goes either down only or up - right - down
        for bi in 0..boxn {
            let mut prev = 0i32;
            let mut next = 0i32;
            if bi > 0 {
                prev = if boxes[bi].ll.1 > boxes[bi - 1].ll.1 { -1 } else { 1 };
            }
            if bi + 1 < boxn {
                next = if boxes[bi + 1].ll.1 > boxes[bi].ll.1 { 1 } else { -1 };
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
                // single box
                polypoints[pi] = (boxes[bi].ll.0, boxes[bi].ur.1);
                pi += 1;
                polypoints[pi] = (boxes[bi].ll.0, boxes[bi].ll.1);
                pi += 1;
            } else if !(prev == -1 && next == -1) {
                let text = format!(
                    "in routesplines, illegal values of prev {} and next {}, line {}\n",
                    prev, next, 378
                );
                ctx.diagnostics.record(DiagLevel::Err, text);
                return Vec::new();
            }
        }
        let mut bi = boxn;
        while bi > 0 {
            bi -= 1;
            let mut prev = 0i32;
            let mut next = 0i32;
            if bi + 1 < boxn {
                prev = if boxes[bi].ll.1 > boxes[bi + 1].ll.1 { -1 } else { 1 };
            }
            if bi > 0 {
                next = if boxes[bi - 1].ll.1 > boxes[bi].ll.1 { 1 } else { -1 };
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
                // single box
                polypoints[pi] = (boxes[bi].ur.0, boxes[bi].ll.1);
                pi += 1;
                polypoints[pi] = (boxes[bi].ur.0, boxes[bi].ur.1);
                pi += 1;
            } else if prev == -1 && next == -1 {
                // it went badly, e.g. degenerate box in boxlist — the error
                // arm C shares this branch with (routespl.c:409-423): the
                // guard passed means C pushes the four-point closure
                polypoints[pi] = (boxes[bi].ur.0, boxes[bi].ll.1);
                pi += 1;
                polypoints[pi] = (boxes[bi].ur.0, boxes[bi].ur.1);
                pi += 1;
                polypoints[pi] = (boxes[bi].ll.0, boxes[bi].ur.1);
                pi += 1;
                polypoints[pi] = (boxes[bi].ll.0, boxes[bi].ll.1);
                pi += 1;
            } else {
                let text = format!(
                    "in routesplines, illegal values of prev {} and next {}, line {}\n",
                    prev, next, 412
                );
                ctx.diagnostics.record(DiagLevel::Err, text);
                // for correctness sake, it's best to just stop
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
        let edges: Vec<PEdge> = (0..poly.len())
            .map(|i| PEdge {
                a: poly[i],
                b: poly[(i + 1) % poly.len()],
            })
            .collect();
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
    let ps = spl.clone();

    // does the spline go straight left/right?  straight up/down?  If so the
    // limitBoxes loop would not converge, but the outcome is trivial
    // (routespl.c:508-546; the two GV_INFO notes are the unported trace)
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
        limit_boxes(boxes, boxn, &ps, delta);

        // The following check is necessary because if a box is not very
        // high, it is possible that the sampling above might miss it
        // (routespl.c:553-570, bug 456).  The fp equality tests detect
        // "changed since initialization" only.
        let mut bi = 0usize;
        while bi < boxn {
            if boxes[bi].ll.0 == INITIAL_LLX || boxes[bi].ur.0 == INITIAL_URX {
                delta *= 2.0; // try again with a finer interval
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
        // Either an extremely short, even degenerate, box, or some failure
        // with the path planner (routespl.c:571-581)
        let name = |v: VNodeId| edge_node_name(st, g, v);
        ctx.diagnostics.record(
            DiagLevel::Warn,
            format!(
                "Unable to reclaim box space in spline routing for edge \"{}\" -> \"{}\". Something is probably seriously wrong.\n",
                name(st.edge[realedge].tail),
                name(st.edge[realedge].head)
            ),
        );
        let polyspl = pathplan::make_polyline(&pl);
        limit_boxes(boxes, boxn, &polyspl, INIT_DELTA);
    }

    ps
}

/// `limitBoxes` (routespl.c:238-274) — sample the spline and grow every
/// box's x-extent to cover it.
fn limit_boxes(boxes: &mut [BoxF], boxn: usize, pps: &[Pt], delta: f64) {
    let num_div = delta * boxn as f64;

    let mut splinepi = 0usize;
    while splinepi + 3 < pps.len() {
        let mut si = 0.0f64;
        while si <= num_div {
            let t = si / num_div;
            let mut sp = [pps[splinepi], pps[splinepi + 1], pps[splinepi + 2], pps[splinepi + 3]];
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
            for bi in 0..boxn {
                // this tested ok on 64bit machines, but on 32bit we need
                // this FUDGE or graphs/directed/records.gv fails
                if sp[0].1 <= boxes[bi].ur.1 + FUDGE && sp[0].1 >= boxes[bi].ll.1 - FUDGE {
                    boxes[bi].ll.0 = boxes[bi].ll.0.min(sp[0].0);
                    boxes[bi].ur.0 = boxes[bi].ur.0.max(sp[0].0);
                }
            }
            si += 1.0;
        }
        splinepi += 3;
    }
}

/// `overlap` (routespl.c:606-623) — the length of the overlap of two
/// intervals.  The trailing `assert` is live in the reference build.
fn overlap(i0: f64, i1: f64, j0: f64, j1: f64) -> f64 {
    if i1 <= j0 {
        return 0.0;
    }
    if i0 >= j1 {
        return 0.0;
    }
    // does the first interval subsume the second?
    if i0 <= j0 && i1 >= j1 {
        return i1 - i0;
    }
    // does the second interval subsume the first?
    if j0 <= i0 && j1 >= i1 {
        return j1 - j0;
    }
    if j0 <= i0 && i0 <= j1 {
        return j1 - i0;
    }
    debug_assert!(j0 <= i1 && i1 <= j1, "routespl.c:621 assert(j0 <= i1 && i1 <= j1)");
    i1 - j0
}

/// `checkpath` (routespl.c:635-756) — repair minor errors in the boxpath.
/// Returns 1 on failure, 0 on success (the port's bool = the failure).
/// The compaction writes into `boxes` in place and keeps using the LOCAL
/// `boxn`; `pp->nbox` (the Vec length) is NOT updated — the stale tail is
/// read by the polygon build and the limit pass exactly as C reads it
/// (routespl.c:641-649 vs the caller's `boxn = pp->nbox` at :318).
fn checkpath(
    boxn: usize,
    boxes: &mut [BoxF],
    pp_start: &mut Port,
    pp_end: &mut Port,
    ctx: &mut LayoutCtx,
) -> bool {
    // remove degenerate boxes.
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

    if boxes[0].ll.0 > boxes[0].ur.0 || boxes[0].ll.1 > boxes[0].ur.1 {
        ctx.diagnostics
            .record(DiagLevel::Err, "in checkpath, box 0 has LL coord > UR coord\n");
        // printpath(thepath) — the raw stderr dump (module docs)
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
                // C: `if (errs > 0 && Verbose) fprintf(...)` — the trace half
                // is not carried; the repair below is.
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
            // check for overlapping boxes
            let xoverlap = overlap(ba.ll.0, ba.ur.0, bb.ll.0, bb.ur.0);
            let yoverlap = overlap(ba.ll.1, ba.ur.1, bb.ll.1, bb.ur.1);
            if xoverlap > 0.0 && yoverlap > 0.0 {
                let mut ba = ba;
                let mut bb = bb;
                if xoverlap < yoverlap {
                    if ba.ur.0 - ba.ll.0 > bb.ur.0 - bb.ll.0 {
                        // take space from ba
                        if ba.ur.0 < bb.ur.0 {
                            ba.ur.0 = bb.ll.0;
                        } else {
                            ba.ll.0 = bb.ur.0;
                        }
                    } else {
                        // take space from bb
                        if ba.ur.0 < bb.ur.0 {
                            bb.ll.0 = ba.ur.0;
                        } else {
                            bb.ur.0 = ba.ll.0;
                        }
                    }
                } else {
                    // symmetric for y coords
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

/// `simpleSplineRoute` (routespl.c:174-212) — route an edge from tp to hp
/// inside a simple (ccw) polygon.  `Err(())`-shaped NULLs are the empty
/// Vec per the module-docs contract.
pub fn simple_spline_route(ctx: &mut LayoutCtx, tp: Pt, hp: Pt, poly: &[Pt], polyline: bool) -> Vec<Pt> {
    let eps = [tp, hp];
    let pl = match pathplan::pshortestpath(&mut ctx.diagnostics, poly, eps) {
        Ok(pl) => pl,
        Err(()) => return Vec::new(),
    };

    let spl = if polyline {
        pathplan::make_polyline(&pl)
    } else {
        // polygon edges passed to Proutespline
        let edges: Vec<PEdge> = (0..poly.len())
            .map(|i| PEdge {
                a: poly[i],
                b: poly[(i + 1) % poly.len()],
            })
            .collect();
        // no DotState in reach (the flat-label detour's own scratch; this
        // path is cold next to dot's per-edge spline routing)
        let mut scratch = pathplan::RouteScratch::default();
        match pathplan::proutespline(&edges, &pl, [(0.0, 0.0); 2], &mut scratch) {
            Ok(spl) => spl,
            Err(()) => return Vec::new(),
        }
    };
    let _ = ctx;
    // C's `calloc` failure arm (routespl.c:203-206) is unreachable here
    spl
}

// ---------------------------------------------------------------------------
// unit pins — hand-built cases against C behavior read off the sources
// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;

    /// routespl.c:606-623 — the overlap interval arithmetic, including the
    /// subsumption arms.
    #[test]
    fn overlap_intervals() {
        assert_eq!(overlap(0.0, 10.0, 20.0, 30.0), 0.0); // disjoint
        assert_eq!(overlap(20.0, 30.0, 0.0, 10.0), 0.0);
        assert_eq!(overlap(0.0, 30.0, 10.0, 20.0), 30.0); // first subsumes
        assert_eq!(overlap(10.0, 20.0, 0.0, 30.0), 30.0); // second subsumes
        assert_eq!(overlap(5.0, 15.0, 0.0, 10.0), 10.0 - 5.0); // tail overlap
        assert_eq!(overlap(0.0, 10.0, 5.0, 15.0), 10.0 - 5.0); // head overlap
    }

    /// routespl.c:238-274 — limitBoxes grows the x-extent of every box the
    /// sampled spline's y-range touches.
    #[test]
    fn limit_boxes_grows_x() {
        let mut boxes = [
            BoxF { ll: (0.0, 0.0), ur: (10.0, 10.0) },
            BoxF { ll: (0.0, 10.0), ur: (10.0, 20.0) },
        ];
        // a horizontal spline through y = 15, x from -5 to 25
        let spl = [(-5.0, 15.0), (0.0, 15.0), (5.0, 15.0), (25.0, 15.0)];
        limit_boxes(&mut boxes, 2, &spl, 10.0);
        // box 0 (y 0..10) is untouched by samples at y = 15
        assert_eq!(boxes[0].ll.0, 0.0);
        assert_eq!(boxes[0].ur.0, 10.0);
        // box 1 covers the whole span
        assert_eq!(boxes[1].ll.0, -5.0);
        assert_eq!(boxes[1].ur.0, 25.0);
    }

    /// routespl.c:598 + :294-… — a two-rank straight box path routes the
    /// spline inside the boxes and reclaims the box x-extents.
    #[test]
    fn routesplines_straight_two_box_path() {
        let mut st = DotState::new();
        st.routeinit = 1; // routesplinesinit already ran (dotsplines.c:272)
        // the pp->data edge routesplines_ resolves (bridge constraint ii)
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
        // staggered x so the welded polygon has no collinear triples (a
        // perfectly aligned stack triangulates to nothing and C's
        // Pshortestpath then fails it: prerror + "not in any triangle")
        let mut boxes = vec![
            BoxF { ll: (-30.0, -30.0), ur: (10.0, -10.0) },
            BoxF { ll: (-10.0, 10.0), ur: (30.0, 30.0) },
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
        let ps = routesplines(&mut ctx, &mut st, &g, &mut start, &mut end, &mut boxes, Some(0));
        assert_eq!(ps.len(), 4, "one spline segment: {ps:?}");
        assert_eq!(ps[0], (0.0, -11.0));
        assert_eq!(ps[3], (0.0, 11.0));
        // the vertical spline keeps x = 0 through both boxes and the boxes
        // reclaim to that line
        for b in &boxes {
            assert_eq!(b.ll.0, 0.0);
            assert_eq!(b.ur.0, 0.0);
        }
        // no diagnostics on this clean path
        assert!(ctx.diagnostics.is_empty());
    }

    /// routespl.c:346/:426-429 — a self-edge path fails with C's loop error
    /// text (the realedge walk needs the edge record, so drive the
    /// polygon-build error through a single-box path with tail == head —
    /// the port records the same literal and returns the empty route).
    #[test]
    fn checkpath_reports_inverted_box() {
        let mut boxes = vec![BoxF { ll: (10.0, 0.0), ur: (0.0, 10.0) }];
        let mut start = Port::center();
        let mut end = Port::center();
        let mut ctx = LayoutCtx::default();
        assert!(checkpath(1, &mut boxes, &mut start, &mut end, &mut ctx));
        let recorded: Vec<String> = ctx.diagnostics.iter().map(|d| d.text.clone()).collect();
        assert_eq!(
            recorded,
            vec!["in checkpath, box 0 has LL coord > UR coord\n".to_string()]
        );
    }

    /// routespl.c:218-236 — the init/term nesting on the state fields.
    #[test]
    fn routesplinesinit_nests() {
        let mut st = DotState::new();
        routesplinesinit(&mut st);
        assert_eq!(st.routeinit, 1);
        routesplinesinit(&mut st); // the aux-graph re-entry
        assert_eq!(st.routeinit, 2);
        routesplinesterm(&mut st);
        assert_eq!(st.routeinit, 1);
        routesplinesterm(&mut st);
        assert_eq!(st.routeinit, 0);
    }
}
