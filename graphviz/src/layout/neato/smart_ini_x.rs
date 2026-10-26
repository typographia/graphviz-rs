//! `lib/neatogen/smart_ini_x.c` — the smart (self) initializer for the
//! `mode=hier` layout: given the hierarchy energy's y axis, it derives the x
//! axis by classical MDS in the subspace orthogonal to `1`, then refines the
//! pair by stress majorization of the residual distances.
//!
//! Three C details decide byte equality:
//!
//! * `power_iteration_orthog` seeds each guess with `rand() % 100` from the
//!   SHARED glibc stream (`n` draws per guess, plus `n` per retry), so the
//!   number of draws the port makes must match C's exactly.
//! * `standardize` uses `norm(vec, n-1)` — the 2-norm over `n` entries — and
//!   the `DBL_EPSILON` guard skips the scaling of a degenerate vector.
//! * `compute_Bij` is entirely float32 (`-(float)Dij*Dij + row_avg[i] +
//!   row_avg[j] - all_avg`), while the power iteration runs in double; the
//!   width of each accumulation is transcribed, not unified.
//!
//! `IMDS_given_dim`'s residual matrix overwrites `Dij` with TRUNCATED
//! integers (`(DistType)sqrt(diff)`), and the balance vector then reads those
//! integers against the untouched `1/Dij^2` Laplacian.

use crate::common::rng::GlibcRand;
use crate::layout::neato::kkutils::compute_apsp;
use crate::layout::neato::matrix::{
    conjugate_gradient_f, copy_vector, norm, scadd, vectors_inner_product,
};
use crate::layout::neato::state::VtxData;

/// smart_ini_x.c:20-38 — `standardize`: centralize, then scale to unit norm
/// (a degenerate length leaves the vector centered but unscaled).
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

/// smart_ini_x.c:40-57 — `mat_mult_vec_orthog`: `mat*vec`, then subtract the
/// result's component along `orthog`.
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

/// smart_ini_x.c:59-167 — `power_iteration_orthog`: power iteration inside
/// the subspace orthogonal to `orthog`, returning the `neigs` largest
/// eigenvectors (as columns) and their Rayleigh quotients.
///
/// The `goto choose` retry (a guess colinear with the previous ones) is
/// unbounded exactly as C's is; the `goto exit` (the iteration reached the
/// null space) fills the REMAINING eigenvectors with random guesses and zero
/// eigenvalues, then the selection sort puts the eigenvectors in descending
/// eigenvalue order.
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
        // guess the i-th eigenvector (goto choose)
        loop {
            for slot in curr.iter_mut() {
                *slot = (rand.rand() % 100) as f64;
            }
            let alpha = -vectors_inner_product(n, orthog, &curr);
            scadd(&mut curr, n - 1, alpha, orthog);
            // orthogonalize against higher eigenvectors
            for j in 0..i {
                let alpha = -vectors_inner_product(n, &eigs[j], &curr);
                scadd(&mut curr, n - 1, alpha, &eigs[j]);
            }
            let len = norm(&curr, n - 1);
            if len < 1e-10 {
                // colinear with previous ones: choose again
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
            // orthogonalize against higher eigenvectors
            for j in 0..i {
                let alpha = -vectors_inner_product(n, &eigs[j], &curr);
                scadd(&mut curr, n - 1, alpha, &eigs[j]);
            }
            len = norm(&curr, n - 1);
            if len < 1e-10 {
                // reached the null space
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
        // the Rayleigh quotient (up to orthogonalization errors)
        evals[i] = angle * len;
        eigs[i] = curr;
        i += 1;
    }

    if reached_exit {
        // the smallest eigenvectors are probably associated with eigenvalue
        // 0, where power iteration is dangerous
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

    // sort vectors by their evals (selection sort, descending)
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
            eigs.swap(i, largest_index); // C's copy through tmp_vec
            evals[largest_index] = evals[i];
            evals[i] = largest_eval;
        }
    }
}

/// smart_ini_x.c:169-189 — `compute_avgs`: per-row mean square and the
/// global mean square.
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

/// smart_ini_x.c:191-213 — `compute_Bij`: the double-centered squared
/// distance matrix, in float32.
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

/// smart_ini_x.c:215-236 — `CMDS_orthog`: the classical MDS step in the
/// subspace orthogonal to `orthog`.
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

/// smart_ini_x.c:238-383 — `IMDS_given_dim`.  `given_coords` is the y axis
/// the hierarchy produced; `new_coords` receives the x axis.  Returns C's
/// `rv` (only the CG failure, which cannot happen: `conjugate_gradient_f`
/// returns 0/1 and the caller tests `< 0`).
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
    // scaling up the distances so the sqrt below is exact for integers
    for i in 0..n {
        for j in 0..n {
            dij[i][j] *= SCALE_FACTOR;
        }
    }

    let x = given_coords;
    let y = new_coords;

    // the uniform edge length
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

    // smart ini:
    let mut eigs = vec![y.to_vec()];
    cmds_orthog(n, 1, &mut eigs, conj_tol, x, &dij, rand);
    y.copy_from_slice(&eigs[0]);

    // compute Laplacian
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

    // compute residual distances
    for i in 1..n {
        let pos_i = x[i];
        for j in 0..i {
            let d = dij[i][j] as f64;
            let diff = d * d - (pos_i - x[j]) * (pos_i - x[j]);
            dij[i][j] = if diff > 0.0 { diff.sqrt() as i32 } else { 0 };
            dij[j][i] = dij[i][j];
        }
    }

    // compute the balance vector
    let mut balance = vec![0.0f64; n];
    for i in 0..n {
        let pos_i = y[i];
        balance[i] = 0.0;
        for j in 0..n {
            if j == i {
                continue;
            }
            // C: `Dij[i][j] * (-lap[i][j])` — int * float, so the PRODUCT is
            // float; only the accumulation into the double balance widens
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
        // C: `if (conjugate_gradient_f(...) < 0)` — the CG returns 0/1, so the
        // failure arm is dead; keep the call for its side effects.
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
