//! `lib/neatogen/embed_graph.c` + `lib/neatogen/pca.c` — the high-dimensional
use crate::common::rng::GlibcRand;
use crate::layout::neato::kkdist::{bfs, ngdijkstra};
use crate::layout::neato::kkutils::{compute_new_weights, restore_old_weights};
use crate::layout::neato::matrix::power_iteration;
use crate::layout::neato::state::VtxData;
pub fn embed_graph(
    graph: &mut [VtxData],
    n: usize,
    dim: usize,
    reweight_graph: bool,
    rng: &mut GlibcRand,
) -> Vec<Vec<i32>> {
    let mut dist = vec![0i32; n];
    let old_weights = if reweight_graph {
        Some(if graph[0].ewgts.is_some() {
            graph
                .iter()
                .take(n)
                .map_collect(|r| r.ewgts.clone().expect("row ewgts"))
        } else {
            Vec::new()
        })
    } else {
        None
    };
    let old_ref = match &old_weights {
        Some(v) if !v.is_empty() => Some(v.as_slice()),
        _ => None,
    };
    let mut coords = vec![vec![0i32; n]; dim];
    if reweight_graph {
        compute_new_weights(graph, n);
    }
    let mut node = (rng.rand() % n as i32) as usize;
    if reweight_graph {
        ngdijkstra(node, graph, n, &mut coords[0]);
    } else {
        bfs(node, graph, n, &mut coords[0]);
    }
    let mut max_dist = 0i32;
    for i in 0..n {
        dist[i] = coords[0][i];
        if dist[i] > max_dist {
            node = i;
            max_dist = dist[i];
        }
    }
    for i in 1..dim {
        if reweight_graph {
            ngdijkstra(node, graph, n, &mut coords[i]);
        } else {
            bfs(node, graph, n, &mut coords[i]);
        }
        max_dist = 0;
        for j in 0..n {
            dist[j] = dist[j].min(coords[i][j]);
            if dist[j] > max_dist {
                node = j;
                max_dist = dist[j];
            }
        }
    }
    if reweight_graph {
        restore_old_weights(graph, n, old_ref);
    }
    coords
}
pub fn center_coordinate(coords: &mut [Vec<i32>], n: usize, dim: usize) {
    for i in 0..dim {
        let mut sum = 0.0f64;
        for j in 0..n {
            sum += coords[i][j] as f64;
        }
        let avg = sum / n as f64;
        for j in 0..n {
            coords[i][j] -= trunc_to_dist(avg);
        }
    }
}
fn trunc_to_dist(avg: f64) -> i32 {
    if avg >= i32::MAX as f64 {
        i32::MAX
    } else if avg <= i32::MIN as f64 {
        i32::MIN
    } else {
        avg as i32
    }
}
const NUM_PAIRS: i32 = 4;
pub fn pca_alloc(
    coords: &[Vec<i32>],
    dim: usize,
    n: usize,
    new_coords: &mut [Vec<f64>],
    new_dim: usize,
    rng: &mut GlibcRand,
) {
    let mut eigs: Vec<Vec<f64>> = vec![vec![0.0f64; dim]; new_dim];
    let mut dd = vec![vec![0.0f64; dim]; dim];
    for i in 0..dim {
        for j in 0..=i {
            let mut sum = 0.0f64;
            for k in 0..n {
                sum += coords[i][k] as f64 * coords[j][k] as f64;
            }
            dd[i][j] = sum;
            dd[j][i] = sum;
        }
    }
    power_iteration(&dd, dim, new_dim, &mut eigs, rng);
    for j in 0..new_dim {
        for i in 0..n {
            let mut sum = 0.0f64;
            for k in 0..dim {
                sum += coords[k][i] as f64 * eigs[j][k];
            }
            new_coords[j][i] = sum;
        }
    }
}
pub fn iterative_pca_1d(
    coords: &[Vec<f64>],
    dim: usize,
    n: usize,
    new_direction: &mut [f64],
    rng: &mut GlibcRand,
) -> bool {
    let laplacian = crate::layout::neato::closest::closest_pairs2graph(
        &coords[0],
        n,
        NUM_PAIRS * n as i32,
        rng,
    );
    let mat1 =
        crate::layout::neato::matrix::mult_sparse_dense_mat_transpose(&laplacian, coords, n, dim);
    let mat = crate::layout::neato::matrix::mult_dense_mat_d(coords, &mat1, dim, n, dim);
    let mut eigs: Vec<Vec<f64>> = vec![vec![0.0f64; dim]];
    let result = power_iteration(&mat, dim, 1, &mut eigs, rng);
    new_direction.copy_from_slice(&eigs[0]);
    result
}
use crate::common::iter::IteratorExt as _;
