//! Nesting graph (compound clusters), coordinate transforms.
use super::graph::*;
use super::pipeline::{RunState, add_border_node, add_dummy_node};
use std::collections::HashMap;

pub(crate) fn nesting_graph_run(graph: &mut DagGraph, state: &mut RunState) {
    let root = add_dummy_node(graph, state, DummyKind::Root, NodeLabel::default(), "_root");
    let depths = tree_depths(graph);
    let mut max_depth = f64::NEG_INFINITY;
    for d in depths.values() {
        if *d > max_depth {
            max_depth = *d;
        }
    }
    let height = max_depth - 1.0;
    let node_sep = 2.0 * height + 1.0;
    graph.graph.nesting_root = Some(root.clone());
    for e in graph.edges() {
        if let Some(label) = graph.edge_mut(&e) {
            label.minlen = Some(label.minlen.unwrap_or(0.0) * node_sep);
        }
    }
    let weight = sum_weights(graph) + 1.0;
    for child in graph.root_children() {
        nesting_dfs(
            graph, state, &root, node_sep, weight, height, &depths, &child,
        );
    }
    graph.graph.node_rank_factor = Some(node_sep);
}

fn tree_depths(graph: &DagGraph) -> HashMap<String, f64> {
    let mut depths = HashMap::new();
    fn dfs(graph: &DagGraph, v: &str, depth: f64, depths: &mut HashMap<String, f64>) {
        let children = graph.children(v);
        if !children.is_empty() {
            for child in children {
                dfs(graph, &child, depth + 1.0, depths);
            }
        }
        depths.insert(v.to_string(), depth);
    }
    for v in graph.root_children() {
        dfs(graph, &v, 1.0, &mut depths);
    }
    depths
}

fn sum_weights(graph: &DagGraph) -> f64 {
    let mut sum = 0.0;
    for e in graph.edges() {
        sum += graph.edge(&e).and_then(|l| l.weight).unwrap_or(0.0);
    }
    sum
}

fn nesting_dfs(
    graph: &mut DagGraph,
    state: &mut RunState,
    root: &str,
    node_sep: f64,
    weight: f64,
    height: f64,
    depths: &HashMap<String, f64>,
    v: &str,
) {
    let children = graph.children(v);
    if children.is_empty() {
        if v != root {
            graph.set_edge(
                root,
                v,
                EdgeLabel {
                    weight: Some(0.0),
                    minlen: Some(node_sep),
                    ..EdgeLabel::default()
                },
                None,
            );
        }
        return;
    }
    let top = add_border_node(graph, state, "_bt");
    let bottom = add_border_node(graph, state, "_bb");
    graph.set_parent(&top, Some(v));
    graph.node_mut(v).border_top = Some(top.clone());
    graph.set_parent(&bottom, Some(v));
    graph.node_mut(v).border_bottom = Some(bottom.clone());
    for child in children {
        nesting_dfs(graph, state, root, node_sep, weight, height, depths, &child);
        let child_node = graph.node(&child).clone();
        let child_top = child_node
            .border_top
            .clone()
            .unwrap_or_else(|| child.clone());
        let child_bottom = child_node
            .border_bottom
            .clone()
            .unwrap_or_else(|| child.clone());
        let this_weight = if child_node.border_top.is_some() {
            weight
        } else {
            2.0 * weight
        };
        let minlen = if child_top != child_bottom {
            1.0
        } else {
            height - depths.get(v).copied().unwrap_or(0.0) + 1.0
        };
        graph.set_edge(
            &top,
            &child_top,
            EdgeLabel {
                weight: Some(this_weight),
                minlen: Some(minlen),
                nesting_edge: true,
                ..EdgeLabel::default()
            },
            None,
        );
        graph.set_edge(
            &child_bottom,
            &bottom,
            EdgeLabel {
                weight: Some(this_weight),
                minlen: Some(minlen),
                nesting_edge: true,
                ..EdgeLabel::default()
            },
            None,
        );
    }
    if graph.parent(v).is_none() {
        graph.set_edge(
            root,
            &top,
            EdgeLabel {
                weight: Some(0.0),
                minlen: Some(height + depths.get(v).copied().unwrap_or(0.0)),
                ..EdgeLabel::default()
            },
            None,
        );
    }
}

pub(crate) fn nesting_graph_cleanup(graph: &mut DagGraph) {
    if let Some(root) = graph.graph.nesting_root.take() {
        graph.remove_node(&root);
    }
    for e in graph.edges() {
        if graph.edge(&e).map(|l| l.nesting_edge).unwrap_or(false) {
            graph.remove_edge(&e);
        }
    }
}

pub(crate) fn coordinate_system_adjust(graph: &mut DagGraph) {
    let rankdir = graph
        .graph
        .rankdir
        .as_deref()
        .unwrap_or("TB")
        .to_lowercase();
    if rankdir == "lr" || rankdir == "rl" {
        swap_width_height(graph);
    }
}

pub(crate) fn coordinate_system_undo(graph: &mut DagGraph) {
    let rankdir = graph
        .graph
        .rankdir
        .as_deref()
        .unwrap_or("TB")
        .to_lowercase();
    if rankdir == "bt" || rankdir == "rl" {
        reverse_y(graph);
    }
    if rankdir == "lr" || rankdir == "rl" {
        swap_xy(graph);
        swap_width_height(graph);
    }
}

fn swap_width_height(graph: &mut DagGraph) {
    for v in graph.nodes() {
        let node = graph.node_mut(&v);
        std::mem::swap(&mut node.width, &mut node.height);
    }
    for e in graph.edges() {
        if let Some(label) = graph.edge_mut(&e) {
            std::mem::swap(&mut label.width, &mut label.height);
        }
    }
}

fn reverse_y(graph: &mut DagGraph) {
    for v in graph.nodes() {
        let node = graph.node_mut(&v);
        if let Some(y) = node.y.as_mut() {
            *y = -*y;
        }
    }
    for e in graph.edges() {
        if let Some(label) = graph.edge_mut(&e) {
            if let Some(points) = label.points.as_mut() {
                for p in points.iter_mut() {
                    p.1 = -p.1;
                }
            }
            if let Some(y) = label.y.as_mut() {
                *y = -*y;
            }
        }
    }
}

fn swap_xy(graph: &mut DagGraph) {
    for v in graph.nodes() {
        let node = graph.node_mut(&v);
        std::mem::swap(&mut node.x, &mut node.y);
    }
    for e in graph.edges() {
        if let Some(label) = graph.edge_mut(&e) {
            if let Some(points) = label.points.as_mut() {
                for p in points.iter_mut() {
                    std::mem::swap(&mut p.0, &mut p.1);
                }
            }
            std::mem::swap(&mut label.x, &mut label.y);
        }
    }
}
