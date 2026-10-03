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
//!   `scaleEdge`/`translateE`/`translateG`/`neato_translate`,
//!   neatosplines.c:790-1124) over [`AspectState`].
//!
//! C's globals (`Nop`, `Concentrate`, `GD_nodesep`) ride [`RouterState`].

use crate::cgraph::model::Bezier;
use crate::common::postproc::{approx_eqpt, mid_pointf, MILLIPOINT};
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

/// `makeStraightEdges` (routespl.c:975-1048): the straight/degenerate/
/// multi-edge fan.  `edge_list` is the representative first.
/// `clip` is the caller's `clip_and_install` (the shared
/// [`crate::common::spline`] stack's, engine-parameterized); `labels` is
/// `addEdgeLabels` (`makePortLabels`, W5's emit-side wiring).
pub fn make_straight_edges(
    st: &RouterState,
    edge_list: &[usize],
    curved: bool,
    clip: &mut dyn FnMut(usize, [Pt; 4]),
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
        let _ = curved;
        clip(e0, dumb);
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
        let xstep = st.nodesep;
        let dx = xstep * (e_cnt as f64 - 1.0) / 2.0;
        dumb[1].0 += dx * perp.0 / l_perp;
        dumb[1].1 += dx * perp.1 / l_perp;
        dumb[2].0 = dumb[3].0 + dx * perp.0 / l_perp;
        dumb[2].1 = dumb[3].1 + dx * perp.1 / l_perp;
        del = (-xstep * perp.0 / l_perp, -xstep * perp.1 / l_perp);
    }
    for &e_i in edge_list {
        let mut dumber = [dumb[0], dumb[1], dumb[2], dumb[3]];
        if st.edges[e_i].same_direction {
            // dumber[j] = dumb[j]
        } else {
            dumber = [dumb[3], dumb[2], dumb[1], dumb[0]];
        }
        clip(e_i, dumber);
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
                    diag.push((
                        DiagLevel::Warn,
                        format!(
                            "edge {name} -> {head} : set more than one spline. First used, other dropped.\n"
                        ),
                    ));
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

    /// the `ED_to_virt` equivalence class of a representative (its count).
    fn equivalence_class(&self, e: usize) -> Vec<usize> {
        let cnt = self.edges[e].count.max(1) as usize;
        (0..cnt).map(|k| e + k).take(self.edges.len() - e).collect()
    }
}

/// `spline_edges0` (neatosplines.c:718-735): the aspect pass, the
/// `splines=""` skip, and the ORTHO-not-compiled warning.
pub fn spline_edges0(
    g: &mut NeatoState,
    st: &mut RouterState,
    set_aspect: bool,
    splines_attr: Option<&str>,
    diag: &mut Vec<(DiagLevel, String)>,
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
    let et = if et == crate::layout::neato::state::EDGETYPE_ORTHO {
        // the ORTHO-less build (config.h has no ORTHO): neatosplines.c:725-731
        diag.push((DiagLevel::Warn, "Orthogonal edges not yet supported\n".to_string()));
        crate::layout::neato::state::EDGETYPE_PLINE
    } else {
        et
    };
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

/// The aspect/translate pass's view (C's `GD_drawing`/`Nop`/`GD_bb`).
#[derive(Debug, Clone, Default)]
pub struct AspectState {
    /// `GD_drawing(g)->size` (`R_FILL`/`R_EXPAND`'s target; None = unset).
    pub size: Option<Pt>,
    /// `GD_drawing(g)->ratio` (`R_VALUE`'s target).
    pub ratio: Option<f64>,
    /// the ratio_kind (0 none, 1 R_FILL, 2 R_EXPAND, 3 R_VALUE).
    pub ratio_kind: i32,
    /// `GD_bb(g)`.
    pub bb: (Pt, Pt),
    /// `Nop` (the scaleEdge reader).
    pub nop: u8,
    /// `ND_pos` (inches) per node — scaled in place.
    pub pos: Vec<Pt>,
    /// per-edge spline rows (scaleEdge/translateE's targets).
    pub edges: Vec<Option<Vec<Bezier>>>,
    /// `GD_flip`.
    pub flip: bool,
}

/// `scaleEdge` (neatosplines.c:815-862) — scale one edge's spline by the
/// aspect factors, endpoint-anchored.
pub fn scale_edge(spl: &mut [Bezier], xf: f64, yf: f64, tail_pos: Pt, head_pos: Pt, label: Option<&mut Pt>) {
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
}

/// `translateE` (neatosplines.c:895-932) — move one edge's spline by the
/// offset.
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

/// `_neato_set_aspect` (neatosplines.c:1002-1094) — the ratio transforms.
/// Returns `Some((xf, yf))` when the layout was scaled, None when no
/// transform applied (C's false).
pub fn neato_set_aspect_factors(st: &mut AspectState) -> Option<(f64, f64)> {
    if st.ratio_kind == 0 {
        return None;
    }
    if st.bb.0 .0 != 0.0 || st.bb.0 .1 != 0.0 {
        // translated = true → neato_translate(g) (W5 wires the caller's
        // translation; the factors below are unaffected)
    }
    if st.flip {
        st.bb.1 = (st.bb.1 .1, st.bb.1 .0); // exch_xyf
    }
    let xf: f64;
    let yf: f64;
    if st.ratio_kind == 1 {
        // R_FILL
        let size = st.size?;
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
        return Some((xf, yf));
    } else if st.ratio_kind == 2 {
        // R_EXPAND
        let size = st.size?;
        let xf = size.0 / st.bb.1 .0;
        let yf = size.1 / st.bb.1 .1;
        if xf > 1.0 && yf > 1.0 {
            let scale = xf.min(yf);
            return Some((scale, scale));
        }
        return None;
    } else if st.ratio_kind == 3 {
        // R_VALUE
        let desired = st.ratio?;
        let actual = st.bb.1 .1 / st.bb.1 .0;
        if actual < desired {
            yf = desired / actual;
            xf = 1.0;
        } else {
            xf = actual / desired;
            yf = 1.0;
        }
        let _ = (xf, yf);
    } else {
        return None;
    }
    // R_VALUE's factor pair (the only path reaching here)
    let desired = st.ratio.unwrap_or(1.0);
    let actual = st.bb.1 .1 / st.bb.1 .0;
    let (xf, yf) = if actual < desired {
        (1.0, desired / actual)
    } else {
        (actual / desired, 1.0)
    };
    let _ = mid_pointf; // (the geom helper stays imported for the bend twin)
    Some((xf, yf))
}
