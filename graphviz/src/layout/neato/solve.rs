//! `lib/neatogen/solve.c` — the Gauss-reduction solver for `ab = c`
pub fn solve(a: &mut [f64], b: &mut [f64], c: &mut [f64], n: usize, ill_conditioned: &mut bool) {
    debug_assert!(n >= 2);
    let nsq = n * n;
    let asave: Vec<f64> = a[..nsq].to_vec();
    let csave: Vec<f64> = c[..n].to_vec();
    let nm = n - 1;
    for i in 0..nm {
        let mut amax = 0.0f64;
        let mut istar = 0usize;
        for ii in i..n {
            let dum = a[ii * n + i].abs();
            if dum < amax {
                continue;
            }
            istar = ii;
            amax = dum;
        }
        if amax < 1.0e-10 {
            ill_conditioned.set_only();
            return;
        }
        for j in i..n {
            let t = istar * n + j;
            a.swap(t, i * n + j);
        }
        c.swap(istar, i);
        let ip = i + 1;
        for ii in ip..n {
            let pivot = a[ii * n + i] / a[i * n + i];
            c[ii] -= pivot * c[i];
            for j in 0..n {
                a[ii * n + j] -= pivot * a[i * n + j];
            }
        }
    }
    if a[n * n - 1].abs() < 1.0e-10 {
        ill_conditioned.set_only();
        return;
    }
    b[n - 1] = c[n - 1] / a[n * n - 1];
    for k in 0..nm {
        let m = n - k - 2;
        b[m] = c[m];
        let mp = m + 1;
        for j in mp..n {
            b[m] -= a[m * n + j] * b[j];
        }
        b[m] /= a[m * n + m];
    }
    a[..nsq].copy_from_slice(&asave);
    c[..n].copy_from_slice(&csave);
}
trait SetOnly {
    fn set_only(&mut self);
}
impl SetOnly for bool {
    fn set_only(&mut self) {
        *self = true;
    }
}
