//! `lib/neatogen/stuff.c`'s MODE_KK half: the distance tables
//! (`shortest_path`/`s1` over the hand-rolled binary heap), the spring
//! system (`diffeq_model`, `D2E`, `update_arrays`, `distvec`), the energy
//! descent (`choose_node`/`move_node`/`solve_model`/`total_e`) and
//! `initial_positions` (the drand48 draws + the once-per-process start=self
//! warning).
//!
//! RNG contract (W5Drand48DrawOrder): `initial_positions` re-runs checkStart
//! (srand48 per component) BEFORE its draws; `move_node` draws Ndim drand48
//! per move (`(Damping + 2 * (1 - Damping) * drand48())`, left-associated).
//! The SIGUSR1 move dump (stuff.c:549-556) is test_toggle-gated and
//! unreachable in a normal run — not ported.

use crate::common::rng::Lcg48;
use crate::layout::neato::solve::solve;
use crate::layout::neato::state::{InitKind, P_SET, MAXDIM_USIZE};

/// The KK state tables (`GD_dist`/`GD_spring`/`GD_sum_t`/`GD_t`/`GD_move` +
/// the per-node solver records `ND_dist`/`ND_heapindex`/`ND_hops` in ND_id
/// order).  `scan_graph_mode` allocates dist/spring/sum_t/t only under
/// `!Nop && mode == MODE_KK` (stuff.c:271-276).
pub struct KkTables {
    /// `GD_dist` (n × n).
    pub dist: Vec<Vec<f64>>,
    /// `GD_spring` (n × n).
    pub spring: Vec<Vec<f64>>,
    /// `GD_sum_t` (n × Ndim).
    pub sum_t: Vec<Vec<f64>>,
    /// `GD_t` (n × n × Ndim).
    pub t: Vec<Vec<Vec<f64>>>,
    /// `GD_move`.
    pub move_count: i32,
    /// `ND_dist` per node.
    pub nd_dist: Vec<f64>,
    /// `ND_heapindex` per node (-1 = unqueued).
    pub heapindex: Vec<i32>,
    /// `ND_hops` per node.
    pub hops: Vec<i32>,
}

impl KkTables {
    /// `new_array`/`new_3array` fills (stuff.c:39-93 + :272-275).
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

/// stuff.c:26-37 — `distvec`.
pub fn distvec(p0: &[f64], p1: &[f64], ndim: usize, vec: &mut [f64]) -> f64 {
    let mut dist = 0.0f64;
    for k in 0..ndim {
        vec[k] = p0[k] - p1[k];
        dist += vec[k] * vec[k];
    }
    dist = dist.sqrt();
    dist
}

/// stuff.c:298-303 — `jitter_d`: `ND_pos[np][k] = nG * drand48()` for k in
/// n..Ndim.
pub fn jitter_d(pos: &mut [f64], n_g: usize, n: usize, ndim: usize, rng48: &mut Lcg48) {
    for k in n..ndim {
        pos[k] = n_g as f64 * rng48.next_f64();
    }
}

/// stuff.c:305-308 — `jitter3d`.
pub fn jitter3d(pos: &mut [f64], n_g: usize, ndim: usize, rng48: &mut Lcg48) {
    jitter_d(pos, n_g, 2, ndim, rng48);
}

/// stuff.c:310-316 — `randompos` (nG == 1 at the initial_positions call).
pub fn randompos(pos: &mut [f64], n_g: usize, ndim: usize, rng48: &mut Lcg48) {
    pos[0] = n_g as f64 * rng48.next_f64();
    pos[1] = n_g as f64 * rng48.next_f64();
    if ndim > 2 {
        jitter3d(pos, n_g, ndim, rng48);
    }
}

/// The hand-rolled binary heap over node ids (stuff.c:560-632) —
/// `Heap`/`Heapsize`/`Src` are file statics in C; the port owns them here.
pub struct DijkstraHeap {
    heap: Vec<usize>,
    heapsize: usize,
    // `ND_heapindex`/`ND_dist` live in the tables; C's macros read them
    // through the node pointers.
}

impl DijkstraHeap {
    pub fn new(n_g: usize) -> Self {
        DijkstraHeap { heap: vec![0usize; n_g + 1], heapsize: 0 }
    }

    /// stuff.c:564-579 — `heapup`.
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

    /// stuff.c:581-602 — `heapdown`.
    fn heapdown(heap: &mut [usize], v: usize, tab: &mut KkTables, heapsize: usize) {
        let mut i = tab.heapindex[v] as usize;
        loop {
            let left = 2 * i + 1;
            if left >= heapsize {
                break;
            }
            let right = left + 1;
            let c = if right < heapsize
                && tab.nd_dist[heap[right]] < tab.nd_dist[heap[left]]
            {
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

    /// stuff.c:604-614 — `neato_enqueue` (the `assert(ND_heapindex(v) < 0)`
    /// translation is the loud index shape; the callers only enqueue
    /// unqueued nodes).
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

    /// stuff.c:616-632 — `neato_dequeue`.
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

/// stuff.c:634-649 + :651-683 — `shortest_path`/`s1`: per source node (in
/// creation order) a Dijkstra over ED_dist with the hand-rolled heap; both
/// GD_dist triangles take the REACHED distance, unreachable pairs keep
/// Initial_dist.
///
/// `edges_of` supplies each node's `agfstedge` walk as `(other, ED_dist)`
/// pairs (out-edges then in-edges, loops skipped — the engine's component
/// view).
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

/// stuff.c:651-683 — `s1`.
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
            // make_spring(G, Src, v, ND_dist(v)) — both triangles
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

/// stuff.c:318-339 — `initial_positions`: checkStart AGAIN (the srand48
/// reseed), start=regular returns (initRegular already placed), start=self
/// warns ONCE PER PROCESS then falls through to random placement; per
/// GD_neato_nlist node: hasPos keeps, else randompos.
///
/// `run_check_start` is the engine's checkStart closure (returns the init
/// kind); `once_warn` is the process-once flag's setter (returns true the
/// first time).  Returns the resolved init.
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
        // the text's "0" is the stale spelling of INIT_SELF (stuff.c:331)
        diag.record(
            crate::layout::DiagLevel::Warn,
            "start=0 not supported with mode=self - ignored\n".to_string(),
        );
    }

    for i in 0..n_g {
        // hasPos(np)
        if pins[i] > 0 {
            continue;
        }
        randompos(&mut pos[i], 1, ndim, rng48);
    }
    let _ = (tab, initial_dist, edges_of);
    init
}

/// stuff.c:341-387 — `diffeq_model`: the spring weights (the DIRECTED
/// agfindedge lookup — KkDiffeqRule: a pair whose edge is stored
/// tail=j,head=i gets NO factor) and GD_t/GD_sum_t.
///
/// `edge_factor_of(i, j)` is the engine's directed lookup: `Some(ED_factor)`
/// when `agfindedge(G, nlist[i], nlist[j])` finds an edge.
pub fn diffeq_model(
    tab: &mut KkTables,
    n_g: usize,
    ndim: usize,
    pos: &[Vec<f64>],
    edge_factor_of: &dyn Fn(usize, usize) -> Option<f64>,
) {
    // init springs
    for i in 0..n_g {
        for j in 0..i {
            let mut f = crate::layout::neato::state::SPRING_COEFF / (tab.dist[i][j] * tab.dist[i][j]);
            if let Some(factor) = edge_factor_of(i, j) {
                f *= factor;
            }
            tab.spring[i][j] = f;
            tab.spring[j][i] = f;
        }
    }

    // init differential equation solver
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
                tab.t[i][j][k] = tab.spring[i][j]
                    * (del[k] - tab.dist[i][j] * del[k] / dist);
                tab.sum_t[i][k] += tab.t[i][j][k];
            }
        }
    }
}

/// stuff.c:390-412 — `total_e` (Verbose-only; kept for the shape).
#[allow(dead_code, reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs")]
fn total_e(tab: &KkTables, n_g: usize, ndim: usize, pos: &[Vec<f64>]) -> f64 {
    let mut e = 0.0f64; // 2*energy
    for i in 0..n_g.saturating_sub(1) {
        for j in i + 1..n_g {
            let mut t0 = 0.0f64;
            for d in 0..ndim {
                let t1 = pos[i][d] - pos[j][d];
                t0 += t1 * t1;
            }
            e += tab.spring[i][j]
                * (t0 + tab.dist[i][j] * tab.dist[i][j]
                    - 2.0 * tab.dist[i][j] * t0.sqrt());
        }
    }
    e
}

/// stuff.c:414-432 — `solve_model`: choose_node → move_node until NULL; the
/// MaxIter warning is ALWAYS-ON.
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

/// stuff.c:495-529 — `choose_node`: the non-(> P_SET)-pinned node
/// maximizing sum_t² (ties keep the FIRST — strict `>`); max < Epsilon2 →
/// NULL.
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

/// stuff.c:460-493 — `D2E` (the Msub symmetric fill order as written; the
/// scale is `1 / pow(sq, 1.5)` — a DIVISION by pow).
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
                m[l * ndim + k] +=
                    tab.spring[n][i] * tab.dist[n][i] * t[k] * t[l] * scale;
            }
            m[k * ndim + k] += tab.spring[n][i]
                * (1.0 - tab.dist[n][i] * (sq - t[k] * t[k]) * scale);
        }
    }
    for k in 1..ndim {
        for l in 0..k {
            m[k * ndim + l] = m[l * ndim + k];
        }
    }
    let _ = 0;
}

/// stuff.c:531-558 — `move_node`: D2E, the LANDED solve on the Ndim×Ndim
/// system, then the damping draws (Ndim per move, left-associated) and the
/// position update; GD_move++; update_arrays.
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
        // `b[i] = (Damping + 2 * (1 - Damping) * drand48()) * b[i]` —
        // left-associative: ((2*(1-Damping)) * drand48())
        let damped = (damping + 2.0 * (1.0 - damping) * rng48.next_f64()) * b[i];
        b[i] = damped;
        pos[n][i] += b[i];
    }
    tab.move_count += 1;
    update_arrays(tab, n_g, ndim, pos, n);
}

/// stuff.c:434-458 — `update_arrays` (the symmetric GD_t bookkeeping).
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
