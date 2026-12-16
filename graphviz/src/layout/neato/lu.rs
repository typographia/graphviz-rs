//! `lib/neatogen/lu.c` + `lib/neatogen/matinv.c` — the circuit model's LU
pub struct Lu {
    pub lu: Vec<Vec<f64>>,
    pub ps: Vec<i32>,
}
pub fn lu_decompose(a: &[Vec<f64>], n: usize) -> Option<Lu> {
    if n == 0 {
        return None;
    }
    let mut lu = Lu {
        lu: vec![vec![0.0f64; n]; n],
        ps: vec![0i32; n],
    };
    let mut scales = vec![0.0f64; n];
    for i in 0..n {
        let mut biggest = 0.0f64;
        for j in 0..n {
            lu.lu[i][j] = a[i][j];
            biggest = biggest.max(lu.lu[i][j].abs());
        }
        if biggest > 0.0 {
            scales[i] = 1.0 / biggest;
        } else {
            return None;
        }
        lu.ps[i] = i as i32;
    }
    let mut pivotindex;
    for k in 0..n.saturating_sub(1) {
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
            return None;
        }
        if pivotindex != k {
            lu.ps.swap(k, pivotindex);
        }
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
        return None;
    }
    Some(lu)
}
pub fn lu_solve(lu: &Lu, x: &mut [f64], bi: usize, n: usize) {
    for i in 0..n {
        let pi = lu.ps[i] as usize;
        let mut dot = 0.0f64;
        for j in 0..i {
            dot += lu.lu[pi][j] * x[j];
        }
        x[i] = (lu.ps[i] == bi as i32) as i32 as f64 - dot;
    }
    for i in (0..n).rev() {
        let pi = lu.ps[i] as usize;
        let mut dot = 0.0f64;
        for j in i + 1..n {
            dot += lu.lu[pi][j] * x[j];
        }
        x[i] = (x[i] - dot) / lu.lu[pi][i];
    }
}
pub fn matinv(a: &[Vec<f64>], a_inv: &mut [Vec<f64>], n: usize) -> bool {
    let Some(lu) = lu_decompose(a, n) else {
        return false;
    };
    for i in 0..n {
        lu_solve(&lu, &mut a_inv[i], i, n);
    }
    for i in 0..n {
        for j in 0..i {
            let t = a_inv[i][j];
            a_inv[i][j] = a_inv[j][i];
            a_inv[j][i] = t;
        }
    }
    true
}
