//! The twopi layout engine (M2 W4) — `lib/twopigen` behind the P25
pub(crate) mod circle;
pub(crate) mod init;
mod pack;
pub(crate) mod splines;
use crate::cgraph::model::{AttrCat, Boxf, Graph, NodeId, Spline};
use crate::common::shape::text;
use crate::layout::neato::adjust::{self, AdjustAttrs, AdjustNode};
use crate::layout::neato::postproc::{self as neato_post, EdgePost, NodePost, PostState};
use crate::layout::support::ccomps::{self, MarkStore};
use crate::layout::{LayoutCtx, LayoutFailure};
use circle::{Comp, Radial};
use init::Tables;
pub fn twopi_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    ctx.concentrate =
        crate::common::map_bool(g.attr(&[], AttrCat::Graph, "concentrate").unwrap_or(""));
    let (root_label, mut label_sink) = root_graph_label(g);
    for (level, text) in label_sink.drain(..) {
        if text.is_empty() {
            ctx.diagnostics.record_count_only(level);
        } else {
            ctx.diagnostics.record(level, text);
        }
    }
    if g.iter_nodes().next().is_none() {
        g.layout.has_labels |= root_label.has_labels_bit;
        if let Some(l) = &root_label.label {
            g.layout.root_label_pos = Some(l.pos);
            g.layout.root_label_dimen = Some(l.dimen);
        }
        return Ok(());
    }
    let edge_type =
        crate::layout::neato::state::set_edge_type(g, crate::common::spline::EDGETYPE_LINE);
    g.layout.ndim = 2;
    let mut diag = std::mem::take(&mut ctx.diagnostics);
    let (mut rows, port_warnings) = init::twopi_init_node_edge(g, &mut diag)?;
    for text in port_warnings {
        crate::common::warn_stderr(&format!("{text}\n"));
    }
    let s = g.attr(&[], AttrCat::Graph, "root").map(str::to_string);
    let mut ctr: Option<NodeId> = None;
    let mut set_root = false;
    if let Some(s) = &s {
        if !s.is_empty() {
            ctr = g.lookup_node(&[], s);
            if ctr.is_none() {
                diag.record(
                    crate::layout::DiagLevel::Warn,
                    format!("specified root node \"{s}\" was not found."),
                );
                diag.record_prev("Using default calculation for root node\n");
                set_root = true;
            }
        } else {
            set_root = true;
        }
    }
    let rootattr_declared = g.attr_def(&[], AttrCat::Node, "root").is_some();
    let set_local_root = rootattr_declared;
    let node_len = g.iter_nodes().count();
    let mut rad: Vec<Radial> = (0..node_len).map_collect(|_| Radial::default());
    let mut marks = MarkStore::new();
    let mut diag_sink: Vec<(crate::layout::DiagLevel, String)> = Vec::new();
    let comps = ccomps::ccomps(g, &[], None, &mut marks);
    let ncc = comps.len();
    let mut comp_nodes: Vec<Vec<NodeId>> = Vec::with_capacity(ncc);
    if ncc > 1 {}
    for cc in &comps {
        let mut members = cc.members.clone();
        crate::common::sort::sort(&mut members);
        if ncc > 1 {
            ccomps::node_induce(g, &cc.path.clone(), &members, None);
        }
        let member_set: crate::common::fxhash::FxHashSet<NodeId> =
            members.iter().copied().collect();
        let induced: Vec<(usize, NodeId, NodeId)> = if ncc > 1 {
            let mut by_tail: Vec<Vec<(usize, NodeId)>> = vec![Vec::new(); node_len];
            for (i, e) in g.edges.iter().enumerate() {
                by_tail[e.tail].push((i, e.head));
            }
            let mut list = Vec::new();
            for &n in &members {
                for &(i, head) in &by_tail[n] {
                    if member_set.contains(&head) {
                        list.push((i, n, head));
                    }
                }
            }
            list
        } else {
            g.edges
                .iter()
                .enumerate()
                .map_collect(|(i, e)| (i, e.tail, e.head))
        };
        let comp = Comp::new(&members, &induced);
        let lctr: Option<NodeId> = match ctr {
            Some(c) if ncc == 1 || comp.idx_opt(c).is_some() => Some(c),
            _ => {
                if !rootattr_declared {
                    None
                } else {
                    find_root_node(g, &comp)
                }
            }
        };
        let lctr_pos = lctr.map(|c| comp.idx(c));
        let c = circle::circle_layout(g, &comp, &mut rad, lctr_pos, &mut diag_sink)?;
        let c_id = c.map(|cp| comp.nodes[cp]);
        if set_root && ctr.is_none() {
            ctr = c_id;
        }
        let mark = if ncc == 1 {
            set_local_root && lctr.is_none()
        } else {
            set_local_root && (lctr.is_none() || lctr == ctr)
        };
        if mark {
            let Some(cn) = c_id else {
                for d in diag.iter() {
                    if d.text.is_empty() {
                        continue;
                    }
                    if d.level == crate::layout::DiagLevel::Err {
                        crate::common::err_stderr(&d.text);
                    } else {
                        crate::common::warn_stderr(&d.text);
                    }
                }
                let anchor = if ncc == 1 {
                    "twopiinit.c:112"
                } else {
                    "twopiinit.c:134"
                };
                return Err(LayoutFailure::Aborted {
                    message: std::borrow::Cow::Owned(format!(
                        "twopi: cannot mark a root in a single-node component because circleLayout returned NULL ({} agxset(c, rootattr, \"1\") on NULL; reference would crash)
",
                        anchor
                    )),
                    anchor,
                });
            };
            let _ = g.set_node_attr(cn, "root", "1");
        }
        adjust_component(g, &rows, &comp, &mut rad, &mut diag)?;
        comp_nodes.push(members);
    }
    for (level, text) in diag_sink.drain(..) {
        if text.is_empty() {
            diag.record_count_only(level);
        } else {
            diag.record(level, text);
        }
    }
    if ncc > 1 {
        pack_components(g, &rows, &comp_nodes, &comps, &mut rad)?;
    }
    let splines = splines::spline_edges(g, &mut rows, &mut rad, edge_type, &mut diag_sink)?;
    let mut cc_ixs: Vec<usize> = comps.iter().map_collect(|c| c.path[0]);
    crate::common::sort::sort(&mut cc_ixs);
    for i in cc_ixs.into_iter().rev() {
        g.subgraphs.remove(i);
    }
    if set_root {
        let Some(c) = ctr else {
            for d in diag.iter() {
                if d.text.is_empty() {
                    continue;
                }
                if d.level == crate::layout::DiagLevel::Err {
                    crate::common::err_stderr(&d.text);
                } else {
                    crate::common::warn_stderr(&d.text);
                }
            }
            return Err(LayoutFailure::Aborted {
                message: std::borrow::Cow::Borrowed(
                    "twopi: root node could not be resolved and the layout center is NULL (twopiinit.c:151 + id.c:145; reference would crash)
",
                ),
                anchor: "twopiinit.c:151 + id.c:145",
            });
        };
        let name = g.node(c).name.clone();
        g.set_attr(&[], AttrCat::Graph, "root", &name);
    }
    let mut st = build_post_state(g, &rows, &splines, edge_type, ctx.concentrate)?;
    st.graphs[0].label = root_label.label;
    st.graphs[0].label_pos = root_label.label_pos;
    st.has_labels |= root_label.has_labels_bit;
    let mut sink: neato_post::DiagSink = Vec::new();
    neato_post::gv_postprocess(&mut sink, &mut st, true);
    for (level, text) in sink {
        if text.is_empty() {
            diag.record_count_only(level);
        } else {
            diag.record(level, text);
        }
    }
    ctx.diagnostics = diag;
    attach_rows(g, &st, &rows, &splines);
    Ok(())
}
pub(crate) fn per_tail_edge_walk(g: &Graph) -> Vec<usize> {
    let mut by_tail: Vec<Vec<usize>> = vec![Vec::new(); g.iter_nodes().count()];
    for (i, e) in g.edges.iter().enumerate() {
        by_tail[e.tail].push(i);
    }
    for list in by_tail.iter_mut() {
        crate::common::sort::sort_by_key(&mut *list, &mut |&i| (g.edges[i].head, i));
    }
    by_tail.into_iter().flatten_collect()
}
fn find_root_node(g: &Graph, comp: &Comp) -> Option<NodeId> {
    for &n in comp.nodes.iter() {
        let v = g.node_attr(n, "root").unwrap_or("");
        if crate::common::map_bool(v) {
            return Some(n);
        }
    }
    None
}
fn adjust_component(
    g: &mut Graph,
    rows: &Tables,
    comp: &Comp,
    rad: &mut [Radial],
    diag: &mut crate::layout::Diagnostics,
) -> Result<(), LayoutFailure> {
    let read = |name: &str| g.attr(&[], AttrCat::Graph, name).map(str::to_string);
    let overlap = read("overlap");
    let mut nodes: Vec<AdjustNode> = Vec::with_capacity(comp.nodes.len());
    let mut positions: Vec<(f64, f64)> = Vec::with_capacity(comp.nodes.len());
    for &n in comp.nodes.iter() {
        let row = &rows.nodes[n];
        nodes.push(AdjustNode {
            pos: rad[n].pos,
            width_in: row.width_in,
            height_in: row.height_in,
            shape: node_shape_of(g, n, row),
            is_cluster: false,
            is_lnode: false,
        });
        positions.push(rad[n].pos);
    }
    let mut first_out_edge = None;
    'outer: for (pos, &n) in comp.nodes.iter().enumerate() {
        for e in 0..comp.adj[pos].len() {
            let (_, root_edge) = comp.adj[pos][e];
            if g.edges[root_edge].tail == n {
                first_out_edge = Some((pos, comp.adj[pos][e].0));
                break 'outer;
            }
        }
    }
    let normalize = read("normalize");
    let scale = read("scale");
    let sep = read("sep");
    let esep = read("esep");
    let voro_margin = read("voro_margin");
    let mut prism_edges: Vec<(usize, usize, f64)> = Vec::new();
    if comp.nodes.len() >= 2 {
        let mut by_tail: Vec<Vec<usize>> = vec![Vec::new(); g.iter_nodes().count()];
        for (i, e) in g.edges.iter().enumerate() {
            if e.tail < by_tail.len() {
                by_tail[e.tail].push(i);
            }
        }
        for list in by_tail.iter_mut() {
            crate::common::sort::sort_by_key(&mut *list, &mut |&i| (g.edges[i].head, i));
        }
        for (row, &n) in comp.nodes.iter().enumerate() {
            for &i in by_tail.get(n).into_iter().flatten() {
                let head = g.edges[i].head;
                if let Some(hr) = comp.idx_opt(head) {
                    prism_edges.push((row, hr, adjust::prism_edge_weight(g, i)));
                }
            }
        }
    }
    let overlap_shrink = adjust::map_bool(
        g.attr(&[], AttrCat::Graph, "overlap_shrink").unwrap_or(""),
        true,
    );
    let attr = AdjustAttrs {
        normalize: normalize.as_deref(),
        scale: scale.as_deref(),
        sep: sep.as_deref(),
        esep: esep.as_deref(),
        voro_margin: voro_margin.as_deref(),
        first_out_edge,
        has_edge: Some(&|a: usize, b: usize| {
            let (na, nb) = (comp.nodes[a], comp.nodes[b]);
            g.find_edge(&[], na, nb, None).is_some()
                || (matches!(g.kind, crate::cgraph::model::GraphKind::Graph)
                    && g.find_edge(&[], nb, na, None).is_some())
        }),
        prism: Some(adjust::PrismInput {
            edges: &prism_edges,
            overlap_shrink,
        }),
    };
    let mut sink: Vec<(crate::layout::DiagLevel, String)> = Vec::new();
    let mut rng = crate::common::rng::GlibcRand::default();
    let am = adjust::get_adjust_mode_scaled(g, overlap.as_deref(), &mut sink);
    let moved =
        adjust::remove_overlap_with_rng(&nodes, &mut positions, &am, &attr, &mut rng, &mut sink)?;
    let _ = moved;
    for (level, text) in sink {
        if text.is_empty() {
            diag.record_count_only(level);
        } else {
            diag.record(level, text);
        }
    }
    for (pos, &n) in comp.nodes.iter().enumerate() {
        rad[n].pos = positions[pos];
    }
    Ok(())
}
pub(crate) fn node_shape_of(
    g: &Graph,
    id: NodeId,
    row: &crate::layout::twopi::init::NodeRow,
) -> crate::layout::neato::poly::NodeShape {
    use crate::layout::neato::poly::NodeShape;
    let samplepoints = g
        .attr_def(&[], AttrCat::Node, "samplepoints")
        .and_then(|_| g.node_attr(id, "samplepoints"))
        .and_then(|raw| crate::common::strconv::c_strtol(raw))
        .map(|v| v as i64);
    match (row.shape_kind, &row.poly, &row.record) {
        (Some(init::ShapeKind::Record), _, Some(f)) => NodeShape::Record { b: f.b },
        (Some(init::ShapeKind::Poly), Some(p), _) if p.sides >= 3 => NodeShape::Polygon {
            vertices: p.vertices[..p.sides].to_vec(),
            regular: p.regular,
            is_box_name: {
                let name = text::late_nnstring_node(g, id, "shape", "ellipse");
                name == "box"
            },
            is_polygon_name: {
                let name = text::late_nnstring_node(g, id, "shape", "ellipse");
                name == "polygon"
            },
            samplepoints,
        },
        _ => NodeShape::Round {
            width_in: row.width_in,
            height_in: row.height_in,
            samplepoints,
            regular: row.poly.as_ref().map(|p| p.regular).unwrap_or(false),
        },
    }
}
fn pack_components(
    g: &mut Graph,
    rows: &Tables,
    comp_nodes: &[Vec<NodeId>],
    comps: &[ccomps::Component],
    rad: &mut [Radial],
) -> Result<(), LayoutFailure> {
    crate::layout::twopi::pack::pack_subgraphs_twopi(g, rows, comp_nodes, comps, rad)?;
    Ok(())
}
#[derive(Debug, Default)]
pub(crate) struct SplineOut {
    pub spl: Vec<Option<Spline>>,
    pub bb: Boxf,
}
pub(crate) fn build_post_state(
    g: &Graph,
    rows: &Tables,
    spl: &SplineOut,
    edge_type_used: u16,
    concentrate: bool,
) -> Result<PostState, LayoutFailure> {
    let n_nodes = rows.nodes.len();
    let n_edges = rows.edges.len();
    let mut nodes: Vec<NodePost> = Vec::with_capacity(n_nodes);
    for (id, _) in g.iter_nodes() {
        let r = &rows.nodes[id];
        nodes.push(NodePost {
            coord: r.coord,
            xlabel: r.xlabel.clone().map(|xl| neato_post::LabelPost {
                text: xl.text,
                pos: (0.0, 0.0),
                dimen: xl.dimen,
                set: false,
            }),
            width_in: r.width_in,
            height_in: r.height_in,
        });
    }
    let edges: Vec<EdgePost> = (0..n_edges).map_collect(|i| {
        let e = &g.edges[i];
        let r = &rows.edges[i];
        let to_lp = |l: &crate::common::shape::text::TextLabel| neato_post::LabelPost {
            text: l.text.clone(),
            pos: l.pos,
            dimen: l.dimen,
            set: l.set,
        };
        EdgePost {
            spl: spl.spl[i].as_ref().map(|s| s.list.clone()),
            label: r.label.as_ref().map(to_lp),
            xlabel: r.xlabel.as_ref().map(to_lp),
            head_label: r.head_label.as_ref().map(to_lp),
            tail_label: r.tail_label.as_ref().map(to_lp),
            tail_name: g.node(e.tail).name.clone(),
            head_name: g.node(e.head).name.clone(),
            tail_node: e.tail,
            head_node: e.head,
            ..EdgePost::default()
        }
    });
    let st = PostState {
        live: Vec::new(),
        graphs: vec![neato_post::GraphPost {
            children: Vec::new(),
            bb: spl.bb,
            label: None,
            label_pos: 0,
            border: [(0.0, 0.0); 4],
        }],
        nodes,
        edges,
        rankdir: 0,
        state_gvsplines: edge_type_used != crate::layout::neato::state::EDGETYPE_NONE,
        concentrate,
        et: edge_type_used,
        has_labels: rows.has_labels | g.layout.has_labels,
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
    Ok(st)
}
pub(crate) fn attach_rows(g: &mut Graph, st: &PostState, rows: &Tables, spl: &SplineOut) {
    let n_nodes = rows.nodes.len();
    let n_edges = rows.edges.len();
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
    g.layout.record_rects.assign_filled(n_nodes, None);
    g.layout.bb = st.graphs[0].bb;
    g.layout.has_labels = st.has_labels;
    if let Some(l) = &st.graphs[0].label {
        g.layout.root_label_pos = Some(l.pos);
        g.layout.root_label_dimen = Some(l.dimen);
    }
    for id in 0..n_nodes {
        let r = &rows.nodes[id];
        g.layout.pos[id] = Some(st.nodes[id].coord);
        g.layout.node_xlabel_pos[id] = st.nodes[id]
            .xlabel
            .as_ref()
            .filter(|l| l.set)
            .map(|l| l.pos);
        let (lw, rw, ht) = (r.lw, r.rw, r.ht);
        let coord = st.nodes[id].coord;
        g.layout.node_geom[id] = Some(crate::cgraph::model::NodeGeom {
            bb: (
                (coord.0 - lw, coord.1 - ht / 2.0),
                (coord.0 + rw, coord.1 + ht / 2.0),
            ),
            ht,
            lw,
            rw,
        });
        if let Some(rects) = &r.record_rects {
            g.layout.record_rects[id] = Some(rects.clone());
        }
        if let Some(verts) = &r.vertices {
            g.layout.polygon[id] = Some(crate::cgraph::model::PolyEmit {
                vertices: verts.clone(),
                sides: r.poly.as_ref().map(|p| p.sides).unwrap_or(0),
                width: r.width_in,
                height: r.height_in,
            });
        }
    }
    for i in 0..n_edges {
        g.layout.splines[i] = st.edges[i].spl.as_ref().map(|list| Spline {
            list: list.clone(),
            bb: spl.bb,
        });
        g.layout.edge_label_pos[i] = st.edges[i].label.as_ref().map(|l| l.pos);
        g.layout.head_label_pos[i] = st.edges[i].head_label.as_ref().map(|l| l.pos);
        g.layout.tail_label_pos[i] = st.edges[i].tail_label.as_ref().map(|l| l.pos);
        g.layout.edge_label_set[i] = st.edges[i].label.as_ref().is_some_and(|l| l.set);
        g.layout.head_label_set[i] = st.edges[i].head_label.as_ref().is_some_and(|l| l.set);
        g.layout.tail_label_set[i] = st.edges[i].tail_label.as_ref().is_some_and(|l| l.set);
        g.layout.edge_xlabel_pos[i] = st.edges[i].xlabel.as_ref().filter(|l| l.set).map(|l| l.pos);
    }
}
pub(crate) fn root_graph_label(g: &Graph) -> (RootLabel, neato_post::DiagSink) {
    let mut st = PostState {
        graphs: vec![neato_post::GraphPost::default()],
        ..PostState::default()
    };
    let mut sink: neato_post::DiagSink = Vec::new();
    neato_post::do_graph_label(g, &mut st, &mut sink);
    (
        RootLabel {
            label: st.graphs[0].label.clone(),
            label_pos: st.graphs[0].label_pos,
            has_labels_bit: st.has_labels,
        },
        sink,
    )
}
pub(crate) struct RootLabel {
    pub(crate) label: Option<neato_post::LabelPost>,
    pub(crate) label_pos: u8,
    pub(crate) has_labels_bit: u8,
}
use crate::common::iter::IteratorExt as _;
