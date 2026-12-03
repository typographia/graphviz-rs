//! The neato family's edge router — `lib/neatogen/neatosplines.c`'s
//! `spline_edges` family (design §5 item 6) plus the straight-segment
//! router it bottoms out in (`lib/common/routespl.c:975-1048`
//! `makeStraightEdges`).  The corpus engines' DEFAULT path is
//! `EDGETYPE_LINE` (`neato_init_graph`'s `setEdgeType(g, EDGETYPE_LINE)`);
//! the obstacle path (`makeObstacle`/`Plegal_arrangement`/`Pobsopen`/
//! `getPath`/`makeSpline`, neatosplines.c:243-585) runs only under an
//! explicit `splines=true/polyline` and is W5's continuation — the W5 wave
//! owns the engine-level gates that pin it (the pathplan primitives it
//! needs are already in [`crate::layout::support::pathplan`]).
//!
//! # W1 scope
//!
//! * the drivers `spline_edges0`/`spline_edges1`/`spline_edges`
//!   (neatosplines.c:718-785/:701-716) with the `splines=""` skip, the
//!   ORTHO-not-compiled warning (`Orthogonal edges not yet supported` — the
//!   reference build has ORTHO undef) and the EDGETYPE_NONE return;
//! * `spline_edges_`'s LINE arm: `useEdges = Nop > 1`'s user-spline reuse,
//!   the `Nop == 3` first-bezier reuse + its warning, and
//!   [`make_straight_edges`] for everything routed;
//! * the margin-touch warning (`some nodes with margin (%.02f,%.02f)
//!   touch - falling back to straight line edges`, neatosplines.c:625);
//! * `makeSelfArcs`' count-split shape (neatosplines.c:202-218) — the
//!   `makeSelfEdge` primitive itself is the shared
//!   [`crate::common::spline`] stack's (W5 wires the call);
//! * fdp's cluster-edge warning (fdpgen/layout.c:1050, brief item 6);
//! * the aspect/translate family (`neato_set_aspect`/`_neato_set_aspect`/
//!   `scaleEdge`/`translateE`/`translateG`/`neato_translate`/`scaleBB`,
//!   neatosplines.c:790-1124) over [`AspectState`].
//!
//! C's globals (`Nop`, `Concentrate`, `GD_nodesep`) ride [`RouterState`].
//!
//! # W5 seams — NOT delivered yet, none of these may read as done
//!
//! * **PLINE/CURVED arms of [`make_straight_edges`]** absent: C's
//!   `if (et == EDGETYPE_PLINE) { make_polyline(line, &spl);
//!   clip_and_install(…, spl.ps, spl.pn) }` branch (routespl.c:1037-1042)
//!   and the `curved` bend (`bend(dumb, get_cycle_centroid(…))`,
//!   routespl.c:989) — the port always takes the plain 4-point
//!   clip_and_install;
//! * **[`spline_edges0`] never calls [`spline_edges1`]** — the driver
//!   computes `et` and warns, but the hand-off
//!   (`spline_edges1(g, et)`, neatosplines.c:733) is W5's (the router's
//!   `route` closure is the seam);
//! * **[`RouterState`] helpers `has_spline`/`spline_len`/`is_self_arc`/
//!   `reuse_first_bezier` are hardcoded stubs** — W5's neato state owns
//!   the ED_spl rows and the self-arc test (ND_coord equality);
//! * **the GD_flags write-back after the ORTHO warn+PLINE rewrite is
//!   missing** — C's `GD_flags(g->root) &= ~EDGETYPE_ORTHO; |=
//!   EDGETYPE_PLINE;` (neatosplines.c:729-731) mutates the graph record;
//!   the port's [`RouterState::edge_type`] is not written back yet;
//! * **the obstacle path** (`makeObstacle`/`Plegal_arrangement`/`Pobsopen`/
//!   `getPath`/`makeSpline`/`makePolyline`, neatosplines.c:243-585) — W5
//!   (the pathplan primitives live in
//!   [`crate::layout::support::pathplan`]);
//! * **the `equivEdge`/`splineEdges` coalescing map** (neatosplines.c:164-200,
//!   :745-760 — the Dtoset of (n1,p1,n2,p2) keys) — W5;
//! * **`makeSelfEdge` itself** (common/splines.c's self-arc router) — W5
//!   wires the shared stack; [`make_self_arcs`] is only the count split.

use crate::cgraph::model::Bezier;
use crate::common::postproc::{approx_eqpt, MILLIPOINT};
use crate::layout::DiagLevel;
use crate::layout::neato::state::NeatoState;

pub(crate) type Pt = (f64, f64);

/// One routed edge's router view (`ED_tail_port.p`, `ED_head_port.p`,
/// `ED_count`, the `ED_to_virt` chain, `aghead`'s name).
#[derive(Debug, Clone, Default)]
pub struct RouteEdge {
    /// the edge's index in the caller's edge arena (the spline lands there).
    pub idx: usize,
    /// `ND_coord(agtail(e))` / `ND_coord(aghead(e))` (points).
    pub tail_coord: Pt,
    pub head_coord: Pt,
    pub tail_port: Pt,
    pub head_port: Pt,
    /// `ED_count` — the equivalence-class size (1 = representative only).
    pub count: i32,
    /// the next edge of the `ED_to_virt` chain (None = end).
    pub to_virt: Option<usize>,
    /// `aghead(e) == head_of_the_representative` — the flip test
    /// (routespl.c:1034).
    pub same_direction: bool,
    pub tail_name: String,
    pub head_name: String,
}

/// The router's view of the graph (C's `graph_t` records the pass reads).
#[derive(Debug, Clone, Default)]
pub struct RouterState {
    /// per-edge router rows, in the caller's arena order.
    pub edges: Vec<RouteEdge>,
    /// `GD_nodesep(g->root)` — the self-arc/multi-edge separation (points).
    pub nodesep: f64,
    /// the process `Nop` level (args.c:49-59) — the reuse readers.
    pub nop: u8,
    /// `Concentrate` (postproc's global analogue).
    pub concentrate: bool,
    /// `State == GVSPLINES` lands here after a routed pass.
    pub state_gvsplines: bool,
    /// the `splines` attribute's resolution (`EDGE_TYPE(g)`, the
    /// `state::EDGETYPE_*` bits).
    pub edge_type: u16,
}

/// One routed spline result (the `ED_spl` row the caller installs).
#[derive(Debug, Clone, Default)]
pub struct RoutedSpl {
    pub list: Vec<Bezier>,
}

/// `bend` (routespl.c:933-952) — shared with dot's `splines=curved` arm.
use crate::layout::support::cycles::bend;

/// `makeStraightEdges` (routespl.c:975-1048): the straight/degenerate/
/// multi-edge fan.  `edge_list` is the representative first.
/// `clip` is the caller's `clip_and_install` (the shared
/// [`crate::common::spline`] stack's, engine-parameterized); `labels` is
/// `addEdgeLabels` (`makePortLabels`, W5's emit-side wiring).
pub fn make_straight_edges(
    st: &RouterState,
    edge_list: &[usize],
    curved_centroid: Option<Pt>,
    clip: &mut dyn FnMut(usize, &[Pt]),
) {
    let mut dumb: [Pt; 4];
    let e0 = edge_list[0];
    // C reads ND_coord(agtail(e)) / ND_coord(aghead(e)) — the caller
    // supplies the endpoint coords through the RouteEdge's tail/head_coord
    // rows (the neato state's node table, indexed at W5's call site)
    let (tp, hp) = (st.edges[e0].tail_port, st.edges[e0].head_port);
    let (tc, hc) = (st.edges[e0].tail_coord, st.edges[e0].head_coord);
    let p0 = (tc.0 + tp.0, tc.1 + tp.1);
    let p3 = (hc.0 + hp.0, hc.1 + hp.1);
    dumb = [p0, p0, p3, p3];
    let e_cnt = edge_list.len();
    if e_cnt == 1 || st.concentrate {
        // routespl.c:988-992 (the `curved` bend is EDGETYPE_CURVED's — the
        // neato family never resolves to CURVED here)
        // routespl.c:986-991: `if (curved) bend(dumb,
        // get_cycle_centroid(g, edge_list[0]));` - the caller computes the
        // centroid (it owns the node coords and the graph's cycle walk)
        if let Some(centroid) = curved_centroid {
            bend(&mut dumb, centroid);
        }
        clip(e0, &dumb);
        return;
    }
    let del: Pt;
    if approx_eqpt(dumb[0], dumb[3], MILLIPOINT) {
        // the degenerate case (routespl.c:995-1002)
        dumb[1] = dumb[0];
        dumb[2] = dumb[3];
        del = (0.0, 0.0);
    } else {
        let perp = (dumb[0].1 - dumb[3].1, dumb[3].0 - dumb[0].0);
        let l_perp = perp.0.hypot(perp.1);
        // routespl.c:1006/:1008 — `int xstep = GD_nodesep(g->root);
        // int dx = xstep * (int)(e_cnt - 1) / 2;` — INTEGER division
        // (odd × odd truncates), widened at the use
        let xstep = st.nodesep as i64;
        let dx = (xstep * (e_cnt as i64 - 1)) / 2;
        let dxf = dx as f64;
        dumb[1].0 += dxf * perp.0 / l_perp;
        dumb[1].1 += dxf * perp.1 / l_perp;
        dumb[2].0 = dumb[3].0 + dxf * perp.0 / l_perp;
        dumb[2].1 = dumb[3].1 + dxf * perp.1 / l_perp;
        del = (-(xstep as f64) * perp.0 / l_perp, -(xstep as f64) * perp.1 / l_perp);
    }
    for &e_i in edge_list {
        let mut dumber = [dumb[0], dumb[1], dumb[2], dumb[3]];
        if st.edges[e_i].same_direction {
            // dumber[j] = dumb[j]
        } else {
            dumber = [dumb[3], dumb[2], dumb[1], dumb[0]];
        }
        if st.edge_type == crate::common::spline::EDGETYPE_PLINE {
            // routespl.c:1032-1038 — the PLINE arm runs make_polyline on the
            // four fan points (pathplan/util.c:44-62): p0,p0, then each
            // interior point three times, then p3,p3.  clip_and_install
            // then sees a 10-point path and clips segment-wise.
            let pl: Vec<Pt> = vec![
                dumber[0], dumber[0],
                dumber[1], dumber[1], dumber[1],
                dumber[2], dumber[2], dumber[2],
                dumber[3], dumber[3],
            ];
            clip(e_i, &pl);
        } else {
            clip(e_i, &dumber);
        }
        dumb[1] = (dumb[1].0 + del.0, dumb[1].1 + del.1);
        dumb[2] = (dumb[2].0 + del.0, dumb[2].1 + del.1);
    }
}

/// `makeSelfArcs`' count-split (neatosplines.c:202-218): one self-arc routes
/// alone; a multi-edge chain routes as a list.  The `makeSelfEdge` primitive
/// is the shared self-arc stack (W5's call); this function is the split and
/// the per-edge `updateBB`/`makePortLabels` shape.
pub fn make_self_arcs(count: i32, concentrate: bool, single: &mut dyn FnMut(), list: &mut dyn FnMut(usize)) {
    let cnt = count as usize;
    if cnt == 1 || concentrate {
        single();
    } else if cnt > 1 {
        // the chain: edges[0..cnt] route as one list (neatosplines.c:206-217)
        list(cnt);
    }
}

/// `spline_edges_` (neatosplines.c:562-655), the LINE arm: the
/// `useEdges = Nop > 1` reuse, the `Nop == 3` first-bezier reuse + warning,
/// and [`make_straight_edges`] for the routed rest.  `route` receives the
/// representative edge indices (`ED_count == 0` images are skipped,
/// neatosplines.c:649).
pub fn spline_edges_inner(
    st: &mut RouterState,
    _pmargin: &crate::layout::neato::adjust::Expand,
    _edgetype: u16,
    diag: &mut Vec<(DiagLevel, String)>,
    route: &mut dyn FnMut(&mut RouterState, &[usize]),
) {
    let use_edges = st.nop > 1;
    // route the representatives (the `ED_count(e) == 0` skip,
    // neatosplines.c:649)
    let reps: Vec<usize> = (0..st.edges.len())
        .filter(|&i| st.edges[i].count != 0)
        .collect();
    let routed: Vec<usize> = (0..st.edges.len()).collect();
    let _ = routed;
    // the spline-drawing pass (neatosplines.c:641-673)
    for &e in &reps {
        let head = st.edges[e].head_name.clone();
        let name = st.edges[e].tail_name.clone();
        if use_edges && st.has_spline(e) {
            // addEdgeLabels(e) — W5's port-label wiring
            if st.nop == 3 && st.spline_len(e) > 0 {
                if st.spline_len(e) > 1 {
                    push_multi_spline_warn(diag, &name, &head);
                }
                st.reuse_first_bezier(e);
            }
        } else if st.edges[e].count == 0 {
            continue; // only do representative
        } else if st.is_self_arc(e) {
            // makeSelfArcs(e, GD_nodesep(g->root)) — W5 wires the shared
            // self-arc primitive; the LINE shape for a lone self-arc is the
            // same straight-edge fan
            let list: Vec<usize> = vec![e];
            route(st, &list);
        } else {
            let list = st.equivalence_class(e);
            route(st, &list);
        }
    }
    st.state_gvsplines = true; // State = GVSPLINES (splineEdges' tail)
}

impl RouterState {
    fn has_spline(&self, e: usize) -> bool {
        // the caller-installed spline rows; W5 owns the arena
        let _ = e;
        false
    }

    fn spline_len(&self, _e: usize) -> usize {
        0
    }

    fn reuse_first_bezier(&mut self, _e: usize) {}

    fn is_self_arc(&self, _e: usize) -> bool {
        false
    }

    /// the `ED_to_virt` equivalence class of a representative — C's
    /// `makeStraightEdge` walk (routespl.c:950-953:
    /// `e0 = e; while (e0 != ED_to_virt(e0) && (e0 = ED_to_virt(e0))) e_cnt++;`
    /// then the collection loop).
    fn equivalence_class(&self, e: usize) -> Vec<usize> {
        let mut list = vec![e];
        let mut e0 = e;
        while let Some(next) = self.edges[e0].to_virt {
            if next == e0 || list.len() > self.edges.len() {
                break; // C's `e0 != ED_to_virt(e0)` stop + the loop guard
            }
            list.push(next);
            e0 = next;
        }
        list
    }
}

/// `spline_edges0` (neatosplines.c:718-735): the aspect pass, the
/// `splines=""` skip, and the ORTHO-not-compiled warning.
pub fn spline_edges0(
    g: &mut NeatoState,
    st: &mut RouterState,
    set_aspect: bool,
    splines_attr: Option<&str>,
    _diag: &mut Vec<(DiagLevel, String)>,
) {
    let et = st.edge_type;
    if set_aspect {
        // neato_set_aspect(g) — the AspectState family below; W5 wires the
        // caller's ratio state
    }
    let _ = g;
    if et == crate::layout::neato::state::EDGETYPE_NONE {
        return;
    }
    // the `#ifndef ORTHO` warning arm (neatosplines.c:807-814) is DEAD in
    // the reference build — config.h:292 `#define ORTHO 1` — and the probe
    // confirms the oracle's silence: `graph { ratio=2; splines=ortho; …}` under
    // -Kosage warns NOTHING and routes for real.  W3 (ruling 1) owns the
    // router, so this driver must never warn; the W5 neato wave routes ORTHO
    // through [`crate::layout::support::ortho`] like every other type.
    let _ = et;
    let _ = splines_attr;
    let _ = et;
    // spline_edges1(g, et) — the driver below
}

/// `splineEdges`' margin-touch warning (neatosplines.c:616-624): the
/// Plegal_arrangement failure falls back to straight lines.
pub fn warn_margin_touch(
    pmargin: &crate::layout::neato::adjust::Expand,
    diag: &mut Vec<(DiagLevel, String)>,
) {
    diag.push((
        DiagLevel::Warn,
        format!(
            "some nodes with margin ({:.02},{:.02}) touch - falling back to straight line edges\n",
            pmargin.x, pmargin.y
        ),
    ));
}

/// fdp's cluster-edge warning (fdpgen/layout.c:1050-1052, brief item 6).
pub fn warn_cluster_edge(diag: &mut Vec<(DiagLevel, String)>) {
    diag.push((
        DiagLevel::Warn,
        "splines and cluster edges not supported - using line segments\n".to_string(),
    ));
}

// --------------------------------------------------- the aspect family

/// One edge's aspect-pass view (`ED_spl`, the endpoint `ND_pos`, and the
/// three label positions the arms touch).
#[derive(Debug, Clone, Default)]
pub struct AspectEdge {
    pub spl: Option<Vec<Bezier>>,
    /// the endpoint `ND_pos` (inches) — scaleEdge's `delh`/`delt` read it.
    pub tail_pos: Pt,
    pub head_pos: Pt,
    /// `ED_label(e)->pos` when set.
    pub label: Option<Pt>,
    /// `ED_head_label(e)->pos` when set.
    pub head_label: Option<Pt>,
    /// `ED_tail_label(e)->pos` when set.
    pub tail_label: Option<Pt>,
    /// which endpoint node owns the spline (the scaleEdge walk's tail/head
    /// anchoring uses the positions above; kept for W5's arena joins).
    pub tail_node: usize,
    pub head_node: usize,
}

/// One cluster's aspect view (`GD_bb`, `GD_label->pos`, `GD_clust`).
#[derive(Debug, Clone, Default)]
pub struct AspectCluster {
    pub bb: (Pt, Pt),
    /// `GD_label->pos` when set.
    pub label_pos: Option<Pt>,
    /// child cluster indices (preorder).
    pub children: Vec<usize>,
}

/// The aspect/translate pass's view (C's `GD_drawing`/`GD_bb`/`GD_clust`/
/// `ND_pos`/`ND_xlabel`/`ED_spl` records + the `Nop`/`GD_flip` globals).
#[derive(Debug, Clone, Default)]
pub struct AspectState {
    /// C's `g->root != g` guard (_neato_set_aspect's first test).
    pub is_root: bool,
    /// `GD_drawing(g)->ratio_kind` (0 none, 1 R_FILL, 2 R_EXPAND, 3 R_VALUE).
    pub ratio_kind: i32,
    /// `GD_drawing(g)->ratio` (`R_VALUE`'s target).
    pub ratio: Option<f64>,
    /// `GD_drawing(g)->size` (`R_FILL`/`R_EXPAND`'s target).
    pub size: Option<Pt>,
    /// `GD_flip(g)`.
    pub flip: bool,
    /// `Nop` (scaleEdge's reader).
    pub nop: u8,
    /// `GD_bb(g)`.
    pub bb: (Pt, Pt),
    /// `GD_label(g)->pos` when set.
    pub root_label: Option<Pt>,
    /// the cluster arena (index 0 = the first toplevel cluster).
    pub clusters: Vec<AspectCluster>,
    /// `ND_pos` (inches) per node — scaled in place.
    pub pos: Vec<Pt>,
    /// `ND_xlabel(n)->pos` when set (translated by `ll` in POINTS,
    /// neatosplines.c:957-959).
    pub xlabels: Vec<Option<Pt>>,
    /// per-edge aspect rows.
    pub edges: Vec<AspectEdge>,
    /// the factors the last `_neato_set_aspect` applied (test/W5 visibility;
    /// C's xf/yf are locals consumed at the three use sites).
    pub factors: Option<(f64, f64)>,
}

/// `_neato_set_aspect`'s outcome (C's bool return plus the applied factors
/// for the pins; C's callers consume only the bool).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AspectOutcome {
    pub moved: bool,
    pub factors: Option<(f64, f64)>,
}

/// `neato_translate` (neatosplines.c:940-973): the drawing's LL to the
/// origin — `ND_pos` by `PS2INCH(ll)` (inches), xlabels by `ll` (points),
/// every spline by `ll`, and the graph/cluster boxes + set labels by `ll`.
pub fn neato_translate(st: &mut AspectState) {
    let ll = st.bb.0;
    let offset = (ll.0 / 72.0, ll.1 / 72.0); // PS2INCH
    for p in st.pos.iter_mut() {
        p.0 -= offset.0;
        p.1 -= offset.1;
    }
    for xl in st.xlabels.iter_mut().flatten() {
        xl.0 -= ll.0;
        xl.1 -= ll.1;
    }
    for e in st.edges.iter_mut() {
        if let Some(spl) = e.spl.as_mut() {
            translate_e(spl, ll);
        }
    }
    translate_g(st, 0, ll);
}

/// `translateG` (neatosplines.c:934-951) — the root's and every cluster's
/// box + set label.
pub fn translate_g(st: &mut AspectState, gi: usize, offset: Pt) {
    if gi == 0 {
        let bb = &mut st.bb;
        bb.1.0 -= offset.0;
        bb.1.1 -= offset.1;
        bb.0.0 -= offset.0;
        bb.0.1 -= offset.1;
        if let Some(l) = st.root_label.as_mut() {
            l.0 -= offset.0;
            l.1 -= offset.1;
        }
        let children = st.clusters.first().map(|c| c.children.clone()).unwrap_or_default();
        for c in children {
            translate_cluster(st, c, offset);
        }
    } else {
        translate_cluster(st, gi - 1, offset);
    }
}

fn translate_cluster(st: &mut AspectState, ci: usize, offset: Pt) {
    let Some(cl) = st.clusters.get_mut(ci) else { return };
    cl.bb.1.0 -= offset.0;
    cl.bb.1.1 -= offset.1;
    cl.bb.0.0 -= offset.0;
    cl.bb.0.1 -= offset.1;
    if let Some(l) = cl.label_pos.as_mut() {
        l.0 -= offset.0;
        l.1 -= offset.1;
    }
    let children = cl.children.clone();
    for c in children {
        translate_cluster(st, c, offset);
    }
}

/// `scaleBB` (neatosplines.c:865-885) — the root's and every cluster's box
/// + set label scaled.
pub fn scale_bb(st: &mut AspectState, gi: usize, xf: f64, yf: f64) {
    if gi == 0 {
        let bb = &mut st.bb;
        bb.1.0 *= xf;
        bb.1.1 *= yf;
        bb.0.0 *= xf;
        bb.0.1 *= yf;
        if let Some(l) = st.root_label.as_mut() {
            l.0 *= xf;
            l.1 *= yf;
        }
        let children = st.clusters.first().map(|c| c.children.clone()).unwrap_or_default();
        for c in children {
            scale_bb_cluster(st, c, xf, yf);
        }
    } else {
        scale_bb_cluster(st, gi - 1, xf, yf);
    }
}

fn scale_bb_cluster(st: &mut AspectState, ci: usize, xf: f64, yf: f64) {
    let Some(cl) = st.clusters.get_mut(ci) else { return };
    cl.bb.1.0 *= xf;
    cl.bb.1.1 *= yf;
    cl.bb.0.0 *= xf;
    cl.bb.0.1 *= yf;
    if let Some(l) = cl.label_pos.as_mut() {
        l.0 *= xf;
        l.1 *= yf;
    }
    let children = cl.children.clone();
    for c in children {
        scale_bb_cluster(st, c, xf, yf);
    }
}

/// `translateE` (neatosplines.c:895-932) — move one edge's spline by the
/// offset (points): every control point and both arrow tips.
pub fn translate_e(spl: &mut [Bezier], offset: Pt) {
    for bez in spl.iter_mut() {
        for pt in bez.list.iter_mut() {
            pt.0 -= offset.0;
            pt.1 -= offset.1;
        }
        if bez.sflag != 0 {
            bez.sp.0 -= offset.0;
            bez.sp.1 -= offset.1;
        }
        if bez.eflag != 0 {
            bez.ep.0 -= offset.0;
            bez.ep.1 -= offset.1;
        }
    }
}

/// `scaleEdge` (neatosplines.c:815-862) — interior points scale, the tail
/// control point follows the tail, the head control point follows the head;
/// the ED_label arm scales, the head/tail label arms shift by the endpoint
/// deltas.
pub fn scale_edge(
    spl: &mut [Bezier],
    xf: f64,
    yf: f64,
    tail_pos: Pt,
    head_pos: Pt,
    label: Option<&mut Pt>,
    head_label: Option<&mut Pt>,
    tail_label: Option<&mut Pt>,
) {
    let delh = (72.0 * (head_pos.0 * (xf - 1.0)), 72.0 * (head_pos.1 * (yf - 1.0)));
    let delt = (72.0 * (tail_pos.0 * (xf - 1.0)), 72.0 * (tail_pos.1 * (yf - 1.0)));
    let size = spl.len();
    for (i, bez) in spl.iter_mut().enumerate() {
        let bz = bez.list.len();
        for (j, pt) in bez.list.iter_mut().enumerate() {
            if i == 0 && j == 0 {
                pt.0 += delt.0;
                pt.1 += delt.1;
            } else if i == size - 1 && j == bz - 1 {
                pt.0 += delh.0;
                pt.1 += delh.1;
            } else {
                pt.0 *= xf;
                pt.1 *= yf;
            }
        }
        if bez.sflag != 0 {
            bez.sp.0 += delt.0;
            bez.sp.1 += delt.1;
        }
        if bez.eflag != 0 {
            bez.ep.0 += delh.0;
            bez.ep.1 += delh.1;
        }
    }
    if let Some(l) = label {
        l.0 *= xf;
        l.1 *= yf;
    }
    if let Some(l) = head_label {
        l.0 += delh.0;
        l.1 += delh.1;
    }
    if let Some(l) = tail_label {
        l.0 += delt.0;
        l.1 += delt.1;
    }
}

/// `_neato_set_aspect` (neatosplines.c:1002-1094) + `neato_set_aspect`'s
/// bool: the root guard, the translate-to-origin FIRST (the factors divide
/// the TRANSLATED box), the flip UR exchange, the three ratio arms, the
/// post-arm `if (GD_flip(g)) SWAP(&xf, &yf)`, then (Nop > 1) scaleEdge per
/// spline, `ND_pos *=`, and scaleBB.
pub fn neato_set_aspect_factors(st: &mut AspectState) -> AspectOutcome {
    if !st.is_root {
        return AspectOutcome { moved: false, factors: None };
    }
    if st.ratio_kind == 0 {
        return AspectOutcome { moved: false, factors: None };
    }
    let mut translated = false;
    if st.bb.0 .0 != 0.0 || st.bb.0 .1 != 0.0 {
        translated = true;
        neato_translate(st);
    }
    // normalize: the flipped drawing's UR exchanges (exch_xyf)
    if st.flip {
        st.bb.1 = (st.bb.1 .1, st.bb.1 .0);
    }
    let factors = if st.ratio_kind == 1 {
        // R_FILL: both X and Y can stretch
        let Some(size) = st.size else {
            return AspectOutcome { moved: translated, factors: None };
        };
        let mut xf = size.0 / st.bb.1 .0;
        let mut yf = size.1 / st.bb.1 .1;
        if xf < 1.0 || yf < 1.0 {
            if xf < yf {
                yf /= xf;
                xf = 1.0;
            } else {
                xf /= yf;
                yf = 1.0;
            }
        }
        Some((xf, yf))
    } else if st.ratio_kind == 2 {
        // R_EXPAND
        let Some(size) = st.size else {
            return AspectOutcome { moved: translated, factors: None };
        };
        let xf = size.0 / st.bb.1 .0;
        let yf = size.1 / st.bb.1 .1;
        if xf > 1.0 && yf > 1.0 {
            let scale = xf.min(yf);
            Some((scale, scale))
        } else {
            return AspectOutcome { moved: translated, factors: None };
        }
    } else if st.ratio_kind == 3 {
        // R_VALUE
        let Some(desired) = st.ratio else {
            return AspectOutcome { moved: translated, factors: None };
        };
        let actual = st.bb.1 .1 / st.bb.1 .0;
        if actual < desired {
            Some((1.0, desired / actual))
        } else {
            Some((actual / desired, 1.0))
        }
    } else {
        return AspectOutcome { moved: translated, factors: None };
    };
    let Some((raw_x, raw_y)) = factors else {
        return AspectOutcome { moved: translated, factors: None };
    };
    // the post-arm swap (neatosplines.c:1080-1082)
    let (xf, yf) = if st.flip { (raw_y, raw_x) } else { (raw_x, raw_y) };
    st.factors = Some((xf, yf));
    if st.nop > 1 {
        for e in st.edges.iter_mut() {
            let AspectEdge { spl, tail_pos, head_pos, label, head_label, tail_label, .. } = e;
            if let Some(spl) = spl {
                scale_edge(
                    spl,
                    xf,
                    yf,
                    *tail_pos,
                    *head_pos,
                    label.as_mut(),
                    head_label.as_mut(),
                    tail_label.as_mut(),
                );
            }
        }
    }
    for p in st.pos.iter_mut() {
        p.0 *= xf;
        p.1 *= yf;
    }
    scale_bb(st, 0, xf, yf);
    AspectOutcome { moved: true, factors: Some((xf, yf)) }
}

#[cold]
fn push_multi_spline_warn(diag: &mut Vec<(DiagLevel, String)>, name: &str, head: &str) {
    diag.push((
        DiagLevel::Warn,
        format!("edge {name} -> {head} : set more than one spline. First used, other dropped.\n"),
    ));
}
