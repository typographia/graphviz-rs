//! `lib/neatogen/constrained_majorization_ipsep.c` — `stress_majorization_cola`,
//! the IPSEPCOLA solver `mode=ipsep` runs.
//!
//! Same dense stress-majorization skeleton as the hierarchy solver, but each
//! axis is projected onto a set of separation constraints every iteration
//! (`constrained_majorization_vpsc`), and the non-overlap constraints are
//! regenerated from the current placement.  `nsizeScale` grows the boxes from
//! 10% to 100% so the layout is untangled gradually; when it is still tiny
//! there are no non-overlap constraints at all and the axis falls back to
//! plain conjugate gradient.
//!
//! With clusters the Laplacian is enlarged by two dummy variables per cluster
//! (`n += 2 * nclusters`) whose mutual entries are `1/maxEdgeLen^2`, which is
//! what pulls each cluster together.

use crate::common::rng::GlibcRand;
use crate::common::rng::Lcg48;
use crate::layout::neato::matrix::{
    conjugate_gradient_mkernel, invert_sqrt_vec, invert_vec, orthog1,
    right_mult_with_vector_ff, set_vector_valf, sqrt_vecf, square_vec, vectors_inner_productf,
    vectors_mult_additionf,
};
use crate::layout::neato::quad_prog_vpsc::{
    constrained_majorization_vpsc, generate_nonoverlap_constraints, init_cmaj_vpsc,
    remove_overlaps, IpsSepOptions,
};
use crate::layout::neato::state::{VtxData, MODEL_CIRCUIT, MODEL_MDS, MODEL_SUBSET};
use crate::layout::neato::stress::{
    circuit_model, compute_apsp_artificial_weights_packed, compute_apsp_packed, init_layout,
    mds_model, NodeView, TOLERANCE_CG,
};
use crate::layout::Diagnostics;

/// constrained_majorization_ipsep.c:57 — `localConstrMajorIterations`.
const LOCAL_CONSTR_MAJOR_ITERATIONS: i32 = 1000;

/// `stress_majorization_cola` (constrained_majorization_ipsep.c:59-469).
#[allow(clippy::too_many_arguments)]
pub fn stress_majorization_cola(
    graph: &mut [VtxData],
    n: usize,
    d_coords: &mut [Vec<f64>],
    nodes: &NodeView,
    dim: usize,
    model: i32,
    maxi: i32,
    opt: &mut IpsSepOptions,
    epsilon: f64,
    rng48: &mut Lcg48,
    rand: &mut GlibcRand,
    diag: &mut Diagnostics,
) -> i32 {
    let mut iterations = 0i32;
    let orig_n = n;

    init_layout(n, dim, d_coords, nodes, rng48);
    if n == 1 {
        return 0;
    }

    let mut max_edge_len = 0.0f32;
    for i in 0..n {
        for j in 1..graph[i].edges.len() {
            if let Some(w) = graph[i].ewgts.as_ref() {
                max_edge_len = max_edge_len.max(w[j]);
            }
        }
    }

    if maxi == 0 {
        return iterations;
    }

    // C also computes `diameter` here and never reads it
    let mut dij = match model {
        MODEL_SUBSET => Some(compute_apsp_artificial_weights_packed(graph, n)),
        MODEL_CIRCUIT => circuit_model(graph, n),
        MODEL_MDS => mds_model(graph, n),
        _ => None,
    };
    let dij = match dij.take() {
        Some(d) => d,
        None => compute_apsp_packed(graph, n),
    };

    // for numerical stability, scale down the layout — no jiggling, it might
    // conflict with the constraints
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

    for i in 0..dim {
        orthog1(n, &mut d_coords[i]);
    }
    // for the y-coords, don't center them, but translate them so y[0] = 0
    let y_0 = d_coords[1][0];
    for i in 0..n {
        d_coords[1][i] -= y_0;
    }

    // Laplacian computation
    let mut lap_length = n + n * (n - 1) / 2;
    let mut nn = n;
    let mut lap2: Vec<f32> = dij;
    square_vec(lap_length, &mut lap2);
    invert_vec(lap_length, &mut lap2);

    if opt.clusters.nclusters > 0 {
        nn = n + opt.clusters.nclusters * 2;
        let clap_length = nn + nn * (nn - 1) / 2;
        let mut clap = vec![0.0f32; clap_length];
        let mut c0 = 0usize;
        let mut c1 = 0usize;
        for i in 0..nn {
            for j in 0..nn - i {
                let v = if i < n && j < n - i {
                    c0 += 1;
                    lap2[c0 - 1]
                } else if j == 1 && i % 2 == 1 {
                    let mut v = max_edge_len;
                    v *= v;
                    if v > 0.01f32 {
                        v = 1.0f32 / v;
                    }
                    v
                } else {
                    0.0
                };
                clap[c1] = v;
                c1 += 1;
            }
        }
        lap2 = clap;
        lap_length = clap_length;
    }
    let n = nn;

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

    let mut coords: Vec<Vec<f32>> = (0..dim)
        .map(|i| {
            (0..n)
                .map(|j| if j < orig_n { d_coords[i][j] as f32 } else { 0.0 })
                .collect()
        })
        .collect();

    // the constant term in the stress sum, \sum_{i<j} w_ij d_ij^2
    let constant_term = (n * (n - 1) / 2) as f32;

    let mut b: Vec<Vec<f32>> = vec![vec![0.0f32; n]; dim];
    let mut tmp_coords = vec![0.0f32; n];
    let mut dist_accumulator = vec![0.0f32; n];
    let mut old_stress = f64::MAX; // at least one iteration

    let Some(mut cmaj_env_hor) = init_cmaj_vpsc(n, Some(&lap2), graph, opt, 0, rand, diag) else {
        return -1;
    };
    let Some(mut cmaj_env_vrt) =
        init_cmaj_vpsc(n, Some(&lap2), graph, opt, opt.diredges, rand, diag)
    else {
        return -1;
    };

    let mut lap1 = vec![0.0f32; lap_length];
    let mut nsize_scale = 0.0f64;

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
            set_vector_valf(n, 0.0, &mut dist_accumulator);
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
            right_mult_with_vector_ff(&lap1, n, &coords[k], &mut b[k]);
        }

        // compute new stress; the Laplacians are negated, so subtract instead
        // of add and vice versa
        let mut new_stress = 0.0f64;
        for k in 0..dim {
            new_stress += vectors_inner_productf(n, &coords[k], &b[k]);
        }
        new_stress *= 2.0;
        new_stress += constant_term as f64;
        for k in 0..dim {
            right_mult_with_vector_ff(&lap2, n, &coords[k], &mut tmp_coords);
            new_stress -= vectors_inner_productf(n, &coords[k], &tmp_coords);
        }

        // check for convergence
        converged = new_stress < old_stress
            && (new_stress - old_stress).abs() / (old_stress + 1e-10).abs() < epsilon;
        // in the first iteration a stress increase is allowed, since imposing
        // the constraints may cost stress
        old_stress = new_stress;

        // grow the node boxes gradually to avoid local minima
        if (iterations >= maxi - 1 || converged)
            && opt.noverlap == 1
            && nsize_scale < 0.999
        {
            nsize_scale += 0.1;
            iterations = 0;
            converged = false;
        }

        if opt.noverlap == 1 && nsize_scale > 0.001 {
            generate_nonoverlap_constraints(
                &mut cmaj_env_hor,
                nsize_scale as f32,
                &mut coords,
                0,
                nsize_scale >= 0.5,
                opt,
            );
        }
        if cmaj_env_hor.m > 0 {
            constrained_majorization_vpsc(
                &mut cmaj_env_hor,
                &b[0],
                &mut coords[0],
                LOCAL_CONSTR_MAJOR_ITERATIONS,
            );
        } else {
            // no constraints: plain conjugate gradient is much faster.  C
            // tests the result for `< 0`, which the function (returning 0 or
            // 1) can never produce — the arm is dead.
            conjugate_gradient_mkernel(&lap2, &mut coords[0], &mut b[0], n, TOLERANCE_CG, n, diag);
        }
        if opt.noverlap == 1 && nsize_scale > 0.001 {
            generate_nonoverlap_constraints(
                &mut cmaj_env_vrt,
                nsize_scale as f32,
                &mut coords,
                1,
                false,
                opt,
            );
        }
        if cmaj_env_vrt.m > 0 {
            // C tests `< 0` here too; the function never returns a negative
            constrained_majorization_vpsc(
                &mut cmaj_env_vrt,
                &b[1],
                &mut coords[1],
                LOCAL_CONSTR_MAJOR_ITERATIONS,
            );
        } else {
            conjugate_gradient_mkernel(
                &lap2,
                &mut coords[1],
                &mut b[1],
                n,
                TOLERANCE_CG,
                n,
                diag,
            );
        }
        iterations += 1;
    }
    if iterations < 0 {
        // the aborted path skips the post-process, exactly like C's goto
        return iterations;
    }

    if opt.noverlap == 2 {
        remove_overlaps(orig_n, &mut coords, opt, rand, diag);
    }

    for i in 0..dim {
        for j in 0..orig_n {
            d_coords[i][j] = coords[i][j] as f64;
        }
    }

    iterations
}
