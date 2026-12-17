//! Tidy tree layout with variable-sized nodes.
//!
//! Contour-based tidy layout (Reingold–Tilford / Walker style): subtrees are
//! placed left to right, and each next subtree is pushed right just far
//! enough that its left contour clears the combined right contour of the
//! previous subtrees by `subtree_gap` at every shared depth.  Adjacent
//! siblings are separated by `sibling_gap`; a parent is centered over the
//! span of its children at the same depth.  Node sizes come from the
//! measured `width` and `height` attributes; depth bands are as tall as the
//! tallest node at that depth plus `layer_gap`.
//!
//! Cost is O(n * depth) worst case (a chain appends one contour entry per
//! level); contours of finished subtrees are dropped as soon as they are
//! merged into their parent.
//!
//! Input validation: the scope's edges must form a tree (one component, no
//! cycle).  The root is the `root` graph attribute (node name) when given,
//! else the unique source of a digraph, else the first node.
//!
//! Coordinates are written in the neato `pos_by_id` unit (inches, y up):
//! `direction` TB puts children below the root, BT above, LR right, RL left.
use crate::cgraph::model::{AttrCat, Graph, GraphKind};
use crate::common::shape;
use crate::common::shape::text;
use crate::layout::LayoutFailure;
use crate::layout::neato::state::{self, Scope};
use std::collections::{HashMap, HashSet};

fn fail(reason: &str) -> LayoutFailure {
    LayoutFailure::Aborted {
        message: format!("tree layout requires a tree input: {reason}").into(),
        anchor: "layout/tree",
    }
}

fn extent_of(g: &Graph, id: usize, along_spread: bool) -> f64 {
    if along_spread {
        text::late_double_node(
            g,
            id,
            "width",
            shape::DEFAULT_NODE_WIDTH,
            shape::MIN_NODE_WIDTH,
        )
    } else {
        text::late_double_node(
            g,
            id,
            "height",
            shape::DEFAULT_NODE_HEIGHT,
            shape::MIN_NODE_HEIGHT,
        )
    }
}

struct Tree {
    children: Vec<Vec<usize>>,
    depth: Vec<usize>,
    /// Node extent along the sibling-spreading axis (width for TB/BT).
    extent: Vec<f64>,
    /// Node extent along the depth axis (height for TB/BT).
    band: Vec<f64>,
    root: usize,
}

fn build_tree(g: &Graph, nlist: &[usize], vertical: bool) -> Result<Tree, LayoutFailure> {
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
    let root = match g.attr(&[], AttrCat::Graph, "root") {
        Some(name) if !name.is_empty() => {
            let id = nlist
                .iter()
                .copied()
                .find(|&id| g.node(id).name == name)
                .ok_or_else(|| fail("root is not in the graph"))?;
            index[&id]
        }
        _ if g.kind == GraphKind::Digraph => {
            let roots: Vec<usize> = (0..n).filter(|&i| indeg[i] == 0).collect();
            match roots.as_slice() {
                [only] => *only,
                [] => return Err(fail("no root (every node has an incoming edge)")),
                _ => roots[0],
            }
        }
        _ => 0,
    };
    let mut parent: Vec<Option<usize>> = vec![None; n];
    let mut depth = vec![usize::MAX; n];
    let mut order = vec![root];
    depth[root] = 0;
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut cursor = 0;
    while cursor < order.len() {
        let v = order[cursor];
        cursor += 1;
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
    let extent = nlist.iter().map(|&id| extent_of(g, id, vertical)).collect();
    let band = nlist
        .iter()
        .map(|&id| extent_of(g, id, !vertical))
        .collect();
    Ok(Tree {
        children,
        depth,
        extent,
        band,
        root,
    })
}

/// Left and right subtree contours relative to the subtree root's centre,
/// one entry per depth (index 0 = the subtree root itself).
struct Contour {
    left: Vec<f64>,
    right: Vec<f64>,
}

/// Bottom-up tidy placement: returns each node's offset relative to its
/// parent's centre.
fn tidy_offsets(tree: &Tree, sibling_gap: f64, subtree_gap: f64) -> Vec<f64> {
    tidy_offsets_for_root(tree, tree.root, sibling_gap, subtree_gap)
}

fn tidy_offsets_for_root(tree: &Tree, root: usize, sibling_gap: f64, subtree_gap: f64) -> Vec<f64> {
    let n = tree.children.len();
    let mut order = vec![root];
    let mut i = 0;
    while i < order.len() {
        let v = order[i];
        i += 1;
        order.extend_from_slice(&tree.children[v]);
    }
    let mut contours: Vec<Option<Contour>> = (0..n).map(|_| None).collect();
    let mut rel = vec![0.0f64; n];
    for &v in order.iter().rev() {
        let half = tree.extent[v] / 2.0;
        let kids = &tree.children[v];
        if kids.is_empty() {
            contours[v] = Some(Contour {
                left: vec![-half],
                right: vec![half],
            });
            continue;
        }
        let mut offsets: Vec<f64> = Vec::with_capacity(kids.len());
        let mut comb: Option<(Vec<f64>, Vec<f64>)> = None;
        for &c in kids {
            let cc = contours[c].take().expect("child contour");
            let offset = match &comb {
                None => 0.0,
                Some((_, right)) => {
                    let overlap = right.len().min(cc.left.len());
                    let mut s = f64::NEG_INFINITY;
                    for d in 0..overlap {
                        let gap = if d == 0 { sibling_gap } else { subtree_gap };
                        s = s.max(right[d] + gap - cc.left[d]);
                    }
                    s
                }
            };
            offsets.push(offset);
            comb = Some(match comb {
                None => (
                    cc.left.iter().map(|x| x + offset).collect(),
                    cc.right.iter().map(|x| x + offset).collect(),
                ),
                Some((mut l, mut r)) => {
                    let len = l.len().max(cc.left.len());
                    l.resize(len, f64::INFINITY);
                    r.resize(len, f64::NEG_INFINITY);
                    for d in 0..cc.left.len() {
                        l[d] = l[d].min(cc.left[d] + offset);
                        r[d] = r[d].max(cc.right[d] + offset);
                    }
                    (l, r)
                }
            });
        }
        let (child_left, child_right) = comb.expect("non-empty children");
        let mid = (offsets[0] + offsets[offsets.len() - 1]) / 2.0;
        for (idx, &c) in kids.iter().enumerate() {
            rel[c] = offsets[idx] - mid;
        }
        let mut left = Vec::with_capacity(child_left.len() + 1);
        let mut right = Vec::with_capacity(child_right.len() + 1);
        left.push(-half);
        right.push(half);
        for d in 0..child_left.len() {
            left.push(child_left[d] - mid);
            right.push(child_right[d] - mid);
        }
        contours[v] = Some(Contour { left, right });
    }
    rel
}

pub(crate) fn tidy_tree(
    g: &Graph,
    _scope: &Scope,
    nlist: &[usize],
    pos_by_id: &mut [Vec<f64>],
) -> Result<(), LayoutFailure> {
    let n = nlist.len();
    let direction = g
        .attr(&[], AttrCat::Graph, "direction")
        .unwrap_or("TB")
        .to_ascii_uppercase();
    let vertical = match direction.as_str() {
        "TB" | "BT" => true,
        "LR" | "RL" => false,
        _ => {
            return Err(LayoutFailure::Aborted {
                message: format!("tree direction '{direction}' is not one of TB, BT, LR, RL")
                    .into(),
                anchor: "layout/tree",
            });
        }
    };
    let pt = shape::POINTS_PER_INCH;
    let layer_gap = state::late_double_graph(g, "layer_gap", 40.0, 0.0) / pt;
    let sibling_gap = state::late_double_graph(g, "sibling_gap", 20.0, 0.0) / pt;
    let subtree_gap = state::late_double_graph(g, "subtree_gap", 20.0, 0.0) / pt;

    let tree = build_tree(g, nlist, vertical)?;
    let rel = tidy_offsets(&tree, sibling_gap, subtree_gap);
    let mut spreads = vec![0.0f64; n];
    let mut order = vec![tree.root];
    let mut i = 0;
    while i < order.len() {
        let v = order[i];
        i += 1;
        for &c in &tree.children[v] {
            spreads[c] = spreads[v] + rel[c];
            order.push(c);
        }
    }
    let max_depth = tree.depth.iter().copied().max().unwrap_or(0);
    let mut band = vec![0.0f64; max_depth + 1];
    for (v, &d) in tree.depth.iter().enumerate() {
        band[d] = band[d].max(tree.band[v]);
    }
    let mut band_start = vec![0.0f64; max_depth + 1];
    for d in 1..=max_depth {
        band_start[d] = band_start[d - 1] + band[d - 1] + layer_gap;
    }
    let depth_total = band_start[max_depth] + band[max_depth];
    let min_spread = (0..n)
        .map(|v| spreads[v] - tree.extent[v] / 2.0)
        .fold(f64::INFINITY, f64::min);
    let max_spread = (0..n)
        .map(|v| spreads[v] + tree.extent[v] / 2.0)
        .fold(f64::NEG_INFINITY, f64::max);
    let center = (min_spread + max_spread) / 2.0;
    for v in 0..n {
        let spread = spreads[v] - center;
        let d = tree.depth[v];
        let depth = band_start[d] + band[d] / 2.0 - depth_total / 2.0;
        let (x, y) = match direction.as_str() {
            "BT" => (spread, depth),
            "LR" => (depth, spread),
            "RL" => (-depth, spread),
            _ => (spread, -depth),
        };
        pos_by_id[v][0] = x;
        pos_by_id[v][1] = y;
    }
    Ok(())
}

fn elk_fail(reason: &str) -> LayoutFailure {
    LayoutFailure::Aborted {
        message: format!("elk mrtree requires a tree input: {reason}").into(),
        anchor: "layout/elk-mrtree",
    }
}

fn first_elk_double(g: &Graph, names: &[&str], dflt: f64, min: f64) -> f64 {
    for name in names {
        if g.attr_def(&[], AttrCat::Graph, name).is_some() {
            return state::late_double_graph(g, name, dflt, min);
        }
    }
    dflt
}

/// Multi-rooted tree layout (elk.mrtree): every connected component must be
/// a tree (no self loops, parallel edges, cycles or extra edges).  Each
/// component is laid out tidy with the shared contour placement; component
/// roots sit at the same depth band, side by side along the spread axis, and
/// the whole forest is centered.
pub(crate) fn elk_mrtree(
    g: &Graph,
    _scope: &Scope,
    nlist: &[usize],
    pos_by_id: &mut [Vec<f64>],
) -> Result<(), LayoutFailure> {
    let n = nlist.len();
    if n == 0 {
        return Ok(());
    }
    let raw_direction = g
        .attr(&[], AttrCat::Graph, "direction")
        .unwrap_or("DOWN")
        .to_ascii_uppercase();
    let direction = match raw_direction.as_str() {
        "TB" | "DOWN" => "TB",
        "BT" | "UP" => "BT",
        "LR" | "RIGHT" => "LR",
        "RL" | "LEFT" => "RL",
        _ => {
            return Err(LayoutFailure::Aborted {
                message: format!(
                    "elk mrtree direction '{raw_direction}' is not one of DOWN, UP, LEFT, RIGHT, TB, BT, LR, RL"
                )
                .into(),
                anchor: "layout/elk-mrtree",
            });
        }
    };
    let vertical = matches!(direction, "TB" | "BT");
    let pt = shape::POINTS_PER_INCH;
    let layer_gap = first_elk_double(
        g,
        &[
            "layer_gap",
            "elk.spacing.nodeNodeBetweenLayers",
            "spacing_layer_layer",
        ],
        40.0,
        0.0,
    ) / pt;
    let sibling_gap = first_elk_double(
        g,
        &["sibling_gap", "elk.spacing.nodeNode", "spacing_node_node"],
        20.0,
        0.0,
    ) / pt;
    let subtree_gap = first_elk_double(
        g,
        &["subtree_gap", "elk.spacing.nodeNode", "spacing_node_node"],
        20.0,
        0.0,
    ) / pt;

    let mut index: HashMap<usize, usize> = HashMap::with_capacity(n);
    for (i, &id) in nlist.iter().enumerate() {
        index.insert(id, i);
    }
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut indeg = vec![0usize; n];
    let mut seen_pairs: HashSet<(usize, usize)> = HashSet::new();
    for e in &g.edges {
        let (Some(&a), Some(&b)) = (index.get(&e.tail), index.get(&e.head)) else {
            continue;
        };
        if a == b {
            return Err(elk_fail("self loop"));
        }
        let key = if a < b { (a, b) } else { (b, a) };
        if !seen_pairs.insert(key) {
            return Err(elk_fail("extra edges (parallel edge)"));
        }
        adj[a].push(b);
        adj[b].push(a);
        indeg[b] += 1;
    }
    let requested_root = match g.attr(&[], AttrCat::Graph, "root") {
        Some(name) if !name.is_empty() => {
            let id = nlist
                .iter()
                .copied()
                .find(|&id| g.node(id).name == name)
                .ok_or_else(|| elk_fail("root is not in the graph"))?;
            Some(index[&id])
        }
        _ => None,
    };

    let mut visited = vec![false; n];
    let mut components: Vec<(Vec<usize>, usize)> = Vec::new();
    for start in 0..n {
        if visited[start] {
            continue;
        }
        let mut comp_nodes = Vec::new();
        let mut stack = vec![start];
        visited[start] = true;
        while let Some(v) = stack.pop() {
            comp_nodes.push(v);
            for &w in &adj[v] {
                if !visited[w] {
                    visited[w] = true;
                    stack.push(w);
                }
            }
        }
        comp_nodes.sort_unstable();
        let edge_count: usize = comp_nodes.iter().map(|&v| adj[v].len()).sum::<usize>() / 2;
        if edge_count > comp_nodes.len() - 1 {
            return Err(elk_fail(&format!(
                "graph contains a cycle or extra edges ({} nodes, {edge_count} edges)",
                comp_nodes.len()
            )));
        }
        if edge_count < comp_nodes.len() - 1 {
            return Err(elk_fail("extra edges (disconnected component)"));
        }
        let root = if let Some(r) = requested_root
            && comp_nodes.contains(&r)
        {
            r
        } else if g.kind == GraphKind::Digraph {
            comp_nodes
                .iter()
                .copied()
                .find(|&v| indeg[v] == 0)
                .unwrap_or(comp_nodes[0])
        } else {
            comp_nodes[0]
        };
        components.push((comp_nodes, root));
    }

    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut depth = vec![usize::MAX; n];
    let mut parent: Vec<Option<usize>> = vec![None; n];
    for (comp_nodes, root) in &components {
        depth[*root] = 0;
        let mut order = vec![*root];
        let mut head = 0usize;
        while head < order.len() {
            let v = order[head];
            head += 1;
            for &w in &adj[v] {
                if Some(w) == parent[v] {
                    continue;
                }
                if depth[w] != usize::MAX {
                    return Err(elk_fail("graph contains a cycle"));
                }
                parent[w] = Some(v);
                depth[w] = depth[v] + 1;
                children[v].push(w);
                order.push(w);
            }
        }
        if order.len() != comp_nodes.len() {
            return Err(elk_fail("extra edges"));
        }
    }

    let extent: Vec<f64> = nlist.iter().map(|&id| extent_of(g, id, vertical)).collect();
    let band: Vec<f64> = nlist
        .iter()
        .map(|&id| extent_of(g, id, !vertical))
        .collect();
    let forest = Tree {
        children,
        depth: depth.clone(),
        extent: extent.clone(),
        band: band.clone(),
        root: components[0].1,
    };
    let mut spread_rel = vec![0.0f64; n];
    let mut bounds: Vec<(f64, f64)> = Vec::with_capacity(components.len());
    for (comp_nodes, root) in &components {
        let rel = tidy_offsets_for_root(&forest, *root, sibling_gap, subtree_gap);
        let mut order = vec![*root];
        let mut head = 0usize;
        while head < order.len() {
            let v = order[head];
            head += 1;
            for &c in &forest.children[v] {
                spread_rel[c] = spread_rel[v] + rel[c];
                order.push(c);
            }
        }
        let mut min_s = f64::INFINITY;
        let mut max_s = f64::NEG_INFINITY;
        for &v in comp_nodes {
            min_s = min_s.min(spread_rel[v] - extent[v] / 2.0);
            max_s = max_s.max(spread_rel[v] + extent[v] / 2.0);
        }
        bounds.push((min_s, max_s));
    }
    let mut bases = Vec::with_capacity(components.len());
    let mut cursor = 0.0f64;
    for &(min_s, max_s) in &bounds {
        let base = cursor - min_s;
        bases.push(base);
        cursor = base + max_s + subtree_gap;
    }
    let mut placed_spread = vec![0.0f64; n];
    let mut global_min = f64::INFINITY;
    let mut global_max = f64::NEG_INFINITY;
    for (ci, (comp_nodes, _)) in components.iter().enumerate() {
        for &v in comp_nodes {
            let s = spread_rel[v] + bases[ci];
            placed_spread[v] = s;
            global_min = global_min.min(s - extent[v] / 2.0);
            global_max = global_max.max(s + extent[v] / 2.0);
        }
    }
    let center = (global_min + global_max) / 2.0;
    let max_depth = depth.iter().copied().max().unwrap_or(0);
    let mut band_max = vec![0.0f64; max_depth + 1];
    for v in 0..n {
        let d = depth[v];
        band_max[d] = band_max[d].max(band[v]);
    }
    let mut band_start = vec![0.0f64; max_depth + 1];
    for d in 1..=max_depth {
        band_start[d] = band_start[d - 1] + band_max[d - 1] + layer_gap;
    }
    let depth_total = band_start[max_depth] + band_max[max_depth];
    for v in 0..n {
        let d = depth[v];
        let depth_pos = band_start[d] + band_max[d] / 2.0 - depth_total / 2.0;
        let spread = placed_spread[v] - center;
        let (x, y) = match direction {
            "BT" => (spread, depth_pos),
            "LR" => (depth_pos, spread),
            "RL" => (-depth_pos, spread),
            _ => (spread, -depth_pos),
        };
        pos_by_id[v][0] = x;
        pos_by_id[v][1] = y;
    }
    Ok(())
}
