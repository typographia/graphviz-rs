//! fdpinit.c — the init boilerplate: `initialPositions` (:34-65, the
use super::{Fdp, P_PIN, P_SET, ProcessStreams, has_pos};
use crate::cgraph::model::{AttrCat, Graph, NodeId};
use crate::layout::{LayoutCtx, LayoutFailure};
fn initial_positions(g: &Graph, st: &mut Fdp) {
    if g.attr_def(&[], AttrCat::Node, "pos").is_none() {
        return;
    }
    let pin_declared = g.attr_def(&[], AttrCat::Node, "pin").is_some();
    for &n in st.nlist.iter() {
        let p = g.node_attr(n, "pos").unwrap_or("").to_string();
        if p.is_empty() {
            continue;
        }
        if let Some((x, y, c)) = sscanf_lf_lf_c(&p) {
            let (mut px, mut py) = (x, y);
            if st.psinputscale > 0.0 {
                px /= st.psinputscale;
                py /= st.psinputscale;
            }
            st.pos[n][0] = px;
            st.pos[n][1] = py;
            st.pinned[n] = P_SET;
            let pin_true =
                pin_declared && crate::common::map_bool(g.node_attr(n, "pin").unwrap_or(""));
            if c == Some('!') || pin_true {
                st.pinned[n] = P_PIN;
            }
        } else {
            crate::common::warn_stderr(&format!(
                "node {}, position {}, expected two floats\n",
                g.node(n).name,
                p
            ));
        }
    }
    let _ = has_pos(P_SET);
}
pub(crate) fn sscanf_lf_lf_c(p: &str) -> Option<(f64, f64, Option<char>)> {
    let (x, used1) = crate::common::strconv::c_strtod(p)?;
    let r = strip_comma(&p[used1..])?;
    let (y, used2) = crate::common::strconv::c_strtod(r)?;
    Some((x, y, r[used2..].chars().next()))
}
pub(crate) fn sscanf_lf4_c(p: &str) -> Option<(f64, f64, f64, f64, Option<char>)> {
    let (a, u1) = crate::common::strconv::c_strtod(p)?;
    let r = strip_comma(&p[u1..])?;
    let (b, u2) = crate::common::strconv::c_strtod(r)?;
    let r = strip_comma(&r[u2..])?;
    let (c, u3) = crate::common::strconv::c_strtod(r)?;
    let r = strip_comma(&r[u3..])?;
    let (d, u4) = crate::common::strconv::c_strtod(r)?;
    Some((a, b, c, d, r[u4..].chars().next()))
}
fn strip_comma(r: &str) -> Option<&str> {
    let t = r.trim_start();
    t.strip_prefix(',')
}
fn init_edge(g: &Graph, ei: usize, st: &mut Fdp, diag: &mut crate::layout::Diagnostics) {
    st.edge_factor[ei] = late_double_edge(g, ei, "weight", 1.0, 0.0);
    st.edge_dist[ei] = late_double_edge(g, ei, "len", st.k_spring, 0.0);
    let (label, xlabel, head, tail, bits) =
        crate::layout::support::nodeinit::common_init_edge_records(g, ei, diag);
    st.edge_label[ei] = label;
    st.edge_xlabel[ei] = xlabel;
    st.edge_head_label[ei] = head;
    st.edge_tail_label[ei] = tail;
    st.has_labels |= bits;
    st.edge_label_ontop[ei] = {
        let declared = g.attr_def(&[], AttrCat::Edge, "labelfloat").is_some();
        let raw = g.edge_attr(&[], ei, "labelfloat").unwrap_or("false");
        declared && crate::common::map_bool(raw)
    };
}
pub(crate) fn late_double_edge(g: &Graph, ei: usize, name: &str, dflt: f64, min: f64) -> f64 {
    if g.attr_def(&[], AttrCat::Edge, name).is_none() {
        return dflt;
    }
    match g.edge_attr(&[], ei, name) {
        Some(raw) if !raw.is_empty() => match crate::common::strconv::c_strtod(raw) {
            Some((v, _)) if v < min => min,
            Some((v, _)) => v,
            None => dflt,
        },
        _ => dflt,
    }
}
pub(crate) fn fdp_init_node_edge(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    st: &mut Fdp,
    _streams: &mut ProcessStreams,
) -> Result<(), LayoutFailure> {
    super::clustmap::process_cluster_edges(g, st, ctx)?;
    let table_len = g.iter_nodes().map(|(id, _)| id).max().unwrap_or(0) + 1;
    super::cshadow::nlist_alloc(table_len);
    st.nlist = Vec::new();
    st.pos = vec![[0.0; 2]; table_len];
    st.pinned = vec![0; table_len];
    st.width = vec![0.0; table_len];
    st.height = vec![0.0; table_len];
    st.lw = vec![0.0; table_len];
    st.rw = vec![0.0; table_len];
    st.ht = vec![0.0; table_len];
    st.poly = vec![None; table_len];
    st.record = vec![None; table_len];
    st.xlabel = Vec::new();
    let old_marks = std::mem::take(&mut st.clust_node);
    st.clust_node = vec![false; table_len];
    for (i, v) in old_marks.into_iter().take(table_len).enumerate() {
        st.clust_node[i] = v;
    }
    st.parent = vec![None; table_len];
    st.dnode = vec![None; table_len];
    st.dnode_gen = vec![None; table_len];
    st.outline = vec![(0.0, 0.0); table_len];
    st.label = Vec::new();
    st.shape_name = Vec::new();
    st.node_shape = Vec::new();
    let ids: Vec<NodeId> = g.iter_nodes().map_collect(|(id, _)| id);
    let mut rows: Vec<(NodeId, NodeRow)> = Vec::new();
    let graph_font = g
        .attr(&[], AttrCat::Graph, "fontname")
        .unwrap_or("Times")
        .to_string();
    let mut first_node = true;
    let empty_label_nodes = ids
        .iter()
        .filter(|id| g.node_attr(**id, "label").unwrap_or("").is_empty())
        .count();
    crate::layout::fdp::cshadow::empty_label_consolidate(empty_label_nodes);
    for id in ids {
        let raw_label = g.node_attr(id, "label").unwrap_or("");
        let fontname = {
            let f = g.node_attr(id, "fontname").unwrap_or("");
            if f.is_empty() {
                graph_font.clone()
            } else {
                f.to_string()
            }
        };
        let font_estimate =
            !raw_label.is_empty() && !crate::common::textspan::font_family_is_known(&fontname);
        crate::layout::fdp::cshadow::init_node_stream(raw_label.len(), font_estimate, first_node);
        first_node = false;
        rows.push((id, init_node(g, id, ctx, st)));
    }
    for (id, row) in rows {
        st.width[id] = row.width;
        st.height[id] = row.height;
        st.lw[id] = row.lw;
        st.rw[id] = row.rw;
        st.ht[id] = row.ht;
        st.poly[id] = row.poly;
        st.record[id] = row.record;
        st.xlabel.push(row.xlabel);
        st.node_shape.push(row.shape);
        st.outline[id] = row.outline;
        st.clust_node[id] = row.is_clust_node;
        st.label.push(row.label);
        st.shape_name.push(row.shape_name);
        st.nlist.push(id);
    }
    let ne = g.subgraph(&[]).edges.len();
    st.edge_dist = vec![0.0; ne];
    st.edge_factor = vec![0.0; ne];
    st.edge_compound = vec![false; ne];
    st.edge_label = vec![None; ne];
    st.edge_xlabel = vec![None; ne];
    st.edge_head_label = vec![None; ne];
    st.edge_tail_label = vec![None; ne];
    st.edge_label_ontop = vec![false; ne];
    ctx.diagnostics.flush_stderr_keep_level();
    let mut walk = crate::common::shape::PortWalk::new(g);
    for ei in crate::common::shape::out_edge_walk(g) {
        if ei >= ne {
            continue;
        }
        init_edge(g, ei, st, &mut ctx.diagnostics);
        for w in walk.edge(g, ei) {
            crate::common::warn_stderr(&format!("{w}\n"));
        }
    }
    st.has_clust_edge = if st.cl_edge_count > 0 {
        Some(st.cl_edge_count)
    } else {
        None
    };
    initial_positions(g, st);
    Ok(())
}
pub(crate) struct NodeRow {
    pub width: f64,
    pub height: f64,
    pub record: Option<crate::common::shape::Field>,
    pub xlabel: Option<crate::common::shape::text::TextLabel>,
    pub shape: crate::layout::neato::poly::NodeShape,
    pub lw: f64,
    pub rw: f64,
    pub ht: f64,
    pub poly: Option<crate::common::shape::PolyInfo>,
    pub outline: (f64, f64),
    pub is_clust_node: bool,
    pub label: crate::common::shape::text::TextLabel,
    pub shape_name: String,
}
fn init_node(g: &mut Graph, id: NodeId, ctx: &mut LayoutCtx, st: &Fdp) -> NodeRow {
    let is_clust_node = st.clust_node.get(id).copied().unwrap_or(false);
    let common =
        crate::layout::support::nodeinit::common_init_node(g, id, &mut ctx.diagnostics, None);
    let sname = g.node(id).attrs.get("shape").unwrap_or("").to_string();
    let shape = {
        use crate::layout::neato::poly::NodeShape;
        let samplepoints = g
            .attr_def(&[], AttrCat::Node, "samplepoints")
            .and_then(|_| g.node_attr(id, "samplepoints"))
            .and_then(|raw| crate::common::strconv::c_strtol(raw));
        if (sname == "record" || sname == "Mrecord") && common.record.is_some() {
            NodeShape::Record {
                b: common.record.as_ref().unwrap().b,
            }
        } else if let Some(p) = &common.poly {
            if p.sides >= 3 {
                NodeShape::Polygon {
                    vertices: p.vertices[..p.sides].to_vec(),
                    regular: p.regular,
                    is_box_name: sname == "box",
                    is_polygon_name: sname == "polygon",
                    samplepoints,
                }
            } else {
                NodeShape::Round {
                    width_in: common.poly_w,
                    height_in: common.poly_h,
                    samplepoints,
                    regular: p.regular,
                }
            }
        } else {
            NodeShape::Round {
                width_in: common.poly_w,
                height_in: common.poly_h,
                samplepoints,
                regular: false,
            }
        }
    };
    NodeRow {
        width: common.poly_w,
        height: common.poly_h,
        lw: common.lw,
        rw: common.rw,
        ht: common.ht,
        poly: common.poly,
        record: common.record,
        xlabel: common.xlabel,
        shape,
        outline: common.outline,
        is_clust_node,
        label: common.label,
        shape_name: g.node(id).attrs.get("shape").unwrap_or("").to_string(),
    }
}
use crate::common::iter::IteratorExt as _;
