//! Rank assignment: longest-path, feasible tight tree and network simplex.
use super::graph::{DagGraph, EdgeLabel, EdgeRef, NodeLabel};
use super::pipeline::simplify_graph;
use std::collections::HashSet;

pub(crate) fn rank_graph(graph: &mut DagGraph) {
    let ranker = graph.graph.ranker.clone();
    match ranker.as_deref() {
        Some("tight-tree") => {
            longest_path(graph);
            let _tree = feasible_tree(graph);
        }
        Some("longest-path") => {
            longest_path(graph);
        }
        Some("none") => {}
        Some("network-simplex") | None => network_simplex(graph),
        Some(_) => network_simplex(graph),
    }
}

pub(crate) fn longest_path(graph: &mut DagGraph) {
    let mut visited: HashSet<String> = HashSet::new();
    fn dfs(graph: &mut DagGraph, v: &str, visited: &mut HashSet<String>) -> f64 {
        if visited.contains(v) {
            return graph.node(v).rank.unwrap_or(0.0);
        }
        visited.insert(v.to_string());
        let out = graph.out_edges(v);
        let mut rank = f64::INFINITY;
        if !out.is_empty() {
            for e in out {
                let w_rank = dfs(graph, &e.w, visited);
                let minlen = graph.edge(&e).and_then(|l| l.minlen).unwrap_or(0.0);
                let candidate = w_rank - minlen;
                if candidate < rank {
                    rank = candidate;
                }
            }
        }
        if rank == f64::INFINITY {
            rank = 0.0;
        }
        graph.node_mut(v).rank = Some(rank);
        rank
    }
    for v in graph.sources() {
        dfs(graph, &v, &mut visited);
    }
}

pub(crate) fn slack(graph: &DagGraph, edge: &EdgeRef) -> f64 {
    let w_rank = graph.node(&edge.w).rank.unwrap_or(0.0);
    let v_rank = graph.node(&edge.v).rank.unwrap_or(0.0);
    let minlen = graph.edge(edge).and_then(|l| l.minlen).unwrap_or(0.0);
    w_rank - v_rank - minlen
}

pub(crate) fn feasible_tree(graph: &mut DagGraph) -> DagGraph {
    let mut tree = DagGraph::new(false, false, false);
    let nodes = graph.nodes();
    assert!(!nodes.is_empty(), "Graph must have at least one node");
    let start = nodes[0].clone();
    let size = graph.node_count();
    tree.set_node(&start, NodeLabel::default());
    while tight_tree(&mut tree, graph) < size {
        let Some(edge) = find_min_slack_edge(&tree, graph) else {
            break;
        };
        let delta = if tree.has_node(&edge.v) {
            slack(graph, &edge)
        } else {
            -slack(graph, &edge)
        };
        shift_ranks(&tree, graph, delta);
    }
    tree
}

fn tight_tree(tree: &mut DagGraph, graph: &DagGraph) -> usize {
    fn dfs(tree: &mut DagGraph, graph: &DagGraph, v: &str) {
        for e in graph.node_edges(v) {
            let w = if v == e.v { e.w.clone() } else { e.v.clone() };
            if !tree.has_node(&w) && slack(graph, &e) == 0.0 {
                tree.set_node(&w, NodeLabel::default());
                tree.set_edge(v, &w, EdgeLabel::default(), None);
                dfs(tree, graph, &w);
            }
        }
    }
    for v in tree.nodes() {
        dfs(tree, graph, &v);
    }
    tree.node_count()
}

fn find_min_slack_edge(tree: &DagGraph, graph: &DagGraph) -> Option<EdgeRef> {
    let mut best_slack = f64::INFINITY;
    let mut best: Option<EdgeRef> = None;
    for edge in graph.edges() {
        let edge_slack = if tree.has_node(&edge.v) != tree.has_node(&edge.w) {
            slack(graph, &edge)
        } else {
            f64::INFINITY
        };
        if edge_slack < best_slack {
            best_slack = edge_slack;
            best = Some(edge);
        }
    }
    best
}

fn shift_ranks(tree: &DagGraph, graph: &mut DagGraph, delta: f64) {
    for v in tree.nodes() {
        let node = graph.node_mut(&v);
        node.rank = Some(node.rank.unwrap_or(0.0) + delta);
    }
}

pub(crate) fn network_simplex(graph: &mut DagGraph) {
    let mut g = simplify_graph(graph);
    longest_path(&mut g);
    let mut t = feasible_tree(&mut g);
    init_low_lim_values(&mut t, None);
    init_cut_values(&mut t, &g);
    let mut guard = 0usize;
    while let Some(e) = leave_edge(&t) {
        let f = enter_edge(&t, &g, &e);
        exchange_edges(&mut t, &mut g, &e, &f);
        guard += 1;
        if guard > 1_000_000 {
            break;
        }
    }
    for v in graph.nodes() {
        let rank = g.node(&v).rank;
        graph.node_mut(&v).rank = rank;
    }
}

fn init_cut_values(tree: &mut DagGraph, graph: &DagGraph) {
    let mut visited = postorder_tree(tree, &tree.nodes());
    if !visited.is_empty() {
        visited.pop();
    }
    for v in visited {
        assign_cut_value(tree, graph, &v);
    }
}

fn assign_cut_value(tree: &mut DagGraph, graph: &DagGraph, child: &str) {
    let parent = tree
        .node(child)
        .tree_parent
        .clone()
        .expect("dagre: tree node parent");
    let cut = calc_cut_value(tree, graph, child, &parent);
    let edge = EdgeRef {
        v: child.to_string(),
        w: parent,
        name: None,
    };
    if let Some(label) = tree.edge_mut(&edge) {
        label.cutvalue = Some(cut);
    }
}

fn calc_cut_value(tree: &DagGraph, graph: &DagGraph, child: &str, parent: &str) -> f64 {
    let mut child_is_tail = true;
    let graph_edge = match graph.edge_by(child, parent) {
        Some(label) => label.clone(),
        None => {
            child_is_tail = false;
            graph.edge_by(parent, child).cloned().unwrap_or_default()
        }
    };
    let mut cut_value = graph_edge.weight.unwrap_or(0.0);
    for edge in graph.node_edges(child) {
        let is_out_edge = edge.v == child;
        let other = if is_out_edge {
            edge.w.clone()
        } else {
            edge.v.clone()
        };
        if other != parent {
            let points_to_head = is_out_edge == child_is_tail;
            let other_weight = graph.edge(&edge).and_then(|l| l.weight).unwrap_or(0.0);
            cut_value += if points_to_head {
                other_weight
            } else {
                -other_weight
            };
            if tree.has_edge_simple(child, &other) {
                let other_cut_value = tree
                    .edge_by(child, &other)
                    .and_then(|l| l.cutvalue)
                    .unwrap_or(0.0);
                cut_value += if points_to_head {
                    -other_cut_value
                } else {
                    other_cut_value
                };
            }
        }
    }
    cut_value
}

fn init_low_lim_values(tree: &mut DagGraph, root: Option<&str>) {
    let root_name = match root {
        Some(r) => r.to_string(),
        None => tree.nodes().first().cloned().unwrap_or_default(),
    };
    let mut visited: HashSet<String> = HashSet::new();
    let mut next_lim: i32 = 1;
    fn dfs(
        tree: &mut DagGraph,
        visited: &mut HashSet<String>,
        next_lim: &mut i32,
        v: &str,
        parent: Option<&str>,
    ) {
        let low = *next_lim;
        visited.insert(v.to_string());
        let neighbors = tree.neighbors(v);
        for w in neighbors {
            if !visited.contains(&w) {
                dfs(tree, visited, next_lim, &w, Some(v));
            }
        }
        let lim = *next_lim;
        *next_lim += 1;
        let node = tree.node_mut(v);
        node.low = Some(low);
        node.lim = Some(lim);
        node.tree_parent = parent.map(|p| p.to_string());
    }
    if !root_name.is_empty() {
        dfs(tree, &mut visited, &mut next_lim, &root_name, None);
    }
}

fn leave_edge(tree: &DagGraph) -> Option<EdgeRef> {
    for e in tree.edges() {
        if tree.edge(&e).and_then(|l| l.cutvalue).unwrap_or(0.0) < 0.0 {
            return Some(e);
        }
    }
    None
}

fn is_descendant(v_label: &NodeLabel, root_label: &NodeLabel) -> bool {
    let low = root_label.low.unwrap_or(0);
    let lim = root_label.lim.unwrap_or(0);
    let v_lim = v_label.lim.unwrap_or(0);
    low <= v_lim && v_lim <= lim
}

fn enter_edge(tree: &DagGraph, graph: &DagGraph, edge: &EdgeRef) -> EdgeRef {
    let mut v = edge.v.clone();
    let mut w = edge.w.clone();
    if !graph.has_edge_simple(&v, &w) {
        std::mem::swap(&mut v, &mut w);
    }
    let v_label = tree.node(&v);
    let w_label = tree.node(&w);
    let flip = v_label.lim.unwrap_or(0) > w_label.lim.unwrap_or(0);
    let tail_label = if flip {
        w_label.clone()
    } else {
        v_label.clone()
    };
    let mut candidates: Vec<EdgeRef> = Vec::new();
    for edge in graph.edges() {
        let v_desc = is_descendant(tree.node(&edge.v), &tail_label);
        let w_desc = is_descendant(tree.node(&edge.w), &tail_label);
        if flip == v_desc && flip != w_desc {
            candidates.push(edge);
        }
    }
    let mut acc: Option<EdgeRef> = None;
    let mut acc_slack = f64::INFINITY;
    for edge in candidates {
        let s = slack(graph, &edge);
        if acc.is_none() || s < acc_slack {
            acc_slack = s;
            acc = Some(edge);
        }
    }
    acc.expect("dagre: no entering edge")
}

fn exchange_edges(tree: &mut DagGraph, graph: &mut DagGraph, e: &EdgeRef, f: &EdgeRef) {
    tree.remove_edge_simple(&e.v, &e.w);
    tree.set_edge(&f.v, &f.w, EdgeLabel::default(), None);
    init_low_lim_values(tree, None);
    init_cut_values(tree, graph);
    update_ranks(tree, graph);
}

fn update_ranks(tree: &DagGraph, graph: &mut DagGraph) {
    let Some(root) = tree
        .nodes()
        .into_iter()
        .find(|v| tree.node(v).tree_parent.is_none())
    else {
        return;
    };
    let mut vs = preorder_tree(tree, &[root]);
    if !vs.is_empty() {
        vs.remove(0);
    }
    for v in vs {
        let parent = tree
            .node(&v)
            .tree_parent
            .clone()
            .expect("dagre: tree parent");
        let mut edge = graph.edge_by(&v, &parent).cloned();
        let mut flipped = false;
        if edge.is_none() {
            edge = graph.edge_by(&parent, &v).cloned();
            flipped = true;
        }
        let minlen = edge.and_then(|e| e.minlen).unwrap_or(0.0);
        let parent_rank = graph.node(&parent).rank.unwrap_or(0.0);
        let rank = parent_rank + if flipped { minlen } else { -minlen };
        graph.node_mut(&v).rank = Some(rank);
    }
}

fn preorder_tree(tree: &DagGraph, roots: &[String]) -> Vec<String> {
    fn dfs(graph: &DagGraph, v: &str, visited: &mut HashSet<String>, out: &mut Vec<String>) {
        if visited.contains(v) {
            return;
        }
        visited.insert(v.to_string());
        out.push(v.to_string());
        for w in graph.neighbors(v) {
            dfs(graph, &w, visited, out);
        }
    }
    let mut visited = HashSet::new();
    let mut out = Vec::new();
    for r in roots {
        dfs(tree, r, &mut visited, &mut out);
    }
    out
}

fn postorder_tree(tree: &DagGraph, roots: &[String]) -> Vec<String> {
    fn dfs(graph: &DagGraph, v: &str, visited: &mut HashSet<String>, out: &mut Vec<String>) {
        if visited.contains(v) {
            return;
        }
        visited.insert(v.to_string());
        for w in graph.neighbors(v) {
            dfs(graph, &w, visited, out);
        }
        out.push(v.to_string());
    }
    let mut visited = HashSet::new();
    let mut out = Vec::new();
    for r in roots {
        dfs(tree, r, &mut visited, &mut out);
    }
    out
}
