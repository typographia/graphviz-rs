//! Brandes-Koepf horizontal coordinate assignment and y positioning.
use super::graph::{BorderType, DagGraph, DummyKind, EdgeLabel, NodeLabel};
use super::pipeline::{as_non_compound_graph, build_layer_matrix};
use std::collections::{HashMap, HashSet};

type Conflicts = HashMap<String, HashSet<String>>;
type PositionMap = HashMap<String, f64>;

struct AlignmentResult {
    root: HashMap<String, String>,
    align: HashMap<String, String>,
}

pub(crate) fn position(graph: &mut DagGraph) {
    let mut nc = as_non_compound_graph(graph);
    position_y(&mut nc);
    let xs = position_x(&nc);
    for (v, x) in xs {
        if nc.has_node(&v) {
            nc.node_mut(&v).x = Some(x);
        }
    }
    for v in nc.nodes() {
        let n = nc.node(&v).clone();
        if graph.has_node(&v) {
            let gnode = graph.node_mut(&v);
            gnode.x = n.x;
            gnode.y = n.y;
        }
    }
}

fn position_y(graph: &mut DagGraph) {
    let layering = build_layer_matrix(graph);
    let rank_sep = graph.graph.ranksep.unwrap_or(0.0);
    let rank_align = graph.graph.rankalign.clone();
    let mut prev_y = 0.0;
    for layer in layering {
        let mut max_height: f64 = 0.0;
        for v in &layer {
            let h = graph.node(v).height;
            if h > max_height {
                max_height = h;
            }
        }
        for v in &layer {
            let node = graph.node_mut(v);
            let h = node.height;
            node.y = Some(if rank_align.as_deref() == Some("top") {
                prev_y + h / 2.0
            } else if rank_align.as_deref() == Some("bottom") {
                prev_y + max_height - h / 2.0
            } else {
                prev_y + max_height / 2.0
            });
        }
        prev_y += max_height + rank_sep;
    }
}

fn find_type1_conflicts(graph: &DagGraph, layering: &[Vec<String>]) -> Conflicts {
    let mut conflicts: Conflicts = HashMap::new();
    fn find_other(graph: &DagGraph, v: &str) -> Option<String> {
        if graph.node(v).dummy.is_some() {
            let preds = graph.predecessors(v);
            for u in preds {
                if graph.node(&u).dummy.is_some() {
                    return Some(u);
                }
            }
        }
        None
    }
    for i in 1..layering.len() {
        let prev_layer = &layering[i - 1];
        let layer = &layering[i];
        let mut k0: i64 = 0;
        let mut scan_pos = 0usize;
        let prev_layer_length = prev_layer.len() as i64;
        let last_node = layer.last().cloned();
        for (idx, v) in layer.iter().enumerate() {
            let w = find_other(graph, v);
            let k1 = w
                .as_ref()
                .and_then(|w| graph.node(w).order)
                .map(|o| o as i64)
                .unwrap_or(prev_layer_length);
            if w.is_some() || Some(v) == last_node.as_ref() {
                for scan_node in &layer[scan_pos..=idx] {
                    for u in graph.predecessors(scan_node) {
                        let u_label = graph.node(&u);
                        let u_pos = u_label.order.unwrap_or(0.0) as i64;
                        if (u_pos < k0 || k1 < u_pos)
                            && !(u_label.dummy.is_some() && graph.node(scan_node).dummy.is_some())
                        {
                            add_conflict(&mut conflicts, &u, scan_node);
                        }
                    }
                }
                scan_pos = idx + 1;
                k0 = k1;
            }
        }
    }
    conflicts
}

fn find_type2_conflicts(graph: &DagGraph, layering: &[Vec<String>]) -> Conflicts {
    let mut conflicts: Conflicts = HashMap::new();
    fn scan(
        graph: &DagGraph,
        conflicts: &mut Conflicts,
        south: &[String],
        south_pos: usize,
        south_end: usize,
        prev_north_border: f64,
        next_north_border: f64,
    ) {
        for i in south_pos..south_end.min(south.len()) {
            let v = &south[i];
            if graph.node(v).dummy.is_some() {
                let preds = graph.predecessors(v);
                for u in preds {
                    let u_node = graph.node(&u);
                    if u_node.dummy.is_some() {
                        let order = u_node.order.unwrap_or(0.0);
                        if order < prev_north_border || order > next_north_border {
                            add_conflict(conflicts, &u, v);
                        }
                    }
                }
            }
        }
    }
    for i in 1..layering.len() {
        let north = &layering[i - 1];
        let south = &layering[i];
        let mut prev_north_pos: f64 = -1.0;
        let mut next_north_pos: f64 = -1.0;
        let mut south_pos = 0usize;
        let south_len = south.len();
        for (south_lookahead, v) in south.iter().enumerate() {
            if graph.node(v).dummy == Some(DummyKind::Border) {
                let predecessors = graph.predecessors(v);
                if !predecessors.is_empty() {
                    let first_pred = &predecessors[0];
                    next_north_pos = graph.node(first_pred).order.unwrap_or(0.0);
                    scan(
                        graph,
                        &mut conflicts,
                        south,
                        south_pos,
                        south_lookahead,
                        prev_north_pos,
                        next_north_pos,
                    );
                    south_pos = south_lookahead;
                    prev_north_pos = next_north_pos;
                }
            }
            scan(
                graph,
                &mut conflicts,
                south,
                south_pos,
                south_len,
                next_north_pos,
                north.len() as f64,
            );
        }
    }
    conflicts
}

fn add_conflict(conflicts: &mut Conflicts, v: &str, w: &str) {
    let (v, w) = if v > w { (w, v) } else { (v, w) };
    conflicts
        .entry(v.to_string())
        .or_default()
        .insert(w.to_string());
}

fn has_conflict(conflicts: &Conflicts, v: &str, w: &str) -> bool {
    let (v, w) = if v > w { (w, v) } else { (v, w) };
    conflicts.get(v).map(|s| s.contains(w)).unwrap_or(false)
}

fn vertical_alignment<F>(
    graph: &DagGraph,
    layering: &[Vec<String>],
    conflicts: &Conflicts,
    neighbor_fn: F,
) -> AlignmentResult
where
    F: Fn(&DagGraph, &str) -> Vec<String>,
{
    let mut root: HashMap<String, String> = HashMap::new();
    let mut align: HashMap<String, String> = HashMap::new();
    let mut pos: HashMap<String, usize> = HashMap::new();
    for layer in layering {
        for (order, v) in layer.iter().enumerate() {
            root.insert(v.clone(), v.clone());
            align.insert(v.clone(), v.clone());
            pos.insert(v.clone(), order);
        }
    }
    for layer in layering {
        let mut prev_idx: i64 = -1;
        for v in layer {
            let mut ws = neighbor_fn(graph, v);
            if !ws.is_empty() {
                ws.sort_by(|a, b| {
                    let pa = pos.get(a).copied().unwrap_or(0);
                    let pb = pos.get(b).copied().unwrap_or(0);
                    pa.cmp(&pb)
                });
                let mp = (ws.len() as f64 - 1.0) / 2.0;
                let start = mp.floor() as i64;
                let end = mp.ceil() as i64;
                for i in start..=end {
                    if i < 0 || i as usize >= ws.len() {
                        continue;
                    }
                    let w = &ws[i as usize];
                    let Some(&pos_w) = pos.get(w) else { continue };
                    if align.get(v).map(|s| s.as_str()) == Some(v.as_str())
                        && prev_idx < pos_w as i64
                        && !has_conflict(conflicts, v, w)
                    {
                        let root_w = root.get(w).cloned().unwrap_or_else(|| w.clone());
                        align.insert(w.clone(), v.clone());
                        root.insert(v.clone(), root_w.clone());
                        align.insert(v.clone(), root_w);
                        prev_idx = pos_w as i64;
                    }
                }
            }
        }
    }
    AlignmentResult { root, align }
}

fn sep(graph: &DagGraph, v: &str, w: &str, node_sep: f64, edge_sep: f64, reverse_sep: bool) -> f64 {
    let v_label = graph.node(v);
    let w_label = graph.node(w);
    let mut sum = 0.0;
    let mut delta: Option<f64> = None;
    sum += v_label.width / 2.0;
    if let Some(pos) = v_label.labelpos.as_deref() {
        match pos.to_lowercase().as_str() {
            "l" => delta = Some(-v_label.width / 2.0),
            "r" => delta = Some(v_label.width / 2.0),
            _ => {}
        }
    }
    if let Some(d) = delta {
        sum += if reverse_sep { d } else { -d };
    }
    sum += (if v_label.dummy.is_some() {
        edge_sep
    } else {
        node_sep
    }) / 2.0;
    sum += (if w_label.dummy.is_some() {
        edge_sep
    } else {
        node_sep
    }) / 2.0;
    sum += w_label.width / 2.0;
    let mut delta_w: Option<f64> = None;
    if let Some(pos) = w_label.labelpos.as_deref() {
        match pos.to_lowercase().as_str() {
            "l" => delta_w = Some(w_label.width / 2.0),
            "r" => delta_w = Some(-w_label.width / 2.0),
            _ => {}
        }
    }
    if let Some(d) = delta_w {
        sum += if reverse_sep { d } else { -d };
    }
    sum
}

fn build_block_graph(
    graph: &DagGraph,
    layering: &[Vec<String>],
    root: &HashMap<String, String>,
    reverse_sep: bool,
) -> DagGraph {
    let mut block_graph = DagGraph::new(true, false, false);
    let graph_label = &graph.graph;
    let node_sep = graph_label.nodesep.unwrap_or(50.0);
    let edge_sep = graph_label.edgesep.unwrap_or(20.0);
    for layer in layering {
        let mut u: Option<String> = None;
        for v in layer {
            let Some(v_root) = root.get(v).cloned() else {
                continue;
            };
            if !block_graph.has_node(&v_root) {
                block_graph.set_node(&v_root, NodeLabel::default());
            }
            if let Some(u_name) = &u {
                if let Some(u_root) = root.get(u_name).cloned() {
                    let prev_max = block_graph
                        .edge_by(&u_root, &v_root)
                        .map(|l| l.num)
                        .unwrap_or(0.0);
                    let sep_val = sep(graph, v, u_name, node_sep, edge_sep, reverse_sep);
                    block_graph.set_edge(
                        &u_root,
                        &v_root,
                        EdgeLabel {
                            num: sep_val.max(prev_max),
                            ..EdgeLabel::default()
                        },
                        None,
                    );
                }
            }
            u = Some(v.clone());
        }
    }
    block_graph
}

fn horizontal_compaction(
    graph: &DagGraph,
    layering: &[Vec<String>],
    root: &HashMap<String, String>,
    align: &HashMap<String, String>,
    reverse_sep: bool,
) -> PositionMap {
    let mut xs: PositionMap = HashMap::new();
    let block_graph = build_block_graph(graph, layering, root, reverse_sep);
    let border_type = if reverse_sep {
        BorderType::BorderLeft
    } else {
        BorderType::BorderRight
    };
    fn iterate<P, S>(block_graph: &DagGraph, xs: &mut PositionMap, set_xs: P, next_nodes: S)
    where
        P: Fn(&DagGraph, &mut PositionMap, &str),
        S: Fn(&DagGraph, &str) -> Vec<String>,
    {
        let mut stack: Vec<String> = block_graph.nodes();
        let mut visited: HashSet<String> = HashSet::new();
        let mut elem = stack.pop();
        while let Some(e) = elem {
            if visited.contains(&e) {
                set_xs(block_graph, xs, &e);
            } else {
                visited.insert(e.clone());
                stack.push(e.clone());
                for next in next_nodes(block_graph, &e) {
                    stack.push(next);
                }
            }
            elem = stack.pop();
        }
    }
    let pass1 = |bg: &DagGraph, xs: &mut PositionMap, elem: &str| {
        let in_edges = bg.in_edges(elem);
        if in_edges.is_empty() {
            xs.insert(elem.to_string(), 0.0);
        } else {
            let mut acc = 0.0_f64;
            for e in in_edges {
                let xs_v = xs.get(&e.v).copied().unwrap_or(0.0);
                let weight = bg.edge(&e).map(|l| l.num).unwrap_or(0.0);
                acc = acc.max(xs_v + weight);
            }
            xs.insert(elem.to_string(), acc);
        }
    };
    let pass2 = |bg: &DagGraph, xs: &mut PositionMap, elem: &str| {
        let out_edges = bg.out_edges(elem);
        let mut min = f64::INFINITY;
        for e in out_edges {
            let xs_w = xs.get(&e.w).copied().unwrap_or(0.0);
            let weight = bg.edge(&e).map(|l| l.num).unwrap_or(0.0);
            min = min.min(xs_w - weight);
        }
        let node = graph.node(elem);
        if min != f64::INFINITY && node.border_type != Some(border_type) {
            let current = xs.get(elem).copied().unwrap_or(0.0);
            xs.insert(elem.to_string(), current.max(min));
        }
    };
    iterate(&block_graph, &mut xs, pass1, |bg, elem| -> Vec<String> {
        bg.predecessors(elem)
    });
    iterate(&block_graph, &mut xs, pass2, |bg, elem| -> Vec<String> {
        bg.successors(elem)
    });
    for v in align.keys() {
        if let Some(root_v) = root.get(v) {
            let x = xs.get(root_v).copied().unwrap_or(0.0);
            xs.insert(v.clone(), x);
        }
    }
    xs
}

fn find_smallest_width_alignment(
    graph: &DagGraph,
    xss: &[(String, PositionMap)],
) -> (String, PositionMap) {
    let mut best_width = f64::INFINITY;
    let mut best_key = String::new();
    let mut best_map: PositionMap = HashMap::new();
    for (key, xs) in xss {
        let mut max = f64::NEG_INFINITY;
        let mut min = f64::INFINITY;
        for (v, x) in xs {
            let half_width = graph.node(v).width / 2.0;
            max = max.max(*x + half_width);
            min = min.min(*x - half_width);
        }
        let new_min = max - min;
        if new_min < best_width {
            best_width = new_min;
            best_key = key.clone();
            best_map = xs.clone();
        }
    }
    (best_key, best_map)
}

fn align_coordinates(
    xss: &mut [(String, PositionMap)],
    align_to_key: &str,
    align_to: &PositionMap,
) {
    let align_to_min = align_to.values().copied().fold(f64::INFINITY, f64::min);
    let align_to_max = align_to.values().copied().fold(f64::NEG_INFINITY, f64::max);
    for vert in ["u", "d"] {
        for horiz in ["l", "r"] {
            let alignment = format!("{vert}{horiz}");
            if alignment == align_to_key {
                continue;
            }
            let Some((_, xs)) = xss.iter_mut().find(|(k, _)| *k == alignment) else {
                continue;
            };
            let min_val = xs.values().copied().fold(f64::INFINITY, f64::min);
            let max_val = xs.values().copied().fold(f64::NEG_INFINITY, f64::max);
            let mut delta = align_to_min - min_val;
            if horiz != "l" {
                delta = align_to_max - max_val;
            }
            if delta != 0.0 {
                for val in xs.values_mut() {
                    *val += delta;
                }
            }
        }
    }
}

fn balance(xss: &[(String, PositionMap)], align: Option<&str>) -> PositionMap {
    let Some((_, ul_map)) = xss.iter().find(|(k, _)| k == "ul") else {
        return HashMap::new();
    };
    let mut result = PositionMap::new();
    for v in ul_map.keys() {
        if let Some(align_str) = align {
            let key = align_str.to_lowercase();
            if let Some((_, alignment)) = xss.iter().find(|(k, _)| *k == key) {
                if let Some(val) = alignment.get(v) {
                    result.insert(v.clone(), *val);
                    continue;
                }
            }
        }
        let mut xs: Vec<f64> = xss
            .iter()
            .map(|(_, map)| map.get(v).copied().unwrap_or(0.0))
            .collect();
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let x1 = xs.get(1).copied().unwrap_or(0.0);
        let x2 = xs.get(2).copied().unwrap_or(0.0);
        result.insert(v.clone(), (x1 + x2) / 2.0);
    }
    result
}

fn position_x(graph: &DagGraph) -> PositionMap {
    let layering = build_layer_matrix(graph);
    let mut conflicts = find_type1_conflicts(graph, &layering);
    for (v, set) in find_type2_conflicts(graph, &layering) {
        conflicts.entry(v).or_default().extend(set);
    }
    let mut xss: Vec<(String, PositionMap)> = Vec::new();
    for vert in ["u", "d"] {
        let base_layering: Vec<Vec<String>> = if vert == "u" {
            layering.clone()
        } else {
            layering.iter().rev().cloned().collect()
        };
        for horiz in ["l", "r"] {
            let adjusted_layering: Vec<Vec<String>> = if horiz == "r" {
                base_layering
                    .iter()
                    .map(|inner| inner.iter().rev().cloned().collect())
                    .collect()
            } else {
                base_layering.clone()
            };
            let neighbor_fn = |g: &DagGraph, v: &str| -> Vec<String> {
                if vert == "u" {
                    g.predecessors(v)
                } else {
                    g.successors(v)
                }
            };
            let align = vertical_alignment(graph, &adjusted_layering, &conflicts, neighbor_fn);
            let mut xs = horizontal_compaction(
                graph,
                &adjusted_layering,
                &align.root,
                &align.align,
                horiz == "r",
            );
            if horiz == "r" {
                for val in xs.values_mut() {
                    *val = -*val;
                }
            }
            xss.push((format!("{vert}{horiz}"), xs));
        }
    }
    let (smallest_key, smallest) = find_smallest_width_alignment(graph, &xss);
    align_coordinates(&mut xss, &smallest_key, &smallest);
    balance(&xss, graph.graph.align.as_deref())
}
