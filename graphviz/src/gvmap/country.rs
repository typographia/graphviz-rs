//! `cmd/gvmap/{power,country_graph_coloring}.c` and the two map coloring
//! helpers at the top of `make_map.c`.
use crate::common::glibc_qsort::glibc_qsort;
use crate::edgepaint::Rng;
use crate::edgepaint::node_distinct_coloring;
use crate::layout::sfdp::sparse::{CoordMatrix, MatType, Matrix};
fn vector_product(n: usize, x: &[f64], y: &[f64]) -> f64 {
    let mut res = 0.0;
    for i in 0..n {
        res += x[i] * y[i];
    }
    res
}
pub(crate) fn power_method(a: &Matrix, n: i32, random_seed: i32, rng: &mut Rng) -> Vec<f64> {
    let n = n as usize;
    let mut eigv = vec![0.0f64; n];
    let mut vv = vec![0.0f64; n];
    let mut u = vec![0.0f64; n];
    rng.srand(random_seed as u32);
    for v in u.iter_mut() {
        *v = rng.drand();
    }
    let mut res = vector_product(n, &u, &u).sqrt();
    if res > 0.0 {
        res = 1.0 / res;
    }
    for value in u.iter_mut() {
        *value *= res;
    }
    eigv[..n].copy_from_slice(&u[..n]);
    let maxit = 100i32;
    let tolerance = 0.00001f64;
    let mut iter = 0i32;
    loop {
        a.multiply_vector(&u, &mut vv);
        let mut unorm = vector_product(n, &vv, &vv).sqrt();
        if unorm > 0.0 {
            unorm = 1.0 / unorm;
        } else {
            vv[..n].copy_from_slice(&u[..n]);
            unorm = vector_product(n, &vv, &vv).sqrt();
            if unorm > 0.0 {
                unorm = 1.0 / unorm;
            }
        }
        res = 0.0;
        for i in 0..n {
            u[i] = vv[i] * unorm;
            res += u[i] * eigv[i];
            eigv[i] = u[i];
        }
        let cont = res < 1.0 - tolerance;
        let old = iter;
        iter += 1;
        if !(cont && old < maxit) {
            break;
        }
    }
    eigv
}
pub(crate) fn vector_ordering(n: usize, v: &[f64]) -> Vec<usize> {
    let mut p: Vec<usize> = (0..n).collect_vec();
    glibc_qsort(&mut p, |&s1, &s2| {
        if v[s1] > v[s2] {
            1
        } else if v[s1] < v[s2] {
            -1
        } else {
            0
        }
    });
    p
}
pub(crate) fn vector_float_take(n: usize, v: &[f32], m: usize, p: &[usize]) -> Vec<f32> {
    let mut u = vec![0.0f32; m];
    for i in 0..m {
        assert!(p[i] < n);
        u[i] = v[p[i]];
    }
    u
}
fn zabs(a: usize, b: usize) -> usize {
    a.abs_diff(b)
}
fn get_local_12_norm(n: usize, i: usize, ia: &[i32], ja: &[i32], p: &[usize]) -> usize {
    let mut norm = n;
    for j in ia[i]..ia[i + 1] {
        let jj = ja[j as usize];
        if jj >= 0 && jj as usize == i {
            continue;
        }
        if jj >= 0 {
            norm = norm.min(zabs(p[i], p[jj as usize]));
        }
    }
    norm
}
pub(crate) fn improve_antibandwidth_by_swapping(a: &Matrix, p: &mut [usize]) {
    let ia = &a.ia;
    let ja = &a.ja;
    let n = a.m;
    let mut improved = true;
    while improved {
        improved = false;
        for i in 0..n {
            let mut norm1_0 = get_local_12_norm(n, i, ia, ja, p);
            for j in 0..n {
                if j == i {
                    continue;
                }
                let norm2 = get_local_12_norm(n, j, ia, ja, p);
                let pi = p[i];
                let pj = p[j];
                p[i] = pj;
                p[j] = pi;
                let norm11 = get_local_12_norm(n, i, ia, ja, p);
                let norm22 = get_local_12_norm(n, j, ia, ja, p);
                if norm11.min(norm22) > norm1_0.min(norm2) {
                    improved = true;
                    norm1_0 = norm11;
                    continue;
                }
                p[i] = pi;
                p[j] = pj;
            }
        }
    }
}
pub(crate) fn country_graph_coloring(seed: i32, a: &Matrix, rng: &mut Rng) -> Vec<usize> {
    let n = a.m;
    debug_assert_eq!(n, a.n as usize);
    let mut aw = a.copy();
    let a2 = if aw.is_symmetric(true) {
        aw.copy()
    } else {
        aw.symmetrize(true)
    };
    let mut l = CoordMatrix::new(n, n as i32, MatType::Real);
    for i in 0..n {
        let mut nrow = 0.0f64;
        for j in a2.ia[i]..a2.ia[i + 1] {
            let jj = a2.ja[j as usize] as usize;
            if jj != i {
                nrow += 1.0;
                l.add_real(i as i32, jj as i32, -1.0);
            }
        }
        l.add_real(i as i32, i as i32, nrow);
    }
    let lm = l.into_csr(true);
    let v = power_method(&lm, n as i32, seed, rng);
    let mut p = vector_ordering(n, &v);
    improve_antibandwidth_by_swapping(&a2, &mut p);
    p
}
pub(crate) fn map_optimal_coloring(
    seed: i32,
    a: &Matrix,
    rgb_r: &mut [f32],
    rgb_g: &mut [f32],
    rgb_b: &mut [f32],
    rng: &mut Rng,
) {
    let n = a.m;
    let p = country_graph_coloring(seed, a, rng);
    let take = |v: &mut [f32]| {
        let src: Vec<f32> = v[1..=n].to_vec();
        let u = vector_float_take(n, &src, n, &p);
        v[1..=n].copy_from_slice(&u);
    };
    if rgb_r.len() > n {
        take(rgb_r);
    }
    if rgb_g.len() > n {
        take(rgb_g);
    }
    if rgb_b.len() > n {
        take(rgb_b);
    }
}
pub(crate) fn map_palette_optimal_coloring(
    color_scheme: &str,
    a0: &Matrix,
) -> (Option<Vec<f32>>, Option<Vec<f32>>, Option<Vec<f32>>) {
    let n = a0.m;
    let mut aw = a0.copy();
    let mut sym = if aw.is_symmetric(false) {
        aw.copy()
    } else {
        aw.symmetrize(false)
    };
    let mut dist = sym.distance_matrix();
    dist.remove_diagonal();
    print!("{}", dist.export_mm_string());
    let _ = std::io::Write::flush(&mut std::io::stdout());
    let lightness = [0, 100];
    let colors = node_distinct_coloring(color_scheme, lightness, true, &dist, 0.01, -10)
        .map(|(_, c)| c)
        .unwrap_or_default();
    let mut rgb_r = Some(vec![0.0f32; n + 1]);
    let mut rgb_g = Some(vec![0.0f32; n + 1]);
    let mut rgb_b = Some(vec![0.0f32; n + 1]);
    let cdim = 3usize;
    for i in 0..n {
        if i * cdim + 2 < colors.len() {
            if let Some(r) = rgb_r.as_mut() {
                r[i + 1] = colors[cdim * i] as f32;
            }
            if let Some(g) = rgb_g.as_mut() {
                g[i + 1] = colors[cdim * i + 1] as f32;
            }
            if let Some(b) = rgb_b.as_mut() {
                b[i + 1] = colors[cdim * i + 2] as f32;
            }
        }
    }
    (rgb_r, rgb_g, rgb_b)
}
use crate::common::iter::IteratorExt as _;
