//! PivotMDS layout: a stress-MDS embedding driven by landmark distances.
//!
//! For a component with `n` nodes, `k = min(pivots, n)` landmarks are chosen
//! by deterministic farthest-point sampling from the first node.  Unweighted
//! BFS gives the distance matrix to the landmarks (unreachable nodes receive
//! `n + 1` so disconnected input still yields finite coordinates).  The
//! squared landmark distance matrix is double-centred with row/column counts
//! (`C / (r * c)`, the PivotMDS normalization) and diagonalised by cyclic
//! Jacobi rotations; the top two eigenvectors form the 2-D landmark basis.
//! Every node is then embedded by the linear least-squares fit of its squared
//! landmark distances to that basis (with deterministic tiny regularization),
//! and scaled into neato inches.
//!
//! Inputs other than the node list are ignored: no RNG, timestamps or threads.
//! Disconnected components are split and packed by the neato scaffold; within
//! a component the result depends only on the graph structure and options.
use crate::cgraph::model::Graph;
use crate::layout::LayoutFailure;
use crate::layout::neato::engine::late_int_graph;
use crate::layout::neato::state::Scope;
use std::collections::HashMap;

fn fail(reason: &str) -> LayoutFailure {
    LayoutFailure::Aborted {
        message: format!("pivot-mds layout: {reason}").into(),
        anchor: "layout/pivot-mds",
    }
}

fn bfs_distances(adj: &[Vec<usize>], start: usize) -> Vec<usize> {
    let n = adj.len();
    let mut dist = vec![usize::MAX; n];
    let mut queue = Vec::with_capacity(n);
    dist[start] = 0;
    queue.push(start);
    let mut head = 0usize;
    while head < queue.len() {
        let v = queue[head];
        head += 1;
        for &w in &adj[v] {
            if dist[w] == usize::MAX {
                dist[w] = dist[v] + 1;
                queue.push(w);
            }
        }
    }
    dist
}

/// Cyclic Jacobi diagonalization of a real symmetric matrix.
/// Returns eigenvalues (diagonal) and eigenvectors as columns in `v`.
fn jacobi_eigen(mut a: Vec<Vec<f64>>, max_sweeps: usize) -> (Vec<f64>, Vec<Vec<f64>>) {
    let n = a.len();
    let mut v = vec![vec![0.0; n]; n];
    for (i, row) in v.iter_mut().enumerate() {
        row[i] = 1.0;
    }
    if n <= 1 {
        let eig = (0..n).map(|i| a[i][i]).collect();
        return (eig, v);
    }
    for _ in 0..max_sweeps {
        let mut off = 0.0;
        for p in 0..n {
            for q in (p + 1)..n {
                off += a[p][q] * a[p][q];
            }
        }
        if off < 1e-24 {
            break;
        }
        for p in 0..n {
            for q in (p + 1)..n {
                let apq = a[p][q];
                if apq.abs() < 1e-18 {
                    continue;
                }
                let theta = (a[q][q] - a[p][p]) / (2.0 * apq);
                let t = if theta >= 0.0 {
                    1.0 / (theta + (theta * theta + 1.0).sqrt())
                } else {
                    -1.0 / (-theta + (theta * theta + 1.0).sqrt())
                };
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                // Rotate rows/columns p and q: A' = J^T A J.
                for k in 0..n {
                    if k == p || k == q {
                        continue;
                    }
                    let akp = a[k][p];
                    let akq = a[k][q];
                    let np = c * akp - s * akq;
                    let nq = s * akp + c * akq;
                    a[k][p] = np;
                    a[p][k] = np;
                    a[k][q] = nq;
                    a[q][k] = nq;
                }
                let app = a[p][p];
                let aqq = a[q][q];
                let apq = a[p][q];
                a[p][p] = c * c * app - 2.0 * c * s * apq + s * s * aqq;
                a[q][q] = s * s * app + 2.0 * c * s * apq + c * c * aqq;
                a[p][q] = 0.0;
                a[q][p] = 0.0;
                for row in v.iter_mut() {
                    let vkp = row[p];
                    let vkq = row[q];
                    row[p] = c * vkp - s * vkq;
                    row[q] = s * vkp + c * vkq;
                }
            }
        }
    }
    let eig = (0..n).map(|i| a[i][i]).collect();
    (eig, v)
}

/// Solve the 2x2 normal equations `(a00 a01; a01 a11) x = (b0; b1)`.
fn solve_2x2(a00: f64, a01: f64, a11: f64, b0: f64, b1: f64) -> Option<(f64, f64)> {
    let reg = 1e-12 * (a00.abs() + a11.abs()).max(1.0);
    let m00 = a00 + reg;
    let m11 = a11 + reg;
    let det = m00 * m11 - a01 * a01;
    if !det.is_finite() || det.abs() < 1e-18 {
        return None;
    }
    Some(((b0 * m11 - b1 * a01) / det, (m00 * b1 - a01 * b0) / det))
}

pub(crate) fn pivot_mds_solve(
    g: &Graph,
    _scope: &Scope,
    nlist: &[usize],
    pos_by_id: &mut [Vec<f64>],
) -> Result<(), LayoutFailure> {
    let n = nlist.len();
    if n == 0 {
        return Ok(());
    }
    if n == 1 {
        pos_by_id[0][0] = 0.0;
        pos_by_id[0][1] = 0.0;
        return Ok(());
    }
    let pivots = late_int_graph(g, "pivots", 20, 2).max(2) as usize;
    let sweeps = late_int_graph(g, "iterations", 100, 1).max(1) as usize;
    let k_opt = pivots.min(n);

    let mut index: HashMap<usize, usize> = HashMap::with_capacity(n);
    for (i, &id) in nlist.iter().enumerate() {
        index.insert(id, i);
    }
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    for e in &g.edges {
        if let (Some(&a), Some(&b)) = (index.get(&e.tail), index.get(&e.head))
            && a != b
        {
            adj[a].push(b);
            adj[b].push(a);
        }
    }
    for list in adj.iter_mut() {
        list.sort_unstable();
        list.dedup();
    }

    // Farthest-point landmark selection from node 0.
    let mut landmarks: Vec<usize> = Vec::with_capacity(k_opt);
    landmarks.push(0);
    let mut min_d = bfs_distances(&adj, 0);
    let mut pivot_dists: Vec<Vec<usize>> = Vec::with_capacity(k_opt);
    pivot_dists.push(min_d.clone());
    while landmarks.len() < k_opt {
        let mut best = 0usize;
        let mut best_key = usize::MIN;
        for i in 0..n {
            let key = if min_d[i] == usize::MAX {
                n + 1
            } else {
                min_d[i]
            };
            if key > best_key {
                best_key = key;
                best = i;
            }
        }
        landmarks.push(best);
        let d = bfs_distances(&adj, best);
        for i in 0..n {
            if d[i] != usize::MAX && d[i] < min_d[i] {
                min_d[i] = d[i];
            }
        }
        pivot_dists.push(d);
    }
    let k = landmarks.len();
    if k < 2 {
        return Err(fail("at least two landmarks are required"));
    }
    let far = (n + 1) as f64;
    let dist_to = |p: usize, node: usize| -> f64 {
        let d = pivot_dists[p][node];
        if d == usize::MAX { far } else { d as f64 }
    };

    // Squared pivot distance submatrix and its double-centred Gram matrix
    // C = -1/2 J D^2 J (normalization by the row/column counts r*c).
    let r_count = k as f64;
    let c_count = k as f64;
    let mut d2 = vec![vec![0.0; k]; k];
    let mut total = 0.0;
    let mut row_sums = vec![0.0; k];
    let mut col_sums = vec![0.0; k];
    for p in 0..k {
        for q in 0..k {
            let d = dist_to(p, landmarks[q]);
            let sq = d * d;
            d2[p][q] = sq;
            total += sq;
            row_sums[p] += sq;
            col_sums[q] += sq;
        }
    }
    let mut c = vec![vec![0.0; k]; k];
    for p in 0..k {
        for q in 0..k {
            c[p][q] = -0.5
                * (d2[p][q] - row_sums[p] / c_count - col_sums[q] / r_count
                    + total / (r_count * c_count));
        }
    }
    let (eig, vecs) = jacobi_eigen(c, sweeps);
    let mut order: Vec<usize> = (0..k).collect();
    order.sort_by(|&a, &b| {
        eig[b]
            .partial_cmp(&eig[a])
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.cmp(&b))
    });
    let l0 = eig[order[0]].max(0.0);
    let l1 = if k > 1 { eig[order[1]].max(0.0) } else { 0.0 };
    if l0 <= 1e-12 {
        // Degenerate graph (e.g. isolated or all distances equal): a fixed
        // phyllotaxis spiral keeps the layout deterministic and finite.
        let golden = std::f64::consts::PI * (3.0 - 5.0_f64.sqrt());
        for i in 0..n {
            let angle = i as f64 * golden;
            let radius = (i as f64 + 1.0).sqrt() * 0.5;
            pos_by_id[i][0] = radius * angle.cos();
            pos_by_id[i][1] = radius * angle.sin();
        }
        return Ok(());
    }
    let mut basis = vec![[0.0f64; 2]; k];
    let s0 = l0.sqrt();
    let s1 = l1.sqrt();
    for p in 0..k {
        let mut x = vecs[p][order[0]] * s0;
        let mut y = if s1 > 1e-9 {
            vecs[p][order[1]] * s1
        } else {
            0.0
        };
        if s1 <= 1e-9 {
            // Rank-1 embedding: add a deterministic tiny second axis so the
            // least-squares system stays well conditioned.
            y = 1e-3 * x + 1e-3 * (p as f64 - (k as f64 - 1.0) * 0.5);
        }
        if !x.is_finite() {
            x = 0.0;
        }
        if !y.is_finite() {
            y = 0.0;
        }
        basis[p] = [x, y];
    }
    let ref_idx = 0usize;
    let rx = basis[ref_idx][0];
    let ry = basis[ref_idx][1];
    let rn = rx * rx + ry * ry;
    let ref_dist = |i: usize| -> f64 {
        let d = dist_to(ref_idx, nlist[i]);
        d * d
    };
    for i in 0..n {
        let dref2 = ref_dist(i);
        let mut a00 = 0.0;
        let mut a01 = 0.0;
        let mut a11 = 0.0;
        let mut b0 = 0.0;
        let mut b1 = 0.0;
        for p in 0..k {
            let ax = 2.0 * (basis[p][0] - rx);
            let ay = 2.0 * (basis[p][1] - ry);
            let pn = basis[p][0] * basis[p][0] + basis[p][1] * basis[p][1];
            let dp = dist_to(p, nlist[i]);
            let rhs = dref2 - dp * dp + pn - rn;
            a00 += ax * ax;
            a01 += ax * ay;
            a11 += ay * ay;
            b0 += ax * rhs;
            b1 += ay * rhs;
        }
        let (mut x, mut y) = solve_2x2(a00, a01, a11, b0, b1).unwrap_or((0.0, 0.0));
        if !x.is_finite() || !y.is_finite() {
            x = 0.0;
            y = 0.0;
        }
        pos_by_id[i][0] = x;
        pos_by_id[i][1] = y;
    }
    Ok(())
}
