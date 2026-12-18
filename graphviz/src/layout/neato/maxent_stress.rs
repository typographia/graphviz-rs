//! Maxent-stress layout (Gansner, Hu, North maxent-stress model approximation).
//!
//! The engine starts from a deterministic circular placement and alternates
//! two terms for a fixed number of iterations:
//!
//! 1. Stress majorization over all-pairs graph distances (unweighted BFS
//!    hops, converted to "ideal" edge lengths by `spacing`), with weights
//!    `w_ij = 1 / d_ij^2`.
//! 2. An entropy/repulsion displacement `entropy * (x_i - x_j) / |x_i - x_j|^2`
//!    summed over all pairs, capped per iteration, which keeps dense or
//!    symmetric graphs from collapsing and distinguishes the maxent stress
//!    objective from plain stress majorization.
//!
//! All iterations are synchronous and deterministic; the cap on per-node
//! displacement and the `1e-3` distance floor keep the geometry finite for
//! coincident nodes and disconnected inputs.  The neato scaffold then routes
//! edges and runs the standard postprocessing tail.
use crate::cgraph::model::Graph;
use crate::layout::LayoutFailure;
use crate::layout::neato::engine::late_int_graph;
use crate::layout::neato::state::{self, Scope};
use std::collections::HashMap;

const PT: f64 = crate::common::shape::POINTS_PER_INCH;
const MIN_D: f64 = 1e-3;

pub(crate) fn maxent_stress_solve(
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
    let iterations = late_int_graph(g, "iterations", 300, 0).min(100_000) as usize;
    let entropy = state::late_double_graph(g, "entropy", 0.1, 0.0);
    let spacing_pt = state::late_double_graph(g, "spacing", 72.0, 0.0);
    let scale = if spacing_pt.is_finite() && spacing_pt > 0.0 {
        spacing_pt / PT
    } else {
        1.0
    };

    let mut index: HashMap<usize, usize> = HashMap::with_capacity(n);
    for (i, &id) in nlist.iter().enumerate() {
        index.insert(id, i);
    }
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    for e in &g.edges {
        if let (Some(&a), Some(&b)) = (index.get(&e.tail), index.get(&e.head))
            && a != b
        {
            adj[a].push(b);
            adj[b].push(a);
        }
    }
    for list in adj.iter_mut() {
        list.sort_unstable();
        list.dedup();
    }
    // All-pairs graph distances (BFS hops; unreachable pairs get n + 1).
    let far = n + 1;
    let mut dist = vec![vec![far; n]; n];
    let mut queue: Vec<usize> = Vec::with_capacity(n);
    for src in 0..n {
        dist[src][src] = 0;
        queue.clear();
        queue.push(src);
        let mut head = 0usize;
        while head < queue.len() {
            let v = queue[head];
            head += 1;
            let next = dist[src][v] + 1;
            for &w in &adj[v] {
                if dist[src][w] > next {
                    dist[src][w] = next;
                    queue.push(w);
                }
            }
        }
    }
    let ideal = |i: usize, j: usize| -> f64 { dist[i][j] as f64 * scale };

    // Deterministic initial circle around the origin.
    let radius = scale * n as f64 / std::f64::consts::TAU;
    for i in 0..n {
        let angle = std::f64::consts::TAU * i as f64 / n as f64;
        pos_by_id[i][0] = radius * angle.cos();
        pos_by_id[i][1] = radius * angle.sin();
    }
    if iterations == 0 {
        return Ok(());
    }

    let mut next = vec![vec![0.0f64; 2]; n];
    for it in 0..iterations {
        // Stress majorization step.
        for i in 0..n {
            let xi = pos_by_id[i][0];
            let yi = pos_by_id[i][1];
            let mut sx = 0.0;
            let mut sy = 0.0;
            let mut wsum = 0.0;
            for j in 0..n {
                if i == j {
                    continue;
                }
                let d = ideal(i, j);
                let w = 1.0 / (d * d);
                let dx = xi - pos_by_id[j][0];
                let dy = yi - pos_by_id[j][1];
                let r = (dx * dx + dy * dy).sqrt().max(MIN_D);
                sx += w * (pos_by_id[j][0] + d * dx / r);
                sy += w * (pos_by_id[j][1] + d * dy / r);
                wsum += w;
            }
            if wsum > 0.0 {
                next[i][0] = sx / wsum;
                next[i][1] = sy / wsum;
            } else {
                next[i][0] = xi;
                next[i][1] = yi;
            }
        }
        // Entropy / repulsion term at the majorized positions.
        if entropy > 0.0 {
            let mut rep = vec![[0.0f64; 2]; n];
            for i in 0..n {
                for j in (i + 1)..n {
                    let dx = next[i][0] - next[j][0];
                    let dy = next[i][1] - next[j][1];
                    let d2 = (dx * dx + dy * dy).max(MIN_D * MIN_D);
                    let f = 1.0 / d2;
                    rep[i][0] += f * dx;
                    rep[i][1] += f * dy;
                    rep[j][0] -= f * dx;
                    rep[j][1] -= f * dy;
                }
            }
            let cap = 0.25 * scale;
            let k = 0.05 * entropy * scale * scale;
            for i in 0..n {
                let mut dx = k * rep[i][0];
                let mut dy = k * rep[i][1];
                let mag = (dx * dx + dy * dy).sqrt();
                if mag > cap && mag > 0.0 {
                    dx *= cap / mag;
                    dy *= cap / mag;
                }
                next[i][0] += dx;
                next[i][1] += dy;
            }
        }
        // Cooling clip on the step from the current positions.
        let cool = if iterations > 1 {
            1.0 - it as f64 / (iterations - 1) as f64
        } else {
            1.0
        };
        let move_cap = scale * (0.25 + 1.0 * cool);
        for i in 0..n {
            let mut dx = next[i][0] - pos_by_id[i][0];
            let mut dy = next[i][1] - pos_by_id[i][1];
            if !dx.is_finite() || !dy.is_finite() {
                dx = 0.0;
                dy = 0.0;
            }
            let mag = (dx * dx + dy * dy).sqrt();
            if mag > move_cap && mag > 0.0 {
                dx *= move_cap / mag;
                dy *= move_cap / mag;
            }
            pos_by_id[i][0] += dx;
            pos_by_id[i][1] += dy;
            if !pos_by_id[i][0].is_finite() {
                pos_by_id[i][0] = 0.0;
            }
            if !pos_by_id[i][1].is_finite() {
                pos_by_id[i][1] = 0.0;
            }
        }
    }
    Ok(())
}
