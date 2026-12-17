//! `lib/neatogen/sgd.c` — MODE_SGD: stochastic gradient descent over
use crate::common::rng::RkState;
use crate::layout::neato::kkdist::{GraphSgd, SgdTerm, dijkstra_sgd};
use crate::layout::neato::state::{
    MODEL_CIRCUIT, MODEL_MDS, MODEL_SHORTPATH, MODEL_SUBSET, NeatoState,
};
#[allow(
    dead_code,
    reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs"
)]
fn calculate_stress(pos: &[f64], terms: &[SgdTerm]) -> f64 {
    let mut stress = 0.0f64;
    for t in terms {
        let dx = pos[(2 * t.i) as usize] - pos[(2 * t.j) as usize];
        let dy = pos[(2 * t.i + 1) as usize] - pos[(2 * t.j + 1) as usize];
        let r = crate::common::math::hypot(dx, dy) - t.d as f64;
        stress += t.w as f64 * (r * r);
    }
    stress
}
fn fisheryates_shuffle(terms: &mut [SgdTerm], rstate: &mut RkState) {
    let n_terms = terms.len();
    if n_terms == 0 {
        return;
    }
    for i in (1..n_terms).rev() {
        let j = rstate.interval(i as u64) as usize;
        terms.swap(i, j);
    }
}
pub struct AdjacencyInput {
    pub rows: Vec<Vec<(usize, f32)>>,
}
fn extract_adjacency(input: &AdjacencyInput, model: i32) -> GraphSgd {
    let n = input.rows.len();
    let mut sources = Vec::with_capacity(n + 1);
    let pinneds = vec![false; n];
    let mut targets: Vec<usize> = Vec::new();
    let mut weights: Vec<f32> = Vec::new();
    for row in &input.rows {
        sources.push(targets.len());
        for &(target, dist) in row {
            targets.push(target);
            weights.push(dist);
        }
    }
    sources.push(targets.len());
    if model == MODEL_SHORTPATH {
    } else if model == MODEL_SUBSET {
        let mut neighbours_i = vec![false; n];
        let mut neighbours_j = vec![false; n];
        for i in 0..n {
            let mut deg_i = 0i32;
            for x in sources[i]..sources[i + 1] {
                let j = targets[x];
                if !neighbours_i[j] {
                    neighbours_i[j] = true;
                    deg_i += 1;
                }
            }
            for x in sources[i]..sources[i + 1] {
                let j = targets[x];
                let mut intersect = 0i32;
                let mut deg_j = 0i32;
                for y in sources[j]..sources[j + 1] {
                    let k = targets[y];
                    if !neighbours_j[k] {
                        neighbours_j[k] = true;
                        deg_j += 1;
                        if neighbours_i[k] {
                            intersect += 1;
                        }
                    }
                }
                weights[x] = (deg_i + deg_j - (2 * intersect)) as f32;
                for y in sources[j]..sources[j + 1] {
                    let k = targets[y];
                    neighbours_j[k] = false;
                }
            }
            for x in sources[i]..sources[i + 1] {
                let j = targets[x];
                neighbours_i[j] = false;
            }
        }
    } else {
        unreachable!("sgd: circuit/mds reach extract_adjacency");
    }
    GraphSgd {
        sources,
        pinneds,
        targets,
        weights,
    }
}
pub fn sgd(
    st: &mut NeatoState,
    input: &AdjacencyInput,
    fixed: &[bool],
    model: i32,
    maxiter: i32,
    positions: &mut [Vec<f64>],
    rstate: &mut RkState,
    diag: &mut crate::layout::Diagnostics,
) {
    let mut model = model;
    if model == MODEL_CIRCUIT {
        diag.record(
            crate::layout::DiagLevel::Warn,
            "circuit model not yet supported in Gmode=sgd, reverting to shortpath model\n"
                .to_string(),
        );
        model = MODEL_SHORTPATH;
    }
    if model == MODEL_MDS {
        diag.record(
            crate::layout::DiagLevel::Warn,
            "mds model not yet supported in Gmode=sgd, reverting to shortpath model\n".to_string(),
        );
        model = MODEL_SHORTPATH;
    }
    let n = positions.len();
    let mut n_fixed = 0usize;
    let mut n_terms = 0usize;
    for i in 0..n {
        if !fixed[i] {
            n_fixed += 1;
            n_terms += n - n_fixed;
        }
    }
    let mut terms = vec![SgdTerm::default(); n_terms];
    let mut offset = 0usize;
    let graph = extract_adjacency(input, model);
    let graph = GraphSgd {
        pinneds: fixed.to_vec(),
        ..graph
    };
    for i in 0..n {
        if !fixed[i] {
            offset += dijkstra_sgd(&graph, i, &mut terms, offset);
        }
    }
    debug_assert_eq!(offset, n_terms);
    let (w_min, w_max) = if n_terms == 0 {
        (0.0f32, 0.0f32)
    } else {
        let mut w_min = terms[0].w;
        let mut w_max = terms[0].w;
        for t in terms.iter().skip(1) {
            w_min = w_min.min(t.w);
            w_max = w_max.max(t.w);
        }
        (w_min, w_max)
    };
    let eta_max = 1.0 / w_min as f64;
    let eta_min = st.epsilon / w_max as f64;
    let lambda = (eta_max / eta_min).ln() / (maxiter as f64 - 1.0);
    let mut pos = vec![0.0f64; 2 * n];
    let unfixed: Vec<bool> = (0..n).map_collect(|i| !fixed[i]);
    for i in 0..n {
        pos[2 * i] = positions[i][0];
        pos[2 * i + 1] = positions[i][1];
    }
    rk_seed_zero(rstate);
    for t in 0..maxiter {
        fisheryates_shuffle(&mut terms, rstate);
        let eta = eta_max * (-lambda * t as f64).exp();
        for t_ij in terms.iter() {
            let mu = (eta * t_ij.w as f64).min(1.0);
            let dx = pos[(2 * t_ij.i) as usize] - pos[(2 * t_ij.j) as usize];
            let dy = pos[(2 * t_ij.i + 1) as usize] - pos[(2 * t_ij.j + 1) as usize];
            let mag = crate::common::math::hypot(dx, dy);
            let r = (mu * (mag - t_ij.d as f64)) / (2.0 * mag);
            let r_x = r * dx;
            let r_y = r * dy;
            if unfixed[t_ij.i as usize] {
                pos[(2 * t_ij.i) as usize] -= r_x;
                pos[(2 * t_ij.i + 1) as usize] -= r_y;
            }
            if unfixed[t_ij.j as usize] {
                pos[(2 * t_ij.j) as usize] += r_x;
                pos[(2 * t_ij.j + 1) as usize] += r_y;
            }
        }
    }
    for i in 0..n {
        positions[i][0] = pos[2 * i];
        positions[i][1] = pos[2 * i + 1];
    }
}
fn rk_seed_zero(rstate: &mut RkState) {
    *rstate = RkState::new(0);
}
use crate::common::iter::IteratorExt as _;
