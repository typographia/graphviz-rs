//! `lib/neatogen/stress.c` — the MODE_MAJOR solver: the dense
use crate::common::rng::{GlibcRand, Lcg48};
use crate::layout::Diagnostics;
use crate::layout::neato::embed::embed_graph;
use crate::layout::neato::kkdist::{bfs, dijkstra_f, ngdijkstra};
use crate::layout::neato::kkutils::{
    common_neighbors, compute_new_weights, distance_kd, empty_neighbors_vec,
    fill_neighbors_vec_unweighted, restore_old_weights,
};
use crate::layout::neato::lu::matinv;
use crate::layout::neato::matrix::{
    conjugate_gradient_f, conjugate_gradient_mkernel, copy_vectorf, invert_sqrt_vec, invert_vec,
    mult_dense_mat, mult_sparse_dense_mat_transpose, orthog1, right_mult_with_vector_d,
    right_mult_with_vector_ff, right_mult_with_vector_transpose, set_vector_valf, sqrt_vecf,
    square_vec, vectors_inner_productf,
};
use crate::layout::neato::state::VtxData;
pub const TOLERANCE_CG: f64 = 1e-3;
pub const NUM_PIVOTS_STRESS: usize = 40;
const STRESS_PCA_DIM: usize = 50;
pub const OPT_SMART_INIT: i32 = 0x4;
pub const OPT_EXP_FLAG: i32 = 0x3;
pub struct NodeView<'a> {
    pub pins: &'a [u8],
    pub pos: &'a [Vec<f64>],
}
#[allow(
    dead_code,
    reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs"
)]
fn compute_stressf(coords: &[Vec<f32>], lap: &[f32], dim: usize, n: usize, exp: i32) -> f64 {
    let mut sum = 0.0f64;
    let mut count = 0usize;
    for i in 0..n - 1 {
        count += 1;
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
struct DistRow {
    edges: Vec<i32>,
    edist: Vec<i32>,
}
fn compute_stress1(
    coords: &[Vec<f64>],
    distances: &[DistRow],
    dim: usize,
    n: usize,
    exp: i32,
) -> f64 {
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
pub fn init_layout(
    n: usize,
    dim: usize,
    coords: &mut [Vec<f64>],
    nodes: &NodeView,
    rng48: &mut Lcg48,
) -> bool {
    let mut pinned = false;
    let mut xp = 0usize;
    for i in 0..n {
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
pub fn circuit_model(graph: &[VtxData], n_g: usize) -> Option<Vec<f32>> {
    let mut dij = vec![0.0f32; n_g * (n_g + 1) / 2];
    let mut gm = vec![vec![0.0f64; n_g]; n_g];
    let mut gm_inv = vec![vec![0.0f64; n_g]; n_g];
    if graph[0].ewgts.is_some() {
        for i in 0..n_g {
            let row = &graph[i];
            let ewgts = row.ewgts.as_ref().expect("row ewgts");
            for e in 1..row.edges.len() {
                let j = row.edges[e] as usize;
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
                gm[i][j] = -1.0;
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
    let subspace_dim = STRESS_PCA_DIM.min(n);
    let mut subspace = vec![vec![0.0f64; n]; subspace_dim];
    let num_centers_local = n.min((2 * subspace_dim).max(50));
    let mut full_coords = embed_graph(graph, n, num_centers_local, reweight_graph, rng);
    crate::layout::neato::embed::center_coordinate(&mut full_coords, n, num_centers_local);
    crate::layout::neato::embed::pca_alloc(
        &full_coords,
        num_centers_local,
        n,
        &mut subspace,
        subspace_dim,
        rng,
    );
    let mut center_index = vec![-1i32; n];
    let old_weights = if reweight_graph {
        Some(if graph[0].ewgts.is_some() {
            graph
                .iter()
                .take(n)
                .map(|r| r.ewgts.clone().expect("row ewgts"))
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        })
    } else {
        None
    };
    if reweight_graph {
        compute_new_weights(graph, n);
    }
    let mut dij: Vec<Vec<i32>> = Vec::new();
    let mut inv_center_index: Vec<usize> = Vec::new();
    if num_centers != 0 {
        inv_center_index = vec![0usize; num_centers];
        dij = vec![vec![0i32; n]; num_centers];
        let mut node = (rng.rand() % n as i32) as usize;
        center_index[node] = 0;
        inv_center_index[0] = node;
        if reweight_graph {
            ngdijkstra(node, graph, n, &mut dij[0]);
        } else {
            bfs(node, graph, n, &mut dij[0]);
        }
        let mut max_dist = 0i32;
        let mut dist = vec![0i32; n];
        for i in 0..n {
            dist[i] = dij[0][i];
            if dist[i] > max_dist {
                node = i;
                max_dist = dist[i];
            }
        }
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
    let mut distances: Vec<DistRow> = Vec::with_capacity(n);
    for i in 0..n {
        if center_index[i] >= 0 {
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
        let mut edges = Vec::with_capacity(num_centers);
        let mut edist = Vec::with_capacity(num_centers);
        for (index, &pivot) in inv_center_index.iter().enumerate() {
            edges.push(pivot as i32);
            edist.push(dij[index][i]);
        }
        distances.push(DistRow { edges, edist });
    }
    let mut lap: Vec<VtxData> = Vec::with_capacity(n);
    for i in 0..n {
        let nedges = distances[i].edges.len() + 1;
        let mut edges = vec![0i32; nedges];
        let mut ewgts = vec![0.0f32; nedges];
        let mut degree = 0.0f64;
        if exp == 2 {
            for j in 1..nedges {
                edges[j] = distances[i].edges[j - 1];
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
        lap.push(VtxData {
            edges,
            ewgts: Some(ewgts),
            ..VtxData::default()
        });
    }
    if reweight_graph {
        let old_ref = match &old_weights {
            Some(v) if !v.is_empty() => Some(v.as_slice()),
            _ => None,
        };
        restore_old_weights(graph, n, old_ref);
    }
    let mut directions = vec![vec![0.0f64; subspace_dim]; dim];
    if smart_ini {
        if dim != 2 {
            for k in 0..dim {
                directions[k][k] = 1.0;
            }
        } else {
            directions[0][0] = 1.0;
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
    for k in 0..dim {
        right_mult_with_vector_transpose(
            &subspace,
            n,
            subspace_dim,
            &directions[k],
            &mut coords[k],
        );
    }
    let tmp_mat = mult_sparse_dense_mat_transpose(&lap, &subspace, n, subspace_dim);
    let matrix = mult_dense_mat(&subspace, &tmp_mat, subspace_dim, n, subspace_dim);
    let mut b = vec![0.0f64; n];
    let mut b_restricted = vec![0.0f64; subspace_dim];
    let mut old_stress = compute_stress1(coords, &distances, dim, n, exp);
    let mut iterations = 0usize;
    let mut converged = false;
    let mut aborted = false;
    while iterations < n_iterations && !converged {
        for k in 0..dim {
            for i in 0..n {
                let mut degree = 0.0f64;
                b[i] = 0.0;
                let row = &lap[i];
                let ewgts = row.ewgts.as_ref().expect("lap row");
                for j in 1..row.edges.len() {
                    let node = row.edges[j] as usize;
                    let dist_ij = distance_kd(coords, dim, i, node);
                    if dist_ij > 1e-30 {
                        let prod = -ewgts[j] * distances[i].edist[j - 1] as f32;
                        let l_ij = prod as f64 / dist_ij;
                        degree -= l_ij;
                        b[i] += l_ij * coords[k][node];
                    }
                }
                b[i] += degree * coords[k][i];
            }
            right_mult_with_vector_d(&subspace, subspace_dim, n, &b, &mut b_restricted);
            if conjugate_gradient_f(
                &matrix,
                &mut directions[k],
                &b_restricted,
                subspace_dim,
                TOLERANCE_CG,
                subspace_dim,
                false,
                diag,
            ) != 0
            {
                iterations = usize::MAX;
                aborted = true;
                break;
            }
            right_mult_with_vector_transpose(
                &subspace,
                n,
                subspace_dim,
                &directions[k],
                &mut coords[k],
            );
        }
        if aborted {
            break;
        }
        if iterations % 2 == 0 {
            let new_stress = compute_stress1(coords, &distances, dim, n, exp);
            converged = ((new_stress - old_stress).abs() / (new_stress + 1e-10)) < epsilon;
            old_stress = new_stress;
        }
        iterations += 1;
    }
    if aborted {
        return -1;
    }
    iterations as i32
}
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
pub fn mds_model(graph: &[VtxData], n_g: usize) -> Option<Vec<f32>> {
    let ewgts0 = graph[0].ewgts.as_ref()?;
    let _ = ewgts0;
    let mut dij = compute_weighted_apsp_packed(graph, n_g);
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
            let _ = (dij[i * n_g + j - shift] - ewgts[e]).abs();
            dij[i * n_g + j - shift] = ewgts[e];
        }
    }
    Some(dij)
}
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
pub fn compute_apsp_artificial_weights_packed(graph: &mut [VtxData], n: usize) -> Vec<f32> {
    let saved: Vec<Vec<f32>> = if graph[0].ewgts.is_some() {
        graph
            .iter()
            .take(n)
            .map(|r| r.ewgts.clone().expect("row ewgts"))
            .collect()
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
                weights[j] = ((deg_i + deg_j - 2 * common_neighbors(graph, neighbor, &vtx_vec))
                    as f32)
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
    let conj_tol = TOLERANCE_CG;
    let smart_ini = opts & OPT_SMART_INIT != 0;
    let exp = opts & OPT_EXP_FLAG;
    if maxi < 0 {
        return 0;
    }
    let dij: Option<Vec<f32>> = match model {
        crate::layout::neato::state::MODEL_SUBSET => {
            Some(compute_apsp_artificial_weights_packed(graph, n))
        }
        crate::layout::neato::state::MODEL_CIRCUIT => {
            let d = circuit_model(graph, n);
            if d.is_none() {
                diag.record(
                    crate::layout::DiagLevel::Warn,
                    "graph is disconnected. Hence, the circuit model\n".to_string(),
                );
                diag.record_prev("is undefined. Reverting to the shortest path model.\n");
            }
            d
        }
        crate::layout::neato::state::MODEL_MDS => mds_model(graph, n),
        _ => None,
    };
    let dij = match dij {
        Some(d) => d,
        None => {
            if graph[0].ewgts.is_some() {
                compute_weighted_apsp_packed(graph, n)
            } else {
                compute_apsp_packed(graph, n)
            }
        }
    };
    let have_pinned;
    if smart_ini && n > 1 {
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
            let mut max = 1.0f64;
            for j in 0..n {
                if d_coords[i][j].abs() > max {
                    max = d_coords[i][j].abs();
                }
            }
            for j in 0..n {
                d_coords[i][j] /= max;
            }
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
        return 0;
    }
    let mut fcoords: Vec<Vec<f32>> = vec![vec![0.0f32; n]; dim];
    for i in 0..dim {
        for j in 0..n {
            fcoords[i][j] = d_coords[i][j] as f32;
        }
    }
    debug_assert!(exp == 1 || exp == 2);
    let constant_term: f32 = (n as f32) * ((n - 1) as f32) / 2.0f32;
    let lap_length = n * (n + 1) / 2;
    let mut lap2 = dij;
    if exp == 2 {
        square_vec(lap_length, &mut lap2);
    }
    invert_vec(lap_length, &mut lap2);
    let mut count = 0usize;
    let mut degrees = vec![0.0f64; n];
    for i in 0..n - 1 {
        let mut degree = 0.0f64;
        count += 1;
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
    let mut b: Vec<Vec<f32>> = vec![vec![0.0f32; n]; dim];
    let mut tmp_coords = vec![0.0f32; n];
    let mut dist_accumulator = vec![0.0f32; n];
    let mut lap1 = vec![0.0f32; lap_length];
    let mut old_stress = f64::MAX;
    let mut iterations: i32 = 0;
    let mut converged = false;
    while iterations < maxi && !converged {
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
                set_vector_valf(len, 0.0, &mut dist_accumulator);
                for k in 0..dim {
                    for x in 0..len {
                        let tmp = fcoords[k][i] + -1.0f32 * fcoords[k][i + 1 + x];
                        dist_accumulator[x] += tmp * tmp;
                    }
                }
                invert_sqrt_vec(len, &mut dist_accumulator);
                for j in 0..len {
                    if dist_accumulator[j] >= f32::MAX || dist_accumulator[j] < 0.0 {
                        dist_accumulator[j] = 0.0;
                    }
                }
                count += 1;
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
        for k in 0..dim {
            right_mult_with_vector_ff(&lap1, n, &fcoords[k], &mut b[k]);
        }
        let mut new_stress = 0.0f64;
        for k in 0..dim {
            new_stress += vectors_inner_productf(n, &fcoords[k], &b[k]);
        }
        new_stress *= 2.0;
        new_stress += constant_term as f64;
        for k in 0..dim {
            right_mult_with_vector_ff(&lap2, n, &fcoords[k], &mut tmp_coords);
            new_stress -= vectors_inner_productf(n, &fcoords[k], &tmp_coords);
        }
        let diff = old_stress - new_stress;
        let change = diff.abs();
        converged = change / old_stress < epsilon || new_stress < epsilon;
        old_stress = new_stress;
        for k in 0..dim {
            if have_pinned {
                copy_vectorf(n, &fcoords[k], &mut tmp_coords);
                let _rv = conjugate_gradient_mkernel(
                    &lap2,
                    &mut tmp_coords,
                    &mut b[k],
                    n,
                    conj_tol,
                    n as usize,
                    diag,
                );
                for i in 0..n {
                    if nodes.pins[i] <= crate::layout::neato::state::P_SET {
                        fcoords[k][i] = tmp_coords[i];
                    }
                }
            } else {
                let _rv = conjugate_gradient_mkernel(
                    &lap2,
                    &mut fcoords[k],
                    &mut b[k],
                    n,
                    conj_tol,
                    n as usize,
                    diag,
                );
            }
        }
        iterations += 1;
    }
    for i in 0..dim {
        for j in 0..n {
            d_coords[i][j] = fcoords[i][j] as f64;
        }
    }
    iterations
}
