//! Polar tidy tree layout: depth rings with non-overlapping angular wedges.
//!
//! The input of the active component must be a tree (connected, no cycle,
//! no self-loop, `n - 1` edges); forests are split into components by the
//! neato scaffold and packed.  Root selection mirrors the tidy tree engine:
//! an explicit `root` node name wins, otherwise a digraph's unique source is
//! used, else the first node.
//!
//! Every subtree owns an angular wedge proportional to its number of leaves;
//! a node sits at its wedge centre and its depth determines the ring radius.
//! Ring radii grow by the largest node radius on adjacent rings plus
//! `ring_gap`, and each ring is widened until the chord between adjacent
//! nodes clears their half-diagonal radii plus `node_gap`.  This polar
//! Reingold-Tilford-style allocation keeps subtrees in disjoint wedges and
//! node boxes non-overlapping, deterministically and without RNG.
use crate::cgraph::model::{AttrCat, Graph, GraphKind};
use crate::common::shape;
use crate::common::shape::text;
use crate::layout::LayoutFailure;
use crate::layout::neato::state::{self, Scope};
use std::collections::HashMap;

const PT: f64 = shape::POINTS_PER_INCH;

fn fail(reason: &str) -> LayoutFailure {
    LayoutFailure::Aborted {
        message: format!("radial tree layout requires a tree input: {reason}").into(),
        anchor: "layout/radial-tree",
    }
}

struct RadialTree {
    children: Vec<Vec<usize>>,
    depth: Vec<usize>,
    root: usize,
}

fn build_tree(g: &Graph, nlist: &[usize]) -> Result<RadialTree, LayoutFailure> {
    let n = nlist.len();
    let mut index: HashMap<usize, usize> = HashMap::with_capacity(n);
    for (i, &id) in nlist.iter().enumerate() {
        index.insert(id, i);
    }
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut indeg = vec![0usize; n];
    let mut edge_count = 0usize;
    for e in &g.edges {
        if let (Some(&a), Some(&b)) = (index.get(&e.tail), index.get(&e.head)) {
            if a == b {
                return Err(fail("self loop"));
            }
            adj[a].push(b);
            adj[b].push(a);
            indeg[b] += 1;
            edge_count += 1;
        }
    }
    for list in adj.iter_mut() {
        list.sort_unstable();
        list.dedup();
    }
    let natural_root = if g.kind() == GraphKind::Digraph {
        let roots: Vec<usize> = (0..n).filter(|&i| indeg[i] == 0).collect();
        match roots.as_slice() {
            [only] => *only,
            [] => return Err(fail("no root (every node has an incoming edge)")),
            _ => roots[0],
        }
    } else {
        0
    };
    let root = match g.attr(&[], AttrCat::Graph, "root") {
        Some(name) if !name.is_empty() => {
            if let Some(id) = nlist.iter().copied().find(|&id| g.node_name(id) == name) {
                index[&id]
            } else if g.iter_nodes().any(|(id, _)| g.node_name(id) == name) {
                // The named root belongs to another component of a forest:
                // fall back to this component's natural root.
                natural_root
            } else {
                return Err(fail("root is not in the graph"));
            }
        }
        _ => natural_root,
    };
    let mut parent: Vec<Option<usize>> = vec![None; n];
    let mut depth = vec![usize::MAX; n];
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut order = Vec::with_capacity(n);
    order.push(root);
    depth[root] = 0;
    let mut head = 0usize;
    while head < order.len() {
        let v = order[head];
        head += 1;
        for &w in &adj[v] {
            if Some(w) == parent[v] {
                continue;
            }
            if depth[w] != usize::MAX {
                return Err(fail("graph contains a cycle"));
            }
            parent[w] = Some(v);
            depth[w] = depth[v] + 1;
            children[v].push(w);
            order.push(w);
        }
    }
    if order.len() != n {
        return Err(fail(&format!(
            "{} nodes are not reachable from the root",
            n - order.len()
        )));
    }
    if edge_count != n - 1 {
        return Err(fail(&format!(
            "expected {} edges, found {edge_count}",
            n - 1
        )));
    }
    Ok(RadialTree {
        children,
        depth,
        root,
    })
}

fn subtree_leaf_weight(tree: &RadialTree, node: usize, weight: &mut [f64]) -> f64 {
    if tree.children[node].is_empty() {
        weight[node] = 1.0;
    } else {
        let mut sum = 0.0;
        for &c in &tree.children[node] {
            sum += subtree_leaf_weight(tree, c, weight);
        }
        weight[node] = sum.max(1.0);
    }
    weight[node]
}

fn assign_angles(
    tree: &RadialTree,
    node: usize,
    start: f64,
    width: f64,
    weight: &[f64],
    angle: &mut [f64],
) {
    angle[node] = start + width * 0.5;
    if tree.children[node].is_empty() {
        return;
    }
    let total: f64 = tree.children[node].iter().map(|&c| weight[c]).sum();
    let total = if total > 0.0 { total } else { 1.0 };
    let mut cursor = start;
    for &c in &tree.children[node] {
        let w = width * weight[c] / total;
        assign_angles(tree, c, cursor, w, weight, angle);
        cursor += w;
    }
}

pub(crate) fn radial_tree_solve(
    g: &Graph,
    _scope: &Scope,
    nlist: &[usize],
    pos_by_id: &mut [Vec<f64>],
) -> Result<(), LayoutFailure> {
    let n = nlist.len();
    if n == 0 {
        return Ok(());
    }
    if n == 1 {
        pos_by_id[0][0] = 0.0;
        pos_by_id[0][1] = 0.0;
        return Ok(());
    }
    let tree = build_tree(g, nlist)?;
    let ring_gap = state::late_double_graph(g, "ring_gap", 60.0, 0.0) / PT;
    let node_gap = state::late_double_graph(g, "node_gap", 20.0, 0.0) / PT;
    let start_angle =
        state::late_double_graph(g, "start_angle", 0.0, -f64::MAX) * std::f64::consts::PI / 180.0;

    let mut half_diag: Vec<f64> = vec![0.0; n];
    for (i, &id) in nlist.iter().enumerate() {
        let w = text::late_double_node(
            g,
            id,
            "width",
            shape::DEFAULT_NODE_WIDTH,
            shape::MIN_NODE_WIDTH,
        );
        let h = text::late_double_node(
            g,
            id,
            "height",
            shape::DEFAULT_NODE_HEIGHT,
            shape::MIN_NODE_HEIGHT,
        );
        half_diag[i] = (w * w + h * h).sqrt() * 0.5;
    }
    let max_depth = tree.depth.iter().copied().max().unwrap_or(0);
    let mut weight: Vec<f64> = vec![0.0; n];
    let mut angle: Vec<f64> = vec![0.0; n];
    subtree_leaf_weight(&tree, tree.root, &mut weight);
    assign_angles(
        &tree,
        tree.root,
        start_angle,
        std::f64::consts::TAU,
        &weight,
        &mut angle,
    );

    let mut ring_nodes: Vec<Vec<usize>> = vec![Vec::new(); max_depth + 1];
    for i in 0..n {
        ring_nodes[tree.depth[i]].push(i);
    }
    let mut extent: Vec<f64> = vec![0.0; max_depth + 1];
    for (d, ring) in ring_nodes.iter().enumerate() {
        for &i in ring {
            extent[d] = extent[d].max(half_diag[i]);
        }
    }
    let mut radius: Vec<f64> = vec![0.0; max_depth + 1];
    for d in 1..=max_depth {
        let mut r = radius[d - 1] + extent[d - 1] + extent[d] + ring_gap;
        let ring = &ring_nodes[d];
        if ring.len() > 1 {
            let mut sorted: Vec<usize> = ring.clone();
            sorted.sort_by(|&a, &b| {
                angle[a]
                    .rem_euclid(std::f64::consts::TAU)
                    .partial_cmp(&angle[b].rem_euclid(std::f64::consts::TAU))
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| a.cmp(&b))
            });
            let m = sorted.len();
            for k in 0..m {
                let a = sorted[k];
                let b = sorted[(k + 1) % m];
                let mut delta = angle[b] - angle[a];
                while delta <= 0.0 {
                    delta += std::f64::consts::TAU;
                }
                let delta = delta.min(std::f64::consts::TAU - delta);
                let sin_half = (delta * 0.5).sin().max(1e-9);
                let need = (half_diag[a] + half_diag[b] + node_gap) / (2.0 * sin_half);
                if need.is_finite() {
                    r = r.max(need);
                }
            }
        }
        radius[d] = r;
    }
    for i in 0..n {
        let d = tree.depth[i];
        let r = radius[d];
        let a = angle[i];
        let x = r * a.cos();
        let y = r * a.sin();
        pos_by_id[i][0] = if x.is_finite() { x } else { 0.0 };
        pos_by_id[i][1] = if y.is_finite() { y } else { 0.0 };
    }
    Ok(())
}
