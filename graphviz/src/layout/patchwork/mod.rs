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
use crate::common::spline::{EDGETYPE_LINE, EDGETYPE_NONE};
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
    #[allow(dead_code)]
    pub(crate) fn n_cluster(&self, gi: usize) -> usize {
        self.children[gi].len()
    }
}

/// `mapBool` (utils.c:325-344), the exact default-false reader — the
/// `cluster` attribute arm of `is_a_cluster`.  (The same transcription as
/// `layout::dot::dotinit::mapbool`; kept local so the engine does not import
/// another engine's module.)
fn map_bool(p: &str) -> bool {
    if p.is_empty() {
        return false;
    }
    if p == "false" || p == "no" {
        return false;
    }
    if p == "true" || p == "yes" {
        return true;
    }
    let b = p.as_bytes();
    if b[0].is_ascii_digit() {
        // `atoi(s) != 0` — the leading-digit integer prefix
        let mut i = 0usize;
        if matches!(b.first(), Some(b'+') | Some(b'-')) {
            i = 1;
        }
        let digits = b[i..]
            .iter()
            .take_while(|c| c.is_ascii_digit())
            .count();
        let value: i64 = p[i..i + digits].parse().unwrap_or(i64::MAX);
        return value != 0;
    }
    false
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
        Some(v) => map_bool(v),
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

/// `setEdgeType` (utils.c:1423-1436) with `edgeType` (utils.c:1374-1412):
/// the `splines` attribute resolved against the EDGETYPE_* spellings, ORed
/// into GD_flags and — for this engine — never consumed by anything but
/// `addXLabels`' `EDGE_TYPE` read (postproc.c:427).  The unknown-value
/// warning is a real `agwarningf` (the InitGraphDefaults pin).
fn set_edge_type(g: &Graph, ctx: &mut LayoutCtx) -> u16 {
    let dflt = EDGETYPE_LINE; // patchworkinit.c:109 — EDGETYPE_LINE
    let Some(s) = g.attr(&[], AttrCat::Graph, "splines") else {
        return dflt; // attribute not defined → the default
    };
    if s.is_empty() {
        return EDGETYPE_NONE; // `*s == '\0'` → NONE
    }
    let b = s.as_bytes();
    let et = if b[0] == b'0' {
        EDGETYPE_LINE
    } else if b[0].is_ascii_digit() {
        crate::common::spline::EDGETYPE_SPLINE
    } else if s.eq_ignore_ascii_case("curved") {
        crate::common::spline::EDGETYPE_CURVED
    } else if s.eq_ignore_ascii_case("compound") {
        crate::common::spline::EDGETYPE_COMPOUND
    } else if s.eq_ignore_ascii_case("false") || s.eq_ignore_ascii_case("line")
        || s.eq_ignore_ascii_case("no")
    {
        EDGETYPE_LINE
    } else if s.eq_ignore_ascii_case("none") {
        EDGETYPE_NONE
    } else if s.eq_ignore_ascii_case("ortho") {
        crate::common::spline::EDGETYPE_ORTHO
    } else if s.eq_ignore_ascii_case("polyline") {
        crate::common::spline::EDGETYPE_PLINE
    } else if s.eq_ignore_ascii_case("spline") || s.eq_ignore_ascii_case("true")
        || s.eq_ignore_ascii_case("yes")
    {
        crate::common::spline::EDGETYPE_SPLINE
    } else {
        // utils.c:1407 — `Unknown "splines" value: "%s" - ignored`
        ctx.diagnostics.record(
            crate::layout::DiagLevel::Warn,
            format!("Unknown \"splines\" value: \"{s}\" - ignored\n"),
        );
        dflt
    };
    et
}

/// `patchwork_layout` (patchworkinit.c:119-128) — the engine entry behind
/// [`LayoutEngine`].
pub fn patchwork_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    // ---- patchwork_init_graph (patchworkinit.c:106-113) ----
    // :108 — `N_shape = agattr_text(g, AGNODE, "shape", "box")`: CREATES the
    // node-default attribute (canon-visible on node-less graphs) and seeds
    // every existing node's own value (addattr).
    g.set_attr(&[], AttrCat::Node, "shape", "box");
    // :109 — the edge-type store (never consumed; see set_edge_type)
    let et = set_edge_type(g, ctx);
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

    // :123 — the empty guard, BEFORE patchworkLayout AND before
    // dotneato_postprocess: the run's only engine effects are the init
    // defaults above.
    if n_nodes == 0 && graphs.children[0].is_empty() {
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
    // C prints its `agwarningf`s immediately; the engine threads the post
    // pass's records into the layout's diagnostics so the CLI's single drain
    // sees them in order.
    let mut sink: neato_post::DiagSink = Vec::new();
    neato_do_graph_label(g, &mut st, &mut sink);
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
    let mut st = PostState {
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
            // from addXLabels (see the PostState::force docs)
            if g.attr_def(&[], AttrCat::Graph, "forcelabels").is_none() {
                true
            } else {
                let v = g
                    .attr(&[], AttrCat::Graph, "forcelabels")
                    .unwrap_or_default();
                if v.is_empty() {
                    false
                } else if v == "false" || v == "no" {
                    false
                } else if v == "true" || v == "yes" {
                    true
                } else {
                    let b = v.as_bytes();
                    if b[0].is_ascii_digit() || b[0] == b'+' || b[0] == b'-' {
                        let mut i = 0usize;
                        if matches!(b[0], b'+' | b'-') {
                            i = 1;
                        }
                        let digits = b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
                        if digits == 0 {
                            false
                        } else {
                            let val: i64 = v[i..i + digits].parse().unwrap_or(i64::MAX);
                            val != 0
                        }
                    } else {
                        false
                    }
                }
            }
        },
    };
    // GRAPH_LABEL rides the root label (do_graph_label sets it next)
    st.has_labels |= g.layout.has_labels;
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
    // GD_label(root)->pos/dimen (output.c:239-247) — placed by
    // place_root_label only when the label exists and was unset
    if let Some(l) = &st.graphs[0].label {
        if l.set {
            g.layout.root_label_pos = Some(l.pos);
            g.layout.root_label_dimen = Some(l.dimen);
        }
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
