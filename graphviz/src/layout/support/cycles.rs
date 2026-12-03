//! `routespl.c`'s curved-edge cycle centroid (`get_cycle_centroid`, :904).
//!
//! `splines=curved` bends a lone edge's control points toward the center of
//! the shortest cycle (length >= 3) that contains it; when no such cycle
//! exists it falls back to the graph bb's center.  The DFS and its
//! deduplication are C's (`find_all_cycles`, `is_cycle_unique`), including
//! the node-order start walk and the per-tail `(head, edge)` out order.

use crate::cgraph::model::Graph;

type Pt = (f64, f64);

/// `bend` (routespl.c:933-952): pull the two control points to the side of the
/// chord opposite the cycle centroid, by a fifth of the chord.  Shared by the
/// neato family's `makeStraightEdges` and dot's `splines=curved` arm.
pub(crate) fn bend(spl: &mut [Pt; 4], centroid: Pt) {
    let midpt = ((spl[0].0 + spl[3].0) / 2.0, (spl[0].1 + spl[3].1) / 2.0);
    // DIST(p,q) = sqrt(DIST2(p,q)) (geom.h:56), NOT hypot
    let dx = spl[3].0 - spl[0].0;
    let dy = spl[3].1 - spl[0].1;
    let r = (dx * dx + dy * dy).sqrt() / 5.0;
    let vx = centroid.0 - midpt.0;
    let vy = centroid.1 - midpt.1;
    let mag = vx.hypot(vy);
    if mag == 0.0 {
        return; // midpoint == centroid
    }
    let a = (midpt.0 - vx / mag * r, midpt.1 - vy / mag * r);
    spl[1] = a;
    spl[2] = a;
}

/// `get_centroid` (routespl.c:776-784): the graph bb's center.
fn graph_centroid(bb: (Pt, Pt)) -> Pt {
    ((bb.0 .0 + bb.1 .0) / 2.0, (bb.0 .1 + bb.1 .1) / 2.0)
}

/// `cycle_contains_edge` (routespl.c:795-811): the cycle list is the DFS
/// path; the edge matches the wrap-around pair (prev, cur).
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

/// `is_cycle_unique` (routespl.c:813-840): a same-length cycle with the
/// same node set is a duplicate.
fn is_cycle_unique(cycles: &[Vec<usize>], cycle: &[usize]) -> bool {
    for cur in cycles {
        if cur.len() == cycle.len() && cur.iter().all(|n| cycle.contains(n)) {
            return false;
        }
    }
    true
}

/// `dfs` (routespl.c:842-861): the visited path closes when it re-reaches
/// `search` (the walk's start), and only unique node lists are kept.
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

/// `find_all_cycles` (routespl.c:863-881): one DFS per node, in node order.
fn find_all_cycles(out: &[Vec<usize>], heads: &[usize], nodes: &[usize]) -> Vec<Vec<usize>> {
    let mut cycles = Vec::new();
    for &n in nodes {
        let mut visited: Vec<usize> = Vec::new();
        dfs_cycles(out, heads, n, &mut visited, n, &mut cycles);
    }
    cycles
}

/// `find_shortest_cycle_with_edge` (routespl.c:883-902): first-shorter-wins,
/// the `min_size` floor excludes 2-cycles (parallel edges).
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

/// `get_cycle_centroid` (routespl.c:904-931): the shortest 3+-cycle through
/// edge `ei`, averaged over its nodes; the graph bb center when there is none.
pub(crate) fn cycle_centroid(
    g: &Graph,
    nodes: &[usize],
    coord: &mut dyn FnMut(usize) -> Pt,
    ei: usize,
    bb: (Pt, Pt),
) -> Pt {
    // the agfstout walk: per tail, out-edges in (head AGSEQ, edge AGSEQ)
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); g.iter_nodes().count()];
    for (i, e) in g.edges.iter().enumerate() {
        out[e.tail].push(i);
    }
    for list in out.iter_mut() {
        list.sort_unstable_by_key(|&i| (g.edges[i].head, i));
    }
    let heads: Vec<usize> = g.edges.iter().map(|e| e.head).collect();

    let cycles = find_all_cycles(&out, &heads, nodes);
    let e = &g.edges[ei];
    let Some(cycle) = find_shortest_cycle_with_edge(&cycles, e.tail, e.head, 3) else {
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

