//! `lib/neatogen/overlap.c` (GTS/SFDP branch) + a pure-Rust Delaunay
//! triangulation standing in for libgts `delaunay_tri`.
use crate::common::rng::GlibcRand;
use crate::layout::sfdp::postprocess::{Smoother, stress_smoother_smooth};
use crate::layout::sfdp::sparse::{Matrix, distance};
use std::collections::BTreeSet;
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
fn collinear_fallback(x: &[f64], y: &[f64]) -> Vec<(i32, i32)> {
    let n = x.len();
    if n < 2 {
        return Vec::new();
    }
    let mut vs: Vec<usize> = (0..n).collect();
    let by_y = x[0] == x[1];
    vs.sort_by(|&a, &b| {
        let (va, vb) = if by_y { (y[a], y[b]) } else { (x[a], x[b]) };
        if va < vb {
            std::cmp::Ordering::Less
        } else if va > vb {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    });
    let mut out = Vec::with_capacity(n - 1);
    let mut tl = vs[0];
    for &hd in vs.iter().skip(1) {
        out.push((tl as i32, hd as i32));
        tl = hd;
    }
    out
}
fn add_face(tris: &mut Vec<Option<[usize; 3]>>, a: usize, b: usize, c: usize) -> usize {
    tris.push(Some([a, b, c]));
    tris.len() - 1
}
fn pair_key(a: usize, b: usize) -> (usize, usize) {
    if a < b { (a, b) } else { (b, a) }
}
fn swap_if_in_circle(
    tris: &mut Vec<Option<[usize; 3]>>,
    pts: &[(f64, f64)],
    cons: &BTreeSet<(usize, usize)>,
    f1: usize,
    a: usize,
    b: usize,
    c: usize,
) {
    if cons.contains(&pair_key(a, b)) {
        return;
    }
    let Some(t1) = tris.get(f1).copied().flatten() else {
        return;
    };
    let mut f2 = None;
    let mut d = usize::MAX;
    for (i, t) in tris.iter().enumerate() {
        if i == f1 {
            continue;
        }
        let Some(t) = t else {
            continue;
        };
        let has_a = t.contains(&a);
        let has_b = t.contains(&b);
        if has_a && has_b {
            f2 = Some(i);
            for &v in t.iter() {
                if v != a && v != b {
                    d = v;
                    break;
                }
            }
            break;
        }
    }
    let Some(f2) = f2 else {
        return;
    };
    if d == usize::MAX {
        return;
    }
    let (ax, ay) = pts[a];
    let (bx, by) = pts[b];
    let (cx, cy) = pts[c];
    let (dx, dy) = pts[d];
    if incircle_sign(ax, ay, bx, by, cx, cy, dx, dy) <= 0 {
        return;
    }
    tris[f1] = None;
    tris[f2] = None;
    let _ = t1;
    let f3 = add_face(tris, c, d, b);
    let f4 = add_face(tris, d, c, a);
    swap_if_in_circle(tris, pts, cons, f3, d, b, c);
    swap_if_in_circle(tris, pts, cons, f4, a, d, c);
}
fn delaunay_tri(x: &[f64], y: &[f64]) -> Vec<(i32, i32)> {
    let n = x.len();
    if n < 3 {
        return collinear_fallback(x, y);
    }
    let mut original: Vec<usize> = Vec::with_capacity(n);
    let mut pts: Vec<(f64, f64)> = Vec::with_capacity(n + 3);
    let mut seen: Vec<(u64, u64)> = Vec::with_capacity(n);
    for i in 0..n {
        let key = (
            if x[i] == 0.0 { 0u64 } else { x[i].to_bits() },
            if y[i] == 0.0 { 0u64 } else { y[i].to_bits() },
        );
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        original.push(i);
        pts.push((x[i], y[i]));
    }
    let m = pts.len();
    if m < 3 {
        return collinear_fallback(x, y);
    }
    let (mut xmin, mut xmax, mut ymin, mut ymax) = (pts[0].0, pts[0].0, pts[0].1, pts[0].1);
    for &(px, py) in &pts[1..] {
        if px > xmax {
            xmax = px;
        } else if px < xmin {
            xmin = px;
        }
        if py > ymax {
            ymax = py;
        } else if py < ymin {
            ymin = py;
        }
    }
    let xo = (xmax + xmin) / 2.0;
    let yo = (ymax + ymin) / 2.0;
    let mut r = 100.0 * ((xmax - xo) * (xmax - xo) + (ymax - yo) * (ymax - yo)).sqrt();
    if r == 0.0 {
        r = 100.0;
    }
    let sqrt3 = 1.73205080757;
    let s0 = m;
    let s1 = m + 1;
    let s2 = m + 2;
    pts.push((xo + r * sqrt3, yo - r));
    pts.push((xo, yo + 2.0 * r));
    pts.push((xo - r * sqrt3, yo - r));
    let mut all_collinear = true;
    if m >= 2 {
        for i in 2..m {
            if orient_sign(pts[0].0, pts[0].1, pts[1].0, pts[1].1, pts[i].0, pts[i].1) != 0 {
                all_collinear = false;
                break;
            }
        }
    } else {
        all_collinear = false;
    }
    if all_collinear {
        return collinear_fallback(x, y);
    }
    let mut tris: Vec<Option<[usize; 3]>> = Vec::with_capacity(m * 2 + 8);
    tris.push(Some([s0, s1, s2]));
    for u in 0..m {
        let (ux, uy) = pts[u];
        let mut found: Option<usize> = None;
        for (ti, t) in tris.iter().enumerate() {
            let Some(t) = t else {
                continue;
            };
            let [v0, v1, v2] = *t;
            let o0 = orient_sign(pts[v0].0, pts[v0].1, pts[v1].0, pts[v1].1, ux, uy);
            if o0 < 0 {
                continue;
            }
            let o1 = orient_sign(pts[v1].0, pts[v1].1, pts[v2].0, pts[v2].1, ux, uy);
            if o1 < 0 {
                continue;
            }
            let o2 = orient_sign(pts[v2].0, pts[v2].1, pts[v0].0, pts[v0].1, ux, uy);
            if o2 < 0 {
                continue;
            }
            found = Some(ti);
            break;
        }
        let Some(fi) = found else {
            continue;
        };
        let [v1, v2, v3] = tris[fi].take().unwrap();
        let f0 = add_face(&mut tris, u, v1, v2);
        let f1 = add_face(&mut tris, u, v2, v3);
        let f2 = add_face(&mut tris, u, v3, v1);
        let cons_empty: BTreeSet<(usize, usize)> = BTreeSet::new();
        swap_if_in_circle(&mut tris, &pts, &cons_empty, f0, v1, v2, u);
        swap_if_in_circle(&mut tris, &pts, &cons_empty, f1, v2, v3, u);
        swap_if_in_circle(&mut tris, &pts, &cons_empty, f2, v3, v1, u);
    }
    let mut set: BTreeSet<(i32, i32)> = BTreeSet::new();
    for t in tris.into_iter().flatten() {
        if t[0] >= m || t[1] >= m || t[2] >= m {
            continue;
        }
        for k in 0..3 {
            let a = original[t[k]] as i32;
            let b = original[t[(k + 1) % 3]] as i32;
            if a == b {
                continue;
            }
            set.insert(if a < b { (a, b) } else { (b, a) });
        }
    }
    if set.is_empty() {
        return collinear_fallback(x, y);
    }
    set.into_iter().collect()
}
fn edge_exists(tris: &[Option<[usize; 3]>], u: usize, v: usize) -> bool {
    tris.iter()
        .flatten()
        .any(|t| t.contains(&u) && t.contains(&v))
}
fn face_rotated(t: [usize; 3], u: usize) -> Option<[usize; 3]> {
    for k in 0..3 {
        if t[k] == u {
            return Some([t[k], t[(k + 1) % 3], t[(k + 2) % 3]]);
        }
    }
    None
}
fn neighbor_across(tris: &[Option<[usize; 3]>], face: usize, a: usize, b: usize) -> Option<usize> {
    for (i, t) in tris.iter().enumerate() {
        if i == face {
            continue;
        }
        if let Some(t) = t {
            if t.contains(&a) && t.contains(&b) {
                return Some(i);
            }
        }
    }
    None
}
fn seg_cross_line(
    ux: f64,
    uy: f64,
    vx: f64,
    vy: f64,
    a: usize,
    b: usize,
    pts: &[(f64, f64)],
) -> bool {
    let oa = orient_sign(ux, uy, vx, vy, pts[a].0, pts[a].1);
    let ob = orient_sign(ux, uy, vx, vy, pts[b].0, pts[b].1);
    let ou = orient_sign(pts[a].0, pts[a].1, pts[b].0, pts[b].1, ux, uy);
    let ov = orient_sign(pts[a].0, pts[a].1, pts[b].0, pts[b].1, vx, vy);
    oa * ob < 0 && ou * ov < 0
}
fn polygon_in_circle(poly: &[usize], p0: usize, p1: usize, p2: usize, pts: &[(f64, f64)]) -> bool {
    let (x0, y0) = pts[p0];
    let (x1, y1) = pts[p1];
    let (x2, y2) = pts[p2];
    for &v in poly {
        if v == p0 || v == p1 || v == p2 {
            continue;
        }
        if incircle_sign(x0, y0, x1, y1, x2, y2, pts[v].0, pts[v].1) > 0 {
            return true;
        }
    }
    false
}
fn poly_signed_area(poly: &[usize], pts: &[(f64, f64)]) -> f64 {
    let mut a = 0.0;
    for i in 0..poly.len() {
        let p = pts[poly[i]];
        let q = pts[poly[(i + 1) % poly.len()]];
        a += p.0 * q.1 - q.0 * p.1;
    }
    a / 2.0
}
fn triangulate_poly_gts(
    poly: &mut [usize],
    pts: &[(f64, f64)],
    tris: &mut Vec<Option<[usize; 3]>>,
) {
    let m = poly.len();
    if m < 3 {
        return;
    }
    if m == 3 {
        let (a, b, c) = (poly[0], poly[1], poly[2]);
        if orient_sign(pts[a].0, pts[a].1, pts[b].0, pts[b].1, pts[c].0, pts[c].1) > 0 {
            add_face(tris, a, b, c);
        }
        return;
    }
    let p0 = poly[0];
    let p1 = poly[1];
    let mut found = None;
    for j in 2..m {
        let pj = poly[j];
        if orient_sign(
            pts[p0].0, pts[p0].1, pts[p1].0, pts[p1].1, pts[pj].0, pts[pj].1,
        ) < 0
        {
            continue;
        }
        if polygon_in_circle(poly, p0, p1, pj, pts) {
            continue;
        }
        found = Some(j);
        break;
    }
    let Some(j) = found else {
        return;
    };
    let pj = poly[j];
    if orient_sign(
        pts[p0].0, pts[p0].1, pts[p1].0, pts[p1].1, pts[pj].0, pts[pj].1,
    ) > 0
    {
        add_face(tris, p0, p1, pj);
    }
    let mut sub1: Vec<usize> = poly[1..=j].to_vec();
    if sub1.len() >= 3 {
        triangulate_poly_gts(&mut sub1, pts, tris);
    }
    let mut sub2: Vec<usize> = Vec::with_capacity(m - j + 1);
    sub2.push(p0);
    sub2.extend_from_slice(&poly[j..]);
    if sub2.len() >= 3 {
        triangulate_poly_gts(&mut sub2, pts, tris);
    }
}
fn enforce_constraint(tris: &mut Vec<Option<[usize; 3]>>, pts: &[(f64, f64)], u: usize, v: usize) {
    if edge_exists(tris, u, v) {
        return;
    }
    let (ux, uy) = pts[u];
    let (vx, vy) = pts[v];
    let mut start = None;
    for (i, t) in tris.iter().enumerate() {
        let Some(t) = *t else {
            continue;
        };
        if !t.contains(&u) || t.contains(&v) {
            continue;
        }
        let r = face_rotated(t, u).unwrap();
        let (a, b) = (r[1], r[2]);
        let o1 = orient_sign(ux, uy, pts[a].0, pts[a].1, vx, vy);
        let o2 = orient_sign(pts[b].0, pts[b].1, ux, uy, vx, vy);
        if o1 >= 0 && o2 >= 0 {
            let o3 = orient_sign(pts[a].0, pts[a].1, pts[b].0, pts[b].1, vx, vy);
            if o3 < 0 {
                start = Some((i, a, b));
                break;
            }
        }
    }
    let Some((start_i, mut ea, mut eb)) = start else {
        return;
    };
    let mut crossed: Vec<usize> = vec![start_i];
    let mut cur = start_i;
    loop {
        let Some(next) = neighbor_across(tris, cur, ea, eb) else {
            return;
        };
        if crossed.contains(&next) {
            return;
        }
        let t = tris[next].unwrap();
        if t.contains(&v) {
            crossed.push(next);
            break;
        }
        let c = *t.iter().find(|&&x| x != ea && x != eb).unwrap();
        let exit = if seg_cross_line(ux, uy, vx, vy, ea, c, pts) {
            (ea, c)
        } else if seg_cross_line(ux, uy, vx, vy, c, eb, pts) {
            (c, eb)
        } else {
            return;
        };
        crossed.push(next);
        cur = next;
        ea = exit.0;
        eb = exit.1;
    }
    let mut edge_count: std::collections::BTreeMap<(usize, usize), i32> =
        std::collections::BTreeMap::new();
    for &ti in &crossed {
        if let Some(t) = tris[ti] {
            for k in 0..3 {
                let a = t[k];
                let b = t[(k + 1) % 3];
                *edge_count.entry(pair_key(a, b)).or_insert(0) += 1;
            }
        }
    }
    let mut adj: std::collections::BTreeMap<usize, Vec<usize>> = std::collections::BTreeMap::new();
    for (&(a, b), &cnt) in edge_count.iter() {
        if cnt == 1 {
            adj.entry(a).or_default().push(b);
            adj.entry(b).or_default().push(a);
        }
    }
    let neigh_u = adj.get(&u).cloned().unwrap_or_default();
    if neigh_u.len() != 2 {
        return;
    }
    let mut path1 = vec![u];
    let mut prev = u;
    let mut cur = neigh_u[0];
    path1.push(cur);
    while cur != v {
        let nexts = adj.get(&cur).cloned().unwrap_or_default();
        let nxt = nexts.iter().copied().find(|&x| x != prev);
        let Some(nxt) = nxt else {
            return;
        };
        prev = cur;
        cur = nxt;
        path1.push(cur);
        if path1.len() > adj.len() + 2 {
            return;
        }
    }
    let mut path2 = vec![u];
    prev = u;
    cur = neigh_u[1];
    path2.push(cur);
    while cur != v {
        let nexts = adj.get(&cur).cloned().unwrap_or_default();
        let nxt = nexts.iter().copied().find(|&x| x != prev);
        let Some(nxt) = nxt else {
            return;
        };
        prev = cur;
        cur = nxt;
        path2.push(cur);
        if path2.len() > adj.len() + 2 {
            return;
        }
    }
    for &ti in &crossed {
        tris[ti] = None;
    }
    for mut path in [path1, path2] {
        if path.len() < 3 {
            continue;
        }
        if poly_signed_area(&path, pts) < 0.0 {
            path.reverse();
        }
        triangulate_poly_gts(&mut path, pts, tris);
    }
}
pub(crate) fn mk_surface(
    x: &[f64],
    y: &[f64],
    segs: &[(usize, usize)],
) -> (Vec<[i32; 3]>, Vec<[i32; 3]>) {
    let n = x.len();
    if n < 3 {
        return (Vec::new(), Vec::new());
    }
    let mut pts: Vec<(f64, f64)> = (0..n).map(|i| (x[i], y[i])).collect();
    let (mut xmin, mut xmax, mut ymin, mut ymax) = (pts[0].0, pts[0].0, pts[0].1, pts[0].1);
    for &(px, py) in &pts[1..] {
        if px > xmax {
            xmax = px;
        } else if px < xmin {
            xmin = px;
        }
        if py > ymax {
            ymax = py;
        } else if py < ymin {
            ymin = py;
        }
    }
    let xo = (xmax + xmin) / 2.0;
    let yo = (ymax + ymin) / 2.0;
    let mut r = 100.0 * ((xmax - xo) * (xmax - xo) + (ymax - yo) * (ymax - yo)).sqrt();
    if r == 0.0 {
        r = 100.0;
    }
    let sqrt3 = 1.73205080757;
    let s0 = n;
    let s1 = n + 1;
    let s2 = n + 2;
    pts.push((xo + r * sqrt3, yo - r));
    pts.push((xo, yo + 2.0 * r));
    pts.push((xo - r * sqrt3, yo - r));
    let mut cons: BTreeSet<(usize, usize)> = BTreeSet::new();
    for &(a, b) in segs {
        if a != b {
            cons.insert(pair_key(a, b));
        }
    }
    let mut tris: Vec<Option<[usize; 3]>> = Vec::with_capacity(n * 2 + 8);
    tris.push(Some([s0, s1, s2]));
    for u in 0..n {
        let (ux, uy) = pts[u];
        let mut found = None;
        for (ti, t) in tris.iter().enumerate() {
            let Some(t) = t else {
                continue;
            };
            let [v0, v1, v2] = *t;
            if orient_sign(pts[v0].0, pts[v0].1, pts[v1].0, pts[v1].1, ux, uy) < 0 {
                continue;
            }
            if orient_sign(pts[v1].0, pts[v1].1, pts[v2].0, pts[v2].1, ux, uy) < 0 {
                continue;
            }
            if orient_sign(pts[v2].0, pts[v2].1, pts[v0].0, pts[v0].1, ux, uy) < 0 {
                continue;
            }
            found = Some(ti);
            break;
        }
        let Some(fi) = found else {
            continue;
        };
        let [v1, v2, v3] = tris[fi].take().unwrap();
        let f0 = add_face(&mut tris, u, v1, v2);
        let f1 = add_face(&mut tris, u, v2, v3);
        let f2 = add_face(&mut tris, u, v3, v1);
        swap_if_in_circle(&mut tris, &pts, &cons, f0, v1, v2, u);
        swap_if_in_circle(&mut tris, &pts, &cons, f1, v2, v3, u);
        swap_if_in_circle(&mut tris, &pts, &cons, f2, v3, v1, u);
    }
    for &(a, b) in segs {
        if a != b {
            enforce_constraint(&mut tris, &pts, a, b);
        }
    }
    let dirs: std::collections::BTreeMap<(usize, usize), (usize, usize)> = segs
        .iter()
        .copied()
        .map(|(a, b)| (pair_key(a, b), (a, b)))
        .collect();
    let mut kept: Vec<[usize; 3]> = Vec::new();
    for t in tris.into_iter().flatten() {
        if t[0] >= n || t[1] >= n || t[2] >= n {
            continue;
        }
        let mut hole = false;
        for k in 0..3 {
            let a = t[k];
            let b = t[(k + 1) % 3];
            if let Some(&(from, to)) = dirs.get(&pair_key(a, b)) {
                if !(a == from && b == to) {
                    hole = true;
                    break;
                }
            }
        }
        if !hole {
            kept.push(t);
        }
    }
    let nf = kept.len();
    let faces: Vec<[i32; 3]> = kept
        .iter()
        .map(|t| [t[0] as i32, t[1] as i32, t[2] as i32])
        .collect();
    let mut neigh: Vec<[i32; 3]> = vec![[-1; 3]; nf];
    for i in 0..nf {
        let t = kept[i];
        let mut ns: Vec<i32> = Vec::with_capacity(3);
        for k in 0..3 {
            let a = t[k];
            let b = t[(k + 1) % 3];
            for j in 0..nf {
                if j == i {
                    continue;
                }
                if kept[j].contains(&a) && kept[j].contains(&b) {
                    ns.push(j as i32);
                    break;
                }
            }
        }
        for (k, v) in ns.into_iter().enumerate() {
            neigh[i][k] = v;
        }
    }
    (faces, neigh)
}
pub(crate) fn call_tri(m: usize, x: &[f64]) -> Matrix {
    let mut irn: Vec<i32> = Vec::new();
    let mut jcn: Vec<i32> = Vec::new();
    let mut val: Vec<f64> = Vec::new();
    if m > 2 {
        let xs: Vec<f64> = (0..m).map(|i| x[i * 2]).collect();
        let ys: Vec<f64> = (0..m).map(|i| x[i * 2 + 1]).collect();
        for (a, b) in delaunay_tri(&xs, &ys) {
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
fn ug_graph(x: &[f64], y: &[f64]) -> Vec<Vec<usize>> {
    let n = x.len();
    if n == 0 {
        return Vec::new();
    }
    if n == 1 {
        return vec![vec![0]];
    }
    if n == 2 {
        return vec![vec![0, 1], vec![1, 0]];
    }
    let mut adj: Vec<Vec<usize>> = (0..n).map(|i| vec![i]).collect();
    for (a, b) in delaunay_tri(x, y) {
        let (a, b) = (a as usize, b as usize);
        adj[a].push(b);
        adj[b].push(a);
    }
    for i in 0..n {
        let (xi, yi) = (x[i], y[i]);
        let mut j = 1usize;
        while j < adj[i].len() {
            let neighbor_j = adj[i][j];
            let (xj, yj) = (x[neighbor_j], y[neighbor_j]);
            let dist_ij = (xj - xi) * (xj - xi) + (yj - yi) * (yj - yi);
            let mut removed = false;
            let mut k = 1usize;
            while k < adj[i].len() && !removed {
                let neighbor_k = adj[i][k];
                let dist_ik = (x[neighbor_k] - xi) * (x[neighbor_k] - xi)
                    + (y[neighbor_k] - yi) * (y[neighbor_k] - yi);
                if dist_ik < dist_ij {
                    let dist_jk = (x[neighbor_k] - xj) * (x[neighbor_k] - xj)
                        + (y[neighbor_k] - yj) * (y[neighbor_k] - yj);
                    if dist_jk < dist_ij {
                        let last = adj[i].pop().unwrap();
                        if j < adj[i].len() {
                            adj[i][j] = last;
                        }
                        let mut l = 1usize;
                        while l < adj[neighbor_j].len() {
                            if adj[neighbor_j][l] == i {
                                let lastj = adj[neighbor_j].pop().unwrap();
                                let lenj = adj[neighbor_j].len();
                                if l < lenj {
                                    adj[neighbor_j][l] = lastj;
                                }
                                break;
                            }
                            l += 1;
                        }
                        removed = true;
                    }
                }
                k += 1;
            }
            if !removed {
                j += 1;
            }
        }
    }
    adj
}
pub(crate) fn call_tri2(m: usize, dim: usize, xx: &[f64]) -> Matrix {
    let xs: Vec<f64> = (0..m).map(|i| xx[i * dim]).collect();
    let ys: Vec<f64> = (0..m).map(|i| xx[i * dim + 1]).collect();
    let adj = ug_graph(&xs, &ys);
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
    pts.sort_by(|a, b| {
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
    let mut tree: BTreeSet<ScanKey> = BTreeSet::new();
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
            let preds: Vec<ScanKey> = tree.range(..ck).rev().copied().collect();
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

/// Return the Delaunay triangles of the point set as original point indices.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn delaunay_triangles(x: &[f64], y: &[f64]) -> Vec<[i32; 3]> {
    let n = x.len();
    if n < 3 {
        return Vec::new();
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut unique: Vec<(usize, f64, f64)> = Vec::new();
    for i in 0..n {
        let key = (
            if x[i] == 0.0 { 0u64 } else { x[i].to_bits() },
            if y[i] == 0.0 { 0u64 } else { y[i].to_bits() },
        );
        if seen.insert(key) {
            unique.push((i, x[i], y[i]));
        }
    }
    let m = unique.len();
    if m < 3 {
        return Vec::new();
    }
    let mut xmin = unique[0].1;
    let mut xmax = xmin;
    let mut ymin = unique[0].2;
    let mut ymax = ymin;
    for &(_, px, py) in &unique[1..] {
        xmin = xmin.min(px);
        xmax = xmax.max(px);
        ymin = ymin.min(py);
        ymax = ymax.max(py);
    }
    let xo = (xmin + xmax) / 2.0;
    let yo = (ymin + ymax) / 2.0;
    let mut r = 100.0 * ((xmax - xo) * (xmax - xo) + (ymax - yo) * (ymax - yo)).sqrt();
    if r == 0.0 {
        r = 100.0;
    }
    let span = (xmax - xmin).max(ymax - ymin);
    let all_collinear = if m >= 3 {
        let (ax, ay) = (unique[0].1, unique[0].2);
        let (bx, by) = (unique[1].1, unique[1].2);
        unique[2..]
            .iter()
            .all(|&(_, cx, cy)| orient_sign(ax, ay, bx, by, cx, cy) == 0)
    } else {
        true
    };
    if all_collinear {
        return Vec::new();
    }
    let scale = if span > 0.0 { span } else { 1.0 };
    let mut order: Vec<usize> = (0..m).collect();
    order.sort_by(|&a, &b| {
        let qa = (
            ((unique[a].1 - xmin) / scale * 65535.0) as u64,
            ((unique[a].2 - ymin) / scale * 65535.0) as u64,
        );
        let qb = (
            ((unique[b].1 - xmin) / scale * 65535.0) as u64,
            ((unique[b].2 - ymin) / scale * 65535.0) as u64,
        );
        (qa.0 ^ qa.1.rotate_left(16)).cmp(&(qb.0 ^ qb.1.rotate_left(16)))
    });
    let mut pts: Vec<(f64, f64)> = Vec::with_capacity(m + 3);
    let mut orig: Vec<usize> = Vec::with_capacity(m + 3);
    for &idx in &order {
        pts.push((unique[idx].1, unique[idx].2));
        orig.push(unique[idx].0);
    }
    let sqrt3 = 1.73205080757;
    pts.push((xo + r * sqrt3, yo - r));
    pts.push((xo, yo + 2.0 * r));
    pts.push((xo - r * sqrt3, yo - r));
    orig.push(m);
    orig.push(m + 1);
    orig.push(m + 2);
    let s0 = m;
    let s1 = m + 1;
    let s2 = m + 2;
    let mut tris: Vec<Option<[usize; 3]>> = vec![Some([s0, s1, s2])];
    let mut bad: Vec<usize> = Vec::new();
    let mut edges: Vec<((usize, usize), usize, usize)> = Vec::new();
    let mut new_tris: Vec<[usize; 3]> = Vec::new();
    for p in 0..m {
        let (px, py) = pts[p];
        bad.clear();
        for (ti, t) in tris.iter().enumerate() {
            let Some([a, b, c]) = *t else {
                continue;
            };
            let (ax, ay) = pts[a];
            let (bx, by) = pts[b];
            let (cx, cy) = pts[c];
            if incircle_sign(ax, ay, bx, by, cx, cy, px, py) > 0 {
                bad.push(ti);
            }
        }
        if bad.is_empty() {
            continue;
        }
        edges.clear();
        for &ti in &bad {
            let [a, b, c] = tris[ti].unwrap();
            for (u, v) in [(a, b), (b, c), (c, a)] {
                let key = if u < v { (u, v) } else { (v, u) };
                edges.push((key, u, v));
            }
        }
        edges.sort_unstable_by_key(|e| e.0);
        new_tris.clear();
        let mut i = 0usize;
        while i < edges.len() {
            let key = edges[i].0;
            let mut j = i + 1;
            while j < edges.len() && edges[j].0 == key {
                j += 1;
            }
            if j - i == 1 {
                let (_, u, v) = edges[i];
                let (ux, uy) = pts[u];
                let (vx, vy) = pts[v];
                let o = orient_sign(ux, uy, vx, vy, px, py);
                if o > 0 {
                    new_tris.push([u, v, p]);
                } else if o < 0 {
                    new_tris.push([v, u, p]);
                }
            }
            i = j;
        }
        for &ti in &bad {
            tris[ti] = None;
        }
        let mut biter = bad.iter();
        for nt in new_tris.iter() {
            if let Some(&slot) = biter.next() {
                tris[slot] = Some(*nt);
            } else {
                tris.push(Some(*nt));
            }
        }
    }
    let mut out = Vec::new();
    for t in tris.into_iter().flatten() {
        if t[0] >= m || t[1] >= m || t[2] >= m {
            continue;
        }
        out.push([orig[t[0]] as i32, orig[t[1]] as i32, orig[t[2]] as i32]);
    }
    out
}
