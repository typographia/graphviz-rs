//! `lib/neatogen/embed_graph.c` + `lib/neatogen/pca.c` — the high-dimensional
//! embedding (the smart-ini subspace source) and its PCA projection.
//!
//! Draw order (SparseSubspaceRule / W5RandDrawOrder): `embed_graph`'s FIRST
//! pivot is `rand() % n` (embed_graph.c:58); every later pivot is the
//! farthest node with NO tie-break draws.  `PCA_alloc` then runs
//! `power_iteration` — its `rand() % 100` guesses are the next draw sites.

use crate::common::rng::GlibcRand;
use crate::layout::neato::kkdist::{bfs, ngdijkstra};
use crate::layout::neato::kkutils::{compute_new_weights, restore_old_weights};
use crate::layout::neato::matrix::power_iteration;
use crate::layout::neato::state::VtxData;

/// embed_graph.c:30-98 — `embed_graph`: the `dim` pivot distances.
/// `reweight_graph` runs compute_new_weights and restores afterwards (the
/// C's `old_weights` walk — see [`restore_old_weights`]'s None case).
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
            graph.iter().take(n).map(|r| r.ewgts.clone().expect("row ewgts")).collect::<Vec<_>>()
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

    // select the first pivot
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

    // select other dim-1 nodes as pivots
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

/// embed_graph.c:101-115 — `center_coordinate`: each axis centered around 0;
/// `avg` is a double sum/n and the subtract truncates through `(DistType)`
/// (C's cast).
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

/// C's `(DistType)avg` — a double→int cast truncates toward zero (saturating
/// on the Rust edge; corpus values are far from the bound).
fn trunc_to_dist(avg: f64) -> i32 {
    if avg >= i32::MAX as f64 {
        i32::MAX
    } else if avg <= i32::MIN as f64 {
        i32::MIN
    } else {
        avg as i32
    }
}

/// pca.c:22 — the pairs-per-node constant.
const NUM_PAIRS: i32 = 4;

/// pca.c:24-70 — `PCA_alloc`: DD = coords × coordsᵀ (dim × dim), the
/// top `new_dim` eigenvectors by power_iteration, then the projection rows.
pub fn pca_alloc(
    coords: &[Vec<i32>],
    dim: usize,
    n: usize,
    new_coords: &mut [Vec<f64>],
    new_dim: usize,
    rng: &mut GlibcRand,
) {
    let mut eigs: Vec<Vec<f64>> = vec![vec![0.0f64; dim]; new_dim];

    let mut dd = vec![vec![0.0f64; dim]; dim]; // dim×dim matrix: coords×coordsᵀ

    for i in 0..dim {
        for j in 0..=i {
            // compute coords[i]*coords[j]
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

/// pca.c:72-97 — `iterativePCA_1D`: the 2-D smart direction through the
/// closest-pairs laplacian and one more power iteration.  A false return
/// (the retry cap) falls back to e_1 at the caller.
pub fn iterative_pca_1d(
    coords: &[Vec<f64>],
    dim: usize,
    n: usize,
    new_direction: &mut [f64],
    rng: &mut GlibcRand,
) -> bool {
    // Given that first projection of 'coords' is 'coords[0]' compute another
    // projection direction 'new_direction' that scatters points that are
    // close in 'coords[0]'
    //
    // find the nodes that were close in 'coords[0]' and construct the
    // appropriate Laplacian
    let laplacian = crate::layout::neato::closest::closest_pairs2graph(
        &coords[0],
        n,
        NUM_PAIRS * n as i32,
        rng,
    );

    // Compute coords*Lap*coords^T
    let mat1 = crate::layout::neato::matrix::mult_sparse_dense_mat_transpose(&laplacian, coords, n, dim);
    let mat = crate::layout::neato::matrix::mult_dense_mat_d(coords, &mat1, dim, n, dim);

    // Compute direction — C passes `&new_direction` as the eigs array, so
    // power_iteration writes the caller's buffer in place; only the final
    // content is observable, so the port copies back.
    let mut eigs: Vec<Vec<f64>> = vec![vec![0.0f64; dim]];
    let result = power_iteration(&mat, dim, 1, &mut eigs, rng);
    new_direction.copy_from_slice(&eigs[0]);
    result
}
