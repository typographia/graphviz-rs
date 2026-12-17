//! `lib/sparse/{clustering,mq}.c` — multilevel modularity / modularity quality
//! clustering for gvmap's country graph.
use crate::layout::sfdp::sparse::{CoordMatrix, MatType, Matrix};
fn get_mq(a: &Matrix, assignment: &[i32]) -> (i32, f64, f64, f64, Vec<f64>) {
    let n = a.m;
    let mut counts = vec![0i32; n];
    let mut ncluster = 0i32;
    for &c in assignment.iter().take(n) {
        if counts[c as usize] == 0 {
            ncluster += 1;
        }
        counts[c as usize] += 1;
    }
    let k = ncluster;
    let mut mq_in = 0.0f64;
    let mut mq_out = 0.0f64;
    let mut dout = vec![0.0f64; n];
    let a_real = if a.ty == MatType::Real { Some(a) } else { None };
    for i in 0..n {
        let c = assignment[i];
        let vi = counts[c as usize] as f64;
        for j in a.ia[i]..a.ia[i + 1] {
            let jj = a.ja[j as usize] as usize;
            if jj >= i {
                continue;
            }
            let vj = counts[assignment[jj] as usize] as f64;
            let val = if let Some(ar) = a_real {
                ar.a[j as usize]
            } else {
                1.0
            };
            if assignment[jj] == c {
                mq_in += val / (vi * vi);
            } else {
                mq_out += val / (vi * vj);
            }
        }
        for j in a.ia[i]..a.ia[i + 1] {
            let jj = a.ja[j as usize] as usize;
            if jj == i {
                continue;
            }
            let val = if let Some(ar) = a_real {
                ar.a[j as usize]
            } else {
                1.0
            };
            dout[i] += val / counts[assignment[jj] as usize] as f64;
        }
    }
    let mq = if k > 1 {
        2.0 * (mq_in / k as f64 - mq_out / (k as f64 * (k as f64 - 1.0)))
    } else {
        2.0 * mq_in
    };
    (k, mq, mq_in, mq_out, dout)
}
struct ModGrid {
    level: i32,
    n: usize,
    a: Matrix,
    p: Option<Matrix>,
    next: Option<Box<ModGrid>>,
    matching: Vec<i32>,
    modularity: f64,
    deg_total: f64,
    deg: Vec<f64>,
    agglomerate: bool,
}
impl ModGrid {
    fn new(a: Matrix, level: i32) -> ModGrid {
        let n = a.m;
        let mut grid = ModGrid {
            level,
            n,
            a,
            p: None,
            next: None,
            matching: vec![0; n],
            modularity: 0.0,
            deg_total: 0.0,
            deg: Vec::new(),
            agglomerate: false,
        };
        if level == 0 {
            let mut deg = vec![0.0f64; n];
            let mut indeg = vec![0.0f64; n];
            let mut deg_total = 0.0f64;
            for i in 0..n {
                for j in grid.a.ia[i]..grid.a.ia[i + 1] {
                    let jj = j as usize;
                    deg[i] += grid.a.a[jj];
                    if grid.a.ja[jj] as usize == i {
                        indeg[i] = grid.a.a[jj];
                    }
                }
                deg_total += deg[i];
            }
            if deg_total < 1.0 {
                deg_total = 1.0;
            }
            let mut modularity = 0.0;
            for i in 0..n {
                modularity += (indeg[i] - deg[i] * deg[i] / deg_total) / deg_total;
            }
            grid.deg = deg;
            grid.deg_total = deg_total;
            grid.modularity = modularity;
        }
        grid
    }
}
fn mod_establish(mut grid: ModGrid, target: i32) -> ModGrid {
    let n = grid.n;
    let level = grid.level;
    let mut matching = vec![-1i32; n];
    let mut nc = 0i32;
    let modularity = grid.modularity;
    let mut total_gain = 0.0f64;
    let inv_deg_total = 1.0 / grid.deg_total;
    let mut deg_new = vec![0.0f64; n];
    let mut deg_inter = vec![0.0f64; n];
    let mut mask = vec![-1i32; n];
    for i in 0..n {
        if matching[i] != -1 {
            continue;
        }
        for j in grid.a.ia[i]..grid.a.ia[i + 1] {
            let jj = grid.a.ja[j as usize] as usize;
            if jj == i {
                continue;
            }
            let jc = matching[jj];
            if jc != -1 {
                let jcu = jc as usize;
                if mask[jcu] != i as i32 {
                    mask[jcu] = i as i32;
                    deg_inter[jcu] = grid.a.a[j as usize];
                } else {
                    deg_inter[jcu] += grid.a.a[j as usize];
                }
            }
        }
        let mut maxgain = 0.0f64;
        let mut jmax: i32 = -1;
        for j in grid.a.ia[i]..grid.a.ia[i + 1] {
            let jj = grid.a.ja[j as usize] as usize;
            if jj == i {
                continue;
            }
            let jc = matching[jj];
            let gain = if jc == -1 {
                (2.0 * grid.a.a[j as usize] - 2.0 * grid.deg[i] * grid.deg[jj] * inv_deg_total)
                    * inv_deg_total
            } else {
                let jcu = jc as usize;
                if deg_inter[jcu] > 0.0 {
                    let g = (2.0 * deg_inter[jcu]
                        - 2.0 * grid.deg[i] * deg_new[jcu] * inv_deg_total)
                        * inv_deg_total;
                    deg_inter[jcu] = -1.0;
                    g
                } else {
                    -1.0
                }
            };
            if jmax < 0 || gain > maxgain {
                maxgain = gain;
                jmax = jj as i32;
            }
        }
        if maxgain > 0.0 || grid.agglomerate {
            total_gain += maxgain;
            let jc = if jmax >= 0 {
                matching[jmax as usize]
            } else {
                -1
            };
            if jc == -1 {
                if jmax >= 0 {
                    matching[i] = nc;
                    matching[jmax as usize] = nc;
                    deg_new[nc as usize] = grid.deg[i] + grid.deg[jmax as usize];
                } else {
                    matching[i] = nc;
                    deg_new[nc as usize] = grid.deg[i];
                }
                nc += 1;
            } else {
                let jcu = jc as usize;
                deg_new[jcu] += grid.deg[i];
                matching[i] = jc;
            }
        } else {
            matching[i] = nc;
            deg_new[nc as usize] = grid.deg[i];
            nc += 1;
        }
    }
    if target > 0 {
        if nc <= target && n >= target as usize {
            if n - target as usize <= target as usize - nc as usize {
                for v in matching.iter_mut() {
                    *v = 0;
                }
                for (i, v) in matching.iter_mut().enumerate() {
                    *v = i as i32;
                }
                grid.matching = matching;
                return grid;
            }
        } else if n < target as usize {
            for (i, v) in matching.iter_mut().enumerate() {
                *v = i as i32;
            }
            grid.matching = matching;
            return grid;
        }
    }
    let _ = modularity;
    grid.matching = matching;
    if nc >= 1 && (total_gain > 0.0 || (nc as usize) < n) {
        let mut r0 = CoordMatrix::new(nc as usize, n as i32, MatType::Real);
        for i in 0..n {
            r0.add_real(grid.matching[i], i as i32, 1.0);
        }
        let rmat = r0.into_csr(true);
        let p = rmat.transpose();
        let b = Matrix::multiply(&rmat, &grid.a);
        let ca = Matrix::multiply(&b, &p);
        grid.p = Some(p);
        let mut cgrid = ModGrid::new(ca, level + 1);
        cgrid.deg = deg_new;
        cgrid.modularity = grid.modularity + total_gain;
        cgrid.deg_total = grid.deg_total;
        let cgrid = mod_establish(cgrid, target);
        grid.next = Some(Box::new(cgrid));
    } else if target > 0 && nc > target && !grid.agglomerate {
        grid.agglomerate = true;
        return mod_establish(grid, target);
    } else {
        for (i, v) in grid.matching.iter_mut().enumerate() {
            *v = i as i32;
        }
    }
    grid
}
pub(crate) fn modularity_clustering(
    a0: &Matrix,
    inplace: bool,
    maxcluster: i32,
) -> (i32, Vec<i32>, f64) {
    let mut a = a0.copy();
    let mut b = a.symmetrize(false);
    if !inplace {
        b = a.copy();
    }
    b.remove_diagonal();
    let _ = &mut a;
    let root = ModGrid::new(b, 0);
    let root = mod_establish(root, maxcluster);
    let mut path: Vec<&ModGrid> = Vec::new();
    let mut cur = &root;
    loop {
        path.push(cur);
        if let Some(ref next) = cur.next {
            cur = next;
        } else {
            break;
        }
    }
    let deepest = *path.last().unwrap();
    let nclusters = deepest.n as i32;
    let modularity = deepest.modularity;
    let mut u: Vec<f64> = deepest.matching.iter().map_collect(|&v| v as f64);
    for idx in (0..path.len() - 1).rev() {
        let p = path[idx].p.as_ref().expect("parent prolongation");
        let mut v = vec![0.0f64; p.m];
        p.multiply_vector(&u, &mut v);
        u = v;
    }
    let assignment: Vec<i32> = u.iter().map_collect(|&v| v as i32);
    (nclusters, assignment, modularity)
}
struct MqGrid {
    level: i32,
    n: usize,
    a: Matrix,
    p: Option<Matrix>,
    next: Option<Box<MqGrid>>,
    matching: Vec<i32>,
    mq: f64,
    mq_in: f64,
    mq_out: f64,
    dout: Vec<f64>,
    deg_intra: Vec<f64>,
    wgt: Vec<f64>,
    ncluster: i32,
}
impl MqGrid {
    fn new(a: Matrix, level: i32) -> MqGrid {
        let n = a.m;
        let mut grid = MqGrid {
            level,
            n,
            a,
            p: None,
            next: None,
            matching: vec![0; n],
            mq: 0.0,
            mq_in: 0.0,
            mq_out: 0.0,
            dout: Vec::new(),
            deg_intra: Vec::new(),
            wgt: Vec::new(),
            ncluster: 0,
        };
        if level == 0 {
            let mut deg_intra = vec![0.0f64; n];
            for v in deg_intra.iter_mut() {
                *v = 0.0;
            }
            let wgt = vec![1.0f64; n];
            for (i, v) in grid.matching.iter_mut().enumerate() {
                *v = i as i32;
            }
            let (ncluster, mq, mq_in, mq_out, dout) = get_mq(&grid.a, &grid.matching);
            grid.deg_intra = deg_intra;
            grid.wgt = wgt;
            grid.mq = mq;
            grid.mq_in = mq_in;
            grid.mq_out = mq_out;
            grid.dout = dout;
            grid.ncluster = ncluster;
        }
        grid
    }
}
fn mq_establish(mut grid: MqGrid, maxcluster: i32) -> MqGrid {
    let n = grid.n;
    let level = grid.level;
    let mut matching = vec![-1i32; n];
    let mut nc = 0i32;
    let mut nclusters = n as i32;
    let mut mq = grid.mq;
    let mut mq_in = grid.mq_in;
    let mut mq_out = grid.mq_out;
    let mut total_gain = 0.0f64;
    let mut deg_intra_new = vec![0.0f64; n];
    let mut wgt_new = vec![0.0f64; n];
    let mut deg_inter = vec![0.0f64; n];
    let mut dout_new = vec![0.0f64; n];
    let mut mask = vec![-1i32; n];
    let mut dout = grid.dout.clone();
    let mut neighbors: Vec<Vec<i32>> = vec![Vec::new(); n];
    for i in 0..n {
        if matching[i] != -1 {
            continue;
        }
        for j in grid.a.ia[i]..grid.a.ia[i + 1] {
            let jj = grid.a.ja[j as usize] as usize;
            if jj == i {
                continue;
            }
            let jc = matching[jj];
            if jc != -1 {
                let jcu = jc as usize;
                if mask[jcu] != i as i32 {
                    mask[jcu] = i as i32;
                    deg_inter[jcu] = grid.a.a[j as usize];
                } else {
                    deg_inter[jcu] += grid.a.a[j as usize];
                }
            }
        }
        let deg_in_i = grid.deg_intra[i];
        let wgt_i = grid.wgt[i];
        let dout_i = dout[i];
        let mut maxgain = 0.0f64;
        let mut jmax: i32 = -1;
        let mut amax = 0.0f64;
        let mut dout_max = 0.0f64;
        let mut wgt_jmax = 0.0f64;
        let mut mq_max = 0.0f64;
        let mut mq_in_max = 0.0f64;
        let mut mq_out_max = 0.0f64;
        for j in grid.a.ia[i]..grid.a.ia[i + 1] {
            let jj = grid.a.ja[j as usize] as usize;
            if jj == i {
                continue;
            }
            let jc = matching[jj];
            let (a_ij, wgt_j, deg_in_j, dout_j) = if jc == -1 {
                (
                    grid.a.a[j as usize],
                    grid.wgt[jj],
                    grid.deg_intra[jj],
                    dout[jj],
                )
            } else {
                let jcu = jc as usize;
                if deg_inter[jcu] < 0.0 {
                    continue;
                }
                let a_ij = deg_inter[jcu];
                let wj = wgt_new[jcu];
                deg_inter[jcu] = -1.0;
                let dij = deg_intra_new[jcu];
                let dj = dout_new[jcu];
                (a_ij, wj, dij, dj)
            };
            let mq_in_new = mq_in - deg_in_i / wgt_i.powf(2.0) - deg_in_j / wgt_j.powf(2.0)
                + (deg_in_i + deg_in_j + a_ij) / (wgt_i + wgt_j).powf(2.0);
            let mq_out_new =
                mq_out - dout_i / wgt_i - dout_j / wgt_j + (dout_i + dout_j) / (wgt_i + wgt_j);
            let mq_new = if nclusters > 2 {
                2.0 * (mq_in_new / (nclusters as f64 - 1.0)
                    - mq_out_new / ((nclusters as f64 - 1.0) * (nclusters as f64 - 2.0)))
            } else {
                2.0 * mq_in_new / (nclusters as f64 - 1.0)
            };
            let gain = mq_new - mq;
            if j == grid.a.ia[i] || gain > maxgain {
                maxgain = gain;
                jmax = jj as i32;
                amax = a_ij;
                dout_max = dout_j;
                wgt_jmax = wgt_j;
                mq_max = mq_new;
                mq_in_max = mq_in_new;
                mq_out_max = mq_out_new;
            }
        }
        if maxgain > 0.0 || (nc >= 1 && nc > maxcluster) {
            total_gain += maxgain;
            let jc = if jmax >= 0 {
                matching[jmax as usize]
            } else {
                -1
            };
            if jc == -1 {
                if jmax >= 0 {
                    let jmaxu = jmax as usize;
                    neighbors[nc as usize].push(jmax);
                    neighbors[nc as usize].push(i as i32);
                    dout_new[nc as usize] = dout_i + dout_max;
                    matching[i] = nc;
                    matching[jmaxu] = nc;
                    wgt_new[nc as usize] = grid.wgt[i] + grid.wgt[jmaxu];
                    deg_intra_new[nc as usize] = grid.deg_intra[i] + grid.deg_intra[jmaxu] + amax;
                    nc += 1;
                } else {
                    neighbors[nc as usize].push(i as i32);
                    matching[i] = nc;
                    dout_new[nc as usize] = dout_i;
                    wgt_new[nc as usize] = grid.wgt[i];
                    deg_intra_new[nc as usize] = grid.deg_intra[i];
                    nc += 1;
                }
            } else {
                let jcu = jc as usize;
                neighbors[jcu].push(i as i32);
                dout_new[jcu] = dout_i + dout_max;
                wgt_new[jcu] += grid.wgt[i];
                matching[i] = jc;
                deg_intra_new[jcu] += grid.deg_intra[i] + amax;
            }
            mq = mq_max;
            mq_in = mq_in_max;
            mq_out = mq_out_max;
            nclusters -= 1;
        } else {
            neighbors[nc as usize].push(i as i32);
            matching[i] = nc;
            deg_intra_new[nc as usize] = grid.deg_intra[i];
            wgt_new[nc as usize] = grid.wgt[i];
            nc += 1;
        }
        let jc_u = matching[i] as usize;
        for &k in neighbors[jc_u].iter().rev() {
            mask[k as usize] = (n + i) as i32;
        }
        for &k in neighbors[jc_u].iter().rev() {
            let ku = k as usize;
            for j in grid.a.ia[ku]..grid.a.ia[ku + 1] {
                let jj = grid.a.ja[j as usize] as usize;
                if mask[jj] == (n + i) as i32 {
                    continue;
                }
                let matchc = matching[jj];
                let val = grid.a.a[j as usize];
                if matchc == -1 {
                    if ku == i {
                        dout[jj] += -val / wgt_i + val / (wgt_i + wgt_jmax);
                    } else {
                        dout[jj] += -val / wgt_jmax + val / (wgt_i + wgt_jmax);
                    }
                } else {
                    let mcu = matchc as usize;
                    if ku == i {
                        dout_new[mcu] += -val / wgt_i + val / (wgt_i + wgt_jmax);
                    } else {
                        dout_new[mcu] += -val / wgt_jmax + val / (wgt_i + wgt_jmax);
                    }
                }
            }
        }
    }
    grid.matching = matching;
    grid.dout = dout;
    if nc >= 1 && (total_gain > 0.0 || (nc as usize) < n) {
        let mut r0 = CoordMatrix::new(nc as usize, n as i32, MatType::Real);
        for i in 0..n {
            r0.add_real(grid.matching[i], i as i32, 1.0);
        }
        let rmat = r0.into_csr(true);
        let p = rmat.transpose();
        let b = Matrix::multiply(&rmat, &grid.a);
        let ca = Matrix::multiply(&b, &p);
        grid.p = Some(p);
        deg_intra_new.truncate(nc as usize);
        wgt_new.truncate(nc as usize);
        dout_new.truncate(nc as usize);
        let mut cgrid = MqGrid::new(ca, level + 1);
        cgrid.deg_intra = deg_intra_new;
        cgrid.wgt = wgt_new;
        cgrid.dout = dout_new;
        cgrid.mq = grid.mq + total_gain;
        let cgrid = mq_establish(cgrid, maxcluster);
        grid.next = Some(Box::new(cgrid));
    } else {
        for (i, v) in grid.matching.iter_mut().enumerate() {
            *v = i as i32;
        }
    }
    grid
}
pub(crate) fn mq_clustering(a0: &Matrix, maxcluster: i32) -> (i32, Vec<i32>, f64) {
    let maxcluster = if maxcluster <= 0 {
        a0.m as i32
    } else {
        maxcluster
    };
    let mut a_work = a0.copy();
    let a = if !a_work.is_symmetric(false) || a_work.ty != MatType::Real {
        Matrix::get_real_adjacency_matrix_symmetrized(&a_work)
    } else {
        a_work
    };
    let mut b = a.copy();
    b.symmetrize(false);
    b.remove_diagonal();
    let root = MqGrid::new(b, 0);
    let root = mq_establish(root, maxcluster);
    let mut path: Vec<&MqGrid> = Vec::new();
    let mut cur = &root;
    loop {
        path.push(cur);
        if let Some(ref next) = cur.next {
            cur = next;
        } else {
            break;
        }
    }
    let deepest = *path.last().unwrap();
    let nclusters = deepest.n as i32;
    let mq = deepest.mq;
    let mut u: Vec<f64> = deepest.matching.iter().map_collect(|&v| v as f64);
    for idx in (0..path.len() - 1).rev() {
        let p = path[idx].p.as_ref().expect("parent prolongation");
        let mut v = vec![0.0f64; p.m];
        p.multiply_vector(&u, &mut v);
        u = v;
    }
    let assignment: Vec<i32> = u.iter().map_collect(|&v| v as i32);
    (nclusters, assignment, mq)
}
use crate::common::iter::IteratorExt as _;
