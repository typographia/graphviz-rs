//! `lib/sparse/QuadTree.c` — the Barnes-Hutt tree the sfdp solvers consume
//! (W8 slice; no other engine reaches it).  The C node identities become
//! arena indices: `QuadTree_repulsive_force_interact`'s `qt1 == qt2`
//! pointer comparison (QuadTree.c:183, :207) is an exact index equality,
//! and the per-cell force scratch (`qt->data`, get_or_alloc_force_qt
//! :122-129) moves into a per-node side table so the recursion stays
//! shared-read (no aliasing).
//!
//! The linked list `q->l` keeps C's order exactly: the n == 0 arm stores
//! the single node (:455-463), the max-level overflow arm PREPENDS
//! (:508-511), and the split arm empties the list (:494-498) — so a
//! non-empty `l` only ever holds one node (leaf) or the prepend-ordered
//! overflow bucket.  `node_data.data`'s force-array alias
//! (get_or_assign_node_force :111-121) is a write-through cache of
//! `force[id]` — the id never changes — so the port reads/writes
//! `force[id]` directly.

#![allow(dead_code)] // the landed-ahead module allowance, dropped at the wave close

use super::sparse::{distance_cropped, point_distance};

/// MACHINEACC (general.h:70) — the add-internal box check's slack (the C
/// check is a measurement no-op: the `return NULL` is commented out,
/// QuadTree.c:451).
const MACHINEACC: f64 = 1.0e-16;

/// `struct node_data_struct` (QuadTree.h:21-27) — the alias `data` field
/// is the `force[id]` slot (see the module doc).
#[derive(Clone, Debug)]
pub(crate) struct NodeData {
    pub node_weight: f64,
    pub coord: Vec<f64>,
    pub id: i32,
}

/// `struct QuadTree_struct` (QuadTree.h:31-47) as an arena node.
pub(crate) struct Qt {
    /// number of items at or below this cell.
    pub n: i32,
    pub total_weight: f64,
    pub dim: usize,
    /// cell center; `center ± width` are the bounds ("width" is a radius).
    pub center: Vec<f64>,
    pub width: f64,
    /// the average coordinates (`None` while n == 0).
    pub average: Option<Vec<f64>>,
    /// the 2^dim children, `-1` = absent (`qts`).
    pub qts: Vec<i32>,
    /// any child slot occupied (the `qts.iter().any(|&c| c != -1)` probe,
    /// hoisted to a flag maintained at child creation/reset).
    pub has_child: bool,
    /// the linked list, head first (see the module doc).
    pub l: Vec<NodeData>,
    pub max_level: i32,
}

/// The tree arena (root = index 0).  The solver kernels rebuild the tree
/// every iteration (C: QuadTree_delete + QuadTree_new_from_point_list per
/// iteration, spring_electrical.c:322/:592); `free` pools the arena nodes
/// so the rebuild reuses each cell's heap buffers instead of
/// reallocating them (unobservable — every field is reinitialized on
/// reuse, and C's own per-cell `center`/`qts` are fresh-zeroed too).
pub(crate) struct QuadTree {
    pub nodes: Vec<Qt>,
    free: Vec<Qt>,
    /// pooled `node_data` records (the l entries), reused across the
    /// per-iteration rebuilds
    nd_pool: Vec<NodeData>,
}

/// `QuadTree_new` (QuadTree.c:359-375) as an arena push — pooled.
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
    /// reinitialize a pooled cell (all fields; see the arena note).
    fn reset(&mut self, dim: usize, width: f64, max_level: i32) {
        self.n = 0;
        self.total_weight = 0.0;
        self.dim = dim;
        self.width = width;
        // the average's heap buffer stays for reuse; a stale value is
        // never read (the n == 0 arm overwrites before any read — the
        // Option only guards the fresh-allocation arm)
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

/// `QuadTree_new_in_quadrant` (QuadTree.c:415-436): the child cell's
/// center decomposes the quadrant id into per-axis ±width offsets.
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

/// Push a `node_data`, reusing a pooled record's heap buffer when one is
/// free (C: the node_data malloc per add — pooled here, every field
/// rewritten before use).
fn push_pooled(l: &mut Vec<NodeData>, pool: &mut Vec<NodeData>, weight: f64, coord: &[f64], id: i32) {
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
        None => NodeData { node_weight: weight, coord: coord.to_vec(), id },
    };
    nd.node_weight = weight;
    nd.id = id;
    l.push(nd);
}

/// The overflow bucket's prepend, pooled (see push_pooled).
fn insert_pooled(l: &mut Vec<NodeData>, pool: &mut Vec<NodeData>, weight: f64, coord: &[f64], id: i32) {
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
        None => NodeData { node_weight: weight, coord: coord.to_vec(), id },
    };
    l.insert(0, nd);
}

/// Clear an l list into the pool (records keep their buffers).
fn clear_pooled(l: &mut Vec<NodeData>, pool: &mut Vec<NodeData>) {
    pool.extend(l.drain(..));
}

/// `QuadTree_get_quadrant` (QuadTree.c:398-413): the bit order is axis
/// dim-1 first (the binary reading of `{+,-,…}` high-to-low).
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
    /// `QuadTree_new_from_point_list` (QuadTree.c:311-357): the min/max
    /// width (floored at 1e-5, :344), the 0.52 fudge (:345), then the
    /// points inserted in id order (:348-350).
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
        width = width.max(0.00001); // :344 — one point gives width = 0!
        width *= 0.52; // :345
        let mut center = vec![0.0; dim];
        for k in 0..dim {
            center[k] = (xmin[k] + xmax[k]) * 0.5;
        }
        let mut free: Vec<Qt> = Vec::new();
        let root = qt_new(&mut nodes, &mut free, dim, &center, width, max_level);
        let mut tree = QuadTree { nodes, free, nd_pool: Vec::new() };
        let mut scratch: Vec<f64> = Vec::new();
        for i in 0..n {
            tree.add(&coord[i * dim..(i + 1) * dim], 1.0, i as i32, root, &mut scratch);
        }
        tree
    }

    /// The per-iteration rebuild: pool the previous arena, then the
    /// `QuadTree_new_from_point_list` min/max + insert sequence verbatim.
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
        // pool the whole previous arena (root included)
        self.free.extend(self.nodes.drain(..));
        let root = qt_new(&mut self.nodes, &mut self.free, dim, &center, width, max_level);
        let mut scratch: Vec<f64> = Vec::new();
        for i in 0..n {
            self.add(&coord[i * dim..(i + 1) * dim], 1.0, i as i32, root, &mut scratch);
        }
    }

    /// `QuadTree_add` (QuadTree.c:517-521) → `QuadTree_add_internal`
    /// (:437-514).  The box-membership check at :445-453 is a measurement
    /// no-op in C (the `return NULL` is commented out) and is not
    /// transcribed beyond its anchor.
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
            // :455-463 — the empty cell takes the point directly
            let q = &mut self.nodes[qi as usize];
            q.n = 1;
            q.total_weight = weight;
            // pooled cells keep their average/node buffers — write in place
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
            // :464-501 — open up into the 2^dim children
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
                    &mut self.nodes, &mut self.free, dim, &center, width, max_level, ii,
                );
                self.nodes[qi as usize].qts[ii as usize] = child;
                self.nodes[qi as usize].has_child = true;
            }
            let child = self.nodes[qi as usize].qts[ii as usize];
            self.add_internal(coord, weight, id, child, level + 1, scratch);

            // :480-499 — the cell's own single node descends too, then the
            // parent's list clears.  The node's coord copies through the
            // arena's scratch buffer (C hands the node_data pointer down;
            // the clone allocated per descent)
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
                        &mut self.nodes, &mut self.free, dim, &center, width, max_level, ii,
                    );
                    self.nodes[qi as usize].qts[ii as usize] = child;
                    self.nodes[qi as usize].has_child = true;
                }
                let child = self.nodes[qi as usize].qts[ii as usize];
                self.add_internal(&old.coord, old.node_weight, old.id, child, level + 1, scratch);
                clear_pooled(&mut self.nodes[qi as usize].l, &mut self.nd_pool);
            }
            self.nodes[qi as usize].n += 1;
        } else {
            // :502-512 — level too high: the overflow bucket PREPENDS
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
        // :446-452 — the box check's slack, transcribed for the anchor's
        // shape (no observable)
        let _ = (MACHINEACC, &self.nodes[qi as usize].center);
    }

    /// `QuadTree_get_supernodes` (QuadTree.c:95-109) — the normal kernel's
    /// per-node far-field list.  `center`/`supernode_wgts`/`distances` grow
    /// with the supernode count (C's recalloc at :41-50 — the growth is
    /// unobservable, every slot is written before it is read).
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

    /// `QuadTree_get_supernodes_internal` (QuadTree.c:52-93).  LOAD-BEARING:
    /// the `counts` increment at :56 fires BEFORE the null check — C
    /// recurses into all `1<<dim` child slots including NULL ones, and each
    /// NULL child still bumps `counts` (oracle: sdh's first call is
    /// counts=29 ref vs 21 with the check-first order).  The port returns
    /// early on absent slots but must count them.
    #[allow(clippy::too_many_arguments)]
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
                // monotone growth: every slot at index < nsuper is written
                // before the caller reads it, so the len only ever needs to
                // cover the high-water mark (the per-node shrink/regrow
                // resize zero-fills C never pays)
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
                // :77-85 — the cell collapses to one supernode at its
                // AVERAGE (the C reads qt->average, not the center)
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
                let avg: &[f64] = qt.average.as_deref().expect("populated cell has an average");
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

    /// `QuadTree_get_repulsive_force` (QuadTree.c:283-310) — the FAST
    /// kernel's all-pairs cell interaction, then the accumulate.  `force`
    /// is the dim*n node array; `counts` the [cell-cell, cell-node,
    /// cells] trio (divided by n at :308).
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
        // the per-cell force scratch (`qt->data`, allocated lazily).  The
        // buffer rides in from the caller and is reused across solver
        // iterations (C rebuilds the tree — and qt->data with it — every
        // iteration; the reuse is unobservable, every cell's forces are
        // re-accumulated from zero below).  The per-cell Vecs keep their
        // capacity across iterations (clear, not drop).
        if cell_force.len() != self.nodes.len() {
            cell_force.clear();
            cell_force.resize(self.nodes.len(), Vec::new());
        }
        for v in cell_force.iter_mut() {
            v.clear();
        }
        // QuadTree_repulsive_force_interact(qt, qt, …) — root vs root
        interact_pair(self, 0, 0, x, force, bh, p, kp, counts, cell_force);
        accumulate(self, 0, force, counts, cell_force);
        for c in counts.iter_mut() {
            *c /= n as f64;
        }
    }
}

/// The `qt1 == qt2` split arm of `QuadTree_repulsive_force_interact`
/// (QuadTree.c:207-214): the (i, j ≥ i) upper-triangle child pairs.
#[allow(clippy::too_many_arguments)]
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
    interact(tree, i1, i2, i1 == i2, x, force, bh, p, kp, counts, cell_force);
}

/// `QuadTree_repulsive_force_interact` (QuadTree.c:131-242).  `same` is
/// C's `qt1 == qt2` pointer equality.
#[allow(clippy::too_many_arguments)]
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

    // :147-167 — far enough: one cell-cell interaction at the averages.
    // When q1 == q2 the C aliases ONE force array through both f1 and f2,
    // so `f1[k] += f; f2[k] -= f` nets to zero — the index spelling below
    // reproduces exactly that.
    let dist = point_distance(
        tree.nodes[q1 as usize].average.as_ref().unwrap(),
        tree.nodes[q2 as usize].average.as_ref().unwrap(),
        dim,
    );
    if tree.nodes[q1 as usize].width + tree.nodes[q2 as usize].width < bh * dist {
        counts[0] += 1.0;
        // borrowed reads — the C hands are raw pointers into the two cells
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

    // :171-203 — both at leaves: the node-node interactions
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
                        a.node_weight * b.node_weight * kp * (a.coord[k] - b.coord[k]) / (dist * dist)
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

    // :207-241 — split one side (the bigger box first, else one that is
    // not at the last level); the both-leaves case is caught above (the
    // C assert at :238)
    let (w1, w2) = (tree.nodes[q1 as usize].width, tree.nodes[q2 as usize].width);
    let (n1_empty, n2_empty) = (
        tree.nodes[q1 as usize].l.is_empty(),
        tree.nodes[q2 as usize].l.is_empty(),
    );
    if same {
        // borrowed — the recursion takes the tree by shared reference
        let kids = &tree.nodes[q1 as usize].qts;
        for i in 0..(1 << dim) as i32 {
            for j in i..(1 << dim) as i32 {
                interact_pair(tree, kids[i as usize], kids[j as usize], x, force, bh, p, kp, counts, cell_force);
            }
        }
    } else if w1 > w2 && n1_empty {
        let kids = &tree.nodes[q1 as usize].qts;
        for i in 0..(1 << dim) as i32 {
            interact(tree, kids[i as usize], q2, false, x, force, bh, p, kp, counts, cell_force);
        }
    } else if w2 > w1 && n2_empty {
        let kids = &tree.nodes[q2 as usize].qts;
        for i in 0..(1 << dim) as i32 {
            interact(tree, kids[i as usize], q1, false, x, force, bh, p, kp, counts, cell_force);
        }
    } else if n1_empty {
        let kids = &tree.nodes[q1 as usize].qts;
        for i in 0..(1 << dim) as i32 {
            interact(tree, kids[i as usize], q2, false, x, force, bh, p, kp, counts, cell_force);
        }
    } else {
        // :237-241 — this arm IS C's `!l2` branch: the reachable state is
        // l1 non-empty + l2 EMPTY (l2 non-empty already returned in the
        // leaf-leaf block above).  The inverted polarity fired on a
        // C-reachable, C-handled state (q1 leaf, q2 internal, w1==w2 —
        // Heawood under -Gquadtree=fast panicked where the reference
        // exits rc 1).  C's own assert(0) (:242) is the BOTH-leaves case,
        // which the leaf-leaf block above catches.
        debug_assert!(n2_empty);
        let kids = &tree.nodes[q2 as usize].qts;
        for i in 0..(1 << dim) as i32 {
            interact(tree, kids[i as usize], q1, false, x, force, bh, p, kp, counts, cell_force);
        }
    }
}

/// `QuadTree_repulsive_force_accumulate` (QuadTree.c:244-281): push the
/// cell forces down, weight-proportionally, to the leaves' nodes.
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
