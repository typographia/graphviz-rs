//! Radial layout (elk.radial) on the neato scaffold.
//!
//! Root selection follows the tidy tree engine: an explicit `root` graph
//! attribute wins, otherwise a digraph's unique source is used and everything
//! else falls back to the first node in the scope.  BFS layers around the root
//! become concentric rings: every node at depth `d` sits at radius
//! `d * spacing` and the nodes of one ring are evenly angled in BFS order.
//! The root sits at the origin, so the ring centre is exact and the layout is
//! completely deterministic.
use crate::cgraph::model::{AttrCat, Graph, GraphKind};
use crate::layout::LayoutFailure;
use crate::layout::neato::state::{self, Scope};
use std::collections::HashMap;

fn fail(reason: &str) -> LayoutFailure {
    LayoutFailure::Aborted {
        message: format!("elk radial layout: {reason}").into(),
        anchor: "layout/elk-radial",
    }
}

fn first_double(g: &Graph, names: &[&str], dflt: f64, min: f64) -> f64 {
    for name in names {
        if g.attr_def(&[], AttrCat::Graph, name).is_some() {
            return state::late_double_graph(g, name, dflt, min);
        }
    }
    dflt
}

fn fallback_root(g: &Graph, indeg: &[usize]) -> usize {
    if g.kind == GraphKind::Digraph {
        let roots: Vec<usize> = (0..indeg.len()).filter(|&i| indeg[i] == 0).collect();
        match roots.as_slice() {
            [only] => *only,
            [] => 0,
            _ => roots[0],
        }
    } else {
        0
    }
}

pub(crate) fn radial_layout(
    g: &Graph,
    _scope: &Scope,
    nlist: &[usize],
    pos_by_id: &mut [Vec<f64>],
) -> Result<(), LayoutFailure> {
    let n = nlist.len();
    if n == 0 {
        return Ok(());
    }
    let mut index: HashMap<usize, usize> = HashMap::with_capacity(n);
    for (i, &id) in nlist.iter().enumerate() {
        index.insert(id, i);
    }
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut indeg = vec![0usize; n];
    for e in &g.edges {
        if let (Some(&a), Some(&b)) = (index.get(&e.tail), index.get(&e.head)) {
            if a == b {
                continue;
            }
            adj[a].push(b);
            adj[b].push(a);
            indeg[b] += 1;
        }
    }
    let root = match g.attr(&[], AttrCat::Graph, "root") {
        Some(name) if !name.is_empty() => {
            if let Some(id) = nlist.iter().copied().find(|&id| g.node(id).name == name) {
                index[&id]
            } else if g.iter_nodes().any(|(_, node)| node.name == name) {
                // The named root belongs to another component: select this
                // component's natural root instead.
                fallback_root(g, &indeg)
            } else {
                return Err(fail(&format!("root '{name}' is not in the graph")));
            }
        }
        _ => fallback_root(g, &indeg),
    };
    let mut depth = vec![usize::MAX; n];
    let mut order: Vec<usize> = Vec::with_capacity(n);
    let mut queue: Vec<usize> = Vec::with_capacity(n);
    depth[root] = 0;
    queue.push(root);
    let mut head = 0usize;
    while head < queue.len() {
        let v = queue[head];
        head += 1;
        order.push(v);
        for &w in &adj[v] {
            if depth[w] == usize::MAX {
                depth[w] = depth[v] + 1;
                queue.push(w);
            }
        }
    }
    if order.len() < n {
        let next = order.iter().map(|&i| depth[i]).max().unwrap_or(0) + 1;
        for i in 0..n {
            if depth[i] == usize::MAX {
                depth[i] = next;
                order.push(i);
            }
        }
    }
    let spacing_pt = first_double(g, &["spacing", "elk.spacing.nodeNode"], 72.0, 0.0);
    let spacing = spacing_pt / crate::common::shape::POINTS_PER_INCH;
    let max_depth = order.iter().map(|&i| depth[i]).max().unwrap_or(0);
    let mut rings: Vec<Vec<usize>> = vec![Vec::new(); max_depth + 1];
    for &i in &order {
        rings[depth[i]].push(i);
    }
    for (d, ring) in rings.iter().enumerate() {
        let m = ring.len();
        if m == 0 {
            continue;
        }
        let radius = d as f64 * spacing;
        for (k, &i) in ring.iter().enumerate() {
            let angle = if m == 1 {
                0.0
            } else {
                std::f64::consts::TAU * k as f64 / m as f64
            };
            pos_by_id[i][0] = radius * angle.cos();
            pos_by_id[i][1] = radius * angle.sin();
        }
    }
    Ok(())
}
