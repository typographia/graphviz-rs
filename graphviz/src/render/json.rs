//! `-Tjson0` and `-Tdot_json` — gvrender_core_json.c's `write_graph`
//! (plugin/core/gvrender_core_json.c:342-705).
//!
//! Both formats dump the cgraph object model: the root header (`name`,
//! `directed`, `strict`), the root's own attributes, `_subgraph_cnt`, then
//! `objects` (subgraphs in preorder, then nodes) and `edges`.  They differ
//! only in when the attributes exist: `json0`'s begin hook runs
//! `attach_attrs` (gvrender_core_json.c:63), so the layout rows are already
//! attached as `pos`/`bb`/`width`/`height` strings, while `dot_json` is
//! `LAYOUT_NOT_REQUIRED` (gvrender_core_json.c:778) and dumps the attributes
//! exactly as parsed.
//!
//! `-Tjson` and `-Txdot_json` additionally structure the six XDot attributes
//! into operation arrays (`write_xdots`, :309-340); that projection needs the
//! render-side draw events and is not part of this module yet.

use std::collections::HashMap;
use std::io::{self, Write};

use crate::cgraph::model::{AttrList, Edge, Graph, GraphKind, Node, NodeId};
use crate::common::shape::html;
use crate::common::shape::text;

/// One JSON job's byte sink: C's `stoj` (:77-123) is the only string path,
/// so the charset conversion lives here.
struct Json<'a> {
    out: &'a mut dyn Write,
    /// `sp->isLatin` — `GD_charset(g) == CHAR_LATIN1`.
    latin1: bool,
}

impl Json<'_> {
    fn raw(&mut self, s: &str) -> io::Result<()> {
        self.out.write_all(s.as_bytes())
    }

    /// C `indent` (:125-130): two spaces per level.
    fn indent(&mut self, level: usize) -> io::Result<()> {
        for _ in 0..level {
            self.raw("  ")?;
        }
        Ok(())
    }

    /// C `stoj` (:77-123): the latin1 label conversion, then the escape
    /// table — note `/` is escaped too, and every other byte passes through.
    fn string(&mut self, s: &str) -> io::Result<()> {
        let bytes = text::project_latin1(s);
        let data = if self.latin1 {
            text::latin1_to_utf8(&bytes)
        } else {
            bytes
        };
        self.out.write_all(b"\"")?;
        for &c in &data {
            match c {
                b'"' => self.out.write_all(b"\\\"")?,
                b'\\' => self.out.write_all(b"\\\\")?,
                b'/' => self.out.write_all(b"\\/")?,
                8 => self.out.write_all(b"\\b")?,
                12 => self.out.write_all(b"\\f")?,
                b'\n' => self.out.write_all(b"\\n")?,
                b'\r' => self.out.write_all(b"\\r")?,
                b'\t' => self.out.write_all(b"\\t")?,
                _ => self.out.write_all(&[c])?,
            }
        }
        self.out.write_all(b"\"")
    }
}

/// The gid tables `write_graph` installs before walking (:626-650).
struct Gids {
    /// `ND_gid` per arena node.
    node: Vec<usize>,
    /// `ED_gid` per ROOT edge (the subgraph images look theirs up by
    /// `(tail, head, key)`).
    edge: Vec<usize>,
    /// root edge index by logical edge identity
    by_key: HashMap<(NodeId, NodeId, String), usize>,
}

impl Gids {
    /// `write_graph`'s prologue (:630-650): `label_subgs` numbers the
    /// subgraphs in preorder, then the node walk assigns `sgcnt + ncnt` to
    /// every non-cluster node and `ecnt++` to each out-edge.  A node's out
    /// list is the sequence dict's order — (head node, edge sequence).
    fn new(g: &Graph) -> Gids {
        let sgcnt = subgraph_count(g);
        let live: Vec<NodeId> = g.iter_live_nodes().map(|(id, _)| id).collect();
        let mut node = vec![usize::MAX; g.iter_nodes().count()];
        for (i, id) in live.iter().enumerate() {
            node[*id] = sgcnt + i;
        }
        let mut edge = vec![0usize; g.edges.len()];
        let mut by_key = HashMap::new();
        for (i, e) in g.edges.iter().enumerate() {
            by_key.insert((e.tail, e.head, e.key.clone()), i);
        }
        let mut next = 0usize;
        for id in &live {
            let mut outs: Vec<usize> = (0..g.edges.len())
                .filter(|&i| g.edges[i].tail == *id)
                .collect();
            outs.sort_by_key(|&i| (node[g.edges[i].head], i));
            for i in outs {
                edge[i] = next;
                next += 1;
            }
        }
        Gids { node, edge, by_key }
    }

    fn edge_of(&self, e: &Edge) -> usize {
        self.by_key[&(e.tail, e.head, e.key.clone())]
    }
}

/// `label_subgs`' counter (:624-639): every subgraph, root excluded.
fn subgraph_count(g: &Graph) -> usize {
    g.subgraphs.iter().map(|s| 1 + subgraph_count(s)).sum()
}

/// C `write_attrs` (:342-362): every declared attribute of the object, in
/// dict (name) order.  An empty value is skipped unless the name is `label`.
fn write_attrs(w: &mut Json<'_>, attrs: &AttrList, level: usize) -> io::Result<()> {
    for d in attrs.iter() {
        if d.defval.is_empty() && d.name != "label" {
            continue;
        }
        w.raw(",\n")?;
        w.indent(level)?;
        w.string(&d.name)?;
        w.raw(": ")?;
        w.string(&d.defval)?;
    }
    Ok(())
}

/// `write_hdr` (:364-379): the root also spells its directedness.
fn write_hdr(g: &Graph, top: bool, level: usize, w: &mut Json<'_>) -> io::Result<()> {
    w.indent(level)?;
    w.raw("\"name\": ")?;
    w.string(&g.name)?;
    if top {
        w.raw(",\n")?;
        w.indent(level)?;
        w.raw("\"directed\": ")?;
        w.raw(if matches!(g.kind, GraphKind::Digraph) {
            "true"
        } else {
            "false"
        })?;
        w.raw(",\n")?;
        w.indent(level)?;
        w.raw("\"strict\": ")?;
        w.raw(if g.strict { "true" } else { "false" })?;
    }
    Ok(())
}

/// `write_node` (:517-535): the top-level form, a full object.
fn write_node(n: &Node, gid: usize, level: usize, w: &mut Json<'_>) -> io::Result<()> {
    w.indent(level)?;
    w.raw("{\n")?;
    w.indent(level + 1)?;
    w.raw(&format!("\"_gvid\": {gid}"))?;
    w.raw(",\n")?;
    w.indent(level + 1)?;
    w.raw("\"name\": ")?;
    w.string(&n.name)?;
    write_attrs(w, &n.attrs, level + 1)?;
    w.raw("\n")?;
    w.indent(level)?;
    w.raw("}")
}

/// `write_edge` (:445-467): the top-level form.
fn write_edge(
    e: &Edge,
    gid: usize,
    tail: usize,
    head: usize,
    level: usize,
    w: &mut Json<'_>,
) -> io::Result<()> {
    w.indent(level)?;
    w.raw("{\n")?;
    w.indent(level + 1)?;
    w.raw(&format!("\"_gvid\": {gid}"))?;
    w.raw(",\n")?;
    w.indent(level + 1)?;
    w.raw(&format!("\"tail\": {tail}"))?;
    w.raw(",\n")?;
    w.indent(level + 1)?;
    w.raw(&format!("\"head\": {head}"))?;
    write_attrs(w, &e.attrs, level + 1)?;
    w.raw("\n")?;
    w.indent(level)?;
    w.raw("}")
}

/// The nodes installed in `g`, in `agfstnode` order: cgraph's `n_seq` is a
/// sequence tree, and the port's arena indices ARE creation order.
fn member_nodes(g: &Graph) -> Vec<NodeId> {
    let mut ids: Vec<NodeId> = g.nodes.iter().map(|(_, id)| *id).collect();
    ids.sort_unstable();
    ids
}

/// `write_nodes` (:517-580) for one graph.
fn write_nodes(
    g: &Graph,
    top: bool,
    has_subgs: bool,
    level: usize,
    gids: &Gids,
    w: &mut Json<'_>,
) -> io::Result<()> {
    let nodes = member_nodes(g);
    // `only_clusters`: every node is a cluster's synthetic node.  The port
    // does not materialize those, so an empty member list is the same case.
    if nodes.is_empty() {
        if has_subgs && top {
            // close the `objects` array `write_subgs` left open
            w.raw("\n")?;
            w.indent(level)?;
            w.raw("]")?;
        }
        return Ok(());
    }
    w.raw(",\n")?;
    let inner = if top {
        if !has_subgs {
            w.indent(level)?;
            w.raw("\"objects\": [\n")?;
        }
        level + 1
    } else {
        w.indent(level)?;
        w.raw("\"nodes\": [\n")?;
        w.indent(level + 1)?;
        level + 1
    };
    let mut sep = "";
    for id in &nodes {
        w.raw(sep)?;
        sep = if top { ",\n" } else { "," };
        if top {
            let (_, n) = g.iter_nodes().find(|(i, _)| i == id).expect("member node");
            write_node(n, gids.node[*id], inner, w)?;
        } else {
            w.raw(&format!("{}", gids.node[*id]))?;
        }
    }
    w.raw("\n")?;
    w.indent(level)?;
    w.raw("]")
}

/// `write_edges` (:457-515): the array is AGSEQ (creation) order.
fn write_edges(g: &Graph, top: bool, level: usize, gids: &Gids, w: &mut Json<'_>) -> io::Result<()> {
    if g.edges.is_empty() {
        return Ok(());
    }
    w.raw(",\n")?;
    w.indent(level)?;
    if top {
        w.raw("\"edges\": [\n")?;
    } else {
        w.raw("\"edges\": [\n")?;
        w.indent(level + 1)?;
    }
    let inner = level + 1;
    // the array is sorted by AGSEQ, i.e. the ROOT edge's creation index: a
    // subgraph's images are installed in node-major order by the port's
    // model, while C's edge sequence tree keeps creation order everywhere
    let mut order: Vec<(usize, &Edge)> = g.edges.iter().map(|e| (gids.edge_of(e), e)).collect();
    order.sort_by_key(|(i, _)| *i);
    let mut sep = "";
    for (idx, e) in order {
        w.raw(sep)?;
        sep = if top { ",\n" } else { "," };
        let gid = gids.edge[idx];
        if top {
            write_edge(e, gid, gids.node[e.tail], gids.node[e.head], inner, w)?;
        } else {
            w.raw(&format!("{gid}"))?;
        }
    }
    w.raw("\n")?;
    w.indent(level)?;
    w.raw("]")
}

/// The preorder gid `label_subgs` (:624-639) gives the `i`-th child of a
/// graph whose first child is numbered `base`: the child itself, then the
/// whole subtree of every earlier sibling.  The ROOT is not numbered
/// (:628), so its children start at 0.
fn child_gid(base: usize, g: &Graph, i: usize) -> usize {
    let mut gid = base;
    for s in &g.subgraphs[..i] {
        gid += 1 + subgraph_count(s);
    }
    gid
}

/// `write_subg` (:383-395): one subgraph object, then its own subgraphs as
/// SIBLINGS in the same `objects` array (the preorder flattening).
fn write_subg(
    g: &Graph,
    gid: usize,
    sgcnt: usize,
    level: usize,
    gids: &Gids,
    w: &mut Json<'_>,
) -> io::Result<()> {
    write_graph(g, false, gid, sgcnt, level, gids, w)?;
    for (i, sg) in g.subgraphs.iter().enumerate() {
        w.raw(",\n")?;
        write_subg(sg, child_gid(gid + 1, g, i), sgcnt, level, gids, w)?;
    }
    Ok(())
}

/// `write_graph` (:626-705).
fn write_graph(
    g: &Graph,
    top: bool,
    gid: usize,
    sgcnt: usize,
    level: usize,
    gids: &Gids,
    w: &mut Json<'_>,
) -> io::Result<()> {
    w.indent(level)?;
    w.raw("{\n")?;
    write_hdr(g, top, level + 1, w)?;
    write_attrs(w, &g.attrs.own, level + 1)?;
    w.raw(",\n")?;
    w.indent(level + 1)?;
    if top {
        w.raw(&format!("\"_subgraph_cnt\": {sgcnt}"))?;
    } else {
        w.raw(&format!("\"_gvid\": {gid}"))?;
    }

    let has_subgs = !g.subgraphs.is_empty();
    if has_subgs {
        w.raw(",\n")?;
        w.indent(level + 1)?;
        if top {
            w.raw("\"objects\": [\n")?;
        } else {
            w.raw("\"subgraphs\": [\n")?;
            w.indent(level + 2)?;
        }
        let mut sep = "";
        for (i, sg) in g.subgraphs.iter().enumerate() {
            let sgid = child_gid(if top { 0 } else { gid + 1 }, g, i);
            w.raw(sep)?;
            sep = ",\n";
            if top {
                write_subg(sg, sgid, sgcnt, level + 2, gids, w)?;
            } else {
                w.raw(&format!("{sgid}"))?;
            }
        }
        if !top {
            w.raw("\n")?;
            w.indent(level + 1)?;
            w.raw("]")?;
        }
    }

    write_nodes(g, top, has_subgs, level + 1, gids, w)?;
    write_edges(g, top, level + 1, gids, w)?;
    w.raw("\n")?;
    w.indent(level)?;
    if top {
        w.raw("}\n")
    } else {
        w.raw("}")
    }
}

/// Renders the graph as Graphviz's JSON object model.
pub fn render_json(g: &Graph, w: &mut dyn Write) -> io::Result<()> {
    let gids = Gids::new(g);
    let sgcnt = subgraph_count(g);
    let mut j = Json {
        out: w,
        latin1: html::charset_is_latin1(g),
    };
    write_graph(g, true, 0, sgcnt, 0, &gids, &mut j)
}
