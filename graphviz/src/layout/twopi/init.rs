//! The twopi init half — `twopi_init_node_edge`'s `neato_init_node` /
use crate::cgraph::model::{AttrCat, Edge, Graph, NodeId};
use crate::common::shape::{self, PolyInfo, PolyTemplate, Port, text};
use crate::layout::{DiagLevel, Diagnostics, LayoutFailure};
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ShapeKind {
    Poly,
    Point,
    Record,
    Epsf,
}
#[derive(Clone)]
pub(crate) struct NodeRow {
    pub coord: (f64, f64),
    pub lw: f64,
    pub rw: f64,
    pub ht: f64,
    pub width_in: f64,
    pub height_in: f64,
    pub outline_w_in: f64,
    pub outline_h_in: f64,
    pub label: Option<text::TextLabel>,
    pub xlabel: Option<text::TextLabel>,
    #[allow(
        dead_code,
        reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs"
    )]
    pub xlabel_set: bool,
    pub poly: Option<PolyInfo>,
    pub record: Option<shape::Field>,
    pub shape_kind: Option<ShapeKind>,
    #[allow(
        dead_code,
        reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs"
    )]
    pub showboxes: u8,
    pub has_port: bool,
    pub vertices: Option<Vec<(f64, f64)>>,
    pub record_rects: Option<Vec<((f64, f64), (f64, f64))>>,
}
#[derive(Clone)]
pub(crate) struct EdgeRow {
    pub label: Option<text::TextLabel>,
    #[allow(
        dead_code,
        reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs"
    )]
    pub label_set: bool,
    pub label_ontop: bool,
    pub xlabel: Option<text::TextLabel>,
    #[allow(
        dead_code,
        reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs"
    )]
    pub xlabel_set: bool,
    pub head_label: Option<text::TextLabel>,
    pub head_label_set: bool,
    pub tail_label: Option<text::TextLabel>,
    pub tail_label_set: bool,
    pub tail_port: Port,
    pub head_port: Port,
}
#[derive(Default)]
pub(crate) struct Tables {
    pub has_labels: u8,
    pub nodes: Vec<NodeRow>,
    pub edges: Vec<EdgeRow>,
}
fn common_init_node(
    g: &Graph,
    id: NodeId,
    rows: &mut Tables,
    diag: &mut Diagnostics,
) -> Result<(), LayoutFailure> {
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
    let shape_name = text::late_nnstring_node(g, id, "shape", "ellipse");
    let shape_name = shape::effective_shape_name(g, id, &shape_name);
    let font = text::node_font(g, id);
    let raw_label = g.node_attr(id, "label").unwrap_or("").to_string();
    let mut label = make_node_label(g, id, &font, &raw_label, &shape_name, diag);
    if g.attr_def(&[], AttrCat::Node, "xlabel").is_some()
        && !g.node_attr(id, "xlabel").unwrap_or("").is_empty()
    {
        rows.has_labels |= crate::cgraph::model::has_labels::NODE_XLABEL;
        let raw_x = g.node_attr(id, "xlabel").unwrap_or("").to_string();
        let mut xl_diag = shape::html::HtmlDiag::new(false);
        let xl = text::make_node_xlabel(g, id, &font, &raw_x, Some(&label.text), &mut xl_diag);
        rows.nodes[id].xlabel = Some(xl);
    }
    rows.nodes[id].showboxes =
        text::late_int_node(g, id, "showboxes", 0, 0).clamp(0, u8::MAX as i64) as u8;
    let (fw, fh, kind, poly, record) = match shape::bind_shape(&shape_name) {
        None => {
            let (w, h, root_field, bad) = shape::init_record(g, id, &label, &label.text);
            if bad {
                diag.record(DiagLevel::Err, format!("bad label format {}\n", label.text));
            }
            let mut leaves: Vec<((f64, f64), (f64, f64))> = Vec::new();
            fn collect(f: &shape::Field, out: &mut Vec<((f64, f64), (f64, f64))>) {
                if f.n_flds == 0 {
                    out.push(f.b);
                }
                for i in 0..f.n_flds {
                    collect(&f.fld[i], out);
                }
            }
            collect(&root_field, &mut leaves);
            rows.nodes[id].record_rects = Some(leaves);
            (w, h, Some(ShapeKind::Record), None, Some(root_field))
        }
        Some(shape::ShapeBind::GeometryOnly("point", _t, _d)) => {
            let info = shape::point_init(g, id);
            (
                info.final_width,
                info.final_height,
                Some(ShapeKind::Point),
                Some(info),
                None,
            )
        }
        Some(shape::ShapeBind::GeometryOnly(_name, template, desc)) => {
            let (info, space) =
                shape::poly_init_desc(g, id, &template, desc, &label, width, height);
            label.space = space;
            (
                info.final_width,
                info.final_height,
                Some(ShapeKind::Poly),
                Some(info),
                None,
            )
        }
        Some(shape::ShapeBind::Matched(_bound, template)) => {
            let (info, space) = shape::poly_init(g, id, &template, &label, width, height);
            label.space = space;
            (
                info.final_width,
                info.final_height,
                Some(ShapeKind::Poly),
                Some(info),
                None,
            )
        }
        Some(shape::ShapeBind::Epsf) => {
            let init = crate::common::epsf::init(g, id);
            for w in &init.warnings {
                diag.record(DiagLevel::Warn, w.clone());
            }
            let (w, h) = init.size.unwrap_or((width, height));
            (w, h, Some(ShapeKind::Epsf), None, None)
        }
        Some(shape::ShapeBind::Unknown) => {
            let template: PolyTemplate = shape::bind_box_template();
            let (info, space) = shape::poly_init(g, id, &template, &label, width, height);
            label.space = space;
            (
                info.final_width,
                info.final_height,
                Some(ShapeKind::Poly),
                Some(info),
                None,
            )
        }
    };
    let (ow, oh) = match poly.as_ref() {
        Some(info) if info.fixedshape => (
            label.dimen.0.max(info.outline.0) / shape::POINTS_PER_INCH,
            label.dimen.1.max(info.outline.1) / shape::POINTS_PER_INCH,
        ),
        Some(info) => (
            info.outline.0 / shape::POINTS_PER_INCH,
            info.outline.1 / shape::POINTS_PER_INCH,
        ),
        None => (0.0, 0.0),
    };
    let row = &mut rows.nodes[id];
    row.label = Some(label);
    row.width_in = fw;
    row.height_in = fh;
    row.outline_w_in = ow;
    row.outline_h_in = oh;
    row.poly = poly;
    row.record = record;
    row.shape_kind = kind;
    let (lw, rw, ht) = shape::gv_nodesize(fw, fh);
    row.lw = lw;
    row.rw = rw;
    row.ht = ht;
    Ok(())
}
fn make_node_label(
    g: &Graph,
    id: NodeId,
    font: &text::FontInfo,
    raw: &str,
    shape_name: &str,
    diag: &mut Diagnostics,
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
        let mut html_diag = shape::html::HtmlDiag::new(true);
        let parse_rv = shape::html::parse(raw, shape::html::charset_to_str(g), &mut html_diag);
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
                if html_diag.raised() {
                    html_diag.prev(&format!("in label of node {}\n", g.node(id).name));
                }
            }
            None => {
                label.html = false;
                label.text = raw.to_string();
                html_diag.prev(&format!("in label of node {}\n", g.node(id).name));
            }
        }
        if html_diag.error {
            diag.record_count_only(DiagLevel::Err);
        }
    } else if is_record {
        label.text = raw.to_string();
    } else {
        label = text::make_plain_label(g, id, font, raw, true, None);
    }
    label
}
fn chk_port_value(g: &Graph, id: NodeId, rows: &Tables, raw: &str) -> Port {
    let (portname, compass, _name) = shape::chk_port(raw);
    let lw = rows.nodes[id].lw;
    let ht = rows.nodes[id].ht;
    let node_box = ((-lw, -ht / 2.0), (lw, ht / 2.0));
    if rows.nodes[id].shape_kind == Some(ShapeKind::Record) {
        let root = rows.nodes[id].record.clone().unwrap_or_default();
        return shape::record_port(&root, portname, compass, 0).0;
    }
    let rankdir = 0u8;
    let label = rows.nodes[id].label.clone().unwrap_or_default();
    let _ = &label;
    let shape_name = text::late_nnstring_node(g, id, "shape", "ellipse");
    let is_box = matches!(shape_name.as_str(), "box" | "rect" | "rectangle");
    let bind = shape::bind_shape(&shape_name);
    if matches!(bind, Some(shape::ShapeBind::GeometryOnly("point", _, _))) {
        let Some(info) = rows.nodes[id].poly.clone() else {
            return Port::center();
        };
        let pw = shape::node_penwidth(g, id);
        let inside = move |p: shape::Pt| shape::point_inside(&info, pw, rankdir, p);
        let ports = shape::ShapePorts::Poly {
            is_box,
            inside: &inside,
        };
        return ports.port(portname, compass, node_box, rankdir);
    }
    let Some(info) = rows.nodes[id].poly.clone() else {
        return Port::center();
    };
    let _ = bind;
    let dims = shape::NodeDims {
        width: info.final_width,
        height: info.final_height,
        outline_width: info.outline.0 / shape::POINTS_PER_INCH,
        outline_height: info.outline.1 / shape::POINTS_PER_INCH,
        lw,
        rw: rows.nodes[id].rw,
        ht,
        penwidth: shape::node_penwidth(g, id),
        flipped: false,
    };
    let inside: Box<dyn Fn(shape::Pt) -> bool> = if shape_name == "star" {
        let pw = shape::node_penwidth(g, id);
        Box::new(move |p: shape::Pt| shape::star_inside(&info, pw, rankdir, p))
    } else {
        let dims_ref = &dims;
        Box::new(move |p: shape::Pt| shape::poly_inside_rankdir(&info, dims_ref, None, p, rankdir))
    };
    let inside = &*inside;
    let is_html =
        g.node(id).attrs.is_html("label") && !g.node_attr(id, "label").unwrap_or("").is_empty();
    if is_html {
        if let Some(shape::html::Label::Tbl(tbl)) = rows.nodes[id]
            .label
            .as_ref()
            .and_then(|l| l.html_label.as_ref())
        {
            let tbl = tbl.clone();
            let ports = shape::ShapePorts::HtmlTable {
                tbl: &tbl,
                is_box,
                inside,
            };
            return ports.port(portname, compass, node_box, rankdir);
        }
    }
    let ports = shape::ShapePorts::Poly { is_box, inside };
    ports.port(portname, compass, node_box, rankdir)
}
fn common_init_edge(g: &Graph, i: usize, rows: &mut Tables, diag: &mut Diagnostics) {
    let e: &Edge = &g.edges[i];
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
    let declared = g.attr_def(&[], AttrCat::Edge, "label").is_some();
    let raw = e.attrs.get("label").unwrap_or("");
    let mut label = None;
    if declared && !raw.is_empty() {
        let font = init_font_edge_attr();
        let l = make_edge_label_loud(g, i, &font, raw, None, "label", diag);
        rows.has_labels |= crate::cgraph::model::has_labels::EDGE_LABEL;
        let lf = g.edges[i]
            .attrs
            .get("labelfloat")
            .map(str::to_string)
            .unwrap_or_else(|| "false".to_string());
        rows.edges[i].label_ontop = crate::common::map_bool(&lf);
        label = Some(l);
        fi = Some(font);
    }
    if g.attr_def(&[], AttrCat::Edge, "xlabel").is_some()
        && !e.attrs.get("xlabel").unwrap_or("").is_empty()
    {
        let font = fi.get_or_insert_with(init_font_edge_attr);
        rows.has_labels |= crate::cgraph::model::has_labels::EDGE_XLABEL;
        let raw_x = e.attrs.get("xlabel").unwrap_or("");
        let xl = make_edge_label_loud(
            g,
            i,
            font,
            raw_x,
            label.as_ref().map(|l| l.text.as_str()),
            "xlabel",
            diag,
        );
        rows.edges[i].xlabel = Some(xl);
    }
    if g.attr_def(&[], AttrCat::Edge, "headlabel").is_some()
        && !e.attrs.get("headlabel").unwrap_or("").is_empty()
    {
        lfi = Some(init_font_label_edge_attr(&fi));
        rows.has_labels |= crate::cgraph::model::has_labels::HEAD_LABEL;
        let raw_h = e.attrs.get("headlabel").unwrap_or("");
        let l = make_edge_label_loud(
            g,
            i,
            lfi.as_ref().unwrap(),
            raw_h,
            label.as_ref().map(|l| l.text.as_str()),
            "headlabel",
            diag,
        );
        rows.edges[i].head_label = Some(l);
    }
    if g.attr_def(&[], AttrCat::Edge, "taillabel").is_some()
        && !e.attrs.get("taillabel").unwrap_or("").is_empty()
    {
        let lfi = lfi.get_or_insert_with(|| init_font_label_edge_attr(&fi));
        rows.has_labels |= crate::cgraph::model::has_labels::TAIL_LABEL;
        let raw_t = e.attrs.get("taillabel").unwrap_or("");
        let l = make_edge_label_loud(
            g,
            i,
            lfi,
            raw_t,
            label.as_ref().map(|l| l.text.as_str()),
            "taillabel",
            diag,
        );
        rows.edges[i].tail_label = Some(l);
    }
    for (attr, is_tail) in [("tailport", true), ("headport", false)] {
        let s: &str = g.edges[i].attrs.get(attr).unwrap_or("");
        let endpoint = if is_tail { e.tail } else { e.head };
        if !s.is_empty() {
            rows.nodes[endpoint].has_port = true;
        }
        let mut port = chk_port_value(g, endpoint, rows, s);
        port.name = Some(shape::chk_port(s).2.to_string());
        let clip_attr = if is_tail { "tailclip" } else { "headclip" };
        let declared_c = g.attr_def(&[], AttrCat::Edge, clip_attr).is_some();
        if declared_c {
            let v = g.edges[i].attrs.get(clip_attr).unwrap_or("true");
            if !crate::common::map_bool(v) {
                port.clip = false;
            }
        }
        if is_tail {
            rows.edges[i].tail_port = port;
        } else {
            rows.edges[i].head_port = port;
        }
    }
    rows.edges[i].label = label;
}
fn make_edge_label_loud(
    g: &Graph,
    i: usize,
    font: &text::FontInfo,
    raw: &str,
    main: Option<&str>,
    attr: &str,
    diag: &mut Diagnostics,
) -> text::TextLabel {
    let mut html_diag = shape::html::HtmlDiag::new(true);
    let e = &g.edges[i];
    let label = text::make_edge_label_named(g, e, font, raw, main, attr, &mut html_diag);
    if html_diag.error {
        diag.record_count_only(DiagLevel::Err);
    }
    label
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
pub(crate) fn twopi_init_node_edge(
    g: &Graph,
    diag: &mut Diagnostics,
) -> Result<(Tables, Vec<String>), LayoutFailure> {
    let n_nodes = g.iter_nodes().count();
    let mut rows = Tables {
        has_labels: 0,
        nodes: (0..n_nodes).map_collect(|_| NodeRow::default()),
        edges: (0..g.edges.len()).map_collect(|_| EdgeRow::default()),
    };
    for id in 0..n_nodes {
        common_init_node(g, id, &mut rows, diag)?;
    }
    for i in super::per_tail_edge_walk(g) {
        common_init_edge(g, i, &mut rows, diag);
    }
    let port_warnings = shape::collect_unrecognized_ports(g);
    Ok((rows, port_warnings))
}
impl Default for NodeRow {
    fn default() -> Self {
        NodeRow {
            coord: (0.0, 0.0),
            lw: 0.0,
            rw: 0.0,
            ht: 0.0,
            width_in: 0.0,
            height_in: 0.0,
            outline_w_in: 0.0,
            outline_h_in: 0.0,
            label: None,
            xlabel: None,
            xlabel_set: false,
            poly: None,
            record: None,
            shape_kind: None,
            showboxes: 0,
            has_port: false,
            vertices: None,
            record_rects: None,
        }
    }
}
impl Default for EdgeRow {
    fn default() -> Self {
        EdgeRow {
            label: None,
            label_set: false,
            label_ontop: false,
            xlabel: None,
            xlabel_set: false,
            head_label: None,
            head_label_set: false,
            tail_label: None,
            tail_label_set: false,
            tail_port: Port::center(),
            head_port: Port::center(),
        }
    }
}
use crate::common::iter::IteratorExt as _;
