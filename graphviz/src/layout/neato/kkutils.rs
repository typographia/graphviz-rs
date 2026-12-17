//! `lib/neatogen/kkutils.c` — the all-pairs-shortest-path builders, the
use crate::layout::neato::kkdist::{bfs, ngdijkstra};
use crate::layout::neato::state::VtxData;
pub fn distance_kd(coords: &[Vec<f64>], dim: usize, i: usize, j: usize) -> f64 {
    let mut sum = 0.0f64;
    for k in 0..dim {
        sum += (coords[k][i] - coords[k][j]) * (coords[k][i] - coords[k][j]);
    }
    sum.sqrt()
}
pub fn common_neighbors(graph: &[VtxData], u: usize, v_vector: &[i32]) -> usize {
    let mut num_shared_neighbors = 0usize;
    let row = &graph[u];
    for j in 1..row.edges.len() {
        let neighbor = row.edges[j];
        if v_vector[neighbor as usize] > 0 {
            num_shared_neighbors += 1;
        }
    }
    num_shared_neighbors
}
pub fn fill_neighbors_vec_unweighted(graph: &[VtxData], vtx: usize, vtx_vec: &mut [i32]) {
    let row = &graph[vtx];
    for j in 1..row.edges.len() {
        vtx_vec[row.edges[j] as usize] = 1;
    }
}
pub fn empty_neighbors_vec(graph: &[VtxData], vtx: usize, vtx_vec: &mut [i32]) {
    let row = &graph[vtx];
    for j in 1..row.edges.len() {
        vtx_vec[row.edges[j] as usize] = 0;
    }
}
fn compute_apsp_dijkstra(graph: &[VtxData], n: usize) -> Vec<Vec<i32>> {
    let mut dij = vec![vec![0i32; n]; n];
    for i in 0..n {
        ngdijkstra(i, graph, n, &mut dij[i]);
    }
    dij
}
fn compute_apsp_simple(graph: &[VtxData], n: usize) -> Vec<Vec<i32>> {
    let mut dij = vec![vec![0i32; n]; n];
    for i in 0..n {
        bfs(i, graph, n, &mut dij[i]);
    }
    dij
}
pub fn compute_apsp(graph: &[VtxData], n: usize) -> Vec<Vec<i32>> {
    if graph[0].ewgts.is_some() {
        compute_apsp_dijkstra(graph, n)
    } else {
        compute_apsp_simple(graph, n)
    }
}
pub fn compute_new_weights(graph: &mut [VtxData], n: usize) {
    let mut vtx_vec = vec![0i32; n];
    for i in 0..n {
        let mut weights = vec![0.0f32; graph[i].edges.len()];
        fill_neighbors_vec_unweighted(graph, i, &mut vtx_vec);
        let deg_i = graph[i].edges.len() - 1;
        for j in 1..=deg_i {
            let neighbor = graph[i].edges[j] as usize;
            let deg_j = graph[neighbor].edges.len() - 1;
            weights[j] = (deg_i + deg_j - 2 * common_neighbors(graph, neighbor, &vtx_vec)) as f32;
        }
        empty_neighbors_vec(graph, i, &mut vtx_vec);
        graph[i].ewgts = Some(weights);
    }
}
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
pub fn compute_apsp_artificial_weights(graph: &mut [VtxData], n: usize) -> Vec<Vec<i32>> {
    let saved: Vec<Vec<f32>> = graph[0]
        .ewgts
        .as_ref()
        .map(|_| {
            graph
                .iter()
                .take(n)
                .map_collect(|r| r.ewgts.clone().expect("row ewgts"))
        })
        .unwrap_or_default();
    let old_weights = if saved.is_empty() {
        None
    } else {
        Some(saved.as_slice())
    };
    compute_new_weights(graph, n);
    let dij = compute_apsp_dijkstra(graph, n);
    restore_old_weights(graph, n, old_weights);
    dij
}
fn fcmpf(place: &[f32], a: i32, b: i32) -> i32 {
    let d1 = place[a as usize];
    let d2 = place[b as usize];
    if d1 < d2 {
        -1
    } else if d1 > d2 {
        1
    } else {
        0
    }
}
pub fn quicksort_placef(place: &[f32], ordering: &mut [i32], first: usize, last: usize) {
    if first < last {
        let slice = &mut ordering[first..=last];
        crate::common::glibc_qsort::glibc_qsort(slice, |&a, &b| fcmpf(place, a, b));
    }
}
pub fn quicksort_place(place: &[f64], ordering: &mut [i32]) {
    crate::common::glibc_qsort::glibc_qsort(ordering, |a, b| {
        let (x, y) = (place[*a as usize], place[*b as usize]);
        if x < y {
            -1
        } else if x > y {
            1
        } else {
            0
        }
    });
}
use crate::common::iter::IteratorExt as _;
