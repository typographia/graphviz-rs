//! `lib/neatogen/stuff.c`'s MODE_KK half: the distance tables
use crate::common::rng::Lcg48;
use crate::layout::neato::solve::solve;
use crate::layout::neato::state::{InitKind, MAXDIM_USIZE, P_SET};
pub struct KkTables {
    pub dist: Vec<Vec<f64>>,
    pub spring: Vec<Vec<f64>>,
    pub sum_t: Vec<Vec<f64>>,
    pub t: Vec<Vec<Vec<f64>>>,
    pub move_count: i32,
    pub nd_dist: Vec<f64>,
    pub heapindex: Vec<i32>,
    pub hops: Vec<i32>,
}
impl KkTables {
    pub fn new(n: usize, ndim: usize, initial_dist: f64) -> Self {
        KkTables {
            dist: vec![vec![initial_dist; n]; n],
            spring: vec![vec![1.0; n]; n],
            sum_t: vec![vec![1.0; ndim]; n],
            t: vec![vec![vec![0.0; ndim]; n]; n],
            move_count: 0,
            nd_dist: vec![0.0; n],
            heapindex: vec![-1; n],
            hops: vec![0; n],
        }
    }
}
pub fn distvec(p0: &[f64], p1: &[f64], ndim: usize, vec: &mut [f64]) -> f64 {
    let mut dist = 0.0f64;
    for k in 0..ndim {
        vec[k] = p0[k] - p1[k];
        dist += vec[k] * vec[k];
    }
    dist = dist.sqrt();
    dist
}
pub fn jitter_d(pos: &mut [f64], n_g: usize, n: usize, ndim: usize, rng48: &mut Lcg48) {
    for k in n..ndim {
        pos[k] = n_g as f64 * rng48.next_f64();
    }
}
pub fn jitter3d(pos: &mut [f64], n_g: usize, ndim: usize, rng48: &mut Lcg48) {
    jitter_d(pos, n_g, 2, ndim, rng48);
}
pub fn randompos(pos: &mut [f64], n_g: usize, ndim: usize, rng48: &mut Lcg48) {
    pos[0] = n_g as f64 * rng48.next_f64();
    pos[1] = n_g as f64 * rng48.next_f64();
    if ndim > 2 {
        jitter3d(pos, n_g, ndim, rng48);
    }
}
pub struct DijkstraHeap {
    heap: Vec<usize>,
    heapsize: usize,
}
impl DijkstraHeap {
    pub fn new(n_g: usize) -> Self {
        DijkstraHeap {
            heap: vec![0usize; n_g + 1],
            heapsize: 0,
        }
    }
    fn heapup(heap: &mut [usize], v: usize, tab: &mut KkTables) {
        let mut i = tab.heapindex[v] as usize;
        while i > 0 {
            let par = (i - 1) / 2;
            let u = heap[par];
            if tab.nd_dist[u] <= tab.nd_dist[v] {
                break;
            }
            heap[par] = v;
            tab.heapindex[v] = par as i32;
            heap[i] = u;
            tab.heapindex[u] = i as i32;
            i = par;
        }
    }
    fn heapdown(heap: &mut [usize], v: usize, tab: &mut KkTables, heapsize: usize) {
        let mut i = tab.heapindex[v] as usize;
        loop {
            let left = 2 * i + 1;
            if left >= heapsize {
                break;
            }
            let right = left + 1;
            let c = if right < heapsize && tab.nd_dist[heap[right]] < tab.nd_dist[heap[left]] {
                right
            } else {
                left
            };
            let u = heap[c];
            if tab.nd_dist[v] <= tab.nd_dist[u] {
                break;
            }
            heap[c] = v;
            tab.heapindex[v] = c as i32;
            heap[i] = u;
            tab.heapindex[u] = i as i32;
            i = c;
        }
    }
    pub fn enqueue(&mut self, v: usize, tab: &mut KkTables) {
        debug_assert!(tab.heapindex[v] < 0);
        let i = self.heapsize;
        self.heapsize += 1;
        tab.heapindex[v] = i as i32;
        self.heap[i] = v;
        if i > 0 {
            let mut heap = std::mem::take(&mut self.heap);
            Self::heapup(&mut heap, v, tab);
            self.heap = heap;
        }
    }
    pub fn dequeue(&mut self, tab: &mut KkTables) -> Option<usize> {
        if self.heapsize == 0 {
            return None;
        }
        let rv = self.heap[0];
        self.heapsize -= 1;
        let i = self.heapsize;
        let v = self.heap[i];
        self.heap[0] = v;
        tab.heapindex[v] = 0;
        if i > 1 {
            let heapsize = self.heapsize;
            let mut heap = std::mem::take(&mut self.heap);
            Self::heapdown(&mut heap, v, tab, heapsize);
            self.heap = heap;
        }
        tab.heapindex[rv] = -1;
        Some(rv)
    }
}
pub fn shortest_path(
    tab: &mut KkTables,
    n_g: usize,
    ndim: usize,
    initial_dist: f64,
    edges_of: &dyn Fn(usize) -> Vec<(usize, f64)>,
) {
    let mut heap = DijkstraHeap::new(n_g);
    for src in 0..n_g {
        s1(&mut heap, tab, n_g, ndim, initial_dist, src, edges_of);
    }
}
fn s1(
    heap: &mut DijkstraHeap,
    tab: &mut KkTables,
    n_g: usize,
    ndim: usize,
    initial_dist: f64,
    src: usize,
    edges_of: &dyn Fn(usize) -> Vec<(usize, f64)>,
) {
    for t in 0..n_g {
        tab.nd_dist[t] = initial_dist;
    }
    tab.nd_dist[src] = 0.0;
    tab.hops[src] = 0;
    heap.enqueue(src, tab);
    while let Some(v) = heap.dequeue(tab) {
        if v != src {
            tab.dist[src][v] = tab.nd_dist[v];
            tab.dist[v][src] = tab.nd_dist[v];
        }
        for (u, edist) in edges_of(v) {
            let f = tab.nd_dist[v] + edist;
            if tab.nd_dist[u] > f {
                tab.nd_dist[u] = f;
                if tab.heapindex[u] >= 0 {
                    let mut slab = std::mem::take(&mut heap.heap);
                    DijkstraHeap::heapup(&mut slab, u, tab);
                    heap.heap = slab;
                } else {
                    tab.hops[u] = tab.hops[v] + 1;
                    heap.enqueue(u, tab);
                }
            }
        }
    }
    let _ = ndim;
}
pub fn initial_positions(
    tab: &mut KkTables,
    n_g: usize,
    ndim: usize,
    pos: &mut [Vec<f64>],
    pins: &[u8],
    initial_dist: f64,
    rng48: &mut Lcg48,
    run_check_start: &mut dyn FnMut() -> InitKind,
    once_warn: &mut dyn FnMut() -> bool,
    edges_of: &dyn Fn(usize) -> Vec<(usize, f64)>,
    diag: &mut crate::layout::Diagnostics,
) -> InitKind {
    let init = run_check_start();
    if init == InitKind::Regular {
        return init;
    }
    if init == InitKind::Self_ && once_warn() {
        diag.record(
            crate::layout::DiagLevel::Warn,
            "start=0 not supported with mode=self - ignored\n".to_string(),
        );
    }
    for i in 0..n_g {
        if pins[i] > 0 {
            continue;
        }
        randompos(&mut pos[i], 1, ndim, rng48);
    }
    let _ = (tab, initial_dist, edges_of);
    init
}
pub fn diffeq_model(
    tab: &mut KkTables,
    n_g: usize,
    ndim: usize,
    pos: &[Vec<f64>],
    edge_factor_of: &dyn Fn(usize, usize) -> Option<f64>,
) {
    for i in 0..n_g {
        for j in 0..i {
            let mut f =
                crate::layout::neato::state::SPRING_COEFF / (tab.dist[i][j] * tab.dist[i][j]);
            if let Some(factor) = edge_factor_of(i, j) {
                f *= factor;
            }
            tab.spring[i][j] = f;
            tab.spring[j][i] = f;
        }
    }
    for i in 0..n_g {
        for k in 0..ndim {
            tab.sum_t[i][k] = 0.0;
        }
    }
    let mut del = [0.0f64; MAXDIM_USIZE];
    for i in 0..n_g {
        for j in 0..n_g {
            if i == j {
                continue;
            }
            let dist = distvec(&pos[i], &pos[j], ndim, &mut del);
            for k in 0..ndim {
                tab.t[i][j][k] = tab.spring[i][j] * (del[k] - tab.dist[i][j] * del[k] / dist);
                tab.sum_t[i][k] += tab.t[i][j][k];
            }
        }
    }
}
#[allow(
    dead_code,
    reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs"
)]
fn total_e(tab: &KkTables, n_g: usize, ndim: usize, pos: &[Vec<f64>]) -> f64 {
    let mut e = 0.0f64;
    for i in 0..n_g.saturating_sub(1) {
        for j in i + 1..n_g {
            let mut t0 = 0.0f64;
            for d in 0..ndim {
                let t1 = pos[i][d] - pos[j][d];
                t0 += t1 * t1;
            }
            e += tab.spring[i][j]
                * (t0 + tab.dist[i][j] * tab.dist[i][j] - 2.0 * tab.dist[i][j] * t0.sqrt());
        }
    }
    e
}
pub fn solve_model(
    tab: &mut KkTables,
    n_g: usize,
    ndim: usize,
    pos: &mut [Vec<f64>],
    pins: &[u8],
    maxiter: i32,
    epsilon: f64,
    damping: f64,
    rng48: &mut Lcg48,
    edge_factor_of: &dyn Fn(usize, usize) -> Option<f64>,
    graph_name: &str,
    diag: &mut crate::layout::Diagnostics,
) {
    let epsilon2 = epsilon * epsilon;
    while let Some(np) = choose_node(tab, n_g, ndim, pins, maxiter, epsilon2) {
        move_node(tab, n_g, ndim, pos, np, damping, rng48);
    }
    if tab.move_count == maxiter {
        diag.record(
            crate::layout::DiagLevel::Warn,
            format!("Max. iterations ({maxiter}) reached on graph {graph_name}\n"),
        );
    }
    let _ = edge_factor_of;
}
pub fn choose_node(
    tab: &mut KkTables,
    n_g: usize,
    ndim: usize,
    pins: &[u8],
    maxiter: i32,
    epsilon2: f64,
) -> Option<usize> {
    if tab.move_count >= maxiter {
        return None;
    }
    let mut max = 0.0f64;
    let mut choice: Option<usize> = None;
    for i in 0..n_g {
        if pins[i] > P_SET {
            continue;
        }
        let mut m = 0.0f64;
        for k in 0..ndim {
            m += tab.sum_t[i][k] * tab.sum_t[i][k];
        }
        if m > max {
            choice = Some(i);
            max = m;
        }
    }
    if max < epsilon2 {
        choice = None;
    }
    choice
}
fn d2e(tab: &KkTables, n_g: usize, ndim: usize, pos: &[Vec<f64>], n: usize, m: &mut [f64]) {
    for l in 0..ndim {
        for k in 0..ndim {
            m[l * ndim + k] = 0.0;
        }
    }
    let mut t = [0.0f64; MAXDIM_USIZE];
    for i in 0..n_g {
        if n == i {
            continue;
        }
        let mut sq = 0.0f64;
        for k in 0..ndim {
            t[k] = pos[n][k] - pos[i][k];
            sq += t[k] * t[k];
        }
        let scale = 1.0 / sq.powf(1.5);
        for k in 0..ndim {
            for l in 0..k {
                m[l * ndim + k] += tab.spring[n][i] * tab.dist[n][i] * t[k] * t[l] * scale;
            }
            m[k * ndim + k] +=
                tab.spring[n][i] * (1.0 - tab.dist[n][i] * (sq - t[k] * t[k]) * scale);
        }
    }
    for k in 1..ndim {
        for l in 0..k {
            m[k * ndim + l] = m[l * ndim + k];
        }
    }
    let _ = 0;
}
pub fn move_node(
    tab: &mut KkTables,
    n_g: usize,
    ndim: usize,
    pos: &mut [Vec<f64>],
    n: usize,
    damping: f64,
    rng48: &mut Lcg48,
) {
    let mut b = [0.0f64; MAXDIM_USIZE];
    let mut c = [0.0f64; MAXDIM_USIZE];
    let mut a = vec![0.0f64; ndim * ndim];
    d2e(tab, n_g, ndim, pos, n, &mut a);
    for i in 0..ndim {
        c[i] = -tab.sum_t[n][i];
    }
    let mut ill_conditioned = false;
    solve(&mut a, &mut b, &mut c, ndim, &mut ill_conditioned);
    for i in 0..ndim {
        let damped = (damping + 2.0 * (1.0 - damping) * rng48.next_f64()) * b[i];
        b[i] = damped;
        pos[n][i] += b[i];
    }
    tab.move_count += 1;
    update_arrays(tab, n_g, ndim, pos, n);
}
fn update_arrays(tab: &mut KkTables, n_g: usize, ndim: usize, pos: &[Vec<f64>], i: usize) {
    let mut del = [0.0f64; MAXDIM_USIZE];
    for k in 0..ndim {
        tab.sum_t[i][k] = 0.0;
    }
    for j in 0..n_g {
        if i == j {
            continue;
        }
        let dist = distvec(&pos[i], &pos[j], ndim, &mut del);
        for k in 0..ndim {
            tab.t[i][j][k] = tab.spring[i][j] * (del[k] - tab.dist[i][j] * del[k] / dist);
            tab.sum_t[i][k] += tab.t[i][j][k];
            let old = tab.t[j][i][k];
            tab.t[j][i][k] = -tab.t[i][j][k];
            tab.sum_t[j][k] += tab.t[j][i][k] - old;
        }
    }
}
