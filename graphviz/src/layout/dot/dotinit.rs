//! `dotinit.c` — the dot engine's init and phase sequencer, 1:1 with the C
use crate::cgraph::model::{AttrCat, Graph, NodeId};
use crate::common::shape::{self, text};
use crate::layout::dot::rank;
use crate::layout::dot::state::{
    self, CL_CROSS, DOT_ROOT, DotState, EDGETYPE_COMPOUND, EDGETYPE_CURVED, EDGETYPE_LINE,
    EDGETYPE_NONE, EDGETYPE_ORTHO, EDGETYPE_PLINE, EDGETYPE_SPLINE, EdgeInfo, EdgeIx, GraphIx,
    NodeInfo, VNodeId,
};
use crate::layout::{DiagLevel, Diagnostics, LayoutCtx, LayoutFailure};
pub(crate) const CL_OFFSET: i32 = 8;
pub fn dot_init_subg(g: &Graph, st: &mut DotState, ctx: &mut LayoutCtx) {
    dot_init_subg_at(g, st, ctx, &[]);
}
pub fn dot_init_subg_at(g: &Graph, st: &mut DotState, ctx: &mut LayoutCtx, scope: &[usize]) {
    fn visit(
        g: &Graph,
        path: &mut Vec<usize>,
        st: &mut DotState,
        parent: Option<GraphIx>,
    ) -> GraphIx {
        let me = st.graphs.len();
        st.graphs.push(state::GraphInfo {
            path: path.clone(),
            parent,
            ..state::GraphInfo::default()
        });
        for (i, sub) in g.subgraphs.iter().enumerate() {
            path.push(i);
            let child = visit(sub, path, st, Some(me));
            path.pop();
            st.graph_mut(me).children.push(child);
        }
        me
    }
    visit(g.subgraph(scope), &mut scope.to_vec(), st, None);
    if scope.is_empty() {
        state::graph_init(g, st, ctx);
    } else {
        state::component_init(g, st, scope);
    }
}
fn dot_init_node(g: &mut Graph, st: &mut DotState, id: NodeId, diag: &mut Diagnostics) {
    let (label, width, height) = common_init_node(g, st, id, diag);
    let (lw, rw, ht) = if st.graph(DOT_ROOT).flip() {
        shape::gv_nodesize(height, width)
    } else {
        shape::gv_nodesize(width, height)
    };
    let node = &mut st.node[id];
    node.label = label.map(Box::new);
    node.lw = lw;
    node.rw = rw;
    node.ht = ht;
    node.width_in = width;
    node.height_in = height;
    node.uf_size = 1;
    node.flat_out_list = true;
    node.other_list = true;
    let geom = crate::cgraph::model::NodeGeom {
        bb: ((0.0 - lw, 0.0 - ht / 2.0), (rw, ht / 2.0)),
        ht,
        lw,
        rw,
    };
    g.layout.node_geom[id] = Some(geom);
}
fn dot_init_edge(g: &Graph, st: &mut DotState, i: EdgeIx, diag: &mut Diagnostics) {
    let label = common_init_edge(g, st, i, diag);
    let e = &mut st.edge[i];
    e.label = label.map(Box::new);
    e.weight = late_int_edge(g, i, "weight", 1, 0) as i32;
    let tailgroup = text::late_string_node(g, g.edges[i].tail, "group", "");
    let headgroup = text::late_string_node(g, g.edges[i].head, "group", "");
    e.count = 1;
    e.xpenalty = 1;
    if !tailgroup.is_empty() && tailgroup == headgroup {
        e.xpenalty = CL_CROSS;
        e.weight *= 100;
    }
    if nonconstraint_edge(g, i) {
        e.xpenalty = 0;
        e.weight = 0;
    }
    e.showboxes = late_int_edge(g, i, "showboxes", 0, 0).clamp(0, u8::MAX as i64) as u8;
    e.minlen = late_int_edge(g, i, "minlen", 1, 0) as i32;
}
pub fn dot_init_node_edge(g: &mut Graph, st: &mut DotState, diag: &mut Diagnostics) {
    dot_init_node_edge_at(g, st, diag, &[]);
}
pub fn dot_init_node_edge_at(
    g: &mut Graph,
    st: &mut DotState,
    diag: &mut Diagnostics,
    scope: &[usize],
) {
    let n = g.iter_nodes().count();
    st.node = vec![NodeInfo::default(); n];
    st.n_real_nodes = n;
    g.layout.node_geom.assign_filled(n, None);
    let members: Vec<NodeId> = g.iter_local_nodes(scope).map_collect(|(id, _)| id);
    for &id in &members {
        dot_init_node(g, st, id, diag);
    }
    shape::warn_unrecognized_ports(g);
    let e_n = g.edges.len();
    st.edge = (0..e_n).map_collect(|i| EdgeInfo {
        tail: g.edges[i].tail,
        head: g.edges[i].head,
        ..EdgeInfo::default()
    });
    st.n_real_edges = e_n;
    for &tail in &members {
        for i in state::graph_out_edges(st, g, DOT_ROOT, tail) {
            dot_init_edge(g, st, i, diag);
        }
    }
}
fn common_init_node(
    g: &Graph,
    st: &mut DotState,
    id: NodeId,
    diag: &mut Diagnostics,
) -> (Option<state::Label>, f64, f64) {
    let font = text::node_font(g, id);
    let raw_label = g.node_attr(id, "label").unwrap_or("").to_string();
    let shape_name = text::late_nnstring_node(g, id, "shape", "ellipse");
    let shape_name = shape::effective_shape_name(g, id, &shape_name);
    let mut html_diag = shape::html::HtmlDiag::new(true);
    let mut label = make_node_label(g, id, &font, &raw_label, shape_name, &mut html_diag);
    if g.attr_def(&[], AttrCat::Node, "xlabel").is_some()
        && !g.node_attr(id, "xlabel").unwrap_or("").is_empty()
    {
        st.note_labels(crate::cgraph::model::has_labels::NODE_XLABEL);
        let raw_x = g.node_attr(id, "xlabel").unwrap_or("").to_string();
        st.node[id].xlabel = Some(Box::new(text::make_node_xlabel(
            g,
            id,
            &font,
            &raw_x,
            Some(&label.text),
            &mut html_diag,
        )));
    }
    if html_diag.error {
        diag.record_count_only(DiagLevel::Err);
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
    if let Some(shape::ShapeBind::Unknown) = shape::bind_shape(&shape_name) {
        if shape::user_shape_first_bind(&shape_name) {
            diag.record(
                DiagLevel::Warn,
                format!("using box for unknown shape {shape_name}\n"),
            );
        }
    }
    if shape_name == "custom" {
        let sfile = g.node_attr(id, "shapefile");
        let probe = shape::probe_usershape(g, sfile);
        for w in &probe.warnings {
            diag.record(DiagLevel::Warn, w.clone());
        }
        if !probe.image {
            diag.record(
                DiagLevel::Warn,
                format!(
                    "No or improper shapefile=\"{}\" for node \"{}\"\n",
                    sfile.unwrap_or("<nil>"),
                    g.node(id).name
                ),
            );
        }
    } else if let Some(img) = g.node_attr(id, "image").filter(|s| !s.is_empty()) {
        if !matches!(
            shape::bind_shape(&shape_name),
            None | Some(shape::ShapeBind::GeometryOnly("point", ..)) | Some(shape::ShapeBind::Epsf)
        ) {
            let probe = shape::probe_usershape(g, Some(img));
            for w in &probe.warnings {
                diag.record(DiagLevel::Warn, w.clone());
            }
            if !probe.image {
                diag.record(
                    DiagLevel::Warn,
                    format!(
                        "No or improper image=\"{img}\" for node \"{}\"\n",
                        g.node(id).name
                    ),
                );
            }
        }
    }
    let (fw, fh, shape_field) = match shape::bind_shape(&shape_name) {
        None => {
            let (w, h, root_field, bad) = shape::init_record(g, id, &label, &label.text);
            if bad {
                diag.record(DiagLevel::Err, format!("bad label format {}\n", label.text));
            }
            (w, h, Some(root_field))
        }
        Some(shape::ShapeBind::GeometryOnly("point", _t, _d)) => {
            let info = shape::point_init(g, id);
            (info.final_width, info.final_height, None)
        }
        Some(shape::ShapeBind::GeometryOnly(_name, template, desc)) => {
            let (info, space) =
                shape::poly_init_desc(g, id, &template, desc, &label, width, height);
            label.space = space;
            (info.final_width, info.final_height, None)
        }
        Some(shape::ShapeBind::Matched(_bound, template)) => {
            let (w, h, space) = poly_size(g, id, &template, &label, width, height);
            label.space = space;
            (w, h, None)
        }
        Some(shape::ShapeBind::Epsf) => {
            let init = crate::common::epsf::init(g, id);
            for w in &init.warnings {
                diag.record(DiagLevel::Warn, w.clone());
            }
            match init.size {
                Some((w, h)) => (w, h, None),
                None => (width, height, None),
            }
        }
        Some(shape::ShapeBind::Unknown) => {
            let template = shape::bind_box_template();
            let (w, h, space) = poly_size(g, id, &template, &label, width, height);
            label.space = space;
            (w, h, None)
        }
    };
    st.node[id].showboxes = late_int_node(g, id, "showboxes", 0, 0).clamp(0, u8::MAX as i64) as u8;
    st.node[id].shape_field = shape_field;
    (Some(label), fw, fh)
}
fn poly_size(
    g: &Graph,
    id: NodeId,
    template: &shape::PolyTemplate,
    label: &text::TextLabel,
    width: f64,
    height: f64,
) -> (f64, f64, (f64, f64)) {
    let (info, space) = shape::poly_init(g, id, template, label, width, height);
    (info.final_width, info.final_height, space)
}
fn make_node_label(
    g: &Graph,
    id: NodeId,
    font: &text::FontInfo,
    raw: &str,
    shape_name: &str,
    diag: &mut shape::html::HtmlDiag,
) -> state::Label {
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
                    diag: &*diag,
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
fn make_edge_label_loud(
    g: &Graph,
    e: &crate::cgraph::model::Edge,
    font: &text::FontInfo,
    raw: &str,
    main: Option<&str>,
    attr: &str,
    diag: &mut Diagnostics,
) -> text::TextLabel {
    let mut html_diag = shape::html::HtmlDiag::new(true);
    let label = text::make_edge_label_named(g, e, font, raw, main, attr, &mut html_diag);
    if html_diag.error {
        diag.record_count_only(DiagLevel::Err);
    }
    label
}
fn chk_port_value(g: &Graph, st: &DotState, id: NodeId, raw: &str) -> shape::Port {
    shape::resolve_node_port(
        g,
        id,
        raw,
        st.graph(DOT_ROOT).rankdir,
        st.graph(DOT_ROOT).flip(),
        st.node[id].lw,
        st.node[id].rw,
        st.node[id].ht,
        st.node[id].shape_field.as_ref(),
        st.node[id].label.as_deref(),
    )
}
fn no_clip(g: &Graph, i: EdgeIx, name: &str) -> bool {
    if g.attr_def(&[], AttrCat::Edge, name).is_some() {
        let raw = g.edges[i].attrs.get(name).unwrap_or("");
        if !raw.is_empty() {
            return !mapbool(raw);
        }
    }
    false
}
fn common_init_edge(
    g: &Graph,
    st: &mut DotState,
    i: EdgeIx,
    diag: &mut Diagnostics,
) -> Option<state::Label> {
    let e = &g.edges[i];
    let mut fi: Option<text::FontInfo> = None;
    let mut lfi: Option<text::FontInfo> = None;
    let init_font_edge_attr = || text::FontInfo {
        size: edge_late_double(g, i, "fontsize", 14.0, 1.0),
        name: edge_late_nnstring(g, i, "fontname", "Times-Roman"),
        color: edge_late_nnstring(g, i, "fontcolor", "black"),
    };
    let init_font_label_edge_attr = |fi: &Option<text::FontInfo>| {
        let base = match fi {
            Some(f) => f.clone(),
            None => init_font_edge_attr(),
        };
        text::FontInfo {
            size: edge_late_double(g, i, "labelfontsize", base.size, 1.0),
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
    let raw = e.attrs.get("label").unwrap_or("");
    let declared = g.attr_def(&[], AttrCat::Edge, "label").is_some();
    let mut label = None;
    if declared && !raw.is_empty() {
        let font = init_font_edge_attr();
        let l = make_edge_label_loud(g, e, &font, raw, None, "label", diag);
        st.note_labels(crate::cgraph::model::has_labels::EDGE_LABEL);
        st.edge[i].label_ontop = mapbool_attr(g, i, "labelfloat", "false");
        label = Some(l);
        fi = Some(font);
    }
    if g.attr_def(&[], AttrCat::Edge, "xlabel").is_some()
        && !e.attrs.get("xlabel").unwrap_or("").is_empty()
    {
        let font = fi.get_or_insert_with(init_font_edge_attr);
        st.note_labels(crate::cgraph::model::has_labels::EDGE_XLABEL);
        let raw_x = e.attrs.get("xlabel").unwrap_or("");
        st.edge[i].xlabel = Some(Box::new(make_edge_label_loud(
            g,
            e,
            font,
            raw_x,
            label.as_ref().map(|l| l.text.as_str()),
            "xlabel",
            diag,
        )));
    }
    if g.attr_def(&[], AttrCat::Edge, "headlabel").is_some()
        && !e.attrs.get("headlabel").unwrap_or("").is_empty()
    {
        lfi = Some(init_font_label_edge_attr(&fi));
        st.note_labels(crate::cgraph::model::has_labels::HEAD_LABEL);
        let raw_h = e.attrs.get("headlabel").unwrap_or("");
        st.edge[i].head_label = Some(Box::new(make_edge_label_loud(
            g,
            e,
            lfi.as_ref().unwrap(),
            raw_h,
            label.as_ref().map(|l| l.text.as_str()),
            "headlabel",
            diag,
        )));
    }
    if g.attr_def(&[], AttrCat::Edge, "taillabel").is_some()
        && !e.attrs.get("taillabel").unwrap_or("").is_empty()
    {
        let lfi = lfi.get_or_insert_with(|| init_font_label_edge_attr(&fi));
        st.note_labels(crate::cgraph::model::has_labels::TAIL_LABEL);
        let raw_t = e.attrs.get("taillabel").unwrap_or("");
        st.edge[i].tail_label = Some(Box::new(make_edge_label_loud(
            g,
            e,
            lfi,
            raw_t,
            label.as_ref().map(|l| l.text.as_str()),
            "taillabel",
            diag,
        )));
    }
    for (attr, is_tail) in [("tailport", true), ("headport", false)] {
        let str: &str = g.edges[i].attrs.get(attr).unwrap_or("");
        let endpoint = if is_tail { e.tail } else { e.head };
        if !str.is_empty() {
            st.node[endpoint].has_port = true;
        }
        let mut port = chk_port_value(g, st, endpoint, str);
        port.name = Some(shape::chk_port(str).2.to_string());
        if no_clip(g, i, if is_tail { "tailclip" } else { "headclip" }) {
            port.clip = false;
        }
        if is_tail {
            st.edge[i].tail_port = port;
        } else {
            st.edge[i].head_port = port;
        }
    }
    label
}
fn late_int_node(g: &Graph, id: NodeId, name: &str, dflt: i64, min: i64) -> i64 {
    if g.attr_def(&[], AttrCat::Node, name).is_none() {
        return dflt;
    }
    let raw = match g.node_attr(id, name) {
        Some(raw) if !raw.is_empty() => raw,
        _ => return dflt,
    };
    match crate::common::strconv::c_strtol(raw) {
        Some(v) if v <= i32::MAX as i64 => v.max(min),
        _ => dflt,
    }
}
fn late_int_edge(g: &Graph, i: EdgeIx, name: &str, dflt: i64, min: i64) -> i64 {
    if g.attr_def(&[], AttrCat::Edge, name).is_none() {
        return dflt;
    }
    let raw = match g.edges[i].attrs.get(name) {
        Some(raw) if !raw.is_empty() => raw,
        _ => return dflt,
    };
    match crate::common::strconv::c_strtol(raw) {
        Some(v) if v <= i32::MAX as i64 => v.max(min),
        _ => dflt,
    }
}
fn edge_late_double(g: &Graph, i: EdgeIx, name: &str, dflt: f64, min: f64) -> f64 {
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
fn edge_late_nnstring(g: &Graph, i: EdgeIx, name: &str, dflt: &str) -> String {
    match g.edges[i].attrs.get(name) {
        Some(raw) if !raw.is_empty() => raw.to_string(),
        _ => dflt.to_string(),
    }
}
fn mapbool_attr(g: &Graph, i: EdgeIx, name: &str, dflt: &str) -> bool {
    let raw = if g.attr_def(&[], AttrCat::Edge, name).is_some() {
        g.edges[i].attrs.get(name).unwrap_or(dflt)
    } else {
        dflt
    };
    mapbool(raw)
}
pub(crate) use crate::layout::mapbool;
pub(crate) fn nonconstraint_edge(g: &Graph, i: EdgeIx) -> bool {
    if g.attr_def(&[], AttrCat::Edge, "constraint").is_some() {
        let constr = g.edges[i].attrs.get("constraint").unwrap_or("");
        if !constr.is_empty() && !mapbool(constr) {
            return true;
        }
    }
    false
}
pub(crate) fn attach_phase_attrs(g: &mut Graph, st: &DotState, scope: &[usize], maxphase: i32) {
    g.declare_attr(&[], AttrCat::Node, "rank");
    g.declare_attr(&[], AttrCat::Node, "order");
    let live: Vec<NodeId> = g.iter_local_nodes(scope).map_collect(|(id, _)| id);
    for id in live {
        if maxphase >= 1 {
            let rank = st.node[id].rank;
            g.set_node_attr(id, "rank", &rank.to_string());
        }
        if maxphase >= 2 {
            let order = st.node[id].order;
            g.set_node_attr(id, "order", &order.to_string());
        }
    }
}
pub(crate) fn set_edge_type(ctx: &mut LayoutCtx, g: &Graph, st: &mut DotState, default: u16) {
    let et = match g.attr(&[], AttrCat::Graph, "splines") {
        None => default,
        Some(s) if s.is_empty() => EDGETYPE_NONE,
        Some(s) => edge_type(ctx, &s, default),
    };
    st.graph_mut(DOT_ROOT).flags |= et;
}
fn edge_type(ctx: &mut LayoutCtx, s: &str, default: u16) -> u16 {
    let b = s.as_bytes();
    if b.first() == Some(&b'0') {
        EDGETYPE_LINE
    } else if matches!(b.first(), Some(c) if (b'1'..=b'9').contains(c)) {
        EDGETYPE_SPLINE
    } else if s.eq_ignore_ascii_case("curved") {
        EDGETYPE_CURVED
    } else if s.eq_ignore_ascii_case("compound") {
        EDGETYPE_COMPOUND
    } else if s.eq_ignore_ascii_case("false") {
        EDGETYPE_LINE
    } else if s.eq_ignore_ascii_case("line") {
        EDGETYPE_LINE
    } else if s.eq_ignore_ascii_case("none") {
        EDGETYPE_NONE
    } else if s.eq_ignore_ascii_case("no") {
        EDGETYPE_LINE
    } else if s.eq_ignore_ascii_case("ortho") {
        EDGETYPE_ORTHO
    } else if s.eq_ignore_ascii_case("polyline") {
        EDGETYPE_PLINE
    } else if s.eq_ignore_ascii_case("spline") {
        EDGETYPE_SPLINE
    } else if s.eq_ignore_ascii_case("true") {
        EDGETYPE_SPLINE
    } else if s.eq_ignore_ascii_case("yes") {
        EDGETYPE_SPLINE
    } else {
        ctx.diagnostics.record(
            DiagLevel::Warn,
            format!("Unknown \"splines\" value: \"{s}\" - ignored\n"),
        );
        default
    }
}
pub(crate) fn dot_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<DotState, LayoutFailure> {
    dot_layout_at(g, ctx, &[])
}
pub(crate) fn dot_layout_at(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    scope: &[usize],
) -> Result<DotState, LayoutFailure> {
    let mut st = DotState::new();
    let maxphase = state::late_int_graph_at(g, scope, "phase", -1, 1);
    dot_init_subg_at(g, &mut st, ctx, scope);
    set_edge_type(ctx, g, &mut st, EDGETYPE_SPLINE);
    super::aspect::set_aspect(ctx, g);
    dot_init_node_edge_at(g, &mut st, &mut ctx.diagnostics, scope);
    rank::dot_rank(ctx, g, &mut st)?;
    if maxphase == 1 {
        attach_phase_attrs(g, &st, scope, 1);
        return Ok(st);
    }
    super::mincross::dot_mincross(ctx, g, &mut st)?;
    if maxphase == 2 {
        attach_phase_attrs(g, &st, scope, 2);
        return Ok(st);
    }
    let rc = super::position::dot_position(ctx, g, &mut st)?;
    if rc != 0 {
        return Err(LayoutFailure::Aborted {
            message: std::borrow::Cow::Borrowed("dot_position failed\n"),
            anchor: "dotinit.c:323",
        });
    }
    if maxphase == 3 {
        attach_phase_attrs(g, &st, scope, 2);
        return Ok(st);
    }
    if (st.graph(DOT_ROOT).flags & crate::layout::dot::state::NEW_RANK) != 0 {
        remove_fill(g, &mut st)?;
    }
    super::sameport::dot_sameports(ctx, g, &mut st, DOT_ROOT)?;
    let rc = super::dotsplines::dot_splines(ctx, g, &mut st, DOT_ROOT)?;
    debug_assert_eq!(
        rc, 0,
        "dotsplines.c:335 — nonzero dot_splines rc (ortho/aux-graph abort paths)"
    );
    if mapbool(g.attr(&[], AttrCat::Graph, "compound").unwrap_or("")) {
        super::compound::dot_compound_edges(ctx, g, &mut st)?;
    }
    Ok(st)
}
pub(crate) fn get_pack(g: &Graph, not_def: i32, dflt: i32) -> i32 {
    let mut v = not_def;
    if let Some(p) = g.attr(&[], AttrCat::Graph, "pack") {
        let parsed = crate::common::strconv::c_strtol(p).and_then(|v| {
            let trimmed = p.trim_start();
            let digits = trimmed
                .strip_prefix(['+', '-'])
                .unwrap_or(trimmed)
                .bytes()
                .take_while(u8::is_ascii_digit)
                .count();
            (digits > 0).then_some(v as i32)
        });
        match parsed {
            Some(i) if i >= 0 => v = i,
            _ => {
                if matches!(p.as_bytes().first(), Some(b't') | Some(b'T')) {
                    v = dflt;
                }
            }
        }
    }
    v
}
pub(crate) fn pack_mode_undef(g: &Graph) -> bool {
    match g.attr(&[], AttrCat::Graph, "packmode") {
        None => true,
        Some(p) => {
            !(p.starts_with("array")
                || p.starts_with("aspect")
                || p == "cluster"
                || p == "graph"
                || p == "node")
        }
    }
}
fn do_dot(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<DotState, LayoutFailure> {
    let pack = get_pack(g, -1, CL_OFFSET);
    let mode_undef = pack_mode_undef(g);
    if mode_undef && pack < 0 {
        return dot_layout(g, ctx);
    }
    let comps = crate::layout::support::ccomps::cccomps(g, &mut |m| {
        ctx.diagnostics.record(DiagLevel::Raw, m);
    });
    let ncc = comps.len();
    if ncc <= 1 || crate::render::plain::ratio_kind(g).is_some() {
        return dot_layout(g, ctx);
    }
    pack_layout(g, ctx, &comps)
}
fn pack_layout(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    comps: &[crate::layout::support::ccomps::CcComponent],
) -> Result<DotState, LayoutFailure> {
    use crate::layout::support::ccomps::{self, ComponentView};
    let ncc = comps.len();
    let mut views: Vec<ComponentView> = Vec::with_capacity(ncc);
    for (i, c) in comps.iter().enumerate() {
        let created: Vec<usize> = views.iter().map_collect(|v: &ComponentView| v.path[0]);
        views.push(ccomps::build_component(g, i, &c.members, &created));
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        run_pack_component_schedule(g, ctx, &views)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let mut comp_states = Vec::with_capacity(views.len());
        for v in &views {
            comp_states.push(dot_layout_at(g, ctx, &v.path)?);
        }
        pack_layout_finish(g, ctx, &views, &comp_states)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn run_pack_component_schedule(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    views: &[crate::layout::support::ccomps::ComponentView],
) -> Result<DotState, LayoutFailure> {
    let schedule = crate::layout::dot::schedule::dot_pack_component_schedule();
    let mut manager: drawing_ir::pass::PassManager<DotPackScope<'_>> =
        drawing_ir::pass::PassManager::new();
    manager.register_layout(DotComponentLayoutPass);
    manager.register_layout(DotPackLayoutPass);
    let mut scope = DotPackScope {
        graph: g,
        ctx,
        views,
        comp_states: (0..views.len()).map(|_| None).collect(),
        current: None,
        result: None,
        failure: None,
    };
    let result = manager.run(&mut scope, &schedule);
    if let Some(failure) = scope.failure.take() {
        return Err(failure);
    }
    result.map_err(|error| LayoutFailure::Aborted {
        message: error.to_string().into(),
        anchor: "layout/dot/pack-schedule",
    })?;
    scope.result.take().ok_or(LayoutFailure::Aborted {
        message: std::borrow::Cow::Borrowed("dot pack schedule produced no state"),
        anchor: "layout/dot/pack-schedule",
    })
}

#[cfg(not(target_arch = "wasm32"))]
struct DotPackScope<'a> {
    graph: &'a mut Graph,
    ctx: &'a mut LayoutCtx,
    views: &'a [crate::layout::support::ccomps::ComponentView],
    comp_states: Vec<Option<DotState>>,
    current: Option<usize>,
    result: Option<DotState>,
    failure: Option<LayoutFailure>,
}

#[cfg(not(target_arch = "wasm32"))]
impl drawing_ir::pass::ExecutionScope for DotPackScope<'_> {
    fn content_hash(&self) -> u64 {
        const OFFSET: u64 = 0xcbf29ce484222325;
        const PRIME: u64 = 0x100000001b3;
        let mut hash = OFFSET;
        for byte in b"dot-pack" {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(PRIME);
        }
        for byte in (self.views.len() as u64).to_le_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(PRIME);
        }
        for state in &self.comp_states {
            let byte = u64::from(state.is_some());
            hash ^= byte;
            hash = hash.wrapping_mul(PRIME);
        }
        hash
    }

    fn anchor_children(&self, kind: drawing_ir::pass::AnchorKind) -> Vec<drawing_ir::pass::Anchor> {
        match kind {
            drawing_ir::pass::AnchorKind::Component => (0..self.views.len())
                .map(|i| drawing_ir::pass::Anchor::component(i.to_string()))
                .collect(),
            drawing_ir::pass::AnchorKind::Module => vec![drawing_ir::pass::Anchor::Module],
            _ => Vec::new(),
        }
    }

    fn with_anchor(
        &mut self,
        anchor: &drawing_ir::pass::Anchor,
        f: &mut dyn FnMut(&mut Self) -> Result<(), drawing_ir::pass::PassError>,
    ) -> Result<bool, drawing_ir::pass::PassError> {
        match anchor {
            drawing_ir::pass::Anchor::Component(id) => {
                let Ok(idx) = id.parse::<usize>() else {
                    return Ok(false);
                };
                if idx >= self.views.len() {
                    return Ok(false);
                }
                self.current = Some(idx);
                f(self)?;
                Ok(true)
            }
            drawing_ir::pass::Anchor::Module => {
                f(self)?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct DotComponentLayoutPass;

#[cfg(not(target_arch = "wasm32"))]
impl drawing_ir::pass::LayoutPass<DotPackScope<'_>> for DotComponentLayoutPass {
    fn name(&self) -> &str {
        "dot.component.layout"
    }

    fn run(
        &mut self,
        scope: &mut DotPackScope<'_>,
        _ctx: &mut drawing_ir::pass::PassContext<'_>,
    ) -> Result<(), drawing_ir::pass::PassError> {
        let idx = scope
            .current
            .ok_or_else(|| drawing_ir::pass::PassError::Failed {
                pass: "dot.component.layout".to_string(),
                message: "component anchor missing".to_string(),
            })?;
        let path = scope.views[idx].path.clone();
        let result = {
            let DotPackScope { graph, ctx, .. } = scope;
            dot_layout_at(graph, ctx, &path)
        };
        match result {
            Ok(state) => {
                scope.comp_states[idx] = Some(state);
                Ok(())
            }
            Err(failure) => {
                let message = format!("{failure:?}");
                scope.failure = Some(failure);
                Err(drawing_ir::pass::PassError::Failed {
                    pass: "dot.component.layout".to_string(),
                    message,
                })
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct DotPackLayoutPass;

#[cfg(not(target_arch = "wasm32"))]
impl drawing_ir::pass::LayoutPass<DotPackScope<'_>> for DotPackLayoutPass {
    fn name(&self) -> &str {
        "dot.pack"
    }

    fn run(
        &mut self,
        scope: &mut DotPackScope<'_>,
        _ctx: &mut drawing_ir::pass::PassContext<'_>,
    ) -> Result<(), drawing_ir::pass::PassError> {
        let result = {
            let DotPackScope {
                graph,
                ctx,
                views,
                comp_states,
                ..
            } = scope;
            let states: Vec<DotState> = comp_states
                .iter_mut()
                .map(|slot| slot.take().expect("component layout pass ran"))
                .collect();
            pack_layout_finish(graph, ctx, views, &states)
        };
        match result {
            Ok(st) => {
                scope.result = Some(st);
                Ok(())
            }
            Err(failure) => {
                let message = format!("{failure:?}");
                scope.failure = Some(failure);
                Err(drawing_ir::pass::PassError::Failed {
                    pass: "dot.pack".to_string(),
                    message,
                })
            }
        }
    }
}

fn pack_layout_finish(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    views: &[crate::layout::support::ccomps::ComponentView],
    comp_states: &[DotState],
) -> Result<DotState, LayoutFailure> {
    use crate::layout::support::ccomps;
    use crate::layout::support::pack::{self, PackInfo, PackMode};
    let ncc = views.len();
    let mut st = DotState::new();
    dot_init_subg(g, &mut st, ctx);
    let tree_end = st
        .graphs
        .iter()
        .position(|x| x.path.len() == 1 && x.path[0] == views[0].path[0])
        .expect("component records follow the root tree");
    let n_nodes = g.iter_nodes().count();
    st.n_real_nodes = n_nodes;
    st.node = vec![state::NodeInfo::default(); n_nodes];
    let n_edges = g.edges.len();
    st.n_real_edges = n_edges;
    st.edge = vec![state::EdgeInfo::default(); n_edges];
    let mut comp_gis = Vec::with_capacity(ncc);
    for (v, cs) in views.iter().zip(comp_states.iter()) {
        let gi = st
            .graphs
            .iter()
            .position(|x| x.path == v.path)
            .expect("component record");
        comp_gis.push(gi);
        for n in state::members_of(cs, g, DOT_ROOT) {
            st.node[n] = cs.node[n].clone();
            for e in state::graph_out_edges(cs, g, DOT_ROOT, n) {
                st.edge[e] = cs.edge[e].clone();
            }
        }
        st.root_has_labels |= cs.root_has_labels;
        st.edge_labels_done |= cs.edge_labels_done;
        merge_component_graphs(&mut st, cs, &v.path);
    }
    for cs in comp_states.iter() {
        let bb = st.graph(DOT_ROOT).bb;
        let e = cs.main_root_bb;
        st.graph_mut(DOT_ROOT).bb = (
            (bb.0.0.min(e.0.0), bb.0.1.min(e.0.1)),
            (bb.1.0.max(e.1.0), bb.1.1.max(e.1.1)),
        );
    }
    for n in 0..n_nodes {
        st.node[n].pos = Some((
            st.node[n].coord.0 / crate::common::shape::POINTS_PER_INCH,
            st.node[n].coord.1 / crate::common::shape::POINTS_PER_INCH,
        ));
    }
    let pack_margin = get_pack(g, -1, CL_OFFSET);
    let mut pinfo = PackInfo::default();
    let mode = pack::get_pack_mode_info(&st, g, DOT_ROOT, PackMode::Undef, &mut pinfo);
    pack::get_pack_info(&st, g, DOT_ROOT, PackMode::Node, CL_OFFSET, &mut pinfo);
    pinfo.mode = if mode == PackMode::Undef {
        PackMode::Graph
    } else {
        mode
    };
    pinfo.margin = if mode == PackMode::Undef {
        pack_margin.max(0) as u32
    } else {
        (if pack_margin < 0 {
            CL_OFFSET
        } else {
            pack_margin
        }) as u32
    };
    pinfo.fixed = None;
    pinfo.do_splines = true;
    let mut layout = crate::cgraph::model::Layout::default();
    pack::pack_subgraphs(&mut st, g, &comp_gis, DOT_ROOT, &mut layout, &mut pinfo);
    for n in 0..n_nodes {
        if let Some(p) = st.node[n].pos.take() {
            st.node[n].coord = (
                p.0 * crate::common::shape::POINTS_PER_INCH,
                p.1 * crate::common::shape::POINTS_PER_INCH,
            );
        }
    }
    copy_cluster_info(&mut st, &views);
    ccomps::delete_components(g, &views);
    st.graphs.truncate(tree_end);
    let children = st.graph(DOT_ROOT).children.clone();
    st.graph_mut(DOT_ROOT).children = children.into_iter().filter_collect(|&c| c < tree_end);
    st.touch_model_all();
    Ok(st)
}

fn merge_component_graphs(st: &mut DotState, cs: &DotState, root_path: &[usize]) {
    let find = |st: &DotState, path: &[usize]| -> Option<GraphIx> {
        st.graphs.iter().position(|x| x.path == path)
    };
    let Some(comp_gi) = find(cs, root_path) else {
        return;
    };
    let mut subtree: Vec<GraphIx> = vec![comp_gi];
    let mut i = 0;
    while i < subtree.len() {
        let kids = cs.graph(subtree[i]).children.clone();
        subtree.extend(kids);
        i += 1;
    }
    for cgi in subtree {
        let src = cs.graph(cgi).clone();
        let Some(dgi) = find(st, &src.path) else {
            continue;
        };
        let clusters: Vec<GraphIx> = src
            .clusters
            .iter()
            .filter_map_collect(|&c| find(st, &cs.graph(c).path));
        let dst = st.graph_mut(dgi);
        dst.bb = src.bb;
        dst.label = src.label;
        dst.label_pos = src.label_pos;
        dst.border = src.border;
        dst.n_cluster = clusters.len();
        dst.clusters = clusters;
    }
}
fn copy_cluster_info(st: &mut DotState, views: &[crate::layout::support::ccomps::ComponentView]) {
    let find = |st: &DotState, path: &[usize]| -> Option<GraphIx> {
        st.graphs.iter().position(|x| x.path == path)
    };
    let mut top: Vec<GraphIx> = Vec::new();
    for v in views {
        let orig_of = |p: &[usize]| -> Option<Vec<usize>> {
            v.clusters
                .iter()
                .find(|(c, _)| c.as_slice() == p)
                .map(|(_, o)| o.clone())
        };
        let Some(comp_gi) = find(st, &v.path) else {
            continue;
        };
        for j in 0..st.graph(comp_gi).n_cluster {
            let cpath = st.graph(st.graph(comp_gi).clusters[j]).path.clone();
            if let Some(ogi) = orig_of(&cpath).and_then(|op| find(st, &op)) {
                top.push(ogi);
            }
        }
        for (comp_path, orig_path) in &v.clusters {
            let (Some(cgi), Some(ogi)) = (find(st, comp_path), find(st, orig_path)) else {
                continue;
            };
            let src = st.graph(cgi).clone();
            let children: Vec<GraphIx> = src.clusters.iter().filter_map_collect(|&c| {
                let cp = st.graph(c).path.clone();
                orig_of(&cp).and_then(|op| find(st, &op))
            });
            let dst = st.graph_mut(ogi);
            dst.bb = src.bb;
            dst.label_pos = src.label_pos;
            dst.border = src.border;
            dst.n_cluster = children.len();
            dst.clusters = children;
            dst.label = src.label;
        }
    }
    let n = top.len();
    let root = st.graph_mut(DOT_ROOT);
    root.n_cluster = n;
    root.clusters = top;
}
/// The layered engine (ELK-style layered layout): maps direction and the
/// three spacings onto the dot pipeline, then applies port constraints and
/// the requested edge routing to the published geometry.
#[cfg(feature = "layout-layered")]
pub(crate) struct LayeredPrep {
    pub mode: crate::layout::dot::layered::PortMode,
    pub routing: crate::layout::dot::layered::Routing,
    pub ends: Vec<(String, String)>,
}
#[cfg(feature = "layout-layered")]
pub(crate) fn layered_prepare(
    g: &mut Graph,
    _ctx: &mut LayoutCtx,
) -> Result<LayeredPrep, LayoutFailure> {
    use crate::cgraph::model::AttrCat as AC;
    use crate::layout::dot::layered::{PortMode, Routing};
    let set_if_absent = |g: &mut Graph, name: &str, val: String| {
        if g.attr(&[], AC::Graph, name).is_none() {
            g.set_attr(&[], AC::Graph, name, &val);
        }
    };
    let direction = g
        .attr(&[], AC::Graph, "direction")
        .unwrap_or("TB")
        .to_ascii_uppercase();
    if !matches!(direction.as_str(), "TB" | "BT" | "LR" | "RL") {
        return Err(LayoutFailure::Aborted {
            message: format!("layered direction '{direction}' is not one of TB, BT, LR, RL").into(),
            anchor: "layout/layered",
        });
    }
    let port_mode_s = g
        .attr(&[], AC::Graph, "port_constraints")
        .unwrap_or("free")
        .to_ascii_lowercase();
    let mode = PortMode::parse(&port_mode_s).ok_or_else(|| LayoutFailure::Aborted {
        message: format!(
            "layered port_constraints '{port_mode_s}' is not one of free, fixed_side, fixed_order, fixed_pos"
        )
        .into(),
        anchor: "layout/layered",
    })?;
    let routing_s = g
        .attr(&[], AC::Graph, "edge_routing")
        .unwrap_or("orthogonal")
        .to_ascii_lowercase();
    let routing = Routing::parse(&routing_s).ok_or_else(|| LayoutFailure::Aborted {
        message: format!("layered edge_routing '{routing_s}' is not one of spline, orthogonal")
            .into(),
        anchor: "layout/layered",
    })?;
    set_if_absent(g, "rankdir", direction);
    let pt = crate::common::shape::POINTS_PER_INCH;
    for (option, dot_attr, dflt) in [
        ("spacing_node_node", "nodesep", 20.0),
        ("spacing_layer_layer", "ranksep", 40.0),
        ("spacing_edge_node", "esep", 15.0),
    ] {
        let value = crate::common::strconv::c_strtod(g.attr(&[], AC::Graph, option).unwrap_or(""))
            .map(|(v, _)| v)
            .unwrap_or(dflt);
        set_if_absent(g, dot_attr, format!("{}", value / pt));
    }
    let ends: Vec<(String, String)> = g
        .edges
        .iter()
        .map(|e| {
            (
                e.attrs.get("tailport").unwrap_or("").to_string(),
                e.attrs.get("headport").unwrap_or("").to_string(),
            )
        })
        .collect();
    for ei in 0..g.edges.len() {
        g.set_edge_attr(&[], ei, "tailport", "");
        g.set_edge_attr(&[], ei, "headport", "");
    }
    Ok(LayeredPrep {
        mode,
        routing,
        ends,
    })
}
#[cfg(feature = "layout-layered")]
pub(crate) fn layered_layout_phase(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    _prep: &mut LayeredPrep,
) -> Result<(), LayoutFailure> {
    dot_layout_entry(g, ctx)
}
#[cfg(feature = "layout-layered")]
pub(crate) fn layered_apply_phase(g: &mut Graph, prep: &LayeredPrep) -> Result<(), LayoutFailure> {
    crate::layout::dot::layered::apply(g, prep.mode, prep.routing, &prep.ends)
}
#[cfg(feature = "layout-layered")]
pub(crate) fn layered_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    let mut prep = layered_prepare(g, ctx)?;
    layered_layout_phase(g, ctx, &mut prep)?;
    layered_apply_phase(g, &prep)
}
pub fn dot_layout_entry(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    let mut st = DotState::new();
    if state::agnnodes(g) > 0 {
        st = do_dot(g, ctx)?;
    } else {
        dot_init_subg(g, &mut st, ctx);
    }
    super::postproc::dotneato_postprocess(ctx, g, &mut st)?;
    attach_layout_rows(g, &st)?;
    Ok(())
}
pub(crate) fn attach_layout_rows(g: &mut Graph, st: &DotState) -> Result<(), LayoutFailure> {
    use crate::cgraph::model::{Bezier, Spline};
    let n_nodes = st.n_real_nodes;
    let n_edges = st.n_real_edges;
    g.layout.pos.assign_filled(n_nodes, None);
    g.layout.node_xlabel_pos.assign_filled(n_nodes, None);
    g.layout.splines.assign_filled(n_edges, None);
    g.layout.edge_label_pos.assign_filled(n_edges, None);
    g.layout.head_label_pos.assign_filled(n_edges, None);
    g.layout.tail_label_pos.assign_filled(n_edges, None);
    g.layout.edge_label_set.assign_filled(n_edges, false);
    g.layout.head_label_set.assign_filled(n_edges, false);
    g.layout.tail_label_set.assign_filled(n_edges, false);
    g.layout.edge_xlabel_pos.assign_filled(n_edges, None);
    g.layout.bb = st.graph(DOT_ROOT).bb;
    g.layout.has_labels = st.root_has_labels;
    g.layout.record_rects.assign_filled(n_nodes, None);
    let vertices_declared = g.attr_def(&[], AttrCat::Node, "vertices").is_some();
    g.layout.polygon.assign_filled(n_nodes, None);
    for id in 0..n_nodes {
        g.layout.pos[id] = Some(st.node[id].coord);
        g.layout.node_xlabel_pos[id] = st.node[id].xlabel.as_ref().filter(|l| l.set).map(|l| l.pos);
        let (lw, rw, ht) = (st.node[id].lw, st.node[id].rw, st.node[id].ht);
        g.layout.node_geom[id] = Some(crate::cgraph::model::NodeGeom {
            bb: (
                (st.node[id].coord.0 - lw, st.node[id].coord.1 - ht / 2.0),
                (st.node[id].coord.0 + rw, st.node[id].coord.1 + ht / 2.0),
            ),
            ht,
            lw,
            rw,
        });
        if let Some(root) = &st.node[id].shape_field {
            let mut leaves: Vec<crate::cgraph::model::Boxf> = Vec::new();
            fn collect(f: &shape::Field, out: &mut Vec<crate::cgraph::model::Boxf>) {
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
            let shape_name = text::late_nnstring_node(g, id, "shape", "ellipse");
            match shape::bind_shape(&shape_name) {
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
                    let (w_in, h_in) = super::postproc::node_width_height(st, id);
                    g.layout.polygon[id] = Some(crate::cgraph::model::PolyEmit {
                        vertices: info.vertices.clone(),
                        sides: info.sides,
                        width: w_in,
                        height: h_in,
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
                    let (w_in, h_in) = super::postproc::node_width_height(st, id);
                    g.layout.polygon[id] = Some(crate::cgraph::model::PolyEmit {
                        vertices: info.vertices.clone(),
                        sides: info.sides,
                        width: w_in,
                        height: h_in,
                    });
                }
                Some(shape::ShapeBind::GeometryOnly("point", _, _)) => {}
                Some(shape::ShapeBind::GeometryOnly(_, _, _)) => {}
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
                    let (w_in, h_in) = super::postproc::node_width_height(st, id);
                    g.layout.polygon[id] = Some(crate::cgraph::model::PolyEmit {
                        vertices: info.vertices.clone(),
                        sides: info.sides,
                        width: w_in,
                        height: h_in,
                    });
                }
                Some(shape::ShapeBind::Epsf) => {}
                None => {}
            }
        }
    }
    for e in 0..n_edges {
        if let Some(spl) = &st.edge[e].spl {
            g.layout.splines[e] = Some(Spline {
                list: spl.list.iter().map_collect(|b| Bezier {
                    list: b.list.clone(),
                    sflag: b.sflag,
                    eflag: b.eflag,
                    sp: b.sp,
                    ep: b.ep,
                }),
                bb: spl.bb,
            });
        }
        g.layout.edge_label_pos[e] = st.edge[e].label.as_ref().map(|l| l.pos);
        g.layout.head_label_pos[e] = st.edge[e].head_label.as_ref().map(|l| l.pos);
        g.layout.tail_label_pos[e] = st.edge[e].tail_label.as_ref().map(|l| l.pos);
        g.layout.edge_label_set[e] = st.edge[e].label.as_ref().is_some_and(|l| l.set);
        g.layout.head_label_set[e] = st.edge[e].head_label.as_ref().is_some_and(|l| l.set);
        g.layout.tail_label_set[e] = st.edge[e].tail_label.as_ref().is_some_and(|l| l.set);
        g.layout.edge_xlabel_pos[e] = st.edge[e].xlabel.as_ref().filter(|l| l.set).map(|l| l.pos);
    }
    if let Some(l) = st
        .graph(DOT_ROOT)
        .label
        .as_ref()
        .filter(|l| !l.text.is_empty())
    {
        g.layout.root_label_pos = Some(l.pos);
        g.layout.root_label_dimen = Some(l.dimen);
    }
    fn collect_clusters(st: &DotState, gi: GraphIx, out: &mut Vec<GraphIx>) {
        for c in st.graph(gi).clusters.clone() {
            out.push(c);
            collect_clusters(st, c, out);
        }
    }
    let mut order: Vec<GraphIx> = Vec::new();
    collect_clusters(st, DOT_ROOT, &mut order);
    g.layout.clusters.assign_vec(order.iter().map_collect(|&c| {
        let label = st.graph(c).label.as_ref().filter(|l| !l.text.is_empty());
        crate::cgraph::model::ClusterGeom {
            bb: st.graph(c).bb,
            label_pos: label.map(|l| l.pos),
            label_dimen: label.map(|l| l.dimen),
        }
    }));
    g.layout
        .cluster_paths
        .assign_vec(order.iter().map_collect(|&c| st.graph(c).path.clone()));
    g.layout.cluster_label_side = st.graph(DOT_ROOT).label_pos;
    Ok(())
}
fn remove_from_rank(st: &mut DotState, g: GraphIx, n: VNodeId) {
    let rk = st.node[n].rank;
    let rank = &mut st.graph_mut(g).rank[rk];
    if let Some(pos) = rank.v.iter().position(|&v| v == n) {
        rank.v.remove(pos);
        rank.n -= 1;
    } else {
        panic!("remove_from_rank: node not in rank (dotinit.c:249 assert)");
    }
}
pub(crate) fn remove_fill(g: &mut Graph, st: &mut DotState) -> Result<(), LayoutFailure> {
    let sg = g
        .subgraphs
        .iter()
        .position(|s| s.name == "_new_rank")
        .map(|i| vec![i]);
    let Some(path) = sg else {
        return Ok(());
    };
    let members: Vec<NodeId> = {
        let sub = g.subgraph(&path);
        (0..g.n_nodes()).filter_collect(|id| sub.nodes.contains_key(&g.node_key(*id)))
    };
    if members
        .iter()
        .any(|&n| n < st.n_real_nodes && g.edges.iter().any(|e| e.tail == n || e.head == n))
    {
        return Err(LayoutFailure::UnimplementedFeature {
            feature: "removeFill's deletion of a user node with incident edges",
            anchor: "dotinit.c:263-271",
        });
    }
    for n in members {
        state::delete_fast_node(st, DOT_ROOT, n);
        remove_from_rank(st, DOT_ROOT, n);
        let name = g.node(n).name.clone();
        for p in g.all_graph_paths() {
            let sub = g.subgraph_mut(&p);
            sub.nodes.remove(&name);
            sub.retain_edges(|e| e.tail != n && e.head != n);
        }
    }
    g.truncate_nodes(st.n_real_nodes);
    let gix = path[0];
    g.subgraphs.remove(gix);
    for gi in 0..st.graphs.len() {
        let p = &mut st.graphs[gi].path;
        match p.first().copied() {
            Some(x) if x == gix => {
                p.clear();
                p.push(usize::MAX);
            }
            Some(x) if x > gix => p[0] = x - 1,
            _ => {}
        }
    }
    let live: Vec<GraphIx> = st
        .graph(DOT_ROOT)
        .children
        .iter()
        .copied()
        .filter_collect(|&c| st.graphs[c].path.first() != Some(&usize::MAX));
    st.graph_mut(DOT_ROOT).children = live;
    st.touch_model_all();
    Ok(())
}
use crate::common::iter::IteratorExt as _;
