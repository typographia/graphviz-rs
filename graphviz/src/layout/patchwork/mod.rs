//! The patchwork layout engine (M2 W2) — `lib/patchwork` behind the P25
mod tree;
mod tree_map;
use crate::cgraph::model::{AttrCat, Boxf, Graph};
use crate::common::spline::EDGETYPE_LINE;
use crate::layout::neato::postproc::{
    self as neato_post, EdgePost, GraphPost, LabelPost, NodePost, PostState,
    do_graph_label as neato_do_graph_label,
};
use crate::layout::{LayoutCtx, LayoutFailure};
use tree::TreeNode;
use tree_map::Rectangle;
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
pub(crate) struct GraphTree {
    pub paths: Vec<Vec<usize>>,
    pub children: Vec<Vec<usize>>,
}
impl GraphTree {
    #[allow(
        dead_code,
        reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs"
    )]
    pub(crate) fn n_cluster(&self, gi: usize) -> usize {
        self.children[gi].len()
    }
}
fn is_a_cluster(g: &Graph, path: &[usize]) -> bool {
    let name = g.subgraph(path).name.clone();
    if name.len() >= 7 && name.as_bytes()[..7].eq_ignore_ascii_case(b"cluster") {
        return true;
    }
    match g.attr(path, AttrCat::Graph, "cluster") {
        Some(v) => crate::common::map_bool(v),
        None => false,
    }
}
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
pub fn patchwork_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    g.set_attr(&[], AttrCat::Node, "shape", "box");
    let et = crate::layout::neato::state::set_edge_type(g, EDGETYPE_LINE);
    g.layout.ndim = 2;
    let graphs = mk_clusters(g);
    let n_nodes = g.iter_nodes().count();
    for id in 0..n_nodes {
        g.set_node_attr(id, "shape", "box");
    }
    let (root_label, mut label_sink) = root_graph_label(g);
    for (level, text) in label_sink.drain(..) {
        if text.is_empty() {
            ctx.diagnostics.record_count_only(level);
        } else {
            ctx.diagnostics.record(level, text);
        }
    }
    if n_nodes == 0 && graphs.children[0].is_empty() {
        g.layout.has_labels |= root_label.has_labels_bit;
        if let Some(l) = &root_label.label {
            g.layout.root_label_pos = Some(l.pos);
            g.layout.root_label_dimen = Some(l.dimen);
        }
        return Ok(());
    }
    let area_node_declared = g.attr_def(&[], AttrCat::Node, "area").is_some();
    let area_graph_declared = g.attr_def(&[], AttrCat::Graph, "area").is_some();
    let inset_declared = g.attr_def(&[], AttrCat::Graph, "inset").is_some();
    let vertices_declared = g.attr_def(&[], AttrCat::Node, "vertices").is_some();
    let mut arena: Vec<TreeNode> = Vec::new();
    let mut sparent: Vec<Option<usize>> = vec![None; n_nodes];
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
    let total = arena[root].area;
    let side = (total + 0.1).sqrt();
    arena[root].r = Rectangle {
        x: [0.0, 0.0],
        size: [side, side],
    };
    tree::layout_tree(&mut arena)?;
    let mut geo: Vec<NodeGeo> = (0..n_nodes).map_collect(|_| NodeGeo::new());
    let mut bbs: Vec<Option<Boxf>> = vec![None; graphs.paths.len()];
    let mut inits: Vec<Option<tree::NodeInit>> = (0..n_nodes).map_collect(|_| None);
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
    let mut st = build_post_state(g, &graphs, &bbs, &geo, &inits, et);
    st.graphs[0].label = root_label.label;
    st.graphs[0].label_pos = root_label.label_pos;
    st.has_labels |= root_label.has_labels_bit;
    let mut sink: neato_post::DiagSink = Vec::new();
    neato_post::gv_postprocess(&mut sink, &mut st, true);
    for (level, text) in sink {
        if text.is_empty() {
            ctx.diagnostics.record_count_only(level);
        } else {
            ctx.diagnostics.record(level, text);
        }
    }
    attach_rows(g, &st, &graphs, &geo, &inits)?;
    Ok(())
}
fn root_graph_label(g: &Graph) -> (RootLabel, neato_post::DiagSink) {
    let mut st = PostState {
        graphs: vec![neato_post::GraphPost::default()],
        ..PostState::default()
    };
    let mut sink: neato_post::DiagSink = Vec::new();
    neato_do_graph_label(g, &mut st, &mut sink);
    (
        RootLabel {
            label: st.graphs[0].label.clone(),
            label_pos: st.graphs[0].label_pos,
            has_labels_bit: st.has_labels,
        },
        sink,
    )
}
struct RootLabel {
    label: Option<LabelPost>,
    label_pos: u8,
    has_labels_bit: u8,
}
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
        live: Vec::new(),
        graphs: graphs
            .paths
            .iter()
            .enumerate()
            .map_collect(|(gi, _)| GraphPost {
                children: graphs.children[gi].clone(),
                bb: bbs[gi].unwrap_or_default(),
                label: None,
                label_pos: 0,
                border: [(0.0, 0.0); 4],
            }),
        nodes: (0..n_nodes).map_collect(|id| NodePost {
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
        }),
        edges: g.edges.iter().map_collect(|e| {
            let (tail, head) = (e.tail, e.head);
            EdgePost {
                spl: None,
                tail_name: g.node(tail).name.clone(),
                head_name: g.node(head).name.clone(),
                tail_node: tail,
                head_node: head,
                ..EdgePost::default()
            }
        }),
        rankdir: 0,
        state_gvsplines: false,
        concentrate: false,
        et,
        has_labels: g.layout.has_labels,
        edge_labels_done: false,
        force: {
            if g.attr_def(&[], AttrCat::Graph, "forcelabels").is_none() {
                true
            } else {
                crate::common::map_bool(
                    g.attr(&[], AttrCat::Graph, "forcelabels")
                        .unwrap_or_default(),
                )
            }
        },
    };
    st
}
fn attach_rows(
    g: &mut Graph,
    st: &PostState,
    graphs: &GraphTree,
    geo: &[NodeGeo],
    inits: &[Option<tree::NodeInit>],
) -> Result<(), LayoutFailure> {
    let n_nodes = st.nodes.len();
    let n_edges = st.edges.len();
    g.layout.pos.assign_filled(n_nodes, None);
    g.layout.node_geom.assign_filled(n_nodes, None);
    g.layout.polygon.assign_filled(n_nodes, None);
    g.layout.node_xlabel_pos.assign_filled(n_nodes, None);
    g.layout.splines.assign_filled(n_edges, None);
    g.layout.edge_label_pos.assign_filled(n_edges, None);
    g.layout.head_label_pos.assign_filled(n_edges, None);
    g.layout.tail_label_pos.assign_filled(n_edges, None);
    g.layout.edge_label_set.assign_filled(n_edges, false);
    g.layout.head_label_set.assign_filled(n_edges, false);
    g.layout.tail_label_set.assign_filled(n_edges, false);
    g.layout.edge_xlabel_pos.assign_filled(n_edges, None);
    g.layout.bb = st.graphs[0].bb;
    g.layout.has_labels = st.has_labels;
    g.layout
        .cluster_paths
        .assign_vec(graphs.paths[1..].to_vec());
    g.layout
        .clusters
        .assign_vec(
            (1..st.graphs.len()).map_collect(|gi| crate::cgraph::model::ClusterGeom {
                bb: st.graphs[gi].bb,
                label_pos: st.graphs[gi].label.as_ref().map(|l| l.pos),
                label_dimen: st.graphs[gi].label.as_ref().map(|l| l.dimen),
            }),
        );
    if let Some(l) = &st.graphs[0].label {
        g.layout.root_label_pos = Some(l.pos);
        g.layout.root_label_dimen = Some(l.dimen);
    }
    for id in 0..n_nodes {
        g.layout.pos[id] = Some(st.nodes[id].coord);
        g.layout.node_xlabel_pos[id] = st.nodes[id]
            .xlabel
            .as_ref()
            .filter(|l| l.set)
            .map(|l| l.pos);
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
use crate::common::iter::IteratorExt as _;
