//! ELK packing engines (reference semantics: ELK / elkjs 0.12.0).
//!
//! Six deterministic placement engines share the neato scaffold:
//!
//! - `elk.box`: shelf rows wrapped near-square, input order;
//! - `elk.fixed`: keeps each node's `pos` attribute (0 when absent);
//! - `elk.random`: deterministic LCG scatter in a square;
//! - `elk.spore-overlap`: iterative axis separation of overlapping boxes,
//!   seeded from node positions or a grid when no position is given;
//! - `elk.spore-compaction`: pulls the separated layout toward the centroid
//!   while keeping boxes non-overlapping;
//! - `elk.rectangle-packing`: shelf pack sorted by height into a near-square.
//!
//! All solvers work in inches (the neato state coordinate space) and, except
//! for `elk.fixed`, center the packed bounding box on the origin.
use crate::cgraph::model::{AttrCat, Graph};
use crate::common::shape::{
    DEFAULT_NODE_HEIGHT, DEFAULT_NODE_WIDTH, MIN_NODE_HEIGHT, MIN_NODE_WIDTH, POINTS_PER_INCH,
    text::late_double_node,
};
use crate::common::strconv::{c_strtod, c_strtol};
use crate::layout::LayoutFailure;
use crate::layout::neato::state::Scope;

const DEFAULT_SPACING_PT: f64 = 20.0;
const EPS: f64 = 1e-12;
const MAX_SEPARATION_PASSES: usize = 50_000;

fn option_f64(g: &Graph, name: &str, dflt: f64) -> f64 {
    match g.attr(&[], AttrCat::Graph, name) {
        Some(raw) if !raw.is_empty() => match c_strtod(raw) {
            Some((v, _)) if v.is_finite() => v,
            _ => dflt,
        },
        _ => dflt,
    }
}

fn option_i64(g: &Graph, name: &str, dflt: i64) -> i64 {
    match g.attr(&[], AttrCat::Graph, name) {
        Some(raw) if !raw.is_empty() => c_strtol(raw).unwrap_or(dflt),
        _ => dflt,
    }
}

/// Separation between boxes in inches. `elk.spacing.nodeNode` is in points
/// (ELK's default is 20), matching graphviz's point-based layout inputs.
fn gap_inches(g: &Graph) -> f64 {
    option_f64(g, "elk.spacing.nodeNode", DEFAULT_SPACING_PT).max(0.0) / POINTS_PER_INCH
}

fn aspect_ratio(g: &Graph) -> f64 {
    let r = option_f64(g, "elk.aspectRatio", 1.0);
    if r.is_finite() && r > 0.0 {
        r.clamp(0.01, 100.0)
    } else {
        1.0
    }
}

fn node_sizes(g: &Graph, nlist: &[usize]) -> (Vec<f64>, Vec<f64>) {
    let mut w = Vec::with_capacity(nlist.len());
    let mut h = Vec::with_capacity(nlist.len());
    for &id in nlist {
        let width = late_double_node(g, id, "width", DEFAULT_NODE_WIDTH, MIN_NODE_WIDTH);
        let height = late_double_node(g, id, "height", DEFAULT_NODE_HEIGHT, MIN_NODE_HEIGHT);
        w.push(if width.is_finite() {
            width.max(0.0)
        } else {
            DEFAULT_NODE_WIDTH
        });
        h.push(if height.is_finite() {
            height.max(0.0)
        } else {
            DEFAULT_NODE_HEIGHT
        });
    }
    (w, h)
}

fn recenter(pos: &mut [(f64, f64)], w: &[f64], h: &[f64]) {
    if pos.is_empty() {
        return;
    }
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for i in 0..pos.len() {
        let (x, y) = pos[i];
        min_x = min_x.min(x - w[i] / 2.0);
        max_x = max_x.max(x + w[i] / 2.0);
        min_y = min_y.min(y - h[i] / 2.0);
        max_y = max_y.max(y + h[i] / 2.0);
    }
    let cx = (min_x + max_x) / 2.0;
    let cy = (min_y + max_y) / 2.0;
    if cx.is_finite() && cy.is_finite() {
        for p in pos.iter_mut() {
            p.0 -= cx;
            p.1 -= cy;
        }
    }
}

/// Greedy shelf placement in the given order. Rows go downward in y, and
/// each row is vertically centered on its tallest box so boxes in adjacent
/// rows never overlap.
fn shelf_layout(order: &[usize], w: &[f64], h: &[f64], gap: f64, target: f64) -> Vec<(f64, f64)> {
    let n = order.len();
    let mut pos = vec![(0.0f64, 0.0f64); n];
    let mut top = 0.0f64;
    let mut start = 0usize;
    while start < n {
        let mut end = start;
        let mut row_w = 0.0f64;
        let mut row_h = 0.0f64;
        while end < n {
            let o = order[end];
            let add = if end == start { w[o] } else { gap + w[o] };
            if end > start && row_w + add > target + EPS {
                break;
            }
            row_w += add;
            row_h = row_h.max(h[o]);
            end += 1;
        }
        let row_center_y = top - row_h / 2.0;
        let mut x = 0.0f64;
        for &o in &order[start..end] {
            pos[o] = (x + w[o] / 2.0, row_center_y);
            x += w[o] + gap;
        }
        top -= row_h + gap;
        start = end;
    }
    pos
}

fn shelf_bbox(pos: &[(f64, f64)], w: &[f64], h: &[f64]) -> (f64, f64) {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for i in 0..pos.len() {
        let (x, y) = pos[i];
        min_x = min_x.min(x - w[i] / 2.0);
        max_x = max_x.max(x + w[i] / 2.0);
        min_y = min_y.min(y - h[i] / 2.0);
        max_y = max_y.max(y + h[i] / 2.0);
    }
    (max_x - min_x, max_y - min_y)
}

/// Try every natural row-break width and keep the shelf layout whose aspect
/// ratio is closest to the requested one.
fn shelf_best(order: &[usize], w: &[f64], h: &[f64], gap: f64, aspect: f64) -> Vec<(f64, f64)> {
    let n = order.len();
    let mut best: Vec<(f64, f64)> = Vec::new();
    let mut best_score = f64::INFINITY;
    let mut row_w = 0.0;
    for k in 1..=n {
        let o = order[k - 1];
        row_w += if k == 1 { w[o] } else { gap + w[o] };
        let pos = shelf_layout(order, w, h, gap, row_w);
        let (bw, bh) = shelf_bbox(&pos, w, h);
        let score = if bw > 0.0 && bh > 0.0 {
            ((bw / bh) / aspect).ln().abs()
        } else {
            f64::INFINITY
        };
        if score < best_score - EPS {
            best_score = score;
            best = pos;
        }
    }
    best
}

fn box_positions(w: &[f64], h: &[f64], gap: f64, aspect: f64) -> Vec<(f64, f64)> {
    let order: Vec<usize> = (0..w.len()).collect();
    let mut pos = shelf_best(&order, w, h, gap, aspect);
    recenter(&mut pos, w, h);
    pos
}

fn rectangle_positions(w: &[f64], h: &[f64], gap: f64, aspect: f64) -> Vec<(f64, f64)> {
    let mut order: Vec<usize> = (0..w.len()).collect();
    order.sort_by(|&a, &b| {
        h[b].partial_cmp(&h[a])
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| w[b].partial_cmp(&w[a]).unwrap_or(std::cmp::Ordering::Equal))
            .then_with(|| a.cmp(&b))
    });
    let mut pos = shelf_best(&order, w, h, gap, aspect);
    recenter(&mut pos, w, h);
    pos
}

struct Lcg {
    state: u64,
}

impl Lcg {
    fn new(seed: i64) -> Self {
        let mut state = (seed as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        state = state.wrapping_add(0xBF58_476D_1CE4_E5B9);
        if state == 0 {
            state = 0x94D0_49BB_1331_11EB;
        }
        Lcg { state }
    }

    fn next_f64(&mut self) -> f64 {
        self.state = self
            .state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.state >> 11) as f64) / ((1u64 << 53) as f64)
    }
}

fn random_positions(g: &Graph, w: &[f64], h: &[f64], gap: f64) -> Vec<(f64, f64)> {
    let seed = option_i64(g, "elk.randomSeed", 1);
    let mut lcg = Lcg::new(seed);
    let mut area = 0.0;
    let mut max_dim = 0.0f64;
    for i in 0..w.len() {
        area += (w[i] + gap) * (h[i] + gap);
        max_dim = max_dim.max(w[i]).max(h[i]);
    }
    let side = area.sqrt().max(max_dim).max(1.0);
    let mut pos = Vec::with_capacity(w.len());
    for _ in 0..w.len() {
        let rx = lcg.next_f64();
        let ry = lcg.next_f64();
        pos.push(((rx - 0.5) * side, (ry - 0.5) * side));
    }
    recenter(&mut pos, w, h);
    pos
}

fn boxes_overlap(
    a: (f64, f64),
    wa: f64,
    ha: f64,
    b: (f64, f64),
    wb: f64,
    hb: f64,
    gap: f64,
) -> (bool, f64, f64) {
    let need_x = (wa + wb) / 2.0 + gap;
    let need_y = (ha + hb) / 2.0 + gap;
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    (dx.abs() < need_x && dy.abs() < need_y, need_x, need_y)
}

/// Deterministic iterative axis separation. Returns true when the layout is
/// overlap-free; false if the iteration cap was reached.
fn separate(pos: &mut [(f64, f64)], w: &[f64], h: &[f64], gap: f64) -> bool {
    let n = pos.len();
    for _ in 0..MAX_SEPARATION_PASSES {
        let mut moved = false;
        for i in 0..n {
            for j in (i + 1)..n {
                let (ov, need_x, need_y) =
                    boxes_overlap(pos[i], w[i], h[i], pos[j], w[j], h[j], gap);
                if !ov {
                    continue;
                }
                moved = true;
                let dx = pos[j].0 - pos[i].0;
                let dy = pos[j].1 - pos[i].1;
                let pen_x = need_x - dx.abs();
                let pen_y = need_y - dy.abs();
                if pen_x <= pen_y {
                    let sign = if dx >= 0.0 { 1.0 } else { -1.0 };
                    let shift = pen_x / 2.0 + EPS;
                    pos[i].0 -= sign * shift;
                    pos[j].0 += sign * shift;
                } else {
                    let sign = if dy >= 0.0 { 1.0 } else { -1.0 };
                    let shift = pen_y / 2.0 + EPS;
                    pos[i].1 -= sign * shift;
                    pos[j].1 += sign * shift;
                }
            }
        }
        if !moved {
            return true;
        }
    }
    false
}

fn has_any_pos(g: &Graph, nlist: &[usize]) -> bool {
    nlist
        .iter()
        .any(|&id| g.node(id).attrs.get("pos").is_some_and(|p| !p.is_empty()))
}

fn seed_positions(
    g: &Graph,
    nlist: &[usize],
    pos_by_id: &[Vec<f64>],
    w: &[f64],
    h: &[f64],
    gap: f64,
    aspect: f64,
) -> Vec<(f64, f64)> {
    if has_any_pos(g, nlist) {
        let mut pos = Vec::with_capacity(nlist.len());
        for p in pos_by_id.iter().take(nlist.len()) {
            let x = p.first().copied().filter(|v| v.is_finite()).unwrap_or(0.0);
            let y = p.get(1).copied().filter(|v| v.is_finite()).unwrap_or(0.0);
            pos.push((x, y));
        }
        pos
    } else {
        box_positions(w, h, gap, aspect)
    }
}

fn overlap_removed(
    g: &Graph,
    nlist: &[usize],
    pos_by_id: &[Vec<f64>],
    w: &[f64],
    h: &[f64],
    gap: f64,
    aspect: f64,
) -> Vec<(f64, f64)> {
    let mut pos = seed_positions(g, nlist, pos_by_id, w, h, gap, aspect);
    if !separate(&mut pos, w, h, gap) {
        // Guaranteed non-overlapping fallback for pathological inputs.
        pos = box_positions(w, h, gap, aspect);
    }
    pos
}

fn can_place(i: usize, x: f64, y: f64, pos: &[(f64, f64)], w: &[f64], h: &[f64], gap: f64) -> bool {
    if !x.is_finite() || !y.is_finite() {
        return false;
    }
    for j in 0..pos.len() {
        if j == i {
            continue;
        }
        let (ov, _, _) = boxes_overlap((x, y), w[i], h[i], pos[j], w[j], h[j], gap);
        if ov {
            return false;
        }
    }
    true
}

fn compact_positions(
    g: &Graph,
    nlist: &[usize],
    pos_by_id: &[Vec<f64>],
    w: &[f64],
    h: &[f64],
    gap: f64,
    aspect: f64,
) -> Vec<(f64, f64)> {
    let mut pos = overlap_removed(g, nlist, pos_by_id, w, h, gap, aspect);
    let n = pos.len();
    if n < 2 {
        recenter(&mut pos, w, h);
        return pos;
    }
    for _ in 0..200 {
        let mut cx = 0.0;
        let mut cy = 0.0;
        for &p in &pos {
            cx += p.0;
            cy += p.1;
        }
        cx /= n as f64;
        cy /= n as f64;
        let mut any = false;
        for i in 0..n {
            let (x, y) = pos[i];
            let tx = x + (cx - x) * 0.25;
            let ty = y + (cy - y) * 0.25;
            if (tx - x).abs() < 1e-12 && (ty - y).abs() < 1e-12 {
                continue;
            }
            if can_place(i, tx, ty, &pos, w, h, gap) {
                pos[i] = (tx, ty);
                any = true;
            } else if can_place(i, tx, y, &pos, w, h, gap) {
                pos[i] = (tx, y);
                any = true;
            } else if can_place(i, x, ty, &pos, w, h, gap) {
                pos[i] = (x, ty);
                any = true;
            }
        }
        if !any {
            break;
        }
    }
    recenter(&mut pos, w, h);
    pos
}

pub(crate) fn solve(
    g: &Graph,
    _scope: &Scope,
    mode: i32,
    nlist: &[usize],
    pos_by_id: &mut [Vec<f64>],
) -> Result<(), LayoutFailure> {
    use crate::layout::neato::state::{
        MODE_ELK_BOX, MODE_ELK_FIXED, MODE_ELK_RANDOM, MODE_ELK_RECTANGLE_PACKING,
        MODE_ELK_SPORE_COMPACTION, MODE_ELK_SPORE_OVERLAP,
    };
    let n = nlist.len();
    if n == 0 {
        return Ok(());
    }
    if mode == MODE_ELK_FIXED {
        for i in 0..n.min(pos_by_id.len()) {
            if pos_by_id[i].len() < 2 {
                pos_by_id[i] = vec![0.0; 2];
            }
            if !pos_by_id[i][0].is_finite() {
                pos_by_id[i][0] = 0.0;
            }
            if !pos_by_id[i][1].is_finite() {
                pos_by_id[i][1] = 0.0;
            }
        }
        return Ok(());
    }
    let (w, h) = node_sizes(g, nlist);
    let gap = gap_inches(g);
    let aspect = aspect_ratio(g);
    let pos = match mode {
        MODE_ELK_BOX => box_positions(&w, &h, gap, aspect),
        MODE_ELK_RANDOM => random_positions(g, &w, &h, gap),
        MODE_ELK_SPORE_OVERLAP => {
            let mut p = overlap_removed(g, nlist, pos_by_id, &w, &h, gap, aspect);
            recenter(&mut p, &w, &h);
            p
        }
        MODE_ELK_SPORE_COMPACTION => compact_positions(g, nlist, pos_by_id, &w, &h, gap, aspect),
        MODE_ELK_RECTANGLE_PACKING => rectangle_positions(&w, &h, gap, aspect),
        _ => box_positions(&w, &h, gap, aspect),
    };
    for (i, p) in pos.iter().enumerate() {
        if i >= pos_by_id.len() {
            break;
        }
        if pos_by_id[i].len() < 2 {
            pos_by_id[i] = vec![0.0; 2];
        }
        pos_by_id[i][0] = if p.0.is_finite() { p.0 } else { 0.0 };
        pos_by_id[i][1] = if p.1.is_finite() { p.1 } else { 0.0 };
    }
    Ok(())
}
