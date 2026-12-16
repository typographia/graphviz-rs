//! `lib/neatogen/constrained_majorization_ipsep.c` — `stress_majorization_cola`,
use crate::common::rng::GlibcRand;
use crate::common::rng::Lcg48;
use crate::layout::Diagnostics;
use crate::layout::neato::matrix::{
    conjugate_gradient_mkernel, invert_sqrt_vec, invert_vec, orthog1, right_mult_with_vector_ff,
    set_vector_valf, sqrt_vecf, square_vec, vectors_inner_productf, vectors_mult_additionf,
};
use crate::layout::neato::quad_prog_vpsc::{
    IpsSepOptions, constrained_majorization_vpsc, generate_nonoverlap_constraints, init_cmaj_vpsc,
    remove_overlaps,
};
use crate::layout::neato::state::{MODEL_CIRCUIT, MODEL_MDS, MODEL_SUBSET, VtxData};
use crate::layout::neato::stress::{
    NodeView, TOLERANCE_CG, circuit_model, compute_apsp_artificial_weights_packed,
    compute_apsp_packed, init_layout, mds_model,
};
const LOCAL_CONSTR_MAJOR_ITERATIONS: i32 = 1000;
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
    let y_0 = d_coords[1][0];
    for i in 0..n {
        d_coords[1][i] -= y_0;
    }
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
    let mut degrees = vec![0.0f64; n];
    let mut count = 0usize;
    for i in 0..n.saturating_sub(1) {
        let mut degree = 0.0f64;
        count += 1;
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
                .map(|j| {
                    if j < orig_n {
                        d_coords[i][j] as f32
                    } else {
                        0.0
                    }
                })
                .collect()
        })
        .collect();
    let constant_term = (n * (n - 1) / 2) as f32;
    let mut b: Vec<Vec<f32>> = vec![vec![0.0f32; n]; dim];
    let mut tmp_coords = vec![0.0f32; n];
    let mut dist_accumulator = vec![0.0f32; n];
    let mut old_stress = f64::MAX;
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
            invert_sqrt_vec(len, &mut dist_accumulator);
            for j in 0..len {
                if dist_accumulator[j] >= f32::MAX || dist_accumulator[j] < 0.0 {
                    dist_accumulator[j] = 0.0;
                }
            }
            count += 1;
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
        for k in 0..dim {
            right_mult_with_vector_ff(&lap1, n, &coords[k], &mut b[k]);
        }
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
        converged = new_stress < old_stress
            && (new_stress - old_stress).abs() / (old_stress + 1e-10).abs() < epsilon;
        old_stress = new_stress;
        if (iterations >= maxi - 1 || converged) && opt.noverlap == 1 && nsize_scale < 0.999 {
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
            constrained_majorization_vpsc(
                &mut cmaj_env_vrt,
                &b[1],
                &mut coords[1],
                LOCAL_CONSTR_MAJOR_ITERATIONS,
            );
        } else {
            conjugate_gradient_mkernel(&lap2, &mut coords[1], &mut b[1], n, TOLERANCE_CG, n, diag);
        }
        iterations += 1;
    }
    if iterations < 0 {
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
