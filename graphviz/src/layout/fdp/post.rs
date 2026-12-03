//! The emit tail: `gv_postprocess(g, 0)` (layout.c:1076 —
//! allowTranslation ZERO) over the landed neato-family PostState, plus
//! the emit-surface attach (the twopi `build_post_state`/`attach_rows`
//! pattern with fdp's rows).  Rankdir is INERT here end to end (the
//! plugin row's flags 0 → GD_flip = 0; PROBE P13).

use super::{Fdp, GraphRef};
use crate::cgraph::model::{AttrCat, Graph};
use crate::layout::{LayoutCtx, LayoutFailure};

type Pt = (f64, f64);

/// The PostState build + `gv_postprocess(g, 0)` + the attach.
pub(crate) fn gv_postprocess_fdp(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    st: &mut Fdp,
) -> Result<(), LayoutFailure> {
    use crate::layout::neato::postproc as np;

    // GD_has_labels accumulates on the root graph across init; the engine's
    // snapshot predates the per-node init in this pipeline, so fold the live
    // bits in here (2026-10-20 gate finding: node xlabels vanished from fdp).
    st.has_labels |= g.layout.has_labels;

    // ---- the graph arena: [0] the root, then the clusters in preorder ----
    let mut paths: Vec<Vec<usize>> = Vec::new();
    let mut children: Vec<Vec<usize>> = Vec::new();
    preorder_clusters(st, &[], &mut paths, &mut children);
    let n_graphs = paths.len() + 1;

    let mut graphs: Vec<np::GraphPost> = Vec::with_capacity(n_graphs);
    // [0] — the root
    graphs.push(np::GraphPost {
        children: (1..=children[0].len()).collect(),
        bb: g.layout.bb,
        label: st.root_label.clone(),
        label_pos: st.root_label_pos,
        border: [(0.0, 0.0); 4],
    });
    // [1..] — the clusters (preorder)
    for (i, p) in paths.iter().enumerate() {
        let (label, label_pos) = st
            .clust_label
            .get(p)
            .cloned()
            .unwrap_or((None, 0));
        let bb_inch = st.bb(p);
        graphs.push(np::GraphPost {
            children: children[i + 1].clone(),
            bb: (
                (
                    crate::common::shape::POINTS_PER_INCH * bb_inch.0 .0,
                    crate::common::shape::POINTS_PER_INCH * bb_inch.0 .1,
                ),
                (
                    crate::common::shape::POINTS_PER_INCH * bb_inch.1 .0,
                    crate::common::shape::POINTS_PER_INCH * bb_inch.1 .1,
                ),
            ),
            label,
            label_pos,
            border: st.border.get(p).copied().unwrap_or([(0.0, 0.0); 4]),
        });
    }
    let _ = &children;

    // ---- the nodes ----
    let nodes: Vec<np::NodePost> = (0..g.iter_nodes().count())
        .map(|i| np::NodePost {
            coord: (
                crate::common::shape::POINTS_PER_INCH * st.pos[i][0],
                crate::common::shape::POINTS_PER_INCH * st.pos[i][1],
            ),
            xlabel: st.xlabel[i].clone().map(|xl| np::LabelPost {
                text: xl.text,
                pos: (0.0, 0.0),
                dimen: xl.dimen,
                set: false,
            }),
            width_in: st.width[i],
            height_in: st.height[i],
        })
        .collect();

    // ---- the edges ----
    // the label rows merge the init records (text/dimen) with the ROUTER's
    // placement (ED_label->pos/set — clip_and_install's and makeSelfArcs'
    // write-backs land on the layout rows): a label the router placed is
    // SET and addXLabels must treat it as a fixed object, not re-place it
    let edges: Vec<np::EdgePost> = (0..g.edges.len())
        .map(|i| {
            let e = &g.edges[i];
            let to_lp = |l: &crate::common::shape::text::TextLabel,
                         pos: Option<Pt>,
                         set: bool|
             -> np::LabelPost {
                np::LabelPost {
                    text: l.text.clone(),
                    pos: pos.unwrap_or((0.0, 0.0)),
                    dimen: l.dimen,
                    set,
                }
            };
            let row_pos = |r: &[Option<Pt>]| r.get(i).copied().flatten();
            let row_set = |r: &[bool]| r.get(i).copied().unwrap_or(false);
            np::EdgePost {
                spl: g.layout.splines.get(i).and_then(|s| s.as_ref().map(|x| x.list.clone())),
                label: st.edge_label[i].as_ref().map(|l| {
                    to_lp(
                        l,
                        row_pos(&g.layout.edge_label_pos),
                        row_set(&g.layout.edge_label_set),
                    )
                }),
                xlabel: st.edge_xlabel[i].as_ref().map(|l| {
                    to_lp(l, row_pos(&g.layout.edge_xlabel_pos), false)
                }),
                head_label: st.edge_head_label[i].as_ref().map(|l| {
                    to_lp(
                        l,
                        row_pos(&g.layout.head_label_pos),
                        row_set(&g.layout.head_label_set),
                    )
                }),
                tail_label: st.edge_tail_label[i].as_ref().map(|l| {
                    to_lp(
                        l,
                        row_pos(&g.layout.tail_label_pos),
                        row_set(&g.layout.tail_label_set),
                    )
                }),
                tail_name: g.node(e.tail).name.clone(),
                head_name: g.node(e.head).name.clone(),
                tail_node: e.tail,
                head_node: e.head,
                ..np::EdgePost::default()
            }
        })
        .collect();

    let mut post = np::PostState {
        live: Vec::new(), // fdp never deletes a node
        graphs,
        nodes,
        edges,
        // GD_rankdir's low bits stay 0 (no LAYOUT_USES_RANKDIR): flip is
        // false and rankdir 0 — the rankdir-INERT engine (PROBE P13)
        rankdir: 0,
        state_gvsplines: g.layout.state_gvsplines,
        concentrate: ctx.concentrate,
        et: st.edge_type,
        has_labels: st.has_labels,
        edge_labels_done: false,
        // late_bool(gp, force, true) (postproc.c:568) — the `forcelabels`
        // attr's read, the twopi twin's spelling
        force: {
            if g.attr_def(&[], AttrCat::Graph, "forcelabels").is_none() {
                true
            } else {
                crate::common::map_bool(
                    g.attr(&[], AttrCat::Graph, "forcelabels").unwrap_or_default(),
                )
            }
        },
    };
    let mut sink: np::DiagSink = Vec::new();
    // layout.c:1076 — gv_postprocess(g, 0): translate_drawing NEVER runs
    np::gv_postprocess(&mut sink, &mut post, false);
    for (level, text) in sink {
        if text.is_empty() {
            ctx.diagnostics.record_count_only(level);
        } else {
            ctx.diagnostics.record(level, text);
        }
    }

    // ---- the attach ----
    attach(g, st, &post);
    Ok(())
}

/// The clusters in preorder with per-node children indices.
fn preorder_clusters(
    st: &Fdp,
    path: &[usize],
    paths: &mut Vec<Vec<usize>>,
    children: &mut Vec<Vec<usize>>,
) {
    let kids: Vec<Vec<usize>> = st
        .clust_list
        .get(path)
        .cloned()
        .unwrap_or_default();
    let mut mine = Vec::new();
    for k in &kids {
        mine.push(paths.len() + 1);
        paths.push(k.clone());
    }
    children.push(mine);
    for k in &kids {
        preorder_clusters(st, k, paths, children);
    }
}

/// The emit-surface attach (the twopi pattern).
fn attach(g: &mut Graph, st: &Fdp, post: &crate::layout::neato::postproc::PostState) {
    let n_nodes = post.nodes.len();
    let n_edges = post.edges.len();
    g.layout.pos = vec![None; n_nodes];
    g.layout.node_geom = vec![None; n_nodes];
    g.layout.polygon = vec![None; n_nodes];
    g.layout.node_xlabel_pos = vec![None; n_nodes];
    g.layout.record_rects = vec![None; n_nodes];
    g.layout.edge_label_pos = vec![None; n_edges];
    g.layout.head_label_pos = vec![None; n_edges];
    g.layout.tail_label_pos = vec![None; n_edges];
    g.layout.edge_label_set = vec![false; n_edges];
    g.layout.head_label_set = vec![false; n_edges];
    g.layout.tail_label_set = vec![false; n_edges];
    g.layout.edge_xlabel_pos = vec![None; n_edges];
    if g.layout.splines.len() < n_edges {
        g.layout.splines.resize(n_edges, None);
    }
    g.layout.bb = post.graphs[0].bb;
    g.layout.has_labels = post.has_labels;
    // the root label record (output.c:239-247)
    if let Some(l) = &post.graphs[0].label {
        g.layout.root_label_pos = Some(l.pos);
        g.layout.root_label_dimen = Some(l.dimen);
    }
    // GD_clust(root)'s rows: preorder paths + the geometry
    let mut paths: Vec<Vec<usize>> = Vec::new();
    preorder_paths(st, &[], &mut paths);
    g.layout.cluster_paths = paths;
    g.layout.clusters = post
        .graphs
        .iter()
        .skip(1)
        .map(|gr| crate::cgraph::model::ClusterGeom {
            bb: gr.bb,
            label_pos: gr.label.as_ref().filter(|l| !l.text.is_empty()).map(|l| l.pos),
            label_dimen: gr.label.as_ref().map(|l| l.dimen),
        })
        .collect();
    // the label rows are the POST-pass state (addXLabels placed the unset
    // records after the routing)
    // the spline rows stay what the ROUTER attached (allowTranslation = 0
    // never translates them)
    for i in 0..n_edges {
        g.layout.edge_label_pos[i] = post.edges[i].label.as_ref().map(|l| l.pos);
        g.layout.head_label_pos[i] = post.edges[i].head_label.as_ref().map(|l| l.pos);
        g.layout.tail_label_pos[i] = post.edges[i].tail_label.as_ref().map(|l| l.pos);
        g.layout.edge_label_set[i] = post.edges[i].label.as_ref().map(|l| l.set).unwrap_or(false);
        g.layout.head_label_set[i] = post.edges[i].head_label.as_ref().map(|l| l.set).unwrap_or(false);
        g.layout.tail_label_set[i] = post.edges[i].tail_label.as_ref().map(|l| l.set).unwrap_or(false);
        g.layout.edge_xlabel_pos[i] = post.edges[i]
            .xlabel
            .as_ref()
            .filter(|l| l.set)
            .map(|l| l.pos);
    }
    for id in 0..n_nodes {
        // the record nodes' `rects` attach rows (output.c:213-224 — the
        // leaf boxes of the record field tree)
        if let Some(f) = &st.record[id] {
            let mut leaves: Vec<((f64, f64), (f64, f64))> = Vec::new();
            fn collect(f: &crate::common::shape::Field, out: &mut Vec<((f64, f64), (f64, f64))>) {
                if f.n_flds == 0 {
                    out.push(f.b);
                }
                for i in 0..f.n_flds {
                    collect(&f.fld[i], out);
                }
            }
            collect(f, &mut leaves);
            g.layout.record_rects[id] = Some(leaves);
        }
        let coord = post.nodes[id].coord;
        g.layout.pos[id] = Some(coord);
        g.layout.node_xlabel_pos[id] = post.nodes[id]
            .xlabel
            .as_ref()
            .filter(|l| l.set)
            .map(|l| l.pos);
        let (lw, rw, ht) = (st.lw[id], st.rw[id], st.ht[id]);
        g.layout.node_geom[id] = Some(crate::cgraph::model::NodeGeom {
            bb: ((coord.0 - lw, coord.1 - ht / 2.0), (coord.0 + rw, coord.1 + ht / 2.0)),
            ht,
            lw,
            rw,
        });
        // the polygon rows (the synthetic cluster nodes' rewritten
        // vertices among them)
        if let Some(poly) = &st.poly[id] {
            g.layout.polygon[id] = Some(crate::cgraph::model::PolyEmit {
                vertices: poly.vertices.clone(),
                sides: poly.sides,
                width: st.width[id],
                height: st.height[id],
            });
        }
    }
}

/// The pre-layout emit surface, published when `fdpLayout` fails (the
/// two-non-comparable-clusters error aborts the level).  C's `attach_attrs`
/// reads `ND_coord` — a field `neato_set_aspect` never copied `ND_pos` into,
/// so it is still zero — and the `common_init_node` sizes; `rec_attach_bb`
/// reads the never-set `GD_bb` of the root and every cluster.  The emitted
/// graph therefore carries `pos="0,0"`, the init `height`/`width`, and
/// `bb="0,0,0,0"` everywhere; a labeled graph still attaches its record's
/// `lp`/`lwidth`/`lheight` (output.c:240-248 gates on the TEXT, not on
/// placement), at the zero position.
pub(crate) fn publish_failed_layout(g: &mut Graph, st: &Fdp) {
    let n_nodes = st.pos.len();
    g.layout.pos = vec![Some((0.0, 0.0)); n_nodes];
    g.layout.node_geom = (0..n_nodes)
        .map(|id| {
            let (lw, rw, ht) = (st.lw[id], st.rw[id], st.ht[id]);
            Some(crate::cgraph::model::NodeGeom {
                bb: ((-lw, -ht / 2.0), (rw, ht / 2.0)),
                ht,
                lw,
                rw,
            })
        })
        .collect();
    g.layout.polygon = (0..n_nodes)
        .map(|id| {
            st.poly
                .get(id)
                .and_then(|p| p.as_ref())
                .map(|poly| crate::cgraph::model::PolyEmit {
                    vertices: poly.vertices.clone(),
                    sides: poly.sides,
                    width: st.width[id],
                    height: st.height[id],
                })
        })
        .collect();
    g.layout.record_rects = (0..n_nodes)
        .map(|id| {
            st.record.get(id).and_then(|f| f.as_ref()).map(|f| {
                fn collect(
                    f: &crate::common::shape::Field,
                    out: &mut Vec<((f64, f64), (f64, f64))>,
                ) {
                    if f.n_flds == 0 {
                        out.push(f.b);
                    }
                    for i in 0..f.n_flds {
                        collect(&f.fld[i], out);
                    }
                }
                let mut leaves: Vec<((f64, f64), (f64, f64))> = Vec::new();
                collect(f, &mut leaves);
                leaves
            })
        })
        .collect();
    g.layout.bb = ((0.0, 0.0), (0.0, 0.0));
    // output.c:240 — the label rows ride the RECORD, not the placement
    if let Some(l) = &st.root_label {
        g.layout.root_label_pos = Some((0.0, 0.0));
        g.layout.root_label_dimen = Some(l.dimen);
    }
    let mut paths: Vec<Vec<usize>> = Vec::new();
    preorder_paths(st, &[], &mut paths);
    g.layout.clusters = paths
        .iter()
        .map(|p| {
            let label = st.clust_label.get(p).and_then(|(l, _)| l.as_ref());
            crate::cgraph::model::ClusterGeom {
                bb: ((0.0, 0.0), (0.0, 0.0)),
                label_pos: label.map(|_| (0.0, 0.0)),
                label_dimen: label.map(|l| l.dimen),
            }
        })
        .collect();
    g.layout.cluster_paths = paths;
}

/// The cluster paths in preorder (the attach's row order).
fn preorder_paths(st: &Fdp, path: &[usize], paths: &mut Vec<Vec<usize>>) {
    for k in st.clust_list.get(path).into_iter().flatten() {
        paths.push(k.clone());
        preorder_paths(st, k, paths);
    }
}

/// The unused-import keepers (the file's shape rides the twopi twin).
#[allow(unused, reason = "C parity: kept from C's transcription")]
fn _keepers(g: &Graph) -> Option<AttrCat> {
    let _ = g.attr(&[], AttrCat::Graph, "label");
    let _ = GraphRef::Root;
    None
}
