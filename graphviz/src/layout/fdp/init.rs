//! fdpinit.c — the init boilerplate: `initialPositions` (:34-65, the
//! `pos`/`pin` parse), `init_edge` (:69-75, the `weight`/`len` reads),
//! `init_node` (:77-81), `fdp_init_node_edge` (:83-111) with its
//! LOAD-BEARING order (processClusterEdges BEFORE the node count, the
//! `K`-defaulted edge len AFTER fdp_initParams) and the raw-fprintf
//! pos warning (PROBE P8).

use super::{has_pos, Fdp, ProcessStreams, P_PIN, P_SET};
use crate::cgraph::model::{AttrCat, Graph, NodeId};
use crate::layout::{LayoutCtx, LayoutFailure};

/// `initialPositions` (fdpinit.c:34-65).
fn initial_positions(g: &Graph, st: &mut Fdp) {
    // :43-45 — the `pos` NODE attr is FIND-ONLY: never declared, the
    // whole pass is a no-op.
    if g.attr_def(&[], AttrCat::Node, "pos").is_none() {
        return;
    }
    // :46 — `pin` likewise
    let pin_declared = g.attr_def(&[], AttrCat::Node, "pin").is_some();
    // :47 — per node in nlist order
    for &n in st.nlist.iter() {
        let p = g.node_attr(n, "pos").unwrap_or("").to_string();
        if p.is_empty() {
            continue;
        }
        // :52 — sscanf("%lf,%lf%c", pvec, pvec+1, &c) >= 2
        if let Some((x, y, c)) = sscanf_lf_lf_c(&p) {
            // :53-56 — PSinputscale > 0 divides exactly NDIM = 2 slots
            let (mut px, mut py) = (x, y);
            if st.psinputscale > 0.0 {
                px /= st.psinputscale;
                py /= st.psinputscale;
            }
            st.pos[n][0] = px;
            st.pos[n][1] = py;
            // :57 — ND_pinned = P_SET
            st.pinned[n] = P_SET;
            // :58-59 — '!' or the pin attr mapbool-true upgrades to P_PIN
            let pin_true =
                pin_declared && crate::common::map_bool(g.node_attr(n, "pin").unwrap_or(""));
            if c == Some('!') || pin_true {
                st.pinned[n] = P_PIN;
            }
        } else {
            // :61-62 — the RAW fprintf (always-on; PROBE P8) — the
            // "Warning: " prefix rides the warn_stderr channel
            crate::common::warn_stderr(&format!(
                "node {}, position {}, expected two floats\n",
                g.node(n).name, p
            ));
        }
    }
    let _ = has_pos(P_SET);
}

/// C `sscanf(p, "%lf,%lf%c", &x, &y, &c)`: the two doubles with the
/// literal comma matched against the byte right after the first
/// conversion (RULEBOOK §6 item 32a — no whitespace skip at the
/// literal), then one raw char (no skip).
pub(crate) fn sscanf_lf_lf_c(p: &str) -> Option<(f64, f64, Option<char>)> {
    let (x, used1) = crate::common::strconv::c_strtod(p)?;
    let r = strip_comma(&p[used1..])?;
    let (y, used2) = crate::common::strconv::c_strtod(r)?;
    Some((x, y, r[used2..].chars().next()))
}

/// C `sscanf(p, "%lf,%lf,%lf,%lf%c", &a, &b, &c, &d, &cc)` — chkPos's
/// box grammar (layout.c:318-319).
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

/// `%lf`'s leading whitespace skip + the literal `,` match.
fn strip_comma(r: &str) -> Option<&str> {
    let t = r.trim_start();
    t.strip_prefix(',')
}

/// `init_edge` (fdpinit.c:69-75): `ED_factor`/`ED_dist` + the
/// `common_init_edge` label records (utils.c:509-543, the landed
/// shared transcription).
fn init_edge(g: &Graph, ei: usize, st: &mut Fdp, diag: &mut crate::layout::Diagnostics) {
    // :71 — ED_factor = late_double(E_weight, 1.0, 0.0)
    st.edge_factor[ei] = late_double_edge(g, ei, "weight", 1.0, 0.0);
    // :72 — ED_dist = late_double(E_len, fdp_parms->K, 0.0)
    st.edge_dist[ei] = late_double_edge(g, ei, "len", st.k_spring, 0.0);
    // common_init_edge(e) — the four label records + the GD_has_labels
    // bits (the port's rows; GD_has_labels folds into st.has_labels)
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

/// `late_double(e, sym, dflt, min)` (utils.c:56-70), the EDGE form —
/// fdp-local because the landed `edge_factor` bakes neato's min.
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

/// `fdp_init_node_edge` (fdpinit.c:83-111).
pub(crate) fn fdp_init_node_edge(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    st: &mut Fdp,
    _streams: &mut ProcessStreams,
) -> Result<(), LayoutFailure> {
    // :89 — aginit(g, AGNODE, ...): the record zeroing.  The port's side
    // tables ARE the record; they are built below from the current node
    // set (the C aginit covers exactly the nodes alive at this point —
    // processClusterEdges' synthetics got their records at clustNode).
    // :90 — processClusterEdges(g) — the MODEL MUTATION (the original
    // cluster-edge endpoints deleted, `__%d:%s` stand-ins installed).
    super::clustmap::process_cluster_edges(g, st, ctx)?;

    // :92-96 — the node count is taken AFTER the possible additions;
    // the per-node rows are NodeId-indexed over the (append-only) table
    let table_len = g.iter_nodes().map(|(id, _)| id).max().unwrap_or(0) + 1;
    // :96 — `GD_neato_nlist(g) = gv_calloc(nn + 1, sizeof(node_t *))`:
    // the 8-bytes-per-node request the shadow tracks (a large one at
    // nn >= 125 consolidates before this graph's derives)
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
    // IS_CLUST_NODE lives on the node records — the table rebuild carries
    // the marks processClusterEdges set (the C's records survive aginit)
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

    // :98-102 — per node in creation order: init_node, nlist[i] = n,
    // ND_id(n) = i++
    let ids: Vec<NodeId> = g.iter_nodes().map(|(id, _)| id).collect();
    let mut rows: Vec<(NodeId, NodeRow)> = Vec::new();
    // the 0x70-class shadow of common_init_node's own stream: the label
    // text strdup (kept when the processed length lands in the class)
    // and the estimate-measure churn (the non-hardcoded-font fallback —
    // textspan_lut.c:776's path; the first call's font-metrics row
    // stays cached).  The effective font = the node's fontname attr,
    // else the graph's, else Times.
    let graph_font = g.attr(&[], AttrCat::Graph, "fontname").unwrap_or("Times").to_string();
    let mut first_node = true;
    // the empty-label arm: an empty label runs no make_label sizing at
    // all, and a graph whose nodes largely carry `label=""` consolidates
    // the PCE holes before its derives (see cshadow::empty_label_
    // consolidate — the reference's derived-node address orders)
    let empty_label_nodes = ids
        .iter()
        .filter(|id| g.node_attr(**id, "label").unwrap_or("").is_empty())
        .count();
    crate::layout::fdp::cshadow::empty_label_consolidate(empty_label_nodes);
    for id in ids {
        let raw_label = g.node_attr(id, "label").unwrap_or("");
        let fontname = {
            let f = g.node_attr(id, "fontname").unwrap_or("");
            if f.is_empty() { graph_font.clone() } else { f.to_string() }
        };
        // the sizing runs only for a NON-EMPTY label attribute (an empty
        // label = no make_label sizing at all — oldarrows' `label=""`)
        let font_estimate = !raw_label.is_empty()
            && !crate::common::textspan::font_family_is_known(&fontname);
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

    // ED rows sized after the processClusterEdges deletions
    let ne = g.subgraph(&[]).edges.len();
    st.edge_dist = vec![0.0; ne];
    st.edge_factor = vec![0.0; ne];
    st.edge_compound = vec![false; ne];
    st.edge_label = vec![None; ne];
    st.edge_xlabel = vec![None; ne];
    st.edge_head_label = vec![None; ne];
    st.edge_tail_label = vec![None; ne];
    st.edge_label_ontop = vec![false; ne];

    // :104 — E_len = agattr_text(g, AGEDGE, "len", NULL) FIND-ONLY (the
    // late_double_edge read gates on the declaration itself)
    // :105-109 — per node per OUT-edge in agfstout order: init_edge, then
    // that edge's `chkPort` warnings (utils.c:556/:564).  Both run at graph
    // init in C and print at raise time (agerror.c:86-125), so the label
    // errors and the port warnings interleave per edge on stderr; the node
    // loop's pending records are flushed first.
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
    // HAS_CLUST_EDGE (utils.c:1057-1062) — the record processClusterEdges
    // attached
    st.has_clust_edge = if st.cl_edge_count > 0 { Some(st.cl_edge_count) } else { None };

    // :110 — initialPositions
    initial_positions(g, st);
    Ok(())
}

/// `init_node` (fdpinit.c:77-81): common_init_node + the ND_pos calloc +
/// gv_nodesize (GD_flip = 0 — the plugin's flags 0; the landed
/// common_init_node's lw/rw/ht rows ARE that product).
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
    // the synthetic stand-ins carry shape=box (clustNode's setAttr); the
    // mark rides the table so setClustNodes can find its vertices
    let is_clust_node = st.clust_node.get(id).copied().unwrap_or(false);
    let common =
        crate::layout::support::nodeinit::common_init_node(g, id, &mut ctx.diagnostics, None);
    // the AdjustNode shape row (built from the CommonInit products)
    let sname = g.node(id).attrs.get("shape").unwrap_or("").to_string();
    let shape = {
        use crate::layout::neato::poly::NodeShape;
        let samplepoints = g
            .attr_def(&[], AttrCat::Node, "samplepoints")
            .and_then(|_| g.node_attr(id, "samplepoints"))
            .and_then(|raw| crate::common::strconv::c_strtol(raw));
        if (sname == "record" || sname == "Mrecord") && common.record.is_some() {
            NodeShape::Record { b: common.record.as_ref().unwrap().b }
        } else if let Some(p) = &common.poly {
            if p.sides >= 3 {
                NodeShape::Polygon {
                    // C reads poly->vertices[0..sides] — ring 0 (poly.c:153)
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
