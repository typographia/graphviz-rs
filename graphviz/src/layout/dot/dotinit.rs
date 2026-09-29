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
//! * The unknown-shape warning (`user_shape`, shapes.c:3961) and the
//!   unported-shape P24 boundary stay render-side (rich), so the canon path's
//!   stderr is unchanged; `common_init_node` carries only the geometry
//!   half.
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
use crate::layout::{DiagLevel, LayoutCtx, LayoutFailure};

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
/// inside `gvLayoutJobs`, before the engine plugin call.
pub fn dot_init_subg(g: &Graph, st: &mut DotState) {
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
    visit(g, &mut Vec::new(), st, None);
    state::graph_init(g, st);
}

/// `dot_init_node` (dotinit.c:44-56): `common_init_node` +
/// `gv_nodesize` + the elist allocations + `ND_UF_size(n) = 1`, then the
/// emit-readable projection (design §3.2's `node_bb`/`ht`/`lw`/`rw` row, the
/// first engine producer — ruled at the T1.5 review).
fn dot_init_node(g: &mut Graph, st: &mut DotState, id: NodeId) {
    let (label, width, height) = common_init_node(g, st, id);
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
fn dot_init_edge(g: &Graph, st: &mut DotState, i: EdgeIx) {
    let label = common_init_edge(g, st, i);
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
pub fn dot_init_node_edge(g: &mut Graph, st: &mut DotState) {
    let n = g.iter_nodes().count();
    st.node = vec![NodeInfo::default(); n];
    st.n_real_nodes = n;
    // the emit-surface projection table, sized per node (design §3.2's
    // `node_bb`/`ht`/`lw`/`rw` row)
    g.layout.node_geom = vec![None; n];
    for id in 0..n {
        dot_init_node(g, st, id);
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
    for tail in 0..n {
        let mut out: Vec<EdgeIx> = (0..e_n).filter(|&i| g.edges[i].tail == tail).collect();
        out.sort_by_key(|&i| (g.edges[i].head, i));
        for i in out {
            dot_init_edge(g, st, i);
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
/// unknown-shape warning and the unported-shape boundary stay render-side
/// (module docs).
fn common_init_node(
    g: &Graph,
    st: &mut DotState,
    id: NodeId,
) -> (Option<state::Label>, f64, f64) {
    let font = text::node_font(g, id);
    let raw_label = g.node_attr(id, "label").unwrap_or("").to_string();
    // `shapeOf(n)` is read before the label in C too (bind_shape at
    // utils.c:433, `shapeOf(n) == SH_RECORD` at 438)
    let shape_name = text::late_nnstring_node(g, id, "shape", "ellipse");
    let mut label = make_node_label(g, id, &font, &raw_label, &shape_name);
    // `N_xlabel && (str = agxget(n, N_xlabel)) && str[0]`:
    // GD_has_labels(agraphof(n)) |= NODE_XLABEL — the record itself is T7a's
    // attach input
    if g.attr_def(&[], AttrCat::Node, "xlabel").is_some()
        && !g.node_attr(id, "xlabel").unwrap_or("").is_empty()
    {
        st.graph_mut(DOT_ROOT).has_labels |= crate::cgraph::model::has_labels::NODE_XLABEL;
    }
    let width = text::late_double_node(g, id, "width", shape::DEFAULT_NODE_WIDTH, shape::MIN_NODE_WIDTH);
    let height = text::late_double_node(g, id, "height", shape::DEFAULT_NODE_HEIGHT, shape::MIN_NODE_HEIGHT);
    // ND_shape(n)->fns->initfn(n): the shape sizing
    let (fw, fh, shape_field) = match shape::bind_shape(&shape_name) {
        None => {
            // record/Mrecord: `record_init` (shapes.c) — the port sizes the
            // field tree and returns the final width/height (the +1 height
            // kluge included).  T6b: the parsed tree is C's
            // `ND_shape_info(n)` (types.h:411) — the router's `record_path`
            // pboxfn reads its field boxes.
            let (w, h, root_field) = shape::init_record(g, id, &label, &label.text);
            (w, h, Some(root_field))
        }
        Some(shape::ShapeBind::Matched(_bound, template)) => {
            let (w, h, space) = poly_size(g, id, &template, &label, width, height);
            label.space = space;
            (w, h, None)
        }
        // `user_shape`'s `Shapes[0]` box fallback (shapes.c:3961) — the
        // geometry half only; the render side owns the unknown-shape warning
        // and the unported-shape P24 boundary (module docs)
        Some(shape::ShapeBind::Unknown) | Some(shape::ShapeBind::Unported(_)) => {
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
/// `htmlEntityUTF8` + `make_simple_label` ([`text::make_plain_label`]).  A
/// failed HTML parse falls back to the node name — DEV-006's documented
/// fallback (C errors there; T7a owns the exit-code fidelity).
fn make_node_label(
    g: &Graph,
    id: NodeId,
    font: &text::FontInfo,
    raw: &str,
    shape_name: &str,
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
        match shape::html::parse(raw) {
            Some(mut parsed) => {
                let env = shape::html::Env {
                    size: font.size,
                    name: font.name.clone(),
                    color: font.color.clone(),
                };
                let dimen = match &mut parsed {
                    shape::html::Label::Txt(t) => {
                        shape::html::size_html_txt(t, &env);
                        shape::html::finish_txt_box(t)
                    }
                    shape::html::Label::Tbl(t) => {
                        shape::html::size_html_tbl(t, &env);
                        shape::html::finish_tbl_box(t)
                    }
                };
                label.html = true;
                label.html_label = Some(parsed);
                label.dimen = dimen;
            }
            None => {
                return text::make_plain_label(g, id, font, &g.node(id).name, true);
            }
        }
    } else if is_record {
        // make_label's `is_record` branch (labels.c:143-149): the record text
        // stays raw — `parse_reclbl`'s per-field `make_label` does the work
        label.text = raw.to_string();
    } else {
        label = text::make_plain_label(g, id, font, raw, true);
    }
    label
}

/// C `common_init_edge` (utils.c:460-541), label half: the `label`
/// (`EDGE_LABEL` bit + `labelfloat`), the `xlabel` (`EDGE_XLABEL` bit) and
/// the `headlabel`/`taillabel` bits.  The head/tail/xlabel *records* are
/// T7a's attach inputs (nothing reads them before the emit pass); the plain
/// label record exists now — `class2`'s `label_vnode` sizes from its
/// `dimen`.  The port half `chkPort` (utils.c:545-568) stays render-side
/// until T6 (see [`state::EdgeInfo`]).
fn common_init_edge(g: &Graph, st: &mut DotState, i: EdgeIx) -> Option<state::Label> {
    let e = &g.edges[i];
    // `E_label && (str = agxget(e, E_label)) && str[0]`
    let raw = e.attrs.get("label").unwrap_or("");
    let declared = g.attr_def(&[], AttrCat::Edge, "label").is_some();
    let mut label = None;
    if declared && !raw.is_empty() {
        // initFontEdgeAttr (utils.c:421-426)
        let font = text::FontInfo {
            size: edge_late_double(g, i, "fontsize", 14.0, 1.0),
            name: edge_late_nnstring(g, i, "fontname", "Times-Roman"),
            color: edge_late_nnstring(g, i, "fontcolor", "black"),
        };
        let l = text::make_edge_label(g, e, &font, raw);
        st.graph_mut(DOT_ROOT).has_labels |= crate::cgraph::model::has_labels::EDGE_LABEL;
        // ED_label_ontop(e) = mapbool(late_string(e, E_label_float, "false"))
        st.edge[i].label_ontop = mapbool_attr(g, i, "labelfloat", "false");
        label = Some(l);
    }
    if g.attr_def(&[], AttrCat::Edge, "xlabel").is_some()
        && !e.attrs.get("xlabel").unwrap_or("").is_empty()
    {
        st.graph_mut(DOT_ROOT).has_labels |= crate::cgraph::model::has_labels::EDGE_XLABEL;
    }
    for (attr, bit) in [
        ("headlabel", crate::cgraph::model::has_labels::HEAD_LABEL),
        ("taillabel", crate::cgraph::model::has_labels::TAIL_LABEL),
    ] {
        if g.attr_def(&[], AttrCat::Edge, attr).is_some()
            && !e.attrs.get(attr).unwrap_or("").is_empty()
        {
            st.graph_mut(DOT_ROOT).has_labels |= bit;
        }
    }
    // utils.c:547-555 (tail) / :558-564 — `str = agget(e, TAIL_ID);
    // if (str && str[0]) ND_has_port(agtail(e)) = true;` (HEAD_ID/aghead for
    // the head side).  C then resolves `chkPort(portfn, …)` — that *value*
    // half stays render-side (T7a; see [`state::EdgeInfo`]'s port fields),
    // so the fast path carries the zero-record ports.  mincross's
    // port-aware crossing evaluation reads the bit live and the values as
    // C's zero fill — the mincross module docs carry the debt.
    if e.attrs.get("tailport").is_some_and(|v| !v.is_empty()) {
        st.node[e.tail].has_port = true;
    }
    if e.attrs.get("headport").is_some_and(|v| !v.is_empty()) {
        st.node[e.head].has_port = true;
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
fn attach_phase_attrs(g: &mut Graph, st: &DotState, maxphase: i32) {
    g.declare_attr(&[], AttrCat::Node, "rank");
    g.declare_attr(&[], AttrCat::Node, "order");
    for id in 0..st.n_real_nodes {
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
    let mut st = DotState::new();
    // maxphase = late_int(g, agfindgraphattr(g, "phase"), -1, 1)
    let maxphase = state::late_int_graph(g, "phase", -1, 1);
    dot_init_subg(g, &mut st);
    set_edge_type(ctx, g, &mut st, EDGETYPE_SPLINE);
    super::aspect::set_aspect(ctx, g);
    dot_init_node_edge(g, &mut st);

    // GV_INFO("Starting phase 1 [dot_rank]") — the unported Verbose trace
    // (module docs).  The real dot_rank (dotinit.c:306):
    rank::dot_rank(ctx, g, &mut st)?;
    if maxphase == 1 {
        attach_phase_attrs(g, &st, 1);
        return Ok(st);
    }
    // GV_INFO("Starting phase 2 [dot_mincross]") — dot_mincross
    // (dotinit.c:311-315): `const int rc = dot_mincross(g); if (rc != 0)
    // return rc;` — the port propagates the abort channel via `?`.
    super::mincross::dot_mincross(ctx, g, &mut st)?;
    if maxphase == 2 {
        attach_phase_attrs(g, &st, 2);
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
        attach_phase_attrs(g, &st, 2);
        return Ok(st);
    }
    // Then the NEW_RANK branch (dotinit.c:331-332) and dot_sameports
    // (dotinit.c:333, wired at the T6 integration) — sameport's port writes
    // are consumed by dot_splines, so they stay canon-invisible until the
    // router lands (exactly as in C between :333 and :334).
    if (st.graph(DOT_ROOT).flags & crate::layout::dot::state::NEW_RANK) != 0 {
        remove_fill(g, &mut st);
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
fn do_dot(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    let pack = get_pack(g, -1, CL_OFFSET);
    let mode_undef = pack_mode_undef(g);
    if mode_undef && pack < 0 {
        dot_layout(g, ctx).map(|_| ())
    } else {
        Err(LayoutFailure::UnimplementedFeature {
            feature: "pack/packmode with dot layout",
            anchor: "dotinit.c:449-500",
        })
    }
}

/// `dot_layout` (dotinit.c:510-518): with nodes, `doDot`; then
/// `dotneato_postprocess(g)` — label placement, the translate/rotate pass
/// and the xlabel solve (postproc.c), whose results live in the emit surface
/// the renderers read.  TODO(T7a): that postprocess pass is the label-attach
/// task; nothing in it is canon-visible (M0's gate), so the T2 slice ends
/// here.  C returns silently when `doDot` failed — the engine reports the
/// failure through the [`LayoutFailure`] channel instead (DEV-009).
pub fn dot_layout_entry(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    if state::agnnodes(g) > 0 {
        do_dot(g, ctx)?;
    }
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
/// fast node list and the model.  WIRED at T3 — dotLayout's
/// `GD_flags(g) & NEW_RANK` branch (dotinit.c:331-332).  removeFill is the
/// counterpart of mincross's `realFillRanks`/`fillRanks` (mincross.c:988
/// `agsubg(dot_root(g), "_new_rank", 1)`; `fillRanks` :1004, called by
/// `init_mincross` :1025, which `dot_mincross` :333 drives at :356) — a
/// harmless no-op at T3 only because mincross is not yet wired; the branch
/// becomes load-bearing at T4.
fn remove_fill(g: &mut Graph, st: &mut DotState) {
    // agsubg(g, "_new_rank", 0): find, don't create
    let sg = g
        .subgraphs
        .iter()
        .position(|s| s.name == "_new_rank")
        .map(|i| vec![i]);
    let Some(path) = sg else {
        return; // !sg
    };
    // agfstnode(sg) walks the subgraph's nodes in creation order (AGSEQ) —
    // the dict's bucket order is not the walk order
    let members: Vec<NodeId> = {
        let sub = g.subgraph(&path);
        (0..g.iter_nodes().count())
            .filter(|id| sub.nodes.contains_key(&g.node(*id).name))
            .collect()
    };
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
            sub.edges.retain(|e| e.tail != n && e.head != n);
        }
    }
    // agdelsubg(g, sg)
    if let Some(i) = path.first() {
        g.subgraphs.remove(*i);
    }
}
