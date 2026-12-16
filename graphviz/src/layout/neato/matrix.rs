//! `lib/neatogen/matrix_ops.c` + `lib/neatogen/conjgrad.c` — the W5 vector /
use crate::common::rng::GlibcRand;
use crate::layout::DiagLevel;
use crate::layout::neato::state::VtxData;
const P_ITERATION_THRESHOLD: f64 = 1e-3;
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
        let mut curr = std::mem::take(&mut eigs[i]);
        loop {
            for j in 0..n {
                curr[j] = (rng.rand() % 100) as f64;
            }
            for j in 0..i {
                let alpha = -vectors_inner_product(n, &eigs[j], &curr);
                scadd(&mut curr, n - 1, alpha, &eigs[j]);
            }
            let len = norm(&curr, n - 1);
            if len < 1e-10 {
                continue;
            }
            let a = 1.0 / len;
            for v in curr.iter_mut().take(n) {
                *v *= a;
            }
            break;
        }
        iteration = 0;
        #[allow(
            unused_assignments,
            reason = "C parity: the store is kept from C's control flow"
        )]
        let mut last_len = 0.0f64;
        loop {
            iteration += 1;
            copy_vector(n, &curr, &mut last_vec);
            right_mult_with_vector_d(square_mat, n, n, &curr, &mut tmp_vec);
            copy_vector(n, &tmp_vec, &mut curr);
            for j in 0..i {
                let alpha = -vectors_inner_product(n, &eigs[j], &curr);
                scadd(&mut curr, n - 1, alpha, &eigs[j]);
            }
            let len = norm(&curr, n - 1);
            if len < 1e-10 || iteration > max_iterations {
                eigs[i] = std::mem::take(&mut curr);
                break 'outer;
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
        evals[i] = angle * last_len;
        i += 1;
    }
    while i < neigs {
        let mut curr = std::mem::take(&mut eigs[i]);
        for j in 0..n {
            curr[j] = (rng.rand() % 100) as f64;
        }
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
            let (a, b) = if i < largest_index {
                (i, largest_index)
            } else {
                (largest_index, i)
            };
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
pub fn mult_dense_mat(
    a: &[Vec<f64>],
    b: &[Vec<f32>],
    dim1: usize,
    dim2: usize,
    dim3: usize,
) -> Vec<Vec<f32>> {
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
pub fn mult_dense_mat_d(
    a: &[Vec<f64>],
    b: &[Vec<f32>],
    dim1: usize,
    dim2: usize,
    dim3: usize,
) -> Vec<Vec<f64>> {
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
                sum += row.ewgts.as_ref().expect("lap rows carry ewgts")[k] as f64
                    * b[j][row.edges[k] as usize];
            }
            c[i][j] = sum as f32;
        }
    }
    c
}
pub fn scadd(vec1: &mut [f64], end: usize, fac: f64, vec2: &[f64]) {
    for i in (0..=end).rev() {
        vec1[i] += fac * vec2[i];
    }
}
pub fn norm(vec: &[f64], end: usize) -> f64 {
    vectors_inner_product(end + 1, vec, vec).sqrt()
}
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
pub fn right_mult_with_vector_f(matrix: &[Vec<f32>], n: usize, vector: &[f64], result: &mut [f64]) {
    for i in 0..n {
        let mut res = 0.0f64;
        for j in 0..n {
            res += matrix[i][j] as f64 * vector[j];
        }
        result[i] = res;
    }
}
pub fn vectors_subtraction(n: usize, vector1: &[f64], vector2: &[f64], result: &mut [f64]) {
    for i in 0..n {
        result[i] = vector1[i] - vector2[i];
    }
}
fn vectors_addition_inplace(n: usize, r: &[f64], p: &mut [f64]) {
    for i in 0..n {
        p[i] += r[i];
    }
}
pub fn vectors_addition(n: usize, vector1: &[f64], vector2: &[f64], result: &mut [f64]) {
    for i in 0..n {
        result[i] = vector1[i] + vector2[i];
    }
}
pub fn vectors_scalar_mult(n: usize, vector: &[f64], alpha: f64, result: &mut [f64]) {
    for i in 0..n {
        result[i] = vector[i] * alpha;
    }
}
pub fn copy_vector(n: usize, source: &[f64], dest: &mut [f64]) {
    dest[..n].copy_from_slice(&source[..n]);
}
pub fn vectors_inner_product(n: usize, vector1: &[f64], vector2: &[f64]) -> f64 {
    let mut result = 0.0f64;
    for i in 0..n {
        result += vector1[i] * vector2[i];
    }
    result
}
pub fn max_abs(n: usize, vector: &[f64]) -> f64 {
    let mut max_val = -1e50f64;
    for i in 0..n {
        max_val = max_val.max(vector[i].abs());
    }
    max_val
}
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
pub fn right_mult_with_vector_ff(
    packed_matrix: &[f32],
    n: usize,
    vector: &[f32],
    result: &mut [f32],
) {
    for i in 0..n {
        result[i] = 0.0;
    }
    let mut index = 0usize;
    for i in 0..n {
        let mut res = 0.0f32;
        let vector_i = vector[i];
        res += packed_matrix[index] * vector_i;
        index += 1;
        for j in i + 1..n {
            res += packed_matrix[index] * vector[j];
            result[j] += packed_matrix[index] * vector_i;
            index += 1;
        }
        result[i] += res;
    }
}
pub fn vectors_mult_additionf(n: usize, vector1: &mut [f32], alpha: f32, vector2: &[f32]) {
    for i in 0..n {
        vector1[i] += alpha * vector2[i];
    }
}
pub fn copy_vectorf(n: usize, source: &[f32], dest: &mut [f32]) {
    dest[..n].copy_from_slice(&source[..n]);
}
pub fn vectors_inner_productf(n: usize, vector1: &[f32], vector2: &[f32]) -> f64 {
    let mut result = 0.0f64;
    for i in 0..n {
        result += (vector1[i] * vector2[i]) as f64;
    }
    result
}
pub fn set_vector_valf(n: usize, val: f32, result: &mut [f32]) {
    for i in 0..n {
        result[i] = val;
    }
}
pub fn max_absf(n: usize, vector: &[f32]) -> f64 {
    let mut max_val = -1e30f32;
    for i in 0..n {
        max_val = max_val.max(vector[i].abs());
    }
    max_val as f64
}
pub fn square_vec(n: usize, vec: &mut [f32]) {
    for i in 0..n {
        vec[i] *= vec[i];
    }
}
pub fn invert_vec(n: usize, vec: &mut [f32]) {
    for i in 0..n {
        if vec[i] != 0.0 {
            vec[i] = 1.0f32 / vec[i];
        }
    }
}
pub fn sqrt_vecf(n: usize, source: &[f32], target: &mut [f32]) {
    for i in 0..n {
        if source[i] >= 0.0 {
            target[i] = source[i].sqrt();
        }
    }
}
pub fn invert_sqrt_vec(n: usize, vec: &mut [f32]) {
    for i in 0..n {
        if vec[i] > 0.0 {
            vec[i] = 1.0f32 / vec[i].sqrt();
        }
    }
}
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
            break;
        }
        let alpha = r_r / p_ap;
        vectors_scalar_mult(n, &p, alpha, &mut alphap);
        vectors_addition_inplace(n, &alphap, x);
        if i + 1 < max_iterations {
            let a = alpha;
            for v in ap.iter_mut().take(n) {
                *v *= a;
            }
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
                return rv;
            }
            let beta = r_r_new / r_r;
            r_r = r_r_new;
            for v in p.iter_mut().take(n) {
                *v *= beta;
            }
            for i in 0..n {
                p[i] += r[i];
            }
        }
        i += 1;
    }
    rv
}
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
    orthog1f(n, x);
    orthog1f(n, b);
    right_mult_with_vector_ff(a, n, x, &mut ax);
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
        orthog1f(n, &mut ap);
        let p_ap = vectors_inner_productf(n, &p, &ap);
        if p_ap == 0.0 {
            break;
        }
        let alpha = r_r / p_ap;
        vectors_mult_additionf(n, x, alpha as f32, &p);
        if i + 1 < max_iterations {
            vectors_mult_additionf(n, &mut r, -alpha as f32, &ap);
            let r_r_new = vectors_inner_productf(n, &r, &r);
            if r_r == 0.0 {
                rv = 1;
                diag.record(
                    DiagLevel::Err,
                    "conjugate_gradient: unexpected length 0 vector\n".to_string(),
                );
                return rv;
            }
            let beta = r_r_new / r_r;
            r_r = r_r_new;
            for j in 0..n {
                p[j] = beta as f32 * p[j] + r[j];
            }
        }
        i += 1;
    }
    rv
}
pub fn vectors_subtractionf(n: usize, vector1: &[f32], vector2: &[f32], result: &mut [f32]) {
    for i in 0..n {
        result[i] = vector1[i] - vector2[i];
    }
}
pub fn vectors_additionf(n: usize, vector1: &[f32], vector2: &[f32], result: &mut [f32]) {
    for i in 0..n {
        result[i] = vector1[i] + vector2[i];
    }
}
pub fn init_vec_orth1(n: usize, vec: &mut [f64], rand: &mut GlibcRand) {
    for slot in vec.iter_mut().take(n) {
        *slot = (rand.rand() % 500) as f64;
    }
    orthog1(n, vec);
}
pub fn right_mult_with_vector(matrix: &[VtxData], n: usize, vector: &[f64], result: &mut [f64]) {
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
        for j in 0..n {
            alphap[j] = p[j] * alpha;
        }
        for j in 0..n {
            x[j] += alphap[j];
        }
        if i + 1 < max_iterations {
            for j in 0..n {
                ap[j] *= alpha;
            }
            for j in 0..n {
                r[j] -= ap[j];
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
