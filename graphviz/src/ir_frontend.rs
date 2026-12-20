//! Real DOT TextFrontend (id `dot`, aliases `graphviz`/`gv`) and the
//! Graph <-> Drawing IR bridge.
//!
//! The DOT parser (`cgraph::parser`) produces the byte-compatible cgraph
//! `Graph`.  This module projects that `Graph` into a verified DiagramIR
//! `Module` and reconstructs a `Graph` from such a module.
//!
//! # Mapping convention
//!
//! The module has one `diagram.document` op (`kind="dot"`,
//! `source_frontend="dot"`, `name` = root graph name) whose body region holds,
//! in deterministic order: one `diagram.page`, one `diagram.cluster` per
//! cgraph `Graph` (the root graph as `graph:root`, then every subgraph in
//! preorder as `graph:<path>` where `<path>` is the dot-separated subgraph
//! index path), one `diagram.node` per node table entry (id `node:<NodeId>`),
//! and one `diagram.edge` per stored edge (in graph preorder / edge order).
//!
//! Semantic top-level attrs:
//! - `diagram.node`: `id`, `page_id`, `parent_id`, `label` (raw graphviz
//!   label value), `shape`, `size` (when width/height parse as finite
//!   numbers), `geometry` (when the Graph carries laid-out `NodeGeom`),
//!   `style` (best-effort fill/stroke/font/opacity tokens), `metadata`
//!   (`tooltip`, `URL`, `xlabel` plus `dot_*` keys), `body`, `provenance`.
//! - `diagram.edge`: `id`, `page_id`, tail/head operands typed
//!   `diagram.node`, matching `source_id`/`target_id`, `name` (cgraph edge
//!   key, preserving named keys and generated `%N` identities), `source_port`
//!   /`target_port` (from `tailport`/`headport`), `label`, `style` (raw DOT
//!   `style`), `edge_kind` (`directed`/`undirected`), `constraints`
//!   (`constraint`, `minlen`, `weight`), `metadata`, `body`, `provenance`.
//! - `diagram.cluster`: `id`, `page_id`, `parent_id`, `label`,
//!   `cluster_kind="group"`, `layout_options` (recognised graph-level
//!   `rankdir`/`splines`/`overlap`/`nodesep`/`ranksep`), `style`, `body`,
//!   `provenance`.
//!
//! All cgraph data that the semantic fields do not directly represent is
//! carried in open `body` (PayloadAttr) dicts using the following keys (all
//! schema-valid because PayloadAttr is open):
//! - cluster body: `kind` (`digraph`/`graph`), `dot_path` (list of ints),
//!   `dot_strict`, `dot_name`, `dot_name_html`, `dot_anonymous`,
//!   `dot_seq`, `dot_graph_attributes`, `dot_node_attributes`,
//!   `dot_edge_attributes`, `dot_own_attributes` (each an array of
//!   `{name,value,print,html}` records in effect for that Graph),
//!   `dot_nodes` (sorted node ids contained in `Graph::nodes`),
//!   `dot_parse_events`, `dot_cmd_graph_attrs`.
//! - node body: `kind="node"`, `attributes` (resolved node AttrList),
//!   `dot_index` (NodeId), `dot_name`, `dot_html`, `dot_label_html`,
//!   `dot_label_kind` (`plain`/`record`/`html`), `dot_ports` (record
//!   `<port>` names), `dot_memberships` (cluster ids containing the node).
//! - edge body: `kind="edge"`, `attributes` (edge AttrList), `dot_scope`
//!   (owning cluster id), `dot_order` (index within the owning Graph's
//!   `edges` vector), `dot_label_html`, `dot_label_kind`.
//!
//! `print` and `html` flags and the resolved/default attribute tables are
//! preserved verbatim, which is what the canonical writer, layout and rich
//! renderer consume.  Limitations inherited from cgraph itself: the parser
//! accepts UTF-8 `&str` only (non-UTF-8 labels cannot occur), attribute source
//! token order and quote spelling are already normalised by cgraph, and a
//! node/edge's resolved attr list does not distinguish an explicit value from
//! an inherited default with the same spelling (both are preserved as the
//! resolved value; the graph-level default tables are preserved separately).
//! Per-op source spans are not tracked by the current cgraph parser, so ops
//! carry `provenance={frontend:"dot"}` and parse failures carry line/column.

#![allow(
    clippy::result_large_err,
    reason = "structured DOT IR frontend/pipeline errors carry rich spans and context; the cold error path is not hot"
)]

use crate::cdt::Dict;
use crate::cgraph::model::{AttrDef, AttrList, Edge, Graph, GraphKind, NodeId, ParseEvent};
use crate::cgraph::parser::parse_dot_with_warnings;
use drawing_ir::{
    Attr, FrontendError, FrontendOptions, FrontendRegistry, Module, Operation, Span, TextFrontend,
    Type, ValueId, verify_module,
};
use std::collections::BTreeMap;

/// Canonical DOT frontend id.
pub const FRONTEND_ID: &str = "dot";
/// DOT frontend aliases (fence/spelling variants).
pub const FRONTEND_ALIASES: &[&str] = &["graphviz", "gv"];
/// DOT frontend IR dialect family.
pub const FRONTEND_DIALECT: &str = "diagram";

/// The DOT text2ir frontend.
#[derive(Clone, Copy, Debug, Default)]
pub struct DotFrontend;

impl TextFrontend for DotFrontend {
    fn id(&self) -> &'static str {
        FRONTEND_ID
    }

    fn aliases(&self) -> &'static [&'static str] {
        FRONTEND_ALIASES
    }

    fn dialect(&self) -> &'static str {
        FRONTEND_DIALECT
    }

    fn parse(&self, source: &str, _options: &FrontendOptions) -> Result<Module, FrontendError> {
        // Generated grammar pre-scan (committed dot_syntax_gen tables + generic
        // PEG interpreter): validate tokens/spans before the cgraph parser.
        // cgraph remains the byte-parity and semantic authority: a pre-scan
        // rejection only supplies the diagnostic span when cgraph rejects too.
        let generated = crate::dot_syntax::parse_dot_syntax(source);
        let mut warnings = Vec::new();
        let graph = match parse_dot_with_warnings(source, &mut warnings) {
            Ok(Some(graph)) => graph,
            Ok(None) => {
                return Err(FrontendError::at(
                    FRONTEND_ID,
                    "no graph found in DOT input",
                    Span {
                        file: None,
                        line: 1,
                        column: 1,
                    },
                ));
            }
            Err(err) => {
                if let Err(syntax) = generated {
                    return Err(FrontendError::at(
                        FRONTEND_ID,
                        syntax.message,
                        Span {
                            file: None,
                            line: syntax.line.max(1),
                            column: syntax.column.max(1),
                        },
                    ));
                }
                let message = if err.msg.is_empty() {
                    "DOT syntax error".to_string()
                } else {
                    err.msg
                };
                return Err(FrontendError::at(
                    FRONTEND_ID,
                    message,
                    Span {
                        file: None,
                        line: err.line.min(u32::MAX as usize) as u32,
                        column: err.col.min(u32::MAX as usize) as u32,
                    },
                ));
            }
        };
        let module = graph_to_module(&graph);
        verify_module(&module).map_err(|errors| {
            let details = errors
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; ");
            FrontendError::new(
                FRONTEND_ID,
                format!("dot frontend produced invalid Drawing IR: {details}"),
            )
        })?;
        Ok(module)
    }
}

/// Register the DOT frontend in `registry` (canonical id `dot`, aliases
/// `graphviz` and `gv`).  Atomic and fail-closed through the registry.
pub fn register_dot_frontend(registry: &mut FrontendRegistry) -> Result<(), FrontendError> {
    registry.register(Box::new(DotFrontend))
}

// ---------------------------------------------------------------------------
// Graph -> Drawing IR
// ---------------------------------------------------------------------------

fn attr_dict(entries: Vec<(&str, Attr)>) -> Attr {
    let mut map = BTreeMap::new();
    for (key, value) in entries {
        map.insert(key.to_string(), value);
    }
    Attr::Dict(map)
}

fn map_attr(map: BTreeMap<String, Attr>) -> Attr {
    Attr::Dict(map)
}

fn provenance() -> Attr {
    attr_dict(vec![("frontend", Attr::str(FRONTEND_ID))])
}

fn attrlist_to_attr(list: &AttrList) -> Attr {
    Attr::Array(
        list.iter()
            .map(|def| {
                attr_dict(vec![
                    ("name", Attr::str(def.name.clone())),
                    ("value", Attr::str(def.defval.clone())),
                    ("print", Attr::bool(def.print)),
                    ("html", Attr::bool(def.html)),
                ])
            })
            .collect(),
    )
}

fn parse_events_to_attr(events: &[ParseEvent]) -> Attr {
    Attr::Array(
        events
            .iter()
            .map(|event| match event {
                ParseEvent::GraphOpen => Attr::str("GraphOpen"),
                ParseEvent::SubgraphOpen => Attr::str("SubgraphOpen"),
                ParseEvent::Node(id) => Attr::str(format!("Node:{id}")),
            })
            .collect(),
    )
}

fn cmd_attrs_to_attr(attrs: &[(String, String)]) -> Attr {
    Attr::Array(
        attrs
            .iter()
            .map(|(name, value)| {
                attr_dict(vec![
                    ("name", Attr::str(name.clone())),
                    ("value", Attr::str(value.clone())),
                ])
            })
            .collect(),
    )
}

fn kind_str(kind: GraphKind) -> &'static str {
    match kind {
        GraphKind::Digraph => "digraph",
        GraphKind::Graph => "graph",
    }
}

fn cluster_id(path: &[usize]) -> String {
    if path.is_empty() {
        "graph:root".to_string()
    } else {
        let mut id = String::from("graph:");
        for (i, part) in path.iter().enumerate() {
            if i > 0 {
                id.push('.');
            }
            id.push_str(&part.to_string());
        }
        id
    }
}

fn node_attr_id(index: NodeId) -> String {
    format!("node:{index}")
}

fn graph_label(graph: &Graph) -> Option<&str> {
    graph
        .attrs
        .own
        .get("label")
        .or_else(|| graph.attrs.graph.get("label"))
}

fn label_kind(attrs: &AttrList) -> Option<&'static str> {
    let label = attrs.get("label")?;
    if attrs.is_html("label") {
        Some("html")
    } else if label.trim_start().starts_with('{') || label.contains('|') || label.contains('<') {
        Some("record")
    } else {
        Some("plain")
    }
}

fn record_ports(label: &str) -> Vec<String> {
    let mut ports = Vec::new();
    let bytes = label.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if let Some(end) = label[i + 1..].find('>') {
                let name = &label[i + 1..i + 1 + end];
                if !name.is_empty()
                    && name
                        .bytes()
                        .all(|b| !b.is_ascii_whitespace() && b != b'<' && b != b'>')
                    && !ports.iter().any(|p| p == name)
                {
                    ports.push(name.to_string());
                }
                i += end + 2;
                continue;
            }
        }
        i += 1;
    }
    ports
}

fn parse_finite_f64(text: &str) -> Option<f64> {
    let value = text.trim().parse::<f64>().ok()?;
    value.is_finite().then_some(value)
}

fn node_size(attrs: &AttrList) -> Option<Attr> {
    let width = parse_finite_f64(attrs.get("width")?)?;
    let height = parse_finite_f64(attrs.get("height")?)?;
    Some(attr_dict(vec![
        ("width", Attr::float(width)),
        ("height", Attr::float(height)),
    ]))
}

fn node_geometry(graph: &Graph, id: NodeId) -> Option<Attr> {
    let geom = graph.layout.node_geom.get(id)?.as_ref()?;
    let ((x0, y0), (x1, y1)) = geom.bb;
    let width = x1 - x0;
    let height = y1 - y0;
    if !(x0.is_finite() && y0.is_finite() && width.is_finite() && height.is_finite()) {
        return None;
    }
    Some(attr_dict(vec![
        ("x", Attr::float(x0)),
        ("y", Attr::float(y0)),
        ("width", Attr::float(width)),
        ("height", Attr::float(height)),
    ]))
}

fn style_tokens(attrs: &AttrList) -> Option<Attr> {
    let mut map = BTreeMap::new();
    if let Some(fill) = attrs.get("fillcolor").or_else(|| attrs.get("bgcolor")) {
        map.insert("fill".to_string(), Attr::str(fill));
    }
    if let Some(stroke) = attrs.get("color").or_else(|| attrs.get("pencolor")) {
        map.insert("stroke".to_string(), Attr::str(stroke));
    }
    if let Some(font) = attrs.get("fontname") {
        map.insert("font".to_string(), Attr::str(font));
    }
    if let Some(opacity) = attrs.get("opacity").and_then(parse_finite_f64) {
        map.insert("opacity".to_string(), Attr::float(opacity));
    }
    (!map.is_empty()).then_some(Attr::Dict(map))
}

fn layout_options(attrs: &AttrList) -> Option<Attr> {
    let mut map = BTreeMap::new();
    for key in ["rankdir", "splines", "overlap"] {
        if let Some(value) = attrs.get(key) {
            map.insert(key.to_string(), Attr::str(value));
        }
    }
    for key in ["nodesep", "ranksep"] {
        if let Some(value) = attrs.get(key).and_then(parse_finite_f64) {
            map.insert(key.to_string(), Attr::float(value));
        }
    }
    (!map.is_empty()).then_some(Attr::Dict(map))
}

fn edge_constraints(attrs: &AttrList) -> Option<Attr> {
    let mut map = BTreeMap::new();
    if let Some(value) = attrs.get("constraint") {
        map.insert("constraint".to_string(), Attr::str(value));
    }
    for key in ["minlen", "weight"] {
        if let Some(value) = attrs.get(key).and_then(|s| s.trim().parse::<i64>().ok()) {
            map.insert(key.to_string(), Attr::int(value));
        }
    }
    (!map.is_empty()).then_some(Attr::Dict(map))
}

fn node_metadata(node: &crate::cgraph::model::Node, index: NodeId) -> Attr {
    let mut map = BTreeMap::new();
    if let Some(value) = node.attrs.get("URL").or_else(|| node.attrs.get("href")) {
        map.insert("URL".to_string(), Attr::str(value));
    }
    if let Some(value) = node.attrs.get("tooltip") {
        map.insert("tooltip".to_string(), Attr::str(value));
    }
    if let Some(value) = node.attrs.get("xlabel") {
        map.insert("xlabel".to_string(), Attr::str(value));
    }
    map.insert("dot_name".to_string(), Attr::str(node.name.clone()));
    map.insert("dot_html".to_string(), Attr::bool(node.html));
    map.insert("dot_index".to_string(), Attr::int(index as i64));
    if let Some(kind) = label_kind(&node.attrs) {
        map.insert("dot_label_kind".to_string(), Attr::str(kind));
    }
    map_attr(map)
}

fn edge_metadata(attrs: &AttrList) -> Attr {
    let mut map = BTreeMap::new();
    if let Some(value) = attrs.get("URL").or_else(|| attrs.get("href")) {
        map.insert("URL".to_string(), Attr::str(value));
    }
    for key in ["tooltip", "xlabel", "headlabel", "taillabel"] {
        if let Some(value) = attrs.get(key) {
            map.insert(key.to_string(), Attr::str(value));
        }
    }
    if let Some(kind) = label_kind(attrs) {
        map.insert("dot_label_kind".to_string(), Attr::str(kind));
    }
    map_attr(map)
}

fn attrs_list_body_entries(graph: &Graph) -> Vec<(&'static str, Attr)> {
    vec![
        ("dot_graph_attributes", attrlist_to_attr(&graph.attrs.graph)),
        ("dot_node_attributes", attrlist_to_attr(&graph.attrs.node)),
        ("dot_edge_attributes", attrlist_to_attr(&graph.attrs.edge)),
        ("dot_own_attributes", attrlist_to_attr(&graph.attrs.own)),
    ]
}

fn collect_graphs<'a>(
    graph: &'a Graph,
    path: &mut Vec<usize>,
    out: &mut Vec<(Vec<usize>, &'a Graph)>,
) {
    out.push((path.clone(), graph));
    for (i, sub) in graph.subgraphs.iter().enumerate() {
        path.push(i);
        collect_graphs(sub, path, out);
        path.pop();
    }
}

struct BodyBuilder {
    ops: Vec<Operation>,
    next: ValueId,
}

impl BodyBuilder {
    fn new(next: ValueId) -> Self {
        BodyBuilder {
            ops: Vec::new(),
            next,
        }
    }
    fn emit(&mut self, op: Operation, ty: &str) -> ValueId {
        let id = self.next;
        self.next += 1;
        self.ops.push(op.with_result(id, Type::new(ty)));
        id
    }
}

/// Project a cgraph `Graph` into a DiagramIR module (`diagram.document`
/// with `kind="dot"`).  The module is deterministic: node order follows
/// `NodeId`, cluster order is preorder, edge order follows each graph's
/// `edges` vector, and all dictionaries are `BTreeMap`-sorted.
pub fn graph_to_module(graph: &Graph) -> Module {
    let page_id = "page:0";
    let mut builder = BodyBuilder::new(1);
    builder.emit(
        Operation::new("diagram.page")
            .with_attr("id", Attr::str(page_id))
            .with_attr("provenance", provenance()),
        "diagram.page",
    );

    let mut graphs = Vec::new();
    collect_graphs(graph, &mut Vec::new(), &mut graphs);

    // Node memberships per graph (sorted NodeIds for determinism).
    let mut memberships: BTreeMap<NodeId, Vec<usize>> = BTreeMap::new();
    let mut graph_nodes: Vec<Vec<NodeId>> = Vec::with_capacity(graphs.len());
    for (graph_index, (_, g)) in graphs.iter().enumerate() {
        let mut ids: Vec<NodeId> = g.nodes.iter().map(|(_, id)| *id).collect();
        ids.sort_unstable();
        ids.dedup();
        for id in &ids {
            memberships.entry(*id).or_default().push(graph_index);
        }
        graph_nodes.push(ids);
    }

    // Clusters: root graph + every subgraph in preorder.
    for (graph_index, (path, g)) in graphs.iter().enumerate() {
        let id = cluster_id(path);
        let parent = if path.is_empty() {
            None
        } else {
            Some(cluster_id(&path[..path.len() - 1]))
        };
        let mut body = vec![
            ("kind", Attr::str(kind_str(g.kind))),
            (
                "dot_path",
                Attr::Array(path.iter().map(|p| Attr::int(*p as i64)).collect()),
            ),
            ("dot_strict", Attr::bool(g.strict)),
            ("dot_name", Attr::str(g.name.clone())),
            ("dot_name_html", Attr::bool(g.name_html)),
            ("dot_anonymous", Attr::bool(g.is_anonymous())),
            ("dot_seq", Attr::int(g.seq as i64)),
            (
                "dot_nodes",
                Attr::Array(
                    graph_nodes[graph_index]
                        .iter()
                        .map(|id| Attr::int(*id as i64))
                        .collect(),
                ),
            ),
            ("dot_parse_events", parse_events_to_attr(&g.parse_events)),
            ("dot_cmd_graph_attrs", cmd_attrs_to_attr(&g.cmd_graph_attrs)),
        ];
        body.extend(attrs_list_body_entries(g));
        let mut op = Operation::new("diagram.cluster")
            .with_attr("page_id", Attr::str(page_id))
            .with_attr("id", Attr::str(id))
            .with_attr("cluster_kind", Attr::str("group"))
            .with_attr("body", attr_dict(body))
            .with_attr("provenance", provenance());
        if let Some(parent) = parent {
            op = op.with_attr("parent_id", Attr::str(parent));
        }
        if let Some(label) = graph_label(g) {
            op = op.with_attr("label", Attr::str(label));
        }
        if let Some(options) =
            layout_options(&g.attrs.own).or_else(|| layout_options(&g.attrs.graph))
        {
            op = op.with_attr("layout_options", options);
        }
        if let Some(style) = style_tokens(&g.attrs.own).or_else(|| style_tokens(&g.attrs.graph)) {
            op = op.with_attr("style", style);
        }
        builder.emit(op, "diagram.cluster");
    }

    // Nodes: one op per node_table entry in NodeId order.
    let mut node_ssa: BTreeMap<NodeId, ValueId> = BTreeMap::new();
    for (id, node) in graph.iter_nodes() {
        let member_paths: Vec<&Vec<usize>> = memberships
            .get(&id)
            .map(|indices| indices.iter().map(|i| &graphs[*i].0).collect())
            .unwrap_or_default();
        let parent = member_paths
            .iter()
            .filter(|path| !path.is_empty())
            .max_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)))
            .map(|path| cluster_id(path))
            .unwrap_or_else(|| "graph:root".to_string());
        let label = node.attrs.get("label");
        let label_html = node.attrs.is_html("label");
        let mut body = vec![
            ("kind", Attr::str("node")),
            ("attributes", attrlist_to_attr(&node.attrs)),
            ("dot_index", Attr::int(id as i64)),
            ("dot_name", Attr::str(node.name.clone())),
            ("dot_html", Attr::bool(node.html)),
            ("dot_label_html", Attr::bool(label_html)),
            (
                "dot_memberships",
                Attr::Array(
                    member_paths
                        .iter()
                        .map(|path| Attr::str(cluster_id(path)))
                        .collect(),
                ),
            ),
        ];
        if let Some(kind) = label_kind(&node.attrs) {
            body.push(("dot_label_kind", Attr::str(kind)));
        }
        if let Some(label) = label {
            let ports = if node.attrs.is_html("label") {
                Vec::new()
            } else {
                record_ports(label)
            };
            if !ports.is_empty() {
                body.push((
                    "dot_ports",
                    Attr::Array(ports.into_iter().map(Attr::str).collect()),
                ));
            }
        }
        let mut op = Operation::new("diagram.node")
            .with_attr("page_id", Attr::str(page_id))
            .with_attr("parent_id", Attr::str(parent))
            .with_attr("id", Attr::str(node_attr_id(id)))
            .with_attr("body", attr_dict(body))
            .with_attr("metadata", node_metadata(node, id))
            .with_attr("provenance", provenance());
        if let Some(label) = label {
            op = op.with_attr("label", Attr::str(label));
        }
        if let Some(shape) = node.attrs.get("shape") {
            op = op.with_attr("shape", Attr::str(shape));
        }
        if let Some(size) = node_size(&node.attrs) {
            op = op.with_attr("size", size);
        }
        if let Some(geometry) = node_geometry(graph, id) {
            op = op.with_attr("geometry", geometry);
        }
        if let Some(style) = style_tokens(&node.attrs) {
            op = op.with_attr("style", style);
        }
        let ssa = builder.emit(op, "diagram.node");
        node_ssa.insert(id, ssa);
    }

    // Edges per owning graph, in graph preorder then owning-edge order.
    for (path, g) in &graphs {
        let scope = cluster_id(path);
        let edge_kind = match g.kind {
            GraphKind::Digraph => "directed",
            GraphKind::Graph => "undirected",
        };
        for (order, edge) in g.edges.iter().enumerate() {
            let (Some(&tail_ssa), Some(&head_ssa)) =
                (node_ssa.get(&edge.tail), node_ssa.get(&edge.head))
            else {
                continue;
            };
            let attrs = &edge.attrs;
            let mut body = vec![
                ("kind", Attr::str("edge")),
                ("attributes", attrlist_to_attr(attrs)),
                ("dot_scope", Attr::str(scope.clone())),
                ("dot_order", Attr::int(order as i64)),
                ("dot_label_html", Attr::bool(attrs.is_html("label"))),
            ];
            if let Some(kind) = label_kind(attrs) {
                body.push(("dot_label_kind", Attr::str(kind)));
            }
            let mut op = Operation::new("diagram.edge")
                .with_attr("page_id", Attr::str(page_id))
                .with_operand(tail_ssa, Type::new("diagram.node"))
                .with_operand(head_ssa, Type::new("diagram.node"))
                .with_attr("id", Attr::str(format!("edge:{scope}:{order}")))
                .with_attr("source_id", Attr::str(node_attr_id(edge.tail)))
                .with_attr("target_id", Attr::str(node_attr_id(edge.head)))
                .with_attr("name", Attr::str(edge.key.clone()))
                .with_attr("edge_kind", Attr::str(edge_kind))
                .with_attr("body", attr_dict(body))
                .with_attr("metadata", edge_metadata(attrs))
                .with_attr("provenance", provenance());
            if let Some(label) = attrs.get("label") {
                op = op.with_attr("label", Attr::str(label));
            }
            if let Some(style) = attrs.get("style") {
                op = op.with_attr("style", Attr::str(style));
            }
            if let Some(port) = attrs.get("tailport") {
                op = op.with_attr("source_port", Attr::str(port));
            }
            if let Some(port) = attrs.get("headport") {
                op = op.with_attr("target_port", Attr::str(port));
            }
            if let Some(constraints) = edge_constraints(attrs) {
                op = op.with_attr("constraints", constraints);
            }
            builder.emit(op, "diagram.edge");
        }
    }

    let doc_result = builder.next;
    let document = Operation::new("diagram.document")
        .with_attr("kind", Attr::str("dot"))
        .with_attr("name", Attr::str(graph.name.clone()))
        .with_attr("source_frontend", Attr::str(FRONTEND_ID))
        .with_attr("provenance", provenance())
        .with_region(builder.ops)
        .with_result(doc_result, Type::new("diagram.document"));
    Module::new(vec![document])
}

/// Project a parsed cgraph Graph into chunk-backed diagram storage (T-014
/// transitional entry point).  Until the parser writes chunks directly, this
/// is the single conversion at the parse/工具 boundary; callers can then read
/// the same `StorageModule` the façade migration will use.
pub fn graph_to_storage(
    graph: &Graph,
) -> Result<drawing_ir::ir::StorageModule, drawing_ir::ir::ChunkError> {
    drawing_ir::ir::StorageModule::from_model(&graph_to_module(graph))
}

/// Parse DOT source and project it to a verified Drawing IR module.
pub fn parse_dot_to_module(source: &str) -> Result<Module, FrontendError> {
    DotFrontend.parse(source, &FrontendOptions::default())
}

// ---------------------------------------------------------------------------
// Drawing IR -> Graph
// ---------------------------------------------------------------------------

fn fe(message: impl Into<String>) -> FrontendError {
    FrontendError::new(FRONTEND_ID, message)
}

fn body_of(op: &Operation) -> Result<&BTreeMap<String, Attr>, FrontendError> {
    match op.attrs.get("body") {
        Some(Attr::Dict(map)) => Ok(map),
        _ => Err(fe(format!("{} op has no body dictionary", op.name))),
    }
}

fn get_str<'a>(map: &'a BTreeMap<String, Attr>, key: &str) -> Result<&'a str, FrontendError> {
    match map.get(key) {
        Some(Attr::Str(value)) => Ok(value),
        Some(other) => Err(fe(format!("body '{key}' expects str, got {other:?}"))),
        None => Err(fe(format!("body is missing required key '{key}'"))),
    }
}

fn get_bool(map: &BTreeMap<String, Attr>, key: &str) -> Result<bool, FrontendError> {
    match map.get(key) {
        Some(Attr::Bool(value)) => Ok(*value),
        Some(other) => Err(fe(format!("body '{key}' expects bool, got {other:?}"))),
        None => Err(fe(format!("body is missing required key '{key}'"))),
    }
}

fn get_int(map: &BTreeMap<String, Attr>, key: &str) -> Result<i64, FrontendError> {
    match map.get(key) {
        Some(Attr::Int(value)) => Ok(*value),
        Some(other) => Err(fe(format!("body '{key}' expects i64, got {other:?}"))),
        None => Err(fe(format!("body is missing required key '{key}'"))),
    }
}

fn get_int_array(map: &BTreeMap<String, Attr>, key: &str) -> Result<Vec<usize>, FrontendError> {
    match map.get(key) {
        Some(Attr::Array(items)) => items
            .iter()
            .map(|item| match item {
                Attr::Int(value) => usize::try_from(*value).map_err(|_| {
                    fe(format!(
                        "body '{key}' array expects non-negative i64, got {item:?}"
                    ))
                }),
                other => Err(fe(format!(
                    "body '{key}' array expects non-negative i64, got {other:?}"
                ))),
            })
            .collect(),
        Some(other) => Err(fe(format!("body '{key}' expects array, got {other:?}"))),
        None => Err(fe(format!("body is missing required key '{key}'"))),
    }
}

fn attrlist_from_attr(attr: Option<&Attr>, key: &str) -> Result<AttrList, FrontendError> {
    let Some(attr) = attr else {
        return Ok(AttrList::default());
    };
    let Attr::Array(items) = attr else {
        return Err(fe(format!("attribute '{key}' expects array, got {attr:?}")));
    };
    let mut defs = Vec::with_capacity(items.len());
    for item in items {
        let Attr::Dict(map) = item else {
            return Err(fe(format!(
                "attribute '{key}' entries expect dict, got {item:?}"
            )));
        };
        let name = get_str(map, "name")?.to_string();
        let defval = get_str(map, "value")?.to_string();
        let print = match map.get("print") {
            Some(Attr::Bool(value)) => *value,
            Some(other) => {
                return Err(fe(format!(
                    "attribute '{key}' print expects bool: {other:?}"
                )));
            }
            None => false,
        };
        let html = match map.get("html") {
            Some(Attr::Bool(value)) => *value,
            Some(other) => {
                return Err(fe(format!(
                    "attribute '{key}' html expects bool: {other:?}"
                )));
            }
            None => false,
        };
        defs.push(AttrDef {
            name,
            defval,
            print,
            html,
        });
    }
    Ok(AttrList::from_defs(defs))
}

fn body_attrlist(body: &BTreeMap<String, Attr>, key: &str) -> Result<AttrList, FrontendError> {
    attrlist_from_attr(body.get(key), key)
}

fn attrs_lists_body(
    body: &BTreeMap<String, Attr>,
) -> Result<crate::cgraph::model::AttrLists, FrontendError> {
    Ok(crate::cgraph::model::AttrLists {
        graph: body_attrlist(body, "dot_graph_attributes")?,
        node: body_attrlist(body, "dot_node_attributes")?,
        edge: body_attrlist(body, "dot_edge_attributes")?,
        own: body_attrlist(body, "dot_own_attributes")?,
    })
}

fn parse_events_from_attr(
    attr: Option<&Attr>,
    key: &str,
) -> Result<Vec<ParseEvent>, FrontendError> {
    let Some(attr) = attr else {
        return Ok(Vec::new());
    };
    let Attr::Array(items) = attr else {
        return Err(fe(format!("attribute '{key}' expects array, got {attr:?}")));
    };
    let mut events = Vec::with_capacity(items.len());
    for item in items {
        let Attr::Str(text) = item else {
            return Err(fe(format!(
                "attribute '{key}' entries expect str, got {item:?}"
            )));
        };
        match text.as_str() {
            "GraphOpen" => events.push(ParseEvent::GraphOpen),
            "SubgraphOpen" => events.push(ParseEvent::SubgraphOpen),
            other => {
                if let Some(rest) = other.strip_prefix("Node:") {
                    let id = rest
                        .parse::<usize>()
                        .map_err(|_| fe(format!("invalid Node parse event '{other}'")))?;
                    events.push(ParseEvent::Node(id));
                } else {
                    return Err(fe(format!("unknown parse event '{other}'")));
                }
            }
        }
    }
    Ok(events)
}

fn cmd_attrs_from_attr(
    attr: Option<&Attr>,
    key: &str,
) -> Result<Vec<(String, String)>, FrontendError> {
    let Some(attr) = attr else {
        return Ok(Vec::new());
    };
    let Attr::Array(items) = attr else {
        return Err(fe(format!("attribute '{key}' expects array, got {attr:?}")));
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Attr::Dict(map) = item else {
            return Err(fe(format!(
                "attribute '{key}' entries expect dict, got {item:?}"
            )));
        };
        out.push((
            get_str(map, "name")?.to_string(),
            get_str(map, "value")?.to_string(),
        ));
    }
    Ok(out)
}

fn parse_graph_kind(text: &str) -> Result<GraphKind, FrontendError> {
    match text {
        "digraph" => Ok(GraphKind::Digraph),
        "graph" => Ok(GraphKind::Graph),
        other => Err(fe(format!("unknown DOT graph kind '{other}'"))),
    }
}

fn node_dict_key(name: &str, html: bool) -> String {
    if html {
        format!("\u{E000}{name}")
    } else {
        name.to_string()
    }
}

fn apply_graph_body(graph: &mut Graph, body: &BTreeMap<String, Attr>) -> Result<(), FrontendError> {
    let kind = parse_graph_kind(get_str(body, "kind")?)?;
    let strict = get_bool(body, "dot_strict")?;
    let seq = get_int(body, "dot_seq")?.max(0) as u64;
    graph.kind = kind;
    graph.strict = strict;
    graph.seq = seq;
    graph.attrs = attrs_lists_body(body)?;
    graph.parse_events = parse_events_from_attr(body.get("dot_parse_events"), "dot_parse_events")?;
    graph.cmd_graph_attrs =
        cmd_attrs_from_attr(body.get("dot_cmd_graph_attrs"), "dot_cmd_graph_attrs")?;
    Ok(())
}

/// Reconstruct a cgraph `Graph` from a DOT Drawing IR module produced by
/// [`graph_to_module`].  Returns an error (never panics) when the module is
/// not a well-formed DOT document.  Mapped fields (node table, edges, ports,
/// cluster tree and membership, all AttrLists with `print`/`html` flags,
/// graph kind/strict/name, parse events, command graph attrs) round-trip
/// losslessly; layout geometry is not reconstructed (the returned Graph has
/// the default empty layout).
pub fn module_to_graph(module: &Module) -> Result<Graph, FrontendError> {
    let document = module
        .ops
        .iter()
        .find(|op| op.name == "diagram.document")
        .ok_or_else(|| fe("module has no diagram.document op"))?;
    match document.attrs.get("kind") {
        Some(Attr::Str(kind)) if kind == FRONTEND_ID => {}
        Some(other) => return Err(fe(format!("diagram.document kind is not 'dot': {other:?}"))),
        None => return Err(fe("diagram.document has no kind attribute")),
    }
    let doc_name = match document.attrs.get("name") {
        Some(Attr::Str(name)) => Some(name.clone()),
        _ => None,
    };
    let region = document
        .regions
        .first()
        .ok_or_else(|| fe("diagram.document has no body region"))?;

    let cluster_ops: Vec<(&Operation, BTreeMap<String, Attr>, Vec<usize>)> = region
        .ops
        .iter()
        .filter(|op| op.name == "diagram.cluster")
        .map(|op| {
            let body = body_of(op)?.clone();
            let path = get_int_array(&body, "dot_path")?;
            Ok((op, body, path))
        })
        .collect::<Result<_, FrontendError>>()?;
    let (root_op, root_body, _root_path) = cluster_ops
        .iter()
        .find(|(_, _, path)| path.is_empty())
        .ok_or_else(|| fe("DOT module has no root graph cluster"))?;
    let root_cluster_id = match root_op.attrs.get("id") {
        Some(Attr::Str(id)) => id.clone(),
        _ => "graph:root".to_string(),
    };
    let root_kind = parse_graph_kind(get_str(root_body, "kind")?)?;
    let root_strict = get_bool(root_body, "dot_strict")?;
    let root_name = match get_str(root_body, "dot_name") {
        Ok(name) => name.to_string(),
        Err(_) => doc_name.unwrap_or_else(|| "root".to_string()),
    };
    let root_name_html = get_bool(root_body, "dot_name_html").unwrap_or(false);
    let mut root = Graph::new_with_html(root_kind, &root_name, root_name_html, root_strict);
    apply_graph_body(&mut root, root_body)?;

    let mut expected_to_actual: BTreeMap<Vec<usize>, Vec<usize>> = BTreeMap::new();
    expected_to_actual.insert(Vec::new(), Vec::new());
    let mut cluster_ids: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    cluster_ids.insert(root_cluster_id, Vec::new());
    let mut subgraph_ops: Vec<(&Operation, &BTreeMap<String, Attr>, &Vec<usize>)> = cluster_ops
        .iter()
        .filter(|(_, _, path)| !path.is_empty())
        .map(|(op, body, path)| (*op, body, path))
        .collect();
    subgraph_ops.sort_by(|a, b| a.2.cmp(b.2));

    for (op, body, expected_path) in subgraph_ops {
        let parent_expected = &expected_path[..expected_path.len() - 1];
        let parent_actual = expected_to_actual.get(parent_expected).ok_or_else(|| {
            fe(format!(
                "cluster parent path {parent_expected:?} was not created"
            ))
        })?;
        let name = get_str(body, "dot_name")?;
        let name_html = get_bool(body, "dot_name_html")?;
        let idx = root.open_subgraph_html(parent_actual, Some(name), name_html);
        let mut actual_path = parent_actual.clone();
        actual_path.push(idx);
        let sub = root.subgraph_mut(&actual_path);
        sub.name = name.to_string();
        sub.name_html = name_html;
        apply_graph_body(sub, body)?;
        if let Some(Attr::Str(id)) = op.attrs.get("id") {
            cluster_ids.insert(id.clone(), actual_path.clone());
        }
        expected_to_actual.insert(expected_path.clone(), actual_path);
    }

    // Nodes in dot_index order (left-to-right creation order).
    let mut node_ops: Vec<(&Operation, BTreeMap<String, Attr>, i64)> = region
        .ops
        .iter()
        .filter(|op| op.name == "diagram.node")
        .map(|op| {
            let body = body_of(op)?.clone();
            let index = get_int(&body, "dot_index")?;
            Ok((op, body, index))
        })
        .collect::<Result<_, FrontendError>>()?;
    node_ops.sort_by_key(|(_, _, index)| *index);
    let mut recorded_to_node: BTreeMap<usize, NodeId> = BTreeMap::new();
    let mut ssa_to_node: BTreeMap<ValueId, NodeId> = BTreeMap::new();
    let mut id_attr_to_node: BTreeMap<String, NodeId> = BTreeMap::new();
    let mut pending_attrs: Vec<(NodeId, AttrList)> = Vec::new();
    for (op, body, index) in node_ops {
        let name = get_str(&body, "dot_name")?.to_string();
        let html = get_bool(&body, "dot_html")?;
        let node_id = root.add_node_html(&[], &name, html);
        if index < 0 {
            return Err(fe(format!("negative node index {index}")));
        }
        recorded_to_node.insert(index as usize, node_id);
        if let Some((ssa, _)) = op.results.first() {
            ssa_to_node.insert(*ssa, node_id);
        }
        if let Some(Attr::Str(id)) = op.attrs.get("id") {
            id_attr_to_node.insert(id.clone(), node_id);
        }
        let attrs = attrlist_from_attr(body.get("attributes"), "attributes")?;
        pending_attrs.push((node_id, attrs));
    }
    for (node_id, attrs) in pending_attrs {
        root.node_mut(node_id).attrs = attrs;
    }

    // Restore node membership dictionaries per graph.
    for (_op, body, expected_path) in cluster_ops.iter() {
        let actual_path = expected_to_actual
            .get(expected_path.as_slice())
            .ok_or_else(|| fe(format!("cluster path {expected_path:?} was not created")))?;
        let recorded_nodes = get_int_array(body, "dot_nodes")?;
        let mut dict: Dict<NodeId> = Dict::new();
        for recorded in recorded_nodes {
            let node_id = *recorded_to_node
                .get(&recorded)
                .ok_or_else(|| fe(format!("cluster references unknown node index {recorded}")))?;
            let node = root.node(node_id);
            let key = node_dict_key(&node.name, node.html);
            dict.insert(&key, node_id);
        }
        root.subgraph_mut(actual_path).nodes = dict;
    }

    // Edges grouped by owning cluster, then ordered by dot_order.
    let mut bins: BTreeMap<Vec<usize>, Vec<(i64, Edge)>> = BTreeMap::new();
    for op in region.ops.iter().filter(|op| op.name == "diagram.edge") {
        let body = body_of(op)?;
        let scope_id = get_str(body, "dot_scope")?;
        let scope_path = cluster_ids
            .get(scope_id)
            .ok_or_else(|| fe(format!("edge references unknown scope '{scope_id}'")))?
            .clone();
        let order = get_int(body, "dot_order")?;
        let tail = resolve_edge_endpoint(op, 0, "source_id", &ssa_to_node, &id_attr_to_node)?;
        let head = resolve_edge_endpoint(op, 1, "target_id", &ssa_to_node, &id_attr_to_node)?;
        let key = match op.attrs.get("name") {
            Some(Attr::Str(name)) => name.clone(),
            _ => "%0".to_string(),
        };
        let attrs = attrlist_from_attr(body.get("attributes"), "attributes")?;
        bins.entry(scope_path).or_default().push((
            order,
            Edge {
                tail,
                head,
                key,
                attrs,
            },
        ));
    }
    for (path, mut edges) in bins {
        edges.sort_by_key(|(order, _)| *order);
        let list: Vec<Edge> = edges.into_iter().map(|(_, edge)| edge).collect();
        if path.is_empty() {
            root.edges = list;
        } else {
            root.subgraph_mut(&path).edges.extend(list);
        }
    }
    Ok(root)
}

fn resolve_edge_endpoint(
    op: &Operation,
    operand_index: usize,
    id_attr: &str,
    ssa_to_node: &BTreeMap<ValueId, NodeId>,
    id_attr_to_node: &BTreeMap<String, NodeId>,
) -> Result<NodeId, FrontendError> {
    if let Some(ssa) = op.operands.get(operand_index)
        && let Some(node_id) = ssa_to_node.get(ssa)
    {
        return Ok(*node_id);
    }
    if let Some(Attr::Str(id)) = op.attrs.get(id_attr)
        && let Some(node_id) = id_attr_to_node.get(id)
    {
        return Ok(*node_id);
    }
    Err(fe(format!(
        "{} edge endpoint #{operand_index} ({id_attr}) cannot be resolved",
        op.name
    )))
}
