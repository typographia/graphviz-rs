//! `lib/sfdpgen/spring_electrical.c` (1188 lines) — the three solver
//! kernels, the multilevel embedding driver, and the shared float helpers
//! (W8).  One transcription per C family: the QuadTree calls go through
//! [`super::quadtree`], the matrix ops through [`super::sparse`], and the
//! `drand()` stream is the engine's LOCAL process-`rand()` copy
//! (`GlibcRand`) threaded as a parameter — C's process-global stream with
//! `srand(ctrl->random_seed)` reseeding it at every kernel entry
//! (spring_electrical.c:283/:423/:558/:719, one per kernel).
//!
//! Dead-by-build surface, recorded not ported (sfdp.allium
//! EdgeLabelShortCircuit): the edge-label short-circuit branch
//! (:1087-1104) and `attach_edge_label_coordinates`/`shorting_edge_label_nodes`
//! (:960-1053) — `n_edge_label_nodes` is nonzero only when `getSizes` ran,
//! which needs `ctrl.overlap >= 0`, unreachable with the always-on
//! `ctrl.overlap = -1` (sfdpinit.c:261).  The branch's gate stays at its
//! C anchor below.

use super::multilevel::{multilevel_new, Level};
use super::quadtree::QuadTree;
use super::sparse::{distance, distance_cropped, MatType, Matrix, MINDIST};
use crate::common::rng::GlibcRand;
use crate::layout::LayoutCtx;

/// spring_electrical.c:36.
pub(crate) const C: f64 = 0.2;
/// spring_electrical.c:39.
const QUADTREE_SIZE: usize = 45;
/// spring_electrical.c:43.
const BH: f64 = 0.6;
/// spring_electrical.c:47.
const TOL: f64 = 0.001;
/// spring_electrical.c:49.
const COOL: f64 = 0.90;
/// spring_electrical.h:19 — AUTOP (the p auto sentinel).
pub(crate) const AUTOP: f64 = -1.0001234;
/// spring_electrical.h:23.
pub(crate) const QUAD_TREE_HYBRID_SIZE: i32 = 10000;
/// spring_electrical.h:25 — the scheme ladder.
pub(crate) const QUAD_TREE_NONE: i32 = 0;
pub(crate) const QUAD_TREE_NORMAL: i32 = 1;
pub(crate) const QUAD_TREE_FAST: i32 = 2;
pub(crate) const QUAD_TREE_HYBRID: i32 = 3;
/// spring_electrical.h:21 — the smoothing ladder (the enum keeps the GTS
/// slots so SMOOTHING_SPRING is 4; `triangle`/`rng` names are dropped by
/// late_smooth in this build).
pub(crate) const SMOOTHING_NONE: i32 = 0;
pub(crate) const SMOOTHING_STRESS_MAJORIZATION_GRAPH_DIST: i32 = 1;
pub(crate) const SMOOTHING_STRESS_MAJORIZATION_AVG_DIST: i32 = 2;
pub(crate) const SMOOTHING_STRESS_MAJORIZATION_POWER_DIST: i32 = 3;
pub(crate) const SMOOTHING_SPRING: i32 = 4;
/// spring_electrical.h:16.
pub(crate) const ERROR_NOT_SQUARE_MATRIX: i32 = -100;

/// `spring_electrical_control` (spring_electrical.h:27-51).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ctrl {
    pub p: f64,
    pub k: f64,
    pub multilevels: i32,
    pub max_qtree_level: i32,
    pub maxiter: i32,
    pub step: f64,
    pub random_seed: i32,
    pub random_start: bool,
    pub adaptive_cooling: bool,
    pub beautify_leaves: bool,
    pub smoothing: i32,
    pub overlap: i32,
    pub do_shrinking: bool,
    pub tscheme: i32,
    // dead-by-build: consumed only by the remove_overlap stub's arguments
    // (overlap.c:598 (void) initial_scaling) — recorded for the shape
    #[allow(dead_code, reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs")]
    pub initial_scaling: f64,
    pub rotation: f64,
    pub edge_labeling_scheme: i32,
}

/// `spring_electrical_control_new` (spring_electrical.c:51-72).
pub(crate) fn ctrl_new() -> Ctrl {
    Ctrl {
        p: AUTOP,
        random_start: true,
        k: -1.0,
        multilevels: 0,
        max_qtree_level: 10,
        maxiter: 500,
        step: 0.1,
        adaptive_cooling: true,
        random_seed: 123,
        beautify_leaves: false,
        smoothing: SMOOTHING_NONE,
        overlap: 0,
        do_shrinking: true,
        tscheme: QUAD_TREE_HYBRID,
        initial_scaling: -4.0,
        rotation: 0.0,
        edge_labeling_scheme: 0,
    }
}

/// `spring_electrical_control_print` (spring_electrical.c:82-99) — the
/// Verbose dump at sfdpinit.c:264's `if (Verbose)` gate.  The `-v` traces
/// are the LANDED unported channel (the W5 ruling-5 class, ledger #33
/// debt): neato/twopi/circo record no verbose fprintf either; the anchor
/// stands for the optimization phase.
#[allow(dead_code, reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs")]
pub(crate) fn ctrl_print_anchor(ctrl: &Ctrl) {
    let _ = ctrl;
}

/// `oned_optimizer` (spring_electrical.c:101-150) — the quadtree-level
/// hill climber.
struct OnedOptimizer {
    i: usize,
    work: [f64; 21],
    direction: i32,
}
const MAX_I: usize = 20;
const OPT_UP: i32 = 1;
const OPT_DOWN: i32 = -1;
const OPT_INIT: i32 = 0;

impl OnedOptimizer {
    fn new(i: usize) -> Self {
        OnedOptimizer { i, work: [0.0; MAX_I + 1], direction: OPT_INIT }
    }

    /// :116-146.
    fn train(&mut self, work: f64) {
        let i = self.i;
        self.work[i] = work;
        if self.direction == OPT_INIT {
            if self.i == MAX_I {
                self.direction = OPT_DOWN;
                self.i -= 1;
            } else {
                self.direction = OPT_UP;
                self.i = MAX_I.min(self.i + 1);
            }
        } else if self.direction == OPT_UP {
            debug_assert!(i >= 1);
            if self.work[i] < self.work[i - 1] && self.i < MAX_I {
                self.i = MAX_I.min(self.i + 1);
            } else {
                self.i -= 1;
                self.direction = OPT_DOWN;
            }
        } else {
            debug_assert!(i < MAX_I);
            if self.work[i] < self.work[i + 1] && self.i > 0 {
                // C's MAX(0, i-1) — the i > 0 guard makes the clamp
                // redundant
                self.i -= 1;
            } else {
                self.i += 1;
                self.direction = OPT_UP;
            }
        }
    }

    fn get(&self) -> usize {
        self.i
    }
}

/// `average_edge_length` (spring_electrical.c:153-169) — the `ia[m] == 0`
/// arm is the single-node K = 1 (:158).  LOAD-BEARING UPSTREAM QUIRK,
/// transcribed verbatim: the second coordinate term is
/// `coord[dim*ja[j]]` (:163) — NO `+k`; only the first node's k-th
/// component varies inside the dim loop (oracle-verified: the 3-cycle's
/// K is 0.34823282245360243 under this reading, 0.48286 under the
/// "fixed" one).  Do not "repair" this.
fn average_edge_length(a: &Matrix, dim: usize, coord: &[f64]) -> f64 {
    // :156 — C asserts `SparseMatrix_is_symmetric(A, true)` — the
    // PATTERN-ONLY probe (a value-asymmetric but shape-symmetric matrix
    // passes, the custom-multiedge case).  The cached flags are that
    // probe's result.
    debug_assert!(a.is_pattern_symmetric || a.is_symmetric);
    if a.ia[a.m] == 0 {
        return 1.0;
    }
    let mut dist = 0.0f64;
    for i in 0..a.m {
        for j in a.ia[i]..a.ia[i + 1] {
            let jj = a.ja[j as usize] as usize;
            let xj = coord[dim * jj];
            let mut d = 0.0f64;
            for k in 0..dim {
                let t = coord[dim * i + k] - xj;
                d += t * t;
            }
            dist += d.sqrt();
        }
    }
    dist / a.ia[a.m] as f64
}

/// `update_step` (spring_electrical.c:171-185).
fn update_step(adaptive_cooling: bool, step: f64, fnorm: f64, fnorm0: f64) -> f64 {
    if !adaptive_cooling {
        return COOL * step;
    }
    if fnorm >= fnorm0 {
        COOL * step
    } else if fnorm > 0.95 * fnorm0 {
        step
    } else {
        0.99 * step / COOL
    }
}

/// `set_leaves` (spring_electrical.c:190-193).
fn set_leaves(x: &mut [f64], dim: usize, dist: f64, ang: f64, i: usize, j: usize) {
    x[dim * j] = ang.cos() * dist + x[dim * i];
    x[dim * j + 1] = ang.sin() * dist + x[dim * i + 1];
}

/// `beautify_leaves` (spring_electrical.c:195-241).
fn beautify_leaves(dim: usize, a: &Matrix, x: &mut [f64]) {
    debug_assert!(!a.has_diagonal());
    let m = a.m;
    let mut checked = vec![false; m];
    for i in 0..m {
        if a.ia[i + 1] - a.ia[i] != 1 {
            continue;
        }
        if checked[i] {
            continue;
        }
        let p = a.ja[a.ia[i] as usize] as usize;
        if !checked[p] {
            checked[p] = true;
            let mut dist = 0.0f64;
            let mut leaves: Vec<usize> = Vec::new();
            for j in a.ia[p]..a.ia[p + 1] {
                let jj = a.ja[j as usize] as usize;
                if a.ia[jj + 1] - a.ia[jj] == 1 {
                    checked[jj] = true;
                    dist += distance(x, dim, p, jj);
                    leaves.push(jj);
                }
            }
            debug_assert!(!leaves.is_empty());
            dist /= leaves.len() as f64;
            let mut ang1 = 0.0f64;
            let mut ang2 = 2.0 * std::f64::consts::PI;
            const PAD: f64 = 0.1; // :225 — the fudge factor
            ang1 += PAD;
            ang2 -= PAD;
            debug_assert!(ang2 >= ang1);
            let mut step = 0.0f64;
            if leaves.len() > 1 {
                step = (ang2 - ang1) / leaves.len() as f64;
            }
            for &leaf in &leaves {
                set_leaves(x, dim, dist, ang1, p, leaf);
                ang1 += step;
            }
        }
    }
}

/// `spring_electrical_embedding_fast` (spring_electrical.c:243-382) — the
/// all-pairs cell-interaction kernel (`QuadTree_get_repulsive_force`);
/// reached only via `quadtree=fast` or HYBRID above 10000 nodes.
fn spring_electrical_embedding_fast(
    dim: usize,
    a0: &Matrix,
    ctrl: &mut Ctrl,
    x: &mut [f64],
    flag: &mut i32,
    rng: &mut GlibcRand,
) {
    let mut a = a0.clone();
    let mut p = ctrl.p;
    let mut k = ctrl.k;
    let maxiter = ctrl.maxiter as f64;
    let mut step = ctrl.step;
    let adaptive_cooling = ctrl.adaptive_cooling;
    let mut counts = [0.0f64; 4];
    let mut max_qtree_level = ctrl.max_qtree_level;

    if maxiter <= 0.0 {
        return;
    }
    let m = a.m;
    let n = a.n as usize;
    if n == 0 || dim == 0 {
        return;
    }
    let mut opt = OnedOptimizer::new(max_qtree_level as usize);

    *flag = 0;
    if m != n {
        *flag = ERROR_NOT_SQUARE_MATRIX;
        return;
    }
    a = a.symmetrize(true);
    if ctrl.random_start {
        rng.srand(ctrl.random_seed as u32);
        for v in x.iter_mut().take(dim * n) {
            *v = rng.drand();
        }
    }
    if k < 0.0 {
        k = average_edge_length(&a, dim, x);
        ctrl.k = k;
    }
    if p >= 0.0 {
        p = -1.0;
        ctrl.p = p;
    }
    let kp = k.powf(1.0 - p);
    let crk = C.powf((2.0 - p) / 3.0) / k;

    let mut force = vec![0.0f64; dim * n];
    // the per-cell force scratch, reused across iterations (see
    // get_repulsive_force's note — C rebuilds it per iteration; the reuse
    // is unobservable)
    let mut cell_force: Vec<Vec<f64>> = Vec::new();
    let mut qt: Option<QuadTree> = None;
    let mut iter = 0;
    let mut fnorm = 0.0f64;
    loop {
        iter += 1;
        let fnorm0 = fnorm;
        fnorm = 0.0;

        max_qtree_level = opt.get() as i32;
        let tree = qt.get_or_insert_with(|| QuadTree::new_from_point_list(dim, &x[..dim * n], max_qtree_level));
        tree.rebuild(dim, &x[..dim * n], max_qtree_level);
        tree.get_repulsive_force(&mut force, x, BH, p, kp, &mut counts, &mut cell_force);

        // :324-333 — the attractive force over the row entries
        for i in 0..n {
            for j in a.ia[i]..a.ia[i + 1] {
                let jj = a.ja[j as usize] as usize;
                if jj == i {
                    continue;
                }
                let dist = distance(x, dim, i, jj);
                for kk in 0..dim {
                    force[i * dim + kk] -=
                        crk * (x[i * dim + kk] - x[jj * dim + kk]) * dist;
                }
            }
        }
        // :337-345 — normalize + move
        for i in 0..n {
            let mut big_f = 0.0f64;
            for kk in 0..dim {
                big_f += force[i * dim + kk] * force[i * dim + kk];
            }
            big_f = big_f.sqrt();
            fnorm += big_f;
            if big_f > 0.0 {
                for kk in 0..dim {
                    force[i * dim + kk] /= big_f;
                }
            }
            for kk in 0..dim {
                x[i * dim + kk] += step * force[i * dim + kk];
            }
        }

        opt.train(counts[0] + 0.85 * counts[1] + 3.3 * counts[2]); // :356-357
        step = update_step(adaptive_cooling, step, fnorm, fnorm0);
        if !(step > TOL && (iter as f64) < maxiter) {
            break;
        }
    }

    if ctrl.beautify_leaves {
        beautify_leaves(dim, &a, x);
    }
    ctrl.max_qtree_level = max_qtree_level; // :378
}

/// `spring_electrical_embedding_slow` (spring_electrical.c:384-511) — the
/// no-quadtree kernel.  Its startup fprintf (:404) is UNCONDITIONAL and
/// newline-less — the only observable slow-vs-normal marker (PROBE P7).
fn spring_electrical_embedding_slow(
    dim: usize,
    a0: &Matrix,
    ctrl: &mut Ctrl,
    x: &mut [f64],
    flag: &mut i32,
    rng: &mut GlibcRand,
) {
    crate::common::prev_stderr("spring_electrical_embedding_slow");
    let mut a = a0.clone();
    let mut p = ctrl.p;
    let mut k = ctrl.k;
    let maxiter = ctrl.maxiter as f64;
    let mut step = ctrl.step;
    let adaptive_cooling = ctrl.adaptive_cooling;

    if maxiter <= 0.0 {
        return;
    }
    let m = a.m;
    let n = a.n as usize;
    if n == 0 || dim == 0 {
        return;
    }
    let mut force = vec![0.0f64; n * dim];

    *flag = 0;
    if m != n {
        *flag = ERROR_NOT_SQUARE_MATRIX;
        return;
    }
    a = a.symmetrize(true);
    if ctrl.random_start {
        rng.srand(ctrl.random_seed as u32);
        for v in x.iter_mut().take(dim * n) {
            *v = rng.drand();
        }
    }
    if k < 0.0 {
        k = average_edge_length(&a, dim, x);
        ctrl.k = k;
    }
    if p >= 0.0 {
        p = -1.0;
        ctrl.p = p;
    }
    let kp = k.powf(1.0 - p);
    let crk = C.powf((2.0 - p) / 3.0) / k;

    let mut f = vec![0.0f64; dim];
    let mut iter = 0;
    let mut fnorm = 0.0f64;
    loop {
        for v in force.iter_mut().take(dim * n) {
            *v = 0.0;
        }
        iter += 1;
        let fnorm0 = fnorm;
        fnorm = 0.0;

        // :446-457 — the repulsive pass (all pairs)
        for i in 0..n {
            for kk in 0..dim {
                f[kk] = 0.0;
            }
            for j in 0..n {
                if j == i {
                    continue;
                }
                let dist = distance_cropped(x, dim, i, j);
                for kk in 0..dim {
                    f[kk] += kp * (x[i * dim + kk] - x[j * dim + kk]) / dist.powf(1.0 - p);
                }
            }
            for kk in 0..dim {
                force[i * dim + kk] += f[kk];
            }
        }
        // :461-472 — the attractive pass
        for i in 0..n {
            for kk in 0..dim {
                f[kk] = 0.0;
            }
            for j in a.ia[i]..a.ia[i + 1] {
                let jj = a.ja[j as usize] as usize;
                if jj == i {
                    continue;
                }
                let dist = distance(x, dim, i, jj);
                for kk in 0..dim {
                    f[kk] -= crk * (x[i * dim + kk] - x[jj * dim + kk]) * dist;
                }
            }
            for kk in 0..dim {
                force[i * dim + kk] += f[kk];
            }
        }
        // :476-489 — normalize + move
        for i in 0..n {
            for kk in 0..dim {
                f[kk] = force[i * dim + kk];
            }
            let mut big_f = 0.0f64;
            for kk in 0..dim {
                big_f += f[kk] * f[kk];
            }
            big_f = big_f.sqrt();
            fnorm += big_f;
            if big_f > 0.0 {
                for kk in 0..dim {
                    f[kk] /= big_f;
                }
            }
            for kk in 0..dim {
                x[i * dim + kk] += step * f[kk];
            }
        }

        step = update_step(adaptive_cooling, step, fnorm, fnorm0);
        if !(step > TOL && (iter as f64) < maxiter) {
            break;
        }
    }

    if ctrl.beautify_leaves {
        beautify_leaves(dim, &a, x);
    }
}

/// `spring_electrical_embedding` (spring_electrical.c:513-678) — the
/// NORMAL kernel (the default): brute-force repulsion below
/// `quadtree_size` 45, `QuadTree_get_supernodes` above.
#[allow(unused_assignments, reason = "nsuper_avg/counts_avg reset per iteration (C :565-566)")]
fn spring_electrical_embedding(
    dim: usize,
    a0: &Matrix,
    ctrl: &mut Ctrl,
    x: &mut [f64],
    flag: &mut i32,
    rng: &mut GlibcRand,
) {
    let mut a = a0.clone();
    let mut p = ctrl.p;
    let mut k = ctrl.k;
    let maxiter = ctrl.maxiter as f64;
    let mut step = ctrl.step;
    let adaptive_cooling = ctrl.adaptive_cooling;
    let mut use_qt = false;
    let mut nsuper_avg = 0.0f64;
    let mut counts_avg = 0.0f64;
    let mut max_qtree_level = ctrl.max_qtree_level;

    if maxiter <= 0.0 {
        return;
    }
    let m = a.m;
    let n = a.n as usize;
    if n == 0 || dim == 0 {
        return;
    }

    // :543-546 — the quadtree gate is the NODE COUNT
    if n >= QUADTREE_SIZE {
        use_qt = true;
    }
    *flag = 0;
    if m != n {
        *flag = ERROR_NOT_SQUARE_MATRIX;
        return;
    }
    a = a.symmetrize(true);
    if ctrl.random_start {
        // :557-560 — srand(123) + the drand() init (random_start gates the
        // DRAWS; the finer levels still reseed via the kernel entry)
        rng.srand(ctrl.random_seed as u32);
        for v in x.iter_mut().take(dim * n) {
            *v = rng.drand();
        }
    }
    if k < 0.0 {
        k = average_edge_length(&a, dim, x);
        ctrl.k = k;
    }
    if p >= 0.0 {
        p = -1.0;
        ctrl.p = p;
    }
    let kp = k.powf(1.0 - p);
    let crk = C.powf((2.0 - p) / 3.0) / k;

    let mut opt = OnedOptimizer::new(max_qtree_level as usize);
    let mut f = vec![0.0f64; dim];
    // scratch the supernode lists grow into (C's center/supernode_wgts/
    // distances recalloc trio) — hoisted out of the iteration loop, the
    // capacities persist like C's kernel-scope allocations
    let mut center: Vec<f64> = Vec::new();
    let mut supernode_wgts: Vec<f64> = Vec::new();
    let mut distances: Vec<f64> = Vec::new();
    let mut qt: Option<QuadTree> = None;
    let mut iter = 0;
    let mut fnorm = 0.0f64;
    loop {
        iter += 1;
        let fnorm0 = fnorm;
        fnorm = 0.0;
        nsuper_avg = 0.0;
        counts_avg = 0.0;

        if use_qt {
            max_qtree_level = opt.get() as i32;
            match qt.as_mut() {
                Some(tree) => tree.rebuild(dim, &x[..dim * n], max_qtree_level),
                None => {
                    qt = Some(QuadTree::new_from_point_list(dim, &x[..dim * n], max_qtree_level))
                }
            }
        }

        for i in 0..n {
            for kk in 0..dim {
                f[kk] = 0.0;
            }
            // :592-598 — attractive force
            for j in a.ia[i]..a.ia[i + 1] {
                let jj = a.ja[j as usize] as usize;
                if jj == i {
                    continue;
                }
                let dist = distance(x, dim, i, jj);
                for kk in 0..dim {
                    f[kk] -= crk * (x[i * dim + kk] - x[jj * dim + kk]) * dist;
                }
            }
            // :601-628 — repulsive force
            if use_qt {
                let tree = qt.as_ref().unwrap();
                let mut counts = 0.0f64;
                let nsuper =
                    tree.get_supernodes(BH, &x[dim * i..dim * i + dim], i as i32, &mut center, &mut supernode_wgts, &mut distances, &mut counts);
                counts_avg += counts;
                nsuper_avg += nsuper as f64;
                for j in 0..nsuper {
                    let dist = distances[j].max(MINDIST);
                    for kk in 0..dim {
                        f[kk] += supernode_wgts[j]
                            * kp
                            * (x[i * dim + kk] - center[j * dim + kk])
                            / dist.powf(1.0 - p);
                    }
                }
            } else {
                for j in 0..n {
                    if j == i {
                        continue;
                    }
                    let dist = distance_cropped(x, dim, i, j);
                    for kk in 0..dim {
                        f[kk] += kp * (x[i * dim + kk] - x[j * dim + kk]) / dist.powf(1.0 - p);
                    }
                }
            }
            // :630-638 — normalize + move
            let mut big_f = 0.0f64;
            for kk in 0..dim {
                big_f += f[kk] * f[kk];
            }
            big_f = big_f.sqrt();
            fnorm += big_f;
            if big_f > 0.0 {
                for kk in 0..dim {
                    f[kk] /= big_f;
                }
            }
            for kk in 0..dim {
                x[i * dim + kk] += step * f[kk];
            }
        }

        if use_qt {
            nsuper_avg /= n as f64;
            counts_avg /= n as f64;
            opt.train(5.0 * nsuper_avg + counts_avg); // :646
        }

        step = update_step(adaptive_cooling, step, fnorm, fnorm0);
        if !(step > TOL && (iter as f64) < maxiter) {
            break;
        }
    }

    if ctrl.beautify_leaves {
        beautify_leaves(dim, &a, x);
    }
    if use_qt {
        ctrl.max_qtree_level = max_qtree_level; // :670-672
    }
}

/// `spring_electrical_spring_embedding` (spring_electrical.c:680-812) —
/// the SPRING smoother's kernel: the spring-length force added to the
/// electrical pair.  `max_qtree_level` is the LOCAL 10 (:700), not the
/// control's.
pub(crate) fn spring_electrical_spring_embedding(
    dim: usize,
    a0: &Matrix,
    d: &Matrix,
    ctrl: &mut Ctrl,
    x: &mut [f64],
    rng: &mut GlibcRand,
) {
    let mut a = a0.clone();
    let mut p = ctrl.p;
    let mut k = ctrl.k;
    let maxiter = ctrl.maxiter as f64;
    let mut step = ctrl.step;
    let adaptive_cooling = ctrl.adaptive_cooling;
    let mut use_qt = false;
    let max_qtree_level = 10;

    if maxiter <= 0.0 {
        return;
    }
    let n = a.n as usize;
    if n == 0 || dim == 0 {
        return;
    }
    if n >= QUADTREE_SIZE {
        use_qt = true;
    }
    debug_assert_eq!(a.m, n);
    a = a.symmetrize(true);
    let id = &d.ia;
    let jd = &d.ja;
    let dval = &d.a;

    if ctrl.random_start {
        rng.srand(ctrl.random_seed as u32);
        for v in x.iter_mut().take(dim * n) {
            *v = rng.drand();
        }
    }
    if k < 0.0 {
        k = average_edge_length(&a, dim, x);
        ctrl.k = k;
    }
    if p >= 0.0 {
        p = -1.0;
        ctrl.p = p;
    }
    let kp = k.powf(1.0 - p);
    let crk = C.powf((2.0 - p) / 3.0) / k;

    let mut f = vec![0.0f64; dim];
    let mut xold = vec![0.0f64; dim * n];
    let mut qt: Option<QuadTree> = None;
    let mut center: Vec<f64> = Vec::new();
    let mut supernode_wgts: Vec<f64> = Vec::new();
    let mut distances: Vec<f64> = Vec::new();
    let mut iter = 0;
    let mut fnorm = 0.0f64;
    loop {
        iter += 1;
        xold.copy_from_slice(&x[..dim * n]);
        let fnorm0 = fnorm;
        fnorm = 0.0;

        if use_qt {
            match qt.as_mut() {
                Some(tree) => tree.rebuild(dim, &x[..dim * n], max_qtree_level),
                None => {
                    qt = Some(QuadTree::new_from_point_list(dim, &x[..dim * n], max_qtree_level))
                }
            }
        }

        for i in 0..n {
            for kk in 0..dim {
                f[kk] = 0.0;
            }
            // :746-752 — attractive force
            for j in a.ia[i]..a.ia[i + 1] {
                let jj = a.ja[j as usize] as usize;
                if jj == i {
                    continue;
                }
                let dist = distance(x, dim, i, jj);
                for kk in 0..dim {
                    f[kk] -= crk * (x[i * dim + kk] - x[jj * dim + kk]) * dist;
                }
            }
            // :754-765 — the spring-length force toward D's ideal distance
            for j in id[i]..id[i + 1] {
                let jj = jd[j as usize] as usize;
                if jj == i {
                    continue;
                }
                let dist = distance_cropped(x, dim, i, jj);
                for kk in 0..dim {
                    if dist < dval[j as usize] {
                        f[kk] += 0.2 * crk
                            * (x[i * dim + kk] - x[jj * dim + kk])
                            * (dist - dval[j as usize])
                            * (dist - dval[j as usize])
                            / dist;
                    } else {
                        f[kk] -= 0.2 * crk
                            * (x[i * dim + kk] - x[jj * dim + kk])
                            * (dist - dval[j as usize])
                            * (dist - dval[j as usize])
                            / dist;
                    }
                }
            }
            // :768-785 — repulsive force
            if use_qt {
                let tree = qt.as_ref().unwrap();
                let mut counts = 0.0f64;
                let nsuper = tree.get_supernodes(
                    BH,
                    &x[dim * i..dim * i + dim],
                    i as i32,
                    &mut center,
                    &mut supernode_wgts,
                    &mut distances,
                    &mut counts,
                );
                for j in 0..nsuper {
                    let dist = distances[j].max(MINDIST);
                    for kk in 0..dim {
                        f[kk] += supernode_wgts[j]
                            * kp
                            * (x[i * dim + kk] - center[j * dim + kk])
                            / dist.powf(1.0 - p);
                    }
                }
            } else {
                for j in 0..n {
                    if j == i {
                        continue;
                    }
                    let dist = distance_cropped(x, dim, i, j);
                    for kk in 0..dim {
                        f[kk] += kp * (x[i * dim + kk] - x[j * dim + kk]) / dist.powf(1.0 - p);
                    }
                }
            }
            // :787-795 — normalize + move
            let mut big_f = 0.0f64;
            for kk in 0..dim {
                big_f += f[kk] * f[kk];
            }
            big_f = big_f.sqrt();
            fnorm += big_f;
            if big_f > 0.0 {
                for kk in 0..dim {
                    f[kk] /= big_f;
                }
            }
            for kk in 0..dim {
                x[i * dim + kk] += step * f[kk];
            }
        }

        step = update_step(adaptive_cooling, step, fnorm, fnorm0);
        if !(step > TOL && (iter as f64) < maxiter) {
            break;
        }
    }

    if ctrl.beautify_leaves {
        beautify_leaves(dim, &a, x);
    }
}

/// `interpolate_coord` (spring_electrical.c:814-836) — alpha 0.5 average
/// of the neighbours, diagonal skipped.
fn interpolate_coord(dim: usize, a: &Matrix, x: &mut [f64]) {
    let alpha = 0.5f64;
    let mut y = vec![0.0f64; dim];
    for i in 0..a.m {
        for kk in 0..dim {
            y[kk] = 0.0;
        }
        let mut nz = 0usize;
        for j in a.ia[i]..a.ia[i + 1] {
            let jj = a.ja[j as usize] as usize;
            if jj == i {
                continue;
            }
            nz += 1;
            for kk in 0..dim {
                y[kk] += x[jj * dim + kk];
            }
        }
        if nz > 0 {
            let beta = (1.0 - alpha) / nz as f64;
            for kk in 0..dim {
                x[i * dim + kk] = alpha * x[i * dim + kk] + beta * y[kk];
            }
        }
    }
}

/// `prolongate` (spring_electrical.c:837-852) — P·x, then the average,
/// then the edge jitter: one `drand()` per restricted-matrix entry beyond
/// the row's first (:846-851), `delta·(drand() - 0.5)`.
fn prolongate(
    dim: usize,
    a: &Matrix,
    p: &Matrix,
    r: &Matrix,
    x: &[f64],
    y: &mut [f64],
    delta: f64,
    rng: &mut GlibcRand,
) {
    p.multiply_dense(x, y, dim);
    interpolate_coord(dim, a, y);
    let nc = r.m;
    for i in 0..nc {
        for j in (r.ia[i] + 1)..r.ia[i + 1] {
            let jj = r.ja[j as usize] as usize;
            for kk in 0..dim {
                y[jj * dim + kk] += delta * (rng.drand() - 0.5);
            }
        }
    }
}

/// `power_law_graph` (spring_electrical.c:854-876): true iff the degree-1
/// bucket dominates (`mask[1] > 0.8·max && mask[1] > 0.3·m`).
fn power_law_graph(a: &Matrix) -> bool {
    let m = a.m;
    let mut max = 0i32;
    let mut mask = vec![0i32; m + 1];
    for i in 0..m {
        let mut deg = 0i32;
        for j in a.ia[i]..a.ia[i + 1] {
            if a.ja[j as usize] == i as i32 {
                continue;
            }
            deg += 1;
        }
        mask[deg as usize] += 1;
        max = max.max(mask[deg as usize]);
    }
    mask[1] as f64 > 0.8 * max as f64 && mask[1] as f64 > 0.3 * m as f64
}

/// `pcp_rotate` (spring_electrical.c:878-928) — the PCA principal-axis
/// rotation, dim 2 only, UNCONDITIONAL in the embedding tail.
fn pcp_rotate(n: usize, dim: usize, x: &mut [f64]) {
    debug_assert_eq!(dim, 2);
    let mut y = [0.0f64; 4];
    let mut center = [0.0f64; 2];
    for i in 0..n {
        for kk in 0..dim {
            center[kk] += x[i * dim + kk];
        }
    }
    for kk in 0..dim {
        center[kk] /= n as f64;
    }
    for i in 0..n {
        for kk in 0..dim {
            x[i * dim + kk] -= center[kk];
        }
    }
    for i in 0..n {
        for kk in 0..dim {
            for l in 0..dim {
                y[dim * kk + l] += x[i * dim + kk] * x[i * dim + l];
            }
        }
    }
    let mut axis = [0.0f64; 2];
    if y[1] == 0.0 {
        axis[0] = 0.0;
        axis[1] = 1.0;
    } else {
        // :907-915 — the closed-form eigenvector
        axis[0] = -(-y[0] + y[3]
            - (y[0] * y[0] + 4.0 * y[1] * y[1] - 2.0 * y[0] * y[3] + y[3] * y[3]).sqrt())
            / (2.0 * y[1]);
        axis[1] = 1.0;
    }
    let dist = (1.0 + axis[0] * axis[0]).sqrt();
    axis[0] /= dist;
    axis[1] /= dist;
    for i in 0..n {
        let x0 = x[dim * i] * axis[0] + x[dim * i + 1] * axis[1];
        let x1 = -x[dim * i] * axis[1] + x[dim * i + 1] * axis[0];
        x[dim * i] = x0;
        x[dim * i + 1] = x1;
    }
}

/// `rotate` (spring_electrical.c:930-958) — the user `rotation` about the
/// centroid.  The radian is the TRUNCATED `3.14159/180` (:933), a
/// load-bearing constant, NOT M_PI/180.
// the truncated 3.14159/180 is LOAD-BEARING (C :933 spells the literal —
// NOT M_PI/180), so the approx_constant expectation anchors that deliberation
#[expect(clippy::approx_constant, reason = "C :933 spells the truncated 3.14159/180 literal, not M_PI/180")]
fn rotate(n: usize, dim: usize, x: &mut [f64], angle: f64) {
    debug_assert_eq!(dim, 2);
    let radian = 3.14159 / 180.0;
    let mut center = [0.0f64; 2];
    for i in 0..n {
        for kk in 0..dim {
            center[kk] += x[i * dim + kk];
        }
    }
    for kk in 0..dim {
        center[kk] /= n as f64;
    }
    for i in 0..n {
        for kk in 0..dim {
            x[i * dim + kk] -= center[kk];
        }
    }
    let axis = [(-angle * radian).cos(), (-angle * radian).sin()];
    for i in 0..n {
        let x0 = x[dim * i] * axis[0] + x[dim * i + 1] * axis[1];
        let x1 = -x[dim * i] * axis[1] + x[dim * i + 1] * axis[0];
        x[dim * i] = x0;
        x[dim * i + 1] = x1;
    }
}

/// `multilevel_spring_electrical_embedding` (spring_electrical.c:1055-1188)
/// — sfdpLayout's solver.  The `label_sizes`/`n_edge_label_nodes`/
/// `edge_label_nodes` parameters are omitted: this build ALWAYS calls with
/// (NULL, 0, NULL) — `ctrl.overlap` is -1, so `getSizes` never runs
/// (sfdpinit.c:94-101) and the edge-label short-circuit (:1087-1104) is
/// dead-by-build.  The tail's `remove_overlap` (:1181) is the once-per-
/// process stub — [`super::remove_overlap_stub`].
pub(crate) fn multilevel_spring_electrical_embedding(
    dim: usize,
    a0: &Matrix,
    ctrl: &mut Ctrl,
    x: &mut [f64],
    flag: &mut i32,
    rng: &mut GlibcRand,
    diag: &mut LayoutCtx,
) {
    let ctrl0 = *ctrl;
    let n = a0.n as usize;

    *flag = 0;
    if n == 0 || dim == 0 {
        return;
    }

    // :1080-1084 — the matrix prep.  makeMatrix leaves the symmetric flag
    // FALSE (sfdp.allium MakeMatrixStage), so the symmetrize-to-1 path is
    // the NORMAL one; a symmetric REAL input (never produced here) would
    // just drop the diagonal.
    let mut probe = a0.clone();
    let is_sym = probe.is_symmetric(false);
    let mut a_owned = if !is_sym || a0.ty != MatType::Real {
        Matrix::get_real_adjacency_matrix_symmetrized(a0)
    } else {
        probe.remove_diagonal();
        probe
    };
    let a = &mut a_owned;

    // :1087-1104 — the edge-label short-circuit: DEAD in this build
    // (n_edge_label_nodes == 0 always; see the fn doc).

    // :1106-1109 — the ladder
    let ladder: Vec<Level> = multilevel_new(a, ctrl.multilevels, rng);
    let mut cur = ladder.len() - 1; // Multilevel_get_coarsest

    // :1110-1114 — xc aliases x at the finest level; the coarsest of a
    // multi-level ladder allocates its own buffer
    let mut xc: Vec<f64> = if cur == 0 {
        Vec::new()
    } else {
        vec![0.0; ladder[cur].n as usize * dim]
    };

    // :1116-1120 — the power-law p
    let plg = power_law_graph(a);
    if ctrl.p == AUTOP {
        ctrl.p = -1.0;
        if plg {
            ctrl.p = -1.8;
        }
    }

    // :1122-1162 — the solve loop, coarsest to finest
    loop {
        let grid = &ladder[cur];
        if cur == 0 {
            // :1110-1111 — xc aliases x at the finest level
            solve_at(dim, grid, ctrl, x, flag, rng);
        } else {
            solve_at(dim, grid, ctrl, &mut xc, flag, rng);
        }
        if cur == 0 {
            break; // Multilevel_is_finest
        }
        if *flag != 0 {
            return; // :1144-1147 — the free + RETURN path
        }
        let p = grid.p.clone().expect("a coarser level carries P");
        let next = cur - 1;
        let grid_next = &ladder[next];
        // :1148-1155 — prolongate into the finer level's buffer; the
        // finest level's buffer IS x (`xf = x`, :1150-1151)
        let delta = ctrl.k * 0.001;
        if next == 0 {
            let mut xf = vec![0.0f64; grid_next.n as usize * dim];
            prolongate(
                dim,
                &grid_next.a,
                &p,
                grid_next.r.as_ref().unwrap(),
                &xc,
                &mut xf,
                delta,
                rng,
            );
            x.copy_from_slice(&xf);
        } else {
            let mut xf = vec![0.0f64; grid_next.n as usize * dim];
            prolongate(
                dim,
                &grid_next.a,
                &p,
                grid_next.r.as_ref().unwrap(),
                &xc,
                &mut xf,
                delta,
                rng,
            );
            xc = xf;
        }
        // :1158-1161 — the ladder's control resets
        ctrl.random_start = false;
        ctrl.k *= 0.75;
        ctrl.adaptive_cooling = false;
        ctrl.step = 0.1;
        cur = next;
    }

    // :1170 — the smoothing pass on the CURRENT (mutated) control copy
    super::postprocess::post_process_smoothing(dim, a, ctrl, x, rng);

    // :1172 — `if (Verbose) fprintf(stderr, "ctrl->overlap=%d\n", …)` —
    // the unported Verbose channel (the W5 ruling-5 class).

    // :1174-1178 — rotation before overlap removal
    if dim == 2 {
        pcp_rotate(n, dim, x);
    }
    if ctrl.rotation != 0.0 {
        rotate(n, dim, x, ctrl.rotation);
    }

    // :1181-1182 — remove_overlap: the once-per-process stub (the central
    // contract).  label_sizes NULL, overlap -1 — it records and continues.
    super::remove_overlap_stub(diag);

    // RETURN: :1185 — *ctrl = ctrl0
    *ctrl = ctrl0;
}

/// One level's kernel dispatch (:1133-1142).  `x` is the level's live
/// coordinate buffer (the caller keeps the finest level aliasing the
/// output array).
fn solve_at(
    dim: usize,
    grid: &Level,
    ctrl: &mut Ctrl,
    x: &mut [f64],
    flag: &mut i32,
    rng: &mut GlibcRand,
) {
    if ctrl.tscheme == QUAD_TREE_NONE {
        spring_electrical_embedding_slow(dim, &grid.a, ctrl, x, flag, rng);
    } else if ctrl.tscheme == QUAD_TREE_FAST
        || (ctrl.tscheme == QUAD_TREE_HYBRID && grid.a.m as i32 > QUAD_TREE_HYBRID_SIZE)
    {
        // :1136-1138 — the HYBRID Verbose note (m > 10) is the unported
        // trace channel in the W5 class
        spring_electrical_embedding_fast(dim, &grid.a, ctrl, x, flag, rng);
    } else {
        spring_electrical_embedding(dim, &grid.a, ctrl, x, flag, rng);
    }
}
