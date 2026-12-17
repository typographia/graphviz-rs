//! `lib/neatogen/closest.c` — the 1-D closest-pairs graph builder feeding
use crate::common::glibc_qsort;
use crate::common::rng::GlibcRand;
use crate::layout::neato::state::VtxData;
#[derive(Clone, Copy, Default, Debug)]
struct Pair {
    left: usize,
    right: usize,
    dist: f64,
}
struct PairHeap {
    data: Vec<Pair>,
    heap_size: usize,
    max_size: usize,
}
fn inside_heap(h: &PairHeap, i: usize) -> bool {
    i < h.heap_size
}
fn greater_priority(h: &PairHeap, i: usize, j: usize, rng: &mut GlibcRand) -> bool {
    let (a, b) = (h.data[i].dist, h.data[j].dist);
    a < b || (a == b && (rng.rand() % 2) != 0)
}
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
fn insert(h: &mut PairHeap, edge: Pair, rng: &mut GlibcRand) {
    let mut i = h.heap_size;
    if h.heap_size == h.max_size {
        let new_size = h.max_size * 2;
        h.data.resize(new_size, Pair::default());
        h.max_size = new_size;
    }
    h.heap_size += 1;
    h.data[i] = edge;
    while i > 0 && greater_priority(h, i, i / 2, rng) {
        h.data.swap(i, i / 2);
        i /= 2;
    }
}
fn cmp(x: usize, y: usize, place: &[f64]) -> i32 {
    if place[x] < place[y] {
        -1
    } else if place[x] > place[y] {
        1
    } else {
        0
    }
}
fn find_closest_pairs(
    place: &[f64],
    n: usize,
    num_pairs: i32,
    pairs_stack: &mut Vec<Pair>,
    rng: &mut GlibcRand,
) {
    let mut heap = PairHeap {
        data: Vec::new(),
        heap_size: 0,
        max_size: 0,
    };
    let mut left = vec![0usize; n];
    let mut right = vec![0usize; n];
    let mut ordering: Vec<usize> = (0..n).collect_vec();
    glibc_qsort::glibc_qsort(&mut ordering, |&x: &usize, &y: &usize| cmp(x, y, place));
    let mut inv_ordering = vec![0usize; n];
    for i in 0..n {
        inv_ordering[ordering[i]] = i;
    }
    init_heap(&mut heap, place, &ordering, n, rng);
    for i in 1..n {
        left[ordering[i]] = ordering[i - 1];
    }
    for i in 0..n.saturating_sub(1) {
        right[ordering[i]] = ordering[i + 1];
    }
    for _ in 0..num_pairs {
        let Some(pair) = extract_max(&mut heap, rng) else {
            break;
        };
        pairs_stack.push(pair);
        let left_index = inv_ordering[pair.left];
        let right_index = inv_ordering[pair.right];
        if left_index > 0 {
            let neighbor = ordering[left_index - 1];
            if inv_ordering[right[neighbor]] < right_index {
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
fn add_edge(graph: &mut [VtxData], u: usize, v: usize) {
    for i in 0..graph[u].edges.len() {
        if graph[u].edges[i] == v as i32 {
            return;
        }
    }
    graph[u].edges.push(v as i32);
    graph[v].edges.push(u as i32);
    graph[u]
        .ewgts
        .as_mut()
        .expect("u row carries ewgts")
        .push(1.0);
    graph[v]
        .ewgts
        .as_mut()
        .expect("v row carries ewgts")
        .push(1.0);
    graph[u].ewgts.as_mut().expect("u row carries ewgts")[0] -= 1.0;
    graph[v].ewgts.as_mut().expect("v row carries ewgts")[0] -= 1.0;
}
fn construct_graph(n: usize, edges_stack: &mut Vec<Pair>) -> Vec<VtxData> {
    let mut degrees = vec![1usize; n];
    for pair in edges_stack.iter() {
        degrees[pair.left] += 1;
        degrees[pair.right] += 1;
    }
    let mut new_graph: Vec<VtxData> = (0..n).map_collect(|i| VtxData {
        edges: vec![i as i32],
        ewgts: Some(vec![0.0f32]),
        ..VtxData::default()
    });
    let _ = &degrees;
    while let Some(pair) = edges_stack.pop() {
        add_edge(&mut new_graph, pair.left, pair.right);
    }
    new_graph
}
pub fn closest_pairs2graph(
    place: &[f64],
    n: usize,
    num_pairs: i32,
    rng: &mut GlibcRand,
) -> Vec<VtxData> {
    let mut pairs_stack: Vec<Pair> = Vec::new();
    find_closest_pairs(place, n, num_pairs, &mut pairs_stack, rng);
    construct_graph(n, &mut pairs_stack)
}
use crate::common::iter::IteratorExt as _;
