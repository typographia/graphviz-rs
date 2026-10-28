//! The neato family's edge router — `splineEdges`/`spline_edges_`
//! (neatosplines.c:746-712) over the engine's own shape tables: the
//! `resolvePorts` pass, the `equivEdge` (n1,p1,n2,p2) coalescing
//! (neatosplines.c:164-200), the LINE straight-edge arm through the landed
//! [`make_straight_edges`] + [`spline::clip_and_install`], and the self-arc
//! arm through the landed `make_self_edge`.
//!
//! The `edgetype >= EDGETYPE_PLINE` obstacle arm (makeObstacle/Plegal/
//! Pobsopen/getPath/makeSpline, neatosplines.c:243-585) is ported
//! ([`spline_edges_obstacle`]), and `EDGETYPE_CURVED` routes its bend
//! through the cycle centroid in the LINE arm.
//!
//! Indexing: every table here is ROOT-indexed (NodeId / the root edge
//! arena) — the engine's ND_coord table is root-indexed too, and a node
//! belongs to exactly one component on the pack path, so the scope walks
//! only ever read.

use crate::cgraph::model::{AttrCat, Graph, Spline};
use crate::layout::support::pathplan::{
    in_poly, make_polyline as pp_make_polyline, pobsopen, pobspath, proutespline, PPoly,
    RouteScratch,
};

use crate::common::shape::{self, text, Port};
use crate::common::spline::{self, EndShape};
use crate::layout::neato::splines::{make_straight_edges, RouteEdge, RouterState};
use crate::layout::neato::state::Scope;

type Pt = (f64, f64);

/// `poly_port`'s `sides` (shapes.c:2890): the all-sides mask every
/// non-record port starts from.  It is not cosmetic: `compassPort` masks the
/// returned `side` bits with it (`side = sides & SIDE_LEFT`, shapes.c:2794),
/// and the self-arc dispatch reads those bits to choose left/right/top.
const ALL_SIDES: u8 = shape::SIDE_BOTTOM | shape::SIDE_RIGHT | shape::SIDE_TOP | shape::SIDE_LEFT;

/// `late_double(e, sym, dflt, min)` (utils.c:56-70) — the EDGE form (the
/// dot engine's compound.rs twin is dotgen-local; the neato router carries
/// this one for penwidth/arrowsize).
fn late_double_edge(g: &Graph, e: usize, name: &str, dflt: f64, min: f64) -> f64 {
    if g.attr_def(&[], AttrCat::Edge, name).is_none() {
        return dflt;
    }
    match g.edges[e].attrs.get(name) {
        Some(raw) if !raw.is_empty() => match crate::common::strconv::c_strtod(raw) {
            Some((v, _)) if v < min => min,
            Some((v, _)) => v,
            None => dflt,
        },
        _ => dflt,
    }
}

/// `late_double(g, sym, dflt, min)` — the GRAPH form.
fn late_double_graph(g: &Graph, name: &str, dflt: f64, min: f64) -> f64 {
    if g.attr_def(&[], AttrCat::Graph, name).is_none() {
        return dflt;
    }
    match g.attr(&[], AttrCat::Graph, name) {
        Some(raw) if !raw.is_empty() => match crate::common::strconv::c_strtod(raw) {
            Some((v, _)) if v < min => min,
            Some((v, _)) => v,
            None => dflt,
        },
        _ => dflt,
    }
}

/// One node's router view (`ND_shape_info` + `gv_nodesize`), built once per
/// run at engine init.
#[derive(Clone)]
pub struct NodeShapeInfo {
    /// `ND_shape_info(n)` for the poly family (`poly_init`'s output — the
    /// same run that sized the node).
    pub poly: Option<shape::PolyInfo>,
    /// `ND_shape_info(n)` for `record`/`Mrecord` (the `record_init` field
    /// tree).
    pub record: Option<shape::Field>,
    /// `ND_label(n)->u.html` when the label parsed to a TABLE — `poly_port`'s
    /// `htmlPort` branch (shapes.c:2892) reads it for a `PORT="..."` cell.
    pub html: Option<shape::html::Tbl>,
    /// `ND_lw`/`ND_rw`/`ND_ht` (points).
    pub lw: f64,
    pub rw: f64,
    pub ht: f64,
    /// the `poly_inside` dims (poly.c:2410-2412's box pair), built at init.
    pub dims: shape::NodeDims,
    pub outline: (f64, f64),
    pub penwidth: f64,
    /// `epsf_fns.initfn = epsf_init` (shapes.c:264-269) — the shape has no
    /// polygon, so `makeObstacle`'s SH_EPSF arm builds the lw/rw/ht box.
    pub epsf: bool,
    /// `IS_BOX(n)` (shapes.c:205) - true only for the `box` polygon
    /// (its `rect`/`rectangle` aliases): the one poly family whose
    /// `compassPort` takes the exact box coordinate instead of aiming at
    /// the shape boundary (poly_port, shapes.c:2901-2907).
    pub is_box: bool,
    /// `ND_xlabel(n)` (utils.c:443-447) — the record `common_init_node`
    /// built; the postproc's addXLabels consumes it.
    pub xlabel: Option<crate::common::shape::text::TextLabel>,
}

impl NodeShapeInfo {
    fn node_box(&self) -> ((f64, f64), (f64, f64)) {
        // compassPort's `bp == NULL` box (shapes.c:2724-2731) uses ND_lw
        // on BOTH sides (`b.UR.x = ND_lw(n); b.LL.x = -b.UR.x;`) even
        // though the node spans -rw..+lw; the port keeps that quirk.
        ((-self.lw, -self.ht / 2.0), (self.lw, self.ht / 2.0))
    }

    /// the `EndShape` the clip's inside test reads (`ND_shape(n)->fns->
    /// insidefn`): `poly_inside` for the poly family, `record_inside` for
    /// records, none when the shape is unbound.
    fn end_shape(&self, rankdir: u8) -> EndShape<'_> {
        if let Some(info) = &self.poly {
            EndShape::Poly(info, &self.dims, rankdir)
        } else if let Some(field) = &self.record {
            EndShape::Record(field, self.penwidth, rankdir)
        } else if self.epsf {
            // epsf_fns.insidefn = epsf_inside (shapes.c:271)
            EndShape::Epsf(&self.dims, rankdir)
        } else {
            EndShape::None
        }
    }

}

/// The engine's router tables (per ROOT node/edge index).
#[derive(Clone, Default)]
pub struct RouterTables {
    pub nodes: Vec<NodeShapeInfo>,
    /// `ED_tail_port`/`ED_head_port` (chkPort's values at edge init).
    pub ports: Vec<(Port, Port)>,
    /// `GD_nodesep(g->root)` (points) — the self-arc `stepx`.
    pub nodesep: f64,
    /// `GD_rankdir(g)` (input.c:639-650 — the low 2 bits, TB=0/LR=1/BT=2/RL=3):
    /// neato ignores it for LAYOUT but the shape/port code reads it
    /// (compassPort's rotations, closestSide's cvtPt), so the router must
    /// carry the graph's real rankdir like every C port call does.
    pub rankdir: u8,
    /// `common_init_edge`'s four label records and the `GD_has_labels` bits,
    /// per root edge — `neato_init_node_edge`'s edge half.  Empty on the
    /// `build_silent` rebuilds (fdp already ran the init); the engines fill
    /// it with [`Self::init_edge_records`].
    pub edge_labels: Vec<crate::layout::support::nodeinit::EdgeLabelRecords>,
}

impl RouterTables {
    /// `neato_init_node_edge`'s geometry half.  Per node:
    /// `common_init_node` (the shape's initfn — the same run that sizes the
    /// node) + `gv_nodesize`; per edge, `chkPort`'s port values — a compass
    /// spelling resolves against the node box at init (`ictxt = NULL`):
    /// `poly_port`'s compass arm (shapes.c:2894-2917) for the poly family,
    /// `record_port`'s field box (shapes.c:3743-3755) for records.
    pub fn build(g: &mut Graph, diag: &mut crate::layout::Diagnostics) -> RouterTables {
        // input.c:641-650 — the rankdir spelling's code (TB is the default
        // and the zero); the shape/port code reads it under neato
        let rankdir = match g.attr(&[], AttrCat::Graph, "rankdir") {
            Some("LR") => 1u8,
            Some("BT") => 2,
            Some("RL") => 3,
            _ => 0,
        };
        let n_nodes = g.iter_nodes().count();
        let mut nodes = Vec::with_capacity(n_nodes);
        for id in 0..n_nodes {
            let init = crate::layout::support::nodeinit::common_init_node(g, id, diag, None);
            let dims = shape::NodeDims {
                width: init.poly_w,
                height: init.poly_h,
                outline_width: init.outline.0 / shape::POINTS_PER_INCH,
                outline_height: init.outline.1 / shape::POINTS_PER_INCH,
                lw: init.lw,
                rw: init.rw,
                ht: init.ht,
                penwidth: text::late_double_node(g, id, "penwidth", 1.0, 0.0),
                // NOTE: neato runs the shape/port code with GD_rankdir's
                // LOW bits = TB (input.c:651-653 — use_rankdir=false stores
                // `rankdir << 2`, the real LR/RL only in bits 2-3 for
                // GD_rankdir2/GD_realflip readers like record_init's
                // lr_top).  So poly_inside's rotation, compassPort's and
                // closestSide's cvtPt all see 0 here and the flag stays
                // false: threading the rankdir spelling (flipped:
                // matches!(rankdir,1|3) + end_shape(rankdir)) rotates a
                // pipeline C never rotates and regressed the corpus
                // (305->287, longflat et al) — do not re-thread.
                flipped: false,
            };
            nodes.push(NodeShapeInfo {
                poly: init.poly,
                record: init.record,
                html: match init.label.html_label {
                    Some(shape::html::Label::Tbl(t)) => Some(*t),
                    _ => None,
                },
                lw: init.lw,
                rw: init.rw,
                ht: init.ht,
                dims,
                outline: init.outline,
                penwidth: dims.penwidth,
                is_box: matches!(
                    text::late_nnstring_node(g, id, "shape", "ellipse").as_str(),
                    "box" | "rect" | "rectangle"
                ),
                epsf: matches!(
                    shape::bind_shape(shape::effective_shape_name(
                        g,
                        id,
                        &text::late_nnstring_node(g, id, "shape", "ellipse"),
                    )),
                    Some(shape::ShapeBind::Epsf)
                ),
                xlabel: init.xlabel,
            });
        }

        let mut ports = Vec::with_capacity(g.edges.len());
        for (i, e) in g.edges.iter().enumerate() {
            let mut tp = edge_port(g, e.tail, &nodes[e.tail], e.attrs.get("tailport").unwrap_or(""));
            let mut hp = edge_port(g, e.head, &nodes[e.head], e.attrs.get("headport").unwrap_or(""));
            // `if (noClip(e, E_tailclip)) ED_tail_port(e).clip = false;`
            // (utils.c:558-566; noClip :476-486) — a declared, non-empty
            // `tailclip`/`headclip` that does not mapbool to true stops the
            // endpoint clip in clip_and_install
            if no_clip(g, i, "tailclip") {
                tp.clip = false;
            }
            if no_clip(g, i, "headclip") {
                hp.clip = false;
            }
            ports.push((tp, hp));
        }

        // `GD_nodesep(g->root)` (input.c's parse: late_double dflt 0.25 min
        // 0.02, INCH2PS at the use)
        // input.c:659 - `GD_nodesep(g) = POINTS(xf)` = ROUND(inches * 72):
        // an int in points. Keeping the raw product left the self-arc
        // stepx fractional (0.57in -> 41.04 instead of 41), which shifted
        // every self-loop by the fraction.
        let nodesep =
            (crate::common::shape::POINTS_PER_INCH * late_double_graph(g, "nodesep", 0.25, 0.02)
                + 0.5) as i32 as f64;
        RouterTables {
            nodes,
            ports,
            nodesep,
            rankdir,
            edge_labels: Vec::new(),
        }
    }

    /// `neato_init_node_edge`'s edge half (neatoinit.c:142-146):
    /// `common_init_edge` per edge in C's `agfstout` walk — the four label
    /// records, the `GD_has_labels` bits and the `chkPort` warnings, in that
    /// per-edge interleave.  Runs once, before any routing.
    pub fn init_edge_records(&mut self, g: &Graph, diag: &mut crate::layout::Diagnostics) {
        self.edge_labels = crate::layout::support::nodeinit::init_edges(g, diag);
    }

    /// [`Self::build`] without the diagnostic channel.  fdp's
    /// `fdp_init_node_edge` already ran `common_init_node` for every node
    /// (fdpinit.c:99), so this re-derivation must not repeat its records
    /// (a record label's `bad label format` would print twice).  C's
    /// router reads the ND_shape records the init left instead of
    /// re-initialising, so nothing is lost.
    pub fn build_silent(g: &mut Graph) -> RouterTables {
        // the rebuild re-runs `common_init_node` on nodes C initialised once:
        // keep the sizing, drop the repeated raise-time bytes
        let _quiet = crate::layout::support::nodeinit::SilentGuard::new();
        let mut scratch = crate::layout::Diagnostics::default();
        Self::build(g, &mut scratch)
    }
}

/// `chkPort`'s value half for one endpoint: an empty portname is the
/// default (center, clip=true, undefined); a compass spelling resolves
/// through the shape's `portfn`.
fn edge_port(_g: &Graph, _n: usize, info: &NodeShapeInfo, raw: &str) -> Port {
    let (portname, compass, _) = shape::chk_port(raw);
    if portname.is_empty() {
        // C: `static port Center = {.theta = -1, .clip = true}`
        return Port::center();
    }
    let node_box = info.node_box();
    // C's poly_port (shapes.c:2900-2907): `ictxtp` is NULL only for
    // IS_BOX; every other poly shape aims the compass ray at the shape
    // boundary through its insidefn (compassPoint's bisection). Passing
    // NULL everywhere took the exact box coordinate and left east/west
    // ports up to the 0.5pt clip tolerance off C's point.
    let inside = |pt: Pt| {
        if info.epsf {
            // epsf_fns.insidefn = epsf_inside (shapes.c:271)
            shape::epsf_inside_rankdir(&info.dims, pt, 0)
        } else {
            shape::poly_inside_rankdir(
                info.poly.as_ref().expect("poly shape"),
                &info.dims,
                None,
                pt,
                0,
            )
        }
    };
    let ictxt: Option<&dyn Fn(Pt) -> bool> = if info.is_box || (info.poly.is_none() && !info.epsf) {
        None
    } else {
        Some(&inside)
    };
    match &info.record {
        Some(field) => {
            // `record_port` (shapes.c:3743-3755): the field's box, then the
            // compass against it — compassPort's `sides` is the FIELD's
            // node-boundary mask (subf->sides, pos_reclbl's propagation),
            // which the `_` arm stores into the dyna port and resolvePort's
            // closestSide reads (shapes.c:4265); passing 0 here would send
            // every unspecified record port to the center
            match shape::map_rec_port(field, portname) {
                Some(f) => {
                    shape::compass_port(Some(f.b), node_box, compass.unwrap_or("_"), f.sides, None, 0).0
                }
                None => shape::compass_port(Some(field.b), node_box, portname, field.sides, None, 0).0,
            }
        }
        None if info.html.is_some() => {
            // `poly_port`'s htmlPort branch (shapes.c:2892-2897): a node
            // whose label parsed to an HTML *table* resolves a PORT NAME
            // through the cell's box (`html_port`, htmltable.c:918-934 —
            // the box in the parse's node-relative frame), then the compass
            // against it with the cell's side mask; a MISS falls to C's
            // `else` arm below.
            let tbl = info.html.as_ref().expect("checked");
            if let Some((box_, sides)) = shape::html::html_port(tbl, portname) {
                shape::compass_port(Some(box_), node_box, compass.unwrap_or("_"), sides, None, 0).0
            } else {
                shape::compass_port(None, node_box, portname, ALL_SIDES, ictxt, 0).0
            }
        }
        None => {
            // `poly_port` (shapes.c:2880-2911): for poly shapes the
            // PORTNAME is the compass spelling — compassPort runs on it
            // directly (poly_port's local `compass` default "_" never
            // reaches the non-HTML arm); passing the "_" default here
            // would send every explicit compass to the dyna arm instead
            shape::compass_port(None, node_box, portname, ALL_SIDES, ictxt, 0).0
        }
    }
}

/// The router's outcome: the splines per root edge and the bb every
/// `clip_and_install` grew (C's `update_bb_bz(&GD_bb(g), cp)`).
pub struct RouteOutcome {
    pub splines: Vec<Option<Spline>>,
    pub bb: (Pt, Pt),
    /// `makePortLabels`' placed `head_lp`/`tail_lp` points (None = the
    /// record is unset/absent — no attribute)
    pub head_label_pos: Vec<Option<Pt>>,
    pub tail_label_pos: Vec<Option<Pt>>,
    pub head_label_set: Vec<bool>,
    pub tail_label_set: Vec<bool>,
    /// `ED_label`'s placed point for the SELF-ARC members — the self fns'
    /// own label arm (splines.c:862-864/969-971/1040-1042/1114-1116) sets
    /// pos and set during routing, and `makeSelfArcs` then grows GD_bb by
    /// the label box (neatosplines.c:224/:237).  None/false everywhere
    /// else: a plain edge's label record stays unset for addXLabels.
    pub label_pos: Vec<Option<Pt>>,
    pub label_set: Vec<bool>,
}

/// `splineEdges` + `spline_edges_` for one layout unit (the scope's graph
/// view).  `coords` is the engine's ND_coord table (points, ROOT-indexed —
/// neato_set_aspect filled it before this runs); `bb` enters as
/// `compute_bb`'s result and leaves as the spline-grown GD_bb.
#[allow(clippy::too_many_arguments)]
pub fn spline_edges_engine(
    g: &Graph,
    scope: &Scope,
    tables: &mut RouterTables,
    coords: &mut [Pt],
    bb: &mut (Pt, Pt),
    edge_type: u16,
    directed: bool,
    concentrate: bool,
    diag: &mut crate::layout::Diagnostics,
) -> RouteOutcome {
    // `spline_edges0`'s `if (et == EDGETYPE_NONE) return;`
    // (neatosplines.c:807): `splines=none` and the empty `splines=""`
    // route NOTHING — no edge record, no label pass.  The port used to fall
    // through to the LINE arm and emit pos= on every edge.
    if edge_type == spline::EDGETYPE_NONE {
        let n = g.edges.len();
        return RouteOutcome {
            splines: vec![None; n],
            bb: *bb,
            head_label_pos: vec![None; n],
            tail_label_pos: vec![None; n],
            head_label_set: vec![false; n],
            tail_label_set: vec![false; n],
            label_pos: vec![None; n],
            label_set: vec![false; n],
        };
    }

    let n_edges = g.edges.len();
    let splines: std::cell::RefCell<Vec<Option<Spline>>> =
        std::cell::RefCell::new((0..n_edges).map(|_| None).collect());
    let head_label_pos: std::cell::RefCell<Vec<Option<Pt>>> =
        std::cell::RefCell::new((0..n_edges).map(|_| None).collect());
    let tail_label_pos: std::cell::RefCell<Vec<Option<Pt>>> =
        std::cell::RefCell::new((0..n_edges).map(|_| None).collect());
    let head_label_set: std::cell::RefCell<Vec<bool>> =
        std::cell::RefCell::new(vec![false; n_edges]);
    let tail_label_set: std::cell::RefCell<Vec<bool>> =
        std::cell::RefCell::new(vec![false; n_edges]);
    let label_pos: std::cell::RefCell<Vec<Option<Pt>>> =
        std::cell::RefCell::new((0..n_edges).map(|_| None).collect());
    let label_set: std::cell::RefCell<Vec<bool>> =
        std::cell::RefCell::new(vec![false; n_edges]);

    // the obstacle family: splines=true (SPLINE), splines=polyline (PLINE)
    // and splines=ortho (ORTHO) route through makeObstacle + pathplan
    if edge_type >= spline::EDGETYPE_PLINE {
        return spline_edges_obstacle(
            g,
            scope,
            tables,
            coords,
            bb,
            edge_type,
            directed,
            concentrate,
            diag,
            &splines,
            &head_label_pos,
            &tail_label_pos,
            &head_label_set,
            &tail_label_set,
            &label_pos,
            &label_set,
        );
    }

    spline_edges_line(
        g,
        scope,
        tables,
        coords,
        bb,
        edge_type,
        directed,
        concentrate,
        &splines,
        &label_pos,
        &label_set,
    )
}

/// The LINE arm (splineEdges' body + spline_edges_' no-obstacle path).
#[allow(clippy::too_many_arguments)]
fn spline_edges_line(
    g: &Graph,
    scope: &Scope,
    tables: &mut RouterTables,
    coords: &mut [Pt],
    bb: &mut (Pt, Pt),
    edge_type: u16,
    directed: bool,
    concentrate: bool,
    splines: &std::cell::RefCell<Vec<Option<Spline>>>,
    label_pos: &std::cell::RefCell<Vec<Option<Pt>>>,
    label_set: &std::cell::RefCell<Vec<bool>>,
) -> RouteOutcome {
    // splineEdges' entry passes: resolvePorts, then the equivEdge map
    resolve_ports(g, scope, tables, coords);
    let (count, to_virt, leader_of) = equiv_edges(g, scope, tables);

    // the makePortLabels rows (the addEdgeLabels half of the drawing pass)
    let head_label_pos: std::cell::RefCell<Vec<Option<Pt>>> =
        std::cell::RefCell::new((0..g.edges.len()).map(|_| None).collect());
    let tail_label_pos: std::cell::RefCell<Vec<Option<Pt>>> =
        std::cell::RefCell::new((0..g.edges.len()).map(|_| None).collect());
    let head_label_set: std::cell::RefCell<Vec<bool>> =
        std::cell::RefCell::new(vec![false; g.edges.len()]);
    let tail_label_set: std::cell::RefCell<Vec<bool>> =
        std::cell::RefCell::new(vec![false; g.edges.len()]);

    draw_straight_pass(
        g,
        scope,
        tables,
        coords,
        bb,
        edge_type,
        directed,
        concentrate,
        splines,
        &head_label_pos,
        &tail_label_pos,
        &head_label_set,
        &tail_label_set,
        label_pos,
        label_set,
        &count,
        &to_virt,
        &leader_of,
        false,
    )
}

/// The drawing pass when `vconfig == NULL` (neatosplines.c:667-706):
/// `useEdges && ED_spl(e)` keeps the attached route and runs
/// `addEdgeLabels` only; every other edge rides makeStraightEdge.  The LINE
/// arm and the ORTHO fallback share this pass — they differ only in
/// `use_edges` (C's `Nop > 1 || the ortho attach ran`).
#[allow(clippy::too_many_arguments)]
fn draw_straight_pass(
    g: &Graph,
    scope: &Scope,
    tables: &mut RouterTables,
    coords: &mut [Pt],
    bb: &mut (Pt, Pt),
    edge_type: u16,
    directed: bool,
    concentrate: bool,
    splines: &std::cell::RefCell<Vec<Option<Spline>>>,
    head_label_pos: &std::cell::RefCell<Vec<Option<Pt>>>,
    tail_label_pos: &std::cell::RefCell<Vec<Option<Pt>>>,
    head_label_set: &std::cell::RefCell<Vec<bool>>,
    tail_label_set: &std::cell::RefCell<Vec<bool>>,
    label_pos: &std::cell::RefCell<Vec<Option<Pt>>>,
    label_set: &std::cell::RefCell<Vec<bool>>,
    count: &[i32],
    to_virt: &[Option<usize>],
    leader_of: &[Option<usize>],
    use_edges: bool,
) -> RouteOutcome {
    // the router's view of the scope's edges (the landed
    // make_straight_edges' input rows): row r <=> root edge arena[r]
    let nodes = scope.nodes(g);
    // the component box is frozen before any edge installs; the root's box
    // is the one clip_and_install grows, so it stays live there
    let frozen_bb = *bb;
    let mut arena: Vec<usize> = Vec::new(); // row -> root edge index
    for &n in &nodes {
        for ei in scope.out_edges(g, n) {
            arena.push(ei);
        }
    }
    let mut rows: Vec<RouteEdge> = Vec::with_capacity(arena.len());
    for (r, &ei) in arena.iter().enumerate() {
        let (tp, hp) = &tables.ports[ei];
        // the same_direction flip: a member whose head is not the leader's
        // head runs the 4 points reversed (routespl.c:1034's aghead test)
        let same_direction = leader_of[ei]
            .map(|leader| g.edges[ei].head == g.edges[leader].head)
            .unwrap_or(true);
        let _ = r;
        rows.push(RouteEdge {
            idx: r,
            tail_coord: coords[g.edges[ei].tail],
            head_coord: coords[g.edges[ei].head],
            tail_port: tp.p,
            head_port: hp.p,
            count: count[ei],
            to_virt: to_virt[ei].map(|v| arena.iter().position(|&x| x == v).expect("chain member walked")),
            same_direction,
            tail_name: g.node(g.edges[ei].tail).name.clone(),
            head_name: g.node(g.edges[ei].head).name.clone(),
        });
    }

    let st = RouterState {
        edges: rows,
        nodesep: tables.nodesep,
        nop: 0,
        concentrate,
        state_gvsplines: false,
        edge_type,
    };

    // the drawing pass (neatosplines.c:668-705): per node, per out-edge
    let row_of: std::collections::BTreeMap<usize, usize> =
        arena.iter().enumerate().map(|(r, &ei)| (ei, r)).collect();
    for &n in &nodes {
        for ei in scope.out_edges(g, n) {
            // `if (useEdges && ED_spl(e))` (neatosplines.c:669-672): an
            // ortho-attached route keeps its spline; only addEdgeLabels
            // runs.  Nop == 3's clip arm is unreachable (the port's Nop is 0).
            if use_edges {
                let attached = splines.borrow()[ei].clone();
                if let Some(spl) = attached {
                    let (hp, hs, tp2, ts) = make_port_labels(g, ei, &spl, bb);
                    head_label_pos.borrow_mut()[ei] = hp;
                    tail_label_pos.borrow_mut()[ei] = tp2;
                    head_label_set.borrow_mut()[ei] = hs;
                    tail_label_set.borrow_mut()[ei] = ts;
                    continue;
                }
            }
            if count[ei] == 0 {
                continue; // only do representative
            }
            let (tail, head) = (g.edges[ei].tail, g.edges[ei].head);
            if tail == head {
                // makeSelfArcs(e, GD_nodesep(g->root)) — the self-arc arm
                self_arcs(
                    g,
                    tables,
                    coords,
                    bb,
                    ei,
                    directed,
                    to_virt,
                    concentrate,
                    splines,
                    Some(SelfArcLabels {
                        label_pos,
                        label_set,
                        head_label_pos,
                        tail_label_pos,
                        head_label_set,
                        tail_label_set,
                    }),
                );
            } else {
                // makeStraightEdge(g, e, et, &sinfo): the chain's dumb[] fan
                let chain_rows: Vec<usize> =
                    chain_of(ei, to_virt).iter().map(|&m| row_of[&m]).collect();
                let centroid_bb = if scope.path.is_empty() { *bb } else { frozen_bb };
                let curved_centroid = if edge_type == spline::EDGETYPE_CURVED
                    && (chain_rows.len() == 1 || concentrate)
                {
                    Some(crate::layout::support::cycles::cycle_centroid(
                        g,
                        &nodes,
                        &mut |n| coords[n],
                        ei,
                        // C: `get_centroid` reads GD_bb(gc) — the COMPONENT's
                        // box.  `clip_and_install` grows GD_bb(agraphof(tail)),
                        // which for an induced component subgraph is the ROOT
                        // graph, so the component's box never moves while its
                        // edges are installed (routespl.c:776, splines.c:318).
                        centroid_bb,
                    ))
                } else {
                    None
                };
                let g_ref = g;
                let tables_ref = &*tables;
                let coords_ref = &*coords;
                let hlp_ref = head_label_pos;
                let tlp_ref = tail_label_pos;
                let hls_ref = head_label_set;
                let tls_ref = tail_label_set;
                let mut clip = |idx: usize, pts: &[Pt]| {
                    // idx is the row — the arena's root edge index
                    let member = arena[idx];
                    let bez = clip_member(g_ref, tables_ref, coords_ref, member, pts, directed, bb);
                    // addEdgeLabels -> makePortLabels (routespl.c:1038)
                    let routed = Spline { list: vec![bez.clone()], bb: ((0.0, 0.0), (0.0, 0.0)) };
                    let (hp, hs, tp2, ts) =
                        make_port_labels(g_ref, member, &routed, bb);
                    hlp_ref.borrow_mut()[member] = hp;
                    tlp_ref.borrow_mut()[member] = tp2;
                    hls_ref.borrow_mut()[member] = hs;
                    tls_ref.borrow_mut()[member] = ts;
                    splines.borrow_mut()[member] =
                        Some(Spline { list: vec![bez], bb: ((0.0, 0.0), (0.0, 0.0)) });
                };
                make_straight_edges(&st, &chain_rows, curved_centroid, &mut clip);
            }
        }
    }

    RouteOutcome {
        splines: splines.take(),
        bb: *bb,
        head_label_pos: head_label_pos.take(),
        tail_label_pos: tail_label_pos.take(),
        head_label_set: head_label_set.take(),
        tail_label_set: tail_label_set.take(),
        label_pos: label_pos.take(),
        label_set: label_set.take(),
    }
}

// ---------------------------------------------------------------------------
// the obstacle family (neatosplines.c:250-583) — the splines=true/polyline
// router: makeObstacle, make_barriers, getPath, makeSpline, makePolyline
// ---------------------------------------------------------------------------

/// `ellipse_tangent_slope` (neatosplines.c:267-278).
fn ellipse_tangent_slope(a: f64, b: f64, p: Pt) -> f64 {
    debug_assert!(p.0 != a, "cannot handle ellipse tangent slope in horizontal extreme point");
    let sign_y = if p.1 >= 0.0 { 1.0 } else { -1.0 };
    let m = -sign_y * (b * p.0) / (a * (a * a - p.0 * p.0).sqrt());
    debug_assert!(m.is_finite(), "ellipse tangent slope is infinite");
    m
}

/// `line_intersection` (neatosplines.c:292-299) — C's `linef` is the point
/// plus the slope.
fn line_intersection(l0: (Pt, f64), l1: (Pt, f64)) -> Pt {
    let x = (l0.1 * l0.0 .0 - l0.0 .1 - l1.1 * l1.0 .0 + l1.0 .1) / (l0.1 - l1.1);
    let y = l0.0 .1 + l0.1 * (x - l0.0 .0);
    (x, y)
}

/// `circumscribed_polygon_corner_about_ellipse` (neatosplines.c:313-329).
fn circumscribed_corner(a: f64, b: f64, i: usize, nsides: usize) -> Pt {
    let angle0 = 2.0 * std::f64::consts::PI * (i as f64 - 0.5) / nsides as f64;
    let angle1 = 2.0 * std::f64::consts::PI * (i as f64 + 0.5) / nsides as f64;
    let p0 = (a * angle0.cos(), b * angle0.sin());
    let p1 = (a * angle1.cos(), b * angle1.sin());
    let m0 = ellipse_tangent_slope(a, b, p0);
    let m1 = ellipse_tangent_slope(a, b, p1);
    line_intersection((p0, m0), (p1, m1))
}

/// `makeObstacle` (neatosplines.c:311-482) — the node's CW obstacle polygon
/// at `coord` with the margin applied; `None` is C's unsupported-shape arm
/// (the node then carries `ND_lim = POLYID_NONE`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn make_obstacle(
    g: &Graph,
    n: usize,
    info: &NodeShapeInfo,
    coord: Pt,
    margin: crate::layout::neato::adjust::Expand,
    is_ortho: bool,
) -> Option<PPoly> {
    // `genPt`/`recPt` (neatosplines.c:36-45)
    let gen_pt = |x: f64, y: f64| (coord.0 + x, coord.1 + y);
    let rec_pt = |x: f64, y: f64| {
        if margin.do_add {
            (coord.0 + x + margin.x, coord.1 + y + margin.y)
        } else {
            (coord.0 + x * margin.x, coord.1 + y * margin.y)
        }
    };
    if info.epsf {
        // SH_EPSF (neatosplines.c:458-482): the lw/rw/ht box, CW order
        let ps = if margin.do_add {
            vec![
                gen_pt(-info.lw - margin.x, -info.ht - margin.y),
                gen_pt(-info.lw - margin.x, info.ht + margin.y),
                gen_pt(info.rw + margin.x, info.ht + margin.y),
                gen_pt(info.rw + margin.x, -info.ht - margin.y),
            ]
        } else {
            vec![
                rec_pt(-info.lw, -info.ht),
                rec_pt(-info.lw, info.ht),
                rec_pt(info.rw, info.ht),
                rec_pt(info.rw, -info.ht),
            ]
        };
        return Some(PPoly { ps });
    }
    if let Some(field) = &info.record {
        // SH_RECORD (neatosplines.c:436-457): the field-root box, CW order
        let b = field.b;
        let ps = if margin.do_add {
            vec![
                gen_pt(b.0.0 - margin.x, b.0.1 - margin.y),
                gen_pt(b.0.0 - margin.x, b.1.1 + margin.y),
                gen_pt(b.1.0 + margin.x, b.1.1 + margin.y),
                gen_pt(b.1.0 + margin.x, b.0.1 - margin.y),
            ]
        } else {
            vec![
                rec_pt(b.0.0, b.0.1),
                rec_pt(b.0.0, b.1.1),
                rec_pt(b.1.0, b.1.1),
                rec_pt(b.1.0, b.0.1),
            ]
        };
        return Some(PPoly { ps });
    }
    // SH_POLY / SH_POINT (neatosplines.c:324-435) — the poly family; a node
    // with no bound shape hits C's `default: obs = NULL` arm.
    let poly = info.poly.as_ref()?;
    let (sides, verts, is_poly): (usize, Vec<Pt>, bool);
    if is_ortho {
        // the ortho arm: the outline box (polyBB for `fixedshape`)
        is_poly = true;
        sides = 4;
        if poly.fixedshape {
            // polyBB over the OUTERMOST periphery ring (poly.c:795-808)
            let outp = poly.peripheries.max(1);
            let ring = &poly.vertices[(outp - 1) * poly.sides..(outp - 1) * poly.sides + poly.sides];
            let ll = ring
                .iter()
                .fold((f64::MAX, f64::MAX), |a, p| (a.0.min(p.0), a.1.min(p.1)));
            let ur = ring
                .iter()
                .fold((f64::MIN, f64::MIN), |a, p| (a.0.max(p.0), a.1.max(p.1)));
            verts = vec![ll, (ur.0, ll.1), ur, (ll.0, ur.1)];
        } else {
            // lw/rw scaled to sum to the outline width
            let width = info.lw + info.rw;
            let outline_width = info.outline.0;
            let outline_lw = if width != 0.0 { info.lw * outline_width / width } else { info.lw };
            let outline_ht = info.outline.1;
            verts = vec![
                (-outline_lw, -outline_ht / 2.0),
                (outline_lw, -outline_ht / 2.0),
                (outline_lw, outline_ht / 2.0),
                (-outline_lw, outline_ht / 2.0),
            ];
        }
    } else if poly.sides >= 3 {
        // the outermost periphery, one extra ring when penwidth draws
        is_poly = true;
        sides = poly.sides;
        let penwidth = crate::common::shape::text::late_double_node(g, n, "penwidth", 1.0, 0.0);
        let extra = if poly.peripheries >= 1 && penwidth > 0.0 { 1 } else { 0 };
        let outline_periphery = poly.peripheries + extra;
        let offset = outline_periphery.saturating_sub(1) * sides;
        verts = poly.vertices[offset..offset + sides].to_vec();
    } else {
        // ellipse: an 8-sided circumscribed polygon about the OUTLINE box
        // (the arm carries no verts — the corners come from the sampler)
        is_poly = false;
        sides = 8;
        verts = Vec::new();
    }

    let mut ps: Vec<Pt> = Vec::with_capacity(sides);
    for j in 0..sides {
        let polyp = if is_poly {
            if margin.do_add {
                if sides == 4 {
                    // the box arm walks the corners with sign flips
                    let s = match j {
                        0 => (margin.x, margin.y),
                        1 => (-margin.x, margin.y),
                        2 => (-margin.x, -margin.y),
                        _ => (margin.x, -margin.y),
                    };
                    (verts[j].0 + s.0, verts[j].1 + s.1)
                } else {
                    let h = verts[j].0.hypot(verts[j].1);
                    (verts[j].0 * (1.0 + margin.x / h), verts[j].1 * (1.0 + margin.y / h))
                }
            } else {
                (verts[j].0 * margin.x, verts[j].1 * margin.y)
            }
        } else {
            // the ellipse arm — the outline pair is already in POINTS
            let m = if margin.do_add { (margin.x, margin.y) } else { (0.0, 0.0) };
            let ea = (info.outline.0 + m.0) / 2.0;
            let eb = (info.outline.1 + m.1) / 2.0;
            circumscribed_corner(ea, eb, j, sides)
        };
        // the polys are CCW; pathplan wants CW
        ps.push((polyp.0 + coord.0, polyp.1 + coord.1));
    }
    ps.reverse();
    Some(PPoly { ps })
}

/// `make_barriers` (neatosplines.c:48-72): every obstacle's sides except
/// the two endpoint-containing polygons.
fn make_barriers(obs: &[PPoly], pp: i32, qp: i32) -> Vec<crate::layout::support::pathplan::PEdge> {
    let mut bar = Vec::new();
    for (i, o) in obs.iter().enumerate() {
        if i as i32 == pp || i as i32 == qp {
            continue;
        }
        for j in 0..o.ps.len() {
            let k = if j + 1 >= o.ps.len() { 0 } else { j + 1 };
            bar.push(crate::layout::support::pathplan::PEdge { a: o.ps[j], b: o.ps[k] });
        }
    }
    bar
}

/// `getPath` (neatosplines.c:492-508) — the visibility-graph shortest path
/// between the edge's translated endpoints (chkPts rides `ND_lim`).
pub(crate) fn get_path(
    g: &Graph,
    tables: &RouterTables,
    coords: &[Pt],
    ei: usize,
    lim: &[i32],
    conf: &crate::layout::support::pathplan::VConfig,
) -> Vec<Pt> {
    let e = &g.edges[ei];
    let (tp, hp) = &tables.ports[ei];
    let p = (coords[e.tail].0 + tp.p.0, coords[e.tail].1 + tp.p.1);
    let q = (coords[e.head].0 + hp.p.0, coords[e.head].1 + hp.p.1);
    pobspath(conf, p, lim[e.tail], q, lim[e.head])
}

/// `makeSpline` (neatosplines.c:526-568): the routed polyline becomes a
/// spline hugging the obstacles; the result rides the member's own
/// clip_and_install.  C's failure arm is `agerrorf` + return — the edge
/// carries no spline and the emit skips it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn make_spline(
    g: &Graph,
    tables: &RouterTables,
    coords: &[Pt],
    bb: &mut (Pt, Pt),
    ei: usize,
    obs: &[PPoly],
    path: &[Pt],
    directed: bool,
    diag: &mut crate::layout::Diagnostics,
    splines: &std::cell::RefCell<Vec<Option<Spline>>>,
    head_label_pos: &std::cell::RefCell<Vec<Option<Pt>>>,
    tail_label_pos: &std::cell::RefCell<Vec<Option<Pt>>>,
    head_label_set: &std::cell::RefCell<Vec<bool>>,
    tail_label_set: &std::cell::RefCell<Vec<bool>>,
    scratch: &mut RouteScratch,
) {
    let p = path[0];
    let q = path[path.len() - 1];
    // the endpoint-containing polygons (chkPts — the ND_lim walk)
    let mut pp = -1i32;
    let mut qp = -1i32;
    for (i, o) in obs.iter().enumerate() {
        if pp == -1 && in_poly(&o.ps, p) {
            pp = i as i32;
        }
        if qp == -1 && in_poly(&o.ps, q) {
            qp = i as i32;
        }
    }
    let barriers = make_barriers(obs, pp, qp);
    let slopes = [(0.0f64, 0.0f64), (0.0, 0.0)];
    match proutespline(&barriers, path, slopes, scratch) {
        Ok(spline_pts) => {
            let e = &g.edges[ei];
            let (tp, hp) = &tables.ports[ei];
            // neatosplines.c:39-42 — swap_ends_p is the constant false
            let (sflag, eflag) = member_arrow_flags(g, ei, directed);
            let tail_shape = tables.nodes[e.tail].end_shape(0);
            let head_shape = tables.nodes[e.head].end_shape(0);
            let penwidth = late_double_edge(g, ei, "penwidth", 1.0, 0.0);
            let arrowsize = late_double_edge(g, ei, "arrowsize", 1.0, 0.0);
            let bez = crate::common::spline::clip_and_install(
                &spline_pts,
                &tail_shape,
                &head_shape,
                coords[e.tail],
                coords[e.head],
                tp,
                hp,
                sflag,
                eflag,
                penwidth,
                penwidth,
                arrowsize,
                arrowsize,
                bb,
                false,
            );
            // addEdgeLabels → makePortLabels (splines.c:1306)
            let routed = Spline { list: vec![bez], bb: ((0.0, 0.0), (0.0, 0.0)) };
            let (hp2, hs2, tp2, ts2) = make_port_labels(g, ei, &routed, bb);
            head_label_pos.borrow_mut()[ei] = hp2;
            tail_label_pos.borrow_mut()[ei] = tp2;
            head_label_set.borrow_mut()[ei] = hs2;
            tail_label_set.borrow_mut()[ei] = ts2;
            splines.borrow_mut()[ei] = Some(routed);
        }
        Err(()) => {
            diag.record(
                crate::layout::DiagLevel::Err,
                format!(
                    "makeSpline: failed to make spline edge ({},{})\n",
                    g.node(g.edges[ei].tail).name,
                    g.node(g.edges[ei].head).name
                ),
            );
        }
    }
}

/// `makePolyline` (neatosplines.c:510-523): the routed polyline tripled and
/// clipped (no spline fitting).
#[allow(clippy::too_many_arguments)]
fn make_poly_line(
    g: &Graph,
    tables: &RouterTables,
    coords: &[Pt],
    bb: &mut (Pt, Pt),
    ei: usize,
    path: &[Pt],
    directed: bool,
    splines: &std::cell::RefCell<Vec<Option<Spline>>>,
    head_label_pos: &std::cell::RefCell<Vec<Option<Pt>>>,
    tail_label_pos: &std::cell::RefCell<Vec<Option<Pt>>>,
    head_label_set: &std::cell::RefCell<Vec<bool>>,
    tail_label_set: &std::cell::RefCell<Vec<bool>>,
) {
    let spl = pp_make_polyline(path);
    let e = &g.edges[ei];
    let (tp, hp) = &tables.ports[ei];
    // neatosplines.c:39-42 — swap_ends_p is the constant false
    let (sflag, eflag) = member_arrow_flags(g, ei, directed);
    let tail_shape = tables.nodes[e.tail].end_shape(0);
    let head_shape = tables.nodes[e.head].end_shape(0);
    let penwidth = late_double_edge(g, ei, "penwidth", 1.0, 0.0);
    let arrowsize = late_double_edge(g, ei, "arrowsize", 1.0, 0.0);
    let bez = crate::common::spline::clip_and_install(
        &spl,
        &tail_shape,
        &head_shape,
        coords[e.tail],
        coords[e.head],
        tp,
        hp,
        sflag,
        eflag,
        penwidth,
        penwidth,
        arrowsize,
        arrowsize,
        bb,
        false,
    );
    // addEdgeLabels → makePortLabels (splines.c:1306)
    let routed = Spline { list: vec![bez], bb: ((0.0, 0.0), (0.0, 0.0)) };
    let (hp2, hs2, tp2, ts2) = make_port_labels(g, ei, &routed, bb);
    head_label_pos.borrow_mut()[ei] = hp2;
    tail_label_pos.borrow_mut()[ei] = tp2;
    head_label_set.borrow_mut()[ei] = hs2;
    tail_label_set.borrow_mut()[ei] = ts2;
    splines.borrow_mut()[ei] = Some(routed);
}

/// `attachOrthoEdges`' install half (ortho.c:1117-1118): clip_and_install
/// through the ORTHO `splineInfo` (`ignoreSwap = true`, `isOrtho = true` —
/// the arrowOrthoClip arm).
#[allow(clippy::too_many_arguments)]
fn install_ortho_spline(
    g: &Graph,
    tables: &RouterTables,
    coords: &[Pt],
    bb: &mut (Pt, Pt),
    ei: usize,
    ps: &[Pt],
    directed: bool,
    splines: &std::cell::RefCell<Vec<Option<Spline>>>,
) {
    let e = &g.edges[ei];
    let (tp, hp) = &tables.ports[ei];
    // neatosplines.c:39-42 — swap_ends_p is the constant false
    let (sflag, eflag) = member_arrow_flags(g, ei, directed);
    let tail_shape = tables.nodes[e.tail].end_shape(0);
    let head_shape = tables.nodes[e.head].end_shape(0);
    let penwidth = late_double_edge(g, ei, "penwidth", 1.0, 0.0);
    let arrowsize = late_double_edge(g, ei, "arrowsize", 1.0, 0.0);
    let bez = crate::common::spline::clip_and_install(
        ps,
        &tail_shape,
        &head_shape,
        coords[e.tail],
        coords[e.head],
        tp,
        hp,
        sflag,
        eflag,
        penwidth,
        penwidth,
        arrowsize,
        arrowsize,
        bb,
        true, // sinfo.isOrtho (ortho.c:1278) — arrowOrthoClip
    );
    splines.borrow_mut()[ei] = Some(Spline { list: vec![bez], bb: ((0.0, 0.0), (0.0, 0.0)) });
}

/// `spline_edges_`' obstacle arm (neatosplines.c:601-706): the obstacles,
/// the legality gate, the visibility path pass, the spline-drawing pass.
/// HAVE_GTS is undefined in the reference build, so the makeMultiSpline
/// branch vanishes — every non-self edge rides the count loop.
#[allow(clippy::too_many_arguments)]
fn spline_edges_obstacle(
    g: &Graph,
    scope: &Scope,
    tables: &mut RouterTables,
    coords: &mut [Pt],
    bb: &mut (Pt, Pt),
    edge_type: u16,
    directed: bool,
    concentrate: bool,
    diag: &mut crate::layout::Diagnostics,
    splines: &std::cell::RefCell<Vec<Option<Spline>>>,
    head_label_pos: &std::cell::RefCell<Vec<Option<Pt>>>,
    tail_label_pos: &std::cell::RefCell<Vec<Option<Pt>>>,
    head_label_set: &std::cell::RefCell<Vec<bool>>,
    tail_label_set: &std::cell::RefCell<Vec<bool>>,
    label_pos: &std::cell::RefCell<Vec<Option<Pt>>>,
    label_set: &std::cell::RefCell<Vec<bool>>,
) -> RouteOutcome {
    // `margin = esepFactor(g)` (neatosplines.c:745)
    let margin = crate::layout::neato::adjust::esep_factor(
        g.attr(&[], AttrCat::Graph, "sep"),
        g.attr(&[], AttrCat::Graph, "esep"),
    );
    let is_ortho = edge_type == spline::EDGETYPE_ORTHO;

    // splineEdges' resolvePorts pass (neatosplines.c:748-752): the dyna
    // ports must be resolved before getPath / orthoEdges read them
    resolve_ports(g, scope, tables, coords);

    // the obstacle pass (neatosplines.c:604-613): ND_lim per node
    let nodes = scope.nodes(g);
    let mut obs: Vec<PPoly> = Vec::new();
    let mut lim: Vec<i32> = vec![-1i32; g.iter_nodes().count()]; // POLYID_NONE
    for &n in &nodes {
        if let Some(o) = make_obstacle(g, n, &tables.nodes[n], coords[n], margin, is_ortho) {
            lim[n] = obs.len() as i32;
            obs.push(o);
        }
    }

    // the legality gate (neatosplines.c:616-630)
    let slices: Vec<&[Pt]> = obs.iter().map(|o| o.ps.as_slice()).collect();
    let legal = crate::layout::neato::legal::plegal_arrangement(&slices);
    let mut vconfig = None;
    if legal {
        if edge_type != spline::EDGETYPE_ORTHO {
            let refs: Vec<&PPoly> = obs.iter().collect();
            vconfig = pobsopen(&refs);
        }
    } else if is_ortho {
        diag.record(
            crate::layout::DiagLevel::Warn,
            "the bounding boxes of some nodes touch - falling back to straight line edges\n"
                .to_string(),
        );
    } else {
        diag.record(
            crate::layout::DiagLevel::Warn,
            format!(
                "some nodes with margin ({:.2},{:.2}) touch - falling back to straight line edges\n",
                margin.x, margin.y
            ),
        );
    }

    // the ORTHO dispatch (neatosplines.c:642-648, `#ifdef ORTHO` — LIVE:
    // config.h:292).  C never opens a visibility config for ORTHO;
    // orthoEdges routes on the maze and attaches the splines itself, then
    // the drawing pass's `useEdges && ED_spl(e)` arm keeps them.
    let mut use_edges = false;
    if vconfig.is_none() && legal && is_ortho {
        // AGSEQ is the position in the scope's node walk (C's component
        // graph): compact the root-indexed tables to that frame.
        let local: std::collections::BTreeMap<usize, usize> =
            nodes.iter().enumerate().map(|(i, &n)| (n, i)).collect();
        let oc: Vec<Pt> = nodes.iter().map(|&n| coords[n]).collect();
        let sizes: Vec<(f64, f64)> = nodes
            .iter()
            .map(|&n| (tables.nodes[n].lw + tables.nodes[n].rw, tables.nodes[n].ht))
            .collect();
        // rows for edges OUTSIDE the scope (a pack component) are never
        // read — the walk below only carries in-scope edges — but the
        // array is root-edge indexed, so fill the holes with 0
        let tails: Vec<usize> = g
            .edges
            .iter()
            .map(|e| local.get(&e.tail).copied().unwrap_or(0))
            .collect();
        let heads: Vec<usize> = g
            .edges
            .iter()
            .map(|e| local.get(&e.head).copied().unwrap_or(0))
            .collect();
        let tail_pt: Vec<Pt> = g
            .edges
            .iter()
            .enumerate()
            .map(|(i, e)| {
                (
                    coords[e.tail].0 + tables.ports[i].0.p.0,
                    coords[e.tail].1 + tables.ports[i].0.p.1,
                )
            })
            .collect();
        let head_pt: Vec<Pt> = g
            .edges
            .iter()
            .enumerate()
            .map(|(i, e)| {
                (
                    coords[e.head].0 + tables.ports[i].1.p.0,
                    coords[e.head].1 + tables.ports[i].1.p.1,
                )
            })
            .collect();
        // the es walk (ortho.c:1245-1252): agfstnode order, then agfstout
        let mut walk: Vec<usize> = Vec::new();
        for &n in &nodes {
            walk.extend(scope.out_edges(g, n));
        }
        let input = crate::layout::support::ortho::OrthoInput {
            coords: &oc,
            sizes: &sizes,
            tails: &tails,
            heads: &heads,
            tail_pt: &tail_pt,
            head_pt: &head_pt,
            edges: &walk,
        };
        if let Some(routes) = crate::layout::support::ortho::ortho_routes(&input) {
            // attachOrthoEdges (ortho.c:1279) runs INSIDE the block, before
            // the drawing pass's addEdgeLabels reads ED_spl
            for (rte, poly) in routes.poly.iter().enumerate() {
                if let Some(ps) = poly {
                    let ei = routes.edge_of[rte];
                    install_ortho_spline(g, tables, coords, bb, ei, ps, directed, splines);
                }
            }
            use_edges = true;
        }
    }
    // no visibility config: the ORTHO attach keeps its splines and the
    // rest fall to makeStraightEdge; otherwise the whole pass is the LINE arm
    let Some(vc) = &vconfig else {
        if use_edges {
            let (count, to_virt, leader_of) = equiv_edges(g, scope, tables);
            return draw_straight_pass(
                g,
                scope,
                tables,
                coords,
                bb,
                edge_type,
                directed,
                concentrate,
                splines,
                head_label_pos,
                tail_label_pos,
                head_label_set,
                tail_label_set,
                label_pos,
                label_set,
                &count,
                &to_virt,
                &leader_of,
                true,
            );
        }
        return spline_edges_line(
            g,
            scope,
            tables,
            coords,
            bb,
            edge_type,
            directed,
            concentrate,
            splines,
            label_pos,
            label_set,
        );
    };

    // the path pass (neatosplines.c:641-650): ED_path per edge
    let n_edges = g.edges.len();
    let mut paths: Vec<Option<Vec<Pt>>> = (0..n_edges).map(|_| None).collect();
    for &n in &nodes {
        for ei in scope.out_edges(g, n) {
            paths[ei] = Some(get_path(g, tables, coords, ei, &lim, vc));
        }
    }

    // the drawing pass (neatosplines.c:667-706)
    let (count, to_virt, _leader_of) = equiv_edges(g, scope, tables);
    for &n in &nodes {
        for ei in scope.out_edges(g, n) {
            if count[ei] == 0 {
                continue; // only do representative
            }
            let (tail, head) = (g.edges[ei].tail, g.edges[ei].head);
            if tail == head {
                // makeSelfArcs(e, GD_nodesep(g->root))
                self_arcs(
                    g,
                    tables,
                    coords,
                    bb,
                    ei,
                    directed,
                    &to_virt,
                    concentrate,
                    splines,
                    Some(SelfArcLabels {
                        label_pos: &label_pos,
                        label_set: &label_set,
                        head_label_pos: &head_label_pos,
                        tail_label_pos: &tail_label_pos,
                        head_label_set: &head_label_set,
                        tail_label_set: &tail_label_set,
                    }),
                );
                continue;
            }
            let cnt = if concentrate { 1 } else { count[ei] };
            // the chain in ED_to_virt order, leader first — each member
            // routes its OWN ED_path (C's path pass fills every edge)
            let chain = chain_of(ei, &to_virt);
            for &e0 in chain.iter().take(cnt as usize) {
                let path = paths[e0].as_ref().expect("vconfig ran");
                if edge_type == spline::EDGETYPE_SPLINE {
                    make_spline(
                        g,
                        tables,
                        coords,
                        bb,
                        e0,
                        &obs,
                        path,
                        directed,
                        diag,
                        splines,
                        head_label_pos,
                        tail_label_pos,
                        head_label_set,
                        tail_label_set,
                        &mut RouteScratch::default(),
                    );
                } else {
                    make_poly_line(
                        g,
                        tables,
                        coords,
                        bb,
                        e0,
                        path,
                        directed,
                        splines,
                        head_label_pos,
                        tail_label_pos,
                        head_label_set,
                        tail_label_set,
                    );
                }
            }
        }
    }

    RouteOutcome {
        splines: std::mem::take(&mut *splines.borrow_mut()),
        bb: *bb,
        head_label_pos: head_label_pos.borrow().clone(),
        tail_label_pos: tail_label_pos.borrow().clone(),
        head_label_set: head_label_set.borrow().clone(),
        tail_label_set: tail_label_set.borrow().clone(),
        label_pos: label_pos.borrow().clone(),
        label_set: label_set.borrow().clone(),
    }
}

/// `addEdgeLabels` → `makePortLabels` (splines.c:1298-1219) +
/// `place_portlabel` (:1314-1357): the `{head,tail}label` records ride
/// `labelangle`/`labeldistance` (declared AND non-empty on the edge or the
/// graph default — the C gate at :1324-1328); the label point sits
/// `PORT_LABEL_DISTANCE(10) * labeldistance` off the spline's touching end
/// at `labelangle` degrees from the end tangent, `updateBB` grows the root
/// bb, and the rows land in the emit pass's `head_lp`/`tail_lp`.
fn make_port_labels(
    g: &Graph,
    ei: usize,
    spl: &Spline,
    bb: &mut (Pt, Pt),
) -> (Option<Pt>, bool, Option<Pt>, bool) {
    use crate::common::shape::text::{c_atof, make_edge_label_named, FontInfo};

    let la_decl = g.attr_def(&[], AttrCat::Edge, "labelangle").is_some();
    let ld_decl = g.attr_def(&[], AttrCat::Edge, "labeldistance").is_some();
    // agxget(e, sym): the edge's own value, else the graph-level default
    let eff = |name: &str, decl: bool| -> bool {
        if !decl {
            return false;
        }
        match g.edges[ei].attrs.get(name).filter(|v| !v.is_empty()) {
            Some(_) => true,
            None => g.attr(&[], AttrCat::Graph, name).is_some_and(|v| !v.is_empty()),
        }
    };
    if !((la_decl && eff("labelangle", true)) || (ld_decl && eff("labeldistance", true))) {
        if std::env::var("W5_DEBUG_SOLVER").is_ok() {
            eprintln!("MPL| edge={} gate FAIL la_decl={} ld_decl={}", ei, la_decl, ld_decl);
        }
        return (None, false, None, false);
    }
    if std::env::var("W5_DEBUG_SOLVER").is_ok() {
        eprintln!("MPL| edge={} gate OK", ei);
    }

    let ge = &g.edges[ei];
    // initFontLabelEdgeAttr's font chain (utils.c:464-472): `lfi` falls
    // back to `fi`, which falls back to the edge defaults
    let attr = |name: &str| ge.attrs.get(name).filter(|v| !v.is_empty());
    let fi = FontInfo {
        size: attr("fontsize").and_then(c_atof).map(|v| v.max(1.0)).unwrap_or(14.0),
        name: attr("fontname").map(str::to_string).unwrap_or_else(|| "Times-Roman".to_string()),
        color: attr("fontcolor").map(str::to_string).unwrap_or_else(|| "black".to_string()),
    };
    let lfi = FontInfo {
        size: attr("labelfontsize").and_then(c_atof).map(|v| v.max(1.0)).unwrap_or(fi.size),
        name: attr("labelfontname").map(str::to_string).unwrap_or_else(|| fi.name.clone()),
        color: attr("labelfontcolor").map(str::to_string).unwrap_or_else(|| fi.color.clone()),
    };
    // `\L` reads the main label's text (labels.c:322-325)
    let main_text = crate::layout::support::nodeinit::common_init_edge_labels(g, ei)
        .0
        .map(|l| l.text);
    let mut quiet = crate::common::shape::html::HtmlDiag::new(false);

    // place_portlabel's end points (splines.c:1333-1349): with an arrow
    // flag the touch point is sp/ep, else the Bezier at 0.1/0.9
    let place = |head_p: bool| -> Option<Pt> {
        let bez = if head_p { spl.list.last()? } else { spl.list.first()? };
        let (pe, pf) = if !head_p {
            if bez.sflag != 0 {
                (bez.sp, *bez.list.first()?)
            } else if bez.list.len() >= 4 {
                let c = [*bez.list.first()?, bez.list[1], bez.list[2], bez.list[3]];
                (c[0], crate::common::shape::bezier::bezier(&c, 0.1).0[3])
            } else {
                return None;
            }
        } else {
            let n = bez.list.len();
            if bez.eflag != 0 {
                (bez.ep, *bez.list.last()?)
            } else if n >= 4 {
                let c = [bez.list[n - 4], bez.list[n - 3], bez.list[n - 2], bez.list[n - 1]];
                (c[3], crate::common::shape::bezier::bezier(&c, 0.9).0[3])
            } else {
                return None;
            }
        };
        let angle = (pf.1 - pe.1).atan2(pf.0 - pe.0)
            + late_double_edge(g, ei, "labelangle", -25.0, -180.0).to_radians();
        let dist = 10.0f64 * late_double_edge(g, ei, "labeldistance", 1.0, 0.0);
        Some((pe.0 + dist * angle.cos(), pe.1 + dist * angle.sin()))
    };

    // output.c:389-396 — the attach prints `head_lp` for every edge with a
    // RECORD (pos (0,0) when never placed), so the rows carry Some for a
    // record's mere existence; `set` distinguishes the placed ones
    let mut head_pos = None;
    let mut head_set = false;
    if let Some(raw) = ge.attrs.get("headlabel").filter(|v| !v.is_empty()) {
        if std::env::var("W5_DEBUG_SOLVER").is_ok() {
            eprintln!("MPL| head raw={:?}", raw);
        }
        let mut label = make_edge_label_named(g, ge, &lfi, raw, main_text.as_deref(), "headlabel", &mut quiet);
        if let Some(pos) = place(true) {
            label.pos = pos;
            label.set = true;
            *bb = crate::common::postproc::add_label_bb(*bb, pos, label.dimen, false);
            head_pos = Some(pos);
            head_set = true;
        } else {
            head_pos = Some((0.0, 0.0));
        }
    }
    let mut tail_pos = None;
    let mut tail_set = false;
    if let Some(raw) = ge.attrs.get("taillabel").filter(|v| !v.is_empty()) {
        if std::env::var("W5_DEBUG_SOLVER").is_ok() {
            eprintln!("MPL| tail raw={:?}", raw);
        }
        let mut label = make_edge_label_named(g, ge, &lfi, raw, main_text.as_deref(), "taillabel", &mut quiet);
        if let Some(pos) = place(false) {
            label.pos = pos;
            label.set = true;
            *bb = crate::common::postproc::add_label_bb(*bb, pos, label.dimen, false);
            tail_pos = Some(pos);
            tail_set = true;
        } else {
            tail_pos = Some((0.0, 0.0));
        }
    }
    (head_pos, head_set, tail_pos, tail_set)
}

/// The label rows `makeSelfArcs` fills: the self fns' own `ED_label` arm
/// plus the per-member `makePortLabels`.
pub(crate) struct SelfArcLabels<'a> {
    label_pos: &'a std::cell::RefCell<Vec<Option<Pt>>>,
    label_set: &'a std::cell::RefCell<Vec<bool>>,
    head_label_pos: &'a std::cell::RefCell<Vec<Option<Pt>>>,
    tail_label_pos: &'a std::cell::RefCell<Vec<Option<Pt>>>,
    head_label_set: &'a std::cell::RefCell<Vec<bool>>,
    tail_label_set: &'a std::cell::RefCell<Vec<bool>>,
}

/// `makeSelfArcs` (neatosplines.c:218-241): the chain routes as one
/// `makeSelfEdge` call — `edges[i] = e; e = ED_to_virt(e)` fills cnt rows,
/// both sizex and sizey are `GD_nodesep(root)` (neatosplines.c:673's
/// caller) — with per-member ports and the label write-back riding
/// [`spline::SelfArc`].  C's `sinfo` ops are the per-member
/// `clip_and_install(e, aghead(e), points, 7, sinfo)`, which also grows
/// the bb; then per member `if (ED_label(e)) updateBB(...)` (the self fns
/// set pos+set for every member with a label record) and
/// `makePortLabels(e)`.  `labels` carries the `ED_label` rows out to the
/// engine (None on the callers that don't collect them).
#[allow(clippy::too_many_arguments)]
pub(crate) fn self_arcs(
    g: &Graph,
    tables: &RouterTables,
    coords: &mut [Pt],
    bb: &mut (Pt, Pt),
    ei: usize,
    directed: bool,
    to_virt: &[Option<usize>],
    concentrate: bool,
    splines: &std::cell::RefCell<Vec<Option<Spline>>>,
    labels: Option<SelfArcLabels<'_>>,
) {
    // the chain: the members whose leader is ei (including ei), in ED_to_virt
    // order — C's `edges[i] = e; e = ED_to_virt(e)` walk
    // makeSelfArcs (neatosplines.c:218-224): cnt == 1 or Concentrate
    // draws the LEADER alone - concentrate coalesces the class to one loop
    let mut members: Vec<usize> = chain_of(ei, to_virt);
    if concentrate || members.len() == 1 {
        members.truncate(1);
    }
    let tail = g.edges[ei].tail;
    let info = &tables.nodes[tail];
    let np = coords[tail];
    // the arc rows: per-member ports (node-relative ports translated by
    // ND_coord), the node's gv_nodesize pair, the side bits verbatim (an
    // arc with no ports has both 0 — the family's portless arm), GD_flip
    // false on the neato family, and the member's own label dimen (the
    // self fns' `if (ED_label(e))` arm reads it)
    let mut arcs: Vec<spline::SelfArc> = members
        .iter()
        .map(|&m| {
            let (tp, hp) = &tables.ports[m];
            let label_dimen =
                crate::layout::support::nodeinit::common_init_edge_labels(g, m)
                    .0
                    .map(|l| l.dimen);
            spline::SelfArc {
                tp: (tp.p.0 + np.0, tp.p.1 + np.1),
                hp: (hp.p.0 + np.0, hp.p.1 + np.1),
                np,
                lw: info.lw,
                rw: info.rw,
                ht: info.ht,
                tail_side: tp.side,
                head_side: hp.side,
                flip: false,
                label_dimen,
                label_pos: None,
            }
        })
        .collect();
    let stepx = tables.nodesep;
    // the per-member clip: C's sinfo ops — clip_and_install over the 7
    // routed points with the member's own ends/flags/attrs; the routed
    // bezier lands on that member's ED_spl
    let mut clip = |i: usize, pts: [Pt; 7]| {
        let m = members[i];
        let e = &g.edges[m];
        let (tp, hp) = &tables.ports[m];
        // neatosplines.c:39-42 — swap_ends_p is the constant false
        let (sflag, eflag) = member_arrow_flags(g, m, directed);
        let tail_shape = tables.nodes[e.tail].end_shape(0);
        let head_shape = tables.nodes[e.head].end_shape(0);
        let penwidth = late_double_edge(g, m, "penwidth", 1.0, 0.0);
        let arrowsize = late_double_edge(g, m, "arrowsize", 1.0, 0.0);
        let bez = spline::clip_and_install(
            &pts,
            &tail_shape,
            &head_shape,
            coords[e.tail],
            coords[e.head],
            tp,
            hp,
            sflag,
            eflag,
            penwidth,
            penwidth,
            arrowsize,
            arrowsize,
            bb,
            false,
        );
        splines.borrow_mut()[m] =
            Some(Spline { list: vec![bez], bb: ((0.0, 0.0), (0.0, 0.0)) });
    };
    spline::make_self_edge(&mut arcs, stepx, stepx, &mut clip);
    // per member: `if (ED_label(e)) updateBB(g, ED_label(e)); makePortLabels(e);`
    // (neatosplines.c:222-223/:236-239) — the self fns set pos+set for every
    // member with a label record
    for (k, &m) in members.iter().enumerate() {
        if let Some(pos) = arcs[k].label_pos {
            if let Some(l) = crate::layout::support::nodeinit::common_init_edge_labels(g, m).0 {
                *bb = crate::common::postproc::add_label_bb(*bb, pos, l.dimen, false);
                if let Some(labels) = &labels {
                    labels.label_pos.borrow_mut()[m] = Some(pos);
                    labels.label_set.borrow_mut()[m] = true;
                }
            }
        }
        // makePortLabels(e) — the {head,tail}label half (labelangle/
        // labeldistance gated); the routed spline is the one just installed
        if let Some(labels) = &labels {
            if let Some(spl) = splines.borrow().get(m).and_then(|s| s.as_ref()) {
                let routed = Spline { list: spl.list.clone(), bb: ((0.0, 0.0), (0.0, 0.0)) };
                let (hp, hs, tp2, ts) = make_port_labels(g, m, &routed, bb);
                labels.head_label_pos.borrow_mut()[m] = hp;
                labels.tail_label_pos.borrow_mut()[m] = tp2;
                labels.head_label_set.borrow_mut()[m] = hs;
                labels.tail_label_set.borrow_mut()[m] = ts;
            }
        }
    }
}


/// The per-member arrow flags (`arrow_flags(e, &sflag, &eflag)` inside
/// arrow_clip — each member resolves its own).  C's name grammar warns for
/// an unknown spelling right here, at ROUTING time (splines.c:79), so the
/// notice precedes every render-time one (DEV-028).
fn member_arrow_flags(g: &Graph, ei: usize, directed: bool) -> (u32, u32) {
    let e = &g.edges[ei];
    let (flags, warn) = crate::common::spline::arrow_flags_warned(
        directed,
        e.attrs.get("dir").filter(|v| !v.is_empty()),
        e.attrs.get("arrowhead").filter(|v| !v.is_empty()),
        e.attrs.get("arrowtail").filter(|v| !v.is_empty()),
    );
    if let Some(w) = warn.as_deref() {
        crate::common::warn_stderr(w);
    }
    flags
}

/// `clip_and_install` for one member edge (splines.c:242-330 over the neato
/// tables): the member's own ends, its own flags (the swap test is the
/// constrained-port one), the penwidth/arrowsize attrs, and the bb growth.
#[allow(clippy::too_many_arguments)]
fn clip_member(
    g: &Graph,
    tables: &RouterTables,
    coords: &[Pt],
    ei: usize,
    pts: &[Pt],
    directed: bool,
    bb: &mut (Pt, Pt),
) -> crate::cgraph::model::Bezier {
    let e = &g.edges[ei];
    let (tail, head) = (e.tail, e.head);
    let (tp, hp) = &tables.ports[ei];
    // neatosplines.c:39-42 — swap_ends_p is the constant false
    let (sflag, eflag) = member_arrow_flags(g, ei, directed);
    // `splineMerge` is dot's conc machinery — false for neato
    let tail_shape = tables.nodes[tail].end_shape(0);
    let head_shape = tables.nodes[head].end_shape(0);
    let penwidth = late_double_edge(g, ei, "penwidth", 1.0, 0.0);
    let arrowsize = late_double_edge(g, ei, "arrowsize", 1.0, 0.0);
    spline::clip_and_install(
        pts,
        &tail_shape,
        &head_shape,
        coords[tail],
        coords[head],
        tp,
        hp,
        sflag,
        eflag,
        penwidth,
        penwidth,
        arrowsize,
        arrowsize,
        bb,
        false,
    )
}

/// `resolvePorts` (splines.c:447-459): a `dyna` port (the `_` compass)
/// re-resolves against the OTHER endpoint's coord, in place.
fn resolve_ports(g: &Graph, scope: &Scope, tables: &mut RouterTables, coords: &[Pt]) {
    let nodes = scope.nodes(g);
    for &n in &nodes {
        for ei in scope.out_edges(g, n) {
            let e = &g.edges[ei];
            let (tail, head) = (e.tail, e.head);
            let (tp_dyn, hp_dyn) = (tables.ports[ei].0.dyna, tables.ports[ei].1.dyna);
            let (tp_box, hp_box) = (
                tables.nodes[tail].node_box(),
                tables.nodes[head].node_box(),
            );
            if tp_dyn {
                let port = tables.ports[ei].0.clone();
                tables.ports[ei].0 = shape::resolve_port(
                    &port,
                    coords[tail],
                    coords[head],
                    tp_box,
                    0,
                );
            }
            if hp_dyn {
                let port = tables.ports[ei].1.clone();
                tables.ports[ei].1 = shape::resolve_port(
                    &port,
                    coords[head],
                    coords[tail],
                    hp_box,
                    0,
                );
            }
        }
    }
}

/// `equivEdge`'s map pass (neatosplines.c:752-772): the (n1,p1,n2,p2)
/// canonicalized key, first-wins leader, `ED_count(leader)++` and the
/// `ED_to_virt` chain built LIFO from the leader.  Returns the per-edge
/// count, chain, and the leader of each edge (Some for the leaders
/// themselves).
fn equiv_edges(
    g: &Graph,
    scope: &Scope,
    tables: &RouterTables,
) -> (Vec<i32>, Vec<Option<usize>>, Vec<Option<usize>>) {
    let n_edges = g.edges.len();
    let mut count = vec![0i32; n_edges];
    let mut to_virt: Vec<Option<usize>> = vec![None; n_edges];
    let mut leader_of: Vec<Option<usize>> = vec![None; n_edges];
    // the Dtoset keyed by (n1, n2) — the integer pair is cmpitems' first
    // test, so equal keys always land in one bucket; the per-bucket scan
    // applies the field comparator, first Equal joining the earliest
    // leader exactly like dtinsert's found-item return
    let mut buckets: std::collections::BTreeMap<(usize, usize), Vec<(EdgeKey, usize)>> =
        std::collections::BTreeMap::new();
    let nodes = scope.nodes(g);
    for &n in &nodes {
        for ei in scope.out_edges(g, n) {
            let e = &g.edges[ei];
            let (tp, hp) = &tables.ports[ei];
            let key = if e.tail < e.head {
                EdgeKey { n1: e.tail, p1: tp.p, n2: e.head, p2: hp.p }
            } else if e.tail > e.head {
                EdgeKey { n1: e.head, p1: hp.p, n2: e.tail, p2: tp.p }
            } else {
                let (p1, p2) = canonical_same_node(tp.p, hp.p);
                EdgeKey { n1: e.tail, p1, n2: e.tail, p2 }
            };
            let bucket = buckets.entry((key.n1, key.n2)).or_default();
            match bucket.iter().find(|(k, _)| cmp_items(k, &key) == std::cmp::Ordering::Equal) {
                Some(&(_, leader)) => {
                    count[leader] += 1;
                    to_virt[ei] = to_virt[leader];
                    to_virt[leader] = Some(ei);
                    leader_of[ei] = Some(leader);
                }
                None => {
                    count[ei] = 1;
                    leader_of[ei] = Some(ei);
                    bucket.push((key, ei));
                }
            }
        }
    }
    (count, to_virt, leader_of)
}

/// The `edgeinfo` key (neatosplines.c:96-101).
#[derive(Clone, Copy)]
struct EdgeKey {
    n1: usize,
    p1: Pt,
    n2: usize,
    p2: Pt,
}

/// `cmpitems` (neatosplines.c:123-157): the field comparator — plain `>` /
/// `<` chains, so `-0.0` and `0.0` compare EQUAL (both tests fail: IEEE
/// says they are neither greater nor less) and a NaN field compares equal
/// to every value the same way.  A derived bit-pattern key gives neither
/// property.  The field ORDER inside the all-equal conjunction is
/// unobservable (equality is commutative); n1/n2 are exact integers.
fn cmp_items(a: &EdgeKey, b: &EdgeKey) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let f = |x: f64, y: f64| {
        if x > y {
            Ordering::Greater
        } else if x < y {
            Ordering::Less
        } else {
            Ordering::Equal
        }
    };
    if a.n1 != b.n1 {
        return a.n1.cmp(&b.n1);
    }
    if a.n2 != b.n2 {
        return a.n2.cmp(&b.n2);
    }
    f(a.p1.0, b.p1.0)
        .then(f(a.p1.1, b.p1.1))
        .then(f(a.p2.0, b.p2.0))
        .then(f(a.p2.1, b.p2.1))
}

/// `equivEdge`'s same-node canonicalization (neatosplines.c:181-196): x<,
/// x>, y<, y>, else `p1 = p2 = tp` — the fall-through arm is the TAIL port
/// for both, which a NaN coordinate reaches (every test fails) — the
/// transcribed chain, not a folded `a < b || (a == b && ...)`.
fn canonical_same_node(tp: Pt, hp: Pt) -> (Pt, Pt) {
    if tp.0 < hp.0 {
        (tp, hp)
    } else if tp.0 > hp.0 {
        (hp, tp)
    } else if tp.1 < hp.1 {
        (tp, hp)
    } else if tp.1 > hp.1 {
        (hp, tp)
    } else {
        (tp, tp)
    }
}

/// The ED_to_virt chain from the leader, leader first.
fn chain_of(ei: usize, to_virt: &[Option<usize>]) -> Vec<usize> {
    let mut out = vec![ei];
    let mut cur = ei;
    while let Some(next) = to_virt[cur] {
        out.push(next);
        cur = next;
    }
    out
}

/// `noClip` (utils.c:476-486): a declared, non-empty `tailclip`/`headclip`
/// value that does not mapbool to true.
fn no_clip(g: &Graph, i: usize, name: &str) -> bool {
    if g.attr_def(&[], AttrCat::Edge, name).is_some() {
        let raw = g.edges[i].attrs.get(name).unwrap_or("");
        if !raw.is_empty() {
            return !crate::common::map_bool(raw);
        }
    }
    false
}

#[cfg(test)]
mod equiv_tests {
    use super::canonical_same_node;
    use super::{cmp_items, EdgeKey};
    use crate::layout::neato::splines::Pt;
    use std::cmp::Ordering;

    /// `cmpitems` (neatosplines.c:123-157) is a plain `>`/`<` chain: the
    /// IEEE zeros are neither greater nor less than each other, so the two
    /// spellings of 0 compare EQUAL and the equivalence class merges — the
    /// property a derived bit-pattern key loses.
    #[test]
    fn negative_zero_compares_equal() {
        let key = |p1: Pt, p2: Pt| EdgeKey { n1: 1, p1, n2: 2, p2 };
        assert_eq!(
            cmp_items(
                &key((0.0, 0.0), (1.0, 1.0)),
                &key((-0.0, -0.0), (1.0, 1.0)),
            ),
            Ordering::Equal
        );
    }

    /// A NaN field fails both `>` and `<` against every value, so it
    /// compares EQUAL down that field — `cmpitems`' exact fall-through.
    #[test]
    fn nan_compares_equal_like_c() {
        let key = |p1: Pt, p2: Pt| EdgeKey { n1: 1, p1, n2: 2, p2 };
        let nan = f64::NAN;
        assert_eq!(cmp_items(&key((nan, 0.0), (1.0, 1.0)), &key((0.0, 0.0), (1.0, 1.0))), Ordering::Equal);
        assert_eq!(cmp_items(&key((0.0, 0.0), (nan, 1.0)), &key((0.0, 0.0), (1.0, 1.0))), Ordering::Equal);
        // the integer fields stay exact
        assert_eq!(
            cmp_items(&EdgeKey { n1: 1, p1: (0.0, 0.0), n2: 2, p2: (0.0, 0.0) }, &EdgeKey { n1: 3, p1: (0.0, 0.0), n2: 2, p2: (0.0, 0.0) }),
            Ordering::Less
        );
    }

    /// equivEdge's same-node chain (neatosplines.c:181-196): x<, x>, y<,
    /// y>, in order — a NaN x still lets the y field decide; the
    /// fall-through arm (BOTH ports = the tail port) needs all four tests
    /// to fail, i.e. NaN on both axes — not the (hp, tp) a folded
    /// `<`-or-`==` produces.
    #[test]
    fn same_node_nan_lands_in_the_both_tp_arm() {
        // bit-equality — assert_eq! itself fails on NaN != NaN
        let same = |a: (Pt, Pt), b: (Pt, Pt)| {
            a.0 .0.to_bits() == b.0 .0.to_bits()
                && a.0 .1.to_bits() == b.0 .1.to_bits()
                && a.1 .0.to_bits() == b.1 .0.to_bits()
                && a.1 .1.to_bits() == b.1 .1.to_bits()
        };
        let nan = f64::NAN;
        // y decides after the NaN x falls through both x tests
        assert!(same(canonical_same_node((nan, 0.0), (1.0, 1.0)), ((nan, 0.0), (1.0, 1.0))));
        // every test fails: both ports bind to tp
        assert!(same(canonical_same_node((nan, nan), (1.0, 1.0)), ((nan, nan), (nan, nan))));
        assert!(same(canonical_same_node((1.0, 1.0), (0.0, 0.0)), ((0.0, 0.0), (1.0, 1.0))));
        assert!(same(canonical_same_node((0.0, 0.0), (0.0, 0.0)), ((0.0, 0.0), (0.0, 0.0))));
    }
}
