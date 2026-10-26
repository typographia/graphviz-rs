//! `lib/neatogen/compute_hierarchy.c` — the node partition the DIGCOLA
//! hierarchy constraints are built from.
//!
//! The y axis of the hierarchy energy is sorted; consecutive nodes whose gap
//! exceeds `max(abs_tol, relative_tol * span/(n-1))` start a new level, so
//! noise does not create levels.  The output is an ORDERING (nodes grouped by
//! level, ordered by y inside a level) plus the LEVEL STARTS: level `i` is
//! `ordering[levels[i-1]..levels[i]]` with `levels[-1] = 0`, and the last
//! level runs to `n`.  `num_levels` is the number of STARTS, i.e. the graph
//! has `num_levels + 1` levels.
//!
//! Two C details are load-bearing for byte equality: the sort is glibc's
//! `qsort` over the index array (the tie order decides the levels), and the
//! tolerance uses the `MAX` macro's comparison form, which propagates a NaN
//! `relative_tol * span/(n-1)` at `n == 1` (Rust's `f64::max` would swallow
//! it) — the loop below then finds no gap and the single level is emitted.

use crate::common::rng::GlibcRand;
use crate::layout::neato::kkutils::quicksort_place;
use crate::layout::neato::opt_arrangement::compute_y_coords;
use crate::layout::neato::state::VtxData;
use crate::layout::Diagnostics;

/// The `compute_hierarchy` result: the node ordering, the level starts and
/// their count.
pub struct Hierarchy {
    pub ordering: Vec<i32>,
    pub levels: Vec<i32>,
    pub num_levels: usize,
}

/// compute_hierarchy.c:45-117 — `compute_hierarchy`.  `given_coords` is
/// C's `given_coords` (the already-computed y axis of the smart-init path);
/// `None` makes the function solve for it itself.  `None` is also the
/// failure return (C's `rv = 1`), which only `compute_y_coords` can raise —
/// and it cannot (see that function).
pub fn compute_hierarchy(
    graph: &mut [VtxData],
    n: usize,
    abs_tol: f64,
    relative_tol: f64,
    given_coords: Option<&[f64]>,
    rand: &mut GlibcRand,
    diag: &mut Diagnostics,
) -> Option<Hierarchy> {
    let y: Vec<f64> = match given_coords {
        Some(given) => given.to_vec(),
        None => {
            let mut y = vec![0.0f64; n];
            if compute_y_coords(graph, n, &mut y, n, rand, diag) {
                return None;
            }
            y
        }
    };

    // sort nodes according to their y-ordering
    let mut ordering: Vec<i32> = (0..n as i32).collect();
    quicksort_place(&y, &mut ordering);

    // C's MAX macro: `(a) > (b) ? (a) : (b)` — NaN in b propagates.
    let hierarchy_span = y[ordering[n - 1] as usize] - y[ordering[0] as usize];
    let relative = relative_tol * hierarchy_span / (n as f64 - 1.0);
    let tol = if abs_tol > relative {
        abs_tol
    } else {
        relative
    };

    // count how many levels the hierarchy contains (single-link clustering)
    let mut starts: Vec<i32> = Vec::new();
    for i in 1..n {
        if y[ordering[i] as usize] - y[ordering[i - 1] as usize] > tol {
            starts.push(i as i32);
        }
    }
    let num_levels = starts.len();
    let levels = if num_levels == 0 {
        vec![n as i32]
    } else {
        starts
    };
    Some(Hierarchy {
        ordering,
        levels,
        num_levels,
    })
}
