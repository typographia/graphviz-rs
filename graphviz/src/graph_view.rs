//! Shared Drawing IR -> cgraph `Graph` view/façade construction (T-081).
//!
//! Frontend bridges read a verified `diagram.*` module through
//! [`DiagramGraphView`] and build the cgraph storage façade through
//! [`GraphFacade`]. Dialect-specific style payloads and profile attributes
//! stay in the adapter, while cluster paths, node tables and edge insertion
//! use one implementation shared by DOT and D2.

use crate::cgraph::model::{AttrCat, AttrList, Edge, Graph, GraphKind, NodeId};
use drawing_ir::{Attr, FrontendError, Module, Operation, ValueId};
use std::collections::BTreeMap;

pub struct DiagramElement<'a> {
    pub op: &'a Operation,
    pub id: String,
    pub parent_id: Option<String>,
}

pub struct DiagramGraphView<'a> {
    pub document: &'a Operation,
    pub body: &'a [Operation],
    pub clusters: Vec<DiagramElement<'a>>,
    pub nodes: Vec<DiagramElement<'a>>,
    pub edges: Vec<DiagramElement<'a>>,
}

impl<'a> DiagramGraphView<'a> {
    pub fn new(module: &'a Module, frontend: &str) -> Result<Self, FrontendError> {
        let document = module
            .ops
            .iter()
            .find(|op| op.name == "diagram.document")
            .ok_or_else(|| FrontendError::new(frontend, "module has no diagram.document root"))?;
        let body = document
            .regions
            .first()
            .map(|region| region.ops.as_slice())
            .ok_or_else(|| FrontendError::new(frontend, "diagram.document has no body region"))?;
        let mut clusters = Vec::new();
        let mut nodes = Vec::new();
        let mut edges = Vec::new();
        for op in body {
            let element = DiagramElement {
                op,
                id: attr_str(op.attrs.get("id"))
                    .unwrap_or(match op.name.as_str() {
                        "diagram.cluster" => "cluster",
                        "diagram.node" => "node",
                        _ => "edge",
                    })
                    .to_string(),
                parent_id: attr_str(op.attrs.get("parent_id")).map(str::to_string),
            };
            match op.name.as_str() {
                "diagram.cluster" => clusters.push(element),
                "diagram.node" => nodes.push(element),
                "diagram.edge" => edges.push(element),
                _ => {}
            }
        }
        Ok(DiagramGraphView {
            document,
            body,
            clusters,
            nodes,
            edges,
        })
    }

    pub fn value_ids(&self, module: &Module) -> BTreeMap<ValueId, String> {
        drawing_ir::semantics::value_id_map(module)
    }

    pub fn edge_endpoint_id(
        &self,
        op: &Operation,
        index: usize,
        ids: &BTreeMap<ValueId, String>,
    ) -> Option<String> {
        drawing_ir::semantics::edge_endpoint_id(op, index, ids).map(str::to_string)
    }
}

fn attr_str(attr: Option<&Attr>) -> Option<&str> {
    match attr {
        Some(Attr::Str(value)) => Some(value.as_str()),
        _ => None,
    }
}

pub struct GraphFacade {
    graph: Graph,
    cluster_paths: BTreeMap<String, Vec<usize>>,
    node_ids: BTreeMap<String, NodeId>,
}

impl GraphFacade {
    pub fn new(kind: GraphKind, name: &str, strict: bool) -> Self {
        GraphFacade {
            graph: Graph::new(kind, name, strict),
            cluster_paths: BTreeMap::new(),
            node_ids: BTreeMap::new(),
        }
    }

    pub fn new_with_html(kind: GraphKind, name: &str, name_html: bool, strict: bool) -> Self {
        GraphFacade {
            graph: Graph::new_with_html(kind, name, name_html, strict),
            cluster_paths: BTreeMap::new(),
            node_ids: BTreeMap::new(),
        }
    }

    pub fn graph(&self) -> &Graph {
        &self.graph
    }

    pub fn graph_mut(&mut self) -> &mut Graph {
        &mut self.graph
    }

    pub fn declare_node_edge_attrs(&mut self, names: &[&str]) {
        for name in names {
            self.graph.declare_attr(&[], AttrCat::Node, name);
            self.graph.declare_attr(&[], AttrCat::Edge, name);
        }
    }

    pub fn cluster_path(&self, id: &str) -> Option<&Vec<usize>> {
        self.cluster_paths.get(id)
    }

    pub fn register_cluster_path(&mut self, id: &str, path: Vec<usize>) {
        self.cluster_paths.insert(id.to_string(), path);
    }

    pub fn open_cluster_at(
        &mut self,
        id: &str,
        parent_path: &[usize],
        name: &str,
        name_html: bool,
    ) -> Vec<usize> {
        let idx = self
            .graph
            .open_subgraph_html(parent_path, Some(name), name_html);
        let mut path = parent_path.to_vec();
        path.push(idx);
        self.cluster_paths.insert(id.to_string(), path.clone());
        path
    }

    pub fn append_cluster_at(
        &mut self,
        parent_path: &[usize],
        name: &str,
        name_html: bool,
    ) -> Vec<usize> {
        let idx = self
            .graph
            .append_subgraph_html(parent_path, name, name_html);
        let mut path = parent_path.to_vec();
        path.push(idx);
        path
    }

    pub fn open_cluster(
        &mut self,
        id: &str,
        parent_id: Option<&str>,
        name: &str,
        name_html: bool,
    ) -> Vec<usize> {
        let parent_path = parent_id
            .and_then(|pid| self.cluster_paths.get(pid))
            .cloned()
            .unwrap_or_default();
        self.open_cluster_at(id, &parent_path, name, name_html)
    }

    pub fn add_node_at(
        &mut self,
        key: &str,
        parent_path: &[usize],
        name: &str,
        html: bool,
    ) -> NodeId {
        let id = self.graph.add_node_html(parent_path, name, html);
        self.node_ids.insert(key.to_string(), id);
        id
    }

    pub fn add_node_in_cluster(
        &mut self,
        key: &str,
        parent_id: Option<&str>,
        name: &str,
        html: bool,
    ) -> NodeId {
        let parent_path = parent_id
            .and_then(|pid| self.cluster_paths.get(pid))
            .cloned()
            .unwrap_or_default();
        self.add_node_at(key, &parent_path, name, html)
    }

    pub fn node_id(&self, key: &str) -> Option<NodeId> {
        self.node_ids.get(key).copied()
    }

    pub fn node_mut(&mut self, id: NodeId) -> &mut crate::cgraph::model::Node {
        self.graph.node_mut(id)
    }

    pub fn push_edge_at(&mut self, path: &[usize], edge: Edge) {
        if path.is_empty() {
            self.graph.edges.push(edge);
        } else {
            self.graph.subgraph_mut(path).edges.push(edge);
        }
    }

    pub fn push_edge_root(&mut self, edge: Edge) {
        self.graph.edges.push(edge);
    }

    pub fn finish(self) -> Graph {
        self.graph
    }
}

pub fn apply_style_props(attrs: &mut AttrList, props: &BTreeMap<String, String>) {
    for (key, value) in props {
        let Some(suffix) = key.strip_prefix("style.") else {
            continue;
        };
        match suffix {
            "fill" => {
                attrs.set("fillcolor", value);
            }
            "stroke" => {
                attrs.set("color", value);
            }
            "stroke-width" => {
                attrs.set("penwidth", value);
            }
            "font-color" => {
                attrs.set("fontcolor", value);
            }
            "font-size" => {
                attrs.set("fontsize", value);
            }
            "opacity" => {
                attrs.set("opacity", value);
            }
            "stroke-dash" => {
                attrs.set("style", "dashed");
            }
            "bold" if value == "true" => {
                attrs.set("fontweight", "bold");
            }
            _ => {}
        }
    }
}
