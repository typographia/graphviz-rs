//! The cluster-edge round trip fdp alone reaches — utils.c:703-1074
//! (`is_a_cluster`, `setAttr`, `clustNode`, `checkCompound`,
//! `processClusterEdges`, `mapN`, `undoCompound`, `undoClusterEdges`,
//! `mkClustMap`/`fillMap`/`findCluster`).  The engine-side half runs at
//! fdp_init_node_edge (fdpinit.c:90); the undo half runs at EMIT
//! (output.c:404 / gvrender_core_dot.c:407-409) and restores the input.

use super::Fdp;
use crate::cgraph::model::{AttrCat, Graph, NodeId};
use crate::layout::{DiagLevel, LayoutCtx, LayoutFailure};

/// utils.c:703-707 — `is_a_cluster`: the root arm, the case-insensitive
/// "cluster" prefix, or the `cluster` attr mapbool-true.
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

/// utils.c:1571-1586 — `fillMap` over the discovered cluster tree (the
/// first spelling wins; a repeat warns).  Returns the name → path map.
pub(crate) fn mk_clust_map(
    g: &Graph,
    path: &[usize],
    map: &mut std::collections::HashMap<String, Vec<usize>>,
    st: &Fdp,
    ctx: &mut LayoutCtx,
) {
    for cl in st.clust_list.get(path).into_iter().flatten() {
        let s = g.subgraph(cl).name.clone();
        if map.contains_key(&s) {
            ctx.diagnostics.record(
                DiagLevel::Warn,
                format!("Two clusters named {s} - the second will be ignored\n"),
            );
        } else {
            map.insert(s.clone(), cl.clone());
        }
        mk_clust_map(g, cl, map, st, ctx);
    }
}

/// utils.c:823-828 — `mapc`: an endpoint whose NAME starts "cluster"
/// (case-sensitive, util/startswith.h:15) names a cluster.
fn mapc(
    cmap: &std::collections::HashMap<String, Vec<usize>>,
    g: &Graph,
    n: NodeId,
) -> Option<Vec<usize>> {
    let name = g.node(n).name.clone();
    if name.starts_with("cluster") {
        cmap.get(&name).cloned()
    } else {
        None
    }
}

/// obj.c:235-252 — `agcontains` for the two object kinds checkCompound
/// probes: a cluster (the ancestor walk) and a node (the dict probe).
fn agcontains(g: &Graph, container: &[usize], obj: &Obj) -> bool {
    match obj {
        Obj::Cluster(p) => {
            // obj's ancestor chain hits `container`
            p.starts_with(container)
        }
        Obj::Node(n) => g
            .subgraph(container)
            .nodes
            .contains_key(&g.node(*n).name),
    }
}

/// The `void *obj` of agcontains' two probe kinds.
#[derive(Clone, Debug)]
pub(crate) enum Obj {
    Cluster(Vec<usize>),
    Node(NodeId),
}

/// utils.c:713-753 — `clustNode`: the `__%d:%s` stand-in, inserted into
/// the cluster subgraph, with the original parked in the scratch `clg`
/// and label=""/style=invis/shape=box set ON THE NODE (setAttr declares
/// any missing graph default as "").
fn clust_node(
    g: &mut Graph,
    n: NodeId,
    cg: &[usize],
    clg: &[usize],
    index_counter: &mut i32,
    originals: &mut Vec<NodeId>,
    st: &mut Fdp,
) -> NodeId {
    // :728 — the name; the counter advances per clustNode CALL
    let name = format!("__{}:{}", index_counter, g.subgraph(cg).name);
    *index_counter += 1;
    // :730 — find-or-create in the ROOT
    let cn = g.add_node(&[], &name);
    // :733 — agsubnode(cg, cn, 1): into the cluster's own dict
    g.subgraph_mut(cg).nodes.insert(&name, cn);
    // :734 — agsubnode(clg, n, 1): the original is parked for deletion
    let orig_name = g.node(n).name.clone();
    g.subgraph_mut(clg).nodes.insert(&orig_name, n);
    originals.push(n);
    // SET_CLUST_NODE(cn) (macros.h:22) — the mark the scan skip, the
    // deriveGraph node loop, setClustNodes and the emit side all read
    if st.clust_node.len() <= cn {
        st.clust_node.resize(cn + 1, false);
    }
    st.clust_node[cn] = true;
    // SET_CLUST_NODE(cn) came with an agnode — the 0x70-class chunk
    super::cshadow::new_node(cn);
    // :737-747 — the attrs: declare-with-"" if missing, then set on the
    // synthetic node itself
    for (attr, val) in [("label", ""), ("style", "invis"), ("shape", "box")] {
        if g.attr_def(&[], AttrCat::Node, attr).is_none() {
            g.declare_attr(&[], AttrCat::Node, attr);
        }
        g.set_node_attr(cn, attr, val);
    }
    cn
}

/// utils.c:791-805 — `cloneEdge`: the copy with `ED_compound` set
/// (agcopyattr runs on BOTH the fresh and the found clone — C's
/// agcopyattr is unconditional).
fn clone_edge(g: &mut Graph, ei: usize, ct: NodeId, ch: NodeId, st: &mut Fdp) -> usize {
    // agedge(g, ct, ch, NULL, 1): a strict graph probes for the same pair
    let idx = match g.add_edge(&[], ct, ch, None) {
        crate::cgraph::model::EdgeSlot::Existing(i) => i,
        crate::cgraph::model::EdgeSlot::New(i) => i,
        crate::cgraph::model::EdgeSlot::Refused => g
            .find_edge(&[], ct, ch, None)
            .expect("the strict refusal names an existing pair"),
    };
    // agcopyattr(e, ce) — the whole attribute set
    let attrs = g.edges[ei].attrs.clone();
    g.edges[idx].attrs = attrs;
    // ED_compound(ce) = true
    st.pending_compound
        .insert((g.edges[idx].tail, g.edges[idx].head, g.edges[idx].key.clone()));
    idx
}

/// utils.c:935-964 — `processClusterEdges`.  The port records the
/// compound clone keys in [`Fdp::pending_compound`] (applied to the ED
/// rows once fdp_init_node_edge sizes them) and the cl_edge_t count in
/// [`Fdp::cl_edge_count`].
pub(crate) fn process_cluster_edges(
    g: &mut Graph,
    st: &mut Fdp,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    // the scratch's 0x70-class chunk stream: the two dtopen maps, the clg
    // subgraph's eight, then the frees (utils.c:942-963's order)
    super::cshadow::process_cluster_edges();
    // :939 — cmap = mkClustMap(g)
    let mut cmap = std::collections::HashMap::new();
    mk_clust_map(g, &[], &mut cmap, st, ctx);

    // :942 — the (t,h) → clone-(t,h) map
    let mut map: std::collections::HashMap<(NodeId, NodeId), (NodeId, NodeId)> =
        std::collections::HashMap::new();
    // :943 — clg = agsubg(g, "__clusternodes", 1)
    let clgi = g.open_subgraph(&[], Some("__clusternodes"));
    let clg = vec![clgi];
    let mut index_counter: i32 = 0;
    let mut originals: Vec<NodeId> = Vec::new();

    // :945-950 — the scan: root dict order, each node's out-edges in
    // (head AGSEQ, edge AGSEQ) order
    let nodes: Vec<NodeId> = g
        .iter_nodes()
        .map(|(id, _)| id)
        .filter(|id| g.subgraph(&[]).nodes.contains_key(&g.node(*id).name))
        .collect();
    for n in nodes {
        if st.clust_node.get(n).copied().unwrap_or(false) {
            continue;
        }
        let mut out: Vec<usize> = (0..g.subgraph(&[]).edges.len())
            .filter(|&i| g.edges[i].tail == n)
            .collect();
        out.sort_by_key(|&i| (g.edges[i].head, i));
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

    // :953-956 — delete the originals (clg dict order = the mark order);
    // each agdelnode frees the node's creation chunk
    for n in originals {
        super::cshadow::del_node(n);
        g.delete_node_everywhere(n);
    }
    // :957 — agclose(clg)
    g.delete_subgraph_at(&clg);
    Ok(())
}

/// utils.c:846-908 — `checkCompound`.  Returns 1 when a cluster edge was
/// created (the num_cl_edges sum).
#[allow(clippy::too_many_arguments)]
fn check_compound(
    g: &mut Graph,
    ei: usize,
    clg: &[usize],
    map: &mut std::collections::HashMap<(NodeId, NodeId), (NodeId, NodeId)>,
    cmap: &std::collections::HashMap<String, Vec<usize>>,
    index_counter: &mut i32,
    originals: &mut Vec<NodeId>,
    st: &mut Fdp,
    ctx: &mut LayoutCtx,
) -> i32 {
    let (t, h) = (g.edges[ei].tail, g.edges[ei].head);
    // :849 — if (IS_CLUST_NODE(h)) return 0
    if st.clust_node.get(h).copied().unwrap_or(false) {
        return 0;
    }
    let tg = mapc(cmap, g, t);
    let hg = mapc(cmap, g, h);
    // :851-854 — neither endpoint names a cluster
    if tg.is_none() && hg.is_none() {
        return 0;
    }
    // :855-864 — the cycle message prints agnameof(t) TWICE (the head's
    // name is never shown — bug-for-bug)
    if tg.is_some() && tg == hg {
        let name = g.node(t).name.clone();
        ctx.diagnostics.record(
            DiagLevel::Warn,
            format!("cluster cycle {name} -- {name} not supported\n"),
        );
        return 0;
    }
    // :865-868 — a clone for this (t,h) already exists: reuse its ends
    if let Some(&(it, ih)) = map.get(&(t, h)) {
        clone_edge(g, ei, it, ih, st);
        return 1;
    }
    if let Some(hgp) = hg {
        if let Some(tgp) = tg {
            // :869-881 — both ends are clusters
            if agcontains(g, &hgp, &Obj::Cluster(tgp.clone())) {
                // :870-873 — "tail cluster %s inside head cluster %s"
                let tn = g.subgraph(&tgp).name.clone();
                let hn = g.subgraph(&hgp).name.clone();
                ctx.diagnostics.record(
                    DiagLevel::Warn,
                    format!("tail cluster {tn} inside head cluster {hn}\n"),
                );
                return 0;
            }
            if agcontains(g, &tgp, &Obj::Cluster(hgp.clone())) {
                // :874-877 — "head cluster %s inside tail cluster %s"
                // (the C prints agnameof(hg) FIRST)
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
            // :882-893 — tail is a plain node, head a cluster
            if agcontains(g, &hgp, &Obj::Node(t)) {
                // :887-889 — "tail node %s inside head cluster %s"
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
        // :894-907 — head is a plain node, tail a cluster
        let tgp = tg.expect("tg is Some (hg is None)");
        if agcontains(g, &tgp, &Obj::Node(h)) {
            // :897-900 — "head node %s inside tail cluster %s"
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

// ---------------------------------------------------------------------------
// the EMIT-side undo — output.c:403-405 / gvrender_core_dot.c:407-409's
// `undoClusterEdges(g)` gate, run from the render paths off the
// `Layout::has_clust_edge` + `Layout::clust_compound` rows (the engine's
// Fdp record dies with the layout; the port threads the marks).
// ---------------------------------------------------------------------------

/// `mapN`'s emit-side twin: the `__%d:%s` node maps back to the original
/// (recreated with default attrs when the deletion took it away).
fn map_n_emit(g: &mut Graph, n: NodeId) -> NodeId {
    if !g.layout.clust_node.get(n).copied().unwrap_or(false) {
        return n;
    }
    let name = g.node(n).name.clone();
    let orig = name.split_once(':').map(|(_, r)| r).unwrap_or("").to_string();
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
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
    for (a, d) in defs {
        if g.node(nn).attrs.get(&a).is_some_and(|v| v == d) {
            continue;
        }
        g.set_node_attr(nn, &a, &d);
    }
    nn
}

/// `undoCompound` (utils.c:995-1029): the rebuilt edge inherits the
/// clone's attrs and the drawing records.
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
    // the drawing records transfer (ED_spl, ED_label, the label LPs)
    let spl = g.layout.splines.get(ei).cloned().flatten();
    let lp = g.layout.edge_label_pos.get(ei).cloned().flatten();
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

/// `undoClusterEdges` (utils.c:1031-1074) — the EMIT-side pass; the
/// caller gates on `g.layout.has_clust_edge`.
pub fn undo_cluster_edges_emit(g: &mut Graph) {
    if !g.layout.has_clust_edge {
        return;
    }
    // the ED_compound edges, in creation order
    let list: Vec<usize> = (0..g.subgraph(&[]).edges.len())
        .filter(|&i| g.layout.clust_compound.get(i).copied().unwrap_or(false))
        .collect();
    for ei in list {
        undo_compound_emit(g, ei);
    }
    // the synthetic cluster nodes die with their edges (the node
    // deletion drops every incident edge, including the clones)
    let doomed: Vec<NodeId> = (0..g.iter_nodes().map(|(id, _)| id).max().unwrap_or(0) + 1)
        .filter(|id| g.layout.clust_node.get(*id).copied().unwrap_or(false))
        .collect();
    for n in doomed {
        // alive only if the dicts still hold it (a recreated original is
        // NOT marked... map_n_emit marks it — C's mapN marks it too and
        // the deletion loop walks clg, the PARKED set, not every mark;
        // the port mirrors that by deleting only the still-synthetic
        // nodes whose name carries the marker prefix)
        let nm = g.node(n).name.as_str();
        if nm.starts_with("__") && nm.contains(':') {
            g.delete_node_everywhere(n);
        }
    }
    g.layout.has_clust_edge = false;
}
