//! `common_init_node` (utils.c:427-454) — the neato family's per-node init
//! slice, hosted once (the once-rule) for every engine that runs it:
//! patchwork (W2, forced `shape=box`) and the neato engine (W5, the real
//! shape).  Extracted verbatim from `layout/patchwork/tree.rs` (W2's home;
//! the behavior identity is pinned there by the patchwork suites).
//!
//! `common_init_edge` (utils.c:519-543) rides the same home for the neato
//! family's `neato_init_edge` (the chkPort warnings + ED_factor's weight
//! read — the port's engine collects the warnings in raise order).

use crate::cgraph::model::{AttrCat, Graph, NodeId};
use crate::common::shape::{self, text};
use crate::layout::{DiagLevel, Diagnostics};

/// The `common_init_node` products (the ND_ fields the engines carry).
pub struct CommonInit {
    /// `ND_label(n)` — the record `make_label` built.
    pub label: text::TextLabel,
    /// `ND_xlabel(n)` (utils.c:443-447); `None` when `N_xlabel` is unbound
    /// or the value is empty.
    pub xlabel: Option<text::TextLabel>,
    /// `ND_width`/`ND_height` after the shape initfn's rewrite, inches.
    pub poly_w: f64,
    pub poly_h: f64,
    /// `ND_shape_info(n)` for the poly family (only consumed under a
    /// declared `vertices`, the attach gate at output.c:320).
    pub poly: Option<shape::PolyInfo>,
    /// `ND_shape_info(n)` for `record`/`Mrecord` (`record_init`'s field
    /// tree) — the W5 router's record inside-test reads it.
    pub record: Option<shape::Field>,
    /// `gv_nodesize`'s pair (ND_lw/ND_rw, ND_ht — points).
    pub lw: f64,
    pub rw: f64,
    pub ht: f64,
    /// the shape's outline pair (points) — `poly_inside`'s box_urx/ury.
    pub outline: (f64, f64),
}

thread_local! {
    /// How many [`SilentGuard`] scopes are in flight.
    static SILENT_INIT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Mute the raise-time prints of a `common_init_node` rebuild.
///
/// C initialises each node once, so its `agerrorf`s go straight to stderr a
/// single time.  The fdp and neato router tables rebuild the same nodes from
/// the attributes (`RouterTables::build_silent`, the `clusteredges` call
/// sites) — those rebuilds must keep the *diagnostics* (they size the shapes)
/// but must not repeat the bytes C printed once.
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

/// `common_init_node` (utils.c:427-454).  `shape_override` is patchwork's
/// forced `shape=box` (the engine wrote the attr per node and re-reads it
/// here); `None` reads the attribute (`late_nnstring(n, N_shape, "ellipse")`).
pub fn common_init_node(
    g: &mut Graph,
    id: NodeId,
    diag: &mut Diagnostics,
    shape_override: Option<&str>,
) -> CommonInit {
    // utils.c:431-434 — the attribute widths (DEFAULT_NODEWIDTH 0.75/MIN
    // 0.01, DEFAULT_NODEHEIGHT 0.5/MIN 0.02, const.h:72-75)
    let width =
        text::late_double_node(g, id, "width", shape::DEFAULT_NODE_WIDTH, shape::MIN_NODE_WIDTH);
    let height = text::late_double_node(
        g,
        id,
        "height",
        shape::DEFAULT_NODE_HEIGHT,
        shape::MIN_NODE_HEIGHT,
    );
    // utils.c:435 — bind_shape(late_nnstring(n, N_shape, …))
    let shape_name = match shape_override {
        Some(s) => s.to_string(),
        None => text::late_nnstring_node(g, id, "shape", "ellipse"),
    };
    // bind_shape's `shapefile` rewrite (shapes.c:3975-3979)
    let shape_name = shape::effective_shape_name(g, id, &shape_name);
    let font = text::node_font(g, id);
    let raw_label = g.node_attr(id, "label").unwrap_or("").to_string();
    // utils.c:438-442 — make_label(str, aghtmlstr(str), shapeOf ==
    // SH_RECORD, fi…).  The html/plain split is make_label's; the html parse
    // errors count into the recorded exit (DEV-009).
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
                    // a whole-label image has no C production (htmlparse.y)
                    shape::html::Label::Img(_) => (0.0, 0.0),
                };
                label.html = true;
                label.html_label = Some(parsed);
                label.dimen = dimen;
                // labels.c:150-151: make_label keeps the raw string as the
                // text; htmltable.c:1936-1938 then replaces a TABLE body's
                // text with the literal `<TABLE>`.  The record arm re-parses
                // this text, so it must be the raw label.
                label.text.clone_from(&raw_label);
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
    // utils.c:443-447 — the ND_xlabel record + the NODE_XLABEL bit
    let mut xlabel = None;
    if g.attr_def(&[], AttrCat::Node, "xlabel").is_some()
        && !g.node_attr(id, "xlabel").unwrap_or("").is_empty()
    {
        g.layout.has_labels |= crate::cgraph::model::has_labels::NODE_XLABEL;
        // `make_label(n, str, aghtmlstr(str), false, fi…)` (utils.c:443-447):
        // the HTML arm matches the main label's; `\L` reads the just-made
        // main label (utils.c:441 assigns ND_label first).
        let raw_x = g.node_attr(id, "xlabel").unwrap_or("").to_string();
        // C's `common_init_node` runs make_label for the xlabel right here
        // (utils.c:443-447), so its html diagnostics print at init - the
        // `SilentGuard` rebuilds stay muted, and the render leg re-parses
        // silently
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
    // utils.c:453 — ND_shape(n)->fns->initfn(n): `record_init` for
    // record/Mrecord, `point_init` for point (its own initfn — the
    // DEF_POINT sizing and the sides=2 diagonal poly), `poly_init` for
    // every other bound name
    let is_record = shape_name == "record" || shape_name == "Mrecord";
    let (poly_w, poly_h, poly, record, outline) = if is_record {
        let (w, h, field, bad) = shape::init_record(g, id, &label, &label.text);
        if bad {
            // shapes.c:3682 - record_init's agerrorf("bad label format %s\n")
            // prints AT RAISE TIME (agerror.c:86-125); the sink keeps only
            // the level so a later abort (sfdp's splines.c:1277) still
            // shows the line the reference showed.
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
        // epsf_fns.initfn = epsf_init (psusershape.c:100-120): the size is
        // the file's bounding box; a failure keeps the attributes.  No poly
        // and no outline — C never runs poly_init for this shape.
        let init = crate::common::epsf::init(g, id);
        for w in &init.warnings {
            diag.record(DiagLevel::Warn, w.clone());
        }
        let (w, h) = init.size.unwrap_or((width, height));
        (w, h, None, None, (0.0, 0.0))
    } else {
        // shapes.c:2016-2047 — poly_init's usershape arm: `custom` (the one
        // user-bound name with `usershape = true`) requires a shapefile;
        // gvusershape_size (gvusershape.c:813-838) probes it and its
        // warnings raise first, then a (-1, -1) imagesize lands on the
        // `No or improper shapefile` warning (shapes.c:2027-2032).  Any
        // other shape carries the `image` arm (:2040-2047, same probe,
        // `No or improper image=…`).  Emitted here (the neato family's
        // poly_init frame — C raises it inside poly_init) because the
        // shared poly stack carries no diagnostics channel; a recognized
        // image file rides the image boundary (the draw half is P24).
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
                    format!("No or improper image=\"{img}\" for node \"{}\"\n", g.node(id).name),
                );
            }
        }
        // `star`/`cylinder` carry a `poly_desc_t` (`p_star`/`p_cylinder`),
        // so their `poly_init` runs the shape's size generator
        // (shapes.c:2075-2078) and generates the star/cylinder vertices
        let (template, desc) = match shape::bind_shape(&shape_name) {
            Some(shape::ShapeBind::Matched(_bound, template)) => (template, shape::PolyDesc::None),
            Some(shape::ShapeBind::GeometryOnly(_, template, desc)) => (template, desc),
            // C: `user_shape` — Shapes[0] plus the once-per-name warning
            // (shapes.c:3940-3967)
            Some(shape::ShapeBind::Unknown) => {
                if shape::user_shape_first_bind(&shape_name) {
                    diag.record(
                        crate::layout::DiagLevel::Warn,
                        format!("using box for unknown shape {shape_name}\n"),
                    );
                }
                (shape::bind_box_template(), shape::PolyDesc::None)
            }
            // the callers bind a real shape name; the fallback keeps the
            // total function shape (the unknown-name arm never fires on a
            // bound name)
            _ => (shape::bind_box_template(), shape::PolyDesc::None),
        };
        let (info, _space) =
            shape::poly_init_desc(g, id, &template, desc, &label, width, height);
        let outline = info.outline;
        (
            info.final_width,
            info.final_height,
            Some(info),
            None,
            outline,
        )
    };
    // gv_nodesize (utils.c:1536-1547) — ND_lw/ND_rw/ND_ht in points; neato
    // runs it with flip = GD_flip = false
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

/// `common_init_edge`'s label slice (utils.c:519-543 + :528-542): the
/// `label` and `xlabel` records an edge carries into the postproc's
/// addXLabels.  The font reads the EDGE attrs (C's late_nnstring(e,
/// E_fontname, …) family — the edge level, not the node's).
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
    // C gates on E_xlabel — the EDGE category's declared symbol
    // (utils.c:525); the xlabel is an edge attribute, not a node one.
    let xlabel = if g.attr_def(&[], AttrCat::Edge, "xlabel").is_some() {
        // `\L` reads the main label text (labels.c:322-325)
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

/// the edge's attr-level late readers (utils.c:47-70's edge forms).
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

/// The record-existence half of `common_init_edge`'s four label arms
/// (utils.c:517/:525/:533/:539): the attribute symbol is declared and this
/// edge's value is non-empty.  pack.c:974-982's `shiftEdge` moves the
/// record's `pos` whether or not it has been placed, so the pack shift needs
/// the same predicate the record build uses.
pub fn edge_has_label_record(g: &Graph, ei: usize, name: &str) -> bool {
    g.attr_def(&[], AttrCat::Edge, name).is_some()
        && g.edges[ei]
            .attrs
            .get(name)
            .is_some_and(|r| !r.is_empty())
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
    // make_label's html arm (labels.c:145-161): `aghtmlstr(str)` routes
    // through make_html_label for edge labels too — the same dispatch the
    // dot engine's class2 label uses ([`text::make_edge_label_named`])
    if g.edges[ei].attrs.is_html(name) {
        // a RE-derivation: the authoritative build (the html bytes and the
        // error count) is [`common_init_edge_records`] at init, so a second
        // parse must not repeat its bytes (HtmlDiag`s quiet pass)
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

// ---------------------------------------------------------------------------
// `common_init_edge`'s full four-record form (utils.c:509-543) — the W7
// fdp engine's call shape.  twopi's `init.rs` carries its own row-writing
// transcription of the same C (landed W4); this is the value-returning
// shared form (the once-rule home), verified line-for-line against it.
// ---------------------------------------------------------------------------

/// The four label records `common_init_edge` builds (utils.c:509-543)
/// plus the `GD_has_labels` bits it folds: `(ED_label, ED_xlabel,
/// ED_head_label, ED_tail_label, bits)`.  The `\L` substitution and the
/// html error channel ride the landed text helpers exactly as twopi's
/// transcription does.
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
    // `struct fontinfo fi/lfi` (utils.c:466-467): `fontname` NULL = unset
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

    // E_label && (str = agxget(e, E_label)) && str[0] (utils.c:510-518)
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
    // E_xlabel (utils.c:524-530 — compiled after ED_label, so `\L` sees it)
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
    // E_headlabel (utils.c:531-537)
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
    // E_taillabel (utils.c:538-543)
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

/// One edge's `common_init_edge` product (utils.c:509-568): the four label
/// records the arms build and the `GD_has_labels` bits they fold.
#[derive(Clone, Default)]
pub struct EdgeLabelRecords {
    pub label: Option<text::TextLabel>,
    pub xlabel: Option<text::TextLabel>,
    pub head: Option<text::TextLabel>,
    pub tail: Option<text::TextLabel>,
    pub bits: u8,
}

/// `common_init_edge` for every edge, in C's `agfstout` walk order, with the
/// `chkPort` warnings raised per edge — after that edge's label records and
/// before the next edge's (utils.c:509-568: the four label arms, then the
/// two port attaches).
///
/// C runs this in `graph_init` / `neato_init_node_edge`, so an html label
/// error prints before any layout diagnostic; the port warnings print at
/// raise time too (agerror.c:86-125), which is what interleaves them with
/// the label errors of the edges that follow.  The channel's pending
/// records (the node loop's) are flushed first: C prints in raise order.
pub fn init_edges(g: &Graph, diag: &mut Diagnostics) -> Vec<EdgeLabelRecords> {
    let mut walk = crate::common::shape::PortWalk::new(g);
    let mut out: Vec<EdgeLabelRecords> =
        (0..g.edges.len()).map(|_| EdgeLabelRecords::default()).collect();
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
            // C's formats end in `\n` (shapes.c:364, 2894-2896, 3747-3750)
            crate::common::warn_stderr(&format!("{text}\n"));
        }
    }
    out
}
