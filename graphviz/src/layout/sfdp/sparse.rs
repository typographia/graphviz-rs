//! The `lib/sparse` slices the sfdp engine alone drives (W8): the CSR
#![allow(
    dead_code,
    reason = "module transcribed from C; unwired shapes kept for parity"
)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum MatType {
    Real,
    Pattern,
    Integer,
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
    pub int_a: Vec<i32>,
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
            int_a: if ty == MatType::Integer {
                vec![0; nz]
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
        Matrix::from_coordinate_arrays_real(irn, jcn, val, m, n, true)
    }
    pub(crate) fn from_coordinate_arrays_real(
        irn: &[i32],
        jcn: &[i32],
        val: &[f64],
        m: usize,
        n: i32,
        compact: bool,
    ) -> Matrix {
        debug_assert_eq!(irn.len(), jcn.len());
        debug_assert_eq!(irn.len(), val.len());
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
        if compact {
            a.sum_repeat_entries();
        }
        a
    }
    pub(crate) fn from_coordinate_arrays_int(
        irn: &[i32],
        jcn: &[i32],
        val: &[i32],
        m: usize,
        n: i32,
        compact: bool,
    ) -> Matrix {
        debug_assert_eq!(irn.len(), jcn.len());
        debug_assert_eq!(irn.len(), val.len());
        let nz = irn.len();
        let mut a = Matrix::new(m, n, nz, MatType::Integer);
        for &r in irn {
            a.ia[r as usize + 1] += 1;
        }
        for i in 0..m {
            a.ia[i + 1] += a.ia[i];
        }
        for i in 0..nz {
            let r = irn[i] as usize;
            let slot = a.ia[r] as usize;
            a.int_a[slot] = val[i];
            a.ja[slot] = jcn[i];
            a.ia[r] += 1;
        }
        for i in (1..=m).rev() {
            a.ia[i] = a.ia[i - 1];
        }
        a.ia[0] = 0;
        a.nz = nz;
        if compact {
            a.sum_repeat_entries();
        }
        a
    }
    pub(crate) fn from_coordinate_arrays_pattern(
        irn: &[i32],
        jcn: &[i32],
        m: usize,
        n: i32,
        compact: bool,
    ) -> Matrix {
        debug_assert_eq!(irn.len(), jcn.len());
        let nz = irn.len();
        let mut a = Matrix::new(m, n, nz, MatType::Pattern);
        for &r in irn {
            a.ia[r as usize + 1] += 1;
        }
        for i in 0..m {
            a.ia[i + 1] += a.ia[i];
        }
        for i in 0..nz {
            let r = irn[i] as usize;
            let slot = a.ia[r] as usize;
            a.ja[slot] = jcn[i];
            a.ia[r] += 1;
        }
        for i in (1..=m).rev() {
            a.ia[i] = a.ia[i - 1];
        }
        a.ia[0] = 0;
        a.nz = nz;
        if compact {
            a.sum_repeat_entries();
        }
        a
    }
    pub(crate) fn from_raw_csr(
        m: usize,
        n: i32,
        ty: MatType,
        mut ia: Vec<i32>,
        mut ja: Vec<i32>,
        mut a: Vec<f64>,
        mut int_a: Vec<i32>,
    ) -> Matrix {
        let nz = ia[m] as usize;
        ja.truncate(nz);
        a.truncate(nz);
        int_a.truncate(nz);
        if ty != MatType::Real {
            a.clear();
        }
        if ty != MatType::Integer {
            int_a.clear();
        }
        ia.resize(m + 1, 0);
        Matrix {
            m,
            n,
            nz,
            ia,
            ja,
            a,
            int_a,
            ty,
            is_symmetric: false,
            is_pattern_symmetric: false,
        }
    }
    pub(crate) fn sum_repeat_entries(&mut self) {
        let n = self.n as usize;
        let mut mask = vec![-1i32; n];
        let mut nz: usize = 0;
        let mut sta: usize = self.ia[0] as usize;
        for i in 0..self.m {
            for j in sta..self.ia[i + 1] as usize {
                let jc = self.ja[j] as usize;
                if mask[jc] < self.ia[i] {
                    self.ja[nz] = jc as i32;
                    match self.ty {
                        MatType::Real => self.a[nz] = self.a[j],
                        MatType::Integer => self.int_a[nz] = self.int_a[j],
                        MatType::Pattern => {}
                    }
                    mask[jc] = nz as i32;
                    nz += 1;
                } else {
                    debug_assert_eq!(self.ja[mask[jc] as usize], jc as i32);
                    match self.ty {
                        MatType::Real => self.a[mask[jc] as usize] += self.a[j],
                        MatType::Integer => self.int_a[mask[jc] as usize] += self.int_a[j],
                        MatType::Pattern => {}
                    }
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
                } else if self.ty == MatType::Integer {
                    b.int_a[slot] = self.int_a[j as usize];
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
            } else if self.ty == MatType::Integer {
                for j in b.ia[i]..b.ia[i + 1] {
                    let jj = b.ja[j as usize] as usize;
                    let slot = mask[jj] as usize;
                    if b.int_a[j as usize] != self.int_a[slot] {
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
        } else if self.ty == MatType::Integer {
            b.int_a.copy_from_slice(&self.int_a[..nz]);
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
                match a.ty {
                    MatType::Real => c.a[nz] = a.a[jj],
                    MatType::Integer => c.int_a[nz] = a.int_a[jj],
                    MatType::Pattern => {}
                }
                nz += 1;
            }
            for j in b.ia[i]..b.ia[i + 1] {
                let jj = j as usize;
                if mask[b.ja[jj] as usize] < c.ia[i] {
                    c.ja[nz] = b.ja[jj];
                    match a.ty {
                        MatType::Real => c.a[nz] = b.a[jj],
                        MatType::Integer => c.int_a[nz] = b.int_a[jj],
                        MatType::Pattern => {}
                    }
                    nz += 1;
                } else {
                    match a.ty {
                        MatType::Real => c.a[mask[b.ja[jj] as usize] as usize] += b.a[jj],
                        MatType::Integer => {
                            c.int_a[mask[b.ja[jj] as usize] as usize] += b.int_a[jj]
                        }
                        MatType::Pattern => {}
                    }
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
        debug_assert!(self.ty == MatType::Real || self.ty == MatType::Integer);
        for i in 0..self.m {
            res[i] = 0.0;
            for j in self.ia[i]..self.ia[i + 1] {
                let jj = j as usize;
                let w = if self.ty == MatType::Integer {
                    self.int_a[jj] as f64
                } else {
                    self.a[jj]
                };
                res[i] += w * v[self.ja[jj] as usize];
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
                    match self.ty {
                        MatType::Real => self.a[nz] = self.a[j],
                        MatType::Integer => self.int_a[nz] = self.int_a[j],
                        MatType::Pattern => {}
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
        a.int_a.clear();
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

/// Coordinate-format matrix builder mirroring `SparseMatrix_new(..., FORMAT_COORD)`
/// + `SparseMatrix_coordinate_form_add_entry_` + conversion helpers.
pub(crate) struct CoordMatrix {
    pub m: usize,
    pub n: i32,
    pub ty: MatType,
    irn: Vec<i32>,
    jcn: Vec<i32>,
    real: Vec<f64>,
    ints: Vec<i32>,
}
impl CoordMatrix {
    pub(crate) fn new(m: usize, n: i32, ty: MatType) -> Self {
        Self {
            m,
            n,
            ty,
            irn: Vec::new(),
            jcn: Vec::new(),
            real: Vec::new(),
            ints: Vec::new(),
        }
    }
    fn touch(&mut self, i: i32, j: i32) {
        if i >= 0 && i as usize >= self.m {
            self.m = i as usize + 1;
        }
        if j >= self.n {
            self.n = j + 1;
        }
    }
    pub(crate) fn add_real(&mut self, i: i32, j: i32, v: f64) {
        self.touch(i, j);
        self.irn.push(i);
        self.jcn.push(j);
        self.real.push(v);
    }
    pub(crate) fn add_int(&mut self, i: i32, j: i32, v: i32) {
        self.touch(i, j);
        self.irn.push(i);
        self.jcn.push(j);
        self.ints.push(v);
    }
    pub(crate) fn add_pattern(&mut self, i: i32, j: i32) {
        self.touch(i, j);
        self.irn.push(i);
        self.jcn.push(j);
    }
    pub(crate) fn into_csr(self, compact: bool) -> Matrix {
        match self.ty {
            MatType::Real => Matrix::from_coordinate_arrays_real(
                &self.irn, &self.jcn, &self.real, self.m, self.n, compact,
            ),
            MatType::Integer => Matrix::from_coordinate_arrays_int(
                &self.irn, &self.jcn, &self.ints, self.m, self.n, compact,
            ),
            MatType::Pattern => Matrix::from_coordinate_arrays_pattern(
                &self.irn, &self.jcn, self.m, self.n, compact,
            ),
        }
    }
}
impl Matrix {
    pub(crate) fn sorted(self) -> Matrix {
        let b = self.transpose();
        b.transpose()
    }
    pub(crate) fn remove_upper(&mut self) {
        let mut nz: usize = 0;
        let mut sta: usize = self.ia[0] as usize;
        for i in 0..self.m {
            for j in sta..self.ia[i + 1] as usize {
                if self.ja[j] < i as i32 {
                    self.ja[nz] = self.ja[j];
                    match self.ty {
                        MatType::Real => self.a[nz] = self.a[j],
                        MatType::Integer => self.int_a[nz] = self.int_a[j],
                        MatType::Pattern => {}
                    }
                    nz += 1;
                }
            }
            sta = self.ia[i + 1] as usize;
            self.ia[i + 1] = nz as i32;
        }
        self.nz = nz;
        self.is_pattern_symmetric = false;
        self.is_symmetric = false;
    }
    pub(crate) fn weakly_connected_components(&mut self) -> (Vec<i32>, Vec<i32>) {
        let a = if !self.is_symmetric(true) {
            self.symmetrize(true)
        } else {
            self.copy()
        };
        let m = a.m;
        let mut mask = vec![-1i32; m];
        let mut comps: Vec<i32> = Vec::with_capacity(m);
        let mut comps_ptr: Vec<i32> = vec![0];
        for i in 0..m {
            if i == 0 || mask[i] < 0 {
                let mut queue: Vec<usize> = Vec::new();
                let mut head = 0usize;
                queue.push(i);
                mask[i] = 1;
                while head < queue.len() {
                    let v = queue[head];
                    head += 1;
                    for j in a.ia[v]..a.ia[v + 1] {
                        let nb = a.ja[j as usize] as usize;
                        if nb < m && mask[nb] < 0 {
                            mask[nb] = 1;
                            queue.push(nb);
                        }
                    }
                }
                comps.extend(queue.iter().map(|&v| v as i32));
                comps_ptr.push(comps.len() as i32);
            }
        }
        (comps_ptr, comps)
    }
    pub(crate) fn get_submatrix(
        &self,
        nrow: usize,
        ncol: i32,
        rindices: Option<&[i32]>,
        cindices: Option<&[i32]>,
    ) -> Option<Matrix> {
        if nrow == 0 || ncol <= 0 {
            return None;
        }
        let m = self.m;
        let n = self.n as usize;
        let mut rmask = vec![-1i32; m];
        let mut cmask = vec![-1i32; n];
        let mut irow = 0i32;
        match rindices {
            Some(ri) => {
                for &r in ri.iter().take(nrow) {
                    if r >= 0 && (r as usize) < m {
                        rmask[r as usize] = irow;
                        irow += 1;
                    }
                }
            }
            None => {
                for slot in rmask.iter_mut().take(nrow.min(m)) {
                    *slot = irow;
                    irow += 1;
                }
            }
        }
        let mut icol = 0i32;
        match cindices {
            Some(ci) => {
                for &c in ci.iter().take(ncol as usize) {
                    if c >= 0 && (c as usize) < n {
                        cmask[c as usize] = icol;
                        icol += 1;
                    }
                }
            }
            None => {
                for slot in cmask.iter_mut().take((ncol as usize).min(n)) {
                    *slot = icol;
                    icol += 1;
                }
            }
        }
        let mut rows: Vec<Vec<(i32, usize)>> = vec![Vec::new(); nrow];
        for i in 0..m {
            let r = rmask[i];
            if r < 0 {
                continue;
            }
            for j in self.ia[i]..self.ia[i + 1] {
                let c = self.ja[j as usize] as usize;
                if c < n && cmask[c] >= 0 {
                    rows[r as usize].push((cmask[c], j as usize));
                }
            }
        }
        let nzout: usize = rows.iter().map(Vec::len).sum();
        let mut irn = Vec::with_capacity(nzout);
        let mut jcn = Vec::with_capacity(nzout);
        for (r, row) in rows.iter().enumerate() {
            for &(c, _) in row {
                irn.push(r as i32);
                jcn.push(c);
            }
        }
        match self.ty {
            MatType::Real => {
                let mut val = Vec::with_capacity(nzout);
                for row in &rows {
                    for &(_, j) in row {
                        val.push(self.a[j]);
                    }
                }
                Some(Matrix::from_coordinate_arrays_real(
                    &irn, &jcn, &val, nrow, ncol, true,
                ))
            }
            MatType::Integer => {
                let mut val = Vec::with_capacity(nzout);
                for row in &rows {
                    for &(_, j) in row {
                        val.push(self.int_a[j]);
                    }
                }
                Some(Matrix::from_coordinate_arrays_int(
                    &irn, &jcn, &val, nrow, ncol, true,
                ))
            }
            MatType::Pattern => Some(Matrix::from_coordinate_arrays_pattern(
                &irn, &jcn, nrow, ncol, true,
            )),
        }
    }
    pub(crate) fn distance_matrix(&mut self) -> Matrix {
        let a = if !self.is_symmetric(false) {
            self.symmetrize(false)
        } else {
            self.copy()
        };
        let n = a.n as usize;
        debug_assert_eq!(a.m, n);
        let mut dist = Matrix::new(n, n as i32, n * n, MatType::Integer);
        dist.ia.resize(n + 1, 0);
        for i in 0..=n {
            dist.ia[i] = (i * n) as i32;
        }
        for i in 0..n {
            for j in 0..n {
                dist.ja[i * n + j] = j as i32;
                dist.int_a[i * n + j] = -1;
            }
        }
        dist.nz = n * n;
        let mut mask = vec![-1i32; n];
        for k in 0..n {
            let mut queue: Vec<usize> = Vec::new();
            let mut head = 0usize;
            queue.push(k);
            mask[k] = 0;
            dist.int_a[k * n + k] = 0;
            while head < queue.len() {
                let v = queue[head];
                head += 1;
                let lv = mask[v];
                for j in a.ia[v]..a.ia[v + 1] {
                    let nb = a.ja[j as usize] as usize;
                    if nb < n && mask[nb] < 0 {
                        mask[nb] = lv + 1;
                        dist.int_a[k * n + nb] = lv + 1;
                        queue.push(nb);
                    }
                }
            }
            for &v in &queue {
                mask[v] = -1;
            }
        }
        dist
    }
    pub(crate) fn export_mm_string(&self) -> String {
        use std::fmt::Write;
        let mut out = String::new();
        if self.ty != MatType::Integer {
            return out;
        }
        let _ = writeln!(out, "%%MatrixMarket matrix coordinate integer general");
        let _ = writeln!(out, "{} {} {}", self.m, self.n, self.nz);
        for i in 0..self.m {
            for j in self.ia[i]..self.ia[i + 1] {
                let jj = j as usize;
                let _ = writeln!(out, "{} {} {}", i + 1, self.ja[jj] + 1, self.int_a[jj]);
            }
        }
        out
    }
}
