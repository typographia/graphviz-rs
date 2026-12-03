//! The `lib/sparse` slices the sfdp engine alone drives (W8): the CSR
//! `SparseMatrix` core (`SparseMatrix.c`) and `general.c`'s vector/distance
//! one-liners.  One transcription per C family (RULEBOOK): sfdp owns these
//! because no other engine reaches them — neato's solver stack carries its
//! own matrix forms (`layout/neato/matrix.rs`), which must never be forked
//! onto this shape.
//!
//! C `struct SparseMatrix_struct` (SparseMatrix.h:28-42) reduces to the
//! fields the sfdp surface reads: the CSR triple (`ia`/`ja`/`a`), the
//! dimensions, the type (REAL or PATTERN — INTEGER is never constructed on
//! this engine's paths), and the two cached symmetry flags.  Memory
//! management is the M1 no-op (`SparseMatrix_delete` has no port surface).
//!
//! Entry-order law: `SparseMatrix_from_coordinate_arrays` builds each row
//! in INPUT order (the counting pass at SparseMatrix.c:446-448, the
//! scatter at :449-452), and `sum_repeat_entries` (:850-924) merges
//! repeats onto the FIRST occurrence in order — the row order is the
//! coarsening matcher's candidate order, byte-load-bearing
//! (sfdp.allium MakeMatrixStage/SymmetrizeMatrixStage).

#![allow(dead_code, reason = "module transcribed from C; unwired shapes kept for parity")]

/// SparseMatrix.h:46 — `MATRIX_TYPE_REAL` / `MATRIX_TYPE_PATTERN` (the
/// INTEGER arm exists in C but no sfdp path constructs it).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum MatType {
    Real,
    Pattern,
}

/// SYMMETRY_EPSILON (SparseMatrix.h:22).
const SYMMETRY_EPSILON: f64 = 0.0000001;

/// The CSR matrix (`SparseMatrix_struct`, SparseMatrix.h:28-42).
#[derive(Clone)]
pub(crate) struct Matrix {
    /// row dimension (`m`).
    pub m: usize,
    /// column dimension (`n`; square everywhere on this engine's paths).
    pub n: i32,
    /// stored entries (`nz`; CSR: `ia[m]`).
    pub nz: usize,
    /// row pointers, length m+1.
    pub ia: Vec<i32>,
    /// column indices.
    pub ja: Vec<i32>,
    /// values (empty for a pattern matrix).
    pub a: Vec<f64>,
    /// `A->type`.
    pub ty: MatType,
    /// `is_symmetric` (the cached flag; makeMatrix leaves it FALSE —
    /// sfdp.allium MakeMatrixStage).
    pub is_symmetric: bool,
    /// `is_pattern_symmetric` (same cache, pattern-level).
    pub is_pattern_symmetric: bool,
}

impl Matrix {
    /// `SparseMatrix_new` (SparseMatrix.c:326-331) — the CSR skeleton with
    /// `nz` zeroed slots; `nz == 0` allocates row pointers only.
    pub(crate) fn new(m: usize, n: i32, nz: usize, ty: MatType) -> Matrix {
        Matrix {
            m,
            n,
            nz: 0,
            ia: vec![0; m + 1],
            ja: vec![0; nz],
            a: if ty == MatType::Real { vec![0.0; nz] } else { Vec::new() },
            ty,
            is_symmetric: false,
            is_pattern_symmetric: false,
        }
    }

    /// `SparseMatrix_from_coordinate_arrays` (SparseMatrix.c:501-506) — the
    /// compaction form (`SUM_REPEATED_ALL`): CSR in input order, repeats
    /// summed onto the first occurrence (:496).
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
        // :434-448 — the counting pass
        for &r in irn {
            a.ia[r as usize + 1] += 1;
        }
        for i in 0..m {
            a.ia[i + 1] += a.ia[i];
        }
        // :446-452 — the scatter MUTATES ia in place (C's
        // `a[ia[irn[i]]] = val[i]; ja[ia[irn[i]]++] = jcn[i]`): after the
        // loop each ia[i] is row i's END.  Do NOT scatter through a
        // separate cursor — the final shift below is only correct against
        // the mutated ia (oracle-caught: a separate cursor left every row
        // pointer off by one row).
        for i in 0..nz {
            let r = irn[i] as usize;
            let slot = a.ia[r] as usize;
            a.a[slot] = val[i];
            a.ja[slot] = jcn[i];
            a.ia[r] += 1;
        }
        // :453-454 — shift the counters back into row pointers
        for i in (1..=m).rev() {
            a.ia[i] = a.ia[i - 1];
        }
        a.ia[0] = 0;
        a.nz = nz;
        // :496 — sum_repeated
        a.sum_repeat_entries();
        a
    }

    /// `SparseMatrix_sum_repeat_entries` (SparseMatrix.c:850-924), the REAL
    /// arm — repeats in a row merge onto the first occurrence in order.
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
                    // :871 — the merged slot holds this column
                    debug_assert_eq!(self.ja[mask[jc] as usize], jc as i32);
                    self.a[mask[jc] as usize] += self.a[j];
                }
            }
            sta = self.ia[i + 1] as usize;
            self.ia[i + 1] = nz as i32;
        }
        self.nz = nz;
    }

    /// `SparseMatrix_transpose` (SparseMatrix.c:61-126), REAL arm — the
    /// per-column fill preserves each row's entry order (the stable
    /// counting transpose; the PATTERN arm is unreachable on this
    /// engine's paths).
    pub(crate) fn transpose(&self) -> Matrix {
        let m = self.m;
        let n = self.n as usize;
        let nz = self.nz;
        let mut b = Matrix::new(n, m as i32, nz, self.ty);
        b.nz = nz;
        // :77-84 — column counts
        for i in 0..m {
            for j in self.ia[i]..self.ia[i + 1] {
                b.ia[self.ja[j as usize] as usize + 1] += 1;
            }
        }
        for i in 0..n {
            b.ia[i + 1] += b.ia[i];
        }
        // :90-96 — the stable scatter MUTATES ib in place (C's
        // `jb[ib[ja[j]]] = i; b[ib[ja[j]]++] = a[j]`); the final shift
        // (:121-122) is only correct against the mutated ib — do NOT
        // scatter through a separate cursor.
        for i in 0..m {
            for j in self.ia[i]..self.ia[i + 1] {
                let jj = self.ja[j as usize] as usize;
                let slot = b.ia[jj] as usize;
                b.ja[slot] = i as i32;
                // :91-93 — the value store only on the REAL arm (a PATTERN
                // matrix carries no `a` at all — the get_real_adjacency_
                // matrix_symmetrized path transposes a pattern copy)
                if self.ty == MatType::Real {
                    b.a[slot] = self.a[j as usize];
                }
                b.ia[jj] += 1;
            }
        }
        // :121-122
        for i in (0..n).rev() {
            b.ia[i + 1] = b.ia[i];
        }
        b.ia[0] = 0;
        b
    }

    /// `SparseMatrix_is_symmetric` (SparseMatrix.c:141-232).  `A` must be
    /// square; the transpose is compared entry-for-entry (REAL: values to
    /// `SYMMETRY_EPSILON`; pattern: shape only).  A TRUE result caches the
    /// flags (:223-226).
    pub(crate) fn is_symmetric(&mut self, test_pattern_symmetry_only: bool) -> bool {
        // :152-153 — the cached flags short-circuit
        if self.is_symmetric {
            return true;
        }
        if test_pattern_symmetry_only && self.is_pattern_symmetric {
            return true;
        }
        // :155
        if self.m != self.n as usize {
            return false;
        }
        let b = self.transpose();
        let m = self.m;
        let mut mask = vec![-1i32; m];
        // :176 — the REAL arm also requires identical row pointers
        if self.ty == MatType::Real {
            for i in 0..=m {
                if self.ia[i] != b.ia[i] {
                    return false;
                }
            }
        }
        // :177-217 — every row must match; a failure is C's `goto RETURN`
        // (res stays false), success falls out with res = true
        let mut res = true;
        'rows: for i in 0..m {
            for j in self.ia[i]..self.ia[i + 1] {
                mask[self.ja[j as usize] as usize] = j;
            }
            for j in b.ia[i]..b.ia[i + 1] {
                // :182/:199/:214 — the entry must exist in A's row
                if mask[b.ja[j as usize] as usize] < self.ia[i] {
                    res = false;
                    break 'rows;
                }
            }
            if self.ty == MatType::Real {
                for j in b.ia[i]..b.ia[i + 1] {
                    let jj = b.ja[j as usize] as usize;
                    let slot = mask[jj] as usize;
                    // :185 — the value compare at epsilon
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

    /// `SparseMatrix_copy` (SparseMatrix.c:1163-1177).
    pub(crate) fn copy(&self) -> Matrix {
        // C sizes the copy by ia[A->m] (:1168-1172), NOT by the allocated
        // ja/a capacity — the producers (multiply/multiply3) leave the
        // arrays over-allocated past nz.  The nz field rides ia[m] too.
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

    /// `SparseMatrix_symmetrize` (SparseMatrix.c:128-139): a copy when
    /// symmetric, else `add(A, Aᵀ)` with both symmetry flags set.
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

    /// The `is_symmetric` probe at `symmetrize`'s spelling — pattern-only
    /// mode takes the cached pattern flag without the value compare.
    fn is_symmetric_check(&mut self, pattern_only: bool) -> bool {
        if pattern_only {
            if self.is_symmetric || self.is_pattern_symmetric {
                return true;
            }
            // :155 + the pattern-arm comparison (shape only)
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

    /// `SparseMatrix_add` (SparseMatrix.c:517-616) — A's entries in order,
    /// then B's new columns appended in B's order; shared columns sum in
    /// place.  The mask stamps absolute nz positions and compares against
    /// `ic[i]` (:550-561).  The PATTERN arm (:594-608) merges the sparsity
    /// only (no values — the get_real_adjacency_matrix_symmetrized path
    /// adds two pattern copies).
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

    /// `SparseMatrix_multiply_dense` (SparseMatrix.c:618-639): `res = A·v`
    /// with `v` the n×dim row-major dense (the prolongation and the
    /// smoother's rhs build).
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

    /// `SparseMatrix_multiply_vector` (SparseMatrix.c:641-682), REAL arm —
    /// `res = A·v` with a plain vector (the CG solver's two products).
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

    /// `SparseMatrix_multiply` (SparseMatrix.c:684-759): C = A·B, the
    /// two-pass mask form — pass 1 counts the symbolic product (:709-725),
    /// pass 2 fills with the nz-stamp mask (:737-753).
    pub(crate) fn multiply(a: &Matrix, b: &Matrix) -> Matrix {
        debug_assert!(a.ty == MatType::Real && b.ty == MatType::Real);
        let m = a.m;
        // :703-706 — mask init -1
        let mut mask = vec![-1i32; b.n as usize];
        // :709-725 — the symbolic pass stamps `-(i)-2`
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
        // :731-753 — the fill pass
        nz = 0;
        c.ia[0] = 0;
        for i in 0..m {
            for j in a.ia[i]..a.ia[i + 1] {
                let ajj = j as usize;
                let jj = a.ja[ajj] as usize;
                for k in b.ia[jj]..b.ia[jj + 1] {
                    let bj = k as usize;
                    let jc = b.ja[bj] as usize;
                    // :737 — SIGNED compare: a stale -(i)-2 stamp or the -1 init is
                    // always "new" (C compares ints, not sizes)
                    if mask[jc] < c.ia[i] {
                        mask[jc] = nz as i32;
                        c.ja[nz] = b.ja[bj];
                        c.a[nz] = a.a[ajj] * b.a[bj];
                        nz += 1;
                    } else {
                        // :747 — the merged slot holds this column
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

    /// `SparseMatrix_multiply3` (SparseMatrix.c:763-848): D = A·B·C, the
    /// same two-pass mask form over the three-way symbolic product.
    pub(crate) fn multiply3(a: &Matrix, b: &Matrix, c: &Matrix) -> Matrix {
        debug_assert!(a.ty == MatType::Real && b.ty == MatType::Real && c.ty == MatType::Real);
        let m = a.m;
        let mut mask = vec![-1i32; c.n as usize];
        // :791-810 — the symbolic pass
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
        // :816-842 — the fill pass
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
                        // :826 — SIGNED compare (see multiply)
                        if mask[kc] < d.ia[i] {
                            mask[kc] = nz as i32;
                            d.ja[nz] = c.ja[ck];
                            d.a[nz] = a.a[ajj] * b.a[bl] * c.a[ck];
                            nz += 1;
                        } else {
                            // :835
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

    /// `SparseMatrix_remove_diagonal` (SparseMatrix.c:950-1008) — in-place
    /// compaction skipping `ja[j] == i`.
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

    /// `SparseMatrix_divide_row_by_degree` (SparseMatrix.c:1076-1104) —
    /// each entry divided by its row's degree.
    pub(crate) fn divide_row_by_degree(&mut self) {
        debug_assert!(self.ty == MatType::Real);
        for i in 0..self.m {
            let deg = (self.ia[i + 1] - self.ia[i]) as f64;
            for j in self.ia[i]..self.ia[i + 1] {
                self.a[j as usize] /= deg;
            }
        }
    }

    /// `SparseMatrix_get_real_adjacency_matrix_symmetrized`
    /// (SparseMatrix.c:1107-1138) — symmetric, every entry 1, diagonal
    /// removed.  C builds a PATTERN copy of the sparsity, symmetrizes it
    /// pattern-only, drops the diagonal, then fills REAL 1s; the port
    /// runs the same three steps on the copied pattern.
    pub(crate) fn get_real_adjacency_matrix_symmetrized(a: &Matrix) -> Matrix {
        debug_assert_eq!(a.m, a.n as usize);
        // :1123-1127 — the pattern copy of ia/ja
        let mut b = Matrix::new(a.m, a.n, a.nz, MatType::Pattern);
        b.ia.copy_from_slice(&a.ia);
        b.ja[..a.nz].copy_from_slice(&a.ja[..a.nz]);
        b.nz = a.nz;
        // :1129 — pattern-only symmetrize (transpose+add on the shape)
        let mut a = b.symmetrize(true);
        // :1131-1136 — drop the diagonal, then every entry 1
        a.remove_diagonal();
        a.a = vec![1.0; a.nz];
        a.ty = MatType::Real;
        a
    }

    /// `SparseMatrix_has_diagonal` (SparseMatrix.c:1179-1189).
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

    /// `SparseMatrix_decompose_to_supervariables` (SparseMatrix.c:1273-1370):
    /// nodes sharing exactly the same row-neighbourhood group into
    /// supernodes (the modules).  Transcribed with C's `nsuper` counter
    /// array (`nsuper++` in C shifts the base to index 1) held explicitly
    /// at offset 1.
    pub(crate) fn decompose_to_supervariables(&self) -> (Vec<i32>, Vec<i32>, usize) {
        let n = self.n as usize;
        // super[i] — node i's supernode
        let mut sup = vec![0i32; n];
        // nsuper_off[k] — the LIVE count of supernode k (C's nsuper[1+k])
        let mut nsuper_off = vec![0i32; n + 2];
        let mut mask = vec![usize::MAX; n];
        // newmap — C's returned `cluster` base before the accumulate step
        let mut newmap = vec![0i32; n];
        nsuper_off[1] = n as i32; // C: nsuper[0] = n after the ++
        let mut isup: i32 = 1; // C's isup after the initial ++
        for i in 0..n {
            sup[i] = 0;
        }

        for i in 0..self.m {
            // :1298-1301 — the members leave their current supernodes
            for j in self.ia[i]..self.ia[i + 1] {
                let isuper = sup[self.ja[j as usize] as usize] as usize;
                nsuper_off[isuper + 1] -= 1;
            }
            // :1302-1327 — regroup
            for j in self.ia[i]..self.ia[i + 1] {
                let ja_j = self.ja[j as usize] as usize;
                let isuper = sup[ja_j] as usize;
                if mask[isuper] == usize::MAX || mask[isuper] < i {
                    mask[isuper] = i;
                    if nsuper_off[isuper + 1] == 0 {
                        // :1310 — the group is fully in this row: it stays
                        nsuper_off[isuper + 1] = 1;
                        newmap[isuper] = isuper as i32;
                    } else {
                        // :1313-1318 — split: ja[j] founds a new supernode
                        newmap[isuper] = isup;
                        nsuper_off[(isup + 1) as usize] = 1;
                        sup[ja_j] = isup;
                        isup += 1;
                    }
                } else {
                    // :1321-1325 — join the row's mapped supernode
                    sup[ja_j] = newmap[isuper];
                    nsuper_off[(newmap[isuper] + 1) as usize] += 1;
                }
            }
        }

        // :1343-1354 — accumulate: the live counts sit at base-0 index k+1
        // (C's `nsuper--`), nsuper[0] = 0, then the inclusive prefix turns
        // nsuper[k+1] into supernode k's exclusive start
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
        // :1352-1353 — shift right into clusterp (start-of-supernode form)
        for k in (1..=isup as usize).rev() {
            nsuper[k] = nsuper[k - 1];
        }
        nsuper[0] = 0;
        (cluster, nsuper, isup as usize)
    }
}

// ---------------------------------------------------------------------------
// general.c — the vector/distance one-liners (MINDIST = 1e-15, general.h:73)
// ---------------------------------------------------------------------------

/// `MINDIST` (sparse/general.h:73).
pub(crate) const MINDIST: f64 = 1e-15;

/// `distance` (general.c:100-106).
#[inline]
pub(crate) fn distance(x: &[f64], dim: usize, i: usize, j: usize) -> f64 {
    let mut dist = 0.0;
    for k in 0..dim {
        let d = x[i * dim + k] - x[j * dim + k];
        dist += d * d;
    }
    dist.sqrt()
}

/// `distance_cropped` (general.c:95-98).
#[inline]
pub(crate) fn distance_cropped(x: &[f64], dim: usize, i: usize, j: usize) -> f64 {
    distance(x, dim, i, j).max(MINDIST)
}

/// `point_distance` (general.c:108-114).
#[inline]
pub(crate) fn point_distance(p1: &[f64], p2: &[f64], dim: usize) -> f64 {
    let mut dist = 0.0;
    for i in 0..dim {
        let d = p1[i] - p2[i];
        dist += d * d;
    }
    dist.sqrt()
}

/// `vector_product` (general.c:34-39).
pub(crate) fn vector_product(n: usize, x: &[f64], y: &[f64]) -> f64 {
    let mut res = 0.0;
    for i in 0..n {
        res += x[i] * y[i];
    }
    res
}

/// `vector_subtract_to` (general.c:29-33) — `y = x - y` in place.
pub(crate) fn vector_subtract_to(n: usize, x: &[f64], y: &mut [f64]) {
    for i in 0..n {
        y[i] = x[i] - y[i];
    }
}

/// `vector_saxpy` (general.c:41-45) — `y = x + beta·y` in place.
pub(crate) fn vector_saxpy(n: usize, x: &[f64], y: &mut [f64], beta: f64) {
    for i in 0..n {
        y[i] = x[i] + beta * y[i];
    }
}

/// `vector_saxpy2` (general.c:47-51) — `x += beta·y` in place.
pub(crate) fn vector_saxpy2(n: usize, x: &mut [f64], y: &[f64], beta: f64) {
    for i in 0..n {
        x[i] += beta * y[i];
    }
}
