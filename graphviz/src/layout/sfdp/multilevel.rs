//! `lib/sfdpgen/Multilevel.c` (306 lines) plus `lib/util/random.c`'s
//! permutation — the coarsening ladder (W8).
//!
//! # The R4 pre-srand shuffle (load-bearing)
//!
//! `Multilevel_new` → `Multilevel_establish` → `Multilevel_coarsen` →
//! `maximal_independent_edge_set_heavest_edge_pernode_supernodes_first`
//! (Multilevel.c:104) calls `gv_permutation(m)`, whose Fisher-Yates draws
//! `gv_random(i+1)` → `rand()` (util/random.c:36-59's rejection sampler)
//! on the glibc process-start stream — BEFORE the solver's first
//! `srand(123)`.  The stream state is `srand(1)` (the implicit seed); the
//! port consumes the engine's LOCAL process-`rand()` copy (the neato
//! engine's ProcessStreams shape), which is exactly that state at entry
//! (sfdp.allium SfdpRngStreamOrder, controller ruling R4).
//!
//! The ladder is a `Vec<Level>` (0 = finest): C's `cgrid->P` lives on the
//! COARSER level (establish's `cgrid->P = P`, Multilevel.c:278) and
//! `grid->R` on the FINER one (:279), which the solve loop reads as
//! `P = grid->P; grid = grid->prev` (spring_electrical.c:1148-1155).

#![allow(dead_code)] // the landed-ahead module allowance, dropped at the wave close

use super::sparse::Matrix;
use crate::common::rng::GlibcRand;

/// Multilevel.h:29.
pub(crate) const MAX_CLUSTER_SIZE: usize = 4;
/// Multilevel.c:23.
const MINSIZE: i32 = 4;
/// Multilevel.c:24.
const MIN_COARSEN_FACTOR: f64 = 0.75;

/// One `struct Multilevel_struct` (Multilevel.h:18-27) as a ladder entry.
pub(crate) struct Level {
    pub level: i32,
    pub n: i32,
    pub a: Matrix,
    /// the coarser level's restriction operator (`cgrid->P`).
    pub p: Option<Matrix>,
    /// this level's prolongation base (`grid->R`).
    pub r: Option<Matrix>,
}

/// `random_small` (util/random.c:36-59): rejection-sampled `rand() % bound`
/// against the last-partial-chunk threshold.  RAND_MAX = 2147483647.
fn random_small(rng: &mut GlibcRand, bound: usize) -> usize {
    debug_assert!(bound > 0);
    let rand_max: u32 = 2147483647;
    // :50-51 — RAND_MAX - ((unsigned)(RAND_MAX + 1) % bound)
    let discard_threshold = (rand_max.wrapping_add(1) % bound as u32) as i64;
    loop {
        let r = rng.rand() as i64;
        if r <= 2147483647 - discard_threshold {
            return (r as usize) % bound;
        }
    }
}

/// `gv_random` (util/random.c:85-96) — every bound on this engine's paths
/// is a node count, far below RAND_MAX, so the u64 arm is unreachable.
fn gv_random(rng: &mut GlibcRand, bound: usize) -> usize {
    debug_assert!(bound > 0 && bound <= 2147483647);
    random_small(rng, bound)
}

/// `gv_permutation` (util/random.c:15-33): the Fisher-Yates shuffle over
/// {0..bound-1}, drawing gv_random(i+1) from i = bound-1 down to 1.
pub(crate) fn gv_permutation(rng: &mut GlibcRand, bound: usize) -> Vec<usize> {
    if bound == 0 {
        return Vec::new();
    }
    let mut p: Vec<usize> = (0..bound).collect();
    let mut i = bound - 1;
    while i > 0 {
        let j = gv_random(rng, i + 1);
        p.swap(i, j);
        i -= 1;
    }
    p
}

/// `maximal_independent_edge_set_heavest_edge_pernode_supernodes_first`
/// (Multilevel.c:58-146): the supernode-first chunking, then the
/// max-weight matching in PERMUTATION order, then singletons.  Returns
/// (cluster, clusterp, ncluster) — the cluster CSR.
fn maximal_independent_edge_set(
    a: &Matrix,
    rng: &mut GlibcRand,
) -> (Vec<i32>, Vec<i32>, usize) {
    let m = a.m;
    debug_assert!(a.is_pattern_symmetric || a.is_symmetric);
    debug_assert!(a.ty == super::sparse::MatType::Real);
    let mut cluster = vec![0i32; m];
    let mut clusterp = vec![0i32; m + 1];
    // matched[i] == i means unmatched (C's sentinel is SIZE_MAX)
    const MATCHED: usize = usize::MAX;
    let mut matched: Vec<usize> = (0..m).collect();

    // :83 — the supernode decomposition
    let (super_nodes, superp, nsuper) = a.decompose_to_supervariables();

    let mut ncluster: usize = 0;
    let mut nz: usize = 0;

    // :90-102 — the size>1 supernodes, chunked at MAX_CLUSTER_SIZE
    for i in 0..nsuper {
        if superp[i + 1] - superp[i] <= 1 {
            continue;
        }
        let mut nz0 = clusterp[ncluster] as usize;
        for j in superp[i]..superp[i + 1] {
            let node = super_nodes[j as usize] as usize;
            matched[node] = MATCHED;
            cluster[nz] = node as i32;
            nz += 1;
            if nz - nz0 >= MAX_CLUSTER_SIZE {
                ncluster += 1;
                clusterp[ncluster] = nz as i32;
                // :114 — nz0 rides along (a supernode larger than
                // MAX_CLUSTER_SIZE chunks into ceil(size/4) clusters; the
                // missing reset spawned an empty cluster per extra member)
                nz0 = nz;
            }
        }
        if nz > nz0 {
            ncluster += 1;
            clusterp[ncluster] = nz as i32;
        }
    }

    // :104-131 — the matching, in PERMUTATION order (the R4 shuffle)
    let p = gv_permutation(rng, m);
    for &i in p.iter() {
        if matched[i] == MATCHED {
            continue;
        }
        let mut first = true;
        let mut amax = 0.0f64;
        let mut jamax = 0usize;
        for j in a.ia[i]..a.ia[i + 1] {
            let jj = a.ja[j as usize] as usize;
            if jj == i {
                continue;
            }
            if matched[jj] != MATCHED && matched[i] != MATCHED {
                if first {
                    amax = a.a[j as usize];
                    jamax = jj;
                    first = false;
                } else if a.a[j as usize] > amax {
                    amax = a.a[j as usize];
                    jamax = jj;
                }
            }
        }
        if !first {
            matched[jamax] = MATCHED;
            matched[i] = MATCHED;
            cluster[nz] = i as i32;
            cluster[nz + 1] = jamax as i32;
            nz += 2;
            ncluster += 1;
            clusterp[ncluster] = nz as i32;
        }
    }

    // :133-138 — the singletons
    for i in 0..m {
        if matched[i] == i {
            cluster[nz] = i as i32;
            nz += 1;
            ncluster += 1;
            clusterp[ncluster] = nz as i32;
        }
    }

    (cluster, clusterp, ncluster)
}

/// `Multilevel_coarsen_internal` (Multilevel.c:148-204): one matching
/// round; `None` when the coarsening floor is reached (nc == n ||
/// nc < minsize, :165).
fn coarsen_internal(a: &Matrix, rng: &mut GlibcRand) -> Option<(Matrix, Matrix, Matrix)> {
    let n = a.m;
    let (cluster, clusterp, ncluster) = maximal_independent_edge_set(a, rng);
    let nc = ncluster as i32;
    if nc == n as i32 || nc < MINSIZE {
        return None;
    }
    // :172-184 — P in coordinate form (cluster node → cluster id), values 1
    let mut irn = vec![0i32; n];
    let mut jcn = vec![0i32; n];
    let val = vec![1.0f64; n];
    let mut nzc = 0usize;
    for i in 0..ncluster {
        for j in clusterp[i]..clusterp[i + 1] {
            debug_assert!(clusterp[i + 1] > clusterp[i]);
            irn[nzc] = cluster[j as usize];
            jcn[nzc] = i as i32;
            nzc += 1;
        }
    }
    debug_assert_eq!(nzc, n);
    let p = Matrix::from_coordinate_arrays(&irn, &jcn, &val, n, nc);
    let r = p.transpose();
    // :189-195 — cA = R·A·P; R row-normalized; cA symmetric-flagged, then
    // the diagonal drops
    let mut ca = Matrix::multiply3(&r, a, &p);
    let mut r = r;
    r.divide_row_by_degree();
    ca.is_symmetric = true;
    ca.is_pattern_symmetric = true;
    ca.remove_diagonal();
    Some((ca, p, r))
}

/// `Multilevel_coarsen` (Multilevel.c:206-243): coarsen one level's worth
/// — possibly SEVERAL composed rounds, until the reduction factor clears.
/// The factor compares against the ORIGINAL level size `n` (fixed at
/// :213, before the loop — not the shrinking intermediate).  P composes
/// old∘new, R composes new∘old (:224-231).  Returns the (cA, P, R) triple
/// or `None` at the floor.
fn coarsen(a0: &Matrix, rng: &mut GlibcRand) -> Option<(Matrix, Matrix, Matrix)> {
    // C's do-while (:213-243) KEEPS the last successful round: when a
    // later internal round fails (its local cA0 goes NULL), the outer
    // *cA/*P/*R still hold the previous round's triple — the failure only
    // ends the loop, it does not discard the coarsening done so far.  A
    // failure on the FIRST round is the only true None (nothing ever
    // landed in *cA).
    let n = a0.n as i32;
    let mut a: Matrix = a0.clone();
    let mut acc: Option<(Matrix, Matrix, Matrix)> = None;
    loop {
        let Some((ca, p0, r0)) = coarsen_internal(&a, rng) else {
            return acc; // :223 — a failed round ends the loop, acc survives
        };
        // :228-235 — compose the round into the running operators
        let p = match acc.as_ref() {
            Some((_, pp, _)) => Matrix::multiply(pp, &p0),
            None => p0,
        };
        let r = match acc.as_ref() {
            Some((_, _, rr)) => Matrix::multiply(&r0, rr),
            None => r0,
        };
        let nc = ca.n;
        a = ca; // :240
        acc = Some((a.clone(), p, r));
        if !((nc as f64) > MIN_COARSEN_FACTOR * n as f64) {
            return acc;
        }
    }
}

/// `Multilevel_new` + `Multilevel_establish` (Multilevel.c:284-297,
/// :250-282): the ladder 0..=L.  `Multilevel_new`'s symmetry re-check
/// (:290-292) short-circuits on the cached flag — the caller's matrix is
/// already the symmetrized adjacency — so `a0` is the level-0 A itself.
pub(crate) fn multilevel_new(a0: &Matrix, maxlevel: i32, rng: &mut GlibcRand) -> Vec<Level> {
    let mut ladder: Vec<Level> = vec![Level {
        level: 0,
        n: a0.n,
        a: a0.clone(),
        p: None,
        r: None,
    }];
    // Multilevel_establish: coarsen while `grid->level < maxlevel - 1`
    loop {
        let level = ladder.last().unwrap().level;
        if level >= maxlevel - 1 {
            break;
        }
        let a = ladder.last().unwrap().a.clone();
        let Some((ca, p, r)) = coarsen(&a, rng) else {
            break;
        };
        let last = ladder.last_mut().unwrap();
        last.r = Some(r); // :279 — R lives on the FINER level
        let next_level = last.level + 1;
        let n = ca.m as i32;
        ladder.push(Level {
            level: next_level,
            n,
            a: ca,
            p: Some(p), // :278 — P lives on the COARSER level
            r: None,
        });
    }
    ladder
}
