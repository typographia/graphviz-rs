//! D2 cgraph bridge (T-155 dialect ownership).
//!
//! Keeps the legacy engine-backed IR -> cgraph projection available for
//! compatibility tools and tests while the default D2 rendering path uses the
//! scene plugin pipeline.

use crate::cgraph::model::{AttrList, Edge, Graph, GraphKind};
use crate::frontends::common::attr_str;
use crate::frontends::d2::{FRONTEND_ID, LAYOUT_PROFILE};
use crate::gvc::{self, Engine};
use crate::render::svg::render_svg as render_cgraph_svg;
use drawing_ir::{Attr, FrontendError, Module, Operation, verify_at_boundary};
use std::collections::BTreeMap;

fn body_dict<'a>(op: &'a Operation) -> Option<&'a BTreeMap<String, Attr>> {
    let attr = match op.name.as_str() {
        "diagram.cluster" => "d2_cluster",
        "diagram.node" => "d2_node",
        "diagram.edge" => "d2_edge",
        _ => "body",
    };
    match op.attrs.get(attr) {
        Some(Attr::Dict(map)) => Some(map),
        _ => None,
    }
}

fn sanitize_name(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        out.push_str("unnamed");
    }
    out
}

fn map_shape(shape: Option<&str>) -> Option<&'static str> {
    let raw = shape?.trim().to_ascii_lowercase();
    let mapped = match raw.as_str() {
        "sql_table" | "sql-table" => "sql_table",
        "rectangle" | "rect" | "square" => "box",
        "circle" => "circle",
        "oval" | "ellipse" => "ellipse",
        "diamond" => "diamond",
        "hexagon" => "hexagon",
        "cylinder" | "stored_data" | "stored-data" | "database" => "cylinder",
        "cloud" => "cloud",
        "triangle" => "triangle",
        "parallelgram" | "parallelogram" => "parallelogram",
        "class" => "record",
        "package" | "container" => "box",
        "plaintext" | "text" => "plaintext",
        _ => return None,
    };
    Some(mapped)
}

/// Project a verified D2 Drawing IR module into a cgraph Graph suitable for
/// the existing shared layout engine registry. The graph carries the
/// profile=d2 compatibility profile and materializes clusters as subgraphs,
/// nodes as cgraph nodes, and node-to-node edges (container-ended edges stay
/// in the IR but are skipped here because cgraph edges require node endpoints).
pub fn d2_module_to_graph(module: &Module) -> Result<Graph, FrontendError> {
    verify_at_boundary(module).map_err(|errors| {
        let details = errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ");
        FrontendError::new(
            FRONTEND_ID,
            format!("cannot convert invalid D2 Drawing IR: {details}"),
        )
    })?;
    let view = crate::graph_view::DiagramGraphView::new(module, FRONTEND_ID)?;
    if let Some(kind) = attr_str(view.document.attrs.get("kind"))
        && kind != FRONTEND_ID
    {
        return Err(FrontendError::new(
            FRONTEND_ID,
            format!("diagram.document kind '{kind}' is not d2"),
        ));
    }
    let body = view.body;
    let mut facade = crate::graph_view::GraphFacade::new(GraphKind::Digraph, "d2", false);
    facade
        .graph_mut()
        .set_local_graph_attr(&[], "profile", LAYOUT_PROFILE, false);
    facade.declare_node_edge_attrs(&[
        "label",
        "shape",
        "image",
        "style",
        "fillcolor",
        "color",
        "penwidth",
        "fontcolor",
        "fontsize",
        "opacity",
        "fontweight",
        "columns",
        "sequence-role",
        "sequence-kind",
        "sequence-type",
        "dir",
        "width",
        "height",
        "pos",
    ]);

    if let Some(meta) = body.iter().find(|op| op.name == "d2.metadata") {
        if let Some(Attr::Dict(payload)) = meta.attrs.get("metadata") {
            if let Some(direction) = attr_str(payload.get("direction")) {
                let rankdir = match direction.trim().to_ascii_lowercase().as_str() {
                    "right" | "lr" => "LR",
                    "left" | "rl" => "RL",
                    "up" | "bt" => "BT",
                    _ => "TB",
                };
                facade
                    .graph_mut()
                    .set_local_graph_attr(&[], "rankdir", rankdir, false);
                facade
                    .graph_mut()
                    .set_local_graph_attr(&[], "direction", direction, false);
            }
            if let Some(layout) = attr_str(payload.get("layout")) {
                facade
                    .graph_mut()
                    .set_local_graph_attr(&[], "layout", layout, false);
            }
            if let Some(Attr::Dict(root_props)) = payload.get("root_props") {
                for key in ["grid-rows", "grid-columns", "grid-gap"] {
                    if let Some(value) = attr_str(root_props.get(key)) {
                        facade.graph_mut().set_local_graph_attr(
                            &[],
                            &key.replace('-', "_"),
                            value,
                            false,
                        );
                    }
                }
            }
        }
    }

    for cluster in &view.clusters {
        let id = cluster.id.clone();
        let parent_path = cluster
            .parent_id
            .as_deref()
            .and_then(|pid| facade.cluster_path(pid))
            .cloned()
            .unwrap_or_default();
        let body_map = body_dict(cluster.op);
        let key = body_map.and_then(|m| attr_str(m.get("key"))).unwrap_or(&id);
        let mut name = format!("cluster_{}", sanitize_name(key));
        if facade
            .graph()
            .subgraph(&parent_path)
            .subgraphs
            .iter()
            .any(|g| g.name() == name)
        {
            name = format!("cluster_{}_{}", sanitize_name(key), sanitize_name(&id));
        }
        let path = facade.open_cluster_at(&id, &parent_path, &name, false);
        if let Some(label) = attr_str(cluster.op.attrs.get("label")) {
            facade
                .graph_mut()
                .set_local_graph_attr(&path, "label", label, false);
        }
        if let Some(Attr::Dict(style)) = cluster.op.attrs.get("style") {
            for (k, v) in style {
                if let Some(s) = attr_str(Some(v)) {
                    match k.as_str() {
                        "fill" => {
                            facade
                                .graph_mut()
                                .set_local_graph_attr(&path, "fillcolor", s, false)
                        }
                        "stroke" => facade
                            .graph_mut()
                            .set_local_graph_attr(&path, "color", s, false),
                        _ => {}
                    }
                }
            }
        }
    }

    for node_view in &view.nodes {
        let op = node_view.op;
        let id = node_view.id.clone();
        let body_map = body_dict(op);
        let key = body_map
            .and_then(|m| attr_str(m.get("key")))
            .unwrap_or(&id)
            .to_string();
        let name = if key.is_empty() { id.clone() } else { key };
        let node_idx =
            facade.add_node_in_cluster(&id, node_view.parent_id.as_deref(), &name, false);
        let mut props = BTreeMap::new();
        let mut columns_attr = None;
        if let Some(map) = body_map {
            if let Some(Attr::Dict(prop_map)) = map.get("props") {
                for (k, v) in prop_map {
                    if let Some(s) = attr_str(Some(v)) {
                        props.insert(k.clone(), s.to_string());
                    }
                }
            }
            if let Some(Attr::Array(columns)) = map.get("columns") {
                let cols: Vec<String> = columns
                    .iter()
                    .filter_map(|col| {
                        if let Attr::Dict(m) = col {
                            let name = attr_str(m.get("name"))?;
                            let ty = attr_str(m.get("type")).unwrap_or("");
                            Some(if ty.is_empty() {
                                name.to_string()
                            } else {
                                format!("{name}:{ty}")
                            })
                        } else {
                            None
                        }
                    })
                    .collect();
                if !cols.is_empty() {
                    columns_attr = Some(cols.join(","));
                }
            }
        }
        let node = facade.node_mut(node_idx);
        if let Some(label) = attr_str(op.attrs.get("label")) {
            node.attrs.set("label", label);
        }
        if let Some(shape) = map_shape(attr_str(op.attrs.get("shape"))) {
            node.attrs.set("shape", shape);
        }
        if let Some(icon) = attr_str(op.attrs.get("icon")) {
            node.attrs.set("image", icon);
        }
        if let Some(kind) = attr_str(op.attrs.get("element_kind")) {
            if kind == "actor" {
                node.attrs.set("sequence-role", "actor");
            }
        }
        if let Some(columns) = columns_attr {
            node.attrs.set("shape", "sql_table");
            node.attrs.set("columns", &columns);
        }
        crate::graph_view::apply_style_props(&mut node.attrs, &props);
    }

    let value_ids = view.value_ids(module);
    for (idx, edge_view) in view.edges.iter().enumerate() {
        let op = edge_view.op;
        let source = view.edge_endpoint_id(op, 0, &value_ids).unwrap_or_default();
        let target = view.edge_endpoint_id(op, 1, &value_ids).unwrap_or_default();
        let (Some(tail), Some(head)) = (facade.node_id(&source), facade.node_id(&target)) else {
            continue;
        };
        let mut attrs = AttrList::default();
        if let Some(label) = attr_str(op.attrs.get("label")) {
            attrs.set("label", label);
        }
        let edge_kind = attr_str(op.attrs.get("edge_kind")).unwrap_or("directed");
        let arrow = body_dict(op)
            .and_then(|m| attr_str(m.get("arrow")))
            .unwrap_or("");
        match edge_kind {
            "undirected" => {
                attrs.set("dir", "none");
            }
            "bidirected" => {
                attrs.set("dir", "both");
            }
            _ => {
                if arrow.starts_with('<') && !arrow.ends_with('>') {
                    attrs.set("dir", "back");
                }
            }
        }
        if op.attrs.contains_key("sequence") {
            attrs.set("sequence-kind", "message");
            attrs.set("sequence-type", "message");
        }
        if let Some(map) = body_dict(op) {
            if let Some(Attr::Dict(props)) = map.get("props") {
                let mut prop_map = BTreeMap::new();
                for (k, v) in props {
                    if let Some(s) = attr_str(Some(v)) {
                        prop_map.insert(k.clone(), s.to_string());
                    }
                }
                crate::graph_view::apply_style_props(&mut attrs, &prop_map);
                if let Some(color) = prop_map.get("style.stroke") {
                    attrs.set("color", color);
                }
            }
        }
        facade.push_edge_root(Edge {
            tail,
            head,
            key: format!("e{idx}"),
            attrs,
        });
    }
    Ok(facade.finish())
}

/// Convert verified D2 IR to its cgraph bridge Graph and dispatch through the
/// existing gvc layout/profile registry. Fails closed for engines or profiles
/// that are not compiled/available.
pub fn layout_d2_module_with_engine(
    module: &Module,
    engine: Engine,
) -> Result<Graph, FrontendError> {
    let mut graph = d2_module_to_graph(module)?;
    gvc::layout(&mut graph, engine).map_err(|err| {
        FrontendError::new(
            FRONTEND_ID,
            format!(
                "layout engine '{}' failed for D2 IR: {err:?}",
                engine.name()
            ),
        )
    })?;
    Ok(graph)
}

/// Lay out a D2 IR module through the shared cgraph layout registry and
/// render the result through the existing rich SVG backend.
pub fn render_d2_module_with_engine(
    module: &Module,
    engine: Engine,
) -> Result<String, FrontendError> {
    let graph = layout_d2_module_with_engine(module, engine)?;
    let mut out = Vec::new();
    render_cgraph_svg(&graph, &mut out, true)
        .map_err(|err| FrontendError::new(FRONTEND_ID, format!("SVG render failed: {err}")))?;
    String::from_utf8(out)
        .map_err(|err| FrontendError::new(FRONTEND_ID, format!("SVG output is not UTF-8: {err}")))
}

