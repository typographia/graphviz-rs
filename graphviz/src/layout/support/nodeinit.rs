//! `common_init_node` (utils.c:427-454) — the neato family's per-node init
use crate::cgraph::model::{AttrCat, Graph, NodeId};
use crate::common::shape::{self, text};
use crate::layout::{DiagLevel, Diagnostics};
pub struct CommonInit {
    pub label: text::TextLabel,
    pub xlabel: Option<text::TextLabel>,
    pub poly_w: f64,
    pub poly_h: f64,
    pub poly: Option<shape::PolyInfo>,
    pub record: Option<shape::Field>,
    pub lw: f64,
    pub rw: f64,
    pub ht: f64,
    pub outline: (f64, f64),
}
thread_local! { static SILENT_INIT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; }
pub struct SilentGuard(());
impl SilentGuard {
    pub fn new() -> Self {
        SILENT_INIT.with(|s| s.set(s.get() + 1));
        SilentGuard(())
    }
}
impl Default for SilentGuard {
    fn default() -> Self {
        Self::new()
    }
}
impl Drop for SilentGuard {
    fn drop(&mut self) {
        SILENT_INIT.with(|s| s.set(s.get() - 1));
    }
}
fn silent() -> bool {
    SILENT_INIT.with(|s| s.get() != 0)
}
pub fn common_init_node(
    g: &mut Graph,
    id: NodeId,
    diag: &mut Diagnostics,
    shape_override: Option<&str>,
) -> CommonInit {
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
    let shape_name = match shape_override {
        Some(s) => s.to_string(),
        None => text::late_nnstring_node(g, id, "shape", "ellipse"),
    };
    let shape_name = shape::effective_shape_name(g, id, &shape_name);
    let font = text::node_font(g, id);
    let raw_label = g.node_attr(id, "label").unwrap_or("").to_string();
    let mut label = text::TextLabel {
        fontsize: font.size,
        fontname: font.name.clone(),
        fontcolor: font.color.clone(),
        ..text::TextLabel::default()
    };
    let is_html = g.node(id).attrs.is_html("label") && !raw_label.is_empty();
    if is_html {
        let mut html_diag = shape::html::HtmlDiag::new(!silent());
        match shape::html::parse(&raw_label, shape::html::charset_to_str(g), &mut html_diag) {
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
                label.text.clone_from(&raw_label);
                if matches!(label.html_label, Some(shape::html::Label::Tbl(_))) {
                    label.text = "<TABLE>".to_string();
                }
                if html_diag.raised() {
                    html_diag.prev(&format!("in label of node {}\n", g.node(id).name));
                }
            }
            None => {
                label.html = false;
                label.text.clone_from(&raw_label);
                html_diag.prev(&format!("in label of node {}\n", g.node(id).name));
            }
        }
        if html_diag.error {
            diag.record_count_only(DiagLevel::Err);
        }
    } else {
        label = text::make_plain_label(g, id, &font, &raw_label, true, None);
    }
    let mut xlabel = None;
    if g.attr_def(&[], AttrCat::Node, "xlabel").is_some()
        && !g.node_attr(id, "xlabel").unwrap_or("").is_empty()
    {
        g.layout.has_labels |= crate::cgraph::model::has_labels::NODE_XLABEL;
        let raw_x = g.node_attr(id, "xlabel").unwrap_or("").to_string();
        let mut xl_diag = crate::common::shape::html::HtmlDiag::new(!silent());
        xlabel = Some(text::make_node_xlabel(
            g,
            id,
            &font,
            &raw_x,
            Some(&label.text),
            &mut xl_diag,
        ));
        if xl_diag.error {
            diag.record_count_only(DiagLevel::Err);
        }
    }
    let is_record = shape_name == "record" || shape_name == "Mrecord";
    let (poly_w, poly_h, poly, record, outline) = if is_record {
        let (w, h, field, bad) = shape::init_record(g, id, &label, &label.text);
        if bad {
            if !silent() {
                crate::common::err_stderr(&format!("bad label format {}\n", label.text));
            }
            diag.record_count_only(DiagLevel::Err);
        }
        (w, h, None, Some(field), (0.0, 0.0))
    } else if let Some(shape::ShapeBind::GeometryOnly("point", _, _)) =
        shape::bind_shape(&shape_name)
    {
        let info = shape::point_init(g, id);
        let outline = info.outline;
        (
            info.final_width,
            info.final_height,
            Some(info),
            None,
            outline,
        )
    } else if matches!(shape::bind_shape(&shape_name), Some(shape::ShapeBind::Epsf)) {
        let init = crate::common::epsf::init(g, id);
        for w in &init.warnings {
            diag.record(DiagLevel::Warn, w.clone());
        }
        let (w, h) = init.size.unwrap_or((width, height));
        (w, h, None, None, (0.0, 0.0))
    } else {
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
        let (template, desc) = match shape::bind_shape(&shape_name) {
            Some(shape::ShapeBind::Matched(_bound, template)) => (template, shape::PolyDesc::None),
            Some(shape::ShapeBind::GeometryOnly(_, template, desc)) => (template, desc),
            Some(shape::ShapeBind::Unknown) => {
                if shape::user_shape_first_bind(&shape_name) {
                    diag.record(
                        crate::layout::DiagLevel::Warn,
                        format!("using box for unknown shape {shape_name}\n"),
                    );
                }
                (shape::bind_box_template(), shape::PolyDesc::None)
            }
            _ => (shape::bind_box_template(), shape::PolyDesc::None),
        };
        let (info, _space) = shape::poly_init_desc(g, id, &template, desc, &label, width, height);
        let outline = info.outline;
        (
            info.final_width,
            info.final_height,
            Some(info),
            None,
            outline,
        )
    };
    let lw = crate::common::shape::POINTS_PER_INCH * poly_w / 2.0;
    let rw = lw;
    let ht = crate::common::shape::POINTS_PER_INCH * poly_h;
    CommonInit {
        label,
        xlabel,
        poly_w,
        poly_h,
        poly,
        record,
        lw,
        rw,
        ht,
        outline,
    }
}
pub fn common_init_edge_labels(
    g: &Graph,
    ei: usize,
) -> (Option<text::TextLabel>, Option<text::TextLabel>) {
    let font = text::FontInfo {
        size: edge_late_double(g, ei, "fontsize", 14.0, 1.0),
        name: edge_late_nnstring(g, ei, "fontname", "Times-Roman"),
        color: edge_late_nnstring(g, ei, "fontcolor", "black"),
    };
    let label = edge_label_of(g, ei, "label", &font, None);
    let xlabel = if g.attr_def(&[], AttrCat::Edge, "xlabel").is_some() {
        edge_label_of(
            g,
            ei,
            "xlabel",
            &font,
            label.as_ref().map(|l| l.text.as_str()),
        )
    } else {
        None
    };
    (label, xlabel)
}
fn edge_late_double(g: &Graph, ei: usize, name: &str, dflt: f64, min: f64) -> f64 {
    if g.attr_def(&[], AttrCat::Edge, name).is_none() {
        return dflt;
    }
    match g.edges[ei].attrs.get(name) {
        Some(raw) if !raw.is_empty() => match crate::common::strconv::c_strtod(raw) {
            Some((v, _)) if v < min => min,
            Some((v, _)) => v,
            None => dflt,
        },
        _ => dflt,
    }
}
fn edge_late_nnstring(g: &Graph, ei: usize, name: &str, dflt: &str) -> String {
    match g.edges[ei].attrs.get(name) {
        Some(raw) if !raw.is_empty() => raw.to_string(),
        _ => dflt.to_string(),
    }
}
pub fn edge_has_label_record(g: &Graph, ei: usize, name: &str) -> bool {
    g.attr_def(&[], AttrCat::Edge, name).is_some()
        && g.edges[ei].attrs.get(name).is_some_and(|r| !r.is_empty())
}
fn edge_label_of(
    g: &Graph,
    ei: usize,
    name: &str,
    font: &text::FontInfo,
    main: Option<&str>,
) -> Option<text::TextLabel> {
    g.attr_def(&[], AttrCat::Edge, name)?;
    let raw = g.edges[ei].attrs.get(name).filter(|r| !r.is_empty())?;
    if g.edges[ei].attrs.is_html(name) {
        let mut diag = shape::html::HtmlDiag::new(false);
        Some(text::make_edge_label_named(
            g,
            &g.edges[ei],
            font,
            raw,
            main,
            name,
            &mut diag,
        ))
    } else {
        Some(text::make_plain_label(
            g,
            g.edges[ei].tail,
            font,
            raw,
            false,
            None,
        ))
    }
}
pub fn common_init_edge_records(
    g: &Graph,
    i: usize,
    diag: &mut Diagnostics,
) -> (
    Option<text::TextLabel>,
    Option<text::TextLabel>,
    Option<text::TextLabel>,
    Option<text::TextLabel>,
    u8,
) {
    let e = &g.edges[i];
    let init_font_edge_attr = || text::FontInfo {
        size: edge_late_double(g, i, "fontsize", 14.0, 1.0),
        name: edge_late_nnstring(g, i, "fontname", "Times-Roman"),
        color: edge_late_nnstring(g, i, "fontcolor", "black"),
    };
    let init_font_label_edge_attr = |fi: Option<&text::FontInfo>| {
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
    let mut loud = |font: &text::FontInfo, raw: &str, main: Option<&str>, attr: &str| {
        let mut html_diag = shape::html::HtmlDiag::new(true);
        let label = text::make_edge_label_named(g, e, font, raw, main, attr, &mut html_diag);
        if html_diag.error {
            diag.record_count_only(DiagLevel::Err);
        }
        label
    };
    let mut fi: Option<text::FontInfo> = None;
    let mut lfi: Option<text::FontInfo> = None;
    let mut bits: u8 = 0;
    let mut label = None;
    {
        let declared = g.attr_def(&[], AttrCat::Edge, "label").is_some();
        let raw = e.attrs.get("label").unwrap_or("").to_string();
        if declared && !raw.is_empty() {
            let font = init_font_edge_attr();
            bits |= crate::cgraph::model::has_labels::EDGE_LABEL;
            label = Some(loud(&font, &raw, None, "label"));
            fi = Some(font);
        }
    }
    let mut xlabel = None;
    {
        let declared = g.attr_def(&[], AttrCat::Edge, "xlabel").is_some();
        let raw = e.attrs.get("xlabel").unwrap_or("").to_string();
        if declared && !raw.is_empty() {
            let font = fi.get_or_insert_with(init_font_edge_attr).clone();
            bits |= crate::cgraph::model::has_labels::EDGE_XLABEL;
            xlabel = Some(loud(
                &font,
                &raw,
                label.as_ref().map(|l| l.text.as_str()),
                "xlabel",
            ));
        }
    }
    let mut head = None;
    {
        let declared = g.attr_def(&[], AttrCat::Edge, "headlabel").is_some();
        let raw = e.attrs.get("headlabel").unwrap_or("").to_string();
        if declared && !raw.is_empty() {
            let f = init_font_label_edge_attr(fi.as_ref());
            bits |= crate::cgraph::model::has_labels::HEAD_LABEL;
            head = Some(loud(
                &f,
                &raw,
                label.as_ref().map(|l| l.text.as_str()),
                "headlabel",
            ));
            lfi = Some(f);
        }
    }
    let mut tail = None;
    {
        let declared = g.attr_def(&[], AttrCat::Edge, "taillabel").is_some();
        let raw = e.attrs.get("taillabel").unwrap_or("").to_string();
        if declared && !raw.is_empty() {
            let f = match lfi {
                Some(ref f) => f.clone(),
                None => init_font_label_edge_attr(fi.as_ref()),
            };
            bits |= crate::cgraph::model::has_labels::TAIL_LABEL;
            tail = Some(loud(
                &f,
                &raw,
                label.as_ref().map(|l| l.text.as_str()),
                "taillabel",
            ));
        }
    }
    (label, xlabel, head, tail, bits)
}
#[derive(Clone, Default)]
pub struct EdgeLabelRecords {
    pub label: Option<text::TextLabel>,
    pub xlabel: Option<text::TextLabel>,
    pub head: Option<text::TextLabel>,
    pub tail: Option<text::TextLabel>,
    pub bits: u8,
}
pub fn init_edges(g: &Graph, diag: &mut Diagnostics) -> Vec<EdgeLabelRecords> {
    let mut walk = crate::common::shape::PortWalk::new(g);
    let mut out: Vec<EdgeLabelRecords> =
        (0..g.edges.len()).map_collect(|_| EdgeLabelRecords::default());
    diag.flush_stderr_keep_level();
    for ei in crate::common::shape::out_edge_walk(g) {
        let (label, xlabel, head, tail, bits) = common_init_edge_records(g, ei, diag);
        out[ei] = EdgeLabelRecords {
            label,
            xlabel,
            head,
            tail,
            bits,
        };
        for text in walk.edge(g, ei) {
            crate::common::warn_stderr(&format!("{text}\n"));
        }
    }
    out
}
use crate::common::iter::IteratorExt as _;
