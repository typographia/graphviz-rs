//! `dotinit.c` — the dot engine's init and phase sequencer, 1:1 with the C
//! file's functions.
//!
//! # What runs (the wiring truth, updated at T3)
//!
//! `dotLayout` (dotinit.c:296-341) runs: `setEdgeType` + `setAspect` +
//! `dot_init_subg` + `dot_init_node_edge`, then the **real** `dot_rank`
//! (dotinit.c:306 — `super::rank::dot_rank`, the whole rank.c incl. the
//! network simplex of `super::ns` and the full `mark_clusters`), then the
//! `phase` early returns with `attach_phase_attrs`.  The remaining phases —
//! `dot_mincross` (T4), `dot_position` (T5), `dot_sameports`/`dot_splines`
//! (T6) — are fast-graph/geometry work whose effects never reach the model
//! the canonical writer reads; M0's corpus-wide proof (parse→write differs
//! from `dot -Tcanon` exactly on the induction files) is what bounds the
//! wired slice.  Their entry points exist in full, compiled, and are
//! unwired (`#[allow(dead_code)]` with their caller anchors).
//!
//! # Diagnostics (controller pre-rulings T2-R1 / T3-R1 / DEV-005)
//!
//! * C's `GV_INFO` phase traces (dotinit.c:305, 311, 320;
//!   `util/debug.h:14-25`) are `Verbose`-gated **and timestamped** (wall
//!   clock) — nondeterministic in C itself, outside the ε=0 domain.  The
//!   port does not emit them; this doc is the record of that unported trace
//!   channel.  rank.c:561's `Maxrank = …, minrank = …` `fprintf` (no
//!   timestamp) is the same ruling class — controller pre-ruling T3-R1 —
//!   recorded in `super::rank`'s module docs, not emitted.
//! * The `Unknown "splines" value` warning (`edgeType`, utils.c:1420) and the
//!   aspect warning (`super::aspect`) are recorded in the `LayoutCtx`
//!   diagnostics sink — the `agerr` channel — whose printing is T8's
//!   diagnostics completion; until then the port's stderr stays the DEV-005
//!   ordered *subset* of C's, byte-identical to M0's.
//! * The unknown-shape warning (`user_shape`, shapes.c:3961) stays
//!   render-side (rich), so the canon path's stderr is unchanged;
//!   `common_init_node` carries only the geometry half.
//!
//! # The cleanup family (dotinit.c:102-194) — Rust drop/no-op analogs
//!
//! C calls `dot_cleanup` only after emit (`gvFreeLayout`, gvlayout.c:113-115;
//! gvevent.c:470 — Ruling P25): `free_virtual_node_list`/
//! `free_virtual_edge_list` free the fast graph (`delete_fast_edge` + the
//! pair records), `dot_cleanup_node` frees the elists/labels/shape,
//! `dot_cleanup_graph` frees `GD_drawing`/`GD_clust`/`GD_rank`/`GD_comp`/
//! `GD_rankleader`, walking subgraphs first.  `crate::layout::dot::state`'s
//! arenas are plain owned `Vec`s dropped with the `DotState` — the same
//! releases, ordered by drop.  `crate::gvc::DotEngine::cleanup` documents
//! the vtable fidelity.
//!
//! # Not ported
//!
//! * `fastn` (dotinit.c:198-204) and `dumpRanks` (:208-228) are `#ifdef
//!   DEBUG` bodies — not compiled into the reference build at all; there is
//!   nothing behavioral to port.
//! * `initSubg`/`attachPos`/`resetCoord`/`copyCluster`/`copyClusterInfo`
//!   (:343-431) serve `doDot`'s pack branch only — T7 (the branch is the P24
//!   loud boundary in `do_dot`).

use crate::cgraph::model::{AttrCat, Graph, NodeId};
use crate::common::shape::{self, text};
use crate::layout::dot::rank;
use crate::layout::dot::state::{
    self, DotState, EdgeInfo, EdgeIx, GraphIx, NodeInfo, VNodeId, CL_CROSS, DOT_ROOT,
    EDGETYPE_COMPOUND, EDGETYPE_CURVED, EDGETYPE_LINE, EDGETYPE_NONE, EDGETYPE_ORTHO,
    EDGETYPE_PLINE, EDGETYPE_SPLINE,
};
use crate::layout::{DiagLevel, Diagnostics, LayoutCtx, LayoutFailure};

/// const.h:142 — the pack margin default (`getPack(g, -1, CL_OFFSET)`).
const CL_OFFSET: i32 = 8;

// ---------------------------------------------------------------------------
// dot_init_subg / dot_init_node_edge (dotinit.c:28-100)
// ---------------------------------------------------------------------------

/// `dot_init_subg` (dotinit.c:28-41): bind a record per graph, preorder.
/// The port's `agbindrec` is the [`state::GraphInfo`] arena entry; `GD_dotroot`'s
/// write (dotinit.c:35-36) is the constant [`state::DOT_ROOT`] (pack
/// components would repoint it — T7).  With the root record in place this
/// also runs `graph_init`'s `GD_drawing` slice (input.c:600-711) — C runs it
/// inside `gvLayoutJobs`, before the engine plugin call.  `ctx` receives
/// graph_init's process-global write (`Concentrate`, input.c:700-701).
pub fn dot_init_subg(g: &Graph, st: &mut DotState, ctx: &mut LayoutCtx) {
    dot_init_subg_at(g, st, ctx, &[]);
}

/// [`dot_init_subg`] rooted at a subgraph — the pack branch's
/// `dotLayout(sg)`.  `GD_dotroot(agroot(sg)) = sg` (dotinit.c:35-36) is what
/// makes the component the layout root; the port spells that as
/// `DOT_ROOT`'s path being `scope`, so every `st.graph(DOT_ROOT)` read
/// addresses the component's record.  The record fill is
/// [`state::component_init`] (`initSubg`), not `graph_init`.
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
    // `dotLayout(sg)` binds `sg` and its own subtree, never the root's other
    // children: start the walk at the scoped graph value.
    visit(g.subgraph(scope), &mut scope.to_vec(), st, None);
    if scope.is_empty() {
        state::graph_init(g, st, ctx);
    } else {
        state::component_init(g, st, scope);
    }
}

/// `dot_init_node` (dotinit.c:44-56): `common_init_node` +
/// `gv_nodesize` + the elist allocations + `ND_UF_size(n) = 1`, then the
/// emit-readable projection (design §3.2's `node_bb`/`ht`/`lw`/`rw` row, the
/// first engine producer — ruled at the T1.5 review).
fn dot_init_node(g: &mut Graph, st: &mut DotState, id: NodeId, diag: &mut Diagnostics) {
    let (label, width, height) = common_init_node(g, st, id, diag);
    // gv_nodesize(n, GD_flip(agraphof(n))) (dotinit.c:49; utils.c:1536-1547).
    // C-exact: the flag is live at this point — the position and spline phases
    // read the sizes BEFORE `translate_drawing` resets them with
    // `gv_nodesize(v, false)` (postproc.c:163; readers position.c:264/:277/
    // :300, dotsplines.c:282/:403/:971-972/:1091) — so a flipped rankdir
    // derives lw/rw from ND_height and ht from ND_width.  `agraphof(n)` is the
    // root graph for every node this walk touches; `graph_init` already
    // carries rankdir's low bit as `GD_flip` on `DOT_ROOT`.
    let (lw, rw, ht) = if st.graph(DOT_ROOT).flip() {
        shape::gv_nodesize(height, width) // utils.c:1538-1542's swapped pair
    } else {
        shape::gv_nodesize(width, height)
    };
    let node = &mut st.node[id];
    node.label = label;
    node.lw = lw;
    node.rw = rw;
    node.ht = ht;
    // ND_width/ND_height live on the node record (see the field docs)
    node.width_in = width;
    node.height_in = height;
    node.uf_size = 1; // ND_UF_size(n) = 1
    // alloc_elist(4/4/2/2/2, …): capacity hints over empty lists.  The
    // flat_out slot's non-NULL *pointer* is a real state bit flat.c tests
    // (`state::NodeInfo::flat_out_list`), and ND_other's is
    // [`state::NodeInfo::other_list`] (resetRW and the collector gate on
    // it, dotsplines.c:189/:312/:318).
    node.flat_out_list = true;
    node.other_list = true; // alloc_elist(2, ND_other(n)) (dotinit.c:53)
    let geom = crate::cgraph::model::NodeGeom {
        // ND_bb's projection: C writes the field at emit time from the
        // placed coordinate (emit.c:4140-4143: `LL = coord - (lw, ht/2)`,
        // `UR = coord + (rw, ht/2)`); until the position phase places nodes
        // (T5) `ND_coord` is the zero-initialized origin, which is the box
        // stored here.  T5 refreshes the table.
        bb: ((0.0 - lw, 0.0 - ht / 2.0), (rw, ht / 2.0)),
        ht,
        lw,
        rw,
    };
    g.layout.node_geom[id] = Some(geom);
}

/// `dot_init_edge` (dotinit.c:58-86): `common_init_edge`'s label half, then
/// the dotgen edge numbers.
fn dot_init_edge(g: &Graph, st: &mut DotState, i: EdgeIx, diag: &mut Diagnostics) {
    let label = common_init_edge(g, st, i, diag);
    let e = &mut st.edge[i];
    e.label = label;
    // ED_weight(e) = late_int(e, E_weight, 1, 0)
    e.weight = late_int_edge(g, i, "weight", 1, 0) as i32;
    let tailgroup = text::late_string_node(g, g.edges[i].tail, "group", "");
    let headgroup = text::late_string_node(g, g.edges[i].head, "group", "");
    e.count = 1;
    e.xpenalty = 1;
    // `tailgroup[0] && (tailgroup == headgroup)`: C compares *pointers* —
    // `late_string` returns the shared default for empty/absent values and
    // cgraph-interned refstrs otherwise, so pointer equality is content
    // equality, and `tailgroup[0]` rules out the shared-empty case.
    if !tailgroup.is_empty() && tailgroup == headgroup {
        e.xpenalty = CL_CROSS;
        e.weight *= 100;
    }
    if nonconstraint_edge(g, i) {
        e.xpenalty = 0;
        e.weight = 0;
    }
    // ED_showboxes: late_int(…, 0, 0) clamped to UCHAR_MAX
    e.showboxes = late_int_edge(g, i, "showboxes", 0, 0).clamp(0, u8::MAX as i64) as u8;
    e.minlen = late_int_edge(g, i, "minlen", 1, 0) as i32;
}

/// `dot_init_node_edge` (dotinit.c:88-100): the node loop, then the
/// `agfstout` edge loop (per tail in creation order, out-edges by
/// `(head AGSEQ, edge AGSEQ)`).
pub fn dot_init_node_edge(g: &mut Graph, st: &mut DotState, diag: &mut Diagnostics) {
    dot_init_node_edge_at(g, st, diag, &[]);
}

/// [`dot_init_node_edge`] over a subgraph's node dict — C's
/// `for (n = agfstnode(g); …)` plus `agfstout(g, n)` on the pack
/// component.  The tables stay ARENA-sized (a component's nodes keep their
/// global `NodeId`, so `st.node`/EdgeIx indexing is unchanged); only the
/// initialization walks are scoped, and the component's induced edge set is
/// what `graph_out_edges(DOT_ROOT, …)` resolves through the model dict
/// (`node_induce` installed it).
pub fn dot_init_node_edge_at(
    g: &mut Graph,
    st: &mut DotState,
    diag: &mut Diagnostics,
    scope: &[usize],
) {
    let n = g.iter_nodes().count();
    st.node = vec![NodeInfo::default(); n];
    st.n_real_nodes = n;
    // the emit-surface projection table, sized per node (design §3.2's
    // `node_bb`/`ht`/`lw`/`rw` row)
    g.layout.node_geom = vec![None; n];
    let members: Vec<NodeId> = g.iter_local_nodes(scope).map(|(id, _)| id).collect();
    for &id in &members {
        dot_init_node(g, st, id, diag);
    }
    // `common_init_edge`'s tail: `chkPort`'s warnings reach stderr inside the
    // edge walk below.  Nothing else in either loop prints, so collecting and
    // printing them here — before the edge numbers, in the same `agfstout`
    // order — is the same byte stream.  (The port *resolution* of the ports
    // themselves stays render-side until T6; see [`state::EdgeInfo`].)
    shape::warn_unrecognized_ports(g);
    let e_n = g.edges.len();
    st.edge = (0..e_n)
        .map(|i| EdgeInfo {
            tail: g.edges[i].tail,
            head: g.edges[i].head,
            ..EdgeInfo::default()
        })
        .collect();
    st.n_real_edges = e_n;
    // `agfstout`'s per-tail walk through the shared index (F3): one
    // bucket per tail instead of an all-edges filter per node — the same
    // indices in the same `(head AGSEQ, edge AGSEQ)` order.
    for &tail in &members {
        for i in state::graph_out_edges(st, g, DOT_ROOT, tail) {
            dot_init_edge(g, st, i, diag);
        }
    }
}

// ---------------------------------------------------------------------------
// common_init_node / common_init_edge (utils.c:427-455, 460-568)
// ---------------------------------------------------------------------------

/// C `common_init_node` (utils.c:427-455), geometry+label half: the
/// `width`/`height` `late_double`s, `bind_shape`, `make_label`, the `xlabel`
/// bit, and the shape `initfn` (`poly_init`/`record_init`).  Returns the
/// label plus the shape's final `ND_width`/`ND_height` (inches) — the values
/// `poly_init`/`record_init` store back.  The `ND_showboxes` byte it also
/// sets is carried from T6 (nothing reads it before the spline router); the
/// unknown-shape warning stays render-side (module docs).
fn common_init_node(
    g: &Graph,
    st: &mut DotState,
    id: NodeId,
    diag: &mut Diagnostics,
) -> (Option<state::Label>, f64, f64) {
    let font = text::node_font(g, id);
    let raw_label = g.node_attr(id, "label").unwrap_or("").to_string();
    // `shapeOf(n)` is read before the label in C too (bind_shape at
    // utils.c:433, `shapeOf(n) == SH_RECORD` at 438)
    let shape_name = text::late_nnstring_node(g, id, "shape", "ellipse");
    // bind_shape's `shapefile` rewrite (shapes.c:3975-3979) runs
    // before shapeOf, so a resolvable shapefile makes the label non-record
    let shape_name = shape::effective_shape_name(g, id, &shape_name);
    let mut html_diag = shape::html::HtmlDiag::new(true);
    let mut label = make_node_label(g, id, &font, &raw_label, shape_name, &mut html_diag);
    // `N_xlabel && (str = agxget(n, N_xlabel)) && str[0]` (utils.c:443-447):
    // the record `make_label` made, plus GD_has_labels(agraphof(n)) |=
    // NODE_XLABEL
    if g.attr_def(&[], AttrCat::Node, "xlabel").is_some()
        && !g.node_attr(id, "xlabel").unwrap_or("").is_empty()
    {
        st.note_labels(crate::cgraph::model::has_labels::NODE_XLABEL);
        let raw_x = g.node_attr(id, "xlabel").unwrap_or("").to_string();
        // `make_label(n, str, aghtmlstr(str), false, fi…)` (labels.c:110):
        // the plain arm runs `strdup_and_subst_obj0` + the entity fold +
        // `make_simple_label`; an HTML-like xlabel takes the same
        // make_html_label arm as the main label.  `\L` reads the just-made
        // main label (utils.c:441 assigns ND_label before :443-447 reads
        // the xlabel).
        st.node[id].xlabel = Some(text::make_node_xlabel(
            g,
            id,
            &font,
            &raw_x,
            Some(&label.text),
            &mut html_diag,
        ));
    }
    // C's `agmaxerr` counts every html `agerrorf` for the exit code
    // (DEV-009), the xlabel's included - it raises after the main label, so
    // the check has to follow both `make_label` calls
    if html_diag.error {
        diag.record_count_only(DiagLevel::Err);
    }
    let width = text::late_double_node(g, id, "width", shape::DEFAULT_NODE_WIDTH, shape::MIN_NODE_WIDTH);
    let height = text::late_double_node(g, id, "height", shape::DEFAULT_NODE_HEIGHT, shape::MIN_NODE_HEIGHT);
    // The init-time warning half of the shape stack (C raises it inside
    // bind_shape/poly_init, i.e. inside this same `common_init_node`):
    // `user_shape`'s once-per-name `using box for unknown shape`
    // (shapes.c:3961, bind time utils.c:433) and the usershape probes
    // (shapes.c:2021-2047 — `custom`'s shapefile, then any shape's
    // nonempty `image`).  The svg render side's rich emission rides the
    // same process-wide first-bind cache, so it stays single-warning.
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
        // shapes.c:2040-2047 — the `image` arm is poly_init's, so the
        // shapes with their own initfns (record, point) never read it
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
                    format!("No or improper image=\"{img}\" for node \"{}\"\n", g.node(id).name),
                );
            }
        }
    }
    // ND_shape(n)->fns->initfn(n): the shape sizing
    let (fw, fh, shape_field) = match shape::bind_shape(&shape_name) {
        None => {
            // record/Mrecord: `record_init` (shapes.c) — the port sizes the
            // field tree and returns the final width/height (the +1 height
            // kluge included).  T6b: the parsed tree is C's
            // `ND_shape_info(n)` (types.h:411) — the router's `record_path`
            // pboxfn reads its field boxes.
            let (w, h, root_field, bad) = shape::init_record(g, id, &label, &label.text);
            if bad {
                // shapes.c:3682 - record_init's agerrorf("bad label format %s\n")
                diag.record(DiagLevel::Err, format!("bad label format {}\n", label.text));
            }
            (w, h, Some(root_field))
        }
        // point_fns.initfn = point_init (shapes.c:252) — its own record
        Some(shape::ShapeBind::GeometryOnly("point", _t, _d)) => {
            let info = shape::point_init(g, id);
            (info.final_width, info.final_height, None)
        }
        // star_fns/cylinder_fns run poly_init with the poly_desc_t generators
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
        // epsf_fns.initfn = epsf_init (psusershape.c:100-120): the node's
        // size is the file's bounding box, and a failure leaves the
        // width/height attributes untouched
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
        // `user_shape`'s `Shapes[0]` box fallback (shapes.c:3961) — the
        // geometry half only; the render side owns the unknown-shape warning
        Some(shape::ShapeBind::Unknown) => {
            let template = shape::bind_box_template();
            let (w, h, space) = poly_size(g, id, &template, &label, width, height);
            label.space = space;
            (w, h, None)
        }
    };
    // utils.c:449-451 — `const int showboxes = imin(late_int(n, N_showboxes,
    // 0, 0), UCHAR_MAX); ND_showboxes(n) = (unsigned char)showboxes;` —
    // nothing in dotgen reads it before the spline router.
    st.node[id].showboxes =
        late_int_node(g, id, "showboxes", 0, 0).clamp(0, u8::MAX as i64) as u8;
    // ND_shape_info(n) — the record parse the router's record_path reads
    // (T6b additive landing; see [`state::NodeInfo::shape_field`])
    st.node[id].shape_field = shape_field;
    (Some(label), fw, fh)
}

/// `poly_init`'s sizing tail: the shape's final `ND_width`/`ND_height`
/// (inches — `poly_init` stores them back, shapes.c) and the label `space`.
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

/// C `make_label(n, str, aghtmlstr(str), shapeOf(n) == SH_RECORD, fi…)`
/// (labels.c:110-183) for a node: the record flag keeps the text raw, an
/// HTML-like value parses and sizes (the same `common::shape::html` calls
/// the render path makes — the algorithms are shared, this glue is the
/// engine's), and the plain path runs `strdup_and_subst_obj0` +
/// `htmlEntityUTF8` + `make_simple_label` ([`text::make_plain_label`]).
///
/// A failed HTML parse is C's rv==3 fatal arm (htmltable.c:1886-1890): the
/// label keeps its RAW text with `html = false` and **no spans** — nothing
/// is drawn (`emit_label` returns early on `nspans < 1`, labels.c:231-233)
/// and the node sizes as empty — with C's stderr errors and the
/// `in label of node …` continuation already printed.  (The node-name
/// revert this arm used to make is C's rv==2 no-expat path only,
/// htmltable.c:1892-1918 — unreachable in the reference build.)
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
                    // the node's own label: ND_label is not yet assigned at
                    // make_label time, so `\L` keeps its literal
                    subst: shape::html::SubstCtx::node(&g.name, &g.node(id).name),
                };
                let dimen = match &mut parsed {
                    shape::html::Label::Txt(t) => {
                        shape::html::size_html_txt(t, &env);
                        shape::html::finish_txt_box(t)
                    }
                    shape::html::Label::Tbl(t) => {
                        shape::html::size_html_tbl(t, &env);
                        // `agget(n, "pencolor")`/`"color"` (getPenColor)
                        shape::html::finish_tbl_box(
                            t,
                            shape::html::get_pen_color(
                                g.node_attr(id, "pencolor"),
                                g.node_attr(id, "color"),
                            ),
                        )
                    }
                    // an image body reaches sizing only through a cell; a
                    // whole-label image has no C production (htmlparse.y)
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
                // make_label appends the continuation when make_html_label
                // returned non-zero — warnings included (labels.c:148-154)
                if diag.raised() {
                    diag.prev(&format!("in label of node {}\n", g.node(id).name));
                }
            }
            None => {
                // the rv==3 fatal arm: raw text, html off, zero spans —
                // nothing drawn, the node sizes as empty
                label.html = false;
                label.text = raw.to_string();
                diag.prev(&format!("in label of node {}\n", g.node(id).name));
            }
        }
    } else if is_record {
        // make_label's `is_record` branch (labels.c:143-149): the record text
        // stays raw — `parse_reclbl`'s per-field `make_label` does the work
        label.text = raw.to_string();
    } else {
        label = text::make_plain_label(g, id, font, raw, true, None);
    }
    label
}

/// [`text::make_edge_label_named`] with the engine-side diagnostic wiring:
/// the html parse prints at raise time (like C's `agerr`) and an error
/// counts into the recorded-exit level (DEV-009).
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

/// `chkPort` (utils.c:487-505) resolved against the endpoint's shape — the
/// value half of `common_init_edge`'s port attach (utils.c:556/:564): the
/// shape's `portfn` on the `chk_port` split, with the caller's flip-adjusted
/// node box and the node's own rankdir.  The `unrecognized`/compass warnings
/// C prints here are the engine's [`shape::collect_unrecognized_ports`] walk
/// (same attribute state — the messages are identical and their place in the
/// stderr stream is fixed before any layout diagnostic).
fn chk_port_value(g: &Graph, st: &DotState, id: NodeId, raw: &str) -> shape::Port {
    // the shared `chkPort` value half (the once-rule extraction for osage's
    // `common_init_edge`): dot supplies the live node facts its own
    // `dot_init_node` produced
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
        st.node[id].label.as_ref(),
    )
}

/// `noClip` (utils.c:476-486): a declared, non-empty `tailclip`/`headclip`
/// value that does not mapbool to true.
fn no_clip(g: &Graph, i: EdgeIx, name: &str) -> bool {
    if g.attr_def(&[], AttrCat::Edge, name).is_some() {
        let raw = g.edges[i].attrs.get(name).unwrap_or("");
        if !raw.is_empty() {
            return !mapbool(raw);
        }
    }
    false
}

/// C `common_init_edge` (utils.c:460-568), label half: the `label` record
/// (`EDGE_LABEL` bit + `labelfloat`), the `xlabel` record (`EDGE_XLABEL`),
/// and the `headlabel`/`taillabel` records (`HEAD_LABEL`/`TAIL_LABEL`) — each
/// through `make_label` with the `initFontEdgeAttr`/`initFontLabelEdgeAttr`
/// font chain (utils.c:456-472: `fi` from `fontsize`/`fontname`/`fontcolor`,
/// `lfi` from `labelfontsize`/`labelfontname`/`labelfontcolor` falling back
/// to `fi`), then the ports (`chkPort`, the value half above).  The plain
/// label record feeds `class2`'s `label_vnode`; the exterior records are the
/// postproc/emit inputs.
fn common_init_edge(
    g: &Graph,
    st: &mut DotState,
    i: EdgeIx,
    diag: &mut Diagnostics,
) -> Option<state::Label> {
    let e = &g.edges[i];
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
    // `E_label && (str = agxget(e, E_label)) && str[0]`
    let raw = e.attrs.get("label").unwrap_or("");
    let declared = g.attr_def(&[], AttrCat::Edge, "label").is_some();
    let mut label = None;
    if declared && !raw.is_empty() {
        // initFontEdgeAttr (utils.c:518)
        let font = init_font_edge_attr();
        let l = make_edge_label_loud(g, e, &font, raw, None, "label", diag);
        st.note_labels(crate::cgraph::model::has_labels::EDGE_LABEL);
        // ED_label_ontop(e) = mapbool(late_string(e, E_label_float, "false"))
        st.edge[i].label_ontop = mapbool_attr(g, i, "labelfloat", "false");
        label = Some(l);
        fi = Some(font);
    }
    if g.attr_def(&[], AttrCat::Edge, "xlabel").is_some()
        && !e.attrs.get("xlabel").unwrap_or("").is_empty()
    {
        // initFontEdgeAttr (utils.c:527) + the record (utils.c:524-530)
        let font = fi.get_or_insert_with(init_font_edge_attr);
        st.note_labels(crate::cgraph::model::has_labels::EDGE_XLABEL);
        let raw_x = e.attrs.get("xlabel").unwrap_or("");
        // utils.c:524-530 — compiled after ED_label is assigned, so `\L`
        // reads the main label's text when the edge carries one
        // (labels.c:322-325)
        st.edge[i].xlabel = Some(make_edge_label_loud(
            g,
            e,
            font,
            raw_x,
            label.as_ref().map(|l| l.text.as_str()),
            "xlabel",
            diag,
        ));
    }
    if g.attr_def(&[], AttrCat::Edge, "headlabel").is_some()
        && !e.attrs.get("headlabel").unwrap_or("").is_empty()
    {
        // initFontLabelEdgeAttr (utils.c:534) + the record (utils.c:532-537)
        lfi = Some(init_font_label_edge_attr(&fi));
        st.note_labels(crate::cgraph::model::has_labels::HEAD_LABEL);
        let raw_h = e.attrs.get("headlabel").unwrap_or("");
        st.edge[i].head_label = Some(make_edge_label_loud(
            g,
            e,
            lfi.as_ref().unwrap(),
            raw_h,
            label.as_ref().map(|l| l.text.as_str()),
            "headlabel",
            diag,
        ));
    }
    if g.attr_def(&[], AttrCat::Edge, "taillabel").is_some()
        && !e.attrs.get("taillabel").unwrap_or("").is_empty()
    {
        // initFontLabelEdgeAttr (utils.c:541) + the record (utils.c:538-543)
        let lfi = lfi.get_or_insert_with(|| init_font_label_edge_attr(&fi));
        st.note_labels(crate::cgraph::model::has_labels::TAIL_LABEL);
        let raw_t = e.attrs.get("taillabel").unwrap_or("");
        st.edge[i].tail_label = Some(make_edge_label_loud(
            g,
            e,
            lfi,
            raw_t,
            label.as_ref().map(|l| l.text.as_str()),
            "taillabel",
            diag,
        ));
    }
    // utils.c:545-568 — the ports.  `str = agget(e, TAIL_ID); if (!str)
    // str = ""; if (str && str[0]) ND_has_port(agtail(e)) = true;
    // ED_tail_port(e) = chkPort(ND_shape(agtail(e))->fns->portfn,
    // agtail(e), str); if (noClip(e, E_tailclip)) ED_tail_port(e).clip =
    // false;` — and the head side the same with HEAD_ID/aghead.  chkPort's
    // `pt.name` is the post-colon part of the attribute (or the whole
    // attribute when there is no colon), whatever the portfn returned.
    for (attr, is_tail) in [("tailport", true), ("headport", false)] {
        let str: &str = g.edges[i].attrs.get(attr).unwrap_or("");
        let endpoint = if is_tail { e.tail } else { e.head };
        if !str.is_empty() {
            st.node[endpoint].has_port = true;
        }
        let mut port = chk_port_value(g, st, endpoint, str);
        // chkPort (utils.c:493-503): with a colon, `pt.name = cp+1` — the
        // substring AFTER the first colon (so "f0:n" records name "n");
        // without one, `pt.name = s` — the whole string.  shape::chk_port's
        // third element is exactly that.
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

/// `late_int(n, attr, dflt, min)` (utils.c:40-53) over a node image: the
/// node-side twin of [`late_int_edge`].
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

/// `late_int(e, attr, dflt, min)` (utils.c:40-53) over an edge image: the
/// `attrsym == NULL` case is "never declared at the root" (`agfindedgeattr`),
/// then the image's own value (empty → default), then `strtol` with the
/// `> INT_MAX` → default and `< min` → min clamps.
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

/// `late_double(e, attr, dflt, min)` (utils.c:56-70) over an edge image.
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

/// `late_nnstring(e, attr, dflt)` (utils.c:92-98) over an edge image.
fn edge_late_nnstring(g: &Graph, i: EdgeIx, name: &str, dflt: &str) -> String {
    match g.edges[i].attrs.get(name) {
        Some(raw) if !raw.is_empty() => raw.to_string(),
        _ => dflt.to_string(),
    }
}

/// `mapbool(late_string(e, attr, dflt))`.
fn mapbool_attr(g: &Graph, i: EdgeIx, name: &str, dflt: &str) -> bool {
    let raw = if g.attr_def(&[], AttrCat::Edge, name).is_some() {
        g.edges[i].attrs.get(name).unwrap_or(dflt)
    } else {
        dflt
    };
    mapbool(raw)
}

/// `mapbool` (utils.c:317-331 `mapBool(p, false)`): `false`/`no` → false,
/// `true`/`yes` → true, `atoi(p) != 0` **only when the first char is a
/// digit**, else the default (false).  So `"-1"` and `" 1"` are not true.
pub(crate) fn mapbool(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    if s.eq_ignore_ascii_case("false") || s.eq_ignore_ascii_case("no") {
        return false;
    }
    if s.eq_ignore_ascii_case("true") || s.eq_ignore_ascii_case("yes") {
        return true;
    }
    if s.as_bytes()[0].is_ascii_digit() {
        let digits = &s[..s.bytes().take_while(u8::is_ascii_digit).count()];
        return digits.parse::<i64>().map(|v| v != 0).unwrap_or(true);
    }
    false
}

/// `nonconstraint_edge` (class1.c:22-30, called from `dot_init_edge` at
/// dotinit.c:73 and from `class1` at class1.c:77): a declared, non-empty
/// `constraint` attribute that does not mapbool to true.
pub(crate) fn nonconstraint_edge(g: &Graph, i: EdgeIx) -> bool {
    if g.attr_def(&[], AttrCat::Edge, "constraint").is_some() {
        let constr = g.edges[i].attrs.get("constraint").unwrap_or("");
        if !constr.is_empty() && !mapbool(constr) {
            return true;
        }
    }
    false
}

// ---------------------------------------------------------------------------
// the phase attach + sequencer (dotinit.c:278-341)
// ---------------------------------------------------------------------------

/// `attach_phase_attrs` (dotinit.c:279-293): declare the node `rank`/`order`
/// defaults (`agnodeattr(g, name, "")` — `agattr_text`, which never sets the
/// writer's `print` bit; the port's `declare_attr` is that exact shape) and
/// write every node's value as `ITOS` (util/itos.h — the decimal spelling,
/// which is byte-identical to `i32` formatting).  `ND_rank` is the T3 fact
/// (real values since `dot_rank` runs); `ND_order` attaches at T4's
/// mincross.  The §6.6 oracle byte-pins for phase runs landed with T3
/// (tests/rank_c.rs), closing the T2-R4 deferral.
fn attach_phase_attrs(g: &mut Graph, st: &DotState, scope: &[usize], maxphase: i32) {
    g.declare_attr(&[], AttrCat::Node, "rank");
    g.declare_attr(&[], AttrCat::Node, "order");
    // `for (n = agfstnode(g); ...)` with `g` the LAYOUT graph: the root's
    // dict for a plain run, the component subgraph under `dotLayout(sg)`
    // (dotinit.c:475) — so a packed component only stamps its own nodes.
    // `realFillRanks`' fillers are live here (removeFill runs after
    // dot_position, dotinit.c:331) — a user node removeFill deleted is not
    // (phase 3 returns after it)
    let live: Vec<NodeId> = g.iter_local_nodes(scope).map(|(id, _)| id).collect();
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

/// `setEdgeType` (utils.c:1423-1438): the `splines` attribute's edge-type
/// bits, OR-ed into `GD_flags`.
fn set_edge_type(ctx: &mut LayoutCtx, g: &Graph, st: &mut DotState, default: u16) {
    let et = match g.attr(&[], AttrCat::Graph, "splines") {
        None => default,
        Some(s) if s.is_empty() => EDGETYPE_NONE,
        Some(s) => edge_type(ctx, &s, default),
    };
    st.graph_mut(DOT_ROOT).flags |= et;
}

/// `edgeType` (utils.c:1402-1421): the `splines` spellings; an unknown value
/// warns (`Unknown "splines" value: "%s" - ignored`) and keeps the default.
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
        // the ortho *router* is the dotsplines.c:32 P24 boundary — T6; the
        // flag itself is recorded here exactly like C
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

/// `dotLayout` (dotinit.c:296-341) — the phase sequencer, T2 slice.  C's
/// `setEdgeType`/`setAspect` precede `dot_init_subg` because the root's
/// `Agraphinfo_t` already exists (`graph_init` ran in `gvLayoutJobs`); the
/// port allocates its graph records in [`dot_init_subg`], so that walk runs
/// first here.  The three calls touch disjoint state (the `splines` attr
/// read, `GD_flags`, the aspect warning), so the observable order is
/// unchanged.
/// The sequencer hands the caller its [`DotState`]: the routed splines are
/// engine-internal (design §3.1) and the emit attach (T7a) has not landed,
/// so the oracle pin ([`super::dotsplines`]'s tests) reads them here.
/// `pub(crate)` so the engine's in-crate test modules can drive the whole
/// pipeline; the production callers drop the state.
pub(crate) fn dot_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<DotState, LayoutFailure> {
    dot_layout_at(g, ctx, &[])
}

/// [`dot_layout`] with the layout root at a subgraph — C's `dotLayout(sg)`
/// for one `cccomps` component (dotinit.c:475-482).  Every phase already
/// addresses the layout graph through `st.graph(DOT_ROOT)` and the
/// membership-scoped model walks, so the scope only has to pick the record
/// set (`dot_init_subg_at`) and the node/edge init (`dot_init_node_edge_at`);
/// the phases then see exactly the component's nodes and induced edges.
pub(crate) fn dot_layout_at(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    scope: &[usize],
) -> Result<DotState, LayoutFailure> {
    let mut st = DotState::new();
    // maxphase = late_int(g, agfindgraphattr(g, "phase"), -1, 1)
    let maxphase = state::late_int_graph_at(g, scope, "phase", -1, 1);
    dot_init_subg_at(g, &mut st, ctx, scope);
    set_edge_type(ctx, g, &mut st, EDGETYPE_SPLINE);
    super::aspect::set_aspect(ctx, g);
    dot_init_node_edge_at(g, &mut st, &mut ctx.diagnostics, scope);

    // GV_INFO("Starting phase 1 [dot_rank]") — the unported Verbose trace
    // (module docs).  The real dot_rank (dotinit.c:306):
    rank::dot_rank(ctx, g, &mut st)?;
    if maxphase == 1 {
        attach_phase_attrs(g, &st, scope, 1);
        return Ok(st);
    }
    // GV_INFO("Starting phase 2 [dot_mincross]") — dot_mincross
    // (dotinit.c:311-315): `const int rc = dot_mincross(g); if (rc != 0)
    // return rc;` — the port propagates the abort channel via `?`.
    super::mincross::dot_mincross(ctx, g, &mut st)?;
    if maxphase == 2 {
        attach_phase_attrs(g, &st, scope, 2);
        return Ok(st);
    }
    // GV_INFO("Starting phase 3 [dot_position]") — dot_position
    // (dotinit.c:320-326): `const int r = dot_position(g); if (r != 0)
    // return r;`.  A nonzero rc is dot_concentrate's alone (position.c:133,
    // wired at the T6 integration): C's agerrorf/-1 pair fails the job
    // before any output (doDot's `if (rc != 0) return rc`, dotinit.c:449-
    // 452), so the port reports it through the Aborted channel (conc.rs)
    // and rc stays 0 on the Ok path.
    let rc = super::position::dot_position(ctx, g, &mut st)?;
    if rc != 0 {
        return Err(LayoutFailure::Aborted {
            message: std::borrow::Cow::Borrowed("dot_position failed\n"),
            anchor: "dotinit.c:323",
        });
    }
    if maxphase == 3 {
        // dotinit.c:327-329 — `attach_phase_attrs(g, 2)` ("positions will
        // be attached on output") now that position has run.
        attach_phase_attrs(g, &st, scope, 2);
        return Ok(st);
    }
    // Then the NEW_RANK branch (dotinit.c:331-332) and dot_sameports
    // (dotinit.c:333, wired at the T6 integration) — sameport's port writes
    // are consumed by dot_splines, so they stay canon-invisible until the
    // router lands (exactly as in C between :333 and :334).
    if (st.graph(DOT_ROOT).flags & crate::layout::dot::state::NEW_RANK) != 0 {
        remove_fill(g, &mut st)?;
    }
    super::sameport::dot_sameports(ctx, g, &mut st, DOT_ROOT)?;
    // dotinit.c:334 — dot_splines (wired at the T6b integration).
    let rc = super::dotsplines::dot_splines(ctx, g, &mut st, DOT_ROOT)?;
    // dotinit.c:335-337 — `if (r != 0) return r;`.  C's nonzero rc exits
    // are orthoEdges (dotsplines.c:255-262) and make_flat_edge's
    // flat-adjacent rerun (:418-423, feeding make_flat_adj_edges'
    // dot_mincross/dot_position/dot_splines_ aborts); both paths are loud
    // P24 boundaries in the port before any rc can turn nonzero, so the
    // int channel is carried but never hot.
    debug_assert_eq!(
        rc, 0,
        "dotsplines.c:335 — nonzero dot_splines rc (ortho/aux-graph abort paths)"
    );
    // dotinit.c:338-339 — `if (mapbool(agget(g, "compound")))
    // dot_compoundEdges(g);` — wired at the T6b integration: the corpus
    // gate demanded it (custom-nested-cluster.gv carries compound=true,
    // and the T5 ruling stands — port the feature, never narrow the
    // corpus).  dot_compound_edges reroutes cluster-boundary-crossing
    // edges in place on ED_spl; the T7a emit attach reads them onward.
    if mapbool(g.attr(&[], AttrCat::Graph, "compound").unwrap_or("")) {
        super::compound::dot_compound_edges(ctx, g, &mut st)?;
    }
    Ok(st)
}

// ---------------------------------------------------------------------------
// doDot / dot_layout (dotinit.c:437-518)
// ---------------------------------------------------------------------------

/// `getPack` (pack.c:1215-1231): the `pack` attribute as a margin value — a
/// non-negative `%d` prefix wins, `t`/`T`-leading values take the default,
/// anything else keeps `not_def`.
fn get_pack(g: &Graph, not_def: i32, dflt: i32) -> i32 {
    let mut v = not_def;
    if let Some(p) = g.attr(&[], AttrCat::Graph, "pack") {
        // sscanf(p, "%d", &i) == 1: optional sign + at least one digit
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

/// `getPackModeInfo` (pack.c:1256-1263) → `parsePackModeInfo`'s head
/// (pack.c:1200-1234), reduced to the `mode == l_undef` test `doDot`'s
/// branch needs: the `packmode` attribute is absent, or its value starts
/// none of `array`/`aspect` and equals none of `cluster`/`graph`/`node`.
/// (The full `pack_info` parse is T7's, inside the refused branch.)
fn pack_mode_undef(g: &Graph) -> bool {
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

/// `doDot` (dotinit.c:437-508), T2 slice: without pack information —
/// `mode == l_undef && Pack < 0` (dotinit.c:445) — the plain `dotLayout`
/// path; the pack/`cccomps` branch (dotinit.c:453-506) is the T7 boundary
/// (controller pre-ruling T2-R5).  The corpus never reaches it: no corpus
/// file sets `pack` or `packmode` (verified by scan).  C reads
/// `getPackInfo(g, l_node, CL_OFFSET, &pinfo)` (dotinit.c:443) before the
/// branch — its only consumer is the refused branch's `pinfo`, so the port
/// reads the two values the branch test needs.
fn do_dot(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<DotState, LayoutFailure> {
    let pack = get_pack(g, -1, CL_OFFSET);
    let mode_undef = pack_mode_undef(g);
    if mode_undef && pack < 0 {
        return dot_layout(g, ctx);
    }
    // dotinit.c:449-472 — pack information is in play: the defaults are
    // filled in (the margin from `pack`, `mode = l_graph` when only the
    // margin was given) and the graph is decomposed into "connected"
    // components, where nodes are joined by an edge OR by sharing a
    // top-level cluster (`cccomps`, ccomps.c:437-499).
    let comps = crate::layout::support::ccomps::cccomps(g, &mut |m| {
        // ccomps.c:267-273 — the cluster-collision line: printed verbatim at
        // raise time, rc unchanged (the reference renders on)
        ctx.diagnostics.record(DiagLevel::Raw, m);
    });
    let ncc = comps.len();
    // dotinit.c:466-472 / :488-493: ONE component, or a `ratio` adjustment in
    // play, runs the plain `dotLayout(g)` — byte-identical to the no-pack
    // path (the component subgraphs cccomps builds are deleted again at
    // :501-504, so the model never shows them).  Probed: `pack=true` on a
    // connected graph, and `pack=true ratio=fill` on a disconnected one,
    // both match the same graph without `pack`.
    if ncc <= 1 || crate::render::plain::ratio_kind(g).is_some() {
        return dot_layout(g, ctx);
    }
    // dotinit.c:473-487 — the multi-component pack: per-component
    // `dotLayout(sg)`, then attachPos/packSubgraphs/resetCoord/
    // copyClusterInfo, then the component-subgraph cleanup (:501-504).
    pack_layout(g, ctx, &comps)
}

/// `doDot`'s pack branch (dotinit.c:473-504) — `ncc > 1` components and
/// `ratio_kind == R_NONE`.
///
/// C lays each component out through its own `Agraphinfo_t`, so a component
/// is a separate `dotLayout` run over the SAME node/edge records.  The port
/// runs `dot_layout_at` per component (global `NodeId`s keep the arenas
/// shared, exactly C's shared `node_t`s) and folds the rows back into one
/// root state for `dotneato_postprocess`.  Packing then moves each
/// component's nodes, splines and label positions; `resetCoord` writes the
/// inches back to points and `copyClusterInfo` moves the projected clusters'
/// boxes onto the originals.
fn pack_layout(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    comps: &[crate::layout::support::ccomps::CcComponent],
) -> Result<DotState, LayoutFailure> {
    use crate::layout::support::ccomps::{self, ComponentView};
    use crate::layout::support::pack::{self, PackInfo, PackMode};

    let ncc = comps.len();
    // ---- the component subgraphs and their layouts (dotinit.c:475-482) ----
    let mut views: Vec<ComponentView> = Vec::with_capacity(ncc);
    for (i, c) in comps.iter().enumerate() {
        let created: Vec<usize> = views.iter().map(|v: &ComponentView| v.path[0]).collect();
        views.push(ccomps::build_component(g, i, &c.members, &created));
    }
    let mut comp_states = Vec::with_capacity(ncc);
    for v in &views {
        comp_states.push(dot_layout_at(g, ctx, &v.path)?);
    }

    // ---- the merged root state -------------------------------------------
    // Built while the components are still in the model, so their GraphInfo
    // entries (and their projected clusters') exist for the packer's
    // membership walks; they are dropped again with the model subgraphs
    // below, before anything else reads `st.graphs`.
    let mut st = DotState::new();
    dot_init_subg(g, &mut st, ctx);
    // the first component entry — the components are the root's LAST
    // children, so their records (and their clusters') are the arena's tail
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
    for (v, cs) in views.iter().zip(&comp_states) {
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
        // `agraphof` writes land on the MAIN graph's record (see
        // `DotState::root_has_labels`), so the components' contributions
        // accumulate on the root
        st.root_has_labels |= cs.root_has_labels;
        st.edge_labels_done |= cs.edge_labels_done;
        // the component's own record set — its clusters, their boxes and
        // labels — moves into the merged tree under the same paths, so the
        // packer's `shiftGraph`/`compute_bb` walk them (C shares one record
        // per graph; the port's component states are separate arenas)
        merge_component_graphs(&mut st, cs, &v.path);
    }

    // C's main-graph `Agraphinfo_t` is ONE record shared by every component
    // run: `clip_and_install` grows `GD_bb(agroot)` (splines.c:243/:310)
    // through each component's routing, so the expansions accumulate on the
    // merged root here, starting from the zero-initialized record.  A
    // successful pack overwrites the box in `packSubgraphs`' `compute_bb`
    // (pack.c:1116); a FAILED one (packmode=aspect, whose `putGraphs` returns
    // NULL, pack.c:925-927) leaves exactly these values, as the reference
    // does.
    for cs in &comp_states {
        let bb = st.graph(DOT_ROOT).bb;
        let e = cs.main_root_bb;
        st.graph_mut(DOT_ROOT).bb = (
            (bb.0.0.min(e.0.0), bb.0.1.min(e.0.1)),
            (bb.1.0.max(e.1.0), bb.1.1.max(e.1.1)),
        );
    }

    // ---- attachPos (dotinit.c:358-369) -----------------------------------
    // the pack library works in inches through `ND_pos`
    for n in 0..n_nodes {
        st.node[n].pos = Some((
            st.node[n].coord.0 / crate::common::shape::POINTS_PER_INCH,
            st.node[n].coord.1 / crate::common::shape::POINTS_PER_INCH,
        ));
    }

    // ---- the pack (dotinit.c:483-486) ------------------------------------
    // `Pack = getPack(g, -1, CL_OFFSET)` / `mode = getPackModeInfo(g, l_undef,
    // &pinfo)` / `getPackInfo(g, l_node, CL_OFFSET, &pinfo)`, then the
    // defaults the branch fills in (:475-480)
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
        (if pack_margin < 0 { CL_OFFSET } else { pack_margin }) as u32
    };
    pinfo.fixed = None;
    pinfo.do_splines = true; // dotinit.c:474
    let mut layout = crate::cgraph::model::Layout::default();
    pack::pack_subgraphs(&mut st, g, &comp_gis, DOT_ROOT, &mut layout, &mut pinfo);

    // ---- resetCoord (dotinit.c:377-388) ----------------------------------
    for n in 0..n_nodes {
        if let Some(p) = st.node[n].pos.take() {
            st.node[n].coord = (
                p.0 * crate::common::shape::POINTS_PER_INCH,
                p.1 * crate::common::shape::POINTS_PER_INCH,
            );
        }
    }

    // ---- copyClusterInfo (dotinit.c:409-431) -----------------------------
    copy_cluster_info(&mut st, &views);

    // ---- the component-subgraph cleanup (dotinit.c:501-504) --------------
    ccomps::delete_components(g, &views);
    st.graphs.truncate(tree_end);
    let children = st.graph(DOT_ROOT).children.clone();
    st.graph_mut(DOT_ROOT).children = children.into_iter().filter(|&c| c < tree_end).collect();
    st.touch_model_all();
    Ok(st)
}

/// Fold one component state's GRAPH records (the component itself and its
/// projected clusters) into the merged tree: bounding boxes, label records,
/// label positions, border allowances and the child lists, all addressed by
/// model path.  C has one `Agraphinfo_t` per graph shared by every run; the
/// port's per-component `DotState` keeps its own, so the merge is what makes
/// the packer's `shiftGraph`/`compute_bb` see the cluster geometry.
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
            .filter_map(|&c| find(st, &cs.graph(c).path))
            .collect();
        let dst = st.graph_mut(dgi);
        dst.bb = src.bb;
        dst.label = src.label;
        dst.label_pos = src.label_pos;
        dst.border = src.border;
        dst.n_cluster = clusters.len();
        dst.clusters = clusters;
    }
}

/// `copyClusterInfo` (dotinit.c:409-431) + `copyCluster` (:395-407): move
/// every projected cluster's box, label position, border allowance and
/// child list onto the ORIGINAL cluster, then give the root the flattened
/// top-level list.  The projected clusters (already packed, so their boxes
/// are in the drawing's frame) sit in the merged tree under the component;
/// the originals are addressed by the projection's path pairs.
fn copy_cluster_info(
    st: &mut DotState,
    views: &[crate::layout::support::ccomps::ComponentView],
) {
    let find = |st: &DotState, path: &[usize]| -> Option<GraphIx> {
        st.graphs.iter().position(|x| x.path == path)
    };
    let mut top: Vec<GraphIx> = Vec::new();
    for v in views {
        // `mapClust`'s record, as the projection's path pairs
        let orig_of = |p: &[usize]| -> Option<Vec<usize>> {
            v.clusters
                .iter()
                .find(|(c, _)| c.as_slice() == p)
                .map(|(_, o)| o.clone())
        };
        let Some(comp_gi) = find(st, &v.path) else {
            continue;
        };
        // `for (j = 1; j <= GD_n_cluster(sg); j++)` — the component's
        // top-level clusters, mapped to the originals
        for j in 0..st.graph(comp_gi).n_cluster {
            let cpath = st.graph(st.graph(comp_gi).clusters[j]).path.clone();
            if let Some(ogi) = orig_of(&cpath).and_then(|op| find(st, &op)) {
                top.push(ogi);
            }
        }
        // the tree copy, every projected cluster (nested ones included)
        for (comp_path, orig_path) in &v.clusters {
            let (Some(cgi), Some(ogi)) = (find(st, comp_path), find(st, orig_path)) else {
                continue;
            };
            let src = st.graph(cgi).clone();
            let children: Vec<GraphIx> = src
                .clusters
                .iter()
                .filter_map(|&c| {
                    let cp = st.graph(c).path.clone();
                    orig_of(&cp).and_then(|op| find(st, &op))
                })
                .collect();
            // `copyCluster`'s record copy: bb, label position, border,
            // the mapped child list, then the label transfer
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

/// `dot_layout` (dotinit.c:510-518): with nodes, `doDot`; then
/// `dotneato_postprocess(g)` ([`super::postproc`] — label placement, the
/// translate/rotate pass and the exterior-label solve), then the emit-row
/// fill ([`attach_layout_rows`]).  C's `dotneato_postprocess` runs even when
/// the graph has no nodes (the `agnnodes(g) == 0` guard only skips `doDot`),
/// so the port builds the record arena unconditionally.
pub fn dot_layout_entry(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    let mut st = DotState::new();
    if state::agnnodes(g) > 0 {
        st = do_dot(g, ctx)?;
    } else {
        // C's `gvLayoutJobs` ran `graph_init` before the engine call
        // regardless of the node count (input.c:600-711); the port folds it
        // into `dot_init_subg`, so the nodeless run still gets the record
        // arena and the drawing facts (`do_graph_label` included).
        dot_init_subg(g, &mut st, ctx);
    }
    // dotinit.c:517 — dotneato_postprocess(g)
    super::postproc::dotneato_postprocess(ctx, g, &mut st)?;
    attach_layout_rows(g, &st)?;
    Ok(())
}

/// The emit-row fill (design §3.2): the placed geometry moves onto
/// `cgraph::model::Layout` at the point C's `dot_layout` hands the graph to
/// the renderer.  Renderers stay engine-blind (P23): they read these rows
/// only.
fn attach_layout_rows(g: &mut Graph, st: &DotState) -> Result<(), LayoutFailure> {
    use crate::cgraph::model::{Bezier, Spline};
    let n_nodes = st.n_real_nodes;
    let n_edges = st.n_real_edges;
    // the emit tables size here, like the nop path's pos_attr fill
    // (layout/nop.rs:113) — the rows are the renderers' engine-blind input
    g.layout.pos = vec![None; n_nodes];
    g.layout.node_xlabel_pos = vec![None; n_nodes];
    g.layout.splines = vec![None; n_edges];
    g.layout.edge_label_pos = vec![None; n_edges];
    g.layout.head_label_pos = vec![None; n_edges];
    g.layout.tail_label_pos = vec![None; n_edges];
    g.layout.edge_label_set = vec![false; n_edges];
    g.layout.head_label_set = vec![false; n_edges];
    g.layout.tail_label_set = vec![false; n_edges];
    g.layout.edge_xlabel_pos = vec![None; n_edges];
    g.layout.bb = st.graph(DOT_ROOT).bb;
    g.layout.has_labels = st.root_has_labels;
    // the `vertices`/`rects` attach inputs (module docs): the record's leaf
    // boxes the parse stored, and — only when the user *declared* `vertices`
    // (output.c:320 reads `N_vertices`, the declared sym) — the polygon
    g.layout.record_rects = vec![None; n_nodes];
    let vertices_declared = g.attr_def(&[], AttrCat::Node, "vertices").is_some();
    g.layout.polygon = vec![None; n_nodes];
    for id in 0..n_nodes {
        g.layout.pos[id] = Some(st.node[id].coord);
        // ND_xlabel(n)->pos, only when set (output.c:309-313)
        g.layout.node_xlabel_pos[id] =
            st.node[id].xlabel.as_ref().filter(|l| l.set).map(|l| l.pos);
        // ND_bb's projection refresh: translate_drawing's `gv_nodesize(v,
        // false)` reset the node sizes post-place (postproc.c:167), so the
        // emit-time ND_bb (emit.c:4140-4143) is the final pair
        let (lw, rw, ht) = (st.node[id].lw, st.node[id].rw, st.node[id].ht);
        g.layout.node_geom[id] = Some(crate::cgraph::model::NodeGeom {
            bb: ((st.node[id].coord.0 - lw, st.node[id].coord.1 - ht / 2.0),
                 (st.node[id].coord.0 + rw, st.node[id].coord.1 + ht / 2.0)),
            ht,
            lw,
            rw,
        });
        // the record leaf boxes (output.c:213-224), node-relative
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
        // the polygon (only under a declared `vertices`)
        if vertices_declared && st.node[id].shape_field.is_none() {
            let shape_name = text::late_nnstring_node(g, id, "shape", "ellipse");
            match shape::bind_shape(&shape_name) {
                // isPolygon (shapes.c:1928-1930) is `initfn == poly_init`:
                // the polygon table (shapes.c:243-250), star (:276-280) and
                // cylinder (:283-287) all run poly_init — their vertices ARE
                // attached; `point` (point_fns :251-256) and `epsf`
                // (:264-269) run their own initfn and attach NOTHING here.
                Some(shape::ShapeBind::Matched(_b, template)) => {
                    let label = st.node[id].label.clone().unwrap_or_default();
                    let width = text::late_double_node(g, id, "width", shape::DEFAULT_NODE_WIDTH, shape::MIN_NODE_WIDTH);
                    let height = text::late_double_node(g, id, "height", shape::DEFAULT_NODE_HEIGHT, shape::MIN_NODE_HEIGHT);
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
                    let width = text::late_double_node(g, id, "width", shape::DEFAULT_NODE_WIDTH, shape::MIN_NODE_WIDTH);
                    let height = text::late_double_node(g, id, "height", shape::DEFAULT_NODE_HEIGHT, shape::MIN_NODE_HEIGHT);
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
                // point_fns.initfn = point_init, epsf_fns.initfn = epsf_init
                // (shapes.c:1928) — never `poly_init`, so `isPolygon` is
                // false and C attaches no `vertices` row at all.
                Some(shape::ShapeBind::GeometryOnly("point", _, _)) => {}
                // bind_shape's GeometryOnly set is closed (point/star/
                // cylinder, all handled above) — nothing else can reach here.
                Some(shape::ShapeBind::GeometryOnly(_, _, _)) => {}
                // `user_shape` binds Shapes[0] = box (shapes.c:3955-3961),
                // which IS a poly_init shape — its 4 vertices attach.
                Some(shape::ShapeBind::Unknown) => {
                    let label = st.node[id].label.clone().unwrap_or_default();
                    let width = text::late_double_node(g, id, "width", shape::DEFAULT_NODE_WIDTH, shape::MIN_NODE_WIDTH);
                    let height = text::late_double_node(g, id, "height", shape::DEFAULT_NODE_HEIGHT, shape::MIN_NODE_HEIGHT);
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
                // epsf_fns.initfn = epsf_init (shapes.c:264-269, table row
                // :357): not poly_init, so C attaches no `vertices` row.
                Some(shape::ShapeBind::Epsf) => {}
                // record/Mrecord: record_init — the `rects` row, never
                // `vertices` (output.c:314-317)
                None => {}
            }
        }
    }
    for e in 0..n_edges {
        if let Some(spl) = &st.edge[e].spl {
            g.layout.splines[e] = Some(Spline {
                list: spl
                    .list
                    .iter()
                    .map(|b| Bezier {
                        list: b.list.clone(),
                        sflag: b.sflag,
                        eflag: b.eflag,
                        sp: b.sp,
                        ep: b.ep,
                    })
                    .collect(),
                bb: spl.bb,
            });
        }
        // output.c:377-396 — the lp/head_lp/tail_lp rows print whenever the
        // record exists (no set gate); the xlp rows carry the set gate.
        g.layout.edge_label_pos[e] = st.edge[e].label.as_ref().map(|l| l.pos);
        g.layout.head_label_pos[e] = st.edge[e].head_label.as_ref().map(|l| l.pos);
        g.layout.tail_label_pos[e] = st.edge[e].tail_label.as_ref().map(|l| l.pos);
        g.layout.edge_label_set[e] = st.edge[e].label.as_ref().is_some_and(|l| l.set);
        g.layout.head_label_set[e] = st.edge[e].head_label.as_ref().is_some_and(|l| l.set);
        g.layout.tail_label_set[e] = st.edge[e].tail_label.as_ref().is_some_and(|l| l.set);
        g.layout.edge_xlabel_pos[e] =
            st.edge[e].xlabel.as_ref().filter(|l| l.set).map(|l| l.pos);
    }
    // rec_attach_bb (output.c:229-252): the root's label rows and every
    // cluster's bb/lp/lwidth/lheight, in GD_clust order.
    if let Some(l) = st
        .graph(DOT_ROOT)
        .label
        .as_ref()
        .filter(|l| !l.text.is_empty())
    {
        g.layout.root_label_pos = Some(l.pos);
        g.layout.root_label_dimen = Some(l.dimen);
    }
    // Every cluster in the tree, preorder (C's `GD_clust` chains flattened
    // depth-first: each cluster's own slot, then its descendants —
    // `rec_attach_bb` (output.c:249-251) and `emit_clusters` both walk the
    // whole tree, not just the root's direct children).  T7a-2: the flat
    // depth-1 walk silently dropped every nested cluster's attach rows.
    fn collect_clusters(st: &DotState, gi: GraphIx, out: &mut Vec<GraphIx>) {
        for c in st.graph(gi).clusters.clone() {
            out.push(c);
            collect_clusters(st, c, out);
        }
    }
    let mut order: Vec<GraphIx> = Vec::new();
    collect_clusters(st, DOT_ROOT, &mut order);
    g.layout.clusters = order
        .iter()
        .map(|&c| {
            let label = st.graph(c).label.as_ref().filter(|l| !l.text.is_empty());
            crate::cgraph::model::ClusterGeom {
                bb: st.graph(c).bb,
                label_pos: label.map(|l| l.pos),
                label_dimen: label.map(|l| l.dimen),
            }
        })
        .collect();
    g.layout.cluster_paths = order
        .iter()
        .map(|&c| st.graph(c).path.clone())
        .collect();
    g.layout.cluster_label_side = st.graph(DOT_ROOT).label_pos;
    Ok(())
}

// ---------------------------------------------------------------------------
// remove_from_rank / removeFill (dotinit.c:234-274) — the NEW_RANK branch
// ---------------------------------------------------------------------------

/// `remove_from_rank` (dotinit.c:234-250): excise `n` from its rank's `v`
/// list.  C's trailing `assert(v == n)` guards the found case.  WIRED at T3
/// (via `removeFill`, the `NEW_RANK` branch of `dot_layout`).
fn remove_from_rank(st: &mut DotState, g: GraphIx, n: VNodeId) {
    let rk = st.node[n].rank;
    let rank = &mut st.graph_mut(g).rank[rk];
    if let Some(pos) = rank.v.iter().position(|&v| v == n) {
        rank.v.remove(pos);
        rank.n -= 1;
    } else {
        // C: `assert(v == n)` — "if found"; the miss is the invariant-panic
        // translation (unreachable from valid input, DEV-009)
        panic!("remove_from_rank: node not in rank (dotinit.c:249 assert)");
    }
}

/// `removeFill` (dotinit.c:258-274): remove the fill nodes `dot2_rank`
/// added (they live in the `_new_rank` subgraph), from the rank array, the
/// fast node list and the model — the counterpart of mincross's
/// `realFillRanks`/`fillRanks` (mincross.c:988 `agsubg(dot_root(g),
/// "_new_rank", 1)`; `fillRanks` :1004, called by `init_mincross` :1025).
/// dotLayout's `GD_flags(g) & NEW_RANK` branch (dotinit.c:331-332) runs it
/// after `dot_position`, so the fillers take part in mincross and position
/// and are gone before `dot_sameports`/`dot_splines`/emit.
fn remove_fill(g: &mut Graph, st: &mut DotState) -> Result<(), LayoutFailure> {
    // agsubg(g, "_new_rank", 0): find, don't create
    let sg = g
        .subgraphs
        .iter()
        .position(|s| s.name == "_new_rank")
        .map(|i| vec![i]);
    let Some(path) = sg else {
        return Ok(()); // !sg
    };
    // agfstnode(sg) walks the subgraph's nodes in creation order (AGSEQ) —
    // the dict's bucket order is not the walk order
    let members: Vec<NodeId> = {
        let sub = g.subgraph(&path);
        (0..g.n_nodes())
            .filter(|id| sub.nodes.contains_key(&g.node(*id).name))
            .collect()
    };
    // C's `agdelnode` also drops any USER node that happens to sit in the
    // subgraph (a user spelling a subgraph `_new_rank`): removeFill does not
    // distinguish fillers.  The deletion loop below is the same for both —
    // the node leaves every dict, so `agfstnode`-shaped consumers stop
    // seeing it (the live view, `Graph::node_live`); the arena keeps the
    // record because the engine's tables are `NodeId`-indexed, exactly the
    // split neato's `-x` Reduce established.
    // A user node that still has incident edges takes the model's edge arena
    // down with it (`agdelnode` frees the edges; the port's `DotState::edge`
    // and every root-edge index behind it are positional).  The reference
    // segfaults on exactly this shape (`subgraph _new_rank {u} a->u`), so a
    // loud named abort is the contract-shaped answer rather than a panic.
    if members.iter().any(|&n| {
        n < st.n_real_nodes && g.edges.iter().any(|e| e.tail == n || e.head == n)
    }) {
        return Err(LayoutFailure::UnimplementedFeature {
            feature: "removeFill's deletion of a user node with incident edges",
            anchor: "dotinit.c:263-271",
        });
    }
    for n in members {
        // delete_fast_node(g, n) — the root's fast list
        state::delete_fast_node(st, DOT_ROOT, n);
        remove_from_rank(st, DOT_ROOT, n);
        // dot_cleanup_node(n): the drop of the arena entry happens with
        // DotState (module docs); agdelnode(g, n): the model deletion
        let name = g.node(n).name.clone();
        for p in g.all_graph_paths() {
            let sub = g.subgraph_mut(&p);
            sub.nodes.remove(&name);
            sub.retain_edges(|e| e.tail != n && e.head != n); // T9-C F4
        }
    }
    // agdelnode's table half: the fillers are the node table's tail
    // (realFillRanks creates them last and nothing else creates model nodes
    // during dot layout), so the table truncates back to the input count.
    // DotState::node keeps the arena slots — virtual nodes were allocated
    // after the fillers — and nothing reads a deleted filler's record.
    g.truncate_nodes(st.n_real_nodes);
    // agdelsubg(g, sg)
    let gix = path[0];
    g.subgraphs.remove(gix);
    // `agdelsubg`'s record half.  `_new_rank` is a ROOT subgraph, so the
    // removal shifts every later root child down one: rebase those paths
    // and mark the removed subtree's records dead (their model path is
    // gone; nothing addresses them after this point — mincross and position
    // are done, and postproc/dotsplines walk `children` by GraphIx, not by
    // path).  A `_new_rank` the user wrote sits anywhere among the
    // siblings, which is why this cannot be a `pop`.
    for gi in 0..st.graphs.len() {
        let p = &mut st.graphs[gi].path;
        match p.first().copied() {
            Some(x) if x == gix => {
                p.clear();
                p.push(usize::MAX); // dead record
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
        .filter(|&c| st.graphs[c].path.first() != Some(&usize::MAX))
        .collect();
    st.graph_mut(DOT_ROOT).children = live;
    // the enumeration index: the subgraph removal reshuffles every
    // GraphInfo::path, so the whole frame is dropped (DotState::touch_model_all)
    st.touch_model_all();
    Ok(())
}
