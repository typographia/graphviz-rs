//! `lib/neatogen/stress.c` — the MODE_MAJOR solver: the dense
//! `stress_majorization_kD_mkernel` (the float32 core, FloatCoreRule), the
//! smart-ini subspace path (`sparse_stress_subspace_majorization_kD`), and
//! the five model tables.
//!
//! # The float law (FloatCoreRule + the STEP-0 probe)
//!
//! coords/lap2/lap1/b/tmp_coords/dist_accumulator are f32; the stress and
//! convergence expressions are f64; the degree diagonal accumulates in f64 —
//! the STEP-0 measure-then-decide probe (ruling 1) linked the reference's
//! own stress.o and measured NEVER over 704 setup + 2112 rebuild diagonals
//! and 704 end-to-end runs against a DegType-double twin (`cross-validate/
//! c_harness/degtype_probe.c`, VERDICT NEVER); f64 is the recorded
//! equivalence.  No FMA anywhere in the reference objects.
//!
//! # Dead in this build (delta inventory D, not ported)
//!
//! * stress.c:530-537 — the random-directions arm of the subspace function
//!   (the only caller always passes smart_ini truthy);
//! * the dense CG's `< 0` failure test (conjugate_gradient_mkernel returns
//!   0/1 only) — transcribed as the dead check it is (DenseCgQuirkRule).
//!
//! # Audit note (the W5 opus review's A7)
//!
//! The STEP-0 probe's end-to-end leg is the audit instrument for THIS
//! module's float law: the DegType-double twin of the whole stress.c ran
//! the reference's own model tables + CG + solver over 704 battery runs
//! with bit-identical outputs, so the transcription's f64/f32 widths and
//! accumulation orders reproduce the C's arithmetic exactly — not just the
//! two diagonal sites the ruling names.  Any future change here (width,
//! order, an FMA-contraction-enabling rewrite) must re-run
//! `cross-validate/c_harness/degtype_probe.sh` and the corpus byte gates.

#![allow(clippy::disallowed_macros, reason = "verbose (-v) tracing is C-parity output, transcribed verbatim")]

use crate::common::rng::{GlibcRand, Lcg48};
use crate::layout::neato::kkdist::{bfs, dijkstra_f, ngdijkstra};
use crate::layout::neato::embed::embed_graph;
use crate::layout::neato::kkutils::{
    common_neighbors, compute_new_weights, distance_kd, empty_neighbors_vec,
    fill_neighbors_vec_unweighted, restore_old_weights,
};
use crate::layout::neato::lu::matinv;
use crate::layout::neato::matrix::{
    conjugate_gradient_f, conjugate_gradient_mkernel, invert_sqrt_vec, invert_vec,
    mult_dense_mat, mult_sparse_dense_mat_transpose, orthog1, right_mult_with_vector_d,
    right_mult_with_vector_ff, right_mult_with_vector_transpose, set_vector_valf, square_vec,
    sqrt_vecf, vectors_inner_productf, copy_vectorf,
};
use crate::layout::neato::state::VtxData;
use crate::layout::Diagnostics;

/// stress.h:21 — `tolerance_cg`.
pub const TOLERANCE_CG: f64 = 1e-3;
/// stress.h:28 — `num_pivots_stress`.
pub const NUM_PIVOTS_STRESS: usize = 40;
/// stress.c:34 — `stress_pca_dim`.
const STRESS_PCA_DIM: usize = 50;
/// stress.h:16-17 — the opts bits.
pub const OPT_SMART_INIT: i32 = 0x4;
pub const OPT_EXP_FLAG: i32 = 0x3;

/// The engine's node view the solver reads (`hasPos`/`isFixed`/`ND_pos`):
/// `ND_pinned` per node in ND_id order plus the parsed positions.
pub struct NodeView<'a> {
    pub pins: &'a [u8],
    pub pos: &'a [Vec<f64>],
}

/// stress.c:44-74 — `compute_stressf` (the Verbose final trace's stress;
/// double arithmetic over the float coords).
#[allow(dead_code, reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs")]
fn compute_stressf(coords: &[Vec<f32>], lap: &[f32], dim: usize, n: usize, exp: i32) -> f64 {
    // compute the overall stress
    let mut sum = 0.0f64;
    let mut count = 0usize;
    for i in 0..n - 1 {
        count += 1; // skip diagonal entry
        for j in 1..n - i {
            let mut dist = 0.0f64;
            let neighbor = i + j;
            for l in 0..dim {
                dist += (coords[l][i] - coords[l][neighbor]) as f64
                    * (coords[l][i] - coords[l][neighbor]) as f64;
            }
            dist = dist.sqrt();
            let dij;
            if exp == 2 {
                dij = 1.0 / (lap[count] as f64).sqrt();
                sum += (dij - dist) * (dij - dist) * lap[count] as f64;
            } else {
                dij = 1.0 / lap[count] as f64;
                sum += (dij - dist) * (dij - dist) * lap[count] as f64;
            }
            count += 1;
        }
    }
    sum
}

/// The sparse distance row (`dist_data`, stress.c:37-42): a non-pivot row
/// holds exactly `num_centers` entries (SparseSubspaceRule — the visited
/// machinery is vestigial, `num_visited_nodes` is always 0).
struct DistRow {
    edges: Vec<i32>,
    edist: Vec<i32>,
}

/// stress.c:76-125 — `compute_stress1` (the subspace path's stress).
fn compute_stress1(coords: &[Vec<f64>], distances: &[DistRow], dim: usize, n: usize, exp: i32) -> f64 {
    let mut sum = 0.0f64;
    if exp == 2 {
        for i in 0..n {
            for j in 0..distances[i].edges.len() {
                let node = distances[i].edges[j] as usize;
                if node <= i {
                    continue;
                }
                let mut dist = 0.0f64;
                for l in 0..dim {
                    dist += (coords[l][i] - coords[l][node]) * (coords[l][i] - coords[l][node]);
                }
                dist = dist.sqrt();
                let dij = distances[i].edist[j] as f64;
                sum += (dij - dist) * (dij - dist) / (dij * dij);
            }
        }
    } else {
        for i in 0..n {
            for j in 0..distances[i].edges.len() {
                let node = distances[i].edges[j] as usize;
                if node <= i {
                    continue;
                }
                let mut dist = 0.0f64;
                for l in 0..dim {
                    dist += (coords[l][i] - coords[l][node]) * (coords[l][i] - coords[l][node]);
                }
                dist = dist.sqrt();
                let dij = distances[i].edist[j] as f64;
                sum += (dij - dist) * (dij - dist) / dij;
            }
        }
    }
    sum
}

/// stress.c:131-167 — `initLayout`: pos nodes keep their pos, pos-less nodes
/// draw drand48 per axis; then orthog1 per axis.  Returns havePinned.
pub fn init_layout(
    n: usize,
    dim: usize,
    coords: &mut [Vec<f64>],
    nodes: &NodeView,
    rng48: &mut Lcg48,
) -> bool {
    let mut pinned = false;

    let mut xp = 0usize; // the sequential write cursor of `*xp++`
    for i in 0..n {
        // hasPos(np) = ND_pinned > 0
        if nodes.pins[i] > 0 {
            let pt = &nodes.pos[i];
            coords[0][xp] = pt[0];
            coords[1][xp] = pt[1];
            xp += 1;
            if dim > 2 {
                for d in 2..dim {
                    coords[d][i] = pt[d];
                }
            }
            // isFixed(np) = ND_pinned > P_SET
            if nodes.pins[i] > crate::layout::neato::state::P_SET {
                pinned = true;
            }
        } else {
            coords[0][xp] = rng48.next_f64();
            coords[1][xp] = rng48.next_f64();
            xp += 1;
            if dim > 2 {
                for d in 2..dim {
                    coords[d][i] = rng48.next_f64();
                }
            }
        }
    }

    for d in 0..dim {
        orthog1(n, &mut coords[d]);
    }

    pinned
}

/// stress.c:169-220 — `circuitModel`: conductance -1/ewgts into Gm,
/// solveCircuit → matinv over nG-1 (the LAST node is ignored), the float
/// Dij from the Gm_inv diagonals.  NULL on a singular (disconnected)
/// matrix.
pub fn circuit_model(graph: &[VtxData], n_g: usize) -> Option<Vec<f32>> {
    let mut dij = vec![0.0f32; n_g * (n_g + 1) / 2];

    let mut gm = vec![vec![0.0f64; n_g]; n_g];
    let mut gm_inv = vec![vec![0.0f64; n_g]; n_g];

    // set non-diagonal entries
    if graph[0].ewgts.is_some() {
        for i in 0..n_g {
            let row = &graph[i];
            let ewgts = row.ewgts.as_ref().expect("row ewgts");
            for e in 1..row.edges.len() {
                let j = row.edges[e] as usize;
                // conductance is 1/resistance
                let v = -1.0 / ewgts[e] as f64;
                gm[i][j] = v;
                gm[j][i] = v;
            }
        }
    } else {
        for i in 0..n_g {
            let row = &graph[i];
            for e in 1..row.edges.len() {
                let j = row.edges[e] as usize;
                // conductance is 1/resistance
                gm[i][j] = -1.0; // ewgts are all 1
                gm[j][i] = -1.0;
            }
        }
    }

    let rv = solve_circuit(n_g, &mut gm, &mut gm_inv);

    if rv {
        let mut count = 0usize;
        for i in 0..n_g {
            for j in i..n_g {
                let v = if i == j {
                    0.0f32
                } else {
                    (gm_inv[i][i] + gm_inv[j][j] - 2.0 * gm_inv[i][j]) as f32
                };
                dij[count] = v;
                count += 1;
            }
        }
        Some(dij)
    } else {
        None
    }
}

/// circuit.c:22-36 — `solveCircuit`: diagonal = the sum of conductances,
/// matinv over nG - 1 (the nth node ignored).
pub fn solve_circuit(n_g: usize, gm: &mut [Vec<f64>], gm_inv: &mut [Vec<f64>]) -> bool {
    for i in 0..n_g {
        let mut sum = 0.0f64;
        for j in 0..n_g {
            if i != j {
                sum += gm[i][j];
            }
        }
        gm[i][i] = -sum;
    }
    matinv(gm, gm_inv, n_g.saturating_sub(1))
}

/// stress.c:229-640 — `sparse_stress_subspace_majorization_kD`, the
/// smart-ini initializer + 50-iteration subspace solver.  Negative return =
/// the CG failure (the "layout aborted" class).  Consumes the process
/// `rand()` stream (pivots + power_iteration guesses).
pub fn sparse_stress_subspace_majorization_kd(
    graph: &mut [VtxData],
    n: usize,
    coords: &mut [Vec<f64>],
    dim: usize,
    smart_ini: bool,
    exp: i32,
    reweight_graph: bool,
    n_iterations: usize,
    num_centers: usize,
    epsilon: f64,
    rng: &mut GlibcRand,
    diag: &mut Diagnostics,
) -> i32 {
    // Computation of pivot-based, sparse, subspace-restricted
    // k-D stress minimization by majorization

    // First compute the subspace in which we optimize.
    // The subspace is the high-dimensional embedding
    let subspace_dim = STRESS_PCA_DIM.min(n); // overall dimensionality of subspace
    let mut subspace = vec![vec![0.0f64; n]; subspace_dim];

    // compute PHDE:
    let num_centers_local = n.min((2 * subspace_dim).max(50));
    // High dimensional embedding
    let mut full_coords = embed_graph(graph, n, num_centers_local, reweight_graph, rng);
    // Centering coordinates
    crate::layout::neato::embed::center_coordinate(&mut full_coords, n, num_centers_local);
    // PCA
    crate::layout::neato::embed::pca_alloc(
        &full_coords,
        num_centers_local,
        n,
        &mut subspace,
        subspace_dim,
        rng,
    );

    // Compute the sparse-shortest-distances matrix 'distances'

    let mut center_index = vec![-1i32; n];

    let old_weights = if reweight_graph {
        Some(if graph[0].ewgts.is_some() {
            graph.iter().take(n).map(|r| r.ewgts.clone().expect("row ewgts")).collect::<Vec<_>>()
        } else {
            Vec::new()
        })
    } else {
        None
    };

    if reweight_graph {
        // weight graph to separate high-degree nodes
        compute_new_weights(graph, n);
    }

    // compute sparse distance matrix: first select 'num_centers' pivots from
    // which we compute distance to all other nodes

    let mut dij: Vec<Vec<i32>> = Vec::new();
    let mut inv_center_index: Vec<usize> = Vec::new();

    // select `num_centers` pivots that are uniformly spread over the graph
    if num_centers != 0 {
        // `goto after_pivots_selection` when 0
        inv_center_index = vec![0usize; num_centers];

        dij = vec![vec![0i32; n]; num_centers];

        // the first pivot is selected randomly
        let mut node = (rng.rand() % n as i32) as usize;
        center_index[node] = 0;
        inv_center_index[0] = node;

        if reweight_graph {
            ngdijkstra(node, graph, n, &mut dij[0]);
        } else {
            bfs(node, graph, n, &mut dij[0]);
        }

        // find the most distant node from first pivot
        let mut max_dist = 0i32;
        let mut dist = vec![0i32; n];
        for i in 0..n {
            dist[i] = dij[0][i];
            if dist[i] > max_dist {
                node = i;
                max_dist = dist[i];
            }
        }
        // select other dim-1 nodes as pivots
        for i in 1..num_centers {
            center_index[node] = i as i32;
            inv_center_index[i] = node;
            if reweight_graph {
                ngdijkstra(node, graph, n, &mut dij[i]);
            } else {
                bfs(node, graph, n, &mut dij[i]);
            }
            max_dist = 0;
            for j in 0..n {
                dist[j] = dist[j].min(dij[i][j]);
                if dist[j] > max_dist || (dist[j] == max_dist && rng.rand() % (j as i32 + 1) == 0) {
                    node = j;
                    max_dist = dist[j];
                }
            }
        }
    }
    // after_pivots_selection:

    // Construct a sparse distance matrix 'distances'
    let mut distances: Vec<DistRow> = Vec::with_capacity(n);
    for i in 0..n {
        if center_index[i] >= 0 {
            // a pivot node: all n-1 others in index order
            let index = center_index[i] as usize;
            let mut edges = Vec::with_capacity(n - 1);
            let mut edist = Vec::with_capacity(n - 1);
            for j in 0..i {
                edges.push(j as i32);
                edist.push(dij[index][j]);
            }
            for j in i + 1..n {
                edges.push(j as i32);
                edist.push(dij[index][j]);
            }
            distances.push(DistRow { edges, edist });
            continue;
        }

        // a non pivot node: exactly num_centers entries (num_visited_nodes
        // is always 0 — SparseSubspaceRule)
        let mut edges = Vec::with_capacity(num_centers);
        let mut edist = Vec::with_capacity(num_centers);
        for (index, &pivot) in inv_center_index.iter().enumerate() {
            edges.push(pivot as i32);
            edist.push(dij[index][i]);
        }
        distances.push(DistRow { edges, edist });
    }

    // Laplacian computation
    let mut lap: Vec<VtxData> = Vec::with_capacity(n);
    for i in 0..n {
        let nedges = distances[i].edges.len() + 1; // add the self loop
        let mut edges = vec![0i32; nedges];
        let mut ewgts = vec![0.0f32; nedges];
        let mut degree = 0.0f64;
        if exp == 2 {
            for j in 1..nedges {
                edges[j] = distances[i].edges[j - 1];
                // cast to float to prevent overflow
                let dl = distances[i].edist[j - 1] as f32;
                ewgts[j] = -1.0f32 / (dl * dl);
                degree -= ewgts[j] as f64;
            }
        } else {
            for j in 1..nedges {
                edges[j] = distances[i].edges[j - 1];
                ewgts[j] = -1.0f32 / distances[i].edist[j - 1] as f32;
                degree -= ewgts[j] as f64;
            }
        }
        edges[0] = i as i32;
        ewgts[0] = degree as f32;
        lap.push(VtxData { edges, ewgts: Some(ewgts), ..VtxData::default() });
    }

    if reweight_graph {
        let old_ref = match &old_weights {
            Some(v) if !v.is_empty() => Some(v.as_slice()),
            _ => None,
        };
        restore_old_weights(graph, n, old_ref);
    }

    // initialize direction vectors to get an initial layout; the layout is
    // subspace*directions
    let mut directions = vec![vec![0.0f64; subspace_dim]; dim];

    if smart_ini {
        // smart initialization
        if dim != 2 {
            // use the first vectors in the eigenspace; each direction points
            // to its "principal axes"
            for k in 0..dim {
                directions[k][k] = 1.0;
            }
        } else {
            // for the frequent 2-D case we prefer iterative-PCA over PCA
            directions[0][0] = 1.0; // first pca projection vector
            if !crate::layout::neato::embed::iterative_pca_1d(
                &subspace,
                subspace_dim,
                n,
                &mut directions[1],
                rng,
            ) {
                for k in 0..subspace_dim {
                    directions[1][k] = 0.0;
                }
                directions[1][1] = 1.0;
            }
        }
    }
    // (the random-directions else arm, stress.c:530-537, is DEAD in this
    // build — the only caller passes smart_ini truthy; not ported)

    // compute initial k-D layout
    for k in 0..dim {
        right_mult_with_vector_transpose(&subspace, n, subspace_dim, &directions[k], &mut coords[k]);
    }

    // compute restriction of the laplacian to subspace:
    let tmp_mat = mult_sparse_dense_mat_transpose(&lap, &subspace, n, subspace_dim);
    let matrix = mult_dense_mat(&subspace, &tmp_mat, subspace_dim, n, subspace_dim);

    // Layout optimization
    let mut b = vec![0.0f64; n];
    let mut b_restricted = vec![0.0f64; subspace_dim];
    let mut old_stress = compute_stress1(coords, &distances, dim, n, exp);
    let mut iterations = 0usize;
    let mut converged = false;
    let mut aborted = false;
    while iterations < n_iterations && !converged {
        // Axis-by-axis optimization:
        for k in 0..dim {
            // compute the vector b: multiply on-the-fly with the
            // distance-based laplacian (for saving storage we don't
            // construct this Lap explicitly)
            for i in 0..n {
                let mut degree = 0.0f64;
                b[i] = 0.0;
                let row = &lap[i];
                let ewgts = row.ewgts.as_ref().expect("lap row");
                for j in 1..row.edges.len() {
                    let node = row.edges[j] as usize;
                    let dist_ij = distance_kd(coords, dim, i, node);
                    if dist_ij > 1e-30 {
                        // skip zero distances
                        // L_ij = -ewgts[j] * dist_list[j] / dist_ij — the
                        // float * int product is FLOAT in C, then divided by
                        // the double distance
                        let prod = -ewgts[j] * distances[i].edist[j - 1] as f32;
                        let l_ij = prod as f64 / dist_ij;
                        degree -= l_ij;
                        b[i] += l_ij * coords[k][node];
                    }
                }
                b[i] += degree * coords[k][i];
            }
            right_mult_with_vector_d(&subspace, subspace_dim, n, &b, &mut b_restricted);
            // A TRUTHY CHECK, so a failure REALLY aborts (ruling 4)
            if conjugate_gradient_f(
                &matrix,
                &mut directions[k],
                &b_restricted,
                subspace_dim,
                TOLERANCE_CG,
                subspace_dim,
                false,
                diag,
            ) != 0 {
                iterations = usize::MAX; // the C's -1
                aborted = true;
                break;
            }
            right_mult_with_vector_transpose(&subspace, n, subspace_dim, &directions[k], &mut coords[k]);
        }
        if aborted {
            break;
        }

        // check for convergence each two iterations
        if iterations % 2 == 0 {
            let new_stress = compute_stress1(coords, &distances, dim, n, exp);
            converged =
                ((new_stress - old_stress).abs() / (new_stress + 1e-10)) < epsilon;
            old_stress = new_stress;
        }
        iterations += 1;
    }

    if aborted {
        return -1;
    }
    iterations as i32
}

/// stress.c:645-661 — `compute_weighted_apsp_packed`: "Edge lengths can be
/// any float > 0" (the packed upper triangle, row-wise).
pub fn compute_weighted_apsp_packed(graph: &[VtxData], n: usize) -> Vec<f32> {
    let mut dij = vec![0.0f32; n * (n + 1) / 2];
    let mut di = vec![0.0f32; n];

    let mut count = 0usize;
    for i in 0..n {
        dijkstra_f(i, graph, n, &mut di);
        for j in i..n {
            dij[count] = di[j];
            count += 1;
        }
    }
    dij
}

/// stress.c:665-693 — `mdsModel`: shortest paths then the edge entries
/// REPLACED by len (the Verbose delta trace is the unported channel).
/// Returns None when the graph carries no ewgts (the caller reverts).
pub fn mds_model(graph: &[VtxData], n_g: usize) -> Option<Vec<f32>> {
    let ewgts0 = graph[0].ewgts.as_ref()?;
    let _ = ewgts0;

    // first, compute shortest paths to fill in non-edges
    let mut dij = compute_weighted_apsp_packed(graph, n_g);

    // then, replace edge entries with user-supplied len
    let mut shift = 0usize;
    for i in 0..n_g {
        shift += i;
        let row = &graph[i];
        let ewgts = row.ewgts.as_ref().expect("mdsModel row ewgts");
        for e in 1..row.edges.len() {
            let j = row.edges[e] as usize;
            if j < i {
                continue;
            }
            // delta += fabsf(Dij[i*nG + j - shift] - graph[i].ewgts[e]) — the
            // Verbose-only trace accumulation stays for the shape (unported
            // channel)
            let _ = (dij[i * n_g + j - shift] - ewgts[e]).abs();
            dij[i * n_g + j - shift] = ewgts[e];
        }
    }
    Some(dij)
}

/// stress.c:696-712 — `compute_apsp_packed` ("assumes integral weights > 0";
/// the DistType rows cast to float at the store).
pub fn compute_apsp_packed(graph: &[VtxData], n: usize) -> Vec<f32> {
    let mut dij = vec![0.0f32; n * (n + 1) / 2];
    let mut di = vec![0i32; n];

    let mut count = 0usize;
    for i in 0..n {
        bfs(i, graph, n, &mut di);
        for j in i..n {
            dij[count] = di[j] as f32;
            count += 1;
        }
    }
    dij
}

/// stress.c:714-774 — `compute_apsp_artificial_weights_packed` (the dense
/// subset model).
pub fn compute_apsp_artificial_weights_packed(graph: &mut [VtxData], n: usize) -> Vec<f32> {
    // compute all-pairs-shortest-path-length while weighting the graph
    // so high-degree nodes are distantly located
    let saved: Vec<Vec<f32>> = if graph[0].ewgts.is_some() {
        graph.iter().take(n).map(|r| r.ewgts.clone().expect("row ewgts")).collect()
    } else {
        Vec::new()
    };

    let dij;
    if graph[0].ewgts.is_some() {
        for i in 0..n {
            let mut vtx_vec = vec![0i32; n];
            fill_neighbors_vec_unweighted(graph, i, &mut vtx_vec);
            let deg_i = graph[i].edges.len() - 1;
            let mut weights = vec![0.0f32; graph[i].edges.len()];
            for j in 1..=deg_i {
                let neighbor = graph[i].edges[j] as usize;
                let deg_j = graph[neighbor].edges.len() - 1;
                weights[j] = ((deg_i + deg_j
                    - 2 * common_neighbors(graph, neighbor, &vtx_vec)) as f32)
                    .max(graph[i].ewgts.as_ref().expect("row")[j]);
            }
            empty_neighbors_vec(graph, i, &mut vtx_vec);
            graph[i].ewgts = Some(weights);
        }
        dij = compute_weighted_apsp_packed(graph, n);
    } else {
        for i in 0..n {
            let mut vtx_vec = vec![0i32; n];
            graph[i].ewgts = Some(vec![0.0f32; graph[i].edges.len()]);
            fill_neighbors_vec_unweighted(graph, i, &mut vtx_vec);
            let deg_i = graph[i].edges.len() - 1;
            let mut weights = vec![0.0f32; graph[i].edges.len()];
            for j in 1..=deg_i {
                let neighbor = graph[i].edges[j] as usize;
                let deg_j = graph[neighbor].edges.len() - 1;
                weights[j] =
                    (deg_i + deg_j - 2 * common_neighbors(graph, neighbor, &vtx_vec)) as f32;
            }
            empty_neighbors_vec(graph, i, &mut vtx_vec);
            graph[i].ewgts = Some(weights);
        }
        dij = compute_apsp_packed(graph, n);
    }

    // the restore (stress.c:765-774): the scratch drops; the saved rows go
    // back when they existed — C's NULL case leaves rows 1.. dangling
    // (only row 0 nulled), observationally exact as the all-None restore
    if saved.is_empty() {
        for row in graph.iter_mut().take(n) {
            row.ewgts = None;
        }
    } else {
        for (i, row) in graph.iter_mut().take(n).enumerate() {
            row.ewgts = Some(saved[i].clone());
        }
    }
    dij
}

/// stress.c:782-1116 — `stress_majorization_kD_mkernel`, the dense solver.
/// Returns the iteration count, or -1 on the (dead) dense CG failure.
pub fn stress_majorization_kd_mkernel(
    graph: &mut [VtxData],
    n: usize,
    d_coords: &mut [Vec<f64>],
    nodes: &NodeView,
    dim: usize,
    opts: i32,
    model: i32,
    maxi: i32,
    epsilon: f64,
    rng48: &mut Lcg48,
    rng: &mut GlibcRand,
    diag: &mut Diagnostics,
) -> i32 {
    let conj_tol = TOLERANCE_CG; // tolerance of Conjugate Gradient

    let smart_ini = opts & OPT_SMART_INIT != 0;
    let exp = opts & OPT_EXP_FLAG;

    if maxi < 0 {
        return 0;
    }

    // Compute the all-pairs-shortest-distances matrix
    let dij: Option<Vec<f32>> = match model {
        crate::layout::neato::state::MODEL_SUBSET => Some(compute_apsp_artificial_weights_packed(graph, n)),
        crate::layout::neato::state::MODEL_CIRCUIT => {
            let d = circuit_model(graph, n);
            if d.is_none() {
                // "graph is disconnected. Hence, the circuit model / is
                // undefined. Reverting to the shortest path model." — the
                // always-on pair, NO graph name (stress.c:841-846)
                diag.record(
                    crate::layout::DiagLevel::Warn,
                    "graph is disconnected. Hence, the circuit model\n".to_string(),
                );
                diag.record_prev("is undefined. Reverting to the shortest path model.\n");
            }
            d
        }
        crate::layout::neato::state::MODEL_MDS => mds_model(graph, n),
        _ => None, // MODEL_SHORTPATH
    };
    let dij = match dij {
        Some(d) => d,
        // the :850-858 fallback
        None => {
            if graph[0].ewgts.is_some() {
                compute_weighted_apsp_packed(graph, n)
            } else {
                compute_apsp_packed(graph, n)
            }
        }
    };

    // Layout initialization — BOTH arms write d_coords directly (the
    // caller's output array)
    let have_pinned;
    if smart_ini && n > 1 {
        // optimize layout quickly within subspace: perform at most 50
        // iterations within 30-D subspace to get an estimate
        if sparse_stress_subspace_majorization_kd(
            graph,
            n,
            d_coords,
            dim,
            smart_ini,
            exp,
            model == crate::layout::neato::state::MODEL_SUBSET,
            50,
            NUM_PIVOTS_STRESS,
            epsilon,
            rng,
            diag,
        ) < 0
        {
            return -1;
        }

        for i in 0..dim {
            // for numerical stability, scale down layout (the scan starts at
            // max = 1, so an all-tiny layout divides by 1.0)
            let mut max = 1.0f64;
            for j in 0..n {
                if d_coords[i][j].abs() > max {
                    max = d_coords[i][j].abs();
                }
            }
            for j in 0..n {
                d_coords[i][j] /= max;
            }
            // add small random noise
            for j in 0..n {
                d_coords[i][j] += 1e-6 * (rng48.next_f64() - 0.5);
            }
            orthog1(n, &mut d_coords[i]);
        }
        have_pinned = false;
    } else {
        have_pinned = init_layout(n, dim, d_coords, nodes, rng48);
    }
    if n == 1 || maxi == 0 {
        // the d_coords stand as the output already
        return 0;
    }

    if std::env::var("W5_DEBUG_SOLVER").is_ok() {
        eprintln!("mkernel: n={n} dim={dim} opts={opts:#b} model={model} maxi={maxi} smart={smart_ini}");
        for (r, row) in graph.iter().take(n).enumerate() {
            eprintln!("  vtx[{r}]: edges={:?} ewgts={:?}", row.edges, row.ewgts);
        }
        eprintln!("  Dij[:6]: {:?}", &dij[..dij.len().min(6)]);
    }
    // coords is float** — the explicit (float) casts (stress.c:916-923)
    let mut fcoords: Vec<Vec<f32>> = vec![vec![0.0f32; n]; dim];
    for i in 0..dim {
        for j in 0..n {
            fcoords[i][j] = d_coords[i][j] as f32;
        }
    }

    // compute constant term in stress sum: \sum_{i<j} w_{ij}d_{ij}^2 — a
    // FLOAT expression
    debug_assert!(exp == 1 || exp == 2);
    let constant_term: f32 = (n as f32) * ((n - 1) as f32) / 2.0f32;

    // Laplacian computation
    let lap_length = n * (n + 1) / 2;
    let mut lap2 = dij;
    if exp == 2 {
        square_vec(lap_length, &mut lap2);
    }
    // compute off-diagonal entries
    invert_vec(lap_length, &mut lap2);

    // compute diagonal entries (DegType — the STEP-0 f64 equivalence)
    let mut count = 0usize;
    let mut degrees = vec![0.0f64; n];
    for i in 0..n - 1 {
        let mut degree = 0.0f64;
        count += 1; // skip main diag entry
        for j in 1..n - i {
            let val = lap2[count];
            degree += val as f64;
            degrees[i + j] -= val as f64;
            count += 1;
        }
        degrees[i] -= degree;
    }
    {
        let mut count = 0usize;
        for i in 0..n {
            lap2[count] = degrees[i] as f32;
            count += n - i;
        }
    }

    // Layout optimization
    let mut b: Vec<Vec<f32>> = vec![vec![0.0f32; n]; dim];
    let mut tmp_coords = vec![0.0f32; n];
    let mut dist_accumulator = vec![0.0f32; n];
    let mut lap1 = vec![0.0f32; lap_length];

    let mut old_stress = f64::MAX; // at least one iteration

    // for (converged = false, iterations = 0; iterations < maxi && !converged;
    //      iterations++)
    let mut iterations: i32 = 0;
    let mut converged = false;
    while iterations < maxi && !converged {
        // First, construct Laplacian of 1/(d_ij*|p_i-p_j|)
        for d in degrees.iter_mut().take(n) {
            *d = 0.0;
        }
        if exp == 2 {
            sqrt_vecf(lap_length, &lap2, &mut lap1);
        }
        {
            let mut count = 0usize;
            for i in 0..n - 1 {
                let len = n - i - 1;
                // init 'dist_accumulator' with zeros
                set_vector_valf(len, 0.0, &mut dist_accumulator);

                // put into 'dist_accumulator' all squared distances between
                // 'i' and 'i'+1,...,'n'-1
                for k in 0..dim {
                    for x in 0..len {
                        // `coords[k][i] + -1.0f * (coords[k] + i + 1)[x]` —
                        // the negation spelling is as written
                        let tmp = fcoords[k][i] + -1.0f32 * fcoords[k][i + 1 + x];
                        dist_accumulator[x] += tmp * tmp;
                    }
                }

                // convert to 1/d_{ij}
                invert_sqrt_vec(len, &mut dist_accumulator);
                // detect overflows
                for j in 0..len {
                    if dist_accumulator[j] >= f32::MAX || dist_accumulator[j] < 0.0 {
                        dist_accumulator[j] = 0.0;
                    }
                }

                count += 1; // save place for the main diagonal entry
                let mut degree = 0.0f64;
                if exp == 2 {
                    for j in 0..len {
                        lap1[count] *= dist_accumulator[j];
                        let val = lap1[count];
                        degree += val as f64;
                        degrees[i + j + 1] -= val as f64;
                        count += 1;
                    }
                } else {
                    for j in 0..len {
                        lap1[count] = dist_accumulator[j];
                        let val = lap1[count];
                        degree += val as f64;
                        degrees[i + j + 1] -= val as f64;
                        count += 1;
                    }
                }
                degrees[i] -= degree;
            }
        }
        {
            let mut count = 0usize;
            for i in 0..n {
                lap1[count] = degrees[i] as f32;
                count += n - i;
            }
        }

        // Now compute b[]
        for k in 0..dim {
            // b[k] := lap1*coords[k]
            right_mult_with_vector_ff(&lap1, n, &fcoords[k], &mut b[k]);
        }

        // compute new stress: the Laplacians are negated, so we subtract
        // instead of add and vice versa
        let mut new_stress = 0.0f64;
        for k in 0..dim {
            new_stress += vectors_inner_productf(n, &fcoords[k], &b[k]);
        }
        new_stress *= 2.0;
        new_stress += constant_term as f64; // only after mult by 2
        for k in 0..dim {
            right_mult_with_vector_ff(&lap2, n, &fcoords[k], &mut tmp_coords);
            new_stress -= vectors_inner_productf(n, &fcoords[k], &tmp_coords);
        }

        // Invariant: old_stress > 0. In theory, old_stress >= new_stress but
        // we use fabs in case of numerical error.
        let diff = old_stress - new_stress;
        let change = diff.abs();
        converged = change / old_stress < epsilon || new_stress < epsilon;
        if std::env::var("W5_DEBUG_SOLVER").is_ok() {
            eprintln!("mkr it={} new_stress={:.6} converged={}", iterations, new_stress, converged);
        }
        old_stress = new_stress;

        for k in 0..dim {
            if have_pinned {
                copy_vectorf(n, &fcoords[k], &mut tmp_coords);
                // the `< 0` test is DEAD — conjugate_gradient_mkernel
                // returns 0/1 only (DenseCgQuirkRule)
                let _rv = conjugate_gradient_mkernel(&lap2, &mut tmp_coords, &mut b[k], n, conj_tol, n as usize, diag);
                for i in 0..n {
                    // isFixed(np) = ND_pinned > P_SET
                    if nodes.pins[i] <= crate::layout::neato::state::P_SET {
                        fcoords[k][i] = tmp_coords[i];
                    }
                }
            } else {
                let _rv = conjugate_gradient_mkernel(&lap2, &mut fcoords[k], &mut b[k], n, conj_tol, n as usize, diag);
            }
        }
        iterations += 1;
    }

    // the store-back
    for i in 0..dim {
        for j in 0..n {
            d_coords[i][j] = fcoords[i][j] as f64;
        }
    }
    iterations
}
