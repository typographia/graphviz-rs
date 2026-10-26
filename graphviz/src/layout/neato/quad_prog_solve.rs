//! `lib/neatogen/quad_prog_solve.c` — the constrained majorization solver
//! the y axis of `mode=hier` runs.
//!
//! `CMajEnv` holds the unpacked Laplacian (the packed upper triangle C passes
//! in), the level ordering and four scratch arrays; C reuses them across the
//! iterations, so the port does too.  `constrained_majorization_new_with_gaps`
//! is a block active-set sweep: nodes joined by ACTIVE constraints (equal
//! places) form a block, the block's prefix/suffix optimum is computed in
//! float32 exactly as C accumulates it, and the split with the largest
//! movement is applied.  Everything here is float32 — the Laplacian, the
//! desired places, the bounds — and the `1e-9` / `1e-2` tolerances are
//! C's literals.
//!
//! `ensureMonotonicOrderingWithGaps` sorts each level with
//! `quicksort_placef` (glibc `qsort`, the tie order decides the level
//! permutation) after lifting each node to the level's lower bound.

use crate::layout::neato::kkutils::quicksort_placef;

/// quad_prog_solve.c:365/:395 — `LIST_GET(&block, LIST_SIZE(&block) - 1)`
/// on an EMPTY block is `gv_list_get_(block, SIZE_MAX)`, tripping the LIVE
/// bounds assert (util/list.c:211).  The reference build SIGABRTs here
/// (rc 134, `gv_list_get_: Assertion 'index < list.size' failed`); the port
/// takes the loud named abort (rc 101).  Reached from real `mode=hier`
/// inputs (e.g. `digraph G { levelsgap=1; n0->n1 [len=0.5]; ... }`).
fn empty_block_abort() -> ! {
    panic!(
        "neato: gv_list_get_: Assertion 'index < list.size' failed (quad_prog_solve.c:365 + util/list.c:211; LIST_GET on an empty block — the reference build SIGABRTs here, rc 134)"
    )
}

/// quad_prog_solve.c:33-37 — `equals`: float equality within 1e-2.
fn equals(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-2
}

/// quad_prog_solve.c:39-58 — `unpackMatrix`: the packed upper triangle to a
/// dense symmetric matrix.
pub fn unpack_matrix(packed: &[f32], n: usize) -> Vec<Vec<f32>> {
    let mut mat = vec![vec![0.0f32; n]; n];
    let mut k = 0usize;
    for i in 0..n {
        for j in i..n {
            mat[j][i] = packed[k];
            mat[i][j] = packed[k];
            k += 1;
        }
    }
    mat
}

/// quad_prog_solver.h's `CMajEnv`.
pub struct CMajEnv {
    pub n: usize,
    pub ordering: Vec<i32>,
    pub levels: Vec<i32>,
    pub num_levels: usize,
    /// `e->A` — the UNPACKED Laplacian (C keeps the packed copy separately
    /// only to free it).
    pub a: Vec<Vec<f32>>,
    pub f_array1: Vec<f32>,
    pub f_array2: Vec<f32>,
    pub f_array3: Vec<f32>,
    pub f_array4: Vec<f32>,
}

impl CMajEnv {
    /// quad_prog_solve.c:426-440 — `initConstrainedMajorization`.
    pub fn new(
        packed_mat: &[f32],
        n: usize,
        ordering: Vec<i32>,
        levels: Vec<i32>,
        num_levels: usize,
    ) -> Self {
        CMajEnv {
            n,
            ordering,
            levels,
            num_levels,
            a: unpack_matrix(packed_mat, n),
            f_array1: vec![0.0f32; n],
            f_array2: vec![0.0f32; n],
            f_array3: vec![0.0f32; n],
            f_array4: vec![0.0f32; n],
        }
    }
}

/// quad_prog_solve.c:60-87 — `ensureMonotonicOrderingWithGaps`: lift each
/// node to its level's lower bound and sort each level by place.
fn ensure_monotonic_ordering_with_gaps(
    place: &mut [f32],
    n: usize,
    ordering: &mut [i32],
    levels: &[i32],
    num_levels: usize,
    levels_gap: f32,
) {
    let mut lower_bound = -1e9f32;
    let mut level = usize::MAX;
    let mut max_in_level = 0usize;
    for i in 0..n {
        if i >= max_in_level {
            // we are entering a new level
            level = level.wrapping_add(1);
            if level == num_levels {
                // last level
                max_in_level = n;
            } else {
                max_in_level = levels[level] as usize;
            }
            lower_bound = if i > 0 {
                place[ordering[i - 1] as usize] + levels_gap
            } else {
                -1e9f32
            };
            quicksort_placef(place, ordering, i, max_in_level - 1);
        }

        let node = ordering[i] as usize;
        if place[node] < lower_bound {
            place[node] = lower_bound;
        }
    }
}

/// quad_prog_solve.c:89-413 — `constrained_majorization_new_with_gaps`.
/// `place` is C's `coords[cur_axis]`.
pub fn constrained_majorization_new_with_gaps(
    e: &mut CMajEnv,
    b: &[f32],
    place: &mut [f32],
    max_iterations: i32,
    levels_gap: f32,
) {
    let n = e.n;
    if max_iterations <= 0 {
        return;
    }
    ensure_monotonic_ordering_with_gaps(
        place,
        n,
        &mut e.ordering,
        &e.levels,
        e.num_levels,
        levels_gap,
    );

    let ordering = &mut e.ordering;
    let levels = &e.levels;
    let num_levels = e.num_levels;
    let lap = &e.a;
    let desired_place = &mut e.f_array1;
    let prefix_desired_place = &mut e.f_array2;
    let suffix_desired_place = &mut e.f_array3;
    let gap = &mut e.f_array4;

    // current block (nodes connected by active constraints)
    let mut block: Vec<usize> = Vec::new();

    let mut lev = vec![0i32; n]; // level of each node
    let mut level = -1i32;
    let mut max_in_level = 0usize;
    for i in 0..n {
        if i >= max_in_level {
            // we are entering a new level
            level += 1;
            if level as usize == num_levels {
                // last level
                max_in_level = n;
            } else {
                max_in_level = levels[level as usize] as usize;
            }
        }
        let node = ordering[i] as usize;
        lev[node] = level;
    }

    let mut converged = false;
    let mut lower_bound;
    for _counter in 0..max_iterations {
        if converged {
            break;
        }
        converged = true;
        lower_bound = -1e9f32; // no lower bound for the first level
        let mut left = 0usize;
        while left < n {
            let cur_place = place[ordering[left] as usize];
            let mut target_place = cur_place;
            gap[ordering[left] as usize] = 0.0;
            let mut right = left + 1;
            while right < n {
                if lev[right] > lev[right - 1] {
                    // we are entering a new level
                    target_place += levels_gap; // may be negative
                }
                let node = ordering[right] as usize;
                // not sure if this is better than 'place[node]!=target_place'
                if (place[node] - target_place).abs() > 1e-9 {
                    break;
                }
                gap[node] = place[node] - cur_place;
                right += 1;
            }

            // compute the desired place of the block's reference point
            for i in left..right {
                let node = ordering[i] as usize;
                let mut new_place_i = -b[node];
                let lap_node = &lap[node];
                for j in 0..n {
                    if j == node {
                        continue;
                    }
                    new_place_i += lap_node[j] * place[j];
                }
                desired_place[node] = new_place_i / (-lap_node[node]) - gap[node];
            }

            // reorder the block by levels, and within levels by "relaxed"
            // desired position
            block.clear();
            let mut first_next_level;
            let mut i = left;
            while i < right {
                let level = lev[ordering[i] as usize];
                if level as usize == num_levels {
                    // last level
                    first_next_level = right;
                } else {
                    first_next_level = right.min(levels[level as usize] as usize);
                }

                // First, all nodes with desired places smaller than the
                // current place
                for j in i..first_next_level {
                    let node = ordering[j] as usize;
                    if desired_place[node] < cur_place {
                        block.push(node);
                    }
                }
                // Second, equal to the current place
                for j in i..first_next_level {
                    let node = ordering[j] as usize;
                    if desired_place[node] == cur_place {
                        block.push(node);
                    }
                }
                // Third, greater than the current place
                for j in i..first_next_level {
                    let node = ordering[j] as usize;
                    if desired_place[node] > cur_place {
                        block.push(node);
                    }
                }
                i = first_next_level;
            }

            // loop through the block and compute the desired places of its
            // prefixes
            let mut des_place_block = 0.0f32;
            let mut block_deg = 0.0f32;
            for i in 0..block.len() {
                let node = block[i];
                let mut to_block_connectivity = 0.0f32;
                let lap_node = &lap[node];
                for j in 0..i {
                    to_block_connectivity -= lap_node[block[j]];
                }
                to_block_connectivity *= 2.0;
                // update block stats
                des_place_block = (block_deg * des_place_block
                    + (-lap_node[node]) * desired_place[node]
                    + to_block_connectivity * cur_place)
                    / (block_deg - lap_node[node] + to_block_connectivity);
                prefix_desired_place[i] = des_place_block;
                block_deg += to_block_connectivity - lap_node[node];
            }

            if block.len() == n {
                // the denominator was 0 in this case
                prefix_desired_place[n - 1] = cur_place; // a "neutral" value
            }

            // loop through the block and compute the desired places of its
            // suffixes
            des_place_block = 0.0f32;
            block_deg = 0.0f32;
            for i in (0..block.len()).rev() {
                let node = block[i];
                let mut to_block_connectivity = 0.0f32;
                let lap_node = &lap[node];
                for j in i + 1..block.len() {
                    to_block_connectivity -= lap_node[block[j]];
                }
                to_block_connectivity *= 2.0;
                // update block stats
                des_place_block = (block_deg * des_place_block
                    + (-lap_node[node]) * desired_place[node]
                    + to_block_connectivity * cur_place)
                    / (block_deg - lap_node[node] + to_block_connectivity);
                suffix_desired_place[i] = des_place_block;
                block_deg += to_block_connectivity - lap_node[node];
            }

            if block.len() == n {
                // the denominator was 0 in this case
                suffix_desired_place[0] = cur_place; // a "neutral" value?
            }

            // now, find the best place to split the block
            let mut best_i: Option<usize> = None;
            let mut max_movement = 0.0f64;
            for i in 0..block.len() {
                let mut suffix_des_place = suffix_desired_place[i];
                let mut prefix_des_place = if i > 0 {
                    prefix_desired_place[i - 1]
                } else {
                    suffix_des_place
                };
                // limit moves to keep the prefix before the suffix
                if suffix_des_place < prefix_des_place {
                    if suffix_des_place < cur_place {
                        if prefix_des_place > cur_place {
                            prefix_des_place = cur_place;
                        }
                        suffix_des_place = prefix_des_place;
                    } else if prefix_des_place > cur_place {
                        prefix_des_place = suffix_des_place;
                    }
                }
                let movement = (block.len() - i) as f32 as f64
                    * ((suffix_des_place - cur_place) as f64).abs()
                    + i as f32 as f64 * ((prefix_des_place - cur_place) as f64).abs();
                if movement > max_movement {
                    max_movement = movement;
                    best_i = Some(i);
                }
            }

            let Some(&block_last) = block.last() else {
                empty_block_abort();
            };
            match best_i {
                Some(best_i) => {
                    let mut suffix_des_place = suffix_desired_place[best_i];
                    let mut prefix_des_place = if best_i > 0 {
                        prefix_desired_place[best_i - 1]
                    } else {
                        suffix_des_place
                    };

                    // compute the right border of the feasible move
                    let upper_bound = if right >= n {
                        // no nodes after the current block
                        1e9f32
                    } else {
                        // deduct gap[block[last]] since all computations are
                        // relative to the block's reference point
                        if lev[ordering[right] as usize] > lev[ordering[right - 1] as usize] {
                            place[ordering[right] as usize] - levels_gap - gap[block_last]
                        } else {
                            place[ordering[right] as usize] - gap[block_last]
                        }
                    };
                    suffix_des_place = suffix_des_place.min(upper_bound);
                    prefix_des_place = prefix_des_place.max(lower_bound);

                    // limit moves to keep the prefix before the suffix
                    if suffix_des_place < prefix_des_place {
                        if suffix_des_place < cur_place {
                            if prefix_des_place > cur_place {
                                prefix_des_place = cur_place;
                            }
                            suffix_des_place = prefix_des_place;
                        } else if prefix_des_place > cur_place {
                            prefix_des_place = suffix_des_place;
                        }
                    }

                    // move prefix:
                    for &node in block.iter().take(best_i) {
                        place[node] = prefix_des_place + gap[node];
                    }
                    // move suffix:
                    for &node in block.iter().skip(best_i) {
                        place[node] = suffix_des_place + gap[node];
                    }

                    // compute the lower bound for the next block
                    if right < n
                        && lev[ordering[right] as usize] > lev[ordering[right - 1] as usize]
                    {
                        lower_bound = place[block_last] + levels_gap;
                    } else {
                        lower_bound = place[block_last];
                    }

                    // reorder 'ordering' to reflect the change of places
                    for i in left..right {
                        ordering[i] = block[i - left] as i32;
                    }
                    converged &=
                        equals(prefix_des_place, cur_place) && equals(suffix_des_place, cur_place);
                }
                None => {
                    // no movement
                    if right < n
                        && lev[ordering[right] as usize] > lev[ordering[right - 1] as usize]
                    {
                        lower_bound = place[block_last] + levels_gap;
                    } else {
                        lower_bound = place[block_last];
                    }
                }
            }
            left = right;
        }
        // for numerical stability, keep ||place|| small
        crate::layout::neato::matrix::orthog1f(n, place);
    }
}
