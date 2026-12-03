//! `lib/neatogen/sgd.c` — MODE_SGD: stochastic gradient descent over
//! shortest-path stress terms, the MT19937 shuffle stream (`rk_seed(0)` per
//! call — per component), the annealing schedule and the capped-step
//! updates.
//!
//! # The all-fixed corner (SgdTermsRule / controller ruling 3, PROBED)
//!
//! `terms[0].w` is read for w_min/w_max from a zero-length allocation when
//! EVERY node is fixed (n_terms == 0) — a C UB read.  The probe-then-decide
//! verdict (ruling 3): the reference binary is BYTE-STABLE on such an input —
//! 8/8 runs of `dot -Kneato -Tcanon` on a 3-node all-`pos!` graph with
//! `mode=sgd` print md5 6f525828272e75cadf65f66c82df4c2a, rc 0, every
//! coordinate at its input pos — and the stability is structural: with
//! n_terms == 0 the update loop never runs and the only other eta consumers
//! are the Verbose traces, so the UB value is unobservable in the output
//! bytes.  The 0.0f recommendation is ADOPTED (probe confirms); the pin
//! rides `tests/neato_c.rs`'s sgd all-fixed pin.

use crate::common::rng::RkState;
use crate::layout::neato::kkdist::{dijkstra_sgd, GraphSgd, SgdTerm};
use crate::layout::neato::state::{
    NeatoState, MODEL_CIRCUIT, MODEL_MDS, MODEL_SHORTPATH, MODEL_SUBSET,
};

/// sgd.c:17-26 — `calculate_stress` (the Verbose per-iteration trace; the
/// gate is outside the oracle surface, the arithmetic kept for shape).
#[allow(dead_code, reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs")]
fn calculate_stress(pos: &[f64], terms: &[SgdTerm]) -> f64 {
    let mut stress = 0.0f64;
    for t in terms {
        let dx = pos[(2 * t.i) as usize] - pos[(2 * t.j) as usize];
        let dy = pos[(2 * t.i + 1) as usize] - pos[(2 * t.j + 1) as usize];
        let r = crate::common::math::hypot(dx, dy) - t.d as f64;
        stress += t.w as f64 * (r * r);
    }
    stress
}

/// sgd.c:29-36 — `fisheryates_shuffle`: i from n_terms-1 DOWN to 1,
/// `j = rk_interval(i)` per step, swap.  n_terms == 0 draws nothing.
fn fisheryates_shuffle(terms: &mut [SgdTerm], rstate: &mut RkState) {
    let n_terms = terms.len();
    if n_terms == 0 {
        return;
    }
    for i in (1..n_terms).rev() {
        let j = rstate.interval(i as u64) as usize;
        terms.swap(i, j);
    }
}

/// The per-node edge walk `extract_adjacency` needs: for each node, its
/// `agfstedge` list (out-edges then in-edges, loops skipped) as
/// `(target-id, ED_dist)` pairs — supplied by the engine's component view.
pub struct AdjacencyInput {
    /// CSR rows: per node (in ND_id order), the neighbor id + ED_dist.
    pub rows: Vec<Vec<(usize, f32)>>,
}

/// sgd.c:39-130 — `extract_adjacency` (the SUBSET reweight included).  The
/// `n_edges` counter of C walks agfstedge per node with loops skipped;
/// multiedges are KEPT (the comment says "double edges" but the code tests
/// only `agtail(ep) != aghead(ep)`).
fn extract_adjacency(input: &AdjacencyInput, model: i32) -> GraphSgd {
    let n = input.rows.len();
    let mut sources = Vec::with_capacity(n + 1);
    let pinneds = vec![false; n];
    let mut targets: Vec<usize> = Vec::new();
    let mut weights: Vec<f32> = Vec::new();

    for row in &input.rows {
        sources.push(targets.len());
        for &(target, dist) in row {
            targets.push(target);
            weights.push(dist);
        }
    }
    sources.push(targets.len());

    if model == MODEL_SHORTPATH {
        // do nothing
    } else if model == MODEL_SUBSET {
        // i,j,k refer to actual node indices, while x,y refer to edge
        // indices in targets; initialise to no neighbours
        let mut neighbours_i = vec![false; n];
        let mut neighbours_j = vec![false; n];
        for i in 0..n {
            let mut deg_i = 0i32;
            for x in sources[i]..sources[i + 1] {
                let j = targets[x];
                if !neighbours_i[j] {
                    // ignore multiedges
                    neighbours_i[j] = true; // set up sort of hashset
                    deg_i += 1;
                }
            }
            for x in sources[i]..sources[i + 1] {
                let j = targets[x];
                let mut intersect = 0i32;
                let mut deg_j = 0i32;
                for y in sources[j]..sources[j + 1] {
                    let k = targets[y];
                    if !neighbours_j[k] {
                        // ignore multiedges
                        neighbours_j[k] = true; // set up sort of hashset
                        deg_j += 1;
                        if neighbours_i[k] {
                            intersect += 1;
                        }
                    }
                }
                weights[x] = (deg_i + deg_j - (2 * intersect)) as f32;
                for y in sources[j]..sources[j + 1] {
                    let k = targets[y];
                    neighbours_j[k] = false; // reset sort of hashset
                }
            }
            for x in sources[i]..sources[i + 1] {
                let j = targets[x];
                neighbours_i[j] = false; // reset sort of hashset
            }
        }
    } else {
        // TODO: model == MODEL_MDS and MODEL_CIRCUIT — UNREACHABLE() in C;
        // the engine's own warnings revert circuit/mds to shortpath before
        // this function runs, so the arm cannot fire (the loud translation
        // of C's unreachable)
        unreachable!("sgd: circuit/mds reach extract_adjacency");
    }
    GraphSgd { sources, pinneds, targets, weights }
}

/// sgd.c:139-255 — `sgd`.  `MaxIter` is a FIXED count here; `Epsilon` is the
/// minimum step size (scan_graph_mode's .01).  `positions` is ND_pos (the
/// rows are read for the initial copy and written back x/y ONLY).
pub fn sgd(
    st: &mut NeatoState,
    input: &AdjacencyInput,
    fixed: &[bool],
    model: i32,
    maxiter: i32,
    positions: &mut [Vec<f64>],
    rstate: &mut RkState,
    diag: &mut crate::layout::Diagnostics,
) {
    let mut model = model;
    if model == MODEL_CIRCUIT {
        diag.record(
            crate::layout::DiagLevel::Warn,
            "circuit model not yet supported in Gmode=sgd, reverting to shortpath model\n"
                .to_string(),
        );
        model = MODEL_SHORTPATH;
    }
    if model == MODEL_MDS {
        diag.record(
            crate::layout::DiagLevel::Warn,
            "mds model not yet supported in Gmode=sgd, reverting to shortpath model\n".to_string(),
        );
        model = MODEL_SHORTPATH;
    }
    let n = positions.len();

    // calculate how many terms will be needed as fixed nodes can be ignored
    // (the C's `n_fixed` counter counts NON-fixed nodes)
    let mut n_fixed = 0usize;
    let mut n_terms = 0usize;
    for i in 0..n {
        if !fixed[i] {
            n_fixed += 1;
            n_terms += n - n_fixed;
        }
    }
    let mut terms = vec![SgdTerm::default(); n_terms];
    // calculate term values through shortest paths
    let mut offset = 0usize;
    let graph = extract_adjacency(input, model);
    // the pinneds bitset comes from the isFixed walk, not the CSR rows
    let graph = GraphSgd { pinneds: fixed.to_vec(), ..graph };
    for i in 0..n {
        if !fixed[i] {
            offset += dijkstra_sgd(&graph, i, &mut terms, offset);
        }
    }
    debug_assert_eq!(offset, n_terms);

    // initialise annealing schedule
    //
    // THE ALL-FIXED CORNER (ruling 3, PROBED byte-stable — see the module
    // docs): n_terms == 0 reads terms[0] from a zero-length allocation in C;
    // the value is unobservable in the output bytes (no terms to update, the
    // eta consumers beyond them are Verbose-only), so the port reads 0.0f
    let (w_min, w_max) = if n_terms == 0 {
        (0.0f32, 0.0f32)
    } else {
        let mut w_min = terms[0].w;
        let mut w_max = terms[0].w;
        for t in terms.iter().skip(1) {
            w_min = w_min.min(t.w);
            w_max = w_max.max(t.w);
        }
        (w_min, w_max)
    };
    // note: Epsilon is different from MODE_KK and MODE_MAJOR as it is a
    // minimum step size rather than energy threshold; MaxIter is also
    // different as it is a fixed number of iterations rather than a maximum
    let eta_max = 1.0 / w_min as f64;
    let eta_min = st.epsilon / w_max as f64;
    let lambda = (eta_max / eta_min).ln() / (maxiter as f64 - 1.0);

    // initialise starting positions (from neatoprocs) — the caller ran
    // initial_positions (the drand48 draws + the checkStart reseed) BEFORE
    // this call, as C's call order does

    // copy initial positions and state into temporary space for speed
    let mut pos = vec![0.0f64; 2 * n];
    let unfixed: Vec<bool> = (0..n).map(|i| !fixed[i]).collect();
    for i in 0..n {
        pos[2 * i] = positions[i][0];
        pos[2 * i + 1] = positions[i][1];
    }

    // perform optimisation
    rk_seed_zero(rstate); // rk_seed(0, &rstate) — TODO in C: get seed from graph
    for t in 0..maxiter {
        fisheryates_shuffle(&mut terms, rstate);
        let eta = eta_max * (-lambda * t as f64).exp();
        for t_ij in terms.iter() {
            // cap step size
            let mu = (eta * t_ij.w as f64).min(1.0);

            let dx = pos[(2 * t_ij.i) as usize] - pos[(2 * t_ij.j) as usize];
            let dy = pos[(2 * t_ij.i + 1) as usize] - pos[(2 * t_ij.j + 1) as usize];
            let mag = crate::common::math::hypot(dx, dy);

            let r = (mu * (mag - t_ij.d as f64)) / (2.0 * mag);
            let r_x = r * dx;
            let r_y = r * dy;

            if unfixed[t_ij.i as usize] {
                pos[(2 * t_ij.i) as usize] -= r_x;
                pos[(2 * t_ij.i + 1) as usize] -= r_y;
            }
            if unfixed[t_ij.j as usize] {
                pos[(2 * t_ij.j) as usize] += r_x;
                pos[(2 * t_ij.j + 1) as usize] += r_y;
            }
        }
    }
    // copy temporary positions back into graph_t — x/y ONLY (mode=sgd under
    // dim=3 leaves the jittered z from user_pos untouched)
    for i in 0..n {
        positions[i][0] = pos[2 * i];
        positions[i][1] = pos[2 * i + 1];
    }
}

/// `rk_seed(0, &rstate)`.
fn rk_seed_zero(rstate: &mut RkState) {
    *rstate = RkState::new(0);
}

