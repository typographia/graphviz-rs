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
    for (key, value) in &options.engine_specific {
        let raw = match value {
            EngineValue::Bool(b) => b.to_string(),
            EngineValue::Int(i) => i.to_string(),
            EngineValue::Float(f) => f.to_string(),
            EngineValue::Str(s) => s.clone(),
        };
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
        if let Some(label) = &cluster.label {
            graph.set_local_graph_attr(&path, "label", &label.text, false);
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
        cluster_paths.insert(ci as u32, path);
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
        let tail = match edge.source {
            LayoutEndpoint::Node(i) => node_ids.get(i as usize).copied().flatten(),
            LayoutEndpoint::Cluster(_) => None,
        };
        let head = match edge.target {
            LayoutEndpoint::Node(i) => node_ids.get(i as usize).copied().flatten(),
            LayoutEndpoint::Cluster(_) => None,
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
                attrs.set("labelpos", "c");
                attrs.set("labeloffset", "0");
            }
        }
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
    for (idx, (_, node)) in cgraph.iter_nodes().enumerate() {
        node_lookup.insert(node.name.clone(), idx);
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
            .position(|s| s.name == name)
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
    cgraph: &Graph,
    post: &crate::layout::neato::postproc::PostState,
    cluster_paths: &[Vec<usize>],
    edge_slots: &[Option<usize>],
) -> LayoutState {
    let mut state = LayoutState::for_problem(problem);
    let mut node_lookup: BTreeMap<String, usize> = BTreeMap::new();
    for (idx, (_, node)) in cgraph.iter_nodes().enumerate() {
        node_lookup.insert(node.name.clone(), idx);
    }
    for (ni, node) in problem.nodes.iter().enumerate() {
        let Some(&node_id) = node_lookup.get(&node.id) else {
            continue;
        };
        let Some(row) = post.nodes.get(node_id) else {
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
                finite_position_from_node(cgraph, node_id, node.width, node.height)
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
            .position(|s| s.name == name)
        {
            path.push(sub);
        }
        path_by_id.insert(ci.to_string(), path.clone());
        let geom = post_index_by_path
            .get(&path)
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

pub(crate) fn dot_state_to_layout_state(
    problem: &LayoutProblem,
    cgraph: &Graph,
    st: &crate::layout::dot::state::DotState,
    edge_slots: &[Option<usize>],
) -> LayoutState {
    use crate::layout::dot::state::DOT_ROOT;
    let mut state = LayoutState::for_problem(problem);
    let mut node_lookup: BTreeMap<String, usize> = BTreeMap::new();
    for (idx, (_, node)) in cgraph.iter_nodes().enumerate() {
        node_lookup.insert(node.name.clone(), idx);
    }
    for (ni, node) in problem.nodes.iter().enumerate() {
        let Some(&node_id) = node_lookup.get(&node.id) else {
            continue;
        };
        if node_id >= st.n_real_nodes {
            continue;
        }
        let dnode = &st.node[node_id];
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
            let attr_width = cgraph
                .node(node_id)
                .attrs
                .get("width")
                .and_then(|v| v.trim().parse::<f64>().ok())
                .map(|v| v * 72.0)
                .filter(|v| v.is_finite() && *v > 0.0);
            let attr_height = cgraph
                .node(node_id)
                .attrs
                .get("height")
                .and_then(|v| v.trim().parse::<f64>().ok())
                .map(|v| v * 72.0)
                .filter(|v| v.is_finite() && *v > 0.0);
            (
                dnode.coord.0,
                dnode.coord.1,
                attr_width.unwrap_or(node.width),
                attr_height.unwrap_or(node.height),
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
            .position(|s| s.name == name)
        {
            path.push(sub);
        }
        path_by_id.insert(ci.to_string(), path.clone());
        if let Some((bb, label_pos, label_dimen)) = cluster_geoms_by_path.get(&path) {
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

pub(crate) fn neato_post_to_layout_state(
    problem: &LayoutProblem,
    cgraph: &Graph,
    tables: &crate::layout::neato::router::RouterTables,
    post: &crate::layout::neato::engine::NeatoPostState,
    edge_slots: &[Option<usize>],
) -> LayoutState {
    let st = &post.st;
    let mut state = LayoutState::for_problem(problem);
    let mut node_lookup: BTreeMap<String, usize> = BTreeMap::new();
    for (idx, (_, node)) in cgraph.iter_nodes().enumerate() {
        node_lookup.insert(node.name.clone(), idx);
    }
    for (ni, node) in problem.nodes.iter().enumerate() {
        let Some(&node_id) = node_lookup.get(&node.id) else {
            continue;
        };
        let info = &tables.nodes[node_id];
        let coord = st.nodes[node_id].coord;
        let ((x0, y0), (x1, y1)) = (
            (coord.0 - info.lw, coord.1 - info.ht / 2.0),
            (coord.0 + info.rw, coord.1 + info.ht / 2.0),
        );
        let width = (x1 - x0).abs();
        let height = (y1 - y0).abs();
        let (x, y, w, h) = if width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0
        {
            ((x0 + x1) / 2.0, (y0 + y1) / 2.0, width, height)
        } else {
            let attr_width = cgraph
                .node(node_id)
                .attrs
                .get("width")
                .and_then(|v| v.trim().parse::<f64>().ok())
                .map(|v| v * 72.0)
                .filter(|v| v.is_finite() && *v > 0.0);
            let attr_height = cgraph
                .node(node_id)
                .attrs
                .get("height")
                .and_then(|v| v.trim().parse::<f64>().ok())
                .map(|v| v * 72.0)
                .filter(|v| v.is_finite() && *v > 0.0);
            (
                coord.0,
                coord.1,
                attr_width.unwrap_or(node.width),
                attr_height.unwrap_or(node.height),
            )
        };
        state.node_x[ni] = x;
        state.node_y[ni] = y;
        state.node_width[ni] = w;
        state.node_height[ni] = h;
        state.node_xlabel_pos[ni] = st.nodes[node_id]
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
            .position(|s| s.name == name)
        {
            path.push(sub);
        }
        path_by_id.insert(ci.to_string(), path.clone());
        let Some(slot_idx) = post.effective_cluster_paths.iter().position(|p| p == &path) else {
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
