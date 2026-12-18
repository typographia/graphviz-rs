//! Sequence diagram layout, ported from d2's `d2layouts/d2sequence`
//! (d2lang/d2 commit `01bc7ecdbdd04c13d6fe5df1967d2d9aa14ae579`, MPL-2.0;
//! this file is a derivative and stays under MPL-2.0 terms).
//!
//! Input subset: the graph's nodes are the actors in input order, its edges
//! are the messages in input order (a self loop is a self message).  d2's
//! notes, spans, groups and drawn lifeline edges are not modelled here.
//!
//! Placement follows d2: actors stand in one row bottom-aligned; the
//! horizontal step between neighbours is the widest of their half widths +
//! HORIZONTAL_PAD, MIN_ACTOR_DISTANCE, and the message labels distributed
//! over the ranks they span.  Messages are stacked downward: a normal
//! message is a horizontal line between actor centres, a self message is a
//! loop to the right; each consumes label height + the vertical step.
//! Message routes and label positions are handed to the neato geometry
//! stage via `supply_routes`.
use crate::cgraph::model::{AttrCat, Bezier, Graph, Spline};
use crate::layout::LayoutFailure;
use crate::layout::SuppliedRoutes;
use crate::layout::neato::router::RouterTables;
use std::collections::HashMap;

const HORIZONTAL_PAD: f64 = 40.0;
const LABEL_HORIZONTAL_PAD: f64 = 60.0;
const VERTICAL_PAD: f64 = 40.0;
const MIN_ACTOR_DISTANCE: f64 = 150.0;
const MIN_ACTOR_WIDTH: f64 = 100.0;
const SELF_MESSAGE_HORIZONTAL_TRAVEL: f64 = 80.0;
const MIN_MESSAGE_DISTANCE: f64 = 30.0;
const LABEL_PADDING: f64 = 4.0;

pub(crate) fn sequence_solve(
    g: &Graph,
    tables: &RouterTables,
    nlist: &[usize],
    pos_by_id: &mut [Vec<f64>],
) -> Result<(), LayoutFailure> {
    let n = nlist.len();
    if n == 0 {
        return Ok(());
    }
    let rank_of: HashMap<usize, usize> = nlist.iter().enumerate().map(|(i, &id)| (id, i)).collect();
    // Actor dimensions (points); actors below the minimum width are widened.
    let mut w = Vec::with_capacity(n);
    let mut h = Vec::with_capacity(n);
    let mut max_h = 0.0f64;
    for &id in nlist {
        let dims = &tables.nodes[id].dims;
        let aw = dims.width.max(MIN_ACTOR_WIDTH);
        let ah = dims.height;
        w.push(aw);
        h.push(ah);
        max_h = max_h.max(ah);
    }
    // Messages: edges with both endpoints among the actors.
    struct Msg {
        ei: usize,
        src: usize,
        dst: usize,
        lw: f64,
        lh: f64,
        has_label: bool,
    }
    let mut msgs: Vec<Msg> = Vec::new();
    for (ei, e) in g.edges.iter().enumerate() {
        let (Some(&src), Some(&dst)) = (rank_of.get(&e.tail), rank_of.get(&e.head)) else {
            continue;
        };
        let label = tables.edge_labels.get(ei).and_then(|r| r.label.as_ref());
        let (lw, lh) = label.map(|l| l.dimen).unwrap_or((0.0, 0.0));
        let has_label = label.is_some_and(|l| !l.text.is_empty());
        msgs.push(Msg {
            ei,
            src,
            dst,
            lw,
            lh,
            has_label,
        });
    }
    // Horizontal steps between adjacent actors.
    let mut steps = vec![0.0f64; n.saturating_sub(1)];
    for r in 0..steps.len() {
        steps[r] = ((w[r] + w[r + 1]) / 2.0 + HORIZONTAL_PAD).max(MIN_ACTOR_DISTANCE);
    }
    for m in &msgs {
        let diff = m.src.abs_diff(m.dst);
        if diff != 0 {
            let distributed = m.lw / diff as f64;
            for step in steps
                .iter_mut()
                .take(m.src.max(m.dst))
                .skip(m.src.min(m.dst))
            {
                *step = step.max(distributed + LABEL_HORIZONTAL_PAD);
            }
        } else if m.src < steps.len() {
            steps[m.src] = steps[m.src].max(m.lw + LABEL_PADDING * 4.0);
        }
    }
    let mut cx = vec![0.0f64; n];
    cx[0] = w[0] / 2.0;
    for r in 0..steps.len() {
        cx[r + 1] = cx[r] + steps[r];
    }
    // Messages stacked below the actors.
    let y_step = MIN_MESSAGE_DISTANCE + VERTICAL_PAD;
    let actor_y = |r: usize| max_h - h[r] / 2.0;
    let mut offset = max_h + y_step;
    struct Route {
        ei: usize,
        pts: Vec<(f64, f64)>,
        label: Option<(f64, f64)>,
    }
    let mut routes: Vec<Route> = Vec::with_capacity(msgs.len());
    for m in &msgs {
        let start_x = cx[m.src];
        let end_x = cx[m.dst];
        if m.src == m.dst {
            let mid_x =
                start_x + SELF_MESSAGE_HORIZONTAL_TRAVEL.max(m.lw / 2.0 + LABEL_PADDING * 2.0);
            let start_y = offset;
            let end_y = start_y + m.lh.max(MIN_MESSAGE_DISTANCE) * 1.5;
            routes.push(Route {
                ei: m.ei,
                pts: vec![
                    (start_x, start_y),
                    (mid_x, start_y),
                    (mid_x, end_y),
                    (end_x, end_y),
                ],
                label: m
                    .has_label
                    .then(|| ((start_x + mid_x) / 2.0, (start_y + end_y) / 2.0)),
            });
            offset = end_y + y_step;
        } else {
            let y = offset + m.lh / 2.0;
            routes.push(Route {
                ei: m.ei,
                pts: vec![(start_x, y), (end_x, y)],
                label: m.has_label.then(|| ((start_x + end_x) / 2.0, y)),
            });
            offset = y + m.lh / 2.0 + y_step;
        }
    }
    // Bounds of actors and routes, then centre on the origin and flip y.
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for r in 0..n {
        min_x = min_x.min(cx[r] - w[r] / 2.0);
        max_x = max_x.max(cx[r] + w[r] / 2.0);
        let top = max_h - h[r];
        min_y = min_y.min(top);
        max_y = max_y.max(top + h[r]);
    }
    for r in &routes {
        for &(x, y) in &r.pts {
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
    }
    if let Some(last) = routes.last() {
        max_y = max_y.max(last.pts.last().map(|p| p.1).unwrap_or(max_y) + y_step);
    }
    let mid_x = (min_x + max_x) / 2.0;
    let mid_y = (min_y + max_y) / 2.0;
    let to_gv = |p: (f64, f64)| (p.0 - mid_x, mid_y - p.1);
    let pt = crate::common::shape::POINTS_PER_INCH;
    for r in 0..n {
        let p = to_gv((cx[r], actor_y(r)));
        pos_by_id[r][0] = p.0 / pt;
        pos_by_id[r][1] = p.1 / pt;
    }
    let n_edges = g.edges.len();
    let mut splines: Vec<Option<Spline>> = vec![None; n_edges];
    let mut label_pos: Vec<Option<(f64, f64)>> = vec![None; n_edges];
    let mut label_set = vec![false; n_edges];
    for r in &routes {
        let pts: Vec<(f64, f64)> = r.pts.iter().map(|&p| to_gv(p)).collect();
        let mut lo = (f64::MAX, f64::MAX);
        let mut hi = (f64::MIN, f64::MIN);
        for &(x, y) in &pts {
            lo = (lo.0.min(x), lo.1.min(y));
            hi = (hi.0.max(x), hi.1.max(y));
        }
        // Graphviz splines are cubic segments: 1 + 3n points, so each
        // straight polyline edge becomes colinear cubic control points.
        let mut cubic: Vec<(f64, f64)> = vec![pts[0]];
        for seg in pts.windows(2) {
            let (a, b) = (seg[0], seg[1]);
            cubic.push((a.0 + (b.0 - a.0) / 3.0, a.1 + (b.1 - a.1) / 3.0));
            cubic.push((a.0 + 2.0 * (b.0 - a.0) / 3.0, a.1 + 2.0 * (b.1 - a.1) / 3.0));
            cubic.push(b);
        }
        splines[r.ei] = Some(Spline {
            list: vec![Bezier {
                list: cubic,
                sflag: 0,
                eflag: 0,
                sp: (0.0, 0.0),
                ep: (0.0, 0.0),
            }],
            bb: (lo, hi),
        });
        if let Some(lp) = r.label {
            label_pos[r.ei] = Some(to_gv(lp));
            label_set[r.ei] = true;
        }
    }
    let _ = g.attr(&[], AttrCat::Graph, "sequence");
    crate::layout::supply_routes(SuppliedRoutes {
        splines,
        edge_label_pos: label_pos,
        edge_label_set: label_set,
        edge_xlabel_pos: None,
        edge_xlabel_set: None,
        head_label_pos: None,
        head_label_set: None,
        tail_label_pos: None,
        tail_label_set: None,
        clusters: None,
    });
    Ok(())
}
