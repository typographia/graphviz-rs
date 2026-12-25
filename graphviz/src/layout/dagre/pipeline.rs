//! Faithful port of the dagre 3.1.1 layout pipeline stages.
use super::graph::*;
use std::collections::HashMap;

#[derive(Default)]
pub(crate) struct RunState {
    id_counter: u64,
}

impl RunState {
    pub fn unique_id(&mut self, prefix: &str) -> String {
        self.id_counter += 1;
        format!("{prefix}{}", self.id_counter)
    }
}

pub(crate) fn add_dummy_node(
    graph: &mut DagGraph,
    state: &mut RunState,
    kind: DummyKind,
    mut label: NodeLabel,
    prefix: &str,
) -> String {
    let mut v = prefix.to_string();
    while graph.has_node(&v) {
        v = state.unique_id(prefix);
    }
    label.dummy = Some(kind);
    graph.set_node(&v, label);
    v
}

pub(crate) fn add_border_node(graph: &mut DagGraph, state: &mut RunState, prefix: &str) -> String {
    let label = NodeLabel {
        width: 0.0,
        height: 0.0,
        ..NodeLabel::default()
    };
    add_dummy_node(graph, state, DummyKind::Border, label, prefix)
}

pub(crate) fn range_i(start: i64, limit: i64, step: i64) -> Vec<i64> {
    let mut out = Vec::new();
    if step > 0 {
        let mut i = start;
        while i < limit {
            out.push(i);
            i += step;
        }
    } else if step < 0 {
        let mut i = start;
        while i > limit {
            out.push(i);
            i += step;
        }
    }
    out
}

pub(crate) fn max_rank(graph: &DagGraph) -> f64 {
    let mut max = f64::NEG_INFINITY;
    for v in graph.nodes() {
        let r = graph.node(&v).rank.unwrap_or(f64::MIN_POSITIVE);
        if r > max {
            max = r;
        }
    }
    if max == f64::NEG_INFINITY {
        f64::NEG_INFINITY
    } else {
        max
    }
}

/// Produces a matrix with the ids of each node grouped by rank and ordered by
/// their `order` attribute (sparse JS arrays become dense Rust rows here).
pub(crate) fn build_layer_matrix(graph: &DagGraph) -> Vec<Vec<String>> {
    let max = max_rank(graph);
    let len = if max.is_finite() && max >= 0.0 {
        max as usize + 1
    } else {
        0
    };
    let mut layering: Vec<Vec<Option<String>>> = vec![Vec::new(); len];
    for v in graph.nodes() {
        let node = graph.node(&v);
        if let Some(rank) = node.rank {
            if rank.is_finite() && rank >= 0.0 {
                let ri = rank as usize;
                if ri >= layering.len() {
                    layering.resize(ri + 1, Vec::new());
                }
                let oi = node.order.unwrap_or(0.0);
                let oi = if oi.is_finite() && oi >= 0.0 {
                    oi as usize
                } else {
                    0
                };
                if oi >= layering[ri].len() {
                    layering[ri].resize(oi + 1, None);
                }
                layering[ri][oi] = Some(v);
            }
        }
    }
    layering
        .into_iter()
        .map(|layer| layer.into_iter().flatten().collect())
        .collect()
}

pub(crate) fn as_non_compound_graph(graph: &DagGraph) -> DagGraph {
    let mut simplified = DagGraph::new(true, graph.is_multigraph(), false);
    simplified.graph = graph.graph.clone();
    for v in graph.nodes() {
        if graph.children(&v).is_empty() {
            simplified.set_node(&v, graph.node(&v).clone());
        }
    }
    for e in graph.edges() {
        if let Some(label) = graph.edge(&e) {
            simplified.set_edge(&e.v, &e.w, label.clone(), e.name.as_deref());
        }
    }
    simplified
}

pub(crate) fn simplify_graph(graph: &DagGraph) -> DagGraph {
    let mut simplified = DagGraph::new(true, false, false);
    simplified.graph = graph.graph.clone();
    for v in graph.nodes() {
        simplified.set_node(&v, graph.node(&v).clone());
    }
    for e in graph.edges() {
        let label = graph.edge(&e).cloned().unwrap_or_default();
        let simple_label = simplified.edge_by(&e.v, &e.w).cloned();
        let weight = simple_label.as_ref().and_then(|l| l.weight).unwrap_or(0.0)
            + label.weight.unwrap_or(0.0);
        let minlen = match simple_label.as_ref().and_then(|l| l.minlen) {
            Some(prev) => prev.max(label.minlen.unwrap_or(0.0)),
            None => label.minlen.unwrap_or(0.0),
        };
        simplified.set_edge(
            &e.v,
            &e.w,
            EdgeLabel {
                weight: Some(weight),
                minlen: Some(minlen),
                ..EdgeLabel::default()
            },
            None,
        );
    }
    simplified
}

pub(crate) fn intersect_rect(rect: &NodeLabel, point: Pt) -> Pt {
    let x = rect.x.unwrap_or(0.0);
    let y = rect.y.unwrap_or(0.0);
    let dx = point.0 - x;
    let dy = point.1 - y;
    let mut w = rect.width / 2.0;
    let mut h = rect.height / 2.0;
    if dx == 0.0 && dy == 0.0 {
        return (x, y);
    }
    let (sx, sy);
    if dy.abs() * w > dx.abs() * h {
        if dy < 0.0 {
            h = -h;
        }
        sx = h * dx / dy;
        sy = h;
    } else {
        if dx < 0.0 {
            w = -w;
        }
        sx = w;
        sy = w * dy / dx;
    }
    (x + sx, y + sy)
}

pub(crate) fn normalize_ranks(graph: &mut DagGraph) {
    let nodes = graph.nodes();
    let mut min = f64::MAX;
    for v in &nodes {
        let rank = graph.node(v).rank.unwrap_or(f64::MAX);
        if rank < min {
            min = rank;
        }
    }
    if min == f64::MAX {
        return;
    }
    for v in nodes {
        let node = graph.node_mut(&v);
        if let Some(rank) = node.rank {
            node.rank = Some(rank - min);
        }
    }
}

pub(crate) fn remove_empty_ranks(graph: &mut DagGraph) {
    let nodes = graph.nodes();
    let mut ranks: Vec<f64> = nodes.iter().filter_map(|v| graph.node(v).rank).collect();
    if ranks.is_empty() {
        return;
    }
    ranks.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let offset = ranks[0];
    let mut layers: Vec<Vec<String>> = Vec::new();
    for v in &nodes {
        if let Some(rank) = graph.node(v).rank {
            let idx = (rank - offset) as usize;
            if idx >= layers.len() {
                layers.resize_with(idx + 1, Vec::new);
            }
            layers[idx].push(v.clone());
        }
    }
    let factor = graph.graph.node_rank_factor;
    let mut delta: i64 = 0;
    for (i, vs) in layers.iter().enumerate() {
        if vs.is_empty() {
            let skip = matches!(factor, Some(f) if f != 0.0 && i % (f as usize) == 0);
            if !skip {
                delta -= 1;
            }
        } else if delta != 0 {
            let d = delta as f64;
            for v in vs {
                if let Some(rank) = graph.node_mut(v).rank.as_mut() {
                    *rank += d;
                }
            }
        }
    }
}

pub(crate) fn is_truthy_num(v: f64) -> bool {
    v != 0.0 && !v.is_nan()
}

fn graph_extremes(label: &NodeLabel) -> (f64, f64, f64, f64) {
    let x = label.x.unwrap_or(0.0);
    let y = label.y.unwrap_or(0.0);
    let w = label.width;
    let h = label.height;
    (x - w / 2.0, x + w / 2.0, y - h / 2.0, y + h / 2.0)
}

pub(crate) fn translate_graph(graph: &mut DagGraph) {
    let mut min_x = f64::INFINITY;
    let mut max_x = 0.0_f64;
    let mut min_y = f64::INFINITY;
    let mut max_y = 0.0_f64;
    for v in graph.nodes() {
        let (a, b, c, d) = graph_extremes(graph.node(&v));
        min_x = min_x.min(a);
        max_x = max_x.max(b);
        min_y = min_y.min(c);
        max_y = max_y.max(d);
    }
    for e in graph.edges() {
        if graph.edge(&e).and_then(|l| l.x).is_some() {
            let label = graph.edge(&e).unwrap();
            let (a, b, c, d) = graph_extremes_label(label);
            min_x = min_x.min(a);
            max_x = max_x.max(b);
            min_y = min_y.min(c);
            max_y = max_y.max(d);
        }
    }
    let margin_x = graph.graph.marginx.unwrap_or(0.0);
    let margin_y = graph.graph.marginy.unwrap_or(0.0);
    min_x -= margin_x;
    min_y -= margin_y;
    for v in graph.nodes() {
        let node = graph.node_mut(&v);
        if let Some(x) = node.x.as_mut() {
            *x -= min_x;
        } else {
            node.x = Some(-min_x);
        }
        if let Some(y) = node.y.as_mut() {
            *y -= min_y;
        } else {
            node.y = Some(-min_y);
        }
    }
    for e in graph.edges() {
        let Some(label) = graph.edge_mut(&e) else {
            continue;
        };
        if let Some(points) = label.points.as_mut() {
            for p in points.iter_mut() {
                p.0 -= min_x;
                p.1 -= min_y;
            }
        }
        if let Some(x) = label.x.as_mut() {
            *x -= min_x;
        }
        if let Some(y) = label.y.as_mut() {
            *y -= min_y;
        }
    }
    graph.graph.width = Some(max_x - min_x + margin_x);
    graph.graph.height = Some(max_y - min_y + margin_y);
}

fn graph_extremes_label(label: &EdgeLabel) -> (f64, f64, f64, f64) {
    let x = label.x.unwrap_or(0.0);
    let y = label.y.unwrap_or(0.0);
    let w = label.width.unwrap_or(0.0);
    let h = label.height.unwrap_or(0.0);
    (x - w / 2.0, x + w / 2.0, y - h / 2.0, y + h / 2.0)
}

pub(crate) fn make_space_for_edge_labels(graph: &mut DagGraph) {
    if let Some(ranksep) = graph.graph.ranksep.as_mut() {
        *ranksep /= 2.0;
    }
    let tb = matches!(graph.graph.rankdir.as_deref(), Some("TB") | Some("BT"));
    for e in graph.edges() {
        let Some(label) = graph.edge_mut(&e) else {
            continue;
        };
        if let Some(minlen) = label.minlen.as_mut() {
            *minlen *= 2.0;
        }
        let pos = label.labelpos.clone().unwrap_or_else(|| "r".to_string());
        if pos.to_lowercase() != "c" {
            let offset = label.labeloffset.unwrap_or(10.0);
            if tb {
                label.width = Some(label.width.unwrap_or(0.0) + offset);
            } else {
                label.height = Some(label.height.unwrap_or(0.0) + offset);
            }
        }
    }
}

pub(crate) fn remove_self_edges(graph: &mut DagGraph) {
    for e in graph.edges() {
        if e.v == e.w {
            let label = graph.edge(&e).cloned().unwrap_or_default();
            graph.node_mut(&e.v).self_edges.push((e.clone(), label));
            graph.remove_edge(&e);
        }
    }
}

fn default_self_loop_points() -> Vec<Pt> {
    vec![
        (0.0, -10.0),
        (0.0, -10.0),
        (0.0, 0.0),
        (0.0, 10.0),
        (0.0, 10.0),
        (0.0, 0.0),
        (0.0, 0.0),
    ]
}

pub(crate) fn insert_self_edges(graph: &mut DagGraph, state: &mut RunState) {
    let layers = build_layer_matrix(graph);
    for layer in layers {
        let mut order_shift: usize = 0;
        for (i, v) in layer.iter().enumerate() {
            let (rank, self_edges) = {
                let node = graph.node_mut(v);
                if node.rank.is_none() {
                    node.rank = Some(0.0);
                }
                node.order = Some((i + order_shift) as f64);
                (
                    node.rank.unwrap_or(0.0),
                    std::mem::take(&mut node.self_edges),
                )
            };
            for (self_edge_ref, mut self_label) in self_edges {
                order_shift += 1;
                if self_label.points.as_ref().map(|p| p.len()) != Some(7) {
                    self_label.points = Some(default_self_loop_points());
                }
                let mut dummy_label = NodeLabel {
                    width: self_label.width.unwrap_or(0.0),
                    height: self_label.height.unwrap_or(0.0),
                    rank: Some(rank),
                    order: Some((i + order_shift) as f64),
                    e: Some(self_edge_ref),
                    edge_label: Some(self_label),
                    ..NodeLabel::default()
                };
                add_dummy_node(
                    graph,
                    state,
                    DummyKind::SelfEdge,
                    std::mem::take(&mut dummy_label),
                    "_se",
                );
            }
            graph.node_mut(v).self_edges.clear();
        }
    }
}

pub(crate) fn position_self_edges(graph: &mut DagGraph) {
    let valid = |val: Option<f64>| val.filter(|x| x.is_finite());
    for v in graph.nodes() {
        let node = graph.node(&v).clone();
        if node.dummy == Some(DummyKind::SelfEdge) {
            let edge_ref = node.e.clone().expect("dagre: selfedge edge ref");
            let mut edge_label = node.edge_label.clone().unwrap_or_default();
            let self_node = graph.node(&edge_ref.v).clone();
            let x_val = valid(self_node.x).unwrap_or(0.0);
            let y_val = valid(self_node.y).unwrap_or(0.0);
            let width_val = if self_node.width.is_finite() {
                self_node.width
            } else {
                0.0
            };
            let height_val = if self_node.height.is_finite() {
                self_node.height
            } else {
                0.0
            };
            let node_x = valid(node.x).unwrap_or(x_val);
            let node_y = valid(node.y).unwrap_or(y_val);
            if graph.graph.tie_keep_first {
                let x = x_val + width_val / 2.0;
                let y = y_val;
                let dx = node_x - x;
                let dy = height_val / 2.0;
                edge_label.points = Some(vec![
                    (x + 2.0 * dx / 3.0, y - dy),
                    (x + 5.0 * dx / 6.0, y - dy),
                    (x + dx, y),
                    (x + 5.0 * dx / 6.0, y + dy),
                    (x + 2.0 * dx / 3.0, y + dy),
                ]);
                edge_label.x = Some(node_x);
                edge_label.y = Some(node_y);
                graph.set_edge_ref(&edge_ref, edge_label);
                graph.remove_node(&v);
                continue;
            }
            let dx = width_val / 2.0;
            let dy = height_val / 2.0;
            edge_label.points = Some(vec![
                (node_x + dx, node_y - dy),
                (node_x + dx, node_y - dy),
                (node_x, node_y),
                (node_x - dx, node_y + dy),
                (node_x - dx, node_y + dy),
                (node_x, node_y),
                (node_x, node_y),
            ]);
            edge_label.x = Some(node_x);
            edge_label.y = Some(node_y);
            graph.set_edge_ref(&edge_ref, edge_label);
            graph.remove_node(&v);
        } else if !node.self_edges.is_empty() {
            let x_val = valid(node.x).unwrap_or(0.0);
            let y_val = valid(node.y).unwrap_or(0.0);
            let width_val = if node.width.is_finite() {
                node.width
            } else {
                0.0
            };
            let height_val = if node.height.is_finite() {
                node.height
            } else {
                0.0
            };
            let dx = width_val / 2.0;
            let dy = height_val / 2.0;
            for (edge_ref, mut edge_label) in node.self_edges {
                if edge_label.points.as_ref().map(|p| p.len()) != Some(7) {
                    edge_label.points = Some(vec![
                        (x_val + dx, y_val - dy),
                        (x_val + dx, y_val - dy),
                        (x_val, y_val),
                        (x_val - dx, y_val + dy),
                        (x_val - dx, y_val + dy),
                        (x_val, y_val),
                        (x_val, y_val),
                    ]);
                }
                graph.set_edge_ref(&edge_ref, edge_label);
            }
        }
    }
}

pub(crate) fn inject_edge_label_proxies(graph: &mut DagGraph, state: &mut RunState) {
    for e in graph.edges() {
        let label = graph.edge(&e).cloned().unwrap_or_default();
        if is_truthy_num(label.width.unwrap_or(0.0)) && is_truthy_num(label.height.unwrap_or(0.0)) {
            let v_rank = graph.node(&e.v).rank.unwrap_or(0.0);
            let w_rank = graph.node(&e.w).rank.unwrap_or(0.0);
            let mid_rank = ((w_rank - v_rank) / 2.0).trunc() + v_rank;
            let label_node = NodeLabel {
                rank: Some(mid_rank),
                e: Some(e.clone()),
                ..NodeLabel::default()
            };
            add_dummy_node(graph, state, DummyKind::EdgeProxy, label_node, "_ep");
        }
    }
}

pub(crate) fn assign_rank_min_max(graph: &mut DagGraph) {
    let mut max_rank_val: f64 = 0.0;
    let nodes = graph.nodes();
    let mut updates: Vec<(String, f64, f64)> = Vec::new();
    for v in nodes {
        let node = graph.node(&v);
        if let Some(top) = node.border_top.clone() {
            let min_r = graph.node(&top).rank.unwrap_or(0.0);
            let max_r = node
                .border_bottom
                .as_ref()
                .and_then(|b| graph.node(b).rank)
                .unwrap_or(0.0);
            updates.push((v, min_r, max_r));
            if max_r > max_rank_val {
                max_rank_val = max_r;
            }
        }
    }
    for (v, min_r, max_r) in updates {
        let node = graph.node_mut(&v);
        node.min_rank = Some(min_r);
        node.max_rank = Some(max_r);
    }
    graph.graph.max_rank = Some(max_rank_val);
}

pub(crate) fn remove_edge_label_proxies(graph: &mut DagGraph) {
    for v in graph.nodes() {
        let node = graph.node(&v).clone();
        if node.dummy == Some(DummyKind::EdgeProxy) {
            if let Some(e) = node.e.clone() {
                if let Some(label) = graph.edge_mut(&e) {
                    label.label_rank = node.rank;
                }
            }
            graph.remove_node(&v);
        }
    }
}

pub(crate) fn normalize_run(graph: &mut DagGraph, state: &mut RunState) {
    graph.graph.dummy_chains.clear();
    for e in graph.edges() {
        normalize_edge(graph, state, &e);
    }
}

fn normalize_edge(graph: &mut DagGraph, state: &mut RunState, e: &EdgeRef) {
    let v_rank = graph.node(&e.v).rank.unwrap_or(0.0);
    let w_rank = graph.node(&e.w).rank.unwrap_or(0.0);
    let mut edge_label = graph.edge(e).cloned().unwrap_or_default();
    let label_rank = edge_label.label_rank;
    if w_rank == v_rank + 1.0 {
        return;
    }
    graph.remove_edge(e);
    let mut v = e.v.clone();
    let w = e.w.clone();
    let name = e.name.clone();
    let mut v_rank = v_rank + 1.0;
    let mut i = 0usize;
    while v_rank < w_rank {
        edge_label.points = Some(Vec::new());
        let mut attrs = NodeLabel {
            width: 0.0,
            height: 0.0,
            edge_label: Some(edge_label.clone()),
            edge_obj: Some(e.clone()),
            rank: Some(v_rank),
            ..NodeLabel::default()
        };
        if Some(v_rank) == label_rank {
            attrs.width = edge_label.width.unwrap_or(0.0);
            attrs.height = edge_label.height.unwrap_or(0.0);
            attrs.labelpos = edge_label.labelpos.clone();
        }
        let dummy = add_dummy_node(graph, state, DummyKind::Edge, attrs, "_d");
        if Some(v_rank) == label_rank {
            graph.node_mut(&dummy).dummy = Some(DummyKind::EdgeLabel);
        }
        let weight = edge_label.weight;
        graph.set_edge(
            &v,
            &dummy,
            EdgeLabel {
                weight,
                ..EdgeLabel::default()
            },
            name.as_deref(),
        );
        if i == 0 {
            graph.graph.dummy_chains.push(dummy.clone());
        }
        v = dummy;
        i += 1;
        v_rank += 1.0;
    }
    let weight = edge_label.weight;
    graph.set_edge(
        &v,
        &w,
        EdgeLabel {
            weight,
            ..EdgeLabel::default()
        },
        name.as_deref(),
    );
}

pub(crate) fn normalize_undo(graph: &mut DagGraph) {
    let chains = graph.graph.dummy_chains.clone();
    for v0 in chains {
        let mut v = v0;
        let node = graph.node(&v).clone();
        let Some(edge_obj) = node.edge_obj.clone() else {
            continue;
        };
        let mut orig_label = node.edge_label.clone().unwrap_or_default();
        if orig_label.points.is_none() {
            orig_label.points = Some(Vec::new());
        }
        graph.set_edge_ref(&edge_obj, orig_label.clone());
        let mut current = node;
        while current.dummy.is_some() {
            let successors = graph.successors(&v);
            let Some(w) = successors.first().cloned() else {
                break;
            };
            let x = current.x.unwrap_or(0.0);
            let y = current.y.unwrap_or(0.0);
            graph.remove_node(&v);
            if let Some(points) = orig_label.points.as_mut() {
                points.push((x, y));
            }
            if current.dummy == Some(DummyKind::EdgeLabel) {
                orig_label.x = Some(x);
                orig_label.y = Some(y);
                orig_label.width = Some(current.width);
                orig_label.height = Some(current.height);
            }
            v = w;
            let Some(next) = graph.node_opt(&v) else {
                break;
            };
            current = next.clone();
        }
        graph.set_edge_ref(&edge_obj, orig_label);
    }
}

struct PostorderNum {
    low: i64,
    lim: i64,
}

pub(crate) fn parent_dummy_chains(graph: &mut DagGraph) {
    let postorder_nums = postorder_compound(graph);
    let dummy_chains = graph.graph.dummy_chains.clone();
    for v0 in dummy_chains {
        let mut v = v0;
        let node = graph.node(&v).clone();
        let Some(edge_obj) = node.edge_obj.clone() else {
            continue;
        };
        let (path, lca) = find_path(graph, &postorder_nums, &edge_obj.v, &edge_obj.w);
        let mut path_idx = 0usize;
        let mut path_v: Option<String> = path.get(path_idx).cloned().flatten();
        let mut ascending = true;
        let mut guard = 0usize;
        while v != edge_obj.w && guard < 1_000_000 {
            guard += 1;
            let node = graph.node(&v).clone();
            if ascending {
                while path_v != lca {
                    let Some(p) = path.get(path_idx).and_then(|p| p.clone()) else {
                        break;
                    };
                    let max_rank = graph.node(&p).max_rank;
                    if let (Some(mr), Some(nr)) = (max_rank, node.rank) {
                        if mr < nr {
                            path_idx += 1;
                            path_v = path.get(path_idx).cloned().flatten();
                            continue;
                        }
                    }
                    break;
                }
                if path_v == lca {
                    ascending = false;
                }
            }
            if !ascending {
                while path_idx + 1 < path.len() {
                    let next = path.get(path_idx + 1).cloned().flatten();
                    if let Some(nv) = next {
                        if let (Some(minr), Some(nr)) = (graph.node(&nv).min_rank, node.rank) {
                            if minr <= nr {
                                path_idx += 1;
                                continue;
                            }
                        }
                    }
                    break;
                }
                path_v = path.get(path_idx).cloned().flatten();
            }
            if let Some(p) = path_v.clone() {
                if graph.has_node(&p) {
                    graph.set_parent(&v, Some(&p));
                }
            }
            let successors = graph.successors(&v);
            let Some(next_v) = successors.first().cloned() else {
                break;
            };
            v = next_v;
        }
    }
}

fn postorder_compound(graph: &DagGraph) -> HashMap<String, PostorderNum> {
    let mut result = HashMap::new();
    let mut lim: i64 = 0;
    fn dfs(graph: &DagGraph, v: &str, lim: &mut i64, result: &mut HashMap<String, PostorderNum>) {
        let low = *lim;
        for child in graph.children(v) {
            dfs(graph, &child, lim, result);
        }
        result.insert(v.to_string(), PostorderNum { low, lim: *lim });
        *lim += 1;
    }
    for child in graph.root_children() {
        dfs(graph, &child, &mut lim, &mut result);
    }
    result
}

fn find_path(
    graph: &DagGraph,
    postorder_nums: &HashMap<String, PostorderNum>,
    v: &str,
    w: &str,
) -> (Vec<Option<String>>, Option<String>) {
    let mut v_path: Vec<Option<String>> = Vec::new();
    let mut w_path: Vec<Option<String>> = Vec::new();
    let v_num = postorder_nums.get(v).expect("dagre: postorder v");
    let w_num = postorder_nums.get(w).expect("dagre: postorder w");
    let low = v_num.low.min(w_num.low);
    let lim = v_num.lim.max(w_num.lim);
    let mut parent: Option<String> = Some(v.to_string());
    loop {
        let cur = parent.clone();
        parent = cur.as_deref().and_then(|p| graph.parent(p));
        v_path.push(parent.clone());
        let Some(p) = parent.clone() else {
            break;
        };
        let pnum = postorder_nums.get(&p).expect("dagre: postorder parent");
        if !(pnum.low > low || lim > pnum.lim) {
            break;
        }
    }
    let lca = parent;
    let mut w_parent = w.to_string();
    loop {
        let next = graph.parent(&w_parent);
        if next == lca {
            break;
        }
        match next {
            Some(p) => {
                w_path.push(Some(p.clone()));
                w_parent = p;
            }
            None => break,
        }
    }
    w_path.reverse();
    v_path.extend(w_path);
    (v_path, lca)
}

pub(crate) fn add_border_segments(graph: &mut DagGraph, state: &mut RunState) {
    fn dfs(graph: &mut DagGraph, state: &mut RunState, v: &str) {
        let children = graph.children(v);
        for child in &children {
            dfs(graph, state, child);
        }
        let node = graph.node(v).clone();
        if node.min_rank.is_some() {
            let min_rank = node.min_rank.unwrap_or(0.0) as i64;
            let max_rank = node.max_rank.unwrap_or(0.0) as i64 + 1;
            graph.node_mut(v).border_left.clear();
            graph.node_mut(v).border_right.clear();
            for rank in min_rank..max_rank {
                add_border_segment_node(graph, state, "borderLeft", "_bl", v, rank);
                add_border_segment_node(graph, state, "borderRight", "_br", v, rank);
            }
        }
    }
    for child in graph.root_children() {
        dfs(graph, state, &child);
    }
}

fn add_border_segment_node(
    graph: &mut DagGraph,
    state: &mut RunState,
    prop: &str,
    prefix: &str,
    sg: &str,
    rank: i64,
) {
    let prev = if prop == "borderLeft" {
        let list = &graph.node(sg).border_left;
        if rank > 0 {
            list.get((rank - 1) as usize).cloned().flatten()
        } else {
            None
        }
    } else {
        let list = &graph.node(sg).border_right;
        if rank > 0 {
            list.get((rank - 1) as usize).cloned().flatten()
        } else {
            None
        }
    };
    let label = NodeLabel {
        width: 0.0,
        height: 0.0,
        rank: Some(rank as f64),
        border_type: Some(if prop == "borderLeft" {
            BorderType::BorderLeft
        } else {
            BorderType::BorderRight
        }),
        ..NodeLabel::default()
    };
    let curr = add_dummy_node(graph, state, DummyKind::Border, label, prefix);
    {
        let node = graph.node_mut(sg);
        let list = if prop == "borderLeft" {
            &mut node.border_left
        } else {
            &mut node.border_right
        };
        let idx = rank as usize;
        if idx >= list.len() {
            list.resize(idx + 1, None);
        }
        list[idx] = Some(curr.clone());
    }
    graph.set_parent(&curr, Some(sg));
    if let Some(prev) = prev {
        graph.set_edge(
            &prev,
            &curr,
            EdgeLabel {
                weight: Some(1.0),
                ..EdgeLabel::default()
            },
            None,
        );
    }
}

pub(crate) fn fixup_edge_label_coords(graph: &mut DagGraph) {
    for e in graph.edges() {
        let Some(label) = graph.edge_mut(&e) else {
            continue;
        };
        if label.x.is_none() {
            continue;
        }
        let pos = label.labelpos.clone().unwrap_or_default();
        let offset = label.labeloffset.unwrap_or(10.0);
        if pos == "l" || pos == "r" {
            let w = label.width.unwrap_or(0.0) - offset;
            label.width = Some(w);
        }
        let width = label.width.unwrap_or(0.0);
        match pos.as_str() {
            "l" => {
                label.x = Some(label.x.unwrap_or(0.0) - width / 2.0 - offset);
            }
            "r" => {
                label.x = Some(label.x.unwrap_or(0.0) + width / 2.0 + offset);
            }
            _ => {}
        }
    }
}

pub(crate) fn remove_border_nodes(graph: &mut DagGraph) {
    for v in graph.nodes() {
        if !graph.children(&v).is_empty() {
            let node = graph.node(&v).clone();
            let Some(t) = node.border_top.as_ref().and_then(|n| graph.node_opt(n)) else {
                continue;
            };
            let Some(b) = node.border_bottom.as_ref().and_then(|n| graph.node_opt(n)) else {
                continue;
            };
            let l = node
                .border_left
                .iter()
                .rev()
                .flatten()
                .next()
                .and_then(|n| graph.node_opt(n));
            let r = node
                .border_right
                .iter()
                .rev()
                .flatten()
                .next()
                .and_then(|n| graph.node_opt(n));
            let (Some(l), Some(r)) = (l, r) else { continue };
            let (lx, ly) = (l.x.unwrap_or(0.0), l.y.unwrap_or(0.0));
            let (rx, ry) = (r.x.unwrap_or(0.0), r.y.unwrap_or(0.0));
            let (tx, ty) = (t.x.unwrap_or(0.0), t.y.unwrap_or(0.0));
            let (bx, by) = (b.x.unwrap_or(0.0), b.y.unwrap_or(0.0));
            let _ = (lx, tx, bx);
            let width = (rx - lx).abs();
            let height = (by - ty).abs();
            let node = graph.node_mut(&v);
            node.width = width;
            node.height = height;
            node.x = Some(lx + width / 2.0);
            node.y = Some(ty + height / 2.0);
            let _ = (ly, ry);
        }
    }
    for v in graph.nodes() {
        if graph.node(&v).dummy == Some(DummyKind::Border) {
            graph.remove_node(&v);
        }
    }
}

pub(crate) fn assign_node_intersects(graph: &mut DagGraph) {
    let legacy_ties = graph.graph.tie_keep_first;
    for e in graph.edges() {
        if e.v == e.w && !legacy_ties {
            continue;
        }
        let node_v = graph.node(&e.v).clone();
        let node_w = graph.node(&e.w).clone();
        let (p1, p2, has_points) = match graph.edge(&e).and_then(|l| l.points.clone()) {
            Some(points) if !points.is_empty() => (points[0], *points.last().unwrap(), true),
            _ => {
                let p1 = (node_w.x.unwrap_or(0.0), node_w.y.unwrap_or(0.0));
                let p2 = (node_v.x.unwrap_or(0.0), node_v.y.unwrap_or(0.0));
                (p1, p2, false)
            }
        };
        let start = intersect_rect(&node_v, p1);
        let end = intersect_rect(&node_w, p2);
        if let Some(label) = graph.edge_mut(&e) {
            let points = label.points.get_or_insert_with(Vec::new);
            if !has_points {
                points.clear();
            }
            points.insert(0, start);
            points.push(end);
        }
    }
}

pub(crate) fn reverse_points_for_reversed_edges(graph: &mut DagGraph) {
    for e in graph.edges() {
        let Some(label) = graph.edge_mut(&e) else {
            continue;
        };
        if label.reversed {
            if let Some(points) = label.points.as_mut() {
                points.reverse();
            }
        }
    }
}
