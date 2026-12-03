//! The patchwork layout engine (M2 W2) — `lib/patchwork` behind the P25
//! [`LayoutEngine`] trait: `patchworkinit.c` (161 lines) here, `patchwork.c`
//! in [`tree`] and `tree_map.c` in [`tree_map`].  The squarified treemap:
//! no RNG, no solver, no component split, and edges are never routed —
//! "neither for a notion of connectivity nor during drawing" (the C file's
//! own comment, patchworkinit.c:115-118; probed: no `class="edge"` groups).
//!
//! Pipeline (patchworkinit.c:119-128): `patchwork_init_graph` — the
//! node-default `shape=box` CREATION (canon-visible even on empty graphs),
//! the edge-type store (never consumed — no edge is routed), `Ndim = 2`,
//! `mkClusters`, the per-node `shape` agset — then the empty-graph early
//! return, `patchworkLayout` (tree build → root rectangle → level tiling →
//! writeback), and `dotneato_postprocess` (the W1 neato-family postproc —
//! this engine is its first live consumer).  The full behavioral spec is
//! `docs/specs/allium/patchwork.allium` (distilled from the C at brief
//! time; its rulings 1-3 govern the qsort tie permutation, the treemap
//! overflow abort and the float specials).
//!
//! `gvc::PatchworkEngine` — the plugin object — stays in `gvc.rs` and calls
//! [`patchwork_layout`] across the module boundary (the nop precedent).

mod tree;
mod tree_map;

use crate::cgraph::model::{AttrCat, Boxf, Graph};
use crate::common::spline::EDGETYPE_LINE;
use crate::layout::neato::postproc::{
    self as neato_post, do_graph_label as neato_do_graph_label, EdgePost, GraphPost, LabelPost,
    NodePost, PostState,
};
use crate::layout::{LayoutCtx, LayoutFailure};

use tree::TreeNode;
use tree_map::Rectangle;

/// The engine's per-node geometry survival set (allium InitNodeClobberRule):
/// the treemap cell survives to the renderers only through `ND_coord` and
/// the `ND_lw`/`ND_rw`/`ND_ht` pair (written BEFORE common_init_node's
/// attribute clobber).
pub(crate) struct NodeGeo {
    pub coord: (f64, f64),
    pub lw: f64,
    pub rw: f64,
    pub ht: f64,
}

impl NodeGeo {
    fn new() -> Self {
        NodeGeo {
            coord: (0.0, 0.0),
            lw: 0.0,
            rw: 0.0,
            ht: 0.0,
        }
    }
}

/// The cluster arena `mkClusters` builds (patchworkinit.c:37-72): preorder,
/// `paths[0]` = the root, `children[gi]` = the immediate child clusters in
/// depth-first DISCOVERY order — clusters nested inside plain subgraphs are
/// HOISTED into the nearest cluster ancestor's list.
pub(crate) struct GraphTree {
    pub paths: Vec<Vec<usize>>,
    pub children: Vec<Vec<usize>>,
}

impl GraphTree {
    /// `GD_n_cluster(g)` per level (patchworkinit.c:64).
    #[allow(dead_code, reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs")]
    pub(crate) fn n_cluster(&self, gi: usize) -> usize {
        self.children[gi].len()
    }
}

/// `is_a_cluster` (utils.c:695-699) for a SUBGRAPH — the root arm never
/// fires (mkClusters only tests children): the name starts with "cluster"
/// CASE-INSENSITIVELY, or the `cluster` attribute is mapBool-true.
fn is_a_cluster(g: &Graph, path: &[usize]) -> bool {
    let name = g.subgraph(path).name.clone();
    if name.len() >= 7 && name.as_bytes()[..7].eq_ignore_ascii_case(b"cluster") {
        return true;
    }
    match g.attr(path, AttrCat::Graph, "cluster") {
        // mapBool(p, false) (utils.c:325-344) — the shared exact
        // transcription (strcasecmp in every arm; B1)
        Some(v) => crate::common::map_bool(v),
        None => false,
    }
}

/// `mkClusters` (patchworkinit.c:37-72) — ONE scan per level in subgraph
/// creation order: a cluster child appends to the enclosing list and recurses
/// with a fresh list (its own children); a non-cluster child recurses with
/// the SAME list (hoisting).  The C tail's `[0]` NULL placeholder and the
/// `GD_n_cluster`/`GD_clust` attach are the arena's `children` Vec here.
fn mk_clusters(g: &Graph) -> GraphTree {
    let mut tree = GraphTree {
        paths: vec![Vec::new()],
        children: vec![Vec::new()],
    };
    let mut root_children = std::mem::take(&mut tree.children[0]);
    rec_clusters(g, &[], &mut tree, &mut root_children);
    tree.children[0] = root_children;
    tree
}

fn rec_clusters(g: &Graph, path: &[usize], tree: &mut GraphTree, mine: &mut Vec<usize>) {
    let n_subs = g.subgraph(path).subgraphs.len();
    for i in 0..n_subs {
        let mut child = path.to_vec();
        child.push(i);
        if is_a_cluster(g, &child) {
            let ix = tree.paths.len();
            tree.paths.push(child.clone());
            tree.children.push(Vec::new());
            mine.push(ix);
            let mut sub = Vec::new();
            rec_clusters(g, &child, tree, &mut sub);
            tree.children[ix] = sub;
        } else {
            rec_clusters(g, &child, tree, mine);
        }
    }
}

/// `patchwork_layout` (patchworkinit.c:119-128) — the engine entry behind
/// [`LayoutEngine`].
pub fn patchwork_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    // ---- patchwork_init_graph (patchworkinit.c:106-113) ----
    // :108 — `N_shape = agattr_text(g, AGNODE, "shape", "box")`: CREATES the
    // node-default attribute (canon-visible on node-less graphs) and seeds
    // every existing node's own value (addattr).
    g.set_attr(&[], AttrCat::Node, "shape", "box");
    // :109 — `setEdgeType(g, EDGETYPE_LINE)` (utils.c:1423-1437): the
    // faithful transcription lives once in [`crate::layout::neato::state`]
    // (the neato family's own init reads it); the store is never consumed by
    // anything but addXLabels' EDGE_TYPE read (postproc.c:418), and the
    // unknown-value warning rides the same warn_stderr channel byte-for-byte
    let et = crate::layout::neato::state::set_edge_type(g, EDGETYPE_LINE);
    // :110 — `Ndim = GD_ndim(g) = 2` (the algorithm only makes sense in 2D)
    g.layout.ndim = 2;
    // :111 — mkClusters
    let graphs = mk_clusters(g);
    // :112 — patchwork_init_node_edge: the per-node `agset(n, "shape",
    // "box")` (:74-77 via :98).  The rdata array / `GD_neato_nlist` /
    // `ND_alg` / the per-edge record binds (:84-104) are allocated-but-never-
    // read in C — no port surface.
    let n_nodes = g.iter_nodes().count();
    for id in 0..n_nodes {
        g.set_node_attr(id, "shape", "box");
    }

    // C's graph_init ran do_graph_label BEFORE the engine (input.c:709) —
    // before the patchworkinit.c:123 guard too, so even the early-return
    // graph carries the root label record (its lp/lwidth/lheight attach on
    // -Tdot, output.c:243-252).  The port folds that slice here.
    let (root_label, mut label_sink) = root_graph_label(g);
    for (level, text) in label_sink.drain(..) {
        if text.is_empty() {
            ctx.diagnostics.record_count_only(level);
        } else {
            ctx.diagnostics.record(level, text);
        }
    }

    // :123 — the empty guard, BEFORE patchworkLayout AND before
    // dotneato_postprocess: the run's remaining engine effects are the
    // layout and the post pass.
    if n_nodes == 0 && graphs.children[0].is_empty() {
        // the early return still carries the init-time label record: the
        // render-side attach (rec_attach_attrs) gates lp/lwidth/lheight on
        // the GRAPH_LABEL bit + the record (output.c:239-252) and emit_graph
        // draws the label text — both read the emit rows below
        g.layout.has_labels |= root_label.has_labels_bit;
        if let Some(l) = &root_label.label {
            g.layout.root_label_pos = Some(l.pos);
            g.layout.root_label_dimen = Some(l.dimen);
        }
        return Ok(());
    }

    // ---- patchworkLayout (patchwork.c:268-282) ----
    // :271-273 — `agfind*`: the area/inset symbols are EXISTING attrs only
    let area_node_declared = g.attr_def(&[], AttrCat::Node, "area").is_some();
    let area_graph_declared = g.attr_def(&[], AttrCat::Graph, "area").is_some();
    let inset_declared = g.attr_def(&[], AttrCat::Graph, "inset").is_some();
    let vertices_declared = g.attr_def(&[], AttrCat::Node, "vertices").is_some();

    let mut arena: Vec<TreeNode> = Vec::new();
    let mut sparent: Vec<Option<usize>> = vec![None; n_nodes];
    // :276 — root = mkTree(g, gp, ap, mp)
    let root = tree::mk_tree(
        g,
        &mut arena,
        &graphs,
        0,
        &mut sparent,
        area_node_declared,
        area_graph_declared,
        inset_declared,
    );
    // :277-278 — total = root->area; the root rectangle at the ORIGIN with
    // side sqrt(total + 0.1), spelled in C as TWO sqrt calls of the same
    // expression (bit-identical; one call here)
    let total = arena[root].area;
    let side = (total + 0.1).sqrt();
    arena[root].r = Rectangle {
        x: [0.0, 0.0],
        size: [side, side],
    };
    // :279 — layoutTree
    tree::layout_tree(&mut arena)?;
    // :280 — walkTree (+ finishNode's common_init_node per node)
    let mut geo: Vec<NodeGeo> = (0..n_nodes).map(|_| NodeGeo::new()).collect();
    let mut bbs: Vec<Option<Boxf>> = vec![None; graphs.paths.len()];
    let mut inits: Vec<Option<tree::NodeInit>> = (0..n_nodes).map(|_| None).collect();
    tree::walk_tree(
        g,
        &arena,
        root,
        &graphs,
        &mut bbs,
        &mut geo,
        &mut inits,
        &mut ctx.diagnostics,
        vertices_declared,
    )?;

    // ---- dotneato_postprocess (patchworkinit.c:127) ----
    // C's `graph_init` ran do_graph_label BEFORE the engine (input.c:709);
    // the port folds that slice here, ahead of the post pass that reads it.
    let mut st = build_post_state(g, &graphs, &bbs, &geo, &inits, et);
    // the label record computed at init (see root_graph_label above)
    st.graphs[0].label = root_label.label;
    st.graphs[0].label_pos = root_label.label_pos;
    st.has_labels |= root_label.has_labels_bit;
    // C prints its `agwarningf`s immediately; the engine threads the post
    // pass's records into the layout's diagnostics so the CLI's single drain
    // sees them in order.
    let mut sink: neato_post::DiagSink = Vec::new();
    neato_post::gv_postprocess(&mut sink, &mut st, true);
    for (level, text) in sink {
        if text.is_empty() {
            ctx.diagnostics.record_count_only(level);
        } else {
            ctx.diagnostics.record(level, text);
        }
    }

    // the emit rows (the dot engine's `attach_layout_rows` twin)
    attach_rows(g, &st, &graphs, &geo, &inits)?;
    Ok(())
}

/// `do_graph_label`'s root slice (input.c:830-871), computed at the point C
/// runs it — inside `graph_init`, before the engine's layout (input.c:709)
/// and therefore before the empty-graph early return.  The caller transfers
/// the fields onto the PostState it builds after `patchworkLayout`.
fn root_graph_label(g: &Graph) -> (RootLabel, neato_post::DiagSink) {
    let mut st = PostState {
        graphs: vec![neato_post::GraphPost::default()],
        ..PostState::default()
    };
    let mut sink: neato_post::DiagSink = Vec::new();
    neato_do_graph_label(g, &mut st, &mut sink);
    // the sink carries the html graph-label error (DEV-009) — the caller
    // records it before the guard, matching C's print-at-raise + count
    (
        RootLabel {
            label: st.graphs[0].label.clone(),
            label_pos: st.graphs[0].label_pos,
            has_labels_bit: st.has_labels,
        },
        sink,
    )
}

/// The init-time root label fields ([`root_graph_label`]).
struct RootLabel {
    label: Option<LabelPost>,
    label_pos: u8,
    has_labels_bit: u8,
}

/// The PostState build ([`neato_post::PostState`]): the graph bb tree, the
/// node rows (coord/xlabel/poly dims) and the edge rows (all spline-less —
/// patchwork routes no edges).
fn build_post_state(
    g: &Graph,
    graphs: &GraphTree,
    bbs: &[Option<Boxf>],
    geo: &[NodeGeo],
    inits: &[Option<tree::NodeInit>],
    et: u16,
) -> PostState {
    let n_nodes = g.iter_nodes().count();
    let st = PostState {
        live: Vec::new(), // patchwork never deletes a node
        graphs: graphs
            .paths
            .iter()
            .enumerate()
            .map(|(gi, _)| GraphPost {
                children: graphs.children[gi].clone(),
                bb: bbs[gi].unwrap_or_default(),
                label: None,
                label_pos: 0,
                border: [(0.0, 0.0); 4],
            })
            .collect(),
        nodes: (0..n_nodes)
            .map(|id| NodePost {
                coord: geo[id].coord,
                xlabel: inits[id]
                    .as_ref()
                    .and_then(|ini| ini.xlabel.as_ref())
                    .map(|xl| LabelPost {
                        text: xl.text.clone(),
                        pos: xl.pos,
                        dimen: xl.dimen,
                        set: false,
                    }),
                width_in: inits[id].as_ref().map(|i| i.poly_w).unwrap_or(0.0),
                height_in: inits[id].as_ref().map(|i| i.poly_h).unwrap_or(0.0),
            })
            .collect(),
        edges: g
            .edges
            .iter()
            .map(|e| {
                let (tail, head) = (e.tail, e.head);
                EdgePost {
                    spl: None,
                    tail_name: g.node(tail).name.clone(),
                    head_name: g.node(head).name.clone(),
                    tail_node: tail,
                    head_node: head,
                    ..EdgePost::default()
                }
            })
            .collect(),
        // GD_rankdir's LOW bits stay 0 for patchwork (allium
        // GraphInitPreStage — use_rankdir is false, input.c:655), so flip is
        // false and the post translate offset is the root bb's LL however
        // `rankdir=` is set.
        rankdir: 0,
        state_gvsplines: false,
        concentrate: false,
        et,
        has_labels: g.layout.has_labels,
        edge_labels_done: false,
        force: {
            // late_bool(gp, force, true) (postproc.c:568, utils.c:98-103) —
            // the `forcelabels` attribute over mapBool(p, false), hoisted
            // from addXLabels (see the PostState::force docs).  mapBool is
            // case-insensitive in every arm (B1) — the shared transcription.
            if g.attr_def(&[], AttrCat::Graph, "forcelabels").is_none() {
                true
            } else {
                crate::common::map_bool(
                    g.attr(&[], AttrCat::Graph, "forcelabels").unwrap_or_default(),
                )
            }
        },
    };
    st
}

/// The emit-row fill — the placed geometry moves onto
/// [`crate::cgraph::model::Layout`] at the point C's `patchwork_layout`
/// hands the graph to the renderer (the dot engine's `attach_layout_rows`
/// twin).  Renderers stay engine-blind (P23).
fn attach_rows(
    g: &mut Graph,
    st: &PostState,
    graphs: &GraphTree,
    geo: &[NodeGeo],
    inits: &[Option<tree::NodeInit>],
) -> Result<(), LayoutFailure> {
    let n_nodes = st.nodes.len();
    let n_edges = st.edges.len();
    g.layout.pos = vec![None; n_nodes];
    g.layout.node_geom = vec![None; n_nodes];
    g.layout.polygon = vec![None; n_nodes];
    g.layout.node_xlabel_pos = vec![None; n_nodes];
    g.layout.splines = vec![None; n_edges];
    g.layout.edge_label_pos = vec![None; n_edges];
    g.layout.head_label_pos = vec![None; n_edges];
    g.layout.tail_label_pos = vec![None; n_edges];
    g.layout.edge_label_set = vec![false; n_edges];
    g.layout.head_label_set = vec![false; n_edges];
    g.layout.tail_label_set = vec![false; n_edges];
    g.layout.edge_xlabel_pos = vec![None; n_edges];
    g.layout.bb = st.graphs[0].bb;
    g.layout.has_labels = st.has_labels;
    // the dot convention: `cluster_paths`/`clusters` hold GD_clust(root)'s
    // entries — the arena's clusters, the root (paths[0]) excluded
    g.layout.cluster_paths = graphs.paths[1..].to_vec();
    g.layout.clusters = (1..st.graphs.len())
        .map(|gi| crate::cgraph::model::ClusterGeom {
            bb: st.graphs[gi].bb,
            label_pos: st.graphs[gi].label.as_ref().map(|l| l.pos),
            label_dimen: st.graphs[gi].label.as_ref().map(|l| l.dimen),
        })
        .collect();
    // GD_label(root)->pos/dimen (output.c:239-247): the attach gate is the
    // label RECORD (non-empty text, set by do_graph_label) — NOT the `set`
    // bit.  place_root_label runs only when the record was unset, so an
    // early-return (empty) graph's label attaches at its zero pos with its
    // sized dimen (the probed `lp="0,0"` + lwidth/lheight on `graph
    // {label="x"}`).
    if let Some(l) = &st.graphs[0].label {
        g.layout.root_label_pos = Some(l.pos);
        g.layout.root_label_dimen = Some(l.dimen);
    }
    for id in 0..n_nodes {
        // ND_coord, post-translate
        g.layout.pos[id] = Some(st.nodes[id].coord);
        // ND_xlabel(n)->pos, only when the solver set it (output.c:309-313)
        g.layout.node_xlabel_pos[id] = st.nodes[id]
            .xlabel
            .as_ref()
            .filter(|l| l.set)
            .map(|l| l.pos);
        // the NodeGeom projection: ND_lw/ND_rw/ND_ht are the TREEMAP cell
        // (survival map, allium InitNodeClobberRule); the emit-time ND_bb is
        // the cell box around the translated center
        let (lw, rw, ht) = (geo[id].lw, geo[id].rw, geo[id].ht);
        g.layout.node_geom[id] = Some(crate::cgraph::model::NodeGeom {
            bb: (
                (st.nodes[id].coord.0 - lw, st.nodes[id].coord.1 - ht / 2.0),
                (st.nodes[id].coord.0 + rw, st.nodes[id].coord.1 + ht / 2.0),
            ),
            ht,
            lw,
            rw,
        });
        // the `vertices` attach rows (output.c:320-345) — the polygon the
        // engine's poly_init built, attached only under a declared
        // `vertices`
        if let Some(init) = &inits[id] {
            if let Some(poly) = &init.poly {
                g.layout.polygon[id] = Some(crate::cgraph::model::PolyEmit {
                    vertices: poly.vertices.clone(),
                    sides: poly.sides,
                    width: init.poly_w,
                    height: init.poly_h,
                });
            }
        }
    }
    Ok(())
}
