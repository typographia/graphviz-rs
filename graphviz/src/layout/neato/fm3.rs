//! FM3-style multilevel force-directed layout.
//!
//! The engine implements the four FM3 stages deterministically:
//!
//! 1. Coarsening by heavy-edge matching: each unmatched node is paired with
//!    the unmatched neighbour of maximum edge weight (ties by smaller index);
//!    parallel edges are summed and self-loops dropped, repeating until the
//!    coarsest graph is tiny or reaches `max_levels`.
//! 2. Initial placement of the coarsest graph on a deterministic phyllotaxis
//!    spiral (no RNG).
//! 3. Per-level force iterations: Fruchterman-Reingold repulsion `k^2 / d`
//!    (all pairs), weighted edge attraction `w * d^2 / k` and a cooling
//!    temperature, with per-iteration recentering.  Coarse layouts are
//!    interpolated to the next finer level and refined, level by level.
//! 4. Final refinement at the original graph, written back to the neato
//!    `pos_by_id` rows in inches.
//!
//! Pinned nodes are not moved by this engine; the neato scaffold then runs
//! its usual overlap adjustment (unless `prevent_overlap=false`), routing and
//! postprocessing.  All operations are synchronous and index-ordered, so the
//! result is independent of timing and threads.
use crate::cgraph::model::Graph;
use crate::common::strconv::c_strtod;
use crate::layout::LayoutFailure;
use crate::layout::neato::engine::late_int_graph;
use crate::layout::neato::state::{self, Scope};
use std::collections::{BTreeMap, HashMap};

const MIN_DIST: f64 = 1e-3;

fn fail(reason: &str) -> LayoutFailure {
    LayoutFailure::Aborted {
        message: format!("fm3 layout: {reason}").into(),
        anchor: "layout/fm3",
    }
}

fn edge_weight(g: &Graph, ei: usize) -> f64 {
    if let Some(raw) = g.edges[ei].attrs.get("weight")
        && !raw.is_empty()
        && let Some((v, _)) = c_strtod(raw)
        && v.is_finite()
        && v > 0.0
    {
        return v;
    }
    1.0
}

fn canonical_edge(a: usize, b: usize) -> (usize, usize) {
    if a < b { (a, b) } else { (b, a) }
}

/// One heavy-edge matching pass: returns the coarse edge list and the map
/// fine node -> coarse node, or `None` when no node pair could be merged.
fn heavy_edge_matching(
    n: usize,
    edges: &[(usize, usize, f64)],
) -> Option<(usize, Vec<(usize, usize, f64)>, Vec<usize>)> {
    let mut adj: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n];
    for &(a, b, w) in edges {
        if a == b || a >= n || b >= n {
            continue;
        }
        adj[a].push((b, w));
        adj[b].push((a, w));
    }
    for list in adj.iter_mut() {
        list.sort_by(|x, y| {
            x.0.cmp(&y.0)
                .then_with(|| x.1.partial_cmp(&y.1).unwrap_or(std::cmp::Ordering::Equal))
        });
    }
    let mut matched = vec![false; n];
    let mut coarse_of = vec![usize::MAX; n];
    let mut coarse_count = 0usize;
    for i in 0..n {
        if matched[i] {
            continue;
        }
        let mut best: Option<(usize, f64)> = None;
        for &(j, w) in &adj[i] {
            if matched[j] || j == i {
                continue;
            }
            let better = match best {
                None => true,
                Some((bj, bw)) => w > bw + 1e-12 || ((w - bw).abs() <= 1e-12 && j < bj),
            };
            if better {
                best = Some((j, w));
            }
        }
        matched[i] = true;
        if let Some((j, _)) = best {
            matched[j] = true;
            coarse_of[i] = coarse_count;
            coarse_of[j] = coarse_count;
        } else {
            coarse_of[i] = coarse_count;
        }
        coarse_count += 1;
    }
    if coarse_count >= n {
        return None;
    }
    let mut coarse: BTreeMap<(usize, usize), f64> = BTreeMap::new();
    for &(a, b, w) in edges {
        if a == b || a >= n || b >= n {
            continue;
        }
        let ca = coarse_of[a];
        let cb = coarse_of[b];
        if ca == cb {
            continue;
        }
        let key = canonical_edge(ca, cb);
        *coarse.entry(key).or_insert(0.0) += w;
    }
    let coarse_edges = coarse.into_iter().map(|((a, b), w)| (a, b, w)).collect();
    Some((coarse_count, coarse_edges, coarse_of))
}

fn recenter(pos: &mut [[f64; 2]]) {
    let n = pos.len();
    if n == 0 {
        return;
    }
    let cx = pos.iter().map(|p| p[0]).sum::<f64>() / n as f64;
    let cy = pos.iter().map(|p| p[1]).sum::<f64>() / n as f64;
    for p in pos.iter_mut() {
        p[0] -= cx;
        p[1] -= cy;
        if !p[0].is_finite() {
            p[0] = 0.0;
        }
        if !p[1].is_finite() {
            p[1] = 0.0;
        }
    }
}

fn force_refine(pos: &mut [[f64; 2]], edges: &[(usize, usize, f64)], k: f64, iterations: usize) {
    let n = pos.len();
    if n < 2 || iterations == 0 {
        return;
    }
    let golden = std::f64::consts::PI * (3.0 - 5.0_f64.sqrt());
    if pos.iter().all(|p| p[0] == 0.0 && p[1] == 0.0) {
        for (i, p) in pos.iter_mut().enumerate() {
            let angle = i as f64 * golden;
            let radius = k * ((i + 1) as f64).sqrt() * 0.5;
            p[0] = radius * angle.cos();
            p[1] = radius * angle.sin();
        }
    }
    let base_temp = k * (n as f64).sqrt() * 0.5;
    let mut disp = vec![[0.0f64; 2]; n];
    for it in 0..iterations {
        for d in disp.iter_mut() {
            *d = [0.0; 2];
        }
        for i in 0..n {
            for j in (i + 1)..n {
                let mut dx = pos[i][0] - pos[j][0];
                let mut dy = pos[i][1] - pos[j][1];
                let mut d2 = dx * dx + dy * dy;
                if d2 < MIN_DIST * MIN_DIST {
                    let angle = (i as f64 * 0.754_877_666
                        + j as f64 * 0.569_840_290
                        + it as f64 * 0.414_213_562)
                        * std::f64::consts::TAU;
                    dx = MIN_DIST * angle.cos();
                    dy = MIN_DIST * angle.sin();
                    d2 = dx * dx + dy * dy;
                }
                let d = d2.sqrt();
                let f = k * k / d;
                let ux = dx / d;
                let uy = dy / d;
                disp[i][0] += f * ux;
                disp[i][1] += f * uy;
                disp[j][0] -= f * ux;
                disp[j][1] -= f * uy;
            }
        }
        for &(a, b, w) in edges {
            if a >= n || b >= n || a == b {
                continue;
            }
            let dx = pos[b][0] - pos[a][0];
            let dy = pos[b][1] - pos[a][1];
            let d = (dx * dx + dy * dy).sqrt();
            let (ux, uy) = if d < MIN_DIST {
                let angle = (a as f64 * 0.754_877_666
                    + b as f64 * 0.569_840_290
                    + it as f64 * 0.414_213_562)
                    * std::f64::consts::TAU;
                (angle.cos(), angle.sin())
            } else {
                (dx / d, dy / d)
            };
            let f = w * (d.max(MIN_DIST) * d.max(MIN_DIST)) / k;
            disp[a][0] += f * ux;
            disp[a][1] += f * uy;
            disp[b][0] -= f * ux;
            disp[b][1] -= f * uy;
        }
        let cool = if iterations > 1 {
            1.0 - it as f64 / iterations as f64
        } else {
            1.0
        };
        let temp = base_temp * cool.max(0.0);
        for i in 0..n {
            let dx = disp[i][0];
            let dy = disp[i][1];
            let mag = (dx * dx + dy * dy).sqrt();
            if mag > 1e-12 {
                let step = mag.min(temp);
                pos[i][0] += dx / mag * step;
                pos[i][1] += dy / mag * step;
            }
            if !pos[i][0].is_finite() {
                pos[i][0] = 0.0;
            }
            if !pos[i][1].is_finite() {
                pos[i][1] = 0.0;
            }
        }
        recenter(pos);
    }
}

pub(crate) fn fm3_solve(
    g: &Graph,
    _scope: &Scope,
    nlist: &[usize],
    pos_by_id: &mut [Vec<f64>],
) -> Result<(), LayoutFailure> {
    let n = nlist.len();
    if n == 0 {
        return Ok(());
    }
    if n == 1 {
        pos_by_id[0][0] = 0.0;
        pos_by_id[0][1] = 0.0;
        return Ok(());
    }
    let iterations = late_int_graph(g, "iterations", 200, 0).min(100_000) as usize;
    let max_levels = late_int_graph(g, "max_levels", 8, 1).clamp(1, 32) as usize;
    let scale = match g.attr(&[], crate::cgraph::model::AttrCat::Graph, "scale") {
        Some(_) => state::late_double_graph(g, "scale", 1.0, 0.0),
        None => 1.0,
    };
    let k = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        return Err(fail("scale must be a positive number"));
    };

    let mut index: HashMap<usize, usize> = HashMap::with_capacity(n);
    for (i, &id) in nlist.iter().enumerate() {
        index.insert(id, i);
    }
    let mut fine: BTreeMap<(usize, usize), f64> = BTreeMap::new();
    for (ei, e) in g.edges.iter().enumerate() {
        if let (Some(&a), Some(&b)) = (index.get(&e.tail), index.get(&e.head))
            && a != b
        {
            let key = canonical_edge(a, b);
            *fine.entry(key).or_insert(0.0) += edge_weight(g, ei);
        }
    }
    let fine_edges: Vec<(usize, usize, f64)> =
        fine.into_iter().map(|((a, b), w)| (a, b, w)).collect();

    // Coarsening hierarchy.
    let mut levels: Vec<(usize, Vec<(usize, usize, f64)>)> = vec![(n, fine_edges)];
    let mut mappings: Vec<Vec<usize>> = Vec::new();
    while levels.len() < max_levels {
        let (cur_n, cur_edges) = levels.last().expect("level exists");
        if *cur_n <= 2 {
            break;
        }
        let Some((coarse_n, coarse_edges, map)) = heavy_edge_matching(*cur_n, cur_edges) else {
            break;
        };
        mappings.push(map);
        levels.push((coarse_n, coarse_edges));
    }

    // Initial placement at the coarsest level.
    let (coarse_n, _) = levels.last().expect("levels nonempty");
    let mut coarse_pos = vec![[0.0f64; 2]; *coarse_n];
    let golden = std::f64::consts::PI * (3.0 - 5.0_f64.sqrt());
    for (i, p) in coarse_pos.iter_mut().enumerate() {
        let angle = i as f64 * golden;
        let radius = k * ((i + 1) as f64).sqrt() * 0.5;
        p[0] = radius * angle.cos();
        p[1] = radius * angle.sin();
    }

    // Refine from the coarsest level back to the original graph.
    for level in (0..levels.len()).rev() {
        let (level_n, level_edges) = &levels[level];
        let mut pos = if level + 1 == levels.len() {
            coarse_pos.clone()
        } else {
            let map = &mappings[level];
            let mut fine_pos = vec![[0.0f64; 2]; *level_n];
            for (i, p) in fine_pos.iter_mut().enumerate() {
                let parent = map.get(i).copied().unwrap_or(0).min(coarse_pos.len() - 1);
                let angle = i as f64 * golden;
                let radius = k * 0.1 * ((i + 1) as f64).sqrt();
                p[0] = coarse_pos[parent][0] + radius * angle.cos();
                p[1] = coarse_pos[parent][1] + radius * angle.sin();
            }
            fine_pos
        };
        if level == 0 {
            force_refine(&mut pos, level_edges, k, iterations);
        } else {
            let coarse_iters = (iterations / 2).max(1);
            force_refine(&mut pos, level_edges, k, coarse_iters);
        }
        coarse_pos = pos;
    }
    for (i, p) in coarse_pos.iter().enumerate().take(n) {
        pos_by_id[i][0] = if p[0].is_finite() { p[0] } else { 0.0 };
        pos_by_id[i][1] = if p[1].is_finite() { p[1] } else { 0.0 };
    }
    Ok(())
}
