//! `lib/sfdpgen/spring_electrical.c` (1188 lines) — the three solver
use super::multilevel::{Level, multilevel_new};
use super::quadtree::QuadTree;
use super::sparse::{MINDIST, MatType, Matrix, distance, distance_cropped};
use crate::common::rng::GlibcRand;
use crate::layout::LayoutCtx;
pub(crate) const C: f64 = 0.2;
const QUADTREE_SIZE: usize = 45;
const BH: f64 = 0.6;
const TOL: f64 = 0.001;
const COOL: f64 = 0.90;
pub(crate) const AUTOP: f64 = -1.0001234;
pub(crate) const QUAD_TREE_HYBRID_SIZE: i32 = 10000;
pub(crate) const QUAD_TREE_NONE: i32 = 0;
pub(crate) const QUAD_TREE_NORMAL: i32 = 1;
pub(crate) const QUAD_TREE_FAST: i32 = 2;
pub(crate) const QUAD_TREE_HYBRID: i32 = 3;
pub(crate) const SMOOTHING_NONE: i32 = 0;
pub(crate) const SMOOTHING_STRESS_MAJORIZATION_GRAPH_DIST: i32 = 1;
pub(crate) const SMOOTHING_STRESS_MAJORIZATION_AVG_DIST: i32 = 2;
pub(crate) const SMOOTHING_STRESS_MAJORIZATION_POWER_DIST: i32 = 3;
pub(crate) const SMOOTHING_SPRING: i32 = 4;
pub(crate) const SMOOTHING_TRIANGLE: i32 = 5;
pub(crate) const SMOOTHING_RNG: i32 = 6;
pub(crate) const ERROR_NOT_SQUARE_MATRIX: i32 = -100;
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
    #[allow(
        dead_code,
        reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs"
    )]
    pub initial_scaling: f64,
    pub rotation: f64,
    pub edge_labeling_scheme: i32,
}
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
#[allow(
    dead_code,
    reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs"
)]
pub(crate) fn ctrl_print_anchor(ctrl: &Ctrl) {
    let _ = ctrl;
}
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
        OnedOptimizer {
            i,
            work: [0.0; MAX_I + 1],
            direction: OPT_INIT,
        }
    }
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
fn average_edge_length(a: &Matrix, dim: usize, coord: &[f64]) -> f64 {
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
fn set_leaves(x: &mut [f64], dim: usize, dist: f64, ang: f64, i: usize, j: usize) {
    x[dim * j] = ang.cos() * dist + x[dim * i];
    x[dim * j + 1] = ang.sin() * dist + x[dim * i + 1];
}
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
            const PAD: f64 = 0.1;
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
    let mut cell_force: Vec<Vec<f64>> = Vec::new();
    let mut qt: Option<QuadTree> = None;
    let mut iter = 0;
    let mut fnorm = 0.0f64;
    loop {
        iter += 1;
        let fnorm0 = fnorm;
        fnorm = 0.0;
        max_qtree_level = opt.get() as i32;
        let tree = qt.get_or_insert_with(|| {
            QuadTree::new_from_point_list(dim, &x[..dim * n], max_qtree_level)
        });
        tree.rebuild(dim, &x[..dim * n], max_qtree_level);
        tree.get_repulsive_force(&mut force, x, BH, p, kp, &mut counts, &mut cell_force);
        for i in 0..n {
            for j in a.ia[i]..a.ia[i + 1] {
                let jj = a.ja[j as usize] as usize;
                if jj == i {
                    continue;
                }
                let dist = distance(x, dim, i, jj);
                for kk in 0..dim {
                    force[i * dim + kk] -= crk * (x[i * dim + kk] - x[jj * dim + kk]) * dist;
                }
            }
        }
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
        opt.train(counts[0] + 0.85 * counts[1] + 3.3 * counts[2]);
        step = update_step(adaptive_cooling, step, fnorm, fnorm0);
        if !(step > TOL && (iter as f64) < maxiter) {
            break;
        }
    }
    if ctrl.beautify_leaves {
        beautify_leaves(dim, &a, x);
    }
    ctrl.max_qtree_level = max_qtree_level;
}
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
#[allow(
    unused_assignments,
    reason = "nsuper_avg/counts_avg reset per iteration (C :565-566)"
)]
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
                    qt = Some(QuadTree::new_from_point_list(
                        dim,
                        &x[..dim * n],
                        max_qtree_level,
                    ))
                }
            }
        }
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
                counts_avg += counts;
                nsuper_avg += nsuper as f64;
                for j in 0..nsuper {
                    let dist = distances[j].max(MINDIST);
                    for kk in 0..dim {
                        f[kk] += supernode_wgts[j] * kp * (x[i * dim + kk] - center[j * dim + kk])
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
            opt.train(5.0 * nsuper_avg + counts_avg);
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
        ctrl.max_qtree_level = max_qtree_level;
    }
}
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
    let mut qt: Option<QuadTree> = None;
    let mut center: Vec<f64> = Vec::new();
    let mut supernode_wgts: Vec<f64> = Vec::new();
    let mut distances: Vec<f64> = Vec::new();
    let mut iter = 0;
    let mut fnorm = 0.0f64;
    loop {
        iter += 1;
        let fnorm0 = fnorm;
        fnorm = 0.0;
        if use_qt {
            match qt.as_mut() {
                Some(tree) => tree.rebuild(dim, &x[..dim * n], max_qtree_level),
                None => {
                    qt = Some(QuadTree::new_from_point_list(
                        dim,
                        &x[..dim * n],
                        max_qtree_level,
                    ))
                }
            }
        }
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
            for j in id[i]..id[i + 1] {
                let jj = jd[j as usize] as usize;
                if jj == i {
                    continue;
                }
                let dist = distance_cropped(x, dim, i, jj);
                for kk in 0..dim {
                    if dist < dval[j as usize] {
                        f[kk] += 0.2
                            * crk
                            * (x[i * dim + kk] - x[jj * dim + kk])
                            * (dist - dval[j as usize])
                            * (dist - dval[j as usize])
                            / dist;
                    } else {
                        f[kk] -= 0.2
                            * crk
                            * (x[i * dim + kk] - x[jj * dim + kk])
                            * (dist - dval[j as usize])
                            * (dist - dval[j as usize])
                            / dist;
                    }
                }
            }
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
                        f[kk] += supernode_wgts[j] * kp * (x[i * dim + kk] - center[j * dim + kk])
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
#[expect(
    clippy::approx_constant,
    reason = "C :933 spells the truncated 3.14159/180 literal, not M_PI/180"
)]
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
pub(crate) fn multilevel_spring_electrical_embedding(
    dim: usize,
    a0: &Matrix,
    ctrl: &mut Ctrl,
    x: &mut [f64],
    label_sizes: Option<&[f64]>,
    flag: &mut i32,
    rng: &mut GlibcRand,
    _diag: &mut LayoutCtx,
) {
    let ctrl0 = *ctrl;
    let n = a0.n as usize;
    *flag = 0;
    if n == 0 || dim == 0 {
        return;
    }
    let mut probe = a0.clone();
    let is_sym = probe.is_symmetric(false);
    let mut a_owned = if !is_sym || a0.ty != MatType::Real {
        Matrix::get_real_adjacency_matrix_symmetrized(a0)
    } else {
        probe.remove_diagonal();
        probe
    };
    let a = &mut a_owned;
    let ladder: Vec<Level> = multilevel_new(a, ctrl.multilevels, rng);
    let mut cur = ladder.len() - 1;
    let mut xc: Vec<f64> = if cur == 0 {
        Vec::new()
    } else {
        vec![0.0; ladder[cur].n as usize * dim]
    };
    let plg = power_law_graph(a);
    if ctrl.p == AUTOP {
        ctrl.p = -1.0;
        if plg {
            ctrl.p = -1.8;
        }
    }
    loop {
        let grid = &ladder[cur];
        if cur == 0 {
            solve_at(dim, grid, ctrl, x, flag, rng);
        } else {
            solve_at(dim, grid, ctrl, &mut xc, flag, rng);
        }
        if cur == 0 {
            break;
        }
        if *flag != 0 {
            return;
        }
        let p = grid.p.clone().expect("a coarser level carries P");
        let next = cur - 1;
        let grid_next = &ladder[next];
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
        ctrl.random_start = false;
        ctrl.k *= 0.75;
        ctrl.adaptive_cooling = false;
        ctrl.step = 0.1;
        cur = next;
    }
    super::postprocess::post_process_smoothing(dim, a, ctrl, x, rng);
    if dim == 2 {
        pcp_rotate(n, dim, x);
    }
    if ctrl.rotation != 0.0 {
        rotate(n, dim, x, ctrl.rotation);
    }
    crate::layout::neato::overlap::remove_overlap(
        dim,
        &*a,
        x,
        label_sizes,
        ctrl.overlap,
        ctrl.initial_scaling,
        ctrl.do_shrinking,
        rng,
    );
    *ctrl = ctrl0;
}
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
        spring_electrical_embedding_fast(dim, &grid.a, ctrl, x, flag, rng);
    } else {
        spring_electrical_embedding(dim, &grid.a, ctrl, x, flag, rng);
    }
}
