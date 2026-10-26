//! `lib/neatogen/constrained_majorization.c` — the `mode=hier` entry point:
//! stress majorization with the hierarchy's y-axis constraints.
//!
//! The function is C's `stress_majorization_with_hierarchy` verbatim: the
//! dense majorization skeleton of `stress.c` (same packed Laplacian, same
//! `constant_term`, same stress test) with two differences — the y axis is
//! solved by the constrained block solver (`quad_prog_solve`) instead of the
//! conjugate gradient, and the initialization is the hierarchy's own
//! (`compute_y_coords` + `IMDS_given_dim`) when `smart_ini` is set.
//!
//! C's `levels_gap` reaches the solver as a float; the coordinates are
//! double until the float `coords` copy, exactly as C narrows them.

use crate::common::rng::{GlibcRand, Lcg48};
use crate::layout::neato::compute_hierarchy::compute_hierarchy;
use crate::layout::neato::matrix::{
    conjugate_gradient_mkernel, invert_sqrt_vec, invert_vec, orthog1, right_mult_with_vector_ff,
    set_vector_valf, sqrt_vecf, square_vec, vectors_inner_productf, vectors_mult_additionf,
};
use crate::layout::neato::opt_arrangement::compute_y_coords;
use crate::layout::neato::quad_prog_solve::{constrained_majorization_new_with_gaps, CMajEnv};
use crate::layout::neato::smart_ini_x::imds_given_dim;
use crate::layout::neato::state::{VtxData, MODEL_CIRCUIT, MODEL_MDS, MODEL_SUBSET};
use crate::layout::neato::stress::{
    circuit_model, compute_apsp_artificial_weights_packed, compute_apsp_packed, init_layout,
    mds_model, stress_majorization_kd_mkernel, NodeView, OPT_SMART_INIT, TOLERANCE_CG,
};
use crate::layout::Diagnostics;

/// constrained_majorization.c:32 — `localConstrMajorIterations`.
const LOCAL_CONSTR_MAJOR_ITERATIONS: i32 = 15;

/// constrained_majorization.c:33 — `levels_sep_tol`.
const LEVELS_SEP_TOL: f64 = 1e-1;

/// constrained_majorization.c:35-445 — `stress_majorization_with_hierarchy`.
/// Returns C's `iterations` (or -1 on the dead CG failure).
#[allow(clippy::too_many_arguments)]
pub fn stress_majorization_with_hierarchy(
    graph: &mut [VtxData],
    n: usize,
    d_coords: &mut [Vec<f64>],
    nodes: &NodeView,
    dim: usize,
    opts: i32,
    model: i32,
    maxi: i32,
    levels_gap: f64,
    epsilon: f64,
    rng48: &mut Lcg48,
    rng: &mut GlibcRand,
    diag: &mut Diagnostics,
) -> i32 {
    let mut iterations: i32 = 0;

    // to compensate noises, we never consider gaps smaller than 'abs_tol'
    let abs_tol = 1e-2;
    // additionally, never smaller than 'abs_tol' * <avg_gap>
    let relative_tol = LEVELS_SEP_TOL;
    let conj_tol = TOLERANCE_CG; // tolerance of Conjugate Gradient
    let smart_ini = opts & OPT_SMART_INIT != 0;

    let mut directionality_exist = false;
    if graph[0].edists.is_some() {
        for i in 0..n {
            if let Some(d) = graph[i].edists.as_ref() {
                for j in 1..d.len() {
                    directionality_exist |= d[j] != 0;
                }
            }
        }
    }
    if !directionality_exist {
        return stress_majorization_kd_mkernel(
            graph, n, d_coords, nodes, dim, opts, model, maxi, epsilon, rng48, rng, diag,
        );
    }

    let ordering: Vec<i32>;
    let levels: Vec<i32>;
    let num_levels: usize;

    if smart_ini {
        if dim > 2 {
            // the dim == 2 case is handled below
            if stress_majorization_kd_mkernel(
                graph,
                n,
                &mut d_coords[1..],
                nodes,
                dim - 1,
                opts,
                model,
                15,
                epsilon,
                rng48,
                rng,
                diag,
            ) < 0
            {
                return -1;
            }
            // now copy the y-axis into the (dim-1)-axis
            for i in 0..n {
                d_coords[dim - 1][i] = d_coords[1][i];
            }
        }

        let (x, y) = {
            let (lo, hi) = d_coords.split_at_mut(1);
            (&mut lo[0], &mut hi[0])
        };
        if compute_y_coords(graph, n, y, n, rng, diag) {
            return -1;
        }
        match compute_hierarchy(graph, n, abs_tol, relative_tol, Some(y), rng, diag) {
            Some(h) => (ordering, levels, num_levels) = (h.ordering, h.levels, h.num_levels),
            None => return -1,
        }
        if num_levels < 1 {
            // no hierarchy found, use faster algorithm
            return stress_majorization_kd_mkernel(
                graph, n, d_coords, nodes, dim, opts, model, maxi, epsilon, rng48, rng, diag,
            );
        }

        if levels_gap > 0.0 {
            // ensure that levels are separated in the initial layout
            let mut displacement = 0.0f64;
            for i in 0..num_levels {
                displacement += (levels_gap
                    - (y[ordering[levels[i] as usize] as usize] + displacement
                        - y[ordering[levels[i] as usize - 1] as usize]))
                    .max(0.0);
                let stop = if i < num_levels - 1 {
                    levels[i + 1] as usize
                } else {
                    n
                };
                for j in levels[i] as usize..stop {
                    y[ordering[j] as usize] += displacement;
                }
            }
        }
        if dim == 2 {
            if imds_given_dim(graph, n, y, x, epsilon, rng, diag) {
                return -1;
            }
        }
    } else {
        init_layout(n, dim, d_coords, nodes, rng48);
        match compute_hierarchy(graph, n, abs_tol, relative_tol, None, rng, diag) {
            Some(h) => (ordering, levels, num_levels) = (h.ordering, h.levels, h.num_levels),
            None => return -1,
        }
    }
    if n == 1 {
        return 0;
    }

    // Compute the all-pairs-shortest-distances matrix
    if maxi == 0 {
        return iterations;
    }

    let dij: Option<Vec<f32>> = match model {
        MODEL_SUBSET => Some(compute_apsp_artificial_weights_packed(graph, n)),
        MODEL_CIRCUIT => circuit_model(graph, n),
        MODEL_MDS => mds_model(graph, n),
        _ => None,
    };
    let mut dij = match dij {
        Some(d) => d,
        None => compute_apsp_packed(graph, n),
    };

    let length = n + n * (n - 1) / 2;

    if !smart_ini {
        // for numerical stability, scale down the layout
        // no jiggling, might conflict with constraints
        let mut max = 1.0f64;
        for i in 0..dim {
            for j in 0..n {
                max = max.max(d_coords[i][j].abs());
            }
        }
        for i in 0..dim {
            for j in 0..n {
                d_coords[i][j] *= 10.0 / max;
            }
        }
    }

    if levels_gap > 0.0 {
        let sum1 = (n * (n - 1) / 2) as f64;
        let mut sum2 = 0.0f64;
        let mut count = 0usize;
        for i in 0..n.saturating_sub(1) {
            count += 1; // skip self distance
            for j in i + 1..n {
                sum2 += crate::layout::neato::kkutils::distance_kd(d_coords, dim, i, j)
                    / dij[count] as f64;
                count += 1;
            }
        }
        let scale_ratio = (sum2 / sum1) as f32;
        for slot in dij.iter_mut().take(length) {
            *slot *= scale_ratio;
        }
    }

    // Layout initialization
    for i in 0..dim {
        orthog1(n, &mut d_coords[i]);
    }

    // for the y-coords, don't center them, but translate them so y[0]=0
    let y_0 = d_coords[1][0];
    for i in 0..n {
        d_coords[1][i] -= y_0;
    }

    let mut coords: Vec<Vec<f32>> = d_coords[..dim]
        .iter()
        .map(|row| row[..n].iter().map(|&v| v as f32).collect())
        .collect();

    // the constant term in the stress sum, \sum_{i<j} w_ij d_ij^2
    let constant_term = (n * (n - 1) / 2) as f64;

    // Laplacian computation
    let lap_length = n + n * (n - 1) / 2;
    let mut lap2 = dij;
    square_vec(lap_length, &mut lap2);
    // compute off-diagonal entries
    invert_vec(lap_length, &mut lap2);

    // compute diagonal entries
    let mut degrees = vec![0.0f64; n];
    let mut count = 0usize;
    for i in 0..n.saturating_sub(1) {
        let mut degree = 0.0f64;
        count += 1; // skip main diag entry
        for j in 1..n - i {
            let val = lap2[count];
            degree += val as f64;
            degrees[i + j] -= val as f64;
            count += 1;
        }
        degrees[i] -= degree;
    }
    let mut step = n;
    let mut count = 0usize;
    for i in 0..n {
        lap2[count] = degrees[i] as f32;
        count += step;
        step -= 1;
    }

    let mut b = vec![vec![0.0f32; n]; dim];
    let mut tmp_coords = vec![0.0f32; n];
    let mut dist_accumulator = vec![0.0f32; n];
    let mut lap1 = vec![0.0f32; lap_length];

    let mut old_stress = f64::MAX; // at least one iteration

    let mut cmaj_env = CMajEnv::new(&lap2, n, ordering, levels, num_levels);

    let mut converged = false;
    iterations = 0;
    while iterations < maxi && !converged {
        // First, construct the Laplacian of 1/(d_ij*|p_i-p_j|)
        for d in degrees.iter_mut() {
            *d = 0.0;
        }
        sqrt_vecf(lap_length, &lap2, &mut lap1);
        let mut count = 0usize;
        for i in 0..n.saturating_sub(1) {
            let len = n - i - 1;
            // init 'dist_accumulator' with zeros
            set_vector_valf(n, 0.0, &mut dist_accumulator);

            // put into 'dist_accumulator' all squared distances between
            // 'i' and 'i'+1,...,'n'-1
            for k in 0..dim {
                set_vector_valf(len, coords[k][i], &mut tmp_coords);
                vectors_mult_additionf(len, &mut tmp_coords, -1.0, &coords[k][i + 1..]);
                square_vec(len, &mut tmp_coords);
                for j in 0..len {
                    dist_accumulator[j] += tmp_coords[j];
                }
            }

            // convert to 1/d_{ij}
            invert_sqrt_vec(len, &mut dist_accumulator);
            // detect overflows
            for j in 0..len {
                if dist_accumulator[j] >= f32::MAX || dist_accumulator[j] < 0.0 {
                    dist_accumulator[j] = 0.0;
                }
            }

            count += 1; // save place for the main diagonal entry
            let mut degree = 0.0f64;
            for j in 0..len {
                lap1[count] *= dist_accumulator[j];
                let val = lap1[count];
                degree += val as f64;
                degrees[i + j + 1] -= val as f64;
                count += 1;
            }
            degrees[i] -= degree;
        }
        let mut step = n;
        let mut count = 0usize;
        for i in 0..n {
            lap1[count] = degrees[i] as f32;
            count += step;
            step -= 1;
        }

        // Now compute b[] (L^(X(t))*X(t))
        for k in 0..dim {
            // b[k] := lap1*coords[k]
            right_mult_with_vector_ff(&lap1, n, &coords[k], &mut b[k]);
        }

        // compute new stress (the Laplacians are negated, so we subtract
        // instead of add and vice versa)
        let mut new_stress = 0.0f64;
        for k in 0..dim {
            new_stress += vectors_inner_productf(n, &coords[k], &b[k]);
        }
        new_stress *= 2.0;
        new_stress += constant_term; // only after mult by 2
        for k in 0..dim {
            right_mult_with_vector_ff(&lap2, n, &coords[k], &mut tmp_coords);
            new_stress -= vectors_inner_productf(n, &coords[k], &tmp_coords);
        }

        // check for convergence
        converged = (new_stress - old_stress).abs() / (old_stress + 1e-10).abs() < epsilon;
        // in the first iteration we allow a stress increase, which might
        // result from imposing constraints
        converged |= iterations > 1 && new_stress > old_stress;
        old_stress = new_stress;

        for k in 0..dim {
            if k == 1 {
                // use the quad solver in the y-dimension
                constrained_majorization_new_with_gaps(
                    &mut cmaj_env,
                    &b[k],
                    &mut coords[k],
                    LOCAL_CONSTR_MAJOR_ITERATIONS,
                    levels_gap as f32,
                );
            } else {
                // use conjugate gradient for all dimensions except y
                let _ = conjugate_gradient_mkernel(
                    &lap2,
                    &mut coords[k],
                    &mut b[k],
                    n,
                    conj_tol,
                    n,
                    diag,
                );
            }
        }
        iterations += 1;
    }

    for i in 0..dim {
        for j in 0..n {
            d_coords[i][j] = coords[i][j] as f64;
        }
    }

    iterations
}
