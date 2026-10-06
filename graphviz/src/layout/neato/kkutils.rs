//! `lib/neatogen/kkutils.c` — the all-pairs-shortest-path builders and the
//! subset-model reweighting.  The quicksort family (`quicksort_place(f)`,
//! kkutils.c:140-163) is D-for-W5 (callers are compute_hierarchy.c:77 and
//! quad_prog_solve.c:81 — W5b/c) and is not ported.

use crate::layout::neato::kkdist::{bfs, ngdijkstra};
use crate::layout::neato::state::VtxData;

/// kkutils.c:113-123 — `distance_kD`.
pub fn distance_kd(coords: &[Vec<f64>], dim: usize, i: usize, j: usize) -> f64 {
    // compute a k-D Euclidean distance between 'coords[*][i]' and
    // 'coords[*][j]'
    let mut sum = 0.0f64;
    for k in 0..dim {
        sum += (coords[k][i] - coords[k][j]) * (coords[k][i] - coords[k][j]);
    }
    sum.sqrt()
}

/// kkutils.c:21-33 — `common_neighbors`.
pub fn common_neighbors(graph: &[VtxData], u: usize, v_vector: &[i32]) -> usize {
    // count number of common neighbors of 'v_vector' and 'u'
    let mut num_shared_neighbors = 0usize;
    let row = &graph[u];
    for j in 1..row.edges.len() {
        let neighbor = row.edges[j];
        if v_vector[neighbor as usize] > 0 {
            // a shared neighbor
            num_shared_neighbors += 1;
        }
    }
    num_shared_neighbors
}

/// kkutils.c:34-42 — `fill_neighbors_vec_unweighted`.
pub fn fill_neighbors_vec_unweighted(graph: &[VtxData], vtx: usize, vtx_vec: &mut [i32]) {
    // a node is NOT a neighbor of itself!
    let row = &graph[vtx];
    for j in 1..row.edges.len() {
        vtx_vec[row.edges[j] as usize] = 1;
    }
}

/// kkutils.c:44-50 — `empty_neighbors_vec`.
pub fn empty_neighbors_vec(graph: &[VtxData], vtx: usize, vtx_vec: &mut [i32]) {
    let row = &graph[vtx];
    for j in 1..row.edges.len() {
        vtx_vec[row.edges[j] as usize] = 0;
    }
}

/// kkutils.c:52-65 — `compute_apsp_dijkstra` ("assumes the graph has
/// weights").  Returns the n×n DistType matrix.
fn compute_apsp_dijkstra(graph: &[VtxData], n: usize) -> Vec<Vec<i32>> {
    let mut dij = vec![vec![0i32; n]; n];
    for i in 0..n {
        ngdijkstra(i, graph, n, &mut dij[i]);
    }
    dij
}

/// kkutils.c:67-83 — `compute_apsp_simple` (unweighted).
fn compute_apsp_simple(graph: &[VtxData], n: usize) -> Vec<Vec<i32>> {
    let mut dij = vec![vec![0i32; n]; n];
    for i in 0..n {
        bfs(i, graph, n, &mut dij[i]);
    }
    dij
}

/// kkutils.c:85-92 — `compute_apsp`.
pub fn compute_apsp(graph: &[VtxData], n: usize) -> Vec<Vec<i32>> {
    if graph[0].ewgts.is_some() {
        compute_apsp_dijkstra(graph, n)
    } else {
        compute_apsp_simple(graph, n)
    }
}

/// kkutils.c:165-194 — `compute_new_weights`: reweight the graph so high
/// degree nodes separate.  C swaps each row's `ewgts` pointer into one
/// contiguous scratch block; the port stores the rows and hands the old rows
/// back through [`restore_old_weights`]'s shape (the caller keeps the old
/// rows it saved).
pub fn compute_new_weights(graph: &mut [VtxData], n: usize) {
    let mut vtx_vec = vec![0i32; n];
    for i in 0..n {
        let mut weights = vec![0.0f32; graph[i].edges.len()];
        fill_neighbors_vec_unweighted(graph, i, &mut vtx_vec);
        let deg_i = graph[i].edges.len() - 1;
        for j in 1..=deg_i {
            let neighbor = graph[i].edges[j] as usize;
            let deg_j = graph[neighbor].edges.len() - 1;
            // `(float)(deg_i + deg_j - 2 * common_neighbors(...))`
            weights[j] = (deg_i + deg_j - 2 * common_neighbors(graph, neighbor, &vtx_vec)) as f32;
        }
        empty_neighbors_vec(graph, i, &mut vtx_vec);
        graph[i].ewgts = Some(weights);
    }
}

/// kkutils.c:196-207 — `restore_old_weights`: C frees the scratch and either
/// restores the saved rows or NULLs them.  C's NULL case leaves rows 1..
/// pointing into the freed scratch (only row 0 is nulled) — observationally
/// exact as `None`: the rows are never read again and `graph[0].ewgts ==
/// NULL` is the one test that matters (bfs's bump gate).
pub fn restore_old_weights(graph: &mut [VtxData], n: usize, old_weights: Option<&[Vec<f32>]>) {
    if let Some(old) = old_weights {
        for (i, row) in graph.iter_mut().take(n).enumerate() {
            row.ewgts = Some(old[i].clone());
        }
    } else {
        for row in graph.iter_mut().take(n) {
            row.ewgts = None;
        }
    }
}

/// kkutils.c:94-104 — `compute_apsp_artificial_weights` (the KK subset
/// model): compute_new_weights then the Dijkstra apsp, then restore.
pub fn compute_apsp_artificial_weights(graph: &mut [VtxData], n: usize) -> Vec<Vec<i32>> {
    let saved: Vec<Vec<f32>> = graph[0]
        .ewgts
        .as_ref()
        .map(|_| graph.iter().take(n).map(|r| r.ewgts.clone().expect("row ewgts")).collect())
        .unwrap_or_default();
    let old_weights = if saved.is_empty() { None } else { Some(saved.as_slice()) };
    compute_new_weights(graph, n);
    let dij = compute_apsp_dijkstra(graph, n);
    restore_old_weights(graph, n, old_weights);
    dij
}
