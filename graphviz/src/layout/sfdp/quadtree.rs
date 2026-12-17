#![cfg_attr(not(feature = "tool-gvmap"), allow(dead_code))]
//! `lib/sparse/QuadTree.c` — the Barnes-Hutt tree the sfdp solvers consume
use super::sparse::{distance_cropped, point_distance};
const MACHINEACC: f64 = 1.0e-16;
#[derive(Clone, Debug)]
pub(crate) struct NodeData {
    pub node_weight: f64,
    pub coord: Vec<f64>,
    pub id: i32,
}
pub(crate) struct Qt {
    pub n: i32,
    pub total_weight: f64,
    pub dim: usize,
    pub center: Vec<f64>,
    pub width: f64,
    pub average: Option<Vec<f64>>,
    pub qts: Vec<i32>,
    pub has_child: bool,
    pub l: Vec<NodeData>,
    pub max_level: i32,
}
pub(crate) struct QuadTree {
    pub nodes: Vec<Qt>,
    free: Vec<Qt>,
    nd_pool: Vec<NodeData>,
}
fn qt_new(
    nodes: &mut Vec<Qt>,
    free: &mut Vec<Qt>,
    dim: usize,
    center: &[f64],
    width: f64,
    max_level: i32,
) -> i32 {
    debug_assert!(width > 0.0);
    let mut q = match free.pop() {
        Some(mut q) => {
            q.reset(dim, width, max_level);
            q
        }
        None => Qt {
            n: 0,
            total_weight: 0.0,
            dim,
            center: center.to_vec(),
            width,
            average: None,
            qts: vec![-1; 1 << dim],
            has_child: false,
            l: Vec::new(),
            max_level,
        },
    };
    if q.center.len() == center.len() {
        q.center.copy_from_slice(center);
    } else {
        q.center = center.to_vec();
    }
    nodes.push(q);
    (nodes.len() - 1) as i32
}
impl Qt {
    fn reset(&mut self, dim: usize, width: f64, max_level: i32) {
        self.n = 0;
        self.total_weight = 0.0;
        self.dim = dim;
        self.width = width;
        if self.average.is_none() {
            self.average = Some(vec![0.0; dim]);
        }
        if self.qts.len() == 1 << dim {
            self.qts.fill(-1);
        } else {
            self.qts.clear();
            self.qts.resize(1 << dim, -1);
        }
        self.has_child = false;
        self.l.clear();
        self.max_level = max_level;
    }
}
fn qt_new_in_quadrant(
    nodes: &mut Vec<Qt>,
    free: &mut Vec<Qt>,
    dim: usize,
    parent_center: &[f64],
    width: f64,
    max_level: i32,
    mut i: i32,
) -> i32 {
    let idx = qt_new(nodes, free, dim, parent_center, width, max_level);
    {
        let c = &mut nodes[idx as usize].center;
        for k in 0..dim {
            if i % 2 == 0 {
                c[k] -= width;
            } else {
                c[k] += width;
            }
            i = (i - i % 2) / 2;
        }
    }
    idx
}
fn push_pooled(
    l: &mut Vec<NodeData>,
    pool: &mut Vec<NodeData>,
    weight: f64,
    coord: &[f64],
    id: i32,
) {
    let mut nd = match pool.pop() {
        Some(mut nd) => {
            nd.node_weight = weight;
            nd.id = id;
            if nd.coord.len() == coord.len() {
                nd.coord.copy_from_slice(coord);
            } else {
                nd.coord = coord.to_vec();
            }
            nd
        }
        None => NodeData {
            node_weight: weight,
            coord: coord.to_vec(),
            id,
        },
    };
    nd.node_weight = weight;
    nd.id = id;
    l.push(nd);
}
fn insert_pooled(
    l: &mut Vec<NodeData>,
    pool: &mut Vec<NodeData>,
    weight: f64,
    coord: &[f64],
    id: i32,
) {
    let nd = match pool.pop() {
        Some(mut nd) => {
            nd.node_weight = weight;
            nd.id = id;
            if nd.coord.len() == coord.len() {
                nd.coord.copy_from_slice(coord);
            } else {
                nd.coord = coord.to_vec();
            }
            nd
        }
        None => NodeData {
            node_weight: weight,
            coord: coord.to_vec(),
            id,
        },
    };
    l.insert(0, nd);
}
fn clear_pooled(l: &mut Vec<NodeData>, pool: &mut Vec<NodeData>) {
    pool.append(l);
}
fn get_quadrant(dim: usize, center: &[f64], coord: &[f64]) -> i32 {
    let mut d = 0i32;
    for i in (0..dim).rev() {
        if coord[i] - center[i] < 0.0 {
            d *= 2;
        } else {
            d = 2 * d + 1;
        }
    }
    d
}
impl QuadTree {
    pub(crate) fn new_from_point_list(dim: usize, coord: &[f64], max_level: i32) -> QuadTree {
        let n = coord.len() / dim;
        let mut nodes: Vec<Qt> = Vec::new();
        let mut xmin = coord[..dim].to_vec();
        let mut xmax = coord[..dim].to_vec();
        for i in 1..n {
            for k in 0..dim {
                xmin[k] = xmin[k].min(coord[i * dim + k]);
                xmax[k] = xmax[k].max(coord[i * dim + k]);
            }
        }
        let mut width = xmax[0] - xmin[0];
        for k in 0..dim {
            width = width.max(xmax[k] - xmin[k]);
        }
        width = width.max(0.00001);
        width *= 0.52;
        let mut center = vec![0.0; dim];
        for k in 0..dim {
            center[k] = (xmin[k] + xmax[k]) * 0.5;
        }
        let mut free: Vec<Qt> = Vec::new();
        let root = qt_new(&mut nodes, &mut free, dim, &center, width, max_level);
        let mut tree = QuadTree {
            nodes,
            free,
            nd_pool: Vec::new(),
        };
        let mut scratch: Vec<f64> = Vec::new();
        for i in 0..n {
            tree.add(
                &coord[i * dim..(i + 1) * dim],
                1.0,
                i as i32,
                root,
                &mut scratch,
            );
        }
        tree
    }
    pub(crate) fn rebuild(&mut self, dim: usize, coord: &[f64], max_level: i32) {
        let n = coord.len() / dim;
        let mut xmin = coord[..dim].to_vec();
        let mut xmax = coord[..dim].to_vec();
        for i in 1..n {
            for k in 0..dim {
                xmin[k] = xmin[k].min(coord[i * dim + k]);
                xmax[k] = xmax[k].max(coord[i * dim + k]);
            }
        }
        let mut width = xmax[0] - xmin[0];
        for k in 0..dim {
            width = width.max(xmax[k] - xmin[k]);
        }
        width = width.max(0.00001);
        width *= 0.52;
        let mut center = vec![0.0; dim];
        for k in 0..dim {
            center[k] = (xmin[k] + xmax[k]) * 0.5;
        }
        self.free.append(&mut self.nodes);
        let root = qt_new(
            &mut self.nodes,
            &mut self.free,
            dim,
            &center,
            width,
            max_level,
        );
        let mut scratch: Vec<f64> = Vec::new();
        for i in 0..n {
            self.add(
                &coord[i * dim..(i + 1) * dim],
                1.0,
                i as i32,
                root,
                &mut scratch,
            );
        }
    }
    fn add(&mut self, coord: &[f64], weight: f64, id: i32, root: i32, scratch: &mut Vec<f64>) {
        self.add_internal(coord, weight, id, root, 0, scratch);
    }
    fn add_internal(
        &mut self,
        coord: &[f64],
        weight: f64,
        id: i32,
        qi: i32,
        level: i32,
        scratch: &mut Vec<f64>,
    ) {
        let dim = self.nodes[qi as usize].dim;
        let max_level = self.nodes[qi as usize].max_level;
        if self.nodes[qi as usize].n == 0 {
            let q = &mut self.nodes[qi as usize];
            q.n = 1;
            q.total_weight = weight;
            let mut reused = false;
            if let Some(avg) = q.average.as_mut() {
                if avg.len() == dim {
                    avg.copy_from_slice(coord);
                    reused = true;
                }
            }
            if !reused {
                q.average = Some(coord.to_vec());
            }
            debug_assert!(q.l.is_empty());
            push_pooled(&mut q.l, &mut self.nd_pool, weight, coord, id);
        } else if level < max_level {
            {
                let q = &mut self.nodes[qi as usize];
                q.total_weight += weight;
                let n = q.n as f64;
                let avg = q.average.as_mut().expect("split cell has an average");
                for i in 0..dim {
                    avg[i] = (avg[i] * n + coord[i]) / (n + 1.0);
                }
            }
            let ii = {
                let q = &self.nodes[qi as usize];
                get_quadrant(dim, &q.center, coord)
            };
            debug_assert!((0..(1 << dim) as i32).contains(&ii));
            if self.nodes[qi as usize].qts[ii as usize] == -1 {
                let (center, width) = {
                    let q = &self.nodes[qi as usize];
                    (q.center.clone(), q.width / 2.0)
                };
                let child = qt_new_in_quadrant(
                    &mut self.nodes,
                    &mut self.free,
                    dim,
                    &center,
                    width,
                    max_level,
                    ii,
                );
                self.nodes[qi as usize].qts[ii as usize] = child;
                self.nodes[qi as usize].has_child = true;
            }
            let child = self.nodes[qi as usize].qts[ii as usize];
            self.add_internal(coord, weight, id, child, level + 1, scratch);
            if let Some(old) = self.nodes[qi as usize].l.first().cloned() {
                debug_assert_eq!(self.nodes[qi as usize].n, 1);
                let ii = get_quadrant(dim, &self.nodes[qi as usize].center, &old.coord);
                debug_assert!((0..(1 << dim) as i32).contains(&ii));
                if self.nodes[qi as usize].qts[ii as usize] == -1 {
                    let (center, width) = {
                        let q = &self.nodes[qi as usize];
                        (q.center.clone(), q.width / 2.0)
                    };
                    let child = qt_new_in_quadrant(
                        &mut self.nodes,
                        &mut self.free,
                        dim,
                        &center,
                        width,
                        max_level,
                        ii,
                    );
                    self.nodes[qi as usize].qts[ii as usize] = child;
                    self.nodes[qi as usize].has_child = true;
                }
                let child = self.nodes[qi as usize].qts[ii as usize];
                self.add_internal(
                    &old.coord,
                    old.node_weight,
                    old.id,
                    child,
                    level + 1,
                    scratch,
                );
                clear_pooled(&mut self.nodes[qi as usize].l, &mut self.nd_pool);
            }
            self.nodes[qi as usize].n += 1;
        } else {
            let q = &mut self.nodes[qi as usize];
            debug_assert!(q.qts.iter().all(|&c| c == -1));
            q.n += 1;
            q.total_weight += weight;
            let n = q.n as f64;
            let avg = q.average.as_mut().expect("bucket cell has an average");
            for i in 0..dim {
                avg[i] = (avg[i] * n + coord[i]) / (n + 1.0);
            }
            debug_assert!(!q.l.is_empty());
            insert_pooled(&mut q.l, &mut self.nd_pool, weight, coord, id);
        }
        let _ = (MACHINEACC, &self.nodes[qi as usize].center);
    }
    pub(crate) fn get_supernodes(
        &self,
        bh: f64,
        pt: &[f64],
        nodeid: i32,
        center: &mut Vec<f64>,
        supernode_wgts: &mut Vec<f64>,
        distances: &mut Vec<f64>,
        counts: &mut f64,
    ) -> usize {
        *counts = 0.0;
        let mut nsuper: usize = 0;
        self.get_supernodes_internal(
            0,
            bh,
            pt,
            nodeid,
            &mut nsuper,
            center,
            supernode_wgts,
            distances,
            counts,
        );
        nsuper
    }
    fn get_supernodes_internal(
        &self,
        qi: i32,
        bh: f64,
        pt: &[f64],
        nodeid: i32,
        nsuper: &mut usize,
        center: &mut Vec<f64>,
        supernode_wgts: &mut Vec<f64>,
        distances: &mut Vec<f64>,
        counts: &mut f64,
    ) {
        *counts += 1.0;
        if qi < 0 {
            return;
        }
        let qt = &self.nodes[qi as usize];
        let dim = qt.dim;
        for l in &qt.l {
            if l.id != nodeid {
                let need = (*nsuper + 1) * dim;
                if center.len() < need {
                    center.resize(need, 0.0);
                }
                if supernode_wgts.len() < *nsuper + 1 {
                    supernode_wgts.resize(*nsuper + 1, 0.0);
                }
                if distances.len() < *nsuper + 1 {
                    distances.resize(*nsuper + 1, 0.0);
                }
                center[*nsuper * dim..*nsuper * dim + dim].copy_from_slice(&l.coord);
                supernode_wgts[*nsuper] = l.node_weight;
                distances[*nsuper] = point_distance(pt, &l.coord, dim);
                *nsuper += 1;
            }
        }
        if qt.has_child {
            let dist = point_distance(&qt.center, pt, dim);
            if qt.width < bh * dist {
                let need = (*nsuper + 1) * dim;
                if center.len() < need {
                    center.resize(need, 0.0);
                }
                if supernode_wgts.len() < *nsuper + 1 {
                    supernode_wgts.resize(*nsuper + 1, 0.0);
                }
                if distances.len() < *nsuper + 1 {
                    distances.resize(*nsuper + 1, 0.0);
                }
                let avg: &[f64] = qt
                    .average
                    .as_deref()
                    .expect("populated cell has an average");
                center[*nsuper * dim..*nsuper * dim + dim].copy_from_slice(avg);
                supernode_wgts[*nsuper] = qt.total_weight;
                distances[*nsuper] = point_distance(&avg, pt, dim);
                *nsuper += 1;
            } else {
                for i in 0..(1 << dim) as i32 {
                    self.get_supernodes_internal(
                        qt.qts[i as usize],
                        bh,
                        pt,
                        nodeid,
                        nsuper,
                        center,
                        supernode_wgts,
                        distances,
                        counts,
                    );
                }
            }
        }
    }
    pub(crate) fn get_repulsive_force(
        &self,
        force: &mut [f64],
        x: &[f64],
        bh: f64,
        p: f64,
        kp: f64,
        counts: &mut [f64; 4],
        cell_force: &mut Vec<Vec<f64>>,
    ) {
        let n = (self.nodes[0].n) as usize;
        let dim = self.nodes[0].dim;
        *counts = [0.0; 4];
        for v in force.iter_mut().take(dim * n) {
            *v = 0.0;
        }
        if cell_force.len() != self.nodes.len() {
            cell_force.clear();
            cell_force.resize(self.nodes.len(), Vec::new());
        }
        for v in cell_force.iter_mut() {
            v.clear();
        }
        interact_pair(self, 0, 0, x, force, bh, p, kp, counts, cell_force);
        accumulate(self, 0, force, counts, cell_force);
        for c in counts.iter_mut() {
            *c /= n as f64;
        }
    }
}
fn interact_pair(
    tree: &QuadTree,
    i1: i32,
    i2: i32,
    x: &[f64],
    force: &mut [f64],
    bh: f64,
    p: f64,
    kp: f64,
    counts: &mut [f64; 4],
    cell_force: &mut Vec<Vec<f64>>,
) {
    interact(
        tree,
        i1,
        i2,
        i1 == i2,
        x,
        force,
        bh,
        p,
        kp,
        counts,
        cell_force,
    );
}
fn interact(
    tree: &QuadTree,
    q1: i32,
    q2: i32,
    same: bool,
    x: &[f64],
    force: &mut [f64],
    bh: f64,
    p: f64,
    kp: f64,
    counts: &mut [f64; 4],
    cell_force: &mut Vec<Vec<f64>>,
) {
    if q1 < 0 || q2 < 0 {
        return;
    }
    debug_assert!(tree.nodes[q1 as usize].n > 0 && tree.nodes[q2 as usize].n > 0);
    let dim = tree.nodes[q1 as usize].dim;
    let dist = point_distance(
        tree.nodes[q1 as usize].average.as_ref().unwrap(),
        tree.nodes[q2 as usize].average.as_ref().unwrap(),
        dim,
    );
    if tree.nodes[q1 as usize].width + tree.nodes[q2 as usize].width < bh * dist {
        counts[0] += 1.0;
        let x1: &[f64] = tree.nodes[q1 as usize].average.as_ref().unwrap();
        let w1 = tree.nodes[q1 as usize].total_weight;
        let x2: &[f64] = tree.nodes[q2 as usize].average.as_ref().unwrap();
        let w2 = tree.nodes[q2 as usize].total_weight;
        debug_assert!(dist > 0.0);
        if cell_force[q1 as usize].len() != dim {
            cell_force[q1 as usize].resize(dim, 0.0);
        }
        if cell_force[q2 as usize].len() != dim {
            cell_force[q2 as usize].resize(dim, 0.0);
        }
        for k in 0..dim {
            let f = if p == -1.0 {
                w1 * w2 * kp * (x1[k] - x2[k]) / (dist * dist)
            } else {
                w1 * w2 * kp * (x1[k] - x2[k]) / dist.powf(1.0 - p)
            };
            cell_force[q1 as usize][k] += f;
            cell_force[q2 as usize][k] -= f;
        }
        return;
    }
    let l1 = &tree.nodes[q1 as usize].l;
    let l2 = &tree.nodes[q2 as usize].l;
    if !l1.is_empty() && !l2.is_empty() {
        for a in l1 {
            let i1 = a.id;
            for b in l2 {
                let i2 = b.id;
                if (same && i2 < i1) || i1 == i2 {
                    continue;
                }
                counts[1] += 1.0;
                let dist = distance_cropped(x, dim, i1 as usize, i2 as usize);
                for k in 0..dim {
                    let f = if p == -1.0 {
                        a.node_weight * b.node_weight * kp * (a.coord[k] - b.coord[k])
                            / (dist * dist)
                    } else {
                        a.node_weight * b.node_weight * kp * (a.coord[k] - b.coord[k])
                            / dist.powf(1.0 - p)
                    };
                    force[i1 as usize * dim + k] += f;
                    force[i2 as usize * dim + k] -= f;
                }
            }
        }
        return;
    }
    let (w1, w2) = (tree.nodes[q1 as usize].width, tree.nodes[q2 as usize].width);
    let (n1_empty, n2_empty) = (
        tree.nodes[q1 as usize].l.is_empty(),
        tree.nodes[q2 as usize].l.is_empty(),
    );
    if same {
        let kids = &tree.nodes[q1 as usize].qts;
        for i in 0..(1 << dim) as i32 {
            for j in i..(1 << dim) as i32 {
                interact_pair(
                    tree,
                    kids[i as usize],
                    kids[j as usize],
                    x,
                    force,
                    bh,
                    p,
                    kp,
                    counts,
                    cell_force,
                );
            }
        }
    } else if w1 > w2 && n1_empty {
        let kids = &tree.nodes[q1 as usize].qts;
        for i in 0..(1 << dim) as i32 {
            interact(
                tree,
                kids[i as usize],
                q2,
                false,
                x,
                force,
                bh,
                p,
                kp,
                counts,
                cell_force,
            );
        }
    } else if w2 > w1 && n2_empty {
        let kids = &tree.nodes[q2 as usize].qts;
        for i in 0..(1 << dim) as i32 {
            interact(
                tree,
                kids[i as usize],
                q1,
                false,
                x,
                force,
                bh,
                p,
                kp,
                counts,
                cell_force,
            );
        }
    } else if n1_empty {
        let kids = &tree.nodes[q1 as usize].qts;
        for i in 0..(1 << dim) as i32 {
            interact(
                tree,
                kids[i as usize],
                q2,
                false,
                x,
                force,
                bh,
                p,
                kp,
                counts,
                cell_force,
            );
        }
    } else {
        debug_assert!(n2_empty);
        let kids = &tree.nodes[q2 as usize].qts;
        for i in 0..(1 << dim) as i32 {
            interact(
                tree,
                kids[i as usize],
                q1,
                false,
                x,
                force,
                bh,
                p,
                kp,
                counts,
                cell_force,
            );
        }
    }
}
fn accumulate(
    tree: &QuadTree,
    qi: i32,
    force: &mut [f64],
    counts: &mut [f64; 4],
    cell_force: &mut Vec<Vec<f64>>,
) {
    let qt = &tree.nodes[qi as usize];
    let dim = qt.dim;
    let wgt = qt.total_weight;
    if cell_force[qi as usize].len() != dim {
        cell_force[qi as usize].resize(dim, 0.0);
    }
    debug_assert!(wgt > 0.0);
    counts[2] += 1.0;
    if !qt.l.is_empty() {
        for l in &qt.l {
            let wgt2 = l.node_weight / wgt;
            for k in 0..dim {
                force[l.id as usize * dim + k] += wgt2 * cell_force[qi as usize][k];
            }
        }
        return;
    }
    for i in 0..(1 << dim) as i32 {
        let c = qt.qts[i as usize];
        if c < 0 {
            continue;
        }
        debug_assert!(tree.nodes[c as usize].n > 0);
        if cell_force[c as usize].len() != dim {
            cell_force[c as usize].resize(dim, 0.0);
        }
        let wgt2 = tree.nodes[c as usize].total_weight / wgt;
        for k in 0..dim {
            cell_force[c as usize][k] += wgt2 * cell_force[qi as usize][k];
        }
        accumulate(tree, c, force, counts, cell_force);
    }
}

/// `QuadTree_get_nearest` from `lib/sparse/QuadTree.c`.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn get_nearest(qt: &QuadTree, x: &[f64]) -> (Vec<f64>, i32, f64) {
    let dim = qt.nodes[0].dim;
    let mut ymin = vec![0.0; dim];
    let mut imin = 0i32;
    let mut min = -1.0f64;
    nearest_internal(qt, 0, x, &mut ymin, &mut imin, &mut min, true);
    nearest_internal(qt, 0, x, &mut ymin, &mut imin, &mut min, false);
    (ymin, imin, min)
}
#[cfg(not(target_family = "wasm"))]
#[allow(
    clippy::too_many_arguments,
    reason = "port of upstream QuadTree_get_nearest recursive helper signature"
)]
fn nearest_internal(
    qt: &QuadTree,
    qi: i32,
    x: &[f64],
    ymin: &mut [f64],
    imin: &mut i32,
    min: &mut f64,
    tentative: bool,
) {
    if qi < 0 {
        return;
    }
    let q = &qt.nodes[qi as usize];
    let dim = q.dim;
    for l in &q.l {
        let dist = point_distance(x, &l.coord, dim);
        if *min < 0.0 || dist < *min {
            *min = dist;
            *imin = l.id;
            ymin.copy_from_slice(&l.coord);
        }
    }
    if !q.has_child {
        return;
    }
    let dist = point_distance(&q.center, x, dim);
    if *min >= 0.0 && dist - (dim as f64).sqrt() * q.width > *min {
        return;
    }
    if tentative {
        let mut qmin = -1.0f64;
        let mut iq = -1i32;
        for i in 0..(1usize << dim) {
            let c = q.qts[i];
            if c < 0 {
                continue;
            }
            if let Some(avg) = qt.nodes[c as usize].average.as_deref() {
                let dist = point_distance(avg, x, dim);
                if qmin < 0.0 || dist < qmin {
                    qmin = dist;
                    iq = i as i32;
                }
            }
        }
        if iq >= 0 {
            nearest_internal(qt, q.qts[iq as usize], x, ymin, imin, min, tentative);
        }
    } else {
        for i in 0..(1usize << dim) {
            nearest_internal(qt, q.qts[i], x, ymin, imin, min, tentative);
        }
    }
}
