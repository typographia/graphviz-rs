//! `lib/neatogen/smart_ini_x.c` — the smart (self) initializer for the
use crate::common::rng::GlibcRand;
use crate::layout::neato::kkutils::compute_apsp;
use crate::layout::neato::matrix::{
    conjugate_gradient_f, copy_vector, norm, scadd, vectors_inner_product,
};
use crate::layout::neato::state::VtxData;
fn standardize(orthog: &mut [f64], nvtxs: usize) {
    let mut avg = 0.0f64;
    for i in 0..nvtxs {
        avg += orthog[i];
    }
    avg /= nvtxs as f64;
    for i in 0..nvtxs {
        orthog[i] -= avg;
    }
    let len = norm(orthog, nvtxs - 1);
    if len.abs() < f64::EPSILON {
        return;
    }
    let fac = 1.0 / len;
    for slot in orthog.iter_mut().take(nvtxs) {
        *slot *= fac;
    }
}
fn mat_mult_vec_orthog(
    mat: &[Vec<f32>],
    dim1: usize,
    dim2: usize,
    vec: &[f64],
    result: &mut [f64],
    orthog: &[f64],
) {
    for i in 0..dim1 {
        let mut sum = 0.0f64;
        for j in 0..dim2 {
            sum += mat[i][j] as f64 * vec[j];
        }
        result[i] = sum;
    }
    let alpha = -vectors_inner_product(dim1, result, orthog);
    scadd(result, dim1 - 1, alpha, orthog);
}
fn power_iteration_orthog(
    square_mat: &[Vec<f32>],
    n: usize,
    neigs: usize,
    eigs: &mut [Vec<f64>],
    evals: &mut [f64],
    orthog: &[f64],
    p_iteration_threshold: f64,
    rand: &mut GlibcRand,
) {
    let neigs = neigs.min(n);
    let tol = 1.0 - p_iteration_threshold;
    let mut last = vec![0.0f64; n];
    let mut tmp = vec![0.0f64; n];
    let mut i = 0usize;
    let mut reached_exit = false;
    while i < neigs {
        let mut curr = vec![0.0f64; n];
        loop {
            for slot in curr.iter_mut() {
                *slot = (rand.rand() % 100) as f64;
            }
            let alpha = -vectors_inner_product(n, orthog, &curr);
            scadd(&mut curr, n - 1, alpha, orthog);
            for j in 0..i {
                let alpha = -vectors_inner_product(n, &eigs[j], &curr);
                scadd(&mut curr, n - 1, alpha, &eigs[j]);
            }
            let len = norm(&curr, n - 1);
            if len < 1e-10 {
                continue;
            }
            for slot in curr.iter_mut() {
                *slot *= 1.0 / len;
            }
            break;
        }
        let mut angle = 0.0f64;
        let mut len;
        loop {
            copy_vector(n, &curr, &mut last);
            mat_mult_vec_orthog(square_mat, n, n, &curr, &mut tmp, orthog);
            copy_vector(n, &tmp, &mut curr);
            for j in 0..i {
                let alpha = -vectors_inner_product(n, &eigs[j], &curr);
                scadd(&mut curr, n - 1, alpha, &eigs[j]);
            }
            len = norm(&curr, n - 1);
            if len < 1e-10 {
                reached_exit = true;
                break;
            }
            for slot in curr.iter_mut() {
                *slot *= 1.0 / len;
            }
            angle = vectors_inner_product(n, &curr, &last);
            if angle.abs() >= tol {
                break;
            }
        }
        if reached_exit {
            break;
        }
        evals[i] = angle * len;
        eigs[i] = curr;
        i += 1;
    }
    if reached_exit {
        while i < neigs {
            let mut curr = vec![0.0f64; n];
            for slot in curr.iter_mut() {
                *slot = (rand.rand() % 100) as f64;
            }
            for j in 0..i {
                let alpha = -vectors_inner_product(n, &eigs[j], &curr);
                scadd(&mut curr, n - 1, alpha, &eigs[j]);
            }
            let len = norm(&curr, n - 1);
            for slot in curr.iter_mut() {
                *slot *= 1.0 / len;
            }
            evals[i] = 0.0;
            eigs[i] = curr;
            i += 1;
        }
    }
    for i in 0..neigs.saturating_sub(1) {
        let mut largest_index = i;
        let mut largest_eval = evals[largest_index];
        for j in i + 1..neigs {
            if largest_eval < evals[j] {
                largest_index = j;
                largest_eval = evals[largest_index];
            }
        }
        if largest_index != i {
            eigs.swap(i, largest_index);
            evals[largest_index] = evals[i];
            evals[i] = largest_eval;
        }
    }
}
fn compute_avgs(dij: &[Vec<i32>], n: usize) -> (Vec<f32>, f32) {
    let mut row_avg = vec![0.0f32; n];
    let mut sum = 0.0f64;
    for i in 0..n {
        let mut sum_row = 0.0f64;
        for j in 0..n {
            let d = dij[i][j] as f64;
            sum += d * d;
            sum_row += d * d;
        }
        row_avg[i] = (sum_row / n as f64) as f32;
    }
    (row_avg, (sum / (n as f64 * n as f64)) as f32)
}
fn compute_bij(dij: &[Vec<i32>], n: usize) -> Vec<Vec<f32>> {
    let (row_avg, all_avg) = compute_avgs(dij, n);
    let mut bij = vec![vec![0.0f32; n]; n];
    for i in 0..n {
        for j in 0..=i {
            let d = dij[i][j] as f32;
            let v = -d * d + row_avg[i] + row_avg[j] - all_avg;
            bij[i][j] = v;
            bij[j][i] = v;
        }
    }
    bij
}
fn cmds_orthog(
    n: usize,
    dim: usize,
    eigs: &mut [Vec<f64>],
    tol: f64,
    orthog: &[f64],
    dij: &[Vec<i32>],
    rand: &mut GlibcRand,
) {
    let bij = compute_bij(dij, n);
    let mut evals = vec![0.0f64; dim];
    let mut orthog_aux = orthog.to_vec();
    standardize(&mut orthog_aux, n);
    power_iteration_orthog(&bij, n, dim, eigs, &mut evals, &orthog_aux, tol, rand);
    for i in 0..dim {
        let scale = evals[i].abs().sqrt();
        for j in 0..n {
            eigs[i][j] *= scale;
        }
    }
}
pub fn imds_given_dim(
    graph: &[VtxData],
    n: usize,
    given_coords: &mut [f64],
    new_coords: &mut [f64],
    conj_tol: f64,
    rand: &mut GlibcRand,
    diag: &mut crate::layout::Diagnostics,
) -> bool {
    const SCALE_FACTOR: i32 = 256;
    let mut dij = compute_apsp(graph, n);
    for i in 0..n {
        for j in 0..n {
            dij[i][j] *= SCALE_FACTOR;
        }
    }
    let x = given_coords;
    let y = new_coords;
    let mut sum1 = 0.0f64;
    let mut sum2 = 0.0f64;
    for i in 1..n {
        for j in 0..i {
            let d = dij[i][j] as f64;
            let diff = (x[i] - x[j]).abs();
            sum1 += 1.0 / d * diff;
            sum2 += 1.0 / (d * d) * diff * diff;
        }
    }
    let uni_length = if sum2.is_infinite() { 0.0 } else { sum1 / sum2 };
    for slot in x.iter_mut().take(n) {
        *slot *= uni_length;
    }
    let mut eigs = vec![y.to_vec()];
    cmds_orthog(n, 1, &mut eigs, conj_tol, x, &dij, rand);
    y.copy_from_slice(&eigs[0]);
    let mut lap = vec![vec![0.0f32; n]; n];
    for i in 0..n {
        let mut degree = 0.0f32;
        for j in 0..n {
            if j == i {
                continue;
            }
            let d = dij[i][j] as f32;
            let w = -1.0f32 / (d * d);
            lap[i][j] = w;
            degree -= w;
        }
        lap[i][i] = degree;
    }
    for i in 1..n {
        let pos_i = x[i];
        for j in 0..i {
            let d = dij[i][j] as f64;
            let diff = d * d - (pos_i - x[j]) * (pos_i - x[j]);
            dij[i][j] = if diff > 0.0 { diff.sqrt() as i32 } else { 0 };
            dij[j][i] = dij[i][j];
        }
    }
    let mut balance = vec![0.0f64; n];
    for i in 0..n {
        let pos_i = y[i];
        balance[i] = 0.0;
        for j in 0..n {
            if j == i {
                continue;
            }
            let w = dij[i][j] as f32 * -lap[i][j];
            if pos_i >= y[j] {
                balance[i] += w as f64;
            } else {
                balance[i] -= w as f64;
            }
        }
    }
    let mut converged = false;
    let mut iterations2 = 0usize;
    while iterations2 < 200 && !converged {
        let _ = conjugate_gradient_f(&lap, y, &balance, n, conj_tol, n, true, diag);
        converged = true;
        for i in 0..n {
            let pos_i = y[i];
            let mut b = 0.0f64;
            for j in 0..n {
                if j == i {
                    continue;
                }
                let w = dij[i][j] as f32 * -lap[i][j];
                if pos_i >= y[j] {
                    b += w as f64;
                } else {
                    b -= w as f64;
                }
            }
            if b != balance[i] && (1.0 - b / balance[i]).abs() > 1e-5 {
                converged = false;
                balance[i] = b;
            }
        }
        iterations2 += 1;
    }
    if uni_length.abs() >= f64::EPSILON {
        for i in 0..n {
            x[i] /= uni_length;
            y[i] /= uni_length;
        }
    }
    false
}
