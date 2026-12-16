//! `lib/sfdpgen/post_process.c` (1017 lines, the live surface) +
use super::sparse::{
    Matrix, distance, vector_product, vector_saxpy, vector_saxpy2, vector_subtract_to,
};
use super::spring_electrical::{
    Ctrl, SMOOTHING_RNG, SMOOTHING_SPRING, SMOOTHING_STRESS_MAJORIZATION_AVG_DIST,
    SMOOTHING_STRESS_MAJORIZATION_GRAPH_DIST, SMOOTHING_STRESS_MAJORIZATION_POWER_DIST,
    SMOOTHING_TRIANGLE, spring_electrical_spring_embedding,
};
use crate::common::rng::GlibcRand;
const SM_SCHEME_NORMAL: i32 = 0;
const IDEAL_GRAPH_DIST: i32 = 0;
const IDEAL_AVG_DIST: i32 = 1;
const IDEAL_POWER_DIST: i32 = 2;
fn ideal_distance_matrix(a: &Matrix, dim: usize, x: &[f64]) -> Matrix {
    debug_assert!(a.is_symmetric);
    let mut d = a.copy();
    let m = d.m;
    let mut mask = vec![usize::MAX; m];
    for i in 0..m {
        let di = (d.ia[i + 1] - d.ia[i]) as f64;
        mask[i] = i;
        for j in d.ia[i]..d.ia[i + 1] {
            let jj = d.ja[j as usize] as usize;
            if jj == i {
                continue;
            }
            mask[jj] = i;
        }
        for j in d.ia[i]..d.ia[i + 1] {
            let jj = d.ja[j as usize] as usize;
            if jj == i {
                continue;
            }
            let mut len = di + (d.ia[jj + 1] - d.ia[jj]) as f64;
            for l in d.ia[jj]..d.ia[jj + 1] {
                if mask[d.ja[l as usize] as usize] == i {
                    len -= 1.0;
                }
            }
            d.a[j as usize] = len;
            debug_assert!(len > 0.0);
        }
    }
    let mut sum = 0.0f64;
    let mut sumd = 0.0f64;
    let mut nz = 0usize;
    for i in 0..m {
        for j in d.ia[i]..d.ia[i + 1] {
            if d.ja[j as usize] == i as i32 {
                continue;
            }
            nz += 1;
            sum += distance(x, dim, i, d.ja[j as usize] as usize);
            sumd += d.a[j as usize];
        }
    }
    sum /= nz as f64;
    sumd /= nz as f64;
    sum /= sumd;
    for i in 0..m {
        for j in d.ia[i]..d.ia[i + 1] {
            if d.ja[j as usize] == i as i32 {
                continue;
            }
            d.a[j as usize] *= sum;
        }
    }
    d
}
pub(crate) struct Smoother {
    pub lw: Matrix,
    pub lwd: Matrix,
    pub lambda: Vec<f64>,
    pub scaling: f64,
    pub tol_cg: f64,
    pub maxit_cg: f64,
}
pub(crate) fn stress_smoother2_new(
    a: &Matrix,
    dim: usize,
    lambda0: f64,
    x: &[f64],
    ideal_dist_scheme: i32,
) -> Smoother {
    debug_assert!(a.is_symmetric);
    let m = a.m;
    let ia = &a.ia;
    let ja = &a.ja;
    let mut sm = Smoother {
        lw: Matrix::new(m, m as i32, 0, super::sparse::MatType::Real),
        lwd: Matrix::new(m, m as i32, 0, super::sparse::MatType::Real),
        lambda: vec![lambda0; m],
        scaling: 1.0,
        tol_cg: 0.01,
        maxit_cg: (m as f64).sqrt().floor(),
    };
    let mut avg_dist = vec![0.0f64; m];
    for i in 0..m {
        let mut nz = 0usize;
        for j in ia[i]..ia[i + 1] {
            let jj = ja[j as usize] as usize;
            if jj == i {
                continue;
            }
            avg_dist[i] += distance(x, dim, i, jj);
            nz += 1;
        }
        debug_assert!(nz > 0);
        avg_dist[i] /= nz as f64;
    }
    let mut mask = vec![usize::MAX; m];
    let mut nz: usize = 0;
    for i in 0..m {
        mask[i] = i;
        for j in ia[i]..ia[i + 1] {
            let k = ja[j as usize] as usize;
            if mask[k] != i {
                mask[k] = i;
                nz += 1;
            }
        }
        for j in ia[i]..ia[i + 1] {
            let k = ja[j as usize] as usize;
            for l in ia[k]..ia[k + 1] {
                let jl = ja[l as usize] as usize;
                if mask[jl] != i {
                    mask[jl] = i;
                    nz += 1;
                }
            }
        }
    }
    sm.lw = Matrix::new(m, m as i32, nz + m, super::sparse::MatType::Real);
    sm.lwd = Matrix::new(m, m as i32, nz + m, super::sparse::MatType::Real);
    let mut stop = 0.0f64;
    let mut sbot = 0.0f64;
    let mut nz: usize = 0;
    for i in 0..m {
        mask[i] = i + m;
        let mut diag_d = 0.0f64;
        let mut diag_w = 0.0f64;
        for j in ia[i]..ia[i + 1] {
            let k = ja[j as usize] as usize;
            if mask[k] != i + m {
                mask[k] = i + m;
                sm.lw.ja[nz] = k as i32;
                let dist = match ideal_dist_scheme {
                    IDEAL_GRAPH_DIST => 1.0,
                    IDEAL_AVG_DIST => (avg_dist[i] + avg_dist[k]) * 0.5,
                    IDEAL_POWER_DIST => distance_cropped_pow04(x, dim, i, k),
                    _ => panic!("post_process.c:209 ideal_dist_scheme value wrong"),
                };
                sm.lw.a[nz] = -1.0 / (dist * dist);
                diag_w += sm.lw.a[nz];
                sm.lwd.ja[nz] = k as i32;
                sm.lwd.a[nz] = sm.lw.a[nz] * dist;
                stop += sm.lwd.a[nz] * distance(x, dim, i, k);
                sbot += sm.lwd.a[nz] * dist;
                diag_d += sm.lwd.a[nz];
                nz += 1;
            }
        }
        for j in ia[i]..ia[i + 1] {
            let k = ja[j as usize] as usize;
            for l in ia[k]..ia[k + 1] {
                let jl = ja[l as usize] as usize;
                if mask[jl] != i + m {
                    mask[jl] = i + m;
                    let dist = match ideal_dist_scheme {
                        IDEAL_GRAPH_DIST => 2.0,
                        IDEAL_AVG_DIST => (avg_dist[i] + 2.0 * avg_dist[k] + avg_dist[jl]) * 0.5,
                        IDEAL_POWER_DIST => distance_cropped_pow04(x, dim, i, jl),
                        _ => panic!("post_process.c:252 ideal_dist_scheme value wrong"),
                    };
                    sm.lw.ja[nz] = jl as i32;
                    sm.lw.a[nz] = -1.0 / (dist * dist);
                    diag_w += sm.lw.a[nz];
                    sm.lwd.ja[nz] = jl as i32;
                    sm.lwd.a[nz] = sm.lw.a[nz] * dist;
                    stop += sm.lwd.a[nz] * distance(x, dim, jl, k);
                    sbot += sm.lwd.a[nz] * dist;
                    diag_d += sm.lwd.a[nz];
                    nz += 1;
                }
            }
        }
        sm.lw.ja[nz] = i as i32;
        sm.lambda[i] *= -diag_w;
        sm.lw.a[nz] = -diag_w + sm.lambda[i];
        sm.lwd.ja[nz] = i as i32;
        sm.lwd.a[nz] = -diag_d;
        nz += 1;
        sm.lw.ia[i + 1] = nz as i32;
        sm.lwd.ia[i + 1] = nz as i32;
    }
    let s = stop / sbot;
    for v in sm.lwd.a.iter_mut().take(nz) {
        *v *= s;
    }
    sm.scaling = s;
    sm.lw.nz = nz;
    sm.lwd.nz = nz;
    sm
}
fn distance_cropped_pow04(x: &[f64], dim: usize, i: usize, k: usize) -> f64 {
    super::sparse::distance_cropped(x, dim, i, k).powf(0.4)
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
pub(crate) struct SpringSmoother {
    pub d: Matrix,
    pub ctrl: Ctrl,
}
pub(crate) fn spring_smoother_new(
    a: &Matrix,
    dim: usize,
    ctrl: &Ctrl,
    x: &[f64],
) -> SpringSmoother {
    debug_assert!(a.is_symmetric);
    let m = a.m;
    let ia = &a.ia;
    let ja = &a.ja;
    let idm = ideal_distance_matrix(a, dim, x);
    let dd = &idm.a;
    let mut mask = vec![usize::MAX; m];
    let mut nz: usize = 0;
    for i in 0..m {
        mask[i] = i;
        for j in ia[i]..ia[i + 1] {
            let k = ja[j as usize] as usize;
            if mask[k] != i {
                mask[k] = i;
                nz += 1;
            }
        }
        for j in ia[i]..ia[i + 1] {
            let k = ja[j as usize] as usize;
            for l in ia[k]..ia[k + 1] {
                let jl = ja[l as usize] as usize;
                if mask[jl] != i {
                    mask[jl] = i;
                    nz += 1;
                }
            }
        }
    }
    let mut d = Matrix::new(m, m as i32, nz, super::sparse::MatType::Real);
    nz = 0;
    d.ia[0] = 0;
    for i in 0..m {
        mask[i] = i + m;
        for j in ia[i]..ia[i + 1] {
            let k = ja[j as usize] as usize;
            if mask[k] != i + m {
                mask[k] = i + m;
                d.ja[nz] = k as i32;
                d.a[nz] = dd[j as usize];
                nz += 1;
            }
        }
        for j in ia[i]..ia[i + 1] {
            let k = ja[j as usize] as usize;
            for l in ia[k]..ia[k + 1] {
                let jl = ja[l as usize] as usize;
                if mask[jl] != i + m {
                    mask[jl] = i + m;
                    d.ja[nz] = jl as i32;
                    d.a[nz] = dd[j as usize] + dd[l as usize];
                    nz += 1;
                }
            }
        }
        d.ia[i + 1] = nz as i32;
    }
    d.nz = nz;
    let mut ctrl = *ctrl;
    ctrl.random_start = false;
    ctrl.multilevels = 1;
    ctrl.step /= 2.0;
    ctrl.maxiter = 20;
    SpringSmoother { d, ctrl }
}
fn triangle_smoother_new(
    a: &Matrix,
    dim: usize,
    x: &mut [f64],
    use_triangularization: bool,
) -> Option<Smoother> {
    debug_assert!(a.is_symmetric);
    let m = a.m;
    let mut lw = if m > 2 {
        let b = if use_triangularization {
            crate::layout::neato::overlap::call_tri(m, x)
        } else {
            crate::layout::neato::overlap::call_tri2(m, dim, x)
        };
        Matrix::add(a, &b)
    } else {
        a.copy()
    };
    let mut lwd = lw.copy();
    let mut stop = 0.0f64;
    let mut sbot = 0.0f64;
    for i in 0..m {
        let mut diag_d = 0.0f64;
        let mut diag_w = 0.0f64;
        let mut jdiag: i32 = -1;
        for jj in lw.ia[i]..lw.ia[i + 1] {
            let j = jj as usize;
            let k = lw.ja[j] as usize;
            if k == i {
                jdiag = j as i32;
                continue;
            }
            let dist = crate::layout::sfdp::sparse::distance_cropped(x, dim, i, k).powf(0.6);
            let w = 1.0 / (dist * dist);
            lw.a[j] = w;
            diag_w += w;
            let d = w * dist;
            lwd.a[j] = d;
            stop += d * distance(x, dim, i, k);
            sbot += d * dist;
            diag_d += d;
        }
        if jdiag >= 0 {
            lw.a[jdiag as usize] = -diag_w;
            lwd.a[jdiag as usize] = -diag_d;
        } else {
            return None;
        }
    }
    let s = stop / sbot;
    for v in lwd.a.iter_mut() {
        *v *= s;
    }
    Some(Smoother {
        lw,
        lwd,
        lambda: vec![0.0; m],
        scaling: s,
        tol_cg: 0.01,
        maxit_cg: (m as f64).sqrt().floor(),
    })
}
pub(crate) fn post_process_smoothing(
    dim: usize,
    a: &Matrix,
    ctrl: &Ctrl,
    x: &mut [f64],
    rng: &mut GlibcRand,
) {
    match ctrl.smoothing {
        SMOOTHING_TRIANGLE | SMOOTHING_RNG if a.m > 2 => {
            let use_tri = ctrl.smoothing == SMOOTHING_TRIANGLE;
            if let Some(mut sm) = triangle_smoother_new(a, dim, x, use_tri) {
                stress_smoother_smooth(&mut sm, dim, x, 50, rng);
            }
        }
        SMOOTHING_SPRING => {
            let mut sm = spring_smoother_new(a, dim, ctrl, x);
            spring_electrical_spring_embedding(dim, a, &sm.d, &mut sm.ctrl, x, rng);
        }
        SMOOTHING_STRESS_MAJORIZATION_GRAPH_DIST
        | SMOOTHING_STRESS_MAJORIZATION_POWER_DIST
        | SMOOTHING_STRESS_MAJORIZATION_AVG_DIST => {
            let dist_scheme = match ctrl.smoothing {
                SMOOTHING_STRESS_MAJORIZATION_GRAPH_DIST => IDEAL_GRAPH_DIST,
                SMOOTHING_STRESS_MAJORIZATION_AVG_DIST => IDEAL_AVG_DIST,
                _ => IDEAL_POWER_DIST,
            };
            let mut sm = stress_smoother2_new(a, dim, 0.05, x, dist_scheme);
            stress_smoother_smooth(&mut sm, dim, x, 50, rng);
        }
        _ => {}
    }
    let _ = SM_SCHEME_NORMAL;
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
