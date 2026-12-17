//! The cluster-edge round trip fdp alone reaches — utils.c:703-1074
use super::Fdp;
use crate::cgraph::model::{AttrCat, Graph, NodeId};
use crate::layout::{DiagLevel, LayoutCtx, LayoutFailure};
pub(crate) fn is_a_cluster(g: &Graph, path: &[usize]) -> bool {
    if path.is_empty() {
        return true;
    }
    let name = g.subgraph(path).name.clone();
    if name.len() >= 7 && name.as_bytes()[..7].eq_ignore_ascii_case(b"cluster") {
        return true;
    }
    let declared = g.attr_def(path, AttrCat::Graph, "cluster").is_some();
    declared && crate::common::map_bool(g.attr(path, AttrCat::Graph, "cluster").unwrap_or(""))
}
pub(crate) fn mk_clust_map(
    g: &Graph,
    path: &[usize],
    map: &mut crate::cdt::Dict<Vec<usize>>,
    st: &Fdp,
    ctx: &mut LayoutCtx,
) {
    for cl in st.clust_list.get(path).into_iter().flatten() {
        let s = g.subgraph(cl).name.as_str();
        if map.contains_key(s) {
            ctx.diagnostics.record(
                DiagLevel::Warn,
                format!("Two clusters named {s} - the second will be ignored\n"),
            );
        } else {
            map.insert(s, cl.clone());
        }
        mk_clust_map(g, cl, map, st, ctx);
    }
}
fn mapc(cmap: &crate::cdt::Dict<Vec<usize>>, g: &Graph, n: NodeId) -> Option<Vec<usize>> {
    cmap.get(g.node(n).name.as_str()).cloned()
}
fn agcontains(g: &Graph, container: &[usize], obj: &Obj) -> bool {
    match obj {
        Obj::Cluster(p) => p.starts_with(container),
        Obj::Node(n) => g.subgraph(container).nodes.contains_key(&g.node(*n).name),
    }
}
#[derive(Clone, Debug)]
pub(crate) enum Obj {
    Cluster(Vec<usize>),
    Node(NodeId),
}
fn clust_node(
    g: &mut Graph,
    n: NodeId,
    cg: &[usize],
    clg: &[usize],
    _index_counter: &mut i32,
    originals: &mut Vec<NodeId>,
    st: &mut Fdp,
) -> NodeId {
    // C utils.c:682 uses `*idx++`, which post-increments the local pointer
    // copy rather than the counter; the generated name is always "__0:<cg>",
    // so repeated cluster endpoints collide on the existing synthetic node.
    let name = format!("__0:{}", g.subgraph(cg).name);
    let cn = g.add_node(&[], &name);
    g.install_node(cg, cn);
    g.install_node(clg, n);
    originals.push(n);
    if st.clust_node.len() <= cn {
        st.clust_node.resize(cn + 1, false);
    }
    st.clust_node[cn] = true;
    super::cshadow::new_node(cn);
    for (attr, val) in [("label", ""), ("style", "invis"), ("shape", "box")] {
        if g.attr_def(&[], AttrCat::Node, attr).is_none() {
            g.declare_attr(&[], AttrCat::Node, attr);
        }
        g.set_node_attr(cn, attr, val);
    }
    cn
}
fn clone_edge(g: &mut Graph, ei: usize, ct: NodeId, ch: NodeId, st: &mut Fdp) -> usize {
    let idx = match g.add_edge(&[], ct, ch, None) {
        crate::cgraph::model::EdgeSlot::Existing(i) => i,
        crate::cgraph::model::EdgeSlot::New(i) => i,
        crate::cgraph::model::EdgeSlot::Refused => g
            .find_edge(&[], ct, ch, None)
            .expect("the strict refusal names an existing pair"),
    };
    let attrs = g.edges[ei].attrs.clone();
    g.edges[idx].attrs = attrs;
    st.pending_compound.insert((
        g.edges[idx].tail,
        g.edges[idx].head,
        g.edges[idx].key.clone(),
    ));
    idx
}
pub(crate) fn process_cluster_edges(
    g: &mut Graph,
    st: &mut Fdp,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    super::cshadow::process_cluster_edges();
    let mut cmap = crate::cdt::Dict::new();
    mk_clust_map(g, &[], &mut cmap, st, ctx);
    let mut map: crate::common::fxhash::FxHashMap<(NodeId, NodeId), (NodeId, NodeId)> =
        crate::common::fxhash::FxHashMap::default();
    let clgi = g.open_subgraph(&[], Some("__clusternodes"));
    let clg = vec![clgi];
    let mut index_counter: i32 = 0;
    let mut originals: Vec<NodeId> = Vec::new();
    let nodes: Vec<NodeId> = g
        .iter_nodes()
        .map(|(id, _)| id)
        .filter_collect(|id| g.subgraph(&[]).nodes.contains_key(&g.node_key(*id)));
    for n in nodes {
        if st.clust_node.get(n).copied().unwrap_or(false) {
            continue;
        }
        let mut out: Vec<usize> =
            (0..g.subgraph(&[]).edges.len()).filter_collect(|&i| g.edges[i].tail == n);
        crate::common::sort::sort_by_key(&mut out, &mut |&i| (g.edges[i].head, i));
        for ei in out {
            check_compound(
                g,
                ei,
                &clg,
                &mut map,
                &cmap,
                &mut index_counter,
                &mut originals,
                st,
                ctx,
            );
        }
    }
    for n in originals {
        super::cshadow::del_node(n);
        g.delete_node_everywhere(n);
    }
    g.delete_subgraph_at(&clg);
    Ok(())
}
fn check_compound(
    g: &mut Graph,
    ei: usize,
    clg: &[usize],
    map: &mut crate::common::fxhash::FxHashMap<(NodeId, NodeId), (NodeId, NodeId)>,
    cmap: &crate::cdt::Dict<Vec<usize>>,
    index_counter: &mut i32,
    originals: &mut Vec<NodeId>,
    st: &mut Fdp,
    ctx: &mut LayoutCtx,
) -> i32 {
    let (t, h) = (g.edges[ei].tail, g.edges[ei].head);
    if st.clust_node.get(h).copied().unwrap_or(false) {
        return 0;
    }
    let tg = mapc(cmap, g, t);
    let hg = mapc(cmap, g, h);
    if tg.is_none() && hg.is_none() {
        return 0;
    }
    if tg.is_some() && tg == hg {
        let name = g.node(t).name.clone();
        ctx.diagnostics.record(
            DiagLevel::Warn,
            format!("cluster cycle {name} -- {name} not supported\n"),
        );
        return 0;
    }
    if let Some(&(it, ih)) = map.get(&(t, h)) {
        clone_edge(g, ei, it, ih, st);
        return 1;
    }
    if let Some(hgp) = hg {
        if let Some(tgp) = tg {
            if agcontains(g, &hgp, &Obj::Cluster(tgp.clone())) {
                let tn = g.subgraph(&tgp).name.clone();
                let hn = g.subgraph(&hgp).name.clone();
                ctx.diagnostics.record(
                    DiagLevel::Warn,
                    format!("tail cluster {tn} inside head cluster {hn}\n"),
                );
                return 0;
            }
            if agcontains(g, &tgp, &Obj::Cluster(hgp.clone())) {
                let hn = g.subgraph(&hgp).name.clone();
                let tn = g.subgraph(&tgp).name.clone();
                ctx.diagnostics.record(
                    DiagLevel::Warn,
                    format!("head cluster {hn} inside tail cluster {tn}\n"),
                );
                return 0;
            }
            let cn = clust_node(g, t, &tgp, clg, index_counter, originals, st);
            let cn1 = clust_node(g, h, &hgp, clg, index_counter, originals, st);
            let ce = clone_edge(g, ei, cn, cn1, st);
            map.insert((t, h), (g.edges[ce].tail, g.edges[ce].head));
            map.insert((h, t), (g.edges[ce].head, g.edges[ce].tail));
            st.cl_edge_count += 1;
        } else {
            if agcontains(g, &hgp, &Obj::Node(t)) {
                let tn = g.node(t).name.clone();
                let hn = g.subgraph(&hgp).name.clone();
                ctx.diagnostics.record(
                    DiagLevel::Warn,
                    format!("tail node {tn} inside head cluster {hn}\n"),
                );
                return 0;
            }
            let cn = clust_node(g, h, &hgp, clg, index_counter, originals, st);
            let ce = clone_edge(g, ei, t, cn, st);
            map.insert((t, h), (g.edges[ce].tail, g.edges[ce].head));
            map.insert((h, t), (g.edges[ce].head, g.edges[ce].tail));
            st.cl_edge_count += 1;
        }
    } else {
        let tgp = tg.expect("tg is Some (hg is None)");
        if agcontains(g, &tgp, &Obj::Node(h)) {
            let hn = g.node(h).name.clone();
            let tn = g.subgraph(&tgp).name.clone();
            ctx.diagnostics.record(
                DiagLevel::Warn,
                format!("head node {hn} inside tail cluster {tn}\n"),
            );
            return 0;
        }
        let cn = clust_node(g, t, &tgp, clg, index_counter, originals, st);
        let ce = clone_edge(g, ei, cn, h, st);
        map.insert((t, h), (g.edges[ce].tail, g.edges[ce].head));
        map.insert((h, t), (g.edges[ce].head, g.edges[ce].tail));
        st.cl_edge_count += 1;
    }
    1
}
fn map_n_emit(g: &mut Graph, n: NodeId) -> NodeId {
    if !g.layout.clust_node.get(n).copied().unwrap_or(false) {
        return n;
    }
    let name = g.node(n).name.clone();
    let orig = name
        .split_once(':')
        .map(|(_, r)| r)
        .unwrap_or("")
        .to_string();
    if let Some(id) = g.lookup_node(&[], &orig) {
        return id;
    }
    let nn = g.add_node(&[], &orig);
    if g.layout.clust_node.len() <= nn {
        g.layout.clust_node.resize(nn + 1, false);
    }
    g.layout.clust_node[nn] = true;
    let defs: Vec<(String, String)> = g
        .default_attrs(&[], AttrCat::Node)
        .into_iter()
        .map_collect(|(a, b)| (a.to_string(), b.to_string()));
    for (a, d) in defs {
        if g.node(nn).attrs.get(&a).is_some_and(|v| v == d) {
            continue;
        }
        g.set_node_attr(nn, &a, &d);
    }
    nn
}
fn undo_compound_emit(g: &mut Graph, ei: usize) {
    let (t, h) = (g.edges[ei].tail, g.edges[ei].head);
    let ntail = map_n_emit(g, t);
    let nhead = map_n_emit(g, h);
    let ce = match g.add_edge(&[], ntail, nhead, None) {
        crate::cgraph::model::EdgeSlot::New(i) => i,
        crate::cgraph::model::EdgeSlot::Existing(i) => i,
        crate::cgraph::model::EdgeSlot::Refused => g
            .find_edge(&[], ntail, nhead, None)
            .expect("the strict refusal names an existing pair"),
    };
    let attrs = g.edges[ei].attrs.clone();
    g.edges[ce].attrs = attrs;
    let spl = g.layout.splines.get(ei).cloned().flatten();
    let lp = g.layout.edge_label_pos.get(ei).copied().flatten();
    let lpset = g.layout.edge_label_set.get(ei).copied();
    if g.layout.splines.len() > ce {
        g.layout.splines[ce] = spl;
        g.layout.splines[ei] = None;
    }
    if g.layout.edge_label_pos.len() > ce {
        g.layout.edge_label_pos[ce] = lp;
        g.layout.edge_label_pos[ei] = None;
    }
    if let (Some(rows), Some(v)) = (g.layout.edge_label_set.get_mut(ce), lpset) {
        *rows = v;
    }
}
pub fn undo_cluster_edges_emit(g: &mut Graph) {
    if !g.layout.has_clust_edge {
        return;
    }
    // C undoClusterEdges walks agfstnode(root) and each node's agfstout
    // (ordered by tail node sequence, head node sequence, then edge seq).
    let mut list: Vec<usize> = (0..g.edges.len())
        .filter_collect(|&i| g.layout.clust_compound.get(i).copied().unwrap_or(false));
    for i in 1..list.len() {
        let x = list[i];
        let key = (g.edges[x].tail, g.edges[x].head, x);
        let mut j = i;
        while j > 0 {
            let prev = list[j - 1];
            if (g.edges[prev].tail, g.edges[prev].head, prev) <= key {
                break;
            }
            list[j] = prev;
            j -= 1;
        }
        list[j] = x;
    }
    for ei in list {
        undo_compound_emit(g, ei);
    }
    let doomed: Vec<NodeId> = (0..g.iter_nodes().map(|(id, _)| id).max().unwrap_or(0) + 1)
        .filter_collect(|id| g.layout.clust_node.get(*id).copied().unwrap_or(false));
    for n in doomed {
        let nm = g.node(n).name.as_str();
        if nm.starts_with("__") && nm.contains(':') {
            g.delete_node_everywhere(n);
        }
    }
    g.layout.has_clust_edge = false;
}
use crate::common::iter::IteratorExt as _;
