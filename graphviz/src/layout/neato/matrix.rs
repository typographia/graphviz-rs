//! `lib/neatogen/matrix_ops.c` + `lib/neatogen/conjgrad.c` — the W5 vector /
//! matrix kernel, transcribed function-for-function with C's accumulation
//! order and float widths (FloatCoreRule: the float32 core and its pinned
//! deviations).
//!
//! C's `double **` / `float **` arrays become `Vec<Vec<f64>>` /
//! `Vec<Vec<f32>>`; the row loop nests are per-row sequential in C (the rows
//! are contiguous but nothing crosses rows in one accumulation), so the
//! arithmetic order is identical.
//!
//! The sparse trio the DIGCOLA hierarchy path reads — `init_vec_orth1`
//! (matrix_ops.c:250-259), `right_mult_with_vector` (matrix_ops.c:261-274)
//! and `conjugate_gradient` (conjgrad.c:23-85) — lives beside the dense
//! forms below; they were unported while their only callers
//! (opt_arrangement.c:77, compute_hierarchy.c:66) sat behind the mode=hier
//! boundary.  `init_vec_orth1` burns `n` rand() draws, so it takes the
//! shared GlibcRand stream.

use crate::common::rng::GlibcRand;
use crate::layout::DiagLevel;
use crate::layout::neato::state::VtxData;

/// matrix_ops.c:20 — `p_iteration_threshold`.
const P_ITERATION_THRESHOLD: f64 = 1e-3;

/// matrix_ops.c:22-128 — `power_iteration`.  The `goto choose` retry is a
/// faithful UNBOUNDED transcription (controller ruling 2: no tripwire — any
/// count would diverge when C terminates later; C hangs, the port hangs).
/// Every retry burns `n` rand() draws inside the W5RandDrawOrder contract;
/// the exit-arm guesses (`for (; i < neigs; i++)`) burn `n` more each.
/// Returns `iteration <= Max_iterations`.
pub fn power_iteration(
    square_mat: &[Vec<f64>],
    n: usize,
    mut neigs: usize,
    eigs: &mut [Vec<f64>],
    rng: &mut GlibcRand,
) -> bool {
    let mut tmp_vec = vec![0.0f64; n];
    let mut last_vec = vec![0.0f64; n];
    let mut angle;
    let mut iteration = 0usize;
    let max_iterations = 30 * n;

    let tol = 1.0 - P_ITERATION_THRESHOLD;

    if neigs >= n {
        neigs = n;
    }

    let mut evals = vec![0.0f64; neigs];
    let mut i = 0usize;
    'outer: while i < neigs {
        // guess the i-th eigen vector (`choose:`) — the row is moved out to
        // keep the `eigs[j]` (j < i) reads borrow-free (same values, same
        // order)
        let mut curr = std::mem::take(&mut eigs[i]);
        loop {
            for j in 0..n {
                // `rand() % 100` — C's % on a non-negative int
                curr[j] = (rng.rand() % 100) as f64;
            }
            // orthogonalize against higher eigenvectors
            for j in 0..i {
                let alpha = -vectors_inner_product(n, &eigs[j], &curr);
                scadd(&mut curr, n - 1, alpha, &eigs[j]);
            }
            let len = norm(&curr, n - 1);
            if len < 1e-10 {
                // we have chosen a vector colinear with previous ones
                continue; // goto choose
            }
            let a = 1.0 / len;
            for v in curr.iter_mut().take(n) {
                *v *= a;
            }
            break;
        }
        iteration = 0;
        #[allow(unused_assignments, reason = "C parity: the store is kept from C's control flow")]
        let mut last_len = 0.0f64;
        loop {
            iteration += 1;
            copy_vector(n, &curr, &mut last_vec);

            right_mult_with_vector_d(square_mat, n, n, &curr, &mut tmp_vec);
            copy_vector(n, &tmp_vec, &mut curr);

            // orthogonalize against higher eigenvectors
            for j in 0..i {
                let alpha = -vectors_inner_product(n, &eigs[j], &curr);
                scadd(&mut curr, n - 1, alpha, &eigs[j]);
            }
            let len = norm(&curr, n - 1);
            if len < 1e-10 || iteration > max_iterations {
                // We have reached the null space (e.vec. associated with
                // e.val. 0) — C leaves the row as-is in eigs via the pointer
                eigs[i] = std::mem::take(&mut curr);
                break 'outer; // goto exit
            }

            let a = 1.0 / len;
            for v in curr.iter_mut().take(n) {
                *v *= a;
            }
            angle = vectors_inner_product(n, &curr, &last_vec);
            last_len = len;
            if angle.abs() >= tol {
                break;
            }
        }
        eigs[i] = std::mem::take(&mut curr);
        // this is the Rayleigh quotient (up to errors due to
        // orthogonalization): u*(A*u)/||A*u||)*||A*u||, where u=last_vec,
        // and ||u||=1 — `angle * len` with C's len (the pre-normalization
        // norm of the passing pass)
        evals[i] = angle * last_len;
        i += 1;
    }
    // exit:
    while i < neigs {
        // compute the smallest eigenvector, which are
        // probably associated with eigenvalue 0 and for
        // which power-iteration is dangerous
        let mut curr = std::mem::take(&mut eigs[i]);
        for j in 0..n {
            curr[j] = (rng.rand() % 100) as f64;
        }
        // orthogonalize against higher eigenvectors
        for j in 0..i {
            let alpha = -vectors_inner_product(n, &eigs[j], &curr);
            scadd(&mut curr, n - 1, alpha, &eigs[j]);
        }
        let len = norm(&curr, n - 1);
        let a = 1.0 / len;
        for v in curr.iter_mut().take(n) {
            *v *= a;
        }
        eigs[i] = curr;
        evals[i] = 0.0;
        i += 1;
    }

    // sort vectors by their evals, for overcoming possible mis-convergence:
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
            // exchange eigenvectors:
            // three-way row exchange (C's copy_vector chain)
            let (a, b) = if i < largest_index { (i, largest_index) } else { (largest_index, i) };
            let (lo, hi) = eigs.split_at_mut(b);
            tmp_vec.copy_from_slice(&lo[a]);
            lo[a].copy_from_slice(&hi[0]);
            hi[0].copy_from_slice(&tmp_vec);

            evals[largest_index] = evals[i];
            evals[i] = largest_eval;
        }
    }

    iteration <= max_iterations
}

/// matrix_ops.c:130-153 — `mult_dense_mat` (double in, float out).
pub fn mult_dense_mat(
    a: &[Vec<f64>],
    b: &[Vec<f32>],
    dim1: usize,
    dim2: usize,
    dim3: usize,
) -> Vec<Vec<f32>> {
    // A is dim1 × dim2, B is dim2 × dim3, C = A × B
    let mut c = vec![vec![0.0f32; dim3]; dim1];
    for i in 0..dim1 {
        for j in 0..dim3 {
            let mut sum = 0.0f64;
            for k in 0..dim2 {
                sum += a[i][k] * b[k][j] as f64;
            }
            c[i][j] = sum as f32;
        }
    }
    c
}

/// matrix_ops.c:155-181 — `mult_dense_mat_d` (double in, double out).
pub fn mult_dense_mat_d(
    a: &[Vec<f64>],
    b: &[Vec<f32>],
    dim1: usize,
    dim2: usize,
    dim3: usize,
) -> Vec<Vec<f64>> {
    // A is dim1 × dim2, B is dim2 × dim3, C = A × B
    let mut c = vec![vec![0.0f64; dim3]; dim1];
    for i in 0..dim1 {
        for j in 0..dim3 {
            let mut sum = 0.0f64;
            for k in 0..dim2 {
                sum += a[i][k] * b[k][j] as f64;
            }
            c[i][j] = sum;
        }
    }
    c
}

/// matrix_ops.c:183-213 — `mult_sparse_dense_mat_transpose`
/// (A is dim1 × dim1 and sparse, B is dim2 × dim1, C = A × B).
pub fn mult_sparse_dense_mat_transpose(
    a: &[VtxData],
    b: &[Vec<f64>],
    dim1: usize,
    dim2: usize,
) -> Vec<Vec<f32>> {
    let mut c = vec![vec![0.0f32; dim2]; dim1];
    for i in 0..dim1 {
        let row = &a[i];
        for j in 0..dim2 {
            let mut sum = 0.0f64;
            let nedges = row.edges.len();
            for k in 0..nedges {
                // C: `sum += ewgts[k] * B[j][edges[k]]`
                sum += row.ewgts.as_ref().expect("lap rows carry ewgts")[k] as f64
                    * b[j][row.edges[k] as usize];
            }
            c[i][j] = sum as f32;
        }
    }
    c
}

/// matrix_ops.c:216-222 — `scadd`: fills `vec1` with `vec1 + fac*vec2` over
/// `end + 1` entries.
pub fn scadd(vec1: &mut [f64], end: usize, fac: f64, vec2: &[f64]) {
    for i in (0..=end).rev() {
        vec1[i] += fac * vec2[i];
    }
}

/// matrix_ops.c:225-227 — the 2-norm over `end + 1` entries.
pub fn norm(vec: &[f64], end: usize) -> f64 {
    vectors_inner_product(end + 1, vec, vec).sqrt()
}

/// matrix_ops.c:229-246 — `orthog1` (double).
pub fn orthog1(n: usize, vec: &mut [f64]) {
    let mut sum = 0.0f64;
    for i in 0..n {
        sum += vec[i];
    }
    sum /= n as f64;
    for i in 0..n {
        vec[i] -= sum;
    }
}

/// matrix_ops.c:276-289 — `right_mult_with_vector_f` (float matrix).
pub fn right_mult_with_vector_f(matrix: &[Vec<f32>], n: usize, vector: &[f64], result: &mut [f64]) {
    for i in 0..n {
        let mut res = 0.0f64;
        for j in 0..n {
            res += matrix[i][j] as f64 * vector[j];
        }
        result[i] = res;
    }
}

/// matrix_ops.c:291-299 — `vectors_subtraction`.
pub fn vectors_subtraction(n: usize, vector1: &[f64], vector2: &[f64], result: &mut [f64]) {
    for i in 0..n {
        result[i] = vector1[i] - vector2[i];
    }
}

/// `vectors_addition(n, r, p, p)`'s aliased spelling — same per-element
/// result.
fn vectors_addition_inplace(n: usize, r: &[f64], p: &mut [f64]) {
    for i in 0..n {
        p[i] += r[i];
    }
}

/// matrix_ops.c:301-309 — `vectors_addition`.
pub fn vectors_addition(n: usize, vector1: &[f64], vector2: &[f64], result: &mut [f64]) {
    for i in 0..n {
        result[i] = vector1[i] + vector2[i];
    }
}

/// matrix_ops.c:310-316 — `vectors_scalar_mult`.
pub fn vectors_scalar_mult(n: usize, vector: &[f64], alpha: f64, result: &mut [f64]) {
    for i in 0..n {
        result[i] = vector[i] * alpha;
    }
}

/// matrix_ops.c:318-322 — `copy_vector`.
pub fn copy_vector(n: usize, source: &[f64], dest: &mut [f64]) {
    for i in 0..n {
        dest[i] = source[i];
    }
}

/// matrix_ops.c:324-333 — `vectors_inner_product` (double).
pub fn vectors_inner_product(n: usize, vector1: &[f64], vector2: &[f64]) -> f64 {
    let mut result = 0.0f64;
    for i in 0..n {
        result += vector1[i] * vector2[i];
    }
    result
}

/// matrix_ops.c:335-343 — `max_abs`.
pub fn max_abs(n: usize, vector: &[f64]) -> f64 {
    let mut max_val = -1e50f64;
    for i in 0..n {
        max_val = max_val.max(vector[i].abs());
    }
    max_val
}

/// matrix_ops.c:345-361 — `right_mult_with_vector_transpose`
/// (matrix is dim2 × dim1, vector has dim2 components).
pub fn right_mult_with_vector_transpose(
    matrix: &[Vec<f64>],
    dim1: usize,
    dim2: usize,
    vector: &[f64],
    result: &mut [f64],
) {
    for i in 0..dim1 {
        let mut res = 0.0f64;
        for j in 0..dim2 {
            res += matrix[j][i] * vector[j];
        }
        result[i] = res;
    }
}

/// matrix_ops.c:363-376 — `right_mult_with_vector_d`.
pub fn right_mult_with_vector_d(
    matrix: &[Vec<f64>],
    dim1: usize,
    dim2: usize,
    vector: &[f64],
    result: &mut [f64],
) {
    for i in 0..dim1 {
        let mut res = 0.0f64;
        for j in 0..dim2 {
            res += matrix[i][j] * vector[j];
        }
        result[i] = res;
    }
}

/// matrix_ops.c:383-399 — `orthog1f` (float; the mean accumulates in FLOAT —
/// FloatCoreRule (d)).
pub fn orthog1f(n: usize, vec: &mut [f32]) {
    let mut sum = 0.0f32;
    for i in 0..n {
        sum += vec[i];
    }
    sum /= n as f32;
    for i in 0..n {
        vec[i] -= sum;
    }
}

/// matrix_ops.c:401-423 — `right_mult_with_vector_ff`: the packed
/// upper-triangular walk with its exact diag-then-offdiag accumulation
/// order (FloatCoreRule (c)).
pub fn right_mult_with_vector_ff(packed_matrix: &[f32], n: usize, vector: &[f32], result: &mut [f32]) {
    for i in 0..n {
        result[i] = 0.0;
    }
    let mut index = 0usize;
    for i in 0..n {
        let mut res = 0.0f32;
        let vector_i = vector[i];
        // deal with main diag
        res += packed_matrix[index] * vector_i;
        index += 1;
        // deal with off diag
        for j in i + 1..n {
            res += packed_matrix[index] * vector[j];
            result[j] += packed_matrix[index] * vector_i;
            index += 1;
        }
        result[i] += res;
    }
}

/// matrix_ops.c:443-450 — `vectors_mult_additionf`.
pub fn vectors_mult_additionf(n: usize, vector1: &mut [f32], alpha: f32, vector2: &[f32]) {
    for i in 0..n {
        vector1[i] += alpha * vector2[i];
    }
}

/// matrix_ops.c:452-457 — `copy_vectorf`.
pub fn copy_vectorf(n: usize, source: &[f32], dest: &mut [f32]) {
    for i in 0..n {
        dest[i] = source[i];
    }
}

/// matrix_ops.c:459-468 — `vectors_inner_productf`: float*float products (no
/// promotion) accumulated into a DOUBLE (FloatCoreRule (b)).
pub fn vectors_inner_productf(n: usize, vector1: &[f32], vector2: &[f32]) -> f64 {
    let mut result = 0.0f64;
    for i in 0..n {
        // C: `result += vector1[i] * vector2[i]` — the product is FLOAT
        // (both operands float), the sum into the double is exact widening
        result += (vector1[i] * vector2[i]) as f64;
    }
    result
}

/// matrix_ops.c:470-475 — `set_vector_valf`.
pub fn set_vector_valf(n: usize, val: f32, result: &mut [f32]) {
    for i in 0..n {
        result[i] = val;
    }
}

/// matrix_ops.c:477-485 — `max_absf`.
pub fn max_absf(n: usize, vector: &[f32]) -> f64 {
    let mut max_val = -1e30f32;
    for i in 0..n {
        max_val = max_val.max(vector[i].abs());
    }
    max_val as f64
}

/// matrix_ops.c:487-493 — `square_vec`.
pub fn square_vec(n: usize, vec: &mut [f32]) {
    for i in 0..n {
        vec[i] *= vec[i];
    }
}

/// matrix_ops.c:495-503 — `invert_vec` (every division stays a division).
pub fn invert_vec(n: usize, vec: &mut [f32]) {
    for i in 0..n {
        if vec[i] != 0.0 {
            vec[i] = 1.0f32 / vec[i];
        }
    }
}

/// matrix_ops.c:505-513 — `sqrt_vecf`.
pub fn sqrt_vecf(n: usize, source: &[f32], target: &mut [f32]) {
    for i in 0..n {
        if source[i] >= 0.0 {
            target[i] = source[i].sqrt();
        }
    }
}

/// matrix_ops.c:515-523 — `invert_sqrt_vec`.
pub fn invert_sqrt_vec(n: usize, vec: &mut [f32]) {
    for i in 0..n {
        if vec[i] > 0.0 {
            vec[i] = 1.0f32 / vec[i].sqrt();
        }
    }
}

/// conjgrad.c:92-159 — `conjugate_gradient_f` (the SUBSPACE solver's CG; the
/// `r_r == 0` check is truthy and live — SubspaceLoopRule/Ruling 4: the
/// failure really aborts via the caller's `iterations = -1`).  The
/// `agerrorf` text rides `diag` in C's order.
pub fn conjugate_gradient_f(
    a: &[Vec<f32>],
    x: &mut [f64],
    b: &[f64],
    n: usize,
    tol: f64,
    max_iterations: usize,
    ortho1: bool,
    diag: &mut crate::layout::Diagnostics,
) -> usize {
    // Solves Ax=b using Conjugate-Gradients method
    // 'x' and 'b' are orthogonalized against 1 if 'ortho1=true'
    let mut rv = 0usize;

    let mut r = vec![0.0f64; n];
    let mut p = vec![0.0f64; n];
    let mut ap = vec![0.0f64; n];
    let mut ax = vec![0.0f64; n];
    let mut alphap = vec![0.0f64; n];

    let mut orth_b = vec![0.0f64; n];
    copy_vector(n, b, &mut orth_b);
    if ortho1 {
        orthog1(n, orth_b.as_mut_slice());
        orthog1(n, x);
    }
    right_mult_with_vector_f(a, n, x, &mut ax);
    vectors_subtraction(n, &orth_b, &ax, &mut r);
    copy_vector(n, &r, &mut p);
    let mut r_r = vectors_inner_product(n, &r, &r);

    let mut i = 0usize;
    while i < max_iterations && max_abs(n, &r) > tol {
        right_mult_with_vector_f(a, n, &p, &mut ap);
        let p_ap = vectors_inner_product(n, &p, &ap);
        if p_ap == 0.0 {
            break; // exit(1);
        }
        let alpha = r_r / p_ap;

        // derive new x:
        vectors_scalar_mult(n, &p, alpha, &mut alphap);
        // C: vectors_addition(n, x, alphap, x) — x[i] += alphap[i]
        vectors_addition_inplace(n, &alphap, x);

        // compute values for next iteration:
        if i + 1 < max_iterations {
            // not last iteration
            let a = alpha;
            for v in ap.iter_mut().take(n) {
                *v *= a;
            }
            // vectors_subtraction(n, r, Ap, r) — aliased, per-element
            for i in 0..n {
                r[i] -= ap[i];
            }

            let r_r_new = vectors_inner_product(n, &r, &r);
            if r_r == 0.0 {
                rv = 1;
                diag.record(
                    DiagLevel::Err,
                    "conjugate_gradient: unexpected length 0 vector\n".to_string(),
                );
                return rv; // goto cleanup1 (the frees are drops here)
            }
            let beta = r_r_new / r_r;
            r_r = r_r_new;
            for v in p.iter_mut().take(n) {
                *v *= beta;
            }
            // vectors_addition(n, r, p, p) — aliased, per-element
            for i in 0..n {
                p[i] += r[i];
            }
        }
        i += 1;
    }
    rv
}

/// conjgrad.c:161-235 — `conjugate_gradient_mkernel` (the DENSE solver's CG;
/// A is the packed upper triangle).  Returns 0 or 1 — NEVER negative — so
/// the dense caller's `< 0` failure test is DEAD (DenseCgQuirkRule); the
/// `r_r == 0` arm is transcribed with the same agerrorf shape and is
/// guarded-only unreachable.
pub fn conjugate_gradient_mkernel(
    a: &[f32],
    x: &mut [f32],
    b: &mut [f32],
    n: usize,
    tol: f64,
    max_iterations: usize,
    diag: &mut crate::layout::Diagnostics,
) -> usize {
    let mut rv = 0usize;

    let mut r = vec![0.0f32; n];
    let mut p = vec![0.0f32; n];
    let mut ap = vec![0.0f32; n];
    let mut ax = vec![0.0f32; n];

    // centering x and b
    orthog1f(n, x);
    orthog1f(n, b);

    right_mult_with_vector_ff(a, n, x, &mut ax);
    // centering Ax
    orthog1f(n, &mut ax);

    vectors_subtractionf(n, b, &ax, &mut r);
    copy_vectorf(n, &r, &mut p);

    let mut r_r = vectors_inner_productf(n, &r, &r);

    let mut i = 0usize;
    while i < max_iterations && max_absf(n, &r) > tol {
        orthog1f(n, &mut p);
        orthog1f(n, x);
        orthog1f(n, &mut r);

        right_mult_with_vector_ff(a, n, &p, &mut ap);
        // centering Ap
        orthog1f(n, &mut ap);

        let p_ap = vectors_inner_productf(n, &p, &ap);
        if p_ap == 0.0 {
            break;
        }
        let alpha = r_r / p_ap;

        // derive new x:
        vectors_mult_additionf(n, x, alpha as f32, &p);

        // compute values for next iteration:
        if i + 1 < max_iterations {
            // not last iteration
            vectors_mult_additionf(n, &mut r, -alpha as f32, &ap);

            let r_r_new = vectors_inner_productf(n, &r, &r);

            if r_r == 0.0 {
                // the dead arm (DenseCgQuirkRule): the loop only runs while
                // max|r| > tol yet requires r_r == 0 exactly; transcribed
                // with C's shape, never an abort
                rv = 1;
                diag.record(
                    DiagLevel::Err,
                    "conjugate_gradient: unexpected length 0 vector\n".to_string(),
                );
                return rv; // goto cleanup2
            }
            let beta = r_r_new / r_r;
            r_r = r_r_new;

            for j in 0..n {
                // p[j] = (float)beta * p[j] + r[j] — fused-free
                p[j] = beta as f32 * p[j] + r[j];
            }
        }
        i += 1;
    }
    rv
}

/// matrix_ops.c:425-432 — `vectors_subtractionf`.
pub fn vectors_subtractionf(n: usize, vector1: &[f32], vector2: &[f32], result: &mut [f32]) {
    for i in 0..n {
        result[i] = vector1[i] - vector2[i];
    }
}

/// matrix_ops.c:435-442 — `vectors_additionf`.
pub fn vectors_additionf(n: usize, vector1: &[f32], vector2: &[f32], result: &mut [f32]) {
    for i in 0..n {
        result[i] = vector1[i] + vector2[i];
    }
}

/// matrix_ops.c:247-259 — `init_vec_orth1`: a random vector made orthogonal
/// to 1 (mean 0).  Each call burns exactly `n` draws from the shared
/// glibc rand() stream (`rand() % RANGE`, RANGE 500).
pub fn init_vec_orth1(n: usize, vec: &mut [f64], rand: &mut GlibcRand) {
    for slot in vec.iter_mut().take(n) {
        *slot = (rand.rand() % 500) as f64;
    }
    orthog1(n, vec);
}

/// matrix_ops.c:261-274 — `right_mult_with_vector`: the SPARSE product
/// `matrix * vector`, one row at a time, in the row's stored neighbor order
/// (slot 0 included: the self entry carries the negative degree that
/// `compute_y_coords` installs).
pub fn right_mult_with_vector(
    matrix: &[VtxData],
    n: usize,
    vector: &[f64],
    result: &mut [f64],
) {
    for i in 0..n {
        let row = &matrix[i];
        let w = row.ewgts.as_ref().expect("right_mult_with_vector weights");
        let mut res = 0.0f64;
        for j in 0..row.edges.len() {
            res += w[j] as f64 * vector[row.edges[j] as usize];
        }
        result[i] = res;
    }
}

/// conjgrad.c:23-85 — `conjugate_gradient` (the SPARSE form).  Solves Ax=b
/// with x and b orthogonalized against 1.  Returns 0 or 1 — never negative,
/// so every C caller's `< 0` test is dead (the same shape as the dense
/// twin); the `r_r == 0` arm records C's agerrorf.
pub fn conjugate_gradient(
    a: &[VtxData],
    x: &mut [f64],
    b: &[f64],
    n: usize,
    tol: f64,
    max_iterations: usize,
    diag: &mut crate::layout::Diagnostics,
) -> usize {
    let mut rv = 0usize;

    let mut r = vec![0.0f64; n];
    let mut p = vec![0.0f64; n];
    let mut ap = vec![0.0f64; n];
    let mut ax = vec![0.0f64; n];
    let mut alphap = vec![0.0f64; n];

    let mut orth_b = vec![0.0f64; n];
    copy_vector(n, b, &mut orth_b);
    orthog1(n, &mut orth_b);
    orthog1(n, x);
    right_mult_with_vector(a, n, x, &mut ax);
    vectors_subtraction(n, &orth_b, &ax, &mut r);
    copy_vector(n, &r, &mut p);
    let mut r_r = vectors_inner_product(n, &r, &r);

    let mut i = 0usize;
    while i < max_iterations && max_abs(n, &r) > tol {
        right_mult_with_vector(a, n, &p, &mut ap);
        let p_ap = vectors_inner_product(n, &p, &ap);
        if p_ap == 0.0 {
            break;
        }
        let alpha = r_r / p_ap;

        // derive new x:
        for j in 0..n {
            alphap[j] = p[j] * alpha;
        }
        for j in 0..n {
            x[j] += alphap[j];
        }

        // compute values for next iteration:
        if i + 1 < max_iterations {
            // not last iteration
            for j in 0..n {
                ap[j] *= alpha;
            }
            for j in 0..n {
                r[j] -= ap[j]; // fast residual
            }

            let r_r_new = vectors_inner_product(n, &r, &r);
            if r_r == 0.0 {
                diag.record(
                    DiagLevel::Err,
                    "conjugate_gradient: unexpected length 0 vector\n".to_string(),
                );
                rv = 1;
                return rv;
            }
            let beta = r_r_new / r_r;
            r_r = r_r_new;
            for j in 0..n {
                p[j] = beta * p[j] + r[j];
            }
        }
        i += 1;
    }
    rv
}
