//! `lib/neatogen/closest.c` — the 1-D closest-pairs graph builder feeding
//! `iterativePCA_1D` (the 2-D smart-ini direction).  THE W5 qsort site:
//! `gv_sort(ordering, n, 8, cmp, place)` at closest.c:179 orders `size_t`
//! indices by their `double place` value with ties in glibc-qsort order
//! (ClosestSortRule / ruling 1a — [`crate::common::glibc_qsort`] carries the
//! transcription, probe-pinned for 8-byte elements).  The pair heap's
//! `greaterPriority` breaks EQUAL distances with `rand() % 2`
//! (closest.c:77-78) — a rand() draw site in the W5RandDrawOrder contract.
//!
//! C reserves each lap row's edges/ewgts at the final stride and appends
//! into it (`graph[u].edges[graph[u].nedges++] = v`); the port grows the
//! rows by push — the reserved-but-unfilled tail slots are never read, so
//! the filled prefix is the whole observable (the consumers walk
//! `j < row.nedges`).

use crate::common::glibc_qsort;
use crate::common::rng::GlibcRand;
use crate::layout::neato::state::VtxData;

/// closest.c:31-36 — `Pair`.
#[derive(Clone, Copy, Default, Debug)]
struct Pair {
    left: usize,
    right: usize,
    dist: f64,
}

/// closest.c:52-57 — the pair heap.
struct PairHeap {
    data: Vec<Pair>,
    heap_size: usize,
    max_size: usize,
}

/// `insideHeap(h, i)`.
fn inside_heap(h: &PairHeap, i: usize) -> bool {
    i < h.heap_size
}

/// closest.c:58-59 — `greaterPriority`: strictly smaller distance wins, an
/// EQUAL distance is broken by `rand() % 2` (the draw site).
fn greater_priority(h: &PairHeap, i: usize, j: usize, rng: &mut GlibcRand) -> bool {
    let (a, b) = (h.data[i].dist, h.data[j].dist);
    a < b || (a == b && (rng.rand() % 2) != 0)
}

/// closest.c:61-76 — `heapify` (a max-heap under greaterPriority).
fn heapify(h: &mut PairHeap, i: usize, rng: &mut GlibcRand) {
    let mut i = i;
    loop {
        let l = 2 * i;
        let r = 2 * i + 1;
        let mut largest;
        if inside_heap(h, l) && greater_priority(h, l, i, rng) {
            largest = l;
        } else {
            largest = i;
        }
        if inside_heap(h, r) && greater_priority(h, r, largest, rng) {
            largest = r;
        }
        if largest == i {
            break;
        }
        h.data.swap(largest, i);
        i = largest;
    }
}

/// closest.c:88-104 — `initHeap`: all n-1 consecutive pairs, then the
/// heapify sweep `for (j = (n - 1) / 2; j != SIZE_MAX; j--)` (the unsigned
/// wrap end; n == 0 leaves heapSize 0 and both loops inert).
fn init_heap(h: &mut PairHeap, place: &[f64], ordering: &[usize], n: usize, rng: &mut GlibcRand) {
    h.heap_size = if n == 0 { 0 } else { n - 1 };
    h.max_size = h.heap_size;
    h.data = vec![Pair::default(); h.max_size];

    for i in 0..h.data.len() {
        h.data[i] = Pair {
            left: ordering[i],
            right: ordering[i + 1],
            dist: place[ordering[i + 1]] - place[ordering[i]],
        };
    }
    if n != 0 {
        let mut j = (n - 1) / 2;
        loop {
            heapify(h, j, rng);
            if j == 0 {
                break;
            }
            j -= 1;
        }
    }
}

/// closest.c:106-116 — `extractMax`.
fn extract_max(h: &mut PairHeap, rng: &mut GlibcRand) -> Option<Pair> {
    if h.heap_size == 0 {
        return None;
    }
    let max = h.data[0];
    h.data[0] = h.data[h.heap_size - 1];
    h.heap_size -= 1;
    heapify(h, 0, rng);
    Some(max)
}

/// closest.c:118-137 — `insert` (with the doubling realloc).
fn insert(h: &mut PairHeap, edge: Pair, rng: &mut GlibcRand) {
    let mut i = h.heap_size;
    if h.heap_size == h.max_size {
        let new_size = h.max_size * 2;
        h.data.resize(new_size, Pair::default());
        h.max_size = new_size;
    }
    h.heap_size += 1;
    h.data[i] = edge;
    // C's `parent(i)` is `i/2` (closest.c:56) — NOT the usual `(i-1)/2`;
    // the heap's shape, and with it the number of rand() tie-breaks, depends
    // on it.
    while i > 0 && greater_priority(h, i, i / 2, rng) {
        h.data.swap(i, i / 2);
        i /= 2;
    }
}

/// closest.c:139-151 — the gv_sort comparator (8-byte `size_t` elements
/// ordered by the `place` doubles; ties 0).
fn cmp(x: &usize, y: &usize, place: &[f64]) -> i32 {
    if place[*x] < place[*y] {
        -1
    } else if place[*x] > place[*y] {
        1
    } else {
        0
    }
}

/// closest.c:153-235 — `find_closest_pairs`.  `pairs_stack` collects the
/// extracted pairs (C's LIST push_back/pop_back — a stack).
fn find_closest_pairs(
    place: &[f64],
    n: usize,
    num_pairs: i32,
    pairs_stack: &mut Vec<Pair>,
    rng: &mut GlibcRand,
) {
    let mut heap = PairHeap { data: Vec::new(), heap_size: 0, max_size: 0 };
    let mut left = vec![0usize; n];
    let mut right = vec![0usize; n];

    // Order the nodes according to their place — THE W5 qsort site
    let mut ordering: Vec<usize> = (0..n).collect();
    glibc_qsort::glibc_qsort(&mut ordering, |x: &usize, y: &usize| cmp(x, y, place));
    let mut inv_ordering = vec![0usize; n];
    for i in 0..n {
        inv_ordering[ordering[i]] = i;
    }

    // Initialize heap with all consecutive pairs
    init_heap(&mut heap, place, &ordering, n, rng);

    // store the leftmost and rightmost neighbors of each node that were
    // entered into heap
    for i in 1..n {
        left[ordering[i]] = ordering[i - 1];
    }
    for i in 0..n.saturating_sub(1) {
        right[ordering[i]] = ordering[i + 1];
    }

    // extract the 'num_pairs' closest pairs
    for _ in 0..num_pairs {
        let Some(pair) = extract_max(&mut heap, rng) else {
            break; // not enough pairs
        };
        pairs_stack.push(pair);
        // insert to heap "descendant" pairs
        let left_index = inv_ordering[pair.left];
        let right_index = inv_ordering[pair.right];
        if left_index > 0 {
            let neighbor = ordering[left_index - 1];
            if inv_ordering[right[neighbor]] < right_index {
                // we have a new pair
                let new_pair = Pair {
                    left: neighbor,
                    right: pair.right,
                    dist: place[pair.right] - place[neighbor],
                };
                insert(&mut heap, new_pair, rng);
                right[neighbor] = pair.right;
                left[pair.right] = neighbor;
            }
        }
        if n >= 1 && right_index < n - 1 {
            let neighbor = ordering[right_index + 1];
            if inv_ordering[left[neighbor]] > left_index {
                // we have a new pair
                let new_pair = Pair {
                    left: pair.left,
                    right: neighbor,
                    dist: place[neighbor] - place[pair.left],
                };
                insert(&mut heap, new_pair, rng);
                left[neighbor] = pair.left;
                right[pair.left] = neighbor;
            }
        }
    }
}

/// closest.c:237-254 — `add_edge` (the duplicate test walks the row; both
/// rows' self-loop weights decrement, matching the C's two statements).
fn add_edge(graph: &mut [VtxData], u: usize, v: usize) {
    for i in 0..graph[u].edges.len() {
        if graph[u].edges[i] == v as i32 {
            // edge already exist
            return;
        }
    }
    // add the edge — both rows' edges AND weights grow together (C's
    // reserved slots hold 1.0; the port pushes the same value)
    graph[u].edges.push(v as i32);
    graph[v].edges.push(u as i32);
    graph[u].ewgts.as_mut().expect("u row carries ewgts").push(1.0);
    graph[v].ewgts.as_mut().expect("v row carries ewgts").push(1.0);
    graph[u].ewgts.as_mut().expect("u row carries ewgts")[0] -= 1.0;
    graph[v].ewgts.as_mut().expect("v row carries ewgts")[0] -= 1.0;
}

/// closest.c:256-300 — `construct_graph`: the unweighted laplacian rows
/// (weights 1.0 everywhere but the self slot's 0.0), edges appended from the
/// stack in pop order.
fn construct_graph(n: usize, edges_stack: &mut Vec<Pair>) -> Vec<VtxData> {
    // construct an unweighted graph using the edges 'edges_stack'
    let mut degrees = vec![1usize; n]; // save place for the self loop
    for pair in edges_stack.iter() {
        degrees[pair.left] += 1;
        degrees[pair.right] += 1;
    }

    let mut new_graph: Vec<VtxData> = (0..n)
        .map(|i| VtxData {
            edges: vec![i as i32],           // self loop for Lap
            ewgts: Some(vec![0.0f32]),       // self loop weight for Lap
            ..VtxData::default()
        })
        .collect();
    let _ = &degrees; // the reserved stride is the push count's ceiling

    // add all edges from stack
    while let Some(pair) = edges_stack.pop() {
        add_edge(&mut new_graph, pair.left, pair.right);
    }
    new_graph
}

/// closest.c:302-311 — `closest_pairs2graph`.
pub fn closest_pairs2graph(
    place: &[f64],
    n: usize,
    num_pairs: i32,
    rng: &mut GlibcRand,
) -> Vec<VtxData> {
    // build a graph with with edges between the 'num_pairs' closest pairs in
    // the 1-D space: 'place'
    let mut pairs_stack: Vec<Pair> = Vec::new();
    find_closest_pairs(place, n, num_pairs, &mut pairs_stack, rng);
    construct_graph(n, &mut pairs_stack)
}
