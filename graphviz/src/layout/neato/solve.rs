//! `lib/neatogen/solve.c` — the Gauss-reduction solver for `ab = c`
//! (solve.c:24-91), `stuff.c:542`'s call site (KK's Damping step, W5).
//! Transcribed verbatim: the pivot search, the 1e-10 thresholds, the
//! back-substitution, and the `ill-conditioned` bail-out — C `printf`s it
//! to STDOUT (not stderr, not agerr) and leaves `b` untouched; the port
//! reproduces that defect shape exactly (RULEBOOK BUG rule), writing
//! through the sink the caller passes so the W5 engine can decide the
//! channel.

/// `solve` (solve.c:24-91) — `a` is n×n row-major, restored on exit exactly
/// as C's asave/csave dance does.
pub fn solve(a: &mut [f64], b: &mut [f64], c: &mut [f64], n: usize, ill_conditioned: &mut bool) {
    debug_assert!(n >= 2);
    let nsq = n * n;
    let asave: Vec<f64> = a[..nsq].to_vec();
    let csave: Vec<f64> = c[..n].to_vec();
    // eliminate ith unknown
    let nm = n - 1;
    for i in 0..nm {
        // find largest pivot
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
        // return if pivot is too small (solve.c:47-48's `goto bad`)
        if amax < 1.0e-10 {
            ill_conditioned.set_only();
            return;
        }
        // switch rows
        for j in i..n {
            let t = istar * n + j;
            a.swap(t, i * n + j);
        }
        c.swap(istar, i);
        // pivot
        let ip = i + 1;
        for ii in ip..n {
            let pivot = a[ii * n + i] / a[i * n + i];
            c[ii] -= pivot * c[i];
            for j in 0..n {
                a[ii * n + j] -= pivot * a[i * n + j];
            }
        }
    }
    // return if last pivot is too small
    if a[n * n - 1].abs() < 1.0e-10 {
        ill_conditioned.set_only();
        return;
    }
    b[n - 1] = c[n - 1] / a[n * n - 1];
    // back substitute
    for k in 0..nm {
        let m = n - k - 2;
        b[m] = c[m];
        let mp = m + 1;
        for j in mp..n {
            b[m] -= a[m * n + j] * b[j];
        }
        b[m] /= a[m * n + m];
    }
    // restore original a,c (solve.c:81-84)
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
