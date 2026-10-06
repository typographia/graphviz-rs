//! `lib/neatogen/lu.c` + `lib/neatogen/matinv.c` — the circuit model's LU
//! decomposition with partial pivoting and row equilibration, and the
//! inversion through n solves.  (solve.c's DIFFERENT LU is already landed as
//! [`crate::layout::neato::solve`].)

/// neato.h:44-48 — the `lu_t` state (the composite LU matrix + pivot
/// sequence).
pub struct Lu {
    pub lu: Vec<Vec<f64>>,
    pub ps: Vec<i32>,
}

/// lu.c:69-137 — `lu_decompose`.  Returns `false` on a singular matrix (the
/// C frees its scratch and returns 0 — the drops here).  `n == 0` is the
/// documented matinv corner above.
pub fn lu_decompose(a: &[Vec<f64>], n: usize) -> Option<Lu> {
    if n == 0 {
        return None;
    }
    let mut lu = Lu { lu: vec![vec![0.0f64; n]; n], ps: vec![0i32; n] };
    let mut scales = vec![0.0f64; n];

    for i in 0..n {
        // Find the largest element in each row for row equilibration
        let mut biggest = 0.0f64;
        for j in 0..n {
            lu.lu[i][j] = a[i][j];
            biggest = biggest.max(lu.lu[i][j].abs());
        }
        if biggest > 0.0 {
            scales[i] = 1.0 / biggest;
        } else {
            // Zero row: singular matrix
            return None;
        }
        lu.ps[i] = i as i32; // initialize pivot sequence
    }

    let mut pivotindex;
    for k in 0..n.saturating_sub(1) {
        // for each column: find the largest element to pivot around
        let mut biggest = 0.0f64;
        pivotindex = 0;
        for i in k..n {
            let pi = lu.ps[i] as usize;
            let tempf = lu.lu[pi][k].abs() * scales[pi];
            if biggest < tempf {
                biggest = tempf;
                pivotindex = i;
            }
        }
        if biggest <= 0.0 {
            // Zero column: singular matrix
            return None;
        }
        if pivotindex != k {
            // Update pivot sequence
            lu.ps.swap(k, pivotindex);
        }

        // Pivot, eliminating an extra variable each time
        let pk = lu.ps[k] as usize;
        let pivot = lu.lu[pk][k];
        for i in k + 1..n {
            let pi = lu.ps[i] as usize;
            let mult = lu.lu[pi][k] / pivot;
            lu.lu[pi][k] = mult;
            for j in k + 1..n {
                lu.lu[pi][j] -= mult * lu.lu[pk][j];
            }
        }
    }

    if lu.lu[lu.ps[n - 1] as usize][n - 1] == 0.0 {
        // Singular matrix
        return None;
    }
    Some(lu)
}

/// lu.c:146-166 — `lu_solve`: solves Ax = e_bi (the only 1.0 element of b is
/// at `bi`) into `x` after [`lu_decompose`].
pub fn lu_solve(lu: &Lu, x: &mut [f64], bi: usize, n: usize) {
    // Vector reduction using U triangular matrix
    for i in 0..n {
        let pi = lu.ps[i] as usize;
        let mut dot = 0.0f64;
        for j in 0..i {
            dot += lu.lu[pi][j] * x[j];
        }
        // `x[i] = (lu->ps[i] == bi) - dot;` — the comparison as a double
        x[i] = (lu.ps[i] == bi as i32) as i32 as f64 - dot;
    }

    // Back substitution, in L triangular matrix
    for i in (0..n).rev() {
        let pi = lu.ps[i] as usize;
        let mut dot = 0.0f64;
        for j in i + 1..n {
            dot += lu.lu[pi][j] * x[j];
        }
        x[i] = (x[i] - dot) / lu.lu[pi][i];
    }
}

/// matinv.c:26-61 — `matinv`: invert `a` into `a_inv` through the LU; the
/// transpose fixes the row-solve orientation.  Returns `false` when singular.
///
/// `n == 0` (a single-node graph: solveCircuit passes `nG - 1`): C reads
/// `lu->ps[-1]` — heap memory past the front of the pivot array (C UB) — and
/// its value decides singular vs success.  The port takes the singular arm
/// (the circuit-model failure path); the nG == 1 + model=circuit corner is
/// probe-pinned with the mode=KK oracle pins (TODO(port) if the reference
/// ever disagrees on the crafted fixture).
pub fn matinv(a: &[Vec<f64>], a_inv: &mut [Vec<f64>], n: usize) -> bool {
    // Decompose matrix into L and U triangular matrices
    let Some(lu) = lu_decompose(a, n) else {
        return false; // singular
    };

    // Invert matrix by solving n simultaneous equations n times
    for i in 0..n {
        lu_solve(&lu, &mut a_inv[i], i, n); // into a row of Ainv: fix later
    }

    // Transpose matrix
    for i in 0..n {
        for j in 0..i {
            let t = a_inv[i][j];
            a_inv[i][j] = a_inv[j][i];
            a_inv[j][i] = t;
        }
    }
    true
}
