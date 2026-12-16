//! `lib/edgepaint/furtherest_point.c` — quadtree farthest-point sampling.
use crate::layout::sfdp::quadtree::QuadTree;
fn dist2(dim: usize, x: &[f64], y: &[f64]) -> f64 {
    let mut d = 0.0;
    for k in 0..dim {
        let t = x[k] - y[k];
        d += t * t;
    }
    d.sqrt()
}
pub(crate) fn distance_to_group(
    k: usize,
    dim: usize,
    wgt: Option<&[f64]>,
    pts: &[f64],
    center: &[f64],
) -> f64 {
    if k == 0 {
        return -1.0;
    }
    let mut dist_min = 0.0;
    match wgt {
        None => {
            for i in 0..k {
                let d = dist2(dim, &pts[i * dim..i * dim + dim], center);
                if i == 0 {
                    dist_min = d;
                } else if d < dist_min {
                    dist_min = d;
                }
            }
        }
        Some(w) => {
            for i in 0..k {
                let d = dist2(dim, &pts[i * dim..i * dim + dim], center);
                let v = w[i] * d;
                if i == 0 {
                    dist_min = v;
                } else if v < dist_min {
                    dist_min = v;
                }
            }
        }
    }
    dist_min
}
fn quadrant_center(dim: usize, center: &[f64], width: f64, mut i: i32) -> Vec<f64> {
    let mut c = center.to_vec();
    for slot in c.iter_mut().take(dim) {
        if i % 2 == 0 {
            *slot -= width;
        } else {
            *slot += width;
        }
        i = (i - i % 2) / 2;
    }
    c
}
struct FNode {
    center: Vec<f64>,
    width: f64,
    total_weight: f64,
}
/// Farthest point from a point group in the box `(center, width)`.
pub(crate) fn furtherest_point(
    k: usize,
    dim: usize,
    wgt: Option<&[f64]>,
    pts: &[f64],
    center: &[f64],
    width: f64,
    max_level: i32,
    dist_max: &mut f64,
    argmax: &mut [f64],
) {
    let wmax = match wgt {
        Some(w) => {
            let mut m = 0.0f64;
            for &v in w.iter().take(k) {
                if v > m {
                    m = v;
                }
            }
            m
        }
        None => 1.0,
    };
    let root = FNode {
        center: center.to_vec(),
        width,
        total_weight: distance_to_group(k, dim, wgt, pts, center),
    };
    *dist_max = root.total_weight;
    argmax.copy_from_slice(center);
    let mut arena: Vec<FNode> = vec![root];
    let mut candidates: Vec<usize> = vec![0];
    let mut candidates2: Vec<usize> = Vec::new();
    let sqrt_dim = (dim as f64).sqrt();
    let mut level = 0i32;
    while level < max_level {
        level += 1;
        candidates2.clear();
        for &idx in &candidates {
            let distance = arena[idx].total_weight;
            let qwidth = arena[idx].width;
            let qcenter = arena[idx].center.clone();
            if distance + wmax * sqrt_dim * qwidth < *dist_max {
                continue;
            }
            let child_width = qwidth / 2.0;
            let nchild = 1usize << dim;
            for ii in 0..nchild {
                let child_center = quadrant_center(dim, &qcenter, child_width, ii as i32);
                let child_distance = distance_to_group(k, dim, wgt, pts, &child_center);
                let cidx = arena.len();
                arena.push(FNode {
                    center: child_center.clone(),
                    width: child_width,
                    total_weight: child_distance,
                });
                let mut pruned = false;
                if child_distance > *dist_max {
                    *dist_max = child_distance;
                    argmax.copy_from_slice(&child_center);
                } else if child_distance + wmax * sqrt_dim * child_width < *dist_max {
                    pruned = true;
                }
                if !pruned {
                    candidates2.push(cidx);
                }
            }
        }
        std::mem::swap(&mut candidates, &mut candidates2);
    }
}
/// Farthest feasible point from `qt` relative to a point group.
pub(crate) fn furtherest_point_in_list(
    k: usize,
    dim: usize,
    wgt: Option<&[f64]>,
    pts: &[f64],
    qt: &mut QuadTree,
    max_level: i32,
    dist_max: &mut f64,
    argmax: &mut [f64],
) {
    let wmax = match wgt {
        Some(w) => {
            let mut m = 0.0f64;
            for &v in w.iter().take(k) {
                if v > m {
                    m = v;
                }
            }
            m
        }
        None => 1.0,
    };
    let average = match qt.nodes[0].average.clone() {
        Some(v) => v,
        None => return,
    };
    let d = distance_to_group(k, dim, wgt, pts, &average);
    qt.nodes[0].total_weight = d;
    *dist_max = d;
    argmax.copy_from_slice(&average);
    let mut candidates: Vec<usize> = vec![0];
    let mut candidates2: Vec<usize> = Vec::new();
    let sqrt_dim = (dim as f64).sqrt();
    let mut level = 0i32;
    while level < max_level {
        level += 1;
        candidates2.clear();
        for &idx in &candidates {
            let (q_n, q_width, q_has_child, q_total, q_average_opt) = {
                let q = &qt.nodes[idx];
                (q.n, q.width, q.has_child, q.total_weight, q.average.clone())
            };
            let _ = q_average_opt;
            let distance = q_total;
            if q_n == 1 || distance + wmax * 2.0 * sqrt_dim * q_width < *dist_max {
                continue;
            }
            if !q_has_child {
                continue;
            }
            let qts_len = 1usize << dim;
            let qts: Vec<i32> = qt.nodes[idx].qts[..qts_len].to_vec();
            for &child in &qts {
                if child < 0 {
                    continue;
                }
                let cidx = child as usize;
                let Some(child_avg) = qt.nodes[cidx].average.clone() else {
                    continue;
                };
                let child_distance = distance_to_group(k, dim, wgt, pts, &child_avg);
                qt.nodes[cidx].total_weight = child_distance;
                let mut pruned = false;
                if child_distance > *dist_max {
                    *dist_max = child_distance;
                    argmax.copy_from_slice(&child_avg);
                } else if child_distance + wmax * sqrt_dim * q_width < *dist_max {
                    pruned = true;
                }
                if !pruned {
                    candidates2.push(cidx);
                }
            }
        }
        std::mem::swap(&mut candidates, &mut candidates2);
    }
}
