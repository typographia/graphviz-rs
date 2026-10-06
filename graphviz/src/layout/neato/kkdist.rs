//! `lib/neatogen/bfs.c` + `lib/neatogen/dijkstra.c` — the single-source
//! distance kernels over the sparse [`VtxData`] graph.  `DistType` is C
//! `int` (sparsegraph.h:39); the fill values for unreachable nodes
//! (`closestDist + 10`, `prevClosestDist + 10` capped at INT_MAX,
//! `FLT_MAX` for the float form) are load-bearing
//! (ModelMatrixRule/ScanGraphModeReduceRule's distance notes).

use crate::layout::neato::state::VtxData;

/// bfs.c:24-56 — `bfs`: the unweighted sweep.  `graph[0].ewgts == NULL`
/// bumps by 1, else the edge's own weight (cast to DistType); unreachable
/// nodes take `closestDist + 10` where `closestDist` is the LAST dequeued
/// vertex's distance.
pub fn bfs(vertex: usize, graph: &[VtxData], n: usize, dist: &mut [i32]) {
    let mut closest_dist = i32::MAX;

    // initial distances with edge weights
    for d in dist.iter_mut().take(n) {
        *d = -1;
    }
    dist[vertex] = 0;

    let mut queue: std::collections::VecDeque<usize> = std::collections::VecDeque::new();
    queue.push_back(vertex);

    while let Some(closest_vertex) = queue.pop_front() {
        closest_dist = dist[closest_vertex];
        let row = &graph[closest_vertex];
        for i in 1..row.edges.len() {
            let neighbor = row.edges[i] as usize;
            // `dist[neighbor] < -0.5` — first time to reach neighbor
            if dist[neighbor] < -0.5f64 as i32 || dist[neighbor] < 0 {
                let bump = if graph[0].ewgts.is_none() {
                    1
                } else {
                    row.ewgts.as_ref().expect("ewgts")[i] as i32
                };
                dist[neighbor] = closest_dist + bump;
                queue.push_back(neighbor);
            }
        }
    }

    // for dealing with disconnected graphs
    for d in dist.iter_mut().take(n) {
        if *d < 0 {
            // `i` is not connected to `vertex`
            *d = closest_dist + 10;
        }
    }
}

/// The dijkstra.c heap: `data[i] = vertexNum <== index[vertexNum] = i`.
struct Heap {
    data: Vec<usize>,
    heap_size: usize,
    index: Vec<usize>,
}

impl Heap {
    /// dijkstra.c:69-91 — `initHeap` (the `Word = DistType = int` form; the
    /// float twin is [`init_heap_f`]).  `n - 1` slots; `n == 1` allocates
    /// zero and loops never run.
    fn init(start_vertex: usize, dist: &[i32], n: usize) -> Self {
        let mut data = vec![0usize; n.saturating_sub(1)];
        let mut index = vec![0usize; n];
        let mut count = 0usize;
        for i in 0..n {
            if i != start_vertex {
                data[count] = i;
                index[i] = count;
                count += 1;
            }
        }
        let mut h = Heap { data, heap_size: n - 1, index };
        // `for (j = (n - 1) / 2; j >= 0; j--)` — signed, so it runs for
        // n >= 2 and skips n <= 1
        if n >= 2 {
            for j in (0..=(n - 1) / 2).rev() {
                h.heapify(j, dist);
            }
        }
        h
    }

    fn inside_heap(&self, i: usize) -> bool {
        i < self.heap_size
    }

    /// greaterPriority: `dist[data[i]] < dist[data[j]]` (the MIN comes up).
    fn greater_priority(&self, i: usize, j: usize, dist: &[i32]) -> bool {
        dist[self.data[i]] < dist[self.data[j]]
    }

    fn exchange(&mut self, i: usize, j: usize) {
        self.data.swap(i, j);
        self.index[self.data[i]] = i;
        self.index[self.data[j]] = j;
    }

    fn assign(&mut self, i: usize, j: usize) {
        self.data[i] = self.data[j];
        self.index[self.data[i]] = i;
    }

    fn heapify(&mut self, i: usize, dist: &[i32]) {
        let mut i = i;
        loop {
            let l = 2 * i;
            let r = 2 * i + 1;
            let mut largest;
            if self.inside_heap(l) && self.greater_priority(l, i, dist) {
                largest = l;
            } else {
                largest = i;
            }
            if self.inside_heap(r) && self.greater_priority(r, largest, dist) {
                largest = r;
            }

            if largest == i {
                break;
            }

            self.exchange(largest, i);
            i = largest;
        }
    }

    fn extract_max(&mut self, dist: &[i32]) -> Option<usize> {
        if self.heap_size == 0 {
            return None;
        }
        let max = self.data[0];
        self.data[0] = self.data[self.heap_size - 1];
        self.index[self.data[0]] = 0;
        self.heap_size -= 1;
        self.heapify(0, dist);
        Some(max)
    }

    fn increase_key(&mut self, increased_vertex: usize, new_dist: i32, dist: &mut [i32]) {
        if dist[increased_vertex] <= new_dist {
            return;
        }
        let place_in_heap = self.index[increased_vertex];
        dist[increased_vertex] = new_dist;

        // parent(i) = i/2 (dijkstra.c:36) — the heap's root is data[0] and
        // even indices are right children, so the parent is the HALF, not
        // the (i-1)/2 of a 1-based heap; the tree shape feeds the sift-up
        // path and the extraction order
        let mut i = place_in_heap;
        while i > 0 && dist[self.data[i / 2]] > new_dist {
            self.assign(i, i / 2);
            i /= 2;
        }
        self.data[i] = increased_vertex;
        self.index[increased_vertex] = i;
    }
}

/// The float twin of [`Heap::init`] (dijkstra.c:186-205).
fn init_heap_f(start_vertex: usize, dist: &[f32], n: usize) -> Heap {
    let mut data = vec![0usize; n.saturating_sub(1)];
    let mut index = vec![0usize; n];
    let mut count = 0usize;
    for i in 0..n {
        if i != start_vertex {
            data[count] = i;
            index[i] = count;
            count += 1;
        }
    }
    let mut h = Heap { data, heap_size: n - 1, index };
    if n >= 2 {
        for j in (0..=(n - 1) / 2).rev() {
            h.heapify_f(j, dist);
        }
    }
    h
}

impl Heap {
    fn greater_priority_f(&self, i: usize, j: usize, dist: &[f32]) -> bool {
        dist[self.data[i]] < dist[self.data[j]]
    }

    fn heapify_f(&mut self, i: usize, dist: &[f32]) {
        let mut i = i;
        loop {
            let l = 2 * i;
            let r = 2 * i + 1;
            let mut largest;
            if self.inside_heap(l) && self.greater_priority_f(l, i, dist) {
                largest = l;
            } else {
                largest = i;
            }
            if self.inside_heap(r) && self.greater_priority_f(r, largest, dist) {
                largest = r;
            }

            if largest == i {
                break;
            }

            self.exchange(largest, i);
            i = largest;
        }
    }

    fn extract_max_f(&mut self, dist: &[f32]) -> Option<usize> {
        if self.heap_size == 0 {
            return None;
        }
        let max = self.data[0];
        self.data[0] = self.data[self.heap_size - 1];
        self.index[self.data[0]] = 0;
        self.heap_size -= 1;
        self.heapify_f(0, dist);
        Some(max)
    }

    fn increase_key_f(&mut self, increased_vertex: usize, new_dist: f32, dist: &mut [f32]) {
        if dist[increased_vertex] <= new_dist {
            return;
        }
        let place_in_heap = self.index[increased_vertex];
        dist[increased_vertex] = new_dist;

        // parent(i) = i/2 (dijkstra.c:36) — the heap's root is data[0] and
        // even indices are right children, so the parent is the HALF, not
        // the (i-1)/2 of a 1-based heap; the tree shape feeds the sift-up
        // path and the extraction order
        let mut i = place_in_heap;
        while i > 0 && dist[self.data[i / 2]] > new_dist {
            self.assign(i, i / 2);
            i /= 2;
        }
        self.data[i] = increased_vertex;
        self.index[increased_vertex] = i;
    }
}

/// dijkstra.c:133-186 — `ngdijkstra` (the reweighted form; distances are
/// DistType).  `MAX_DIST` is INT_MAX; unreachable nodes take
/// `prevClosestDist + 10`, capped at INT_MAX (`INT_MAX - prevClosestDist <
/// 10 ? INT_MAX : prevClosestDist + 10`).
pub fn ngdijkstra(vertex: usize, graph: &[VtxData], n: usize, dist: &mut [i32]) {
    let max_dist = i32::MAX;
    let mut prev_closest_dist = max_dist;

    // initial distances with edge weights:
    for d in dist.iter_mut().take(n) {
        *d = max_dist;
    }
    dist[vertex] = 0;
    {
        let row = &graph[vertex];
        for i in 1..row.edges.len() {
            dist[row.edges[i] as usize] = row.ewgts.as_ref().expect("ngdijkstra weights")[i] as i32;
        }
    }

    let mut h = Heap::init(vertex, dist, n);

    while let Some(closest_vertex) = h.extract_max(dist) {
        let closest_dist = dist[closest_vertex];
        if closest_dist == max_dist {
            break;
        }
        let row = &graph[closest_vertex];
        for i in 1..row.edges.len() {
            let neighbor = row.edges[i] as usize;
            let new_dist = closest_dist
                .wrapping_add(row.ewgts.as_ref().expect("ngdijkstra weights")[i] as i32);
            h.increase_key(neighbor, new_dist, dist);
        }
        prev_closest_dist = closest_dist;
    }

    // For dealing with disconnected graphs:
    for d in dist.iter_mut().take(n) {
        if *d == max_dist {
            // 'i' is not connected to 'vertex'
            *d = if i32::MAX.wrapping_sub(prev_closest_dist) < 10 {
                i32::MAX
            } else {
                prev_closest_dist + 10
            };
        }
    }
}

/// dijkstra.c:268-295 — `dijkstra_f` (the float form; "Assume graph is
/// connected" — no unreachable fill here).
pub fn dijkstra_f(vertex: usize, graph: &[VtxData], n: usize, dist: &mut [f32]) {
    // initial distances with edge weights:
    for d in dist.iter_mut().take(n) {
        *d = f32::MAX;
    }
    dist[vertex] = 0.0;
    {
        let row = &graph[vertex];
        for i in 1..row.edges.len() {
            dist[row.edges[i] as usize] = row.ewgts.as_ref().expect("dijkstra_f weights")[i];
        }
    }

    let mut h = init_heap_f(vertex, dist, n);

    while let Some(closest_vertex) = h.extract_max_f(dist) {
        let closest_dist = dist[closest_vertex];
        if closest_dist == f32::MAX {
            break;
        }
        let row = &graph[closest_vertex];
        for i in 1..row.edges.len() {
            let neighbor = row.edges[i] as usize;
            let new_dist = closest_dist + row.ewgts.as_ref().expect("dijkstra_f weights")[i];
            h.increase_key_f(neighbor, new_dist, dist);
        }
    }
}

/// sgd's CSR adjacency (sgd.h:23-31 — `graph_sgd`).
pub struct GraphSgd {
    /// `sources[n + 1]`: the first edge index per node; `sources[n]` is the
    /// edge count.
    pub sources: Vec<usize>,
    /// `isFixed` per node (the pinneds bitarray).
    pub pinneds: Vec<bool>,
    /// target node id per edge slot.
    pub targets: Vec<usize>,
    /// `ED_dist` per edge slot (float).
    pub weights: Vec<f32>,
}

/// dijkstra.c:300-340 — `dijkstra_sgd`: single-source shortest paths that
/// also builds terms as it goes.  `terms` is appended to via the returned
/// count (`offset += dijkstra_sgd(...)` at sgd.c:172).
pub fn dijkstra_sgd(graph: &GraphSgd, source: usize, terms: &mut [SgdTerm], offset: usize) -> usize {
    let n = graph.sources.len() - 1;
    let mut dists = vec![f32::MAX; n];
    dists[source] = 0.0;
    for i in graph.sources[source]..graph.sources[source + 1] {
        let target = graph.targets[i];
        dists[target] = graph.weights[i];
    }
    let mut h = init_heap_f(source, &dists, n);

    let mut out = offset;
    while let Some(closest) = h.extract_max_f(&dists) {
        let d = dists[closest];
        if d == f32::MAX {
            break;
        }
        // if the target is fixed then always create a term as shortest paths
        // are not calculated from there; if not fixed then only create a term
        // if the target index is lower
        if graph.pinneds[closest] || closest < source {
            terms[out] = SgdTerm {
                i: source as i32,
                j: closest as i32,
                d,
                w: 1.0 / (d * d),
            };
            out += 1;
        }
        for i in graph.sources[closest]..graph.sources[closest + 1] {
            let target = graph.targets[i];
            let weight = graph.weights[i];
            h.increase_key_f(target, d + weight, &mut dists);
        }
    }
    out - offset
}

/// sgd.h:17-22 — `term_sgd`.
#[derive(Clone, Copy, Default, Debug)]
pub struct SgdTerm {
    pub i: i32,
    pub j: i32,
    pub d: f32,
    pub w: f32,
}
