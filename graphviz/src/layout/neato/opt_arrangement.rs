//! `lib/neatogen/opt_arrangement.c` — the hierarchy energy's optimizer.
use crate::common::rng::GlibcRand;
use crate::layout::Diagnostics;
use crate::layout::neato::matrix::{conjugate_gradient, init_vec_orth1};
use crate::layout::neato::state::VtxData;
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
pub fn compute_y_coords(
    graph: &mut [VtxData],
    n: usize,
    y_coords: &mut [f64],
    max_iterations: usize,
    rand: &mut GlibcRand,
    diag: &mut Diagnostics,
) -> bool {
    let tol = 1e-3;
    let mut b = vec![0.0f64; n];
    construct_b(graph, n, &mut b);
    init_vec_orth1(n, y_coords, rand);
    let saved: Vec<Option<Vec<f32>>> = graph.iter().map_collect(|row| row.ewgts.clone());
    for row in graph.iter_mut().take(n) {
        let len = row.edges.len();
        let mut uniform = vec![1.0f32; len];
        uniform[0] = -((len - 1) as f32);
        row.ewgts = Some(uniform);
    }
    let rv = conjugate_gradient(graph, y_coords, &b, n, tol, max_iterations, diag);
    for (row, old) in graph.iter_mut().zip(saved) {
        row.ewgts = old;
    }
    let _ = rv;
    false
}
use crate::common::iter::IteratorExt as _;
