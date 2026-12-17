//! Cluster registration on the nop path: `is_a_cluster` (utils.c:704-710),
use crate::cgraph::model::{AttrCat, Graph, NodeId};
pub type Cluster = (Vec<usize>, ((f64, f64), (f64, f64)));
fn is_a_cluster(sub: &Graph) -> bool {
    sub.name
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case("cluster"))
        || crate::common::map_bool(sub.attrs.own.get("cluster").unwrap_or_default())
}
fn scan_bb(s: &str) -> Option<[f64; 4]> {
    let mut vals = [0.0f64; 4];
    let mut i = 0usize;
    for (k, slot) in vals.iter_mut().enumerate() {
        if k > 0 {
            if s.as_bytes().get(i) != Some(&b',') {
                return None;
            }
            i += 1;
        }
        let (v, n) = crate::common::strconv::c_strtod(&s[i..])?;
        if n == 0 {
            return None;
        }
        *slot = v;
        i += n;
    }
    Some(vals)
}
fn chk_bb(sub: &Graph) -> Option<((f64, f64), (f64, f64))> {
    let [llx, mut lly, urx, mut ury] = scan_bb(sub.attrs.own.get("bb")?)?;
    if lly > ury {
        std::mem::swap(&mut lly, &mut ury);
    }
    Some(((llx, lly), (urx, ury)))
}
pub fn registered(g: &Graph) -> Vec<Cluster> {
    fn walk(g: &Graph, path: &[usize], out: &mut Vec<Cluster>) {
        for (i, sub) in g.subgraph(path).subgraphs.iter().enumerate() {
            let mut child = path.to_vec();
            child.push(i);
            match if is_a_cluster(sub) { chk_bb(sub) } else { None } {
                Some(bb) => {
                    out.push((child.clone(), bb));
                    walk(g, &child, out);
                }
                None => walk(g, &child, out),
            }
        }
    }
    let mut out = Vec::new();
    walk(g, &[], &mut out);
    out
}

// The cluster-edge round trip fdp alone reaches — utils.c:703-1074.
// Kept here so renderers can undo compound cluster edges without depending
// on the fdp engine module (the wasm build compiles renderers but not fdp).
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
        .filter(|&i| g.layout.clust_compound.get(i).copied().unwrap_or(false))
        .collect();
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
        .filter(|id| g.layout.clust_node.get(*id).copied().unwrap_or(false))
        .collect();
    for n in doomed {
        let nm = g.node(n).name.as_str();
        if nm.starts_with("__") && nm.contains(':') {
            g.delete_node_everywhere(n);
        }
    }
    g.layout.has_clust_edge = false;
}
