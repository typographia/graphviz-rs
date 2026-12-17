//! `lib/neatogen/compute_hierarchy.c` — the node partition the DIGCOLA
use crate::common::rng::GlibcRand;
use crate::layout::Diagnostics;
use crate::layout::neato::kkutils::quicksort_place;
use crate::layout::neato::opt_arrangement::compute_y_coords;
use crate::layout::neato::state::VtxData;
pub struct Hierarchy {
    pub ordering: Vec<i32>,
    pub levels: Vec<i32>,
    pub num_levels: usize,
}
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
    let mut ordering: Vec<i32> = (0..n as i32).collect_vec();
    quicksort_place(&y, &mut ordering);
    let hierarchy_span = y[ordering[n - 1] as usize] - y[ordering[0] as usize];
    let relative = relative_tol * hierarchy_span / (n as f64 - 1.0);
    let tol = if abs_tol > relative {
        abs_tol
    } else {
        relative
    };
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
use crate::common::iter::IteratorExt as _;
