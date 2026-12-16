//! `lib/neatogen/quad_prog_solve.c` — the constrained majorization solver
use crate::layout::neato::kkutils::quicksort_placef;
fn empty_block_abort() -> ! {
    panic!(
        "neato: gv_list_get_: Assertion 'index < list.size' failed (quad_prog_solve.c:365 + util/list.c:211; LIST_GET on an empty block — the reference build SIGABRTs here, rc 134)"
    )
}
fn equals(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-2
}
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
pub struct CMajEnv {
    pub n: usize,
    pub ordering: Vec<i32>,
    pub levels: Vec<i32>,
    pub num_levels: usize,
    pub a: Vec<Vec<f32>>,
    pub f_array1: Vec<f32>,
    pub f_array2: Vec<f32>,
    pub f_array3: Vec<f32>,
    pub f_array4: Vec<f32>,
}
impl CMajEnv {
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
            level = level.wrapping_add(1);
            if level == num_levels {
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
    let mut block: Vec<usize> = Vec::new();
    let mut lev = vec![0i32; n];
    let mut level = -1i32;
    let mut max_in_level = 0usize;
    for i in 0..n {
        if i >= max_in_level {
            level += 1;
            if level as usize == num_levels {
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
        lower_bound = -1e9f32;
        let mut left = 0usize;
        while left < n {
            let cur_place = place[ordering[left] as usize];
            let mut target_place = cur_place;
            gap[ordering[left] as usize] = 0.0;
            let mut right = left + 1;
            while right < n {
                if lev[right] > lev[right - 1] {
                    target_place += levels_gap;
                }
                let node = ordering[right] as usize;
                if (place[node] - target_place).abs() > 1e-9 {
                    break;
                }
                gap[node] = place[node] - cur_place;
                right += 1;
            }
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
            block.clear();
            let mut first_next_level;
            let mut i = left;
            while i < right {
                let level = lev[ordering[i] as usize];
                if level as usize == num_levels {
                    first_next_level = right;
                } else {
                    first_next_level = right.min(levels[level as usize] as usize);
                }
                for j in i..first_next_level {
                    let node = ordering[j] as usize;
                    if desired_place[node] < cur_place {
                        block.push(node);
                    }
                }
                for j in i..first_next_level {
                    let node = ordering[j] as usize;
                    if desired_place[node] == cur_place {
                        block.push(node);
                    }
                }
                for j in i..first_next_level {
                    let node = ordering[j] as usize;
                    if desired_place[node] > cur_place {
                        block.push(node);
                    }
                }
                i = first_next_level;
            }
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
                des_place_block = (block_deg * des_place_block
                    + (-lap_node[node]) * desired_place[node]
                    + to_block_connectivity * cur_place)
                    / (block_deg - lap_node[node] + to_block_connectivity);
                prefix_desired_place[i] = des_place_block;
                block_deg += to_block_connectivity - lap_node[node];
            }
            if block.len() == n {
                prefix_desired_place[n - 1] = cur_place;
            }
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
                des_place_block = (block_deg * des_place_block
                    + (-lap_node[node]) * desired_place[node]
                    + to_block_connectivity * cur_place)
                    / (block_deg - lap_node[node] + to_block_connectivity);
                suffix_desired_place[i] = des_place_block;
                block_deg += to_block_connectivity - lap_node[node];
            }
            if block.len() == n {
                suffix_desired_place[0] = cur_place;
            }
            let mut best_i: Option<usize> = None;
            let mut max_movement = 0.0f64;
            for i in 0..block.len() {
                let mut suffix_des_place = suffix_desired_place[i];
                let mut prefix_des_place = if i > 0 {
                    prefix_desired_place[i - 1]
                } else {
                    suffix_des_place
                };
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
                    let upper_bound = if right >= n {
                        1e9f32
                    } else {
                        if lev[ordering[right] as usize] > lev[ordering[right - 1] as usize] {
                            place[ordering[right] as usize] - levels_gap - gap[block_last]
                        } else {
                            place[ordering[right] as usize] - gap[block_last]
                        }
                    };
                    suffix_des_place = suffix_des_place.min(upper_bound);
                    prefix_des_place = prefix_des_place.max(lower_bound);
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
                    for &node in block.iter().take(best_i) {
                        place[node] = prefix_des_place + gap[node];
                    }
                    for &node in block.iter().skip(best_i) {
                        place[node] = suffix_des_place + gap[node];
                    }
                    if right < n
                        && lev[ordering[right] as usize] > lev[ordering[right - 1] as usize]
                    {
                        lower_bound = place[block_last] + levels_gap;
                    } else {
                        lower_bound = place[block_last];
                    }
                    for i in left..right {
                        ordering[i] = block[i - left] as i32;
                    }
                    converged &=
                        equals(prefix_des_place, cur_place) && equals(suffix_des_place, cur_place);
                }
                None => {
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
        crate::layout::neato::matrix::orthog1f(n, place);
    }
}
