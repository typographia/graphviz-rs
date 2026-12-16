//! The `lib/sparse` slices the sfdp engine alone drives (W8): the CSR
#![allow(
    dead_code,
    reason = "module transcribed from C; unwired shapes kept for parity"
)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum MatType {
    Real,
    Pattern,
}
const SYMMETRY_EPSILON: f64 = 0.0000001;
#[derive(Clone)]
pub(crate) struct Matrix {
    pub m: usize,
    pub n: i32,
    pub nz: usize,
    pub ia: Vec<i32>,
    pub ja: Vec<i32>,
    pub a: Vec<f64>,
    pub ty: MatType,
    pub is_symmetric: bool,
    pub is_pattern_symmetric: bool,
}
impl Matrix {
    pub(crate) fn new(m: usize, n: i32, nz: usize, ty: MatType) -> Matrix {
        Matrix {
            m,
            n,
            nz: 0,
            ia: vec![0; m + 1],
            ja: vec![0; nz],
            a: if ty == MatType::Real {
                vec![0.0; nz]
            } else {
                Vec::new()
            },
            ty,
            is_symmetric: false,
            is_pattern_symmetric: false,
        }
    }
    pub(crate) fn from_coordinate_arrays(
        irn: &[i32],
        jcn: &[i32],
        val: &[f64],
        m: usize,
        n: i32,
    ) -> Matrix {
        debug_assert_eq!(irn.len(), jcn.len());
        let nz = irn.len();
        let mut a = Matrix::new(m, n, nz, MatType::Real);
        for &r in irn {
            a.ia[r as usize + 1] += 1;
        }
        for i in 0..m {
            a.ia[i + 1] += a.ia[i];
        }
        for i in 0..nz {
            let r = irn[i] as usize;
            let slot = a.ia[r] as usize;
            a.a[slot] = val[i];
            a.ja[slot] = jcn[i];
            a.ia[r] += 1;
        }
        for i in (1..=m).rev() {
            a.ia[i] = a.ia[i - 1];
        }
        a.ia[0] = 0;
        a.nz = nz;
        a.sum_repeat_entries();
        a
    }
    pub(crate) fn sum_repeat_entries(&mut self) {
        debug_assert!(self.ty == MatType::Real);
        let n = self.n as usize;
        let mut mask = vec![-1i32; n];
        let mut nz: usize = 0;
        let mut sta: usize = self.ia[0] as usize;
        for i in 0..self.m {
            for j in sta..self.ia[i + 1] as usize {
                let jc = self.ja[j] as usize;
                if mask[jc] < self.ia[i] {
                    self.ja[nz] = jc as i32;
                    self.a[nz] = self.a[j];
                    mask[jc] = nz as i32;
                    nz += 1;
                } else {
                    debug_assert_eq!(self.ja[mask[jc] as usize], jc as i32);
                    self.a[mask[jc] as usize] += self.a[j];
                }
            }
            sta = self.ia[i + 1] as usize;
            self.ia[i + 1] = nz as i32;
        }
        self.nz = nz;
    }
    pub(crate) fn transpose(&self) -> Matrix {
        let m = self.m;
        let n = self.n as usize;
        let nz = self.nz;
        let mut b = Matrix::new(n, m as i32, nz, self.ty);
        b.nz = nz;
        for i in 0..m {
            for j in self.ia[i]..self.ia[i + 1] {
                b.ia[self.ja[j as usize] as usize + 1] += 1;
            }
        }
        for i in 0..n {
            b.ia[i + 1] += b.ia[i];
        }
        for i in 0..m {
            for j in self.ia[i]..self.ia[i + 1] {
                let jj = self.ja[j as usize] as usize;
                let slot = b.ia[jj] as usize;
                b.ja[slot] = i as i32;
                if self.ty == MatType::Real {
                    b.a[slot] = self.a[j as usize];
                }
                b.ia[jj] += 1;
            }
        }
        for i in (0..n).rev() {
            b.ia[i + 1] = b.ia[i];
        }
        b.ia[0] = 0;
        b
    }
    pub(crate) fn is_symmetric(&mut self, test_pattern_symmetry_only: bool) -> bool {
        if self.is_symmetric {
            return true;
        }
        if test_pattern_symmetry_only && self.is_pattern_symmetric {
            return true;
        }
        if self.m != self.n as usize {
            return false;
        }
        let b = self.transpose();
        let m = self.m;
        let mut mask = vec![-1i32; m];
        if self.ty == MatType::Real {
            for i in 0..=m {
                if self.ia[i] != b.ia[i] {
                    return false;
                }
            }
        }
        let mut res = true;
        'rows: for i in 0..m {
            for j in self.ia[i]..self.ia[i + 1] {
                mask[self.ja[j as usize] as usize] = j;
            }
            for j in b.ia[i]..b.ia[i + 1] {
                if mask[b.ja[j as usize] as usize] < self.ia[i] {
                    res = false;
                    break 'rows;
                }
            }
            if self.ty == MatType::Real {
                for j in b.ia[i]..b.ia[i + 1] {
                    let jj = b.ja[j as usize] as usize;
                    let slot = mask[jj] as usize;
                    if (b.a[j as usize] - self.a[slot]).abs() > SYMMETRY_EPSILON {
                        res = false;
                        break 'rows;
                    }
                }
            }
        }
        if res {
            if !test_pattern_symmetry_only {
                self.is_symmetric = true;
            }
            self.is_pattern_symmetric = true;
        }
        res
    }
    pub(crate) fn copy(&self) -> Matrix {
        let nz = self.ia[self.m] as usize;
        let mut b = Matrix::new(self.m, self.n, nz, self.ty);
        b.ia.copy_from_slice(&self.ia);
        b.ja.copy_from_slice(&self.ja[..nz]);
        if self.ty == MatType::Real {
            b.a.copy_from_slice(&self.a[..nz]);
        }
        b.is_pattern_symmetric = self.is_pattern_symmetric;
        b.is_symmetric = self.is_symmetric;
        b.nz = nz;
        b
    }
    pub(crate) fn symmetrize(&mut self, pattern_symmetric_only: bool) -> Matrix {
        if self.is_symmetric_check(pattern_symmetric_only) {
            return self.copy();
        }
        let b = self.transpose();
        let mut a = Matrix::add(self, &b);
        a.is_symmetric = true;
        a.is_pattern_symmetric = true;
        a
    }
    fn is_symmetric_check(&mut self, pattern_only: bool) -> bool {
        if pattern_only {
            if self.is_symmetric || self.is_pattern_symmetric {
                return true;
            }
            if self.m != self.n as usize {
                return false;
            }
            let b = self.transpose();
            let m = self.m;
            let mut mask = vec![-1i32; m];
            let mut res = true;
            'rows: for i in 0..m {
                for j in self.ia[i]..self.ia[i + 1] {
                    mask[self.ja[j as usize] as usize] = j;
                }
                for j in b.ia[i]..b.ia[i + 1] {
                    if mask[b.ja[j as usize] as usize] < self.ia[i] {
                        res = false;
                        break 'rows;
                    }
                }
            }
            if res {
                self.is_pattern_symmetric = true;
            }
            res
        } else {
            self.is_symmetric(false)
        }
    }
    pub(crate) fn add(a: &Matrix, b: &Matrix) -> Matrix {
        debug_assert!(a.ty == b.ty);
        let pattern = a.ty == MatType::Pattern;
        let m = a.m;
        let n = a.n;
        let nzmax = a.nz + b.nz;
        let mut c = Matrix::new(m, n, nzmax, a.ty);
        let mut mask = vec![-1i32; n as usize];
        let mut nz: usize = 0;
        c.ia[0] = 0;
        for i in 0..m {
            for j in a.ia[i]..a.ia[i + 1] {
                let jj = j as usize;
                mask[a.ja[jj] as usize] = nz as i32;
                c.ja[nz] = a.ja[jj];
                if !pattern {
                    c.a[nz] = a.a[jj];
                }
                nz += 1;
            }
            for j in b.ia[i]..b.ia[i + 1] {
                let jj = j as usize;
                if mask[b.ja[jj] as usize] < c.ia[i] {
                    c.ja[nz] = b.ja[jj];
                    if !pattern {
                        c.a[nz] = b.a[jj];
                    }
                    nz += 1;
                } else if !pattern {
                    c.a[mask[b.ja[jj] as usize] as usize] += b.a[jj];
                }
            }
            c.ia[i + 1] = nz as i32;
        }
        c.nz = nz;
        c
    }
    pub(crate) fn multiply_dense(&self, v: &[f64], res: &mut [f64], dim: usize) {
        debug_assert!(self.ty == MatType::Real);
        for i in 0..self.m {
            for k in 0..dim {
                res[i * dim + k] = 0.0;
            }
            for j in self.ia[i]..self.ia[i + 1] {
                let jj = j as usize;
                for k in 0..dim {
                    res[i * dim + k] += self.a[jj] * v[self.ja[jj] as usize * dim + k];
                }
            }
        }
    }
    pub(crate) fn multiply_vector(&self, v: &[f64], res: &mut [f64]) {
        debug_assert!(self.ty == MatType::Real);
        for i in 0..self.m {
            res[i] = 0.0;
            for j in self.ia[i]..self.ia[i + 1] {
                let jj = j as usize;
                res[i] += self.a[jj] * v[self.ja[jj] as usize];
            }
        }
    }
    pub(crate) fn multiply(a: &Matrix, b: &Matrix) -> Matrix {
        debug_assert!(a.ty == MatType::Real && b.ty == MatType::Real);
        let m = a.m;
        let mut mask = vec![-1i32; b.n as usize];
        let mut nz: usize = 0;
        for i in 0..m {
            for j in a.ia[i]..a.ia[i + 1] {
                let jj = a.ja[j as usize] as usize;
                for k in b.ia[jj]..b.ia[jj + 1] {
                    let jc = b.ja[k as usize] as usize;
                    if mask[jc] != -(i as i32) - 2 {
                        mask[jc] = -(i as i32) - 2;
                        nz += 1;
                    }
                }
            }
        }
        let mut c = Matrix::new(m, b.n, nz, MatType::Real);
        nz = 0;
        c.ia[0] = 0;
        for i in 0..m {
            for j in a.ia[i]..a.ia[i + 1] {
                let ajj = j as usize;
                let jj = a.ja[ajj] as usize;
                for k in b.ia[jj]..b.ia[jj + 1] {
                    let bj = k as usize;
                    let jc = b.ja[bj] as usize;
                    if mask[jc] < c.ia[i] {
                        mask[jc] = nz as i32;
                        c.ja[nz] = b.ja[bj];
                        c.a[nz] = a.a[ajj] * b.a[bj];
                        nz += 1;
                    } else {
                        debug_assert_eq!(c.ja[mask[jc] as usize], b.ja[bj]);
                        c.a[mask[jc] as usize] += a.a[ajj] * b.a[bj];
                    }
                }
            }
            c.ia[i + 1] = nz as i32;
        }
        c.nz = nz;
        c
    }
    pub(crate) fn multiply3(a: &Matrix, b: &Matrix, c: &Matrix) -> Matrix {
        debug_assert!(a.ty == MatType::Real && b.ty == MatType::Real && c.ty == MatType::Real);
        let m = a.m;
        let mut mask = vec![-1i32; c.n as usize];
        let mut nz: usize = 0;
        for i in 0..m {
            for j in a.ia[i]..a.ia[i + 1] {
                let jj = a.ja[j as usize] as usize;
                for l in b.ia[jj]..b.ia[jj + 1] {
                    let ll = b.ja[l as usize] as usize;
                    for k in c.ia[ll]..c.ia[ll + 1] {
                        let kc = c.ja[k as usize] as usize;
                        if mask[kc] != -(i as i32) - 2 {
                            mask[kc] = -(i as i32) - 2;
                            nz += 1;
                        }
                    }
                }
            }
        }
        let mut d = Matrix::new(m, c.n, nz, MatType::Real);
        nz = 0;
        d.ia[0] = 0;
        for i in 0..m {
            for j in a.ia[i]..a.ia[i + 1] {
                let ajj = j as usize;
                let jj = a.ja[ajj] as usize;
                for l in b.ia[jj]..b.ia[jj + 1] {
                    let bl = l as usize;
                    let ll = b.ja[bl] as usize;
                    for k in c.ia[ll]..c.ia[ll + 1] {
                        let ck = k as usize;
                        let kc = c.ja[ck] as usize;
                        if mask[kc] < d.ia[i] {
                            mask[kc] = nz as i32;
                            d.ja[nz] = c.ja[ck];
                            d.a[nz] = a.a[ajj] * b.a[bl] * c.a[ck];
                            nz += 1;
                        } else {
                            debug_assert_eq!(d.ja[mask[kc] as usize], c.ja[ck]);
                            d.a[mask[kc] as usize] += a.a[ajj] * b.a[bl] * c.a[ck];
                        }
                    }
                }
            }
            d.ia[i + 1] = nz as i32;
        }
        d.nz = nz;
        d
    }
    pub(crate) fn remove_diagonal(&mut self) {
        let mut nz: usize = 0;
        let mut sta: usize = self.ia[0] as usize;
        for i in 0..self.m {
            for j in sta..self.ia[i + 1] as usize {
                if self.ja[j] != i as i32 {
                    self.ja[nz] = self.ja[j];
                    if self.ty == MatType::Real {
                        self.a[nz] = self.a[j];
                    }
                    nz += 1;
                }
            }
            sta = self.ia[i + 1] as usize;
            self.ia[i + 1] = nz as i32;
        }
        self.nz = nz;
    }
    pub(crate) fn divide_row_by_degree(&mut self) {
        debug_assert!(self.ty == MatType::Real);
        for i in 0..self.m {
            let deg = (self.ia[i + 1] - self.ia[i]) as f64;
            for j in self.ia[i]..self.ia[i + 1] {
                self.a[j as usize] /= deg;
            }
        }
    }
    pub(crate) fn get_real_adjacency_matrix_symmetrized(a: &Matrix) -> Matrix {
        debug_assert_eq!(a.m, a.n as usize);
        let mut b = Matrix::new(a.m, a.n, a.nz, MatType::Pattern);
        b.ia.copy_from_slice(&a.ia);
        b.ja[..a.nz].copy_from_slice(&a.ja[..a.nz]);
        b.nz = a.nz;
        let mut a = b.symmetrize(true);
        a.remove_diagonal();
        a.a = vec![1.0; a.nz];
        a.ty = MatType::Real;
        a
    }
    pub(crate) fn has_diagonal(&self) -> bool {
        for i in 0..self.m {
            for j in self.ia[i]..self.ia[i + 1] {
                if self.ja[j as usize] == i as i32 {
                    return true;
                }
            }
        }
        false
    }
    pub(crate) fn decompose_to_supervariables(&self) -> (Vec<i32>, Vec<i32>, usize) {
        let n = self.n as usize;
        let mut sup = vec![0i32; n];
        let mut nsuper_off = vec![0i32; n + 2];
        let mut mask = vec![usize::MAX; n];
        let mut newmap = vec![0i32; n];
        nsuper_off[1] = n as i32;
        let mut isup: i32 = 1;
        for i in 0..n {
            sup[i] = 0;
        }
        for i in 0..self.m {
            for j in self.ia[i]..self.ia[i + 1] {
                let isuper = sup[self.ja[j as usize] as usize] as usize;
                nsuper_off[isuper + 1] -= 1;
            }
            for j in self.ia[i]..self.ia[i + 1] {
                let ja_j = self.ja[j as usize] as usize;
                let isuper = sup[ja_j] as usize;
                if mask[isuper] == usize::MAX || mask[isuper] < i {
                    mask[isuper] = i;
                    if nsuper_off[isuper + 1] == 0 {
                        nsuper_off[isuper + 1] = 1;
                        newmap[isuper] = isuper as i32;
                    } else {
                        newmap[isuper] = isup;
                        nsuper_off[(isup + 1) as usize] = 1;
                        sup[ja_j] = isup;
                        isup += 1;
                    }
                } else {
                    sup[ja_j] = newmap[isuper];
                    nsuper_off[(newmap[isuper] + 1) as usize] += 1;
                }
            }
        }
        let mut nsuper: Vec<i32> = nsuper_off[..isup as usize + 1].to_vec();
        nsuper[0] = 0;
        for k in 0..isup as usize {
            nsuper[k + 1] += nsuper[k];
        }
        let mut cluster = vec![0i32; n];
        for i in 0..n {
            let isuper = sup[i] as usize;
            cluster[nsuper[isuper] as usize] = i as i32;
            nsuper[isuper] += 1;
        }
        for k in (1..=isup as usize).rev() {
            nsuper[k] = nsuper[k - 1];
        }
        nsuper[0] = 0;
        (cluster, nsuper, isup as usize)
    }
}
pub(crate) const MINDIST: f64 = 1e-15;
#[inline]
pub(crate) fn distance(x: &[f64], dim: usize, i: usize, j: usize) -> f64 {
    let mut dist = 0.0;
    for k in 0..dim {
        let d = x[i * dim + k] - x[j * dim + k];
        dist += d * d;
    }
    dist.sqrt()
}
#[inline]
pub(crate) fn distance_cropped(x: &[f64], dim: usize, i: usize, j: usize) -> f64 {
    distance(x, dim, i, j).max(MINDIST)
}
#[inline]
pub(crate) fn point_distance(p1: &[f64], p2: &[f64], dim: usize) -> f64 {
    let mut dist = 0.0;
    for i in 0..dim {
        let d = p1[i] - p2[i];
        dist += d * d;
    }
    dist.sqrt()
}
pub(crate) fn vector_product(n: usize, x: &[f64], y: &[f64]) -> f64 {
    let mut res = 0.0;
    for i in 0..n {
        res += x[i] * y[i];
    }
    res
}
pub(crate) fn vector_subtract_to(n: usize, x: &[f64], y: &mut [f64]) {
    for i in 0..n {
        y[i] = x[i] - y[i];
    }
}
pub(crate) fn vector_saxpy(n: usize, x: &[f64], y: &mut [f64], beta: f64) {
    for i in 0..n {
        y[i] = x[i] + beta * y[i];
    }
}
pub(crate) fn vector_saxpy2(n: usize, x: &mut [f64], y: &[f64], beta: f64) {
    for i in 0..n {
        x[i] += beta * y[i];
    }
}
