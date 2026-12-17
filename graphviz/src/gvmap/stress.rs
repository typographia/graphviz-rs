//! `lib/sfdpgen/stress_model.c` — sparse stress-model smoothing used by
//! gvmap's contiguity improvement.
use crate::edgepaint::Rng;
use crate::layout::sfdp::postprocess::{Smoother, stress_smoother_smooth};
use crate::layout::sfdp::sparse::{MatType, Matrix};
fn distance(x: &[f64], dim: usize, i: usize, j: usize) -> f64 {
    let mut d = 0.0;
    for k in 0..dim {
        let t = x[i * dim + k] - x[j * dim + k];
        d += t * t;
    }
    d.sqrt()
}
pub(crate) fn stress_model(b: &Matrix, x: &mut [f64], maxit_sm: i32, rng: &mut Rng) -> i32 {
    let dim = 2usize;
    let mut probe = b.copy();
    let is_sym = probe.is_symmetric(false);
    let a = if !is_sym || b.ty != MatType::Real {
        let mut t = b.copy();
        if b.ty == MatType::Real {
            let mut s = t.symmetrize(false);
            s.remove_diagonal();
            s
        } else {
            let mut s = Matrix::get_real_adjacency_matrix_symmetrized(&t);
            s.remove_diagonal();
            s
        }
    } else {
        let mut t = b.copy();
        t.remove_diagonal();
        t
    };
    let m = a.m;
    let has_nonzero = x.iter().take(m * dim).any(|&v| v != 0.0);
    if !has_nonzero {
        for v in x.iter_mut().take(m * dim) {
            *v = 72.0 * rng.drand();
        }
    }
    let mut lw = Matrix::new(m, m as i32, a.nz + m, MatType::Real);
    let mut lwd = Matrix::new(m, m as i32, a.nz + m, MatType::Real);
    let lambda = vec![0.0f64; m];
    let mut stop = 0.0f64;
    let mut sbot = 0.0f64;
    let mut nz = 0usize;
    for i in 0..m {
        let mut diag_d = 0.0f64;
        let mut diag_w = 0.0f64;
        for j in a.ia[i]..a.ia[i + 1] {
            let k = a.ja[j as usize] as usize;
            if k != i {
                let dist = a.a[j as usize];
                lw.ja[nz] = k as i32;
                lw.a[nz] = -1.0;
                diag_w += lw.a[nz];
                lwd.ja[nz] = k as i32;
                lwd.a[nz] = lw.a[nz] * dist;
                stop += lwd.a[nz] * distance(x, dim, i, k);
                sbot += lwd.a[nz] * dist;
                diag_d += lwd.a[nz];
                nz += 1;
            }
        }
        lw.ja[nz] = i as i32;
        lw.a[nz] = -diag_w + lambda[i];
        lwd.ja[nz] = i as i32;
        lwd.a[nz] = -diag_d;
        nz += 1;
        lw.ia[i + 1] = nz as i32;
        lwd.ia[i + 1] = nz as i32;
    }
    let s = stop / sbot;
    if s == 0.0 {
        return -1;
    }
    for v in lwd.a.iter_mut().take(nz) {
        *v *= s;
    }
    lw.nz = nz;
    lwd.nz = nz;
    let mut sm = Smoother {
        lw,
        lwd,
        lambda,
        scaling: s,
        tol_cg: 0.1,
        maxit_cg: (m as f64).sqrt().floor(),
    };
    let _ = stress_smoother_smooth(&mut sm, dim, x, maxit_sm, rng.inner_mut());
    for v in x.iter_mut().take(dim * m) {
        *v /= sm.scaling;
    }
    0
}
