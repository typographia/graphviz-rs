//! The osage layout engine (M2 W3) — `lib/osage` behind the P25
//! [`LayoutEngine`] trait: `osageinit.c` (368 lines, the whole engine) here,
//! the neato-family edge router in [`route`] and the orthogonal router in
//! [`crate::layout::support::ortho`].  The recursive cluster packer: no RNG
//! on the mainline (the single gated stream is splines=ortho's fixed-seed
//! partition shuffle), no solver, and — the canon headline, osage.allium
//! NoModelAttrWrites — **no model attribute writes anywhere**: canon under
//! osage is the input canon plus M0's `label="\N"` default (probe-pinned).
//! The engine's mutations are all non-canon layout state.
//!
//! Pipeline (osageinit.c:317-337), in order, with NO empty-graph early
//! return (the patchwork contrast, EngineEntryPipeline): `cluster_init_graph`
//! (the edge-type store, `Ndim = 2` BEFORE the node loop because
//! `neato_init_node` sizes `ND_pos` by it, then the node/edge init walks) →
//! `mkClusters` (cluster discovery with the hoisting recursion, every
//! cluster's `do_graph_label` at discovery) → `layout(g, 0)` → `reposition`
//! (g, 0) → the ratio/else spline branch → `dotneato_postprocess`
//! UNCONDITIONALLY.  The full behavioral spec is
//! `docs/specs/allium/osage.allium` (30 rules + 4 invariants + the 2026-10-04
//! controller rulings 1-5; the spec's RNG-count note says `nsegs` draws per
//! `partition` call, but partition.c:684-702 seeds once and calls
//! `generateRandomOrdering` TWICE — 2×`nsegs` draws; the C wins per RULEBOOK
//! §0.4 and the transcription just rides it).
//!
//! `gvc::OsageEngine` — the plugin object — stays in `gvc.rs` and calls
//! [`osage_layout`] across the module boundary (the patchwork precedent).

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

/// osageinit.c:34 — `#define DFLT_SZ 18` (patchwork's is 1.0; the two are
/// unrelated constants).
const DFLT_SZ: f64 = 18.0;
/// adjust.h:24 — `#define DFLT_MARGIN 4` ("margin in points").
const DFLT_MARGIN: i32 = 4;

// ---------------------------------------------------------------------------
// the engine's records (the ND_/GD_ fields osage's call graph touches)
// ---------------------------------------------------------------------------

/// One level's graph record (`Agraphinfo_t`'s osage-visible fields): the
/// cluster tree, the box, the label and the pack state.
pub(crate) struct GraphRow {
    /// the model path (root = `[]`).
    #[allow(dead_code, reason = "the arena is preorder; the attach emits paths")]
    path: Vec<usize>,
    /// `GD_clust(g)[1..=n]` in discovery order — `GD_n_cluster(g)` is its
    /// length (mkClusters' list minus the `[0]` NULL placeholder).
    children: Vec<usize>,
    /// `GD_bb(g)` — every level gets one (osageinit.c:92/:150/:223).
    bb: Boxf,
    /// `GD_label(g)` — the root's from graph_init, a cluster's from
    /// mkClusters (do_graph_label at discovery).
    label: Option<LabelPost>,
    /// `GD_label_pos(g)` — the LABEL_AT_* bits.
    label_pos: u8,
    /// `GD_border(g)[BOTTOM_IX/TOP_IX]` (flip is false for osage, so the
    /// RIGHT/LEFT arms of do_graph_label are dead).
    border: [(f64, f64); 4],
    /// `EDGE_TYPE(g)` — the `setEdgeType` store (osageinit.c:51).
    edge_type: u16,
    /// `GD_drawing(g)->ratio_kind` — graph_init's setRatio (root only).
    ratio_kind: i32,
    /// `GD_drawing(g)->ratio` — R_VALUE's target (root only).
    ratio: Option<f64>,
    /// `GD_drawing(g)->size` — the `size` attribute's parse (root only;
    /// R_FILL/R_EXPAND's target), points.
    size: Option<Pt>,
}

/// One node's record (`Agnodeinfo_t`'s osage-visible fields).
pub(crate) struct NodeRow {
    /// `ND_label(n)` — the record `common_init_node` built.
    label: Option<text::TextLabel>,
    /// `ND_xlabel(n)` (utils.c:443-447).
    xlabel: Option<text::TextLabel>,
    /// `ND_width`/`ND_height` — the shape's final inches (`poly_init` and
    /// friends store back).
    width_in: f64,
    height_in: f64,
    /// `ND_lw`/`ND_rw`/`ND_ht` — `gv_nodesize(n, GD_flip=false)` (osage's
    /// plugin flags are 0, so the flip never sets; utils.c:1536-1547).
    lw: f64,
    rw: f64,
    ht: f64,
    /// `ND_coord(n)` — the placed center, points.
    coord: Pt,
    /// `ND_pos(n)` — inches, calloc'd at init (neatoinit.c:64), written ONLY
    /// by the ratio branch (osageinit.c:327-329).
    pos: Pt,
    /// `ND_alg(n)` — the claim/parent store (osageinit.c:35 `PARENT(n)`),
    /// the owning level's arena index.
    owner: Option<usize>,
    /// `ND_shape_info(n)` — the record parse's field tree (`record` shapes).
    shape_field: Option<shape::Field>,
    /// `ND_shape_info(n)` — the polygon half (`poly_init`'s product); the
    /// obstacle builder (SH_POLY/SH_POINT) reads its vertices, the port
    /// resolver and the clip re-derive from the same attributes.
    poly: Option<shape::PolyInfo>,
    /// the shape name, re-derived at the `vertices` attach (dot's precedent).
    shape_name: String,
    /// `ND_lim(n)` — the obstacle poly-id `spline_edges_` stamps
    /// (POLYID_NONE when the node made no obstacle).
    lim: i32,
}

/// One edge's record (`Agedgeinfo_t`'s osage-visible fields).
pub(crate) struct EdgeRow {
    tail: NodeId,
    head: NodeId,
    /// `ED_label(e)`/`ED_xlabel`/`ED_head_label`/`ED_tail_label` — the four
    /// label records `common_init_edge` builds (all find-only reads: an
    /// attribute never mentioned yields no record).
    label: Option<text::TextLabel>,
    xlabel: Option<text::TextLabel>,
    head_label: Option<text::TextLabel>,
    tail_label: Option<text::TextLabel>,
    /// `ED_label_ontop(e)` — written at init, never read on the neato path.
    #[allow(dead_code, reason = "C parity: transcribed entry kept unwired; upstream anchor in the item docs")]
    label_ontop: bool,
    /// `ED_tail_port(e)`/`ED_head_port(e)` — `chkPort` at init, then
    /// `resolvePorts` at spline time (the dyna arms).
    tail_port: shape::Port,
    head_port: shape::Port,
    /// `ED_spl(e)` — the routed spline.
    spl: Option<crate::cgraph::model::Spline>,
    /// `ED_path(e)` — the obstacle-path pre-pass (`getPath`).
    path: Option<Vec<Pt>>,
    /// `ED_count(e)` — the equivalence-class size (0 until splineEdges'.
    /// coalescing pass; 1 = representative).
    count: i32,
    /// `ED_to_virt(e)` — the equivalence chain.
    to_virt: Option<usize>,
}

// ---------------------------------------------------------------------------
// engine entry
// ---------------------------------------------------------------------------

/// `osage_layout` (osageinit.c:317-337) — the engine entry behind
/// [`LayoutEngine`].
pub fn osage_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    // ---- C's gvc frame: graph_init ran BEFORE the engine (input.c:600-711)
    // with use_rankdir = false (the plugin row's flags are 0,
    // gvlayout_neato_layout.c:120).  The port folds its osage-visible slices
    // here: setRatio (:576-598), the `size` parse (:686, getdoubles2ptf
    // :476-501) and do_graph_label(root) (:711; patchwork folds the same
    // slice — the html label errors raise in C at graph_init time, before
    // any engine diagnostic; the recorded sink prints them after the
    // engine's immediate warnings, the parked AD-1 corner).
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

    // ---- cluster_init_graph (osageinit.c:46-63)
    cluster_init_graph(g, &mut st, ctx)?;

    // ---- mkClusters (osageinit.c:280-315)
    mk_clusters(g, &mut st, ctx)?;

    // ---- layout(g, 0); reposition(g, 0) (osageinit.c:321-322)
    layout(g, &mut st, 0, 0, ctx)?;
    reposition(&mut st, 0, 0);

    // ---- the ratio/else spline branch (osageinit.c:324-335)
    if st.graphs[0].ratio_kind != 0 {
        // ND_pos[n][0] = PS2INCH(ND_coord.x), [1] = PS2INCH(ND_coord.y) —
        // creation order (geom.h:64: x / (double)72)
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

    // ---- dotneato_postprocess (osageinit.c:336) — UNCONDITIONAL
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


    // the emit rows (the dot engine's `attach_layout_rows` twin)
    attach_rows(g, &st, &post)?;
    Ok(())
}

/// `setRatio` (input.c:576-598) — the `ratio` attribute's resolution,
/// graph_init's slice.  `auto`/`compress`/`expand`/`fill` map to their R_*
/// kinds; anything else is `atof`'d and R_VALUE only when > 0 (the C atof
/// grammar — NOT the c_strtod family, osage.allium GraphInitPreStage);
/// garbage or <= 0 leaves R_NONE (0).  Returns `(ratio_kind, ratio)`.
fn set_ratio(g: &Graph) -> (i32, Option<f64>) {
    // types.h:203-210 — the ratio_t ladder (R_NONE = 0 first, exactly the
    // test osage_layout makes).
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
    // `ratio = atof(p)` — a zero-consumption parse yields 0.0, which fails
    // the `> 0.0` test and leaves R_NONE.
    match crate::common::strconv::c_strtod(p) {
        Some((ratio, _)) if ratio > 0.0 => (R_VALUE, Some(ratio)),
        _ => (0, None),
    }
}

/// `getdoubles2ptf(g, "size", &GD_drawing->size)` (input.c:476-501): the
/// `%lf,%lf%c` grammar, then the single-double fallback; both positive, both
/// `POINTS()`d (arith.h ROUND); the trailing `!` is the `filled` bit, which
/// no osage path reads — the port carries the pair only.
fn get_doubles_2ptf(g: &Graph, name: &str) -> Option<Pt> {
    let p = g.attr(&[], AttrCat::Graph, name)?;
    let points = |v: f64| c_round(v * shape::POINTS_PER_INCH) as f64;
    // `sscanf(p, "%lf,%lf%c")` — the literal comma matches the byte right
    // after the first `%lf`'s consumption (the neato state's shared scan);
    // the trailing `%c` (`!` → `filled`) is the one bit osage never reads.
    if let Some(v) = crate::layout::neato::state::sscanf_doubles(p, 2) {
        // i > 1 && xf > 0 && yf > 0
        if v[0] > 0.0 && v[1] > 0.0 {
            return Some((points(v[0]), points(v[1])));
        }
    }
    // `sscanf(p, "%lf%c", &xf, &c)` — one positive double scales both axes
    match crate::common::strconv::c_strtod(p) {
        Some((xf, _)) if xf > 0.0 => Some((points(xf), points(xf))),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// cluster_init_graph (osageinit.c:46-63)
// ---------------------------------------------------------------------------

/// `cluster_init_graph` (osageinit.c:46-63), in order: `setEdgeType(g,
/// EDGETYPE_LINE)` (:51), `Ndim = GD_ndim(g) = 2` (:52 — BEFORE the node
/// loop, because neato_init_node sizes ND_pos by it), the node loop running
/// `neato_init_node` (:54-56), then the edge loop binding records and running
/// `common_init_edge` (:57-62).
fn cluster_init_graph(g: &mut Graph, st: &mut Osage, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    // :51 — setEdgeType(g, EDGETYPE_LINE) (utils.c:1423-1437); the unknown
    // spelling warns immediately (C prints at raise time), the patchwork
    // precedent.
    let et = crate::layout::neato::state::set_edge_type(g, EDGETYPE_LINE);
    st.graphs[0].edge_type = et;
    // :52 — Ndim = GD_ndim(g) = 2 ("the algorithm only makes sense in 2D")
    g.layout.ndim = 2;

    // :54-56 — neato_init_node per node (neatoinit.c:60-66): agbindrec,
    // common_init_node, ND_pos = calloc(GD_ndim), gv_nodesize(n, false).
    let n_nodes = g.iter_nodes().count();
    for id in 0..n_nodes {
        let row = common_init_node(g, st, id, ctx)?;
        st.node.push(NodeRow {
            label: row.label,
            xlabel: row.xlabel,
            width_in: row.width_in,
            height_in: row.height_in,
            // gv_nodesize(n, false) (utils.c:1536-1547): lw = rw =
            // INCH2PS(width)/2, ht = INCH2PS(height)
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
    // :57-62 — the edge loop, in agfstout order: per tail (agfstnode), the
    // tail's out-edges by (head AGSEQ, edge AGSEQ) (edge.c:388-402).  The
    // `chkPort` rv==1 diagnostics print during the walk in C; the port's
    // shape-side collector fires once here (the dot precedent).
    shape::warn_unrecognized_ports(g);
    // st.edge stays in CREATION-index identity (every later site indexes it
    // by the model edge ix); only the INIT WALK runs in agfstout order —
    // rows land in their own slots
    let mut walk: Vec<usize> = (0..g.edges.len()).collect();
    walk.sort_unstable_by_key(|&i| (g.edges[i].head, i));
    let mut rows: Vec<Option<EdgeRow>> = (0..g.edges.len()).map(|_| None).collect();
    for &i in &walk {
        rows[i] = Some(common_init_edge(g, st, i, ctx)?);
    }
    st.edge.extend(rows.into_iter().map(|r| r.expect("every edge initialized")));
    Ok(())
}

/// `common_init_node` (utils.c:427-455), the osage engine's slice: the
/// attribute widths, `bind_shape`, the label record, the `ND_xlabel` record +
/// the NODE_XLABEL bit, and the shape `initfn` (`poly_init`/`record_init`/
/// `point_init`).  Modeled on the dot engine's proven transcription
/// (`layout::dot::dotinit::common_init_node`) with the osage row store; the
/// html diagnostics raise in C at this point.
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
    // bind_shape's `shapefile` rewrite (shapes.c:3975-3979)
    let shape_name = shape::effective_shape_name(g, id, &shape_name);
    let mut html_diag = shape::html::HtmlDiag::new(true);
    let mut label = make_node_label(g, id, &font, &raw_label, &shape_name, &mut html_diag);
    if html_diag.error {
        ctx.diagnostics.record_count_only(DiagLevel::Err);
    }
    // `N_xlabel && str[0]` (utils.c:443-447) — the record + the NODE_XLABEL
    // bit; `\L` reads the just-made main label (ND_label assigned first).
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
    let width = text::late_double_node(g, id, "width", shape::DEFAULT_NODE_WIDTH, shape::MIN_NODE_WIDTH);
    let height = text::late_double_node(g, id, "height", shape::DEFAULT_NODE_HEIGHT, shape::MIN_NODE_HEIGHT);
    // ND_shape(n)->fns->initfn(n) — the shape sizing (the dot engine's arm
    // order; M0 rich order per ledger #12)
    let (fw, fh, shape_field, poly) = match shape::bind_shape(&shape_name) {
        // record/Mrecord: record_init — the port sizes the field tree
        None => {
            let (w, h, root_field, bad) = shape::init_record(g, id, &label, &label.text);
            if bad {
                // shapes.c:3682 - record_init's agerrorf("bad label format %s\n")
                ctx.diagnostics
                    .record(DiagLevel::Err, format!("bad label format {}\n", label.text));
            }
            (w, h, Some(root_field), None)
        }
        Some(shape::ShapeBind::GeometryOnly("point", _t, _d)) => {
            // point_fns.initfn = point_init (shapes.c:252) — its own record:
            // the polygon_t the obstacle builder and the clip's insidefn read
            let info = shape::point_init(g, id);
            (
                info.final_width,
                info.final_height,
                None,
                Some(info),
            )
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
        // `user_shape`'s `Shapes[0]` box fallback (shapes.c:3961) — box runs
        // poly_init
        Some(shape::ShapeBind::Unknown) => {
            let template = shape::bind_box_template();
            let (info, space) = shape::poly_init(g, id, &template, &label, width, height);
            label.space = space;
            (info.final_width, info.final_height, None, Some(info))
        }
        // epsf_fns.initfn = epsf_init (psusershape.c:100-120): the size is
        // the file's bounding box; a failure keeps the attributes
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

/// `make_label(n, str, aghtmlstr(str), shapeOf(n) == SH_RECORD, fi…)`
/// (labels.c:110-183) — the dot engine's transcription shape (module docs
/// there); the record flag keeps the text raw, an HTML-like value parses and
/// sizes, the plain path runs the substitution + entity fold.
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
                if diag.raised() {
                    diag.prev(&format!("in label of node {}\n", g.node(id).name));
                }
            }
            None => {
                // the rv==3 fatal arm: raw text, html off, zero spans
                label.html = false;
                label.text = raw.to_string();
                diag.prev(&format!("in label of node {}\n", g.node(id).name));
            }
        }
    } else if is_record {
        // labels.c:143-149 — the record text stays raw
        label.text = raw.to_string();
    } else {
        label = text::make_plain_label(g, id, font, raw, true, None);
    }
    label
}

/// `common_init_edge` (utils.c:460-569) — the four label records (all
/// find-only, the `initFontEdgeAttr`/`initFontLabelEdgeAttr` font chain),
/// `ED_label_ontop`, then `chkPort` both ends and `noClip` both ends.
fn common_init_edge(g: &Graph, st: &mut Osage, i: usize, ctx: &mut LayoutCtx) -> Result<EdgeRow, LayoutFailure> {
    let e = &g.edges[i];
    let (tail, head) = (e.tail, e.head);
    // `struct fontinfo fi/lfi` (utils.c:466-467): `fontname` NULL = unset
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
    // `E_label && (str = agxget(e, E_label)) && str[0]` — the main label
    // first, so the other three's `\L` reads its text (labels.c:322-325)
    let mut label = None;
    if g.attr_def(&[], AttrCat::Edge, "label").is_some() && !e.attrs.get("label").unwrap_or("").is_empty()
    {
        let font = init_font_edge_attr();
        let mut html_diag = shape::html::HtmlDiag::new(false);
        let l = text::make_edge_label(g, e, &font, e.attrs.get("label").unwrap_or(""), None, &mut html_diag);
        if html_diag.error {
            ctx.diagnostics.record_count_only(DiagLevel::Err);
        }
        st.has_labels |= crate::cgraph::model::has_labels::EDGE_LABEL;
        // ED_label_ontop(e) = mapbool(late_string(e, E_label_float, "false"))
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
    // utils.c:545-568 — the ports: `chkPort(ND_shape(...)->portfn, …)` with
    // chkPort's `pt.name` post-colon rule, then `noClip`'s clip clear.  (The
    // C writes ED_tail_port/ED_head_port in place; the port shapes the same
    // two writes as locals.)
    let chk = |attr: &str, endpoint: NodeId| -> shape::Port {
        let s: &str = e.attrs.get(attr).unwrap_or("");
        let row = &st.node[endpoint];
        let mut port = shape::resolve_node_port(
            g,
            endpoint,
            s,
            // osage's rankdir low bits stay 0 (use_rankdir false): no flip,
            // no rotation, anywhere in the engine
            0,
            false,
            row.lw,
            row.rw,
            row.ht,
            row.shape_field.as_ref(),
            row.label.as_ref(),
        );
        // chkPort (utils.c:493-503): `pt.name` = the substring AFTER the
        // first colon, else the whole string (shape::chk_port's third slot)
        port.name = Some(shape::chk_port(s).2.to_string());
        // noClip (utils.c:504-515): a declared, non-empty value that does
        // not mapbool to true
        let clip_attr = if attr == "tailport" { "tailclip" } else { "headclip" };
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

/// `late_double(e, attr, dflt, min)` (utils.c:55-69) over an edge image.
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

/// `late_nnstring(e, attr, dflt)` (utils.c:72-83) over an edge image.
fn edge_late_nnstring(g: &Graph, i: usize, name: &str, dflt: &str) -> String {
    if g.attr_def(&[], AttrCat::Edge, name).is_none() {
        return dflt.to_string();
    }
    match g.edges[i].attrs.get(name) {
        Some(raw) if !raw.is_empty() => raw.to_string(),
        _ => dflt.to_string(),
    }
}

// ---------------------------------------------------------------------------
// mkClusters (osageinit.c:280-315)
// ---------------------------------------------------------------------------

/// `is_a_cluster` (utils.c:695-699) for a SUBGRAPH — the root arm never
/// fires (mkClusters only tests children): the name starts with "cluster"
/// CASE-INSENSITIVELY, or the `cluster` attribute is mapBool-true (the
/// shared exact map_bool, W2's B1).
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

/// `mkClusters` (osageinit.c:280-315) — ONE scan per level in subgraph
/// creation order: a cluster child binds its record, gets `do_graph_label`
/// (:297 — the CLUSTER label source, border included), appends to the
/// ENCLOSING list and recurses with a fresh list; a non-cluster child
/// recurses INTO the same list (hoisting).  The `parent` parameter is DEAD
/// (never read, osageinit.c:281-315).
fn mk_clusters(g: &mut Graph, st: &mut Osage, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    // the root's list is C's `[0]` NULL placeholder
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
            // :297 — do_graph_label(subg): the CLUSTER arm (input.c:877-893)
            // — label_pos is TOP by default, BOTTOM when `labelloc` starts
            // 'b' (labeljust adds LEFT/RIGHT), and GD_border's
            // TOP/BOTTOM_IX entry becomes PAD(dimen); flip is false, so the
            // rotated RIGHT/LEFT arms are dead
            let (label, label_pos, border_bit) = do_graph_label_cluster(g, &child, ctx);
            if label.is_some() {
                // GD_has_labels(sg->root) |= GRAPH_LABEL (input.c:838)
                st.has_labels |= crate::cgraph::model::has_labels::GRAPH_LABEL;
            }
            let row = &mut st.graphs[gi];
            row.label = label;
            row.label_pos = label_pos;
            if let Some(d) = border_bit {
                let ix = if label_pos & 1 != 0 { TOP_IX } else { BOTTOM_IX };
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

/// `do_graph_label`'s CLUSTER slice (input.c:830-905, `sg != agroot(sg)`):
/// the label record, the label_pos bits (TOP default), the GRAPH_LABEL bit
/// on the ROOT's GD_has_labels, and the PAD'd border allowance.  Returns
/// `(GD_label, GD_label_pos, PAD(dimen))`.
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
    // the CLUSTER arm (input.c:877-884): 'b' → BOTTOM, else TOP; labeljust
    // adds LEFT/RIGHT
    let mut pos_flag = 1u8; // LABEL_AT_TOP
    if g
        .attr(path, AttrCat::Graph, "labelloc")
        .is_some_and(|p| p.as_bytes().first() == Some(&b'b'))
    {
        pos_flag = 0; // LABEL_AT_BOTTOM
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
    // input.c:884-893 — `dimen = GD_label(sg)->dimen; PAD(dimen);` and the
    // border entry (flip false → TOP/BOTTOM only)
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

// ---------------------------------------------------------------------------
// layout (osageinit.c:67-234)
// ---------------------------------------------------------------------------

/// `layout` (osageinit.c:67-234) — the per-level pack.  The Verbose>1 traces
/// (osageinit.c:76-79, :151-154, :160-163, :189-192, :205-208, :214-217,
/// :225-228) are the documented-unported channel (osage.allium
/// DiagnosticsInventory).
fn layout(g: &mut Graph, st: &mut Osage, gi: usize, depth: usize, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    // :82-86 — lay out subclusters FIRST, summing nvs = sum of
    // agnnodes(subg) (nested nodes count repeatedly; the claim protocol
    // hands each node to the deepest listing level)
    let mut nvs = 0usize;
    let children = st.graphs[gi].children.clone();
    for &subg in &children {
        layout(g, st, subg, depth + 1, ctx)?;
        nvs += agnnodes(g, &st.graphs[subg].path);
    }

    // :88-89 — total = nv - nvs + GD_n_cluster(g)
    let nv = agnnodes(g, &st.graphs[gi].path);
    let total = nv as i64 - nvs as i64 + st.graphs[gi].children.len() as i64;

    // :91-94 — the EMPTY level default box (DFLT_SZ = 18 here, osageinit.c:34)
    if total == 0 && st.graphs[gi].label.is_none() {
        st.graphs[gi].bb = ((0.0, 0.0), (DFLT_SZ, DFLT_SZ));
        return Ok(());
    }

    // :96-97 — getPackInfo(g, l_array, DFLT_MARGIN, &pinfo) (pack.c:1284-1297
    // → getPack :1269-1282 → getPackModeInfo/parsePackModeInfo :1211-1251);
    // pmode < l_graph clamps pinfo.mode = l_graph
    let mut pinfo = PackInfo::default();
    {
        // the margin read with osage's (dflt 4, not_def 4) pair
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

    // :100-106 — the sortv attribute lookups (FIND-ONLY, attr.c:317-331),
    // both NULL → the always-on warning whose format string has NO trailing
    // newline (probe-pinned; the canon output continues on the same line)
    let mut cattr = false;
    let mut vattr = false;
    if pinfo.mode == PackMode::Array && (pinfo.flags & pack::PK_USER_VALS) != 0 {
        cattr = g.attr_def(&[], AttrCat::Graph, "sortv").is_some();
        vattr = g.attr_def(&[], AttrCat::Node, "sortv").is_some();
        if !cattr && !vattr {
            ctx.diagnostics.record(
                DiagLevel::Warn,
                format!(
                    "Graph {} has array packing with user values but no \"sortv\" attributes are defined.",
                    g.name
                ),
            );
        }
    }

    // :108-131 — build gs (the rectangles) + children (the owners) + vals
    let mut gs: Vec<Boxf> = Vec::new();
    let mut kids: Vec<Kid> = Vec::new();
    let mut vals: Vec<u32> = Vec::new();
    for &subg in &children {
        gs.push(st.graphs[subg].bb);
        if cattr {
            // late_int(subg, cattr, 0, 0) — the cluster's own sortv value
            // through agxget (own value else the inherited default, empty
            // when unset)
            vals.push(late_int(
                g.attr(&st.graphs[subg].path, AttrCat::Graph, "sortv")
                    .unwrap_or_default(),
            ));
        }
        kids.push(Kid::Graph(subg));
    }
    // :120-131 — the claim loop (the `nv-nvs > 0` gate skips it entirely)
    if nv > nvs {
        for (id, _) in g.iter_local_nodes(&st.graphs[gi].path) {
            if st.node[id].owner.is_some() {
                continue; // ND_alg(n) — claimed by a deeper level
            }
            st.node[id].owner = Some(gi);
            // the rectangle is the DRAWN SIZE (ND_xsize/ND_ysize, types.h
            // :537-538), the attribute+label-fit box from common_init_node
            gs.push(((0.0, 0.0), (nd_xsize(st, id), nd_ysize(st, id))));
            if vattr {
                vals.push(late_int(g.node_attr(id, "sortv").unwrap_or_default()));
            }
            kids.push(Kid::Node(id));
        }
    }

    // :133-137 — putRects(LIST_SIZE(&gs), LIST_IS_EMPTY ? NULL : FRONT, &pinfo)
    pinfo.vals = if vals.is_empty() { None } else { Some(vals) };
    let pts = pack::put_rects(&gs, &pinfo);

    // :139 — rootbb starts at the DBL_MAX extremes
    let mut rootbb: Boxf = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));

    // :142-166 — the reposition loop.  C dereferences pts[i] UNCHECKED
    // (osageinit.c:143-146) when putRects returned NULL on a non-empty gs —
    // the packmode=aspect SEGFAULT (probe rc 139, silent, zero stdout); the
    // port aborts loudly (the A6 crash-for-crash class, pinned at
    // tests/osage_c.rs `packmode_aspect_is_a_loud_defined_abort`).
    let pts = match pts {
        Some(pts) => pts,
        None => {
            if gs.is_empty() {
                Vec::new() // the harmless NULL (DualClaimCornerRule): the loop body never runs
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
        // add_pointf both corners
        bb.0.0 += p.0;
        bb.0.1 += p.1;
        bb.1.0 += p.0;
        bb.1.1 += p.1;
        // EXPANDBB (geomprocs.h:65 via expandbbf :60-67) — plain MIN/MAX per
        // side (all comparisons FALSE against -inf/nan: the parent box
        // ignores a poisoned child, DualClaimCornerRule)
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
            // ND_coord(n) = mid_pointf(bb.LL, bb.UR) — the node's CENTER in
            // its own level's frame (C's `if (n)` NULL test is dead: the
            // children entries were appended non-NULL)
            st.node[n].coord = ((bb.0.0 + bb.1.0) / 2.0, (bb.0.1 + bb.1.1) / 2.0);
        }
    }

    // :168-181 — the label WIDTH-only growth (the C comment "height of label
    // is added below" at :176 is STALE AND WRONG — no y adjustment exists)
    if let Some(l) = &st.graphs[gi].label {
        let pt = l.dimen;
        if total == 0 {
            rootbb = ((0.0, 0.0), pt); // the label dimen IS the whole box
        }
        let d = pt.0 - (rootbb.1.0 - rootbb.0.0);
        if d > 0.0 {
            let d = d / 2.0;
            rootbb.0.0 -= d;
            rootbb.1.0 += d;
        }
    }

    // :183-187 — the depth-halved margin (the unsigned int over the double
    // 2.0) + the cluster-label border (y only; the x axis NEVER grows)
    let margin = if depth > 0 { pinfo.margin as f64 / 2.0 } else { 0.0 };
    rootbb.0.0 -= margin;
    rootbb.1.0 += margin;
    rootbb.0.1 -= margin + st.graphs[gi].border[BOTTOM_IX].1;
    rootbb.1.1 += margin + st.graphs[gi].border[TOP_IX].1;

    // :194-220 — translate so rootbb.LL is origin (every child: clusters'
    // GD_bb and nodes' ND_coord alike)
    for (i, kid) in kids.iter().enumerate() {
        if i < st.graphs[gi].children.len() {
            let Kid::Graph(subg) = kid else { unreachable!() };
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
    // :222-223 — GD_bb(g) = {.UR = sub_pointf(rootbb.UR, rootbb.LL)} (LL left
    // AT THE ORIGIN — the reposition-depth-0 no-op and spline_edges0's
    // documented assumption)
    st.graphs[gi].bb = ((0.0, 0.0), (rootbb.1.0 - rootbb.0.0, rootbb.1.1 - rootbb.0.1));
    Ok(())
}

/// The `children` list's payload: a subcluster box or a claimed node.
#[derive(Clone, Copy)]
enum Kid {
    Graph(usize),
    Node(NodeId),
}

/// `agnnodes(g)` over the model path (the nodes installed in that subgraph).
fn agnnodes(g: &Graph, path: &[usize]) -> usize {
    g.iter_local_nodes(path).count()
}

/// `ND_xsize(n)` (types.h:537) = ND_lw + ND_rw.
/// cgraph's out-list order (edge.c:388-402, `agedgeseqcmpf`): each node's
/// out-edges walk in (head AGSEQ, edge AGSEQ) order — creation order only
/// WITHIN one (tail, head) pair.  `agfstout`/`agnxtout` iterate that dict,
/// so every C per-tail walk in this engine (osageinit.c:57-62,
/// neatosplines.c:749/:757/:638/:652, ortho.c:1245, routespl.c:855) sees
/// this permutation; the port's per-tail walks must too.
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

/// `ND_ysize(n)` (types.h:538) = ND_ht.
pub(crate) fn nd_ysize(st: &Osage, n: NodeId) -> f64 {
    st.node[n].ht
}

/// `late_int(obj, attr, 0, 0)` (utils.c:40-53) with osage's (0, 0) pair:
/// empty → 0; strtol base-10 PREFIX; zero consumption or LONG overflow →
/// the default 0 (NOT a clamp — "999999999999" → 0); negative → the minimum
/// 0.  C's `p[0] == '\0'` empty test is the caller's `unwrap_or_default`.
fn late_int(raw: &str) -> u32 {
    if raw.is_empty() {
        return 0;
    }
    match crate::common::strconv::c_strtol(raw) {
        Some(v) if v <= i32::MAX as i64 => v.max(0) as u32,
        _ => 0,
    }
}

/// `getPack` (pack.c:1269-1282) over a model path — osage calls it with the
/// (dflt 4, not_def 4) pair, so `not_def` never survives (the value is
/// always one of the two).
fn get_pack(g: &Graph, path: &[usize], not_def: i32, dflt: i32) -> i32 {
    let mut v = not_def;
    if let Some(p) = g.attr(path, AttrCat::Graph, "pack") {
        let matched_nonneg = match sscanf_int(p) {
            Some(i) if i >= 0 => {
                v = i;
                true
            }
            // sscanf matched a negative value: C's `&& i >= 0` fails and the
            // `else if (*p == 't' ...)` still runs on the same bytes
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

/// C `sscanf(p, "%d", &i) == 1` — leading whitespace, optional sign, digits;
/// 32-bit store (the pack.rs helper's shape over c_strtol).
fn sscanf_int(p: &str) -> Option<i32> {
    crate::common::strconv::c_strtol(p).map(|v| v as i32)
}

// ---------------------------------------------------------------------------
// reposition (osageinit.c:236-278)
// ---------------------------------------------------------------------------

/// `reposition` (osageinit.c:236-278): the ROOT call (depth 0) shifts
/// NOTHING (both shift blocks are depth-gated, :247/:263) because layout
/// left the root's LL at the origin; each cluster level shifts its OWN nodes
/// (the `PARENT(n) == g` test, :249 — the ND_alg store read back) and its
/// direct subcluster boxes by ITS GD_bb.LL, then recurses — coordinates land
/// in ROOT-absolute points, accumulated level by level.
fn reposition(st: &mut Osage, gi: usize, depth: usize) {
    let bb = st.graphs[gi].bb;
    if depth != 0 {
        for id in 0..st.node.len() {
            // C walks agfstnode(g) testing PARENT(n) == g; the owner store is
            // a function, so the whole-table scan sees the same set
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

// ---------------------------------------------------------------------------
// the post stage + the emit rows
// ---------------------------------------------------------------------------

/// The PostState build ([`neato_post::PostState`]) from the engine's records.
fn build_post_state(g: &Graph, st: &Osage, state_gvsplines: bool) -> PostState {
    let n_nodes = g.iter_nodes().count();
    PostState {
        live: Vec::new(), // osage never deletes a node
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
        // GD_rankdir's low bits stay 0 (osage's plugin flags are 0 —
        // `rankdir << 2`, input.c:655), so flip is false and the post
        // translate offset is the root bb's LL however `rankdir=` is set.
        rankdir: 0,
        // `State = GVSPLINES` rides splineEdges' tail (the port's
        // [`Osage::state_gvsplines`]); splines="" never runs it.
        state_gvsplines,
        concentrate: st.concentrate,
        et: st.graphs[0].edge_type,
        has_labels: st.has_labels,
        edge_labels_done: false,
        force: {
            // late_bool(gp, force, true) (postproc.c:568) — the shared
            // map_bool
            if g.attr_def(&[], AttrCat::Graph, "forcelabels").is_none() {
                true
            } else {
                crate::common::map_bool(
                    g.attr(&[], AttrCat::Graph, "forcelabels").unwrap_or_default(),
                )
            }
        },
    }
}

/// The emit-row fill — the placed geometry moves onto
/// [`crate::cgraph::model::Layout`] (the dot engine's `attach_layout_rows`
/// twin).  Renderers stay engine-blind (P23).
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
    // `cluster_paths`/`clusters` hold GD_clust(root)'s entries — the arena's
    // clusters, the root (graphs[0]) excluded; the arena is preorder, which
    // is GD_clust's discovery order
    g.layout.cluster_paths = st.graphs[1..].iter().map(|r| r.path.clone()).collect();
    // the post pass OWNS the final boxes and the placed label positions
    // (place_graph_label/translate_bb wrote post.graphs); the engine's rows
    // are the pre-translate inputs
    g.layout.clusters = st.graphs[1..]
        .iter()
        .zip(post.graphs[1..].iter())
        .map(|(_row, posted)| ClusterGeom {
            bb: posted.bb,
            label_pos: posted.label.as_ref().map(|l| l.pos),
            label_dimen: posted.label.as_ref().map(|l| l.dimen),
        })
        .collect();
    // GD_label(root)->pos/dimen (output.c:239-247): the attach gate is the
    // label RECORD's non-empty text; place_root_label's placed pos rides the
    // post state's copy
    if st.graphs[0].label.as_ref().is_some_and(|l| !l.text.is_empty()) {
        g.layout.root_label_pos = post.graphs[0].label.as_ref().map(|l| l.pos);
        g.layout.root_label_dimen = post.graphs[0].label.as_ref().map(|l| l.dimen);
    }
    let vertices_declared = g.attr_def(&[], AttrCat::Node, "vertices").is_some();
    for id in 0..n_nodes {
        g.layout.pos[id] = Some(post.nodes[id].coord);
        // ND_xlabel(n)->pos, only when the solver set it (output.c:309-313)
        g.layout.node_xlabel_pos[id] = post.nodes[id]
            .xlabel
            .as_ref()
            .filter(|l| l.set)
            .map(|l| l.pos);
        // the NodeGeom projection: the emit-time ND_bb is the box around the
        // PLACED center (emit.c:4140-4143), from the post-pass lw/rw/ht pair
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
        // the record leaf boxes (output.c:213-224), node-relative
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
        // the `vertices` attach rows (output.c:320-345) — only under a
        // declared `vertices`, only for the poly_init shapes (isPolygon is
        // `initfn == poly_init`, shapes.c:1928)
        if vertices_declared && st.node[id].shape_field.is_none() {
            match shape::bind_shape(&st.node[id].shape_name) {
                Some(shape::ShapeBind::Matched(_b, template)) => {
                    let label = st.node[id].label.clone().unwrap_or_default();
                    let width = text::late_double_node(g, id, "width", shape::DEFAULT_NODE_WIDTH, shape::MIN_NODE_WIDTH);
                    let height = text::late_double_node(g, id, "height", shape::DEFAULT_NODE_HEIGHT, shape::MIN_NODE_HEIGHT);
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
                    let width = text::late_double_node(g, id, "width", shape::DEFAULT_NODE_WIDTH, shape::MIN_NODE_WIDTH);
                    let height = text::late_double_node(g, id, "height", shape::DEFAULT_NODE_HEIGHT, shape::MIN_NODE_HEIGHT);
                    let (info, _space) =
                        shape::poly_init_desc(g, id, &template, desc, &label, width, height);
                    g.layout.polygon[id] = Some(PolyEmit {
                        vertices: info.vertices.clone(),
                        sides: info.sides,
                        width: st.node[id].width_in,
                        height: st.node[id].height_in,
                    });
                }
                // point/epsf never carry vertices; Unknown binds box, which
                // IS a poly_init shape
                Some(shape::ShapeBind::GeometryOnly("point", _, _)) => {}
                Some(shape::ShapeBind::Unknown) => {
                    let label = st.node[id].label.clone().unwrap_or_default();
                    let width = text::late_double_node(g, id, "width", shape::DEFAULT_NODE_WIDTH, shape::MIN_NODE_WIDTH);
                    let height = text::late_double_node(g, id, "height", shape::DEFAULT_NODE_HEIGHT, shape::MIN_NODE_HEIGHT);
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
        // ED_spl as the post pass left it (translate_drawing's map_edge ran
        // on the PostState copy)
        if let Some(spl) = &post.edges[e].spl {
            g.layout.splines[e] = Some(Spline {
                list: spl.clone(),
                bb: ((0.0, 0.0), (0.0, 0.0)),
            });
        }
        // output.c:377-396 — the lp/head_lp/tail_lp rows print whenever the
        // record exists (no set gate); the xlp rows carry the set gate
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

// ---------------------------------------------------------------------------
// the engine's state tables
// ---------------------------------------------------------------------------

/// The engine's records (design §3.1's per-engine tables, the patchwork
/// precedent).
pub(crate) struct Osage {
    /// the graph arena (preorder; `[0]` is the root).
    pub(crate) graphs: Vec<GraphRow>,
    /// the node rows, indexed by `NodeId`.
    pub(crate) node: Vec<NodeRow>,
    /// the edge rows, indexed by root-edge order.
    pub(crate) edge: Vec<EdgeRow>,
    /// `GD_has_labels(root)` (one level — `agraphof` is the root for every
    /// node/edge on this engine's paths).
    pub(crate) has_labels: u8,
    /// `GD_nodesep(root)` — graph_init's points() round trip (input.c:680);
    /// the multiedge fan reads it (routespl.c:1006).
    pub(crate) nodesep: f64,
    /// `esepFactor(g)` — splineEdges' first read (the Expand the obstacle
    /// builder and the touch warning consume).
    pub(crate) margin: crate::layout::neato::adjust::Expand,
    /// `State` (globals.h:66) — `GVSPLINES` after splineEdges' tail.
    pub(crate) state_gvsplines: bool,
    /// C's process global `Concentrate` (input.c:700-701): the drawing pass
    /// routes only the representative of each equivalence class
    /// (neatosplines.c:223/:693, routespl.c:988).
    pub(crate) concentrate: bool,
}

impl Osage {
    fn new(g: &Graph) -> Self {
        // input.c:680-682 — GD_nodesep(g) = POINTS(late_double(g, "nodesep",
        // 0.25, 0.02)), POINTS(a) = ROUND(a * POINTS_PER_INCH) (geom.h:62)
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
                g.attr(&[], AttrCat::Graph, "concentrate").unwrap_or_default(),
            ),
        }
    }
}




