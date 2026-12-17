//! `cmd/gvmap/make_map.c` — polygon map-construction geometry and DOT output.
use super::country::{map_optimal_coloring, map_palette_optimal_coloring};
use super::dotio::{
    GRP_BBOX, GRP_RANDOM, dot_set_cluster_color, import_coord_clusters_from_dot, rgb2hex,
};
use super::stress::stress_model;
use crate::cgraph::model::{AttrCat, Graph};
use crate::edgepaint::Rng;
use crate::layout::neato::overlap::{delaunay_triangles, remove_overlap};
use crate::layout::sfdp::quadtree::{QuadTree, get_nearest};
use crate::layout::sfdp::sparse::{CoordMatrix, MatType, Matrix};
use std::fmt::Write as _;
const INVALID_GROUP: i32 = 0;
const NO_GROUP: i32 = -1;
fn int_at(m: &Matrix, j: usize) -> i32 {
    if m.ty == MatType::Integer {
        m.int_a[j]
    } else if m.ty == MatType::Real {
        m.a[j] as i32
    } else {
        0
    }
}
#[derive(Clone, Default)]
pub(crate) struct Triangle {
    pub vertices: [i32; 3],
    pub center: [f64; 2],
}
fn normal(v: [f64; 2]) -> [f64; 2] {
    if v[0] == 0.0 {
        [1.0, 0.0]
    } else {
        [-v[1], v[0]]
    }
}
fn triangle_center(x: &[f64], y: &[f64], z: &[f64]) -> [f64; 2] {
    let ymx = [y[0] - x[0], y[1] - x[1]];
    let ymz = [y[0] - z[0], y[1] - z[1]];
    let xy = [0.5 * (x[0] + y[0]), 0.5 * (x[1] + y[1])];
    let yz = [0.5 * (y[0] + z[0]), 0.5 * (y[1] + z[1])];
    let nyz = normal(ymz);
    let _ = normal(ymx);
    let bot = nyz[0] * (x[0] - y[0]) + nyz[1] * (x[1] - y[1]);
    if bot == 0.0 {
        return xy;
    }
    let beta = ((x[0] - y[0]) * (xy[0] - yz[0]) + (x[1] - y[1]) * (xy[1] - yz[1])) / bot;
    [yz[0] + beta * nyz[0], yz[1] + beta * nyz[1]]
}
fn matrix_add_entry(a: &mut CoordMatrix, i: i32, j: i32, val: i32) {
    let (lo, hi) = if i < j { (i, j) } else { (j, i) };
    a.add_int(lo, hi, val);
    a.add_int(hi, lo, val);
}
fn get_tri(n: usize, dim: usize, x: &[f64]) -> Option<(usize, Vec<Triangle>, Matrix)> {
    let xs: Vec<f64> = (0..n).map_collect(|i| x[i * dim]);
    let ys: Vec<f64> = (0..n).map_collect(|i| x[i * dim + 1]);
    let tris = delaunay_triangles(&xs, &ys);
    if tris.is_empty() {
        return None;
    }
    let ntri = tris.len();
    let mut tvec = vec![Triangle::default(); ntri];
    let mut acoord = CoordMatrix::new(n, n as i32, MatType::Integer);
    for (i, tri) in tris.iter().enumerate() {
        tvec[i].vertices = *tri;
        let i0 = tri[0] as usize;
        let i1 = tri[1] as usize;
        let i2 = tri[2] as usize;
        let p = |idx: usize| -> [f64; 2] { [x[idx * dim], x[idx * dim + 1]] };
        tvec[i].center = triangle_center(&p(i0), &p(i1), &p(i2));
        matrix_add_entry(&mut acoord, i0 as i32, i1 as i32, i as i32);
        matrix_add_entry(&mut acoord, i1 as i32, i2 as i32, i as i32);
        matrix_add_entry(&mut acoord, i2 as i32, i0 as i32, i as i32);
    }
    let mat = acoord.into_csr(false).sorted();
    Some((ntri, tvec, mat))
}
fn get_country_graph(n: usize, a: &Matrix, groups: &[i32]) -> Option<Matrix> {
    if n == 0 {
        return None;
    }
    let mut max_grp = groups[0];
    for &grp in groups.iter().take(n) {
        if grp == INVALID_GROUP || grp == NO_GROUP {
            return None;
        }
        max_grp = max_grp.max(grp);
    }
    if max_grp <= 0 {
        return None;
    }
    let mut b = CoordMatrix::new(max_grp as usize, max_grp, MatType::Integer);
    for i in 0..n {
        let ig1 = groups[i] - 1;
        b.add_int(ig1, ig1, 1);
        for j in a.ia[i]..a.ia[i + 1] {
            let jj = a.ja[j as usize] as usize;
            if i != jj
                && groups[i] != groups[jj]
                && groups[jj] != GRP_RANDOM
                && groups[jj] != GRP_BBOX
            {
                let ig1 = groups[i] - 1;
                let ig2 = groups[jj] - 1;
                b.add_int(ig1, ig2, 1);
            }
        }
    }
    Some(b.into_csr(true))
}
fn conn_comp(n: usize, a: &Matrix, groups: &[i32]) -> Matrix {
    let mut b = CoordMatrix::new(n, n as i32, MatType::Integer);
    for i in 0..n {
        for j in a.ia[i]..a.ia[i + 1] {
            let jj = a.ja[j as usize] as usize;
            if i != jj && groups[i] == groups[jj] {
                b.add_int(i as i32, jj as i32, 1);
            }
        }
    }
    let mut bb = b.into_csr(true);
    let (comps_ptr, comps) = bb.weakly_connected_components();
    let ncomps = comps_ptr.len() - 1;
    let _ = &mut bb;
    Matrix::from_raw_csr(
        ncomps,
        n as i32,
        MatType::Pattern,
        comps_ptr,
        comps,
        Vec::new(),
        Vec::new(),
    )
}
fn neighbor(elist: &[i32], t: usize, i: usize) -> i32 {
    elist[t * 3 + i]
}
fn same_edge(ecur: usize, elast: usize, edge_table: &[i32]) -> bool {
    let (hc, tc) = (edge_table[2 * ecur], edge_table[2 * ecur + 1]);
    let (he, te) = (edge_table[2 * elast], edge_table[2 * elast + 1]);
    (hc == he && tc == te) || (hc == te && tc == he)
}
fn get_poly_lines(
    nt: usize,
    e: &Matrix,
    ncomps: usize,
    comps_ptr: &[i32],
    comps: &[i32],
    groups: &[i32],
) -> (Matrix, Vec<i32>) {
    let mut mask = vec![-1i32; nt];
    let mut elist = vec![0i32; nt * 3];
    let mut tlist = vec![0i32; nt * 2];
    let mut poly_lines = CoordMatrix::new(ncomps, nt as i32, MatType::Integer);
    let mut polys_groups = vec![0i32; ncomps];
    for i in 0..nt {
        elist[i * 3 + 2] = 0;
    }
    let nz = (e.ia[e.m] - e.ia[0]) as usize;
    let mut ipoly = 1i32;
    for i in 0..ncomps {
        let mut nnt = 0usize;
        let start = comps_ptr[i] as usize;
        let end = comps_ptr[i + 1] as usize;
        for k in start..end {
            let ii = comps[k] as usize;
            polys_groups[i] = groups[ii];
            if groups[ii] == GRP_RANDOM || groups[ii] == GRP_BBOX {
                continue;
            }
            let mut jj = e.ia[ii] as usize;
            let row_end = e.ia[ii + 1] as usize;
            while jj < row_end {
                if groups[e.ja[jj] as usize] != groups[ii]
                    && jj + 1 < nz
                    && e.ja[jj] == e.ja[jj + 1]
                {
                    let t1 = int_at(e, jj) as usize;
                    let t2 = int_at(e, jj + 1) as usize;
                    let nlink = (elist[t1 * 3 + 2] % 2) as usize;
                    elist[t1 * 3 + nlink] = t2 as i32;
                    elist[t1 * 3 + 2] += 1;
                    let nlink = (elist[t2 * 3 + 2] % 2) as usize;
                    elist[t2 * 3 + nlink] = t1 as i32;
                    elist[t2 * 3 + 2] += 1;
                    tlist[nnt] = t1 as i32;
                    nnt += 1;
                    tlist[nnt] = t2 as i32;
                    nnt += 1;
                    jj += 1;
                }
                jj += 1;
            }
        }
        for j in 0..nnt {
            let t = tlist[j] as usize;
            if mask[t] != i as i32 {
                let sta = t;
                let mut cur = t;
                mask[cur] = i as i32;
                let mut next = neighbor(&elist, t, 1) as usize;
                poly_lines.add_int(i as i32, cur as i32, ipoly);
                while next != sta {
                    mask[next] = i as i32;
                    poly_lines.add_int(i as i32, next as i32, ipoly);
                    let mut nn = neighbor(&elist, next, 0) as usize;
                    if nn == cur {
                        nn = neighbor(&elist, next, 1) as usize;
                    }
                    debug_assert_ne!(nn, cur);
                    cur = next;
                    next = nn;
                }
                poly_lines.add_int(i as i32, sta as i32, ipoly);
                ipoly += 1;
            }
        }
    }
    (poly_lines.into_csr(false), polys_groups)
}
fn get_polygon_solids(
    nt: usize,
    e: &Matrix,
    ncomps: usize,
    comps_ptr: &[i32],
    comps: &[i32],
) -> Matrix {
    let n = e.m;
    let mut edge_table = vec![0i32; e.nz * 2];
    let mut half_coord = CoordMatrix::new(n, n as i32, MatType::Integer);
    let mut ne = 0usize;
    for i in 0..n {
        let row_end = e.ia[i + 1] as usize;
        let mut j = e.ia[i] as usize;
        while j < row_end {
            if j + 1 < e.nz && (i as i32) > e.ja[j] && e.ja[j] == e.ja[j + 1] {
                let t1 = int_at(e, j);
                let t2 = int_at(e, j + 1);
                let jj = e.ja[j];
                edge_table[ne * 2] = t1;
                edge_table[ne * 2 + 1] = t2;
                half_coord.add_int(i as i32, jj, ne as i32);
                half_coord.add_int(jj, i as i32, ne as i32);
                ne += 1;
                edge_table[ne * 2] = t2;
                edge_table[ne * 2 + 1] = t1;
                half_coord.add_int(i as i32, jj, ne as i32);
                half_coord.add_int(jj, i as i32, ne as i32);
                ne += 1;
                j += 1;
            }
            j += 1;
        }
    }
    let half_edges = half_coord.into_csr(false);
    let mut cycle = vec![0i32; ne * 2];
    let mut edge_cycle_map = vec![-1i32; ne];
    let mut emask = vec![-1i32; ne];
    let mut elist = vec![0i32; nt * 3];
    for i in 0..nt {
        elist[i * 3 + 2] = 0;
    }
    let mut polys = CoordMatrix::new(ncomps, nt as i32, MatType::Integer);
    let mut cycle_head: usize = 0;
    let ie = &half_edges.ia;
    let je = &half_edges.ja;
    for i in 0..ncomps {
        let start = comps_ptr[i] as usize;
        let end = comps_ptr[i + 1] as usize;
        for k in start..end {
            let ii = comps[k] as usize;
            let mut duplicate: i32 = -1;
            let mut last_ee: Option<usize> = None;
            for j in ie[ii] as usize..ie[ii + 1] as usize {
                let jj = je[j] as usize;
                let ee = int_at(&half_edges, j) as usize;
                last_ee = Some(ee);
                let t1 = edge_table[2 * ee] as usize;
                let nlink = (elist[t1 * 3 + 2] % 2) as usize;
                elist[t1 * 3 + nlink] = ee as i32;
                elist[t1 * 3 + 2] += 1;
                if edge_cycle_map[ee] != -1 {
                    duplicate = ee as i32;
                }
                emask[ee] = ii as i32;
                let _ = jj;
            }
            if duplicate == -1 {
                let Some(ee) = last_ee else {
                    continue;
                };
                let mut ecur = ee;
                cycle_head = ecur;
                cycle[2 * ecur + 1] = ecur as i32;
                cycle[2 * ecur] = ecur as i32;
                edge_cycle_map[ecur] = 1;
                let head = edge_table[2 * ecur] as usize;
                let mut cur = head;
                let mut next = edge_table[2 * ecur + 1] as usize;
                while next != head {
                    let mut enext = neighbor(&elist, next, 0) as usize;
                    let eh = edge_table[2 * enext] as usize;
                    let et = edge_table[2 * enext + 1] as usize;
                    if (eh == cur && et == next) || (eh == next && et == cur) {
                        enext = neighbor(&elist, next, 1) as usize;
                    }
                    let mut nn = edge_table[2 * enext] as usize;
                    if nn == next {
                        nn = edge_table[2 * enext + 1] as usize;
                    }
                    let cnext = cycle[2 * ecur + 1] as usize;
                    cycle[2 * enext + 1] = cnext as i32;
                    cycle[2 * enext] = ecur as i32;
                    cycle[2 * ecur + 1] = enext as i32;
                    cycle[2 * ee] = enext as i32;
                    edge_cycle_map[enext] = 1;
                    ecur = enext;
                    cur = next;
                    next = nn;
                }
            } else {
                let mut ecur = duplicate as usize;
                while emask[ecur] == ii as i32 {
                    ecur = cycle[2 * ecur + 1] as usize;
                }
                ecur = cycle[2 * ecur] as usize;
                let efirst = ecur;
                let mut elast = 0usize;
                while emask[ecur] == ii as i32 {
                    edge_cycle_map[ecur] = -1;
                    let enext = cycle[2 * ecur + 1] as usize;
                    let eprev = cycle[2 * ecur] as usize;
                    cycle[2 * ecur + 1] = ecur as i32;
                    cycle[2 * ecur] = ecur as i32;
                    cycle[2 * eprev + 1] = enext as i32;
                    cycle[2 * enext] = eprev as i32;
                    elast = ecur;
                    ecur = eprev;
                }
                let ehead = ecur;
                let etail = cycle[2 * ehead + 1] as usize;
                cycle_head = ehead;
                let head = edge_table[2 * ehead + 1] as usize;
                let tail = edge_table[2 * etail] as usize;
                let mut ecur = neighbor(&elist, head, 0) as usize;
                if same_edge(ecur, elast, &edge_table) {
                    ecur = neighbor(&elist, head, 1) as usize;
                }
                cycle[2 * ehead + 1] = ecur as i32;
                cycle[2 * ecur] = ehead as i32;
                cycle[2 * etail] = ecur as i32;
                cycle[2 * ecur + 1] = etail as i32;
                if !same_edge(ecur, efirst, &edge_table) {
                    edge_cycle_map[ecur] = 1;
                    let mut cur = edge_table[2 * ecur] as usize;
                    let mut next = edge_table[2 * ecur + 1] as usize;
                    while next != tail {
                        let mut enext = neighbor(&elist, next, 0) as usize;
                        let eh = edge_table[2 * enext] as usize;
                        let et = edge_table[2 * enext + 1] as usize;
                        if (eh == cur && et == next) || (eh == next && et == cur) {
                            enext = neighbor(&elist, next, 1) as usize;
                        }
                        let mut nn = edge_table[2 * enext] as usize;
                        if nn == next {
                            nn = edge_table[2 * enext + 1] as usize;
                        }
                        let cnext = cycle[2 * ecur + 1] as usize;
                        cycle[2 * enext + 1] = cnext as i32;
                        cycle[2 * enext] = ecur as i32;
                        cycle[2 * ecur + 1] = enext as i32;
                        cycle[2 * etail] = enext as i32;
                        edge_cycle_map[enext] = 1;
                        ecur = enext;
                        cur = next;
                        next = nn;
                    }
                }
            }
        }
        let mut ecur = cycle_head;
        while (cycle[2 * ecur + 1] as usize) != cycle_head {
            let enext = cycle[2 * ecur + 1] as usize;
            edge_cycle_map[ecur] = -1;
            let head = edge_table[2 * ecur];
            polys.add_int(i as i32, head, i as i32);
            ecur = enext;
        }
        edge_cycle_map[ecur] = -1;
        let head = edge_table[2 * ecur];
        let tail = edge_table[2 * ecur + 1];
        polys.add_int(i as i32, head, i as i32);
        polys.add_int(i as i32, tail, i as i32);
    }
    polys.into_csr(false)
}
pub(crate) struct MapGeometry {
    pub x_poly: Vec<f64>,
    pub poly_lines: Matrix,
    pub polys: Matrix,
    pub polys_groups: Vec<i32>,
    pub poly_point_map: Matrix,
    pub country_graph: Option<Matrix>,
}
fn get_polygons(
    n: usize,
    nrandom: usize,
    grouping: &[i32],
    nt: usize,
    tp: &[Triangle],
    e: &Matrix,
) -> MapGeometry {
    let mut groups = vec![0i32; n + nrandom];
    groups[..n].copy_from_slice(&grouping[..n]);
    let xr_and_bbox_start = n + nrandom - 4;
    for i in n..xr_and_bbox_start {
        groups[i] = GRP_RANDOM;
    }
    for i in xr_and_bbox_start..n + nrandom {
        groups[i] = GRP_BBOX;
    }
    let poly_point_map = conn_comp(n + nrandom, e, &groups);
    let mut ncomps = poly_point_map.m;
    let comps = poly_point_map.ja.clone();
    let comps_ptr = poly_point_map.ia.clone();
    while ncomps > 0 {
        let first = comps[comps_ptr[ncomps - 1] as usize] as usize;
        if groups[first] != GRP_RANDOM && groups[first] != GRP_BBOX {
            break;
        }
        ncomps -= 1;
    }
    let mut x_poly = vec![0.0f64; 2 * nt];
    for i2 in 0..nt {
        x_poly[i2 * 2] = tp[i2].center[0];
        x_poly[i2 * 2 + 1] = tp[i2].center[1];
    }
    let (poly_lines, polys_groups) = get_poly_lines(nt, e, ncomps, &comps_ptr, &comps, &groups);
    let polys = get_polygon_solids(nt, e, ncomps, &comps_ptr, &comps);
    let country_graph = get_country_graph(n, e, &groups);
    MapGeometry {
        x_poly,
        poly_lines,
        polys,
        polys_groups,
        poly_point_map,
        country_graph,
    }
}
fn make_map_internal(
    include_ok_points: bool,
    n_in: usize,
    x_in: &[f64],
    grouping0: &[i32],
    graph: Option<&Matrix>,
    bounding_box_margin: f64,
    nrandom_in: i32,
    nedgep: i32,
    mut shore_depth_tol: f64,
    highlight_cluster_in: i32,
    rng: &mut Rng,
) -> Result<MapGeometry, ()> {
    let dim = 2usize;
    let mut n = n_in;
    let mut x_cur: Vec<f64> = x_in[..2 * n].to_vec();
    let mut grouping: Vec<i32> = grouping0[..n].to_vec();
    let highlight_set = highlight_cluster_in;
    let mut xmax = [-f64::MAX, -f64::MAX];
    let mut xmin = [f64::MAX, f64::MAX];
    for i in 0..n {
        for j in 0..dim {
            xmax[j] = xmax[j].max(x_cur[i * dim + j]);
            xmin[j] = xmin[j].min(x_cur[i * dim + j]);
        }
    }
    let boxsize = [xmax[0] - xmin[0], xmax[1] - xmin[1]];
    let area = boxsize[0] * boxsize[1];
    let mut nrandom = nrandom_in;
    if nrandom == 0 {
        nrandom = n as i32;
    } else if nrandom < 0 {
        nrandom = -nrandom * n as i32;
    } else if nrandom < 4 {
        nrandom = 0;
    } else {
        nrandom -= 4;
    }
    if shore_depth_tol < 0.0 {
        shore_depth_tol = (area / n as f64).sqrt();
    }
    if let Some(gm) = graph
        && nedgep != 0
    {
        let np = nedgep as usize;
        let nz_entries = gm.nz;
        let mut y = vec![0.0f64; 2 * n + 2 * nz_entries * np];
        y[..2 * n].copy_from_slice(&x_cur[..2 * n]);
        let mut grp = vec![0i32; n + nz_entries * np];
        grp[..n].copy_from_slice(&grouping[..n]);
        let mut nz = n;
        for i in 0..gm.m {
            for j in gm.ia[i]..gm.ia[i + 1] {
                let jj = gm.ja[j as usize] as usize;
                if jj >= n {
                    continue;
                }
                if highlight_set == 0
                    || (grouping[i] == grouping[jj] && grouping[i] == highlight_set)
                {
                    for t in 0..np {
                        let tt = t as f64 / np as f64;
                        for k in 0..dim {
                            y[nz * dim + k] =
                                tt * x_cur[i * dim + k] + (1.0 - tt) * x_cur[jj * dim + k];
                        }
                        if tt > 0.5 {
                            grp[nz] = grouping[i];
                        } else {
                            grp[nz] = grouping[jj];
                        }
                        nz += 1;
                    }
                }
            }
        }
        n = nz;
        x_cur = y;
        grouping = grp;
    }
    let qt = QuadTree::new_from_point_list(dim, &x_cur, 10);
    let mut xran = if nrandom != 0 {
        vec![0.0f64; (nrandom as usize + 4) * 2]
    } else {
        vec![0.0f64; 4 * 2]
    };
    let mut nn = n;
    let mut nzok0: i32 = 0;
    if nrandom != 0 {
        for i in 0..dim {
            if bounding_box_margin > 0.0 {
                xmin[i] -= bounding_box_margin;
                xmax[i] += bounding_box_margin;
            } else if bounding_box_margin < 0.0 {
                xmin[i] -= boxsize[i] * (-bounding_box_margin);
                xmax[i] += boxsize[i] * (-bounding_box_margin);
            } else {
                let m = (boxsize[i] * 0.2).max(2.0 * shore_depth_tol);
                xmin[i] -= m;
                xmax[i] += m;
            }
        }
        rng.srand(123);
        let mut nz = 0usize;
        let mut nzok: i32 = 0;
        if include_ok_points {
            nzok0 = nrandom - 1;
            nzok = nzok0;
            if grouping.len() < n + nrandom as usize {
                grouping.resize(n + nrandom as usize, 0);
            }
        }
        nn = n;
        for _ in 0..nrandom {
            let point = [
                xmin[0] + (xmax[0] - xmin[0]) * rng.drand(),
                xmin[1] + (xmax[1] - xmin[1]) * rng.drand(),
            ];
            let (_, imin, min) = get_nearest(&qt, &point);
            if min > shore_depth_tol {
                xran[nz * 2] = point[0];
                xran[nz * 2 + 1] = point[1];
                nz += 1;
            } else if include_ok_points && min > shore_depth_tol / 10.0 {
                let ok_idx = nzok as usize;
                if ok_idx < xran.len() / 2 {
                    xran[ok_idx * 2] = point[0];
                    xran[ok_idx * 2 + 1] = point[1];
                }
                if nn < grouping.len() && imin >= 0 {
                    grouping[nn] = grouping[imin as usize];
                }
                nn += 1;
                nzok -= 1;
            }
        }
        nrandom = nz as i32;
    }
    for i in 0..dim {
        xmin[i] -= 0.2 * (xmax[i] - xmin[i]);
    }
    for i in 0..dim {
        xmax[i] += 0.2 * (xmax[i] - xmin[i]);
    }
    let mut idx = nrandom as usize;
    xran[idx * 2] = xmin[0];
    xran[idx * 2 + 1] = xmin[1];
    idx += 1;
    xran[idx * 2] = xmax[0];
    xran[idx * 2 + 1] = xmax[1];
    idx += 1;
    xran[idx * 2] = xmin[0];
    xran[idx * 2 + 1] = xmax[1];
    idx += 1;
    xran[idx * 2] = xmax[0];
    xran[idx * 2 + 1] = xmin[1];
    nrandom += 4;
    let xr_count = nrandom as usize;
    let total_pts = if include_ok_points {
        nn + xr_count
    } else {
        n + xr_count
    };
    let mut xcombined = vec![0.0f64; total_pts * 2];
    for i in 0..n {
        xcombined[i * 2] = x_cur[i * 2];
        xcombined[i * 2 + 1] = x_cur[i * 2 + 1];
    }
    for i in 0..xr_count {
        xcombined[(i + nn) * 2] = xran[i * 2];
        xcombined[(i + nn) * 2 + 1] = xran[i * 2 + 1];
    }
    if include_ok_points {
        for i in 0..(nn - n) {
            let src = (nzok0 - i as i32) as usize;
            xcombined[(i + n) * 2] = xran[src * 2];
            xcombined[(i + n) * 2 + 1] = xran[src * 2 + 1];
        }
        n = nn;
    }
    if highlight_set != 0 {
        let mut nz = 0usize;
        let mut nh = 0usize;
        let source_ok = n <= x_cur.len() / 2;
        for i in 0..n {
            if grouping[i] == highlight_set {
                nh += 1;
                for j in 0..dim {
                    let v = if source_ok {
                        x_cur[i * dim + j]
                    } else {
                        xcombined[i * dim + j]
                    };
                    xcombined[nz] = v;
                    nz += 1;
                }
            }
        }
        for i in 0..n {
            if grouping[i] != highlight_set {
                for j in 0..dim {
                    let v = if source_ok {
                        x_cur[i * dim + j]
                    } else {
                        xcombined[i * dim + j]
                    };
                    xcombined[nz] = v;
                    nz += 1;
                }
            }
        }
        debug_assert_eq!(nz, n * dim);
        if grouping.len() < n {
            grouping.resize(n, 0);
        }
        for i in 0..nh {
            grouping[i] = 1;
        }
        for i in nh..n {
            grouping[i] = 2;
        }
        nrandom += (n - nh) as i32;
        n = nh;
    }
    let total = n + nrandom as usize;
    let Some((nt, tp, e)) = get_tri(total, dim, &xcombined) else {
        return Err(());
    };
    let res = get_polygons(n, nrandom as usize, &grouping, nt, &tp, &e);
    Ok(res)
}
fn get_boundingbox(n: usize, dim: usize, x: &[f64], width: &[f64]) -> [f64; 4] {
    let mut bbox = [x[0], x[0], x[1], x[1]];
    for i in 0..n {
        bbox[0] = bbox[0].min(x[i * dim] - width[i * dim]);
        bbox[1] = bbox[1].max(x[i * dim] + width[i * dim]);
        bbox[2] = bbox[2].min(x[i * dim + 1] - width[i * dim + 1]);
        bbox[3] = bbox[3].max(x[i * dim + 1] + width[i * dim + 1]);
    }
    bbox
}
fn add_point(
    x: &mut Vec<f64>,
    groups: &mut Vec<i32>,
    n: &mut usize,
    nmax: &mut usize,
    igrp: i32,
    point: [f64; 2],
) {
    if *n >= *nmax {
        let old = *nmax;
        *nmax = 20 + *n;
        let _ = old;
        x.resize(2 * *nmax, 0.0);
        groups.resize(*nmax, 0);
    }
    x[*n * 2] = point[0];
    x[*n * 2 + 1] = point[1];
    groups[*n] = igrp;
    *n += 1;
}
pub(crate) fn make_map_from_rectangle_groups(
    include_ok_points: bool,
    n: usize,
    x: &[f64],
    sizes: Option<&[f64]>,
    grouping: &[i32],
    graph: Option<&Matrix>,
    bounding_box_margin: f64,
    nrandom: i32,
    nart: &mut i32,
    nedgep: i32,
    mut shore_depth_tol: f64,
    highlight_cluster: i32,
    rng: &mut Rng,
) -> Result<MapGeometry, ()> {
    let dim = 2usize;
    let mut k = *nart as f64;
    if k < 0.0 {
        k = (10.0 / (1.0 + n as f64 / 400.0)).round();
    }
    *nart = 0;
    let Some(sizes) = sizes else {
        return make_map_internal(
            include_ok_points,
            n,
            x,
            grouping,
            graph,
            bounding_box_margin,
            nrandom,
            nedgep,
            shore_depth_tol,
            highlight_cluster,
            rng,
        );
    };
    let mut avgsize = [0.0f64; 2];
    for i in 0..n {
        for j in 0..2 {
            avgsize[j] += sizes[i * dim + j];
        }
    }
    for v in avgsize.iter_mut() {
        *v /= n as f64;
    }
    let avgsz = 0.5 * (avgsize[0] + avgsize[1]);
    let nmax_init = 2 * n;
    let mut nmax = nmax_init;
    let mut xbuf = vec![0.0f64; dim * (n + nmax)];
    let mut groups = vec![0i32; n + nmax];
    for i in 0..n {
        groups[i] = grouping[i];
        xbuf[i * 2] = x[i * 2];
        xbuf[i * 2 + 1] = x[i * 2 + 1];
    }
    let mut big_n = n;
    if shore_depth_tol < 0.0 {
        shore_depth_tol = -shore_depth_tol * avgsz;
    } else if shore_depth_tol == 0.0 {
        let bbox = get_boundingbox(n, dim, x, sizes);
        let area = (bbox[1] - bbox[0]) * (bbox[3] - bbox[2]);
        shore_depth_tol = (area / n as f64).sqrt();
    }
    let mut delta = [0.0f64; 2];
    if k > 0.0 {
        delta[0] = 0.5 * avgsize[0] / k;
        delta[1] = 0.5 * avgsize[1] / k;
    }
    for i in 0..n {
        let igrp = grouping[i];
        let mut nadded = [0.0f64; 2];
        for j in 0..2 {
            if avgsz > 0.0 {
                nadded[j] = (k * sizes[i * dim + j] / avgsz).round();
            }
        }
        if nadded[0] > 0.0 {
            let h0 = sizes[i * dim] / nadded[0];
            let mut point = [
                x[i * dim] - sizes[i * dim] / 2.0,
                x[i * dim + 1] + sizes[i * dim + 1] / 2.0,
            ];
            let p1 = point[1];
            add_point(&mut xbuf, &mut groups, &mut big_n, &mut nmax, igrp, point);
            let mut kk = 0.0f64;
            while kk < nadded[0] - 1.0 {
                point[0] += h0;
                point[1] = p1 + (0.5 - rng.drand()) * delta[1];
                add_point(&mut xbuf, &mut groups, &mut big_n, &mut nmax, igrp, point);
                kk += 1.0;
            }
            point[0] = x[i * dim] + sizes[i * dim] / 2.0;
            point[1] = x[i * dim + 1] - sizes[i * dim + 1] / 2.0;
            let p1b = point[1];
            add_point(&mut xbuf, &mut groups, &mut big_n, &mut nmax, igrp, point);
            let mut kk = 0.0f64;
            while kk < nadded[0] - 1.0 {
                point[0] -= h0;
                point[1] = p1b + (0.5 - rng.drand()) * delta[1];
                add_point(&mut xbuf, &mut groups, &mut big_n, &mut nmax, igrp, point);
                kk += 1.0;
            }
        }
        if nadded[1] > 0.0 {
            let h1 = sizes[i * dim + 1] / nadded[1];
            let p0 = x[i * dim] - sizes[i * dim] / 2.0;
            let mut point = [p0, x[i * dim + 1] - sizes[i * dim + 1] / 2.0];
            add_point(&mut xbuf, &mut groups, &mut big_n, &mut nmax, igrp, point);
            let mut kk = 0.0f64;
            while kk < nadded[1] - 1.0 {
                point[0] = p0 + (0.5 - rng.drand()) * delta[0];
                point[1] += h1;
                add_point(&mut xbuf, &mut groups, &mut big_n, &mut nmax, igrp, point);
                kk += 1.0;
            }
            let p0b = x[i * dim] + sizes[i * dim] / 2.0;
            point = [p0b, x[i * dim + 1] + sizes[i * dim + 1] / 2.0];
            add_point(&mut xbuf, &mut groups, &mut big_n, &mut nmax, igrp, point);
            let mut kk = 0.0f64;
            while kk < nadded[1] - 1.0 {
                point[0] = p0b + (0.5 - rng.drand()) * delta[0];
                point[1] -= h1;
                add_point(&mut xbuf, &mut groups, &mut big_n, &mut nmax, igrp, point);
                kk += 1.0;
            }
        }
        *nart = big_n as i32 - n as i32;
    }
    xbuf.truncate(big_n * 2);
    groups.truncate(big_n);
    make_map_internal(
        include_ok_points,
        big_n,
        &xbuf,
        &groups,
        graph,
        bounding_box_margin,
        nrandom,
        nedgep,
        shore_depth_tol,
        highlight_cluster,
        rng,
    )
}
pub(crate) fn improve_contiguity(
    n: usize,
    grouping: &[i32],
    point_poly_map: &Matrix,
    x: &mut [f64],
    graph: &Matrix,
    rng: &mut Rng,
) {
    let mut d = Matrix::get_real_adjacency_matrix_symmetrized(graph);
    let tmap = point_poly_map.transpose();
    let get_poly_id = |ip: usize| -> i32 {
        let ia = tmap.ia[ip] as usize;
        if ia < tmap.nz { tmap.ja[ia] } else { -1 }
    };
    let ia = d.ia.clone();
    let ja = d.ja.clone();
    for i in 0..n {
        let u = i;
        for j in ia[i] as usize..ia[i + 1] as usize {
            let v = ja[j] as usize;
            if v >= n {
                continue;
            }
            let dist = crate::layout::sfdp::sparse::distance_cropped(x, 2, u, v);
            if grouping[u] != grouping[v] {
                d.a[j] = 1.1 * dist;
            } else if get_poly_id(u) == get_poly_id(v) {
                d.a[j] = dist;
            } else {
                d.a[j] = 0.9 * dist;
            }
        }
    }
    let _ = stress_model(&d, x, 10, rng);
}
fn dot_polygon(
    out: &mut String,
    xp: &[f64],
    yp: &[f64],
    line_width: f64,
    fill: bool,
    cstring: &str,
) {
    if xp.is_empty() {
        return;
    }
    if fill {
        let _ = write!(
            out,
            " c {} -{} C {} -{} P {} ",
            cstring.len(),
            cstring,
            cstring.len(),
            cstring,
            xp.len()
        );
    } else if line_width > 0.0 {
        let sw = format!("{line_width:.6}");
        let _ = write!(
            out,
            " c {} -{} S {} -setlinewidth({}) L {} ",
            cstring.len(),
            cstring,
            sw.len() + 14,
            sw,
            xp.len()
        );
    } else {
        let _ = write!(out, " c {} -{} L {} ", cstring.len(), cstring, xp.len());
    }
    for i in 0..xp.len() {
        let _ = write!(out, " {:.6} {:.6}", xp[i], yp[i]);
    }
}
#[allow(
    clippy::too_many_arguments,
    reason = "port of upstream plot_dot_polygons parameter list"
)]
fn plot_dot_polygons(
    out: &mut String,
    line_width: f64,
    line_color: Option<&str>,
    polys: &Matrix,
    x_poly: &[f64],
    polys_groups: &[i32],
    rgb: Option<(&[f32], &[f32], &[f32])>,
    opacity: Option<&str>,
) {
    let npolys = polys.m;
    if npolys == 0 || polys.nz == 0 {
        return;
    }
    let ia = &polys.ia;
    let ja = &polys.ja;
    let fill = false;
    let use_line = line_width >= 0.0;
    let mut cstring = "#aaaaaaff".to_string();
    let mut xp: Vec<f64> = Vec::new();
    let mut yp: Vec<f64> = Vec::new();
    let mut first = int_at(polys, 0).abs();
    let mut ipoly = first + 1;
    for i in 0..npolys {
        for j in ia[i] as usize..ia[i + 1] as usize {
            let v = int_at(polys, j);
            if v.abs() != ipoly {
                ipoly = v.abs();
                if let Some((r, g, b)) = rgb {
                    let grp = polys_groups[i] as usize;
                    if grp < r.len() && grp < g.len() && grp < b.len() {
                        cstring = rgb2hex(r[grp], g[grp], b[grp], opacity);
                    }
                }
                dot_polygon(out, &xp, &yp, line_width, fill, &cstring);
                xp.clear();
                yp.clear();
            }
            let idx = ja[j] as usize;
            if idx * 2 + 1 < x_poly.len() {
                xp.push(x_poly[2 * idx]);
                yp.push(x_poly[2 * idx + 1]);
            }
        }
        if use_line {
            dot_polygon(out, &xp, &yp, line_width, fill, line_color.unwrap_or(""));
        } else {
            dot_polygon(out, &xp, &yp, -1.0, true, &cstring);
        }
    }
    let _ = &mut first;
}
#[allow(
    clippy::too_many_arguments,
    reason = "port of upstream plot_dot_map parameter list"
)]
pub(crate) fn plot_dot_map(
    g: &mut Graph,
    geom: &MapGeometry,
    line_width: f64,
    line_color: &str,
    rgb: Option<(&[f32], &[f32], &[f32])>,
    opacity: Option<&str>,
    plot_edges: bool,
) {
    let mut sbuff = String::new();
    if rgb.is_some() {
        plot_dot_polygons(
            &mut sbuff,
            -1.0,
            None,
            &geom.polys,
            &geom.x_poly,
            &geom.polys_groups,
            rgb,
            opacity,
        );
    }
    if line_width >= 0.0 {
        plot_dot_polygons(
            &mut sbuff,
            line_width,
            Some(line_color),
            &geom.poly_lines,
            &geom.x_poly,
            &geom.polys_groups,
            None,
            None,
        );
    }
    g.set_attr(&[], AttrCat::Node, "margin", "0");
    g.set_attr(&[], AttrCat::Node, "width", "0.0001");
    g.set_attr(&[], AttrCat::Node, "height", "0.0001");
    g.set_attr(&[], AttrCat::Node, "shape", "plaintext");
    g.set_attr(&[], AttrCat::Node, "margin", "0");
    g.set_attr(&[], AttrCat::Node, "fontname", "Helvetica-Bold");
    g.set_attr(&[], AttrCat::Graph, "outputorder", "edgesfirst");
    g.set_attr(&[], AttrCat::Graph, "bgcolor", "#dae2ff");
    if !plot_edges {
        g.set_attr(&[], AttrCat::Edge, "style", "invis");
    }
    g.set_attr(&[], AttrCat::Graph, "_background", &sbuff);
}
#[derive(Clone)]
pub struct GvMapParams {
    pub include_ok_points: bool,
    pub bbox_margin: f64,
    pub nrandom: i32,
    pub nedgep: i32,
    pub shore_depth_tol: f64,
    pub maxcluster: i32,
    pub seed: i32,
    pub color_scheme: i32,
    pub color_scheme_str: Option<String>,
    pub color_optimize: bool,
    pub opacity: String,
    pub line_width: f64,
    pub line_color: String,
    pub plot_edges: bool,
    pub verbose: bool,
    pub improve_contiguity_n: i32,
    pub nart: i32,
    pub highlight_cluster: i32,
    pub use_clusters: bool,
    pub cluster_method: i32,
}
pub fn make_map(g: &mut Graph, opts: &GvMapParams) -> i32 {
    let mut imported = import_coord_clusters_from_dot(
        g,
        opts.maxcluster,
        opts.color_scheme,
        opts.cluster_method,
        opts.use_clusters,
    );
    let Some(mut x) = imported.x.clone() else {
        return -1;
    };
    let n = imported.nodes.len();
    let widths = imported.label_sizes.clone();
    if widths.len() < 2 * n {
        return -1;
    }
    let grouping = imported.clusters.clone();
    let mut highlight = opts.highlight_cluster;
    if highlight != 0 {
        let found = grouping.iter().take(n).any(|&v| v == highlight);
        if !found {
            crate::common::raw_stderr(&format!(
                "Highlighted cluster {highlight} not found - ignored\n"
            ));
            highlight = 0;
        }
    }
    let mut rng = Rng::new(1);
    let nart0 = opts.nart;
    let mut nart = nart0;
    let mut mapdata = match make_map_from_rectangle_groups(
        opts.include_ok_points,
        n,
        &x,
        Some(&widths),
        &grouping,
        Some(&imported.graph),
        opts.bbox_margin,
        opts.nrandom,
        &mut nart,
        opts.nedgep,
        opts.shore_depth_tol,
        highlight,
        &mut rng,
    ) {
        Ok(v) => v,
        Err(()) => return -1,
    };
    let mut rgb_r = imported.rgb_r.clone();
    let mut rgb_g = imported.rgb_g.clone();
    let mut rgb_b = imported.rgb_b.clone();
    if opts.color_optimize
        && mapdata.country_graph.is_some()
        && rgb_r.is_some()
        && rgb_g.is_some()
        && rgb_b.is_some()
    {
        if let (Some(r), Some(gg), Some(b), Some(cg)) = (
            rgb_r.as_mut(),
            rgb_g.as_mut(),
            rgb_b.as_mut(),
            mapdata.country_graph.as_ref(),
        ) {
            map_optimal_coloring(opts.seed, cg, r, gg, b, &mut rng);
        }
    } else if let Some(scheme) = &opts.color_scheme_str {
        let Some(cg) = mapdata.country_graph.as_ref() else {
            return -1;
        };
        let (r, gg, b) = map_palette_optimal_coloring(scheme, cg);
        rgb_r = r;
        rgb_g = gg;
        rgb_b = b;
    }
    if opts.improve_contiguity_n != 0 {
        for _ in 0..opts.improve_contiguity_n {
            improve_contiguity(
                n,
                &grouping,
                &mapdata.poly_point_map,
                &mut x,
                &imported.graph,
                &mut rng,
            );
            nart = nart0;
            if let Ok(next) = make_map_from_rectangle_groups(
                opts.include_ok_points,
                n,
                &x,
                Some(&widths),
                &grouping,
                Some(&imported.graph),
                opts.bbox_margin,
                opts.nrandom,
                &mut nart,
                opts.nedgep,
                opts.shore_depth_tol,
                highlight,
                &mut rng,
            ) {
                mapdata = next;
            } else {
                return -1;
            }
        }
        let d = Matrix::get_real_adjacency_matrix_symmetrized(&imported.graph);
        remove_overlap(
            2,
            &d,
            &mut x,
            Some(&widths),
            1000,
            5000.0,
            true,
            rng.inner_mut(),
        );
        nart = nart0;
        if let Ok(next) = make_map_from_rectangle_groups(
            opts.include_ok_points,
            n,
            &x,
            Some(&widths),
            &grouping,
            Some(&imported.graph),
            opts.bbox_margin,
            opts.nrandom,
            &mut nart,
            opts.nedgep,
            opts.shore_depth_tol,
            highlight,
            &mut rng,
        ) {
            mapdata = next;
        } else {
            return -1;
        }
    }
    imported.clusters.clone_from(&grouping);
    imported.rgb_r.clone_from(&rgb_r);
    imported.rgb_g.clone_from(&rgb_g);
    imported.rgb_b.clone_from(&rgb_b);
    dot_set_cluster_color(g, &imported);
    let rgb = match (&rgb_r, &rgb_g, &rgb_b) {
        (Some(r), Some(gg), Some(b)) => Some((r.as_slice(), gg.as_slice(), b.as_slice())),
        _ => None,
    };
    let opacity = if opts.opacity.is_empty() {
        None
    } else {
        Some(opts.opacity.as_str())
    };
    plot_dot_map(
        g,
        &mapdata,
        opts.line_width,
        &opts.line_color,
        rgb,
        opacity,
        opts.plot_edges,
    );
    let _ = opts.verbose;
    0
}
use crate::common::iter::IteratorExt as _;
