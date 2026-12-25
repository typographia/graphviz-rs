//! Crossing minimization ordering stage (barycenter, constraints, sorting).
use super::graph::{DagGraph, EdgeLabel, NodeLabel, js_order};
use super::pipeline::{RunState, build_layer_matrix, max_rank, range_i};
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Relationship {
    InEdges,
    OutEdges,
}

#[derive(Clone, Debug, Default)]
struct BaryEntry {
    v: String,
    barycenter: Option<f64>,
    weight: Option<f64>,
}

#[derive(Clone, Debug)]
struct ResolvedEntry {
    vs: Vec<String>,
    i: usize,
    barycenter: Option<f64>,
    weight: Option<f64>,
}

#[derive(Clone, Debug, Default)]
struct SubResult {
    vs: Vec<String>,
    barycenter: Option<f64>,
    weight: Option<f64>,
    used_bias: bool,
}

pub(crate) fn order(graph: &mut DagGraph, state: &mut RunState) {
    let max_rank_f = max_rank(graph);
    let max_rank_i = if max_rank_f.is_finite() && max_rank_f >= 0.0 {
        max_rank_f as i64
    } else {
        -1
    };
    let down_ranks = range_i(1, max_rank_i + 1, 1);
    let up_ranks = range_i(max_rank_i - 1, -1, -1);
    let mut down_layer_graphs =
        build_layer_graphs(graph, &down_ranks, Relationship::InEdges, state);
    let mut up_layer_graphs = build_layer_graphs(graph, &up_ranks, Relationship::OutEdges, state);

    let tie_keep_first = graph.graph.tie_keep_first;
    let mut layering = init_order(graph);
    assign_order(graph, &layering);
    let mut best_cc = f64::INFINITY;
    let mut best: Vec<Vec<String>> = layering.clone();
    let mut last_best: i64 = 0;
    let mut i: i64 = 0;
    while last_best < 4 {
        let mut cg = DagGraph::new(true, false, false);
        let switch_bias = i % 4 >= 2;
        if i % 2 == 1 {
            sweep_layer_graphs(
                &mut down_layer_graphs,
                switch_bias,
                tie_keep_first,
                graph,
                &mut cg,
            );
        } else {
            sweep_layer_graphs(
                &mut up_layer_graphs,
                switch_bias,
                tie_keep_first,
                graph,
                &mut cg,
            );
        }
        layering = build_layer_matrix(graph);
        let cc = cross_count(graph, &layering);
        if cc < best_cc {
            last_best = 0;
            best = layering.clone();
            best_cc = cc;
        } else if cc == best_cc && !tie_keep_first {
            best = layering.clone();
        }
        i += 1;
        last_best += 1;
    }
    assign_order(graph, &best);
}

fn sweep_layer_graphs(
    layer_graphs: &mut [DagGraph],
    switch_bias: bool,
    tie_keep_first: bool,
    main: &mut DagGraph,
    cg: &mut DagGraph,
) {
    let mut bias_right = if tie_keep_first { switch_bias } else { true };
    for lg in layer_graphs.iter_mut() {
        // Shared-label semantics: layer graph node orders mirror the main graph.
        for v in lg.nodes() {
            let ord = main.node_opt(&v).and_then(|n| n.order);
            let overwritten = lg
                .node_opt(&v)
                .map(|n| n.bl_proxy.is_some() || n.br_proxy.is_some())
                .unwrap_or(false);
            if !overwritten {
                lg.node_mut(&v).order = ord;
            }
        }
        let root = lg.graph.layer_root.clone().unwrap_or_default();
        let res = sort_subgraph(lg, &root, cg, bias_right, tie_keep_first);
        if !tie_keep_first && switch_bias && res.used_bias {
            bias_right = !bias_right;
        }
        for (idx, v) in res.vs.iter().enumerate() {
            let overwritten = lg
                .node_opt(v)
                .map(|n| n.bl_proxy.is_some() || n.br_proxy.is_some())
                .unwrap_or(false);
            if lg.has_node(v) {
                lg.node_mut(v).order = Some(idx as f64);
            }
            if !overwritten && main.has_node(v) {
                main.node_mut(v).order = Some(idx as f64);
            }
        }
        add_subgraph_constraints(lg, cg, &res.vs);
    }
}

fn build_layer_graphs(
    graph: &DagGraph,
    ranks: &[i64],
    relationship: Relationship,
    state: &mut RunState,
) -> Vec<DagGraph> {
    let mut nodes_by_rank: BTreeMap<i64, Vec<String>> = BTreeMap::new();
    for v in graph.nodes() {
        let node = graph.node(&v);
        if let Some(rank) = node.rank {
            let r = rank as i64;
            nodes_by_rank.entry(r).or_default().push(v.clone());
        }
        if let (Some(min_r), Some(max_r)) = (node.min_rank, node.max_rank) {
            let min_i = min_r as i64;
            let max_i = max_r as i64;
            let node_rank = node.rank.map(|r| r as i64);
            for r in min_i..=max_i {
                if Some(r) != node_rank {
                    nodes_by_rank.entry(r).or_default().push(v.clone());
                }
            }
        }
    }
    ranks
        .iter()
        .map(|&rank| {
            let list = nodes_by_rank.get(&rank).cloned().unwrap_or_default();
            build_layer_graph(graph, rank, relationship, list, state)
        })
        .collect()
}

fn build_layer_graph(
    graph: &DagGraph,
    rank: i64,
    relationship: Relationship,
    nodes_with_rank: Vec<String>,
    state: &mut RunState,
) -> DagGraph {
    let root = loop {
        let candidate = state.unique_id("_root");
        if !graph.has_node(&candidate) {
            break candidate;
        }
    };
    let mut result = DagGraph::new(true, false, true);
    result.graph.layer_root = Some(root.clone());
    for v in nodes_with_rank {
        let node = graph.node(&v);
        let in_range = node.rank.map(|r| r as i64 == rank).unwrap_or(false)
            || match (node.min_rank, node.max_rank) {
                (Some(min_r), Some(max_r)) => min_r <= rank as f64 && rank as f64 <= max_r,
                _ => false,
            };
        if !in_range {
            continue;
        }
        if !result.has_node(&v) {
            result.set_node(&v, node.clone());
        }
        let parent = graph.parent(&v);
        let pname = parent.clone().unwrap_or_else(|| root.clone());
        if !result.has_node(&pname) {
            let label = if let Some(p) = &parent {
                graph.node(p).clone()
            } else {
                NodeLabel::default()
            };
            result.set_node(&pname, label);
        }
        result.set_parent(&v, Some(&pname));
        let edges = match relationship {
            Relationship::InEdges => graph.in_edges(&v),
            Relationship::OutEdges => graph.out_edges(&v),
        };
        for e in edges {
            let u = if e.v == v { e.w.clone() } else { e.v.clone() };
            let existing = result.edge_by(&u, &v).and_then(|l| l.weight).unwrap_or(0.0);
            let add = graph.edge(&e).and_then(|l| l.weight).unwrap_or(0.0);
            result.set_edge(
                &u,
                &v,
                EdgeLabel {
                    weight: Some(existing + add),
                    ..EdgeLabel::default()
                },
                None,
            );
        }
        if node.min_rank.is_some() {
            let idx = rank as usize;
            let bl = node.border_left.get(idx).cloned().flatten();
            let br = node.border_right.get(idx).cloned().flatten();
            result.set_node(
                &v,
                NodeLabel {
                    bl_proxy: bl,
                    br_proxy: br,
                    ..NodeLabel::default()
                },
            );
        }
    }
    result
}

fn init_order(graph: &DagGraph) -> Vec<Vec<String>> {
    let mut visited: HashMap<String, bool> = HashMap::new();
    let simple_nodes: Vec<String> = graph
        .nodes()
        .into_iter()
        .filter(|v| graph.children(v).is_empty())
        .collect();
    let mut ranks: Vec<f64> = simple_nodes
        .iter()
        .map(|v| graph.node(v).rank.unwrap_or(f64::NAN))
        .collect();
    let max_rank_val = if ranks.is_empty() {
        return Vec::new();
    } else {
        let mut m = f64::NEG_INFINITY;
        for r in &ranks {
            if *r > m {
                m = *r;
            }
        }
        m
    };
    let layer_count = if max_rank_val.is_finite() && max_rank_val >= 0.0 {
        max_rank_val as usize + 1
    } else {
        0
    };
    let mut layers: Vec<Vec<String>> = vec![Vec::new(); layer_count];
    fn dfs(
        graph: &DagGraph,
        v: &str,
        visited: &mut HashMap<String, bool>,
        layers: &mut Vec<Vec<String>>,
    ) {
        if visited.contains_key(v) {
            return;
        }
        visited.insert(v.to_string(), true);
        let node = graph.node(v);
        if let Some(rank) = node.rank {
            let ri = rank as usize;
            if ri < layers.len() {
                layers[ri].push(v.to_string());
            }
        }
        let successors = graph.successors(v);
        for s in successors {
            dfs(graph, &s, visited, layers);
        }
    }
    let mut ordered_vs = simple_nodes;
    ranks.clear();
    ordered_vs.sort_by(|a, b| {
        let ra = graph.node(a).rank.unwrap_or(0.0);
        let rb = graph.node(b).rank.unwrap_or(0.0);
        ra.partial_cmp(&rb).unwrap_or(std::cmp::Ordering::Equal)
    });
    for v in ordered_vs {
        dfs(graph, &v, &mut visited, &mut layers);
    }
    layers
}

fn assign_order(graph: &mut DagGraph, layering: &[Vec<String>]) {
    for layer in layering {
        for (i, v) in layer.iter().enumerate() {
            if graph.has_node(v) {
                graph.node_mut(v).order = Some(i as f64);
            }
        }
    }
}

fn cross_count(graph: &DagGraph, layering: &[Vec<String>]) -> f64 {
    let mut cc = 0.0;
    for i in 1..layering.len() {
        cc += two_layer_cross_count(graph, &layering[i - 1], &layering[i]);
    }
    cc
}

#[derive(Clone, Copy)]
struct SouthEntry {
    pos: usize,
    weight: f64,
}

fn two_layer_cross_count(graph: &DagGraph, north: &[String], south: &[String]) -> f64 {
    let mut south_pos: HashMap<&str, usize> = HashMap::new();
    for (i, v) in south.iter().enumerate() {
        south_pos.insert(v.as_str(), i);
    }
    let mut entries: Vec<SouthEntry> = Vec::new();
    for v in north {
        let mut local: Vec<SouthEntry> = graph
            .out_edges(v)
            .into_iter()
            .filter_map(|e| {
                let pos = *south_pos.get(e.w.as_str())?;
                let weight = graph.edge(&e).and_then(|l| l.weight).unwrap_or(0.0);
                Some(SouthEntry { pos, weight })
            })
            .collect();
        local.sort_by_key(|e| e.pos);
        entries.extend(local);
    }
    let mut first_index: usize = 1;
    while first_index < south.len() {
        first_index <<= 1;
    }
    let tree_size = 2 * first_index - 1;
    first_index -= 1;
    let mut tree = vec![0.0_f64; tree_size.max(1)];
    let mut cc = 0.0;
    for entry in entries {
        let mut index = entry.pos + first_index;
        if index >= tree.len() {
            continue;
        }
        tree[index] += entry.weight;
        let mut weight_sum = 0.0;
        while index > 0 {
            if index % 2 == 1 && index + 1 < tree.len() {
                weight_sum += tree[index + 1];
            }
            index = (index - 1) >> 1;
            tree[index] += entry.weight;
        }
        cc += entry.weight * weight_sum;
    }
    cc
}

fn barycenter(graph: &DagGraph, movable: &[String]) -> Vec<BaryEntry> {
    movable
        .iter()
        .map(|v| {
            let in_edges = graph.in_edges(v);
            if in_edges.is_empty() {
                BaryEntry {
                    v: v.clone(),
                    barycenter: None,
                    weight: None,
                }
            } else {
                let mut sum = 0.0;
                let mut weight = 0.0;
                for e in in_edges {
                    let ew = graph.edge(&e).and_then(|l| l.weight).unwrap_or(0.0);
                    let order = graph.node(&e.v).order.unwrap_or(0.0);
                    sum += ew * order;
                    weight += ew;
                }
                BaryEntry {
                    v: v.clone(),
                    barycenter: Some(sum / weight),
                    weight: Some(weight),
                }
            }
        })
        .collect()
}

fn sort_subgraph(
    graph: &DagGraph,
    v: &str,
    constraint_graph: &DagGraph,
    bias_right: bool,
    tie_keep_first: bool,
) -> SubResult {
    let mut movable = graph.children(v);
    let node = graph.node_opt(v);
    let bl = node.and_then(|n| n.bl_proxy.clone());
    let br = node.and_then(|n| n.br_proxy.clone());
    let mut subgraphs: HashMap<String, SubResult> = HashMap::new();
    if bl.is_some() {
        movable.retain(|w| Some(w) != bl.as_ref() && Some(w) != br.as_ref());
    }
    let mut barycenters = barycenter(graph, &movable);
    for entry in barycenters.iter_mut() {
        if !graph.children(&entry.v).is_empty() {
            let sub = sort_subgraph(
                graph,
                &entry.v,
                constraint_graph,
                bias_right,
                tie_keep_first,
            );
            if sub.barycenter.is_some() {
                merge_barycenters(entry, &sub);
            }
            subgraphs.insert(entry.v.clone(), sub);
        }
    }
    let mut entries = resolve_conflicts(&barycenters, constraint_graph);
    expand_subgraphs(&mut entries, &subgraphs);
    let mut reversed_pairs: Vec<(String, ResolvedEntry)> = Vec::new();
    let mut used_bias = false;
    let mut i: isize = 0;
    while !tie_keep_first && i >= 0 && (i as usize) < entries.len() {
        let mut j: isize = i + 1;
        while j >= 0 && (j as usize) < entries.len() {
            let iu = i as usize;
            let ju = j as usize;
            let bc_i_truthy = entries[iu]
                .barycenter
                .map(|b| b != 0.0 && !b.is_nan())
                .unwrap_or(false);
            let bc_j_truthy = entries[ju]
                .barycenter
                .map(|b| b != 0.0 && !b.is_nan())
                .unwrap_or(false);
            if !bc_i_truthy || !bc_j_truthy {
                j += 1;
                continue;
            }
            if entries[iu].barycenter == entries[ju].barycenter {
                let name_i = entries[iu].vs.first().cloned().unwrap_or_default();
                let name_j = entries[ju].vs.first().cloned().unwrap_or_default();
                let node_i = graph.node_opt(&name_i);
                let node_j = graph.node_opt(&name_j);
                let same_dummy_edge = match (node_i, node_j) {
                    (Some(ni), Some(nj)) => {
                        ni.dummy == Some(super::graph::DummyKind::Edge)
                            && nj.dummy == Some(super::graph::DummyKind::Edge)
                            && ni.edge_obj.as_ref().map(|e| (&e.v, &e.w))
                                == nj.edge_obj.as_ref().map(|e| (&e.v, &e.w))
                    }
                    _ => false,
                };
                if same_dummy_edge {
                    let rev_i = node_i
                        .and_then(|n| n.edge_label.as_ref())
                        .map(|l| l.reversed)
                        .unwrap_or(false);
                    if rev_i {
                        reversed_pairs.push((name_j, entries[iu].clone()));
                        entries.remove(iu);
                        i -= 1;
                        break;
                    } else {
                        reversed_pairs.push((name_i, entries[ju].clone()));
                        entries.remove(ju);
                        // JS j-- then loop j++ => retry same index.
                        continue;
                    }
                } else {
                    used_bias = true;
                }
            }
            j += 1;
        }
        i += 1;
    }
    let mut result = sort_entries(entries, &reversed_pairs, bias_right);
    if let (Some(bl), Some(br)) = (bl, br) {
        let mut vs: Vec<String> = Vec::with_capacity(result.vs.len() + 2);
        vs.push(bl.clone());
        vs.extend(result.vs.iter().cloned());
        vs.push(br.clone());
        result.vs = vs;
        let bl_preds = graph.predecessors(&bl);
        if !bl_preds.is_empty() {
            let bl_pred = graph.node(&bl_preds[0]).order.unwrap_or(0.0);
            let br_preds = graph.predecessors(&br);
            let br_pred = br_preds
                .first()
                .and_then(|n| graph.node_opt(n))
                .and_then(|n| n.order)
                .unwrap_or(0.0);
            if result.barycenter.is_none() {
                result.barycenter = Some(0.0);
                result.weight = Some(0.0);
            }
            let bc = result.barycenter.unwrap_or(0.0);
            let w = result.weight.unwrap_or(0.0);
            result.barycenter = Some((bc * w + bl_pred + br_pred) / (w + 2.0));
            result.weight = Some(w + 2.0);
        }
    }
    result.used_bias = used_bias;
    result
}

fn expand_subgraphs(entries: &mut [ResolvedEntry], subgraphs: &HashMap<String, SubResult>) {
    for entry in entries.iter_mut() {
        let mut new_vs = Vec::new();
        for v in entry.vs.drain(..) {
            if let Some(sub) = subgraphs.get(&v) {
                new_vs.extend(sub.vs.iter().cloned());
            } else {
                new_vs.push(v);
            }
        }
        entry.vs = new_vs;
    }
}

fn merge_barycenters(target: &mut BaryEntry, other: &SubResult) {
    if target.barycenter.is_some() {
        let tw = target.weight.unwrap_or(0.0);
        let ow = other.weight.unwrap_or(0.0);
        let tb = target.barycenter.unwrap_or(0.0);
        let ob = other.barycenter.unwrap_or(0.0);
        target.barycenter = Some((tb * tw + ob * ow) / (tw + ow));
        target.weight = Some(tw + ow);
    } else {
        target.barycenter = other.barycenter;
        target.weight = other.weight;
    }
}

struct MappedEntry {
    indegree: i64,
    in_entries: Vec<usize>,
    out_entries: Vec<usize>,
    vs: Vec<String>,
    i: usize,
    barycenter: Option<f64>,
    weight: Option<f64>,
    merged: bool,
}

fn resolve_conflicts(entries: &[BaryEntry], constraint_graph: &DagGraph) -> Vec<ResolvedEntry> {
    let mut mapped: Vec<MappedEntry> = Vec::with_capacity(entries.len());
    let mut name_to_idx: HashMap<String, usize> = HashMap::new();
    for (i, entry) in entries.iter().enumerate() {
        let idx = mapped.len();
        mapped.push(MappedEntry {
            indegree: 0,
            in_entries: Vec::new(),
            out_entries: Vec::new(),
            vs: vec![entry.v.clone()],
            i,
            barycenter: entry.barycenter,
            weight: entry.weight,
            merged: false,
        });
        name_to_idx.insert(entry.v.clone(), idx);
    }
    for e in constraint_graph.edges() {
        if let (Some(&vi), Some(&wi)) = (name_to_idx.get(&e.v), name_to_idx.get(&e.w)) {
            mapped[wi].indegree += 1;
            mapped[vi].out_entries.push(wi);
        }
    }
    let mut ordered_items: Vec<(String, usize)> = entries
        .iter()
        .enumerate()
        .map(|(i, e)| (e.v.clone(), i))
        .collect();
    ordered_items = js_order(ordered_items.into_iter().collect())
        .into_iter()
        .map(|name| {
            let idx = *name_to_idx.get(&name).unwrap();
            (name, idx)
        })
        .collect();
    // Determine sourceSet in Object.values(mappedEntries) order.
    let mut source_set: Vec<usize> = ordered_items
        .into_iter()
        .filter(|(_, idx)| mapped[*idx].indegree == 0)
        .map(|(_, idx)| idx)
        .collect();
    let mut order_entries: Vec<usize> = Vec::new();
    while let Some(e_idx) = source_set.pop() {
        order_entries.push(e_idx);
        let in_list = mapped[e_idx].in_entries.clone();
        for u_idx in in_list.into_iter().rev() {
            if mapped[u_idx].merged {
                continue;
            }
            let should_merge = mapped[u_idx].barycenter.is_none()
                || mapped[e_idx].barycenter.is_none()
                || mapped[u_idx].barycenter.unwrap_or(0.0)
                    >= mapped[e_idx].barycenter.unwrap_or(0.0);
            if should_merge {
                merge_entries(&mut mapped, e_idx, u_idx);
            }
        }
        let out_list = mapped[e_idx].out_entries.clone();
        for w_idx in out_list {
            mapped[w_idx].in_entries.push(e_idx);
            mapped[w_idx].indegree -= 1;
            if mapped[w_idx].indegree == 0 {
                source_set.push(w_idx);
            }
        }
    }
    order_entries
        .into_iter()
        .filter(|&idx| !mapped[idx].merged)
        .map(|idx| {
            let m = &mapped[idx];
            ResolvedEntry {
                vs: m.vs.clone(),
                i: m.i,
                barycenter: m.barycenter,
                weight: m.weight,
            }
        })
        .collect()
}

fn merge_entries(mapped: &mut [MappedEntry], target_idx: usize, source_idx: usize) {
    let mut sum = 0.0;
    let mut weight = 0.0;
    let (t_bary, t_weight, t_vs, t_i) = {
        let t = &mapped[target_idx];
        (t.barycenter, t.weight, t.vs.clone(), t.i)
    };
    if t_weight.map(|w| w != 0.0 && !w.is_nan()).unwrap_or(false) {
        sum += t_bary.unwrap_or(0.0) * t_weight.unwrap_or(0.0);
        weight += t_weight.unwrap_or(0.0);
    }
    let (s_bary, s_weight, s_vs, s_i) = {
        let s = &mapped[source_idx];
        (s.barycenter, s.weight, s.vs.clone(), s.i)
    };
    if s_weight.map(|w| w != 0.0 && !w.is_nan()).unwrap_or(false) {
        sum += s_bary.unwrap_or(0.0) * s_weight.unwrap_or(0.0);
        weight += s_weight.unwrap_or(0.0);
    }
    let mut new_vs = s_vs;
    new_vs.extend(t_vs);
    let t = &mut mapped[target_idx];
    t.vs = new_vs;
    t.barycenter = Some(sum / weight);
    t.weight = Some(weight);
    t.i = s_i.min(t_i);
    mapped[source_idx].merged = true;
}

fn consume_unsortable(
    vs: &mut Vec<Vec<String>>,
    unsortable: &mut Vec<ResolvedEntry>,
    mut index: usize,
) -> usize {
    while let Some(last) = unsortable.last() {
        if last.i <= index {
            let last = unsortable.pop().unwrap();
            vs.push(last.vs);
            index += 1;
        } else {
            break;
        }
    }
    index
}

fn sort_entries(
    entries: Vec<ResolvedEntry>,
    reversed_pairs: &[(String, ResolvedEntry)],
    bias_right: bool,
) -> SubResult {
    let mut sortable: Vec<ResolvedEntry> = Vec::new();
    let mut unsortable: Vec<ResolvedEntry> = Vec::new();
    for entry in entries {
        if entry.barycenter.is_some() {
            sortable.push(entry);
        } else {
            unsortable.push(entry);
        }
    }
    unsortable.sort_by_key(|a| std::cmp::Reverse(a.i));
    let mut vs: Vec<Vec<String>> = Vec::new();
    let mut sum = 0.0;
    let mut weight = 0.0;
    sortable.sort_by(|a, b| {
        let ab = a.barycenter.unwrap_or(0.0);
        let bb = b.barycenter.unwrap_or(0.0);
        match ab.partial_cmp(&bb) {
            Some(std::cmp::Ordering::Less) => std::cmp::Ordering::Less,
            Some(std::cmp::Ordering::Greater) => std::cmp::Ordering::Greater,
            _ => {
                if bias_right {
                    b.i.cmp(&a.i)
                } else {
                    a.i.cmp(&b.i)
                }
            }
        }
    });
    for (key, value) in reversed_pairs {
        let key_index = sortable
            .iter()
            .position(|entry| entry.vs.first() == Some(key));
        match key_index {
            Some(idx) => sortable.insert(idx + 1, value.clone()),
            None => sortable.insert(0, value.clone()),
        }
    }
    let mut vs_index = 0usize;
    vs_index = consume_unsortable(&mut vs, &mut unsortable, vs_index);
    for entry in sortable {
        vs_index += entry.vs.len();
        vs.push(entry.vs.clone());
        sum += entry.barycenter.unwrap_or(0.0) * entry.weight.unwrap_or(0.0);
        weight += entry.weight.unwrap_or(0.0);
        vs_index = consume_unsortable(&mut vs, &mut unsortable, vs_index);
    }
    let mut result = SubResult {
        vs: vs.into_iter().flatten().collect(),
        barycenter: None,
        weight: None,
        used_bias: false,
    };
    if weight != 0.0 && !weight.is_nan() {
        result.barycenter = Some(sum / weight);
        result.weight = Some(weight);
    }
    result
}

fn add_subgraph_constraints(graph: &DagGraph, cg: &mut DagGraph, vs: &[String]) {
    let mut prev: HashMap<String, String> = HashMap::new();
    let mut root_prev: Option<String> = None;
    for v in vs {
        let mut child = graph.parent(v);
        while let Some(child_name) = child {
            let parent = graph.parent(&child_name);
            let prev_child;
            if let Some(p) = parent.clone() {
                prev_child = prev.get(&p).cloned();
                prev.insert(p.clone(), child_name.clone());
            } else {
                prev_child = root_prev.clone();
                root_prev = Some(child_name.clone());
            }
            if let Some(pc) = prev_child {
                if pc != child_name {
                    cg.set_edge(&pc, &child_name, EdgeLabel::default(), None);
                    return;
                }
            }
            child = parent;
        }
    }
}
