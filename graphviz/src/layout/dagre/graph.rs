//! Internal graph model for the dagre engine.
//!
//! Mirrors the dagrejs/graphlib 4 chains used by dagre 3.1.1: insertion order
//! for nodes and edges, named multigraph edges, compound parent/child
//! relationships, and JavaScript object key ordering for string node names.
use std::collections::{HashMap, HashSet};

pub(crate) type Pt = (f64, f64);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct EdgeRef {
    pub v: String,
    pub w: String,
    pub name: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct EdgeLabel {
    pub points: Option<Vec<Pt>>,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub minlen: Option<f64>,
    pub weight: Option<f64>,
    pub labelpos: Option<String>,
    pub labeloffset: Option<f64>,
    pub label_rank: Option<f64>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub reversed: bool,
    pub forward_name: Option<String>,
    pub nesting_edge: bool,
    pub cutvalue: Option<f64>,
    pub num: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DummyKind {
    Root,
    Edge,
    Border,
    EdgeLabel,
    EdgeProxy,
    SelfEdge,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BorderType {
    BorderLeft,
    BorderRight,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct NodeLabel {
    pub width: f64,
    pub height: f64,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub rank: Option<f64>,
    pub order: Option<f64>,
    pub min_rank: Option<f64>,
    pub max_rank: Option<f64>,
    pub dummy: Option<DummyKind>,
    pub border_type: Option<BorderType>,
    pub border_top: Option<String>,
    pub border_bottom: Option<String>,
    pub border_left: Vec<Option<String>>,
    pub border_right: Vec<Option<String>>,
    pub labelpos: Option<String>,
    pub edge_label: Option<EdgeLabel>,
    pub edge_obj: Option<EdgeRef>,
    pub e: Option<EdgeRef>,
    pub self_edges: Vec<(EdgeRef, EdgeLabel)>,
    pub tree_parent: Option<String>,
    pub low: Option<i32>,
    pub lim: Option<i32>,
    pub bl_proxy: Option<String>,
    pub br_proxy: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct GraphLabel {
    pub rankdir: Option<String>,
    pub align: Option<String>,
    pub ranker: Option<String>,
    pub acyclicer: Option<String>,
    pub rankalign: Option<String>,
    pub tie_keep_first: bool,
    pub nodesep: Option<f64>,
    pub edgesep: Option<f64>,
    pub ranksep: Option<f64>,
    pub marginx: Option<f64>,
    pub marginy: Option<f64>,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub max_rank: Option<f64>,
    pub nesting_root: Option<String>,
    pub node_rank_factor: Option<f64>,
    pub dummy_chains: Vec<String>,
    pub layer_root: Option<String>,
}

#[derive(Clone)]
struct DNode {
    name: String,
    label: NodeLabel,
    parent: Option<String>,
    children: Vec<String>,
    in_edges: Vec<usize>,
    out_edges: Vec<usize>,
    preds: Vec<(String, u32)>,
    succs: Vec<(String, u32)>,
}

#[derive(Clone)]
struct DEdge {
    v: String,
    w: String,
    name: Option<String>,
    label: EdgeLabel,
}

#[derive(Clone)]
pub(crate) struct DagGraph {
    directed: bool,
    multigraph: bool,
    compound: bool,
    nodes: Vec<Option<DNode>>,
    node_index: HashMap<String, usize>,
    root_children: Vec<String>,
    edges: Vec<Option<DEdge>>,
    edge_index: HashMap<(String, String, Option<String>), usize>,
    pub graph: GraphLabel,
    node_count: usize,
    edge_count: usize,
}

fn js_array_index(s: &str) -> Option<u64> {
    if s.is_empty() || s.len() > 10 {
        return None;
    }
    let bytes = s.as_bytes();
    if bytes.len() > 1 && bytes[0] == b'0' {
        return None;
    }
    let mut val: u64 = 0;
    for &b in bytes {
        if !b.is_ascii_digit() {
            return None;
        }
        val = val * 10 + u64::from(b - b'0');
        if val > 4_294_967_294 {
            return None;
        }
    }
    Some(val)
}

/// Sort names the way JavaScript enumerates plain-object string keys: array
/// index keys in ascending numeric order first, then other keys by insertion
/// position.
pub(crate) fn js_order(items: Vec<(String, usize)>) -> Vec<String> {
    let mut indexed: Vec<(u64, usize, String)> = Vec::new();
    let mut plain: Vec<(usize, String)> = Vec::new();
    for (name, seq) in items {
        if let Some(idx) = js_array_index(&name) {
            indexed.push((idx, seq, name));
        } else {
            plain.push((seq, name));
        }
    }
    indexed.sort_by_key(|(idx, seq, _)| (*idx, *seq));
    plain.sort_by_key(|(seq, _)| *seq);
    let mut out = Vec::with_capacity(indexed.len() + plain.len());
    out.extend(indexed.into_iter().map(|(_, _, name)| name));
    out.extend(plain.into_iter().map(|(_, name)| name));
    out
}

impl DagGraph {
    pub fn new(directed: bool, multigraph: bool, compound: bool) -> DagGraph {
        DagGraph {
            directed,
            multigraph,
            compound,
            nodes: Vec::new(),
            node_index: HashMap::new(),
            root_children: Vec::new(),
            edges: Vec::new(),
            edge_index: HashMap::new(),
            graph: GraphLabel::default(),
            node_count: 0,
            edge_count: 0,
        }
    }

    pub fn is_multigraph(&self) -> bool {
        self.multigraph
    }
    pub fn node_count(&self) -> usize {
        self.node_count
    }

    fn canonical_pair(&self, v: &str, w: &str) -> (String, String) {
        if !self.directed && v > w {
            (w.to_string(), v.to_string())
        } else {
            (v.to_string(), w.to_string())
        }
    }

    fn canonical_name(&self, name: Option<&str>) -> Option<String> {
        if self.multigraph {
            name.map(|s| s.to_string())
        } else {
            None
        }
    }

    fn key_for(&self, v: &str, w: &str, name: Option<&str>) -> (String, String, Option<String>) {
        let (cv, cw) = self.canonical_pair(v, w);
        (cv, cw, self.canonical_name(name))
    }

    pub fn has_node(&self, v: &str) -> bool {
        self.node_index.contains_key(v)
    }

    pub fn nodes(&self) -> Vec<String> {
        let mut items = Vec::with_capacity(self.node_count);
        for (id, slot) in self.nodes.iter().enumerate() {
            if let Some(n) = slot {
                items.push((n.name.clone(), id));
            }
        }
        js_order(items)
    }

    pub fn node(&self, v: &str) -> &NodeLabel {
        let id = *self.node_index.get(v).expect("dagre: missing node");
        &self.nodes[id].as_ref().expect("dagre: dead node").label
    }

    pub fn node_mut(&mut self, v: &str) -> &mut NodeLabel {
        let id = *self.node_index.get(v).expect("dagre: missing node");
        &mut self.nodes[id].as_mut().expect("dagre: dead node").label
    }

    pub fn node_opt(&self, v: &str) -> Option<&NodeLabel> {
        self.node_index
            .get(v)
            .and_then(|id| self.nodes[*id].as_ref())
            .map(|n| &n.label)
    }

    pub fn set_node(&mut self, v: &str, label: NodeLabel) {
        if let Some(&id) = self.node_index.get(v) {
            if let Some(n) = self.nodes[id].as_mut() {
                n.label = label;
            }
            return;
        }
        let id = self.nodes.len();
        self.nodes.push(Some(DNode {
            name: v.to_string(),
            label,
            parent: None,
            children: Vec::new(),
            in_edges: Vec::new(),
            out_edges: Vec::new(),
            preds: Vec::new(),
            succs: Vec::new(),
        }));
        self.node_index.insert(v.to_string(), id);
        if self.compound {
            self.root_children.push(v.to_string());
        }
        self.node_count += 1;
    }

    fn ensure_node(&mut self, v: &str) -> usize {
        if let Some(&id) = self.node_index.get(v) {
            return id;
        }
        self.set_node(v, NodeLabel::default());
        *self.node_index.get(v).expect("dagre: inserted node")
    }

    pub fn has_edge_simple(&self, v: &str, w: &str) -> bool {
        let key = self.key_for(v, w, None);
        self.edge_index.contains_key(&key)
    }

    pub fn edge(&self, e: &EdgeRef) -> Option<&EdgeLabel> {
        let key = self.key_for(&e.v, &e.w, e.name.as_deref());
        self.edge_index
            .get(&key)
            .and_then(|id| self.edges[*id].as_ref())
            .map(|e| &e.label)
    }

    pub fn edge_mut(&mut self, e: &EdgeRef) -> Option<&mut EdgeLabel> {
        let key = self.key_for(&e.v, &e.w, e.name.as_deref());
        let id = *self.edge_index.get(&key)?;
        self.edges[id].as_mut().map(|e| &mut e.label)
    }

    pub fn edge_by(&self, v: &str, w: &str) -> Option<&EdgeLabel> {
        let key = self.key_for(v, w, None);
        self.edge_index
            .get(&key)
            .and_then(|id| self.edges[*id].as_ref())
            .map(|e| &e.label)
    }

    pub fn edges(&self) -> Vec<EdgeRef> {
        let mut out = Vec::with_capacity(self.edge_count);
        for e in self.edges.iter().flatten() {
            out.push(EdgeRef {
                v: e.v.clone(),
                w: e.w.clone(),
                name: e.name.clone(),
            });
        }
        out
    }

    fn adj_edge_refs(&self, ids: &[usize]) -> Vec<EdgeRef> {
        let mut out = Vec::with_capacity(ids.len());
        for &id in ids {
            if let Some(e) = self.edges[id].as_ref() {
                out.push(EdgeRef {
                    v: e.v.clone(),
                    w: e.w.clone(),
                    name: e.name.clone(),
                });
            }
        }
        out
    }

    fn node_id(&self, v: &str) -> Option<usize> {
        self.node_index.get(v).copied()
    }

    pub fn out_edges(&self, v: &str) -> Vec<EdgeRef> {
        match self.node_id(v) {
            Some(id) => {
                let ids = self.nodes[id]
                    .as_ref()
                    .map(|n| n.out_edges.clone())
                    .unwrap_or_default();
                self.adj_edge_refs(&ids)
            }
            None => Vec::new(),
        }
    }

    pub fn in_edges(&self, v: &str) -> Vec<EdgeRef> {
        match self.node_id(v) {
            Some(id) => {
                let ids = self.nodes[id]
                    .as_ref()
                    .map(|n| n.in_edges.clone())
                    .unwrap_or_default();
                self.adj_edge_refs(&ids)
            }
            None => Vec::new(),
        }
    }

    pub fn node_edges(&self, v: &str) -> Vec<EdgeRef> {
        let Some(id) = self.node_id(v) else {
            return Vec::new();
        };
        let node = self.nodes[id].as_ref().expect("dagre: dead node");
        let mut out = Vec::with_capacity(node.in_edges.len() + node.out_edges.len());
        let mut seen: HashSet<usize> = HashSet::new();
        for &eid in node.in_edges.iter().chain(node.out_edges.iter()) {
            if seen.insert(eid) {
                if let Some(e) = self.edges[eid].as_ref() {
                    out.push(EdgeRef {
                        v: e.v.clone(),
                        w: e.w.clone(),
                        name: e.name.clone(),
                    });
                }
            }
        }
        out
    }

    fn pred_add(&mut self, id: usize, neighbor: &str) {
        let node = self.nodes[id].as_mut().expect("dagre: dead node");
        if let Some(slot) = node.preds.iter_mut().find(|(n, _)| n == neighbor) {
            slot.1 += 1;
        } else {
            node.preds.push((neighbor.to_string(), 1));
        }
    }

    fn succ_add(&mut self, id: usize, neighbor: &str) {
        let node = self.nodes[id].as_mut().expect("dagre: dead node");
        if let Some(slot) = node.succs.iter_mut().find(|(n, _)| n == neighbor) {
            slot.1 += 1;
        } else {
            node.succs.push((neighbor.to_string(), 1));
        }
    }

    fn pred_remove(&mut self, id: usize, neighbor: &str) {
        let node = self.nodes[id].as_mut().expect("dagre: dead node");
        if let Some(pos) = node.preds.iter().position(|(n, _)| n == neighbor) {
            if node.preds[pos].1 <= 1 {
                node.preds.remove(pos);
            } else {
                node.preds[pos].1 -= 1;
            }
        }
    }

    fn succ_remove(&mut self, id: usize, neighbor: &str) {
        let node = self.nodes[id].as_mut().expect("dagre: dead node");
        if let Some(pos) = node.succs.iter().position(|(n, _)| n == neighbor) {
            if node.succs[pos].1 <= 1 {
                node.succs.remove(pos);
            } else {
                node.succs[pos].1 -= 1;
            }
        }
    }

    pub fn predecessors(&self, v: &str) -> Vec<String> {
        let Some(id) = self.node_id(v) else {
            return Vec::new();
        };
        let node = self.nodes[id].as_ref().expect("dagre: dead node");
        let items = node
            .preds
            .iter()
            .enumerate()
            .filter(|(_, (_, c))| *c > 0)
            .map(|(i, (n, _))| (n.clone(), i))
            .collect();
        js_order(items)
    }

    pub fn successors(&self, v: &str) -> Vec<String> {
        let Some(id) = self.node_id(v) else {
            return Vec::new();
        };
        let node = self.nodes[id].as_ref().expect("dagre: dead node");
        let items = node
            .succs
            .iter()
            .enumerate()
            .filter(|(_, (_, c))| *c > 0)
            .map(|(i, (n, _))| (n.clone(), i))
            .collect();
        js_order(items)
    }

    pub fn neighbors(&self, v: &str) -> Vec<String> {
        let preds = self.predecessors(v);
        let succs = self.successors(v);
        let mut seen: HashSet<String> = HashSet::new();
        let mut out = Vec::new();
        for n in preds.into_iter().chain(succs) {
            if seen.insert(n.clone()) {
                out.push(n);
            }
        }
        out
    }

    pub fn sources(&self) -> Vec<String> {
        let mut out = Vec::new();
        for v in self.nodes() {
            if self.in_edges(&v).is_empty() {
                out.push(v);
            }
        }
        out
    }

    pub fn set_edge(&mut self, v: &str, w: &str, label: EdgeLabel, name: Option<&str>) -> EdgeRef {
        self.set_edge_impl(v, w, label, name)
    }

    fn set_edge_impl(&mut self, v: &str, w: &str, label: EdgeLabel, name: Option<&str>) -> EdgeRef {
        let (cv, cw, cname) = self.key_for(v, w, name);
        let key = (cv.clone(), cw.clone(), cname.clone());
        if let Some(&id) = self.edge_index.get(&key) {
            if let Some(e) = self.edges[id].as_mut() {
                e.label = label;
            }
            return EdgeRef {
                v: cv,
                w: cw,
                name: cname,
            };
        }
        let vid = self.ensure_node(&cv);
        let wid = self.ensure_node(&cw);
        let id = self.edges.len();
        self.edges.push(Some(DEdge {
            v: cv.clone(),
            w: cw.clone(),
            name: cname.clone(),
            label,
        }));
        self.edge_index.insert(key, id);
        self.nodes[vid].as_mut().expect("node").out_edges.push(id);
        self.nodes[wid].as_mut().expect("node").in_edges.push(id);
        self.succ_add(vid, &cw);
        self.pred_add(wid, &cv);
        self.edge_count += 1;
        EdgeRef {
            v: cv,
            w: cw,
            name: cname,
        }
    }

    pub fn set_edge_ref(&mut self, e: &EdgeRef, label: EdgeLabel) -> EdgeRef {
        self.set_edge(&e.v, &e.w, label, e.name.as_deref())
    }

    pub fn remove_edge(&mut self, e: &EdgeRef) -> Option<EdgeLabel> {
        let key = self.key_for(&e.v, &e.w, e.name.as_deref());
        let id = self.edge_index.remove(&key)?;
        let edge = self.edges[id].take()?;
        if let Some(&vid) = self.node_index.get(&edge.v) {
            if let Some(n) = self.nodes[vid].as_mut() {
                n.out_edges.retain(|&x| x != id);
            }
            self.succ_remove(vid, &edge.w);
        }
        if let Some(&wid) = self.node_index.get(&edge.w) {
            if let Some(n) = self.nodes[wid].as_mut() {
                n.in_edges.retain(|&x| x != id);
            }
            self.pred_remove(wid, &edge.v);
        }
        self.edge_count -= 1;
        Some(edge.label)
    }

    pub fn remove_edge_simple(&mut self, v: &str, w: &str) {
        let e = EdgeRef {
            v: v.to_string(),
            w: w.to_string(),
            name: None,
        };
        self.remove_edge(&e);
    }

    pub fn parent(&self, v: &str) -> Option<String> {
        if !self.compound {
            return None;
        }
        self.node_id(v)
            .and_then(|id| self.nodes[id].as_ref())
            .and_then(|n| n.parent.clone())
    }

    pub fn children(&self, v: &str) -> Vec<String> {
        if !self.compound {
            return Vec::new();
        }
        let Some(id) = self.node_id(v) else {
            return Vec::new();
        };
        let Some(node) = self.nodes[id].as_ref() else {
            return Vec::new();
        };
        let items = node
            .children
            .iter()
            .enumerate()
            .map(|(i, c)| (c.clone(), i))
            .collect();
        js_order(items)
    }

    pub fn root_children(&self) -> Vec<String> {
        if !self.compound {
            return self.nodes();
        }
        let items = self
            .root_children
            .iter()
            .enumerate()
            .map(|(i, c)| (c.clone(), i))
            .collect();
        js_order(items)
    }

    pub fn set_parent(&mut self, v: &str, parent: Option<&str>) {
        assert!(self.compound, "dagre: setParent in non-compound graph");
        if let Some(p) = parent {
            let mut cur = Some(p.to_string());
            while let Some(name) = cur {
                assert!(
                    name != v,
                    "dagre: setting {p} as parent of {v} would create a cycle"
                );
                cur = self.parent(&name);
            }
            self.ensure_node(p);
        }
        self.ensure_node(v);
        let vid = self.node_id(v).expect("dagre: node");
        let old_parent = self.nodes[vid].as_ref().and_then(|n| n.parent.clone());
        self.remove_from_parent_child_list(v, old_parent.as_deref());
        self.nodes[vid].as_mut().expect("node").parent = parent.map(|s| s.to_string());
        match parent {
            Some(p) => {
                let pid = self.node_id(p).expect("dagre: parent");
                self.nodes[pid]
                    .as_mut()
                    .expect("node")
                    .children
                    .push(v.to_string());
            }
            None => self.root_children.push(v.to_string()),
        }
    }

    fn remove_from_parent_child_list(&mut self, v: &str, parent: Option<&str>) {
        match parent {
            Some(p) => {
                if let Some(pid) = self.node_id(p) {
                    if let Some(n) = self.nodes[pid].as_mut() {
                        n.children.retain(|c| c != v);
                    }
                }
            }
            None => self.root_children.retain(|c| c != v),
        }
    }

    pub fn reorder_compound_children(&mut self, keys: &HashMap<String, usize>) {
        self.root_children
            .sort_by_key(|name| keys.get(name).copied().unwrap_or(usize::MAX));
        for slot in self.nodes.iter_mut().flatten() {
            slot.children
                .sort_by_key(|name| keys.get(name).copied().unwrap_or(usize::MAX));
        }
    }

    pub fn remove_node(&mut self, v: &str) {
        let Some(id) = self.node_id(v) else {
            return;
        };
        let (old_parent, children, mut in_ids, mut out_ids) = {
            let n = self.nodes[id].as_ref().expect("dagre: dead node");
            (
                n.parent.clone(),
                {
                    let items = n
                        .children
                        .iter()
                        .enumerate()
                        .map(|(i, c)| (c.clone(), i))
                        .collect();
                    js_order(items)
                },
                n.in_edges.clone(),
                n.out_edges.clone(),
            )
        };
        let _ = old_parent;
        self.node_index.remove(v);
        if self.compound {
            let p = self.nodes[id].as_ref().and_then(|n| n.parent.clone());
            self.remove_from_parent_child_list(v, p.as_deref());
            if let Some(n) = self.nodes[id].as_mut() {
                n.parent = None;
                n.children.clear();
            }
            for child in children {
                self.set_parent(&child, None);
            }
        }
        // Remove edges in graphlib's order: in-edges then out-edges.
        let mut keys: Vec<EdgeRef> = Vec::new();
        for eid in in_ids.drain(..) {
            if let Some(e) = self.edges[eid].as_ref() {
                keys.push(EdgeRef {
                    v: e.v.clone(),
                    w: e.w.clone(),
                    name: e.name.clone(),
                });
            }
        }
        for eid in out_ids.drain(..) {
            if let Some(e) = self.edges[eid].as_ref() {
                let r = EdgeRef {
                    v: e.v.clone(),
                    w: e.w.clone(),
                    name: e.name.clone(),
                };
                if !keys.contains(&r) {
                    keys.push(r);
                }
            }
        }
        for k in keys {
            self.remove_edge(&k);
        }
        if let Some(n) = self.nodes[id].as_mut() {
            n.in_edges.clear();
            n.out_edges.clear();
            n.preds.clear();
            n.succs.clear();
        }
        self.nodes[id] = None;
        self.node_count -= 1;
    }
}
