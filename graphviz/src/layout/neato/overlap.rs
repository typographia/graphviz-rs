//! `lib/neatogen/overlap.c` (GTS/SFDP branch) plus the exact 2-D
//! orientation/incircle predicates used by the GTS Delaunay port.
use crate::common::ordered::OrderedSet;
use crate::common::rng::GlibcRand;
#[cfg(not(target_family = "wasm"))]
#[cfg_attr(not(feature = "tool-gvmap"), allow(unused_imports))]
pub(crate) use crate::gts::delaunay_triangles;
pub(crate) use crate::gts::mk_surface;
use crate::layout::sfdp::postprocess::{Smoother, stress_smoother_smooth};
use crate::layout::sfdp::sparse::{Matrix, distance};
const MACHINEACC: f64 = 1.0e-16;
#[derive(Clone, Copy)]
struct ScanPoint {
    node: i32,
    x: f64,
    status: i32,
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct ScanKey {
    x: u64,
    node: i32,
}
impl ScanKey {
    fn new(x: f64, node: i32) -> ScanKey {
        let x = if x == 0.0 { 0.0f64 } else { x };
        let mut bits = x.to_bits();
        if bits >> 63 != 0 {
            bits = !bits;
        } else {
            bits |= 1 << 63;
        }
        ScanKey { x: bits, node }
    }
}
impl PartialOrd for ScanKey {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for ScanKey {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        self.x.cmp(&o.x).then_with(|| self.node.cmp(&o.node))
    }
}
fn two_sum(a: f64, b: f64) -> (f64, f64) {
    let x = a + b;
    let bvirt = x - a;
    let avirt = x - bvirt;
    let bround = b - bvirt;
    let around = a - avirt;
    (x, around + bround)
}
fn fast_two_sum(a: f64, b: f64) -> (f64, f64) {
    let x = a + b;
    let bvirt = x - a;
    (x, b - bvirt)
}
fn two_diff(a: f64, b: f64) -> (f64, f64) {
    let x = a - b;
    let bvirt = a - x;
    let avirt = x + bvirt;
    let bround = bvirt - b;
    let around = a - avirt;
    (x, around + bround)
}
fn split(a: f64) -> (f64, f64) {
    let c = 134217729.0 * a;
    let abig = c - a;
    let ahi = c - abig;
    (ahi, a - ahi)
}
fn two_product(a: f64, b: f64) -> (f64, f64) {
    let x = a * b;
    let (ahi, alo) = split(a);
    let (bhi, blo) = split(b);
    let err1 = x - ahi * bhi;
    let err2 = err1 - alo * bhi;
    let err3 = err2 - ahi * blo;
    (x, alo * blo - err3)
}
fn exp2(x: f64, y: f64) -> Vec<f64> {
    if y == 0.0 {
        vec![x]
    } else if x == 0.0 {
        vec![y]
    } else {
        vec![y, x]
    }
}
fn grow_expansion(e: &[f64], b: f64) -> Vec<f64> {
    let mut h = Vec::with_capacity(e.len() + 1);
    let mut q = b;
    for &ei in e {
        let (qn, hh) = two_sum(ei, q);
        if hh != 0.0 {
            h.push(hh);
        }
        q = qn;
    }
    if q != 0.0 || h.is_empty() {
        h.push(q);
    }
    h
}
fn expansion_sum(e: &[f64], f: &[f64]) -> Vec<f64> {
    let mut h = e.to_vec();
    for &fi in f {
        if fi == 0.0 {
            continue;
        }
        h = grow_expansion(&h, fi);
    }
    h
}
fn scale_expansion(e: &[f64], b: f64) -> Vec<f64> {
    let mut h = Vec::with_capacity(e.len() * 2);
    let (q, hh) = two_product(e[0], b);
    if hh != 0.0 {
        h.push(hh);
    }
    let mut q = q;
    for &enow in &e[1..] {
        let (p1, p0) = two_product(enow, b);
        let (sum, hh) = two_sum(q, p0);
        if hh != 0.0 {
            h.push(hh);
        }
        let (qn, hh) = fast_two_sum(p1, sum);
        if hh != 0.0 {
            h.push(hh);
        }
        q = qn;
    }
    if q != 0.0 || h.is_empty() {
        h.push(q);
    }
    h
}
fn expansion_product(e: &[f64], f: &[f64]) -> Vec<f64> {
    let mut res = vec![0.0];
    for &fi in f {
        if fi == 0.0 {
            continue;
        }
        let part = scale_expansion(e, fi);
        res = expansion_sum(&res, &part);
    }
    res
}
fn expansion_neg(e: &[f64]) -> Vec<f64> {
    scale_expansion(e, -1.0)
}
fn expansion_diff(e: &[f64], f: &[f64]) -> Vec<f64> {
    expansion_sum(e, &expansion_neg(f))
}
fn expansion_sign(e: &[f64]) -> i8 {
    for &v in e.iter().rev() {
        if v > 0.0 {
            return 1;
        }
        if v < 0.0 {
            return -1;
        }
    }
    0
}
fn diff_coord(a: f64, b: f64) -> Vec<f64> {
    let (x, y) = two_diff(a, b);
    exp2(x, y)
}
pub(crate) fn orient_sign(ax: f64, ay: f64, bx: f64, by: f64, cx: f64, cy: f64) -> i8 {
    let detleft = (ax - cx) * (by - cy);
    let detright = (ay - cy) * (bx - cx);
    let det = detleft - detright;
    let detsum = detleft.abs() + detright.abs();
    if det.abs() > 1.0e-12 * detsum && det != 0.0 {
        return if det > 0.0 { 1 } else { -1 };
    }
    let acx = diff_coord(ax, cx);
    let bcy = diff_coord(by, cy);
    let acy = diff_coord(ay, cy);
    let bcx = diff_coord(bx, cx);
    let l = expansion_product(&acx, &bcy);
    let r = expansion_product(&acy, &bcx);
    expansion_sign(&expansion_diff(&l, &r))
}
pub(crate) fn incircle_sign(
    ax: f64,
    ay: f64,
    bx: f64,
    by: f64,
    cx: f64,
    cy: f64,
    dx: f64,
    dy: f64,
) -> i8 {
    let adx = ax - dx;
    let ady = ay - dy;
    let bdx = bx - dx;
    let bdy = by - dy;
    let cdx = cx - dx;
    let cdy = cy - dy;
    let alift = adx * adx + ady * ady;
    let blift = bdx * bdx + bdy * bdy;
    let clift = cdx * cdx + cdy * cdy;
    let det = alift * (bdx * cdy - cdx * bdy)
        + blift * (cdx * ady - adx * cdy)
        + clift * (adx * bdy - bdx * ady);
    let perm = (bdx * cdy).abs() * alift
        + (cdx * bdy).abs() * alift
        + (cdx * ady).abs() * blift
        + (adx * cdy).abs() * blift
        + (adx * bdy).abs() * clift
        + (bdx * ady).abs() * clift;
    if det.abs() > 1.0e-12 * perm && det != 0.0 {
        return if det > 0.0 { 1 } else { -1 };
    }
    let eadx = diff_coord(ax, dx);
    let eady = diff_coord(ay, dy);
    let ebdx = diff_coord(bx, dx);
    let ebdy = diff_coord(by, dy);
    let ecdx = diff_coord(cx, dx);
    let ecdy = diff_coord(cy, dy);
    let al = expansion_sum(
        &expansion_product(&eadx, &eadx),
        &expansion_product(&eady, &eady),
    );
    let bl = expansion_sum(
        &expansion_product(&ebdx, &ebdx),
        &expansion_product(&ebdy, &ebdy),
    );
    let cl = expansion_sum(
        &expansion_product(&ecdx, &ecdx),
        &expansion_product(&ecdy, &ecdy),
    );
    let t1 = expansion_diff(
        &expansion_product(&ebdx, &ecdy),
        &expansion_product(&ecdx, &ebdy),
    );
    let t2 = expansion_diff(
        &expansion_product(&ecdx, &eady),
        &expansion_product(&eadx, &ecdy),
    );
    let t3 = expansion_diff(
        &expansion_product(&eadx, &ebdy),
        &expansion_product(&ebdx, &eady),
    );
    let det = expansion_sum(
        &expansion_sum(&expansion_product(&al, &t1), &expansion_product(&bl, &t2)),
        &expansion_product(&cl, &t3),
    );
    expansion_sign(&det)
}
pub(crate) fn call_tri(m: usize, x: &[f64]) -> Matrix {
    let mut irn: Vec<i32> = Vec::new();
    let mut jcn: Vec<i32> = Vec::new();
    let mut val: Vec<f64> = Vec::new();
    if m > 2 {
        let xs: Vec<f64> = (0..m).map_collect(|i| x[i * 2]);
        let ys: Vec<f64> = (0..m).map_collect(|i| x[i * 2 + 1]);
        for (a, b) in crate::gts::delaunay_edges(&xs, &ys) {
            irn.push(a);
            jcn.push(b);
            val.push(1.0);
        }
    }
    if m == 2 {
        irn.push(0);
        jcn.push(1);
        val.push(1.0);
    }
    for i in 0..m {
        irn.push(i as i32);
        jcn.push(i as i32);
        val.push(1.0);
    }
    let mm = m.max(1);
    let mut b = Matrix::from_coordinate_arrays(&irn, &jcn, &val, mm, mm as i32);
    let mut out = b.symmetrize(false);
    if m == 0 {
        out.nz = 0;
    }
    out
}
pub(crate) fn call_tri2(m: usize, dim: usize, xx: &[f64]) -> Matrix {
    let xs: Vec<f64> = (0..m).map_collect(|i| xx[i * dim]);
    let ys: Vec<f64> = (0..m).map_collect(|i| xx[i * dim + 1]);
    let adj = crate::gts::ug_graph(&xs, &ys);
    let mut irn: Vec<i32> = Vec::new();
    let mut jcn: Vec<i32> = Vec::new();
    let mut val: Vec<f64> = Vec::new();
    for i in 0..m {
        for j in 1..adj[i].len() {
            irn.push(i as i32);
            jcn.push(adj[i][j] as i32);
            val.push(1.0);
        }
    }
    for i in 0..m {
        irn.push(i as i32);
        jcn.push(i as i32);
        val.push(1.0);
    }
    let mm = m.max(1);
    let mut b = Matrix::from_coordinate_arrays(&irn, &jcn, &val, mm, mm as i32);
    let mut out = b.symmetrize(false);
    if m == 0 {
        out.nz = 0;
    }
    out
}
fn get_overlap_graph(
    dim: usize,
    n: usize,
    x: &[f64],
    width: &[f64],
    check_overlap_only: bool,
) -> Matrix {
    let mut pts: Vec<ScanPoint> = Vec::with_capacity(2 * n);
    for i in 0..n {
        pts.push(ScanPoint {
            node: i as i32,
            x: x[i * dim] - width[i * dim],
            status: 0,
        });
        pts.push(ScanPoint {
            node: (i + n) as i32,
            x: x[i * dim] + width[i * dim],
            status: 1,
        });
    }
    crate::common::sort::sort_by(&mut pts, &mut |a, b| {
        if a.x > b.x {
            std::cmp::Ordering::Greater
        } else if a.x < b.x {
            std::cmp::Ordering::Less
        } else if a.node > b.node {
            std::cmp::Ordering::Greater
        } else if a.node < b.node {
            std::cmp::Ordering::Less
        } else {
            std::cmp::Ordering::Equal
        }
    });
    let mut y_open = vec![0.0f64; n];
    let mut y_close = vec![0.0f64; n];
    for i in 0..n {
        y_open[i] = x[i * dim + 1] - width[i * dim + 1];
        y_close[i] = x[i * dim + 1] + width[i * dim + 1];
    }
    let mut tree: OrderedSet<ScanKey> = OrderedSet::new();
    let mut irn: Vec<i32> = Vec::new();
    let mut jcn: Vec<i32> = Vec::new();
    let mut val: Vec<f64> = Vec::new();
    let mut stop = false;
    for sp in &pts {
        let k = (sp.node as usize) % n;
        if sp.status == 0 {
            tree.insert(ScanKey::new(y_open[k], k as i32));
            tree.insert(ScanKey::new(y_close[k], k as i32));
        } else {
            let bsta = y_open[k];
            let bsto = y_close[k];
            let ck = ScanKey::new(y_close[k], k as i32);
            let preds: Vec<ScanKey> = tree.before(&ck).rev().copied_collect();
            for pk in preds {
                let neighbor = (pk.node as usize) % n;
                if neighbor != k {
                    let bbsta = y_open[neighbor];
                    let bbsto = y_close[neighbor];
                    if (0.5 * (bsta + bsto) - 0.5 * (bbsta + bbsto)).abs()
                        < 0.5 * (bsto - bsta) + 0.5 * (bbsto - bbsta)
                    {
                        irn.push(neighbor as i32);
                        jcn.push(k as i32);
                        val.push(1.0);
                        if check_overlap_only {
                            stop = true;
                            break;
                        }
                    }
                }
            }
            tree.remove(&ck);
            if stop {
                break;
            }
        }
    }
    let mm = n.max(1);
    let mut b = if irn.is_empty() {
        // C's SparseMatrix_new/from_coordinate_format of an empty coordinate
        // matrix is a 1x? no-entry matrix; callers add it or test nz == 0.
        Matrix::new(mm, mm as i32, 0, crate::layout::sfdp::sparse::MatType::Real)
    } else {
        Matrix::from_coordinate_arrays(&irn, &jcn, &val, mm, mm as i32)
    };
    let mut out = b.symmetrize(false);
    if n == 0 {
        out.nz = 0;
    }
    out
}
fn scale_coord(dim: usize, m: usize, x: &mut [f64], scale: f64) {
    for v in x.iter_mut().take(dim * m) {
        *v *= scale;
    }
}
fn overlap_scaling(
    dim: usize,
    m: usize,
    x: &mut [f64],
    width: &[f64],
    mut scale_sta: f64,
    mut scale_sto: f64,
    epsilon: f64,
    maxiter: i32,
) {
    let two = 2.0f64;
    if scale_sta <= 0.0 {
        scale_sta = 0.0;
    } else {
        scale_coord(dim, m, x, scale_sta);
        if get_overlap_graph(dim, m, x, width, true).nz == 0 {
            return;
        }
        scale_coord(dim, m, x, 1.0 / scale_sta);
    }
    if scale_sto < 0.0 {
        if scale_sta == 0.0 {
            scale_sto = epsilon;
        } else {
            scale_sto = scale_sta;
        }
        scale_coord(dim, m, x, scale_sto);
        loop {
            scale_sto *= two;
            scale_coord(dim, m, x, two);
            if get_overlap_graph(dim, m, x, width, true).nz == 0 {
                break;
            }
        }
        scale_coord(dim, m, x, 1.0 / scale_sto);
    }
    let mut scale_best = scale_sto;
    let mut iter = 0i32;
    while {
        let t = iter;
        iter += 1;
        t < maxiter
    } && scale_sto - scale_sta > epsilon
    {
        let scale = 0.5 * (scale_sta + scale_sto);
        scale_coord(dim, m, x, scale);
        let nz = get_overlap_graph(dim, m, x, width, true).nz;
        scale_coord(dim, m, x, 1.0 / scale);
        if nz > 0 {
            scale_sta = scale;
        } else {
            scale_best = scale;
            scale_sto = scale;
        }
    }
    scale_coord(dim, m, x, scale_best);
}
fn ideal_distance_avoid_overlap(
    dim: usize,
    a: &mut Matrix,
    x: &[f64],
    width: &[f64],
    tmax: &mut f64,
    tmin: &mut f64,
) {
    *tmax = 0.0;
    *tmin = 1.0e10;
    for i in 0..a.m {
        for j in a.ia[i]..a.ia[i + 1] {
            let jj = a.ja[j as usize] as usize;
            if jj == i {
                continue;
            }
            let j = j as usize;
            let dist = distance(x, dim, i, jj);
            let dx = (x[i * dim] - x[jj * dim]).abs();
            let dy = (x[i * dim + 1] - x[jj * dim + 1]).abs();
            let wx = width[i * dim] + width[jj * dim];
            let wy = width[i * dim + 1] + width[jj * dim + 1];
            if dx < MACHINEACC * wx && dy < MACHINEACC * wy {
                a.a[j] = wx.hypot(wy);
                *tmax = 2.0;
            } else {
                let mut t = if dx < MACHINEACC * wx {
                    wy / dy
                } else if dy < MACHINEACC * wy {
                    wx / dx
                } else {
                    (wx / dx).min(wy / dy)
                };
                if t > 1.0 {
                    t = t.max(1.001);
                }
                *tmax = tmax.max(t);
                *tmin = tmin.min(t);
                let t = t.min(1.5).max(1.0);
                a.a[j] = if t > 1.0 { t * dist } else { -t * dist };
            }
        }
    }
}
fn scale_to_edge_length(dim: usize, a: &Matrix, x: &mut [f64], avg_label_size: f64) {
    let dist = average_edge_length(a, dim, x);
    let dist = avg_label_size / dist.max(MACHINEACC);
    for v in x.iter_mut().take(dim * a.m) {
        *v *= dist;
    }
}
fn average_edge_length(a: &Matrix, dim: usize, coord: &[f64]) -> f64 {
    let total = a.ia[a.m];
    if total == 0 {
        return 1.0;
    }
    let mut dist = 0.0f64;
    for i in 0..a.m {
        for j in a.ia[i]..a.ia[i + 1] {
            let jj = a.ja[j as usize] as usize;
            let mut d = 0.0;
            let xj = coord[dim * jj];
            for k in 0..dim {
                let t = coord[dim * i + k] - xj;
                d += t * t;
            }
            dist += d.sqrt();
        }
    }
    dist / total as f64
}
pub(crate) fn prism_adjust(
    n: usize,
    edges: &[(usize, usize, f64)],
    sizes: &[f64],
    positions: &mut [f64],
    ntry: i32,
    scaling: f64,
    do_shrinking: bool,
    rng: &mut GlibcRand,
) {
    if n == 0 {
        return;
    }
    let mut irn: Vec<i32> = Vec::with_capacity(edges.len());
    let mut jcn: Vec<i32> = Vec::with_capacity(edges.len());
    let mut val: Vec<f64> = Vec::with_capacity(edges.len());
    for &(t, h, w) in edges {
        irn.push(t as i32);
        jcn.push(h as i32);
        val.push(w);
    }
    let mut a0 = Matrix::from_coordinate_arrays(&irn, &jcn, &val, n, n as i32);
    let mut a = if !a0.is_symmetric(false) || a0.ty != crate::layout::sfdp::sparse::MatType::Real {
        Matrix::get_real_adjacency_matrix_symmetrized(&a0)
    } else {
        a0.remove_diagonal();
        a0
    };
    remove_overlap(
        2,
        &a,
        positions,
        Some(sizes),
        ntry,
        scaling,
        do_shrinking,
        rng,
    );
    let _ = &mut a;
}
pub(crate) fn remove_overlap(
    dim: usize,
    a: &Matrix,
    x: &mut [f64],
    label_sizes: Option<&[f64]>,
    ntry: i32,
    initial_scaling: f64,
    do_shrinking: bool,
    rng: &mut GlibcRand,
) {
    let Some(label_sizes) = label_sizes else {
        return;
    };
    let m = a.m;
    if m == 0 {
        return;
    }
    if initial_scaling < 0.0 {
        let mut avg_label_size = 0.0;
        for i in 0..m {
            avg_label_size += label_sizes[i * dim] + label_sizes[i * dim + 1];
        }
        avg_label_size /= m as f64;
        scale_to_edge_length(dim, a, x, -initial_scaling * avg_label_size);
    } else if initial_scaling > 0.0 {
        scale_to_edge_length(dim, a, x, initial_scaling);
    }
    if ntry == 0 {
        return;
    }
    let mut neighborhood_only = true;
    let mut shrink = false;
    for _ in 0..ntry {
        let mut b = call_tri(m, x);
        if !neighborhood_only {
            let c = get_overlap_graph(dim, m, x, label_sizes, false);
            b = Matrix::add(&b, &c);
        }
        let mut lwd = b.copy();
        let mut max_overlap = 0.0f64;
        let mut min_overlap = 0.0f64;
        ideal_distance_avoid_overlap(
            dim,
            &mut lwd,
            x,
            label_sizes,
            &mut max_overlap,
            &mut min_overlap,
        );
        if max_overlap < 1.0 && shrink {
            let scale_sta = 1.0f64.min(max_overlap * 1.0001);
            overlap_scaling(dim, m, x, label_sizes, scale_sta, 1.0, 0.0001, 15);
            max_overlap = 1.0;
        }
        if max_overlap <= 1.0 {
            if !neighborhood_only {
                break;
            }
            neighborhood_only = false;
            if do_shrinking {
                shrink = true;
            }
            continue;
        }
        let mut lw = b;
        for i in 0..m {
            let mut diag_d = 0.0;
            let mut diag_w = 0.0;
            let mut jdiag: i32 = -1;
            for j in lw.ia[i]..lw.ia[i + 1] {
                let j = j as usize;
                if lw.ja[j] == i as i32 {
                    jdiag = j as i32;
                    continue;
                }
                let dj = lwd.a[j];
                if dj > 0.0 {
                    lw.a[j] = -100.0 / dj / dj;
                } else {
                    lw.a[j] = -1.0 / dj / dj;
                    lwd.a[j] = -dj;
                }
                let dist = lwd.a[j];
                diag_w += lw.a[j];
                lwd.a[j] = lw.a[j] * dist;
                diag_d += lwd.a[j];
            }
            if jdiag >= 0 {
                lw.a[jdiag as usize] = -diag_w;
                lwd.a[jdiag as usize] = -diag_d;
            }
        }
        let mut sm = Smoother {
            lw,
            lwd,
            lambda: vec![0.0; m],
            scaling: 1.0,
            tol_cg: 0.01,
            maxit_cg: (m as f64).sqrt().floor(),
        };
        let _ = min_overlap;
        let _ = stress_smoother_smooth(&mut sm, dim, x, 1, rng);
    }
}
use crate::common::iter::IteratorExt as _;
