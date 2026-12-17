//! `lib/sfdpgen/Multilevel.c` (306 lines) plus `lib/util/random.c`'s
use super::sparse::Matrix;
use crate::common::rng::GlibcRand;
pub(crate) const MAX_CLUSTER_SIZE: usize = 4;
const MINSIZE: i32 = 4;
const MIN_COARSEN_FACTOR: f64 = 0.75;
pub(crate) struct Level {
    pub level: i32,
    pub n: i32,
    pub a: Matrix,
    pub p: Option<Matrix>,
    pub r: Option<Matrix>,
}
fn random_small(rng: &mut GlibcRand, bound: usize) -> usize {
    debug_assert!(bound > 0);
    let rand_max: u32 = 2147483647;
    let discard_threshold = (rand_max.wrapping_add(1) % bound as u32) as i64;
    loop {
        let r = rng.rand() as i64;
        if r <= 2147483647 - discard_threshold {
            return (r as usize) % bound;
        }
    }
}
fn gv_random(rng: &mut GlibcRand, bound: usize) -> usize {
    debug_assert!(bound > 0 && bound <= 2147483647);
    random_small(rng, bound)
}
pub(crate) fn gv_permutation(rng: &mut GlibcRand, bound: usize) -> Vec<usize> {
    if bound == 0 {
        return Vec::new();
    }
    let mut p: Vec<usize> = (0..bound).collect_vec();
    let mut i = bound - 1;
    while i > 0 {
        let j = gv_random(rng, i + 1);
        p.swap(i, j);
        i -= 1;
    }
    p
}
fn maximal_independent_edge_set(a: &Matrix, rng: &mut GlibcRand) -> (Vec<i32>, Vec<i32>, usize) {
    let m = a.m;
    debug_assert!(a.is_pattern_symmetric || a.is_symmetric);
    debug_assert!(a.ty == super::sparse::MatType::Real);
    let mut cluster = vec![0i32; m];
    let mut clusterp = vec![0i32; m + 1];
    const MATCHED: usize = usize::MAX;
    let mut matched: Vec<usize> = (0..m).collect_vec();
    let (super_nodes, superp, nsuper) = a.decompose_to_supervariables();
    let mut ncluster: usize = 0;
    let mut nz: usize = 0;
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
                nz0 = nz;
            }
        }
        if nz > nz0 {
            ncluster += 1;
            clusterp[ncluster] = nz as i32;
        }
    }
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
fn coarsen_internal(a: &Matrix, rng: &mut GlibcRand) -> Option<(Matrix, Matrix, Matrix)> {
    let n = a.m;
    let (cluster, clusterp, ncluster) = maximal_independent_edge_set(a, rng);
    let nc = ncluster as i32;
    if nc == n as i32 || nc < MINSIZE {
        return None;
    }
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
    let mut ca = Matrix::multiply3(&r, a, &p);
    let mut r = r;
    r.divide_row_by_degree();
    ca.is_symmetric = true;
    ca.is_pattern_symmetric = true;
    ca.remove_diagonal();
    Some((ca, p, r))
}
fn coarsen(a0: &Matrix, rng: &mut GlibcRand) -> Option<(Matrix, Matrix, Matrix)> {
    let n = a0.n as i32;
    let mut a: Matrix = a0.clone();
    let mut acc: Option<(Matrix, Matrix, Matrix)> = None;
    loop {
        let Some((ca, p0, r0)) = coarsen_internal(&a, rng) else {
            return acc;
        };
        let p = match acc.as_ref() {
            Some((_, pp, _)) => Matrix::multiply(pp, &p0),
            None => p0,
        };
        let r = match acc.as_ref() {
            Some((_, _, rr)) => Matrix::multiply(&r0, rr),
            None => r0,
        };
        let nc = ca.n;
        a = ca;
        acc = Some((a.clone(), p, r));
        if !((nc as f64) > MIN_COARSEN_FACTOR * n as f64) {
            return acc;
        }
    }
}
pub(crate) fn multilevel_new(a0: &Matrix, maxlevel: i32, rng: &mut GlibcRand) -> Vec<Level> {
    let mut ladder: Vec<Level> = vec![Level {
        level: 0,
        n: a0.n,
        a: a0.clone(),
        p: None,
        r: None,
    }];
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
        last.r = Some(r);
        let next_level = last.level + 1;
        let n = ca.m as i32;
        ladder.push(Level {
            level: next_level,
            n,
            a: ca,
            p: Some(p),
            r: None,
        });
    }
    ladder
}
use crate::common::iter::IteratorExt as _;
