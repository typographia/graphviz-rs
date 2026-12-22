//! `routespl.c`'s curved-edge cycle centroid (`get_cycle_centroid`, :904).
use crate::cgraph::model::Graph;
type Pt = (f64, f64);
pub(crate) fn bend(spl: &mut [Pt; 4], centroid: Pt) {
    let midpt = ((spl[0].0 + spl[3].0) / 2.0, (spl[0].1 + spl[3].1) / 2.0);
    let dx = spl[3].0 - spl[0].0;
    let dy = spl[3].1 - spl[0].1;
    let r = (dx * dx + dy * dy).sqrt() / 5.0;
    let vx = centroid.0 - midpt.0;
    let vy = centroid.1 - midpt.1;
    let mag = vx.hypot(vy);
    if mag == 0.0 {
        return;
    }
    let a = (midpt.0 - vx / mag * r, midpt.1 - vy / mag * r);
    spl[1] = a;
    spl[2] = a;
}
fn graph_centroid(bb: (Pt, Pt)) -> Pt {
    ((bb.0.0 + bb.1.0) / 2.0, (bb.0.1 + bb.1.1) / 2.0)
}
fn cycle_contains_edge(cycle: &[usize], start: usize, end: usize) -> bool {
    let len = cycle.len();
    for i in 0..len {
        let c_start = cycle[if i == 0 { len - 1 } else { i - 1 }];
        let c_end = cycle[i];
        if c_start == start && c_end == end {
            return true;
        }
    }
    false
}
fn is_cycle_unique(cycles: &[Vec<usize>], cycle: &[usize]) -> bool {
    for cur in cycles {
        if cur.len() == cycle.len() && cur.iter().all(|n| cycle.contains(n)) {
            return false;
        }
    }
    true
}
fn dfs_cycles(
    out: &[Vec<usize>],
    heads: &[usize],
    search: usize,
    visited: &mut Vec<usize>,
    end: usize,
    cycles: &mut Vec<Vec<usize>>,
) {
    if visited.contains(&search) {
        if search == end && is_cycle_unique(cycles, visited) {
            cycles.push(visited.clone());
        }
    } else {
        visited.push(search);
        for &e in &out[search] {
            dfs_cycles(out, heads, heads[e], visited, end, cycles);
        }
        visited.pop();
    }
}
fn find_all_cycles(out: &[Vec<usize>], heads: &[usize], nodes: &[usize]) -> Vec<Vec<usize>> {
    let mut cycles = Vec::new();
    for &n in nodes {
        let mut visited: Vec<usize> = Vec::new();
        dfs_cycles(out, heads, n, &mut visited, n, &mut cycles);
    }
    cycles
}
fn find_shortest_cycle_with_edge(
    cycles: &[Vec<usize>],
    start: usize,
    end: usize,
    min_size: usize,
) -> Option<&[usize]> {
    let mut shortest: Option<&[usize]> = None;
    for cycle in cycles {
        if cycle.len() < min_size {
            continue;
        }
        if shortest.is_none() || shortest.unwrap().len() > cycle.len() {
            if cycle_contains_edge(cycle, start, end) {
                shortest = Some(cycle.as_slice());
            }
        }
    }
    shortest
}
pub(crate) fn cycle_centroid_from(
    out: &[Vec<usize>],
    heads: &[usize],
    nodes: &[usize],
    coord: &mut dyn FnMut(usize) -> Pt,
    tail: usize,
    head: usize,
    bb: (Pt, Pt),
) -> Pt {
    let cycles = find_all_cycles(out, heads, nodes);
    let Some(cycle) = find_shortest_cycle_with_edge(&cycles, tail, head, 3) else {
        return graph_centroid(bb);
    };
    let mut sum = (0.0, 0.0);
    for &n in cycle {
        let p = coord(n);
        sum.0 += p.0;
        sum.1 += p.1;
    }
    let cnt = cycle.len() as f64;
    (sum.0 / cnt, sum.1 / cnt)
}
pub(crate) fn cycle_centroid(
    g: &Graph,
    nodes: &[usize],
    coord: &mut dyn FnMut(usize) -> Pt,
    ei: usize,
    bb: (Pt, Pt),
) -> Pt {
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); g.iter_nodes().count()];
    for (i, e) in g.edges.iter().enumerate() {
        out[e.tail].push(i);
    }
    for list in out.iter_mut() {
        crate::common::sort::sort_by_key(&mut *list, &mut |&i| (g.edges[i].head, i));
    }
    let heads: Vec<usize> = g.edges.iter().map_collect(|e| e.head);
    let e = &g.edges[ei];
    cycle_centroid_from(&out, &heads, nodes, coord, e.tail, e.head, bb)
}
use crate::common::iter::IteratorExt as _;
