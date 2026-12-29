//! Shared cgraph <-> LayoutProblem/LayoutState adapter (T-053/T-065).
use drawing_ir::layout_bridge::{EngineValue, LayoutEngineOptions};
use drawing_ir::layout_problem::{
    ConstraintValue, LayoutEndpoint, LayoutProblem, LayoutSize, LayoutState, Point,
};

use crate::cgraph::model::{AttrCat, Edge as CEdge, Graph, GraphKind};
use crate::gvc::Engine;
use std::collections::BTreeMap;

fn spacing_in_points(engine: Engine) -> bool {
    #[cfg(feature = "layout-dagre")]
    {
        engine == Engine::Dagre
    }
    #[cfg(not(feature = "layout-dagre"))]
    {
        let _ = engine;
        false
    }
}

fn is_tala_engine(engine: Engine) -> bool {
    #[cfg(feature = "layout-tala")]
    {
        engine == Engine::Tala
    }
    #[cfg(not(feature = "layout-tala"))]
    {
        let _ = engine;
        false
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
enum LayoutObj {
    Node(usize),
    Cluster(u32),
}

fn layout_obj_parent(problem: &LayoutProblem, obj: LayoutObj) -> Option<LayoutObj> {
    match obj {
        LayoutObj::Node(n) => {
            let node = problem.nodes.get(n)?;
            if let Some(parent) = node.parent_node {
                Some(LayoutObj::Node(parent as usize))
            } else {
                node.parent.map(LayoutObj::Cluster)
            }
        }
        LayoutObj::Cluster(c) => problem
            .clusters
            .get(c as usize)
            .and_then(|cluster| cluster.parent)
            .map(LayoutObj::Cluster),
    }
}

fn layout_in_container(
    problem: &LayoutProblem,
    obj: LayoutObj,
    container: LayoutObj,
) -> Option<LayoutObj> {
    if obj == container {
        return Some(obj);
    }
    let mut cur = obj;
    for _ in 0..100 {
        let parent = layout_obj_parent(problem, cur)?;
        if parent == container {
            return Some(cur);
        }
        cur = parent;
    }
    None
}

fn layout_cluster_children(problem: &LayoutProblem, cluster: u32) -> Vec<LayoutObj> {
    let mut out = Vec::new();
    for (i, node) in problem.nodes.iter().enumerate() {
        if node.parent == Some(cluster) && node.parent_node.is_none() {
            out.push(LayoutObj::Node(i));
        }
    }
    for (i, child) in problem.clusters.iter().enumerate() {
        if i as u32 != cluster && child.parent == Some(cluster) {
            out.push(LayoutObj::Cluster(i as u32));
        }
    }
    out
}

fn layout_endpoint_obj(endpoint: LayoutEndpoint) -> LayoutObj {
    match endpoint {
        LayoutEndpoint::Node(i) => LayoutObj::Node(i as usize),
        LayoutEndpoint::Cluster(c) => LayoutObj::Cluster(c),
    }
}

fn layout_chain_head(problem: &LayoutProblem, container: u32) -> LayoutObj {
    let children = layout_cluster_children(problem, container);
    if children.is_empty() {
        return LayoutObj::Cluster(container);
    }
    let container_obj = LayoutObj::Cluster(container);
    let mut rank: BTreeMap<LayoutObj, i32> = BTreeMap::new();
    let mut chain_length: BTreeMap<LayoutObj, i32> = BTreeMap::new();
    for &child in &children {
        let mut is_head = true;
        for edge in &problem.edges {
            let src = layout_endpoint_obj(edge.source);
            let dst = layout_endpoint_obj(edge.target);
            if layout_in_container(problem, src, container_obj).is_some()
                && layout_in_container(problem, dst, child).is_some()
            {
                is_head = false;
                break;
            }
        }
        if !is_head {
            continue;
        }
        rank.insert(child, 1);
        chain_length.insert(child, 1);
        let mut queue = vec![child];
        let mut visited = std::collections::HashSet::new();
        while !queue.is_empty() {
            let curr = queue.remove(0);
            if !visited.insert(curr) {
                continue;
            }
            for edge in &problem.edges {
                let dst = layout_endpoint_obj(edge.target);
                let src = layout_endpoint_obj(edge.source);
                let dst_child = layout_in_container(problem, dst, container_obj);
                if dst_child == Some(curr) {
                    continue;
                }
                if let Some(dc) = dst_child
                    && layout_in_container(problem, src, curr).is_some()
                {
                    let new_rank = rank.get(&curr).copied().unwrap_or(0) + 1;
                    if new_rank > rank.get(&dc).copied().unwrap_or(0) {
                        rank.insert(dc, new_rank);
                        let cl = chain_length.entry(child).or_insert(0);
                        *cl = (*cl).max(new_rank);
                    }
                    queue.push(dc);
                }
            }
        }
    }
    let max_chain = children
        .iter()
        .filter_map(|c| chain_length.get(c))
        .copied()
        .max()
        .unwrap_or(0);
    let heads: Vec<LayoutObj> = children
        .iter()
        .filter(|&&c| {
            rank.get(&c).copied().unwrap_or(0) == 1
                && chain_length.get(&c).copied().unwrap_or(0) == max_chain
        })
        .copied()
        .collect();
    if !heads.is_empty() {
        heads[heads.len() / 2]
    } else {
        children[0]
    }
}

fn layout_chain_tail(problem: &LayoutProblem, container: u32) -> LayoutObj {
    let children = layout_cluster_children(problem, container);
    if children.is_empty() {
        return LayoutObj::Cluster(container);
    }
    let container_obj = LayoutObj::Cluster(container);
    let mut rank: BTreeMap<LayoutObj, i32> = BTreeMap::new();
    for &child in &children {
        let mut is_head = true;
        for edge in &problem.edges {
            let src = layout_endpoint_obj(edge.source);
            let dst = layout_endpoint_obj(edge.target);
            if layout_in_container(problem, src, container_obj).is_some()
                && layout_in_container(problem, dst, child).is_some()
            {
                is_head = false;
                break;
            }
        }
        if !is_head {
            continue;
        }
        rank.insert(child, 1);
        let mut queue = vec![child];
        let mut visited = std::collections::HashSet::new();
        while !queue.is_empty() {
            let curr = queue.remove(0);
            if !visited.insert(curr) {
                continue;
            }
            for edge in &problem.edges {
                let dst = layout_endpoint_obj(edge.target);
                let src = layout_endpoint_obj(edge.source);
                let dst_child = layout_in_container(problem, dst, container_obj);
                if dst_child == Some(curr) {
                    continue;
                }
                if let Some(dc) = dst_child
                    && layout_in_container(problem, src, curr).is_some()
                {
                    let new_rank = rank.get(&curr).copied().unwrap_or(0) + 1;
                    let old = rank.get(&dc).copied().unwrap_or(0);
                    rank.insert(dc, old.max(new_rank));
                    queue.push(dc);
                }
            }
        }
    }
    let max_rank = children
        .iter()
        .filter_map(|c| rank.get(c))
        .copied()
        .max()
        .unwrap_or(0);
    let tails: Vec<LayoutObj> = children
        .iter()
        .filter(|&&c| rank.get(&c).copied().unwrap_or(0) == max_rank)
        .copied()
        .collect();
    if !tails.is_empty() {
        tails[tails.len() / 2]
    } else {
        children[0]
    }
}

fn layout_resolve_endpoint(
    problem: &LayoutProblem,
    endpoint: LayoutEndpoint,
    use_tail: bool,
) -> Option<LayoutEndpoint> {
    let mut obj = layout_endpoint_obj(endpoint);
    let mut guard = 0usize;
    while let LayoutObj::Cluster(c) = obj {
        guard += 1;
        if guard > 100 {
            return None;
        }
        let next = if use_tail {
            layout_chain_tail(problem, c)
        } else {
            layout_chain_head(problem, c)
        };
        if next == obj {
            return None;
        }
        obj = next;
    }
    match obj {
        LayoutObj::Node(n) => Some(LayoutEndpoint::Node(n as u32)),
        LayoutObj::Cluster(_) => None,
    }
}

pub(crate) fn prepare_cgraph(
    engine: Engine,
    problem: &LayoutProblem,
    options: &LayoutEngineOptions,
    previous: Option<&LayoutState>,
) -> (Graph, Vec<Option<usize>>) {
    let mut graph = Graph::new(GraphKind::Digraph, "layout", false);
    for name in [
        "label",
        "width",
        "height",
        "pos",
        "pin",
        "ports",
        "tailport",
        "headport",
        "constraint",
        "minlen",
        "weight",
        "rank",
        "splines",
        "overlap",
        "fixedsize",
    ] {
        graph.declare_attr(&[], AttrCat::Node, name);
        graph.declare_attr(&[], AttrCat::Edge, name);
    }
    if previous.is_some() && is_tala_engine(engine) {
        graph.set_local_graph_attr(&[], "tala-continuity", "true", false);
    }
    if previous.is_some() && !is_tala_engine(engine) {
        // The force/layered experiments keep absolute previous
        // coordinates, so the scaffold must not translate the result to
        // the origin (TALA makes the same decision internally).
        graph.set_local_graph_attr(&[], "notranslate", "true", false);
    }
    graph.set_local_graph_attr(&[], "rankdir", options.rankdir.as_str(), false);
    let points = spacing_in_points(engine);
    let fixed_node_sizes = options
        .engine_specific
        .get("fixed_node_sizes")
        .is_some_and(|value| matches!(value, EngineValue::Bool(true)));
    let opt_value = |v: f64| {
        if points {
            format!("{v}")
        } else {
            format!("{}", v / 72.0)
        }
    };
    graph.set_local_graph_attr(&[], "nodesep", &opt_value(options.nodesep), false);
    graph.set_local_graph_attr(&[], "edgesep", &opt_value(options.edgesep), false);
    graph.set_local_graph_attr(&[], "ranksep", &opt_value(options.ranksep), false);
    let mut deferred_root_attrs: Vec<(String, String)> = Vec::new();
    for (key, value) in &options.engine_specific {
        let raw = match value {
            EngineValue::Bool(b) => b.to_string(),
            EngineValue::Int(i) => i.to_string(),
            EngineValue::Float(f) => f.to_string(),
            EngineValue::Str(s) => s.clone(),
        };
        if key.starts_with("grid-")
            || matches!(
                key.as_str(),
                "gap" | "horizontal-gap" | "vertical-gap" | "cell-label-pos"
            )
        {
            deferred_root_attrs.push((key.clone(), raw));
            continue;
        }
        graph.set_local_graph_attr(&[], key, &raw, false);
    }

    let mut cluster_paths: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (ci, cluster) in problem.clusters.iter().enumerate() {
        let parent_path = cluster
            .parent
            .and_then(|p| cluster_paths.get(&p))
            .cloned()
            .unwrap_or_default();
        let name = format!("cluster_{}", sanitize(&cluster.id));
        let idx = graph.append_subgraph(&parent_path, &name);
        let mut path = parent_path;
        path.push(idx);
        cluster_paths.insert(ci as u32, path);
    }
    // Publish labels and grid/track attrs only after the whole cluster tree
    // exists: cgraph snapshots a parent's default graph attrs when a child
    // subgraph is created, so setting a parent grid before creating its
    // descendants would leak row/column tracks into plain nested containers.
    for (ci, cluster) in problem.clusters.iter().enumerate() {
        let path = cluster_paths
            .get(&(ci as u32))
            .cloned()
            .unwrap_or_default();
        if let Some(label) = &cluster.label {
            graph.set_local_graph_attr(&path, "label", &label.text, false);
        }
        for (key, value) in &cluster.attrs {
            graph.set_local_graph_attr(&path, key, value, false);
        }
        if is_tala_engine(engine)
            && let Some(prev) = previous
            && prev.cluster_placed.get(ci).copied().unwrap_or(false)
        {
            let x = prev.cluster_x.get(ci).copied().unwrap_or(0.0);
            let y = prev.cluster_y.get(ci).copied().unwrap_or(0.0);
            let w = prev.cluster_width.get(ci).copied().unwrap_or(0.0);
            let h = prev.cluster_height.get(ci).copied().unwrap_or(0.0);
            graph.set_local_graph_attr(
                &path,
                "tala-prev-box",
                &format!("{} {} {} {}", x, y, x + w, y + h),
                false,
            );
        }
    }
    // Grid root attrs must not be snapshotted as default graph attrs into
    // nested cluster subgraphs; publish them after clusters are created.
    for (key, raw) in &deferred_root_attrs {
        graph.set_local_graph_attr(&[], key, raw, false);
    }

    let mut node_ids: Vec<Option<usize>> = vec![None; problem.nodes.len()];
    for (ni, node) in problem.nodes.iter().enumerate() {
        let parent_path = node
            .parent
            .and_then(|p| cluster_paths.get(&p))
            .cloned()
            .unwrap_or_default();
        let idx = graph.add_node(&parent_path, &node.id);
        node_ids[ni] = Some(idx);
        let attrs = &mut graph.node_mut(idx).attrs;
        if let Some(label) = &node.label {
            attrs.set("label", &label.text);
        }
        if node.width > 0.0 {
            attrs.set("width", &format!("{}", node.width / 72.0));
        }
        if node.height > 0.0 {
            attrs.set("height", &format!("{}", node.height / 72.0));
        }
        if fixed_node_sizes && (node.width > 0.0 || node.height > 0.0) {
            attrs.set("fixedsize", "true");
        }
        let ports = problem.node_ports(ni);
        if !ports.is_empty() {
            let ports = ports
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>()
                .join(",");
            attrs.set("ports", &ports);
        }
        if let Some(prev) = previous {
            let x = prev.node_x.get(ni).copied().unwrap_or(0.0);
            let y = prev.node_y.get(ni).copied().unwrap_or(0.0);
            attrs.set("pos", &pos_in_inches(x, y));
            if !is_tala_engine(engine) {
                attrs.set("pin", "true");
            }
        }
    }

    let mut edge_slots: Vec<Option<usize>> = vec![None; problem.edges.len()];
    for (ei, edge) in problem.edges.iter().enumerate() {
        let source = layout_resolve_endpoint(problem, edge.source, true);
        let target = layout_resolve_endpoint(problem, edge.target, false);
        let tail = match source {
            Some(LayoutEndpoint::Node(i)) => node_ids.get(i as usize).copied().flatten(),
            _ => None,
        };
        let head = match target {
            Some(LayoutEndpoint::Node(i)) => node_ids.get(i as usize).copied().flatten(),
            _ => None,
        };
        let (Some(tail), Some(head)) = (tail, head) else {
            continue;
        };
        let mut attrs = crate::cgraph::model::AttrList::default();
        if let Some(label) = &edge.label {
            attrs.set("label", &label.text);
            if label.width > 0.0 || label.height > 0.0 {
                attrs.set("width", &format!("{}", label.width));
                attrs.set("height", &format!("{}", label.height));
            }
        }
        attrs.set("labelpos", "c");
        attrs.set("labeloffset", "0");
        if let Some(port) = &edge.source_port {
            attrs.set("tailport", port);
        }
        if let Some(port) = &edge.target_port {
            attrs.set("headport", port);
        }
        for constraint in problem.edge_constraints(ei) {
            let value = match &constraint.value {
                ConstraintValue::Str(v) => v.clone(),
                ConstraintValue::Int(v) => v.to_string(),
                ConstraintValue::Float(v) => v.to_string(),
                ConstraintValue::Point(x, y) => format!("{x},{y}"),
            };
            attrs.set(&constraint.name, &value);
        }
        edge_slots[ei] = Some(graph.edges.len());
        graph.push_edge(CEdge {
            tail,
            head,
            key: edge.id.clone(),
            attrs,
        });
        if is_tala_engine(engine)
            && let Some(prev) = previous
        {
            let points = prev.edge_point_slice(ei);
            if points.len() >= 2
                && let Some(placed) = graph.edges.last_mut()
            {
                let route = points
                    .iter()
                    .map(|point| format!("{},{}", point.x, point.y))
                    .collect::<Vec<_>>()
                    .join(" ");
                placed.attrs.set("tala-prev-route", &route);
            }
        }
    }
    (graph, edge_slots)
}

pub(crate) fn publish_state(
    cgraph: &Graph,
    problem: &LayoutProblem,
    edge_slots: &[Option<usize>],
) -> LayoutState {
    let mut state = LayoutState::for_problem(problem);
    let mut node_lookup: BTreeMap<String, usize> = BTreeMap::new();
    for (idx, (id, _)) in cgraph.iter_nodes().enumerate() {
        node_lookup.insert(cgraph.node_name(id).to_string(), idx);
    }
    for (ni, node) in problem.nodes.iter().enumerate() {
        let Some(&node_id) = node_lookup.get(&node.id) else {
            continue;
        };
        let (x, y, width, height) =
            finite_position_from_node(cgraph, node_id, node.width, node.height);
        state.node_x[ni] = x;
        state.node_y[ni] = y;
        state.node_width[ni] = width;
        state.node_height[ni] = height;
        state.node_xlabel_pos[ni] = cgraph
            .layout
            .node_xlabel_pos
            .get(node_id)
            .and_then(|slot| *slot)
            .map(|(px, py)| Point::new(px, py));
    }

    for (ei, _edge) in problem.edges.iter().enumerate() {
        let Some(Some(edge_idx)) = edge_slots.get(ei).copied() else {
            continue;
        };
        let spline = cgraph
            .layout
            .splines
            .get(edge_idx)
            .and_then(|slot| slot.as_ref());
        let points = spline.map(spline_points).unwrap_or_default();
        let start = state.points.len();
        state.points.extend(points);
        state.edge_points[ei] = drawing_ir::CsrRange::new(start, state.points.len() - start);
        state.edge_label_pos[ei] = cgraph
            .layout
            .edge_label_pos
            .get(edge_idx)
            .and_then(|slot| *slot)
            .map(|(x, y)| Point::new(x, y));
        state.edge_head_label_pos[ei] = cgraph
            .layout
            .head_label_pos
            .get(edge_idx)
            .and_then(|slot| *slot)
            .map(|(x, y)| Point::new(x, y));
        state.edge_tail_label_pos[ei] = cgraph
            .layout
            .tail_label_pos
            .get(edge_idx)
            .and_then(|slot| *slot)
            .map(|(x, y)| Point::new(x, y));
        state.edge_xlabel_pos[ei] = cgraph
            .layout
            .edge_xlabel_pos
            .get(edge_idx)
            .and_then(|slot| *slot)
            .map(|(x, y)| Point::new(x, y));
    }

    let mut cluster_geoms_by_path: BTreeMap<Vec<usize>, _> = BTreeMap::new();
    for (geom_idx, geom) in cgraph.layout.clusters.iter().enumerate() {
        if let Some(path) = cgraph.layout.cluster_paths.get(geom_idx) {
            cluster_geoms_by_path.insert(path.clone(), geom);
        }
    }
    let mut path_by_id: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (ci, cluster) in problem.clusters.iter().enumerate() {
        let parent_path = cluster
            .parent
            .and_then(|p| path_by_id.get(&p.to_string()))
            .cloned()
            .unwrap_or_default();
        let name = format!("cluster_{}", sanitize(&cluster.id));
        let mut path = parent_path;
        if let Some(sub) = cgraph
            .subgraph(&path)
            .subgraphs
            .iter()
            .position(|s| s.name() == name)
        {
            path.push(sub);
        }
        path_by_id.insert(ci.to_string(), path.clone());
        if let Some(geom) = cluster_geoms_by_path.get(&path) {
            let ((x0, y0), (x1, y1)) = geom.bb;
            state.cluster_x[ci] = x0;
            state.cluster_y[ci] = y0;
            state.cluster_width[ci] = (x1 - x0).abs();
            state.cluster_height[ci] = (y1 - y0).abs();
            state.cluster_placed[ci] = true;
            state.cluster_path[ci] = Some(
                path.iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join("."),
            );
            state.cluster_label_pos[ci] = geom.label_pos.map(|(x, y)| Point::new(x, y));
            state.cluster_label_size[ci] = geom.label_dimen.map(|(w, h)| LayoutSize {
                width: w,
                height: h,
            });
        }
    }

    let bb = cgraph.layout.bb;
    let graph_size = graph_size_from_bb(bb, &state, !problem.nodes.is_empty());
    state.graph_width = graph_size.x;
    state.graph_height = graph_size.y;
    state
}

pub(crate) fn post_state_to_layout_state(
    problem: &LayoutProblem,
    post: &crate::layout::neato::postproc::PostState,
    cluster_paths: &[Vec<usize>],
    edge_slots: &[Option<usize>],
) -> LayoutState {
    let mut state = LayoutState::for_problem(problem);
    for (ni, node) in problem.nodes.iter().enumerate() {
        let Some(row) = post.nodes.get(ni) else {
            continue;
        };
        let (x, y, w, h) = if row.lw + row.rw > 0.0 && row.ht > 0.0 {
            let x0 = row.coord.0 - row.lw;
            let x1 = row.coord.0 + row.rw;
            let y0 = row.coord.1 - row.ht / 2.0;
            let y1 = row.coord.1 + row.ht / 2.0;
            (
                (x0 + x1) / 2.0,
                (y0 + y1) / 2.0,
                (x1 - x0).abs(),
                (y1 - y0).abs(),
            )
        } else {
            let width = row.width_in * 72.0;
            let height = row.height_in * 72.0;
            if width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0 {
                (row.coord.0, row.coord.1, width, height)
            } else {
                (row.coord.0, row.coord.1, node.width, node.height)
            }
        };
        state.node_x[ni] = x;
        state.node_y[ni] = y;
        state.node_width[ni] = w;
        state.node_height[ni] = h;
        state.node_xlabel_pos[ni] = row
            .xlabel
            .as_ref()
            .filter(|l| l.set)
            .map(|l| Point::new(l.pos.0, l.pos.1));
    }
    for (ei, _edge) in problem.edges.iter().enumerate() {
        let Some(Some(edge_idx)) = edge_slots.get(ei).copied() else {
            continue;
        };
        let Some(row) = post.edges.get(edge_idx) else {
            continue;
        };
        let points = row
            .spl
            .as_ref()
            .map(|list| bezier_points(list, ((0.0, 0.0), (0.0, 0.0))))
            .unwrap_or_default();
        let start = state.points.len();
        state.points.extend(points);
        state.edge_points[ei] = drawing_ir::CsrRange::new(start, state.points.len() - start);
        state.edge_label_pos[ei] = row.label.as_ref().map(|l| Point::new(l.pos.0, l.pos.1));
        state.edge_head_label_pos[ei] = row
            .head_label
            .as_ref()
            .map(|l| Point::new(l.pos.0, l.pos.1));
        state.edge_tail_label_pos[ei] = row
            .tail_label
            .as_ref()
            .map(|l| Point::new(l.pos.0, l.pos.1));
        state.edge_xlabel_pos[ei] = row
            .xlabel
            .as_ref()
            .filter(|l| l.set)
            .map(|l| Point::new(l.pos.0, l.pos.1));
    }
    let mut post_index_by_path: BTreeMap<Vec<usize>, usize> = BTreeMap::new();
    for (idx, path) in cluster_paths.iter().enumerate() {
        post_index_by_path.insert(path.clone(), idx);
    }
    let problem_paths = problem_cluster_paths(problem);
    for (ci, path) in problem_paths.iter().enumerate() {
        let geom = post_index_by_path
            .get(path)
            .and_then(|idx| post.graphs.get(idx + 1));
        if let Some(geom) = geom {
            let ((x0, y0), (x1, y1)) = geom.bb;
            state.cluster_x[ci] = x0;
            state.cluster_y[ci] = y0;
            state.cluster_width[ci] = (x1 - x0).abs();
            state.cluster_height[ci] = (y1 - y0).abs();
            state.cluster_placed[ci] = true;
            state.cluster_path[ci] = Some(
                path.iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join("."),
            );
            state.cluster_label_pos[ci] = geom.label.as_ref().map(|l| Point::new(l.pos.0, l.pos.1));
            state.cluster_label_size[ci] = geom.label.as_ref().map(|l| LayoutSize {
                width: l.dimen.0,
                height: l.dimen.1,
            });
        }
    }
    let bb = post
        .graphs
        .first()
        .map(|g| g.bb)
        .unwrap_or(((0.0, 0.0), (0.0, 0.0)));
    let graph_size = graph_size_from_bb(bb, &state, !problem.nodes.is_empty());
    state.graph_width = graph_size.x;
    state.graph_height = graph_size.y;
    state
}

fn graph_size_from_bb(bb: ((f64, f64), (f64, f64)), state: &LayoutState, has_nodes: bool) -> Point {
    let mut graph_size = Point::new((bb.1.0 - bb.0.0).abs(), (bb.1.1 - bb.0.1).abs());
    if !(graph_size.x.is_finite() && graph_size.y.is_finite()) {
        graph_size = Point::new(0.0, 0.0);
    }
    if graph_size.x == 0.0 && graph_size.y == 0.0 && has_nodes {
        let max_x = state
            .node_x
            .iter()
            .zip(&state.node_width)
            .map(|(x, w)| x + w / 2.0)
            .fold(0.0_f64, f64::max);
        let max_y = state
            .node_y
            .iter()
            .zip(&state.node_height)
            .map(|(y, h)| y + h / 2.0)
            .fold(0.0_f64, f64::max);
        graph_size = Point::new(max_x.max(0.0), max_y.max(0.0));
    }
    graph_size
}

fn pos_in_inches(x: f64, y: f64) -> String {
    format!("{},{}", x / 72.0, y / 72.0)
}

fn sanitize(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        out.push_str("cluster");
    }
    out
}

fn finite_position_from_node(
    graph: &Graph,
    node_id: usize,
    requested_width: f64,
    requested_height: f64,
) -> (f64, f64, f64, f64) {
    let geom = graph.layout.node_geom.get(node_id).and_then(|slot| *slot);
    if let Some(geom) = geom {
        let ((x0, y0), (x1, y1)) = geom.bb;
        let width = (x1 - x0).abs();
        let height = (y1 - y0).abs();
        if width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0 {
            return ((x0 + x1) / 2.0, (y0 + y1) / 2.0, width, height);
        }
    }
    let pos = graph
        .layout
        .pos
        .get(node_id)
        .and_then(|slot| *slot)
        .or_else(|| {
            graph
                .layout
                .pos_attr
                .get(node_id)
                .and_then(|slot| *slot)
                .map(|p| (p[0], p[1]))
        });
    let (x, y) = pos.unwrap_or((0.0, 0.0));
    let attr_width = graph
        .node(node_id)
        .attrs
        .get("width")
        .and_then(|v| v.trim().parse::<f64>().ok())
        .map(|v| v * 72.0)
        .filter(|v| v.is_finite() && *v > 0.0);
    let attr_height = graph
        .node(node_id)
        .attrs
        .get("height")
        .and_then(|v| v.trim().parse::<f64>().ok())
        .map(|v| v * 72.0)
        .filter(|v| v.is_finite() && *v > 0.0);
    (
        x,
        y,
        attr_width.unwrap_or(requested_width),
        attr_height.unwrap_or(requested_height),
    )
}

fn bezier_points(
    list: &[crate::cgraph::model::Bezier],
    bb: ((f64, f64), (f64, f64)),
) -> Vec<Point> {
    let mut points = Vec::new();
    for bezier in list {
        if bezier.list.is_empty() {
            points.push(Point::new(bezier.sp.0, bezier.sp.1));
            points.push(Point::new(bezier.ep.0, bezier.ep.1));
        } else {
            for (x, y) in &bezier.list {
                points.push(Point::new(*x, *y));
            }
        }
    }
    if points.is_empty() && list.is_empty() {
        let ((x0, y0), (x1, y1)) = bb;
        points.push(Point::new(x0, y0));
        points.push(Point::new(x1, y1));
    }
    points
}

fn spline_points(spline: &crate::cgraph::model::Spline) -> Vec<Point> {
    bezier_points(&spline.list, spline.bb)
}

/// Publish a cross-engine profile fallback `LayoutState` directly from the
/// resolved target engine's schedule instead of reading the target's cgraph
/// layout rows back through [`publish_state`].
///
/// This is byte-equivalent to the old readback only when the target runs on a
/// graph prepared identically to the source.  The prepared graph depends on
/// `previous` only through TALA continuity: `prepare_cgraph` injects
/// `tala-prev-box`/`tala-prev-route` and skips the `pin`/`notranslate`
/// defaults for TALA nodes, so a previous-state fallback stays on the readback
/// when either endpoint is TALA.  For two non-TALA engines the previous
/// position/pin/notranslate attributes are engine-independent, so an
/// incremental fallback can publish directly too.  Both endpoints must also
/// share the spacing unit (only `dagre` prepares in points).  It also has to
/// be a one-step redirect: the requested profile must be the target's default,
/// otherwise the target schedule would resolve the profile again and run a
/// third engine the public boundary never would.  When any of those conditions
/// fails the caller keeps the cgraph readback.
pub(crate) fn profile_fallback_state(
    source: Engine,
    target: Engine,
    problem: &LayoutProblem,
    options: &LayoutEngineOptions,
    previous: Option<&LayoutState>,
) -> Option<Result<LayoutState, crate::layout::LayoutFailure>> {
    if source == target
        || spacing_in_points(source) != spacing_in_points(target)
        || (previous.is_some() && (is_tala_engine(source) || is_tala_engine(target)))
    {
        return None;
    }
    match crate::layout::profile::effective_engine_for_options(target, options) {
        Ok(resolved) if resolved == target => {}
        _ => return None,
    }
    crate::layout_algorithm::schedule_state_for_engine(target, problem, options, previous)
}

#[cfg(test)]
pub(crate) fn legacy_state_from_cgraph(
    engine: Engine,
    problem: &LayoutProblem,
    options: &LayoutEngineOptions,
    previous: Option<&LayoutState>,
) -> Result<LayoutState, crate::layout::LayoutFailure> {
    let (mut graph, edge_slots) = prepare_cgraph(engine, problem, options, previous);
    graph.layout.charset = crate::common::shape::html::find_charset(&graph);
    crate::gvc::layout(&mut graph, engine)?;
    Ok(publish_state(&graph, problem, &edge_slots))
}

/// Cluster paths produced by [`prepare_cgraph`] for a [`LayoutProblem`].
///
/// `prepare_cgraph` only appends cluster subgraphs, in `problem.clusters`
/// declaration order, so the path of every cluster can be derived from the
/// problem alone without reading the cgraph working tree back.
pub(crate) fn problem_cluster_paths(problem: &LayoutProblem) -> Vec<Vec<usize>> {
    let mut paths: Vec<Vec<usize>> = Vec::with_capacity(problem.clusters.len());
    let mut next_child: BTreeMap<Vec<usize>, usize> = BTreeMap::new();
    for cluster in &problem.clusters {
        let parent_path = cluster
            .parent
            .and_then(|p| paths.get(p as usize))
            .cloned()
            .unwrap_or_default();
        let index = next_child.entry(parent_path.clone()).or_insert(0);
        let mut path = parent_path;
        path.push(*index);
        *index += 1;
        paths.push(path);
    }
    paths
}

fn nop_attr_size(requested: f64) -> f64 {
    if requested > 0.0 {
        struct StackBuf {
            bytes: [u8; 64],
            len: usize,
        }
        impl std::fmt::Write for StackBuf {
            fn write_str(&mut self, s: &str) -> std::fmt::Result {
                let bytes = s.as_bytes();
                if self.len + bytes.len() > self.bytes.len() {
                    return Err(std::fmt::Error);
                }
                self.bytes[self.len..self.len + bytes.len()].copy_from_slice(bytes);
                self.len += bytes.len();
                Ok(())
            }
        }
        let mut buf = StackBuf {
            bytes: [0; 64],
            len: 0,
        };
        if std::fmt::Write::write_fmt(&mut buf, format_args!("{}", requested / 72.0)).is_ok()
            && let Ok(raw) = std::str::from_utf8(&buf.bytes[..buf.len])
            && let Ok(value) = raw.trim().parse::<f64>()
        {
            let scaled = value * 72.0;
            if scaled.is_finite() && scaled > 0.0 {
                return scaled;
            }
        }
    }
    requested
}

/// Direct `LayoutState` publication for nop1/nop2 (T-053).
///
/// Nop has no post-layout pass: its scheduled prepare state owns the parsed
/// node positions and its publish pass owns the optional nop2 user splines.
/// This adapts that phase state in problem order without cgraph name/path
/// lookups or layout-row readback.
pub(crate) fn nop_state_to_layout_state(
    problem: &LayoutProblem,
    prep: &crate::layout::nop::NopPrep,
    splines: Option<&[Option<crate::cgraph::model::Spline>]>,
    edge_slots: &[Option<usize>],
) -> LayoutState {
    let mut state = LayoutState::for_problem(problem);
    for (ni, node) in problem.nodes.iter().enumerate() {
        let (x, y) = prep
            .positions
            .get(ni)
            .and_then(|pos| *pos)
            .map(|p| (p[0], p[1]))
            .unwrap_or((0.0, 0.0));
        state.node_x[ni] = x;
        state.node_y[ni] = y;
        state.node_width[ni] = nop_attr_size(node.width);
        state.node_height[ni] = nop_attr_size(node.height);
    }
    for (ei, _edge) in problem.edges.iter().enumerate() {
        let Some(Some(edge_idx)) = edge_slots.get(ei).copied() else {
            continue;
        };
        let points = splines
            .and_then(|rows| rows.get(edge_idx))
            .and_then(|slot| slot.as_ref())
            .map(spline_points)
            .unwrap_or_default();
        let start = state.points.len();
        state.points.extend(points);
        state.edge_points[ei] = drawing_ir::CsrRange::new(start, state.points.len() - start);
    }
    let graph_size =
        graph_size_from_bb(((0.0, 0.0), (0.0, 0.0)), &state, !problem.nodes.is_empty());
    state.graph_width = graph_size.x;
    state.graph_height = graph_size.y;
    state
}

pub(crate) fn dot_state_to_layout_state(
    problem: &LayoutProblem,
    st: &crate::layout::dot::state::DotState,
    edge_slots: &[Option<usize>],
) -> LayoutState {
    use crate::layout::dot::state::DOT_ROOT;
    let mut state = LayoutState::for_problem(problem);
    for (ni, node) in problem.nodes.iter().enumerate() {
        if ni >= st.n_real_nodes {
            continue;
        }
        let dnode = &st.node[ni];
        let width = dnode.lw + dnode.rw;
        let height = dnode.ht;
        let (x, y, w, h) = if width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0
        {
            let x0 = dnode.coord.0 - dnode.lw;
            let x1 = dnode.coord.0 + dnode.rw;
            let y0 = dnode.coord.1 - height / 2.0;
            let y1 = dnode.coord.1 + height / 2.0;
            ((x0 + x1) / 2.0, (y0 + y1) / 2.0, width, height)
        } else {
            (
                dnode.coord.0,
                dnode.coord.1,
                if node.width > 0.0 { node.width } else { 0.0 },
                if node.height > 0.0 { node.height } else { 0.0 },
            )
        };
        state.node_x[ni] = x;
        state.node_y[ni] = y;
        state.node_width[ni] = w;
        state.node_height[ni] = h;
        state.node_xlabel_pos[ni] = dnode
            .xlabel
            .as_ref()
            .filter(|l| l.set)
            .map(|l| Point::new(l.pos.0, l.pos.1));
    }
    for ei in 0..problem.edges.len() {
        let Some(Some(edge_idx)) = edge_slots.get(ei).copied() else {
            continue;
        };
        if edge_idx >= st.n_real_edges {
            continue;
        }
        let edge = &st.edge[edge_idx];
        let points = match &edge.spl {
            Some(spl) => bezier_points(&spl.list, spl.bb),
            None => Vec::new(),
        };
        let start = state.points.len();
        state.points.extend(points);
        state.edge_points[ei] = drawing_ir::CsrRange::new(start, state.points.len() - start);
        state.edge_label_pos[ei] = edge.label.as_ref().map(|l| Point::new(l.pos.0, l.pos.1));
        state.edge_head_label_pos[ei] = edge
            .head_label
            .as_ref()
            .map(|l| Point::new(l.pos.0, l.pos.1));
        state.edge_tail_label_pos[ei] = edge
            .tail_label
            .as_ref()
            .map(|l| Point::new(l.pos.0, l.pos.1));
        state.edge_xlabel_pos[ei] = edge
            .xlabel
            .as_ref()
            .filter(|l| l.set)
            .map(|l| Point::new(l.pos.0, l.pos.1));
    }

    let mut cluster_geoms_by_path: BTreeMap<
        Vec<usize>,
        (
            ((f64, f64), (f64, f64)),
            Option<(f64, f64)>,
            Option<(f64, f64)>,
        ),
    > = BTreeMap::new();
    fn collect_clusters(
        st: &crate::layout::dot::state::DotState,
        gi: usize,
        out: &mut BTreeMap<
            Vec<usize>,
            (
                ((f64, f64), (f64, f64)),
                Option<(f64, f64)>,
                Option<(f64, f64)>,
            ),
        >,
    ) {
        for c in st.graph(gi).clusters.clone() {
            let graph = st.graph(c);
            let label = graph.label.as_ref().filter(|l| !l.text.is_empty());
            out.insert(
                graph.path.clone(),
                (graph.bb, label.map(|l| l.pos), label.map(|l| l.dimen)),
            );
            collect_clusters(st, c, out);
        }
    }
    collect_clusters(st, DOT_ROOT, &mut cluster_geoms_by_path);
    let cluster_paths = problem_cluster_paths(problem);
    for (ci, path) in cluster_paths.iter().enumerate() {
        if let Some((bb, label_pos, label_dimen)) = cluster_geoms_by_path.get(path) {
            let ((x0, y0), (x1, y1)) = *bb;
            state.cluster_x[ci] = x0;
            state.cluster_y[ci] = y0;
            state.cluster_width[ci] = (x1 - x0).abs();
            state.cluster_height[ci] = (y1 - y0).abs();
            state.cluster_placed[ci] = true;
            state.cluster_path[ci] = Some(
                path.iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join("."),
            );
            state.cluster_label_pos[ci] = label_pos.map(|(x, y)| Point::new(x, y));
            state.cluster_label_size[ci] = label_dimen.map(|(w, h)| LayoutSize {
                width: w,
                height: h,
            });
        }
    }
    let bb = st.graph(DOT_ROOT).bb;
    let graph_size = graph_size_from_bb(bb, &state, !problem.nodes.is_empty());
    state.graph_width = graph_size.x;
    state.graph_height = graph_size.y;
    state
}

/// Direct `LayoutState` publication from a DOT phase state using the exact
/// published `node_geom` box arithmetic (T-053).
///
/// Layered starts from the dot phase state and rewrites the routed splines and
/// bb in that state; the dot pack/no-node fallback publishes from the same
/// state.  Width and height are the box differences (`coord ± lw/rw/ht`),
/// matching the legacy row publisher bit for bit even for fractional node
/// sizes.
#[cfg_attr(
    not(any(feature = "layout-layered", feature = "layout-dot")),
    allow(
        dead_code,
        reason = "used by dot fallback and layered direct state publication"
    )
)]
pub(crate) fn dot_state_to_layout_state_box_geometry(
    problem: &LayoutProblem,
    st: &crate::layout::dot::state::DotState,
    edge_slots: &[Option<usize>],
) -> LayoutState {
    use crate::layout::dot::state::DOT_ROOT;
    let mut state = dot_state_to_layout_state(problem, st, edge_slots);
    for (ni, node) in problem.nodes.iter().enumerate() {
        if ni >= st.n_real_nodes {
            continue;
        }
        let dnode = &st.node[ni];
        let x0 = dnode.coord.0 - dnode.lw;
        let x1 = dnode.coord.0 + dnode.rw;
        let y0 = dnode.coord.1 - dnode.ht / 2.0;
        let y1 = dnode.coord.1 + dnode.ht / 2.0;
        let width = (x1 - x0).abs();
        let height = (y1 - y0).abs();
        if width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0 {
            state.node_x[ni] = (x0 + x1) / 2.0;
            state.node_y[ni] = (y0 + y1) / 2.0;
            state.node_width[ni] = width;
            state.node_height[ni] = height;
        } else {
            state.node_x[ni] = dnode.coord.0;
            state.node_y[ni] = dnode.coord.1;
            state.node_width[ni] = nop_attr_size(node.width);
            state.node_height[ni] = nop_attr_size(node.height);
        }
    }
    let graph_size = graph_size_from_bb(st.graph(DOT_ROOT).bb, &state, !problem.nodes.is_empty());
    state.graph_width = graph_size.x;
    state.graph_height = graph_size.y;
    state
}

pub(crate) fn neato_post_to_layout_state(
    problem: &LayoutProblem,
    tables: &crate::layout::neato::router::RouterTables,
    post: &crate::layout::neato::engine::NeatoPostState,
    edge_slots: &[Option<usize>],
) -> LayoutState {
    let st = &post.st;
    let mut state = LayoutState::for_problem(problem);
    for (ni, node) in problem.nodes.iter().enumerate() {
        let info = &tables.nodes[ni];
        let row = &st.nodes[ni];
        let coord = row.coord;
        let (lw, rw, ht) = if row.lw + row.rw > 0.0 && row.ht > 0.0 {
            (row.lw, row.rw, row.ht)
        } else {
            (info.lw, info.rw, info.ht)
        };
        let ((x0, y0), (x1, y1)) = (
            (coord.0 - lw, coord.1 - ht / 2.0),
            (coord.0 + rw, coord.1 + ht / 2.0),
        );
        let width = (x1 - x0).abs();
        let height = (y1 - y0).abs();
        let (x, y, w, h) = if width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0
        {
            ((x0 + x1) / 2.0, (y0 + y1) / 2.0, width, height)
        } else {
            (
                coord.0,
                coord.1,
                if node.width > 0.0 { node.width } else { 0.0 },
                if node.height > 0.0 { node.height } else { 0.0 },
            )
        };
        state.node_x[ni] = x;
        state.node_y[ni] = y;
        state.node_width[ni] = w;
        state.node_height[ni] = h;
        state.node_xlabel_pos[ni] = st.nodes[ni]
            .xlabel
            .as_ref()
            .filter(|l| l.set)
            .map(|l| Point::new(l.pos.0, l.pos.1));
    }
    for (ei, _edge) in problem.edges.iter().enumerate() {
        let Some(Some(edge_idx)) = edge_slots.get(ei).copied() else {
            continue;
        };
        let points = st.edges[edge_idx]
            .spl
            .as_ref()
            .map(|list| bezier_points(list, ((0.0, 0.0), (0.0, 0.0))))
            .unwrap_or_default();
        let start = state.points.len();
        state.points.extend(points);
        state.edge_points[ei] = drawing_ir::CsrRange::new(start, state.points.len() - start);
        state.edge_label_pos[ei] = st.edges[edge_idx]
            .label
            .as_ref()
            .map(|l| Point::new(l.pos.0, l.pos.1));
        state.edge_head_label_pos[ei] = st.edges[edge_idx]
            .head_label
            .as_ref()
            .map(|l| Point::new(l.pos.0, l.pos.1));
        state.edge_tail_label_pos[ei] = st.edges[edge_idx]
            .tail_label
            .as_ref()
            .map(|l| Point::new(l.pos.0, l.pos.1));
        state.edge_xlabel_pos[ei] = st.edges[edge_idx]
            .xlabel
            .as_ref()
            .filter(|l| l.set)
            .map(|l| Point::new(l.pos.0, l.pos.1));
    }
    let cluster_paths = problem_cluster_paths(problem);
    for (ci, path) in cluster_paths.iter().enumerate() {
        let Some(slot_idx) = post.effective_cluster_paths.iter().position(|p| p == path) else {
            continue;
        };
        let slot = post.cluster_slots[slot_idx].0;
        if slot >= st.graphs.len() {
            continue;
        }
        let geom = &st.graphs[slot];
        let ((x0, y0), (x1, y1)) = geom.bb;
        state.cluster_x[ci] = x0;
        state.cluster_y[ci] = y0;
        state.cluster_width[ci] = (x1 - x0).abs();
        state.cluster_height[ci] = (y1 - y0).abs();
        state.cluster_placed[ci] = true;
        state.cluster_path[ci] = Some(
            path.iter()
                .map(usize::to_string)
                .collect::<Vec<_>>()
                .join("."),
        );
        let placed = geom.label.as_ref().filter(|l| l.set);
        state.cluster_label_pos[ci] = placed.map(|l| Point::new(l.pos.0, l.pos.1));
        state.cluster_label_size[ci] = placed.map(|l| LayoutSize {
            width: l.dimen.0,
            height: l.dimen.1,
        });
    }
    let graph_size = graph_size_from_bb(st.graphs[0].bb, &state, !problem.nodes.is_empty());
    state.graph_width = graph_size.x;
    state.graph_height = graph_size.y;
    state
}

#[cfg(test)]
mod tests {
    use super::*;
    use drawing_ir::layout_problem::ProblemCluster;

    #[test]
    fn nested_cluster_does_not_inherit_parent_grid_attrs() {
        let mut problem = LayoutProblem {
            nodes: Vec::new(),
            edges: Vec::new(),
            clusters: vec![
                ProblemCluster {
                    id: "outer".to_string(),
                    parent: None,
                    attrs: BTreeMap::from([("grid-rows".to_string(), "2".to_string())]),
                    label: None,
                },
                ProblemCluster {
                    id: "inner".to_string(),
                    parent: Some(0),
                    attrs: BTreeMap::new(),
                    label: Some(drawing_ir::LayoutLabel::text("inner")),
                },
            ],
            ports: Vec::new(),
            constraints: Vec::new(),
            cluster_children: Vec::new(),
            cluster_child_order: Vec::new(),
        };
        problem.rebuild_indexes();
        let options = LayoutEngineOptions::default();
        let (graph, _) = prepare_cgraph(Engine::Nop1, &problem, &options, None);
        let paths = problem_cluster_paths(&problem);
        assert_eq!(
            graph.subgraph(&paths[0]).attrs.own.get("grid-rows"),
            Some("2")
        );
        assert_eq!(
            graph.subgraph(&paths[1]).attrs.own.get("grid-rows"),
            None
        );
    }
}
