//! The osage layout engine (M2 W3) — `lib/osage` behind the P25
mod route;
use crate::cgraph::model::{AttrCat, Boxf, Graph, NodeId, Pt};
use crate::common::postproc::{BOTTOM_IX, TOP_IX};
use crate::common::shape::{self, text};
use crate::common::spline::EDGETYPE_LINE;
use crate::layout::dot::state::c_round;
use crate::layout::neato::postproc::{
    self as neato_post, EdgePost, GraphPost, LabelPost, NodePost, PostState,
};
use crate::layout::support::pack::{self, PackInfo, PackMode};
use crate::layout::{DiagLevel, LayoutCtx, LayoutFailure};
const DFLT_SZ: f64 = 18.0;
const DFLT_MARGIN: i32 = 4;
pub(crate) struct GraphRow {
    #[allow(dead_code, reason = "the arena is preorder; the attach emits paths")]
    path: Vec<usize>,
    children: Vec<usize>,
    bb: Boxf,
    label: Option<LabelPost>,
    label_pos: u8,
    border: [(f64, f64); 4],
    edge_type: u16,
    ratio_kind: i32,
    ratio: Option<f64>,
    size: Option<Pt>,
}
pub(crate) struct NodeRow {
    label: Option<text::TextLabel>,
    xlabel: Option<text::TextLabel>,
    width_in: f64,
    height_in: f64,
    lw: f64,
    rw: f64,
    ht: f64,
    coord: Pt,
    pos: Pt,
    owner: Option<usize>,
    shape_field: Option<shape::Field>,
    poly: Option<shape::PolyInfo>,
    shape_name: String,
    lim: i32,
}
pub(crate) struct EdgeRow {
    tail: NodeId,
    head: NodeId,
    label: Option<text::TextLabel>,
    xlabel: Option<text::TextLabel>,
    head_label: Option<text::TextLabel>,
    tail_label: Option<text::TextLabel>,
    #[allow(
        dead_code,
        reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs"
    )]
    label_ontop: bool,
    tail_port: shape::Port,
    head_port: shape::Port,
    spl: Option<crate::cgraph::model::Spline>,
    path: Option<Vec<Pt>>,
    count: i32,
    to_virt: Option<usize>,
}
pub fn osage_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    let mut st = Osage::new(g);
    let mut init_sink: neato_post::DiagSink = Vec::new();
    let mut root_label_state = PostState {
        graphs: vec![GraphPost::default()],
        ..PostState::default()
    };
    neato_post::do_graph_label(g, &mut root_label_state, &mut init_sink);
    let (ratio_kind, ratio) = set_ratio(g);
    st.graphs[0].ratio_kind = ratio_kind;
    st.graphs[0].ratio = ratio;
    st.graphs[0].size = get_doubles_2ptf(g, "size");
    for (level, text) in init_sink.drain(..) {
        if text.is_empty() {
            ctx.diagnostics.record_count_only(level);
        } else {
            ctx.diagnostics.record(level, text);
        }
    }
    st.graphs[0].label = root_label_state.graphs[0].label.take();
    st.graphs[0].label_pos = root_label_state.graphs[0].label_pos;
    st.has_labels |= root_label_state.has_labels;
    cluster_init_graph(g, &mut st, ctx)?;
    mk_clusters(g, &mut st, ctx)?;
    layout(g, &mut st, 0, 0, ctx)?;
    reposition(&mut st, 0, 0);
    if st.graphs[0].ratio_kind != 0 {
        for id in 0..st.node.len() {
            st.node[id].pos = (st.node[id].coord.0 / 72.0, st.node[id].coord.1 / 72.0);
        }
        route::spline_edges0(g, &mut st, ctx)?;
    } else {
        let et = st.graphs[0].edge_type;
        if et != crate::common::spline::EDGETYPE_NONE {
            route::spline_edges1(g, &mut st, et, ctx)?;
        }
    }
    let state_gvsplines = st.state_gvsplines;
    let mut sink: neato_post::DiagSink = Vec::new();
    let mut post = build_post_state(g, &st, state_gvsplines);
    neato_post::gv_postprocess(&mut sink, &mut post, true);
    for (level, text) in sink {
        if text.is_empty() {
            ctx.diagnostics.record_count_only(level);
        } else {
            ctx.diagnostics.record(level, text);
        }
    }
    attach_rows(g, &st, &post)?;
    Ok(())
}
fn set_ratio(g: &Graph) -> (i32, Option<f64>) {
    const R_FILL: i32 = 1;
    const R_EXPAND: i32 = 2;
    const R_VALUE: i32 = 3;
    const R_AUTO: i32 = 4;
    const R_COMPRESS: i32 = 5;
    let Some(p) = g.attr(&[], AttrCat::Graph, "ratio") else {
        return (0, None);
    };
    if p == "auto" {
        return (R_AUTO, None);
    }
    if p == "compress" {
        return (R_COMPRESS, None);
    }
    if p == "expand" {
        return (R_EXPAND, None);
    }
    if p == "fill" {
        return (R_FILL, None);
    }
    match crate::common::strconv::c_strtod(p) {
        Some((ratio, _)) if ratio > 0.0 => (R_VALUE, Some(ratio)),
        _ => (0, None),
    }
}
fn get_doubles_2ptf(g: &Graph, name: &str) -> Option<Pt> {
    let p = g.attr(&[], AttrCat::Graph, name)?;
    let points = |v: f64| c_round(v * shape::POINTS_PER_INCH) as f64;
    if let Some(v) = crate::layout::neato::state::sscanf_doubles(p, 2) {
        if v[0] > 0.0 && v[1] > 0.0 {
            return Some((points(v[0]), points(v[1])));
        }
    }
    match crate::common::strconv::c_strtod(p) {
        Some((xf, _)) if xf > 0.0 => Some((points(xf), points(xf))),
        _ => None,
    }
}
fn cluster_init_graph(
    g: &mut Graph,
    st: &mut Osage,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let et = crate::layout::neato::state::set_edge_type(g, EDGETYPE_LINE);
    st.graphs[0].edge_type = et;
    g.layout.ndim = 2;
    let n_nodes = g.iter_nodes().count();
    for id in 0..n_nodes {
        let row = common_init_node(g, st, id, ctx)?;
        st.node.push(NodeRow {
            label: row.label,
            xlabel: row.xlabel,
            width_in: row.width_in,
            height_in: row.height_in,
            lw: row.width_in * 72.0 / 2.0,
            rw: row.width_in * 72.0 / 2.0,
            ht: row.height_in * 72.0,
            coord: (0.0, 0.0),
            pos: (0.0, 0.0),
            owner: None,
            shape_field: row.shape_field,
            poly: row.poly,
            shape_name: row.shape_name,
            lim: 0,
        });
    }
    shape::warn_unrecognized_ports(g);
    let mut walk: Vec<usize> = (0..g.edges.len()).collect();
    walk.sort_unstable_by_key(|&i| (g.edges[i].head, i));
    let mut rows: Vec<Option<EdgeRow>> = (0..g.edges.len()).map(|_| None).collect();
    for &i in &walk {
        rows[i] = Some(common_init_edge(g, st, i, ctx)?);
    }
    st.edge
        .extend(rows.into_iter().map(|r| r.expect("every edge initialized")));
    Ok(())
}
struct InitNode {
    label: Option<text::TextLabel>,
    xlabel: Option<text::TextLabel>,
    width_in: f64,
    height_in: f64,
    shape_field: Option<shape::Field>,
    poly: Option<shape::PolyInfo>,
    shape_name: String,
}
fn common_init_node(
    g: &Graph,
    st: &mut Osage,
    id: NodeId,
    ctx: &mut LayoutCtx,
) -> Result<InitNode, LayoutFailure> {
    let font = text::node_font(g, id);
    let raw_label = g.node_attr(id, "label").unwrap_or("").to_string();
    let shape_name = text::late_nnstring_node(g, id, "shape", "ellipse");
    let shape_name = shape::effective_shape_name(g, id, &shape_name);
    let mut html_diag = shape::html::HtmlDiag::new(true);
    let mut label = make_node_label(g, id, &font, &raw_label, &shape_name, &mut html_diag);
    if html_diag.error {
        ctx.diagnostics.record_count_only(DiagLevel::Err);
    }
    let mut xlabel = None;
    if g.attr_def(&[], AttrCat::Node, "xlabel").is_some()
        && !g.node_attr(id, "xlabel").unwrap_or("").is_empty()
    {
        st.has_labels |= crate::cgraph::model::has_labels::NODE_XLABEL;
        let raw_x = g.node_attr(id, "xlabel").unwrap_or("").to_string();
        xlabel = Some(text::make_node_xlabel(
            g,
            id,
            &font,
            &raw_x,
            Some(&label.text),
            &mut html_diag,
        ));
    }
    let width = text::late_double_node(
        g,
        id,
        "width",
        shape::DEFAULT_NODE_WIDTH,
        shape::MIN_NODE_WIDTH,
    );
    let height = text::late_double_node(
        g,
        id,
        "height",
        shape::DEFAULT_NODE_HEIGHT,
        shape::MIN_NODE_HEIGHT,
    );
    let (fw, fh, shape_field, poly) = match shape::bind_shape(&shape_name) {
        None => {
            let (w, h, root_field, bad) = shape::init_record(g, id, &label, &label.text);
            if bad {
                ctx.diagnostics
                    .record(DiagLevel::Err, format!("bad label format {}\n", label.text));
            }
            (w, h, Some(root_field), None)
        }
        Some(shape::ShapeBind::GeometryOnly("point", _t, _d)) => {
            let info = shape::point_init(g, id);
            (info.final_width, info.final_height, None, Some(info))
        }
        Some(shape::ShapeBind::GeometryOnly(_name, template, desc)) => {
            let (info, space) =
                shape::poly_init_desc(g, id, &template, desc, &label, width, height);
            label.space = space;
            (info.final_width, info.final_height, None, Some(info))
        }
        Some(shape::ShapeBind::Matched(_bound, template)) => {
            let (info, space) = shape::poly_init(g, id, &template, &label, width, height);
            label.space = space;
            (info.final_width, info.final_height, None, Some(info))
        }
        Some(shape::ShapeBind::Unknown) => {
            let template = shape::bind_box_template();
            let (info, space) = shape::poly_init(g, id, &template, &label, width, height);
            label.space = space;
            (info.final_width, info.final_height, None, Some(info))
        }
        Some(shape::ShapeBind::Epsf) => {
            let init = crate::common::epsf::init(g, id);
            for w in &init.warnings {
                ctx.diagnostics.record(DiagLevel::Warn, w.clone());
            }
            let (w, h) = init.size.unwrap_or((width, height));
            (w, h, None, None)
        }
    };
    Ok(InitNode {
        label: Some(label),
        xlabel,
        width_in: fw,
        height_in: fh,
        shape_field,
        poly,
        shape_name: shape_name.to_string(),
    })
}
fn make_node_label(
    g: &Graph,
    id: NodeId,
    font: &text::FontInfo,
    raw: &str,
    shape_name: &str,
    diag: &mut shape::html::HtmlDiag,
) -> text::TextLabel {
    let is_html = g.node(id).attrs.is_html("label") && !raw.is_empty();
    let is_record = shape_name == "record" || shape_name == "Mrecord";
    let mut label = text::TextLabel {
        fontsize: font.size,
        fontname: font.name.clone(),
        fontcolor: font.color.clone(),
        ..text::TextLabel::default()
    };
    if is_html {
        let parse_rv = shape::html::parse(raw, shape::html::charset_to_str(g), diag);
        match parse_rv {
            Some(mut parsed) => {
                let env = shape::html::Env {
                    size: font.size,
                    name: font.name.clone(),
                    color: font.color.clone(),
                    subst: shape::html::SubstCtx::node(&g.name, &g.node(id).name),
                    graph: g,
                };
                let dimen = match &mut parsed {
                    shape::html::Label::Txt(t) => {
                        shape::html::size_html_txt(t, &env);
                        shape::html::finish_txt_box(t)
                    }
                    shape::html::Label::Tbl(t) => {
                        shape::html::size_html_tbl(t, &env);
                        shape::html::finish_tbl_box(
                            t,
                            shape::html::get_pen_color(
                                g.node_attr(id, "pencolor"),
                                g.node_attr(id, "color"),
                            ),
                        )
                    }
                    shape::html::Label::Img(img) => shape::html::size_image_cell(img, &env),
                };
                label.html = true;
                label.html_label = Some(parsed);
                label.dimen = dimen;
                label.text = raw.to_string();
                if matches!(label.html_label, Some(shape::html::Label::Tbl(_))) {
                    label.text = "<TABLE>".to_string();
                }
                if diag.raised() {
                    diag.prev(&format!("in label of node {}\n", g.node(id).name));
                }
            }
            None => {
                label.html = false;
                label.text = raw.to_string();
                diag.prev(&format!("in label of node {}\n", g.node(id).name));
            }
        }
    } else if is_record {
        label.text = raw.to_string();
    } else {
        label = text::make_plain_label(g, id, font, raw, true, None);
    }
    label
}
fn common_init_edge(
    g: &Graph,
    st: &mut Osage,
    i: usize,
    ctx: &mut LayoutCtx,
) -> Result<EdgeRow, LayoutFailure> {
    let e = &g.edges[i];
    let (tail, head) = (e.tail, e.head);
    let mut fi: Option<text::FontInfo> = None;
    let mut lfi: Option<text::FontInfo> = None;
    let init_font_edge_attr = || text::FontInfo {
        size: edge_late_double(g, i, "fontsize", text::DEFAULT_FONTSIZE, text::MIN_FONTSIZE),
        name: edge_late_nnstring(g, i, "fontname", "Times-Roman"),
        color: edge_late_nnstring(g, i, "fontcolor", "black"),
    };
    let init_font_label_edge_attr = |fi: &Option<text::FontInfo>| {
        let base = match fi {
            Some(f) => f.clone(),
            None => init_font_edge_attr(),
        };
        text::FontInfo {
            size: edge_late_double(g, i, "labelfontsize", base.size, text::MIN_FONTSIZE),
            name: match g.edges[i].attrs.get("labelfontname") {
                Some(raw) if !raw.is_empty() => raw.to_string(),
                _ => base.name,
            },
            color: match g.edges[i].attrs.get("labelfontcolor") {
                Some(raw) if !raw.is_empty() => raw.to_string(),
                _ => base.color,
            },
        }
    };
    let mut label = None;
    if g.attr_def(&[], AttrCat::Edge, "label").is_some()
        && !e.attrs.get("label").unwrap_or("").is_empty()
    {
        let font = init_font_edge_attr();
        let mut html_diag = shape::html::HtmlDiag::new(false);
        let l = text::make_edge_label(
            g,
            e,
            &font,
            e.attrs.get("label").unwrap_or(""),
            None,
            &mut html_diag,
        );
        if html_diag.error {
            ctx.diagnostics.record_count_only(DiagLevel::Err);
        }
        st.has_labels |= crate::cgraph::model::has_labels::EDGE_LABEL;
        label = Some(l);
        fi = Some(font);
    }
    let label_ontop = if label.is_some() {
        crate::common::map_bool(g.edges[i].attrs.get("labelfloat").unwrap_or("false"))
    } else {
        false
    };
    let mut xlabel = None;
    if g.attr_def(&[], AttrCat::Edge, "xlabel").is_some()
        && !e.attrs.get("xlabel").unwrap_or("").is_empty()
    {
        let font = fi.get_or_insert_with(init_font_edge_attr);
        st.has_labels |= crate::cgraph::model::has_labels::EDGE_XLABEL;
        let raw_x = e.attrs.get("xlabel").unwrap_or("");
        let mut html_diag = shape::html::HtmlDiag::new(false);
        let l = text::make_edge_label_named(
            g,
            e,
            font,
            raw_x,
            label.as_ref().map(|l| l.text.as_str()),
            "xlabel",
            &mut html_diag,
        );
        if html_diag.error {
            ctx.diagnostics.record_count_only(DiagLevel::Err);
        }
        xlabel = Some(l);
    }
    let mut head_label = None;
    if g.attr_def(&[], AttrCat::Edge, "headlabel").is_some()
        && !e.attrs.get("headlabel").unwrap_or("").is_empty()
    {
        lfi = Some(init_font_label_edge_attr(&fi));
        st.has_labels |= crate::cgraph::model::has_labels::HEAD_LABEL;
        let raw_h = e.attrs.get("headlabel").unwrap_or("");
        let mut html_diag = shape::html::HtmlDiag::new(false);
        let l = text::make_edge_label_named(
            g,
            e,
            lfi.as_ref().unwrap(),
            raw_h,
            label.as_ref().map(|l| l.text.as_str()),
            "headlabel",
            &mut html_diag,
        );
        if html_diag.error {
            ctx.diagnostics.record_count_only(DiagLevel::Err);
        }
        head_label = Some(l);
    }
    let mut tail_label = None;
    if g.attr_def(&[], AttrCat::Edge, "taillabel").is_some()
        && !e.attrs.get("taillabel").unwrap_or("").is_empty()
    {
        let lfi = lfi.get_or_insert_with(|| init_font_label_edge_attr(&fi));
        st.has_labels |= crate::cgraph::model::has_labels::TAIL_LABEL;
        let raw_t = e.attrs.get("taillabel").unwrap_or("");
        let mut html_diag = shape::html::HtmlDiag::new(false);
        let l = text::make_edge_label_named(
            g,
            e,
            lfi,
            raw_t,
            label.as_ref().map(|l| l.text.as_str()),
            "taillabel",
            &mut html_diag,
        );
        if html_diag.error {
            ctx.diagnostics.record_count_only(DiagLevel::Err);
        }
        tail_label = Some(l);
    }
    let chk = |attr: &str, endpoint: NodeId| -> shape::Port {
        let s: &str = e.attrs.get(attr).unwrap_or("");
        let row = &st.node[endpoint];
        let mut port = shape::resolve_node_port(
            g,
            endpoint,
            s,
            0,
            false,
            row.lw,
            row.rw,
            row.ht,
            row.shape_field.as_ref(),
            row.label.as_ref(),
        );
        port.name = Some(shape::chk_port(s).2.to_string());
        let clip_attr = if attr == "tailport" {
            "tailclip"
        } else {
            "headclip"
        };
        if g.attr_def(&[], AttrCat::Edge, clip_attr).is_some() {
            let raw = e.attrs.get(clip_attr).unwrap_or("");
            if !raw.is_empty() && !crate::common::map_bool(raw) {
                port.clip = false;
            }
        }
        port
    };
    let tail_port = chk("tailport", tail);
    let head_port = chk("headport", head);
    Ok(EdgeRow {
        tail,
        head,
        label,
        xlabel,
        head_label,
        tail_label,
        label_ontop,
        tail_port,
        head_port,
        spl: None,
        path: None,
        count: 0,
        to_virt: None,
    })
}
fn edge_late_double(g: &Graph, i: usize, name: &str, dflt: f64, min: f64) -> f64 {
    if g.attr_def(&[], AttrCat::Edge, name).is_none() {
        return dflt;
    }
    match g.edges[i].attrs.get(name) {
        Some(raw) if !raw.is_empty() => match crate::common::strconv::c_strtod(raw) {
            Some((v, _)) if v < min => min,
            Some((v, _)) => v,
            None => dflt,
        },
        _ => dflt,
    }
}
fn edge_late_nnstring(g: &Graph, i: usize, name: &str, dflt: &str) -> String {
    if g.attr_def(&[], AttrCat::Edge, name).is_none() {
        return dflt.to_string();
    }
    match g.edges[i].attrs.get(name) {
        Some(raw) if !raw.is_empty() => raw.to_string(),
        _ => dflt.to_string(),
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
fn mk_clusters(g: &mut Graph, st: &mut Osage, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    let mut root_children = Vec::new();
    rec_clusters(g, st, &[], &mut root_children, ctx)?;
    st.graphs[0].children = root_children;
    Ok(())
}
fn rec_clusters(
    g: &mut Graph,
    st: &mut Osage,
    path: &[usize],
    mine: &mut Vec<usize>,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let n_subs = g.subgraph(path).subgraphs.len();
    for i in 0..n_subs {
        let mut child = path.to_vec();
        child.push(i);
        if is_a_cluster(g, &child) {
            let gi = st.graphs.len();
            st.graphs.push(GraphRow {
                path: child.clone(),
                children: Vec::new(),
                bb: ((0.0, 0.0), (0.0, 0.0)),
                label: None,
                label_pos: 0,
                border: [(0.0, 0.0); 4],
                edge_type: 0,
                ratio_kind: 0,
                ratio: None,
                size: None,
            });
            mine.push(gi);
            let (label, label_pos, border_bit) = do_graph_label_cluster(g, &child, ctx);
            if label.is_some() {
                st.has_labels |= crate::cgraph::model::has_labels::GRAPH_LABEL;
            }
            let row = &mut st.graphs[gi];
            row.label = label;
            row.label_pos = label_pos;
            if let Some(d) = border_bit {
                let ix = if label_pos & 1 != 0 {
                    TOP_IX
                } else {
                    BOTTOM_IX
                };
                row.border[ix] = d;
            }
            let mut sub = Vec::new();
            rec_clusters(g, st, &child, &mut sub, ctx)?;
            st.graphs[gi].children = sub;
        } else {
            rec_clusters(g, st, &child, mine, ctx)?;
        }
    }
    Ok(())
}
fn do_graph_label_cluster(
    g: &Graph,
    path: &[usize],
    ctx: &mut LayoutCtx,
) -> (Option<LabelPost>, u8, Option<Pt>) {
    let Some(s) = g.attr(path, AttrCat::Graph, "label") else {
        return (None, 0, None);
    };
    if s.is_empty() {
        return (None, 0, None);
    }
    let font = text::graph_font_at(g, path);
    let mut html_diag = shape::html::HtmlDiag::new(true);
    let label = text::make_graph_label_at(g, path, s, &font, &mut html_diag);
    if html_diag.error {
        ctx.diagnostics.record_count_only(DiagLevel::Err);
    }
    let mut pos_flag = 1u8;
    if g.attr(path, AttrCat::Graph, "labelloc")
        .is_some_and(|p| p.as_bytes().first() == Some(&b'b'))
    {
        pos_flag = 0;
    }
    match g
        .attr(path, AttrCat::Graph, "labeljust")
        .unwrap_or("")
        .as_bytes()
        .first()
    {
        Some(b'l') => pos_flag |= 2,
        Some(b'r') => pos_flag |= 4,
        _ => {}
    }
    let mut d = label.dimen;
    d.0 += 4.0 * shape::GAP;
    d.1 += 2.0 * shape::GAP;
    (
        Some(LabelPost {
            text: label.text.clone(),
            pos: (0.0, 0.0),
            dimen: label.dimen,
            set: false,
        }),
        pos_flag,
        Some(d),
    )
}
fn layout(
    g: &mut Graph,
    st: &mut Osage,
    gi: usize,
    depth: usize,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let mut nvs = 0usize;
    let children = st.graphs[gi].children.clone();
    for &subg in &children {
        layout(g, st, subg, depth + 1, ctx)?;
        nvs += agnnodes(g, &st.graphs[subg].path);
    }
    let nv = agnnodes(g, &st.graphs[gi].path);
    let total = nv as i64 - nvs as i64 + st.graphs[gi].children.len() as i64;
    if total == 0 && st.graphs[gi].label.is_none() {
        st.graphs[gi].bb = ((0.0, 0.0), (DFLT_SZ, DFLT_SZ));
        return Ok(());
    }
    let mut pinfo = PackInfo::default();
    {
        let path = &st.graphs[gi].path;
        pinfo.margin = get_pack(g, path, DFLT_MARGIN, DFLT_MARGIN) as u32;
        pinfo.do_splines = false;
        pinfo.fixed = None;
        let raw = g.attr(path, AttrCat::Graph, "packmode");
        pinfo.mode = pack::parse_pack_mode_info(raw, PackMode::Array, &mut pinfo);
    }
    if pinfo.mode < PackMode::Graph {
        pinfo.mode = PackMode::Graph;
    }
    let mut cattr = false;
    let mut vattr = false;
    if pinfo.mode == PackMode::Array && (pinfo.flags & pack::PK_USER_VALS) != 0 {
        cattr = g.attr_def(&[], AttrCat::Graph, "sortv").is_some();
        vattr = g.attr_def(&[], AttrCat::Node, "sortv").is_some();
        if !cattr && !vattr {
            ctx.diagnostics.record(DiagLevel::Warn, format!("Graph {} has array packing with user values but no \"sortv\" attributes are defined.", g.name));
        }
    }
    let mut gs: Vec<Boxf> = Vec::new();
    let mut kids: Vec<Kid> = Vec::new();
    let mut vals: Vec<u32> = Vec::new();
    for &subg in &children {
        gs.push(st.graphs[subg].bb);
        if cattr {
            vals.push(late_int(
                g.attr(&st.graphs[subg].path, AttrCat::Graph, "sortv")
                    .unwrap_or_default(),
            ));
        }
        kids.push(Kid::Graph(subg));
    }
    if nv > nvs {
        for (id, _) in g.iter_local_nodes(&st.graphs[gi].path) {
            if st.node[id].owner.is_some() {
                continue;
            }
            st.node[id].owner = Some(gi);
            gs.push(((0.0, 0.0), (nd_xsize(st, id), nd_ysize(st, id))));
            if vattr {
                vals.push(late_int(g.node_attr(id, "sortv").unwrap_or_default()));
            }
            kids.push(Kid::Node(id));
        }
    }
    pinfo.vals = if vals.is_empty() { None } else { Some(vals) };
    let pts = pack::put_rects(&gs, &pinfo);
    let mut rootbb: Boxf = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    let pts = match pts {
        Some(pts) => pts,
        None => {
            if gs.is_empty() {
                Vec::new()
            } else {
                panic!(
                    "osageinit.c:143-146 dereferences putRects' NULL (pack.c:930-940 returns \
                     NULL for l_aspect): C segfaults here, the port aborts"
                );
            }
        }
    };
    for (i, &bb0) in gs.iter().enumerate() {
        let p = pts[i];
        let mut bb = bb0;
        bb.0.0 += p.0;
        bb.0.1 += p.1;
        bb.1.0 += p.0;
        bb.1.1 += p.1;
        rootbb.0.0 = rootbb.0.0.min(bb.0.0);
        rootbb.0.1 = rootbb.0.1.min(bb.0.1);
        rootbb.1.0 = rootbb.1.0.max(bb.1.0);
        rootbb.1.1 = rootbb.1.1.max(bb.1.1);
        if i < st.graphs[gi].children.len() {
            let Kid::Graph(subg) = kids[i] else {
                unreachable!("the children order mirrors gs")
            };
            st.graphs[subg].bb = bb;
        } else {
            let Kid::Node(n) = kids[i] else {
                unreachable!("the children order mirrors gs")
            };
            st.node[n].coord = ((bb.0.0 + bb.1.0) / 2.0, (bb.0.1 + bb.1.1) / 2.0);
        }
    }
    if let Some(l) = &st.graphs[gi].label {
        let pt = l.dimen;
        if total == 0 {
            rootbb = ((0.0, 0.0), pt);
        }
        let d = pt.0 - (rootbb.1.0 - rootbb.0.0);
        if d > 0.0 {
            let d = d / 2.0;
            rootbb.0.0 -= d;
            rootbb.1.0 += d;
        }
    }
    let margin = if depth > 0 {
        pinfo.margin as f64 / 2.0
    } else {
        0.0
    };
    rootbb.0.0 -= margin;
    rootbb.1.0 += margin;
    rootbb.0.1 -= margin + st.graphs[gi].border[BOTTOM_IX].1;
    rootbb.1.1 += margin + st.graphs[gi].border[TOP_IX].1;
    for (i, kid) in kids.iter().enumerate() {
        if i < st.graphs[gi].children.len() {
            let Kid::Graph(subg) = kid else {
                unreachable!()
            };
            let bb = st.graphs[*subg].bb;
            st.graphs[*subg].bb = (
                (bb.0.0 - rootbb.0.0, bb.0.1 - rootbb.0.1),
                (bb.1.0 - rootbb.0.0, bb.1.1 - rootbb.0.1),
            );
        } else {
            let Kid::Node(n) = kid else { unreachable!() };
            let c = st.node[*n].coord;
            st.node[*n].coord = (c.0 - rootbb.0.0, c.1 - rootbb.0.1);
        }
    }
    st.graphs[gi].bb = (
        (0.0, 0.0),
        (rootbb.1.0 - rootbb.0.0, rootbb.1.1 - rootbb.0.1),
    );
    Ok(())
}
#[derive(Clone, Copy)]
enum Kid {
    Graph(usize),
    Node(NodeId),
}
fn agnnodes(g: &Graph, path: &[usize]) -> usize {
    g.iter_local_nodes(path).count()
}
pub(crate) fn out_edge_walk(st: &Osage) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); st.node.len()];
    for i in 0..st.edge.len() {
        out[st.edge[i].tail].push(i);
    }
    for list in &mut out {
        list.sort_unstable_by_key(|&i| (st.edge[i].head, i));
    }
    out
}
pub(crate) fn nd_xsize(st: &Osage, n: NodeId) -> f64 {
    st.node[n].lw + st.node[n].rw
}
pub(crate) fn nd_ysize(st: &Osage, n: NodeId) -> f64 {
    st.node[n].ht
}
fn late_int(raw: &str) -> u32 {
    if raw.is_empty() {
        return 0;
    }
    match crate::common::strconv::c_strtol(raw) {
        Some(v) if v <= i32::MAX as i64 => v.max(0) as u32,
        _ => 0,
    }
}
fn get_pack(g: &Graph, path: &[usize], not_def: i32, dflt: i32) -> i32 {
    let mut v = not_def;
    if let Some(p) = g.attr(path, AttrCat::Graph, "pack") {
        let matched_nonneg = match sscanf_int(p) {
            Some(i) if i >= 0 => {
                v = i;
                true
            }
            _ => false,
        };
        if !matched_nonneg
            && (p.as_bytes().first() == Some(&b't') || p.as_bytes().first() == Some(&b'T'))
        {
            v = dflt;
        }
    }
    v
}
fn sscanf_int(p: &str) -> Option<i32> {
    crate::common::strconv::c_strtol(p).map(|v| v as i32)
}
fn reposition(st: &mut Osage, gi: usize, depth: usize) {
    let bb = st.graphs[gi].bb;
    if depth != 0 {
        for id in 0..st.node.len() {
            if st.node[id].owner != Some(gi) {
                continue;
            }
            st.node[id].coord.0 += bb.0.0;
            st.node[id].coord.1 += bb.0.1;
        }
    }
    let children = st.graphs[gi].children.clone();
    for &subg in &children {
        if depth != 0 {
            let sbb = st.graphs[subg].bb;
            st.graphs[subg].bb = (
                (sbb.0.0 + bb.0.0, sbb.0.1 + bb.0.1),
                (sbb.1.0 + bb.0.0, sbb.1.1 + bb.0.1),
            );
        }
        reposition(st, subg, depth + 1);
    }
}
fn build_post_state(g: &Graph, st: &Osage, state_gvsplines: bool) -> PostState {
    let n_nodes = g.iter_nodes().count();
    PostState {
        live: Vec::new(),
        graphs: st
            .graphs
            .iter()
            .map(|row| GraphPost {
                children: row.children.clone(),
                bb: row.bb,
                label: row.label.clone(),
                label_pos: row.label_pos,
                border: row.border,
            })
            .collect(),
        nodes: (0..n_nodes)
            .map(|id| NodePost {
                coord: st.node[id].coord,
                xlabel: st.node[id].xlabel.as_ref().map(|l| LabelPost {
                    text: l.text.clone(),
                    pos: l.pos,
                    dimen: l.dimen,
                    set: l.set,
                }),
                width_in: st.node[id].width_in,
                height_in: st.node[id].height_in,
            })
            .collect(),
        edges: st
            .edge
            .iter()
            .map(|row| EdgePost {
                spl: row.spl.as_ref().map(|s| s.list.clone()),
                label: row.label.as_ref().map(|l| LabelPost {
                    text: l.text.clone(),
                    pos: l.pos,
                    dimen: l.dimen,
                    set: l.set,
                }),
                xlabel: row.xlabel.as_ref().map(|l| LabelPost {
                    text: l.text.clone(),
                    pos: l.pos,
                    dimen: l.dimen,
                    set: l.set,
                }),
                head_label: row.head_label.as_ref().map(|l| LabelPost {
                    text: l.text.clone(),
                    pos: l.pos,
                    dimen: l.dimen,
                    set: l.set,
                }),
                tail_label: row.tail_label.as_ref().map(|l| LabelPost {
                    text: l.text.clone(),
                    pos: l.pos,
                    dimen: l.dimen,
                    set: l.set,
                }),
                tail_name: g.node(row.tail).name.clone(),
                head_name: g.node(row.head).name.clone(),
                tail_node: row.tail,
                head_node: row.head,
                ignored: false,
            })
            .collect(),
        rankdir: 0,
        state_gvsplines,
        concentrate: st.concentrate,
        et: st.graphs[0].edge_type,
        has_labels: st.has_labels,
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
    }
}
fn attach_rows(g: &mut Graph, st: &Osage, post: &PostState) -> Result<(), LayoutFailure> {
    use crate::cgraph::model::{ClusterGeom, NodeGeom, PolyEmit, Spline};
    let n_nodes = st.node.len();
    let n_edges = st.edge.len();
    g.layout.pos = vec![None; n_nodes];
    g.layout.node_geom = vec![None; n_nodes];
    g.layout.polygon = vec![None; n_nodes];
    g.layout.record_rects = vec![None; n_nodes];
    g.layout.node_xlabel_pos = vec![None; n_nodes];
    g.layout.splines = vec![None; n_edges];
    g.layout.edge_label_pos = vec![None; n_edges];
    g.layout.head_label_pos = vec![None; n_edges];
    g.layout.tail_label_pos = vec![None; n_edges];
    g.layout.edge_label_set = vec![false; n_edges];
    g.layout.head_label_set = vec![false; n_edges];
    g.layout.tail_label_set = vec![false; n_edges];
    g.layout.edge_xlabel_pos = vec![None; n_edges];
    g.layout.bb = post.graphs[0].bb;
    g.layout.has_labels = post.has_labels;
    g.layout.cluster_paths = st.graphs[1..].iter().map(|r| r.path.clone()).collect();
    g.layout.clusters = st.graphs[1..]
        .iter()
        .zip(post.graphs[1..].iter())
        .map(|(_row, posted)| ClusterGeom {
            bb: posted.bb,
            label_pos: posted.label.as_ref().map(|l| l.pos),
            label_dimen: posted.label.as_ref().map(|l| l.dimen),
        })
        .collect();
    if st.graphs[0]
        .label
        .as_ref()
        .is_some_and(|l| !l.text.is_empty())
    {
        g.layout.root_label_pos = post.graphs[0].label.as_ref().map(|l| l.pos);
        g.layout.root_label_dimen = post.graphs[0].label.as_ref().map(|l| l.dimen);
    }
    let vertices_declared = g.attr_def(&[], AttrCat::Node, "vertices").is_some();
    for id in 0..n_nodes {
        g.layout.pos[id] = Some(post.nodes[id].coord);
        g.layout.node_xlabel_pos[id] = post.nodes[id]
            .xlabel
            .as_ref()
            .filter(|l| l.set)
            .map(|l| l.pos);
        let (lw, rw, ht) = (st.node[id].lw, st.node[id].rw, st.node[id].ht);
        let placed = post.nodes[id].coord;
        g.layout.node_geom[id] = Some(NodeGeom {
            bb: (
                (placed.0 - lw, placed.1 - ht / 2.0),
                (placed.0 + rw, placed.1 + ht / 2.0),
            ),
            ht,
            lw,
            rw,
        });
        if let Some(root) = &st.node[id].shape_field {
            let mut leaves: Vec<Boxf> = Vec::new();
            fn collect(f: &shape::Field, out: &mut Vec<Boxf>) {
                if f.n_flds == 0 {
                    out.push(f.b);
                }
                for i in 0..f.n_flds {
                    collect(&f.fld[i], out);
                }
            }
            collect(root, &mut leaves);
            g.layout.record_rects[id] = Some(leaves);
        }
        if vertices_declared && st.node[id].shape_field.is_none() {
            match shape::bind_shape(&st.node[id].shape_name) {
                Some(shape::ShapeBind::Matched(_b, template)) => {
                    let label = st.node[id].label.clone().unwrap_or_default();
                    let width = text::late_double_node(
                        g,
                        id,
                        "width",
                        shape::DEFAULT_NODE_WIDTH,
                        shape::MIN_NODE_WIDTH,
                    );
                    let height = text::late_double_node(
                        g,
                        id,
                        "height",
                        shape::DEFAULT_NODE_HEIGHT,
                        shape::MIN_NODE_HEIGHT,
                    );
                    let (info, _space) = shape::poly_init(g, id, &template, &label, width, height);
                    g.layout.polygon[id] = Some(PolyEmit {
                        vertices: info.vertices.clone(),
                        sides: info.sides,
                        width: st.node[id].width_in,
                        height: st.node[id].height_in,
                    });
                }
                Some(shape::ShapeBind::GeometryOnly("star", template, desc))
                | Some(shape::ShapeBind::GeometryOnly("cylinder", template, desc)) => {
                    let label = st.node[id].label.clone().unwrap_or_default();
                    let width = text::late_double_node(
                        g,
                        id,
                        "width",
                        shape::DEFAULT_NODE_WIDTH,
                        shape::MIN_NODE_WIDTH,
                    );
                    let height = text::late_double_node(
                        g,
                        id,
                        "height",
                        shape::DEFAULT_NODE_HEIGHT,
                        shape::MIN_NODE_HEIGHT,
                    );
                    let (info, _space) =
                        shape::poly_init_desc(g, id, &template, desc, &label, width, height);
                    g.layout.polygon[id] = Some(PolyEmit {
                        vertices: info.vertices.clone(),
                        sides: info.sides,
                        width: st.node[id].width_in,
                        height: st.node[id].height_in,
                    });
                }
                Some(shape::ShapeBind::GeometryOnly("point", _, _)) => {}
                Some(shape::ShapeBind::Unknown) => {
                    let label = st.node[id].label.clone().unwrap_or_default();
                    let width = text::late_double_node(
                        g,
                        id,
                        "width",
                        shape::DEFAULT_NODE_WIDTH,
                        shape::MIN_NODE_WIDTH,
                    );
                    let height = text::late_double_node(
                        g,
                        id,
                        "height",
                        shape::DEFAULT_NODE_HEIGHT,
                        shape::MIN_NODE_HEIGHT,
                    );
                    let template = shape::bind_box_template();
                    let (info, _space) = shape::poly_init(g, id, &template, &label, width, height);
                    g.layout.polygon[id] = Some(PolyEmit {
                        vertices: info.vertices.clone(),
                        sides: info.sides,
                        width: st.node[id].width_in,
                        height: st.node[id].height_in,
                    });
                }
                Some(shape::ShapeBind::Epsf) => {}
                Some(shape::ShapeBind::GeometryOnly(_, _, _)) => {}
                None => {}
            }
        }
    }
    for e in 0..n_edges {
        if let Some(spl) = &post.edges[e].spl {
            g.layout.splines[e] = Some(Spline {
                list: spl.clone(),
                bb: ((0.0, 0.0), (0.0, 0.0)),
            });
        }
        g.layout.edge_label_pos[e] = post.edges[e].label.as_ref().map(|l| l.pos);
        g.layout.head_label_pos[e] = post.edges[e].head_label.as_ref().map(|l| l.pos);
        g.layout.tail_label_pos[e] = post.edges[e].tail_label.as_ref().map(|l| l.pos);
        g.layout.edge_label_set[e] = post.edges[e].label.as_ref().is_some_and(|l| l.set);
        g.layout.head_label_set[e] = post.edges[e].head_label.as_ref().is_some_and(|l| l.set);
        g.layout.tail_label_set[e] = post.edges[e].tail_label.as_ref().is_some_and(|l| l.set);
        g.layout.edge_xlabel_pos[e] = post.edges[e]
            .xlabel
            .as_ref()
            .filter(|l| l.set)
            .map(|l| l.pos);
    }
    Ok(())
}
pub(crate) struct Osage {
    pub(crate) graphs: Vec<GraphRow>,
    pub(crate) node: Vec<NodeRow>,
    pub(crate) edge: Vec<EdgeRow>,
    pub(crate) has_labels: u8,
    pub(crate) nodesep: f64,
    pub(crate) margin: crate::layout::neato::adjust::Expand,
    pub(crate) state_gvsplines: bool,
    pub(crate) concentrate: bool,
}
impl Osage {
    fn new(g: &Graph) -> Self {
        let nodesep = {
            let declared = g.attr_def(&[], AttrCat::Graph, "nodesep").is_some();
            let v = match g.attr(&[], AttrCat::Graph, "nodesep") {
                _ if !declared => 0.25,
                Some(raw) if !raw.is_empty() => match crate::common::strconv::c_strtod(raw) {
                    Some((v, _)) if v < 0.02 => 0.02,
                    Some((v, _)) => v,
                    None => 0.25,
                },
                _ => 0.25,
            };
            c_round(v * shape::POINTS_PER_INCH) as f64
        };
        Osage {
            graphs: vec![GraphRow {
                path: Vec::new(),
                children: Vec::new(),
                bb: ((0.0, 0.0), (0.0, 0.0)),
                label: None,
                label_pos: 0,
                border: [(0.0, 0.0); 4],
                edge_type: EDGETYPE_LINE,
                ratio_kind: 0,
                ratio: None,
                size: None,
            }],
            node: Vec::new(),
            edge: Vec::new(),
            has_labels: 0,
            nodesep,
            margin: crate::layout::neato::adjust::Expand::default(),
            state_gvsplines: false,
            concentrate: crate::common::map_bool(
                g.attr(&[], AttrCat::Graph, "concentrate")
                    .unwrap_or_default(),
            ),
        }
    }
}
