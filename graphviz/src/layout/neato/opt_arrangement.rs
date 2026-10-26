//! `lib/neatogen/opt_arrangement.c` — the hierarchy energy's optimizer.
//!
//! `compute_y_coords` solves `L*y = b` for the directed graph's y axis,
//! where `b` is the weighted in/out imbalance of each node
//! (`construct_b`) and `L` is the UNIFORM-weight Laplacian of the same
//! sparse graph — C swaps the length rows for uniform weights around the
//! call (`old_ewgts` save/restore) because the arrangement only cares about
//! direction, not length.
//!
//! The initial guess is `init_vec_orth1`'s random mean-zero vector, so this
//! function burns `n` draws from the shared glibc rand() stream; the CG
//! itself is deterministic.  `conjugate_gradient`'s rv is 0/1, so C's
//! `< 0` failure test is dead here too.

use crate::common::rng::GlibcRand;
use crate::layout::neato::matrix::{conjugate_gradient, init_vec_orth1};
use crate::layout::neato::state::VtxData;
use crate::layout::Diagnostics;

/// opt_arrangement.c:19-40 — `construct_b`: `-b[i] = sum_j -w_ij*d_ij`,
/// i.e. the row's weighted direction sum.  Rows without `edists` contribute
/// 0 (the `continue` arm leaves `b_i` at zero).
fn construct_b(graph: &[VtxData], n: usize, b: &mut [f64]) {
    for i in 0..n {
        let mut b_i = 0.0f64;
        if graph[i].edists.is_none() {
            continue;
        }
        let row = &graph[i];
        let w = row.ewgts.as_ref().expect("construct_b weights");
        let d = row.edists.as_ref().expect("construct_b edists");
        for j in 1..row.edges.len() {
            b_i += w[j] as f64 * d[j] as f64;
        }
        b[i] = b_i;
    }
}

/// opt_arrangement.c:42-89 — `compute_y_coords`.
pub fn compute_y_coords(
    graph: &mut [VtxData],
    n: usize,
    y_coords: &mut [f64],
    max_iterations: usize,
    rand: &mut GlibcRand,
    diag: &mut Diagnostics,
) -> bool {
    let tol = 1e-3; // hierarchy_cg_tol

    let mut b = vec![0.0f64; n];
    construct_b(graph, n, &mut b);

    init_vec_orth1(n, y_coords, rand);

    // replace original edge weights (which are lengths) with uniform weights
    let saved: Vec<Option<Vec<f32>>> = graph.iter().map(|row| row.ewgts.clone()).collect();
    for row in graph.iter_mut().take(n) {
        let len = row.edges.len();
        let mut uniform = vec![1.0f32; len];
        uniform[0] = -((len - 1) as f32);
        row.ewgts = Some(uniform);
    }

    let rv = conjugate_gradient(graph, y_coords, &b, n, tol, max_iterations, diag);

    // restore original edge weights
    for (row, old) in graph.iter_mut().zip(saved) {
        row.ewgts = old;
    }

    // C: `if (conjugate_gradient(...) < 0) rv = 1;` — the CG returns 0/1, so
    // the test is dead and the failure flag never rises.
    let _ = rv;
    false
}
