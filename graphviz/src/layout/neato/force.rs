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
//!
//! Repulsion can optionally be accelerated with a Barnes-Hut quadtree
//! (`approx=barnes_hut`, opening angle `theta`, default 0.5).  The default
//! `approx=exact` keeps the original all-pairs summation bit-for-bit; the
//! quadtree partitions the current positions each iteration and sums each
//! well-separated cell as one point mass at its centre of mass, which keeps
//! large-graph force iterations deterministic and `O(n log n)`.
#![cfg_attr(not(feature = "layout-force"), allow(dead_code, unused_imports))]
use crate::cgraph::model::{AttrCat, Graph};
use crate::common::strconv::c_strtod;
use crate::layout::neato::engine::ProcessStreams;
use crate::layout::neato::state::{self, InitKind, Scope};
use crate::layout::{CoordinateFrame, CoordinateSample, LayoutCtx, LayoutFailure};

/// Displacement per unit force.  Small enough that long edges do not
/// overshoot between two iterations.
const STEP: f64 = 0.05;
/// Floor for pairwise distances so coincident nodes produce a finite force.
const MIN_DIST: f64 = 1e-3;
/// Maximum points in a Barnes-Hut quadtree leaf before it subdivides.
const BH_LEAF_CAP: usize = 8;
/// Maximum quadtree depth (coincident nodes stop subdividing here).
const BH_MAX_DEPTH: usize = 24;

#[derive(Clone, Copy)]
struct ForceApprox {
    barnes_hut: bool,
    theta: f64,
}

fn force_approx_options(g: &Graph) -> Result<ForceApprox, LayoutFailure> {
    let approx = match g.attr(&[], AttrCat::Graph, "approx") {
        Some(raw) if !raw.is_empty() => raw.to_string(),
        _ => "exact".to_string(),
    };
    let barnes_hut = match approx.as_str() {
        "exact" => false,
        "barnes_hut" => true,
        other => {
            return Err(LayoutFailure::Aborted {
                message: format!("force layout: approx '{other}' is not one of exact, barnes_hut")
                    .into(),
                anchor: "layout/force-options",
            });
        }
    };
    let theta = match g.attr(&[], AttrCat::Graph, "theta") {
        Some(raw) if !raw.is_empty() => match c_strtod(raw) {
            Some((v, _)) if v.is_finite() && v >= 0.0 => v,
            _ => {
                return Err(LayoutFailure::Aborted {
                    message: format!("force layout: theta '{raw}' must be a non-negative number")
                        .into(),
                    anchor: "layout/force-options",
                });
            }
        },
        _ => 0.5,
    };
    Ok(ForceApprox { barnes_hut, theta })
}

#[derive(Clone)]
struct BhNode {
    cx: f64,
    cy: f64,
    half: f64,
    mass: f64,
    comx: f64,
    comy: f64,
    children: [usize; 4],
    items: Vec<usize>,
}

impl BhNode {
    fn new(cx: f64, cy: f64, half: f64) -> Self {
        BhNode {
            cx,
            cy,
            half,
            mass: 0.0,
            comx: cx,
            comy: cy,
            children: [usize::MAX; 4],
            items: Vec::new(),
        }
    }
    fn is_leaf(&self) -> bool {
        self.children[0] == usize::MAX
    }
}

fn bh_child_for(node: &BhNode, x: f64, y: f64) -> usize {
    let right = usize::from(x >= node.cx);
    let top = usize::from(y >= node.cy);
    (top << 1) | right
}

fn bh_insert(tree: &mut Vec<BhNode>, node: usize, idx: usize, pos: &[Vec<f64>], depth: usize) {
    if tree[node].is_leaf() {
        tree[node].items.push(idx);
        let subdivide =
            tree[node].items.len() > BH_LEAF_CAP && tree[node].half > 1e-12 && depth < BH_MAX_DEPTH;
        if !subdivide {
            return;
        }
        let (cx, cy, half) = {
            let n = &tree[node];
            (n.cx, n.cy, n.half)
        };
        let child_half = half * 0.5;
        let mut ids = [usize::MAX; 4];
        for (k, slot) in ids.iter_mut().enumerate() {
            let right = (k & 1) != 0;
            let top = (k & 2) != 0;
            let ccx = if right {
                cx + child_half
            } else {
                cx - child_half
            };
            let ccy = if top {
                cy + child_half
            } else {
                cy - child_half
            };
            *slot = tree.len();
            tree.push(BhNode::new(ccx, ccy, child_half));
        }
        tree[node].children = ids;
        let items = std::mem::take(&mut tree[node].items);
        for item in items {
            let slot = bh_child_for(&tree[node], pos[item][0], pos[item][1]);
            bh_insert(tree, ids[slot], item, pos, depth + 1);
        }
        return;
    }
    let slot = bh_child_for(&tree[node], pos[idx][0], pos[idx][1]);
    let child = tree[node].children[slot];
    bh_insert(tree, child, idx, pos, depth + 1);
}

fn bh_fill_mass(
    tree: &mut [BhNode],
    node: usize,
    pos: &[Vec<f64>],
    degree: &[usize],
) -> (f64, f64, f64) {
    let mut mass = 0.0;
    let mut mx = 0.0;
    let mut my = 0.0;
    if tree[node].is_leaf() {
        for &j in &tree[node].items {
            let m = (degree[j] + 1) as f64;
            mass += m;
            mx += m * pos[j][0];
            my += m * pos[j][1];
        }
    } else {
        let children = tree[node].children;
        for c in children {
            if c != usize::MAX {
                let (m, x, y) = bh_fill_mass(tree, c, pos, degree);
                mass += m;
                mx += x;
                my += y;
            }
        }
    }
    let (comx, comy) = if mass > 0.0 {
        (mx / mass, my / mass)
    } else {
        (tree[node].cx, tree[node].cy)
    };
    tree[node].mass = mass;
    tree[node].comx = comx;
    tree[node].comy = comy;
    (mass, mx, my)
}

fn bh_build(tree: &mut Vec<BhNode>, pos: &[Vec<f64>], degree: &[usize], n: usize) {
    tree.clear();
    if n == 0 {
        return;
    }
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for p in pos.iter().take(n) {
        min_x = min_x.min(p[0]);
        min_y = min_y.min(p[1]);
        max_x = max_x.max(p[0]);
        max_y = max_y.max(p[1]);
    }
    let span = (max_x - min_x).max(max_y - min_y).max(1e-6) * (1.0 + 1e-9);
    let cx = (min_x + max_x) * 0.5;
    let cy = (min_y + max_y) * 0.5;
    tree.push(BhNode::new(cx, cy, span * 0.5));
    for i in 0..n {
        bh_insert(tree, 0, i, pos, 0);
    }
    bh_fill_mass(tree, 0, pos, degree);
}

fn bh_accumulate(
    tree: &[BhNode],
    node: usize,
    i: usize,
    it: usize,
    pos: &[Vec<f64>],
    degree: &[usize],
    theta: f64,
    sx: &mut f64,
    sy: &mut f64,
) {
    let cell = &tree[node];
    if cell.is_leaf() {
        for &j in &cell.items {
            if j == i {
                continue;
            }
            let m = (degree[j] + 1) as f64;
            let mut vx = pos[i][0] - pos[j][0];
            let mut vy = pos[i][1] - pos[j][1];
            let mut d2 = vx * vx + vy * vy;
            if d2 < MIN_DIST * MIN_DIST {
                let (a, b) = if i < j { (i, j) } else { (j, i) };
                let angle = (a as f64 * 0.754_877_666
                    + b as f64 * 0.569_840_290
                    + it as f64 * 0.414_213_562)
                    * std::f64::consts::TAU;
                let ux = MIN_DIST * angle.cos();
                let uy = MIN_DIST * angle.sin();
                if i == a {
                    vx = -ux;
                    vy = -uy;
                } else {
                    vx = ux;
                    vy = uy;
                }
                d2 = MIN_DIST * MIN_DIST;
            }
            *sx += m * vx / d2;
            *sy += m * vy / d2;
        }
        return;
    }
    let px = pos[i][0];
    let py = pos[i][1];
    let vx = px - cell.comx;
    let vy = py - cell.comy;
    let d2 = vx * vx + vy * vy;
    let holds_i = (px - cell.cx).abs() <= cell.half && (py - cell.cy).abs() <= cell.half;
    let width = 2.0 * cell.half;
    if !holds_i && d2 > MIN_DIST * MIN_DIST && width < theta * d2.sqrt() && cell.mass > 0.0 {
        *sx += cell.mass * vx / d2;
        *sy += cell.mass * vy / d2;
        return;
    }
    for c in cell.children {
        if c != usize::MAX {
            bh_accumulate(tree, c, i, it, pos, degree, theta, sx, sy);
        }
    }
}

fn barnes_hut_repulsion(
    pos: &[Vec<f64>],
    degree: &[usize],
    forceatlas2: bool,
    scaling_ratio: f64,
    theta: f64,
    it: usize,
    force: &mut [[f64; 2]],
    tree: &mut Vec<BhNode>,
    n: usize,
) {
    bh_build(tree, pos, degree, n);
    for i in 0..n {
        let mut sx = 0.0;
        let mut sy = 0.0;
        bh_accumulate(tree, 0, i, it, pos, degree, theta, &mut sx, &mut sy);
        let coeff = if forceatlas2 {
            scaling_ratio * (degree[i] + 1) as f64
        } else {
            1.0
        };
        force[i][0] += coeff * sx;
        force[i][1] += coeff * sy;
    }
}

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
    let approx = force_approx_options(g)?;
    // T-097: opt-in, bounded per-iteration coordinate trace.  Taken from the
    // context so the default path (None) allocates nothing.
    let mut trace = ctx.force_trace.take();
    let trace_names: Vec<&str> = if trace.is_some() {
        nlist.iter().map(|&n| g.node(n).name.as_str()).collect()
    } else {
        Vec::new()
    };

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
    let trace_stride = (iterations.div_ceil(64)).max(1);
    let mut force = vec![[0.0f64; 2]; n_g];
    let mut bh_tree: Vec<BhNode> = Vec::new();
    for it in 0..iterations {
        for f in force.iter_mut() {
            *f = [0.0; 2];
        }
        // Pairwise repulsion (both models), symmetric for ForceAtlas2 and
        // degree-weighted by the neighbour for LinLog.  The Barnes-Hut path
        // approximates the same sums over a quadtree of the current positions.
        if approx.barnes_hut {
            barnes_hut_repulsion(
                &pos_by_id[..n_g],
                &degree,
                layout_mode == state::MODE_FORCEATLAS2,
                scaling_ratio,
                approx.theta,
                it,
                &mut force,
                &mut bh_tree,
                n_g,
            );
        } else {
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
        if let Some(trace) = trace.as_mut()
            && (it % trace_stride == 0 || it + 1 == iterations)
        {
            let nodes = trace_names
                .iter()
                .enumerate()
                .map(|(i, id)| CoordinateSample {
                    id: (*id).to_string(),
                    x: pos_by_id[i][0] * crate::common::shape::POINTS_PER_INCH,
                    y: pos_by_id[i][1] * crate::common::shape::POINTS_PER_INCH,
                })
                .collect();
            trace.frames.push(CoordinateFrame {
                iteration: it,
                nodes,
            });
        }
    }
    ctx.force_trace = trace;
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
