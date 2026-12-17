//! Force-directed variants on the neato scaffold: ForceAtlas2 and LinLog.
//!
//! Both force models are implemented from the published definitions (not
//! ported from Gephi or another implementation):
//!
//! - ForceAtlas2 (Bastian, Heymann, Jacomy 2009): attraction along edges
//!   `f_a = d`; repulsion between every pair
//!   `f_r = k_r * (deg(i)+1) * (deg(j)+1) / d` with `k_r = scaling_ratio`;
//!   gravity `f_g = g * (deg(i)+1)` toward the origin.
//! - LinLog (Noack 2005): linear attraction `f_a = 1` per edge; logarithmic
//!   repulsion, the force of the `log d` energy term, `f_r = (deg(j)+1) / d`
//!   on `i`; the same gravity term.
//!
//! Positions live in the neato `pos_by_id` rows; pinned nodes (`pin`) stay
//! fixed and the displacement per iteration is cooled linearly.  The caller
//! (`neato_layout_component`) runs the usual neato tail after this: overlap
//! adjustment, spline routing labels and postprocessing.
use crate::cgraph::model::Graph;
use crate::layout::neato::engine::ProcessStreams;
use crate::layout::neato::state::{self, InitKind, Scope};
use crate::layout::{LayoutCtx, LayoutFailure};

/// Displacement per unit force.  Small enough that long edges do not
/// overshoot between two iterations.
const STEP: f64 = 0.05;
/// Floor for pairwise distances so coincident nodes produce a finite force.
const MIN_DIST: f64 = 1e-3;

pub(crate) fn solve(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    scope: &Scope,
    layout_mode: i32,
    maxiter: i32,
    n_g: usize,
    nlist: &[usize],
    pos_by_id: &mut [Vec<f64>],
    pins_by_id: &mut [u8],
    streams: &mut ProcessStreams,
) -> Result<(), LayoutFailure> {
    if layout_mode == state::MODE_ELK_FORCE {
        return elk_force(g, maxiter, n_g, nlist, pos_by_id, pins_by_id);
    }
    if layout_mode != state::MODE_FORCEATLAS2 && layout_mode != state::MODE_LINLOG {
        return Ok(());
    }
    let start = crate::layout::neato::engine::check_start(
        g,
        scope,
        n_g,
        pos_by_id.first().map_or(2, Vec::len),
        InitKind::Random,
        pos_by_id,
        pins_by_id,
        streams,
        ctx,
    );
    if start.init != InitKind::Regular {
        for i in 0..n_g {
            if pins_by_id[i] > 0 {
                continue;
            }
            crate::layout::neato::kk::randompos(&mut pos_by_id[i], 1, 2, &mut streams.drand48);
        }
    }
    let gravity = state::late_double_graph(g, "gravity", 1.0, -f64::MAX);
    let scaling_ratio = state::late_double_graph(g, "scaling_ratio", 2.0, 0.0);

    // Local adjacency over the scope's node list.
    let mut index: std::collections::HashMap<usize, usize> =
        std::collections::HashMap::with_capacity(n_g);
    for (i, &n) in nlist.iter().enumerate() {
        index.insert(n, i);
    }
    let mut edges: Vec<(usize, usize)> = Vec::new();
    let mut degree = vec![0usize; n_g];
    for e in &g.edges {
        if let (Some(&a), Some(&b)) = (index.get(&e.tail), index.get(&e.head))
            && a != b
        {
            edges.push((a, b));
            degree[a] += 1;
            degree[b] += 1;
        }
    }
    let iterations = maxiter.clamp(0, 100_000) as usize;
    let mut force = vec![[0.0f64; 2]; n_g];
    for it in 0..iterations {
        for f in force.iter_mut() {
            *f = [0.0; 2];
        }
        // Pairwise repulsion (both models), symmetric for ForceAtlas2 and
        // degree-weighted by the neighbour for LinLog.
        for i in 0..n_g {
            for j in (i + 1)..n_g {
                let mut dx = pos_by_id[j][0] - pos_by_id[i][0];
                let mut dy = pos_by_id[j][1] - pos_by_id[i][1];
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
                let ui = dx / d;
                let uj = dy / d;
                let (ri, rj) = if layout_mode == state::MODE_FORCEATLAS2 {
                    let r = scaling_ratio * ((degree[i] + 1) * (degree[j] + 1)) as f64 / d;
                    (r, r)
                } else {
                    ((degree[j] + 1) as f64 / d, (degree[i] + 1) as f64 / d)
                };
                force[i][0] -= ri * ui;
                force[i][1] -= ri * uj;
                force[j][0] += rj * ui;
                force[j][1] += rj * uj;
            }
        }
        // Edge attraction.
        for &(a, b) in &edges {
            let dx = pos_by_id[b][0] - pos_by_id[a][0];
            let dy = pos_by_id[b][1] - pos_by_id[a][1];
            let d = (dx * dx + dy * dy).sqrt();
            let (ux, uy) = if d < MIN_DIST {
                (1.0, 0.0)
            } else {
                (dx / d, dy / d)
            };
            let f = if layout_mode == state::MODE_FORCEATLAS2 {
                d
            } else {
                1.0
            };
            force[a][0] += f * ux;
            force[a][1] += f * uy;
            force[b][0] -= f * ux;
            force[b][1] -= f * uy;
        }
        // Gravity toward the origin.
        if gravity != 0.0 {
            for i in 0..n_g {
                let k = gravity * (degree[i] + 1) as f64;
                force[i][0] -= k * pos_by_id[i][0];
                force[i][1] -= k * pos_by_id[i][1];
            }
        }
        let cool = if iterations > 1 {
            1.0 - it as f64 / (iterations - 1) as f64
        } else {
            1.0
        };
        let step = STEP * (0.1 + 0.9 * cool);
        let cap = 4.0 * step + 0.02;
        for i in 0..n_g {
            if pins_by_id[i] > 0 {
                continue;
            }
            let mut dx = force[i][0] * step;
            let mut dy = force[i][1] * step;
            let mag = (dx * dx + dy * dy).sqrt();
            if mag > cap {
                dx *= cap / mag;
                dy *= cap / mag;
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

/// First present graph attribute among `names`, parsed as a non-negative
/// double like the neato `late_double` attributes.
fn first_late_double(g: &Graph, names: &[&str], dflt: f64, min: f64) -> f64 {
    for name in names {
        if g.attr_def(&[], crate::cgraph::model::AttrCat::Graph, name)
            .is_some()
        {
            return state::late_double_graph(g, name, dflt, min);
        }
    }
    dflt
}

/// Deterministic Fruchterman-Reingold (elk.force).  Initial positions are a
/// phyllotaxis spiral (no RNG), pair repulsion is `k^2 / d`, edge attraction
/// is `d^2 / k`, and displacement is capped by a linearly cooling
/// temperature.  Pinned nodes stay fixed; the result is recentered.
fn elk_force(
    g: &Graph,
    maxiter: i32,
    n_g: usize,
    nlist: &[usize],
    pos_by_id: &mut [Vec<f64>],
    pins_by_id: &[u8],
) -> Result<(), LayoutFailure> {
    if n_g == 0 {
        return Ok(());
    }
    let spacing_pt = first_late_double(g, &["spacing", "elk.spacing.nodeNode"], 72.0, 0.0);
    let k = (spacing_pt / crate::common::shape::POINTS_PER_INCH).max(0.05);
    let golden = std::f64::consts::PI * (3.0 - 5.0_f64.sqrt());
    for i in 0..n_g {
        if pins_by_id.get(i).copied().unwrap_or(0) > 0 {
            continue;
        }
        let angle = i as f64 * golden;
        let radius = k * ((i + 1) as f64).sqrt();
        pos_by_id[i][0] = radius * angle.cos();
        pos_by_id[i][1] = radius * angle.sin();
    }
    let mut index = std::collections::HashMap::with_capacity(n_g);
    for (i, &n) in nlist.iter().enumerate() {
        index.insert(n, i);
    }
    let mut edges: Vec<(usize, usize)> = Vec::new();
    for e in &g.edges {
        if let (Some(&a), Some(&b)) = (index.get(&e.tail), index.get(&e.head))
            && a != b
        {
            edges.push((a, b));
        }
    }
    let iterations = maxiter.clamp(0, 100_000) as usize;
    let base_temp = k * (n_g as f64).sqrt().max(1.0) * 0.5;
    let mut disp = vec![[0.0f64; 2]; n_g];
    for it in 0..iterations {
        for d in disp.iter_mut() {
            *d = [0.0; 2];
        }
        for i in 0..n_g {
            for j in (i + 1)..n_g {
                let mut dx = pos_by_id[i][0] - pos_by_id[j][0];
                let mut dy = pos_by_id[i][1] - pos_by_id[j][1];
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
                let ux = dx / d;
                let uy = dy / d;
                let f = k * k / d;
                disp[i][0] += f * ux;
                disp[i][1] += f * uy;
                disp[j][0] -= f * ux;
                disp[j][1] -= f * uy;
            }
        }
        for &(a, b) in &edges {
            let dx = pos_by_id[a][0] - pos_by_id[b][0];
            let dy = pos_by_id[a][1] - pos_by_id[b][1];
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
            let f = d.max(MIN_DIST) * d.max(MIN_DIST) / k;
            disp[a][0] -= f * ux;
            disp[a][1] -= f * uy;
            disp[b][0] += f * ux;
            disp[b][1] += f * uy;
        }
        let cool = if iterations > 1 {
            1.0 - it as f64 / iterations as f64
        } else {
            1.0
        };
        let temp = base_temp * cool.max(0.0);
        for i in 0..n_g {
            if pins_by_id.get(i).copied().unwrap_or(0) > 0 {
                continue;
            }
            let dx = disp[i][0];
            let dy = disp[i][1];
            let mag = (dx * dx + dy * dy).sqrt();
            if mag > 1e-12 {
                let step = mag.min(temp);
                pos_by_id[i][0] += dx / mag * step;
                pos_by_id[i][1] += dy / mag * step;
            }
            if !pos_by_id[i][0].is_finite() {
                pos_by_id[i][0] = 0.0;
            }
            if !pos_by_id[i][1].is_finite() {
                pos_by_id[i][1] = 0.0;
            }
        }
    }
    if pins_by_id.iter().all(|&p| p == 0) {
        let n = n_g as f64;
        let cx = (0..n_g).map(|i| pos_by_id[i][0]).sum::<f64>() / n;
        let cy = (0..n_g).map(|i| pos_by_id[i][1]).sum::<f64>() / n;
        for row in pos_by_id.iter_mut().take(n_g) {
            row[0] -= cx;
            row[1] -= cy;
            if !row[0].is_finite() {
                row[0] = 0.0;
            }
            if !row[1].is_finite() {
                row[1] = 0.0;
            }
        }
    }
    Ok(())
}
