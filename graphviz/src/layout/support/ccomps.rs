//! `lib/pack/ccomps.c` — connected-component decomposition over the cgraph
use crate::cgraph::model::{Graph, NodeId};
#[derive(Default)]
pub struct MarkStore {
    marks: Vec<bool>,
}
impl MarkStore {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn sync(&mut self, g: &Graph, gi: &[usize]) {
        let n = g.iter_nodes().count();
        if self.marks.len() < n {
            self.marks.resize(n, false);
        }
        for (id, _) in g.iter_local_nodes(gi) {
            self.marks[id] = false;
        }
    }
    pub fn is_marked(&self, n: NodeId) -> bool {
        self.marks.get(n).copied().unwrap_or(false)
    }
    fn marked(&self, n: NodeId) -> bool {
        self.marks[n]
    }
    fn set(&mut self, n: NodeId, v: bool) {
        self.marks[n] = v;
    }
}
#[derive(Clone, Debug)]
pub struct Component {
    pub path: Vec<usize>,
    pub members: Vec<NodeId>,
}
struct WalkIndex {
    out_heads: Vec<NodeId>,
    out_off: Vec<usize>,
    in_tails: Vec<NodeId>,
    in_off: Vec<usize>,
}
impl WalkIndex {
    fn build(g: &Graph, gi: &[usize]) -> Self {
        let edges = &g.subgraph(gi).edges;
        let n = g.iter_nodes().count();
        let mut out_off = vec![0usize; n + 1];
        let mut in_off = vec![0usize; n + 1];
        for e in edges {
            out_off[e.tail + 1] += 1;
            if e.tail != e.head {
                in_off[e.head + 1] += 1;
            }
        }
        for i in 0..n {
            out_off[i + 1] += out_off[i];
            in_off[i + 1] += in_off[i];
        }
        let mut out_heads = vec![0; out_off[n]];
        let mut in_tails = vec![0; in_off[n]];
        let mut out_fill = out_off.clone();
        let mut in_fill = in_off.clone();
        for e in edges {
            out_heads[out_fill[e.tail]] = e.head;
            out_fill[e.tail] += 1;
            if e.tail != e.head {
                in_tails[in_fill[e.head]] = e.tail;
                in_fill[e.head] += 1;
            }
        }
        WalkIndex {
            out_heads,
            out_off,
            in_tails,
            in_off,
        }
    }
    fn outs(&self, n: NodeId) -> &[NodeId] {
        &self.out_heads[self.out_off[n]..self.out_off[n + 1]]
    }
    fn ins(&self, n: NodeId) -> &[NodeId] {
        &self.in_tails[self.in_off[n]..self.in_off[n + 1]]
    }
}
fn dfs(
    idx: &WalkIndex,
    start: NodeId,
    marks: &mut MarkStore,
    mut action: impl FnMut(NodeId),
) -> usize {
    let mut stack: Vec<NodeId> = vec![start];
    marks.set(start, true);
    let mut cnt = 0usize;
    while let Some(n) = stack.pop() {
        cnt += 1;
        action(n);
        for &other in idx.outs(n) {
            if !marks.marked(other) {
                marks.set(other, true);
                stack.push(other);
            }
        }
        for &other in idx.ins(n) {
            if !marks.marked(other) {
                marks.set(other, true);
                stack.push(other);
            }
        }
    }
    cnt
}
fn prefix(pfx: Option<&str>) -> &str {
    match pfx {
        Some(p) if p.bytes().all(|c| c == b'_' || c.is_ascii_alphanumeric()) => p,
        _ => "_cc_",
    }
}
pub fn ccomps(
    g: &mut Graph,
    gi: &[usize],
    pfx: Option<&str>,
    marks: &mut MarkStore,
) -> Vec<Component> {
    if g.subgraph(gi).nodes.is_empty() {
        return Vec::new();
    }
    marks.sync(g, gi);
    scan(g, gi, pfx, marks, None)
}
pub fn pccomps(
    g: &mut Graph,
    gi: &[usize],
    pfx: Option<&str>,
    marks: &mut MarkStore,
    is_pinned: impl Fn(NodeId) -> bool,
) -> (Vec<Component>, bool) {
    if g.subgraph(gi).nodes.is_empty() {
        return (Vec::new(), false);
    }
    marks.sync(g, gi);
    let components = scan(g, gi, pfx, marks, Some(&is_pinned));
    let pin = !components.is_empty() && components[0].members.iter().any(|&n| is_pinned(n));
    (components, pin)
}
fn scan(
    g: &mut Graph,
    gi: &[usize],
    pfx: Option<&str>,
    marks: &mut MarkStore,
    pin: Option<&dyn Fn(NodeId) -> bool>,
) -> Vec<Component> {
    let mut components: Vec<Component> = Vec::new();
    let pfx = prefix(pfx);
    let nodes: Vec<NodeId> = g.iter_local_nodes(gi).map_collect(|(id, _)| id);
    let idx = WalkIndex::build(g, gi);
    if let Some(is_pinned) = pin {
        for &n in &nodes {
            if marks.marked(n) || !is_pinned(n) {
                continue;
            }
            if components.is_empty() {
                let path = open_component(g, gi, pfx, 0);
                components.push(Component {
                    path,
                    members: Vec::new(),
                });
            }
            let mut members = std::mem::take(&mut components[0].members);
            dfs(&idx, n, marks, |m| members.push(m));
            components[0].members = members;
            install_members(g, &components[0].path, &components[0].members);
        }
    }
    for &n in &nodes {
        if marks.marked(n) {
            continue;
        }
        let path = open_component(g, gi, pfx, components.len());
        let mut members = Vec::new();
        dfs(&idx, n, marks, |m| members.push(m));
        install_members(g, &path, &members);
        components.push(Component { path, members });
    }
    components
}
fn install_members(g: &mut Graph, path: &[usize], members: &[NodeId]) {
    for &m in members {
        g.install_node(path, m);
    }
}
fn open_component(g: &mut Graph, gi: &[usize], pfx: &str, index: usize) -> Vec<usize> {
    let name = format!("{pfx}{index}");
    let mut path = gi.to_vec();
    let sub = g.open_subgraph(gi, Some(&name));
    path.push(sub);
    path
}
pub fn node_induce(
    g: &mut Graph,
    target: &[usize],
    members: &[NodeId],
    edgeset: Option<&[usize]>,
) -> usize {
    let edgeset = edgeset.unwrap_or(&[]);
    if target == edgeset {
        return 0;
    }
    let eset_edges = g.subgraph(edgeset).edges.len();
    let mut off = vec![0usize; g.iter_nodes().count() + 1];
    {
        let edges = &g.subgraph(edgeset).edges;
        for e in edges {
            off[e.tail + 1] += 1;
        }
        for i in 0..off.len() - 1 {
            off[i + 1] += off[i];
        }
    }
    let mut ei = vec![0usize; eset_edges];
    {
        let edges = &g.subgraph(edgeset).edges;
        let mut fill = off.clone();
        for (i, e) in edges.iter().enumerate() {
            ei[fill[e.tail]] = i;
            fill[e.tail] += 1;
        }
    }
    let mut count = 0usize;
    for &n in members {
        let outs: Vec<(NodeId, String)> = ei[off[n]..off[n + 1]].iter().map_collect(|&i| {
            let e = &g.subgraph(edgeset).edges[i];
            (e.head, e.key.clone())
        });
        for (head, key) in outs {
            let head_key = g.node_key(head);
            if !g.subgraph(target).nodes.contains_key(&head_key) {
                continue;
            }
            match g.add_edge(target, n, head, Some(&key)) {
                crate::cgraph::model::EdgeSlot::New(_) => count += 1,
                crate::cgraph::model::EdgeSlot::Existing(_) => count += 1,
                crate::cgraph::model::EdgeSlot::Refused => {}
            }
        }
    }
    count
}
#[derive(Clone, Debug)]
pub struct CcComponent {
    pub members: Vec<NodeId>,
}
#[derive(Clone, Debug)]
pub struct ComponentView {
    pub path: Vec<usize>,
    pub clusters: Vec<(Vec<usize>, Vec<usize>)>,
}
fn project_g(
    g: &mut Graph,
    subg: &[usize],
    comp: &[usize],
    in_cluster: bool,
    map: &mut Vec<(Vec<usize>, Vec<usize>)>,
) -> Option<Vec<usize>> {
    let name = g.subgraph(subg).name().to_string();
    let mut proj: Option<Vec<usize>> = None;
    let members: Vec<NodeId> = g
        .iter_local_nodes(subg)
        .map(|(id, _)| id)
        .filter_collect(|&id| {
            let nm = g.node_key(id);
            g.subgraph(comp).nodes.contains_key(&nm)
        });
    if !members.is_empty() {
        let i = g.open_subgraph(comp, Some(&name));
        let mut path = comp.to_vec();
        path.push(i);
        for id in members {
            g.install_node(&path, id);
        }
        proj = Some(path);
    } else if in_cluster {
        let i = g.open_subgraph(comp, Some(&name));
        let mut path = comp.to_vec();
        path.push(i);
        proj = Some(path);
    }
    if let Some(ref path) = proj {
        let ordered: Vec<NodeId> = g.iter_local_nodes(path).map_collect(|(id, _)| id);
        node_induce(g, path, &ordered, Some(subg));
        g.copy_own_attrs(subg, path);
        if is_cluster(g, path) {
            map.push((path.clone(), subg.to_vec()));
        }
    }
    proj
}
fn subg_induce(
    g: &mut Graph,
    root: &[usize],
    target: &[usize],
    in_cluster: bool,
    skip: &[usize],
    map: &mut Vec<(Vec<usize>, Vec<usize>)>,
) {
    let children = g.subgraph(root).subgraphs.len();
    for i in 0..children {
        if root.is_empty() && skip.contains(&i) {
            continue;
        }
        let mut subg = root.to_vec();
        subg.push(i);
        if let Some(proj) = project_g(g, &subg, target, in_cluster, map) {
            let in_cl = in_cluster || is_cluster(g, &subg);
            subg_induce(g, &subg, &proj, in_cl, skip, map);
        }
    }
}
/// Build the induced subgraph view for each connected component in
/// declaration order (the shared pack pre-pass).
pub fn build_component_views(g: &mut Graph, comps: &[CcComponent]) -> Vec<ComponentView> {
    let mut views: Vec<ComponentView> = Vec::with_capacity(comps.len());
    for (i, comp) in comps.iter().enumerate() {
        let created: Vec<usize> = views.iter().map_collect(|v| v.path[0]);
        views.push(build_component(g, i, &comp.members, &created));
    }
    views
}

pub fn build_component(
    g: &mut Graph,
    index: usize,
    members: &[NodeId],
    created: &[usize],
) -> ComponentView {
    let name = format!("_cc_{index}");
    let sub = g.open_subgraph(&[], Some(&name));
    let path = vec![sub];
    let mut ordered = members.to_vec();
    crate::common::sort::sort(&mut ordered);
    for &id in &ordered {
        g.install_node(&path, id);
    }
    node_induce(g, &path, &ordered, None);
    let mut clusters = Vec::new();
    let mut skip = created.to_vec();
    skip.push(sub);
    subg_induce(g, &[], &path, false, &skip, &mut clusters);
    ComponentView { path, clusters }
}
pub fn delete_components(g: &mut Graph, views: &[ComponentView]) {
    let mut ixs: Vec<usize> = views.iter().map_collect(|v| v.path[0]);
    crate::common::sort::sort(&mut ixs);
    for i in ixs.into_iter().rev() {
        g.subgraphs.remove(i);
    }
}
enum DNode {
    Node(NodeId),
    Cluster(Vec<usize>),
}
fn is_cluster(g: &Graph, path: &[usize]) -> bool {
    let sub = g.subgraph(path);
    sub.name()
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case("cluster"))
        || crate::common::map_bool(sub.attrs.own.get("cluster").unwrap_or_default())
}
fn derive_clusters(
    g: &Graph,
    path: &[usize],
    dnodes: &mut Vec<DNode>,
    dn_name: &mut Vec<String>,
    owner: &mut [Option<usize>],
    warn: &mut impl FnMut(String),
) {
    for i in 0..g.subgraph(path).subgraphs.len() {
        let mut child = path.to_vec();
        child.push(i);
        if is_cluster(g, &child) {
            let dn = dnodes.len();
            let cname = g.subgraph(&child).name().to_string();
            dnodes.push(DNode::Cluster(child.clone()));
            dn_name.push(cname.clone());
            for (id, _) in g.iter_local_nodes(&child) {
                if let Some(prev) = owner[id] {
                    warn(format!(
                        "Error: node \"{}\" belongs to two non-nested clusters \"{}\" and \"{}\"\n",
                        g.node_name(id),
                        cname,
                        dn_name[prev]
                    ));
                }
                owner[id] = Some(dn);
            }
        } else {
            derive_clusters(g, &child, dnodes, dn_name, owner, warn);
        }
    }
}
pub fn cccomps(g: &Graph, warn: &mut impl FnMut(String)) -> Vec<CcComponent> {
    if g.iter_nodes().count() == 0 {
        return Vec::new();
    }
    let n = g.iter_nodes().count();
    let mut dnodes: Vec<DNode> = Vec::new();
    let mut dn_name: Vec<String> = Vec::new();
    let mut owner: Vec<Option<usize>> = vec![None; n];
    derive_clusters(g, &[], &mut dnodes, &mut dn_name, &mut owner, warn);
    for (id, _node) in g.iter_nodes() {
        if owner[id].is_none() {
            let dn = dnodes.len();
            dnodes.push(DNode::Node(id));
            dn_name.push(g.node_name(id).to_string());
            owner[id] = Some(dn);
        }
    }
    let mut pair_seen: crate::common::fxhash::FxHashSet<(usize, usize)> =
        crate::common::fxhash::FxHashSet::default();
    let mut dedges: Vec<(usize, usize)> = Vec::new();
    for (id, _) in g.iter_nodes() {
        let mut out: Vec<usize> = (0..g.subgraph(&[]).edges.len())
            .filter_collect(|&e| g.subgraph(&[]).edges[e].tail == id);
        crate::common::sort::sort_by_key(&mut out, &mut |&e| (g.subgraph(&[]).edges[e].head, e));
        for e in out {
            let hd = owner[g.subgraph(&[]).edges[e].head].expect("every node is derived");
            let tl = owner[id].expect("every node is derived");
            if hd == tl {
                continue;
            }
            let key = if hd < tl { (hd, tl) } else { (tl, hd) };
            if pair_seen.insert(key) {
                dedges.push(key);
            }
        }
    }
    let mut adj: Vec<Vec<(usize, usize)>> = vec![Vec::new(); dnodes.len()];
    for (ei, &(a, b)) in dedges.iter().enumerate() {
        adj[a].push((b, ei));
        adj[b].push((a, ei));
    }
    for list in adj.iter_mut() {
        crate::common::sort::sort_by_key(&mut *list, &mut |&(other, e)| (other, e));
    }
    let mut marked = vec![false; dnodes.len()];
    let mut comps: Vec<CcComponent> = Vec::new();
    for start in 0..dnodes.len() {
        if marked[start] {
            continue;
        }
        let mut stack = vec![start];
        marked[start] = true;
        let mut pop_order: Vec<usize> = Vec::new();
        while let Some(dn) = stack.pop() {
            pop_order.push(dn);
            for &(other, _) in &adj[dn] {
                if !marked[other] {
                    marked[other] = true;
                    stack.push(other);
                }
            }
        }
        let mut members: Vec<NodeId> = Vec::new();
        for dn in pop_order {
            match &dnodes[dn] {
                DNode::Node(id) => members.push(*id),
                DNode::Cluster(path) => {
                    members.extend(g.iter_local_nodes(path).map(|(id, _)| id));
                }
            }
        }
        comps.push(CcComponent { members });
    }
    comps
}
use crate::common::iter::IteratorExt as _;
