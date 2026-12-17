//! Shared stress-majorization smoother for the nop/overlap adjust path and
//! the native sfdp engine (`post_process.c`'s stress smoother core).
use super::sparse::{
    Matrix, distance, vector_product, vector_saxpy, vector_saxpy2, vector_subtract_to,
};
use crate::common::rng::GlibcRand;
pub(crate) struct Smoother {
    pub lw: Matrix,
    pub lwd: Matrix,
    pub lambda: Vec<f64>,
    #[cfg_attr(
        target_family = "wasm",
        allow(dead_code, reason = "read by the native sfdp post-processor only")
    )]
    pub scaling: f64,
    pub tol_cg: f64,
    pub maxit_cg: f64,
}
pub(crate) fn stress_smoother_smooth(
    sm: &mut Smoother,
    dim: usize,
    x: &mut [f64],
    maxit_sm: i32,
    rng: &mut GlibcRand,
) -> f64 {
    let lwd = sm.lwd.clone();
    let m = sm.lw.m;
    let tol = 0.001f64;
    let mut x0 = vec![0.0f64; dim * m];
    x0.copy_from_slice(&x[..dim * m]);
    let mut y = vec![0.0f64; dim * m];
    let mut lwd_work = lwd.clone();
    let lwd = &lwd;
    let mut diff = 1.0f64;
    let mut iter = 0i32;
    while {
        let t = iter;
        iter += 1;
        t < maxit_sm
    } && diff > tol
    {
        for i in 0..m {
            let mut idiag: i32 = -1;
            let mut diag = 0.0f64;
            for j in lwd.ia[i]..lwd.ia[i + 1] {
                let jj = j as usize;
                if lwd.ja[jj] == i as i32 {
                    idiag = jj as i32;
                    continue;
                }
                let jcol = lwd.ja[jj] as usize;
                let mut dist = distance(x, dim, i, jcol);
                if lwd.a[jj] == 0.0 {
                    lwd_work.a[jj] = 0.0;
                } else {
                    if dist == 0.0 {
                        let dij = lwd.a[jj] / sm.lw.a[jj];
                        for k in 0..dim {
                            x[jcol * dim + k] += 0.0001 * (rng.drand() + 0.0001) * dij;
                        }
                        dist = distance(x, dim, i, jcol);
                    }
                    lwd_work.a[jj] = lwd.a[jj] / dist;
                }
                diag += lwd_work.a[jj];
            }
            debug_assert!(idiag >= 0);
            lwd_work.a[idiag as usize] = -diag;
        }
        let lwdd = &lwd_work;
        lwdd.multiply_dense(x, &mut y, dim);
        for i in 0..m {
            for j in 0..dim {
                y[i * dim + j] += sm.lambda[i] * x0[i * dim + j];
            }
        }
        sparse_matrix_solve(&sm.lw, dim, x, &mut y, sm.tol_cg, sm.maxit_cg);
        diff = total_distance(m, dim, x, &y) / vector_product(m * dim, x, x).sqrt();
        x.copy_from_slice(&y);
    }
    diff
}
fn total_distance(m: usize, dim: usize, x: &[f64], y: &[f64]) -> f64 {
    let mut total = 0.0f64;
    for i in 0..m {
        let mut dist = 0.0f64;
        for j in 0..dim {
            let d = y[i * dim + j] - x[i * dim + j];
            dist += d * d;
        }
        total += dist.sqrt();
    }
    total
}
fn diag_precon_new(a: &Matrix) -> Vec<f64> {
    debug_assert!(a.ty == super::sparse::MatType::Real);
    let m = a.m;
    let mut diag = vec![0.0f64; m + 1];
    diag[0] = m as f64;
    for i in 0..m {
        diag[i + 1] = 1.0;
        for j in a.ia[i]..a.ia[i + 1] {
            let jj = j as usize;
            if a.ja[jj] == i as i32 && a.a[jj].abs() > 0.0 {
                diag[i + 1] = 1.0 / a.a[jj];
            }
        }
    }
    diag
}
fn diag_precon(diag: &[f64], x: &[f64], y: &mut [f64]) {
    let m = diag[0] as usize;
    for i in 0..m {
        y[i] = x[i] * diag[i + 1];
    }
}
fn conjugate_gradient(
    a: &Matrix,
    precon: &[f64],
    n: usize,
    x: &mut [f64],
    rhs: &[f64],
    tol: f64,
    maxit: f64,
) -> f64 {
    let mut z = vec![0.0f64; n];
    let mut r = vec![0.0f64; n];
    let mut p = vec![0.0f64; n];
    let mut q = vec![0.0f64; n];
    a.multiply_vector(x, &mut r);
    vector_subtract_to(n, rhs, &mut r);
    let res0 = (vector_product(n, &r, &r) / n as f64).sqrt();
    let mut res = res0;
    let mut rho_old = 1.0f64;
    let mut iter = 0i32;
    while {
        let t = iter;
        iter += 1;
        (t as f64) < maxit
    } && res > tol * res0
    {
        diag_precon(precon, &r, &mut z);
        let rho = vector_product(n, &r, &z);
        if iter > 1 {
            let beta = rho / rho_old;
            vector_saxpy(n, &z, &mut p, beta);
        } else {
            p.copy_from_slice(&z);
        }
        a.multiply_vector(&p, &mut q);
        let alpha = rho / vector_product(n, &p, &q);
        vector_saxpy2(n, x, &p, alpha);
        vector_saxpy2(n, &mut r, &q, -alpha);
        res = (vector_product(n, &r, &r) / n as f64).sqrt();
        rho_old = rho;
    }
    res
}
fn cg(
    a: &Matrix,
    precond: &[f64],
    n: usize,
    dim: usize,
    x0: &[f64],
    rhs: &mut [f64],
    tol: f64,
    maxit: f64,
) -> f64 {
    let mut res = 0.0f64;
    let mut x = vec![0.0f64; n];
    let mut b = vec![0.0f64; n];
    for k in 0..dim {
        for i in 0..n {
            x[i] = x0[i * dim + k];
            b[i] = rhs[i * dim + k];
        }
        res += conjugate_gradient(a, precond, n, &mut x, &b, tol, maxit);
        for i in 0..n {
            rhs[i * dim + k] = x[i];
        }
    }
    res
}
pub(crate) fn sparse_matrix_solve(
    a: &Matrix,
    dim: usize,
    x0: &[f64],
    rhs: &mut [f64],
    tol: f64,
    maxit: f64,
) -> f64 {
    let n = a.m;
    let precond = diag_precon_new(a);
    cg(a, &precond, n, dim, x0, rhs, tol, maxit)
}
