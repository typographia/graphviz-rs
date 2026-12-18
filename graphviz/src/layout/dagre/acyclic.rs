//! Directed acyclic stage: greedy Eades-Lin-Smyth FAS and DFS FAS.
use super::graph::*;
use super::pipeline::RunState;
use std::collections::{HashMap, HashSet};

pub(crate) fn run_acyclic(graph: &mut DagGraph, state: &mut RunState) {
    let greedy = graph.graph.acyclicer.as_deref() == Some("greedy");
    let fas = if greedy {
        greedy_fas(graph)
    } else {
        dfs_fas(graph)
    };
    for e in fas {
        let Some(label) = graph.edge(&e).cloned() else {
            continue;
        };
        graph.remove_edge(&e);
        let mut label = label;
        label.forward_name = e.name.clone();
        label.reversed = true;
        let rev_name = state.unique_id("rev");
        graph.set_edge(&e.w, &e.v, label, Some(&rev_name));
    }
}

pub(crate) fn undo_acyclic(graph: &mut DagGraph) {
    for e in graph.edges() {
        let Some(label) = graph.edge(&e).cloned() else {
            continue;
        };
        if !label.reversed {
            continue;
        }
        graph.remove_edge(&e);
        let mut label = label;
        let forward_name = label.forward_name.take();
        label.reversed = false;
        graph.set_edge(&e.w, &e.v, label, forward_name.as_deref());
    }
}

fn dfs_fas(graph: &DagGraph) -> Vec<EdgeRef> {
    let mut fas = Vec::new();
    let mut stack: HashSet<String> = HashSet::new();
    let mut visited: HashSet<String> = HashSet::new();
    fn dfs(
        graph: &DagGraph,
        v: &str,
        visited: &mut HashSet<String>,
        stack: &mut HashSet<String>,
        fas: &mut Vec<EdgeRef>,
    ) {
        if visited.contains(v) {
            return;
        }
        visited.insert(v.to_string());
        stack.insert(v.to_string());
        for e in graph.out_edges(v) {
            if stack.contains(&e.w) {
                fas.push(e);
            } else {
                dfs(graph, &e.w, visited, stack, fas);
            }
        }
        stack.remove(v);
    }
    for v in graph.sources() {
        dfs(graph, &v, &mut visited, &mut stack, &mut fas);
    }
    for v in graph.nodes() {
        dfs(graph, &v, &mut visited, &mut stack, &mut fas);
    }
    fas
}

struct BucketList {
    head: Option<usize>,
    tail: Option<usize>,
}

impl BucketList {
    fn new() -> Self {
        BucketList {
            head: None,
            tail: None,
        }
    }
}

struct FasEntry {
    name: String,
    in_w: f64,
    out_w: f64,
    prev: Option<usize>,
    next: Option<usize>,
    bucket: Option<usize>,
    alive: bool,
}

struct FasState {
    entries: Vec<FasEntry>,
    buckets: Vec<BucketList>,
    zero_idx: f64,
    adj_out: Vec<Vec<(usize, f64)>>, // target entry index, weight
    adj_in: Vec<Vec<(usize, f64)>>,  // source entry index, weight
    node_count: usize,
}

impl FasState {
    fn unlink(&mut self, id: usize) {
        let (prev, next, bucket) = {
            let e = &mut self.entries[id];
            let b = e.bucket.take();
            (e.prev.take(), e.next.take(), b)
        };
        let Some(b) = bucket else { return };
        if let Some(p) = prev {
            self.entries[p].next = next;
        } else {
            self.buckets[b].head = next;
        }
        if let Some(n) = next {
            self.entries[n].prev = prev;
        } else {
            self.buckets[b].tail = prev;
        }
    }

    fn enqueue(&mut self, bucket: usize, id: usize) {
        if self.entries[id].bucket.is_some() {
            self.unlink(id);
        }
        let old_tail = self.buckets[bucket].tail;
        self.entries[id].prev = old_tail;
        self.entries[id].next = None;
        self.entries[id].bucket = Some(bucket);
        if let Some(t) = old_tail {
            self.entries[t].next = Some(id);
        } else {
            self.buckets[bucket].head = Some(id);
        }
        self.buckets[bucket].tail = Some(id);
    }

    fn dequeue(&mut self, bucket: usize) -> Option<usize> {
        let id = self.buckets[bucket].head?;
        self.unlink(id);
        Some(id)
    }

    fn assign_bucket(&mut self, id: usize) {
        let (in_w, out_w) = {
            let e = &self.entries[id];
            (e.in_w, e.out_w)
        };
        if out_w == 0.0 {
            self.enqueue(0, id);
        } else if in_w == 0.0 {
            let last = self.buckets.len() - 1;
            self.enqueue(last, id);
        } else {
            let idx = out_w - in_w + self.zero_idx;
            if idx >= 0.0 && idx.fract() == 0.0 && (idx as usize) < self.buckets.len() {
                self.enqueue(idx as usize, id);
            }
        }
    }
}

fn greedy_fas(graph: &DagGraph) -> Vec<EdgeRef> {
    if graph.node_count() <= 1 {
        return Vec::new();
    }
    let nodes = graph.nodes();
    let mut node_idx: HashMap<String, usize> = HashMap::new();
    let mut entries: Vec<FasEntry> = Vec::with_capacity(nodes.len());
    for (i, v) in nodes.iter().enumerate() {
        node_idx.insert(v.clone(), i);
        entries.push(FasEntry {
            name: v.clone(),
            in_w: 0.0,
            out_w: 0.0,
            prev: None,
            next: None,
            bucket: None,
            alive: true,
        });
    }
    let n = nodes.len();
    let mut adj_out: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n];
    let mut adj_in: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n];
    let mut edge_map: HashMap<(usize, usize), f64> = HashMap::new();
    let mut max_in = 0.0_f64;
    let mut max_out = 0.0_f64;
    for e in graph.edges() {
        let weight = graph.edge(&e).and_then(|l| l.weight).unwrap_or(0.0);
        let vi = *node_idx.get(&e.v).expect("dagre: fas source");
        let wi = *node_idx.get(&e.w).expect("dagre: fas target");
        let total = edge_map.get(&(vi, wi)).copied().unwrap_or(0.0) + weight;
        if edge_map.insert((vi, wi), total).is_none() {
            adj_out[vi].push((wi, 0.0));
            adj_in[wi].push((vi, 0.0));
        }
        entries[vi].out_w += weight;
        entries[wi].in_w += weight;
        max_out = max_out.max(entries[vi].out_w);
        max_in = max_in.max(entries[wi].in_w);
    }
    for ((vi, wi), total) in edge_map {
        for slot in adj_out[vi].iter_mut() {
            if slot.0 == wi {
                slot.1 = total;
            }
        }
        for slot in adj_in[wi].iter_mut() {
            if slot.0 == vi {
                slot.1 = total;
            }
        }
    }
    let bucket_len = (max_out + max_in + 3.0).ceil() as usize;
    let zero_idx = max_in + 1.0;
    let mut state = FasState {
        entries,
        buckets: (0..bucket_len).map(|_| BucketList::new()).collect(),
        zero_idx,
        adj_out,
        adj_in,
        node_count: n,
    };
    for id in 0..n {
        state.assign_bucket(id);
    }
    let mut results: Vec<(String, String)> = Vec::new();
    while state.node_count > 0 {
        while let Some(id) = state.dequeue(0) {
            remove_fas_node(&mut state, id, false, &mut results);
        }
        if state.buckets.is_empty() {
            break;
        }
        let last = state.buckets.len() - 1;
        while let Some(id) = state.dequeue(last) {
            remove_fas_node(&mut state, id, false, &mut results);
        }
        if state.node_count > 0 {
            let mut picked: Option<usize> = None;
            if state.buckets.len() > 2 {
                for i in (1..state.buckets.len() - 1).rev() {
                    if let Some(id) = state.dequeue(i) {
                        picked = Some(id);
                        break;
                    }
                }
            }
            if let Some(id) = picked {
                remove_fas_node(&mut state, id, true, &mut results);
            } else {
                break;
            }
        }
    }
    // Expand multi-edges: every original edge matching the aggregated pairs.
    let mut out = Vec::new();
    let all_edges = graph.edges();
    for (v, w) in results {
        for e in &all_edges {
            if e.v == v && e.w == w {
                out.push(e.clone());
            }
        }
    }
    out
}

fn remove_fas_node(
    state: &mut FasState,
    id: usize,
    collect_predecessors: bool,
    results: &mut Vec<(String, String)>,
) {
    if !state.entries[id].alive {
        return;
    }
    let v_name = state.entries[id].name.clone();
    let in_list = state.adj_in[id].clone();
    for (src, weight) in in_list {
        if !state.entries[src].alive {
            continue;
        }
        if collect_predecessors {
            results.push((state.entries[src].name.clone(), v_name.clone()));
        }
        state.entries[src].out_w -= weight;
        state.assign_bucket(src);
    }
    let out_list = state.adj_out[id].clone();
    for (dst, weight) in out_list {
        if !state.entries[dst].alive {
            continue;
        }
        state.entries[dst].in_w -= weight;
        state.assign_bucket(dst);
    }
    state.unlink(id);
    state.entries[id].alive = false;
    state.node_count -= 1;
}
