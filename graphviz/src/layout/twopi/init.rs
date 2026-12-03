//! The twopi init half — `twopi_init_node_edge`'s `neato_init_node` /
//! `twopi_init_edge` slice (twopiinit.c:34-53) over the engine's own
//! tables: `common_init_node` (utils.c:427-455 — the attribute widths, the
//! label record, the xlabel, the shape `initfn`) and `common_init_edge`
//! (utils.c:509-568 — the four label records, then `chkPort`'s two ports).
//! The shape/port glue mirrors the dot engine's (dotinit.rs) with the
//! neato family's fixed geometry: `GD_flip = 0` for twopi
//! (gvlayout_neato_layout.c:100-102 sets `neatogen_features = {0}`, so
//! `LAYOUT_USES_RANKDIR` is unset and rankdir never flips this engine —
//! joint spec header), and `rankdir` reads 0 with it.
//!
//! `ED_factor = late_double(e, E_weight, 1.0, 0.0)` (twopiinit.c:31) is
//! the inert store (spec `EdFactorIsInert`: written, never read — the
//! consumers are all neato/fdp solver paths); no port surface, recorded
//! here.  `GD_neato_nlist` (twopiinit.c:42) is likewise never read on
//! this pipeline (twopi_cleanup_graph frees it — memory only), and the
//! `free(ND_alg(first))` sites (:113-115/:137-141) have no Rust surface
//! (the rows drop with the engine).

use crate::cgraph::model::{AttrCat, Edge, Graph, NodeId};
use crate::common::shape::{self, text, PolyInfo, PolyTemplate, Port};
use crate::layout::{DiagLevel, Diagnostics, LayoutFailure};

/// `shapeOf(n)` (shapes.c:1908-1925) reduced to `makeObstacle`'s switch
/// (neatosplines.c:281-466): the initfn comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ShapeKind {
    /// `poly_init` (poly/star/cylinder + the unknown-shape box fallback)
    Poly,
    /// `point_init`
    Point,
    /// `record_init`
    Record,
    /// `epsf_init`
    Epsf,
}

/// The engine's per-node row — the `Agnodeinfo_t` slice this pipeline
/// reads, plus the shape view `makeObstacle` and the emit rows need.
#[derive(Clone)]
pub(crate) struct NodeRow {
    /// `ND_pos(n)[0..2]` — the placed coordinate (points).
    pub coord: (f64, f64),
    /// `ND_lw/ND_rw/ND_ht` (points) — `gv_nodesize(n, false)` on the
    /// shape-fitted pair (twopiinit.c:46; `GD_flip = 0`).
    pub lw: f64,
    pub rw: f64,
    pub ht: f64,
    /// `ND_width/ND_height` (inches) — post-`initfn` (poly_init stores
    /// them back, shapes.c:2376/:2381).  `-Tplain`'s width/height fields
    /// (output.c:161-162).
    pub width_in: f64,
    pub height_in: f64,
    /// `ND_outline_width/ND_outline_height` (inches) — `PS2INCH` of
    /// poly_init's outline_bb (shapes.c:2379-2384); `makeObstacle`'s
    /// ellipse arm reads them (neatosplines.c:437-438).
    pub outline_w_in: f64,
    pub outline_h_in: f64,
    /// `ND_label(n)`.
    pub label: Option<text::TextLabel>,
    /// `ND_xlabel(n)` — the record only; the `set` bit rides
    /// [`Self::xlabel_set`] (addXLabels sets it in the post pass; the
    /// spline stage never reads it — the model row
    /// `Layout::node_xlabel_pos` carries the emit surface).
    pub xlabel: Option<text::TextLabel>,
    #[allow(dead_code, reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs")]
    pub xlabel_set: bool,
    /// `ND_shape_info(n)` for SH_POLY/SH_POINT.
    pub poly: Option<PolyInfo>,
    /// `ND_shape_info(n)` for SH_RECORD — the parsed field tree root.
    pub record: Option<shape::Field>,
    pub shape_kind: Option<ShapeKind>,
    /// `ND_showboxes(n)` — nothing in this pipeline reads it; the store
    /// is C's.
    #[allow(dead_code, reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs")]
    pub showboxes: u8,
    /// `ND_has_port(n)` — set when an endpoint names this node in a
    /// tailport/headport (utils.c:552-556/:560-564).
    pub has_port: bool,
    /// the `vertices` attach row's polygon (`N_vertices` declared only —
    /// output.c:320 reads the declared sym).
    pub vertices: Option<Vec<(f64, f64)>>,
    /// the `rects` attach row's record leaf boxes (output.c:213-224).
    pub record_rects: Option<Vec<((f64, f64), (f64, f64))>>,
}

/// The engine's per-edge row — the `Agedgeinfo_t` slice this pipeline
/// reads.
#[derive(Clone)]
pub(crate) struct EdgeRow {
    /// `ED_label(e)` + its `set` bit (the routers set it, splines.c).
    pub label: Option<text::TextLabel>,
    #[allow(dead_code, reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs")]
    pub label_set: bool,
    /// `ED_label_ontop(e)` — `mapbool(late_string(e, E_label_float,
    /// "false"))` (utils.c:517).
    pub label_ontop: bool,
    pub xlabel: Option<text::TextLabel>,
    #[allow(dead_code, reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs")]
    pub xlabel_set: bool,
    pub head_label: Option<text::TextLabel>,
    pub head_label_set: bool,
    pub tail_label: Option<text::TextLabel>,
    pub tail_label_set: bool,
    /// `ED_tail_port(e)` / `ED_head_port(e)` (chkPort, utils.c:558/:566).
    pub tail_port: Port,
    pub head_port: Port,
}

/// The rows `twopi_init_node_edge` fills.  `has_labels` is C's
/// `GD_has_labels(g->root)` (`u8` bits, const.h:167-172) — merged onto
/// `g.layout.has_labels` when the engine finishes.
#[derive(Default)]
pub(crate) struct Tables {
    pub has_labels: u8,
    pub nodes: Vec<NodeRow>,
    pub edges: Vec<EdgeRow>,
}

/// `neato_init_node`'s `common_init_node` slice (utils.c:427-455) for one
/// node, into `rows`.  Mirrors the dot engine's (dotinit.rs
/// `common_init_node`): the html/plain/record `make_label` split, the
/// xlabel record, the shape `initfn` sizing.
fn common_init_node(
    g: &Graph,
    id: NodeId,
    rows: &mut Tables,
    diag: &mut Diagnostics,
) -> Result<(), LayoutFailure> {
    // utils.c:429-432 — the attribute widths
    let width =
        text::late_double_node(g, id, "width", shape::DEFAULT_NODE_WIDTH, shape::MIN_NODE_WIDTH);
    let height = text::late_double_node(
        g,
        id,
        "height",
        shape::DEFAULT_NODE_HEIGHT,
        shape::MIN_NODE_HEIGHT,
    );
    // utils.c:433 — bind_shape(late_nnstring(n, N_shape, DEFAULT_NODESHAPE))
    let shape_name = text::late_nnstring_node(g, id, "shape", "ellipse");
    // bind_shape's `shapefile` rewrite (shapes.c:3975-3979)
    let shape_name = shape::effective_shape_name(g, id, &shape_name);
    // utils.c:434-442 — make_label(..., shapeOf(n) == SH_RECORD, fi…)
    let font = text::node_font(g, id);
    let raw_label = g.node_attr(id, "label").unwrap_or("").to_string();
    let mut label = make_node_label(g, id, &font, &raw_label, &shape_name, diag);
    // utils.c:443-447 — the xlabel record + the NODE_XLABEL bit
    if g.attr_def(&[], AttrCat::Node, "xlabel").is_some()
        && !g.node_attr(id, "xlabel").unwrap_or("").is_empty()
    {
        rows.has_labels |= crate::cgraph::model::has_labels::NODE_XLABEL;
        let raw_x = g.node_attr(id, "xlabel").unwrap_or("").to_string();
        // `make_label(n, str, aghtmlstr(str), false, fi…)` — both arms;
        // `\L` reads the just-made main label (utils.c:441 assigns ND_label
        // before :443-447 reads the xlabel)
        let mut xl_diag = shape::html::HtmlDiag::new(false);
        let xl = text::make_node_xlabel(
            g,
            id,
            &font,
            &raw_x,
            Some(&label.text),
            &mut xl_diag,
        );
        rows.nodes[id].xlabel = Some(xl);
    }
    // utils.c:449-451 — ND_showboxes
    rows.nodes[id].showboxes =
        text::late_int_node(g, id, "showboxes", 0, 0).clamp(0, u8::MAX as i64) as u8;
    // utils.c:453 — ND_shape(n)->fns->initfn(n): the shape sizing
    let (fw, fh, kind, poly, record) = match shape::bind_shape(&shape_name) {
        // record/Mrecord: record_init (shapes.c)
        None => {
            let (w, h, root_field, bad) = shape::init_record(g, id, &label, &label.text);
            if bad {
                // shapes.c:3682 - record_init's agerrorf("bad label format %s\n")
                diag.record(DiagLevel::Err, format!("bad label format {}\n", label.text));
            }
            // the leaf boxes (output.c:213-224's `rects` attach rows)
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
        // epsf_fns.initfn = epsf_init (psusershape.c:100-120): the size is
        // the file's bounding box; a failure keeps the attributes.  No poly
        // and no outline.
        Some(shape::ShapeBind::Epsf) => {
            let init = crate::common::epsf::init(g, id);
            for w in &init.warnings {
                diag.record(DiagLevel::Warn, w.clone());
            }
            let (w, h) = init.size.unwrap_or((width, height));
            (w, h, Some(ShapeKind::Epsf), None, None)
        }
        // `user_shape`'s `Shapes[0]` box fallback (shapes.c:3961) — the
        // geometry half only (the render side owns the warning; the dot
        // engine's documented shape)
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
    // shapes.c:2374-2384 — ND_width/height (the stored-back pair, already
    // `PolyInfo::final_*`) and the outline pair (inches).  The fixedshape
    // arm folds the padded label dimen in (`fmax(dimen, …)`).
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
    // twopiinit.c:45-46 — ND_pos = gv_calloc(GD_ndim) + gv_nodesize(n,
    // GD_flip = false) (utils.c:1536-1547, the unflipped pair)
    let (lw, rw, ht) = shape::gv_nodesize(fw, fh);
    row.lw = lw;
    row.rw = rw;
    row.ht = ht;
    Ok(())
}

/// C `make_label` (labels.c:110-183) for a node — the html/plain/record
/// split (the dot engine's twin; the same C anchors, the same failed-parse
/// fatal arm).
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
                    // ND_label is not yet assigned at make_label time, so
                    // `\L` keeps its literal
                    subst: shape::html::SubstCtx::node(&g.name, &g.node(id).name),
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
                    shape::html::Label::Img(_) => (0.0, 0.0),
                };
                label.html = true;
                label.html_label = Some(parsed);
                label.dimen = dimen;
                // labels.c:150-151 / htmltable.c:1936-1938
                label.text = raw.to_string();
                if matches!(label.html_label, Some(shape::html::Label::Tbl(_))) {
                    label.text = "<TABLE>".to_string();
                }
                if html_diag.raised() {
                    html_diag.prev(&format!("in label of node {}\n", g.node(id).name));
                }
            }
            None => {
                // the rv==3 fatal arm: raw text, html off, zero spans
                label.html = false;
                label.text = raw.to_string();
                html_diag.prev(&format!("in label of node {}\n", g.node(id).name));
            }
        }
        if html_diag.error {
            diag.record_count_only(DiagLevel::Err);
        }
    } else if is_record {
        // labels.c:143-149 — the record text stays raw
        label.text = raw.to_string();
    } else {
        label = text::make_plain_label(g, id, font, raw, true, None);
    }
    label
}

/// `chkPort`'s value half (utils.c:487-505 via 558/:566) against the
/// endpoint's shape — the dot engine's [`crate::layout::dot::dotinit::
/// chk_port_value`] twin reading the engine's own rows, with the neato
/// family's fixed `rankdir = 0` / `flip = false`.
fn chk_port_value(g: &Graph, id: NodeId, rows: &Tables, raw: &str) -> Port {
    let (portname, compass, _name) = shape::chk_port(raw);
    // compassPort's `bp == NULL` box (shapes.c:2724-2731): C uses ND_lw on
    // BOTH sides — `b.UR.x = ND_lw(n); b.LL.x = -b.UR.x;` — NOT ND_rw,
    // even though the node spans -lw..+rw.  Unflipped (GD_flip = 0).
    let lw = rows.nodes[id].lw;
    let ht = rows.nodes[id].ht;
    let node_box = ((-lw, -ht / 2.0), (lw, ht / 2.0));
    if rows.nodes[id].shape_kind == Some(ShapeKind::Record) {
        // record_fns.portfn = record_port — the field parse this module's
        // common_init_node stored (ND_shape_info(n))
        let root = rows.nodes[id].record.clone().unwrap_or_default();
        return shape::record_port(&root, portname, compass, 0).0;
    }
    let rankdir = 0u8;
    let label = rows.nodes[id].label.clone().unwrap_or_default();
    let _ = &label;
    // the poly family's compass branch (shapes.c:2900-2917): IS_BOX(n)
    // takes the exact box corner, everything else aims with the shape's
    // insidefn — re-derived from the same attributes the node was sized
    // with.  Built before the html branch: a portname htmlPort does not
    // find falls to it (shapes.c:2901-2917).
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
    // star_fns.insidefn = star_inside (shapes.c:279); cylinder/poly run
    // poly_inside (shapes.c:287).
    let inside: Box<dyn Fn(shape::Pt) -> bool> = if shape_name == "star" {
        let pw = shape::node_penwidth(g, id);
        Box::new(move |p: shape::Pt| shape::star_inside(&info, pw, rankdir, p))
    } else {
        let dims_ref = &dims;
        Box::new(move |p: shape::Pt| {
            shape::poly_inside_rankdir(&info, dims_ref, None, p, rankdir)
        })
    };
    let inside = &*inside;
    // poly_port's htmlPort branch (shapes.c:2892): an HTML-like *table*
    let is_html = g.node(id).attrs.is_html("label")
        && !g.node_attr(id, "label").unwrap_or("").is_empty();
    if is_html {
        if let Some(shape::html::Label::Tbl(tbl)) =
            rows.nodes[id].label.as_ref().and_then(|l| l.html_label.as_ref())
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

/// `common_init_edge` (utils.c:509-568) for one edge, into `rows`.
fn common_init_edge(g: &Graph, i: usize, rows: &mut Tables, diag: &mut Diagnostics) {
    let e: &Edge = &g.edges[i];
    // `struct fontinfo fi/lfi` (utils.c:466-467): `fontname` NULL = unset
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
    // `E_label && (str = agxget(e, E_label)) && str[0]` (utils.c:510-518)
    let declared = g.attr_def(&[], AttrCat::Edge, "label").is_some();
    let raw = e.attrs.get("label").unwrap_or("");
    let mut label = None;
    if declared && !raw.is_empty() {
        let font = init_font_edge_attr();
        let l = make_edge_label_loud(g, i, &font, raw, None, "label", diag);
        rows.has_labels |= crate::cgraph::model::has_labels::EDGE_LABEL;
        // ED_label_ontop(e) = mapbool(late_string(e, E_label_float, "false"))
        let lf = g
            .edges[i]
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
        // utils.c:524-530 — compiled after ED_label is assigned, so `\L`
        // reads the main label's text when the edge carries one
        // (labels.c:322-325)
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
    // utils.c:545-568 — the ports.  `str = agget(e, TAIL_ID); if (!str)
    // str = ""; if (str && str[0]) ND_has_port(agtail(e)) = true;
    // ED_tail_port(e) = chkPort(...); if (noClip(e, E_tailclip))
    // ED_tail_port(e).clip = false;` — and the head side the same.
    for (attr, is_tail) in [("tailport", true), ("headport", false)] {
        let s: &str = g.edges[i].attrs.get(attr).unwrap_or("");
        let endpoint = if is_tail { e.tail } else { e.head };
        if !s.is_empty() {
            rows.nodes[endpoint].has_port = true;
        }
        let mut port = chk_port_value(g, endpoint, rows, s);
        // chkPort (utils.c:493-503): the post-colon part (or the whole
        // string) is the port name
        port.name = Some(shape::chk_port(s).2.to_string());
        // noClip (utils.c:575-582): `if (!sym ||
        // mapbool(late_string(e, sym, "true"))) return FALSE; return TRUE;`
        // — so `port.clip = false` iff the attr is declared AND
        // `mapbool(agxget(e, attr))` is false (mapbool("") = false, so a
        // declared-empty value unclips; the "true" fallback in
        // late_string only fires for a NULL attr).
        let clip_attr = if is_tail { "tailclip" } else { "headclip" };
        let declared_c = g.attr_def(&[], AttrCat::Edge, clip_attr).is_some();
        if declared_c {
            // agxget: the own value, else the declared default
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

/// `make_label` for an edge attribute (labels.c:110-183 via
/// [`text::make_edge_label_named`]) with the DEV-009 recorded-error wiring.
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

/// `late_double(e, attr, dflt, min)` (utils.c:56-70) over an edge image.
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

/// `late_nnstring(e, attr, dflt)` (utils.c:82-88) over an edge image.
fn edge_late_nnstring(g: &Graph, i: usize, name: &str, dflt: &str) -> String {
    if g.attr_def(&[], AttrCat::Edge, name).is_none() {
        return dflt.to_string();
    }
    match g.edges[i].attrs.get(name) {
        Some(raw) if !raw.is_empty() => raw.to_string(),
        _ => dflt.to_string(),
    }
}

/// `twopi_init_node_edge` (twopiinit.c:34-53): the rows arena (the
/// `gv_calloc`'d zeroed `rdata` is [`crate::layout::twopi::circle::Radial`]),
/// `neato_init_node` per node in creation order, then `twopi_init_edge` per
/// node per out-edge — the per-tail walk IS the C order (the arena alone is
/// creation order, not tail-grouped).  The `assert(n_nodes >= 0)`
/// (twopiinit.c:40) is a `Vec`-length tautology here.
///
/// Returns the rows and the `chkPort` diagnostics in C's stderr order (the
/// whole node pass first, then the edge pass's warnings — the nop path's
/// collected shape; the html edge-label *errors* interleave before their
/// edge's own ports in C, a doubly-pathological corner the W2 close parked
/// as AD-1 and this engine does not worsen).
pub(crate) fn twopi_init_node_edge(
    g: &Graph,
    diag: &mut Diagnostics,
) -> Result<(Tables, Vec<String>), LayoutFailure> {
    let n_nodes = g.iter_nodes().count();
    let mut rows = Tables {
        has_labels: 0,
        nodes: (0..n_nodes).map(|_| NodeRow::default()).collect(),
        edges: (0..g.edges.len()).map(|_| EdgeRow::default()).collect(),
    };
    for id in 0..n_nodes {
        common_init_node(g, id, &mut rows, diag)?;
    }
    // twopiinit.c:48-52 — per node in creation order, per out-edge in
    // agfstout order ((head AGSEQ, edge AGSEQ) — RULEBOOK §2).  The walk is
    // OUT-IMAGES ONLY: `installedge` files an edge's out image under its
    // declared tail and its in image under the head's in_seq (edge.c:166-183),
    // which `agfstout` never reads — so `common_init_edge` runs once per
    // edge, never twice.
    for i in super::per_tail_edge_walk(g) {
        common_init_edge(g, i, &mut rows, diag);
    }
    // common_init_edge's chkPort warnings (utils.c:555-556/:563-564 inside
    // the port attach) — collected in the same per-tail walk.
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
