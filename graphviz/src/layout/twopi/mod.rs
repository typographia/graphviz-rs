//! The twopi layout engine (M2 W4) — `lib/twopigen` behind the P25
pub(crate) mod circle;
pub(crate) mod init;
mod pack;
#[cfg(not(target_arch = "wasm32"))]
pub mod schedule;
pub(crate) mod splines;
use crate::cgraph::model::{AttrCat, Boxf, Graph, NodeId, Spline};
use crate::common::shape::text;
use crate::layout::neato::adjust::{self, AdjustAttrs, AdjustNode};
use crate::layout::neato::postproc::{self as neato_post, EdgePost, NodePost, PostState};
use crate::layout::support::ccomps::{self, MarkStore};
use crate::layout::{LayoutCtx, LayoutFailure};
use circle::{Comp, Radial};
use init::Tables;
pub(crate) struct TwopiPrep {
    pub root_label: crate::layout::neato::postproc::RootGraphLabel,
    pub empty: bool,
    pub concentrate: bool,
    pub edge_type: u16,
    pub rows: init::Tables,
    pub diag: crate::layout::Diagnostics,
    pub diag_sink: Vec<(crate::layout::DiagLevel, String)>,
    pub rad: Vec<Radial>,
    pub comps: Vec<ccomps::Component>,
    pub comp_nodes: Vec<Vec<NodeId>>,
    pub ctr: Option<NodeId>,
    pub set_root: bool,
    pub set_local_root: bool,
    pub rootattr_declared: bool,
    pub splines: Option<SplineOut>,
}
pub(crate) fn twopi_prepare(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
) -> Result<TwopiPrep, LayoutFailure> {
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
        return Ok(TwopiPrep {
            root_label,
            empty: true,
            concentrate: ctx.concentrate,
            edge_type: 0,
            rows: init::Tables {
                nodes: Vec::new(),
                edges: Vec::new(),
                has_labels: 0,
            },
            diag: crate::layout::Diagnostics::default(),
            diag_sink: Vec::new(),
            rad: Vec::new(),
            comps: Vec::new(),
            comp_nodes: Vec::new(),
            ctr: None,
            set_root: false,
            set_local_root: false,
            rootattr_declared: false,
            splines: None,
        });
    }
    let edge_type =
        crate::layout::neato::state::set_edge_type(g, crate::common::spline::EDGETYPE_LINE);
    g.layout.ndim = 2;
    let mut diag = std::mem::take(&mut ctx.diagnostics);
    let (rows, port_warnings) = init::twopi_init_node_edge(g, &mut diag)?;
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
    let rad: Vec<Radial> = (0..node_len).map_collect(|_| Radial::default());
    let mut marks = MarkStore::new();
    let comps = ccomps::ccomps(g, &[], None, &mut marks);
    Ok(TwopiPrep {
        root_label,
        empty: false,
        concentrate: ctx.concentrate,
        edge_type,
        rows,
        diag,
        diag_sink: Vec::new(),
        rad,
        comps,
        comp_nodes: Vec::new(),
        ctr,
        set_root,
        set_local_root,
        rootattr_declared,
        splines: None,
    })
}
pub(crate) fn twopi_layout_phase(g: &mut Graph, prep: &mut TwopiPrep) -> Result<(), LayoutFailure> {
    if prep.empty {
        return Ok(());
    }
    let ncc = prep.comps.len();
    let node_len = g.iter_nodes().count();
    for cc in &prep.comps {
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
        let lctr: Option<NodeId> = match prep.ctr {
            Some(c) if ncc == 1 || comp.idx_opt(c).is_some() => Some(c),
            _ => {
                if !prep.rootattr_declared {
                    None
                } else {
                    find_root_node(g, &comp)
                }
            }
        };
        let lctr_pos = lctr.map(|c| comp.idx(c));
        let c = circle::circle_layout(g, &comp, &mut prep.rad, lctr_pos, &mut prep.diag_sink)?;
        let c_id = c.map(|cp| comp.nodes[cp]);
        if prep.set_root && prep.ctr.is_none() {
            prep.ctr = c_id;
        }
        let mark = if ncc == 1 {
            prep.set_local_root && lctr.is_none()
        } else {
            prep.set_local_root && (lctr.is_none() || lctr == prep.ctr)
        };
        if mark {
            let Some(cn) = c_id else {
                for d in prep.diag.iter() {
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
                        "twopi: cannot mark a root in a single-node component because circleLayout returned NULL ({} agxset(c, rootattr, \"1\") on NULL; reference would crash)\n",
                        anchor
                    )),
                    anchor,
                });
            };
            let _ = g.set_node_attr(cn, "root", "1");
        }
        adjust_component(g, &prep.rows, &comp, &mut prep.rad, &mut prep.diag)?;
        prep.comp_nodes.push(members);
    }
    for (level, text) in prep.diag_sink.drain(..) {
        if text.is_empty() {
            prep.diag.record_count_only(level);
        } else {
            prep.diag.record(level, text);
        }
    }
    if ncc > 1 {
        pack_components(g, &prep.rows, &prep.comp_nodes, &prep.comps, &mut prep.rad)?;
    }
    let splines = splines::spline_edges(
        g,
        &mut prep.rows,
        &mut prep.rad,
        prep.edge_type,
        &mut prep.diag_sink,
    )?;
    let mut cc_ixs: Vec<usize> = prep.comps.iter().map_collect(|c| c.path[0]);
    crate::common::sort::sort(&mut cc_ixs);
    for i in cc_ixs.into_iter().rev() {
        g.subgraphs.remove(i);
    }
    if prep.set_root {
        let Some(c) = prep.ctr else {
            for d in prep.diag.iter() {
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
                    "twopi: root node could not be resolved and the layout center is NULL (twopiinit.c:151 + id.c:145; reference would crash)\n",
                ),
                anchor: "twopiinit.c:151 + id.c:145",
            });
        };
        let name = g.node(c).name.clone();
        g.set_attr(&[], AttrCat::Graph, "root", &name);
    }
    prep.splines = Some(splines);
    Ok(())
}
pub(crate) fn twopi_postprocess_phase(
    g: &mut Graph,
    prep: &mut TwopiPrep,
) -> Result<PostState, LayoutFailure> {
    if prep.empty {
        return Ok(PostState::default());
    }
    let splines = prep
        .splines
        .take()
        .expect("twopi layout ran before postproc");
    let mut st = build_post_state(g, &prep.rows, &splines, prep.edge_type, prep.concentrate)?;
    st.graphs[0].label = prep.root_label.label.clone();
    st.graphs[0].label_pos = prep.root_label.label_pos;
    st.has_labels |= prep.root_label.has_labels_bit;
    let mut sink: neato_post::DiagSink = Vec::new();
    neato_post::gv_postprocess(&mut sink, &mut st, true);
    for (level, text) in sink {
        if text.is_empty() {
            prep.diag.record_count_only(level);
        } else {
            prep.diag.record(level, text);
        }
    }
    prep.splines = Some(splines);
    Ok(st)
}
pub(crate) fn twopi_publish_phase(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    prep: &mut TwopiPrep,
    post: &PostState,
) {
    if prep.empty {
        return;
    }
    ctx.diagnostics = std::mem::take(&mut prep.diag);
    let splines = prep
        .splines
        .take()
        .expect("twopi layout ran before publish");
    attach_rows(g, post, &prep.rows, &splines);
}
pub fn twopi_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    let mut prep = twopi_prepare(g, ctx)?;
    twopi_layout_phase(g, &mut prep)?;
    let post = twopi_postprocess_phase(g, &mut prep)?;
    twopi_publish_phase(g, ctx, &mut prep, &post);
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
            lw: r.lw,
            rw: r.rw,
            ht: r.ht,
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
        force: neato_post::force_labels(g),
    };
    Ok(st)
}
pub(crate) fn attach_rows(g: &mut Graph, st: &PostState, rows: &Tables, spl: &SplineOut) {
    let n_nodes = rows.nodes.len();
    let n_edges = rows.edges.len();
    neato_post::reset_post_layout_rows(g, n_nodes, n_edges);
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
    }
    neato_post::publish_post_edge_labels(g, st);
}
use crate::common::iter::IteratorExt as _;
pub(crate) use crate::layout::neato::postproc::root_graph_label;
